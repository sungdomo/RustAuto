add_llvm_component_group(TriCore)

set(LLVM_TARGET_DEFINITIONS TriCore.td)

tablegen(LLVM TriCoreGenRegisterInfo.inc -gen-register-info)
tablegen(LLVM TriCoreGenInstrInfo.inc -gen-instr-info)
tablegen(LLVM TriCoreGenSubtargetInfo.inc -gen-subtarget)
tablegen(LLVM TriCoreGenCallingConv.inc -gen-callingconv)
tablegen(LLVM TriCoreGenAsmWriter.inc -gen-asm-writer)
tablegen(LLVM TriCoreGenMCCodeEmitter.inc -gen-emitter)

add_public_tablegen_target(TriCoreCommonTableGen)

add_llvm_target(TriCoreCodeGen
  TriCoreTargetMachine.cpp

  LINK_COMPONENTS
  Core
  CodeGen
  MC
  Support
  Target
  TriCoreInfo

  ADD_TO_COMPONENT
  TriCore
)

add_subdirectory(TargetInfo)
