//===-- RH850AsmParser.cpp - Parse RH850 assembly to MCInst ---------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/ADT/StringSwitch.h"
#include "llvm/ADT/Twine.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCParser/AsmLexer.h"
#include "llvm/MC/MCParser/MCParsedAsmOperand.h"
#include "llvm/MC/MCParser/MCTargetAsmParser.h"
#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/MCSymbol.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Casting.h"
#include "llvm/Support/Compiler.h"
#include <cstdint>
#include <initializer_list>
#include <memory>

using namespace llvm;

namespace {

static constexpr MCPhysReg RH850Gprs[32] = {
    RH850::R0,  RH850::R1,  RH850::R2,  RH850::R3,  RH850::R4,  RH850::R5,
    RH850::R6,  RH850::R7,  RH850::R8,  RH850::R9,  RH850::R10, RH850::R11,
    RH850::R12, RH850::R13, RH850::R14, RH850::R15, RH850::R16, RH850::R17,
    RH850::R18, RH850::R19, RH850::R20, RH850::R21, RH850::R22, RH850::R23,
    RH850::R24, RH850::R25, RH850::R26, RH850::R27, RH850::R28, RH850::R29,
    RH850::R30, RH850::R31,
};

class RH850Operand : public MCParsedAsmOperand {
  enum KindTy { k_Token, k_Register, k_Expr, k_Mem, k_Range } Kind;
  std::string Tok;
  MCRegister Reg;
  const MCExpr *Expr = nullptr;
  MCRegister BaseReg;
  const MCExpr *OffsetExpr = nullptr;
  int64_t RangeStart = 0;
  int64_t RangeEnd = 0;
  SMLoc Start, End;

public:
  RH850Operand(StringRef T, SMLoc S, SMLoc E)
      : Kind(k_Token), Tok(T.str()), Start(S), End(E) {}
  RH850Operand(MCRegister R, SMLoc S, SMLoc E)
      : Kind(k_Register), Reg(R), Start(S), End(E) {}
  RH850Operand(const MCExpr *E, SMLoc S, SMLoc EndLoc)
      : Kind(k_Expr), Expr(E), Start(S), End(EndLoc) {}
  RH850Operand(MCRegister Base, const MCExpr *Off, SMLoc S, SMLoc EndLoc)
      : Kind(k_Mem), BaseReg(Base), OffsetExpr(Off), Start(S), End(EndLoc) {}
  RH850Operand(int64_t RS, int64_t RE, SMLoc S, SMLoc EndLoc)
      : Kind(k_Range), RangeStart(RS), RangeEnd(RE), Start(S), End(EndLoc) {}

  bool isToken() const override { return Kind == k_Token; }
  bool isImm() const override { return Kind == k_Expr; }
  bool isReg() const override { return Kind == k_Register; }
  MCRegister getReg() const override { return Reg; }
  bool isMem() const override { return Kind == k_Mem; }
  bool isRange() const { return Kind == k_Range; }
  StringRef getToken() const { return Tok; }
  const MCExpr *getExpr() const { return Expr; }
  MCRegister getMemBase() const { return BaseReg; }
  const MCExpr *getMemOffset() const { return OffsetExpr; }
  int64_t getRangeStart() const { return RangeStart; }
  int64_t getRangeEnd() const { return RangeEnd; }
  SMLoc getStartLoc() const override { return Start; }
  SMLoc getEndLoc() const override { return End; }

  bool evalConstImm(int64_t &Val) const {
    return Kind == k_Expr && Expr->evaluateAsAbsolute(Val);
  }

  void print(raw_ostream &OS, const MCAsmInfo &) const override {
    if (Kind == k_Token)
      OS << "Tok(" << Tok << ")";
    else if (Kind == k_Register)
      OS << "Reg(" << Reg.id() << ")";
    else if (Kind == k_Expr)
      OS << "Expr";
    else if (Kind == k_Range)
      OS << "Range(" << RangeStart << "-" << RangeEnd << ")";
    else
      OS << "Mem(Reg=" << BaseReg.id() << ")";
  }
};

static constexpr MCPhysReg RH850GprPairs[12] = {
    RH850::R6_R7,   RH850::R8_R9,   RH850::R10_R11, RH850::R12_R13,
    RH850::R14_R15, RH850::R16_R17, RH850::R18_R19, RH850::R20_R21,
    RH850::R22_R23, RH850::R24_R25, RH850::R26_R27, RH850::R28_R29,
};

static int getRH850RegNum(MCRegister Reg) {
  for (int i = 0; i < 32; ++i)
    if (RH850Gprs[i] == Reg)
      return i;
  return -1;
}

static MCRegister gprToGPR64(MCRegister Reg) {
  int Num = getRH850RegNum(Reg);
  if (Num < 6 || Num > 28 || (Num & 1) != 0)
    return MCRegister();
  return RH850GprPairs[(Num - 6) / 2];
}

static int parseFloatCondCode(const RH850Operand &Op) {
  int64_t Imm = 0;
  if (Op.evalConstImm(Imm) && Imm >= 0 && Imm <= 15)
    return static_cast<int>(Imm);
  if (Op.isImm()) {
    if (const auto *Sym = dyn_cast<MCSymbolRefExpr>(Op.getExpr())) {
      std::string Lower = Sym->getSymbol().getName().lower();
      return StringSwitch<int>(Lower)
          .Case("f", 0)
          .Case("un", 1)
          .Case("eq", 2)
          .Case("ueq", 3)
          .Case("olt", 4)
          .Case("ult", 5)
          .Case("ole", 6)
          .Case("ule", 7)
          .Case("sf", 8)
          .Case("ngle", 9)
          .Case("seq", 10)
          .Case("ngl", 11)
          .Case("lt", 12)
          .Case("nge", 13)
          .Case("le", 14)
          .Case("ngt", 15)
          .Default(-1);
    }
  }
  return -1;
}

static int parseSetfCondCode(const RH850Operand &Op) {
  int64_t Imm = 0;
  if (Op.evalConstImm(Imm) && Imm >= 0 && Imm <= 15)
    return static_cast<int>(Imm);
  if (Op.isImm()) {
    if (const auto *Sym = dyn_cast<MCSymbolRefExpr>(Op.getExpr())) {
      std::string Lower = Sym->getSymbol().getName().lower();
      return StringSwitch<int>(Lower)
          .Case("v", 0)
          .Case("c", 1)
          .Case("l", 1)
          .Case("z", 2)
          .Case("nh", 3)
          .Case("s", 4)
          .Case("n", 4)
          .Case("t", 5)
          .Case("lt", 6)
          .Case("le", 7)
          .Case("nv", 8)
          .Case("nc", 9)
          .Case("nl", 9)
          .Case("nz", 10)
          .Case("h", 11)
          .Case("ns", 12)
          .Case("p", 12)
          .Case("sa", 13)
          .Case("ge", 14)
          .Case("gt", 15)
          .Default(-1);
    }
  }
  return -1;
}

static constexpr MCPhysReg RH850VecRegs[32] = {
    RH850::WR0,  RH850::WR1,  RH850::WR2,  RH850::WR3,  RH850::WR4,  RH850::WR5,
    RH850::WR6,  RH850::WR7,  RH850::WR8,  RH850::WR9,  RH850::WR10, RH850::WR11,
    RH850::WR12, RH850::WR13, RH850::WR14, RH850::WR15, RH850::WR16, RH850::WR17,
    RH850::WR18, RH850::WR19, RH850::WR20, RH850::WR21, RH850::WR22, RH850::WR23,
    RH850::WR24, RH850::WR25, RH850::WR26, RH850::WR27, RH850::WR28, RH850::WR29,
    RH850::WR30, RH850::WR31,
};

static bool isRH850VecReg(MCRegister Reg) {
  for (MCPhysReg V : RH850VecRegs)
    if (V == Reg)
      return true;
  return false;
}

static MCRegister parseRH850RegisterName(StringRef Name) {
  std::string Lower = Name.lower();
  if (Lower == "zero")
    return RH850::R0;
  if (Lower == "sp")
    return RH850::R3;
  if (Lower == "gp")
    return RH850::R4;
  if (Lower == "tp")
    return RH850::R5;
  if (Lower == "ep")
    return RH850::R30;
  if (Lower == "lp")
    return RH850::R31;
  if (Lower.size() >= 3 && Lower[0] == 'w' && Lower[1] == 'r') {
    unsigned Num = 0;
    if (!StringRef(Lower).drop_front(2).getAsInteger(10, Num) && Num < 32)
      return RH850VecRegs[Num];
  }
  if (Lower.size() >= 2 && Lower[0] == 'r') {
    unsigned Num = 0;
    if (!StringRef(Lower).drop_front(1).getAsInteger(10, Num) && Num < 32)
      return RH850Gprs[Num];
  }
  return MCRegister();
}

enum class MatchResult {
  Matched,
  NoMatch,
  Error,
};

struct AlignedMemDesc {
  unsigned Opc;
  unsigned AlignMask;
};

struct ShortMemDesc {
  unsigned Opc;
  int64_t MaxOff;
  unsigned AlignMask;
};

struct VecLaneMemDesc {
  unsigned Opc;
  int64_t MaxImm;
  unsigned AlignMask;
};

static const RH850Operand &getOperand(const OperandVector &Operands,
                                      size_t Idx) {
  return static_cast<const RH850Operand &>(*Operands[Idx]);
}

static MCOperand regOp(MCRegister R) { return MCOperand::createReg(R); }
static MCOperand regOp(const RH850Operand &Op) {
  return MCOperand::createReg(Op.getReg());
}
static MCOperand baseOp(const RH850Operand &Op) {
  return MCOperand::createReg(Op.getMemBase());
}
static MCOperand immOp(int64_t V) { return MCOperand::createImm(V); }
static MCOperand exprOp(const RH850Operand &Op) {
  return MCOperand::createExpr(Op.getExpr());
}

static bool hasZeroOffset(const RH850Operand &MemOp) {
  int64_t Off = 0;
  return MemOp.getMemOffset()->evaluateAsAbsolute(Off) && Off == 0;
}

template <typename... Ops>
static MatchResult emitInst(MCInst &Inst, unsigned Opc, Ops &&...Operands) {
  Inst.setOpcode(Opc);
  (Inst.addOperand(std::forward<Ops>(Operands)), ...);
  return MatchResult::Matched;
}

class RH850AsmParser : public MCTargetAsmParser {
  MCAsmParser &Parser;

