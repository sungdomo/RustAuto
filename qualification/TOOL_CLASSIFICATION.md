# RustAuto Tool Classification & Qualification Boundary (ISO 26262-8 Clause 11)

**Document Status**: Formal Draft (`v0.4.0`, ASIL D / TCL3 Preparation)
**Standard**: ISO 26262-8:2018 Clause 11 (Confidence in the use of software tools) and Clause 12 (Qualification of software components)
**Related Plan**: [TCL_PLAN.md](TCL_PLAN.md) · [SAFETY_MANUAL.md](SAFETY_MANUAL.md) · [QUALIFICATION_REPORT.md](QUALIFICATION_REPORT.md)

This document establishes the v1 qualified scope freeze, per-component Tool Impact (TI) / Tool Error Detection (TD) / Tool Confidence Level (TCL) classification, ECU-linked library boundary, and independent assessment (I3) readiness checklist for **RustAuto**.

---

## 1. v1 Qualified Scope Freeze vs. Excluded / v2 Scope

To support a defensible ISO 26262 ASIL D (TCL3) assessment, RustAuto separates its initial **v1 Qualified Subset** from experimental, host-only, or hardware-pending targets:

| Dimension | v1 Qualified Subset (Target Certificate) | Excluded from v1 (Deferred / v2 or Non-Safety) |
| :--- | :--- | :--- |
| **Targets** | `tricore-tc18-unknown-none-eabi` (`tc49x`/`tc4dx`, TC1.8) and `tricore-tc162-unknown-none-eabi` (`tc37x`, TC1.6.2) | All `rh850-*` targets pending `KB-001`, `KB-003`, `KB-006` silicon/probe sign-off; all `*-unknown-rustauto-eabi` (`std` + `panic=unwind`) targets |
| **Runtime Profile** | `#![no_std]` + `-C panic=abort` only | `std`, `panic=unwind`, C++ `-fexceptions` / `-frtti` |
| **Optimization Levels** | `-C opt-level=0`, `-C opt-level=2`, `-C opt-level=z` (Clang: `-O0`, `-O2`, `-Oz`) | `-O1`, `-O3`, `-Os`, bare `-O` (Clang), `-flto` / `-flto=thin` unless separately qualified |
| **Mandatory Flags** | `--remap-path-prefix=<src>=/src`, `-Z emit-stack-sizes`, `-C overflow-checks=yes` (unless documented opt-out), enforced via `rustauto-safety-check` | Unvalidated builds bypassing `rustauto-safety-check` or missing `.stack_sizes` metadata |
| **Boot Modes** | Verified on target hardware (RAM-HIL completed on TC4D9XP; PFLASH boot + TC3xx silicon validation required before certificate issuance) | Simulator-only execution without corresponding target silicon sign-off |

> **Scope Rule**: Using any target, flag, optimization level, or runtime feature listed under *Excluded from v1* invalidates the v1 tool qualification claim and requires project-specific ISO 26262-8 Clause 11 justification.

---

## 2. Per-Component Tool Impact & Classification Matrix (ISO 26262-8 Clause 11.4.2)

Tool Impact (**TI**) and Tool Error Detection (**TD**) follow ISO 26262-8:2018 Table 2 and Table 3:

- **TI1**: Cannot introduce or fail to detect errors in safety-related output.
- **TI2**: Can introduce errors or fail to detect errors in safety-related output.
- **TD1**: High confidence that malfunctions are detected by downstream process/checks.
- **TD2**: Medium confidence that malfunctions are detected.
- **TD3**: Low confidence that malfunctions are detected without dedicated tool qualification.

