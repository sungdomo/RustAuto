//===-- RH850MCCodeEmitter.cpp - Convert RH850 MCInst to bytes ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850FixupKinds.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "llvm/ADT/SmallVector.h"
#include "llvm/MC/MCCodeEmitter.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCFixup.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCInstrInfo.h"
#include "llvm/MC/MCRegisterInfo.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/Support/EndianStream.h"

#define DEBUG_TYPE "mccodeemitter"

namespace llvm {

class RH850MCCodeEmitter : public MCCodeEmitter {
  MCContext &Ctx;
  const MCInstrInfo &MCII;

  uint64_t getBinaryCodeForInstr(const MCInst &MI,
                                 SmallVectorImpl<MCFixup> &Fixups,
                                 const MCSubtargetInfo &STI) const;

  unsigned getMachineOpValue(const MCInst &MI, const MCOperand &MO,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getFixupOpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups, uint32_t Offset,
                           MCFixupKind Kind, bool PCRel = false) const;

  unsigned getBranch9TargetOpValue(const MCInst &MI, unsigned OpNo,
                                   SmallVectorImpl<MCFixup> &Fixups,
                                   const MCSubtargetInfo &STI) const;

  unsigned getBranch17TargetOpValue(const MCInst &MI, unsigned OpNo,
                                    SmallVectorImpl<MCFixup> &Fixups,
                                    const MCSubtargetInfo &STI) const;

  unsigned getBranch22TargetOpValue(const MCInst &MI, unsigned OpNo,
                                    SmallVectorImpl<MCFixup> &Fixups,
                                    const MCSubtargetInfo &STI) const;

  unsigned getLoop16TargetOpValue(const MCInst &MI, unsigned OpNo,
                                  SmallVectorImpl<MCFixup> &Fixups,
                                  const MCSubtargetInfo &STI) const;

  unsigned getImm32OpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups,
                           const MCSubtargetInfo &STI) const;

  unsigned getSda16OpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups,
                           const MCSubtargetInfo &STI) const;

  unsigned getSda15_16OpValue(const MCInst &MI, unsigned OpNo,
                              SmallVectorImpl<MCFixup> &Fixups,
                              const MCSubtargetInfo &STI) const;

  unsigned getSda16SplitOpValue(const MCInst &MI, unsigned OpNo,
                                SmallVectorImpl<MCFixup> &Fixups,
                                const MCSubtargetInfo &STI) const;

public:
  RH850MCCodeEmitter(MCContext &Ctx, const MCInstrInfo &MCII)
      : Ctx(Ctx), MCII(MCII) {}

  void encodeInstruction(const MCInst &MI, SmallVectorImpl<char> &CB,
                         SmallVectorImpl<MCFixup> &Fixups,
                         const MCSubtargetInfo &STI) const override;
};

void RH850MCCodeEmitter::encodeInstruction(const MCInst &MI,
                                           SmallVectorImpl<char> &CB,
                                           SmallVectorImpl<MCFixup> &Fixups,
                                           const MCSubtargetInfo &STI) const {
  const MCInstrDesc &Desc = MCII.get(MI.getOpcode());
  unsigned Size = Desc.getSize();
  uint64_t Bits = 0;
  if (MI.getOpcode() == RH850::BINS32) {
    const MCRegisterInfo *MRI = Ctx.getRegisterInfo();
    unsigned Reg2 = MRI->getEncodingValue(MI.getOperand(0).getReg());
    unsigned Reg1 = MRI->getEncodingValue(MI.getOperand(2).getReg());
    unsigned Pos = static_cast<unsigned>(MI.getOperand(3).getImm());
    unsigned Width = static_cast<unsigned>(MI.getOperand(4).getImm());
    unsigned Msb = Pos + Width - 1;
    unsigned Lsb = Pos;
    unsigned SubOp = (Msb >= 16 && Lsb >= 16) ? 0b0001001u
                     : (Msb >= 16)            ? 0b0001011u
                                              : 0b0001101u;
    Bits = ((static_cast<uint64_t>(Msb) & 0xFu) << 28) |
           ((static_cast<uint64_t>((Lsb >> 3) & 1u)) << 27) |
           (static_cast<uint64_t>(SubOp) << 20) |
           ((static_cast<uint64_t>(Lsb) & 7u) << 17) |
           ((static_cast<uint64_t>(Reg2) & 0x1Fu) << 11) |
           (0b111111ull << 5) |
           (static_cast<uint64_t>(Reg1) & 0x1Fu);
  } else {
    Bits = getBinaryCodeForInstr(MI, Fixups, STI);
  }

  if (Size == 2) {
    support::endian::write(CB, static_cast<uint16_t>(Bits),
                           llvm::endianness::little);
  } else if (Size == 4) {
    support::endian::write(CB, static_cast<uint32_t>(Bits),
                           llvm::endianness::little);
  } else if (Size == 6) {
    support::endian::write(CB, static_cast<uint16_t>(Bits & 0xFFFF),
                           llvm::endianness::little);
    support::endian::write(CB, static_cast<uint32_t>((Bits >> 16) & 0xFFFFFFFF),
                           llvm::endianness::little);
  } else {
    llvm_unreachable("Unexpected RH850 instruction byte size");
  }
}

