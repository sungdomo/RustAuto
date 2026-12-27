//===-- TriCoreELFObjectWriter.cpp - TriCore ELF Writer -------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreFixupKinds.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCFixup.h"
#include "llvm/MC/MCObjectWriter.h"
#include "llvm/MC/MCValue.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

namespace {
class TriCoreELFObjectWriter : public MCELFObjectTargetWriter {
public:
  explicit TriCoreELFObjectWriter(uint8_t OSABI)
      : MCELFObjectTargetWriter(/*Is64Bit=*/false, OSABI, ELF::EM_TRICORE,
                                /*HasRelocationAddend=*/true) {}

  ~TriCoreELFObjectWriter() override = default;

protected:
  unsigned getRelocType(const MCFixup &Fixup, const MCValue &,
                        bool IsPCRel) const override {
    switch (static_cast<unsigned>(Fixup.getKind())) {
    case FK_NONE:
      return ELF::R_TRICORE_NONE;
    case FK_Data_1:
      return ELF::R_TRICORE_8ABS;
    case FK_Data_2:
      return ELF::R_TRICORE_16ABS;
    case FK_Data_4:
      return IsPCRel ? ELF::R_TRICORE_32REL : ELF::R_TRICORE_32ABS;
    case TriCore::fixup_tricore_pcrel15:
      return ELF::R_TRICORE_15REL;
    case TriCore::fixup_tricore_pcrel24:
      return ELF::R_TRICORE_24REL;
    case TriCore::fixup_tricore_hi16:
      return ELF::R_TRICORE_HI;
    case TriCore::fixup_tricore_lo16:
      return ELF::R_TRICORE_LO;
    case TriCore::fixup_tricore_bol_lo16:
      return ELF::R_TRICORE_LO2;
    case TriCore::fixup_tricore_sda16:
      return ELF::R_TRICORE_16SM;
    case TriCore::fixup_tricore_sda16_a1:
      return ELF::R_TRICORE_16SB;
    case TriCore::fixup_tricore_sda16_a8:
      return ELF::R_TRICORE_16S2;
    case TriCore::fixup_tricore_sda16_a9:
      return ELF::R_TRICORE_16S3;
    case TriCore::fixup_tricore_abs18:
      return ELF::R_TRICORE_18ABS;
    default:
      llvm_unreachable("Unsupported TriCore ELF fixup kind");
    }
  }
};
} // end anonymous namespace

std::unique_ptr<MCObjectTargetWriter>
llvm::createTriCoreELFObjectWriter(uint8_t OSABI) {
  return std::make_unique<TriCoreELFObjectWriter>(OSABI);
}
