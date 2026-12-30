# RustAuto v0.4.0 Consolidated ISO 26262-8 Qualification Report

**Document Status**: Consolidated Pre-Freeze Qualification Evidence (`v0.4.0`, TCL3 Draft)
**Standard**: ISO 26262-8 Clause 11 (Confidence in the use of software tools)
**Tool Classification**: **TI2 / TD3 → TCL3** (see [TCL_PLAN.md](TCL_PLAN.md))

---

## 1. Pinned Toolchain Baseline

- **Rust Frontend**: `rustc 1.101.0` (`patches/rust-1.101-rustauto.patch`)
- **LLVM / LLD / Clang Backend**: `llvmorg-22.1.8` (`patches/llvm-22-rustauto.patch`, out-of-tree `llvm-targets/TriCore`, `llvm-targets/RH850`)
- **Host Workspace**: Zero third-party crate dependencies (`Cargo.toml`)
- **Supported Rust Targets (10)**:
  - `#![no_std]` + `panic=abort` (6):
    - `tricore-tc162-unknown-none-eabi` (`tc37x`, `e_flags = 0x100000`, `core`/`alloc`/`compiler_builtins`)
    - `tricore-tc18-unknown-none-eabi` (`tc49x`, `e_flags = 0x80000`, `core`/`alloc`/`compiler_builtins`)
    - `rh850-g3m-unknown-none-eabi` (`rh850g3m`, `e_flags = 0x101501`, `core`/`alloc`/`compiler_builtins`)
    - `rh850-g4mh-unknown-none-eabi` (`rh850g4mh`, `e_flags = 0x301501`, `core`/`alloc`/`compiler_builtins`)
    - `rh850-g3m-unknown-none-ccrh` (`rh850g3m`, `e_flags = 0x101501`, opt-in native CC-RH ABI, `core`/`alloc`/`compiler_builtins`)
    - `rh850-g4mh-unknown-none-ccrh` (`rh850g4mh`, `e_flags = 0x301501`, opt-in native CC-RH ABI, `core`/`alloc`/`compiler_builtins`)
  - Target `std` + `panic=unwind` (`target_os = "rustauto"`, self-contained, 4):
    - `tricore-tc162-unknown-rustauto-eabi` (`tc37x`, `e_flags = 0x100000`)
    - `tricore-tc18-unknown-rustauto-eabi` (`tc49x`, `e_flags = 0x80000`)
    - `rh850-g3m-unknown-rustauto-eabi` (`rh850g3m`, `e_flags = 0x101501`)
    - `rh850-g4mh-unknown-rustauto-eabi` (`rh850g4mh`, `e_flags = 0x301501`)
- **Standalone C11 / C++17 Multilib Profiles (8, `lib/clang-runtimes/multilib.yaml`)**:
  - `tricore/tc162` (`tc27x`, `tc37x`, `tc39x`, `0x100000`)
  - `tricore/tc18` (`tc49x`, `tc4dx`, `0x80000`, IEEE 754-2019 `f64` DFPU + `+hv`)
  - `rh850/g3m` (`rh850g3m`, `rh850g3kh`, `0x101501`, ELF-EABI)
  - `rh850/g4mh` (`rh850g4mh`, `0x301501`, ELF-EABI)
  - `rh850/g4mh-fxu` (`rh850g4mh-fxu`, `0x301505`, 128-bit FXU FP-SIMD, ELF-EABI)
  - `rh850/g3m-ccrh` (`rh850g3m`, `rh850g3kh`, `0x101501`, native CC-RH ABI `-mabi=ccrh`)
  - `rh850/g4mh-ccrh` (`rh850g4mh`, `0x301501`, native CC-RH ABI `-mabi=ccrh`)
  - `rh850/g4mh-fxu-ccrh` (`rh850g4mh-fxu`, `0x301505`, 128-bit FXU FP-SIMD, native CC-RH ABI `-mabi=ccrh`)

