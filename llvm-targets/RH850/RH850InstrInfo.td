//===-- RH850InstrInfo.td - RH850 Instructions -------------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "RH850InstrFormats.td"

defm : RemapAllTargetPseudoPointerOperands<GPR>;

def RH850RetGlue : SDNode<"RH850ISD::RET_GLUE", SDTNone,
                          [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def simm16 : Operand<i32>;
def simm22 : Operand<i32>;
def simm32 : Operand<i32>;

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
  let Inst{10-5}  = 0b000000; // Format I MOV opcode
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
  let Inst{10-5}  = 0b001110; // Format I ADD opcode
  let Inst{4-0}   = reg1;
}

def SUB16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "sub $reg1, $reg2",
                        [(set GPR:$reg2, (sub GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001101; // Format I SUB opcode
  let Inst{4-0}   = reg1;
}

def AND16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "and $reg1, $reg2",
                        [(set GPR:$reg2, (and GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001010; // Format I AND opcode
  let Inst{4-0}   = reg1;
}

def OR16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                       "or $reg1, $reg2",
                       [(set GPR:$reg2, (or GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001000; // Format I OR opcode
  let Inst{4-0}   = reg1;
}

def XOR16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "xor $reg1, $reg2",
                        [(set GPR:$reg2, (xor GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001001; // Format I XOR opcode
  let Inst{4-0}   = reg1;
}

def JMP_r : InstRH16<(outs), (ins GPR:$reg1), "jmp [$reg1]", []> {
  bits<5> reg1;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b000011; // Format I JMP [reg1]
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
  let Inst{4-0}   = 31; // r31 (lp)
}

//===----------------------------------------------------------------------===//
// 32-bit Core Instructions, Atomics & Barriers
//===----------------------------------------------------------------------===//

// TODO(ISA-ref): Lock exact RH850 ISA manual bit encodings in Phase 1.
def JARL32 : InstRH32<(outs), (ins simm22:$disp, GPR:$reg2),
                      "jarl $disp, $reg2", []> {
  bits<22> disp;
  bits<5>  reg2;
  let Inst{31-16} = disp{15-0};
  let Inst{15-11} = reg2;
  let Inst{10-6}  = 0b11110; // Format V JARL
  let Inst{5-0}   = disp{21-16};
  let isCall = 1;
}

def LD32_w : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$disp),
                      "ld.w $disp[$reg1], $reg2", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111001; // TODO(ISA-ref): Format VII LD.W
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
  let Inst{10-5}  = 0b111011; // TODO(ISA-ref): Format VII ST.W
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

def LDL_W : InstRH32<(outs GPR:$reg3), (ins GPR:$reg1),
                     "ldl.w [$reg1], $reg3", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101111000; // TODO(ISA-ref): Extended Format X LDL.W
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
  let Inst{26-16} = 0b01101111010; // TODO(ISA-ref): Extended Format X STC.W
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

def SYNCM : InstRH32<(outs), (ins), "syncm", []> {
  let Inst{31-16} = 0x0000;
  let Inst{15-0}  = 0x07E0; // TODO(ISA-ref): SYNCM encoding
  let hasSideEffects = 1;
}

def SYNCP : InstRH32<(outs), (ins), "syncp", []> {
  let Inst{31-16} = 0x0000;
  let Inst{15-0}  = 0x07E1; // TODO(ISA-ref): SYNCP encoding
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
  let Inst{10-5}  = 0b110001; // Format VI 48-bit MOV imm32
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}
