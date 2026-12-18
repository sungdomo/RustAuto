//===-- RH850CallingConv.td - RH850 CC-RH Calling Conv -----*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

// Primary ABI: Renesas CC-RH (arguments in r6-r9, return in r10/r11).
def CC_RH850_CCRH : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCCustom<"CC_RH850_Split64">,
  CCCustom<"CC_RH850_F64">,
  CCIfType<[i32, f32], CCAssignToReg<[R6, R7, R8, R9]>>,
  CCAssignToStack<4, 4>
]>;

def RetCC_RH850_CCRH : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCIfType<[f64], CCAssignToReg<[R10_R11]>>,
  CCIfType<[i32, f32], CCAssignToReg<[R10, R11]>>
]>;

// Callee-saved registers under Renesas CC-RH: r20..r29 and r31 (lp).
def CSR_RH850_CCRH : CalleeSavedRegs<(add
  R20, R21, R22, R23, R24, R25, R26, R27, R28, R29, R31
)>;
