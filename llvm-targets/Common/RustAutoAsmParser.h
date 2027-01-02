//===-- RustAutoAsmParser.h - Shared AsmParser & Operand Base ---*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOASMPARSER_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOASMPARSER_H

#include "llvm/ADT/StringRef.h"
#include "llvm/ADT/Twine.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCParser/AsmLexer.h"
#include "llvm/MC/MCParser/MCParsedAsmOperand.h"
#include "llvm/MC/MCParser/MCTargetAsmParser.h"
#include "llvm/MC/MCRegister.h"
#include "llvm/MC/MCStreamer.h"
#include "llvm/Support/SMLoc.h"
#include "llvm/Support/raw_ostream.h"
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <utility>

namespace llvm::rustauto {

enum class MatchResult {
  Matched,
  NoMatch,
  Error,
};

class RustAutoAsmOperandBase : public MCParsedAsmOperand {
protected:
  enum KindTy { k_Token, k_Register, k_Expr, k_Mem, k_Target } Kind;
  std::string Tok;
  MCRegister Reg;
  const MCExpr *Expr = nullptr;
  MCRegister BaseReg;
  const MCExpr *OffsetExpr = nullptr;
  SMLoc Start, End;

  RustAutoAsmOperandBase(KindTy K, SMLoc S, SMLoc E)
      : Kind(K), Start(S), End(E) {}

public:
  RustAutoAsmOperandBase(StringRef T, SMLoc S, SMLoc E)
      : Kind(k_Token), Tok(T.str()), Start(S), End(E) {}
  RustAutoAsmOperandBase(MCRegister R, SMLoc S, SMLoc E)
      : Kind(k_Register), Reg(R), Start(S), End(E) {}
  RustAutoAsmOperandBase(const MCExpr *E, SMLoc S, SMLoc EndLoc)
      : Kind(k_Expr), Expr(E), Start(S), End(EndLoc) {}
  RustAutoAsmOperandBase(MCRegister Base, const MCExpr *Off, SMLoc S,
                         SMLoc EndLoc)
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

template <typename OperandT>
inline const OperandT &getOperand(const OperandVector &Operands, size_t Idx) {
  return static_cast<const OperandT &>(*Operands[Idx]);
}

inline MCOperand regOp(MCRegister R) { return MCOperand::createReg(R); }
inline MCOperand regOp(const RustAutoAsmOperandBase &Op) {
  return regOp(Op.getReg());
}
inline MCOperand baseOp(const RustAutoAsmOperandBase &Op) {
  return regOp(Op.getMemBase());
}
inline MCOperand immOp(int64_t V) { return MCOperand::createImm(V); }
inline MCOperand exprOp(const RustAutoAsmOperandBase &Op) {
  return MCOperand::createExpr(Op.getExpr());
}

template <typename... Ops>
inline MatchResult emitInst(MCInst &Inst, unsigned Opc, Ops &&...Operands) {
  Inst.setOpcode(Opc);
  (Inst.addOperand(std::forward<Ops>(Operands)), ...);
  return MatchResult::Matched;
}

template <typename Derived, typename OperandT>
class RustAutoAsmParserBase : public MCTargetAsmParser {
protected:
  MCAsmParser &Parser;

  Derived &derived() { return static_cast<Derived &>(*this); }

  static const OperandT &getOperand(const OperandVector &Operands, size_t Idx) {
    return rustauto::getOperand<OperandT>(Operands, Idx);
  }

  MatchResult error(SMLoc Loc, const Twine &Msg) {
    Parser.Error(Loc, Msg);
    return MatchResult::Error;
  }

  MatchResult match6Op(SMLoc, StringRef, const OperandVector &, MCInst &) {
    return MatchResult::NoMatch;
  }

  ParseStatus tryParseRegister(MCRegister &Reg, SMLoc &StartLoc,
                               SMLoc &EndLoc) override {
    const AsmToken &Tok = Parser.getTok();
    if (Tok.isNot(AsmToken::Identifier))
      return ParseStatus::NoMatch;
    MCRegister Candidate = Derived::parseRegisterName(Tok.getIdentifier());
    if (!Candidate)
      return ParseStatus::NoMatch;
    StartLoc = Tok.getLoc();
    EndLoc = Tok.getEndLoc();
    Reg = Candidate;
    Parser.Lex();
    return ParseStatus::Success;
  }

