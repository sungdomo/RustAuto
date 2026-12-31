//===-- TriCoreSchedule.td - TriCore Scheduling Models -----*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// TriCore TC1.8 (AURIX TC4xx) and TC1.6.2 (AURIX TC2xx/TC3xx) in-order
// dual-issue execution pipelines:
//   - IP (Integer Pipeline): data ALU, multiply, divide, bit ops, selects
//   - LS (Load/Store Pipeline): memory ops, LEA, address arithmetic/moves
//   - LP (Loop/Branch Pipeline): branches, calls, returns
//   - FPU (Floating-Point Pipeline): IEEE-754 hardware floating-point arithmetic
//
//===----------------------------------------------------------------------===//

def TC18Model : SchedMachineModel {
  let IssueWidth = 2;
  let MicroOpBufferSize = 0;
  let LoopMicroOpBufferSize = 0;
  let LoadLatency = 2;
  let MispredictPenalty = 4;
  let PostRAScheduler = 1;
  let CompleteModel = 0;
}

let SchedModel = TC18Model in {

def TC18IPUnit  : ProcResource<1>;
def TC18LSUnit  : ProcResource<1>;
def TC18LPUnit  : ProcResource<1>;
def TC18FPUUnit : ProcResource<1>;

def WriteTC18ALU    : SchedWriteRes<[TC18IPUnit]>  { let Latency = 1; }
def WriteTC18Mul    : SchedWriteRes<[TC18IPUnit]>  { let Latency = 2; }
def WriteTC18Div    : SchedWriteRes<[TC18IPUnit]>  {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}
def WriteTC18Div64  : SchedWriteRes<[TC18IPUnit]>  {
  let Latency = 20;
  let ReleaseAtCycles = [20];
}
def WriteTC18Load   : SchedWriteRes<[TC18LSUnit]>  { let Latency = 2; }
def WriteTC18Store  : SchedWriteRes<[TC18LSUnit]>  { let Latency = 1; }
def WriteTC18Addr   : SchedWriteRes<[TC18LSUnit]>  { let Latency = 1; }
def WriteTC18Br     : SchedWriteRes<[TC18LPUnit]>  { let Latency = 1; }
def WriteTC18FPU    : SchedWriteRes<[TC18FPUUnit]> { let Latency = 3; }
def WriteTC18FDiv   : SchedWriteRes<[TC18FPUUnit]> {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}
def WriteTC18DFPU   : SchedWriteRes<[TC18FPUUnit]> { let Latency = 4; }
def WriteTC18DFDiv  : SchedWriteRes<[TC18FPUUnit]> {
  let Latency = 18;
  let ReleaseAtCycles = [18];
}

def : InstRW<[WriteTC18ALU], (instregex
  "^NOP16$", "^DEBUG16$", "^MOV16_ri$", "^MOV16_rr$",
  "^MOV32_ri$", "^MOVH32_ri$", "^MOVH32_sym$",
  "^ADDI32_ri$", "^ADDI32_sym$",
  "^ADD32_rr$", "^SUB32_rr$", "^NEG32_r$",
  "^ADDX32_rr$", "^SUBX32_rr$", "^ADDC32_rr$", "^SUBC32_rr$",
  "^ABS32_r$", "^ABSS32_r$", "^ABSDIF32_rr$", "^PARITY32_r$",
  "^MIN32_rr$", "^MINU32_rr$", "^MAX32_rr$", "^MAXU32_rr$",
  "^ADDS32_rr$", "^ADDSU32_rr$", "^SUBS32_rr$", "^SUBSU32_rr$",
  "^AND32_rr$", "^OR32_rr$", "^XOR32_rr$",
  "^SH32_rr$", "^SHA32_rr$", "^SH32_ri$", "^SHA32_ri$",
  "^AND32_ri$", "^OR32_ri$", "^XOR32_ri$",
  "^EQ32_rr$", "^NE32_rr$", "^LT32_rr$", "^LTU32_rr$", "^GE32_rr$", "^GEU32_rr$",
  "^EQ32_ri$", "^NE32_ri$", "^LT32_ri$", "^LTU32_ri$", "^GE32_ri$", "^GEU32_ri$",
  "^SEL32_rrr$", "^SELN32_rrr$",
  "^CADD32_rrr$", "^CADDN32_rrr$", "^CSUB32_rrr$", "^CSUBN32_rrr$",
  "^CLZ32_r$", "^CLO32_r$", "^CLS32_r$", "^POPCNT32_r$",
  "^DEXTR32_rri$", "^DEXTR32_rrr$", "^SHUFFLE32_ri$",
  "^EXTR32_ri$", "^EXTRU32_ri$", "^INSERT32_rri$",
  "^ADD16_rr$", "^ADD16_ri$", "^SUB16_rr$", "^RSUB16_r$", "^NOT16_r$",
  "^SH16_ri$", "^CMOV16_rr$", "^CMOVN16_rr$", "^CADD16_ri$", "^CADDN16_ri$",
  "^AND16_rr$", "^OR16_rr$", "^XOR16_rr$",
  "^ADD_H32_rr$", "^SUB_H32_rr$", "^ADDS_H32_rr$", "^SUBS_H32_rr$",
  "^MFCR32$", "^MTCR32$", "^MFDCR32$", "^MTDCR32$",
  "^ENABLE$", "^DISABLE$", "^DISABLE_d$", "^RESTORE_d$",
  "^SVLCX32$", "^RSLCX32$", "^WAIT32$", "^LSYNC32$",
  "^DSYNC$", "^ISYNC$"
)>;

def : InstRW<[WriteTC18Mul], (instrs
  MUL16_rr, MUL32_rr, MUL64_rr, MULU64_rr,
  MADD32_rrr, MSUB32_rrr,
  MADD64_rrr, MADDU64_rrr, MSUB64_rrr, MSUBU64_rrr,
  MUL_Q32_rr, MADD_Q32_rrr, MSUB_Q32_rrr
)>;
def : InstRW<[WriteTC18Div], (instrs DIV32_rr, DIVU32_rr)>;
def : InstRW<[WriteTC18Div64], (instrs DIV64_rr, DIV64U_rr, REM64_rr, REM64U_rr)>;

def : InstRW<[WriteTC18Addr], (instrs
  MOV_AA16, MOV_A16_rd, MOV_A16_ri, SUB_A16_sp,
  ADD_A16_rr, ADD_A16_ri,
  MOV_A32_rd, MOV_D32_ra, MOVH_A32_ri, MOVH_A32_sym,
  LEA32, LEA32_bol, LEA32_bol_lo, LEA32_abs,
  LEA32_sda, LEA32_sda_a1, LEA32_sda_a8, LEA32_sda_a9,
  ADD_A32_rr, SUB_A32_rr, ADDSC_A32,
  EQ_A32_rr, NE_A32_rr, LT_A32_rr, GE_A32_rr
)>;

def : InstRW<[WriteTC18Load], (instregex "^LD16_", "^LD32_", "^SWAP32_w$",
                                          "^CMPSWAP32_w$", "^LDMST32$",
                                          "^SWAPMSK32_w$")>;
def : InstRW<[WriteTC18Store], (instregex "^ST16_", "^ST32_",
                                           "^CACHEA_", "^CACHEI_")>;

def : InstRW<[WriteTC18Br], (instrs
  RET16, RFE16, RFM32, RFH32, SYSCALL32, HVCALL32,
  J32, JEQ32_rr, JNE32_rr, JLT32_rr, JLTU32_rr, JGE32_rr, JGEU32_rr,
  JEQ32_ri, JNE32_ri, JLT32_ri, JLTU32_ri, JGE32_ri, JGEU32_ri,
  JZT32, JNZT32, JZT16_d15, JNZT16_d15,
  LOOP32, LOOPU32,
  CALL32, CALLI32_a, JI16_a
)>;

def : InstRW<[WriteTC18FPU], (instrs
  ADDF32_rr, SUBF32_rr, MULF32_rr, MADDF32_rrr, MSUBF32_rrr, CMPF32_rr,
  FTOIZ32_r, ITOF32_r, UTOF32_r, FTOUZ32_r, QSEEDF32_r, UPDFL32_r,
  FTOQ31_r, FTOQ31Z_r, Q31TOF_r,
  ADDF32_TC18_rr, SUBF32_TC18_rr, MULF32_TC18_rr,
  MADDF32_TC18_rrr, MSUBF32_TC18_rrr, CMPF32_TC18_rr,
  ABSF32_TC18_r, NEGF32_TC18_r, MAXF32_TC18_rr, MINF32_TC18_rr,
  FTOIZ32_TC18_r, FTOI32_TC18_r, FTOIN32_TC18_r,
  FTOUZ32_TC18_r, FTOU32_TC18_r,
  ITOF32_TC18_r, UTOF32_TC18_r,
  FTOHP32_TC18_r, HPTOF32_TC18_r,
  FTOQ31_TC18_r, FTOQ31Z_TC18_r, Q31TOF_TC18_r,
  QSEEDF32_TC18_r, UPDFL32_TC18_r
)>;
def : InstRW<[WriteTC18FDiv], (instrs DIVF32_rr, DIVF32_TC18_rr)>;

def : InstRW<[WriteTC18DFPU], (instrs
  ADD_DF, SUB_DF, MUL_DF, MADD_DF, MSUB_DF,
  ABS_DF, NEG_DF, MAX_DF, MIN_DF, CMP_DF, QSEED_DF,
  DFTOIZ, DFTOUZ, DFTOLZ, DFTOULZ,
  DFTOI, DFTOIN, DFTOU, DFTOL, DFTOUL,
  ITODF, UTODF, LTODF, ULTODF,
  DFTOF, FTODF
)>;
def : InstRW<[WriteTC18DFDiv], (instrs DIV_DF)>;

} // SchedModel = TC18Model

