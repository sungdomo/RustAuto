//===-- RH850InstrInfo.cpp - RH850 Instruction Information ----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850InstrInfo.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850Subtarget.h"
#include "RustAutoInstrInfo.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineMemOperand.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Target/TargetMachine.h"

using namespace llvm;

#define GET_INSTRINFO_CTOR_DTOR
#include "RH850GenInstrInfo.inc"

void RH850InstrInfo::anchor() {}

RH850InstrInfo::RH850InstrInfo(const RH850Subtarget &ST)
    : RH850GenInstrInfo(ST, RI, RH850::ADJCALLSTACKDOWN,
                        RH850::ADJCALLSTACKUP),
      RI(ST) {}

static bool isUncondBranchOpcode(unsigned Opc) {
  return Opc == RH850::BR16 || Opc == RH850::JR32;
}

static bool isCondBranchOpcode(unsigned Opc) {
  switch (Opc) {
  case RH850::BEQ16:
  case RH850::BNE16:
  case RH850::BLT16:
  case RH850::BGE16:
  case RH850::BLTU16:
  case RH850::BGEU16:
  case RH850::BEQ32:
  case RH850::BNE32:
  case RH850::BLT32:
  case RH850::BGE32:
  case RH850::BLTU32:
  case RH850::BGEU32:
    return true;
  default:
    return false;
  }
}

