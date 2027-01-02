//===-- RH850CallingConv.td - RH850 CC-RH Calling Conv -----*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

// Primary ABI: Renesas CC-RH (arguments in r6-r9, return in r10/r11).
def CC_RH850_CCRH : CallingConv<[
  CCCustom<"rustauto::CC_RustAuto_ByVal">,
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCCustom<"CC_RH850_Split64">,
  CCCustom<"CC_RH850_F64">,
  CCIfType<[v4f32, v4i32], CCAssignToReg<[WR0, WR1, WR2, WR3]>>,
  CCIfType<[v4f32, v4i32], CCAssignToStack<16, 4>>,
  CCIfType<[i32, f32], CCAssignToReg<[R6, R7, R8, R9]>>,
  CCAssignToStack<4, 4>
]>;

// Stack-only variadic arguments after fixed parameters (ELF-EABI default).
// Under opt-in CC-RH ABI mode (-mabi=ccrh), variadic arguments are passed
// through CC_RH850_CCRH (using remaining r6..r9 before spilling to stack)
// and saved into a callee register save area.
def CC_RH850_VarArg : CallingConv<[
  CCCustom<"rustauto::CC_RustAuto_ByVal">,
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCIfType<[v4f32, v4i32], CCAssignToStack<16, 4>>,
  CCIfType<[f64], CCAssignToStack<8, 4>>,
  CCAssignToStack<4, 4>
]>;

def RetCC_RH850_CCRH : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCIfType<[v4f32, v4i32], CCAssignToReg<[WR0, WR1]>>,
  CCIfType<[f64], CCAssignToReg<[R10_R11]>>,
  CCIfType<[i32, f32], CCAssignToReg<[R10, R11]>>
]>;

// Callee-saved registers under Renesas CC-RH: r20..r29 and r31 (lp).
def CSR_RH850_CCRH : CalleeSavedRegs<(add
  R20, R21, R22, R23, R24, R25, R26, R27, R28, R29, R31
)>;

// Full ISR caller-context save set (all modifiable GPRs).
def CSR_RH850_ISR : CalleeSavedRegs<(add
  R1, R2, R6, R7, R8, R9, R10, R11, R12, R13, R14, R15,
  R16, R17, R18, R19, R20, R21, R22, R23, R24, R25, R26, R27,
  R28, R29, R30, R31
)>;

// Banked EI interrupt save set (HW register bank saves r1,r2,r6..r19,r30,r31).
def CSR_RH850_ISR_BANK : CalleeSavedRegs<(add
  R20, R21, R22, R23, R24, R25, R26, R27, R28, R29
)>;

// Full ISR caller-context save set with G4MH FXU vector registers (+simd).
def CSR_RH850_ISR_SIMD : CalleeSavedRegs<(add
  CSR_RH850_ISR,
  WR0, WR1, WR2, WR3, WR4, WR5, WR6, WR7,
  WR8, WR9, WR10, WR11, WR12, WR13, WR14, WR15,
  WR16, WR17, WR18, WR19, WR20, WR21, WR22, WR23,
  WR24, WR25, WR26, WR27, WR28, WR29, WR30, WR31
)>;

// Banked EI interrupt save set with G4MH FXU vector registers (+simd).
// Hardware register banks save only GPRs (r1,r2,r6..r19,r30,r31), not WR0..WR31.
def CSR_RH850_ISR_BANK_SIMD : CalleeSavedRegs<(add
  CSR_RH850_ISR_BANK,
  WR0, WR1, WR2, WR3, WR4, WR5, WR6, WR7,
  WR8, WR9, WR10, WR11, WR12, WR13, WR14, WR15,
  WR16, WR17, WR18, WR19, WR20, WR21, WR22, WR23,
  WR24, WR25, WR26, WR27, WR28, WR29, WR30, WR31
)>;
