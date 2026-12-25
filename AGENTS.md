# RustAuto Agent & Local Verification Guide

This file documents the local commands that correspond to the `host-fast` and `qualification-suite` jobs in `.github/workflows/rustauto-ci.yml`.

## 1. Fast Offline Host Verification (`host-fast`)

Run the full offline host verification suite (environment check, patch integrity, TableGen verification for TriCore/RH850, and workspace unit + QEMU smoke tests):

```bash
make all
```

`make all` executes the following targets in order:
- `make check-env` — runs `bash scripts/check-env.sh` to verify required host tools (`llvm-tblgen`, `clang`, `lld`, `qemu-system-tricore`, `rustc`/`cargo`, etc.).
- `make check-patches` — validates `patches/llvm-22-rustauto.patch` and `patches/rust-1.100-rustauto.patch`.
- `make verify-tblgen` — runs `llvm-tblgen` across TriCore and RH850 `.td` definitions.
- `make test` — runs `cargo test --workspace` across all offline host crates.

## 2. Full Compiler Validation & Packaging (`qualification-suite`)

The `qualification-suite` job requires the pinned upstream LLVM 22.1.8 and Rust 1.100.1 sources (`~40+ GiB` disk space) and prebuilt out-of-tree LLVM + stage-1 `rustc` binaries.

### Prerequisites (one-time or after patch/backend updates)

1. Sync pinned upstream sources and apply RustAuto patches:
   ```bash
   bash scripts/sync-upstream.sh --confirm
   ```
2. Build out-of-tree LLVM 22 (`TriCore;RH850`, `clang`, `lld`) into `build/llvm-rustc` and stage-1 `rustc` into `upstream/rust/build/x86_64-unknown-linux-gnu/stage1` (see `.github/workflows/rustauto-ci.yml` for the exact CMake and `x.py` invocations).

### Full Qualification Make Invocation

Once `build/llvm-rustc/bin/llc` and the stage-1 `rustc` compiler are built, run the exact validation and packaging command used by `qualification-suite`:

```bash
make LLC=build/llvm-rustc/bin/llc \
     build-sysroot build-atomic64 build-rh850-hal build-tricore-hal \
     test-codegen test-rustc test-core test-link test-alloc test-abi test-fpu \
     test-opt-levels test-opt-size test-safety \
     test-validation test-isa-ext test-rh850-isa test-tricore-isa \
     build-u2b24e-hil build-u2b24e-hil-ext build-u2b24e-hil-hv build-u2b24e-hil-c build-u2b24e-hil-std \
     build-tc4d9-hil-c build-tc4d9-hil-smp build-tc4d9-hil-std build-tc4d9-hil-std-smp \
     build-c-runtime test-lit test-clang test-c-ffi test-c-diff \
     install-toolchain test-installed-c-ffi test-standalone-c test-std test-std-cpp-interop test-cmake-example \
     test-cargo-example test-cargo-std-example test-cargo-c-ffi test-lto test-c-fuzz \
     test-illd-interop test-mcdc test-stack-analyzer \
     package-release all
```

Individual qualification targets can also be run directly once the toolchain is staged (e.g., `make install-toolchain`, `make test-illd-interop`, `make test-mcdc`, `make test-stack-analyzer`, `make test-vendor-abi`, `make package-release`).

## 3. CI Trigger & Gate Behavior

- `host-fast` runs on every `push` to `main`, `pull_request` targeting `main`, `v*` tag, `schedule`, and `workflow_dispatch`.
- `qualification-suite` runs unconditionally on `workflow_dispatch`, `schedule`, and `refs/tags/v*`, and on any `pull_request` or `push` that modifies files outside documentation-only paths (`docs/`, `qualification/`, `README.md`, and root `*.md` files). If the diff base is missing or the changed-file list is empty, CI fails closed and runs `qualification-suite`.
- `ci-gate` runs with `if: always()` after `host-fast` and `qualification-suite` and serves as the single required branch-protection check.
