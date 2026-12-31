//===-- TriCoreISelLowering.cpp - TriCore DAG Lowering --------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreISelLowering.h"
#include "RustAutoISelLowering.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreInstrInfo.h"
#include "TriCoreMachineFunctionInfo.h"
#include "TriCoreSubtarget.h"
#include "TriCoreTargetObjectFile.h"
#include "llvm/CodeGen/CallingConvLower.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/CodeGen/SelectionDAG.h"
#include "llvm/IR/GlobalValue.h"
#include "llvm/IR/GlobalVariable.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Target/TargetMachine.h"
#include <algorithm>

using namespace llvm;

#define DEBUG_TYPE "tricore-lower"

static bool CC_TriCore_ByVal(unsigned ValNo, MVT ValVT, MVT LocVT,
                             CCValAssign::LocInfo LocInfo,
                             ISD::ArgFlagsTy ArgFlags, CCState &State) {
  if (!ArgFlags.isByVal())
    return false;
  uint64_t Size = std::max<uint64_t>(4, ArgFlags.getByValSize());
  Size = alignTo(Size, 4);
  Align Alignment =
      Align(std::max<uint64_t>(4, ArgFlags.getNonZeroByValAlign().value()));
  int64_t Offset = State.AllocateStack(Size, Alignment);
  State.addLoc(CCValAssign::getMem(ValNo, ValVT, Offset, LocVT, LocInfo));
  return true;
}

static bool CC_TriCore_Pointer(unsigned ValNo, MVT ValVT, MVT LocVT,
                               CCValAssign::LocInfo LocInfo,
                               ISD::ArgFlagsTy ArgFlags, CCState &State) {
  if (!ArgFlags.isPointer() && !ArgFlags.isSRet())
    return false;
  static const MCPhysReg AddrList[] = {TriCore::A4, TriCore::A5, TriCore::A6,
                                       TriCore::A7};
  if (MCRegister Reg = State.AllocateReg(AddrList)) {
    State.addLoc(CCValAssign::getReg(ValNo, ValVT, Reg, LocVT, LocInfo));
    return true;
  }
  int64_t Offset = State.AllocateStack(4, Align(4));
  State.addLoc(CCValAssign::getMem(ValNo, ValVT, Offset, LocVT, LocInfo));
  return true;
}

static bool RetCC_TriCore_Pointer(unsigned ValNo, MVT ValVT, MVT LocVT,
                                  CCValAssign::LocInfo LocInfo,
                                  ISD::ArgFlagsTy ArgFlags, CCState &State) {
  if (!ArgFlags.isPointer())
    return false;
  if (MCRegister Reg = State.AllocateReg(TriCore::A2)) {
    State.addLoc(CCValAssign::getReg(ValNo, ValVT, Reg, LocVT, LocInfo));
    return true;
  }
  return false;
}

static bool CC_TriCore_Split64(unsigned ValNo, MVT ValVT, MVT LocVT,
                               CCValAssign::LocInfo LocInfo,
                               ISD::ArgFlagsTy ArgFlags, CCState &State) {
  SmallVectorImpl<CCValAssign> &Pending = State.getPendingLocs();
  if (!ArgFlags.isSplit() && Pending.empty())
    return false;

  Pending.push_back(CCValAssign::getPending(ValNo, ValVT, LocVT, LocInfo));
  if (!ArgFlags.isSplitEnd())
    return true;

  if (Pending.size() == 2) {
    MCRegister Reg0, Reg1;
    if (!State.isAllocated(TriCore::D4) && !State.isAllocated(TriCore::D5)) {
      Reg0 = State.AllocateReg(TriCore::D4);
      Reg1 = State.AllocateReg(TriCore::D5);
    } else if (!State.isAllocated(TriCore::D6) &&
               !State.isAllocated(TriCore::D7)) {
      // Leave D5 unallocated so later 32-bit scalar args can backfill it.
      Reg0 = State.AllocateReg(TriCore::D6);
      Reg1 = State.AllocateReg(TriCore::D7);
    }
    if (Reg0 && Reg1) {
      Pending[0].convertToReg(Reg0);
      Pending[1].convertToReg(Reg1);
    } else {
      for (CCValAssign &VA : Pending)
        VA.convertToMem(State.AllocateStack(4, Align(4)));
    }
  } else {
    static const MCPhysReg DRegs[] = {TriCore::D4, TriCore::D5, TriCore::D6,
                                      TriCore::D7};
    for (CCValAssign &VA : Pending) {
      if (MCRegister Reg = State.AllocateReg(DRegs))
        VA.convertToReg(Reg);
      else
        VA.convertToMem(State.AllocateStack(4, Align(4)));
    }
  }

  for (const CCValAssign &VA : Pending)
    State.addLoc(VA);
  Pending.clear();
  return true;
}

#include "TriCoreGenCallingConv.inc"

