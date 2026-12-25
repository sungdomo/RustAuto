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

static StringRef selectTriCoreCPU(StringRef CPU) {
  return CPU.empty() ? "tc37x" : CPU;
}

TriCoreSubtarget &
TriCoreSubtarget::initializeSubtargetDependencies(StringRef CPU, StringRef FS) {
  StringRef CPUName = selectTriCoreCPU(CPU);
  ParseSubtargetFeatures(CPUName, /*TuneCPU=*/CPUName, FS);
  return *this;
}

TriCoreSubtarget::TriCoreSubtarget(const Triple &TT, const std::string &CPU,
                                   const std::string &FS,
                                   const TargetMachine &TM)
    : TriCoreGenSubtargetInfo(TT, selectTriCoreCPU(CPU),
                              /*TuneCPU=*/selectTriCoreCPU(CPU), FS),
      InstrInfo(initializeSubtargetDependencies(CPU, FS)),
      FrameLowering(*this), TLInfo(TM, *this) {
  TSInfo = std::make_unique<SelectionDAGTargetInfo>();
}

TriCoreSubtarget::~TriCoreSubtarget() = default;
