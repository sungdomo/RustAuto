//===-- RH850ISelLowering.cpp - RH850 DAG Lowering ------------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850ISelLowering.h"
#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "RH850InstrInfo.h"
#include "RH850MachineFunctionInfo.h"
#include "RH850Subtarget.h"
#include "RH850TargetObjectFile.h"
#include "llvm/IR/GlobalValue.h"
#include "llvm/IR/GlobalVariable.h"
#include <algorithm>
#include "llvm/CodeGen/CallingConvLower.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineInstrBuilder.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/CodeGen/SelectionDAG.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Target/TargetMachine.h"

using namespace llvm;

#define DEBUG_TYPE "rh850-lower"

static bool CC_RH850_ByVal(unsigned ValNo, MVT ValVT, MVT LocVT,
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

static constexpr MCPhysReg RH850ArgGPRs[] = {RH850::R6, RH850::R7, RH850::R8,
                                             RH850::R9};

static void markRemainingArgGPRsAllocated(CCState &State) {
  for (MCPhysReg R : RH850ArgGPRs)
    if (!State.isAllocated(R))
      State.AllocateReg(R);
}

enum class RH850ArgPairKind { None, R6_R7, R7_R8, R8_R9 };

static RH850ArgPairKind allocateRH850ArgPair(CCState &State, bool UseSuperReg) {
  const bool IsCCRH =
      State.getMachineFunction().getSubtarget<RH850Subtarget>().isCCRHABI();

  if (!State.isAllocated(RH850::R6) && !State.isAllocated(RH850::R7)) {
    if (UseSuperReg) {
      State.AllocateReg(RH850::R6_R7);
    } else {
      State.AllocateReg(RH850::R6);
      State.AllocateReg(RH850::R7);
    }
    return RH850ArgPairKind::R6_R7;
  }
  if (IsCCRH && !State.isAllocated(RH850::R7) &&
      !State.isAllocated(RH850::R8)) {
    State.AllocateReg(RH850::R7);
    State.AllocateReg(RH850::R8);
    return RH850ArgPairKind::R7_R8;
  }
  if (!State.isAllocated(RH850::R8) && !State.isAllocated(RH850::R9)) {
    if (!IsCCRH && !State.isAllocated(RH850::R7))
      State.AllocateReg(RH850::R7);
    if (UseSuperReg) {
      State.AllocateReg(RH850::R8_R9);
    } else {
      State.AllocateReg(RH850::R8);
      State.AllocateReg(RH850::R9);
    }
    return RH850ArgPairKind::R8_R9;
  }

  markRemainingArgGPRsAllocated(State);
  return RH850ArgPairKind::None;
}

static bool CC_RH850_Split64(unsigned ValNo, MVT ValVT, MVT LocVT,
                             CCValAssign::LocInfo LocInfo,
                             ISD::ArgFlagsTy ArgFlags, CCState &State) {
  SmallVectorImpl<CCValAssign> &Pending = State.getPendingLocs();
  if (!ArgFlags.isSplit() && Pending.empty())
    return false;

  Pending.push_back(CCValAssign::getPending(ValNo, ValVT, LocVT, LocInfo));
  if (!ArgFlags.isSplitEnd())
    return true;

  if (Pending.size() == 2) {
    switch (allocateRH850ArgPair(State, /*UseSuperReg=*/false)) {
    case RH850ArgPairKind::R6_R7:
      Pending[0].convertToReg(RH850::R6);
      Pending[1].convertToReg(RH850::R7);
      break;
    case RH850ArgPairKind::R7_R8:
      Pending[0].convertToReg(RH850::R7);
      Pending[1].convertToReg(RH850::R8);
      break;
    case RH850ArgPairKind::R8_R9:
      Pending[0].convertToReg(RH850::R8);
      Pending[1].convertToReg(RH850::R9);
      break;
    case RH850ArgPairKind::None:
      for (CCValAssign &VA : Pending)
        VA.convertToMem(State.AllocateStack(4, Align(4)));
      break;
    }
  } else {
    bool Spilled = false;
    for (CCValAssign &VA : Pending) {
      if (!Spilled) {
        if (MCRegister Reg = State.AllocateReg(RH850ArgGPRs)) {
          VA.convertToReg(Reg);
          continue;
        }
        Spilled = true;
        markRemainingArgGPRsAllocated(State);
      }
      VA.convertToMem(State.AllocateStack(4, Align(4)));
    }
  }

  for (const CCValAssign &VA : Pending)
    State.addLoc(VA);
  Pending.clear();
  return true;
}

static bool CC_RH850_F64(unsigned ValNo, MVT ValVT, MVT LocVT,
                         CCValAssign::LocInfo LocInfo,
                         ISD::ArgFlagsTy ArgFlags, CCState &State) {
  if (ValVT != MVT::f64)
    return false;

  switch (allocateRH850ArgPair(State, /*UseSuperReg=*/true)) {
  case RH850ArgPairKind::R6_R7:
    State.addLoc(
        CCValAssign::getReg(ValNo, ValVT, RH850::R6_R7, LocVT, LocInfo));
    return true;
  case RH850ArgPairKind::R7_R8:
    State.addLoc(
        CCValAssign::getCustomReg(ValNo, ValVT, RH850::R7, MVT::i32, LocInfo));
    State.addLoc(
        CCValAssign::getCustomReg(ValNo, ValVT, RH850::R8, MVT::i32, LocInfo));
    return true;
  case RH850ArgPairKind::R8_R9:
    State.addLoc(
        CCValAssign::getReg(ValNo, ValVT, RH850::R8_R9, LocVT, LocInfo));
    return true;
  case RH850ArgPairKind::None:
    break;
  }

  unsigned Offset = State.AllocateStack(8, Align(4));
  State.addLoc(CCValAssign::getMem(ValNo, ValVT, Offset, LocVT, LocInfo));
  return true;
}

#include "RH850GenCallingConv.inc"

RH850TargetLowering::RH850TargetLowering(const TargetMachine &TM,
                                         const RH850Subtarget &STI)
    : TargetLowering(TM, STI), Subtarget(STI) {
  addRegisterClass(MVT::i32, &RH850::GPRRegClass);
  addRegisterClass(MVT::Untyped, &RH850::GPR64RegClass);
  if (STI.hasFPU()) {
    addRegisterClass(MVT::f32, &RH850::GPRRegClass);
    addRegisterClass(MVT::f64, &RH850::GPR64RegClass);
  }
  if (STI.hasSIMD()) {
    addRegisterClass(MVT::v4f32, &RH850::WRRegClass);
    addRegisterClass(MVT::v4i32, &RH850::WRRegClass);
  }
  computeRegisterProperties(STI.getRegisterInfo());

  setStackPointerRegisterToSaveRestore(RH850::R3);
  setBooleanContents(ZeroOrOneBooleanContent);
  setMaxAtomicSizeInBitsSupported(32);
  setMinCmpXchgSizeInBits(STI.hasG4MH() ? 8 : 32);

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
  setOperationAction(ISD::SELECT_CC, MVT::i32, Custom);
  setOperationAction(ISD::BRCOND, MVT::Other, Expand);
  setOperationAction(ISD::SELECT, MVT::i32, Legal);

  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i1, Expand);
  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i8, Legal);
  setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i16, Legal);

  setOperationAction(ISD::SDIV, MVT::i32, Expand);
  setOperationAction(ISD::UDIV, MVT::i32, Expand);
  setOperationAction(ISD::SREM, MVT::i32, Expand);
  setOperationAction(ISD::UREM, MVT::i32, Expand);
  setOperationAction(ISD::SDIVREM, MVT::i32, Legal);
  setOperationAction(ISD::UDIVREM, MVT::i32, Legal);

  for (unsigned Opc :
       {ISD::MULHS, ISD::MULHU, ISD::SMUL_LOHI, ISD::UMUL_LOHI, ISD::ADDC,
        ISD::ADDE, ISD::SUBC, ISD::SUBE, ISD::BSWAP, ISD::CTLZ,
        ISD::CTLZ_ZERO_UNDEF, ISD::CTTZ, ISD::CTTZ_ZERO_UNDEF, ISD::ROTL,
        ISD::SADDSAT, ISD::SSUBSAT})
    setOperationAction(Opc, MVT::i32, Legal);

  for (unsigned Opc :
       {ISD::SMAX,      ISD::SMIN,        ISD::UMAX,       ISD::UMIN,
        ISD::UADDO,     ISD::SADDO,       ISD::USUBO,      ISD::SSUBO,
        ISD::UADDO_CARRY, ISD::USUBO_CARRY, ISD::BITREVERSE, ISD::CTPOP,
        ISD::ROTR,      ISD::FSHL,        ISD::FSHR,
        ISD::ABS,       ISD::SMULO,       ISD::UMULO,
        ISD::FP_TO_SINT_SAT, ISD::FP_TO_UINT_SAT})
    setOperationAction(Opc, MVT::i32, Expand);

  for (unsigned Opc : {ISD::SHL_PARTS, ISD::SRL_PARTS, ISD::SRA_PARTS})
    setOperationAction(Opc, MVT::i32, Custom);

  setOperationAction(ISD::DYNAMIC_STACKALLOC, MVT::i32, Custom);
  setOperationAction(ISD::VASTART, MVT::Other, Custom);
  setOperationAction(ISD::VAARG, MVT::Other, Expand);
  setOperationAction(ISD::VACOPY, MVT::Other, Expand);
  setOperationAction(ISD::VAEND, MVT::Other, Expand);
  setOperationAction(ISD::STACKSAVE, MVT::Other, Expand);
  setOperationAction(ISD::STACKRESTORE, MVT::Other, Expand);
  setOperationAction(ISD::PREFETCH, MVT::Other, Expand);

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
    setOperationAction(ISD::SELECT_CC, MVT::f32, Custom);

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

    setOperationAction(ISD::FP_TO_FP16, MVT::f32, LibCall);
    setOperationAction(ISD::FP16_TO_FP, MVT::f32, LibCall);
    setOperationAction(ISD::FP_TO_BF16, MVT::f32, LibCall);
    setOperationAction(ISD::BF16_TO_FP, MVT::f32, Expand);
    setOperationAction(ISD::STRICT_FP_TO_FP16, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_FP16_TO_FP, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_FP_TO_BF16, MVT::f32, LibCall);
    setOperationAction(ISD::STRICT_BF16_TO_FP, MVT::f32, LibCall);

    setOperationAction(ISD::FNEG, MVT::f32, Legal);
    setOperationAction(ISD::FABS, MVT::f32, Legal);
    setOperationAction(ISD::FSQRT, MVT::f32, Legal);
    setOperationAction(ISD::FMA, MVT::f32, Legal);
    setOperationAction(ISD::FMINNUM, MVT::f32, Legal);
    setOperationAction(ISD::FMAXNUM, MVT::f32, Legal);

    // Double-precision hardware FPU (MVT::f64 on GPR64 even pairs)
    setOperationAction(ISD::ConstantFP, MVT::f64, Expand);
    for (unsigned Opc :
         {ISD::FADD, ISD::FSUB, ISD::FMUL, ISD::FDIV,
          ISD::FNEG, ISD::FABS, ISD::FSQRT, ISD::FMINNUM, ISD::FMAXNUM,
          ISD::LOAD, ISD::STORE, ISD::SELECT, ISD::FP_EXTEND, ISD::FP_ROUND,
          ISD::FP_TO_SINT, ISD::FP_TO_UINT})
      setOperationAction(Opc, MVT::f64, Legal);
    setOperationAction(ISD::SETCC, MVT::f64, Custom);
    setOperationAction(ISD::BR_CC, MVT::f64, Custom);
    setOperationAction(ISD::SELECT_CC, MVT::f64, Custom);
    setOperationAction(ISD::SINT_TO_FP, MVT::i64, Custom);
    setOperationAction(ISD::UINT_TO_FP, MVT::i64, Custom);
    setOperationAction(ISD::FP_TO_SINT, MVT::i64, Custom);
    setOperationAction(ISD::FP_TO_UINT, MVT::i64, Custom);
    setOperationAction(ISD::BITCAST, MVT::f64, Custom);
    setOperationAction(ISD::BITCAST, MVT::i64, Custom);

    static constexpr unsigned FPExpandOps[] = {
        ISD::FCOPYSIGN,      ISD::FREM,           ISD::FSIN,
        ISD::FCOS,           ISD::FSINCOS,        ISD::FPOW,
        ISD::FPOWI,          ISD::FLOG,           ISD::FLOG2,
        ISD::FLOG10,         ISD::FEXP,           ISD::FEXP2,
        ISD::FFLOOR,         ISD::FCEIL,          ISD::FTRUNC,
        ISD::FRINT,          ISD::FNEARBYINT,     ISD::FROUND,
        ISD::FROUNDEVEN,     ISD::FMINIMUM,       ISD::FMAXIMUM,
        ISD::FP_TO_SINT_SAT, ISD::FP_TO_UINT_SAT, ISD::IS_FPCLASS,
        ISD::LRINT,          ISD::LLRINT,         ISD::LROUND,
        ISD::LLROUND,        ISD::FCANONICALIZE,  ISD::FLDEXP,
        ISD::FFREXP,
    };

    for (unsigned Opc : FPExpandOps) {
      setOperationAction(Opc, MVT::f32, Expand);
      setOperationAction(Opc, MVT::f64, Expand);
    }
    setOperationAction(ISD::FMA, MVT::f64, Expand);
  }

  if (STI.hasSIMD()) {
    for (MVT VVT : {MVT::v4f32, MVT::v4i32}) {
      setOperationAction(ISD::LOAD, VVT, Legal);
      setOperationAction(ISD::STORE, VVT, Legal);
      setOperationAction(ISD::BITCAST, VVT, Legal);
      setOperationAction(ISD::VECTOR_SHUFFLE, VVT, Legal);
      LegalizeAction VecEltAction = (VVT == MVT::v4f32) ? Custom : Expand;
      setOperationAction(ISD::BUILD_VECTOR, VVT, VecEltAction);
      setOperationAction(ISD::EXTRACT_VECTOR_ELT, VVT, VecEltAction);
      setOperationAction(ISD::INSERT_VECTOR_ELT, VVT, VecEltAction);
      setOperationAction(ISD::SCALAR_TO_VECTOR, VVT, VecEltAction);
      setOperationAction(ISD::CONCAT_VECTORS, VVT, Expand);
      setOperationAction(ISD::INSERT_SUBVECTOR, VVT, Expand);
      setOperationAction(ISD::EXTRACT_SUBVECTOR, VVT, Expand);
      setOperationAction(ISD::SELECT, VVT, Expand);
      setOperationAction(ISD::SELECT_CC, VVT, Expand);
      setOperationAction(ISD::VSELECT, VVT, Expand);
      setOperationAction(ISD::SETCC, VVT, Expand);
    }

    for (unsigned Opc :
         {ISD::FADD, ISD::FSUB, ISD::FMUL, ISD::FDIV, ISD::FMA, ISD::FNEG,
          ISD::FABS, ISD::FSQRT, ISD::FMINNUM, ISD::FMAXNUM, ISD::SINT_TO_FP,
          ISD::UINT_TO_FP, ISD::FP_TO_SINT, ISD::FP_TO_UINT})
      setOperationAction(Opc, MVT::v4f32, Legal);

    for (unsigned Opc :
         {ISD::SINT_TO_FP, ISD::UINT_TO_FP})
      setOperationAction(Opc, MVT::v4i32, Legal);

    for (unsigned Opc :
         {ISD::FREM, ISD::FSIN, ISD::FCOS, ISD::FSINCOS, ISD::FPOW,
          ISD::FPOWI, ISD::FLOG, ISD::FLOG2, ISD::FLOG10, ISD::FEXP,
          ISD::FEXP2, ISD::FFLOOR, ISD::FCEIL, ISD::FTRUNC, ISD::FRINT,
          ISD::FNEARBYINT, ISD::FROUND, ISD::FROUNDEVEN, ISD::FCOPYSIGN,
          ISD::FMINIMUM, ISD::FMAXIMUM})
      setOperationAction(Opc, MVT::v4f32, Expand);

    for (unsigned Opc :
         {ISD::ADD, ISD::SUB, ISD::MUL, ISD::AND, ISD::OR, ISD::XOR, ISD::SHL,
          ISD::SRL, ISD::SRA, ISD::SDIV, ISD::UDIV, ISD::SREM, ISD::UREM,
          ISD::ABS, ISD::SMIN, ISD::SMAX, ISD::UMIN, ISD::UMAX, ISD::BSWAP,
          ISD::CTLZ, ISD::CTLZ_ZERO_UNDEF, ISD::CTTZ, ISD::CTTZ_ZERO_UNDEF,
          ISD::CTPOP, ISD::ROTL, ISD::ROTR})
      setOperationAction(Opc, MVT::v4i32, Expand);
  }
}

