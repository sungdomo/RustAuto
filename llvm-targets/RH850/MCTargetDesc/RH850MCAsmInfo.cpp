//===-- RH850MCAsmInfo.cpp - RH850 asm properties -------------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850MCAsmInfo.h"

using namespace llvm;

void RH850MCAsmInfo::anchor() {}

RH850MCAsmInfo::RH850MCAsmInfo(const Triple &TT) {
  CodePointerSize = 4;
  CalleeSaveStackSlotSize = 4;
  IsLittleEndian = true;

  SupportsDebugInformation = true;
  Data16bitsDirective = "\t.hword\t";
  Data32bitsDirective = "\t.word\t";
  Data64bitsDirective = "\t.dword\t";
  ZeroDirective = "\t.space\t";
  CommentString = "--";

  UsesELFSectionDirectiveForBSS = true;
  ExceptionsType = ExceptionHandling::DwarfCFI;
  DwarfRegNumForCFI = true;
}
