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
  3. Verifies required binaries (rustc, cargo, clang, clang++, clangd,
     clang-tidy, lld, llvm-profdata, llvm-cov, rustauto-self-test,
     rustauto-up, rustauto-stack-analyzer, rustauto-safety-check, cargo-rustauto-cov,
     rustauto-runner, clippy-driver, cargo-clippy, rustfmt, cargo-fmt,
     rust-analyzer-proc-macro-srv), helper scripts (lsl-to-ld.py,
     rlink-to-ld.py, cargo-stack-check.sh, verify-tricore-flash-elf.py,
     clang-tidy-report.py, clippy-report.py, run-qkit.py,
     verify-traceability.py, test-fls-validation.py, test-core-alloc.py,
     audit-target-libs.py), staged validation sources, rust-src, and all ten
     target sysroots (6 no_std with HAL/profiler libs + 4 std).
  4. Verifies that corrupting a file causes install-toolchain.sh to fail
     before creating or modifying the target prefix.
  5. Verifies versioned install into isolated RUSTAUTO_HOME (toolchains/<ver>,
     BUILD_METADATA.txt, MANIFEST.sha256, current/previous pointers, --list,
     --verify), atomic re-install stale-artifact cleanup, side-by-side upgrade,
     --rollback, and --uninstall.
  6. Runs install-toolchain.sh --prefix <dir> --link <name>, verifies exit 0,
     checks installed safety CLIs, IDE tools, and helper scripts, and runs
     clean-room CLI smoke invocations and rustauto-self-test.
  7. Verifies plain 'cargo fmt --check', 'cargo clippy', and
     'cargo build --offline --release' (via rust-toolchain.toml with no
     +rustauto override) on examples/cargo-nostd-demo, examples/cargo-c-ffi-demo,
     examples/cargo-multicore-demo, and examples/cargo-std-demo, and configures
     examples/cmake-cpp-demo from the installed prefix with
     -DRUSTAUTO_ENABLE_STACK_CHECK=ON without setting RUSTC or
     RUSTAUTO_TOOLCHAIN_DIR overrides (unless --skip-target-builds).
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
export RUSTUP_HOME="${RUSTUP_HOME:-${CLEAN_ROOT}/rustup}"
LINKED_TOOLCHAIN=0
LINKED_VERSIONED_NAME=""
LINKED_UPGRADE_NAME=""
LINKED_DEFAULT_RUSTAUTO=0
cleanup() {
  if command -v rustup >/dev/null 2>&1; then
    if (( LINKED_TOOLCHAIN == 1 )); then
      rustup toolchain uninstall "${LINK_NAME}" >/dev/null 2>&1 || true
    fi
    if [[ -n "${LINKED_VERSIONED_NAME}" ]]; then
      rustup toolchain uninstall "${LINKED_VERSIONED_NAME}" >/dev/null 2>&1 || true
    fi
    if [[ -n "${LINKED_UPGRADE_NAME}" ]]; then
      rustup toolchain uninstall "${LINKED_UPGRADE_NAME}" >/dev/null 2>&1 || true
    fi
    if (( LINKED_DEFAULT_RUSTAUTO == 1 )); then
      rustup toolchain uninstall "rustauto" >/dev/null 2>&1 || true
    fi
  fi
  rm -rf "${CLEAN_ROOT}"
}
trap cleanup EXIT

echo "[test-release-tarball] Extracting ${TARBALL_ABS} into ${CLEAN_ROOT}..."
if [[ "${RUSTAUTO_USE_PIGZ:-0}" == "1" ]] && command -v pigz >/dev/null 2>&1; then
  tar -I pigz -xf "${TARBALL_ABS}" -C "${CLEAN_ROOT}"
else
  tar -xzf "${TARBALL_ABS}" -C "${CLEAN_ROOT}"
