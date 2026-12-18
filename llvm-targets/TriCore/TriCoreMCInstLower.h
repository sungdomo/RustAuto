//===-- TriCoreMCInstLower.h - TriCore MachineInstr to MCInst ---*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICOREMCINSTLOWER_H
#define LLVM_LIB_TARGET_TRICORE_TRICOREMCINSTLOWER_H

namespace llvm {

class AsmPrinter;
class MCContext;
class MCInst;
class MCOperand;
class MachineInstr;
class MachineOperand;

class TriCoreMCInstLower {
  MCContext *Ctx;
  AsmPrinter &Printer;

public:
  TriCoreMCInstLower(MCContext *C, AsmPrinter &AsmPrinter)
      : Ctx(C), Printer(AsmPrinter) {}

  void Lower(const MachineInstr *MI, MCInst &OutMI) const;
  MCOperand LowerOperand(const MachineOperand &MO) const;
};

} // end namespace llvm

#endif
