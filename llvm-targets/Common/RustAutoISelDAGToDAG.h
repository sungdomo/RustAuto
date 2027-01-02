//===-- RustAutoISelDAGToDAG.h - Shared DAG-to-DAG helpers ------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOISELDAGTODAG_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOISELDAGTODAG_H

#include "llvm/CodeGen/ISDOpcodes.h"
#include "llvm/CodeGen/SelectionDAG.h"
#include "llvm/CodeGen/SelectionDAGNodes.h"
#include "llvm/CodeGen/TargetOpcodes.h"
#include "llvm/CodeGen/ValueTypes.h"
#include "llvm/Support/Casting.h"
#include "llvm/Support/MathExtras.h"
#include <cstdint>
#include <optional>

namespace llvm::rustauto {

struct RegPairDesc {
  unsigned RegClassID;
  unsigned SubRegEven;
  unsigned SubRegOdd;
};

inline SDNode *buildRegPair(SelectionDAG &DAG, const SDLoc &dl, EVT VT,
                            const RegPairDesc &Desc, SDValue Lo, SDValue Hi) {
  return DAG.getMachineNode(
      TargetOpcode::REG_SEQUENCE, dl, VT,
      {DAG.getTargetConstant(Desc.RegClassID, dl, MVT::i32), Lo,
       DAG.getTargetConstant(Desc.SubRegEven, dl, MVT::i32), Hi,
       DAG.getTargetConstant(Desc.SubRegOdd, dl, MVT::i32)});
}

inline SDNode *extractPairSubReg(SelectionDAG &DAG, const SDLoc &dl,
                                 SDValue Pair, unsigned SubReg) {
  return DAG.getMachineNode(
      TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
      {Pair, DAG.getTargetConstant(SubReg, dl, MVT::i32)});
}

inline SDNode *trySelectBitfieldInsert32(SelectionDAG &DAG, SDNode *N,
                                         const SDLoc &dl, unsigned InsertOpc,
                                         bool AllowTopBitAndFallback) {
  if (N->getValueType(0) != MVT::i32)
    return nullptr;
  for (unsigned Side = 0; Side < 2; ++Side) {
    SDValue MaybeAnd = N->getOperand(Side);
    SDValue InsertPart = N->getOperand(1 - Side);
    if (MaybeAnd.getOpcode() != ISD::AND)
      continue;
    auto *KeepCN = dyn_cast<ConstantSDNode>(MaybeAnd.getOperand(1));
    if (!KeepCN)
      continue;
    uint32_t KeepMask = static_cast<uint32_t>(KeepCN->getZExtValue());
    uint32_t FieldMask = ~KeepMask;
    if (FieldMask == 0 || FieldMask == 0xFFFFFFFFu ||
        !isShiftedMask_32(FieldMask))
      continue;

    unsigned Pos = llvm::countr_zero(FieldMask);
    unsigned Width = llvm::popcount(FieldMask);
    if (Pos > 31 || Width < 1 || Width > 31 || Pos + Width > 32)
      continue;

    SDValue SrcVal;
    if (Pos == 0) {
      if (InsertPart.getOpcode() == ISD::AND) {
        if (auto *MaskCN =
                dyn_cast<ConstantSDNode>(InsertPart.getOperand(1))) {
          if (static_cast<uint32_t>(MaskCN->getZExtValue()) == FieldMask)
            SrcVal = InsertPart.getOperand(0);
        }
      }
    } else {
      if (InsertPart.getOpcode() == ISD::AND) {
        SDValue ShlNode = InsertPart.getOperand(0);
        if (auto *MaskCN =
                dyn_cast<ConstantSDNode>(InsertPart.getOperand(1))) {
          if (static_cast<uint32_t>(MaskCN->getZExtValue()) == FieldMask &&
              ShlNode.getOpcode() == ISD::SHL) {
            if (auto *ShCN = dyn_cast<ConstantSDNode>(ShlNode.getOperand(1)))
              if (ShCN->getZExtValue() == Pos)
                SrcVal = ShlNode.getOperand(0);
          }
        }
      } else if (InsertPart.getOpcode() == ISD::SHL) {
        if (auto *ShCN = dyn_cast<ConstantSDNode>(InsertPart.getOperand(1))) {
          if (ShCN->getZExtValue() == Pos) {
            SDValue ShOp = InsertPart.getOperand(0);
            if (ShOp.getOpcode() == ISD::AND) {
              if (auto *LowCN = dyn_cast<ConstantSDNode>(ShOp.getOperand(1)))
                if (static_cast<uint32_t>(LowCN->getZExtValue()) ==
                    (FieldMask >> Pos))
                  SrcVal = ShOp.getOperand(0);
              if (!SrcVal && AllowTopBitAndFallback && Pos + Width == 32)
                SrcVal = ShOp;
            } else if (Pos + Width == 32) {
              SrcVal = ShOp;
            }
          }
        }
      }
    }
    if (!SrcVal)
      continue;

    return DAG.getMachineNode(
        InsertOpc, dl, MVT::i32,
        {MaybeAnd.getOperand(0), SrcVal,
         DAG.getTargetConstant(Pos, dl, MVT::i32),
         DAG.getTargetConstant(Width, dl, MVT::i32)});
  }
  return nullptr;
}

struct AddMac64Match {
  SDNode *Addc = nullptr;
  SDValue AccLo;
  SDValue AccHi;
  SDValue MulLHS;
  SDValue MulRHS;
  bool IsSigned = false;
};

inline std::optional<AddMac64Match> matchAddMac64(SDNode *N) {
  if (N->hasAnyUseOfValue(1))
    return std::nullopt;
  SDValue Glue = N->getOperand(2);
  SDNode *Addc = Glue.getNode();
  if (!Addc || Addc->getOpcode() != ISD::ADDC || Glue.getResNo() != 1 ||
      !Glue.hasOneUse())
    return std::nullopt;

  SDValue LoOps[2] = {Addc->getOperand(0), Addc->getOperand(1)};
  SDValue HiOps[2] = {N->getOperand(0), N->getOperand(1)};
  for (unsigned i = 0; i < 2; ++i) {
    for (unsigned j = 0; j < 2; ++j) {
      SDValue MulLo = LoOps[i];
      SDValue MulHi = HiOps[j];
      if (MulLo.getNode() != MulHi.getNode() || MulLo.getResNo() != 0 ||
          MulHi.getResNo() != 1)
        continue;
      SDNode *Mul = MulLo.getNode();
      if (Mul->getOpcode() != ISD::SMUL_LOHI &&
          Mul->getOpcode() != ISD::UMUL_LOHI)
        continue;
      if (!MulLo.hasOneUse() || !MulHi.hasOneUse())
        continue;
      return AddMac64Match{Addc,
                           LoOps[1 - i],
                           HiOps[1 - j],
                           Mul->getOperand(0),
                           Mul->getOperand(1),
                           Mul->getOpcode() == ISD::SMUL_LOHI};
    }
  }
  return std::nullopt;
}

} // namespace llvm::rustauto

#endif // LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOISELDAGTODAG_H
