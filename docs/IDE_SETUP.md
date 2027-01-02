# RustAuto IDE, Linting, and Formatting Setup Guide

RustAuto bundles a complete set of IDE, static analysis, and formatting tools in every self-contained toolchain install (`build/toolchain` or `~/.local/rustauto/toolchains/<version>` with an active `~/.local/rustauto/current` symlink), eliminating manual sysroot or toolchain overrides for TriCore and RH850 firmware projects.

## Bundled IDE & Developer Tools

When you install RustAuto via `./scripts/install-toolchain.sh --link`, the installer verifies `MANIFEST.sha256`, atomically installs into `~/.local/rustauto/toolchains/<version>`, updates `~/.local/rustauto/current`, and links both `rustauto-<version>` and `rustauto` in `rustup`. The toolchain prefix includes:

| Component | Path in Toolchain Prefix | Purpose |
| :--- | :--- | :--- |
| `rustauto-up` | `bin/rustauto-up` (also installed persistently at `${RUSTAUTO_HOME}/bin/rustauto-up`) | Native offline toolchain lifecycle manager (`list`, `activate`, `rollback`, `verify`, `uninstall`), project manifest runner (`which`, `run`), and offline archive manager (`install`, `archive`) |
| `rustauto-self-test` | `bin/rustauto-self-test` | Offline toolchain integrity, sysroot, `MANIFEST.sha256`, `SBOM.spdx.json`, and compile-link health verifier |
| `cargo-rustauto-new` | `bin/cargo-rustauto-new` | Offline project scaffolding CLI (`cargo rustauto-new`) generating `.vscode/`, `.clangd`, `.clang-tidy`, `rust-toolchain.toml`, and `.cargo/config.toml` |
| `rustauto-runner` | `bin/rustauto-runner` | Cargo runner and QEMU / remote GDB / external simulator & flasher launcher for TriCore and RH850 ELF32 binaries |
| `rustauto-image` | `bin/rustauto-image` | Deterministic ECU flash image generator (Intel HEX, Motorola S-Record, raw `.bin`) with Flash gap fill and post-link CRC-32 patching |
| `rustauto-size` | `bin/rustauto-size` | Per-region Flash and RAM utilization reporter and CI budget gate (table, JSON, CSV, `--sections`) |
| `rustauto-prof` | `bin/rustauto-prof` | Offline WCET profiler, Chrome Trace Event JSON exporter, folded flamegraph generator, and CI `--budget` gate |
| `rustauto-a2l` | `bin/rustauto-a2l` | Zero-dependency ASAP2 (`.a2l`) calibration synchronizer and CI drift checker against TriCore/RH850 ELF32 DWARF v4/v5 debug info |
| `cargo-rustauto-cov` | `bin/cargo-rustauto-cov` | ISO 26262-6 MC/DC instrumentation, `.profraw` capture/merging, threshold gating, and audit export CLI |
| `rustauto-safety-check` | `bin/rustauto-safety-check` | ISO 26262-8 compiler flag validator (`RUSTC_WRAPPER`, CMake compiler launcher, and automatic `rustauto-cc` wrapper) |
| `rustauto-stack-analyzer` | `bin/rustauto-stack-analyzer` | Static worst-case stack, TriCore CSA frame, and call-graph analyzer for ELF32 binaries |
| `rustauto-cc`, `rustauto-bmhd`, `rustauto-profile`, `rustauto-tricore`, `rustauto-rh850` | `share/rustauto/crates/` | Offline companion crates for C/C++ FFI `build.rs` compilation, AURIX UCB BMHD generation, bare-metal MC/DC profiling, and TriCore/RH850 HAL & `multicore` `SyncBarrier` support |
| `rust-src` | `lib/rustlib/src/rust/library/` | Full `core`, `alloc`, `std`, and `proc_macro` sources for `rust-analyzer` go-to-definition and type inference |
| `rust-analyzer-proc-macro-srv` | `libexec/rust-analyzer-proc-macro-srv` (symlinked in `bin/`) | Procedural macro expansion server automatically discovered by `rust-analyzer` |
| `rust-gdb` | `bin/rust-gdb` | Multi-arch GDB wrapper targeting `gdb-multiarch` by default with `lib/rustlib/etc` search and auto-load paths configured |
| Rust & C++17 GDB pretty-printers | `lib/rustlib/etc/gdb_*.py`, `share/rustauto/bsp/common/rustauto_gdb.py` | Upstream Rust pretty-printers (`gdb_lookup.py`, `gdb_providers.py`, `rust_types.py`) and RustAuto freestanding C++17 container printers (`rustauto-cxx`: `std::vector`, `std::basic_string`, `std::span`, `std::optional`) |
| `clippy-driver` & `cargo-clippy` | `bin/clippy-driver`, `bin/cargo-clippy` | Target-aware Rust static analysis (`cargo clippy`) |
| `rustfmt` & `cargo-fmt` | `bin/rustfmt`, `bin/cargo-fmt` | Canonical Rust code formatting (`cargo fmt`) |
| `clangd` | `bin/clangd` | LLVM 22 C11 / C++17 language server with TriCore and RH850 target awareness |
| `clang-tidy` | `bin/clang-tidy` | LLVM 22 target-aware C11 / C++17 static analyzer (`cert-*`, `bugprone-*`, `clang-analyzer-*`, `cppcoreguidelines-*`, `hicpp-*`) |
| Automotive `clang-tidy` presets | `share/rustauto/clang-tidy/` | Curated `c11-automotive.clang-tidy` and `cpp17-automotive.clang-tidy` presets with `WarningsAsErrors: '*'` |
| `BUILD_METADATA.txt` & `MANIFEST.sha256` | Toolchain root | Release provenance metadata and offline SHA-256 integrity manifest (`--verify`) |
| `run-qkit.py` | `scripts/run-qkit.py` | ISO 26262-8 Clause 11 & Clause 12 Customer Qualification Kit (QKit) runner emitting deterministic `TQR.json`, `TQR.md`, sub-reports, and assessor evidence bundles |
| `verify-traceability.py`, `test-fls-validation.py`, `test-core-alloc.py`, & `audit-target-libs.py` | `scripts/verify-traceability.py`, `scripts/test-fls-validation.py`, `scripts/test-core-alloc.py`, `scripts/audit-target-libs.py` | Staged ISO 26262-8 traceability, FLS conformance, `#![no_std]` `core`/`alloc`, and Clause 12 target-library validation runners backed by `share/rustauto/validation/` |
| `rlink-to-ld.py` & `lsl-to-ld.py` | `scripts/rlink-to-ld.py`, `scripts/lsl-to-ld.py` | Linker script translators converting Renesas CC-RH `rlink` `.sub` files and TASKING `.lsl` files to LLD GNU `.ld` scripts |
| `clang-tidy-report.py` | `scripts/clang-tidy-report.py` | Parallel `clang-tidy` wrapper emitting SARIF 2.1.0, ISO 26262-6 compliance matrices, and deviation registers |
| `clippy-report.py` | `scripts/clippy-report.py` | Offline `cargo clippy` compliance runner emitting SARIF 2.1.0, ISO 26262-6 / Safety-Critical Rust / FLS compliance matrices, and `#[allow]`/`#[expect]` deviation registers |
| `cargo-stack-check.sh` & `verify-tricore-flash-elf.py` | `scripts/cargo-stack-check.sh`, `scripts/verify-tricore-flash-elf.py` | Post-link strict stack-budget Cargo runner and TriCore TC3xx/TC4xx multi-core Flash ELF32 / UCB BMHD verifier |

