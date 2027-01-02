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
#include "llvm/ADT/SmallPtrSet.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineModuleInfo.h"
#include "llvm/CodeGen/RegisterScavenging.h"
#include "llvm/IR/Function.h"
#include "llvm/MC/MCDwarf.h"
#include "llvm/Support/Alignment.h"
#include <optional>

using namespace llvm;

namespace {
enum class RH850IntKind { None, EI, FE, EIBank, EINested };

struct RH850CSRDwarfEntry {
  int DwarfReg;
  int FrameIdx;
};

struct RH850CU1SplitBlocks {
  MachineBasicBlock *GuardedMBB;
  MachineBasicBlock *ContMBB;
};

struct RH850ISRSaveFIs {
  int FPSRFI = -1;
  int FXSRFI = -1;
  int EIPCFI = -1;
  int EIPSWFI = -1;

  static RH850ISRSaveFIs fromFunction(const MachineFunction &MF) {
    const auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
    return {FuncInfo->getFPSRSaveFI(), FuncInfo->getFXSRSaveFI(),
            FuncInfo->getEIPCSaveFI(), FuncInfo->getEIPSWSaveFI()};
  }

  bool empty() const {
    return FPSRFI < 0 && FXSRFI < 0 && EIPCFI < 0 && EIPSWFI < 0;
  }

  bool hasNestedContext(RH850IntKind IntKind) const {
    return IntKind == RH850IntKind::EINested && EIPCFI >= 0 && EIPSWFI >= 0;
  }
};
} // namespace

static RH850IntKind getRH850InterruptKind(const MachineFunction &MF) {
  if (!MF.getFunction().hasFnAttribute("interrupt"))
    return RH850IntKind::None;
  StringRef Val = MF.getFunction().getFnAttribute("interrupt").getValueAsString();
  if (Val == "fe")
    return RH850IntKind::FE;
  if (Val == "ei-bank")
    return RH850IntKind::EIBank;
  if (Val == "ei-nested")
    return RH850IntKind::EINested;
  return RH850IntKind::EI;
}

static bool isRH850FPUOpcode(unsigned Opc) {
  switch (Opc) {
  case RH850::ADDF32_rr:
  case RH850::SUBF32_rr:
  case RH850::MULF32_rr:
  case RH850::DIVF32_rr:
  case RH850::MINF_S32_rr:
  case RH850::MAXF_S32_rr:
  case RH850::ABSF_S32_r:
  case RH850::NEGF_S32_r:
  case RH850::SQRTF_S32_r:
  case RH850::FMAF_S32_rrr:
  case RH850::FMSF_S32_rrr:
  case RH850::FNMAF_S32_rrr:
  case RH850::FNMSF_S32_rrr:
  case RH850::TRNCF_SW32_r:
  case RH850::CVTF_WS32_r:
  case RH850::TRNCF_SUW32_r:
  case RH850::CVTF_UWS32_r:
  case RH850::CMPF_S32:
  case RH850::TRFSR32:
  case RH850::CMOVF_S32:
  case RH850::CMOVF_D32:
  case RH850::ADDF_D32_rr:
  case RH850::SUBF_D32_rr:
  case RH850::MULF_D32_rr:
  case RH850::DIVF_D32_rr:
  case RH850::MINF_D32_rr:
  case RH850::MAXF_D32_rr:
  case RH850::SQRTF_D32_r:
  case RH850::ABSF_D32_r:
  case RH850::NEGF_D32_r:
  case RH850::CMPF_D32:
  case RH850::CVTF_SD32_r:
  case RH850::CVTF_DS32_r:
  case RH850::CVTF_WD32_r:
  case RH850::CVTF_UWD32_r:
  case RH850::TRNCF_DW32_r:
  case RH850::TRNCF_DUW32_r:
  case RH850::CVTF_LD32_r:
  case RH850::CVTF_ULD32_r:
  case RH850::TRNCF_DL32_r:
  case RH850::TRNCF_DUL32_r:
  case RH850::TRFSRV_W4:
    return true;
  default:
    return false;
  }
}

static bool functionUsesFPU(const MachineFunction &MF,
                            const TargetRegisterInfo *TRI) {
  for (const MachineBasicBlock &MBB : MF) {
    for (const MachineInstr &MI : MBB) {
      if (MI.isDebugInstr())
        continue;
      if (isRH850FPUOpcode(MI.getOpcode()) ||
          MI.readsRegister(RH850::FPSR, TRI) ||
          MI.modifiesRegister(RH850::FPSR, TRI))
        return true;
    }
  }
  return false;
}

