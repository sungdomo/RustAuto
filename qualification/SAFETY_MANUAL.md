# RustAuto Compiler Safety Manual (ISO 26262-8 Clause 11 — TCL3 Draft)

This Safety Manual defines the verified toolchain configuration, mandatory compiler flags, ABI contracts, floating-point semantics, and known limitations for **RustAuto** targeting **Infineon AURIX TriCore** and **Renesas RH850** automotive MCUs.

## 1. Qualified Toolchain Baseline

- **Frontend / Compiler Driver**: `rustc` pinned to upstream tag `1.101.0` (staged with `patches/rust-1.101-rustauto.patch`).
- **Backend / Code Generator**: LLVM `llvmorg-22.1.8` with out-of-tree `TriCore` and `RH850` backends (`llvm-targets/TriCore`, `llvm-targets/RH850`).
- **Linker**: Upstream LLD (`LLD 22.1.8`, installed as `rust-lld`) with TriCore (`EM_TRICORE = 44`, `EF_TRICORE_*`, `R_TRICORE_24REL` long-branch thunks, Infineon/GNU-aligned `R_TRICORE_16SM=5`/`16SB=48`/`HI=6`/`LO=7`/`LO2=8`/`18ABS=9`/`15REL=11`/`16OFF=19`/`8ABS=20`/`16ABS=21`/`RELAX=82`, RustAuto-only `16S2=83`/`16S3=84`, `R_TRICORE_PCXI=85`) and RH850 (`EM_V800 = 36`, `EF_RH850_ABI`) support (`patches/llvm-22-rustauto.patch`).
- **Supported Targets**:
  - `#![no_std]` + `panic=abort` (zero-overhead safety baseline, 6 targets):
    - `tricore-tc162-unknown-none-eabi` (Infineon AURIX TC2xx / TC3xx, `-mcpu=tc37x`, `+tc162,+fpu`, `EF_TRICORE_V1_6_2 = 0x100000`)
    - `tricore-tc18-unknown-none-eabi` (Infineon AURIX TC4xx, `-mcpu=tc49x`, `+tc18,+fpu,+dfpu,+hv`, `EF_TRICORE_V1_8 = 0x80000`)
    - `rh850-g3m-unknown-none-eabi` (Renesas RH850/F1x, `-mcpu=rh850g3m`, `+g3m,+fpu`)
    - `rh850-g4mh-unknown-none-eabi` (Renesas RH850/U2x / E2x, `-mcpu=rh850g4mh`, `+g4mh,+fpu,+hv`; `+simd` is opt-in for FXU-equipped cores such as PE0/PE2 via `-mcpu=rh850g4mh-fxu` or `-C target-feature=+simd`)
    - `rh850-g3m-unknown-none-ccrh` (Renesas RH850/F1x, opt-in native CC-RH ABI, `-mcpu=rh850g3m`, `+g3m,+fpu`, `0x101501`)
    - `rh850-g4mh-unknown-none-ccrh` (Renesas RH850/U2x / E2x, opt-in native CC-RH ABI, `-mcpu=rh850g4mh`, `+g4mh,+fpu,+hv`, `0x301501`)
  - Target `std` + `panic=unwind` (`target_os = "rustauto"`, self-contained `crt0.o`/`libc.a`/`libm.a`/`libunwind.a`/`default.ld`, also supports `-C panic=abort`, 4 targets; 10 Rust targets total):
    - `tricore-tc162-unknown-rustauto-eabi` (`tc37x`, `0x100000`)
    - `tricore-tc18-unknown-rustauto-eabi` (`tc49x`, `0x80000`)
    - `rh850-g3m-unknown-rustauto-eabi` (`rh850g3m`, `0x101501`)
    - `rh850-g4mh-unknown-rustauto-eabi` (`rh850g4mh`, `0x301501`)
- **Sysroot Crates**: `core`, `compiler_builtins`, and `alloc` on `*-unknown-none-eabi` and `rh850-*-unknown-none-ccrh`; full `std`, `unwind`, `panic_unwind`, and `panic_abort` on `*-unknown-rustauto-eabi` built from pinned upstream Rust `1.101.0` sources.

## 2. Mandatory Safety Build Configuration

Safety-related projects **MUST**:
1. Build with `#![no_std]` and `-C panic=abort` (unwinding across C/AUTOSAR ISR or CSA boundaries is unsupported).
2. Explicitly select overflow semantics:
   - Default debug/safety checks (`-C overflow-checks=yes`), OR explicitly document wrapping arithmetic where wraparound is intended (`wrapping_*`).
3. Verify across the same optimization level (`-C opt-level=0`, `-C opt-level=2`, or `-C opt-level=z`) used for target certification (`test-opt-levels` covers all 6 `#![no_std]` targets x 3 optimization levels).
4. Enable reproducible and stack-budget metadata flags in safety releases:
   - `--remap-path-prefix=$(pwd)=/src` (bit-identical output verified via `cmp -s`)
   - `-Z emit-stack-sizes` (`.stack_sizes` emission for static worst-case stack budgeting)
5. Emit DWARF debug info (`-g`) during integration builds and run `llvm-dwarfdump --verify` cleanly against linked ELFs before debugger import (**Infineon ADS / winIDEA / TRACE32 / UDE** and **Renesas CS+ / e² studio**). All RustAuto targets (`*-unknown-none-eabi`, `*-unknown-none-ccrh`, and `*-unknown-rustauto-eabi`) pass `-z dead-reloc-in-nonalloc=.debug_info=0xffffffff` by default in `post_link_args` so `--gc-sections` emits valid `0xffffffff` DWARF tombstones for discarded functions without manual `-C link-arg` flags, and TriCore emits `.debug_frame` CFA rules (`A10` offsets and `A14` dynamic-alloca frame-pointer transitions) for accurate stack-local inspection.

### Automated Build-Time Enforcement (`rustauto-safety-check`)

Safety projects can enforce rules 1–5 automatically during Cargo/rustc builds via `RUSTC_WRAPPER` and during C11/C++17 CMake/Clang builds via `CMAKE_C_COMPILER_LAUNCHER` / `CMAKE_CXX_COMPILER_LAUNCHER` (or direct `rustauto-safety-check <rustc|clang|clang++> <compiler-args...>` invocations). Release builds on `#![no_std]` safety targets require `overflow-checks = true` in `[profile.release]` (or `-C overflow-checks=yes`), `--remap-path-prefix`, and `-Z emit-stack-sizes`—preconfigured by `cargo rustauto-new` in `Cargo.toml` and `.cargo/config.toml` (or supplied explicitly via `RUSTFLAGS` for unconfigured projects):

```bash
# Preconfigured project (e.g. scaffolded with `cargo rustauto-new`):
RUSTC_WRAPPER=rustauto-safety-check cargo build --release --target tricore-tc18-unknown-none-eabi
RUSTAUTO_ACK_HOST_ONLY_TARGET=1 RUSTC_WRAPPER=rustauto-safety-check cargo build --release --target rh850-g4mh-unknown-none-ccrh

# Unconfigured project (explicit release safety flags via RUSTFLAGS):
RUSTFLAGS="-C overflow-checks=yes --remap-path-prefix=$(pwd)=/src -Z emit-stack-sizes" \
RUSTC_WRAPPER=rustauto-safety-check cargo build --release --target tricore-tc18-unknown-none-eabi
RUSTAUTO_ACK_HOST_ONLY_TARGET=1 \
RUSTFLAGS="-C overflow-checks=yes --remap-path-prefix=$(pwd)=/src -Z emit-stack-sizes" \
RUSTC_WRAPPER=rustauto-safety-check cargo build --release --target rh850-g4mh-unknown-none-ccrh

cmake -DCMAKE_C_COMPILER_LAUNCHER=rustauto-safety-check -DCMAKE_CXX_COMPILER_LAUNCHER=rustauto-safety-check ...
```

