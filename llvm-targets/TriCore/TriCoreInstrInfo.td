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

def HasFPU : Predicate<"Subtarget->hasFPU()">,
             AssemblerPredicate<(all_of FeatureFPU)>;
def OptForSize : Predicate<"CurDAG->shouldOptForSize()">;

def SDT_TriCoreFCmp : SDTypeProfile<1, 2, [SDTCisVT<0, i32>,
                                           SDTCisVT<1, f32>,
                                           SDTCisVT<2, f32>]>;
def TriCoreFCmp : SDNode<"TriCoreISD::FCMP", SDT_TriCoreFCmp>;

def SDT_TriCoreHiLo : SDTypeProfile<1, 1, [SDTCisVT<0, i32>, SDTCisVT<1, i32>]>;
def TriCoreHi : SDNode<"TriCoreISD::HI", SDT_TriCoreHiLo>;
def TriCoreLo : SDNode<"TriCoreISD::LO", SDT_TriCoreHiLo>;

def SDT_TriCoreCallSeqStart : SDCallSeqStart<[SDTCisVT<0, i32>,
                                              SDTCisVT<1, i32>]>;
def SDT_TriCoreCallSeqEnd   : SDCallSeqEnd<[SDTCisVT<0, i32>,
                                            SDTCisVT<1, i32>]>;
def callseq_start : SDNode<"ISD::CALLSEQ_START", SDT_TriCoreCallSeqStart,
                           [SDNPHasChain, SDNPOutGlue]>;
def callseq_end   : SDNode<"ISD::CALLSEQ_END", SDT_TriCoreCallSeqEnd,
                           [SDNPHasChain, SDNPOptInGlue, SDNPOutGlue]>;

def simm4  : Operand<i32>;
def simm16 : Operand<i32>;
def simm10 : Operand<i32>;

def brtarget15 : Operand<OtherVT> {
  let EncoderMethod = "getBranch15TargetOpValue";
}
def brtarget24 : Operand<OtherVT> {
  let EncoderMethod = "getBranch24TargetOpValue";
}
def calltarget24 : Operand<i32> {
  let EncoderMethod = "getBranch24TargetOpValue";
}
def hi16sym : Operand<i32> {
  let EncoderMethod = "getHi16OpValue";
}
def lo16sym : Operand<i32> {
  let EncoderMethod = "getLo16OpValue";
}

def simm4_imm  : ImmLeaf<i32, [{ return isInt<4>(Imm); }]>;
def simm10_imm : ImmLeaf<i32, [{ return isInt<10>(Imm); }]>;
def simm16_imm : ImmLeaf<i32, [{ return isInt<16>(Imm); }]>;

def HI16 : SDNodeXForm<imm, [{
  uint32_t Val = static_cast<uint32_t>(N->getZExtValue());
  return CurDAG->getTargetConstant(((Val + 0x8000) >> 16) & 0xFFFF,
                                   SDLoc(N), MVT::i32);
}]>;

def LO16 : SDNodeXForm<imm, [{
  int32_t Low = static_cast<int16_t>(N->getZExtValue() & 0xFFFF);
  return CurDAG->getTargetConstant(Low, SDLoc(N), MVT::i32);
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
  let hasSideEffects = 0;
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
}

def MOV16_rr : InstTC16<(outs DataRegs:$rd), (ins DataRegs:$rs),
                        "mov $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x02;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
}

def MOV_AA16 : InstTC16<(outs AddrRegs:$rd), (ins AddrRegs:$rs),
                        "mov.aa $rd, $rs", []> {
  bits<4> rd;
  bits<4> rs;
  let Inst{7-0}   = 0x40;
  let Inst{11-8}  = rd;
  let Inst{15-12} = rs;
  let isAsCheapAsAMove = 1;
}

let Predicates = [OptForSize], AddedComplexity = 2 in {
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
def AND16_rr : InstTC16_ALU2<0x26, "and", and>;
def OR16_rr  : InstTC16_ALU2<0xA6, "or",  or>;
def XOR16_rr : InstTC16_ALU2<0xC6, "xor", xor>;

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

def ST16_w : InstTC16<(outs), (ins AddrRegs:$rs1, DataRegs:$rs2),
                      "st.w [$rs1], $rs2", []> {
  bits<4> rs1;
  bits<4> rs2;
  let Inst{7-0}   = 0x74;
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
}

def MOVH32_ri : InstTC32<(outs DataRegs:$rd), (ins simm16:$imm16),
                         "movh $rd, $imm16", []> {
  bits<4>  rd;
  bits<16> imm16;
  let Inst{7-0}   = 0x7B;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = imm16;
  let Inst{31-28} = rd;
}

def MOVH32_sym : InstTC32<(outs DataRegs:$rd), (ins hi16sym:$sym),
                          "movh $rd, hi:$sym", []> {
  bits<4>  rd;
  bits<16> sym;
  let Inst{7-0}   = 0x7B;
  let Inst{11-8}  = 0x0;
  let Inst{27-12} = sym;
  let Inst{31-28} = rd;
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
}

def ADDI32_sym : InstTC32<(outs DataRegs:$rd), (ins DataRegs:$rs1, lo16sym:$sym),
                          "addi $rd, $rs1, lo:$sym", []> {
  bits<4>  rd;
  bits<4>  rs1;
  bits<16> sym;
  let Inst{7-0}   = 0x1B;
  let Inst{11-8}  = rs1;
  let Inst{27-12} = sym;
  let Inst{31-28} = rd;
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
}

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
  let Inst{19-16} = 0x0;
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
  let Inst{19-16} = 0x0;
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
}

