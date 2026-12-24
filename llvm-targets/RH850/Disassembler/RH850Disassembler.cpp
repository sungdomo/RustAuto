//===-- RH850Disassembler.cpp - Disassembler for RH850 --------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCDecoder.h"
#include "llvm/MC/MCDecoderOps.h"
#include "llvm/MC/MCDisassembler/MCDisassembler.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"
#include "llvm/Support/Endian.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;
using namespace llvm::MCD;

#define DEBUG_TYPE "rh850-disassembler"

typedef MCDisassembler::DecodeStatus DecodeStatus;

namespace {
class RH850Disassembler : public MCDisassembler {
public:
  RH850Disassembler(const MCSubtargetInfo &STI, MCContext &Ctx)
      : MCDisassembler(STI, Ctx) {}

  DecodeStatus getInstruction(MCInst &MI, uint64_t &Size,
                              ArrayRef<uint8_t> Bytes, uint64_t Address,
                              raw_ostream &CStream) const override;
};
} // end anonymous namespace

static MCDisassembler *createRH850Disassembler(const Target &T,
                                                const MCSubtargetInfo &STI,
                                                MCContext &Ctx) {
  return new RH850Disassembler(STI, Ctx);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850Disassembler() {
  TargetRegistry::RegisterMCDisassembler(getTheRH850Target(),
                                         createRH850Disassembler);
}

static constexpr unsigned GPRDecoderTable[32] = {
    RH850::R0,  RH850::R1,  RH850::R2,  RH850::R3,  RH850::R4,  RH850::R5,
    RH850::R6,  RH850::R7,  RH850::R8,  RH850::R9,  RH850::R10, RH850::R11,
    RH850::R12, RH850::R13, RH850::R14, RH850::R15, RH850::R16, RH850::R17,
    RH850::R18, RH850::R19, RH850::R20, RH850::R21, RH850::R22, RH850::R23,
    RH850::R24, RH850::R25, RH850::R26, RH850::R27, RH850::R28, RH850::R29,
    RH850::R30, RH850::R31,
};

static constexpr unsigned WRDecoderTable[32] = {
    RH850::WR0,  RH850::WR1,  RH850::WR2,  RH850::WR3,  RH850::WR4,
    RH850::WR5,  RH850::WR6,  RH850::WR7,  RH850::WR8,  RH850::WR9,
    RH850::WR10, RH850::WR11, RH850::WR12, RH850::WR13, RH850::WR14,
    RH850::WR15, RH850::WR16, RH850::WR17, RH850::WR18, RH850::WR19,
    RH850::WR20, RH850::WR21, RH850::WR22, RH850::WR23, RH850::WR24,
    RH850::WR25, RH850::WR26, RH850::WR27, RH850::WR28, RH850::WR29,
    RH850::WR30, RH850::WR31,
};

static constexpr unsigned GPR64DecoderTable[12] = {
    RH850::R6_R7,   RH850::R8_R9,   RH850::R10_R11, RH850::R12_R13,
    RH850::R14_R15, RH850::R16_R17, RH850::R18_R19, RH850::R20_R21,
    RH850::R22_R23, RH850::R24_R25, RH850::R26_R27, RH850::R28_R29,
};

static DecodeStatus DecodeGPRRegisterClass(MCInst &MI, uint64_t RegNo,
                                           uint64_t Address,
                                           const MCDisassembler *Decoder) {
  if (RegNo >= 32)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(GPRDecoderTable[RegNo]));
  return MCDisassembler::Success;
}

static DecodeStatus DecodeWRRegisterClass(MCInst &MI, uint64_t RegNo,
                                          uint64_t Address,
                                          const MCDisassembler *Decoder) {
  if (RegNo >= 32)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(WRDecoderTable[RegNo]));
  return MCDisassembler::Success;
}

