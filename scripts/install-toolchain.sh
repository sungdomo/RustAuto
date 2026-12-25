#!/usr/bin/env bash
set -euo pipefail
shopt -s nullglob

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX="${ROOT_DIR}/build/toolchain"
LINK_NAME=""
NO_STD_ONLY=0

usage() {
  cat <<EOF
Usage: $0 [OPTIONS]

Stage a self-contained RustAuto toolchain from a source checkout build.

Options:
  --prefix <dir>          Target staging directory (default: build/toolchain)
  --link [toolchain-name] Link the staged toolchain with rustup (default name: rustauto)
  --no-std-only           Opt in to staging only no_std targets without std sysroots
  -h, --help              Show this help message and exit
EOF
}

while (( $# > 0 )); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --prefix)
      if (( $# < 2 )) || [[ -z "$2" ]] || [[ "$2" == --* ]]; then
        echo "ERROR: --prefix requires a directory path." >&2
        usage >&2
        exit 1
      fi
      PREFIX="$2"
      shift 2
      ;;
    --prefix=*)
      PREFIX="${1#*=}"
      if [[ -z "${PREFIX}" ]]; then
        echo "ERROR: --prefix requires a non-empty directory path." >&2
        usage >&2
        exit 1
      fi
      shift 1
      ;;
    --link)
      if (( $# >= 2 )) && [[ -n "$2" ]] && [[ "$2" != -* ]]; then
        LINK_NAME="$2"
        shift 2
      else
        LINK_NAME="rustauto"
        shift 1
      fi
      ;;
    --link=*)
      LINK_NAME="${1#*=}"
      if [[ -z "${LINK_NAME}" ]]; then
        echo "ERROR: --link= requires a non-empty toolchain name." >&2
        usage >&2
        exit 1
      fi
      shift 1
      ;;
    --no-std-only)
      NO_STD_ONLY=1
      shift 1
      ;;
    *)
      echo "ERROR: unknown option '$1'." >&2
      usage >&2
      exit 1
      ;;
  esac
done

STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"
HOST_BIN_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
HOST_LIB_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/lib"
LLVM_BIN="${ROOT_DIR}/build/llvm-rustc/bin"
LLVM_LIB="${ROOT_DIR}/build/llvm-rustc/lib"

TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
)

STD_TARGETS=(
  "tricore-tc162-unknown-rustauto-eabi:tricore/tc162"
  "tricore-tc18-unknown-rustauto-eabi:tricore/tc18"
  "rh850-g3m-unknown-rustauto-eabi:rh850/g3m"
  "rh850-g4mh-unknown-rustauto-eabi:rh850/g4mh"
)

MULTILIB_DIRS=(
  tricore/tc162
  tricore/tc18
  rh850/g3m
  rh850/g4mh
  rh850/g4mh-fxu
)

# --- Strict pre-flight validation ---
if [[ ! -x "${STAGE1}/bin/rustc" ]]; then
  echo "ERROR: ${STAGE1}/bin/rustc not found; build stage1 rustc first." >&2
  exit 1
fi

