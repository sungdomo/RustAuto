//===-- TriCoreCallingConv.td - TriCore EABI Calling Conv --*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

// Pointer arguments are routed to A4-A7 by CC_TriCore_Pointer in C++ lowering
// when pointer metadata is present; scalar i32/f32 go to D4-D7 and i64/f64 to
// E4/E6. By-value aggregates are placed on the stack.
def CC_TriCore : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCCustom<"rustauto::CC_RustAuto_ByVal">,
  CCCustom<"CC_TriCore_Pointer">,
  CCCustom<"CC_TriCore_Split64">,
  CCIfType<[i32, f32], CCAssignToReg<[D4, D5, D6, D7]>>,
  CCIfType<[i64, f64], CCAssignToReg<[E4, E6]>>,
  CCAssignToStack<4, 4>
]>;

// Per TriCore EABI v2.4, unnamed variadic arguments are always passed on stack.
def CC_TriCore_VarArg : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCCustom<"rustauto::CC_RustAuto_ByVal">,
  CCAssignToStack<4, 4>
]>;

def RetCC_TriCore : CallingConv<[
  CCIfType<[i8, i16], CCPromoteToType<i32>>,
  CCCustom<"RetCC_TriCore_Pointer">,
  CCIfType<[i32, f32], CCAssignToReg<[D2, D3]>>,
  CCIfType<[i64, f64], CCAssignToReg<[E2]>>
]>;

// Upper-context registers saved automatically in hardware CSA on `call`:
def CSR_TriCore : CalleeSavedRegs<(add
  A10, A11, A12, A13, A14, A15,
  D8, D9, D10, D11, D12, D13, D14, D15
)>;
