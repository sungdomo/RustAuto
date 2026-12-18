//===-- TriCoreMCInstLower.cpp - TriCore MachineInstr to MCInst -----------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "TriCoreMCInstLower.h"
#include "llvm/CodeGen/AsmPrinter.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineOperand.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/Support/ErrorHandling.h"

using namespace llvm;

MCOperand TriCoreMCInstLower::LowerOperand(const MachineOperand &MO) const {
  switch (MO.getType()) {
  case MachineOperand::MO_Register:
    if (MO.isImplicit())
      return {};
    return MCOperand::createReg(MO.getReg());
  case MachineOperand::MO_Immediate:
    return MCOperand::createImm(MO.getImm());
  case MachineOperand::MO_MachineBasicBlock:
    return MCOperand::createExpr(
        MCSymbolRefExpr::create(MO.getMBB()->getSymbol(), *Ctx));
  case MachineOperand::MO_GlobalAddress: {
    const MCSymbol *Sym = Printer.getSymbol(MO.getGlobal());
    const MCExpr *Expr = MCSymbolRefExpr::create(Sym, *Ctx);
    if (MO.getOffset() != 0)
      Expr = MCBinaryExpr::createAdd(
          Expr, MCConstantExpr::create(MO.getOffset(), *Ctx), *Ctx);
    return MCOperand::createExpr(Expr);
  }
  case MachineOperand::MO_ExternalSymbol: {
    const MCSymbol *Sym = Printer.GetExternalSymbolSymbol(MO.getSymbolName());
    const MCExpr *Expr = MCSymbolRefExpr::create(Sym, *Ctx);
    if (MO.getOffset() != 0)
      Expr = MCBinaryExpr::createAdd(
          Expr, MCConstantExpr::create(MO.getOffset(), *Ctx), *Ctx);
    return MCOperand::createExpr(Expr);
  }
  case MachineOperand::MO_ConstantPoolIndex: {
    const MCSymbol *Sym = Printer.GetCPISymbol(MO.getIndex());
    const MCExpr *Expr = MCSymbolRefExpr::create(Sym, *Ctx);
    if (MO.getOffset() != 0)
      Expr = MCBinaryExpr::createAdd(
          Expr, MCConstantExpr::create(MO.getOffset(), *Ctx), *Ctx);
    return MCOperand::createExpr(Expr);
  }
  case MachineOperand::MO_JumpTableIndex: {
    const MCSymbol *Sym = Printer.GetJTISymbol(MO.getIndex());
    return MCOperand::createExpr(MCSymbolRefExpr::create(Sym, *Ctx));
  }
  case MachineOperand::MO_BlockAddress: {
    const MCSymbol *Sym = Printer.GetBlockAddressSymbol(MO.getBlockAddress());
    const MCExpr *Expr = MCSymbolRefExpr::create(Sym, *Ctx);
    if (MO.getOffset() != 0)
      Expr = MCBinaryExpr::createAdd(
          Expr, MCConstantExpr::create(MO.getOffset(), *Ctx), *Ctx);
    return MCOperand::createExpr(Expr);
  }
  case MachineOperand::MO_RegisterMask:
    return {};
  default:
    llvm_unreachable("Unhandled MachineOperand in TriCoreMCInstLower");
  }
}

void TriCoreMCInstLower::Lower(const MachineInstr *MI, MCInst &OutMI) const {
  OutMI.setOpcode(MI->getOpcode());
  for (const MachineOperand &MO : MI->operands()) {
    MCOperand MCOp = LowerOperand(MO);
    if (MCOp.isValid())
      OutMI.addOperand(MCOp);
  }
}