static bool functionUsesFXU(const MachineFunction &MF) {
  for (const MachineBasicBlock &MBB : MF) {
    for (const MachineInstr &MI : MBB) {
      if (MI.isDebugInstr())
        continue;
      if (MI.getOpcode() == RH850::TRFSRV_W4)
        return true;
      for (const MachineOperand &MO : MI.operands()) {
        if (MO.isReg() && MO.getReg().isPhysical() &&
            RH850::WRRegClass.contains(MO.getReg()))
          return true;
      }
    }
  }
  return false;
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

bool RH850FrameLowering::enableShrinkWrapping(const MachineFunction &MF) const {
  if (getRH850InterruptKind(MF) != RH850IntKind::None)
    return false;
  if (MF.getInfo<RH850MachineFunctionInfo>()->getVarArgsSaveSize() != 0)
    return false;
  if (ST.getRegisterInfo()->hasStackRealignment(MF))
    return false;
  return true;
}

// PSW is a reserved register, so LivePhysRegs / MBB::liveins do not track it.
// Walk forward from StartIt across the CFG to determine whether PSW may be
// read before it is redefined or clobbered.
static bool isPSWLiveFrom(const MachineBasicBlock &StartMBB,
                          MachineBasicBlock::const_iterator StartIt,
                          const TargetRegisterInfo *TRI) {
  auto scanRange = [TRI](MachineBasicBlock::const_iterator It,
                         MachineBasicBlock::const_iterator End)
      -> std::optional<bool> {
    for (; It != End; ++It) {
      const MachineInstr &MI = *It;
      if (MI.isDebugInstr() || MI.isMetaInstruction())
        continue;
      if (MI.isInlineAsm() || MI.readsRegister(RH850::PSW, TRI))
        return true;
      if (MI.modifiesRegister(RH850::PSW, TRI))
        return false;
    }
    return std::nullopt;
  };

  if (std::optional<bool> Res = scanRange(StartIt, StartMBB.end()))
    return *Res;

  SmallVector<const MachineBasicBlock *, 16> Worklist;
  SmallPtrSet<const MachineBasicBlock *, 16> Visited;
  if (StartIt == StartMBB.begin())
    Visited.insert(&StartMBB);
  for (const MachineBasicBlock *Succ : StartMBB.successors()) {
    if (Visited.insert(Succ).second)
      Worklist.push_back(Succ);
  }

  while (!Worklist.empty()) {
    const MachineBasicBlock *MBB = Worklist.pop_back_val();
    if (std::optional<bool> Res = scanRange(MBB->begin(), MBB->end())) {
      if (*Res)
        return true;
      continue;
    }
    for (const MachineBasicBlock *Succ : MBB->successors()) {
      if (Visited.insert(Succ).second)
        Worklist.push_back(Succ);
    }
  }
  return false;
}

bool RH850FrameLowering::canUseAsPrologue(const MachineBasicBlock &MBB) const {
  // Stack adjustments (ADDI32_ri / ADD16_rr) define PSW, so do not place the
  // prologue at a block where PSW is live on entry.
  return !isPSWLiveFrom(MBB, MBB.begin(), ST.getRegisterInfo());
}

bool RH850FrameLowering::canUseAsEpilogue(const MachineBasicBlock &MBB) const {
  // Stack adjustments (ADDI32_ri / ADD16_rr) define PSW, so do not place the
  // epilogue before terminators if PSW is live at that insertion point.
  return !isPSWLiveFrom(MBB, MBB.getFirstTerminator(), ST.getRegisterInfo());
}

int RH850FrameLowering::getInitialCFAOffset(const MachineFunction &MF) const {
  return 0;
}

Register
RH850FrameLowering::getInitialCFARegister(const MachineFunction &MF) const {
  return RH850::R3;
}

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  const MachineFrameInfo &MFI = MF.getFrameInfo();
  return MFI.hasVarSizedObjects() || MFI.isFrameAddressTaken() ||
         ST.getRegisterInfo()->hasStackRealignment(MF);
}

static bool hasNonTailCalls(const MachineFunction &MF,
                            const RH850InstrInfo *TII) {
  for (const MachineBasicBlock &MBB : MF)
    for (const MachineInstr &MI : MBB)
      if (MI.isCall() && !TII->isTailCall(MI))
        return true;
  return false;
}

