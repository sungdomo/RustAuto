//===-- TriCoreISelDAGToDAG.cpp - TriCore DAG-to-DAG Inst Selector --------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCore.h"
#include "TriCoreSubtarget.h"
#include "TriCoreTargetMachine.h"
#include "llvm/CodeGen/SelectionDAGISel.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;

#define DEBUG_TYPE "tricore-isel"
#define PASS_NAME "TriCore DAG->DAG Pattern Instruction Selection"

namespace {

class TriCoreDAGToDAGISel : public SelectionDAGISel {
  const TriCoreSubtarget *Subtarget = nullptr;

public:
  TriCoreDAGToDAGISel() = delete;
  TriCoreDAGToDAGISel(TriCoreTargetMachine &TM, CodeGenOptLevel OptLevel)
      : SelectionDAGISel(TM, OptLevel) {}

  bool runOnMachineFunction(MachineFunction &MF) override {
    Subtarget = &MF.getSubtarget<TriCoreSubtarget>();
    return SelectionDAGISel::runOnMachineFunction(MF);
  }

  bool SelectFIBase(SDValue Addr, SDValue &Base) {
    if (auto *FIN = dyn_cast<FrameIndexSDNode>(Addr)) {
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
      return true;
    }
    return false;
  }

  bool SelectBool01(SDValue N, SDValue &Out) {
    if (N.getOpcode() == TriCoreISD::SETCC ||
        CurDAG->MaskedValueIsZero(N, APInt::getBitsSetFrom(32, 1))) {
      Out = N;
      return true;
    }
    return false;
  }

  bool SelectFIAddr(SDValue Addr, SDValue &Base, SDValue &Offset,
                    bool AllowSimm16 = false) {
    auto fitsOffset = [AllowSimm16](int64_t Imm) {
      return AllowSimm16 ? isInt<16>(Imm) : isInt<10>(Imm);
    };
    SDLoc dl(Addr);
    if (auto *FIN = dyn_cast<FrameIndexSDNode>(Addr)) {
      Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
      Offset = CurDAG->getTargetConstant(0, dl, MVT::i32);
      return true;
    }
    if (Addr.getOpcode() == ISD::ADD) {
      if (auto *FIN = dyn_cast<FrameIndexSDNode>(Addr.getOperand(0))) {
        if (auto *CN = dyn_cast<ConstantSDNode>(Addr.getOperand(1))) {
          int64_t Imm = CN->getSExtValue();
          if (fitsOffset(Imm)) {
            Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
            Offset = CurDAG->getTargetConstant(Imm, dl, MVT::i32);
            return true;
          }
        }
      }
      if (auto *FIN = dyn_cast<FrameIndexSDNode>(Addr.getOperand(1))) {
        if (auto *CN = dyn_cast<ConstantSDNode>(Addr.getOperand(0))) {
          int64_t Imm = CN->getSExtValue();
          if (fitsOffset(Imm)) {
            Base = CurDAG->getTargetFrameIndex(FIN->getIndex(), MVT::i32);
            Offset = CurDAG->getTargetConstant(Imm, dl, MVT::i32);
            return true;
          }
        }
      }
    }
    return false;
  }

private:
  enum class StaticAddrKind { None, ABS18, SDA0, SDA1, SDA8, SDA9, HiLo };

  struct StaticMemOpcodes {
    unsigned Abs;
    unsigned Sda0;
    unsigned Sda1;
    unsigned Sda8;
    unsigned Sda9;
    unsigned Lo;
  };

  struct CmpOpcodes {
    unsigned ImmWidth;
    unsigned EqImm, NeImm, LtImm, GeImm, LtuImm, GeuImm;
    unsigned EqReg, NeReg, LtReg, GeReg, LtuReg, GeuReg;
    const char *UnsupportedMsg;
  };

  MachineSDNode *selectIntCmp(const SDLoc &dl, ISD::CondCode CC, SDValue LHS,
                              SDValue RHS, const CmpOpcodes &Opcodes, MVT ResVT,
                              ArrayRef<SDValue> ExtraOps = {}) {
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t SImm = CN->getSExtValue();
      uint64_t UImm = CN->getZExtValue();
      unsigned ImmOpc = 0;
      uint64_t ImmVal = 0;
      switch (CC) {
      case ISD::SETEQ:
        if (isIntN(Opcodes.ImmWidth, SImm)) {
          ImmOpc = Opcodes.EqImm;
          ImmVal = static_cast<uint64_t>(SImm);
        }
        break;
      case ISD::SETNE:
        if (isIntN(Opcodes.ImmWidth, SImm)) {
          ImmOpc = Opcodes.NeImm;
          ImmVal = static_cast<uint64_t>(SImm);
        }
        break;
      case ISD::SETLT:
        if (isIntN(Opcodes.ImmWidth, SImm)) {
          ImmOpc = Opcodes.LtImm;
          ImmVal = static_cast<uint64_t>(SImm);
        }
        break;
      case ISD::SETGE:
        if (isIntN(Opcodes.ImmWidth, SImm)) {
          ImmOpc = Opcodes.GeImm;
          ImmVal = static_cast<uint64_t>(SImm);
        }
        break;
      case ISD::SETULT:
        if (isUIntN(Opcodes.ImmWidth, UImm)) {
          ImmOpc = Opcodes.LtuImm;
          ImmVal = UImm;
        }
        break;
      case ISD::SETUGE:
        if (isUIntN(Opcodes.ImmWidth, UImm)) {
          ImmOpc = Opcodes.GeuImm;
          ImmVal = UImm;
        }
        break;
      default:
        break;
      }
      if (ImmOpc) {
        SmallVector<SDValue, 4> Ops = {
            LHS, CurDAG->getTargetConstant(static_cast<uint32_t>(ImmVal), dl,
                                           MVT::i32)};
        Ops.append(ExtraOps.begin(), ExtraOps.end());
        return CurDAG->getMachineNode(ImmOpc, dl, ResVT, Ops);
      }
    }

