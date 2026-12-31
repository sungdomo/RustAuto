//===-- TriCoreInstrInfo.td - TriCore Instructions ---------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "TriCoreInstrFormats.td"

defm : RemapAllTargetPseudoPointerOperands<AddrRegs>;

def TriCoreRetGlue : SDNode<"TriCoreISD::RET_GLUE", SDTNone,
                            [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def SDT_TriCoreCall : SDTypeProfile<0, -1, [SDTCisVT<0, i32>]>;
def TriCoreCall : SDNode<"TriCoreISD::CALL", SDT_TriCoreCall,
                         [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue,
                          SDNPVariadic]>;
def TriCoreCallInd : SDNode<"TriCoreISD::CALL_IND", SDT_TriCoreCall,
                            [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue,
                             SDNPVariadic]>;
def TriCoreTailCall : SDNode<"TriCoreISD::TAIL_CALL", SDT_TriCoreCall,
                             [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;
def TriCoreTailCallInd : SDNode<"TriCoreISD::TAIL_CALL_IND", SDT_TriCoreCall,
                                [SDNPHasChain, SDNPOptInGlue, SDNPVariadic]>;

def HasTC162 : Predicate<"Subtarget->hasTC162()">,
               AssemblerPredicate<(all_of FeatureTC162)>;
def HasTC18  : Predicate<"Subtarget->hasTC18()">,
               AssemblerPredicate<(all_of FeatureTC18)>;
def HasFPU   : Predicate<"Subtarget->hasFPU()">,
               AssemblerPredicate<(all_of FeatureFPU)>;
def HasDFPU  : Predicate<"Subtarget->hasDFPU()">,
               AssemblerPredicate<(all_of FeatureDFPU)>;
def HasHV    : Predicate<"Subtarget->hasHV()">,
               AssemblerPredicate<(all_of FeatureHV)>;
def OptForSize : Predicate<"CurDAG->shouldOptForSize()">;

def SDT_TriCoreFCmp : SDTypeProfile<1, 2, [SDTCisVT<0, i32>,
                                           SDTCisVT<1, f32>,
                                           SDTCisVT<2, f32>]>;
def TriCoreFCmp : SDNode<"TriCoreISD::FCMP", SDT_TriCoreFCmp>;

def SDT_TriCoreDFCmp : SDTypeProfile<1, 2, [SDTCisVT<0, i32>,
                                            SDTCisVT<1, f64>,
                                            SDTCisVT<2, f64>]>;
def TriCoreDFCmp : SDNode<"TriCoreISD::DFCMP", SDT_TriCoreDFCmp>;

def SDT_TriCoreSetCC : SDTypeProfile<1, 3, [SDTCisVT<0, i32>,
                                            SDTCisVT<1, i32>,
                                            SDTCisVT<2, i32>,
                                            SDTCisVT<3, i32>]>;
def TriCoreSetCC : SDNode<"TriCoreISD::SETCC", SDT_TriCoreSetCC>;

def SDT_TriCoreHiLo : SDTypeProfile<1, 1, [SDTCisVT<0, i32>, SDTCisVT<1, i32>]>;
def TriCoreHi : SDNode<"TriCoreISD::HI", SDT_TriCoreHiLo>;
def TriCoreLo : SDNode<"TriCoreISD::LO", SDT_TriCoreHiLo>;
def TriCoreSDA : SDNode<"TriCoreISD::SDA", SDT_TriCoreHiLo>;
def TriCoreSDA2 : SDNode<"TriCoreISD::SDA2", SDT_TriCoreHiLo>;
def TriCoreSDA3 : SDNode<"TriCoreISD::SDA3", SDT_TriCoreHiLo>;
def TriCoreSDA4 : SDNode<"TriCoreISD::SDA4", SDT_TriCoreHiLo>;
def TriCoreABS18 : SDNode<"TriCoreISD::ABS18", SDT_TriCoreHiLo>;

def SDT_TriCoreCallSeqStart : SDCallSeqStart<[SDTCisVT<0, i32>,
                                              SDTCisVT<1, i32>]>;
def SDT_TriCoreCallSeqEnd   : SDCallSeqEnd<[SDTCisVT<0, i32>,
                                            SDTCisVT<1, i32>]>;
def callseq_start : SDNode<"ISD::CALLSEQ_START", SDT_TriCoreCallSeqStart,
                           [SDNPHasChain, SDNPOutGlue]>;
def callseq_end   : SDNode<"ISD::CALLSEQ_END", SDT_TriCoreCallSeqEnd,
                           [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue]>;

def simm4  : Operand<i32> {
  let DecoderMethod = "decodeSimm4";
}
def simm9  : Operand<i32> {
  let DecoderMethod = "decodeSimm9";
}
def simm16 : Operand<i32> {
  let DecoderMethod = "decodeSimm16";
}
def simm10 : Operand<i32> {
  let DecoderMethod = "decodeSimm10";
}
def uimm1  : Operand<i32>;
def uimm2  : Operand<i32>;
def uimm3  : Operand<i32>;
def uimm4  : Operand<i32>;
def uimm5  : Operand<i32>;
def uimm8  : Operand<i32>;
def uimm9  : Operand<i32>;
def uimm10_4 : Operand<i32> {
  let EncoderMethod = "getScaled4OpValue";
  let DecoderMethod = "decodeUimm10_4";
}
def uimm6_4 : Operand<i32> {
  let EncoderMethod = "getScaled4_4OpValue";
  let DecoderMethod = "decodeUimm6_4";
}
def uimm5_2 : Operand<i32> {
  let EncoderMethod = "getScaled2_4OpValue";
  let DecoderMethod = "decodeUimm5_2";
}
def uimm16 : Operand<i32>;
def abs18 : Operand<i32> {
  let EncoderMethod = "getAbs18OpValue";
  let DecoderMethod = "decodeAbs18";
}

def brtarget4u : Operand<OtherVT> {
  let EncoderMethod = "getBranch4uTargetOpValue";
  let DecoderMethod = "decodeBrTarget4u";
}

def brtarget8 : Operand<OtherVT> {
  let EncoderMethod = "getBranch8TargetOpValue";
  let DecoderMethod = "decodeBrTarget8";
}
def loop4 : Operand<OtherVT> {
  let EncoderMethod = "getLoop4TargetOpValue";
  let DecoderMethod = "decodeLoop4";
}
def brtarget15 : Operand<OtherVT> {
  let EncoderMethod = "getBranch15TargetOpValue";
  let DecoderMethod = "decodeBrTarget15";
}
def brtarget24 : Operand<OtherVT> {
  let EncoderMethod = "getBranch24TargetOpValue";
  let DecoderMethod = "decodeBrTarget24";
}
def calltarget24 : Operand<i32> {
  let EncoderMethod = "getBranch24TargetOpValue";
  let DecoderMethod = "decodeBrTarget24";
}
def hi16sym : Operand<i32> {
  let EncoderMethod = "getHi16OpValue";
}
def lo16sym : Operand<i32> {
  let EncoderMethod = "getLo16OpValue";
}
def bollo16sym : Operand<i32> {
  let EncoderMethod = "getBolLo16OpValue";
}
def sda16sym : Operand<i32> {
  let EncoderMethod = "getSda16OpValue";
}
def sda16a1sym : Operand<i32> {
  let EncoderMethod = "getSda16A1OpValue";
}
def sda16a8sym : Operand<i32> {
  let EncoderMethod = "getSda16A8OpValue";
}
def sda16a9sym : Operand<i32> {
  let EncoderMethod = "getSda16A9OpValue";
}
def abs18sym : Operand<i32> {
  let EncoderMethod = "getAbs18SymOpValue";
  let DecoderMethod = "decodeAbs18";
}

def simm4_imm  : ImmLeaf<i32, [{ return isInt<4>(Imm); }]>;
def simm9_imm  : ImmLeaf<i32, [{ return isInt<9>(Imm); }]>;
def simm10_imm : ImmLeaf<i32, [{ return isInt<10>(Imm); }]>;
def simm16_imm : ImmLeaf<i32, [{ return isInt<16>(Imm); }]>;
def uimm2_imm  : ImmLeaf<i32, [{ return isUInt<2>(Imm); }]>;
def uimm4_imm  : ImmLeaf<i32, [{ return isUInt<4>(Imm); }]>;
def uimm5_imm  : ImmLeaf<i32, [{ return isUInt<5>(Imm); }]>;
def uimm9_imm  : ImmLeaf<i32, [{ return isUInt<9>(Imm); }]>;
def uimm5_timm  : TImmLeaf<i32, [{ return isUInt<5>(Imm); }]>;
def uimm8_timm  : TImmLeaf<i32, [{ return isUInt<8>(Imm); }]>;
def uimm9_timm  : TImmLeaf<i32, [{ return isUInt<9>(Imm); }]>;
def uimm16_timm : TImmLeaf<i32, [{ return isUInt<16>(Imm); }]>;

def NEG_IMM : SDNodeXForm<imm, [{
  int64_t Val = -static_cast<int64_t>(N->getSExtValue());
  return CurDAG->getSignedTargetConstant(Val, SDLoc(N), MVT::i32);
}]>;

def fi_base : ComplexPattern<i32, 1, "SelectFIBase", [frameindex], []>;
def seteq_cc : ImmLeaf<i32, [{ return Imm == ISD::SETEQ; }]>;
def setne_cc : ImmLeaf<i32, [{ return Imm == ISD::SETNE; }]>;
def bool01_cond : ComplexPattern<i32, 1, "SelectBool01", [], []>;

def HI16 : SDNodeXForm<imm, [{
  uint32_t Val = static_cast<uint32_t>(N->getZExtValue());
  return CurDAG->getTargetConstant(((Val + 0x8000) >> 16) & 0xFFFF,
                                   SDLoc(N), MVT::i32);
}]>;

def LO16 : SDNodeXForm<imm, [{
  int32_t Low = static_cast<int16_t>(N->getZExtValue() & 0xFFFF);
  return CurDAG->getSignedTargetConstant(Low, SDLoc(N), MVT::i32);
}]>;

//===----------------------------------------------------------------------===//
// Pseudo Instructions
//===----------------------------------------------------------------------===//

let Defs = [A10], Uses = [A10], isPseudo = 1 in {
def ADJCALLSTACKDOWN : InstTC16<(outs), (ins simm16:$amt1, simm16:$amt2),
                                "# ADJCALLSTACKDOWN $amt1, $amt2",
                                [(callseq_start timm:$amt1, timm:$amt2)]> {
  let Inst{15-0} = 0;
}
def ADJCALLSTACKUP : InstTC16<(outs), (ins simm16:$amt1, simm16:$amt2),
                              "# ADJCALLSTACKUP $amt1, $amt2",
                              [(callseq_end timm:$amt1, timm:$amt2)]> {
  let Inst{15-0} = 0;
}
}

//===----------------------------------------------------------------------===//
// 16-bit Core Instructions
//===----------------------------------------------------------------------===//

def NOP16 : InstTC16<(outs), (ins), "nop", []> {
  let Inst{15-0} = 0x0000;
  let hasSideEffects = 1;
}

def DEBUG16 : InstTC16<(outs), (ins), "debug", [(trap)]> {
  let Inst{15-0} = 0x00A0;
  let hasSideEffects = 1;
}

def RET16 : InstTC16<(outs), (ins), "ret", [(TriCoreRetGlue)]> {
  let Inst{15-0} = 0x9000;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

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
  let hasSideEffects = 0;
}

def MOV16_rr : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs),
                        "mov $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x02;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

def MOV_AA16 : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs),
                        "mov.aa $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x40;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

def MOV_A16_rd : InstTC16<(outs AddrRegs:$rd), (ins DataRegs:$rs),
                          "mov.a $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x60;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

def MOV_A16_ri : InstTC16<(outs AddrRegs:$rd), (ins uimm4:$imm4),
                          "mov.a $rd, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Inst{7-0}   = 0xA0;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
  let hasSideEffects = 0;
}

let Defs = [A10], Uses = [A10] in
def SUB_A16_sp : InstTC16<(outs), (ins uimm8:$imm8),
                          "sub.a a10, $imm8", []> {
  bits<8> imm8;
  let Inst{7-0}  = 0x20;
  let Inst{15-8} = imm8;
  let hasSideEffects = 0;
}

def SH16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                       "sh $rd, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x06;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let hasSideEffects = 0;
}

def SHA16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                        "sha $rd, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Defs = [PSW];
  let Inst{7-0}   = 0x86;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let hasSideEffects = 0;
}

def BISR16 : InstTC16<(outs), (ins uimm8:$imm8), "bisr $imm8", []> {
  bits<8> imm8;
  let Inst{7-0}  = 0xE0;
  let Inst{15-8} = imm8;
  let hasSideEffects = 1;
}

let Uses = [D15] in {
def CMOV16_rr : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                         "cmov $rd, d15, $rs2", []> {
  bits<4> rd;
  bits<4> rs2;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x2A;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs2;
  let hasSideEffects = 0;
}

def CMOVN16_rr : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                          "cmovn $rd, d15, $rs2", []> {
  bits<4> rd;
  bits<4> rs2;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x6A;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs2;
  let hasSideEffects = 0;
}

def CMOV16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                         "cmov $rd, d15, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0xAA;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let hasSideEffects = 0;
}

def CADD16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                         "cadd $rd, d15, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x8A;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let hasSideEffects = 0;
}

def CADDN16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                          "caddn $rd, d15, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0xCA;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
  let hasSideEffects = 0;
}
} // Uses = [D15]

let Predicates = [OptForSize], AddedComplexity = 2, hasSideEffects = 0 in {
class InstTC16_ALU2<bits<8> op1, string mnemonic, SDNode OpNode>
    : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs2"),
               [(set (i32 DataRegs:$rd),
                     (OpNode (i32 DataRegs:$rs1), (i32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs2;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs2;
}

def ADD16_rr : InstTC16_ALU2<0x42, "add", add>;
def SUB16_rr : InstTC16_ALU2<0xA2, "sub", sub>;
def MUL16_rr : InstTC16_ALU2<0xE2, "mul", mul>;
def AND16_rr : InstTC16_ALU2<0x26, "and", and>;
def OR16_rr  : InstTC16_ALU2<0xA6, "or",  or>;
def XOR16_rr : InstTC16_ALU2<0xC6, "xor", xor>;

def RSUB16_r : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                        "rsub $rd",
                        [(set (i32 DataRegs:$rd), (sub 0, (i32 DataRegs:$rs1)))]> {
  bits<4> rd;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x32;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x5;
}

def NOT16_r : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                       "not $rd",
                       [(set (i32 DataRegs:$rd), (xor (i32 DataRegs:$rs1), -1))]> {
  bits<4> rd;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x46;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x0;
}

def ADD16_ri : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm4:$imm4),
                        "add $rd, $imm4",
                        [(set (i32 DataRegs:$rd),
                              (add (i32 DataRegs:$rs1), simm4_imm:$imm4))]> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0xC2;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
}

def LD16_w : InstTC16<(outs DataRegs:$rd), (ins AddrRegs:$rs1),
                      "ld.w $rd, [$rs1]", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x54;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let mayLoad = 1;
}

def LD16_bu : InstTC16<(outs DataRegs:$rd), (ins AddrRegs:$rs1),
                       "ld.bu $rd, [$rs1]", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x14;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let mayLoad = 1;
}

def LD16_h : InstTC16<(outs DataRegs:$rd), (ins AddrRegs:$rs1),
                      "ld.h $rd, [$rs1]", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x94;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let mayLoad = 1;
}

def ST16_w : InstTC16<(outs), (ins AddrRegs:$rs1, DataRegs:$rs2),
                      "st.w [$rs1], $rs2", []> {
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x74;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let mayStore = 1;
}

def ST16_b : InstTC16<(outs), (ins AddrRegs:$rs1, DataRegs:$rs2),
                      "st.b [$rs1], $rs2", []> {
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x34;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let mayStore = 1;
}

def ST16_h : InstTC16<(outs), (ins AddrRegs:$rs1, DataRegs:$rs2),
                      "st.h [$rs1], $rs2", []> {
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0xB4;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let mayStore = 1;
}

