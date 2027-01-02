# RustAuto CLI & Companion Crate Reference

Every self-contained RustAuto toolchain installation (`~/.local/rustauto/current` or a custom `--prefix <dir>`) ships eleven host developer CLIs in `<prefix>/bin/` (with `rustauto-up` also installed persistently at `${RUSTAUTO_HOME}/bin/rustauto-up`) and three companion crates in `<prefix>/share/rustauto/crates/`. All tools and examples below operate **100% offline** with zero external network dependencies.

## Shipped Host CLIs (`<prefix>/bin/`)

| Binary | Cargo Subcommand | Purpose |
| :--- | :--- | :--- |
| `rustauto-up` | — | Persistent toolchain lifecycle manager (`list`, `activate`, `rollback`, `verify`, `uninstall`), project manifest runner (`which`, `run`), and offline bundle manager (`install`, `archive`) |
| `rustauto-self-test` | — | Verify toolchain prefix binaries, sysroots, multilibs, `MANIFEST.sha256`, `SBOM.spdx.json`, and compile-link health |
| `cargo-rustauto-new` | `cargo rustauto-new` | Offline project scaffolding for `nostd`, `std`, `c-ffi`, `cmake-cpp`, `autosar-swc`, `multicore`, and `workspace` across all 10 targets, 4 board profiles, and 6 debugger configs |
| `rustauto-runner` | `cargo run` (via `.cargo/config.toml`) | Execute TriCore & RH850 ELF32 images on QEMU, remote GDB, or external simulators and flashers |
| `rustauto-image` | — | Deterministic ECU flash image generator (Intel HEX I32HEX, Motorola S-Record S19/S28/S37, raw `.bin`) with Flash gap fill and post-link CRC-32 patching |
| `rustauto-size` | — | Per-region Flash and RAM utilization reporter and CI budget gate for TriCore and RH850 ELF32 binaries (table, JSON, CSV, `--sections`) |
| `cargo-rustauto-cov` | `cargo rustauto-cov` | ISO 26262-6 MC/DC instrumentation, `.profraw` capture/merging, threshold gating, and audit export |
| `rustauto-safety-check` | `RUSTC_WRAPPER` / compiler launcher | ISO 26262-8 compiler flag validator for `rustc`, `clang`, and `clang++` plus target-spec verification |
| `rustauto-stack-analyzer` | — | Static worst-case stack, TriCore CSA frame, and call-graph analyzer for ELF32 binaries |
| `rustauto-prof` | — | Offline execution-time profiler, WCET reporter, Chrome Trace JSON exporter, folded flamegraph generator, and CI `--budget` checker |
| `rustauto-a2l` | — | Zero-dependency ASAP2 (`.a2l`) ECU calibration synchronizer and CI drift checker for TriCore and RH850 ELF32 binaries (with `/include` graph and multi-ELF support) |

Ensure `${RUSTAUTO_HOME}/bin` and `<prefix>/bin` are on `PATH` before running the commands below:

```bash
export PATH="${HOME}/.local/rustauto/bin:${HOME}/.local/rustauto/current/bin:${PATH}"
```

## Shipped Helper Scripts (`<prefix>/scripts/`)

Every release tarball and installed toolchain prefix also ships eleven offline helper scripts in `<prefix>/scripts/` (alongside `cli_util.py`, `qemu_util.py`, `elf32_util.py`, and `rustauto_tools/compliance.py`):

