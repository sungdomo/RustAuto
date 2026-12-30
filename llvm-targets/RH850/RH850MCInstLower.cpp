//===-- RH850MCInstLower.cpp - RH850 MachineInstr to MCInst ---------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850MCInstLower.h"
#include "RustAutoMCInstLower.h"

using namespace llvm;

MCOperand RH850MCInstLower::LowerOperand(const MachineOperand &MO) const {
  return rustauto::lowerMachineOperand(MO, *Ctx, Printer, "RH850");
}

void RH850MCInstLower::Lower(const MachineInstr *MI, MCInst &OutMI) const {
  rustauto::lowerMachineInstr(MI, OutMI, *Ctx, Printer, "RH850");
}
