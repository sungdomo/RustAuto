//===-- TriCoreFrameLowering.cpp - TriCore Frame Lowering -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreFrameLowering.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreMachineFunctionInfo.h"
#include "TriCoreRegisterInfo.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/IR/Function.h"
#include "llvm/MC/MCDwarf.h"
#include "llvm/Support/MathExtras.h"

using namespace llvm;

namespace {
enum class TriCoreIntKind { None, ISR, Trap, HV };
} // namespace

static TriCoreIntKind getTriCoreInterruptKind(const MachineFunction &MF) {
  if (!MF.getFunction().hasFnAttribute("interrupt"))
    return TriCoreIntKind::None;
  StringRef Val = MF.getFunction().getFnAttribute("interrupt").getValueAsString();
  if (Val == "trap")
    return TriCoreIntKind::Trap;
  if (Val == "hv")
    return TriCoreIntKind::HV;
  return TriCoreIntKind::ISR;
}

static bool isLowerContextReg(MCRegister Reg, const TargetRegisterInfo *TRI) {
  static const MCPhysReg LowerRegs[] = {
      TriCore::D0, TriCore::D1, TriCore::D2, TriCore::D3,
      TriCore::D4, TriCore::D5, TriCore::D6, TriCore::D7,
      TriCore::A2, TriCore::A3, TriCore::A4, TriCore::A5,
      TriCore::A6, TriCore::A7,
  };
  for (MCPhysReg LowerReg : LowerRegs) {
    if (TRI->regsOverlap(Reg, LowerReg))
      return true;
  }
  return false;
}

static bool clobbersLowerContextReg(const MachineOperand &MO) {
  static const MCPhysReg LowerRegs[] = {
      TriCore::D0, TriCore::D1, TriCore::D2, TriCore::D3,
      TriCore::D4, TriCore::D5, TriCore::D6, TriCore::D7,
      TriCore::A2, TriCore::A3, TriCore::A4, TriCore::A5,
      TriCore::A6, TriCore::A7, TriCore::E0, TriCore::E2,
      TriCore::E4, TriCore::E6, TriCore::P2, TriCore::P4,
      TriCore::P6,
  };
  for (MCPhysReg LowerReg : LowerRegs) {
    if (MO.clobbersPhysReg(LowerReg))
      return true;
  }
  return false;
}

bool TriCoreFrameLowering::needsLowerContextSave(
    const MachineFunction &MF) const {
  if (getTriCoreInterruptKind(MF) == TriCoreIntKind::None)
    return false;

  const MachineFrameInfo &MFI = MF.getFrameInfo();
  if (MFI.hasCalls() || MFI.hasVarSizedObjects() ||
      ST.getRegisterInfo()->hasStackRealignment(MF))
    return true;

  const TargetRegisterInfo *TRI = ST.getRegisterInfo();
  const bool UseFP = hasFP(MF);
  const int64_t StackSize = static_cast<int64_t>(MFI.getStackSize());

  for (const MachineBasicBlock &MBB : MF) {
    for (const MachineInstr &MI : MBB) {
      if (MI.isDebugInstr() || MI.isMetaInstruction())
        continue;
      if (MI.isInlineAsm() || MI.isCall())
        return true;

      for (unsigned Idx = 0, E = MI.getNumOperands(); Idx < E; ++Idx) {
        const MachineOperand &MO = MI.getOperand(Idx);
        if (MO.isReg()) {
          if (!MO.isDef())
            continue;
          Register Reg = MO.getReg();
          if (!Reg)
            continue;
          if (!Reg.isPhysical() || isLowerContextReg(Reg.asMCReg(), TRI))
            return true;
        } else if (MO.isRegMask()) {
          if (clobbersLowerContextReg(MO))
            return true;
        } else if (MO.isFI()) {
          if (Idx + 1 >= E || !MI.getOperand(Idx + 1).isImm())
            return true;
          int FrameIndex = MO.getIndex();
          int64_t Offset =
              MFI.getObjectOffset(FrameIndex) + MI.getOperand(Idx + 1).getImm();
          if (!UseFP)
            Offset += StackSize;
          if (isInt<10>(Offset))
            continue;
          if (isInt<16>(Offset) &&
              TriCoreRegisterInfo::getFrameIndexBolOpcode(MI.getOpcode()) != 0)
            continue;
          return true;
        }
      }
    }
  }

  return false;
}

bool TriCoreFrameLowering::hasFPImpl(const MachineFunction &MF) const {
  const MachineFrameInfo &MFI = MF.getFrameInfo();
  return MFI.hasVarSizedObjects() || MFI.isFrameAddressTaken() ||
         ST.getRegisterInfo()->hasStackRealignment(MF);
}

bool TriCoreFrameLowering::hasReservedCallFrame(
    const MachineFunction &MF) const {
  return !MF.getFrameInfo().hasVarSizedObjects();
}

