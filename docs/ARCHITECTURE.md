# RustAuto Compiler Architecture

RustAuto pairs an upstream-aligned `rustc` frontend (`1.101.0`) and **Clang / Clang++ 22** (standalone C11/C++17 with `lib/clang-runtimes/multilib.yaml`) with out-of-tree **LLVM 22** (`llvmorg-22.1.8`) target backends for **Infineon TriCore** (`TC1.6.2` / `TC1.8`) and **Renesas RH850** (`G3M` / `G3KH` / `G4MH`).

## 1. End-to-End Compilation Pipeline

```text
  Rust Source (.rs) + core + compiler_builtins + alloc + rustauto-atomic64 (or std + unwind)
  C11 / C++17 Source (.c / .cpp) + multilib (libc / libm / libc++ / compiler-rt)
          │
          ▼
    rustc 1.101.0 (6 target JSONs in targets/, 10 staged targets)  |  clang / clang++ 22 (8-profile multilib.yaml)
    • 6 no_std (4 *-unknown-none-eabi + 2 *-unknown-none-ccrh, panic=abort, static) + 4 std *-unknown-rustauto-eabi (panic=unwind)
          │
          ▼  LLVM IR / Bitcode (-flto, -flto=thin, -C linker-plugin-lto)
    LLVM 22 Optimizer & Codegen (out-of-tree targets symlinked into llvm/lib/Target/)
    ├── llvm-targets/TriCore/  (Split D/A regalloc, CSA FrameLowering, A0/A1/A8/A9 SDA, dsync/isync atomics)
    └── llvm-targets/RH850/    (GPR32, prepare/dispose + DWARF CFI, full Bcond, ldl.w/stc.w atomics, G4MH SIMD/FPU)
          │
          ├── AsmPrinter (.s) ─► Assembly inspection & verification
          └── LLVM MC Direct ELF (.o) + DWARF (primary build path)
                                           │
                                           ▼
                      LLD (lld / rust-lld) or Vendor Linker (TASKING / CC-RH)
                      • Full/Thin/Cross-Lang LTO, long-branch thunks, e_flags merging
                      • Outputs .elf / .hex / .srec for ADS, winIDEA, CS+, e² studio, TRACE32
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

## 3. Target Inventory, Shared Verification Workspace & Modular Build

### Target Specifications & Staged Rust Targets

- **Target Spec JSONs (`targets/`, 6 files)**:
  - `tricore-tc162-unknown-none-eabi.json`, `tricore-tc18-unknown-none-eabi.json`
  - `rh850-g3m-unknown-none-eabi.json`, `rh850-g4mh-unknown-none-eabi.json`
  - `rh850-g3m-unknown-none-ccrh.json`, `rh850-g4mh-unknown-none-ccrh.json` (CC-RH interop profiles)
- **Staged Rust Targets (`scripts/install-toolchain.sh`, 10 targets)**:
  - `#![no_std]` + `panic=abort` (6): `tricore-tc162-unknown-none-eabi`, `tricore-tc18-unknown-none-eabi`, `rh850-g3m-unknown-none-eabi`, `rh850-g4mh-unknown-none-eabi`, `rh850-g3m-unknown-none-ccrh`, `rh850-g4mh-unknown-none-ccrh`
  - Self-contained `std` + `panic=unwind` (4): `tricore-tc162-unknown-rustauto-eabi`, `tricore-tc18-unknown-rustauto-eabi`, `rh850-g3m-unknown-rustauto-eabi`, `rh850-g4mh-unknown-rustauto-eabi`
- **Standalone C11 / C++17 Multilib Profiles (8, `scripts/build-c-runtime.py`)**:
  - TriCore (2): `tricore/tc162`, `tricore/tc18`
  - RH850 ELF-EABI (3): `rh850/g3m`, `rh850/g4mh`, `rh850/g4mh-fxu`
  - RH850 CC-RH (3): `rh850/g3m-ccrh`, `rh850/g4mh-ccrh`, `rh850/g4mh-fxu-ccrh`

### Offline Host Workspace & Target Crates (`Cargo.toml`, 20 directories under `crates/`)

RustAuto maintains **16 offline host workspace crates** (zero external crate dependencies) and **4 excluded target-only `#![no_std]` crates**:

