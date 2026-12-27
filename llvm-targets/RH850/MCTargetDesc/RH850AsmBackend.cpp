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
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCELFObjectWriter.h"
#include "llvm/MC/MCFixup.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCObjectWriter.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/MCValue.h"
#include "llvm/Support/MathExtras.h"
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
        {"fixup_rh850_pcrel9", 4, 9, 0},
        {"fixup_rh850_pcrel17", 4, 17, 0},
        {"fixup_rh850_pcrel22", 0, 22, 0},
        {"fixup_rh850_loop16", 17, 15, 0},
        {"fixup_rh850_sda16", 0, 16, 0},
        {"fixup_rh850_sda15_16", 1, 15, 0},
        {"fixup_rh850_sda16_split", 0, 32, 0},
    };
    if (Kind < FirstTargetFixupKind)
      return MCAsmBackend::getFixupKindInfo(Kind);
    return Infos[Kind - FirstTargetFixupKind];
  }

  std::optional<bool> evaluateFixup(const MCFragment &, MCFixup &Fixup,
                                    MCValue &, uint64_t &) override {
    unsigned Kind = static_cast<unsigned>(Fixup.getKind());
    if (Kind == RH850::fixup_rh850_sda16 ||
        Kind == RH850::fixup_rh850_sda15_16 ||
        Kind == RH850::fixup_rh850_sda16_split)
      return false;
    return {};
  }

  void applyFixup(const MCFragment &F, const MCFixup &Fixup,
                  const MCValue &Target, uint8_t *Data, uint64_t Value,
                  bool IsResolved) override {
    unsigned Kind = Fixup.getKind();
    if (Kind == RH850::fixup_rh850_loop16) {
      int64_t NegDisp = -static_cast<int64_t>(Value);
      if (NegDisp < 0 || NegDisp > 65534 || (NegDisp & 1))
        getContext().reportError(Fixup.getLoc(),
                                 "RH850 16-bit loop displacement out of range");
      Data[2] = static_cast<uint8_t>((NegDisp & 0xFE) | 0x01);
      Data[3] = static_cast<uint8_t>((NegDisp >> 8) & 0xFF);
      return;
    }
    if (Kind == RH850::fixup_rh850_sda16 ||
        Kind == RH850::fixup_rh850_sda15_16 ||
        Kind == RH850::fixup_rh850_sda16_split) {
      maybeAddReloc(F, Fixup, Target, Value, false);
      return;
    }
    maybeAddReloc(F, Fixup, Target, Value, IsResolved);
    if (!IsResolved)
      return;
    if (Kind == RH850::fixup_rh850_pcrel9) {
      int64_t Disp = static_cast<int64_t>(Value);
      if (!isInt<9>(Disp) || (Disp & 1))
        getContext().reportError(Fixup.getLoc(),
                                 "RH850 9-bit PC-relative branch out of range");
      // Format III: ddddd 1011 ddd cccc (disp[8:4] in 15..11, disp[3:1] in 6..4)
      uint32_t U = static_cast<uint32_t>(Disp);
      Data[0] = (Data[0] & 0x8F) | static_cast<uint8_t>((U << 3) & 0x70);
      Data[1] = (Data[1] & 0x07) | static_cast<uint8_t>((U >> 1) & 0xF8);
      return;
    }
    if (Kind == RH850::fixup_rh850_pcrel17) {
      int64_t Disp = static_cast<int64_t>(Value);
      if (!isInt<17>(Disp) || (Disp & 1))
        getContext().reportError(Fixup.getLoc(),
                                 "RH850 17-bit PC-relative branch out of range");
      // Format VII Bcond disp17: 00000111111 D cccc | ddddddddddddddd 1
      uint32_t U = static_cast<uint32_t>(Disp);
      Data[0] = (Data[0] & 0xEF) | static_cast<uint8_t>((U >> 12) & 0x10);
      Data[2] = static_cast<uint8_t>((U & 0xFE) | 0x01);
      Data[3] = static_cast<uint8_t>((U >> 8) & 0xFF);
      return;
    }
    if (Kind == RH850::fixup_rh850_pcrel22) {
      int64_t Disp = static_cast<int64_t>(Value);
      if (!isInt<22>(Disp) || (Disp & 1))
        getContext().reportError(Fixup.getLoc(),
                                 "RH850 22-bit PC-relative jump out of range");
      // Format V: rrrrr 11110 DDDDDD | ddddddddddddddd 0 (byte displacement)
      uint32_t U = static_cast<uint32_t>(Disp);
      Data[0] = (Data[0] & 0xC0) | static_cast<uint8_t>((U >> 16) & 0x3F);
      Data[2] = static_cast<uint8_t>(U & 0xFE);
      Data[3] = static_cast<uint8_t>((U >> 8) & 0xFF);
      return;
    }

    if (!Value)
      return;
    MCFixupKindInfo Info = getFixupKindInfo(Fixup.getKind());
    unsigned NumBytes = alignTo(Info.TargetSize + Info.TargetOffset, 8) / 8;
    for (unsigned i = 0; i != NumBytes; ++i)
      Data[i] |= static_cast<uint8_t>((Value >> (i * 8)) & 0xff);
  }

  bool mayNeedRelaxation(unsigned Opcode, ArrayRef<MCOperand> Operands,
                         const MCSubtargetInfo &STI) const override {
    switch (Opcode) {
    case RH850::BV16:
    case RH850::BLTU16:
    case RH850::BEQ16:
    case RH850::BNH16:
    case RH850::BN16:
    case RH850::BR16:
    case RH850::BLT16:
    case RH850::BLE16:
    case RH850::BNV16:
    case RH850::BGEU16:
    case RH850::BNE16:
    case RH850::BH16:
    case RH850::BP16:
    case RH850::BSA16:
    case RH850::BGE16:
    case RH850::BGT16:
      return true;
    default:
      return false;
    }
  }

  bool fixupNeedsRelaxationAdvanced(const MCFragment &, const MCFixup &Fixup,
                                    const MCValue &, uint64_t Value,
                                    bool Resolved) const override {
    if (static_cast<unsigned>(Fixup.getKind()) != RH850::fixup_rh850_pcrel9)
      return false;
    if (!Resolved)
      return true;
    int64_t Disp = static_cast<int64_t>(Value);
    return !isInt<9>(Disp) || (Disp & 1) != 0;
  }

  bool fixupNeedsRelaxation(const MCFixup &Fixup,
                            uint64_t Value) const override {
    return static_cast<unsigned>(Fixup.getKind()) == RH850::fixup_rh850_pcrel9 &&
           (!isInt<9>(static_cast<int64_t>(Value)) || (Value & 1) != 0);
  }

  void relaxInstruction(MCInst &Inst,
                        const MCSubtargetInfo &STI) const override {
    switch (Inst.getOpcode()) {
    case RH850::BV16:   Inst.setOpcode(RH850::BV32);   break;
    case RH850::BLTU16: Inst.setOpcode(RH850::BLTU32); break;
    case RH850::BEQ16:  Inst.setOpcode(RH850::BEQ32);  break;
    case RH850::BNH16:  Inst.setOpcode(RH850::BNH32);  break;
    case RH850::BN16:   Inst.setOpcode(RH850::BN32);   break;
    case RH850::BR16:   Inst.setOpcode(RH850::BR32);   break;
    case RH850::BLT16:  Inst.setOpcode(RH850::BLT32);  break;
    case RH850::BLE16:  Inst.setOpcode(RH850::BLE32);  break;
    case RH850::BNV16:  Inst.setOpcode(RH850::BNV32);  break;
    case RH850::BGEU16: Inst.setOpcode(RH850::BGEU32); break;
    case RH850::BNE16:  Inst.setOpcode(RH850::BNE32);  break;
    case RH850::BH16:   Inst.setOpcode(RH850::BH32);   break;
    case RH850::BP16:   Inst.setOpcode(RH850::BP32);   break;
    case RH850::BSA16:  Inst.setOpcode(RH850::BSA32);  break;
    case RH850::BGE16:  Inst.setOpcode(RH850::BGE32);  break;
    case RH850::BGT16:  Inst.setOpcode(RH850::BGT32);  break;
    default:
      llvm_unreachable("Unexpected instruction in RH850 relaxInstruction");
    }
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