bool TriCoreFrameLowering::enableShrinkWrapping(
    const MachineFunction &MF) const {
  if (getTriCoreInterruptKind(MF) != TriCoreIntKind::None)
    return false;
  if (ST.getRegisterInfo()->hasStackRealignment(MF))
    return false;
  return true;
}

void TriCoreFrameLowering::determineCalleeSaves(MachineFunction &MF,
                                                BitVector &SavedRegs,
                                                RegScavenger *RS) const {
  TargetFrameLowering::determineCalleeSaves(MF, SavedRegs, RS);
  // TriCore hardware `call` / `ret` automatically saves and restores upper
  // context registers (a10..a15, d8..d15) into the hardware CSA pool, so
  // callees must not emit redundant stack spills for them.
  static const MCPhysReg CSARegs[] = {
      TriCore::A10, TriCore::A11, TriCore::A12, TriCore::A13,
      TriCore::A14, TriCore::A15, TriCore::D8,  TriCore::D9,
      TriCore::D10, TriCore::D11, TriCore::D12, TriCore::D13,
      TriCore::D14, TriCore::D15,
  };
  for (MCPhysReg Reg : CSARegs)
    SavedRegs.reset(Reg);
}

static void emitStackAdjustment(MachineBasicBlock &MBB,
                                MachineBasicBlock::iterator MBBI,
                                const DebugLoc &DL, const TriCoreInstrInfo *TII,
                                int64_t Offset) {
  while (Offset != 0) {
    int64_t Step = Offset;
    if (Step > 32764)
      Step = 32764;
    else if (Step < -32768)
      Step = -32768;
    unsigned Opc = isInt<10>(Step) ? TriCore::LEA32 : TriCore::LEA32_bol;
    BuildMI(MBB, MBBI, DL, TII->get(Opc), TriCore::A10)
        .addReg(TriCore::A10)
        .addImm(Step);
    Offset -= Step;
  }
}

void TriCoreFrameLowering::emitPrologue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  const TriCoreInstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  TriCoreIntKind IntKind = getTriCoreInterruptKind(MF);

  // Interrupt/trap/hypervisor handlers save the lower context via `svlcx`
  // only when the handler may modify D0..D7/A2..A7 (or clobber A3 during
  // frame index elimination); upper context is saved by hardware on entry.
  if (IntKind != TriCoreIntKind::None) {
    bool SaveLowerContext = needsLowerContextSave(MF);
    MF.getInfo<TriCoreMachineFunctionInfo>()->setNeedsLowerContextSave(
        SaveLowerContext);
    if (SaveLowerContext)
      BuildMI(MBB, MBBI, DL, TII->get(TriCore::SVLCX32));
  }

  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  bool UseFP = hasFP(MF);
  const bool NeedsCFI = MF.needsFrameMoves();
  const TargetRegisterInfo *TRI = ST.getRegisterInfo();
  auto emitCFI = [&](MachineBasicBlock::iterator Pos, const DebugLoc &CfiDL,
                     MCCFIInstruction &&Inst) {
    unsigned CFIIndex = MF.addFrameInst(std::move(Inst));
    BuildMI(MBB, Pos, CfiDL, TII->get(TargetOpcode::CFI_INSTRUCTION))
        .addCFIIndex(CFIIndex);
  };

  // Set up A14 frame pointer pointing to entry SP before adjusting A10.
  // Hardware CSA automatically saves/restores A14 across call/ret, so no
  // .cfi_offset spill rules are emitted for upper-context registers.
  if (UseFP) {
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::MOV_AA16), TriCore::A14)
        .addReg(TriCore::A10);
    if (NeedsCFI)
      emitCFI(MBBI, DL,
              MCCFIInstruction::createDefCfaRegister(
                  nullptr, TRI->getDwarfRegNum(TriCore::A14, true)));
  }

  const bool NeedsRealign = TRI->hasStackRealignment(MF);
  const bool HasVLA = MFI.hasVarSizedObjects();

  if (StackSize == 0 && !NeedsRealign)
    return;

  if (StackSize != 0) {
    if (StackSize <= 255) {
      BuildMI(MBB, MBBI, DL, TII->get(TriCore::SUB_A16_sp))
          .addImm(static_cast<int64_t>(StackSize));
    } else {
      emitStackAdjustment(MBB, MBBI, DL, TII, -static_cast<int64_t>(StackSize));
    }

    if (NeedsCFI && !UseFP)
      emitCFI(MBBI, DL,
              MCCFIInstruction::cfiDefCfaOffset(nullptr,
                                                static_cast<int>(StackSize)));
  }

  if (NeedsRealign) {
    unsigned Shift = llvm::Log2(MFI.getMaxAlign());
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::MOV_D32_ra), TriCore::D0)
        .addReg(TriCore::A10);
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::SH32_ri), TriCore::D0)
        .addReg(TriCore::D0)
        .addImm(-static_cast<int64_t>(Shift));
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::SH32_ri), TriCore::D0)
        .addReg(TriCore::D0)
        .addImm(static_cast<int64_t>(Shift));
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::MOV_A32_rd), TriCore::A10)
        .addReg(TriCore::D0);
    if (HasVLA) {
      BuildMI(MBB, MBBI, DL, TII->get(TriCore::MOV_AA16), TriCore::A13)
          .addReg(TriCore::A10);
    }
  }
}

