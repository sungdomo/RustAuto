#!/usr/bin/env bash
set -euo pipefail

if (( $# < 2 )); then
  echo "Usage: $0 <rust-target> <out-dir>" >&2
  exit 1
fi

TARGET="$1"
OUT_DIR="$2"
DEMO_DIR="$(cd "$(dirname "$0")" && pwd)"
TC_DIR="${RUSTAUTO_TOOLCHAIN_DIR:-${DEMO_DIR}/../../build/toolchain}"
TC_BIN="${TC_DIR}/bin"

case "${TARGET}" in
  tricore-tc162-*) TRIPLE="tricore-unknown-none-eabi"; CPU="tc37x" ;;
  tricore-tc18-*)  TRIPLE="tricore-unknown-none-eabi"; CPU="tc49x" ;;
  rh850-g3m-*)     TRIPLE="rh850-unknown-none-eabi";   CPU="rh850g3m" ;;
  rh850-g4mh-*)    TRIPLE="rh850-unknown-none-eabi";   CPU="rh850g4mh" ;;
  *)
    echo "ERROR: unsupported target '${TARGET}'" >&2
    exit 1
    ;;
esac

mkdir -p "${OUT_DIR}"
"${TC_BIN}/clang" --target="${TRIPLE}" -mcpu="${CPU}" \
  -ffreestanding -O2 -g -Wall -Werror \
  -c "${DEMO_DIR}/csrc/sensor_c.c" -o "${OUT_DIR}/sensor_c.o"
"${TC_BIN}/clang++" --target="${TRIPLE}" -mcpu="${CPU}" \
  -std=c++17 -ffreestanding -fno-exceptions -fno-rtti -O2 -g -Wall -Werror \
  -c "${DEMO_DIR}/csrc/ctrl_cpp.cpp" -o "${OUT_DIR}/ctrl_cpp.o"
"${TC_BIN}/llvm-ar" rcsD "${OUT_DIR}/libmixed_native.a" \
  "${OUT_DIR}/sensor_c.o" "${OUT_DIR}/ctrl_cpp.o"