TriCoreTargetLowering::TriCoreTargetLowering(const TargetMachine &TM,
                                             const TriCoreSubtarget &STI)
    : TargetLowering(TM, STI), Subtarget(STI) {
  addRegisterClass(MVT::i32, &TriCore::DataRegsRegClass);
  addRegisterClass(MVT::Untyped, &TriCore::ExtRegsRegClass);
  if (STI.hasFPU())
    addRegisterClass(MVT::f32, &TriCore::DataRegsRegClass);
  if (STI.hasDFPU())
    addRegisterClass(MVT::f64, &TriCore::ExtRegsRegClass);
  computeRegisterProperties(STI.getRegisterInfo());

  setStackPointerRegisterToSaveRestore(TriCore::A10);
  setBooleanContents(ZeroOrOneBooleanContent);
  setMaxAtomicSizeInBitsSupported(32);
  setMinCmpXchgSizeInBits(32);

  for (MVT VT : MVT::integer_valuetypes()) {
    setLoadExtAction(ISD::EXTLOAD, VT, MVT::i1, Promote);
    setLoadExtAction(ISD::SEXTLOAD, VT, MVT::i1, Promote);
    setLoadExtAction(ISD::ZEXTLOAD, VT, MVT::i1, Promote);
  }
  setLoadExtAction(ISD::EXTLOAD, MVT::i32, MVT::i8, Legal);
  setLoadExtAction(ISD::SEXTLOAD, MVT::i32, MVT::i8, Legal);
  setLoadExtAction(ISD::ZEXTLOAD, MVT::i32, MVT::i8, Legal);
  setLoadExtAction(ISD::EXTLOAD, MVT::i32, MVT::i16, Legal);
  setLoadExtAction(ISD::SEXTLOAD, MVT::i32, MVT::i16, Legal);
  setLoadExtAction(ISD::ZEXTLOAD, MVT::i32, MVT::i16, Legal);

  setTruncStoreAction(MVT::i32, MVT::i8, Legal);
  setTruncStoreAction(MVT::i32, MVT::i16, Legal);
  setTruncStoreAction(MVT::i32, MVT::i1, Expand);

  setOperationAction(ISD::Constant, MVT::i32, Legal);
  setOperationAction(ISD::ADD, MVT::i32, Legal);
  setOperationAction(ISD::SUB, MVT::i32, Legal);
  setOperationAction(ISD::MUL, MVT::i32, Legal);
  setOperationAction(ISD::AND, MVT::i32, Legal);
  setOperationAction(ISD::OR, MVT::i32, Legal);
  setOperationAction(ISD::XOR, MVT::i32, Legal);
  setOperationAction(ISD::SHL, MVT::i32, Legal);
  setOperationAction(ISD::SRL, MVT::i32, Legal);
  setOperationAction(ISD::SRA, MVT::i32, Legal);
  setOperationAction(ISD::LOAD, MVT::i32, Legal);
  setOperationAction(ISD::STORE, MVT::i32, Legal);
  setOperationAction(ISD::BR, MVT::Other, Legal);
  setOperationAction(ISD::BRIND, MVT::Other, Legal);
  setOperationAction(ISD::BR_JT, MVT::Other, Expand);
  setOperationAction(ISD::TRAP, MVT::Other, Legal);
  setOperationAction(ISD::DEBUGTRAP, MVT::Other, Expand);
  setOperationAction(ISD::UBSANTRAP, MVT::Other, Expand);
  setOperationAction(ISD::ATOMIC_FENCE, MVT::Other, Legal);
  setOperationAction(ISD::ATOMIC_LOAD, MVT::i32, Legal);
  setOperationAction(ISD::ATOMIC_STORE, MVT::i32, Legal);
  setOperationAction(ISD::ATOMIC_SWAP, MVT::i32, Legal);
  setOperationAction(ISD::ATOMIC_CMP_SWAP, MVT::i32, Legal);
  setOperationAction(ISD::ATOMIC_CMP_SWAP_WITH_SUCCESS, MVT::i32, Expand);

  setOperationAction(ISD::GlobalAddress, MVT::i32, Custom);
  setOperationAction(ISD::ConstantPool, MVT::i32, Custom);
  setOperationAction(ISD::ExternalSymbol, MVT::i32, Custom);
  setOperationAction(ISD::BlockAddress, MVT::i32, Custom);
  setOperationAction(ISD::JumpTable, MVT::i32, Custom);

  setOperationAction(ISD::BR_CC, MVT::i32, Custom);
  setOperationAction(ISD::SETCC, MVT::i32, Custom);
  setOperationAction(ISD::BRCOND, MVT::Other, Expand);
  setOperationAction(ISD::SELECT, MVT::i32, Legal);
  setOperationAction(ISD::SELECT_CC, MVT::i32, Expand);

  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i1, Expand);
  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i8, Legal);
  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i16, Legal);

  setOperationAction(ISD::SDIV, MVT::i32, Expand);
  setOperationAction(ISD::UDIV, MVT::i32, Expand);
  setOperationAction(ISD::SREM, MVT::i32, Expand);
  setOperationAction(ISD::UREM, MVT::i32, Expand);
  setOperationAction(ISD::SDIVREM, MVT::i32, Legal);
  setOperationAction(ISD::UDIVREM, MVT::i32, Legal);
  if (STI.hasTC18()) {
    setOperationAction(ISD::SDIV, MVT::i64, Custom);
    setOperationAction(ISD::UDIV, MVT::i64, Custom);
    setOperationAction(ISD::SREM, MVT::i64, Custom);
    setOperationAction(ISD::UREM, MVT::i64, Custom);
  }

  for (unsigned Opc :
       {ISD::SMAX,      ISD::SMIN,        ISD::UMAX,       ISD::UMIN,
        ISD::ABS,       ISD::SADDSAT,     ISD::UADDSAT,    ISD::SSUBSAT,
        ISD::USUBSAT,   ISD::MULHS,       ISD::MULHU,      ISD::SMUL_LOHI,
        ISD::UMUL_LOHI, ISD::ADDC,        ISD::ADDE,       ISD::SUBC,
        ISD::SUBE,      ISD::BSWAP,       ISD::BITREVERSE, ISD::CTLZ,
        ISD::CTPOP,     ISD::ROTL,        ISD::ROTR,       ISD::FSHL})
    setOperationAction(Opc, MVT::i32, Legal);

  for (unsigned Opc :
       {ISD::UADDO,     ISD::SADDO,       ISD::USUBO,      ISD::SSUBO,
        ISD::UADDO_CARRY, ISD::USUBO_CARRY, ISD::CTLZ_ZERO_UNDEF, ISD::CTTZ,
        ISD::CTTZ_ZERO_UNDEF, ISD::SMULO, ISD::UMULO,
        ISD::FP_TO_SINT_SAT, ISD::FP_TO_UINT_SAT})
    setOperationAction(Opc, MVT::i32, Expand);

  for (unsigned Opc :
       {ISD::SHL_PARTS, ISD::SRL_PARTS, ISD::SRA_PARTS, ISD::FSHR})
    setOperationAction(Opc, MVT::i32, Custom);

  setOperationAction(ISD::DYNAMIC_STACKALLOC, MVT::i32, Custom);
  setOperationAction(ISD::VASTART, MVT::Other, Custom);
  setOperationAction(ISD::VAARG, MVT::Other, Expand);
  setOperationAction(ISD::VACOPY, MVT::Other, Expand);
  setOperationAction(ISD::VAEND, MVT::Other, Expand);
  setOperationAction(ISD::STACKSAVE, MVT::Other, Expand);
  setOperationAction(ISD::STACKRESTORE, MVT::Other, Expand);
  setOperationAction(ISD::PREFETCH, MVT::Other, Expand);

  static constexpr unsigned FPExpandOps[] = {
      ISD::FCOPYSIGN,     ISD::FREM,           ISD::FSQRT,
      ISD::FSIN,          ISD::FCOS,           ISD::FSINCOS,
      ISD::FPOW,          ISD::FPOWI,          ISD::FLOG,
      ISD::FLOG2,         ISD::FLOG10,         ISD::FEXP,
      ISD::FEXP2,         ISD::FFLOOR,         ISD::FCEIL,
      ISD::FTRUNC,        ISD::FRINT,          ISD::FNEARBYINT,
      ISD::FROUND,        ISD::FROUNDEVEN,     ISD::FMINIMUM,
      ISD::FMAXIMUM,      ISD::FP_TO_SINT_SAT, ISD::FP_TO_UINT_SAT,
      ISD::IS_FPCLASS,    ISD::LRINT,          ISD::LLRINT,
      ISD::LROUND,        ISD::LLROUND,        ISD::FCANONICALIZE,
      ISD::FLDEXP,        ISD::FFREXP,
  };

  if (STI.hasFPU()) {
    setOperationAction(ISD::ConstantFP, MVT::f32, Expand);
    setOperationAction(ISD::FADD, MVT::f32, Legal);
    setOperationAction(ISD::FSUB, MVT::f32, Legal);
    setOperationAction(ISD::FMUL, MVT::f32, Legal);
    setOperationAction(ISD::FDIV, MVT::f32, Legal);
    setOperationAction(ISD::LOAD, MVT::f32, Legal);
    setOperationAction(ISD::STORE, MVT::f32, Legal);
    setOperationAction(ISD::BITCAST, MVT::f32, Legal);
    setOperationAction(ISD::BITCAST, MVT::i32, Legal);
    setOperationAction(ISD::SELECT, MVT::f32, Legal);
    setOperationAction(ISD::SINT_TO_FP, MVT::i32, Legal);
    setOperationAction(ISD::UINT_TO_FP, MVT::i32, Legal);
    setOperationAction(ISD::FP_TO_SINT, MVT::f32, Legal);
    setOperationAction(ISD::FP_TO_UINT, MVT::f32, Legal);
    setOperationAction(ISD::SETCC, MVT::f32, Custom);
    setOperationAction(ISD::BR_CC, MVT::f32, Custom);
    setOperationAction(ISD::SELECT_CC, MVT::f32, Expand);

    setLoadExtAction(ISD::EXTLOAD, MVT::f64, MVT::f32, Expand);
    setTruncStoreAction(MVT::f64, MVT::f32, Expand);
    setLoadExtAction(ISD::EXTLOAD, MVT::f32, MVT::f16, Expand);
    setTruncStoreAction(MVT::f32, MVT::f16, Expand);
    setLoadExtAction(ISD::EXTLOAD, MVT::f32, MVT::bf16, Expand);
    setTruncStoreAction(MVT::f32, MVT::bf16, Expand);
    setLoadExtAction(ISD::EXTLOAD, MVT::f64, MVT::f16, Expand);
    setTruncStoreAction(MVT::f64, MVT::f16, Expand);
    setLoadExtAction(ISD::EXTLOAD, MVT::f64, MVT::bf16, Expand);
    setTruncStoreAction(MVT::f64, MVT::bf16, Expand);

    if (STI.hasTC18()) {
      setOperationAction(ISD::FP_TO_FP16, MVT::f32, Legal);
      setOperationAction(ISD::FP16_TO_FP, MVT::f32, Legal);
    } else {
      setOperationAction(ISD::FP_TO_FP16, MVT::f32, LibCall);
      setOperationAction(ISD::FP16_TO_FP, MVT::f32, LibCall);
    }
    setOperationAction(ISD::FP_TO_BF16, MVT::f32, LibCall);
    setOperationAction(ISD::BF16_TO_FP, MVT::f32, Expand);
    setOperationAction(ISD::STRICT_FP_TO_FP16, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_FP16_TO_FP, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_FP_TO_BF16, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_BF16_TO_FP, MVT::f32, LibCall);

    setOperationAction(ISD::FMA, MVT::f32, Legal);
    if (STI.hasTC18()) {
      setOperationAction(ISD::FNEG, MVT::f32, Legal);
      setOperationAction(ISD::FABS, MVT::f32, Legal);
      setOperationAction(ISD::FMINNUM, MVT::f32, Legal);
      setOperationAction(ISD::FMAXNUM, MVT::f32, Legal);
    }

    for (unsigned Opc : FPExpandOps)
      setOperationAction(Opc, MVT::f32, Expand);

    if (!STI.hasTC18()) {
      setOperationAction(ISD::FNEG, MVT::f32, Expand);
      setOperationAction(ISD::FABS, MVT::f32, Expand);
      setOperationAction(ISD::FMINNUM, MVT::f32, Expand);
      setOperationAction(ISD::FMAXNUM, MVT::f32, Expand);
    }
  }

  if (STI.hasDFPU()) {
    setOperationAction(ISD::ConstantFP, MVT::f64, Expand);
    setOperationAction(ISD::FADD, MVT::f64, Legal);
    setOperationAction(ISD::FSUB, MVT::f64, Legal);
    setOperationAction(ISD::FMUL, MVT::f64, Legal);
    setOperationAction(ISD::FDIV, MVT::f64, Legal);
    setOperationAction(ISD::FMA, MVT::f64, Legal);
    setOperationAction(ISD::FABS, MVT::f64, Legal);
    setOperationAction(ISD::FNEG, MVT::f64, Legal);
    setOperationAction(ISD::FMINNUM, MVT::f64, Legal);
    setOperationAction(ISD::FMAXNUM, MVT::f64, Legal);
    setOperationAction(ISD::LOAD, MVT::f64, Legal);
    setOperationAction(ISD::STORE, MVT::f64, Legal);
    setOperationAction(ISD::SELECT, MVT::f64, Legal);
    setOperationAction(ISD::FP_TO_SINT, MVT::f64, Legal);
    setOperationAction(ISD::FP_TO_UINT, MVT::f64, Legal);
    setOperationAction(ISD::SINT_TO_FP, MVT::i64, Custom);
    setOperationAction(ISD::UINT_TO_FP, MVT::i64, Custom);
    setOperationAction(ISD::FP_TO_SINT, MVT::i64, Custom);
    setOperationAction(ISD::FP_TO_UINT, MVT::i64, Custom);
    setOperationAction(ISD::FP_ROUND, MVT::f32, Legal);
    setOperationAction(ISD::FP_EXTEND, MVT::f64, Legal);
    setOperationAction(ISD::SETCC, MVT::f64, Custom);
    setOperationAction(ISD::BR_CC, MVT::f64, Custom);
    setOperationAction(ISD::SELECT_CC, MVT::f64, Expand);
    setOperationAction(ISD::BITCAST, MVT::f64, Custom);
    setOperationAction(ISD::BITCAST, MVT::i64, Custom);

    for (unsigned Opc : FPExpandOps)
      setOperationAction(Opc, MVT::f64, Expand);
  }
}

