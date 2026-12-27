//===-- TriCoreFixupKinds.h - TriCore Specific Fixup Entries ----*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICOREFIXUPKINDS_H
#define LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICOREFIXUPKINDS_H

#include "llvm/MC/MCFixup.h"

namespace llvm::TriCore {

enum Fixups {
  fixup_tricore_pcrel4u = FirstTargetFixupKind,
  fixup_tricore_pcrel8,
  fixup_tricore_loop4,
  fixup_tricore_pcrel15,
  fixup_tricore_pcrel24,
  fixup_tricore_hi16,
  fixup_tricore_lo16,
  fixup_tricore_bol_lo16,
  fixup_tricore_sda16,
  fixup_tricore_sda16_a1,
  fixup_tricore_sda16_a8,
  fixup_tricore_sda16_a9,
  fixup_tricore_abs18,

  LastTargetFixupKind,
  NumTargetFixupKinds = LastTargetFixupKind - FirstTargetFixupKind
};

} // end namespace llvm::TriCore

#endif