TargetLowering::ConstraintType
RH850TargetLowering::getConstraintType(StringRef Constraint) const {
  if (Constraint.size() == 1 && Constraint[0] == 'w' && Subtarget.hasSIMD())
    return C_RegisterClass;
  return TargetLowering::getConstraintType(Constraint);
}

std::pair<unsigned, const TargetRegisterClass *>
RH850TargetLowering::getRegForInlineAsmConstraint(
    const TargetRegisterInfo *TRI, StringRef Constraint, MVT VT) const {
  if (Constraint.size() == 1) {
    if (Constraint[0] == 'r') {
      if (VT == MVT::f64 && Subtarget.hasFPU())
        return std::make_pair(0U, &RH850::GPR64RegClass);
      return std::make_pair(0U, &RH850::GPRRegClass);
    }
    if (Constraint[0] == 'w' && Subtarget.hasSIMD())
      return std::make_pair(0U, &RH850::WRRegClass);
  }
  return TargetLowering::getRegForInlineAsmConstraint(TRI, Constraint, VT);
}

bool RH850TargetLowering::allowsMisalignedMemoryAccesses(
    EVT VT, unsigned AddrSpace, Align Alignment,
    MachineMemOperand::Flags Flags, unsigned *Fast) const {
  if (Subtarget.hasSIMD() && (VT == MVT::v4f32 || VT == MVT::v4i32) &&
      Alignment >= Align(4)) {
    if (Fast)
      *Fast = (Alignment >= Align(16)) ? 1 : 0;
    return true;
  }
  return false;
}

