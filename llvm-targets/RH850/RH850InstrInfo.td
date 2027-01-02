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
def RH850CallInd : SDNode<"RH850ISD::CALL_IND", SDT_RH850Call,
                          [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue,
                           SDNPVariadic]>;
def RH850TailCall : SDNode<"RH850ISD::TAIL_CALL", SDT_RH850Call,
                           [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;
def RH850TailCallInd : SDNode<"RH850ISD::TAIL_CALL_IND", SDT_RH850Call,
                              [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def HasG4MH : Predicate<"Subtarget->hasG4MH()">,
              AssemblerPredicate<(all_of FeatureG4MH)>;
def HasFPU  : Predicate<"Subtarget->hasFPU()">,
              AssemblerPredicate<(all_of FeatureFPU)>;
def HasSIMD : Predicate<"Subtarget->hasSIMD()">,
              AssemblerPredicate<(all_of FeatureSIMD)>;
def HasHV   : Predicate<"Subtarget->hasHV()">,
              AssemblerPredicate<(all_of FeatureHV)>;
def HasFixedDiv : Predicate<"Subtarget->hasFixedDiv()">;

def SDT_RH850Wrapper : SDTypeProfile<1, 1, [SDTCisVT<0, i32>, SDTCisVT<1, i32>]>;
def RH850Wrapper : SDNode<"RH850ISD::WRAPPER", SDT_RH850Wrapper>;
def RH850Sda     : SDNode<"RH850ISD::SDA", SDT_RH850Wrapper>;

def SDT_RH850CallSeqStart : SDCallSeqStart<[SDTCisVT<0, i32>,
                                            SDTCisVT<1, i32>]>;
def SDT_RH850CallSeqEnd   : SDCallSeqEnd<[SDTCisVT<0, i32>,
                                          SDTCisVT<1, i32>]>;
def callseq_start : SDNode<"ISD::CALLSEQ_START", SDT_RH850CallSeqStart,
                           [SDNPHasChain, SDNPOutGlue]>;
def callseq_end   : SDNode<"ISD::CALLSEQ_END", SDT_RH850CallSeqEnd,
                           [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue]>;

def uimm1  : Operand<i32>;
def uimm2  : Operand<i32>;
def uimm3  : Operand<i32>;
def simm4  : Operand<i32> {
  let DecoderMethod = "decodeSimm4";
}
def simm5  : Operand<i32> {
  let DecoderMethod = "decodeSimm5";
}
def uimm4  : Operand<i32>;
def uimm5  : Operand<i32>;
def uimm6  : Operand<i32>;
def uimm7  : Operand<i32>;
def uimm8  : Operand<i32>;
def uimm12 : Operand<i32>;
def uimm4_ep : Operand<i32>;
def uimm5_h_ep : Operand<i32>;
def uimm7_ep : Operand<i32>;
def uimm8_h_ep : Operand<i32>;
def uimm7_w : Operand<i32>;
def simm16 : Operand<i32> {
  let DecoderMethod = "decodeSimm16";
}
def uimm16 : Operand<i32>;
def simm23 : Operand<i32> {
  let DecoderMethod = "decodeSimm23";
}
def simm32 : Operand<i32> {
  let DecoderMethod = "decodeSimm32";
}

def cond4 : Operand<i32> {
  let PrintMethod = "printCondCode";
}

def reglist12 : Operand<i32> {
  let PrintMethod = "printRegList";
}

def fcond4 : Operand<i32> {
  let PrintMethod = "printFloatCond";
}

def brtarget9 : Operand<OtherVT> {
  let EncoderMethod = "getBranch9TargetOpValue";
  let DecoderMethod = "decodeBrTarget9";
}
def brtarget17 : Operand<OtherVT> {
  let EncoderMethod = "getBranch17TargetOpValue";
  let DecoderMethod = "decodeBrTarget17";
}
def brtarget22 : Operand<OtherVT> {
  let EncoderMethod = "getBranch22TargetOpValue";
  let DecoderMethod = "decodeBrTarget22";
}
def loop16 : Operand<OtherVT> {
  let EncoderMethod = "getLoop16TargetOpValue";
  let DecoderMethod = "decodeLoop16";
}
def calltarget22 : Operand<i32> {
  let EncoderMethod = "getBranch22TargetOpValue";
  let DecoderMethod = "decodeBrTarget22";
}
def sym32 : Operand<i32> {
  let EncoderMethod = "getImm32OpValue";
}
def sda16 : Operand<i32> {
  let EncoderMethod = "getSda16OpValue";
}
def sda15_16 : Operand<i32> {
  let EncoderMethod = "getSda15_16OpValue";
}
def sda16_split : Operand<i32> {
  let EncoderMethod = "getSda16SplitOpValue";
}

def simm5_imm       : ImmLeaf<i32, [{ return isInt<5>(Imm); }]>;
def uimm5_imm       : ImmLeaf<i32, [{ return isUInt<5>(Imm); }]>;
def uimm3_timm      : TImmLeaf<i32, [{ return isUInt<3>(Imm); }]>;
def uimm5_timm      : TImmLeaf<i32, [{ return isUInt<5>(Imm); }]>;
def simm16_imm      : ImmLeaf<i32, [{ return isInt<16>(Imm); }]>;
def uimm16_imm      : ImmLeaf<i32, [{ return isUInt<16>(Imm); }]>;
def simm16_even_imm : ImmLeaf<i32, [{ return isInt<16>(Imm) && ((Imm & 1) == 0); }]>;
def simm23_word_imm : ImmLeaf<i32, [{ return isInt<23>(Imm) && ((Imm & 3) == 0); }]>;
def hi16_imm        : ImmLeaf<i32, [{ return (Imm & 0xFFFF) == 0 && Imm != 0; }]>;

def HI16_XFORM : SDNodeXForm<imm, [{
  return CurDAG->getTargetConstant((N->getZExtValue() >> 16) & 0xFFFF,
                                   SDLoc(N), MVT::i32);
}]>;

def OptForSize : Predicate<"CurDAG->shouldOptForSize()">;

def sda_addr      : ComplexPattern<i32, 1, "SelectSdaAddr", [RH850Sda, add], []>;
def sda_addr_even : ComplexPattern<i32, 1, "SelectSdaAddrEven", [RH850Sda, add], []>;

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
  let hasSideEffects = 1;
}

def MOV16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg1),
                        "mov $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b000000;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

let AddedComplexity = 2 in
def MOV16_ri : InstRH16<(outs GPR:$reg2), (ins simm5:$imm5),
                        "mov $imm5, $reg2",
                        [(set GPR:$reg2, simm5_imm:$imm5)]> {
  bits<5> reg2;
  bits<5> imm5;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010000;
  let Inst{4-0}   = imm5;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

let Predicates = [OptForSize], AddedComplexity = 2, Defs = [PSW] in
def ADD16_ri : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, simm5:$imm5),
                        "add $imm5, $reg2",
                        [(set GPR:$reg2, (add GPR:$reg2_in, simm5_imm:$imm5))]> {
  bits<5> reg2;
  bits<5> imm5;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010010;
  let Inst{4-0}   = imm5;
}

let Uses = [R30], mayLoad = 1, hasSideEffects = 0 in
def SLD16_w : InstRH16<(outs GPR:$reg2), (ins uimm7_w:$disp),
                       "sld.w $disp[ep], $reg2", []> {
  bits<5> reg2;
  bits<8> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b1010;
  let Inst{6-1}   = disp{7-2};
  let Inst{0}     = 0;
}

let Uses = [R30], mayStore = 1, hasSideEffects = 0 in
def SST16_w : InstRH16<(outs), (ins GPR:$reg2, uimm7_w:$disp),
                       "sst.w $reg2, $disp[ep]", []> {
  bits<5> reg2;
  bits<8> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b1010;
  let Inst{6-1}   = disp{7-2};
  let Inst{0}     = 1;
}

let Uses = [R30], mayLoad = 1, hasSideEffects = 0 in {
def SLD16_b : InstRH16<(outs GPR:$reg2), (ins uimm7_ep:$disp),
                       "sld.b $disp[ep], $reg2", []> {
  bits<5> reg2;
  bits<7> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b0110;
  let Inst{6-0}   = disp;
}

def SLD16_bu : InstRH16<(outs GPR:$reg2), (ins uimm4_ep:$disp),
                        "sld.bu $disp[ep], $reg2", []> {
  bits<5> reg2;
  bits<4> disp;
  let Inst{15-11} = reg2;
  let Inst{10-4}  = 0b0000110;
  let Inst{3-0}   = disp;
}

def SLD16_h : InstRH16<(outs GPR:$reg2), (ins uimm8_h_ep:$disp),
                       "sld.h $disp[ep], $reg2", []> {
  bits<5> reg2;
  bits<8> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b1000;
  let Inst{6-0}   = disp{7-1};
}

def SLD16_hu : InstRH16<(outs GPR:$reg2), (ins uimm5_h_ep:$disp),
                        "sld.hu $disp[ep], $reg2", []> {
  bits<5> reg2;
  bits<5> disp;
  let Inst{15-11} = reg2;
  let Inst{10-4}  = 0b0000111;
  let Inst{3-0}   = disp{4-1};
}
} // Uses = [R30], mayLoad = 1

let Uses = [R30], mayStore = 1, hasSideEffects = 0 in {
def SST16_b : InstRH16<(outs), (ins GPR:$reg2, uimm7_ep:$disp),
                       "sst.b $reg2, $disp[ep]", []> {
  bits<5> reg2;
  bits<7> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b0111;
  let Inst{6-0}   = disp;
}

def SST16_h : InstRH16<(outs), (ins GPR:$reg2, uimm8_h_ep:$disp),
                       "sst.h $reg2, $disp[ep]", []> {
  bits<5> reg2;
  bits<8> disp;
  let Inst{15-11} = reg2;
  let Inst{10-7}  = 0b1001;
  let Inst{6-0}   = disp{7-1};
}
} // Uses = [R30], mayStore = 1

let Defs = [PSW] in {
def ADD16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "add $reg1, $reg2",
                        [(set GPR:$reg2, (add GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let isCommutable = 1;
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
  let isCommutable = 1;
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
  let isCommutable = 1;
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
  let isCommutable = 1;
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
  let isCommutable = 1;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001001;
  let Inst{4-0}   = reg1;
}

let hasSideEffects = 0 in {
def CMP16_rr : InstRH16<(outs), (ins GPR:$lhs, GPR:$rhs),
                        "cmp $rhs, $lhs", []> {
  bits<5> lhs;
  bits<5> rhs;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b001111;
  let Inst{4-0}   = rhs;
  let isCompare = 1;
}

def CMP16_ri : InstRH16<(outs), (ins GPR:$lhs, simm5:$imm5),
                        "cmp $imm5, $lhs", []> {
  bits<5> lhs;
  bits<5> imm5;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b010011;
  let Inst{4-0}   = imm5;
  let isCompare = 1;
}

def TST16_rr : InstRH16<(outs), (ins GPR:$lhs, GPR:$rhs),
                        "tst $rhs, $lhs", []> {
  bits<5> lhs;
  bits<5> rhs;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b001011;
  let Inst{4-0}   = rhs;
  let isCompare = 1;
}

def NOT16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg1),
                        "not $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b000001;
  let Inst{4-0}   = reg1;
}

def SUBR16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                         "subr $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let isCommutable = 1;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b001100;
  let Inst{4-0}   = reg1;
}
} // hasSideEffects = 0

