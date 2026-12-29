//===-- TriCoreLoopOptPass.cpp - Post-RA Hardware Loop & Post-Inc Pass ----===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Conservative post-RA pass targeting single-block counted inner loops:
//   Pass A: Promote indexed/pointer-IV loads and stores to 16-bit post-inc
//           forms (`ld.*/st.* [aN+]`), eliminating address materialization.
//   Pass B: Lower dead induction variables to TriCore hardware `loop aN, MBB`
//           for both full 32-bit constant trip counts and runtime-counted
//           unit-step down-counting / up-counting loops (with optional small
//           constant offsets fitting simm16).
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCore.h"
#include "TriCoreInstrInfo.h"
#include "TriCoreMachineFunctionInfo.h"
#include "TriCoreRegisterInfo.h"
#include "TriCoreSubtarget.h"
#include "llvm/ADT/SmallPtrSet.h"
#include "llvm/ADT/SmallSet.h"
#include "llvm/ADT/SmallVector.h"
#include "llvm/CodeGen/LivePhysRegs.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineFunctionPass.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/TargetRegisterInfo.h"
#include "llvm/Support/MathExtras.h"
#include <optional>

using namespace llvm;

#define DEBUG_TYPE "tricore-loop-opt"
#define PASS_NAME "TriCore Hardware Loop and Post-Increment Optimization"

namespace {

static const MCPhysReg AllocatableAddrOrder[] = {
    TriCore::A4,  TriCore::A5,  TriCore::A6,  TriCore::A7,  TriCore::A2,
    TriCore::A12, TriCore::A13, TriCore::A14, TriCore::A15,
};

struct LoadStoreInfo {
  bool IsLoad = false;
  unsigned PostIncOpc = 0;
  unsigned Width = 0;
};

static std::optional<LoadStoreInfo> getPostIncInfo(unsigned Opc) {
  switch (Opc) {
  case TriCore::LD32_w:
  case TriCore::LD32_w_bol:
    return LoadStoreInfo{true, TriCore::LD16_w_postinc, 4};
  case TriCore::LD32_h:
  case TriCore::LD32_h_bol:
    return LoadStoreInfo{true, TriCore::LD16_h_postinc, 2};
  case TriCore::LD32_bu:
  case TriCore::LD32_bu_bol:
    return LoadStoreInfo{true, TriCore::LD16_bu_postinc, 1};
  case TriCore::ST32_w:
  case TriCore::ST32_w_bol:
    return LoadStoreInfo{false, TriCore::ST16_w_postinc, 4};
  case TriCore::ST32_h:
  case TriCore::ST32_h_bol:
    return LoadStoreInfo{false, TriCore::ST16_h_postinc, 2};
  case TriCore::ST32_b:
  case TriCore::ST32_b_bol:
    return LoadStoreInfo{false, TriCore::ST16_b_postinc, 1};
  default:
    return std::nullopt;
  }
}

static bool isZeroDispMem(const MachineInstr &MI, const LoadStoreInfo &Info) {
  if (MI.hasOrderedMemoryRef())
    return false;
  unsigned OffIdx = Info.IsLoad ? 2 : 1;
  return MI.getOperand(OffIdx).isImm() && MI.getOperand(OffIdx).getImm() == 0;
}

static Register getMemBaseReg(const MachineInstr &MI,
                              const LoadStoreInfo &Info) {
  unsigned BaseIdx = Info.IsLoad ? 1 : 0;
  return MI.getOperand(BaseIdx).getReg();
}

static bool isRegReadBeforeDef(const MachineInstr *Start,
                               const MachineBasicBlock &MBB, Register Reg,
                               const TargetRegisterInfo *TRI,
                               const LivePhysRegs &LiveOut) {
  for (MachineBasicBlock::const_iterator It = std::next(Start->getIterator()),
                                         E = MBB.end();
       It != E; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(Reg, TRI))
      return true;
    if (It->modifiesRegister(Reg, TRI))
      return false;
  }
  return LiveOut.contains(Reg);
}

