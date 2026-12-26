//===-- RH850MCTargetDesc.cpp - RH850 Target Descriptions -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850MCTargetDesc.h"
#include "RH850InstPrinter.h"
#include "RH850MCAsmInfo.h"
#include "RH850TargetStreamer.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/MC/MCDwarf.h"
#include "llvm/MC/MCInstrInfo.h"
#include "llvm/MC/MCRegisterInfo.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"

using namespace llvm;

#define GET_INSTRINFO_MC_DESC
#define ENABLE_INSTR_PREDICATE_VERIFIER
#include "RH850GenInstrInfo.inc"

#define GET_SUBTARGETINFO_MC_DESC
#include "RH850GenSubtargetInfo.inc"

#define GET_REGINFO_MC_DESC
#include "RH850GenRegisterInfo.inc"

static MCInstrInfo *createRH850MCInstrInfo() {
  auto *X = new MCInstrInfo();
  InitRH850MCInstrInfo(X);
  return X;
}

static MCRegisterInfo *createRH850MCRegisterInfo(const Triple &TT) {
  auto *X = new MCRegisterInfo();
  InitRH850MCRegisterInfo(X, RH850::R31);
  return X;
}

static MCSubtargetInfo *createRH850MCSubtargetInfo(const Triple &TT,
                                                   StringRef CPU,
                                                   StringRef FS) {
  // Allow CPU/feature-agnostic module-asm scanning (e.g. ThinLTO
  // ModuleSymbolTable::CollectAsmSymbols passing CPU="" and FS="") to parse
  // G4MH/HV/FXU instructions while preserving strict feature checks whenever
  // an explicit CPU or feature string is supplied.
  if (CPU.empty() && FS.empty())
    CPU = "rh850g4mh-fxu";
  return createRH850MCSubtargetInfoImpl(TT, CPU, /*TuneCPU=*/CPU, FS);
}

static MCAsmInfo *createRH850MCAsmInfo(const MCRegisterInfo &MRI,
                                       const Triple &TT,
                                       const MCTargetOptions &Options) {
  MCAsmInfo *MAI = new RH850MCAsmInfo(TT, Options);
  MCCFIInstruction Inst = MCCFIInstruction::cfiDefCfa(
      nullptr, MRI.getDwarfRegNum(RH850::R3, true), 0);
  MAI->addInitialFrameState(Inst);
  return MAI;
}

static MCInstPrinter *createRH850MCInstPrinter(const Triple &T,
                                               unsigned SyntaxVariant,
                                               const MCAsmInfo &MAI,
                                               const MCInstrInfo &MII,
                                               const MCRegisterInfo &MRI) {
  return new RH850InstPrinter(MAI, MII, MRI);
}

static MCTargetStreamer *
createRH850ObjectTargetStreamer(MCStreamer &S, const MCSubtargetInfo &STI) {
  if (STI.getTargetTriple().isOSBinFormatELF())
    return new RH850TargetELFStreamer(S, STI);
  return new RH850TargetStreamer(S);
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850TargetMC() {
  Target &T = getTheRH850Target();
  TargetRegistry::RegisterMCAsmInfo(T, createRH850MCAsmInfo);
  TargetRegistry::RegisterMCInstrInfo(T, createRH850MCInstrInfo);
  TargetRegistry::RegisterMCRegInfo(T, createRH850MCRegisterInfo);
  TargetRegistry::RegisterMCSubtargetInfo(T, createRH850MCSubtargetInfo);
  TargetRegistry::RegisterMCInstPrinter(T, createRH850MCInstPrinter);
  TargetRegistry::RegisterMCCodeEmitter(T, createRH850MCCodeEmitter);
  TargetRegistry::RegisterMCAsmBackend(T, createRH850AsmBackend);
  TargetRegistry::RegisterObjectTargetStreamer(
      T, createRH850ObjectTargetStreamer);
}
