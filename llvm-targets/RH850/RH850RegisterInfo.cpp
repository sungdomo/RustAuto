//===-- RH850RegisterInfo.cpp - RH850 Register Information ----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850RegisterInfo.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850InstrInfo.h"
#include "RH850MachineFunctionInfo.h"
#include "RH850Subtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/CodeGen/TargetFrameLowering.h"
#include "llvm/IR/Function.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_REGINFO_TARGET_DESC
#include "RH850GenRegisterInfo.inc"

RH850RegisterInfo::RH850RegisterInfo(const RH850Subtarget &ST)
    : RH850GenRegisterInfo(RH850::R31), ST(ST) {}

const MCPhysReg *
RH850RegisterInfo::getCalleeSavedRegs(const MachineFunction *MF) const {
  if (MF && MF->getFunction().hasFnAttribute("interrupt")) {
    StringRef Kind =
        MF->getFunction().getFnAttribute("interrupt").getValueAsString();
    if (Kind == "ei-bank")
      return ST.hasSIMD() ? CSR_RH850_ISR_BANK_SIMD_SaveList
                          : CSR_RH850_ISR_BANK_SaveList;
    return ST.hasSIMD() ? CSR_RH850_ISR_SIMD_SaveList
                        : CSR_RH850_ISR_SaveList;
  }
  return CSR_RH850_CCRH_SaveList;
}

const uint32_t *
RH850RegisterInfo::getCallPreservedMask(const MachineFunction &MF,
                                        CallingConv::ID CC) const {
  return CSR_RH850_CCRH_RegMask;
}

BitVector RH850RegisterInfo::getReservedRegs(const MachineFunction &MF) const {
  BitVector Reserved(getNumRegs());
  // Zero (r0), SP (r3), GP (r4), TP (r5), LP (r31), PSW, FPSR,
  // plus R1 reserved as assembler temporary for large frame offsets.
  // R30 (EP) is caller-saved under CC-RH ABI and left allocatable so
  // getRegAllocationHints can steer base pointers for 16-bit sld.*/sst.*.
  Reserved.set(RH850::R0);
  Reserved.set(RH850::R1);
  Reserved.set(RH850::R3);
  Reserved.set(RH850::R4);
  Reserved.set(RH850::R5);
  Reserved.set(RH850::R31);
  Reserved.set(RH850::PSW);
  Reserved.set(RH850::FPSR);
  if (MF.getSubtarget().getFrameLowering()->hasFP(MF))
    Reserved.set(RH850::R29);
  return Reserved;
}

