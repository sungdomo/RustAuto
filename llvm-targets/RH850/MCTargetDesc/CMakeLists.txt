add_llvm_component_library(LLVMRH850Desc
  RH850AsmBackend.cpp
  RH850ELFObjectWriter.cpp
  RH850InstPrinter.cpp
  RH850MCAsmInfo.cpp
  RH850MCCodeEmitter.cpp
  RH850MCTargetDesc.cpp
  RH850TargetStreamer.cpp

  LINK_COMPONENTS
  MC
  Support
  RH850Info

  ADD_TO_COMPONENT
  RH850
)