fi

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
  "./toolchain/BUILD_METADATA.txt" \
  "./SBOM.spdx.json" \
  "./toolchain/SBOM.spdx.json" \
  "./toolchain/bin/rustauto-self-test" \
  "./toolchain/bin/rustauto-up" \
  "./toolchain/bin/rustauto-safety-check" \
  "./toolchain/bin/rustauto-stack-analyzer" \
  "./toolchain/bin/cargo-rustauto-cov" \
  "./toolchain/bin/cargo-rustauto-new" \
  "./toolchain/bin/rustauto-runner" \
  "./toolchain/bin/rustauto-image" \
  "./toolchain/bin/rustauto-size" \
  "./toolchain/bin/rustauto-prof" \
  "./toolchain/bin/rustauto-a2l" \
  "./toolchain/bin/llvm-profdata" \
  "./toolchain/bin/llvm-cov" \
  "./toolchain/bin/clangd" \
  "./toolchain/bin/clang-tidy" \
  "./toolchain/bin/bindgen" \
  "./toolchain/bin/cbindgen" \
  "./toolchain/lib/libclang.so" \
  "./toolchain/bin/clippy-driver" \
  "./toolchain/bin/cargo-clippy" \
  "./toolchain/bin/rustfmt" \
  "./toolchain/bin/cargo-fmt" \
  "./toolchain/libexec/rust-analyzer-proc-macro-srv" \
  "./toolchain/bin/rust-gdb" \
  "./scripts/lsl-to-ld.py" \
  "./scripts/rlink-to-ld.py" \
  "./scripts/cargo-stack-check.sh" \
  "./scripts/verify-tricore-flash-elf.py" \
  "./scripts/clang-tidy-report.py" \
  "./scripts/clippy-report.py" \
  "./scripts/run-qkit.py" \
  "./bsp/common/lsl/arch_tricore.lsl" \
  "./bsp/common/lsl/tc27x.lsl" \
  "./bsp/common/lsl/tc3xx.lsl" \
  "./bsp/common/lsl/tc37x.lsl" \
  "./bsp/common/lsl/tc39x.lsl" \
  "./bsp/common/lsl/tc4dx.lsl" \
  "./toolchain/share/rustauto/bsp/common/lsl/tc3xx.lsl" \
  "./scripts/verify-traceability.py" \
  "./scripts/test-fls-validation.py" \
  "./scripts/test-core-alloc.py" \
  "./scripts/audit-target-libs.py" \
  "./toolchain/share/rustauto/validation/val_fls_suite.rs" \
  "./toolchain/share/rustauto/validation/val_fls_panic_abort.rs" \
  "./toolchain/share/rustauto/validation/val_fls_stack_canary.rs" \
  "./toolchain/share/rustauto/validation/val_compiler_builtins.rs" \
  "./toolchain/share/rustauto/validation/val_core_alloc_suite.rs" \
  "./toolchain/share/rustauto/validation/nostd_test_harness.rs"; do
  if ! grep -Fq "  ${manifest_entry}" "${PKG_DIR}/MANIFEST.sha256"; then
    echo "ERROR: MANIFEST.sha256 missing expected entry '${manifest_entry}'." >&2
    exit 1
  fi
done

echo "[test-release-tarball] Testing checksum failure rejection before modifying prefix..."
ORIG_TOP_META_HASH="$(sha256sum "${PKG_DIR}/BUILD_METADATA.txt" | awk '{print $1}')"
ORIG_TC_META_HASH="$(sha256sum "${PKG_DIR}/toolchain/BUILD_METADATA.txt" | awk '{print $1}')"

CORRUPT_DIR="${CLEAN_ROOT}/corrupt-pkg"
CORRUPT_PREFIX="${CLEAN_ROOT}/corrupt-prefix"
clone_archive_dir "${PKG_DIR}" "${CORRUPT_DIR}"
rm -f "${CORRUPT_DIR}/BUILD_METADATA.txt"
{ cat "${PKG_DIR}/BUILD_METADATA.txt"; printf '\ncorrupted-byte\n'; } > "${CORRUPT_DIR}/BUILD_METADATA.txt"
if (cd "${CLEAN_ROOT}" && bash "${CORRUPT_DIR}/scripts/install-toolchain.sh" --prefix "${CORRUPT_PREFIX}" >/dev/null 2>&1); then
  echo "ERROR: install-toolchain.sh unexpectedly succeeded on a corrupted top-level archive file!" >&2
  exit 1
fi
if [[ -e "${CORRUPT_PREFIX}" ]]; then
  echo "ERROR: install-toolchain.sh created/modified ${CORRUPT_PREFIX} despite top-level checksum failure!" >&2
  exit 1
fi

CORRUPT_TC_DIR="${CLEAN_ROOT}/corrupt-tc-pkg"
CORRUPT_TC_PARENT="${CLEAN_ROOT}/corrupt-tc-parent"
CORRUPT_TC_PREFIX="${CORRUPT_TC_PARENT}/prefix"
clone_archive_dir "${PKG_DIR}" "${CORRUPT_TC_DIR}"
rm -f "${CORRUPT_TC_DIR}/toolchain/BUILD_METADATA.txt"
{ cat "${PKG_DIR}/toolchain/BUILD_METADATA.txt"; printf '\ncorrupted-byte\n'; } > "${CORRUPT_TC_DIR}/toolchain/BUILD_METADATA.txt"
if (cd "${CLEAN_ROOT}" && bash "${CORRUPT_TC_DIR}/scripts/install-toolchain.sh" --prefix "${CORRUPT_TC_PREFIX}" >/dev/null 2>&1); then
  echo "ERROR: install-toolchain.sh unexpectedly succeeded on a corrupted ./toolchain/ file!" >&2
  exit 1
fi
if [[ -e "${CORRUPT_TC_PREFIX}" ]]; then
  echo "ERROR: install-toolchain.sh created/modified ${CORRUPT_TC_PREFIX} despite ./toolchain/ checksum failure!" >&2
  exit 1
fi
if compgen -G "${CORRUPT_TC_PARENT}/.rustauto-stage.*" >/dev/null; then
  echo "ERROR: install-toolchain.sh left staging directory behind in ${CORRUPT_TC_PARENT} after ./toolchain/ checksum failure!" >&2
  exit 1
fi

ARCHIVE_VERSION="$(sed -n 's/^Version:[[:space:]]*//p' "${PKG_DIR}/BUILD_METADATA.txt" | head -n 1 | tr -d '\r')"
if [[ -z "${ARCHIVE_VERSION}" ]]; then
  echo "ERROR: could not parse Version: from ${PKG_DIR}/BUILD_METADATA.txt." >&2
  exit 1
