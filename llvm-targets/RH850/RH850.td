//===-- RH850.td - Describe the RH850 Target Machine -------*- tablegen -*-===//
//
// Part of the RustAuto Project.
//
//===----------------------------------------------------------------------===//

include "llvm/Target/Target.td"

//===----------------------------------------------------------------------===//
// RH850 Subtarget Features
//===----------------------------------------------------------------------===//

def FeatureG3M  : SubtargetFeature<"g3m", "HasG3M", "true",
                                   "Enable Renesas RH850 G3M ISA">;
def FeatureG3KH : SubtargetFeature<"g3kh", "HasG3KH", "true",
                                   "Enable Renesas RH850 G3KH ISA">;
def FeatureG4MH : SubtargetFeature<"g4mh", "HasG4MH", "true",
                                   "Enable Renesas RH850 G4MH ISA">;
def FeatureFPU  : SubtargetFeature<"fpu", "HasFPU", "true",
                                   "Enable RH850 hardware FPU">;
def FeatureSIMD : SubtargetFeature<"simd", "HasSIMD", "true",
                                   "Enable RH850 G4MH SIMD extensions">;
def FeatureHV   : SubtargetFeature<"hv", "HasHV", "true",
                                   "Enable RH850 G4MH hypervisor extensions">;
def FeatureFixedDiv : SubtargetFeature<"fixed-div", "HasFixedDiv", "true",
                                         "Use fixed-latency DIV/DIVU for deterministic WCET">;
def FeatureCCRH : SubtargetFeature<"ccrh", "HasCCRH", "true",
                                   "Use Renesas CC-RH calling convention and ABI">;

//===----------------------------------------------------------------------===//
// Register File, Calling Conventions & Instruction Descriptions
//===----------------------------------------------------------------------===//

include "RH850RegisterInfo.td"
include "RH850CallingConv.td"
include "RH850InstrInfo.td"
include "RH850Schedule.td"

def RH850InstrInfo : InstrInfo;

def RH850AsmWriter : AsmWriter {
  let AsmWriterClassName = "InstPrinter";
}

//===----------------------------------------------------------------------===//
// Supported RH850 Processors
//===----------------------------------------------------------------------===//

def : ProcessorModel<"rh850g3m",  RH850G3MModel, [FeatureG3M,  FeatureFPU]>;
def : ProcessorModel<"rh850g3kh", RH850G3MModel, [FeatureG3KH, FeatureFPU]>;
def : ProcessorModel<"rh850g4mh", RH850G4MHModel,
                     [FeatureG4MH, FeatureFPU, FeatureHV]>;
def : ProcessorModel<"rh850g4mh-fxu", RH850G4MHModel,
                     [FeatureG4MH, FeatureFPU, FeatureSIMD, FeatureHV]>;

def RH850 : Target {
  let InstructionSet = RH850InstrInfo;
  let AssemblyWriters = [RH850AsmWriter];
}
