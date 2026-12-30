//===-- RustAutoAsmPrinter.h - Shared AsmPrinter helpers --------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOASMPRINTER_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOASMPRINTER_H

#include "llvm/CodeGen/AsmPrinter.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineOperand.h"
#include "llvm/MC/MCSymbol.h"
#include "llvm/Support/raw_ostream.h"

namespace llvm::rustauto {

template <typename InstPrinterT>
inline bool printAsmOperandCommon(AsmPrinter &AP, const MachineInstr *MI,
                                  unsigned OpNo, const char *ExtraCode,
                                  raw_ostream &O) {
  if (ExtraCode && ExtraCode[0])
    return AP.AsmPrinter::PrintAsmOperand(MI, OpNo, ExtraCode, O);

  const MachineOperand &MO = MI->getOperand(OpNo);
  if (MO.isReg()) {
    O << InstPrinterT::getRegisterName(MO.getReg());
    return false;
  }
  if (MO.isImm()) {
    O << MO.getImm();
    return false;
  }
  if (MO.isGlobal()) {
    AP.getSymbol(MO.getGlobal())->print(O, AP.MAI);
    if (MO.getOffset())
      O << '+' << MO.getOffset();
    return false;
  }
  return AP.AsmPrinter::PrintAsmOperand(MI, OpNo, ExtraCode, O);
}

} // end namespace llvm::rustauto

#endif