For full CLI flags, environment variables, and `rustauto-cc` build-script usage, see [docs/CLI_REFERENCE.md](CLI_REFERENCE.md).

## 1. Install, Pin, and Manage Versioned Toolchains

```bash
tar -xzf rustauto-0.4.0-linux-x86_64-full.tar.gz
cd rustauto-0.4.0-linux-x86_64
./scripts/install-toolchain.sh --link
```

This installs side-by-side into `~/.local/rustauto/toolchains/0.4.0`, installs the persistent manager binary at `${RUSTAUTO_HOME:-$HOME/.local/rustauto}/bin/rustauto-up`, updates `~/.local/rustauto/current -> toolchains/0.4.0`, and links both `rustauto-0.4.0` and `rustauto` in `rustup`. Add `${HOME}/.local/rustauto/bin` and `${HOME}/.local/rustauto/current/bin` to `PATH`, after which you can delete the extracted archive and manage multiple qualified releases independently with `rustauto-up`:

```bash
export PATH="${HOME}/.local/rustauto/bin:${HOME}/.local/rustauto/current/bin:${PATH}"

# List installed versions and active marker
rustauto-up list

# Verify installed files against MANIFEST.sha256
rustauto-up verify          # Active version (or pass <version>)

# Switch active release or roll back to the previous active release
rustauto-up activate 0.3.0
rustauto-up rollback

# Cleanly remove a retired release and unlink rustauto-<version>
rustauto-up uninstall 0.3.0

# Export a verifiable offline bundle or install one on an air-gapped workstation
rustauto-up archive 0.4.0 --output rustauto-0.4.0-offline.tar.gz
rustauto-up install rustauto-0.4.0-offline.tar.gz --link
```

