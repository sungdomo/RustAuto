# AGENTS.md — RustAuto Local Verification, Lint & CI Guide

This guide documents how to run every RustAuto CI check group locally—including formatting, static analysis, host verification, and full compiler qualification—so contributors and coding agents can reproduce CI behavior accurately.

## Prerequisites

- **Lint & pre-commit setup**:
  Install the pinned pre-commit hooks once after cloning:
  ```bash
  pre-commit install
  ```
  Required Rust components for local linting (matching CI toolchain `1.101.0`):
  ```bash
  rustup component add rustfmt clippy
  ```
  Optional host linters used by `make lint` (also checked in `scripts/check-env.sh`):
  - `ruff` (`0.17.6`)
  - `shellcheck` (`shellcheck-py==0.11.0.1` or system `shellcheck`)
  - `pyyaml` (`pyyaml==6.0.2`, required by `scripts/check-hygiene.py`)
  - `pre-commit`
- **Host verification (`make all`)**: LLVM 22 (`llvm-tblgen-22`, `llvm-dwarfdump-22`), `binutils`, `qemu-system-misc` (`qemu-system-tricore`), `gdb-multiarch`, `cmake`, `python3`, and Rust `1.101.0`.
- **Full compiler & validation suites**: Require `patchelf`, pinned FFI tools (`bindgen-cli` `0.72.1` and `cbindgen` `0.29.2` staged under `build/ffi-tools/bin`), and pinned upstream LLVM 22.1.8 and Rust 1.101.0 sources (~40+ GiB free disk space):
  ```bash
  bash scripts/sync-upstream.sh --confirm
  ```
  After syncing, build out-of-tree LLVM 22 (`build/llvm-rustc`) and stage-1 `rustc` (`upstream/rust/build/x86_64-unknown-linux-gnu/stage1`) as defined in the `build-compiler` job of `.github/workflows/rustauto-ci.yml`.

## Local Commands Matching CI Jobs

### 1. Format & Static Lint (`lint`)

Run these commands before opening or updating a pull request:

```bash
# Format all workspace and standalone Rust crates in place
make fmt

# Check Rust formatting across workspace and standalone crates without modifying files
make fmt-check

# Run the full CI lint suite locally (rustfmt, clippy, ruff, shellcheck, file hygiene)
make lint

# Run all pre-commit hooks across the repository
pre-commit run --all-files
```

`make lint` runs the exact checks enforced by the `lint` job in `.github/workflows/rustauto-ci.yml`:

1. `make fmt-check` (`cargo fmt --all -- --check` plus the 9 standalone `Cargo.toml` manifests)
2. `cargo clippy --workspace --all-targets -- -D warnings` and `cargo clippy --manifest-path crates/rustauto-atomic64/Cargo.toml --all-targets -- -D warnings`
3. `ruff check --select E4,E7,E9,F scripts/ tests/ bsp/`
4. `shellcheck scripts/*.sh`
5. `python3 scripts/check-hygiene.py` (trailing whitespace, EOF newlines excluding `patches/` and `tests/mcdc/target/`, YAML validation, and rejecting `${{` expressions inside GitHub Actions `run:` blocks)

### 2. Host Fast Verification (`host-fast`)

Runs environment checks, patch integrity checks, TableGen verification for TriCore and RH850, and offline host workspace, `rustauto-atomic64` host parity, C runtime, Python `unittest` (`tests/test_elf32_util.py`, `tests/test_hil_common.py`, `tests/validation/test_qemu_trace_tailing.py`, `tests/test_generate_sbom.py`), flash-ELF, CLI contract, startup parity, and QEMU smoke tests:

```bash
make all
```

You can also run the offline host test suite directly (including `test-c-runtime-host`, `test-python-host`, Cargo workspace tests, `rustauto-atomic64` host parity tests, and script self-tests):

```bash
make test
```

### 3. Shared Sysroot, C/C++ Runtime & Staged Toolchain (`build-compiler`)

