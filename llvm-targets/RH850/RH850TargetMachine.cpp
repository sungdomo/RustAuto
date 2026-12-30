//===-- RH850TargetMachine.cpp - RH850 TargetMachine ----------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850TargetMachine.h"
#include "RH850.h"
#include "RH850MachineFunctionInfo.h"
#include "RH850TargetObjectFile.h"
#include "RH850TargetTransformInfo.h"
#include "TargetInfo/RH850TargetInfo.h"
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
class RH850CodeSizePhiFoldPass : public FunctionPass {
public:
  static char ID;
  RH850CodeSizePhiFoldPass() : FunctionPass(ID) {}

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

    // Keep RH850 16-bit bne/br (4 B smaller than two 32-bit cmov ops).
    return rustauto::runCodeSizePhiFold(F, DT, TTI, /*SpeculateBlocks=*/false);
  }
};

char RH850CodeSizePhiFoldPass::ID = 0;

class RH850PassConfig : public TargetPassConfig {
public:
  RH850PassConfig(RH850TargetMachine &TM, PassManagerBase &PM)
      : TargetPassConfig(TM, PM) {
    if (TM.getOptLevel() != CodeGenOptLevel::None)
      substitutePass(&PostRASchedulerID, &PostMachineSchedulerID);
  }

  RH850TargetMachine &getRH850TargetMachine() const {
    return getTM<RH850TargetMachine>();
  }

  void addIRPasses() override {
    if (getOptLevel() != CodeGenOptLevel::None)
      addPass(createRH850CodeSizePhiFoldPass());
    addPass(createAtomicExpandLegacyPass());
    TargetPassConfig::addIRPasses();
  }

  bool addInstSelector() override {
    addPass(createRH850ISelDag(getRH850TargetMachine(), getOptLevel()));
    return false;
  }

  void addPreEmitPass() override {
    addPass(&BranchRelaxationPassID);
    addPass(createRH850CompressInstPass());
  }
};
} // end anonymous namespace

INITIALIZE_PASS_BEGIN(RH850CodeSizePhiFoldPass, "rh850-oz-phi-fold",
                      "RH850 Oz Commutative PHI BinOp Folding", false, false)
INITIALIZE_PASS_DEPENDENCY(DominatorTreeWrapperPass)
INITIALIZE_PASS_DEPENDENCY(TargetTransformInfoWrapperPass)
INITIALIZE_PASS_END(RH850CodeSizePhiFoldPass, "rh850-oz-phi-fold",
                    "RH850 Oz Commutative PHI BinOp Folding", false, false)

FunctionPass *llvm::createRH850CodeSizePhiFoldPass() {
  return new RH850CodeSizePhiFoldPass();
}

RH850TargetMachine::RH850TargetMachine(
    const Target &T, const Triple &TT, StringRef CPU, StringRef FS,
    const TargetOptions &Options, std::optional<Reloc::Model> RM,
    std::optional<CodeModel::Model> CM, CodeGenOptLevel OL, bool JIT)
    : CodeGenTargetMachineImpl(
          T, TT.computeDataLayout(Options.MCOptions.getABIName()), TT, CPU, FS,
          Options, RM.value_or(Reloc::Static),
          getEffectiveCodeModel(CM, CodeModel::Small), OL),
      TLOF(std::make_unique<RH850TargetObjectFile>()),
      Subtarget(TT, std::string(CPU), std::string(FS), *this) {
  initAsmInfo();
}

RH850TargetMachine::~RH850TargetMachine() = default;

TargetPassConfig *RH850TargetMachine::createPassConfig(PassManagerBase &PM) {
  return new RH850PassConfig(*this, PM);
}

TargetTransformInfo
RH850TargetMachine::getTargetTransformInfo(const Function &F) const {
  return TargetTransformInfo(std::make_unique<RH850TTIImpl>(this, F));
}

MachineFunctionInfo *RH850TargetMachine::createMachineFunctionInfo(
    BumpPtrAllocator &Allocator, const Function &F,
    const TargetSubtargetInfo *STI) const {
  return RH850MachineFunctionInfo::create<RH850MachineFunctionInfo>(
      Allocator, F, STI);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850Target() {
  RegisterTargetMachine<RH850TargetMachine> X(getTheRH850Target());
  PassRegistry &PR = *PassRegistry::getPassRegistry();
  initializeRH850AsmPrinterPass(PR);
  initializeRH850DAGToDAGISelLegacyPass(PR);
  initializeRH850CompressInstPassPass(PR);
  initializeRH850CodeSizePhiFoldPassPass(PR);
}
