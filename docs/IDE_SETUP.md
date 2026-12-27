# RustAuto IDE, Linting, and Formatting Setup Guide

RustAuto bundles a complete set of IDE, static analysis, and formatting tools in every self-contained toolchain install (`build/toolchain` or `~/.local/rustauto/toolchains/<version>` with an active `~/.local/rustauto/current` symlink), eliminating manual sysroot or toolchain overrides for TriCore and RH850 firmware projects.

## Bundled IDE & Developer Tools

When you install RustAuto via `./scripts/install-toolchain.sh --link`, the installer verifies `MANIFEST.sha256`, atomically installs into `~/.local/rustauto/toolchains/<version>`, updates `~/.local/rustauto/current`, and links both `rustauto-<version>` and `rustauto` in `rustup`. The toolchain prefix includes:

| Component | Path in Toolchain Prefix | Purpose |
| :--- | :--- | :--- |
| `rust-src` | `lib/rustlib/src/rust/library/` | Full `core`, `alloc`, `std`, and `proc_macro` sources for `rust-analyzer` go-to-definition and type inference |
| `rust-analyzer-proc-macro-srv` | `libexec/rust-analyzer-proc-macro-srv` (symlinked in `bin/`) | Procedural macro expansion server automatically discovered by `rust-analyzer` |
| `clippy-driver` & `cargo-clippy` | `bin/clippy-driver`, `bin/cargo-clippy` | Target-aware Rust static analysis (`cargo clippy`) |
| `rustfmt` & `cargo-fmt` | `bin/rustfmt`, `bin/cargo-fmt` | Canonical Rust code formatting (`cargo fmt`) |
| `clangd` | `bin/clangd` | LLVM 22 C11 / C++17 language server with TriCore and RH850 target awareness |
| `BUILD_METADATA.txt` & `MANIFEST.sha256` | Toolchain root | Release provenance metadata and offline SHA-256 integrity manifest (`--verify`) |

## 1. Install, Pin, and Manage Versioned Toolchains

```bash
tar -xzf rustauto-0.4.0-linux-x86_64-full.tar.gz
cd rustauto-0.4.0-linux-x86_64
./scripts/install-toolchain.sh --link
```

This installs side-by-side into `~/.local/rustauto/toolchains/0.4.0`, updates `~/.local/rustauto/current -> toolchains/0.4.0`, and links both `rustauto-0.4.0` and `rustauto` in `rustup`. Multiple ECU programs can install and switch qualified releases independently:

```bash
# List installed versions and active marker
./scripts/install-toolchain.sh --list

# Verify installed files against MANIFEST.sha256
./scripts/install-toolchain.sh --verify          # Active version (or pass <version>)

# Switch active release or roll back to the previous active release
./scripts/install-toolchain.sh --activate 0.3.0
./scripts/install-toolchain.sh --rollback

# Cleanly remove a retired release and unlink rustauto-<version>
./scripts/install-toolchain.sh --uninstall 0.3.0
```

Pin each repository to a qualified RustAuto release by checking in `rust-toolchain.toml` at the project root (included in `examples/cargo-nostd-demo`, `examples/cargo-std-demo`, and `examples/cargo-c-ffi-demo`):

```toml
[toolchain]
channel = "rustauto-0.4.0"
```

With `rust-toolchain.toml` present, plain `cargo build`, `cargo clippy`, `cargo fmt`, and `rust-analyzer` select the pinned `rustauto-0.4.0` release automatically without `+rustauto` overrides.

If you install to a custom prefix (for example `/opt/rustauto`), pass `--prefix /opt/rustauto --link rustauto` and update `clangd.path` and `--query-driver` in `.vscode/settings.json` accordingly (or point them at `${env:HOME}/.local/rustauto/current/bin/clangd`).

## 2. VS Code Setup (`rust-analyzer` + `clangd`)

Install the standard VS Code extensions:
- **rust-analyzer** (`rust-lang.rust-analyzer`)
- **clangd** (`llvm-vs-code-extensions.vscode-clangd`)

Starter workspace templates are provided directly in the bundled examples:
- `examples/cargo-nostd-demo/.vscode/settings.json` — `#![no_std]` Rust firmware (TriCore / RH850)
- `examples/cargo-c-ffi-demo/.vscode/settings.json` and `examples/cargo-c-ffi-demo/.clangd` — Mixed Rust + C11/C++17 FFI firmware
- `examples/cmake-cpp-demo/.vscode/settings.json` and `examples/cmake-cpp-demo/.clangd` — Standalone C11/C++17 CMake firmware

### Minimal `.vscode/settings.json` for `#![no_std]` Rust Firmware

```json
{
  "rust-analyzer.cargo.target": "tricore-tc162-unknown-none-eabi",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {
    "RUSTUP_TOOLCHAIN": "rustauto"
  },
  "rust-analyzer.server.extraEnv": {
    "RUSTUP_TOOLCHAIN": "rustauto"
  },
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

## 3. `clangd` Setup for C11 / C++17 Firmware

For CMake projects (`examples/cmake-cpp-demo`), generate `compile_commands.json` using one of the bundled toolchain files in `cmake/`:

```bash
cmake -S examples/cmake-cpp-demo -B examples/cmake-cpp-demo/build \
  -DCMAKE_TOOLCHAIN_FILE=cmake/tricore-tc37x.cmake \
  -DCMAKE_EXPORT_COMPILE_COMMANDS=ON
```

For standalone C/C++ files or Cargo `build.rs` C/C++ FFI sources without a CMake build directory (`examples/cargo-c-ffi-demo/csrc`), place a `.clangd` file in the project root:

```yaml
CompileFlags:
  Add:
    - --target=tricore-unknown-none-eabi
    - -mcpu=tc37x
    - -ffreestanding
```

Switch `--target=` and `-mcpu=` for other targets:
- TriCore TC1.8 (TC4xx): `--target=tricore-unknown-none-eabi`, `-mcpu=tc49x`
- RH850 G3M/G3KH: `--target=rh850-unknown-none-eabi`, `-mcpu=rh850g3m`
- RH850 G4MH: `--target=rh850-unknown-none-eabi`, `-mcpu=rh850g4mh`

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