| Component | Role / Use Case | Potential Malfunction | TI | TD | TCL | Qualification Method (Table 4/5) | In-Repo Verification Gate |
| :--- | :--- | :--- | :---: | :---: | :---: | :--- | :--- |
| `rustc` (1.101.0 + patch) | Compiles Rust source to target LLVM IR / objects | Silent miscompilation, wrong ABI, broken panic/overflow lowering | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation) | `make test-validation`, `make test-fls-validation`, `make test-compiletest`, `make test-core-alloc`, `make test-abi-torture`, `make test-rust-fuzz`, `make test-qual-negative`, `make test-qkit` |
| `clang` / `clang++` (LLVM 22.1.8) | Compiles C11 / C++17 source to target objects | Silent miscompilation, wrong calling convention, UB mishandling | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation) | `make test-c-diff`, `make test-c-fuzz`, `make test-abi-torture`, `make test-qual-negative`, SuperTest (if C/C++ in v1) |
| `rust-lld` / `lld` (LLD 22.1.8) | Links objects, resolves relocations, emits ELFs | Wrong relocation, silent truncation/overflow, dropped init sections | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation) | `make test-link`, `make test-qual-negative`, `make test-illd-interop` |
| `llvm-ar` | Archives `.o` into static libraries | Missing/corrupted archive member | TI2 | TD2 | **TCL2** | Method 1c (Tool Validation) / link check | `make test-link`, `make test-standalone-c` |
| `rustauto-safety-check` | Enforces mandatory build flags & emits audit manifest | Fails to reject forbidden flags (e.g., `panic=unwind`, `-O3`) | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation, negative suite) | `make test-qual-negative`, `make test-safety`, `make test-qkit` |
| `rustauto-stack-analyzer` | Worst-case stack, call-graph, and TriCore CSA budgeting | Under-reports stack depth or misses ISR preemption/CSA | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation, positive + negative) | `make test-stack-analyzer`, `make test-qual-negative` |
| `cargo-rustauto-cov` + `llvm-profdata` / `llvm-cov` | Collects/reports ISO 26262-6 MC/DC coverage | False-positive 100% MC/DC pass or corrupt profile parsing | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation, fail-closed tests) | `make test-mcdc`, `make test-qual-negative` |
| `lsl-to-ld.py` | Translates TASKING `.lsl` scripts to LLD scripts | Misplaced memory region or broken copy/clear table | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation) | `make test-illd-interop`, `scripts/lsl-to-ld.py --self-test` |
| `rlink-to-ld.py` | Translates Renesas `.sub` link scripts to LLD scripts | Misplaced memory region or wrong ROM/RAM role mapping | TI2 | TD3 | **TCL3** | Method 1c (Tool Validation, v2 RH850) | `tests/test_rlink_to_ld.py`, `scripts/rlink-to-ld.py --self-test` |
| `clang-tidy` + `clang-tidy-report.py` | Static analysis & compliance/deviation report export | Missed diagnostic or false `pass` in matrix | TI2 | TD2 | **TCL2** | Method 1c + external MISRA analyzer | `tests/test_clang_tidy_report.py` |
| `clippy-driver` + `clippy-report.py` | Rust `#![no_std]` static analysis & compliance/deviation report export | Missed lint diagnostic, undocumented suppression, or false `pass` in matrix | TI2 | TD2 | **TCL2** | Method 1c + manual review / external verification | `tests/test_clippy_report.py`, `scripts/clippy-report.py --self-test` |
| `rustauto-self-test` | Verifies installed archive checksums, SBOM, & smoke compile | Accepts tampered/incomplete toolchain prefix | TI2 | TD2 | **TCL2** | Method 1c (Negative tampering tests) | `tests/test_release_packaging.py`, `make test-qkit` |
| `verify-tricore-flash-elf.py` | Validates TriCore Flash ELF/BMHD preconditions | Fails to catch invalid entry/PFLASH layout | TI2 | TD2 | **TCL2** | Method 1c (Self-test + malformed ELFs) | `scripts/verify-tricore-flash-elf.py --self-test` |
| `scripts/run-qkit.py` | Runs Customer QKit & generates `TQR.json` / `TQR.md` | False `PASS` TQR on failed gate | TI2 | TD2 | **TCL2** | Method 1c (Mock fail-closed self-test) | `tests/test_run_qkit.py`, `make test-qkit` |
| `rustauto-image` | Converts ELF to binary/SREC/HEX flash images | Corrupt output image bytes or address offset | TI2 | TD2 | **TCL2** | Method 1c / downstream flash CRC | `cargo test -p rustauto-image` |
| `rustauto-runner` | Launches QEMU/GDB/external HIL runners | Misreports exit code or register readout | TI2 | TD2 | **TCL2** | Method 1b/1c (Verification environment) | `make qemu-smoke`, `cargo test -p rustauto-qemu-runner` |
| `cargo-rustauto-new` | Scaffolds starter project templates | Generates wrong default flag (caught by `safety-check`) | TI2 | TD1 | **TCL1** | Downstream build & `rustauto-safety-check` | `cargo test -p cargo-rustauto-new` |
| `rustauto-up` | Downloads/installs/activates toolchain archives | Corrupted install (caught by SHA-256 + `self-test`) | TI2 | TD1 | **TCL1** | Archive SHA-256 & `rustauto-self-test` | `tests/test_cli_contracts.py` |
| `rustfmt`, `clangd` | Developer formatting and IDE navigation | Cosmetic/advisory diagnostic error | TI1 | — | **TCL1** | No qualification required (not primary safety proof) | `make lint` |

