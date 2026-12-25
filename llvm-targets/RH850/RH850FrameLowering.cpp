//===-- RH850FrameLowering.cpp - RH850 Frame Lowering ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850FrameLowering.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850MachineFunctionInfo.h"
#include "RH850Subtarget.h"
#include "llvm/ADT/BitVector.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineModuleInfo.h"
#include "llvm/CodeGen/RegisterScavenging.h"
#include "llvm/IR/Function.h"
#include "llvm/MC/MCDwarf.h"

using namespace llvm;

namespace {
enum class RH850IntKind { None, EI, FE, EIBank };
} // namespace

static RH850IntKind getRH850InterruptKind(const MachineFunction &MF) {
  if (!MF.getFunction().hasFnAttribute("interrupt"))
    return RH850IntKind::None;
  StringRef Val = MF.getFunction().getFnAttribute("interrupt").getValueAsString();
  if (Val == "fe")
    return RH850IntKind::FE;
  if (Val == "ei-bank")
    return RH850IntKind::EIBank;
  return RH850IntKind::EI;
}

static int computeRH850List12Mask(ArrayRef<CalleeSavedInfo> CSI) {
  int Mask = 0;
  for (const CalleeSavedInfo &Info : CSI) {
    switch (Info.getReg().id()) {
    case RH850::R30:
      Mask |= (1 << 0);
      break;
    case RH850::R31:
      Mask |= (1 << 1);
      break;
    case RH850::R29:
      Mask |= (1 << 2);
      break;
    case RH850::R28:
      Mask |= (1 << 3);
      break;
    case RH850::R23:
      Mask |= (1 << 4);
      break;
    case RH850::R22:
      Mask |= (1 << 5);
      break;
    case RH850::R21:
      Mask |= (1 << 6);
      break;
    case RH850::R20:
      Mask |= (1 << 7);
      break;
    case RH850::R27:
      Mask |= (1 << 8);
      break;
    case RH850::R26:
      Mask |= (1 << 9);
      break;
    case RH850::R25:
      Mask |= (1 << 10);
      break;
    case RH850::R24:
      Mask |= (1 << 11);
      break;
    default:
      return -1;
    }
  }
  return Mask;
}

bool RH850FrameLowering::hasReservedCallFrame(const MachineFunction &MF) const {
  return !MF.getFrameInfo().hasVarSizedObjects();
}

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void RH850FrameLowering::determineCalleeSaves(MachineFunction &MF,
                                              BitVector &SavedRegs,
                                              RegScavenger *RS) const {
  TargetFrameLowering::determineCalleeSaves(MF, SavedRegs, RS);
  if (MF.getFrameInfo().hasCalls())
    SavedRegs.set(RH850::R31);
  if (hasFP(MF))
    SavedRegs.set(RH850::R29);
}

static void emitRH850StackAdjustment(MachineBasicBlock &MBB,
                                     MachineBasicBlock::iterator MBBI,
                                     const DebugLoc &DL,
                                     const RH850InstrInfo *TII,
                                     int64_t Offset) {
  if (Offset == 0)
    return;
  if (isInt<16>(Offset)) {
    BuildMI(MBB, MBBI, DL, TII->get(RH850::ADDI32_ri), RH850::R3)
        .addReg(RH850::R3)
        .addImm(Offset);
    return;
  }
  BuildMI(MBB, MBBI, DL, TII->get(RH850::MOV48_ri), RH850::R1).addImm(Offset);
  BuildMI(MBB, MBBI, DL, TII->get(RH850::ADD16_rr), RH850::R3)
      .addReg(RH850::R3)
      .addReg(RH850::R1);
}