def LD32_w  : InstTC_LD<0x09, 0x24, "ld.w">;
def LD32_b  : InstTC_LD<0x09, 0x20, "ld.b">;
def LD32_bu : InstTC_LD<0x09, 0x21, "ld.bu">;
def LD32_h  : InstTC_LD<0x09, 0x22, "ld.h">;
def LD32_hu : InstTC_LD<0x09, 0x23, "ld.hu">;
def LD32_a  : InstTC_LD<0x09, 0x26, "ld.a", AddrRegs>;

def ST32_w : InstTC_ST<0x89, 0x24, "st.w">;
def ST32_b : InstTC_ST<0x89, 0x20, "st.b">;
def ST32_h : InstTC_ST<0x89, 0x22, "st.h">;
def ST32_a : InstTC_ST<0x89, 0x26, "st.a", AddrRegs>;

let isPseudo = 1, mayStore = 1 in
def ST_EXT_PSEUDO : InstTC32<(outs), (ins AddrRegs:$rs1, simm10:$off, ExtRegs:$ed),
                             "# ST_EXT_PSEUDO [$rs1]$off, $ed", []> {
  let Inst{31-0} = 0;
}

let isPseudo = 1, mayLoad = 1 in
def LD_EXT_PSEUDO : InstTC32<(outs ExtRegs:$ed), (ins AddrRegs:$rs1, simm10:$off),
                             "# LD_EXT_PSEUDO $ed, [$rs1]$off", []> {
  let Inst{31-0} = 0;
}

multiclass TriCoreLoadPats<PatFrags LoadOp, Instruction Inst> {
  def : Pat<(i32 (LoadOp DataRegs:$ptr)),
            (Inst (MOV_A32_rd DataRegs:$ptr), 0)>;
  def : Pat<(i32 (LoadOp (add DataRegs:$ptr, simm10_imm:$off))),
            (Inst (MOV_A32_rd DataRegs:$ptr), simm10_imm:$off)>;
}

multiclass TriCoreStorePats<PatFrag StoreOp, Instruction Inst> {
  def : Pat<(StoreOp (i32 DataRegs:$val), DataRegs:$ptr),
            (Inst (MOV_A32_rd DataRegs:$ptr), 0, DataRegs:$val)>;
  def : Pat<(StoreOp (i32 DataRegs:$val), (add DataRegs:$ptr, simm10_imm:$off)),
            (Inst (MOV_A32_rd DataRegs:$ptr), simm10_imm:$off, DataRegs:$val)>;
}

defm : TriCoreLoadPats<load, LD32_w>;
defm : TriCoreLoadPats<sextloadi8, LD32_b>;
defm : TriCoreLoadPats<zextloadi8, LD32_bu>;
defm : TriCoreLoadPats<extloadi8, LD32_bu>;
defm : TriCoreLoadPats<sextloadi16, LD32_h>;
defm : TriCoreLoadPats<zextloadi16, LD32_hu>;
defm : TriCoreLoadPats<extloadi16, LD32_hu>;

defm : TriCoreStorePats<store, ST32_w>;
defm : TriCoreStorePats<truncstorei8, ST32_b>;
defm : TriCoreStorePats<truncstorei16, ST32_h>;

// Hardware Atomic Load/Store Patterns (up to 32-bit; fences inserted by AtomicExpandPass)
defm : TriCoreLoadPats<atomic_load_32, LD32_w>;
defm : TriCoreLoadPats<atomic_load_sext_8, LD32_b>;
defm : TriCoreLoadPats<atomic_load_azext_8, LD32_bu>;
defm : TriCoreLoadPats<atomic_load_nonext_8, LD32_bu>;
defm : TriCoreLoadPats<atomic_load_sext_16, LD32_h>;
defm : TriCoreLoadPats<atomic_load_azext_16, LD32_hu>;
defm : TriCoreLoadPats<atomic_load_nonext_16, LD32_hu>;

defm : TriCoreStorePats<atomic_store_32, ST32_w>;
defm : TriCoreStorePats<atomic_store_8, ST32_b>;
defm : TriCoreStorePats<atomic_store_16, ST32_h>;

let mayLoad = 1, mayStore = 1 in {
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
} // mayLoad = 1, mayStore = 1

def : Pat<(i32 (atomic_swap_i32 DataRegs:$ptr, DataRegs:$val)),
          (SWAP32_w (MOV_A32_rd DataRegs:$ptr), 0, DataRegs:$val)>;

