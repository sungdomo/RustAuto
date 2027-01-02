//===-- RH850RegisterInfo.h - RH850 Register Information --------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850REGISTERINFO_H
#define LLVM_LIB_TARGET_RH850_RH850REGISTERINFO_H

#include "llvm/CodeGen/TargetRegisterInfo.h"

#define GET_REGINFO_HEADER
#include "RH850GenRegisterInfo.inc"

namespace llvm {

class RH850Subtarget;

struct RH850RegisterInfo : public RH850GenRegisterInfo {
  const RH850Subtarget &ST;

  explicit RH850RegisterInfo(const RH850Subtarget &ST);

  const MCPhysReg *getCalleeSavedRegs(const MachineFunction *MF) const override;
  const uint32_t *getCallPreservedMask(const MachineFunction &MF,
                                       CallingConv::ID CC) const override;
  BitVector getReservedRegs(const MachineFunction &MF) const override;

  bool eliminateFrameIndex(MachineBasicBlock::iterator II, int SPAdj,
                           unsigned FIOperandNum,
                           RegScavenger *RS = nullptr) const override;

  Register getFrameRegister(const MachineFunction &MF) const override;
  bool canRealignStack(const MachineFunction &MF) const override;
  bool hasBasePointer(const MachineFunction &MF) const;

  bool getRegAllocationHints(Register VirtReg, ArrayRef<MCPhysReg> Order,
                             SmallVectorImpl<MCPhysReg> &Hints,
                             const MachineFunction &MF,
                             const VirtRegMap *VRM = nullptr,
                             const LiveRegMatrix *Matrix = nullptr) const override;
};

} // end namespace llvm

#endif
