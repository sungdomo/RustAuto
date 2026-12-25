# RustAuto Developer & Coding Agent Guide

This repository enforces identical formatting and static analysis checks locally, in Git pre-commit hooks, and in GitHub Actions (`.github/workflows/rustauto-ci.yml`).

## Quick Setup

Install the pinned pre-commit hooks once after cloning:

```bash
pre-commit install
```

Required Rust components for local linting (matching CI toolchain `1.100.1`):

```bash
rustup component add rustfmt clippy
```

Optional host linters used by `make lint` (also checked in `scripts/check-env.sh`):
- `ruff` (`0.17.6`)
- `shellcheck` (`shellcheck-py==0.11.0.1` or system `shellcheck`)
- `pre-commit`

## Verification Commands

Run these commands before opening or updating a pull request:

```bash
# Format all workspace Rust crates in place
make fmt

# Check Rust formatting without modifying files
make fmt-check

# Run the full CI lint suite locally (rustfmt, clippy, ruff, shellcheck)
make lint

# Run all pre-commit hooks across the repository
pre-commit run --all-files

# Run offline host verification (env check, patch sync, TableGen, workspace unit tests)
make all
```

### Exact CI `lint` Commands

`make lint` runs the exact checks enforced by the `lint` job in `.github/workflows/rustauto-ci.yml`:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `ruff check --select E4,E7,E9,F scripts/`
4. `shellcheck scripts/*.sh`

## Guardrails & Workspace Boundaries

- **No lint suppressions**: Fix reported issues in code rather than adding `#[allow(...)]`, `# noqa`, or `# shellcheck disable=...`, and do not weaken compiler or linter flags.
- **Workspace scope**: `Cargo.toml` defines the 5 host workspace crates (`rustauto-targets`, `rustauto-elf`, `rustauto-abi-harness`, `rustauto-qemu-runner`, `rustauto-stack-analyzer`). Do not modify `upstream/` or the excluded bare-metal crates during workspace Clippy/formatting runs.
- **Patch integrity**: Do not auto-format or strip trailing whitespace from `patches/*.patch`, as unified diff context lines must remain intact for `make check-patches`.
