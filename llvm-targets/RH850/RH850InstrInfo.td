//===-- RH850InstrInfo.td - RH850 Instructions -------------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "RH850InstrFormats.td"

defm : RemapAllTargetPseudoPointerOperands<GPR>;

def RH850RetGlue : SDNode<"RH850ISD::RET_GLUE", SDTNone,
                          [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def SDT_RH850Call : SDTypeProfile<0, -1, [SDTCisVT<0, i32>]>;
def RH850Call : SDNode<"RH850ISD::CALL", SDT_RH850Call,
                       [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue,
                        SDNPVariadic]>;

def SDT_RH850CallSeqStart : SDCallSeqStart<[SDTCisVT<0, i32>,
                                            SDTCisVT<1, i32>]>;
def SDT_RH850CallSeqEnd   : SDCallSeqEnd<[SDTCisVT<0, i32>,
                                          SDTCisVT<1, i32>]>;
def callseq_start : SDNode<"ISD::CALLSEQ_START", SDT_RH850CallSeqStart,
                           [SDNPHasChain, SDNPOutGlue]>;
def callseq_end   : SDNode<"ISD::CALLSEQ_END", SDT_RH850CallSeqEnd,
                           [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue]>;

def simm4  : Operand<i32>;
def simm16 : Operand<i32>;
def simm32 : Operand<i32>;

def brtarget9 : Operand<OtherVT> {
  let EncoderMethod = "getBranch9TargetOpValue";
}
def brtarget22 : Operand<OtherVT> {
  let EncoderMethod = "getBranch22TargetOpValue";
}
def calltarget22 : Operand<i32> {
  let EncoderMethod = "getBranch22TargetOpValue";
}

def simm16_imm : ImmLeaf<i32, [{ return isInt<16>(Imm); }]>;

//===----------------------------------------------------------------------===//
// Pseudo Instructions
//===----------------------------------------------------------------------===//

let Defs = [R3], Uses = [R3], isPseudo = 1 in {
def ADJCALLSTACKDOWN : InstRH16<(outs), (ins simm16:$amt1, simm16:$amt2),
                                "-- ADJCALLSTACKDOWN $amt1, $amt2",
                                [(callseq_start timm:$amt1, timm:$amt2)]> {
  let Inst{15-0} = 0;
}
def ADJCALLSTACKUP : InstRH16<(outs), (ins simm16:$amt1, simm16:$amt2),
                              "-- ADJCALLSTACKUP $amt1, $amt2",
                              [(callseq_end timm:$amt1, timm:$amt2)]> {
  let Inst{15-0} = 0;
}
}

//===----------------------------------------------------------------------===//
// 16-bit Core Instructions
//===----------------------------------------------------------------------===//

def NOP16 : InstRH16<(outs), (ins), "nop", []> {
  let Inst{15-0} = 0x0000;
  let hasSideEffects = 0;
}

def MOV16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg1),
                        "mov $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b000000;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
}