void RH850FrameLowering::determineCalleeSaves(MachineFunction &MF,
                                              BitVector &SavedRegs,
                                              RegScavenger *RS) const {
  TargetFrameLowering::determineCalleeSaves(MF, SavedRegs, RS);
  MachineFrameInfo &MFI = MF.getFrameInfo();
  bool HasWRCSR = false;
  for (MCRegister Reg : RH850::WRRegClass) {
    if (SavedRegs.test(Reg)) {
      HasWRCSR = true;
      break;
    }
  }
  if (HasWRCSR && ST.getRegisterInfo()->canRealignStack(MF))
    MFI.ensureMaxAlignment(Align(16));
  const bool HasNonTailCalls =
      MFI.hasCalls() && hasNonTailCalls(MF, ST.getInstrInfo());
  if (HasNonTailCalls)
    SavedRegs.set(RH850::R31);
  if (hasFP(MF))
    SavedRegs.set(RH850::R29);
  if (ST.getRegisterInfo()->hasBasePointer(MF))
    SavedRegs.set(RH850::R28);

  RH850IntKind IntKind = getRH850InterruptKind(MF);
  if (IntKind == RH850IntKind::None)
    return;

  auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
  const bool HasCalls = MFI.hasCalls();
  const bool SaveFPSR =
      ST.hasFPU() && (HasCalls || functionUsesFPU(MF, ST.getRegisterInfo()));
  const bool SaveFXSR = ST.hasSIMD() && (HasCalls || functionUsesFXU(MF));
  const bool SaveNested = (IntKind == RH850IntKind::EINested);

  if (SaveFPSR)
    FuncInfo->setFPSRSaveFI(MFI.CreateStackObject(4, Align(4), false));
  if (SaveFXSR)
    FuncInfo->setFXSRSaveFI(MFI.CreateStackObject(4, Align(4), false));
  if (SaveNested) {
    FuncInfo->setEIPCSaveFI(MFI.CreateStackObject(4, Align(4), false));
    FuncInfo->setEIPSWSaveFI(MFI.CreateStackObject(4, Align(4), false));
  }

  // R1 is reserved as scratch for system register transfers; ensure PEI saves
  // and restores R1 for non-banked ISRs (banked ISRs save R1 in HW banks).
  if ((SaveFPSR || SaveFXSR || SaveNested) && IntKind != RH850IntKind::EIBank)
    SavedRegs.set(RH850::R1);
}

static void emitRH850StackAdjustmentNoScratch(MachineBasicBlock &MBB,
                                              MachineBasicBlock::iterator MBBI,
                                              const DebugLoc &DL,
                                              const RH850InstrInfo *TII,
                                              int64_t Offset) {
  while (Offset != 0) {
    int64_t Chunk = Offset;
    if (Chunk > 32764)
      Chunk = 32764;
    else if (Chunk < -32768)
      Chunk = -32768;
    BuildMI(MBB, MBBI, DL, TII->get(RH850::ADDI32_ri), RH850::R3)
        .addReg(RH850::R3)
        .addImm(Chunk);
    Offset -= Chunk;
  }
}

static void emitRH850StackRealign(MachineBasicBlock &MBB,
                                  MachineBasicBlock::iterator InsertPos,
                                  const DebugLoc &DL, const RH850InstrInfo *TII,
                                  Align MaxAlign) {
  unsigned Shift = llvm::Log2(MaxAlign);
  assert(Shift > 0 && Shift < 32 && "RH850 stack alignment out of range");
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::SHR16_ri), RH850::R3)
      .addReg(RH850::R3)
      .addImm(Shift);
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::SHL16_ri), RH850::R3)
      .addReg(RH850::R3)
      .addImm(Shift);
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

bool RH850FrameLowering::assignCalleeSavedSpillSlots(
    MachineFunction &MF, const TargetRegisterInfo *TRI,
    std::vector<CalleeSavedInfo> &CSI) const {
  if (CSI.empty() || !TRI->canRealignStack(MF))
    return false;
  bool HasWRCSR = false;
  for (const CalleeSavedInfo &CS : CSI) {
    if (!CS.isSpilledToReg() && RH850::WRRegClass.contains(CS.getReg())) {
      HasWRCSR = true;
      break;
    }
  }
  if (!HasWRCSR)
    return false;

  MachineFrameInfo &MFI = MF.getFrameInfo();
  for (CalleeSavedInfo &CS : CSI) {
    if (CS.isSpilledToReg())
      continue;
    MCRegister Reg = CS.getReg();
    const TargetRegisterClass *RC = TRI->getMinimalPhysRegClass(Reg);
    unsigned Size = TRI->getSpillSize(*RC);
    Align Alignment = RH850::WRRegClass.contains(Reg)
                          ? Align(16)
                          : std::min(TRI->getSpillAlign(*RC), getStackAlign());
    int FrameIdx = MFI.CreateStackObject(Size, Alignment, true);
    MFI.setIsCalleeSavedObjectIndex(FrameIdx, true);
    CS.setFrameIdx(FrameIdx);
  }
  return true;
}

bool RH850FrameLowering::spillCalleeSavedRegisters(
    MachineBasicBlock &MBB, MachineBasicBlock::iterator MI,
    ArrayRef<CalleeSavedInfo> CSI, const TargetRegisterInfo *TRI) const {
  if (CSI.empty())
    return false;
  int Mask = computeRH850List12Mask(CSI);
  const RH850InstrInfo *TII = ST.getInstrInfo();
  if (Mask <= 0) {
    for (const CalleeSavedInfo &Info : CSI) {
      MCRegister Reg = Info.getReg();
      const TargetRegisterClass *RC = TRI->getMinimalPhysRegClass(Reg);
      TII->storeRegToStackSlot(MBB, MI, Reg, true, Info.getFrameIdx(), RC,
                               Register(), MachineInstr::FrameSetup);
    }
    return true;
  }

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
  const RH850InstrInfo *TII = ST.getInstrInfo();
  if (Mask <= 0) {
    for (const CalleeSavedInfo &Info : llvm::reverse(CSI)) {
      MCRegister Reg = Info.getReg();
      const TargetRegisterClass *RC = TRI->getMinimalPhysRegClass(Reg);
      TII->loadRegFromStackSlot(MBB, MI, Reg, Info.getFrameIdx(), RC,
                                Register(), 0, MachineInstr::FrameDestroy);
    }
    return true;
  }

  DebugLoc DL = MBB.findDebugLoc(MI);
  MachineInstrBuilder MIB = BuildMI(MBB, MI, DL, TII->get(RH850::DISPOSE32))
                                .addImm(0)
                                .addImm(Mask);
  for (const CalleeSavedInfo &Info : CSI)
    MIB.addReg(Info.getReg(), RegState::ImplicitDefine);
  return true;
}

