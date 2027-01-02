<div align="center">

# RustAuto

**Bare-metal Rust (`rustc`), C11 (`clang`), & C++17 (`clang++`) compiler toolchain for Infineon AURIX TriCore & Renesas RH850**

[![CI](https://github.com/sungdomo/RustAuto/actions/workflows/rustauto-ci.yml/badge.svg)](https://github.com/sungdomo/RustAuto/actions/workflows/rustauto-ci.yml)
![rustc 1.101.0](https://img.shields.io/badge/rustc-1.101.0-orange?logo=rust)
![LLVM 22.1.8](https://img.shields.io/badge/LLVM-22.1.8-262D3A?logo=llvm)
![Targets](https://img.shields.io/badge/Targets-TriCore%20%7C%20RH850-0A66C2)
![Safety](https://img.shields.io/badge/no__std-ISO%2026262--8-2EA043)

[Overview](#overview) · [Targets](#supported-targets) · [Verification](#verification--silicon-status) · [Quickstart](#quickstart) · [Layout](#repository-layout) · [Docs](#documentation--qualification)

</div>

---

## Overview

**RustAuto** pairs `rustc 1.101.0` with out-of-tree **LLVM 22 (`llvmorg-22.1.8`)** target backends—including MC direct ELF32/DWARF emission, assemblers, LLD target support, and native `llvm-objdump` disassemblers—for `no_std` safety-critical automotive firmware.

- **Two Automotive Families, Six `#![no_std]` Targets (Ten Total)**: Infineon **AURIX TriCore** (`TC1.6.2`, `TC1.8`) and Renesas **RH850** (`G3M`/`G3KH`, `G4MH` in default ELF-EABI and opt-in native CC-RH `-mabi=ccrh` modes), plus four companion `std` targets.
- **Commercial Compiler & Linker Parity**: Full EABI lowering (`byval` aggregates, large `sret`, stack-only varargs, dynamic `alloca` with FP), Small Data Area (`.sdata`/`.sbss`), `BranchRelaxation`, architecture ELF `e_flags`, and LLD long-branch thunks (`TriCoreLongThunk` / `RH850LongThunk`).
- **Hardware-Native Execution**: Hardware FPU (`f32`/`f64`), DSP / 128-bit FXU FP-SIMD, hardware atomics (`cmpswap.w`/`swap.w` & `ldl`/`stc` LL/SC), virtualization (`+hv`), and hardware ISR ABIs (`svlcx`/`rslcx`/`rfe`, `eiret`/`feret`/`resbank`).
- **Vendor Toolchain Interoperability**: Compatible with **AURIX Development Studio / TASKING / winIDEA** and **Renesas CS+ / e² studio / CC-RH**.
- **Safety & Offline Rigor**: `#![no_std]` with `panic=abort` (`*-unknown-none-eabi`) for ASIL D firmware, plus optional full target `std` + Rust `panic=unwind` (`*-unknown-rustauto-eabi`, `KB-005`), zero external crate dependencies in the host workspace, reproducible release archives, and ISO 26262-8 Clause 11 qualification artifacts.

```mermaid
flowchart LR
  RS["Rust no_std Source"] --> RUSTC["rustc 1.101.0 (stage1)"]
  CC["C11 / C++17 Source"] --> CLANG["clang / clang++ 22 (multilib.yaml)"]
  RUSTC --> LLVM["LLVM 22 (TriCore / RH850)"]
  CLANG --> LLVM
  LLVM --> LLD["lld / rust-lld (ELF32 + LTO + Thunks)"]
  LLD --> ELF["ELF32 + DWARF"]
  ELF --> OBJDUMP["llvm-objdump / dwarfdump"]
  ELF --> QEMU["QEMU tc37x (TC1.6.2)"]
  ELF --> HIL["RAM-Only HIL (TC4D9XP / U2B24E)"]
```

## Supported Targets

| Target Triple | Family | Default CPU | ELF `e_flags` | Key ISA & ABI Features |
| :--- | :--- | :---: | :---: | :--- |
| `tricore-tc162-unknown-none-eabi` | TriCore 1.6.2 (TC2xx / TC3xx) | `tc37x` | `0x100000` | Single-precision FPU (`+fpu`), CSA / ISR ABI, packed/fractional DSP, `-Oz` 16-bit codegen, `A0` SDA, QEMU `tc37x` |
| `tricore-tc18-unknown-none-eabi` | TriCore 1.8 (TC4xx) | `tc49x` | `0x80000` | IEEE 754-2019 `f32`/`f64` DFPU (`+fpu`, `+dfpu`), `f16` conversions, native 64-bit `div64`/`rem64`/`msub`, `+hv`, `A0` SDA |
| `rh850-g3m-unknown-none-eabi` | RH850 G3M / G3KH (F1x / U2A) | `rh850g3m` | `0x101501` | FPU (`+fpu`), ELF-EABI (default), compressed 16-bit codegen, `gp` SDA, `r29` FP, hardware ISR ABI |
| `rh850-g4mh-unknown-none-eabi` | RH850 G4MH (U2x) | `rh850g4mh` | `0x301501` (`0x301505` FXU) | `f32`/`f64` FPU, ELF-EABI (default), 128-bit FXU FP-SIMD (`+simd`), virtualization (`+hv`), `CALLT`/`CTRET`, `gp` SDA, ISR ABI |
| `rh850-g3m-unknown-none-ccrh` | RH850 G3M / G3KH (F1x / U2A) | `rh850g3m` | `0x101501` | FPU (`+fpu`), opt-in native Renesas CC-RH ABI (`-mabi=ccrh`: leading `_`, `r7:r8`, `r6` `sret`, `r7..r9` varargs), direct `lld` CC-RH linking |
| `rh850-g4mh-unknown-none-ccrh` | RH850 G4MH (U2x) | `rh850g4mh` | `0x301501` (`0x301505` FXU) | `f32`/`f64` FPU, opt-in native Renesas CC-RH ABI (`-mabi=ccrh`), 128-bit FXU FP-SIMD (`+simd`), virtualization (`+hv`), direct `lld` CC-RH linking |

All six `#![no_std]` Rust targets (four `*-unknown-none-eabi` plus two opt-in CC-RH `rh850-*-unknown-none-ccrh` targets) ship `core`, `alloc`, `compiler_builtins`, `profiler_builtins`, software 64-bit atomics (`rustauto-atomic64`), target HAL crates, direct ELF32/DWARF linking via `rust-lld` (including direct linking of Renesas CC-RH `R_V850_PC9` / `100` and `R_V850_PC16U` / `95` relocations), and native `llvm-objdump` disassembly. Four companion `*-unknown-rustauto-eabi` targets (`tricore-tc162-unknown-rustauto-eabi`, `tricore-tc18-unknown-rustauto-eabi`, `rh850-g3m-unknown-rustauto-eabi`, `rh850-g4mh-unknown-rustauto-eabi`; `target_os = "rustauto"`, `LinkSelfContainedDefault::True`, 10 Rust targets total) additionally ship full target `std`, `unwind`, `panic_unwind`, `panic_abort`, and self-contained `crt0.o`/`libc.a`/`libm.a`/`libunwind.a`/`default.ld` backed by the generic Itanium DWARF unwinder (`runtime/c/src/unwind_core.cpp`, with TC1.8 `PCXI.UL` bit 20 vs TC1.6.2 bit 22) — verified live on **AURIX TC4D9XP** silicon (`hil-tc4d9-std.py`, **10/10 PASS**), on QEMU `tc37x` (`std_unwind_test.rs`, `panic=unwind` & `-C panic=abort`, `d2=85 == host=85`, zero `-L` flags), and ELF/DWARF-verified on all 4 targets. The staged `rustc` toolchain also includes host `std` and `proc_macro` so Cargo `build.rs` scripts and procedural macros run natively.

### Standalone C11 / C++17 & Multilibs (`lib/clang-runtimes/multilib.yaml`)

Each multilib directory ships ISA-specific `libclang_rt.builtins.a` (76 upstream `compiler-rt` builtins), `crt0.o`, multi-core-safe `libc.a` (`swap.w`+`dsync` / `ldl.w`+`stc.w`+`syncm` spinlocks + weak `_rustauto_core_id()` per-core `errno`), `libm.a`, `libc++.a` (with Itanium RTTI, zero-cost `.eh_frame` C++17 exception unwinding, `__cxa_guard_*` spinlocks, and 21+ C++17 headers), `default.ld`, and target intrinsic/compatibility headers (`rustauto_tricore.h`, `IfxCpu_IntrinsicsRustAuto.h`, `rustauto_rh850.h`, `rustauto_ccrh.h`).

| Multilib Dir | Triple | Matched `-mcpu=` | ELF `e_flags` | Runtime Notes |
| :--- | :--- | :--- | :---: | :--- |
| `tricore/tc162` | `tricore-unknown-none-eabi` | `tc27x`, `tc37x` (default), `tc39x` | `0x100000` | Single-precision FPU, soft `f64`, 64-CSA `crt0`/`setjmp` |
| `tricore/tc18` | `tricore-unknown-none-eabi` | `tc49x`, `tc4dx` | `0x80000` | Hardware IEEE 754-2019 `f64` DFPU (`add.df`/`mul.df`) + `+hv` |
| `rh850/g3m` | `rh850-unknown-none-eabi` | `rh850g3m`, `rh850g3kh` | `0x101501` | G3M/G3KH-safe ELF-EABI runtime (zero G4MH-only instructions) |
| `rh850/g4mh` | `rh850-unknown-none-eabi` | `rh850g4mh` (default) | `0x301501` | G4MH `f32`/`f64` FPU + `+hv` (ELF-EABI) |
| `rh850/g4mh-fxu` | `rh850-unknown-none-eabi` | `rh850g4mh-fxu` | `0x301505` | G4MH + 128-bit FXU FP-SIMD (`+simd`, ELF-EABI) |
| `rh850/g3m-ccrh` | `rh850-unknown-none-ccrh` | `rh850g3m`, `rh850g3kh` | `0x101501` | G3M/G3KH native CC-RH ABI (`-mabi=ccrh` / `-DRUSTAUTO_ABI=ccrh`) |
| `rh850/g4mh-ccrh` | `rh850-unknown-none-ccrh` | `rh850g4mh` (default) | `0x301501` | G4MH `f32`/`f64` FPU + `+hv`, native CC-RH ABI (`-mabi=ccrh` / `-DRUSTAUTO_ABI=ccrh`) |
| `rh850/g4mh-fxu-ccrh` | `rh850-unknown-none-ccrh` | `rh850g4mh-fxu` | `0x301505` | G4MH + 128-bit FXU FP-SIMD (`+simd`), native CC-RH ABI (`-mabi=ccrh` / `-DRUSTAUTO_ABI=ccrh`) |

In CMake projects using `cmake/rh850-rustauto.cmake`, pass `-DRUSTAUTO_ABI=ccrh` (default: `eabi`) to select the native Renesas CC-RH ABI and isolated `*-ccrh` multilibs.

## Verification & Silicon Status

### Live AURIX TC4D9XP Silicon (`TC1.8`, RAM-Only HIL via `iC7mini` + `winIDEA`)

| Suite | Result | Measured Details |
| :--- | :---: | :--- |
| **Base HIL** (`hil-tc4d9.py`) | **12/12 PASS** | `fnv1a`, `mul.u`, 64-bit `div64`/`rem64`, `f32` (`1H`) & `f64` (`2H`) DFPU, DSP, nested `fib(10)=55`, live `CPU_ID`/`CORE_ID` |
| **Extended HIL** (`hil-tc4d9-ext.py`) | **PASS** | `u32`/`u16`/`u8` atomics (`67`/`40`/`57`), RAM `BTV` `syscall 3` trap, IEEE 754 edges & `ftohp`/`hptof`, `.sdata` `[a0]`, 24B `sret` |
| **CoreMark-Style (`CCNT` `0xFC04`)** | **PASS** | `-O2`: **`33,423 cycles`** / `8,870 B` · `-Oz`: **`143,549 cycles`** / `6,136 B` (**-30.8%** size), `CRC = 0xfa97c4c4` |
| **Virtualization (`+hv`, `hil-tc4d9-hv.py`)** | **15/15 PASS** | `VCON0`/`VCON1`/`VCON2`/`BHV`, 64-bit `mtdcr`/`mfdcr` L2 MPU, `VM0` → `rfh` → `VM1` → `hvcall 7`/`42` |
| **DWARF & CSA Unwinding** (`hil-tc4d9-dwarf.py`) | **PASS** | Symbols-only `winIDEA`, `fib` BP (`D4=[10,9,8,7]`), 5-deep `PCXI` CSA chain & 6-frame call stack |
| **C++17 Runtime HIL** (`hil-tc4d9-c.py`) | **8/8 PASS** | `A0`/`A1` SDA, RTTI `0xcafe`, `.eh_frame` + CSA EH `0xe43b` (40× >32-CSA), `setjmp`, DFPU `483`, `errno` `17` |
| **Dual-Core SMP HIL** (`hil-tc4d9-smp.py`) | **12/12 PASS** | Live `CPU0+CPU1`: `swap.w` lock `4000`, `errno` `101`/`202`, heap `64`/`64`, EH `210`/`2100`, `atomic64` `0x2_0000_07b0` |
| **Rust `std` & `panic=unwind`** (`hil-tc4d9-std.py`) | **10/10 PASS** | Collections `1489`, 64B `alloc`, `Mutex`/`RwLock`/`OnceLock`/`TLS` `176`, `println!`, LIFO `Drop` `0x321`, `resume_unwind` `99`, 40× CSA `20`, `f64` DFPU `63` |
| **Dual-Core `std` SMP HIL** (`hil-tc4d9-std-smp.py`) | **12/12 PASS** | Live `CPU0+CPU1`: `Mutex` `4000`, `RwLock` `2000`, `OnceLock` `0x777`, `TLS` `101`/`202`, heap `64`/`64`, `catch_unwind` `210`/`2100` (`DIV`/`DIV.U` `1H` fix) |
| **Vendor Baseline** (`bench-vendor.py`) | **PASS** | Live TC4D9XP vs **AURIX GCC 11.3.1 `-O2`** (`645,743` cyc, `970 B`): Clang `-O2` **`-38.4%`** (`397,600` cyc, **1.62×** faster, **`1,462 B`**), `rustc -O2` **`-36.7%`** (`408,747` cyc, **1.58×** faster, **`1,722 B`**), Clang `-Oz` **`-13.7%`** (`557,402` cyc, `1,042 B`), `rustc -Oz` **`-12.6%`** (`564,253` cyc, `1,518 B`); G4MH Clang `-O2` **`1,218 B` (-16.2%)** / `-Oz` **`938 B` (-35.5%)** vs **CC-RH `-Ospeed`** in [BENCHMARKS.md](qualification/BENCHMARKS.md) |
| **3-Way Vendor ABI Interop** (`test-vendor-abi.py`) | **10/10 PASS** | Live TC4D9XP **AURIX GCC 11.3.1** + RustAuto Clang + `rustc` (`tricore-elf-ld --mcpu=tc18`); RH850 **CC-RH V2.08.00** 6/6 compat + 4/4 `-mabi=ccrh` parity + direct `lld` link in [ABI_INTEROP.md](qualification/ABI_INTEROP.md) |
| **iLLD / TASKING Interop** (`test-illd-interop.py`) | **10/10 PASS** | Live TC4D9XP `IfxCpu_IntrinsicsRustAuto.h`, `A0`/`A1`/`A8`/`A9`, bidirectional `aurixgcc` ↔ `ld.lld` (`KB-008`), `magic=0x111d4d90`, `mask=0x3ff`, `aurix-tc4dx-illd.ld`, `lsl-to-ld.py` v2 |
| **ISO 26262-6 MC/DC** (`test-mcdc.py`) | **100.00% PASS** | Live TC4D9XP C11 Raw Profile v10 (`libclang_rt.profile.a`) **100.00%** MC/DC; QEMU `tc37x` C11 `100.00%`/`66.67%` & Rust `#![no_std]` `100.00%` |

### RH850 / U2B24E (`G4MH`, Host-Verified Pending Debug Probe)

| Suite | Status | Verified Details |
| :--- | :---: | :--- |
| **Compiler & Linker Parity** | **PASS (Host)** | `BranchRelaxation`, `byval`/`sret`/varargs/dynamic `alloca` (`r29`), `.sdata`/`.sbss` (`gp`), `EF_RH850_*`, 8B `RH850LongThunk`, `JMP_r` disasm fix |
| **RAM-Only `base` / `hv` HIL ELFs** | **DRY-RUN PASS** | `e_flags = 0x00301501`, `HIL_MAILBOX = 0xfde00000`, `1,428 B` (`base`) / `1,436 B` (`hv`, `hvtrap 7`/`21`, `eiret`), DWARF clean |
| **RAM-Only `ext` / `std` HIL ELFs** | **DRY-RUN PASS** | `ext` `-O2`/`-Oz` (`-20.1%` code reduction) + `std` (`rh850_u2b24e_hil_std.elf`, `panic=unwind`, DWARF clean) |
| **Live Silicon & Unwinding** | **Pending Probe** | Requires Renesas E2 / E2 Lite, J-Link, or `iC7mini` 14-pin LPD4 adapter (`KB-001`, `KB-006`) |

### Host & QEMU `tc37x` CI

| Check | Status | Coverage |
| :--- | :---: | :--- |
| TableGen & Host Workspace | **PASS** | `TriCore.td` / `RH850.td` verification + **498** workspace unit/integration tests (+ 3 doctests) across all 16 workspace crates (`rustauto-targets`, `rustauto-elf`, `rustauto-capture`, `rustauto-abi-harness`, `rustauto-qemu-runner`, `rustauto-stack-analyzer`, `rustauto-ffi-checker`, `rustauto-profile`, `rustauto-bmhd`, `cargo-rustauto-cov`, `cargo-rustauto-new`, `rustauto-cc`, `rustauto-image`, `rustauto-size`, `rustauto-prof`, `rustauto-a2l`; zero external crate deps) |
| `llvm-lit` Regression Suite | **85/85 PASS** | Target ABI, interrupt attributes, iLLD ISA encodings (+11 16-bit ops), large-frame BOL subwords/diagnostics, `i64` stack arguments, `-Oz` commutative PHI binop folding, RH850 `LOOP32`/`isr-large-frame`/`dynamic-alloca-align`, loop density (`density-v2.ll`), aligned `R_TRICORE_16SM=5`, and `multilib.yaml` selection |
| Static Stack & Call-Graph | **PASS** | `make test-stack-analyzer` v2 (disasm fallback, ISR preemption-priority nesting + CSA, JSON `--config`/`--isr`/`stack_overrides`; TriCore `152 B`/`6` CSA, RH850 `160 B`, strict/negative checks) |
| C/C++17 Differential Torture | **84/84 PASS** | 28 C11/C++17 tests × (`-O0`, `-O2`, `-Oz`) live on QEMU `tc37x` + `tc49x`/`fxu` ELF+DWARF |
| Randomized C11 Fuzzer | **100/100 PASS** | Deterministic UB-free C11 (`-O2` & `-Oz`) bit-exact on QEMU `tc37x` + RH850 ELF |
| Full / Thin / Cross-Lang LTO | **PASS** | C11, C++17 (`-flto`/`-flto=thin`), and Rust+C (`-C linker-plugin-lto`) on QEMU `tc37x` + RH850 |
| Turnkey CMake & Cargo FFI | **PASS** | CMake toolchain files (`tc37x`/`tc49x`/`g3m`/`g4mh`) + mixed Rust+C+C++17 Cargo demo |
| Target `std` & `panic=unwind` (`KB-005`) | **PASS (TC4D9XP + QEMU `tc37x`)** | Live **AURIX TC4D9XP** silicon (`10/10 PASS`, TC1.8 `PCXI.UL` bit-20 fix) + all 4 `*-unknown-rustauto-eabi` ELF/DWARF clean + QEMU `tc37x` `d2=85 == host=85` + Cargo `std` demo (`d2=66`) + mixed Rust/C++17 unwind (`d2=91`) |
| Packaging & Reproducibility | **PASS** | Turnkey toolchain (`rustc`, `clang`/`clang++`, `lld`, 8 multilibs, 10 Rust targets), SHA-256 release archive |

## Quickstart

### Installing from a Prebuilt Binary Tarball (Linux x86\_64)

Download `rustauto-0.4.0-linux-x86_64-full.tar.gz` (and `.sha256`) from CI release artifacts, verify its digest, install offline, verify toolchain health, scaffold a firmware project, and execute it on QEMU:

```bash
sha256sum -c rustauto-0.4.0-linux-x86_64-full.tar.gz.sha256
tar -xzf rustauto-0.4.0-linux-x86_64-full.tar.gz
cd rustauto-0.4.0-linux-x86_64
./scripts/install-toolchain.sh --link                  # Installs atomically to ~/.local/rustauto/toolchains/0.4.0 and links 'rustauto-0.4.0' + 'rustauto'
# ./scripts/install-toolchain.sh --prefix /opt/rustauto --link

# Add persistent rustauto-up and active toolchain binaries to PATH and run offline health checks:
export PATH="${HOME}/.local/rustauto/bin:${HOME}/.local/rustauto/current/bin:${PATH}"
rustauto-self-test --rustup-toolchain rustauto

# Scaffold a turnkey #![no_std] TriCore project (includes rust-toolchain.toml, .cargo/config.toml with runner = "rustauto-runner", and VS Code settings):
cargo rustauto-new my-ecu-app --target tricore-tc162-unknown-none-eabi
cd my-ecu-app
cargo run --offline --release                          # Builds and executes the ELF on QEMU via rustauto-runner

# Manage multiple qualified releases side by side after deleting the extracted archive (offline):
rustauto-up list                                       # Show installed versions and active marker
rustauto-up verify                                     # Verify installed files against MANIFEST.sha256
rustauto-up activate 0.4.0                             # Atomically switch active 'current' symlink & 'rustauto' link
rustauto-up rollback                                   # Restore the previously active release
rustauto-up uninstall 0.4.0                            # Remove version directory and unlink 'rustauto-0.4.0'
rustauto-up archive 0.4.0 --output rustauto-0.4.0.tar.gz # Export verifiable offline bundle (preserves BUILD_METADATA.txt & SBOM.spdx.json)
rustauto-up install rustauto-0.4.0.tar.gz --link       # Verify & install offline bundle into RUSTAUTO_HOME
```

See [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md) for all eleven shipped CLIs (`rustauto-up`, `rustauto-self-test`, `cargo-rustauto-new`, `rustauto-runner`, `cargo-rustauto-cov`, `rustauto-safety-check`, `rustauto-stack-analyzer`, `rustauto-image`, `rustauto-size`, `rustauto-prof`, `rustauto-a2l`) and companion crates (`rustauto-cc`, `rustauto-bmhd`, `rustauto-profile`).

### 1. Host Verification (Offline)

Runs without network access or upstream clones:

```bash
make all                  # Check host tools (LLVM 22 + rustup), verify TableGen, run workspace & QEMU tc37x tests
```

### 2. Upstream Sync

Upstream `llvm-project` (`llvmorg-22.1.8`) and `rust-lang/rust` (`1.101.0`) are not vendored in this repository (~40+ GiB free disk required):

```bash
./scripts/sync-upstream.sh            # Dry-run: prints clone, patch, and symlink plan
./scripts/sync-upstream.sh --confirm  # Clones pinned LLVM 22 & rustc into upstream/, applies patches, wires symlinks
```

### 3. Compiler Bootstrap

Build out-of-tree LLVM 22 (`build/llvm-rustc`) and stage-1 `rustc` using the same bootstrap scripts invoked by CI:

```bash
make bootstrap-compiler   # Runs make build-llvm (build/llvm-rustc) followed by make build-rustc (stage-1 rustc)
```

### 4. Toolchain Staging & Verification

```bash
make install-toolchain    # Stage rustc + clang/clang++ + lld + 10 Rust target sysroots (6 no_std + 4 std) + 8 C/C++ multilibs
make test-standalone-c    # Standalone C11/C++17 (RTTI, setjmp, multi-core errno/locks, all 8 multilibs)
make test-std             # Target std & panic=unwind across all 4 *-unknown-rustauto-eabi targets + QEMU tc37x
make test-std-cpp-interop # Mixed Rust std panic=unwind + C++17 throw/catch & RAII cleanup on QEMU tc37x
make test-cmake-example   # Build examples/cmake-cpp-demo via cmake/*.cmake & run tc37x on QEMU
make test-cargo-example   # Build examples/cargo-nostd-demo for TriCore & RH850
make test-cargo-std-example # Build examples/cargo-std-demo (4 std targets) & run tc162 on QEMU tc37x
make test-cargo-c-ffi     # Build mixed Rust+C+C++17 Cargo crate & run tc37x on QEMU
make test-lto             # Verify Full LTO, ThinLTO & cross-language Rust+C ThinLTO
make test-c-fuzz          # Run 100 deterministic UB-free C11 differential fuzz programs
make test-illd-interop    # AURIX iLLD / TASKING intrinsics, lsl-to-ld.py, QEMU tc37x + linker checks
make test-mcdc            # ISO 26262-6 C11 & Rust #![no_std] MC/DC coverage (QEMU tc37x + RH850 link)
make test-stack-analyzer  # Static worst-case stack, CSA, & call-graph analysis (TriCore + RH850)
make package-release      # Build reproducible release archive + SHA-256 manifest
```

### RAM-Only HIL Targets

> [!NOTE]
> All TC4D9XP and RH850/U2B24E HIL linker scripts and runners strictly enforce RAM-only `PT_LOAD` segments (`PSPR0`/`DSPR0` on TriCore; `CLUSTER_RAM`/`LOCAL_RAM` on RH850) — zero PFLASH / Code Flash writes.

```bash
# Build & verify RAM-only HIL ELFs on host
make build-tc4d9-hil build-tc4d9-hil-ext build-tc4d9-hil-hv build-tc4d9-hil-c build-tc4d9-hil-smp build-tc4d9-hil-std build-tc4d9-hil-std-smp
make build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv build-u2b24e-hil-c build-u2b24e-hil-std

# Run against live TC4D9XP hardware (iC7mini + winIDEA)
make hil-tc4d9 hil-tc4d9-ext hil-tc4d9-hv hil-tc4d9-dwarf hil-tc4d9-c hil-tc4d9-smp hil-tc4d9-std hil-tc4d9-std-smp

# Validate RH850/U2B24E (dry-run by default; pass RH850_HIL_BACKEND=winidea|gdb with probe)
make hil-u2b24e hil-u2b24e-ext hil-u2b24e-hv
```

## Repository Layout

<details>
<summary><b>Click to expand directory tree</b></summary>

```text
RustAuto/
├── Cargo.toml                  # Offline host workspace (16 host crates + 4 excluded target crates)
├── Makefile                    # Entry-point Makefile (includes mk/*.mk fragments)
├── mk/
│   ├── common.mk               # Shared toolchain variables, target lists, Make macros & BSP startup
│   ├── build.mk                # LLVM 22, stage-1 rustc, sysroot, C/C++ runtime & toolchain staging
│   ├── test-rust.mk            # Rust codegen, ABI, FPU, opt, safety, validation, std & ISA gates
│   ├── test-c.mk               # llvm-lit, Clang, C11/C++17 differential torture, LTO & fuzzing
│   ├── hil.mk                  # RAM-only AURIX TC4D9XP & RH850/U2B24E HIL builds and runners
│   └── packaging.mk            # Cargo demos, vendor interop/MC/DC/stack checks & release tarballs
├── targets/                    # 6 custom rustc target specification JSONs
│   ├── tricore-tc162-unknown-none-eabi.json
│   ├── tricore-tc18-unknown-none-eabi.json
│   ├── rh850-g3m-unknown-none-eabi.json
│   ├── rh850-g4mh-unknown-none-eabi.json
│   ├── rh850-g3m-unknown-none-ccrh.json
│   └── rh850-g4mh-unknown-none-ccrh.json
├── patches/                    # Upstream patches for LLVM 22.1.8 and rustc 1.101.0
├── llvm-targets/
│   ├── TriCore/                # LLVM 22 TriCore backend (ISel, MC, AsmParser, Disassembler)
│   └── RH850/                  # LLVM 22 RH850 backend (ISel, MC, AsmParser, Disassembler)
├── crates/
│   ├── rustauto-targets/       # Target spec parser & safety policy validator
│   ├── rustauto-elf/           # ELF32 builder, parser & architecture header validator
│   ├── rustauto-capture/       # Shared target-capture library (QEMU, GDB-RSP, winIDEA HIL, profiles & chunk reassembly)
│   ├── rustauto-abi-harness/   # TriCore EABI & RH850 ELF-EABI calling convention oracle
│   ├── rustauto-qemu-runner/   # Live qemu-system-tricore TC37x execution harness
│   ├── rustauto-stack-analyzer/# Static worst-case stack, CSA & call-graph analyzer
│   ├── rustauto-ffi-checker/   # Zero-dep static Freedom from Interference (FFI) call & data-access checker CLI/lib
│   ├── rustauto-profile/       # Safe no_std LLVM Raw Profile v10 MC/DC buffer & streaming API
│   ├── rustauto-bmhd/          # Zero-dep no_std AURIX TC3xx/TC4xx UCB BMHD CRC32 & RH850/U2x Option Bytes (`Rh850OptionBytes`) generator
│   ├── rustauto-image/         # Zero-dep ECU flash image CLI/lib (HEX, SREC, BIN, gap fill, CRC32, A2L sync)
│   ├── rustauto-size/          # Zero-dep per-region Flash/RAM reporter & CI budget gate CLI
│   ├── rustauto-prof/          # Zero-dep offline WCET profiler, Chrome Trace & flamegraph CLI
│   ├── rustauto-a2l/           # Zero-dep ASAP2 (.a2l) calibration synchronizer & CI drift checker CLI/lib
│   ├── cargo-rustauto-cov/     # Zero-dep Cargo MC/DC instrumentation & reporting CLI
│   ├── cargo-rustauto-new/     # Zero-dep offline project scaffolding CLI for TriCore & RH850
│   ├── rustauto-cc/            # Build-script crate for C/C++ compilation, llvm-ar & bindgen FFI
│   ├── rustauto-atomic64/      # no_std 64-bit software atomics library (excluded target crate)
│   ├── rustauto-tricore/       # no_std TriCore HAL: CSFR, IRQs, cache, HV, DSP (excluded)
│   ├── rustauto-rh850/         # no_std RH850 HAL: sysregs, IRQs, cache, HV, FXU, PMU (excluded)
│   └── rustauto-profiler-builtins/ # Bare-metal profiler_builtins sysroot crate (excluded)
├── bsp/
│   ├── tricore-tc3xx/          # AURIX TC3xx linker scripts + TASKING .lsl mapping
│   ├── tricore-tc4xx/          # AURIX TC4Dx Flash & RAM-only HIL linker scripts/startup
│   └── rh850-u2x/              # RH850 U2x Flash & RAM-only U2B24E HIL linker scripts/startup
├── cmake/                      # Ready-to-use CMake toolchain files (TriCore / RH850)
├── runtime/c/                  # Standalone C11/C++17 crt0, linker scripts, libc/libm/libc++, headers
├── examples/
│   ├── cargo-nostd-demo/       # Multi-target no_std Cargo example
│   ├── cargo-multicore-demo/   # Multi-core SMP SyncBarrier demo (TriCore CPU0..5 & RH850 PE0..3)
│   ├── cargo-std-demo/         # Multi-target std + panic=unwind Cargo example
│   ├── cargo-c-ffi-demo/       # Mixed Rust + C11 + C++17 Cargo FFI example (native build.rs)
│   └── cmake-cpp-demo/         # CMake C11 static library + C++17 executable example
├── tests/                      # LLVM IR codegen, rustc, ISA, ABI, FPU, HIL & validation suites
├── docs/                       # Architecture, roadmap & ABI specifications
├── qualification/              # ISO 26262-8 TCL plan, safety manual, matrix & known bugs
└── scripts/
    ├── check-env.sh            # Verify host tools, LLVM 22 versions & disk capacity
    ├── check-docs.py           # Offline docs, RH850 ABI, layout & traceability parity checker
    ├── sync-upstream.sh        # Clone pinned LLVM 22 / rustc, apply patches, wire symlinks
    ├── build-llvm.sh           # Configure & build out-of-tree LLVM 22 (build/llvm-rustc)
    ├── build-rustc.sh          # Generate bootstrap.toml & build stage-1 rustc
    ├── install-toolchain.sh    # Stage turnkey toolchain + 10 Rust target sysroots (6 no_std + 4 std)
    ├── package-release.sh      # Build reproducible release archive + SHA-256 manifest
    ├── test-isa.py             # TriCore & RH850 ISA encoding/disassembly verification driver
    ├── test-standalone-c.py    # Standalone C11/C++17 multilib, RTTI, EH & setjmp test driver
    ├── run-qemu-check.py       # QEMU tc37x ELF execution & register assertion driver
    ├── hil-tc4d9*.py           # RAM-only AURIX TC4D9XP HIL runners (base/ext/hv/DWARF)
    └── hil-u2b24e.py           # RAM-only RH850/U2B24E HIL runner (dry-run/winIDEA/GDB)
```

</details>

## Documentation & Qualification

| Category | Document | Description |
| :--- | :--- | :--- |
| Architecture | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Compiler pipeline, direct ELF32/DWARF emission & LLD design |
| CLI Reference | [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md) | Shipped host CLIs (`rustauto-up`, `rustauto-self-test`, `cargo-rustauto-new`, `rustauto-runner`, `rustauto-image`, `rustauto-size`, `rustauto-prof`, `rustauto-a2l`, `cargo-rustauto-cov`, `rustauto-safety-check`, `rustauto-stack-analyzer`), helper scripts (`run-qkit.py`, `verify-traceability.py`, `test-fls-validation.py`, `test-core-alloc.py`, `audit-target-libs.py`, `rlink-to-ld.py`, `lsl-to-ld.py`, `clang-tidy-report.py`, `clippy-report.py`, `cargo-stack-check.sh`, `verify-tricore-flash-elf.py`), & companion crates (`rustauto-cc`, `rustauto-bmhd`, `rustauto-profile`) |
| IDE & Linting | [docs/IDE_SETUP.md](docs/IDE_SETUP.md) | VS Code (`rust-analyzer`, `clangd`), `rust-src`, formatting, automotive safety Clippy presets & vendor debugger setup (TRACE32, GDB, UDE, winIDEA, Renesas CS+, e2 studio) |
| Roadmap | [docs/ROADMAP.md](docs/ROADMAP.md) | Engineering milestones and qualification roadmap |
| TriCore ABI | [docs/abi/TRICORE_EABI.md](docs/abi/TRICORE_EABI.md) | Split register file, CSA, EABI, DWARF & atomics |
| RH850 ABI | [docs/abi/RH850_ABI.md](docs/abi/RH850_ABI.md) | ELF-EABI (default) & opt-in native CC-RH (`-mabi=ccrh`) ABI, direct `lld` interop, G3M/G4MH |
| ABI Interop | [qualification/ABI_INTEROP.md](qualification/ABI_INTEROP.md) | Verified 3-way TriCore vendor interop & RH850 CC-RH vs ELF-EABI matrix |
| Qualification | [qualification/TCL_PLAN.md](qualification/TCL_PLAN.md) | ISO 26262-8 Clause 11 qualification plan |
| Tool Classification | [qualification/TOOL_CLASSIFICATION.md](qualification/TOOL_CLASSIFICATION.md) | ISO 26262-8 Clause 11/12 v1 qualified scope freeze, TI/TD/TCL matrix & I3 checklist |
| Qualification Report | [qualification/QUALIFICATION_REPORT.md](qualification/QUALIFICATION_REPORT.md) | Consolidated `v0.4.0` ISO 26262-8 evidence summary & RH850 blocker status |
| Safety Manual | [qualification/SAFETY_MANUAL.md](qualification/SAFETY_MANUAL.md) | Mandatory flags, constraints & TC4D9XP silicon summary |
| Traceability | [qualification/TRACEABILITY_MATRIX.md](qualification/TRACEABILITY_MATRIX.md) | Requirements-to-verification traceability matrix |
| Upstream Errata | [qualification/UPSTREAM_ERRATA.md](qualification/UPSTREAM_ERRATA.md) | Baseline Safety Impact Analysis (SIA) triage ledger for `rustc 1.101.0` & `llvmorg-22.1.8` |
| Known Bugs | [qualification/KNOWN_BUGS.md](qualification/KNOWN_BUGS.md) | Errata, mitigations & open hardware-pending items |
| Benchmarks | [qualification/BENCHMARKS.md](qualification/BENCHMARKS.md) | Live TC4D9XP vs AURIX GCC 11.3.1 & G4MH size vs Renesas CC-RH V2.08.00 |
