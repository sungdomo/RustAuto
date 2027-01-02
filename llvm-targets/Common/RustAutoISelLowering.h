//===-- RustAutoISelLowering.h - Shared DAG lowering helpers ----*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOISELLOWERING_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOISELLOWERING_H

#include "llvm/ADT/APFloat.h"
#include "llvm/ADT/SmallVector.h"
#include "llvm/ADT/StringRef.h"
#include "llvm/CodeGen/CallingConvLower.h"
#include "llvm/CodeGen/ISDOpcodes.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineMemOperand.h"
#include "llvm/CodeGen/Register.h"
#include "llvm/CodeGen/SelectionDAG.h"
#include "llvm/CodeGen/SelectionDAGNodes.h"
#include "llvm/CodeGen/TargetLowering.h"
#include "llvm/CodeGen/TargetRegisterInfo.h"
#include "llvm/CodeGen/TargetSubtargetInfo.h"
#include "llvm/CodeGen/ValueTypes.h"
#include "llvm/IR/Function.h"
#include "llvm/IR/GlobalValue.h"
#include "llvm/IR/GlobalVariable.h"
#include "llvm/MC/SectionKind.h"
#include "llvm/Support/Alignment.h"
#include "llvm/Support/Casting.h"
#include "llvm/Support/ErrorHandling.h"
#include "llvm/Support/MathExtras.h"
#include "llvm/Target/TargetLoweringObjectFile.h"
#include "llvm/Target/TargetMachine.h"
#include <algorithm>
#include <cassert>
#include <cstdint>
#include <optional>
#include <utility>

namespace llvm::rustauto {

inline bool CC_RustAuto_ByVal(unsigned ValNo, MVT ValVT, MVT LocVT,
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

class RustAutoTargetLoweringBase : public TargetLowering {
protected:
  explicit RustAutoTargetLoweringBase(const TargetMachine &TM,
                                      const TargetSubtargetInfo &STI)
      : TargetLowering(TM, STI) {}

  void configureCommonIntAndStackLegalization(LegalizeAction SelectCCAction) {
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
    setOperationAction(ISD::SELECT_CC, MVT::i32, SelectCCAction);

    setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i1, Expand);
    setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i8, Legal);
    setOperationAction(ISD::SIGN_EXTEND_INREG, MVT::i16, Legal);

    setOperationAction(ISD::SDIV, MVT::i32, Expand);
    setOperationAction(ISD::UDIV, MVT::i32, Expand);
    setOperationAction(ISD::SREM, MVT::i32, Expand);
    setOperationAction(ISD::UREM, MVT::i32, Expand);
    setOperationAction(ISD::SDIVREM, MVT::i32, Legal);
    setOperationAction(ISD::UDIVREM, MVT::i32, Legal);

    setOperationAction(ISD::DYNAMIC_STACKALLOC, MVT::i32, Custom);
    setOperationAction(ISD::VASTART, MVT::Other, Custom);
    setOperationAction(ISD::VAARG, MVT::Other, Expand);
    setOperationAction(ISD::VACOPY, MVT::Other, Expand);
    setOperationAction(ISD::VAEND, MVT::Other, Expand);
    setOperationAction(ISD::STACKSAVE, MVT::Other, Expand);
    setOperationAction(ISD::STACKRESTORE, MVT::Other, Expand);
    setOperationAction(ISD::PREFETCH, MVT::Other, Expand);
  }

  void configureCommonF32Legalization(LegalizeAction SelectCCAction) {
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
    setOperationAction(ISD::SELECT_CC, MVT::f32, SelectCCAction);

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
  }