---

## 2. Requirements Traceability Summary

All **43/43** requirements tracked in [TRACEABILITY_MATRIX.md](TRACEABILITY_MATRIX.md) have automated verification gates and recorded pass evidence:

- **ISA, ABI, FPU, IRQ, Link, DWARF, Optimization & Safety (16)**: `REQ-ISA-01`, `REQ-ISA-02`, `REQ-ABI-01`, `REQ-ABI-02`, `REQ-FPU-01`, `REQ-FPU-02`, `REQ-IRQ-01`, `REQ-SYS-01`, `REQ-LINK-01`, `REQ-DBG-01`, `REQ-OPT-01`, `REQ-SAFE-01`, `REQ-ATOM-01`, `REQ-VAL-01`, `REQ-REL-01`, `REQ-ISA-03`.
- **Turnkey Tooling & Standalone C11/C++17 (6)**: `REQ-TOOL-01`, `REQ-CLANG-01`, `REQ-CLANG-02`, `REQ-CLANG-03`, `REQ-CLANG-04`, `REQ-CLANG-05`.
- **TC4D9XP Silicon, C++17 EH, SMP, RH850/TriCore CFI, Target `std`, Vendor Parity, iLLD Interop, MC/DC, Stack Analyzer, FLS, Clause 12, Compiletest, Core/Alloc, ABI Torture, Rust Fuzz & QKit (21)**: `REQ-TC-SDA`, `REQ-CXX-EH`, `REQ-SMP-01`, `REQ-RH850-CFI`, `REQ-TRICORE-CFI`, `REQ-STD-01`, `REQ-U2B-STD`, `REQ-STD-CPP`, `REQ-VEND-ABI`, `REQ-OPT-02`, `REQ-ILLD-01`, `REQ-MCDC-01`, `REQ-STACK-01`, `REQ-QUAL-01`, `REQ-QUAL-02`, `REQ-QUAL-03`, `REQ-QUAL-04`, `REQ-QUAL-05`, `REQ-QUAL-06`, `REQ-QUAL-07`, `REQ-LIB-01`.

> **Qualification Scope Notice**: TriCore (`TC1.6.2` on QEMU `tc37x` and `TC1.8` on live **AURIX TC4D9XP** silicon) is fully executed and verified. **RH850** (`G4MH` / `G4MH2`) is now **live-emulated on QEMU `rh850-u2b` (`g4mh2`)** across differential suites, while physical silicon sign-off remains pending RH850 debug probe hardware (`KB-001`, `KB-006`). **No target silicon qualification is claimed for RH850 in `v0.4.0`.**

---

## 3. Live AURIX TC4D9XP Silicon Verification (RAM-Only HIL)

Hardware: **Infineon AURIX TriBoard TC4X9 (`TC4D9XP`, `CPU_ID = 0x00c0c031`)** via **TASKING/iSYSTEM `iC7mini-198684`** + **`winIDEA 9.21.389-245857`**. Strictly RAM-only `PT_LOAD` execution (`PSPR0` / `DSPR0`); zero PFLASH writes.

