# RustAuto Compiler Architecture

RustAuto pairs an upstream-aligned `rustc` frontend (`1.100.0`) with out-of-tree **LLVM 22** (`llvmorg-22.1.8`) target backends for **Infineon TriCore** (`TC1.6.2` / `TC1.8`) and **Renesas RH850** (`G3M` / `G3KH` / `G4MH`).

## 1. End-to-End Compilation Pipeline

```text
  Rust Source (.rs) + core + compiler-builtins
          │
          ▼
    rustc Frontend (pinned 1.100.0)
    • Custom target specs:
        targets/tricore-tc162-unknown-none-eabi.json
        targets/tricore-tc18-unknown-none-eabi.json
        targets/rh850-g3m-unknown-none-eabi.json
        targets/rh850-g4mh-unknown-none-eabi.json
    • Policy: panic=abort, relocation-model=static, no_std
          │
          ▼  LLVM IR
    LLVM 22 Optimizer & Codegen (out-of-tree targets symlinked into llvm/lib/Target/)
    ├── llvm-targets/TriCore/  (Split D/A regalloc, CSA FrameLowering, dsync/isync atomics)
    └── llvm-targets/RH850/    (GPR32, prepare/dispose, ldl.w/stc.w atomics, G4MH SIMD/FPU)
          │
          ├── AsmPrinter (.s) ─► Assembly inspection & verification
          └── LLVM MC Direct ELF (.o) + DWARF (primary build path)
                                           │
                                           ▼
                      LLD (rust-lld) or Vendor Linker (TASKING / CC-RH)
                      • Linked with C/AUTOSAR static libs (.a/.lib)
                      • Outputs .elf / .hex / .srec for ADS, CS+, e² studio, TRACE32
```

## 2. Why Direct ELF Emission via LLVM MC Is Mandatory

While assembly emission (`.s`) is supported for instruction-selection inspection and testing, **direct ELF object emission (`.o`) via `MCCodeEmitter` + `MCObjectWriter` is the primary build path**:

1. **Vendor Assembler Dialect Divergence**:
   - TriCore GNU `as`, TASKING `astc`, and Green Hills use incompatible pseudo-ops, register prefixes, and relocation modifiers.
   - Renesas `asrh` (CC-RH) and GNU `v850-as` differ in section directives, `.align` semantics, and relocation expressions.
   - Direct ELF emission eliminates external assembler dependencies and guarantees identical machine bytes across hosts.
2. **DWARF Debug Information for Board-Vendor Debuggers**:
   - Infineon **AURIX Development Studio (ADS)** / **UDE** / **TRACE32** and Renesas **CS+** / **e² studio** require accurate `.debug_info`, `.debug_line`, `.debug_frame`, and `.debug_loc` sections mapped to exact vendor DWARF register numbers (`0..15`=`d0..d15`, `16..31`=`a0..a15` for TriCore; `0..31`=`r0..r31` for RH850).
3. **Section-Level GC, MPU Isolation, and LTO**:
   - Automotive MCUs have strict Flash/SRAM budgets and MPU memory-protection regions (`PFLASH0`, `DSPR0`, `Local RAM`, calibration Flash).
   - Direct ELF emission with `-ffunction-sections` / `-fdata-sections` and `--gc-sections` / ThinLTO enables dead-code stripping and exact section placement.
4. **Deterministic, Reproducible Builds (ISO 26262)**:
   - Emitting ELF directly inside LLVM MC avoids external text-assembler non-determinism (timestamps, temp paths, tool version drift) so builds are bit-for-bit reproducible.

## 3. Shared Verification Infrastructure

Before expanding Instruction Selection (`ISel`) and Register Allocation (`RegAlloc`), RustAuto establishes four offline verification crates:

- `rustauto-targets`: Validates target spec invariants (`little`-endian, 32-bit pointers, `panic=abort`, `static` relocations, 32-bit atomics).
- `rustauto-elf`: Builds, parses, and validates ELF32 headers and `PT_LOAD` program headers for `EM_TRICORE` (`44`) and `EM_V800` (`36`).
- `rustauto-abi-harness`: Executable oracle for **TriCore EABI** and **Renesas CC-RH ABI** argument/return assignment and C/Rust FFI test generation.
- `rustauto-qemu-runner`: Executes generated TriCore ELF32 images in `qemu-system-tricore` (`tricore_testboard`, `-cpu tc37x`) and inspects live CPU/instruction traces.
