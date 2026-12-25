//===-- TriCoreSubtarget.h - TriCore Subtarget Information ------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICORESUBTARGET_H
#define LLVM_LIB_TARGET_TRICORE_TRICORESUBTARGET_H

#include "TriCoreFrameLowering.h"
#include "TriCoreISelLowering.h"
#include "TriCoreInstrInfo.h"
#include "llvm/CodeGen/SelectionDAGTargetInfo.h"
#include "llvm/CodeGen/TargetSubtargetInfo.h"
#include <memory>
#include <string>

#define GET_SUBTARGETINFO_HEADER
#include "TriCoreGenSubtargetInfo.inc"

namespace llvm {

class TargetMachine;

class TriCoreSubtarget : public TriCoreGenSubtargetInfo {
  virtual void anchor();

  bool HasTC162 = false;
  bool HasTC18 = false;
  bool HasFPU = false;
  bool HasDFPU = false;
  bool HasHV = false;

  TriCoreSubtarget &initializeSubtargetDependencies(StringRef CPU, StringRef FS);

  TriCoreInstrInfo InstrInfo;
  TriCoreFrameLowering FrameLowering;
  TriCoreTargetLowering TLInfo;
  std::unique_ptr<const SelectionDAGTargetInfo> TSInfo;

public:
  TriCoreSubtarget(const Triple &TT, const std::string &CPU,
                   const std::string &FS, const TargetMachine &TM);
  ~TriCoreSubtarget() override;

  void ParseSubtargetFeatures(StringRef CPU, StringRef TuneCPU, StringRef FS);

  const TriCoreInstrInfo *getInstrInfo() const override { return &InstrInfo; }
  const TriCoreFrameLowering *getFrameLowering() const override {
    return &FrameLowering;
  }
  const TriCoreTargetLowering *getTargetLowering() const override {
    return &TLInfo;
  }
  const TriCoreRegisterInfo *getRegisterInfo() const override {
    return &InstrInfo.getRegisterInfo();
  }
  const SelectionDAGTargetInfo *getSelectionDAGInfo() const override {
    return TSInfo.get();
  }

  bool hasTC162() const { return HasTC162; }
  bool hasTC18() const { return HasTC18; }
  bool hasFPU() const { return HasFPU; }
  bool hasDFPU() const { return HasDFPU; }
  bool hasHV() const { return HasHV; }

  bool enableMachineScheduler() const override { return true; }
  bool enablePostRAScheduler() const override { return true; }
};

} // end namespace llvm

#endif
