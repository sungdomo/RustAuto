//===-- RH850InstPrinter.h - RH850 MCInst to assembly -----------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850INSTPRINTER_H
#define LLVM_LIB_TARGET_RH850_MCTARGETDESC_RH850INSTPRINTER_H

#include "llvm/MC/MCInstPrinter.h"

namespace llvm {

class RH850InstPrinter : public MCInstPrinter {
public:
  RH850InstPrinter(const MCAsmInfo &MAI, const MCInstrInfo &MII,
                   const MCRegisterInfo &MRI)
      : MCInstPrinter(MAI, MII, MRI) {}

  std::pair<const char *, uint64_t>
  getMnemonic(const MCInst &MI) const override;
  void printInstruction(const MCInst *MI, uint64_t Address, raw_ostream &O);
  static const char *getRegisterName(MCRegister Reg);

  void printRegName(raw_ostream &OS, MCRegister Reg) override;
  void printInst(const MCInst *MI, uint64_t Address, StringRef Annot,
                 const MCSubtargetInfo &STI, raw_ostream &O) override;

private:
  void printOperand(const MCInst *MI, unsigned OpNo, raw_ostream &O);
  void printRegList(const MCInst *MI, unsigned OpNo, raw_ostream &O);
  void printFloatCond(const MCInst *MI, unsigned OpNo, raw_ostream &O);
  void printCondCode(const MCInst *MI, unsigned OpNo, raw_ostream &O);
};

} // end namespace llvm

#endif
