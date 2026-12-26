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
  bool HasTC18 = getSTI().hasFeature(TriCore::FeatureTC18);
  bool HasFPU = getSTI().hasFeature(TriCore::FeatureFPU);
  bool HasDFPU = getSTI().hasFeature(TriCore::FeatureDFPU);
  bool HasHV = getSTI().hasFeature(TriCore::FeatureHV);

  auto evalImm = [&](size_t Idx, int64_t &Val) -> bool {
    return op(Idx).evalConstImm(Val);
  };
  auto evalCSR = [&](size_t Idx, int64_t &Val) -> bool {
    if (op(Idx).evalConstImm(Val))
      return true;
    if (op(Idx).isImm() && op(Idx).getRelocPart() == RelocPart::None) {
      if (const auto *SRE = dyn_cast<MCSymbolRefExpr>(op(Idx).getExpr()))
        return lookupTriCoreCSR(SRE->getSymbol().getName(), Val);
    }
    return false;
  };
  auto evalMemOff = [&](size_t Idx, int64_t &Off) -> bool {
    return op(Idx).isMem() && op(Idx).getMemOffset()->evaluateAsAbsolute(Off);
  };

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
                       .Case("svlcx", TriCore::SVLCX32)
                       .Case("rslcx", TriCore::RSLCX32)
                       .Case("rfm", TriCore::RFM32)
                       .Case("wait", TriCore::WAIT32)
                       .Case("lsync", TriCore::LSYNC32)
                       .Case("rfh", TriCore::RFH32)
                       .Default(0);
    if (!Opc)
      return Parser.Error(IDLoc, "unsupported TriCore mnemonic: " + Mnemonic);
    if (Opc == TriCore::LSYNC32 && !HasTC18)
      return Parser.Error(IDLoc, "lsync requires +tc18");
    if (Opc == TriCore::RFH32 && !HasHV)
      return Parser.Error(IDLoc, "rfh requires +hv");
    Inst.setOpcode(Opc);
  } else if (Operands.size() == 2) {
    int64_t Imm = 0;
    if (Mnemonic == "call" && op(1).isImm()) {
      Inst.setOpcode(TriCore::CALL32);
      Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
    } else if (Mnemonic == "calli" && op(1).isAddrReg()) {
      Inst.setOpcode(TriCore::CALLI32_a);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "ji" && op(1).isAddrReg()) {
      Inst.setOpcode(TriCore::JI16_a);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "j" && op(1).isImm()) {
      Inst.setOpcode(TriCore::J32);
      Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
    } else if (Mnemonic == "syscall" && evalImm(1, Imm)) {
      Inst.setOpcode(TriCore::SYSCALL32);
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "bisr" && evalImm(1, Imm)) {
      if (!isUInt<8>(Imm))
        return Parser.Error(op(1).getStartLoc(), "expected 8-bit unsigned imm");
      Inst.setOpcode(TriCore::BISR16);
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "hvcall" && evalImm(1, Imm)) {
      if (!HasHV)
        return Parser.Error(IDLoc, "hvcall requires +hv");
      Inst.setOpcode(TriCore::HVCALL32);
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "restore" && op(1).isDataReg()) {
      Inst.setOpcode(TriCore::RESTORE_d);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "disable" && op(1).isDataReg()) {
      Inst.setOpcode(TriCore::DISABLE_d);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "loopu" && op(1).isImm()) {
      Inst.setOpcode(TriCore::LOOPU32);
      Inst.addOperand(MCOperand::createExpr(op(1).getExpr()));
    } else if (Mnemonic == "rsub" && op(1).isDataReg()) {
      Inst.setOpcode(TriCore::RSUB16_r);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "not" && op(1).isDataReg()) {
      Inst.setOpcode(TriCore::NOT16_r);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (Mnemonic == "updfl" && op(1).isDataReg()) {
      if (!HasFPU)
        return Parser.Error(IDLoc, "updfl requires +fpu");
      Inst.setOpcode(HasTC18 ? TriCore::UPDFL32_TC18_r : TriCore::UPDFL32_r);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    } else if (op(1).isMem()) {
      int64_t Off = 0;
      if (!evalMemOff(1, Off))
        return Parser.Error(op(1).getStartLoc(), "expected constant offset");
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
        return Parser.Error(IDLoc, "unsupported TriCore mnemonic: " + Mnemonic);
      if (Mnemonic.ends_with(".vm") && !HasHV)
        return Parser.Error(IDLoc, Mnemonic + " requires +hv");
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
      Inst.addOperand(MCOperand::createImm(Off));
    } else {
      return Parser.Error(IDLoc,
                          "unsupported TriCore instruction or operands: " +
                              Mnemonic);
    }
  } else if (Operands.size() == 3) {
    int64_t Imm = 0;
    int64_t Off = 0;
    if (Mnemonic == "mtcr" && evalCSR(1, Imm) && op(2).isDataReg()) {
      Inst.setOpcode(TriCore::MTCR32);
      Inst.addOperand(MCOperand::createImm(Imm));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "mfcr" && op(1).isDataReg() && evalCSR(2, Imm)) {
      Inst.setOpcode(TriCore::MFCR32);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "mtdcr" && evalCSR(1, Imm) && op(2).isExtReg()) {
      if (!HasHV)
        return Parser.Error(IDLoc, "mtdcr requires +hv");
      Inst.setOpcode(TriCore::MTDCR32);
      Inst.addOperand(MCOperand::createImm(Imm));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "mfdcr" && op(1).isExtReg() && evalCSR(2, Imm)) {
      if (!HasHV)
        return Parser.Error(IDLoc, "mfdcr requires +hv");
      Inst.setOpcode(TriCore::MFDCR32);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "mov" && op(1).isDataReg() && op(2).isDataReg()) {
      Inst.setOpcode(TriCore::MOV16_rr);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "mov" && op(1).isDataReg() && evalImm(2, Imm)) {
      Inst.setOpcode(TriCore::MOV32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "movh" && op(1).isDataReg() && op(2).isImm()) {
      if (op(2).getRelocPart() == RelocPart::Hi) {
        Inst.setOpcode(TriCore::MOVH32_sym);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
      } else if (evalImm(2, Imm)) {
        Inst.setOpcode(TriCore::MOVH32_ri);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createImm(Imm));
      } else {
        return Parser.Error(op(2).getStartLoc(), "invalid movh operand");
      }
    } else if (Mnemonic == "movh.a" && op(1).isAddrReg() && evalImm(2, Imm)) {
      Inst.setOpcode(TriCore::MOVH_A32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "mov.a" && op(1).isAddrReg() && op(2).isDataReg()) {
      Inst.setOpcode(TriCore::MOV_A32_rd);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "mov.a" && op(1).isAddrReg() && evalImm(2, Imm)) {
      Inst.setOpcode(TriCore::MOV_A16_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "sub.a" && op(1).isAddrReg() &&
               op(1).getReg() == TriCore::A10 && evalImm(2, Imm)) {
      Inst.setOpcode(TriCore::SUB_A16_sp);
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "sh" && op(1).isDataReg() && evalImm(2, Imm)) {
      Inst.setOpcode(TriCore::SH16_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "sha" && op(1).isDataReg() && evalImm(2, Imm)) {
      if (!isInt<4>(Imm))
        return Parser.Error(op(2).getStartLoc(), "expected 4-bit signed imm");
      Inst.setOpcode(TriCore::SHA16_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if ((Mnemonic == "jz" || Mnemonic == "jnz") && op(1).isDataReg() &&
               op(2).isImm()) {
      bool IsNZ = (Mnemonic == "jnz");
      if (op(1).getReg() == TriCore::D15) {
        Inst.setOpcode(IsNZ ? TriCore::JNZ16_d15 : TriCore::JZ16_d15);
        Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
      } else {
        Inst.setOpcode(IsNZ ? TriCore::JNZ16_d : TriCore::JZ16_d);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
      }
    } else if (Mnemonic == "loop" && op(1).isAddrReg() && op(2).isImm()) {
      Inst.setOpcode(TriCore::LOOP32);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(2).getExpr()));
    } else if (Mnemonic == "mov.d" && op(1).isDataReg() && op(2).isAddrReg()) {
      Inst.setOpcode(TriCore::MOV_D32_ra);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "mov.aa" && op(1).isAddrReg() && op(2).isAddrReg()) {
      Inst.setOpcode(TriCore::MOV_AA16);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "add.a" && op(1).isAddrReg() && op(2).isAddrReg()) {
      Inst.setOpcode(TriCore::ADD_A16_rr);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (Mnemonic == "add.a" && op(1).isAddrReg() && evalImm(2, Imm) &&
               isInt<4>(Imm)) {
      Inst.setOpcode(TriCore::ADD_A16_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (Mnemonic == "lea" && op(1).isAddrReg() && op(2).isMem()) {
      if (!evalMemOff(2, Off))
        return Parser.Error(op(2).getStartLoc(), "expected constant offset");
      Inst.setOpcode(TriCore::LEA32);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
      Inst.addOperand(MCOperand::createImm(Off));
    } else if (op(2).isMem() &&
               (op(1).isDataReg() || op(1).isAddrReg() || op(1).isExtReg())) {
      if (!evalMemOff(2, Off))
        return Parser.Error(op(2).getStartLoc(), "expected constant offset");
      unsigned Opc = 0;
      if (op(1).isDataReg()) {
        if (op(2).getMemBase() == TriCore::A15) {
          unsigned Opc16 = 0;
          if (Mnemonic == "ld.w" && Off >= 0 && Off <= 60 && (Off & 3) == 0)
            Opc16 = TriCore::LD16_w_a15;
          else if (Mnemonic == "ld.bu" && Off >= 0 && Off <= 15)
            Opc16 = TriCore::LD16_bu_a15;
          else if (Mnemonic == "ld.h" && Off >= 0 && Off <= 30 && (Off & 1) == 0)
            Opc16 = TriCore::LD16_h_a15;
          if (Opc16) {
            Inst.setOpcode(Opc16);
            Inst.addOperand(MCOperand::createReg(op(1).getReg()));
            Inst.addOperand(MCOperand::createImm(Off));
            Out.emitInstruction(Inst, getSTI());
            return false;
          }
        }
        Opc = StringSwitch<unsigned>(Mnemonic)
                  .Case("ld.w", TriCore::LD32_w)
                  .Case("ld.b", TriCore::LD32_b)
                  .Case("ld.bu", TriCore::LD32_bu)
                  .Case("ld.h", TriCore::LD32_h)
                  .Case("ld.hu", TriCore::LD32_hu)
                  .Default(0);
      } else if (op(1).isAddrReg() && Mnemonic == "ld.a") {
        if (op(1).getReg() == TriCore::A15 &&
            op(2).getMemBase() == TriCore::A10 && Off >= 0 && Off <= 1020 &&
            (Off & 3) == 0) {
          Inst.setOpcode(TriCore::LD16_a_sp);
          Inst.addOperand(MCOperand::createImm(Off));
          Out.emitInstruction(Inst, getSTI());
          return false;
        }
        if (op(2).getMemBase() == TriCore::A15 && Off >= 0 && Off <= 60 &&
            (Off & 3) == 0) {
          Inst.setOpcode(TriCore::LD16_a_a15);
          Inst.addOperand(MCOperand::createReg(op(1).getReg()));
          Inst.addOperand(MCOperand::createImm(Off));
          Out.emitInstruction(Inst, getSTI());
          return false;
        }
        Opc = TriCore::LD32_a;
      } else if (op(1).isExtReg() && Mnemonic == "ld.d") {
        Opc = TriCore::LD32_d;
      }
      if (!Opc)
        return Parser.Error(IDLoc, "unsupported TriCore load: " + Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getMemBase()));
      Inst.addOperand(MCOperand::createImm(Off));
    } else if (op(1).isMem() &&
               (op(2).isDataReg() || op(2).isAddrReg() || op(2).isExtReg())) {
      if (!evalMemOff(1, Off))
        return Parser.Error(op(1).getStartLoc(), "expected constant offset");
      if (Mnemonic == "swap.w" && op(2).isDataReg()) {
        Inst.setOpcode(TriCore::SWAP32_w);
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
        Inst.addOperand(MCOperand::createImm(Off));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      } else if (Mnemonic == "cmpswap.w" && op(2).isExtReg()) {
        Inst.setOpcode(TriCore::CMPSWAP32_w);
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
        Inst.addOperand(MCOperand::createImm(Off));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      } else if (Mnemonic == "swapmsk.w" && op(2).isExtReg()) {
        Inst.setOpcode(TriCore::SWAPMSK32_w);
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
        Inst.addOperand(MCOperand::createImm(Off));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      } else if (Mnemonic == "ldmst" && op(2).isExtReg()) {
        Inst.setOpcode(TriCore::LDMST32);
        Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
        Inst.addOperand(MCOperand::createImm(Off));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      } else {
        unsigned Opc = 0;
        if (op(2).isDataReg()) {
          if (op(1).getMemBase() == TriCore::A15) {
            unsigned Opc16 = 0;
            if (Mnemonic == "st.w" && Off >= 0 && Off <= 60 && (Off & 3) == 0)
              Opc16 = TriCore::ST16_w_a15;
            else if (Mnemonic == "st.b" && Off >= 0 && Off <= 15)
              Opc16 = TriCore::ST16_b_a15;
            else if (Mnemonic == "st.h" && Off >= 0 && Off <= 30 &&
                     (Off & 1) == 0)
              Opc16 = TriCore::ST16_h_a15;
            if (Opc16) {
              Inst.setOpcode(Opc16);
              Inst.addOperand(MCOperand::createImm(Off));
              Inst.addOperand(MCOperand::createReg(op(2).getReg()));
              Out.emitInstruction(Inst, getSTI());
              return false;
            }
          }
          Opc = StringSwitch<unsigned>(Mnemonic)
                    .Case("st.w", TriCore::ST32_w)
                    .Case("st.b", TriCore::ST32_b)
                    .Case("st.h", TriCore::ST32_h)
                    .Default(0);
        } else if (op(2).isAddrReg() && Mnemonic == "st.a") {
          if (op(2).getReg() == TriCore::A15 &&
              op(1).getMemBase() == TriCore::A10 && Off >= 0 && Off <= 1020 &&
              (Off & 3) == 0) {
            Inst.setOpcode(TriCore::ST16_a_sp);
            Inst.addOperand(MCOperand::createImm(Off));
            Out.emitInstruction(Inst, getSTI());
            return false;
          }
          if (op(1).getMemBase() == TriCore::A15 && Off >= 0 && Off <= 60 &&
              (Off & 3) == 0) {
            Inst.setOpcode(TriCore::ST16_a_a15);
            Inst.addOperand(MCOperand::createImm(Off));
            Inst.addOperand(MCOperand::createReg(op(2).getReg()));
            Out.emitInstruction(Inst, getSTI());
            return false;
          }
          Opc = TriCore::ST32_a;
        } else if (op(2).isExtReg() && Mnemonic == "st.d") {
          Opc = TriCore::ST32_d;
        }
        if (!Opc)
          return Parser.Error(IDLoc, "unsupported TriCore store: " + Mnemonic);
        Inst.setOpcode(Opc);
        Inst.addOperand(MCOperand::createReg(op(1).getMemBase()));
        Inst.addOperand(MCOperand::createImm(Off));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      }
    } else if (op(1).isDataReg() && op(2).isDataReg()) {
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
        return Parser.Error(IDLoc,
                            "unsupported TriCore unary instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else if (HasDFPU &&
               ((op(1).isExtReg() && op(2).isExtReg()) ||
                (op(1).isDataReg() && op(2).isExtReg()) ||
                (op(1).isExtReg() && op(2).isDataReg()))) {
      unsigned Opc = 0;
      if (op(1).isExtReg() && op(2).isExtReg()) {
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
      } else if (op(1).isDataReg() && op(2).isExtReg()) {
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
        return Parser.Error(IDLoc,
                            "unsupported TriCore dfpu unary instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    } else {
      return Parser.Error(IDLoc,
                          "unsupported TriCore instruction or operands: " +
                              Mnemonic);
    }
  } else if (Operands.size() == 4) {
    int64_t Imm = 0;
    if (Mnemonic == "addi" && op(1).isDataReg() && op(2).isDataReg() &&
        op(3).isImm()) {
      if (op(3).getRelocPart() == RelocPart::Lo) {
        Inst.setOpcode(TriCore::ADDI32_sym);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
      } else if (evalImm(3, Imm)) {
        Inst.setOpcode(TriCore::ADDI32_ri);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
        Inst.addOperand(MCOperand::createImm(Imm));
      } else {
        return Parser.Error(op(3).getStartLoc(), "invalid addi operand");
      }
    } else if (Mnemonic == "st.t" && evalImm(1, Imm)) {
      int64_t Bpos = 0, Val = 0;
      if (!evalImm(2, Bpos) || !evalImm(3, Val))
        return Parser.Error(IDLoc, "expected st.t bit position and value");
      uint32_t Addr = static_cast<uint32_t>(Imm);
      if ((Addr & 0x0FFFC000u) != 0)
        return Parser.Error(op(1).getStartLoc(),
                            "st.t absolute address out of 18-bit range");
      if (!isUInt<3>(Bpos) || !isUInt<1>(Val))
        return Parser.Error(op(2).getStartLoc(),
                            "expected st.t bpos in 0..7 and value in 0..1");
      Inst.setOpcode(TriCore::ST32_t);
      Inst.addOperand(MCOperand::createImm(Addr));
      Inst.addOperand(MCOperand::createImm(Bpos));
      Inst.addOperand(MCOperand::createImm(Val));
    } else if ((Mnemonic == "crc32" || Mnemonic == "crc32b.w") &&
               op(1).isDataReg() && op(2).isDataReg() && op(3).isDataReg()) {
      Inst.setOpcode(TriCore::CRC32B_W);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (Mnemonic == "shuffle" && op(1).isDataReg() &&
               op(2).isDataReg() && evalImm(3, Imm)) {
      Inst.setOpcode(TriCore::SHUFFLE32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (op(1).isDataReg() && op(2).isDataReg() && evalImm(3, Imm) &&
               (Mnemonic == "sh" || Mnemonic == "sha" || Mnemonic == "and" ||
                Mnemonic == "or" || Mnemonic == "xor")) {
      bool IsSigned = (Mnemonic == "sh" || Mnemonic == "sha");
      if (IsSigned ? !isInt<9>(Imm) : !isUInt<9>(Imm))
        return Parser.Error(op(3).getStartLoc(),
                            IsSigned ? "expected 9-bit signed immediate"
                                     : "expected 9-bit unsigned immediate");
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("sh", TriCore::SH32_ri)
                         .Case("sha", TriCore::SHA32_ri)
                         .Case("and", TriCore::AND32_ri)
                         .Case("or", TriCore::OR32_ri)
                         .Case("xor", TriCore::XOR32_ri)
                         .Default(0);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (op(1).isDataReg() && op(2).isDataReg() && op(3).isImm() &&
               (Mnemonic == "jeq" || Mnemonic == "jne" || Mnemonic == "jlt" ||
                Mnemonic == "jlt.u" || Mnemonic == "jge" ||
                Mnemonic == "jge.u")) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("jeq", TriCore::JEQ32_rr)
                         .Case("jne", TriCore::JNE32_rr)
                         .Case("jlt", TriCore::JLT32_rr)
                         .Case("jlt.u", TriCore::JLTU32_rr)
                         .Case("jge", TriCore::JGE32_rr)
                         .Case("jge.u", TriCore::JGEU32_rr)
                         .Default(0);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
    } else if (op(1).isDataReg() && evalImm(2, Imm) && op(3).isImm() &&
               (Mnemonic == "jeq" || Mnemonic == "jne" || Mnemonic == "jlt" ||
                Mnemonic == "jlt.u" || Mnemonic == "jge" ||
                Mnemonic == "jge.u")) {
      bool IsUnsigned = (Mnemonic == "jlt.u" || Mnemonic == "jge.u");
      if (IsUnsigned ? !isUInt<4>(Imm) : !isInt<4>(Imm))
        return Parser.Error(op(2).getStartLoc(),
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
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
      Inst.addOperand(MCOperand::createExpr(op(3).getExpr()));
    } else if ((Mnemonic == "cmov" || Mnemonic == "cmovn") &&
               op(1).isDataReg() && op(2).isDataReg() &&
               op(2).getReg() == TriCore::D15 && op(3).isDataReg()) {
      Inst.setOpcode(Mnemonic == "cmov" ? TriCore::CMOV16_rr
                                        : TriCore::CMOVN16_rr);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if ((Mnemonic == "cmov" || Mnemonic == "cadd" ||
                Mnemonic == "caddn") &&
               op(1).isDataReg() && op(2).isDataReg() &&
               op(2).getReg() == TriCore::D15 && evalImm(3, Imm) &&
               isInt<4>(Imm)) {
      unsigned Opc16 = Mnemonic == "cmov"    ? TriCore::CMOV16_ri
                       : Mnemonic == "cadd"  ? TriCore::CADD16_ri
                                             : TriCore::CADDN16_ri;
      Inst.setOpcode(Opc16);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm));
    } else if (op(1).isDataReg() && op(2).isDataReg() && op(3).isDataReg()) {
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
        return Parser.Error(IDLoc,
                            "unsupported TriCore 3-op instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (op(1).isExtReg() && op(2).isDataReg() && op(3).isDataReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("mul", TriCore::MUL64_rr)
                         .Case("mul.u", TriCore::MULU64_rr)
                         .Case("div", TriCore::DIV32_rr)
                         .Case("div.u", TriCore::DIVU32_rr)
                         .Default(0);
      if (!Opc)
        return Parser.Error(IDLoc,
                            "unsupported TriCore ext 3-op instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (op(1).isExtReg() && op(2).isExtReg() && op(3).isExtReg()) {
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
        return Parser.Error(IDLoc,
                            "unsupported TriCore ext/dfpu 3-op instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (Mnemonic == "cmp.df" && HasDFPU && op(1).isDataReg() &&
               op(2).isExtReg() && op(3).isExtReg()) {
      Inst.setOpcode(TriCore::CMP_DF);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (op(1).isAddrReg() && op(2).isAddrReg() && op(3).isAddrReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("add.a", TriCore::ADD_A32_rr)
                         .Case("sub.a", TriCore::SUB_A32_rr)
                         .Default(0);
      if (!Opc)
        return Parser.Error(IDLoc, "unsupported TriCore addr op: " + Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else if (op(1).isDataReg() && op(2).isAddrReg() && op(3).isAddrReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("eq.a", TriCore::EQ_A32_rr)
                         .Case("ne.a", TriCore::NE_A32_rr)
                         .Case("lt.a", TriCore::LT_A32_rr)
                         .Case("ge.a", TriCore::GE_A32_rr)
                         .Default(0);
      if (!Opc)
        return Parser.Error(IDLoc, "unsupported TriCore addr cmp: " + Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    } else {
      return Parser.Error(IDLoc,
                          "unsupported TriCore instruction or operands: " +
                              Mnemonic);
    }
  } else if (Operands.size() == 5) {
    int64_t Imm1 = 0, Imm2 = 0;
    if (op(1).isDataReg() && op(2).isDataReg() && op(3).isDataReg() &&
        op(4).isDataReg()) {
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
        return Parser.Error(IDLoc,
                            "unsupported TriCore 4-op instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    } else if (Mnemonic == "mul.q" && op(1).isDataReg() && op(2).isDataReg() &&
               op(3).isDataReg() && evalImm(4, Imm1)) {
      Inst.setOpcode(TriCore::MUL_Q32_rr);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm1));
    } else if (Mnemonic == "imask" && op(1).isExtReg() &&
               (op(2).isDataReg() || evalImm(2, Imm1)) && evalImm(3, Imm1) &&
               evalImm(4, Imm2)) {
      int64_t Const4 = 0, Pos = 0, Width = 0;
      if (!evalImm(3, Pos) || !evalImm(4, Width) || !isUInt<5>(Pos) ||
          !isUInt<5>(Width))
        return Parser.Error(op(3).getStartLoc(), "expected 5-bit pos/width");
      if (op(2).isDataReg()) {
        Inst.setOpcode(TriCore::IMASK32_r);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      } else {
        if (!evalImm(2, Const4) || !isUInt<4>(Const4))
          return Parser.Error(op(2).getStartLoc(), "expected 4-bit unsigned");
        Inst.setOpcode(TriCore::IMASK32_i);
        Inst.addOperand(MCOperand::createReg(op(1).getReg()));
        Inst.addOperand(MCOperand::createImm(Const4));
      }
      Inst.addOperand(MCOperand::createImm(Pos));
      Inst.addOperand(MCOperand::createImm(Width));
    } else if (Mnemonic == "dextr" && op(1).isDataReg() && op(2).isDataReg() &&
               op(3).isDataReg() && evalImm(4, Imm1)) {
      Inst.setOpcode(TriCore::DEXTR32_rri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm1));
    } else if ((Mnemonic == "extr" || Mnemonic == "extr.u") &&
               op(1).isDataReg() && op(2).isDataReg() && evalImm(3, Imm1) &&
               evalImm(4, Imm2)) {
      Inst.setOpcode(Mnemonic == "extr" ? TriCore::EXTR32_ri
                                        : TriCore::EXTRU32_ri);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm1));
      Inst.addOperand(MCOperand::createImm(Imm2));
    } else if (Mnemonic == "addsc.a" && op(1).isAddrReg() &&
               op(2).isAddrReg() && op(3).isDataReg() && evalImm(4, Imm1)) {
      Inst.setOpcode(TriCore::ADDSC_A32);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createImm(Imm1));
    } else if (op(1).isExtReg() && op(2).isExtReg() && op(3).isDataReg() &&
               op(4).isDataReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("madd", TriCore::MADD64_rrr)
                         .Case("madd.u", TriCore::MADDU64_rrr)
                         .Case("msub", TriCore::MSUB64_rrr)
                         .Case("msub.u", TriCore::MSUBU64_rrr)
                         .Default(0);
      if (!Opc)
        return Parser.Error(IDLoc,
                            "unsupported TriCore ext mac instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    } else if (HasDFPU && op(1).isExtReg() && op(2).isExtReg() &&
               op(3).isExtReg() && op(4).isExtReg()) {
      unsigned Opc = StringSwitch<unsigned>(Mnemonic)
                         .Case("madd.df", TriCore::MADD_DF)
                         .Case("msub.df", TriCore::MSUB_DF)
                         .Default(0);
      if (!Opc)
        return Parser.Error(IDLoc,
                            "unsupported TriCore dfpu mac instruction: " +
                                Mnemonic);
      Inst.setOpcode(Opc);
      Inst.addOperand(MCOperand::createReg(op(1).getReg()));
      Inst.addOperand(MCOperand::createReg(op(2).getReg()));
      Inst.addOperand(MCOperand::createReg(op(3).getReg()));
      Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    } else {
      return Parser.Error(IDLoc,
                          "unsupported TriCore instruction or operands: " +
                              Mnemonic);
    }
  } else if (Operands.size() == 6 &&
             (Mnemonic == "ins.t" || Mnemonic == "insn.t") &&
             op(1).isDataReg() && op(2).isDataReg() && op(4).isDataReg()) {
    int64_t Pos1 = 0, Pos2 = 0;
    if (!evalImm(3, Pos1) || !evalImm(5, Pos2) || !isUInt<5>(Pos1) ||
        !isUInt<5>(Pos2))
      return Parser.Error(IDLoc, "expected 5-bit bit positions for ins.t");
    Inst.setOpcode(Mnemonic == "ins.t" ? TriCore::INS_T32 : TriCore::INSN_T32);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createImm(Pos1));
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createImm(Pos2));
  } else if (Operands.size() == 6 &&
             (Mnemonic == "madd.q" || Mnemonic == "msub.q") &&
             op(1).isDataReg() && op(2).isDataReg() && op(3).isDataReg() &&
             op(4).isDataReg()) {
    int64_t Shift = 0;
    if (!evalImm(5, Shift))
      return Parser.Error(op(5).getStartLoc(), "expected Q-format shift");
    Inst.setOpcode(Mnemonic == "madd.q" ? TriCore::MADD_Q32_rrr
                                        : TriCore::MSUB_Q32_rrr);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createReg(op(4).getReg()));
    Inst.addOperand(MCOperand::createImm(Shift));
  } else if (Operands.size() == 6 && Mnemonic == "insert" &&
             op(1).isDataReg() && op(2).isDataReg() && op(3).isDataReg()) {
    int64_t Pos = 0, Width = 0;
    if (!evalImm(4, Pos) || !evalImm(5, Width))
      return Parser.Error(op(4).getStartLoc(), "expected pos and width");
    Inst.setOpcode(TriCore::INSERT32_rri);
    Inst.addOperand(MCOperand::createReg(op(1).getReg()));
    Inst.addOperand(MCOperand::createReg(op(2).getReg()));
    Inst.addOperand(MCOperand::createReg(op(3).getReg()));
    Inst.addOperand(MCOperand::createImm(Pos));
    Inst.addOperand(MCOperand::createImm(Width));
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
