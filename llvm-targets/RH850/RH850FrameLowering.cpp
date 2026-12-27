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
enum class RH850IntKind { None, EI, FE, EIBank, EINested };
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

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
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
  const bool HasNonTailCalls =
      MFI.hasCalls() && hasNonTailCalls(MF, ST.getInstrInfo());
  if (HasNonTailCalls)
    SavedRegs.set(RH850::R31);
  if (hasFP(MF))
    SavedRegs.set(RH850::R29);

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

static void emitISRPrologueSaves(MachineFunction &MF, MachineBasicBlock &MBB,
                                 MachineBasicBlock::iterator InsertPos,
                                 const DebugLoc &DL, const RH850InstrInfo *TII,
                                 RH850IntKind IntKind) {
  if (IntKind == RH850IntKind::None)
    return;

  const auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
  const int FPSRFI = FuncInfo->getFPSRSaveFI();
  const int FXSRFI = FuncInfo->getFXSRSaveFI();
  const int EIPCFI = FuncInfo->getEIPCSaveFI();
  const int EIPSWFI = FuncInfo->getEIPSWSaveFI();
  if (FPSRFI < 0 && FXSRFI < 0 && EIPCFI < 0 && EIPSWFI < 0)
    return;

  // Collect PEI-emitted FXU vector spills so they execute only when PSW.CU1=1.
  SmallVector<MachineInstr *, 128> WRSpills;
  if (FXSRFI >= 0) {
    for (auto It = MBB.begin(); It != InsertPos; ++It) {
      if (It->getFlag(MachineInstr::FrameSetup) &&
          It->getOpcode() == RH850::STV_W)
        WRSpills.push_back(&*It);
    }
  }

  if (FPSRFI >= 0) {
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::STSR), RH850::R1)
        .addImm(6)
        .addImm(0);
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::ST32_w))
        .addReg(RH850::R1)
        .addFrameIndex(FPSRFI)
        .addImm(0);
  }

  MachineBasicBlock *CurMBB = &MBB;
  MachineBasicBlock::iterator CurPos = InsertPos;

  if (FXSRFI >= 0) {
    MachineBasicBlock *SaveFXUMBB =
        MF.CreateMachineBasicBlock(MBB.getBasicBlock());
    MachineBasicBlock *ContMBB =
        MF.CreateMachineBasicBlock(MBB.getBasicBlock());
    auto NextMBB = std::next(MBB.getIterator());
    MF.insert(NextMBB, SaveFXUMBB);
    MF.insert(NextMBB, ContMBB);

    ContMBB->splice(ContMBB->begin(), &MBB, CurPos, MBB.end());
    ContMBB->transferSuccessorsAndUpdatePHIs(&MBB);
    MF.getInfo<RH850MachineFunctionInfo>()->setPrologueSplit(&MBB, ContMBB);

    // Guard FXU state save against UCPOP when PSW.CU1 (bit 17) is clear.
    BuildMI(&MBB, DL, TII->get(RH850::STSR), RH850::R1).addImm(5).addImm(0);
    BuildMI(&MBB, DL, TII->get(RH850::SHR16_ri), RH850::R1)
        .addReg(RH850::R1)
        .addImm(17);
    BuildMI(&MBB, DL, TII->get(RH850::ANDI32_ri), RH850::R1)
        .addReg(RH850::R1)
        .addImm(1);
    BuildMI(&MBB, DL, TII->get(RH850::BEQ32)).addMBB(ContMBB);

    for (MachineInstr *SpillMI : WRSpills)
      SaveFXUMBB->splice(SaveFXUMBB->end(), &MBB, SpillMI->getIterator());
    BuildMI(SaveFXUMBB, DL, TII->get(RH850::STSR), RH850::R1)
        .addImm(6)
        .addImm(10);
    BuildMI(SaveFXUMBB, DL, TII->get(RH850::ST32_w))
        .addReg(RH850::R1)
        .addFrameIndex(FXSRFI)
        .addImm(0);

    MBB.addSuccessor(SaveFXUMBB);
    MBB.addSuccessor(ContMBB);
    SaveFXUMBB->addSuccessor(ContMBB);

    CurMBB = ContMBB;
    CurPos = ContMBB->begin();
  }

  if (IntKind == RH850IntKind::EINested && EIPCFI >= 0 && EIPSWFI >= 0) {
    BuildMI(*CurMBB, CurPos, DL, TII->get(RH850::STSR), RH850::R1)
        .addImm(0)
        .addImm(0);
    BuildMI(*CurMBB, CurPos, DL, TII->get(RH850::ST32_w))
        .addReg(RH850::R1)
        .addFrameIndex(EIPCFI)
        .addImm(0);
    BuildMI(*CurMBB, CurPos, DL, TII->get(RH850::STSR), RH850::R1)
        .addImm(1)
        .addImm(0);
    BuildMI(*CurMBB, CurPos, DL, TII->get(RH850::ST32_w))
        .addReg(RH850::R1)
        .addFrameIndex(EIPSWFI)
        .addImm(0);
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

  const auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
  const int FPSRFI = FuncInfo->getFPSRSaveFI();
  const int FXSRFI = FuncInfo->getFXSRSaveFI();
  const int EIPCFI = FuncInfo->getEIPCSaveFI();
  const int EIPSWFI = FuncInfo->getEIPSWSaveFI();
  if (FPSRFI < 0 && FXSRFI < 0 && EIPCFI < 0 && EIPSWFI < 0)
    return &MBB;

  if (IntKind == RH850IntKind::EINested && EIPCFI >= 0 && EIPSWFI >= 0) {
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::DI));
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::LD32_w), RH850::R1)
        .addFrameIndex(EIPSWFI)
        .addImm(0);
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::LDSR))
        .addReg(RH850::R1)
        .addImm(1)
        .addImm(0);
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::LD32_w), RH850::R1)
        .addFrameIndex(EIPCFI)
        .addImm(0);
    BuildMI(MBB, InsertPos, DL, TII->get(RH850::LDSR))
        .addReg(RH850::R1)
        .addImm(0)
        .addImm(0);
  }

  MachineBasicBlock *EpMBB = &MBB;
  MachineBasicBlock::iterator EpPos = InsertPos;

  if (FXSRFI >= 0) {
    SmallVector<MachineInstr *, 128> WRReloads;
    for (auto It = InsertPos; It != TermIt; ++It) {
      if (It->getFlag(MachineInstr::FrameDestroy) &&
          (It->getOpcode() == RH850::LDV_W ||
           It->getOpcode() == RH850::LDV_W_LANE))
        WRReloads.push_back(&*It);
    }

    MachineBasicBlock *RestoreFXUMBB =
        MF.CreateMachineBasicBlock(MBB.getBasicBlock());
    MachineBasicBlock *AfterFXUMBB =
        MF.CreateMachineBasicBlock(MBB.getBasicBlock());
    auto NextMBB = std::next(MBB.getIterator());
    MF.insert(NextMBB, RestoreFXUMBB);
    MF.insert(NextMBB, AfterFXUMBB);

    AfterFXUMBB->splice(AfterFXUMBB->begin(), &MBB, InsertPos, MBB.end());
    AfterFXUMBB->transferSuccessorsAndUpdatePHIs(&MBB);

    // Guard FXU state restore against UCPOP when PSW.CU1 (bit 17) is clear.
    BuildMI(&MBB, DL, TII->get(RH850::STSR), RH850::R1).addImm(5).addImm(0);
    BuildMI(&MBB, DL, TII->get(RH850::SHR16_ri), RH850::R1)
        .addReg(RH850::R1)
        .addImm(17);
    BuildMI(&MBB, DL, TII->get(RH850::ANDI32_ri), RH850::R1)
        .addReg(RH850::R1)
        .addImm(1);
    BuildMI(&MBB, DL, TII->get(RH850::BEQ32)).addMBB(AfterFXUMBB);

    BuildMI(RestoreFXUMBB, DL, TII->get(RH850::LD32_w), RH850::R1)
        .addFrameIndex(FXSRFI)
        .addImm(0);
    BuildMI(RestoreFXUMBB, DL, TII->get(RH850::LDSR))
        .addReg(RH850::R1)
        .addImm(6)
        .addImm(10);
    for (MachineInstr *ReloadMI : WRReloads)
      RestoreFXUMBB->splice(RestoreFXUMBB->end(), AfterFXUMBB,
                            ReloadMI->getIterator());

    MBB.addSuccessor(RestoreFXUMBB);
    MBB.addSuccessor(AfterFXUMBB);
    RestoreFXUMBB->addSuccessor(AfterFXUMBB);

    EpMBB = AfterFXUMBB;
    EpPos = AfterFXUMBB->begin();
  }

  if (FPSRFI >= 0) {
    BuildMI(*EpMBB, EpPos, DL, TII->get(RH850::LD32_w), RH850::R1)
        .addFrameIndex(FPSRFI)
        .addImm(0);
    BuildMI(*EpMBB, EpPos, DL, TII->get(RH850::LDSR))
        .addReg(RH850::R1)
        .addImm(6)
        .addImm(0);
  }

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
      int RelOff = -static_cast<int>(VarArgsSaveSize);
      for (const auto &E : RH850List12Asc) {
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
    emitISRPrologueSaves(MF, MBB, InsertPos, DL, TII, IntKind);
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

  // Advance past PEI FrameSetup CSR spills so R1 is saved before ISR transfers.
  MachineBasicBlock::iterator AfterCSR = MBBI;
  while (AfterCSR != MBB.end() &&
         (AfterCSR->getFlag(MachineInstr::FrameSetup) ||
          AfterCSR->isCFIInstruction() || AfterCSR->isDebugInstr()))
    ++AfterCSR;
  if (NeedsCFI) {
    const bool SkipCondWR =
        IntKind != RH850IntKind::None &&
        MF.getInfo<RH850MachineFunctionInfo>()->getFXSRSaveFI() >= 0;
    for (const CalleeSavedInfo &Info : MFI.getCalleeSavedInfo()) {
      if (Info.isSpilledToReg())
        continue;
      MCRegister Reg = Info.getReg();
      if (SkipCondWR && RH850::WRRegClass.contains(Reg))
        continue;
      int DwarfReg = TRI->getDwarfRegNum(Reg, true);
      if (DwarfReg < 0)
        continue;
      int64_t Offset = MFI.getObjectOffset(Info.getFrameIdx()) -
                       static_cast<int64_t>(VarArgsSaveSize);
      emitCFI(AfterCSR, DL,
              MCCFIInstruction::createOffset(nullptr, DwarfReg, Offset));
    }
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
  const TargetRegisterInfo *TRI = ST.getRegisterInfo();
  auto emitCFI = [&](MachineBasicBlock &TargetMBB,
                     MachineBasicBlock::iterator Pos, const DebugLoc &CfiDL,
                     MCCFIInstruction &&Inst) {
    unsigned CFIIndex = MF.addFrameInst(std::move(Inst));
    BuildMI(TargetMBB, Pos, CfiDL, TII->get(TargetOpcode::CFI_INSTRUCTION))
        .addCFIIndex(CFIIndex);
  };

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
    const bool HasCFIMutation = UseFP || SeparateLocalAdj || !FoldDisposeRet;
    bool NeedRestoreCFIState = false;
    if (NeedsCFI && HasCFIMutation &&
        std::next(EpMBB->getIterator()) != MF.end()) {
      emitCFI(*EpMBB, DisposeIt, DL,
              MCCFIInstruction::createRememberState(nullptr));
      NeedRestoreCFIState = true;
    }
    if (UseFP) {
      BuildMI(*EpMBB, DisposeIt, DL, TII->get(RH850::MOV16_rr), RH850::R3)
          .addReg(RH850::R29);
      if (NeedsCFI)
        emitCFI(*EpMBB, DisposeIt, DL,
                MCCFIInstruction::createDefCfaRegister(
                    nullptr, TRI->getDwarfRegNum(RH850::R3, true)));
    }
    if (SeparateLocalAdj) {
      emitRH850StackAdjustment(*EpMBB, DisposeIt, DL, TII,
                               static_cast<int64_t>(LocalBytes));
      if (NeedsCFI)
        emitCFI(*EpMBB, DisposeIt, DL,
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
      EpMBB->erase(DisposeIt);
      EpMBB->erase(TermIt);
    } else {
      MachineBasicBlock::iterator AfterDispose = std::next(DisposeIt);
      if (NeedsCFI) {
        emitCFI(*EpMBB, AfterDispose, DL,
                MCCFIInstruction::cfiDefCfaOffset(
                    nullptr, static_cast<int>(VarArgsSaveSize)));
        for (const auto &E : RH850List12Asc) {
          if (static_cast<uint32_t>(Mask) & (1u << E.Bit))
            emitCFI(*EpMBB, AfterDispose, DL,
                    MCCFIInstruction::createRestore(
                        nullptr, TRI->getDwarfRegNum(E.Reg, true)));
        }
      }
      if (VarArgsSaveSize > 0) {
        emitRH850StackAdjustment(*EpMBB, AfterDispose, DL, TII,
                                 static_cast<int64_t>(VarArgsSaveSize));
        if (NeedsCFI)
          emitCFI(*EpMBB, AfterDispose, DL,
                  MCCFIInstruction::cfiDefCfaOffset(nullptr, 0));
      }
      emitInterruptReturn(*EpMBB);
    }
    if (NeedRestoreCFIState)
      emitCFI(*EpMBB, EpMBB->end(), DL,
              MCCFIInstruction::createRestoreState(nullptr));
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
  SmallVector<int, 32> RestoredDwarfRegs;
  if (NeedsCFI) {
    const bool SkipCondWR =
        IntKind != RH850IntKind::None &&
        MF.getInfo<RH850MachineFunctionInfo>()->getFXSRSaveFI() >= 0;
    for (const CalleeSavedInfo &Info : MFI.getCalleeSavedInfo()) {
      if (Info.isSpilledToReg())
        continue;
      MCRegister Reg = Info.getReg();
      if (SkipCondWR && RH850::WRRegClass.contains(Reg))
        continue;
      int DwarfReg = TRI->getDwarfRegNum(Reg, true);
      if (DwarfReg < 0)
        continue;
      RestoredDwarfRegs.push_back(DwarfReg);
    }
  }
  uint64_t TotalStack = StackSize + VarArgsSaveSize;
  const bool HasCFIMutation =
      !RestoredDwarfRegs.empty() || UseFP || TotalStack != 0;
  bool NeedRestoreCFIState = false;
  if (NeedsCFI && HasCFIMutation &&
      std::next(EpMBB->getIterator()) != MF.end()) {
    emitCFI(*EpMBB, TermIt, EpDL,
            MCCFIInstruction::createRememberState(nullptr));
    NeedRestoreCFIState = true;
  }
  if (NeedsCFI) {
    for (int DwarfReg : RestoredDwarfRegs)
      emitCFI(*EpMBB, TermIt, EpDL,
              MCCFIInstruction::createRestore(nullptr, DwarfReg));
  }
  if (UseFP) {
    BuildMI(*EpMBB, TermIt, EpDL, TII->get(RH850::MOV16_rr), RH850::R3)
        .addReg(RH850::R29);
    if (NeedsCFI)
      emitCFI(*EpMBB, TermIt, EpDL,
              MCCFIInstruction::createDefCfaRegister(
                  nullptr, TRI->getDwarfRegNum(RH850::R3, true)));
  }
  if (TotalStack != 0) {
    emitRH850StackAdjustment(*EpMBB, TermIt, EpDL, TII,
                             static_cast<int64_t>(TotalStack));
    if (NeedsCFI)
      emitCFI(*EpMBB, TermIt, EpDL,
              MCCFIInstruction::cfiDefCfaOffset(nullptr, 0));
  }
  emitInterruptReturn(*EpMBB);
  if (NeedRestoreCFIState)
    emitCFI(*EpMBB, EpMBB->end(), EpDL,
            MCCFIInstruction::createRestoreState(nullptr));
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
