//===-- RH850TargetObjectFile.cpp - RH850 Object Info ---------------------===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#include "RH850TargetObjectFile.h"
#include "llvm/ADT/SmallString.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/IR/Constants.h"
#include "llvm/IR/DataLayout.h"
#include "llvm/IR/GlobalVariable.h"
#include "llvm/IR/Module.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCSectionELF.h"
#include "llvm/Support/CommandLine.h"
#include "llvm/Target/TargetMachine.h"

using namespace llvm;

static cl::opt<unsigned> RH850SmallDataThreshold(
    "rh850-sdata-threshold", cl::Hidden,
    cl::desc("RH850 automatic small-data size threshold in bytes"),
    cl::init(0));

void RH850TargetObjectFile::Initialize(MCContext &Ctx,
                                       const TargetMachine &TM) {
  TargetLoweringObjectFileELF::Initialize(Ctx, TM);
  SmallDataSection = getContext().getELFSection(
      ".sdata", ELF::SHT_PROGBITS, ELF::SHF_WRITE | ELF::SHF_ALLOC);
  SmallBSSSection = getContext().getELFSection(
      ".sbss", ELF::SHT_NOBITS, ELF::SHF_WRITE | ELF::SHF_ALLOC);
}

void RH850TargetObjectFile::getModuleMetadata(Module &M) {
  TargetLoweringObjectFileELF::getModuleMetadata(M);
  SSThreshold = RH850SmallDataThreshold;

  SmallVector<Module::ModuleFlagEntry, 8> ModuleFlags;
  M.getModuleFlagsMetadata(ModuleFlags);
  for (const auto &MFE : ModuleFlags) {
    if (MFE.Key->getString() == "SmallDataLimit") {
      unsigned Limit = mdconst::extract<ConstantInt>(MFE.Val)->getZExtValue();
      if (SSThreshold == 0)
        SSThreshold = Limit;
      break;
    }
  }
}

bool RH850TargetObjectFile::isInSmallSection(uint64_t Size) const {
  return SSThreshold > 0 && Size > 0 && Size <= SSThreshold;
}

bool RH850TargetObjectFile::isGlobalInSmallSection(
    const GlobalObject *GO, const TargetMachine &TM) const {
  if (SSThreshold == 0)
    return false;

  const auto *GVA = dyn_cast<GlobalVariable>(GO);
  if (!GVA)
    return false;

  if (GVA->hasSection())
    return false;

  // Never override pragma-assigned sections.
  if (GVA->hasAttribute("data-section") || GVA->hasAttribute("bss-section") ||
      GVA->hasAttribute("rodata-section") || GVA->hasAttribute("relro-section"))
    return false;

  if (GVA->isThreadLocal())
    return false;

  if ((GVA->hasExternalLinkage() && GVA->isDeclaration()) ||
      GVA->hasCommonLinkage())
    return false;

  // Keep __stack_chk_guard out of small-data sections so weak runtime defaults
  // and BSP overrides always use full 32-bit absolute addressing.
  if (GVA->getName() == "__stack_chk_guard")
    return false;

  Type *Ty = GVA->getValueType();
  if (!Ty->isSized())
    return false;

  // Only writable data/bss live in gp-relative LOCAL_RAM (.sdata / .sbss).
  SectionKind Kind = TargetLoweringObjectFile::getKindForGlobal(GVA, TM);
  if (!Kind.isBSS() && !Kind.isData())
    return false;

  return isInSmallSection(GVA->getDataLayout().getTypeAllocSize(Ty));
}

MCSection *RH850TargetObjectFile::SelectSectionForGlobal(
    const GlobalObject *GO, SectionKind Kind, const TargetMachine &TM) const {
  if (isGlobalInSmallSection(GO, TM)) {
    bool EmitUniquedSection = TM.getDataSections() && !GO->hasSection();

    if (Kind.isBSS()) {
      if (EmitUniquedSection) {
        SmallString<128> Name(".sbss.");
        Name.append(GO->getName());
        return getContext().getELFSection(Name.str(), ELF::SHT_NOBITS,
                                          ELF::SHF_WRITE | ELF::SHF_ALLOC);
      }
      return SmallBSSSection;
    }

    if (Kind.isData()) {
      if (EmitUniquedSection) {
        SmallString<128> Name(".sdata.");
        Name.append(GO->getName());
        return getContext().getELFSection(Name.str(), ELF::SHT_PROGBITS,
                                          ELF::SHF_WRITE | ELF::SHF_ALLOC);
      }
      return SmallDataSection;
    }
  }

  return TargetLoweringObjectFileELF::SelectSectionForGlobal(GO, Kind, TM);
}