  bool parseRegister(MCRegister &Reg, SMLoc &StartLoc, SMLoc &EndLoc) override {
    if (tryParseRegister(Reg, StartLoc, EndLoc).isSuccess())
      return false;
    StartLoc = Parser.getTok().getLoc();
    EndLoc = Parser.getTok().getEndLoc();
    return Parser.Error(StartLoc, Twine("expected ") + Derived::targetName() +
                                      " register");
  }

  bool parseInstruction(ParseInstructionInfo & /*Info*/, StringRef Name,
                        SMLoc NameLoc, OperandVector &Operands) override {
    std::string Lower = Name.lower();
    Operands.push_back(std::make_unique<OperandT>(Lower, NameLoc, NameLoc));

    if (Parser.getLexer().isNot(AsmToken::EndOfStatement)) {
      if (derived().parseInstructionOperand(Operands, Lower))
        return true;
      while (Parser.getLexer().is(AsmToken::Comma)) {
        Parser.Lex(); // consume ','
        if (derived().parseInstructionOperand(Operands, Lower))
          return true;
      }
    }

    if (Parser.getLexer().isNot(AsmToken::EndOfStatement))
      return Parser.Error(Parser.getTok().getLoc(),
                          Twine("unexpected token in ") +
                              Derived::targetName() + " instruction");
    Parser.Lex(); // consume EndOfStatement
    return false;
  }

  bool matchAndEmitInstruction(SMLoc IDLoc, unsigned & /*Opcode*/,
                               OperandVector &Operands, MCStreamer &Out,
                               uint64_t & /*ErrorInfo*/,
                               bool /*MatchingInlineAsm*/) override {
    if (Operands.empty() || !Operands[0]->isToken())
      return Parser.Error(IDLoc, Twine("invalid ") + Derived::targetName() +
                                     " instruction");

    StringRef Mnemonic = getOperand(Operands, 0).getToken();
    MCInst Inst;
    MatchResult Res = [&] {
      switch (Operands.size()) {
      case 1:
        return derived().match1Op(IDLoc, Mnemonic, Inst);
      case 2:
        return derived().match2Op(IDLoc, Mnemonic, Operands, Inst);
      case 3:
        return derived().match3Op(IDLoc, Mnemonic, Operands, Inst);
      case 4:
        return derived().match4Op(IDLoc, Mnemonic, Operands, Inst);
      case 5:
        return derived().match5Op(IDLoc, Mnemonic, Operands, Inst);
      case 6:
        return derived().match6Op(IDLoc, Mnemonic, Operands, Inst);
      default:
        return MatchResult::NoMatch;
      }
    }();

    if (Res == MatchResult::Error)
      return true;
    if (Res == MatchResult::NoMatch) {
      if (Operands.size() == 1)
        return Parser.Error(IDLoc, Twine("unsupported ") +
                                       Derived::targetName() +
                                       " mnemonic: " + Mnemonic);
      return Parser.Error(IDLoc, Twine("unsupported ") + Derived::targetName() +
                                     " instruction or operands: " + Mnemonic);
    }

    Out.emitInstruction(Inst, getSTI());
    return false;
  }

  ParseStatus parseDirective(AsmToken /*DirectiveID*/) override {
    return ParseStatus::NoMatch;
  }

  void convertToMapAndConstraints(unsigned /*Kind*/,
                                  const OperandVector & /*Operands*/) override {
  }

public:
  RustAutoAsmParserBase(const MCSubtargetInfo &STI, MCAsmParser &Parser,
                        const MCInstrInfo &MII, const MCTargetOptions &Options)
      : MCTargetAsmParser(Options, STI, MII), Parser(Parser) {
    MCAsmParserExtension::Initialize(Parser);
  }
};

} // end namespace llvm::rustauto

#endif
