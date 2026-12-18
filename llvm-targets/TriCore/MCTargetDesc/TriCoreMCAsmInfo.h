//===-- TriCoreMCAsmInfo.h - TriCore asm properties -------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICOREMCASMINFO_H
#define LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICOREMCASMINFO_H

#include "llvm/MC/MCAsmInfoELF.h"

namespace llvm {

class Triple;

class TriCoreMCAsmInfo : public MCAsmInfoELF {
  void anchor() override;

public:
  explicit TriCoreMCAsmInfo(const Triple &TT);
};

} // end namespace llvm

#endif