- **Target & launcher scoping**:
  - `rustc` wrapper mode validates both `*-unknown-none-eabi` and `*-unknown-none-ccrh` `#![no_std]` safety targets and passes through host build scripts (`build.rs`), proc-macros, `--print`/`-vV` probes, and `*-unknown-rustauto-eabi` `std` targets untouched.
  - `clang` and `clang++` compiler launcher mode validates `tricore-*` and `rh850-*` C/C++ compilation units (`-O0`/`-O2`/`-Oz`, `-fno-exceptions` and `-fno-rtti` for C++, `-fstack-size-section` and `-ffile-prefix-map=<src>=/src` in release builds, and `-g` in integration builds) while bypassing compiler probes, pure assembly, and link-only invocations.
- **Profile selection (`RUSTAUTO_SAFETY_PROFILE`)**:
  - `auto` (default): treats `-C opt-level=0` (`-O0`) as a debug build and `-C opt-level=2` / `-C opt-level=z` (`-O2` / `-Oz`, and `-O` for Rust only; Clang rejects bare `-O` as unverified) as a release build (requiring `--remap-path-prefix` / `-ffile-prefix-map`, `-Z emit-stack-sizes` / `-fstack-size-section`, and enabled overflow checks for Rust).
  - `debug`: skips release-only reproducibility and stack-size checks for local development.
  - `integration`: requires DWARF debug info (`-g` / `-C debuginfo=...`) without blocking on release-only flags.
  - `release`: enforces all release safety flags unconditionally.
- **Overflow opt-out (`RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1`)**: Permits `-C overflow-checks=no` or release builds without `-C overflow-checks=yes` only when wrapping arithmetic is explicitly documented.
- **Host-only RH850 target acknowledgment (`RUSTAUTO_ACK_HOST_ONLY_TARGET=1`)**: Host-only RH850 targets (`rh850-*`, see `KB-001` / `KL-01`) emit a qualification-scope warning on all validated builds and hard-fail under `RUSTAUTO_SAFETY_PROFILE=release` unless `RUSTAUTO_ACK_HOST_ONLY_TARGET=1` is explicitly set to acknowledge that no physical RH850 silicon qualification is claimed.
- **Audit manifest & cache (`RUSTAUTO_AUDIT_MANIFEST_DIR`, `RUSTAUTO_AUDIT_MANIFEST`, `RUSTAUTO_AUDIT_CACHE`)**:
  - `RUSTAUTO_AUDIT_MANIFEST_DIR=/path/to/audit-manifest-dir` (**recommended for Cargo and multi-unit C/C++ builds**): writes one content-addressed `schema_version` 1 JSON manifest (`<compiler_kind>-<sha256_prefix>.json`) per unique non-bypassed invocation and shares a single hidden `.audit.cache.json` sidecar inside the directory so parallel `rustc`, `clang`, and `clang++` workers never overwrite each other. Clean the directory (for example, `rm -rf target/safety-audit`) before a fresh qualification build so stale manifests from prior builds are not replayed by `scripts/run-qkit.py --audit-manifest-dir`.
  - `RUSTAUTO_AUDIT_MANIFEST=/path/to/audit-manifest.json`: writes a single JSON audit manifest recording compiler kind, target, effective profile, validated flags, active opt-outs, warnings, and errors for standalone single-invocation commands. Mutually exclusive with `RUSTAUTO_AUDIT_MANIFEST_DIR` (setting both fails closed with a configuration error).
  - `RUSTAUTO_AUDIT_CACHE=0|1` (default: `1`): enables (`1`) or disables (`0`) audit manifest metadata caching across repeated invocations.
- **Target spec parity**: Run `rustauto-safety-check --check-specs` (also gated in `make all` and `make test-safety`) to verify `targets/*.json` matches the built-in compiler target definitions in `patches/rust-1.101-rustauto.patch`.

### Opt-In Runtime Stack-Smashing Protection (Stack Canaries)

Static worst-case stack budgeting (`-Z emit-stack-sizes` / `-fstack-size-section`) can be complemented with opt-in global-canary stack-smashing protection on both TriCore and RH850 without ABI changes or overhead on unprotected builds:

- **Compiler flags (opt-in, recorded in `RUSTAUTO_AUDIT_MANIFEST`)**:
  - **Rust (`#![no_std]` safety targets under `rustauto-safety-check`)**: `-Z stack-protector=basic`, `-Z stack-protector=strong`, `-Z stack-protector=all`, or `-Z stack-protector=none` (default: disabled). Invalid values (such as bare `-Z stack-protector` or unrecognized modes) are rejected by `rustauto-safety-check`. Active modes (`basic`, `strong`, `all`) are recorded in `validated_flags` inside `RUSTAUTO_AUDIT_MANIFEST`.
  - **C11 / C++17 (`clang` / `clang++` under `rustauto-safety-check`)**: `-fstack-protector`, `-fstack-protector-strong`, `-fstack-protector-all`, or `-fno-stack-protector` (default: disabled). Active modes are recorded in `validated_flags` inside `RUSTAUTO_AUDIT_MANIFEST`; `-fno-stack-protector` clears any earlier flag.
- **Standard ELF symbols & weak runtime defaults (`runtime/c/src/stack_protector.c`)**:
  - Protected functions load a 32-bit canary from the global symbol `__stack_chk_guard`, store it in the stack-protector slot on entry, compare it against `__stack_chk_guard` before returning, and branch to `__stack_chk_fail` on mismatch.
  - RustAuto's freestanding `libc.a` (built with `-fno-stack-protector` on `stack_protector.c` and `crt_start.c`) provides a weak non-zero terminator canary (`__stack_chk_guard = 0x000A0DFFu`) and a weak `noreturn` `__stack_chk_fail` handler that delegates to `abort()` (`_Exit(134)`).
- **Weak BSP overrides & `#![no_std]` symbol requirements**:
  - Bare-metal `#![no_std]` Rust binaries that do not link `libc.a` **MUST** provide strong `#[unsafe(no_mangle)]` definitions of `__stack_chk_guard` and `__stack_chk_fail` (or link `libc.a` / a vendor AUTOSAR runtime supplying those standard ELF symbols).
  - Projects linking `libc.a` may override `__stack_chk_fail` and/or `__stack_chk_guard` with custom strong definitions (for example, to latch an SMU/ECM safety fault or enter a safe state) without linker duplicate-symbol errors.
- **Boot-time canary initialization guidance**:
  - Early startup code (`runtime/c/crt/`, reset handlers, and any BSP routine that initializes `__stack_chk_guard` from a boot-time entropy source or reset seed) **MUST** be compiled with `-fno-stack-protector` (or `#![no_std]` unprotected assembly/C) and **MUST** write `__stack_chk_guard` before calling any stack-protected function; mutating `__stack_chk_guard` while a protected stack frame is active will trigger `__stack_chk_fail` on return.

### Automotive Safety Clippy Lint Preset & Compliance Reporting (`clippy-report.py`)

Safety-related `#![no_std]` firmware crates SHOULD enable the following curated `[lints.clippy]` preset in `Cargo.toml` (bundled in `cargo-rustauto-new` templates and `examples/cargo-nostd-demo/Cargo.toml`) to enforce panic avoidance, arithmetic truncation protection, unsafe/FFI hygiene, and `no_std` determinism before code review:

```toml
[lints.clippy]
panic = "deny"
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
unreachable = "deny"
unimplemented = "deny"
todo = "deny"
cast_possible_truncation = "deny"
cast_sign_loss = "deny"
cast_possible_wrap = "deny"
cast_lossless = "deny"
float_cmp = "deny"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
fn_to_numeric_cast_any = "deny"
ptr_as_ptr = "deny"
transmute_ptr_to_ptr = "deny"
mem_forget = "deny"
large_stack_arrays = "deny"
empty_loop = "deny"
```

- **Guideline Traceability (`qualification/clippy/rule-taxonomies.json`, staged to `share/rustauto/clippy/`)**:

| Lint Category | Curated Clippy / `rustc` Lints | Primary Standard / Guideline Traceability |
| :--- | :--- | :--- |
| Panic avoidance & bounds | `clippy::panic`, `clippy::unwrap_used`, `clippy::expect_used`, `clippy::indexing_slicing`, `clippy::unreachable`, `clippy::unimplemented`, `clippy::todo` | ISO 26262-6:2018 Table 1 (`1b`), `SAFETY-CRITICAL-RUST` (`SCR-PANIC-01`, `SCR-BOUNDS-01`), `FLS` (`FLS-Ch8`) |
| Arithmetic & numeric safety | `clippy::cast_possible_truncation`, `clippy::cast_sign_loss`, `clippy::cast_possible_wrap`, `clippy::cast_lossless`, `clippy::float_cmp` | ISO 26262-6:2018 Table 1 (`1c`, `1d`), `SAFETY-CRITICAL-RUST` (`SCR-ARITH-01`, `SCR-FLOAT-01`), `FLS` (`FLS-Ch6`) |
| Unsafe & FFI hygiene | `clippy::undocumented_unsafe_blocks`, `clippy::multiple_unsafe_ops_per_block`, `clippy::fn_to_numeric_cast_any`, `clippy::ptr_as_ptr`, `clippy::transmute_ptr_to_ptr`, `unsafe_op_in_unsafe_fn` | ISO 26262-6:2018 Table 1 (`1c`, `1d`, `1e`), `SAFETY-CRITICAL-RUST` (`SCR-UNSAFE-01`, `SCR-FFI-01`), `FLS` (`FLS-Ch19`, `FLS-Ch21`) |
| `no_std` determinism & hygiene | `clippy::mem_forget`, `clippy::large_stack_arrays`, `clippy::empty_loop`, `unused_must_use`, `dead_code`, `unreachable_code` | ISO 26262-6:2018 Table 1 (`1d`, `1e`), `SAFETY-CRITICAL-RUST` (`SCR-NOSTD-01`, `SCR-ERR-01`, `SCR-DEAD-01`), `FLS` (`FLS-Ch15`) |

- **Freestanding `#![no_std]` Preset Suppression Manifest (`qualification/clippy/nostd-automotive.suppressions.json`)**: Documents globally excluded stylistic or host-only Clippy lints (`clippy::std_instead_of_core`, `clippy::blanket_clippy_restriction_lints`, `clippy::implicit_return`, `clippy::missing_inline_in_public_items`, `clippy::arbitrary_source_item_ordering`, `clippy::module_name_repetitions`) with target scope, ISO 26262-6 reference, and rationale.
- **ISO 26262-6 Compliance Artifacts, Mandatory Rule Guard & Deviation Permit Auditing (`scripts/clippy-report.py`)**:
  - Invokes `cargo clippy --message-format=json` and shares the exact SARIF 2.1.0, JSON/Markdown/CSV compliance matrix, deviation permit validator, and deviation register builders in `scripts/rustauto_tools/compliance.py` with `scripts/clang-tidy-report.py`.
  - **Mandatory Rule Blocking**: Any preset or inline suppression targeting a rule with `category: "Mandatory"` in `qualification/clippy/rule-taxonomies.json` (17 Mandatory rules) — as well as wildcard or lint-group suppressions (`#[allow()]`, `#[allow(clippy::all)]`, `#[allow(clippy::pedantic)]`, `#[allow(clippy::restriction)]`, `#[allow(unused)]`, `#[allow(warnings)]`, and other Rust/Clippy lint groups) whenever any enabled Mandatory rule exists — is rejected immediately with `status: "fail"`, a `mandatory_violation` counter in the compliance matrix, SARIF suppression status `rejected`, and exit code `1`.
  - **Substantive Rationale & Deviation Permit Registry (`--deviation-permits`, `--as-of-date`, `--strict-deviations`)**: Scans crate `.rs` source files for `#[allow(...)]`, `#![allow(...)]`, `#[expect(...)]`, and `#![expect(...)]` attributes. Under `--strict-deviations`, every Required or Advisory inline suppression must carry a substantive rationale (minimum 12 non-whitespace characters and 2 words); single-character or trivial placeholders such as `"x"` fail CI with exit code `1`. Whenever `--deviation-permits <path>` is supplied (with or without `--strict-deviations`), every inline suppression must cite an `approved`, in-window (`approved_date <= as_of_date <= expires_on`, evaluated against `--as-of-date <YYYY-MM-DD>`, defaulting to today), in-scope permit ID; permits must enumerate explicit non-Mandatory rules/checks (no wildcards, lint groups, or `..` scope traversal), and missing, unknown, `draft`, `revoked`, not-yet-effective, expired, out-of-scope, or unused (stale) permits fail CI with exit code `1`. Under `--strict-deviations`, Rust `unfulfilled_lint_expectations` diagnostics are also flagged as stale suppressions and fail with exit code `1`.
  - **Opt-In Enforcement**: `rustauto-safety-check` remains focused on fast compiler flag validation so incremental builds pay zero Clippy overhead unless the user invokes `scripts/clippy-report.py` or `cargo clippy` directly.

Run target-aware formatting and full Rust ISO 26262-6 compliance reporting with the staged RustAuto toolchain (`clippy-driver`, `cargo-clippy`, `rustfmt`, `cargo-fmt`, `rust-src`, `rust-analyzer-proc-macro-srv`, `clangd`, and `clang-tidy` are bundled in the release archive; see `docs/IDE_SETUP.md` for VS Code, `clangd`, and `clang-tidy` templates):

```bash
# Formatting check
cargo fmt --check

# Full ISO 26262-6 Rust compliance pack export (SARIF + compliance matrix + deviation register + permit registry)
python3 scripts/clippy-report.py \
  --manifest-path examples/cargo-nostd-demo/Cargo.toml \
  --target tricore-tc18-unknown-none-eabi \
  --offline \
  --sarif build/audit/rust-firmware.sarif \
  --compliance-matrix build/audit/rust-compliance-matrix.json \
  --compliance-matrix-md build/audit/rust-compliance-matrix.md \
  --compliance-matrix-csv build/audit/rust-compliance-matrix.csv \
  --deviation-register build/audit/rust-deviation-register.json \
  --deviation-permits qualification/deviation-permits.json \
  --as-of-date 2027-01-01 \
  --strict-deviations
```

- **Centralized Deviation Permit JSON Schema (`--deviation-permits` / CMake `DEVIATION_PERMITS`)**:
  - Version-controlled JSON catalog shared by both `scripts/clippy-report.py` and `scripts/clang-tidy-report.py`. Each entry in `"permits"` requires `permit_id` (unique string, e.g. `DEV-2027-001`), `status` (`"approved"`, `"draft"`, or `"revoked"`), non-empty `rules` and/or `checks` list, `scope` (non-empty list of file globs), `approver`, `approved_date` (`YYYY-MM-DD`), `expires_on` (`YYYY-MM-DD`), and `justification`:

```json
{
  "schema_version": "1.0.0",
  "permits": [
    {
      "permit_id": "DEV-2027-001",
      "status": "approved",
      "rules": ["SEI-CERT-C:INT31-C"],
      "checks": ["bugprone-narrowing-conversions"],
      "scope": ["src/*.cpp", "include/*.h"],
      "approver": "Jane Doe (Safety Manager)",
      "approved_date": "2027-01-01",
      "expires_on": "2027-12-31",
      "justification": "Bounded 12-bit ADC sample safely fits in uint16_t"
    }
  ]
}
```

- **ISO 26262-6 / FLS Coverage Boundary**: Clippy and `rustc` enforce an automated safety-critical Rust subset, **but do NOT provide full ISO 26262-6 or FLS verification on their own**. Rules not provable by Clippy are explicitly marked `external_analyzer_required` (worst-case stack/CSA budgeting via `rustauto-stack-analyzer --strict`, WCET, and multi-core concurrency/memory-ordering proofs) or `manual_review_required` (semantic soundness of `unsafe` blocks, MMIO volatility, and inline assembly clobbers) and NEVER report `pass`.