static DecodeStatus DecodeGPR64RegisterClass(MCInst &MI, uint64_t RegNo,
                                             uint64_t Address,
                                             const MCDisassembler *Decoder) {
  if (RegNo < 6 || RegNo > 28 || (RegNo & 1) != 0)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(GPR64DecoderTable[(RegNo - 6) / 2]));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm5(MCInst &MI, uint64_t Imm, uint64_t Address,
                                const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<5>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm16(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<16>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm23(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<23>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm32(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<32>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget9(MCInst &MI, uint64_t Imm, uint64_t Address,
                                    const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<9>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget17(MCInst &MI, uint64_t Imm, uint64_t Address,
                                     const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<17>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeLoop16(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(-static_cast<int64_t>(Imm << 1)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget22(MCInst &MI, uint64_t Imm, uint64_t Address,
                                     const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<22>(Imm)));
  return MCDisassembler::Success;
}

static bool decodeBINS32(MCInst &MI, uint32_t Insn) {
  if (((Insn >> 5) & 0x3Fu) != 0x3Fu || ((Insn >> 16) & 1u) != 0)
    return false;
  unsigned SubOp = (Insn >> 20) & 0x7Fu;
  unsigned Msb = 0;
  unsigned Lsb = (((Insn >> 27) & 1u) << 3) | ((Insn >> 17) & 7u);
  if (SubOp == 0b0001001u) {
    Msb = 16u + ((Insn >> 28) & 0xFu);
    Lsb += 16u;
  } else if (SubOp == 0b0001011u) {
    Msb = 16u + ((Insn >> 28) & 0xFu);
  } else if (SubOp == 0b0001101u) {
    Msb = (Insn >> 28) & 0xFu;
  } else {
    return false;
  }
  if (Msb < Lsb || Msb >= 32u)
    return false;
  unsigned Width = Msb - Lsb + 1u;
  unsigned Reg1 = Insn & 0x1Fu;
  unsigned Reg2 = (Insn >> 11) & 0x1Fu;
  MI.setOpcode(RH850::BINS32);
  MI.addOperand(MCOperand::createReg(GPRDecoderTable[Reg2]));
  MI.addOperand(MCOperand::createReg(GPRDecoderTable[Reg2]));
  MI.addOperand(MCOperand::createReg(GPRDecoderTable[Reg1]));
  MI.addOperand(MCOperand::createImm(Lsb));
  MI.addOperand(MCOperand::createImm(Width));
  return true;
}

#include "RH850GenDisassemblerTables.inc"

DecodeStatus RH850Disassembler::getInstruction(MCInst &MI, uint64_t &Size,
                                               ArrayRef<uint8_t> Bytes,
                                               uint64_t Address,
                                               raw_ostream &CStream) const {
  if (Bytes.size() < 2) {
    Size = 0;
    return MCDisassembler::Fail;
  }

  uint16_t HW0 = support::endian::read16le(Bytes.data());
  bool Is48 = ((HW0 & 0xFFE0u) == 0x0620u) ||
              (Bytes.size() >= 4 && (HW0 & 0xFFE0u) == 0x07A0u &&
               (support::endian::read16le(Bytes.data() + 2) & 1u) == 1u);
  if (Is48) {
    if (Bytes.size() < 6) {
      Size = 2;
      return MCDisassembler::Fail;
    }
    uint64_t Insn = static_cast<uint64_t>(HW0) |
                    (static_cast<uint64_t>(
                         support::endian::read32le(Bytes.data() + 2))
                     << 16);
    DecodeStatus Result =
        decodeInstruction(DecoderTable48, MI, Insn, Address, this, STI);
    if (Result != MCDisassembler::Fail) {
      Size = 6;
      return Result;
    }
    Size = 2;
    return MCDisassembler::Fail;
  }

  if ((HW0 & 0x0600u) == 0x0600u) {
    if (Bytes.size() < 4) {
      Size = 2;
      return MCDisassembler::Fail;
    }
    uint32_t Insn = support::endian::read32le(Bytes.data());
    if (decodeBINS32(MI, Insn)) {
      Size = 4;
      return MCDisassembler::Success;
    }
    DecodeStatus Result =
        decodeInstruction(DecoderTable32, MI, Insn, Address, this, STI);
    if (Result != MCDisassembler::Fail) {
      Size = 4;
      return Result;
    }
    Size = 2;
    return MCDisassembler::Fail;
  }

  if ((HW0 & 0xFFE0u) == 0x0060u) {
    // Per RH850G4MH SW UM, SLD.BU/SLD.HU forbid reg2 = r0 (bits 15..11 = 0);
    // 00000_000011_RRRRR is unambiguously JMP [reg1] (RET_LP when reg1 = r31).
    unsigned Reg1 = HW0 & 0x1Fu;
    if (Reg1 == 31) {
      MI.setOpcode(RH850::RET_LP);
    } else {
      MI.setOpcode(RH850::JMP_r);
      MI.addOperand(MCOperand::createReg(GPRDecoderTable[Reg1]));
    }
    Size = 2;
    return MCDisassembler::Success;
  }

  if ((HW0 & 0xFFC0u) == 0x0200u) {
    MI.setOpcode(RH850::CALLT16);
    MI.addOperand(MCOperand::createImm(HW0 & 0x3Fu));
    Size = 2;
    return MCDisassembler::Success;
  }

  DecodeStatus Result =
      decodeInstruction(DecoderTable16, MI, HW0, Address, this, STI);
  Size = 2;
  return Result;
}
