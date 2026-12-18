//===-- TriCoreInstrInfo.td - TriCore Instructions ---------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "TriCoreInstrFormats.td"

defm : RemapAllTargetPseudoPointerOperands<AddrRegs>;

def TriCoreRetGlue : SDNode<"TriCoreISD::RET_GLUE", SDTNone,
                            [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def simm4  : Operand<i32>;
def simm16 : Operand<i32>;
def simm10 : Operand<i32>;
def brtarget24 : Operand<OtherVT>;

def simm4_imm  : ImmLeaf<i32, [{ return isInt<4>(Imm); }]>;
def simm16_imm : ImmLeaf<i32, [{ return isInt<16>(Imm); }]>;

//===----------------------------------------------------------------------===//
// 16-bit Core Instructions
//===----------------------------------------------------------------------===//

// 16-bit NOP (SYS format: op1 = 0x00, op2 = 0x00)
def NOP16 : InstTC16<(outs), (ins), "nop", []> {
  let Inst{15-0} = 0x0000;
  let hasSideEffects = 0;
}

// 16-bit RET (SYS format: op1 = 0x00, op2 = 0x90 -> LE 0x9000)
def RET16 : InstTC16<(outs), (ins), "ret", [(TriCoreRetGlue)]> {
  let Inst{15-0} = 0x9000;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

// 16-bit MOV d[a], const4 (SRC format: op1 = 0x82)
// Verified live on qemu-system-tricore tc37x: mov d2, #5 -> LE bytes 82 52.
def MOV16_ri : InstTC16<(outs DataRegs:$rd), (ins simm4:$imm4),
                        "mov $rd, $imm4",
                        [(set DataRegs:$rd, simm4_imm:$imm4)]> {
  bits<4> rd;
  bits<4> imm4;
  let Inst{7-0}   = 0x82;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

// 16-bit MOV d[a], d[b] (SRR format: op1 = 0x02)
def MOV16_rr : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs),
                        "mov $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x02;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
}

// 16-bit MOV.AA a[a], a[b] (SRR format: op1 = 0x40)
def MOV_AA16 : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs),
                        "mov.aa $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x40;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
}

//===----------------------------------------------------------------------===//
// 32-bit Core Arithmetic, Memory, Barriers & Calls
//===----------------------------------------------------------------------===//

// 32-bit MOV d[c], const16 (RLC format: op1 = 0x3B)
let AddedComplexity = -1 in
def MOV32_ri : InstTC32<(outs DataRegs:$rd), (ins simm16:$imm16),
                        "mov $rd, $imm16",
                        [(set DataRegs:$rd, simm16_imm:$imm16)]> {
  bits<4>  rd;
  bits<16> imm16;
  let Inst{7-0}   = 0x3B;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = imm16;
  let Inst{31-28} = rd;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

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
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x00; // ADD op2
  let Inst{31-28} = rd;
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
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x08; // SUB op2
  let Inst{31-28} = rd;
}

def AND32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "and $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (and DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0F; // RR logical primary opcode
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x08;
  let Inst{31-28} = rd;
}

def OR32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "or $rd, $rs1, $rs2",
                       [(set DataRegs:$rd, (or DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0F;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x0A;
  let Inst{31-28} = rd;
}

def XOR32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "xor $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (xor DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0F;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x0C;
  let Inst{31-28} = rd;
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
