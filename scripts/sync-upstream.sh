#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
UPSTREAM_DIR="${ROOT_DIR}/upstream"

LLVM_TAG="${LLVM_TAG:-llvmorg-22.1.8}"
RUST_TAG="${RUST_TAG:-1.100.1}"

usage() {
  cat <<EOF
Usage: $0 [--confirm] [-h|--help]

Sync pinned upstream LLVM (${LLVM_TAG}) and Rust (${RUST_TAG}) sources, apply
RustAuto patches, and symlink llvm-targets/{TriCore,RH850}.

Options:
  --confirm    Execute network clones, patch application, and symlinks.
               Without --confirm, prints the dry-run plan and exits 0.
  -h, --help   Show this help message and exit.

Environment variables:
  LLVM_TAG     Upstream llvm-project git tag (default: llvmorg-22.1.8)
  RUST_TAG     Upstream rust git tag (default: 1.100.1)
EOF
}

CONFIRM=0
while (( $# > 0 )); do
  case "$1" in
    --confirm)
      CONFIRM=1
      shift 1
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "ERROR: unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
    *)
      echo "ERROR: unexpected argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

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

apply_patch_strict() {
  local repo_dir="$1"
  local patch_file="$2"
  local patch_label="$3"
  if [[ ! -f "${patch_file}" ]]; then
    echo "ERROR: missing required patch ${patch_label}" >&2
    exit 1
  fi
  if git -C "${repo_dir}" apply --check "${patch_file}" 2>/dev/null; then
    git -C "${repo_dir}" apply --index "${patch_file}"
    echo "Applied ${patch_label}"
  elif git -C "${repo_dir}" apply --reverse --check "${patch_file}" 2>/dev/null; then
    echo "${patch_label} already applied."
  else
    echo "ERROR: ${patch_label} failed to apply cleanly (and is not already applied)!" >&2
    git -C "${repo_dir}" apply --check "${patch_file}"
    exit 1
  fi
}

apply_patch_strict "${UPSTREAM_DIR}/llvm-project" "${ROOT_DIR}/patches/llvm-22-rustauto.patch" "patches/llvm-22-rustauto.patch"
apply_patch_strict "${UPSTREAM_DIR}/rust" "${ROOT_DIR}/patches/rust-1.100-rustauto.patch" "patches/rust-1.100-rustauto.patch"

ln -sfn "${ROOT_DIR}/llvm-targets/TriCore" "${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/TriCore"
ln -sfn "${ROOT_DIR}/llvm-targets/RH850"   "${UPSTREAM_DIR}/llvm-project/llvm/lib/Target/RH850"

cat <<EOF

Next steps to build out-of-tree LLVM 22 (build/llvm-rustc) + stage-1 rustc:
  make bootstrap-compiler
  make install-toolchain
EOF
