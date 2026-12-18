# RustAuto

**RustAuto** is a commercial-oriented Rust (`rustc` + LLVM 22) compiler toolchain project targeting automotive microcontrollers:

- **Infineon AURIX TriCore**: TC1.6.2 (TC2xx/TC3xx) and TC1.8 (TC4xx)
- **Renesas RH850**: G3M / G3KH (F1x/U2A) and G4MH (U2x)

Built on **Path A** (`rustc` LTS frontend + out-of-tree LLVM 22 target backends with MC direct ELF/DWARF emission), RustAuto is designed for `no_std` safety-critical firmware, ISO 26262-8 Clause 11 tool qualification readiness, and interoperability with board-vendor toolchains and debuggers (**Infineon AURIX Development Studio / TASKING** and **Renesas CS+ / e² studio / CC-RH**).

## Repository Layout

```text
RustAuto/
├── Cargo.toml                 # Offline std-only workspace for tooling & verification
├── Makefile                   # check-env, verify-tblgen, test, qemu-smoke
├── targets/                   # Custom rustc target specification JSONs
├── llvm-targets/
│   ├── TriCore/               # LLVM 22 TableGen ISA, RegInfo, CallingConv & C++ stubs
│   └── RH850/                 # LLVM 22 TableGen ISA, RegInfo, CallingConv & C++ stubs
├── crates/
│   ├── rustauto-targets/      # Target spec parser & commercial policy validator
│   ├── rustauto-elf/          # ELF32 builder, parser, and arch header validator
│   ├── rustauto-abi-harness/  # TriCore EABI & RH850 CC-RH calling convention oracle + FFI gen
│   └── rustauto-qemu-runner/  # Live qemu-system-tricore TC37x execution smoke harness
├── bsp/
│   ├── tricore-tc3xx/         # LLD memory.x template + ADS/TASKING .lsl mapping
│   └── rh850-u2x/             # LLD memory.x template + CC-RH rlink section mapping
├── docs/
│   ├── ARCHITECTURE.md        # Path A compiler & direct ELF/DWARF pipeline
│   ├── ROADMAP.md             # Phase 0–4 engineering & qualification milestones
│   └── abi/
│       ├── TRICORE_EABI.md    # Split register file, CSA, EABI, DWARF, atomics
│       └── RH850_ABI.md       # CC-RH primary ABI, GHS/HighTec deltas, G3M/G4MH
├── qualification/
│   └── TCL_PLAN.md            # ISO 26262-8 Clause 11 qualification blueprint
└── scripts/
    ├── check-env.sh           # Verify host toolchain & disk capacity
    └── sync-upstream.sh       # Opt-in clone & symlink wiring for LLVM 22 / rustc
```

## Quickstart

Verify host tools, validate all LLVM 22 TableGen definitions (`TriCore.td` and `RH850.td`), and run the full Rust test suite including the live `qemu-system-tricore` TC37x execution smoke test:

```bash
make all
```

Individual targets:

```bash
make check-env            # Check rustc, clang/lld, llvm-tblgen 22, qemu-system-tricore
make verify-tblgen        # Run 7 llvm-tblgen codegen checks for TriCore & RH850
make test                 # Run all workspace tests (offline, zero external crate deps)
make qemu-smoke           # Run TriCore ELF execution smoke tests on QEMU tc37x
make install-toolchain    # Stage turnkey toolchain + 4-target sysroots in build/toolchain
make test-cargo-example   # Build examples/cargo-nostd-demo via real cargo build
make package-release      # Build reproducible release archive + SHA-256 manifest
```

## Wiring Upstream LLVM 22 & `rustc`

Upstream `llvm-project` and `rust-lang/rust` are intentionally not vendored in this repository. When you have ~40+ GB of free disk space and are ready to build the full cross-compiler:

```bash
./scripts/sync-upstream.sh           # Dry-run: prints clone & symlink plan
./scripts/sync-upstream.sh --confirm # Clones pinned LLVM 22 & rustc into upstream/
```

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ROADMAP.md](docs/ROADMAP.md) for the full design and milestone plan.
