//===-- TriCoreInstrInfo.cpp - TriCore Instruction Information ------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreInstrInfo.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineMemOperand.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Target/TargetMachine.h"

using namespace llvm;

#define GET_INSTRINFO_CTOR_DTOR
#include "TriCoreGenInstrInfo.inc"

void TriCoreInstrInfo::anchor() {}

TriCoreInstrInfo::TriCoreInstrInfo(const TriCoreSubtarget &ST)
    : TriCoreGenInstrInfo(ST, RI, TriCore::ADJCALLSTACKDOWN,
                          TriCore::ADJCALLSTACKUP),
      RI(ST) {}

static bool isUncondBranchOpcode(unsigned Opc) {
  return Opc == TriCore::J32 || Opc == TriCore::J16;
}

static bool isCondBranchOpcode(unsigned Opc) {
  switch (Opc) {
  case TriCore::JEQ32_rr:
  case TriCore::JNE32_rr:
  case TriCore::JLT32_rr:
  case TriCore::JGE32_rr:
  case TriCore::JLTU32_rr:
  case TriCore::JGEU32_rr:
  case TriCore::JEQ32_ri:
  case TriCore::JNE32_ri:
  case TriCore::JLT32_ri:
  case TriCore::JGE32_ri:
  case TriCore::JLTU32_ri:
  case TriCore::JGEU32_ri:
  case TriCore::JZT32:
  case TriCore::JNZT32:
  case TriCore::JZT16_d15:
  case TriCore::JNZT16_d15:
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
    BuildMI(MBB, I, DL, get(TriCore::MOV_A16_rd), DestReg)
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
    BuildMI(MBB, I, DL, get(TriCore::ST32_d))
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
    BuildMI(MBB, I, DL, get(TriCore::LD32_d), DestReg)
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
      if (Opc == TriCore::JZT16_d15 || Opc == TriCore::JNZT16_d15) {
        TBB = I->getOperand(1).getMBB();
        Cond.push_back(MachineOperand::CreateImm(Opc));
        Cond.push_back(I->getOperand(0));
      } else {
        TBB = I->getOperand(2).getMBB();
        Cond.push_back(MachineOperand::CreateImm(Opc));
        Cond.push_back(I->getOperand(0));
        Cond.push_back(I->getOperand(1));
      }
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
    if (Opc == TriCore::JZT16_d15 || Opc == TriCore::JNZT16_d15) {
      BuildMI(&MBB, DL, get(Opc)).addImm(Cond[1].getImm()).addMBB(TBB);
      Count = 1;
      Bytes = 2;
    } else {
      MachineInstrBuilder MIB =
          BuildMI(&MBB, DL, get(Opc)).addReg(Cond[1].getReg());
      if (Cond[2].isReg())
        MIB.addReg(Cond[2].getReg());
      else
        MIB.addImm(Cond[2].getImm());
      MIB.addMBB(TBB);
      Count = 1;
      Bytes = 4;
    }
    if (FBB) {
      BuildMI(&MBB, DL, get(TriCore::J32)).addMBB(FBB);
      Count = 2;
      Bytes += 4;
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
    Bytes += getInstSizeInBytes(*I);
    I = MBB.erase(I);
    ++Removed;
  }
  if (BytesRemoved)
    *BytesRemoved = Bytes;
  return Removed;
}

bool TriCoreInstrInfo::reverseBranchCondition(
    SmallVectorImpl<MachineOperand> &Cond) const {
  if (Cond.size() == 2) {
    unsigned Opc = static_cast<unsigned>(Cond[0].getImm());
    if (Opc == TriCore::JZT16_d15) {
      Cond[0].setImm(TriCore::JNZT16_d15);
      return false;
    }
    if (Opc == TriCore::JNZT16_d15) {
      Cond[0].setImm(TriCore::JZT16_d15);
      return false;
    }
    return true;
  }
  if (Cond.size() != 3)
    return true;
  unsigned Opc = static_cast<unsigned>(Cond[0].getImm());
  unsigned InvOpc = 0;
  switch (Opc) {
  case TriCore::JEQ32_rr:
    InvOpc = TriCore::JNE32_rr;
    break;
  case TriCore::JNE32_rr:
    InvOpc = TriCore::JEQ32_rr;
    break;
  case TriCore::JLT32_rr:
    InvOpc = TriCore::JGE32_rr;
    break;
  case TriCore::JGE32_rr:
    InvOpc = TriCore::JLT32_rr;
    break;
  case TriCore::JLTU32_rr:
    InvOpc = TriCore::JGEU32_rr;
    break;
  case TriCore::JGEU32_rr:
    InvOpc = TriCore::JLTU32_rr;
    break;
  case TriCore::JEQ32_ri:
    InvOpc = TriCore::JNE32_ri;
    break;
  case TriCore::JNE32_ri:
    InvOpc = TriCore::JEQ32_ri;
    break;
  case TriCore::JLT32_ri:
    InvOpc = TriCore::JGE32_ri;
    break;
  case TriCore::JGE32_ri:
    InvOpc = TriCore::JLT32_ri;
    break;
  case TriCore::JLTU32_ri:
    InvOpc = TriCore::JGEU32_ri;
    break;
  case TriCore::JGEU32_ri:
    InvOpc = TriCore::JLTU32_ri;
    break;
  case TriCore::JZT32:
    InvOpc = TriCore::JNZT32;
    break;
  case TriCore::JNZT32:
    InvOpc = TriCore::JZT32;
    break;
  default:
    return true;
  }
  Cond[0].setImm(InvOpc);
  return false;
}

unsigned TriCoreInstrInfo::getInstSizeInBytes(const MachineInstr &MI) const {
  if (MI.isMetaInstruction())
    return 0;
  unsigned Opc = MI.getOpcode();
  if (Opc == TargetOpcode::INLINEASM || Opc == TargetOpcode::INLINEASM_BR) {
    const MachineFunction *MF = MI.getParent()->getParent();
    const TargetMachine &TM = MF->getTarget();
    return getInlineAsmLength(MI.getOperand(0).getSymbolName(),
                              *TM.getMCAsmInfo(), &MF->getSubtarget());
  }
  if (Opc == TriCore::CALLI32_d)
    return 8;
  return MI.getDesc().getSize();
}

MachineBasicBlock *
TriCoreInstrInfo::getBranchDestBlock(const MachineInstr &MI) const {
  switch (MI.getOpcode()) {
  case TriCore::J16:
  case TriCore::J32:
  case TriCore::LOOPU32:
    return MI.getOperand(0).getMBB();
  case TriCore::JZ16_d:
  case TriCore::JNZ16_d:
  case TriCore::JZT16_d15:
  case TriCore::JNZT16_d15:
    return MI.getOperand(1).getMBB();
  case TriCore::JZ16_d15:
  case TriCore::JNZ16_d15:
    return MI.getOperand(0).getMBB();
  case TriCore::LOOP16:
  case TriCore::LOOP32:
    return MI.getOperand(1).getMBB();
  case TriCore::JEQ32_rr:
  case TriCore::JNE32_rr:
  case TriCore::JLT32_rr:
  case TriCore::JGE32_rr:
  case TriCore::JLTU32_rr:
  case TriCore::JGEU32_rr:
  case TriCore::JEQ32_ri:
  case TriCore::JNE32_ri:
  case TriCore::JLT32_ri:
  case TriCore::JGE32_ri:
  case TriCore::JLTU32_ri:
  case TriCore::JGEU32_ri:
  case TriCore::JZT32:
  case TriCore::JNZT32:
    return MI.getOperand(2).getMBB();
  default:
    llvm_unreachable("Unexpected branch instruction in getBranchDestBlock");
  }
}

bool TriCoreInstrInfo::isBranchOffsetInRange(unsigned BranchOpc,
                                             int64_t BrOffset) const {
  switch (BranchOpc) {
  case TriCore::JEQ32_rr:
  case TriCore::JNE32_rr:
  case TriCore::JLT32_rr:
  case TriCore::JGE32_rr:
  case TriCore::JLTU32_rr:
  case TriCore::JGEU32_rr:
  case TriCore::JEQ32_ri:
  case TriCore::JNE32_ri:
  case TriCore::JLT32_ri:
  case TriCore::JGE32_ri:
  case TriCore::JLTU32_ri:
  case TriCore::JGEU32_ri:
  case TriCore::JZ16_d:
  case TriCore::JNZ16_d:
  case TriCore::JZ16_d15:
  case TriCore::JNZ16_d15:
  case TriCore::JZT32:
  case TriCore::JNZT32:
  case TriCore::JZT16_d15:
  case TriCore::JNZT16_d15:
  case TriCore::LOOP16:
  case TriCore::LOOP32:
  case TriCore::LOOPU32:
    // 15-bit signed halfword displacement: [-32768, +32766], keep margin.
    // LOOP16/JZ16*/JNZ16* relax to 32-bit in TriCoreAsmBackend.
    return BrOffset >= -32760 && BrOffset <= 32760;
  case TriCore::J16:
  case TriCore::J32:
    // 24-bit signed halfword displacement: [-16777216, +16777214], keep margin.
    // J16 relaxes to J32 in TriCoreAsmBackend when out of [-256, +254].
    return BrOffset >= -16777200 && BrOffset <= 16777200;
  default:
    llvm_unreachable("Unexpected branch opcode in isBranchOffsetInRange");
  }
}

void TriCoreInstrInfo::insertIndirectBranch(MachineBasicBlock &MBB,
                                            MachineBasicBlock &NewDestBB,
                                            MachineBasicBlock &RestoreBB,
                                            const DebugLoc &DL,
                                            int64_t BrOffset,
                                            RegScavenger *RS) const {
  assert(RestoreBB.empty() && "RestoreBB not supported on TriCore");
  // Use reserved scratch register A3: movh.a a3, hi:bb; lea a3, [a3]lo:bb; ji a3
  BuildMI(&MBB, DL, get(TriCore::MOVH_A32_sym), TriCore::A3).addMBB(&NewDestBB);
  BuildMI(&MBB, DL, get(TriCore::LEA32_bol_lo), TriCore::A3)
      .addReg(TriCore::A3)
      .addMBB(&NewDestBB);
  BuildMI(&MBB, DL, get(TriCore::JI16_a)).addReg(TriCore::A3);
}

bool TriCoreInstrInfo::expandPostRAPseudo(MachineInstr &MI) const {
  MachineBasicBlock &MBB = *MI.getParent();
  DebugLoc DL = MI.getDebugLoc();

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

bool TriCoreInstrInfo::isTailCall(const MachineInstr &MI) const {
  unsigned Opc = MI.getOpcode();
  return Opc == TriCore::TAIL_CALL32 || Opc == TriCore::TAIL_CALLI32_d;
}

bool TriCoreInstrInfo::isSchedulingBoundary(const MachineInstr &MI,
                                            const MachineBasicBlock *MBB,
                                            const MachineFunction &MF) const {
  switch (MI.getOpcode()) {
  case TriCore::SVLCX32:
  case TriCore::RSLCX32:
  case TriCore::DSYNC:
  case TriCore::ISYNC:
  case TriCore::LSYNC32:
    return true;
  default:
    return TargetInstrInfo::isSchedulingBoundary(MI, MBB, MF);
  }
}
