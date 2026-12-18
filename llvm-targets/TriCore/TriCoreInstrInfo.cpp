//===-- TriCoreInstrInfo.cpp - TriCore Instruction Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreInstrInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineMemOperand.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define GET_INSTRINFO_CTOR_DTOR
#include "TriCoreGenInstrInfo.inc"

void TriCoreInstrInfo::anchor() {}

TriCoreInstrInfo::TriCoreInstrInfo(const TriCoreSubtarget &ST)
    : TriCoreGenInstrInfo(ST, RI, TriCore::ADJCALLSTACKDOWN,
                          TriCore::ADJCALLSTACKUP),
      RI(ST) {}

static bool isUncondBranchOpcode(unsigned Opc) { return Opc == TriCore::J32; }

static bool isCondBranchOpcode(unsigned Opc) {
  switch (Opc) {
  case TriCore::JEQ32_rr:
  case TriCore::JNE32_rr:
  case TriCore::JLT32_rr:
  case TriCore::JGE32_rr:
  case TriCore::JLTU32_rr:
  case TriCore::JGEU32_rr:
    return true;
  default:
    return false;
  }
}

void TriCoreInstrInfo::copyPhysReg(MachineBasicBlock &MBB,
                                   MachineBasicBlock::iterator I,
                                   const DebugLoc &DL, Register DestReg,
                                   Register SrcReg, bool KillSrc,
                                   bool RenamableDest,
                                   bool RenamableSrc) const {
  if (TriCore::DataRegsRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV16_rr), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  if (TriCore::ExtRegsRegClass.contains(DestReg, SrcReg)) {
    Register DestLo = RI.getSubReg(DestReg, TriCore::subreg_even);
    Register DestHi = RI.getSubReg(DestReg, TriCore::subreg_odd);
    Register SrcLo = RI.getSubReg(SrcReg, TriCore::subreg_even);
    Register SrcHi = RI.getSubReg(SrcReg, TriCore::subreg_odd);
    BuildMI(MBB, I, DL, get(TriCore::MOV16_rr), DestLo)
        .addReg(SrcLo, getKillRegState(KillSrc));
    BuildMI(MBB, I, DL, get(TriCore::MOV16_rr), DestHi)
        .addReg(SrcHi, getKillRegState(KillSrc));
    return;
  }
  if (TriCore::AddrRegsRegClass.contains(DestReg, SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV_AA16), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  if (TriCore::AddrRegsRegClass.contains(DestReg) &&
      TriCore::DataRegsRegClass.contains(SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV_A32_rd), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  if (TriCore::DataRegsRegClass.contains(DestReg) &&
      TriCore::AddrRegsRegClass.contains(SrcReg)) {
    BuildMI(MBB, I, DL, get(TriCore::MOV_D32_ra), DestReg)
        .addReg(SrcReg, getKillRegState(KillSrc));
    return;
  }
  llvm_unreachable("Unsupported register copy in TriCoreInstrInfo");
}

void TriCoreInstrInfo::storeRegToStackSlot(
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

  if (TriCore::DataRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::ST32_w))
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addReg(SrcReg, getKillRegState(IsKill))
        .addMemOperand(MMO);
    return;
  }
  if (TriCore::AddrRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::ST32_a))
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addReg(SrcReg, getKillRegState(IsKill))
        .addMemOperand(MMO);
    return;
  }
  if (TriCore::ExtRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::ST_EXT_PSEUDO))
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addReg(SrcReg, getKillRegState(IsKill))
        .addMemOperand(MMO);
    return;
  }
  llvm_unreachable("Unsupported register class in storeRegToStackSlot");
}

void TriCoreInstrInfo::loadRegFromStackSlot(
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

  if (TriCore::DataRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::LD32_w), DestReg)
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addMemOperand(MMO);
    return;
  }
  if (TriCore::AddrRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::LD32_a), DestReg)
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addMemOperand(MMO);
    return;
  }
  if (TriCore::ExtRegsRegClass.hasSubClassEq(RC)) {
    BuildMI(MBB, I, DL, get(TriCore::LD_EXT_PSEUDO), DestReg)
        .addFrameIndex(FrameIndex)
        .addImm(0)
        .addMemOperand(MMO);
    return;
  }
  llvm_unreachable("Unsupported register class in loadRegFromStackSlot");
}

bool TriCoreInstrInfo::analyzeBranch(MachineBasicBlock &MBB,
                                     MachineBasicBlock *&TBB,
                                     MachineBasicBlock *&FBB,
                                     SmallVectorImpl<MachineOperand> &Cond,
                                     bool AllowModify) const {
  TBB = FBB = nullptr;
  MachineBasicBlock::iterator I = MBB.end();
  while (I != MBB.begin()) {
    --I;
    if (I->isDebugInstr())
      continue;
    if (!I->isTerminator())
      break;

    unsigned Opc = I->getOpcode();
    if (isUncondBranchOpcode(Opc)) {
      if (!AllowModify && TBB)
        return true;
      TBB = I->getOperand(0).getMBB();
      Cond.clear();
      FBB = nullptr;
      continue;
    }
    if (isCondBranchOpcode(Opc)) {
      if (!Cond.empty())
        return true;
      FBB = TBB;
      TBB = I->getOperand(2).getMBB();
      Cond.push_back(MachineOperand::CreateImm(Opc));
      Cond.push_back(I->getOperand(0));
      Cond.push_back(I->getOperand(1));
      continue;
    }
    return true;
  }
  return false;
}

