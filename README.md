# RustAuto

**RustAuto** is a Rust (`rustc` + LLVM 22) compiler toolchain targeting bare-metal automotive microcontrollers:

- **Infineon AURIX TriCore**: TC1.6.2 (TC2xx / TC3xx) and TC1.8 (TC4xx)
- **Renesas RH850**: G3M / G3KH (F1x / U2A) and G4MH (U2x)

It pairs `rustc` (`1.100.0`) with out-of-tree LLVM 22 (`llvmorg-22.1.8`) target backends—including MC direct ELF/DWARF emission, assemblers, and disassemblers—for `no_std` safety-critical firmware, ISO 26262-8 Clause 11 tool qualification preparation, and interoperability with vendor toolchains and debuggers (**Infineon AURIX Development Studio / TASKING** and **Renesas CS+ / e² studio / CC-RH**).

## Supported Targets

| Target Triple | Architecture / Family | Default CPU | Notable ISA & Toolchain Support |
| --- | --- | --- | --- |
| `tricore-tc162-unknown-none-eabi` | TriCore 1.6.2 (AURIX TC2xx / TC3xx) | `tc37x` | Single-precision FPU (`+fpu`), CSA / hardware ISR ABI, packed/fractional DSP, 16-bit `-Oz` codegen, QEMU `tc37x` execution tests |
| `tricore-tc18-unknown-none-eabi` | TriCore 1.8 (AURIX TC4xx) | `tc49x` | IEEE 754-2019 single/double FPU (`+fpu`, `+dfpu`), `f16` conversions, native 64-bit `div64`/`rem64`/`msub`, virtualization (`+hv`), hardware ISR ABI |
| `rh850-g3m-unknown-none-eabi` | RH850 G3M / G3KH (F1x / U2A) | `rh850g3m` | Single-precision FPU (`+fpu`), CC-RH ABI, compressed 16-bit codegen, hardware ISR ABI |
| `rh850-g4mh-unknown-none-eabi` | RH850 G4MH (U2x) | `rh850g4mh` | Single/double FPU (`+fpu`), 128-bit FXU FP-SIMD (`+simd`), virtualization (`+hv`), `CALLT`/`CTRET`, hardware ISR ABI |

All four targets support `core`, `alloc`, `compiler_builtins`, software 64-bit atomics (`rustauto-atomic64`), direct ELF32/DWARF emission via `rust-lld`, and native `llvm-objdump` disassembly.

## Repository Layout

```text
RustAuto/
├── Cargo.toml                  # Offline host workspace for tooling & verification
├── Makefile                    # Environment, TableGen, compiler, and test targets
├── targets/                    # Custom rustc target specification JSONs
├── patches/                    # Upstream patches for LLVM 22.1.8 and rustc 1.100.0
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
    └── package-release.sh      # Build reproducible release archive + SHA-256 manifest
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
```

## Building the Full Cross-Compiler

Upstream `llvm-project` (`llvmorg-22.1.8`) and `rust-lang/rust` (`1.100.0`) are not vendored in this repository. To fetch them, apply `patches/`, and wire `llvm-targets/{TriCore,RH850}` (requires ~40+ GiB of free disk space):

```bash
./scripts/sync-upstream.sh           # Dry-run: prints clone, patch, and symlink plan
./scripts/sync-upstream.sh --confirm # Clones pinned LLVM 22 & rustc into upstream/
```

## Verification Status

Host-side verification covers TableGen generation, LLVM IR codegen, `rustc` compilation with `core`/`alloc`, ISA/ABI/FPU/optimization suites, native disassembly, and live QEMU `tc37x` execution. Hardware-in-the-loop bring-up on physical AURIX TC4xx and RH850 silicon (boot headers, clock/watchdog initialization, and vendor debugger / WCET qualification) is tracked in [qualification/KNOWN_BUGS.md](qualification/KNOWN_BUGS.md) and [qualification/SAFETY_MANUAL.md](qualification/SAFETY_MANUAL.md).

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md) for architecture details and the project roadmap.