fi
if [[ ! -f "${PKG_DIR}/toolchain/BUILD_METADATA.txt" ]]; then
  echo "ERROR: staged ${PKG_DIR}/toolchain/BUILD_METADATA.txt is missing." >&2
  exit 1
fi

LIFECYCLE_HOME="${CLEAN_ROOT}/rustauto-home"
echo "[test-release-tarball] Testing versioned install, atomic swap, upgrade, rollback, and uninstall (version ${ARCHIVE_VERSION})..."
(cd "${CLEAN_ROOT}" && RUSTAUTO_STAGE_HARDLINK=1 RUSTAUTO_HOME="${LIFECYCLE_HOME}" bash "${PKG_DIR}/scripts/install-toolchain.sh" --link)
LINKED_VERSIONED_NAME="rustauto-${ARCHIVE_VERSION}"
LINKED_DEFAULT_RUSTAUTO=1

VER_DIR="${LIFECYCLE_HOME}/toolchains/${ARCHIVE_VERSION}"
PERSISTENT_UP="${LIFECYCLE_HOME}/bin/rustauto-up"
if [[ ! -f "${VER_DIR}/BUILD_METADATA.txt" || ! -f "${VER_DIR}/MANIFEST.sha256" ]]; then
  echo "ERROR: versioned install missing BUILD_METADATA.txt or MANIFEST.sha256 in ${VER_DIR}." >&2
  exit 1
fi
if [[ ! -x "${VER_DIR}/bin/rustauto-up" || ! -x "${PERSISTENT_UP}" ]]; then
  echo "ERROR: versioned install missing executable rustauto-up at ${VER_DIR}/bin/rustauto-up or ${PERSISTENT_UP}." >&2
  exit 1
fi
if [[ "$(readlink "${LIFECYCLE_HOME}/current")" != "toolchains/${ARCHIVE_VERSION}" ]]; then
  echo "ERROR: expected ${LIFECYCLE_HOME}/current -> toolchains/${ARCHIVE_VERSION}." >&2
  exit 1
fi
if ! rustup toolchain list | awk '{print $1}' | grep -Fxq "rustauto-${ARCHIVE_VERSION}"; then
  echo "ERROR: rustup missing versioned link 'rustauto-${ARCHIVE_VERSION}'." >&2
  exit 1
fi
if ! rustup toolchain list | awk '{print $1}' | grep -Fxq "rustauto"; then
  echo "ERROR: rustup missing default link 'rustauto'." >&2
  exit 1
fi

if ! RUSTAUTO_HOME="${LIFECYCLE_HOME}" bash "${PKG_DIR}/scripts/install-toolchain.sh" --list | grep -Fq "* ${ARCHIVE_VERSION} (active)"; then
  echo "ERROR: --list did not mark ${ARCHIVE_VERSION} as active." >&2
  exit 1
fi

# Verify atomic re-install removes stale shared libraries and rlibs.
mkdir -p "${VER_DIR}/lib" "${VER_DIR}/lib/rustlib/stale-test"
touch "${VER_DIR}/lib/librustc_driver-stale-test.so" "${VER_DIR}/lib/rustlib/stale-test/libstale.rlib"
(cd "${CLEAN_ROOT}" && RUSTAUTO_STAGE_HARDLINK=1 RUSTAUTO_HOME="${LIFECYCLE_HOME}" bash "${PKG_DIR}/scripts/install-toolchain.sh" --link >/dev/null)
if [[ -e "${VER_DIR}/lib/librustc_driver-stale-test.so" || -e "${VER_DIR}/lib/rustlib/stale-test/libstale.rlib" ]]; then
  echo "ERROR: atomic re-install left stale librustc_driver*.so or *.rlib files in ${VER_DIR}." >&2
  exit 1
fi

# Synthesize a second versioned archive to test side-by-side upgrade, rollback, and uninstall.
UPGRADE_VERSION="${ARCHIVE_VERSION}-upgrade"
UPGRADE_PKG_DIR="${CLEAN_ROOT}/upgrade-pkg"
clone_archive_dir "${PKG_DIR}" "${UPGRADE_PKG_DIR}"
for meta_rel in "BUILD_METADATA.txt" "toolchain/BUILD_METADATA.txt"; do
  rm -f "${UPGRADE_PKG_DIR}/${meta_rel}"
  sed "s|^Version: .*|Version: ${UPGRADE_VERSION}|" "${PKG_DIR}/${meta_rel}" > "${UPGRADE_PKG_DIR}/${meta_rel}"
done
patch_sha256_manifest "${UPGRADE_PKG_DIR}" "${UPGRADE_PKG_DIR}/MANIFEST.sha256" \
  "./BUILD_METADATA.txt" "./toolchain/BUILD_METADATA.txt"

