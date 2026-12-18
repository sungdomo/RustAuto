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
      SDNode *Div = CurDAG->getMachineNode(
          IsSigned ? RH850::DIVQ32_rr : RH850::DIVQU32_rr, dl, MVT::i32,
          MVT::i32, N->getOperand(1), N->getOperand(0));
      ReplaceUses(SDValue(N, 0), SDValue(Div, IsRem ? 1 : 0));
      CurDAG->RemoveDeadNode(N);
      return;
    }
    case ISD::ConstantFP: {
      auto *CFP = cast<ConstantFPSDNode>(N);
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

      SDNode *Cmp =
          CurDAG->getMachineNode(RH850::CMP16_rr, dl, MVT::Glue, LHS, RHS);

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

      SDNode *Cmp =
          CurDAG->getMachineNode(RH850::CMP16_rr, dl, MVT::Glue, LHS, RHS);

      // RH850 condition codes (RH850G4MH SW UM Table 2.4):
      // Z=0x2, NZ=0xA, LT=0x6, GE=0xE, C/L=0x1, NC/NL=0x9.
      unsigned CondCodeImm = 0;
      switch (CC) {
      case ISD::SETEQ:
        CondCodeImm = 0x2;
        break;
      case ISD::SETNE:
        CondCodeImm = 0xA;
        break;
      case ISD::SETLT:
        CondCodeImm = 0x6;
        break;
      case ISD::SETGE:
        CondCodeImm = 0xE;
        break;
      case ISD::SETULT:
        CondCodeImm = 0x1;
        break;
      case ISD::SETUGE:
        CondCodeImm = 0x9;
        break;
      default:
        llvm_unreachable("Unsupported RH850 SETCC condition code");
      }

      SDValue CCImm = CurDAG->getTargetConstant(CondCodeImm, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF32, dl, MVT::i32,
                                            CCImm, SDValue(Cmp, 0)));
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
      SDNode *Cmp = CurDAG->getMachineNode(RH850::CMPF_S32, dl, MVT::Glue,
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
      SDNode *Cmp = CurDAG->getMachineNode(RH850::CMPF_S32, dl, MVT::Glue,
                                           FCondImm, LHS, RHS);
      SDNode *Trfsr = CurDAG->getMachineNode(RH850::TRFSR32, dl, MVT::Glue,
                                             SDValue(Cmp, 0));
      unsigned SetfCC = BranchOnZ ? 0x2 : 0xA;
      SDValue CCImm = CurDAG->getTargetConstant(SetfCC, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF32, dl, MVT::i32,
                                            CCImm, SDValue(Trfsr, 0)));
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
