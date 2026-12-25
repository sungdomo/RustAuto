//===-- RH850Subtarget.cpp - RH850 Subtarget Information ------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850Subtarget.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "llvm/Target/TargetMachine.h"

using namespace llvm;

#define DEBUG_TYPE "rh850-subtarget"

#define GET_SUBTARGETINFO_TARGET_DESC
#define GET_SUBTARGETINFO_CTOR
#include "RH850GenSubtargetInfo.inc"

void RH850Subtarget::anchor() {}

RH850Subtarget &
RH850Subtarget::initializeSubtargetDependencies(StringRef CPU, StringRef FS) {
  std::string CPUName = CPU.empty() ? "rh850g3m" : CPU.str();
  ParseSubtargetFeatures(CPUName, /*TuneCPU=*/CPUName, FS);
  return *this;
}

RH850Subtarget::RH850Subtarget(const Triple &TT, const std::string &CPU,
                               const std::string &FS, const TargetMachine &TM)
    : RH850GenSubtargetInfo(TT, CPU, /*TuneCPU=*/CPU, FS),
      InstrInfo(initializeSubtargetDependencies(CPU, FS)),
      FrameLowering(*this), TLInfo(TM, *this) {
  IsCCRH = HasCCRH || TM.Options.MCOptions.getABIName() == "ccrh" ||
           TT.getEnvironmentName().equals_insensitive("ccrh");
  TSInfo = std::make_unique<SelectionDAGTargetInfo>();
}

RH850Subtarget::~RH850Subtarget() = default;
