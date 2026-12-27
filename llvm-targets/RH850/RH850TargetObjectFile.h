//===-- RH850TargetObjectFile.h - RH850 Object Info -------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850TARGETOBJECTFILE_H
#define LLVM_LIB_TARGET_RH850_RH850TARGETOBJECTFILE_H

#include "llvm/CodeGen/TargetLoweringObjectFileImpl.h"

namespace llvm {

class RH850TargetObjectFile : public TargetLoweringObjectFileELF {
  MCSection *SmallDataSection = nullptr;
  MCSection *SmallBSSSection = nullptr;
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