    unsigned RegOpc = 0;
    switch (CC) {
    case ISD::SETEQ:
      RegOpc = Opcodes.EqReg;
      break;
    case ISD::SETNE:
      RegOpc = Opcodes.NeReg;
      break;
    case ISD::SETLT:
      RegOpc = Opcodes.LtReg;
      break;
    case ISD::SETGE:
      RegOpc = Opcodes.GeReg;
      break;
    case ISD::SETULT:
      RegOpc = Opcodes.LtuReg;
      break;
    case ISD::SETUGE:
      RegOpc = Opcodes.GeuReg;
      break;
    default:
      llvm_unreachable(Opcodes.UnsupportedMsg);
    }

    SmallVector<SDValue, 4> Ops = {LHS, RHS};
    Ops.append(ExtraOps.begin(), ExtraOps.end());
    return CurDAG->getMachineNode(RegOpc, dl, ResVT, Ops);
  }

  SDNode *trySelectBitTestBranch(const SDLoc &dl, ISD::CondCode CC, SDValue LHS,
                                 SDValue RHS, SDValue Dest, SDValue Chain) {
    if (CC != ISD::SETEQ && CC != ISD::SETNE)
      return nullptr;
    if (LHS.getValueType() != MVT::i32 || RHS.getValueType() != MVT::i32)
      return nullptr;

    auto *CmpCN = dyn_cast<ConstantSDNode>(RHS);
    if (!CmpCN) {
      CmpCN = dyn_cast<ConstantSDNode>(LHS);
      if (!CmpCN)
        return nullptr;
      std::swap(LHS, RHS);
    }

    // Preserve multi-use masked/extracted bit expressions (e.g. EXTRU32_ri).
    if (!LHS.hasOneUse())
      return nullptr;

    uint32_t CmpVal = static_cast<uint32_t>(CmpCN->getZExtValue());
    SDValue SrcVal;
    unsigned BitPos = 0;
    bool BranchOnOne = false;

    if (LHS.getOpcode() == ISD::AND) {
      SDValue AndOp0 = LHS.getOperand(0);
      SDValue AndOp1 = LHS.getOperand(1);
      auto *MaskCN = dyn_cast<ConstantSDNode>(AndOp1);
      if (!MaskCN) {
        MaskCN = dyn_cast<ConstantSDNode>(AndOp0);
        if (!MaskCN)
          return nullptr;
        std::swap(AndOp0, AndOp1);
      }
      uint32_t Mask = static_cast<uint32_t>(MaskCN->getZExtValue());
      if (!llvm::isPowerOf2_32(Mask))
        return nullptr;
      if (CmpVal != 0 && CmpVal != Mask)
        return nullptr;

      unsigned MaskBit = llvm::countr_zero(Mask);
      BranchOnOne = (CmpVal == 0) ? (CC == ISD::SETNE) : (CC == ISD::SETEQ);

      if (AndOp0.getOpcode() == ISD::SRL || AndOp0.getOpcode() == ISD::SRA) {
        if (auto *ShiftCN = dyn_cast<ConstantSDNode>(AndOp0.getOperand(1))) {
          uint64_t ShiftAmt = ShiftCN->getZExtValue();
          if (ShiftAmt + MaskBit <= 31) {
            SrcVal = AndOp0.getOperand(0);
            BitPos = static_cast<unsigned>(ShiftAmt + MaskBit);
          }
        }
      }
      if (!SrcVal) {
        SrcVal = AndOp0;
        BitPos = MaskBit;
      }
    } else if (LHS.getOpcode() == ISD::SRL) {
      auto *ShiftCN = dyn_cast<ConstantSDNode>(LHS.getOperand(1));
      if (!ShiftCN || ShiftCN->getZExtValue() != 31)
        return nullptr;
      if (CmpVal != 0 && CmpVal != 1)
        return nullptr;
      SrcVal = LHS.getOperand(0);
      BitPos = 31;
      BranchOnOne = (CmpVal == 0) ? (CC == ISD::SETNE) : (CC == ISD::SETEQ);
    } else {
      return nullptr;
    }

    unsigned Opc = BranchOnOne ? TriCore::JNZT32 : TriCore::JZT32;
    return CurDAG->getMachineNode(
        Opc, dl, MVT::Other,
        {SrcVal, CurDAG->getTargetConstant(BitPos, dl, MVT::i32), Dest, Chain});
  }