  void expandCommonFPOps(MVT VT, bool ExpandFSqrt) {
    static constexpr unsigned CommonFPExpandOps[] = {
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
    for (unsigned Opc : CommonFPExpandOps)
      setOperationAction(Opc, VT, Expand);
    if (ExpandFSqrt)
      setOperationAction(ISD::FSQRT, VT, Expand);
  }
};

inline StringRef getEffectiveGlobalSection(const GlobalValue *GV,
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

inline bool isFPImmLegalCommon(const APFloat &Imm, EVT VT, bool ForCodeSize) {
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

template <typename WrapAddrFn>
inline SDValue lowerConstantPoolCommon(SDValue Op, SelectionDAG &DAG,
                                       WrapAddrFn &&WrapAddr) {
  auto *CP = cast<ConstantPoolSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym =
      CP->isMachineConstantPoolEntry()
          ? DAG.getTargetConstantPool(CP->getMachineCPVal(), MVT::i32,
                                      CP->getAlign(), CP->getOffset())
          : DAG.getTargetConstantPool(CP->getConstVal(), MVT::i32,
                                      CP->getAlign(), CP->getOffset());
  return WrapAddr(TargetSym, dl, DAG);
}

template <typename WrapAddrFn>
inline SDValue lowerExternalSymbolCommon(SDValue Op, SelectionDAG &DAG,
                                         WrapAddrFn &&WrapAddr) {
  auto *N = cast<ExternalSymbolSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetExternalSymbol(N->getSymbol(), MVT::i32);
  return WrapAddr(TargetSym, dl, DAG);
}

template <typename WrapAddrFn>
inline SDValue lowerBlockAddressCommon(SDValue Op, SelectionDAG &DAG,
                                       WrapAddrFn &&WrapAddr) {
  auto *N = cast<BlockAddressSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetBlockAddress(N->getBlockAddress(), MVT::i32,
                                                N->getOffset());
  return WrapAddr(TargetSym, dl, DAG);
}

template <typename WrapAddrFn>
inline SDValue lowerJumpTableCommon(SDValue Op, SelectionDAG &DAG,
                                    WrapAddrFn &&WrapAddr) {
  auto *N = cast<JumpTableSDNode>(Op);
  SDLoc dl(Op);
  SDValue TargetSym = DAG.getTargetJumpTable(N->getIndex(), MVT::i32);
  return WrapAddr(TargetSym, dl, DAG);
}

inline SDValue lowerI64ToF64ConversionCommon(SDValue Op, SelectionDAG &DAG,
                                             bool HasHardwareF64,
                                             unsigned SIntToF64Opc,
                                             unsigned UIntToF64Opc) {
  if (!HasHardwareF64 || Op.getValueType() != MVT::f64 ||
      Op.getOperand(0).getValueType() != MVT::i64)
    return SDValue();
  SDLoc dl(Op);
  unsigned TargetOpc =
      (Op.getOpcode() == ISD::SINT_TO_FP) ? SIntToF64Opc : UIntToF64Opc;
  SDValue Zero = DAG.getIntPtrConstant(0, dl);
  SDValue One = DAG.getIntPtrConstant(1, dl);
  SDValue Lo =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), Zero);
  SDValue Hi =
      DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Op.getOperand(0), One);
  return DAG.getNode(TargetOpc, dl, MVT::f64, Lo, Hi);
}

template <typename BuildF64Fn>
inline SDValue lowerI64ToF64BitcastCommon(SDValue Op, SelectionDAG &DAG,
                                          bool HasHardwareF64,
                                          BuildF64Fn &&BuildF64) {
  if (!HasHardwareF64 || Op.getValueType() != MVT::f64 ||
      Op.getOperand(0).getValueType() != MVT::i64)
    return SDValue();

  SDLoc dl(Op);
  SDValue Src = Op.getOperand(0);
  SDValue Zero = DAG.getIntPtrConstant(0, dl);
  SDValue One = DAG.getIntPtrConstant(1, dl);
  SDValue Lo = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, Zero);
  SDValue Hi = DAG.getNode(ISD::EXTRACT_ELEMENT, dl, MVT::i32, Src, One);
  return BuildF64(Lo, Hi, dl, DAG);
}

