//===-- TriCoreTargetObjectFile.h - TriCore Object Info ---------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICORETARGETOBJECTFILE_H
#define LLVM_LIB_TARGET_TRICORE_TRICORETARGETOBJECTFILE_H

#include "llvm/CodeGen/TargetLoweringObjectFileImpl.h"

namespace llvm {

class TriCoreTargetObjectFile : public TargetLoweringObjectFileELF {
  MCSection *SmallDataSection = nullptr;
  MCSection *SmallBSSSection = nullptr;
  MCSection *SmallRODataSection = nullptr;
  unsigned SSThreshold = 0;

public:
  void Initialize(MCContext &Ctx, const TargetMachine &TM) override;

  bool isInSmallSection(uint64_t Size) const;
  bool isGlobalInSmallSection(const GlobalObject *GO,
                              const TargetMachine &TM) const;

  MCSection *SelectSectionForGlobal(const GlobalObject *GO, SectionKind Kind,
                                    const TargetMachine &TM) const override;

  void getModuleMetadata(Module &M) override;
};

} // end namespace llvm

#endif