  bool matchStaticAddr(SDValue Addr, StaticAddrKind &Kind,
                       SDValue &TargetSym) const {
    switch (Addr.getOpcode()) {
    case TriCoreISD::ABS18:
      Kind = StaticAddrKind::ABS18;
      TargetSym = Addr.getOperand(0);
      return true;
    case TriCoreISD::SDA:
      Kind = StaticAddrKind::SDA0;
      TargetSym = Addr.getOperand(0);
      return true;
    case TriCoreISD::SDA2:
      Kind = StaticAddrKind::SDA1;
      TargetSym = Addr.getOperand(0);
      return true;
    case TriCoreISD::SDA3:
      Kind = StaticAddrKind::SDA8;
      TargetSym = Addr.getOperand(0);
      return true;
    case TriCoreISD::SDA4:
      Kind = StaticAddrKind::SDA9;
      TargetSym = Addr.getOperand(0);
      return true;
    case ISD::ADD: {
      SDValue Op0 = Addr.getOperand(0);
      SDValue Op1 = Addr.getOperand(1);
      if (Op0.getOpcode() == TriCoreISD::HI &&
          Op1.getOpcode() == TriCoreISD::LO &&
          Op0.getOperand(0) == Op1.getOperand(0)) {
        Kind = StaticAddrKind::HiLo;
        TargetSym = Op0.getOperand(0);
        return true;
      }
      if (Op1.getOpcode() == TriCoreISD::HI &&
          Op0.getOpcode() == TriCoreISD::LO &&
          Op1.getOperand(0) == Op0.getOperand(0)) {
        Kind = StaticAddrKind::HiLo;
        TargetSym = Op1.getOperand(0);
        return true;
      }
      return false;
    }
    default:
      return false;
    }
  }