  MatchResult error(SMLoc Loc, const Twine &Msg) {
    Parser.Error(Loc, Msg);
    return MatchResult::Error;
  }

  bool checkVecRegs(SMLoc IDLoc, StringRef Mnemonic,
                    std::initializer_list<MCRegister> Regs) {
    for (MCRegister R : Regs)
      if (!isRH850VecReg(R))
        return Parser.Error(IDLoc,
                            Mnemonic + " requires wr0..wr31 vector registers");
    return false;
  }

  bool validateSysReg(const OperandVector &Operands, size_t RegIdx,
                      int64_t &RegID, int64_t &SelID) {
    const RH850Operand &RegOp = getOperand(Operands, RegIdx);
    if (!RegOp.evalConstImm(RegID) || RegID < 0 || RegID > 31)
      return Parser.Error(RegOp.getStartLoc(), "expected regID in [0, 31]");
    if (Operands.size() == 4) {
      const RH850Operand &SelOp = getOperand(Operands, 3);
      if (!SelOp.isImm() || !SelOp.evalConstImm(SelID) || SelID < 0 ||
          SelID > 31)
        return Parser.Error(SelOp.getStartLoc(), "expected selID in [0, 31]");
    }
    return false;
  }

  bool validateShortMem(const RH850Operand &MemOp, StringRef Mnemonic,
                        ShortMemDesc Desc, int64_t &Off) {
    if (MemOp.getMemBase().id() != RH850::R30)
      return Parser.Error(MemOp.getStartLoc(),
                          Mnemonic + " requires [ep] (r30) base");
    if (!MemOp.getMemOffset()->evaluateAsAbsolute(Off) || Off < 0)
      return Parser.Error(MemOp.getStartLoc(),
                          Mnemonic + " expects non-negative offset");
    if (Off > Desc.MaxOff || (Off & Desc.AlignMask) != 0)
      return Parser.Error(MemOp.getStartLoc(),
                          Mnemonic + " offset out of range or misaligned");
    return false;
  }

  bool validateVecAlignedMem(SMLoc IDLoc, StringRef Mnemonic,
                             const RH850Operand &MemOp,
                             const RH850Operand &VecOp, unsigned AlignMask,
                             int64_t &Off) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    if (!MemOp.getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & AlignMask) != 0)
      return Parser.Error(MemOp.getStartLoc(),
                          Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(VecOp.getReg()))
      return Parser.Error(VecOp.getStartLoc(),
                          Mnemonic + " requires wr0..wr31 register");
    return false;
  }

  bool validateVecLaneMem(SMLoc IDLoc, StringRef Mnemonic,
                          const RH850Operand &ImmOp, const RH850Operand &MemOp,
                          const RH850Operand &VecOp, VecLaneMemDesc Desc,
                          int64_t &LaneImm, int64_t &Off) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    if (!ImmOp.evalConstImm(LaneImm) || LaneImm < 0 || LaneImm > Desc.MaxImm)
      return Parser.Error(ImmOp.getStartLoc(),
                          Mnemonic + " immediate out of range");
    if (!MemOp.getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & Desc.AlignMask) != 0)
      return Parser.Error(MemOp.getStartLoc(),
                          Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(VecOp.getReg()))
      return Parser.Error(VecOp.getStartLoc(),
                          Mnemonic + " requires wr0..wr31 register");
    return false;
  }

  MatchResult matchLdsr(const OperandVector &Operands, MCInst &Inst);
  MatchResult matchStsr(const OperandVector &Operands, MCInst &Inst);
  MatchResult matchCmpf(SMLoc IDLoc, StringRef Mnemonic,
                        const OperandVector &Operands, MCInst &Inst);

  MatchResult match1Op(StringRef Mnemonic, MCInst &Inst);
  MatchResult match2Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match3Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match4Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match5Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);

  bool matchAndEmitInstruction(SMLoc IDLoc, unsigned &Opcode,
                               OperandVector &Operands, MCStreamer &Out,
                               uint64_t &ErrorInfo,
                               bool MatchingInlineAsm) override;

  bool parseRegister(MCRegister &Reg, SMLoc &StartLoc, SMLoc &EndLoc) override;
  ParseStatus tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                               SMLoc &EndLoc) override;

  bool parseInstruction(ParseInstructionInfo &Info, StringRef Name,
                        SMLoc NameLoc, OperandVector &Operands) override;

  bool parseOperand(OperandVector &Operands, bool AllowRange = false);

  ParseStatus parseDirective(AsmToken DirectiveID) override {
    return ParseStatus::NoMatch;
  }

  void convertToMapAndConstraints(unsigned Kind,
                                  const OperandVector &Operands) override {}

public:
  RH850AsmParser(const MCSubtargetInfo &STI, MCAsmParser &Parser,
                 const MCInstrInfo &MII, const MCTargetOptions &Options)
      : MCTargetAsmParser(Options, STI, MII), Parser(Parser) {
    MCAsmParserExtension::Initialize(Parser);
  }
};

} // end anonymous namespace

ParseStatus RH850AsmParser::tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                             SMLoc &EndLoc) {
  const AsmToken &Tok = Parser.getTok();
  if (Tok.isNot(AsmToken::Identifier))
    return ParseStatus::NoMatch;
  MCRegister Candidate = parseRH850RegisterName(Tok.getIdentifier());
  if (!Candidate)
    return ParseStatus::NoMatch;
  StartLoc = Tok.getLoc();
  EndLoc = Tok.getEndLoc();
  Reg = Candidate;
  Parser.Lex();
  return ParseStatus::Success;
}

bool RH850AsmParser::parseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                   SMLoc &EndLoc) {
  if (tryParseRegister(Reg, StartLoc, EndLoc).isSuccess())
    return false;
  StartLoc = Parser.getTok().getLoc();
  EndLoc = Parser.getTok().getEndLoc();
  return Parser.Error(StartLoc, "expected RH850 register");
}