### Automotive Safety C11 / C++17 Static Analysis (`clang-tidy`)

For C11 and C++17 firmware modules (standalone CMake projects and mixed Rust + C/C++ Cargo FFI crates), RustAuto stages the LLVM 22 `clang-tidy` binary (`bin/clang-tidy`) alongside curated automotive safety presets in `cmake/clang-tidy/` (staged to `share/rustauto/clang-tidy/` in installed toolchains) and starter `.clang-tidy` files in `examples/cmake-cpp-demo/.clang-tidy` and `examples/cargo-c-ffi-demo/.clang-tidy`.

- **Presets (`WarningsAsErrors: '*'`, `SystemHeaders: false`)**:
  - `c11-automotive.clang-tidy`: C11 firmware preset enabling `cert-*`, `bugprone-*`, and `clang-analyzer-*`.
  - `cpp17-automotive.clang-tidy`: C++17 firmware preset enabling `cert-*`, `bugprone-*`, `clang-analyzer-*`, `cppcoreguidelines-*`, and `hicpp-*`.
- **Guideline Traceability**:

| `clang-tidy` Check Family | Primary Standard / Guideline Traceability | Safety Defects Targeted |
| :--- | :--- | :--- |
| `cert-*` | SEI CERT C (`EXP`, `ERR`, `FLP`, `MSC`, `STR`, `DCL`) & SEI CERT C++ (`DCL`, `ERR`, `MEM`, `MSC`, `OOP`) | Unchecked error returns, floating-point loop counters, unsafe string/conversion calls, invalid exception/object semantics |
| `bugprone-*` | SEI CERT C / C++ & AUTOSAR C++14 (`A0`, `A5`, `M5`) | Narrowing conversions, integer division truncation, macro side effects, branch clones, suspicious `memset`/`sizeof`, dangling handles, unchecked `std::optional` |
| `clang-analyzer-*` | SEI CERT C / C++ (`EXP33-C`, `EXP34-C`, `INT33-C`, `MEM30-C`) | Path-sensitive null dereference, division by zero, uninitialized reads, stack address escape, dead stores, use-after-free |
| `cppcoreguidelines-*` | C++ Core Guidelines & AUTOSAR C++14 (`A4`, `A7`, `A8`, `A12`, `M5`) | Uninitialized variables, narrowing conversions, slicing, special member function invariants, `noexcept` move/swap/destructor rules |
| `hicpp-*` | High Integrity C++ v4.0 & AUTOSAR C++14 (`A4`, `A7`, `A10`, `A12`, `M6`) | Deprecated C headers, missing `switch` defaults, implicit conversions, `override` enforcement, `nullptr` usage, explicit move/copy rules |

- **Freestanding TriCore / RH850 Suppressions (Machine-Readable Manifests)**: To avoid false positives on bare-metal MMIO register headers, iLLD/CC-RH vendor macros, inline assembly (`dsync`/`syncm`/`mtcr`/`stsr`), and C FFI boundaries, the curated presets explicitly suppress host-only analyzers (`clang-analyzer-osx.*`, `clang-analyzer-fuchsia.*`, `clang-analyzer-webkit.*`, `clang-analyzer-optin.osx.*`, `clang-analyzer-optin.mpi.*`, `clang-analyzer-optin.performance.GCDAntipattern`) and noisy stylistic/MMIO checks (`bugprone-easily-swappable-parameters`, `bugprone-reserved-identifier`, `cert-dcl37-c`, `cert-dcl51-cpp`, `cppcoreguidelines-avoid-magic-numbers`, `cppcoreguidelines-pro-type-reinterpret-cast`, `cppcoreguidelines-pro-bounds-pointer-arithmetic`, `cppcoreguidelines-pro-bounds-array-to-pointer-decay`, `cppcoreguidelines-pro-type-vararg`, `cppcoreguidelines-avoid-c-arrays`, `cppcoreguidelines-avoid-non-const-global-variables`, `cppcoreguidelines-macro-usage`, `cppcoreguidelines-owning-memory`, `hicpp-avoid-c-arrays`, `hicpp-braces-around-statements`, `hicpp-no-array-decay`, `hicpp-no-assembler`, `hicpp-uppercase-literal-suffix`, `hicpp-vararg`). Every global suppression is tracked with target scope, ISO 26262-6 rationale, and mapped standard rules in machine-readable manifests alongside the presets:
  - `cmake/clang-tidy/c11-automotive.suppressions.json` (10 globally suppressed checks)
  - `cmake/clang-tidy/cpp17-automotive.suppressions.json` (25 globally suppressed checks)
- **ISO 26262-6 Compliance Artifacts & `NOLINT` Auditing (`scripts/clang-tidy-report.py`)**:
  - **Rule-Taxonomy Catalog (`cmake/clang-tidy/rule-taxonomies.json`)**: Versioned catalog mapping active `clang-tidy` checks to `SEI-CERT-C`, `SEI-CERT-CPP`, `AUTOSAR-CPP14`, and partial `MISRA-C-2012` rule IDs with `Mandatory`, `Required`, or `Advisory` categories.
  - **Enriched SARIF 2.1.0 (`--sarif` / CMake `SARIF`)**: Populates `runs[].taxonomies`, `tool.driver.supportedTaxonomies`, per-rule `relationships`, and `results[].suppressions` (`kind: "inSource"`) for inline `NOLINT`, `NOLINTNEXTLINE`, and `NOLINTBEGIN`/`NOLINTEND` directives.
  - **Compliance Matrix (`--compliance-matrix`, `--compliance-matrix-md`, `--compliance-matrix-csv` / CMake `COMPLIANCE_MATRIX`, `COMPLIANCE_MATRIX_MD`, `COMPLIANCE_MATRIX_CSV`)**: Emits per-rule and per-standard `pass`, `fail`, `suppressed`, and `external_analyzer_required` counts in JSON, Markdown, and CSV.
  - **Deviation Register, Mandatory Rule Guard & Strict CI Enforcement (`--deviation-register`, `--deviation-permits`, `--as-of-date`, `--strict-deviations` / CMake `DEVIATION_REGISTER`, `DEVIATION_PERMITS`, `STRICT_DEVIATIONS`)**: Merges preset suppression manifests with scanned inline `NOLINT*` directives. Any preset or inline suppression targeting one of the 7 `Mandatory` rules in `cmake/clang-tidy/rule-taxonomies.json` (or bare `NOLINT`/`NOLINT(*)` when any enabled Mandatory rule exists) fails immediately with exit code `1` and `status: "fail"` in the compliance matrix. Whenever `--deviation-permits` / `DEVIATION_PERMITS` is supplied (with or without `--strict-deviations`), every inline suppression must cite an approved, in-window (`approved_date <= as_of_date <= expires_on`), in-scope non-Mandatory permit with zero stale permits in the catalog. When `--strict-deviations` (or CMake `STRICT_DEVIATIONS`) is enabled, every inline `NOLINT`, `NOLINTNEXTLINE`, or `NOLINTBEGIN` must also provide a substantive rationale (minimum 12 non-whitespace characters and 2 words) and unmatched `NOLINTBEGIN` directives fail CI.
- **Opt-In Enforcement**: `rustauto-safety-check` intentionally remains focused on fast compiler flag validation so incremental builds pay zero AST-parsing overhead unless the user opts in via `-DRUSTAUTO_ENABLE_CLANG_TIDY=ON` or invokes `clang-tidy` directly.