Pin each repository to a qualified RustAuto release by checking in `rust-toolchain.toml` (for Cargo and `rust-analyzer`, included in `examples/cargo-nostd-demo`, `examples/cargo-std-demo`, and `examples/cargo-c-ffi-demo`) and/or `rustauto.toml` (for `rustauto-up which` and `rustauto-up run`):

```toml
[toolchain]
channel = "rustauto-0.4.0"
```

With `rust-toolchain.toml` present, plain `cargo build`, `cargo clippy`, `cargo fmt`, and `rust-analyzer` select the pinned `rustauto-0.4.0` release automatically without `+rustauto` overrides. For C/C++ or scripted workflows, `rustauto-up which <tool>` and `rustauto-up run <tool> [args...]` walk ancestor directories for `rustauto.toml` (`version = "0.4.0"`) and fall back to `rust-toolchain.toml` (`channel = "rustauto-0.4.0"`).

If you install to a custom prefix (for example `/opt/rustauto`), pass `--prefix /opt/rustauto --link rustauto`, add `/opt/rustauto/bin` to `PATH`, or export `RUSTAUTO_TOOLCHAIN_DIR=/opt/rustauto`. Example `.vscode/settings.json` files resolve `clangd` from `PATH` and query drivers via `${env:RUSTAUTO_TOOLCHAIN_DIR}/bin/clang*`.

## 2. VS Code Setup (`rust-analyzer` + `clangd`)

Install the standard VS Code extensions:
- **rust-analyzer** (`rust-lang.rust-analyzer`)
- **clangd** (`llvm-vs-code-extensions.vscode-clangd`)

Generate a ready-to-use workspace offline with `cargo rustauto-new` (automatically creates `.vscode/settings.json`, `rust-toolchain.toml`, `.cargo/config.toml` with `runner = "rustauto-runner"`, plus `.clangd` and `.clang-tidy` for C/C++ templates):

```bash
# #![no_std] Rust firmware (TriCore / RH850)
cargo rustauto-new my-nostd-app --template nostd --target tricore-tc162-unknown-none-eabi

# Target std + panic=unwind Rust firmware
cargo rustauto-new my-std-app --template std --target tricore-tc162-unknown-rustauto-eabi

# Mixed Rust + C11/C++17 FFI firmware (with rustauto-cc build.rs, .clangd, and .clang-tidy)
cargo rustauto-new my-ffi-app --template c-ffi --target tricore-tc162-unknown-none-eabi

# Standalone C11/C++17 CMake firmware (with CMake toolchain wiring, .clangd, and .clang-tidy)
cargo rustauto-new my-cpp-app --template cmake-cpp --target tricore-tc162-unknown-none-eabi

# AUTOSAR Classic SWC CMake firmware (enables -DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON in CMakePresets.json)
cargo rustauto-new my-autosar-swc --template autosar-swc --target tricore-tc18-unknown-none-eabi

# Multi-crate Cargo workspace (host-testable core library + bare-metal firmware crate(s))
cargo rustauto-new my-ecu-ws --template workspace --target tricore-tc162-unknown-none-eabi
cargo rustauto-new my-mc-ws --template workspace --target tricore-tc18-unknown-none-eabi --cores 2
```

