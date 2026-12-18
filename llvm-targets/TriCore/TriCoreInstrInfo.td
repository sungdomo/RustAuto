//===-- TriCoreInstrInfo.td - TriCore Instructions ---------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "TriCoreInstrFormats.td"

defm : RemapAllTargetPseudoPointerOperands<AddrRegs>;

def simm4  : Operand<i32>;
def simm10 : Operand<i32>;
def brtarget24 : Operand<OtherVT>;

//===----------------------------------------------------------------------===//
// 16-bit Core Instructions
//===----------------------------------------------------------------------===//

// 16-bit NOP (SYS format: op1 = 0x00, op2 = 0x00)
def NOP16 : InstTC16<(outs), (ins), "nop", []> {
  let Inst{15-0} = 0x0000;
  let hasSideEffects = 0;
}

// 16-bit RET (SYS format: op1 = 0x00, op2 = 0x90 -> LE 0x9000)
def RET16 : InstTC16<(outs), (ins), "ret", []> {
  let Inst{15-0} = 0x9000;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

// 16-bit MOV d[a], const4 (SRC format: op1 = 0x82)
def MOV16_ri : InstTC16<(outs DataRegs:$rd), (ins simm4:$imm4),
                        "mov $rd, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Inst{7-0}   = 0x82;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
}

//===----------------------------------------------------------------------===//
// 32-bit Core Arithmetic, Memory, Barriers & Calls
//===----------------------------------------------------------------------===//

// TODO(ISA-ref): Lock exact TC1.6.2/TC1.8 Volume 2 op2 bitfields in Phase 1.
def ADD32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "add $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (add DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B; // RR primary opcode
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{27-20} = 0x00; // TODO(ISA-ref): ADD op2
  let Inst{31-28} = rd;
  let Inst{19-16} = 0x0;
}

def SUB32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "sub $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (sub DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{27-20} = 0x08; // TODO(ISA-ref): SUB op2
  let Inst{31-28} = rd;
  let Inst{19-16} = 0x0;
}

def LD32_w : InstTC32<(outs DataRegs:$rd), (ins AddrRegs:$rs1, simm10:$off),
                      "ld.w $rd, [$rs1]$off", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<10> off;
  let Inst{7-0}   = 0x19; // TODO(ISA-ref): BO ld.w opcode
  let Inst{11-8}  = rs1;
  let Inst{21-12} = off;
  let Inst{27-22} = 0x00;
  let Inst{31-28} = rd;
  let mayLoad = 1;
}

def ST32_w : InstTC32<(outs), (ins AddrRegs:$rs1, simm10:$off, DataRegs:$rs2),
                      "st.w [$rs1]$off, $rs2", []> {
  bits<4>  rs1;
  bits<10> off;
  bits<4>  rs2;
  let Inst{7-0}   = 0x59; // TODO(ISA-ref): BO st.w opcode
  let Inst{11-8}  = rs1;
  let Inst{21-12} = off;
  let Inst{27-22} = 0x00;
  let Inst{31-28} = rs2;
  let mayStore = 1;
}

def DSYNC : InstTC32<(outs), (ins), "dsync", []> {
  let Inst{7-0}  = 0x0D; // TODO(ISA-ref): SYS dsync encoding
  let Inst{31-8} = 0x000012;
  let hasSideEffects = 1;
}

def ISYNC : InstTC32<(outs), (ins), "isync", []> {
  let Inst{7-0}  = 0x0D; // TODO(ISA-ref): SYS isync encoding
  let Inst{31-8} = 0x000013;
  let hasSideEffects = 1;
}

def CALL32 : InstTC32<(outs), (ins brtarget24:$disp), "call $disp", []> {
  bits<24> disp;
  let Inst{7-0}  = 0x6D; // B-format call
  let Inst{31-8} = disp;
  let isCall = 1;
}