//===----------------------------------------------------------------------===//
// TriCore TC1.6.2 (AURIX TC2xx / TC3xx) In-Order Dual-Issue Model
//===----------------------------------------------------------------------===//

def TC162Model : SchedMachineModel {
  let IssueWidth = 2;
  let MicroOpBufferSize = 0;
  let LoopMicroOpBufferSize = 0;
  let LoadLatency = 2;
  let MispredictPenalty = 4;
  let PostRAScheduler = 1;
  let CompleteModel = 0;
}

let SchedModel = TC162Model in {

def TC162IPUnit  : ProcResource<1>;
def TC162LSUnit  : ProcResource<1>;
def TC162LPUnit  : ProcResource<1>;
def TC162FPUUnit : ProcResource<1>;

def WriteTC162ALU   : SchedWriteRes<[TC162IPUnit]>  { let Latency = 1; }
def WriteTC162Mul   : SchedWriteRes<[TC162IPUnit]>  { let Latency = 2; }
def WriteTC162Div   : SchedWriteRes<[TC162IPUnit]>  {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}
def WriteTC162Load  : SchedWriteRes<[TC162LSUnit]>  { let Latency = 2; }
def WriteTC162Store : SchedWriteRes<[TC162LSUnit]>  { let Latency = 1; }
def WriteTC162Addr  : SchedWriteRes<[TC162LSUnit]>  { let Latency = 1; }
def WriteTC162Br    : SchedWriteRes<[TC162LPUnit]>  { let Latency = 1; }
def WriteTC162FPU   : SchedWriteRes<[TC162FPUUnit]> { let Latency = 3; }
def WriteTC162FDiv  : SchedWriteRes<[TC162FPUUnit]> {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}

def : InstRW<[WriteTC162ALU], (instregex
  "^NOP16$", "^DEBUG16$", "^MOV16_ri$", "^MOV16_rr$",
  "^MOV32_ri$", "^MOVH32_ri$", "^MOVH32_sym$",
  "^ADDI32_ri$", "^ADDI32_sym$",
  "^ADD32_rr$", "^SUB32_rr$", "^NEG32_r$",
  "^ADDX32_rr$", "^SUBX32_rr$", "^ADDC32_rr$", "^SUBC32_rr$",
  "^ABS32_r$", "^ABSS32_r$", "^ABSDIF32_rr$", "^PARITY32_r$",
  "^MIN32_rr$", "^MINU32_rr$", "^MAX32_rr$", "^MAXU32_rr$",
  "^ADDS32_rr$", "^ADDSU32_rr$", "^SUBS32_rr$", "^SUBSU32_rr$",
  "^AND32_rr$", "^OR32_rr$", "^XOR32_rr$",
  "^SH32_rr$", "^SHA32_rr$", "^SH32_ri$", "^SHA32_ri$",
  "^AND32_ri$", "^OR32_ri$", "^XOR32_ri$",
  "^EQ32_rr$", "^NE32_rr$", "^LT32_rr$", "^LTU32_rr$", "^GE32_rr$", "^GEU32_rr$",
  "^EQ32_ri$", "^NE32_ri$", "^LT32_ri$", "^LTU32_ri$", "^GE32_ri$", "^GEU32_ri$",
  "^SEL32_rrr$", "^SELN32_rrr$",
  "^CADD32_rrr$", "^CADDN32_rrr$", "^CSUB32_rrr$", "^CSUBN32_rrr$",
  "^CLZ32_r$", "^CLO32_r$", "^CLS32_r$", "^POPCNT32_r$",
  "^DEXTR32_rri$", "^DEXTR32_rrr$", "^SHUFFLE32_ri$",
  "^EXTR32_ri$", "^EXTRU32_ri$", "^INSERT32_rri$",
  "^ADD16_rr$", "^ADD16_ri$", "^SUB16_rr$", "^RSUB16_r$", "^NOT16_r$",
  "^SH16_ri$", "^CMOV16_rr$", "^CMOVN16_rr$", "^CADD16_ri$", "^CADDN16_ri$",
  "^AND16_rr$", "^OR16_rr$", "^XOR16_rr$",
  "^ADD_H32_rr$", "^SUB_H32_rr$", "^ADDS_H32_rr$", "^SUBS_H32_rr$",
  "^MFCR32$", "^MTCR32$", "^MFDCR32$", "^MTDCR32$",
  "^ENABLE$", "^DISABLE$", "^DISABLE_d$", "^RESTORE_d$",
  "^SVLCX32$", "^RSLCX32$", "^WAIT32$",
  "^DSYNC$", "^ISYNC$"
)>;

def : InstRW<[WriteTC162Mul], (instrs
  MUL16_rr, MUL32_rr, MUL64_rr, MULU64_rr,
  MADD32_rrr, MSUB32_rrr,
  MADD64_rrr, MADDU64_rrr, MSUB64_rrr, MSUBU64_rrr,
  MUL_Q32_rr, MADD_Q32_rrr, MSUB_Q32_rrr
)>;
def : InstRW<[WriteTC162Div], (instrs DIV32_rr, DIVU32_rr)>;

def : InstRW<[WriteTC162Addr], (instrs
  MOV_AA16, MOV_A16_rd, MOV_A16_ri, SUB_A16_sp,
  ADD_A16_rr, ADD_A16_ri,
  MOV_A32_rd, MOV_D32_ra, MOVH_A32_ri, MOVH_A32_sym,
  LEA32, LEA32_bol, LEA32_bol_lo, LEA32_abs,
  LEA32_sda, LEA32_sda_a1, LEA32_sda_a8, LEA32_sda_a9,
  ADD_A32_rr, SUB_A32_rr, ADDSC_A32,
  EQ_A32_rr, NE_A32_rr, LT_A32_rr, GE_A32_rr
)>;

def : InstRW<[WriteTC162Load], (instregex "^LD16_", "^LD32_", "^SWAP32_w$",
                                           "^CMPSWAP32_w$", "^LDMST32$",
                                           "^SWAPMSK32_w$")>;
def : InstRW<[WriteTC162Store], (instregex "^ST16_", "^ST32_",
                                            "^CACHEA_", "^CACHEI_")>;

def : InstRW<[WriteTC162Br], (instrs
  RET16, RFE16, RFM32, SYSCALL32,
  J32, JEQ32_rr, JNE32_rr, JLT32_rr, JLTU32_rr, JGE32_rr, JGEU32_rr,
  JEQ32_ri, JNE32_ri, JLT32_ri, JLTU32_ri, JGE32_ri, JGEU32_ri,
  JZT32, JNZT32, JZT16_d15, JNZT16_d15,
  LOOP32, LOOPU32,
  CALL32, CALLI32_a, JI16_a
)>;

def : InstRW<[WriteTC162FPU], (instrs
  ADDF32_rr, SUBF32_rr, MULF32_rr, MADDF32_rrr, MSUBF32_rrr, CMPF32_rr,
  FTOIZ32_r, ITOF32_r, UTOF32_r, FTOUZ32_r, QSEEDF32_r, UPDFL32_r,
  FTOQ31_r, FTOQ31Z_r, Q31TOF_r
)>;
def : InstRW<[WriteTC162FDiv], (instrs DIVF32_rr)>;

} // SchedModel = TC162Model
