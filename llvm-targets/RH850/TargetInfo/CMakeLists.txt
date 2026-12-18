add_llvm_component_library(LLVMRH850Info
  RH850TargetInfo.cpp

  LINK_COMPONENTS
  MC
  Support

  ADD_TO_COMPONENT
  RH850
)
