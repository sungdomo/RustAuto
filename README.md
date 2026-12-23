<div align="center">

# RustAuto

**Bare-metal Rust (`rustc` + LLVM 22) compiler toolchain for Infineon AURIX TriCore & Renesas RH850**

[![CI](https://github.com/sungdomo/RustAuto/actions/workflows/rustauto-ci.yml/badge.svg)](https://github.com/sungdomo/RustAuto/actions/workflows/rustauto-ci.yml)
![rustc 1.100.1](https://img.shields.io/badge/rustc-1.100.1-orange?logo=rust)
![LLVM 22.1.8](https://img.shields.io/badge/LLVM-22.1.8-262D3A?logo=llvm)
![Targets](https://img.shields.io/badge/Targets-TriCore%20%7C%20RH850-0A66C2)
![Safety](https://img.shields.io/badge/no__std-ISO%2026262--8-2EA043)

[Overview](#overview) · [Targets](#supported-targets) · [Verification](#verification--silicon-status) · [Quickstart](#quickstart) · [Layout](#repository-layout) · [Docs](#documentation--qualification)

</div>

---

## Overview

**RustAuto** pairs `rustc 1.100.1` with out-of-tree **LLVM 22 (`llvmorg-22.1.8`)** target backends—including MC direct ELF32/DWARF emission, assemblers, LLD target support, and native `llvm-objdump` disassemblers—for `no_std` safety-critical automotive firmware.

- **Two Automotive Families, Four Targets**: Infineon **AURIX TriCore** (`TC1.6.2`, `TC1.8`) and Renesas **RH850** (`G3M`/`G3KH`, `G4MH`).
- **Commercial Compiler & Linker Parity**: Full EABI lowering (`byval` aggregates, large `sret`, stack-only varargs, dynamic `alloca` with FP), Small Data Area (`.sdata`/`.sbss`), `BranchRelaxation`, architecture ELF `e_flags`, and LLD long-branch thunks (`TriCoreLongThunk` / `RH850LongThunk`).
- **Hardware-Native Execution**: Hardware FPU (`f32`/`f64`), DSP / 128-bit FXU FP-SIMD, hardware atomics (`cmpswap.w`/`swap.w` & `ldl`/`stc` LL/SC), virtualization (`+hv`), and hardware ISR ABIs (`svlcx`/`rslcx`/`rfe`, `eiret`/`feret`/`resbank`).
- **Vendor Toolchain Interoperability**: Compatible with **AURIX Development Studio / TASKING / winIDEA** and **Renesas CS+ / e² studio / CC-RH**.
- **Safety & Offline Rigor**: `#![no_std]` with `panic=abort`, zero external crate dependencies in the host workspace, reproducible release archives, and ISO 26262-8 Clause 11 qualification artifacts.

```mermaid
flowchart LR
  RS["Rust no_std Source"] --> RUSTC["rustc 1.100.1 (stage1)"]
  RUSTC --> LLVM["LLVM 22 (TriCore / RH850)"]
  LLVM --> LLD["rust-lld (ELF32 + Thunks + e_flags)"]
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
| `rh850-g3m-unknown-none-eabi` | RH850 G3M / G3KH (F1x / U2A) | `rh850g3m` | `0x101501` | FPU (`+fpu`), CC-RH ABI, compressed 16-bit codegen, `gp` SDA, `r29` FP, hardware ISR ABI |
| `rh850-g4mh-unknown-none-eabi` | RH850 G4MH (U2x) | `rh850g4mh` | `0x301501` (`0x301505` FXU) | `f32`/`f64` FPU, 128-bit FXU FP-SIMD (`+simd`), virtualization (`+hv`), `CALLT`/`CTRET`, `gp` SDA, ISR ABI |

All four targets ship `core`, `alloc`, `compiler_builtins`, software 64-bit atomics (`rustauto-atomic64`), direct ELF32/DWARF linking via `rust-lld`, and native `llvm-objdump` disassembly.

## Verification & Silicon Status

### Live AURIX TC4D9XP Silicon (`TC1.8`, RAM-Only HIL via `iC7mini` + `winIDEA`)

| Suite | Result | Measured Details |
| :--- | :---: | :--- |
| **Base HIL** (`hil-tc4d9.py`) | **12/12 PASS** | `fnv1a`, `mul.u`, 64-bit `div64`/`rem64`, `f32` (`1H`) & `f64` (`2H`) DFPU, DSP, nested `fib(10)=55`, live `CPU_ID`/`CORE_ID` |
| **Extended HIL** (`hil-tc4d9-ext.py`) | **PASS** | `u32`/`u16`/`u8` atomics (`67`/`40`/`57`), RAM `BTV` `syscall 3` trap, IEEE 754 edges & `ftohp`/`hptof`, `.sdata` `[a0]`, 24B `sret` |
| **CoreMark-Style (`CCNT` `0xFC04`)** | **PASS** | `-O2`: **`33,423 cycles`** / `8,870 B` · `-Oz`: **`143,549 cycles`** / `6,136 B` (**-30.8%** size), `CRC = 0xfa97c4c4` |
| **Virtualization (`+hv`, `hil-tc4d9-hv.py`)** | **15/15 PASS** | `VCON0`/`VCON1`/`VCON2`/`BHV`, 64-bit `mtdcr`/`mfdcr` L2 MPU, `VM0` → `rfh` → `VM1` → `hvcall 7`/`42` |
| **DWARF & CSA Unwinding** (`hil-tc4d9-dwarf.py`) | **PASS** | Symbols-only `winIDEA`, `fib` BP (`D4=[10,9,8,7]`), 5-deep `PCXI` CSA chain & 6-frame call stack |

### RH850 / U2B24E (`G4MH`, Host-Verified Pending Debug Probe)

| Suite | Status | Verified Details |
| :--- | :---: | :--- |
| **Compiler & Linker Parity** | **PASS (Host)** | `BranchRelaxation`, `byval`/`sret`/varargs/dynamic `alloca` (`r29`), `.sdata`/`.sbss` (`gp`), `EF_RH850_*`, 8B `RH850LongThunk`, `JMP_r` disasm fix |
| **RAM-Only `base` / `hv` HIL ELFs** | **DRY-RUN PASS** | `e_flags = 0x00301501`, `HIL_MAILBOX = 0xfde00000`, `1,428 B` (`base`) / `1,436 B` (`hv`, `hvtrap 7`/`21`, `eiret`), DWARF clean |
| **RAM-Only `ext` HIL ELFs** | **DRY-RUN PASS** | `-O2`: `3,298 B` (`0xbd6` code) · `-Oz`: `2,688 B` (`0x974` code, **-20.1%** code reduction), DWARF clean |
| **Live Silicon & Unwinding** | **Pending Probe** | Requires Renesas E2 / E2 Lite, J-Link, or `iC7mini` 14-pin LPD4 adapter (`KB-001`, `KB-006`) |

### Host & QEMU `tc37x` CI

| Check | Status | Coverage |
| :--- | :---: | :--- |
| TableGen & Host Workspace | **PASS** | `TriCore.td` / `RH850.td` verification + 23/23 workspace unit tests (zero external crate deps) |
| QEMU `tc37x` Execution | **14/14 PASS** | `no_std`, `-Oz`, FPU, atomics, DSP/ISA extensions, CoreMark-style benchmark, Cargo example |
| Packaging & Reproducibility | **PASS** | Turnkey toolchain staging (`build/toolchain`), Cargo `#![no_std]` builds, SHA-256 release archive |

## Quickstart

### Host Verification

```bash
make all                  # Check host tools, verify TableGen, run workspace & QEMU tc37x tests
make install-toolchain    # Stage turnkey toolchain + 4-target sysroots in build/toolchain
make test-cargo-example   # Build examples/cargo-nostd-demo for TriCore & RH850
make package-release      # Build reproducible release archive + SHA-256 manifest
```

### RAM-Only HIL Targets

> [!NOTE]
> All TC4D9XP and RH850/U2B24E HIL linker scripts and runners strictly enforce RAM-only `PT_LOAD` segments (`PSPR0`/`DSPR0` on TriCore; `CLUSTER_RAM`/`LOCAL_RAM` on RH850) — zero PFLASH / Code Flash writes.

```bash
# Build & verify RAM-only HIL ELFs on host
make build-tc4d9-hil build-tc4d9-hil-ext build-tc4d9-hil-hv
make build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv

# Run against live TC4D9XP hardware (iC7mini + winIDEA)
make hil-tc4d9 hil-tc4d9-ext hil-tc4d9-hv hil-tc4d9-dwarf

# Validate RH850/U2B24E (dry-run by default; pass RH850_HIL_BACKEND=winidea|gdb with probe)
make hil-u2b24e hil-u2b24e-ext hil-u2b24e-hv
```

### Building the Full Cross-Compiler

Upstream `llvm-project` (`llvmorg-22.1.8`) and `rust-lang/rust` (`1.100.1`) are not vendored in this repository (~40+ GiB free disk required):

```bash
./scripts/sync-upstream.sh            # Dry-run: prints clone, patch, and symlink plan
./scripts/sync-upstream.sh --confirm  # Clones pinned LLVM 22 & rustc into upstream/
```

## Repository Layout

<details>
<summary><b>Click to expand directory tree</b></summary>

```text
RustAuto/
├── Cargo.toml                  # Offline host workspace (zero external crate deps)
├── Makefile                    # TableGen, LLVM/rustc, ISA, HIL, and packaging targets
├── targets/                    # Custom rustc target specification JSONs
├── patches/                    # Upstream patches for LLVM 22.1.8 and rustc 1.100.1
├── llvm-targets/
│   ├── TriCore/                # LLVM 22 TriCore backend (ISel, MC, AsmParser, Disassembler)
│   └── RH850/                  # LLVM 22 RH850 backend (ISel, MC, AsmParser, Disassembler)
├── crates/
│   ├── rustauto-targets/       # Target spec parser & safety policy validator
│   ├── rustauto-elf/           # ELF32 builder, parser & architecture header validator
│   ├── rustauto-abi-harness/   # TriCore EABI & RH850 CC-RH calling convention oracle
│   ├── rustauto-qemu-runner/   # Live qemu-system-tricore TC37x execution harness
│   ├── rustauto-atomic64/      # no_std 64-bit software atomics library
│   ├── rustauto-tricore/       # no_std TriCore HAL (CSFR, IRQs, cache, HV, DSP)
│   └── rustauto-rh850/         # no_std RH850 HAL (sysregs, IRQs, cache, HV, FXU, PMU)
├── bsp/
│   ├── tricore-tc3xx/          # AURIX TC3xx linker scripts + TASKING .lsl mapping
│   ├── tricore-tc4xx/          # AURIX TC4Dx Flash & RAM-only HIL linker scripts/startup
│   └── rh850-u2x/              # RH850 U2x Flash & RAM-only U2B24E HIL linker scripts/startup
├── examples/
│   └── cargo-nostd-demo/       # Multi-target no_std Cargo example
├── tests/                      # LLVM IR codegen, rustc, ISA, ABI, FPU, HIL & validation suites
├── docs/                       # Architecture, roadmap & ABI specifications
├── qualification/              # ISO 26262-8 TCL plan, safety manual, matrix & known bugs
└── scripts/
    ├── check-env.sh            # Verify host tools & disk capacity
    ├── sync-upstream.sh        # Clone pinned LLVM 22 / rustc, apply patches, wire symlinks
    ├── install-toolchain.sh    # Stage turnkey toolchain + 4-target sysroots
    ├── package-release.sh      # Build reproducible release archive + SHA-256 manifest
    ├── hil-tc4d9*.py           # RAM-only AURIX TC4D9XP HIL runners (base/ext/hv/DWARF)
    └── hil-u2b24e.py           # RAM-only RH850/U2B24E HIL runner (dry-run/winIDEA/GDB)
```

</details>

## Documentation & Qualification

| Category | Document | Description |
| :--- | :--- | :--- |
| Architecture | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Compiler pipeline, direct ELF32/DWARF emission & LLD design |
| Roadmap | [docs/ROADMAP.md](docs/ROADMAP.md) | Engineering milestones and qualification roadmap |
| TriCore ABI | [docs/abi/TRICORE_EABI.md](docs/abi/TRICORE_EABI.md) | Split register file, CSA, EABI, DWARF & atomics |
| RH850 ABI | [docs/abi/RH850_ABI.md](docs/abi/RH850_ABI.md) | CC-RH primary ABI, GHS/HighTec deltas, G3M/G4MH |
| Qualification | [qualification/TCL_PLAN.md](qualification/TCL_PLAN.md) | ISO 26262-8 Clause 11 qualification plan |
| Safety Manual | [qualification/SAFETY_MANUAL.md](qualification/SAFETY_MANUAL.md) | Mandatory flags, constraints & TC4D9XP silicon summary |
| Traceability | [qualification/TRACEABILITY_MATRIX.md](qualification/TRACEABILITY_MATRIX.md) | Requirements-to-verification traceability matrix |
| Known Bugs | [qualification/KNOWN_BUGS.md](qualification/KNOWN_BUGS.md) | Errata, mitigations & open hardware-pending items |
