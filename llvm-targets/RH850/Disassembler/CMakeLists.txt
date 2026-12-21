add_llvm_component_library(LLVMRH850Disassembler
  RH850Disassembler.cpp

  LINK_COMPONENTS
  MCDisassembler
  MC
  RH850Desc
  RH850Info
  Support

  ADD_TO_COMPONENT
  RH850
)
