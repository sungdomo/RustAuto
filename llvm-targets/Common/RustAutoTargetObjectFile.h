//===-- RustAutoTargetObjectFile.h - Shared Small-Data ELF Info -*- C++ -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOTARGETOBJECTFILE_H
#define LLVM_LIB_TARGET_RUSTAUTO_COMMON_RUSTAUTOTARGETOBJECTFILE_H

#include "llvm/ADT/SmallString.h"
#include "llvm/BinaryFormat/ELF.h"
#include "llvm/CodeGen/TargetLoweringObjectFileImpl.h"
#include "llvm/IR/Constants.h"
#include "llvm/IR/DataLayout.h"
#include "llvm/IR/GlobalVariable.h"
#include "llvm/IR/Module.h"
#include "llvm/MC/MCContext.h"
#include "llvm/MC/MCSectionELF.h"
#include "llvm/Target/TargetMachine.h"

namespace llvm::rustauto {

template <bool AllowSmallROData>
class RustAutoTargetObjectFileBase : public TargetLoweringObjectFileELF {
protected:
  MCSection *SmallDataSection = nullptr;
  MCSection *SmallBSSSection = nullptr;
  MCSection *SmallRODataSection = nullptr;
  unsigned SSThreshold = 0;

  void initializeSmallSections(MCContext &Ctx, const TargetMachine &TM) {
    TargetLoweringObjectFileELF::Initialize(Ctx, TM);
    SmallDataSection = getContext().getELFSection(
        ".sdata", ELF::SHT_PROGBITS, ELF::SHF_WRITE | ELF::SHF_ALLOC);
    SmallBSSSection = getContext().getELFSection(
        ".sbss", ELF::SHT_NOBITS, ELF::SHF_WRITE | ELF::SHF_ALLOC);
    if constexpr (AllowSmallROData) {
      SmallRODataSection = getContext().getELFSection(
          ".sdata2", ELF::SHT_PROGBITS, ELF::SHF_ALLOC);
    }
  }

  void loadSmallDataLimit(Module &M, unsigned CliThreshold) {
    TargetLoweringObjectFileELF::getModuleMetadata(M);
    SSThreshold = CliThreshold;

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

public:
  bool isInSmallSection(uint64_t Size) const {
    return SSThreshold > 0 && Size > 0 && Size <= SSThreshold;
  }

  bool isGlobalInSmallSection(const GlobalObject *GO,
                              const TargetMachine &TM) const {
    if (SSThreshold == 0)
      return false;

    const auto *GVA = dyn_cast<GlobalVariable>(GO);
    if (!GVA || GVA->hasSection())
      return false;

    // Never override pragma-assigned sections.
    if (GVA->hasAttribute("data-section") || GVA->hasAttribute("bss-section") ||
        GVA->hasAttribute("rodata-section") ||
        GVA->hasAttribute("relro-section"))
      return false;

    if (GVA->isThreadLocal())
      return false;

    if ((GVA->hasExternalLinkage() && GVA->isDeclaration()) ||
        GVA->hasCommonLinkage())
      return false;

    // Keep __stack_chk_guard out of small-data sections so weak runtime
    // defaults and BSP overrides always use full 32-bit absolute addressing.
    if (GVA->getName() == "__stack_chk_guard")
      return false;

    Type *Ty = GVA->getValueType();
    if (!Ty->isSized())
      return false;

    SectionKind Kind = TargetLoweringObjectFile::getKindForGlobal(GVA, TM);
    if constexpr (AllowSmallROData) {
      if (!Kind.isBSS() && !Kind.isData() && !Kind.isReadOnly())
        return false;
    } else {
      if (!Kind.isBSS() && !Kind.isData())
        return false;
    }

    return isInSmallSection(GVA->getDataLayout().getTypeAllocSize(Ty));
  }

  MCSection *SelectSectionForGlobal(const GlobalObject *GO, SectionKind Kind,
                                    const TargetMachine &TM) const override {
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

      if constexpr (AllowSmallROData) {
        if (Kind.isReadOnly()) {
          if (EmitUniquedSection) {
            SmallString<128> Name(".sdata2.");
            Name.append(GO->getName());
            return getContext().getELFSection(Name.str(), ELF::SHT_PROGBITS,
                                              ELF::SHF_ALLOC);
          }
          return SmallRODataSection;
        }
      }
    }

    return TargetLoweringObjectFileELF::SelectSectionForGlobal(GO, Kind, TM);
  }
};

} // end namespace llvm::rustauto

#endif