TargetLowering::AtomicExpansionKind
RH850TargetLowering::shouldExpandAtomicRMWInIR(AtomicRMWInst *RMW) const {
  if (RMW->getOperation() == AtomicRMWInst::Xchg) {
    unsigned Bits = RMW->getType()->getPrimitiveSizeInBits();
    if (Bits == 32 || (Subtarget.hasG4MH() && (Bits == 8 || Bits == 16)))
      return AtomicExpansionKind::None;
  }
  return AtomicExpansionKind::CmpXChg;
}

const char *RH850TargetLowering::getTargetNodeName(unsigned Opcode) const {
  switch (static_cast<RH850ISD::NodeType>(Opcode)) {
  case RH850ISD::FIRST_NUMBER:
    break;
  case RH850ISD::RET_GLUE:
    return "RH850ISD::RET_GLUE";
  case RH850ISD::CALL:
    return "RH850ISD::CALL";
  case RH850ISD::CALL_IND:
    return "RH850ISD::CALL_IND";
  case RH850ISD::TAIL_CALL:
    return "RH850ISD::TAIL_CALL";
  case RH850ISD::TAIL_CALL_IND:
    return "RH850ISD::TAIL_CALL_IND";
  case RH850ISD::CMP:
    return "RH850ISD::CMP";
  case RH850ISD::BR_CC:
    return "RH850ISD::BR_CC";
  case RH850ISD::SETCC:
    return "RH850ISD::SETCC";
  case RH850ISD::SELECT_CC:
    return "RH850ISD::SELECT_CC";
  case RH850ISD::FBR_CC:
    return "RH850ISD::FBR_CC";
  case RH850ISD::FSETCC:
    return "RH850ISD::FSETCC";
  case RH850ISD::FSELECT_CC:
    return "RH850ISD::FSELECT_CC";
  case RH850ISD::WRAPPER:
    return "RH850ISD::WRAPPER";
  case RH850ISD::SDA:
    return "RH850ISD::SDA";
  case RH850ISD::LDV_W:
    return "RH850ISD::LDV_W";
  case RH850ISD::LDV_W_LANE:
    return "RH850ISD::LDV_W_LANE";
  case RH850ISD::STV_W:
    return "RH850ISD::STV_W";
  case RH850ISD::BUILD_F64:
    return "RH850ISD::BUILD_F64";
  case RH850ISD::SPLIT_F64:
    return "RH850ISD::SPLIT_F64";
  case RH850ISD::SINT64_TO_F64:
    return "RH850ISD::SINT64_TO_F64";
  case RH850ISD::UINT64_TO_F64:
    return "RH850ISD::UINT64_TO_F64";
  case RH850ISD::F64_TO_SINT64:
    return "RH850ISD::F64_TO_SINT64";
  case RH850ISD::F64_TO_UINT64:
    return "RH850ISD::F64_TO_UINT64";
  }
  return nullptr;
}

SDValue RH850TargetLowering::LowerOperation(SDValue Op,
                                            SelectionDAG &DAG) const {
  switch (Op.getOpcode()) {
  case ISD::BR_CC:
    return LowerBR_CC(Op, DAG);
  case ISD::SETCC:
    return LowerSETCC(Op, DAG);
  case ISD::SELECT_CC:
    return LowerSELECT_CC(Op, DAG);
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
  case ISD::SHL_PARTS:
  case ISD::SRL_PARTS:
  case ISD::SRA_PARTS:
    return LowerShiftParts(Op, DAG);
  case ISD::BUILD_VECTOR:
    return LowerBUILD_VECTOR(Op, DAG);
  case ISD::SCALAR_TO_VECTOR:
    return LowerSCALAR_TO_VECTOR(Op, DAG);
  case ISD::INSERT_VECTOR_ELT:
    return LowerINSERT_VECTOR_ELT(Op, DAG);
  case ISD::EXTRACT_VECTOR_ELT:
    return LowerEXTRACT_VECTOR_ELT(Op, DAG);
  case ISD::BITCAST:
    return LowerBITCAST(Op, DAG);
  case ISD::SINT_TO_FP:
  case ISD::UINT_TO_FP: {
    if (!Subtarget.hasFPU() || Op.getValueType() != MVT::f64 ||
        Op.getOperand(0).getValueType() != MVT::i64)
      return SDValue();
    SDLoc dl(Op);
    unsigned RHOpc = (Op.getOpcode() == ISD::SINT_TO_FP)
                         ? RH850ISD::SINT64_TO_F64
                         : RH850ISD::UINT64_TO_F64;
    SDValue Zero = DAG.getIntPtrConstant(0, dl);
    SDValue One = DAG.getIntPtrConstant(1, dl);
    SDValue Lo =
        DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), Zero);
    SDValue Hi =
        DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), One);
    return DAG.getNode(RHOpc, dl, MVT::f64, Lo, Hi);
  }
  default:
    llvm_unreachable("Unhandled custom lowering operation in RH850");
  }
}

SDValue RH850TargetLowering::LowerBITCAST(SDValue Op, SelectionDAG &DAG) const {
  if (!Subtarget.hasFPU() || Op.getValueType() != MVT::f64 ||
      Op.getOperand(0).getValueType() != MVT::i64)
    return SDValue();

  SDLoc dl(Op);
  SDValue Src = Op.getOperand(0);
  SDValue Zero = DAG.getIntPtrConstant(0, dl);
  SDValue One = DAG.getIntPtrConstant(1, dl);
  SDValue Lo = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, Zero);
  SDValue Hi = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, One);
  return DAG.getNode(RH850ISD::BUILD_F64, dl, MVT::f64, Lo, Hi);
}

void RH850TargetLowering::ReplaceNodeResults(
    SDNode *N, SmallVectorImpl<SDValue> &Results, SelectionDAG &DAG) const {
  SDLoc dl(N);
  switch (N->getOpcode()) {
  case ISD::BITCAST: {
    if (!Subtarget.hasFPU() || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return;
    SDValue Split = DAG.getNode(RH850ISD::SPLIT_F64, dl,
                                DAG.getVTList(MVT::i32, MVT::i32),
                                N->getOperand(0));
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Split.getValue(0), Split.getValue(1)));
    return;
  }
  case ISD::FP_TO_SINT:
  case ISD::FP_TO_UINT: {
    if (!Subtarget.hasFPU() || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return;
    unsigned RHOpc = (N->getOpcode() == ISD::FP_TO_SINT)
                         ? RH850ISD::F64_TO_SINT64
                         : RH850ISD::F64_TO_UINT64;
    SDValue Res = DAG.getNode(RHOpc, dl, DAG.getVTList(MVT::i32, MVT::i32),
                              N->getOperand(0));
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Res.getValue(0), Res.getValue(1)));
    return;
  }
  default:
    llvm_unreachable("Unhandled ReplaceNodeResults in RH850");
  }
}

SDValue RH850TargetLowering::LowerBUILD_VECTOR(SDValue Op,
                                               SelectionDAG &DAG) const {
  if (Op.getValueType() != MVT::v4f32)
    return SDValue();
  auto *BVN = cast<BuildVectorSDNode>(Op);
  SDValue Splat = BVN->getSplatValue();
  if (!Splat)
    return SDValue();
  if (Splat.isUndef())
    return DAG.getUNDEF(MVT::v4f32);
  if (Splat.getValueType() != MVT::f32)
    return SDValue();

  SDLoc dl(Op);
  MachineFunction &MF = DAG.getMachineFunction();
  SDValue StackPtr = DAG.CreateStackTemporary(MVT::f32, 4);
  int FI = cast<FrameIndexSDNode>(StackPtr)->getIndex();
  MachinePointerInfo MPI = MachinePointerInfo::getFixedStack(MF, FI);
  SDValue StoreCh =
      DAG.getStore(DAG.getEntryNode(), dl, Splat, StackPtr, MPI, Align(4));
  MachineMemOperand *MMO =
      MF.getMachineMemOperand(MPI, MachineMemOperand::MOLoad, 4, Align(4));
  SDVTList VTs = DAG.getVTList(MVT::v4f32, MVT::Other);
  SDValue Ops[] = {StoreCh, DAG.getTargetConstant(15, dl, MVT::i32), StackPtr};
  return DAG.getMemIntrinsicNode(RH850ISD::LDV_W, dl, VTs, Ops, MVT::f32, MMO);
}

