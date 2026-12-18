//===-- TriCoreRegisterInfo.cpp - TriCore Register Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreRegisterInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/TargetFrameLowering.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_REGINFO_TARGET_DESC
#include "TriCoreGenRegisterInfo.inc"

TriCoreRegisterInfo::TriCoreRegisterInfo(const TriCoreSubtarget &ST)
    : TriCoreGenRegisterInfo(TriCore::A11), ST(ST) {}

const MCPhysReg *
TriCoreRegisterInfo::getCalleeSavedRegs(const MachineFunction *MF) const {
  return CSR_TriCore_SaveList;
}

const uint32_t *
TriCoreRegisterInfo::getCallPreservedMask(const MachineFunction &MF,
                                          CallingConv::ID CC) const {
  return CSR_TriCore_RegMask;
}

BitVector
TriCoreRegisterInfo::getReservedRegs(const MachineFunction &MF) const {
  BitVector Reserved(getNumRegs());
  // Global small-data base pointers (a0, a1, a8, a9), SP (a10), RA (a11).
  Reserved.set(TriCore::A0);
  Reserved.set(TriCore::A1);
  Reserved.set(TriCore::A8);
  Reserved.set(TriCore::A9);
  Reserved.set(TriCore::A10);
  Reserved.set(TriCore::A11);
  markSuperRegs(Reserved, TriCore::A0);
  markSuperRegs(Reserved, TriCore::A1);
  markSuperRegs(Reserved, TriCore::A8);
  markSuperRegs(Reserved, TriCore::A9);
  markSuperRegs(Reserved, TriCore::A10);
  markSuperRegs(Reserved, TriCore::A11);
  return Reserved;
}

bool TriCoreRegisterInfo::eliminateFrameIndex(MachineBasicBlock::iterator II,
                                              int SPAdj, unsigned FIOperandNum,
                                              RegScavenger *RS) const {
  llvm_unreachable("Frame index elimination not yet needed in Phase 1a");
}

Register TriCoreRegisterInfo::getFrameRegister(const MachineFunction &MF) const {
  return TriCore::A10;
}
