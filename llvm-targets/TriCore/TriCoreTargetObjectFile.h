//===-- TriCoreTargetObjectFile.h - TriCore Object Info ---------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICORETARGETOBJECTFILE_H
#define LLVM_LIB_TARGET_TRICORE_TRICORETARGETOBJECTFILE_H

#include "RustAutoTargetObjectFile.h"

namespace llvm {

class TriCoreTargetObjectFile
    : public rustauto::RustAutoTargetObjectFileBase<true> {
public:
  void Initialize(MCContext &Ctx, const TargetMachine &TM) override;
  void getModuleMetadata(Module &M) override;
};

} // end namespace llvm

#endif