- **Host Workspace Members (16)**:
  - `rustauto-targets`: Validates target spec invariants (`little`-endian, 32-bit pointers, `panic=abort` for `no_std`, `static` relocations, 32-bit atomics) and safety wrapper flags.
  - `rustauto-elf`: Builds, parses, and validates ELF32 headers, `PT_LOAD` program headers, GNU linker-script `MEMORY` regions, per-region VMA/LMA utilization, and DWARF v4/v5 debug sections (`.debug_info`, `.debug_abbrev`, `.debug_str`, `.debug_line_str`) with `0xffffffff` tombstone filtering for `EM_TRICORE` (`44`) and `EM_V800` (`36`).
  - `rustauto-capture`: Zero-dependency shared target-capture library providing TriCore/RH850 target profiles, QEMU GDB-RSP, remote GDB-RSP, winIDEA `isystem.connect` HIL capture, `RAPR` v1 self-describing header sizing, and lexical chunk reassembly.
  - `rustauto-abi-harness`: Executable oracle for **TriCore EABI** and **Renesas CC-RH ABI** argument/return assignment and C/Rust FFI test generation.
  - `rustauto-qemu-runner`: Executes generated TriCore ELF32 images in `qemu-system-tricore` (`tricore_testboard`, `-cpu tc37x`) and inspects live CPU/instruction traces.
  - `rustauto-stack-analyzer`: Static worst-case stack-usage, TriCore CSA frame depth, ISR preemption-priority nesting, and call-graph analyzer (`.stack_sizes` + disassembly fallback).
  - `rustauto-ffi-checker`: Zero-dependency static Freedom from Interference (FFI) call and data-access verifier for TriCore and RH850 ELF32 binaries (`ET_EXEC` and `ET_REL`) with AUTOSAR partition classification, JSON policy manifests, and text/JSON/CSV/SARIF 2.1.0 reports.
  - `rustauto-profile`: Safe `#![no_std]` LLVM Raw Profile v10 buffer/chunked streaming library for ISO 26262-6 MC/DC coverage and `#![no_std]` fixed-size execution-time span ring buffer (`timing`).
  - `rustauto-bmhd`: Zero-dependency `#![no_std]` compile-time AURIX TC3xx/TC4xx UCB Boot Mode Header (BMHD) generator with IEEE 802.3 CRC-32 and inverted CRC-32 confirmation.
  - `rustauto-image`: Zero-dependency ECU flash image library and CLI emitting deterministic Intel HEX (I32HEX), Motorola S-Record (S19/S28/S37), and raw binary (`.bin`) with Flash gap fill, post-link CRC-32 patching, and optional ASAP2 (`.a2l`) calibration synchronization.
  - `rustauto-size`: Zero-dependency per-region Flash and RAM utilization reporter and CI budget-gating CLI (`--script`, `--profile`, `--sections`, `--max-usage`, `--budget`, `--json`, `--csv`).
  - `rustauto-prof`: Zero-dependency offline execution-time profiler, WCET analyzer, Chrome Trace Event JSON exporter, folded flamegraph generator, and CI `--budget` gate CLI.
  - `rustauto-a2l`: Zero-dependency ASAP2 (`.a2l`) calibration synchronizer and CI drift checker resolving `MEASUREMENT`, `CHARACTERISTIC`, and `AXIS_PTS` addresses and types from ELF32 DWARF v4/v5 and `.symtab` while preserving comments and `IF_DATA` XCP blocks.
  - `cargo-rustauto-cov`: Zero-dependency Cargo subcommand for MC/DC instrumentation, profile merging, and threshold gating.
  - `cargo-rustauto-new`: Zero-dependency Cargo subcommand for offline project scaffolding (`nostd`, `std`, `c-ffi`, `cmake-cpp`) across all 10 TriCore and RH850 targets with QEMU, silicon, and RAM-HIL board modes.
  - `rustauto-cc`: Host build-script crate for RustAuto toolchain discovery, target-to-CPU/ABI mapping (all 6 target JSONs including CC-RH), C/C++ compilation + `llvm-ar rcsD` archiving, and `bindgen` FFI configuration.
- **Excluded Target Crates (4)**:
  - `rustauto-atomic64`: Multi-core-safe `#![no_std]` 64-bit software atomics (`__atomic_*_8` shim).
  - `rustauto-tricore`: `#![no_std]` TriCore HAL (CSFR, IRQs, cache, HV, DSP).
  - `rustauto-rh850`: `#![no_std]` RH850 HAL (sysregs, IRQs, cache, HV, FXU, PMU).
  - `rustauto-profiler-builtins`: Bare-metal `profiler_builtins` sysroot crate backing `-C instrument-coverage=mcdc`.
- **Modular Build & Verification Drivers (`Makefile` + `mk/*.mk`, 6 modules)**:
  - `mk/common.mk` (shared variables, target lists, macros), `mk/build.mk` (LLVM, stage-1 `rustc`, sysroot, C runtime, toolchain staging), `mk/test-rust.mk` (Rust codegen, ABI, FPU, optimization, safety, validation, `std`, ISA tests), `mk/test-c.mk` (lit, Clang, C/C++17 differential torture, LTO, fuzzing), `mk/hil.mk` (RAM-only TC4D9XP & RH850/U2B24E HIL builds and runners), and `mk/packaging.mk` (Cargo demos, vendor parity/MC/DC/stack checks, reproducible release tarballs).
  - `scripts/c-differential-qemu.py` & `scripts/c-fuzz-qemu.py`: Parallel differential C11/C++17 torture harness (28 tests × `-O0`/`-O2`/`-Oz` + `tc49x`/`fxu`) and deterministic UB-free C11 fuzzer (100+ programs × `-O2`/`-Oz`) verified bit-exact against host `cc`.
