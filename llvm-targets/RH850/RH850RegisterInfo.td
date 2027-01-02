//===-- RH850RegisterInfo.td - RH850 Register defs ---------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

let Namespace = "RH850" in {

def sub_even : SubRegIndex<32, 0>;
def sub_odd  : SubRegIndex<32, 32>;

class RH850Reg<bits<16> Enc, string n, list<string> alt = []>
    : Register<n, alt> {
  let HWEncoding = Enc;
}

class RH850RegPair<bits<16> Enc, string n, list<Register> subregs>
    : RegisterWithSubRegs<n, subregs> {
  let HWEncoding = Enc;
  let SubRegIndices = [sub_even, sub_odd];
  let CoveredBySubRegs = 1;
}

// 32 General Purpose Registers (R0-R31), DWARF IDs 0..31
def R0  : RH850Reg<0,  "r0", ["zero"]>, DwarfRegNum<[0]>;
def R1  : RH850Reg<1,  "r1">,           DwarfRegNum<[1]>;
def R2  : RH850Reg<2,  "r2">,           DwarfRegNum<[2]>;
def R3  : RH850Reg<3,  "r3", ["sp"]>,   DwarfRegNum<[3]>;
def R4  : RH850Reg<4,  "r4", ["gp"]>,   DwarfRegNum<[4]>;
def R5  : RH850Reg<5,  "r5", ["tp"]>,   DwarfRegNum<[5]>;
def R6  : RH850Reg<6,  "r6">,           DwarfRegNum<[6]>;
def R7  : RH850Reg<7,  "r7">,           DwarfRegNum<[7]>;
def R8  : RH850Reg<8,  "r8">,           DwarfRegNum<[8]>;
def R9  : RH850Reg<9,  "r9">,           DwarfRegNum<[9]>;
def R10 : RH850Reg<10, "r10">,          DwarfRegNum<[10]>;
def R11 : RH850Reg<11, "r11">,          DwarfRegNum<[11]>;
def R12 : RH850Reg<12, "r12">,          DwarfRegNum<[12]>;
def R13 : RH850Reg<13, "r13">,          DwarfRegNum<[13]>;
def R14 : RH850Reg<14, "r14">,          DwarfRegNum<[14]>;
def R15 : RH850Reg<15, "r15">,          DwarfRegNum<[15]>;
def R16 : RH850Reg<16, "r16">,          DwarfRegNum<[16]>;
def R17 : RH850Reg<17, "r17">,          DwarfRegNum<[17]>;
def R18 : RH850Reg<18, "r18">,          DwarfRegNum<[18]>;
def R19 : RH850Reg<19, "r19">,          DwarfRegNum<[19]>;
def R20 : RH850Reg<20, "r20">,          DwarfRegNum<[20]>;
def R21 : RH850Reg<21, "r21">,          DwarfRegNum<[21]>;
def R22 : RH850Reg<22, "r22">,          DwarfRegNum<[22]>;
def R23 : RH850Reg<23, "r23">,          DwarfRegNum<[23]>;
def R24 : RH850Reg<24, "r24">,          DwarfRegNum<[24]>;
def R25 : RH850Reg<25, "r25">,          DwarfRegNum<[25]>;
def R26 : RH850Reg<26, "r26">,          DwarfRegNum<[26]>;
def R27 : RH850Reg<27, "r27">,          DwarfRegNum<[27]>;
def R28 : RH850Reg<28, "r28">,          DwarfRegNum<[28]>;
def R29 : RH850Reg<29, "r29">,          DwarfRegNum<[29]>;
def R30 : RH850Reg<30, "r30", ["ep"]>,  DwarfRegNum<[30]>;
def R31 : RH850Reg<31, "r31", ["lp"]>,  DwarfRegNum<[31]>;
def PSW : RH850Reg<0,  "psw">;
def FPSR : RH850Reg<6, "fpsr">;

// 64-bit even-aligned GPR pairs for double-precision FPU (f64) & ld.dw/st.dw
def R6_R7   : RH850RegPair<6,  "r6",  [R6,  R7]>;
def R8_R9   : RH850RegPair<8,  "r8",  [R8,  R9]>;
def R10_R11 : RH850RegPair<10, "r10", [R10, R11]>;
def R12_R13 : RH850RegPair<12, "r12", [R12, R13]>;
def R14_R15 : RH850RegPair<14, "r14", [R14, R15]>;
def R16_R17 : RH850RegPair<16, "r16", [R16, R17]>;
def R18_R19 : RH850RegPair<18, "r18", [R18, R19]>;
def R20_R21 : RH850RegPair<20, "r20", [R20, R21]>;
def R22_R23 : RH850RegPair<22, "r22", [R22, R23]>;
def R24_R25 : RH850RegPair<24, "r24", [R24, R25]>;
def R26_R27 : RH850RegPair<26, "r26", [R26, R27]>;
def R28_R29 : RH850RegPair<28, "r28", [R28, R29]>;

// Allocation order prioritizes caller-saved R6..R19, then R1..R2, then
// callee-saved R20..R29, then reserved/special R30, R31, R3, R4, R5, R0.
def GPR : RegisterClass<"RH850", [i32, f32], 32, (add
  R6, R7, R8, R9, R10, R11, R12, R13, R14, R15, R16, R17, R18, R19,
  R1, R2,
  R20, R21, R22, R23, R24, R25, R26, R27, R28, R29,
  R30, R31, R3, R4, R5, R0
)>;

// Caller-saved non-argument registers safe for indirect tail calls (r10..r19).
def GPRTC : RegisterClass<"RH850", [i32], 32, (add
  R10, R11, R12, R13, R14, R15, R16, R17, R18, R19
)>;

def GPR64 : RegisterClass<"RH850", [f64, untyped], 32, (add
  R6_R7, R8_R9, R10_R11, R12_R13, R14_R15, R16_R17, R18_R19,
  R20_R21, R22_R23, R24_R25, R26_R27, R28_R29
)> {
  let Size = 64;
}

// 32 FXU 128-bit Vector Registers (WR0-WR31), DWARF IDs 64..95
foreach i = 0-31 in {
  def WR#i : RH850Reg<i, "wr"#i>, DwarfRegNum<[!add(i, 64)]>;
}

def WR : RegisterClass<"RH850", [v4f32, v4i32], 128, (add
  WR0, WR1, WR2, WR3, WR4, WR5, WR6, WR7,
  WR8, WR9, WR10, WR11, WR12, WR13, WR14, WR15,
  WR16, WR17, WR18, WR19, WR20, WR21, WR22, WR23,
  WR24, WR25, WR26, WR27, WR28, WR29, WR30, WR31
)> {
  let Size = 128;
}

} // Namespace = "RH850"
