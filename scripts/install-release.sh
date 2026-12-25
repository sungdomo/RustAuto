#!/usr/bin/env bash
set -euo pipefail
shopt -s nullglob

ARCHIVE_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC_TOOLCHAIN="${ARCHIVE_ROOT}/toolchain"
PREFIX=""
LINK_NAME="rustauto"
DO_LINK=1
NO_STD_ONLY=0

usage() {
  cat <<EOF
Usage: $0 [OPTIONS]

Install and register a prebuilt RustAuto toolchain from an extracted release archive.

Options:
  --prefix <dir>          Copy the toolchain into <dir> (default: use extracted toolchain/ in place)
  --link [toolchain-name] Register the installed toolchain with rustup (default name: rustauto)
  --no-link               Do not register the toolchain with rustup
  --no-std-only           Allow archives packaged without std (*-unknown-rustauto-eabi) sysroots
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
      DO_LINK=1
      if (( $# >= 2 )) && [[ -n "$2" ]] && [[ "$2" != -* ]]; then
        LINK_NAME="$2"
        shift 2
      else
        LINK_NAME="rustauto"
        shift 1
      fi
      ;;
    --link=*)
      DO_LINK=1
      LINK_NAME="${1#*=}"
      if [[ -z "${LINK_NAME}" ]]; then
        echo "ERROR: --link= requires a non-empty toolchain name." >&2
        usage >&2
        exit 1
      fi
      shift 1
      ;;
    --no-link)
      DO_LINK=0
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

TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
)

STD_TARGETS=(
  tricore-tc162-unknown-rustauto-eabi
  tricore-tc18-unknown-rustauto-eabi
  rh850-g3m-unknown-rustauto-eabi
  rh850-g4mh-unknown-rustauto-eabi
)

MULTILIB_DIRS=(
  tricore/tc162
  tricore/tc18
  rh850/g3m
  rh850/g4mh
  rh850/g4mh-fxu
)

# --- Validate extracted binary toolchain ---
if [[ ! -d "${SRC_TOOLCHAIN}" ]]; then
  echo "ERROR: extracted toolchain directory not found at ${SRC_TOOLCHAIN}." >&2
  echo "Ensure you are running this script from an extracted full RustAuto release archive." >&2
  exit 1
fi

for bin in rustc clang clang++ lld ld.lld llvm-mc llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
  if [[ ! -x "${SRC_TOOLCHAIN}/bin/${bin}" ]]; then
    echo "ERROR: missing required binary ${SRC_TOOLCHAIN}/bin/${bin}." >&2
    exit 1
  fi
done

