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
      return 0; // R_TRICORE_NONE
    case FK_Data_1:
      return 1; // R_TRICORE_8
    case FK_Data_2:
      return 2; // R_TRICORE_16
    case FK_Data_4:
      return IsPCRel ? 4 : 3; // R_TRICORE_32 / PC32
    case TriCore::fixup_tricore_pcrel15:
      return 5; // R_TRICORE_15REL
    case TriCore::fixup_tricore_pcrel24:
      return 6; // R_TRICORE_24REL
    case TriCore::fixup_tricore_hi16:
      return 7; // R_TRICORE_HI
    case TriCore::fixup_tricore_lo16:
      return 8; // R_TRICORE_LO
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
