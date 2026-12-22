//===-- TriCoreRegisterInfo.cpp - TriCore Register Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreRegisterInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreInstrInfo.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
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
  // Global small-data base pointers (a0, a1, a8, a9), SP (a10), RA (a11),
  // plus A3 reserved as emergency scratch register for large frame offsets.
  Reserved.set(TriCore::A0);
  Reserved.set(TriCore::A1);
  Reserved.set(TriCore::A3);
  Reserved.set(TriCore::A8);
  Reserved.set(TriCore::A9);
  Reserved.set(TriCore::A10);
  Reserved.set(TriCore::A11);
  markSuperRegs(Reserved, TriCore::A0);
  markSuperRegs(Reserved, TriCore::A1);
  markSuperRegs(Reserved, TriCore::A3);
  markSuperRegs(Reserved, TriCore::A8);
  markSuperRegs(Reserved, TriCore::A9);
  markSuperRegs(Reserved, TriCore::A10);
  markSuperRegs(Reserved, TriCore::A11);
  if (ST.getFrameLowering()->hasFP(MF)) {
    Reserved.set(TriCore::A14);
    markSuperRegs(Reserved, TriCore::A14);
  }
  return Reserved;
}

bool TriCoreRegisterInfo::eliminateFrameIndex(MachineBasicBlock::iterator II,
                                              int SPAdj, unsigned FIOperandNum,
                                              RegScavenger *RS) const {
  MachineInstr &MI = *II;
  MachineFunction &MF = *MI.getParent()->getParent();
  const MachineFrameInfo &MFI = MF.getFrameInfo();

  int FrameIndex = MI.getOperand(FIOperandNum).getIndex();
  bool UseFP = ST.getFrameLowering()->hasFP(MF);
  int64_t Offset = MFI.getObjectOffset(FrameIndex) +
                   MI.getOperand(FIOperandNum + 1).getImm();
  if (!UseFP)
    Offset += static_cast<int64_t>(MFI.getStackSize()) + SPAdj;

  if (isInt<10>(Offset)) {
    MI.getOperand(FIOperandNum).ChangeToRegister(getFrameRegister(MF), false);
    MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Offset);
    return false;
  }

  const TargetInstrInfo &TII = *MF.getSubtarget().getInstrInfo();
  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();
  Register Base = getFrameRegister(MF);
  int64_t Rem = Offset;
  while (!isInt<10>(Rem)) {
    int64_t Step = (Rem > 0) ? 508 : -512;
    BuildMI(MBB, II, DL, TII.get(TriCore::LEA32), TriCore::A3)
        .addReg(Base)
        .addImm(Step);
    Base = TriCore::A3;
    Rem -= Step;
  }

  MI.getOperand(FIOperandNum).ChangeToRegister(TriCore::A3, false);
  MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Rem);
  return false;
}

Register TriCoreRegisterInfo::getFrameRegister(const MachineFunction &MF) const {
  return ST.getFrameLowering()->hasFP(MF) ? TriCore::A14 : TriCore::A10;
}
