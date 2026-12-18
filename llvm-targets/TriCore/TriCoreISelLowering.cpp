//===-- TriCoreISelLowering.cpp - TriCore DAG Lowering --------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreISelLowering.h"
#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/CallingConvLower.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"
#include "llvm/CodeGen/MachineRegisterInfo.h"
#include "llvm/CodeGen/SelectionDAG.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

#define DEBUG_TYPE "tricore-lower"

static bool CC_TriCore_Pointer(unsigned ValNo, MVT ValVT, MVT LocVT,
                               CCValAssign::LocInfo LocInfo,
                               ISD::ArgFlagsTy ArgFlags, CCState &State) {
  if (!ArgFlags.isPointer())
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

#include "TriCoreGenCallingConv.inc"

TriCoreTargetLowering::TriCoreTargetLowering(const TargetMachine &TM,
                                             const TriCoreSubtarget &STI)
    : TargetLowering(TM, STI), Subtarget(STI) {
  addRegisterClass(MVT::i32, &TriCore::DataRegsRegClass);
  computeRegisterProperties(STI.getRegisterInfo());

  setStackPointerRegisterToSaveRestore(TriCore::A10);
  setBooleanContents(ZeroOrOneBooleanContent);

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

  setOperationAction(ISD::BR_CC, MVT::i32, Custom);
  setOperationAction(ISD::SETCC, MVT::i32, Custom);
  setOperationAction(ISD::BRCOND, MVT::Other, Expand);
  setOperationAction(ISD::SELECT, MVT::i32, Expand);
  setOperationAction(ISD::SELECT_CC, MVT::i32, Expand);
  setOperationAction(ISD::SMAX, MVT::i32, Expand);
  setOperationAction(ISD::SMIN, MVT::i32, Expand);
  setOperationAction(ISD::UMAX, MVT::i32, Expand);
  setOperationAction(ISD::UMIN, MVT::i32, Expand);
}

const char *TriCoreTargetLowering::getTargetNodeName(unsigned Opcode) const {
  switch (static_cast<TriCoreISD::NodeType>(Opcode)) {
  case TriCoreISD::FIRST_NUMBER:
    break;
  case TriCoreISD::RET_GLUE:
    return "TriCoreISD::RET_GLUE";
  case TriCoreISD::CALL:
    return "TriCoreISD::CALL";
  case TriCoreISD::BR_CC:
    return "TriCoreISD::BR_CC";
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
  default:
    llvm_unreachable("Unhandled custom lowering operation in TriCore");
  }
}

SDValue TriCoreTargetLowering::LowerBR_CC(SDValue Op, SelectionDAG &DAG) const {
  SDValue Chain = Op.getOperand(0);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(1))->get();
  SDValue LHS = Op.getOperand(2);
  SDValue RHS = Op.getOperand(3);
  SDValue Dest = Op.getOperand(4);
  SDLoc dl(Op);

  switch (CC) {
  case ISD::SETGT:
    CC = ISD::SETLT;
    std::swap(LHS, RHS);
    break;
  case ISD::SETLE:
    CC = ISD::SETGE;
    std::swap(LHS, RHS);
    break;
  case ISD::SETUGT:
    CC = ISD::SETULT;
    std::swap(LHS, RHS);
    break;
  case ISD::SETULE:
    CC = ISD::SETUGE;
    std::swap(LHS, RHS);
    break;
  default:
    break;
  }

  return DAG.getNode(TriCoreISD::BR_CC, dl, MVT::Other, Chain,
                     DAG.getConstant(CC, dl, MVT::i32), LHS, RHS, Dest);
}

