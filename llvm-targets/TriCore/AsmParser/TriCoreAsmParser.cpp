//===-- TriCoreAsmParser.cpp - Parse TriCore assembly to MCInst -----------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TargetInfo/TriCoreTargetInfo.h"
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

enum class RelocPart { None, Hi, Lo };

static constexpr MCPhysReg TriCoreDataRegs[16] = {
    TriCore::D0,  TriCore::D1,  TriCore::D2,  TriCore::D3,
    TriCore::D4,  TriCore::D5,  TriCore::D6,  TriCore::D7,
    TriCore::D8,  TriCore::D9,  TriCore::D10, TriCore::D11,
    TriCore::D12, TriCore::D13, TriCore::D14, TriCore::D15,
};

static constexpr MCPhysReg TriCoreAddrRegs[16] = {
    TriCore::A0,  TriCore::A1,  TriCore::A2,  TriCore::A3,
    TriCore::A4,  TriCore::A5,  TriCore::A6,  TriCore::A7,
    TriCore::A8,  TriCore::A9,  TriCore::A10, TriCore::A11,
    TriCore::A12, TriCore::A13, TriCore::A14, TriCore::A15,
};

static constexpr MCPhysReg TriCoreExtRegs[8] = {
    TriCore::E0, TriCore::E2,  TriCore::E4,  TriCore::E6,
    TriCore::E8, TriCore::E10, TriCore::E12, TriCore::E14,
};

static bool isTriCoreDataRegId(MCRegister Reg) {
  for (MCPhysReg R : TriCoreDataRegs)
    if (Reg.id() == R)
      return true;
  return false;
}

static bool isTriCoreAddrRegId(MCRegister Reg) {
  for (MCPhysReg R : TriCoreAddrRegs)
    if (Reg.id() == R)
      return true;
  return false;
}

static bool isTriCoreExtRegId(MCRegister Reg) {
  for (MCPhysReg R : TriCoreExtRegs)
    if (Reg.id() == R)
      return true;
  return false;
}

class TriCoreOperand : public MCParsedAsmOperand {
  enum KindTy { k_Token, k_Register, k_Expr, k_Mem } Kind;
  std::string Tok;
  MCRegister Reg;
  const MCExpr *Expr = nullptr;
  RelocPart Part = RelocPart::None;
  MCRegister BaseReg;
  const MCExpr *OffsetExpr = nullptr;
  SMLoc Start, End;

public:
  TriCoreOperand(StringRef T, SMLoc S, SMLoc E)
      : Kind(k_Token), Tok(T.str()), Start(S), End(E) {}
  TriCoreOperand(MCRegister R, SMLoc S, SMLoc E)
      : Kind(k_Register), Reg(R), Start(S), End(E) {}
  TriCoreOperand(const MCExpr *E, RelocPart P, SMLoc S, SMLoc EndLoc)
      : Kind(k_Expr), Expr(E), Part(P), Start(S), End(EndLoc) {}
  TriCoreOperand(MCRegister Base, const MCExpr *Off, SMLoc S, SMLoc EndLoc)
      : Kind(k_Mem), BaseReg(Base), OffsetExpr(Off), Start(S), End(EndLoc) {}

  bool isToken() const override { return Kind == k_Token; }
  bool isImm() const override { return Kind == k_Expr; }
  bool isReg() const override { return Kind == k_Register; }
  MCRegister getReg() const override { return Reg; }
  bool isMem() const override { return Kind == k_Mem; }
  StringRef getToken() const { return Tok; }
  const MCExpr *getExpr() const { return Expr; }
  RelocPart getRelocPart() const { return Part; }
  MCRegister getMemBase() const { return BaseReg; }
  const MCExpr *getMemOffset() const { return OffsetExpr; }
  SMLoc getStartLoc() const override { return Start; }
  SMLoc getEndLoc() const override { return End; }

