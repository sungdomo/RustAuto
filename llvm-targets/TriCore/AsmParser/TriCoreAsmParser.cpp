//===-- TriCoreAsmParser.cpp - Parse TriCore assembly to MCInst -----------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "MCTargetDesc/TriCoreMCTargetDesc.h"
#include "TargetInfo/TriCoreTargetInfo.h"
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

class TriCoreOperand : public MCParsedAsmOperand {
  enum KindTy { k_Token, k_Register } Kind;
  std::string Tok;
  MCRegister Reg;
  SMLoc Start, End;

public:
  TriCoreOperand(StringRef T, SMLoc S, SMLoc E)
      : Kind(k_Token), Tok(T.str()), Start(S), End(E) {}
  TriCoreOperand(MCRegister R, SMLoc S, SMLoc E)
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

bool TriCoreAsmParser::parseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                     SMLoc &EndLoc) {
  StartLoc = Parser.getTok().getLoc();
  EndLoc = Parser.getTok().getEndLoc();
  return Parser.Error(StartLoc, "TriCore register parsing not implemented");
}

ParseStatus TriCoreAsmParser::tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                                               SMLoc &EndLoc) {
  return ParseStatus::NoMatch;
}

bool TriCoreAsmParser::parseInstruction(ParseInstructionInfo &Info,
                                        StringRef Name, SMLoc NameLoc,
                                        OperandVector &Operands) {
  std::string Lower = Name.lower();
  Operands.push_back(
      std::make_unique<TriCoreOperand>(Lower, NameLoc, NameLoc));
  if (Parser.getLexer().isNot(AsmToken::EndOfStatement))
    Parser.eatToEndOfStatement();
  else
    Parser.Lex(); // Consume EndOfStatement.
  return false;
}

bool TriCoreAsmParser::matchAndEmitInstruction(
    SMLoc IDLoc, unsigned &Opcode, OperandVector &Operands, MCStreamer &Out,
    uint64_t &ErrorInfo, bool MatchingInlineAsm) {
  if (Operands.empty() || !Operands[0]->isToken())
    return Parser.Error(IDLoc, "invalid TriCore instruction");

  StringRef Mnemonic = static_cast<TriCoreOperand &>(*Operands[0]).getToken();
  unsigned Opc = 0;
  if (Mnemonic == "nop")
    Opc = TriCore::NOP16;
  else if (Mnemonic == "ret")
    Opc = TriCore::RET16;
  else if (Mnemonic == "dsync")
    Opc = TriCore::DSYNC;
  else if (Mnemonic == "isync")
    Opc = TriCore::ISYNC;
  else if (Mnemonic == "debug")
    Opc = TriCore::DEBUG16;
  else
    return Parser.Error(IDLoc, "unsupported TriCore inline assembly mnemonic: " +
                                   Mnemonic);

  MCInst Inst;
  Inst.setOpcode(Opc);
  Out.emitInstruction(Inst, getSTI());
  return false;
}

extern "C" LLVM_ABI LLVM_EXTERNAL_VISIBILITY void
LLVMInitializeTriCoreAsmParser() {
  RegisterMCAsmParser<TriCoreAsmParser> X(getTheTriCoreTarget());
}
