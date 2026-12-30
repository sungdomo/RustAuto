//===-- RH850CompressInstPass.cpp - RH850 16-bit & Loop Optimization ------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Post-RA pre-emit pass that:
//   1. Replaces eligible 32-bit RH850 instructions with semantically identical
//      16-bit encodings (saves code size at -O2/-Oz).
//   2. Conservatively lowers single-block counted loops to `loop reg1, disp16`
//      (RH850 decrements reg1 before testing != 0, so init is N, not N - 1).
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850.h"
#include "RH850InstrInfo.h"
#include "RH850Subtarget.h"
#include "llvm/ADT/SmallPtrSet.h"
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

#define DEBUG_TYPE "rh850-compress-insts"
#define PASS_NAME "RH850 16-bit Instruction Compression and Loop Optimization"

namespace {

static bool isPSWDeadAfter(const MachineInstr &MI,
                           const MachineBasicBlock &MBB,
                           const TargetRegisterInfo *TRI,
                           const LivePhysRegs &LiveOut) {
  for (MachineBasicBlock::const_iterator It = std::next(MI.getIterator()),
                                         E = MBB.end();
       It != E; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(RH850::PSW, TRI))
      return false;
    if (It->modifiesRegister(RH850::PSW, TRI))
      return true;
  }
  return !LiveOut.contains(RH850::PSW);
}

static std::optional<int64_t>
findReachingConst(MachineBasicBlock &StartBB,
                  MachineBasicBlock::iterator StartBefore, Register Reg,
                  const TargetRegisterInfo *TRI) {
  if (Reg == RH850::R0)
    return 0;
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
        if ((Opc == RH850::MOV16_ri || Opc == RH850::MOV48_ri) &&
            It->getOperand(1).isImm())
          return {true, It->getOperand(1).getImm()};
        if (Opc == RH850::MOVEA32_ri && It->getOperand(1).isReg() &&
            It->getOperand(1).getReg() == RH850::R0 &&
            It->getOperand(2).isImm())
          return {true, It->getOperand(2).getImm()};
        if (Opc == RH850::MOV16_rr && It->getOperand(1).isReg()) {
          Cur = It->getOperand(1).getReg();
          ++Steps;
          continue;
        }
      }
      return {true, std::nullopt};
    }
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

static void emitInitLoopCount(MachineBasicBlock &Preheader,
                              MachineBasicBlock::iterator InsertPos,
                              const DebugLoc &DL, const RH850InstrInfo *TII,
                              Register Reg, int64_t N) {
  int32_t Imm32 = static_cast<int32_t>(static_cast<uint32_t>(N));
  if (isInt<5>(Imm32)) {
    BuildMI(Preheader, InsertPos, DL, TII->get(RH850::MOV16_ri), Reg)
        .addImm(Imm32);
  } else if (isInt<16>(Imm32)) {
    BuildMI(Preheader, InsertPos, DL, TII->get(RH850::MOVEA32_ri), Reg)
        .addReg(RH850::R0)
        .addImm(Imm32);
  } else {
    BuildMI(Preheader, InsertPos, DL, TII->get(RH850::MOV48_ri), Reg)
        .addImm(Imm32);
  }
}

static constexpr uint64_t MaxLoop32BodyBytes = 65520;

static uint64_t computeLoopBodyBytes(const MachineBasicBlock &MBB,
                                     const RH850InstrInfo *TII) {
  uint64_t Bytes = 0;
  for (const MachineInstr &MI : MBB)
    Bytes += TII->getInstSizeInBytes(MI);
  return Bytes;
}

static uint64_t estimateBlockDistanceBytes(const MachineBasicBlock &From,
                                           const MachineBasicBlock &To,
                                           const RH850InstrInfo *TII) {
  if (&From == &To)
    return 0;
  const MachineFunction *MF = From.getParent();
  bool SeenFrom = false;
  bool SeenTo = false;
  uint64_t Bytes = 0;
  for (const MachineBasicBlock &MBB : *MF) {
    if (&MBB == &From) {
      SeenFrom = true;
      if (SeenTo) {
        Bytes += computeLoopBodyBytes(MBB, TII);
        break;
      }
      continue;
    }
    if (&MBB == &To) {
      SeenTo = true;
      if (SeenFrom)
        break;
      Bytes += computeLoopBodyBytes(MBB, TII);
      continue;
    }
    if (SeenFrom || SeenTo)
      Bytes += computeLoopBodyBytes(MBB, TII);
  }
  return Bytes;
}

static bool isPSWReadBeforeDef(MachineBasicBlock::const_iterator Begin,
                               MachineBasicBlock::const_iterator End,
                               const TargetRegisterInfo *TRI) {
  for (auto It = Begin; It != End; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(RH850::PSW, TRI))
      return true;
    if (It->modifiesRegister(RH850::PSW, TRI))
      return false;
  }
  return false;
}

static bool isPSWLiveAt(const MachineBasicBlock &MBB,
                        MachineBasicBlock::const_iterator Pos,
                        const TargetRegisterInfo *TRI) {
  for (auto It = Pos, E = MBB.end(); It != E; ++It) {
    if (It->isDebugInstr())
      continue;
    if (It->readsRegister(RH850::PSW, TRI))
      return true;
    if (It->modifiesRegister(RH850::PSW, TRI))
      return false;
  }
  LivePhysRegs LiveOut(*TRI);
  for (const MachineBasicBlock *Succ : MBB.successors())
    LiveOut.addLiveInsNoPristines(*Succ);
  return LiveOut.contains(RH850::PSW);
}

