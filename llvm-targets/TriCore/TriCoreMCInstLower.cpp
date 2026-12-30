//===-- TriCoreMCInstLower.cpp - TriCore MachineInstr to MCInst -----------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreMCInstLower.h"
#include "RustAutoMCInstLower.h"

using namespace llvm;

MCOperand TriCoreMCInstLower::LowerOperand(const MachineOperand &MO) const {
  return rustauto::lowerMachineOperand(MO, *Ctx, Printer, "TriCore");
}

void TriCoreMCInstLower::Lower(const MachineInstr *MI, MCInst &OutMI) const {
  rustauto::lowerMachineInstr(MI, OutMI, *Ctx, Printer, "TriCore");
}