DRIVER_LIBS=("${STAGE1}"/lib/librustc_driver*.so)
if (( ${#DRIVER_LIBS[@]} == 0 )); then
  echo "ERROR: no librustc_driver*.so found in ${STAGE1}/lib; build stage1 rustc first." >&2
  exit 1
fi

if [[ ! -d "${HOST_LIB_SRC}" ]]; then
  echo "ERROR: missing host rustlib directory ${HOST_LIB_SRC}; build stage1 library/std and library/proc_macro first." >&2
  exit 1
fi

if [[ ! -x "${LLVM_BIN}/lld" && ! -x "${HOST_BIN_SRC}/rust-lld" ]]; then
  echo "ERROR: missing lld (${LLVM_BIN}/lld) and rust-lld (${HOST_BIN_SRC}/rust-lld); build LLVM/LLD first." >&2
  exit 1
fi

for req_tool in clang lld llvm-mc llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
  if [[ ! -x "${LLVM_BIN}/${req_tool}" ]]; then
    echo "ERROR: missing required LLVM/Clang binary ${LLVM_BIN}/${req_tool}; build LLVM with clang and lld first." >&2
    exit 1
  fi
done

if [[ ! -d "${LLVM_LIB}/clang/22/include" ]]; then
  echo "ERROR: missing Clang resource headers at ${LLVM_LIB}/clang/22/include; build Clang first." >&2
  exit 1
fi

if [[ ! -f "${LLVM_LIB}/clang-runtimes/multilib.yaml" ]]; then
  echo "ERROR: missing ${LLVM_LIB}/clang-runtimes/multilib.yaml; run 'make build-c-runtime' first." >&2
  exit 1
fi

for ml in "${MULTILIB_DIRS[@]}"; do
  ml_lib="${LLVM_LIB}/clang-runtimes/${ml}/lib"
  for rt_f in crt0.o libc.a libm.a libc++.a default.ld; do
    if [[ ! -f "${ml_lib}/${rt_f}" ]]; then
      echo "ERROR: missing ${ml_lib}/${rt_f}; run 'make build-c-runtime' first." >&2
      exit 1
    fi
  done
done

for tgt in "${TARGETS[@]}"; do
  src_dir="${ROOT_DIR}/build/sysroot/${tgt}"
  for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib; do
    if [[ ! -f "${src_dir}/${lib}" ]]; then
      echo "ERROR: missing ${src_dir}/${lib}; run 'make build-sysroot' first." >&2
      exit 1
    fi
  done
  if [[ ! -f "${src_dir}/librustauto_atomic64.rlib" ]]; then
    echo "ERROR: missing ${src_dir}/librustauto_atomic64.rlib; run 'make build-atomic64' first." >&2
    exit 1
  fi
  case "${tgt}" in
    tricore-*)
      if [[ ! -f "${src_dir}/librustauto_tricore.rlib" ]]; then
        echo "ERROR: missing ${src_dir}/librustauto_tricore.rlib; run 'make build-tricore-hal' first." >&2
        exit 1
      fi
      ;;
    rh850-*)
      if [[ ! -f "${src_dir}/librustauto_rh850.rlib" ]]; then
        echo "ERROR: missing ${src_dir}/librustauto_rh850.rlib; run 'make build-rh850-hal' first." >&2
        exit 1
      fi
      ;;
  esac
done

if (( NO_STD_ONLY == 0 )); then
  for entry in "${STD_TARGETS[@]}"; do
    tgt="${entry%%:*}"
    rt_sub="${entry#*:}"
    src_dir="${STAGE1}/lib/rustlib/${tgt}/lib"
    rt_dir="${LLVM_LIB}/clang-runtimes/${rt_sub}/lib"
    if [[ ! -d "${src_dir}" ]]; then
      echo "ERROR: missing std sysroot directory ${src_dir}; run 'make build-std-sysroot' first (or pass --no-std-only)." >&2
      exit 1
    fi
    std_rlibs=("${src_dir}"/libstd*.rlib)
    if (( ${#std_rlibs[@]} == 0 )); then
      echo "ERROR: missing libstd*.rlib in ${src_dir}; run 'make build-std-sysroot' first (or pass --no-std-only)." >&2
      exit 1
    fi
    for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
      if [[ ! -f "${rt_dir}/${rt_f}" ]]; then
        echo "ERROR: missing std runtime file ${rt_dir}/${rt_f}; run 'make build-c-runtime' first." >&2
        exit 1
      fi
    done
  done
fi

# --- Stage toolchain ---
mkdir -p "${PREFIX}/bin" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
cp -f "${STAGE1}/bin/rustc" "${PREFIX}/bin/rustc"
cp -f "${DRIVER_LIBS[@]}" "${PREFIX}/lib/"

for tool in llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
  if [[ -x "${HOST_BIN_SRC}/${tool}" ]]; then
    cp -f "${HOST_BIN_SRC}/${tool}" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/${tool}"
  fi
done
if [[ -x "${LLVM_BIN}/lld" ]]; then
  cp -f "${LLVM_BIN}/lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
else
  cp -f "${HOST_BIN_SRC}/rust-lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
fi
cp -f "${LLVM_BIN}/llvm-objdump" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-objdump"

HOST_LIB_DST="${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/lib"
mkdir -p "${HOST_LIB_DST}"
rm -f "${HOST_LIB_DST}"/*.rlib "${HOST_LIB_DST}"/*.so "${HOST_LIB_DST}"/*.rmeta
cp -a "${HOST_LIB_SRC}/." "${HOST_LIB_DST}/"

for tool in llvm-mc llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
  cp -Lf "${LLVM_BIN}/${tool}" "${PREFIX}/bin/${tool}"
done
for opt_tool in llvm-profdata llvm-cov; do
  if [[ -x "${LLVM_BIN}/${opt_tool}" ]]; then
    cp -Lf "${LLVM_BIN}/${opt_tool}" "${PREFIX}/bin/${opt_tool}"
  fi
done
if [[ -x "${ROOT_DIR}/target/release/rustauto-stack-analyzer" ]]; then
  cp -f "${ROOT_DIR}/target/release/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
elif [[ -x "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" ]]; then
  cp -f "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
fi

cp -Lf "${LLVM_BIN}/lld" "${PREFIX}/bin/lld"
ln -sf lld "${PREFIX}/bin/ld.lld"

cp -Lf "${LLVM_BIN}/clang" "${PREFIX}/bin/clang-22"
ln -sf clang-22 "${PREFIX}/bin/clang"
ln -sf clang-22 "${PREFIX}/bin/clang++"

rm -rf "${PREFIX}/lib/clang/22/include"
mkdir -p "${PREFIX}/lib/clang/22"
cp -a "${LLVM_LIB}/clang/22/include" "${PREFIX}/lib/clang/22/include"

if [[ -d "${LLVM_LIB}/clang/22/lib" ]]; then
  rm -rf "${PREFIX}/lib/clang/22/lib"
  cp -a "${LLVM_LIB}/clang/22/lib" "${PREFIX}/lib/clang/22/lib"
fi

rm -rf "${PREFIX}/lib/clang-runtimes"
mkdir -p "${PREFIX}/lib"
cp -a "${LLVM_LIB}/clang-runtimes" "${PREFIX}/lib/clang-runtimes"

for tgt in "${TARGETS[@]}"; do
  src_dir="${ROOT_DIR}/build/sysroot/${tgt}"
  dst_dir="${PREFIX}/lib/rustlib/${tgt}/lib"
  mkdir -p "${dst_dir}"
  for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib librustauto_atomic64.rlib; do
    cp -f "${src_dir}/${lib}" "${dst_dir}/${lib}"
  done
  case "${tgt}" in
    tricore-*)
      cp -f "${src_dir}/librustauto_tricore.rlib" "${dst_dir}/librustauto_tricore.rlib"
      ;;
    rh850-*)
      cp -f "${src_dir}/librustauto_rh850.rlib" "${dst_dir}/librustauto_rh850.rlib"
      ;;
  esac
done

if (( NO_STD_ONLY == 0 )); then
  for entry in "${STD_TARGETS[@]}"; do
    tgt="${entry%%:*}"
    rt_sub="${entry#*:}"
    src_dir="${STAGE1}/lib/rustlib/${tgt}/lib"
    rt_dir="${LLVM_LIB}/clang-runtimes/${rt_sub}/lib"
    dst_dir="${PREFIX}/lib/rustlib/${tgt}/lib"
    mkdir -p "${dst_dir}/self-contained"
    rm -f "${dst_dir}"/*.rlib "${dst_dir}"/*.rmeta
    for f in "${src_dir}"/*.rlib "${src_dir}"/*.rmeta; do
      cp -f "${f}" "${dst_dir}/"
    done
    for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
      cp -f "${rt_dir}/${rt_f}" "${dst_dir}/${rt_f}"
      cp -f "${rt_dir}/${rt_f}" "${dst_dir}/self-contained/${rt_f}"
    done
  done
fi

ABS_PREFIX="$(cd "${PREFIX}" && pwd)"
echo "[install-toolchain] Staged self-contained toolchain at ${ABS_PREFIX}"
if (( NO_STD_ONLY == 1 )); then
  echo "[install-toolchain] Mode: --no-std-only (4 no_std targets + 5 C/C++ multilibs; std sysroots omitted)"
else
  echo "[install-toolchain] Mode: full (4 no_std targets + 4 std targets + 5 C/C++ multilibs)"
fi

if [[ -n "${LINK_NAME}" ]]; then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; cannot link '${LINK_NAME}'." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${ABS_PREFIX}"
  echo "[install-toolchain] Linked rustup toolchain '${LINK_NAME}' -> ${ABS_PREFIX}"
fi