static const struct {
  MCPhysReg Reg;
  unsigned Bit;
} RH850List12Asc[] = {
    {RH850::R20, 7},  {RH850::R21, 6},  {RH850::R22, 5},
    {RH850::R23, 4},  {RH850::R24, 11}, {RH850::R25, 10},
    {RH850::R26, 9},  {RH850::R27, 8},  {RH850::R28, 3},
    {RH850::R29, 2},  {RH850::R30, 0},  {RH850::R31, 1},
};

static uint64_t computeRH850List12Bytes(uint32_t Mask) {
  uint64_t Count = 0;
  for (unsigned Bit = 0; Bit < 12; ++Bit) {
    if (Mask & (1u << Bit))
      ++Count;
  }
  return Count * 4;
}

static void emitRH850CFI(MachineFunction &MF, MachineBasicBlock &MBB,
                         MachineBasicBlock::iterator Pos, const DebugLoc &DL,
                         const RH850InstrInfo *TII, MCCFIInstruction &&Inst) {
  unsigned CFIIndex = MF.addFrameInst(std::move(Inst));
  BuildMI(MBB, Pos, DL, TII->get(TargetOpcode::CFI_INSTRUCTION))
      .addCFIIndex(CFIIndex);
}

static SmallVector<RH850CSRDwarfEntry, 32>
collectRH850CSRDwarfEntries(const MachineFunction &MF,
                            const TargetRegisterInfo *TRI,
                            RH850IntKind IntKind) {
  SmallVector<RH850CSRDwarfEntry, 32> Entries;
  const bool SkipCondWR =
      IntKind != RH850IntKind::None &&
      MF.getInfo<RH850MachineFunctionInfo>()->getFXSRSaveFI() >= 0;
  for (const CalleeSavedInfo &Info : MF.getFrameInfo().getCalleeSavedInfo()) {
    if (Info.isSpilledToReg())
      continue;
    MCRegister Reg = Info.getReg();
    if (SkipCondWR && RH850::WRRegClass.contains(Reg))
      continue;
    int DwarfReg = TRI->getDwarfRegNum(Reg, true);
    if (DwarfReg < 0)
      continue;
    Entries.push_back({DwarfReg, Info.getFrameIdx()});
  }
  return Entries;
}

static void emitRH850SysRegSave(MachineBasicBlock &MBB,
                                MachineBasicBlock::iterator InsertPos,
                                const DebugLoc &DL, const RH850InstrInfo *TII,
                                unsigned RegID, unsigned SelID, int FrameIdx) {
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::STSR), RH850::R1)
      .addImm(RegID)
      .addImm(SelID);
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::ST32_w))
      .addReg(RH850::R1)
      .addFrameIndex(FrameIdx)
      .addImm(0);
}

static void emitRH850SysRegRestore(MachineBasicBlock &MBB,
                                   MachineBasicBlock::iterator InsertPos,
                                   const DebugLoc &DL,
                                   const RH850InstrInfo *TII, unsigned RegID,
                                   unsigned SelID, int FrameIdx) {
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::LD32_w), RH850::R1)
      .addFrameIndex(FrameIdx)
      .addImm(0);
  BuildMI(MBB, InsertPos, DL, TII->get(RH850::LDSR))
      .addReg(RH850::R1)
      .addImm(RegID)
      .addImm(SelID);
}

static RH850CU1SplitBlocks
splitForRH850CU1Guard(MachineFunction &MF, MachineBasicBlock &MBB,
                      MachineBasicBlock::iterator SplitPos, const DebugLoc &DL,
                      const RH850InstrInfo *TII) {
  MachineBasicBlock *GuardedMBB =
      MF.CreateMachineBasicBlock(MBB.getBasicBlock());
  MachineBasicBlock *ContMBB = MF.CreateMachineBasicBlock(MBB.getBasicBlock());
  auto NextMBB = std::next(MBB.getIterator());
  MF.insert(NextMBB, GuardedMBB);
  MF.insert(NextMBB, ContMBB);

  ContMBB->splice(ContMBB->begin(), &MBB, SplitPos, MBB.end());
  ContMBB->transferSuccessorsAndUpdatePHIs(&MBB);

  // Guard FXU state access against UCPOP when PSW.CU1 (bit 17) is clear.
  BuildMI(&MBB, DL, TII->get(RH850::STSR), RH850::R1).addImm(5).addImm(0);
  BuildMI(&MBB, DL, TII->get(RH850::SHR16_ri), RH850::R1)
      .addReg(RH850::R1)
      .addImm(17);
  BuildMI(&MBB, DL, TII->get(RH850::ANDI32_ri), RH850::R1)
      .addReg(RH850::R1)
      .addImm(1);
  BuildMI(&MBB, DL, TII->get(RH850::BEQ32)).addMBB(ContMBB);

  MBB.addSuccessor(GuardedMBB);
  MBB.addSuccessor(ContMBB);
  GuardedMBB->addSuccessor(ContMBB);
  return {GuardedMBB, ContMBB};
}

