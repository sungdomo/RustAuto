# RustAuto CLI & Companion Crate Reference

Every self-contained RustAuto toolchain installation (`~/.local/rustauto/current` or a custom `--prefix <dir>`) ships seven host developer CLIs in `<prefix>/bin/` (with `rustauto-up` also installed persistently at `${RUSTAUTO_HOME}/bin/rustauto-up`) and three companion crates in `<prefix>/share/rustauto/crates/`. All tools and examples below operate **100% offline** with zero external network dependencies.

## Shipped Host CLIs (`<prefix>/bin/`)

| Binary | Cargo Subcommand | Purpose |
| :--- | :--- | :--- |
| `rustauto-up` | — | Persistent toolchain lifecycle manager (`list`, `activate`, `rollback`, `verify`, `uninstall`), project manifest runner (`which`, `run`), and offline bundle manager (`install`, `archive`) |
| `rustauto-self-test` | — | Verify toolchain prefix binaries, sysroots, multilibs, `MANIFEST.sha256`, `SBOM.spdx.json`, and compile-link health |
| `cargo-rustauto-new` | `cargo rustauto-new` | Offline project scaffolding for `nostd`, `std`, `c-ffi`, and `cmake-cpp` across all 10 targets and 3 board profiles |
| `rustauto-runner` | `cargo run` (via `.cargo/config.toml`) | Execute TriCore & RH850 ELF32 images on QEMU, remote GDB, or external simulators |
| `cargo-rustauto-cov` | `cargo rustauto-cov` | ISO 26262-6 MC/DC instrumentation, `.profraw` capture/merging, threshold gating, and audit export |
| `rustauto-safety-check` | `RUSTC_WRAPPER` / compiler launcher | ISO 26262-8 compiler flag validator for `rustc`, `clang`, and `clang++` plus target-spec verification |
| `rustauto-stack-analyzer` | — | Static worst-case stack, TriCore CSA frame, and call-graph analyzer for ELF32 binaries |

Ensure `${RUSTAUTO_HOME}/bin` and `<prefix>/bin` are on `PATH` before running the commands below:

```bash
export PATH="${HOME}/.local/rustauto/bin:${HOME}/.local/rustauto/current/bin:${PATH}"
```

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