bool RH850AsmParser::parseOperand(OperandVector &Operands, bool AllowRange) {
  SMLoc S = Parser.getTok().getLoc();

  // Memory operand with implicit zero displacement: [reg]
  if (Parser.getTok().is(AsmToken::LBrac)) {
    Parser.Lex(); // consume '['
    MCRegister BaseReg;
    SMLoc RegS, RegE;
    if (parseRegister(BaseReg, RegS, RegE))
      return true;
    if (Parser.getTok().isNot(AsmToken::RBrac))
      return Parser.Error(Parser.getTok().getLoc(), "expected ']'");
    SMLoc E = Parser.getTok().getEndLoc();
    Parser.Lex(); // consume ']'
    Operands.push_back(std::make_unique<RH850Operand>(
        BaseReg, MCConstantExpr::create(0, getContext()), S, E));
    return false;
  }

  // Register operand (or register range rh-rt for pushsp/popsp)
  MCRegister Reg;
  SMLoc RegS, RegE;
  if (tryParseRegister(Reg, RegS, RegE).isSuccess()) {
    if (AllowRange && Parser.getTok().is(AsmToken::Minus)) {
      Parser.Lex(); // consume '-'
      MCRegister EndReg;
      SMLoc EndRegS, EndRegE;
      if (parseRegister(EndReg, EndRegS, EndRegE))
        return true;
      int StartNum = getRH850RegNum(Reg);
      int EndNum = getRH850RegNum(EndReg);
      if (StartNum < 0 || EndNum < 0 || StartNum > EndNum)
        return Parser.Error(S, "invalid RH850 register range");
      Operands.push_back(std::make_unique<RH850Operand>(StartNum, EndNum, S, EndRegE));
      return false;
    }
    Operands.push_back(std::make_unique<RH850Operand>(Reg, RegS, RegE));
    return false;
  }

  // Numeric range eh-et for ldm.mp/stm.mp
  if (AllowRange && Parser.getTok().is(AsmToken::Integer)) {
    int64_t StartVal = Parser.getTok().getIntVal();
    Parser.Lex();
    if (Parser.getTok().isNot(AsmToken::Minus))
      return Parser.Error(Parser.getTok().getLoc(), "expected '-' in entry range");
    Parser.Lex();
    if (Parser.getTok().isNot(AsmToken::Integer))
      return Parser.Error(Parser.getTok().getLoc(), "expected integer end of range");
    int64_t EndVal = Parser.getTok().getIntVal();
    SMLoc E = Parser.getTok().getEndLoc();
    Parser.Lex();
    if (StartVal < 0 || EndVal > 31 || StartVal > EndVal)
      return Parser.Error(S, "invalid RH850 MPU entry range");
    Operands.push_back(std::make_unique<RH850Operand>(StartVal, EndVal, S, E));
    return false;
  }

  // Expression, optionally followed by [reg] for disp[reg] memory operands
  const MCExpr *Expr = nullptr;
  SMLoc E;
  if (Parser.parseExpression(Expr, E))
    return true;

  if (Parser.getTok().is(AsmToken::LBrac)) {
    Parser.Lex(); // consume '['
    MCRegister BaseReg;
    SMLoc RegS, RegE;
    if (parseRegister(BaseReg, RegS, RegE))
      return true;
    if (Parser.getTok().isNot(AsmToken::RBrac))
      return Parser.Error(Parser.getTok().getLoc(), "expected ']'");
    E = Parser.getTok().getEndLoc();
    Parser.Lex(); // consume ']'
    Operands.push_back(std::make_unique<RH850Operand>(BaseReg, Expr, S, E));
    return false;
  }

  Operands.push_back(std::make_unique<RH850Operand>(Expr, S, E));
  return false;
}

bool RH850AsmParser::parseInstruction(ParseInstructionInfo &Info,
                                      StringRef Name, SMLoc NameLoc,
                                      OperandVector &Operands) {
  std::string Lower = Name.lower();
  Operands.push_back(std::make_unique<RH850Operand>(Lower, NameLoc, NameLoc));

  bool AllowRange = (Lower == "pushsp" || Lower == "popsp" ||
                     Lower == "ldm.mp" || Lower == "stm.mp");
  if (Parser.getLexer().isNot(AsmToken::EndOfStatement)) {
    if (parseOperand(Operands, AllowRange))
      return true;
    while (Parser.getLexer().is(AsmToken::Comma)) {
      Parser.Lex(); // consume ','
      if (parseOperand(Operands, AllowRange))
        return true;
    }
  }

  if (Parser.getLexer().isNot(AsmToken::EndOfStatement))
    return Parser.Error(Parser.getTok().getLoc(),
                        "unexpected token in RH850 instruction");
  Parser.Lex(); // consume EndOfStatement
  return false;
}

MatchResult RH850AsmParser::matchLdsr(const OperandVector &Operands,
                                      MCInst &Inst) {
  int64_t RegID = 0, SelID = 0;
  if (validateSysReg(Operands, 2, RegID, SelID))
    return MatchResult::Error;
  return emitInst(Inst, RH850::LDSR, regOp(getOperand(Operands, 1)),
                  immOp(RegID), immOp(SelID));
}

MatchResult RH850AsmParser::matchStsr(const OperandVector &Operands,
                                      MCInst &Inst) {
  int64_t RegID = 0, SelID = 0;
  if (validateSysReg(Operands, 1, RegID, SelID))
    return MatchResult::Error;
  return emitInst(Inst, RH850::STSR, regOp(getOperand(Operands, 2)),
                  immOp(RegID), immOp(SelID));
}

MatchResult RH850AsmParser::matchCmpf(SMLoc IDLoc, StringRef Mnemonic,
                                      const OperandVector &Operands,
                                      MCInst &Inst) {
  unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                     .Case("cmpf.s", RH850::CMPF_S32)
                     .Case("cmpf.d", RH850::CMPF_D32)
                     .Default(0);
  if (!Opc)
    return MatchResult::NoMatch;
  if (!getSTI().hasFeature(RH850::FeatureFPU))
    return error(IDLoc, Mnemonic + " requires +fpu target feature");
  const RH850Operand &Op1 = getOperand(Operands, 1);
  const RH850Operand &Op2 = getOperand(Operands, 2);
  const RH850Operand &Op3 = getOperand(Operands, 3);
  int FC = parseFloatCondCode(Op1);
  if (FC < 0)
    return error(Op1.getStartLoc(), "invalid RH850 float condition code");
  if (Operands.size() == 5) {
    const RH850Operand &Op4 = getOperand(Operands, 4);
    int64_t FCBit = 0;
    if (!Op4.evalConstImm(FCBit) || FCBit != 0)
      return error(Op4.getStartLoc(), "only fcbit 0 is currently supported");
  }
  if (Opc == RH850::CMPF_S32)
    return emitInst(Inst, RH850::CMPF_S32, immOp(FC), regOp(Op2), regOp(Op3));
  MCRegister P2 = gprToGPR64(Op2.getReg());
  MCRegister P3 = gprToGPR64(Op3.getReg());
  if (!P2 || !P3)
    return error(IDLoc, "cmpf.d requires even GPR pairs r6..r28");
  return emitInst(Inst, RH850::CMPF_D32, immOp(FC), regOp(P2), regOp(P3));
}

MatchResult RH850AsmParser::match1Op(StringRef Mnemonic, MCInst &Inst) {
  unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                     .Case("nop", RH850::NOP16)
                     .Case("syncm", RH850::SYNCM)
                     .Case("syncp", RH850::SYNCP)
                     .Case("synci", RH850::SYNCI)
                     .Case("synce", RH850::SYNCE)
                     .Case("di", RH850::DI)
                     .Case("ei", RH850::EI)
                     .Case("eiret", RH850::EIRET)
                     .Case("feret", RH850::FERET)
                     .Case("ctret", RH850::CTRET32)
                     .Case("rie", RH850::RIE16)
                     .Case("halt", RH850::HALT)
                     .Case("snooze", RH850::SNOOZE)
                     .Case("resbank", RH850::RESBANK)
                     .Case("cll", RH850::CLL)
                     .Case("trap", RH850::TRAP32)
                     .Case("trfsr", RH850::TRFSR32)
                     .Default(0);
  if (!Opc)
    return MatchResult::NoMatch;
  return emitInst(Inst, Opc);
}