static bool isRegReadInRange(MachineBasicBlock::const_iterator Begin,
                             MachineBasicBlock::const_iterator End,
                             Register Reg, const TargetRegisterInfo *TRI) {
  for (auto It = Begin; It != End; ++It) {
    if (!It->isDebugInstr() && It->readsRegister(Reg, TRI))
      return true;
  }
  return false;
}

enum class RuntimeInitKind {
  None,        // Cannot initialize runtime counter
  Noop,        // CntReg already holds trip count N
  MovEnd,      // CntReg = EndReg
  MoveaEnd,    // CntReg = EndReg + Adj (simm16)
  MoveaCnt,    // CntReg = CntReg + Adj (simm16)
  SubrEnd,     // CntReg = EndReg - CntReg (clobbers PSW)
  SubrZero,    // CntReg = 0 - CntReg (clobbers PSW)
  SubrZeroAdd, // CntReg = (0 - CntReg) + Adj (clobbers PSW)
  SubEnd,      // CntReg = CntReg - EndReg (clobbers PSW)
};

struct RuntimeInitPlan {
  RuntimeInitKind Kind = RuntimeInitKind::None;
  int64_t Adj = 0;
};

static RuntimeInitPlan planRuntimeLoopCount(int64_t Step, Register CntReg,
                                            std::optional<int64_t> InitOpt,
                                            Register EndReg,
                                            std::optional<int64_t> EndOpt,
                                            bool CanClobberPSW) {
  if ((Step != 1 && Step != -1) || (InitOpt && EndOpt))
    return {};
  if (EndReg && EndReg == CntReg)
    return {};

  if (Step == 1) {
    // Count-up: N = End - Init.
    if (InitOpt && !EndOpt && EndReg) {
      int64_t Adj = -(*InitOpt);
      if (Adj == 0)
        return {RuntimeInitKind::MovEnd, 0};
      if (isInt<16>(Adj))
        return {RuntimeInitKind::MoveaEnd, Adj};
      if (CanClobberPSW)
        return {RuntimeInitKind::SubrEnd, 0};
      return {};
    }
    if (!InitOpt && !EndOpt && EndReg) {
      if (CanClobberPSW)
        return {RuntimeInitKind::SubrEnd, 0};
      return {};
    }
    if (!InitOpt && EndOpt) {
      if (!CanClobberPSW)
        return {};
      if (EndReg)
        return {RuntimeInitKind::SubrEnd, 0};
      if (*EndOpt == 0)
        return {RuntimeInitKind::SubrZero, 0};
      if (isInt<16>(*EndOpt))
        return {RuntimeInitKind::SubrZeroAdd, *EndOpt};
      return {};
    }
    return {};
  }

  // Step == -1 (count-down): N = Init - End.
  if (!InitOpt && EndOpt) {
    int64_t Adj = -(*EndOpt);
    if (Adj == 0)
      return {RuntimeInitKind::Noop, 0};
    if (isInt<16>(Adj))
      return {RuntimeInitKind::MoveaCnt, Adj};
    if (EndReg && CanClobberPSW)
      return {RuntimeInitKind::SubEnd, 0};
    return {};
  }
  if (!EndOpt && EndReg) {
    if (CanClobberPSW)
      return {RuntimeInitKind::SubEnd, 0};
    return {};
  }
  return {};
}

static void emitRuntimeLoopCount(MachineBasicBlock &BB,
                                 MachineBasicBlock::iterator InsertPos,
                                 const DebugLoc &DL, const RH850InstrInfo *TII,
                                 Register CntReg, Register EndReg,
                                 const RuntimeInitPlan &Plan) {
  switch (Plan.Kind) {
  case RuntimeInitKind::None:
  case RuntimeInitKind::Noop:
    return;
  case RuntimeInitKind::MovEnd:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::MOV16_rr), CntReg)
        .addReg(EndReg);
    return;
  case RuntimeInitKind::MoveaEnd:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::MOVEA32_ri), CntReg)
        .addReg(EndReg)
        .addImm(Plan.Adj);
    return;
  case RuntimeInitKind::MoveaCnt:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::MOVEA32_ri), CntReg)
        .addReg(CntReg)
        .addImm(Plan.Adj);
    return;
  case RuntimeInitKind::SubrEnd:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::SUBR16_rr), CntReg)
        .addReg(CntReg)
        .addReg(EndReg);
    return;
  case RuntimeInitKind::SubrZero:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::SUBR16_rr), CntReg)
        .addReg(CntReg)
        .addReg(RH850::R0);
    return;
  case RuntimeInitKind::SubrZeroAdd:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::SUBR16_rr), CntReg)
        .addReg(CntReg)
        .addReg(RH850::R0);
    BuildMI(BB, InsertPos, DL, TII->get(RH850::MOVEA32_ri), CntReg)
        .addReg(CntReg)
        .addImm(Plan.Adj);
    return;
  case RuntimeInitKind::SubEnd:
    BuildMI(BB, InsertPos, DL, TII->get(RH850::SUB16_rr), CntReg)
        .addReg(CntReg)
        .addReg(EndReg);
    return;
  }
}