bool RH850RegisterInfo::eliminateFrameIndex(MachineBasicBlock::iterator II,
                                            int SPAdj, unsigned FIOperandNum,
                                            RegScavenger *RS) const {
  MachineInstr &MI = *II;
  MachineFunction &MF = *MI.getParent()->getParent();
  const MachineFrameInfo &MFI = MF.getFrameInfo();

  int FrameIndex = MI.getOperand(FIOperandNum).getIndex();
  int64_t EffectiveSPAdj =
      MF.getSubtarget().getFrameLowering()->hasFP(MF) ? 0 : SPAdj;
  int64_t VarArgsSaveSize =
      MFI.isFixedObjectIndex(FrameIndex)
          ? static_cast<int64_t>(
                MF.getInfo<RH850MachineFunctionInfo>()->getVarArgsSaveSize())
          : 0;
  int64_t Offset = MFI.getObjectOffset(FrameIndex) +
                   static_cast<int64_t>(MFI.getStackSize()) + VarArgsSaveSize +
                   EffectiveSPAdj + MI.getOperand(FIOperandNum + 1).getImm();

  unsigned Opc = MI.getOpcode();
  bool FitsDisp = false;
  switch (Opc) {
  case RH850::LD48_dw:
  case RH850::ST48_dw:
    FitsDisp = isInt<23>(Offset) && ((Offset & 1) == 0);
    break;
  case RH850::LDV_QW:
  case RH850::STV_QW:
    FitsDisp = isInt<16>(Offset) && ((Offset & 15) == 0);
    break;
  case RH850::LDV_DW:
  case RH850::STV_DW:
    FitsDisp = isInt<16>(Offset) && ((Offset & 7) == 0);
    break;
  case RH850::LDV_W:
  case RH850::LDV_W_LANE:
  case RH850::STV_W:
    FitsDisp = isInt<16>(Offset) && ((Offset & 3) == 0);
    break;
  default:
    FitsDisp = isInt<16>(Offset);
    break;
  }

  if (FitsDisp) {
    if (Opc == RH850::MOVEA32_ri && Offset == 0) {
      const TargetInstrInfo &TII = *MF.getSubtarget().getInstrInfo();
      BuildMI(*MI.getParent(), II, MI.getDebugLoc(), TII.get(RH850::MOV16_rr),
              MI.getOperand(0).getReg())
          .addReg(getFrameRegister(MF));
      MI.eraseFromParent();
      return true;
    }
    MI.getOperand(FIOperandNum).ChangeToRegister(getFrameRegister(MF), false);
    MI.getOperand(FIOperandNum + 1).ChangeToImmediate(Offset);
    return false;
  }

  const TargetInstrInfo &TII = *MF.getSubtarget().getInstrInfo();
  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();
  BuildMI(MBB, II, DL, TII.get(RH850::MOV48_ri), RH850::R1).addImm(Offset);
  BuildMI(MBB, II, DL, TII.get(RH850::ADD16_rr), RH850::R1)
      .addReg(RH850::R1)
      .addReg(getFrameRegister(MF));
  MI.getOperand(FIOperandNum).ChangeToRegister(RH850::R1, false);
  MI.getOperand(FIOperandNum + 1).ChangeToImmediate(0);
  return false;
}

Register RH850RegisterInfo::getFrameRegister(const MachineFunction &MF) const {
  return getFrameLowering(MF)->hasFP(MF) ? RH850::R29 : RH850::R3;
}

bool RH850RegisterInfo::getRegAllocationHints(
    Register VirtReg, ArrayRef<MCPhysReg> Order,
    SmallVectorImpl<MCPhysReg> &Hints, const MachineFunction &MF,
    const VirtRegMap *VRM, const LiveRegMatrix *Matrix) const {
  bool BaseHard = TargetRegisterInfo::getRegAllocationHints(
      VirtReg, Order, Hints, MF, VRM, Matrix);

  if (!llvm::is_contained(Order, RH850::R30) ||
      llvm::is_contained(Hints, RH850::R30))
    return BaseHard;

  const MachineRegisterInfo &MRI = MF.getRegInfo();
  if (MRI.getRegClass(VirtReg) != &RH850::GPRRegClass)
    return BaseHard;

  unsigned R30Score = 0;
  for (const MachineInstr &MI : MRI.use_nodbg_instructions(VirtReg)) {
    unsigned Opc = MI.getOpcode();
    if (MI.getNumOperands() < 3 || !MI.getOperand(1).isReg() ||
        MI.getOperand(1).getReg() != VirtReg || !MI.getOperand(2).isImm())
      continue;
    int64_t Disp = MI.getOperand(2).getImm();
    bool Eligible = false;
    switch (Opc) {
    case RH850::LD32_w:
    case RH850::ST32_w:
      Eligible = (Disp >= 0 && Disp <= 252 && (Disp & 3) == 0);
      break;
    case RH850::LD32_b:
    case RH850::ST32_b:
      Eligible = (Disp >= 0 && Disp <= 127);
      break;
    case RH850::LD32_bu:
      Eligible = (Disp >= 0 && Disp <= 15);
      break;
    case RH850::LD32_h:
    case RH850::ST32_h:
      Eligible = (Disp >= 0 && Disp <= 254 && (Disp & 1) == 0);
      break;
    case RH850::LD32_hu:
      Eligible = (Disp >= 0 && Disp <= 30 && (Disp & 1) == 0);
      break;
    default:
      break;
    }
    if (Eligible)
      ++R30Score;
  }

  if (R30Score > 0) {
    if (Hints.empty() || R30Score >= 3)
      Hints.insert(Hints.begin(), RH850::R30);
    else
      Hints.push_back(RH850::R30);
  }

  return BaseHard;
}