def ADD16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "add $reg1, $reg2",
                        [(set GPR:$reg2, (add GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001110;
  let Inst{4-0}   = reg1;
}

def SUB16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "sub $reg1, $reg2",
                        [(set GPR:$reg2, (sub GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001101;
  let Inst{4-0}   = reg1;
}

def AND16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "and $reg1, $reg2",
                        [(set GPR:$reg2, (and GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001010;
  let Inst{4-0}   = reg1;
}

def OR16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                       "or $reg1, $reg2",
                       [(set GPR:$reg2, (or GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001000;
  let Inst{4-0}   = reg1;
}

def XOR16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "xor $reg1, $reg2",
                        [(set GPR:$reg2, (xor GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001001;
  let Inst{4-0}   = reg1;
}

def CMP16_rr : InstRH16<(outs), (ins GPR:$lhs, GPR:$rhs),
                        "cmp $rhs, $lhs", []> {
  bits<5> lhs;
  bits<5> rhs;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b001111;
  let Inst{4-0}   = rhs;
  let isCompare = 1;
}

def SETF16 : InstRH16<(outs GPR:$reg2), (ins simm4:$cc),
                      "setf $cc, $reg2", []> {
  bits<5> reg2;
  bits<4> cc;
  let Inst{15-11} = reg2;
  let Inst{10-4}  = 0b0000010;
  let Inst{3-0}   = cc;
}

def JMP_r : InstRH16<(outs), (ins GPR:$reg1), "jmp [$reg1]", []> {
  bits<5> reg1;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b000011;
  let Inst{4-0}   = reg1;
  let isBranch = 1;
  let isIndirectBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

let Uses = [R31], isReturn = 1, isTerminator = 1, isBarrier = 1 in
def RET_LP : InstRH16<(outs), (ins), "jmp [r31]", [(RH850RetGlue)]> {
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b000011;
  let Inst{4-0}   = 31;
}

class InstRH_Bcond<bits<4> cc, string mnemonic>
    : InstRH16<(outs), (ins brtarget9:$disp),
               !strconcat(mnemonic, " $disp"), []> {
  bits<9> disp;
  let Inst{15-7} = disp;
  let Inst{6-4}  = 0b101;
  let Inst{3-0}  = cc;
  let isBranch = 1;
  let isTerminator = 1;
}

def BEQ16  : InstRH_Bcond<0x2, "be">;
def BNE16  : InstRH_Bcond<0xA, "bne">;
def BLT16  : InstRH_Bcond<0x1, "blt">;
def BGE16  : InstRH_Bcond<0x9, "bge">;
def BLTU16 : InstRH_Bcond<0xC, "bl">;
def BGEU16 : InstRH_Bcond<0x4, "bnl">;

//===----------------------------------------------------------------------===//
// 32-bit Core Instructions, Atomics & Barriers
//===----------------------------------------------------------------------===//

def ADDI32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$imm16),
                         "addi $imm16, $reg1, $reg2",
                         [(set GPR:$reg2, (add GPR:$reg1, simm16_imm:$imm16))]> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110000;
  let Inst{4-0}   = reg1;
}

def MUL32_rr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                        "mul $reg1, $reg2, $reg3",
                        [(set GPR:$reg3, (mul GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01000100000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHL32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "shl $reg1, $reg2",
                        [(set GPR:$reg2, (shl GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000011000000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHR32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "shr $reg1, $reg2",
                        [(set GPR:$reg2, (srl GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000010000000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SAR32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "sar $reg1, $reg2",
                        [(set GPR:$reg2, (sra GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000010100000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def JR32 : InstRH32<(outs), (ins brtarget22:$disp), "jr $disp", [(br bb:$disp)]> {
  bits<22> disp;
  let Inst{31-16} = disp{15-0};
  let Inst{15-11} = 0b00000;
  let Inst{10-6}  = 0b11110;
  let Inst{5-0}   = disp{21-16};
  let isBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

let Defs = [R31], isCall = 1 in
def JARL32_call : InstRH32<(outs), (ins calltarget22:$disp),
                           "jarl $disp, r31", []> {
  bits<22> disp;
  let Inst{31-16} = disp{15-0};
  let Inst{15-11} = 31; // r31 (lp)
  let Inst{10-6}  = 0b11110;
  let Inst{5-0}   = disp{21-16};
}

def : Pat<(RH850Call tglobaladdr:$disp), (JARL32_call tglobaladdr:$disp)>;
def : Pat<(RH850Call texternalsym:$disp), (JARL32_call texternalsym:$disp)>;

def LD32_w : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$disp),
                      "ld.w $disp[$reg1], $reg2", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111001;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
}

def ST32_w : InstRH32<(outs), (ins GPR:$reg2, GPR:$reg1, simm16:$disp),
                      "st.w $reg2, $disp[$reg1]", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111011;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

def : Pat<(i32 (load GPR:$ptr)), (LD32_w GPR:$ptr, 0)>;
def : Pat<(i32 (load (add GPR:$ptr, simm16_imm:$disp))),
          (LD32_w GPR:$ptr, simm16_imm:$disp)>;

def : Pat<(store (i32 GPR:$val), GPR:$ptr), (ST32_w GPR:$val, GPR:$ptr, 0)>;
def : Pat<(store (i32 GPR:$val), (add GPR:$ptr, simm16_imm:$disp)),
          (ST32_w GPR:$val, GPR:$ptr, simm16_imm:$disp)>;

def LDL_W : InstRH32<(outs GPR:$reg3), (ins GPR:$reg1),
                     "ldl.w [$reg1], $reg3", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101111000;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
}

def STC_W : InstRH32<(outs GPR:$reg3_out), (ins GPR:$reg3, GPR:$reg1),
                     "stc.w $reg3, [$reg1]", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101111010;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

def SYNCM : InstRH32<(outs), (ins), "syncm", []> {
  let Inst{31-16} = 0x0000;
  let Inst{15-0}  = 0x07E0;
  let hasSideEffects = 1;
}

def SYNCP : InstRH32<(outs), (ins), "syncp", []> {
  let Inst{31-16} = 0x0000;
  let Inst{15-0}  = 0x07E1;
  let hasSideEffects = 1;
}

//===----------------------------------------------------------------------===//
// 48-bit Core Instructions
//===----------------------------------------------------------------------===//

def MOV48_ri : InstRH48<(outs GPR:$reg1), (ins simm32:$imm32),
                        "mov $imm32, $reg1",
                        [(set GPR:$reg1, (i32 imm:$imm32))]> {
  bits<5>  reg1;
  bits<32> imm32;
  let Inst{47-16} = imm32;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b110001;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}
