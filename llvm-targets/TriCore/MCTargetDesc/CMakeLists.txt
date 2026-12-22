add_llvm_component_library(LLVMTriCoreDesc
  TriCoreAsmBackend.cpp
  TriCoreELFObjectWriter.cpp
  TriCoreInstPrinter.cpp
  TriCoreMCAsmInfo.cpp
  TriCoreMCCodeEmitter.cpp
  TriCoreMCTargetDesc.cpp
  TriCoreTargetStreamer.cpp

  LINK_COMPONENTS
  MC
  Support
  TriCoreInfo

  ADD_TO_COMPONENT
  TriCore
)