### Minimal `.vscode/settings.json` for `#![no_std]` Rust Firmware

```json
{
  "rust-analyzer.cargo.target": "tricore-tc162-unknown-none-eabi",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true
}
```

Key notes:
- Change `"rust-analyzer.cargo.target"` to match your MCU (`tricore-tc162-unknown-none-eabi`, `tricore-tc18-unknown-none-eabi`, `rh850-g3m-unknown-none-eabi`, `rh850-g4mh-unknown-none-eabi`, `rh850-g3m-unknown-none-ccrh`, or `rh850-g4mh-unknown-none-ccrh`).
- Keep `"rust-analyzer.cargo.allTargets": false` and `"rust-analyzer.check.allTargets": false` on `#![no_std]` targets so `rust-analyzer` does not attempt to build host unit-test harnesses.
- `rust-analyzer` automatically resolves `core`, `alloc`, and proc-macros from the linked `rustauto` sysroot (`lib/rustlib/src/rust/library` and `libexec/rust-analyzer-proc-macro-srv`) with zero manual sysroot overrides.

### Multi-Crate Workspace Settings (`--template workspace`)

When separating hardware-independent logic (`crates/core` using `#![cfg_attr(not(test), no_std)]`) from bare-metal MCU entry points (`crates/firmware`, or per-core `crates/core0`/`crates/core1` with `--cores N`), omit `"rust-analyzer.cargo.target"` so `rust-analyzer` analyzes `crates/core` on the host with unit tests enabled:

```json
{
  "rust-analyzer.cargo.allTargets": true,
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": true,
  "rust-analyzer.check.workspace": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true
}
```

Key notes:
- Root `Cargo.toml` sets `default-members = ["crates/core"]` and `.cargo/config.toml` omits `[build] target`, so plain `cargo test` executes host unit tests immediately.
- `"rust-analyzer.check.workspace": false` prevents `rust-analyzer` from running host checks against the `#![no_std]` firmware member crates, while the generated `.vscode/tasks.json` (`RustAuto: Build Debug`, `RustAuto: Clippy (Firmware)`) and Cargo aliases (`cargo build-fw`, `cargo clippy-fw`, `cargo run-fw`) check and build the firmware crates for the MCU target.

## 3. `clangd` Setup for C11 / C++17 Firmware

For CMake projects (`examples/cmake-cpp-demo`), `CMakeLists.txt` enables `CMAKE_EXPORT_COMPILE_COMMANDS ON` unconditionally so configuring with any bundled toolchain file in `cmake/` generates `build/compile_commands.json` automatically:

```bash
cmake -S examples/cmake-cpp-demo -B examples/cmake-cpp-demo/build \
  -DCMAKE_TOOLCHAIN_FILE=cmake/tricore-rustauto.cmake
```

For Cargo `build.rs` C/C++ FFI projects (`examples/cargo-c-ffi-demo`), `rustauto-cc` exports `target/rustauto/compile_commands.json` when `.export_compile_commands(true)` is enabled on `Build` (or when `RUSTAUTO_EXPORT_COMPILE_COMMANDS=1` is set in the environment). Point `.clangd` at that directory so `clangd` always uses the exact target, CPU, ABI, include, and define flags from `build.rs`:

```yaml
CompileFlags:
  CompilationDatabase: target/rustauto
```

## 4. Automotive Safety Lints & Formatting

Safety-critical `#![no_std]` projects should enable the documented `[lints.clippy]` preset from `qualification/SAFETY_MANUAL.md`:

```toml
[lints.clippy]
panic = "deny"
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
undocumented_unsafe_blocks = "deny"
```

Run target-aware linting and formatting locally and in CI using the pinned `rust-toolchain.toml` release (no `+rustauto` override required when `rust-toolchain.toml` is present):

