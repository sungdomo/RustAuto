//===-- RH850ISelDAGToDAG.cpp - RH850 DAG-to-DAG Inst Selector ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "RH850Subtarget.h"
#include "RH850TargetMachine.h"
#include "llvm/Analysis/ValueTracking.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/PseudoSourceValue.h"
#include "llvm/CodeGen/SelectionDAGISel.h"
#include "llvm/IR/Argument.h"
#include "llvm/IR/Instructions.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;

#define DEBUG_TYPE "rh850-isel"
#define PASS_NAME "RH850 DAG->DAG Pattern Instruction Selection"

namespace {

static unsigned mapRH850IntCC(ISD::CondCode CC) {
  // RH850 condition codes (RH850G4MH SW UM Table 2.4):
  // Z=0x2, NZ=0xA, LT=0x6, GE=0xE, C/L=0x1, NC/NL=0x9.
  switch (CC) {
  case ISD::SETEQ:
    return 0x2;
  case ISD::SETNE:
    return 0xA;
  case ISD::SETLT:
    return 0x6;
  case ISD::SETGE:
    return 0xE;
  case ISD::SETULT:
    return 0x1;
  case ISD::SETUGE:
    return 0x9;
  default:
    llvm_unreachable("Unsupported RH850 integer condition code");
  }
}

static void mapRH850FloatCC(ISD::CondCode CC, unsigned &FCond,
                            bool &BranchOnZ) {
  switch (CC) {
  case ISD::SETOEQ:
  case ISD::SETEQ:
    FCond = 2;
    BranchOnZ = true;
    return;
  case ISD::SETUNE:
  case ISD::SETNE:
    FCond = 2;
    BranchOnZ = false;
    return;
  case ISD::SETOLT:
  case ISD::SETLT:
    FCond = 4;
    BranchOnZ = true;
    return;
  case ISD::SETUGE:
    FCond = 4;
    BranchOnZ = false;
    return;
  case ISD::SETOLE:
  case ISD::SETLE:
    FCond = 6;
    BranchOnZ = true;
    return;
  case ISD::SETUGT:
    FCond = 6;
    BranchOnZ = false;
    return;
  case ISD::SETUO:
    FCond = 1;
    BranchOnZ = true;
    return;
  case ISD::SETO:
    FCond = 1;
    BranchOnZ = false;
    return;
  case ISD::SETUEQ:
    FCond = 3;
    BranchOnZ = true;
    return;
  case ISD::SETONE:
    FCond = 3;
    BranchOnZ = false;
    return;
  case ISD::SETULT:
    FCond = 5;
    BranchOnZ = true;
    return;
  case ISD::SETOGE:
  case ISD::SETGE:
    FCond = 5;
    BranchOnZ = false;
    return;
  case ISD::SETULE:
    FCond = 7;
    BranchOnZ = true;
    return;
  case ISD::SETOGT:
  case ISD::SETGT:
    FCond = 7;
    BranchOnZ = false;
    return;
  default:
    llvm_unreachable("Unsupported RH850 float condition code");
  }
}

class RH850DAGToDAGISel : public SelectionDAGISel {
  const RH850Subtarget *Subtarget = nullptr;

  unsigned selectSignedDivOpcode(bool IsSigned) const {
    return Subtarget->hasFixedDiv()
               ? (IsSigned ? RH850::DIV32_rr : RH850::DIVU32_rr)
               : (IsSigned ? RH850::DIVQ32_rr : RH850::DIVQU32_rr);
  }

  bool matchFrameIndexAdd(SDValue Addr, unsigned AlignMask, bool Is23Bit,
                          SDValue &Base, SDValue &Offset) {
    if (Addr.getOpcode() != ISD::ADD)
      return false;
    SDLoc dl(Addr);
    auto fits = [&](int64_t Imm) {
      return (Imm & AlignMask) == 0 &&
             (Is23Bit ? isInt<23>(Imm) : isInt<16>(Imm));
    };
    for (unsigned Idx = 0; Idx < 2; ++Idx) {
      auto *FIN = dyn_cast<FrameIndexSDNode>(Addr.getOperand(Idx));
      auto *CN = dyn_cast<ConstantSDNode>(Addr.getOperand(1 - Idx));
      if (!FIN || !CN)
        continue;
      int64_t Imm = CN->getSExtValue();
      if (!fits(Imm))
        continue;
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
      Offset = CurDAG->getTargetConstant(Imm, dl, MVT::i32);
      return true;
    }
    return false;
  }

  void selectSimdWordAddr(const SDLoc &dl, SDValue Ptr, SDValue &Base,
                          SDValue &Off) {
    int64_t Disp = 0;
    Base = Ptr;
    if (Ptr.getOpcode() == ISD::ADD) {
      for (unsigned Idx = 0; Idx < 2; ++Idx) {
        if (auto *CN = dyn_cast<ConstantSDNode>(Ptr.getOperand(1 - Idx))) {
          int64_t Cand = CN->getSExtValue();
          if (isInt<16>(Cand) && (Cand & 3) == 0) {
            Base = Ptr.getOperand(Idx);
            Disp = Cand;
            break;
          }
        }
      }
    }
    if (auto *FIN = dyn_cast<FrameIndexSDNode>(Base))
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
    Off = CurDAG->getSignedTargetConstant(Disp, dl, MVT::i32);
  }

