//===-- RH850Schedule.td - RH850 G4MH2 Dual-Issue Model ---*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Renesas RH850/G4MH2 (RH850/U2A & RH850/U2B) out-of-order dual-issue
// superscalar pipelines calibrated to RH850G4MH: SW UM.pdf Appendix A:
//   - Int0 / Int1: Dual integer ALU, move, shift, bit, compare, select pipes
//   - LS: Load/store, prepare/dispose frame, atomic LL/SC, double-word pipe
//   - FPU: Single/double-precision IEEE-754 hardware FPU pipeline
//
//===----------------------------------------------------------------------===//

def RH850G4MHModel : SchedMachineModel {
  let IssueWidth = 2;
  let MicroOpBufferSize = 16;
  let LoopMicroOpBufferSize = 16;
  let LoadLatency = 3;
  let MispredictPenalty = 6;
  let CompleteModel = 0;
}

let SchedModel = RH850G4MHModel in {

def G4MHInt0 : ProcResource<1>;
def G4MHInt1 : ProcResource<1>;
def G4MHLS   : ProcResource<1>;
def G4MHFPU  : ProcResource<1>;

def G4MHInt : ProcResGroup<[G4MHInt0, G4MHInt1]>;

// Integer execution units (SW UM Appendix A Table A.1)
def WriteG4MHALU   : SchedWriteRes<[G4MHInt]>  { let Latency = 1; }
def WriteG4MHMul   : SchedWriteRes<[G4MHInt0]> { let Latency = 3; }
def WriteG4MHDivQ  : SchedWriteRes<[G4MHInt0]> {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}
def WriteG4MHDiv   : SchedWriteRes<[G4MHInt0]> {
  let Latency = 19;
  let ReleaseAtCycles = [19];
}

// Memory & atomic units
def WriteG4MHLoad   : SchedWriteRes<[G4MHLS]> { let Latency = 3; }
def WriteG4MHStore  : SchedWriteRes<[G4MHLS]> { let Latency = 1; }
def WriteG4MHAtomic : SchedWriteRes<[G4MHLS]> {
  let Latency = 10;
  let ReleaseAtCycles = [10];
}
def WriteG4MHBr     : SchedWriteRes<[G4MHInt1]> { let Latency = 1; }

// FPU units (SW UM Appendix A Table A.2)
def WriteG4MHFPU    : SchedWriteRes<[G4MHFPU]> { let Latency = 4; }
def WriteG4MHFPUCmp : SchedWriteRes<[G4MHFPU]> { let Latency = 1; }
def WriteG4MHTRFSR  : SchedWriteRes<[G4MHFPU]> { let Latency = 5; }
def WriteG4MHFDivS  : SchedWriteRes<[G4MHFPU]> {
  let Latency = 11;
  let ReleaseAtCycles = [8];
}
def WriteG4MHFSqrtS : SchedWriteRes<[G4MHFPU]> {
  let Latency = 17;
  let ReleaseAtCycles = [14];
}
def WriteG4MHFPMulD : SchedWriteRes<[G4MHFPU]> {
  let Latency = 7;
  let ReleaseAtCycles = [4];
}
def WriteG4MHFDivD  : SchedWriteRes<[G4MHFPU]> {
  let Latency = 19;
  let ReleaseAtCycles = [16];
}
def WriteG4MHFSqrtD : SchedWriteRes<[G4MHFPU]> {
  let Latency = 33;
  let ReleaseAtCycles = [30];
}

// FXU 128-bit FP-SIMD units (SW UM Appendix A pp. 507-508)
def WriteG4MHFXU1 : SchedWriteRes<[G4MHFPU]> { let Latency = 1; }
def WriteG4MHFXU5 : SchedWriteRes<[G4MHFPU]> {
  let Latency = 5;
  let ReleaseAtCycles = [2];
}
def WriteG4MHFXULd : SchedWriteRes<[G4MHLS]>  { let Latency = 4; }
def WriteG4MHFXUSt : SchedWriteRes<[G4MHLS]>  { let Latency = 1; }
def WriteG4MHFXUDiv : SchedWriteRes<[G4MHFPU]> {
  let Latency = 19;
  let ReleaseAtCycles = [16];
}
def WriteG4MHFXUSqrt : SchedWriteRes<[G4MHFPU]> {
  let Latency = 31;
  let ReleaseAtCycles = [28];
}
def WriteG4MHFXURsqrt : SchedWriteRes<[G4MHFPU]> {
  let Latency = 45;
  let ReleaseAtCycles = [42];
}

def : InstRW<[WriteG4MHALU], (instregex
  "^NOP16$", "^MOV16_rr$", "^MOV16_ri$", "^MOV48_ri$", "^MOV48_sym$",
  "^MOVHI32_ri$", "^MOVEA32_ri$",
  "^ADD16_rr$", "^ADD16_ri$", "^ADDI32_ri$", "^SUB16_rr$", "^SUBR16_rr$",
  "^SATADD16_rr$", "^SATADD16_ri$", "^SATADD32_rrr$",
  "^SATSUB16_rr$", "^SATSUB32_rrr$",
  "^AND16_rr$", "^OR16_rr$", "^XOR16_rr$", "^NOT16_rr$",
  "^ANDI32_ri$", "^ORI32_ri$", "^XORI32_ri$",
  "^CMP16_rr$", "^CMP16_ri$", "^TST16_rr$", "^SETF32$",
  "^CMOV32_rrr$", "^CMOV32_rir$", "^CMOV64_PSEUDO$",
  "^ADF32_rrr$", "^SBF32_rrr$",
  "^SHL16_ri$", "^SHR16_ri$", "^SAR16_ri$",
  "^SHL32_rr$", "^SHR32_rr$", "^SAR32_rr$",
  "^SHL32_rrr$", "^SHR32_rrr$", "^SAR32_rrr$",
  "^ROTL32_ri$", "^ROTL32_rr$", "^BINS32$",
  "^ZXB16$", "^SXB16$", "^ZXH16$", "^SXH16$",
  "^BSW32_r$", "^BSH32_r$", "^HSW32_r$", "^HSH32_r$",
  "^SCH0R32_r$", "^SCH1R32_r$", "^SCH0L32_r$", "^SCH1L32_r$",
  "^CLL$", "^SYNCM$", "^SYNCP$", "^SYNCI$", "^SYNCE$",
  "^DI$", "^EI$", "^TRAP32$", "^FETRAP16$", "^SYSCALL32$",
  "^RIE16$", "^HALT$", "^SNOOZE$", "^LDSR$", "^STSR$",
  "^CACHE$", "^PREF$", "^RESBANK$", "^HVTRAP$"
)>;

def : InstRW<[WriteG4MHMul], (instrs MUL32_rr, MUL32_rrr, MULU32_rrr, MAC32, MACU32)>;
def : InstRW<[WriteG4MHDiv], (instrs DIV32_rr, DIVU32_rr)>;
def : InstRW<[WriteG4MHDivQ], (instrs DIVQ32_rr, DIVQU32_rr)>;

def : InstRW<[WriteG4MHLoad], (instregex
  "^SLD16_", "^LD32_", "^LD48_dw$", "^DISPOSE32",
  "^POPSP$", "^LDM_MP$", "^LDM_GSR$", "^TST1_"
)>;

def : InstRW<[WriteG4MHStore], (instregex
  "^SST16_", "^ST32_", "^ST48_dw$", "^PREPARE32$",
  "^PUSHSP$", "^STM_MP$", "^STM_GSR$"
)>;

def : InstRW<[WriteG4MHAtomic], (instrs
  LDL_W, LDL_BU, LDL_HU, STC_W, STC_B, STC_H,
  SET1_imm, NOT1_imm, CLR1_imm, SET1_reg, NOT1_reg, CLR1_reg, CAXI
)>;

def : InstRW<[WriteG4MHBr], (instrs
  JMP_r, RET_LP,
  BV16, BLTU16, BEQ16, BNH16, BN16, BR16, BLT16, BLE16,
  BNV16, BGEU16, BNE16, BH16, BP16, BSA16, BGE16, BGT16,
  BV32, BLTU32, BEQ32, BNH32, BN32, BLT32, BLE32,
  BNV32, BGEU32, BNE32, BH32, BP32, BSA32, BGE32, BGT32,
  JR32, JARL32_call, JARL32_r, EIRET, FERET, CALLT16, CTRET32
)>;

def : InstRW<[WriteG4MHFPU], (instrs
  ADDF32_rr, SUBF32_rr, MULF32_rr, MINF_S32_rr, MAXF_S32_rr,
  FMAF_S32_rrr, FMSF_S32_rrr, FNMAF_S32_rrr, FNMSF_S32_rrr,
  ABSF_S32_r, NEGF_S32_r, CMOVF_S32,
  TRNCF_SW32_r, CVTF_WS32_r, TRNCF_SUW32_r, CVTF_UWS32_r,
  ADDF_D32_rr, SUBF_D32_rr, MINF_D32_rr, MAXF_D32_rr,
  ABSF_D32_r, NEGF_D32_r, CMOVF_D32,
  CVTF_SD32_r, CVTF_DS32_r, CVTF_WD32_r, CVTF_UWD32_r,
  TRNCF_DW32_r, TRNCF_DUW32_r, CVTF_LD32_r, CVTF_ULD32_r,
  TRNCF_DL32_r, TRNCF_DUL32_r
)>;

def : InstRW<[WriteG4MHFPUCmp], (instrs CMPF_S32, CMPF_D32)>;
def : InstRW<[WriteG4MHTRFSR], (instrs TRFSR32)>;
def : InstRW<[WriteG4MHFDivS], (instrs DIVF32_rr)>;
def : InstRW<[WriteG4MHFSqrtS], (instrs SQRTF_S32_r)>;
def : InstRW<[WriteG4MHFPMulD], (instrs MULF_D32_rr)>;
def : InstRW<[WriteG4MHFDivD], (instrs DIVF_D32_rr)>;
def : InstRW<[WriteG4MHFSqrtD], (instrs SQRTF_D32_r)>;

def : InstRW<[WriteG4MHFXU1], (instrs
  ABSF_S4, NEGF_S4, MOVV_W4, CMOVF_W4, SHFLV_W4, FLPV_S4, TRFSRV_W4
)>;
def : InstRW<[WriteG4MHFXU5], (instrs
  ADDF_S4, SUBF_S4, MULF_S4, MAXF_S4, MINF_S4,
  ADDRF_S4, SUBRF_S4, MULRF_S4, MAXRF_S4, MINRF_S4,
  ADDSUBF_S4, SUBADDF_S4, ADDSUBXF_S4, SUBADDXF_S4,
  ADDSUBNF_S4, SUBADDNF_S4, ADDSUBNXF_S4, SUBADDNXF_S4,
  ADDXF_S4, SUBXF_S4, MULXF_S4,
  FMAF_S4, FMSF_S4, FNMAF_S4, FNMSF_S4,
  CMPF_S4,
  ROUNDF_SW4, ROUNDF_SUW4, TRNCF_SW4, TRNCF_SUW4,
  CEILF_SW4, CEILF_SUW4, FLOORF_SW4, FLOORF_SUW4,
  CVTF_SW4, CVTF_SUW4, CVTF_WS4, CVTF_UWS4, CVTF_HS4, CVTF_SH4
)>;
def : InstRW<[WriteG4MHFXULd], (instrs LDV_QW, LDV_DW, LDV_DW_LANE, LDV_W, LDV_W_LANE, LDVZ_H4)>;
def : InstRW<[WriteG4MHFXUSt], (instrs STV_QW, STV_DW, STV_W, STVZ_H4)>;
def : InstRW<[WriteG4MHFXUDiv], (instrs DIVF_S4, RECIPF_S4)>;
def : InstRW<[WriteG4MHFXUSqrt], (instrs SQRTF_S4)>;
def : InstRW<[WriteG4MHFXURsqrt], (instrs RSQRTF_S4)>;

} // SchedModel = RH850G4MHModel

