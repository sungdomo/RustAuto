//===-- RH850Schedule.td - RH850 G4MH Dual-Issue Model -----*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//
//
// Renesas RH850/G4MH (U2A/U2B) in-order dual-issue superscalar pipelines:
//   - Int0 / Int1: Dual integer ALU, move, shift, compare, branch-flag pipes
//   - LS: Load/store, prepare/dispose frame, sld.w/sst.w memory pipe
//   - FPU: Single-precision hardware FPU pipeline
//
//===----------------------------------------------------------------------===//

def RH850G4MHModel : SchedMachineModel {
  let IssueWidth = 2;
  let MicroOpBufferSize = 0;
  let LoopMicroOpBufferSize = 0;
  let LoadLatency = 2;
  let MispredictPenalty = 4;
  let CompleteModel = 0;
}

let SchedModel = RH850G4MHModel in {

def G4MHInt0 : ProcResource<1>;
def G4MHInt1 : ProcResource<1>;
def G4MHLS   : ProcResource<1>;
def G4MHFPU  : ProcResource<1>;

def G4MHInt : ProcResGroup<[G4MHInt0, G4MHInt1]>;

def WriteG4MHALU   : SchedWriteRes<[G4MHInt]> { let Latency = 1; }
def WriteG4MHMul   : SchedWriteRes<[G4MHInt0]> { let Latency = 2; }
def WriteG4MHDiv   : SchedWriteRes<[G4MHInt0]> { let Latency = 12; }
def WriteG4MHLoad  : SchedWriteRes<[G4MHLS]>  { let Latency = 2; }
def WriteG4MHStore : SchedWriteRes<[G4MHLS]>  { let Latency = 1; }
def WriteG4MHBr    : SchedWriteRes<[G4MHInt1]> { let Latency = 1; }
def WriteG4MHFPU   : SchedWriteRes<[G4MHFPU]> { let Latency = 3; }
def WriteG4MHFDiv  : SchedWriteRes<[G4MHFPU]> { let Latency = 12; }

def : InstRW<[WriteG4MHALU], (instregex
  "^NOP16$", "^MOV16_rr$", "^MOV16_ri$",
  "^ADD16_rr$", "^ADD16_ri$", "^SUB16_rr$",
  "^AND16_rr$", "^OR16_rr$", "^XOR16_rr$",
  "^CMP16_rr$", "^SETF32$",
  "^ADDI32_ri$", "^SHL32_rr$", "^SHR32_rr$", "^SAR32_rr$",
  "^MOV48_ri$", "^MOV48_sym$",
  "^CLL$", "^SYNCM$", "^SYNCP$", "^SYNCI$", "^SYNCE$",
  "^DI$", "^EI$", "^TRAP32$", "^FETRAP16$", "^SYSCALL32$",
  "^RIE16$", "^HALT$", "^SNOOZE$", "^LDSR$", "^STSR$",
  "^CACHE$", "^PREF$", "^RESBANK$", "^HVTRAP$"
)>;

def : InstRW<[WriteG4MHMul], (instrs MUL32_rr, MUL32_rrr, MULU32_rrr)>;
def : InstRW<[WriteG4MHDiv], (instrs DIVQ32_rr, DIVQU32_rr)>;

def : InstRW<[WriteG4MHLoad], (instregex
  "^SLD16_w$", "^LD32_", "^LDL_W$", "^DISPOSE32",
  "^POPSP$", "^LDM_MP$", "^LDM_GSR$"
)>;

def : InstRW<[WriteG4MHStore], (instregex
  "^SST16_w$", "^ST32_", "^STC_W$", "^PREPARE32$",
  "^PUSHSP$", "^STM_MP$", "^STM_GSR$"
)>;

def : InstRW<[WriteG4MHBr], (instrs
  JMP_r, RET_LP, BEQ16, BNE16, BLT16, BGE16, BLTU16, BGEU16,
  BEQ32, BNE32, BLT32, BGE32, BLTU32, BGEU32,
  JR32, JARL32_call, JARL32_r, EIRET, FERET
)>;

def : InstRW<[WriteG4MHFPU], (instrs
  ADDF32_rr, SUBF32_rr, MULF32_rr, FMAF_S32_rrr, ABSF_S32_r, NEGF_S32_r,
  TRNCF_SW32_r, CVTF_WS32_r, TRNCF_SUW32_r, CVTF_UWS32_r,
  CMPF_S32, TRFSR32
)>;

def : InstRW<[WriteG4MHFDiv], (instrs DIVF32_rr, SQRTF_S32_r)>;

} // SchedModel = RH850G4MHModel