if [[ "$(sha256sum "${PKG_DIR}/BUILD_METADATA.txt" | awk '{print $1}')" != "${ORIG_TOP_META_HASH}" ]] || \
   [[ "$(sha256sum "${PKG_DIR}/toolchain/BUILD_METADATA.txt" | awk '{print $1}')" != "${ORIG_TC_META_HASH}" ]]; then
  echo "ERROR: hardlink clone edits mutated ${PKG_DIR} metadata files!" >&2
  exit 1
fi

(cd "${CLEAN_ROOT}" && RUSTAUTO_STAGE_HARDLINK=1 RUSTAUTO_HOME="${LIFECYCLE_HOME}" bash "${UPGRADE_PKG_DIR}/scripts/install-toolchain.sh" --link >/dev/null)
LINKED_UPGRADE_NAME="rustauto-${UPGRADE_VERSION}"

UPGRADE_DIR="${LIFECYCLE_HOME}/toolchains/${UPGRADE_VERSION}"
if [[ ! -d "${VER_DIR}" || ! -d "${UPGRADE_DIR}" ]]; then
  echo "ERROR: side-by-side install did not preserve both ${ARCHIVE_VERSION} and ${UPGRADE_VERSION}." >&2
  exit 1
fi
if [[ "$(readlink "${LIFECYCLE_HOME}/current")" != "toolchains/${UPGRADE_VERSION}" ]]; then
  echo "ERROR: expected ${LIFECYCLE_HOME}/current -> toolchains/${UPGRADE_VERSION} after upgrade." >&2
  exit 1
fi
if [[ "$(tr -d '\r\n' < "${LIFECYCLE_HOME}/previous")" != "${ARCHIVE_VERSION}" ]]; then
  echo "ERROR: expected ${LIFECYCLE_HOME}/previous to record ${ARCHIVE_VERSION}." >&2
  exit 1
fi
if ! rustup toolchain list | awk '{print $1}' | grep -Fxq "rustauto-${UPGRADE_VERSION}"; then
  echo "ERROR: rustup missing upgraded versioned link 'rustauto-${UPGRADE_VERSION}'." >&2
  exit 1
fi
RUSTAUTO_HOME="${LIFECYCLE_HOME}" bash "${PKG_DIR}/scripts/install-toolchain.sh" --verify "${UPGRADE_VERSION}"

# Remove the extracted upgrade directory before running post-delete rustauto-up checks.
rm -rf "${UPGRADE_PKG_DIR}"

echo "[test-release-tarball] Testing post-delete rustauto-up lifecycle, manifest resolution, and offline archive round-trip..."
if ! RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up list | grep -Fq "* ${UPGRADE_VERSION} (active)"; then
  echo "ERROR: rustauto-up list did not mark ${UPGRADE_VERSION} as active." >&2
  exit 1
fi

# Verify project manifest resolution (rustauto.toml and rust-toolchain.toml fallback).
PROJ_TOML_DIR="${CLEAN_ROOT}/proj-rustauto-toml/nested/src"
mkdir -p "${PROJ_TOML_DIR}"
printf 'version = "%s"\n' "${ARCHIVE_VERSION}" > "${CLEAN_ROOT}/proj-rustauto-toml/rustauto.toml"
RESOLVED_RUSTC="$(cd "${PROJ_TOML_DIR}" && RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up which rustc)"
if [[ "${RESOLVED_RUSTC}" != "${VER_DIR}/bin/rustc" ]]; then
  echo "ERROR: rustauto-up which rustc resolved '${RESOLVED_RUSTC}', expected '${VER_DIR}/bin/rustc'." >&2
  exit 1
fi
(cd "${PROJ_TOML_DIR}" && RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up run rustc --version >/dev/null)

PROJ_RT_DIR="${CLEAN_ROOT}/proj-rust-toolchain/sub"
mkdir -p "${PROJ_RT_DIR}"
printf '[toolchain]\nchannel = "rustauto-%s"\n' "${UPGRADE_VERSION}" > "${CLEAN_ROOT}/proj-rust-toolchain/rust-toolchain.toml"
RESOLVED_RT_RUSTC="$(cd "${PROJ_RT_DIR}" && RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up which rustc)"
if [[ "${RESOLVED_RT_RUSTC}" != "${UPGRADE_DIR}/bin/rustc" ]]; then
  echo "ERROR: rustauto-up rust-toolchain.toml fallback resolved '${RESOLVED_RT_RUSTC}', expected '${UPGRADE_DIR}/bin/rustc'." >&2
  exit 1
fi

# Verify offline archive export + reinstall round-trip in an isolated RUSTAUTO_HOME.
OFFLINE_BUNDLE="${CLEAN_ROOT}/offline-export-${ARCHIVE_VERSION}.tar.gz"
ROUNDTRIP_HOME="${CLEAN_ROOT}/rustauto-roundtrip-home"
RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up archive "${ARCHIVE_VERSION}" --output "${OFFLINE_BUNDLE}"
RUSTAUTO_HOME="${ROUNDTRIP_HOME}" "${PERSISTENT_UP}" install "${OFFLINE_BUNDLE}"
if [[ ! -f "${ROUNDTRIP_HOME}/toolchains/${ARCHIVE_VERSION}/BUILD_METADATA.txt" || ! -f "${ROUNDTRIP_HOME}/toolchains/${ARCHIVE_VERSION}/SBOM.spdx.json" ]]; then
  echo "ERROR: offline archive round-trip did not preserve BUILD_METADATA.txt and SBOM.spdx.json." >&2
  exit 1
