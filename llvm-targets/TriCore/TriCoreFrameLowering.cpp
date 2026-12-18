//===-- TriCoreFrameLowering.cpp - TriCore Frame Lowering -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreFrameLowering.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"

using namespace llvm;

bool TriCoreFrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void TriCoreFrameLowering::determineCalleeSaves(MachineFunction &MF,
                                                BitVector &SavedRegs,
                                                RegScavenger *RS) const {
  TargetFrameLowering::determineCalleeSaves(MF, SavedRegs, RS);
  // TriCore hardware `call` / `ret` automatically saves and restores upper
  // context registers (a10..a15, d8..d15) into the hardware CSA pool, so
  // callees must not emit redundant stack spills for them.
  static const MCPhysReg CSARegs[] = {
      TriCore::A10, TriCore::A11, TriCore::A12, TriCore::A13,
      TriCore::A14, TriCore::A15, TriCore::D8,  TriCore::D9,
      TriCore::D10, TriCore::D11, TriCore::D12, TriCore::D13,
      TriCore::D14, TriCore::D15,
  };
  for (MCPhysReg Reg : CSARegs)
    SavedRegs.reset(Reg);
}

void TriCoreFrameLowering::emitPrologue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  if (StackSize == 0)
    return;

  const TriCoreInstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();

  BuildMI(MBB, MBBI, DL, TII->get(TriCore::LEA32), TriCore::A10)
      .addReg(TriCore::A10)
      .addImm(-static_cast<int64_t>(StackSize));
}

void TriCoreFrameLowering::emitEpilogue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  if (StackSize == 0)
    return;

  const TriCoreInstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.getFirstTerminator();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();

  BuildMI(MBB, MBBI, DL, TII->get(TriCore::LEA32), TriCore::A10)
      .addReg(TriCore::A10)
      .addImm(static_cast<int64_t>(StackSize));
}

MachineBasicBlock::iterator
TriCoreFrameLowering::eliminateCallFramePseudoInstr(
    MachineFunction &MF, MachineBasicBlock &MBB,
    MachineBasicBlock::iterator I) const {
  return MBB.erase(I);
}
