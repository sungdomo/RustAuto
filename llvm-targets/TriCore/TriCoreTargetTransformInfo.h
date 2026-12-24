//===-- TriCoreTargetTransformInfo.h - TriCore TTI --------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICORETARGETTRANSFORMINFO_H
#define LLVM_LIB_TARGET_TRICORE_TRICORETARGETTRANSFORMINFO_H

#include "TriCoreSubtarget.h"
#include "TriCoreTargetMachine.h"
#include "llvm/Analysis/TargetTransformInfo.h"
#include "llvm/CodeGen/BasicTTIImpl.h"
#include "llvm/Support/MathExtras.h"

namespace llvm {

class TriCoreTTIImpl : public BasicTTIImplBase<TriCoreTTIImpl> {
  using BaseT = BasicTTIImplBase<TriCoreTTIImpl>;
  using TTI = TargetTransformInfo;
  friend BaseT;

  const TriCoreSubtarget *ST;
  const TriCoreTargetLowering *TLI;

  const TriCoreSubtarget *getST() const { return ST; }
  const TriCoreTargetLowering *getTLI() const { return TLI; }

public:
  explicit TriCoreTTIImpl(const TriCoreTargetMachine *TM, const Function &F)
      : BaseT(TM, F.getDataLayout()), ST(TM->getSubtargetImpl(F)),
        TLI(ST->getTargetLowering()) {}

  void getUnrollingPreferences(Loop *L, ScalarEvolution &SE,
                               TTI::UnrollingPreferences &UP,
                               OptimizationRemarkEmitter *ORE) const override {
    BaseT::getUnrollingPreferences(L, SE, UP, ORE);
    const Function *F = L->getHeader()->getParent();
    if (F->hasOptSize()) {
      // Keep counted loops compact for 16-bit LOOP16 / post-inc emission.
      UP.Threshold = 0;
      UP.PartialThreshold = 0;
      UP.Partial = false;
      UP.Runtime = false;
      UP.UpperBound = false;
      UP.AllowExpensiveTripCount = false;
      UP.Count = 1;
      UP.MaxCount = 1;
      return;
    }
    // At -O2, cap unrolling so inner loops stay inside LOOP16 (-32..-2 B)
    // and avoid excessive .text bloat while preserving full throughput.
    UP.Threshold = 80;
    UP.PartialThreshold = 0;
    UP.Partial = false;
    UP.Runtime = false;
    UP.UpperBound = false;
    UP.MaxCount = 4;
  }

  bool isLegalAddressingMode(Type *Ty, GlobalValue *BaseGV, int64_t BaseOffset,
                             bool HasBaseReg, int64_t Scale, unsigned AddrSpace,
                             Instruction *I = nullptr,
                             int64_t ScalableOffset = 0) const override {
    if (BaseGV || ScalableOffset != 0)
      return false;
    if (Scale != 0 && Scale != 1 && Scale != 2 && Scale != 4 && Scale != 8)
      return false;
    // TriCore BOL addressing supports signed 16-bit offsets; short-offset
    // LD/ST supports signed 10-bit offsets.
    return isInt<16>(BaseOffset);
  }

  InstructionCost getIntImmCost(const APInt &Imm, Type *Ty,
                                TTI::TargetCostKind CostKind) const override {
    int64_t Val = Imm.getSExtValue();
    if (isInt<4>(Val))
      return TTI::TCC_Free;
    if (isInt<16>(Val))
      return TTI::TCC_Basic;
    return 2 * TTI::TCC_Basic;
  }
};

} // end namespace llvm

#endif