| # | Suite | Runner | Verdict | Key Verified Metrics |
| :---: | :--- | :--- | :---: | :--- |
| 1 | Base HIL | `scripts/hil-tc4d9.py` | **12/12 PASS** | `fnv1a`, `mul.u`, `div64`/`rem64`, `f32`/`f64` DFPU, DSP, `fib(10)=55`, live `CPU_ID`/`CORE_ID` |
| 2 | Extended HIL | `scripts/hil-tc4d9-ext.py` | **PASS** | `u32`/`u16`/`u8` atomics (`67`/`40`/`57`), RAM `BTV` `syscall 3`, IEEE 754 edges (`ADD.F` FTZ vs `ADD.DF` subnormals), `ftohp`/`hptof`, `.sdata` `[a0]`, 24B `sret` |
| 3 | CoreMark-Style (`CCNT`) | `scripts/hil-tc4d9-ext.py` | **PASS** | `-O2`: `33,423 cyc` / `8,870 B` · `-Oz`: `143,549 cyc` / `6,136 B` (**-30.8%** size), `CRC=0xfa97c4c4` |
| 4 | Virtualization (`+hv`) | `scripts/hil-tc4d9-hv.py` | **15/15 PASS** | `VCON0`/`VCON1`/`VCON2`/`BHV`, 64-bit `mtdcr`/`mfdcr` L2 MPU, `VM0` → `rfh` → `VM1` → `hvcall 7`/`42` |
| 5 | DWARF & CSA Unwinding | `scripts/hil-tc4d9-dwarf.py` | **PASS** | Symbols-only `winIDEA`, `fib` BP (`D4=[10,9,8,7]`), 5-deep `PCXI` CSA chain & 6-frame call stack |
| 6 | C++17 Runtime HIL | `scripts/hil-tc4d9-c.py` | **8/8 PASS** | `A0`/`A1` SDA, RTTI `0xcafe`, `.eh_frame` + CSA EH `0xe43b` (40× >32-CSA), `setjmp`, DFPU `483`, `errno` `17` |
| 7 | Dual-Core SMP HIL | `scripts/hil-tc4d9-smp.py` | **12/12 PASS** | `CPU0+CPU1`: `swap.w` lock `4000`, `errno` `101`/`202`, heap `64`/`64`, EH `210`/`2100`, `atomic64` `0x2_0000_07b0` |
| 8 | Rust `std` & `panic=unwind` | `scripts/hil-tc4d9-std.py` | **10/10 PASS** | Collections `1489`, 64B `alloc`, `Mutex`/`RwLock`/`OnceLock`/`TLS` `176`, `println!`, LIFO `Drop` `0x321`, `resume_unwind` `99`, 40× CSA `20`, `f64` `63` (TC1.8 `PCXI.UL` bit-20 fix) |
| 9 | Dual-Core `std` SMP HIL | `scripts/hil-tc4d9-std-smp.py` | **12/12 PASS** | `CPU0+CPU1`: `Mutex` `4000`, `RwLock` `2000`, `OnceLock` `0x777`, `TLS` `101`/`202`, heap `64`/`64`, `catch_unwind` `210`/`2100` (`DIV`/`DIV.U` `1H` fix) |
| 10 | Vendor Baseline Benchmarks | `scripts/bench-vendor.py` | **PASS** | vs **AURIX GCC 11.3.1 `-O2`** (`645,743 cyc`, `970 B`): Clang `-O2` **`397,600 cyc` (-38.4%, 1.62×, `1,462 B`)**, `rustc -O2` **`408,747 cyc` (-36.7%, 1.58×, `1,722 B`)**, Clang `-Oz` **`557,402 cyc` (-13.7%, `1,042 B`)**, `rustc -Oz` **`564,253 cyc` (-12.6%, `1,518 B`)**; 4/4 bit-exact checksums ([BENCHMARKS.md](BENCHMARKS.md)) |
| 11 | 3-Way Vendor ABI Interop | `scripts/test-vendor-abi.py` | **10/10 PASS** | **AURIX GCC 11.3.1** + RustAuto Clang + `rustc` linked via `tricore-elf-ld --mcpu=tc18` (`magic=0xab104d90`, `pass_mask=0x3ff`, [ABI_INTEROP.md](ABI_INTEROP.md)) |
| 12 | iLLD / TASKING Interop | `scripts/test-illd-interop.py` | **10/10 PASS** | `IfxCpu_IntrinsicsRustAuto.h` (expanded types/intrinsics), `illd_driver_sim.c`, `A0`/`A1`/`A8`/`A9`, bidirectional `aurixgcc` ↔ `ld.lld` (Step 5a/5b, `KB-008`), `magic=0x111d4d90`, `mask=0x3ff`, `aurix-tc4dx-illd.ld`, `lsl-to-ld.py` v2 (`include`, `derivative`, multi-core `csaN`/`ustackN`/`istackN`, `__clear_table`/`__copy_table`, PFLASH uncached alias) |
| 13 | ISO 26262-6 MC/DC Coverage | `cargo-rustauto-cov` / `scripts/test-mcdc.py` | **100.00% PASS** | Native LLVM 22 MC/DC instrumentation in `rustc` via stabilized `-C instrument-coverage=mcdc` (`CoverageLevel::MCDC`, `llvm.instrprof.mcdc.*`, `__llvm_prf_bits`, zero `-Z` flags), safe `#![no_std]` `rustauto-profile` (bounds-checked, chunked streaming, IRQ+SMP-synchronized Raw Profile v10), live TC4D9XP C11 (`100.00%`), QEMU `tc37x` C11 (`100.00%`/`66.67%`/`0.00%`) & Cargo Rust `#![no_std]` under default `--min-mcdc 100.0` (`100.00%` 4-vector pass, `66.67%` 3-vector fail, `0.00%` complement-only fail), TC1.8 & RH850 G4MH Cargo ELF builds (`__llvm_prf_bits = 1 B`); limits: `max_conditions = 32,767`, `MAX_MCDC_TEST_VECTORS = 4,096` (`512 B`/decision) |

