#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<EOF
Usage: $0 [--link-name <name>] [--skip-target-builds] <release-tarball.tar.gz>

Clean-room smoke test for a self-contained RustAuto binary release tarball:
  1. Verifies the tarball SHA-256 digest file if <tarball>.sha256 exists.
  2. Extracts the archive into an isolated directory outside the source tree.
  3. Verifies required binaries (rustc, cargo, clang, clang++, lld) and all
     ten target sysroots (6 no_std with HAL/profiler libs + 4 std).
  4. Verifies that corrupting a file causes install-toolchain.sh to fail
     before creating or modifying the target prefix.
  5. Runs install-toolchain.sh --prefix <dir> --link <name> and verifies exit 0.
  6. Builds examples/cargo-nostd-demo, examples/cargo-std-demo, and
     examples/cargo-c-ffi-demo with 'cargo +<name> build --offline --release'
     without setting RUSTC or RUSTAUTO_TOOLCHAIN_DIR (unless --skip-target-builds).
EOF
}

LINK_NAME="rustauto"
SKIP_TARGET_BUILDS=0
TARBALL=""

while (( $# > 0 )); do
  case "$1" in
    --link-name)
      if (( $# < 2 )); then
        echo "ERROR: --link-name requires an argument." >&2
        exit 1
      fi
      LINK_NAME="$2"
      shift 2
      ;;
    --skip-target-builds)
      SKIP_TARGET_BUILDS=1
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
      TARBALL="$1"
      shift 1
      ;;
  esac
done

if [[ -z "${TARBALL}" ]]; then
  usage >&2
  exit 1
fi

if [[ ! -f "${TARBALL}" ]]; then
  echo "ERROR: tarball not found: ${TARBALL}" >&2
  exit 1
fi

TARBALL_ABS="$(realpath "${TARBALL}")"
SHA_FILE="${TARBALL_ABS}.sha256"

if [[ -f "${SHA_FILE}" ]]; then
  echo "[test-release-tarball] Verifying archive digest ${SHA_FILE}..."
  (cd "$(dirname "${TARBALL_ABS}")" && sha256sum -c "$(basename "${SHA_FILE}")")
fi

CLEAN_ROOT="$(mktemp -d /tmp/rustauto-cleanroom.XXXXXX)"
LINKED_TOOLCHAIN=0
cleanup() {
  if (( LINKED_TOOLCHAIN == 1 )) && command -v rustup >/dev/null 2>&1; then
    rustup toolchain uninstall "${LINK_NAME}" >/dev/null 2>&1 || true
  fi
  rm -rf "${CLEAN_ROOT}"
}
trap cleanup EXIT

echo "[test-release-tarball] Extracting ${TARBALL_ABS} into ${CLEAN_ROOT}..."
tar -xzf "${TARBALL_ABS}" -C "${CLEAN_ROOT}"

PKG_DIRS=("${CLEAN_ROOT}"/rustauto-*)
if (( ${#PKG_DIRS[@]} != 1 )) || [[ ! -d "${PKG_DIRS[0]}" ]]; then
  echo "ERROR: expected a single rustauto-* directory inside ${CLEAN_ROOT}." >&2
  exit 1
fi
PKG_DIR="${PKG_DIRS[0]}"

NOSTD_TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
  rh850-g3m-unknown-none-ccrh
  rh850-g4mh-unknown-none-ccrh
)

STD_TARGETS=(
  tricore-tc162-unknown-rustauto-eabi
  tricore-tc18-unknown-rustauto-eabi
  rh850-g3m-unknown-rustauto-eabi
  rh850-g4mh-unknown-rustauto-eabi
)

echo "[test-release-tarball] Checking extracted archive contents..."
for bin in rustc cargo clang clang++ lld; do
  if [[ ! -x "${PKG_DIR}/toolchain/bin/${bin}" ]]; then
    echo "ERROR: missing executable ${PKG_DIR}/toolchain/bin/${bin}" >&2
    exit 1
  fi
done

for tgt in "${NOSTD_TARGETS[@]}"; do
  for base in "${PKG_DIR}/sysroot/${tgt}" "${PKG_DIR}/toolchain/lib/rustlib/${tgt}/lib"; do
    for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib; do
      if [[ ! -f "${base}/${lib}" ]]; then
        echo "ERROR: missing ${base}/${lib}" >&2
        exit 1
      fi
    done
    case "${tgt}" in
      tricore-*)
        if [[ ! -f "${base}/librustauto_tricore.rlib" ]]; then
          echo "ERROR: missing ${base}/librustauto_tricore.rlib" >&2
          exit 1
        fi
        ;;
      rh850-*)
        if [[ ! -f "${base}/librustauto_rh850.rlib" ]]; then
          echo "ERROR: missing ${base}/librustauto_rh850.rlib" >&2
          exit 1
        fi
        ;;
    esac
  done
done

for tgt in "${STD_TARGETS[@]}"; do
  for base in "${PKG_DIR}/sysroot/${tgt}" "${PKG_DIR}/toolchain/lib/rustlib/${tgt}/lib"; do
    if ! compgen -G "${base}/libstd*.rlib" >/dev/null; then
      echo "ERROR: missing libstd*.rlib in ${base}" >&2
      exit 1
    fi
  done
done

echo "[test-release-tarball] Testing checksum failure rejection before modifying prefix..."
CORRUPT_DIR="${CLEAN_ROOT}/corrupt-pkg"
CORRUPT_PREFIX="${CLEAN_ROOT}/corrupt-prefix"
cp -a "${PKG_DIR}" "${CORRUPT_DIR}"
printf '\ncorrupted-byte\n' >> "${CORRUPT_DIR}/BUILD_METADATA.txt"
if (cd "${CLEAN_ROOT}" && bash "${CORRUPT_DIR}/scripts/install-toolchain.sh" --prefix "${CORRUPT_PREFIX}" >/dev/null 2>&1); then
  echo "ERROR: install-toolchain.sh unexpectedly succeeded on a corrupted archive!" >&2
  exit 1
fi
if [[ -e "${CORRUPT_PREFIX}" ]]; then
  echo "ERROR: install-toolchain.sh created/modified ${CORRUPT_PREFIX} despite checksum failure!" >&2
  exit 1
fi

INSTALL_PREFIX="${CLEAN_ROOT}/installed"
echo "[test-release-tarball] Running bundled installer with --link ${LINK_NAME}..."
(cd "${CLEAN_ROOT}" && bash "${PKG_DIR}/scripts/install-toolchain.sh" --prefix "${INSTALL_PREFIX}" --link "${LINK_NAME}")
LINKED_TOOLCHAIN=1

for bin in rustc cargo clang clang++ lld; do
  if [[ ! -x "${INSTALL_PREFIX}/bin/${bin}" ]]; then
    echo "ERROR: installed prefix missing executable ${INSTALL_PREFIX}/bin/${bin}" >&2
    exit 1
  fi
done

if (( SKIP_TARGET_BUILDS == 0 )); then
  echo "[test-release-tarball] Building bundled Cargo examples with cargo +${LINK_NAME} (no RUSTC override)..."
  TARGET_OUT="${CLEAN_ROOT}/cargo-target"

  for tgt in "${NOSTD_TARGETS[@]}"; do
    echo "  [cargo-nostd-demo] ${tgt}"
    (
      cd "${PKG_DIR}/examples/cargo-nostd-demo"
      env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
        CARGO_TARGET_DIR="${TARGET_OUT}/nostd" \
        cargo "+${LINK_NAME}" build --offline --release --target "${tgt}"
    )
    test -s "${TARGET_OUT}/nostd/${tgt}/release/cargo-nostd-demo"
  done

  for tgt in "${STD_TARGETS[@]}"; do
    echo "  [cargo-std-demo] ${tgt}"
    (
      cd "${PKG_DIR}/examples/cargo-std-demo"
      env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
        CARGO_TARGET_DIR="${TARGET_OUT}/std" \
        cargo "+${LINK_NAME}" build --offline --release --target "${tgt}"
    )
    test -s "${TARGET_OUT}/std/${tgt}/release/cargo-std-demo"
  done

  for tgt in "${NOSTD_TARGETS[@]}"; do
    echo "  [cargo-c-ffi-demo] ${tgt}"
    (
      cd "${PKG_DIR}/examples/cargo-c-ffi-demo"
      env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
        CARGO_TARGET_DIR="${TARGET_OUT}/c-ffi" \
        cargo "+${LINK_NAME}" build --offline --release --target "${tgt}"
    )
    test -s "${TARGET_OUT}/c-ffi/${tgt}/release/cargo-c-ffi-demo"
  done
fi

echo "[test-release-tarball] Clean-room binary tarball verification PASSED."
