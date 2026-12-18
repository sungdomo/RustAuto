//===-- RH850TargetInfo.cpp - RH850 Target Implementation -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"

namespace llvm {
Target &getTheRH850Target() {
  static Target TheRH850Target;
  return TheRH850Target;
}
} // namespace llvm

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850TargetInfo() {
  llvm::RegisterTarget<llvm::Triple::rh850> X(
      llvm::getTheRH850Target(), "rh850",
      "Renesas RH850 (G3M / G3KH / G4MH)", "RH850");
}
