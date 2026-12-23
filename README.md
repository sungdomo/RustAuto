# RustAuto

**RustAuto** is a Rust (`rustc` + LLVM 22) compiler toolchain targeting bare-metal automotive microcontrollers:

- **Infineon AURIX TriCore**: TC1.6.2 (TC2xx / TC3xx) and TC1.8 (TC4xx)
- **Renesas RH850**: G3M / G3KH (F1x / U2A) and G4MH (U2x)

It pairs `rustc` (`1.100.1`) with out-of-tree LLVM 22 (`llvmorg-22.1.8`) target backends—including MC direct ELF/DWARF emission, assemblers, and disassemblers—for `no_std` safety-critical firmware, ISO 26262-8 Clause 11 tool qualification preparation, and interoperability with vendor toolchains and debuggers (**Infineon AURIX Development Studio / TASKING** and **Renesas CS+ / e² studio / CC-RH**).

## Supported Targets

| Target Triple | Architecture / Family | Default CPU | Notable ISA & Toolchain Support |
| --- | --- | --- | --- |
| `tricore-tc162-unknown-none-eabi` | TriCore 1.6.2 (AURIX TC2xx / TC3xx) | `tc37x` | Single-precision FPU (`+fpu`), CSA / hardware ISR ABI, packed/fractional DSP, 16-bit `-Oz` codegen, QEMU `tc37x` execution tests |
| `tricore-tc18-unknown-none-eabi` | TriCore 1.8 (AURIX TC4xx) | `tc49x` | IEEE 754-2019 single/double FPU (`+fpu`, `+dfpu`), `f16` conversions, native 64-bit `div64`/`rem64`/`msub`, virtualization (`+hv`), hardware ISR ABI |
| `rh850-g3m-unknown-none-eabi` | RH850 G3M / G3KH (F1x / U2A) | `rh850g3m` | Single-precision FPU (`+fpu`), CC-RH ABI, compressed 16-bit codegen, hardware ISR ABI |
| `rh850-g4mh-unknown-none-eabi` | RH850 G4MH (U2x) | `rh850g4mh` | Single/double FPU (`+fpu`), 128-bit FXU FP-SIMD (`+simd`), virtualization (`+hv`), `CALLT`/`CTRET`, hardware ISR ABI |

All four targets support `core`, `alloc`, `compiler_builtins`, software 64-bit atomics (`rustauto-atomic64`), direct ELF32/DWARF emission via `rust-lld`, native `llvm-objdump` disassembly, full EABI lowering (`byval`, large `sret`, stack-only varargs, dynamic `alloca` with FP), Small Data Area (`.sdata`/`.sbss`), `BranchRelaxation`, ELF `e_flags`, and LLD long-branch thunks (`TriCoreLongThunk` / `RH850LongThunk`).

## Repository Layout

```text
RustAuto/
├── Cargo.toml                  # Offline host workspace for tooling & verification
├── Makefile                    # Environment, TableGen, compiler, and test targets
├── targets/                    # Custom rustc target specification JSONs
├── patches/                    # Upstream patches for LLVM 22.1.8 and rustc 1.100.1
├── llvm-targets/
│   ├── TriCore/                # LLVM 22 TriCore backend (ISel, MC, AsmParser, Disassembler)
│   └── RH850/                  # LLVM 22 RH850 backend (ISel, MC, AsmParser, Disassembler)
├── crates/
│   ├── rustauto-targets/       # Target spec parser & policy validator
│   ├── rustauto-elf/           # ELF32 builder, parser, and architecture header validator
│   ├── rustauto-abi-harness/   # TriCore EABI & RH850 CC-RH calling convention oracle + FFI gen
│   ├── rustauto-qemu-runner/   # Live qemu-system-tricore TC37x execution test harness
│   ├── rustauto-atomic64/      # no_std 64-bit software atomics library
│   ├── rustauto-tricore/       # no_std TriCore HAL (CSFR, interrupts, cache, HV, DSP)
│   └── rustauto-rh850/         # no_std RH850 HAL (sysregs, interrupts, cache, HV, FXU)
├── bsp/
│   ├── tricore-tc3xx/          # AURIX TC3xx linker script + ADS/TASKING .lsl mapping
│   ├── tricore-tc4xx/          # AURIX TC4Dx linker script & startup (PFLASH00/DSPR0/PSPR0)
│   └── rh850-u2x/              # RH850 U2x linker script + CC-RH rlink section mapping
├── examples/
│   └── cargo-nostd-demo/       # Multi-target no_std Cargo example
├── tests/                      # LLVM IR codegen, rustc, ISA, ABI, FPU, and validation suites
├── docs/
│   ├── ARCHITECTURE.md         # Compiler architecture & direct ELF/DWARF pipeline
│   ├── ROADMAP.md              # Engineering & qualification roadmap
│   └── abi/
│       ├── TRICORE_EABI.md     # Split register file, CSA, EABI, DWARF, atomics
│       └── RH850_ABI.md        # CC-RH primary ABI, GHS/HighTec deltas, G3M/G4MH
├── qualification/
│   ├── TCL_PLAN.md             # ISO 26262-8 Clause 11 qualification plan
│   ├── SAFETY_MANUAL.md        # Safety usage constraints & compiler flags
│   ├── TRACEABILITY_MATRIX.md  # Requirements-to-verification traceability
│   └── KNOWN_BUGS.md           # Documented errata and open limitations
└── scripts/
    ├── check-env.sh            # Verify host tools & disk capacity
    ├── sync-upstream.sh        # Clone pinned LLVM 22 / rustc, apply patches, wire symlinks
    ├── install-toolchain.sh    # Stage toolchain + 4-target sysroots in build/toolchain
    ├── package-release.sh      # Build reproducible release archive + SHA-256 manifest
    ├── hil-tc4d9*.py           # RAM-only AURIX TC4D9XP HIL runners (base/ext/hv/DWARF)
    └── hil-u2b24e.py           # RAM-only RH850/U2B24E HIL runner (dry-run/winIDEA/GDB)
```

