//===-- RH850FrameLowering.cpp - RH850 Frame Lowering ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850FrameLowering.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850Subtarget.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"

using namespace llvm;

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void RH850FrameLowering::emitPrologue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  bool HasCalls = MFI.hasCalls();
  uint64_t StackSize = MFI.getStackSize();
  uint64_t FrameSize = StackSize + (HasCalls ? 4 : 0);
  if (FrameSize == 0)
    return;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();

  BuildMI(MBB, MBBI, DL, TII->get(RH850::ADDI32_ri), RH850::R3)
      .addReg(RH850::R3)
      .addImm(-static_cast<int64_t>(FrameSize));

  if (HasCalls) {
    BuildMI(MBB, MBBI, DL, TII->get(RH850::ST32_w))
        .addReg(RH850::R31)
        .addReg(RH850::R3)
        .addImm(static_cast<int64_t>(FrameSize - 4));
  }
}

void RH850FrameLowering::emitEpilogue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  bool HasCalls = MFI.hasCalls();
  uint64_t StackSize = MFI.getStackSize();
  uint64_t FrameSize = StackSize + (HasCalls ? 4 : 0);
  if (FrameSize == 0)
    return;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.getFirstTerminator();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();

  if (HasCalls) {
    BuildMI(MBB, MBBI, DL, TII->get(RH850::LD32_w), RH850::R31)
        .addReg(RH850::R3)
        .addImm(static_cast<int64_t>(FrameSize - 4));
  }

  BuildMI(MBB, MBBI, DL, TII->get(RH850::ADDI32_ri), RH850::R3)
      .addReg(RH850::R3)
      .addImm(static_cast<int64_t>(FrameSize));
}

MachineBasicBlock::iterator RH850FrameLowering::eliminateCallFramePseudoInstr(
    MachineFunction &MF, MachineBasicBlock &MBB,
    MachineBasicBlock::iterator I) const {
  return MBB.erase(I);
}