static std::optional<int64_t>
findReachingConst(MachineBasicBlock &StartBB,
                  MachineBasicBlock::iterator StartBefore, Register Reg,
                  const TargetRegisterInfo *TRI) {
  struct WorkItem {
    MachineBasicBlock *BB;
    MachineBasicBlock::iterator Before;
  };
  SmallVector<WorkItem, 8> Worklist;
  SmallPtrSet<const MachineBasicBlock *, 16> Visited;
  Worklist.push_back({&StartBB, StartBefore});
  Visited.insert(&StartBB);

  std::optional<int64_t> Found;
  auto extractConst = [&](MachineBasicBlock &BB,
                          MachineBasicBlock::iterator Before)
      -> std::pair<bool, std::optional<int64_t>> {
    Register Cur = Reg;
    int64_t Addend = 0;
    unsigned Steps = 0;
    auto It = Before;
    while (It != BB.begin() && Steps < 16) {
      --It;
      if (It->isDebugInstr())
        continue;
      if (!It->modifiesRegister(Cur, TRI))
        continue;
      unsigned Opc = It->getOpcode();
      if (It->getNumOperands() >= 2 && It->getOperand(0).isReg() &&
          It->getOperand(0).getReg() == Cur) {
        if ((Opc == TriCore::MOV32_ri || Opc == TriCore::MOV16_ri) &&
            It->getOperand(1).isImm()) {
          uint32_t Val = static_cast<uint32_t>(It->getOperand(1).getImm()) +
                         static_cast<uint32_t>(Addend);
          return {true, static_cast<int32_t>(Val)};
        }
        if (Opc == TriCore::MOVH32_ri && It->getOperand(1).isImm()) {
          uint32_t Hi =
              (static_cast<uint32_t>(It->getOperand(1).getImm()) & 0xFFFFu)
              << 16;
          uint32_t Val = Hi + static_cast<uint32_t>(Addend);
          return {true, static_cast<int32_t>(Val)};
        }
        if (Opc == TriCore::MOV16_rr && It->getOperand(1).isReg()) {
          Cur = It->getOperand(1).getReg();
          ++Steps;
          continue;
        }
        if ((Opc == TriCore::ADDI32_ri || Opc == TriCore::ADD16_ri) &&
            It->getNumOperands() >= 3 && It->getOperand(1).isReg() &&
            It->getOperand(2).isImm()) {
          Addend += It->getOperand(2).getImm();
          Cur = It->getOperand(1).getReg();
          ++Steps;
          continue;
        }
      }
      if (Opc == TriCore::MOV16_d15_u8 && Cur == TriCore::D15 &&
          It->getOperand(0).isImm()) {
        uint32_t Val = static_cast<uint32_t>(It->getOperand(0).getImm()) +
                       static_cast<uint32_t>(Addend);
        return {true, static_cast<int32_t>(Val)};
      }
      return {true, std::nullopt};
    }
    if (Cur != Reg || Addend != 0)
      return {true, std::nullopt};
    return {false, std::nullopt};
  };

  while (!Worklist.empty()) {
    WorkItem W = Worklist.pop_back_val();
    auto [HasDef, Val] = extractConst(*W.BB, W.Before);
    if (HasDef) {
      if (!Val)
        return std::nullopt;
      if (!Found)
        Found = *Val;
      else if (*Found != *Val)
        return std::nullopt;
      continue;
    }
    if (W.BB->pred_empty())
      return std::nullopt;
    for (MachineBasicBlock *Pred : W.BB->predecessors()) {
      if (!Visited.insert(Pred).second)
        continue;
      if (Visited.size() > 16)
        return std::nullopt;
      Worklist.push_back({Pred, Pred->end()});
    }
  }
  return Found;
}

static MachineInstr *findDefInPreheader(MachineBasicBlock &Pred,
                                        MachineBasicBlock::iterator Before,
                                        Register Reg,
                                        const TargetRegisterInfo *TRI) {
  auto It = Before;
  while (It != Pred.begin()) {
    --It;
    if (It->isDebugInstr())
      continue;
    if (It->modifiesRegister(Reg, TRI))
      return &*It;
  }
  return nullptr;
}

static bool isReadAfterInBB(const MachineInstr *DefMI,
                            const MachineBasicBlock &MBB, Register Reg,
                            const TargetRegisterInfo *TRI) {
  for (MachineBasicBlock::const_iterator It = std::next(DefMI->getIterator()),
                                         E = MBB.end();
       It != E; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(Reg, TRI))
      return true;
    if (It->modifiesRegister(Reg, TRI))
      return false;
  }
  return false;
}

static bool isModifiedInMBB(const MachineBasicBlock &MBB, Register Reg,
                            const TargetRegisterInfo *TRI) {
  for (const MachineInstr &MI : MBB) {
    if (!MI.isDebugInstr() && MI.modifiesRegister(Reg, TRI))
      return true;
  }
  return false;
}

static bool isUsedOrDefInMBB(const MachineBasicBlock &MBB, Register Reg,
                             const TargetRegisterInfo *TRI) {
  for (const MachineInstr &MI : MBB) {
    if (MI.isDebugInstr())
      continue;
    if (MI.readsRegister(Reg, TRI) || MI.modifiesRegister(Reg, TRI))
      return true;
  }
  return false;
}

static std::optional<int64_t> getIVIncrement(const MachineInstr &MI,
                                             Register Reg) {
  unsigned Opc = MI.getOpcode();
  if ((Opc == TriCore::ADDI32_ri || Opc == TriCore::ADD16_ri) &&
      MI.getOperand(0).isReg() && MI.getOperand(0).getReg() == Reg &&
      MI.getOperand(1).isReg() && MI.getOperand(1).getReg() == Reg &&
      MI.getOperand(2).isImm())
    return MI.getOperand(2).getImm();
  return std::nullopt;
}

