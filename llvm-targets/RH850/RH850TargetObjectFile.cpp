//===-- RH850TargetObjectFile.cpp - RH850 Object Info ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850TargetObjectFile.h"
#include "llvm/Support/CommandLine.h"

using namespace llvm;

static cl::opt<unsigned> RH850SmallDataThreshold(
    "rh850-sdata-threshold", cl::Hidden,
    cl::desc("RH850 automatic small-data size threshold in bytes"),
    cl::init(0));

void RH850TargetObjectFile::Initialize(MCContext &Ctx,
                                       const TargetMachine &TM) {
  initializeSmallSections(Ctx, TM);
}

void RH850TargetObjectFile::getModuleMetadata(Module &M) {
  loadSmallDataLimit(M, RH850SmallDataThreshold);
}
