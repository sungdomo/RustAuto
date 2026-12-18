//===-- RH850AsmPrinter.cpp - RH850 LLVM assembly writer ------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "RH850MCInstLower.h"
#include "RH850Subtarget.h"
#include "RH850TargetMachine.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/CodeGen/AsmPrinter.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"

using namespace llvm;

#define DEBUG_TYPE "asm-printer"

namespace {

class RH850AsmPrinter : public AsmPrinter {
  RH850MCInstLower MCInstLowering;

public:
  static char ID;

  RH850AsmPrinter(TargetMachine &TM, std::unique_ptr<MCStreamer> Streamer)
      : AsmPrinter(TM, std::move(Streamer), ID),
        MCInstLowering(&OutContext, *this) {}

  StringRef getPassName() const override { return "RH850 Assembly Printer"; }
  void emitInstruction(const MachineInstr *MI) override;
  bool runOnMachineFunction(MachineFunction &MF) override;
};

} // end anonymous namespace

void RH850AsmPrinter::emitInstruction(const MachineInstr *MI) {
  MCInst TmpInst;
  MCInstLowering.Lower(MI, TmpInst);
  EmitToStreamer(*OutStreamer, TmpInst);
}

bool RH850AsmPrinter::runOnMachineFunction(MachineFunction &MF) {
  MF.ensureAlignment(Align(2));
  return AsmPrinter::runOnMachineFunction(MF);
}

char RH850AsmPrinter::ID = 0;

INITIALIZE_PASS(RH850AsmPrinter, "rh850-asm-printer", "RH850 Assembly Printer",
                false, false)

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850AsmPrinter() {
  RegisterAsmPrinter<RH850AsmPrinter> X(getTheRH850Target());
}