TargetLowering::ConstraintType
TriCoreTargetLowering::getConstraintType(StringRef Constraint) const {
  if (Constraint.size() == 1) {
    switch (Constraint[0]) {
    case 'd':
    case 'a':
    case 'e':
      return C_RegisterClass;
    default:
      break;
    }
  }
  return TargetLowering::getConstraintType(Constraint);
}

std::pair<unsigned, const TargetRegisterClass *>
TriCoreTargetLowering::getRegForInlineAsmConstraint(
    const TargetRegisterInfo *TRI, StringRef Constraint, MVT VT) const {
  if (Constraint.size() == 1) {
    switch (Constraint[0]) {
    case 'r':
    case 'd':
      return std::make_pair(0U, &TriCore::DataRegsRegClass);
    case 'a':
      return std::make_pair(0U, &TriCore::AddrRegsRegClass);
    case 'e':
      if (VT == MVT::i64 || VT == MVT::f64 || VT == MVT::Untyped ||
          VT == MVT::Other)
        return std::make_pair(0U, &TriCore::ExtRegsRegClass);
      break;
    default:
      break;
    }
  }
  return TargetLowering::getRegForInlineAsmConstraint(TRI, Constraint, VT);
}

unsigned TriCoreTargetLowering::getNumRegisters(
    LLVMContext &Context, EVT VT, std::optional<MVT> RegisterVT) const {
  if ((VT == MVT::i64 || VT == MVT::f64) && RegisterVT &&
      *RegisterVT == MVT::Untyped)
    return 1;
  return TargetLowering::getNumRegisters(Context, VT, RegisterVT);
}

bool TriCoreTargetLowering::splitValueIntoRegisterParts(
    SelectionDAG &DAG, const SDLoc &DL, SDValue Val, SDValue *Parts,
    unsigned NumParts, MVT PartVT, std::optional<CallingConv::ID> CC) const {
  EVT ValueVT = Val.getValueType();
  if (NumParts == 1 && PartVT == MVT::Untyped) {
    if (ValueVT == MVT::i64) {
      auto [Lo, Hi] = DAG.SplitScalar(Val, DL, MVT::i32, MVT::i32);
      Parts[0] =
          DAG.getNode(TriCoreISD::BUILD_PAIR64, DL, MVT::Untyped, Lo, Hi);
      return true;
    }
    if (ValueVT == MVT::f64) {
      if (Subtarget.hasDFPU()) {
        Parts[0] = DAG.getNode(TriCoreISD::F64_TO_PAIR, DL, MVT::Untyped, Val);
        return true;
      }
      Val = DAG.getBitcast(MVT::i64, Val);
      auto [Lo, Hi] = DAG.SplitScalar(Val, DL, MVT::i32, MVT::i32);
      Parts[0] =
          DAG.getNode(TriCoreISD::BUILD_PAIR64, DL, MVT::Untyped, Lo, Hi);
      return true;
    }
  }
  return false;
}