---

## 4. Host & QEMU `tc37x` Automated Verification Summary

| Gate | Command | Result |
| :--- | :--- | :--- |
| TableGen & Host Workspace | `make verify-tblgen`, `cargo test --workspace` | **PASS** (`TriCore.td`/`RH850.td`, workspace tests incl. `rustauto-stack-analyzer`, `rustauto-profile`, `cargo-rustauto-cov`, `rustauto-qemu-runner`) |
| Turnkey Cargo MC/DC Workflow | `cargo-rustauto-cov`, `make test-mcdc` | **PASS** (native LLVM 22 `rustc` `-C instrument-coverage=mcdc` emitting MC/DC decision records & `__llvm_prf_bits`, safe `#![no_std]` `rustauto-profile` bounds/streaming/SMP tests, QEMU `tc37x` default `--min-mcdc 100.0` 4-vector `100.00%` PASS, 3-vector `66.67%` fail & complement-only `0.00%` fail, TC1.8/RH850 G4MH ELF builds with non-empty `__llvm_prf_bits`, JSON/audit-bundle export) |
| Upstream Patch Hygiene | `make check-patches` | **PASS** (`llvm-22-rustauto.patch`, `rust-1.101-rustauto.patch`) |
| `llvm-lit` Regression Suite | `make test-lit` | **85/85 PASS** (incl. `MC/TriCore/illd-isa.s`, `MC/TriCore/bol-offset-range.s`, `CodeGen/TriCore/i64-stack-args.ll`, `CodeGen/{TriCore,RH850}/oz-phi-binop-fold.ll`, `MC/RH850/loop-reloc.s`, `CodeGen/RH850/isr-large-frame.ll`, `CodeGen/RH850/dynamic-alloca-align.ll`, `CodeGen/{TriCore,RH850}/density-v2.ll`, `abi-sda-relax.ll` aligned `0x05`, `large-frame-subword.ll`, `loop-opt-density.ll`) |
| Static Stack & Call-Graph Analyzer | `make test-stack-analyzer` | **PASS** (`rustauto-stack-analyzer`: disassembly prologue fallback, ISR preemption-priority nesting + TriCore CSA accounting, multi-core `cores`/`isr_cores` & per-ISR `core`/`cores` budgets, bounded recursion (`recursion_bounds`), JSON `--config`/`--isr`/`stack_overrides`; TriCore `152 B` / `6` CSA, RH850 `160 B`, negative budget & strict checks) |
| TriCore ISA & AsmParser Parity | `make test-tricore-isa` | **PASS** (TC1.6.2/TC1.8 encodings, `addsc.a`, RC `sh`/`sha`/`and`/`or`/`xor`, BRC `jeq`..`jge.u`, `LOOP16`/`J16`/post-inc/SP-rel/`mov d15` + out-of-range rejection) |
| C11/C++17 Differential Torture | `make test-c-diff` | **84/84 PASS** (28 tests × `-O0`/`-O2`/`-Oz` on QEMU `tc37x` + `tc49x`/`fxu` ELF+DWARF) |
| Deterministic C11 Fuzzer | `make test-c-fuzz` | **100/100 PASS** (UB-free C11 × `-O2`/`-Oz` bit-exact on QEMU `tc37x` + RH850 ELF) |
| Full / Thin / Cross-Lang LTO | `make test-lto` | **PASS** (C11, C++17, Rust+C `-C linker-plugin-lto`) |
| CMake & Cargo Demos | `make test-cmake-example test-cargo-example test-cargo-std-example test-cargo-c-ffi` | **PASS** (QEMU `tc37x` + multi-target ELF/DWARF) |
| Target `std` & C++17 Interop | `make test-std test-std-cpp-interop` | **PASS** (QEMU `tc37x` `d2=85`/`66`/`91`, all 4 `*-unknown-rustauto-eabi` ELF/DWARF clean) |
| Reproducible Packaging | `make package-release package-toolchain` | **PASS** (`cmp -s` bit-identical archive, `MANIFEST.sha256` verified) |
| FLS Compiler Validation & Clause 12 Audit | `make test-fls-validation test-clause12-audit` | **PASS** (differential host vs. QEMU `tc37x` across `-O0`/`-O2`/`-Oz`, TC1.8 DFPU/ELF, `panic=abort` traps, stack canary trip, `compiler_builtins` boundary & symbol audit) |
| Negative Qualification & Customer QKit | `make test-qual-negative test-qkit` | **PASS** (38+ fail-closed negative/adversarial checks incl. response files, duplicate flags, 5-cond MC/DC, truncated raw profile; QKit `TQR.json`/`TQR.md` & traceability cross-check) |
| `rustc` Compiletest Suite | `make test-compiletest` | **PASS** (`ui` pass/fail diagnostics, `codegen-llvm` & `assembly-llvm` `FileCheck`, QEMU `tc37x` `run-pass`; optional upstream `x.py` bridge via `make test-compiletest-upstream`) |
| Deterministic Rust Fuzzer & Rustlantis Adapter | `make test-rust-fuzz` | **PASS** (UB-free `#![no_std]` Rust × `-O0`/`-O2`/`-Oz` bit-exact on QEMU `tc37x` + TC1.8/RH850 ELF+DWARF; optional external Rustlantis adapter via `make test-rustlantis RUSTLANTIS_BIN=...`) |
| Custom `#![no_std]` Harness & `core`/`alloc` Suite | `make test-core-alloc` | **PASS** (24/24 `core`+`alloc` `#[test_case]` tests × `-O0`/`-O2`/`-Oz` + fail-closed negative test on QEMU `tc37x`, zero-leak `FreeListAlloc`, TC1.8/RH850 ELF+DWARF) |
| Bidirectional ABI & C-Interop Torture | `make test-abi-torture` | **PASS** (`S1..S32`, packed/aligned, ptr/int mixes, bank exhaustion/spills, `i64` backfill, unions/enums, callbacks, `varargs`+`va_copy`, nested `sret` across matched & cross-opt pairings on QEMU `tc37x` + TC1.8/RH850 EABI/CC-RH ELF+DWARF) |

