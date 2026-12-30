//===-- TriCoreMCCodeEmitter.cpp - Convert TriCore MCInst to bytes --------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreFixupKinds.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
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
#include "llvm/Support/ErrorHandling.h"

#define DEBUG_TYPE "mccodeemitter"

namespace llvm {

class TriCoreMCCodeEmitter : public MCCodeEmitter {
  MCContext &Ctx;
  const MCInstrInfo &MCII;

  uint64_t getBinaryCodeForInstr(const MCInst &MI,
                                 SmallVectorImpl<MCFixup> &Fixups,
                                 const MCSubtargetInfo &STI) const;

  unsigned getMachineOpValue(const MCInst &MI, const MCOperand &MO,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getFixupOpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups, MCFixupKind Kind,
                           bool PCRel = false) const;

  unsigned getScaled4OpValue(const MCInst &MI, unsigned OpNo,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getScaled4_4OpValue(const MCInst &MI, unsigned OpNo,
                               SmallVectorImpl<MCFixup> &Fixups,
                               const MCSubtargetInfo &STI) const;

  unsigned getScaled2_4OpValue(const MCInst &MI, unsigned OpNo,
                               SmallVectorImpl<MCFixup> &Fixups,
                               const MCSubtargetInfo &STI) const;

  unsigned getAbs18OpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups,
                           const MCSubtargetInfo &STI) const;

  unsigned getBranch4uTargetOpValue(const MCInst &MI, unsigned OpNo,
                                     SmallVectorImpl<MCFixup> &Fixups,
                                     const MCSubtargetInfo &STI) const;

  unsigned getBranch8TargetOpValue(const MCInst &MI, unsigned OpNo,
                                   SmallVectorImpl<MCFixup> &Fixups,
                                   const MCSubtargetInfo &STI) const;

  unsigned getLoop4TargetOpValue(const MCInst &MI, unsigned OpNo,
                                 SmallVectorImpl<MCFixup> &Fixups,
                                 const MCSubtargetInfo &STI) const;

  unsigned getBranch15TargetOpValue(const MCInst &MI, unsigned OpNo,
                                    SmallVectorImpl<MCFixup> &Fixups,
                                    const MCSubtargetInfo &STI) const;

  unsigned getBranch24TargetOpValue(const MCInst &MI, unsigned OpNo,
                                    SmallVectorImpl<MCFixup> &Fixups,
                                    const MCSubtargetInfo &STI) const;

  unsigned getHi16OpValue(const MCInst &MI, unsigned OpNo,
                          SmallVectorImpl<MCFixup> &Fixups,
                          const MCSubtargetInfo &STI) const;

  unsigned getLo16OpValue(const MCInst &MI, unsigned OpNo,
                          SmallVectorImpl<MCFixup> &Fixups,
                          const MCSubtargetInfo &STI) const;

  unsigned getBolLo16OpValue(const MCInst &MI, unsigned OpNo,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getSda16OpValue(const MCInst &MI, unsigned OpNo,
                           SmallVectorImpl<MCFixup> &Fixups,
                           const MCSubtargetInfo &STI) const;

  unsigned getSda16A1OpValue(const MCInst &MI, unsigned OpNo,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getSda16A8OpValue(const MCInst &MI, unsigned OpNo,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getSda16A9OpValue(const MCInst &MI, unsigned OpNo,
                             SmallVectorImpl<MCFixup> &Fixups,
                             const MCSubtargetInfo &STI) const;

  unsigned getAbs18SymOpValue(const MCInst &MI, unsigned OpNo,
                              SmallVectorImpl<MCFixup> &Fixups,
                              const MCSubtargetInfo &STI) const;

public:
  TriCoreMCCodeEmitter(MCContext &Ctx, const MCInstrInfo &MCII)
      : Ctx(Ctx), MCII(MCII) {}

  void encodeInstruction(const MCInst &MI, SmallVectorImpl<char> &CB,
                         SmallVectorImpl<MCFixup> &Fixups,
                         const MCSubtargetInfo &STI) const override;
};

void TriCoreMCCodeEmitter::encodeInstruction(const MCInst &MI,
                                             SmallVectorImpl<char> &CB,
                                             SmallVectorImpl<MCFixup> &Fixups,
                                             const MCSubtargetInfo &STI) const {
  const MCInstrDesc &Desc = MCII.get(MI.getOpcode());
  unsigned Size = Desc.getSize();
  uint64_t Bits = getBinaryCodeForInstr(MI, Fixups, STI);

  if (Size == 2) {
    support::endian::write(CB, static_cast<uint16_t>(Bits),
                           llvm::endianness::little);
  } else if (Size == 4) {
    support::endian::write(CB, static_cast<uint32_t>(Bits),
                           llvm::endianness::little);
  } else {
    llvm_unreachable("Unexpected TriCore instruction byte size");
  }
}

unsigned TriCoreMCCodeEmitter::getMachineOpValue(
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
  llvm_unreachable("Unhandled MCOperand in TriCoreMCCodeEmitter");
}

unsigned TriCoreMCCodeEmitter::getScaled4OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (!MO.isImm())
    report_fatal_error("Expected imm for TriCore scaled-4 operand");
  int64_t Imm = MO.getImm();
  if ((Imm & 3) != 0 || Imm < 0 || Imm > 1020)
    report_fatal_error("TriCore scaled-4 operand out of range");
  return static_cast<unsigned>(Imm >> 2);
}

unsigned TriCoreMCCodeEmitter::getScaled4_4OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (!MO.isImm())
    report_fatal_error("Expected imm for TriCore 4-bit scaled-4 operand");
  int64_t Imm = MO.getImm();
  if ((Imm & 3) != 0 || Imm < 0 || Imm > 60)
    report_fatal_error("TriCore 4-bit scaled-4 operand out of range");
  return static_cast<unsigned>(Imm >> 2);
}

unsigned TriCoreMCCodeEmitter::getScaled2_4OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (!MO.isImm())
    report_fatal_error("Expected imm for TriCore 4-bit scaled-2 operand");
  int64_t Imm = MO.getImm();
  if ((Imm & 1) != 0 || Imm < 0 || Imm > 30)
    report_fatal_error("TriCore 4-bit scaled-2 operand out of range");
  return static_cast<unsigned>(Imm >> 1);
}

unsigned TriCoreMCCodeEmitter::getAbs18OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (!MO.isImm())
    report_fatal_error("Expected constant imm for TriCore abs18 operand");
  uint32_t Addr = static_cast<uint32_t>(MO.getImm());
  if ((Addr & 0x0FFFC000u) != 0)
    report_fatal_error("TriCore abs18 address out of range");
  return ((Addr >> 28) << 14) | (Addr & 0x3FFFu);
}