let AddedComplexity = 2 in {
def SHL16_ri : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, uimm5:$imm5),
                        "shl $imm5, $reg2",
                        [(set GPR:$reg2, (shl GPR:$reg2_in, uimm5_imm:$imm5))]> {
  bits<5> reg2;
  bits<5> imm5;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010110;
  let Inst{4-0}   = imm5;
}

def SHR16_ri : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, uimm5:$imm5),
                        "shr $imm5, $reg2",
                        [(set GPR:$reg2, (srl GPR:$reg2_in, uimm5_imm:$imm5))]> {
  bits<5> reg2;
  bits<5> imm5;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010100;
  let Inst{4-0}   = imm5;
}

def SAR16_ri : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, uimm5:$imm5),
                        "sar $imm5, $reg2",
                        [(set GPR:$reg2, (sra GPR:$reg2_in, uimm5_imm:$imm5))]> {
  bits<5> reg2;
  bits<5> imm5;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010101;
  let Inst{4-0}   = imm5;
}
} // AddedComplexity = 2

def SATADD16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                           "satadd $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let isCommutable = 1;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b000110;
  let Inst{4-0}   = reg1;
}

def SATADD16_ri : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, simm5:$imm5),
                           "satadd $imm5, $reg2", []> {
  bits<5> reg2;
  bits<5> imm5;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b010001;
  let Inst{4-0}   = imm5;
}

def SATSUB16_rr : InstRH16<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                           "satsub $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b000101;
  let Inst{4-0}   = reg1;
}
} // Defs = [PSW]

let AddedComplexity = 3 in
def : Pat<(xor GPR:$reg1, -1), (NOT16_rr GPR:$reg1)>;
def : Pat<(sub 0, GPR:$reg2), (SUBR16_rr GPR:$reg2, (i32 R0))>;

let hasSideEffects = 0 in
class InstRH16_Ext<bits<11> op, string mnemonic>
    : InstRH16<(outs GPR:$reg1_out), (ins GPR:$reg1),
               !strconcat(mnemonic, " $reg1_out"), []> {
  bits<5> reg1;
  let Constraints = "$reg1_out = $reg1";
  let Inst{15-5} = op;
  let Inst{4-0}  = reg1;
}

def ZXB16 : InstRH16_Ext<0b00000000100, "zxb">;
def SXB16 : InstRH16_Ext<0b00000000101, "sxb">;
def ZXH16 : InstRH16_Ext<0b00000000110, "zxh">;
def SXH16 : InstRH16_Ext<0b00000000111, "sxh">;

def : Pat<(sext_inreg GPR:$reg1, i8),  (SXB16 GPR:$reg1)>;
def : Pat<(sext_inreg GPR:$reg1, i16), (SXH16 GPR:$reg1)>;

let Predicates = [OptForSize], AddedComplexity = 3 in {
def : Pat<(and GPR:$reg1, 255),   (ZXB16 GPR:$reg1)>;
def : Pat<(and GPR:$reg1, 65535), (ZXH16 GPR:$reg1)>;
}

let Uses = [PSW], hasSideEffects = 0 in {
def SETF32 : InstRH32<(outs GPR:$reg2), (ins cond4:$cc),
                      "setf $cc, $reg2", []> {
  bits<5> reg2;
  bits<4> cc;
  let Inst{31-16} = 0x0000;
  let Inst{15-11} = reg2;
  let Inst{10-4}  = 0b1111110;
  let Inst{3-0}   = cc;
}

def CMOV32_rrr : InstRH32<(outs GPR:$reg3),
                          (ins cond4:$cc, GPR:$reg1, GPR:$reg2),
                          "cmov $cc, $reg1, $reg2, $reg3", []> {
  bits<4> cc;
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-21} = 0b011001;
  let Inst{20-17} = cc;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def CMOV32_rir : InstRH32<(outs GPR:$reg3),
                          (ins cond4:$cc, simm5:$imm5, GPR:$reg2),
                          "cmov $cc, $imm5, $reg2, $reg3", []> {
  bits<4> cc;
  bits<5> imm5;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-21} = 0b011000;
  let Inst{20-17} = cc;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = imm5;
}

let isPseudo = 1 in
def CMOV64_PSEUDO : InstRH32<(outs GPR64:$dst),
                             (ins cond4:$cc, GPR64:$tval, GPR64:$fval),
                             "-- CMOV64_PSEUDO $cc, $tval, $fval, $dst", []> {
  let Inst{31-0} = 0;
}
} // Uses = [PSW]

let Uses = [PSW], Defs = [PSW], hasSideEffects = 0 in {
def ADF32_rrr : InstRH32<(outs GPR:$reg3),
                         (ins cond4:$cc, GPR:$reg1, GPR:$reg2),
                         "adf $cc, $reg1, $reg2, $reg3", []> {
  bits<4> cc;
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-21} = 0b011101;
  let Inst{20-17} = cc;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SBF32_rrr : InstRH32<(outs GPR:$reg3),
                         (ins cond4:$cc, GPR:$reg1, GPR:$reg2),
                         "sbf $cc, $reg1, $reg2, $reg3", []> {
  bits<4> cc;
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-21} = 0b011100;
  let Inst{20-17} = cc;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}
} // Uses = [PSW], Defs = [PSW]

def JMP_r : InstRH16<(outs), (ins GPR:$reg1), "jmp [$reg1]", []> {
  bits<5> reg1;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b000011;
  let Inst{4-0}   = reg1;
  let isBranch = 1;
  let isIndirectBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 0;
}

def : Pat<(brind (i32 GPR:$reg1)), (JMP_r GPR:$reg1)>;

// Omit Uses = [R31] so ShrinkWrap does not treat every return block as using
// callee-saved R31; R31 is reserved and restored by the epilogue when needed.
let isReturn = 1, isTerminator = 1, isBarrier = 1 in
def RET_LP : InstRH16<(outs), (ins), "jmp [r31]", [(RH850RetGlue)]> {
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b000011;
  let Inst{4-0}   = 31;
}

let Uses = [PSW], hasSideEffects = 0 in
class InstRH_Bcond<bits<4> cc, string mnemonic>
    : InstRH16<(outs), (ins brtarget9:$disp),
               !strconcat(mnemonic, " $disp"), []> {
  bits<9> disp;
  let Inst{15-11} = disp{8-4};
  let Inst{10-7}  = 0b1011;
  let Inst{6-4}   = disp{3-1};
  let Inst{3-0}   = cc;
  let isBranch = 1;
  let isTerminator = 1;
}

def BV16   : InstRH_Bcond<0x0, "bv">;
def BLTU16 : InstRH_Bcond<0x1, "bl">;
def BEQ16  : InstRH_Bcond<0x2, "be">;
def BNH16  : InstRH_Bcond<0x3, "bnh">;
def BN16   : InstRH_Bcond<0x4, "bn">;
def BLT16  : InstRH_Bcond<0x6, "blt">;
def BLE16  : InstRH_Bcond<0x7, "ble">;
def BNV16  : InstRH_Bcond<0x8, "bnv">;
def BGEU16 : InstRH_Bcond<0x9, "bnl">;
def BNE16  : InstRH_Bcond<0xA, "bne">;
def BH16   : InstRH_Bcond<0xB, "bh">;
def BP16   : InstRH_Bcond<0xC, "bp">;
def BSA16  : InstRH_Bcond<0xD, "bsa">;
def BGE16  : InstRH_Bcond<0xE, "bge">;
def BGT16  : InstRH_Bcond<0xF, "bgt">;
def BR16   : InstRH_Bcond<0x5, "br"> {
  let isBarrier = 1;
  let Uses = [];
  let Pattern = [(br bb:$disp)];
}

let Uses = [PSW], hasSideEffects = 0 in
class InstRH_Bcond32<bits<4> cc, string mnemonic>
    : InstRH32<(outs), (ins brtarget17:$disp),
               !strconcat(mnemonic, " $disp"), []> {
  bits<17> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = 1;
  let Inst{15-5}  = 0b00000111111;
  let Inst{4}     = disp{16};
  let Inst{3-0}   = cc;
  let isBranch = 1;
  let isTerminator = 1;
}

def BV32   : InstRH_Bcond32<0x0, "bv">;
def BLTU32 : InstRH_Bcond32<0x1, "bl">;
def BEQ32  : InstRH_Bcond32<0x2, "be">;
def BNH32  : InstRH_Bcond32<0x3, "bnh">;
def BN32   : InstRH_Bcond32<0x4, "bn">;
def BLT32  : InstRH_Bcond32<0x6, "blt">;
def BLE32  : InstRH_Bcond32<0x7, "ble">;
def BNV32  : InstRH_Bcond32<0x8, "bnv">;
def BGEU32 : InstRH_Bcond32<0x9, "bnl">;
def BNE32  : InstRH_Bcond32<0xA, "bne">;
def BH32   : InstRH_Bcond32<0xB, "bh">;
def BP32   : InstRH_Bcond32<0xC, "bp">;
def BSA32  : InstRH_Bcond32<0xD, "bsa">;
def BGE32  : InstRH_Bcond32<0xE, "bge">;
def BGT32  : InstRH_Bcond32<0xF, "bgt">;

def LOOP32 : InstRH32<(outs GPR:$wb), (ins GPR:$reg1, loop16:$disp),
                      "loop $reg1, $disp", []> {
  bits<5>  reg1;
  bits<16> disp;
  let Constraints = "$reg1 = $wb";
  let Defs = [PSW];
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = 1;
  let Inst{15-5}  = 0b00000110111;
  let Inst{4-0}   = reg1;
  let isBranch = 1;
  let isTerminator = 1;
}

//===----------------------------------------------------------------------===//
// 32-bit Core Instructions, Atomics & Barriers
//===----------------------------------------------------------------------===//

let Defs = [PSW] in {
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

let AddedComplexity = 2 in {
def ANDI32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, uimm16:$imm16),
                         "andi $imm16, $reg1, $reg2",
                         [(set GPR:$reg2, (and GPR:$reg1, uimm16_imm:$imm16))]> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110110;
  let Inst{4-0}   = reg1;
}

def ORI32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, uimm16:$imm16),
                        "ori $imm16, $reg1, $reg2",
                        [(set GPR:$reg2, (or GPR:$reg1, uimm16_imm:$imm16))]> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110100;
  let Inst{4-0}   = reg1;
}

def XORI32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, uimm16:$imm16),
                         "xori $imm16, $reg1, $reg2",
                         [(set GPR:$reg2, (xor GPR:$reg1, uimm16_imm:$imm16))]> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110101;
  let Inst{4-0}   = reg1;
}
} // AddedComplexity = 2

