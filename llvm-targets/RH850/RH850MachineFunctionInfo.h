//===-- RH850MachineFunctionInfo.h - RH850 MachineFunctionInfo --*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850MACHINEFUNCTIONINFO_H
#define LLVM_LIB_TARGET_RH850_RH850MACHINEFUNCTIONINFO_H

#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/Register.h"

namespace llvm {

class RH850MachineFunctionInfo : public MachineFunctionInfo {
  int VarArgsFrameIndex = 0;
  unsigned VarArgsSaveSize = 0;
  Register SRetReturnReg;
  int FPSRSaveFI = -1;
  int FXSRSaveFI = -1;
  int EIPCSaveFI = -1;
  int EIPSWSaveFI = -1;
  MachineBasicBlock *PrologueEntryMBB = nullptr;
  MachineBasicBlock *PrologueContMBB = nullptr;

public:
  RH850MachineFunctionInfo(const Function &F, const TargetSubtargetInfo *STI)
      : MachineFunctionInfo() {}

  MachineFunctionInfo *
  clone(BumpPtrAllocator &Allocator, MachineFunction &DestMF,
        const DenseMap<MachineBasicBlock *, MachineBasicBlock *> &Src2DstMBB)
      const override {
    return DestMF.cloneInfo<RH850MachineFunctionInfo>(*this);
  }

  int getVarArgsFrameIndex() const { return VarArgsFrameIndex; }
  void setVarArgsFrameIndex(int Index) { VarArgsFrameIndex = Index; }

  unsigned getVarArgsSaveSize() const { return VarArgsSaveSize; }
  void setVarArgsSaveSize(unsigned Size) { VarArgsSaveSize = Size; }

  Register getSRetReturnReg() const { return SRetReturnReg; }
  void setSRetReturnReg(Register Reg) { SRetReturnReg = Reg; }

  int getFPSRSaveFI() const { return FPSRSaveFI; }
  void setFPSRSaveFI(int FI) { FPSRSaveFI = FI; }

  int getFXSRSaveFI() const { return FXSRSaveFI; }
  void setFXSRSaveFI(int FI) { FXSRSaveFI = FI; }

  int getEIPCSaveFI() const { return EIPCSaveFI; }
  void setEIPCSaveFI(int FI) { EIPCSaveFI = FI; }

  int getEIPSWSaveFI() const { return EIPSWSaveFI; }
  void setEIPSWSaveFI(int FI) { EIPSWSaveFI = FI; }

  void setPrologueSplit(MachineBasicBlock *Entry, MachineBasicBlock *Cont) {
    PrologueEntryMBB = Entry;
    PrologueContMBB = Cont;
  }
  MachineBasicBlock *getPrologueContMBB(const MachineBasicBlock *MBB) const {
    return (MBB == PrologueEntryMBB) ? PrologueContMBB : nullptr;
  }
};

} // end namespace llvm

#endif
