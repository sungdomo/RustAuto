//===-- TriCoreCompressInstPass.cpp - TriCore 16-bit Compression Pass -----===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Post-RA pre-emit pass that replaces eligible 32-bit TriCore instructions
// with semantically identical 16-bit encodings (saves code size at -O2/-Oz
// without inserting extra copies or perturbing register allocation).
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCore.h"
#include "TriCoreInstrInfo.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineFunctionPass.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;

#define DEBUG_TYPE "tricore-compress-insts"
#define PASS_NAME "TriCore 16-bit Instruction Compression"

namespace {

class TriCoreCompressInstPass : public MachineFunctionPass {
public:
  static char ID;
  TriCoreCompressInstPass() : MachineFunctionPass(ID) {}

  StringRef getPassName() const override { return PASS_NAME; }

  bool runOnMachineFunction(MachineFunction &MF) override {
    const TriCoreInstrInfo *TII =
        static_cast<const TriCoreInstrInfo *>(MF.getSubtarget().getInstrInfo());
    bool Changed = false;

    for (MachineBasicBlock &MBB : MF) {
      for (auto MI = MBB.begin(), E = MBB.end(); MI != E;) {
        MachineInstr &Inst = *MI++;
        if (compressInstruction(MBB, Inst, TII))
          Changed = true;
      }
    }
    return Changed;
  }

private:
  bool compressInstruction(MachineBasicBlock &MBB, MachineInstr &MI,
                           const TriCoreInstrInfo *TII) const {
    DebugLoc DL = MI.getDebugLoc();
    unsigned Opc = MI.getOpcode();

    auto replaceCommutativeRR16 = [&](unsigned NewOpc) -> bool {
      Register Rd = MI.getOperand(0).getReg();
      Register Rs1 = MI.getOperand(1).getReg();
      Register Rs2 = MI.getOperand(2).getReg();
      Register Other;
      bool KillOther = false;
      if (Rd == Rs1) {
        Other = Rs2;
        KillOther = MI.getOperand(2).isKill();
      } else if (Rd == Rs2) {
        Other = Rs1;
        KillOther = MI.getOperand(1).isKill();
      } else {
        return false;
      }
      BuildMI(MBB, MI, DL, TII->get(NewOpc), Rd)
          .addReg(Rd)
          .addReg(Other, getKillRegState(KillOther));
      MI.eraseFromParent();
      return true;
    };

    switch (Opc) {
    case TriCore::MOV_A32_rd:
      BuildMI(MBB, MI, DL, TII->get(TriCore::MOV_A16_rd),
              MI.getOperand(0).getReg())
          .add(MI.getOperand(1));
      MI.eraseFromParent();
      return true;

    case TriCore::MOV32_ri:
      if (MI.getOperand(1).isImm()) {
        int64_t Imm = MI.getOperand(1).getImm();
        if (isInt<4>(Imm)) {
          BuildMI(MBB, MI, DL, TII->get(TriCore::MOV16_ri),
                  MI.getOperand(0).getReg())
              .addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
        if (MI.getOperand(0).getReg() == TriCore::D15 && Imm >= 0 &&
            Imm <= 255) {
          BuildMI(MBB, MI, DL, TII->get(TriCore::MOV16_d15_u8)).addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;

    case TriCore::J32:
      BuildMI(MBB, MI, DL, TII->get(TriCore::J16)).add(MI.getOperand(0));
      MI.eraseFromParent();
      return true;

    case TriCore::LOOP32:
      BuildMI(MBB, MI, DL, TII->get(TriCore::LOOP16))
          .add(MI.getOperand(0))
          .add(MI.getOperand(1));
      MI.eraseFromParent();
      return true;

    case TriCore::JEQ32_ri:
    case TriCore::JNE32_ri:
      if (MI.getOperand(1).isImm() && MI.getOperand(1).getImm() == 0) {
        bool IsNZ = (Opc == TriCore::JNE32_ri);
        Register Rs = MI.getOperand(0).getReg();
        if (Rs == TriCore::D15) {
          BuildMI(MBB, MI, DL,
                  TII->get(IsNZ ? TriCore::JNZ16_d15 : TriCore::JZ16_d15))
              .add(MI.getOperand(2));
        } else {
          BuildMI(MBB, MI, DL,
                  TII->get(IsNZ ? TriCore::JNZ16_d : TriCore::JZ16_d))
              .addReg(Rs)
              .add(MI.getOperand(2));
        }
        MI.eraseFromParent();
        return true;
      }
      return false;

    case TriCore::ADD32_rr:
      return replaceCommutativeRR16(TriCore::ADD16_rr);
    case TriCore::MUL32_rr:
      return replaceCommutativeRR16(TriCore::MUL16_rr);
    case TriCore::AND32_rr:
      return replaceCommutativeRR16(TriCore::AND16_rr);
    case TriCore::OR32_rr:
      return replaceCommutativeRR16(TriCore::OR16_rr);
    case TriCore::XOR32_rr:
      return replaceCommutativeRR16(TriCore::XOR16_rr);
    case TriCore::ADD_A32_rr:
      return replaceCommutativeRR16(TriCore::ADD_A16_rr);

    case TriCore::SUB32_rr:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg()) {
        Register Rd = MI.getOperand(0).getReg();
        BuildMI(MBB, MI, DL, TII->get(TriCore::SUB16_rr), Rd)
            .addReg(Rd)
            .add(MI.getOperand(2));
        MI.eraseFromParent();
        return true;
      }
      return false;

    case TriCore::ADDI32_ri:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg() &&
          MI.getOperand(2).isImm()) {
        int64_t Imm = MI.getOperand(2).getImm();
        if (Imm == 0) {
          MI.eraseFromParent();
          return true;
        }
        if (isInt<4>(Imm)) {
          Register Rd = MI.getOperand(0).getReg();
          BuildMI(MBB, MI, DL, TII->get(TriCore::ADD16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;

    case TriCore::ADD16_ri:
      if (MI.getOperand(2).isImm() && MI.getOperand(2).getImm() == 0) {
        MI.eraseFromParent();
        return true;
      }
      return false;

    case TriCore::OR32_ri:
    case TriCore::XOR32_ri:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg() &&
          MI.getOperand(2).isImm() && MI.getOperand(2).getImm() == 0) {
        MI.eraseFromParent();
        return true;
      }
      return false;

    case TriCore::SEL32_rrr: {
      Register Rd = MI.getOperand(0).getReg();
      Register Cond = MI.getOperand(1).getReg();
      Register TVal = MI.getOperand(2).getReg();
      Register FVal = MI.getOperand(3).getReg();
      if (Cond == TriCore::D15) {
        if (Rd == FVal) {
          BuildMI(MBB, MI, DL, TII->get(TriCore::CMOV16_rr), Rd)
              .addReg(Rd)
              .addReg(TVal);
          MI.eraseFromParent();
          return true;
        }
        if (Rd == TVal) {
          BuildMI(MBB, MI, DL, TII->get(TriCore::CMOVN16_rr), Rd)
              .addReg(Rd)
              .addReg(FVal);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;
    }

    case TriCore::NEG32_r:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg()) {
        Register Rd = MI.getOperand(0).getReg();
        BuildMI(MBB, MI, DL, TII->get(TriCore::RSUB16_r), Rd).addReg(Rd);
        MI.eraseFromParent();
        return true;
      }
      return false;

    case TriCore::SH32_ri:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg() &&
          MI.getOperand(2).isImm()) {
        int64_t Imm = MI.getOperand(2).getImm();
        if (Imm == 0) {
          MI.eraseFromParent();
          return true;
        }
        if (isInt<4>(Imm)) {
          Register Rd = MI.getOperand(0).getReg();
          BuildMI(MBB, MI, DL, TII->get(TriCore::SH16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;

    case TriCore::SHA32_ri:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg() &&
          MI.getOperand(2).isImm()) {
        int64_t Imm = MI.getOperand(2).getImm();
        if (Imm == 0) {
          MI.eraseFromParent();
          return true;
        }
        if (isInt<4>(Imm)) {
          Register Rd = MI.getOperand(0).getReg();
          BuildMI(MBB, MI, DL, TII->get(TriCore::SHA16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;

    case TriCore::LEA32:
    case TriCore::LEA32_bol:
      if (MI.getOperand(0).getReg() == MI.getOperand(1).getReg() &&
          MI.getOperand(2).isImm()) {
        int64_t Imm = MI.getOperand(2).getImm();
        if (Imm == 0) {
          MI.eraseFromParent();
          return true;
        }
        if (isInt<4>(Imm)) {
          Register Rd = MI.getOperand(0).getReg();
          BuildMI(MBB, MI, DL, TII->get(TriCore::ADD_A16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          MI.eraseFromParent();
          return true;
        }
      }
      return false;

    case TriCore::LD32_w:
    case TriCore::LD32_w_bol:
    case TriCore::LD32_bu:
    case TriCore::LD32_bu_bol:
    case TriCore::LD32_h:
    case TriCore::LD32_h_bol:
    case TriCore::LD32_a:
    case TriCore::LD32_a_bol: {
      if (!MI.getOperand(2).isImm())
        return false;
      int64_t Off = MI.getOperand(2).getImm();
      bool IsW = (Opc == TriCore::LD32_w || Opc == TriCore::LD32_w_bol);
      bool IsBU = (Opc == TriCore::LD32_bu || Opc == TriCore::LD32_bu_bol);
      bool IsH = (Opc == TriCore::LD32_h || Opc == TriCore::LD32_h_bol);
      bool IsA = (Opc == TriCore::LD32_a || Opc == TriCore::LD32_a_bol);
      if (IsW && MI.getOperand(0).getReg() == TriCore::D15 &&
          MI.getOperand(1).getReg() == TriCore::A10 &&
          Off >= 0 && Off <= 1020 && (Off & 3) == 0) {
        auto MIB =
            BuildMI(MBB, MI, DL, TII->get(TriCore::LD16_w_sp)).addImm(Off);
        MIB.cloneMemRefs(MI);
        MI.eraseFromParent();
        return true;
      }
      if (IsA && MI.getOperand(0).getReg() == TriCore::A15 &&
          MI.getOperand(1).getReg() == TriCore::A10 &&
          Off >= 0 && Off <= 1020 && (Off & 3) == 0) {
        auto MIB =
            BuildMI(MBB, MI, DL, TII->get(TriCore::LD16_a_sp)).addImm(Off);
        MIB.cloneMemRefs(MI);
        MI.eraseFromParent();
        return true;
      }
      if (MI.getOperand(1).getReg() == TriCore::A15) {
        unsigned Opc16 = 0;
        if (IsW && Off >= 0 && Off <= 60 && (Off & 3) == 0)
          Opc16 = TriCore::LD16_w_a15;
        else if (IsBU && Off >= 0 && Off <= 15)
          Opc16 = TriCore::LD16_bu_a15;
        else if (IsH && Off >= 0 && Off <= 30 && (Off & 1) == 0)
          Opc16 = TriCore::LD16_h_a15;
        else if (IsA && Off >= 0 && Off <= 60 && (Off & 3) == 0)
          Opc16 = TriCore::LD16_a_a15;
        if (Opc16) {
          auto MIB = BuildMI(MBB, MI, DL, TII->get(Opc16),
                             MI.getOperand(0).getReg())
                         .addImm(Off);
          MIB.cloneMemRefs(MI);
          MI.eraseFromParent();
          return true;
        }
      }
      if (Off != 0)
        return false;
      unsigned NewOpc = TriCore::LD16_w;
      if (IsBU)
        NewOpc = TriCore::LD16_bu;
      else if (IsH)
        NewOpc = TriCore::LD16_h;
      else if (IsA)
        NewOpc = TriCore::LD16_a;
      auto MIB =
          BuildMI(MBB, MI, DL, TII->get(NewOpc), MI.getOperand(0).getReg())
              .add(MI.getOperand(1));
      MIB.cloneMemRefs(MI);
      MI.eraseFromParent();
      return true;
    }

    case TriCore::ST32_w:
    case TriCore::ST32_w_bol:
    case TriCore::ST32_b:
    case TriCore::ST32_b_bol:
    case TriCore::ST32_h:
    case TriCore::ST32_h_bol:
    case TriCore::ST32_a:
    case TriCore::ST32_a_bol: {
      if (!MI.getOperand(1).isImm())
        return false;
      int64_t Off = MI.getOperand(1).getImm();
      bool IsW = (Opc == TriCore::ST32_w || Opc == TriCore::ST32_w_bol);
      bool IsB = (Opc == TriCore::ST32_b || Opc == TriCore::ST32_b_bol);
      bool IsH = (Opc == TriCore::ST32_h || Opc == TriCore::ST32_h_bol);
      bool IsA = (Opc == TriCore::ST32_a || Opc == TriCore::ST32_a_bol);
      if (IsW && MI.getOperand(0).getReg() == TriCore::A10 &&
          MI.getOperand(2).getReg() == TriCore::D15 &&
          Off >= 0 && Off <= 1020 && (Off & 3) == 0) {
        auto MIB =
            BuildMI(MBB, MI, DL, TII->get(TriCore::ST16_w_sp)).addImm(Off);
        MIB.cloneMemRefs(MI);
        MI.eraseFromParent();
        return true;
      }
      if (IsA && MI.getOperand(0).getReg() == TriCore::A10 &&
          MI.getOperand(2).getReg() == TriCore::A15 &&
          Off >= 0 && Off <= 1020 && (Off & 3) == 0) {
        auto MIB =
            BuildMI(MBB, MI, DL, TII->get(TriCore::ST16_a_sp)).addImm(Off);
        MIB.cloneMemRefs(MI);
        MI.eraseFromParent();
        return true;
      }
      if (MI.getOperand(0).getReg() == TriCore::A15) {
        unsigned Opc16 = 0;
        if (IsW && Off >= 0 && Off <= 60 && (Off & 3) == 0)
          Opc16 = TriCore::ST16_w_a15;
        else if (IsB && Off >= 0 && Off <= 15)
          Opc16 = TriCore::ST16_b_a15;
        else if (IsH && Off >= 0 && Off <= 30 && (Off & 1) == 0)
          Opc16 = TriCore::ST16_h_a15;
        else if (IsA && Off >= 0 && Off <= 60 && (Off & 3) == 0)
          Opc16 = TriCore::ST16_a_a15;
        if (Opc16) {
          auto MIB = BuildMI(MBB, MI, DL, TII->get(Opc16))
                         .addImm(Off)
                         .add(MI.getOperand(2));
          MIB.cloneMemRefs(MI);
          MI.eraseFromParent();
          return true;
        }
      }
      if (Off != 0)
        return false;
      unsigned NewOpc = TriCore::ST16_w;
      if (IsB)
        NewOpc = TriCore::ST16_b;
      else if (IsH)
        NewOpc = TriCore::ST16_h;
      else if (IsA)
        NewOpc = TriCore::ST16_a;
      auto MIB = BuildMI(MBB, MI, DL, TII->get(NewOpc))
                     .add(MI.getOperand(0))
                     .add(MI.getOperand(2));
      MIB.cloneMemRefs(MI);
      MI.eraseFromParent();
      return true;
    }

    default:
      return false;
    }
  }
};

char TriCoreCompressInstPass::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(TriCoreCompressInstPass, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createTriCoreCompressInstPass() {
  return new TriCoreCompressInstPass();
}