class InstTC16_LD_PostInc<bits<8> op, string mnemonic,
                          RegisterClass RC = DataRegs>
    : InstTC16<(outs RC:$rd, AddrRegs:$wb), (ins AddrRegs:$rs1),
               !strconcat(mnemonic, " $rd, [$rs1+]"), []> {
  bits<4> rd;
  bits<4> rs1;
  let Constraints = "$rs1 = $wb";
  let Inst{7-0}   = op;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstTC16_ST_PostInc<bits<8> op, string mnemonic,
                          RegisterClass RC = DataRegs>
    : InstTC16<(outs AddrRegs:$wb), (ins AddrRegs:$rs1, RC:$rs2),
               !strconcat(mnemonic, " [$rs1+], $rs2"), []> {
  bits<4> rs1;
  bits<4> rs2;
  let Constraints = "$rs1 = $wb";
  let Inst{7-0}   = op;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD16_w_postinc  : InstTC16_LD_PostInc<0x44, "ld.w">;
def LD16_bu_postinc : InstTC16_LD_PostInc<0x04, "ld.bu">;
def LD16_h_postinc  : InstTC16_LD_PostInc<0x84, "ld.h">;
def LD16_a_postinc  : InstTC16_LD_PostInc<0xC4, "ld.a", AddrRegs>;

def ST16_w_postinc  : InstTC16_ST_PostInc<0x64, "st.w">;
def ST16_b_postinc  : InstTC16_ST_PostInc<0x24, "st.b">;
def ST16_h_postinc  : InstTC16_ST_PostInc<0xA4, "st.h">;
def ST16_a_postinc  : InstTC16_ST_PostInc<0xE4, "st.a", AddrRegs>;

let Uses = [A10], Defs = [D15], mayLoad = 1, hasSideEffects = 0 in
def LD16_w_sp : InstTC16<(outs), (ins uimm10_4:$off),
                         "ld.w d15, [a10]$off", []> {
  bits<8> off;
  let Inst{7-0}  = 0x58;
  let Inst{15-8} = off;
}

let Uses = [A10, D15], mayStore = 1, hasSideEffects = 0 in
def ST16_w_sp : InstTC16<(outs), (ins uimm10_4:$off),
                         "st.w [a10]$off, d15", []> {
  bits<8> off;
  let Inst{7-0}  = 0x78;
  let Inst{15-8} = off;
}

let Uses = [A10], Defs = [A15], mayLoad = 1, hasSideEffects = 0 in
def LD16_a_sp : InstTC16<(outs), (ins uimm10_4:$off),
                         "ld.a a15, [a10]$off", []> {
  bits<8> off;
  let Inst{7-0}  = 0xD8;
  let Inst{15-8} = off;
}

let Uses = [A10, A15], mayStore = 1, hasSideEffects = 0 in
def ST16_a_sp : InstTC16<(outs), (ins uimm10_4:$off),
                         "st.a [a10]$off, a15", []> {
  bits<8> off;
  let Inst{7-0}  = 0xF8;
  let Inst{15-8} = off;
}

let Uses = [A15], mayLoad = 1, hasSideEffects = 0 in {
def LD16_w_a15 : InstTC16<(outs DataRegs:$rd), (ins uimm6_4:$off),
                          "ld.w $rd, [a15]$off", []> {
  bits<4> rd;
  bits<4> off;
  let Inst{7-0}   = 0x48;
  let Inst{11-8}  = rd;
  let Inst{15-12} = off;
}
def LD16_bu_a15 : InstTC16<(outs DataRegs:$rd), (ins uimm4:$off),
                           "ld.bu $rd, [a15]$off", []> {
  bits<4> rd;
  bits<4> off;
  let Inst{7-0}   = 0x08;
  let Inst{11-8}  = rd;
  let Inst{15-12} = off;
}
def LD16_h_a15 : InstTC16<(outs DataRegs:$rd), (ins uimm5_2:$off),
                          "ld.h $rd, [a15]$off", []> {
  bits<4> rd;
  bits<4> off;
  let Inst{7-0}   = 0x88;
  let Inst{11-8}  = rd;
  let Inst{15-12} = off;
}
def LD16_a_a15 : InstTC16<(outs AddrRegs:$rd), (ins uimm6_4:$off),
                          "ld.a $rd, [a15]$off", []> {
  bits<4> rd;
  bits<4> off;
  let Inst{7-0}   = 0xC8;
  let Inst{11-8}  = rd;
  let Inst{15-12} = off;
}
} // Uses = [A15], mayLoad = 1

let Uses = [A15], mayStore = 1, hasSideEffects = 0 in {
def ST16_w_a15 : InstTC16<(outs), (ins uimm6_4:$off, DataRegs:$rs),
                          "st.w [a15]$off, $rs", []> {
  bits<4> off;
  bits<4> rs;
  let Inst{7-0}   = 0x68;
  let Inst{11-8}  = rs;
  let Inst{15-12} = off;
}
def ST16_b_a15 : InstTC16<(outs), (ins uimm4:$off, DataRegs:$rs),
                          "st.b [a15]$off, $rs", []> {
  bits<4> off;
  bits<4> rs;
  let Inst{7-0}   = 0x28;
  let Inst{11-8}  = rs;
  let Inst{15-12} = off;
}
def ST16_h_a15 : InstTC16<(outs), (ins uimm5_2:$off, DataRegs:$rs),
                          "st.h [a15]$off, $rs", []> {
  bits<4> off;
  bits<4> rs;
  let Inst{7-0}   = 0xA8;
  let Inst{11-8}  = rs;
  let Inst{15-12} = off;
}
def ST16_a_a15 : InstTC16<(outs), (ins uimm6_4:$off, AddrRegs:$rs),
                          "st.a [a15]$off, $rs", []> {
  bits<4> off;
  bits<4> rs;
  let Inst{7-0}   = 0xE8;
  let Inst{11-8}  = rs;
  let Inst{15-12} = off;
}
} // Uses = [A15], mayStore = 1

def JZ16_d : InstTC16<(outs), (ins DataRegs:$rs, brtarget4u:$disp),
                      "jz $rs, $disp", []> {
  bits<4> rs;
  bits<4> disp;
  let Inst{7-0}   = 0x76;
  let Inst{11-8}  = disp;
  let Inst{15-12} = rs;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JNZ16_d : InstTC16<(outs), (ins DataRegs:$rs, brtarget4u:$disp),
                       "jnz $rs, $disp", []> {
  bits<4> rs;
  bits<4> disp;
  let Inst{7-0}   = 0xF6;
  let Inst{11-8}  = disp;
  let Inst{15-12} = rs;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

let Uses = [D15] in {
def JZ16_d15 : InstTC16<(outs), (ins brtarget8:$disp),
                        "jz d15, $disp", []> {
  bits<8> disp;
  let Inst{7-0}  = 0x6E;
  let Inst{15-8} = disp;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JNZ16_d15 : InstTC16<(outs), (ins brtarget8:$disp),
                         "jnz d15, $disp", []> {
  bits<8> disp;
  let Inst{7-0}  = 0xEE;
  let Inst{15-8} = disp;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JZT16_d15 : InstTC16<(outs), (ins uimm4:$pos, brtarget4u:$disp),
                         "jz.t d15, $pos, $disp", []> {
  bits<4> pos;
  bits<4> disp;
  let Inst{7-0}   = 0x2E;
  let Inst{11-8}  = disp;
  let Inst{15-12} = pos;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JNZT16_d15 : InstTC16<(outs), (ins uimm4:$pos, brtarget4u:$disp),
                          "jnz.t d15, $pos, $disp", []> {
  bits<4> pos;
  bits<4> disp;
  let Inst{7-0}   = 0xAE;
  let Inst{11-8}  = disp;
  let Inst{15-12} = pos;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}
} // Uses = [D15]

let Defs = [D15], isAsCheapAsAMove = 1, isReMaterializable = 1,
    hasSideEffects = 0 in
def MOV16_d15_u8 : InstTC16<(outs), (ins uimm8:$imm8),
                            "mov d15, $imm8", []> {
  bits<8> imm8;
  let Inst{7-0}  = 0xDA;
  let Inst{15-8} = imm8;
}

def J16 : InstTC16<(outs), (ins brtarget8:$disp), "j $disp", []> {
  bits<8> disp;
  let Inst{7-0}  = 0x3C;
  let Inst{15-8} = disp;
  let isBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 0;
}

def LOOP16 : InstTC16<(outs), (ins AddrRegs:$ra, loop4:$disp),
                      "loop $ra, $disp", []> {
  bits<4> ra;
  bits<4> disp;
  let Inst{7-0}   = 0xFC;
  let Inst{11-8}  = disp;
  let Inst{15-12} = ra;
  let isBranch = 1;
  let isTerminator = 1;
}

def ADD_A16_rr : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs1, AddrRegs:$rs2),
                          "add.a $rd, $rs2", []> {
  bits<4> rd;
  bits<4> rs2;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0x30;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs2;
}

def ADD_A16_ri : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs1, simm4:$imm4),
                          "add.a $rd, $imm4", []> {
  bits<4> rd;
  bits<4> imm4;
  let Constraints = "$rd = $rs1";
  let Inst{7-0}   = 0xB0;
  let Inst{11-8}  = rd;
  let Inst{15-12} = imm4;
}

def LD16_a : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs1),
                      "ld.a $rd, [$rs1]", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0xD4;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let mayLoad = 1;
}

def ST16_a : InstTC16<(outs), (ins AddrRegs:$rs1, AddrRegs:$rs2),
                      "st.a [$rs1], $rs2", []> {
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0xF4;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let mayStore = 1;
}
} // Predicates = [OptForSize]

//===----------------------------------------------------------------------===//
// 32-bit Constants, Cross-Class Moves & Stack Address Generation
//===----------------------------------------------------------------------===//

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
  let hasSideEffects = 0;
}

def MOVH32_ri : InstTC32<(outs DataRegs:$rd), (ins simm16:$imm16),
                         "movh $rd, $imm16", []> {
  bits<4>  rd;
  bits<16> imm16;
  let Inst{7-0}   = 0x7B;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = imm16;
  let Inst{31-28} = rd;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
  let hasSideEffects = 0;
}

let isCodeGenOnly = 1 in
def MOVH32_sym : InstTC32<(outs DataRegs:$rd), (ins hi16sym:$sym),
                          "movh $rd, hi:$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0x7B;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = sym;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def ADDI32_ri : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm16:$imm16),
                         "addi $rd, $rs1, $imm16",
                         [(set DataRegs:$rd, (add DataRegs:$rs1, simm16_imm:$imm16))]> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> imm16;
  let Inst{7-0}   = 0x1B;
  let Inst{11-8}  = rs1;
  let Inst{27-12} = imm16;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

let isCodeGenOnly = 1 in
def ADDI32_sym : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, lo16sym:$sym),
                          "addi $rd, $rs1, lo:$sym", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> sym;
  let Inst{7-0}   = 0x1B;
  let Inst{11-8}  = rs1;
  let Inst{27-12} = sym;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

multiclass TriCoreSymPats<SDNode Node> {
  def : Pat<(TriCoreHi Node:$sym), (MOVH32_sym Node:$sym)>;
  def : Pat<(add DataRegs:$rs1, (TriCoreLo Node:$sym)),
            (ADDI32_sym DataRegs:$rs1, Node:$sym)>;
  def : Pat<(TriCoreLo Node:$sym),
            (ADDI32_sym (MOV16_ri 0), Node:$sym)>;
}

defm : TriCoreSymPats<tglobaladdr>;
defm : TriCoreSymPats<tconstpool>;
defm : TriCoreSymPats<texternalsym>;
defm : TriCoreSymPats<tblockaddress>;
defm : TriCoreSymPats<tjumptable>;

let AddedComplexity = -2 in
def : Pat<(i32 imm:$val),
          (ADDI32_ri (MOVH32_ri (HI16 imm:$val)), (LO16 imm:$val))>;

def MOV_A32_rd : InstTC32<(outs AddrRegs:$rd), (ins DataRegs:$rs),
                          "mov.a $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x01;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x63;
  let Inst{31-28} = rd;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

def MOV_D32_ra : InstTC32<(outs DataRegs:$rd), (ins AddrRegs:$rs),
                          "mov.d $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x01;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x4C;
  let Inst{31-28} = rd;
  let isAsCheapAsAMove = 1;
  let hasSideEffects = 0;
}

def LEA32 : InstTC32<(outs AddrRegs:$rd), (ins AddrRegs:$rs1, simm10:$off),
                     "lea $rd, [$rs1]$off", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<10> off;
  let Inst{7-0}   = 0x49;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = 0x28;
  let Inst{31-28} = off{9-6};
  let hasSideEffects = 0;
}

// TC1.8 Vol 2 p. 358: MOVH.A A[c], const16 (RLC format)
let isCodeGenOnly = 1, hasSideEffects = 0 in
def MOVH_A32_sym : InstTC32<(outs AddrRegs:$rd), (ins hi16sym:$sym),
                            "movh.a $rd, hi:$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0x91;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = sym;
  let Inst{31-28} = rd;
}

// TC1.8 Vol 2 p. 274: LEA A[a], [A[b]]off16 (BOL format)
let hasSideEffects = 0 in
def LEA32_bol : InstTC32<(outs AddrRegs:$rd), (ins AddrRegs:$rs1, simm16:$off),
                         "lea $rd, [$rs1]$off", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> off;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = off{15-10};
  let Inst{31-28} = off{9-6};
}

let isCodeGenOnly = 1, hasSideEffects = 0 in
def LEA32_bol_lo : InstTC32<(outs AddrRegs:$rd),
                            (ins AddrRegs:$rs1, bollo16sym:$sym),
                            "lea $rd, [$rs1]lo:$sym", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> sym;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
}

// A0-relative Small Data Area addressing (R_TRICORE_16SM).
let isCodeGenOnly = 1, Uses = [A0], hasSideEffects = 0 in
def LEA32_sda : InstTC32<(outs AddrRegs:$rd), (ins sda16sym:$sym),
                         "lea $rd, [a0]$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x0; // A0
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
}

def : Pat<(TriCoreSDA tglobaladdr:$sym),
          (MOV_D32_ra (LEA32_sda tglobaladdr:$sym))>;

// A1-relative Small Data Area addressing (R_TRICORE_16SB).
let isCodeGenOnly = 1, Uses = [A1], hasSideEffects = 0 in
def LEA32_sda_a1 : InstTC32<(outs AddrRegs:$rd), (ins sda16a1sym:$sym),
                            "lea $rd, [a1]$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x1; // A1
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
}

def : Pat<(TriCoreSDA2 tglobaladdr:$sym),
          (MOV_D32_ra (LEA32_sda_a1 tglobaladdr:$sym))>;

// A8-relative Small Data Area addressing (R_TRICORE_16S2).
let isCodeGenOnly = 1, Uses = [A8], hasSideEffects = 0 in
def LEA32_sda_a8 : InstTC32<(outs AddrRegs:$rd), (ins sda16a8sym:$sym),
                            "lea $rd, [a8]$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x8; // A8
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
}

def : Pat<(TriCoreSDA3 tglobaladdr:$sym),
          (MOV_D32_ra (LEA32_sda_a8 tglobaladdr:$sym))>;

// A9-relative Small Data Area addressing (R_TRICORE_16S3).
let isCodeGenOnly = 1, Uses = [A9], hasSideEffects = 0 in
def LEA32_sda_a9 : InstTC32<(outs AddrRegs:$rd), (ins sda16a9sym:$sym),
                            "lea $rd, [a9]$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0xD9;
  let Inst{11-8}  = rd;
  let Inst{15-12} = 0x9; // A9
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
}

def : Pat<(TriCoreSDA4 tglobaladdr:$sym),
          (MOV_D32_ra (LEA32_sda_a9 tglobaladdr:$sym))>;

// 18-bit absolute addressing for .zdata / .zbss (R_TRICORE_18ABS).
// TriCore ABS format: LEA A[a], off18 (opcode 0xC5, op2 = 0x0).
let isCodeGenOnly = 1, hasSideEffects = 0 in
def LEA32_abs : InstTC32<(outs AddrRegs:$rd), (ins abs18sym:$sym),
                         "lea $rd, $sym", []> {
  bits<4>  rd;
  bits<18> sym;
  let Inst{7-0}   = 0xC5;
  let Inst{11-8}  = rd;
  let Inst{15-12} = sym{17-14};
  let Inst{21-16} = sym{5-0};
  let Inst{23-22} = sym{11-10};
  let Inst{25-24} = sym{13-12};
  let Inst{27-26} = 0x0;
  let Inst{31-28} = sym{9-6};
}