MatchResult RH850AsmParser::match2Op(SMLoc IDLoc, StringRef Mnemonic,
                                     const OperandVector &Operands,
                                     MCInst &Inst) {
  const RH850Operand &Op1 = getOperand(Operands, 1);

  if (Op1.isImm()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("bv", RH850::BV16)
                           .Case("bl", RH850::BLTU16)
                           .Case("bc", RH850::BLTU16)
                           .Case("be", RH850::BEQ16)
                           .Case("bz", RH850::BEQ16)
                           .Case("bnh", RH850::BNH16)
                           .Case("bn", RH850::BN16)
                           .Case("bs", RH850::BN16)
                           .Case("br", RH850::BR16)
                           .Case("blt", RH850::BLT16)
                           .Case("ble", RH850::BLE16)
                           .Case("bnv", RH850::BNV16)
                           .Case("bnl", RH850::BGEU16)
                           .Case("bnc", RH850::BGEU16)
                           .Case("bne", RH850::BNE16)
                           .Case("bnz", RH850::BNE16)
                           .Case("bh", RH850::BH16)
                           .Case("bp", RH850::BP16)
                           .Case("bns", RH850::BP16)
                           .Case("bsa", RH850::BSA16)
                           .Case("bge", RH850::BGE16)
                           .Case("bgt", RH850::BGT16)
                           .Case("jr", RH850::JR32)
                           .Default(0))
      return emitInst(Inst, Opc, exprOp(Op1));
    if (Mnemonic == "trfsr") {
      int64_t FCBit = 0;
      if (!Op1.evalConstImm(FCBit) || FCBit != 0)
        return error(Op1.getStartLoc(), "only trfsr 0 is supported");
      return emitInst(Inst, RH850::TRFSR32);
    }
    if (Mnemonic == "trap") {
      int64_t Vec = 0;
      if (!Op1.evalConstImm(Vec) || Vec != 0)
        return error(Op1.getStartLoc(), "only trap 0 is currently supported");
      return emitInst(Inst, RH850::TRAP32);
    }
    if (Mnemonic == "fetrap") {
      int64_t Vec = 0;
      if (!Op1.evalConstImm(Vec) || Vec < 1 || Vec > 15)
        return error(Op1.getStartLoc(), "fetrap vector must be in [1, 15]");
      return emitInst(Inst, RH850::FETRAP16, immOp(Vec));
    }
    if (Mnemonic == "syscall") {
      int64_t Vec = 0;
      if (!Op1.evalConstImm(Vec) || Vec < 0 || Vec > 255)
        return error(Op1.getStartLoc(), "syscall vector must be in [0, 255]");
      return emitInst(Inst, RH850::SYSCALL32, immOp(Vec));
    }
    if (Mnemonic == "callt") {
      int64_t Idx = 0;
      if (!Op1.evalConstImm(Idx) || Idx < 0 || Idx > 63)
        return error(Op1.getStartLoc(), "callt index must be in [0, 63]");
      return emitInst(Inst, RH850::CALLT16, immOp(Idx));
    }
    if (Mnemonic == "hvtrap") {
      if (!getSTI().hasFeature(RH850::FeatureHV))
        return error(IDLoc, "hvtrap requires +hv target feature");
      int64_t Vec = 0;
      if (!Op1.evalConstImm(Vec) || Vec < 0 || Vec > 31)
        return error(Op1.getStartLoc(), "hvtrap vector must be in [0, 31]");
      return emitInst(Inst, RH850::HVTRAP, immOp(Vec));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isReg()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("sxb", RH850::SXB16)
                           .Case("sxh", RH850::SXH16)
                           .Case("zxb", RH850::ZXB16)
                           .Case("zxh", RH850::ZXH16)
                           .Default(0))
      return emitInst(Inst, Opc, regOp(Op1), regOp(Op1));
    return MatchResult::NoMatch;
  }

  if (Op1.isMem()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("ldm.gsr", RH850::LDM_GSR)
                           .Case("stm.gsr", RH850::STM_GSR)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureHV))
        return error(IDLoc, Mnemonic + " requires +hv target feature");
      if (!hasZeroOffset(Op1))
        return error(Op1.getStartLoc(), Mnemonic + " requires [reg] operand");
      return emitInst(Inst, Opc, baseOp(Op1));
    }
    if (Mnemonic == "jmp") {
      if (!hasZeroOffset(Op1))
        return error(Op1.getStartLoc(), "jmp [reg] expects zero displacement");
      return emitInst(Inst, RH850::JMP_r, baseOp(Op1));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isRange()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("pushsp", RH850::PUSHSP)
                           .Case("popsp", RH850::POPSP)
                           .Default(0))
      return emitInst(Inst, Opc, immOp(Op1.getRangeStart()), immOp(Op1.getRangeEnd()));
  }

  return MatchResult::NoMatch;
}