  SDNode *materializeStaticAddr(const SDLoc &dl, StaticAddrKind Kind,
                                SDValue TargetSym) {
    if (Kind == StaticAddrKind::HiLo) {
      SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl, MVT::i32,
                                          {TargetSym});
      return CurDAG->getMachineNode(TriCore::LEA32_bol_lo, dl, MVT::i32,
                                    {SDValue(Hi, 0), TargetSym});
    }
    unsigned LeaOpc = (Kind == StaticAddrKind::SDA0)   ? TriCore::LEA32_sda
                      : (Kind == StaticAddrKind::SDA1) ? TriCore::LEA32_sda_a1
                      : (Kind == StaticAddrKind::SDA8) ? TriCore::LEA32_sda_a8
                                                       : TriCore::LEA32_sda_a9;
    return CurDAG->getMachineNode(LeaOpc, dl, MVT::i32, {TargetSym});
  }

  void emitStaticMemOp(SDNode *N, const SDLoc &dl, StaticAddrKind Kind,
                       SDValue TargetSym, SDValue Val, SDValue Chain,
                       MachineMemOperand *MMO, SDVTList VTs,
                       const StaticMemOpcodes &Opcodes) {
    SmallVector<SDValue, 4> Ops;
    unsigned Opc = 0;
    if (Kind == StaticAddrKind::HiLo) {
      SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl, MVT::i32,
                                          {TargetSym});
      Ops.push_back(SDValue(Hi, 0));
      Opc = Opcodes.Lo;
    } else {
      Opc = (Kind == StaticAddrKind::ABS18)  ? Opcodes.Abs
            : (Kind == StaticAddrKind::SDA0) ? Opcodes.Sda0
            : (Kind == StaticAddrKind::SDA1) ? Opcodes.Sda1
            : (Kind == StaticAddrKind::SDA8) ? Opcodes.Sda8
                                             : Opcodes.Sda9;
    }
    Ops.push_back(TargetSym);
    if (Val)
      Ops.push_back(Val);
    Ops.push_back(Chain);
    MachineSDNode *Res = CurDAG->getMachineNode(Opc, dl, VTs, Ops);
    CurDAG->setNodeMemRefs(Res, {MMO});
    ReplaceNode(N, Res);
  }

  bool trySelectStaticLoad(SDNode *N, SDValue BasePtr, SDValue Chain,
                           MachineMemOperand *MMO, EVT VT, EVT MemVT,
                           ISD::LoadExtType Ext) {
    StaticAddrKind Kind = StaticAddrKind::None;
    SDValue TargetSym;
    if (!matchStaticAddr(BasePtr, Kind, TargetSym))
      return false;

    SDLoc dl(N);
    if (VT == MVT::f64) {
      if (MemVT != MVT::f64)
        return false;
      MachineSDNode *Res = nullptr;
      if (Kind == StaticAddrKind::ABS18) {
        Res = CurDAG->getMachineNode(TriCore::LD32_d_abs, dl, MVT::f64,
                                     MVT::Other, {TargetSym, Chain});
      } else {
        SDNode *AddrNode = materializeStaticAddr(dl, Kind, TargetSym);
        SDValue Zero = CurDAG->getTargetConstant(0, dl, MVT::i32);
        Res = CurDAG->getMachineNode(TriCore::LD32_d, dl, MVT::f64, MVT::Other,
                                     {SDValue(AddrNode, 0), Zero, Chain});
      }
      CurDAG->setNodeMemRefs(Res, {MMO});
      ReplaceNode(N, Res);
      return true;
    }

    if (VT == MVT::f32 && MemVT != MVT::f32)
      return false;

    // 0: w, 1: b, 2: bu, 3: h, 4: hu
    int WidthIdx = -1;
    if (MemVT == MVT::i32 || MemVT == MVT::f32)
      WidthIdx = 0;
    else if (MemVT == MVT::i8)
      WidthIdx = (Ext == ISD::SEXTLOAD) ? 1 : 2;
    else if (MemVT == MVT::i16)
      WidthIdx = (Ext == ISD::SEXTLOAD) ? 3 : 4;
    else
      return false;

    static constexpr StaticMemOpcodes LoadOpcTable[5] = {
        {TriCore::LD32_w_abs, TriCore::LD32_w_bol_sda,
         TriCore::LD32_w_bol_sda_a1, TriCore::LD32_w_bol_sda_a8,
         TriCore::LD32_w_bol_sda_a9, TriCore::LD32_w_bol_lo},
        {TriCore::LD32_b_abs, TriCore::LD32_b_bol_sda,
         TriCore::LD32_b_bol_sda_a1, TriCore::LD32_b_bol_sda_a8,
         TriCore::LD32_b_bol_sda_a9, TriCore::LD32_b_bol_lo},
        {TriCore::LD32_bu_abs, TriCore::LD32_bu_bol_sda,
         TriCore::LD32_bu_bol_sda_a1, TriCore::LD32_bu_bol_sda_a8,
         TriCore::LD32_bu_bol_sda_a9, TriCore::LD32_bu_bol_lo},
        {TriCore::LD32_h_abs, TriCore::LD32_h_bol_sda,
         TriCore::LD32_h_bol_sda_a1, TriCore::LD32_h_bol_sda_a8,
         TriCore::LD32_h_bol_sda_a9, TriCore::LD32_h_bol_lo},
        {TriCore::LD32_hu_abs, TriCore::LD32_hu_bol_sda,
         TriCore::LD32_hu_bol_sda_a1, TriCore::LD32_hu_bol_sda_a8,
         TriCore::LD32_hu_bol_sda_a9, TriCore::LD32_hu_bol_lo},
    };

    emitStaticMemOp(N, dl, Kind, TargetSym, SDValue(), Chain, MMO,
                    CurDAG->getVTList(VT, MVT::Other), LoadOpcTable[WidthIdx]);
    return true;
  }

  bool trySelectStaticStore(SDNode *N, SDValue BasePtr, SDValue Val,
                            SDValue Chain, MachineMemOperand *MMO, EVT MemVT) {
    StaticAddrKind Kind = StaticAddrKind::None;
    SDValue TargetSym;
    if (!matchStaticAddr(BasePtr, Kind, TargetSym))
      return false;

    SDLoc dl(N);
    if (MemVT == MVT::f64) {
      if (Val.getValueType() != MVT::f64)
        return false;
      MachineSDNode *Res = nullptr;
      if (Kind == StaticAddrKind::ABS18) {
        Res = CurDAG->getMachineNode(TriCore::ST32_d_abs, dl, MVT::Other,
                                     {TargetSym, Val, Chain});
      } else {
        SDNode *AddrNode = materializeStaticAddr(dl, Kind, TargetSym);
        SDValue Zero = CurDAG->getTargetConstant(0, dl, MVT::i32);
        Res = CurDAG->getMachineNode(TriCore::ST32_d, dl, MVT::Other,
                                     {SDValue(AddrNode, 0), Zero, Val, Chain});
      }
      CurDAG->setNodeMemRefs(Res, {MMO});
      ReplaceNode(N, Res);
      return true;
    }

    // 0: w, 1: b, 2: h
    int WidthIdx = -1;
    if (MemVT == MVT::i32 || MemVT == MVT::f32)
      WidthIdx = 0;
    else if (MemVT == MVT::i8)
      WidthIdx = 1;
    else if (MemVT == MVT::i16)
      WidthIdx = 2;
    else
      return false;

    static constexpr StaticMemOpcodes StoreOpcTable[3] = {
        {TriCore::ST32_w_abs, TriCore::ST32_w_bol_sda,
         TriCore::ST32_w_bol_sda_a1, TriCore::ST32_w_bol_sda_a8,
         TriCore::ST32_w_bol_sda_a9, TriCore::ST32_w_bol_lo},
        {TriCore::ST32_b_abs, TriCore::ST32_b_bol_sda,
         TriCore::ST32_b_bol_sda_a1, TriCore::ST32_b_bol_sda_a8,
         TriCore::ST32_b_bol_sda_a9, TriCore::ST32_b_bol_lo},
        {TriCore::ST32_h_abs, TriCore::ST32_h_bol_sda,
         TriCore::ST32_h_bol_sda_a1, TriCore::ST32_h_bol_sda_a8,
         TriCore::ST32_h_bol_sda_a9, TriCore::ST32_h_bol_lo},
    };

    emitStaticMemOp(N, dl, Kind, TargetSym, Val, Chain, MMO,
                    CurDAG->getVTList(MVT::Other), StoreOpcTable[WidthIdx]);
    return true;
  }

  SDNode *emitImm32(const SDLoc &dl, EVT VT, uint32_t Bits) {
    int32_t SBits = static_cast<int32_t>(Bits);
    if (isInt<4>(SBits))
      return CurDAG->getMachineNode(
          TriCore::MOV16_ri, dl, VT,
          CurDAG->getTargetConstant(SBits, dl, MVT::i32));
    if (isInt<16>(SBits))
      return CurDAG->getMachineNode(
          TriCore::MOV32_ri, dl, VT,
          CurDAG->getTargetConstant(SBits, dl, MVT::i32));
    uint32_t Hi = ((Bits + 0x8000u) >> 16) & 0xFFFFu;
    int32_t Lo = static_cast<int16_t>(Bits & 0xFFFFu);
    if (Lo == 0)
      return CurDAG->getMachineNode(
          TriCore::MOVH32_ri, dl, VT,
          CurDAG->getTargetConstant(Hi, dl, MVT::i32));
    SDNode *MovH = CurDAG->getMachineNode(
        TriCore::MOVH32_ri, dl, MVT::i32,
        CurDAG->getTargetConstant(Hi, dl, MVT::i32));
    return CurDAG->getMachineNode(
        TriCore::ADDI32_ri, dl, VT, SDValue(MovH, 0),
        CurDAG->getTargetConstant(Lo, dl, MVT::i32));
  }

  SDNode *buildExtRegPair(const SDLoc &dl, EVT VT, SDValue Lo, SDValue Hi) {
    return CurDAG->getMachineNode(
        TargetOpcode::REG_SEQUENCE, dl, VT,
        {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl, MVT::i32),
         Lo, CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32), Hi,
         CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
  }

  SDNode *extractExtSubReg(const SDLoc &dl, SDValue Pair, unsigned SubReg) {
    return CurDAG->getMachineNode(
        TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
        {Pair, CurDAG->getTargetConstant(SubReg, dl, MVT::i32)});
  }

  void replaceWithExtPairSubRegs(SDNode *N, const SDLoc &dl, SDValue Pair) {
    SDNode *Lo = extractExtSubReg(dl, Pair, TriCore::subreg_even);
    SDNode *Hi = extractExtSubReg(dl, Pair, TriCore::subreg_odd);
    ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
    ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
    CurDAG->RemoveDeadNode(N);
  }

  void emitMac64(SDNode *HiNode, SDNode *LoNode, const SDLoc &dl, unsigned Opc,
                 SDValue AccLo, SDValue AccHi, SDValue MulLHS, SDValue MulRHS) {
    SDNode *AccPair = buildExtRegPair(dl, MVT::Untyped, AccLo, AccHi);
    SDNode *Mac = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                         {SDValue(AccPair, 0), MulLHS, MulRHS});
    SDNode *ResLo = extractExtSubReg(dl, SDValue(Mac, 0), TriCore::subreg_even);
    SDNode *ResHi = extractExtSubReg(dl, SDValue(Mac, 0), TriCore::subreg_odd);
    ReplaceUses(SDValue(LoNode, 0), SDValue(ResLo, 0));
    ReplaceUses(SDValue(HiNode, 0), SDValue(ResHi, 0));
    CurDAG->RemoveDeadNode(HiNode);
  }

  SDNode *trySelectInsert(SDNode *N, const SDLoc &dl) {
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
              }
              if (!SrcVal && Pos + Width == 32)
                SrcVal = ShOp;
            }
          }
        }
      }
      if (!SrcVal)
        continue;

      return CurDAG->getMachineNode(
          TriCore::INSERT32_rri, dl, MVT::i32,
          {MaybeAnd.getOperand(0), SrcVal,
           CurDAG->getTargetConstant(Pos, dl, MVT::i32),
           CurDAG->getTargetConstant(Width, dl, MVT::i32)});
    }
    return nullptr;
  }

  SDNode *trySelectSignedExtract(SDNode *N, const SDLoc &dl) {
    if (N->getValueType(0) != MVT::i32)
      return nullptr;
    auto *SraCN = dyn_cast<ConstantSDNode>(N->getOperand(1));
    if (!SraCN)
      return nullptr;
    SDValue ShlNode = N->getOperand(0);
    if (ShlNode.getOpcode() != ISD::SHL)
      return nullptr;
    auto *ShlCN = dyn_cast<ConstantSDNode>(ShlNode.getOperand(1));
    if (!ShlCN)
      return nullptr;

    uint64_t ShlAmt = ShlCN->getZExtValue();
    uint64_t SraAmt = SraCN->getZExtValue();
    if (ShlAmt == 0 || SraAmt < ShlAmt || SraAmt > 31)
      return nullptr;

    uint64_t Width = 32 - SraAmt;
    uint64_t Pos = SraAmt - ShlAmt;
    if (Pos > 31 || Width < 1 || Width > 31 || Pos + Width > 32)
      return nullptr;

    return CurDAG->getMachineNode(
        TriCore::EXTR32_ri, dl, MVT::i32, ShlNode.getOperand(0),
        CurDAG->getTargetConstant(Pos, dl, MVT::i32),
        CurDAG->getTargetConstant(Width, dl, MVT::i32));
  }