template <typename SplitF64Fn>
inline bool replaceF64ToI64NodeResultsCommon(
    SDNode *N, SmallVectorImpl<SDValue> &Results, SelectionDAG &DAG,
    bool HasHardwareF64, SplitF64Fn &&SplitF64, unsigned F64ToSIntOpc,
    unsigned F64ToUIntOpc) {
  SDLoc dl(N);
  switch (N->getOpcode()) {
  case ISD::BITCAST: {
    if (!HasHardwareF64 || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return true;
    SDValue Split = SplitF64(N->getOperand(0), dl, DAG);
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Split.getValue(0), Split.getValue(1)));
    return true;
  }
  case ISD::FP_TO_SINT:
  case ISD::FP_TO_UINT: {
    if (!HasHardwareF64 || N->getValueType(0) != MVT::i64 ||
        N->getOperand(0).getValueType() != MVT::f64)
      return true;
    unsigned TargetOpc =
        (N->getOpcode() == ISD::FP_TO_SINT) ? F64ToSIntOpc : F64ToUIntOpc;
    SDValue Res = DAG.getNode(TargetOpc, dl, DAG.getVTList(MVT::i32, MVT::i32),
                              N->getOperand(0));
    Results.push_back(DAG.getNode(ISD::BUILD_PAIR, dl, MVT::i64,
                                  Res.getValue(0), Res.getValue(1)));
    return true;
  }
  default:
    return false;
  }
}

template <typename MachineFunctionInfoT>
inline SDValue lowerVAStartCommon(SDValue Op, SelectionDAG &DAG) {
  MachineFunction &MF = DAG.getMachineFunction();
  auto *FuncInfo = MF.getInfo<MachineFunctionInfoT>();
  SDLoc dl(Op);
  SDValue FI = DAG.getFrameIndex(FuncInfo->getVarArgsFrameIndex(), MVT::i32);
  const Value *SV = cast<SrcValueSDNode>(Op.getOperand(2))->getValue();
  return DAG.getStore(Op.getOperand(0), dl, FI, Op.getOperand(1),
                      MachinePointerInfo(SV));
}

inline SDValue lowerDynamicStackAllocCommon(SDValue Op, SelectionDAG &DAG,
                                            Register SPReg) {
  SDLoc dl(Op);
  SDValue Chain = Op.getOperand(0);
  SDValue Size = Op.getOperand(1);
  SDValue AlignVal = Op.getOperand(2);

  // Maintain 8-byte ABI stack alignment for dynamic allocations.
  SDValue AlignedSize = DAG.getNode(ISD::ADD, dl, MVT::i32, Size,
                                    DAG.getConstant(7, dl, MVT::i32));
  AlignedSize = DAG.getNode(ISD::AND, dl, MVT::i32, AlignedSize,
                            DAG.getConstant(~7u, dl, MVT::i32));

  SDValue SP = DAG.getCopyFromReg(Chain, dl, SPReg, MVT::i32);
  Chain = SP.getValue(1);
  SDValue NewSP = DAG.getNode(ISD::SUB, dl, MVT::i32, SP, AlignedSize);

  if (auto *AlignC = dyn_cast<ConstantSDNode>(AlignVal)) {
    uint64_t A = AlignC->getZExtValue();
    if (A > 8)
      NewSP = DAG.getNode(ISD::AND, dl, MVT::i32, NewSP,
                          DAG.getConstant(~static_cast<uint32_t>(A - 1), dl,
                                          MVT::i32));
  }

  Chain = DAG.getCopyToReg(Chain, dl, SPReg, NewSP);
  return DAG.getMergeValues({NewSP, Chain}, dl);
}

