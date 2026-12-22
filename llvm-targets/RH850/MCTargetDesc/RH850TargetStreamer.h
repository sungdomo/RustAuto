//===-- RH850TargetStreamer.h - RH850 Target Streamer -----------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850TARGETSTREAMER_H
#define LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850TARGETSTREAMER_H

#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/MCSubtargetInfo.h"

namespace llvm {

class RH850TargetStreamer : public MCTargetStreamer {
public:
  explicit RH850TargetStreamer(MCStreamer &S);
};

class RH850TargetELFStreamer : public RH850TargetStreamer {
  const MCSubtargetInfo &STI;

public:
  RH850TargetELFStreamer(MCStreamer &S, const MCSubtargetInfo &STI);
  void finish() override;
};

} // end namespace llvm

#endif