  SDNode *trySelectAlignedSimdMemOp(const SDLoc &dl, LSBaseSDNode *MN, EVT VT,
                                    SDValue StoreVal, SDValue &Base,
                                    int64_t &Off) {
    SDValue Ptr = MN->getBasePtr();
    Base = Ptr;
    Off = 0;
    if (Ptr.getOpcode() == ISD::ADD) {
      if (auto *CN = dyn_cast<ConstantSDNode>(Ptr.getOperand(1))) {
        int64_t CandOff = CN->getSExtValue();
        if (isInt<16>(CandOff) && isInt<16>(CandOff + 12) &&
            (CandOff & 3) == 0) {
          Base = Ptr.getOperand(0);
          Off = CandOff;
        }
      }
    }

    MachineMemOperand *MMO = MN->getMemOperand();
    const MachineFunction &MF = CurDAG->getMachineFunction();
    const MachineFrameInfo &MFI = MF.getFrameInfo();
    const bool CanRealign = Subtarget->getRegisterInfo()->canRealignStack(MF);
    Align EffAlign = MN->getAlign();

    auto capFromFI = [&](int FI) {
      if (MFI.isFixedObjectIndex(FI) || !CanRealign)
        EffAlign = std::min(EffAlign, Align(4));
      else
        EffAlign = std::min(EffAlign, MFI.getObjectAlign(FI));
    };

    if (auto *FIN = dyn_cast<FrameIndexSDNode>(Base)) {
      capFromFI(FIN->getIndex());
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
    } else {
      SmallVector<SDValue, 8> Worklist;
      Worklist.push_back(Base);
      unsigned Visited = 0;
      while (!Worklist.empty() && Visited < 16) {
        SDValue Cur = Worklist.pop_back_val();
        ++Visited;
        if (auto *FIN = dyn_cast<FrameIndexSDNode>(Cur)) {
          capFromFI(FIN->getIndex());
          if (EffAlign <= Align(4))
            break;
        } else if (Cur.getOpcode() == ISD::ADD || Cur.getOpcode() == ISD::OR) {
          Worklist.push_back(Cur.getOperand(0));
          Worklist.push_back(Cur.getOperand(1));
        }
      }

      if (const auto *PSV = MMO->getPseudoValue()) {
        if (const auto *FSPSV = dyn_cast<FixedStackPseudoSourceValue>(PSV)) {
          capFromFI(FSPSV->getFrameIndex());
        } else if (PSV->isStack()) {
          EffAlign = std::min(EffAlign, Align(4));
        }
      } else if (const Value *V = MMO->getValue()) {
        SmallVector<const Value *, 8> Objs;
        getUnderlyingObjects(V, Objs, /*LI=*/nullptr, /*MaxLookup=*/0);
        for (const Value *Obj : Objs) {
          if (const auto *Arg = dyn_cast<Argument>(Obj)) {
            if (Arg->hasByValAttr() || Arg->hasInAllocaAttr()) {
              EffAlign = std::min(EffAlign, Align(4));
              break;
            }
          } else if (const auto *AI = dyn_cast<AllocaInst>(Obj)) {
            if (!CanRealign) {
              EffAlign = std::min(EffAlign, Align(4));
              break;
            }
            EffAlign = std::min(EffAlign, AI->getAlign());
          }
        }
      }
    }

    SDValue Chain = MN->getChain();
    if (EffAlign >= Align(16) && isInt<16>(Off) && (Off & 15) == 0) {
      SDValue OffImm = CurDAG->getSignedTargetConstant(Off, dl, MVT::i32);
      SDNode *Res =
          StoreVal ? CurDAG->getMachineNode(RH850::STV_QW, dl, MVT::Other,
                                            {StoreVal, Base, OffImm, Chain})
                   : CurDAG->getMachineNode(RH850::LDV_QW, dl, VT, MVT::Other,
                                            Base, OffImm, Chain);
      CurDAG->setNodeMemRefs(cast<MachineSDNode>(Res), {MMO});
      return Res;
    }

    if (EffAlign >= Align(8) && isInt<16>(Off) && isInt<16>(Off + 8) &&
        (Off & 7) == 0) {
      SDValue Off0 = CurDAG->getSignedTargetConstant(Off, dl, MVT::i32);
      SDValue Off8 = CurDAG->getSignedTargetConstant(Off + 8, dl, MVT::i32);
      if (StoreVal) {
        SDNode *S0 = CurDAG->getMachineNode(
            RH850::STV_DW, dl, MVT::Other,
            {CurDAG->getTargetConstant(0, dl, MVT::i32), StoreVal, Base, Off0,
             Chain});
        CurDAG->setNodeMemRefs(cast<MachineSDNode>(S0), {MMO});
        SDNode *S1 = CurDAG->getMachineNode(
            RH850::STV_DW, dl, MVT::Other,
            {CurDAG->getTargetConstant(1, dl, MVT::i32), StoreVal, Base, Off8,
             SDValue(S0, 0)});
        CurDAG->setNodeMemRefs(cast<MachineSDNode>(S1), {MMO});
        return S1;
      }
      SDNode *L0 = CurDAG->getMachineNode(
          RH850::LDV_DW, dl, VT, MVT::Other,
          {CurDAG->getTargetConstant(1, dl, MVT::i32), Base, Off0, Chain});
      CurDAG->setNodeMemRefs(cast<MachineSDNode>(L0), {MMO});
      SDNode *L1 = CurDAG->getMachineNode(
          RH850::LDV_DW_LANE, dl, VT, MVT::Other,
          {SDValue(L0, 0), CurDAG->getTargetConstant(2, dl, MVT::i32), Base,
           Off8, SDValue(L0, 1)});
      CurDAG->setNodeMemRefs(cast<MachineSDNode>(L1), {MMO});
      return L1;
    }

    return nullptr;
  }