static void emitISRPrologueSaves(MachineFunction &MF, MachineBasicBlock &MBB,
                                 MachineBasicBlock::iterator InsertPos,
                                 const DebugLoc &DL, const RH850InstrInfo *TII,
                                 RH850IntKind IntKind) {
  if (IntKind == RH850IntKind::None)
    return;

  const RH850ISRSaveFIs FIs = RH850ISRSaveFIs::fromFunction(MF);
  if (FIs.empty())
    return;

  // Collect PEI-emitted FXU vector spills so they execute only when PSW.CU1=1.
  SmallVector<MachineInstr *, 128> WRSpills;
  if (FIs.FXSRFI >= 0) {
    for (auto It = MBB.begin(); It != InsertPos; ++It) {
      unsigned Opc = It->getOpcode();
      if (It->getFlag(MachineInstr::FrameSetup) &&
          (Opc == RH850::STV_QW || Opc == RH850::STV_DW ||
           Opc == RH850::STV_W))
        WRSpills.push_back(&*It);
    }
  }

  if (FIs.FPSRFI >= 0)
    emitRH850SysRegSave(MBB, InsertPos, DL, TII, 6, 0, FIs.FPSRFI);

  MachineBasicBlock *CurMBB = &MBB;
  MachineBasicBlock::iterator CurPos = InsertPos;

  if (FIs.FXSRFI >= 0) {
    RH850CU1SplitBlocks Split = splitForRH850CU1Guard(MF, MBB, CurPos, DL, TII);
    MachineBasicBlock *SaveFXUMBB = Split.GuardedMBB;
    MachineBasicBlock *ContMBB = Split.ContMBB;
    MF.getInfo<RH850MachineFunctionInfo>()->setPrologueSplit(&MBB, ContMBB);

    for (MachineInstr *SpillMI : WRSpills)
      SaveFXUMBB->splice(SaveFXUMBB->end(), &MBB, SpillMI->getIterator());
    emitRH850SysRegSave(*SaveFXUMBB, SaveFXUMBB->end(), DL, TII, 6, 10,
                        FIs.FXSRFI);

    CurMBB = ContMBB;
    CurPos = ContMBB->begin();
  }

  if (FIs.hasNestedContext(IntKind)) {
    emitRH850SysRegSave(*CurMBB, CurPos, DL, TII, 0, 0, FIs.EIPCFI);
    emitRH850SysRegSave(*CurMBB, CurPos, DL, TII, 1, 0, FIs.EIPSWFI);
    BuildMI(*CurMBB, CurPos, DL, TII->get(RH850::EI));
  }
}

static MachineBasicBlock *
emitISREpilogueRestores(MachineFunction &MF, MachineBasicBlock &MBB,
                        MachineBasicBlock::iterator InsertPos,
                        MachineBasicBlock::iterator TermIt, const DebugLoc &DL,
                        const RH850InstrInfo *TII, RH850IntKind IntKind) {
  if (IntKind == RH850IntKind::None)
    return &MBB;

  const RH850ISRSaveFIs FIs = RH850ISRSaveFIs::fromFunction(MF);
  if (FIs.empty())
    return &MBB;

  if (FIs.hasNestedContext(IntKind)) {
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::DI));
    emitRH850SysRegRestore(MBB, InsertPos, DL, TII, 1, 0, FIs.EIPSWFI);
    emitRH850SysRegRestore(MBB, InsertPos, DL, TII, 0, 0, FIs.EIPCFI);
  }

  MachineBasicBlock *EpMBB = &MBB;
  MachineBasicBlock::iterator EpPos = InsertPos;

  if (FIs.FXSRFI >= 0) {
    SmallVector<MachineInstr *, 128> WRReloads;
    for (auto It = InsertPos; It != TermIt; ++It) {
      unsigned Opc = It->getOpcode();
      if (It->getFlag(MachineInstr::FrameDestroy) &&
          (Opc == RH850::LDV_QW || Opc == RH850::LDV_DW ||
           Opc == RH850::LDV_DW_LANE || Opc == RH850::LDV_W ||
           Opc == RH850::LDV_W_LANE))
        WRReloads.push_back(&*It);
    }

    RH850CU1SplitBlocks Split =
        splitForRH850CU1Guard(MF, MBB, InsertPos, DL, TII);
    MachineBasicBlock *RestoreFXUMBB = Split.GuardedMBB;
    MachineBasicBlock *AfterFXUMBB = Split.ContMBB;

    emitRH850SysRegRestore(*RestoreFXUMBB, RestoreFXUMBB->end(), DL, TII, 6, 10,
                           FIs.FXSRFI);
    for (MachineInstr *ReloadMI : WRReloads)
      RestoreFXUMBB->splice(RestoreFXUMBB->end(), AfterFXUMBB,
                            ReloadMI->getIterator());

    EpMBB = AfterFXUMBB;
    EpPos = AfterFXUMBB->begin();
  }

  if (FIs.FPSRFI >= 0)
    emitRH850SysRegRestore(*EpMBB, EpPos, DL, TII, 6, 0, FIs.FPSRFI);

  return EpMBB;
}