def : Pat<(TriCoreABS18 tglobaladdr:$sym),
          (MOV_D32_ra (LEA32_abs tglobaladdr:$sym))>;

//===----------------------------------------------------------------------===//
// 32-bit ALU, Multiply, Shifts & Comparisons
//===----------------------------------------------------------------------===//

def ADD32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "add $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (add DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x00;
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
  let Inst{27-20} = 0x08;
  let Inst{31-28} = rd;
}

def NEG32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                       "rsub $rd, $rs1, 0",
                       [(set DataRegs:$rd, (sub 0, DataRegs:$rs1))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x8B;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = 0;
  let Inst{27-21} = 0x08;
  let Inst{31-28} = rd;
}

def MUL32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "mul $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (mul DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x73;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{27-16} = 0x00A;
  let Inst{31-28} = rd;
}

def DIV32_rr : InstTC32<(outs ExtRegs:$ed), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "div $ed, $rs1, $rs2", []> {
  bits<4> ed;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x1;
  let Inst{27-20} = 0x20;
  let Inst{31-28} = ed;
}

def DIVU32_rr : InstTC32<(outs ExtRegs:$ed), (ins DataRegs:$rs1, DataRegs:$rs2),
                         "div.u $ed, $rs1, $rs2", []> {
  bits<4> ed;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x1;
  let Inst{27-20} = 0x21;
  let Inst{31-28} = ed;
}

