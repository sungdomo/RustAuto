//===-- RH850TargetTransformInfo.h - RH850 TTI ------------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850TARGETTRANSFORMINFO_H
#define LLVM_LIB_TARGET_RH850_RH850TARGETTRANSFORMINFO_H

#include "RH850Subtarget.h"
#include "RH850TargetMachine.h"
#include "llvm/Analysis/TargetTransformInfo.h"
#include "llvm/CodeGen/BasicTTIImpl.h"
#include "llvm/Support/MathExtras.h"

namespace llvm {

class RH850TTIImpl : public BasicTTIImplBase<RH850TTIImpl> {
  using BaseT = BasicTTIImplBase<RH850TTIImpl>;
  using TTI = TargetTransformInfo;
  friend BaseT;

  const RH850Subtarget *ST;
  const RH850TargetLowering *TLI;
  bool OptSize;

  const RH850Subtarget *getST() const { return ST; }
  const RH850TargetLowering *getTLI() const { return TLI; }

public:
  explicit RH850TTIImpl(const RH850TargetMachine *TM, const Function &F)
      : BaseT(TM, F.getDataLayout()), ST(TM->getSubtargetImpl(F)),
        TLI(ST->getTargetLowering()), OptSize(F.hasOptSize()) {}

  unsigned getNumberOfRegisters(unsigned ClassID) const override {
    if (ClassID == 1)
      return ST->hasSIMD() ? 32 : 0;
    return 32;
  }

  TypeSize getRegisterBitWidth(TTI::RegisterKind K) const override {
    switch (K) {
    case TTI::RGK_Scalar:
      return TypeSize::getFixed(32);
    case TTI::RGK_FixedWidthVector:
      return TypeSize::getFixed(ST->hasSIMD() ? 128 : 0);
    case TTI::RGK_ScalableVector:
      return TypeSize::getFixed(0);
    }
    llvm_unreachable("Unsupported register kind");
  }

  unsigned getMinVectorRegisterBitWidth() const override {
    return ST->hasSIMD() ? 128 : 0;
  }

  unsigned getMaxInterleaveFactor(ElementCount VF) const override {
    return (ST->hasSIMD() && !OptSize) ? 2 : 1;
  }

  void getUnrollingPreferences(Loop *L, ScalarEvolution &SE,
                               TTI::UnrollingPreferences &UP,
                               OptimizationRemarkEmitter *ORE) const override {
    BaseT::getUnrollingPreferences(L, SE, UP, ORE);
    const Function *F = L->getHeader()->getParent();
    if (F->hasOptSize()) {
      // Keep counted loops compact for 2-byte compressed ops and LOOP32.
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
    UP.Threshold = 48;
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
    if (!HasBaseReg || BaseGV || ScalableOffset != 0 || Scale != 0)
      return false;
    return isInt<16>(BaseOffset);
  }
};

} // end namespace llvm

#endif