Offline project scaffolding CLI for all 10 RustAuto targets (6 `#![no_std]` + 4 `std`) and 3 board profiles (`qemu`, `silicon`, `ram-hil`). Generated projects include `.cargo/config.toml` (with `runner = "rustauto-runner"` for QEMU board mode), `rust-toolchain.toml` (auto-pinned to `rustauto-<version>` when `BUILD_METADATA.txt` is present), `.vscode/settings.json`, `.vscode/tasks.json`, `.vscode/launch.json` (with `preLaunchTask` wiring), starter debugger configs (`debug.cmm`, `.gdbinit`, `debug.wsx`, `debug.xjrf`), and—for C/C++ templates—`.clangd`, `.clang-tidy`, and (for `cmake-cpp`) `CMakePresets.json`.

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
| `--template <KIND>` | Starter template: `nostd` (default), `std`, `c-ffi`, or `cmake-cpp` |
| `--board <MODE>` | Target board profile: `qemu`, `silicon`, or `ram-hil` (default: `qemu` for TriCore, `silicon` for RH850) |
| `--cpu <CPU>` | Override CPU derivative (validated against target catalog) |
| `--name <NAME>` | Override Cargo package / project name (default: `<PATH>` basename) |
| `--prefix <DIR>` | RustAuto toolchain prefix containing `share/rustauto/` (fails closed if directory does not exist) |
| `--toolchain-dir <DIR>` | Alias for `--prefix` |
| `--allow-missing-prefix` | Allow scaffolding even when no installed RustAuto toolchain prefix is found |
| `--rustup-toolchain <NAME>` | Rustup toolchain name written into `rust-toolchain.toml` and `.vscode/settings.json` (default: `rustauto-<version>` from `BUILD_METADATA.txt`, or `rustauto`) |
| `--debuggers <LIST>` | Comma-separated starter debugger configs to emit: `trace32`, `gdb`, `ude`, `winidea`, `all`, or `none` (default: `all`) |
| `--vendor-crates` | Copy bundled companion crates (e.g., `rustauto-cc`) into `<PATH>/vendor/` |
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
| `--backend <BACKEND>` | Execution backend: `qemu`, `gdb`, or `external` (default: `qemu` for TriCore, required for RH850) |
| `--machine <NAME>` | QEMU TriCore machine model (default: `tricore_testboard`) |
| `--cpu <CPU>` | Target/QEMU CPU model (default: `tc37x`) |
| `--timeout-ms <MS>` | Batch run timeout in milliseconds (default: `5000`; ignored in interactive GDB modes) |
| `--symbol <NAME>` | Halt symbol name to inspect/break at (default: `_halt`) |
| `--gdb [PORT]` | Start QEMU paused for remote GDB attachment (`-gdb tcp::<PORT> -S`, default port `1234`) |
| `--gdb-target <H:P>` | Remote GDB server address for `--backend gdb` |
| `--gdb-bin <PATH>` | GDB executable path or name for `--backend gdb` |
| `--gdb-mode <MODE>` | GDB execution mode: `batch` (default) or `interactive` |
| `--gdb-stream` | Use GDB-MI memory reads/writes for `_SEGGER_RTT` console streaming in `--backend gdb` |
| `--sim-cmd <TEMPLATE>` | External simulator command template for `--backend external` (placeholders: `{elf}`, `{cpu}`, `{halt_symbol}`, `{timeout_ms}`) |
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
| `RUSTAUTO_SIM_CMD` | Default external simulator command template for `--backend external` |
| `RUSTAUTO_QEMU_BIN` | Override `qemu-system-tricore` executable path |
| `RUSTAUTO_QEMU_MACHINE` | Default QEMU TriCore machine model |
| `RUSTAUTO_QEMU_CPU` | Default QEMU TriCore CPU model |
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
| `--runner <qemu\|winidea\|none>` | Target execution backend (default: `qemu`) |
| `--build-only` | Alias for `--runner none` (build and verify `__llvm_prf_*` ELF sections only) |
| `--qemu-bin <path>` | QEMU binary override (default: profile-selected) |
| `--qemu-machine <machine>` | QEMU machine model for `-M` (default: profile-selected) |
| `--qemu-cpu <cpu>` | QEMU CPU model (default: profile-selected) |
| `--halt-symbol <sym>` | Halt breakpoint symbol (default: `_halt`) |
| `--buf-symbol <sym>` | Profile buffer symbol (default: `g_prof_buf`) |

**winIDEA HIL Options**

| Flag | Description |
| :--- | :--- |
| `--workspace <path>` | winIDEA `.xjrf` workspace path |
| `--winidea <path>` | winIDEA executable path |
| `--host <ip>` | winIDEA host (default: `127.0.0.1`) |
| `--port <port>` | winIDEA port (default: `5315`) |
| `--mailbox-addr <hex>` | HIL mailbox address (default: profile-selected) |
| `--timeout-ms <ms>` | HIL execution timeout in milliseconds (default: `5000`) |
| `--no-launch` | Do not launch winIDEA if not already listening |
| `--reboot-flash` | Reset and run target after HIL capture |

**Coverage & Report Options**

