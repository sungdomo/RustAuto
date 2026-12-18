//===-- RH850Subtarget.cpp - RH850 Subtarget Information ------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850Subtarget.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"

using namespace llvm;

#define DEBUG_TYPE "rh850-subtarget"

#define GET_SUBTARGETINFO_TARGET_DESC
#define GET_SUBTARGETINFO_CTOR
#include "RH850GenSubtargetInfo.inc"

void RH850Subtarget::anchor() {}

RH850Subtarget::RH850Subtarget(const Triple &TT, const std::string &CPU,
                               const std::string &FS, const TargetMachine &TM)
    : RH850GenSubtargetInfo(TT, CPU, /*TuneCPU=*/CPU, FS), InstrInfo(*this),
      FrameLowering(*this), TLInfo(TM, *this) {
  std::string CPUName = CPU.empty() ? "rh850g3m" : CPU;
  ParseSubtargetFeatures(CPUName, /*TuneCPU=*/CPUName, FS);
  TSInfo = std::make_unique<SelectionDAGTargetInfo>();
}

RH850Subtarget::~RH850Subtarget() = default;
