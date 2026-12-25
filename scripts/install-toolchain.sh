#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX="${ROOT_DIR}/build/toolchain"
LINK_NAME=""

while (( $# > 0 )); do
  case "$1" in
    --prefix)
      PREFIX="$2"
      shift 2
      ;;
    --link)
      if (( $# >= 2 )) && [[ "$2" != --* ]]; then
        LINK_NAME="$2"
        shift 2
      else
        LINK_NAME="rustauto"
        shift 1
      fi
      ;;
    *)
      echo "Usage: $0 [--prefix <dir>] [--link [toolchain-name]]" >&2
      exit 1
      ;;
  esac
done

STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"
HOST_BIN_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
HOST_LIB_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/lib"

if [[ ! -x "${STAGE1}/bin/rustc" ]]; then
  echo "ERROR: ${STAGE1}/bin/rustc not found; build stage1 rustc first." >&2
  exit 1
fi

TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
)

mkdir -p "${PREFIX}/bin" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
cp -f "${STAGE1}/bin/rustc" "${PREFIX}/bin/rustc"
cp -f "${STAGE1}"/lib/librustc_driver*.so "${PREFIX}/lib/"

for tool in llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
  if [[ -x "${HOST_BIN_SRC}/${tool}" ]]; then
    cp -f "${HOST_BIN_SRC}/${tool}" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/${tool}"
  fi
done
if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
  cp -f "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
elif [[ -x "${HOST_BIN_SRC}/rust-lld" ]]; then
  cp -f "${HOST_BIN_SRC}/rust-lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
fi
if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/llvm-objdump" ]]; then
  cp -f "${ROOT_DIR}/build/llvm-rustc/bin/llvm-objdump" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-objdump"