SDValue TriCoreTargetLowering::LowerSETCC(SDValue Op, SelectionDAG &DAG) const {
  SDValue LHS = Op.getOperand(0);
  SDValue RHS = Op.getOperand(1);
  ISD::CondCode CC = cast<CondCodeSDNode>(Op.getOperand(2))->get();
  SDLoc dl(Op);
  MVT VT = Op.getSimpleValueType();

  switch (CC) {
  case ISD::SETEQ:
  case ISD::SETNE:
  case ISD::SETLT:
  case ISD::SETULT:
    return Op;
  case ISD::SETGT:
    return DAG.getSetCC(dl, VT, RHS, LHS, ISD::SETLT);
  case ISD::SETUGT:
    return DAG.getSetCC(dl, VT, RHS, LHS, ISD::SETULT);
  case ISD::SETGE: {
    SDValue Lt = DAG.getSetCC(dl, VT, LHS, RHS, ISD::SETLT);
    return DAG.getNode(ISD::XOR, dl, VT, Lt, DAG.getConstant(1, dl, VT));
  }
  case ISD::SETUGE: {
    SDValue Ult = DAG.getSetCC(dl, VT, LHS, RHS, ISD::SETULT);
    return DAG.getNode(ISD::XOR, dl, VT, Ult, DAG.getConstant(1, dl, VT));
  }
  case ISD::SETLE: {
    SDValue Gt = DAG.getSetCC(dl, VT, RHS, LHS, ISD::SETLT);
    return DAG.getNode(ISD::XOR, dl, VT, Gt, DAG.getConstant(1, dl, VT));
  }
  case ISD::SETULE: {
    SDValue Ugt = DAG.getSetCC(dl, VT, RHS, LHS, ISD::SETULT);
    return DAG.getNode(ISD::XOR, dl, VT, Ugt, DAG.getConstant(1, dl, VT));
  }
  default:
    llvm_unreachable("Unsupported SETCC condition code in TriCore");
  }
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

  for (const CCValAssign &VA : ArgLocs) {
    if (VA.isRegLoc()) {
      EVT RegVT = VA.getLocVT();
      const TargetRegisterClass *RC =
          TriCore::AddrRegsRegClass.contains(VA.getLocReg())
              ? &TriCore::AddrRegsRegClass
              : &TriCore::DataRegsRegClass;
      Register VReg = MRI.createVirtualRegister(RC);
      MRI.addLiveIn(VA.getLocReg(), VReg);
      SDValue ArgIn = DAG.getCopyFromReg(Chain, dl, VReg, RegVT);
      InVals.push_back(ArgIn);
    } else {
      int FI = MFI.CreateFixedObject(4, VA.getLocMemOffset(), true);
      SDValue FIN = DAG.getFrameIndex(FI, MVT::i32);
      InVals.push_back(
          DAG.getLoad(VA.getValVT(), dl, Chain, FIN,
                      MachinePointerInfo::getFixedStack(MF, FI)));
    }
  }

  return Chain;
}