let isPseudo = 1, usesCustomInserter = 1, mayLoad = 1, mayStore = 1 in
def ATOMIC_CMP_SWAP_W32_PSEUDO
    : InstTC16<(outs DataRegs:$old),
               (ins DataRegs:$ptr, DataRegs:$cmp, DataRegs:$swap),
               "# ATOMIC_CMP_SWAP_W32 $old, $ptr, $cmp, $swap",
               [(set (i32 DataRegs:$old),
                     (atomic_cmp_swap_i32 DataRegs:$ptr, DataRegs:$cmp,
                                          DataRegs:$swap))]> {
  let Inst{15-0} = 0;
}

let Predicates = [OptForSize], AddedComplexity = 2 in {
def : Pat<(i32 (load DataRegs:$ptr)),
          (LD16_w (MOV_A32_rd DataRegs:$ptr))>;
def : Pat<(store (i32 DataRegs:$val), DataRegs:$ptr),
          (ST16_w (MOV_A32_rd DataRegs:$ptr), DataRegs:$val)>;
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
}

def JEQ32_rr  : InstTC_BRR<0x5F, 0, "jeq">;
def JNE32_rr  : InstTC_BRR<0x5F, 1, "jne">;
def JLT32_rr  : InstTC_BRR<0x3F, 0, "jlt">;
def JLTU32_rr : InstTC_BRR<0x3F, 1, "jlt.u">;
def JGE32_rr  : InstTC_BRR<0x7F, 0, "jge">;
def JGEU32_rr : InstTC_BRR<0x7F, 1, "jge.u">;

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

def JI16_a : InstTC16<(outs), (ins AddrRegs:$rs1), "ji $rs1", []> {
  bits<4> rs1;
  let Inst{7-0}   = 0xDC;
  let Inst{11-8}  = rs1;
  let Inst{15-12} = 0x0;
  let isBranch = 1;
  let isIndirectBranch = 1;
  let isTerminator = 1;
  let isBarrier = 1;
}

def RFE16 : InstTC16<(outs), (ins), "rfe", []> {
  let Inst{15-0} = 0x8000;
  let isReturn = 1;
  let isTerminator = 1;
  let isBarrier = 1;
  let hasSideEffects = 1;
}

def ENABLE : InstTC32<(outs), (ins), "enable", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x0D;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

def DISABLE : InstTC32<(outs), (ins), "disable", []> {
  let Inst{7-0}   = 0x0D;
  let Inst{21-8}  = 0;
  let Inst{27-22} = 0x0E;
  let Inst{31-28} = 0;
  let hasSideEffects = 1;
}

//===----------------------------------------------------------------------===//
// Hardware Single-Precision FPU Instructions (+fpu)
//===----------------------------------------------------------------------===//

let Predicates = [HasFPU] in {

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

def : Pat<(f32 (bitconvert (i32 DataRegs:$src))),
          (COPY_TO_REGCLASS DataRegs:$src, DataRegs)>;
def : Pat<(i32 (bitconvert (f32 DataRegs:$src))),
          (COPY_TO_REGCLASS DataRegs:$src, DataRegs)>;

def : Pat<(f32 (load DataRegs:$ptr)),
          (LD32_w (MOV_A32_rd DataRegs:$ptr), 0)>;
def : Pat<(f32 (load (add DataRegs:$ptr, simm10_imm:$off))),
          (LD32_w (MOV_A32_rd DataRegs:$ptr), simm10_imm:$off)>;
def : Pat<(store (f32 DataRegs:$val), DataRegs:$ptr),
          (ST32_w (MOV_A32_rd DataRegs:$ptr), 0, DataRegs:$val)>;
def : Pat<(store (f32 DataRegs:$val), (add DataRegs:$ptr, simm10_imm:$off)),
          (ST32_w (MOV_A32_rd DataRegs:$ptr), simm10_imm:$off, DataRegs:$val)>;

let Predicates = [HasFPU, OptForSize], AddedComplexity = 2 in {
def : Pat<(f32 (load DataRegs:$ptr)),
          (LD16_w (MOV_A32_rd DataRegs:$ptr))>;
def : Pat<(store (f32 DataRegs:$val), DataRegs:$ptr),
          (ST16_w (MOV_A32_rd DataRegs:$ptr), DataRegs:$val)>;
}

def : Pat<(f32 (select (i32 DataRegs:$cond), (f32 DataRegs:$tval),
                       (f32 DataRegs:$fval))),
          (SEL32_rrr DataRegs:$cond, DataRegs:$tval, DataRegs:$fval)>;

} // Predicates = [HasFPU]

def : Pat<(TriCoreCall tglobaladdr:$disp), (CALL32 tglobaladdr:$disp)>;
def : Pat<(TriCoreCall texternalsym:$disp), (CALL32 texternalsym:$disp)>;
def : Pat<(brind (i32 DataRegs:$ptr)),
          (JI16_a (MOV_A32_rd DataRegs:$ptr))>;