```bash
# CMake firmware project (TriCore TC1.8 or RH850 G4MH) with opt-in clang-tidy + SARIF/text export
cmake -S examples/cmake-cpp-demo -B build/cmake-tidy-tc49x \
  -DCMAKE_TOOLCHAIN_FILE=cmake/tricore-rustauto.cmake \
  -DRUSTAUTO_CPU=tc49x \
  -DRUSTAUTO_ENABLE_CLANG_TIDY=ON \
  -DCMAKE_BUILD_TYPE=Release
cmake --build build/cmake-tidy-tc49x --target dsp_c_clang_tidy cmake_cpp_demo.elf_clang_tidy

# Standalone ISO 26262-6 compliance pack export (SARIF + compliance matrix + deviation register + permit registry)
python3 scripts/clang-tidy-report.py \
  --clang-tidy build/toolchain/bin/clang-tidy \
  --config-file cmake/clang-tidy/cpp17-automotive.clang-tidy \
  --sarif build/audit/firmware.sarif \
  --compliance-matrix build/audit/compliance-matrix.json \
  --compliance-matrix-md build/audit/compliance-matrix.md \
  --deviation-register build/audit/deviation-register.json \
  --deviation-permits qualification/deviation-permits.json \
  --as-of-date 2027-01-01 \
  --strict-deviations \
  examples/cmake-cpp-demo/src/main.cpp

# Direct target-aware clang-tidy invocation on mixed Rust + C/C++ Cargo FFI sources
build/toolchain/bin/clang-tidy \
  --config-file=examples/cargo-c-ffi-demo/.clang-tidy \
  examples/cargo-c-ffi-demo/csrc/sensor_c.c \
  -- --target=rh850-unknown-none-eabi -mcpu=rh850g4mh -std=c11 -ffreestanding -Iexamples/cargo-c-ffi-demo/csrc
```

- **ISO 26262-6 / MISRA C:2012 Coverage Boundary**: Upstream LLVM `clang-tidy` provides substantial overlap with SEI CERT C, SEI CERT C++, and AUTOSAR C++14 coding guidelines, **but does NOT provide full ISO 26262-6 MISRA C:2012 certification coverage on its own**. Both this Safety Manual and the generated compliance matrix explicitly mark uncovered MISRA C:2012 rules as `external_analyzer_required` (never `pass`). Safety projects claiming MISRA C:2012 compliance MUST pair RustAuto's compliance artifacts with an external qualified MISRA C:2012 analyzer (for example Polyspace Bug Finder/Code Prover, Perforce Helix QAC, Synopsys Coverity, LDRA TBvision, or PC-lint Plus) for rules not enforced by upstream `clang-tidy`, including:
  - **Essential Type Model** (MISRA C:2012 Rules 10.1–10.8) and strict implicit conversion sign/width matrices;
  - **System-Wide / Cross-Translation-Unit Rules** (Rules 8.x linkage/tentative definitions, Rule 5.x identifier uniqueness across translation units, Rule 2.x unused project-wide declarations);
  - **Preprocessor & Macro Hygiene** (Rules 20.1–20.14 token pasting, `#undef`, conditional inclusion structure);
  - **MISRA Directives & Formal Certification Evidence** (Directives 1.1, 4.1, 4.3, 4.6, 4.10, plus tool-qualified MISRA C:2012 compliance matrices and signed deviation approvals).

## 3. Floating-Point (`+fpu` / `+dfpu`) & Math Policy

- **`f32` (Hardware Single-Precision FPU)**:
  - Enabled on all 6 `#![no_std]` targets (and all 10 staged Rust targets total) (`+fpu`).
  - **TriCore**: Generates `add.f`, `sub.f`, `mul.f`, `div.f`, `madd.f`, `cmp.f`, `ftoiz`, `itof`, `utof`, `ftouz`. All `f32 as i32` / `f32 as u32` casts use round-toward-zero (`ftoiz`/`ftouz`); NaN and ordered/unordered IEEE-754 comparisons map all 16 SelectionDAG condition codes via the 4-bit `cmp.f` status mask (`LT=1, EQ=2, GT=4, UNORD=8`). Hardware integer `div`/`div.u` are also enabled for 32-bit `sdiv`/`srem`/`udiv`/`urem`.
  - **RH850**: Generates `addf.s`, `subf.s`, `mulf.s`, `divf.s`, `fmaf.s`, `absf.s`, `negf.s`, `sqrtf.s`, `trncf.sw`, `cvtf.ws`, `trncf.suw`, `cvtf.uws`, and `cmpf.s` + `trfsr` (routing FPSR CC0 through `PSW.Z` for branches and `setf`). Hardware integer `divq`/`divqu` are enabled for 32-bit `sdiv`/`srem`/`udiv`/`urem`.
- **`f64` (Double-Precision FPU on RH850 & TriCore TC1.8; Soft-Float on TC1.6.2)**:
  - **TriCore TC1.8 (`+dfpu`)**: Hardware IEEE 754-2019 double-precision (`Inst{18-16} = 2H`: `add.df`, `sub.df`, `mul.df`, `div.df`, `madd.df`, `cmp.df`, `dftoiz`, `itodf`, `dftof`, `ftodf`, `ld.d`/`st.d`) plus hardware half-precision conversion (`ftohp`/`hptof`) verified on live **AURIX TC4D9XP** silicon (`CPU_ID = 0x00c0c031`).
  - **TriCore TC1.8 `f32` Subnormal Behavior**: Per TriCore TC1.8 Vol 2, `ADD.F` (`1H`) flushes `f32` subnormals to zero (`sp_subnorm_to_zero`), whereas `ADD.DF` (`2H`) preserves `f64` subnormals (both verified directly on live TC4D9XP silicon).
  - **TriCore TC1.6.2 (`tc27x`/`tc37x`)**: Single-precision hardware FPU (`0H`) only; `f64` lowers to `compiler_builtins` soft-float routines. Safety code on TC1.6.2 requiring deterministic hard-real-time latency should restrict hot loops to `f32` or fixed-point arithmetic.
  - **RH850 (`g3m`/`g4mh`)**: Hardware double-precision IEEE-754 FPU (`addf.d`..`sqrtf.d`, `cmpf.d`/`cmovf.d`, `cvtf.*`/`trncf.*`, `ld.dw`/`st.dw`) and optional G4MH FXU 128-bit FP-SIMD (`+simd`).
- **Other Transcendental & Non-Hardware Ops**:
  - `floor`/`ceil`, trig, and `frem` (plus `sqrt.f` on TriCore) are expanded to software libcalls.

## 4. Vendor ABI & Startup Contract

- **TriCore EABI (TASKING / HighTec / ADS Interop)**:
  - Pointers passed in `a4`–`a7`, returned in `a2`; 32-bit integers and `f32` scalars passed in `d4`–`d7`, returned in `d2`.
  - 64-bit scalars (`i64`/`u64`) align to even extended data register pairs (`d4:d5` or `d6:d7`), leaving `d5` available for subsequent 32-bit scalar backfill per TriCore EABI.
  - Full EABI lowering: `byval` aggregates passed on the stack with `memcpy`, large `sret` returns (`a4` in / `a2` out), stack-only variadic arguments (`va_start`/`va_arg`/`va_end`), dynamic `alloca` with `a14` frame pointer (saved/restored by hardware CSA), and `.sdata`/`.sbss` `a0`-relative Small Data Area (`R_TRICORE_16SM`).
  - Branch relaxation (`BranchRelaxationPassID`) flips conditional 15-bit branches to inverted branch + 24-bit `j`, and LLD emits 12-byte `R_TRICORE_24REL` long-branch thunks (`movh.a a3; lea a3, [a3]lo; ji a3; nop`) when targets exceed `±16 MiB`.
  - Startup code (`bsp/tricore-tc3xx/start_qemu.s` or `bsp/tricore-tc4xx/start_ram.s`) MUST initialize the CSA linked list (`PCXI`/`FCX`/`LCX`), set `a0` to `_SMALL_DATA_` when `.sdata`/`.sbss` is used, and copy `.data` from Flash (`LMA`) to RAM (`VMA`) + zero `.bss` before calling `rust_main`.
