//===-- RH850FrameLowering.cpp - RH850 Frame Lowering ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850FrameLowering.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850Subtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"

using namespace llvm;

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void RH850FrameLowering::determineCalleeSaves(MachineFunction &MF,
                                              BitVector &SavedRegs,
                                              RegScavenger *RS) const {
  TargetFrameLowering::determineCalleeSaves(MF, SavedRegs, RS);
  if (MF.getFrameInfo().hasCalls())
    SavedRegs.set(RH850::R31);
}

static void emitRH850StackAdjustment(MachineBasicBlock &MBB,
                                     MachineBasicBlock::iterator MBBI,
                                     const DebugLoc &DL,
                                     const RH850InstrInfo *TII,
                                     int64_t Offset) {
  if (Offset == 0)
    return;
  if (isInt<16>(Offset)) {
    BuildMI(MBB, MBBI, DL, TII->get(RH850::ADDI32_ri), RH850::R3)
        .addReg(RH850::R3)
        .addImm(Offset);
    return;
  }
  BuildMI(MBB, MBBI, DL, TII->get(RH850::MOV48_ri), RH850::R1).addImm(Offset);
  BuildMI(MBB, MBBI, DL, TII->get(RH850::ADD16_rr), RH850::R3)
      .addReg(RH850::R3)
      .addReg(RH850::R1);
}

void RH850FrameLowering::emitPrologue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  if (StackSize == 0)
    return;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  emitRH850StackAdjustment(MBB, MBBI, DL, TII,
                           -static_cast<int64_t>(StackSize));
}

void RH850FrameLowering::emitEpilogue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  if (StackSize == 0)
    return;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.getFirstTerminator();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  emitRH850StackAdjustment(MBB, MBBI, DL, TII,
                           static_cast<int64_t>(StackSize));
}

MachineBasicBlock::iterator RH850FrameLowering::eliminateCallFramePseudoInstr(
    MachineFunction &MF, MachineBasicBlock &MBB,
    MachineBasicBlock::iterator I) const {
  if (!hasReservedCallFrame(MF)) {
    int64_t Amount = I->getOperand(0).getImm();
    if (Amount != 0) {
      const RH850InstrInfo *TII = ST.getInstrInfo();
      if (I->getOpcode() == RH850::ADJCALLSTACKDOWN)
        Amount = -Amount;
      emitRH850StackAdjustment(MBB, I, I->getDebugLoc(), TII, Amount);
    }
  }
  return MBB.erase(I);
}