void RH850FrameLowering::emitPrologue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  MachineFrameInfo &MFI = MF.getFrameInfo();
  uint64_t StackSize = MFI.getStackSize();
  uint64_t VarArgsSaveSize =
      MF.getInfo<RH850MachineFunctionInfo>()->getVarArgsSaveSize();
  const RH850InstrInfo *TII = ST.getInstrInfo();
  const RH850IntKind IntKind = getRH850InterruptKind(MF);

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
  const RH850RegisterInfo *TRI = ST.getRegisterInfo();
  const bool NeedsRealign = TRI->hasStackRealignment(MF);

  if (PrepareIt != MBB.end()) {
    DebugLoc DL = PrepareIt->getDebugLoc();
    if (VarArgsSaveSize > 0) {
      emitRH850StackAdjustment(MBB, PrepareIt, DL, TII,
                               -static_cast<int64_t>(VarArgsSaveSize));
      if (NeedsCFI)
        emitRH850CFI(MF, MBB, PrepareIt, DL, TII,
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
      emitRH850CFI(MF, MBB, InsertPos, DL, TII,
                   MCCFIInstruction::cfiDefCfaOffset(
                       nullptr, static_cast<int>(VarArgsSaveSize + CSRBytes +
                                                 PrepareLocalBytes)));
      // Per RH850G4MH SW UM, PREPARE saves list12 in ascending order
      // (r20, r21, ..., r31) starting at sp_after_varargs - 4.
      int RelOff = -static_cast<int>(VarArgsSaveSize);
      for (const auto &E : RH850List12Asc) {
        if (Mask & (1u << E.Bit)) {
          RelOff -= 4;
          emitRH850CFI(MF, MBB, InsertPos, DL, TII,
                       MCCFIInstruction::createOffset(
                           nullptr, TRI->getDwarfRegNum(E.Reg, true), RelOff));
        }
      }
    }

    if (LocalBytes > 0 && PrepareLocalBytes == 0) {
      emitRH850StackAdjustment(MBB, InsertPos, DL, TII,
                               -static_cast<int64_t>(LocalBytes));
      if (NeedsCFI)
        emitRH850CFI(
            MF, MBB, InsertPos, DL, TII,
            MCCFIInstruction::cfiDefCfaOffset(
                nullptr, static_cast<int>(VarArgsSaveSize + StackSize)));
    }
    if (UseFP) {
      BuildMI(MBB, InsertPos, DL, TII->get(RH850::MOV16_rr), RH850::R29)
          .addReg(RH850::R3);
      if (NeedsCFI)
        emitRH850CFI(MF, MBB, InsertPos, DL, TII,
                     MCCFIInstruction::createDefCfaRegister(
                         nullptr, TRI->getDwarfRegNum(RH850::R29, true)));
    }
    if (NeedsRealign) {
      emitRH850StackRealign(MBB, InsertPos, DL, TII, MFI.getMaxAlign());
      if (TRI->hasBasePointer(MF))
        BuildMI(MBB, InsertPos, DL, TII->get(RH850::MOV16_rr), RH850::R28)
            .addReg(RH850::R3);
    }
    emitISRPrologueSaves(MF, MBB, InsertPos, DL, TII, IntKind);
    return;
  }

  MachineBasicBlock::iterator MBBI = MBB.begin();
  DebugLoc DL = (MBBI != MBB.end()) ? MBBI->getDebugLoc() : DebugLoc();
  uint64_t TotalStack = StackSize + VarArgsSaveSize;
  const bool NoScratchAdj =
      (IntKind != RH850IntKind::None && IntKind != RH850IntKind::EIBank);
  if (TotalStack != 0) {
    if (NoScratchAdj)
      emitRH850StackAdjustmentNoScratch(MBB, MBBI, DL, TII,
                                        -static_cast<int64_t>(TotalStack));
    else
      emitRH850StackAdjustment(MBB, MBBI, DL, TII,
                               -static_cast<int64_t>(TotalStack));
    if (NeedsCFI)
      emitRH850CFI(MF, MBB, MBBI, DL, TII,
                   MCCFIInstruction::cfiDefCfaOffset(
                       nullptr, static_cast<int>(TotalStack)));
  }
  // Advance past PEI FrameSetup CSR spills so R1 and R29 are saved before
  // frame pointer setup, stack realignment, and ISR transfers.
  MachineBasicBlock::iterator AfterCSR = MBBI;
  while (AfterCSR != MBB.end() &&
         (AfterCSR->getFlag(MachineInstr::FrameSetup) ||
          AfterCSR->isCFIInstruction() || AfterCSR->isDebugInstr()))
    ++AfterCSR;
  if (NeedsCFI) {
    for (const RH850CSRDwarfEntry &Entry :
         collectRH850CSRDwarfEntries(MF, TRI, IntKind)) {
      int64_t Offset = MFI.getObjectOffset(Entry.FrameIdx) -
                       static_cast<int64_t>(VarArgsSaveSize);
      emitRH850CFI(
          MF, MBB, AfterCSR, DL, TII,
          MCCFIInstruction::createOffset(nullptr, Entry.DwarfReg, Offset));
    }
  }
  if (UseFP) {
    BuildMI(MBB, AfterCSR, DL, TII->get(RH850::MOV16_rr), RH850::R29)
        .addReg(RH850::R3);
    if (NeedsCFI)
      emitRH850CFI(MF, MBB, AfterCSR, DL, TII,
                   MCCFIInstruction::createDefCfaRegister(
                       nullptr, TRI->getDwarfRegNum(RH850::R29, true)));
  }
  if (NeedsRealign) {
    emitRH850StackRealign(MBB, AfterCSR, DL, TII, MFI.getMaxAlign());
    if (TRI->hasBasePointer(MF))
      BuildMI(MBB, AfterCSR, DL, TII->get(RH850::MOV16_rr), RH850::R28)
          .addReg(RH850::R3);
  }
  emitISRPrologueSaves(MF, MBB, AfterCSR, DL, TII, IntKind);
}

