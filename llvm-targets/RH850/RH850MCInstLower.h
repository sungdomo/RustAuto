//===-- RH850MCInstLower.h - RH850 MachineInstr to MCInst -------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850MCINSTLOWER_H
#define LLVM_LIB_TARGET_RH850_RH850MCINSTLOWER_H

namespace llvm {

class AsmPrinter;
class MCContext;
class MCInst;
class MCOperand;
class MachineInstr;
class MachineOperand;

class RH850MCInstLower {
  MCContext *Ctx;
  AsmPrinter &Printer;

public:
  RH850MCInstLower(MCContext *C, AsmPrinter &AsmPrinter)
      : Ctx(C), Printer(AsmPrinter) {}

  void Lower(const MachineInstr *MI, MCInst &OutMI) const;
  MCOperand LowerOperand(const MachineOperand &MO) const;
};

} // end namespace llvm

#endif