MatchResult RH850AsmParser::match3Op(SMLoc IDLoc, StringRef Mnemonic,
                                     const OperandVector &Operands,
                                     MCInst &Inst) {
  const RH850Operand &Op1 = getOperand(Operands, 1);
  const RH850Operand &Op2 = getOperand(Operands, 2);

  if (Op1.isReg() && Op2.isReg()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("mov", RH850::MOV16_rr)
                           .Case("cmp", RH850::CMP16_rr)
                           .Case("tst", RH850::TST16_rr)
                           .Case("not", RH850::NOT16_rr)
                           .Case("bsw", RH850::BSW32_r)
                           .Case("bsh", RH850::BSH32_r)
                           .Case("hsw", RH850::HSW32_r)
                           .Case("hsh", RH850::HSH32_r)
                           .Case("sch0r", RH850::SCH0R32_r)
                           .Case("sch1r", RH850::SCH1R32_r)
                           .Case("sch0l", RH850::SCH0L32_r)
                           .Case("sch1l", RH850::SCH1L32_r)
                           .Default(0))
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op1));
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("add", RH850::ADD16_rr)
                           .Case("sub", RH850::SUB16_rr)
                           .Case("and", RH850::AND16_rr)
                           .Case("or", RH850::OR16_rr)
                           .Case("xor", RH850::XOR16_rr)
                           .Case("shl", RH850::SHL32_rr)
                           .Case("shr", RH850::SHR32_rr)
                           .Case("sar", RH850::SAR32_rr)
                           .Case("subr", RH850::SUBR16_rr)
                           .Case("satadd", RH850::SATADD16_rr)
                           .Case("satsub", RH850::SATSUB16_rr)
                           .Default(0))
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op2), regOp(Op1));
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("absf.s", RH850::ABSF_S32_r)
                           .Case("negf.s", RH850::NEGF_S32_r)
                           .Case("sqrtf.s", RH850::SQRTF_S32_r)
                           .Case("trncf.sw", RH850::TRNCF_SW32_r)
                           .Case("cvtf.ws", RH850::CVTF_WS32_r)
                           .Case("trncf.suw", RH850::TRNCF_SUW32_r)
                           .Case("cvtf.uws", RH850::CVTF_UWS32_r)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("sqrtf.d", RH850::SQRTF_D32_r)
                           .Case("absf.d", RH850::ABSF_D32_r)
                           .Case("negf.d", RH850::NEGF_D32_r)
                           .Case("cvtf.ld", RH850::CVTF_LD32_r)
                           .Case("cvtf.uld", RH850::CVTF_ULD32_r)
                           .Case("trncf.dl", RH850::TRNCF_DL32_r)
                           .Case("trncf.dul", RH850::TRNCF_DUL32_r)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      MCRegister P2 = gprToGPR64(Op1.getReg());
      MCRegister P3 = gprToGPR64(Op2.getReg());
      if (!P2 || !P3)
        return error(IDLoc, Mnemonic + " requires even GPR pairs r6..r28");
      return emitInst(Inst, Opc, regOp(P3), regOp(P2));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("cvtf.sd", RH850::CVTF_SD32_r)
                           .Case("cvtf.wd", RH850::CVTF_WD32_r)
                           .Case("cvtf.uwd", RH850::CVTF_UWD32_r)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      MCRegister P3 = gprToGPR64(Op2.getReg());
      if (!P3)
        return error(Op2.getStartLoc(),
                     Mnemonic + " destination requires even GPR pair r6..r28");
      return emitInst(Inst, Opc, regOp(P3), regOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("cvtf.ds", RH850::CVTF_DS32_r)
                           .Case("trncf.dw", RH850::TRNCF_DW32_r)
                           .Case("trncf.duw", RH850::TRNCF_DUW32_r)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      MCRegister P2 = gprToGPR64(Op1.getReg());
      if (!P2)
        return error(Op1.getStartLoc(),
                     Mnemonic + " source requires even GPR pair r6..r28");
      return emitInst(Inst, Opc, regOp(Op2), regOp(P2));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("movv.w4", RH850::MOVV_W4)
                           .Case("absf.s4", RH850::ABSF_S4)
                           .Case("negf.s4", RH850::NEGF_S4)
                           .Case("sqrtf.s4", RH850::SQRTF_S4)
                           .Case("recipf.s4", RH850::RECIPF_S4)
                           .Case("rsqrtf.s4", RH850::RSQRTF_S4)
                           .Case("roundf.sw4", RH850::ROUNDF_SW4)
                           .Case("roundf.suw4", RH850::ROUNDF_SUW4)
                           .Case("trncf.sw4", RH850::TRNCF_SW4)
                           .Case("trncf.suw4", RH850::TRNCF_SUW4)
                           .Case("ceilf.sw4", RH850::CEILF_SW4)
                           .Case("ceilf.suw4", RH850::CEILF_SUW4)
                           .Case("floorf.sw4", RH850::FLOORF_SW4)
                           .Case("floorf.suw4", RH850::FLOORF_SUW4)
                           .Case("cvtf.sw4", RH850::CVTF_SW4)
                           .Case("cvtf.suw4", RH850::CVTF_SUW4)
                           .Case("cvtf.ws4", RH850::CVTF_WS4)
                           .Case("cvtf.uws4", RH850::CVTF_UWS4)
                           .Case("cvtf.hs4", RH850::CVTF_HS4)
                           .Case("cvtf.sh4", RH850::CVTF_SH4)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureSIMD))
        return error(IDLoc, Mnemonic + " requires +simd target feature");
      if (checkVecRegs(IDLoc, Mnemonic, {Op1.getReg(), Op2.getReg()}))
        return MatchResult::Error;
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op1));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isImm() && Op2.isReg()) {
    if (Mnemonic == "mov") {
      int64_t Imm = 0;
      if (Op1.evalConstImm(Imm)) {
        unsigned Opc = (isInt<5>(Imm) && Op2.getReg().id() != RH850::R0)
                           ? RH850::MOV16_ri
                           : RH850::MOV48_ri;
        return emitInst(Inst, Opc, regOp(Op2), immOp(Imm));
      }
      return emitInst(Inst, RH850::MOV48_sym, regOp(Op2), exprOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("add", RH850::ADD16_ri)
                           .Case("satadd", RH850::SATADD16_ri)
                           .Default(0)) {
      int64_t Imm = 0;
      if (!Op1.evalConstImm(Imm) || !isInt<5>(Imm))
        return error(Op1.getStartLoc(), Mnemonic + " imm5 expects constant in [-16, 15]");
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op2), immOp(Imm));
    }
    if (Mnemonic == "cmp") {
      int64_t Imm = 0;
      if (!Op1.evalConstImm(Imm) || !isInt<5>(Imm))
        return error(Op1.getStartLoc(), "cmp imm5 expects constant in [-16, 15]");
      return emitInst(Inst, RH850::CMP16_ri, regOp(Op2), immOp(Imm));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("shl", RH850::SHL16_ri)
                           .Case("shr", RH850::SHR16_ri)
                           .Case("sar", RH850::SAR16_ri)
                           .Default(0)) {
      int64_t Imm = 0;
      if (!Op1.evalConstImm(Imm) || Imm < 0 || Imm > 31)
        return error(Op1.getStartLoc(), Mnemonic + " imm5 expects constant in [0, 31]");
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op2), immOp(Imm));
    }
    if (Mnemonic == "setf") {
      int CC = parseSetfCondCode(Op1);
      if (CC < 0)
        return error(Op1.getStartLoc(), "invalid RH850 condition code");
      return emitInst(Inst, RH850::SETF32, regOp(Op2), immOp(CC));
    }
    if (Mnemonic == "stsr")
      return matchStsr(Operands, Inst);
    if (Mnemonic == "trfsrv.w4") {
      if (!getSTI().hasFeature(RH850::FeatureSIMD))
        return error(IDLoc, "trfsrv.w4 requires +simd target feature");
      int64_t Imm3 = 0;
      if (!Op1.evalConstImm(Imm3) || Imm3 < 0 || Imm3 > 7)
        return error(Op1.getStartLoc(), "trfsrv.w4 imm3 must be in [0, 7]");
      if (!isRH850VecReg(Op2.getReg()))
        return error(Op2.getStartLoc(), "trfsrv.w4 requires wr0..wr31 vector register");
      return emitInst(Inst, RH850::TRFSRV_W4, immOp(Imm3), regOp(Op2));
    }
    if (Mnemonic == "jarl" && Op2.getReg().id() == RH850::R31)
      return emitInst(Inst, RH850::JARL32_call, exprOp(Op1));
    return MatchResult::NoMatch;
  }

  if (Op1.isReg() && Op2.isImm()) {
    if (Mnemonic == "ldsr")
      return matchLdsr(Operands, Inst);
    if (Mnemonic == "loop")
      return emitInst(Inst, RH850::LOOP32, regOp(Op1), regOp(Op1), exprOp(Op2));
    return MatchResult::NoMatch;
  }

  if (Op1.isMem() && Op2.isReg()) {
    AlignedMemDesc LD = StringSwitch<AlignedMemDesc>(Mnemonic)
                            .Case("ld.w", {RH850::LD32_w, 1u})
                            .Case("ld.h", {RH850::LD32_h, 1u})
                            .Case("ld.hu", {RH850::LD32_hu, 1u})
                            .Case("ld.b", {RH850::LD32_b, 0u})
                            .Case("ld.bu", {RH850::LD32_bu, 0u})
                            .Default({0, 0u});
    if (LD.Opc) {
      int64_t Off = 0;
      if (!Op1.getMemOffset()->evaluateAsAbsolute(Off)) {
        if (Op1.getMemBase().id() != RH850::R4)
          return error(Op1.getStartLoc(), "expected simm16 offset");
        unsigned SdaOpc = StringSwitch<unsigned>(Mnemonic)
                              .Case("ld.w", RH850::LD32_w_sda)
                              .Case("ld.h", RH850::LD32_h_sda)
                              .Case("ld.hu", RH850::LD32_hu_sda)
                              .Case("ld.b", RH850::LD32_b_sda)
                              .Case("ld.bu", RH850::LD32_bu_sda)
                              .Default(0);
        return emitInst(Inst, SdaOpc, regOp(Op2),
                        MCOperand::createExpr(Op1.getMemOffset()));
      }
      if (!isInt<16>(Off))
        return error(Op1.getStartLoc(), "expected simm16 offset");
      if ((Off & LD.AlignMask) != 0)
        return error(Op1.getStartLoc(), Mnemonic + " offset must be 2-byte aligned");
      return emitInst(Inst, LD.Opc, regOp(Op2), baseOp(Op1), immOp(Off));
    }
    if (Mnemonic == "sld.w") {
      if (Op1.getMemBase().id() != RH850::R30)
        return error(Op1.getStartLoc(), "sld.w requires [ep] (r30) base");
      int64_t Off = 0;
      if (!Op1.getMemOffset()->evaluateAsAbsolute(Off) || Off < 0 ||
          Off > 252 || (Off & 3) != 0)
        return error(Op1.getStartLoc(),
                     "sld.w offset must be 4-byte aligned in [0, 252]");
      return emitInst(Inst, RH850::SLD16_w, regOp(Op2), immOp(Off));
    }
    ShortMemDesc SLD = StringSwitch<ShortMemDesc>(Mnemonic)
                           .Case("sld.b", {RH850::SLD16_b, 127, 0u})
                           .Case("sld.bu", {RH850::SLD16_bu, 15, 0u})
                           .Case("sld.h", {RH850::SLD16_h, 254, 1u})
                           .Case("sld.hu", {RH850::SLD16_hu, 30, 1u})
                           .Default({0, 0, 0u});
    if (SLD.Opc) {
      int64_t Off = 0;
      if (validateShortMem(Op1, Mnemonic, SLD, Off))
        return MatchResult::Error;
      return emitInst(Inst, SLD.Opc, regOp(Op2), immOp(Off));
    }
    if (Mnemonic == "ldl.w") {
      if (!hasZeroOffset(Op1))
        return error(Op1.getStartLoc(), "ldl.w requires [reg] operand");
      return emitInst(Inst, RH850::LDL_W, regOp(Op2), baseOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("ldl.bu", RH850::LDL_BU)
                           .Case("ldl.hu", RH850::LDL_HU)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureG4MH))
        return error(IDLoc, Mnemonic + " requires +g4mh target feature");
      if (!hasZeroOffset(Op1))
        return error(Op1.getStartLoc(), Mnemonic + " requires [reg] operand");
      return emitInst(Inst, Opc, regOp(Op2), baseOp(Op1));
    }
    if (Mnemonic == "ld.dw") {
      int64_t Off = 0;
      if (!Op1.getMemOffset()->evaluateAsAbsolute(Off) || !isInt<23>(Off) ||
          (Off & 1) != 0)
        return error(Op1.getStartLoc(), "ld.dw expects even simm23 offset");
      MCRegister Pair = gprToGPR64(Op2.getReg());
      if (!Pair)
        return error(Op2.getStartLoc(), "ld.dw requires even GPR pair r6..r28");
      return emitInst(Inst, RH850::LD48_dw, regOp(Pair), baseOp(Op1), immOp(Off));
    }
    AlignedMemDesc VLD = StringSwitch<AlignedMemDesc>(Mnemonic)
                             .Case("ldv.qw", {RH850::LDV_QW, 15u})
                             .Case("ldvz.h4", {RH850::LDVZ_H4, 7u})
                             .Default({0, 0u});
    if (VLD.Opc) {
      int64_t Off = 0;
      if (validateVecAlignedMem(IDLoc, Mnemonic, Op1, Op2, VLD.AlignMask, Off))
        return MatchResult::Error;
      return emitInst(Inst, VLD.Opc, regOp(Op2), baseOp(Op1), immOp(Off));
    }
    if (Mnemonic == "jarl" && Op2.getReg().id() == RH850::R31) {
      if (!hasZeroOffset(Op1))
        return error(Op1.getStartLoc(), "jarl [reg] expects zero displacement");
      return emitInst(Inst, RH850::JARL32_r, baseOp(Op1));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isReg() && Op2.isMem()) {
    AlignedMemDesc ST = StringSwitch<AlignedMemDesc>(Mnemonic)
                            .Case("st.w", {RH850::ST32_w, 1u})
                            .Case("st.h", {RH850::ST32_h, 1u})
                            .Case("st.b", {RH850::ST32_b, 0u})
                            .Default({0, 0u});
    if (ST.Opc) {
      int64_t Off = 0;
      if (!Op2.getMemOffset()->evaluateAsAbsolute(Off)) {
        if (Op2.getMemBase().id() != RH850::R4)
          return error(Op2.getStartLoc(), "expected simm16 offset");
        unsigned SdaOpc = StringSwitch<unsigned>(Mnemonic)
                              .Case("st.w", RH850::ST32_w_sda)
                              .Case("st.h", RH850::ST32_h_sda)
                              .Case("st.b", RH850::ST32_b_sda)
                              .Default(0);
        return emitInst(Inst, SdaOpc, regOp(Op1),
                        MCOperand::createExpr(Op2.getMemOffset()));
      }
      if (!isInt<16>(Off))
        return error(Op2.getStartLoc(), "expected simm16 offset");
      if ((Off & ST.AlignMask) != 0)
        return error(Op2.getStartLoc(), Mnemonic + " offset must be 2-byte aligned");
      return emitInst(Inst, ST.Opc, regOp(Op1), baseOp(Op2), immOp(Off));
    }
    if (Mnemonic == "sst.w") {
      if (Op2.getMemBase().id() != RH850::R30)
        return error(Op2.getStartLoc(), "sst.w requires [ep] (r30) base");
      int64_t Off = 0;
      if (!Op2.getMemOffset()->evaluateAsAbsolute(Off) || Off < 0 ||
          Off > 252 || (Off & 3) != 0)
        return error(Op2.getStartLoc(),
                     "sst.w offset must be 4-byte aligned in [0, 252]");
      return emitInst(Inst, RH850::SST16_w, regOp(Op1), immOp(Off));
    }
    ShortMemDesc SST = StringSwitch<ShortMemDesc>(Mnemonic)
                           .Case("sst.b", {RH850::SST16_b, 127, 0u})
                           .Case("sst.h", {RH850::SST16_h, 254, 1u})
                           .Default({0, 0, 0u});
    if (SST.Opc) {
      int64_t Off = 0;
      if (validateShortMem(Op2, Mnemonic, SST, Off))
        return MatchResult::Error;
      return emitInst(Inst, SST.Opc, regOp(Op1), immOp(Off));
    }
    if (Mnemonic == "stc.w") {
      if (!hasZeroOffset(Op2))
        return error(Op2.getStartLoc(), "stc.w requires [reg] operand");
      return emitInst(Inst, RH850::STC_W, regOp(Op1), regOp(Op1), baseOp(Op2));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("set1", RH850::SET1_reg)
                           .Case("not1", RH850::NOT1_reg)
                           .Case("clr1", RH850::CLR1_reg)
                           .Case("tst1", RH850::TST1_reg)
                           .Default(0)) {
      if (!hasZeroOffset(Op2))
        return error(Op2.getStartLoc(), Mnemonic + " reg2, [reg1] requires zero displacement");
      return emitInst(Inst, Opc, regOp(Op1), baseOp(Op2));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("stc.b", RH850::STC_B)
                           .Case("stc.h", RH850::STC_H)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureG4MH))
        return error(IDLoc, Mnemonic + " requires +g4mh target feature");
      if (!hasZeroOffset(Op2))
        return error(Op2.getStartLoc(), Mnemonic + " requires [reg] operand");
      return emitInst(Inst, Opc, regOp(Op1), regOp(Op1), baseOp(Op2));
    }
    if (Mnemonic == "st.dw") {
      int64_t Off = 0;
      if (!Op2.getMemOffset()->evaluateAsAbsolute(Off) || !isInt<23>(Off) ||
          (Off & 1) != 0)
        return error(Op2.getStartLoc(), "st.dw expects even simm23 offset");
      MCRegister Pair = gprToGPR64(Op1.getReg());
      if (!Pair)
        return error(Op1.getStartLoc(), "st.dw requires even GPR pair r6..r28");
      return emitInst(Inst, RH850::ST48_dw, regOp(Pair), baseOp(Op2), immOp(Off));
    }
    AlignedMemDesc VST = StringSwitch<AlignedMemDesc>(Mnemonic)
                             .Case("stv.qw", {RH850::STV_QW, 15u})
                             .Case("stvz.h4", {RH850::STVZ_H4, 7u})
                             .Default({0, 0u});
    if (VST.Opc) {
      int64_t Off = 0;
      if (validateVecAlignedMem(IDLoc, Mnemonic, Op2, Op1, VST.AlignMask, Off))
        return MatchResult::Error;
      return emitInst(Inst, VST.Opc, regOp(Op1), baseOp(Op2), immOp(Off));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isImm() && Op2.isMem()) {
    if (Mnemonic == "cache") {
      int64_t CacheOp = 0;
      if (!Op1.evalConstImm(CacheOp) || CacheOp < 0 || CacheOp > 127)
        return error(Op1.getStartLoc(), "expected cacheop in [0, 127]");
      if (!hasZeroOffset(Op2))
        return error(Op2.getStartLoc(), "cache expects [reg] operand");
      return emitInst(Inst, RH850::CACHE, immOp(CacheOp), baseOp(Op2));
    }
    if (Mnemonic == "pref") {
      int64_t PrefOp = 0;
      if (!Op1.evalConstImm(PrefOp) || PrefOp < 0 || PrefOp > 31)
        return error(Op1.getStartLoc(), "expected prefop in [0, 31]");
      if (!hasZeroOffset(Op2))
        return error(Op2.getStartLoc(), "pref expects [reg] operand");
      return emitInst(Inst, RH850::PREF, immOp(PrefOp), baseOp(Op2));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("set1", RH850::SET1_imm)
                           .Case("not1", RH850::NOT1_imm)
                           .Case("clr1", RH850::CLR1_imm)
                           .Case("tst1", RH850::TST1_imm)
                           .Default(0)) {
      int64_t Bit = 0, Off = 0;
      if (!Op1.evalConstImm(Bit) || Bit < 0 || Bit > 7)
        return error(Op1.getStartLoc(), "expected bit#3 in [0, 7]");
      if (!Op2.getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off))
        return error(Op2.getStartLoc(), "expected simm16 offset");
      return emitInst(Inst, Opc, immOp(Bit), baseOp(Op2), immOp(Off));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isMem() && Op2.isRange() && Mnemonic == "ldm.mp") {
    if (!hasZeroOffset(Op1))
      return error(Op1.getStartLoc(), "ldm.mp requires [reg] operand");
    return emitInst(Inst, RH850::LDM_MP, baseOp(Op1),
                    immOp(Op2.getRangeStart()), immOp(Op2.getRangeEnd()));
  }

  if (Op1.isRange() && Op2.isMem() && Mnemonic == "stm.mp") {
    if (!hasZeroOffset(Op2))
      return error(Op2.getStartLoc(), "stm.mp requires [reg] operand");
    return emitInst(Inst, RH850::STM_MP, immOp(Op1.getRangeStart()),
                    immOp(Op1.getRangeEnd()), baseOp(Op2));
  }

  return MatchResult::NoMatch;
}