fi
if [[ ! -x "${ROUNDTRIP_HOME}/bin/rustauto-up" ]]; then
  echo "ERROR: offline archive round-trip did not install persistent ${ROUNDTRIP_HOME}/bin/rustauto-up." >&2
  exit 1
fi
RUSTAUTO_HOME="${ROUNDTRIP_HOME}" "${ROUNDTRIP_HOME}/bin/rustauto-up" verify

RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up rollback
if [[ "$(readlink "${LIFECYCLE_HOME}/current")" != "toolchains/${ARCHIVE_VERSION}" ]]; then
  echo "ERROR: rustauto-up rollback did not restore current symlink to toolchains/${ARCHIVE_VERSION}." >&2
  exit 1
fi

RUSTAUTO_HOME="${LIFECYCLE_HOME}" PATH="${LIFECYCLE_HOME}/bin:${PATH}" rustauto-up uninstall "${UPGRADE_VERSION}"
LINKED_UPGRADE_NAME=""
if [[ -e "${UPGRADE_DIR}" ]]; then
  echo "ERROR: rustauto-up uninstall did not remove ${UPGRADE_DIR}." >&2
  exit 1
fi
if rustup toolchain list | awk '{print $1}' | grep -Fxq "rustauto-${UPGRADE_VERSION}"; then
  echo "ERROR: rustauto-up uninstall did not remove rustup link 'rustauto-${UPGRADE_VERSION}'." >&2
  exit 1
fi
if [[ ! -x "${PERSISTENT_UP}" ]]; then
  echo "ERROR: rustauto-up uninstall unexpectedly removed persistent ${PERSISTENT_UP}." >&2
  exit 1
fi

INSTALL_PREFIX="${CLEAN_ROOT}/installed"
echo "[test-release-tarball] Running bundled installer with --prefix and --link ${LINK_NAME}..."
(cd "${CLEAN_ROOT}" && RUSTAUTO_STAGE_HARDLINK=1 bash "${PKG_DIR}/scripts/install-toolchain.sh" --prefix "${INSTALL_PREFIX}" --link "${LINK_NAME}")
LINKED_TOOLCHAIN=1
if [[ ! -f "${INSTALL_PREFIX}/BUILD_METADATA.txt" || ! -f "${INSTALL_PREFIX}/MANIFEST.sha256" ]]; then
  echo "ERROR: explicit --prefix install missing BUILD_METADATA.txt or MANIFEST.sha256." >&2
  exit 1
fi
bash "${PKG_DIR}/scripts/install-toolchain.sh" --verify --prefix "${INSTALL_PREFIX}"

verify_toolchain_binaries "${INSTALL_PREFIX}/bin" "installed prefix"
verify_toolchain_ide_assets "${INSTALL_PREFIX}" "installed prefix"
verify_share_assets "${INSTALL_PREFIX}" "installed prefix"
verify_helper_scripts "${INSTALL_PREFIX}/scripts" "installed prefix"
if [[ ! -f "${INSTALL_PREFIX}/SBOM.spdx.json" ]]; then
  echo "ERROR: installed prefix missing ${INSTALL_PREFIX}/SBOM.spdx.json." >&2
  exit 1
fi

echo "[test-release-tarball] Verifying staged IDE, lint, and formatting binaries..."
"${INSTALL_PREFIX}/bin/clangd" --version >/dev/null
"${INSTALL_PREFIX}/bin/clang-tidy" --version >/dev/null
"${INSTALL_PREFIX}/bin/rustfmt" --version >/dev/null
"${INSTALL_PREFIX}/bin/clippy-driver" --version >/dev/null
RUST_ANALYZER_INTERNALS_DO_NOT_USE=1 "${INSTALL_PREFIX}/libexec/rust-analyzer-proc-macro-srv" --version >/dev/null

