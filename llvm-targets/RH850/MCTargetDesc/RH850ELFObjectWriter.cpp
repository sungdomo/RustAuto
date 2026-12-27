//===-- RH850ELFObjectWriter.cpp - RH850 ELF Writer -----------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850FixupKinds.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCFixup.h"
#include "llvm/MC/MCObjectWriter.h"
#include "llvm/MC/MCValue.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

namespace {
class RH850ELFObjectWriter : public MCELFObjectTargetWriter {
public:
  explicit RH850ELFObjectWriter(uint8_t OSABI)
      : MCELFObjectTargetWriter(/*Is64Bit=*/false, OSABI, ELF::EM_V800,
                                /*HasRelocationAddend=*/true) {}

  ~RH850ELFObjectWriter() override = default;

protected:
  unsigned getRelocType(const MCFixup &Fixup, const MCValue &,
                        bool IsPCRel) const override {
    switch (static_cast<unsigned>(Fixup.getKind())) {
    case FK_NONE:
      return ELF::R_V850_NONE;
    case FK_Data_1:
      return ELF::R_V850_8;
    case FK_Data_2:
      return ELF::R_V850_16;
    case FK_Data_4:
      return IsPCRel ? ELF::R_V850_32_PCREL : ELF::R_V850_32;
    case RH850::fixup_rh850_pcrel9:
      return ELF::R_V850_9_PCREL;
    case RH850::fixup_rh850_pcrel17:
      return ELF::R_V850_17_PCREL;
    case RH850::fixup_rh850_pcrel22:
      return ELF::R_V850_22_PCREL;
    case RH850::fixup_rh850_sda16:
      return ELF::R_V850_SDA_16_16_OFFSET;
    case RH850::fixup_rh850_sda15_16:
      return ELF::R_V850_SDA_15_16_OFFSET;
    case RH850::fixup_rh850_sda16_split:
      return ELF::R_V850_SDA_16_16_SPLIT_OFFSET;
    default:
      llvm_unreachable("Unsupported RH850 ELF fixup kind");
    }
  }
};
} // end anonymous namespace

std::unique_ptr<MCObjectTargetWriter>
llvm::createRH850ELFObjectWriter(uint8_t OSABI) {
  return std::make_unique<RH850ELFObjectWriter>(OSABI);
}
