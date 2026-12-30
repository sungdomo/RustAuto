//===-- RustAutoCodeSizePhiFold.h - Shared -Oz PHI folding ------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOCODESIZEPHIFOLD_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOCODESIZEPHIFOLD_H

#include "llvm/Analysis/DomTreeUpdater.h"
#include "llvm/Analysis/TargetTransformInfo.h"
#include "llvm/IR/Dominators.h"
#include "llvm/IR/Function.h"
#include "llvm/IR/Instructions.h"
#include "llvm/Transforms/Utils/Local.h"
#include "llvm/Transforms/Utils/SimplifyCFGOptions.h"

namespace llvm::rustauto {

inline bool runCodeSizePhiFold(Function &F, DominatorTree &DT,
                               const TargetTransformInfo &TTI,
                               bool SpeculateBlocks) {
  bool Folded = false;
  for (BasicBlock &BB : F) {
    auto *PN = dyn_cast<PHINode>(BB.begin());
    if (!PN || PN->getNumIncomingValues() != 2)
      continue;
    if (isa<PHINode>(std::next(PN->getIterator())))
      continue;

    BasicBlock *BB0 = PN->getIncomingBlock(0);
    BasicBlock *BB1 = PN->getIncomingBlock(1);
    if (BB0 == BB1 || BB0 == &BB || BB1 == &BB)
      continue;

    auto *B0 = dyn_cast<BinaryOperator>(PN->getIncomingValue(0));
    auto *B1 = dyn_cast<BinaryOperator>(PN->getIncomingValue(1));
    if (!B0 || !B1 || B0 == B1 || !B0->hasOneUse() || !B1->hasOneUse())
      continue;
    if (B0->getOpcode() != B1->getOpcode() || !B0->isCommutative())
      continue;
    if (B0->getParent() != BB0 || B1->getParent() != BB1)
      continue;

    Value *Common = nullptr;
    Value *Other0 = nullptr;
    Value *Other1 = nullptr;
    for (unsigned i = 0; i < 2 && !Common; ++i) {
      for (unsigned j = 0; j < 2 && !Common; ++j) {
        if (B0->getOperand(i) == B1->getOperand(j)) {
          Common = B0->getOperand(i);
          Other0 = B0->getOperand(1 - i);
          Other1 = B1->getOperand(1 - j);
        }
      }
    }
    if (!Common || Other0 == B0 || Other1 == B1 || Common == B0 || Common == B1)
      continue;

    bool DomOk = isa<Argument>(Common) || isa<Constant>(Common);
    if (!DomOk) {
      if (auto *CI = dyn_cast<Instruction>(Common)) {
        DomOk = CI->getParent() != BB0 && CI->getParent() != BB1 &&
                DT.dominates(CI, &BB);
      }
    }
    if (!DomOk)
      continue;

    auto *NewPhi = PHINode::Create(PN->getType(), 2, PN->getName() + ".cmn",
                                   PN->getIterator());
    NewPhi->addIncoming(Other0, BB0);
    NewPhi->addIncoming(Other1, BB1);

    // Keep NewPhi on LHS and Common on RHS for two-address register tying.
    auto *NewBin = BinaryOperator::Create(B0->getOpcode(), NewPhi, Common, "",
                                          BB.getFirstInsertionPt());
    NewBin->copyIRFlags(B0);
    NewBin->andIRFlags(B1);
    NewBin->setDebugLoc(
        DebugLoc::getMergedLocation(B0->getDebugLoc(), B1->getDebugLoc()));

    PN->replaceAllUsesWith(NewBin);
    PN->eraseFromParent();
    B0->eraseFromParent();
    B1->eraseFromParent();
    Folded = true;
  }

  if (!Folded)
    return false;

  DomTreeUpdater DTU(DT, DomTreeUpdater::UpdateStrategy::Eager);
  SimplifyCFGOptions Opts;
  Opts.sinkCommonInsts(true).hoistCommonInsts(true);
  if (!SpeculateBlocks)
    Opts.speculateBlocks(false);
  for (unsigned Iter = 0; Iter < 16; ++Iter) {
    bool IterChanged = false;
    for (auto BI = F.begin(), BE = F.end(); BI != BE;) {
      BasicBlock *Cur = &*BI++;
      if (DTU.isBBPendingDeletion(Cur))
        continue;
      if (simplifyCFG(Cur, TTI, &DTU, Opts)) {
        DTU.flush();
        IterChanged = true;
        break;
      }
    }
    if (!IterChanged)
      break;
  }
  return true;
}

} // end namespace llvm::rustauto

#endif
