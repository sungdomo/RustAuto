#!/usr/bin/env bash
set -euo pipefail

if [[ -d /usr/lib/llvm-22/bin ]]; then
  export PATH="/usr/lib/llvm-22/bin:${PATH}"
fi
export PATH="${HOME}/.cargo/bin:${PATH}"

REQUIRED_TOOLS=(
  rustc
  cargo
  rustup
  clang
  clang++
  lld
  llvm-tblgen
  llvm-dwarfdump
  cmake
  python3
  git
  readelf
  objdump
  gdb-multiarch
  qemu-system-tricore
)

OPTIONAL_TOOLS=(
  ninja
  sccache
  ccache
  rustfmt
  cargo-clippy
  ruff
  shellcheck
  pre-commit
)

missing=0
need_llvm=0
need_sys=0
need_rust=0

echo "=== RustAuto Host Toolchain Check ==="
for tool in "${REQUIRED_TOOLS[@]}"; do
  if command -v "$tool" >/dev/null 2>&1; then
    path="$(command -v "$tool")"
    ver="$("$tool" --version 2>/dev/null | head -n 1 || true)"
    printf "  [OK] %-20s %s (%s)\n" "$tool" "$path" "$ver"
  else
    printf "  [MISSING] %s\n" "$tool"
    missing=1
    case "$tool" in
      clang|clang++|lld|llvm-tblgen|llvm-dwarfdump) need_llvm=1 ;;
      rustc|cargo|rustup) need_rust=1 ;;
      *) need_sys=1 ;;
    esac
  fi
done

echo ""
echo "=== LLVM 22 Version Check ==="
if command -v clang >/dev/null 2>&1; then
  clang_ver="$(clang --version 2>/dev/null | head -n 1 || true)"
  if echo "${clang_ver}" | grep -qE 'version 22\.'; then
    echo "  [OK] clang matches LLVM 22 (${clang_ver})"
  else
    echo "  [VERSION MISMATCH] clang must be LLVM 22, found: ${clang_ver}"
    missing=1
    need_llvm=1
  fi
fi
if command -v llvm-tblgen >/dev/null 2>&1; then
  tblgen_ver="$(llvm-tblgen --version 2>/dev/null | grep -m 1 'LLVM version' || llvm-tblgen --version 2>/dev/null | head -n 1 || true)"
  if llvm-tblgen --version 2>/dev/null | grep -qE 'LLVM version 22\.'; then
    echo "  [OK] llvm-tblgen matches LLVM 22 (${tblgen_ver##*LLVM })"
  else
    echo "  [VERSION MISMATCH] llvm-tblgen must be LLVM 22, found: ${tblgen_ver}"
    missing=1
    need_llvm=1
  fi
fi

echo ""
echo "=== Optional Tools ==="
for tool in "${OPTIONAL_TOOLS[@]}"; do
  if command -v "$tool" >/dev/null 2>&1; then
    printf "  [OK] %-20s %s\n" "$tool" "$(command -v "$tool")"
  else
    printf "  [--] %-20s not installed\n" "$tool"
  fi
done

echo ""
echo "=== LLVM Headers & Disk Check ==="
if [[ -f /usr/include/llvm-22/llvm/Target/Target.td ]]; then
  echo "  [OK] /usr/include/llvm-22/llvm/Target/Target.td"
elif [[ -f /usr/lib/llvm-22/include/llvm/Target/Target.td ]]; then
  echo "  [OK] /usr/lib/llvm-22/include/llvm/Target/Target.td"
else
  echo "  [MISSING] /usr/include/llvm-22/llvm/Target/Target.td (or /usr/lib/llvm-22/include/...)"
  missing=1
  need_llvm=1
fi

avail_kb="$(df -Pk "$(cd "$(dirname "$0")/.." && pwd)" | awk 'NR==2 {print $4}')"
avail_gb=$(( avail_kb / 1024 / 1024 ))
echo "  Available disk space: ${avail_gb} GiB"
if (( avail_gb < 40 )); then
  echo "  [WARN] Less than 40 GiB free; sufficient for Phase 0, but mount/free >= 40 GiB before running scripts/sync-upstream.sh --confirm."
fi

if (( missing != 0 )); then
  echo "" >&2
  echo "ERROR: One or more required tools or LLVM 22 version checks failed." >&2
  echo "" >&2
  echo "Install hints for Ubuntu 24.04 (noble):" >&2
  if (( need_llvm != 0 )); then
    cat >&2 <<'EOF'
  # LLVM 22 (clang-22, lld-22, llvm-22, llvm-22-dev, llvm-22-tools):
  sudo apt-get update && sudo apt-get install -y ca-certificates curl gnupg
  curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key | sudo gpg --dearmor -o /usr/share/keyrings/llvm-archive-keyring.gpg
  echo "deb [signed-by=/usr/share/keyrings/llvm-archive-keyring.gpg] https://apt.llvm.org/noble/ llvm-toolchain-noble-22 main" | sudo tee /etc/apt/sources.list.d/llvm-22.list
  sudo apt-get update && sudo apt-get install -y llvm-22 llvm-22-dev llvm-22-tools lld-22 clang-22
  export PATH="/usr/lib/llvm-22/bin:${PATH}"
EOF
  fi
  if (( need_sys != 0 )); then
    cat >&2 <<'EOF'
  # Host build, emulation, and inspection tools:
  sudo apt-get update && sudo apt-get install -y binutils gdb-multiarch qemu-system-misc cmake ninja-build python3 git
EOF
  fi
  if (( need_rust != 0 )); then
    cat >&2 <<'EOF'
  # Rustup & pinned Rust 1.100.1 toolchain:
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  export PATH="${HOME}/.cargo/bin:${PATH}"
  rustup toolchain install 1.100.1 --profile minimal && rustup default 1.100.1
EOF
  fi
  exit 1
fi

echo ""
echo "Environment check passed."