bool RH850FrameLowering::spillCalleeSavedRegisters(
    MachineBasicBlock &MBB, MachineBasicBlock::iterator MI,
    ArrayRef<CalleeSavedInfo> CSI, const TargetRegisterInfo *TRI) const {
  if (CSI.empty())
    return false;
  int Mask = computeRH850List12Mask(CSI);
  if (Mask <= 0)
    return false;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  DebugLoc DL = MBB.findDebugLoc(MI);
  MachineInstrBuilder MIB = BuildMI(MBB, MI, DL, TII->get(RH850::PREPARE32))
                                .addImm(Mask)
                                .addImm(0);
  for (const CalleeSavedInfo &Info : CSI)
    MIB.addReg(Info.getReg(), RegState::Implicit);
  return true;
}

bool RH850FrameLowering::restoreCalleeSavedRegisters(
    MachineBasicBlock &MBB, MachineBasicBlock::iterator MI,
    MutableArrayRef<CalleeSavedInfo> CSI,
    const TargetRegisterInfo *TRI) const {
  if (CSI.empty())
    return false;
  int Mask = computeRH850List12Mask(CSI);
  if (Mask <= 0)
    return false;

  const RH850InstrInfo *TII = ST.getInstrInfo();
  DebugLoc DL = MBB.findDebugLoc(MI);
  MachineInstrBuilder MIB = BuildMI(MBB, MI, DL, TII->get(RH850::DISPOSE32))
                                .addImm(0)
                                .addImm(Mask);
  for (const CalleeSavedInfo &Info : CSI)
    MIB.addReg(Info.getReg(), RegState::ImplicitDefine);
  return true;
}

static uint64_t computeRH850List12Bytes(uint32_t Mask) {
  uint64_t Count = 0;
  for (unsigned Bit = 0; Bit < 12; ++Bit) {
    if (Mask & (1u << Bit))
      ++Count;
  }
  return Count * 4;
}