SDValue RH850TargetLowering::LowerSCALAR_TO_VECTOR(SDValue Op,
                                                   SelectionDAG &DAG) const {
  if (Op.getValueType() != MVT::v4f32)
    return SDValue();
  SDValue Val = Op.getOperand(0);
  if (Val.isUndef())
    return DAG.getUNDEF(MVT::v4f32);
  if (Val.getValueType() != MVT::f32)
    return SDValue();

  SDLoc dl(Op);
  MachineFunction &MF = DAG.getMachineFunction();
  SDValue StackPtr = DAG.CreateStackTemporary(MVT::f32, 4);
  int FI = cast<FrameIndexSDNode>(StackPtr)->getIndex();
  MachinePointerInfo MPI = MachinePointerInfo::getFixedStack(MF, FI);
  SDValue StoreCh =
      DAG.getStore(DAG.getEntryNode(), dl, Val, StackPtr, MPI, Align(4));
  MachineMemOperand *MMO =
      MF.getMachineMemOperand(MPI, MachineMemOperand::MOLoad, 4, Align(4));
  SDVTList VTs = DAG.getVTList(MVT::v4f32, MVT::Other);
  SDValue Ops[] = {StoreCh, DAG.getTargetConstant(1, dl, MVT::i32), StackPtr};
  return DAG.getMemIntrinsicNode(RH850ISD::LDV_W, dl, VTs, Ops, MVT::f32, MMO);
}

SDValue RH850TargetLowering::LowerINSERT_VECTOR_ELT(SDValue Op,
                                                    SelectionDAG &DAG) const {
  if (Op.getValueType() != MVT::v4f32)
    return SDValue();
  SDValue Vec = Op.getOperand(0);
  SDValue Val = Op.getOperand(1);
  SDValue Idx = Op.getOperand(2);
  auto *CN = dyn_cast<ConstantSDNode>(Idx);
  if (!CN || CN->getZExtValue() >= 4 || Val.getValueType() != MVT::f32)
    return SDValue();
  if (Val.isUndef())
    return Vec;

  unsigned Lane = static_cast<unsigned>(CN->getZExtValue());
  unsigned Mask = 1u << Lane;
  SDLoc dl(Op);
  MachineFunction &MF = DAG.getMachineFunction();
  SDValue StackPtr = DAG.CreateStackTemporary(MVT::f32, 4);
  int FI = cast<FrameIndexSDNode>(StackPtr)->getIndex();
  MachinePointerInfo MPI = MachinePointerInfo::getFixedStack(MF, FI);
  SDValue StoreCh =
      DAG.getStore(DAG.getEntryNode(), dl, Val, StackPtr, MPI, Align(4));
  MachineMemOperand *MMO =
      MF.getMachineMemOperand(MPI, MachineMemOperand::MOLoad, 4, Align(4));
  SDVTList VTs = DAG.getVTList(MVT::v4f32, MVT::Other);
  if (Vec.isUndef()) {
    SDValue Ops[] = {StoreCh, DAG.getTargetConstant(Mask, dl, MVT::i32),
                     StackPtr};
    return DAG.getMemIntrinsicNode(RH850ISD::LDV_W, dl, VTs, Ops, MVT::f32,
                                   MMO);
  }
  SDValue Ops[] = {StoreCh, Vec, DAG.getTargetConstant(Mask, dl, MVT::i32),
                   StackPtr};
  return DAG.getMemIntrinsicNode(RH850ISD::LDV_W_LANE, dl, VTs, Ops, MVT::f32,
                                 MMO);
}

SDValue RH850TargetLowering::LowerEXTRACT_VECTOR_ELT(SDValue Op,
                                                     SelectionDAG &DAG) const {
  SDValue Vec = Op.getOperand(0);
  SDValue Idx = Op.getOperand(1);
  if (Vec.getValueType() != MVT::v4f32 || Op.getValueType() != MVT::f32)
    return SDValue();
  auto *CN = dyn_cast<ConstantSDNode>(Idx);
  if (!CN || CN->getZExtValue() >= 4)
    return SDValue();
  if (Vec.isUndef())
    return DAG.getUNDEF(MVT::f32);

  unsigned Lane = static_cast<unsigned>(CN->getZExtValue());
  SDLoc dl(Op);
  MachineFunction &MF = DAG.getMachineFunction();
  SDValue StackPtr = DAG.CreateStackTemporary(MVT::f32, 4);
  int FI = cast<FrameIndexSDNode>(StackPtr)->getIndex();
  MachinePointerInfo MPI = MachinePointerInfo::getFixedStack(MF, FI);
  MachineMemOperand *MMO =
      MF.getMachineMemOperand(MPI, MachineMemOperand::MOStore, 4, Align(4));
  SDVTList VTs = DAG.getVTList(MVT::Other);
  SDValue Ops[] = {DAG.getEntryNode(),
                   DAG.getTargetConstant(Lane, dl, MVT::i32), Vec, StackPtr};
  SDValue StoreCh =
      DAG.getMemIntrinsicNode(RH850ISD::STV_W, dl, VTs, Ops, MVT::f32, MMO);
  return DAG.getLoad(MVT::f32, dl, StoreCh, StackPtr, MPI, Align(4));
}

SDValue RH850TargetLowering::LowerShiftParts(SDValue Op,
                                             SelectionDAG &DAG) const {
  SDLoc dl(Op);
  SDValue Lo = Op.getOperand(0);
  SDValue Hi = Op.getOperand(1);
  SDValue Amt = Op.getOperand(2);
  MVT VT = Lo.getSimpleValueType();
  unsigned Opc = Op.getOpcode();

  SDValue Zero = DAG.getConstant(0, dl, VT);
  SDValue One = DAG.getConstant(1, dl, VT);
  SDValue Mask31 = DAG.getConstant(31, dl, VT);
  SDValue Amt5 = DAG.getNode(ISD::AND, dl, VT, Amt, Mask31);
  // Inv = 31 - Amt5 so a 1-bit pre-shift followed by an Inv shift computes
  // the cross-word bits without 32-bit shift overflow when Amt5 == 0.
  SDValue Inv = DAG.getNode(ISD::XOR, dl, VT, Amt5, Mask31);
  SDValue Bit5 =
      DAG.getNode(ISD::AND, dl, VT, Amt, DAG.getConstant(32, dl, VT));
  SDValue IsGe32 = DAG.getSetCC(dl, VT, Bit5, Zero, ISD::SETNE);

  SDValue OutLo, OutHi;
  if (Opc == ISD::SHL_PARTS) {
    SDValue LoLT32 = DAG.getNode(ISD::SHL, dl, VT, Lo, Amt5);
    SDValue HiShifted = DAG.getNode(ISD::SHL, dl, VT, Hi, Amt5);
    SDValue Carry = DAG.getNode(
        ISD::SRL, dl, VT, DAG.getNode(ISD::SRL, dl, VT, Lo, One), Inv);
    SDValue HiLT32 = DAG.getNode(ISD::OR, dl, VT, HiShifted, Carry);
    OutLo = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, Zero, LoLT32);
    OutHi = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, LoLT32, HiLT32);
  } else {
    bool IsArith = (Opc == ISD::SRA_PARTS);
    SDValue HiLT32 =
        DAG.getNode(IsArith ? ISD::SRA : ISD::SRL, dl, VT, Hi, Amt5);
    SDValue LoShifted = DAG.getNode(ISD::SRL, dl, VT, Lo, Amt5);
    SDValue Carry = DAG.getNode(
        ISD::SHL, dl, VT, DAG.getNode(ISD::SHL, dl, VT, Hi, One), Inv);
    SDValue LoLT32 = DAG.getNode(ISD::OR, dl, VT, LoShifted, Carry);
    SDValue HiGE32 =
        IsArith ? DAG.getNode(ISD::SRA, dl, VT, Hi, Mask31) : Zero;
    OutLo = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, HiLT32, LoLT32);
    OutHi = DAG.getNode(ISD::SELECT, dl, VT, IsGe32, HiGE32, HiLT32);
  }

  return DAG.getMergeValues({OutLo, OutHi}, dl);
}

static StringRef getEffectiveRH850GlobalSection(const GlobalValue *GV,
                                                const TargetMachine &TM) {
  if (GV->hasSection())
    return GV->getSection();
  const auto *GVA = dyn_cast<GlobalVariable>(GV);
  if (!GVA || GVA->isDeclaration())
    return StringRef();
  SectionKind Kind = TargetLoweringObjectFile::getKindForGlobal(GVA, TM);
  if (Kind.isBSS() && GVA->hasAttribute("bss-section"))
    return GVA->getAttribute("bss-section").getValueAsString();
  if (Kind.isData() && GVA->hasAttribute("data-section"))
    return GVA->getAttribute("data-section").getValueAsString();
  if (Kind.isReadOnly() && GVA->hasAttribute("rodata-section"))
    return GVA->getAttribute("rodata-section").getValueAsString();
  if (Kind.isReadOnlyWithRel() && GVA->hasAttribute("relro-section"))
    return GVA->getAttribute("relro-section").getValueAsString();
  return StringRef();
}