MatchResult RH850AsmParser::match4Op(SMLoc IDLoc, StringRef Mnemonic,
                                     const OperandVector &Operands,
                                     MCInst &Inst) {
  const RH850Operand &Op1 = getOperand(Operands, 1);
  const RH850Operand &Op2 = getOperand(Operands, 2);
  const RH850Operand &Op3 = getOperand(Operands, 3);

  if (Op1.isReg() && Op2.isReg() && Op3.isReg()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("mul", RH850::MUL32_rrr)
                           .Case("mulu", RH850::MULU32_rrr)
                           .Default(0)) {
      if (Opc == RH850::MUL32_rrr && Op3.getReg().id() == RH850::R0)
        return emitInst(Inst, RH850::MUL32_rr, regOp(Op2), regOp(Op2), regOp(Op1));
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op3), regOp(Op2), regOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("divq", RH850::DIVQ32_rr)
                           .Case("divqu", RH850::DIVQU32_rr)
                           .Case("div", RH850::DIV32_rr)
                           .Case("divu", RH850::DIVU32_rr)
                           .Default(0))
      return emitInst(Inst, Opc, regOp(Op2), regOp(Op3), regOp(Op1), regOp(Op2));
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("satadd", RH850::SATADD32_rrr)
                           .Case("satsub", RH850::SATSUB32_rrr)
                           .Case("shl", RH850::SHL32_rrr)
                           .Case("shr", RH850::SHR32_rrr)
                           .Case("sar", RH850::SAR32_rrr)
                           .Case("rotl", RH850::ROTL32_rr)
                           .Default(0))
      return emitInst(Inst, Opc, regOp(Op3), regOp(Op2), regOp(Op1));
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("addf.s", RH850::ADDF32_rr)
                           .Case("subf.s", RH850::SUBF32_rr)
                           .Case("mulf.s", RH850::MULF32_rr)
                           .Case("divf.s", RH850::DIVF32_rr)
                           .Case("minf.s", RH850::MINF_S32_rr)
                           .Case("maxf.s", RH850::MAXF_S32_rr)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      return emitInst(Inst, Opc, regOp(Op3), regOp(Op2), regOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("fmaf.s", RH850::FMAF_S32_rrr)
                           .Case("fmsf.s", RH850::FMSF_S32_rrr)
                           .Case("fnmaf.s", RH850::FNMAF_S32_rrr)
                           .Case("fnmsf.s", RH850::FNMSF_S32_rrr)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      return emitInst(Inst, Opc, regOp(Op3), regOp(Op1), regOp(Op2), regOp(Op3));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("addf.d", RH850::ADDF_D32_rr)
                           .Case("subf.d", RH850::SUBF_D32_rr)
                           .Case("mulf.d", RH850::MULF_D32_rr)
                           .Case("divf.d", RH850::DIVF_D32_rr)
                           .Case("minf.d", RH850::MINF_D32_rr)
                           .Case("maxf.d", RH850::MAXF_D32_rr)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureFPU))
        return error(IDLoc, Mnemonic + " requires +fpu target feature");
      MCRegister P1 = gprToGPR64(Op1.getReg());
      MCRegister P2 = gprToGPR64(Op2.getReg());
      MCRegister P3 = gprToGPR64(Op3.getReg());
      if (!P1 || !P2 || !P3)
        return error(IDLoc, Mnemonic + " requires even GPR pairs r6..r28");
      return emitInst(Inst, Opc, regOp(P3), regOp(P2), regOp(P1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("addf.s4", RH850::ADDF_S4)
                           .Case("subf.s4", RH850::SUBF_S4)
                           .Case("mulf.s4", RH850::MULF_S4)
                           .Case("maxf.s4", RH850::MAXF_S4)
                           .Case("minf.s4", RH850::MINF_S4)
                           .Case("divf.s4", RH850::DIVF_S4)
                           .Case("addrf.s4", RH850::ADDRF_S4)
                           .Case("subrf.s4", RH850::SUBRF_S4)
                           .Case("mulrf.s4", RH850::MULRF_S4)
                           .Case("maxrf.s4", RH850::MAXRF_S4)
                           .Case("minrf.s4", RH850::MINRF_S4)
                           .Case("addsubf.s4", RH850::ADDSUBF_S4)
                           .Case("subaddf.s4", RH850::SUBADDF_S4)
                           .Case("addsubxf.s4", RH850::ADDSUBXF_S4)
                           .Case("subaddxf.s4", RH850::SUBADDXF_S4)
                           .Case("addsubnf.s4", RH850::ADDSUBNF_S4)
                           .Case("subaddnf.s4", RH850::SUBADDNF_S4)
                           .Case("addsubnxf.s4", RH850::ADDSUBNXF_S4)
                           .Case("subaddnxf.s4", RH850::SUBADDNXF_S4)
                           .Case("addxf.s4", RH850::ADDXF_S4)
                           .Case("subxf.s4", RH850::SUBXF_S4)
                           .Case("mulxf.s4", RH850::MULXF_S4)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureSIMD))
        return error(IDLoc, Mnemonic + " requires +simd target feature");
      if (checkVecRegs(IDLoc, Mnemonic,
                       {Op1.getReg(), Op2.getReg(), Op3.getReg()}))
        return MatchResult::Error;
      return emitInst(Inst, Opc, regOp(Op3), regOp(Op2), regOp(Op1));
    }
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("fmaf.s4", RH850::FMAF_S4)
                           .Case("fmsf.s4", RH850::FMSF_S4)
                           .Case("fnmaf.s4", RH850::FNMAF_S4)
                           .Case("fnmsf.s4", RH850::FNMSF_S4)
                           .Default(0)) {
      if (!getSTI().hasFeature(RH850::FeatureSIMD))
        return error(IDLoc, Mnemonic + " requires +simd target feature");
      if (checkVecRegs(IDLoc, Mnemonic,
                       {Op1.getReg(), Op2.getReg(), Op3.getReg()}))
        return MatchResult::Error;
      return emitInst(Inst, Opc, regOp(Op3), regOp(Op1), regOp(Op2), regOp(Op3));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isReg() && Op2.isImm())
    return Mnemonic == "ldsr" ? matchLdsr(Operands, Inst)
                              : MatchResult::NoMatch;

  if (Op1.isImm() && Op2.isReg()) {
    if (Mnemonic == "stsr")
      return matchStsr(Operands, Inst);

    if (Op3.isReg()) {
      if (Mnemonic == "addi") {
        int64_t Imm = 0;
        if (!Op1.evalConstImm(Imm)) {
          if (Op2.getReg().id() == RH850::R4)
            return emitInst(Inst, RH850::ADDI32_sda, regOp(Op3), exprOp(Op1));
          return error(Op1.getStartLoc(), "expected constant immediate");
        }
        return emitInst(Inst, RH850::ADDI32_ri, regOp(Op3), regOp(Op2), immOp(Imm));
      }
      if (Mnemonic == "rotl") {
        int64_t Imm = 0;
        if (!Op1.evalConstImm(Imm) || Imm < 0 || Imm > 31)
          return error(Op1.getStartLoc(), "rotl imm5 expects constant in [0, 31]");
        return emitInst(Inst, RH850::ROTL32_ri, regOp(Op3), regOp(Op2), immOp(Imm));
      }
      struct Imm16Desc {
        unsigned Opc;
        bool RejectR0;
      };
      Imm16Desc I16 = StringSwitch<Imm16Desc>(Mnemonic)
                          .Case("andi", {RH850::ANDI32_ri, false})
                          .Case("ori", {RH850::ORI32_ri, false})
                          .Case("xori", {RH850::XORI32_ri, false})
                          .Case("movhi", {RH850::MOVHI32_ri, true})
                          .Case("movea", {RH850::MOVEA32_ri, true})
                          .Default({0, false});
      if (I16.Opc) {
        int64_t Imm = 0;
        if (!Op1.evalConstImm(Imm))
          return error(Op1.getStartLoc(), "expected constant immediate");
        if (I16.RejectR0 && Op3.getReg().id() == RH850::R0)
          return error(Op3.getStartLoc(), Mnemonic + " cannot target r0");
        return emitInst(Inst, I16.Opc, regOp(Op3), regOp(Op2), immOp(Imm & 0xFFFF));
      }
      if (Mnemonic == "flpv.s4") {
        if (!getSTI().hasFeature(RH850::FeatureSIMD))
          return error(IDLoc, "flpv.s4 requires +simd target feature");
        int64_t Imm2 = 0;
        if (!Op1.evalConstImm(Imm2) || Imm2 < 0 || Imm2 > 3)
          return error(Op1.getStartLoc(), "flpv.s4 imm2 must be in [0, 3]");
        if (checkVecRegs(IDLoc, Mnemonic, {Op2.getReg(), Op3.getReg()}))
          return MatchResult::Error;
        return emitInst(Inst, RH850::FLPV_S4, regOp(Op3), immOp(Imm2), regOp(Op2));
      }
      return matchCmpf(IDLoc, Mnemonic, Operands, Inst);
    }

    if (Op3.isMem()) {
      VecLaneMemDesc VLS = StringSwitch<VecLaneMemDesc>(Mnemonic)
                               .Case("stv.dw", {RH850::STV_DW, 1, 7u})
                               .Case("stv.w", {RH850::STV_W, 3, 3u})
                               .Default({0, 0, 0u});
      if (VLS.Opc) {
        int64_t LaneImm = 0, Off = 0;
        if (validateVecLaneMem(IDLoc, Mnemonic, Op1, Op3, Op2, VLS, LaneImm,
                               Off))
          return MatchResult::Error;
        return emitInst(Inst, VLS.Opc, immOp(LaneImm), regOp(Op2),
                        baseOp(Op3), immOp(Off));
      }
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isImm() && Op2.isMem() && Op3.isReg()) {
    VecLaneMemDesc VLL = StringSwitch<VecLaneMemDesc>(Mnemonic)
                             .Case("ldv.dw", {RH850::LDV_DW, 3, 7u})
                             .Case("ldv.w", {RH850::LDV_W, 15, 3u})
                             .Default({0, 0, 0u});
    if (VLL.Opc) {
      int64_t LaneImm = 0, Off = 0;
      if (validateVecLaneMem(IDLoc, Mnemonic, Op1, Op2, Op3, VLL, LaneImm, Off))
        return MatchResult::Error;
      return emitInst(Inst, VLL.Opc, regOp(Op3), immOp(LaneImm), baseOp(Op2), immOp(Off));
    }
  }

  if (Op1.isMem() && Op2.isReg() && Op3.isReg() && Mnemonic == "caxi") {
    if (!hasZeroOffset(Op1))
      return error(Op1.getStartLoc(), "caxi requires [reg1] operand");
    return emitInst(Inst, RH850::CAXI, regOp(Op3), baseOp(Op1), regOp(Op2),
                    regOp(Op3));
  }

  return MatchResult::NoMatch;
}