echo "[test-release-tarball] Running clean-room CLI and helper script smoke checks..."
(
  cd "${CLEAN_ROOT}"
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-up" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-up" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-safety-check" --check-specs \
    --targets-dir "${PKG_DIR}/targets" \
    --patch "${PKG_DIR}/patches/rust-1.101-rustauto.patch" >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" --version >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-cov" --help >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-cov" --version >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-new" --help >/dev/null
  "${INSTALL_PREFIX}/bin/cargo-rustauto-new" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-image" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-image" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-size" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-size" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-prof" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-prof" --version >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-a2l" --help >/dev/null
  "${INSTALL_PREFIX}/bin/rustauto-a2l" --version >/dev/null
  "${INSTALL_PREFIX}/bin/llvm-profdata" --version >/dev/null
  "${INSTALL_PREFIX}/bin/llvm-cov" --version >/dev/null
  "${PKG_DIR}/scripts/lsl-to-ld.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/lsl-to-ld.py" --self-test >/dev/null
  LSL_SMOKE="${CLEAN_ROOT}/ads_tc3xx_smoke.lsl"
  cat > "${LSL_SMOKE}" <<'LSLEOF'
include "tc3xx.lsl";
entry "_start";
section_layout :vtc:linear {
    group .text (ordered, run_addr=mem:pflash0, align=4) { select ".text*"; }
    group .bss (ordered, run_addr=mem:dspr0, align=4) { select ".bss*"; }
}
LSLEOF
  LSL_SMOKE_LD="${CLEAN_ROOT}/ads_tc3xx_smoke.ld"
  "${INSTALL_PREFIX}/scripts/lsl-to-ld.py" "${LSL_SMOKE}" -o "${LSL_SMOKE_LD}"
  grep -Fq "PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x300000" "${LSL_SMOKE_LD}"
  grep -Fq "DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x3C000" "${LSL_SMOKE_LD}"
  if "${INSTALL_PREFIX}/scripts/lsl-to-ld.py" --no-builtin-lsl "${LSL_SMOKE}" -o "${LSL_SMOKE_LD}" >/dev/null 2>&1; then
    echo "ERROR: lsl-to-ld.py --no-builtin-lsl unexpectedly succeeded without -I." >&2
    exit 1
  fi
  "${PKG_DIR}/scripts/rlink-to-ld.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/rlink-to-ld.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/verify-tricore-flash-elf.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/verify-tricore-flash-elf.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/cargo-stack-check.sh" --help >/dev/null
  "${INSTALL_PREFIX}/scripts/cargo-stack-check.sh" --help >/dev/null
  "${PKG_DIR}/scripts/clang-tidy-report.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/clang-tidy-report.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/clippy-report.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/clippy-report.py" --self-test >/dev/null
  "${PKG_DIR}/scripts/run-qkit.py" --self-test >/dev/null
  "${INSTALL_PREFIX}/scripts/run-qkit.py" --self-test >/dev/null
)

echo "[test-release-tarball] Running rustauto-self-test against ${INSTALL_PREFIX}..."
"${INSTALL_PREFIX}/bin/rustauto-self-test" --prefix "${INSTALL_PREFIX}" --rustup-toolchain "${LINK_NAME}"

echo "[test-release-tarball] Verifying installed run-qkit.py --skip-compile fails closed with INCOMPLETE..."
TC162_SYSROOT_LIB="${INSTALL_PREFIX}/lib/rustlib/tricore-tc162-unknown-none-eabi/lib"
if [[ ! -f "${TC162_SYSROOT_LIB}/start.o" || ! -f "${TC162_SYSROOT_LIB}/default.ld" ]]; then
  echo "ERROR: installed prefix missing staged tricore-tc162 sysroot start.o or default.ld under ${TC162_SYSROOT_LIB}." >&2
  exit 1
fi
QKIT_PARTIAL_OUT="${CLEAN_ROOT}/qkit-partial"
if (cd "${CLEAN_ROOT}" && "${INSTALL_PREFIX}/scripts/run-qkit.py" \
  --prefix "${INSTALL_PREFIX}" \
  --out-dir "${QKIT_PARTIAL_OUT}" \
  --skip-compile >/dev/null 2>&1); then
  echo "ERROR: installed run-qkit.py --skip-compile unexpectedly exited 0." >&2
  exit 1
fi
python3 -c '
import json, pathlib, sys
doc = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
assert doc["verdict"] == "INCOMPLETE", doc["verdict"]
gates = {g["id"]: g for g in doc["gates"]}
assert gates["QKIT-SELF-TEST"]["status"] == "PASS", gates["QKIT-SELF-TEST"]
assert "status=None" not in gates["QKIT-SELF-TEST"]["detail"], gates["QKIT-SELF-TEST"]
assert "passed=True" in gates["QKIT-SELF-TEST"]["detail"], gates["QKIT-SELF-TEST"]
assert gates["QKIT-SAFETY-CHECK"]["status"] == "PASS", gates["QKIT-SAFETY-CHECK"]
assert gates["QKIT-REPRO-COMPILE"]["status"] == "SKIPPED", gates["QKIT-REPRO-COMPILE"]
' "${QKIT_PARTIAL_OUT}/TQR.json"

check_cargo_example_fmt() {
  local example_name="$1"
  if [[ ! -f "${PKG_DIR}/examples/${example_name}/rust-toolchain.toml" ]]; then
    echo "ERROR: ${PKG_DIR}/examples/${example_name}/rust-toolchain.toml is missing." >&2
    exit 1
  fi
  echo "  [${example_name}] cargo fmt --check (via rust-toolchain.toml)"
  (
    cd "${PKG_DIR}/examples/${example_name}"
    env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR -u RUSTUP_TOOLCHAIN \
      cargo fmt --check
  )
}

resolve_llvm_dwarfdump() {
  if [[ -n "${LLVM_DWARFDUMP:-}" ]]; then
    if [[ -x "${LLVM_DWARFDUMP}" ]] || command -v "${LLVM_DWARFDUMP}" >/dev/null 2>&1; then
      printf '%s\n' "${LLVM_DWARFDUMP}"
      return 0
    fi
    echo "ERROR: LLVM_DWARFDUMP='${LLVM_DWARFDUMP}' is not executable or on PATH." >&2
    return 1
  fi
  local candidate
  for candidate in \
    "${INSTALL_PREFIX}/bin/llvm-dwarfdump" \
    "llvm-dwarfdump-22" \
    "llvm-dwarfdump"; do
    if [[ -x "${candidate}" ]] || command -v "${candidate}" >/dev/null 2>&1; then
      printf '%s\n' "${candidate}"
      return 0
    fi
  done
  echo "ERROR: llvm-dwarfdump (or llvm-dwarfdump-22) not found on PATH; cannot verify ELF DWARF sections." >&2
  return 1
}