void RH850FrameLowering::emitEpilogue(MachineFunction &MF,
                                      MachineBasicBlock &OrigMBB) const {
  MachineBasicBlock *SplitCont =
      MF.getInfo<RH850MachineFunctionInfo>()->getPrologueContMBB(&OrigMBB);
  MachineBasicBlock &MBB = SplitCont ? *SplitCont : OrigMBB;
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

  auto emitInterruptReturn = [&](MachineBasicBlock &RetMBB) {
    if (IntKind == RH850IntKind::None || TermIt == RetMBB.end() ||
        TermIt->getOpcode() != RH850::RET_LP)
      return;
    DebugLoc DL = TermIt->getDebugLoc();
    if (IntKind == RH850IntKind::EIBank)
      BuildMI(RetMBB, TermIt, DL, TII->get(RH850::RESBANK));
    BuildMI(RetMBB, TermIt, DL,
            TII->get(IntKind == RH850IntKind::FE ? RH850::FERET : RH850::EIRET));
    RetMBB.erase(TermIt);
  };

  const bool UseFP = hasFP(MF);
  const bool NeedsCFI = MF.needsFrameMoves();
  const RH850RegisterInfo *TRI = ST.getRegisterInfo();
  const bool NeedsRealign = TRI->hasStackRealignment(MF);

  if (DisposeIt != MBB.end()) {
    DebugLoc DL = DisposeIt->getDebugLoc();
    MachineBasicBlock *EpMBB = emitISREpilogueRestores(
        MF, MBB, DisposeIt, TermIt, DL, TII, IntKind);
    int64_t Mask = DisposeIt->getOperand(1).getImm();
    uint64_t CSRBytes = computeRH850List12Bytes(static_cast<uint32_t>(Mask));
    uint64_t LocalBytes = (StackSize > CSRBytes) ? (StackSize - CSRBytes) : 0;
    int64_t Imm5 = 0;
    bool SeparateLocalAdj = false;
    if (LocalBytes > 0) {
      if (LocalBytes <= 124 && (LocalBytes % 4) == 0)
        Imm5 = static_cast<int64_t>(LocalBytes / 4);
      else
        SeparateLocalAdj = true;
    }
    const bool FoldDisposeRet =
        VarArgsSaveSize == 0 && IntKind == RH850IntKind::None &&
        TermIt != EpMBB->end() && TermIt->getOpcode() == RH850::RET_LP;
    if (UseFP) {
      BuildMI(*EpMBB, DisposeIt, DL, TII->get(RH850::MOV16_rr), RH850::R3)
          .addReg(RH850::R29);
      if (NeedsCFI)
        emitRH850CFI(MF, *EpMBB, DisposeIt, DL, TII,
                     MCCFIInstruction::createDefCfaRegister(
                         nullptr, TRI->getDwarfRegNum(RH850::R3, true)));
    }
    if (SeparateLocalAdj) {
      emitRH850StackAdjustment(*EpMBB, DisposeIt, DL, TII,
                               static_cast<int64_t>(LocalBytes));
      if (NeedsCFI)
        emitRH850CFI(
            MF, *EpMBB, DisposeIt, DL, TII,
            MCCFIInstruction::cfiDefCfaOffset(
                nullptr, static_cast<int>(VarArgsSaveSize + CSRBytes)));
    }
    DisposeIt->getOperand(0).setImm(Imm5);
    if (FoldDisposeRet) {
      MachineInstrBuilder RetMIB =
          BuildMI(*EpMBB, DisposeIt, DL, TII->get(RH850::DISPOSE32_RET))
              .addImm(Imm5)
              .addImm(Mask);
      for (unsigned i = 2, e = DisposeIt->getNumOperands(); i != e; ++i)
        RetMIB.add(DisposeIt->getOperand(i));
      for (const MachineOperand &MO : TermIt->operands()) {
        if (MO.isReg() && MO.isImplicit() && MO.isUse() &&
            MO.getReg() != RH850::R31)
          RetMIB.add(MO);
      }
      EpMBB->erase(DisposeIt);
      EpMBB->erase(TermIt);
    } else {
      MachineBasicBlock::iterator AfterDispose = std::next(DisposeIt);
      if (NeedsCFI) {
        emitRH850CFI(MF, *EpMBB, AfterDispose, DL, TII,
                     MCCFIInstruction::cfiDefCfaOffset(
                         nullptr, static_cast<int>(VarArgsSaveSize)));
        for (const auto &E : RH850List12Asc) {
          if (static_cast<uint32_t>(Mask) & (1u << E.Bit))
            emitRH850CFI(MF, *EpMBB, AfterDispose, DL, TII,
                         MCCFIInstruction::createRestore(
                             nullptr, TRI->getDwarfRegNum(E.Reg, true)));
        }
      }
      if (VarArgsSaveSize > 0) {
        emitRH850StackAdjustment(*EpMBB, AfterDispose, DL, TII,
                                 static_cast<int64_t>(VarArgsSaveSize));
        if (NeedsCFI)
          emitRH850CFI(MF, *EpMBB, AfterDispose, DL, TII,
                       MCCFIInstruction::cfiDefCfaOffset(nullptr, 0));
      }
      emitInterruptReturn(*EpMBB);
    }
    return;
  }

  DebugLoc EpDL = (TermIt != MBB.end()) ? TermIt->getDebugLoc() : DebugLoc();
  MachineBasicBlock::iterator BeforeCSR = TermIt;
  while (BeforeCSR != MBB.begin()) {
    auto Prev = std::prev(BeforeCSR);
    if (Prev->getFlag(MachineInstr::FrameDestroy) || Prev->isDebugInstr())
      BeforeCSR = Prev;
    else
      break;
  }
  MachineBasicBlock *EpMBB = emitISREpilogueRestores(
      MF, MBB, BeforeCSR, TermIt, EpDL, TII, IntKind);
  MachineBasicBlock::iterator RestoreCSRPos = TermIt;
  while (RestoreCSRPos != EpMBB->begin()) {
    auto Prev = std::prev(RestoreCSRPos);
    if (Prev->getFlag(MachineInstr::FrameDestroy) || Prev->isDebugInstr())
      RestoreCSRPos = Prev;
    else
      break;
  }
  SmallVector<RH850CSRDwarfEntry, 32> RestoredCSRs;
  if (NeedsCFI)
    RestoredCSRs = collectRH850CSRDwarfEntries(MF, TRI, IntKind);
  uint64_t TotalStack = StackSize + VarArgsSaveSize;
  if (UseFP) {
    BuildMI(*EpMBB, RestoreCSRPos, EpDL, TII->get(RH850::MOV16_rr), RH850::R3)
        .addReg(RH850::R29);
    if (NeedsCFI)
      emitRH850CFI(MF, *EpMBB, RestoreCSRPos, EpDL, TII,
                   MCCFIInstruction::createDefCfaRegister(
                       nullptr, TRI->getDwarfRegNum(RH850::R3, true)));
  }
  if (NeedsCFI) {
    for (const RH850CSRDwarfEntry &Entry : RestoredCSRs)
      emitRH850CFI(MF, *EpMBB, TermIt, EpDL, TII,
                   MCCFIInstruction::createRestore(nullptr, Entry.DwarfReg));
  }
  if (TotalStack != 0) {
    if (IntKind != RH850IntKind::None && IntKind != RH850IntKind::EIBank)
      emitRH850StackAdjustmentNoScratch(*EpMBB, TermIt, EpDL, TII,
                                        static_cast<int64_t>(TotalStack));
    else
      emitRH850StackAdjustment(*EpMBB, TermIt, EpDL, TII,
                               static_cast<int64_t>(TotalStack));
    if (NeedsCFI)
      emitRH850CFI(MF, *EpMBB, TermIt, EpDL, TII,
                   MCCFIInstruction::cfiDefCfaOffset(nullptr, 0));
  }
  emitInterruptReturn(*EpMBB);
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
