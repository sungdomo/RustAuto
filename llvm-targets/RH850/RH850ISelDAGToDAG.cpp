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

using namespace llvm;

#define DEBUG_TYPE "rh850-isel"
#define PASS_NAME "RH850 DAG->DAG Pattern Instruction Selection"

namespace {

class RH850DAGToDAGISel : public SelectionDAGISel {
public:
  RH850DAGToDAGISel() = delete;
  RH850DAGToDAGISel(RH850TargetMachine &TM, CodeGenOptLevel OptLevel)
      : SelectionDAGISel(TM, OptLevel) {}

  void Select(SDNode *N) override {
    if (N->isMachineOpcode()) {
      N->setNodeId(-1);
      return;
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
