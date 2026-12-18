//===-- TriCoreTargetInfo.cpp - TriCore Target Implementation -------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "llvm/MC/TargetRegistry.h"

namespace llvm {
Target &getTheTriCoreTarget() {
  static Target TheTriCoreTarget;
  return TheTriCoreTarget;
}
} // namespace llvm

extern "C" LLVM_EXTERNAL_VISIBILITY void LLVMInitializeTriCoreTargetInfo() {
  llvm::RegisterTarget<llvm::Triple::tricore> X(
      llvm::getTheTriCoreTarget(), "tricore",
      "Infineon TriCore (AURIX TC1.6.2 / TC1.8)", "TriCore");
}