SDValue RH850TargetLowering::LowerGlobalAddress(SDValue Op,
                                                SelectionDAG &DAG) const {
  auto *N = cast<GlobalAddressSDNode>(Op);
  SDLoc dl(Op);
  const GlobalValue *GV = N->getGlobal();
  SDValue TargetSym =
      DAG.getTargetGlobalAddress(GV, dl, MVT::i32, N->getOffset());
  if (const auto *GVA = dyn_cast<GlobalVariable>(GV)) {
    if (GVA->hasAttribute("small-data")) {
      StringRef Mode = GVA->getAttribute("small-data").getValueAsString();
      if (Mode == "s")
        return DAG.getNode(RH850ISD::SDA, dl, MVT::i32, TargetSym);
    }
  }
  StringRef Sec = getEffectiveRH850GlobalSection(GV, getTargetMachine());
  if (!Sec.empty()) {
    if (Sec == ".sdata" || Sec == ".sbss" || Sec.starts_with(".sdata.") ||
        Sec.starts_with(".sbss."))
      return DAG.getNode(RH850ISD::SDA, dl, MVT::i32, TargetSym);
    return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
  }
  if (const auto *GO = dyn_cast<GlobalObject>(GV)) {
    const auto &TLOF = static_cast<const RH850TargetObjectFile &>(
        *getTargetMachine().getObjFileLowering());
    if (TLOF.isGlobalInSmallSection(GO, getTargetMachine()))
      return DAG.getNode(RH850ISD::SDA, dl, MVT::i32, TargetSym);
  }
  return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
}

SDValue RH850TargetLowering::LowerVASTART(SDValue Op,
                                          SelectionDAG &DAG) const {
  MachineFunction &MF = DAG.getMachineFunction();
  auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
  SDLoc dl(Op);
  SDValue FI = DAG.getFrameIndex(FuncInfo->getVarArgsFrameIndex(), MVT::i32);
  const Value *SV = cast<SrcValueSDNode>(Op.getOperand(2))->getValue();
  return DAG.getStore(Op.getOperand(0), dl, FI, Op.getOperand(1),
                      MachinePointerInfo(SV));
}

SDValue RH850TargetLowering::LowerDYNAMIC_STACKALLOC(SDValue Op,
                                                     SelectionDAG &DAG) const {
  SDLoc dl(Op);
  SDValue Chain = Op.getOperand(0);
  SDValue Size = Op.getOperand(1);
  SDValue AlignVal = Op.getOperand(2);

  // Maintain 8-byte alignment for dynamic allocations.
  SDValue AlignedSize = DAG.getNode(ISD::ADD, dl, MVT::i32, Size,
                                    DAG.getConstant(7, dl, MVT::i32));
  AlignedSize = DAG.getNode(ISD::AND, dl, MVT::i32, AlignedSize,
                            DAG.getConstant(~7u, dl, MVT::i32));

  SDValue SP = DAG.getCopyFromReg(Chain, dl, RH850::R3, MVT::i32);
  Chain = SP.getValue(1);
  SDValue NewSP = DAG.getNode(ISD::SUB, dl, MVT::i32, SP, AlignedSize);

  if (auto *AlignC = dyn_cast<ConstantSDNode>(AlignVal)) {
    uint64_t A = AlignC->getZExtValue();
    if (A > 8)
      NewSP = DAG.getNode(ISD::AND, dl, MVT::i32, NewSP,
                          DAG.getConstant(~static_cast<uint32_t>(A - 1), dl,
                                          MVT::i32));
  }

  Chain = DAG.getCopyToReg(Chain, dl, RH850::R3, NewSP);
  return DAG.getMergeValues({NewSP, Chain}, dl);
}

SDValue RH850TargetLowering::LowerConstantPool(SDValue Op,
                                               SelectionDAG &DAG) const {
  auto *CP = cast<ConstantPoolSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym =
      CP->isMachineConstantPoolEntry()
          ? DAG.getTargetConstantPool(CP->getMachineCPVal(), MVT::i32,
                                      CP->getAlign(), CP->getOffset())
          : DAG.getTargetConstantPool(CP->getConstVal(), MVT::i32,
                                      CP->getAlign(), CP->getOffset());
  return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
}

bool RH850TargetLowering::isFPImmLegal(const APFloat &Imm, EVT VT,
                                       bool ForCodeSize) const {
  if (VT == MVT::f32) {
    uint32_t Bits = static_cast<uint32_t>(Imm.bitcastToAPInt().getZExtValue());
    int32_t SBits = static_cast<int32_t>(Bits);
    if (isInt<16>(SBits) || (Bits & 0xFFFFu) == 0)
      return true;
    return !ForCodeSize;
  }
  if (VT == MVT::f64) {
    uint64_t Bits = Imm.bitcastToAPInt().getZExtValue();
    uint32_t Lo = static_cast<uint32_t>(Bits & 0xFFFFFFFFu);
    uint32_t Hi = static_cast<uint32_t>(Bits >> 32);
    int32_t SHi = static_cast<int32_t>(Hi);
    return Lo == 0 && (isInt<16>(SHi) || (Hi & 0xFFFFu) == 0);
  }
  return false;
}

bool RH850TargetLowering::isFMAFasterThanFMulAndFAdd(const MachineFunction &MF,
                                                     EVT VT) const {
  if (!VT.isSimple())
    return false;

  switch (VT.getSimpleVT().SimpleTy) {
  case MVT::f32:
    return Subtarget.hasFPU();
  case MVT::v4f32:
    return Subtarget.hasSIMD();
  default:
    return false;
  }
}

SDValue RH850TargetLowering::LowerExternalSymbol(SDValue Op,
                                                 SelectionDAG &DAG) const {
  auto *N = cast<ExternalSymbolSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetExternalSymbol(N->getSymbol(), MVT::i32);
  return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
}

SDValue RH850TargetLowering::LowerBlockAddress(SDValue Op,
                                               SelectionDAG &DAG) const {
  auto *N = cast<BlockAddressSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetBlockAddress(N->getBlockAddress(), MVT::i32,
                                                N->getOffset());
  return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
}

SDValue RH850TargetLowering::LowerJumpTable(SDValue Op,
                                            SelectionDAG &DAG) const {
  auto *N = cast<JumpTableSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetJumpTable(N->getIndex(), MVT::i32);
  return DAG.getNode(RH850ISD::WRAPPER, dl, MVT::i32, TargetSym);
}