## Quickstart

Verify host tools, validate all LLVM 22 TableGen definitions (`TriCore.td` and `RH850.td`), and run the host Rust test suite (including live `qemu-system-tricore` TC37x execution tests):

```bash
make all
```

Common targets:

```bash
make check-env            # Check rustc, clang/lld, llvm-tblgen 22, qemu-system-tricore
make verify-tblgen        # Validate TableGen codegen & disassembler definitions
make test                 # Run host workspace tests (offline, zero external crate deps)
make qemu-smoke           # Run TriCore ELF execution tests on QEMU tc37x
make install-toolchain    # Stage turnkey toolchain + 4-target sysroots in build/toolchain
make test-cargo-example   # Build examples/cargo-nostd-demo via cargo build
make package-release      # Build reproducible release archive + SHA-256 manifest
make build-tc4d9-hil build-tc4d9-hil-ext build-tc4d9-hil-hv
make build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv
make hil-tc4d9 hil-tc4d9-ext hil-tc4d9-hv hil-tc4d9-dwarf  # Live TC4D9XP (winIDEA)
make hil-u2b24e hil-u2b24e-ext hil-u2b24e-hv               # RH850/U2B24E (dry-run default)
```

## Building the Full Cross-Compiler

Upstream `llvm-project` (`llvmorg-22.1.8`) and `rust-lang/rust` (`1.100.1`) are not vendored in this repository. To fetch them, apply `patches/`, and wire `llvm-targets/{TriCore,RH850}` (requires ~40+ GiB of free disk space):

```bash
./scripts/sync-upstream.sh           # Dry-run: prints clone, patch, and symlink plan
./scripts/sync-upstream.sh --confirm # Clones pinned LLVM 22 & rustc into upstream/
```

## Verification Status

Host-side verification covers TableGen generation, LLVM IR codegen, `rustc` compilation with `core`/`alloc`, ISA/ABI/FPU/optimization suites, native disassembly, and live QEMU `tc37x` execution.

- **TriCore TC1.8 (Live AURIX TC4D9XP silicon, RAM-only HIL via `iC7mini` + `winIDEA`)**:
  - **Base HIL**: **12/12 PASS** (integer/64-bit `div64`/`rem64`, `f32`/`f64` DFPU, DSP, nested `fib(10)=55`, live `CPU_ID`/`CORE_ID`).
  - **Extended HIL**: hardware atomics (`u32`/`u16`/`u8`), RAM `BTV` `syscall 3` traps (`svlcx`/`rslcx`/`rfe`), IEEE 754-2019 `f32`/`f64` & `ftohp`/`hptof`, `.sdata` `[a0]`, and 24-byte `sret`.
  - **`CCNT` (`0xFC04`) CoreMark-style benchmark**: **`33,423 cycles`** / `8,870 B` (`-O2`) vs **`143,549 cycles`** / `6,136 B` (**-30.8% code size**, `-Oz`).
  - **TC1.8 Virtualization (`+hv`)**: **15/15 PASS** (`VCON0`/`VCON1`/`VCON2`/`BHV`, 64-bit `mtdcr`/`mfdcr` L2 MPU, `VM0` → `rfh` → `VM1` → `hvcall 7`/`42`).
  - **DWARF & CSA unwinding**: symbols-only `winIDEA` debug, breakpoints across `fib`, 5-deep `PCXI` CSA chain & 6-frame call stack unwinding.
- **RH850 / U2B24E (G4MH, host-verified pending debug probe)**:
  - Full commercial EABI/SDA, `BranchRelaxation`, `EF_RH850_*` `e_flags`, 8-byte `RH850LongThunk`, and `JMP_r` disassembly verified with zero warnings.
  - RAM-only U2B24E HIL ELFs (`base`, `ext` `-O2`/`-Oz` with `-20.1%` code reduction, `hv`) are DWARF-verified and pass `scripts/hil-u2b24e.py --backend dry-run`; live silicon execution (`KB-001`) and debugger unwinding (`KB-006`) await an RH850 debug probe (E2 / E2 Lite, J-Link, or `iC7mini` LPD4 adapter).

See [qualification/KNOWN_BUGS.md](qualification/KNOWN_BUGS.md) and [qualification/SAFETY_MANUAL.md](qualification/SAFETY_MANUAL.md) for qualification details.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md) for architecture details and the project roadmap.