def MUL32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "mul $reg1, $reg2, r0",
                        [(set GPR:$reg2, (mul GPR:$reg2_in, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let isCommutable = 1;
  let Inst{31-27} = 0b00000; // discard high 32 bits into r0
  let Inst{26-16} = 0b01000100000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

let hasSideEffects = 0 in {
def MUL32_rrr : InstRH32<(outs GPR:$reg2, GPR:$reg3),
                         (ins GPR:$reg2_in, GPR:$reg1),
                         "mul $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2 = $reg2_in,@earlyclobber $reg3";
  let isCommutable = 1;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01000100000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def MULU32_rrr : InstRH32<(outs GPR:$reg2, GPR:$reg3),
                          (ins GPR:$reg2_in, GPR:$reg1),
                          "mulu $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2 = $reg2_in,@earlyclobber $reg3";
  let isCommutable = 1;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01000100010;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}
} // hasSideEffects = 0

def DIV32_rr : InstRH32<(outs GPR:$reg2_out, GPR:$reg3),
                        (ins GPR:$reg1, GPR:$reg2),
                        "div $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2_out = $reg2,@earlyclobber $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x2C0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def DIVU32_rr : InstRH32<(outs GPR:$reg2_out, GPR:$reg3),
                         (ins GPR:$reg1, GPR:$reg2),
                         "divu $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2_out = $reg2,@earlyclobber $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x2C2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def DIVQ32_rr : InstRH32<(outs GPR:$reg2_out, GPR:$reg3),
                         (ins GPR:$reg1, GPR:$reg2),
                         "divq $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2_out = $reg2,@earlyclobber $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x2FC;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def DIVQU32_rr : InstRH32<(outs GPR:$reg2_out, GPR:$reg3),
                          (ins GPR:$reg1, GPR:$reg2),
                          "divqu $reg1, $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg2_out = $reg2,@earlyclobber $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x2FE;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHL32_rrr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                         "shl $reg1, $reg2, $reg3",
                         [(set GPR:$reg3, (shl GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x0C2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHR32_rrr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                         "shr $reg1, $reg2, $reg3",
                         [(set GPR:$reg3, (srl GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x082;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SAR32_rrr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                         "sar $reg1, $reg2, $reg3",
                         [(set GPR:$reg3, (sra GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x0A2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHL32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "shl $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000011000000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SHR32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "shr $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000010000000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SAR32_rr : InstRH32<(outs GPR:$reg2), (ins GPR:$reg2_in, GPR:$reg1),
                        "sar $reg1, $reg2", []> {
  bits<5> reg1;
  bits<5> reg2;
  let Constraints = "$reg2 = $reg2_in";
  let Inst{31-16} = 0b0000000010100000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def ROTL32_ri : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, uimm5:$imm5),
                         "rotl $imm5, $reg2, $reg3",
                         [(set GPR:$reg3, (rotl GPR:$reg2, uimm5_imm:$imm5))]> {
  bits<5> reg2;
  bits<5> reg3;
  bits<5> imm5;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x0C4;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = imm5;
}

def ROTL32_rr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                         "rotl $reg1, $reg2, $reg3",
                         [(set GPR:$reg3, (rotl GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x0C6;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

let hasSideEffects = 0 in
class InstRH_ByteSearch<bits<11> subop, string mnemonic>
    : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
               !strconcat(mnemonic, " $reg2, $reg3"), []> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = subop;
  let Inst{15-11} = reg2;
  let Inst{10-0}  = 0b11111100000;
}

def BSW32_r   : InstRH_ByteSearch<0x340, "bsw">;
def BSH32_r   : InstRH_ByteSearch<0x342, "bsh">;
def HSW32_r   : InstRH_ByteSearch<0x344, "hsw">;
def HSH32_r   : InstRH_ByteSearch<0x346, "hsh">;
def SCH0R32_r : InstRH_ByteSearch<0x360, "sch0r">;
def SCH1R32_r : InstRH_ByteSearch<0x362, "sch1r">;
def SCH0L32_r : InstRH_ByteSearch<0x364, "sch0l">;
def SCH1L32_r : InstRH_ByteSearch<0x366, "sch1l">;

let hasSideEffects = 0 in {
def BINS32 : InstRH32<(outs GPR:$reg2_out),
                      (ins GPR:$reg2, GPR:$reg1, uimm5:$pos, uimm5:$width),
                      "bins $reg1, $pos, $width, $reg2_out", []> {
  let Constraints = "$reg2_out = $reg2";
  let isCodeGenOnly = 1;
  let Inst{31-0} = 0; // encoded in RH850MCCodeEmitter, decoded in RH850Disassembler
}

def MAC32 : InstRH32<(outs GPR64:$reg4),
                     (ins GPR:$reg1, GPR:$reg2, GPR64:$reg3),
                     "mac $reg1, $reg2, $reg3, $reg4", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  bits<5> reg4;
  let Inst{31-28} = reg3{4-1};
  let Inst{27-21} = 0b0011110;
  let Inst{20-17} = reg4{4-1};
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def MACU32 : InstRH32<(outs GPR64:$reg4),
                      (ins GPR:$reg1, GPR:$reg2, GPR64:$reg3),
                      "macu $reg1, $reg2, $reg3, $reg4", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  bits<5> reg4;
  let Inst{31-28} = reg3{4-1};
  let Inst{27-21} = 0b0011111;
  let Inst{20-17} = reg4{4-1};
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}
} // hasSideEffects = 0

let isCall = 1, hasSideEffects = 1 in
def CALLT16 : InstRH16<(outs), (ins uimm6:$imm6), "callt $imm6", []> {
  bits<6> imm6;
  let Inst{15-6} = 0b0000001000;
  let Inst{5-0}  = imm6;
}

let isReturn = 1, isTerminator = 1, isBarrier = 1, hasSideEffects = 1 in
def CTRET32 : InstRH32<(outs), (ins), "ctret", []> {
  let Inst{31-16} = 0x0144;
  let Inst{15-0}  = 0x07E0;
}

def SATADD32_rrr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                            "satadd $reg1, $reg2, $reg3",
                            [(set GPR:$reg3, (saddsat GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x3BA;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def SATSUB32_rrr : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
                            "satsub $reg1, $reg2, $reg3",
                            [(set GPR:$reg3, (ssubsat GPR:$reg2, GPR:$reg1))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x39A;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}
} // Defs = [PSW]

def : Pat<(bswap GPR:$reg2), (BSW32_r GPR:$reg2)>;

let hasSideEffects = 0 in {
def MOVHI32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, uimm16:$imm16),
                          "movhi $imm16, $reg1, $reg2", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110010;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
}

def MOVEA32_ri : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$imm16),
                          "movea $imm16, $reg1, $reg2", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> imm16;
  let Inst{31-16} = imm16;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110001;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
}
} // hasSideEffects = 0

let AddedComplexity = 1 in
def : Pat<(i32 simm16_imm:$imm16),
          (MOVEA32_ri (i32 R0), simm16_imm:$imm16)>;

let AddedComplexity = 2 in {
def : Pat<(i32 hi16_imm:$imm),
          (MOVHI32_ri (i32 R0), (HI16_XFORM imm:$imm))>;
def : Pat<(add GPR:$reg1, hi16_imm:$imm),
          (MOVHI32_ri GPR:$reg1, (HI16_XFORM imm:$imm))>;
}

def JR32 : InstRH32<(outs), (ins brtarget22:$disp), "jr $disp", []> {
  bits<22> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = 0;
  let Inst{15-11} = 0b00000;
  let Inst{10-6}  = 0b11110;
  let Inst{5-0}   = disp{21-16};
  let isBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 0;
}

let Defs = [R31], isCall = 1 in {
def JARL32_call : InstRH32<(outs), (ins calltarget22:$disp),
                           "jarl $disp, r31", []> {
  bits<22> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = 0;
  let Inst{15-11} = 31; // r31 (lp)
  let Inst{10-6}  = 0b11110;
  let Inst{5-0}   = disp{21-16};
}

def JARL32_r : InstRH32<(outs), (ins GPR:$reg1), "jarl [$reg1], r31",
                        [(RH850CallInd (i32 GPR:$reg1))]> {
  bits<5> reg1;
  let Inst{31-27} = 31;
  let Inst{26-16} = 0b00101100000;
  let Inst{15-5}  = 0b11000111111;
  let Inst{4-0}   = reg1;
}
} // Defs = [R31], isCall = 1

def : Pat<(RH850Call tglobaladdr:$disp), (JARL32_call tglobaladdr:$disp)>;
def : Pat<(RH850Call texternalsym:$disp), (JARL32_call texternalsym:$disp)>;

let Uses = [R31], isPseudo = 1, isCall = 1, isReturn = 1, isTerminator = 1,
    isBarrier = 1 in {
def TAIL_CALL32 : InstRH32<(outs), (ins calltarget22:$disp),
                           "# TAIL_CALL32 $disp",
                           [(RH850TailCall tglobaladdr:$disp)]> {
  let Inst{31-0} = 0;
}

def TAIL_CALLI16_r : InstRH16<(outs), (ins GPRTC:$reg1),
                              "# TAIL_CALLI16_r $reg1",
                              [(RH850TailCallInd (i32 GPRTC:$reg1))]> {
  let Inst{15-0} = 0;
}
}

def : Pat<(RH850TailCall texternalsym:$disp),
          (TAIL_CALL32 texternalsym:$disp)>;

class InstRH_LD<bits<6> op, string mnemonic>
    : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$disp),
               !strconcat(mnemonic, " $disp[$reg1], $reg2"), []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstRH_ST<bits<6> op, string mnemonic>
    : InstRH32<(outs), (ins GPR:$reg2, GPR:$reg1, simm16:$disp),
               !strconcat(mnemonic, " $reg2, $disp[$reg1]"), []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
  let hasSideEffects = 0;
}

class InstRH_LD_DispBit16<bits<6> op, bit disp0, string mnemonic>
    : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$disp),
               !strconcat(mnemonic, " $disp[$reg1], $reg2"), []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = disp0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstRH_ST_DispBit16<bits<6> op, bit disp0, string mnemonic>
    : InstRH32<(outs), (ins GPR:$reg2, GPR:$reg1, simm16:$disp),
               !strconcat(mnemonic, " $reg2, $disp[$reg1]"), []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = disp0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD32_w  : InstRH_LD_DispBit16<0b111001, 1, "ld.w">;
def LD32_b  : InstRH_LD<0b111000, "ld.b">;
def LD32_bu : InstRH32<(outs GPR:$reg2), (ins GPR:$reg1, simm16:$disp),
                       "ld.bu $disp[$reg1], $reg2", []> {
  bits<5>  reg1;
  bits<5>  reg2;
  bits<16> disp;
  let Inst{31-17} = disp{15-1};
  let Inst{16}    = 1;
  let Inst{15-11} = reg2;
  let Inst{10-6}  = 0b11110;
  let Inst{5}     = disp{0};
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
  let hasSideEffects = 0;
}
def LD32_h  : InstRH_LD_DispBit16<0b111001, 0, "ld.h">;
def LD32_hu : InstRH_LD_DispBit16<0b111111, 1, "ld.hu">;

def ST32_w : InstRH_ST_DispBit16<0b111011, 1, "st.w">;
def ST32_b : InstRH_ST<0b111010, "st.b">;
def ST32_h : InstRH_ST_DispBit16<0b111011, 0, "st.h">;

let Uses = [R4], isCodeGenOnly = 1 in {
class InstRH_LD_SDA<bits<6> op, string mnemonic>
    : InstRH32<(outs GPR:$reg2), (ins sda16:$sym),
               !strconcat(mnemonic, " $sym[gp], $reg2"), []> {
  bits<5>  reg2;
  bits<16> sym;
  let Inst{31-16} = sym;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = 4;
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstRH_ST_SDA<bits<6> op, string mnemonic>
    : InstRH32<(outs), (ins GPR:$reg2, sda16:$sym),
               !strconcat(mnemonic, " $reg2, $sym[gp]"), []> {
  bits<5>  reg2;
  bits<16> sym;
  let Inst{31-16} = sym;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = 4;
  let mayStore = 1;
  let hasSideEffects = 0;
}

class InstRH_LD_DispBit16_SDA<bits<6> op, bit disp0, string mnemonic>
    : InstRH32<(outs GPR:$reg2), (ins sda15_16:$sym),
               !strconcat(mnemonic, " $sym[gp], $reg2"), []> {
  bits<5>  reg2;
  bits<16> sym;
  let Inst{31-17} = sym{15-1};
  let Inst{16}    = disp0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = 4;
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstRH_ST_DispBit16_SDA<bits<6> op, bit disp0, string mnemonic>
    : InstRH32<(outs), (ins GPR:$reg2, sda15_16:$sym),
               !strconcat(mnemonic, " $reg2, $sym[gp]"), []> {
  bits<5>  reg2;
  bits<16> sym;
  let Inst{31-17} = sym{15-1};
  let Inst{16}    = disp0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = op;
  let Inst{4-0}   = 4;
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD32_w_sda  : InstRH_LD_DispBit16_SDA<0b111001, 1, "ld.w">;
def LD32_b_sda  : InstRH_LD_SDA<0b111000, "ld.b">;
def LD32_bu_sda : InstRH32<(outs GPR:$reg2), (ins sda16_split:$sym),
                           "ld.bu $sym[gp], $reg2", []> {
  bits<5>  reg2;
  bits<16> sym;
  let Inst{31-17} = sym{15-1};
  let Inst{16}    = 1;
  let Inst{15-11} = reg2;
  let Inst{10-6}  = 0b11110;
  let Inst{5}     = sym{0};
  let Inst{4-0}   = 4;
  let mayLoad = 1;
  let hasSideEffects = 0;
}
def LD32_h_sda  : InstRH_LD_DispBit16_SDA<0b111001, 0, "ld.h">;
def LD32_hu_sda : InstRH_LD_DispBit16_SDA<0b111111, 1, "ld.hu">;

def ST32_w_sda : InstRH_ST_DispBit16_SDA<0b111011, 1, "st.w">;
def ST32_b_sda : InstRH_ST_SDA<0b111010, "st.b">;
def ST32_h_sda : InstRH_ST_DispBit16_SDA<0b111011, 0, "st.h">;
} // Uses = [R4], isCodeGenOnly = 1

multiclass RH850LoadPats<PatFrags LoadOp, Instruction Inst, Instruction SdaInst> {
  def : Pat<(i32 (LoadOp GPR:$ptr)), (Inst GPR:$ptr, 0)>;
  def : Pat<(i32 (LoadOp (add GPR:$ptr, simm16_imm:$disp))),
            (Inst GPR:$ptr, simm16_imm:$disp)>;
  let AddedComplexity = 10 in
  def : Pat<(i32 (LoadOp sda_addr:$sym)), (SdaInst sda_addr:$sym)>;
}

multiclass RH850LoadEvenPats<PatFrags LoadOp, Instruction Inst, Instruction SdaInst> {
  def : Pat<(i32 (LoadOp GPR:$ptr)), (Inst GPR:$ptr, 0)>;
  def : Pat<(i32 (LoadOp (add GPR:$ptr, simm16_even_imm:$disp))),
            (Inst GPR:$ptr, simm16_even_imm:$disp)>;
  let AddedComplexity = 10 in
  def : Pat<(i32 (LoadOp sda_addr_even:$sym)), (SdaInst sda_addr_even:$sym)>;
}

multiclass RH850StorePats<PatFrag StoreOp, Instruction Inst, Instruction SdaInst> {
  def : Pat<(StoreOp (i32 GPR:$val), GPR:$ptr), (Inst GPR:$val, GPR:$ptr, 0)>;
  def : Pat<(StoreOp (i32 GPR:$val), (add GPR:$ptr, simm16_imm:$disp)),
            (Inst GPR:$val, GPR:$ptr, simm16_imm:$disp)>;
  let AddedComplexity = 10 in
  def : Pat<(StoreOp (i32 GPR:$val), sda_addr:$sym),
            (SdaInst GPR:$val, sda_addr:$sym)>;
}

multiclass RH850StoreEvenPats<PatFrag StoreOp, Instruction Inst, Instruction SdaInst> {
  def : Pat<(StoreOp (i32 GPR:$val), GPR:$ptr), (Inst GPR:$val, GPR:$ptr, 0)>;
  def : Pat<(StoreOp (i32 GPR:$val), (add GPR:$ptr, simm16_even_imm:$disp)),
            (Inst GPR:$val, GPR:$ptr, simm16_even_imm:$disp)>;
  let AddedComplexity = 10 in
  def : Pat<(StoreOp (i32 GPR:$val), sda_addr_even:$sym),
            (SdaInst GPR:$val, sda_addr_even:$sym)>;
}

defm : RH850LoadEvenPats<load, LD32_w, LD32_w_sda>;
defm : RH850LoadPats<sextloadi8, LD32_b, LD32_b_sda>;
defm : RH850LoadPats<zextloadi8, LD32_bu, LD32_bu_sda>;
defm : RH850LoadPats<extloadi8, LD32_bu, LD32_bu_sda>;
defm : RH850LoadEvenPats<sextloadi16, LD32_h, LD32_h_sda>;
defm : RH850LoadEvenPats<zextloadi16, LD32_hu, LD32_hu_sda>;
defm : RH850LoadEvenPats<extloadi16, LD32_hu, LD32_hu_sda>;

defm : RH850StoreEvenPats<store, ST32_w, ST32_w_sda>;
defm : RH850StorePats<truncstorei8, ST32_b, ST32_b_sda>;
defm : RH850StoreEvenPats<truncstorei16, ST32_h, ST32_h_sda>;

// Hardware Atomic Load/Store Patterns (up to 32-bit; fences inserted by AtomicExpandPass)
defm : RH850LoadEvenPats<atomic_load_32, LD32_w, LD32_w_sda>;
defm : RH850LoadPats<atomic_load_sext_8, LD32_b, LD32_b_sda>;
defm : RH850LoadPats<atomic_load_azext_8, LD32_bu, LD32_bu_sda>;
defm : RH850LoadPats<atomic_load_nonext_8, LD32_bu, LD32_bu_sda>;
defm : RH850LoadEvenPats<atomic_load_sext_16, LD32_h, LD32_h_sda>;
defm : RH850LoadEvenPats<atomic_load_azext_16, LD32_hu, LD32_hu_sda>;
defm : RH850LoadEvenPats<atomic_load_nonext_16, LD32_hu, LD32_hu_sda>;

defm : RH850StoreEvenPats<atomic_store_32, ST32_w, ST32_w_sda>;
defm : RH850StorePats<atomic_store_8, ST32_b, ST32_b_sda>;
defm : RH850StoreEvenPats<atomic_store_16, ST32_h, ST32_h_sda>;

let isPseudo = 1, usesCustomInserter = 1, mayLoad = 1, mayStore = 1,
    Defs = [PSW] in {
def ATOMIC_CMP_SWAP_W32_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$cmp, GPR:$newval),
               "-- ATOMIC_CMP_SWAP_W32 $old, $ptr, $cmp, $newval",
               [(set (i32 GPR:$old),
                     (atomic_cmp_swap_i32 GPR:$ptr, GPR:$cmp, GPR:$newval))]> {
  let Inst{15-0} = 0;
}

def ATOMIC_SWAP_W32_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$newval),
               "-- ATOMIC_SWAP_W32 $old, $ptr, $newval",
               [(set (i32 GPR:$old),
                     (atomic_swap_i32 GPR:$ptr, GPR:$newval))]> {
  let Inst{15-0} = 0;
}
}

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
  let hasSideEffects = 1;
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
  let hasSideEffects = 1;
}

// Bit Manipulation Instructions (Format VIII: bit#3, disp16[reg1] and Format IX: reg2, [reg1])
class InstRH_BitImm<bits<2> subop, string mnemonic>
    : InstRH32<(outs), (ins uimm3:$bit3, GPR:$reg1, simm16:$disp),
               !strconcat(mnemonic, " $bit3, $disp[$reg1]"), []> {
  bits<3>  bit3;
  bits<5>  reg1;
  bits<16> disp;
  let Inst{31-16} = disp;
  let Inst{15-14} = subop;
  let Inst{13-11} = bit3;
  let Inst{10-5}  = 0b111110;
  let Inst{4-0}   = reg1;
  let Defs = [PSW];
  let hasSideEffects = 1;
}

class InstRH_BitReg<bits<16> hiop, string mnemonic>
    : InstRH32<(outs), (ins GPR:$reg2, GPR:$reg1),
               !strconcat(mnemonic, " $reg2, [$reg1]"), []> {
  bits<5> reg1;
  bits<5> reg2;
  let Inst{31-16} = hiop;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let Defs = [PSW];
  let hasSideEffects = 1;
}

let mayLoad = 1, mayStore = 1 in {
def SET1_imm : InstRH_BitImm<0b00, "set1">;
def NOT1_imm : InstRH_BitImm<0b01, "not1">;
def CLR1_imm : InstRH_BitImm<0b10, "clr1">;
def SET1_reg : InstRH_BitReg<0x00E0, "set1">;
def NOT1_reg : InstRH_BitReg<0x00E2, "not1">;
def CLR1_reg : InstRH_BitReg<0x00E4, "clr1">;
} // mayLoad = 1, mayStore = 1

let mayLoad = 1 in {
def TST1_imm : InstRH_BitImm<0b11, "tst1">;
def TST1_reg : InstRH_BitReg<0x00E6, "tst1">;
} // mayLoad = 1

let isPseudo = 1, usesCustomInserter = 1, mayLoad = 1, hasSideEffects = 1,
    Defs = [PSW] in
def TST1_PSEUDO : InstRH16<(outs GPR:$dst), (ins GPR:$ptr, uimm3:$bit3),
                           "-- TST1_PSEUDO $dst, $ptr, $bit3",
                           [(set (i32 GPR:$dst),
                                 (int_rh850_tst1 GPR:$ptr, uimm3_timm:$bit3))]> {
  let Inst{15-0} = 0;
}

def CAXI : InstRH32<(outs GPR:$reg3_out),
                    (ins GPR:$reg1, GPR:$reg2, GPR:$reg3),
                    "caxi [$reg1], $reg2, $reg3", []> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b00011101110;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
  let mayStore = 1;
  let hasSideEffects = 1;
  let Defs = [PSW];
}

let Predicates = [HasG4MH] in {
def LDL_BU : InstRH32<(outs GPR:$reg3), (ins GPR:$reg1),
                      "ldl.bu [$reg1], $reg3", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101110000;
  let Inst{15-11} = 0b00001;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
}

def LDL_HU : InstRH32<(outs GPR:$reg3), (ins GPR:$reg1),
                      "ldl.hu [$reg1], $reg3", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101110100;
  let Inst{15-11} = 0b00001;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayLoad = 1;
}

def STC_B : InstRH32<(outs GPR:$reg3_out), (ins GPR:$reg3, GPR:$reg1),
                     "stc.b $reg3, [$reg1]", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101110010;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

def STC_H : InstRH32<(outs GPR:$reg3_out), (ins GPR:$reg3, GPR:$reg1),
                     "stc.h $reg3, [$reg1]", []> {
  bits<5> reg1;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0b01101110110;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let mayStore = 1;
}

let isPseudo = 1, usesCustomInserter = 1, mayLoad = 1, mayStore = 1,
    Defs = [PSW] in {
def ATOMIC_CMP_SWAP_B8_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$cmp, GPR:$newval),
               "-- ATOMIC_CMP_SWAP_B8 $old, $ptr, $cmp, $newval",
               [(set (i32 GPR:$old),
                     (atomic_cmp_swap_i8 GPR:$ptr, GPR:$cmp, GPR:$newval))]> {
  let Inst{15-0} = 0;
}

def ATOMIC_CMP_SWAP_H16_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$cmp, GPR:$newval),
               "-- ATOMIC_CMP_SWAP_H16 $old, $ptr, $cmp, $newval",
               [(set (i32 GPR:$old),
                     (atomic_cmp_swap_i16 GPR:$ptr, GPR:$cmp, GPR:$newval))]> {
  let Inst{15-0} = 0;
}

def ATOMIC_SWAP_B8_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$newval),
               "-- ATOMIC_SWAP_B8 $old, $ptr, $newval",
               [(set (i32 GPR:$old),
                     (atomic_swap_i8 GPR:$ptr, GPR:$newval))]> {
  let Inst{15-0} = 0;
}

def ATOMIC_SWAP_H16_PSEUDO
    : InstRH16<(outs GPR:$old), (ins GPR:$ptr, GPR:$newval),
               "-- ATOMIC_SWAP_H16 $old, $ptr, $newval",
               [(set (i32 GPR:$old),
                     (atomic_swap_i16 GPR:$ptr, GPR:$newval))]> {
  let Inst{15-0} = 0;
}
} // isPseudo
} // Predicates = [HasG4MH]

def CLL : InstRH32<(outs), (ins), "cll", []> {
  let Inst{31-16} = 0xF160;
  let Inst{15-0}  = 0xFFFF;
  let hasSideEffects = 1;
}

def SYNCM : InstRH16<(outs), (ins), "syncm", [(atomic_fence timm, timm)]> {
  let Inst{15-0} = 0x001E;
  let hasSideEffects = 1;
}

def SYNCP : InstRH16<(outs), (ins), "syncp", []> {
  let Inst{15-0} = 0x001F;
  let hasSideEffects = 1;
}

def SYNCI : InstRH16<(outs), (ins), "synci", []> {
  let Inst{15-0} = 0x001C;
  let hasSideEffects = 1;
}

def SYNCE : InstRH16<(outs), (ins), "synce", []> {
  let Inst{15-0} = 0x001D;
  let hasSideEffects = 1;
}

def TRAP32 : InstRH32<(outs), (ins), "trap 0", [(trap)]> {
  let Inst{31-16} = 0x0100;
  let Inst{15-0}  = 0x07E0;
  let hasSideEffects = 1;
}

def DI : InstRH32<(outs), (ins), "di", []> {
  let Inst{31-16} = 0x0160;
  let Inst{15-0}  = 0x07E0;
  let hasSideEffects = 1;
}

def EI : InstRH32<(outs), (ins), "ei", []> {
  let Inst{31-16} = 0x0160;
  let Inst{15-0}  = 0x87E0;
  let hasSideEffects = 1;
}

def EIRET : InstRH32<(outs), (ins), "eiret", []> {
  let Inst{31-16} = 0x0148;
  let Inst{15-0}  = 0x07E0;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

def FERET : InstRH32<(outs), (ins), "feret", []> {
  let Inst{31-16} = 0x014A;
  let Inst{15-0}  = 0x07E0;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

def FETRAP16 : InstRH16<(outs), (ins uimm4:$vec4), "fetrap $vec4", []> {
  bits<4> vec4;
  let Inst{15}   = 0;
  let Inst{14-11} = vec4;
  let Inst{10-0} = 0b00001000000;
  let hasSideEffects = 1;
}

def SYSCALL32 : InstRH32<(outs), (ins uimm8:$vec8), "syscall $vec8", []> {
  bits<8> vec8;
  let Inst{31-30} = 0b00;
  let Inst{29-27} = vec8{7-5};
  let Inst{26-16} = 0b00101100000;
  let Inst{15-5}  = 0b11010111111;
  let Inst{4-0}   = vec8{4-0};
  let hasSideEffects = 1;
}

def RIE16 : InstRH16<(outs), (ins), "rie", []> {
  let Inst{15-0} = 0x0040;
  let hasSideEffects = 1;
}

def HALT : InstRH32<(outs), (ins), "halt", []> {
  let Inst{31-16} = 0x0120;
  let Inst{15-0}  = 0x07E0;
  let hasSideEffects = 1;
}

def SNOOZE : InstRH32<(outs), (ins), "snooze", []> {
  let Inst{31-16} = 0x0120;
  let Inst{15-0}  = 0x0FE0;
  let hasSideEffects = 1;
}

def LDSR : InstRH32<(outs), (ins GPR:$reg2, uimm5:$regID, uimm5:$selID),
                    "ldsr $reg2, $regID, $selID", []> {
  bits<5> reg2;
  bits<5> regID;
  bits<5> selID;
  let Inst{31-27} = selID;
  let Inst{26-16} = 0b00000100000;
  let Inst{15-11} = regID;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg2;
  let hasSideEffects = 1;
}

def STSR : InstRH32<(outs GPR:$reg2), (ins uimm5:$regID, uimm5:$selID),
                    "stsr $regID, $reg2, $selID", []> {
  bits<5> reg2;
  bits<5> regID;
  bits<5> selID;
  let Inst{31-27} = selID;
  let Inst{26-16} = 0b00001000000;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = regID;
  let hasSideEffects = 1;
}

def CACHE : InstRH32<(outs), (ins uimm7:$cacheop, GPR:$reg1),
                     "cache $cacheop, [$reg1]", []> {
  bits<7> cacheop;
  bits<5> reg1;
  let Inst{31-27} = cacheop{4-0};
  let Inst{26-16} = 0b00101100000;
  let Inst{15-13} = 0b111;
  let Inst{12-11} = cacheop{6-5};
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
  let hasSideEffects = 1;
}

def PREF : InstRH32<(outs), (ins uimm5:$prefop, GPR:$reg1),
                    "pref $prefop, [$reg1]", []> {
  bits<5> prefop;
  bits<5> reg1;
  let Inst{31-27} = prefop;
  let Inst{26-16} = 0b00101100000;
  let Inst{15-5}  = 0b11011111111;
  let Inst{4-0}   = reg1;
  let hasSideEffects = 1;
}

let Defs = [R3], Uses = [R3] in {
let mayStore = 1 in
def PUSHSP : InstRH32<(outs), (ins uimm5:$rh, uimm5:$rt),
                      "pushsp r$rh-r$rt", []> {
  bits<5> rh;
  bits<5> rt;
  let Inst{31-27} = rt;
  let Inst{26-16} = 0b00101100000;
  let Inst{15-5}  = 0b01000111111;
  let Inst{4-0}   = rh;
  let hasSideEffects = 1;
}

let mayLoad = 1 in
def POPSP : InstRH32<(outs), (ins uimm5:$rh, uimm5:$rt),
                     "popsp r$rh-r$rt", []> {
  bits<5> rh;
  bits<5> rt;
  let Inst{31-27} = rt;
  let Inst{26-16} = 0b00101100000;
  let Inst{15-5}  = 0b01100111111;
  let Inst{4-0}   = rh;
  let hasSideEffects = 1;
}
} // Defs = [R3], Uses = [R3]

def RESBANK : InstRH32<(outs), (ins), "resbank", []> {
  let Inst{31-16} = 0x8160;
  let Inst{15-0}  = 0x07E0;
  let hasSideEffects = 1;
}

let mayLoad = 1, hasSideEffects = 1 in
def LDM_MP : InstRH32<(outs), (ins GPR:$reg1, uimm5:$eh, uimm5:$et),
                      "ldm.mp [$reg1], $eh-$et", []> {
  bits<5> reg1;
  bits<5> eh;
  bits<5> et;
  let Inst{31-27} = et;
  let Inst{26-16} = 0b00101100110;
  let Inst{15-11} = eh;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

let mayStore = 1, hasSideEffects = 1 in
def STM_MP : InstRH32<(outs), (ins uimm5:$eh, uimm5:$et, GPR:$reg1),
                      "stm.mp $eh-$et, [$reg1]", []> {
  bits<5> eh;
  bits<5> et;
  bits<5> reg1;
  let Inst{31-27} = et;
  let Inst{26-16} = 0b00101100100;
  let Inst{15-11} = eh;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

//===----------------------------------------------------------------------===//
// RH850G4MH Virtualization Extensions (+hv)
//===----------------------------------------------------------------------===//

let Predicates = [HasHV], hasSideEffects = 1 in {
def HVTRAP : InstRH32<(outs), (ins uimm5:$vec5), "hvtrap $vec5", []> {
  bits<5> vec5;
  let Inst{31-16} = 0x0110;
  let Inst{15-5}  = 0b00000111111;
  let Inst{4-0}   = vec5;
}

let mayLoad = 1 in
def LDM_GSR : InstRH32<(outs), (ins GPR:$reg1), "ldm.gsr [$reg1]", []> {
  bits<5> reg1;
  let Inst{31-16} = 0x9960;
  let Inst{15-5}  = 0b00000111111;
  let Inst{4-0}   = reg1;
}

let mayStore = 1 in
def STM_GSR : InstRH32<(outs), (ins GPR:$reg1), "stm.gsr [$reg1]", []> {
  bits<5> reg1;
  let Inst{31-16} = 0x9160;
  let Inst{15-5}  = 0b00000111111;
  let Inst{4-0}   = reg1;
}
} // Predicates = [HasHV]

let Defs = [R3], Uses = [R3] in {
let mayStore = 1 in
def PREPARE32 : InstRH32<(outs), (ins reglist12:$list12, uimm5:$imm5),
                         "prepare $list12, $imm5", []> {
  bits<12> list12;
  bits<5>  imm5;
  let Inst{31-21} = list12{11-1};
  let Inst{20-16} = 0b00001;
  let Inst{15-6}  = 0b0000011110;
  let Inst{5-1}   = imm5;
  let Inst{0}     = list12{0};
}

let mayLoad = 1 in
def DISPOSE32 : InstRH32<(outs), (ins uimm5:$imm5, reglist12:$list12),
                         "dispose $imm5, $list12", []> {
  bits<5>  imm5;
  bits<12> list12;
  let Inst{31-21} = list12{11-1};
  let Inst{20-16} = 0b00000;
  let Inst{15-6}  = 0b0000011001;
  let Inst{5-1}   = imm5;
  let Inst{0}     = list12{0};
}
} // Defs = [R3], Uses = [R3]

let Defs = [R3], Uses = [R3, R31], mayLoad = 1,
    isReturn = 1, isTerminator = 1, isBarrier = 1 in
def DISPOSE32_RET : InstRH32<(outs), (ins uimm5:$imm5, reglist12:$list12),
                             "dispose $imm5, $list12, [lp]", []> {
  bits<5>  imm5;
  bits<12> list12;
  let Inst{31-21} = list12{11-1};
  let Inst{20-16} = 31;
  let Inst{15-6}  = 0b0000011001;
  let Inst{5-1}   = imm5;
  let Inst{0}     = list12{0};
}

//===----------------------------------------------------------------------===//
// Hardware Single-Precision FPU Instructions (+fpu)
//===----------------------------------------------------------------------===//

let Predicates = [HasFPU] in {

class InstRH_FPU3<bits<11> subop, string mnemonic, SDNode OpNode>
    : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2, GPR:$reg1),
               !strconcat(mnemonic, " $reg1, $reg2, $reg3"),
               [(set (f32 GPR:$reg3),
                     (OpNode (f32 GPR:$reg2), (f32 GPR:$reg1)))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = subop;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def ADDF32_rr : InstRH_FPU3<0x460, "addf.s", fadd>;
def SUBF32_rr : InstRH_FPU3<0x462, "subf.s", fsub>;
def MULF32_rr : InstRH_FPU3<0x464, "mulf.s", fmul>;
def DIVF32_rr : InstRH_FPU3<0x46E, "divf.s", fdiv>;
def MINF_S32_rr : InstRH_FPU3<0x46A, "minf.s", fminnum>;
def MAXF_S32_rr : InstRH_FPU3<0x468, "maxf.s", fmaxnum>;

def ABSF_S32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                          "absf.s $reg2, $reg3",
                          [(set (f32 GPR:$reg3), (fabs (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x448;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def NEGF_S32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                          "negf.s $reg2, $reg3",
                          [(set (f32 GPR:$reg3), (fneg (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x448;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

def SQRTF_S32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                           "sqrtf.s $reg2, $reg3",
                           [(set (f32 GPR:$reg3), (fsqrt (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x44E;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def FMAF_S32_rrr : InstRH32<(outs GPR:$reg3_out),
                            (ins GPR:$reg1, GPR:$reg2, GPR:$reg3),
                            "fmaf.s $reg1, $reg2, $reg3",
                            [(set (f32 GPR:$reg3_out),
                                  (fma (f32 GPR:$reg1),
                                       (f32 GPR:$reg2),
                                       (f32 GPR:$reg3)))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x4E0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def FMSF_S32_rrr : InstRH32<(outs GPR:$reg3_out),
                            (ins GPR:$reg1, GPR:$reg2, GPR:$reg3),
                            "fmsf.s $reg1, $reg2, $reg3",
                            [(set (f32 GPR:$reg3_out),
                                  (fma (f32 GPR:$reg1),
                                       (f32 GPR:$reg2),
                                       (fneg (f32 GPR:$reg3))))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x4E2;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def FNMAF_S32_rrr : InstRH32<(outs GPR:$reg3_out),
                             (ins GPR:$reg1, GPR:$reg2, GPR:$reg3),
                             "fnmaf.s $reg1, $reg2, $reg3",
                             [(set (f32 GPR:$reg3_out),
                                   (fneg (fma (f32 GPR:$reg1),
                                              (f32 GPR:$reg2),
                                              (f32 GPR:$reg3))))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x4E4;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def FNMSF_S32_rrr : InstRH32<(outs GPR:$reg3_out),
                             (ins GPR:$reg1, GPR:$reg2, GPR:$reg3),
                             "fnmsf.s $reg1, $reg2, $reg3",
                             [(set (f32 GPR:$reg3_out),
                                   (fneg (fma (f32 GPR:$reg1),
                                              (f32 GPR:$reg2),
                                              (fneg (f32 GPR:$reg3)))))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Constraints = "$reg3_out = $reg3";
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x4E6;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def TRNCF_SW32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                            "trncf.sw $reg2, $reg3",
                            [(set (i32 GPR:$reg3),
                                  (fp_to_sint (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x440;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

def CVTF_WS32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                           "cvtf.ws $reg2, $reg3",
                           [(set (f32 GPR:$reg3),
                                 (sint_to_fp (i32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x442;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def TRNCF_SUW32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                             "trncf.suw $reg2, $reg3",
                             [(set (i32 GPR:$reg3),
                                   (fp_to_uint (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x440;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10001;
}

def CVTF_UWS32_r : InstRH32<(outs GPR:$reg3), (ins GPR:$reg2),
                            "cvtf.uws $reg2, $reg3",
                            [(set (f32 GPR:$reg3),
                                  (uint_to_fp (i32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x442;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10000;
}

let isCompare = 1, Defs = [FPSR], hasSideEffects = 1 in
def CMPF_S32 : InstRH32<(outs), (ins fcond4:$fcond, GPR:$lhs, GPR:$rhs),
                        "cmpf.s $fcond, $lhs, $rhs, 0", []> {
  bits<4> fcond;
  bits<5> lhs;
  bits<5> rhs;
  let Inst{31}    = 0;
  let Inst{30-27} = fcond;
  let Inst{26-16} = 0x420;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = rhs;
}

let Uses = [FPSR], Defs = [PSW], hasSideEffects = 1 in
def TRFSR32 : InstRH32<(outs), (ins), "trfsr", []> {
  let Inst{31-16} = 0x0400;
  let Inst{15-0}  = 0x07E0;
}

let Uses = [FPSR], hasSideEffects = 0 in {
def CMOVF_S32 : InstRH32<(outs GPR:$reg3),
                         (ins uimm3:$fcbit, GPR:$reg1, GPR:$reg2),
                         "cmovf.s $fcbit, $reg1, $reg2, $reg3", []> {
  bits<3> fcbit;
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-20} = 0b1000000;
  let Inst{19-17} = fcbit;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def CMOVF_D32 : InstRH32<(outs GPR64:$reg3),
                         (ins uimm3:$fcbit, GPR64:$reg1, GPR64:$reg2),
                         "cmovf.d $fcbit, $reg1, $reg2, $reg3", []> {
  bits<3> fcbit;
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-20} = 0b1000001;
  let Inst{19-17} = fcbit;
  let Inst{16}    = 0;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}
} // Uses = [FPSR]

// Double-precision hardware FPU (f64 on even GPR64 pairs)
class InstRH_FPUD3<bits<11> subop, string mnemonic, SDNode OpNode>
    : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2, GPR64:$reg1),
               !strconcat(mnemonic, " $reg1, $reg2, $reg3"),
               [(set (f64 GPR64:$reg3),
                     (OpNode (f64 GPR64:$reg2), (f64 GPR64:$reg1)))]> {
  bits<5> reg1;
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = subop;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = reg1;
}

def ADDF_D32_rr : InstRH_FPUD3<0x470, "addf.d", fadd>;
def SUBF_D32_rr : InstRH_FPUD3<0x472, "subf.d", fsub>;
def MULF_D32_rr : InstRH_FPUD3<0x474, "mulf.d", fmul>;
def DIVF_D32_rr : InstRH_FPUD3<0x47E, "divf.d", fdiv>;
def MINF_D32_rr : InstRH_FPUD3<0x47A, "minf.d", fminnum>;
def MAXF_D32_rr : InstRH_FPUD3<0x478, "maxf.d", fmaxnum>;

def SQRTF_D32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                           "sqrtf.d $reg2, $reg3",
                           [(set (f64 GPR64:$reg3), (fsqrt (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x45E;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def ABSF_D32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                          "absf.d $reg2, $reg3",
                          [(set (f64 GPR64:$reg3), (fabs (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x458;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def NEGF_D32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                          "negf.d $reg2, $reg3",
                          [(set (f64 GPR64:$reg3), (fneg (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x458;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

let isCompare = 1, Defs = [FPSR], hasSideEffects = 1 in
def CMPF_D32 : InstRH32<(outs), (ins fcond4:$fcond, GPR64:$lhs, GPR64:$rhs),
                        "cmpf.d $fcond, $lhs, $rhs, 0", []> {
  bits<4> fcond;
  bits<5> lhs;
  bits<5> rhs;
  let Inst{31}    = 0;
  let Inst{30-27} = fcond;
  let Inst{26-16} = 0x430;
  let Inst{15-11} = lhs;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = rhs;
}

def CVTF_SD32_r : InstRH32<(outs GPR64:$reg3), (ins GPR:$reg2),
                           "cvtf.sd $reg2, $reg3",
                           [(set (f64 GPR64:$reg3), (fpextend (f32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00010;
}

def CVTF_DS32_r : InstRH32<(outs GPR:$reg3), (ins GPR64:$reg2),
                           "cvtf.ds $reg2, $reg3",
                           [(set (f32 GPR:$reg3), (fpround (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00011;
}

def CVTF_WD32_r : InstRH32<(outs GPR64:$reg3), (ins GPR:$reg2),
                           "cvtf.wd $reg2, $reg3",
                           [(set (f64 GPR64:$reg3), (sint_to_fp (i32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00000;
}

def CVTF_UWD32_r : InstRH32<(outs GPR64:$reg3), (ins GPR:$reg2),
                            "cvtf.uwd $reg2, $reg3",
                            [(set (f64 GPR64:$reg3), (uint_to_fp (i32 GPR:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10000;
}

def TRNCF_DW32_r : InstRH32<(outs GPR:$reg3), (ins GPR64:$reg2),
                            "trncf.dw $reg2, $reg3",
                            [(set (i32 GPR:$reg3), (fp_to_sint (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x450;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

def TRNCF_DUW32_r : InstRH32<(outs GPR:$reg3), (ins GPR64:$reg2),
                             "trncf.duw $reg2, $reg3",
                             [(set (i32 GPR:$reg3), (fp_to_uint (f64 GPR64:$reg2)))]> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x450;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10001;
}

def CVTF_LD32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                           "cvtf.ld $reg2, $reg3", []> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

def CVTF_ULD32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                            "cvtf.uld $reg2, $reg3", []> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x452;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10001;
}

def TRNCF_DL32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                            "trncf.dl $reg2, $reg3", []> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x454;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b00001;
}

def TRNCF_DUL32_r : InstRH32<(outs GPR64:$reg3), (ins GPR64:$reg2),
                             "trncf.dul $reg2, $reg3", []> {
  bits<5> reg2;
  bits<5> reg3;
  let Inst{31-27} = reg3;
  let Inst{26-16} = 0x454;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = 0b10001;
}

def : Pat<(f32 (bitconvert (i32 GPR:$src))),
          (COPY_TO_REGCLASS GPR:$src, GPR)>;
def : Pat<(i32 (bitconvert (f32 GPR:$src))),
          (COPY_TO_REGCLASS GPR:$src, GPR)>;

def : Pat<(f32 (load GPR:$ptr)), (LD32_w GPR:$ptr, 0)>;
def : Pat<(f32 (load (add GPR:$ptr, simm16_even_imm:$disp))),
          (LD32_w GPR:$ptr, simm16_even_imm:$disp)>;
def : Pat<(store (f32 GPR:$val), GPR:$ptr),
          (ST32_w GPR:$val, GPR:$ptr, 0)>;
def : Pat<(store (f32 GPR:$val), (add GPR:$ptr, simm16_even_imm:$disp)),
          (ST32_w GPR:$val, GPR:$ptr, simm16_even_imm:$disp)>;
let AddedComplexity = 10 in {
def : Pat<(f32 (load sda_addr_even:$sym)), (LD32_w_sda sda_addr_even:$sym)>;
def : Pat<(store (f32 GPR:$val), sda_addr_even:$sym),
          (ST32_w_sda GPR:$val, sda_addr_even:$sym)>;
}

} // Predicates = [HasFPU]

//===----------------------------------------------------------------------===//
// 48-bit Core Instructions
//===----------------------------------------------------------------------===//

let mayLoad = 1, hasSideEffects = 0 in
def LD48_dw : InstRH48<(outs GPR64:$reg3), (ins GPR:$reg1, simm23:$disp),
                       "ld.dw $disp[$reg1], $reg3", []> {
  bits<5>  reg1;
  bits<5>  reg3;
  bits<23> disp;
  let Inst{47-32} = disp{22-7};
  let Inst{31-27} = reg3;
  let Inst{26-21} = disp{6-1};
  let Inst{20-16} = 0b01001;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

let mayStore = 1, hasSideEffects = 0 in
def ST48_dw : InstRH48<(outs), (ins GPR64:$reg3, GPR:$reg1, simm23:$disp),
                       "st.dw $reg3, $disp[$reg1]", []> {
  bits<5>  reg1;
  bits<5>  reg3;
  bits<23> disp;
  let Inst{47-32} = disp{22-7};
  let Inst{31-27} = reg3;
  let Inst{26-21} = disp{6-1};
  let Inst{20-16} = 0b01111;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

let Predicates = [HasFPU] in {
def : Pat<(f64 (load GPR:$ptr)), (LD48_dw GPR:$ptr, 0)>;
def : Pat<(f64 (load (add GPR:$ptr, simm23_word_imm:$disp))),
          (LD48_dw GPR:$ptr, simm23_word_imm:$disp)>;
def : Pat<(store (f64 GPR64:$val), GPR:$ptr),
          (ST48_dw GPR64:$val, GPR:$ptr, 0)>;
def : Pat<(store (f64 GPR64:$val), (add GPR:$ptr, simm23_word_imm:$disp)),
          (ST48_dw GPR64:$val, GPR:$ptr, simm23_word_imm:$disp)>;
}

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

def MOV48_sym : InstRH48<(outs GPR:$reg1), (ins sym32:$sym),
                         "mov $sym, $reg1", []> {
  bits<5>  reg1;
  bits<32> sym;
  let isCodeGenOnly = 1;
  let Inst{47-16} = sym;
  let Inst{15-11} = 0b00000;
  let Inst{10-5}  = 0b110001;
  let Inst{4-0}   = reg1;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

class RH850WrapperPat<SDNode Node>
    : Pat<(RH850Wrapper Node:$sym), (MOV48_sym Node:$sym)>;
def : RH850WrapperPat<tglobaladdr>;
def : RH850WrapperPat<tconstpool>;
def : RH850WrapperPat<texternalsym>;
def : RH850WrapperPat<tblockaddress>;
def : RH850WrapperPat<tjumptable>;

let Defs = [PSW], Uses = [R4] in
def ADDI32_sda : InstRH32<(outs GPR:$reg2), (ins sda16:$sym),
                          "addi $sym, gp, $reg2",
                          [(set GPR:$reg2, (RH850Sda tglobaladdr:$sym))]> {
  bits<5>  reg2;
  bits<16> sym;
  let isCodeGenOnly = 1;
  let Inst{31-16} = sym;
  let Inst{15-11} = reg2;
  let Inst{10-5}  = 0b110000;
  let Inst{4-0}   = 4;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

//===----------------------------------------------------------------------===//
// RH850G4MH FXU 128-bit FP-SIMD Instructions (+simd)
//===----------------------------------------------------------------------===//

let Predicates = [HasSIMD] in {

class InstRH_FXU3<bits<11> subop, string mnemonic, list<dag> pat = []>
    : InstRH32<(outs WR:$wreg3), (ins WR:$wreg2, WR:$wreg1),
               !strconcat(mnemonic, " $wreg1, $wreg2, $wreg3"), pat> {
  bits<5> wreg1;
  bits<5> wreg2;
  bits<5> wreg3;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = subop;
  let Inst{15-11} = wreg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = wreg1;
}

class InstRH_FXU3_V4F32<bits<11> subop, string mnemonic, SDNode OpNode>
    : InstRH_FXU3<subop, mnemonic,
                  [(set (v4f32 WR:$wreg3),
                        (OpNode (v4f32 WR:$wreg2), (v4f32 WR:$wreg1)))]>;

def ADDF_S4 : InstRH_FXU3_V4F32<0x5A4, "addf.s4", fadd>;
def SUBF_S4 : InstRH_FXU3_V4F32<0x5A6, "subf.s4", fsub>;
def MULF_S4 : InstRH_FXU3_V4F32<0x5A8, "mulf.s4", fmul>;
def MAXF_S4 : InstRH_FXU3_V4F32<0x5AA, "maxf.s4", fmaxnum>;
def MINF_S4 : InstRH_FXU3_V4F32<0x5AC, "minf.s4", fminnum>;
def DIVF_S4 : InstRH_FXU3_V4F32<0x5AE, "divf.s4", fdiv>;

def ADDRF_S4     : InstRH_FXU3<0x5B4, "addrf.s4">;
def SUBRF_S4     : InstRH_FXU3<0x5B6, "subrf.s4">;
def MULRF_S4     : InstRH_FXU3<0x5B8, "mulrf.s4">;
def MAXRF_S4     : InstRH_FXU3<0x5BA, "maxrf.s4">;
def MINRF_S4     : InstRH_FXU3<0x5BC, "minrf.s4">;
def ADDSUBF_S4   : InstRH_FXU3<0x5D0, "addsubf.s4">;
def SUBADDF_S4   : InstRH_FXU3<0x5D2, "subaddf.s4">;
def ADDSUBXF_S4  : InstRH_FXU3<0x5D4, "addsubxf.s4">;
def SUBADDXF_S4  : InstRH_FXU3<0x5D6, "subaddxf.s4">;
def ADDSUBNF_S4  : InstRH_FXU3<0x5D8, "addsubnf.s4">;
def SUBADDNF_S4  : InstRH_FXU3<0x5DA, "subaddnf.s4">;
def ADDSUBNXF_S4 : InstRH_FXU3<0x5DC, "addsubnxf.s4">;
def SUBADDNXF_S4 : InstRH_FXU3<0x5DE, "subaddnxf.s4">;
def ADDXF_S4     : InstRH_FXU3<0x5C4, "addxf.s4">;
def SUBXF_S4     : InstRH_FXU3<0x5C6, "subxf.s4">;
def MULXF_S4     : InstRH_FXU3<0x5C8, "mulxf.s4">;

class InstRH_FXU_FMA<bits<11> subop, string mnemonic, list<dag> pat>
    : InstRH32<(outs WR:$wreg3_out), (ins WR:$wreg1, WR:$wreg2, WR:$wreg3),
               !strconcat(mnemonic, " $wreg1, $wreg2, $wreg3"), pat> {
  bits<5> wreg1;
  bits<5> wreg2;
  bits<5> wreg3;
  let Constraints = "$wreg3_out = $wreg3";
  let Inst{31-27} = wreg3;
  let Inst{26-16} = subop;
  let Inst{15-11} = wreg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = wreg1;
}

def FMAF_S4 : InstRH_FXU_FMA<0x4C0, "fmaf.s4",
    [(set (v4f32 WR:$wreg3_out),
          (fma (v4f32 WR:$wreg1), (v4f32 WR:$wreg2), (v4f32 WR:$wreg3)))]>;
def FMSF_S4 : InstRH_FXU_FMA<0x4C2, "fmsf.s4",
    [(set (v4f32 WR:$wreg3_out),
          (fma (v4f32 WR:$wreg1), (v4f32 WR:$wreg2), (fneg (v4f32 WR:$wreg3))))]>;
def FNMAF_S4 : InstRH_FXU_FMA<0x4C4, "fnmaf.s4",
    [(set (v4f32 WR:$wreg3_out),
          (fneg (fma (v4f32 WR:$wreg1), (v4f32 WR:$wreg2), (v4f32 WR:$wreg3))))]>;
def FNMSF_S4 : InstRH_FXU_FMA<0x4C6, "fnmsf.s4",
    [(set (v4f32 WR:$wreg3_out),
          (fneg (fma (v4f32 WR:$wreg1), (v4f32 WR:$wreg2), (fneg (v4f32 WR:$wreg3)))))]>;

class InstRH_FXU2<bits<5> op5, string mnemonic, list<dag> pat = []>
    : InstRH32<(outs WR:$wreg3), (ins WR:$wreg2),
               !strconcat(mnemonic, " $wreg2, $wreg3"), pat> {
  bits<5> wreg2;
  bits<5> wreg3;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0x5A0;
  let Inst{15-11} = wreg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = op5;
}

def MOVV_W4   : InstRH_FXU2<0b11110, "movv.w4">;
def ABSF_S4   : InstRH_FXU2<0b10000, "absf.s4", [(set (v4f32 WR:$wreg3), (fabs (v4f32 WR:$wreg2)))]>;
def NEGF_S4   : InstRH_FXU2<0b10001, "negf.s4", [(set (v4f32 WR:$wreg3), (fneg (v4f32 WR:$wreg2)))]>;
def SQRTF_S4  : InstRH_FXU2<0b10010, "sqrtf.s4", [(set (v4f32 WR:$wreg3), (fsqrt (v4f32 WR:$wreg2)))]>;
def RECIPF_S4 : InstRH_FXU2<0b10011, "recipf.s4">;
def RSQRTF_S4 : InstRH_FXU2<0b10100, "rsqrtf.s4">;
def ROUNDF_SW4  : InstRH_FXU2<0b00000, "roundf.sw4">;
def ROUNDF_SUW4 : InstRH_FXU2<0b00001, "roundf.suw4">;
def TRNCF_SW4   : InstRH_FXU2<0b00010, "trncf.sw4", [(set (v4i32 WR:$wreg3), (fp_to_sint (v4f32 WR:$wreg2)))]>;
def TRNCF_SUW4  : InstRH_FXU2<0b00011, "trncf.suw4", [(set (v4i32 WR:$wreg3), (fp_to_uint (v4f32 WR:$wreg2)))]>;
def CEILF_SW4   : InstRH_FXU2<0b00100, "ceilf.sw4">;
def CEILF_SUW4  : InstRH_FXU2<0b00101, "ceilf.suw4">;
def FLOORF_SW4  : InstRH_FXU2<0b00110, "floorf.sw4">;
def FLOORF_SUW4 : InstRH_FXU2<0b00111, "floorf.suw4">;
def CVTF_SW4    : InstRH_FXU2<0b01000, "cvtf.sw4">;
def CVTF_SUW4   : InstRH_FXU2<0b01001, "cvtf.suw4">;
def CVTF_WS4    : InstRH_FXU2<0b01010, "cvtf.ws4", [(set (v4f32 WR:$wreg3), (sint_to_fp (v4i32 WR:$wreg2)))]>;
def CVTF_UWS4   : InstRH_FXU2<0b01011, "cvtf.uws4", [(set (v4f32 WR:$wreg3), (uint_to_fp (v4i32 WR:$wreg2)))]>;
def CVTF_HS4    : InstRH_FXU2<0b01100, "cvtf.hs4">;
def CVTF_SH4    : InstRH_FXU2<0b01101, "cvtf.sh4">;

def CMPF_S4 : InstRH32<(outs WR:$wreg3), (ins fcond4:$fcond, WR:$wreg1, WR:$wreg2),
                       "cmpf.s4 $fcond, $wreg1, $wreg2, $wreg3", []> {
  bits<4> fcond;
  bits<5> wreg1;
  bits<5> wreg2;
  bits<5> wreg3;
  let Inst{31-27} = wreg3;
  let Inst{26-21} = 0b101100;
  let Inst{20-17} = fcond;
  let Inst{16}    = 0;
  let Inst{15-11} = wreg2;
  let Inst{10-5}  = 0b111111;
  let Inst{4-0}   = wreg1;
}

def FLPV_S4 : InstRH32<(outs WR:$wreg3), (ins uimm2:$imm2, WR:$wreg2),
                       "flpv.s4 $imm2, $wreg2, $wreg3", []> {
  bits<2> imm2;
  bits<5> wreg2;
  bits<5> wreg3;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0x5A0;
  let Inst{15-11} = wreg2;
  let Inst{10-2}  = 0b111111110;
  let Inst{1-0}   = imm2;
}

let Defs = [PSW] in
def TRFSRV_W4 : InstRH32<(outs), (ins uimm3:$imm3, WR:$wreg2),
                         "trfsrv.w4 $imm3, $wreg2", []> {
  bits<3> imm3;
  bits<5> wreg2;
  let Inst{31-30} = 0b00;
  let Inst{29-27} = imm3;
  let Inst{26-16} = 0x5A0;
  let Inst{15-11} = wreg2;
  let Inst{10-0}  = 0b11111111111;
}

def CMOVF_W4 : InstRH48<(outs WR:$wreg3),
                        (ins WR:$wreg4, WR:$wreg1, WR:$wreg2),
                        "cmovf.w4 $wreg4, $wreg1, $wreg2, $wreg3", []> {
  bits<5> wreg4;
  bits<5> wreg1;
  bits<5> wreg2;
  bits<5> wreg3;
  let Inst{47-43} = wreg2;
  let Inst{42-37} = 0b000000;
  let Inst{36-32} = wreg4;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0b11000011101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = wreg1;
}

def SHFLV_W4 : InstRH48<(outs WR:$wreg3),
                        (ins uimm12:$imm12, WR:$wreg1, WR:$wreg2),
                        "shflv.w4 $imm12, $wreg1, $wreg2, $wreg3", []> {
  bits<12> imm12;
  bits<5>  wreg1;
  bits<5>  wreg2;
  bits<5>  wreg3;
  let Inst{47-43} = wreg2;
  let Inst{42-32} = imm12{10-0};
  let Inst{31-27} = wreg3;
  let Inst{26-22} = 0b11010;
  let Inst{21}    = imm12{11};
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = wreg1;
}

let mayLoad = 1 in {
def LDV_QW : InstRH48<(outs WR:$wreg3), (ins GPR:$reg1, simm16:$disp),
                      "ldv.qw $disp[$reg1], $wreg3", []> {
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-36} = disp{15-4};
  let Inst{35-32} = 0b0000;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0b01010011101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def LDV_DW : InstRH48<(outs WR:$wreg3),
                      (ins uimm2:$imm2, GPR:$reg1, simm16:$disp),
                      "ldv.dw $imm2, $disp[$reg1], $wreg3", []> {
  bits<2>  imm2;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-35} = disp{15-3};
  let Inst{34-32} = 0b000;
  let Inst{31-27} = wreg3;
  let Inst{26-23} = 0b0110;
  let Inst{22-21} = imm2;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def LDV_DW_LANE : InstRH48<(outs WR:$wreg3),
                           (ins WR:$wreg3_in, uimm2:$imm2, GPR:$reg1, simm16:$disp),
                           "ldv.dw $imm2, $disp[$reg1], $wreg3", []> {
  bits<2>  imm2;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let isCodeGenOnly = 1;
  let Constraints = "$wreg3 = $wreg3_in";
  let Inst{47-35} = disp{15-3};
  let Inst{34-32} = 0b000;
  let Inst{31-27} = wreg3;
  let Inst{26-23} = 0b0110;
  let Inst{22-21} = imm2;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def LDV_W : InstRH48<(outs WR:$wreg3),
                     (ins uimm4:$imm4, GPR:$reg1, simm16:$disp),
                     "ldv.w $imm4, $disp[$reg1], $wreg3", []> {
  bits<4>  imm4;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-34} = disp{15-2};
  let Inst{33-32} = 0b00;
  let Inst{31-27} = wreg3;
  let Inst{26-25} = 0b00;
  let Inst{24-21} = imm4;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def LDV_W_LANE : InstRH48<(outs WR:$wreg3),
                          (ins WR:$wreg3_in, uimm4:$imm4, GPR:$reg1, simm16:$disp),
                          "ldv.w $imm4, $disp[$reg1], $wreg3", []> {
  bits<4>  imm4;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let isCodeGenOnly = 1;
  let Constraints = "$wreg3 = $wreg3_in";
  let Inst{47-34} = disp{15-2};
  let Inst{33-32} = 0b00;
  let Inst{31-27} = wreg3;
  let Inst{26-25} = 0b00;
  let Inst{24-21} = imm4;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def LDVZ_H4 : InstRH48<(outs WR:$wreg3), (ins GPR:$reg1, simm16:$disp),
                       "ldvz.h4 $disp[$reg1], $wreg3", []> {
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-35} = disp{15-3};
  let Inst{34-32} = 0b000;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0b01111011101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}
} // mayLoad = 1

let mayStore = 1 in {
def STV_QW : InstRH48<(outs), (ins WR:$wreg3, GPR:$reg1, simm16:$disp),
                      "stv.qw $wreg3, $disp[$reg1]", []> {
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-36} = disp{15-4};
  let Inst{35-32} = 0b0000;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0b01010111101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def STV_DW : InstRH48<(outs), (ins uimm1:$imm1, WR:$wreg3, GPR:$reg1, simm16:$disp),
                      "stv.dw $imm1, $wreg3, $disp[$reg1]", []> {
  bits<1>  imm1;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-35} = disp{15-3};
  let Inst{34-32} = 0b000;
  let Inst{31-27} = wreg3;
  let Inst{26-22} = 0b01110;
  let Inst{21}    = imm1;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def STV_W : InstRH48<(outs), (ins uimm2:$imm2, WR:$wreg3, GPR:$reg1, simm16:$disp),
                     "stv.w $imm2, $wreg3, $disp[$reg1]", []> {
  bits<2>  imm2;
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-34} = disp{15-2};
  let Inst{33-32} = 0b00;
  let Inst{31-27} = wreg3;
  let Inst{26-23} = 0b0100;
  let Inst{22-21} = imm2;
  let Inst{20-16} = 0b11101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}

def STVZ_H4 : InstRH48<(outs), (ins WR:$wreg3, GPR:$reg1, simm16:$disp),
                       "stvz.h4 $wreg3, $disp[$reg1]", []> {
  bits<5>  reg1;
  bits<5>  wreg3;
  bits<16> disp;
  let Inst{47-35} = disp{15-3};
  let Inst{34-32} = 0b000;
  let Inst{31-27} = wreg3;
  let Inst{26-16} = 0b01111111101;
  let Inst{15-5}  = 0b00000111101;
  let Inst{4-0}   = reg1;
}
} // mayStore = 1

def : Pat<(v4f32 (bitconvert (v4i32 WR:$src))),
          (COPY_TO_REGCLASS WR:$src, WR)>;
def : Pat<(v4i32 (bitconvert (v4f32 WR:$src))),
          (COPY_TO_REGCLASS WR:$src, WR)>;

} // Predicates = [HasSIMD]

//===----------------------------------------------------------------------===//
// RH850 Target Intrinsic Patterns
//===----------------------------------------------------------------------===//

def : Pat<(int_rh850_set1 GPR:$ptr, uimm3_timm:$bit3),
          (SET1_imm uimm3_timm:$bit3, GPR:$ptr, 0)>;
def : Pat<(int_rh850_set1 (add GPR:$ptr, simm16_imm:$disp), uimm3_timm:$bit3),
          (SET1_imm uimm3_timm:$bit3, GPR:$ptr, simm16_imm:$disp)>;
def : Pat<(int_rh850_clr1 GPR:$ptr, uimm3_timm:$bit3),
          (CLR1_imm uimm3_timm:$bit3, GPR:$ptr, 0)>;
def : Pat<(int_rh850_clr1 (add GPR:$ptr, simm16_imm:$disp), uimm3_timm:$bit3),
          (CLR1_imm uimm3_timm:$bit3, GPR:$ptr, simm16_imm:$disp)>;
def : Pat<(int_rh850_not1 GPR:$ptr, uimm3_timm:$bit3),
          (NOT1_imm uimm3_timm:$bit3, GPR:$ptr, 0)>;
def : Pat<(int_rh850_not1 (add GPR:$ptr, simm16_imm:$disp), uimm3_timm:$bit3),
          (NOT1_imm uimm3_timm:$bit3, GPR:$ptr, simm16_imm:$disp)>;

def : Pat<(int_rh850_caxi GPR:$ptr, GPR:$cmp, GPR:$newval),
          (CAXI GPR:$ptr, GPR:$cmp, GPR:$newval)>;
def : Pat<(int_rh850_ldlw GPR:$ptr), (LDL_W GPR:$ptr)>;
def : Pat<(int_rh850_stcw GPR:$ptr, GPR:$val), (STC_W GPR:$val, GPR:$ptr)>;

def : Pat<(int_rh850_stsr uimm5_timm:$regID, uimm5_timm:$selID),
          (STSR uimm5_timm:$regID, uimm5_timm:$selID)>;
def : Pat<(int_rh850_ldsr GPR:$val, uimm5_timm:$regID, uimm5_timm:$selID),
          (LDSR GPR:$val, uimm5_timm:$regID, uimm5_timm:$selID)>;

def : Pat<(int_rh850_di), (DI)>;
def : Pat<(int_rh850_ei), (EI)>;
def : Pat<(int_rh850_synci), (SYNCI)>;
def : Pat<(int_rh850_syncm), (SYNCM)>;
def : Pat<(int_rh850_syncp), (SYNCP)>;
def : Pat<(int_rh850_synce), (SYNCE)>;
def : Pat<(int_rh850_cll), (CLL)>;
def : Pat<(int_rh850_nop), (NOP16)>;
def : Pat<(int_rh850_halt), (HALT)>;
def : Pat<(int_rh850_snooze), (SNOOZE)>;

def : Pat<(int_rh850_bsw GPR:$v), (BSW32_r GPR:$v)>;
def : Pat<(int_rh850_bsh GPR:$v), (BSH32_r GPR:$v)>;
def : Pat<(int_rh850_hsw GPR:$v), (HSW32_r GPR:$v)>;
def : Pat<(int_rh850_hsh GPR:$v), (HSH32_r GPR:$v)>;
def : Pat<(int_rh850_sch0r GPR:$v), (SCH0R32_r GPR:$v)>;
def : Pat<(int_rh850_sch1r GPR:$v), (SCH1R32_r GPR:$v)>;
def : Pat<(int_rh850_sch0l GPR:$v), (SCH0L32_r GPR:$v)>;
def : Pat<(int_rh850_sch1l GPR:$v), (SCH1L32_r GPR:$v)>;
def : Pat<(int_rh850_satadd GPR:$a, GPR:$b), (SATADD32_rrr GPR:$a, GPR:$b)>;
def : Pat<(int_rh850_satsub GPR:$a, GPR:$b), (SATSUB32_rrr GPR:$a, GPR:$b)>;