run_cargo_example_target() {
  local example_name="$1"
  local target_subdir="$2"
  local tgt="$3"
  local target_dir="${TARGET_OUT}/${target_subdir}/${tgt}"
  local elf="${target_dir}/${tgt}/release/${example_name}"

  (
    cd "${PKG_DIR}/examples/${example_name}"
    env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR -u RUSTUP_TOOLCHAIN \
      CARGO_TARGET_DIR="${target_dir}" \
      cargo clippy --offline --release --target "${tgt}" -- -D warnings
    env -u RUSTC -u RUSTAUTO_TOOLCHAIN_DIR -u RUSTUP_TOOLCHAIN \
      CARGO_TARGET_DIR="${target_dir}" \
      cargo build --offline --release --target "${tgt}"
  )
  test -s "${elf}"

  if [[ "${tgt}" == "tricore-tc18-unknown-none-eabi" || "${example_name}" == "cargo-multicore-demo" ]]; then
    local sections
    sections="$(readelf -S "${elf}")"
    if [[ "${tgt}" == "tricore-tc18-unknown-none-eabi" ]]; then
      if ! grep -q " 7000" <<< "${sections}" || grep -q " d000" <<< "${sections}"; then
        echo "ERROR: unexpected section address layout in ${elf} for ${tgt} (expected 0x7000* DSPR0, no 0xd000*)." >&2
        return 1
      fi
    fi
    if [[ "${example_name}" == "cargo-multicore-demo" ]]; then
      case "${tgt}" in
        tricore-*)
          if ! grep -q '\.dlmu_bss_tc0' <<< "${sections}"; then
            echo "ERROR: missing .dlmu_bss_tc0 section in ${elf} for ${tgt}." >&2
            return 1
          fi
          ;;
        rh850-*)
          if ! grep -q '\.shared_bss' <<< "${sections}"; then
            echo "ERROR: missing .shared_bss section in ${elf} for ${tgt}." >&2
            return 1
          fi
          ;;
      esac
    fi
  fi

  "${LLVM_DWARFDUMP_BIN}" --verify "${elf}"
}