unsigned TriCoreMCCodeEmitter::getBranch4uTargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>((MO.getImm() >> 1) & 0x0F);
  if (!MO.isExpr())
    report_fatal_error("Expected expr for TriCore branch4u target");
  Fixups.push_back(MCFixup::create(
      0, MO.getExpr(), static_cast<MCFixupKind>(TriCore::fixup_tricore_pcrel4u),
      /*PCRel=*/true));
  return 0;
}

unsigned TriCoreMCCodeEmitter::getBranch8TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>(MO.getImm() >> 1);
  if (!MO.isExpr())
    report_fatal_error("Expected expr for TriCore branch8 target");
  Fixups.push_back(MCFixup::create(
      0, MO.getExpr(), static_cast<MCFixupKind>(TriCore::fixup_tricore_pcrel8),
      /*PCRel=*/true));
  return 0;
}

unsigned TriCoreMCCodeEmitter::getLoop4TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>(((MO.getImm() + 32) >> 1) & 0x0F);
  if (!MO.isExpr())
    report_fatal_error("Expected expr for TriCore loop4 target");
  Fixups.push_back(MCFixup::create(
      0, MO.getExpr(), static_cast<MCFixupKind>(TriCore::fixup_tricore_loop4),
      /*PCRel=*/true));
  return 0;
}

unsigned TriCoreMCCodeEmitter::getFixupOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    MCFixupKind Kind, bool PCRel) const {
  const MCOperand &MO = MI.getOperand(OpNo);
  if (MO.isImm())
    return static_cast<unsigned>(MO.getImm());
  if (!MO.isExpr())
    report_fatal_error("Expected expr for TriCore fixup operand");
  Fixups.push_back(MCFixup::create(0, MO.getExpr(), Kind, PCRel));
  return 0;
}

unsigned TriCoreMCCodeEmitter::getBranch15TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, static_cast<MCFixupKind>(TriCore::fixup_tricore_pcrel15),
      /*PCRel=*/true);
}

unsigned TriCoreMCCodeEmitter::getBranch24TargetOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, static_cast<MCFixupKind>(TriCore::fixup_tricore_pcrel24),
      /*PCRel=*/true);
}

unsigned TriCoreMCCodeEmitter::getHi16OpValue(const MCInst &MI, unsigned OpNo,
                                              SmallVectorImpl<MCFixup> &Fixups,
                                              const MCSubtargetInfo &STI) const {
  return getFixupOpValue(MI, OpNo, Fixups,
                         static_cast<MCFixupKind>(TriCore::fixup_tricore_hi16));
}

unsigned TriCoreMCCodeEmitter::getLo16OpValue(const MCInst &MI, unsigned OpNo,
                                              SmallVectorImpl<MCFixup> &Fixups,
                                              const MCSubtargetInfo &STI) const {
  return getFixupOpValue(MI, OpNo, Fixups,
                         static_cast<MCFixupKind>(TriCore::fixup_tricore_lo16));
}

unsigned TriCoreMCCodeEmitter::getBolLo16OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups,
      static_cast<MCFixupKind>(TriCore::fixup_tricore_bol_lo16));
}

unsigned TriCoreMCCodeEmitter::getSda16OpValue(const MCInst &MI, unsigned OpNo,
                                               SmallVectorImpl<MCFixup> &Fixups,
                                               const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups, static_cast<MCFixupKind>(TriCore::fixup_tricore_sda16));
}

unsigned TriCoreMCCodeEmitter::getSda16A1OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups,
      static_cast<MCFixupKind>(TriCore::fixup_tricore_sda16_a1));
}

unsigned TriCoreMCCodeEmitter::getSda16A8OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups,
      static_cast<MCFixupKind>(TriCore::fixup_tricore_sda16_a8));
}

unsigned TriCoreMCCodeEmitter::getSda16A9OpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups,
      static_cast<MCFixupKind>(TriCore::fixup_tricore_sda16_a9));
}

unsigned TriCoreMCCodeEmitter::getAbs18SymOpValue(
    const MCInst &MI, unsigned OpNo, SmallVectorImpl<MCFixup> &Fixups,
    const MCSubtargetInfo &STI) const {
  return getFixupOpValue(
      MI, OpNo, Fixups,
      static_cast<MCFixupKind>(TriCore::fixup_tricore_abs18));
}

MCCodeEmitter *createTriCoreMCCodeEmitter(const MCInstrInfo &MCII,
                                          MCContext &Ctx) {
  return new TriCoreMCCodeEmitter(Ctx, MCII);
}

#include "TriCoreGenMCCodeEmitter.inc"

} // end namespace llvm