- **RH850 CC-RH ABI (Renesas CS+ / e² studio Interop, see `qualification/ABI_INTEROP.md`)**:
  - **Opt-in Native CC-RH ABI Mode (`-mabi=ccrh` in Clang/LLVM; `rh850-g3m-unknown-none-ccrh` and `rh850-g4mh-unknown-none-ccrh` targets in `rustc`)**:
    - Matches Renesas CC-RH V2.08.00 natively without manual FFI shims or external linkers: leading `_` symbol prefixes, unaligned `r7:r8` 64-bit argument pairs after a 32-bit argument, hidden `r6` `sret` returns for `<= 8B` structs, and callee-saved `r7..r9` variadic register save areas.
    - `lld` directly links Renesas CC-RH `.obj` files by decoding and applying `R_V850_PC9` (relocation type `100` / `0x64`) and verified `EM_V800` relocations while still rejecting unverified relocation types.
  - **Default ELF-EABI Targets (`rh850-g3m-unknown-none-eabi`, `rh850-g4mh-unknown-none-eabi`)**:
    - Preserved unchanged for existing RustAuto Clang + `rustc` builds (no leading `_`, even-aligned `r8:r9` 64-bit args, direct `r10:r11` returns for `<= 8B` structs, stack-only varargs). Only when mixing default ELF-EABI objects directly with CC-RH `.obj` files must callers bridge those four ABI differences explicitly.
  - Startup code (`bsp/rh850-u2x/start.s`) MUST reserve reset/exception vectors (avoiding `.text` overlap with `0x00000000`), copy `.data`, zero `.bss`, and set `sp` (`r3`) before `rust_main`.

## 5. Interrupts, Critical Sections & Memory Ordering

- Available privileged/interrupt instructions verified in LLVM MC & AsmParser:
  - TriCore: `disable`, `enable`, `rfe`, `dsync`, `isync`, `mtcr`.
  - RH850: `di`, `ei`, `eiret`, `syncm`, `syncp`, `ldl.w`, `stc.w`.
- **RH850 ISR Context Preservation (G3M, G4MH, and G4MH-FXU `+simd`)**:
  - **Compiler-managed C/C++ ISRs (`__attribute__((interrupt("ei"|"fe"|"ei-bank"|"ei-nested")))`)**:
    - **Pure integer leaf ISRs** (no calls, no FPU/FXU instructions): save only modified GPRs with zero `FPSR`, `FXSR`, or `WR` spill overhead.
    - **`FPSR` (`SR6, 0`) preservation (G3M & G4MH with `+fpu`)**: automatically saved via `stsr 6, r1, 0` and restored via `ldsr r1, 6, 0` whenever an ISR executes any floating-point instruction (`cmpf.*`, `addf.*`, etc.) or calls another function, preserving `FPSR.CC0` across preempted `cmpf.*` + `trfsr` sequences. In banked EI interrupts (`"ei-bank"`), `FPSR` is restored strictly before `resbank` and `eiret`. Stack impact: `+4 B` (plus `r1` spill slot `+4 B` on non-banked ISRs if not already saved).
    - **G4MH-FXU (`+simd`) preservation**: `RH850RegisterInfo` selects `WR0..WR31`-aware ISR callee-saved lists (`CSR_RH850_ISR_SIMD` / `CSR_RH850_ISR_BANK_SIMD`), spilling only touched `WR` vectors (or all 32 across calls) via 4-byte-aligned `stv.w`/`ldv.w` (`+16 B` per spilled `WR`, up to `+512 B`) and saving `FXSR` (`SR6, 10`, `+4 B`). All `WR` spills and `FXSR` transfers are guarded at runtime by `PSW.CU1` (bit 17), so entering an ISR with `PSW.CU1 == 0` never triggers a coprocessor unusable (`UCPOP`) exception.
    - **Nested EI interrupts (`"ei-nested"`)**: saves `EIPC` (`SR0, 0`) and `EIPSW` (`SR1, 0`) (`+8 B`) before issuing `ei`, and issues `di` before restoring `EIPSW`/`EIPC` and executing `eiret`.
  - **Rust `#![no_std]` HAL ISR macros (`crates/rustauto-rh850`)**:
    - `rh850_ei_isr!` (`76 B` with `+fpu` / `72 B` soft-float), `rh850_fe_isr!` (`76 B` / `72 B`), and `rh850_banked_isr!` (`4 B` / `0 B`, restoring `FPSR` strictly before `resbank` + `eiret`) automatically preserve `FPSR` when `target_feature = "fpu"` is enabled.
    - `rh850_ei_nested_isr!` (`84 B` with `+fpu` / `80 B` soft-float) preserves `EIPC`/`EIPSW` bracketed by `ei`/`di`.
    - `rh850_ei_fxu_isr!` (`596 B` with `+fpu` / `592 B` soft-float, requires `+simd`) guards `FXSR` and `WR0..WR31` save/restore on `PSW.CU1` (bit 17); handlers must not clear `PSW.CU1` while it was set on ISR entry.
  - **Static stack budgeting**: Add the above trampoline/context-save bytes per active interrupt priority level when configuring `rustauto-stack-analyzer --isr <sym>:<prio>`.
- Any `core::arch::asm!` critical-section wrapper must preserve clobber contracts and avoid panicking while interrupts are disabled.
- `core::sync::atomic::fence` lowers to `dsync` (TriCore) and `syncm` (RH850).
- Hardware single-copy / multi-core atomics up to 32 bits (`max_atomic_width = 32`):
  - **TriCore**: 8/16/32-bit atomic loads/stores map directly to `ld.*`/`st.*` bracketed by `dsync`; 32-bit `swap` lowers to native `swap.w`; 32-bit CAS lowers natively to `cmpswap.w`; `fetch_*` and 8/16-bit RMWs expand to masked CAS loops over `cmpswap.w` + `dsync`.
  - **RH850**: 8/16/32-bit atomic loads/stores map directly to `ld.*`/`st.*` bracketed by `syncm`; 32-bit `swap` and CAS lower natively to `ldl.w`/`stc.w` LL/SC retry loops; `fetch_*` and 8/16-bit RMWs expand via CAS loops over `ldl.w`/`stc.w` + `syncm`.

## 6. Live TC4D9XP Silicon Verification Summary (RAM-Only HIL)

Verified on physical **Infineon AURIX TriBoard TC4X9 (`TC4D9XP`, `CPU_ID = 0x00c0c031`, `CORE_ID = 0`)** via **TASKING/iSYSTEM BlueBox `iC7mini-198684`** + Snap **`winIDEA 9.21.389-245857`** executing strictly from `PSPR0` (`0x7010_0000`) / upper `DSPR0` (`0x7003_0000`) with zero PFLASH writes:

