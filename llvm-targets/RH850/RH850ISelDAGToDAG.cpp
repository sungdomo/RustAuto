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

      unsigned CondCodeImm = 0;
      switch (CC) {
      case ISD::SETEQ:
        CondCodeImm = 0x2;
        break;
      case ISD::SETNE:
        CondCodeImm = 0xA;
        break;
      case ISD::SETLT:
        CondCodeImm = 0x1;
        break;
      case ISD::SETGE:
        CondCodeImm = 0x9;
        break;
      case ISD::SETULT:
        CondCodeImm = 0xC;
        break;
      case ISD::SETUGE:
        CondCodeImm = 0x4;
        break;
      default:
        llvm_unreachable("Unsupported RH850 SETCC condition code");
      }

      SDValue CCImm = CurDAG->getTargetConstant(CondCodeImm, dl, MVT::i32);
      ReplaceNode(N, CurDAG->getMachineNode(RH850::SETF16, dl, MVT::i32,
                                            CCImm, SDValue(Cmp, 0)));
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
