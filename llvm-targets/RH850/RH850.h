//===-- RH850.h - Top-level interface for RH850 -----------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RH850_RH850_H
#define LLVM_LIB_TARGET_RH850_RH850_H

#include "llvm/CodeGen/ISDOpcodes.h"
#include "llvm/Support/CodeGen.h"

namespace llvm {

class FunctionPass;
class PassRegistry;
class RH850TargetMachine;

namespace RH850ISD {
enum NodeType : unsigned {
  FIRST_NUMBER = ISD::BUILTIN_OP_END,
  RET_GLUE,
  CALL,
  CALL_IND,
  TAIL_CALL,
  TAIL_CALL_IND,
  CMP,
  BR_CC,
  SETCC,
  SELECT_CC,
  FBR_CC,
  FSETCC,
  FSELECT_CC,
  WRAPPER,
  SDA,
  LDV_W,
  LDV_W_LANE,
  STV_W,
  BUILD_F64,
  SPLIT_F64,
  SINT64_TO_F64,
  UINT64_TO_F64,
  F64_TO_SINT64,
  F64_TO_UINT64,
};
} // namespace RH850ISD

FunctionPass *createRH850ISelDag(RH850TargetMachine &TM,
                                 CodeGenOptLevel OptLevel);
FunctionPass *createRH850CompressInstPass();
FunctionPass *createRH850CodeSizePhiFoldPass();

void initializeRH850AsmPrinterPass(PassRegistry &);
void initializeRH850DAGToDAGISelLegacyPass(PassRegistry &);
void initializeRH850CompressInstPassPass(PassRegistry &);
void initializeRH850CodeSizePhiFoldPassPass(PassRegistry &);

} // end namespace llvm

#endif
