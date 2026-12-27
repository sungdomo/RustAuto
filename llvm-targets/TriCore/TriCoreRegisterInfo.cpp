//===-- TriCoreRegisterInfo.cpp - TriCore Register Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreRegisterInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreInstrInfo.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/CodeGen/TargetFrameLowering.h"
#include "llvm/IR/Function.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Support/MathExtras.h"
#include <algorithm>

using namespace llvm;

#define GET_REGINFO_TARGET_DESC
#include "TriCoreGenRegisterInfo.inc"

TriCoreRegisterInfo::TriCoreRegisterInfo(const TriCoreSubtarget &ST)
    : TriCoreGenRegisterInfo(TriCore::A11), ST(ST) {}

const MCPhysReg *
TriCoreRegisterInfo::getCalleeSavedRegs(const MachineFunction *MF) const {
  return CSR_TriCore_SaveList;
}

const uint32_t *
TriCoreRegisterInfo::getCallPreservedMask(const MachineFunction &MF,
                                          CallingConv::ID CC) const {
  return CSR_TriCore_RegMask;
}

BitVector
TriCoreRegisterInfo::getReservedRegs(const MachineFunction &MF) const {
  BitVector Reserved(getNumRegs());
  // Global small-data base pointers (a0, a1, a8, a9), SP (a10), RA (a11),
  // plus A3 reserved as emergency scratch register for large frame offsets.
  Reserved.set(TriCore::A0);
  Reserved.set(TriCore::A1);
  Reserved.set(TriCore::A3);
  Reserved.set(TriCore::A8);
  Reserved.set(TriCore::A9);
  Reserved.set(TriCore::A10);
  Reserved.set(TriCore::A11);
  markSuperRegs(Reserved, TriCore::A0);
  markSuperRegs(Reserved, TriCore::A1);
  markSuperRegs(Reserved, TriCore::A3);
  markSuperRegs(Reserved, TriCore::A8);
  markSuperRegs(Reserved, TriCore::A9);
  markSuperRegs(Reserved, TriCore::A10);
  markSuperRegs(Reserved, TriCore::A11);
  if (ST.getFrameLowering()->hasFP(MF)) {
    Reserved.set(TriCore::A14);
    markSuperRegs(Reserved, TriCore::A14);
  }
  return Reserved;
}

unsigned TriCoreRegisterInfo::getFrameIndexBolOpcode(unsigned Opc) {
  switch (Opc) {
  case TriCore::LEA32:
  case TriCore::LEA32_bol:
    return TriCore::LEA32_bol;
  case TriCore::LD32_w:
  case TriCore::LD32_w_bol:
    return TriCore::LD32_w_bol;
  case TriCore::LD32_b:
  case TriCore::LD32_b_bol:
    return TriCore::LD32_b_bol;
  case TriCore::LD32_bu:
  case TriCore::LD32_bu_bol:
    return TriCore::LD32_bu_bol;
  case TriCore::LD32_h:
  case TriCore::LD32_h_bol:
    return TriCore::LD32_h_bol;
  case TriCore::LD32_hu:
  case TriCore::LD32_hu_bol:
    return TriCore::LD32_hu_bol;
  case TriCore::ST32_w:
  case TriCore::ST32_w_bol:
    return TriCore::ST32_w_bol;
  case TriCore::ST32_b:
  case TriCore::ST32_b_bol:
    return TriCore::ST32_b_bol;
  case TriCore::ST32_h:
  case TriCore::ST32_h_bol:
    return TriCore::ST32_h_bol;
  case TriCore::LD32_a:
  case TriCore::LD32_a_bol:
    return TriCore::LD32_a_bol;
  case TriCore::ST32_a:
  case TriCore::ST32_a_bol:
    return TriCore::ST32_a_bol;
  default:
    return 0;
  }
}

bool TriCoreRegisterInfo::eliminateFrameIndex(MachineBasicBlock::iterator II,
                                              int SPAdj, unsigned FIOperandNum,
                                              RegScavenger *RS) const {
  MachineInstr &MI = *II;
  MachineFunction &MF = *MI.getParent()->getParent();
  const MachineFrameInfo &MFI = MF.getFrameInfo();

  int FrameIndex = MI.getOperand(FIOperandNum).getIndex();
  bool UseFP = ST.getFrameLowering()->hasFP(MF);
  int64_t Offset = MFI.getObjectOffset(FrameIndex) +
                   MI.getOperand(FIOperandNum + 1).getImm();
  if (!UseFP)
    Offset += static_cast<int64_t>(MFI.getStackSize()) + SPAdj;

  if (isInt<10>(Offset)) {
    MI.getOperand(FIOperandNum).ChangeToRegister(getFrameRegister(MF), false);
    MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Offset);
    return false;
  }

  const TargetInstrInfo &TII = *MF.getSubtarget().getInstrInfo();
  if (isInt<16>(Offset)) {
    if (unsigned BolOpc = getFrameIndexBolOpcode(MI.getOpcode())) {
      MI.setDesc(TII.get(BolOpc));
      MI.getOperand(FIOperandNum).ChangeToRegister(getFrameRegister(MF), false);
      MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Offset);
      return false;
    }
  }

  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();
  Register Base = getFrameRegister(MF);
  int64_t Rem = Offset;
  while (!isInt<10>(Rem)) {
    int64_t Step = std::clamp<int64_t>(Rem, -32768, 32764);
    unsigned Opc = isInt<10>(Step) ? TriCore::LEA32 : TriCore::LEA32_bol;
    BuildMI(MBB, II, DL, TII.get(Opc), TriCore::A3)
        .addReg(Base)
        .addImm(Step);
    Base = TriCore::A3;
    Rem -= Step;
  }

  MI.getOperand(FIOperandNum).ChangeToRegister(TriCore::A3, false);
  MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Rem);
  return false;
}

