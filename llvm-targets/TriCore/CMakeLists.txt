add_llvm_component_group(TriCore)

file(REAL_PATH "${CMAKE_CURRENT_SOURCE_DIR}" _rustauto_tricore_real_dir)
include_directories("${_rustauto_tricore_real_dir}/../Common")

set(LLVM_TARGET_DEFINITIONS TriCore.td)

tablegen(LLVM TriCoreGenAsmWriter.inc -gen-asm-writer)
tablegen(LLVM TriCoreGenCallingConv.inc -gen-callingconv)
tablegen(LLVM TriCoreGenDAGISel.inc -gen-dag-isel)
tablegen(LLVM TriCoreGenDisassemblerTables.inc -gen-disassembler)
tablegen(LLVM TriCoreGenInstrInfo.inc -gen-instr-info)
tablegen(LLVM TriCoreGenMCCodeEmitter.inc -gen-emitter)
tablegen(LLVM TriCoreGenRegisterInfo.inc -gen-register-info)
tablegen(LLVM TriCoreGenSubtargetInfo.inc -gen-subtarget)

add_public_tablegen_target(TriCoreCommonTableGen)

add_llvm_target(TriCoreCodeGen
  TriCoreAsmPrinter.cpp
  TriCoreCompressInstPass.cpp
  TriCoreFrameLowering.cpp
  TriCoreISelDAGToDAG.cpp
  TriCoreISelLowering.cpp
  TriCoreInstrInfo.cpp
  TriCoreLoopOptPass.cpp
  TriCoreMCInstLower.cpp
  TriCoreRegisterInfo.cpp
  TriCoreSubtarget.cpp
  TriCoreTargetMachine.cpp
  TriCoreTargetObjectFile.cpp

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
  TriCoreDesc
  TriCoreInfo

  ADD_TO_COMPONENT
  TriCore
)

add_subdirectory(AsmParser)
add_subdirectory(Disassembler)
add_subdirectory(MCTargetDesc)
add_subdirectory(TargetInfo)