void RH850InstrInfo::copyPhysReg(MachineBasicBlock &MBB,
                                 MachineBasicBlock::iterator I,
                                 const DebugLoc &DL, Register DestReg,
                                 Register SrcReg, bool KillSrc,
                                 bool RenamableDest,
                                 bool RenamableSrc) const {
  if (RH850::GPRRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(RH850::MOV16_rr), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  if (RH850::GPR64RegClass.contains(DestReg, SrcReg)) {
    if (DestReg == SrcReg)
      return;
    Register DestLo = RI.getSubReg(DestReg, RH850::sub_even);
    Register DestHi = RI.getSubReg(DestReg, RH850::sub_odd);
    Register SrcLo = RI.getSubReg(SrcReg, RH850::sub_even);
    Register SrcHi = RI.getSubReg(SrcReg, RH850::sub_odd);
    BuildMI(MBB, I, DL, get(RH850::MOV16_rr), DestLo)
        .addReg(SrcLo, getKillRegState(KillSrc));
    BuildMI(MBB, I, DL, get(RH850::MOV16_rr), DestHi)
        .addReg(SrcHi, getKillRegState(KillSrc));
    return;
  }
  if (RH850::WRRegClass.contains(DestReg, SrcReg)) {
    if (DestReg == SrcReg)
      return;
    BuildMI(MBB, I, DL, get(RH850::MOVV_W4), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  llvm_unreachable("Unsupported register copy in RH850InstrInfo");
}

void RH850InstrInfo::storeRegToStackSlot(
    MachineBasicBlock &MBB, MachineBasicBlock::iterator I, Register SrcReg,
    bool IsKill, int FrameIndex, const TargetRegisterClass *RC, Register VReg,
    MachineInstr::MIFlag Flags) const {
  DebugLoc DL = MBB.findDebugLoc(I);
  MachineFunction &MF = *MBB.getParent();
  MachineFrameInfo &MFI = MF.getFrameInfo();

  MachineMemOperand *MMO = MF.getMachineMemOperand(
      MachinePointerInfo::getFixedStack(MF, FrameIndex),
      MachineMemOperand::MOStore, MFI.getObjectSize(FrameIndex),
      MFI.getObjectAlign(FrameIndex));

  if (RH850::WRRegClass.hasSubClassEq(RC)) {
    Align EffAlign = MFI.getObjectAlign(FrameIndex);
    if (MFI.isFixedObjectIndex(FrameIndex) ||
        !MF.getSubtarget().getRegisterInfo()->canRealignStack(MF))
      EffAlign = std::min(EffAlign, Align(4));

    if (EffAlign >= Align(16)) {
      BuildMI(MBB, I, DL, get(RH850::STV_QW))
          .addReg(SrcReg, getKillRegState(IsKill))
          .addFrameIndex(FrameIndex)
          .addImm(0)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
      return;
    }
    if (EffAlign >= Align(8)) {
      for (unsigned Half = 0; Half < 2; ++Half) {
        BuildMI(MBB, I, DL, get(RH850::STV_DW))
            .addImm(Half)
            .addReg(SrcReg, getKillRegState(IsKill && Half == 1))
            .addFrameIndex(FrameIndex)
            .addImm(Half * 8)
            .addMemOperand(MMO)
            .setMIFlags(Flags);
      }
      return;
    }
    for (unsigned Lane = 0; Lane < 4; ++Lane) {
      BuildMI(MBB, I, DL, get(RH850::STV_W))
          .addImm(Lane)
          .addReg(SrcReg, getKillRegState(IsKill && Lane == 3))
          .addFrameIndex(FrameIndex)
          .addImm(Lane * 4)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
    }
    return;
  }

  unsigned Opc = RH850::GPR64RegClass.hasSubClassEq(RC) ? RH850::ST48_dw
                                                          : RH850::ST32_w;
  BuildMI(MBB, I, DL, get(Opc))
      .addReg(SrcReg, getKillRegState(IsKill))
      .addFrameIndex(FrameIndex)
      .addImm(0)
      .addMemOperand(MMO)
      .setMIFlags(Flags);
}

void RH850InstrInfo::loadRegFromStackSlot(
    MachineBasicBlock &MBB, MachineBasicBlock::iterator I, Register DestReg,
    int FrameIndex, const TargetRegisterClass *RC, Register VReg,
    unsigned SubReg, MachineInstr::MIFlag Flags) const {
  DebugLoc DL = MBB.findDebugLoc(I);
  MachineFunction &MF = *MBB.getParent();
  MachineFrameInfo &MFI = MF.getFrameInfo();

  MachineMemOperand *MMO = MF.getMachineMemOperand(
      MachinePointerInfo::getFixedStack(MF, FrameIndex),
      MachineMemOperand::MOLoad, MFI.getObjectSize(FrameIndex),
      MFI.getObjectAlign(FrameIndex));

  if (RH850::WRRegClass.hasSubClassEq(RC)) {
    Align EffAlign = MFI.getObjectAlign(FrameIndex);
    if (MFI.isFixedObjectIndex(FrameIndex) ||
        !MF.getSubtarget().getRegisterInfo()->canRealignStack(MF))
      EffAlign = std::min(EffAlign, Align(4));

    if (EffAlign >= Align(16)) {
      BuildMI(MBB, I, DL, get(RH850::LDV_QW), DestReg)
          .addFrameIndex(FrameIndex)
          .addImm(0)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
      return;
    }
    if (EffAlign >= Align(8)) {
      BuildMI(MBB, I, DL, get(RH850::LDV_DW), DestReg)
          .addImm(1)
          .addFrameIndex(FrameIndex)
          .addImm(0)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
      BuildMI(MBB, I, DL, get(RH850::LDV_DW_LANE), DestReg)
          .addReg(DestReg)
          .addImm(2)
          .addFrameIndex(FrameIndex)
          .addImm(8)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
      return;
    }
    BuildMI(MBB, I, DL, get(RH850::LDV_W), DestReg)
        .addImm(1)
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addMemOperand(MMO)
        .setMIFlags(Flags);
    for (unsigned Lane = 1; Lane < 4; ++Lane) {
      BuildMI(MBB, I, DL, get(RH850::LDV_W_LANE), DestReg)
          .addReg(DestReg)
          .addImm(1u << Lane)
          .addFrameIndex(FrameIndex)
          .addImm(Lane * 4)
          .addMemOperand(MMO)
          .setMIFlags(Flags);
    }
    return;
  }

  unsigned Opc = RH850::GPR64RegClass.hasSubClassEq(RC) ? RH850::LD48_dw
                                                          : RH850::LD32_w;
  BuildMI(MBB, I, DL, get(Opc), DestReg)
      .addFrameIndex(FrameIndex)
      .addImm(0)
      .addMemOperand(MMO)
      .setMIFlags(Flags);
}

bool RH850InstrInfo::analyzeBranch(MachineBasicBlock &MBB,
                                   MachineBasicBlock *&TBB,
                                   MachineBasicBlock *&FBB,
                                   SmallVectorImpl<MachineOperand> &Cond,
                                   bool AllowModify) const {
  return rustauto::analyzeBranchCommon(
      MBB, TBB, FBB, Cond, AllowModify, isUncondBranchOpcode,
      isCondBranchOpcode,
      [](const MachineInstr &MI, SmallVectorImpl<MachineOperand> &CondOps) {
        CondOps.push_back(MachineOperand::CreateImm(MI.getOpcode()));
        return MI.getOperand(0).getMBB();
      });
}

unsigned RH850InstrInfo::insertBranch(MachineBasicBlock &MBB,
                                      MachineBasicBlock *TBB,
                                      MachineBasicBlock *FBB,
                                      ArrayRef<MachineOperand> Cond,
                                      const DebugLoc &DL,
                                      int *BytesAdded) const {
  assert(TBB && "insertBranch requires a target basic block");
  unsigned Count = 0;
  int Bytes = 0;

  if (Cond.empty()) {
    BuildMI(&MBB, DL, get(RH850::BR16)).addMBB(TBB);
    Count = 1;
    Bytes = 2;
  } else {
    unsigned Opc = static_cast<unsigned>(Cond[0].getImm());
    BuildMI(&MBB, DL, get(Opc)).addMBB(TBB);
    Count = 1;
    Bytes = static_cast<int>(get(Opc).getSize());
    if (FBB) {
      BuildMI(&MBB, DL, get(RH850::BR16)).addMBB(FBB);
      Count = 2;
      Bytes += 2;
    }
  }
  if (BytesAdded)
    *BytesAdded = Bytes;
  return Count;
}

unsigned RH850InstrInfo::removeBranch(MachineBasicBlock &MBB,
                                      int *BytesRemoved) const {
  return rustauto::removeBranchCommon(*this, MBB, BytesRemoved,
                                      isUncondBranchOpcode, isCondBranchOpcode);
}

bool RH850InstrInfo::reverseBranchCondition(
    SmallVectorImpl<MachineOperand> &Cond) const {
  if (Cond.size() != 1)
    return true;
  unsigned Opc = static_cast<unsigned>(Cond[0].getImm());
  unsigned RevOpc = 0;
  switch (Opc) {
  case RH850::BEQ16:  RevOpc = RH850::BNE16;  break;
  case RH850::BNE16:  RevOpc = RH850::BEQ16;  break;
  case RH850::BLT16:  RevOpc = RH850::BGE16;  break;
  case RH850::BGE16:  RevOpc = RH850::BLT16;  break;
  case RH850::BLTU16: RevOpc = RH850::BGEU16; break;
  case RH850::BGEU16: RevOpc = RH850::BLTU16; break;
  case RH850::BEQ32:  RevOpc = RH850::BNE32;  break;
  case RH850::BNE32:  RevOpc = RH850::BEQ32;  break;
  case RH850::BLT32:  RevOpc = RH850::BGE32;  break;
  case RH850::BGE32:  RevOpc = RH850::BLT32;  break;
  case RH850::BLTU32: RevOpc = RH850::BGEU32; break;
  case RH850::BGEU32: RevOpc = RH850::BLTU32; break;
  default:
    return true;
  }
  Cond[0].setImm(RevOpc);
  return false;
}

namespace {
enum class RH850FlagKind {
  None,
  LogicalOrShift, // Sets Z and S, clears OV = 0: supports EQ, NE, LT, GE.
  Arithmetic,     // Sets Z, S, OV: supports EQ and NE only.
};
} // end anonymous namespace

static RH850FlagKind classifyRH850FlagProducer(unsigned Opc) {
  switch (Opc) {
  case RH850::AND16_rr:
  case RH850::ANDI32_ri:
  case RH850::OR16_rr:
  case RH850::ORI32_ri:
  case RH850::XOR16_rr:
  case RH850::XORI32_ri:
  case RH850::NOT16_rr:
  case RH850::SHL16_ri:
  case RH850::SHL32_rr:
  case RH850::SHL32_rrr:
  case RH850::SHR16_ri:
  case RH850::SHR32_rr:
  case RH850::SHR32_rrr:
  case RH850::SAR16_ri:
  case RH850::SAR32_rr:
  case RH850::SAR32_rrr:
    return RH850FlagKind::LogicalOrShift;
  case RH850::ADD16_ri:
  case RH850::ADD16_rr:
  case RH850::ADDI32_ri:
  case RH850::SUB16_rr:
  case RH850::SUBR16_rr:
    return RH850FlagKind::Arithmetic;
  default:
    return RH850FlagKind::None;
  }
}

static bool isCompatibleCondCode(int64_t CC, RH850FlagKind Kind) {
  switch (CC) {
  case 0x2: // EQ / Z
  case 0xA: // NE / NZ
    return Kind == RH850FlagKind::LogicalOrShift ||
           Kind == RH850FlagKind::Arithmetic;
  case 0x6: // LT (S ^ OV)
  case 0xE: // GE !(S ^ OV)
    return Kind == RH850FlagKind::LogicalOrShift;
  default:
    return false;
  }
}

static bool isCompatiblePSWConsumer(const MachineInstr &MI,
                                    RH850FlagKind Kind) {
  switch (MI.getOpcode()) {
  case RH850::BEQ16:
  case RH850::BNE16:
  case RH850::BEQ32:
  case RH850::BNE32:
    return Kind == RH850FlagKind::LogicalOrShift ||
           Kind == RH850FlagKind::Arithmetic;
  case RH850::BLT16:
  case RH850::BGE16:
  case RH850::BLT32:
  case RH850::BGE32:
    return Kind == RH850FlagKind::LogicalOrShift;
  case RH850::SETF32:
  case RH850::CMOV32_rrr:
  case RH850::CMOV32_rir:
  case RH850::CMOV64_PSEUDO:
    return MI.getNumOperands() > 1 && MI.getOperand(1).isImm() &&
           isCompatibleCondCode(MI.getOperand(1).getImm(), Kind);
  default:
    return false;
  }
}

bool RH850InstrInfo::analyzeCompare(const MachineInstr &MI, Register &SrcReg,
                                    Register &SrcReg2, int64_t &Mask,
                                    int64_t &Value) const {
  switch (MI.getOpcode()) {
  case RH850::CMP16_ri:
    if (MI.getNumOperands() < 2 || !MI.getOperand(0).isReg() ||
        MI.getOperand(0).getSubReg() || !MI.getOperand(1).isImm())
      return false;
    SrcReg = MI.getOperand(0).getReg();
    SrcReg2 = Register();
    Mask = ~0LL;
    Value = MI.getOperand(1).getImm();
    return true;
  case RH850::CMP16_rr:
    if (MI.getNumOperands() < 2 || !MI.getOperand(0).isReg() ||
        MI.getOperand(0).getSubReg() || !MI.getOperand(1).isReg() ||
        MI.getOperand(1).getSubReg())
      return false;
    SrcReg = MI.getOperand(0).getReg();
    SrcReg2 = MI.getOperand(1).getReg();
    Mask = ~0LL;
    Value = 0;
    return true;
  default:
    return false;
  }
}

bool RH850InstrInfo::optimizeCompareInstr(
    MachineInstr &CmpInstr, Register SrcReg, Register SrcReg2, int64_t Mask,
    int64_t Value, const MachineRegisterInfo *MRI) const {
  if (CmpInstr.getOpcode() != RH850::CMP16_ri || !SrcReg.isVirtual() ||
      SrcReg2.isValid() || Value != 0 || !MRI)
    return false;

  MachineInstr *MI = MRI->getVRegDef(SrcReg);
  if (!MI)
    return false;

  MachineBasicBlock *MBB = CmpInstr.getParent();
  if (!MBB || MI->getParent() != MBB)
    return false;

  if (MI->getNumOperands() < 1 || !MI->getOperand(0).isReg() ||
      MI->getOperand(0).getReg() != SrcReg || MI->getOperand(0).getSubReg())
    return false;

  RH850FlagKind Kind = classifyRH850FlagProducer(MI->getOpcode());
  if (Kind == RH850FlagKind::None || !MI->modifiesRegister(RH850::PSW, &RI))
    return false;

  // Verify MI precedes CmpInstr and no intervening instruction clobbers PSW.
  bool ReachedCmp = false;
  for (MachineBasicBlock::iterator It = std::next(MI->getIterator()),
                                   End = MBB->end();
       It != End; ++It) {
    if (&*It == &CmpInstr) {
      ReachedCmp = true;
      break;
    }
    if (It->isDebugInstr())
      continue;
    if (It->modifiesRegister(RH850::PSW, &RI) || It->isInlineAsm())
      return false;
  }
  if (!ReachedCmp)
    return false;

  // Inspect every PSW consumer between CmpInstr and the next PSW definition.
  bool FoundConsumer = false;
  bool PSWRedefined = false;
  for (MachineBasicBlock::iterator It = std::next(CmpInstr.getIterator()),
                                   End = MBB->end();
       It != End; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(RH850::PSW, &RI)) {
      if (!isCompatiblePSWConsumer(*It, Kind))
        return false;
      FoundConsumer = true;
    }
    if (It->modifiesRegister(RH850::PSW, &RI)) {
      PSWRedefined = true;
      break;
    }
  }

  if (!FoundConsumer)
    return false;

  if (!PSWRedefined) {
    for (const MachineBasicBlock *Succ : MBB->successors()) {
      if (Succ->isLiveIn(RH850::PSW))
        return false;
    }
  }

  MI->clearRegisterDeads(RH850::PSW);
  for (MachineBasicBlock::iterator It = std::next(MI->getIterator()),
                                   End = CmpInstr.getIterator();
       It != End; ++It) {
    if (!It->isDebugInstr())
      It->clearRegisterKills(RH850::PSW, &RI);
  }

  CmpInstr.eraseFromParent();
  return true;
}

bool RH850InstrInfo::findCommutedOpIndices(const MachineInstr &MI,
                                           unsigned &SrcOpIdx1,
                                           unsigned &SrcOpIdx2) const {
  unsigned Idx1 = SrcOpIdx1;
  unsigned Idx2 = SrcOpIdx2;
  switch (MI.getOpcode()) {
  case RH850::MUL32_rrr:
  case RH850::MULU32_rrr:
    if (!fixCommutedOpIndices(Idx1, Idx2, 2, 3))
      return false;
    break;
  default:
    if (!TargetInstrInfo::findCommutedOpIndices(MI, Idx1, Idx2))
      return false;
    break;
  }

  if (!MI.getOperand(Idx1).isReg() || !MI.getOperand(Idx2).isReg())
    return false;
  if (!MI.getOperand(Idx1).getReg().isVirtual() ||
      !MI.getOperand(Idx2).getReg().isVirtual())
    return false;

  SrcOpIdx1 = Idx1;
  SrcOpIdx2 = Idx2;
  return true;
}

MachineInstr *RH850InstrInfo::commuteInstructionImpl(MachineInstr &MI,
                                                     bool NewMI,
                                                     unsigned OpIdx1,
                                                     unsigned OpIdx2) const {
  unsigned NewOpc = 0;
  switch (MI.getOpcode()) {
  case RH850::SUB16_rr:
    NewOpc = RH850::SUBR16_rr;
    break;
  case RH850::SUBR16_rr:
    NewOpc = RH850::SUB16_rr;
    break;
  default:
    return TargetInstrInfo::commuteInstructionImpl(MI, NewMI, OpIdx1, OpIdx2);
  }

  MachineInstr *CommutedMI =
      TargetInstrInfo::commuteInstructionImpl(MI, NewMI, OpIdx1, OpIdx2);
  if (CommutedMI)
    CommutedMI->setDesc(get(NewOpc));
  return CommutedMI;
}

bool RH850InstrInfo::expandPostRAPseudo(MachineInstr &MI) const {
  if (MI.getOpcode() != RH850::CMOV64_PSEUDO)
    return false;

  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();
  Register Dst = MI.getOperand(0).getReg();
  int64_t CC = MI.getOperand(1).getImm();
  Register TVal = MI.getOperand(2).getReg();
  Register FVal = MI.getOperand(3).getReg();

  Register DstLo = RI.getSubReg(Dst, RH850::sub_even);
  Register DstHi = RI.getSubReg(Dst, RH850::sub_odd);
  Register TLo = RI.getSubReg(TVal, RH850::sub_even);
  Register THi = RI.getSubReg(TVal, RH850::sub_odd);
  Register FLo = RI.getSubReg(FVal, RH850::sub_even);
  Register FHi = RI.getSubReg(FVal, RH850::sub_odd);

  BuildMI(MBB, MI, DL, get(RH850::CMOV32_rrr), DstLo)
      .addImm(CC)
      .addReg(TLo)
      .addReg(FLo);
  BuildMI(MBB, MI, DL, get(RH850::CMOV32_rrr), DstHi)
      .addImm(CC)
      .addReg(THi)
      .addReg(FHi);

  MI.eraseFromParent();
  return true;
}

bool RH850InstrInfo::isTailCall(const MachineInstr &MI) const {
  unsigned Opc = MI.getOpcode();
  return Opc == RH850::TAIL_CALL32 || Opc == RH850::TAIL_CALLI16_r;
}

unsigned RH850InstrInfo::getInstSizeInBytes(const MachineInstr &MI) const {
  return rustauto::getInstSizeInBytesCommon(*this, MI, RH850::CMOV64_PSEUDO);
}

MachineBasicBlock *
RH850InstrInfo::getBranchDestBlock(const MachineInstr &MI) const {
  unsigned Opc = MI.getOpcode();
  if (isUncondBranchOpcode(Opc) || isCondBranchOpcode(Opc))
    return MI.getOperand(0).getMBB();
  if (Opc == RH850::LOOP32)
    return MI.getOperand(2).getMBB();
  llvm_unreachable("Unexpected branch instruction in getBranchDestBlock");
}

bool RH850InstrInfo::isBranchOffsetInRange(unsigned BranchOpc,
                                           int64_t BrOffset) const {
  if (isUncondBranchOpcode(BranchOpc)) {
    // BR16 relaxes to JR32; 22-bit signed byte displacement (+/-2 MiB) with safety margin.
    return BrOffset >= -2097136 && BrOffset <= 2097136;
  }
  if (isCondBranchOpcode(BranchOpc)) {
    // RH850AsmBackend relaxes 9-bit Bcond16 to 17-bit Bcond32 (+/-64 KiB).
    return BrOffset >= -65520 && BrOffset <= 65520;
  }
  if (BranchOpc == RH850::LOOP32) {
    // 16-bit unsigned negative magnitude displacement: [-65534, 0].
    return BrOffset >= -65520 && BrOffset <= 0;
  }
  llvm_unreachable("Unexpected branch opcode in isBranchOffsetInRange");
}

void RH850InstrInfo::insertIndirectBranch(MachineBasicBlock &MBB,
                                          MachineBasicBlock &NewDestBB,
                                          MachineBasicBlock &RestoreBB,
                                          const DebugLoc &DL,
                                          int64_t BrOffset,
                                          RegScavenger *RS) const {
  // R1 is permanently reserved as scratch register.
  BuildMI(&MBB, DL, get(RH850::MOV48_sym), RH850::R1).addMBB(&NewDestBB);
  BuildMI(&MBB, DL, get(RH850::JMP_r)).addReg(RH850::R1, RegState::Kill);
}

bool RH850InstrInfo::isSchedulingBoundary(const MachineInstr &MI,
                                          const MachineBasicBlock *MBB,
                                          const MachineFunction &MF) const {
  switch (MI.getOpcode()) {
  case RH850::SYNCM:
  case RH850::SYNCP:
  case RH850::SYNCI:
  case RH850::SYNCE:
  case RH850::DI:
  case RH850::EI:
    return true;
  default:
    return TargetInstrInfo::isSchedulingBoundary(MI, MBB, MF);
  }
}