static MachineInstr *findUniqueInc(MachineBasicBlock &MBB, Register Reg,
                                   int64_t &Step,
                                   const TargetRegisterInfo *TRI) {
  MachineInstr *IncMI = nullptr;
  for (MachineInstr &MI : MBB) {
    if (MI.isDebugInstr())
      continue;
    if (MI.modifiesRegister(Reg, TRI)) {
      if (IncMI)
        return nullptr;
      auto Inc = getIVIncrement(MI, Reg);
      if (!Inc || *Inc == 0)
        return nullptr;
      IncMI = &MI;
      Step = *Inc;
    }
  }
  return IncMI;
}

static bool isRegOnlyUsedBy(const MachineBasicBlock &MBB, Register Reg,
                            const SmallPtrSetImpl<const MachineInstr *> &Allow,
                            const TargetRegisterInfo *TRI) {
  for (const MachineInstr &MI : MBB) {
    if (MI.isDebugInstr())
      continue;
    if (Allow.count(&MI))
      continue;
    if (MI.readsRegister(Reg, TRI))
      return false;
  }
  return true;
}

static bool isUsedOrDefInRange(MachineBasicBlock::const_iterator Begin,
                               MachineBasicBlock::const_iterator End,
                               Register Reg, const TargetRegisterInfo *TRI) {
  for (auto It = Begin; It != End; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(Reg, TRI) || It->modifiesRegister(Reg, TRI))
      return true;
  }
  return false;
}

static bool isModifiedInRange(MachineBasicBlock::const_iterator Begin,
                              MachineBasicBlock::const_iterator End,
                              Register Reg, const TargetRegisterInfo *TRI) {
  for (auto It = Begin; It != End; ++It) {
    if (!It->isDebugInstr() && It->modifiesRegister(Reg, TRI))
      return true;
  }
  return false;
}

static void emitInitLoopReg(MachineBasicBlock &Preheader,
                            MachineBasicBlock::iterator InsertPos,
                            const DebugLoc &DL, const TriCoreInstrInfo *TII,
                            Register AReg, uint32_t Val) {
  if (Val <= 15) {
    BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOV_A16_ri), AReg)
        .addImm(Val);
    return;
  }
  int32_t SVal = static_cast<int32_t>(Val);
  if (isInt<16>(SVal)) {
    BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOV_A16_ri), AReg)
        .addImm(0);
    if (isInt<4>(SVal)) {
      BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::ADD_A16_ri), AReg)
          .addReg(AReg)
          .addImm(SVal);
    } else {
      unsigned LeaOpc = isInt<10>(SVal) ? TriCore::LEA32 : TriCore::LEA32_bol;
      BuildMI(Preheader, InsertPos, DL, TII->get(LeaOpc), AReg)
          .addReg(AReg)
          .addImm(SVal);
    }
    return;
  }
  int32_t Hi = static_cast<int16_t>(((Val + 0x8000u) >> 16) & 0xFFFFu);
  int32_t Lo = static_cast<int16_t>(Val & 0xFFFFu);
  BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOVH_A32_ri), AReg)
      .addImm(Hi);
  if (Lo != 0) {
    if (isInt<4>(Lo)) {
      BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::ADD_A16_ri), AReg)
          .addReg(AReg)
          .addImm(Lo);
    } else {
      unsigned LeaOpc = isInt<10>(Lo) ? TriCore::LEA32 : TriCore::LEA32_bol;
      BuildMI(Preheader, InsertPos, DL, TII->get(LeaOpc), AReg)
          .addReg(AReg)
          .addImm(Lo);
    }
  }
}

static void emitInitLoopRegFromDataReg(MachineBasicBlock &Preheader,
                                       MachineBasicBlock::iterator InsertPos,
                                       const DebugLoc &DL,
                                       const TriCoreInstrInfo *TII,
                                       Register AReg, Register SrcReg,
                                       int64_t Adj) {
  BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOV_A16_rd), AReg)
      .addReg(SrcReg);
  if (Adj == 0)
    return;
  if (isInt<4>(Adj)) {
    BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::ADD_A16_ri), AReg)
        .addReg(AReg)
        .addImm(Adj);
    return;
  }
  unsigned LeaOpc = isInt<10>(Adj) ? TriCore::LEA32 : TriCore::LEA32_bol;
  BuildMI(Preheader, InsertPos, DL, TII->get(LeaOpc), AReg)
      .addReg(AReg)
      .addImm(Adj);
}

static void emitInitPtrReg(MachineBasicBlock &Preheader,
                           MachineBasicBlock::iterator InsertPos,
                           const DebugLoc &DL, const TriCoreInstrInfo *TII,
                           Register AReg, Register BaseReg, bool BaseIsAddr,
                           int64_t InitByteOff) {
  if (BaseIsAddr) {
    BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOV_AA16), AReg)
        .addReg(BaseReg);
  } else {
    BuildMI(Preheader, InsertPos, DL, TII->get(TriCore::MOV_A16_rd), AReg)
        .addReg(BaseReg);
  }
  if (InitByteOff != 0) {
    unsigned LeaOpc =
        isInt<10>(InitByteOff) ? TriCore::LEA32 : TriCore::LEA32_bol;
    BuildMI(Preheader, InsertPos, DL, TII->get(LeaOpc), AReg)
        .addReg(AReg)
        .addImm(InitByteOff);
  }
}

