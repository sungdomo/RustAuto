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

  enum class StaticAddrKind { None, ABS18, SDA0, SDA1, SDA8, SDA9, HiLo };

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
        SDNode *AddrNode = nullptr;
        if (Kind == StaticAddrKind::HiLo) {
          SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl,
                                              MVT::i32, {TargetSym});
          AddrNode = CurDAG->getMachineNode(TriCore::LEA32_bol_lo, dl, MVT::i32,
                                            {SDValue(Hi, 0), TargetSym});
        } else {
          unsigned LeaOpc = (Kind == StaticAddrKind::SDA0)   ? TriCore::LEA32_sda
                            : (Kind == StaticAddrKind::SDA1) ? TriCore::LEA32_sda_a1
                            : (Kind == StaticAddrKind::SDA8) ? TriCore::LEA32_sda_a8
                                                             : TriCore::LEA32_sda_a9;
          AddrNode = CurDAG->getMachineNode(LeaOpc, dl, MVT::i32, {TargetSym});
        }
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

    static constexpr unsigned AbsLoadOpc[5] = {
        TriCore::LD32_w_abs, TriCore::LD32_b_abs, TriCore::LD32_bu_abs,
        TriCore::LD32_h_abs, TriCore::LD32_hu_abs};
    static constexpr unsigned Sda0LoadOpc[5] = {
        TriCore::LD32_w_bol_sda, TriCore::LD32_b_bol_sda,
        TriCore::LD32_bu_bol_sda, TriCore::LD32_h_bol_sda,
        TriCore::LD32_hu_bol_sda};
    static constexpr unsigned Sda1LoadOpc[5] = {
        TriCore::LD32_w_bol_sda_a1, TriCore::LD32_b_bol_sda_a1,
        TriCore::LD32_bu_bol_sda_a1, TriCore::LD32_h_bol_sda_a1,
        TriCore::LD32_hu_bol_sda_a1};
    static constexpr unsigned Sda8LoadOpc[5] = {
        TriCore::LD32_w_bol_sda_a8, TriCore::LD32_b_bol_sda_a8,
        TriCore::LD32_bu_bol_sda_a8, TriCore::LD32_h_bol_sda_a8,
        TriCore::LD32_hu_bol_sda_a8};
    static constexpr unsigned Sda9LoadOpc[5] = {
        TriCore::LD32_w_bol_sda_a9, TriCore::LD32_b_bol_sda_a9,
        TriCore::LD32_bu_bol_sda_a9, TriCore::LD32_h_bol_sda_a9,
        TriCore::LD32_hu_bol_sda_a9};
    static constexpr unsigned LoLoadOpc[5] = {
        TriCore::LD32_w_bol_lo, TriCore::LD32_b_bol_lo, TriCore::LD32_bu_bol_lo,
        TriCore::LD32_h_bol_lo, TriCore::LD32_hu_bol_lo};

    MachineSDNode *Res = nullptr;
    if (Kind == StaticAddrKind::HiLo) {
      SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl, MVT::i32,
                                          {TargetSym});
      Res = CurDAG->getMachineNode(LoLoadOpc[WidthIdx], dl, VT, MVT::Other,
                                   {SDValue(Hi, 0), TargetSym, Chain});
    } else {
      unsigned Opc = (Kind == StaticAddrKind::ABS18)  ? AbsLoadOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA0) ? Sda0LoadOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA1) ? Sda1LoadOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA8) ? Sda8LoadOpc[WidthIdx]
                                                      : Sda9LoadOpc[WidthIdx];
      Res = CurDAG->getMachineNode(Opc, dl, VT, MVT::Other, {TargetSym, Chain});
    }
    CurDAG->setNodeMemRefs(Res, {MMO});
    ReplaceNode(N, Res);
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
        SDNode *AddrNode = nullptr;
        if (Kind == StaticAddrKind::HiLo) {
          SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl,
                                              MVT::i32, {TargetSym});
          AddrNode = CurDAG->getMachineNode(TriCore::LEA32_bol_lo, dl, MVT::i32,
                                            {SDValue(Hi, 0), TargetSym});
        } else {
          unsigned LeaOpc = (Kind == StaticAddrKind::SDA0)   ? TriCore::LEA32_sda
                            : (Kind == StaticAddrKind::SDA1) ? TriCore::LEA32_sda_a1
                            : (Kind == StaticAddrKind::SDA8) ? TriCore::LEA32_sda_a8
                                                             : TriCore::LEA32_sda_a9;
          AddrNode = CurDAG->getMachineNode(LeaOpc, dl, MVT::i32, {TargetSym});
        }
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

    static constexpr unsigned AbsStoreOpc[3] = {
        TriCore::ST32_w_abs, TriCore::ST32_b_abs, TriCore::ST32_h_abs};
    static constexpr unsigned Sda0StoreOpc[3] = {
        TriCore::ST32_w_bol_sda, TriCore::ST32_b_bol_sda,
        TriCore::ST32_h_bol_sda};
    static constexpr unsigned Sda1StoreOpc[3] = {
        TriCore::ST32_w_bol_sda_a1, TriCore::ST32_b_bol_sda_a1,
        TriCore::ST32_h_bol_sda_a1};
    static constexpr unsigned Sda8StoreOpc[3] = {
        TriCore::ST32_w_bol_sda_a8, TriCore::ST32_b_bol_sda_a8,
        TriCore::ST32_h_bol_sda_a8};
    static constexpr unsigned Sda9StoreOpc[3] = {
        TriCore::ST32_w_bol_sda_a9, TriCore::ST32_b_bol_sda_a9,
        TriCore::ST32_h_bol_sda_a9};
    static constexpr unsigned LoStoreOpc[3] = {
        TriCore::ST32_w_bol_lo, TriCore::ST32_b_bol_lo, TriCore::ST32_h_bol_lo};

    MachineSDNode *Res = nullptr;
    if (Kind == StaticAddrKind::HiLo) {
      SDNode *Hi = CurDAG->getMachineNode(TriCore::MOVH_A32_sym, dl, MVT::i32,
                                          {TargetSym});
      Res = CurDAG->getMachineNode(LoStoreOpc[WidthIdx], dl, MVT::Other,
                                   {SDValue(Hi, 0), TargetSym, Val, Chain});
    } else {
      unsigned Opc = (Kind == StaticAddrKind::ABS18)  ? AbsStoreOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA0) ? Sda0StoreOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA1) ? Sda1StoreOpc[WidthIdx]
                     : (Kind == StaticAddrKind::SDA8) ? Sda8StoreOpc[WidthIdx]
                                                      : Sda9StoreOpc[WidthIdx];
      Res = CurDAG->getMachineNode(Opc, dl, MVT::Other, {TargetSym, Val, Chain});
    }
    CurDAG->setNodeMemRefs(Res, {MMO});
    ReplaceNode(N, Res);
    return true;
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
      SDNode *Lea =
          CurDAG->getMachineNode(TriCore::LEA32, dl, MVT::i32, TFI, Zero);
      ReplaceNode(N, CurDAG->getMachineNode(TriCore::MOV_D32_ra, dl, MVT::i32,
                                            SDValue(Lea, 0)));
      return;
    }
    case ISD::ConstantFP: {
      auto *CFP = cast<ConstantFPSDNode>(N);
      auto emitImm32 = [&](uint32_t Bits) -> SDNode * {
        int32_t SBits = static_cast<int32_t>(Bits);
        if (isInt<4>(SBits))
          return CurDAG->getMachineNode(
              TriCore::MOV16_ri, dl, MVT::i32,
              CurDAG->getTargetConstant(SBits, dl, MVT::i32));
        if (isInt<16>(SBits))
          return CurDAG->getMachineNode(
              TriCore::MOV32_ri, dl, MVT::i32,
              CurDAG->getTargetConstant(SBits, dl, MVT::i32));
        uint32_t Hi = ((Bits + 0x8000u) >> 16) & 0xFFFFu;
        int32_t Lo = static_cast<int16_t>(Bits & 0xFFFFu);
        if (Lo == 0)
          return CurDAG->getMachineNode(
              TriCore::MOVH32_ri, dl, MVT::i32,
              CurDAG->getTargetConstant(Hi, dl, MVT::i32));
        SDNode *MovH = CurDAG->getMachineNode(
            TriCore::MOVH32_ri, dl, MVT::i32,
            CurDAG->getTargetConstant(Hi, dl, MVT::i32));
        return CurDAG->getMachineNode(
            TriCore::ADDI32_ri, dl, MVT::i32, SDValue(MovH, 0),
            CurDAG->getTargetConstant(Lo, dl, MVT::i32));
      };
      if (N->getValueType(0) == MVT::f64) {
        uint64_t Bits64 = CFP->getValueAPF().bitcastToAPInt().getZExtValue();
        SDNode *LoNode = emitImm32(static_cast<uint32_t>(Bits64 & 0xFFFFFFFFu));
        SDNode *HiNode = emitImm32(static_cast<uint32_t>(Bits64 >> 32));
        ReplaceNode(N, CurDAG->getMachineNode(
                           TargetOpcode::REG_SEQUENCE, dl, MVT::f64,
                           {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID,
                                                      dl, MVT::i32),
                            SDValue(LoNode, 0),
                            CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                                      MVT::i32),
                            SDValue(HiNode, 0),
                            CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                                      MVT::i32)}));
        return;
      }
      uint32_t Bits = static_cast<uint32_t>(
          CFP->getValueAPF().bitcastToAPInt().getZExtValue());
      int32_t SBits = static_cast<int32_t>(Bits);
      if (isInt<4>(SBits)) {
        ReplaceNode(N, CurDAG->getMachineNode(
                           TriCore::MOV16_ri, dl, MVT::f32,
                           CurDAG->getTargetConstant(SBits, dl, MVT::i32)));
        return;
      }
      if (isInt<16>(SBits)) {
        ReplaceNode(N, CurDAG->getMachineNode(
                           TriCore::MOV32_ri, dl, MVT::f32,
                           CurDAG->getTargetConstant(SBits, dl, MVT::i32)));
        return;
      }
      uint32_t Hi = ((Bits + 0x8000u) >> 16) & 0xFFFFu;
      int32_t Lo = static_cast<int16_t>(Bits & 0xFFFFu);
      if (Lo == 0) {
        ReplaceNode(N, CurDAG->getMachineNode(
                           TriCore::MOVH32_ri, dl, MVT::f32,
                           CurDAG->getTargetConstant(Hi, dl, MVT::i32)));
        return;
      }
      SDNode *MovH = CurDAG->getMachineNode(
          TriCore::MOVH32_ri, dl, MVT::i32,
          CurDAG->getTargetConstant(Hi, dl, MVT::i32));
      ReplaceNode(N, CurDAG->getMachineNode(
                         TriCore::ADDI32_ri, dl, MVT::f32, SDValue(MovH, 0),
                         CurDAG->getTargetConstant(Lo, dl, MVT::i32)));
      return;
    }
    case ISD::SDIVREM:
    case ISD::UDIVREM: {
      unsigned Opc = (N->getOpcode() == ISD::SDIVREM) ? TriCore::DIV32_rr
                                                      : TriCore::DIVU32_rr;
      SDNode *Div = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      SDNode *Quot = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Div, 0),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32)});
      SDNode *Rem = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Div, 0),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      ReplaceUses(SDValue(N, 0), SDValue(Quot, 0));
      ReplaceUses(SDValue(N, 1), SDValue(Rem, 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::SMUL_LOHI:
    case ISD::UMUL_LOHI: {
      unsigned Opc = (N->getOpcode() == ISD::SMUL_LOHI) ? TriCore::MUL64_rr
                                                        : TriCore::MULU64_rr;
      SDNode *Mul = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      SDNode *Lo = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Mul, 0),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32)});
      SDNode *Hi = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Mul, 0),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::MULHS:
    case ISD::MULHU: {
      unsigned Opc = (N->getOpcode() == ISD::MULHS) ? TriCore::MUL64_rr
                                                    : TriCore::MULU64_rr;
      SDNode *Mul = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           N->getOperand(0), N->getOperand(1));
      SDNode *Hi = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Mul, 0),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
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
              SDNode *AccPair = CurDAG->getMachineNode(
                  TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
                  {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl,
                                             MVT::i32),
                   AccLo,
                   CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                             MVT::i32),
                   AccHi,
                   CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                             MVT::i32)});
              SDNode *Mac = CurDAG->getMachineNode(
                  IsSigned ? TriCore::MADD64_rrr : TriCore::MADDU64_rrr, dl,
                  MVT::Untyped,
                  {SDValue(AccPair, 0), Mul->getOperand(0),
                   Mul->getOperand(1)});
              SDNode *ResLo = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                             MVT::i32)});
              SDNode *ResHi = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                             MVT::i32)});
              ReplaceUses(SDValue(Addc, 0), SDValue(ResLo, 0));
              ReplaceUses(SDValue(N, 0), SDValue(ResHi, 0));
              CurDAG->RemoveDeadNode(N);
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
              SDNode *AccPair = CurDAG->getMachineNode(
                  TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
                  {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl,
                                             MVT::i32),
                   AccLo,
                   CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                             MVT::i32),
                   AccHi,
                   CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                             MVT::i32)});
              SDNode *Mac = CurDAG->getMachineNode(
                  IsSigned ? TriCore::MSUB64_rrr : TriCore::MSUBU64_rrr, dl,
                  MVT::Untyped,
                  {SDValue(AccPair, 0), Mul->getOperand(0),
                   Mul->getOperand(1)});
              SDNode *ResLo = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                             MVT::i32)});
              SDNode *ResHi = CurDAG->getMachineNode(
                  TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
                  {SDValue(Mac, 0),
                   CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                             MVT::i32)});
              ReplaceUses(SDValue(Subc, 0), SDValue(ResLo, 0));
              ReplaceUses(SDValue(N, 0), SDValue(ResHi, 0));
              CurDAG->RemoveDeadNode(N);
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
      SDNode *LHS = CurDAG->getMachineNode(
          TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
          {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl, MVT::i32),
           N->getOperand(0),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32),
           N->getOperand(1),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      SDNode *RHS = CurDAG->getMachineNode(
          TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
          {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl, MVT::i32),
           N->getOperand(2),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32),
           N->getOperand(3),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      SDNode *Div = CurDAG->getMachineNode(Opc, dl, MVT::Untyped,
                                           SDValue(LHS, 0), SDValue(RHS, 0));
      SDNode *Lo = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Div, 0),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32)});
      SDNode *Hi = CurDAG->getMachineNode(
          TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
          {SDValue(Div, 0),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      ReplaceUses(SDValue(N, 1), SDValue(Hi, 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case TriCoreISD::BUILD_PAIR64: {
      SDNode *Pair = CurDAG->getMachineNode(
          TargetOpcode::REG_SEQUENCE, dl, MVT::Untyped,
          {CurDAG->getTargetConstant(TriCore::ExtRegsRegClassID, dl, MVT::i32),
           N->getOperand(0),
           CurDAG->getTargetConstant(TriCore::subreg_even, dl, MVT::i32),
           N->getOperand(1),
           CurDAG->getTargetConstant(TriCore::subreg_odd, dl, MVT::i32)});
      ReplaceNode(N, Pair);
      return;
    }
    case TriCoreISD::SPLIT_PAIR64: {
      SDValue Src = N->getOperand(0);
      if (!SDValue(N, 0).use_empty()) {
        SDNode *Lo = CurDAG->getMachineNode(
            TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
            {Src, CurDAG->getTargetConstant(TriCore::subreg_even, dl,
                                            MVT::i32)});
        ReplaceUses(SDValue(N, 0), SDValue(Lo, 0));
      }
      if (!SDValue(N, 1).use_empty()) {
        SDNode *Hi = CurDAG->getMachineNode(
            TargetOpcode::EXTRACT_SUBREG, dl, MVT::i32,
            {Src, CurDAG->getTargetConstant(TriCore::subreg_odd, dl,
                                            MVT::i32)});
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
    case TriCoreISD::BR_CC: {
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);
      if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
        int64_t SImm = CN->getSExtValue();
        uint64_t UImm = CN->getZExtValue();
        unsigned ImmOpc = 0;
        uint64_t ImmVal = 0;
        switch (CC) {
        case ISD::SETEQ:
          if (isInt<4>(SImm)) {
            ImmOpc = TriCore::JEQ32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETNE:
          if (isInt<4>(SImm)) {
            ImmOpc = TriCore::JNE32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETLT:
          if (isInt<4>(SImm)) {
            ImmOpc = TriCore::JLT32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETGE:
          if (isInt<4>(SImm)) {
            ImmOpc = TriCore::JGE32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETULT:
          if (isUInt<4>(UImm)) {
            ImmOpc = TriCore::JLTU32_ri;
            ImmVal = UImm;
          }
          break;
        case ISD::SETUGE:
          if (isUInt<4>(UImm)) {
            ImmOpc = TriCore::JGEU32_ri;
            ImmVal = UImm;
          }
          break;
        default:
          break;
        }
        if (ImmOpc) {
          ReplaceNode(
              N, CurDAG->getMachineNode(
                     ImmOpc, dl, MVT::Other,
                     {LHS, CurDAG->getTargetConstant(ImmVal, dl, MVT::i32),
                      Dest, Chain}));
          return;
        }
      }
      unsigned Opc = 0;
      switch (CC) {
      case ISD::SETEQ:
        Opc = TriCore::JEQ32_rr;
        break;
      case ISD::SETNE:
        Opc = TriCore::JNE32_rr;
        break;
      case ISD::SETLT:
        Opc = TriCore::JLT32_rr;
        break;
      case ISD::SETGE:
        Opc = TriCore::JGE32_rr;
        break;
      case ISD::SETULT:
        Opc = TriCore::JLTU32_rr;
        break;
      case ISD::SETUGE:
        Opc = TriCore::JGEU32_rr;
        break;
      default:
        llvm_unreachable("Unsupported TriCore BR_CC condition code");
      }
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::Other,
                                            {LHS, RHS, Dest, Chain}));
      return;
    }
    case TriCoreISD::SETCC: {
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(0))->getZExtValue());
      SDValue LHS = N->getOperand(1);
      SDValue RHS = N->getOperand(2);
      if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
        int64_t SImm = CN->getSExtValue();
        uint64_t UImm = CN->getZExtValue();
        unsigned ImmOpc = 0;
        uint64_t ImmVal = 0;
        switch (CC) {
        case ISD::SETEQ:
          if (isInt<9>(SImm)) {
            ImmOpc = TriCore::EQ32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETNE:
          if (isInt<9>(SImm)) {
            ImmOpc = TriCore::NE32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETLT:
          if (isInt<9>(SImm)) {
            ImmOpc = TriCore::LT32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETGE:
          if (isInt<9>(SImm)) {
            ImmOpc = TriCore::GE32_ri;
            ImmVal = static_cast<uint64_t>(SImm);
          }
          break;
        case ISD::SETULT:
          if (isUInt<9>(UImm)) {
            ImmOpc = TriCore::LTU32_ri;
            ImmVal = UImm;
          }
          break;
        case ISD::SETUGE:
          if (isUInt<9>(UImm)) {
            ImmOpc = TriCore::GEU32_ri;
            ImmVal = UImm;
          }
          break;
        default:
          break;
        }
        if (ImmOpc) {
          ReplaceNode(
              N, CurDAG->getMachineNode(
                     ImmOpc, dl, MVT::i32, LHS,
                     CurDAG->getTargetConstant(ImmVal, dl, MVT::i32)));
          return;
        }
      }
      unsigned Opc = 0;
      switch (CC) {
      case ISD::SETEQ:
        Opc = TriCore::EQ32_rr;
        break;
      case ISD::SETNE:
        Opc = TriCore::NE32_rr;
        break;
      case ISD::SETLT:
        Opc = TriCore::LT32_rr;
        break;
      case ISD::SETGE:
        Opc = TriCore::GE32_rr;
        break;
      case ISD::SETULT:
        Opc = TriCore::LTU32_rr;
        break;
      case ISD::SETUGE:
        Opc = TriCore::GEU32_rr;
        break;
      default:
        llvm_unreachable("Unsupported TriCore SETCC condition code");
      }
      ReplaceNode(N, CurDAG->getMachineNode(Opc, dl, MVT::i32, LHS, RHS));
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