let isPseudo = 1, usesCustomInserter = 1 in {
def SDIV32_PSEUDO : InstTC32<(outs DataRegs:$rd),
                             (ins DataRegs:$rs1, DataRegs:$rs2),
                             "# SDIV32 $rd, $rs1, $rs2",
                             [(set (i32 DataRegs:$rd),
                                   (sdiv (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]> {
  let Inst{31-0} = 0;
}

def UDIV32_PSEUDO : InstTC32<(outs DataRegs:$rd),
                             (ins DataRegs:$rs1, DataRegs:$rs2),
                             "# UDIV32 $rd, $rs1, $rs2",
                             [(set (i32 DataRegs:$rd),
                                   (udiv (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]> {
  let Inst{31-0} = 0;
}

def SREM32_PSEUDO : InstTC32<(outs DataRegs:$rd),
                             (ins DataRegs:$rs1, DataRegs:$rs2),
                             "# SREM32 $rd, $rs1, $rs2",
                             [(set (i32 DataRegs:$rd),
                                   (srem (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]> {
  let Inst{31-0} = 0;
}

def UREM32_PSEUDO : InstTC32<(outs DataRegs:$rd),
                             (ins DataRegs:$rs1, DataRegs:$rs2),
                             "# UREM32 $rd, $rs1, $rs2",
                             [(set (i32 DataRegs:$rd),
                                   (urem (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]> {
  let Inst{31-0} = 0;
}
}

def AND32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "and $rd, $rs1, $rs2",
                        [(set DataRegs:$rd, (and DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0F;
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

def SH32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "sh $rd, $rs1, $rs2",
                       [(set DataRegs:$rd, (shl DataRegs:$rs1, DataRegs:$rs2))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0F;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x00;
  let Inst{31-28} = rd;
}

def SHA32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "sha $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Defs = [PSW];
  let Inst{7-0}   = 0x0F;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x01;
  let Inst{31-28} = rd;
}

def : Pat<(srl DataRegs:$rs1, DataRegs:$rs2),
          (SH32_rr DataRegs:$rs1, (NEG32_r DataRegs:$rs2))>;
def : Pat<(sra DataRegs:$rs1, DataRegs:$rs2),
          (SHA32_rr DataRegs:$rs1, (NEG32_r DataRegs:$rs2))>;

// 32-bit Immediate RC-format Shifts & Logical Ops (op1 = 0x8F)
class InstTC32_RC_Simm<bits<7> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm9:$imm9),
               !strconcat(mnemonic, " $rd, $rs1, $imm9"), []> {
  bits<4> rd;
  bits<4> rs1;
  bits<9> imm9;
  let Inst{7-0}   = 0x8F;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = imm9;
  let Inst{27-21} = op2;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

class InstTC32_RC_Uimm<bits<7> op2, string mnemonic, SDNode OpNode>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, uimm9:$imm9),
               !strconcat(mnemonic, " $rd, $rs1, $imm9"),
               [(set DataRegs:$rd, (OpNode DataRegs:$rs1, uimm9_imm:$imm9))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<9> imm9;
  let Inst{7-0}   = 0x8F;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = imm9;
  let Inst{27-21} = op2;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def SH32_ri  : InstTC32_RC_Simm<0x00, "sh">;
let Defs = [PSW] in {
def SHA32_ri : InstTC32_RC_Simm<0x01, "sha">;
}

let AddedComplexity = 2 in {
def : Pat<(shl DataRegs:$rs1, uimm5_imm:$amt),
          (SH32_ri DataRegs:$rs1, uimm5_imm:$amt)>;
def : Pat<(srl DataRegs:$rs1, uimm5_imm:$amt),
          (SH32_ri DataRegs:$rs1, (NEG_IMM uimm5_imm:$amt))>;
def : Pat<(sra DataRegs:$rs1, uimm5_imm:$amt),
          (SHA32_ri DataRegs:$rs1, (NEG_IMM uimm5_imm:$amt))>;

def AND32_ri : InstTC32_RC_Uimm<0x08, "and", and>;
def OR32_ri  : InstTC32_RC_Uimm<0x0A, "or",  or>;
def XOR32_ri : InstTC32_RC_Uimm<0x0C, "xor", xor>;
}

let hasSideEffects = 0 in {
def EQ32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "eq $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x10;
  let Inst{31-28} = rd;
}

def NE32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "ne $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x11;
  let Inst{31-28} = rd;
}

def LT32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "lt $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x12;
  let Inst{31-28} = rd;
}

def LTU32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "lt.u $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x13;
  let Inst{31-28} = rd;
}

def GE32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                       "ge $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x14;
  let Inst{31-28} = rd;
}

def GEU32_rr : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "ge.u $rd, $rs1, $rs2", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x15;
  let Inst{31-28} = rd;
}

// 32-bit Immediate RC-format Integer Compares (op1 = 0x8B)
class InstTC32_RC8B_Simm<bits<7> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, simm9:$imm9),
               !strconcat(mnemonic, " $rd, $rs1, $imm9"), []> {
  bits<4> rd;
  bits<4> rs1;
  bits<9> imm9;
  let Inst{7-0}   = 0x8B;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = imm9;
  let Inst{27-21} = op2;
  let Inst{31-28} = rd;
}

class InstTC32_RC8B_Uimm<bits<7> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, uimm9:$imm9),
               !strconcat(mnemonic, " $rd, $rs1, $imm9"), []> {
  bits<4> rd;
  bits<4> rs1;
  bits<9> imm9;
  let Inst{7-0}   = 0x8B;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = imm9;
  let Inst{27-21} = op2;
  let Inst{31-28} = rd;
}

def EQ32_ri  : InstTC32_RC8B_Simm<0x10, "eq">;
def NE32_ri  : InstTC32_RC8B_Simm<0x11, "ne">;
def LT32_ri  : InstTC32_RC8B_Simm<0x12, "lt">;
def LTU32_ri : InstTC32_RC8B_Uimm<0x13, "lt.u">;
def GE32_ri  : InstTC32_RC8B_Simm<0x14, "ge">;
def GEU32_ri : InstTC32_RC8B_Uimm<0x15, "ge.u">;
} // hasSideEffects = 0

def SEL32_rrr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$cond, DataRegs:$tval, DataRegs:$fval),
                         "sel $rd, $cond, $tval, $fval",
                         [(set (i32 DataRegs:$rd),
                               (select (i32 DataRegs:$cond),
                                       (i32 DataRegs:$tval),
                                       (i32 DataRegs:$fval)))]> {
  bits<4> rd;
  bits<4> cond;
  bits<4> tval;
  bits<4> fval;
  let Inst{7-0}   = 0x2B;
  let Inst{11-8}  = tval;
  let Inst{15-12} = fval;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = 0x4;
  let Inst{27-24} = cond;
  let Inst{31-28} = rd;
}

//===----------------------------------------------------------------------===//
// Loads, Stores, Barriers, Branches & Calls
//===----------------------------------------------------------------------===//

class InstTC_LD<bits<8> op1, bits<6> op2, string mnemonic,
                RegisterClass RC = DataRegs>
    : InstTC32<(outs RC:$rd), (ins AddrRegs:$rs1, simm10:$off),
               !strconcat(mnemonic, " $rd, [$rs1]$off"), []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<10> off;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = op2;
  let Inst{31-28} = off{9-6};
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstTC_ST<bits<8> op1, bits<6> op2, string mnemonic,
                RegisterClass RC = DataRegs>
    : InstTC32<(outs), (ins AddrRegs:$rs1, simm10:$off, RC:$rs2),
               !strconcat(mnemonic, " [$rs1]$off, $rs2"), []> {
  bits<4>  rs1;
  bits<10> off;
  bits<4>  rs2;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = op2;
  let Inst{31-28} = off{9-6};
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD32_w  : InstTC_LD<0x09, 0x24, "ld.w">;
def LD32_b  : InstTC_LD<0x09, 0x20, "ld.b">;
def LD32_bu : InstTC_LD<0x09, 0x21, "ld.bu">;
def LD32_h  : InstTC_LD<0x09, 0x22, "ld.h">;
def LD32_hu : InstTC_LD<0x09, 0x23, "ld.hu">;
def LD32_a  : InstTC_LD<0x09, 0x26, "ld.a", AddrRegs>;
def LD32_d  : InstTC_LD<0x09, 0x25, "ld.d", ExtRegs>;

def ST32_w : InstTC_ST<0x89, 0x24, "st.w">;
def ST32_b : InstTC_ST<0x89, 0x20, "st.b">;
def ST32_h : InstTC_ST<0x89, 0x22, "st.h">;
def ST32_a : InstTC_ST<0x89, 0x26, "st.a", AddrRegs>;
def ST32_d : InstTC_ST<0x89, 0x25, "st.d", ExtRegs>;

class InstTC_LD_BOL<bits<8> op, string mnemonic, RegisterClass RC = DataRegs>
    : InstTC32<(outs RC:$rd), (ins AddrRegs:$rs1, simm16:$off),
               !strconcat(mnemonic, " $rd, [$rs1]$off"), []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> off;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = off{15-10};
  let Inst{31-28} = off{9-6};
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstTC_ST_BOL<bits<8> op, string mnemonic, RegisterClass RC = DataRegs>
    : InstTC32<(outs), (ins AddrRegs:$rs1, simm16:$off, RC:$rs2),
               !strconcat(mnemonic, " [$rs1]$off, $rs2"), []> {
  bits<4>  rs1;
  bits<16> off;
  bits<4>  rs2;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = off{15-10};
  let Inst{31-28} = off{9-6};
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD32_w_bol  : InstTC_LD_BOL<0x19, "ld.w">;
def LD32_b_bol  : InstTC_LD_BOL<0x79, "ld.b">;
def LD32_bu_bol : InstTC_LD_BOL<0x39, "ld.bu">;
def LD32_h_bol  : InstTC_LD_BOL<0xC9, "ld.h">;
def LD32_hu_bol : InstTC_LD_BOL<0xB9, "ld.hu">;
def LD32_a_bol  : InstTC_LD_BOL<0x99, "ld.a", AddrRegs>;
def ST32_w_bol  : InstTC_ST_BOL<0x59, "st.w">;
def ST32_b_bol  : InstTC_ST_BOL<0xE9, "st.b">;
def ST32_h_bol  : InstTC_ST_BOL<0xF9, "st.h">;
def ST32_a_bol  : InstTC_ST_BOL<0xB5, "st.a", AddrRegs>;

// Symbolic BOL loads/stores with R_TRICORE_LO2 (folded MOVH.A + BOL access).
class InstTC_LD_BOL_LO<bits<8> op, string mnemonic, RegisterClass RC = DataRegs>
    : InstTC32<(outs RC:$rd), (ins AddrRegs:$rs1, bollo16sym:$sym),
               !strconcat(mnemonic, " $rd, [$rs1]lo:$sym"), []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> sym;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
  let mayLoad = 1;
  let hasSideEffects = 0;
  let isCodeGenOnly = 1;
}

class InstTC_ST_BOL_LO<bits<8> op, string mnemonic, RegisterClass RC = DataRegs>
    : InstTC32<(outs), (ins AddrRegs:$rs1, bollo16sym:$sym, RC:$rs2),
               !strconcat(mnemonic, " [$rs1]lo:$sym, $rs2"), []> {
  bits<4>  rs1;
  bits<16> sym;
  bits<4>  rs2;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = rs1;
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
  let mayStore = 1;
  let hasSideEffects = 0;
  let isCodeGenOnly = 1;
}

def LD32_w_bol_lo  : InstTC_LD_BOL_LO<0x19, "ld.w">;
def LD32_b_bol_lo  : InstTC_LD_BOL_LO<0x79, "ld.b">;
def LD32_bu_bol_lo : InstTC_LD_BOL_LO<0x39, "ld.bu">;
def LD32_h_bol_lo  : InstTC_LD_BOL_LO<0xC9, "ld.h">;
def LD32_hu_bol_lo : InstTC_LD_BOL_LO<0xB9, "ld.hu">;
def ST32_w_bol_lo  : InstTC_ST_BOL_LO<0x59, "st.w">;
def ST32_b_bol_lo  : InstTC_ST_BOL_LO<0xE9, "st.b">;
def ST32_h_bol_lo  : InstTC_ST_BOL_LO<0xF9, "st.h">;

// Direct Small Data Area BOL loads/stores relative to A0/A1/A8/A9.
class InstTC_LD_BOL_SDA<bits<8> op, bits<4> baseEnc, Register baseReg,
                        string baseName, Operand symOp, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins symOp:$sym),
               !strconcat(mnemonic, " $rd, [", baseName, "]$sym"), []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rd;
  let Inst{15-12} = baseEnc;
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
  let Uses = [baseReg];
  let mayLoad = 1;
  let hasSideEffects = 0;
  let isCodeGenOnly = 1;
}

class InstTC_ST_BOL_SDA<bits<8> op, bits<4> baseEnc, Register baseReg,
                        string baseName, Operand symOp, string mnemonic>
    : InstTC32<(outs), (ins symOp:$sym, DataRegs:$rs2),
               !strconcat(mnemonic, " [", baseName, "]$sym, $rs2"), []> {
  bits<16> sym;
  bits<4>  rs2;
  let Inst{7-0}   = op;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = baseEnc;
  let Inst{21-16} = sym{5-0};
  let Inst{27-22} = sym{15-10};
  let Inst{31-28} = sym{9-6};
  let Uses = [baseReg];
  let mayStore = 1;
  let hasSideEffects = 0;
  let isCodeGenOnly = 1;
}

// A0-relative SDA (R_TRICORE_16SM)
def LD32_w_bol_sda  : InstTC_LD_BOL_SDA<0x19, 0x0, A0, "a0", sda16sym, "ld.w">;
def LD32_b_bol_sda  : InstTC_LD_BOL_SDA<0x79, 0x0, A0, "a0", sda16sym, "ld.b">;
def LD32_bu_bol_sda : InstTC_LD_BOL_SDA<0x39, 0x0, A0, "a0", sda16sym, "ld.bu">;
def LD32_h_bol_sda  : InstTC_LD_BOL_SDA<0xC9, 0x0, A0, "a0", sda16sym, "ld.h">;
def LD32_hu_bol_sda : InstTC_LD_BOL_SDA<0xB9, 0x0, A0, "a0", sda16sym, "ld.hu">;
def ST32_w_bol_sda  : InstTC_ST_BOL_SDA<0x59, 0x0, A0, "a0", sda16sym, "st.w">;
def ST32_b_bol_sda  : InstTC_ST_BOL_SDA<0xE9, 0x0, A0, "a0", sda16sym, "st.b">;
def ST32_h_bol_sda  : InstTC_ST_BOL_SDA<0xF9, 0x0, A0, "a0", sda16sym, "st.h">;

// A1-relative SDA2 (R_TRICORE_16SB)
def LD32_w_bol_sda_a1  : InstTC_LD_BOL_SDA<0x19, 0x1, A1, "a1", sda16a1sym, "ld.w">;
def LD32_b_bol_sda_a1  : InstTC_LD_BOL_SDA<0x79, 0x1, A1, "a1", sda16a1sym, "ld.b">;
def LD32_bu_bol_sda_a1 : InstTC_LD_BOL_SDA<0x39, 0x1, A1, "a1", sda16a1sym, "ld.bu">;
def LD32_h_bol_sda_a1  : InstTC_LD_BOL_SDA<0xC9, 0x1, A1, "a1", sda16a1sym, "ld.h">;
def LD32_hu_bol_sda_a1 : InstTC_LD_BOL_SDA<0xB9, 0x1, A1, "a1", sda16a1sym, "ld.hu">;
def ST32_w_bol_sda_a1  : InstTC_ST_BOL_SDA<0x59, 0x1, A1, "a1", sda16a1sym, "st.w">;
def ST32_b_bol_sda_a1  : InstTC_ST_BOL_SDA<0xE9, 0x1, A1, "a1", sda16a1sym, "st.b">;
def ST32_h_bol_sda_a1  : InstTC_ST_BOL_SDA<0xF9, 0x1, A1, "a1", sda16a1sym, "st.h">;

// A8-relative SDA3 (R_TRICORE_16S2)
def LD32_w_bol_sda_a8  : InstTC_LD_BOL_SDA<0x19, 0x8, A8, "a8", sda16a8sym, "ld.w">;
def LD32_b_bol_sda_a8  : InstTC_LD_BOL_SDA<0x79, 0x8, A8, "a8", sda16a8sym, "ld.b">;
def LD32_bu_bol_sda_a8 : InstTC_LD_BOL_SDA<0x39, 0x8, A8, "a8", sda16a8sym, "ld.bu">;
def LD32_h_bol_sda_a8  : InstTC_LD_BOL_SDA<0xC9, 0x8, A8, "a8", sda16a8sym, "ld.h">;
def LD32_hu_bol_sda_a8 : InstTC_LD_BOL_SDA<0xB9, 0x8, A8, "a8", sda16a8sym, "ld.hu">;
def ST32_w_bol_sda_a8  : InstTC_ST_BOL_SDA<0x59, 0x8, A8, "a8", sda16a8sym, "st.w">;
def ST32_b_bol_sda_a8  : InstTC_ST_BOL_SDA<0xE9, 0x8, A8, "a8", sda16a8sym, "st.b">;
def ST32_h_bol_sda_a8  : InstTC_ST_BOL_SDA<0xF9, 0x8, A8, "a8", sda16a8sym, "st.h">;

// A9-relative SDA4 (R_TRICORE_16S3)
def LD32_w_bol_sda_a9  : InstTC_LD_BOL_SDA<0x19, 0x9, A9, "a9", sda16a9sym, "ld.w">;
def LD32_b_bol_sda_a9  : InstTC_LD_BOL_SDA<0x79, 0x9, A9, "a9", sda16a9sym, "ld.b">;
def LD32_bu_bol_sda_a9 : InstTC_LD_BOL_SDA<0x39, 0x9, A9, "a9", sda16a9sym, "ld.bu">;
def LD32_h_bol_sda_a9  : InstTC_LD_BOL_SDA<0xC9, 0x9, A9, "a9", sda16a9sym, "ld.h">;
def LD32_hu_bol_sda_a9 : InstTC_LD_BOL_SDA<0xB9, 0x9, A9, "a9", sda16a9sym, "ld.hu">;
def ST32_w_bol_sda_a9  : InstTC_ST_BOL_SDA<0x59, 0x9, A9, "a9", sda16a9sym, "st.w">;
def ST32_b_bol_sda_a9  : InstTC_ST_BOL_SDA<0xE9, 0x9, A9, "a9", sda16a9sym, "st.b">;
def ST32_h_bol_sda_a9  : InstTC_ST_BOL_SDA<0xF9, 0x9, A9, "a9", sda16a9sym, "st.h">;

// 18-bit Absolute (ABS format) loads/stores for .zdata / .zbss (R_TRICORE_18ABS).
class InstTC_LD_ABS<bits<8> op1, bits<2> op2, string mnemonic,
                    RegisterClass RC = DataRegs>
    : InstTC32<(outs RC:$rd), (ins abs18sym:$sym),
               !strconcat(mnemonic, " $rd, $sym"), []> {
  bits<4>  rd;
  bits<18> sym;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rd;
  let Inst{15-12} = sym{17-14};
  let Inst{21-16} = sym{5-0};
  let Inst{23-22} = sym{11-10};
  let Inst{25-24} = sym{13-12};
  let Inst{27-26} = op2;
  let Inst{31-28} = sym{9-6};
  let mayLoad = 1;
  let hasSideEffects = 0;
}

class InstTC_ST_ABS<bits<8> op1, bits<2> op2, string mnemonic,
                    RegisterClass RC = DataRegs>
    : InstTC32<(outs), (ins abs18sym:$sym, RC:$rs2),
               !strconcat(mnemonic, " $sym, $rs2"), []> {
  bits<18> sym;
  bits<4>  rs2;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = sym{17-14};
  let Inst{21-16} = sym{5-0};
  let Inst{23-22} = sym{11-10};
  let Inst{25-24} = sym{13-12};
  let Inst{27-26} = op2;
  let Inst{31-28} = sym{9-6};
  let mayStore = 1;
  let hasSideEffects = 0;
}

def LD32_b_abs  : InstTC_LD_ABS<0x05, 0x0, "ld.b">;
def LD32_bu_abs : InstTC_LD_ABS<0x05, 0x1, "ld.bu">;
def LD32_h_abs  : InstTC_LD_ABS<0x05, 0x2, "ld.h">;
def LD32_hu_abs : InstTC_LD_ABS<0x05, 0x3, "ld.hu">;
def LD32_w_abs  : InstTC_LD_ABS<0x85, 0x0, "ld.w">;
def LD32_d_abs  : InstTC_LD_ABS<0x85, 0x1, "ld.d", ExtRegs>;
def LD32_a_abs  : InstTC_LD_ABS<0x85, 0x2, "ld.a", AddrRegs>;

def ST32_b_abs  : InstTC_ST_ABS<0x25, 0x0, "st.b">;
def ST32_h_abs  : InstTC_ST_ABS<0x25, 0x2, "st.h">;
def ST32_w_abs  : InstTC_ST_ABS<0xA5, 0x0, "st.w">;
def ST32_d_abs  : InstTC_ST_ABS<0xA5, 0x1, "st.d", ExtRegs>;
def ST32_a_abs  : InstTC_ST_ABS<0xA5, 0x2, "st.a", AddrRegs>;

def ST32_t : InstTC32<(outs), (ins abs18:$addr, uimm3:$bpos, uimm1:$val),
                      "st.t $addr, $bpos, $val", []> {
  bits<18> addr;
  bits<3>  bpos;
  bits<1>  val;
  let Inst{7-0}   = 0xD5;
  let Inst{10-8}  = bpos;
  let Inst{11}    = val;
  let Inst{15-12} = addr{17-14};
  let Inst{21-16} = addr{5-0};
  let Inst{25-22} = addr{13-10};
  let Inst{27-26} = 0b00;
  let Inst{31-28} = addr{9-6};
  let mayStore = 1;
  let hasSideEffects = 1;
}

let mayLoad = 1, mayStore = 1, hasSideEffects = 1 in {
def LDMST32 : InstTC32<(outs), (ins AddrRegs:$rs1, simm10:$off, ExtRegs:$ed),
                       "ldmst [$rs1]$off, $ed", []> {
  bits<4>  ed;
  bits<4>  rs1;
  bits<10> off;
  let Inst{7-0}   = 0x49;
  let Inst{11-8}  = ed;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = 0x21;
  let Inst{31-28} = off{9-6};
}

def SWAPMSK32_w : InstTC32<(outs ExtRegs:$ed_out),
                           (ins AddrRegs:$rs1, simm10:$off, ExtRegs:$ed),
                           "swapmsk.w [$rs1]$off, $ed", []> {
  bits<4>  ed;
  bits<4>  rs1;
  bits<10> off;
  let Constraints = "$ed_out = $ed";
  let Inst{7-0}   = 0x49;
  let Inst{11-8}  = ed;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = 0x22;
  let Inst{31-28} = off{9-6};
}
} // mayLoad = 1, mayStore = 1, hasSideEffects = 1

multiclass TriCoreLoadPats<PatFrags LoadOp, Instruction Inst,
                           Instruction BolInst> {
  def : Pat<(i32 (LoadOp DataRegs:$ptr)),
            (Inst (MOV_A16_rd DataRegs:$ptr), 0)>;
  let AddedComplexity = 1 in
  def : Pat<(i32 (LoadOp (add DataRegs:$ptr, simm10_imm:$off))),
            (Inst (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off)>;
  def : Pat<(i32 (LoadOp (add DataRegs:$ptr, simm16_imm:$off))),
            (BolInst (MOV_A16_rd DataRegs:$ptr), simm16_imm:$off)>;
}

multiclass TriCoreStorePats<PatFrag StoreOp, Instruction Inst,
                            Instruction BolInst> {
  def : Pat<(StoreOp (i32 DataRegs:$val), DataRegs:$ptr),
            (Inst (MOV_A16_rd DataRegs:$ptr), 0, DataRegs:$val)>;
  let AddedComplexity = 1 in
  def : Pat<(StoreOp (i32 DataRegs:$val), (add DataRegs:$ptr, simm10_imm:$off)),
            (Inst (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add DataRegs:$ptr, simm16_imm:$off)),
            (BolInst (MOV_A16_rd DataRegs:$ptr), simm16_imm:$off, DataRegs:$val)>;
}

defm : TriCoreLoadPats<load, LD32_w, LD32_w_bol>;
defm : TriCoreLoadPats<sextloadi8, LD32_b, LD32_b_bol>;
defm : TriCoreLoadPats<zextloadi8, LD32_bu, LD32_bu_bol>;
defm : TriCoreLoadPats<extloadi8, LD32_bu, LD32_bu_bol>;
defm : TriCoreLoadPats<sextloadi16, LD32_h, LD32_h_bol>;
defm : TriCoreLoadPats<zextloadi16, LD32_hu, LD32_hu_bol>;
defm : TriCoreLoadPats<extloadi16, LD32_hu, LD32_hu_bol>;

defm : TriCoreStorePats<store, ST32_w, ST32_w_bol>;
defm : TriCoreStorePats<truncstorei8, ST32_b, ST32_b_bol>;
defm : TriCoreStorePats<truncstorei16, ST32_h, ST32_h_bol>;

// Hardware Atomic Load/Store Patterns (up to 32-bit; fences inserted by AtomicExpandPass)
defm : TriCoreLoadPats<atomic_load_32, LD32_w, LD32_w_bol>;
defm : TriCoreLoadPats<atomic_load_sext_8, LD32_b, LD32_b_bol>;
defm : TriCoreLoadPats<atomic_load_azext_8, LD32_bu, LD32_bu_bol>;
defm : TriCoreLoadPats<atomic_load_nonext_8, LD32_bu, LD32_bu_bol>;
defm : TriCoreLoadPats<atomic_load_sext_16, LD32_h, LD32_h_bol>;
defm : TriCoreLoadPats<atomic_load_azext_16, LD32_hu, LD32_hu_bol>;
defm : TriCoreLoadPats<atomic_load_nonext_16, LD32_hu, LD32_hu_bol>;

defm : TriCoreStorePats<atomic_store_32, ST32_w, ST32_w_bol>;
defm : TriCoreStorePats<atomic_store_8, ST32_b, ST32_b_bol>;
defm : TriCoreStorePats<atomic_store_16, ST32_h, ST32_h_bol>;

let mayLoad = 1, mayStore = 1, hasSideEffects = 1 in {
def SWAP32_w : InstTC32<(outs DataRegs:$rd_out),
                        (ins AddrRegs:$rs1, simm10:$off, DataRegs:$rd),
                        "swap.w [$rs1]$off, $rd", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<10> off;
  let Constraints = "$rd_out = $rd";
  let Inst{7-0}   = 0x49;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = 0x20;
  let Inst{31-28} = off{9-6};
}

def CMPSWAP32_w : InstTC32<(outs ExtRegs:$ed_out),
                           (ins AddrRegs:$rs1, simm10:$off, ExtRegs:$ed),
                           "cmpswap.w [$rs1]$off, $ed", []> {
  bits<4>  ed;
  bits<4>  rs1;
  bits<10> off;
  let Constraints = "$ed_out = $ed";
  let Inst{7-0}   = 0x49;
  let Inst{11-8}  = ed;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = 0x23;
  let Inst{31-28} = off{9-6};
}
} // mayLoad = 1, mayStore = 1, hasSideEffects = 1

def : Pat<(i32 (atomic_swap_i32 DataRegs:$ptr, DataRegs:$val)),
          (SWAP32_w (MOV_A32_rd DataRegs:$ptr), 0, DataRegs:$val)>;

let isPseudo = 1, usesCustomInserter = 1, mayLoad = 1, mayStore = 1,
    hasSideEffects = 1 in {
def ATOMIC_CMP_SWAP_W32_PSEUDO
    : InstTC16<(outs DataRegs:$old),
               (ins DataRegs:$ptr, DataRegs:$cmp, DataRegs:$swap),
               "# ATOMIC_CMP_SWAP_W32 $old, $ptr, $cmp, $swap",
               [(set (i32 DataRegs:$old),
                     (atomic_cmp_swap_i32 DataRegs:$ptr, DataRegs:$cmp,
                                          DataRegs:$swap))]> {
  let Inst{15-0} = 0;
}

def LDMST_PSEUDO
    : InstTC16<(outs), (ins DataRegs:$ptr, DataRegs:$val, DataRegs:$mask),
               "# LDMST_PSEUDO $ptr, $val, $mask",
               [(int_tricore_ldmst DataRegs:$ptr, DataRegs:$val,
                                   DataRegs:$mask)]> {
  let Inst{15-0} = 0;
}

def SWAPMSKW_PSEUDO
    : InstTC16<(outs DataRegs:$old),
               (ins DataRegs:$ptr, DataRegs:$val, DataRegs:$mask),
               "# SWAPMSKW_PSEUDO $old, $ptr, $val, $mask",
               [(set (i32 DataRegs:$old),
                     (int_tricore_swapmskw DataRegs:$ptr, DataRegs:$val,
                                           DataRegs:$mask))]> {
  let Inst{15-0} = 0;
}
}

let Predicates = [OptForSize], AddedComplexity = 2 in {
def : Pat<(i32 (load DataRegs:$ptr)),
          (LD16_w (MOV_A16_rd DataRegs:$ptr))>;
def : Pat<(i32 (zextloadi8 DataRegs:$ptr)),
          (LD16_bu (MOV_A16_rd DataRegs:$ptr))>;
def : Pat<(i32 (extloadi8 DataRegs:$ptr)),
          (LD16_bu (MOV_A16_rd DataRegs:$ptr))>;
def : Pat<(i32 (sextloadi16 DataRegs:$ptr)),
          (LD16_h (MOV_A16_rd DataRegs:$ptr))>;
def : Pat<(store (i32 DataRegs:$val), DataRegs:$ptr),
          (ST16_w (MOV_A16_rd DataRegs:$ptr), DataRegs:$val)>;
def : Pat<(truncstorei8 (i32 DataRegs:$val), DataRegs:$ptr),
          (ST16_b (MOV_A16_rd DataRegs:$ptr), DataRegs:$val)>;
def : Pat<(truncstorei16 (i32 DataRegs:$val), DataRegs:$ptr),
          (ST16_h (MOV_A16_rd DataRegs:$ptr), DataRegs:$val)>;
}

def DSYNC : InstTC32<(outs), (ins), "dsync", [(atomic_fence timm, timm)]> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x12;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def ISYNC : InstTC32<(outs), (ins), "isync", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x13;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def MTCR32 : InstTC32<(outs), (ins simm16:$csfr, DataRegs:$rs),
                      "mtcr $csfr, $rs", []> {
  bits<16> csfr;
  bits<4>  rs;
  let Inst{7-0}   = 0xCD;
  let Inst{11-8}  = rs;
  let Inst{27-12} = csfr;
  let Inst{31-28} = 0x0;
  let hasSideEffects = 1;
}

def J32 : InstTC32<(outs), (ins brtarget24:$disp), "j $disp", [(br bb:$disp)]> {
  bits<24> disp;
  let Inst{7-0}   = 0x1D;
  let Inst{15-8}  = disp{23-16};
  let Inst{31-16} = disp{15-0};
  let isBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 0;
}

class InstTC_BRR<bits<8> op1, bit op2, string mnemonic>
    : InstTC32<(outs), (ins DataRegs:$rs1, DataRegs:$rs2, brtarget15:$disp),
               !strconcat(mnemonic, " $rs1, $rs2, $disp"), []> {
  bits<4>  rs1;
  bits<4>  rs2;
  bits<15> disp;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{30-16} = disp;
  let Inst{31}    = op2;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

class InstTC_BRC<bits<8> op1, bit op2, Operand ImmOp, string mnemonic>
    : InstTC32<(outs), (ins DataRegs:$rs1, ImmOp:$imm4, brtarget15:$disp),
               !strconcat(mnemonic, " $rs1, $imm4, $disp"), []> {
  bits<4>  rs1;
  bits<4>  imm4;
  bits<15> disp;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = imm4;
  let Inst{30-16} = disp;
  let Inst{31}    = op2;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JEQ32_rr  : InstTC_BRR<0x5F, 0, "jeq">;
def JNE32_rr  : InstTC_BRR<0x5F, 1, "jne">;
def JLT32_rr  : InstTC_BRR<0x3F, 0, "jlt">;
def JLTU32_rr : InstTC_BRR<0x3F, 1, "jlt.u">;
def JGE32_rr  : InstTC_BRR<0x7F, 0, "jge">;
def JGEU32_rr : InstTC_BRR<0x7F, 1, "jge.u">;

def JEQ32_ri  : InstTC_BRC<0xDF, 0, simm4, "jeq">;
def JNE32_ri  : InstTC_BRC<0xDF, 1, simm4, "jne">;
def JLT32_ri  : InstTC_BRC<0xBF, 0, simm4, "jlt">;
def JLTU32_ri : InstTC_BRC<0xBF, 1, uimm4, "jlt.u">;
def JGE32_ri  : InstTC_BRC<0xFF, 0, simm4, "jge">;
def JGEU32_ri : InstTC_BRC<0xFF, 1, uimm4, "jge.u">;

class InstTC_BRN<bit op2, string mnemonic>
    : InstTC32<(outs), (ins DataRegs:$rs1, uimm5:$pos, brtarget15:$disp),
               !strconcat(mnemonic, " $rs1, $pos, $disp"), []> {
  bits<4>  rs1;
  bits<5>  pos;
  bits<15> disp;
  let Inst{6-0}   = 0x6F;
  let Inst{7}     = pos{4};
  let Inst{11-8}  = rs1;
  let Inst{15-12} = pos{3-0};
  let Inst{30-16} = disp;
  let Inst{31}    = op2;
  let isBranch = 1;
  let isTerminator = 1;
  let hasSideEffects = 0;
}

def JZT32  : InstTC_BRN<0, "jz.t">;
def JNZT32 : InstTC_BRN<1, "jnz.t">;

def LOOP32 : InstTC32<(outs), (ins AddrRegs:$ra, brtarget15:$disp),
                      "loop $ra, $disp", []> {
  bits<4>  ra;
  bits<15> disp;
  let Inst{7-0}   = 0xFD;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = ra;
  let Inst{30-16} = disp;
  let Inst{31}    = 0;
  let isBranch = 1;
  let isTerminator = 1;
}

def LOOPU32 : InstTC32<(outs), (ins brtarget15:$disp), "loopu $disp", []> {
  bits<15> disp;
  let Inst{7-0}   = 0xFD;
  let Inst{15-8}  = 0x00;
  let Inst{30-16} = disp;
  let Inst{31}    = 1;
  let isBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

def CALL32 : InstTC32<(outs), (ins calltarget24:$disp), "call $disp", []> {
  bits<24> disp;
  let Inst{7-0}   = 0x6D;
  let Inst{15-8}  = disp{23-16};
  let Inst{31-16} = disp{15-0};
  let isCall = 1;
}

def CALLI32_a : InstTC32<(outs), (ins AddrRegs:$rs1), "calli $rs1", []> {
  bits<4> rs1;
  let Inst{7-0}   = 0x2D;
  let Inst{11-8}  = rs1;
  let Inst{31-12} = 0x00000;
  let isCall = 1;
}

let isPseudo = 1, isCall = 1 in
def CALLI32_d : InstTC32<(outs), (ins DataRegs:$rs1),
                         "# CALLI32_d $rs1",
                         [(TriCoreCallInd (i32 DataRegs:$rs1))]> {
  let Inst{31-0} = 0;
}

let isPseudo = 1, isCall = 1, isReturn = 1, isTerminator = 1, isBarrier = 1 in {
def TAIL_CALL32 : InstTC32<(outs), (ins calltarget24:$disp),
                           "# TAIL_CALL32 $disp",
                           [(TriCoreTailCall tglobaladdr:$disp)]> {
  let Inst{31-0} = 0;
}

def TAIL_CALLI32_d : InstTC32<(outs), (ins DataRegs:$rs1),
                              "# TAIL_CALLI32_d $rs1",
                              [(TriCoreTailCallInd (i32 DataRegs:$rs1))]> {
  let Inst{31-0} = 0;
}
}

def JI16_a : InstTC16<(outs), (ins AddrRegs:$rs1), "ji $rs1", []> {
  bits<4> rs1;
  let Inst{7-0}   = 0xDC;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let isBranch = 1;
  let isIndirectBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 0;
}

def RFE16 : InstTC16<(outs), (ins), "rfe", []> {
  let Inst{15-0} = 0x8000;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

// TC1.8 Vol 2 pp. 159, 179, 456:
//   ENABLE        op1=0x0D, op2=0x0C
//   DISABLE       op1=0x0D, op2=0x0D
//   RESTORE D[a]  op1=0x0D, op2=0x0E
//   DISABLE D[a]  op1=0x0D, op2=0x0F
def ENABLE : InstTC32<(outs), (ins), "enable", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x0C;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def DISABLE : InstTC32<(outs), (ins), "disable", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x0D;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def RESTORE_d : InstTC32<(outs), (ins DataRegs:$rs), "restore $rs", []> {
  bits<4> rs;
  let Inst{7-0}   = 0x0D;
  let Inst{11-8}  = rs;
  let Inst{21-12} = 0;
  let Inst{27-22} = 0x0E;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def DISABLE_d : InstTC32<(outs DataRegs:$rs), (ins), "disable $rs", []> {
  bits<4> rs;
  let Inst{7-0}   = 0x0D;
  let Inst{11-8}  = rs;
  let Inst{21-12} = 0;
  let Inst{27-22} = 0x0F;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def MFCR32 : InstTC32<(outs DataRegs:$rd), (ins uimm16:$csfr),
                      "mfcr $rd, $csfr", []> {
  bits<4>  rd;
  bits<16> csfr;
  let Inst{7-0}   = 0x4D;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = csfr;
  let Inst{31-28} = rd;
  let hasSideEffects = 1;
}

def SVLCX32 : InstTC32<(outs), (ins), "svlcx", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x08;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def RSLCX32 : InstTC32<(outs), (ins), "rslcx", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x09;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def RFM32 : InstTC32<(outs), (ins), "rfm", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x05;
  let Inst{31-28} = 0;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

def WAIT32 : InstTC32<(outs), (ins), "wait", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x16;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def SYSCALL32 : InstTC32<(outs), (ins uimm9:$tin), "syscall $tin", []> {
  bits<9> tin;
  let Inst{7-0}   = 0xAD;
  let Inst{11-8}  = 0;
  let Inst{20-12} = tin;
  let Inst{27-21} = 0x04;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

let Predicates = [HasTC18] in
def LSYNC32 : InstTC32<(outs), (ins), "lsync", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x22;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

//===----------------------------------------------------------------------===//
// Cache Maintenance Instructions (BO Base + Short Offset)
//===----------------------------------------------------------------------===//

class InstTC_CACHE<bits<8> op1, bits<6> op2, string mnemonic>
    : InstTC32<(outs), (ins AddrRegs:$rs1, simm10:$off),
               !strconcat(mnemonic, " [$rs1]$off"), []> {
  bits<4>  rs1;
  bits<10> off;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs1;
  let Inst{21-16} = off{5-0};
  let Inst{27-22} = op2;
  let Inst{31-28} = off{9-6};
  let hasSideEffects = 1;
}

def CACHEI_I  : InstTC_CACHE<0x89, 0x2A, "cachei.i">;
def CACHEI_W  : InstTC_CACHE<0x89, 0x2B, "cachei.w">;
def CACHEA_W  : InstTC_CACHE<0x89, 0x2C, "cachea.w">;
def CACHEA_WI : InstTC_CACHE<0x89, 0x2D, "cachea.wi">;
def CACHEA_I  : InstTC_CACHE<0x89, 0x2E, "cachea.i">;
def CACHEI_WI : InstTC_CACHE<0x89, 0x2F, "cachei.wi">;

//===----------------------------------------------------------------------===//
// Core TC1.6.2 / TC1.8 Extended ALU, Multiply/MAC, 64-bit Div/Rem,
// Bit Manipulation, Conditional Ops, and Address Arithmetic
//===----------------------------------------------------------------------===//

class InstTC32_RR<bits<8> op1, bits<8> op2, string mnemonic,
                  list<dag> pattern = [],
                  RegisterClass OutRC = DataRegs,
                  RegisterClass InRC = DataRegs>
    : InstTC32<(outs OutRC:$rd), (ins InRC:$rs1, InRC:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

// Carry-chain arithmetic (implicit PSW.C)
let hasSideEffects = 0 in {
let Defs = [PSW] in {
def ADDX32_rr : InstTC32_RR<0x0B, 0x04, "addx">;
def SUBX32_rr : InstTC32_RR<0x0B, 0x0C, "subx">;
}
let Defs = [PSW], Uses = [PSW] in {
def ADDC32_rr : InstTC32_RR<0x0B, 0x05, "addc">;
def SUBC32_rr : InstTC32_RR<0x0B, 0x0D, "subc">;
}
} // hasSideEffects = 0

// Saturating add/sub and min/max/abs
def ADDS32_rr  : InstTC32_RR<0x0B, 0x02, "adds",
                             [(set (i32 DataRegs:$rd),
                                   (saddsat (i32 DataRegs:$rs1),
                                            (i32 DataRegs:$rs2)))]>;
def ADDSU32_rr : InstTC32_RR<0x0B, 0x03, "adds.u",
                             [(set (i32 DataRegs:$rd),
                                   (uaddsat (i32 DataRegs:$rs1),
                                            (i32 DataRegs:$rs2)))]>;
def SUBS32_rr  : InstTC32_RR<0x0B, 0x0A, "subs",
                             [(set (i32 DataRegs:$rd),
                                   (ssubsat (i32 DataRegs:$rs1),
                                            (i32 DataRegs:$rs2)))]>;
def SUBSU32_rr : InstTC32_RR<0x0B, 0x0B, "subs.u",
                             [(set (i32 DataRegs:$rd),
                                   (usubsat (i32 DataRegs:$rs1),
                                            (i32 DataRegs:$rs2)))]>;
def MIN32_rr   : InstTC32_RR<0x0B, 0x18, "min",
                             [(set (i32 DataRegs:$rd),
                                   (smin (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]>;
def MINU32_rr  : InstTC32_RR<0x0B, 0x19, "min.u",
                             [(set (i32 DataRegs:$rd),
                                   (umin (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]>;
def MAX32_rr   : InstTC32_RR<0x0B, 0x1A, "max",
                             [(set (i32 DataRegs:$rd),
                                   (smax (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]>;
def MAXU32_rr  : InstTC32_RR<0x0B, 0x1B, "max.u",
                             [(set (i32 DataRegs:$rd),
                                   (umax (i32 DataRegs:$rs1),
                                         (i32 DataRegs:$rs2)))]>;

def ABS32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs2),
                       "abs $rd, $rs2",
                       [(set (i32 DataRegs:$rd), (abs (i32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x1C;
  let Inst{31-28} = rd;
}

let hasSideEffects = 0 in {
def ABSDIF32_rr : InstTC32_RR<0x0B, 0x0E, "absdif">;

def ABSS32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs2),
                        "abss $rd, $rs2", []> {
  bits<4> rd;
  bits<4> rs2;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x1D;
  let Inst{31-28} = rd;
}

def PARITY32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                          "parity $rd, $rs1", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = 0x02;
  let Inst{31-28} = rd;
}
} // hasSideEffects = 0

// Conditional select / add / sub (RRR format, op1 = 0x2B)
class InstTC32_RRR2B<bits<4> op2, string mnemonic, list<dag> pattern = []>
    : InstTC32<(outs DataRegs:$rd),
               (ins DataRegs:$cond, DataRegs:$tval, DataRegs:$fval),
               !strconcat(mnemonic, " $rd, $cond, $tval, $fval"), pattern> {
  bits<4> rd;
  bits<4> cond;
  bits<4> tval;
  bits<4> fval;
  let Inst{7-0}   = 0x2B;
  let Inst{11-8}  = tval;
  let Inst{15-12} = fval;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = op2;
  let Inst{27-24} = cond;
  let Inst{31-28} = rd;
}

let hasSideEffects = 0 in {
def CADD32_rrr  : InstTC32_RRR2B<0x0, "cadd">;
def CADDN32_rrr : InstTC32_RRR2B<0x1, "caddn">;
def CSUB32_rrr  : InstTC32_RRR2B<0x2, "csub">;
def CSUBN32_rrr : InstTC32_RRR2B<0x3, "csubn">;
def SELN32_rrr  : InstTC32_RRR2B<0x5, "seln">;
} // hasSideEffects = 0

let AddedComplexity = 2 in {
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$tval), (i32 DataRegs:$fval)),
          (SELN32_rrr DataRegs:$cond, DataRegs:$tval, DataRegs:$fval)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (i32 DataRegs:$tval), (i32 DataRegs:$fval)),
          (SELN32_rrr bool01_cond:$cond, DataRegs:$tval, DataRegs:$fval)>;
}

let AddedComplexity = 4 in {
def : Pat<(select (i32 DataRegs:$cond),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (i32 DataRegs:$cond),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x)),
                  (i32 DataRegs:$x)),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (i32 DataRegs:$cond),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (i32 DataRegs:$cond),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x))),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (i32 DataRegs:$cond),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CSUB32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (i32 DataRegs:$cond),
                  (i32 DataRegs:$x),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CSUBN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
}

let AddedComplexity = 6 in {
// Fold (icmp ne cond, 0) directly into conditional add/sub.
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x)),
                  (i32 DataRegs:$x)),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x))),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CSUB32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC setne_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CSUBN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;

// Fold inverted (icmp eq cond, 0) by swapping CADD/CADDN and CSUB/CSUBN.
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x)),
                  (i32 DataRegs:$x)),
          (CADDN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x))),
          (CADD32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CSUBN32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                  (i32 DataRegs:$x),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CSUB32_rrr DataRegs:$cond, DataRegs:$x, DataRegs:$y)>;

// Fold inverted 0/1 boolean (xor cond, 1) by swapping CADD/CADDN and CSUB/CSUBN.
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CADDN32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x)),
                  (i32 DataRegs:$x)),
          (CADDN32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CADD32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (i32 DataRegs:$x),
                  (add (i32 DataRegs:$y), (i32 DataRegs:$x))),
          (CADD32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y)),
                  (i32 DataRegs:$x)),
          (CSUBN32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
def : Pat<(select (xor bool01_cond:$cond, (i32 1)),
                  (i32 DataRegs:$x),
                  (sub (i32 DataRegs:$x), (i32 DataRegs:$y))),
          (CSUB32_rrr bool01_cond:$cond, DataRegs:$x, DataRegs:$y)>;
}

