//===-- RH850InstPrinter.cpp - RH850 MCInst to assembly -------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850InstPrinter.h"
#include "llvm/MC/MCAsmInfo.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/MC/MCInstrInfo.h"
#include "llvm/Support/raw_ostream.h"

using namespace llvm;

#define DEBUG_TYPE "asm-printer"

#include "RH850GenAsmWriter.inc"

void RH850InstPrinter::printRegName(raw_ostream &OS, MCRegister Reg) {
  OS << getRegisterName(Reg);
}

void RH850InstPrinter::printInst(const MCInst *MI, uint64_t Address,
                                 StringRef Annot, const MCSubtargetInfo &STI,
                                 raw_ostream &O) {
  printInstruction(MI, Address, O);
  printAnnotation(O, Annot);
}

void RH850InstPrinter::printOperand(const MCInst *MI, unsigned OpNo,
                                    raw_ostream &O) {
  const MCOperand &Op = MI->getOperand(OpNo);
  if (Op.isReg()) {
    printRegName(O, Op.getReg());
    return;
  }
  if (Op.isImm()) {
    O << Op.getImm();
    return;
  }
  assert(Op.isExpr() && "unknown operand kind in printOperand");
  MAI.printExpr(O, *Op.getExpr());
}

void RH850InstPrinter::printRegList(const MCInst *MI, unsigned OpNo,
                                    raw_ostream &O) {
  static constexpr struct {
    unsigned Bit;
    const char *Name;
  } ListEntries[] = {
      {7, "r20"},  {6, "r21"},  {5, "r22"},  {4, "r23"},
      {11, "r24"}, {10, "r25"}, {9, "r26"},  {8, "r27"},
      {3, "r28"},  {2, "r29"},  {0, "ep"},   {1, "lp"},
  };
  uint32_t Mask = static_cast<uint32_t>(MI->getOperand(OpNo).getImm());
  O << '{';
  bool First = true;
  for (const auto &Entry : ListEntries) {
    if (Mask & (1u << Entry.Bit)) {
      if (!First)
        O << ", ";
      O << Entry.Name;
      First = false;
    }
  }
  O << '}';
}

void RH850InstPrinter::printFloatCond(const MCInst *MI, unsigned OpNo,
                                      raw_ostream &O) {
  switch (MI->getOperand(OpNo).getImm()) {
  case 1:
    O << "un";
    break;
  case 2:
    O << "eq";
    break;
  case 3:
    O << "ueq";
    break;
  case 4:
    O << "olt";
    break;
  case 5:
    O << "ult";
    break;
  case 6:
    O << "ole";
    break;
  case 7:
    O << "ule";
    break;
  default:
    O << MI->getOperand(OpNo).getImm();
    break;
  }
}

void RH850InstPrinter::printCondCode(const MCInst *MI, unsigned OpNo,
                                     raw_ostream &O) {
  static constexpr const char *Names[16] = {
      "v",  "c",  "z",  "nh", "s",  "t",  "lt", "le",
      "nv", "nc", "nz", "h",  "ns", "sa", "ge", "gt",
  };
  int64_t CC = MI->getOperand(OpNo).getImm();
  if (CC >= 0 && CC < 16)
    O << Names[CC];
  else
    O << CC;
}