| Suite / Metric | Result |
| :--- | :--- |
| Base HIL (`hil-tc4d9.py`) | **12/12 PASS** (`fnv1a`, `mul.u`, TC1.8 `div64`/`rem64`/`div64.u`/`rem64.u`, `f32` FPU `1H`, `f64` DFPU `2H`, DSP `add.h`/`adds.h`/`subs.h`/`mul.q`, nested `fib(10)=55`, live `CPU_ID`/`CORE_ID`) |
| Hardware atomics (`u32`/`u16`/`u8`) | **PASS** (`cmpswap.w`, `swap.w`, `dsync`, subword CAS loops: `67`, `40`, `57`) |
| Hardware trap/ISR (`syscall 3`) | **PASS** (RAM `BTV` `0x70100100`, `svlcx`/`rslcx`/`rfe`, `trap_count=1`, `last_tin=3`, `orig_btv=0x8ffffe00` restored) |
| IEEE 754-2019 `f32`/`f64` & HP | **PASS** (`fp_edge_mask=0x0fff` incl. NaN unordered, `-0.0`, `ADD.F` FTZ vs `ADD.DF` subnormals; `ftohp`/`hptof` `1.5f32 -> 0x3e00 -> 0x3fc00000`) |
| P0 EABI & SDA on silicon | **PASS** (`.sdata` `[a0]` `R_TRICORE_16SM` `0x12345678`, 24-byte `sret` `A4`/`A2` `709`) |
| `CCNT` (`0xFC04`) CoreMark-style `-O2` | **`33,423 cycles`**, `pspr0_bytes = 8,870`, `CRC = 0xfa97c4c4` |
| `CCNT` (`0xFC04`) CoreMark-style `-Oz` | **`143,549 cycles`**, `pspr0_bytes = 6,136` (**-30.8%** code size), `CRC = 0xfa97c4c4` |
| TC1.8 virtualization (`+hv`, `hil-tc4d9-hv.py`) | **15/15 PASS** (`VCON0=1`, `VCON1=0` in HV, `BHV=0x70100100`, 64-bit `mtdcr`/`mfdcr` L2 MPU `DPR0`/`CPR0`, `VM0` -> `rfh` -> `VM1` -> `hvcall 7` -> `rfh` resume -> `hvcall 42`, `hv_reply=0x2337`, `guest_post=0x796d`) |
| winIDEA DWARF + CSA unwinding | **PASS** (symbols-only `downloadWithoutCode`, `fib` BP at `tricore_tc4d9_hil.rs:42`, `D4=[10,9,8,7]`, 5-deep `PCXI` CSA chain + 6-frame `winIDEA` call stack, final `fib(10)=55`) |
| Standalone C++17 HIL (`hil-tc4d9-c.py`) | **8/8 PASS** (`core_id=0`, `A0`/`A1` SDA `0x12345678`, RTTI `0xcafe`, `.eh_frame` + CSA EH `0xe43b` incl. 40× >32-CSA stress loop, `setjmp` `42`, DFPU `483`, `errno` `17`) |
| Dual-Core `CPU0+CPU1` SMP HIL (`hil-tc4d9-smp.py`) | **12/12 PASS** (`swap.w`+`dsync` lock `4000`, per-core `errno` `101`/`202`, concurrent heap `64`/`64`, concurrent C++17 EH `210`/`2100`, `rustauto-atomic64` `0x2_0000_07b0` carry) |
| Rust `std` & `panic=unwind` HIL (`hil-tc4d9-std.py`) | **10/10 PASS** (`core_id=0`, `Vec`/`Box`/`HashMap`/`BTreeMap` `1489`, 64B `alloc`, `Mutex`/`RwLock`/`OnceLock`/`TLS` `176`, `println!`, LIFO `Drop` `catch_unwind` `0x321`, `resume_unwind` `99`, 40× >32-CSA loop `20`, `f64` DFPU `63`; TC1.8 `PCXI.UL` bit-20 fix verified) |
| Dual-Core `CPU0+CPU1` Rust `std` SMP HIL (`hil-tc4d9-std-smp.py`) | **12/12 PASS** (`core_id` `0`/`1`, `Mutex` `4000`, `RwLock` `2000`, `OnceLock` `0x777`, per-core `thread_local!` `101`/`202`, concurrent `Box`/`Vec` heap `64`/`64`, concurrent `catch_unwind`+`Drop` `210`/`2100`; `DIV`/`DIV.U` `Inst{19-16}=0x1` fix verified) |
| Vendor Baseline (`bench-vendor.py`, see `BENCHMARKS.md`) | **PASS** (TC4D9XP vs **AURIX GCC 11.3.1 `-O2`** `645,743 cyc` / `970 B`: Clang `-O2` **`397,600 cyc` (-38.4%, 1.62×, `1,462 B`)**, `rustc -O2` **`408,747 cyc` (-36.7%, 1.58×, `1,722 B`)**, Clang `-Oz` **`557,402 cyc` (-13.7%, `1,042 B`)**, `rustc -Oz` **`564,253 cyc` (-12.6%, `1,518 B`)**, 4/4 bit-exact checksums; G4MH size vs **CC-RH V2.08.00** `-Ospeed` `1,454 B`: Clang `-O2` **`1,218 B` (-16.2%)**, Clang `-Oz` **`938 B` (-35.5%)**, `rustc -O2` `1,496 B`, `rustc -Oz` **`1,380 B` (-5.1%)**) |
| 3-Way Vendor ABI Interop (`test-vendor-abi.py`, see `ABI_INTEROP.md`) | **10/10 PASS** (Live TC4D9XP **AURIX GCC 11.3.1** + RustAuto Clang + `rustc` linked via `tricore-elf-ld --mcpu=tc18`; RH850 **CC-RH V2.08.00** 6/6 compat + 4/4 `-mabi=ccrh` parity + direct `lld` `R_V850_PC9` (`100`) link) |
| iLLD / TASKING Interop (`test-illd-interop.py`) | **10/10 PASS** (Live TC4D9XP `magic=0x111d4d90`, `mask=0x3ff`; QEMU `tc37x` 10/10; `aurix-tc4dx-illd.ld` + `lsl-to-ld.py` v2 self-test + bidirectional `aurixgcc` ↔ `ld.lld` Step 5a/5b) |
| ISO 26262-6 MC/DC Coverage (`test-mcdc.py`) | **100.00% PASS** (Live TC4D9XP C11 `100.00%` MC/DC; QEMU `tc37x` C11 `100.00%` / `66.67%` / `0.00%` + native LLVM 22 Rust `#![no_std]` MC/DC under default `--min-mcdc 100.0`: `100.00%` 4-vector pass, `66.67%` 3-vector fail, `0.00%` complement-only fail; TC1.8 & RH850 G4MH Cargo ELF `__llvm_prf_bits` builds) |
| Static Stack & Call-Graph Analyzer (`test-stack-analyzer`) | **PASS** (`rustauto-stack-analyzer` v2: disasm prologue fallback, ISR preemption-priority nesting + TriCore CSA accounting, zero-dep JSON `--config`/`--isr`/`stack_overrides`; TriCore `152 B` / `6` CSA, RH850 `160 B`, negative budget & strict checks) |

## 7. Standalone C11 / C++17 Toolchain & Runtime

- **Multilib Selection (`lib/clang-runtimes/multilib.yaml`, 8 multilib profiles)**: Clang `BareMetal` resolves runtime libraries and headers automatically from `--target=`, `-mcpu=`, and `-mabi=`:
  - TriCore (2): `tricore/tc162` (`tc27x`, `tc37x`, `tc39x`, soft `f64`) and `tricore/tc18` (`tc49x`, `tc4dx`, hardware IEEE 754-2019 `f64` DFPU + `+hv`).
  - RH850 ELF-EABI (3): `rh850/g3m` (`rh850g3m`, `rh850g3kh`, zero G4MH-only instructions), `rh850/g4mh` (`rh850g4mh`), and `rh850/g4mh-fxu` (`rh850g4mh-fxu`).
  - RH850 CC-RH (`-mabi=ccrh` / `--target=rh850-unknown-none-ccrh`, 3): `rh850/g3m-ccrh` (`rh850g3m`, `rh850g3kh`), `rh850/g4mh-ccrh` (`rh850g4mh`), and `rh850/g4mh-fxu-ccrh` (`rh850g4mh-fxu`).
- **Multi-Core Synchronization in `runtime/c`**:
  - `malloc`/`calloc`/`realloc`/`free`, `rand`/`srand`, `std::mutex`/`std::recursive_mutex`, `std::set_terminate`/`std::get_terminate`, `__cxa_guard_acquire`/`release`/`abort`, and `__cxa_atexit`/`__cxa_finalize` are serialized with acquire/release spinlocks (`runtime/c/src/rustauto_lock.h`) lowering to native `swap.w` + `dsync` (TriCore) and `ldl.w`/`stc.w` + `syncm` (RH850).
  - `errno` (and the RAM fallback `<fenv.h>` state used on host, soft-float targets, TriCore, or RH850 when `PSW.CU0` is clear) is indexed per core (8 slots) via the weak overridable hook `uint32_t _rustauto_core_id(void)` (default returns `0` on host, hardware `CORE_ID`/`PEID` on TriCore/RH850). Multi-core or guest applications SHOULD override `_rustauto_core_id()` when hardware core ID registers are unavailable.
