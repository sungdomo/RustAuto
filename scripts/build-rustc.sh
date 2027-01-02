#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
RUST_DIR="${ROOT_DIR}/upstream/rust"
LLVM_CONFIG="${ROOT_DIR}/build/llvm-rustc/bin/llvm-config"

if [[ -d /usr/lib/llvm-22/bin ]]; then
  export PATH="/usr/lib/llvm-22/bin:${PATH}"
fi
if [[ -d "${HOME}/.cargo/bin" ]]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

if [[ ! -f "${RUST_DIR}/x.py" ]]; then
  echo "ERROR: ${RUST_DIR}/x.py not found; run './scripts/sync-upstream.sh --confirm' first." >&2
  exit 1
fi

if [[ ! -x "${LLVM_CONFIG}" ]]; then
  echo "ERROR: ${LLVM_CONFIG} not found; run 'make build-llvm' first." >&2
  exit 1
fi

if [[ -n "${CC:-}" ]]; then
  CC_BIN="${CC}"
elif [[ -x /usr/lib/llvm-22/bin/clang ]]; then
  CC_BIN="/usr/lib/llvm-22/bin/clang"
elif command -v clang >/dev/null 2>&1; then
  CC_BIN="$(command -v clang)"
else
  echo "ERROR: clang not found; run 'make check-env' for installation instructions." >&2
  exit 1
fi

if [[ -n "${CXX:-}" ]]; then
  CXX_BIN="${CXX}"
elif [[ -x /usr/lib/llvm-22/bin/clang++ ]]; then
  CXX_BIN="/usr/lib/llvm-22/bin/clang++"
elif command -v clang++ >/dev/null 2>&1; then
  CXX_BIN="$(command -v clang++)"
else
  echo "ERROR: clang++ not found; run 'make check-env' for installation instructions." >&2
  exit 1
fi

RUSTC_WRAPPER_BIN=""
BOOTSTRAP_CCACHE=""
SCCACHE_BIN=""
if [[ -n "${RUSTC_WRAPPER+x}" ]]; then
  RUSTC_WRAPPER_BIN="${RUSTC_WRAPPER}"
  if [[ -n "${RUSTC_WRAPPER_BIN}" && "$(basename -- "${RUSTC_WRAPPER_BIN}")" == "sccache" ]]; then
    SCCACHE_BIN="${RUSTC_WRAPPER_BIN}"
  fi
elif command -v sccache >/dev/null 2>&1; then
  BOOTSTRAP_CCACHE="sccache"
  SCCACHE_BIN="sccache"
fi

if [[ -n "${RUSTC_WRAPPER_BIN}" ]]; then
  echo "[build-rustc] Using rustc wrapper: ${RUSTC_WRAPPER_BIN}"
fi
if [[ -n "${BOOTSTRAP_CCACHE}" ]]; then
  echo "[build-rustc] Using bootstrap compiler cache: ${BOOTSTRAP_CCACHE}"
fi

# Rust 1.101.0 bootstrap uses #[serde(deny_unknown_fields)] on bootstrap.toml
# and has no [build] rustc-wrapper key. Instead, [build] ccache = "sccache"
# wraps both rustc (via bootstrap's Cargo RUSTC_WRAPPER wiring) and C/C++ glue.
# Never set both [build] ccache and outer RUSTC_WRAPPER (that double-wraps
# sccache), and never set ccache = "ccache" (bootstrap passes it to Cargo as
# RUSTC_WRAPPER=ccache, which fails on rustc).
# Also explicitly set [rust] incremental = false: profile = "compiler" defaults
# to incremental = true, which suppresses RUSTC_WRAPPER=sccache in bootstrap
# and overrides CARGO_INCREMENTAL=0 with 1.
{
  cat <<EOF
change-id = "ignore"
profile = "compiler"

[llvm]
download-ci-llvm = false

[build]
submodules = false
extended = true
tools = ["clippy", "rustfmt", "rust-analyzer-proc-macro-srv"]
docs = false
host = ["x86_64-unknown-linux-gnu"]
target = ["x86_64-unknown-linux-gnu"]
EOF
  if [[ -n "${BOOTSTRAP_CCACHE}" ]]; then
    printf 'ccache = "%s"\n' "${BOOTSTRAP_CCACHE}"
  fi
  cat <<EOF

[rust]
channel = "dev"
incremental = false
debug-assertions = false
debuginfo-level = 0
lld = false
llvm-tools = false

[target.x86_64-unknown-linux-gnu]
llvm-config = "${LLVM_CONFIG}"
llvm-has-rust-patches = false
EOF
} > "${RUST_DIR}/bootstrap.toml"

