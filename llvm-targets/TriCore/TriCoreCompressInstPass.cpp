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
    const TargetRegisterInfo *TRI = MF.getSubtarget().getRegisterInfo();
    bool Changed = false;

    for (MachineBasicBlock &MBB : MF) {
      for (auto MI = MBB.begin(), E = MBB.end(); MI != E;) {
        MachineInstr &Inst = *MI++;
        if (compressInstruction(MBB, Inst, TII, TRI))
          Changed = true;
      }
    }
    return Changed;
  }

private:
  bool tryCompressLoadStore(MachineBasicBlock &MBB, MachineInstr &MI,
                            const TriCoreInstrInfo *TII) const {
    struct LoadStoreCompressDesc {
      unsigned Opc32;
      unsigned Opc32Bol;
      bool IsLoad;
      unsigned SpOpc;
      unsigned SpReg;
      unsigned A15Opc;
      int64_t A15MaxOff;
      int64_t A15AlignMask;
      unsigned ZeroOpc;
    };

    static constexpr LoadStoreCompressDesc Table[] = {
        {TriCore::LD32_w, TriCore::LD32_w_bol, true, TriCore::LD16_w_sp,
         TriCore::D15, TriCore::LD16_w_a15, 60, 3, TriCore::LD16_w},
        {TriCore::LD32_bu, TriCore::LD32_bu_bol, true, 0, 0,
         TriCore::LD16_bu_a15, 15, 0, TriCore::LD16_bu},
        {TriCore::LD32_h, TriCore::LD32_h_bol, true, 0, 0, TriCore::LD16_h_a15,
         30, 1, TriCore::LD16_h},
        {TriCore::LD32_a, TriCore::LD32_a_bol, true, TriCore::LD16_a_sp,
         TriCore::A15, TriCore::LD16_a_a15, 60, 3, TriCore::LD16_a},
        {TriCore::ST32_w, TriCore::ST32_w_bol, false, TriCore::ST16_w_sp,
         TriCore::D15, TriCore::ST16_w_a15, 60, 3, TriCore::ST16_w},
        {TriCore::ST32_b, TriCore::ST32_b_bol, false, 0, 0, TriCore::ST16_b_a15,
         15, 0, TriCore::ST16_b},
        {TriCore::ST32_h, TriCore::ST32_h_bol, false, 0, 0, TriCore::ST16_h_a15,
         30, 1, TriCore::ST16_h},
        {TriCore::ST32_a, TriCore::ST32_a_bol, false, TriCore::ST16_a_sp,
         TriCore::A15, TriCore::ST16_a_a15, 60, 3, TriCore::ST16_a},
    };

    unsigned Opc = MI.getOpcode();
    const LoadStoreCompressDesc *Desc = nullptr;
    for (const auto &Entry : Table) {
      if (Opc == Entry.Opc32 || Opc == Entry.Opc32Bol) {
        Desc = &Entry;
        break;
      }
    }
    if (!Desc)
      return false;

    unsigned ValIdx = Desc->IsLoad ? 0 : 2;
    unsigned BaseIdx = Desc->IsLoad ? 1 : 0;
    unsigned OffIdx = Desc->IsLoad ? 2 : 1;

    if (!MI.getOperand(OffIdx).isImm())
      return false;

    DebugLoc DL = MI.getDebugLoc();
    int64_t Off = MI.getOperand(OffIdx).getImm();
    Register BaseReg = MI.getOperand(BaseIdx).getReg();
    Register ValReg = MI.getOperand(ValIdx).getReg();

    auto finalize = [&](MachineInstrBuilder MIB) -> bool {
      MIB.cloneMemRefs(MI);
      MI.eraseFromParent();
      return true;
    };

    if (Desc->SpOpc && BaseReg == TriCore::A10 && ValReg == Desc->SpReg &&
        Off >= 0 && Off <= 1020 && (Off & 3) == 0) {
      return finalize(BuildMI(MBB, MI, DL, TII->get(Desc->SpOpc)).addImm(Off));
    }

    if (BaseReg == TriCore::A15 && Off >= 0 && Off <= Desc->A15MaxOff &&
        (Off & Desc->A15AlignMask) == 0) {
      if (Desc->IsLoad)
        return finalize(
            BuildMI(MBB, MI, DL, TII->get(Desc->A15Opc), ValReg).addImm(Off));
      return finalize(BuildMI(MBB, MI, DL, TII->get(Desc->A15Opc))
                          .addImm(Off)
                          .add(MI.getOperand(ValIdx)));
    }

    if (Off != 0)
      return false;

    if (Desc->IsLoad)
      return finalize(BuildMI(MBB, MI, DL, TII->get(Desc->ZeroOpc), ValReg)
                          .add(MI.getOperand(BaseIdx)));
    return finalize(BuildMI(MBB, MI, DL, TII->get(Desc->ZeroOpc))
                        .add(MI.getOperand(BaseIdx))
                        .add(MI.getOperand(ValIdx)));
  }

  bool compressInstruction(MachineBasicBlock &MBB, MachineInstr &MI,
                           const TriCoreInstrInfo *TII,
                           const TargetRegisterInfo *TRI) const {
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

    auto replaceSelfRI16 = [&](unsigned NewOpc) -> bool {
      Register Rd = MI.getOperand(0).getReg();
      if (Rd != MI.getOperand(1).getReg() || !MI.getOperand(2).isImm())
        return false;
      int64_t Imm = MI.getOperand(2).getImm();
      if (Imm == 0) {
        MI.eraseFromParent();
        return true;
      }
      if (isInt<4>(Imm)) {
        BuildMI(MBB, MI, DL, TII->get(NewOpc), Rd).addReg(Rd).addImm(Imm);
        MI.eraseFromParent();
        return true;
      }
      return false;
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

    case TriCore::JZT32:
    case TriCore::JNZT32:
      if (MI.getOperand(0).getReg() == TriCore::D15 &&
          MI.getOperand(1).isImm()) {
        int64_t Pos = MI.getOperand(1).getImm();
        if (Pos >= 0 && Pos <= 15) {
          bool IsNZ = (Opc == TriCore::JNZT32);
          BuildMI(MBB, MI, DL,
                  TII->get(IsNZ ? TriCore::JNZT16_d15 : TriCore::JZT16_d15))
              .addImm(Pos)
              .add(MI.getOperand(2));
          MI.eraseFromParent();
          return true;
        }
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
      return replaceSelfRI16(TriCore::ADD16_ri);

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

    case TriCore::CADD32_rrr:
    case TriCore::CADDN32_rrr: {
      Register Rd = MI.getOperand(0).getReg();
      Register Cond = MI.getOperand(1).getReg();
      Register TVal = MI.getOperand(2).getReg();
      Register FVal = MI.getOperand(3).getReg();
      if (Cond != TriCore::D15 || Rd != TVal || FVal == Rd ||
          FVal == TriCore::D15 || !MI.getOperand(3).isKill())
        return false;

      MachineBasicBlock::iterator PrevIt = MI.getIterator();
      while (PrevIt != MBB.begin()) {
        --PrevIt;
        if (!PrevIt->isMetaInstruction())
          break;
      }
      if (PrevIt == MI.getIterator() || PrevIt->isMetaInstruction())
        return false;

      unsigned PrevOpc = PrevIt->getOpcode();
      if ((PrevOpc != TriCore::MOV16_ri && PrevOpc != TriCore::MOV32_ri) ||
          PrevIt->getOperand(0).getReg() != FVal ||
          !PrevIt->getOperand(1).isImm())
        return false;

      int64_t Imm = PrevIt->getOperand(1).getImm();
      if (!isInt<4>(Imm))
        return false;

      bool HasLaterUse = false;
      for (MachineBasicBlock::iterator NextIt = std::next(MI.getIterator()),
                                       EndIt = MBB.end();
           NextIt != EndIt; ++NextIt) {
        if (NextIt->isMetaInstruction())
          continue;
        if (NextIt->readsRegister(FVal, TRI)) {
          HasLaterUse = true;
          break;
        }
        if (NextIt->definesRegister(FVal, TRI))
          break;
      }

      unsigned NewOpc = (Opc == TriCore::CADD32_rrr) ? TriCore::CADD16_ri
                                                     : TriCore::CADDN16_ri;
      BuildMI(MBB, MI, DL, TII->get(NewOpc), Rd).addReg(Rd).addImm(Imm);
      MI.eraseFromParent();
      if (!HasLaterUse)
        PrevIt->eraseFromParent();
      return true;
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
      return replaceSelfRI16(TriCore::SH16_ri);

    case TriCore::SHA32_ri:
      return replaceSelfRI16(TriCore::SHA16_ri);

    case TriCore::LEA32:
    case TriCore::LEA32_bol:
      return replaceSelfRI16(TriCore::ADD_A16_ri);

    case TriCore::LD32_w:
    case TriCore::LD32_w_bol:
    case TriCore::LD32_bu:
    case TriCore::LD32_bu_bol:
    case TriCore::LD32_h:
    case TriCore::LD32_h_bol:
    case TriCore::LD32_a:
    case TriCore::LD32_a_bol:
    case TriCore::ST32_w:
    case TriCore::ST32_w_bol:
    case TriCore::ST32_b:
    case TriCore::ST32_b_bol:
    case TriCore::ST32_h:
    case TriCore::ST32_h_bol:
    case TriCore::ST32_a:
    case TriCore::ST32_a_bol:
      return tryCompressLoadStore(MBB, MI, TII);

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
