//===-- TriCore.h - Top-level interface for TriCore -------------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_TRICORE_TRICORE_H
#define LLVM_LIB_TARGET_TRICORE_TRICORE_H

#include "llvm/CodeGen/ISDOpcodes.h"
#include "llvm/Support/CodeGen.h"

namespace llvm {

class FunctionPass;
class PassRegistry;
class TriCoreTargetMachine;

namespace TriCoreISD {
enum NodeType : unsigned {
  FIRST_NUMBER = ISD::BUILTIN_OP_END,
  RET_GLUE,
  CALL,
  CALL_IND,
  TAIL_CALL,
  TAIL_CALL_IND,
  BR_CC,
  SETCC,
  FCMP,
  DFCMP,
  DIV64,
  DIV64U,
  REM64,
  REM64U,
  BUILD_PAIR64,
  SPLIT_PAIR64,
  F64_TO_PAIR,
  PAIR_TO_F64,
  SINT64_TO_F64,
  UINT64_TO_F64,
  F64_TO_SINT64,
  F64_TO_UINT64,
  HI,
  LO,
  SDA,
  SDA2,
  SDA3,
  SDA4,
  ABS18,
};
} // namespace TriCoreISD

FunctionPass *createTriCoreISelDag(TriCoreTargetMachine &TM,
                                   CodeGenOptLevel OptLevel);
FunctionPass *createTriCoreCompressInstPass();
FunctionPass *createTriCoreLoopOptPass();
FunctionPass *createTriCoreCodeSizePhiFoldPass();

void initializeTriCoreAsmPrinterPass(PassRegistry &);
void initializeTriCoreDAGToDAGISelLegacyPass(PassRegistry &);
void initializeTriCoreCompressInstPassPass(PassRegistry &);
void initializeTriCoreLoopOptPassPass(PassRegistry &);
void initializeTriCoreCodeSizePhiFoldPassPass(PassRegistry &);

} // end namespace llvm

#endif