SDValue TriCoreTargetLowering::joinRegisterPartsIntoValue(
    SelectionDAG &DAG, const SDLoc &DL, const SDValue *Parts, unsigned NumParts,
    MVT PartVT, EVT ValueVT, std::optional<CallingConv::ID> CC) const {
  if (NumParts == 1 && PartVT == MVT::Untyped) {
    if (ValueVT == MVT::i64) {
      SDValue Split = DAG.getNode(TriCoreISD::SPLIT_PAIR64, DL,
                                  DAG.getVTList(MVT::i32, MVT::i32), Parts[0]);
      return DAG.getNode(ISD::BUILD_PAIR, DL, MVT::i64, Split.getValue(0),
                         Split.getValue(1));
    }
    if (ValueVT == MVT::f64) {
      if (Subtarget.hasDFPU())
        return DAG.getNode(TriCoreISD::PAIR_TO_F64, DL, MVT::f64, Parts[0]);
      SDValue Split = DAG.getNode(TriCoreISD::SPLIT_PAIR64, DL,
                                  DAG.getVTList(MVT::i32, MVT::i32), Parts[0]);
      SDValue Pair = DAG.getNode(ISD::BUILD_PAIR, DL, MVT::i64,
                                 Split.getValue(0), Split.getValue(1));
      return DAG.getBitcast(MVT::f64, Pair);
    }
  }
  return SDValue();
}

TargetLowering::AtomicExpansionKind
TriCoreTargetLowering::shouldExpandAtomicRMWInIR(AtomicRMWInst *RMW) const {
  if (RMW->getOperation() == AtomicRMWInst::Xchg &&
      RMW->getType()->getPrimitiveSizeInBits() == 32)
    return AtomicExpansionKind::None;
  return AtomicExpansionKind::CmpXChg;
}

MachineBasicBlock *TriCoreTargetLowering::EmitInstrWithCustomInserter(
    MachineInstr &MI, MachineBasicBlock *BB) const {
  const TargetInstrInfo &TII = *Subtarget.getInstrInfo();
  DebugLoc DL = MI.getDebugLoc();
  MachineFunction *MF = BB->getParent();
  MachineRegisterInfo &MRI = MF->getRegInfo();

  unsigned Opc = MI.getOpcode();
  if (Opc == TriCore::SDIV32_PSEUDO || Opc == TriCore::UDIV32_PSEUDO ||
      Opc == TriCore::SREM32_PSEUDO || Opc == TriCore::UREM32_PSEUDO) {
    Register DstReg = MI.getOperand(0).getReg();
    Register LHS = MI.getOperand(1).getReg();
    Register RHS = MI.getOperand(2).getReg();
    bool IsSigned =
        (Opc == TriCore::SDIV32_PSEUDO || Opc == TriCore::SREM32_PSEUDO);
    bool IsRem =
        (Opc == TriCore::SREM32_PSEUDO || Opc == TriCore::UREM32_PSEUDO);

    Register PairReg = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);
    BuildMI(*BB, MI, DL,
            TII.get(IsSigned ? TriCore::DIV32_rr : TriCore::DIVU32_rr), PairReg)
        .addReg(LHS)
        .addReg(RHS);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), DstReg)
        .addReg(PairReg, 0, IsRem ? TriCore::subreg_odd : TriCore::subreg_even);
    MI.eraseFromParent();
    return BB;
  }

  if (Opc == TriCore::SEL64_PSEUDO) {
    Register DstReg = MI.getOperand(0).getReg();
    Register CondReg = MI.getOperand(1).getReg();
    Register TValReg = MI.getOperand(2).getReg();
    Register FValReg = MI.getOperand(3).getReg();

    Register TLo = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);
    Register THi = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);
    Register FLo = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);
    Register FHi = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);
    Register RLo = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);
    Register RHi = MRI.createVirtualRegister(&TriCore::DataRegsRegClass);

    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), TLo)
        .addReg(TValReg, 0, TriCore::subreg_even);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), THi)
        .addReg(TValReg, 0, TriCore::subreg_odd);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), FLo)
        .addReg(FValReg, 0, TriCore::subreg_even);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), FHi)
        .addReg(FValReg, 0, TriCore::subreg_odd);
    BuildMI(*BB, MI, DL, TII.get(TriCore::SEL32_rrr), RLo)
        .addReg(CondReg)
        .addReg(TLo)
        .addReg(FLo);
    BuildMI(*BB, MI, DL, TII.get(TriCore::SEL32_rrr), RHi)
        .addReg(CondReg)
        .addReg(THi)
        .addReg(FHi);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::REG_SEQUENCE), DstReg)
        .addReg(RLo)
        .addImm(TriCore::subreg_even)
        .addReg(RHi)
        .addImm(TriCore::subreg_odd);
    MI.eraseFromParent();
    return BB;
  }

  if (Opc == TriCore::LDMST_PSEUDO) {
    Register PtrReg = MI.getOperand(0).getReg();
    Register ValReg = MI.getOperand(1).getReg();
    Register MaskReg = MI.getOperand(2).getReg();

    Register AddrReg = MRI.createVirtualRegister(&TriCore::AddrRegsRegClass);
    Register PairIn = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);

    BuildMI(*BB, MI, DL, TII.get(TriCore::MOV_A32_rd), AddrReg).addReg(PtrReg);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::REG_SEQUENCE), PairIn)
        .addReg(ValReg)
        .addImm(TriCore::subreg_even)
        .addReg(MaskReg)
        .addImm(TriCore::subreg_odd);
    BuildMI(*BB, MI, DL, TII.get(TriCore::LDMST32))
        .addReg(AddrReg)
        .addImm(0)
        .addReg(PairIn);

    MI.eraseFromParent();
    return BB;
  }

  if (Opc == TriCore::SWAPMSKW_PSEUDO) {
    Register OldReg = MI.getOperand(0).getReg();
    Register PtrReg = MI.getOperand(1).getReg();
    Register ValReg = MI.getOperand(2).getReg();
    Register MaskReg = MI.getOperand(3).getReg();

    Register AddrReg = MRI.createVirtualRegister(&TriCore::AddrRegsRegClass);
    Register PairIn = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);
    Register PairOut = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);

    BuildMI(*BB, MI, DL, TII.get(TriCore::MOV_A32_rd), AddrReg).addReg(PtrReg);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::REG_SEQUENCE), PairIn)
        .addReg(ValReg)
        .addImm(TriCore::subreg_even)
        .addReg(MaskReg)
        .addImm(TriCore::subreg_odd);
    BuildMI(*BB, MI, DL, TII.get(TriCore::SWAPMSK32_w), PairOut)
        .addReg(AddrReg)
        .addImm(0)
        .addReg(PairIn);
    BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), OldReg)
        .addReg(PairOut, 0, TriCore::subreg_even);

    MI.eraseFromParent();
    return BB;
  }

  assert(Opc == TriCore::ATOMIC_CMP_SWAP_W32_PSEUDO &&
         "Unexpected instruction in TriCore EmitInstrWithCustomInserter");

  Register OldReg = MI.getOperand(0).getReg();
  Register PtrReg = MI.getOperand(1).getReg();
  Register CmpReg = MI.getOperand(2).getReg();
  Register SwapReg = MI.getOperand(3).getReg();

  Register AddrReg = MRI.createVirtualRegister(&TriCore::AddrRegsRegClass);
  Register PairIn = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);
  Register PairOut = MRI.createVirtualRegister(&TriCore::ExtRegsRegClass);

  BuildMI(*BB, MI, DL, TII.get(TriCore::MOV_A32_rd), AddrReg).addReg(PtrReg);
  BuildMI(*BB, MI, DL, TII.get(TargetOpcode::REG_SEQUENCE), PairIn)
      .addReg(SwapReg)
      .addImm(TriCore::subreg_even)
      .addReg(CmpReg)
      .addImm(TriCore::subreg_odd);
  BuildMI(*BB, MI, DL, TII.get(TriCore::CMPSWAP32_w), PairOut)
      .addReg(AddrReg)
      .addImm(0)
      .addReg(PairIn);
  BuildMI(*BB, MI, DL, TII.get(TargetOpcode::COPY), OldReg)
      .addReg(PairOut, 0, TriCore::subreg_even);

  MI.eraseFromParent();
  return BB;
}