static ISD::CondCode normalizeRH850CC(ISD::CondCode CC, SDValue &LHS,
                                       SDValue &RHS, const SDLoc &dl,
                                       SelectionDAG &DAG) {
  switch (CC) {
  case ISD::SETGT:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Next = CN->getSExtValue() + 1;
      if (isInt<5>(Next)) {
        RHS = DAG.getConstant(static_cast<uint32_t>(Next), dl, MVT::i32);
        return ISD::SETGE;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETLT;
  case ISD::SETLE:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Next = CN->getSExtValue() + 1;
      if (isInt<5>(Next)) {
        RHS = DAG.getConstant(static_cast<uint32_t>(Next), dl, MVT::i32);
        return ISD::SETLT;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETGE;
  case ISD::SETUGT:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      uint64_t Next = CN->getZExtValue() + 1;
      if (isUInt<4>(Next)) {
        RHS = DAG.getConstant(Next, dl, MVT::i32);
        return ISD::SETUGE;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETULT;
  case ISD::SETULE:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      uint64_t Next = CN->getZExtValue() + 1;
      if (isUInt<4>(Next)) {
        RHS = DAG.getConstant(Next, dl, MVT::i32);
        return ISD::SETULT;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETUGE;
  default:
    return CC;
  }
}

SDValue RH850TargetLowering::LowerBR_CC(SDValue Op, SelectionDAG &DAG) const {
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
    return DAG.getNode(RH850ISD::FBR_CC, dl, MVT::Other, Chain,
                       DAG.getConstant(CC, dl, MVT::i32), LHS, RHS, Dest);
  }

  CC = normalizeRH850CC(CC, LHS, RHS, dl, DAG);
  return DAG.getNode(RH850ISD::BR_CC, dl, MVT::Other, Chain,
                     DAG.getConstant(CC, dl, MVT::i32), LHS, RHS, Dest);
}

SDValue RH850TargetLowering::LowerSETCC(SDValue Op, SelectionDAG &DAG) const {
  SDValue LHS = Op.getOperand(0);
  SDValue RHS = Op.getOperand(1);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(2))->get();
  SDLoc dl(Op);
  MVT VT = Op.getSimpleValueType();

  if (LHS.getValueType() == MVT::f32 || LHS.getValueType() == MVT::f64) {
    if (CC == ISD::SETFALSE || CC == ISD::SETFALSE2)
      return DAG.getConstant(0, dl, VT);
    if (CC == ISD::SETTRUE || CC == ISD::SETTRUE2)
      return DAG.getConstant(1, dl, VT);
    return DAG.getNode(RH850ISD::FSETCC, dl, VT,
                       DAG.getConstant(CC, dl, MVT::i32), LHS, RHS);
  }

  CC = normalizeRH850CC(CC, LHS, RHS, dl, DAG);
  return DAG.getNode(RH850ISD::SETCC, dl, VT,
                     DAG.getConstant(CC, dl, MVT::i32), LHS, RHS);
}

SDValue RH850TargetLowering::LowerSELECT_CC(SDValue Op,
                                            SelectionDAG &DAG) const {
  SDValue LHS = Op.getOperand(0);
  SDValue RHS = Op.getOperand(1);
  SDValue TVal = Op.getOperand(2);
  SDValue FVal = Op.getOperand(3);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(4))->get();
  SDLoc dl(Op);
  MVT VT = Op.getSimpleValueType();

  if (LHS.getValueType() == MVT::f32 || LHS.getValueType() == MVT::f64) {
    if (CC == ISD::SETFALSE || CC == ISD::SETFALSE2)
      return FVal;
    if (CC == ISD::SETTRUE || CC == ISD::SETTRUE2)
      return TVal;
    return DAG.getNode(RH850ISD::FSELECT_CC, dl, VT, LHS, RHS, TVal, FVal,
                       DAG.getConstant(CC, dl, MVT::i32));
  }

  CC = normalizeRH850CC(CC, LHS, RHS, dl, DAG);
  return DAG.getNode(RH850ISD::SELECT_CC, dl, VT, LHS, RHS, TVal, FVal,
                     DAG.getConstant(CC, dl, MVT::i32));
}

SDValue RH850TargetLowering::LowerFormalArguments(
    SDValue Chain, CallingConv::ID CallConv, bool IsVarArg,
    const SmallVectorImpl<ISD::InputArg> &Ins, const SDLoc &dl,
    SelectionDAG &DAG, SmallVectorImpl<SDValue> &InVals) const {
  MachineFunction &MF = DAG.getMachineFunction();
  MachineFrameInfo &MFI = MF.getFrameInfo();
  MachineRegisterInfo &MRI = MF.getRegInfo();

  SmallVector<CCValAssign, 16> ArgLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, ArgLocs, *DAG.getContext());
  CCInfo.AnalyzeFormalArguments(Ins, CC_RH850_CCRH);

  for (unsigned i = 0, e = ArgLocs.size(); i != e; ++i) {
    const CCValAssign &VA = ArgLocs[i];
    const ISD::InputArg &In = Ins[VA.getValNo()];
    if (VA.needsCustom()) {
      assert(VA.getValVT() == MVT::f64 && i + 1 < e &&
             "Unexpected custom CCValAssign in RH850 LowerFormalArguments");
      const CCValAssign &HiVA = ArgLocs[++i];
      Register LoVReg = MRI.createVirtualRegister(&RH850::GPRRegClass);
      Register HiVReg = MRI.createVirtualRegister(&RH850::GPRRegClass);
      MRI.addLiveIn(VA.getLocReg(), LoVReg);
      MRI.addLiveIn(HiVA.getLocReg(), HiVReg);
      SDValue Lo = DAG.getCopyFromReg(Chain, dl, LoVReg, MVT::i32);
      SDValue Hi = DAG.getCopyFromReg(Chain, dl, HiVReg, MVT::i32);
      SDValue Ops[] = {
          DAG.getTargetConstant(RH850::GPR64RegClassID, dl, MVT::i32), Lo,
          DAG.getTargetConstant(RH850::sub_even, dl, MVT::i32), Hi,
          DAG.getTargetConstant(RH850::sub_odd, dl, MVT::i32)};
      SDValue Pair(
          DAG.getMachineNode(TargetOpcode::REG_SEQUENCE, dl, MVT::f64, Ops), 0);
      InVals.push_back(Pair);
    } else if (VA.isRegLoc()) {
      EVT RegVT = VA.getLocVT();
      const TargetRegisterClass *RC =
          (RegVT == MVT::f64)
              ? &RH850::GPR64RegClass
              : ((RegVT == MVT::v4f32 || RegVT == MVT::v4i32)
                     ? &RH850::WRRegClass
                     : &RH850::GPRRegClass);
      Register VReg = MRI.createVirtualRegister(RC);
      MRI.addLiveIn(VA.getLocReg(), VReg);
      if (In.Flags.isSRet())
        MF.getInfo<RH850MachineFunctionInfo>()->setSRetReturnReg(VReg);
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
    auto *FuncInfo = MF.getInfo<RH850MachineFunctionInfo>();
    if (Subtarget.isCCRHABI()) {
      static const MCPhysReg ArgRegs[] = {RH850::R6, RH850::R7, RH850::R8,
                                          RH850::R9};
      SmallVector<MCPhysReg, 4> UnallocatedRegs;
      for (MCPhysReg Reg : ArgRegs) {
        if (!CCInfo.isAllocated(Reg))
          UnallocatedRegs.push_back(Reg);
      }
      if (!UnallocatedRegs.empty()) {
        unsigned SaveSize = UnallocatedRegs.size() * 4;
        FuncInfo->setVarArgsSaveSize(SaveSize);
        SmallVector<SDValue, 4> StoreChains;
        int FirstFI = 0;
        for (unsigned Idx = 0, Num = UnallocatedRegs.size(); Idx != Num;
             ++Idx) {
          int64_t SlotOff = -static_cast<int64_t>(SaveSize) +
                            static_cast<int64_t>(Idx) * 4;
          int FI = MFI.CreateFixedObject(4, SlotOff, /*isImmutable=*/false);
          if (Idx == 0)
            FirstFI = FI;
          Register VReg = MRI.createVirtualRegister(&RH850::GPRRegClass);
          MRI.addLiveIn(UnallocatedRegs[Idx], VReg);
          SDValue Val = DAG.getCopyFromReg(Chain, dl, VReg, MVT::i32);
          SDValue FIN = DAG.getFrameIndex(FI, MVT::i32);
          StoreChains.push_back(DAG.getStore(
              Chain, dl, Val, FIN, MachinePointerInfo::getFixedStack(MF, FI)));
        }
        FuncInfo->setVarArgsFrameIndex(FirstFI);
        Chain = DAG.getNode(ISD::TokenFactor, dl, MVT::Other, StoreChains);
      } else {
        int VarArgFI = MFI.CreateFixedObject(4, CCInfo.getStackSize(), true);
        FuncInfo->setVarArgsFrameIndex(VarArgFI);
      }
    } else {
      int VarArgFI = MFI.CreateFixedObject(4, CCInfo.getStackSize(), true);
      FuncInfo->setVarArgsFrameIndex(VarArgFI);
    }
  }

  return Chain;
}

bool RH850TargetLowering::isEligibleForTailCallOptimization(
    TargetLowering::CallLoweringInfo &CLI, CCState &CCInfo,
    const SmallVectorImpl<CCValAssign> &ArgLocs) const {
  if (!CLI.IsTailCall || CLI.IsPatchPoint)
    return false;

  SelectionDAG &DAG = CLI.DAG;
  MachineFunction &MF = DAG.getMachineFunction();
  const Function &CallerF = MF.getFunction();

  // Interrupt handlers emit eiret/feret (and optional resbank/system-reg
  // restores) and cannot bypass hardware exception returns via tail calls.
  if (CallerF.hasFnAttribute("interrupt"))
    return false;

  // Do not bypass stack-protector epilogue canary checks via sibling tail calls.
  if (MF.getFrameInfo().hasStackProtectorIndex())
    return false;

  // Exclude variadic callers, variadic callees, and calling conv mismatches.
  if (CLI.IsVarArg || CallerF.isVarArg())
    return false;
  if (CLI.CallConv != CallerF.getCallingConv())
    return false;

  // Exclude outgoing stack arguments and byval arguments.
  if (CCInfo.getStackSize() != 0)
    return false;
  for (const CCValAssign &VA : ArgLocs) {
    if (!VA.isRegLoc())
      return false;
  }

  bool CalleeHasSRet = false;
  SDValue CalleeSRetVal;
  for (unsigned i = 0, e = CLI.Outs.size(); i != e; ++i) {
    const ISD::OutputArg &Out = CLI.Outs[i];
    if (Out.Flags.isByVal())
      return false;
    if (Out.Flags.isSRet()) {
      CalleeHasSRet = true;
      CalleeSRetVal = CLI.OutVals[i];
    }
  }

  // Exclude sret mismatches (and sret calls that do not forward the caller's
  // incoming sret pointer).
  bool CallerHasSRet = CallerF.hasStructRetAttr();
  if (CallerHasSRet != CalleeHasSRet)
    return false;
  if (CallerHasSRet) {
    Register CallerSRetReg =
        MF.getInfo<RH850MachineFunctionInfo>()->getSRetReturnReg();
    auto *CFR = dyn_cast_or_null<RegisterSDNode>(
        CalleeSRetVal.getNode() && CalleeSRetVal.getOpcode() == ISD::CopyFromReg
            ? CalleeSRetVal.getOperand(1).getNode()
            : nullptr);
    if (!CallerSRetReg.isValid() || !CFR || CFR->getReg() != CallerSRetReg)
      return false;
  }

  // Verify return locations match between caller and callee.
  if (!CallerF.getReturnType()->isVoidTy()) {
    SmallVector<ISD::OutputArg, 4> CallerOuts;
    GetReturnInfo(CallerF.getCallingConv(), CallerF.getReturnType(),
                  CallerF.getAttributes(), CallerOuts, *this,
                  MF.getDataLayout());

    SmallVector<CCValAssign, 16> CallerRVLocs;
    CCState CallerRVInfo(CallerF.getCallingConv(), CallerF.isVarArg(), MF,
                         CallerRVLocs, *DAG.getContext());
    CallerRVInfo.AnalyzeReturn(CallerOuts, RetCC_RH850_CCRH);

    SmallVector<CCValAssign, 16> CalleeRVLocs;
    CCState CalleeRVInfo(CLI.CallConv, CLI.IsVarArg, MF, CalleeRVLocs,
                         *DAG.getContext());
    CalleeRVInfo.AnalyzeCallResult(CLI.Ins, RetCC_RH850_CCRH);

    if (CallerRVLocs.size() != CalleeRVLocs.size())
      return false;
    for (unsigned i = 0, e = CallerRVLocs.size(); i != e; ++i) {
      if (!CallerRVLocs[i].isRegLoc() || !CalleeRVLocs[i].isRegLoc())
        return false;
      if (CallerRVLocs[i].getLocReg() != CalleeRVLocs[i].getLocReg() ||
          CallerRVLocs[i].getLocVT() != CalleeRVLocs[i].getLocVT())
        return false;
    }
  }

  return true;
}

SDValue RH850TargetLowering::LowerCall(
    TargetLowering::CallLoweringInfo &CLI,
    SmallVectorImpl<SDValue> &InVals) const {
  SelectionDAG &DAG = CLI.DAG;
  SDLoc &dl = CLI.DL;
  SmallVectorImpl<ISD::OutputArg> &Outs = CLI.Outs;
  SmallVectorImpl<SDValue> &OutVals = CLI.OutVals;
  SmallVectorImpl<ISD::InputArg> &Ins = CLI.Ins;
  SDValue Chain = CLI.Chain;
  SDValue Callee = CLI.Callee;
  CallingConv::ID CallConv = CLI.CallConv;
  bool IsVarArg = CLI.IsVarArg;

  MachineFunction &MF = DAG.getMachineFunction();
  SmallVector<CCValAssign, 16> ArgLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, ArgLocs, *DAG.getContext());
  if (IsVarArg && !Subtarget.isCCRHABI()) {
    for (unsigned i = 0, e = Outs.size(); i != e; ++i) {
      const ISD::OutputArg &Out = Outs[i];
      bool Res = (Out.OrigArgIndex >= CLI.NumFixedArgs)
                     ? CC_RH850_VarArg(i, Out.VT, Out.VT, CCValAssign::Full,
                                       Out.Flags, Out.OrigTy, CCInfo)
                     : CC_RH850_CCRH(i, Out.VT, Out.VT, CCValAssign::Full,
                                     Out.Flags, Out.OrigTy, CCInfo);
      if (Res)
        llvm_unreachable("Unhandled RH850 call argument");
    }
  } else {
    CCInfo.AnalyzeCallOperands(Outs, CC_RH850_CCRH);
  }

  bool IsTailCall = isEligibleForTailCallOptimization(CLI, CCInfo, ArgLocs);
  CLI.IsTailCall = IsTailCall;

  unsigned NumBytes = CCInfo.getStackSize();
  if (!IsTailCall)
    Chain = DAG.getCALLSEQ_START(Chain, NumBytes, 0, dl);

  SmallVector<std::pair<Register, SDValue>, 8> RegsToPass;
  SmallVector<SDValue, 4> MemOpChains;
  SDValue StackPtr;

  for (unsigned i = 0, e = ArgLocs.size(); i != e; ++i) {
    const CCValAssign &VA = ArgLocs[i];
    const ISD::OutputArg &Out = Outs[VA.getValNo()];
    SDValue Arg = OutVals[VA.getValNo()];
    if (VA.needsCustom()) {
      assert(VA.getValVT() == MVT::f64 && i + 1 < e &&
             "Unexpected custom CCValAssign in RH850 LowerCall");
      const CCValAssign &HiVA = ArgLocs[++i];
      SDValue Lo = DAG.getTargetExtractSubreg(RH850::sub_even, dl, MVT::i32, Arg);
      SDValue Hi = DAG.getTargetExtractSubreg(RH850::sub_odd, dl, MVT::i32, Arg);
      RegsToPass.emplace_back(VA.getLocReg(), Lo);
      RegsToPass.emplace_back(HiVA.getLocReg(), Hi);
      continue;
    }
    switch (VA.getLocInfo()) {
    case CCValAssign::Full:
      break;
    case CCValAssign::SExt:
      Arg = DAG.getNode(ISD::SIGN_EXTEND, dl, VA.getLocVT(), Arg);
      break;
    case CCValAssign::ZExt:
      Arg = DAG.getNode(ISD::ZERO_EXTEND, dl, VA.getLocVT(), Arg);
      break;
    case CCValAssign::AExt:
      Arg = DAG.getNode(ISD::ANY_EXTEND, dl, VA.getLocVT(), Arg);
      break;
    default:
      llvm_unreachable("Unknown CCValAssign LocInfo");
    }
    if (VA.isRegLoc()) {
      RegsToPass.emplace_back(VA.getLocReg(), Arg);
    } else if (Out.Flags.isByVal()) {
      if (!StackPtr.getNode())
        StackPtr = DAG.getCopyFromReg(Chain, dl, RH850::R3, MVT::i32);
      SDValue PtrOff = DAG.getNode(
          ISD::ADD, dl, MVT::i32, StackPtr,
          DAG.getConstant(VA.getLocMemOffset(), dl, MVT::i32));
      uint64_t Size = Out.Flags.getByValSize();
      Align Alignment =
          Align(std::max<uint64_t>(4, Out.Flags.getNonZeroByValAlign().value()));
      MemOpChains.push_back(DAG.getMemcpy(
          Chain, dl, PtrOff, Arg, DAG.getConstant(Size, dl, MVT::i32),
          Alignment, /*isVol=*/false, /*AlwaysInline=*/false, /*CI=*/nullptr,
          /*OverrideTailCall=*/std::nullopt, MachinePointerInfo(),
          MachinePointerInfo()));
    } else {
      if (!StackPtr.getNode())
        StackPtr = DAG.getCopyFromReg(Chain, dl, RH850::R3, MVT::i32);
      SDValue PtrOff = DAG.getNode(
          ISD::ADD, dl, MVT::i32, StackPtr,
          DAG.getConstant(VA.getLocMemOffset(), dl, MVT::i32));
      MemOpChains.push_back(
          DAG.getStore(Chain, dl, Arg, PtrOff, MachinePointerInfo()));
    }
  }

  if (!MemOpChains.empty())
    Chain = DAG.getNode(ISD::TokenFactor, dl, MVT::Other, MemOpChains);

  SDValue Glue;
  for (const auto &[Reg, Val] : RegsToPass) {
    Chain = DAG.getCopyToReg(Chain, dl, Reg, Val, Glue);
    Glue = Chain.getValue(1);
  }

  bool IsDirectCall = false;
  if (auto *G = dyn_cast<GlobalAddressSDNode>(Callee)) {
    Callee = DAG.getTargetGlobalAddress(G->getGlobal(), dl, MVT::i32);
    IsDirectCall = true;
  } else if (auto *E = dyn_cast<ExternalSymbolSDNode>(Callee)) {
    Callee = DAG.getTargetExternalSymbol(E->getSymbol(), MVT::i32);
    IsDirectCall = true;
  }

  SmallVector<SDValue, 8> Ops;
  Ops.push_back(Chain);
  Ops.push_back(Callee);
  for (const auto &[Reg, Val] : RegsToPass)
    Ops.push_back(DAG.getRegister(Reg, Val.getValueType()));

  if (IsTailCall) {
    MF.getFrameInfo().setHasTailCall();
    if (Glue.getNode())
      Ops.push_back(Glue);
    return DAG.getNode(
        IsDirectCall ? RH850ISD::TAIL_CALL : RH850ISD::TAIL_CALL_IND, dl,
        MVT::Other, Ops);
  }

  const TargetRegisterInfo *TRI = Subtarget.getRegisterInfo();
  const uint32_t *Mask = TRI->getCallPreservedMask(MF, CallConv);
  Ops.push_back(DAG.getRegisterMask(Mask));
  if (Glue.getNode())
    Ops.push_back(Glue);

  SDVTList NodeTys = DAG.getVTList(MVT::Other, MVT::Glue);
  Chain = DAG.getNode(IsDirectCall ? RH850ISD::CALL : RH850ISD::CALL_IND,
                      dl, NodeTys, Ops);
  Glue = Chain.getValue(1);

  Chain = DAG.getCALLSEQ_END(Chain, NumBytes, 0, Glue, dl);
  Glue = Chain.getValue(1);

  SmallVector<CCValAssign, 16> RVLocs;
  CCState RVInfo(CallConv, IsVarArg, MF, RVLocs, *DAG.getContext());
  RVInfo.AnalyzeCallResult(Ins, RetCC_RH850_CCRH);

  for (const CCValAssign &VA : RVLocs) {
    assert(VA.isRegLoc() && "Only register call return values supported");
    SDValue RetVal =
        DAG.getCopyFromReg(Chain, dl, VA.getLocReg(), VA.getValVT(), Glue);
    Chain = RetVal.getValue(1);
    Glue = RetVal.getValue(2);
    InVals.push_back(RetVal);
  }

  return Chain;
}