```bash
# Verify formatting
cargo fmt --check

# Run Clippy with the automotive safety preset on TriCore TC1.8
cargo clippy --offline --target tricore-tc18-unknown-none-eabi -- -D warnings

# Run Clippy on RH850 G4MH
cargo clippy --offline --target rh850-g4mh-unknown-none-eabi -- -D warnings
```

### C11 / C++17 Static Analysis (`clang-tidy`)

RustAuto ships `bin/clang-tidy` alongside curated presets (`c11-automotive.clang-tidy` and `cpp17-automotive.clang-tidy` in `cmake/clang-tidy/` and `<prefix>/share/rustauto/clang-tidy/`) and an opt-in CMake helper (`cmake/rustauto-clang-tidy.cmake`, automatically included by `cmake/tricore-rustauto.cmake` and `cmake/rh850-rustauto.cmake`).

#### CMake Firmware Projects (`examples/cmake-cpp-demo`)

Static analysis is off by default so incremental builds pay zero AST-parsing cost. Opt in with `-DRUSTAUTO_ENABLE_CLANG_TIDY=ON` to run `clang-tidy` against `compile_commands.json` and export both plain-text (`.clang-tidy.txt`) and SARIF 2.1.0 (`.clang-tidy.sarif`) reports:

```bash
# TriCore TC1.6.2 (tc37x) or TC1.8 (tc49x)
cmake -S examples/cmake-cpp-demo -B examples/cmake-cpp-demo/build-tc49x \
  -DCMAKE_TOOLCHAIN_FILE=cmake/tricore-rustauto.cmake \
  -DRUSTAUTO_CPU=tc49x \
  -DRUSTAUTO_ENABLE_CLANG_TIDY=ON \
  -DCMAKE_BUILD_TYPE=Release
cmake --build examples/cmake-cpp-demo/build-tc49x --target dsp_c_clang_tidy cmake_cpp_demo.elf_clang_tidy

# RH850 G4MH
cmake -S examples/cmake-cpp-demo -B examples/cmake-cpp-demo/build-g4mh \
  -DCMAKE_TOOLCHAIN_FILE=cmake/rh850-rustauto.cmake \
  -DRUSTAUTO_CPU=rh850g4mh \
  -DRUSTAUTO_ENABLE_CLANG_TIDY=ON \
  -DCMAKE_BUILD_TYPE=Release
cmake --build examples/cmake-cpp-demo/build-g4mh --target dsp_c_clang_tidy cmake_cpp_demo.elf_clang_tidy
```

#### Mixed Rust + C/C++ Cargo FFI Projects (`examples/cargo-c-ffi-demo`)

Run `clang-tidy` using the starter `.clang-tidy` file next to `cargo clippy` in one CI pipeline:

```bash
# Check Rust #![no_std] code
cargo clippy --offline --manifest-path examples/cargo-c-ffi-demo/Cargo.toml \
  --target tricore-tc162-unknown-none-eabi -- -D warnings

# Check C11 and C++17 FFI sources with the bundled TriCore target flags
~/.local/rustauto/current/bin/clang-tidy \
  --config-file=examples/cargo-c-ffi-demo/.clang-tidy \
  examples/cargo-c-ffi-demo/csrc/sensor_c.c \
  -- --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c11 -ffreestanding -Iexamples/cargo-c-ffi-demo/csrc

~/.local/rustauto/current/bin/clang-tidy \
  --config-file=examples/cargo-c-ffi-demo/.clang-tidy \
  examples/cargo-c-ffi-demo/csrc/ctrl_cpp.cpp \
  -- --target=tricore-unknown-none-eabi -mcpu=tc37x -std=c++17 -fno-exceptions -fno-rtti -ffreestanding -Iexamples/cargo-c-ffi-demo/csrc
```

> **Rule coverage note**: Upstream `clang-tidy` covers SEI CERT C, SEI CERT C++, and many AUTOSAR C++14 rules, but does **not** provide full ISO 26262-6 MISRA C:2012 certification coverage (such as the MISRA C:2012 essential type model, system-wide cross-TU linkage checks, or formal compliance matrices). See `qualification/SAFETY_MANUAL.md` for the detailed guideline traceability table and MISRA C:2012 coverage boundary.

