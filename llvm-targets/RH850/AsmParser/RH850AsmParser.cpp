//===-- RH850AsmParser.cpp - Parse RH850 assembly to MCInst ---------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/ADT/StringSwitch.h"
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

class RH850AsmParser : public MCTargetAsmParser {
  MCAsmParser &Parser;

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

bool RH850AsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid RH850 instruction");

  StringRef Mnemonic = static_cast<RH850Operand &>(*Operands[0]).getToken();
  auto op = [&](size_t Idx) -> const RH850Operand & {
    return static_cast<const RH850Operand &>(*Operands[Idx]);
  };

  MCInst Inst;
  if (Operands.size() == 1) {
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
      return Parser.Error(IDLoc, "unsupported RH850 mnemonic: " + Mnemonic);
    Inst.setOpcode(Opc);
  } else if (Mnemonic == "trfsr" && Operands.size() == 2 && op(1).isImm()) {
    int64_t FCBit = 0;
    if (!op(1).evalConstImm(FCBit) || FCBit != 0)
      return Parser.Error(op(1).getStartLoc(), "only trfsr 0 is supported");
    Inst.setOpcode(RH850::TRFSR32);
  } else if (Mnemonic == "trap" && Operands.size() == 2 && op(1).isImm()) {
    int64_t Vec = 0;
    if (!op(1).evalConstImm(Vec) || Vec != 0)
      return Parser.Error(op(1).getStartLoc(), "only trap 0 is currently supported");
    Inst.setOpcode(RH850::TRAP32);
  } else if (Mnemonic == "fetrap" && Operands.size() == 2 && op(1).isImm()) {
    int64_t Vec = 0;
    if (!op(1).evalConstImm(Vec) || Vec < 1 || Vec > 15)
      return Parser.Error(op(1).getStartLoc(), "fetrap vector must be in [1, 15]");
    Inst.setOpcode(RH850::FETRAP16);
    Inst.addOperand(MCOperand::createImm(Vec));
  } else if (Mnemonic == "syscall" && Operands.size() == 2 && op(1).isImm()) {
    int64_t Vec = 0;
    if (!op(1).evalConstImm(Vec) || Vec < 0 || Vec > 255)
      return Parser.Error(op(1).getStartLoc(), "syscall vector must be in [0, 255]");
    Inst.setOpcode(RH850::SYSCALL32);
    Inst.addOperand(MCOperand::createImm(Vec));
  } else if (Mnemonic == "callt" && Operands.size() == 2 && op(1).isImm()) {
    int64_t Idx = 0;
    if (!op(1).evalConstImm(Idx) || Idx < 0 || Idx > 63)
      return Parser.Error(op(1).getStartLoc(), "callt index must be in [0, 63]");
    Inst.setOpcode(RH850::CALLT16);
    Inst.addOperand(MCOperand::createImm(Idx));
  } else if ((Mnemonic == "mac" || Mnemonic == "macu") &&
             Operands.size() == 5 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg() && op(4).isReg()) {
    MCRegister Pair3 = gprToGPR64(op(3).getReg());
    MCRegister Pair4 = gprToGPR64(op(4).getReg());
    if (!Pair3)
      return Parser.Error(op(3).getStartLoc(),
                          Mnemonic + " requires even register pair (r6..r28) for reg3");
    if (!Pair4)
      return Parser.Error(op(4).getStartLoc(),
                          Mnemonic + " requires even register pair (r6..r28) for reg4");
    Inst.setOpcode(Mnemonic == "mac" ? RH850::MAC32 : RH850::MACU32);
    Inst.addOperand(MCOperand::createReg(Pair4));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(Pair3));
  } else if (Mnemonic == "hvtrap" && Operands.size() == 2 && op(1).isImm()) {
    if (!getSTI().hasFeature(RH850::FeatureHV))
      return Parser.Error(IDLoc, "hvtrap requires +hv target feature");
    int64_t Vec = 0;
    if (!op(1).evalConstImm(Vec) || Vec < 0 || Vec > 31)
      return Parser.Error(op(1).getStartLoc(), "hvtrap vector must be in [0, 31]");
    Inst.setOpcode(RH850::HVTRAP);
    Inst.addOperand(MCOperand::createImm(Vec));
  } else if ((Mnemonic == "ldm.gsr" || Mnemonic == "stm.gsr") &&
             Operands.size() == 2 && op(1).isMem()) {
    if (!getSTI().hasFeature(RH850::FeatureHV))
      return Parser.Error(IDLoc, Mnemonic + " requires +hv target feature");
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " requires [reg] operand");
    Inst.setOpcode(Mnemonic == "ldm.gsr" ? RH850::LDM_GSR : RH850::STM_GSR);
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
  } else if ((Mnemonic == "pushsp" || Mnemonic == "popsp") &&
             Operands.size() == 2 && op(1).isRange()) {
    Inst.setOpcode(Mnemonic == "pushsp" ? RH850::PUSHSP : RH850::POPSP);
    Inst.addOperand(MCOperand::createImm(op(1).getRangeStart()));
    Inst.addOperand(MCOperand::createImm(op(1).getRangeEnd()));
  } else if (Mnemonic == "jmp" && Operands.size() == 2 && op(1).isMem()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), "jmp [reg] expects zero displacement");
    Inst.setOpcode(RH850::JMP_r);
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
  } else if (Mnemonic == "mov" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isReg()) {
    Inst.setOpcode(RH850::MOV16_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "mov" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int64_t Imm = 0;
    if (op(1).evalConstImm(Imm)) {
      if (isInt<5>(Imm) && op(2).getReg().id() != RH850::R0) {
        Inst.setOpcode(RH850::MOV16_ri);
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createImm(Imm));
      } else {
        Inst.setOpcode(RH850::MOV48_ri);
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createImm(Imm));
      }
    } else {
      Inst.setOpcode(RH850::MOV48_sym);
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
    }
  } else if ((Mnemonic == "add" || Mnemonic == "sub" || Mnemonic == "and" ||
              Mnemonic == "or" || Mnemonic == "xor" || Mnemonic == "shl" ||
              Mnemonic == "shr" || Mnemonic == "sar") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("add", RH850::ADD16_rr)
                       .Case("sub", RH850::SUB16_rr)
                       .Case("and", RH850::AND16_rr)
                       .Case("or", RH850::OR16_rr)
                       .Case("xor", RH850::XOR16_rr)
                       .Case("shl", RH850::SHL32_rr)
                       .Case("shr", RH850::SHR32_rr)
                       .Case("sar", RH850::SAR32_rr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "add" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm) || !isInt<5>(Imm))
      return Parser.Error(op(1).getStartLoc(), "add imm5 expects constant in [-16, 15]");
    Inst.setOpcode(RH850::ADD16_ri);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if (Mnemonic == "setf" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int CC = parseSetfCondCode(op(1));
    if (CC < 0)
      return Parser.Error(op(1).getStartLoc(), "invalid RH850 condition code");
    Inst.setOpcode(RH850::SETF32);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(CC));
  } else if ((Mnemonic == "ld.w" || Mnemonic == "ld.h" || Mnemonic == "ld.hu" ||
              Mnemonic == "ld.b" || Mnemonic == "ld.bu") &&
             Operands.size() == 3 && op(1).isMem() && op(2).isReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off))
      return Parser.Error(op(1).getStartLoc(), "expected simm16 offset");
    if ((Mnemonic == "ld.w" || Mnemonic == "ld.h" || Mnemonic == "ld.hu") &&
        (Off & 1) != 0)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " offset must be 2-byte aligned");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("ld.w", RH850::LD32_w)
                       .Case("ld.h", RH850::LD32_h)
                       .Case("ld.hu", RH850::LD32_hu)
                       .Case("ld.b", RH850::LD32_b)
                       .Case("ld.bu", RH850::LD32_bu)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if (Mnemonic == "sld.w" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isReg()) {
    if (op(1).getMemBase().id() != RH850::R30)
      return Parser.Error(op(1).getStartLoc(), "sld.w requires [ep] (r30) base");
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off < 0 ||
        Off > 252 || (Off & 3) != 0)
      return Parser.Error(op(1).getStartLoc(),
                          "sld.w offset must be 4-byte aligned in [0, 252]");
    Inst.setOpcode(RH850::SLD16_w);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "st.w" || Mnemonic == "st.h" || Mnemonic == "st.b") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off))
      return Parser.Error(op(2).getStartLoc(), "expected simm16 offset");
    if ((Mnemonic == "st.w" || Mnemonic == "st.h") && (Off & 1) != 0)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " offset must be 2-byte aligned");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("st.w", RH850::ST32_w)
                       .Case("st.h", RH850::ST32_h)
                       .Case("st.b", RH850::ST32_b)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if (Mnemonic == "sst.w" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isMem()) {
    if (op(2).getMemBase().id() != RH850::R30)
      return Parser.Error(op(2).getStartLoc(), "sst.w requires [ep] (r30) base");
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off < 0 ||
        Off > 252 || (Off & 3) != 0)
      return Parser.Error(op(2).getStartLoc(),
                          "sst.w offset must be 4-byte aligned in [0, 252]");
    Inst.setOpcode(RH850::SST16_w);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if (Mnemonic == "ldl.w" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), "ldl.w requires [reg] operand");
    Inst.setOpcode(RH850::LDL_W);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
  } else if (Mnemonic == "stc.w" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(2).getStartLoc(), "stc.w requires [reg] operand");
    Inst.setOpcode(RH850::STC_W);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
  } else if (Mnemonic == "ldsr" && (Operands.size() == 3 || Operands.size() == 4) &&
             op(1).isReg() && op(2).isImm()) {
    int64_t RegID = 0, SelID = 0;
    if (!op(2).evalConstImm(RegID) || RegID < 0 || RegID > 31)
      return Parser.Error(op(2).getStartLoc(), "expected regID in [0, 31]");
    if (Operands.size() == 4) {
      if (!op(3).isImm() || !op(3).evalConstImm(SelID) || SelID < 0 || SelID > 31)
        return Parser.Error(op(3).getStartLoc(), "expected selID in [0, 31]");
    }
    Inst.setOpcode(RH850::LDSR);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createImm(RegID));
    Inst.addOperand(MCOperand::createImm(SelID));
  } else if (Mnemonic == "stsr" && (Operands.size() == 3 || Operands.size() == 4) &&
             op(1).isImm() && op(2).isReg()) {
    int64_t RegID = 0, SelID = 0;
    if (!op(1).evalConstImm(RegID) || RegID < 0 || RegID > 31)
      return Parser.Error(op(1).getStartLoc(), "expected regID in [0, 31]");
    if (Operands.size() == 4) {
      if (!op(3).isImm() || !op(3).evalConstImm(SelID) || SelID < 0 || SelID > 31)
        return Parser.Error(op(3).getStartLoc(), "expected selID in [0, 31]");
    }
    Inst.setOpcode(RH850::STSR);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(RegID));
    Inst.addOperand(MCOperand::createImm(SelID));
  } else if (Mnemonic == "cache" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isMem()) {
    int64_t CacheOp = 0, Off = 0;
    if (!op(1).evalConstImm(CacheOp) || CacheOp < 0 || CacheOp > 127)
      return Parser.Error(op(1).getStartLoc(), "expected cacheop in [0, 127]");
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(2).getStartLoc(), "cache expects [reg] operand");
    Inst.setOpcode(RH850::CACHE);
    Inst.addOperand(MCOperand::createImm(CacheOp));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
  } else if (Mnemonic == "pref" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isMem()) {
    int64_t PrefOp = 0, Off = 0;
    if (!op(1).evalConstImm(PrefOp) || PrefOp < 0 || PrefOp > 31)
      return Parser.Error(op(1).getStartLoc(), "expected prefop in [0, 31]");
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(2).getStartLoc(), "pref expects [reg] operand");
    Inst.setOpcode(RH850::PREF);
    Inst.addOperand(MCOperand::createImm(PrefOp));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
  } else if (Mnemonic == "ldm.mp" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isRange()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), "ldm.mp requires [reg] operand");
    Inst.setOpcode(RH850::LDM_MP);
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(op(2).getRangeStart()));
    Inst.addOperand(MCOperand::createImm(op(2).getRangeEnd()));
  } else if (Mnemonic == "stm.mp" && Operands.size() == 3 && op(1).isRange() &&
             op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(2).getStartLoc(), "stm.mp requires [reg] operand");
    Inst.setOpcode(RH850::STM_MP);
    Inst.addOperand(MCOperand::createImm(op(1).getRangeStart()));
    Inst.addOperand(MCOperand::createImm(op(1).getRangeEnd()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
  } else if (Mnemonic == "addi" && Operands.size() == 4 && op(1).isImm() &&
             op(2).isReg() && op(3).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm))
      return Parser.Error(op(1).getStartLoc(), "expected constant immediate");
    Inst.setOpcode(RH850::ADDI32_ri);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if ((Mnemonic == "mul" || Mnemonic == "mulu") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (Mnemonic == "mul" && op(3).getReg().id() == RH850::R0) {
      Inst.setOpcode(RH850::MUL32_rr);
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else {
      Inst.setOpcode(Mnemonic == "mul" ? RH850::MUL32_rrr : RH850::MULU32_rrr);
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    }
  } else if ((Mnemonic == "divq" || Mnemonic == "divqu") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    Inst.setOpcode(Mnemonic == "divq" ? RH850::DIVQ32_rr : RH850::DIVQU32_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "cmp" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isReg()) {
    // CMP16_rr asm string is "cmp $rhs, $lhs" and operands are (lhs, rhs).
    Inst.setOpcode(RH850::CMP16_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "cmp" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm) || !isInt<5>(Imm))
      return Parser.Error(op(1).getStartLoc(), "cmp imm5 expects constant in [-16, 15]");
    Inst.setOpcode(RH850::CMP16_ri);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if (Mnemonic == "tst" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isReg()) {
    Inst.setOpcode(RH850::TST16_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "not" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isReg()) {
    Inst.setOpcode(RH850::NOT16_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "subr" || Mnemonic == "satadd" ||
              Mnemonic == "satsub") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("subr", RH850::SUBR16_rr)
                       .Case("satadd", RH850::SATADD16_rr)
                       .Case("satsub", RH850::SATSUB16_rr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "satadd" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm) || !isInt<5>(Imm))
      return Parser.Error(op(1).getStartLoc(), "satadd imm5 expects constant in [-16, 15]");
    Inst.setOpcode(RH850::SATADD16_ri);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if ((Mnemonic == "satadd" || Mnemonic == "satsub" ||
              Mnemonic == "shl" || Mnemonic == "shr" || Mnemonic == "sar") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("satadd", RH850::SATADD32_rrr)
                       .Case("satsub", RH850::SATSUB32_rrr)
                       .Case("shl", RH850::SHL32_rrr)
                       .Case("shr", RH850::SHR32_rrr)
                       .Case("sar", RH850::SAR32_rrr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "shl" || Mnemonic == "shr" || Mnemonic == "sar") &&
             Operands.size() == 3 && op(1).isImm() && op(2).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm) || Imm < 0 || Imm > 31)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " imm5 expects constant in [0, 31]");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("shl", RH850::SHL16_ri)
                       .Case("shr", RH850::SHR16_ri)
                       .Case("sar", RH850::SAR16_ri)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if ((Mnemonic == "sxb" || Mnemonic == "sxh" || Mnemonic == "zxb" ||
              Mnemonic == "zxh") &&
             Operands.size() == 2 && op(1).isReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("sxb", RH850::SXB16)
                       .Case("sxh", RH850::SXH16)
                       .Case("zxb", RH850::ZXB16)
                       .Case("zxh", RH850::ZXH16)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "bsw" || Mnemonic == "bsh" || Mnemonic == "hsw" ||
              Mnemonic == "hsh" || Mnemonic == "sch0r" || Mnemonic == "sch1r" ||
              Mnemonic == "sch0l" || Mnemonic == "sch1l") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("bsw", RH850::BSW32_r)
                       .Case("bsh", RH850::BSH32_r)
                       .Case("hsw", RH850::HSW32_r)
                       .Case("hsh", RH850::HSH32_r)
                       .Case("sch0r", RH850::SCH0R32_r)
                       .Case("sch1r", RH850::SCH1R32_r)
                       .Case("sch0l", RH850::SCH0L32_r)
                       .Case("sch1l", RH850::SCH1L32_r)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "rotl" && Operands.size() == 4 && op(1).isImm() &&
             op(2).isReg() && op(3).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm) || Imm < 0 || Imm > 31)
      return Parser.Error(op(1).getStartLoc(), "rotl imm5 expects constant in [0, 31]");
    Inst.setOpcode(RH850::ROTL32_ri);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if (Mnemonic == "rotl" && Operands.size() == 4 && op(1).isReg() &&
             op(2).isReg() && op(3).isReg()) {
    Inst.setOpcode(RH850::ROTL32_rr);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "bins" && Operands.size() == 5 && op(1).isReg() &&
             op(2).isImm() && op(3).isImm() && op(4).isReg()) {
    int64_t Pos = 0, Width = 0;
    if (!op(2).evalConstImm(Pos) || Pos < 0 || Pos > 31)
      return Parser.Error(op(2).getStartLoc(), "bins pos must be in [0, 31]");
    if (!op(3).evalConstImm(Width) || Width < 1 || Pos + Width > 32)
      return Parser.Error(op(3).getStartLoc(), "bins pos+width must be in [1, 32]");
    Inst.setOpcode(RH850::BINS32);
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createImm(Pos));
    Inst.addOperand(MCOperand::createImm(Width));
  } else if ((Mnemonic == "cmov" || Mnemonic == "adf" || Mnemonic == "sbf") &&
             Operands.size() == 5 && op(1).isImm() && op(3).isReg() &&
             op(4).isReg()) {
    int CC = parseSetfCondCode(op(1));
    if (CC < 0)
      return Parser.Error(op(1).getStartLoc(), "invalid RH850 condition code");
    if (op(2).isReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("cmov", RH850::CMOV32_rrr)
                         .Case("adf", RH850::ADF32_rrr)
                         .Case("sbf", RH850::SBF32_rrr)
                         .Default(0);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
      Inst.addOperand(MCOperand::createImm(CC));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (Mnemonic == "cmov" && op(2).isImm()) {
      int64_t Imm = 0;
      if (!op(2).evalConstImm(Imm) || !isInt<5>(Imm))
        return Parser.Error(op(2).getStartLoc(), "cmov imm5 expects constant in [-16, 15]");
      Inst.setOpcode(RH850::CMOV32_rir);
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
      Inst.addOperand(MCOperand::createImm(CC));
      Inst.addOperand(MCOperand::createImm(Imm));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else {
      return Parser.Error(op(2).getStartLoc(), "unexpected operand for " + Mnemonic);
    }
  } else if ((Mnemonic == "andi" || Mnemonic == "ori" || Mnemonic == "xori" ||
              Mnemonic == "movhi" || Mnemonic == "movea") &&
             Operands.size() == 4 && op(1).isImm() && op(2).isReg() &&
             op(3).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm))
      return Parser.Error(op(1).getStartLoc(), "expected constant immediate");
    if ((Mnemonic == "movhi" || Mnemonic == "movea") &&
        op(3).getReg().id() == RH850::R0)
      return Parser.Error(op(3).getStartLoc(), Mnemonic + " cannot target r0");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("andi", RH850::ANDI32_ri)
                       .Case("ori", RH850::ORI32_ri)
                       .Case("xori", RH850::XORI32_ri)
                       .Case("movhi", RH850::MOVHI32_ri)
                       .Case("movea", RH850::MOVEA32_ri)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm & 0xFFFF));
  } else if ((Mnemonic == "div" || Mnemonic == "divu") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    Inst.setOpcode(Mnemonic == "div" ? RH850::DIV32_rr : RH850::DIVU32_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if ((Mnemonic == "ldl.bu" || Mnemonic == "ldl.hu") &&
             Operands.size() == 3 && op(1).isMem() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureG4MH))
      return Parser.Error(IDLoc, Mnemonic + " requires +g4mh target feature");
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " requires [reg] operand");
    Inst.setOpcode(Mnemonic == "ldl.bu" ? RH850::LDL_BU : RH850::LDL_HU);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
  } else if ((Mnemonic == "stc.b" || Mnemonic == "stc.h") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isMem()) {
    if (!getSTI().hasFeature(RH850::FeatureG4MH))
      return Parser.Error(IDLoc, Mnemonic + " requires +g4mh target feature");
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " requires [reg] operand");
    Inst.setOpcode(Mnemonic == "stc.b" ? RH850::STC_B : RH850::STC_H);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
  } else if (Mnemonic == "ld.dw" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<23>(Off) ||
        (Off & 1) != 0)
      return Parser.Error(op(1).getStartLoc(), "ld.dw expects even simm23 offset");
    MCRegister Pair = gprToGPR64(op(2).getReg());
    if (!Pair)
      return Parser.Error(op(2).getStartLoc(), "ld.dw requires even GPR pair r6..r28");
    Inst.setOpcode(RH850::LD48_dw);
    Inst.addOperand(MCOperand::createReg(Pair));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if (Mnemonic == "st.dw" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<23>(Off) ||
        (Off & 1) != 0)
      return Parser.Error(op(2).getStartLoc(), "st.dw expects even simm23 offset");
    MCRegister Pair = gprToGPR64(op(1).getReg());
    if (!Pair)
      return Parser.Error(op(1).getStartLoc(), "st.dw requires even GPR pair r6..r28");
    Inst.setOpcode(RH850::ST48_dw);
    Inst.addOperand(MCOperand::createReg(Pair));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "addf.s" || Mnemonic == "subf.s" ||
              Mnemonic == "mulf.s" || Mnemonic == "divf.s" ||
              Mnemonic == "minf.s" || Mnemonic == "maxf.s") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("addf.s", RH850::ADDF32_rr)
                       .Case("subf.s", RH850::SUBF32_rr)
                       .Case("mulf.s", RH850::MULF32_rr)
                       .Case("divf.s", RH850::DIVF32_rr)
                       .Case("minf.s", RH850::MINF_S32_rr)
                       .Case("maxf.s", RH850::MAXF_S32_rr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "fmaf.s" || Mnemonic == "fmsf.s" ||
              Mnemonic == "fnmaf.s" || Mnemonic == "fnmsf.s") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("fmaf.s", RH850::FMAF_S32_rrr)
                       .Case("fmsf.s", RH850::FMSF_S32_rrr)
                       .Case("fnmaf.s", RH850::FNMAF_S32_rrr)
                       .Case("fnmsf.s", RH850::FNMSF_S32_rrr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
  } else if ((Mnemonic == "absf.s" || Mnemonic == "negf.s" ||
              Mnemonic == "sqrtf.s" || Mnemonic == "trncf.sw" ||
              Mnemonic == "cvtf.ws" || Mnemonic == "trncf.suw" ||
              Mnemonic == "cvtf.uws") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("absf.s", RH850::ABSF_S32_r)
                       .Case("negf.s", RH850::NEGF_S32_r)
                       .Case("sqrtf.s", RH850::SQRTF_S32_r)
                       .Case("trncf.sw", RH850::TRNCF_SW32_r)
                       .Case("cvtf.ws", RH850::CVTF_WS32_r)
                       .Case("trncf.suw", RH850::TRNCF_SUW32_r)
                       .Case("cvtf.uws", RH850::CVTF_UWS32_r)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "addf.d" || Mnemonic == "subf.d" ||
              Mnemonic == "mulf.d" || Mnemonic == "divf.d" ||
              Mnemonic == "minf.d" || Mnemonic == "maxf.d") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    MCRegister P1 = gprToGPR64(op(1).getReg());
    MCRegister P2 = gprToGPR64(op(2).getReg());
    MCRegister P3 = gprToGPR64(op(3).getReg());
    if (!P1 || !P2 || !P3)
      return Parser.Error(IDLoc, Mnemonic + " requires even GPR pairs r6..r28");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("addf.d", RH850::ADDF_D32_rr)
                       .Case("subf.d", RH850::SUBF_D32_rr)
                       .Case("mulf.d", RH850::MULF_D32_rr)
                       .Case("divf.d", RH850::DIVF_D32_rr)
                       .Case("minf.d", RH850::MINF_D32_rr)
                       .Case("maxf.d", RH850::MAXF_D32_rr)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(P3));
    Inst.addOperand(MCOperand::createReg(P2));
    Inst.addOperand(MCOperand::createReg(P1));
  } else if ((Mnemonic == "sqrtf.d" || Mnemonic == "absf.d" ||
              Mnemonic == "negf.d" || Mnemonic == "cvtf.ld" ||
              Mnemonic == "cvtf.uld" || Mnemonic == "trncf.dl" ||
              Mnemonic == "trncf.dul") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    MCRegister P2 = gprToGPR64(op(1).getReg());
    MCRegister P3 = gprToGPR64(op(2).getReg());
    if (!P2 || !P3)
      return Parser.Error(IDLoc, Mnemonic + " requires even GPR pairs r6..r28");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("sqrtf.d", RH850::SQRTF_D32_r)
                       .Case("absf.d", RH850::ABSF_D32_r)
                       .Case("negf.d", RH850::NEGF_D32_r)
                       .Case("cvtf.ld", RH850::CVTF_LD32_r)
                       .Case("cvtf.uld", RH850::CVTF_ULD32_r)
                       .Case("trncf.dl", RH850::TRNCF_DL32_r)
                       .Case("trncf.dul", RH850::TRNCF_DUL32_r)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(P3));
    Inst.addOperand(MCOperand::createReg(P2));
  } else if ((Mnemonic == "cvtf.sd" || Mnemonic == "cvtf.wd" ||
              Mnemonic == "cvtf.uwd") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    MCRegister P3 = gprToGPR64(op(2).getReg());
    if (!P3)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " destination requires even GPR pair r6..r28");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("cvtf.sd", RH850::CVTF_SD32_r)
                       .Case("cvtf.wd", RH850::CVTF_WD32_r)
                       .Case("cvtf.uwd", RH850::CVTF_UWD32_r)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(P3));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "cvtf.ds" || Mnemonic == "trncf.dw" ||
              Mnemonic == "trncf.duw") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    MCRegister P2 = gprToGPR64(op(1).getReg());
    if (!P2)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " source requires even GPR pair r6..r28");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("cvtf.ds", RH850::CVTF_DS32_r)
                       .Case("trncf.dw", RH850::TRNCF_DW32_r)
                       .Case("trncf.duw", RH850::TRNCF_DUW32_r)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(P2));
  } else if ((Mnemonic == "cmpf.s" || Mnemonic == "cmpf.d") &&
             (Operands.size() == 4 || Operands.size() == 5) &&
             op(1).isImm() && op(2).isReg() && op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    int FC = parseFloatCondCode(op(1));
    if (FC < 0)
      return Parser.Error(op(1).getStartLoc(), "invalid RH850 float condition code");
    if (Operands.size() == 5) {
      int64_t FCBit = 0;
      if (!op(4).evalConstImm(FCBit) || FCBit != 0)
        return Parser.Error(op(4).getStartLoc(), "only fcbit 0 is currently supported");
    }
    if (Mnemonic == "cmpf.s") {
      Inst.setOpcode(RH850::CMPF_S32);
      Inst.addOperand(MCOperand::createImm(FC));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else {
      MCRegister P2 = gprToGPR64(op(2).getReg());
      MCRegister P3 = gprToGPR64(op(3).getReg());
      if (!P2 || !P3)
        return Parser.Error(IDLoc, "cmpf.d requires even GPR pairs r6..r28");
      Inst.setOpcode(RH850::CMPF_D32);
      Inst.addOperand(MCOperand::createImm(FC));
      Inst.addOperand(MCOperand::createReg(P2));
      Inst.addOperand(MCOperand::createReg(P3));
    }
  } else if ((Mnemonic == "cmovf.s" || Mnemonic == "cmovf.d") &&
             Operands.size() == 5 && op(1).isImm() && op(2).isReg() &&
             op(3).isReg() && op(4).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureFPU))
      return Parser.Error(IDLoc, Mnemonic + " requires +fpu target feature");
    int64_t FCBit = 0;
    if (!op(1).evalConstImm(FCBit) || FCBit < 0 || FCBit > 7)
      return Parser.Error(op(1).getStartLoc(), "fcbit must be in [0, 7]");
    if (Mnemonic == "cmovf.s") {
      Inst.setOpcode(RH850::CMOVF_S32);
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
      Inst.addOperand(MCOperand::createImm(FCBit));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else {
      MCRegister P1 = gprToGPR64(op(2).getReg());
      MCRegister P2 = gprToGPR64(op(3).getReg());
      MCRegister P3 = gprToGPR64(op(4).getReg());
      if (!P1 || !P2 || !P3)
        return Parser.Error(IDLoc, "cmovf.d requires even GPR pairs r6..r28");
      Inst.setOpcode(RH850::CMOVF_D32);
      Inst.addOperand(MCOperand::createReg(P3));
      Inst.addOperand(MCOperand::createImm(FCBit));
      Inst.addOperand(MCOperand::createReg(P1));
      Inst.addOperand(MCOperand::createReg(P2));
    }
  } else if ((Mnemonic == "sld.b" || Mnemonic == "sld.bu" ||
              Mnemonic == "sld.h" || Mnemonic == "sld.hu") &&
             Operands.size() == 3 && op(1).isMem() && op(2).isReg()) {
    if (op(1).getMemBase().id() != RH850::R30)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " requires [ep] (r30) base");
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off < 0)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " expects non-negative offset");
    unsigned Opc = 0;
    if (Mnemonic == "sld.b" && Off <= 127)
      Opc = RH850::SLD16_b;
    else if (Mnemonic == "sld.bu" && Off <= 15)
      Opc = RH850::SLD16_bu;
    else if (Mnemonic == "sld.h" && Off <= 254 && (Off & 1) == 0)
      Opc = RH850::SLD16_h;
    else if (Mnemonic == "sld.hu" && Off <= 30 && (Off & 1) == 0)
      Opc = RH850::SLD16_hu;
    else
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " offset out of range or misaligned");
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "sst.b" || Mnemonic == "sst.h") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isMem()) {
    if (op(2).getMemBase().id() != RH850::R30)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " requires [ep] (r30) base");
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || Off < 0)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " expects non-negative offset");
    unsigned Opc = 0;
    if (Mnemonic == "sst.b" && Off <= 127)
      Opc = RH850::SST16_b;
    else if (Mnemonic == "sst.h" && Off <= 254 && (Off & 1) == 0)
      Opc = RH850::SST16_h;
    else
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " offset out of range or misaligned");
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "addf.s4" || Mnemonic == "subf.s4" ||
              Mnemonic == "mulf.s4" || Mnemonic == "maxf.s4" ||
              Mnemonic == "minf.s4" || Mnemonic == "divf.s4" ||
              Mnemonic == "addrf.s4" || Mnemonic == "subrf.s4" ||
              Mnemonic == "mulrf.s4" || Mnemonic == "maxrf.s4" ||
              Mnemonic == "minrf.s4" || Mnemonic == "addsubf.s4" ||
              Mnemonic == "subaddf.s4" || Mnemonic == "addsubxf.s4" ||
              Mnemonic == "subaddxf.s4" || Mnemonic == "addsubnf.s4" ||
              Mnemonic == "subaddnf.s4" || Mnemonic == "addsubnxf.s4" ||
              Mnemonic == "subaddnxf.s4" || Mnemonic == "addxf.s4" ||
              Mnemonic == "subxf.s4" || Mnemonic == "mulxf.s4") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    if (!isRH850VecReg(op(1).getReg()) || !isRH850VecReg(op(2).getReg()) ||
        !isRH850VecReg(op(3).getReg()))
      return Parser.Error(IDLoc, Mnemonic + " requires wr0..wr31 vector registers");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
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
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "fmaf.s4" || Mnemonic == "fmsf.s4" ||
              Mnemonic == "fnmaf.s4" || Mnemonic == "fnmsf.s4") &&
             Operands.size() == 4 && op(1).isReg() && op(2).isReg() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    if (!isRH850VecReg(op(1).getReg()) || !isRH850VecReg(op(2).getReg()) ||
        !isRH850VecReg(op(3).getReg()))
      return Parser.Error(IDLoc, Mnemonic + " requires wr0..wr31 vector registers");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("fmaf.s4", RH850::FMAF_S4)
                       .Case("fmsf.s4", RH850::FMSF_S4)
                       .Case("fnmaf.s4", RH850::FNMAF_S4)
                       .Case("fnmsf.s4", RH850::FNMSF_S4)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
  } else if ((Mnemonic == "movv.w4" || Mnemonic == "absf.s4" ||
              Mnemonic == "negf.s4" || Mnemonic == "sqrtf.s4" ||
              Mnemonic == "recipf.s4" || Mnemonic == "rsqrtf.s4" ||
              Mnemonic == "roundf.sw4" || Mnemonic == "roundf.suw4" ||
              Mnemonic == "trncf.sw4" || Mnemonic == "trncf.suw4" ||
              Mnemonic == "ceilf.sw4" || Mnemonic == "ceilf.suw4" ||
              Mnemonic == "floorf.sw4" || Mnemonic == "floorf.suw4" ||
              Mnemonic == "cvtf.sw4" || Mnemonic == "cvtf.suw4" ||
              Mnemonic == "cvtf.ws4" || Mnemonic == "cvtf.uws4" ||
              Mnemonic == "cvtf.hs4" || Mnemonic == "cvtf.sh4") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    if (!isRH850VecReg(op(1).getReg()) || !isRH850VecReg(op(2).getReg()))
      return Parser.Error(IDLoc, Mnemonic + " requires wr0..wr31 vector registers");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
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
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if (Mnemonic == "cmpf.s4" && Operands.size() == 5 && op(1).isImm() &&
             op(2).isReg() && op(3).isReg() && op(4).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, "cmpf.s4 requires +simd target feature");
    int FC = parseFloatCondCode(op(1));
    if (FC < 0)
      return Parser.Error(op(1).getStartLoc(), "invalid RH850 float condition code");
    if (!isRH850VecReg(op(2).getReg()) || !isRH850VecReg(op(3).getReg()) ||
        !isRH850VecReg(op(4).getReg()))
      return Parser.Error(IDLoc, "cmpf.s4 requires wr0..wr31 vector registers");
    Inst.setOpcode(RH850::CMPF_S4);
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createImm(FC));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
  } else if (Mnemonic == "flpv.s4" && Operands.size() == 4 && op(1).isImm() &&
             op(2).isReg() && op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, "flpv.s4 requires +simd target feature");
    int64_t Imm2 = 0;
    if (!op(1).evalConstImm(Imm2) || Imm2 < 0 || Imm2 > 3)
      return Parser.Error(op(1).getStartLoc(), "flpv.s4 imm2 must be in [0, 3]");
    if (!isRH850VecReg(op(2).getReg()) || !isRH850VecReg(op(3).getReg()))
      return Parser.Error(IDLoc, "flpv.s4 requires wr0..wr31 vector registers");
    Inst.setOpcode(RH850::FLPV_S4);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm2));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "trfsrv.w4" && Operands.size() == 3 &&
             op(1).isImm() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, "trfsrv.w4 requires +simd target feature");
    int64_t Imm3 = 0;
    if (!op(1).evalConstImm(Imm3) || Imm3 < 0 || Imm3 > 7)
      return Parser.Error(op(1).getStartLoc(), "trfsrv.w4 imm3 must be in [0, 7]");
    if (!isRH850VecReg(op(2).getReg()))
      return Parser.Error(op(2).getStartLoc(), "trfsrv.w4 requires wr0..wr31 vector register");
    Inst.setOpcode(RH850::TRFSRV_W4);
    Inst.addOperand(MCOperand::createImm(Imm3));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "cmovf.w4" && Operands.size() == 5 &&
             op(1).isReg() && op(2).isReg() && op(3).isReg() && op(4).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, "cmovf.w4 requires +simd target feature");
    if (!isRH850VecReg(op(1).getReg()) || !isRH850VecReg(op(2).getReg()) ||
        !isRH850VecReg(op(3).getReg()) || !isRH850VecReg(op(4).getReg()))
      return Parser.Error(IDLoc, "cmovf.w4 requires wr0..wr31 vector registers");
    Inst.setOpcode(RH850::CMOVF_W4);
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
  } else if (Mnemonic == "shflv.w4" && Operands.size() == 5 &&
             op(1).isImm() && op(2).isReg() && op(3).isReg() && op(4).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, "shflv.w4 requires +simd target feature");
    int64_t Imm12 = 0;
    if (!op(1).evalConstImm(Imm12) || Imm12 < 0 || Imm12 > 4095)
      return Parser.Error(op(1).getStartLoc(), "shflv.w4 imm12 must be in [0, 4095]");
    if (!isRH850VecReg(op(2).getReg()) || !isRH850VecReg(op(3).getReg()) ||
        !isRH850VecReg(op(4).getReg()))
      return Parser.Error(IDLoc, "shflv.w4 requires wr0..wr31 vector registers");
    Inst.setOpcode(RH850::SHFLV_W4);
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm12));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
  } else if ((Mnemonic == "ldv.qw" || Mnemonic == "ldvz.h4") &&
             Operands.size() == 3 && op(1).isMem() && op(2).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    int64_t Off = 0;
    unsigned AlignMask = (Mnemonic == "ldv.qw") ? 15u : 7u;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & AlignMask) != 0)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(op(2).getReg()))
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " requires wr0..wr31 register");
    Inst.setOpcode(Mnemonic == "ldv.qw" ? RH850::LDV_QW : RH850::LDVZ_H4);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "stv.qw" || Mnemonic == "stvz.h4") &&
             Operands.size() == 3 && op(1).isReg() && op(2).isMem()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    int64_t Off = 0;
    unsigned AlignMask = (Mnemonic == "stv.qw") ? 15u : 7u;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & AlignMask) != 0)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(op(1).getReg()))
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " requires wr0..wr31 register");
    Inst.setOpcode(Mnemonic == "stv.qw" ? RH850::STV_QW : RH850::STVZ_H4);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "ldv.dw" || Mnemonic == "ldv.w") &&
             Operands.size() == 4 && op(1).isImm() && op(2).isMem() &&
             op(3).isReg()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    int64_t LaneImm = 0, Off = 0;
    int64_t MaxImm = (Mnemonic == "ldv.dw") ? 3 : 15;
    unsigned AlignMask = (Mnemonic == "ldv.dw") ? 7u : 3u;
    if (!op(1).evalConstImm(LaneImm) || LaneImm < 0 || LaneImm > MaxImm)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " immediate out of range");
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & AlignMask) != 0)
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(op(3).getReg()))
      return Parser.Error(op(3).getStartLoc(), Mnemonic + " requires wr0..wr31 register");
    Inst.setOpcode(Mnemonic == "ldv.dw" ? RH850::LDV_DW : RH850::LDV_W);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createImm(LaneImm));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "stv.dw" || Mnemonic == "stv.w") &&
             Operands.size() == 4 && op(1).isImm() && op(2).isReg() &&
             op(3).isMem()) {
    if (!getSTI().hasFeature(RH850::FeatureSIMD))
      return Parser.Error(IDLoc, Mnemonic + " requires +simd target feature");
    int64_t LaneImm = 0, Off = 0;
    int64_t MaxImm = (Mnemonic == "stv.dw") ? 1 : 3;
    unsigned AlignMask = (Mnemonic == "stv.dw") ? 7u : 3u;
    if (!op(1).evalConstImm(LaneImm) || LaneImm < 0 || LaneImm > MaxImm)
      return Parser.Error(op(1).getStartLoc(), Mnemonic + " immediate out of range");
    if (!op(3).getMemOffset()->evaluateAsAbsolute(Off) || !isInt<16>(Off) ||
        (Off & AlignMask) != 0)
      return Parser.Error(op(3).getStartLoc(), Mnemonic + " expects aligned simm16 offset");
    if (!isRH850VecReg(op(2).getReg()))
      return Parser.Error(op(2).getStartLoc(), Mnemonic + " requires wr0..wr31 register");
    Inst.setOpcode(Mnemonic == "stv.dw" ? RH850::STV_DW : RH850::STV_W);
    Inst.addOperand(MCOperand::createImm(LaneImm));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if ((Mnemonic == "bv" || Mnemonic == "bl" || Mnemonic == "bc" ||
              Mnemonic == "be" || Mnemonic == "bz" || Mnemonic == "bnh" ||
              Mnemonic == "bn" || Mnemonic == "bs" || Mnemonic == "br" ||
              Mnemonic == "blt" || Mnemonic == "ble" || Mnemonic == "bnv" ||
              Mnemonic == "bnl" || Mnemonic == "bnc" || Mnemonic == "bne" ||
              Mnemonic == "bnz" || Mnemonic == "bh" || Mnemonic == "bp" ||
              Mnemonic == "bns" || Mnemonic == "bsa" || Mnemonic == "bge" ||
              Mnemonic == "bgt" || Mnemonic == "jr") &&
             Operands.size() == 2 && op(1).isImm()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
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
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
  } else if (Mnemonic == "loop" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isImm()) {
    Inst.setOpcode(RH850::LOOP32);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
  } else if (Mnemonic == "jarl" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg() && op(2).getReg().id() == RH850::R31) {
    Inst.setOpcode(RH850::JARL32_call);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
  } else if (Mnemonic == "jarl" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isReg() && op(2).getReg().id() == RH850::R31) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off) || Off != 0)
      return Parser.Error(op(1).getStartLoc(), "jarl [reg] expects zero displacement");
    Inst.setOpcode(RH850::JARL32_r);
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
  } else {
    return Parser.Error(IDLoc,
                        "unsupported RH850 instruction or operands: " +
                            Mnemonic);
  }

  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850AsmParser() {
  RegisterMCAsmParser<RH850AsmParser> X(getTheRH850Target());
}
