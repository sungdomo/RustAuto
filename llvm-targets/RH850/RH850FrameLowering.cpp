//===-- RH850FrameLowering.cpp - RH850 Frame Lowering ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850FrameLowering.h"
#include "RH850Subtarget.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"

using namespace llvm;

bool RH850FrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void RH850FrameLowering::emitPrologue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  // Phase 1b: emit `prepare` for non-leaf / stack-allocating frames.
  (void)ST;
}

void RH850FrameLowering::emitEpilogue(MachineFunction &MF,
                                      MachineBasicBlock &MBB) const {
  // Phase 1b: emit `dispose` for non-leaf / stack-allocating frames.
}