const char *TriCoreTargetLowering::getTargetNodeName(unsigned Opcode) const {
  switch (static_cast<TriCoreISD::NodeType>(Opcode)) {
  case TriCoreISD::FIRST_NUMBER:
    break;
  case TriCoreISD::RET_GLUE:
    return "TriCoreISD::RET_GLUE";
  case TriCoreISD::CALL:
    return "TriCoreISD::CALL";
  case TriCoreISD::CALL_IND:
    return "TriCoreISD::CALL_IND";
  case TriCoreISD::TAIL_CALL:
    return "TriCoreISD::TAIL_CALL";
  case TriCoreISD::TAIL_CALL_IND:
    return "TriCoreISD::TAIL_CALL_IND";
  case TriCoreISD::BR_CC:
    return "TriCoreISD::BR_CC";
  case TriCoreISD::SETCC:
    return "TriCoreISD::SETCC";
  case TriCoreISD::FCMP:
    return "TriCoreISD::FCMP";
  case TriCoreISD::DFCMP:
    return "TriCoreISD::DFCMP";
  case TriCoreISD::DIV64:
    return "TriCoreISD::DIV64";
  case TriCoreISD::DIV64U:
    return "TriCoreISD::DIV64U";
  case TriCoreISD::REM64:
    return "TriCoreISD::REM64";
  case TriCoreISD::REM64U:
    return "TriCoreISD::REM64U";
  case TriCoreISD::BUILD_PAIR64:
    return "TriCoreISD::BUILD_PAIR64";
  case TriCoreISD::SPLIT_PAIR64:
    return "TriCoreISD::SPLIT_PAIR64";
  case TriCoreISD::F64_TO_PAIR:
    return "TriCoreISD::F64_TO_PAIR";
  case TriCoreISD::PAIR_TO_F64:
    return "TriCoreISD::PAIR_TO_F64";
  case TriCoreISD::SINT64_TO_F64:
    return "TriCoreISD::SINT64_TO_F64";
  case TriCoreISD::UINT64_TO_F64:
    return "TriCoreISD::UINT64_TO_F64";
  case TriCoreISD::F64_TO_SINT64:
    return "TriCoreISD::F64_TO_SINT64";
  case TriCoreISD::F64_TO_UINT64:
    return "TriCoreISD::F64_TO_UINT64";
  case TriCoreISD::HI:
    return "TriCoreISD::HI";
  case TriCoreISD::LO:
    return "TriCoreISD::LO";
  case TriCoreISD::SDA:
    return "TriCoreISD::SDA";
  case TriCoreISD::SDA2:
    return "TriCoreISD::SDA2";
  case TriCoreISD::SDA3:
    return "TriCoreISD::SDA3";
  case TriCoreISD::SDA4:
    return "TriCoreISD::SDA4";
  case TriCoreISD::ABS18:
    return "TriCoreISD::ABS18";
  }
  return nullptr;
}

SDValue TriCoreTargetLowering::LowerOperation(SDValue Op,
                                              SelectionDAG &DAG) const {
  switch (Op.getOpcode()) {
  case ISD::BR_CC:
    return LowerBR_CC(Op, DAG);
  case ISD::SETCC:
    return LowerSETCC(Op, DAG);
  case ISD::GlobalAddress:
    return LowerGlobalAddress(Op, DAG);
  case ISD::ConstantPool:
    return LowerConstantPool(Op, DAG);
  case ISD::ExternalSymbol:
    return LowerExternalSymbol(Op, DAG);
  case ISD::BlockAddress:
    return LowerBlockAddress(Op, DAG);
  case ISD::JumpTable:
    return LowerJumpTable(Op, DAG);
  case ISD::VASTART:
    return LowerVASTART(Op, DAG);
  case ISD::DYNAMIC_STACKALLOC:
    return LowerDYNAMIC_STACKALLOC(Op, DAG);
  case ISD::FSHR:
    return LowerFSHR(Op, DAG);
  case ISD::SHL_PARTS:
  case ISD::SRL_PARTS:
  case ISD::SRA_PARTS:
    return LowerShiftParts(Op, DAG);
  case ISD::BITCAST:
    return LowerBITCAST(Op, DAG);
  case ISD::SINT_TO_FP:
  case ISD::UINT_TO_FP: {
    if (!Subtarget.hasDFPU() || Op.getValueType() != MVT::f64 ||
        Op.getOperand(0).getValueType() != MVT::i64)
      return SDValue();
    SDLoc dl(Op);
    unsigned TCOpc = (Op.getOpcode() == ISD::SINT_TO_FP)
                         ? TriCoreISD::SINT64_TO_F64
                         : TriCoreISD::UINT64_TO_F64;
    SDValue Zero = DAG.getIntPtrConstant(0, dl);
    SDValue One = DAG.getIntPtrConstant(1, dl);
    SDValue Lo =
        DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), Zero);
    SDValue Hi =
        DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), One);
    return DAG.getNode(TCOpc, dl, MVT::f64, Lo, Hi);
  }
  default:
    llvm_unreachable("Unhandled custom lowering operation in TriCore");
  }
}

SDValue TriCoreTargetLowering::LowerFSHR(SDValue Op, SelectionDAG &DAG) const {
  SDLoc dl(Op);
  MVT VT = Op.getSimpleValueType();
  SDValue Hi = Op.getOperand(0);
  SDValue Lo = Op.getOperand(1);
  SDValue Amt = Op.getOperand(2);

  if (auto *AmtC = dyn_cast<ConstantSDNode>(Amt)) {
    uint32_t Pos = static_cast<uint32_t>(AmtC->getZExtValue()) & 31u;
    if (Pos == 0)
      return Lo;
    return DAG.getNode(ISD::FSHL, dl, VT, Hi, Lo,
                       DAG.getConstant(32u - Pos, dl, VT));
  }

  SDValue Zero = DAG.getConstant(0, dl, VT);
  SDValue NegAmt = DAG.getNode(ISD::SUB, dl, VT, Zero, Amt);
  SDValue Shifted = DAG.getNode(ISD::FSHL, dl, VT, Hi, Lo, NegAmt);
  SDValue Amt5 =
      DAG.getNode(ISD::AND, dl, VT, Amt, DAG.getConstant(31, dl, VT));
  SDValue IsNonZero = DAG.getSetCC(dl, VT, Amt5, Zero, ISD::SETNE);
  return DAG.getNode(ISD::SELECT, dl, VT, IsNonZero, Shifted, Lo);
}