let hasSideEffects = 0 in {

// 64-bit widening multiply & MAC (RR2 op1=0x73, RRR2 op1=0x03/0x23)
def MUL64_rr : InstTC32<(outs ExtRegs:$ed), (ins DataRegs:$rs1, DataRegs:$rs2),
                        "mul $ed, $rs1, $rs2", []> {
  bits<4> ed;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x73;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{27-16} = 0x06A;
  let Inst{31-28} = ed;
}

def MULU64_rr : InstTC32<(outs ExtRegs:$ed), (ins DataRegs:$rs1, DataRegs:$rs2),
                         "mul.u $ed, $rs1, $rs2", []> {
  bits<4> ed;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x73;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{27-16} = 0x068;
  let Inst{31-28} = ed;
}
} // hasSideEffects = 0

class InstTC32_MAC<bits<8> op1, bits<8> op2, string mnemonic,
                   RegisterClass AccRC = DataRegs, list<dag> pattern = []>
    : InstTC32<(outs AccRC:$rd),
               (ins AccRC:$acc, DataRegs:$rs1, DataRegs:$rs2),
               !strconcat(mnemonic, " $rd, $acc, $rs1, $rs2"), pattern> {
  bits<4> rd;
  bits<4> acc;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{23-16} = op2;
  let Inst{27-24} = acc;
  let Inst{31-28} = rd;
}

