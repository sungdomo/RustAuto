//===-- TriCoreMachineFunctionInfo.h - TriCore MachineFunctionInfo *- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICOREMACHINEFUNCTIONINFO_H
#define LLVM_LIB_TARGET_TRICORE_TRICOREMACHINEFUNCTIONINFO_H

#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/Register.h"
#include <optional>

namespace llvm {

class TriCoreMachineFunctionInfo : public MachineFunctionInfo {
  int VarArgsFrameIndex = 0;
  Register SRetReturnReg;
  std::optional<bool> NeedsLowerContextSave;

public:
  TriCoreMachineFunctionInfo(const Function &F, const TargetSubtargetInfo *STI)
      : MachineFunctionInfo() {}

  MachineFunctionInfo *
  clone(BumpPtrAllocator &Allocator, MachineFunction &DestMF,
        const DenseMap<MachineBasicBlock *, MachineBasicBlock *> &Src2DstMBB)
      const override {
    return DestMF.cloneInfo<TriCoreMachineFunctionInfo>(*this);
  }

  int getVarArgsFrameIndex() const { return VarArgsFrameIndex; }
  void setVarArgsFrameIndex(int Index) { VarArgsFrameIndex = Index; }

  Register getSRetReturnReg() const { return SRetReturnReg; }
  void setSRetReturnReg(Register Reg) { SRetReturnReg = Reg; }

  std::optional<bool> getNeedsLowerContextSave() const {
    return NeedsLowerContextSave;
  }
  void setNeedsLowerContextSave(bool Needs) { NeedsLowerContextSave = Needs; }
};

} // end namespace llvm

#endif
