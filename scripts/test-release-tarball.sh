#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/release-common.sh
source "${SCRIPT_DIR}/release-common.sh"

usage() {
  cat <<EOF
Usage: $0 [--link-name <name>] [--skip-target-builds] <release-tarball.tar.gz>

Clean-room smoke test for a self-contained RustAuto binary release tarball:
  1. Verifies the tarball SHA-256 digest file if <tarball>.sha256 exists.
  2. Extracts the archive into an isolated directory outside the source tree.
  3. Verifies required binaries (rustc, cargo, clang, clang++, lld) and all
     eight target sysroots (4 no_std with HAL/profiler libs + 4 std).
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

echo "[test-release-tarball] Checking extracted archive contents..."
verify_toolchain_layout "${PKG_DIR}/toolchain" "${PKG_DIR}/sysroot"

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

verify_toolchain_binaries "${INSTALL_PREFIX}/bin" "installed prefix"

build_cargo_example() {
  local example_name="$1"
  local target_subdir="$2"
  shift 2
  local tgt

  for tgt in "$@"; do
    echo "  [${example_name}] ${tgt}"
    (
      cd "${PKG_DIR}/examples/${example_name}"
      env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
        CARGO_TARGET_DIR="${TARGET_OUT}/${target_subdir}" \
        cargo "+${LINK_NAME}" build --offline --release --target "${tgt}"
    )
    test -s "${TARGET_OUT}/${target_subdir}/${tgt}/release/${example_name}"
  done
}

if (( SKIP_TARGET_BUILDS == 0 )); then
  echo "[test-release-tarball] Building bundled Cargo examples with cargo +${LINK_NAME} (no RUSTC override)..."
  TARGET_OUT="${CLEAN_ROOT}/cargo-target"

  build_cargo_example "cargo-nostd-demo" "nostd" "${NOSTD_TARGETS[@]}"
  build_cargo_example "cargo-std-demo" "std" "${STD_TARGETS[@]}"
  build_cargo_example "cargo-c-ffi-demo" "c-ffi" "${NOSTD_TARGETS[@]}"
fi

echo "[test-release-tarball] Clean-room binary tarball verification PASSED."
