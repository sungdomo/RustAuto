//===-- RH850AsmParser.cpp - Parse RH850 assembly to MCInst ---------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/RH850MCTargetDesc.h"
#include "TargetInfo/RH850TargetInfo.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCParser/AsmLexer.h"
#include "llvm/MC/MCParser/MCParsedAsmOperand.h"
#include "llvm/MC/MCParser/MCTargetAsmParser.h"
#include "llvm/MC/MCStreamer.h"
#include "llvm/MC/MCSubtargetInfo.h"
#include "llvm/MC/TargetRegistry.h"
#include "llvm/Support/Compiler.h"
#include <memory>

using namespace llvm;

namespace {

class RH850Operand : public MCParsedAsmOperand {
  enum KindTy { k_Token, k_Register } Kind;
  std::string Tok;
  MCRegister Reg;
  SMLoc Start, End;

public:
  RH850Operand(StringRef T, SMLoc S, SMLoc E)
      : Kind(k_Token), Tok(T.str()), Start(S), End(E) {}
  RH850Operand(MCRegister R, SMLoc S, SMLoc E)
      : Kind(k_Register), Reg(R), Start(S), End(E) {}

  bool isToken() const override { return Kind == k_Token; }
  bool isImm() const override { return false; }
  bool isReg() const override { return Kind == k_Register; }
  MCRegister getReg() const override { return Reg; }
  bool isMem() const override { return false; }
  StringRef getToken() const { return Tok; }
  SMLoc getStartLoc() const override { return Start; }
  SMLoc getEndLoc() const override { return End; }

  void print(raw_ostream &OS, const MCAsmInfo &) const override {
    if (Kind == k_Token)
      OS << "Tok(" << Tok << ")";
    else
      OS << "Reg(" << Reg.id() << ")";
  }
};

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

bool RH850AsmParser::parseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                   SMLoc &EndLoc) {
  StartLoc = Parser.getTok().getLoc();
  EndLoc = Parser.getTok().getEndLoc();
  return Parser.Error(StartLoc, "RH850 register parsing not implemented");
}

ParseStatus RH850AsmParser::tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                             SMLoc &EndLoc) {
  return ParseStatus::NoMatch;
}

bool RH850AsmParser::parseInstruction(ParseInstructionInfo &Info,
                                      StringRef Name, SMLoc NameLoc,
                                      OperandVector &Operands) {
  std::string Lower = Name.lower();
  Operands.push_back(std::make_unique<RH850Operand>(Lower, NameLoc, NameLoc));
  if (Parser.getLexer().isNot(AsmToken::EndOfStatement))
    Parser.eatToEndOfStatement();
  else
    Parser.Lex(); // Consume EndOfStatement.
  return false;
}

bool RH850AsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid RH850 instruction");

  StringRef Mnemonic = static_cast<RH850Operand &>(*Operands[0]).getToken();
  unsigned Opc = 0;
  if (Mnemonic == "nop")
    Opc = RH850::NOP16;
  else if (Mnemonic == "syncm")
    Opc = RH850::SYNCM;
  else if (Mnemonic == "syncp")
    Opc = RH850::SYNCP;
  else if (Mnemonic == "trap")
    Opc = RH850::TRAP32;
  else
    return Parser.Error(IDLoc, "unsupported RH850 inline assembly mnemonic: " +
                                   Mnemonic);

  MCInst Inst;
  Inst.setOpcode(Opc);
  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeRH850AsmParser() {
  RegisterMCAsmParser<RH850AsmParser> X(getTheRH850Target());
}
