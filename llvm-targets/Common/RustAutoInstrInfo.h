//===-- RustAutoInstrInfo.h - Shared InstrInfo helpers ----------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOINSTRINFO_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOINSTRINFO_H

#include "llvm/ADT/SmallVector.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineOperand.h"
#include "llvm/CodeGen/TargetInstrInfo.h"
#include "llvm/CodeGen/TargetOpcodes.h"
#include "llvm/Target/TargetMachine.h"

namespace llvm::rustauto {

template <typename IsUncondFn, typename IsCondFn, typename ParseCondFn>
inline bool analyzeBranchCommon(MachineBasicBlock &MBB,
                                MachineBasicBlock *&TBB,
                                MachineBasicBlock *&FBB,
                                SmallVectorImpl<MachineOperand> &Cond,
                                bool AllowModify, IsUncondFn IsUncondBranch,
                                IsCondFn IsCondBranch,
                                ParseCondFn ParseCondBranch) {
  TBB = FBB = nullptr;
  MachineBasicBlock::iterator I = MBB.end();
  while (I != MBB.begin()) {
    --I;
    if (I->isDebugInstr())
      continue;
    if (!I->isTerminator())
      break;

    unsigned Opc = I->getOpcode();
    if (IsUncondBranch(Opc)) {
      if (!AllowModify && TBB)
        return true;
      TBB = I->getOperand(0).getMBB();
      Cond.clear();
      FBB = nullptr;
      continue;
    }
    if (IsCondBranch(Opc)) {
      if (!Cond.empty())
        return true;
      FBB = TBB;
      TBB = ParseCondBranch(*I, Cond);
      continue;
    }
    return true;
  }
  return false;
}

template <typename IsUncondFn, typename IsCondFn>
inline unsigned removeBranchCommon(const TargetInstrInfo &TII,
                                   MachineBasicBlock &MBB, int *BytesRemoved,
                                   IsUncondFn IsUncondBranch,
                                   IsCondFn IsCondBranch) {
  unsigned Removed = 0;
  int Bytes = 0;
  MachineBasicBlock::iterator I = MBB.end();
  while (I != MBB.begin()) {
    --I;
    if (I->isDebugInstr())
      continue;
    unsigned Opc = I->getOpcode();
    if (!IsUncondBranch(Opc) && !IsCondBranch(Opc))
      break;
    Bytes += static_cast<int>(TII.getInstSizeInBytes(*I));
    I = MBB.erase(I);
    ++Removed;
  }
  if (BytesRemoved)
    *BytesRemoved = Bytes;
  return Removed;
}

inline unsigned getInstSizeInBytesCommon(const TargetInstrInfo &TII,
                                         const MachineInstr &MI,
                                         unsigned EightBytePseudoOpc) {
  if (MI.isMetaInstruction())
    return 0;
  unsigned Opc = MI.getOpcode();
  if (Opc == TargetOpcode::INLINEASM || Opc == TargetOpcode::INLINEASM_BR) {
    const MachineFunction *MF = MI.getParent()->getParent();
    const TargetMachine &TM = MF->getTarget();
    return TII.getInlineAsmLength(MI.getOperand(0).getSymbolName(),
                                  *TM.getMCAsmInfo(), &MF->getSubtarget());
  }
  if (Opc == EightBytePseudoOpc)
    return 8;
  return MI.getDesc().getSize();
}

} // end namespace llvm::rustauto

#endif
