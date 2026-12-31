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
#include "llvm/MC/MCSymbol.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Casting.h"
#include "llvm/Support/Compiler.h"
#include "llvm/Support/MathExtras.h"
#include <cstdint>
#include <memory>
#include <utility>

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

static bool lookupTriCoreCSR(StringRef Raw, int64_t &Val) {
  if (Raw.starts_with("$"))
    Raw = Raw.drop_front(1);
  std::string Lower = Raw.lower();
  int64_t Csr = StringSwitch<int64_t>(Lower)
                    .Case("pcxi", 0xFE00)
                    .Case("psw", 0xFE04)
                    .Case("pc", 0xFE08)
                    .Case("syscon", 0xFE14)
                    .Case("cpu_id", 0xFE18)
                    .Case("core_id", 0xFE1C)
                    .Case("biv", 0xFE20)
                    .Case("btv", 0xFE24)
                    .Case("isp", 0xFE28)
                    .Case("icr", 0xFE2C)
                    .Case("fcx", 0xFE38)
                    .Case("lcx", 0xFE3C)
                    .Case("bhv", 0xFE48)
                    .Case("ccnt", 0xFC04)
                    .Case("vcon0", 0xB000)
                    .Case("vcon1", 0xB004)
                    .Case("vcon2", 0xB008)
                    .Default(-1);
  if (Csr < 0)
    return false;
  Val = Csr;
  return true;
}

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

enum class MatchResult {
  Matched,
  NoMatch,
  Error,
};

static const TriCoreOperand &getOperand(const OperandVector &Operands,
                                        size_t Idx) {
  return static_cast<const TriCoreOperand &>(*Operands[Idx]);
}

static MCOperand regOp(MCRegister R) { return MCOperand::createReg(R); }
static MCOperand regOp(const TriCoreOperand &Op) { return regOp(Op.getReg()); }
static MCOperand baseOp(const TriCoreOperand &Op) {
  return regOp(Op.getMemBase());
}
static MCOperand immOp(int64_t V) { return MCOperand::createImm(V); }
static MCOperand exprOp(const TriCoreOperand &Op) {
  return MCOperand::createExpr(Op.getExpr());
}

static bool evalCSR(const TriCoreOperand &Op, int64_t &Val) {
  if (Op.evalConstImm(Val))
    return true;
  if (Op.isImm() && Op.getRelocPart() == RelocPart::None) {
    if (const auto *SRE = dyn_cast<MCSymbolRefExpr>(Op.getExpr()))
      return lookupTriCoreCSR(SRE->getSymbol().getName(), Val);
  }
  return false;
}

static bool evalMemOff(const TriCoreOperand &Op, int64_t &Off) {
  return Op.isMem() && Op.getMemOffset()->evaluateAsAbsolute(Off);
}

template <typename... Ops>
static MatchResult emitInst(MCInst &Inst, unsigned Opc, Ops &&...Operands) {
  Inst.setOpcode(Opc);
  (Inst.addOperand(std::forward<Ops>(Operands)), ...);
  return MatchResult::Matched;
}

class TriCoreAsmParser : public MCTargetAsmParser {
  MCAsmParser &Parser;

  MatchResult error(SMLoc Loc, const Twine &Msg) {
    Parser.Error(Loc, Msg);
    return MatchResult::Error;
  }

  MatchResult matchLoad(SMLoc IDLoc, StringRef Mnemonic,
                        const TriCoreOperand &Dst, const TriCoreOperand &Mem,
                        MCInst &Inst);
  MatchResult matchStore(SMLoc IDLoc, StringRef Mnemonic,
                         const TriCoreOperand &Mem, const TriCoreOperand &Src,
                         MCInst &Inst);