class TriCoreLoopOptPass : public MachineFunctionPass {
public:
  static char ID;
  TriCoreLoopOptPass() : MachineFunctionPass(ID) {}

  StringRef getPassName() const override { return PASS_NAME; }

  bool runOnMachineFunction(MachineFunction &MF) override {
    const TriCoreSubtarget &ST = MF.getSubtarget<TriCoreSubtarget>();
    const TriCoreInstrInfo *TII = ST.getInstrInfo();
    const TargetRegisterInfo *TRI = ST.getRegisterInfo();
    bool Changed = false;

    for (MachineBasicBlock &MBB : MF) {
      if (optimizeLoop(MF, MBB, TII, TRI))
        Changed = true;
    }
    return Changed;
  }

private:
  Register pickFreeAddrReg(MachineFunction &MF, const MachineBasicBlock &MBB,
                           const MachineBasicBlock &Preheader,
                           MachineBasicBlock::const_iterator PreInsert,
                           const LivePhysRegs &LiveOut,
                           const LivePhysRegs &LivePreSuccs,
                           const SmallSet<Register, 4> &Claimed,
                           const TargetRegisterInfo *TRI) const {
    bool RestrictToUpperContext = false;
    if (MF.getFunction().hasFnAttribute("interrupt")) {
      const auto *TMFI = MF.getInfo<TriCoreMachineFunctionInfo>();
      RestrictToUpperContext = !TMFI->getNeedsLowerContextSave().value_or(true);
    }
    for (MCPhysReg R : AllocatableAddrOrder) {
      if (RestrictToUpperContext && R != TriCore::A12 && R != TriCore::A13 &&
          R != TriCore::A14 && R != TriCore::A15)
        continue;
      if (MF.getRegInfo().isReserved(R))
        continue;
      if (Claimed.count(R))
        continue;
      if (LiveOut.contains(R) || LivePreSuccs.contains(R))
        continue;
      if (isUsedOrDefInRange(PreInsert, Preheader.end(), R, TRI))
        continue;
      if (isUsedOrDefInMBB(MBB, R, TRI))
        continue;
      return R;
    }
    return Register();
  }

  bool optimizeLoop(MachineFunction &MF, MachineBasicBlock &MBB,
                    const TriCoreInstrInfo *TII,
                    const TargetRegisterInfo *TRI) const {
    if (MBB.pred_size() != 2 || MBB.succ_size() != 2)
      return false;

    MachineBasicBlock *Preheader = nullptr;
    bool SelfLoop = false;
    for (MachineBasicBlock *Pred : MBB.predecessors()) {
      if (Pred == &MBB)
        SelfLoop = true;
      else
        Preheader = Pred;
    }
    if (!SelfLoop || !Preheader)
      return false;

    MachineBasicBlock *ExitBB = nullptr;
    for (MachineBasicBlock *Succ : MBB.successors()) {
      if (Succ != &MBB)
        ExitBB = Succ;
    }
    if (!ExitBB || ExitBB == &MBB)
      return false;

    // Must have no calls, inline asm, EH labels, or unexpected terminators.
    MachineInstr *LatchMI = nullptr;
    for (MachineInstr &MI : MBB) {
      if (MI.isDebugInstr())
        continue;
      if (MI.isCall() || MI.isInlineAsm() || MI.isEHLabel() || MI.isReturn())
        return false;
      if (MI.isTerminator()) {
        if (LatchMI)
          return false;
        LatchMI = &MI;
      }
    }
    if (!LatchMI || LatchMI != &*std::prev(MBB.end()))
      return false;

    unsigned LatchOpc = LatchMI->getOpcode();
    if (LatchOpc != TriCore::JNE32_rr && LatchOpc != TriCore::JNE32_ri)
      return false;
    if (LatchMI->getOperand(2).getMBB() != &MBB)
      return false;

    // Compute live registers at exit and across preheader successors.
    // Use addLiveInsNoPristines so hardware-CSA-saved D8..D15/A12..A15 are
    // not spuriously treated as live-out across blocks.
    LivePhysRegs LiveOut(*TRI);
    LiveOut.addLiveInsNoPristines(*ExitBB);

    LivePhysRegs LivePreSuccs(*TRI);
    for (MachineBasicBlock *Succ : Preheader->successors())
      LivePreSuccs.addLiveInsNoPristines(*Succ);

    MachineBasicBlock::iterator PreInsert = Preheader->getFirstTerminator();
    DebugLoc PreDL =
        (PreInsert != Preheader->end()) ? PreInsert->getDebugLoc() : DebugLoc();

    // Identify latch IV register and bound.
    Register Op0 = LatchMI->getOperand(0).getReg();
    Register LatchIV;
    Register BoundReg;
    std::optional<int64_t> BoundImm;

    int64_t Step = 0;
    MachineInstr *IncMI = nullptr;

    if (LatchOpc == TriCore::JNE32_ri) {
      if (!LiveOut.contains(Op0)) {
        IncMI = findUniqueInc(MBB, Op0, Step, TRI);
        if (IncMI) {
          LatchIV = Op0;
          BoundImm = LatchMI->getOperand(1).getImm();
        }
      }
    } else {
      Register Op1 = LatchMI->getOperand(1).getReg();
      int64_t Step0 = 0, Step1 = 0;
      MachineInstr *Inc0 =
          LiveOut.contains(Op0) ? nullptr : findUniqueInc(MBB, Op0, Step0, TRI);
      MachineInstr *Inc1 =
          LiveOut.contains(Op1) ? nullptr : findUniqueInc(MBB, Op1, Step1, TRI);
      if (Inc0 && !Inc1 && !isModifiedInMBB(MBB, Op1, TRI)) {
        LatchIV = Op0;
        BoundReg = Op1;
        IncMI = Inc0;
        Step = Step0;
      } else if (Inc1 && !Inc0 && !isModifiedInMBB(MBB, Op0, TRI)) {
        LatchIV = Op1;
        BoundReg = Op0;
        IncMI = Inc1;
        Step = Step1;
      }
    }

    if (!LatchIV || !IncMI)
      return false;

    bool Changed = false;
    SmallSet<Register, 4> Claimed;

    // Pass A1: Promote indexed loads/stores keyed by LatchIV.
    Changed |= promoteIndexedAccesses(MF, MBB, *Preheader, PreInsert, PreDL,
                                      LatchIV, IncMI, Step, LiveOut,
                                      LivePreSuccs, Claimed, TII, TRI);

    // Pass A2: Promote standalone pointer IVs (dead on exit, single const inc).
    Changed |= promotePointerIVs(MF, MBB, *Preheader, PreInsert, PreDL, LatchIV,
                                 LiveOut, LivePreSuccs, Claimed, TII, TRI);

    // Pass B: Lower LatchIV + JNE to hardware LOOP32 if LatchIV is now dead.
    Changed |= lowerToHardwareLoop(MF, MBB, *Preheader, PreInsert, PreDL,
                                   LatchIV, BoundReg, BoundImm, IncMI, Step,
                                   LatchMI, LiveOut, LivePreSuccs, Claimed, TII,
                                   TRI);

    return Changed;
  }

