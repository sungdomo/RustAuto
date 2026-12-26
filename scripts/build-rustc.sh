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

cat > "${RUST_DIR}/bootstrap.toml" <<EOF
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

[rust]
channel = "dev"
debug-assertions = false
debuginfo-level = 0
lld = false
llvm-tools = false

[target.x86_64-unknown-linux-gnu]
llvm-config = "${LLVM_CONFIG}"
llvm-has-rust-patches = false
EOF

cd "${RUST_DIR}"
CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" \
BOOTSTRAP_SKIP_TARGET_SANITY=1 \
CC="${CC_BIN}" \
CXX="${CXX_BIN}" \
  python3 x.py build --stage 1 compiler/rustc library/std library/proc_macro \
  --target x86_64-unknown-linux-gnu,tricore-tc162-unknown-rustauto-eabi,tricore-tc18-unknown-rustauto-eabi,rh850-g3m-unknown-rustauto-eabi,rh850-g4mh-unknown-rustauto-eabi \
  --warnings=warn \
  --set rust.backtrace=false \
  --set rust.debuginfo-level-std=0 \
  --set build.optimized-compiler-builtins=false

CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}" \
BOOTSTRAP_SKIP_TARGET_SANITY=1 \
CC="${CC_BIN}" \
CXX="${CXX_BIN}" \
  python3 x.py build --stage 1 clippy rustfmt rust-analyzer-proc-macro-srv \
  --target x86_64-unknown-linux-gnu \
  --warnings=warn \
  --set rust.backtrace=false \
  --set rust.debuginfo-level-std=0 \
  --set build.optimized-compiler-builtins=false

if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
  RUST_LLD_DIR="${RUST_DIR}/build/x86_64-unknown-linux-gnu/stage1/lib/rustlib/x86_64-unknown-linux-gnu/bin"
  mkdir -p "${RUST_LLD_DIR}"
  cp -f "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${RUST_LLD_DIR}/rust-lld"
fi

echo "[build-rustc] Built stage-1 rustc. Next step: make install-toolchain"
