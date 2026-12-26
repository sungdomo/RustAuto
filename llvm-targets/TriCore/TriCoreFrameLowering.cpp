//===-- TriCoreFrameLowering.cpp - TriCore Frame Lowering -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreFrameLowering.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/IR/Function.h"
#include "llvm/MC/MCDwarf.h"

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

bool TriCoreFrameLowering::hasFPImpl(const MachineFunction &MF) const {
  const MachineFrameInfo &MFI = MF.getFrameInfo();
  return MFI.hasVarSizedObjects() || MFI.isFrameAddressTaken();
}

bool TriCoreFrameLowering::hasReservedCallFrame(
    const MachineFunction &MF) const {
  return !MF.getFrameInfo().hasVarSizedObjects();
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
  // before touching D0..D7/A2..A7; upper context is saved by hardware on entry.
  if (IntKind != TriCoreIntKind::None)
    BuildMI(MBB, MBBI, DL, TII->get(TriCore::SVLCX32));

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

  if (StackSize == 0)
    return;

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
    if (NeedsCFI && std::next(MBB.getIterator()) != MF.end()) {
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
