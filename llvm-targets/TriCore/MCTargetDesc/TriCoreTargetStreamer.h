//===-- TriCoreTargetStreamer.h - TriCore Target Streamer -------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICORETARGETSTREAMER_H
#define LLVM_LIB_TARGET_TRICORE_MCTARGETDESC_TRICORETARGETSTREAMER_H

#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/MCSubtargetInfo.h"

namespace llvm {

class TriCoreTargetStreamer : public MCTargetStreamer {
public:
  explicit TriCoreTargetStreamer(MCStreamer &S);
};

class TriCoreTargetELFStreamer : public TriCoreTargetStreamer {
  const MCSubtargetInfo &STI;

public:
  TriCoreTargetELFStreamer(MCStreamer &S, const MCSubtargetInfo &STI);
  void finish() override;
};

} // end namespace llvm

#endif