SDValue TriCoreTargetLowering::LowerShiftParts(SDValue Op,
                                               SelectionDAG &DAG) const {
  SDLoc dl(Op);
  SDValue Lo = Op.getOperand(0);
  SDValue Hi = Op.getOperand(1);
  SDValue Amt = Op.getOperand(2);
  MVT VT = Lo.getSimpleValueType();
  unsigned Opc = Op.getOpcode();

  SDValue Zero = DAG.getConstant(0, dl, VT);
  // TriCore SH/SHA treat bit 5 of the shift count as a negative (right) shift,
  // so always mask to 0..31 before emitting 32-bit shift nodes.
  SDValue Amt5 =
      DAG.getNode(ISD::AND, dl, VT, Amt, DAG.getConstant(31, dl, VT));
  SDValue Bit5 =
      DAG.getNode(ISD::AND, dl, VT, Amt, DAG.getConstant(32, dl, VT));
  SDValue IsGe32 = DAG.getSetCC(dl, VT, Bit5, Zero, ISD::SETNE);

  SDValue OutLo, OutHi;
  if (Opc == ISD::SHL_PARTS) {
    SDValue LoLT32 = DAG.getNode(ISD::SHL, dl, VT, Lo, Amt5);
    SDValue HiLT32 = DAG.getNode(ISD::FSHL, dl, VT, Hi, Lo, Amt5);
    OutLo = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, Zero, LoLT32);
    OutHi = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, LoLT32, HiLT32);
  } else {
    bool IsArith = (Opc == ISD::SRA_PARTS);
    SDValue HiLT32 =
        DAG.getNode(IsArith ? ISD::SRA : ISD::SRL, dl, VT, Hi, Amt5);
    SDValue LoLT32 = DAG.getNode(ISD::FSHR, dl, VT, Hi, Lo, Amt5);
    SDValue HiGE32 =
        IsArith ? DAG.getNode(ISD::SRA, dl, VT, Hi, DAG.getConstant(31, dl, VT))
                : Zero;
    OutLo = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, HiLT32, LoLT32);
    OutHi = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, HiGE32, HiLT32);
  }

  return DAG.getMergeValues({OutLo, OutHi}, dl);
}

SDValue TriCoreTargetLowering::LowerBITCAST(SDValue Op,
                                            SelectionDAG &DAG) const {
  if (!Subtarget.hasDFPU() || Op.getValueType() != MVT::f64 ||
      Op.getOperand(0).getValueType() != MVT::i64)
    return SDValue();

  SDLoc dl(Op);
  SDValue Src = Op.getOperand(0);
  SDValue Zero = DAG.getIntPtrConstant(0, dl);
  SDValue One = DAG.getIntPtrConstant(1, dl);
  SDValue Lo = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, Zero);
  SDValue Hi = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, One);
  SDValue Pair =
      DAG.getNode(TriCoreISD::BUILD_PAIR64, dl, MVT::Untyped, Lo, Hi);
  return DAG.getNode(TriCoreISD::PAIR_TO_F64, dl, MVT::f64, Pair);
}

void TriCoreTargetLowering::ReplaceNodeResults(
    SDNode *N, SmallVectorImpl<SDValue> &Results, SelectionDAG &DAG) const {
  SDLoc dl(N);
  switch (N->getOpcode()) {
  case ISD::BITCAST: {
    if (!Subtarget.hasDFPU() || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return;
    SDValue Pair =
        DAG.getNode(TriCoreISD::F64_TO_PAIR, dl, MVT::Untyped, N->getOperand(0));
    SDValue Split = DAG.getNode(TriCoreISD::SPLIT_PAIR64, dl,
                                DAG.getVTList(MVT::i32, MVT::i32), Pair);
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Split.getValue(0), Split.getValue(1)));
    return;
  }
  case ISD::FP_TO_SINT:
  case ISD::FP_TO_UINT: {
    if (!Subtarget.hasDFPU() || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return;
    unsigned TCOpc = (N->getOpcode() == ISD::FP_TO_SINT)
                         ? TriCoreISD::F64_TO_SINT64
                         : TriCoreISD::F64_TO_UINT64;
    SDValue Res = DAG.getNode(TCOpc, dl, DAG.getVTList(MVT::i32, MVT::i32),
                              N->getOperand(0));
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Res.getValue(0), Res.getValue(1)));
    return;
  }
  case ISD::SDIV:
  case ISD::UDIV:
  case ISD::SREM:
  case ISD::UREM:
    break;
  default:
    llvm_unreachable("Unhandled ReplaceNodeResults in TriCore");
  }
  unsigned TCOpc = 0;
  switch (N->getOpcode()) {
  case ISD::SDIV:
    TCOpc = TriCoreISD::DIV64;
    break;
  case ISD::UDIV:
    TCOpc = TriCoreISD::DIV64U;
    break;
  case ISD::SREM:
    TCOpc = TriCoreISD::REM64;
    break;
  case ISD::UREM:
    TCOpc = TriCoreISD::REM64U;
    break;
  default:
    llvm_unreachable("Unhandled ReplaceNodeResults in TriCore");
  }
  if (N->getValueType(0) != MVT::i64 || !Subtarget.hasTC18())
    return;

  SDValue Zero = DAG.getIntPtrConstant(0, dl);
  SDValue One = DAG.getIntPtrConstant(1, dl);
  SDValue LHSLo =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, N->getOperand(0), Zero);
  SDValue LHSHi =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, N->getOperand(0), One);
  SDValue RHSLo =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, N->getOperand(1), Zero);
  SDValue RHSHi =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, N->getOperand(1), One);
  SDValue Res = DAG.getNode(TCOpc, dl, DAG.getVTList(MVT::i32, MVT::i32),
                            {LHSLo, LHSHi, RHSLo, RHSHi});
  Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64, Res.getValue(0),
                                  Res.getValue(1)));
}

static SDValue makeTriCoreHiLoAddress(SDValue TargetSym, const SDLoc &dl,
                                      SelectionDAG &DAG) {
  SDValue Hi = DAG.getNode(TriCoreISD::HI, dl, MVT::i32, TargetSym);
  SDValue Lo = DAG.getNode(TriCoreISD::LO, dl, MVT::i32, TargetSym);
  return DAG.getNode(ISD::ADD, dl, MVT::i32, Hi, Lo);
}

SDValue TriCoreTargetLowering::LowerGlobalAddress(SDValue Op,
                                                  SelectionDAG &DAG) const {
  auto *N = cast<GlobalAddressSDNode>(Op);
  SDLoc dl(Op);
  const GlobalValue *GV = N->getGlobal();
  SDValue TargetSym =
      DAG.getTargetGlobalAddress(GV, dl, MVT::i32, N->getOffset());
  if (const auto *GVA = dyn_cast<GlobalVariable>(GV)) {
    if (GVA->hasAttribute("small-data")) {
      StringRef Mode = GVA->getAttribute("small-data").getValueAsString();
      if (Mode == "z")
        return DAG.getNode(TriCoreISD::ABS18, dl, MVT::i32, TargetSym);
      if (Mode == "s") {
        SectionKind Kind =
            TargetLoweringObjectFile::getKindForGlobal(GVA, getTargetMachine());
        if (Kind.isReadOnly())
          return DAG.getNode(TriCoreISD::SDA2, dl, MVT::i32, TargetSym);
        return DAG.getNode(TriCoreISD::SDA, dl, MVT::i32, TargetSym);
      }
    }
  }
  StringRef Sec = rustauto::getEffectiveGlobalSection(GV, getTargetMachine());
  if (!Sec.empty()) {
    if (Sec == ".zdata" || Sec == ".zbss" || Sec.starts_with(".zdata.") ||
        Sec.starts_with(".zbss."))
      return DAG.getNode(TriCoreISD::ABS18, dl, MVT::i32, TargetSym);
    if (Sec == ".sdata" || Sec == ".sbss" || Sec.starts_with(".sdata.") ||
        Sec.starts_with(".sbss."))
      return DAG.getNode(TriCoreISD::SDA, dl, MVT::i32, TargetSym);
    if (Sec == ".sdata2" || Sec == ".sbss2" || Sec == ".srodata" ||
        Sec == ".zrodata" || Sec.starts_with(".sdata2.") ||
        Sec.starts_with(".sbss2.") || Sec.starts_with(".srodata.") ||
        Sec.starts_with(".zrodata."))
      return DAG.getNode(TriCoreISD::SDA2, dl, MVT::i32, TargetSym);
    if (Sec == ".sdata3" || Sec == ".sbss3" || Sec.starts_with(".a8data") ||
        Sec.starts_with(".sdata3.") || Sec.starts_with(".sbss3."))
      return DAG.getNode(TriCoreISD::SDA3, dl, MVT::i32, TargetSym);
    if (Sec == ".sdata4" || Sec == ".sbss4" || Sec.starts_with(".a9data") ||
        Sec.starts_with(".sdata4.") || Sec.starts_with(".sbss4."))
      return DAG.getNode(TriCoreISD::SDA4, dl, MVT::i32, TargetSym);
    return makeTriCoreHiLoAddress(TargetSym, dl, DAG);
  }
  if (const auto *GO = dyn_cast<GlobalObject>(GV)) {
    const auto &TLOF = static_cast<const TriCoreTargetObjectFile &>(
        *getTargetMachine().getObjFileLowering());
    if (TLOF.isGlobalInSmallSection(GO, getTargetMachine())) {
      SectionKind Kind =
          TargetLoweringObjectFile::getKindForGlobal(GO, getTargetMachine());
      if (Kind.isReadOnly())
        return DAG.getNode(TriCoreISD::SDA2, dl, MVT::i32, TargetSym);
      return DAG.getNode(TriCoreISD::SDA, dl, MVT::i32, TargetSym);
    }
  }
  return makeTriCoreHiLoAddress(TargetSym, dl, DAG);
}