---

## 3. ECU-Linked Target Library Boundary (ISO 26262-8 Clause 12 / Part 6)

Code linked into the target ECU binary is **not** covered by Clause 11 tool qualification. Each linked component must either be qualified as a software component (Clause 12 / Part 6 SEooC with requirements, static analysis, and target MC/DC) or explicitly treated as unqualified reference code integrated and verified by the OEM/Tier-1:

| Linked Component | Classification Boundary | v1 Ownership & Qualification Plan |
| :--- | :--- | :--- |
| `core`, `compiler_builtins` (`tricore-tc162`/`tc18`) | Target software library (Clause 12 / Part 6) | Automated boundary & symbol audit (`make test-clause12-audit`); expand with full target MC/DC before certificate |
| `alloc` | Target software library | **Excluded from v1 ASIL D baseline** (dynamic allocation disallowed unless explicitly qualified by project) |
| `libc.a`, `libm.a`, `stack_protector.c`, `crt0.s` | Target software library (C11/C++17) | **Excluded from v1 Rust-only baseline**; if C11/C++17 is included, qualify via Solid Sands SuperGuard + target MC/DC |
| `std`, `unwind`, `panic_unwind`, `libc++.a` | Target software library | **Excluded from v1** (`*-unknown-rustauto-eabi` and `-fexceptions` non-safety only) |
| `crates/rustauto-atomic64` | Target software library | Optional fallback for 64-bit atomics; qualify as ECU component or restrict hot paths to `<= 32`-bit atomics |
| `crates/rustauto-profile` | Verification-only instrumentation crate | **Not linked into production ECU binaries** (coverage builds only) |
| `crates/rustauto-tricore`, `crates/rustauto-rh850` | Hardware Abstraction Layer (HAL) | **Unqualified reference code** — OEM/Tier-1 must verify/qualify any integrated driver against silicon UM & errata |
| `bsp/*/start.s`, `bsp/*/*.x`, `bsp/*/*.ld` | Startup & linker reference templates | **Unqualified reference templates** — must be reviewed, adapted, and verified on ECU hardware (incl. PFLASH boot) |

---

## 4. Upstream Errata Triage, LTS Governance & I3 Assessor Readiness Checklist

