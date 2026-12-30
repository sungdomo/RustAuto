//===-- TriCoreTargetMachine.cpp - TriCore TargetMachine ------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreTargetMachine.h"
#include "TargetInfo/TriCoreTargetInfo.h"
#include "TriCore.h"
#include "TriCoreMachineFunctionInfo.h"
#include "TriCoreTargetObjectFile.h"
#include "TriCoreTargetTransformInfo.h"
#include "llvm/Analysis/DomTreeUpdater.h"
#include "llvm/Analysis/TargetTransformInfo.h"
#include "llvm/CodeGen/Passes.h"
#include "llvm/CodeGen/TargetLoweringObjectFileImpl.h"
#include "llvm/CodeGen/TargetPassConfig.h"
#include "llvm/IR/Dominators.h"
#include "llvm/IR/Instructions.h"
#include "llvm/InitializePasses.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Pass.h"
#include "llvm/Support/Compiler.h"
#include "llvm/Transforms/Utils/Local.h"
#include "RustAutoCodeSizePhiFold.h"
#include "llvm/Transforms/Utils/SimplifyCFGOptions.h"
#include <optional>

using namespace llvm;

namespace {
class TriCoreCodeSizePhiFoldPass : public FunctionPass {
public:
  static char ID;
  TriCoreCodeSizePhiFoldPass() : FunctionPass(ID) {}

  void getAnalysisUsage(AnalysisUsage &AU) const override {
    AU.addRequired<DominatorTreeWrapperPass>();
    AU.addRequired<TargetTransformInfoWrapperPass>();
  }

  bool runOnFunction(Function &F) override {
    if (skipFunction(F) || !F.hasOptSize())
      return false;

    DominatorTree &DT = getAnalysis<DominatorTreeWrapperPass>().getDomTree();
    const TargetTransformInfo &TTI =
        getAnalysis<TargetTransformInfoWrapperPass>().getTTI(F);

    return rustauto::runCodeSizePhiFold(F, DT, TTI, /*SpeculateBlocks=*/true);
  }
};

char TriCoreCodeSizePhiFoldPass::ID = 0;

class TriCorePassConfig : public TargetPassConfig {
public:
  TriCorePassConfig(TriCoreTargetMachine &TM, PassManagerBase &PM)
      : TargetPassConfig(TM, PM) {
    if (TM.getOptLevel() != CodeGenOptLevel::None)
      substitutePass(&PostRASchedulerID, &PostMachineSchedulerID);
  }

  TriCoreTargetMachine &getTriCoreTargetMachine() const {
    return getTM<TriCoreTargetMachine>();
  }

  void addIRPasses() override {
    if (getOptLevel() != CodeGenOptLevel::None)
      addPass(createTriCoreCodeSizePhiFoldPass());
    addPass(createAtomicExpandLegacyPass());
    TargetPassConfig::addIRPasses();
  }

  bool addInstSelector() override {
    addPass(createTriCoreISelDag(getTriCoreTargetMachine(), getOptLevel()));
    return false;
  }

  void addPreEmitPass() override {
    addPass(createTriCoreLoopOptPass());
    addPass(&BranchRelaxationPassID);
    addPass(createTriCoreCompressInstPass());
  }
};
} // end anonymous namespace

INITIALIZE_PASS_BEGIN(TriCoreCodeSizePhiFoldPass, "tricore-oz-phi-fold",
                      "TriCore Oz Commutative PHI BinOp Folding", false, false)
INITIALIZE_PASS_DEPENDENCY(DominatorTreeWrapperPass)
INITIALIZE_PASS_DEPENDENCY(TargetTransformInfoWrapperPass)
INITIALIZE_PASS_END(TriCoreCodeSizePhiFoldPass, "tricore-oz-phi-fold",
                    "TriCore Oz Commutative PHI BinOp Folding", false, false)

FunctionPass *llvm::createTriCoreCodeSizePhiFoldPass() {
  return new TriCoreCodeSizePhiFoldPass();
}

TriCoreTargetMachine::TriCoreTargetMachine(
    const Target &T, const Triple &TT, StringRef CPU, StringRef FS,
    const TargetOptions &Options, std::optional<Reloc::Model> RM,
    std::optional<CodeModel::Model> CM, CodeGenOptLevel OL, bool JIT)
    : CodeGenTargetMachineImpl(
          T, TT.computeDataLayout(), TT, CPU, FS, Options,
          RM.value_or(Reloc::Static),
          getEffectiveCodeModel(CM, CodeModel::Small), OL),
      TLOF(std::make_unique<TriCoreTargetObjectFile>()),
      Subtarget(TT, std::string(CPU), std::string(FS), *this) {
  initAsmInfo();
}

TriCoreTargetMachine::~TriCoreTargetMachine() = default;

TargetPassConfig *TriCoreTargetMachine::createPassConfig(PassManagerBase &PM) {
  return new TriCorePassConfig(*this, PM);
}

TargetTransformInfo
TriCoreTargetMachine::getTargetTransformInfo(const Function &F) const {
  return TargetTransformInfo(std::make_unique<TriCoreTTIImpl>(this, F));
}

MachineFunctionInfo *TriCoreTargetMachine::createMachineFunctionInfo(
    BumpPtrAllocator &Allocator, const Function &F,
    const TargetSubtargetInfo *STI) const {
  return TriCoreMachineFunctionInfo::create<TriCoreMachineFunctionInfo>(
      Allocator, F, STI);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreTarget() {
  RegisterTargetMachine<TriCoreTargetMachine> X(getTheTriCoreTarget());
  PassRegistry &PR = *PassRegistry::getPassRegistry();
  initializeTriCoreAsmPrinterPass(PR);
  initializeTriCoreDAGToDAGISelLegacyPass(PR);
  initializeTriCoreCompressInstPassPass(PR);
  initializeTriCoreLoopOptPassPass(PR);
  initializeTriCoreCodeSizePhiFoldPassPass(PR);
}