  SDNode *emitFloatCmp(const SDLoc &dl, ISD::CondCode CC, SDValue LHS,
                       SDValue RHS, bool &BranchOnZ, bool EmitTrfsr = true) {
    unsigned FCond = 0;
    mapRH850FloatCC(CC, FCond, BranchOnZ);

    SDValue FCondImm = CurDAG->getTargetConstant(FCond, dl, MVT::i32);
    unsigned CmpOpc = (LHS.getValueType() == MVT::f64) ? RH850::CMPF_D32
                                                       : RH850::CMPF_S32;
    SDNode *Cmp =
        CurDAG->getMachineNode(CmpOpc, dl, MVT::Glue, FCondImm, LHS, RHS);
    if (EmitTrfsr)
      return CurDAG->getMachineNode(RH850::TRFSR32, dl, MVT::Glue,
                                    SDValue(Cmp, 0));
    return Cmp;
  }

public:
  RH850DAGToDAGISel() = delete;
  RH850DAGToDAGISel(RH850TargetMachine &TM, CodeGenOptLevel OptLevel)
      : SelectionDAGISel(TM, OptLevel) {}

  bool runOnMachineFunction(MachineFunction &MF) override {
    Subtarget = &MF.getSubtarget<RH850Subtarget>();
    return SelectionDAGISel::runOnMachineFunction(MF);
  }

  SDNode *emitIntCmpZero(const SDLoc &dl, ISD::CondCode CC, SDValue LHS) {
    if ((CC == ISD::SETEQ || CC == ISD::SETNE || CC == ISD::SETLT ||
         CC == ISD::SETGE) &&
        LHS.getOpcode() == ISD::AND && LHS.hasOneUse() &&
        LHS.getValueType() == MVT::i32) {
      SDValue And0 = LHS.getOperand(0);
      SDValue And1 = LHS.getOperand(1);
      if (!isa<ConstantSDNode>(And0) && !isa<ConstantSDNode>(And1))
        return CurDAG->getMachineNode(RH850::TST16_rr, dl, MVT::Glue, And0,
                                      And1);
    }
    return CurDAG->getMachineNode(
        RH850::CMP16_ri, dl, MVT::Glue, LHS,
        CurDAG->getTargetConstant(0, dl, MVT::i32));
  }

  SDNode *emitIntCmp(const SDLoc &dl, ISD::CondCode CC, SDValue LHS,
                     SDValue RHS) {
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Imm = CN->getSExtValue();
      if (Imm == 0)
        return emitIntCmpZero(dl, CC, LHS);
      if (isInt<5>(Imm))
        return CurDAG->getMachineNode(
            RH850::CMP16_ri, dl, MVT::Glue, LHS,
            CurDAG->getTargetConstant(static_cast<uint32_t>(Imm), dl,
                                      MVT::i32));
    }
    return CurDAG->getMachineNode(RH850::CMP16_rr, dl, MVT::Glue, LHS, RHS);
  }

  SDNode *emitCMOV(const SDLoc &dl, EVT VT, unsigned CCImm, SDValue TVal,
                   SDValue FVal, SDValue Glue) {
    SDValue CC = CurDAG->getTargetConstant(CCImm, dl, MVT::i32);
    if (VT == MVT::f64)
      return CurDAG->getMachineNode(RH850::CMOV64_PSEUDO, dl, MVT::f64,
                                    {CC, TVal, FVal, Glue});
    if (auto *CN = dyn_cast<ConstantSDNode>(TVal)) {
      int64_t Imm = CN->getSExtValue();
      if (isInt<5>(Imm))
        return CurDAG->getMachineNode(
            RH850::CMOV32_rir, dl, VT,
            {CC, CurDAG->getTargetConstant(Imm, dl, MVT::i32), FVal, Glue});
    }
    return CurDAG->getMachineNode(RH850::CMOV32_rrr, dl, VT,
                                  {CC, TVal, FVal, Glue});
  }