unsigned TriCoreInstrInfo::insertBranch(MachineBasicBlock &MBB,
                                        MachineBasicBlock *TBB,
                                        MachineBasicBlock *FBB,
                                        ArrayRef<MachineOperand> Cond,
                                        const DebugLoc &DL,
                                        int *BytesAdded) const {
  assert(TBB && "insertBranch requires a target basic block");
  unsigned Count = 0;
  int Bytes = 0;

  if (Cond.empty()) {
    BuildMI(&MBB, DL, get(TriCore::J32)).addMBB(TBB);
    Count = 1;
    Bytes = 4;
  } else {
    unsigned Opc = static_cast<unsigned>(Cond[0].getImm());
    BuildMI(&MBB, DL, get(Opc))
        .addReg(Cond[1].getReg())
        .addReg(Cond[2].getReg())
        .addMBB(TBB);
    Count = 1;
    Bytes = 4;
    if (FBB) {
      BuildMI(&MBB, DL, get(TriCore::J32)).addMBB(FBB);
      Count = 2;
      Bytes = 8;
    }
  }
  if (BytesAdded)
    *BytesAdded = Bytes;
  return Count;
}

unsigned TriCoreInstrInfo::removeBranch(MachineBasicBlock &MBB,
                                        int *BytesRemoved) const {
  unsigned Removed = 0;
  int Bytes = 0;
  MachineBasicBlock::iterator I = MBB.end();
  while (I != MBB.begin()) {
    --I;
    if (I->isDebugInstr())
      continue;
    unsigned Opc = I->getOpcode();
    if (!isUncondBranchOpcode(Opc) && !isCondBranchOpcode(Opc))
      break;
    Bytes += 4;
    I = MBB.erase(I);
    ++Removed;
  }
  if (BytesRemoved)
    *BytesRemoved = Bytes;
  return Removed;
}

bool TriCoreInstrInfo::expandPostRAPseudo(MachineInstr &MI) const {
  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();

  if (MI.getOpcode() == TriCore::ST_EXT_PSEUDO) {
    Register Base = MI.getOperand(0).getReg();
    int64_t Off = MI.getOperand(1).getImm();
    Register Src = MI.getOperand(2).getReg();
    Register Lo = RI.getSubReg(Src, TriCore::subreg_even);
    Register Hi = RI.getSubReg(Src, TriCore::subreg_odd);
    if (!isInt<10>(Off + 4)) {
      BuildMI(MBB, MI, DL, get(TriCore::LEA32), TriCore::A3)
          .addReg(Base)
          .addImm(Off);
      Base = TriCore::A3;
      Off = 0;
    }
    BuildMI(MBB, MI, DL, get(TriCore::ST32_w))
        .addReg(Base)
        .addImm(Off)
        .addReg(Lo);
    BuildMI(MBB, MI, DL, get(TriCore::ST32_w))
        .addReg(Base)
        .addImm(Off + 4)
        .addReg(Hi);
    MI.eraseFromParent();
    return true;
  }

  if (MI.getOpcode() == TriCore::LD_EXT_PSEUDO) {
    Register Dest = MI.getOperand(0).getReg();
    Register Base = MI.getOperand(1).getReg();
    int64_t Off = MI.getOperand(2).getImm();
    Register Lo = RI.getSubReg(Dest, TriCore::subreg_even);
    Register Hi = RI.getSubReg(Dest, TriCore::subreg_odd);
    if (!isInt<10>(Off + 4)) {
      BuildMI(MBB, MI, DL, get(TriCore::LEA32), TriCore::A3)
          .addReg(Base)
          .addImm(Off);
      Base = TriCore::A3;
      Off = 0;
    }
    BuildMI(MBB, MI, DL, get(TriCore::LD32_w), Lo).addReg(Base).addImm(Off);
    BuildMI(MBB, MI, DL, get(TriCore::LD32_w), Hi).addReg(Base).addImm(Off + 4);
    MI.eraseFromParent();
    return true;
  }

  if (MI.getOpcode() != TriCore::CALLI32_d)
    return false;

  Register TargetReg = MI.getOperand(0).getReg();
  bool KillTarget = MI.getOperand(0).isKill();

  BuildMI(MBB, MI, DL, get(TriCore::MOV_A32_rd), TriCore::A3)
      .addReg(TargetReg, getKillRegState(KillTarget));

  MachineInstrBuilder CallMIB =
      BuildMI(MBB, MI, DL, get(TriCore::CALLI32_a)).addReg(TriCore::A3);
  for (unsigned i = 1, e = MI.getNumOperands(); i != e; ++i)
    CallMIB.add(MI.getOperand(i));

  MI.eraseFromParent();
  return true;
}
