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
    case TriCoreISD::BR_CC: {
      SDValue Chain = N->getOperand(0);
      auto CC = static_cast<ISD::CondCode>(
          cast<ConstantSDNode>(N->getOperand(1))->getZExtValue());
      SDValue LHS = N->getOperand(2);
      SDValue RHS = N->getOperand(3);
      SDValue Dest = N->getOperand(4);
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
      case ISD::SETULT:
        Opc = TriCore::LTU32_rr;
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