  bool promoteIndexedAccesses(
      MachineFunction &MF, MachineBasicBlock &MBB,
      MachineBasicBlock &Preheader, MachineBasicBlock::iterator PreInsert,
      const DebugLoc &PreDL, Register IdxReg, MachineInstr *IncMI, int64_t Step,
      const LivePhysRegs &LiveOut, const LivePhysRegs &LivePreSuccs,
      SmallSet<Register, 4> &Claimed, const TriCoreInstrInfo *TII,
      const TargetRegisterInfo *TRI) const {
    if (Step != 1 && Step != 2 && Step != 4)
      return false;
    auto InitValOpt = findReachingConst(Preheader, PreInsert, IdxReg, TRI);
    if (!InitValOpt)
      return false;

    struct Cand {
      MachineInstr *MovA = nullptr; // optional MOV_A{16,32}_rd
      MachineInstr *AddSc = nullptr;
      MachineInstr *Mem = nullptr;
      LoadStoreInfo Info;
      Register BaseReg;
      bool BaseIsAddr = true;
      int64_t InitByteOff = 0;
    };
    SmallVector<Cand, 4> Cands;
    SmallPtrSet<const MachineInstr *, 16> UsedMIs;

    bool SeenInc = false;
    for (auto It = MBB.begin(), E = MBB.end(); It != E; ++It) {
      if (It->isDebugInstr())
        continue;
      if (&*It == IncMI) {
        SeenInc = true;
        continue;
      }
      if (It->getOpcode() != TriCore::ADDSC_A32)
        continue;
      if (SeenInc)
        continue;
      if (!It->getOperand(2).isReg() || It->getOperand(2).getReg() != IdxReg)
        continue;
      if (!It->getOperand(3).isImm())
        continue;
      int64_t Scale = It->getOperand(3).getImm();
      if (Scale < 0 || Scale > 3)
        continue;
      int64_t Stride = Step * (1LL << Scale);
      Register TmpA = It->getOperand(0).getReg();
      Register BaseA = It->getOperand(1).getReg();

      // Scan forward to the first instruction that reads or modifies TmpA.
      MachineInstr *MemMI = nullptr;
      for (auto NextIt = std::next(It); NextIt != E; ++NextIt) {
        if (NextIt->isDebugInstr())
          continue;
        if (NextIt->readsRegister(TmpA, TRI) ||
            NextIt->modifiesRegister(TmpA, TRI)) {
          MemMI = &*NextIt;
          break;
        }
      }
      if (!MemMI)
        continue;
      auto InfoOpt = getPostIncInfo(MemMI->getOpcode());
      if (!InfoOpt || !isZeroDispMem(*MemMI, *InfoOpt))
        continue;
      if (getMemBaseReg(*MemMI, *InfoOpt) != TmpA)
        continue;
      if (Stride != static_cast<int64_t>(InfoOpt->Width))
        continue;
      if (isRegReadBeforeDef(MemMI, MBB, TmpA, TRI, LiveOut))
        continue;

      int64_t InitByteOff = (*InitValOpt) * (1LL << Scale);
      if (!isInt<16>(InitByteOff))
        continue;

      Cand C;
      C.AddSc = &*It;
      C.Mem = MemMI;
      C.Info = *InfoOpt;
      C.InitByteOff = InitByteOff;

      // Optionally fold preceding `mov.a BaseA, dBase` if dBase is invariant.
      MachineInstr *DefMI = nullptr;
      bool BaseReadBetween = false;
      for (auto PrevIt = It; PrevIt != MBB.begin();) {
        --PrevIt;
        if (PrevIt->isDebugInstr())
          continue;
        if (PrevIt->modifiesRegister(BaseA, TRI)) {
          DefMI = &*PrevIt;
          break;
        }
        if (PrevIt->readsRegister(BaseA, TRI)) {
          BaseReadBetween = true;
          break;
        }
      }
      if (!BaseReadBetween && DefMI &&
          (DefMI->getOpcode() == TriCore::MOV_A16_rd ||
           DefMI->getOpcode() == TriCore::MOV_A32_rd) &&
          DefMI->getOperand(0).getReg() == BaseA &&
          BaseA == TmpA &&
          !isModifiedInMBB(MBB, DefMI->getOperand(1).getReg(), TRI)) {
        C.MovA = DefMI;
        C.BaseReg = DefMI->getOperand(1).getReg();
        C.BaseIsAddr = false;
      } else if (!isModifiedInMBB(MBB, BaseA, TRI)) {
        C.BaseReg = BaseA;
        C.BaseIsAddr = true;
      } else {
        continue;
      }

      if (UsedMIs.count(C.AddSc) || UsedMIs.count(C.Mem) ||
          (C.MovA && UsedMIs.count(C.MovA)))
        continue;
      UsedMIs.insert(C.AddSc);
      UsedMIs.insert(C.Mem);
      if (C.MovA)
        UsedMIs.insert(C.MovA);
      Cands.push_back(C);
    }

    bool Changed = false;
    for (const Cand &C : Cands) {
      // Check BaseReg isn't overwritten in Preheader before PreInsert? It's
      // already computed relative to PreInsert, so always valid there.
      Register PtrReg = pickFreeAddrReg(MF, MBB, Preheader, PreInsert, LiveOut,
                                        LivePreSuccs, Claimed, TRI);
      if (!PtrReg)
        break;
      Claimed.insert(PtrReg);
      if (!MBB.isLiveIn(PtrReg))
        MBB.addLiveIn(PtrReg);

      emitInitPtrReg(Preheader, PreInsert, PreDL, TII, PtrReg, C.BaseReg,
                     C.BaseIsAddr, C.InitByteOff);

      DebugLoc DL = C.Mem->getDebugLoc();
      if (C.Info.IsLoad) {
        Register Dst = C.Mem->getOperand(0).getReg();
        auto MIB = BuildMI(MBB, *C.Mem, DL, TII->get(C.Info.PostIncOpc), Dst)
                       .addDef(PtrReg)
                       .addReg(PtrReg);
        MIB.cloneMemRefs(*C.Mem);
      } else {
        Register Val = C.Mem->getOperand(2).getReg();
        auto MIB =
            BuildMI(MBB, *C.Mem, DL, TII->get(C.Info.PostIncOpc), PtrReg)
                .addReg(PtrReg)
                .addReg(Val);
        MIB.cloneMemRefs(*C.Mem);
      }

      C.Mem->eraseFromParent();
      C.AddSc->eraseFromParent();
      if (C.MovA)
        C.MovA->eraseFromParent();
      Changed = true;
    }
    return Changed;
  }

