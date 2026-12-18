//===-- TriCoreSubtarget.cpp - TriCore Subtarget Information --------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreSubtarget.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCore.h"

using namespace llvm;

#define DEBUG_TYPE "tricore-subtarget"

#define GET_SUBTARGETINFO_TARGET_DESC
#define GET_SUBTARGETINFO_CTOR
#include "TriCoreGenSubtargetInfo.inc"

void TriCoreSubtarget::anchor() {}

TriCoreSubtarget::TriCoreSubtarget(const Triple &TT, const std::string &CPU,
                                   const std::string &FS,
                                   const TargetMachine &TM)
    : TriCoreGenSubtargetInfo(TT, CPU, /*TuneCPU=*/CPU, FS), InstrInfo(*this),
      FrameLowering(*this), TLInfo(TM, *this) {
  std::string CPUName = CPU.empty() ? "tc37x" : CPU;
  ParseSubtargetFeatures(CPUName, /*TuneCPU=*/CPUName, FS);
  TSInfo = std::make_unique<SelectionDAGTargetInfo>();
}

TriCoreSubtarget::~TriCoreSubtarget() = default;
