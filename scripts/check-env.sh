#!/usr/bin/env bash
set -euo pipefail

if [[ -d /usr/lib/llvm-22/bin ]]; then
  export PATH="/usr/lib/llvm-22/bin:${PATH}"
fi
export PATH="${HOME}/.cargo/bin:${PATH}"

REQUIRED_TOOLS=(
  rustc
  cargo
  clang
  clang++
  lld
  llvm-tblgen
  cmake
  python3
  readelf
  objdump
  gdb-multiarch
  qemu-system-tricore
)

OPTIONAL_TOOLS=(
  ninja
  ccache
  rustfmt
  cargo-clippy
  ruff
  shellcheck
  pre-commit
)

missing=0
echo "=== RustAuto Host Toolchain Check ==="
for tool in "${REQUIRED_TOOLS[@]}"; do
  if command -v "$tool" >/dev/null 2>&1; then
    path="$(command -v "$tool")"
    ver="$("$tool" --version 2>/dev/null | head -n 1 || true)"
    printf "  [OK] %-20s %s (%s)\n" "$tool" "$path" "$ver"
  else
    printf "  [MISSING] %s\n" "$tool"
    missing=1
  fi
done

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
fi

avail_kb="$(df -Pk "$(cd "$(dirname "$0")/.." && pwd)" | awk 'NR==2 {print $4}')"
avail_gb=$(( avail_kb / 1024 / 1024 ))
echo "  Available disk space: ${avail_gb} GiB"
if (( avail_gb < 40 )); then
  echo "  [WARN] Less than 40 GiB free; sufficient for Phase 0, but mount/free >= 40 GiB before running scripts/sync-upstream.sh --confirm."
fi

if (( missing != 0 )); then
  echo ""
  echo "ERROR: One or more required tools are missing." >&2
  exit 1
fi

echo ""
echo "Environment check passed."
