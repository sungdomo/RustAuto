//===-- RH850MCAsmInfo.cpp - RH850 asm properties -------------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850MCAsmInfo.h"
#include "llvm/MC/MCTargetOptions.h"
#include "llvm/TargetParser/Triple.h"

using namespace llvm;

void RH850MCAsmInfo::anchor() {}

RH850MCAsmInfo::RH850MCAsmInfo(const Triple &TT,
                               const MCTargetOptions &Options) {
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

  if (Options.getABIName() == "ccrh" ||
      TT.getEnvironmentName().equals_insensitive("ccrh")) {
    // CC-RH emits leading '_' on global symbols (via DataLayout m:o);
    // align private label prefixes with m:o so ELF strips temporaries.
    PrivateGlobalPrefix = "L";
    PrivateLabelPrefix = "L";
  }
}