def MADD32_rrr : InstTC32_MAC<0x03, 0x0A, "madd", DataRegs,
                              [(set (i32 DataRegs:$rd),
                                    (add (i32 DataRegs:$acc),
                                         (mul (i32 DataRegs:$rs1),
                                              (i32 DataRegs:$rs2))))]>;
def MSUB32_rrr : InstTC32_MAC<0x23, 0x0A, "msub", DataRegs,
                              [(set (i32 DataRegs:$rd),
                                    (sub (i32 DataRegs:$acc),
                                         (mul (i32 DataRegs:$rs1),
                                              (i32 DataRegs:$rs2))))]>;
let hasSideEffects = 0 in {
def MADD64_rrr  : InstTC32_MAC<0x03, 0x6A, "madd",   ExtRegs>;
def MADDU64_rrr : InstTC32_MAC<0x03, 0x68, "madd.u", ExtRegs>;
def MSUB64_rrr  : InstTC32_MAC<0x23, 0x6A, "msub",   ExtRegs>;
def MSUBU64_rrr : InstTC32_MAC<0x23, 0x68, "msub.u", ExtRegs>;
}

// TC1.8 Native 64-bit Divide & Remainder (op1=0x4B, Inst{19-16}=0x2)
let Predicates = [HasTC18] in {
class InstTC32_DIV64<bits<8> op2, string mnemonic, list<dag> pattern = []>
    : InstTC32<(outs ExtRegs:$ed), (ins ExtRegs:$rs1, ExtRegs:$rs2),
               !strconcat(mnemonic, " $ed, $rs1, $rs2"), pattern> {
  bits<4> ed;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x2;
  let Inst{27-20} = op2;
  let Inst{31-28} = ed;
}

def DIV64_rr  : InstTC32_DIV64<0x20, "div64">;
def DIV64U_rr : InstTC32_DIV64<0x21, "div64.u">;
def REM64_rr  : InstTC32_DIV64<0x34, "rem64">;
def REM64U_rr : InstTC32_DIV64<0x35, "rem64.u">;
} // Predicates = [HasTC18]

// Bit-counting, population count, shuffle, extract, insert
class InstTC32_Unary0F<bits<8> op2, string mnemonic, list<dag> pattern = []>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
               !strconcat(mnemonic, " $rd, $rs1"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x0F;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

def CLZ32_r : InstTC32_Unary0F<0x1B, "clz",
                               [(set (i32 DataRegs:$rd), (ctlz (i32 DataRegs:$rs1)))]>;
let hasSideEffects = 0 in {
def CLO32_r : InstTC32_Unary0F<0x1C, "clo">;
def CLS32_r : InstTC32_Unary0F<0x1D, "cls">;
}

def POPCNT32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                          "popcnt.w $rd, $rs1",
                          [(set (i32 DataRegs:$rd), (ctpop (i32 DataRegs:$rs1)))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = 0x22;
  let Inst{31-28} = rd;
}

def SHUFFLE32_ri : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, uimm9:$mask),
                            "shuffle $rd, $rs1, $mask", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<9> mask;
  let Inst{7-0}   = 0x8F;
  let Inst{11-8}  = rs1;
  let Inst{20-12} = mask;
  let Inst{27-21} = 0x07;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def : Pat<(bswap (i32 DataRegs:$rs1)), (SHUFFLE32_ri DataRegs:$rs1, 0x01B)>;
def : Pat<(bitreverse (i32 DataRegs:$rs1)), (SHUFFLE32_ri DataRegs:$rs1, 0x11B)>;

def DEXTR32_rri : InstTC32<(outs DataRegs:$rd),
                           (ins DataRegs:$rs1, DataRegs:$rs2, uimm5:$pos),
                           "dextr $rd, $rs1, $rs2, $pos", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  bits<5> pos;
  let Inst{7-0}   = 0x77;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{20-16} = 0x0;
  let Inst{22-21} = 0x0;
  let Inst{27-23} = pos;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def DEXTR32_rrr : InstTC32<(outs DataRegs:$rd),
                           (ins DataRegs:$rs1, DataRegs:$rs2, DataRegs:$pos),
                           "dextr $rd, $rs1, $rs2, $pos", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  bits<4> pos;
  let Inst{7-0}   = 0x17;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{20-16} = 0x0;
  let Inst{23-21} = 0x4;
  let Inst{27-24} = pos;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def INV32 : SDNodeXForm<imm, [{
  uint32_t Pos = static_cast<uint32_t>(N->getZExtValue()) & 31u;
  return CurDAG->getTargetConstant((32u - Pos) & 31u, SDLoc(N), MVT::i32);
}]>;

def : Pat<(rotl (i32 DataRegs:$rs1), uimm5_imm:$pos),
          (DEXTR32_rri DataRegs:$rs1, DataRegs:$rs1, uimm5_imm:$pos)>;
def : Pat<(rotr (i32 DataRegs:$rs1), uimm5_imm:$pos),
          (DEXTR32_rri DataRegs:$rs1, DataRegs:$rs1, (INV32 uimm5_imm:$pos))>;
def : Pat<(rotl (i32 DataRegs:$rs1), (i32 DataRegs:$pos)),
          (DEXTR32_rrr DataRegs:$rs1, DataRegs:$rs1, DataRegs:$pos)>;
def : Pat<(rotr (i32 DataRegs:$rs1), (i32 DataRegs:$pos)),
          (DEXTR32_rrr DataRegs:$rs1, DataRegs:$rs1, (NEG32_r DataRegs:$pos))>;
def : Pat<(fshl (i32 DataRegs:$rs1), (i32 DataRegs:$rs2), uimm5_imm:$pos),
          (DEXTR32_rri DataRegs:$rs1, DataRegs:$rs2, uimm5_imm:$pos)>;
def : Pat<(fshl (i32 DataRegs:$rs1), (i32 DataRegs:$rs2), (i32 DataRegs:$pos)),
          (DEXTR32_rrr DataRegs:$rs1, DataRegs:$rs2, DataRegs:$pos)>;

def EXTR32_ri : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, uimm5:$pos, uimm5:$width),
                         "extr $rd, $rs1, $pos, $width", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<5> pos;
  bits<5> width;
  let Inst{7-0}   = 0x37;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{20-16} = width;
  let Inst{22-21} = 0x2;
  let Inst{27-23} = pos;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def EXTRU32_ri : InstTC32<(outs DataRegs:$rd),
                          (ins DataRegs:$rs1, uimm5:$pos, uimm5:$width),
                          "extr.u $rd, $rs1, $pos, $width", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<5> pos;
  bits<5> width;
  let Inst{7-0}   = 0x37;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{20-16} = width;
  let Inst{22-21} = 0x3;
  let Inst{27-23} = pos;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def INSERT32_rri : InstTC32<(outs DataRegs:$rd),
                            (ins DataRegs:$rs1, DataRegs:$rs2, uimm5:$pos, uimm5:$width),
                            "insert $rd, $rs1, $rs2, $pos, $width", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  bits<5> pos;
  bits<5> width;
  let Inst{7-0}   = 0x37;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{20-16} = width;
  let Inst{22-21} = 0x0;
  let Inst{27-23} = pos;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def IMASK32_r : InstTC32<(outs ExtRegs:$ed),
                         (ins DataRegs:$rs1, uimm5:$pos, uimm5:$width),
                         "imask $ed, $rs1, $pos, $width", []> {
  bits<4> ed;
  bits<4> rs1;
  bits<5> pos;
  bits<5> width;
  let Inst{7-0}   = 0x37;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = rs1;
  let Inst{20-16} = width;
  let Inst{22-21} = 0x1;
  let Inst{27-23} = pos;
  let Inst{31-28} = ed;
  let hasSideEffects = 0;
}

def IMASK32_i : InstTC32<(outs ExtRegs:$ed),
                         (ins uimm4:$const4, uimm5:$pos, uimm5:$width),
                         "imask $ed, $const4, $pos, $width", []> {
  bits<4> ed;
  bits<4> const4;
  bits<5> pos;
  bits<5> width;
  let Inst{7-0}   = 0xB7;
  let Inst{11-8}  = 0x0;
  let Inst{15-12} = const4;
  let Inst{20-16} = width;
  let Inst{22-21} = 0x1;
  let Inst{27-23} = pos;
  let Inst{31-28} = ed;
  let hasSideEffects = 0;
}

class InstTC32_INST<bits<2> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd),
               (ins DataRegs:$rs1, uimm5:$pos1, DataRegs:$rs2, uimm5:$pos2),
               !strconcat(mnemonic, " $rd, $rs1, $pos1, $rs2, $pos2"), []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  bits<5> pos1;
  bits<5> pos2;
  let Inst{7-0}   = 0x67;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{20-16} = pos1;
  let Inst{22-21} = op2;
  let Inst{27-23} = pos2;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def INS_T32  : InstTC32_INST<0x0, "ins.t">;
def INSN_T32 : InstTC32_INST<0x1, "insn.t">;

class InstTC32_SAT<bits<8> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
               !strconcat(mnemonic, " $rd, $rs1"), []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x0B;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def SATB32  : InstTC32_SAT<0x5E, "sat.b">;
def SATBU32 : InstTC32_SAT<0x5F, "sat.bu">;
def SATH32  : InstTC32_SAT<0x7E, "sat.h">;
def SATHU32 : InstTC32_SAT<0x7F, "sat.hu">;

// CRC32 / CRC32B.W D[c], D[b], D[a] (Inst{15-12}=b=crc, Inst{11-8}=a=data).
def CRC32B_W : InstTC32<(outs DataRegs:$rd),
                        (ins DataRegs:$crc, DataRegs:$data),
                        "crc32 $rd, $crc, $data", []> {
  bits<4> rd;
  bits<4> crc;
  bits<4> data;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = data;
  let Inst{15-12} = crc;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x03;
  let Inst{31-28} = rd;
  let hasSideEffects = 0;
}

def : Pat<(sext_inreg (i32 DataRegs:$rs1), i8),
          (EXTR32_ri DataRegs:$rs1, 0, 8)>;
def : Pat<(sext_inreg (i32 DataRegs:$rs1), i16),
          (EXTR32_ri DataRegs:$rs1, 0, 16)>;

// Address Register Arithmetic & Comparisons
let hasSideEffects = 0 in {
def MOVH_A32_ri : InstTC32<(outs AddrRegs:$rd), (ins simm16:$imm16),
                           "movh.a $rd, $imm16", []> {
  bits<4>  rd;
  bits<16> imm16;
  let Inst{7-0}   = 0x91;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = imm16;
  let Inst{31-28} = rd;
  let isAsCheapAsAMove = 1;
  let isReMaterializable = 1;
}

def ADD_A32_rr : InstTC32_RR<0x01, 0x01, "add.a", [], AddrRegs, AddrRegs>;
def SUB_A32_rr : InstTC32_RR<0x01, 0x02, "sub.a", [], AddrRegs, AddrRegs>;

def ADDSC_A32 : InstTC32<(outs AddrRegs:$rd),
                         (ins AddrRegs:$rb, DataRegs:$ra, uimm2:$n),
                         "addsc.a $rd, $rb, $ra, $n", []> {
  bits<4> rd;
  bits<4> rb;
  bits<4> ra;
  bits<2> n;
  let Inst{7-0}   = 0x01;
  let Inst{11-8}  = ra;
  let Inst{15-12} = rb;
  let Inst{17-16} = n;
  let Inst{19-18} = 0x0;
  let Inst{27-20} = 0x60;
  let Inst{31-28} = rd;
}

def EQ_A32_rr : InstTC32_RR<0x01, 0x40, "eq.a", [], DataRegs, AddrRegs>;
def NE_A32_rr : InstTC32_RR<0x01, 0x41, "ne.a", [], DataRegs, AddrRegs>;
def LT_A32_rr : InstTC32_RR<0x01, 0x42, "lt.a", [], DataRegs, AddrRegs>;
def GE_A32_rr : InstTC32_RR<0x01, 0x43, "ge.a", [], DataRegs, AddrRegs>;
} // hasSideEffects = 0

multiclass TriCoreIndexedLoadPats<PatFrags LoadOp, Instruction Inst> {
  let AddedComplexity = 4 in {
  def : Pat<(i32 (LoadOp (add DataRegs:$base, DataRegs:$idx))),
            (Inst (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0)>;
  def : Pat<(i32 (LoadOp (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n)))),
            (Inst (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0)>;
  }
  let AddedComplexity = 5 in {
  def : Pat<(i32 (LoadOp (add fi_base:$fi, DataRegs:$idx))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0)>;
  def : Pat<(i32 (LoadOp (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n)))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0)>;
  def : Pat<(i32 (LoadOp (add (add fi_base:$fi, simm10_imm:$off), DataRegs:$idx))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, simm10_imm:$off), DataRegs:$idx, 0), 0)>;
  def : Pat<(i32 (LoadOp (add (add fi_base:$fi, simm10_imm:$off),
                              (shl DataRegs:$idx, uimm2_imm:$n)))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, simm10_imm:$off), DataRegs:$idx, uimm2_imm:$n), 0)>;
  }
}

multiclass TriCoreIndexedStorePats<PatFrag StoreOp, Instruction Inst> {
  let AddedComplexity = 4 in {
  def : Pat<(StoreOp (i32 DataRegs:$val), (add DataRegs:$base, DataRegs:$idx)),
            (Inst (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n))),
            (Inst (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0, DataRegs:$val)>;
  }
  let AddedComplexity = 5 in {
  def : Pat<(StoreOp (i32 DataRegs:$val), (add fi_base:$fi, DataRegs:$idx)),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add (add fi_base:$fi, simm10_imm:$off), DataRegs:$idx)),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, simm10_imm:$off), DataRegs:$idx, 0), 0, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add (add fi_base:$fi, simm10_imm:$off),
                                               (shl DataRegs:$idx, uimm2_imm:$n))),
            (Inst (ADDSC_A32 (LEA32 fi_base:$fi, simm10_imm:$off), DataRegs:$idx, uimm2_imm:$n), 0, DataRegs:$val)>;
  }
}

defm : TriCoreIndexedLoadPats<load, LD32_w>;
defm : TriCoreIndexedLoadPats<sextloadi8, LD32_b>;
defm : TriCoreIndexedLoadPats<zextloadi8, LD32_bu>;
defm : TriCoreIndexedLoadPats<extloadi8, LD32_bu>;
defm : TriCoreIndexedLoadPats<sextloadi16, LD32_h>;
defm : TriCoreIndexedLoadPats<zextloadi16, LD32_hu>;
defm : TriCoreIndexedLoadPats<extloadi16, LD32_hu>;

defm : TriCoreIndexedStorePats<store, ST32_w>;
defm : TriCoreIndexedStorePats<truncstorei8, ST32_b>;
defm : TriCoreIndexedStorePats<truncstorei16, ST32_h>;

//===----------------------------------------------------------------------===//
// Packed 16-bit Halfword & Fractional Q-Format DSP Instructions
//===----------------------------------------------------------------------===//

def ADD_H32_rr  : InstTC32_RR<0x0B, 0x60, "add.h">;
def SUB_H32_rr  : InstTC32_RR<0x0B, 0x68, "sub.h">;
def ADDS_H32_rr : InstTC32_RR<0x0B, 0x62, "adds.h">;
def SUBS_H32_rr : InstTC32_RR<0x0B, 0x6A, "subs.h">;

def MUL_Q32_rr : InstTC32<(outs DataRegs:$rd),
                          (ins DataRegs:$rs1, DataRegs:$rs2, uimm2:$n),
                          "mul.q $rd, $rs1, $rs2, $n", []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  bits<2> n;
  let Inst{7-0}   = 0x93;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{17-16} = n;
  let Inst{27-18} = 0x002;
  let Inst{31-28} = rd;
}

