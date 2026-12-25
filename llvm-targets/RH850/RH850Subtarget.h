//===-- RH850Subtarget.h - RH850 Subtarget Information ----------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850SUBTARGET_H
#define LLVM_LIB_TARGET_RH850_RH850SUBTARGET_H

#include "RH850FrameLowering.h"
#include "RH850ISelLowering.h"
#include "RH850InstrInfo.h"
#include "llvm/CodeGen/SelectionDAGTargetInfo.h"
#include "llvm/CodeGen/TargetSubtargetInfo.h"
#include <memory>
#include <string>

#define GET_SUBTARGETINFO_HEADER
#include "RH850GenSubtargetInfo.inc"

namespace llvm {

class TargetMachine;

class RH850Subtarget : public RH850GenSubtargetInfo {
  virtual void anchor();

  bool HasG3M = false;
  bool HasG3KH = false;
  bool HasG4MH = false;
  bool HasFPU = false;
  bool HasSIMD = false;
  bool HasHV = false;
  bool HasFixedDiv = false;
  bool HasCCRH = false;
  bool IsCCRH = false;

  RH850Subtarget &initializeSubtargetDependencies(StringRef CPU, StringRef FS);

  RH850InstrInfo InstrInfo;
  RH850FrameLowering FrameLowering;
  RH850TargetLowering TLInfo;
  std::unique_ptr<const SelectionDAGTargetInfo> TSInfo;

public:
  RH850Subtarget(const Triple &TT, const std::string &CPU,
                 const std::string &FS, const TargetMachine &TM);
  ~RH850Subtarget() override;

  void ParseSubtargetFeatures(StringRef CPU, StringRef TuneCPU, StringRef FS);

  const RH850InstrInfo *getInstrInfo() const override { return &InstrInfo; }
  const RH850FrameLowering *getFrameLowering() const override {
    return &FrameLowering;
  }
  const RH850TargetLowering *getTargetLowering() const override {
    return &TLInfo;
  }
  const RH850RegisterInfo *getRegisterInfo() const override {
    return &InstrInfo.getRegisterInfo();
  }
  const SelectionDAGTargetInfo *getSelectionDAGInfo() const override {
    return TSInfo.get();
  }

  bool hasG3M() const { return HasG3M; }
  bool hasG3KH() const { return HasG3KH; }
  bool hasG4MH() const { return HasG4MH; }
  bool hasFPU() const { return HasFPU; }
  bool hasSIMD() const { return HasSIMD; }
  bool hasHV() const { return HasHV; }
  bool hasFixedDiv() const { return HasFixedDiv; }
  bool isCCRHABI() const { return IsCCRH; }

  bool enableMachineScheduler() const override { return true; }
  bool enablePostRAScheduler() const override { return !HasG4MH; }
};

} // end namespace llvm

#endif