template <unsigned SignedImmBits, unsigned UnsignedImmBits>
inline ISD::CondCode normalizeIntCC(ISD::CondCode CC, SDValue &LHS,
                                    SDValue &RHS, const SDLoc &dl,
                                    SelectionDAG &DAG) {
  switch (CC) {
  case ISD::SETGT:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Next = CN->getSExtValue() + 1;
      if (isInt<SignedImmBits>(Next)) {
        RHS = DAG.getConstant(static_cast<uint32_t>(Next), dl, MVT::i32);
        return ISD::SETGE;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETLT;
  case ISD::SETLE:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      int64_t Next = CN->getSExtValue() + 1;
      if (isInt<SignedImmBits>(Next)) {
        RHS = DAG.getConstant(static_cast<uint32_t>(Next), dl, MVT::i32);
        return ISD::SETLT;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETGE;
  case ISD::SETUGT:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      uint64_t Next = CN->getZExtValue() + 1;
      if (isUInt<UnsignedImmBits>(Next)) {
        RHS = DAG.getConstant(Next, dl, MVT::i32);
        return ISD::SETUGE;
      }
    }
    std::swap(LHS, RHS);
    return ISD::SETULT;
  case ISD::SETULE:
    if (auto *CN = dyn_cast<ConstantSDNode>(RHS)) {
      uint64_t Next = CN->getZExtValue() + 1;
      if (isUInt<UnsignedImmBits>(Next)) {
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

struct ABILoweringPolicy {
  CCAssignFn *CallCC = nullptr;
  CCAssignFn *VarArgCallCC = nullptr;
  CCAssignFn *RetCC = nullptr;
  Register StackPtrReg;
  Register SRetReturnReg;
  unsigned OutgoingStackAlign = 1;
  unsigned CallOpc = 0;
  unsigned CallIndOpc = 0;
  unsigned TailCallOpc = 0;
  unsigned TailCallIndOpc = 0;
  unsigned RetGlueOpc = 0;
  unsigned SplitF64SubRegLo = 0;
  unsigned SplitF64SubRegHi = 0;
  bool SetPointerReturnFlags = false;
  bool RequireEmptyRVLocsForSRet = false;
  bool AssertValidSRetReg = false;
  bool ChainSRetCopyFromReg = false;
};

template <typename MachineFunctionInfoT>
inline bool isEligibleForTailCallOptimizationCommon(
    const TargetLowering &TLI, TargetLowering::CallLoweringInfo &CLI,
    CCState &CCInfo, const SmallVectorImpl<CCValAssign> &ArgLocs,
    const ABILoweringPolicy &Policy) {
  if (!CLI.IsTailCall || CLI.IsPatchPoint)
    return false;

  SelectionDAG &DAG = CLI.DAG;
  MachineFunction &MF = DAG.getMachineFunction();
  const Function &CallerF = MF.getFunction();

  // Interrupt/trap/hypervisor handlers use hardware exception returns and
  // cannot bypass them via sibling tail calls.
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
        MF.getInfo<MachineFunctionInfoT>()->getSRetReturnReg();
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
                  CallerF.getAttributes(), CallerOuts, TLI,
                  MF.getDataLayout());
    if (Policy.SetPointerReturnFlags && CallerF.getReturnType()->isPointerTy()) {
      for (ISD::OutputArg &Out : CallerOuts)
        Out.Flags.setPointer();
    }

    SmallVector<CCValAssign, 16> CallerRVLocs;
    CCState CallerRVInfo(CallerF.getCallingConv(), CallerF.isVarArg(), MF,
                         CallerRVLocs, *DAG.getContext());
    CallerRVInfo.AnalyzeReturn(CallerOuts, Policy.RetCC);

    SmallVector<CCValAssign, 16> CalleeRVLocs;
    CCState CalleeRVInfo(CLI.CallConv, CLI.IsVarArg, MF, CalleeRVLocs,
                         *DAG.getContext());
    CalleeRVInfo.AnalyzeCallResult(CLI.Ins, Policy.RetCC);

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

template <typename MachineFunctionInfoT>
inline SDValue lowerCallCommon(const TargetLowering &TLI,
                               TargetLowering::CallLoweringInfo &CLI,
                               SmallVectorImpl<SDValue> &InVals,
                               const ABILoweringPolicy &Policy) {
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
  if (IsVarArg && Policy.VarArgCallCC) {
    for (unsigned i = 0, e = Outs.size(); i != e; ++i) {
      const ISD::OutputArg &Out = Outs[i];
      bool Res = (Out.OrigArgIndex >= CLI.NumFixedArgs)
                     ? Policy.VarArgCallCC(i, Out.VT, Out.VT,
                                           CCValAssign::Full, Out.Flags,
                                           Out.OrigTy, CCInfo)
                     : Policy.CallCC(i, Out.VT, Out.VT, CCValAssign::Full,
                                     Out.Flags, Out.OrigTy, CCInfo);
      if (Res)
        llvm_unreachable("Unhandled call argument");
    }
  } else {
    CCInfo.AnalyzeCallOperands(Outs, Policy.CallCC);
  }

  bool IsTailCall = isEligibleForTailCallOptimizationCommon<
      MachineFunctionInfoT>(TLI, CLI, CCInfo, ArgLocs, Policy);
  CLI.IsTailCall = IsTailCall;

  unsigned NumBytes = CCInfo.getStackSize();
  if (Policy.OutgoingStackAlign > 1)
    NumBytes = alignTo(NumBytes, Policy.OutgoingStackAlign);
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
      assert(Policy.SplitF64SubRegLo != 0 && Policy.SplitF64SubRegHi != 0 &&
             VA.getValVT() == MVT::f64 && i + 1 < e &&
             "Unexpected custom CCValAssign in LowerCall");
      const CCValAssign &HiVA = ArgLocs[++i];
      SDValue Lo =
          DAG.getTargetExtractSubreg(Policy.SplitF64SubRegLo, dl, MVT::i32, Arg);
      SDValue Hi =
          DAG.getTargetExtractSubreg(Policy.SplitF64SubRegHi, dl, MVT::i32, Arg);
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
        StackPtr = DAG.getCopyFromReg(Chain, dl, Policy.StackPtrReg, MVT::i32);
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
        StackPtr = DAG.getCopyFromReg(Chain, dl, Policy.StackPtrReg, MVT::i32);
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
        IsDirectCall ? Policy.TailCallOpc : Policy.TailCallIndOpc, dl,
        MVT::Other, Ops);
  }

  const TargetRegisterInfo *TRI = MF.getSubtarget().getRegisterInfo();
  const uint32_t *Mask = TRI->getCallPreservedMask(MF, CallConv);
  Ops.push_back(DAG.getRegisterMask(Mask));
  if (Glue.getNode())
    Ops.push_back(Glue);

  SDVTList NodeTys = DAG.getVTList(MVT::Other, MVT::Glue);
  Chain = DAG.getNode(IsDirectCall ? Policy.CallOpc : Policy.CallIndOpc, dl,
                      NodeTys, Ops);
  Glue = Chain.getValue(1);

  Chain = DAG.getCALLSEQ_END(Chain, NumBytes, 0, Glue, dl);
  Glue = Chain.getValue(1);

  SmallVector<CCValAssign, 16> RVLocs;
  CCState RVInfo(CallConv, IsVarArg, MF, RVLocs, *DAG.getContext());
  RVInfo.AnalyzeCallResult(Ins, Policy.RetCC);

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

inline bool canLowerReturnCommon(CallingConv::ID CallConv, MachineFunction &MF,
                                 bool IsVarArg,
                                 const SmallVectorImpl<ISD::OutputArg> &Outs,
                                 LLVMContext &Context,
                                 const ABILoweringPolicy &Policy) {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, RVLocs, Context);
  return CCInfo.CheckReturn(Outs, Policy.RetCC);
}

template <typename MachineFunctionInfoT>
inline SDValue lowerReturnCommon(SDValue Chain, CallingConv::ID CallConv,
                                 bool IsVarArg,
                                 const SmallVectorImpl<ISD::OutputArg> &Outs,
                                 const SmallVectorImpl<SDValue> &OutVals,
                                 const SDLoc &dl, SelectionDAG &DAG,
                                 const ABILoweringPolicy &Policy) {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, DAG.getMachineFunction(), RVLocs,
                 *DAG.getContext());
  CCInfo.AnalyzeReturn(Outs, Policy.RetCC);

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
  if ((!Policy.RequireEmptyRVLocsForSRet || RVLocs.empty()) &&
      MF.getFunction().hasStructRetAttr()) {
    Register SRetReg =
        MF.getInfo<MachineFunctionInfoT>()->getSRetReturnReg();
    if (Policy.AssertValidSRetReg) {
      assert(SRetReg.isValid() &&
             "sret function missing incoming sret register");
    }
    if (SRetReg.isValid()) {
      SDValue Val = DAG.getCopyFromReg(Chain, dl, SRetReg, MVT::i32);
      SDValue CopyChain = Policy.ChainSRetCopyFromReg ? Val.getValue(1) : Chain;
      Chain = DAG.getCopyToReg(CopyChain, dl, Policy.SRetReturnReg, Val, Glue);
      Glue = Chain.getValue(1);
      RetOps.push_back(DAG.getRegister(Policy.SRetReturnReg, MVT::i32));
    }
  }

  RetOps[0] = Chain;
  if (Glue.getNode())
    RetOps.push_back(Glue);

  return DAG.getNode(Policy.RetGlueOpc, dl, MVT::Other, RetOps);
}

} // end namespace llvm::rustauto

#endif