run_x_py() {
  if [[ -n "${RUSTC_WRAPPER_BIN}" ]]; then
    CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" \
    BOOTSTRAP_SKIP_TARGET_SANITY=1 \
    CC="${CC_BIN}" \
    CXX="${CXX_BIN}" \
    RUSTC_WRAPPER="${RUSTC_WRAPPER_BIN}" \
      python3 x.py "$@"
  else
    CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" \
    BOOTSTRAP_SKIP_TARGET_SANITY=1 \
    CC="${CC_BIN}" \
    CXX="${CXX_BIN}" \
      env -u RUSTC_WRAPPER \
      python3 x.py "$@"
  fi
}

cd "${RUST_DIR}"
# Rust 1.101.0 bootstrap's Sysroot::run(stage1) wipes stage1/ on every x.py
# invocation. Build the stage-1 compiler and tools (staged under
# stage1-tools-bin/) in Phase 1, then build library/std and
# library/proc_macro once for host + all 4 embedded targets in Phase 2 so
# host libstd/libproc_macro are neither compiled twice nor wiped.
run_x_py build --stage 1 compiler/rustc clippy rustfmt rust-analyzer-proc-macro-srv \
  --target x86_64-unknown-linux-gnu \
  --warnings=warn \
  --set rust.backtrace=false \
  --set rust.debuginfo-level-std=0 \
  --set build.optimized-compiler-builtins=false

run_x_py build --stage 1 library/std library/proc_macro \
  --target x86_64-unknown-linux-gnu,tricore-tc162-unknown-rustauto-eabi,tricore-tc18-unknown-rustauto-eabi,rh850-g3m-unknown-rustauto-eabi,rh850-g4mh-unknown-rustauto-eabi \
  --warnings=warn \
  --set rust.backtrace=false \
  --set rust.debuginfo-level-std=0 \
  --set build.optimized-compiler-builtins=false

STAGE1_DIR="${RUST_DIR}/build/x86_64-unknown-linux-gnu/stage1"
STAGE1_TOOLS_BIN="${RUST_DIR}/build/x86_64-unknown-linux-gnu/stage1-tools-bin"
for tool in clippy-driver cargo-clippy rustfmt cargo-fmt; do
  if [[ ! -x "${STAGE1_DIR}/bin/${tool}" && ! -x "${STAGE1_TOOLS_BIN}/${tool}" ]]; then
    echo "ERROR: missing stage-1 tool '${tool}' in ${STAGE1_DIR}/bin or ${STAGE1_TOOLS_BIN}" >&2
    exit 1
  fi
done
if [[ ! -x "${STAGE1_DIR}/libexec/rust-analyzer-proc-macro-srv" \
  && ! -x "${STAGE1_DIR}/bin/rust-analyzer-proc-macro-srv" \
  && ! -x "${STAGE1_TOOLS_BIN}/rust-analyzer-proc-macro-srv" ]]; then
  echo "ERROR: missing stage-1 rust-analyzer-proc-macro-srv in ${STAGE1_DIR}" >&2
  exit 1
fi
for tgt in \
  x86_64-unknown-linux-gnu \
  tricore-tc162-unknown-rustauto-eabi \
  tricore-tc18-unknown-rustauto-eabi \
  rh850-g3m-unknown-rustauto-eabi \
  rh850-g4mh-unknown-rustauto-eabi; do
  if ! compgen -G "${STAGE1_DIR}/lib/rustlib/${tgt}/lib/libstd*.rlib" >/dev/null; then
    echo "ERROR: missing stage-1 std sysroot (libstd*.rlib) for ${tgt}" >&2
    exit 1
  fi
done
if ! compgen -G "${STAGE1_DIR}/lib/rustlib/x86_64-unknown-linux-gnu/lib/libproc_macro*.rlib" >/dev/null; then
  echo "ERROR: missing stage-1 proc_macro sysroot (libproc_macro*.rlib) for x86_64-unknown-linux-gnu" >&2
  exit 1
fi

if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
  RUST_LLD_DIR="${RUST_DIR}/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin"
  mkdir -p "${RUST_LLD_DIR}"
  cp -f "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${RUST_LLD_DIR}/rust-lld"
fi

if [[ -n "${SCCACHE_BIN}" ]]; then
  "${SCCACHE_BIN}" --show-stats || true
fi

echo "[build-rustc] Built stage-1 rustc. Next step: make install-toolchain"