  bool promotePointerIVs(MachineFunction &MF, MachineBasicBlock &MBB,
                         MachineBasicBlock &Preheader,
                         MachineBasicBlock::iterator PreInsert,
                         const DebugLoc &PreDL, Register LatchIV,
                         const LivePhysRegs &LiveOut,
                         const LivePhysRegs &LivePreSuccs,
                         SmallSet<Register, 4> &Claimed,
                         const TriCoreInstrInfo *TII,
                         const TargetRegisterInfo *TRI) const {
    bool Changed = false;
    SmallVector<std::pair<Register, MachineInstr *>, 4> PtrIVs;
    for (MachineInstr &MI : MBB) {
      if (MI.isDebugInstr())
        continue;
      if (MI.getOpcode() != TriCore::ADDI32_ri &&
          MI.getOpcode() != TriCore::ADD16_ri)
        continue;
      Register R = MI.getOperand(0).getReg();
      if (R == LatchIV || LiveOut.contains(R))
        continue;
      int64_t Step = 0;
      MachineInstr *UniqueInc = findUniqueInc(MBB, R, Step, TRI);
      if (UniqueInc != &MI || (Step != 1 && Step != 2 && Step != 4))
        continue;
      PtrIVs.emplace_back(R, &MI);
    }

    for (auto [DPtr, IncMI] : PtrIVs) {
      int64_t Step = *getIVIncrement(*IncMI, DPtr);
      MachineInstr *MovA = nullptr;
      MachineInstr *Mem = nullptr;
      LoadStoreInfo Info;
      bool Valid = true;
      bool SeenInc = false;

      for (auto It = MBB.begin(), E = MBB.end(); It != E; ++It) {
        if (It->isDebugInstr())
          continue;
        if (&*It == IncMI) {
          SeenInc = true;
          continue;
        }
        if (!It->readsRegister(DPtr, TRI))
          continue;
        if (SeenInc || MovA) {
          Valid = false;
          break;
        }
        if (It->getOpcode() != TriCore::MOV_A16_rd &&
            It->getOpcode() != TriCore::MOV_A32_rd) {
          Valid = false;
          break;
        }
        Register TmpA = It->getOperand(0).getReg();
        auto NextIt = std::next(It);
        while (NextIt != E && NextIt->isDebugInstr())
          ++NextIt;
        if (NextIt == E) {
          Valid = false;
          break;
        }
        auto InfoOpt = getPostIncInfo(NextIt->getOpcode());
        if (!InfoOpt || !isZeroDispMem(*NextIt, *InfoOpt) ||
            getMemBaseReg(*NextIt, *InfoOpt) != TmpA ||
            static_cast<int64_t>(InfoOpt->Width) != Step ||
            isRegReadBeforeDef(&*NextIt, MBB, TmpA, TRI, LiveOut)) {
          Valid = false;
          break;
        }
        MovA = &*It;
        Mem = &*NextIt;
        Info = *InfoOpt;
      }

      if (!Valid || !MovA || !Mem)
        continue;

      // Ensure DPtr starts from a known address register via mov.d in Preheader.
      MachineInstr *DefMI = findDefInPreheader(Preheader, PreInsert, DPtr, TRI);
      if (!DefMI || DefMI->getOpcode() != TriCore::MOV_D32_ra ||
          !DefMI->getOperand(1).isReg())
        continue;
      Register SrcA = DefMI->getOperand(1).getReg();
      bool SrcAModified = false;
      for (auto It = std::next(DefMI->getIterator()); It != PreInsert; ++It) {
        if (!It->isDebugInstr() && It->modifiesRegister(SrcA, TRI)) {
          SrcAModified = true;
          break;
        }
      }
      if (SrcAModified)
        continue;

      Register PtrReg = pickFreeAddrReg(MF, MBB, Preheader, PreInsert, LiveOut,
                                        LivePreSuccs, Claimed, TRI);
      if (!PtrReg)
        continue;
      Claimed.insert(PtrReg);
      if (!MBB.isLiveIn(PtrReg))
        MBB.addLiveIn(PtrReg);

      BuildMI(Preheader, PreInsert, PreDL, TII->get(TriCore::MOV_AA16), PtrReg)
          .addReg(SrcA);

      DebugLoc DL = Mem->getDebugLoc();
      if (Info.IsLoad) {
        Register Dst = Mem->getOperand(0).getReg();
        auto MIB = BuildMI(MBB, *Mem, DL, TII->get(Info.PostIncOpc), Dst)
                       .addDef(PtrReg)
                       .addReg(PtrReg);
        MIB.cloneMemRefs(*Mem);
      } else {
        Register Val = Mem->getOperand(2).getReg();
        auto MIB = BuildMI(MBB, *Mem, DL, TII->get(Info.PostIncOpc), PtrReg)
                       .addReg(PtrReg)
                       .addReg(Val);
        MIB.cloneMemRefs(*Mem);
      }

      Mem->eraseFromParent();
      MovA->eraseFromParent();
      IncMI->eraseFromParent();

      if (Preheader.succ_size() == 1 &&
          !isUsedOrDefInMBB(MBB, DPtr, TRI) &&
          !LiveOut.contains(DPtr) &&
          !isReadAfterInBB(DefMI, Preheader, DPtr, TRI)) {
        DefMI->eraseFromParent();
      }
      Changed = true;
    }
    return Changed;
  }

