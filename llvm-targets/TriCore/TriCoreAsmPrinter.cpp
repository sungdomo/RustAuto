//===-- TriCoreAsmPrinter.cpp - TriCore LLVM assembly writer --------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreInstPrinter.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TargetInfo/TriCoreTargetInfo.h"
#include "TriCore.h"
#include "TriCoreMCInstLower.h"
#include "TriCoreSubtarget.h"
#include "TriCoreTargetMachine.h"
#include "llvm/CodeGen/AsmPrinter.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"

using namespace llvm;

#define DEBUG_TYPE "asm-printer"

namespace {

class TriCoreAsmPrinter : public AsmPrinter {
  TriCoreMCInstLower MCInstLowering;

public:
  static char ID;

  TriCoreAsmPrinter(TargetMachine &TM, std::unique_ptr<MCStreamer> Streamer)
      : AsmPrinter(TM, std::move(Streamer), ID),
        MCInstLowering(&OutContext, *this) {}

  StringRef getPassName() const override { return "TriCore Assembly Printer"; }
  void emitInstruction(const MachineInstr *MI) override;
  bool PrintAsmOperand(const MachineInstr *MI, unsigned OpNo,
                       const char *ExtraCode, raw_ostream &O) override;
  bool PrintAsmMemoryOperand(const MachineInstr *MI, unsigned OpNo,
                             const char *ExtraCode, raw_ostream &O) override;
  bool runOnMachineFunction(MachineFunction &MF) override;
};

} // end anonymous namespace

bool TriCoreAsmPrinter::PrintAsmOperand(const MachineInstr *MI, unsigned OpNo,
                                        const char *ExtraCode, raw_ostream &O) {
  if (ExtraCode && ExtraCode[0])
    return AsmPrinter::PrintAsmOperand(MI, OpNo, ExtraCode, O);

  const MachineOperand &MO = MI->getOperand(OpNo);
  if (MO.isReg()) {
    O << TriCoreInstPrinter::getRegisterName(MO.getReg());
    return false;
  }
  if (MO.isImm()) {
    O << MO.getImm();
    return false;
  }
  if (MO.isGlobal()) {
    getSymbol(MO.getGlobal())->print(O, MAI);
    if (MO.getOffset())
      O << '+' << MO.getOffset();
    return false;
  }
  return AsmPrinter::PrintAsmOperand(MI, OpNo, ExtraCode, O);
}

bool TriCoreAsmPrinter::PrintAsmMemoryOperand(const MachineInstr *MI,
                                              unsigned OpNo,
                                              const char *ExtraCode,
                                              raw_ostream &O) {
  if (ExtraCode && ExtraCode[0])
    return true;
  const MachineOperand &MO = MI->getOperand(OpNo);
  if (!MO.isReg())
    return true;
  O << '[' << TriCoreInstPrinter::getRegisterName(MO.getReg()) << "]0";
  return false;
}

void TriCoreAsmPrinter::emitInstruction(const MachineInstr *MI) {
  if (MI->getOpcode() == TriCore::TAIL_CALL32) {
    MCInst JumpInst;
    JumpInst.setOpcode(TriCore::J32);
    JumpInst.addOperand(MCInstLowering.LowerOperand(MI->getOperand(0)));
    EmitToStreamer(*OutStreamer, JumpInst);
    return;
  }
  if (MI->getOpcode() == TriCore::TAIL_CALLI32_d) {
    MCInst MovInst;
    MovInst.setOpcode(TriCore::MOV_A16_rd);
    MovInst.addOperand(MCOperand::createReg(TriCore::A3));
    MovInst.addOperand(MCOperand::createReg(MI->getOperand(0).getReg()));
    EmitToStreamer(*OutStreamer, MovInst);

    MCInst JumpInst;
    JumpInst.setOpcode(TriCore::JI16_a);
    JumpInst.addOperand(MCOperand::createReg(TriCore::A3));
    EmitToStreamer(*OutStreamer, JumpInst);
    return;
  }

  MCInst TmpInst;
  MCInstLowering.Lower(MI, TmpInst);
  EmitToStreamer(*OutStreamer, TmpInst);
}

bool TriCoreAsmPrinter::runOnMachineFunction(MachineFunction &MF) {
  MF.ensureAlignment(Align(2));
  return AsmPrinter::runOnMachineFunction(MF);
}

char TriCoreAsmPrinter::ID = 0;

INITIALIZE_PASS(TriCoreAsmPrinter, "tricore-asm-printer",
                "TriCore Assembly Printer", false, false)

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreAsmPrinter() {
  RegisterAsmPrinter<TriCoreAsmPrinter> X(getTheTriCoreTarget());
}
