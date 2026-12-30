//===-- RH850TargetObjectFile.h - RH850 Object Info -------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850TARGETOBJECTFILE_H
#define LLVM_LIB_TARGET_RH850_RH850TARGETOBJECTFILE_H

#include "RustAutoTargetObjectFile.h"

namespace llvm {

class RH850TargetObjectFile
    : public rustauto::RustAutoTargetObjectFileBase<false> {
public:
  void Initialize(MCContext &Ctx, const TargetMachine &TM) override;
  void getModuleMetadata(Module &M) override;
};

} // end namespace llvm

#endif
