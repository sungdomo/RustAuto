#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
UPSTREAM_DIR="${ROOT_DIR}/upstream"

LLVM_TAG="${LLVM_TAG:-llvmorg-22.1.8}"
RUST_TAG="${RUST_TAG:-1.100.1}"

CONFIRM=0
if [[ "${1:-}" == "--confirm" ]]; then
  CONFIRM=1
fi

echo "=== RustAuto Upstream Sync Plan ==="
echo "  Root:        ${ROOT_DIR}"
echo "  Upstream:    ${UPSTREAM_DIR}"
echo "  LLVM tag:    ${LLVM_TAG}"
echo "  Rust tag:    ${RUST_TAG}"
echo "  Targets:     llvm-targets/TriCore, llvm-targets/RH850"
echo ""

if (( CONFIRM == 0 )); then
  echo "Dry-run mode (no network clones performed)."
  echo "Actions that --confirm will execute:"
  echo "  1. Check available disk space (>= 40 GiB recommended)."
  echo "  2. Shallow-clone llvm-project (${LLVM_TAG}) into ${UPSTREAM_DIR}/llvm-project"
  echo "  3. Shallow-clone rust (${RUST_TAG}) into ${UPSTREAM_DIR}/rust"
  echo "  4. Symlink ${ROOT_DIR}/llvm-targets/TriCore -> ${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/TriCore"
  echo "  5. Symlink ${ROOT_DIR}/llvm-targets/RH850   -> ${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/RH850"
  echo ""
  echo "Re-run with: $0 --confirm"
  exit 0
fi

avail_kb="$(df -Pk "${ROOT_DIR}" | awk 'NR==2 {print $4}')"
avail_gb=$(( avail_kb / 1024 / 1024 ))
if (( avail_gb < 40 )); then
  echo "ERROR: Only ${avail_gb} GiB free; at least 40 GiB is recommended for LLVM + rustc builds." >&2
  exit 1
fi

mkdir -p "${UPSTREAM_DIR}"

if [[ ! -d "${UPSTREAM_DIR}/llvm-project" ]]; then
  git clone --depth 1 --branch "${LLVM_TAG}" https://github.com/llvm/llvm-project.git "${UPSTREAM_DIR}/llvm-project"
fi

if [[ ! -d "${UPSTREAM_DIR}/rust" ]]; then
  git clone --depth 1 --branch "${RUST_TAG}" https://github.com/rust-lang/rust.git "${UPSTREAM_DIR}/rust"
fi

if [[ ! -f "${UPSTREAM_DIR}/rust/library/backtrace/Cargo.toml" ]]; then
  git -C "${UPSTREAM_DIR}/rust" submodule update --init --depth 1 library/backtrace
fi

if [[ -f "${ROOT_DIR}/patches/llvm-22-rustauto.patch" ]]; then
  if git -C "${UPSTREAM_DIR}/llvm-project" apply --check "${ROOT_DIR}/patches/llvm-22-rustauto.patch" 2>/dev/null; then
    git -C "${UPSTREAM_DIR}/llvm-project" apply "${ROOT_DIR}/patches/llvm-22-rustauto.patch"
    echo "Applied patches/llvm-22-rustauto.patch"
  else
    echo "patches/llvm-22-rustauto.patch already applied or skipped."
  fi
fi

if [[ -f "${ROOT_DIR}/patches/rust-1.100-rustauto.patch" ]]; then
  if git -C "${UPSTREAM_DIR}/rust" apply --check "${ROOT_DIR}/patches/rust-1.100-rustauto.patch" 2>/dev/null; then
    git -C "${UPSTREAM_DIR}/rust" apply "${ROOT_DIR}/patches/rust-1.100-rustauto.patch"
    echo "Applied patches/rust-1.100-rustauto.patch"
  else
    echo "patches/rust-1.100-rustauto.patch already applied or skipped."
  fi
fi

ln -sfn "${ROOT_DIR}/llvm-targets/TriCore" "${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/TriCore"
ln -sfn "${ROOT_DIR}/llvm-targets/RH850"   "${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/RH850"

cat <<EOF

Next steps to build out-of-tree LLVM 22 + rustc:
  cmake -S ${UPSTREAM_DIR}/llvm-project/llvm -B ${ROOT_DIR}/build/llvm \\
    -DCMAKE_BUILD_TYPE=Release \\
    -DLLVM_EXPERIMENTAL_TARGETS_TO_BUILD="TriCore;RH850" \\
    -DLLVM_TARGETS_TO_BUILD="X86" \\
    -DLLVM_ENABLE_PROJECTS="clang;lld"
  cmake --build ${ROOT_DIR}/build/llvm -j\$(nproc)
EOF