public:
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
      SDNode *Lea =
          CurDAG->getMachineNode(TriCore::LEA32, dl, MVT::i32, TFI, Zero);
      ReplaceNode(N, CurDAG->getMachineNode(TriCore::MOV_D32_ra, dl, MVT::i32,
                                            SDValue(Lea, 0)));
      return;
    }
    case ISD::ConstantFP: {
      auto *CFP = cast<ConstantFPSDNode>(N);
      if (N->getValueType(0) == MVT::f64) {
        uint64_t Bits64 = CFP->getValueAPF().bitcastToAPInt().getZExtValue();
        SDNode *LoNode = emitImm32(dl, MVT::i32,
                                   static_cast<uint32_t>(Bits64 & 0xFFFFFFFFu));
        SDNode *HiNode =
            emitImm32(dl, MVT::i32, static_cast<uint32_t>(Bits64 >> 32));
        ReplaceNode(N, buildExtRegPair(dl, MVT::f64, SDValue(LoNode, 0),
                                       SDValue(HiNode, 0)));
        return;
      }
      uint32_t Bits = static_cast<uint32_t>(
          CFP->getValueAPF().bitcastToAPInt().getZExtValue());
      ReplaceNode(N, emitImm32(dl, MVT::f32, Bits));
      return;
    }
    case ISD::SDIVREM:
    case ISD::UDIVREM: {
      unsigned Opc = (N->getOpcode() == ISD::SDIVREM) ? TriCore::DIV32_rr
                                                      : TriCore::DIVU32_rr;
      SDNode *Div = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      replaceWithExtPairSubRegs(N, dl, SDValue(Div, 0));
      return;
    }
    case ISD::SMUL_LOHI:
    case ISD::UMUL_LOHI: {
      unsigned Opc = (N->getOpcode() == ISD::SMUL_LOHI) ? TriCore::MUL64_rr
                                                        : TriCore::MULU64_rr;
      SDNode *Mul = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      replaceWithExtPairSubRegs(N, dl, SDValue(Mul, 0));
      return;
    }
    case ISD::MULHS:
    case ISD::MULHU: {
      unsigned Opc = (N->getOpcode() == ISD::MULHS) ? TriCore::MUL64_rr
                                                    : TriCore::MULU64_rr;
      SDNode *Mul = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      SDNode *Hi = extractExtSubReg(dl, SDValue(Mul, 0), TriCore::subreg_odd);
      ReplaceUses(SDValue(N, 0), SDValue(Hi, 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::ADDC: {
      ReplaceNode(N, CurDAG->getMachineNode(TriCore::ADDX32_rr, dl, MVT::i32,
                                            MVT::Glue, N->getOperand(0),
                                            N->getOperand(1)));
      return;
    }
    case ISD::SUBC: {
      ReplaceNode(N, CurDAG->getMachineNode(TriCore::SUBX32_rr, dl, MVT::i32,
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
              emitMac64(N, Addc, dl,
                        IsSigned ? TriCore::MADD64_rrr : TriCore::MADDU64_rrr,
                        AccLo, AccHi, Mul->getOperand(0), Mul->getOperand(1));
              return;
            }
          }
        }
      }
      ReplaceNode(N, CurDAG->getMachineNode(
                         TriCore::ADDC32_rr, dl, MVT::i32, MVT::Glue,
                         {N->getOperand(0), N->getOperand(1),
                          N->getOperand(2)}));
      return;
    }
    case ISD::SUBE: {
      if (!N->hasAnyUseOfValue(1)) {
        SDValue Glue = N->getOperand(2);
        SDNode *Subc = Glue.getNode();
        if (Subc && Subc->getOpcode() == ISD::SUBC && Glue.getResNo() == 1 &&
            Glue.hasOneUse()) {
          SDValue MulLo = Subc->getOperand(1);
          SDValue MulHi = N->getOperand(1);
          if (MulLo.getNode() == MulHi.getNode() && MulLo.getResNo() == 0 &&
              MulHi.getResNo() == 1 && MulLo.hasOneUse() && MulHi.hasOneUse()) {
            SDNode *Mul = MulLo.getNode();
            if (Mul->getOpcode() == ISD::SMUL_LOHI ||
                Mul->getOpcode() == ISD::UMUL_LOHI) {
              bool IsSigned = (Mul->getOpcode() == ISD::SMUL_LOHI);
              SDValue AccLo = Subc->getOperand(0);
              SDValue AccHi = N->getOperand(0);
              emitMac64(N, Subc, dl,
                        IsSigned ? TriCore::MSUB64_rrr : TriCore::MSUBU64_rrr,
                        AccLo, AccHi, Mul->getOperand(0), Mul->getOperand(1));
              return;
            }
          }
        }
      }
      ReplaceNode(N, CurDAG->getMachineNode(
                         TriCore::SUBC32_rr, dl, MVT::i32, MVT::Glue,
                         {N->getOperand(0), N->getOperand(1),
                          N->getOperand(2)}));
      return;
    }
    case TriCoreISD::DIV64:
    case TriCoreISD::DIV64U:
    case TriCoreISD::REM64:
    case TriCoreISD::REM64U: {
      unsigned Opc = 0;
      switch (N->getOpcode()) {
      case TriCoreISD::DIV64:
        Opc = TriCore::DIV64_rr;
        break;
      case TriCoreISD::DIV64U:
        Opc = TriCore::DIV64U_rr;
        break;
      case TriCoreISD::REM64:
        Opc = TriCore::REM64_rr;
        break;
      case TriCoreISD::REM64U:
        Opc = TriCore::REM64U_rr;
        break;
      default:
        llvm_unreachable("Unexpected 64-bit div/rem opcode");
      }
      SDNode *LHS =
          buildExtRegPair(dl, MVT::Untyped, N->getOperand(0), N->getOperand(1));
      SDNode *RHS =
          buildExtRegPair(dl, MVT::Untyped, N->getOperand(2), N->getOperand(3));
      SDNode *Div = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           SDValue(LHS, 0), SDValue(RHS, 0));
      replaceWithExtPairSubRegs(N, dl, SDValue(Div, 0));
      return;
    }
    case TriCoreISD::BUILD_PAIR64: {
      SDNode *Pair =
          buildExtRegPair(dl, MVT::Untyped, N->getOperand(0), N->getOperand(1));
      ReplaceNode(N, Pair);
      return;
    }
    case TriCoreISD::SPLIT_PAIR64: {
      SDValue Src = N->getOperand(0);
      if (!SDValue(N, 0).use_empty()) {
        SDNode *Lo = extractExtSubReg(dl, Src, TriCore::subreg_even);
        ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      }
      if (!SDValue(N, 1).use_empty()) {
        SDNode *Hi = extractExtSubReg(dl, Src, TriCore::subreg_odd);
        ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
      }
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case TriCoreISD::F64_TO_PAIR:
    case TriCoreISD::PAIR_TO_F64: {
      SDNode *Copy = CurDAG->getMachineNode(
          TargetOpcode::COPY_TO_REGCLASS, dl, N->getValueType(0),
          {N->getOperand(0),
           CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl,
                                     MVT::i32)});
      ReplaceNode(N, Copy);
      return;
    }
    case TriCoreISD::SINT64_TO_F64:
    case TriCoreISD::UINT64_TO_F64: {
      unsigned Opc = (N->getOpcode() == TriCoreISD::SINT64_TO_F64)
                         ? TriCore::LTODF
                         : TriCore::ULTODF;
      SDNode *SrcPair =
          buildExtRegPair(dl, MVT::Untyped, N->getOperand(0), N->getOperand(1));
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::f64,
                                            SDValue(SrcPair, 0)));
      return;
    }
    case TriCoreISD::F64_TO_SINT64:
    case TriCoreISD::F64_TO_UINT64: {
      unsigned Opc = (N->getOpcode() == TriCoreISD::F64_TO_SINT64)
                         ? TriCore::DFTOLZ
                         : TriCore::DFTOULZ;
      SDNode *Conv =
          CurDAG->getMachineNode(Opc, dl, MVT::Untyped, N->getOperand(0));
      replaceWithExtPairSubRegs(N, dl, SDValue(Conv, 0));
      return;
    }
    case ISD::LOAD: {
      auto *LD = cast<LoadSDNode>(N);
      EVT VT = N->getValueType(0);
      if (LD->isUnindexed() && (VT == MVT::i32 || VT == MVT::f32 || VT == MVT::f64)) {
        SDValue Base, Off;
        bool AllowSimm16 = (VT != MVT::f64);
        if (SelectFIAddr(LD->getBasePtr(), Base, Off, AllowSimm16)) {
          bool UseBol = !isInt<10>(cast<ConstantSDNode>(Off)->getSExtValue());
          unsigned Opc = 0;
          if (VT == MVT::f64) {
            Opc = TriCore::LD32_d;
          } else {
            EVT MemVT = LD->getMemoryVT();
            ISD::LoadExtType Ext = LD->getExtensionType();
            if (MemVT == MVT::i32 || VT == MVT::f32)
              Opc = UseBol ? TriCore::LD32_w_bol : TriCore::LD32_w;
            else if (MemVT == MVT::i8)
              Opc = (Ext == ISD::SEXTLOAD)
                        ? (UseBol ? TriCore::LD32_b_bol : TriCore::LD32_b)
                        : (UseBol ? TriCore::LD32_bu_bol : TriCore::LD32_bu);
            else if (MemVT == MVT::i16)
              Opc = (Ext == ISD::SEXTLOAD)
                        ? (UseBol ? TriCore::LD32_h_bol : TriCore::LD32_h)
                        : (UseBol ? TriCore::LD32_hu_bol : TriCore::LD32_hu);
          }
          if (Opc) {
            MachineSDNode *Res = CurDAG->getMachineNode(
                Opc, dl, VT, MVT::Other, {Base, Off, LD->getChain()});
            CurDAG->setNodeMemRefs(Res, {LD->getMemOperand()});
            ReplaceNode(N, Res);
            return;
          }
        }
        if (trySelectStaticLoad(N, LD->getBasePtr(), LD->getChain(),
                                LD->getMemOperand(), VT, LD->getMemoryVT(),
                                LD->getExtensionType()))
          return;
      }
      break;
    }
    case ISD::STORE: {
      auto *ST = cast<StoreSDNode>(N);
      EVT MemVT = ST->getMemoryVT();
      if (ST->isUnindexed() &&
          (MemVT == MVT::i8 || MemVT == MVT::i16 || MemVT == MVT::i32 ||
           MemVT == MVT::f32 || MemVT == MVT::f64)) {
        SDValue Base, Off;
        bool AllowSimm16 = (MemVT != MVT::f64);
        if (SelectFIAddr(ST->getBasePtr(), Base, Off, AllowSimm16)) {
          bool UseBol = !isInt<10>(cast<ConstantSDNode>(Off)->getSExtValue());
          unsigned Opc = UseBol ? TriCore::ST32_w_bol : TriCore::ST32_w;
          if (MemVT == MVT::f64)
            Opc = TriCore::ST32_d;
          else if (MemVT == MVT::i8)
            Opc = UseBol ? TriCore::ST32_b_bol : TriCore::ST32_b;
          else if (MemVT == MVT::i16)
            Opc = UseBol ? TriCore::ST32_h_bol : TriCore::ST32_h;
          MachineSDNode *Res = CurDAG->getMachineNode(
              Opc, dl, MVT::Other, {Base, Off, ST->getValue(), ST->getChain()});
          CurDAG->setNodeMemRefs(Res, {ST->getMemOperand()});
          ReplaceNode(N, Res);
          return;
        }
        if (trySelectStaticStore(N, ST->getBasePtr(), ST->getValue(),
                                 ST->getChain(), ST->getMemOperand(), MemVT))
          return;
      }
      break;
    }
    case ISD::ATOMIC_LOAD: {
      auto *ALD = cast<AtomicSDNode>(N);
      EVT VT = N->getValueType(0);
      EVT MemVT = ALD->getMemoryVT();
      if (VT == MVT::i32 &&
          (MemVT == MVT::i8 || MemVT == MVT::i16 || MemVT == MVT::i32)) {
        if (trySelectStaticLoad(N, ALD->getBasePtr(), ALD->getChain(),
                                ALD->getMemOperand(), VT, MemVT,
                                ALD->getExtensionType()))
          return;
      }
      break;
    }
    case ISD::ATOMIC_STORE: {
      auto *AST = cast<AtomicSDNode>(N);
      EVT MemVT = AST->getMemoryVT();
      if (MemVT == MVT::i8 || MemVT == MVT::i16 || MemVT == MVT::i32) {
        if (trySelectStaticStore(N, AST->getBasePtr(), AST->getVal(),
                                 AST->getChain(), AST->getMemOperand(), MemVT))
          return;
      }
      break;
    }
    case ISD::AND: {
      if (N->getValueType(0) == MVT::i32) {
        auto *MaskCN = dyn_cast<ConstantSDNode>(N->getOperand(1));
        SDValue SRL = N->getOperand(0);
        if (MaskCN && SRL.getOpcode() == ISD::SRL) {
          if (auto *PosCN = dyn_cast<ConstantSDNode>(SRL.getOperand(1))) {
            uint64_t Mask = MaskCN->getZExtValue();
            uint64_t Pos = PosCN->getZExtValue();
            if (Mask != 0 && isMask_64(Mask) && Pos <= 31) {
              uint64_t Width = llvm::popcount(Mask);
              if (Width >= 1 && Width <= 31 && Pos + Width <= 32) {
                ReplaceNode(
                    N, CurDAG->getMachineNode(
                           TriCore::EXTRU32_ri, dl, MVT::i32, SRL.getOperand(0),
                           CurDAG->getTargetConstant(Pos, dl, MVT::i32),
                           CurDAG->getTargetConstant(Width, dl, MVT::i32)));
                return;
              }
            }
          }
        }
      }
      break;
    }
    case ISD::OR: {
      if (SDNode *Ins = trySelectInsert(N, dl)) {
        ReplaceNode(N, Ins);
        return;
      }
      break;
    }
    case ISD::SRA: {
      if (SDNode *Extr = trySelectSignedExtract(N, dl)) {
        ReplaceNode(N, Extr);
        return;
      }
      break;
    }
    case TriCoreISD::BR_CC: {
      static constexpr CmpOpcodes BrCCOpcodes = {
          4,
          TriCore::JEQ32_ri,
          TriCore::JNE32_ri,
          TriCore::JLT32_ri,
          TriCore::JGE32_ri,
          TriCore::JLTU32_ri,
          TriCore::JGEU32_ri,
          TriCore::JEQ32_rr,
          TriCore::JNE32_rr,
          TriCore::JLT32_rr,
          TriCore::JGE32_rr,
          TriCore::JLTU32_rr,
          TriCore::JGEU32_rr,
          "Unsupported TriCore BR_CC condition code",
      };
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);
      if (SDNode *BitBr = trySelectBitTestBranch(dl, CC, LHS, RHS, Dest, Chain)) {
        ReplaceNode(N, BitBr);
        return;
      }
      ReplaceNode(N, selectIntCmp(dl, CC, LHS, RHS, BrCCOpcodes, MVT::Other,
                                  {Dest, Chain}));
      return;
    }
    case TriCoreISD::SETCC: {
      static constexpr CmpOpcodes SetCCOpcodes = {
          9,
          TriCore::EQ32_ri,
          TriCore::NE32_ri,
          TriCore::LT32_ri,
          TriCore::GE32_ri,
          TriCore::LTU32_ri,
          TriCore::GEU32_ri,
          TriCore::EQ32_rr,
          TriCore::NE32_rr,
          TriCore::LT32_rr,
          TriCore::GE32_rr,
          TriCore::LTU32_rr,
          TriCore::GEU32_rr,
          "Unsupported TriCore SETCC condition code",
      };
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(0))->getZExtValue());
      SDValue LHS = N->getOperand(1);
      SDValue RHS = N->getOperand(2);
      ReplaceNode(N, selectIntCmp(dl, CC, LHS, RHS, SetCCOpcodes, MVT::i32));
      return;
    }
    default:
      break;
    }

    SelectCode(N);
  }

#include "TriCoreGenDAGISel.inc"
};

class TriCoreDAGToDAGISelLegacy : public SelectionDAGISelLegacy {
public:
  static char ID;
  explicit TriCoreDAGToDAGISelLegacy(TriCoreTargetMachine &TM,
                                     CodeGenOptLevel OptLevel)
      : SelectionDAGISelLegacy(
            ID, std::make_unique<TriCoreDAGToDAGISel>(TM, OptLevel)) {}
};

char TriCoreDAGToDAGISelLegacy::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(TriCoreDAGToDAGISelLegacy, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createTriCoreISelDag(TriCoreTargetMachine &TM,
                                         CodeGenOptLevel OptLevel) {
  return new TriCoreDAGToDAGISelLegacy(TM, OptLevel);
}