SDValue TriCoreTargetLowering::LowerConstantPool(SDValue Op,
                                                 SelectionDAG &DAG) const {
  return rustauto::lowerConstantPoolCommon(Op, DAG, makeTriCoreHiLoAddress);
}

bool TriCoreTargetLowering::isFPImmLegal(const APFloat &Imm, EVT VT,
                                         bool ForCodeSize) const {
  return rustauto::isFPImmLegalCommon(Imm, VT, ForCodeSize);
}

bool TriCoreTargetLowering::isFMAFasterThanFMulAndFAdd(
    const MachineFunction &MF, EVT VT) const {
  if (!VT.isSimple())
    return false;

  switch (VT.getSimpleVT().SimpleTy) {
  case MVT::f32:
    return Subtarget.hasFPU();
  case MVT::f64:
    return Subtarget.hasDFPU();
  default:
    return false;
  }
}

SDValue TriCoreTargetLowering::LowerExternalSymbol(SDValue Op,
                                                   SelectionDAG &DAG) const {
  auto *N = cast<ExternalSymbolSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetExternalSymbol(N->getSymbol(), MVT::i32);
  return makeTriCoreHiLoAddress(TargetSym, dl, DAG);
}

SDValue TriCoreTargetLowering::LowerBlockAddress(SDValue Op,
                                                 SelectionDAG &DAG) const {
  auto *N = cast<BlockAddressSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetBlockAddress(N->getBlockAddress(), MVT::i32,
                                                N->getOffset());
  return makeTriCoreHiLoAddress(TargetSym, dl, DAG);
}

SDValue TriCoreTargetLowering::LowerJumpTable(SDValue Op,
                                              SelectionDAG &DAG) const {
  auto *N = cast<JumpTableSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetJumpTable(N->getIndex(), MVT::i32);
  return makeTriCoreHiLoAddress(TargetSym, dl, DAG);
}

SDValue TriCoreTargetLowering::LowerVASTART(SDValue Op,
                                            SelectionDAG &DAG) const {
  return rustauto::lowerVAStartCommon<TriCoreMachineFunctionInfo>(Op, DAG);
}

SDValue TriCoreTargetLowering::LowerDYNAMIC_STACKALLOC(
    SDValue Op, SelectionDAG &DAG) const {
  return rustauto::lowerDynamicStackAllocCommon(Op, DAG, TriCore::A10);
}

SDValue TriCoreTargetLowering::LowerFPCmpMask(TriCoreISD::NodeType CmpOpc,
                                              SDValue LHS, SDValue RHS,
                                              ISD::CondCode CC, const SDLoc &dl,
                                              SelectionDAG &DAG) const {
  // TriCore cmp.f / cmp.df bitmask: bit 0 (1) = LT, bit 1 (2) = EQ,
  //                                 bit 2 (4) = GT, bit 3 (8) = UNORD.
  uint32_t MaskBits = 0;
  switch (CC) {
  case ISD::SETOEQ:
  case ISD::SETEQ:
    MaskBits = 0x2;
    break;
  case ISD::SETOGT:
  case ISD::SETGT:
    MaskBits = 0x4;
    break;
  case ISD::SETOGE:
  case ISD::SETGE:
    MaskBits = 0x6;
    break;
  case ISD::SETOLT:
  case ISD::SETLT:
    MaskBits = 0x1;
    break;
  case ISD::SETOLE:
  case ISD::SETLE:
    MaskBits = 0x3;
    break;
  case ISD::SETONE:
    MaskBits = 0x5;
    break;
  case ISD::SETO:
    MaskBits = 0x7;
    break;
  case ISD::SETUO:
    MaskBits = 0x8;
    break;
  case ISD::SETUEQ:
    MaskBits = 0xA;
    break;
  case ISD::SETUGT:
    MaskBits = 0xC;
    break;
  case ISD::SETUGE:
    MaskBits = 0xE;
    break;
  case ISD::SETULT:
    MaskBits = 0x9;
    break;
  case ISD::SETULE:
    MaskBits = 0xB;
    break;
  case ISD::SETUNE:
  case ISD::SETNE:
    MaskBits = 0xD;
    break;
  default:
    llvm_unreachable("Unsupported floating-point CondCode in TriCore");
  }

  SDValue CmpBits = DAG.getNode(CmpOpc, dl, MVT::i32, LHS, RHS);
  return DAG.getNode(ISD::AND, dl, MVT::i32, CmpBits,
                     DAG.getConstant(MaskBits, dl, MVT::i32));
}

SDValue TriCoreTargetLowering::LowerFPSETCC(TriCoreISD::NodeType CmpOpc,
                                            SDValue LHS, SDValue RHS,
                                            ISD::CondCode CC, MVT ResVT,
                                            const SDLoc &dl,
                                            SelectionDAG &DAG) const {
  if (CC == ISD::SETFALSE || CC == ISD::SETFALSE2)
    return DAG.getConstant(0, dl, ResVT);
  if (CC == ISD::SETTRUE || CC == ISD::SETTRUE2)
    return DAG.getConstant(1, dl, ResVT);

  SDValue Masked = LowerFPCmpMask(CmpOpc, LHS, RHS, CC, dl, DAG);
  return DAG.getNode(TriCoreISD::SETCC, dl, ResVT,
                     DAG.getConstant(ISD::SETNE, dl, MVT::i32), Masked,
                     DAG.getConstant(0, dl, MVT::i32));
}

SDValue TriCoreTargetLowering::LowerBR_CC(SDValue Op, SelectionDAG &DAG) const {
  SDValue Chain = Op.getOperand(0);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(1))->get();
  SDValue LHS = Op.getOperand(2);
  SDValue RHS = Op.getOperand(3);
  SDValue Dest = Op.getOperand(4);
  SDLoc dl(Op);

  if (LHS.getValueType() == MVT::f32 || LHS.getValueType() == MVT::f64) {
    if (CC == ISD::SETFALSE || CC == ISD::SETFALSE2)
      return Chain;
    if (CC == ISD::SETTRUE || CC == ISD::SETTRUE2)
      return DAG.getNode(ISD::BR, dl, MVT::Other, Chain, Dest);

    TriCoreISD::NodeType CmpOpc = (LHS.getValueType() == MVT::f64)
                                      ? TriCoreISD::DFCMP
                                      : TriCoreISD::FCMP;
    SDValue Masked = LowerFPCmpMask(CmpOpc, LHS, RHS, CC, dl, DAG);
    return DAG.getNode(TriCoreISD::BR_CC, dl, MVT::Other, Chain,
                       DAG.getConstant(ISD::SETNE, dl, MVT::i32), Masked,
                       DAG.getConstant(0, dl, MVT::i32), Dest);
  }

  CC = rustauto::normalizeIntCC<4, 4>(CC, LHS, RHS, dl, DAG);

  return DAG.getNode(TriCoreISD::BR_CC, dl, MVT::Other, Chain,
                     DAG.getConstant(CC, dl, MVT::i32), LHS, RHS, Dest);
}

