add_llvm_component_group(RH850)

file(REAL_PATH "${CMAKE_CURRENT_SOURCE_DIR}" _rustauto_rh850_real_dir)
include_directories("${_rustauto_rh850_real_dir}/../Common")

set(LLVM_TARGET_DEFINITIONS RH850.td)

tablegen(LLVM RH850GenAsmWriter.inc -gen-asm-writer)
tablegen(LLVM RH850GenCallingConv.inc -gen-callingconv)
tablegen(LLVM RH850GenDAGISel.inc -gen-dag-isel)
tablegen(LLVM RH850GenDisassemblerTables.inc -gen-disassembler)
tablegen(LLVM RH850GenInstrInfo.inc -gen-instr-info)
tablegen(LLVM RH850GenMCCodeEmitter.inc -gen-emitter)
tablegen(LLVM RH850GenRegisterInfo.inc -gen-register-info)
tablegen(LLVM RH850GenSubtargetInfo.inc -gen-subtarget)

add_public_tablegen_target(RH850CommonTableGen)

add_llvm_target(RH850CodeGen
  RH850AsmPrinter.cpp
  RH850CompressInstPass.cpp
  RH850FrameLowering.cpp
  RH850ISelDAGToDAG.cpp
  RH850ISelLowering.cpp
  RH850InstrInfo.cpp
  RH850MCInstLower.cpp
  RH850RegisterInfo.cpp
  RH850Subtarget.cpp
  RH850TargetMachine.cpp
  RH850TargetObjectFile.cpp

  LINK_COMPONENTS
  Analysis
  AsmPrinter
  CodeGen
  CodeGenTypes
  Core
  MC
  SelectionDAG
  Support
  Target
  TargetParser
  TransformUtils
  RH850Desc
  RH850Info

  ADD_TO_COMPONENT
  RH850
)

add_subdirectory(AsmParser)
add_subdirectory(Disassembler)
add_subdirectory(MCTargetDesc)
add_subdirectory(TargetInfo)
