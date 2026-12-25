#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX=""
PREFIX_SET=0
LINK_NAME=""

usage() {
  cat <<EOF
Usage: $0 [--prefix <dir>] [--link [toolchain-name]]

Options:
  --prefix <dir>           Destination directory for the RustAuto toolchain.
                           Defaults to ~/.local/rustauto when run from an
                           extracted release archive, or <repo>/build/toolchain
                           when run from a source checkout.
  --link [toolchain-name]  Link the installed toolchain with rustup
                           (default name: rustauto).
  -h, --help               Show this help message.
EOF
}

while (( $# > 0 )); do
  case "$1" in
    --prefix)
      if (( $# < 2 )); then
        echo "ERROR: --prefix requires a directory argument." >&2
        exit 1
      fi
      PREFIX="$2"
      PREFIX_SET=1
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
    -h|--help)
      usage
      exit 0
      ;;
    *)
      usage >&2
      exit 1
      ;;
  esac
done

PREBUILT_DIR="${ROOT_DIR}/toolchain"
MANIFEST_FILE="${ROOT_DIR}/MANIFEST.sha256"
ARCHIVE_MODE=0
if [[ -f "${MANIFEST_FILE}" || -x "${PREBUILT_DIR}/bin/rustc" ]]; then
  ARCHIVE_MODE=1
fi

if (( PREFIX_SET == 0 )); then
  if (( ARCHIVE_MODE == 1 )); then
    if [[ -n "${HOME:-}" ]]; then
      PREFIX="${HOME}/.local/rustauto"
    else
      PREFIX="${ROOT_DIR}/build/toolchain"
    fi
  else
    PREFIX="${ROOT_DIR}/build/toolchain"
  fi
fi

# Resolve PREFIX to an absolute path without requiring it to exist yet.
if [[ "${PREFIX}" != /* ]]; then
  PREFIX="$(pwd)/${PREFIX}"
fi
if command -v realpath >/dev/null 2>&1; then
  PREFIX="$(realpath -m "${PREFIX}")"
fi

resolve_real_cargo() {
  local candidate=""
  local resolved=""
  local rustup_cargo=""

  if [[ -n "${RUSTAUTO_CARGO_BIN:-}" && -x "${RUSTAUTO_CARGO_BIN}" ]]; then
    echo "${RUSTAUTO_CARGO_BIN}"
    return 0
  fi

  for candidate in \
    "${STAGE1}/bin/cargo" \
    "${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage0/bin/cargo"; do
    if [[ -x "${candidate}" ]]; then
      echo "${candidate}"
      return 0
    fi
  done

  if command -v rustup >/dev/null 2>&1; then
    if rustup_cargo="$(rustup which cargo 2>/dev/null)" && [[ -x "${rustup_cargo}" ]]; then
      echo "${rustup_cargo}"
      return 0
    fi
  fi

  if candidate="$(command -v cargo 2>/dev/null)" && [[ -x "${candidate}" ]]; then
    resolved="$(readlink -f "${candidate}" 2>/dev/null || echo "${candidate}")"
    if [[ "$(basename "${resolved}")" != "rustup" ]]; then
      echo "${resolved}"
      return 0
    fi
  fi

  return 1
}

install_from_archive() {
  if [[ ! -f "${MANIFEST_FILE}" ]]; then
    echo "ERROR: ${MANIFEST_FILE} not found; cannot verify release archive integrity." >&2
    echo "Target prefix '${PREFIX}' was not modified." >&2
    exit 1
  fi
  if ! command -v sha256sum >/dev/null 2>&1; then
    echo "ERROR: sha256sum not found on PATH; cannot verify ${MANIFEST_FILE}." >&2
    echo "Target prefix '${PREFIX}' was not modified." >&2
    exit 1
  fi

  echo "[install-toolchain] Verifying release archive checksums (${MANIFEST_FILE})..."
  if ! (cd "${ROOT_DIR}" && sha256sum -c --quiet MANIFEST.sha256); then
    echo "ERROR: Checksum verification failed against ${MANIFEST_FILE}." >&2
    echo "Re-download or re-extract the release archive and retry. Target prefix '${PREFIX}' was not modified." >&2
    exit 1
  fi

  if [[ ! -x "${PREBUILT_DIR}/bin/rustc" ]]; then
    echo "ERROR: prebuilt rustc not found at ${PREBUILT_DIR}/bin/rustc." >&2
    echo "This archive does not appear to contain the binary toolchain (use the full *-full.tar.gz release archive)." >&2
    exit 1
  fi
  if [[ ! -x "${PREBUILT_DIR}/bin/cargo" ]]; then
    echo "ERROR: prebuilt cargo not found at ${PREBUILT_DIR}/bin/cargo." >&2
    exit 1
  fi

  local resolved_src="${PREBUILT_DIR}"
  if command -v realpath >/dev/null 2>&1; then
    resolved_src="$(realpath -m "${PREBUILT_DIR}")"
  fi

  if [[ "${PREFIX}" == "${resolved_src}" ]]; then
    echo "[install-toolchain] Using prebuilt toolchain in place at ${PREFIX}"
  else
    mkdir -p "${PREFIX}"
    cp -a "${PREBUILT_DIR}/." "${PREFIX}/"
    echo "[install-toolchain] Installed self-contained toolchain to ${PREFIX}"
  fi
}

install_from_source_tree() {
  STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"
  HOST_BIN_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
  HOST_LIB_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/lib"

  if [[ ! -x "${STAGE1}/bin/rustc" ]]; then
    echo "ERROR: ${STAGE1}/bin/rustc not found; build stage1 rustc first, or run this installer from an extracted RustAuto binary release archive." >&2
    exit 1
  fi

  local cargo_src=""
  if ! cargo_src="$(resolve_real_cargo)"; then
    echo "ERROR: could not locate a compatible cargo binary to stage into ${PREFIX}/bin/cargo." >&2
    echo "Install rustup/cargo on the host or set RUSTAUTO_CARGO_BIN=/path/to/cargo." >&2
    exit 1
  fi

  TARGETS=(
    tricore-tc162-unknown-none-eabi
    tricore-tc18-unknown-none-eabi
    rh850-g3m-unknown-none-eabi
    rh850-g4mh-unknown-none-eabi
  )

  mkdir -p "${PREFIX}/bin" "${PREFIX}/lib" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
  cp -f "${STAGE1}/bin/rustc" "${PREFIX}/bin/rustc"
  cp -Lf "${cargo_src}" "${PREFIX}/bin/cargo"
  chmod +x "${PREFIX}/bin/cargo"
  cp -f "${STAGE1}"/lib/librustc_driver*.so "${PREFIX}/lib/"
  if compgen -G "${STAGE1}/lib/libLLVM*.so*" >/dev/null; then
    cp -f "${STAGE1}"/lib/libLLVM*.so* "${PREFIX}/lib/"
  fi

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
}

if (( ARCHIVE_MODE == 1 )); then
  install_from_archive
else
  install_from_source_tree
fi

if [[ -n "${LINK_NAME}" ]]; then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; cannot link '${LINK_NAME}'." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${PREFIX}"
  echo "[install-toolchain] Linked rustup toolchain '${LINK_NAME}' -> ${PREFIX}"
fi

if (( ARCHIVE_MODE == 1 )); then
  cat <<EOF

[install-toolchain] Setup instructions:
  Add binaries to PATH:
    export PATH="${PREFIX}/bin:\$PATH"
EOF
  if [[ -n "${LINK_NAME}" ]]; then
    cat <<EOF
  Build with Cargo via rustup:
    cargo +${LINK_NAME} build --offline --release --target tricore-tc162-unknown-none-eabi
EOF
  else
    cat <<EOF
  Link with rustup (optional):
    rustup toolchain link rustauto "${PREFIX}"
    cargo +rustauto build --offline --release --target tricore-tc162-unknown-none-eabi
EOF
  fi
fi
