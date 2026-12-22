//===-- TriCoreTargetStreamer.cpp - TriCore Target Streamer ---------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreTargetStreamer.h"
#include "TriCoreMCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCELFStreamer.h"

using namespace llvm;

TriCoreTargetStreamer::TriCoreTargetStreamer(MCStreamer &S)
    : MCTargetStreamer(S) {}

TriCoreTargetELFStreamer::TriCoreTargetELFStreamer(MCStreamer &S,
                                                   const MCSubtargetInfo &STI)
    : TriCoreTargetStreamer(S), STI(STI) {}

void TriCoreTargetELFStreamer::finish() {
  auto &S = static_cast<MCELFStreamer &>(getStreamer());
  ELFObjectWriter &W = S.getWriter();
  unsigned EFlags = W.getELFHeaderEFlags();
  if (STI.hasFeature(TriCore::FeatureTC18))
    EFlags |= ELF::EF_TRICORE_V1_8;
  else if (STI.hasFeature(TriCore::FeatureTC162))
    EFlags |= ELF::EF_TRICORE_V1_6_2;
  W.setELFHeaderEFlags(EFlags);
}