static bool matchSelfAddImm(const MachineInstr &MI, Register &Reg,
                            int64_t &Step) {
  unsigned Opc = MI.getOpcode();
  if ((Opc != RH850::ADD16_ri && Opc != RH850::ADDI32_ri) ||
      !MI.getOperand(0).isReg() || !MI.getOperand(1).isReg() ||
      MI.getOperand(0).getReg() != MI.getOperand(1).getReg() ||
      !MI.getOperand(2).isImm())
    return false;
  Register R = MI.getOperand(0).getReg();
  int64_t S = MI.getOperand(2).getImm();
  if (!R || R == RH850::R0 || S == 0)
    return false;
  Reg = R;
  Step = S;
  return true;
}

static bool extractLoopCompareBound(const MachineInstr &CmpMI, Register CntReg,
                                    Register &EndReg,
                                    std::optional<int64_t> &EndImm) {
  EndReg = Register();
  EndImm = std::nullopt;
  unsigned Opc = CmpMI.getOpcode();
  if (Opc == RH850::CMP16_rr) {
    Register L = CmpMI.getOperand(0).getReg();
    Register R = CmpMI.getOperand(1).getReg();
    if (L == CntReg)
      EndReg = R;
    else if (R == CntReg)
      EndReg = L;
    else
      return false;
    return true;
  }
  if (Opc == RH850::CMP16_ri && CmpMI.getOperand(0).getReg() == CntReg &&
      CmpMI.getOperand(1).isImm()) {
    EndImm = CmpMI.getOperand(1).getImm();
    return true;
  }
  return false;
}

static std::optional<int64_t>
computeStaticTripCount(MachineBasicBlock &Preheader,
                       MachineBasicBlock::iterator PreInsert, Register CntReg,
                       Register EndReg, std::optional<int64_t> EndOpt,
                       int64_t Step, const TargetRegisterInfo *TRI) {
  auto InitOpt = findReachingConst(Preheader, PreInsert, CntReg, TRI);
  if (!EndOpt && EndReg)
    EndOpt = findReachingConst(Preheader, PreInsert, EndReg, TRI);
  if (!InitOpt || !EndOpt)
    return std::nullopt;
  if (Step == 1 || Step == -1) {
    uint32_t UInit = static_cast<uint32_t>(*InitOpt);
    uint32_t UEnd = static_cast<uint32_t>(*EndOpt);
    uint32_t UDiff = (Step == 1) ? (UEnd - UInit) : (UInit - UEnd);
    if (UDiff == 0)
      return std::nullopt;
    return static_cast<int64_t>(UDiff);
  }
  int64_t Diff = *EndOpt - *InitOpt;
  if (Diff == 0 || (Diff % Step) != 0)
    return std::nullopt;
  int64_t Trips = Diff / Step;
  if (Trips < 1 || Trips > 0x100000000LL)
    return std::nullopt;
  return Trips;
}

static bool isRegDeadOnOtherPreheaderSuccs(const MachineBasicBlock &Preheader,
                                           const MachineBasicBlock &Header,
                                           Register Reg,
                                           const TargetRegisterInfo *TRI) {
  LivePhysRegs LivePreSuccs(*TRI);
  for (const MachineBasicBlock *Succ : Preheader.successors()) {
    if (Succ != &Header)
      LivePreSuccs.addLiveInsNoPristines(*Succ);
  }
  return !LivePreSuccs.contains(Reg);
}

static bool tryEmitLoop32(MachineBasicBlock &LoopBB, MachineInstr &InsertBefore,
                          const DebugLoc &DL, const RH850InstrInfo *TII,
                          Register CntReg) {
  if (computeLoopBodyBytes(LoopBB, TII) > MaxLoop32BodyBytes)
    return false;
  BuildMI(LoopBB, InsertBefore, DL, TII->get(RH850::LOOP32), CntReg)
      .addReg(CntReg)
      .addMBB(&LoopBB);
  return true;
}

static bool tryEmitTopTestedLoop32(MachineBasicBlock &Preheader,
                                   MachineBasicBlock::iterator PreInsert,
                                   MachineBasicBlock &LoopBB,
                                   MachineInstr &InsertBefore,
                                   const RH850InstrInfo *TII, Register CntReg,
                                   int64_t Trips) {
  if (computeLoopBodyBytes(LoopBB, TII) > MaxLoop32BodyBytes)
    return false;
  DebugLoc PreDL =
      (PreInsert != Preheader.end()) ? PreInsert->getDebugLoc() : DebugLoc();
  emitInitLoopCount(Preheader, PreInsert, PreDL, TII, CntReg, Trips);
  DebugLoc LatchDL = InsertBefore.getDebugLoc();
  return tryEmitLoop32(LoopBB, InsertBefore, LatchDL, TII, CntReg);
}

class RH850CompressInstPass : public MachineFunctionPass {
public:
  static char ID;
  RH850CompressInstPass() : MachineFunctionPass(ID) {}

  StringRef getPassName() const override { return PASS_NAME; }