| Flag | Description |
| :--- | :--- |
| `--out-dir <dir>` | Output directory for `.profraw`/`.profdata` (default: `target/rustauto-cov`) |
| `--format <fmt>` | Export report format: `html`, `lcov`, `llvm-json`, `cobertura` (repeatable) |
| `--audit-bundle <dir>` | Write merged `.profdata`, exports, and `audit-manifest.json` to `<dir>` |
| `--min-mcdc <pct>` | Minimum required MC/DC coverage percentage (default: `100.0`) |
| `--min-branch <pct>` | Optional minimum branch coverage percentage |
| `--min-line <pct>` | Optional minimum line coverage percentage |
| `--json` | Print machine-readable JSON report to stdout |
| `--json-out <path>` | Write machine-readable JSON report to file |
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
| `HIL_PYTHON` | Python interpreter used by the winIDEA HIL extraction bridge (default: `python3`) |

### Offline Examples

```bash
# Build, run on QEMU tc37x, enforce 100% MC/DC, and write an ISO 26262-6 audit bundle
cargo rustauto-cov \
  --target tricore-tc162-unknown-none-eabi \
  --runner qemu \
  --min-mcdc 100.0 \
  --audit-bundle target/mcdc-audit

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
| `RUSTAUTO_AUDIT_MANIFEST` | File path to write a JSON validation audit manifest |
| `RUSTAUTO_AUDIT_CACHE` | Enable (`1`, default) or disable (`0`) audit manifest caching |

### Offline Examples

Release builds on `#![no_std]` safety targets require `overflow-checks = true` in `[profile.release]` (or `-C overflow-checks=yes`), `--remap-path-prefix`, and `-Z emit-stack-sizes`. Projects scaffolded with `cargo rustauto-new` (and the bundled `examples/cargo-nostd-demo` / `examples/cargo-c-ffi-demo` demos) preconfigure these flags in `Cargo.toml` and `.cargo/config.toml`.

