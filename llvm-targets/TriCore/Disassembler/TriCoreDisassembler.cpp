//===-- TriCoreDisassembler.cpp - Disassembler for TriCore ----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TargetInfo/TriCoreTargetInfo.h"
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

#define DEBUG_TYPE "tricore-disassembler"

typedef MCDisassembler::DecodeStatus DecodeStatus;

namespace {
class TriCoreDisassembler : public MCDisassembler {
public:
  TriCoreDisassembler(const MCSubtargetInfo &STI, MCContext &Ctx)
      : MCDisassembler(STI, Ctx) {}

  DecodeStatus getInstruction(MCInst &MI, uint64_t &Size,
                              ArrayRef<uint8_t> Bytes, uint64_t Address,
                              raw_ostream &CStream) const override;
};
} // end anonymous namespace

static MCDisassembler *createTriCoreDisassembler(const Target &T,
                                                   const MCSubtargetInfo &STI,
                                                   MCContext &Ctx) {
  return new TriCoreDisassembler(STI, Ctx);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreDisassembler() {
  TargetRegistry::RegisterMCDisassembler(getTheTriCoreTarget(),
                                         createTriCoreDisassembler);
}

static constexpr unsigned DataRegsDecoderTable[16] = {
    TriCore::D0,  TriCore::D1,  TriCore::D2,  TriCore::D3,
    TriCore::D4,  TriCore::D5,  TriCore::D6,  TriCore::D7,
    TriCore::D8,  TriCore::D9,  TriCore::D10, TriCore::D11,
    TriCore::D12, TriCore::D13, TriCore::D14, TriCore::D15,
};

static constexpr unsigned AddrRegsDecoderTable[16] = {
    TriCore::A0,  TriCore::A1,  TriCore::A2,  TriCore::A3,
    TriCore::A4,  TriCore::A5,  TriCore::A6,  TriCore::A7,
    TriCore::A8,  TriCore::A9,  TriCore::A10, TriCore::A11,
    TriCore::A12, TriCore::A13, TriCore::A14, TriCore::A15,
};

static constexpr unsigned ExtRegsDecoderTable[8] = {
    TriCore::E0, TriCore::E2,  TriCore::E4,  TriCore::E6,
    TriCore::E8, TriCore::E10, TriCore::E12, TriCore::E14,
};

static DecodeStatus DecodeDataRegsRegisterClass(MCInst &MI, uint64_t RegNo,
                                                  uint64_t Address,
                                                  const MCDisassembler *Decoder) {
  if (RegNo >= 16)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(DataRegsDecoderTable[RegNo]));
  return MCDisassembler::Success;
}

static DecodeStatus DecodeAddrRegsRegisterClass(MCInst &MI, uint64_t RegNo,
                                                  uint64_t Address,
                                                  const MCDisassembler *Decoder) {
  if (RegNo >= 16)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(AddrRegsDecoderTable[RegNo]));
  return MCDisassembler::Success;
}

static DecodeStatus DecodeExtRegsRegisterClass(MCInst &MI, uint64_t RegNo,
                                                 uint64_t Address,
                                                 const MCDisassembler *Decoder) {
  if (RegNo >= 16 || (RegNo & 1) != 0)
    return MCDisassembler::Fail;
  MI.addOperand(MCOperand::createReg(ExtRegsDecoderTable[RegNo / 2]));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm4(MCInst &MI, uint64_t Imm, uint64_t Address,
                                const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<4>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm9(MCInst &MI, uint64_t Imm, uint64_t Address,
                                const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<9>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm10(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<10>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeSimm16(MCInst &MI, uint64_t Imm, uint64_t Address,
                                 const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<16>(Imm)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeUimm10_4(MCInst &MI, uint64_t Imm, uint64_t Address,
                                   const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(Imm << 2));
  return MCDisassembler::Success;
}

static DecodeStatus decodeUimm6_4(MCInst &MI, uint64_t Imm, uint64_t Address,
                                  const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(Imm << 2));
  return MCDisassembler::Success;
}

static DecodeStatus decodeUimm5_2(MCInst &MI, uint64_t Imm, uint64_t Address,
                                  const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(Imm << 1));
  return MCDisassembler::Success;
}

static DecodeStatus decodeAbs18(MCInst &MI, uint64_t Imm, uint64_t Address,
                                const MCDisassembler *Decoder) {
  uint32_t Addr = static_cast<uint32_t>(((Imm >> 14) << 28) | (Imm & 0x3FFFu));
  MI.addOperand(MCOperand::createImm(Addr));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget4u(MCInst &MI, uint64_t Imm, uint64_t Address,
                                     const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(static_cast<int64_t>(Imm << 1)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget8(MCInst &MI, uint64_t Imm, uint64_t Address,
                                    const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<9>(Imm << 1)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeLoop4(MCInst &MI, uint64_t Imm, uint64_t Address,
                                const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(static_cast<int64_t>(Imm) * 2 - 32));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget15(MCInst &MI, uint64_t Imm, uint64_t Address,
                                     const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<16>(Imm << 1)));
  return MCDisassembler::Success;
}

static DecodeStatus decodeBrTarget24(MCInst &MI, uint64_t Imm, uint64_t Address,
                                     const MCDisassembler *Decoder) {
  MI.addOperand(MCOperand::createImm(SignExtend64<25>(Imm << 1)));
  return MCDisassembler::Success;
}

#include "TriCoreGenDisassemblerTables.inc"

DecodeStatus TriCoreDisassembler::getInstruction(MCInst &MI, uint64_t &Size,
                                                 ArrayRef<uint8_t> Bytes,
                                                 uint64_t Address,
                                                 raw_ostream &CStream) const {
  if (Bytes.size() < 2) {
    Size = 0;
    return MCDisassembler::Fail;
  }

  // TriCore ISA encodes instruction width in bit 0 of the first byte:
  //   bit 0 == 0 -> 16-bit instruction
  //   bit 0 == 1 -> 32-bit instruction
  if ((Bytes[0] & 1u) == 0u) {
    uint16_t Insn = support::endian::read16le(Bytes.data());
    DecodeStatus Result =
        decodeInstruction(DecoderTable16, MI, Insn, Address, this, STI);
    Size = 2;
    return Result;
  }

  if (Bytes.size() < 4) {
    Size = 2;
    return MCDisassembler::Fail;
  }

  uint32_t Insn = support::endian::read32le(Bytes.data());
  DecodeStatus Result =
      decodeInstruction(DecoderTable32, MI, Insn, Address, this, STI);
  if (Result != MCDisassembler::Fail) {
    Size = 4;
    return Result;
  }
  Size = 2;
  return MCDisassembler::Fail;
}