SDValue TriCoreTargetLowering::LowerSETCC(SDValue Op, SelectionDAG &DAG) const {
  SDValue LHS = Op.getOperand(0);
  SDValue RHS = Op.getOperand(1);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(2))->get();
  SDLoc dl(Op);
  MVT VT = Op.getSimpleValueType();

  if (LHS.getValueType() == MVT::f32)
    return LowerFPSETCC(TriCoreISD::FCMP, LHS, RHS, CC, VT, dl, DAG);
  if (LHS.getValueType() == MVT::f64)
    return LowerFPSETCC(TriCoreISD::DFCMP, LHS, RHS, CC, VT, dl, DAG);

  CC = rustauto::normalizeIntCC<9, 9>(CC, LHS, RHS, dl, DAG);

  switch (CC) {
  case ISD::SETEQ:
  case ISD::SETNE:
  case ISD::SETLT:
  case ISD::SETULT:
  case ISD::SETGE:
  case ISD::SETUGE:
    break;
  default:
    llvm_unreachable("Unsupported SETCC condition code in TriCore");
  }

  return DAG.getNode(TriCoreISD::SETCC, dl, VT,
                     DAG.getConstant(CC, dl, MVT::i32), LHS, RHS);
}

SDValue TriCoreTargetLowering::LowerFormalArguments(
    SDValue Chain, CallingConv::ID CallConv, bool IsVarArg,
    const SmallVectorImpl<ISD::InputArg> &Ins, const SDLoc &dl,
    SelectionDAG &DAG, SmallVectorImpl<SDValue> &InVals) const {
  MachineFunction &MF = DAG.getMachineFunction();
  MachineFrameInfo &MFI = MF.getFrameInfo();
  MachineRegisterInfo &MRI = MF.getRegInfo();

  SmallVector<CCValAssign, 16> ArgLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, ArgLocs, *DAG.getContext());
  CCInfo.AnalyzeFormalArguments(Ins, CC_TriCore);

  for (unsigned i = 0, e = ArgLocs.size(); i != e; ++i) {
    const CCValAssign &VA = ArgLocs[i];
    const ISD::InputArg &In = Ins[i];
    if (VA.isRegLoc()) {
      EVT RegVT = VA.getLocVT();
      const TargetRegisterClass *RC =
          TriCore::AddrRegsRegClass.contains(VA.getLocReg())
              ? &TriCore::AddrRegsRegClass
          : TriCore::ExtRegsRegClass.contains(VA.getLocReg())
              ? &TriCore::ExtRegsRegClass
              : &TriCore::DataRegsRegClass;
      Register VReg = MRI.createVirtualRegister(RC);
      MRI.addLiveIn(VA.getLocReg(), VReg);
      if (In.Flags.isSRet())
        MF.getInfo<TriCoreMachineFunctionInfo>()->setSRetReturnReg(VReg);
      SDValue ArgIn = DAG.getCopyFromReg(Chain, dl, VReg, RegVT);
      InVals.push_back(ArgIn);
    } else if (In.Flags.isByVal()) {
      uint64_t Size = std::max<uint64_t>(4, In.Flags.getByValSize());
      int FI = MFI.CreateFixedObject(Size, VA.getLocMemOffset(),
                                     /*isImmutable=*/false);
      InVals.push_back(DAG.getFrameIndex(FI, MVT::i32));
    } else {
      int FI = MFI.CreateFixedObject(VA.getLocVT().getStoreSize(),
                                     VA.getLocMemOffset(), true);
      SDValue FIN = DAG.getFrameIndex(FI, MVT::i32);
      InVals.push_back(
          DAG.getLoad(VA.getValVT(), dl, Chain, FIN,
                      MachinePointerInfo::getFixedStack(MF, FI)));
    }
  }

  if (IsVarArg) {
    int VarArgFI = MFI.CreateFixedObject(4, CCInfo.getStackSize(), true);
    MF.getInfo<TriCoreMachineFunctionInfo>()->setVarArgsFrameIndex(VarArgFI);
  }

  return Chain;
}

static rustauto::ABILoweringPolicy getTriCoreABILoweringPolicy() {
  rustauto::ABILoweringPolicy Policy;
  Policy.CallCC = CC_TriCore;
  Policy.VarArgCallCC = CC_TriCore_VarArg;
  Policy.RetCC = RetCC_TriCore;
  Policy.StackPtrReg = TriCore::A10;
  Policy.SRetReturnReg = TriCore::A2;
  Policy.OutgoingStackAlign = 8;
  Policy.CallOpc = TriCoreISD::CALL;
  Policy.CallIndOpc = TriCoreISD::CALL_IND;
  Policy.TailCallOpc = TriCoreISD::TAIL_CALL;
  Policy.TailCallIndOpc = TriCoreISD::TAIL_CALL_IND;
  Policy.RetGlueOpc = TriCoreISD::RET_GLUE;
  Policy.SetPointerReturnFlags = true;
  Policy.RequireEmptyRVLocsForSRet = true;
  Policy.AssertValidSRetReg = false;
  Policy.ChainSRetCopyFromReg = true;
  return Policy;
}

bool TriCoreTargetLowering::isEligibleForTailCallOptimization(
    TargetLowering::CallLoweringInfo &CLI, CCState &CCInfo,
    const SmallVectorImpl<CCValAssign> &ArgLocs) const {
  return rustauto::isEligibleForTailCallOptimizationCommon<
      TriCoreMachineFunctionInfo>(*this, CLI, CCInfo, ArgLocs,
                                  getTriCoreABILoweringPolicy());
}

SDValue TriCoreTargetLowering::LowerCall(
    TargetLowering::CallLoweringInfo &CLI,
    SmallVectorImpl<SDValue> &InVals) const {
  return rustauto::lowerCallCommon<TriCoreMachineFunctionInfo>(
      *this, CLI, InVals, getTriCoreABILoweringPolicy());
}

bool TriCoreTargetLowering::CanLowerReturn(
    CallingConv::ID CallConv, MachineFunction &MF, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs, LLVMContext &Context,
    const Type *RetTy) const {
  return rustauto::canLowerReturnCommon(CallConv, MF, IsVarArg, Outs, Context,
                                        getTriCoreABILoweringPolicy());
}

SDValue TriCoreTargetLowering::LowerReturn(
    SDValue Chain, CallingConv::ID CallConv, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs,
    const SmallVectorImpl<SDValue> &OutVals, const SDLoc &dl,
    SelectionDAG &DAG) const {
  return rustauto::lowerReturnCommon<TriCoreMachineFunctionInfo>(
      Chain, CallConv, IsVarArg, Outs, OutVals, dl, DAG,
      getTriCoreABILoweringPolicy());
}

Register TriCoreTargetLowering::getExceptionPointerRegister(
    const Constant *PersonalityFn) const {
  return TriCore::D4;
}

Register TriCoreTargetLowering::getExceptionSelectorRegister(
    const Constant *PersonalityFn) const {
  return TriCore::D5;
}
