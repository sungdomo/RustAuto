//===-- RH850AsmBackend.cpp - RH850 Assembler Backend ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850FixupKinds.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCAsmBackend.h"
#include "llvm/MC/MCAssembler.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCFixup.h"
#include "llvm/MC/MCObjectWriter.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/MCValue.h"
#include "llvm/Support/raw_ostream.h"

using namespace llvm;

namespace {
class RH850AsmBackend : public MCAsmBackend {
  uint8_t OSABI;

public:
  RH850AsmBackend(const MCSubtargetInfo &STI, uint8_t OSABI)
      : MCAsmBackend(llvm::endianness::little), OSABI(OSABI) {}
  ~RH850AsmBackend() override = default;

  MCFixupKindInfo getFixupKindInfo(MCFixupKind Kind) const override {
    const static MCFixupKindInfo Infos[RH850::NumTargetFixupKinds] = {
        {"fixup_rh850_pcrel9", 7, 9, 0},
        {"fixup_rh850_pcrel22", 0, 22, 0},
    };
    if (Kind < FirstTargetFixupKind)
      return MCAsmBackend::getFixupKindInfo(Kind);
    return Infos[Kind - FirstTargetFixupKind];
  }

  void applyFixup(const MCFragment &F, const MCFixup &Fixup,
                  const MCValue &Target, uint8_t *Data, uint64_t Value,
                  bool IsResolved) override {
    maybeAddReloc(F, Fixup, Target, Value, IsResolved);
    if (!IsResolved)
      return;

    unsigned Kind = Fixup.getKind();
    if (Kind == RH850::fixup_rh850_pcrel9) {
      int32_t Disp9 = static_cast<int32_t>(Value) >> 1;
      Data[0] = (Data[0] & 0x7F) | static_cast<uint8_t>((Disp9 & 0x1) << 7);
      Data[1] = static_cast<uint8_t>((Disp9 >> 1) & 0xFF);
      return;
    }
    if (Kind == RH850::fixup_rh850_pcrel22) {
      int32_t Disp22 = static_cast<int32_t>(Value) >> 1;
      Data[0] = (Data[0] & 0xC0) | static_cast<uint8_t>((Disp22 >> 16) & 0x3F);
      Data[2] = static_cast<uint8_t>(Disp22 & 0xFF);
      Data[3] = static_cast<uint8_t>((Disp22 >> 8) & 0xFF);
      return;
    }

    if (!Value)
      return;
    MCFixupKindInfo Info = getFixupKindInfo(Fixup.getKind());
    unsigned NumBytes = alignTo(Info.TargetSize + Info.TargetOffset, 8) / 8;
    for (unsigned i = 0; i != NumBytes; ++i)
      Data[i] |= static_cast<uint8_t>((Value >> (i * 8)) & 0xff);
  }

  std::unique_ptr<MCObjectTargetWriter>
  createObjectTargetWriter() const override {
    return createRH850ELFObjectWriter(OSABI);
  }

  bool writeNopData(raw_ostream &OS, uint64_t Count,
                    const MCSubtargetInfo *STI) const override {
    if ((Count % 2) != 0)
      return false;
    uint64_t NopCount = Count / 2;
    while (NopCount--)
      OS.write("\x00\x00", 2); // 16-bit RH850 NOP
    return true;
  }
};
} // end anonymous namespace

MCAsmBackend *llvm::createRH850AsmBackend(const Target &T,
                                          const MCSubtargetInfo &STI,
                                          const MCRegisterInfo &MRI,
                                          const MCTargetOptions &Options) {
  return new RH850AsmBackend(STI, ELF::ELFOSABI_NONE);
}