DRIVER_LIBS=("${SRC_TOOLCHAIN}"/lib/librustc_driver*.so)
if (( ${#DRIVER_LIBS[@]} == 0 )); then
  echo "ERROR: missing librustc_driver*.so in ${SRC_TOOLCHAIN}/lib." >&2
  exit 1
fi

if [[ ! -x "${SRC_TOOLCHAIN}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld" ]]; then
  echo "ERROR: missing ${SRC_TOOLCHAIN}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld." >&2
  exit 1
fi

if [[ ! -d "${SRC_TOOLCHAIN}/lib/rustlib/x86_64-unknown-linux-gnu/lib" ]]; then
  echo "ERROR: missing host rustlib at ${SRC_TOOLCHAIN}/lib/rustlib/x86_64-unknown-linux-gnu/lib." >&2
  exit 1
fi

if [[ ! -d "${SRC_TOOLCHAIN}/lib/clang/22/include" ]]; then
  echo "ERROR: missing Clang resource headers at ${SRC_TOOLCHAIN}/lib/clang/22/include." >&2
  exit 1
fi

if [[ ! -f "${SRC_TOOLCHAIN}/lib/clang-runtimes/multilib.yaml" ]]; then
  echo "ERROR: missing ${SRC_TOOLCHAIN}/lib/clang-runtimes/multilib.yaml." >&2
  exit 1
fi

for ml in "${MULTILIB_DIRS[@]}"; do
  ml_lib="${SRC_TOOLCHAIN}/lib/clang-runtimes/${ml}/lib"
  for rt_f in crt0.o libc.a libm.a libc++.a default.ld; do
    if [[ ! -f "${ml_lib}/${rt_f}" ]]; then
      echo "ERROR: missing runtime library ${ml_lib}/${rt_f}." >&2
      exit 1
    fi
  done
done

for tgt in "${TARGETS[@]}"; do
  tlib="${SRC_TOOLCHAIN}/lib/rustlib/${tgt}/lib"
  for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib librustauto_atomic64.rlib; do
    if [[ ! -f "${tlib}/${lib}" ]]; then
      echo "ERROR: missing ${tlib}/${lib}." >&2
      exit 1
    fi
  done
  case "${tgt}" in
    tricore-*)
      if [[ ! -f "${tlib}/librustauto_tricore.rlib" ]]; then
        echo "ERROR: missing ${tlib}/librustauto_tricore.rlib." >&2
        exit 1
      fi
      ;;
    rh850-*)
      if [[ ! -f "${tlib}/librustauto_rh850.rlib" ]]; then
        echo "ERROR: missing ${tlib}/librustauto_rh850.rlib." >&2
        exit 1
      fi
      ;;
  esac
done

HAS_STD=1
for tgt in "${STD_TARGETS[@]}"; do
  tlib="${SRC_TOOLCHAIN}/lib/rustlib/${tgt}/lib"
  std_rlibs=("${tlib}"/libstd*.rlib)
  if (( ${#std_rlibs[@]} == 0 )); then
    if (( NO_STD_ONLY == 1 )); then
      HAS_STD=0
      break
    fi
    echo "ERROR: missing std sysroot libstd*.rlib in ${tlib} (pass --no-std-only for a no_std-only archive)." >&2
    exit 1
  fi
  for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
    if [[ ! -f "${tlib}/${rt_f}" || ! -f "${tlib}/self-contained/${rt_f}" ]]; then
      if (( NO_STD_ONLY == 1 )); then
        HAS_STD=0
        break 2
      fi
      echo "ERROR: missing std self-contained runtime file ${rt_f} for ${tgt}." >&2
      exit 1
    fi
  done
done

# --- Install (copy to --prefix if requested, else use extracted toolchain/ in place) ---
if [[ -n "${PREFIX}" ]]; then
  mkdir -p "${PREFIX}"
  ABS_SRC="$(cd "${SRC_TOOLCHAIN}" && pwd)"
  ABS_DST="$(cd "${PREFIX}" && pwd)"
  if [[ "${ABS_SRC}" != "${ABS_DST}" ]]; then
    cp -a "${ABS_SRC}/." "${ABS_DST}/"
  fi
  INSTALL_DIR="${ABS_DST}"
else
  INSTALL_DIR="$(cd "${SRC_TOOLCHAIN}" && pwd)"
fi

if (( DO_LINK == 1 )); then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; install rustup or pass --no-link." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${INSTALL_DIR}"
fi

echo "[install-release] RustAuto toolchain installed at: ${INSTALL_DIR}"
echo "[install-release] Verified binaries: rustc, clang/clang++, lld/ld.lld, llvm-mc, llvm-ar, llvm-nm, llvm-objcopy, llvm-objdump, llvm-size"
echo "[install-release] Verified no_std targets (${#TARGETS[@]}): ${TARGETS[*]}"
if (( HAS_STD == 1 )); then
  echo "[install-release] Verified std targets (${#STD_TARGETS[@]}): ${STD_TARGETS[*]}"
else
  echo "[install-release] Std targets: omitted (--no-std-only)"
fi
echo "[install-release] Verified C/C++ multilibs (${#MULTILIB_DIRS[@]}): ${MULTILIB_DIRS[*]}"
if (( DO_LINK == 1 )); then
  echo "[install-release] Linked rustup toolchain: '${LINK_NAME}' -> ${INSTALL_DIR}"
  echo "[install-release] Next steps: cargo +${LINK_NAME} build --offline --release --target tricore-tc162-unknown-none-eabi"
else
  echo "[install-release] Skipped rustup link (--no-link); set RUSTC=${INSTALL_DIR}/bin/rustc or RUSTAUTO_TOOLCHAIN_DIR=${INSTALL_DIR}"
fi