void TriCoreFrameLowering::emitEpilogue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  const TriCoreInstrInfo *TII = ST.getInstrInfo();
  MachineBasicBlock::iterator MBBI = MBB.getFirstTerminator();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  TriCoreIntKind IntKind = getTriCoreInterruptKind(MF);

  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  const bool UseFP = hasFP(MF);
  const bool NeedsCFI = MF.needsFrameMoves();
  const TargetRegisterInfo *TRI = ST.getRegisterInfo();
  auto emitCFI = [&](MachineBasicBlock::iterator Pos, const DebugLoc &CfiDL,
                     MCCFIInstruction &&Inst) {
    unsigned CFIIndex = MF.addFrameInst(std::move(Inst));
    BuildMI(MBB, Pos, CfiDL, TII->get(TargetOpcode::CFI_INSTRUCTION))
        .addCFIIndex(CFIIndex);
  };

  // Hardware `ret`/`rfe`/`rfh` unconditionally restores upper-context A10 (SP)
  // and A14 (FP) from the CSA pool, so explicit epilogue SP restoration is
  // only needed for non-CSA-restoring terminators.
  bool HardwareRestoresSP =
      MBBI != MBB.end() && (MBBI->getOpcode() == TriCore::RET16 ||
                            MBBI->getOpcode() == TriCore::RFE16 ||
                            MBBI->getOpcode() == TriCore::RFH32);
  bool NeedRestoreCFIState = false;
  if (!HardwareRestoresSP && (UseFP || StackSize != 0)) {
    if (NeedsCFI && MF.size() > 1) {
      // Check MF.size() rather than block position because
      // MachineBlockPlacement runs after PEI and can move an epilogue block
      // earlier in the function.
      emitCFI(MBBI, DL, MCCFIInstruction::createRememberState(nullptr));
      NeedRestoreCFIState = true;
    }
    if (UseFP) {
      BuildMI(MBB, MBBI, DL, TII->get(TriCore::MOV_AA16), TriCore::A10)
          .addReg(TriCore::A14);
      if (NeedsCFI)
        emitCFI(MBBI, DL,
                MCCFIInstruction::createDefCfaRegister(
                    nullptr, TRI->getDwarfRegNum(TriCore::A10, true)));
    } else {
      emitStackAdjustment(MBB, MBBI, DL, TII, static_cast<int64_t>(StackSize));
      if (NeedsCFI)
        emitCFI(MBBI, DL, MCCFIInstruction::cfiDefCfaOffset(nullptr, 0));
    }
  }

  if (IntKind != TriCoreIntKind::None) {
    const auto *TMFI = MF.getInfo<TriCoreMachineFunctionInfo>();
    bool SaveLowerContext =
        TMFI->getNeedsLowerContextSave().value_or(needsLowerContextSave(MF));
    if (SaveLowerContext)
      BuildMI(MBB, MBBI, DL, TII->get(TriCore::RSLCX32));
    if (MBBI != MBB.end() && MBBI->getOpcode() == TriCore::RET16) {
      unsigned RetOpc =
          (IntKind == TriCoreIntKind::HV && ST.hasHV()) ? TriCore::RFH32
                                                        : TriCore::RFE16;
      BuildMI(MBB, MBBI, DL, TII->get(RetOpc));
      MBBI->eraseFromParent();
    }
  }

  if (NeedRestoreCFIState)
    emitCFI(MBB.end(), DL, MCCFIInstruction::createRestoreState(nullptr));
}

MachineBasicBlock::iterator
TriCoreFrameLowering::eliminateCallFramePseudoInstr(
    MachineFunction &MF, MachineBasicBlock &MBB,
    MachineBasicBlock::iterator I) const {
  if (!hasReservedCallFrame(MF)) {
    int64_t Amount = I->getOperand(0).getImm();
    if (Amount != 0) {
      const TriCoreInstrInfo *TII = ST.getInstrInfo();
      if (I->getOpcode() == TriCore::ADJCALLSTACKDOWN)
        Amount = -Amount;
      emitStackAdjustment(MBB, I, I->getDebugLoc(), TII, Amount);
    }
  }
  return MBB.erase(I);
}