SDValue TriCoreTargetLowering::LowerCall(
    TargetLowering::CallLoweringInfo &CLI,
    SmallVectorImpl<SDValue> &InVals) const {
  SelectionDAG &DAG = CLI.DAG;
  SDLoc &dl = CLI.DL;
  SmallVectorImpl<ISD::OutputArg> &Outs = CLI.Outs;
  SmallVectorImpl<SDValue> &OutVals = CLI.OutVals;
  SmallVectorImpl<ISD::InputArg> &Ins = CLI.Ins;
  SDValue Chain = CLI.Chain;
  SDValue Callee = CLI.Callee;
  CLI.IsTailCall = false;
  CallingConv::ID CallConv = CLI.CallConv;
  bool IsVarArg = CLI.IsVarArg;

  MachineFunction &MF = DAG.getMachineFunction();
  SmallVector<CCValAssign, 16> ArgLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, ArgLocs, *DAG.getContext());
  CCInfo.AnalyzeCallOperands(Outs, CC_TriCore);

  unsigned NumBytes = CCInfo.getStackSize();
  Chain = DAG.getCALLSEQ_START(Chain, NumBytes, 0, dl);

  SmallVector<std::pair<Register, SDValue>, 8> RegsToPass;
  SmallVector<SDValue, 4> MemOpChains;
  SDValue StackPtr;

  for (unsigned i = 0, e = ArgLocs.size(); i != e; ++i) {
    const CCValAssign &VA = ArgLocs[i];
    SDValue Arg = OutVals[i];
    if (VA.isRegLoc()) {
      RegsToPass.emplace_back(VA.getLocReg(), Arg);
    } else {
      if (!StackPtr.getNode())
        StackPtr = DAG.getCopyFromReg(Chain, dl, TriCore::A10, MVT::i32);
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

  if (auto *G = dyn_cast<GlobalAddressSDNode>(Callee))
    Callee = DAG.getTargetGlobalAddress(G->getGlobal(), dl, MVT::i32);
  else if (auto *E = dyn_cast<ExternalSymbolSDNode>(Callee))
    Callee = DAG.getTargetExternalSymbol(E->getSymbol(), MVT::i32);

  SmallVector<SDValue, 8> Ops;
  Ops.push_back(Chain);
  Ops.push_back(Callee);
  for (const auto &[Reg, Val] : RegsToPass)
    Ops.push_back(DAG.getRegister(Reg, Val.getValueType()));

  const TargetRegisterInfo *TRI = Subtarget.getRegisterInfo();
  const uint32_t *Mask = TRI->getCallPreservedMask(MF, CallConv);
  Ops.push_back(DAG.getRegisterMask(Mask));
  if (Glue.getNode())
    Ops.push_back(Glue);

  SDVTList NodeTys = DAG.getVTList(MVT::Other, MVT::Glue);
  Chain = DAG.getNode(TriCoreISD::CALL, dl, NodeTys, Ops);
  Glue = Chain.getValue(1);

  Chain = DAG.getCALLSEQ_END(Chain, NumBytes, 0, Glue, dl);
  Glue = Chain.getValue(1);

  SmallVector<CCValAssign, 16> RVLocs;
  CCState RVInfo(CallConv, IsVarArg, MF, RVLocs, *DAG.getContext());
  RVInfo.AnalyzeCallResult(Ins, RetCC_TriCore);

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

bool TriCoreTargetLowering::CanLowerReturn(
    CallingConv::ID CallConv, MachineFunction &MF, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs, LLVMContext &Context,
    const Type *RetTy) const {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, MF, RVLocs, Context);
  return CCInfo.CheckReturn(Outs, RetCC_TriCore);
}

SDValue TriCoreTargetLowering::LowerReturn(
    SDValue Chain, CallingConv::ID CallConv, bool IsVarArg,
    const SmallVectorImpl<ISD::OutputArg> &Outs,
    const SmallVectorImpl<SDValue> &OutVals, const SDLoc &dl,
    SelectionDAG &DAG) const {
  SmallVector<CCValAssign, 16> RVLocs;
  CCState CCInfo(CallConv, IsVarArg, DAG.getMachineFunction(), RVLocs,
                 *DAG.getContext());
  CCInfo.AnalyzeReturn(Outs, RetCC_TriCore);

  SDValue Glue;
  SmallVector<SDValue, 4> RetOps(1, Chain);

  for (unsigned i = 0, e = RVLocs.size(); i != e; ++i) {
    const CCValAssign &VA = RVLocs[i];
    assert(VA.isRegLoc() && "Only register return values supported");
    Chain = DAG.getCopyToReg(Chain, dl, VA.getLocReg(), OutVals[i], Glue);
    Glue = Chain.getValue(1);
    RetOps.push_back(DAG.getRegister(VA.getLocReg(), VA.getLocVT()));
  }

  RetOps[0] = Chain;
  if (Glue.getNode())
    RetOps.push_back(Glue);

  return DAG.getNode(TriCoreISD::RET_GLUE, dl, MVT::Other, RetOps);
}