  bool lowerToHardwareLoop(
      MachineFunction &MF, MachineBasicBlock &MBB,
      MachineBasicBlock &Preheader, MachineBasicBlock::iterator PreInsert,
      const DebugLoc &PreDL, Register LatchIV, Register BoundReg,
      std::optional<int64_t> BoundImm, MachineInstr *IncMI, int64_t Step,
      MachineInstr *LatchMI, const LivePhysRegs &LiveOut,
      const LivePhysRegs &LivePreSuccs, SmallSet<Register, 4> &Claimed,
      const TriCoreInstrInfo *TII, const TargetRegisterInfo *TRI) const {
    SmallPtrSet<const MachineInstr *, 2> Allowed;
    Allowed.insert(IncMI);
    Allowed.insert(LatchMI);
    if (!isRegOnlyUsedBy(MBB, LatchIV, Allowed, TRI))
      return false;

    auto InitOpt = findReachingConst(Preheader, PreInsert, LatchIV, TRI);
    std::optional<int64_t> EndOpt = BoundImm;
    if (!EndOpt && BoundReg)
      EndOpt = findReachingConst(Preheader, PreInsert, BoundReg, TRI);

    std::optional<uint32_t> ConstLoopInit;
    Register RuntimeSrcReg;
    int64_t RuntimeAdj = 0;

    if (InitOpt && EndOpt) {
      if (Step == 1 || Step == -1) {
        uint32_t UInit = static_cast<uint32_t>(*InitOpt);
        uint32_t UEnd = static_cast<uint32_t>(*EndOpt);
        uint32_t Trips = (Step == 1) ? (UEnd - UInit) : (UInit - UEnd);
        ConstLoopInit = Trips - 1;
      } else {
        int64_t Diff = *EndOpt - *InitOpt;
        if (Diff == 0 || (Diff % Step) != 0)
          return false;
        int64_t Trips = Diff / Step;
        if (Trips < 1 || Trips > 0x100000000LL)
          return false;
        ConstLoopInit = static_cast<uint32_t>(Trips - 1);
      }
    } else if (!InitOpt && EndOpt && Step == -1) {
      // Runtime down-counting loop: LatchIV decrements by 1 until == *EndOpt.
      // Hardware loop counter = (LatchIV - *EndOpt - 1) mod 2^32.
      RuntimeSrcReg = LatchIV;
      RuntimeAdj = -(*EndOpt + 1);
    } else if (InitOpt && !EndOpt && BoundReg && Step == 1) {
      // Runtime up-counting loop: LatchIV starts at *InitOpt and increments
      // by 1 until == BoundReg (loop-invariant).
      // Hardware loop counter = (BoundReg - *InitOpt - 1) mod 2^32.
      RuntimeSrcReg = BoundReg;
      RuntimeAdj = -(*InitOpt + 1);
    } else {
      return false;
    }

    if (RuntimeSrcReg) {
      if (!TriCore::DataRegsRegClass.contains(RuntimeSrcReg))
        return false;
      if (!isInt<16>(RuntimeAdj))
        return false;
      if (isModifiedInRange(PreInsert, Preheader.end(), RuntimeSrcReg, TRI))
        return false;
    }

    Register LoopReg = pickFreeAddrReg(MF, MBB, Preheader, PreInsert, LiveOut,
                                       LivePreSuccs, Claimed, TRI);
    if (!LoopReg)
      return false;
    Claimed.insert(LoopReg);

    if (ConstLoopInit) {
      emitInitLoopReg(Preheader, PreInsert, PreDL, TII, LoopReg,
                      *ConstLoopInit);
    } else {
      emitInitLoopRegFromDataReg(Preheader, PreInsert, PreDL, TII, LoopReg,
                                 RuntimeSrcReg, RuntimeAdj);
    }

    if (!MBB.isLiveIn(LoopReg))
      MBB.addLiveIn(LoopReg);

    DebugLoc LatchDL = LatchMI->getDebugLoc();
    IncMI->eraseFromParent();
    BuildMI(MBB, *LatchMI, LatchDL, TII->get(TriCore::LOOP32))
        .addReg(LoopReg)
        .addMBB(&MBB);
    LatchMI->eraseFromParent();

    // Prune dead constant initializations if Preheader only enters MBB.
    if (Preheader.succ_size() == 1) {
      auto maybePruneConstDef = [&](Register R) {
        if (!R || isUsedOrDefInMBB(MBB, R, TRI) || LiveOut.contains(R))
          return;
        if (MachineInstr *Def =
                findDefInPreheader(Preheader, PreInsert, R, TRI)) {
          if (isReadAfterInBB(Def, Preheader, R, TRI))
            return;
          unsigned Opc = Def->getOpcode();
          if (Opc == TriCore::MOV32_ri || Opc == TriCore::MOV16_ri ||
              Opc == TriCore::MOV16_d15_u8 || Opc == TriCore::MOVH32_ri) {
            Def->eraseFromParent();
          } else if ((Opc == TriCore::ADDI32_ri || Opc == TriCore::ADD16_ri) &&
                     Def->getNumOperands() >= 3 &&
                     Def->getOperand(0).isReg() &&
                     Def->getOperand(0).getReg() == R &&
                     Def->getOperand(1).isReg() && Def->getOperand(2).isImm()) {
            Register Src = Def->getOperand(1).getReg();
            auto NextIt = std::next(Def->getIterator());
            Def->eraseFromParent();
            if (Src == R) {
              if (MachineInstr *HiDef =
                      findDefInPreheader(Preheader, NextIt, R, TRI)) {
                if (HiDef->getOpcode() == TriCore::MOVH32_ri &&
                    !isReadAfterInBB(HiDef, Preheader, R, TRI))
                  HiDef->eraseFromParent();
              }
            }
          }
        }
      };
      maybePruneConstDef(LatchIV);
      maybePruneConstDef(BoundReg);
    }
    return true;
  }
};

char TriCoreLoopOptPass::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(TriCoreLoopOptPass, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createTriCoreLoopOptPass() {
  return new TriCoreLoopOptPass();
}
