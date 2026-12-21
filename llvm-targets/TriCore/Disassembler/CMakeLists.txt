add_llvm_component_library(LLVMTriCoreDisassembler
  TriCoreDisassembler.cpp

  LINK_COMPONENTS
  MCDisassembler
  MC
  TriCoreDesc
  TriCoreInfo
  Support

  ADD_TO_COMPONENT
  TriCore
)
