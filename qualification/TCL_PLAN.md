# ISO 26262-8 Clause 11 Tool Qualification Plan (TCL3)

This document outlines the qualification strategy for **RustAuto** when used to build commercial safety-critical automotive software (up to ASIL D) for **Infineon TriCore** and **Renesas RH850**.

## 1. Tool Classification

Under ISO 26262-8 Clause 11.4.2:
- **Tool Impact (TI)**: **TI2** — A malfunctioning compiler can silently introduce erroneous machine code into the target binary.
- **Tool Error Detection (TD)**: **TD3** — Downstream unit/integration testing and static analysis cannot be relied upon alone to detect subtle optimizer, ABI, or codegen defects across all paths.
- **Resulting Tool Confidence Level**: **TCL3** (highest rigor; requires formal tool validation and/or increased confidence from use).

## 2. Qualification Strategy (Two-Pronged)

1. **Tool Validation (Primary Method)**:
   - Execute an automated **Compiler Validation Suite** covering:
     - Rust core language semantics (`core`, pattern matching, ownership/borrowing drops, panics-as-aborts, arithmetic overflow behavior, FPU/soft-float, atomics, `volatile` MMIO).
     - ABI & FFI boundary conformance against board-vendor C compilers (**TASKING / ADS** for TriCore, **CC-RH / CS+** for RH850) via `rustauto-abi-harness`.
     - All supported optimization levels (`-O0`, `-O2`, `-Oz`) and target profiles (`tc162`, `tc18`, `g3m`, `g4mh`).
     - Linker & ELF relocation integrity (`rustauto-elf` + `rust-lld` + vendor linkers).
2. **Mitigation & Safety Manual**:
   - Pin an LTS `rustc` + LLVM 22 release branch (no tracking moving upstream nightly in qualified builds).
   - Document mandatory compiler flags (e.g., `panic=abort`, overflow checks policy, reproducible build flags), unsupported/restricted features (e.g., inline `asm!` audit requirements, LTO constraints if any), and known compiler errata with workarounds.

## 3. Deterministic & Reproducible Builds

Qualified commercial builds must satisfy:
- **Bit-identical ELF/object output** across clean rebuilds and distinct build hosts (`SOURCE_DATE_EPOCH`, `--remap-path-prefix`, deterministic LLVM MC section/symbol ordering).
- Automated SHA-256 comparison gate in CI for every release artifact.

## 4. Board-Vendor Debugger & Hardware Verification Matrix

Every release candidate must pass on-target execution and debugger inspection on:
- **TriCore**: `qemu-system-tricore` (`tc27x`, `tc37x`) in CI + physical AURIX TC3xx/TC4xx TriBoard verified with **Infineon ADS / UDE / TRACE32** (checking DWARF backtraces across CSA boundaries, watch variables, and breakpoints).
- **RH850**: Renesas RH850 ISS + physical RH850/U2x / F1KM board verified with **Renesas CS+ / e² studio / E2 Emulator / TRACE32** (checking `r0`–`r31` DWARF mapping, `prepare`/`dispose` unwinding, and ISR behavior).