Builds out-of-tree LLVM 22 and stage-1 `rustc` (if not already built), provisions the pinned FFI tools (`bindgen-cli` `0.72.1` and `cbindgen` `0.29.2`) into `build/ffi-tools/bin` (with `patchelf` installed for relocatable RPATH patching), then builds the 6 `#![no_std]` bare-metal Rust sysroots (plus 4 `std` targets when built), 64-bit atomic shim, RH850/TriCore HALs, 8 C11/C++17 multilib runtimes (`tricore/tc162`, `tricore/tc18`, `rh850/g3m`, `rh850/g4mh`, `rh850/g4mh-fxu`, `rh850/g3m-ccrh`, `rh850/g4mh-ccrh`, `rh850/g4mh-fxu-ccrh`), safety CLIs, and stages the self-contained toolchain under `build/toolchain`:

```bash
make build-llvm
make build-rustc
(
  cd /tmp
  RUSTFLAGS="-C link-arg=-Wl,-rpath,\$ORIGIN/../lib" \
    cargo install --locked --root "$OLDPWD/build/ffi-tools" --version 0.72.1 bindgen-cli
  RUSTFLAGS="-C link-arg=-Wl,-rpath,\$ORIGIN/../lib" \
    cargo install --locked --root "$OLDPWD/build/ffi-tools" --version 0.29.2 cbindgen
)
make LLC=build/llvm-rustc/bin/llc \
     build-sysroot build-atomic64 build-rh850-hal build-tricore-hal \
     build-c-runtime build-safety-tools install-toolchain
```

### 4. Rustc, ISA, Safety & HIL ELF Validation (`validate-rustc-isa`)

Validates LLVM codegen, direct stage-1 `rustc`, `core`/`alloc`, LLD linking, ABI, FPU, optimization matrix & size compression, safety/reproducibility (`build/validation/reproducibility.sha256`), extended ISA, RH850/TriCore ISA, and RAM-only HIL ELFs:

```bash
make LLC=build/llvm-rustc/bin/llc \
     test-codegen test-rustc test-core test-link test-alloc test-abi test-fpu \
     test-opt-levels test-opt-size test-safety \
     test-validation test-isa-ext test-rh850-isa test-tricore-isa \
     build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv build-u2b24e-ram-loader \
     test-qual-negative test-fls-validation test-clause12-audit test-compiletest test-core-alloc test-abi-torture test-rust-fuzz test-qkit
```

> Note: `test-rh850-isa` recursively runs `build-u2b24e-hil-c` and `build-u2b24e-hil-std`, and `test-tricore-isa` recursively runs `build-tc4d9-hil`, `build-tc4d9-hil-ext`, `build-tc4d9-hil-hv`, `build-tc4d9-hil-c`, `build-tc4d9-hil-smp`, `build-tc4d9-hil-std`, and `build-tc4d9-hil-std-smp`. Do not pass those duplicate targets separately.

### 5. Clang, C/C++ Runtime, Std, Examples, LTO, Fuzz & Coverage (`validate-clang-runtime-and-fuzz`)

Validates `llvm-lit`, Clang C11/C++17, C/Rust FFI, QEMU differential torture, installed toolchain, standalone C/C++17, target `std` + `panic=unwind`, C++/Rust unwind interop, CMake/Cargo examples, Full/Thin/cross-language LTO, randomized C11 fuzzing, AURIX iLLD interop, ISO 26262-6 MC/DC coverage, and static stack analysis:

```bash
make LLC=build/llvm-rustc/bin/llc \
     test-lit test-clang test-c-ffi test-c-diff \
     test-installed-c-ffi test-standalone-c test-startup-parity test-std test-std-cpp-interop test-cmake-example \
     test-cargo-example test-cargo-std-example test-cargo-c-ffi test-cargo-multicore test-lto test-c-fuzz \
     test-illd-interop test-mcdc test-stack-analyzer
```

### 6. Release & Self-Contained Toolchain Packaging (`package-artifacts`)

