//===-- TriCoreAsmBackend.cpp - TriCore Assembler Backend -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreFixupKinds.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/MC/MCAsmBackend.h"
#include "llvm/MC/MCAssembler.h"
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
class TriCoreAsmBackend : public MCAsmBackend {
  uint8_t OSABI;

public:
  TriCoreAsmBackend(const MCSubtargetInfo &STI, uint8_t OSABI)
      : MCAsmBackend(llvm::endianness::little), OSABI(OSABI) {}
  ~TriCoreAsmBackend() override = default;

  MCFixupKindInfo getFixupKindInfo(MCFixupKind Kind) const override {
    const static MCFixupKindInfo Infos[TriCore::NumTargetFixupKinds] = {
        {"fixup_tricore_pcrel4u", 8, 4, 0},
        {"fixup_tricore_pcrel8", 8, 8, 0},
        {"fixup_tricore_loop4", 8, 4, 0},
        {"fixup_tricore_pcrel15", 16, 15, 0},
        {"fixup_tricore_pcrel24", 8, 24, 0},
        {"fixup_tricore_hi16", 12, 16, 0},
        {"fixup_tricore_lo16", 12, 16, 0},
        {"fixup_tricore_bol_lo16", 16, 16, 0},
        {"fixup_tricore_sda16", 16, 16, 0},
        {"fixup_tricore_sda16_a1", 16, 16, 0},
        {"fixup_tricore_sda16_a8", 16, 16, 0},
        {"fixup_tricore_sda16_a9", 16, 16, 0},
        {"fixup_tricore_abs18", 12, 18, 0},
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
    if (Kind == TriCore::fixup_tricore_pcrel4u) {
      int32_t Disp4 = static_cast<int32_t>(Value) >> 1;
      Data[1] = (Data[1] & 0xF0) | static_cast<uint8_t>(Disp4 & 0x0F);
      return;
    }
    if (Kind == TriCore::fixup_tricore_pcrel8) {
      int32_t Disp8 = static_cast<int32_t>(Value) >> 1;
      Data[1] = static_cast<uint8_t>(Disp8 & 0xFF);
      return;
    }
    if (Kind == TriCore::fixup_tricore_loop4) {
      Data[1] = (Data[1] & 0xF0) |
                static_cast<uint8_t>((static_cast<int32_t>(Value) >> 1) & 0x0F);
      return;
    }
    if (Kind == TriCore::fixup_tricore_pcrel15) {
      int32_t Disp15 = static_cast<int32_t>(Value) >> 1;
      Data[2] = static_cast<uint8_t>(Disp15 & 0xFF);
      Data[3] = (Data[3] & 0x80) | static_cast<uint8_t>((Disp15 >> 8) & 0x7F);
      return;
    }
    if (Kind == TriCore::fixup_tricore_pcrel24) {
      int32_t Disp24 = static_cast<int32_t>(Value) >> 1;
      Data[1] = static_cast<uint8_t>((Disp24 >> 16) & 0xFF);
      Data[2] = static_cast<uint8_t>(Disp24 & 0xFF);
      Data[3] = static_cast<uint8_t>((Disp24 >> 8) & 0xFF);
      return;
    }
    if (Kind == TriCore::fixup_tricore_hi16 ||
        Kind == TriCore::fixup_tricore_lo16) {
      uint16_t Imm16 =
          (Kind == TriCore::fixup_tricore_hi16)
              ? static_cast<uint16_t>(
                    ((static_cast<uint32_t>(Value) + 0x8000) >> 16) & 0xFFFF)
              : static_cast<uint16_t>(Value & 0xFFFF);
      Data[1] = (Data[1] & 0x0F) | static_cast<uint8_t>((Imm16 & 0x0F) << 4);
      Data[2] = static_cast<uint8_t>((Imm16 >> 4) & 0xFF);
      Data[3] = (Data[3] & 0xF0) | static_cast<uint8_t>((Imm16 >> 12) & 0x0F);
      return;
    }
    if (Kind == TriCore::fixup_tricore_bol_lo16 ||
        Kind == TriCore::fixup_tricore_sda16 ||
        Kind == TriCore::fixup_tricore_sda16_a1 ||
        Kind == TriCore::fixup_tricore_sda16_a8 ||
        Kind == TriCore::fixup_tricore_sda16_a9) {
      uint16_t Imm16 = static_cast<uint16_t>(Value & 0xFFFF);
      Data[2] = static_cast<uint8_t>((Imm16 & 0x3F) |
                                     (((Imm16 >> 10) & 0x03) << 6));
      Data[3] = static_cast<uint8_t>(((Imm16 >> 12) & 0x0F) |
                                     (((Imm16 >> 6) & 0x0F) << 4));
      return;
    }
    if (Kind == TriCore::fixup_tricore_abs18) {
      uint32_t Addr = static_cast<uint32_t>(Value);
      uint32_t V = ((Addr >> 28) << 14) | (Addr & 0x3FFFu);
      Data[1] = (Data[1] & 0x0F) | static_cast<uint8_t>(((V >> 14) & 0x0F) << 4);
      Data[2] = static_cast<uint8_t>((V & 0x3F) | (((V >> 10) & 0x03) << 6));
      Data[3] = (Data[3] & 0x0C) |
                static_cast<uint8_t>(((V >> 12) & 0x03) |
                                     (((V >> 6) & 0x0F) << 4));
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
    return Opcode == TriCore::J16 || Opcode == TriCore::LOOP16 ||
           Opcode == TriCore::JZ16_d || Opcode == TriCore::JNZ16_d ||
           Opcode == TriCore::JZ16_d15 || Opcode == TriCore::JNZ16_d15 ||
           Opcode == TriCore::JZT16_d15 || Opcode == TriCore::JNZT16_d15;
  }

  bool fixupNeedsRelaxationAdvanced(const MCFragment &, const MCFixup &Fixup,
                                    const MCValue &, uint64_t Value,
                                    bool Resolved) const override {
    unsigned Kind = Fixup.getKind();
    if (Kind == TriCore::fixup_tricore_pcrel4u) {
      if (!Resolved)
        return true;
      int64_t Disp = static_cast<int64_t>(Value);
      return (Disp & 1) != 0 || Disp < 0 || Disp > 30;
    }
    if (Kind == TriCore::fixup_tricore_pcrel8) {
      if (!Resolved)
        return true;
      int64_t Disp = static_cast<int64_t>(Value);
      return (Disp & 1) != 0 || !isInt<8>(Disp >> 1);
    }
    if (Kind == TriCore::fixup_tricore_loop4) {
      if (!Resolved)
        return true;
      int64_t Disp = static_cast<int64_t>(Value);
      return (Disp & 1) != 0 || Disp < -32 || Disp > -2;
    }
    return false;
  }

  bool fixupNeedsRelaxation(const MCFixup &Fixup,
                            uint64_t Value) const override {
    unsigned Kind = Fixup.getKind();
    int64_t Disp = static_cast<int64_t>(Value);
    if (Kind == TriCore::fixup_tricore_pcrel4u)
      return (Disp & 1) != 0 || Disp < 0 || Disp > 30;
    if (Kind == TriCore::fixup_tricore_pcrel8)
      return (Disp & 1) != 0 || !isInt<8>(Disp >> 1);
    if (Kind == TriCore::fixup_tricore_loop4)
      return (Disp & 1) != 0 || Disp < -32 || Disp > -2;
    return false;
  }

  void relaxInstruction(MCInst &Inst,
                        const MCSubtargetInfo &STI) const override {
    switch (Inst.getOpcode()) {
    case TriCore::J16:
      Inst.setOpcode(TriCore::J32);
      break;
    case TriCore::LOOP16:
      Inst.setOpcode(TriCore::LOOP32);
      break;
    case TriCore::JZ16_d:
    case TriCore::JNZ16_d: {
      bool IsNZ = (Inst.getOpcode() == TriCore::JNZ16_d);
      MCInst Out;
      Out.setOpcode(IsNZ ? TriCore::JNE32_ri : TriCore::JEQ32_ri);
      Out.addOperand(Inst.getOperand(0));
      Out.addOperand(MCOperand::createImm(0));
      Out.addOperand(Inst.getOperand(1));
      Inst = std::move(Out);
      break;
    }
    case TriCore::JZ16_d15:
    case TriCore::JNZ16_d15: {
      bool IsNZ = (Inst.getOpcode() == TriCore::JNZ16_d15);
      MCInst Out;
      Out.setOpcode(IsNZ ? TriCore::JNE32_ri : TriCore::JEQ32_ri);
      Out.addOperand(MCOperand::createReg(TriCore::D15));
      Out.addOperand(MCOperand::createImm(0));
      Out.addOperand(Inst.getOperand(0));
      Inst = std::move(Out);
      break;
    }
    case TriCore::JZT16_d15:
    case TriCore::JNZT16_d15: {
      bool IsNZ = (Inst.getOpcode() == TriCore::JNZT16_d15);
      MCInst Out;
      Out.setOpcode(IsNZ ? TriCore::JNZT32 : TriCore::JZT32);
      Out.addOperand(MCOperand::createReg(TriCore::D15));
      Out.addOperand(Inst.getOperand(0));
      Out.addOperand(Inst.getOperand(1));
      Inst = std::move(Out);
      break;
    }
    default:
      llvm_unreachable("Unexpected instruction in TriCore relaxInstruction");
    }
  }

  std::unique_ptr<MCObjectTargetWriter>
  createObjectTargetWriter() const override {
    return createTriCoreELFObjectWriter(OSABI);
  }

  bool writeNopData(raw_ostream &OS, uint64_t Count,
                    const MCSubtargetInfo *STI) const override {
    if ((Count % 2) != 0)
      return false;
    uint64_t NopCount = Count / 2;
    while (NopCount--)
      OS.write("\x00\x00", 2); // 16-bit TriCore NOP
    return true;
  }
};
} // end anonymous namespace

MCAsmBackend *llvm::createTriCoreAsmBackend(const Target &T,
                                            const MCSubtargetInfo &STI,
                                            const MCRegisterInfo &MRI,
                                            const MCTargetOptions &Options) {
  return new TriCoreAsmBackend(STI, ELF::ELFOSABI_NONE);
}