bool RH850TargetLowering::CanLowerReturn(
    CallingConv::ID CallConv, MachineFunction &MF, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs, LLVMContext &Context,
    const Type *RetTy) const {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, RVLocs, Context);
  return CCInfo.CheckReturn(Outs, RetCC_RH850_CCRH);
}

SDValue RH850TargetLowering::LowerReturn(
    SDValue Chain, CallingConv::ID CallConv, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs,
    const SmallVectorImpl<SDValue> &OutVals, const SDLoc &dl,
    SelectionDAG &DAG) const {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, DAG.getMachineFunction(), RVLocs,
                 *DAG.getContext());
  CCInfo.AnalyzeReturn(Outs, RetCC_RH850_CCRH);

  SDValue Glue;
  SmallVector<SDValue, 4> RetOps(1, Chain);

  for (unsigned i = 0, e = RVLocs.size(); i != e; ++i) {
    const CCValAssign &VA = RVLocs[i];
    assert(VA.isRegLoc() && "Only register return values supported");
    Chain = DAG.getCopyToReg(Chain, dl, VA.getLocReg(), OutVals[i], Glue);
    Glue = Chain.getValue(1);
    RetOps.push_back(DAG.getRegister(VA.getLocReg(), VA.getLocVT()));
  }

  MachineFunction &MF = DAG.getMachineFunction();
  if (MF.getFunction().hasStructRetAttr()) {
    Register SRetReg =
        MF.getInfo<RH850MachineFunctionInfo>()->getSRetReturnReg();
    assert(SRetReg.isValid() && "sret function missing incoming sret register");
    SDValue Val = DAG.getCopyFromReg(Chain, dl, SRetReg, MVT::i32);
    Chain = DAG.getCopyToReg(Chain, dl, RH850::R10, Val, Glue);
    Glue = Chain.getValue(1);
    RetOps.push_back(DAG.getRegister(RH850::R10, MVT::i32));
  }

  RetOps[0] = Chain;
  if (Glue.getNode())
    RetOps.push_back(Glue);

  return DAG.getNode(RH850ISD::RET_GLUE, dl, MVT::Other, RetOps);
}

