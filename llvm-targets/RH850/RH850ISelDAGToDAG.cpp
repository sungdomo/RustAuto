//===-- RH850ISelDAGToDAG.cpp - RH850 DAG-to-DAG Inst Selector ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "RH850Subtarget.h"
#include "RH850TargetMachine.h"
#include "llvm/CodeGen/SelectionDAGISel.h"
#include "llvm/Support/ErrorHandling.h"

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

public:
  RH850DAGToDAGISel() = delete;
  RH850DAGToDAGISel(RH850TargetMachine &TM, CodeGenOptLevel OptLevel)
      : SelectionDAGISel(TM, OptLevel) {}

  bool runOnMachineFunction(MachineFunction &MF) override {
    Subtarget = &MF.getSubtarget<RH850Subtarget>();
    return SelectionDAGISel::runOnMachineFunction(MF);
  }

  SDNode *emitIntCmp(const SDLoc &dl, SDValue LHS, SDValue RHS) {
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Imm = CN->getSExtValue();
      if (isInt<5>(Imm))
        return CurDAG->getMachineNode(
            RH850::CMP16_ri, dl, MVT::Glue, LHS,
            CurDAG->getTargetConstant(Imm, dl, MVT::i32));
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
      ReplaceNode(N, CurDAG->getMachineNode(RH850::ADDI32_ri, dl, MVT::i32,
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
      unsigned Opc =
          Subtarget->hasFixedDiv()
              ? (IsSigned ? RH850::DIV32_rr : RH850::DIVU32_rr)
              : (IsSigned ? RH850::DIVQ32_rr : RH850::DIVQU32_rr);
      SDNode *Div = CurDAG->getMachineNode(
          Opc, dl, MVT::i32, MVT::i32, N->getOperand(1), N->getOperand(0));
      ReplaceUses(SDValue(N, 0), SDValue(Div, IsRem ? 1 : 0));
      CurDAG->RemoveDeadNode(N);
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
    case ISD::ADDE:
    case ISD::SUBE: {
      unsigned Opc =
          (N->getOpcode() == ISD::ADDE) ? RH850::ADF32_rrr : RH850::SBF32_rrr;
      SDValue CC = CurDAG->getTargetConstant(0x1, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(
                         Opc, dl, MVT::i32, MVT::Glue,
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
      SDNode *C32 = CurDAG->getMachineNode(
          RH850::MOV48_ri, dl, MVT::i32,
          CurDAG->getTargetConstant(32, dl, MVT::i32));
      SDValue CC_S = CurDAG->getTargetConstant(0x4, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::CMOV32_rrr, dl, MVT::i32,
                         {CC_S, SDValue(C32, 0), SDValue(Sub1, 0),
                          SDValue(Sub1, 1)}));
      return;
    }
    case ISD::SELECT: {
      EVT VT = N->getValueType(0);
      SDNode *Cmp = CurDAG->getMachineNode(
          RH850::CMP16_ri, dl, MVT::Glue, N->getOperand(0),
          CurDAG->getTargetConstant(0, dl, MVT::i32));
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
          int32_t SW = static_cast<int32_t>(W);
          if (isInt<5>(SW))
            return SDValue(
                CurDAG->getMachineNode(
                    RH850::MOV16_ri, dl, MVT::i32,
                    CurDAG->getTargetConstant(SW, dl, MVT::i32)),
                0);
          return SDValue(
              CurDAG->getMachineNode(
                  RH850::MOV48_ri, dl, MVT::i32,
                  CurDAG->getTargetConstant(W, dl, MVT::i32)),
              0);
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
      int32_t SBits = static_cast<int32_t>(Bits);
      if (isInt<5>(SBits)) {
        ReplaceNode(N, CurDAG->getMachineNode(
                           RH850::MOV16_ri, dl, MVT::f32,
                           CurDAG->getTargetConstant(SBits, dl, MVT::i32)));
        return;
      }
      ReplaceNode(N, CurDAG->getMachineNode(
                         RH850::MOV48_ri, dl, MVT::f32,
                         CurDAG->getTargetConstant(Bits, dl, MVT::i32)));
      return;
    }
    case RH850ISD::BR_CC: {
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);

      SDNode *Cmp = emitIntCmp(dl, LHS, RHS);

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

      SDNode *Cmp = emitIntCmp(dl, LHS, RHS);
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

      SDNode *Cmp = emitIntCmp(dl, LHS, RHS);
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

      unsigned FCond = 0;
      bool BranchOnZ = true;
      mapRH850FloatCC(CC, FCond, BranchOnZ);

      SDValue FCondImm = CurDAG->getTargetConstant(FCond, dl, MVT::i32);
      unsigned CmpOpc = (LHS.getValueType() == MVT::f64) ? RH850::CMPF_D32
                                                         : RH850::CMPF_S32;
      SDNode *Cmp = CurDAG->getMachineNode(CmpOpc, dl, MVT::Glue,
                                           FCondImm, LHS, RHS);
      SDNode *Trfsr = CurDAG->getMachineNode(RH850::TRFSR32, dl, MVT::Glue,
                                             SDValue(Cmp, 0));
      unsigned BrOpc = BranchOnZ ? RH850::BEQ16 : RH850::BNE16;
      ReplaceNode(N, CurDAG->getMachineNode(BrOpc, dl, MVT::Other,
                                            {Dest, Chain, SDValue(Trfsr, 0)}));
      return;
    }
    case RH850ISD::FSETCC: {
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(0))->getZExtValue());
      SDValue LHS = N->getOperand(1);
      SDValue RHS = N->getOperand(2);

      unsigned FCond = 0;
      bool BranchOnZ = true;
      mapRH850FloatCC(CC, FCond, BranchOnZ);

      SDValue FCondImm = CurDAG->getTargetConstant(FCond, dl, MVT::i32);
      unsigned CmpOpc = (LHS.getValueType() == MVT::f64) ? RH850::CMPF_D32
                                                         : RH850::CMPF_S32;
      SDNode *Cmp = CurDAG->getMachineNode(CmpOpc, dl, MVT::Glue,
                                           FCondImm, LHS, RHS);
      SDNode *Trfsr = CurDAG->getMachineNode(RH850::TRFSR32, dl, MVT::Glue,
                                             SDValue(Cmp, 0));
      unsigned SetfCC = BranchOnZ ? 0x2 : 0xA;
      SDValue CCImm = CurDAG->getTargetConstant(SetfCC, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF32, dl, MVT::i32,
                                            CCImm, SDValue(Trfsr, 0)));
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

      unsigned FCond = 0;
      bool BranchOnZ = true;
      mapRH850FloatCC(CC, FCond, BranchOnZ);
      if (!BranchOnZ)
        std::swap(TVal, FVal);

      SDValue FCondImm = CurDAG->getTargetConstant(FCond, dl, MVT::i32);
      unsigned CmpOpc = (LHS.getValueType() == MVT::f64) ? RH850::CMPF_D32
                                                         : RH850::CMPF_S32;
      SDNode *Cmp =
          CurDAG->getMachineNode(CmpOpc, dl, MVT::Glue, FCondImm, LHS, RHS);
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