---

## 5. RH850 Status & Open Hardware Blockers

- **Host-Verified Components**:
  - Full `G3M`/`G3KH`/`G4MH`/`G4MH-FXU` ISA encodings, `BranchRelaxation`, 8-byte `RH850LongThunk`, `gp` SDA, `r29` FP, `EF_RH850_*` ELF flags, and `prepare`/`dispose` DWARF CFI directives (`tests/lit/CodeGen/RH850/cfi-prologue.ll`).
  - RAM-only U2B24E HIL ELFs (`base`, `ext`, `hv`, `c`, `std`) build cleanly with DWARF verification and `dry-run` runner validation.
  - **Renesas CC-RH V2.08.00** baseline comparisons:
    - Code size ([BENCHMARKS.md](BENCHMARKS.md)): RustAuto Clang `-O2` **`1,218 B` (-16.2%** vs CC-RH `-Ospeed` `1,454 B`), Clang `-Oz` **`938 B` (-35.5%** vs `-Ospeed`), `rustc -O2` `1,496 B` (+2.9%), `rustc -Oz` **`1,380 B` (-5.1%** vs `-Ospeed`).
    - ABI matrix ([ABI_INTEROP.md](ABI_INTEROP.md)): **6/6** compatible subset checks PASS + **4/4** opt-in native CC-RH ABI (`-mabi=ccrh` / `rh850-*-unknown-none-ccrh`) parity checks PASS (leading `_`, unaligned `r7:r8`, hidden `r6` `sret` for `<=8B` structs, varargs `r7..r9` save area) + **PASS** direct `lld` linking of Renesas CC-RH `.obj` files (`R_V850_PC9` / relocation `100` and `R_V850_PC16U` / relocation `95`; default ELF-EABI targets remain preserved unchanged).