if (( SKIP_TARGET_BUILDS == 0 )); then
  if ! command -v readelf >/dev/null 2>&1; then
    echo "ERROR: readelf not found on PATH; cannot verify ELF sections." >&2
    exit 1
  fi
  LLVM_DWARFDUMP_BIN="$(resolve_llvm_dwarfdump)"
  BUILD_PARALLEL_JOBS="$(resolve_parallel_jobs)"

  echo "[test-release-tarball] Building bundled Cargo examples with plain cargo (rust-toolchain.toml, ${BUILD_PARALLEL_JOBS} parallel jobs)..."
  TARGET_OUT="${CLEAN_ROOT}/cargo-target"
  BUILD_LOG_DIR="${CLEAN_ROOT}/cargo-build-logs"
  mkdir -p "${BUILD_LOG_DIR}"

  for demo in "${BUNDLED_NOSTD_CARGO_DEMOS[@]}" "${BUNDLED_STD_CARGO_DEMOS[@]}"; do
    check_cargo_example_fmt "${demo}"
  done

  CARGO_BUILD_SPECS=()
  for demo in "${BUNDLED_NOSTD_CARGO_DEMOS[@]}"; do
    for tgt in "${NOSTD_TARGETS[@]}"; do
      CARGO_BUILD_SPECS+=("${demo}:${demo}:${tgt}")
    done
  done
  for demo in "${BUNDLED_STD_CARGO_DEMOS[@]}"; do
    for tgt in "${STD_TARGETS[@]}"; do
      CARGO_BUILD_SPECS+=("${demo}:${demo}:${tgt}")
    done
  done

  for spec in "${CARGO_BUILD_SPECS[@]}"; do
    IFS=':' read -r example_name target_subdir tgt <<< "${spec}"
    while (( $(jobs -pr | wc -l) >= BUILD_PARALLEL_JOBS )); do
      wait -n 2>/dev/null || true
    done
    log_file="${BUILD_LOG_DIR}/${target_subdir}_${tgt}.log"
    (
      rc=0
      run_cargo_example_target "${example_name}" "${target_subdir}" "${tgt}" > "${log_file}" 2>&1 || rc=$?
      printf '%s\n' "${rc}" > "${log_file}.rc"
      exit "${rc}"
    ) &
  done
  wait || true

  build_failed=0
  for spec in "${CARGO_BUILD_SPECS[@]}"; do
    IFS=':' read -r example_name target_subdir tgt <<< "${spec}"
    log_file="${BUILD_LOG_DIR}/${target_subdir}_${tgt}.log"
    rc="$(cat "${log_file}.rc" 2>/dev/null || echo 1)"
    if (( rc == 0 )); then
      echo "  [${example_name}] clippy + build + ELF/DWARF verify PASSED (${tgt})"
    else
      echo "ERROR: [${example_name}] clippy/build/verify FAILED for ${tgt} (exit ${rc}):" >&2
      cat "${log_file}" >&2
      build_failed=1
    fi
  done
  if (( build_failed != 0 )); then
    echo "ERROR: one or more bundled Cargo example builds failed." >&2
    exit 1
  fi

  echo "[test-release-tarball] Configuring examples/cmake-cpp-demo from installed prefix with -DRUSTAUTO_ENABLE_STACK_CHECK=ON -DRUSTAUTO_ENABLE_RUST_STATICLIB=ON..."
  CMAKE_DEMO_BUILD="${CLEAN_ROOT}/cmake-cpp-demo-build"
  (
    cd "${CLEAN_ROOT}"
    env -u RUSTAUTO_TOOLCHAIN_DIR -u RUSTAUTO_STACK_ANALYZER -u RUSTAUTO_CBINDGEN \
      cmake -S "${PKG_DIR}/examples/cmake-cpp-demo" -B "${CMAKE_DEMO_BUILD}" \
        -DCMAKE_TOOLCHAIN_FILE="${INSTALL_PREFIX}/share/rustauto/cmake/tricore-rustauto.cmake" \
        -DRUSTAUTO_CPU=tc37x \
        -DRUSTAUTO_ENABLE_STACK_CHECK=ON \
        -DRUSTAUTO_ENABLE_RUST_STATICLIB=ON \
        -DCMAKE_BUILD_TYPE=Release >/dev/null
  )
  if ! grep -qx "RUSTAUTO_TOOLCHAIN_DIR:PATH=${INSTALL_PREFIX}" "${CMAKE_DEMO_BUILD}/CMakeCache.txt"; then
    echo "ERROR: CMake did not auto-discover RUSTAUTO_TOOLCHAIN_DIR from installed prefix ${INSTALL_PREFIX}." >&2
    exit 1
  fi
  if ! grep -qx "RUSTAUTO_STACK_ANALYZER:FILEPATH=${INSTALL_PREFIX}/bin/rustauto-stack-analyzer" "${CMAKE_DEMO_BUILD}/CMakeCache.txt"; then
    echo "ERROR: CMake did not resolve RUSTAUTO_STACK_ANALYZER from installed prefix ${INSTALL_PREFIX}/bin/rustauto-stack-analyzer." >&2
    exit 1
  fi
  if ! grep -qx "RUSTAUTO_CBINDGEN:FILEPATH=${INSTALL_PREFIX}/bin/cbindgen" "${CMAKE_DEMO_BUILD}/CMakeCache.txt"; then
    echo "ERROR: CMake did not resolve RUSTAUTO_CBINDGEN from installed prefix ${INSTALL_PREFIX}/bin/cbindgen." >&2
    exit 1
  fi

  echo "[test-release-tarball] Verifying installed run-qkit.py full qualification on RH850..."
  QKIT_RH850_OUT="${CLEAN_ROOT}/qkit-rh850"
  (
    cd "${CLEAN_ROOT}"
    "${INSTALL_PREFIX}/scripts/run-qkit.py" \
      --prefix "${INSTALL_PREFIX}" \
      --out-dir "${QKIT_RH850_OUT}" \
      --target rh850-g4mh-unknown-none-eabi >/dev/null
  )
  python3 -c '
import json, pathlib, sys
doc = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
assert doc["verdict"] == "PASS", doc["verdict"]
gates = {g["id"]: g for g in doc["gates"]}
assert gates["QKIT-SAFETY-CHECK"]["status"] == "PASS", gates["QKIT-SAFETY-CHECK"]
assert gates["QKIT-REPRO-COMPILE"]["status"] == "PASS", gates["QKIT-REPRO-COMPILE"]
' "${QKIT_RH850_OUT}/TQR.json"

  if command -v qemu-system-tricore >/dev/null 2>&1; then
    echo "[test-release-tarball] Verifying installed run-qkit.py --qemu-tricore reuses staged sysroot artifacts..."
    QKIT_QEMU_OUT="${CLEAN_ROOT}/qkit-qemu-tricore"
    (
      cd "${CLEAN_ROOT}"
      "${INSTALL_PREFIX}/scripts/run-qkit.py" \
        --prefix "${INSTALL_PREFIX}" \
        --out-dir "${QKIT_QEMU_OUT}" \
        --target tricore-tc162-unknown-none-eabi \
        --qemu-tricore >/dev/null
    )
    python3 -c '
import json, pathlib, sys
doc = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
assert doc["verdict"] == "PASS", doc["verdict"]
gates = {g["id"]: g for g in doc["gates"]}
assert gates["QKIT-QEMU-TRICORE"]["status"] == "PASS", gates["QKIT-QEMU-TRICORE"]
' "${QKIT_QEMU_OUT}/TQR.json"
  fi
fi

echo "[test-release-tarball] Clean-room binary tarball verification PASSED."