## 5. Debugger & Vendor IDE Setup

`cargo rustauto-new` generates starter debug configurations for all six supported debugger families via `--debuggers <LIST>` (default: `all`; accepts `trace32`, `gdb`, `ude`, `winidea`, `csplus`, `e2studio`, `all`, or `none`):

| `--debuggers` Key | Debugger / Vendor IDE | Generated Files | Targets |
| :--- | :--- | :--- | :--- |
| `trace32` | Lauterbach TRACE32 | `debug.cmm` | TriCore & RH850 |
| `gdb` | GDB / `gdb-multiarch` | `.gdbinit` (loads RustAuto Python decoders) | TriCore & RH850 |
| `ude` | PLS UDE | `debug.wsx` | TriCore & RH850 |
| `winidea` | TASKING winIDEA (`iC7mini`) | `debug.xjrf` | TriCore & RH850 |
| `csplus` | Renesas CS+ for CC | `debug_csplus.mtpj`, `debug_csplus.py` | RH850 |
| `e2studio` | Renesas e2 studio | `debug-e2studio.launch` | RH850 |

### RH850 QEMU Onboarding & VS Code F5 Debugging (`--board qemu`)

Single-core RH850 projects (`nostd`, `std`, `c-ffi`, `cmake-cpp`, `autosar-swc`, and `workspace`) default to `--board qemu` for zero-hardware onboarding with `qemu-system-rh850` (machine `rh850-u2b`, CPU `g4mh2`):

```bash
cargo rustauto-new my-rh850-app \
  --target rh850-g4mh-unknown-none-eabi \
  --template nostd
cd my-rh850-app
cargo run --offline
```

1. `cargo rustauto-new` writes `runner = "rustauto-runner --cpu rh850g4mh"` in `.cargo/config.toml` and maps RustAuto RH850 CPU names (`rh850g4mh`, `rh850g4mh-fxu`, `rh850g3m`, `rh850g3kh`) to `qemu-system-rh850` automatically.
2. Open the project in VS Code and press **F5**. The generated `.vscode/tasks.json` launches `rustauto-runner --cpu rh850g4mh --gdb 1234 <elf>` in the background (waiting for `[rustauto-runner] Starting` / `[rustauto-runner] Attach with:`), and `.vscode/launch.json` attaches `gdb-multiarch` to `localhost:1234` with breakpoints at `rust_main` (or `main`) and `_halt`.
3. If `qemu-system-rh850` is not on `PATH` or in `~/bin/qemu-system-rh850`, set `QEMU_RH850=/path/to/qemu-system-rh850` (or `RUSTAUTO_QEMU_RH850_BIN=/path/to/qemu-system-rh850`), or switch to `--board iss` (Renesas CS+ ISS) or `--backend e2-gdb` (Renesas E2).
4. For CMake C11/C++17 RH850 builds targeting QEMU, configure with `-DCMAKE_TOOLCHAIN_FILE=cmake/rh850-rustauto.cmake -DRUSTAUTO_BOARD=qemu` and run the resulting ELF via `rustauto-runner`.

### Renesas CS+ Setup (`csplus`)

Scaffold an RH850 project with Renesas CS+ files using `--board iss` (for the RH850 Instruction Set Simulator) or `--board silicon` (for an RH850 E2 Emulator):

```bash
cargo rustauto-new my-rh850-app \
  --target rh850-g4mh-unknown-none-eabi \
  --template nostd \
  --board iss \
  --debuggers csplus,gdb
```

1. Build the ELF offline (`cargo build --offline`), or translate an existing CC-RH linker script with `python3 scripts/rlink-to-ld.py`.
2. Open `debug_csplus.mtpj` in **Renesas CS+ for CC** (configured for `RH850 Simulator (ISS)` under `--board iss` or `RH850 E2 Emulator` under `--board silicon`).
3. Run `debug_csplus.py` from the CS+ Python Console (or headlessly via `CubeSuite+.exe /ps debug_csplus.py`) to connect, load the ELF with DWARF symbols, set breakpoints at the entry symbol and `_halt`, and dump key RH850 registers (`r3`, `r4`, `r5`, `r10`, `r30`, `r31`, `pc`, `psw`).

