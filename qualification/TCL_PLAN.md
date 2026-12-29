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
     - ABI & FFI boundary conformance against board-vendor C compilers (**Infineon AURIX GCC 11.3.1** live 3-way TC4D9XP `10/10 PASS`, **Renesas CC-RH V2.08.00** 6/6 compat + 4/4 opt-in `-mabi=ccrh` parity + direct `lld` `R_V850_PC9` (`100`) linking — see `qualification/ABI_INTEROP.md`) via `scripts/test-vendor-abi.py` and `rustauto-abi-harness`.
     - All supported optimization levels (`-O0`, `-O2`, `-Oz`), 10 Rust targets (6 `#![no_std]`: 4 `*-unknown-none-eabi` + 2 `rh850-*-unknown-none-ccrh`, plus 4 `std` `*-unknown-rustauto-eabi`), and 8 C11/C++17 multilib profiles (`tricore/tc162`, `tricore/tc18`, `rh850/g3m`, `rh850/g4mh`, `rh850/g4mh-fxu`, `rh850/g3m-ccrh`, `rh850/g4mh-ccrh`, `rh850/g4mh-fxu-ccrh`).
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
- **TriCore**: `qemu-system-tricore` (`tc27x`, `tc37x`) in CI + live physical **AURIX TC4D9XP** TriBoard (`TC1.8`, `CPU_ID = 0x00c0c031`) verified with **TASKING/iSYSTEM `iC7mini-198684` + `winIDEA 9.21.389+`** (base `12/12`, ext/CoreMark, `+hv` `15/15`, DWARF/CSA 6-frame call stack, C++17 `8/8`, dual-core `CPU0+CPU1` SMP `12/12`, and Rust `std` + `panic=unwind` `10/10` — strictly RAM-only).
- **RH850**: Host ELF/DWARF/CFI/dry-run verified (`build-u2b24e-hil{,-ext,-hv,-c,-std}`); Renesas RH850 ISS + physical RH850/U2B24E / F1KM board verification with **Renesas CS+ / e² studio / E2 Emulator / `winIDEA`** awaits debug probe availability (`KB-001`, `KB-006`).
