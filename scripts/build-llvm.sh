#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
LLVM_SRC="${ROOT_DIR}/upstream/llvm-project/llvm"
BUILD_DIR="${BUILD_DIR:-${ROOT_DIR}/build/llvm-rustc}"
JOBS="${JOBS:-$(nproc)}"

if [[ -d /usr/lib/llvm-22/bin ]]; then
  export PATH="/usr/lib/llvm-22/bin:${PATH}"
fi

CC_RAW="${CC:-clang}"
CXX_RAW="${CXX:-clang++}"
CC_BIN="$(command -v "${CC_RAW}" 2>/dev/null || true)"
CXX_BIN="$(command -v "${CXX_RAW}" 2>/dev/null || true)"
if [[ -z "${CC_BIN}" || ! -x "${CC_BIN}" ]]; then
  echo "ERROR: clang not found (set CC or install LLVM 22)." >&2
  exit 1
fi
if [[ -z "${CXX_BIN}" || ! -x "${CXX_BIN}" ]]; then
  echo "ERROR: clang++ not found (set CXX or install LLVM 22)." >&2
  exit 1
fi

if [[ ! -f "${LLVM_SRC}/CMakeLists.txt" ]]; then
  echo "ERROR: ${LLVM_SRC}/CMakeLists.txt not found; run './scripts/sync-upstream.sh --confirm' first." >&2
  exit 1
fi

CMAKE_ARGS=(
  -S "${LLVM_SRC}"
  -B "${BUILD_DIR}"
)

if command -v ninja >/dev/null 2>&1; then
  CMAKE_ARGS+=(-G Ninja)
  echo "[build-llvm] Using Ninja generator"
else
  echo "[build-llvm] Ninja not found; using default CMake generator"
fi

LAUNCHER=""
if command -v sccache >/dev/null 2>&1; then
  LAUNCHER="sccache"
elif command -v ccache >/dev/null 2>&1; then
  LAUNCHER="ccache"
fi

if [[ -n "${LAUNCHER}" ]]; then
  CMAKE_ARGS+=(
    "-DCMAKE_C_COMPILER_LAUNCHER=${LAUNCHER}"
    "-DCMAKE_CXX_COMPILER_LAUNCHER=${LAUNCHER}"
  )
  echo "[build-llvm] Using compiler launcher: ${LAUNCHER}"
fi

CMAKE_ARGS+=(
  -DCMAKE_BUILD_TYPE=Release
  "-DCMAKE_C_COMPILER=${CC_BIN}"
  "-DCMAKE_CXX_COMPILER=${CXX_BIN}"
  -DLLVM_USE_LINKER=lld
  -DLLVM_PARALLEL_LINK_JOBS=1
  -DLLVM_ENABLE_ZSTD=OFF
  -DLLVM_ENABLE_LIBXML2=OFF
  -DLLVM_BUILD_UTILS=OFF
  -DLLVM_TARGETS_TO_BUILD=X86
  "-DLLVM_EXPERIMENTAL_TARGETS_TO_BUILD=TriCore;RH850"
  "-DLLVM_ENABLE_PROJECTS=clang;clang-tools-extra;lld"
  -DCLANG_TOOLS_EXTRA_INCLUDE_DOCS=OFF
  -DLLVM_INCLUDE_TESTS=OFF
  -DLLVM_INCLUDE_BENCHMARKS=OFF
  -DLLVM_INCLUDE_EXAMPLES=OFF
)

cmake "${CMAKE_ARGS[@]}"
cmake --build "${BUILD_DIR}" \
  --target llvm-libraries llvm-headers llvm-config opt llc llvm-mc llvm-objdump lld clang clangd clang-tidy libclang llvm-ar llvm-nm llvm-objcopy llvm-size llvm-profdata llvm-cov \
  -j"${JOBS}"

if [[ "${LAUNCHER}" == "sccache" ]]; then
  sccache --show-stats
fi

echo "[build-llvm] Built LLVM 22 toolchain in ${BUILD_DIR}. Next step: make build-rustc"