class InstTC32_MACQ<bits<8> op1, string mnemonic>
    : InstTC32<(outs DataRegs:$rd),
               (ins DataRegs:$acc, DataRegs:$rs1, DataRegs:$rs2, uimm2:$n),
               !strconcat(mnemonic, " $rd, $acc, $rs1, $rs2, $n"), []> {
  bits<4> rd;
  bits<4> acc;
  bits<4> rs1;
  bits<4> rs2;
  bits<2> n;
  let Inst{7-0}   = op1;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{17-16} = n;
  let Inst{23-18} = 0x02;
  let Inst{27-24} = acc;
  let Inst{31-28} = rd;
}

def MADD_Q32_rrr : InstTC32_MACQ<0x43, "madd.q">;
def MSUB_Q32_rrr : InstTC32_MACQ<0x63, "msub.q">;

//===----------------------------------------------------------------------===//
// Hardware Single-Precision FPU Instructions (TC1.6.2: Inst{18-16} = 0H)
//===----------------------------------------------------------------------===//

let Predicates = [HasFPU, HasTC162] in {

def ADDF32_rr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, DataRegs:$rs2),
                         "add.f $rd, $rs1, $rs2",
                         [(set (f32 DataRegs:$rd),
                               (fadd (f32 DataRegs:$rs1),
                                     (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = 0x2;
  let Inst{27-24} = rs1;
  let Inst{31-28} = rd;
}

def SUBF32_rr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, DataRegs:$rs2),
                         "sub.f $rd, $rs1, $rs2",
                         [(set (f32 DataRegs:$rd),
                               (fsub (f32 DataRegs:$rs1),
                                     (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = 0x3;
  let Inst{27-24} = rs1;
  let Inst{31-28} = rd;
}

def MULF32_rr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, DataRegs:$rs2),
                         "mul.f $rd, $rs1, $rs2",
                         [(set (f32 DataRegs:$rd),
                               (fmul (f32 DataRegs:$rs1),
                                     (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x04;
  let Inst{31-28} = rd;
}

def DIVF32_rr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, DataRegs:$rs2),
                         "div.f $rd, $rs1, $rs2",
                         [(set (f32 DataRegs:$rd),
                               (fdiv (f32 DataRegs:$rs1),
                                     (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x05;
  let Inst{31-28} = rd;
}

def MADDF32_rrr : InstTC32<(outs DataRegs:$rd),
                           (ins DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2),
                           "madd.f $rd, $rs3, $rs1, $rs2",
                           [(set (f32 DataRegs:$rd),
                                 (fma (f32 DataRegs:$rs1),
                                      (f32 DataRegs:$rs2),
                                      (f32 DataRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = 0x6;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

def CMPF32_rr : InstTC32<(outs DataRegs:$rd),
                         (ins DataRegs:$rs1, DataRegs:$rs2),
                         "cmp.f $rd, $rs1, $rs2",
                         [(set (i32 DataRegs:$rd),
                               (TriCoreFCmp (f32 DataRegs:$rs1),
                                            (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x00;
  let Inst{31-28} = rd;
}

def FTOIZ32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                         "ftoiz $rd, $rs1",
                         [(set (i32 DataRegs:$rd),
                               (fp_to_sint (f32 DataRegs:$rs1)))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x13;
  let Inst{31-28} = rd;
}

def ITOF32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                        "itof $rd, $rs1",
                        [(set (f32 DataRegs:$rd),
                              (sint_to_fp (i32 DataRegs:$rs1)))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x14;
  let Inst{31-28} = rd;
}

def UTOF32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                        "utof $rd, $rs1",
                        [(set (f32 DataRegs:$rd),
                              (uint_to_fp (i32 DataRegs:$rs1)))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x16;
  let Inst{31-28} = rd;
}

def FTOUZ32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                         "ftouz $rd, $rs1",
                         [(set (i32 DataRegs:$rd),
                               (fp_to_uint (f32 DataRegs:$rs1)))]> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = 0x17;
  let Inst{31-28} = rd;
}

def MSUBF32_rrr : InstTC32<(outs DataRegs:$rd),
                           (ins DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2),
                           "msub.f $rd, $rs3, $rs1, $rs2",
                           [(set (f32 DataRegs:$rd),
                                 (fma (fneg (f32 DataRegs:$rs1)),
                                      (f32 DataRegs:$rs2),
                                      (f32 DataRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{23-20} = 0x7;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

// TC1.6.2 expands fneg(f32) into xor with 0x80000000 before ISel; match that
// lowered form so contracted fsub selects msub.f directly.
def : Pat<(fma (f32 (bitconvert (xor (i32 (bitconvert (f32 DataRegs:$rs1))),
                                     (i32 -2147483648)))),
               (f32 DataRegs:$rs2), (f32 DataRegs:$rs3)),
          (MSUBF32_rrr DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2)>;
def : Pat<(fma (f32 DataRegs:$rs1),
               (f32 (bitconvert (xor (i32 (bitconvert (f32 DataRegs:$rs2))),
                                     (i32 -2147483648)))),
               (f32 DataRegs:$rs3)),
          (MSUBF32_rrr DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2)>;

def QSEEDF32_r : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1),
                          "qseed.f $rd, $rs1", []> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = 0x19;
  let Inst{31-28} = rd;
}

class InstTC162_F32_RR<bits<8> op2, string mnemonic>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"), []> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x0;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

def FTOQ31_r  : InstTC162_F32_RR<0x11, "ftoq31">;
def FTOQ31Z_r : InstTC162_F32_RR<0x18, "ftoq31z">;
def Q31TOF_r  : InstTC162_F32_RR<0x15, "q31tof">;

def UPDFL32_r : InstTC32<(outs), (ins DataRegs:$rs1), "updfl $rs1", []> {
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{19-12} = 0x00;
  let Inst{27-20} = 0x0C;
  let Inst{31-28} = 0x0;
  let Defs = [PSW];
  let hasSideEffects = 1;
}

} // Predicates = [HasFPU, HasTC162]

//===----------------------------------------------------------------------===//
// Hardware Single-Precision FPU Instructions (TC1.8: Inst{18-16} = 1H)
//===----------------------------------------------------------------------===//

let Predicates = [HasFPU, HasTC18] in {

class InstTC18_F32_AddSub<bits<4> op2, string mnemonic, SDNode OpNode>
    : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"),
               [(set (f32 DataRegs:$rd),
                     (OpNode (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x1;
  let Inst{23-20} = op2;
  let Inst{27-24} = rs1;
  let Inst{31-28} = rd;
}

class InstTC18_F32_RR<bits<8> op2, string mnemonic,
                      list<dag> pattern = [],
                      RegisterClass OutRC = DataRegs>
    : InstTC32<(outs OutRC:$rd), (ins DataRegs:$rs1, DataRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x1;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

class InstTC18_F32_Unary<bits<8> op2, string mnemonic,
                         list<dag> pattern = [],
                         RegisterClass OutRC = DataRegs>
    : InstTC32<(outs OutRC:$rd), (ins DataRegs:$rs1),
               !strconcat(mnemonic, " $rd, $rs1"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x1;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

def ADDF32_TC18_rr : InstTC18_F32_AddSub<0x2, "add.f", fadd>;
def SUBF32_TC18_rr : InstTC18_F32_AddSub<0x3, "sub.f", fsub>;
def MULF32_TC18_rr : InstTC18_F32_RR<0x04, "mul.f",
    [(set (f32 DataRegs:$rd), (fmul (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]>;
def DIVF32_TC18_rr : InstTC18_F32_RR<0x05, "div.f",
    [(set (f32 DataRegs:$rd), (fdiv (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]>;
def CMPF32_TC18_rr : InstTC18_F32_RR<0x00, "cmp.f",
    [(set (i32 DataRegs:$rd), (TriCoreFCmp (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]>;
def MAXF32_TC18_rr : InstTC18_F32_RR<0x32, "max.f",
    [(set (f32 DataRegs:$rd), (fmaxnum (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]>;
def MINF32_TC18_rr : InstTC18_F32_RR<0x33, "min.f",
    [(set (f32 DataRegs:$rd), (fminnum (f32 DataRegs:$rs1), (f32 DataRegs:$rs2)))]>;

def MADDF32_TC18_rrr : InstTC32<(outs DataRegs:$rd),
                                (ins DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2),
                                "madd.f $rd, $rs3, $rs1, $rs2",
                                [(set (f32 DataRegs:$rd),
                                      (fma (f32 DataRegs:$rs1),
                                           (f32 DataRegs:$rs2),
                                           (f32 DataRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x1;
  let Inst{23-20} = 0x6;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

def MSUBF32_TC18_rrr : InstTC32<(outs DataRegs:$rd),
                                (ins DataRegs:$rs3, DataRegs:$rs1, DataRegs:$rs2),
                                "msub.f $rd, $rs3, $rs1, $rs2",
                                [(set (f32 DataRegs:$rd),
                                      (fma (fneg (f32 DataRegs:$rs1)),
                                           (f32 DataRegs:$rs2),
                                           (f32 DataRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x1;
  let Inst{23-20} = 0x7;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

def ABSF32_TC18_r  : InstTC18_F32_Unary<0x30, "abs.f",
    [(set (f32 DataRegs:$rd), (fabs (f32 DataRegs:$rs1)))]>;
def NEGF32_TC18_r  : InstTC18_F32_Unary<0x31, "neg.f",
    [(set (f32 DataRegs:$rd), (fneg (f32 DataRegs:$rs1)))]>;
def FTOI32_TC18_r  : InstTC18_F32_Unary<0x10, "ftoi">;
def FTOU32_TC18_r  : InstTC18_F32_Unary<0x12, "ftou">;
def FTOIZ32_TC18_r : InstTC18_F32_Unary<0x13, "ftoiz",
    [(set (i32 DataRegs:$rd), (fp_to_sint (f32 DataRegs:$rs1)))]>;
def FTOUZ32_TC18_r : InstTC18_F32_Unary<0x17, "ftouz",
    [(set (i32 DataRegs:$rd), (fp_to_uint (f32 DataRegs:$rs1)))]>;
def FTOIN32_TC18_r : InstTC18_F32_Unary<0x37, "ftoin">;
def ITOF32_TC18_r  : InstTC18_F32_Unary<0x14, "itof",
    [(set (f32 DataRegs:$rd), (sint_to_fp (i32 DataRegs:$rs1)))]>;
def UTOF32_TC18_r  : InstTC18_F32_Unary<0x16, "utof",
    [(set (f32 DataRegs:$rd), (uint_to_fp (i32 DataRegs:$rs1)))]>;
def QSEEDF32_TC18_r : InstTC18_F32_Unary<0x19, "qseed.f">;
def HPTOF32_TC18_r  : InstTC18_F32_Unary<0x24, "hptof",
    [(set (f32 DataRegs:$rd), (f16_to_fp (i32 DataRegs:$rs1)))]>;
def FTOHP32_TC18_r  : InstTC18_F32_Unary<0x25, "ftohp",
    [(set (i32 DataRegs:$rd), (fp_to_f16 (f32 DataRegs:$rs1)))]>;
def FTOQ31_TC18_r   : InstTC18_F32_RR<0x11, "ftoq31">;
def FTOQ31Z_TC18_r  : InstTC18_F32_RR<0x18, "ftoq31z">;
def Q31TOF_TC18_r   : InstTC18_F32_RR<0x15, "q31tof">;

def UPDFL32_TC18_r : InstTC32<(outs), (ins DataRegs:$rs1), "updfl $rs1", []> {
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x1;
  let Inst{27-20} = 0x0C;
  let Inst{31-28} = 0x0;
  let Defs = [PSW];
  let hasSideEffects = 1;
}

} // Predicates = [HasFPU, HasTC18]

// Shared f32 patterns (both TC1.6.2 and TC1.8)
let Predicates = [HasFPU] in {

def : Pat<(f32 (bitconvert (i32 DataRegs:$src))),
          (COPY_TO_REGCLASS DataRegs:$src, DataRegs)>;
def : Pat<(i32 (bitconvert (f32 DataRegs:$src))),
          (COPY_TO_REGCLASS DataRegs:$src, DataRegs)>;

def : Pat<(f32 (load DataRegs:$ptr)),
          (LD32_w (MOV_A16_rd DataRegs:$ptr), 0)>;
let AddedComplexity = 1 in
def : Pat<(f32 (load (add DataRegs:$ptr, simm10_imm:$off))),
          (LD32_w (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off)>;
def : Pat<(f32 (load (add DataRegs:$ptr, simm16_imm:$off))),
          (LD32_w_bol (MOV_A16_rd DataRegs:$ptr), simm16_imm:$off)>;
def : Pat<(store (f32 DataRegs:$val), DataRegs:$ptr),
          (ST32_w (MOV_A16_rd DataRegs:$ptr), 0, DataRegs:$val)>;
let AddedComplexity = 1 in
def : Pat<(store (f32 DataRegs:$val), (add DataRegs:$ptr, simm10_imm:$off)),
          (ST32_w (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off, DataRegs:$val)>;
def : Pat<(store (f32 DataRegs:$val), (add DataRegs:$ptr, simm16_imm:$off)),
          (ST32_w_bol (MOV_A16_rd DataRegs:$ptr), simm16_imm:$off, DataRegs:$val)>;
let AddedComplexity = 4 in {
def : Pat<(f32 (load (add DataRegs:$base, DataRegs:$idx))),
          (LD32_w (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0)>;
def : Pat<(f32 (load (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n)))),
          (LD32_w (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0)>;
def : Pat<(store (f32 DataRegs:$val), (add DataRegs:$base, DataRegs:$idx)),
          (ST32_w (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0, DataRegs:$val)>;
def : Pat<(store (f32 DataRegs:$val), (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n))),
          (ST32_w (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0, DataRegs:$val)>;
}
let AddedComplexity = 5 in {
def : Pat<(f32 (load (add fi_base:$fi, DataRegs:$idx))),
          (LD32_w (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0)>;
def : Pat<(f32 (load (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n)))),
          (LD32_w (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0)>;
def : Pat<(store (f32 DataRegs:$val), (add fi_base:$fi, DataRegs:$idx)),
          (ST32_w (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0, DataRegs:$val)>;
def : Pat<(store (f32 DataRegs:$val), (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n))),
          (ST32_w (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0, DataRegs:$val)>;
}

let Predicates = [HasFPU, OptForSize], AddedComplexity = 2 in {
def : Pat<(f32 (load DataRegs:$ptr)),
          (LD16_w (MOV_A16_rd DataRegs:$ptr))>;
def : Pat<(store (f32 DataRegs:$val), DataRegs:$ptr),
          (ST16_w (MOV_A16_rd DataRegs:$ptr), DataRegs:$val)>;
}

def : Pat<(f32 (select (i32 DataRegs:$cond), (f32 DataRegs:$tval),
                       (f32 DataRegs:$fval))),
          (SEL32_rrr DataRegs:$cond, DataRegs:$tval, DataRegs:$fval)>;
let AddedComplexity = 2 in {
def : Pat<(f32 (select (TriCoreSetCC seteq_cc, DataRegs:$cond, (i32 0)),
                       (f32 DataRegs:$tval), (f32 DataRegs:$fval))),
          (SELN32_rrr DataRegs:$cond, DataRegs:$tval, DataRegs:$fval)>;
def : Pat<(f32 (select (xor bool01_cond:$cond, (i32 1)),
                       (f32 DataRegs:$tval), (f32 DataRegs:$fval))),
          (SELN32_rrr bool01_cond:$cond, DataRegs:$tval, DataRegs:$fval)>;
}

} // Predicates = [HasFPU]

//===----------------------------------------------------------------------===//
// Hardware Double-Precision FPU Instructions (TC1.8 +dfpu: Inst{18-16} = 2H)
//===----------------------------------------------------------------------===//

let Predicates = [HasDFPU] in {

class InstTC18_DF_AddSub<bits<4> op2, string mnemonic, SDNode OpNode>
    : InstTC32<(outs ExtRegs:$rd), (ins ExtRegs:$rs1, ExtRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"),
               [(set (f64 ExtRegs:$rd),
                     (OpNode (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))]> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs2;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x2;
  let Inst{23-20} = op2;
  let Inst{27-24} = rs1;
  let Inst{31-28} = rd;
}

class InstTC18_DF_RR<bits<8> op2, string mnemonic,
                     list<dag> pattern = [],
                     RegisterClass OutRC = ExtRegs>
    : InstTC32<(outs OutRC:$rd), (ins ExtRegs:$rs1, ExtRegs:$rs2),
               !strconcat(mnemonic, " $rd, $rs1, $rs2"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x2;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

class InstTC18_DF_Unary<bits<8> op2, string mnemonic,
                        RegisterClass OutRC, RegisterClass InRC,
                        list<dag> pattern = []>
    : InstTC32<(outs OutRC:$rd), (ins InRC:$rs1),
               !strconcat(mnemonic, " $rd, $rs1"), pattern> {
  bits<4> rd;
  bits<4> rs1;
  let Inst{7-0}   = 0x4B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let Inst{19-16} = 0x2;
  let Inst{27-20} = op2;
  let Inst{31-28} = rd;
}

def ADD_DF : InstTC18_DF_AddSub<0x2, "add.df", fadd>;
def SUB_DF : InstTC18_DF_AddSub<0x3, "sub.df", fsub>;
def MUL_DF : InstTC18_DF_RR<0x04, "mul.df",
    [(set (f64 ExtRegs:$rd), (fmul (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))]>;
def DIV_DF : InstTC18_DF_RR<0x05, "div.df",
    [(set (f64 ExtRegs:$rd), (fdiv (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))]>;
def CMP_DF : InstTC18_DF_RR<0x00, "cmp.df",
    [(set (i32 DataRegs:$rd), (TriCoreDFCmp (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))],
    DataRegs>;
def MAX_DF : InstTC18_DF_RR<0x32, "max.df",
    [(set (f64 ExtRegs:$rd), (fmaxnum (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))]>;
def MIN_DF : InstTC18_DF_RR<0x33, "min.df",
    [(set (f64 ExtRegs:$rd), (fminnum (f64 ExtRegs:$rs1), (f64 ExtRegs:$rs2)))]>;

def MADD_DF : InstTC32<(outs ExtRegs:$rd),
                       (ins ExtRegs:$rs3, ExtRegs:$rs1, ExtRegs:$rs2),
                       "madd.df $rd, $rs3, $rs1, $rs2",
                       [(set (f64 ExtRegs:$rd),
                             (fma (f64 ExtRegs:$rs1),
                                  (f64 ExtRegs:$rs2),
                                  (f64 ExtRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x2;
  let Inst{23-20} = 0x6;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

def MSUB_DF : InstTC32<(outs ExtRegs:$rd),
                       (ins ExtRegs:$rs3, ExtRegs:$rs1, ExtRegs:$rs2),
                       "msub.df $rd, $rs3, $rs1, $rs2",
                       [(set (f64 ExtRegs:$rd),
                             (fma (fneg (f64 ExtRegs:$rs1)),
                                  (f64 ExtRegs:$rs2),
                                  (f64 ExtRegs:$rs3)))]> {
  bits<4> rd;
  bits<4> rs3;
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x6B;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = rs2;
  let Inst{19-16} = 0x2;
  let Inst{23-20} = 0x7;
  let Inst{27-24} = rs3;
  let Inst{31-28} = rd;
}

def ABS_DF   : InstTC18_DF_Unary<0x30, "abs.df",   ExtRegs, ExtRegs,
    [(set (f64 ExtRegs:$rd), (fabs (f64 ExtRegs:$rs1)))]>;
def NEG_DF   : InstTC18_DF_Unary<0x31, "neg.df",   ExtRegs, ExtRegs,
    [(set (f64 ExtRegs:$rd), (fneg (f64 ExtRegs:$rs1)))]>;
def QSEED_DF : InstTC18_DF_Unary<0x19, "qseed.df", ExtRegs, ExtRegs>;

def DFTOI   : InstTC18_DF_Unary<0x10, "dftoi",   DataRegs, ExtRegs>;
def DFTOU   : InstTC18_DF_Unary<0x12, "dftou",   DataRegs, ExtRegs>;
def DFTOIZ  : InstTC18_DF_Unary<0x13, "dftoiz",  DataRegs, ExtRegs,
    [(set (i32 DataRegs:$rd), (fp_to_sint (f64 ExtRegs:$rs1)))]>;
def DFTOUZ  : InstTC18_DF_Unary<0x17, "dftouz",  DataRegs, ExtRegs,
    [(set (i32 DataRegs:$rd), (fp_to_uint (f64 ExtRegs:$rs1)))]>;
def DFTOIN  : InstTC18_DF_Unary<0x37, "dftoin",  DataRegs, ExtRegs>;
def DFTOL   : InstTC18_DF_Unary<0x1A, "dftol",   ExtRegs,  ExtRegs>;
def DFTOLZ  : InstTC18_DF_Unary<0x1B, "dftolz",  ExtRegs,  ExtRegs>;
def DFTOUL  : InstTC18_DF_Unary<0x1E, "dftoul",  ExtRegs,  ExtRegs>;
def DFTOULZ : InstTC18_DF_Unary<0x1F, "dftoulz", ExtRegs,  ExtRegs>;

def ITODF  : InstTC18_DF_Unary<0x14, "itodf",  ExtRegs, DataRegs,
    [(set (f64 ExtRegs:$rd), (sint_to_fp (i32 DataRegs:$rs1)))]>;
def UTODF  : InstTC18_DF_Unary<0x16, "utodf",  ExtRegs, DataRegs,
    [(set (f64 ExtRegs:$rd), (uint_to_fp (i32 DataRegs:$rs1)))]>;
def LTODF  : InstTC18_DF_Unary<0x26, "ltodf",  ExtRegs, ExtRegs>;
def ULTODF : InstTC18_DF_Unary<0x27, "ultodf", ExtRegs, ExtRegs>;

def DFTOF : InstTC18_DF_Unary<0x28, "dftof", DataRegs, ExtRegs,
    [(set (f32 DataRegs:$rd), (fpround (f64 ExtRegs:$rs1)))]>;
def FTODF : InstTC18_DF_Unary<0x29, "ftodf", ExtRegs, DataRegs,
    [(set (f64 ExtRegs:$rd), (fpextend (f32 DataRegs:$rs1)))]>;

def : Pat<(f64 (load DataRegs:$ptr)),
          (LD32_d (MOV_A16_rd DataRegs:$ptr), 0)>;
def : Pat<(f64 (load (add DataRegs:$ptr, simm10_imm:$off))),
          (LD32_d (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off)>;
def : Pat<(store (f64 ExtRegs:$val), DataRegs:$ptr),
          (ST32_d (MOV_A16_rd DataRegs:$ptr), 0, ExtRegs:$val)>;
def : Pat<(store (f64 ExtRegs:$val), (add DataRegs:$ptr, simm10_imm:$off)),
          (ST32_d (MOV_A16_rd DataRegs:$ptr), simm10_imm:$off, ExtRegs:$val)>;
let AddedComplexity = 4 in {
def : Pat<(f64 (load (add DataRegs:$base, DataRegs:$idx))),
          (LD32_d (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0)>;
def : Pat<(f64 (load (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n)))),
          (LD32_d (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0)>;
def : Pat<(store (f64 ExtRegs:$val), (add DataRegs:$base, DataRegs:$idx)),
          (ST32_d (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, 0), 0, ExtRegs:$val)>;
def : Pat<(store (f64 ExtRegs:$val), (add DataRegs:$base, (shl DataRegs:$idx, uimm2_imm:$n))),
          (ST32_d (ADDSC_A32 (MOV_A16_rd DataRegs:$base), DataRegs:$idx, uimm2_imm:$n), 0, ExtRegs:$val)>;
}
let AddedComplexity = 5 in {
def : Pat<(f64 (load (add fi_base:$fi, DataRegs:$idx))),
          (LD32_d (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0)>;
def : Pat<(f64 (load (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n)))),
          (LD32_d (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0)>;
def : Pat<(store (f64 ExtRegs:$val), (add fi_base:$fi, DataRegs:$idx)),
          (ST32_d (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, 0), 0, ExtRegs:$val)>;
def : Pat<(store (f64 ExtRegs:$val), (add fi_base:$fi, (shl DataRegs:$idx, uimm2_imm:$n))),
          (ST32_d (ADDSC_A32 (LEA32 fi_base:$fi, 0), DataRegs:$idx, uimm2_imm:$n), 0, ExtRegs:$val)>;
}

let isPseudo = 1, usesCustomInserter = 1 in
def SEL64_PSEUDO : InstTC32<(outs ExtRegs:$rd),
                            (ins DataRegs:$cond, ExtRegs:$tval, ExtRegs:$fval),
                            "# SEL64 $rd, $cond, $tval, $fval",
                            [(set (f64 ExtRegs:$rd),
                                  (select (i32 DataRegs:$cond),
                                          (f64 ExtRegs:$tval),
                                          (f64 ExtRegs:$fval)))]> {
  let Inst{31-0} = 0;
}

} // Predicates = [HasDFPU]

//===----------------------------------------------------------------------===//
// TC1.8 Real-Time Virtualization Extension (+hv)
//===----------------------------------------------------------------------===//

let Predicates = [HasHV] in {

def HVCALL32 : InstTC32<(outs), (ins uimm9:$tin), "hvcall $tin", []> {
  bits<9> tin;
  let Inst{7-0}   = 0xAD;
  let Inst{11-8}  = 0;
  let Inst{20-12} = tin;
  let Inst{27-21} = 0x02;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def RFH32 : InstTC32<(outs), (ins), "rfh", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x17;
  let Inst{31-28} = 0;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

def MFDCR32 : InstTC32<(outs ExtRegs:$ed), (ins uimm16:$csfr),
                       "mfdcr $ed, $csfr", []> {
  bits<4>  ed;
  bits<16> csfr;
  let Inst{7-0}   = 0x4F;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = csfr;
  let Inst{31-28} = ed;
  let hasSideEffects = 1;
}

def MTDCR32 : InstTC32<(outs), (ins uimm16:$csfr, ExtRegs:$ed),
                       "mtdcr $csfr, $ed", []> {
  bits<16> csfr;
  bits<4>  ed;
  let Inst{7-0}   = 0xCF;
  let Inst{11-8}  = ed;
  let Inst{27-12} = csfr;
  let Inst{31-28} = 0x0;
  let hasSideEffects = 1;
}

def CACHEI_I_VM  : InstTC_CACHE<0x49, 0x2A, "cachei.i.vm">;
def CACHEI_W_VM  : InstTC_CACHE<0x49, 0x2B, "cachei.w.vm">;
def CACHEA_W_VM  : InstTC_CACHE<0x49, 0x2C, "cachea.w.vm">;
def CACHEA_WI_VM : InstTC_CACHE<0x49, 0x2D, "cachea.wi.vm">;
def CACHEA_I_VM  : InstTC_CACHE<0x49, 0x2E, "cachea.i.vm">;
def CACHEI_WI_VM : InstTC_CACHE<0x49, 0x2F, "cachei.wi.vm">;

} // Predicates = [HasHV]

def : Pat<(TriCoreCall tglobaladdr:$disp), (CALL32 tglobaladdr:$disp)>;
def : Pat<(TriCoreCall texternalsym:$disp), (CALL32 texternalsym:$disp)>;
def : Pat<(TriCoreTailCall texternalsym:$disp),
          (TAIL_CALL32 texternalsym:$disp)>;
def : Pat<(brind (i32 DataRegs:$ptr)),
          (JI16_a (MOV_A32_rd DataRegs:$ptr))>;

//===----------------------------------------------------------------------===//
// TriCore Target Intrinsic Patterns
//===----------------------------------------------------------------------===//

def : Pat<(int_tricore_clo DataRegs:$v), (CLO32_r DataRegs:$v)>;
def : Pat<(int_tricore_cls DataRegs:$v), (CLS32_r DataRegs:$v)>;
def : Pat<(int_tricore_clz DataRegs:$v), (CLZ32_r DataRegs:$v)>;
def : Pat<(int_tricore_absdif DataRegs:$a, DataRegs:$b),
          (ABSDIF32_rr DataRegs:$a, DataRegs:$b)>;
def : Pat<(int_tricore_abss DataRegs:$v), (ABSS32_r DataRegs:$v)>;
def : Pat<(int_tricore_abs DataRegs:$v), (ABS32_r DataRegs:$v)>;
def : Pat<(int_tricore_parity DataRegs:$v), (PARITY32_r DataRegs:$v)>;
def : Pat<(int_tricore_min DataRegs:$a, DataRegs:$b),
          (MIN32_rr DataRegs:$a, DataRegs:$b)>;
def : Pat<(int_tricore_max DataRegs:$a, DataRegs:$b),
          (MAX32_rr DataRegs:$a, DataRegs:$b)>;
def : Pat<(int_tricore_minu DataRegs:$a, DataRegs:$b),
          (MINU32_rr DataRegs:$a, DataRegs:$b)>;
def : Pat<(int_tricore_maxu DataRegs:$a, DataRegs:$b),
          (MAXU32_rr DataRegs:$a, DataRegs:$b)>;
def : Pat<(int_tricore_satb DataRegs:$v), (SATB32 DataRegs:$v)>;
def : Pat<(int_tricore_satbu DataRegs:$v), (SATBU32 DataRegs:$v)>;
def : Pat<(int_tricore_sath DataRegs:$v), (SATH32 DataRegs:$v)>;
def : Pat<(int_tricore_sathu DataRegs:$v), (SATHU32 DataRegs:$v)>;
def : Pat<(int_tricore_crc32 DataRegs:$crc, DataRegs:$data),
          (CRC32B_W DataRegs:$crc, DataRegs:$data)>;
def : Pat<(int_tricore_extru DataRegs:$v, uimm5_timm:$pos, uimm5_timm:$w),
          (EXTRU32_ri DataRegs:$v, uimm5_timm:$pos, uimm5_timm:$w)>;
def : Pat<(int_tricore_extr DataRegs:$v, uimm5_timm:$pos, uimm5_timm:$w),
          (EXTR32_ri DataRegs:$v, uimm5_timm:$pos, uimm5_timm:$w)>;
def : Pat<(int_tricore_ins DataRegs:$t, uimm5_timm:$p1, DataRegs:$s, uimm5_timm:$p2),
          (INS_T32 DataRegs:$t, uimm5_timm:$p1, DataRegs:$s, uimm5_timm:$p2)>;
def : Pat<(int_tricore_insn DataRegs:$t, uimm5_timm:$p1, DataRegs:$s, uimm5_timm:$p2),
          (INSN_T32 DataRegs:$t, uimm5_timm:$p1, DataRegs:$s, uimm5_timm:$p2)>;

def : Pat<(int_tricore_mfcr uimm16_timm:$csfr), (MFCR32 uimm16_timm:$csfr)>;
def : Pat<(int_tricore_mtcr uimm16_timm:$csfr, DataRegs:$v),
          (MTCR32 uimm16_timm:$csfr, DataRegs:$v)>;
def : Pat<(int_tricore_isync), (ISYNC)>;
def : Pat<(int_tricore_dsync), (DSYNC)>;
let Predicates = [HasTC18] in
def : Pat<(int_tricore_lsync), (LSYNC32)>;
def : Pat<(int_tricore_nop), (NOP16)>;
def : Pat<(int_tricore_wait), (WAIT32)>;
def : Pat<(int_tricore_debug), (DEBUG16)>;
def : Pat<(int_tricore_disable), (DISABLE)>;
def : Pat<(int_tricore_enable), (ENABLE)>;
def : Pat<(int_tricore_disable_and_save), (DISABLE_d)>;
def : Pat<(int_tricore_restore DataRegs:$v), (RESTORE_d DataRegs:$v)>;
def : Pat<(int_tricore_svlcx), (SVLCX32)>;
def : Pat<(int_tricore_rslcx), (RSLCX32)>;
def : Pat<(int_tricore_bisr uimm8_timm:$imm8), (BISR16 uimm8_timm:$imm8)>;
def : Pat<(int_tricore_syscall uimm9_timm:$tin), (SYSCALL32 uimm9_timm:$tin)>;

def : Pat<(int_tricore_swap DataRegs:$ptr, DataRegs:$val),
          (SWAP32_w (MOV_A32_rd DataRegs:$ptr), 0, DataRegs:$val)>;
def : Pat<(int_tricore_cmpswap DataRegs:$ptr, DataRegs:$val, DataRegs:$cmp),
          (ATOMIC_CMP_SWAP_W32_PSEUDO DataRegs:$ptr, DataRegs:$cmp, DataRegs:$val)>;
