//===-- RH850CompressInstPass.cpp - RH850 16-bit Compression Pass ---------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Post-RA pre-emit pass that replaces eligible 32-bit RH850 instructions
// with semantically identical 16-bit encodings (saves code size at -O2/-Oz
// without inserting extra copies or perturbing register allocation).
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "RH850InstrInfo.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineFunctionPass.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;

#define DEBUG_TYPE "rh850-compress-insts"
#define PASS_NAME "RH850 16-bit Instruction Compression"

namespace {

class RH850CompressInstPass : public MachineFunctionPass {
public:
  static char ID;
  RH850CompressInstPass() : MachineFunctionPass(ID) {}

  StringRef getPassName() const override { return PASS_NAME; }

  bool runOnMachineFunction(MachineFunction &MF) override {
    const RH850InstrInfo *TII =
        static_cast<const RH850InstrInfo *>(MF.getSubtarget().getInstrInfo());
    bool Changed = false;

    for (MachineBasicBlock &MBB : MF) {
      for (auto MI = MBB.begin(), E = MBB.end(); MI != E;) {
        MachineInstr &Inst = *MI++;
        if (Inst.getOpcode() == RH850::ADDI32_ri &&
            Inst.getOperand(0).getReg() == Inst.getOperand(1).getReg() &&
            Inst.getOperand(2).isImm() && isInt<5>(Inst.getOperand(2).getImm())) {
          Register Rd = Inst.getOperand(0).getReg();
          int64_t Imm = Inst.getOperand(2).getImm();
          BuildMI(MBB, Inst, Inst.getDebugLoc(), TII->get(RH850::ADD16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          Inst.eraseFromParent();
          Changed = true;
        }
      }
    }
    return Changed;
  }
};

char RH850CompressInstPass::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(RH850CompressInstPass, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createRH850CompressInstPass() {
  return new RH850CompressInstPass();
}