### Renesas e2 studio Setup (`e2studio`)

Scaffold an RH850 project with a Renesas e2 studio GDB hardware debugging launch configuration:

```bash
cargo rustauto-new my-rh850-e2 \
  --target rh850-g4mh-unknown-none-eabi \
  --template nostd \
  --board silicon \
  --debuggers e2studio,gdb
```

1. Import `debug-e2studio.launch` in **Renesas e2 studio** via **Run -> Debug Configurations -> Renesas GDB Hardware Debugging**.
2. Verify the target device (`R7F701587` for G3M or `R7F702544` for G4MH), ELF path, and GDB server port (`localhost:61234`, backed by `e2-server-gdb`).
3. For command-line batch or interactive runs against `e2-server-gdb`, invoke `rustauto-runner --backend e2-gdb` (or set `RUSTAUTO_E2_SERVER_BIN` / `RUSTAUTO_E2_GDB_TARGET`).

## 6. Importing Existing Vendor IDE Projects (`--from-ide`)

Teams migrating existing C/C++ firmware from **Infineon AURIX Development Studio (ADS)**, **HighTec**, **Renesas e2 studio**, or **Renesas CS+** can import projects offline in one command without modifying the original vendor directory:

```bash
# Auto-detect and import an Infineon ADS or HighTec Eclipse CDT project
cargo rustauto-new migrated-tricore --from-ide /path/to/ads-project

# Select a specific build configuration and preview warnings before writing files
cargo rustauto-new migrated-tricore --from-ide /path/to/hightec-project --config Release --dry-run

# Import a Renesas CS+ .mtpj project (or e2 studio directory) for RH850
cargo rustauto-new migrated-rh850 --from-ide /path/to/project/BodyCtrl.mtpj
cargo rustauto-new migrated-e2 --from-ide /path/to/e2studio-project --ide e2studio
```

| Flag | Description |
| :--- | :--- |
| `--from-ide <PATH>` | Source vendor IDE project directory (`.project`/`.cproject`) or CS+ `.mtpj` file (read-only; never modified) |
| `--ide <KIND>` | Override IDE auto-detection: `auto` (default), `ads`, `hightec`, `e2studio`, or `csplus` |
| `--config <NAME>` | Build configuration / build mode to extract from multi-configuration projects |
| `--allow-external-root <DIR>` | Approve an external host directory outside the source project root for sibling SDK includes, external linker scripts, and Eclipse linked resources (repeatable) |
| `--dry-run` | Preview detected target, CPU, and migration warnings without writing files to `<DEST>` |
| `-t, --target` / `--cpu` | Override detected MCU-to-target mapping when a derivative string is ambiguous or custom |

### What `--from-ide` Generates

1. Copies non-excluded C/C++/ASM sources and headers into `<DEST>/imported/` (honoring Eclipse CDT `excluding` filters and CS+ `Exclude` flags).
2. Generates `CMakeLists.txt`, `CMakePresets.json`, `Cargo.toml`, `.cargo/config.toml`, `rust_dsp/*`, `.vscode/*`, `.clangd`, `.clang-tidy`, and matching debugger configs (`debug.cmm`, `.gdbinit`, `debug.wsx`, `debug.xjrf`, plus `debug_csplus.mtpj`/`debug_csplus.py` and `debug-e2studio.launch` for RH850).
3. Translates common TASKING, HighTec GCC, and Renesas CC-RH compiler/linker flags into RustAuto Clang/LLD equivalents.
4. Copies referenced `.lsl`, `.sub`, or `.ld` linker scripts into `<DEST>/linker/` and automatically invokes `scripts/lsl-to-ld.py` or `scripts/rlink-to-ld.py` when Python is available (or records the exact manual translation command in `IMPORT_REPORT.md` and next-steps output).
5. Emits a deterministic `IMPORT_REPORT.md` documenting every transferred setting, unmapped vendor flag, missing/unresolved linked Eclipse resource, and proprietary `#pragma` / intrinsic usage requiring manual review (C sources are never rewritten automatically).