void RH850FrameLowering::emitPrologue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  uint64_t VarArgsSaveSize =
      MF.getInfo<RH850MachineFunctionInfo>()->getVarArgsSaveSize();
  const RH850InstrInfo *TII = ST.getInstrInfo();

  MachineBasicBlock::iterator PrepareIt = MBB.end();
  for (auto It = MBB.begin(), End = MBB.end(); It != End; ++It) {
    if (It->getOpcode() == RH850::PREPARE32) {
      PrepareIt = It;
      break;
    }
    if (!It->isDebugInstr())
      break;
  }

  const bool UseFP = hasFP(MF);
  if (StackSize == 0 && VarArgsSaveSize == 0 && !UseFP)
    return;

  const bool NeedsCFI = MF.needsFrameMoves();
  const TargetRegisterInfo *TRI = ST.getRegisterInfo();
  auto emitCFI = [&](MachineBasicBlock::iterator Pos, const DebugLoc &DL,
                     MCCFIInstruction &&Inst) {
    unsigned CFIIndex = MF.addFrameInst(std::move(Inst));
    BuildMI(MBB, Pos, DL, TII->get(TargetOpcode::CFI_INSTRUCTION))
        .addCFIIndex(CFIIndex);
  };

  if (PrepareIt != MBB.end()) {
    DebugLoc DL = PrepareIt->getDebugLoc();
    if (VarArgsSaveSize > 0) {
      emitRH850StackAdjustment(MBB, PrepareIt, DL, TII,
                               -static_cast<int64_t>(VarArgsSaveSize));
      if (NeedsCFI)
        emitCFI(PrepareIt, DL,
                MCCFIInstruction::cfiDefCfaOffset(
                    nullptr, static_cast<int>(VarArgsSaveSize)));
    }
    // PEI includes CSR spill slots in StackSize; PREPARE already pushes them.
    uint32_t Mask = static_cast<uint32_t>(PrepareIt->getOperand(0).getImm());
    uint64_t CSRBytes = computeRH850List12Bytes(Mask);
    uint64_t LocalBytes = (StackSize > CSRBytes) ? (StackSize - CSRBytes) : 0;
    uint64_t PrepareLocalBytes = 0;
    MachineBasicBlock::iterator InsertPos = std::next(PrepareIt);
    if (LocalBytes == 0) {
      PrepareIt->getOperand(1).setImm(0);
    } else if (LocalBytes <= 124 && (LocalBytes % 4) == 0) {
      PrepareIt->getOperand(1).setImm(static_cast<int64_t>(LocalBytes / 4));
      PrepareLocalBytes = LocalBytes;
    }

    if (NeedsCFI) {
      emitCFI(InsertPos, DL,
              MCCFIInstruction::cfiDefCfaOffset(
                  nullptr,
                  static_cast<int>(VarArgsSaveSize + CSRBytes +
                                   PrepareLocalBytes)));
      // Per RH850G4MH SW UM, PREPARE saves list12 in ascending order
      // (r20, r21, ..., r31) starting at sp_after_varargs - 4.
      static const struct {
        MCPhysReg Reg;
        unsigned Bit;
      } List12Asc[] = {
          {RH850::R20, 7},  {RH850::R21, 6},  {RH850::R22, 5},
          {RH850::R23, 4},  {RH850::R24, 11}, {RH850::R25, 10},
          {RH850::R26, 9},  {RH850::R27, 8},  {RH850::R28, 3},
          {RH850::R29, 2},  {RH850::R30, 0},  {RH850::R31, 1},
      };
      int RelOff = -static_cast<int>(VarArgsSaveSize);
      for (const auto &E : List12Asc) {
        if (Mask & (1u << E.Bit)) {
          RelOff -= 4;
          emitCFI(InsertPos, DL,
                  MCCFIInstruction::createOffset(
                      nullptr, TRI->getDwarfRegNum(E.Reg, true), RelOff));
        }
      }
    }

    if (LocalBytes > 0 && PrepareLocalBytes == 0) {
      emitRH850StackAdjustment(MBB, InsertPos, DL, TII,
                               -static_cast<int64_t>(LocalBytes));
      if (NeedsCFI)
        emitCFI(InsertPos, DL,
                MCCFIInstruction::cfiDefCfaOffset(
                    nullptr, static_cast<int>(VarArgsSaveSize + StackSize)));
    }
    if (UseFP) {
      BuildMI(MBB, InsertPos, DL, TII->get(RH850::MOV16_rr), RH850::R29)
          .addReg(RH850::R3);
      if (NeedsCFI)
        emitCFI(InsertPos, DL,
                MCCFIInstruction::createDefCfaRegister(
                    nullptr, TRI->getDwarfRegNum(RH850::R29, true)));
    }
    return;
  }

  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  uint64_t TotalStack = StackSize + VarArgsSaveSize;
  if (TotalStack != 0) {
    emitRH850StackAdjustment(MBB, MBBI, DL, TII,
                             -static_cast<int64_t>(TotalStack));
    if (NeedsCFI)
      emitCFI(MBBI, DL,
              MCCFIInstruction::cfiDefCfaOffset(
                  nullptr, static_cast<int>(TotalStack)));
  }
  if (UseFP) {
    BuildMI(MBB, MBBI, DL, TII->get(RH850::MOV16_rr), RH850::R29)
        .addReg(RH850::R3);
    if (NeedsCFI)
      emitCFI(MBBI, DL,
              MCCFIInstruction::createDefCfaRegister(
                  nullptr, TRI->getDwarfRegNum(RH850::R29, true)));
  }
}