unsigned RH850MCCodeEmitter::getMachineOpValue(
    const MCInst &MI, const MCOperand &MO, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  if (MO.isReg())
    return Ctx.getRegisterInfo()->getEncodingValue(MO.getReg());
  if (MO.isImm())
    return static_cast<unsigned>(MO.getImm());
  if (MO.isExpr()) {
    Fixups.push_back(MCFixup::create(0, MO.getExpr(), FK_Data_4));
    return 0;
  }
  llvm_unreachable("Unhandled MCOperand in RH850MCCodeEmitter");
}

unsigned RH850MCCodeEmitter::getFixupOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    uint32_t Offset, MCFixupKind Kind, bool PCRel) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>(MO.getImm());
  assert(MO.isExpr() && "Expected expr for RH850 fixup operand");
  Fixups.push_back(MCFixup::create(Offset, MO.getExpr(), Kind, PCRel));
  return 0;
}

unsigned RH850MCCodeEmitter::getBranch9TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 0, static_cast<MCFixupKind>(RH850::fixup_rh850_pcrel9),
      /*PCRel=*/true);
}

unsigned RH850MCCodeEmitter::getBranch17TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 0, static_cast<MCFixupKind>(RH850::fixup_rh850_pcrel17),
      /*PCRel=*/true);
}

unsigned RH850MCCodeEmitter::getBranch22TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 0, static_cast<MCFixupKind>(RH850::fixup_rh850_pcrel22),
      /*PCRel=*/true);
}

unsigned RH850MCCodeEmitter::getLoop16TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>((-MO.getImm()) >> 1);
  assert(MO.isExpr() && "Expected expr for RH850 loop16 target");
  Fixups.push_back(MCFixup::create(
      0, MO.getExpr(), static_cast<MCFixupKind>(RH850::fixup_rh850_loop16),
      /*PCRel=*/true));
  return 0;
}

unsigned RH850MCCodeEmitter::getImm32OpValue(const MCInst &MI, unsigned OpNo,
                                             SmallVectorImpl<MCFixup> &Fixups,
                                             const MCSubtargetInfo &STI) const {
  return getFixupOpValue(MI, OpNo, Fixups, 2, FK_Data_4);
}

unsigned RH850MCCodeEmitter::getSda16OpValue(const MCInst &MI, unsigned OpNo,
                                              SmallVectorImpl<MCFixup> &Fixups,
                                              const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 2, static_cast<MCFixupKind>(RH850::fixup_rh850_sda16));
}

unsigned RH850MCCodeEmitter::getSda15_16OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 2,
      static_cast<MCFixupKind>(RH850::fixup_rh850_sda15_16));
}

unsigned RH850MCCodeEmitter::getSda16SplitOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, 0,
      static_cast<MCFixupKind>(RH850::fixup_rh850_sda16_split));
}

MCCodeEmitter *createRH850MCCodeEmitter(const MCInstrInfo &MCII,
                                        MCContext &Ctx) {
  return new RH850MCCodeEmitter(Ctx, MCII);
}

#include "RH850GenMCCodeEmitter.inc"

} // end namespace llvm