  bool isDataReg() const { return isReg() && isTriCoreDataRegId(Reg); }
  bool isAddrReg() const { return isReg() && isTriCoreAddrRegId(Reg); }
  bool isExtReg() const { return isReg() && isTriCoreExtRegId(Reg); }
  bool evalConstImm(int64_t &Val) const {
    return Kind == k_Expr && Part == RelocPart::None &&
           Expr->evaluateAsAbsolute(Val);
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

static MCRegister parseTriCoreRegisterName(StringRef Name) {
  std::string Lower = Name.lower();
  if (Lower == "sp")
    return TriCore::A10;
  if (Lower == "ra")
    return TriCore::A11;
  if (Lower.size() >= 2 && (Lower[0] == 'd' || Lower[0] == 'a')) {
    unsigned Num = 0;
    if (!StringRef(Lower).drop_front(1).getAsInteger(10, Num) && Num < 16) {
      return (Lower[0] == 'd') ? TriCoreDataRegs[Num] : TriCoreAddrRegs[Num];
    }
  }
  if (Lower.size() >= 2 && Lower[0] == 'e') {
    unsigned Num = 0;
    if (!StringRef(Lower).drop_front(1).getAsInteger(10, Num) && Num < 16 &&
        (Num % 2) == 0) {
      return TriCoreExtRegs[Num / 2];
    }
  }
  return MCRegister();
}

class TriCoreAsmParser : public MCTargetAsmParser {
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
  TriCoreAsmParser(const MCSubtargetInfo &STI, MCAsmParser &Parser,
                   const MCInstrInfo &MII, const MCTargetOptions &Options)
      : MCTargetAsmParser(Options, STI, MII), Parser(Parser) {
    MCAsmParserExtension::Initialize(Parser);
  }
};

} // end anonymous namespace

ParseStatus TriCoreAsmParser::tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                               SMLoc &EndLoc) {
  const AsmToken &Tok = Parser.getTok();
  if (Tok.isNot(AsmToken::Identifier))
    return ParseStatus::NoMatch;
  MCRegister Candidate = parseTriCoreRegisterName(Tok.getIdentifier());
  if (!Candidate)
    return ParseStatus::NoMatch;
  StartLoc = Tok.getLoc();
  EndLoc = Tok.getEndLoc();
  Reg = Candidate;
  Parser.Lex();
  return ParseStatus::Success;
}

bool TriCoreAsmParser::parseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                     SMLoc &EndLoc) {
  if (tryParseRegister(Reg, StartLoc, EndLoc).isSuccess())
    return false;
  StartLoc = Parser.getTok().getLoc();
  EndLoc = Parser.getTok().getEndLoc();
  return Parser.Error(StartLoc, "expected TriCore register");
}

bool TriCoreAsmParser::parseOperand(OperandVector &Operands) {
  SMLoc S = Parser.getTok().getLoc();

  // Memory operand: [aN] or [aN]offset
  if (Parser.getTok().is(AsmToken::LBrac)) {
    Parser.Lex(); // consume '['
    MCRegister BaseReg;
    SMLoc RegS, RegE;
    if (parseRegister(BaseReg, RegS, RegE))
      return true;
    if (!isTriCoreAddrRegId(BaseReg))
      return Parser.Error(RegS, "expected address register in memory operand");
    if (Parser.getTok().isNot(AsmToken::RBrac))
      return Parser.Error(Parser.getTok().getLoc(), "expected ']'");
    SMLoc E = Parser.getTok().getEndLoc();
    Parser.Lex(); // consume ']'

    const MCExpr *Off = nullptr;
    if (Parser.getTok().isNot(AsmToken::Comma) &&
        Parser.getTok().isNot(AsmToken::EndOfStatement)) {
      if (Parser.parseExpression(Off, E))
        return true;
    } else {
      Off = MCConstantExpr::create(0, getContext());
    }
    Operands.push_back(std::make_unique<TriCoreOperand>(BaseReg, Off, S, E));
    return false;
  }

  // Register operand (e.g., d0..d15, a0..a15, sp, ra).
  MCRegister Reg;
  SMLoc RegS, RegE;
  if (tryParseRegister(Reg, RegS, RegE).isSuccess()) {
    Operands.push_back(std::make_unique<TriCoreOperand>(Reg, RegS, RegE));
    return false;
  }

  // Prefix hi:sym or lo:sym.
  RelocPart Part = RelocPart::None;
  if (Parser.getTok().is(AsmToken::Identifier) &&
      Parser.getLexer().peekTok().is(AsmToken::Colon)) {
    std::string Lower = Parser.getTok().getIdentifier().lower();
    if (Lower == "hi")
      Part = RelocPart::Hi;
    else if (Lower == "lo")
      Part = RelocPart::Lo;
    else
      return Parser.Error(S, "unknown TriCore relocation modifier");
    Parser.Lex(); // consume modifier
    Parser.Lex(); // consume ':'
  }

  const MCExpr *Expr = nullptr;
  SMLoc E;
  if (Parser.parseExpression(Expr, E))
    return true;
  Operands.push_back(std::make_unique<TriCoreOperand>(Expr, Part, S, E));
  return false;
}

bool TriCoreAsmParser::parseInstruction(ParseInstructionInfo &Info,
                                        StringRef Name, SMLoc NameLoc,
                                        OperandVector &Operands) {
  std::string Lower = Name.lower();
  Operands.push_back(
      std::make_unique<TriCoreOperand>(Lower, NameLoc, NameLoc));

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
                        "unexpected token in TriCore instruction");
  Parser.Lex(); // consume EndOfStatement
  return false;
}