  SDNode *trySelectBINS(SDNode *N, const SDLoc &dl) {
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
      if (Pos > 31 || Width == 0 || Pos + Width > 32)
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
              } else if (Pos + Width == 32) {
                SrcVal = ShOp;
              }
            }
          }
        }
      }
      if (!SrcVal)
        continue;

      return CurDAG->getMachineNode(
          RH850::BINS32, dl, MVT::i32,
          {MaybeAnd.getOperand(0), SrcVal,
           CurDAG->getTargetConstant(Pos, dl, MVT::i32),
           CurDAG->getTargetConstant(Width, dl, MVT::i32)});
    }
    return nullptr;
  }

  bool SelectFIAddrImpl(SDValue Addr, SDValue &Base, SDValue &Offset,
                        unsigned AlignMask, bool Is23Bit) {
    SDLoc dl(Addr);
    if (auto *FIN = dyn_cast<FrameIndexSDNode>(Addr)) {
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
      Offset = CurDAG->getTargetConstant(0, dl, MVT::i32);
      return true;
    }
    return matchFrameIndexAdd(Addr, AlignMask, Is23Bit, Base, Offset);
  }

  bool SelectFIAddr(SDValue Addr, SDValue &Base, SDValue &Offset) {
    return SelectFIAddrImpl(Addr, Base, Offset, 0, false);
  }
  bool SelectFIAddrEven(SDValue Addr, SDValue &Base, SDValue &Offset) {
    return SelectFIAddrImpl(Addr, Base, Offset, 1, false);
  }
  bool SelectFIAddrWord(SDValue Addr, SDValue &Base, SDValue &Offset) {
    return SelectFIAddrImpl(Addr, Base, Offset, 3, true);
  }

  bool SelectSdaAddrImpl(SDValue Addr, SDValue &OutSym, bool EvenOnly) {
    SDLoc dl(Addr);
    SDValue SdaNode = Addr;
    int64_t ExtraOff = 0;
    if (Addr.getOpcode() == ISD::ADD) {
      if (auto *CN = dyn_cast<ConstantSDNode>(Addr.getOperand(1))) {
        SdaNode = Addr.getOperand(0);
        ExtraOff = CN->getSExtValue();
      } else if (auto *CN = dyn_cast<ConstantSDNode>(Addr.getOperand(0))) {
        SdaNode = Addr.getOperand(1);
        ExtraOff = CN->getSExtValue();
      } else {
        return false;
      }
    }
    if (SdaNode.getOpcode() != RH850ISD::SDA)
      return false;
    auto *GA = dyn_cast<GlobalAddressSDNode>(SdaNode.getOperand(0));
    if (!GA)
      return false;
    int64_t TotalOff = GA->getOffset() + ExtraOff;
    if (!isInt<16>(TotalOff))
      return false;
    if (EvenOnly) {
      if ((TotalOff & 1) != 0)
        return false;
      const GlobalValue *GV = GA->getGlobal();
      if (GV->getPointerAlignment(CurDAG->getDataLayout()) < Align(2))
        return false;
    }
    if (ExtraOff == 0)
      OutSym = SdaNode.getOperand(0);
    else
      OutSym = CurDAG->getTargetGlobalAddress(GA->getGlobal(), dl, MVT::i32,
                                              TotalOff);
    return true;
  }

  bool SelectSdaAddr(SDValue Addr, SDValue &OutSym) {
    return SelectSdaAddrImpl(Addr, OutSym, /*EvenOnly=*/false);
  }

  bool SelectSdaAddrEven(SDValue Addr, SDValue &OutSym) {
    return SelectSdaAddrImpl(Addr, OutSym, /*EvenOnly=*/true);
  }

  SDNode *emitImm32(const SDLoc &dl, EVT VT, uint32_t Bits) {
    int32_t SBits = static_cast<int32_t>(Bits);
    if (isInt<5>(SBits))
      return CurDAG->getMachineNode(
          RH850::MOV16_ri, dl, VT,
          CurDAG->getTargetConstant(SBits, dl, MVT::i32));
    if (isInt<16>(SBits))
      return CurDAG->getMachineNode(
          RH850::MOVEA32_ri, dl, VT, CurDAG->getRegister(RH850::R0, MVT::i32),
          CurDAG->getTargetConstant(SBits, dl, MVT::i32));
    if ((Bits & 0xFFFFu) == 0 && Bits != 0)
      return CurDAG->getMachineNode(
          RH850::MOVHI32_ri, dl, VT, CurDAG->getRegister(RH850::R0, MVT::i32),
          CurDAG->getTargetConstant((Bits >> 16) & 0xFFFFu, dl, MVT::i32));
    return CurDAG->getMachineNode(
        RH850::MOV48_ri, dl, VT, CurDAG->getTargetConstant(Bits, dl, MVT::i32));
  }

  void Select(SDNode *N) override {
    if (N->isMachineOpcode()) {
      N->setNodeId(-1);
      return;
    }

    SDLoc dl(N);
    switch (N->getOpcode()) {
    case ISD::FrameIndex: {
      int FI = cast<FrameIndexSDNode>(N)->getIndex();
      SDValue TFI = CurDAG->getTargetFrameIndex(FI, MVT::i32);
      SDValue Zero = CurDAG->getTargetConstant(0, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::MOVEA32_ri, dl, MVT::i32,
                                            TFI, Zero));
      return;
    }
    case ISD::SDIV:
    case ISD::UDIV:
    case ISD::SREM:
    case ISD::UREM: {
      bool IsSigned =
          (N->getOpcode() == ISD::SDIV || N->getOpcode() == ISD::SREM);
      bool IsRem =
          (N->getOpcode() == ISD::SREM || N->getOpcode() == ISD::UREM);
      unsigned Opc = selectSignedDivOpcode(IsSigned);
      SDNode *Div = CurDAG->getMachineNode(
          Opc, dl, MVT::i32, MVT::i32, N->getOperand(1), N->getOperand(0));
      ReplaceUses(SDValue(N, 0), SDValue(Div, IsRem ? 1 : 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::SDIVREM:
    case ISD::UDIVREM: {
      bool IsSigned = (N->getOpcode() == ISD::SDIVREM);
      unsigned Opc = selectSignedDivOpcode(IsSigned);
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::i32, MVT::i32,
                                            N->getOperand(1),
                                            N->getOperand(0)));
      return;
    }
    case ISD::SMUL_LOHI:
    case ISD::UMUL_LOHI: {
      unsigned Opc = (N->getOpcode() == ISD::SMUL_LOHI) ? RH850::MUL32_rrr
                                                        : RH850::MULU32_rrr;
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::i32, MVT::i32,
                                            N->getOperand(0),
                                            N->getOperand(1)));
      return;
    }
    case ISD::MULHS:
    case ISD::MULHU: {
      unsigned Opc = (N->getOpcode() == ISD::MULHS) ? RH850::MUL32_rrr
                                                     : RH850::MULU32_rrr;
      SDNode *Mul = CurDAG->getMachineNode(Opc, dl, MVT::i32, MVT::i32,
                                           N->getOperand(0), N->getOperand(1));
      ReplaceUses(SDValue(N, 0), SDValue(Mul, 1));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::ADDC: {
      if (auto *CN = dyn_cast<ConstantSDNode>(N->getOperand(1))) {
        int64_t Imm = CN->getSExtValue();
        if (isInt<16>(Imm)) {
          ReplaceNode(N, CurDAG->getMachineNode(
                             RH850::ADDI32_ri, dl, MVT::i32, MVT::Glue,
                             N->getOperand(0),
                             CurDAG->getTargetConstant(Imm, dl, MVT::i32)));
          return;
        }
      }
      ReplaceNode(N, CurDAG->getMachineNode(RH850::ADD16_rr, dl, MVT::i32,
                                            MVT::Glue, N->getOperand(0),
                                            N->getOperand(1)));
      return;
    }
    case ISD::SUBC: {
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SUB16_rr, dl, MVT::i32,
                                            MVT::Glue, N->getOperand(0),
                                            N->getOperand(1)));
      return;
    }
    case ISD::ADDE: {
      if (!N->hasAnyUseOfValue(1)) {
        SDValue Glue = N->getOperand(2);
        SDNode *Addc = Glue.getNode();
        if (Addc && Addc->getOpcode() == ISD::ADDC && Glue.getResNo() == 1 &&
            Glue.hasOneUse()) {
          SDValue LoOps[2] = {Addc->getOperand(0), Addc->getOperand(1)};
          SDValue HiOps[2] = {N->getOperand(0), N->getOperand(1)};
          for (unsigned i = 0; i < 2; ++i) {
            for (unsigned j = 0; j < 2; ++j) {
              SDValue MulLo = LoOps[i];
              SDValue MulHi = HiOps[j];
              if (MulLo.getNode() != MulHi.getNode() ||
                  MulLo.getResNo() != 0 || MulHi.getResNo() != 1)
                continue;
              SDNode *Mul = MulLo.getNode();
              if (Mul->getOpcode() != ISD::SMUL_LOHI &&
                  Mul->getOpcode() != ISD::UMUL_LOHI)
                continue;
              if (!MulLo.hasOneUse() || !MulHi.hasOneUse())
                continue;
              bool IsSigned = (Mul->getOpcode() == ISD::SMUL_LOHI);
              SDValue AccLo = LoOps[1 - i];
              SDValue AccHi = HiOps[1 - j];
              SDNode *AccPair = CurDAG->getMachineNode(
                  TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
                  {CurDAG->getTargetConstant(RH850::GPR64RegClassID, dl,
                                             MVT::i32),
                   AccLo, CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32),
                   AccHi, CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)});
              SDNode *Mac = CurDAG->getMachineNode(
                  IsSigned ? RH850::MAC32 : RH850::MACU32, dl, MVT::Untyped,
                  {Mul->getOperand(0), Mul->getOperand(1),
                   SDValue(AccPair, 0)});
              SDNode *ResLo = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32)});
              SDNode *ResHi = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)});
              ReplaceUses(SDValue(Addc, 0), SDValue(ResLo, 0));
              ReplaceUses(SDValue(N, 0), SDValue(ResHi, 0));
              CurDAG->RemoveDeadNode(N);
              return;
            }
          }
        }
      }
      SDValue CC = CurDAG->getTargetConstant(0x1, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::ADF32_rrr, dl, MVT::i32, MVT::Glue,
                         {CC, N->getOperand(1), N->getOperand(0),
                          N->getOperand(2)}));
      return;
    }
    case ISD::SUBE: {
      SDValue CC = CurDAG->getTargetConstant(0x1, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::SBF32_rrr, dl, MVT::i32, MVT::Glue,
                         {CC, N->getOperand(1), N->getOperand(0),
                          N->getOperand(2)}));
      return;
    }
    case ISD::CTLZ_ZERO_UNDEF:
    case ISD::CTTZ_ZERO_UNDEF: {
      unsigned SchOpc = (N->getOpcode() == ISD::CTLZ_ZERO_UNDEF)
                            ? RH850::SCH1L32_r
                            : RH850::SCH1R32_r;
      SDNode *Sch =
          CurDAG->getMachineNode(SchOpc, dl, MVT::i32, N->getOperand(0));
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::ADDI32_ri, dl, MVT::i32, SDValue(Sch, 0),
                         CurDAG->getTargetConstant(-1, dl, MVT::i32)));
      return;
    }
    case ISD::CTLZ:
    case ISD::CTTZ: {
      unsigned SchOpc =
          (N->getOpcode() == ISD::CTLZ) ? RH850::SCH1L32_r : RH850::SCH1R32_r;
      SDNode *Sch =
          CurDAG->getMachineNode(SchOpc, dl, MVT::i32, N->getOperand(0));
      SDNode *Sub1 = CurDAG->getMachineNode(
          RH850::ADDI32_ri, dl, MVT::i32, MVT::Glue, SDValue(Sch, 0),
          CurDAG->getTargetConstant(-1, dl, MVT::i32));
      SDNode *C32 = emitImm32(dl, MVT::i32, 32);
      SDValue CC_S = CurDAG->getTargetConstant(0x4, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::CMOV32_rrr, dl, MVT::i32,
                         {CC_S, SDValue(C32, 0), SDValue(Sub1, 0),
                          SDValue(Sub1, 1)}));
      return;
    }
    case ISD::SELECT: {
      EVT VT = N->getValueType(0);
      SDNode *Cmp = emitIntCmpZero(dl, ISD::SETNE, N->getOperand(0));
      ReplaceNode(N, emitCMOV(dl, VT, 0xA, N->getOperand(1), N->getOperand(2),
                              SDValue(Cmp, 0)));
      return;
    }
    case ISD::ConstantFP: {
      auto *CFP = cast<ConstantFPSDNode>(N);
      if (N->getValueType(0) == MVT::f64) {
        uint64_t Bits =
            CFP->getValueAPF().bitcastToAPInt().getZExtValue();
        uint32_t LoBits = static_cast<uint32_t>(Bits);
        uint32_t HiBits = static_cast<uint32_t>(Bits >> 32);
        auto makeConst32 = [&](uint32_t W) -> SDValue {
          return SDValue(emitImm32(dl, MVT::i32, W), 0);
        };
        SDValue Lo = makeConst32(LoBits);
        SDValue Hi = makeConst32(HiBits);
        SDValue Ops[] = {
            CurDAG->getTargetConstant(RH850::GPR64RegClassID, dl, MVT::i32),
            Lo,
            CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32),
            Hi,
            CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)};
        ReplaceNode(N, CurDAG->getMachineNode(TargetOpcode::REG_SEQUENCE, dl,
                                              MVT::f64, Ops));
        return;
      }
      uint32_t Bits = static_cast<uint32_t>(
          CFP->getValueAPF().bitcastToAPInt().getZExtValue());
      ReplaceNode(N, emitImm32(dl, MVT::f32, Bits));
      return;
    }
    case RH850ISD::BUILD_F64: {
      SDValue Ops[] = {
          CurDAG->getTargetConstant(RH850::GPR64RegClassID, dl, MVT::i32),
          N->getOperand(0),
          CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32),
          N->getOperand(1),
          CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)};
      ReplaceNode(N, CurDAG->getMachineNode(TargetOpcode::REG_SEQUENCE, dl,
                                            MVT::f64, Ops));
      return;
    }
    case RH850ISD::SPLIT_F64: {
      SDValue Src = N->getOperand(0);
      if (!SDValue(N, 0).use_empty()) {
        SDNode *Lo = CurDAG->getMachineNode(
            TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
            {Src, CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32)});
        ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      }
      if (!SDValue(N, 1).use_empty()) {
        SDNode *Hi = CurDAG->getMachineNode(
            TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
            {Src, CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)});
        ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
      }
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case RH850ISD::SINT64_TO_F64:
    case RH850ISD::UINT64_TO_F64: {
      unsigned Opc = (N->getOpcode() == RH850ISD::SINT64_TO_F64)
                         ? RH850::CVTF_LD32_r
                         : RH850::CVTF_ULD32_r;
      SDNode *SrcPair = CurDAG->getMachineNode(
          TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
          {CurDAG->getTargetConstant(RH850::GPR64RegClassID, dl, MVT::i32),
           N->getOperand(0),
           CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32),
           N->getOperand(1),
           CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)});
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::f64,
                                            SDValue(SrcPair, 0)));
      return;
    }
    case RH850ISD::F64_TO_SINT64:
    case RH850ISD::F64_TO_UINT64: {
      unsigned Opc = (N->getOpcode() == RH850ISD::F64_TO_SINT64)
                         ? RH850::TRNCF_DL32_r
                         : RH850::TRNCF_DUL32_r;
      SDNode *Conv =
          CurDAG->getMachineNode(Opc, dl, MVT::Untyped, N->getOperand(0));
      SDNode *Lo = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Conv, 0),
           CurDAG->getTargetConstant(RH850::sub_even, dl, MVT::i32)});
      SDNode *Hi = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Conv, 0),
           CurDAG->getTargetConstant(RH850::sub_odd, dl, MVT::i32)});
      ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::OR: {
      if (SDNode *Bins = trySelectBINS(N, dl)) {
        ReplaceNode(N, Bins);
        return;
      }
      break;
    }
    case ISD::LOAD: {
      auto *LD = cast<LoadSDNode>(N);
      EVT VT = N->getValueType(0);
      if (LD->isUnindexed() && (VT == MVT::i32 || VT == MVT::f32 || VT == MVT::f64)) {
        SDValue Base, Off;
        if (VT == MVT::f64 && SelectFIAddrWord(LD->getBasePtr(), Base, Off)) {
          MachineSDNode *Res = CurDAG->getMachineNode(
              RH850::LD48_dw, dl, VT, MVT::Other, {Base, Off, LD->getChain()});
          CurDAG->setNodeMemRefs(Res, {LD->getMemOperand()});
          ReplaceNode(N, Res);
          return;
        }
        if (VT != MVT::f64) {
          EVT MemVT = LD->getMemoryVT();
          ISD::LoadExtType Ext = LD->getExtensionType();
          unsigned Opc = 0;
          bool EvenOnly = false;
          if (MemVT == MVT::i32 || VT == MVT::f32) {
            Opc = RH850::LD32_w;
            EvenOnly = true;
          } else if (MemVT == MVT::i8) {
            Opc = (Ext == ISD::SEXTLOAD) ? RH850::LD32_b : RH850::LD32_bu;
          } else if (MemVT == MVT::i16) {
            Opc = (Ext == ISD::SEXTLOAD) ? RH850::LD32_h : RH850::LD32_hu;
            EvenOnly = true;
          }
          if (Opc && (EvenOnly ? SelectFIAddrEven(LD->getBasePtr(), Base, Off)
                               : SelectFIAddr(LD->getBasePtr(), Base, Off))) {
            MachineSDNode *Res = CurDAG->getMachineNode(
                Opc, dl, VT, MVT::Other, {Base, Off, LD->getChain()});
            CurDAG->setNodeMemRefs(Res, {LD->getMemOperand()});
            ReplaceNode(N, Res);
            return;
          }
        }
      }
      if (Subtarget->hasSIMD() && (VT == MVT::v4f32 || VT == MVT::v4i32)) {
        SDValue Base;
        int64_t Off = 0;
        if (SDNode *Res =
                trySelectAlignedSimdMemOp(dl, LD, VT, SDValue(), Base, Off)) {
          ReplaceNode(N, Res);
          return;
        }
        MachineMemOperand *MMO = LD->getMemOperand();
        SDNode *L0 = CurDAG->getMachineNode(
            RH850::LDV_W, dl, VT, MVT::Other,
            {CurDAG->getTargetConstant(1, dl, MVT::i32), Base,
             CurDAG->getSignedTargetConstant(Off, dl, MVT::i32),
             LD->getChain()});
        CurDAG->setNodeMemRefs(cast<MachineSDNode>(L0), {MMO});
        SDValue Val(L0, 0), CurChain(L0, 1);
        for (unsigned Lane = 1; Lane < 4; ++Lane) {
          SDNode *Ln = CurDAG->getMachineNode(
              RH850::LDV_W_LANE, dl, VT, MVT::Other,
              {Val, CurDAG->getTargetConstant(1u << Lane, dl, MVT::i32), Base,
               CurDAG->getSignedTargetConstant(
                   Off + static_cast<int64_t>(Lane * 4), dl, MVT::i32),
               CurChain});
          CurDAG->setNodeMemRefs(cast<MachineSDNode>(Ln), {MMO});
          Val = SDValue(Ln, 0);
          CurChain = SDValue(Ln, 1);
        }
        ReplaceUses(SDValue(N, 0), Val);
        ReplaceUses(SDValue(N, 1), CurChain);
        CurDAG->RemoveDeadNode(N);
        return;
      }
      break;
    }
    case ISD::STORE: {
      auto *ST = cast<StoreSDNode>(N);
      EVT MemVT = ST->getMemoryVT();
      if (ST->isUnindexed()) {
        SDValue Base, Off;
        if (MemVT == MVT::f64 && SelectFIAddrWord(ST->getBasePtr(), Base, Off)) {
          MachineSDNode *Res = CurDAG->getMachineNode(
              RH850::ST48_dw, dl, MVT::Other, {ST->getValue(), Base, Off, ST->getChain()});
          CurDAG->setNodeMemRefs(Res, {ST->getMemOperand()});
          ReplaceNode(N, Res);
          return;
        }
        if (MemVT == MVT::i8 || MemVT == MVT::i16 || MemVT == MVT::i32 || MemVT == MVT::f32) {
          unsigned Opc = RH850::ST32_w;
          bool EvenOnly = true;
          if (MemVT == MVT::i8) {
            Opc = RH850::ST32_b;
            EvenOnly = false;
          } else if (MemVT == MVT::i16) {
            Opc = RH850::ST32_h;
          }
          if (EvenOnly ? SelectFIAddrEven(ST->getBasePtr(), Base, Off)
                       : SelectFIAddr(ST->getBasePtr(), Base, Off)) {
            MachineSDNode *Res = CurDAG->getMachineNode(
                Opc, dl, MVT::Other, {ST->getValue(), Base, Off, ST->getChain()});
            CurDAG->setNodeMemRefs(Res, {ST->getMemOperand()});
            ReplaceNode(N, Res);
            return;
          }
        }
      }
      EVT VT = ST->getValue().getValueType();
      if (Subtarget->hasSIMD() && (VT == MVT::v4f32 || VT == MVT::v4i32)) {
        SDValue Val = ST->getValue();
        SDValue Base;
        int64_t Off = 0;
        if (SDNode *Res =
                trySelectAlignedSimdMemOp(dl, ST, VT, Val, Base, Off)) {
          ReplaceNode(N, Res);
          return;
        }
        MachineMemOperand *MMO = ST->getMemOperand();
        SDValue CurChain = ST->getChain();
        for (unsigned Lane = 0; Lane < 4; ++Lane) {
          SDNode *Sn = CurDAG->getMachineNode(
              RH850::STV_W, dl, MVT::Other,
              {CurDAG->getTargetConstant(Lane, dl, MVT::i32), Val, Base,
               CurDAG->getSignedTargetConstant(
                   Off + static_cast<int64_t>(Lane * 4), dl, MVT::i32),
               CurChain});
          CurDAG->setNodeMemRefs(cast<MachineSDNode>(Sn), {MMO});
          CurChain = SDValue(Sn, 0);
        }
        ReplaceUses(SDValue(N, 0), CurChain);
        CurDAG->RemoveDeadNode(N);
        return;
      }
      break;
    }
    case ISD::VECTOR_SHUFFLE: {
      EVT VT = N->getValueType(0);
      if (Subtarget->hasSIMD() && (VT == MVT::v4f32 || VT == MVT::v4i32)) {
        auto *SVN = cast<ShuffleVectorSDNode>(N);
        SDValue Op0 = N->getOperand(0);
        SDValue Op1 = N->getOperand(1);
        if (Op1.isUndef())
          Op1 = Op0;
        unsigned Imm12 = 0;
        for (unsigned i = 0; i < 4; ++i) {
          int Idx = SVN->getMaskElt(i);
          unsigned Sel = (Idx < 0) ? 0u : static_cast<unsigned>(Idx & 7);
          Imm12 |= (Sel << (i * 3));
        }
        ReplaceNode(N, CurDAG->getMachineNode(
                           RH850::SHFLV_W4, dl, VT,
                           CurDAG->getTargetConstant(Imm12, dl, MVT::i32), Op0,
                           Op1));
        return;
      }
      break;
    }
    case RH850ISD::LDV_W: {
      SDValue Chain = N->getOperand(0);
      SDValue Mask = N->getOperand(1);
      SDValue Base, Off;
      selectSimdWordAddr(dl, N->getOperand(2), Base, Off);
      MachineSDNode *Res = CurDAG->getMachineNode(
          RH850::LDV_W, dl, N->getValueType(0), MVT::Other,
          {Mask, Base, Off, Chain});
      CurDAG->setNodeMemRefs(Res, {cast<MemSDNode>(N)->getMemOperand()});
      ReplaceNode(N, Res);
      return;
    }
    case RH850ISD::LDV_W_LANE: {
      SDValue Chain = N->getOperand(0);
      SDValue Vec = N->getOperand(1);
      SDValue Mask = N->getOperand(2);
      SDValue Base, Off;
      selectSimdWordAddr(dl, N->getOperand(3), Base, Off);
      MachineSDNode *Res = CurDAG->getMachineNode(
          RH850::LDV_W_LANE, dl, N->getValueType(0), MVT::Other,
          {Vec, Mask, Base, Off, Chain});
      CurDAG->setNodeMemRefs(Res, {cast<MemSDNode>(N)->getMemOperand()});
      ReplaceNode(N, Res);
      return;
    }
    case RH850ISD::STV_W: {
      SDValue Chain = N->getOperand(0);
      SDValue Lane = N->getOperand(1);
      SDValue Vec = N->getOperand(2);
      SDValue Base, Off;
      selectSimdWordAddr(dl, N->getOperand(3), Base, Off);
      MachineSDNode *Res = CurDAG->getMachineNode(
          RH850::STV_W, dl, MVT::Other, {Lane, Vec, Base, Off, Chain});
      CurDAG->setNodeMemRefs(Res, {cast<MemSDNode>(N)->getMemOperand()});
      ReplaceNode(N, Res);
      return;
    }
    case RH850ISD::BR_CC: {
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);

      SDNode *Cmp = emitIntCmp(dl, CC, LHS, RHS);

      unsigned Opc = 0;
      switch (CC) {
      case ISD::SETEQ:
        Opc = RH850::BEQ16;
        break;
      case ISD::SETNE:
        Opc = RH850::BNE16;
        break;
      case ISD::SETLT:
        Opc = RH850::BLT16;
        break;
      case ISD::SETGE:
        Opc = RH850::BGE16;
        break;
      case ISD::SETULT:
        Opc = RH850::BLTU16;
        break;
      case ISD::SETUGE:
        Opc = RH850::BGEU16;
        break;
      default:
        llvm_unreachable("Unsupported RH850 BR_CC condition code");
      }

      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::Other,
                                            {Dest, Chain, SDValue(Cmp, 0)}));
      return;
    }
    case RH850ISD::SETCC: {
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(0))->getZExtValue());
      SDValue LHS = N->getOperand(1);
      SDValue RHS = N->getOperand(2);

      SDNode *Cmp = emitIntCmp(dl, CC, LHS, RHS);
      SDValue CCImm =
          CurDAG->getTargetConstant(mapRH850IntCC(CC), dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF32, dl, MVT::i32,
                                            CCImm, SDValue(Cmp, 0)));
      return;
    }
    case RH850ISD::SELECT_CC: {
      EVT VT = N->getValueType(0);
      SDValue LHS = N->getOperand(0);
      SDValue RHS = N->getOperand(1);
      SDValue TVal = N->getOperand(2);
      SDValue FVal = N->getOperand(3);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(4))->getZExtValue());

      SDNode *Cmp = emitIntCmp(dl, CC, LHS, RHS);
      ReplaceNode(N, emitCMOV(dl, VT, mapRH850IntCC(CC), TVal, FVal,
                              SDValue(Cmp, 0)));
      return;
    }
    case RH850ISD::FBR_CC: {
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);

      bool BranchOnZ = true;
      SDNode *Flag = emitFloatCmp(dl, CC, LHS, RHS, BranchOnZ);
      unsigned BrOpc = BranchOnZ ? RH850::BEQ16 : RH850::BNE16;
      ReplaceNode(N, CurDAG->getMachineNode(BrOpc, dl, MVT::Other,
                                            {Dest, Chain, SDValue(Flag, 0)}));
      return;
    }
    case RH850ISD::FSETCC: {
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(0))->getZExtValue());
      SDValue LHS = N->getOperand(1);
      SDValue RHS = N->getOperand(2);

      bool BranchOnZ = true;
      SDNode *Flag = emitFloatCmp(dl, CC, LHS, RHS, BranchOnZ);
      unsigned SetfCC = BranchOnZ ? 0x2 : 0xA;
      SDValue CCImm = CurDAG->getTargetConstant(SetfCC, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF32, dl, MVT::i32,
                                            CCImm, SDValue(Flag, 0)));
      return;
    }
    case RH850ISD::FSELECT_CC: {
      EVT VT = N->getValueType(0);
      SDValue LHS = N->getOperand(0);
      SDValue RHS = N->getOperand(1);
      SDValue TVal = N->getOperand(2);
      SDValue FVal = N->getOperand(3);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(4))->getZExtValue());

      bool BranchOnZ = true;
      SDNode *Cmp =
          emitFloatCmp(dl, CC, LHS, RHS, BranchOnZ, /*EmitTrfsr=*/false);
      if (!BranchOnZ)
        std::swap(TVal, FVal);

      SDValue FCBit0 = CurDAG->getTargetConstant(0, dl, MVT::i32);
      unsigned CmovOpc =
          (VT == MVT::f64) ? RH850::CMOVF_D32 : RH850::CMOVF_S32;
      ReplaceNode(N, CurDAG->getMachineNode(
                         CmovOpc, dl, VT,
                         {FCBit0, TVal, FVal, SDValue(Cmp, 0)}));
      return;
    }
    default:
      break;
    }

    SelectCode(N);
  }

#include "RH850GenDAGISel.inc"
};

class RH850DAGToDAGISelLegacy : public SelectionDAGISelLegacy {
public:
  static char ID;
  explicit RH850DAGToDAGISelLegacy(RH850TargetMachine &TM,
                                   CodeGenOptLevel OptLevel)
      : SelectionDAGISelLegacy(
            ID, std::make_unique<RH850DAGToDAGISel>(TM, OptLevel)) {}
};

char RH850DAGToDAGISelLegacy::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(RH850DAGToDAGISelLegacy, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createRH850ISelDag(RH850TargetMachine &TM,
                                       CodeGenOptLevel OptLevel) {
  return new RH850DAGToDAGISelLegacy(TM, OptLevel);
}
