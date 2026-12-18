//===-- TriCoreMCTargetDesc.cpp - TriCore Target Descriptions -------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreMCTargetDesc.h"
#include "TriCoreInstPrinter.h"
#include "TriCoreMCAsmInfo.h"
#include "TargetInfo/TriCoreTargetInfo.h"
#include "llvm/MC/MCDwarf.h"
#include "llvm/MC/MCInstrInfo.h"
#include "llvm/MC/MCRegisterInfo.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"

using namespace llvm;

#define GET_INSTRINFO_MC_DESC
#define ENABLE_INSTR_PREDICATE_VERIFIER
#include "TriCoreGenInstrInfo.inc"

#define GET_SUBTARGETINFO_MC_DESC
#include "TriCoreGenSubtargetInfo.inc"

#define GET_REGINFO_MC_DESC
#include "TriCoreGenRegisterInfo.inc"

static MCInstrInfo *createTriCoreMCInstrInfo() {
  auto *X = new MCInstrInfo();
  InitTriCoreMCInstrInfo(X);
  return X;
}

static MCRegisterInfo *createTriCoreMCRegisterInfo(const Triple &TT) {
  auto *X = new MCRegisterInfo();
  InitTriCoreMCRegisterInfo(X, TriCore::A11);
  return X;
}

static MCSubtargetInfo *createTriCoreMCSubtargetInfo(const Triple &TT,
                                                     StringRef CPU,
                                                     StringRef FS) {
  return createTriCoreMCSubtargetInfoImpl(TT, CPU, /*TuneCPU=*/CPU, FS);
}

static MCAsmInfo *createTriCoreMCAsmInfo(const MCRegisterInfo &MRI,
                                         const Triple &TT,
                                         const MCTargetOptions &Options) {
  MCAsmInfo *MAI = new TriCoreMCAsmInfo(TT);
  MCCFIInstruction Inst = MCCFIInstruction::cfiDefCfa(
      nullptr, MRI.getDwarfRegNum(TriCore::A10, true), 0);
  MAI->addInitialFrameState(Inst);
  return MAI;
}

static MCInstPrinter *createTriCoreMCInstPrinter(const Triple &T,
                                                 unsigned SyntaxVariant,
                                                 const MCAsmInfo &MAI,
                                                 const MCInstrInfo &MII,
                                                 const MCRegisterInfo &MRI) {
  return new TriCoreInstPrinter(MAI, MII, MRI);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreTargetMC() {
  Target &T = getTheTriCoreTarget();
  TargetRegistry::RegisterMCAsmInfo(T, createTriCoreMCAsmInfo);
  TargetRegistry::RegisterMCInstrInfo(T, createTriCoreMCInstrInfo);
  TargetRegistry::RegisterMCRegInfo(T, createTriCoreMCRegisterInfo);
  TargetRegistry::RegisterMCSubtargetInfo(T, createTriCoreMCSubtargetInfo);
  TargetRegistry::RegisterMCInstPrinter(T, createTriCoreMCInstPrinter);
  TargetRegistry::RegisterMCCodeEmitter(T, createTriCoreMCCodeEmitter);
  TargetRegistry::RegisterMCAsmBackend(T, createTriCoreAsmBackend);
}
