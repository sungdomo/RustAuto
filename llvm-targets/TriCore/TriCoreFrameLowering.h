//===-- TriCoreFrameLowering.h - TriCore Frame Lowering ---------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICOREFRAMELOWERING_H
#define LLVM_LIB_TARGET_TRICORE_TRICOREFRAMELOWERING_H

#include "llvm/CodeGen/TargetFrameLowering.h"

namespace llvm {

class TriCoreSubtarget;

class TriCoreFrameLowering : public TargetFrameLowering {
  const TriCoreSubtarget &ST;

public:
  explicit TriCoreFrameLowering(const TriCoreSubtarget &ST)
      : TargetFrameLowering(TargetFrameLowering::StackGrowsDown, Align(8), 0),
        ST(ST) {}

  void emitPrologue(MachineFunction &MF, MachineBasicBlock &MBB) const override;
  void emitEpilogue(MachineFunction &MF, MachineBasicBlock &MBB) const override;

  void determineCalleeSaves(MachineFunction &MF, BitVector &SavedRegs,
                            RegScavenger *RS = nullptr) const override;

  MachineBasicBlock::iterator
  eliminateCallFramePseudoInstr(MachineFunction &MF, MachineBasicBlock &MBB,
                                MachineBasicBlock::iterator I) const override;

  bool hasReservedCallFrame(const MachineFunction &MF) const override;
  bool enableShrinkWrapping(const MachineFunction &MF) const override;
  int getInitialCFAOffset(const MachineFunction &MF) const override;
  Register getInitialCFARegister(const MachineFunction &MF) const override;
  bool needsLowerContextSave(const MachineFunction &MF) const;

protected:
  bool hasFPImpl(const MachineFunction &MF) const override;
};

} // end namespace llvm

#endif
