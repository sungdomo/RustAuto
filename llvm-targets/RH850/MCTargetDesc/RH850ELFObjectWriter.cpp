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
      return 0; // R_V800_NONE
    case FK_Data_1:
      return 1;
    case FK_Data_2:
      return 2;
    case FK_Data_4:
      return IsPCRel ? 4 : 3;
    case RH850::fixup_rh850_pcrel9:
      return 5; // R_RH850_9REL
    case RH850::fixup_rh850_pcrel22:
      return 6; // R_RH850_22REL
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
