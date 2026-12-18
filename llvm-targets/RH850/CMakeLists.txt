add_llvm_component_group(RH850)

set(LLVM_TARGET_DEFINITIONS RH850.td)

tablegen(LLVM RH850GenRegisterInfo.inc -gen-register-info)
tablegen(LLVM RH850GenInstrInfo.inc -gen-instr-info)
tablegen(LLVM RH850GenSubtargetInfo.inc -gen-subtarget)
tablegen(LLVM RH850GenCallingConv.inc -gen-callingconv)
tablegen(LLVM RH850GenAsmWriter.inc -gen-asm-writer)
tablegen(LLVM RH850GenMCCodeEmitter.inc -gen-emitter)

add_public_tablegen_target(RH850CommonTableGen)

add_llvm_target(RH850CodeGen
  RH850TargetMachine.cpp

  LINK_COMPONENTS
  Core
  CodeGen
  MC
  Support
  Target
  RH850Info

  ADD_TO_COMPONENT
  RH850
)

add_subdirectory(TargetInfo)