Builds and verifies the reproducible base release archive (`build/release/rustauto-0.4.0-linux-x86_64.tar.gz`), the standalone SPDX 2.3 SBOM (`build/release/rustauto-0.4.0-linux-x86_64.spdx.json`), and the self-contained full toolchain archive (`build/release/rustauto-0.4.0-linux-x86_64-full.tar.gz`), along with their `.sha256` checksum files (`*.tar.gz.sha256` and `build/release/rustauto-0.4.0-linux-x86_64.spdx.json.sha256`), standalone packaging checks, and clean-room tarball smoke test:

```bash
make LLC=build/llvm-rustc/bin/llc \
     build-safety-tools package-release package-toolchain
bash scripts/test-release-tarball.sh "build/release/rustauto-${RUSTAUTO_VERSION}-linux-x86_64-full.tar.gz"
```

## Guardrails & Workspace Boundaries

- **No lint suppressions**: Fix reported issues in code rather than adding `#[allow(...)]`, `# noqa`, or `# shellcheck disable=...`, and do not weaken compiler or linter flags.
- **Workspace scope**: `Cargo.toml` defines the 16 host workspace crates (`rustauto-targets`, `rustauto-elf`, `rustauto-capture`, `rustauto-abi-harness`, `rustauto-qemu-runner`, `rustauto-stack-analyzer`, `rustauto-ffi-checker`, `rustauto-profile`, `rustauto-bmhd`, `rustauto-image`, `rustauto-size`, `rustauto-prof`, `rustauto-a2l`, `cargo-rustauto-cov`, `cargo-rustauto-new`, `rustauto-cc`) with zero external crate dependencies. Do not modify `upstream/` or the excluded bare-metal crates during workspace Clippy/formatting runs.
- **Patch integrity**: Do not auto-format or strip trailing whitespace from `patches/*.patch`, as unified diff context lines must remain intact for `make check-patches`.

## PR Merge, CI & Hygiene Guardrails

- **Per-PR squash merge via GitHub**: Merge PRs individually with `gh pr merge <N> --squash --delete-branch` (never local `git merge --no-ff refs/remotes/pr/<N>` onto `main`). Repository settings enforce `allow_merge_commit: false`, `delete_branch_on_merge: true`, `PR_TITLE`, and `BLANK` commit body so `main` stays linear without back-merge noise. If a PR conflicts with `main`, resolve/rebase on the PR branch, push the PR branch, verify locally, then run `gh pr merge <N> --squash --delete-branch` and pull `main`.
- **CI workflow invariants**: Keep `on.pull_request` disabled in `.github/workflows/rustauto-ci.yml`, keep `concurrency` set to `group: ${{ github.workflow }}-${{ github.ref }}` with `cancel-in-progress: true`, pin all external `uses:` references to 40-character lowercase commit SHAs, keep `release` gated on both `lint` and `qualification-suite` (`needs: [lint, qualification-suite]`), and define explicit `timeout-minutes` on every workflow job.
- **Qualification tables & test churn**: Never overwrite live TC4D9XP hardware tables in `qualification/BENCHMARKS.md` or `qualification/ABI_INTEROP.md`. After running host-only `make test-vendor-abi`, restore expected churn (`git checkout -- qualification/ABI_INTEROP.md`) before committing.

## Targets Excluded from CI

Do **not** wire the following targets into `.github/workflows/rustauto-ci.yml`:

- `test-vendor-abi` and `bench-vendor`: require proprietary vendor compilers (`tricore-elf-gcc` from AURIX GCC and `ccrh` from Renesas CC-RH).
- `test-compiletest-upstream`: requires the full `upstream/rust/tests/` checkout (not stored in `compiler-cache`); run locally after `scripts/sync-upstream.sh --confirm` and `make build-rustc`.
- `test-rustlantis`: requires an external Rustlantis generator binary (`RUSTLANTIS_BIN=/path/to/rustlantis-generate`, kept outside `Cargo.lock`).
- `hil-tc4d9*`, `hil-u2b24e*`, `*-hil`: require live AURIX TC4D9XP / RH850 U2B24E hardware debug probes (`iC7mini` + `winIDEA` or Renesas E2).