fi
if [[ -d "${HOST_LIB_SRC}" ]]; then
  HOST_LIB_DST="${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/lib"
  mkdir -p "${HOST_LIB_DST}"
  rm -f "${HOST_LIB_DST}"/*.rlib "${HOST_LIB_DST}"/*.so "${HOST_LIB_DST}"/*.rmeta
  cp -a "${HOST_LIB_SRC}/." "${HOST_LIB_DST}/"
fi

for tool in llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size llvm-profdata llvm-cov; do
  if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" ]]; then
    cp -Lf "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" "${PREFIX}/bin/${tool}"
  fi
done
if [[ -x "${ROOT_DIR}/target/release/rustauto-stack-analyzer" ]]; then
  cp -f "${ROOT_DIR}/target/release/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
elif [[ -x "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" ]]; then
  cp -f "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
fi
if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
  cp -Lf "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${PREFIX}/bin/lld"
  ln -sf lld "${PREFIX}/bin/ld.lld"
fi
if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/clang" ]]; then
  cp -Lf "${ROOT_DIR}/build/llvm-rustc/bin/clang" "${PREFIX}/bin/clang-22"
  ln -sf clang-22 "${PREFIX}/bin/clang"
  ln -sf clang-22 "${PREFIX}/bin/clang++"
  if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/include" ]]; then
    rm -rf "${PREFIX}/lib/clang/22/include"
    mkdir -p "${PREFIX}/lib/clang/22"
    cp -a "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/include" "${PREFIX}/lib/clang/22/include"
  fi
  if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/lib" ]]; then
    rm -rf "${PREFIX}/lib/clang/22/lib"
    mkdir -p "${PREFIX}/lib/clang/22"
    cp -a "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/lib" "${PREFIX}/lib/clang/22/lib"
  fi
  if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes" ]]; then
    rm -rf "${PREFIX}/lib/clang-runtimes"
    mkdir -p "${PREFIX}/lib"
    cp -a "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes" "${PREFIX}/lib/clang-runtimes"
  fi
fi

LLVM_MC="${LLVM_MC:-${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc}"
if [[ ! -x "${LLVM_MC}" ]]; then
  echo "ERROR: ${LLVM_MC} not found; build LLVM (llvm-mc) first." >&2
  exit 1
fi

for tgt in "${TARGETS[@]}"; do
  src_dir="${ROOT_DIR}/build/sysroot/${tgt}"
  dst_dir="${PREFIX}/lib/rustlib/${tgt}/lib"
  mkdir -p "${dst_dir}"
  for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib; do
    if [[ ! -f "${src_dir}/${lib}" ]]; then
      echo "ERROR: missing ${src_dir}/${lib}; run 'make build-sysroot' first." >&2
      exit 1
    fi
    cp -f "${src_dir}/${lib}" "${dst_dir}/${lib}"
  done
  if [[ -f "${src_dir}/librustauto_atomic64.rlib" ]]; then
    cp -f "${src_dir}/librustauto_atomic64.rlib" "${dst_dir}/librustauto_atomic64.rlib"
  fi
  if [[ -f "${src_dir}/librustauto_rh850.rlib" ]]; then
    cp -f "${src_dir}/librustauto_rh850.rlib" "${dst_dir}/librustauto_rh850.rlib"
  fi
  if [[ -f "${src_dir}/librustauto_tricore.rlib" ]]; then
    cp -f "${src_dir}/librustauto_tricore.rlib" "${dst_dir}/librustauto_tricore.rlib"
  fi
  if [[ -f "${src_dir}/libprofiler_builtins.rlib" ]]; then
    cp -f "${src_dir}/libprofiler_builtins.rlib" "${dst_dir}/libprofiler_builtins.rlib"
  fi

  case "${tgt}" in
    tricore-tc162-unknown-none-eabi)
      mc_triple="tricore-unknown-none-eabi"
      mc_cpu="tc37x"
      start_src="${ROOT_DIR}/bsp/tricore-tc3xx/start_qemu.s"
      ld_src="${ROOT_DIR}/bsp/tricore-tc3xx/qemu-testboard.x"
      ;;
    tricore-tc18-unknown-none-eabi)
      mc_triple="tricore-unknown-none-eabi"
      mc_cpu="tc49x"
      start_src="${ROOT_DIR}/bsp/tricore-tc4xx/start.s"
      ld_src="${ROOT_DIR}/bsp/tricore-tc4xx/memory.x"
      ;;
    rh850-g3m-unknown-none-eabi)
      mc_triple="rh850-unknown-none-eabi"
      mc_cpu="rh850g3m"
      start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
      ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
      ;;
    rh850-g4mh-unknown-none-eabi)
      mc_triple="rh850-unknown-none-eabi"
      mc_cpu="rh850g4mh"
      start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
      ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
      ;;
    *)
      echo "ERROR: no BSP startup/linker mapping configured for ${tgt}" >&2
      exit 1
      ;;
  esac

  mkdir -p "${dst_dir}/self-contained"
  "${LLVM_MC}" -triple="${mc_triple}" -mcpu="${mc_cpu}" -filetype=obj "${start_src}" -o "${dst_dir}/start.o"
  cp -f "${dst_dir}/start.o" "${dst_dir}/self-contained/start.o"
  cp -f "${ld_src}" "${dst_dir}/default.ld"
  cp -f "${ld_src}" "${dst_dir}/self-contained/default.ld"
done

STD_TARGETS=(
  "tricore-tc162-unknown-rustauto-eabi:tricore/tc162"
  "tricore-tc18-unknown-rustauto-eabi:tricore/tc18"
  "rh850-g3m-unknown-rustauto-eabi:rh850/g3m"
  "rh850-g4mh-unknown-rustauto-eabi:rh850/g4mh"
)

for entry in "${STD_TARGETS[@]}"; do
  tgt="${entry%%:*}"
  rt_sub="${entry#*:}"
  src_dir="${STAGE1}/lib/rustlib/${tgt}/lib"
  rt_dir="${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes/${rt_sub}/lib"
  if [[ ! -d "${src_dir}" ]]; then
    continue
  fi
  dst_dir="${PREFIX}/lib/rustlib/${tgt}/lib"
  mkdir -p "${dst_dir}"
  rm -f "${dst_dir}"/*.rlib "${dst_dir}"/*.rmeta
  for f in "${src_dir}"/*.rlib "${src_dir}"/*.rmeta; do
    if [[ -f "${f}" ]]; then
      cp -f "${f}" "${dst_dir}/"
    fi
  done
  if [[ -d "${rt_dir}" ]]; then
    mkdir -p "${dst_dir}/self-contained"
    for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
      if [[ -f "${rt_dir}/${rt_f}" ]]; then
        cp -f "${rt_dir}/${rt_f}" "${dst_dir}/${rt_f}"
        cp -f "${rt_dir}/${rt_f}" "${dst_dir}/self-contained/${rt_f}"
      fi
    done
  fi
done

echo "[install-toolchain] Staged self-contained toolchain at ${PREFIX}"

if [[ -n "${LINK_NAME}" ]]; then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; cannot link '${LINK_NAME}'." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${PREFIX}"
  echo "[install-toolchain] Linked rustup toolchain '${LINK_NAME}' -> ${PREFIX}"
fi
