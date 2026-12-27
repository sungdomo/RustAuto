//===-- RH850FixupKinds.h - RH850 Specific Fixup Entries --------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850FIXUPKINDS_H
#define LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850FIXUPKINDS_H

#include "llvm/MC/MCFixup.h"

namespace llvm::RH850 {

enum Fixups {
  fixup_rh850_pcrel9 = FirstTargetFixupKind,
  fixup_rh850_pcrel17,
  fixup_rh850_pcrel22,
  fixup_rh850_loop16,
  fixup_rh850_sda16,
  fixup_rh850_sda15_16,
  fixup_rh850_sda16_split,

  LastTargetFixupKind,
  NumTargetFixupKinds = LastTargetFixupKind - FirstTargetFixupKind
};

} // end namespace llvm::RH850

#endif
