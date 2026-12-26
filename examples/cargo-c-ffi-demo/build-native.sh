#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 )); then
  echo "Usage: $0 <rust-target> <out-dir>" >&2
  exit 1
fi

TARGET="$1"
OUT_DIR="$2"
DEMO_DIR="$(cd "$(dirname "$0")" && pwd)"

resolve_tc_bin() {
  if [[ -n "${RUSTAUTO_TOOLCHAIN_DIR:-}" ]]; then
    echo "${RUSTAUTO_TOOLCHAIN_DIR}/bin"
    return 0
  fi
  if [[ -n "${RUSTC:-}" ]]; then
    local rustc_bin sysroot
    rustc_bin="$(cd "$(dirname "${RUSTC}")" && pwd)"
    if [[ -x "${rustc_bin}/clang" ]]; then
      echo "${rustc_bin}"
      return 0
    fi
    if sysroot="$("${RUSTC}" --print sysroot 2>/dev/null)" && [[ -x "${sysroot}/bin/clang" ]]; then
      echo "${sysroot}/bin"
      return 0
    fi
  fi
  if command -v clang >/dev/null 2>&1; then
    dirname "$(command -v clang)"
    return 0
  fi
  if command -v rustc >/dev/null 2>&1; then
    local rustc_path rustc_bin sysroot
    rustc_path="$(command -v rustc)"
    rustc_bin="$(cd "$(dirname "${rustc_path}")" && pwd)"
    if [[ -x "${rustc_bin}/clang" ]]; then
      echo "${rustc_bin}"
      return 0
    fi
    if sysroot="$("${rustc_path}" --print sysroot 2>/dev/null)" && [[ -x "${sysroot}/bin/clang" ]]; then
      echo "${sysroot}/bin"
      return 0
    fi
  fi
  echo "ERROR: could not locate RustAuto toolchain bin/ (set RUSTAUTO_TOOLCHAIN_DIR, RUSTC, or PATH)." >&2
  exit 1
}

TC_BIN="$(resolve_tc_bin)"

EXTRA_FLAGS=()
case "${TARGET}" in
  tricore-tc162-*) TRIPLE="tricore-unknown-none-eabi"; CPU="tc37x" ;;
  tricore-tc18-*)  TRIPLE="tricore-unknown-none-eabi"; CPU="tc49x" ;;
  rh850-g3m-*-ccrh)  TRIPLE="rh850-unknown-none-eabi"; CPU="rh850g3m";  EXTRA_FLAGS=(-mabi=ccrh) ;;
  rh850-g4mh-*-ccrh) TRIPLE="rh850-unknown-none-eabi"; CPU="rh850g4mh"; EXTRA_FLAGS=(-mabi=ccrh) ;;
  rh850-g3m-*)     TRIPLE="rh850-unknown-none-eabi";   CPU="rh850g3m" ;;
  rh850-g4mh-*)    TRIPLE="rh850-unknown-none-eabi";   CPU="rh850g4mh" ;;
  *)
    echo "ERROR: unsupported target '${TARGET}'" >&2
    exit 1
    ;;
esac

mkdir -p "${OUT_DIR}"
"${TC_BIN}/clang" --target="${TRIPLE}" -mcpu="${CPU}" "${EXTRA_FLAGS[@]}" \
  -ffreestanding -O2 -g -Wall -Werror \
  -c "${DEMO_DIR}/csrc/sensor_c.c" -o "${OUT_DIR}/sensor_c.o"
"${TC_BIN}/clang++" --target="${TRIPLE}" -mcpu="${CPU}" "${EXTRA_FLAGS[@]}" \
  -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -g -Wall -Werror \
  -c "${DEMO_DIR}/csrc/ctrl_cpp.cpp" -o "${OUT_DIR}/ctrl_cpp.o"
"${TC_BIN}/llvm-ar" rcsD "${OUT_DIR}/libmixed_native.a" \
  "${OUT_DIR}/sensor_c.o" "${OUT_DIR}/ctrl_cpp.o"
