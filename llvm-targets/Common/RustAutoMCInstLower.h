//===-- RustAutoMCInstLower.h - Shared MCInst lowering ----------*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOMCINSTLOWER_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOMCINSTLOWER_H

#include "llvm/CodeGen/AsmPrinter.h"
#include "llvm/CodeGen/MachineBasicBlock.h"
#include "llvm/CodeGen/MachineInstr.h"
#include "llvm/CodeGen/MachineOperand.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCExpr.h"
#include "llvm/MC/MCInst.h"
#include "llvm/Support/ErrorHandling.h"

namespace llvm::rustauto {

inline MCOperand lowerMachineOperand(const MachineOperand &MO, MCContext &Ctx,
                                     AsmPrinter &Printer,
                                     const char *TargetName) {
  auto addOffset = [&](const MCSymbol *Sym) -> MCOperand {
    const MCExpr *Expr = MCSymbolRefExpr::create(Sym, Ctx);
    if (MO.getOffset() != 0)
      Expr = MCBinaryExpr::createAdd(
          Expr, MCConstantExpr::create(MO.getOffset(), Ctx), Ctx);
    return MCOperand::createExpr(Expr);
  };

  switch (MO.getType()) {
  case MachineOperand::MO_Register:
    if (MO.isImplicit())
      return {};
    return MCOperand::createReg(MO.getReg());
  case MachineOperand::MO_Immediate:
    return MCOperand::createImm(MO.getImm());
  case MachineOperand::MO_MachineBasicBlock:
    return MCOperand::createExpr(
        MCSymbolRefExpr::create(MO.getMBB()->getSymbol(), Ctx));
  case MachineOperand::MO_GlobalAddress:
    return addOffset(Printer.getSymbol(MO.getGlobal()));
  case MachineOperand::MO_ExternalSymbol:
    return addOffset(Printer.GetExternalSymbolSymbol(MO.getSymbolName()));
  case MachineOperand::MO_ConstantPoolIndex:
    return addOffset(Printer.GetCPISymbol(MO.getIndex()));
  case MachineOperand::MO_JumpTableIndex:
    return MCOperand::createExpr(
        MCSymbolRefExpr::create(Printer.GetJTISymbol(MO.getIndex()), Ctx));
  case MachineOperand::MO_BlockAddress:
    return addOffset(Printer.GetBlockAddressSymbol(MO.getBlockAddress()));
  case MachineOperand::MO_RegisterMask:
    return {};
  default:
    report_fatal_error(Twine("Unhandled MachineOperand in ") + TargetName +
                       "MCInstLower");
  }
}

inline void lowerMachineInstr(const MachineInstr *MI, MCInst &OutMI,
                              MCContext &Ctx, AsmPrinter &Printer,
                              const char *TargetName) {
  OutMI.setOpcode(MI->getOpcode());
  for (const MachineOperand &MO : MI->operands()) {
    MCOperand MCOp = lowerMachineOperand(MO, Ctx, Printer, TargetName);
    if (MCOp.isValid())
      OutMI.addOperand(MCOp);
  }
}

} // end namespace llvm::rustauto

#endif
