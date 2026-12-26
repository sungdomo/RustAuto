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
  3. Verifies required binaries (rustc, cargo, clang, clang++, clangd, lld,
     llvm-profdata, llvm-cov, rustauto-self-test, rustauto-stack-analyzer,
     rustauto-safety-check, cargo-rustauto-cov, rustauto-runner, clippy-driver,
     cargo-clippy, rustfmt, cargo-fmt, rust-analyzer-proc-macro-srv),
     helper scripts (lsl-to-ld.py, cargo-stack-check.sh,
     verify-tricore-flash-elf.py), rust-src, and all ten target sysroots
     (6 no_std with HAL/profiler libs + 4 std).
  4. Verifies that corrupting a file causes install-toolchain.sh to fail
     before creating or modifying the target prefix.
  5. Runs install-toolchain.sh --prefix <dir> --link <name>, verifies exit 0,
     checks installed safety CLIs, IDE tools, and helper scripts, and runs
     clean-room CLI smoke invocations and rustauto-self-test.
  6. Verifies 'cargo +<name> fmt --check', 'cargo +<name> clippy', and
     'cargo +<name> build --offline --release' on examples/cargo-nostd-demo,
     examples/cargo-std-demo, and examples/cargo-c-ffi-demo, and configures
     examples/cmake-cpp-demo with -DRUSTAUTO_ENABLE_STACK_CHECK=ON without
     setting RUSTC or RUSTAUTO_TOOLCHAIN_DIR overrides for Cargo
     (unless --skip-target-builds).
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
verify_helper_scripts "${PKG_DIR}/scripts" "extracted archive"
verify_helper_scripts "${PKG_DIR}/toolchain/scripts" "extracted toolchain"

for manifest_entry in \
  "./toolchain/bin/rustauto-self-test" \
  "./toolchain/bin/rustauto-safety-check" \
  "./toolchain/bin/rustauto-stack-analyzer" \
  "./toolchain/bin/cargo-rustauto-cov" \
  "./toolchain/bin/rustauto-runner" \
  "./toolchain/bin/llvm-profdata" \
  "./toolchain/bin/llvm-cov" \
  "./toolchain/bin/clangd" \
  "./toolchain/bin/clippy-driver" \
  "./toolchain/bin/cargo-clippy" \
  "./toolchain/bin/rustfmt" \
  "./toolchain/bin/cargo-fmt" \
  "./toolchain/libexec/rust-analyzer-proc-macro-srv" \
  "./scripts/lsl-to-ld.py" \
  "./scripts/cargo-stack-check.sh" \
  "./scripts/verify-tricore-flash-elf.py"; do
  if ! grep -Fq "  ${manifest_entry}" "${PKG_DIR}/MANIFEST.sha256"; then
    echo "ERROR: MANIFEST.sha256 missing expected entry '${manifest_entry}'." >&2
    exit 1
  fi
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

verify_toolchain_binaries "${INSTALL_PREFIX}/bin" "installed prefix"
verify_toolchain_ide_assets "${INSTALL_PREFIX}" "installed prefix"
verify_helper_scripts "${INSTALL_PREFIX}/scripts" "installed prefix"

echo "[test-release-tarball] Verifying staged IDE, lint, and formatting binaries..."
"${INSTALL_PREFIX}/bin/clangd" --version >/dev/null
"${INSTALL_PREFIX}/bin/rustfmt" --version >/dev/null
"${INSTALL_PREFIX}/bin/clippy-driver" --version >/dev/null
RUST_ANALYZER_INTERNALS_DO_NOT_USE=1 "${INSTALL_PREFIX}/libexec/rust-analyzer-proc-macro-srv" --version >/dev/null

echo "[test-release-tarball] Running clean-room CLI and helper script smoke checks..."
(
  cd "${CLEAN_ROOT}"
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --check-specs \
    --targets-dir "${PKG_DIR}/targets" \
    --patch "${PKG_DIR}/patches/rust-1.100-rustauto.patch" >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" --version >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-cov" --help >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-cov" --version >/dev/null
  "${INSTALL_PREFIX}/bin/llvm-profdata" --version >/dev/null
  "${INSTALL_PREFIX}/bin/llvm-cov" --version >/dev/null
  "${PKG_DIR}/scripts/lsl-to-ld.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/lsl-to-ld.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/verify-tricore-flash-elf.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/verify-tricore-flash-elf.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/cargo-stack-check.sh" --help >/dev/null
  "${INSTALL_PREFIX}/scripts/cargo-stack-check.sh" --help >/dev/null
)

echo "[test-release-tarball] Running rustauto-self-test against ${INSTALL_PREFIX}..."
"${INSTALL_PREFIX}/bin/rustauto-self-test" --prefix "${INSTALL_PREFIX}" --rustup-toolchain "${LINK_NAME}"

check_cargo_example_fmt() {
  local example_name="$1"
  echo "  [${example_name}] cargo +${LINK_NAME} fmt --check"
  (
    cd "${PKG_DIR}/examples/${example_name}"
    env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
      cargo "+${LINK_NAME}" fmt --check
  )
}

build_cargo_example() {
  local example_name="$1"
  local target_subdir="$2"
  shift 2
  local tgt

  check_cargo_example_fmt "${example_name}"

  for tgt in "$@"; do
    echo "  [${example_name}] clippy + build (${tgt})"
    (
      cd "${PKG_DIR}/examples/${example_name}"
      env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR \
        CARGO_TARGET_DIR="${TARGET_OUT}/${target_subdir}" \
        cargo "+${LINK_NAME}" clippy --offline --release --target "${tgt}" -- -D warnings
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

  echo "[test-release-tarball] Configuring examples/cmake-cpp-demo with -DRUSTAUTO_ENABLE_STACK_CHECK=ON..."
  CMAKE_DEMO_BUILD="${CLEAN_ROOT}/cmake-cpp-demo-build"
  (
    cd "${CLEAN_ROOT}"
    env -u RUSTAUTO_STACK_ANALYZER \
      cmake -S "${PKG_DIR}/examples/cmake-cpp-demo" -B "${CMAKE_DEMO_BUILD}" \
        -DCMAKE_TOOLCHAIN_FILE="${PKG_DIR}/cmake/tricore-rustauto.cmake" \
        -DRUSTAUTO_TOOLCHAIN_DIR="${INSTALL_PREFIX}" \
        -DRUSTAUTO_CPU=tc37x \
        -DRUSTAUTO_ENABLE_STACK_CHECK=ON \
        -DCMAKE_BUILD_TYPE=Release >/dev/null
  )
  if ! grep -qx "RUSTAUTO_STACK_ANALYZER:FILEPATH=${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" "${CMAKE_DEMO_BUILD}/CMakeCache.txt"; then
    echo "ERROR: CMake did not resolve RUSTAUTO_STACK_ANALYZER from installed prefix ${INSTALL_PREFIX}/bin/rustauto-stack-analyzer." >&2
    exit 1
  fi
fi

echo "[test-release-tarball] Clean-room binary tarball verification PASSED."