```bash
# Enforce ISO 26262-8 release safety flags in a project preconfigured by `cargo rustauto-new`
RUSTC_WRAPPER=rustauto-safety-check \
RUSTAUTO_SAFETY_PROFILE=release \
RUSTAUTO_AUDIT_MANIFEST=target/safety-audit.json \
  cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# Or pass mandatory release flags explicitly via RUSTFLAGS for an unconfigured project
RUSTFLAGS="-C overflow-checks=yes --remap-path-prefix=$(pwd)=/src -Z emit-stack-sizes" \
RUSTC_WRAPPER=rustauto-safety-check \
RUSTAUTO_SAFETY_PROFILE=release \
RUSTAUTO_AUDIT_MANIFEST=target/safety-audit.json \
  cargo build --offline --release --target tricore-tc18-unknown-none-eabi

# Wrap a standalone Clang invocation directly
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
| `--json` | Emit machine-readable JSON report to stdout |
| `-h`, `--help` | Print help message and exit `0` |
| `-V`, `--version` | Print version information and exit `0` |

### JSON Configuration Manifest (`--config <file.json>`)

The JSON manifest root must be an object containing any subset of the seven supported keys below. Unknown keys and type mismatches are rejected with exit code `1`.

| Key | JSON Type | Description | CLI / ELF Precedence |
| :--- | :--- | :--- | :--- |
| `entries` | `string[]` | Entry-point symbol names to analyze | Merged with repeatable `--entry <sym>` flags |
| `isrs` | `{"symbol": string, "priority": u32}[]` | Interrupt service routines and numeric preemption priorities | Merged with repeatable `--isr <sym>:<prio>` flags |
| `indirect_calls` | `{"<caller>[@offset]": string[]}` | Allowed target callees for indirect call sites (optional `@offset` in decimal or `0x` hex) | Merged with `--indirect-calls <file>` |
| `stack_overrides` | `{"<symbol>": u64}` | Manual worst-case frame size in bytes (e.g., for hand-written assembly or dynamic `alloca`) | Config-only override; takes precedence over `.stack_sizes` and disassembly |
| `max_stack` | `u64 \| null` | Maximum allowed stack usage in bytes | Overridden by `--max-stack`; overrides ELF `.stack` / `__STACK_BEGIN`..`__STACK_END` budget |
| `max_csa` | `u64 \| null` | Maximum allowed TriCore CSA frames | Overridden by `--max-csa`; overrides ELF `.csa` / `__CSA_BEGIN`..`__CSA_END` budget |
| `strict` | `boolean` | Fail on recursion, unresolved indirect calls, unknown frames, or dynamic stack allocations | Overridden by `--strict` or `--no-strict` |

Example `stack-budget.json`:

```json
{
  "entries": ["_start", "main_loop"],
  "isrs": [
    { "symbol": "can_rx_isr", "priority": 10 },
    { "symbol": "timer_isr", "priority": 20 }
  ],
  "indirect_calls": {
    "dispatch_cmd": ["handler_a", "handler_b"],
    "driver_poll@0x14": ["can_poll"]
  },
  "stack_overrides": {
    "asm_context_switch": 64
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

Native, zero-dependency RustAuto toolchain manager installed persistently at `${RUSTAUTO_HOME}/bin/rustauto-up` (default `~/.local/rustauto/bin/rustauto-up` on Unix or `%LOCALAPPDATA%\rustauto\bin\rustauto-up.exe` on Windows) and staged inside each versioned prefix at `<prefix>/bin/rustauto-up`. Supports Ed25519 cryptographic signature verification, remote HTTPS mirror downloads through corporate proxies, native Windows/Linux/macOS hosts (with in-process `.tar.gz` extraction), and air-gapped offline operation.

### Usage

```bash
rustauto-up [--home <dir>] <command> [options]
```

### Subcommands

| Subcommand | Description |
| :--- | :--- |
| `list` | List installed toolchains under `${RUSTAUTO_HOME}/toolchains/` and mark the active `current` version |
| `activate <version> [--link [name]]` | Atomically switch `${RUSTAUTO_HOME}/current` (Unix symlink, Windows directory junction, or active-version pointer file) to `toolchains/<version>`, record `previous`, and update `rustup` links |
| `rollback` | Atomically restore the previously active version recorded in `${RUSTAUTO_HOME}/previous` |
| `verify [version \| --prefix <dir>] [--public-key <path-or-hex>] [--allow-unsigned]` | Verify the detached Ed25519 signature (`MANIFEST.sha256.sig`) against trusted public keys and verify all SHA-256 file checksums in pure Rust before reporting pass |
| `uninstall <version>` | Remove `${RUSTAUTO_HOME}/toolchains/<version>`, unlink `rustauto-<version>` in `rustup`, and clear stale `current`/`previous` pointers without removing `${RUSTAUTO_HOME}/bin/rustauto-up` |
| `which [--toolchain <ver>] <tool>` | Print the resolved path to `<tool>` in the pinned or active toolchain |
| `run [--toolchain <ver>] <tool> [args...]` | Execute `<tool>` from the pinned or active toolchain with its `bin/` prepended to `PATH` and `RUSTAUTO_TOOLCHAIN_DIR` set |
| `install [archive-or-dir-or-url] [--version <ver>] [--prefix <dir>] [--link [name]] [--mirror <https-url>] [--ca-cert <pem>] [--target <host>] [--public-key <path-or-hex>] [--allow-unsigned]` | Verify the detached Ed25519 signature (`MANIFEST.sha256.sig`) and all `MANIFEST.sha256` checksums before modifying any target directory, extract archives in-process (no Unix `tar` required), and atomically install from a local archive/directory or an HTTPS mirror configured in `rustauto.toml`. `--allow-unsigned` emits a warning and is permitted only for local development builds |
| `archive [version] --output <path> [--signing-key <path>]` | Export an installed version as a deterministic offline `.tar.gz` bundle preserving `BUILD_METADATA.txt`, `SBOM.spdx.json`, and a freshly generated `MANIFEST.sha256` (optionally signed with `--signing-key`) |
| `auth <login\|status\|logout> [--mirror <https-url>] [--token <tok> \| --token-stdin]` | Store, inspect, or remove HTTPS mirror bearer tokens in `${RUSTAUTO_HOME}/credentials.toml` (mode `0600` on Unix). Credentials are never written into `rustauto.toml` or logged to stdout/stderr |
| `sign --key <path> [--key-id <id>] <input> --output <sig>` | Create a deterministic detached Ed25519 signature for `<input>` (supports raw 32-byte seed, 64-char hex, base64, or PKCS#8 PEM keys) |

### Project Manifest Resolution & `rustauto.toml` Mirror Fields

When `--toolchain <ver>` is omitted, `rustauto-up which` and `rustauto-up run` walk ancestor directories from the current working directory using the following precedence:

1. `rustauto.toml`: reads `version = "<ver>"` or `channel = "rustauto-<ver>"` (either top-level or under `[toolchain]`).
2. `rust-toolchain.toml`: reads `channel = "rustauto-<ver>"` under `[toolchain]` (strips the `rustauto-` prefix).
3. Active `${RUSTAUTO_HOME}/current` pointer fallback.

When `rustauto-up install` is invoked with no positional source argument, it reads `rustauto.toml` from the current or ancestor directories to resolve the pinned version, HTTPS mirror URL, optional corporate CA bundle, and optional custom trust root public key(s):

```toml
[toolchain]
version = "0.4.0"

[mirror]
url = "https://artifacts.corp.example/rustauto"
ca_cert = "/etc/ssl/certs/corp-root-ca.pem"

[trust]
public_key = "/etc/rustauto/enterprise-release.pub"
# Or multiple keys for seamless key rotation:
# public_keys = ["/etc/rustauto/key-2025.pub", "/etc/rustauto/key-2026.pub"]
```

### Environment Variables

| Variable | Description |
| :--- | :--- |
| `RUSTAUTO_HOME` | Root directory for managed toolchains, `bin/rustauto-up`, `trusted-keys/`, `credentials.toml`, `current`, and `previous` (default: `${HOME}/.local/rustauto` on Unix; `%LOCALAPPDATA%\rustauto` or `%USERPROFILE%\.local\rustauto` on Windows) |
| `HOME`, `LOCALAPPDATA`, `USERPROFILE` | Platform home fallbacks used by `RustAutoHome::resolve` when `RUSTAUTO_HOME` and `--home` are unset |
| `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY` | Standard proxy and bypass settings honored for all HTTPS mirror downloads (lowercase `https_proxy`, `http_proxy`, `no_proxy` are also supported) |
| `RUSTAUTO_CA_CERT`, `SSL_CERT_FILE`, `CURL_CA_BUNDLE` | Custom corporate CA certificate bundle path for HTTPS mirrors (precedence: `--ca-cert` > `rustauto.toml` `[mirror] ca_cert` > `RUSTAUTO_CA_CERT` > `SSL_CERT_FILE` > `CURL_CA_BUNDLE`) |
| `RUSTAUTO_MIRROR_URL` | Fallback HTTPS mirror base URL when neither `--mirror` nor `rustauto.toml` `[mirror] url` is set |
| `RUSTAUTO_MIRROR_TOKEN`, `RUSTAUTO_AUTH_TOKEN` | Bearer token for authenticated HTTPS mirrors (takes precedence over `${RUSTAUTO_HOME}/credentials.toml`; passed via stdin config and never logged) |
| `RUSTAUTO_PUBLIC_KEY` | Additional trusted Ed25519 public key (file path, PEM, 64-char hex, or base64) appended to the built-in release key ring |
| `RUSTAUTO_HOST_TARGET` | Override host target slug used for mirror archive selection (e.g., `linux-x86_64`, `windows-x86_64`, `macos-aarch64`) |

### Exit Codes

| Code | Meaning |
| :---: | :--- |
| `0` | Command succeeded (or `--help` / `--version` displayed; `run` forwards the child exit code) |
| `1` | Signature verification, SHA-256 integrity, HTTPS download, filesystem, manifest, or `rustup` error |
| `2` | Invalid command-line arguments |

### Examples

```bash
# Authenticate against a private enterprise HTTPS mirror (token read from stdin, stored in 0600 credentials.toml)
printf '%s' "$CORP_ARTIFACT_TOKEN" | rustauto-up auth login --mirror https://artifacts.corp.example/rustauto --token-stdin
rustauto-up auth status

# Install the pinned toolchain defined in rustauto.toml through a corporate proxy and custom CA
HTTPS_PROXY=http://proxy.corp.example:8080 \
RUSTAUTO_CA_CERT=/etc/ssl/certs/corp-root-ca.pem \
  rustauto-up install

# Inspect and cryptographically verify installed releases (Ed25519 + SHA-256)
rustauto-up list
rustauto-up verify

# Switch versions or roll back atomically
rustauto-up activate 0.4.0
rustauto-up rollback

# Resolve or execute tools according to project rustauto.toml / rust-toolchain.toml
rustauto-up which clang
rustauto-up run rustc --version
rustauto-up run --toolchain 0.4.0 rustauto-stack-analyzer app.elf --strict

# Export a signed offline bundle and reinstall it on an air-gapped machine
rustauto-up archive 0.4.0 --signing-key /secure/release.key --output /mnt/usb/rustauto-0.4.0-offline.tar.gz
rustauto-up install /mnt/usb/rustauto-0.4.0-offline.tar.gz --public-key /etc/rustauto/release.pub --link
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
- **Builder methods**: `.file()`, `.files()`, `.cpp_file()`, `.cpp_files()`, `.header()`, `.include()`, `.define()`, `.flag()`, `.c_flag()`, `.cpp_flag()`, `.opt_level()`, `.debug()`, `.warnings_into_errors()`, `.thin_lto()`, `.stack_size_section()`, `.file_prefix_map()`, `.safety_check()`, `.coverage_mode(CoverageMode::Off | CoverageMode::Mcdc)`, `.jobs()`, `.out_dir()`, `.emit_cargo_directives()`, `.compile()`.
- **Environment variables**:
  - `TARGET`, `OUT_DIR`, `OPT_LEVEL`, `NUM_JOBS`, `CARGO_MANIFEST_DIR`: standard Cargo build-script variables.
  - `RUSTAUTO_TOOLCHAIN_DIR` / `RUSTC`: toolchain discovery order (never falls back to host system compilers).
  - `RUSTAUTO_SAFETY_CHECK`: set to `0` or `false` to disable automatic `rustauto-safety-check` wrapping when `.safety_check(...)` is unset.
  - `RUSTC_WRAPPER`: fallback search path for `rustauto-safety-check` if not beside `clang`.
  - `RUSTAUTO_COV_MODE`: set to `mcdc` (automatically propagated by `cargo-rustauto-cov`) to enable `-fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc -O0 -g` unless overridden with `.coverage_mode(...)`.

### `rustauto-bmhd` — Compile-Time AURIX UCB BMHD Generator

Zero-dependency `#![no_std]` crate (`share/rustauto/crates/rustauto-bmhd`) providing `#[repr(C)]` 512-byte Boot Mode Header structs (`Tc3xxBmhd` for AURIX TC3xx / TC1.6.2 and `Tc4xxBmhd` for AURIX TC4xx / TC1.8) whose IEEE 802.3 CRC-32 (`crcbmhd` and `crcbmhd_n`) are computed at compile time via `const fn`.

### `rustauto-profile` — Bare-Metal LLVM Raw Profile v10 MC/DC Runtime API

Zero-dependency `#![no_std]` crate (`share/rustauto/crates/rustauto-profile`) wrapping `libclang_rt.profile.a` for ISO 26262-6 ASIL D MC/DC coverage collection on TriCore and RH850 with zero heap allocation, bounds-checked buffer serialization (`write_buffer`), chunked streaming (`stream_chunks`) for RAM-constrained MCUs, and IRQ+SMP synchronized counter resets.