Register TriCoreRegisterInfo::getFrameRegister(const MachineFunction &MF) const {
  return ST.getFrameLowering()->hasFP(MF) ? TriCore::A14 : TriCore::A10;
}

bool TriCoreRegisterInfo::getRegAllocationHints(
    Register VirtReg, ArrayRef<MCPhysReg> Order,
    SmallVectorImpl<MCPhysReg> &Hints, const MachineFunction &MF,
    const VirtRegMap *VRM, const LiveRegMatrix *Matrix) const {
  bool BaseHard = TargetRegisterInfo::getRegAllocationHints(
      VirtReg, Order, Hints, MF, VRM, Matrix);

  const MachineRegisterInfo &MRI = MF.getRegInfo();
  const TargetRegisterClass *RC = MRI.getRegClass(VirtReg);
  const bool HasFP = ST.getFrameLowering()->hasFP(MF);

  auto addHint = [&](MCPhysReg Reg, unsigned Score) {
    if (Score == 0 || !llvm::is_contained(Order, Reg) ||
        llvm::is_contained(Hints, Reg))
      return;
    if (Hints.empty() || Score >= 2)
      Hints.insert(Hints.begin(), Reg);
    else
      Hints.push_back(Reg);
  };

  if (RC == &TriCore::DataRegsRegClass) {
    unsigned D15Score = 0;
    for (const MachineInstr &MI : MRI.reg_nodbg_instructions(VirtReg)) {
      unsigned Opc = MI.getOpcode();
      switch (Opc) {
      case TriCore::MOV32_ri:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          int64_t Imm = MI.getOperand(1).getImm();
          if (Imm >= 0 && Imm <= 255 && !isInt<4>(Imm))
            ++D15Score;
        }
        break;
      case TriCore::JEQ32_ri:
      case TriCore::JNE32_ri:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(1).isImm() && MI.getOperand(1).getImm() == 0)
          ++D15Score;
        break;
      case TriCore::SEL32_rrr:
        if (MI.getOperand(1).isReg() && MI.getOperand(1).getReg() == VirtReg)
          ++D15Score;
        break;
      case TriCore::LD32_w:
      case TriCore::LD32_w_bol:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(2).isImm()) {
          bool IsA10 = MI.getOperand(1).isReg() &&
                       MI.getOperand(1).getReg() == TriCore::A10;
          bool IsFI = !HasFP && MI.getOperand(1).isFI();
          int64_t Off = MI.getOperand(2).getImm();
          if ((IsA10 && Off > 0 && Off <= 1020 && (Off & 3) == 0) ||
              (IsFI && Off >= 0 && Off <= 1020 && (Off & 3) == 0 &&
               (Off > 0 || MF.getFrameInfo().estimateStackSize(MF) > 4)))
            ++D15Score;
        }
        break;
      case TriCore::ST32_w:
      case TriCore::ST32_w_bol:
        if (MI.getOperand(2).isReg() && MI.getOperand(2).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          bool IsA10 = MI.getOperand(0).isReg() &&
                       MI.getOperand(0).getReg() == TriCore::A10;
          bool IsFI = !HasFP && MI.getOperand(0).isFI();
          int64_t Off = MI.getOperand(1).getImm();
          if ((IsA10 && Off > 0 && Off <= 1020 && (Off & 3) == 0) ||
              (IsFI && Off >= 0 && Off <= 1020 && (Off & 3) == 0 &&
               (Off > 0 || MF.getFrameInfo().estimateStackSize(MF) > 4)))
            ++D15Score;
        }
        break;
      default:
        break;
      }
    }
    addHint(TriCore::D15, D15Score);
  } else if (RC == &TriCore::AddrRegsRegClass) {
    unsigned A15Score = 0;
    for (const MachineInstr &MI : MRI.reg_nodbg_instructions(VirtReg)) {
      unsigned Opc = MI.getOpcode();
      switch (Opc) {
      case TriCore::LD32_w:
      case TriCore::LD32_w_bol:
      case TriCore::LD32_a:
      case TriCore::LD32_a_bol:
        if (MI.getOperand(1).isReg() && MI.getOperand(1).getReg() == VirtReg &&
            MI.getOperand(2).isImm()) {
          int64_t Off = MI.getOperand(2).getImm();
          if (Off > 0 && Off <= 60 && (Off & 3) == 0)
            ++A15Score;
        }
        if ((Opc == TriCore::LD32_a || Opc == TriCore::LD32_a_bol) &&
            MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(2).isImm()) {
          bool IsSP = (MI.getOperand(1).isReg() &&
                       MI.getOperand(1).getReg() == TriCore::A10) ||
                      (!HasFP && MI.getOperand(1).isFI());
          int64_t Off = MI.getOperand(2).getImm();
          if (IsSP && Off >= 0 && Off <= 1020 && (Off & 3) == 0)
            ++A15Score;
        }
        break;
      case TriCore::LD32_bu:
      case TriCore::LD32_bu_bol:
        if (MI.getOperand(1).isReg() && MI.getOperand(1).getReg() == VirtReg &&
            MI.getOperand(2).isImm()) {
          int64_t Off = MI.getOperand(2).getImm();
          if (Off > 0 && Off <= 15)
            ++A15Score;
        }
        break;
      case TriCore::LD32_h:
      case TriCore::LD32_h_bol:
        if (MI.getOperand(1).isReg() && MI.getOperand(1).getReg() == VirtReg &&
            MI.getOperand(2).isImm()) {
          int64_t Off = MI.getOperand(2).getImm();
          if (Off > 0 && Off <= 30 && (Off & 1) == 0)
            ++A15Score;
        }
        break;
      case TriCore::ST32_w:
      case TriCore::ST32_w_bol:
      case TriCore::ST32_a:
      case TriCore::ST32_a_bol:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          int64_t Off = MI.getOperand(1).getImm();
          if (Off > 0 && Off <= 60 && (Off & 3) == 0)
            ++A15Score;
        }
        if ((Opc == TriCore::ST32_a || Opc == TriCore::ST32_a_bol) &&
            MI.getOperand(2).isReg() && MI.getOperand(2).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          bool IsSP = (MI.getOperand(0).isReg() &&
                       MI.getOperand(0).getReg() == TriCore::A10) ||
                      (!HasFP && MI.getOperand(0).isFI());
          int64_t Off = MI.getOperand(1).getImm();
          if (IsSP && Off >= 0 && Off <= 1020 && (Off & 3) == 0)
            ++A15Score;
        }
        break;
      case TriCore::ST32_b:
      case TriCore::ST32_b_bol:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          int64_t Off = MI.getOperand(1).getImm();
          if (Off > 0 && Off <= 15)
            ++A15Score;
        }
        break;
      case TriCore::ST32_h:
      case TriCore::ST32_h_bol:
        if (MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == VirtReg &&
            MI.getOperand(1).isImm()) {
          int64_t Off = MI.getOperand(1).getImm();
          if (Off > 0 && Off <= 30 && (Off & 1) == 0)
            ++A15Score;
        }
        break;
      default:
        break;
      }
    }
    addHint(TriCore::A15, A15Score);
  }

  // In interrupt/trap/hypervisor handlers, prefer hardware-saved upper-context
  // registers ahead of lower-context registers so leaf handlers can elide
  // `svlcx`/`rslcx`. Keep any scored D15/A15 16-bit density hints first.
  if (!BaseHard && MF.getFunction().hasFnAttribute("interrupt")) {
    auto appendUpperHints = [&](ArrayRef<MCPhysReg> Regs) {
      for (MCPhysReg Reg : Regs) {
        if (HasFP && (Reg == TriCore::A14 || Reg == TriCore::P14))
          continue;
        if (llvm::is_contained(Order, Reg) && !llvm::is_contained(Hints, Reg))
          Hints.push_back(Reg);
      }
    };
    if (RC == &TriCore::DataRegsRegClass) {
      static const MCPhysReg UpperData[] = {
          TriCore::D8,  TriCore::D9,  TriCore::D10, TriCore::D11,
          TriCore::D12, TriCore::D13, TriCore::D14, TriCore::D15,
      };
      appendUpperHints(UpperData);
    } else if (RC == &TriCore::AddrRegsRegClass) {
      static const MCPhysReg UpperAddr[] = {
          TriCore::A12, TriCore::A13, TriCore::A14, TriCore::A15,
      };
      appendUpperHints(UpperAddr);
    } else if (RC == &TriCore::ExtRegsRegClass) {
      static const MCPhysReg UpperExt[] = {
          TriCore::E8, TriCore::E10, TriCore::E12, TriCore::E14,
      };
      appendUpperHints(UpperExt);
    } else if (RC == &TriCore::PairAddrRegsRegClass) {
      static const MCPhysReg UpperPairAddr[] = {
          TriCore::P12, TriCore::P14,
      };
      appendUpperHints(UpperPairAddr);
    }
  }

  return BaseHard;
}
