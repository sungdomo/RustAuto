//===-- RH850MCAsmInfo.h - RH850 asm properties -----------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850MCASMINFO_H
#define LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850MCASMINFO_H

#include "llvm/MC/MCAsmInfoELF.h"

namespace llvm {

class MCTargetOptions;
class Triple;

class RH850MCAsmInfo : public MCAsmInfoELF {
  void anchor() override;

public:
  explicit RH850MCAsmInfo(const Triple &TT, const MCTargetOptions &Options);
};

} // end namespace llvm

#endif
