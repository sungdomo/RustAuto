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
#include "llvm/MC/TargetRegistry.h"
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
  enum KindTy { k_Token, k_Register, k_Expr, k_Mem } Kind;
  std::string Tok;
  MCRegister Reg;
  const MCExpr *Expr = nullptr;
  MCRegister BaseReg;
  const MCExpr *OffsetExpr = nullptr;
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

  bool isToken() const override { return Kind == k_Token; }
  bool isImm() const override { return Kind == k_Expr; }
  bool isReg() const override { return Kind == k_Register; }
  MCRegister getReg() const override { return Reg; }
  bool isMem() const override { return Kind == k_Mem; }
  StringRef getToken() const { return Tok; }
  const MCExpr *getExpr() const { return Expr; }
  MCRegister getMemBase() const { return BaseReg; }
  const MCExpr *getMemOffset() const { return OffsetExpr; }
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
    else
      OS << "Mem(Reg=" << BaseReg.id() << ")";
  }
};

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

  bool parseOperand(OperandVector &Operands);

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

bool RH850AsmParser::parseOperand(OperandVector &Operands) {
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

  // Register operand (e.g., r0..r31, zero, sp, gp, tp, ep, lp)
  MCRegister Reg;
  SMLoc RegS, RegE;
  if (tryParseRegister(Reg, RegS, RegE).isSuccess()) {
    Operands.push_back(std::make_unique<RH850Operand>(Reg, RegS, RegE));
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

  if (Parser.getLexer().isNot(AsmToken::EndOfStatement)) {
    if (parseOperand(Operands))
      return true;
    while (Parser.getLexer().is(AsmToken::Comma)) {
      Parser.Lex(); // consume ','
      if (parseOperand(Operands))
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
                       .Case("di", RH850::DI)
                       .Case("ei", RH850::EI)
                       .Case("eiret", RH850::EIRET)
                       .Case("trap", RH850::TRAP32)
                       .Default(0);
    if (!Opc)
      return Parser.Error(IDLoc, "unsupported RH850 mnemonic: " + Mnemonic);
    Inst.setOpcode(Opc);
  } else if (Mnemonic == "mov" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg()) {
    int64_t Imm = 0;
    if (op(1).evalConstImm(Imm)) {
      Inst.setOpcode(RH850::MOV48_ri);
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else {
      Inst.setOpcode(RH850::MOV48_sym);
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
    }
  } else if (Mnemonic == "ld.w" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(1).getStartLoc(), "expected constant offset");
    Inst.setOpcode(RH850::LD32_w);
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
  } else if (Mnemonic == "st.w" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(2).getStartLoc(), "expected constant offset");
    Inst.setOpcode(RH850::ST32_w);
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
  } else if (Mnemonic == "addi" && Operands.size() == 4 && op(1).isImm() &&
             op(2).isReg() && op(3).isReg()) {
    int64_t Imm = 0;
    if (!op(1).evalConstImm(Imm))
      return Parser.Error(op(1).getStartLoc(), "expected constant immediate");
    Inst.setOpcode(RH850::ADDI32_ri);
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if (Mnemonic == "cmp" && Operands.size() == 3 && op(1).isReg() &&
             op(2).isReg()) {
    // CMP16_rr asm string is "cmp $rhs, $lhs" and operands are (lhs, rhs).
    Inst.setOpcode(RH850::CMP16_rr);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
  } else if ((Mnemonic == "bne" || Mnemonic == "bge" || Mnemonic == "bnl" ||
              Mnemonic == "jr") &&
             Operands.size() == 2 && op(1).isImm()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("bne", RH850::BNE16)
                       .Case("bge", RH850::BGE16)
                       .Case("bnl", RH850::BGEU16)
                       .Case("jr", RH850::JR32)
                       .Default(0);
    Inst.setOpcode(Opc);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
  } else if (Mnemonic == "jarl" && Operands.size() == 3 && op(1).isImm() &&
             op(2).isReg() && op(2).getReg().id() == RH850::R31) {
    Inst.setOpcode(RH850::JARL32_call);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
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
