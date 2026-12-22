//===-- RH850TargetStreamer.cpp - RH850 Target Streamer -------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850TargetStreamer.h"
#include "RH850MCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCELFStreamer.h"

using namespace llvm;

RH850TargetStreamer::RH850TargetStreamer(MCStreamer &S)
    : MCTargetStreamer(S) {}

RH850TargetELFStreamer::RH850TargetELFStreamer(MCStreamer &S,
                                               const MCSubtargetInfo &STI)
    : RH850TargetStreamer(S), STI(STI) {}

void RH850TargetELFStreamer::finish() {
  auto &S = static_cast<MCELFStreamer &>(getStreamer());
  ELFObjectWriter &W = S.getWriter();
  unsigned EFlags = W.getELFHeaderEFlags();
  EFlags |= ELF::EF_RH850_ARCH_V3 | ELF::EF_RH850_R4_FIXED |
            ELF::EF_RH850_R5_FIXED | ELF::EF_RH850_R30_FIXED;
  if (STI.hasFeature(RH850::FeatureG4MH))
    EFlags |= ELF::EF_RH850_ARCH_G4MH;
  if (STI.hasFeature(RH850::FeatureFPU))
    EFlags |= ELF::EF_RH850_FPU_DOUBLE;
  if (STI.hasFeature(RH850::FeatureSIMD))
    EFlags |= ELF::EF_RH850_SIMD;
  W.setELFHeaderEFlags(EFlags);
}
