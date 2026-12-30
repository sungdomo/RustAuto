//===-- TriCoreTargetObjectFile.cpp - TriCore Object Info -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreTargetObjectFile.h"
#include "llvm/Support/CommandLine.h"

using namespace llvm;

static cl::opt<unsigned> TriCoreSmallDataThreshold(
    "tricore-sdata-threshold", cl::Hidden,
    cl::desc("TriCore automatic small-data size threshold in bytes"),
    cl::init(0));

void TriCoreTargetObjectFile::Initialize(MCContext &Ctx,
                                         const TargetMachine &TM) {
  initializeSmallSections(Ctx, TM);
}

void TriCoreTargetObjectFile::getModuleMetadata(Module &M) {
  loadSmallDataLimit(M, TriCoreSmallDataThreshold);
}