| Script | Purpose |
| :--- | :--- |
| `scripts/lsl-to-ld.py` | Translate TASKING Linker Script Language (`.lsl`) files into LLD-compatible GNU `.ld` linker scripts for Infineon AURIX TriCore |
| `scripts/rlink-to-ld.py` | Translate Renesas CC-RH `rlink` `.sub` command files and CLI options into LLD-compatible GNU `.ld` linker scripts for RH850/U2x (see [Section 11](#11-scriptsrlink-to-ldpy)) |
| `scripts/cargo-stack-check.sh` | Reusable post-link strict worst-case stack and CSA verification runner wrapping `rustauto-stack-analyzer` for Cargo and CI |
| `scripts/verify-tricore-flash-elf.py` | Verify TriCore TC3xx/TC4xx multi-core Flash ELF32 layout, UCB BMHD CRC-32, copy/clear tables, and `_start` disassembly |
| `scripts/clang-tidy-report.py` | Parallel `clang-tidy` runner exporting plain-text, SARIF 2.1.0, ISO 26262-6 compliance matrices, and deviation registers (see [Section 8](#8-scriptsclang-tidy-reportpy)) |
| `scripts/clippy-report.py` | Cargo Clippy compliance runner exporting plain-text, SARIF 2.1.0, ISO 26262-6 / FLS compliance matrices, and strict inline `#[allow]`/`#[expect]` deviation registers (see [Section 8b](#8b-scriptsclippy-reportpy)) |
| `scripts/run-qkit.py` | Customer Qualification Kit (QKit) runner for ISO 26262-8 Clause 11 & Clause 12 emitting deterministic `TQR.json`, `TQR.md`, sub-reports, and assessor evidence bundles (see [Section 12](#12-scriptsrun-qkitpy)) |
| `scripts/verify-traceability.py` | Verify bidirectional ISO 26262-8 traceability (`FLS` ↔ `REQ-*` ↔ validation tests ↔ `TQR.json`) in repository or installed-prefix (`--prefix`) mode |
| `scripts/test-fls-validation.py` | Run FLS-mapped `#![no_std]` Rust conformance validation (host differential vs. TriCore QEMU, TC1.8 ELF/DWARF, `panic=abort` traps, stack canary) against `--prefix` or repo |
| `scripts/test-core-alloc.py` | Run custom `#![no_std]` `core`/`alloc` test harness validation suite (host differential vs. TriCore QEMU + negative fail-closed test + TC1.8/RH850 ELF/DWARF) against `--prefix` or repo |
| `scripts/audit-target-libs.py` | Run ISO 26262-8 Clause 12 target-library audit (`compiler_builtins` & `core` subset, symbol hygiene, soft-float vs. hardware DFPU lowering) against `--prefix` or repo |

---

## 1. `rustauto-self-test`

Verifies an installed RustAuto toolchain prefix with zero source-tree dependencies: required host binaries, IDE assets, target sysroot `.rlib` libraries, `rust-src`, Clang multilib runtimes, `MANIFEST.sha256` checksums, SPDX 2.3 `SBOM.spdx.json`, optional `rustup` links, and embedded compile-link smoke checks (`rustc`, `clang`, `clang++`, `lld`).

### Usage

```bash
rustauto-self-test [--toolchain-dir <dir> | --prefix <dir>] [--manifest <path>] [--rustup-toolchain <name>] [--skip-compile-check] [--json]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--toolchain-dir <dir>` | Toolchain prefix to verify (alias: `--prefix`; default: env/exe/home/repo discovery) |
| `--prefix <dir>` | Alias for `--toolchain-dir` |
| `--manifest <path>` | Override `MANIFEST.sha256` path to verify |
| `--rustup-toolchain <name>` | Require a specific `rustup` toolchain link pointing to `<prefix>` |
| `--skip-compile-check` | Skip host compile-link smoke checks (marks compile-link as skipped) |
| `--json` | Emit deterministic JSON report to stdout |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_TOOLCHAIN_DIR` | Fallback toolchain prefix when `--prefix` is omitted and the binary is not invoked from `<prefix>/bin/` |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | All checks passed (warnings may still be emitted) |
| `1` | Toolchain prefix could not be discovered |
| `2` | Invalid command-line arguments |
| `10` | Missing or non-executable required toolchain binary |
| `11` | Missing target sysroot `.rlib` library or `rust-src` file |
| `12` | Missing Clang multilib runtime, linker script, or `multilib.yaml` |
| `13` | `MANIFEST.sha256` checksum or `SBOM.spdx.json` verification failure |
| `14` | Requested `--rustup-toolchain` link verification failure |
| `15` | Host compile-link smoke check failure (`rustc`, `clang`, `clang++`, or `lld`) |

### Offline Examples

```bash
# Verify the active installation and rustup link
rustauto-self-test --rustup-toolchain rustauto

# Fast prefix verification without compile-link smoke tests, formatted as JSON for CI
rustauto-self-test --prefix /opt/rustauto --skip-compile-check --json
```

---

## 2. `cargo-rustauto-new`

Offline project scaffolding CLI for all 10 RustAuto targets (6 `#![no_std]` + 4 `std`), 4 board profiles (`qemu`, `iss`, `silicon`, `ram-hil`), and 6 debugger configs (`trace32`, `gdb`, `ude`, `winidea`, `csplus`, `e2studio`). Generated projects include `.cargo/config.toml` (with `runner = "rustauto-runner"` for QEMU board mode), `rust-toolchain.toml` (auto-pinned to `rustauto-<version>` when `BUILD_METADATA.txt` is present), `.vscode/settings.json`, `.vscode/tasks.json`, `.vscode/launch.json` (with `preLaunchTask` wiring), starter debugger configs (`debug.cmm`, `.gdbinit`, `debug.wsx`, `debug.xjrf`, plus `debug_csplus.mtpj` + `debug_csplus.py` and `debug-e2studio.launch` on RH850 targets), and—for C/C++ templates—`.clangd`, `.clang-tidy`, and (for `cmake-cpp` / `autosar-swc`) `CMakePresets.json`.

### Usage

```bash
cargo rustauto-new <PATH> [OPTIONS]
cargo-rustauto-new <PATH> [OPTIONS]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `<PATH>` | Destination directory for the new project (required) |
| `-t`, `--target <TRIPLE>` | Target triple (default: `tricore-tc162-unknown-none-eabi`, or `tricore-tc162-unknown-rustauto-eabi` for `--template std`) |
| `--template <KIND>` | Starter template: `nostd` (default), `std`, `c-ffi`, `cmake-cpp`, `autosar-swc` (enables `-DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON` in `CMakePresets.json`), `multicore` (`no_std`-only; enables `bringup-flash-smp` and `SyncBarrier` entry points for TriCore `CPU0..5` / RH850 `PE0..3`), or `workspace` (`no_std`-only Cargo workspace with host-testable `crates/core` library and bare-metal `crates/firmware` or per-core `crates/core0..N` members) |
| `--board <MODE>` | Target board profile: `qemu`, `iss` (RH850-only Renesas ISS), `silicon`, or `ram-hil` (default: `qemu` for TriCore, `silicon` for RH850) |
| `--cpu <CPU>` | Override CPU derivative (validated against target catalog) |
| `--cores <N>` | Number of SMP cores to configure in debugger and VS Code files (default: `1`; validated against target CPU core limit) |
| `--name <NAME>` | Override Cargo package / project name (default: `<PATH>` basename) |
| `--prefix <DIR>` | RustAuto toolchain prefix containing `share/rustauto/` (fails closed if directory does not exist) |
| `--toolchain-dir <DIR>` | Alias for `--prefix` |
| `--allow-missing-prefix` | Allow scaffolding even when no installed RustAuto toolchain prefix is found |
| `--rustup-toolchain <NAME>` | Rustup toolchain name written into `rust-toolchain.toml` and `.vscode/settings.json` (default: `rustauto-<version>` from `BUILD_METADATA.txt`, or `rustauto`) |
| `--debuggers <LIST>` | Comma-separated starter debugger configs to emit: `trace32`, `gdb`, `ude`, `winidea`, `csplus`, `e2studio`, `all`, or `none` (default: `all`) |
| `--vendor-crates` | Copy bundled companion crates (e.g., `rustauto-cc`, `rustauto-bmhd`, `rustauto-tricore`, `rustauto-rh850`) into `<PATH>/vendor/` |
| `--from-ide <PATH>` | Import an existing vendor IDE project directory (`.project`/`.cproject`) or Renesas CS+ `.mtpj` file into a hybrid CMake + Cargo RustAuto workspace |
| `--ide <KIND>` | Vendor IDE format for `--from-ide`: `auto` (default), `ads`, `hightec`, `e2studio`, or `csplus` |
| `--config <NAME>` | Build configuration name to select from a multi-configuration vendor IDE project (requires `--from-ide`) |
| `--allow-external-root <DIR>` | Approve an external host directory outside the source project root for vendoring sibling includes, external linker scripts, and Eclipse linked resources (repeatable; requires `--from-ide`) |
| `--dry-run` | Preview vendor IDE import results, target mapping, and warnings without writing files to `<PATH>` (requires `--from-ide`) |
| `--force` | Allow scaffolding into a non-empty directory and overwriting existing files |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_PREFIX` | Toolchain prefix containing `share/rustauto/` (checked when `--prefix` is omitted) |
| `RUSTAUTO_TOOLCHAIN_DIR` | Secondary fallback toolchain prefix containing `share/rustauto/` |
| `HOME` | Used to locate the default `~/.local/rustauto` prefix when no explicit prefix is set |

### Offline Examples

```bash
# Scaffold a #![no_std] TriCore TC1.6.2 firmware project ready for QEMU
cargo rustauto-new my-ecu-app --target tricore-tc162-unknown-none-eabi --template nostd --board qemu

# Scaffold a target-std project with panic=unwind for TriCore TC1.8 RAM-only HIL
cargo rustauto-new tc4d9-std --target tricore-tc18-unknown-rustauto-eabi --template std --board ram-hil

# Scaffold a mixed Rust + C11/C++17 FFI project with vendored rustauto-cc
cargo rustauto-new mixed-ffi --target tricore-tc162-unknown-none-eabi --template c-ffi --vendor-crates

# Scaffold a standalone CMake C11/C++17 firmware project for RH850 G4MH
cargo rustauto-new rh850-cpp --target rh850-g4mh-unknown-none-eabi --template cmake-cpp --board silicon

# Scaffold an AUTOSAR Classic SWC CMake project for TriCore TC1.8
cargo rustauto-new tc4d9-swc --target tricore-tc18-unknown-none-eabi --template autosar-swc --board silicon

# Scaffold a multi-core AURIX or RH850/U2x project with SyncBarrier and bringup-flash-smp
cargo rustauto-new my-mc-ecu --target tricore-tc162-unknown-none-eabi --template multicore --board silicon
cargo rustauto-new my-rh850-mc --target rh850-g4mh-unknown-none-eabi --template multicore --vendor-crates

# Scaffold a Cargo workspace with host-testable core library and single- or multi-core firmware crates
cargo rustauto-new my-ecu-ws --target tricore-tc162-unknown-none-eabi --template workspace --board qemu
cargo rustauto-new my-mc-ws --target tricore-tc18-unknown-none-eabi --template workspace --cores 2 --board silicon

# Import an existing Infineon ADS or HighTec Eclipse CDT TriCore project
cargo rustauto-new migrated-ads --from-ide ./legacy-ads-project --config Release

# Preview importing a Renesas CS+ .mtpj or e2 studio RH850 project without writing files
cargo rustauto-new migrated-csplus --from-ide ./legacy-rh850/BodyCtrl.mtpj --dry-run
cargo rustauto-new migrated-e2 --from-ide ./legacy-e2studio --ide e2studio --target rh850-g4mh-unknown-none-ccrh
```

---

## 3. `rustauto-runner`

Cargo runner and standalone launcher for executing TriCore and RH850 ELF32 images on QEMU (`qemu-system-tricore`), remote GDB servers, or external simulator commands. Scaffolded QEMU projects configure `runner = "rustauto-runner"` in `.cargo/config.toml` so `cargo run --offline --release` executes the built ELF automatically.

### Usage

```bash
rustauto-runner [OPTIONS] <ELF_PATH>
cargo run --offline --release [-- [OPTIONS]]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--backend <BACKEND>` | Execution backend: `qemu`, `gdb`, `external`, `renesas-iss` (alias `iss`), or `e2-gdb` (alias `e2`) (default: `qemu` for TriCore, required for RH850) |
| `--machine <NAME>` | QEMU TriCore machine model (default: `tricore_testboard`) |
| `--cpu <CPU>` | Target/QEMU CPU model (default: `tc37x`) |
| `--smp <N>` | QEMU SMP core count (default: `1`, env: `RUSTAUTO_QEMU_SMP`; passes `-smp <N>` to QEMU when `N > 1`) |
| `--timeout-ms <MS>` | Batch run timeout in milliseconds (default: `5000`; ignored in interactive GDB modes) |
| `--symbol <NAME>` | Halt symbol name to inspect/break at (default: `_halt`) |
| `--gdb [PORT]` | Start QEMU paused for remote GDB attachment (`-gdb tcp::<PORT> -S`, default port `1234`) |
| `--gdb-target <H:P>` | Remote GDB server address for `--backend gdb` |
| `--gdb-bin <PATH>` | GDB executable path or name for `--backend gdb` |
| `--gdb-mode <MODE>` | GDB execution mode: `batch` (default) or `interactive` |
| `--attach` | Attach to a running or pre-flashed target with symbols only (`--backend gdb`; skips `restore`, `set $pc`, mailbox zeroing, and RTT stdin injection) |
| `--no-load` | Alias for `--attach` |
| `--gdb-probe <PROBE>` | GDB server probe profile for `--flash` reset commands: `openocd` (default), `jlink`, or `generic` (env: `RUSTAUTO_GDB_PROBE`) |
| `--gdb-stream` | Use GDB-MI memory reads/writes for `_SEGGER_RTT` console streaming in `--backend gdb` |
| `--rtt-entry-symbol <NAME>` | Post-startup entry symbol for deferred RTT stdin injection in `--backend gdb` (default: `rust_main`, then `main`) |
| `--gdb-poll-ms <MS>` | GDB-MI RTT polling interval in milliseconds for `--gdb-stream` (default: `50`) |
| `--sim-cmd <TEMPLATE>` | External simulator command template for `--backend external` (placeholders: `{elf}`, `{cpu}`, `{halt_symbol}`, `{timeout_ms}`) |
| `--flash` | Opt-in Flash programming mode (default: RAM-only execution). Validates Flash address windows, AURIX BMHD CRC-32/UCB state, and RH850 Option Bytes first |
| `--flasher <FLASHER>` | Flash programming backend for `--flash`: `gdb-load` or `external` (env: `RUSTAUTO_FLASHER`) |
| `--flash-cmd <TEMPLATE>` | External vendor flasher CLI template for `--flash --flasher external` (env: `RUSTAUTO_FLASH_CMD`; placeholders: `{elf}`, `{hex}`, `{srec}`, `{bin}`, `{cpu}`, `{timeout_ms}`; `{hex}`/`{srec}`/`{bin}` are generated deterministically via `rustauto-image`) |
| `--allow-confirmed-ucb` | Allow flashing AURIX UCB blocks with `CONFIRMATION_CONFIRMED` (`0x57B5327F`); blocked by default to prevent permanent debug lockout on physical silicon |
| `-q`, `--quiet` | Suppress target `_SEGGER_RTT` console output (print only the summary) |
| `--no-console` | Alias for `--quiet` |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_RUNNER_BACKEND` | Default execution backend (`qemu`, `gdb`, or `external`) |
| `RUSTAUTO_GDB` | Set to `1`/`true`/`yes` (port `1234`) or a TCP port number to start QEMU with GDB stub |
| `RUSTAUTO_GDB_PORT` | Override default QEMU GDB TCP port when `RUSTAUTO_GDB` is enabled |
| `RUSTAUTO_GDB_TARGET` | Default remote GDB target (`<HOST:PORT>`) for `--backend gdb` |
| `RUSTAUTO_GDB_BIN` | Override GDB executable path for `--backend gdb` |
| `RUSTAUTO_GDB_PROBE` | Default GDB probe profile for `--flash` (`openocd`, `jlink`, or `generic`) |
| `RUSTAUTO_RTT_ENTRY_SYMBOL` | Override post-startup entry symbol for deferred RTT stdin injection |
| `RUSTAUTO_GDB_POLL_MS` | Override GDB-MI RTT polling interval in milliseconds |
| `RUSTAUTO_SIM_CMD` | Default external simulator command template for `--backend external` |
| `RUSTAUTO_FLASHER` | Default flasher backend (`gdb-load` or `external`) when `--flash` is enabled |
| `RUSTAUTO_FLASH_CMD` | Default external flasher CLI template when `--flash --flasher external` is enabled |
| `RUSTAUTO_RENESAS_ISS_BIN` | Override Renesas ISS executable path for `--backend renesas-iss` |
| `RUSTAUTO_E2_SERVER_BIN` | Override `e2-server-gdb` executable path for `--backend e2-gdb` |
| `RUSTAUTO_E2_GDB_TARGET` | Default remote E2 GDB server address (`<HOST:PORT>`) for `--backend e2-gdb` |
| `RUSTAUTO_QEMU_BIN` | Override `qemu-system-tricore` executable path |
| `RUSTAUTO_QEMU_MACHINE` | Default QEMU TriCore machine model |
| `RUSTAUTO_QEMU_CPU` | Default QEMU TriCore CPU model |
| `RUSTAUTO_QEMU_SMP` | Default QEMU SMP core count (integer `>= 1`; passes `-smp <N>` when `> 1`) |
| `RUSTAUTO_QEMU_TIMEOUT_MS` | Default batch run timeout in milliseconds |
| `RUSTAUTO_QEMU_QUIET` | Set to `1`/`true`/`yes` to suppress target RTT console streaming |

### Offline Examples

```bash
# Build and run a scaffolded TriCore project on QEMU via Cargo
cd my-ecu-app
cargo run --offline --release

# Launch QEMU paused on TCP port 3333 for remote GDB debugging
cargo run --offline --release -- --gdb 3333

# Run an RH850 ELF through a remote GDB probe server in batch mode
rustauto-runner --backend gdb --gdb-target 127.0.0.1:2331 --gdb-bin gdb-multiarch target/rh850-g4mh-unknown-none-eabi/release/my-ecu-app

# Run an ELF through an external simulator template
rustauto-runner --backend external --sim-cmd "my-sim --cpu {cpu} --elf {elf} --timeout {timeout_ms}" app.elf

# Opt-in Flash programming via GDB load after pre-flash BMHD/Option Bytes safety validation
rustauto-runner --flash --flasher gdb-load --gdb-target 127.0.0.1:2331 --gdb-bin gdb-multiarch app.elf

# Opt-in Flash programming via an external vendor flasher CLI
rustauto-runner --flash --flasher external --flash-cmd "AurixFlasher -elf {elf}" app.elf

# Validate an ELF32 and flash an auto-generated Intel HEX image with an external flasher
rustauto-runner --flash --flasher external --flash-cmd "aurix-flasher --cpu {cpu} --hex {hex}" app.elf
```

---

## 4. `cargo-rustauto-cov`

Zero-dependency Cargo subcommand for ISO 26262-6 MC/DC coverage collection on bare-metal TriCore and RH850 targets. Builds instrumented ELFs with `-C instrument-coverage=mcdc`, propagates `RUSTAUTO_COV_MODE=mcdc` to `rustauto-cc` build scripts, captures or reassembles LLVM Raw Profile v10 `.profraw` data, merges with `llvm-profdata`, evaluates thresholds, and exports audit reports.

### Usage

```bash
cargo rustauto-cov [OPTIONS]
cargo-rustauto-cov [OPTIONS]
```

### Flags

**Build Options**

| Flag | Description |
| :--- | :--- |
| `--manifest-path <Cargo.toml>` | Path to `Cargo.toml` of the `#![no_std]` crate |
| `--bin <name>` | Binary target to build |
| `--target <triple>` | Target triple (default: `CARGO_BUILD_TARGET`, `.cargo/config.toml`, or `tricore-tc162-unknown-none-eabi`) |
| `--target-profile <profile>` | Target extraction profile: `tc4d9xp`, `tc3xx`, or `rh850-u2b24e` (default: inferred from `--target`) |
| `--features <list>` | Comma-separated Cargo features |
| `--no-default-features` | Disable default Cargo features |
| `--release` | Build in release profile (keeps `-C opt-level=0` for MC/DC) |
| `--toolchain-dir <dir>` | Path to staged RustAuto toolchain (alias: `--prefix`; default: auto-detect) |
| `--prefix <dir>` | Alias for `--toolchain-dir` |

**Execution & Input Options**

| Flag | Description |
| :--- | :--- |
| `--elf <path>` | Use prebuilt instrumented ELF instead of invoking Cargo |
| `--profraw <path>` | Use existing `.profraw` file instead of running target (repeatable) |
| `--profraw-dir <dir>` | Collect all `.profraw` files in directory in lexical order (repeatable) |
| `--reassemble-chunks <path>...` | Reassemble streamed chunk files (or directory) into `.profraw` |
| `--runner <qemu\|gdb\|winidea\|none>` | Target execution backend (default: `qemu`) |
| `--build-only` | Alias for `--runner none` (build and verify `__llvm_prf_*` ELF sections only) |
| `--qemu-bin <path>` | QEMU binary override (default: profile-selected) |
| `--qemu-machine <machine>` | QEMU machine model for `-M` (default: profile-selected) |
| `--qemu-cpu <cpu>` | QEMU CPU model (default: profile-selected) |
| `--gdb-target <host:port>` | Remote GDB server TCP address for `--runner gdb` (default: `RUSTAUTO_GDB_TARGET`) |
| `--gdb-no-load` | Skip writing ELF `PT_LOAD` segments over GDB-RSP (for pre-flashed boards) |
| `--halt-symbol <sym>` | Halt breakpoint symbol (default: `_halt`) |
| `--buf-symbol <sym>` | Profile buffer symbol (default: `g_prof_buf`) |

**winIDEA / Remote GDB Options**

| Flag | Description |
| :--- | :--- |
| `--workspace <path>` | winIDEA `.xjrf` workspace path |
| `--winidea <path>` | winIDEA executable path |
| `--host <ip>` | winIDEA host (default: `127.0.0.1`) |
| `--port <port>` | winIDEA port (default: `5315`) |
| `--mailbox-addr <hex>` | HIL mailbox address (default: profile-selected) |
| `--timeout-ms <ms>` | Remote GDB / HIL execution timeout in milliseconds (default: `5000`) |
| `--no-launch` | Do not launch winIDEA if not already listening |
| `--reboot-flash` | Reset and run target after HIL capture |

**Coverage & Report Options**

| Flag | Description |
| :--- | :--- |
| `--out-dir <dir>` | Output directory for `.profraw`/`.profdata` (default: `target/rustauto-cov`) |
| `--format <fmt>` | Export report format: `html`, `lcov`, `llvm-json`, `cobertura` (repeatable) |
| `--audit-bundle <dir>` | Write merged `.profdata`, exports, `audit-manifest.json`, and `waiver-register.json` to `<dir>` |
| `--min-mcdc <pct>` | Minimum required MC/DC coverage percentage (default: `100.0`) |
| `--min-branch <pct>` | Optional minimum branch coverage percentage |
| `--min-line <pct>` | Optional minimum line coverage percentage |
| `--json` | Print machine-readable JSON report to stdout |
| `--json-out <path>` | Write machine-readable JSON report to file |
| `--justifications <path>` | Load a JSON waiver manifest for justified uncovered MC/DC conditions, branches, or lines (repeatable); gates thresholds on adjusted coverage while keeping raw metrics visible in console output, `--json`/`--json-out`, `audit-manifest.json`, and `waiver-register.json` |
| `--allow-unverified-offline-anchors` | Opt-in flag permitting `source_anchor` waivers when source files are absent on disk during offline `--elf` + `.profraw` analysis (recorded as `"unverified_offline"` in `waiver-register.json`; fails closed by default) |
| `--ignore-filename-regex <re>` | Skip files matching regex in `llvm-cov` report (repeatable) |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_TOOLCHAIN` | Path to staged RustAuto toolchain (used when `--toolchain-dir` is omitted) |
| `RUSTAUTO_COV_MODE` | Set automatically to `mcdc` by `cargo-rustauto-cov` during Cargo builds so `rustauto-cc` instruments C/C++ FFI units |
| `CARGO` | Override `cargo` executable path |
| `CARGO_BUILD_TARGET` | Default target triple when `--target` is omitted (takes precedence over `.cargo/config.toml`) |
| `CARGO_TARGET_<TRIPLE>_RUSTFLAGS` | Target-specific flags merged into `CARGO_ENCODED_RUSTFLAGS` alongside ancestor Cargo config `rustflags` |
| `RUSTFLAGS` | Extra flags appended when building the instrumented binary |
| `RUSTAUTO_GDB_TARGET` | Default remote GDB server TCP address (`<host:port>`) for `--runner gdb` when `--gdb-target` is omitted |
| `HIL_PYTHON` | Python interpreter used by the winIDEA HIL extraction bridge (default: `python3`) |

### Offline Examples

```bash
# Build, run on QEMU tc37x, enforce 100% MC/DC, and write an ISO 26262-6 audit bundle
cargo rustauto-cov \
  --target tricore-tc162-unknown-none-eabi \
  --runner qemu \
  --min-mcdc 100.0 \
  --audit-bundle target/mcdc-audit

# Capture RH850 MC/DC coverage over a remote GDB probe server (J-Link, OpenOCD, Renesas E2, TRACE32)
cargo rustauto-cov \
  --target rh850-g4mh-unknown-none-eabi \
  --runner gdb \
  --gdb-target 127.0.0.1:2331 \
  --min-mcdc 100.0

# Verify RH850 instrumentation sections offline without a simulator
cargo rustauto-cov \
  --target rh850-g4mh-unknown-none-eabi \
  --build-only

# Merge pre-captured hardware .profraw files and emit LCOV + Cobertura reports
cargo rustauto-cov \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --profraw-dir captures/profraw \
  --format lcov --format cobertura \
  --json-out target/cov-summary.json

# Gate 100% adjusted MC/DC offline with approved JSON waivers and emit audit-manifest.json + waiver-register.json
cargo rustauto-cov \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --profraw-dir captures/profraw \
  --justifications waivers/mcdc-waivers.json \
  --allow-unverified-offline-anchors \
  --min-mcdc 100.0 \
  --audit-bundle target/mcdc-audit
```

---

## 5. `rustauto-safety-check`

ISO 26262-8 compiler flag validator and target-specification checker. Acts as a `RUSTC_WRAPPER` for `rustc` and as a `CMAKE_C_COMPILER_LAUNCHER` / `CMAKE_CXX_COMPILER_LAUNCHER` (and automatic `rustauto-cc` wrapper) for `clang` and `clang++`.

### Usage

```bash
rustauto-safety-check --check-specs [--targets-dir <dir>] [--patch <path>]
RUSTC_WRAPPER=rustauto-safety-check cargo build --offline --release --target <target>
rustauto-safety-check <rustc|clang|clang++> <compiler-args...>
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--check-specs` | Verify `targets/*.json` specs against the `rustc` target patch |
| `--targets-dir <dir>` | Target spec directory for `--check-specs` (default: `targets`) |
| `--patch <path>` | `rustc` patch file for `--check-specs` (default: `patches/rust-1.101-rustauto.patch`) |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_SAFETY_PROFILE` | Validation profile: `auto` (default), `debug`, `integration`, or `release` |
| `RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS` | Set to `1` to permit builds with overflow checks disabled |
| `RUSTAUTO_ACK_HOST_ONLY_TARGET` | Set to `1` to acknowledge targets with host-only verification status |
| `RUSTAUTO_AUDIT_MANIFEST` | Single file path to write a JSON validation audit manifest (use for single-invocation commands; mutually exclusive with `RUSTAUTO_AUDIT_MANIFEST_DIR`) |
| `RUSTAUTO_AUDIT_MANIFEST_DIR` | Directory path to write one content-addressed `<compiler_kind>-<sha256_prefix>.json` audit manifest per unique invocation (recommended for Cargo and multi-unit C/C++ builds; shares `.audit.cache.json`; mutually exclusive with `RUSTAUTO_AUDIT_MANIFEST`) |
| `RUSTAUTO_AUDIT_CACHE` | Enable (`1`, default) or disable (`0`) audit manifest caching |

### Offline Examples

Release builds on `#![no_std]` safety targets require `overflow-checks = true` in `[profile.release]` (or `-C overflow-checks=yes`), `--remap-path-prefix`, and `-Z emit-stack-sizes`. Projects scaffolded with `cargo rustauto-new` (and the bundled `examples/cargo-nostd-demo` / `examples/cargo-c-ffi-demo` demos) preconfigure these flags in `Cargo.toml` and `.cargo/config.toml`.

For Cargo workspaces and mixed Rust + C/C++ (`rustauto-cc`) builds, use `RUSTAUTO_AUDIT_MANIFEST_DIR` so concurrent `rustc`, `clang`, and `clang++` invocations never overwrite each other. Clean the directory (`rm -rf target/safety-audit`) before a fresh qualification build so stale manifests from earlier builds are not replayed by `scripts/run-qkit.py --audit-manifest-dir`.

```bash
# Enforce ISO 26262-8 release safety flags in a project preconfigured by `cargo rustauto-new`
rm -rf target/safety-audit
RUSTC_WRAPPER=rustauto-safety-check \
RUSTAUTO_SAFETY_PROFILE=release \
RUSTAUTO_AUDIT_MANIFEST_DIR=target/safety-audit \
  cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# Or pass mandatory release flags explicitly via RUSTFLAGS for an unconfigured project
rm -rf target/safety-audit
RUSTFLAGS="-C overflow-checks=yes --remap-path-prefix=$(pwd)=/src -Z emit-stack-sizes" \
RUSTC_WRAPPER=rustauto-safety-check \
RUSTAUTO_SAFETY_PROFILE=release \
RUSTAUTO_AUDIT_MANIFEST_DIR=target/safety-audit \
  cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# Wrap a standalone Clang invocation directly (single-file manifest)
RUSTAUTO_AUDIT_MANIFEST=target/driver-audit.json \
  rustauto-safety-check clang --target=tricore-unknown-none-eabi -mcpu=tc49x -O2 -ffreestanding -fstack-size-section -ffile-prefix-map=$(pwd)=/src -c driver.c -o driver.o
```

---

## 6. `rustauto-stack-analyzer`

Static worst-case stack-usage, TriCore CSA frame, and call-graph analyzer for TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects and executables.

### Usage

```bash
rustauto-stack-analyzer <elf32> [OPTIONS]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `<elf32>` | Path to ELF32 object or executable (use `--` before paths starting with `-`) |
| `--config <file.json>` | Load JSON analyzer configuration manifest |
| `--entry <sym>` | Add entry-point symbol (repeatable) |
| `--isr <sym>:<prio>` | Add ISR symbol and numeric priority for preemption nesting (repeatable) |
| `--max-stack <bytes>` | Fail if worst-case stack exceeds `<bytes>` |
| `--max-csa <frames>` | Fail if worst-case TriCore CSA frames exceed `<frames>` |
| `--indirect-calls <file>` | Load indirect-call bounds (`caller[@offset]: callee1, callee2`) |
| `--dot <path>` | Write Graphviz DOT call graph to `<path>` |
| `--csv <path>` | Write deterministic CSV audit report to `<path>` |
| `--sarif <path>` | Write deterministic SARIF 2.1.0 audit report to `<path>` |
| `--strict` | Fail on recursion, unresolved indirect calls, unknown frames, or dynamic frames |
| `--no-strict` | Disable strict mode (overrides `strict: true` from `--config`) |
| `--demangle` | Demangle Rust (v0/legacy) and common C++ Itanium symbols in human, JSON, CSV, SARIF, and DOT output (raw symbol names remain used in `--config`, `--entry`, `--isr`, and `--indirect-calls`) |
| `--json` | Emit machine-readable JSON report to stdout |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### JSON Configuration Manifest (`--config <file.json>`)

The JSON manifest root must be an object containing any subset of the ten supported top-level keys below. Unknown keys and type mismatches are rejected with exit code `1`.

| Key | JSON Type | Description | CLI / ELF Precedence |
| :--- | :--- | :--- | :--- |
| `entries` | `string[]` | Entry-point symbol names to analyze | Merged with repeatable `--entry <sym>` flags |
| `isrs` | `{"symbol": string, "priority": u32, "core"?: u8 \| u8[], "cores"?: u8 \| u8[]}[]` | Interrupt service routines, numeric preemption priorities, and optional per-ISR `core`/`cores` bindings | Merged with repeatable `--isr <sym>:<prio>` flags; per-ISR `core`/`cores` merged into `isr_cores` |
| `indirect_calls` | `{"<caller>[@offset]": string[]}` | Allowed target callees for indirect call sites (optional `@offset` in decimal or `0x` hex) | Merged with `--indirect-calls <file>` |
| `stack_overrides` | `{"<symbol>": u64}` | Manual worst-case frame size in bytes (e.g., for hand-written assembly or dynamic `alloca`) | Config-only override; takes precedence over `.stack_sizes` and disassembly |
| `recursion_bounds` | `{"<symbol>": u32}` | Positive maximum recursion depth (`>= 1`) for bounded recursive call cycles (self or mutual recursion) | Config-only; allows bounded cycles to produce deterministic stack/CSA totals and pass `--strict` |
| `isr_cores` | `{"<isr_symbol>": u8 \| u8[]}` | Bind ISR symbols to one or more core IDs (`0..=255` or `"cpu0"`/`"core0"`/`"pe0"`-style names) to tighten multi-core attribution | Config-only; merged with per-ISR `core`/`cores` and `cores.<id>.isrs` |
| `cores` | `{"<core_id>": { "entries"?: string[], "isrs"?: IsrSpec[], "ustack_budget_bytes" \| "max_ustack"?: u64 \| null, "istack_budget_bytes" \| "max_istack"?: u64 \| null, "csa_budget_frames" \| "max_csa"?: u64 \| null }}` | Multi-core per-core entry points, core-local ISRs, and independent user-stack, interrupt-stack, and TriCore CSA budgets | Config-only; overrides per-core ELF budgets for each configured core |
| `max_stack` | `u64 \| null` | Maximum allowed stack usage in bytes | Overridden by `--max-stack`; overrides ELF `.stack` / `__STACK_BEGIN`..`__STACK_END` budget |
| `max_csa` | `u64 \| null` | Maximum allowed TriCore CSA frames | Overridden by `--max-csa`; overrides ELF `.csa` / `__CSA_BEGIN`..`__CSA_END` budget |
| `strict` | `boolean` | Fail on unbounded recursion, unresolved indirect calls, unknown frames, or dynamic stack allocations | Overridden by `--strict` or `--no-strict` |

Example `stack-budget.json`:

```json
{
  "entries": ["_start", "main_loop"],
  "isrs": [
    { "symbol": "can_rx_isr", "priority": 10, "core": 0 },
    { "symbol": "timer_isr", "priority": 20, "cores": [0, 1] }
  ],
  "indirect_calls": {
    "dispatch_cmd": ["handler_a", "handler_b"],
    "driver_poll@0x14": ["can_poll"]
  },
  "stack_overrides": {
    "asm_context_switch": 64
  },
  "recursion_bounds": {
    "tree_walk": 4
  },
  "isr_cores": {
    "dma_done_isr": [1]
  },
  "cores": {
    "0": {
      "entries": ["core0_main"],
      "ustack_budget_bytes": 2048,
      "istack_budget_bytes": 1024,
      "csa_budget_frames": 16
    },
    "1": {
      "entries": ["core1_main"],
      "isrs": [{ "symbol": "core1_tick_isr", "priority": 5 }],
      "max_ustack": 1536,
      "max_csa": 12
    }
  },
  "max_stack": 2048,
  "max_csa": 16,
  "strict": true
}
```

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Analysis passed (or `--help` / `--version` displayed) |
| `1` | File, config, symbol validation, strict, or budget error |
| `2` | Invalid command-line arguments |

### Offline Examples

```bash
# Enforce strict worst-case stack (2048 B) and TriCore CSA (16 frames) budgets with ISR nesting
rustauto-stack-analyzer target/tricore-tc162-unknown-none-eabi/release/my-ecu-app \
  --entry _start \
  --isr can_rx_isr:10 \
  --isr timer_isr:20 \
  --max-stack 2048 \
  --max-csa 16 \
  --strict \
  --sarif target/stack-report.sarif \
  --csv target/stack-report.csv

# Analyze using a JSON configuration manifest and emit machine-readable JSON
rustauto-stack-analyzer app.elf --config stack-budget.json --json
```

---

## 7. `rustauto-up`

Native, zero-dependency RustAuto toolchain manager installed persistently at `${RUSTAUTO_HOME}/bin/rustauto-up` (default `~/.local/rustauto/bin/rustauto-up`) and staged inside each versioned prefix at `<prefix>/bin/rustauto-up`. Operates completely offline after the extracted release archive has been deleted.

### Usage

```bash
rustauto-up [--home <dir>] <command> [options]
```

### Subcommands

| Subcommand | Description |
| :--- | :--- |
| `list` | List installed toolchains under `${RUSTAUTO_HOME}/toolchains/` and mark the active `current` version |
| `activate <version> [--link [name]]` | Atomically swap `${RUSTAUTO_HOME}/current` to `toolchains/<version>`, record `previous`, and update `rustup` links |
| `rollback` | Atomically restore the previously active version recorded in `${RUSTAUTO_HOME}/previous` |
| `verify [version \| --prefix <dir>]` | Verify `MANIFEST.sha256` checksums in pure Rust (parallel SHA-256) for `<version>`, `--prefix <dir>`, or the active toolchain |
| `uninstall <version>` | Remove `${RUSTAUTO_HOME}/toolchains/<version>`, unlink `rustauto-<version>` in `rustup`, and clear stale `current`/`previous` pointers without removing `${RUSTAUTO_HOME}/bin/rustauto-up` |
| `which [--toolchain <ver>] <tool>` | Print the resolved path to `<tool>` in the pinned or active toolchain |
| `run [--toolchain <ver>] <tool> [args...]` | Execute `<tool>` from the pinned or active toolchain with its `bin/` prepended to `PATH` and `RUSTAUTO_TOOLCHAIN_DIR` set |
| `install <archive-or-dir> [--version <ver>] [--prefix <dir>] [--link [name]]` | Verify `MANIFEST.sha256` before modifying any target prefix, atomically install a `.tar.gz`/`.tgz` or extracted archive directory, and update `${RUSTAUTO_HOME}/bin/rustauto-up` |
| `archive [version] --output <path>` | Export an installed version as a verifiable offline `.tar.gz` bundle preserving `BUILD_METADATA.txt`, `SBOM.spdx.json`, and a freshly generated `MANIFEST.sha256` |

### Project Manifest Resolution (`which` and `run`)

When `--toolchain <ver>` is omitted, `rustauto-up which` and `rustauto-up run` walk ancestor directories from the current working directory using the following precedence:

1. `rustauto.toml`: reads `version = "<ver>"` (either top-level or under `[toolchain]`).
2. `rust-toolchain.toml`: reads `channel = "rustauto-<ver>"` under `[toolchain]` (strips the `rustauto-` prefix).
3. Active `${RUSTAUTO_HOME}/current` symlink fallback.

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_HOME` | Root directory for managed toolchains, `bin/rustauto-up`, `current`, and `previous` (default: `${HOME}/.local/rustauto`) |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Command succeeded (or `--help` / `--version` displayed; `run` forwards the child exit code) |
| `1` | Verification, filesystem, manifest, or `rustup` error |
| `2` | Invalid command-line arguments |

### Offline Examples

```bash
# Inspect and verify installed releases after deleting the release tarball
rustauto-up list
rustauto-up verify

# Switch versions or roll back atomically
rustauto-up activate 0.4.0
rustauto-up rollback

# Resolve or execute tools according to project rustauto.toml / rust-toolchain.toml
rustauto-up which clang
rustauto-up run rustc --version
rustauto-up run --toolchain 0.4.0 rustauto-stack-analyzer app.elf --strict

# Export an offline bundle and reinstall it on an air-gapped machine
rustauto-up archive 0.4.0 --output /mnt/usb/rustauto-0.4.0-offline.tar.gz
rustauto-up install /mnt/usb/rustauto-0.4.0-offline.tar.gz --link
```

---

## 8. `scripts/clang-tidy-report.py`

Zero-dependency Python 3 wrapper around `clang-tidy` (also invoked automatically by `cmake/rustauto-clang-tidy.cmake`) that runs parallel per-file analysis with deterministic output ordering and exports plain-text diagnostics, SARIF 2.1.0, ISO 26262-6 compliance matrices (JSON, Markdown, CSV), and combined preset + inline `NOLINT` deviation registers.

### Usage

```bash
python3 scripts/clang-tidy-report.py [OPTIONS] <source>...
python3 scripts/clang-tidy-report.py --self-test
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--clang-tidy <path>` | Path to `clang-tidy` executable (default: `clang-tidy`) |
| `--compiler <path>` | Path to trusted `clang`/`clang++` executable used for header dependency discovery |
| `-p`, `--build-dir <dir>` | Path to build directory containing `compile_commands.json` |
| `--config-file <path>` | Path to `.clang-tidy` configuration file |
| `--checks <filter>` | Check filter expression forwarded to `clang-tidy --checks=<filter>` |
| `--header-filter <regex>` | Regex matching headers to report diagnostics from |
| `--warnings-as-errors <val>` | Value forwarded to `clang-tidy --warnings-as-errors=<val>` |
| `-j`, `--jobs <N>` | Number of parallel `clang-tidy` workers (`0` = auto CPU count, `1` = serial; automatically falls back to serial when `--fix`/`--export-fixes` is passed via `--extra-arg`) |
| `--text <path>` | Write merged plain-text diagnostic report to `<path>` |
| `--sarif <path>` | Write SARIF 2.1.0 JSON report to `<path>` |
| `--taxonomy <path>` | Path to `rule-taxonomies.json` catalog (auto-discovered by default) |
| `--suppressions <path>` | Path to preset suppressions JSON manifest (auto-discovered from `--config-file` by default) |
| `--compliance-matrix <path>` | Write ISO 26262-6 compliance matrix JSON report to `<path>` |
| `--compliance-matrix-md <path>` | Write ISO 26262-6 compliance matrix Markdown report to `<path>` |
| `--compliance-matrix-csv <path>` | Write ISO 26262-6 compliance matrix CSV report to `<path>` |
| `--deviation-register <path>` | Write combined preset + inline `NOLINT` deviation register JSON to `<path>` |
| `--deviation-permits <path>` | Path to version-controlled JSON deviation permit catalog (enforced on its own without requiring `--strict-deviations`) |
| `--as-of-date <YYYY-MM-DD>` | Reference date used to evaluate deviation permit expiry (default: today) |
| `--strict-deviations` | Fail with exit code `1` if any inline `NOLINT` directive lacks a substantive rationale, fails permit validation, or is stale |
| `--extra-arg <arg>` | Additional argument forwarded directly to `clang-tidy` (repeatable) |
| `--compiler-arg <arg>` | Additional compiler flag forwarded to `clang-tidy` after `--` (repeatable) |
| `--self-test` | Run the built-in offline unit self-test and exit |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | All `clang-tidy` invocations and `--strict-deviations` checks passed |
| `1` | `clang-tidy` execution error or `--strict-deviations` violation (or non-zero `clang-tidy` exit code forwarded in input order) |
| `2` | Invalid command-line arguments or no source files provided |

### Offline Examples

```bash
# Run clang-tidy in parallel and export SARIF, compliance matrix, and deviation register
python3 scripts/clang-tidy-report.py \
  --clang-tidy build/toolchain/bin/clang-tidy \
  -p build/cmake-cpp-demo \
  --config-file examples/cmake-cpp-demo/.clang-tidy \
  --sarif build/tidy-report.sarif \
  --compliance-matrix build/compliance-matrix.json \
  --compliance-matrix-md build/compliance-matrix.md \
  --deviation-register build/deviation-register.json \
  --strict-deviations \
  examples/cmake-cpp-demo/src/main.cpp

# Run the built-in offline self-test
python3 scripts/clang-tidy-report.py --self-test
```

---

## 8b. `scripts/clippy-report.py`

Zero-dependency Python 3 wrapper around `cargo clippy --message-format=json` sharing the `scripts/rustauto_tools/compliance.py` report builders with `scripts/clang-tidy-report.py`. Exports deterministic plain-text diagnostics, SARIF 2.1.0 (`runs[].taxonomies`, rule `relationships`, and `inSource` suppressions), ISO 26262-6 / Safety-Critical Rust / FLS compliance matrices (JSON, Markdown, CSV), and combined preset + inline `#[allow]`/`#[expect]` deviation registers.

### Usage

```bash
python3 scripts/clippy-report.py [OPTIONS]
python3 scripts/clippy-report.py --self-test
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--cargo <path>` | Path to `cargo` executable (default: `cargo`) |
| `--target <triple>` | Target triple forwarded to `cargo clippy --target <triple>` (e.g. `tricore-tc18-unknown-none-eabi`, `rh850-g4mh-unknown-none-eabi`) |
| `--manifest-path <path>` | Path to `Cargo.toml` manifest |
| `--offline` | Pass `--offline` to `cargo clippy` |
| `--text <path>` | Write rendered plain-text diagnostic report to `<path>` |
| `--sarif <path>` | Write SARIF 2.1.0 JSON report to `<path>` |
| `--taxonomy <path>` | Path to Rust `rule-taxonomies.json` catalog (auto-discovered from `qualification/clippy/` or `share/rustauto/clippy/` by default) |
| `--suppressions <path>` | Path to preset suppressions JSON manifest (`nostd-automotive.suppressions.json`, auto-discovered by default) |
| `--compliance-matrix <path>` | Write ISO 26262-6 compliance matrix JSON report to `<path>` |
| `--compliance-matrix-md <path>` | Write ISO 26262-6 compliance matrix Markdown report to `<path>` |
| `--compliance-matrix-csv <path>` | Write ISO 26262-6 compliance matrix CSV report to `<path>` |
| `--deviation-register <path>` | Write combined preset + inline `#[allow]`/`#[expect]` deviation register JSON to `<path>` |
| `--deviation-permits <path>` | Path to version-controlled JSON deviation permit catalog (enforced on its own without requiring `--strict-deviations`) |
| `--as-of-date <YYYY-MM-DD>` | Reference date used to evaluate deviation permit expiry (default: today) |
| `--strict-deviations` | Fail with exit code `1` if any inline `#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, or `#![expect(...)]` lacks a substantive rationale, fails permit validation, or is stale |
| `--extra-arg <arg>` | Additional argument forwarded directly to `cargo clippy` (repeatable) |
| `--clippy-arg <arg>` | Additional `rustc`/`clippy-driver` flag forwarded after `--` (repeatable) |
| `--self-test` | Run the built-in offline unit self-test and exit |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | `cargo clippy` and `--strict-deviations` checks passed |
| `1` | `cargo clippy` execution error or `--strict-deviations` violation (or non-zero `cargo clippy` exit code, e.g. `101` on denied lints or compile errors) |
| `2` | Invalid command-line arguments, missing `--manifest-path`, or missing/invalid explicit `--taxonomy`/`--suppressions` file |

### Offline Examples

```bash
# Run Clippy compliance reporting on a #![no_std] TriCore crate with strict suppression auditing
python3 scripts/clippy-report.py \
  --manifest-path examples/cargo-nostd-demo/Cargo.toml \
  --target tricore-tc18-unknown-none-eabi \
  --offline \
  --sarif build/clippy-report.sarif \
  --compliance-matrix build/rust-compliance-matrix.json \
  --compliance-matrix-md build/rust-compliance-matrix.md \
  --compliance-matrix-csv build/rust-compliance-matrix.csv \
  --deviation-register build/rust-deviation-register.json \
  --strict-deviations

# Run the built-in offline self-test
python3 scripts/clippy-report.py --self-test
```

---

## 9. `rustauto-image`

Zero-dependency ECU flash image generator that merges one or more ELF32 (`.elf`), Intel HEX (`.hex`, `.ihex`), Motorola S-Record (`.srec`, `.mot`, `.s19`, `.s28`, `.s37`), and addressed raw binary (`<PATH>@<ADDR>`) inputs and emits bit-for-bit reproducible Intel HEX (`I32HEX`), Motorola S-Record (`S19`, `S28`, `S37`), and raw binary (`.bin`) images without external `objcopy`, Vector HexView, or third-party crates. Supports overlap detection, address remapping, erased-flash gap filling, power-of-two flash-page alignment, constant/header patching, single- or multi-block post-link CRC-32 and CRC-16, pure-Rust FIPS 180-4 SHA-256 hashing, and an external signer hook (direct `Command` execution, never `sh -c`).

### Usage

```bash
rustauto-image [ELF_PATH] [--input <SPEC> ...] [OPTIONS]
rustauto-image diff <LEFT> <RIGHT> [OPTIONS]
rustauto-image verify <IMAGE> [OPTIONS]
```

### Deterministic Pipeline Order

`rustauto-image` executes transformations in a fixed order so CLI and JSON manifest invocations produce identical images:

1. Merge inputs (`[ELF_PATH]`, `--input`)
2. Remap addresses (`--remap` / `image.remaps`)
3. Gap-fill (`--gap-fill` / `image.gap_fills`)
4. Flash-page alignment (`--align` / `image.align`)
5. Patch constants & binary headers (`--patch` / `image.patches`)
6. Compute & patch CRCs (`--crc`, `--crc-*` / `image.crc`, `image.crcs`) and SHA-256 hashes (`--hash` / `image.hashes`)
7. Invoke external signers & patch signatures (`--sign` / `image.signatures`)
8. Clip output address window (`--range`)
9. Emit `.hex`, `.srec`, `.bin`, and `--json` summary

### Flags

| Flag | Description |
| :--- | :--- |
| `[ELF_PATH]` | Optional positional ELF32 binary input |
| `--input <SPEC>` | Add an input image (repeatable): `.elf`, `.hex`/`.ihex`, `.srec`/`.mot`/`.s19`/`.s28`/`.s37`, or addressed raw binary `<PATH>@<ADDR>` |
| `--manifest <PATH>` | Load image settings (`format`, `srec_variant`, `fill_byte`, `remaps`, `gap_fills`, `align`, `patches`, legacy `crc`, multi-block `crcs` with CRC-32/CRC-16, `hashes`, and `signatures`) from a JSON manifest (`schema_version: 1`); explicit CLI flags override or append after manifest entries |
| `--allow-manifest-signers` | Allow external signer commands declared in manifest `image.signatures` (disabled by default for security; explicit CLI `--sign` flags remain unaffected) |
| `--hex <PATH>` | Write Intel HEX (I32HEX) output to `<PATH>` |
| `--srec <PATH>` | Write Motorola S-Record output to `<PATH>` |
| `--bin <PATH>` | Write raw flat binary output to `<PATH>` |
| `--srec-format <FMT>` | S-Record address width: `s19` (16-bit), `s28` (24-bit), or `s37` (32-bit, default) |
| `--width <N>` | Data bytes per HEX/S-Record line (`1..=255` for HEX, `1..=250` for S37; default: `16`) |
| `--range <START..END>` | Restrict output to address window (`<START>..<END>` half-open or `<START>..=<END>` inclusive; `0x` hex or decimal) |
| `--remap <SPEC>` | Remap loaded regions (repeatable): signed delta (`+0x20000000`, `-0x1000`), range mapping (`<START..END>-><TARGET_BASE>`), or key=value (`offset=<DELTA>` or `range=<START..END>,target=<ADDR>`); rejects 32-bit overflow and overlapping regions |
| `--gap-fill <START..END>` | Fill unused Flash bytes within `<START..END>` (or `<START..=END>`) with `--fill-byte` (repeatable) |
| `--align <BYTES>` | Pad each region start down and end up to a power-of-two boundary using `--fill-byte` (hex or decimal, e.g. `256` or `0x100`) |
| `--patch <SPEC>` | Patch explicit hex bytes or a binary file (repeatable): comma-separated `addr=<ADDR>\|symbol=<NAME>,bytes=<HEX>\|file=<PATH>` |
| `--fill-byte <BYTE>` | Fill byte for `--gap-fill`, `--align`, CRC/hash/sign gaps, and `.bin` gaps (default: `0xFF` when transforms, CRCs, hashes, or signers are enabled; `0x00` only for bare `.bin` outputs) |
| `--crc <SPEC>` | Compute and patch a CRC block (repeatable): comma-separated `range=<START..END>,addr=<ADDR>\|symbol=<NAME>[,profile=<PROFILE>][,endian=<little\|big>][,fill=<BYTE>]` |
| `--hash <SPEC>` | Compute a FIPS 180-4 SHA-256 digest (repeatable): comma-separated `[algo=sha256,]range=<START..END>[,addr=<ADDR>\|symbol=<NAME>][,out=<PATH>][,fill=<BYTE>]` |
| `--sign <SPEC>` | Invoke an external signer directly without a shell (repeatable): comma-separated `range=<START..END>,addr=<ADDR>\|symbol=<NAME>,cmd=<PROG>,sig-len=<BYTES>[,arg=<VAL>...][,input=<digest\|raw>][,handoff=<stdin\|file>][,fill=<BYTE>]` |
| `--crc-range <START..END>` | Legacy single-CRC: compute CRC over `<START..END>` (or `<START..=END>`); unpopulated bytes read as `--fill-byte` |
| `--crc-addr <ADDR>` | Legacy single-CRC: write checksum at absolute address `<ADDR>` (requires `--crc-range`) |
| `--crc-symbol <NAME>` | Legacy single-CRC: resolve ELF symbol `<NAME>` and write checksum at its address (requires `--crc-range`) |
| `--crc-algo <ALGO>` | CRC profile: `ieee` (default), `autosar-p4`, `castagnoli`, `mpeg2`, `bzip2`, `crc16-ccitt`, `crc16-xmodem`, or `crc16-modbus` |
| `--crc-endian <ENDIAN>` | Byte order for the checksum value: `little` (default) or `big` |
| `--no-start-address` | Omit the Intel HEX type-05 start linear address record |
| `--a2l-in <PATH>` | Input/template ASAP2 (`.a2l`) file to synchronize against loaded ELF32 input(s) via `rustauto-a2l`; resolves recursive `/include` graphs and shares `RECORD_LAYOUT` definitions across included files |
| `--a2l-out <PATH>` | Write synchronized ASAP2 (`.a2l`) calibration output to `<PATH>`; when `--a2l-in` contains `/include` directives, included files are mirrored at their relative paths under the parent directory of `<PATH>` (use a separate output directory so source includes are not overwritten) |
| `--a2l-sync-types` | Also synchronize mismatched `DATATYPE`, `MATRIX_DIM`, and `BIT_MASK` fields from DWARF metadata |
| `--a2l-strict` | Fail if any referenced A2L symbol is missing, dead-stripped (`0xffffffff`), or type-mismatched |
| `--json` | Emit a deterministic JSON summary of merged inputs, applied `remaps`, `align`, `patches`, `crc`/`crcs`, `hashes`, `signatures`, optional `a2l` sync summary (including `files_processed` and `files_written`), and `outputs` (including every written `.a2l` file) to stdout |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### External Signer Contract (`--sign`)

External signers (HSM, PKCS#11, KMS, or OpenSSL wrappers) are executed directly via `std::process::Command::new(cmd).args(args)` without invoking a shell (`sh -c`).

- **Environment variables** passed to every signer invocation: `RUSTAUTO_SIGN_MODE` (`digest` or `raw`), `RUSTAUTO_SIGN_RANGE`, `RUSTAUTO_SIGN_TARGET`, `RUSTAUTO_SIGN_SIG_LEN`, and `RUSTAUTO_SIGN_DIGEST_HEX` (64-char hex SHA-256 of the signed range).
- **`handoff=stdin` (default)**: Writes the 32-byte SHA-256 digest (`input=digest`) or raw range bytes (`input=raw`) to child `stdin` and reads exact `sig-len` raw signature bytes from child `stdout`.
- **`handoff=file`**: Writes the payload to a private temporary file (`RUSTAUTO_SIGN_INPUT` / `{input}` placeholder in `arg`), expects the signer to write exact `sig-len` raw signature bytes to `RUSTAUTO_SIGN_OUTPUT` / `{output}` placeholder, and deletes temporary files on completion.
- Fails with exit code `1` and a clear diagnostic if the signer exits non-zero or returns a byte count different from `sig-len`.

### Subcommand: `diff`

Compares any two flash images (`ELF32`, Intel HEX, Motorola S-Record, or addressed BIN `<PATH>@<ADDR>`) by physical address using a deterministic two-pointer sweep over sorted regions, eliminating record-layout false positives. Strictly read-only.

| Flag | Description |
| :--- | :--- |
| `<LEFT> <RIGHT>` | Baseline and target flash images (`.elf`, `.hex`/`.ihex`, `.srec`/`.mot`/`.s19`/`.s28`/`.s37`, or `<PATH>@<ADDR>`) |
| `--range <START..END>` | Restrict comparison to address window (`<START>..<END>` or `<START>..=<END>`) |
| `--ignore-range <START..END>` | Exclude an address range from comparison (repeatable, e.g. calibration or timestamp slots) |
| `--fill-byte <BYTE>` | Normalize unpopulated gaps against `<BYTE>` (e.g. `0xFF`) so gap-filled and unfilled images compare cleanly |
| `--compare-entry` | Also compare image entry-point / start linear addresses |
| `--json` | Emit deterministic machine-readable JSON diff report to stdout |
| `-h`, `--help` | Print `diff` subcommand help and exit `0` |

### Subcommand: `verify`

Audits CRC-32 / CRC-16 checksums, FIPS 180-4 SHA-256 digests (embedded and/or sidecar files), and external signatures on an existing flash image without mutating any files.

| Flag | Description |
| :--- | :--- |
| `<IMAGE>` | Primary flash image to verify (`.elf`, `.hex`/`.ihex`, `.srec`/`.mot`/`.s19`/`.s28`/`.s37`, or `<PATH>@<ADDR>`) |
| `--input <SPEC>` | Add an additional image input to merge before verification (repeatable) |
| `--elf <PATH>` | Optional ELF32 symbol source for resolving `symbol=<NAME>` targets (repeatable) |
| `--manifest <PATH>` | Load `fill_byte`, `remaps`, `crc`/`crcs`, `hashes` (confining `out` paths to the manifest directory without `..` traversal or symlinks), and `signatures` (fails closed if any declared signature omits `verify_cmd` or if `--allow-manifest-verifiers` is not passed) from a JSON build manifest |
| `--allow-manifest-verifiers` | Allow external verifier commands declared in manifest `image.signatures[*].verify_cmd` (disabled by default for security) |
| `--remap <SPEC>` | Record address remap for translating ELF32 symbol targets (repeatable) |
| `--fill-byte <BYTE>` | Default fill byte for unpopulated gaps in verified ranges (default: `0xFF`) |
| `--crc <SPEC>` | Verify a CRC-32 or CRC-16 block (repeatable; same `key=value` syntax as forward build) |
| `--crc-range` / `--crc-addr` / `--crc-symbol` / `--crc-algo` / `--crc-endian` | Legacy single-CRC verification flags |
| `--hash <SPEC>` | Verify a FIPS 180-4 SHA-256 digest against embedded bytes and/or a sidecar digest file (repeatable) |
| `--verify-sign <SPEC>` | Invoke an external signature verifier directly without a shell (repeatable; same `key=value` syntax as `--sign`) |
| `--json` | Emit deterministic machine-readable JSON verification report to stdout |
| `-h`, `--help` | Print `verify` subcommand help and exit `0` |

### External Signature Verifier Contract (`verify --verify-sign` / manifest `verify_cmd`)

External signature verifiers are executed directly via `std::process::Command::new(cmd).args(args)` without invoking a shell (`sh -c`). Exit code `0` is treated as valid; any non-zero exit code fails verification cleanly with exit `1`.

- **Environment variables** passed to every verifier invocation: `RUSTAUTO_VERIFY_MODE` (`digest` or `raw`), `RUSTAUTO_VERIFY_RANGE`, `RUSTAUTO_VERIFY_TARGET`, `RUSTAUTO_VERIFY_SIG_LEN`, `RUSTAUTO_VERIFY_DIGEST_HEX`, and `RUSTAUTO_VERIFY_SIG` (path to a private temporary file holding the stored signature bytes).
- **`handoff=stdin` (default)**: Writes the 32-byte SHA-256 digest (`input=digest`) or raw range bytes (`input=raw`) to child `stdin` and passes the stored signature via `RUSTAUTO_VERIFY_SIG` (and `{signature}` / `{sig}` placeholders in `arg`).
- **`handoff=file`**: Writes the payload to `RUSTAUTO_VERIFY_INPUT` (`{input}` placeholder) and the stored signature to `RUSTAUTO_VERIFY_SIG` (`{signature}` / `{sig}` placeholder) inside a private temporary directory removed on completion.

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Image generation succeeded, `diff` found zero differences, `verify` passed all checks, or `--help` / `--version` displayed |
| `1` | Build/decode/I/O error, `diff` found differences, or `verify` failed one or more checks |
| `2` | Invalid command-line arguments |

### Offline Examples

```bash
# Export deterministic Intel HEX, S37, and raw binary images from a TriCore ELF32
rustauto-image target/tricore-tc162-unknown-none-eabi/release/my-ecu-app \
  --hex build/my-ecu-app.hex \
  --srec build/my-ecu-app.srec \
  --bin build/my-ecu-app.bin

# Fill a 64 KiB PFlash window with 0xFF and patch an IEEE 802.3 CRC-32 at symbol __app_crc32
rustauto-image app.elf \
  --range 0x80000000..0x80010000 \
  --gap-fill 0x80000000..0x80010000 \
  --fill-byte 0xFF \
  --crc-range 0x80000000..0x8000FFFC \
  --crc-symbol __app_crc32 \
  --crc-algo ieee \
  --hex app_signed.hex \
  --json

# Remap, align to 256-byte pages, patch header, compute CRC + SHA-256, sign, and sync A2L
rustauto-image \
  --input boot.hex \
  --input app.elf \
  --input cal.bin@0x80020000 \
  --remap +0x20000000 \
  --align 256 \
  --patch symbol=__fw_version,bytes=01020304 \
  --crc profile=autosar-p4,range=0xA0004000..0xA001FFFC,symbol=__app_crc32,endian=little \
  --crc profile=crc16-ccitt,range=0xA0020000..0xA00200FE,addr=0xA00200FE,endian=big \
  --hash algo=sha256,range=0xA0004000..0xA0020000,symbol=__app_sha256,out=build/app.sha256 \
  --sign range=0xA0004000..0xA0020000,symbol=__app_sig,cmd=./sign-hsm.py,sig-len=64,input=digest,handoff=stdin \
  --a2l-in cal/ecu_template.a2l \
  --a2l-out build/ecu_release.a2l \
  --a2l-strict \
  --srec release.srec \
  --json

# Compare an Intel HEX release against a Motorola S-Record baseline, ignoring calibration flash
rustauto-image diff baseline.srec release.hex \
  --ignore-range 0x80020000..0x80021000 \
  --fill-byte 0xFF \
  --json

# Audit all CRCs, SHA-256 digests, and external signatures against the release manifest
rustauto-image verify release.hex \
  --manifest build/release_manifest.json \
  --allow-manifest-verifiers \
  --elf build/my-ecu-app.elf \
  --json
```

---

## 10. `rustauto-size`

Zero-dependency per-region Flash and RAM utilization reporter, ELF32 `.symtab` symbol attribution and cross-build diffing tool, and CI budget gate for TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 binaries. Parses GNU linker-script `MEMORY` blocks (or falls back to board profiles in `bsp/common/ld/targets.json`), accounts for both runtime VMA and Flash LMA placements (such as `.data` and `.pspr_code`), deduplicates aliased symbols and overlapping memory alias regions, handles stripped binaries gracefully with a non-fatal warning, and emits deterministic table, JSON, and CSV reports.

### Usage

```bash
rustauto-size <elf32> [OPTIONS]
rustauto-size diff <old> <new> [OPTIONS]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `<elf32>` | Path to ELF32 executable or object (use `--` before paths starting with `-`) |
| `diff <old> <new>` | Compare baseline `<old>` (ELF32 binary or prior `rustauto-size --json` snapshot) against `<new>` ELF32 (enables section and symbol deltas by default) |
| `--script <path>` | GNU linker script (`.x` / `.ld`) defining `MEMORY` regions |
| `--profile <name>` | Board profile fallback from `bsp/common/ld/targets.json` (`tricore-tc3xx`, `tricore-tc4xx`, `tricore-tc3xx-illd`, `tricore-tc4xx-illd`, `tricore-tc4xx-ram-hil`, `tricore-tc4xx-ram-hil-std`, `rh850-u2x`) |
| `--targets-json <path>` | Override path to `bsp/common/ld/targets.json` for profile fallback |
| `--baseline <path>` | Compare `<elf32>` against a baseline ELF32 binary or prior `rustauto-size` JSON report |
| `--sections` | Include per-section VMA and LMA breakdown grouped under each memory region (or section deltas in diff mode) |
| `--symbols` | Include per-symbol (`.symtab` `STT_FUNC` / `STT_OBJECT` + `STT_FILE` / DWARF `.debug_info` compile-unit names) attribution grouped by region, or symbol deltas (`added`, `removed`, `grown`, `shrunk`) in diff mode |
| `--demangle` | Demangle Rust (v0/legacy) and common C++ Itanium symbols in table, CSV, and JSON reports (JSON snapshots retain the raw `name` field for deterministic diffing alongside `demangled_name` and `crate_name`) |
| `--group-by <MODE>` | Group memory attribution by `region` (default), `crate` (Rust crate name, with `<unknown>` and `<unattributed>` buckets so grouped totals match filtered region totals), or `file` (source unit from `.symtab` `STT_FILE` / DWARF `.debug_info`) |
| `--top <N>` | Limit displayed symbols to the top `<N>` entries (per region in single-ELF mode, or overall in diff mode) |
| `--region <NAME>` | Filter output to one or more specific memory regions (repeatable; exits with code `1` and lists available regions if any name is unknown, and displays both filtered and overall totals in tables) |
| `--max-usage <REGION>:<LIMIT>` | Fail if region usage exceeds `<BYTES>` (supports `K`/`M`/`G` suffixes) or `<PCT>%` (repeatable) |
| `--max-delta <REGION>:<LIMIT>` | Fail if region grows more than `<BYTES>` (e.g. `4K`, `+4096`) or `<PCT>%` relative growth vs `--baseline` / `diff` (repeatable) |
| `--budget <file.json>` | Load JSON region budget manifest (supports both static limits and delta growth limits; fails closed with exit code `1` if `max_delta_bytes` or `max_delta_percent` is configured without `--baseline` / `diff`) |
| `--json` | Emit deterministic JSON report to stdout (single-ELF reports include `snapshot_filters` metadata `{regions?, top?, is_partial}`; partial snapshots with `is_partial: true` are rejected as diff baselines) |
| `--csv` | Emit deterministic CSV report to stdout (region diff CSV includes both `delta_percent` capacity change and `growth_percent` relative growth) |
| `--json-out <path>` | Write deterministic JSON report to `<path>` |
| `--csv-out <path>` | Write deterministic CSV report to `<path>` |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### JSON Budget Manifest (`--budget <file.json>`)

```json
{
  "regions": {
    "PFLASH0": {
      "max_bytes": 2097152,
      "max_percent": 80.0,
      "max_delta_bytes": "4K",
      "max_delta_percent": 2.0
    },
    "DSPR0": "75%",
    "PSPR0": 32768
  },
  "fail_on_unmapped": false
}
```

- `max_delta_bytes` and `max_delta_percent` require `--baseline <path>` or `diff <old> <new>`. Running single-ELF mode with delta rules in `--budget` records a violation for each affected region and exits with code `1`.
- `max_delta_percent` evaluates relative growth (`delta_bytes / old_used_bytes * 100`, matching the `Growth %` column in diff tables and `growth_percent` in diff JSON/CSV; `Cap %` / `delta_percent` shows capacity percentage-point change).
- Single-ELF JSON reports emit a `snapshot_filters` object (`{"is_partial": false}` when unfiltered, plus `regions` and/or `top` when set). Passing a partial snapshot (`is_partial: true`, produced when `--region` omits regions or `--symbols --top` truncates symbols) to `--baseline` or `diff` fails with exit code `1`; unfiltered snapshots (including legacy reports without `snapshot_filters`) continue to work.

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Report succeeded and all configured region budgets passed (or `--help` / `--version` displayed) |
| `1` | Budget or delta breach, unenforced delta budget without baseline, unknown `--region` filter, partial baseline snapshot, file I/O error, ELF validation error, linker-script or JSON parse error |
| `2` | Invalid command-line arguments |

### Offline Examples

```bash
# Print per-region Flash and RAM usage with top 20 symbols for an AURIX TC3xx binary
rustauto-size firmware.elf --script bsp/tricore-tc3xx/memory.x --sections --symbols --top 20

# Compare two ELF32 builds (or a saved JSON snapshot vs new ELF32) and show top symbol deltas
rustauto-size diff main_branch.elf pr_branch.elf \
  --script bsp/tricore-tc3xx/memory.x \
  --top 25 \
  --max-delta PFLASH0:4K \
  --max-delta DSPR0:5%

# Enforce CI static + delta budgets on RH850/U2x against a saved JSON baseline and archive artifacts
rustauto-size rh850_app.elf \
  --script bsp/rh850-u2x/memory.x \
  --baseline baseline/memory.json \
  --symbols \
  --max-usage CFLASH:80% \
  --max-usage LOCAL_RAM:75% \
  --max-delta CFLASH:8K \
  --json-out build/memory.json \
  --csv-out build/memory.csv
```

---

## 11. `rustauto-prof`

Zero-dependency live target-capture and offline execution-time profiler, WCET analyzer, Chrome Trace Event JSON exporter, and folded flamegraph generator for TriCore and RH850 binary span traces (`RAPR` v1) captured with `rustauto-profile::timing::SpanRingBuffer`. Captures live traces from QEMU, remote GDB-RSP servers (TRACE32, J-Link, OpenOCD, Renesas E2), and TASKING winIDEA (`iC7mini`) via the shared `rustauto-capture` crate, reassembles streamed chunk files via `--reassemble-chunks`, resolves function addresses against ELF32 symbol tables via `rustauto-elf`, and supports deterministic CI budget gating via `--budget`.

### Usage

```bash
rustauto-prof [report|check|diff|capture] [TRACE] [OPTIONS]
rustauto-prof diff <OLD> <NEW> [OPTIONS]
```

### Subcommands

| Subcommand | Description |
| :--- | :--- |
| `report <TRACE>` | Analyze a `RAPR` v1 binary trace (or `--reassemble-chunks` input) and emit inclusive + exclusive WCET tables/JSON, Chrome Trace JSON, and/or folded flamegraph stacks (default subcommand) |
| `check <TRACE>` | Evaluate a `RAPR` v1 binary trace (or `--reassemble-chunks` input) against `--budget <FILE>` and/or `--max-delta <FN>:<LIMIT>` and exit with code `1` on any threshold, delta, overflow, or missing-symbol violation |
| `diff <OLD> <NEW>` | Compare baseline `<OLD>` (`RAPR` v1 binary trace or unfiltered `rustauto-prof --json` snapshot) against `<NEW>` trace and emit deterministic table or JSON cycle deltas (optional `--budget` / `--max-delta` regression gating) |
| `capture --elf <PATH>` | Capture a live `RAPR` v1 trace from QEMU, a remote GDB-RSP server, or winIDEA, optionally save it to `--out <PATH>`, and chain directly into report exports, `--baseline` diffing, and/or `--budget` gating |

### Input & Analysis Flags

| Flag | Description |
| :--- | :--- |
| `<TRACE>` | Input binary `RAPR` v1 trace dump file (required for `report`/`check` unless `--trace` or `--reassemble-chunks` is supplied) |
| `--trace <PATH>` | Input binary `RAPR` v1 trace dump file (alternative to positional `<TRACE>`) |
| `--baseline <PATH>` | Compare against a baseline `RAPR` v1 binary trace or unfiltered `rustauto-prof --json` snapshot (supported on `report`, `check`, and `capture`; partial/filtered JSON snapshots with `snapshot_filters.is_partial=true` are rejected with exit code `1`) |
| `--baseline-elf <PATH>` | Optional ELF32 binary for symbol resolution of a binary `RAPR` v1 baseline trace (defaults to `--elf`) |
| `--reassemble-chunks <PATH>` | Combine streamed `RAPR` v1 chunk files or a chunk directory in lexical order into a validated `RAPR` v1 trace before reporting or checking budgets (repeatable) |
| `--elf <PATH>` | ELF32 binary for offline function symbol resolution via `rustauto-elf` (required for `capture`) |
| `--format <FMT>` | Stdout format: `table` (default), `json`, `chrome-trace`, or `folded` (when a `--budget` check fails under `chrome-trace` or `folded`, `stdout` stays valid export data while a plain-text violation summary is written to `stderr`) |
| `--json` | Shorthand for `--format json` (single-trace JSON reports include `snapshot_filters` metadata `{core_id?, per_core, is_partial}` plus both inclusive and exclusive `self_*_cycles` fields) |
| `--chrome-trace <PATH>` | Write Chrome Trace Event JSON (Perfetto / `chrome://tracing`) to `<PATH>` |
| `--folded <PATH>` | Write Brendan Gregg folded flamegraph stacks (`root;child;leaf <self_cycles>`) to `<PATH>` |
| `--budget <PATH>` | Check WCET inclusive/exclusive cycle limits, delta regression limits, dropped spans, PMU overflows, and missing budgeted symbols against JSON budget file `<PATH>` |
| `--max-delta <FN>:<LIMIT>` | Fail if function `max_cycles` grows more than `<CYCLES>` (e.g. `100`, `+100`) or `<PCT>%` relative growth vs `--baseline` / `diff` (repeatable; use `<FN>:self:<LIMIT>` to gate exclusive `self_max_cycles`; fails closed with exit code `1` if used without a baseline) |
| `--allow-missing-symbols` | Allow budgeted function symbols absent from the trace without failing the budget check (default: fail closed on missing symbols) |
| `--cpu-hz <HZ>` | Override CPU clock frequency in Hz for Chrome Trace microsecond timestamps |
| `--per-core` | Group function statistics by `(core_id, function)` in table and JSON outputs (and diff by `(core_id, function)` in diff mode) |
| `--core <ID>` | Filter analysis, Chrome Trace, and folded stack exports to a single core ID (marks emitted JSON snapshots as `snapshot_filters.is_partial=true`) |
| `--sort <KEY>` | Sort functions by `max` (default), `mean`, `p99`, `total`, `self-max`, `self-mean`, `self-p99`, `self-total`, `calls`, or `name` |
| `--demangle` | Demangle Rust (v0/legacy) and common C++ Itanium symbols in table, JSON, Chrome Trace, and folded flamegraph outputs (raw symbol names remain used for `--budget` matching) |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### Live Capture Flags (`capture` Subcommand)

| Flag | Description |
| :--- | :--- |
| `--runner <BACKEND>` | Target execution backend: `qemu` (default), `gdb` (remote GDB-RSP TCP server), or `winidea` (`isystem.connect` HIL bridge) |
| `--out <PATH>` | Write the captured (or `--reassemble-chunks` reassembled) validated `RAPR` v1 trace to `<PATH>` |
| `--target-profile <PROFILE>` | Target extraction profile: `tc4d9xp`, `tc3xx`, or `rh850-u2b24e` (default: inferred from ELF `e_machine`) |
| `--halt-symbol <SYM>` | Halt breakpoint symbol where the trace buffer is ready to read (default: `_halt`) |
| `--buf-symbol <SYM>` | Trace buffer symbol in target RAM written by `SpanRingBuffer::write_buffer` (default: `g_trace_buf`) |
| `--len-symbol <SYM>` | Optional 32-bit little-endian length symbol fallback if a `RAPR` v1 header is absent |
| `--max-capture-bytes <BYTES>` | Maximum allowed capture size in bytes (default: `16777216`, range: `32..=67108864`) |
| `--qemu-bin <PATH>` | QEMU executable path for `--runner qemu` (default: profile-selected) |
| `--qemu-machine <MACHINE>` | QEMU `-M` machine model (default: profile-selected) |
| `--qemu-cpu <CPU>` | QEMU `-cpu` model (default: profile-selected) |
| `--gdb-target <HOST:PORT>` | Remote GDB-RSP TCP server address for `--runner gdb` (fallback: `RUSTAUTO_GDB_TARGET`) |
| `--gdb-no-load` | Skip writing ELF `PT_LOAD` segments over GDB-RSP (for pre-flashed targets) |
| `--workspace <PATH>` | winIDEA `.xjrf` workspace path for `--runner winidea` |
| `--winidea <PATH>` | winIDEA executable path for `--runner winidea` |
| `--host <IP>` | winIDEA host IP (default: `127.0.0.1`) |
| `--port <PORT>` | winIDEA port (default: `5315`) |
| `--mailbox-addr <HEX>` | HIL mailbox address (default: profile-selected, e.g. `0x70030000` on TriCore or `0xFDE00000` on RH850) |
| `--timeout-ms <MS>` | GDB-RSP / winIDEA execution timeout in milliseconds (default: `5000`) |
| `--no-launch` | Do not auto-launch winIDEA if not already listening |
| `--reboot-flash` | Reset and run target after winIDEA capture completes |

### Target Symbol Conventions & `RAPR` v1 Self-Describing Length

Target firmware serializes its `SpanRingBuffer` into a RAM buffer (typically `#[unsafe(no_mangle)] static mut g_trace_buf: [u8; N]`) via `SpanRingBuffer::write_buffer(&mut g_trace_buf)` before reaching `--halt-symbol` (default `_halt`). Upon halting, `rustauto-prof capture` validates target RAM windows and capture bounds, reads the 32-byte `RAPR` v1 header at `--buf-symbol`, and computes the exact capture length as `32 + record_count * record_size` (`record_size == 40`). If the buffer does not start with the `RAPR` magic prefix, capture falls back to `--len-symbol`, the target HIL mailbox (`HIL_MAILBOX` / `--mailbox-addr`), or TriCore register `$d2`.

### Budget JSON Format (`--budget <FILE>`)

Accepts either a flat map of function names to maximum allowed WCET cycles (`{"control_loop": 5000, "pid_step": 1200}`) or a structured object supporting both static inclusive/exclusive limits and baseline delta rules:

```json
{
  "functions": {
    "control_loop": {
      "max_cycles": 5000,
      "self_max_cycles": 1500,
      "max_delta_cycles": 100,
      "max_delta_percent": 5.0,
      "self_max_delta_cycles": 50,
      "self_max_delta_percent": 10.0
    },
    "pid_step": 1200
  },
  "max_dropped": 0,
  "fail_on_overflow": true,
  "allow_missing": false
}
```

- **Fail-closed delta rules**: `max_delta_cycles`, `max_delta_percent`, `self_max_delta_cycles`, and `self_max_delta_percent` (as well as CLI `--max-delta`) require `--baseline <PATH>` or `diff <OLD> <NEW>`. Configuring delta rules without a baseline records a `missing_baseline` violation and exits with code `1`.
- **Unfiltered snapshot enforcement**: Single-trace JSON reports emit a `snapshot_filters` object (`{"per_core": false, "is_partial": false}` when unfiltered; `{"core_id": 1, "per_core": false, "is_partial": true}` when filtered with `--core`). Passing a partial/filtered JSON snapshot (`is_partial: true`) as `--baseline` or `<OLD>` in `diff` fails closed with exit code `1`.
- **Architecture & clock validation**: `diff` and `--baseline` reject mismatched `arch` values with exit code `1` and flag `cpu_hz` changes clearly in both table warnings and JSON (`cpu_hz_changed: true`).
- **Fail-closed overflow default**: `fail_on_overflow` defaults to `true` for both flat budget maps and structured budgets. Any trace containing spans with `SPAN_FLAG_OVERFLOW` (or wrapped timestamps where `end_cycles < start_cycles`) triggers an `overflow_spans` violation and causes `rustauto-prof check` to exit `1` unless the structured budget explicitly sets `"fail_on_overflow": false`.
- **Overflow exclusion**: Overflowed spans are excluded from inclusive (`min_cycles`, `mean_cycles`, `p99_cycles`, `max_cycles`, `total_cycles`), exclusive (`self_min_cycles`, `self_mean_cycles`, `self_p99_cycles`, `self_max_cycles`, `self_total_cycles`), and `ipc` calculations—as well as folded flamegraph self-cycle accounting and Chrome Trace duration intervals—while still being counted in `calls`, `overflow_count`, and `overflow_spans`.

By default, symbol matching **fails closed**: any budgeted function absent from the trace records a `missing_symbol` violation and exits with code `1`. If `--elf <PATH>` is omitted while non-hex function names are missing, the diagnostic appends a hint suggesting `--elf <PATH>` (raw hex address keys such as `"0x80001000"` work without `--elf`). For partial scenario traces against a shared ECU budget file, opt out by passing `--allow-missing-symbols` or setting `"allow_missing": true` in the structured budget JSON. Both table and JSON outputs (`budget_check.matched_functions` and `budget_check.missing_functions`) report how many configured budget entries matched the trace. When a budget check fails under `--format folded` or `--format chrome-trace`, `stdout` remains strictly valid folded stacks or Chrome Trace JSON and the violation summary is written to `stderr`.

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Capture, analysis, diff, and optional `--budget` / `--max-delta` checks passed (or `--help` / `--version` displayed) |
| `1` | Capture/trace/ELF/budget/snapshot parse error, partial baseline snapshot, architecture mismatch, unenforced delta rule without baseline, RAM-window/bounds rejection, I/O error, or `--budget` / `--max-delta` threshold/overflow violation |
| `2` | Invalid command-line arguments |

### Examples

```bash
# Inspect per-core inclusive and exclusive self-time hotspots sorted by self-max
rustauto-prof report capture.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --per-core \
  --sort self-max

# Filter a multi-core trace to Core 1
rustauto-prof report capture.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --core 1 \
  --sort self-max

# Diff two RAPR v1 traces (or an unfiltered JSON snapshot vs a new RAPR v1 trace) and gate regressions
rustauto-prof diff baseline/profile.json pr_branch.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --max-delta control_loop:5% \
  --max-delta pid_step:self:50 \
  --json

# Gate a PR trace against a saved baseline and structured delta budget file
rustauto-prof check pr_branch.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --baseline baseline/profile.json \
  --budget wcet-budget.json \
  --json

# One-command QEMU live timing capture + trace archive + CI WCET budget gate
rustauto-prof capture \
  --elf target/tricore-tc162-unknown-none-eabi/release/ecu_app \
  --runner qemu \
  --out target/trace.rapr \
  --budget wcet-budget.json \
  --json

# Hardware-in-the-loop capture over remote GDB-RSP (TRACE32 / J-Link / OpenOCD / E2)
rustauto-prof capture \
  --elf target/rh850-g4mh-unknown-none-eabi/release/ecu_app \
  --runner gdb \
  --gdb-target 127.0.0.1:3333 \
  --target-profile rh850-u2b24e \
  --out target/hil.rapr \
  --chrome-trace target/timeline.json \
  --folded target/stacks.folded

# Hardware-in-the-loop capture via TASKING winIDEA (iC7mini)
rustauto-prof capture \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --runner winidea \
  --target-profile tc4d9xp \
  --out target/tc4d9.rapr

# Reassemble streamed SpanRingBuffer::stream_chunks files and check WCET budgets
rustauto-prof check \
  --reassemble-chunks target/trace_chunks/ \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --budget wcet-budget.json \
  --out target/reassembled.rapr

# Offline report: print per-function WCET summary and export Perfetto timeline + folded flamegraph
rustauto-prof report capture.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --chrome-trace target/timeline.json \
  --folded target/stacks.folded

# Offline CI gate on per-function WCET budgets with deterministic JSON output
rustauto-prof check capture.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --budget wcet-budget.json \
  --json

# Check a partial subsystem trace against a shared ECU budget file
rustauto-prof check subsystem.rapr \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app \
  --budget shared-ecu-budget.json \
  --allow-missing-symbols
```

---

## `rustauto-a2l`

Zero-dependency ASAP2 (`.a2l`) calibration generator, synchronizer, and CI drift checker for TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 binaries. Supports both direct DWARF-to-A2L scaffolding (`--generate`, emitting complete ASAP2 1.7 documents with `MOD_COMMON`, `MOD_PAR`/`MEMORY_SEGMENT`, deduplicated `RECORD_LAYOUT`, `MEASUREMENT`, `CHARACTERISTIC`, and `AXIS_PTS` blocks referencing built-in `NO_COMPU_METHOD`) and span-preserving synchronization/verification of existing `.a2l` templates and `/include` graphs. Uses the native DWARF v4/v5 parser in `rustauto-elf` (with `.symtab` fallback for flat symbols in sync/check mode) to resolve `SYMBOL_LINK` expressions (including nested structs, unions, multi-dimensional array indices, bitfields, and non-zero byte offsets), ignores `0xffffffff` dead-relocation tombstones from `--gc-sections`, preserves original comments, whitespace, `IF_DATA` XCP/CCP transport blocks, `COMPU_METHOD`, and `RECORD_LAYOUT` definitions during sync, and produces bit-for-bit deterministic `.a2l` and JSON outputs.

### Usage

```bash
rustauto-a2l --elf <ELF_PATH> [--elf <ELF_PATH> ...] --a2l <INPUT.a2l> [--output <OUT.a2l> | --in-place | --check] [OPTIONS]
rustauto-a2l --elf <ELF_PATH> [--elf <ELF_PATH> ...] --generate --output <OUT.a2l> [GENERATE OPTIONS]
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--elf <PATH>` | Linked TriCore or RH850 ELF32 binary (required; may be repeated to search or combine multiple ELF32 binaries in order for multi-core ECUs, with all paths recorded in JSON `elves`) |
| `--a2l <PATH>` | Root input/template ASAP2 (`.a2l`) file (required unless `--generate` is specified; `/include` directives at top-level/`MODULE` scope are resolved recursively relative to each parent file in deterministic order, constrained to the root `.a2l` directory with symlink rejection and depth/file caps, rejecting missing files and cycles with file and line diagnostics) |
| `--generate` | Direct DWARF-to-A2L generation mode: scaffold a valid ASAP2 1.7 `.a2l` file directly from one or more linked ELF32 binaries without a pre-existing `--a2l` file (requires `--output <PATH>`; mutually exclusive with `--a2l`, `--in-place`, `--check`, `--strict`, `--sync-types`, and `--no-type-check`). Flattens structs, unions, nested arrays, and bitfields with bounded recursion depth and cumulative block limits, skips dead-stripped `0xffffffff` tombstones and unnamed bitfield padding, classifies writable RAM as `MEASUREMENT` and read-only flash data as `CHARACTERISTIC`, attaches exact `SYMBOL_LINK` expressions, references built-in `NO_COMPU_METHOD`, and emits deduplicated `RECORD_LAYOUT`, `MOD_COMMON`, and `MOD_PAR`/`MEMORY_SEGMENT` blocks |
| `--linker-script <PATH>` | Generate mode only: parse GNU linker script `MEMORY { ... }` regions to populate `MOD_PAR` `MEMORY_SEGMENT` blocks (default: derive segments from ELF32 `PT_LOAD` program headers) |
| `--cal-section <NAME>` | Generate mode only (repeatable): classify variables in ELF32 section `<NAME>` as `CHARACTERISTIC` even when `SHF_WRITE` is set (e.g. RAM calibration overlay sections) |
| `--axis-section <NAME>` | Generate mode only (repeatable): classify 1D array variables in ELF32 section `<NAME>` as `AXIS_PTS` |
| `--section <NAME>` | Generate mode only (repeatable): include only variables residing in the specified ELF32 section(s) |
| `--symbol-prefix <PREFIX>` | Generate mode only (repeatable): include only symbols whose `SYMBOL_LINK` expression starts with `<PREFIX>` |
| `--project <NAME>` | Generate mode only: override the ASAP2 `PROJECT` identifier (default: `RUSTAUTO_PROJECT`) |
| `--module <NAME>` | Generate mode only: override the ASAP2 `MODULE` identifier (default: `RUSTAUTO_ECU`) |
| `-o`, `--output <PATH>` | Write generated or synchronized `.a2l` file to `<PATH>` (mutually exclusive with `--in-place` and `--check`; in sync mode, rejected if an `/include` graph modifies more than one file or modifies an included file—use `--in-place` or `--check` instead) |
| `--in-place` | Atomically overwrite `--a2l` and any modified `/include` files in place (mutually exclusive with `--output`, `--check`, and `--generate`; refuses to overwrite symbolic links) |
| `--check` | CI verification mode: do not write files; exit `1` on any address drift, missing symbol, `0xffffffff` dead-relocation tombstone, missing/cyclic/disallowed `/include`, or DWARF type/dimension/bitmask mismatch (including missing or extra `MATRIX_DIM` and invalid `BIT_MASK` directives across all included files) |
| `--strict` | Fail with exit code `1` if any referenced symbol is missing or invalid (always enabled in `--check` mode) |
| `--sync-types` | Update mode only: update mismatched `DATATYPE`, `MATRIX_DIM`, and `BIT_MASK` fields; insert missing `MATRIX_DIM`/`BIT_MASK` directives before `/end`, remove extra `MATRIX_DIM` on non-arrays (preserving `MATRIX_DIM` on flexible/incomplete DWARF arrays) and invalid `BIT_MASK` on non-integers (preserving intentional `BIT_MASK` on plain integers within their bit width); rebind mismatched `CHARACTERISTIC` and `AXIS_PTS` deposit tokens only to a structurally identical existing `RECORD_LAYOUT` in the include graph without mutating shared layout definitions. When no compatible `RECORD_LAYOUT` exists in sync mode, `rustauto-a2l` does not synthesize new layout blocks—it intentionally emits a warning (even with `--strict`) so all valid address and type updates are still written, while `--check` enforces an error and exits `1` |
| `--no-type-check` | Skip DWARF `DATATYPE`, `MATRIX_DIM`, and `BIT_MASK` validation |
| `--json` | Emit deterministic JSON summary report to stdout (`mode` is `"generate"`, `"update"`, or `"check"`; includes `elves` array, `dead_stripped_symbols`, and block counts / per-diagnostic `file` and `line` fields) |
| `--json-out <PATH>` | Write deterministic JSON summary report to `<PATH>` |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

> **Offset-aware `SYMBOL_LINK` validation**: When a `SYMBOL_LINK` specifies a non-zero byte offset, `rustauto-a2l` resolves the DWARF member or array element at that byte offset for type checking. If the offset is ambiguous (e.g. union overlap, multiple bitfields sharing a storage unit, padding, or out-of-bounds), it emits a warning and skips base-type validation rather than reporting false base-type mismatches.

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Generation or synchronization succeeded, or `--check` confirmed zero address/symbol/type drift (or `--help` / `--version` displayed) |
| `1` | Missing DWARF `.debug_info` (in `--generate` mode), missing symbol (in `--strict` / `--check` mode), `0xffffffff` dead-relocation tombstone, address drift (`--check`), type/dimension/bitmask mismatch, missing/cyclic `/include`, multi-file `--output` rejection, ELF/DWARF/linker-script/A2L parse error, or I/O error |
| `2` | Invalid or conflicting command-line arguments |

### Offline Examples

```bash
# Bootstrap a new ASAP2 1.7 .a2l file directly from a linked TriCore ELF32 binary and linker script
rustauto-a2l \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app.elf \
  --generate \
  --output build/ecu_generated.a2l \
  --linker-script bsp/tricore-tc4xx/memory.x \
  --cal-section .cal_ram \
  --json-out build/a2l_generate_report.json

# Verify the generated .a2l file passes zero-drift CI checking against the same ELF32 binary
rustauto-a2l \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app.elf \
  --a2l build/ecu_generated.a2l \
  --check \
  --json

# Synchronize ECU_ADDRESS fields for Vector CANape / ETAS INCA after linking a TriCore ELF32
rustauto-a2l \
  --elf target/tricore-tc18-unknown-none-eabi/release/ecu_app.elf \
  --a2l cal/ecu_template.a2l \
  --output build/ecu_synced.a2l \
  --strict \
  --json-out build/a2l_report.json

# Synchronize a split /include A2L project across multiple ELF32 images with layout-aware type sync
rustauto-a2l \
  --elf target/tricore-tc18-unknown-none-eabi/release/core0.elf \
  --elf target/tricore-tc18-unknown-none-eabi/release/core1.elf \
  --a2l cal/root.a2l \
  --in-place \
  --sync-types \
  --json

# Gate calibration drift in CI against a committed .a2l include graph (fails on missing, tombstoned, or mistyped symbols)
rustauto-a2l \
  --elf target/rh850-g4mh-unknown-none-eabi/release/ecu_app.elf \
  --a2l cal/ecu_committed.a2l \
  --check \
  --json
```

---

## 12. `scripts/run-qkit.py`

Zero-dependency Python 3 Customer Qualification Kit (QKit) runner for ISO 26262-8:2018 Clause 11. Validates an installed RustAuto toolchain prefix in the customer's exact build environment—inventorying toolchain binaries and SHA-256 digests, running `rustauto-self-test`, verifying `rustauto-safety-check` negative enforcement (for `rustc` and optionally `clang`/`clang++`), running reproducible multi-optimization `#![no_std]` Rust and C11/C++17 compilation and syntax-rejection checks, validating and replaying customer `RUSTAUTO_AUDIT_MANIFEST` files (`QKIT-PROJECT-MANIFEST`), and optionally running TriCore `tc37x` (`QKIT-QEMU-TRICORE`) and RH850 `rh850-u2b` (`QKIT-QEMU-RH850`, host emulation / non-silicon) QEMU execution gates—and emits deterministic Tool Qualification Reports (`TQR.json` and `TQR.md`).

### Usage

```bash
python3 scripts/run-qkit.py [OPTIONS]
python3 scripts/run-qkit.py --self-test
```

### Flags

| Flag | Description |
| :--- | :--- |
| `--prefix <dir>` | Installed RustAuto toolchain prefix to qualify (default: `build/toolchain`) |
| `--out-dir <dir>` | Output directory for `TQR.json` and `TQR.md` (default: `build/qkit`) |
| `--target <triple>` | Target triple to qualify (default: `tricore-tc18-unknown-none-eabi`) |
| `--opt-levels <list>` | Comma-separated optimization levels to verify (default: `0,2,z`) |
| `--skip-compile` | Skip multi-opt compilation and syntax-rejection checks (`QKIT-REPRO-COMPILE` / `QKIT-REPRO-COMPILE-CLANG` marked `SKIPPED`) |
| `--audit-manifest <path>` | Path to a `RUSTAUTO_AUDIT_MANIFEST` JSON file to validate and replay via `QKIT-PROJECT-MANIFEST` (repeatable) |
| `--audit-manifest-dir <dir>` | Directory containing `RUSTAUTO_AUDIT_MANIFEST` JSON files to validate and replay via `QKIT-PROJECT-MANIFEST` (repeatable) |
| `--with-clang` | Run `QKIT-SAFETY-CHECK-CLANG` and `QKIT-REPRO-COMPILE-CLANG` gates (also auto-enabled when an ingested manifest has `compiler_kind` of `clang` or `clang++`) |
| `--qemu-tricore` | Run optional TriCore `tc37x` QEMU `#![no_std]` execution gate (`QKIT-QEMU-TRICORE`) |
| `--qemu-rh850` | Run optional RH850 `rh850-u2b` (`g4mh2`) QEMU `#![no_std]` execution gate (`QKIT-QEMU-RH850`, host emulation; non-silicon) |
| `--with-fls` | Run staged FLS conformance validation gate (`QKIT-FLS-VALIDATION`) and emit `fls_validation_report.json` |
| `--with-clause12` | Run staged ISO 26262-8 Clause 12 target-library audit gate (`QKIT-CLAUSE12-AUDIT`) and emit `clause12_audit.json` / `clause12_audit.md` |
| `--with-core-alloc` | Run staged `#![no_std]` `core`/`alloc` custom test harness gate (`QKIT-CORE-ALLOC`) and emit `core_alloc_report.json` |
| `--with-traceability` | Run staged ISO 26262-8 bidirectional traceability verification gate (`QKIT-TRACEABILITY`) in installed-prefix mode |
| `--full-qualification` | Enable all four extended qualification gates (`--with-fls`, `--with-clause12`, `--with-core-alloc`, `--with-traceability`) |
| `--bundle-out <path>` | Export a deterministic assessor evidence archive (`.tar.gz`) containing `TQR.json`, `TQR.md`, sub-reports, `traceability.json`, and `SHA256SUMS` |
| `--source-date-epoch <sec>` | Override report timestamp and bundle archive timestamps with deterministic Unix epoch seconds |
| `-j`, `--jobs <N>` | Maximum concurrent worker threads for qualification checks |
| `--self-test` | Run built-in mock pass/fail self-tests and exit |
| `-h`, `--help` | Print help message and exit `0` |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | All qualification gates passed, or `--self-test` / `--help` succeeded |
| `1` | One or more qualification gates failed (`verdict: FAIL`) or were skipped via `--skip-compile` (`verdict: INCOMPLETE`) |
| `2` | Invalid command-line arguments (including an empty `--opt-levels` list) |

### Offline Examples

```bash
# Run the Customer Qualification Kit against the active installed toolchain prefix
python3 scripts/run-qkit.py \
  --prefix ~/.local/rustauto/current \
  --out-dir build/qkit \
  --target tricore-tc18-unknown-none-eabi \
  --opt-levels 0,2,z

# Qualify mixed Rust + C11/C++17 customer project flags from audit manifests with Clang gates
python3 scripts/run-qkit.py \
  --prefix ~/.local/rustauto/current \
  --out-dir build/qkit-project \
  --audit-manifest build/audit/rust-manifest.json \
  --audit-manifest-dir build/audit/c-manifests \
  --with-clang \
  --source-date-epoch 1735689600

# Emit a bit-reproducible TQR with optional TriCore tc37x and RH850 rh850-u2b QEMU gates
python3 scripts/run-qkit.py \
  --prefix ~/.local/rustauto/current \
  --out-dir build/qkit-qemu \
  --qemu-tricore \
  --qemu-rh850 \
  --source-date-epoch 1735689600

# Run the built-in offline self-test
python3 scripts/run-qkit.py --self-test
```

---

## 13. `scripts/rlink-to-ld.py`

Zero-dependency Python 3 linker-script translator that converts Renesas CC-RH `rlink` `.sub` command files and CLI options (`-start`, `-rom`, `-entry`, `-cpu`) into LLD-compatible GNU `.ld` linker scripts matching `bsp/rh850-u2x/memory.x` conventions for Renesas RH850/U2x. Unsupported `rlink` directives emit structured `file:line` diagnostics and fail closed unless `--allow-unsupported` is passed.

### Usage

```bash
python3 scripts/rlink-to-ld.py [INPUT.sub] [OPTIONS]
python3 scripts/rlink-to-ld.py --self-test
```

### Flags

| Flag | Description |
| :--- | :--- |
| `<input>` | Input CC-RH `rlink` `.sub` command file (optional if at least one of `-start`, `-rom`, `-cpu`, or `-entry` is provided) |
| `-o`, `-output`, `--output <path>` | Output GNU `.ld` file path (default: stdout) |
| `--manifest <PATH>` | Write structured JSON manifest for `rustauto-image` and LLD flags to `PATH` |
| `-start`, `--start <SPEC>` | CC-RH `rlink` `-start` section placement spec (`sec1,sec2,.../hex_addr`, repeatable) |
| `-rom`, `--rom <ROM=RAM>` | CC-RH `rlink` `-rom` ROM-to-RAM copy section mapping (repeatable) |
| `-entry`, `--entry <SYMBOL>` | ELF entry point symbol name (default: `_start`) |
| `-cpu`, `--cpu <SPEC>` | RH850 derivative preset (`u2b6`, `u2b10`, `u2b24`, `g4mh`, `g3m`) or explicit `ROM=LO-HI,RAM=LO-HI` range spec |
| `--allow-unsupported` | Downgrade unsupported `rlink` directives from errors to warnings |
| `--self-test` | Run built-in offline parse, emit, and optional `ld.lld` link self-test |
| `-h`, `--help` | Print help message and exit `0` |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Linker script translation succeeded, or `--self-test` / `--help` passed |
| `1` | Missing input file, parse error, or unsupported `rlink` directive (without `--allow-unsupported`) |
| `2` | Invalid command-line arguments or missing both `<input>` and rlink options |

### Offline Examples

```bash
# Translate a Renesas CC-RH rlink .sub command file into an LLD GNU .ld script
python3 scripts/rlink-to-ld.py project.sub --cpu u2b24 --output build/rh850_app.ld

# Generate an RH850 G4MH linker script directly from CC-RH CLI placement options
python3 scripts/rlink-to-ld.py \
  -cpu g4mh \
  -entry _start \
  -start .text,.rodata/00004000 \
  -start .data.R,.bss/FDE00000 \
  -rom .data=.data.R \
  -o build/rh850_custom.ld

# Run the built-in offline self-test
python3 scripts/rlink-to-ld.py --self-test
```

---

## Companion Crates (`<prefix>/share/rustauto/crates/`)

Every installed toolchain ships three zero-dependency companion crates under `<prefix>/share/rustauto/crates/` for offline path or vendored use (`cargo rustauto-new --vendor-crates`).

### `rustauto-cc` — Build-Script C/C++ Compilation & Safety Wrapping

`rustauto-cc` is a zero-dependency Cargo `build.rs` helper that locates the active RustAuto toolchain (`clang`, `clang++`, `llvm-ar`), compiles freestanding C11 and C++17 (`-std=c++17 -fno-exceptions -fno-rtti`) sources with `-fstack-size-section` and reproducible `-ffile-prefix-map` flags, archives them with deterministic `llvm-ar rcsD`, and optionally runs `bindgen`. It never silently falls back to host system compilers.

#### Adding `rustauto-cc` to `Cargo.toml`

When scaffolded via `cargo rustauto-new --template c-ffi` (or `--vendor-crates`), `Cargo.toml` already points to the offline path dependency:

```toml
[build-dependencies]
rustauto-cc = { path = "vendor/rustauto-cc" }
# Or reference the installed toolchain prefix directly:
# rustauto-cc = { path = "/home/<user>/.local/rustauto/current/share/rustauto/crates/rustauto-cc" }
```

#### Basic `build.rs` Usage

```rust
fn main() {
    let tc = rustauto_cc::Toolchain::from_env()
        .expect("discover RustAuto toolchain")
        // Optional: override default target CPU (valid TriCore: tc27x, tc37x, tc39x, tc49x, tc4dx;
        // valid RH850: rh850g3m, rh850g3kh, rh850g4mh, rh850g4mh-fxu)
        .with_cpu("tc4dx")
        .expect("select target CPU");

    tc.build()
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .header("csrc/mixed_native.h")
        .define("ECU_REV", Some("2"))
        .compile("mixed_native")
        .expect("compile mixed_native");

    // Optional: generate #![no_std] Rust bindings via bindgen
    tc.bindgen()
        .header("csrc/mixed_native.h")
        .generate_to_out_dir("bindings.rs")
        .expect("generate bindings");
}
```

#### Automatic `rustauto-safety-check` Wrapping & `.safety_check(...)` Overrides

By default (when `.safety_check(...)` is not explicitly called), `rustauto-cc` automatically wraps every `clang` and `clang++` invocation with `rustauto-safety-check` whenever:

1. `rustauto-safety-check` is found in the discovered toolchain's `bin/` directory or via `RUSTC_WRAPPER`, **and**
2. `RUSTAUTO_SAFETY_CHECK` is not set to `"0"` or `"false"`.

If the wrapper binary is absent and `.safety_check(...)` was not called, `rustauto-cc` falls back to invoking `clang`/`clang++` directly. You can override this behavior per archive in `build.rs`:

```rust
// Require rustauto-safety-check (fails the build if the wrapper binary cannot be located):
tc.build()
    .file("csrc/safety_critical.c")
    .safety_check(true)
    .compile("safety_critical")
    .expect("compile with mandatory safety check");

// Bypass rustauto-safety-check and invoke clang/clang++ directly (e.g., third-party driver):
tc.build()
    .file("csrc/vendor_stub.c")
    .safety_check(false)
    .compile("vendor_stub")
    .expect("compile without safety check wrapper");
```

#### Key `Build` Methods & Environment Variables

- **`Toolchain` methods**: `Toolchain::from_env()`, `Toolchain::with_cpu()` (validates architecture CPU overrides such as `"tc4dx"` or `"rh850g4mh-fxu"` and updates the resolved multilib subdir), `.root_dir()`, `.bin_dir()`, `.target()`, `.build()`, `.bindgen()`.
- **Builder methods**: `.file()`, `.files()`, `.cpp_file()`, `.cpp_files()`, `.asm_file()`, `.asm_files()`, `.header()`, `.include()`, `.define()`, `.flag()`, `.c_flag()`, `.cpp_flag()`, `.asm_flag()`, `.opt_level()`, `.debug()`, `.warnings_into_errors()`, `.thin_lto()`, `.stack_size_section()`, `.function_sections()`, `.data_sections()`, `.file_prefix_map()`, `.safety_check()`, `.coverage_mode(CoverageMode::Off | CoverageMode::Mcdc)`, `.jobs()`, `.out_dir()`, `.emit_cargo_directives()`, `.compile()`.
- **Environment variables**:
  - `TARGET`, `OUT_DIR`, `OPT_LEVEL`, `NUM_JOBS`, `CARGO_MANIFEST_DIR`: standard Cargo build-script variables.
  - `RUSTAUTO_TOOLCHAIN_DIR` / `RUSTC`: toolchain discovery order (never falls back to host system compilers).
  - `RUSTAUTO_SAFETY_CHECK`: set to `0` or `false` to disable automatic `rustauto-safety-check` wrapping when `.safety_check(...)` is unset.
  - `RUSTC_WRAPPER`: fallback search path for `rustauto-safety-check` if not beside `clang`.
  - `RUSTAUTO_COV_MODE`: set to `mcdc` (automatically propagated by `cargo-rustauto-cov`) to enable `-fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc -O0 -g` unless overridden with `.coverage_mode(...)`.

### `rustauto-bmhd` — Compile-Time AURIX UCB BMHD & RH850 Option Bytes Generator

Zero-dependency `#![no_std]` crate (`share/rustauto/crates/rustauto-bmhd`) providing:

- **Infineon AURIX**: `#[repr(C)]` 512-byte Boot Mode Header structs (`Tc3xxBmhd` for AURIX TC3xx / TC1.6.2 and `Tc4xxBmhd` for AURIX TC4xx / TC1.8) whose IEEE 802.3 CRC-32 (`crcbmhd` and `crcbmhd_n`) are computed at compile time via `const fn`.
- **Renesas RH850/U2x**: `#[repr(C)]` 32-byte Option Byte (`OPBT0`..`OPBT7`) struct `Rh850OptionBytes` (`rustauto_bmhd::rh850::Rh850OptionBytes`) mapped to `.opbt` at `0xFF32_0080` in the Configuration Setting Area (`OPBT_AREA` in `bsp/rh850-u2x/memory.x`), with `const fn` constructors (`default_u2x()`, `from_words()`, `with_opbt0()`) and compile-time/pre-flash On-Chip Debug (OCD) safety verification (`is_ocd_enabled()`, `verify()`).

### `rustauto-profile` — Bare-Metal LLVM Raw Profile v10 MC/DC Runtime API

Zero-dependency `#![no_std]` crate (`share/rustauto/crates/rustauto-profile`) wrapping `libclang_rt.profile.a` for ISO 26262-6 ASIL D MC/DC coverage collection on TriCore and RH850 with zero heap allocation, bounds-checked buffer serialization (`write_buffer`), chunked streaming (`stream_chunks`) for RAM-constrained MCUs, and IRQ+SMP synchronized counter resets.