MatchResult RH850AsmParser::match5Op(SMLoc IDLoc, StringRef Mnemonic,
                                     const OperandVector &Operands,
                                     MCInst &Inst) {
  const RH850Operand &Op1 = getOperand(Operands, 1);
  const RH850Operand &Op2 = getOperand(Operands, 2);
  const RH850Operand &Op3 = getOperand(Operands, 3);
  const RH850Operand &Op4 = getOperand(Operands, 4);

  if (Op1.isReg() && Op2.isReg() && Op3.isReg() && Op4.isReg()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("mac", RH850::MAC32)
                           .Case("macu", RH850::MACU32)
                           .Default(0)) {
      MCRegister Pair3 = gprToGPR64(Op3.getReg());
      MCRegister Pair4 = gprToGPR64(Op4.getReg());
      if (!Pair3)
        return error(
            Op3.getStartLoc(),
            Mnemonic + " requires even register pair (r6..r28) for reg3");
      if (!Pair4)
        return error(
            Op4.getStartLoc(),
            Mnemonic + " requires even register pair (r6..r28) for reg4");
      return emitInst(Inst, Opc, regOp(Pair4), regOp(Op1), regOp(Op2), regOp(Pair3));
    }
    if (Mnemonic == "cmovf.w4") {
      if (!getSTI().hasFeature(RH850::FeatureSIMD))
        return error(IDLoc, "cmovf.w4 requires +simd target feature");
      if (checkVecRegs(IDLoc, Mnemonic,
                       {Op1.getReg(), Op2.getReg(), Op3.getReg(),
                        Op4.getReg()}))
        return MatchResult::Error;
      return emitInst(Inst, RH850::CMOVF_W4, regOp(Op4),
                      regOp(Op1), regOp(Op2),
                      regOp(Op3));
    }
    return MatchResult::NoMatch;
  }

  if (Op1.isReg() && Op2.isImm() && Op3.isImm() && Op4.isReg() &&
      Mnemonic == "bins") {
    int64_t Pos = 0, Width = 0;
    if (!Op2.evalConstImm(Pos) || Pos < 0 || Pos > 31)
      return error(Op2.getStartLoc(), "bins pos must be in [0, 31]");
    if (!Op3.evalConstImm(Width) || Width < 1 || Pos + Width > 32)
      return error(Op3.getStartLoc(), "bins pos+width must be in [1, 32]");
    return emitInst(Inst, RH850::BINS32, regOp(Op4),
                    regOp(Op4), regOp(Op1), immOp(Pos),
                    immOp(Width));
  }

  if (Op1.isImm() && Op3.isReg() && Op4.isReg()) {
    if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                           .Case("cmov", RH850::CMOV32_rrr)
                           .Case("adf", RH850::ADF32_rrr)
                           .Case("sbf", RH850::SBF32_rrr)
                           .Default(0)) {
      int CC = parseSetfCondCode(Op1);
      if (CC < 0)
        return error(Op1.getStartLoc(), "invalid RH850 condition code");
      if (Op2.isReg())
        return emitInst(Inst, Opc, regOp(Op4), immOp(CC), regOp(Op2), regOp(Op3));
      if (Opc == RH850::CMOV32_rrr && Op2.isImm()) {
        int64_t Imm = 0;
        if (!Op2.evalConstImm(Imm) || !isInt<5>(Imm))
          return error(Op2.getStartLoc(), "cmov imm5 expects constant in [-16, 15]");
        return emitInst(Inst, RH850::CMOV32_rir, regOp(Op4), immOp(CC),
                        immOp(Imm), regOp(Op3));
      }
      return error(Op2.getStartLoc(), "unexpected operand for " + Mnemonic);
    }

    if (Op2.isReg()) {
      if (unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                             .Case("cmovf.s", RH850::CMOVF_S32)
                             .Case("cmovf.d", RH850::CMOVF_D32)
                             .Default(0)) {
        if (!getSTI().hasFeature(RH850::FeatureFPU))
          return error(IDLoc, Mnemonic + " requires +fpu target feature");
        int64_t FCBit = 0;
        if (!Op1.evalConstImm(FCBit) || FCBit < 0 || FCBit > 7)
          return error(Op1.getStartLoc(), "fcbit must be in [0, 7]");
        if (Opc == RH850::CMOVF_S32)
          return emitInst(Inst, RH850::CMOVF_S32, regOp(Op4),
                          immOp(FCBit), regOp(Op2),
                          regOp(Op3));
        MCRegister P1 = gprToGPR64(Op2.getReg());
        MCRegister P2 = gprToGPR64(Op3.getReg());
        MCRegister P3 = gprToGPR64(Op4.getReg());
        if (!P1 || !P2 || !P3)
          return error(IDLoc, "cmovf.d requires even GPR pairs r6..r28");
        return emitInst(Inst, RH850::CMOVF_D32, regOp(P3), immOp(FCBit),
                        regOp(P1), regOp(P2));
      }
      if (Mnemonic == "cmpf.s4") {
        if (!getSTI().hasFeature(RH850::FeatureSIMD))
          return error(IDLoc, "cmpf.s4 requires +simd target feature");
        int FC = parseFloatCondCode(Op1);
        if (FC < 0)
          return error(Op1.getStartLoc(), "invalid RH850 float condition code");
        if (checkVecRegs(IDLoc, Mnemonic,
                         {Op2.getReg(), Op3.getReg(), Op4.getReg()}))
          return MatchResult::Error;
        return emitInst(Inst, RH850::CMPF_S4, regOp(Op4), immOp(FC),
                        regOp(Op2), regOp(Op3));
      }
      if (Mnemonic == "shflv.w4") {
        if (!getSTI().hasFeature(RH850::FeatureSIMD))
          return error(IDLoc, "shflv.w4 requires +simd target feature");
        int64_t Imm12 = 0;
        if (!Op1.evalConstImm(Imm12) || Imm12 < 0 || Imm12 > 4095)
          return error(Op1.getStartLoc(), "shflv.w4 imm12 must be in [0, 4095]");
        if (checkVecRegs(IDLoc, Mnemonic,
                         {Op2.getReg(), Op3.getReg(), Op4.getReg()}))
          return MatchResult::Error;
        return emitInst(Inst, RH850::SHFLV_W4, regOp(Op4),
                        immOp(Imm12), regOp(Op2), regOp(Op3));
      }
    }
  }

  if (Op1.isImm() && Op2.isReg() && Op3.isReg())
    return matchCmpf(IDLoc, Mnemonic, Operands, Inst);

  return MatchResult::NoMatch;
}

bool RH850AsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid RH850 instruction");

  StringRef Mnemonic = getOperand(Operands, 0).getToken();
  MCInst Inst;
  MatchResult Res = [&] {
    switch (Operands.size()) {
    case 1: return match1Op(Mnemonic, Inst);
    case 2: return match2Op(IDLoc, Mnemonic, Operands, Inst);
    case 3: return match3Op(IDLoc, Mnemonic, Operands, Inst);
    case 4: return match4Op(IDLoc, Mnemonic, Operands, Inst);
    case 5: return match5Op(IDLoc, Mnemonic, Operands, Inst);
    default: return MatchResult::NoMatch;
    }
  }();

  if (Res == MatchResult::Error)
    return true;
  if (Res == MatchResult::NoMatch)
    return Parser.Error(IDLoc,
                        Operands.size() == 1
                            ? "unsupported RH850 mnemonic: " + Mnemonic
                            : "unsupported RH850 instruction or operands: " +
                                  Mnemonic);

  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850AsmParser() {
  RegisterMCAsmParser<RH850AsmParser> X(getTheRH850Target());
}
