//===-- TriCoreInstrInfo.cpp - TriCore Instruction Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreInstrInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_INSTRINFO_CTOR_DTOR
#include "TriCoreGenInstrInfo.inc"

void TriCoreInstrInfo::anchor() {}

TriCoreInstrInfo::TriCoreInstrInfo(const TriCoreSubtarget &ST)
    : TriCoreGenInstrInfo(ST, RI), RI(ST) {}

void TriCoreInstrInfo::copyPhysReg(MachineBasicBlock &MBB,
                                   MachineBasicBlock::iterator I,
                                   const DebugLoc &DL, Register DestReg,
                                   Register SrcReg, bool KillSrc,
                                   bool RenamableDest,
                                   bool RenamableSrc) const {
  if (TriCore::DataRegsRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV16_rr), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  if (TriCore::AddrRegsRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV_AA16), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  llvm_unreachable("Unsupported register copy in TriCoreInstrInfo");
}