static MachineBasicBlock *
emitRH850AtomicLLSC(MachineInstr &MI, MachineBasicBlock *BB,
                    const TargetInstrInfo &TII, unsigned LdlOpc,
                    unsigned StcOpc, bool IsCmpSwap, uint32_t MaskImm = 0) {
  DebugLoc DL = MI.getDebugLoc();
  const BasicBlock *LLVM_BB = BB->getBasicBlock();
  MachineFunction::iterator It = ++BB->getIterator();
  MachineFunction *MF = BB->getParent();
  MachineRegisterInfo &MRI = MF->getRegInfo();

  Register OldReg = MI.getOperand(0).getReg();
  Register PtrReg = MI.getOperand(1).getReg();
  Register CmpReg = IsCmpSwap ? MI.getOperand(2).getReg() : Register();
  Register NewReg = MI.getOperand(IsCmpSwap ? 3 : 2).getReg();

  Register TmpIn = MRI.createVirtualRegister(&RH850::GPRRegClass);
  Register StatusReg = MRI.createVirtualRegister(&RH850::GPRRegClass);

  Register CmpVal = CmpReg;
  if (IsCmpSwap && MaskImm != 0) {
    CmpVal = MRI.createVirtualRegister(&RH850::GPRRegClass);
    BuildMI(*BB, MI, DL, TII.get(RH850::ANDI32_ri), CmpVal)
        .addReg(CmpReg)
        .addImm(MaskImm);
  }

  MachineBasicBlock *LoopMBB = MF->CreateMachineBasicBlock(LLVM_BB);
  MachineBasicBlock *StoreMBB =
      IsCmpSwap ? MF->CreateMachineBasicBlock(LLVM_BB) : LoopMBB;
  MachineBasicBlock *FailMBB =
      IsCmpSwap ? MF->CreateMachineBasicBlock(LLVM_BB) : nullptr;
  MachineBasicBlock *ExitMBB = MF->CreateMachineBasicBlock(LLVM_BB);

  MF->insert(It, LoopMBB);
  if (IsCmpSwap) {
    MF->insert(It, StoreMBB);
    MF->insert(It, FailMBB);
  }
  MF->insert(It, ExitMBB);

  ExitMBB->splice(ExitMBB->begin(), BB,
                  std::next(MachineBasicBlock::iterator(MI)), BB->end());
  ExitMBB->transferSuccessorsAndUpdatePHIs(BB);

  BB->addSuccessor(LoopMBB);
  if (IsCmpSwap) {
    LoopMBB->addSuccessor(StoreMBB);
    LoopMBB->addSuccessor(FailMBB);
  }
  StoreMBB->addSuccessor(LoopMBB);
  StoreMBB->addSuccessor(ExitMBB);
  if (IsCmpSwap)
    FailMBB->addSuccessor(ExitMBB);

  BuildMI(LoopMBB, DL, TII.get(LdlOpc), OldReg).addReg(PtrReg);
  if (IsCmpSwap) {
    BuildMI(LoopMBB, DL, TII.get(RH850::CMP16_rr))
        .addReg(OldReg)
        .addReg(CmpVal);
    BuildMI(LoopMBB, DL, TII.get(RH850::BNE16)).addMBB(FailMBB);
  }

  BuildMI(StoreMBB, DL, TII.get(TargetOpcode::COPY), TmpIn).addReg(NewReg);
  BuildMI(StoreMBB, DL, TII.get(StcOpc), StatusReg)
      .addReg(TmpIn)
      .addReg(PtrReg);
  BuildMI(StoreMBB, DL, TII.get(RH850::CMP16_rr))
      .addReg(StatusReg)
      .addReg(RH850::R0);
  BuildMI(StoreMBB, DL, TII.get(RH850::BEQ16)).addMBB(LoopMBB);

  if (IsCmpSwap) {
    BuildMI(StoreMBB, DL, TII.get(RH850::JR32)).addMBB(ExitMBB);
    BuildMI(FailMBB, DL, TII.get(RH850::CLL));
  }

  MI.eraseFromParent();
  return ExitMBB;
}

MachineBasicBlock *RH850TargetLowering::EmitInstrWithCustomInserter(
    MachineInstr &MI, MachineBasicBlock *BB) const {
  const TargetInstrInfo &TII = *Subtarget.getInstrInfo();

  switch (MI.getOpcode()) {
  case RH850::ATOMIC_CMP_SWAP_W32_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_W, RH850::STC_W,
                               /*IsCmpSwap=*/true);
  case RH850::ATOMIC_CMP_SWAP_H16_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_HU, RH850::STC_H,
                               /*IsCmpSwap=*/true, 0xFFFFu);
  case RH850::ATOMIC_CMP_SWAP_B8_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_BU, RH850::STC_B,
                               /*IsCmpSwap=*/true, 0xFFu);
  case RH850::ATOMIC_SWAP_W32_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_W, RH850::STC_W,
                               /*IsCmpSwap=*/false);
  case RH850::ATOMIC_SWAP_H16_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_HU, RH850::STC_H,
                               /*IsCmpSwap=*/false);
  case RH850::ATOMIC_SWAP_B8_PSEUDO:
    return emitRH850AtomicLLSC(MI, BB, TII, RH850::LDL_BU, RH850::STC_B,
                               /*IsCmpSwap=*/false);
  case RH850::TST1_PSEUDO: {
    DebugLoc DL = MI.getDebugLoc();
    Register DstReg = MI.getOperand(0).getReg();
    Register PtrReg = MI.getOperand(1).getReg();
    int64_t BitImm = MI.getOperand(2).getImm();
    BuildMI(*BB, MI, DL, TII.get(RH850::TST1_imm))
        .addImm(BitImm)
        .addReg(PtrReg)
        .addImm(0);
    BuildMI(*BB, MI, DL, TII.get(RH850::SETF32), DstReg).addImm(10); // nz
    MI.eraseFromParent();
    return BB;
  }
  default:
    llvm_unreachable("Unexpected instruction in EmitInstrWithCustomInserter");
  }
}

Register RH850TargetLowering::getExceptionPointerRegister(
    const Constant *PersonalityFn) const {
  return RH850::R6;
}

Register RH850TargetLowering::getExceptionSelectorRegister(
    const Constant *PersonalityFn) const {
  return RH850::R7;
}

EVT RH850TargetLowering::getSetCCResultType(const DataLayout &DL,
                                            LLVMContext &Context,
                                            EVT VT) const {
  if (!VT.isVector())
    return getPointerTy(DL);
  return VT.changeVectorElementTypeToInteger();
}