| Readiness Item | Status | Required Action Before Formal ASIL D Certificate |
| :--- | :---: | :--- |
| **Per-binary TIA & Library Boundary** | In Repo (Draft) | Review this matrix with accredited I3 assessor (TÜV SÜD / TÜV Rheinland / exida) during concept phase |
| **Fail-Closed Negative Test Suite** | In Repo | `scripts/test-qualification-negative.py` (`make test-qual-negative`) verifying rejection of invalid/conflicting flags, response files, syntax/asm errors, undefined symbols, memory overflows, indirect/cyclic stack checks, and 5-condition MC/DC / truncated raw profiles |
| **Customer Qualification Kit (QKit)** | In Repo | `scripts/run-qkit.py` (bundled in release archives, `make test-qkit`, optional `--qemu-tricore`) producing deterministic `TQR.json` / `TQR.md` in customer environment |
| **Deterministic Release Packaging** | In Repo | Fixed `__pycache__`/`.pyc` leak in `package-release.sh` & `install-toolchain.sh`; verified via `tests/test_release_packaging.py` |
| **FLS-Mapped `#![no_std]` Validation Suite** | In Repo (Core Subset) | `scripts/test-fls-validation.py` (`make test-fls-validation`) covering arithmetic, IEEE-754, enums/niches/layout, generics/dyn/closures, `Drop`, `MaybeUninit`/volatile, `panic=abort`, and stack canary; expand to full commercial FLS conformance before certificate |
| **Clause 12 `compiler_builtins` Audit** | In Repo | `scripts/audit-target-libs.py` (`make test-clause12-audit`) verifying boundary inputs, zero undefined/`alloc`/`std` symbols, and TC1.6.2 soft-float vs. TC1.8 DFPU |
| **Bidirectional Traceability** | In Repo | `qualification/traceability.json` + `scripts/verify-traceability.py` cross-checking `FLS` ↔ `REQ-*` ↔ tests ↔ `TQR.json` |
| **`rustc` Compiletest Suite** | In Repo | `scripts/run-compiletest.py` (`make test-compiletest`) covering `ui`, `codegen-llvm`, `assembly-llvm`, and QEMU `run-pass`, plus local `x.py` bridge (`make test-compiletest-upstream`) |
| **Rust Differential Fuzzer & Rustlantis Adapter** | In Repo | `scripts/rust-fuzz-qemu.py` (`make test-rust-fuzz`) running deterministic UB-free `#![no_std]` Rust programs across `-O0`/`-O2`/`-Oz` on QEMU `tc37x` + TC1.8/RH850 ELF+DWARF, plus external `--rustlantis-bin` adapter (`make test-rustlantis`) |
| **Custom `#![no_std]` Harness & `core`/`alloc` Suite** | In Repo | `scripts/test-core-alloc.py` (`make test-core-alloc`) executing 24 `core`/`alloc` `#[test_case]` tests via `custom_test_frameworks` and coalescing `FreeListAlloc` on QEMU `tc37x` + fail-closed negative test + TC1.8/RH850 ELF+DWARF |
| **Bidirectional ABI & C-Interop Torture Suite** | In Repo | `scripts/test-abi-torture.py` (`make test-abi-torture`) exercising `S1..S32`, packed/aligned structs, register exhaustion/spills, `i64` backfill, unions/enums, callbacks, `varargs`+`va_copy`, and nested `sret` across matched & cross-opt pairings on QEMU `tc37x` + TC1.8/RH850 EABI/CC-RH ELF+DWARF |
| **C11/C++17 Conformance Suite** | Pending (if in v1) | License and execute **Solid Sands SuperTest** (+ **SuperGuard** for `libc`/`libm`) on target hardware across v1 flags |
| **Physical Silicon & PFLASH Boot** | Partial | TC4D9XP RAM-HIL complete; run full validation + **PFLASH boot** on physical TC3xx and TC4xx boards (RH850 deferred to v2) |
| **Upstream Errata & LTS Branch** | In Repo (Baseline) | Baseline ledger in `qualification/upstream_errata.json` & [UPSTREAM_ERRATA.md](UPSTREAM_ERRATA.md) (`scripts/check-upstream-errata.py`); continue ongoing triage & SLA on frozen LTS branch |
| **I3 Independent Assessment** | Pending | Engage independent ISO 26262 assessor (I3) for concept review, process audit, frozen evidence review, and certificate issuance |