  bool runOnMachineFunction(MachineFunction &MF) override {
    const RH850Subtarget &ST = MF.getSubtarget<RH850Subtarget>();
    const RH850InstrInfo *TII = ST.getInstrInfo();
    const TargetRegisterInfo *TRI = ST.getRegisterInfo();
    bool Changed = false;

    for (MachineBasicBlock &MBB : MF) {
      Changed |= compressBlock(MBB, TII, TRI);
      Changed |= tryLowerToLoop32(MBB, TII, TRI);
    }
    return Changed;
  }

private:
  bool compressBlock(MachineBasicBlock &MBB, const RH850InstrInfo *TII,
                     const TargetRegisterInfo *TRI) const {
    LivePhysRegs LiveOut(*TRI);
    for (MachineBasicBlock *Succ : MBB.successors())
      LiveOut.addLiveInsNoPristines(*Succ);

    bool Changed = false;
    for (auto MI = MBB.begin(), E = MBB.end(); MI != E;) {
      MachineInstr &Inst = *MI++;
      unsigned Opc = Inst.getOpcode();
      DebugLoc DL = Inst.getDebugLoc();

      if (Opc == RH850::ADDI32_ri && Inst.getOperand(2).isImm()) {
        Register Rd = Inst.getOperand(0).getReg();
        Register Rs = Inst.getOperand(1).getReg();
        int64_t Imm = Inst.getOperand(2).getImm();
        if (Rd == Rs && isInt<5>(Imm)) {
          BuildMI(MBB, Inst, DL, TII->get(RH850::ADD16_ri), Rd)
              .addReg(Rd)
              .addImm(Imm);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
        if (Imm == 0 && isPSWDeadAfter(Inst, MBB, TRI, LiveOut)) {
          if (Rd != Rs)
            BuildMI(MBB, Inst, DL, TII->get(RH850::MOV16_rr), Rd).addReg(Rs);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
      }

      if (Opc == RH850::MOVEA32_ri && Inst.getOperand(2).isImm()) {
        Register Rd = Inst.getOperand(0).getReg();
        Register Rs = Inst.getOperand(1).getReg();
        int64_t Imm = Inst.getOperand(2).getImm();
        if (Rs == RH850::R0 && isInt<5>(Imm)) {
          BuildMI(MBB, Inst, DL, TII->get(RH850::MOV16_ri), Rd).addImm(Imm);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
        if (Imm == 0) {
          if (Rd != Rs)
            BuildMI(MBB, Inst, DL, TII->get(RH850::MOV16_rr), Rd).addReg(Rs);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
      }

      // Compress EP (R30)-based loads/stores into 16-bit sld.*/sst.* forms.
      if ((Opc == RH850::LD32_w || Opc == RH850::LD32_b ||
           Opc == RH850::LD32_bu || Opc == RH850::LD32_h ||
           Opc == RH850::LD32_hu) &&
          Inst.getOperand(1).isReg() &&
          Inst.getOperand(1).getReg() == RH850::R30 &&
          Inst.getOperand(2).isImm()) {
        int64_t Disp = Inst.getOperand(2).getImm();
        unsigned NewOpc = 0;
        if (Opc == RH850::LD32_w && Disp >= 0 && Disp <= 252 && (Disp & 3) == 0)
          NewOpc = RH850::SLD16_w;
        else if (Opc == RH850::LD32_b && Disp >= 0 && Disp <= 127)
          NewOpc = RH850::SLD16_b;
        else if (Opc == RH850::LD32_bu && Disp >= 0 && Disp <= 15)
          NewOpc = RH850::SLD16_bu;
        else if (Opc == RH850::LD32_h && Disp >= 0 && Disp <= 254 &&
                 (Disp & 1) == 0)
          NewOpc = RH850::SLD16_h;
        else if (Opc == RH850::LD32_hu && Disp >= 0 && Disp <= 30 &&
                 (Disp & 1) == 0)
          NewOpc = RH850::SLD16_hu;
        if (NewOpc) {
          auto MIB = BuildMI(MBB, Inst, DL, TII->get(NewOpc),
                             Inst.getOperand(0).getReg())
                         .addImm(Disp);
          MIB.cloneMemRefs(Inst);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
      }

      if ((Opc == RH850::ST32_w || Opc == RH850::ST32_b ||
           Opc == RH850::ST32_h) &&
          Inst.getOperand(1).isReg() &&
          Inst.getOperand(1).getReg() == RH850::R30 &&
          Inst.getOperand(2).isImm()) {
        int64_t Disp = Inst.getOperand(2).getImm();
        unsigned NewOpc = 0;
        if (Opc == RH850::ST32_w && Disp >= 0 && Disp <= 252 && (Disp & 3) == 0)
          NewOpc = RH850::SST16_w;
        else if (Opc == RH850::ST32_b && Disp >= 0 && Disp <= 127)
          NewOpc = RH850::SST16_b;
        else if (Opc == RH850::ST32_h && Disp >= 0 && Disp <= 254 &&
                 (Disp & 1) == 0)
          NewOpc = RH850::SST16_h;
        if (NewOpc) {
          auto MIB = BuildMI(MBB, Inst, DL, TII->get(NewOpc))
                         .add(Inst.getOperand(0))
                         .addImm(Disp);
          MIB.cloneMemRefs(Inst);
          Inst.eraseFromParent();
          Changed = true;
          continue;
        }
      }
    }
    return Changed;
  }

  bool tryLowerToLoop32(MachineBasicBlock &MBB, const RH850InstrInfo *TII,
                        const TargetRegisterInfo *TRI) const {
    if (MBB.pred_size() != 2 || MBB.succ_size() != 2)
      return false;

    MachineBasicBlock *Preheader = nullptr;
    bool SelfLoop = false;
    MachineBasicBlock *OtherPred = nullptr;
    for (MachineBasicBlock *Pred : MBB.predecessors()) {
      if (Pred == &MBB)
        SelfLoop = true;
      else if (!Preheader)
        Preheader = Pred;
      else
        OtherPred = Pred;
    }

    // 2-block top-tested loop layout: Header -> Body -> Header, Header -> ExitBB
    if (!SelfLoop && Preheader && OtherPred) {
      auto tryTwoBlock = [&](MachineBasicBlock *PH,
                             MachineBasicBlock *Body) -> bool {
        if (Body->pred_size() != 1 || *Body->pred_begin() != &MBB ||
            Body->succ_size() != 1 || *Body->succ_begin() != &MBB)
          return false;
        MachineBasicBlock *ExitBB = nullptr;
        for (MachineBasicBlock *Succ : MBB.successors()) {
          if (Succ != Body)
            ExitBB = Succ;
        }
        if (!ExitBB || ExitBB == Body || ExitBB == &MBB)
          return false;
        // Header must fall through to Body.
        if (std::next(MBB.getIterator()) != Body->getIterator())
          return false;

        SmallVector<MachineInstr *, 4> HInsts;
        for (MachineInstr &MI : MBB) {
          if (!MI.isDebugInstr())
            HInsts.push_back(&MI);
        }
        MachineInstr *EndDef = nullptr;
        MachineInstr *CmpMI = nullptr;
        MachineInstr *BeqMI = nullptr;
        if (HInsts.size() == 2) {
          CmpMI = HInsts[0];
          BeqMI = HInsts[1];
        } else if (HInsts.size() == 3) {
          EndDef = HInsts[0];
          CmpMI = HInsts[1];
          BeqMI = HInsts[2];
        } else {
          return false;
        }
        if (BeqMI->getOpcode() != RH850::BEQ16 ||
            BeqMI->getOperand(0).getMBB() != ExitBB)
          return false;

        SmallVector<MachineInstr *, 24> BInsts;
        for (MachineInstr &MI : *Body) {
          if (MI.isDebugInstr())
            continue;
          if (MI.isCall() || MI.isInlineAsm() || MI.isEHLabel() ||
              MI.isReturn())
            return false;
          BInsts.push_back(&MI);
        }
        if (BInsts.size() < 2)
          return false;
        MachineInstr *BrMI = BInsts.back();
        if (BrMI->getOpcode() != RH850::BR16 ||
            BrMI->getOperand(0).getMBB() != &MBB)
          return false;
        // Allow independent body instructions between IncMI and br.
        int IncIdx = -1;
        MachineInstr *IncMI = nullptr;
        Register CntReg;
        int64_t Step = 0;
        for (int I = static_cast<int>(BInsts.size()) - 2; I >= 0; --I) {
          MachineInstr *Cand = BInsts[I];
          Register R;
          int64_t S = 0;
          if (matchSelfAddImm(*Cand, R, S)) {
            bool TouchedAfter = false;
            for (size_t J = static_cast<size_t>(I) + 1;
                 J + 1 < BInsts.size(); ++J) {
              if (BInsts[J]->readsRegister(R, TRI) ||
                  BInsts[J]->modifiesRegister(R, TRI)) {
                TouchedAfter = true;
                break;
              }
            }
            if (!TouchedAfter) {
              IncIdx = I;
              IncMI = Cand;
              CntReg = R;
              Step = S;
              break;
            }
          }
        }
        if (!IncMI)
          return false;

        Register EndReg;
        std::optional<int64_t> EndOpt;
        if (!extractLoopCompareBound(*CmpMI, CntReg, EndReg, EndOpt))
          return false;
        if (EndReg && EndReg == CntReg)
          return false;

        if (EndDef) {
          if (!EndReg)
            return false;
          unsigned DOpc = EndDef->getOpcode();
          if (EndDef->getNumOperands() >= 2 && EndDef->getOperand(0).isReg() &&
              EndDef->getOperand(0).getReg() == EndReg) {
            if (DOpc == RH850::MOVEA32_ri &&
                EndDef->getOperand(1).isReg() &&
                EndDef->getOperand(1).getReg() == RH850::R0 &&
                EndDef->getOperand(2).isImm())
              EndOpt = EndDef->getOperand(2).getImm();
            else if ((DOpc == RH850::MOV16_ri || DOpc == RH850::MOV48_ri) &&
                     EndDef->getOperand(1).isImm())
              EndOpt = EndDef->getOperand(1).getImm();
            else
              return false;
          } else {
            return false;
          }
        }

        LivePhysRegs LiveOut(*TRI);
        LiveOut.addLiveInsNoPristines(*ExitBB);
        if (LiveOut.contains(RH850::PSW) || LiveOut.contains(CntReg))
          return false;
        if (EndDef && LiveOut.contains(EndReg))
          return false;
        if (isPSWReadBeforeDef(
                std::next(MachineBasicBlock::const_iterator(IncMI)),
                MachineBasicBlock::const_iterator(BrMI), TRI))
          return false;

        for (size_t I = 0; I + 1 < BInsts.size(); ++I) {
          if (static_cast<int>(I) == IncIdx)
            continue;
          if (BInsts[I]->readsRegister(CntReg, TRI) ||
              BInsts[I]->modifiesRegister(CntReg, TRI))
            return false;
          if (EndDef && BInsts[I]->readsRegister(EndReg, TRI))
            return false;
          if (!EndDef && EndReg && BInsts[I]->modifiesRegister(EndReg, TRI))
            return false;
          if (BInsts[I]->isTerminator())
            return false;
        }

        MachineBasicBlock::iterator PreInsert = PH->getFirstTerminator();
        auto TripsOpt = computeStaticTripCount(*PH, PreInsert, CntReg, EndReg,
                                               EndOpt, Step, TRI);
        if (TripsOpt) {
          if (!isRegDeadOnOtherPreheaderSuccs(*PH, MBB, CntReg, TRI) ||
              isRegReadInRange(PreInsert, PH->end(), CntReg, TRI))
            return false;

          if (!tryEmitTopTestedLoop32(*PH, PreInsert, *Body, *BrMI, TII, CntReg,
                                      *TripsOpt))
            return false;
          if (std::next(Body->getIterator()) != ExitBB->getIterator())
            BuildMI(*Body, *BrMI, BrMI->getDebugLoc(), TII->get(RH850::BR16))
                .addMBB(ExitBB);

          CmpMI->eraseFromParent();
          BeqMI->eraseFromParent();
          if (EndDef)
            EndDef->eraseFromParent();
          IncMI->eraseFromParent();
          BrMI->eraseFromParent();

          MBB.removeSuccessor(ExitBB);
          Body->removeSuccessor(&MBB);
          Body->addSuccessor(Body);
          Body->addSuccessor(ExitBB);
          return true;
        }

        // Guarded runtime top-tested 2-block loop: keep MBB as a single-entry
        // preheader guard (init counter -> cmp 0 -> be ExitBB) and turn Body
        // into a LOOP32 self-loop.
        if (Step != 1 && Step != -1)
          return false;
        uint64_t BodyBytes = computeLoopBodyBytes(*Body, TII);
        if (BodyBytes > MaxLoop32BodyBytes)
          return false;

        auto InitOpt = findReachingConst(*PH, PreInsert, CntReg, TRI);
        Register PreEndReg = EndDef ? Register() : EndReg;
        std::optional<int64_t> EffEndOpt = EndOpt;
        if (!EffEndOpt && PreEndReg)
          EffEndOpt = findReachingConst(*PH, PreInsert, PreEndReg, TRI);
        RuntimeInitPlan Plan = planRuntimeLoopCount(
            Step, CntReg, InitOpt, PreEndReg, EffEndOpt, /*CanClobberPSW=*/true);
        if (Plan.Kind == RuntimeInitKind::None)
          return false;

        DebugLoc CmpDL = CmpMI->getDebugLoc();
        if (!tryEmitLoop32(*Body, *BrMI, BrMI->getDebugLoc(), TII, CntReg))
          return false;
        if (std::next(Body->getIterator()) != ExitBB->getIterator())
          BuildMI(*Body, *BrMI, BrMI->getDebugLoc(), TII->get(RH850::BR16))
              .addMBB(ExitBB);

        emitRuntimeLoopCount(MBB, CmpMI->getIterator(), CmpDL, TII, CntReg,
                             PreEndReg, Plan);
        BuildMI(MBB, *CmpMI, CmpDL, TII->get(RH850::CMP16_ri))
            .addReg(CntReg)
            .addImm(0);
        if (BodyBytes > 230 && BeqMI->getOpcode() == RH850::BEQ16) {
          BuildMI(MBB, *BeqMI, BeqMI->getDebugLoc(), TII->get(RH850::BEQ32))
              .addMBB(ExitBB);
          BeqMI->eraseFromParent();
        }
        CmpMI->eraseFromParent();
        if (EndDef)
          EndDef->eraseFromParent();
        IncMI->eraseFromParent();
        BrMI->eraseFromParent();

        Body->removeSuccessor(&MBB);
        Body->addSuccessor(Body);
        Body->addSuccessor(ExitBB);
        return true;
      };
      return tryTwoBlock(Preheader, OtherPred) ||
             tryTwoBlock(OtherPred, Preheader);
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

    for (const MachineInstr &MI : MBB) {
      if (MI.isDebugInstr())
        continue;
      if (MI.isCall() || MI.isInlineAsm() || MI.isEHLabel() || MI.isReturn())
        return false;
    }

    LivePhysRegs LiveOut(*TRI);
    LiveOut.addLiveInsNoPristines(*ExitBB);
    if (LiveOut.contains(RH850::PSW))
      return false;

    // Collect non-debug instructions in MBB.
    SmallVector<MachineInstr *, 16> Insts;
    for (MachineInstr &MI : MBB) {
      if (!MI.isDebugInstr())
        Insts.push_back(&MI);
    }
    if (Insts.size() < 2)
      return false;

    // Pattern 1 (bottom-tested countdown):
    //   add -1, rCnt; [cmp 0, rCnt;] bne MBB
    MachineInstr *Last = Insts.back();
    if ((Last->getOpcode() == RH850::BNE16 ||
         Last->getOpcode() == RH850::BNE32) &&
        Last->getOperand(0).getMBB() == &MBB) {
      MachineInstr *Prev = Insts[Insts.size() - 2];
      MachineInstr *CmpMI = nullptr;
      MachineInstr *DecMI = nullptr;
      if (Prev->getOpcode() == RH850::ADD16_ri &&
          Prev->getOperand(2).isImm() && Prev->getOperand(2).getImm() == -1 &&
          Prev->getOperand(0).getReg() == Prev->getOperand(1).getReg()) {
        DecMI = Prev;
      } else if (Insts.size() >= 3 && Prev->getOpcode() == RH850::CMP16_ri &&
                 Prev->getOperand(1).isImm() &&
                 Prev->getOperand(1).getImm() == 0) {
        MachineInstr *Prev2 = Insts[Insts.size() - 3];
        if (Prev2->getOpcode() == RH850::ADD16_ri &&
            Prev2->getOperand(2).isImm() &&
            Prev2->getOperand(2).getImm() == -1 &&
            Prev2->getOperand(0).getReg() == Prev2->getOperand(1).getReg() &&
            Prev2->getOperand(0).getReg() == Prev->getOperand(0).getReg()) {
          CmpMI = Prev;
          DecMI = Prev2;
        }
      }
      if (DecMI) {
        Register CntReg = DecMI->getOperand(0).getReg();
        DebugLoc DL = Last->getDebugLoc();
        if (!tryEmitLoop32(MBB, *Last, DL, TII, CntReg))
          return false;
        if (CmpMI)
          CmpMI->eraseFromParent();
        DecMI->eraseFromParent();
        Last->eraseFromParent();
        return true;
      }

      // Pattern 1B (generalized bottom-tested loop):
      //   ...body...; add Step, rCnt; ...; cmp rEnd/imm, rCnt; bne MBB
      if (Insts.size() >= 3 &&
          (Prev->getOpcode() == RH850::CMP16_rr ||
           Prev->getOpcode() == RH850::CMP16_ri)) {
        MachineInstr *BoundCmpMI = Prev;
        int IncIdx = -1;
        MachineInstr *IncMI = nullptr;
        Register CntReg;
        int64_t Step = 0;
        Register EndReg;
        std::optional<int64_t> EndImmOpt;
        for (int I = static_cast<int>(Insts.size()) - 3; I >= 0; --I) {
          Register R;
          int64_t S = 0;
          if (!matchSelfAddImm(*Insts[I], R, S))
            continue;
          Register ER;
          std::optional<int64_t> EI;
          if (!extractLoopCompareBound(*BoundCmpMI, R, ER, EI))
            continue;
          if (ER && ER == R)
            continue;
          IncIdx = I;
          IncMI = Insts[I];
          CntReg = R;
          Step = S;
          EndReg = ER;
          EndImmOpt = EI;
          break;
        }
        if (IncMI && !LiveOut.contains(CntReg)) {
          bool Safe = !isPSWReadBeforeDef(
              std::next(MachineBasicBlock::const_iterator(IncMI)),
              MachineBasicBlock::const_iterator(BoundCmpMI), TRI);
          for (size_t I = 0; I + 2 < Insts.size(); ++I) {
            if (static_cast<int>(I) == IncIdx)
              continue;
            if (Insts[I]->readsRegister(CntReg, TRI) ||
                Insts[I]->modifiesRegister(CntReg, TRI)) {
              Safe = false;
              break;
            }
            if (EndReg && Insts[I]->modifiesRegister(EndReg, TRI)) {
              Safe = false;
              break;
            }
            if (Insts[I]->isTerminator()) {
              Safe = false;
              break;
            }
          }
          MachineBasicBlock::iterator PreInsert =
              Preheader->getFirstTerminator();
          if (Safe &&
              isRegDeadOnOtherPreheaderSuccs(*Preheader, MBB, CntReg, TRI) &&
              !isRegReadInRange(PreInsert, Preheader->end(), CntReg, TRI) &&
              computeLoopBodyBytes(MBB, TII) <= MaxLoop32BodyBytes) {
            DebugLoc PreDL = (PreInsert != Preheader->end())
                                 ? PreInsert->getDebugLoc()
                                 : DebugLoc();
            auto TripsOpt = computeStaticTripCount(
                *Preheader, PreInsert, CntReg, EndReg, EndImmOpt, Step, TRI);
            if (TripsOpt) {
              if (tryEmitLoop32(MBB, *Last, Last->getDebugLoc(), TII, CntReg)) {
                emitInitLoopCount(*Preheader, PreInsert, PreDL, TII, CntReg,
                                  *TripsOpt);
                IncMI->eraseFromParent();
                BoundCmpMI->eraseFromParent();
                Last->eraseFromParent();
                return true;
              }
            } else if (Step == 1 || Step == -1) {
              auto InitOpt =
                  findReachingConst(*Preheader, PreInsert, CntReg, TRI);
              std::optional<int64_t> EffEndOpt = EndImmOpt;
              if (!EffEndOpt && EndReg)
                EffEndOpt =
                    findReachingConst(*Preheader, PreInsert, EndReg, TRI);
              bool CanClobberPSW = !isPSWLiveAt(*Preheader, PreInsert, TRI);
              RuntimeInitPlan Plan = planRuntimeLoopCount(
                  Step, CntReg, InitOpt, EndReg, EffEndOpt, CanClobberPSW);
              if (Plan.Kind != RuntimeInitKind::None &&
                  tryEmitLoop32(MBB, *Last, Last->getDebugLoc(), TII, CntReg)) {
                emitRuntimeLoopCount(*Preheader, PreInsert, PreDL, TII, CntReg,
                                     EndReg, Plan);
                IncMI->eraseFromParent();
                BoundCmpMI->eraseFromParent();
                Last->eraseFromParent();
                return true;
              }
            }
          }
        }
      }
    }

    // Pattern 2 (top-tested count-up/down with dead IV):
    //   cmp rEnd/imm, rCnt; be ExitBB; ...body...; add Step, rCnt; br MBB
    if (Insts.size() >= 4 && std::next(MBB.getIterator()) == ExitBB->getIterator() &&
        Last->getOpcode() == RH850::BR16 &&
        Last->getOperand(0).getMBB() == &MBB &&
        (Insts[0]->getOpcode() == RH850::CMP16_rr ||
         Insts[0]->getOpcode() == RH850::CMP16_ri) &&
        Insts[1]->getOpcode() == RH850::BEQ16 &&
        Insts[1]->getOperand(0).getMBB() == ExitBB) {
      MachineInstr *IncMI = Insts[Insts.size() - 2];
      Register CntReg;
      int64_t Step = 0;
      if (!matchSelfAddImm(*IncMI, CntReg, Step) || LiveOut.contains(CntReg))
        return false;

      Register EndReg;
      std::optional<int64_t> EndImmOpt;
      if (!extractLoopCompareBound(*Insts[0], CntReg, EndReg, EndImmOpt))
        return false;
      if (EndReg && EndReg == CntReg)
        return false;

      // Ensure CntReg is unused in body and EndReg is invariant.
      for (size_t I = 2; I + 2 < Insts.size(); ++I) {
        if (Insts[I]->readsRegister(CntReg, TRI) ||
            Insts[I]->modifiesRegister(CntReg, TRI))
          return false;
        if (EndReg && Insts[I]->modifiesRegister(EndReg, TRI))
          return false;
        if (Insts[I]->isTerminator())
          return false;
      }

      MachineBasicBlock::iterator PreInsert = Preheader->getFirstTerminator();
      auto TripsOpt = computeStaticTripCount(*Preheader, PreInsert, CntReg,
                                             EndReg, EndImmOpt, Step, TRI);
      if (TripsOpt) {
        // Only safe if Preheader has a single edge to MBB or CntReg is dead on
        // alternate Preheader successors.
        if (!isRegDeadOnOtherPreheaderSuccs(*Preheader, MBB, CntReg, TRI) ||
            isRegReadInRange(PreInsert, Preheader->end(), CntReg, TRI))
          return false;

        if (!tryEmitTopTestedLoop32(*Preheader, PreInsert, MBB, *Last, TII,
                                    CntReg, *TripsOpt))
          return false;
        Insts[0]->eraseFromParent();
        Insts[1]->eraseFromParent();
        IncMI->eraseFromParent();
        Last->eraseFromParent();
        return true;
      }

      // Guarded runtime top-tested single-block loop: emit counter init and
      // zero-trip guard (cmp 0, rCnt; be ExitBB) in Preheader.
      if (Step != 1 && Step != -1)
        return false;
      if (Preheader == ExitBB)
        return false;
      if (Preheader->succ_size() != 1 ||
          isRegReadInRange(PreInsert, Preheader->end(), CntReg, TRI))
        return false;
      uint64_t LoopBytes = computeLoopBodyBytes(MBB, TII);
      if (LoopBytes > MaxLoop32BodyBytes)
        return false;
      uint64_t GuardDist = estimateBlockDistanceBytes(*Preheader, *ExitBB, TII);
      if (GuardDist > MaxLoop32BodyBytes)
        return false;

      auto InitOpt = findReachingConst(*Preheader, PreInsert, CntReg, TRI);
      std::optional<int64_t> EffEndOpt = EndImmOpt;
      if (!EffEndOpt && EndReg)
        EffEndOpt = findReachingConst(*Preheader, PreInsert, EndReg, TRI);
      bool CanClobberPSW = !isPSWLiveAt(*Preheader, PreInsert, TRI);
      RuntimeInitPlan Plan = planRuntimeLoopCount(Step, CntReg, InitOpt, EndReg,
                                                  EffEndOpt, CanClobberPSW);
      if (Plan.Kind == RuntimeInitKind::None)
        return false;
      if (!CanClobberPSW)
        return false;

      if (!tryEmitLoop32(MBB, *Last, Last->getDebugLoc(), TII, CntReg))
        return false;

      DebugLoc PreDL = (PreInsert != Preheader->end())
                           ? PreInsert->getDebugLoc()
                           : Insts[0]->getDebugLoc();
      emitRuntimeLoopCount(*Preheader, PreInsert, PreDL, TII, CntReg, EndReg,
                           Plan);
      BuildMI(*Preheader, PreInsert, PreDL, TII->get(RH850::CMP16_ri))
          .addReg(CntReg)
          .addImm(0);
      unsigned BeqOpc = (GuardDist <= 230) ? RH850::BEQ16 : RH850::BEQ32;
      BuildMI(*Preheader, PreInsert, PreDL, TII->get(BeqOpc)).addMBB(ExitBB);
      Preheader->addSuccessor(ExitBB);

      Insts[0]->eraseFromParent();
      Insts[1]->eraseFromParent();
      IncMI->eraseFromParent();
      Last->eraseFromParent();
      return true;
    }

    return false;
  }
};

char RH850CompressInstPass::ID = 0;

} // end anonymous namespace

INITIALIZE_PASS(RH850CompressInstPass, DEBUG_TYPE, PASS_NAME, false, false)

FunctionPass *llvm::createRH850CompressInstPass() {
  return new RH850CompressInstPass();
}
