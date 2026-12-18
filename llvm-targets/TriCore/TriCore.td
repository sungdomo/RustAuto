//===-- TriCore.td - Describe the TriCore Target Machine ---*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "llvm/Target/Target.td"

//===----------------------------------------------------------------------===//
// TriCore Subtarget Features
//===----------------------------------------------------------------------===//

def FeatureTC162 : SubtargetFeature<"tc162", "HasTC162", "true",
                                    "Enable TriCore TC1.6.2 (AURIX TC3xx) ISA">;
def FeatureTC18  : SubtargetFeature<"tc18", "HasTC18", "true",
                                    "Enable TriCore TC1.8 (AURIX TC4xx) ISA">;
def FeatureFPU   : SubtargetFeature<"fpu", "HasFPU", "true",
                                    "Enable hardware single-precision FPU">;

//===----------------------------------------------------------------------===//
// Register File, Calling Conventions & Instruction Descriptions
//===----------------------------------------------------------------------===//

include "TriCoreRegisterInfo.td"
include "TriCoreCallingConv.td"
include "TriCoreInstrInfo.td"
include "TriCoreSchedule.td"

def TriCoreInstrInfo : InstrInfo;

def TriCoreAsmWriter : AsmWriter {
  let AsmWriterClassName = "InstPrinter";
}

//===----------------------------------------------------------------------===//
// Supported TriCore Processors
//===----------------------------------------------------------------------===//

def : ProcessorModel<"tc27x", NoSchedModel, [FeatureTC162, FeatureFPU]>;
def : ProcessorModel<"tc37x", NoSchedModel, [FeatureTC162, FeatureFPU]>;
def : ProcessorModel<"tc49x", TC18Model,    [FeatureTC18,  FeatureFPU]>;

def TriCore : Target {
  let InstructionSet = TriCoreInstrInfo;
  let AssemblyWriters = [TriCoreAsmWriter];
}