- **Open Qualification Blockers**:
  - **`KB-001`**: No physical RH850/U2B24E or ISS silicon execution yet (awaiting Renesas E2 / E2 Lite, J-Link, or `iC7mini` 14-pin LPD4 adapter).
  - **`KB-003` (RH850 HW portion)**: Hardware cycle counts (`TSCOUNTL`/`TSCOUNTH`) remain pending probe availability.
  - **`KB-006` (RH850 HW portion)**: Interactive `prepare`/`dispose` unwinding in Renesas CS+ / e² studio / E2 Emulator awaits probe availability.

---

## 6. Companion Qualification Artifacts

| Document | Purpose |
| :--- | :--- |
| [TCL_PLAN.md](TCL_PLAN.md) | ISO 26262-8 Clause 11 TI2/TD3/TCL3 qualification strategy & verification matrix |
| [TOOL_CLASSIFICATION.md](TOOL_CLASSIFICATION.md) | v1 qualified scope freeze, per-binary TIA/TCL matrix, Clause 12 library boundary & I3 checklist |
| [SAFETY_MANUAL.md](SAFETY_MANUAL.md) | Mandatory safety flags, FPU/ABI contracts, C/Rust interop rules & limitations |
| [KNOWN_BUGS.md](KNOWN_BUGS.md) | Errata, resolved defects, upstream errata triage & open hardware-pending blockers (`KB-001`–`KB-009`) |
| [TRACEABILITY_MATRIX.md](TRACEABILITY_MATRIX.md) | Full 43-requirement traceability mapping to code and automated gates |
| [traceability.json](traceability.json) | Machine-readable bidirectional traceability (`FLS` ↔ `REQ-*` ↔ tests ↔ gates) |
| [UPSTREAM_ERRATA.md](UPSTREAM_ERRATA.md) | Baseline `rustc 1.101.0` / `llvmorg-22.1.8` errata triage ledger ([upstream_errata.json](upstream_errata.json)) |
| [BENCHMARKS.md](BENCHMARKS.md) | Live TC4D9XP vs AURIX GCC 11.3.1 & RH850 G4MH size vs Renesas CC-RH V2.08.00 |
| [ABI_INTEROP.md](ABI_INTEROP.md) | 3-way TC4D9XP vendor ABI interop & CC-RH V2.08.00 compatibility/divergence matrix |
