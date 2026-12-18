//===-- RH850InstrInfo.cpp - RH850 Instruction Information ----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850InstrInfo.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850Subtarget.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_INSTRINFO_CTOR_DTOR
#include "RH850GenInstrInfo.inc"

void RH850InstrInfo::anchor() {}

RH850InstrInfo::RH850InstrInfo(const RH850Subtarget &ST)
    : RH850GenInstrInfo(ST, RI), RI(ST) {}

void RH850InstrInfo::copyPhysReg(MachineBasicBlock &MBB,
                                 MachineBasicBlock::iterator I,
                                 const DebugLoc &DL, Register DestReg,
                                 Register SrcReg, bool KillSrc,
                                 bool RenamableDest,
                                 bool RenamableSrc) const {
  if (RH850::GPRRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(RH850::MOV16_rr), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  llvm_unreachable("Unsupported register copy in RH850InstrInfo");
}
