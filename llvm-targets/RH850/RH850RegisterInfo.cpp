//===-- RH850RegisterInfo.cpp - RH850 Register Information ----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850RegisterInfo.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850Subtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/TargetFrameLowering.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_REGINFO_TARGET_DESC
#include "RH850GenRegisterInfo.inc"

RH850RegisterInfo::RH850RegisterInfo(const RH850Subtarget &ST)
    : RH850GenRegisterInfo(RH850::R31), ST(ST) {}

const MCPhysReg *
RH850RegisterInfo::getCalleeSavedRegs(const MachineFunction *MF) const {
  return CSR_RH850_CCRH_SaveList;
}

const uint32_t *
RH850RegisterInfo::getCallPreservedMask(const MachineFunction &MF,
                                        CallingConv::ID CC) const {
  return CSR_RH850_CCRH_RegMask;
}

BitVector RH850RegisterInfo::getReservedRegs(const MachineFunction &MF) const {
  BitVector Reserved(getNumRegs());
  // Zero (r0), SP (r3), GP (r4), TP (r5), EP (r30), LP (r31)
  Reserved.set(RH850::R0);
  Reserved.set(RH850::R3);
  Reserved.set(RH850::R4);
  Reserved.set(RH850::R5);
  Reserved.set(RH850::R30);
  Reserved.set(RH850::R31);
  return Reserved;
}

bool RH850RegisterInfo::eliminateFrameIndex(MachineBasicBlock::iterator II,
                                            int SPAdj, unsigned FIOperandNum,
                                            RegScavenger *RS) const {
  MachineInstr &MI = *II;
  MachineFunction &MF = *MI.getParent()->getParent();
  const MachineFrameInfo &MFI = MF.getFrameInfo();

  int FrameIndex = MI.getOperand(FIOperandNum).getIndex();
  int64_t Offset = MFI.getObjectOffset(FrameIndex) +
                   static_cast<int64_t>(MFI.getStackSize()) + SPAdj +
                   MI.getOperand(FIOperandNum + 1).getImm();

  MI.getOperand(FIOperandNum).ChangeToRegister(getFrameRegister(MF), false);
  MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Offset);
  return false;
}

Register RH850RegisterInfo::getFrameRegister(const MachineFunction &MF) const {
  return RH850::R3;
}