//===----------------------------------------------------------------------===//
// Renesas RH850/G3M & G3KH In-Order Pipeline Scheduling Model
//===----------------------------------------------------------------------===//

def RH850G3MModel : SchedMachineModel {
  let IssueWidth = 1;
  let MicroOpBufferSize = 0;
  let LoopMicroOpBufferSize = 0;
  let LoadLatency = 3;
  let MispredictPenalty = 4;
  let PostRAScheduler = 1;
  let CompleteModel = 0;
}

let SchedModel = RH850G3MModel in {

def G3MInt : ProcResource<1>;
def G3MLS  : ProcResource<1>;
def G3MFPU : ProcResource<1>;

def WriteG3MALU   : SchedWriteRes<[G3MInt]> { let Latency = 1; }
def WriteG3MMul   : SchedWriteRes<[G3MInt]> { let Latency = 3; }
def WriteG3MDivQ  : SchedWriteRes<[G3MInt]> {
  let Latency = 12;
  let ReleaseAtCycles = [12];
}
def WriteG3MDiv   : SchedWriteRes<[G3MInt]> {
  let Latency = 19;
  let ReleaseAtCycles = [19];
}

def WriteG3MLoad   : SchedWriteRes<[G3MLS]> { let Latency = 3; }
def WriteG3MStore  : SchedWriteRes<[G3MLS]> { let Latency = 1; }
def WriteG3MAtomic : SchedWriteRes<[G3MLS]> {
  let Latency = 10;
  let ReleaseAtCycles = [10];
}
def WriteG3MBr     : SchedWriteRes<[G3MInt]> { let Latency = 1; }

def WriteG3MFPU    : SchedWriteRes<[G3MFPU]> { let Latency = 4; }
def WriteG3MFPUCmp : SchedWriteRes<[G3MFPU]> { let Latency = 1; }
def WriteG3MTRFSR  : SchedWriteRes<[G3MFPU]> { let Latency = 5; }
def WriteG3MFDivS  : SchedWriteRes<[G3MFPU]> {
  let Latency = 11;
  let ReleaseAtCycles = [8];
}
def WriteG3MFSqrtS : SchedWriteRes<[G3MFPU]> {
  let Latency = 17;
  let ReleaseAtCycles = [14];
}
def WriteG3MFPMulD : SchedWriteRes<[G3MFPU]> {
  let Latency = 7;
  let ReleaseAtCycles = [4];
}
def WriteG3MFDivD  : SchedWriteRes<[G3MFPU]> {
  let Latency = 19;
  let ReleaseAtCycles = [16];
}
def WriteG3MFSqrtD : SchedWriteRes<[G3MFPU]> {
  let Latency = 33;
  let ReleaseAtCycles = [30];
}

def : InstRW<[WriteG3MALU], (instregex
  "^NOP16$", "^MOV16_rr$", "^MOV16_ri$", "^MOV48_ri$", "^MOV48_sym$",
  "^MOVHI32_ri$", "^MOVEA32_ri$",
  "^ADD16_rr$", "^ADD16_ri$", "^ADDI32_ri$", "^SUB16_rr$", "^SUBR16_rr$",
  "^SATADD16_rr$", "^SATADD16_ri$", "^SATADD32_rrr$",
  "^SATSUB16_rr$", "^SATSUB32_rrr$",
  "^AND16_rr$", "^OR16_rr$", "^XOR16_rr$", "^NOT16_rr$",
  "^ANDI32_ri$", "^ORI32_ri$", "^XORI32_ri$",
  "^CMP16_rr$", "^CMP16_ri$", "^TST16_rr$", "^SETF32$",
  "^CMOV32_rrr$", "^CMOV32_rir$", "^CMOV64_PSEUDO$",
  "^ADF32_rrr$", "^SBF32_rrr$",
  "^SHL16_ri$", "^SHR16_ri$", "^SAR16_ri$",
  "^SHL32_rr$", "^SHR32_rr$", "^SAR32_rr$",
  "^SHL32_rrr$", "^SHR32_rrr$", "^SAR32_rrr$",
  "^ROTL32_ri$", "^ROTL32_rr$", "^BINS32$",
  "^ZXB16$", "^SXB16$", "^ZXH16$", "^SXH16$",
  "^BSW32_r$", "^BSH32_r$", "^HSW32_r$", "^HSH32_r$",
  "^SCH0R32_r$", "^SCH1R32_r$", "^SCH0L32_r$", "^SCH1L32_r$",
  "^CLL$", "^SYNCM$", "^SYNCP$", "^SYNCI$", "^SYNCE$",
  "^DI$", "^EI$", "^TRAP32$", "^FETRAP16$", "^SYSCALL32$",
  "^RIE16$", "^HALT$", "^SNOOZE$", "^LDSR$", "^STSR$",
  "^CACHE$", "^PREF$", "^RESBANK$"
)>;

def : InstRW<[WriteG3MMul], (instrs MUL32_rr, MUL32_rrr, MULU32_rrr, MAC32, MACU32)>;
def : InstRW<[WriteG3MDiv], (instrs DIV32_rr, DIVU32_rr)>;
def : InstRW<[WriteG3MDivQ], (instrs DIVQ32_rr, DIVQU32_rr)>;

def : InstRW<[WriteG3MLoad], (instregex
  "^SLD16_", "^LD32_", "^LD48_dw$", "^DISPOSE32",
  "^POPSP$", "^LDM_MP$", "^LDM_GSR$", "^TST1_"
)>;

def : InstRW<[WriteG3MStore], (instregex
  "^SST16_", "^ST32_", "^ST48_dw$", "^PREPARE32$",
  "^PUSHSP$", "^STM_MP$", "^STM_GSR$"
)>;

def : InstRW<[WriteG3MAtomic], (instrs
  LDL_W, LDL_BU, LDL_HU, STC_W, STC_B, STC_H,
  SET1_imm, NOT1_imm, CLR1_imm, SET1_reg, NOT1_reg, CLR1_reg, CAXI
)>;

def : InstRW<[WriteG3MBr], (instrs
  JMP_r, RET_LP,
  BV16, BLTU16, BEQ16, BNH16, BN16, BR16, BLT16, BLE16,
  BNV16, BGEU16, BNE16, BH16, BP16, BSA16, BGE16, BGT16,
  BV32, BLTU32, BEQ32, BNH32, BN32, BLT32, BLE32,
  BNV32, BGEU32, BNE32, BH32, BP32, BSA32, BGE32, BGT32,
  JR32, JARL32_call, JARL32_r, EIRET, FERET, CALLT16, CTRET32
)>;

def : InstRW<[WriteG3MFPU], (instrs
  ADDF32_rr, SUBF32_rr, MULF32_rr, MINF_S32_rr, MAXF_S32_rr,
  FMAF_S32_rrr, FMSF_S32_rrr, FNMAF_S32_rrr, FNMSF_S32_rrr,
  ABSF_S32_r, NEGF_S32_r, CMOVF_S32,
  TRNCF_SW32_r, CVTF_WS32_r, TRNCF_SUW32_r, CVTF_UWS32_r,
  ADDF_D32_rr, SUBF_D32_rr, MINF_D32_rr, MAXF_D32_rr,
  ABSF_D32_r, NEGF_D32_r, CMOVF_D32,
  CVTF_SD32_r, CVTF_DS32_r, CVTF_WD32_r, CVTF_UWD32_r,
  TRNCF_DW32_r, TRNCF_DUW32_r, CVTF_LD32_r, CVTF_ULD32_r,
  TRNCF_DL32_r, TRNCF_DUL32_r
)>;

def : InstRW<[WriteG3MFPUCmp], (instrs CMPF_S32, CMPF_D32)>;
def : InstRW<[WriteG3MTRFSR], (instrs TRFSR32)>;
def : InstRW<[WriteG3MFDivS], (instrs DIVF32_rr)>;
def : InstRW<[WriteG3MFSqrtS], (instrs SQRTF_S32_r)>;
def : InstRW<[WriteG3MFPMulD], (instrs MULF_D32_rr)>;
def : InstRW<[WriteG3MFDivD], (instrs DIVF_D32_rr)>;
def : InstRW<[WriteG3MFSqrtD], (instrs SQRTF_D32_r)>;

} // SchedModel = RH850G3MModel