bool TriCoreAsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid TriCore instruction");

  StringRef Mnemonic = static_cast<TriCoreOperand &>(*Operands[0]).getToken();
  auto op = [&](size_t Idx) -> const TriCoreOperand & {
    return static_cast<const TriCoreOperand &>(*Operands[Idx]);
  };

  MCInst Inst;
  if (Operands.size() == 1) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("nop", TriCore::NOP16)
                       .Case("ret", TriCore::RET16)
                       .Case("rfe", TriCore::RFE16)
                       .Case("dsync", TriCore::DSYNC)
                       .Case("isync", TriCore::ISYNC)
                       .Case("enable", TriCore::ENABLE)
                       .Case("disable", TriCore::DISABLE)
                       .Case("debug", TriCore::DEBUG16)
                       .Default(0);
    if (!Opc)
      return Parser.Error(IDLoc, "unsupported TriCore mnemonic: " + Mnemonic);
    Inst.setOpcode(Opc);
  } else if (Mnemonic == "mtcr" && Operands.size() == 3 && op(2).isDataReg()) {
    int64_t Csfr = 0;
    if (!op(1).evalConstImm(Csfr))
      return Parser.Error(op(1).getStartLoc(), "expected CSFR immediate");
    Inst.setOpcode(TriCore::MTCR32);
    Inst.addOperand(MCOperand::createImm(Csfr));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "mov" && Operands.size() == 3 && op(1).isDataReg()) {
    int64_t Imm = 0;
    if (!op(2).evalConstImm(Imm))
      return Parser.Error(op(2).getStartLoc(), "expected immediate");
    Inst.setOpcode(TriCore::MOV32_ri);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createImm(Imm));
  } else if (Mnemonic == "movh" && Operands.size() == 3 && op(1).isDataReg() &&
             op(2).isImm()) {
    int64_t Imm = 0;
    if (op(2).getRelocPart() == RelocPart::Hi) {
      Inst.setOpcode(TriCore::MOVH32_sym);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
    } else if (op(2).evalConstImm(Imm)) {
      Inst.setOpcode(TriCore::MOVH32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else {
      return Parser.Error(op(2).getStartLoc(), "invalid movh operand");
    }
  } else if (Mnemonic == "addi" && Operands.size() == 4 &&
             op(1).isDataReg() && op(2).isDataReg() && op(3).isImm()) {
    int64_t Imm = 0;
    if (op(3).getRelocPart() == RelocPart::Lo) {
      Inst.setOpcode(TriCore::ADDI32_sym);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
    } else if (op(3).evalConstImm(Imm)) {
      Inst.setOpcode(TriCore::ADDI32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else {
      return Parser.Error(op(3).getStartLoc(), "invalid addi operand");
    }
  } else if (Mnemonic == "mov.a" && Operands.size() == 3 &&
             op(1).isAddrReg() && op(2).isDataReg()) {
    Inst.setOpcode(TriCore::MOV_A32_rd);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "ld.w" && Operands.size() == 3 && op(1).isDataReg() &&
             op(2).isMem()) {
    int64_t Off = 0;
    if (!op(2).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(2).getStartLoc(), "expected constant offset");
    Inst.setOpcode(TriCore::LD32_w);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
  } else if (Mnemonic == "st.w" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isDataReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(1).getStartLoc(), "expected constant offset");
    Inst.setOpcode(TriCore::ST32_w);
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "swap.w" && Operands.size() == 3 && op(1).isMem() &&
             op(2).isDataReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(1).getStartLoc(), "expected constant offset");
    Inst.setOpcode(TriCore::SWAP32_w);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "cmpswap.w" && Operands.size() == 3 &&
             op(1).isMem() && op(2).isExtReg()) {
    int64_t Off = 0;
    if (!op(1).getMemOffset()->evaluateAsAbsolute(Off))
      return Parser.Error(op(1).getStartLoc(), "expected constant offset");
    Inst.setOpcode(TriCore::CMPSWAP32_w);
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
    Inst.addOperand(MCOperand::createImm(Off));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
  } else if (Mnemonic == "jne" && Operands.size() == 4 &&
             op(1).isDataReg() && op(2).isDataReg() && op(3).isImm()) {
    Inst.setOpcode(TriCore::JNE32_rr);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
  } else if (Mnemonic == "jge.u" && Operands.size() == 4 &&
             op(1).isDataReg() && op(2).isDataReg() && op(3).isImm()) {
    Inst.setOpcode(TriCore::JGEU32_rr);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
  } else if (Mnemonic == "call" && Operands.size() == 2 && op(1).isImm()) {
    Inst.setOpcode(TriCore::CALL32);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
  } else if (Mnemonic == "j" && Operands.size() == 2 && op(1).isImm()) {
    Inst.setOpcode(TriCore::J32);
    Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
  } else {
    return Parser.Error(IDLoc,
                        "unsupported TriCore instruction or operands: " +
                            Mnemonic);
  }

  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreAsmParser() {
  RegisterMCAsmParser<TriCoreAsmParser> X(getTheTriCoreTarget());
}
