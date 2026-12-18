//===-- TriCoreFrameLowering.cpp - TriCore Frame Lowering -----------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreFrameLowering.h"
#include "TriCoreSubtarget.h"
#include "llvm/CodeGen/MachineFrameInfo.h"
#include "llvm/CodeGen/MachineFunction.h"

using namespace llvm;

bool TriCoreFrameLowering::hasFPImpl(const MachineFunction &MF) const {
  return MF.getFrameInfo().hasVarSizedObjects();
}

void TriCoreFrameLowering::emitPrologue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  // Upper-context registers (a10..a15, d8..d15) are saved automatically into
  // hardware CSA by `call`. Stack allocation for non-leaf frames is Phase 1b.
  (void)ST;
}

void TriCoreFrameLowering::emitEpilogue(MachineFunction &MF,
                                        MachineBasicBlock &MBB) const {
  // Hardware `ret` restores upper context from CSA automatically.
}