void RH850FrameLowering::emitEpilogue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  uint64_t VarArgsSaveSize =
      MF.getInfo<RH850MachineFunctionInfo>()->getVarArgsSaveSize();
  const RH850InstrInfo *TII = ST.getInstrInfo();
  RH850IntKind IntKind = getRH850InterruptKind(MF);

  MachineBasicBlock::iterator TermIt = MBB.getFirstTerminator();
  MachineBasicBlock::iterator DisposeIt = MBB.end();
  for (auto It = TermIt; It != MBB.begin();) {
    --It;
    if (It->getOpcode() == RH850::DISPOSE32) {
      DisposeIt = It;
      break;
    }
    if (!It->isDebugInstr())
      break;
  }

  auto emitInterruptReturn = [&]() {
    if (IntKind == RH850IntKind::None || TermIt == MBB.end() ||
        TermIt->getOpcode() != RH850::RET_LP)
      return;
    DebugLoc DL = TermIt->getDebugLoc();
    if (IntKind == RH850IntKind::EIBank)
      BuildMI(MBB, TermIt, DL, TII->get(RH850::RESBANK));
    BuildMI(MBB, TermIt, DL,
            TII->get(IntKind == RH850IntKind::FE ? RH850::FERET : RH850::EIRET));
    MBB.erase(TermIt);
  };

  const bool UseFP = hasFP(MF);
  if (DisposeIt != MBB.end()) {
    DebugLoc DL = DisposeIt->getDebugLoc();
    if (UseFP)
      BuildMI(MBB, DisposeIt, DL, TII->get(RH850::MOV16_rr), RH850::R3)
          .addReg(RH850::R29);
    int64_t Mask = DisposeIt->getOperand(1).getImm();
    uint64_t CSRBytes = computeRH850List12Bytes(static_cast<uint32_t>(Mask));
    uint64_t LocalBytes = (StackSize > CSRBytes) ? (StackSize - CSRBytes) : 0;
    int64_t Imm5 = 0;
    if (LocalBytes > 0) {
      if (LocalBytes <= 124 && (LocalBytes % 4) == 0) {
        Imm5 = static_cast<int64_t>(LocalBytes / 4);
      } else {
        emitRH850StackAdjustment(MBB, DisposeIt, DL, TII,
                                 static_cast<int64_t>(LocalBytes));
      }
    }
    DisposeIt->getOperand(0).setImm(Imm5);
    if (VarArgsSaveSize > 0) {
      emitRH850StackAdjustment(MBB, std::next(DisposeIt), DL, TII,
                               static_cast<int64_t>(VarArgsSaveSize));
      emitInterruptReturn();
    } else if (IntKind == RH850IntKind::None && TermIt != MBB.end() &&
               TermIt->getOpcode() == RH850::RET_LP) {
      MachineInstrBuilder RetMIB =
          BuildMI(MBB, DisposeIt, DL, TII->get(RH850::DISPOSE32_RET))
              .addImm(Imm5)
              .addImm(Mask);
      for (unsigned i = 2, e = DisposeIt->getNumOperands(); i != e; ++i)
        RetMIB.add(DisposeIt->getOperand(i));
      MBB.erase(DisposeIt);
      MBB.erase(TermIt);
    } else {
      emitInterruptReturn();
    }
    return;
  }

  DebugLoc EpDL = (TermIt != MBB.end()) ? TermIt->getDebugLoc() : DebugLoc();
  if (UseFP)
    BuildMI(MBB, TermIt, EpDL, TII->get(RH850::MOV16_rr), RH850::R3)
        .addReg(RH850::R29);
  uint64_t TotalStack = StackSize + VarArgsSaveSize;
  if (TotalStack != 0)
    emitRH850StackAdjustment(MBB, TermIt, EpDL, TII,
                             static_cast<int64_t>(TotalStack));
  emitInterruptReturn();
}

MachineBasicBlock::iterator RH850FrameLowering::eliminateCallFramePseudoInstr(
    MachineFunction &MF, MachineBasicBlock &MBB,
    MachineBasicBlock::iterator I) const {
  if (!hasReservedCallFrame(MF)) {
    int64_t Amount = I->getOperand(0).getImm();
    if (Amount != 0) {
      const RH850InstrInfo *TII = ST.getInstrInfo();
      if (I->getOpcode() == RH850::ADJCALLSTACKDOWN)
        Amount = -Amount;
      emitRH850StackAdjustment(MBB, I, I->getDebugLoc(), TII, Amount);
    }
  }
  return MBB.erase(I);
}