  MatchResult match1Op(SMLoc IDLoc, StringRef Mnemonic, MCInst &Inst);
  MatchResult match2Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match3Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match4Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match5Op(SMLoc IDLoc, StringRef Mnemonic,
                       const OperandVector &Operands, MCInst &Inst);
  MatchResult match6Op(SMLoc IDLoc, StringRef Mnemonic,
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

MatchResult TriCoreAsmParser::matchLoad(SMLoc IDLoc, StringRef Mnemonic,
                                        const TriCoreOperand &Dst,
                                        const TriCoreOperand &Mem,
                                        MCInst &Inst) {
  int64_t Off = 0;
  if (!evalMemOff(Mem, Off))
    return error(Mem.getStartLoc(), "expected constant offset");

  unsigned Opc = 0;
  bool HasBol = false;
  unsigned BolOpc = 0;
  if (Dst.isDataReg()) {
    if (Mem.getMemBase() == TriCore::A15) {
      unsigned Opc16 = 0;
      if (Mnemonic == "ld.w" && Off >= 0 && Off <= 60 && (Off & 3) == 0)
        Opc16 = TriCore::LD16_w_a15;
      else if (Mnemonic == "ld.bu" && Off >= 0 && Off <= 15)
        Opc16 = TriCore::LD16_bu_a15;
      else if (Mnemonic == "ld.h" && Off >= 0 && Off <= 30 && (Off & 1) == 0)
        Opc16 = TriCore::LD16_h_a15;
      if (Opc16)
        return emitInst(Inst, Opc16, regOp(Dst), immOp(Off));
    }
    Opc = StringSwitch<unsigned>(Mnemonic)
              .Case("ld.w", TriCore::LD32_w)
              .Case("ld.b", TriCore::LD32_b)
              .Case("ld.bu", TriCore::LD32_bu)
              .Case("ld.h", TriCore::LD32_h)
              .Case("ld.hu", TriCore::LD32_hu)
              .Default(0);
    BolOpc = StringSwitch<unsigned>(Mnemonic)
                 .Case("ld.w", TriCore::LD32_w_bol)
                 .Case("ld.b", TriCore::LD32_b_bol)
                 .Case("ld.bu", TriCore::LD32_bu_bol)
                 .Case("ld.h", TriCore::LD32_h_bol)
                 .Case("ld.hu", TriCore::LD32_hu_bol)
                 .Default(0);
    HasBol = BolOpc != 0;
  } else if (Dst.isAddrReg() && Mnemonic == "ld.a") {
    if (Dst.getReg() == TriCore::A15 && Mem.getMemBase() == TriCore::A10 &&
        Off >= 0 && Off <= 1020 && (Off & 3) == 0)
      return emitInst(Inst, TriCore::LD16_a_sp, immOp(Off));
    if (Mem.getMemBase() == TriCore::A15 && Off >= 0 && Off <= 60 &&
        (Off & 3) == 0)
      return emitInst(Inst, TriCore::LD16_a_a15, regOp(Dst), immOp(Off));
    Opc = TriCore::LD32_a;
    BolOpc = TriCore::LD32_a_bol;
    HasBol = true;
  } else if (Dst.isExtReg() && Mnemonic == "ld.d") {
    Opc = TriCore::LD32_d;
  }

  if (!Opc)
    return error(IDLoc, "unsupported TriCore load: " + Mnemonic);
  if (!isInt<10>(Off)) {
    if (HasBol && isInt<16>(Off))
      return emitInst(Inst, BolOpc, regOp(Dst), baseOp(Mem), immOp(Off));
    return error(Mem.getStartLoc(),
                 Mnemonic + " offset out of range" +
                     (HasBol ? " (expected simm16)" : " (expected simm10)"));
  }
  return emitInst(Inst, Opc, regOp(Dst), baseOp(Mem), immOp(Off));
}

MatchResult TriCoreAsmParser::matchStore(SMLoc IDLoc, StringRef Mnemonic,
                                         const TriCoreOperand &Mem,
                                         const TriCoreOperand &Src,
                                         MCInst &Inst) {
  int64_t Off = 0;
  if (!evalMemOff(Mem, Off))
    return error(Mem.getStartLoc(), "expected constant offset");

  unsigned SwapOpc = 0;
  if (Mnemonic == "swap.w" && Src.isDataReg())
    SwapOpc = TriCore::SWAP32_w;
  else if (Mnemonic == "cmpswap.w" && Src.isExtReg())
    SwapOpc = TriCore::CMPSWAP32_w;
  else if (Mnemonic == "swapmsk.w" && Src.isExtReg())
    SwapOpc = TriCore::SWAPMSK32_w;
  if (SwapOpc) {
    if (!isInt<10>(Off))
      return error(Mem.getStartLoc(),
                   Mnemonic + " offset out of range (expected simm10)");
    return emitInst(Inst, SwapOpc, regOp(Src), baseOp(Mem), immOp(Off),
                    regOp(Src));
  }

  if (Mnemonic == "ldmst" && Src.isExtReg()) {
    if (!isInt<10>(Off))
      return error(Mem.getStartLoc(),
                   Mnemonic + " offset out of range (expected simm10)");
    return emitInst(Inst, TriCore::LDMST32, baseOp(Mem), immOp(Off),
                    regOp(Src));
  }

  unsigned Opc = 0;
  bool HasBol = false;
  unsigned BolOpc = 0;
  if (Src.isDataReg()) {
    if (Mem.getMemBase() == TriCore::A15) {
      unsigned Opc16 = 0;
      if (Mnemonic == "st.w" && Off >= 0 && Off <= 60 && (Off & 3) == 0)
        Opc16 = TriCore::ST16_w_a15;
      else if (Mnemonic == "st.b" && Off >= 0 && Off <= 15)
        Opc16 = TriCore::ST16_b_a15;
      else if (Mnemonic == "st.h" && Off >= 0 && Off <= 30 && (Off & 1) == 0)
        Opc16 = TriCore::ST16_h_a15;
      if (Opc16)
        return emitInst(Inst, Opc16, immOp(Off), regOp(Src));
    }
    Opc = StringSwitch<unsigned>(Mnemonic)
              .Case("st.w", TriCore::ST32_w)
              .Case("st.b", TriCore::ST32_b)
              .Case("st.h", TriCore::ST32_h)
              .Default(0);
    BolOpc = StringSwitch<unsigned>(Mnemonic)
                 .Case("st.w", TriCore::ST32_w_bol)
                 .Case("st.b", TriCore::ST32_b_bol)
                 .Case("st.h", TriCore::ST32_h_bol)
                 .Default(0);
    HasBol = BolOpc != 0;
  } else if (Src.isAddrReg() && Mnemonic == "st.a") {
    if (Src.getReg() == TriCore::A15 && Mem.getMemBase() == TriCore::A10 &&
        Off >= 0 && Off <= 1020 && (Off & 3) == 0)
      return emitInst(Inst, TriCore::ST16_a_sp, immOp(Off));
    if (Mem.getMemBase() == TriCore::A15 && Off >= 0 && Off <= 60 &&
        (Off & 3) == 0)
      return emitInst(Inst, TriCore::ST16_a_a15, immOp(Off), regOp(Src));
    Opc = TriCore::ST32_a;
    BolOpc = TriCore::ST32_a_bol;
    HasBol = true;
  } else if (Src.isExtReg() && Mnemonic == "st.d") {
    Opc = TriCore::ST32_d;
  }

  if (!Opc)
    return error(IDLoc, "unsupported TriCore store: " + Mnemonic);
  if (!isInt<10>(Off)) {
    if (HasBol && isInt<16>(Off))
      return emitInst(Inst, BolOpc, baseOp(Mem), immOp(Off), regOp(Src));
    return error(Mem.getStartLoc(),
                 Mnemonic + " offset out of range" +
                     (HasBol ? " (expected simm16)" : " (expected simm10)"));
  }
  return emitInst(Inst, Opc, baseOp(Mem), immOp(Off), regOp(Src));
}

MatchResult TriCoreAsmParser::match1Op(SMLoc IDLoc, StringRef Mnemonic,
                                       MCInst &Inst) {
  unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                     .Case("nop", TriCore::NOP16)
                     .Case("ret", TriCore::RET16)
                     .Case("rfe", TriCore::RFE16)
                     .Case("dsync", TriCore::DSYNC)
                     .Case("isync", TriCore::ISYNC)
                     .Case("enable", TriCore::ENABLE)
                     .Case("disable", TriCore::DISABLE)
                     .Case("debug", TriCore::DEBUG16)
                     .Case("svlcx", TriCore::SVLCX32)
                     .Case("rslcx", TriCore::RSLCX32)
                     .Case("rfm", TriCore::RFM32)
                     .Case("wait", TriCore::WAIT32)
                     .Case("lsync", TriCore::LSYNC32)
                     .Case("rfh", TriCore::RFH32)
                     .Default(0);
  if (!Opc)
    return MatchResult::NoMatch;
  if (Opc == TriCore::LSYNC32 && !getSTI().hasFeature(TriCore::FeatureTC18))
    return error(IDLoc, "lsync requires +tc18");
  if (Opc == TriCore::RFH32 && !getSTI().hasFeature(TriCore::FeatureHV))
    return error(IDLoc, "rfh requires +hv");
  return emitInst(Inst, Opc);
}

MatchResult TriCoreAsmParser::match2Op(SMLoc IDLoc, StringRef Mnemonic,
                                       const OperandVector &Operands,
                                       MCInst &Inst) {
  const TriCoreOperand &Op1 = getOperand(Operands, 1);
  bool HasTC18 = getSTI().hasFeature(TriCore::FeatureTC18);
  bool HasFPU = getSTI().hasFeature(TriCore::FeatureFPU);
  bool HasHV = getSTI().hasFeature(TriCore::FeatureHV);
  int64_t Imm = 0;

  if (Mnemonic == "call" && Op1.isImm())
    return emitInst(Inst, TriCore::CALL32, exprOp(Op1));
  if (Mnemonic == "calli" && Op1.isAddrReg())
    return emitInst(Inst, TriCore::CALLI32_a, regOp(Op1));
  if (Mnemonic == "ji" && Op1.isAddrReg())
    return emitInst(Inst, TriCore::JI16_a, regOp(Op1));
  if (Mnemonic == "j" && Op1.isImm())
    return emitInst(Inst, TriCore::J32, exprOp(Op1));
  if (Mnemonic == "syscall" && Op1.evalConstImm(Imm))
    return emitInst(Inst, TriCore::SYSCALL32, immOp(Imm));
  if (Mnemonic == "bisr" && Op1.evalConstImm(Imm)) {
    if (!isUInt<8>(Imm))
      return error(Op1.getStartLoc(), "expected 8-bit unsigned imm");
    return emitInst(Inst, TriCore::BISR16, immOp(Imm));
  }
  if (Mnemonic == "hvcall" && Op1.evalConstImm(Imm)) {
    if (!HasHV)
      return error(IDLoc, "hvcall requires +hv");
    return emitInst(Inst, TriCore::HVCALL32, immOp(Imm));
  }
  if (Mnemonic == "restore" && Op1.isDataReg())
    return emitInst(Inst, TriCore::RESTORE_d, regOp(Op1));
  if (Mnemonic == "disable" && Op1.isDataReg())
    return emitInst(Inst, TriCore::DISABLE_d, regOp(Op1));
  if (Mnemonic == "loopu" && Op1.isImm())
    return emitInst(Inst, TriCore::LOOPU32, exprOp(Op1));
  if (Mnemonic == "rsub" && Op1.isDataReg())
    return emitInst(Inst, TriCore::RSUB16_r, regOp(Op1), regOp(Op1));
  if (Mnemonic == "not" && Op1.isDataReg())
    return emitInst(Inst, TriCore::NOT16_r, regOp(Op1), regOp(Op1));
  if (Mnemonic == "updfl" && Op1.isDataReg()) {
    if (!HasFPU)
      return error(IDLoc, "updfl requires +fpu");
    return emitInst(Inst,
                    HasTC18 ? TriCore::UPDFL32_TC18_r : TriCore::UPDFL32_r,
                    regOp(Op1));
  }
  if (Op1.isMem()) {
    int64_t Off = 0;
    if (!evalMemOff(Op1, Off))
      return error(Op1.getStartLoc(), "expected constant offset");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("cachei.i", TriCore::CACHEI_I)
                       .Case("cachei.w", TriCore::CACHEI_W)
                       .Case("cachea.w", TriCore::CACHEA_W)
                       .Case("cachea.wi", TriCore::CACHEA_WI)
                       .Case("cachea.i", TriCore::CACHEA_I)
                       .Case("cachei.wi", TriCore::CACHEI_WI)
                       .Case("cachei.i.vm", TriCore::CACHEI_I_VM)
                       .Case("cachei.w.vm", TriCore::CACHEI_W_VM)
                       .Case("cachea.w.vm", TriCore::CACHEA_W_VM)
                       .Case("cachea.wi.vm", TriCore::CACHEA_WI_VM)
                       .Case("cachea.i.vm", TriCore::CACHEA_I_VM)
                       .Case("cachei.wi.vm", TriCore::CACHEI_WI_VM)
                       .Default(0);
    if (!Opc)
      return error(IDLoc, "unsupported TriCore mnemonic: " + Mnemonic);
    if (Mnemonic.ends_with(".vm") && !HasHV)
      return error(IDLoc, Mnemonic + " requires +hv");
    return emitInst(Inst, Opc, baseOp(Op1), immOp(Off));
  }
  return MatchResult::NoMatch;
}

MatchResult TriCoreAsmParser::match3Op(SMLoc IDLoc, StringRef Mnemonic,
                                       const OperandVector &Operands,
                                       MCInst &Inst) {
  const TriCoreOperand &Op1 = getOperand(Operands, 1);
  const TriCoreOperand &Op2 = getOperand(Operands, 2);
  bool HasTC18 = getSTI().hasFeature(TriCore::FeatureTC18);
  bool HasFPU = getSTI().hasFeature(TriCore::FeatureFPU);
  bool HasDFPU = getSTI().hasFeature(TriCore::FeatureDFPU);
  bool HasHV = getSTI().hasFeature(TriCore::FeatureHV);
  int64_t Imm = 0;
  int64_t Off = 0;

  if (Mnemonic == "mtcr" && evalCSR(Op1, Imm) && Op2.isDataReg())
    return emitInst(Inst, TriCore::MTCR32, immOp(Imm), regOp(Op2));
  if (Mnemonic == "mfcr" && Op1.isDataReg() && evalCSR(Op2, Imm))
    return emitInst(Inst, TriCore::MFCR32, regOp(Op1), immOp(Imm));
  if (Mnemonic == "mtdcr" && evalCSR(Op1, Imm) && Op2.isExtReg()) {
    if (!HasHV)
      return error(IDLoc, "mtdcr requires +hv");
    return emitInst(Inst, TriCore::MTDCR32, immOp(Imm), regOp(Op2));
  }
  if (Mnemonic == "mfdcr" && Op1.isExtReg() && evalCSR(Op2, Imm)) {
    if (!HasHV)
      return error(IDLoc, "mfdcr requires +hv");
    return emitInst(Inst, TriCore::MFDCR32, regOp(Op1), immOp(Imm));
  }
  if (Mnemonic == "mov" && Op1.isDataReg() && Op2.isDataReg())
    return emitInst(Inst, TriCore::MOV16_rr, regOp(Op1), regOp(Op2));
  if (Mnemonic == "mov" && Op1.isDataReg() && Op2.evalConstImm(Imm))
    return emitInst(Inst, TriCore::MOV32_ri, regOp(Op1), immOp(Imm));
  if (Mnemonic == "movh" && Op1.isDataReg() && Op2.isImm()) {
    if (Op2.getRelocPart() == RelocPart::Hi)
      return emitInst(Inst, TriCore::MOVH32_sym, regOp(Op1), exprOp(Op2));
    if (Op2.evalConstImm(Imm))
      return emitInst(Inst, TriCore::MOVH32_ri, regOp(Op1), immOp(Imm));
    return error(Op2.getStartLoc(), "invalid movh operand");
  }
  if (Mnemonic == "movh.a" && Op1.isAddrReg() && Op2.evalConstImm(Imm))
    return emitInst(Inst, TriCore::MOVH_A32_ri, regOp(Op1), immOp(Imm));
  if (Mnemonic == "mov.a" && Op1.isAddrReg() && Op2.isDataReg())
    return emitInst(Inst, TriCore::MOV_A32_rd, regOp(Op1), regOp(Op2));
  if (Mnemonic == "mov.a" && Op1.isAddrReg() && Op2.evalConstImm(Imm))
    return emitInst(Inst, TriCore::MOV_A16_ri, regOp(Op1), immOp(Imm));
  if (Mnemonic == "sub.a" && Op1.isAddrReg() && Op1.getReg() == TriCore::A10 &&
      Op2.evalConstImm(Imm))
    return emitInst(Inst, TriCore::SUB_A16_sp, immOp(Imm));
  if (Mnemonic == "sh" && Op1.isDataReg() && Op2.evalConstImm(Imm))
    return emitInst(Inst, TriCore::SH16_ri, regOp(Op1), regOp(Op1), immOp(Imm));
  if (Mnemonic == "sha" && Op1.isDataReg() && Op2.evalConstImm(Imm)) {
    if (!isInt<4>(Imm))
      return error(Op2.getStartLoc(), "expected 4-bit signed imm");
    return emitInst(Inst, TriCore::SHA16_ri, regOp(Op1), regOp(Op1),
                    immOp(Imm));
  }
  if ((Mnemonic == "jz" || Mnemonic == "jnz") && Op1.isDataReg() &&
      Op2.isImm()) {
    bool IsNZ = (Mnemonic == "jnz");
    if (Op1.getReg() == TriCore::D15)
      return emitInst(Inst, IsNZ ? TriCore::JNZ16_d15 : TriCore::JZ16_d15,
                      exprOp(Op2));
    return emitInst(Inst, IsNZ ? TriCore::JNZ16_d : TriCore::JZ16_d, regOp(Op1),
                    exprOp(Op2));
  }
  if (Mnemonic == "loop" && Op1.isAddrReg() && Op2.isImm())
    return emitInst(Inst, TriCore::LOOP32, regOp(Op1), exprOp(Op2));
  if (Mnemonic == "mov.d" && Op1.isDataReg() && Op2.isAddrReg())
    return emitInst(Inst, TriCore::MOV_D32_ra, regOp(Op1), regOp(Op2));
  if (Mnemonic == "mov.aa" && Op1.isAddrReg() && Op2.isAddrReg())
    return emitInst(Inst, TriCore::MOV_AA16, regOp(Op1), regOp(Op2));
  if (Mnemonic == "add.a" && Op1.isAddrReg() && Op2.isAddrReg())
    return emitInst(Inst, TriCore::ADD_A16_rr, regOp(Op1), regOp(Op1),
                    regOp(Op2));
  if (Mnemonic == "add.a" && Op1.isAddrReg() && Op2.evalConstImm(Imm) &&
      isInt<4>(Imm))
    return emitInst(Inst, TriCore::ADD_A16_ri, regOp(Op1), regOp(Op1),
                    immOp(Imm));
  if (Mnemonic == "lea" && Op1.isAddrReg() && Op2.isMem()) {
    if (!evalMemOff(Op2, Off))
      return error(Op2.getStartLoc(), "expected constant offset");
    return emitInst(Inst, TriCore::LEA32, regOp(Op1), baseOp(Op2), immOp(Off));
  }
  if (Op2.isMem() && (Op1.isDataReg() || Op1.isAddrReg() || Op1.isExtReg()))
    return matchLoad(IDLoc, Mnemonic, Op1, Op2, Inst);
  if (Op1.isMem() && (Op2.isDataReg() || Op2.isAddrReg() || Op2.isExtReg()))
    return matchStore(IDLoc, Mnemonic, Op1, Op2, Inst);
  if (Op1.isDataReg() && Op2.isDataReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("abs", TriCore::ABS32_r)
                       .Case("abss", TriCore::ABSS32_r)
                       .Case("parity", TriCore::PARITY32_r)
                       .Case("clz", TriCore::CLZ32_r)
                       .Case("clo", TriCore::CLO32_r)
                       .Case("cls", TriCore::CLS32_r)
                       .Case("popcnt.w", TriCore::POPCNT32_r)
                       .Case("sat.b", TriCore::SATB32)
                       .Case("sat.bu", TriCore::SATBU32)
                       .Case("sat.h", TriCore::SATH32)
                       .Case("sat.hu", TriCore::SATHU32)
                       .Default(0);
    if (!Opc && HasFPU) {
      if (HasTC18) {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("abs.f", TriCore::ABSF32_TC18_r)
                  .Case("neg.f", TriCore::NEGF32_TC18_r)
                  .Case("ftoi", TriCore::FTOI32_TC18_r)
                  .Case("ftou", TriCore::FTOU32_TC18_r)
                  .Case("ftoiz", TriCore::FTOIZ32_TC18_r)
                  .Case("ftouz", TriCore::FTOUZ32_TC18_r)
                  .Case("ftoin", TriCore::FTOIN32_TC18_r)
                  .Case("itof", TriCore::ITOF32_TC18_r)
                  .Case("utof", TriCore::UTOF32_TC18_r)
                  .Case("qseed.f", TriCore::QSEEDF32_TC18_r)
                  .Case("hptof", TriCore::HPTOF32_TC18_r)
                  .Case("ftohp", TriCore::FTOHP32_TC18_r)
                  .Default(0);
      } else {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("ftoiz", TriCore::FTOIZ32_r)
                  .Case("ftouz", TriCore::FTOUZ32_r)
                  .Case("itof", TriCore::ITOF32_r)
                  .Case("utof", TriCore::UTOF32_r)
                  .Case("qseed.f", TriCore::QSEEDF32_r)
                  .Default(0);
      }
    }
    if (!Opc)
      return error(IDLoc,
                   "unsupported TriCore unary instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2));
  }
  if (HasDFPU && ((Op1.isExtReg() && Op2.isExtReg()) ||
                  (Op1.isDataReg() && Op2.isExtReg()) ||
                  (Op1.isExtReg() && Op2.isDataReg()))) {
    unsigned Opc = 0;
    if (Op1.isExtReg() && Op2.isExtReg()) {
      Opc = StringSwitch<unsigned>(Mnemonic)
                .Case("abs.df", TriCore::ABS_DF)
                .Case("neg.df", TriCore::NEG_DF)
                .Case("qseed.df", TriCore::QSEED_DF)
                .Case("dftol", TriCore::DFTOL)
                .Case("dftolz", TriCore::DFTOLZ)
                .Case("dftoul", TriCore::DFTOUL)
                .Case("dftoulz", TriCore::DFTOULZ)
                .Case("ltodf", TriCore::LTODF)
                .Case("ultodf", TriCore::ULTODF)
                .Default(0);
    } else if (Op1.isDataReg() && Op2.isExtReg()) {
      Opc = StringSwitch<unsigned>(Mnemonic)
                .Case("dftoi", TriCore::DFTOI)
                .Case("dftou", TriCore::DFTOU)
                .Case("dftoiz", TriCore::DFTOIZ)
                .Case("dftouz", TriCore::DFTOUZ)
                .Case("dftoin", TriCore::DFTOIN)
                .Case("dftof", TriCore::DFTOF)
                .Default(0);
    } else {
      Opc = StringSwitch<unsigned>(Mnemonic)
                .Case("itodf", TriCore::ITODF)
                .Case("utodf", TriCore::UTODF)
                .Case("ftodf", TriCore::FTODF)
                .Default(0);
    }
    if (!Opc)
      return error(IDLoc,
                   "unsupported TriCore dfpu unary instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2));
  }
  return MatchResult::NoMatch;
}

MatchResult TriCoreAsmParser::match4Op(SMLoc IDLoc, StringRef Mnemonic,
                                       const OperandVector &Operands,
                                       MCInst &Inst) {
  const TriCoreOperand &Op1 = getOperand(Operands, 1);
  const TriCoreOperand &Op2 = getOperand(Operands, 2);
  const TriCoreOperand &Op3 = getOperand(Operands, 3);
  bool HasTC18 = getSTI().hasFeature(TriCore::FeatureTC18);
  bool HasFPU = getSTI().hasFeature(TriCore::FeatureFPU);
  bool HasDFPU = getSTI().hasFeature(TriCore::FeatureDFPU);
  int64_t Imm = 0;

  if (Mnemonic == "addi" && Op1.isDataReg() && Op2.isDataReg() && Op3.isImm()) {
    if (Op3.getRelocPart() == RelocPart::Lo)
      return emitInst(Inst, TriCore::ADDI32_sym, regOp(Op1), regOp(Op2),
                      exprOp(Op3));
    if (Op3.evalConstImm(Imm))
      return emitInst(Inst, TriCore::ADDI32_ri, regOp(Op1), regOp(Op2),
                      immOp(Imm));
    return error(Op3.getStartLoc(), "invalid addi operand");
  }
  if (Mnemonic == "st.t" && Op1.evalConstImm(Imm)) {
    int64_t Bpos = 0, Val = 0;
    if (!Op2.evalConstImm(Bpos) || !Op3.evalConstImm(Val))
      return error(IDLoc, "expected st.t bit position and value");
    uint32_t Addr = static_cast<uint32_t>(Imm);
    if ((Addr & 0x0FFFC000u) != 0)
      return error(Op1.getStartLoc(),
                   "st.t absolute address out of 18-bit range");
    if (!isUInt<3>(Bpos) || !isUInt<1>(Val))
      return error(Op2.getStartLoc(),
                   "expected st.t bpos in 0..7 and value in 0..1");
    return emitInst(Inst, TriCore::ST32_t, immOp(Addr), immOp(Bpos),
                    immOp(Val));
  }
  if ((Mnemonic == "crc32" || Mnemonic == "crc32b.w") && Op1.isDataReg() &&
      Op2.isDataReg() && Op3.isDataReg())
    return emitInst(Inst, TriCore::CRC32B_W, regOp(Op1), regOp(Op2),
                    regOp(Op3));
  if (Mnemonic == "shuffle" && Op1.isDataReg() && Op2.isDataReg() &&
      Op3.evalConstImm(Imm))
    return emitInst(Inst, TriCore::SHUFFLE32_ri, regOp(Op1), regOp(Op2),
                    immOp(Imm));
  if (Op1.isDataReg() && Op2.isDataReg() && Op3.evalConstImm(Imm) &&
      (Mnemonic == "sh" || Mnemonic == "sha" || Mnemonic == "and" ||
       Mnemonic == "or" || Mnemonic == "xor" || Mnemonic == "eq" ||
       Mnemonic == "ne" || Mnemonic == "lt" || Mnemonic == "lt.u" ||
       Mnemonic == "ge" || Mnemonic == "ge.u")) {
    bool IsSigned = (Mnemonic == "sh" || Mnemonic == "sha" ||
                     Mnemonic == "eq" || Mnemonic == "ne" ||
                     Mnemonic == "lt" || Mnemonic == "ge");
    if (IsSigned ? !isInt<9>(Imm) : !isUInt<9>(Imm))
      return error(Op3.getStartLoc(),
                   IsSigned ? "expected 9-bit signed immediate"
                            : "expected 9-bit unsigned immediate");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("sh", TriCore::SH32_ri)
                       .Case("sha", TriCore::SHA32_ri)
                       .Case("and", TriCore::AND32_ri)
                       .Case("or", TriCore::OR32_ri)
                       .Case("xor", TriCore::XOR32_ri)
                       .Case("eq", TriCore::EQ32_ri)
                       .Case("ne", TriCore::NE32_ri)
                       .Case("lt", TriCore::LT32_ri)
                       .Case("lt.u", TriCore::LTU32_ri)
                       .Case("ge", TriCore::GE32_ri)
                       .Case("ge.u", TriCore::GEU32_ri)
                       .Default(0);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), immOp(Imm));
  }
  if ((Mnemonic == "jz.t" || Mnemonic == "jnz.t") && Op1.isDataReg() &&
      Op2.evalConstImm(Imm) && Op3.isImm()) {
    if (!isUInt<5>(Imm))
      return error(Op2.getStartLoc(), "expected 5-bit unsigned bit position");
    bool IsNZ = (Mnemonic == "jnz.t");
    if (Op1.getReg() == TriCore::D15 && isUInt<4>(Imm))
      return emitInst(Inst, IsNZ ? TriCore::JNZT16_d15 : TriCore::JZT16_d15,
                      immOp(Imm), exprOp(Op3));
    return emitInst(Inst, IsNZ ? TriCore::JNZT32 : TriCore::JZT32, regOp(Op1),
                    immOp(Imm), exprOp(Op3));
  }
  if (Op1.isDataReg() && Op2.isDataReg() && Op3.isImm() &&
      (Mnemonic == "jeq" || Mnemonic == "jne" || Mnemonic == "jlt" ||
       Mnemonic == "jlt.u" || Mnemonic == "jge" || Mnemonic == "jge.u")) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("jeq", TriCore::JEQ32_rr)
                       .Case("jne", TriCore::JNE32_rr)
                       .Case("jlt", TriCore::JLT32_rr)
                       .Case("jlt.u", TriCore::JLTU32_rr)
                       .Case("jge", TriCore::JGE32_rr)
                       .Case("jge.u", TriCore::JGEU32_rr)
                       .Default(0);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), exprOp(Op3));
  }
  if (Op1.isDataReg() && Op2.evalConstImm(Imm) && Op3.isImm() &&
      (Mnemonic == "jeq" || Mnemonic == "jne" || Mnemonic == "jlt" ||
       Mnemonic == "jlt.u" || Mnemonic == "jge" || Mnemonic == "jge.u")) {
    bool IsUnsigned = (Mnemonic == "jlt.u" || Mnemonic == "jge.u");
    if (IsUnsigned ? !isUInt<4>(Imm) : !isInt<4>(Imm))
      return error(Op2.getStartLoc(),
                   IsUnsigned ? "expected 4-bit unsigned immediate"
                              : "expected 4-bit signed immediate");
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("jeq", TriCore::JEQ32_ri)
                       .Case("jne", TriCore::JNE32_ri)
                       .Case("jlt", TriCore::JLT32_ri)
                       .Case("jlt.u", TriCore::JLTU32_ri)
                       .Case("jge", TriCore::JGE32_ri)
                       .Case("jge.u", TriCore::JGEU32_ri)
                       .Default(0);
    return emitInst(Inst, Opc, regOp(Op1), immOp(Imm), exprOp(Op3));
  }
  if ((Mnemonic == "cmov" || Mnemonic == "cmovn") && Op1.isDataReg() &&
      Op2.isDataReg() && Op2.getReg() == TriCore::D15 && Op3.isDataReg())
    return emitInst(Inst,
                    Mnemonic == "cmov" ? TriCore::CMOV16_rr
                                       : TriCore::CMOVN16_rr,
                    regOp(Op1), regOp(Op1), regOp(Op3));
  if ((Mnemonic == "cmov" || Mnemonic == "cadd" || Mnemonic == "caddn") &&
      Op1.isDataReg() && Op2.isDataReg() && Op2.getReg() == TriCore::D15 &&
      Op3.evalConstImm(Imm) && isInt<4>(Imm)) {
    unsigned Opc16 = Mnemonic == "cmov"   ? TriCore::CMOV16_ri
                     : Mnemonic == "cadd" ? TriCore::CADD16_ri
                                          : TriCore::CADDN16_ri;
    return emitInst(Inst, Opc16, regOp(Op1), regOp(Op1), immOp(Imm));
  }
  if (Op1.isDataReg() && Op2.isDataReg() && Op3.isDataReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("add", TriCore::ADD32_rr)
                       .Case("sub", TriCore::SUB32_rr)
                       .Case("add.h", TriCore::ADD_H32_rr)
                       .Case("sub.h", TriCore::SUB_H32_rr)
                       .Case("adds.h", TriCore::ADDS_H32_rr)
                       .Case("subs.h", TriCore::SUBS_H32_rr)
                       .Case("addx", TriCore::ADDX32_rr)
                       .Case("subx", TriCore::SUBX32_rr)
                       .Case("addc", TriCore::ADDC32_rr)
                       .Case("subc", TriCore::SUBC32_rr)
                       .Case("adds", TriCore::ADDS32_rr)
                       .Case("adds.u", TriCore::ADDSU32_rr)
                       .Case("subs", TriCore::SUBS32_rr)
                       .Case("subs.u", TriCore::SUBSU32_rr)
                       .Case("absdif", TriCore::ABSDIF32_rr)
                       .Case("min", TriCore::MIN32_rr)
                       .Case("min.u", TriCore::MINU32_rr)
                       .Case("max", TriCore::MAX32_rr)
                       .Case("max.u", TriCore::MAXU32_rr)
                       .Case("mul", TriCore::MUL32_rr)
                       .Case("and", TriCore::AND32_rr)
                       .Case("or", TriCore::OR32_rr)
                       .Case("xor", TriCore::XOR32_rr)
                       .Case("sh", TriCore::SH32_rr)
                       .Case("sha", TriCore::SHA32_rr)
                       .Case("eq", TriCore::EQ32_rr)
                       .Case("ne", TriCore::NE32_rr)
                       .Case("lt", TriCore::LT32_rr)
                       .Case("lt.u", TriCore::LTU32_rr)
                       .Case("ge", TriCore::GE32_rr)
                       .Case("ge.u", TriCore::GEU32_rr)
                       .Default(0);
    if (!Opc && HasFPU) {
      if (HasTC18) {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("add.f", TriCore::ADDF32_TC18_rr)
                  .Case("sub.f", TriCore::SUBF32_TC18_rr)
                  .Case("mul.f", TriCore::MULF32_TC18_rr)
                  .Case("div.f", TriCore::DIVF32_TC18_rr)
                  .Case("cmp.f", TriCore::CMPF32_TC18_rr)
                  .Case("max.f", TriCore::MAXF32_TC18_rr)
                  .Case("min.f", TriCore::MINF32_TC18_rr)
                  .Case("ftoq31", TriCore::FTOQ31_TC18_r)
                  .Case("ftoq31z", TriCore::FTOQ31Z_TC18_r)
                  .Case("q31tof", TriCore::Q31TOF_TC18_r)
                  .Default(0);
      } else {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("add.f", TriCore::ADDF32_rr)
                  .Case("sub.f", TriCore::SUBF32_rr)
                  .Case("mul.f", TriCore::MULF32_rr)
                  .Case("div.f", TriCore::DIVF32_rr)
                  .Case("cmp.f", TriCore::CMPF32_rr)
                  .Case("ftoq31", TriCore::FTOQ31_r)
                  .Case("ftoq31z", TriCore::FTOQ31Z_r)
                  .Case("q31tof", TriCore::Q31TOF_r)
                  .Default(0);
      }
    }
    if (!Opc)
      return error(IDLoc, "unsupported TriCore 3-op instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3));
  }
  if (Op1.isExtReg() && Op2.isDataReg() && Op3.isDataReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("mul", TriCore::MUL64_rr)
                       .Case("mul.u", TriCore::MULU64_rr)
                       .Case("div", TriCore::DIV32_rr)
                       .Case("div.u", TriCore::DIVU32_rr)
                       .Default(0);
    if (!Opc)
      return error(IDLoc,
                   "unsupported TriCore ext 3-op instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3));
  }
  if (Op1.isExtReg() && Op2.isExtReg() && Op3.isExtReg()) {
    unsigned Opc = 0;
    if (HasTC18) {
      Opc = StringSwitch<unsigned>(Mnemonic)
                .Case("div64", TriCore::DIV64_rr)
                .Case("div64.u", TriCore::DIV64U_rr)
                .Case("rem64", TriCore::REM64_rr)
                .Case("rem64.u", TriCore::REM64U_rr)
                .Default(0);
    }
    if (!Opc && HasDFPU) {
      Opc = StringSwitch<unsigned>(Mnemonic)
                .Case("add.df", TriCore::ADD_DF)
                .Case("sub.df", TriCore::SUB_DF)
                .Case("mul.df", TriCore::MUL_DF)
                .Case("div.df", TriCore::DIV_DF)
                .Case("max.df", TriCore::MAX_DF)
                .Case("min.df", TriCore::MIN_DF)
                .Default(0);
    }
    if (!Opc)
      return error(IDLoc, "unsupported TriCore ext/dfpu 3-op instruction: " +
                              Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3));
  }
  if (Mnemonic == "cmp.df" && HasDFPU && Op1.isDataReg() && Op2.isExtReg() &&
      Op3.isExtReg())
    return emitInst(Inst, TriCore::CMP_DF, regOp(Op1), regOp(Op2), regOp(Op3));
  if (Op1.isAddrReg() && Op2.isAddrReg() && Op3.isAddrReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("add.a", TriCore::ADD_A32_rr)
                       .Case("sub.a", TriCore::SUB_A32_rr)
                       .Default(0);
    if (!Opc)
      return error(IDLoc, "unsupported TriCore addr op: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3));
  }
  if (Op1.isDataReg() && Op2.isAddrReg() && Op3.isAddrReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("eq.a", TriCore::EQ_A32_rr)
                       .Case("ne.a", TriCore::NE_A32_rr)
                       .Case("lt.a", TriCore::LT_A32_rr)
                       .Case("ge.a", TriCore::GE_A32_rr)
                       .Default(0);
    if (!Opc)
      return error(IDLoc, "unsupported TriCore addr cmp: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3));
  }
  return MatchResult::NoMatch;
}

MatchResult TriCoreAsmParser::match5Op(SMLoc IDLoc, StringRef Mnemonic,
                                       const OperandVector &Operands,
                                       MCInst &Inst) {
  const TriCoreOperand &Op1 = getOperand(Operands, 1);
  const TriCoreOperand &Op2 = getOperand(Operands, 2);
  const TriCoreOperand &Op3 = getOperand(Operands, 3);
  const TriCoreOperand &Op4 = getOperand(Operands, 4);
  bool HasTC18 = getSTI().hasFeature(TriCore::FeatureTC18);
  bool HasFPU = getSTI().hasFeature(TriCore::FeatureFPU);
  bool HasDFPU = getSTI().hasFeature(TriCore::FeatureDFPU);
  int64_t Imm1 = 0, Imm2 = 0;

  if (Op1.isDataReg() && Op2.isDataReg() && Op3.isDataReg() &&
      Op4.isDataReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("sel", TriCore::SEL32_rrr)
                       .Case("seln", TriCore::SELN32_rrr)
                       .Case("cadd", TriCore::CADD32_rrr)
                       .Case("caddn", TriCore::CADDN32_rrr)
                       .Case("csub", TriCore::CSUB32_rrr)
                       .Case("csubn", TriCore::CSUBN32_rrr)
                       .Case("madd", TriCore::MADD32_rrr)
                       .Case("msub", TriCore::MSUB32_rrr)
                       .Case("dextr", TriCore::DEXTR32_rrr)
                       .Default(0);
    if (!Opc && HasFPU) {
      if (HasTC18) {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("madd.f", TriCore::MADDF32_TC18_rrr)
                  .Case("msub.f", TriCore::MSUBF32_TC18_rrr)
                  .Default(0);
      } else {
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("madd.f", TriCore::MADDF32_rrr)
                  .Case("msub.f", TriCore::MSUBF32_rrr)
                  .Default(0);
      }
    }
    if (!Opc)
      return error(IDLoc, "unsupported TriCore 4-op instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3), regOp(Op4));
  }
  if (Mnemonic == "mul.q" && Op1.isDataReg() && Op2.isDataReg() &&
      Op3.isDataReg() && Op4.evalConstImm(Imm1))
    return emitInst(Inst, TriCore::MUL_Q32_rr, regOp(Op1), regOp(Op2),
                    regOp(Op3), immOp(Imm1));
  if (Mnemonic == "imask" && Op1.isExtReg() &&
      (Op2.isDataReg() || Op2.evalConstImm(Imm1)) && Op3.evalConstImm(Imm1) &&
      Op4.evalConstImm(Imm2)) {
    int64_t Const4 = 0, Pos = 0, Width = 0;
    if (!Op3.evalConstImm(Pos) || !Op4.evalConstImm(Width) || !isUInt<5>(Pos) ||
        !isUInt<5>(Width))
      return error(Op3.getStartLoc(), "expected 5-bit pos/width");
    if (Op2.isDataReg())
      return emitInst(Inst, TriCore::IMASK32_r, regOp(Op1), regOp(Op2),
                      immOp(Pos), immOp(Width));
    if (!Op2.evalConstImm(Const4) || !isUInt<4>(Const4))
      return error(Op2.getStartLoc(), "expected 4-bit unsigned");
    return emitInst(Inst, TriCore::IMASK32_i, regOp(Op1), immOp(Const4),
                    immOp(Pos), immOp(Width));
  }
  if (Mnemonic == "dextr" && Op1.isDataReg() && Op2.isDataReg() &&
      Op3.isDataReg() && Op4.evalConstImm(Imm1))
    return emitInst(Inst, TriCore::DEXTR32_rri, regOp(Op1), regOp(Op2),
                    regOp(Op3), immOp(Imm1));
  if ((Mnemonic == "extr" || Mnemonic == "extr.u") && Op1.isDataReg() &&
      Op2.isDataReg() && Op3.evalConstImm(Imm1) && Op4.evalConstImm(Imm2))
    return emitInst(Inst,
                    Mnemonic == "extr" ? TriCore::EXTR32_ri
                                       : TriCore::EXTRU32_ri,
                    regOp(Op1), regOp(Op2), immOp(Imm1), immOp(Imm2));
  if (Mnemonic == "addsc.a" && Op1.isAddrReg() && Op2.isAddrReg() &&
      Op3.isDataReg() && Op4.evalConstImm(Imm1))
    return emitInst(Inst, TriCore::ADDSC_A32, regOp(Op1), regOp(Op2),
                    regOp(Op3), immOp(Imm1));
  if (Op1.isExtReg() && Op2.isExtReg() && Op3.isDataReg() && Op4.isDataReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("madd", TriCore::MADD64_rrr)
                       .Case("madd.u", TriCore::MADDU64_rrr)
                       .Case("msub", TriCore::MSUB64_rrr)
                       .Case("msub.u", TriCore::MSUBU64_rrr)
                       .Default(0);
    if (!Opc)
      return error(IDLoc,
                   "unsupported TriCore ext mac instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3), regOp(Op4));
  }
  if (HasDFPU && Op1.isExtReg() && Op2.isExtReg() && Op3.isExtReg() &&
      Op4.isExtReg()) {
    unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                       .Case("madd.df", TriCore::MADD_DF)
                       .Case("msub.df", TriCore::MSUB_DF)
                       .Default(0);
    if (!Opc)
      return error(IDLoc,
                   "unsupported TriCore dfpu mac instruction: " + Mnemonic);
    return emitInst(Inst, Opc, regOp(Op1), regOp(Op2), regOp(Op3), regOp(Op4));
  }
  return MatchResult::NoMatch;
}

MatchResult TriCoreAsmParser::match6Op(SMLoc IDLoc, StringRef Mnemonic,
                                       const OperandVector &Operands,
                                       MCInst &Inst) {
  const TriCoreOperand &Op1 = getOperand(Operands, 1);
  const TriCoreOperand &Op2 = getOperand(Operands, 2);
  const TriCoreOperand &Op3 = getOperand(Operands, 3);
  const TriCoreOperand &Op4 = getOperand(Operands, 4);
  const TriCoreOperand &Op5 = getOperand(Operands, 5);

  if ((Mnemonic == "ins.t" || Mnemonic == "insn.t") && Op1.isDataReg() &&
      Op2.isDataReg() && Op4.isDataReg()) {
    int64_t Pos1 = 0, Pos2 = 0;
    if (!Op3.evalConstImm(Pos1) || !Op5.evalConstImm(Pos2) ||
        !isUInt<5>(Pos1) || !isUInt<5>(Pos2))
      return error(IDLoc, "expected 5-bit bit positions for ins.t");
    return emitInst(Inst,
                    Mnemonic == "ins.t" ? TriCore::INS_T32 : TriCore::INSN_T32,
                    regOp(Op1), regOp(Op2), immOp(Pos1), regOp(Op4),
                    immOp(Pos2));
  }
  if ((Mnemonic == "madd.q" || Mnemonic == "msub.q") && Op1.isDataReg() &&
      Op2.isDataReg() && Op3.isDataReg() && Op4.isDataReg()) {
    int64_t Shift = 0;
    if (!Op5.evalConstImm(Shift))
      return error(Op5.getStartLoc(), "expected Q-format shift");
    return emitInst(Inst,
                    Mnemonic == "madd.q" ? TriCore::MADD_Q32_rrr
                                         : TriCore::MSUB_Q32_rrr,
                    regOp(Op1), regOp(Op2), regOp(Op3), regOp(Op4),
                    immOp(Shift));
  }
  if (Mnemonic == "insert" && Op1.isDataReg() && Op2.isDataReg() &&
      Op3.isDataReg()) {
    int64_t Pos = 0, Width = 0;
    if (!Op4.evalConstImm(Pos) || !Op5.evalConstImm(Width))
      return error(Op4.getStartLoc(), "expected pos and width");
    return emitInst(Inst, TriCore::INSERT32_rri, regOp(Op1), regOp(Op2),
                    regOp(Op3), immOp(Pos), immOp(Width));
  }
  return MatchResult::NoMatch;
}

bool TriCoreAsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid TriCore instruction");

  StringRef Mnemonic = getOperand(Operands, 0).getToken();
  MCInst Inst;
  MatchResult Res = [&] {
    switch (Operands.size()) {
    case 1: return match1Op(IDLoc, Mnemonic, Inst);
    case 2: return match2Op(IDLoc, Mnemonic, Operands, Inst);
    case 3: return match3Op(IDLoc, Mnemonic, Operands, Inst);
    case 4: return match4Op(IDLoc, Mnemonic, Operands, Inst);
    case 5: return match5Op(IDLoc, Mnemonic, Operands, Inst);
    case 6: return match6Op(IDLoc, Mnemonic, Operands, Inst);
    default: return MatchResult::NoMatch;
    }
  }();

  if (Res == MatchResult::Error)
    return true;
  if (Res == MatchResult::NoMatch)
    return Parser.Error(IDLoc,
                        Operands.size() == 1
                            ? "unsupported TriCore mnemonic: " + Mnemonic
                            : "unsupported TriCore instruction or operands: " +
                                  Mnemonic);

  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreAsmParser() {
  RegisterMCAsmParser<TriCoreAsmParser> X(getTheTriCoreTarget());
}