- **Expanded C11 & C++17 Standard Library Surface & Weak Platform Hooks**:
  - **C11 `libm.a` (`<math.h>`, `<cmath>`)**: Provides IEEE-754 single-rounding `fma`/`fmaf` alongside `asin`/`acos`, `sinh`/`cosh`/`tanh`, `log10`/`log2`/`exp2`, `hypot`, `modf`, and their `float` variants, compiled with `-ffunction-sections`/`-fdata-sections` so unreferenced functions add zero flash overhead.
  - **C11 `libc.a` (`<stdlib.h>`, `<stdio.h>`, `<time.h>`, `<fenv.h>`, `<wchar.h>`)**: Provides 64-bit integer and floating-point conversions (`strtoll`, `strtoull`, `strtod`, `strtof`), spinlock-protected `rand`/`srand`, `sscanf`/`vsscanf`, and bare-metal `<time.h>`, `<fenv.h>`, and `<wchar.h>`. On RH850 hardware FPU targets (`__RH850_FPU__`), `<fenv.h>` binds directly to `PSW.CU0`-guarded `FPSR` by default (falling back to per-core RAM state when `PSW.CU0` is clear). On TriCore (where `FPU_TRAP_CON[30:26]` are read-only trap-capture bits and `mtcr(PSW)` is Supervisor-only and overwritten on `RET` when `COMPAT.RM == 1`), host, and soft-float targets, `<fenv.h>` uses per-core software state by default. Platform firmware integrating hardware timers or custom FPU handling may still override the weak hooks `_rustauto_clock()`, `_rustauto_timespec_get()`, `_rustauto_fegetround()`, `_rustauto_fesetround()`, `_rustauto_fetestexcept()`, `_rustauto_feclearexcept()`, and `_rustauto_feraiseexcept()`.
  - **C++17 `libc++.a` & STL Headers**: In addition to freestanding utilities, `runtime/c/include/c++/v1/` provides `<atomic>` (lock-free for `<= 32`-bit types per `max_atomic_width = 32`, spinlock-backed for `> 32`-bit types to avoid unresolved `__atomic_*_8` libcalls), `<ratio>`, `<chrono>`, `<charconv>`, `<mutex>`, `<vector>`, `<string>`, `<deque>`, `<list>`, `<map>`, `<set>`, `<unordered_map>`, and `<sstream>`, supporting both `-fno-exceptions` (recommended for ASIL firmware) and `-fexceptions`. RTOS integrations may override the weak C-linkage hooks `_rustauto_mutex_lock()`, `_rustauto_mutex_trylock()`, and `_rustauto_mutex_unlock()` (`runtime/c/src/mutex.cpp`) to substitute OS blocking primitives for the default IRQ-safe spinlocks. Full POSIX `<locale>`, `<filesystem>`, and host `<iostream>` file streams remain out of scope for bare-metal firmware.
- **Interrupt Attributes & Non-Local Jumps**:
  - Clang hardware ISR ABI attributes: `__attribute__((interrupt("isr"|"trap"|"hv")))` on TriCore and `__attribute__((interrupt("ei"|"fe"|"ei-bank"|"ei-nested")))` on RH850 (matching `GCC<"interrupt">` in `patches/llvm-22-rustauto.patch`, with automatic `FPSR`, `PSW.CU1`-guarded G4MH-FXU `FXSR`/`WR0..WR31`, and nested `EIPC`/`EIPSW` context preservation per §5).
  - Native Rust hardware ISR ABIs (`rustc` 1.101.0): `extern "tricore-interrupt"`, `extern "tricore-interrupt-trap"`, and `extern "tricore-interrupt-hv"` on TriCore (`svlcx` / `rslcx` + `rfe`, or `rfh` when `+hv` is enabled; falls back to `rfe` when `+hv` is disabled), and `extern "rh850-interrupt-ei"`, `extern "rh850-interrupt-fe"`, and `extern "rh850-interrupt-ei-bank"` on RH850 (minimal clobbered-register saves + `eiret`, `feret`, or `resbank` + `eiret`). Interrupt handlers must take zero arguments, return `()` or `!`, and cannot be called directly from normal Rust code.
  - Bare-metal `setjmp`/`longjmp` (`<setjmp.h>` with `returns_twice`) unwinds TriCore CSAs and restores caller `PSW.CDC` and outer `A11`; avoid `longjmp` across hardware ISR boundaries and qualify `setjmp` usage with `volatile` locals per ISO C11.
- **RTTI, Exceptions & LTO**:
  - Embedded `libc++.a` provides Itanium RTTI (`dynamic_cast` across single, multiple, and virtual inheritance) and zero-cost Itanium DWARF `.eh_frame` C++17 exception unwinding (`runtime/c/src/unwind.cpp`, separate archive members so `-fno-exceptions` pays zero size cost). Safety-critical C++17 firmware should still prefer `-fno-exceptions` for deterministic worst-case latency (see `KB-007` in `qualification/KNOWN_BUGS.md`).
  - Staged `build/toolchain/bin/rustc` includes host `std` and `proc_macro`, allowing native Cargo `build.rs` scripts and procedural macros.
  - Full LTO (`-flto`), ThinLTO (`-flto=thin`), and cross-language Rust+C ThinLTO (`-C linker-plugin-lto -C lto=thin`) are supported via LLD.

## 8. Known Limitations & Mitigations (see `qualification/KNOWN_BUGS.md`)

| ID | Component | Limitation / Scope | Required Mitigation |
| :--- | :--- | :--- | :--- |
| KL-01 | RH850 Hardware Execution | TriCore TC1.8 executes on live **AURIX TC4D9XP** silicon and TC1.6.2 executes on `qemu-system-tricore` (`tc37x`); RH850 compiler/linker (EABI, SDA, `BranchRelaxation`, `RH850LongThunk`, `EF_RH850_*`), DWARF, native `llvm-objdump`, and RAM-only U2B24E HIL ELFs (`base`/`ext`/`hv`) are verified on host (`scripts/hil-u2b24e.py --backend dry-run`), pending a debug probe (E2 / J-Link / iC7mini LPD4 adapter) for live silicon execution. | Do not claim ASIL D target qualification for RH850 until live RH850/U2B24E HIL and debugger unwinding runs pass. |
| KL-02 | 64-bit Atomic Width | Native hardware atomics cover 8-, 16-, and 32-bit types (`max_atomic_width = 32`). 64-bit atomic intrinsics exceed 32 bits and lower to `__atomic_*_8` runtime libcalls. | Restrict lock-free hardware-atomic interop to `<= 32`-bit atomics, or link `crates/rustauto-atomic64` (multi-core safe 16-bucket hashed `swap.w`/`ldl.w` spinlocks with IRQ-state-preserving `disable`/`restore` and `PSW.ID` save/restore). |
| KL-03 | TC1.8 `f32` Subnormal FTZ | TriCore TC1.8 `ADD.F` (`1H`) flushes `f32` subnormals to zero (`sp_subnorm_to_zero`), whereas `ADD.DF` (`2H`) preserves `f64` subnormals. | Use `f64` DFPU if gradual underflow on subnormals is required. |
| KL-04 | Rust MC/DC Decision-Complexity Limits | Native LLVM 22 MC/DC instrumentation in `rustc` (`-C instrument-coverage=mcdc`) supports short-circuit boolean expressions (`&&`, `||`, `!`) up to `max_conditions = 32,767` conditions and `MAX_MCDC_TEST_VECTORS = 4,096` test vectors (`512 B` of `__llvm_prf_bits` bitmap) per decision. Decisions exceeding these bounds, or decisions containing `if let` / `let`-chain bindings, gracefully fall back to ordinary branch coverage without emitting an MC/DC decision record. | Keep safety-critical boolean decisions within `<= 12` conditions (and avoid `let`-chains inside MC/DC-gated boolean expressions); `cargo-rustauto-cov` enforces `--min-mcdc 100.0` fail-closed and reports uncovered or uninstrumented decisions in `llvm-cov` exports. |
