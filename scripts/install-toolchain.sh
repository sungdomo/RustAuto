#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX=""
PREFIX_SET=0
LINK_SET=0
LINK_NAME=""
VERSION=""
VERSION_SET=0
ACTION="install"
ACTION_SET=0
ACTION_ARG=""
STAGE_DIR=""
TOP_MANIFEST_TMP=""
TC_MANIFEST_TMP=""

BINDGEN_CLI_VERSION="0.72.1"
CBINDGEN_VERSION="0.29.2"

RUSTAUTO_CLI_BINS=(
  rustauto-self-test
  rustauto-up
  rustauto-safety-check
  rustauto-stack-analyzer
  cargo-rustauto-cov
  cargo-rustauto-new
  rustauto-runner
  rustauto-image
  rustauto-size
  rustauto-prof
  rustauto-a2l
)

REQUIRED_TOOLCHAIN_BINS=(
  rustc
  cargo
  llvm-profdata
  llvm-cov
  "${RUSTAUTO_CLI_BINS[@]}"
  clangd
  clang-tidy
  bindgen
  cbindgen
  clippy-driver
  cargo-clippy
  rustfmt
  cargo-fmt
  rust-analyzer-proc-macro-srv
  rust-gdb
)

REQUIRED_TOOLCHAIN_LIBS=(
  libclang.so
)

HELPER_SCRIPTS=(
  lsl-to-ld.py
  rlink-to-ld.py
  cargo-stack-check.sh
  verify-tricore-flash-elf.py
  clang-tidy-report.py
  clippy-report.py
  run-qkit.py
  verify-traceability.py
  test-fls-validation.py
  test-core-alloc.py
  audit-target-libs.py
)

HELPER_MODULES=(
  cli_util.py
  qemu_util.py
  elf32_util.py
  rustauto_tools/__init__.py
  rustauto_tools/compliance.py
)

SHARE_ASSET_DIRS=(
  bsp
  cmake
  qualification
)

VALIDATION_SOURCE_FILES=(
  val_fls_suite.rs
  val_fls_panic_abort.rs
  val_fls_stack_canary.rs
  val_compiler_builtins.rs
  val_core_alloc_suite.rs
  nostd_test_harness.rs
)

COMPANION_CRATES=(
  rustauto-cc
  rustauto-bmhd
  rustauto-profile
  rustauto-tricore
  rustauto-rh850
)

OPTIONAL_SYSROOT_RLIBS=(
  librustauto_atomic64.rlib
  librustauto_rh850.rlib
  librustauto_tricore.rlib
  libprofiler_builtins.rlib
)

usage() {
  cat <<EOF
Usage: $0 [options]

Install options:
  --prefix <dir>           Destination directory for the RustAuto toolchain.
                           Defaults to ~/.local/rustauto/toolchains/<version>
                           when run from an extracted release archive (or
                           ~/.local/rustauto if no version metadata is present),
                           or <repo>/build/toolchain when run from a source checkout.
  --version <ver>          Override the toolchain version (default: read from
                           BUILD_METADATA.txt 'Version:' field).
  --link [toolchain-name]  Link the installed toolchain with rustup.
                           For versioned archive installs without a custom name
                           (or with 'rustauto'), links both 'rustauto-<version>'
                           and updates the default 'rustauto' link to the active
                           version. With an explicit custom name or --prefix,
                           links '<toolchain-name>' directly (default: rustauto).

Lifecycle management options (operate on \${RUSTAUTO_HOME:-~/.local/rustauto}):
  --list                   List installed RustAuto versions and active marker.
  --activate <version>     Atomically switch the active 'current' symlink (and
                           default 'rustauto' rustup link, if present) to <version>.
  --rollback               Restore the previously active RustAuto version.
  --verify [version]       Verify MANIFEST.sha256 for <version>, --prefix <dir>,
                           or the currently active toolchain.
  --uninstall <version>    Remove <version> and unlink its rustup entry.
  -h, --help               Show this help message.
EOF
}

set_action() {
  local new_action="$1"
  if (( ACTION_SET == 1 )); then
    echo "ERROR: cannot combine --${ACTION} with --${new_action}." >&2
    exit 1
  fi
  ACTION="${new_action}"
  ACTION_SET=1
}

validate_version() {
  local ver="$1"
  if [[ -z "${ver}" || ! "${ver}" =~ ^[A-Za-z0-9][A-Za-z0-9._+-]*$ || "${ver}" == *".."* ]]; then
    echo "ERROR: invalid RustAuto version '${ver}'." >&2
    exit 1
  fi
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
    --version)
      if (( $# < 2 )); then
        echo "ERROR: --version requires a version argument." >&2
        exit 1
      fi
      validate_version "$2"
      VERSION="$2"
      VERSION_SET=1
      shift 2
      ;;
    --link)
      LINK_SET=1
      if (( $# >= 2 )) && [[ "$2" != --* ]]; then
        LINK_NAME="$2"
        shift 2
      else
        LINK_NAME="rustauto"
        shift 1
      fi
      ;;
    --list)
      set_action "list"
      shift 1
      ;;
    --activate)
      if (( $# < 2 )); then
        echo "ERROR: --activate requires a version argument." >&2
        exit 1
      fi
      set_action "activate"
      validate_version "$2"
      ACTION_ARG="$2"
      shift 2
      ;;
    --rollback)
      set_action "rollback"
      shift 1
      ;;
    --verify)
      set_action "verify"
      if (( $# >= 2 )) && [[ "$2" != -* ]]; then
        validate_version "$2"
        ACTION_ARG="$2"
        shift 2
      else
        shift 1
      fi
      ;;
    --uninstall)
      if (( $# < 2 )); then
        echo "ERROR: --uninstall requires a version argument." >&2
        exit 1
      fi
      set_action "uninstall"
      validate_version "$2"
      ACTION_ARG="$2"
      shift 2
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

resolve_abs_path() {
  local p="$1"
  if [[ "${p}" != /* ]]; then
    p="$(pwd)/${p}"
  fi
  if command -v realpath >/dev/null 2>&1; then
    realpath -m "${p}"
  else
    printf '%s\n' "${p}"
  fi
}

resolve_parallel_jobs() {
  local jobs="${RUSTAUTO_JOBS:-}"
  if [[ -z "${jobs}" ]]; then
    if command -v nproc >/dev/null 2>&1; then
      jobs="$(nproc 2>/dev/null || echo 1)"
    else
      jobs=1
    fi
  fi
  if [[ ! "${jobs}" =~ ^[1-9][0-9]*$ ]]; then
    echo "ERROR: invalid parallel job count '${jobs}' (expected positive integer)." >&2
    return 1
  fi
  printf '%s\n' "${jobs}"
}

verify_sha256_manifest_parallel() {
  local base_dir="$1"
  local manifest_path="$2"

  if [[ ! -f "${manifest_path}" || ! -s "${manifest_path}" ]]; then
    echo "ERROR: manifest file missing or empty: ${manifest_path}." >&2
    return 1
  fi

  local manifest_abs
  manifest_abs="$(resolve_abs_path "${manifest_path}")"

  local jobs
  jobs="$(resolve_parallel_jobs)" || return 1

  local total_lines
  total_lines="$(wc -l < "${manifest_abs}")"
  if (( jobs <= 1 || total_lines <= 1 )); then
    (cd "${base_dir}" && sha256sum -c --quiet "${manifest_abs}")
    return $?
  fi

  local workers="${jobs}"
  if (( workers > total_lines )); then
    workers="${total_lines}"
  fi

  local split_dir
  split_dir="$(mktemp -d)"
  trap 'rm -rf "${split_dir}"' RETURN
  if ! split -n "r/${workers}" "${manifest_abs}" "${split_dir}/chunk_"; then
    return 1
  fi

  local pids=()
  local chunk
  for chunk in "${split_dir}"/chunk_*; do
    if [[ ! -s "${chunk}" ]]; then
      continue
    fi
    (cd "${base_dir}" && sha256sum -c --quiet "${chunk}") &
    pids+=("$!")
  done

  local rc=0
  local pid
  for pid in "${pids[@]}"; do
    if ! wait "${pid}"; then
      rc=1
    fi
  done

  rm -rf "${split_dir}"
  trap - RETURN
  return "${rc}"
}

read_metadata_version() {
  local meta_file="$1"
  if [[ ! -f "${meta_file}" ]]; then
    return 1
  fi
  local raw=""
  raw="$(sed -n 's/^Version:[[:space:]]*//p' "${meta_file}" | head -n 1 | tr -d '\r')"
  raw="${raw#"${raw%%[![:space:]]*}"}"
  raw="${raw%"${raw##*[![:space:]]}"}"
  if [[ -z "${raw}" ]]; then
    return 1
  fi
  printf '%s\n' "${raw}"
}

if [[ -n "${RUSTAUTO_HOME:-}" ]]; then
  INSTALL_ROOT="$(resolve_abs_path "${RUSTAUTO_HOME}")"
elif [[ -n "${HOME:-}" ]]; then
  INSTALL_ROOT="$(resolve_abs_path "${HOME}/.local/rustauto")"
else
  INSTALL_ROOT="$(resolve_abs_path "${ROOT_DIR}/build/rustauto")"
fi
TOOLCHAINS_DIR="${INSTALL_ROOT}/toolchains"
CURRENT_LINK="${INSTALL_ROOT}/current"
PREVIOUS_FILE="${INSTALL_ROOT}/previous"

PREBUILT_DIR="${ROOT_DIR}/toolchain"
MANIFEST_FILE="${ROOT_DIR}/MANIFEST.sha256"
BUILD_METADATA_FILE="${ROOT_DIR}/BUILD_METADATA.txt"
ARCHIVE_MODE=0
if [[ -f "${MANIFEST_FILE}" || -x "${PREBUILT_DIR}/bin/rustc" ]]; then
  ARCHIVE_MODE=1
fi

if (( VERSION_SET == 0 && ARCHIVE_MODE == 1 )); then
  if detected_ver="$(read_metadata_version "${BUILD_METADATA_FILE}")"; then
    validate_version "${detected_ver}"
    VERSION="${detected_ver}"
  elif detected_ver="$(read_metadata_version "${PREBUILT_DIR}/BUILD_METADATA.txt")"; then
    validate_version "${detected_ver}"
    VERSION="${detected_ver}"
  fi
fi

MANAGED_VERSIONED_INSTALL=0
if (( PREFIX_SET == 0 )); then
  if (( ARCHIVE_MODE == 1 )); then
    if [[ -n "${VERSION}" ]]; then
      PREFIX="${TOOLCHAINS_DIR}/${VERSION}"
      MANAGED_VERSIONED_INSTALL=1
    elif [[ -n "${HOME:-}" || -n "${RUSTAUTO_HOME:-}" ]]; then
      PREFIX="${INSTALL_ROOT}"
    else
      PREFIX="${ROOT_DIR}/build/toolchain"
    fi
  else
    PREFIX="${ROOT_DIR}/build/toolchain"
  fi
fi

PREFIX="$(resolve_abs_path "${PREFIX}")"

cleanup_stage() {
  if [[ -n "${STAGE_DIR}" && -d "${STAGE_DIR}" ]]; then
    rm -rf "${STAGE_DIR}"
  fi
  if [[ -n "${TOP_MANIFEST_TMP}" && -f "${TOP_MANIFEST_TMP}" ]]; then
    rm -f "${TOP_MANIFEST_TMP}"
  fi
  if [[ -n "${TC_MANIFEST_TMP}" && -f "${TC_MANIFEST_TMP}" ]]; then
    rm -f "${TC_MANIFEST_TMP}"
  fi
}
trap cleanup_stage EXIT

atomic_symlink() {
  local target="$1"
  local link_path="$2"
  local parent_dir
  local link_base
  local tmp_link
  parent_dir="$(dirname "${link_path}")"
  link_base="$(basename "${link_path}")"
  mkdir -p "${parent_dir}"
  tmp_link="${parent_dir}/.${link_base}.tmp.$$"
  rm -f "${tmp_link}"
  ln -s "${target}" "${tmp_link}"
  mv -Tf "${tmp_link}" "${link_path}"
}

get_active_version() {
  if [[ -L "${CURRENT_LINK}" ]]; then
    local target
    target="$(readlink "${CURRENT_LINK}")"
    if [[ -n "${target}" ]]; then
      basename "${target}"
      return 0
    fi
  fi
  return 1
}

write_previous_version() {
  local ver="$1"
  mkdir -p "${INSTALL_ROOT}"
  local tmp_prev="${INSTALL_ROOT}/.previous.tmp.$$"
  printf '%s\n' "${ver}" > "${tmp_prev}"
  mv -f "${tmp_prev}" "${PREVIOUS_FILE}"
}

rustup_has_toolchain() {
  local name="$1"
  command -v rustup >/dev/null 2>&1 || return 1
  rustup toolchain list 2>/dev/null | awk '{print $1}' | grep -Fxq "${name}"
}

link_versioned_rustup() {
  local ver="$1"
  local target_dir="$2"
  local explicit_link="$3"
  local link_name="$4"

  if (( explicit_link == 1 )); then
    if ! command -v rustup >/dev/null 2>&1; then
      echo "ERROR: rustup not found on PATH; cannot link '${link_name}'." >&2
      exit 1
    fi
    if [[ -n "${ver}" && "${link_name}" == "rustauto" ]]; then
      rustup toolchain link "rustauto-${ver}" "${target_dir}"
      echo "[install-toolchain] Linked rustup toolchain 'rustauto-${ver}' -> ${target_dir}"
      rustup toolchain link "rustauto" "${target_dir}"
      echo "[install-toolchain] Linked rustup toolchain 'rustauto' -> ${target_dir}"
    else
      rustup toolchain link "${link_name}" "${target_dir}"
      echo "[install-toolchain] Linked rustup toolchain '${link_name}' -> ${target_dir}"
    fi
  elif rustup_has_toolchain "rustauto"; then
    rustup toolchain link "rustauto" "${target_dir}"
    echo "[install-toolchain] Updated rustup toolchain 'rustauto' -> ${target_dir}"
  fi
}

activate_version() {
  local ver="$1"
  local target_dir="${TOOLCHAINS_DIR}/${ver}"
  if [[ ! -d "${target_dir}" ]]; then
    echo "ERROR: RustAuto version '${ver}' is not installed at ${target_dir}." >&2
    exit 1
  fi

  local old_ver=""
  if old_ver="$(get_active_version)"; then
    if [[ "${old_ver}" != "${ver}" ]]; then
      write_previous_version "${old_ver}"
    fi
  fi

  atomic_symlink "toolchains/${ver}" "${CURRENT_LINK}"
  echo "[install-toolchain] Active RustAuto toolchain: ${ver} (${CURRENT_LINK} -> toolchains/${ver})"
  link_versioned_rustup "${ver}" "${target_dir}" "${LINK_SET}" "${LINK_NAME}"
}

cmd_list() {
  local active_ver=""
  active_ver="$(get_active_version 2>/dev/null || true)"

  if [[ ! -d "${TOOLCHAINS_DIR}" ]]; then
    echo "No RustAuto toolchains installed under ${TOOLCHAINS_DIR}."
    return 0
  fi

  local found=0
  local entry
  local ver
  for entry in "${TOOLCHAINS_DIR}"/*; do
    if [[ -d "${entry}" ]]; then
      ver="$(basename "${entry}")"
      found=1
      if [[ "${ver}" == "${active_ver}" ]]; then
        printf '* %s (active)\n' "${ver}"
      else
        printf '  %s\n' "${ver}"
      fi
    fi
  done

  if (( found == 0 )); then
    echo "No RustAuto toolchains installed under ${TOOLCHAINS_DIR}."
  fi
}

cmd_rollback() {
  if [[ ! -f "${PREVIOUS_FILE}" ]]; then
    echo "ERROR: no previous RustAuto version recorded at ${PREVIOUS_FILE}." >&2
    exit 1
  fi
  local prev_ver
  prev_ver="$(tr -d '\r\n' < "${PREVIOUS_FILE}")"
  if [[ -z "${prev_ver}" ]]; then
    echo "ERROR: previous version record ${PREVIOUS_FILE} is empty." >&2
    exit 1
  fi
  validate_version "${prev_ver}"
  if [[ ! -d "${TOOLCHAINS_DIR}/${prev_ver}" ]]; then
    echo "ERROR: previous RustAuto version '${prev_ver}' is no longer installed at ${TOOLCHAINS_DIR}/${prev_ver}." >&2
    exit 1
  fi
  echo "[install-toolchain] Rolling back to RustAuto ${prev_ver}..."
  activate_version "${prev_ver}"
}

cmd_verify() {
  local target_dir=""
  if [[ -n "${ACTION_ARG}" ]]; then
    target_dir="${TOOLCHAINS_DIR}/${ACTION_ARG}"
  elif (( PREFIX_SET == 1 )); then
    target_dir="${PREFIX}"
  elif [[ -L "${CURRENT_LINK}" || -d "${CURRENT_LINK}" ]]; then
    target_dir="$(resolve_abs_path "${CURRENT_LINK}")"
  else
    echo "ERROR: no active RustAuto toolchain found at ${CURRENT_LINK}; specify a version or --prefix <dir>." >&2
    exit 1
  fi

  if [[ ! -d "${target_dir}" ]]; then
    echo "ERROR: toolchain directory not found: ${target_dir}." >&2
    exit 1
  fi
  if [[ ! -f "${target_dir}/MANIFEST.sha256" ]]; then
    echo "ERROR: MANIFEST.sha256 not found in ${target_dir}." >&2
    exit 1
  fi
  if ! command -v sha256sum >/dev/null 2>&1; then
    echo "ERROR: sha256sum not found on PATH; cannot verify ${target_dir}/MANIFEST.sha256." >&2
    exit 1
  fi

  echo "[install-toolchain] Verifying installed toolchain integrity (${target_dir}/MANIFEST.sha256)..."
  if ! verify_sha256_manifest_parallel "${target_dir}" "${target_dir}/MANIFEST.sha256"; then
    echo "ERROR: Integrity verification FAILED for ${target_dir}." >&2
    exit 1
  fi
  echo "[install-toolchain] Verification PASSED for ${target_dir}"
}

cmd_uninstall() {
  local ver="$1"
  local target_dir="${TOOLCHAINS_DIR}/${ver}"
  if [[ ! -d "${target_dir}" ]]; then
    echo "ERROR: RustAuto version '${ver}' is not installed at ${target_dir}." >&2
    exit 1
  fi

  local active_ver=""
  active_ver="$(get_active_version 2>/dev/null || true)"
  if [[ "${active_ver}" == "${ver}" ]]; then
    rm -f "${CURRENT_LINK}"
    if rustup_has_toolchain "rustauto"; then
      rustup toolchain uninstall "rustauto" >/dev/null
      echo "[install-toolchain] Unlinked rustup toolchain 'rustauto'"
    fi
  fi

  if [[ -f "${PREVIOUS_FILE}" ]]; then
    local prev_ver
    prev_ver="$(tr -d '\r\n' < "${PREVIOUS_FILE}")"
    if [[ "${prev_ver}" == "${ver}" ]]; then
      rm -f "${PREVIOUS_FILE}"
    fi
  fi

  rm -rf "${target_dir}"
  echo "[install-toolchain] Removed ${target_dir}"

  if rustup_has_toolchain "rustauto-${ver}"; then
    rustup toolchain uninstall "rustauto-${ver}" >/dev/null
    echo "[install-toolchain] Unlinked rustup toolchain 'rustauto-${ver}'"
  fi
}

case "${ACTION}" in
  list)
    cmd_list
    exit 0
    ;;
  activate)
    activate_version "${ACTION_ARG}"
    exit 0
    ;;
  rollback)
    cmd_rollback
    exit 0
    ;;
  verify)
    cmd_verify
    exit 0
    ;;
  uninstall)
    cmd_uninstall "${ACTION_ARG}"
    exit 0
    ;;
  install)
    ;;
esac

copy_if_newer() {
  local src="$1"
  local dst="$2"
  if [[ ! -e "${dst}" || "${src}" -nt "${dst}" ]]; then
    mkdir -p "$(dirname "${dst}")"
    local tmp="${dst}.tmp.$$"
    cp -pf "${src}" "${tmp}"
    mv -f "${tmp}" "${dst}"
  fi
}

copy_deref_if_newer() {
  local src="$1"
  local dst="$2"
  if [[ ! -e "${dst}" || "${src}" -nt "${dst}" ]]; then
    mkdir -p "$(dirname "${dst}")"
    local tmp="${dst}.tmp.$$"
    cp -pLf "${src}" "${tmp}"
    mv -f "${tmp}" "${dst}"
  fi
}

ensure_symlink() {
  local target="$1"
  local link_path="$2"
  if [[ ! -L "${link_path}" || "$(readlink "${link_path}")" != "${target}" ]]; then
    mkdir -p "$(dirname "${link_path}")"
    ln -sfn "${target}" "${link_path}"
  fi
}

sync_dir_incremental() {
  local src_dir="$1"
  local dst_dir="$2"
  local exclude_vcs="${3:-0}"
  python3 - "${src_dir}" "${dst_dir}" "${exclude_vcs}" <<'PY'
import os
import shutil
import sys

src_root = sys.argv[1]
dst_root = sys.argv[2]
exclude_vcs = sys.argv[3] if sys.argv[3] in ("1", "2") else ""

src_entries = {}
src_dirs = {""}
for dirpath, dirnames, filenames in os.walk(src_root):
    if exclude_vcs:
        excluded_dirs = (".git", "__pycache__", "target") if exclude_vcs == "2" else (".git", "__pycache__")
        dirnames[:] = [d for d in dirnames if d not in excluded_dirs]
        filenames = [f for f in filenames if f != ".git"]
    rel_dir = os.path.relpath(dirpath, src_root)
    if rel_dir == ".":
        rel_dir = ""
    src_dirs.add(rel_dir)
    for d in list(dirnames):
        full_d = os.path.join(dirpath, d)
        if os.path.islink(full_d):
            rel_path = os.path.join(rel_dir, d) if rel_dir else d
            src_entries[rel_path] = full_d
            dirnames.remove(d)
    for name in filenames:
        rel_path = os.path.join(rel_dir, name) if rel_dir else name
        src_entries[rel_path] = os.path.join(dirpath, name)

if os.path.isdir(dst_root):
    for dirpath, dirnames, filenames in os.walk(dst_root, topdown=False):
        rel_dir = os.path.relpath(dirpath, dst_root)
        if rel_dir == ".":
            rel_dir = ""
        for name in filenames:
            rel_path = os.path.join(rel_dir, name) if rel_dir else name
            if rel_path not in src_entries:
                os.unlink(os.path.join(dirpath, name))
        for d in dirnames:
            full_d = os.path.join(dirpath, d)
            rel_d = os.path.join(rel_dir, d) if rel_dir else d
            if os.path.islink(full_d):
                if rel_d not in src_entries:
                    os.unlink(full_d)
            elif rel_d not in src_dirs:
                try:
                    os.rmdir(full_d)
                except OSError:
                    shutil.rmtree(full_d)
else:
    os.makedirs(dst_root, exist_ok=True)

pid = os.getpid()
for rel_path, src_path in src_entries.items():
    dst_path = os.path.join(dst_root, rel_path)
    os.makedirs(os.path.dirname(dst_path), exist_ok=True)
    if os.path.islink(src_path):
        target = os.readlink(src_path)
        if os.path.islink(dst_path) and os.readlink(dst_path) == target:
            continue
        if os.path.lexists(dst_path):
            if os.path.isdir(dst_path) and not os.path.islink(dst_path):
                shutil.rmtree(dst_path)
            else:
                os.unlink(dst_path)
        os.symlink(target, dst_path)
    else:
        src_st = os.stat(src_path)
        try:
            if not os.path.islink(dst_path):
                dst_st = os.stat(dst_path)
                if dst_st.st_mtime_ns >= src_st.st_mtime_ns and dst_st.st_size == src_st.st_size:
                    continue
        except OSError:
            pass
        tmp_path = os.path.join(os.path.dirname(dst_path), f".{os.path.basename(dst_path)}.tmp.{pid}")
        try:
            shutil.copy2(src_path, tmp_path)
            os.replace(tmp_path, dst_path)
        except BaseException:
            if os.path.lexists(tmp_path):
                try:
                    os.unlink(tmp_path)
                except OSError:
                    pass
            raise
PY
}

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

validate_toolchain_layout() {
  local bin_dir="$1"
  local scripts_dir="$2"
  local mode="$3"
  local lib_dir
  lib_dir="$(dirname "${bin_dir}")/lib"
  local tool lib helper helper_mod

  for tool in "${REQUIRED_TOOLCHAIN_BINS[@]}"; do
    if [[ ! -x "${bin_dir}/${tool}" ]]; then
      if [[ "${mode}" == "prebuilt" ]]; then
        if [[ "${tool}" == "rustc" ]]; then
          echo "ERROR: prebuilt rustc not found at ${bin_dir}/rustc." >&2
          echo "This archive does not appear to contain the binary toolchain (use the full *-full.tar.gz release archive)." >&2
          echo "Target prefix '${PREFIX}' was not modified." >&2
        else
          echo "ERROR: prebuilt ${tool} not found or not executable at ${bin_dir}/${tool}." >&2
          echo "Target prefix '${PREFIX}' was not modified." >&2
        fi
      else
        echo "ERROR: staged binary ${bin_dir}/${tool} is missing or not executable; target prefix '${PREFIX}' was not modified." >&2
      fi
      exit 1
    fi
  done

  for lib in "${REQUIRED_TOOLCHAIN_LIBS[@]}"; do
    if [[ ! -f "${lib_dir}/${lib}" ]]; then
      if [[ "${mode}" == "prebuilt" ]]; then
        echo "ERROR: prebuilt target-aware shared library ${lib_dir}/${lib} not found." >&2
        echo "Target prefix '${PREFIX}' was not modified." >&2
      else
        echo "ERROR: staged shared library ${lib_dir}/${lib} is missing; target prefix '${PREFIX}' was not modified." >&2
      fi
      exit 1
    fi
  done

  for helper in "${HELPER_SCRIPTS[@]}"; do
    if [[ ! -x "${scripts_dir}/${helper}" ]]; then
      if [[ "${mode}" == "prebuilt" ]]; then
        echo "ERROR: helper script ${scripts_dir}/${helper} not found or not executable." >&2
        echo "Target prefix '${PREFIX}' was not modified." >&2
      else
        echo "ERROR: staged helper ${scripts_dir}/${helper} is missing or not executable; target prefix '${PREFIX}' was not modified." >&2
      fi
      exit 1
    fi
  done

  for helper_mod in "${HELPER_MODULES[@]}"; do
    if [[ ! -f "${scripts_dir}/${helper_mod}" ]]; then
      if [[ "${mode}" == "prebuilt" ]]; then
        echo "ERROR: helper module ${scripts_dir}/${helper_mod} not found." >&2
        echo "Target prefix '${PREFIX}' was not modified." >&2
      else
        echo "ERROR: staged helper module ${scripts_dir}/${helper_mod} is missing; target prefix '${PREFIX}' was not modified." >&2
      fi
      exit 1
    fi
  done
}

stage_archive_extras() {
  local dest_dir="$1"
  local helper helper_mod asset_dir companion_crate
  local share_dir="${dest_dir}/share/rustauto"

  mkdir -p "${dest_dir}/scripts"
  for helper in "${HELPER_SCRIPTS[@]}"; do
    if [[ ! -x "${dest_dir}/scripts/${helper}" ]]; then
      rm -f "${dest_dir}/scripts/${helper}"
      cp -pf "${ROOT_DIR}/scripts/${helper}" "${dest_dir}/scripts/${helper}"
    fi
  done
  for helper_mod in "${HELPER_MODULES[@]}"; do
    if [[ ! -f "${dest_dir}/scripts/${helper_mod}" ]]; then
      mkdir -p "$(dirname "${dest_dir}/scripts/${helper_mod}")"
      rm -f "${dest_dir}/scripts/${helper_mod}"
      cp -pf "${ROOT_DIR}/scripts/${helper_mod}" "${dest_dir}/scripts/${helper_mod}"
    fi
  done

  if [[ -f "${BUILD_METADATA_FILE}" && ! -f "${dest_dir}/BUILD_METADATA.txt" ]]; then
    rm -f "${dest_dir}/BUILD_METADATA.txt"
    cp -pf "${BUILD_METADATA_FILE}" "${dest_dir}/BUILD_METADATA.txt"
  fi
  if [[ -f "${ROOT_DIR}/SBOM.spdx.json" && ! -f "${dest_dir}/SBOM.spdx.json" ]]; then
    rm -f "${dest_dir}/SBOM.spdx.json"
    cp -pf "${ROOT_DIR}/SBOM.spdx.json" "${dest_dir}/SBOM.spdx.json"
  fi

  mkdir -p "${share_dir}/crates"
  for asset_dir in "${SHARE_ASSET_DIRS[@]}"; do
    if [[ ! -d "${share_dir}/${asset_dir}" && -d "${ROOT_DIR}/${asset_dir}" ]]; then
      cp -a "${ROOT_DIR}/${asset_dir}" "${share_dir}/${asset_dir}"
      find "${share_dir}/${asset_dir}" -type d -name '__pycache__' -exec rm -rf {} +
      find "${share_dir}/${asset_dir}" -type f \( -name '*.pyc' -o -name '*.pyo' \) -delete
    fi
  done
  local val_file val_src_dir=""
  if [[ -d "${ROOT_DIR}/validation" ]]; then
    val_src_dir="${ROOT_DIR}/validation"
  elif [[ -d "${ROOT_DIR}/tests/validation" ]]; then
    val_src_dir="${ROOT_DIR}/tests/validation"
  fi
  if [[ -n "${val_src_dir}" ]]; then
    mkdir -p "${share_dir}/validation"
    for val_file in "${VALIDATION_SOURCE_FILES[@]}"; do
      if [[ ! -f "${share_dir}/validation/${val_file}" && -f "${val_src_dir}/${val_file}" ]]; then
        cp -pf "${val_src_dir}/${val_file}" "${share_dir}/validation/${val_file}"
      fi
    done
  fi
  for companion_crate in "${COMPANION_CRATES[@]}"; do
    if [[ ! -d "${share_dir}/crates/${companion_crate}" && -d "${ROOT_DIR}/crates/${companion_crate}" ]]; then
      cp -a "${ROOT_DIR}/crates/${companion_crate}" "${share_dir}/crates/${companion_crate}"
      rm -rf "${share_dir}/crates/${companion_crate}/target"
    fi
  done
}

extract_toolchain_manifest() {
  local src_manifest="$1"
  local dst_manifest="$2"
  local fallback_on_empty="${3:-0}"
  local tmp_manifest="${dst_manifest}.tmp.$$"

  sed -n 's|^\([0-9a-fA-F]\{64\}[[:space:]][[:space:]*]\)\./toolchain/|\1./|p' "${src_manifest}" > "${tmp_manifest}"
  if [[ -s "${tmp_manifest}" ]]; then
    mv -f "${tmp_manifest}" "${dst_manifest}"
    return 0
  fi

  rm -f "${tmp_manifest}"
  if (( fallback_on_empty == 1 )); then
    cp -pf "${src_manifest}" "${dst_manifest}"
    return 0
  fi

  return 1
}

install_from_archive() {
  if [[ ! -f "${MANIFEST_FILE}" || ! -s "${MANIFEST_FILE}" ]]; then
    echo "ERROR: ${MANIFEST_FILE} not found or empty; cannot verify release archive integrity." >&2
    echo "Target prefix '${PREFIX}' was not modified." >&2
    exit 1
  fi
  if ! command -v sha256sum >/dev/null 2>&1; then
    echo "ERROR: sha256sum not found on PATH; cannot verify ${MANIFEST_FILE}." >&2
    echo "Target prefix '${PREFIX}' was not modified." >&2
    exit 1
  fi

  local resolved_src="${PREBUILT_DIR}"
  if command -v realpath >/dev/null 2>&1; then
    resolved_src="$(realpath -m "${PREBUILT_DIR}")"
  fi

  if [[ "${PREFIX}" == "${resolved_src}" ]]; then
    echo "[install-toolchain] Verifying release archive checksums (${MANIFEST_FILE})..."
    if ! verify_sha256_manifest_parallel "${ROOT_DIR}" "${MANIFEST_FILE}"; then
      echo "ERROR: Checksum verification failed against ${MANIFEST_FILE}." >&2
      echo "Re-download or re-extract the release archive and retry. Target prefix '${PREFIX}' was not modified." >&2
      exit 1
    fi
  else
    TOP_MANIFEST_TMP="$(mktemp)"
    grep -Ev '^[0-9a-fA-F]{64}[[:space:]][[:space:]*]\./toolchain/' "${MANIFEST_FILE}" > "${TOP_MANIFEST_TMP}" || true
    if [[ -s "${TOP_MANIFEST_TMP}" ]]; then
      echo "[install-toolchain] Verifying release archive top-level checksums (${MANIFEST_FILE})..."
      if ! verify_sha256_manifest_parallel "${ROOT_DIR}" "${TOP_MANIFEST_TMP}"; then
        echo "ERROR: Checksum verification failed against ${MANIFEST_FILE}." >&2
        echo "Re-download or re-extract the release archive and retry. Target prefix '${PREFIX}' was not modified." >&2
        exit 1
      fi
    fi
    rm -f "${TOP_MANIFEST_TMP}"
    TOP_MANIFEST_TMP=""
  fi

  validate_toolchain_layout "${PREBUILT_DIR}/bin" "${ROOT_DIR}/scripts" "prebuilt"

  if [[ "${PREFIX}" == "${resolved_src}" ]]; then
    echo "[install-toolchain] Using prebuilt toolchain in place at ${PREFIX}"
    stage_archive_extras "${PREFIX}"
    extract_toolchain_manifest "${MANIFEST_FILE}" "${PREFIX}/MANIFEST.sha256" 1
  else
    TC_MANIFEST_TMP="$(mktemp)"
    sed -n 's|^\([0-9a-fA-F]\{64\}[[:space:]][[:space:]*]\)\./toolchain/|\1./|p' "${MANIFEST_FILE}" > "${TC_MANIFEST_TMP}"
    if [[ ! -s "${TC_MANIFEST_TMP}" ]]; then
      echo "ERROR: ${MANIFEST_FILE} contains no ./toolchain/ checksum entries; refusing to skip toolchain verification." >&2
      exit 1
    fi
    echo "[install-toolchain] Verifying release archive toolchain checksums (${MANIFEST_FILE})..."
    if ! verify_sha256_manifest_parallel "${PREBUILT_DIR}" "${TC_MANIFEST_TMP}"; then
      echo "ERROR: Checksum verification failed for ./toolchain/ entries in ${MANIFEST_FILE}; target prefix '${PREFIX}' was not modified." >&2
      exit 1
    fi

    local parent_dir
    parent_dir="$(dirname "${PREFIX}")"
    mkdir -p "${parent_dir}"

    STAGE_DIR="$(mktemp -d "${parent_dir}/.rustauto-stage.XXXXXX")"
    if [[ "${RUSTAUTO_STAGE_HARDLINK:-0}" == "1" ]]; then
      if ! cp -al "${PREBUILT_DIR}/." "${STAGE_DIR}/" 2>/dev/null; then
        rm -rf "${STAGE_DIR}"
        STAGE_DIR="$(mktemp -d "${parent_dir}/.rustauto-stage.XXXXXX")"
        cp -a "${PREBUILT_DIR}/." "${STAGE_DIR}/"
      fi
    else
      cp -a "${PREBUILT_DIR}/." "${STAGE_DIR}/"
    fi

    stage_archive_extras "${STAGE_DIR}"

    local stage_manifest="${STAGE_DIR}/MANIFEST.sha256"
    mv -f "${TC_MANIFEST_TMP}" "${stage_manifest}"
    TC_MANIFEST_TMP=""

    validate_toolchain_layout "${STAGE_DIR}/bin" "${STAGE_DIR}/scripts" "staged"

    if [[ -e "${PREFIX}" || -L "${PREFIX}" ]]; then
      local backup_root
      backup_root="$(mktemp -d "${parent_dir}/.rustauto-old.XXXXXX")"
      local backup_dir="${backup_root}/prev"
      mv "${PREFIX}" "${backup_dir}"
      if mv "${STAGE_DIR}" "${PREFIX}"; then
        STAGE_DIR=""
        rm -rf "${backup_root}"
      else
        mv "${backup_dir}" "${PREFIX}" || true
        rm -rf "${backup_root}"
        echo "ERROR: failed to move staged toolchain into ${PREFIX}; restored previous installation." >&2
        exit 1
      fi
    else
      mv "${STAGE_DIR}" "${PREFIX}"
      STAGE_DIR=""
    fi
    echo "[install-toolchain] Installed self-contained toolchain to ${PREFIX}"
  fi

  local tc162_ld="${PREFIX}/lib/rustlib/tricore-tc162-unknown-none-eabi/lib/default.ld"
  if [[ -f "${tc162_ld}" ]] && grep -qiE 'tricore_testboard|0xd0000000' "${tc162_ld}"; then
    echo "[install-toolchain] WARNING: tricore-tc162-unknown-none-eabi stages QEMU-only defaults (start_qemu.s / qemu-testboard.x, DSPR0=0xD0000000); for physical AURIX TC3xx silicon link with bsp/tricore-tc3xx/start.s and memory.x (see bsp/tricore-tc3xx/README.md)." >&2
  fi
}

set_relocatable_rpath() {
  local target_path="$1"
  local rpath="$2"
  if ! command -v patchelf >/dev/null 2>&1; then
    return 0
  fi
  if [[ ! -f "${target_path}" ]]; then
    return 0
  fi
  local magic=""
  magic="$(od -An -tx1 -N4 "${target_path}" 2>/dev/null | tr -d ' \n' || true)"
  if [[ "${magic}" == "7f454c46" ]]; then
    patchelf --set-rpath "${rpath}" "${target_path}"
  fi
}

stage_libclang() {
  local dst_prefix="$1"
  local src_lib=""

  if [[ -n "${RUSTAUTO_LIBCLANG_SO:-}" ]]; then
    if [[ ! -f "${RUSTAUTO_LIBCLANG_SO}" ]]; then
      echo "ERROR: RUSTAUTO_LIBCLANG_SO='${RUSTAUTO_LIBCLANG_SO}' does not exist." >&2
      exit 1
    fi
    src_lib="${RUSTAUTO_LIBCLANG_SO}"
  elif [[ -f "${ROOT_DIR}/build/llvm-rustc/lib/libclang.so" ]]; then
    src_lib="${ROOT_DIR}/build/llvm-rustc/lib/libclang.so"
  else
    local cand
    for cand in "${ROOT_DIR}"/build/llvm-rustc/lib/libclang.so.*; do
      if [[ -f "${cand}" ]]; then
        src_lib="${cand}"
        break
      fi
    done
  fi

  if [[ -z "${src_lib}" ]]; then
    echo "ERROR: target-aware libclang.so not found in ${ROOT_DIR}/build/llvm-rustc/lib; run 'make build-llvm' first (or set RUSTAUTO_LIBCLANG_SO)." >&2
    exit 1
  fi

  copy_deref_if_newer "${src_lib}" "${dst_prefix}/lib/libclang.so"
  set_relocatable_rpath "${dst_prefix}/lib/libclang.so" "\$ORIGIN"

  if command -v readelf >/dev/null 2>&1; then
    local soname=""
    soname="$(readelf -d "${dst_prefix}/lib/libclang.so" 2>/dev/null | sed -n 's/.*(SONAME).*Library soname: \[\([^]]*\)\].*/\1/p' | head -n 1 || true)"
    if [[ -n "${soname}" && "${soname}" != "libclang.so" ]]; then
      ensure_symlink "libclang.so" "${dst_prefix}/lib/${soname}"
    fi
  fi
}

stage_ffi_tool() {
  local tool="$1"
  local crate_name="$2"
  local pinned_version="$3"
  local override_var="$4"
  local cargo_src="$5"
  local dst_prefix="$6"
  local override_val="${!override_var:-}"
  local src_bin=""
  local ffi_cache_root="${ROOT_DIR}/build/ffi-tools"

  if [[ -n "${override_val}" ]]; then
    if [[ ! -x "${override_val}" ]]; then
      echo "ERROR: ${override_var}='${override_val}' does not exist or is not executable." >&2
      exit 1
    fi
    src_bin="${override_val}"
  elif [[ -x "${ffi_cache_root}/bin/${tool}" ]]; then
    src_bin="${ffi_cache_root}/bin/${tool}"
  elif [[ -f "${ROOT_DIR}/upstream/${crate_name}/Cargo.toml" || -f "${ROOT_DIR}/upstream/${tool}/Cargo.toml" ]]; then
    local src_dir="${ROOT_DIR}/upstream/${crate_name}"
    if [[ ! -f "${src_dir}/Cargo.toml" ]]; then
      src_dir="${ROOT_DIR}/upstream/${tool}"
    fi
    mkdir -p "${ffi_cache_root}"
    env -u RUSTC RUSTFLAGS="-C link-arg=-Wl,-rpath,\$ORIGIN/../lib" \
      "${cargo_src}" install --offline --locked --path "${src_dir}" --root "${ffi_cache_root}" --force
    src_bin="${ffi_cache_root}/bin/${tool}"
  else
    local cargo_home_bin="${CARGO_HOME:-${HOME}/.cargo}/bin/${tool}"
    local path_bin=""
    path_bin="$(command -v "${tool}" 2>/dev/null || true)"
    if [[ -x "${cargo_home_bin}" ]]; then
      src_bin="${cargo_home_bin}"
    elif [[ -n "${path_bin}" && -x "${path_bin}" ]]; then
      src_bin="${path_bin}"
    else
      echo "ERROR: pinned offline FFI tool '${tool}' (${crate_name} ${pinned_version}) not found." >&2
      echo "Stage a prebuilt binary at ${ffi_cache_root}/bin/${tool}, provide offline sources at ${ROOT_DIR}/upstream/${crate_name}, or set ${override_var}=/path/to/${tool}." >&2
      exit 1
    fi
  fi

  copy_deref_if_newer "${src_bin}" "${dst_prefix}/bin/${tool}"
  chmod +x "${dst_prefix}/bin/${tool}"
  set_relocatable_rpath "${dst_prefix}/bin/${tool}" "\$ORIGIN/../lib"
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
    rh850-g3m-unknown-none-ccrh
    rh850-g4mh-unknown-none-ccrh
  )

  mkdir -p "${PREFIX}/bin" "${PREFIX}/libexec" "${PREFIX}/lib" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
  copy_if_newer "${STAGE1}/bin/rustc" "${PREFIX}/bin/rustc"
  copy_deref_if_newer "${cargo_src}" "${PREFIX}/bin/cargo"
  chmod +x "${PREFIX}/bin/cargo"

  STAGE1_TOOLS_BIN="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1-tools-bin"
  for tool in clippy-driver cargo-clippy rustfmt cargo-fmt; do
    if [[ -x "${STAGE1}/bin/${tool}" ]]; then
      copy_if_newer "${STAGE1}/bin/${tool}" "${PREFIX}/bin/${tool}"
    elif [[ -x "${STAGE1_TOOLS_BIN}/${tool}" ]]; then
      copy_if_newer "${STAGE1_TOOLS_BIN}/${tool}" "${PREFIX}/bin/${tool}"
    else
      echo "ERROR: ${STAGE1}/bin/${tool} not found; run 'make build-rustc' to build stage-1 IDE/lint tools." >&2
      exit 1
    fi
  done

  if [[ -x "${STAGE1}/libexec/rust-analyzer-proc-macro-srv" ]]; then
    copy_if_newer "${STAGE1}/libexec/rust-analyzer-proc-macro-srv" "${PREFIX}/libexec/rust-analyzer-proc-macro-srv"
  elif [[ -x "${STAGE1}/bin/rust-analyzer-proc-macro-srv" ]]; then
    copy_if_newer "${STAGE1}/bin/rust-analyzer-proc-macro-srv" "${PREFIX}/libexec/rust-analyzer-proc-macro-srv"
  elif [[ -x "${STAGE1_TOOLS_BIN}/rust-analyzer-proc-macro-srv" ]]; then
    copy_if_newer "${STAGE1_TOOLS_BIN}/rust-analyzer-proc-macro-srv" "${PREFIX}/libexec/rust-analyzer-proc-macro-srv"
  else
    echo "ERROR: rust-analyzer-proc-macro-srv not found in ${STAGE1}/libexec; run 'make build-rustc' first." >&2
    exit 1
  fi
  ensure_symlink "../libexec/rust-analyzer-proc-macro-srv" "${PREFIX}/bin/rust-analyzer-proc-macro-srv"

  RUST_SRC_DIR="${ROOT_DIR}/upstream/rust/library"
  STAGED_RUST_SRC_DIR="${ROOT_DIR}/build/toolchain/lib/rustlib/src/rust/library"
  if [[ ! -f "${RUST_SRC_DIR}/core/src/lib.rs" && -f "${STAGED_RUST_SRC_DIR}/core/src/lib.rs" ]]; then
    RUST_SRC_DIR="${STAGED_RUST_SRC_DIR}"
  fi
  if [[ ! -f "${RUST_SRC_DIR}/core/src/lib.rs" ]]; then
    echo "ERROR: ${RUST_SRC_DIR}/core/src/lib.rs not found; run './scripts/sync-upstream.sh --confirm' first." >&2
    exit 1
  fi
  RUST_SRC_DST="${PREFIX}/lib/rustlib/src/rust/library"
  if [[ "$(realpath -m "${RUST_SRC_DIR}")" != "$(realpath -m "${RUST_SRC_DST}")" ]]; then
    sync_dir_incremental "${RUST_SRC_DIR}" "${RUST_SRC_DST}" 1
  fi

  local gdb_etc_src=""
  for cand_etc in \
    "${ROOT_DIR}/upstream/rust/src/etc" \
    "${STAGE1}/lib/rustlib/etc" \
    "${ROOT_DIR}/build/toolchain/lib/rustlib/etc"; do
    if [[ -f "${cand_etc}/gdb_lookup.py" && -f "${cand_etc}/gdb_providers.py" ]]; then
      gdb_etc_src="${cand_etc}"
      break
    fi
  done
  if [[ -z "${gdb_etc_src}" ]]; then
    echo "ERROR: Rust GDB pretty-printer scripts (gdb_lookup.py, gdb_providers.py) not found in upstream/rust/src/etc or staged lib/rustlib/etc; run './scripts/sync-upstream.sh --confirm' first." >&2
    exit 1
  fi
  local gdb_etc_dst="${PREFIX}/lib/rustlib/etc"
  mkdir -p "${gdb_etc_dst}"
  for gdb_py in gdb_load_rust_pretty_printers.py gdb_lookup.py gdb_providers.py rust_types.py; do
    if [[ ! -f "${gdb_etc_src}/${gdb_py}" ]]; then
      echo "ERROR: missing required Rust GDB pretty-printer script ${gdb_etc_src}/${gdb_py}." >&2
      exit 1
    fi
    if [[ "$(realpath -m "${gdb_etc_src}/${gdb_py}")" != "$(realpath -m "${gdb_etc_dst}/${gdb_py}")" ]]; then
      copy_if_newer "${gdb_etc_src}/${gdb_py}" "${gdb_etc_dst}/${gdb_py}"
    fi
  done

  cat > "${PREFIX}/bin/rust-gdb" <<'EOF'
#!/bin/sh
set -e

DIR="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)"
if [ -x "$DIR/rustc" ]; then
  RUSTC="$DIR/rustc"
else
  RUSTC="rustc"
fi

RUSTC_SYSROOT="$("$RUSTC" --print=sysroot 2>/dev/null || dirname -- "$DIR")"
GDB_PYTHON_MODULE_DIRECTORY="$RUSTC_SYSROOT/lib/rustlib/etc"
RUSTC_COMMIT_HASH="$("$RUSTC" -vV 2>/dev/null | sed -n 's/commit-hash: \([a-zA-Z0-9_]*\)/\1/p')"

RUST_GDB="${RUST_GDB:-gdb-multiarch}"
if [ "$RUST_GDB" = "gdb-multiarch" ] && ! command -v gdb-multiarch >/dev/null 2>&1 && command -v gdb >/dev/null 2>&1; then
  RUST_GDB="gdb"
fi

set -- \
  --directory="$GDB_PYTHON_MODULE_DIRECTORY" \
  -iex "add-auto-load-safe-path $GDB_PYTHON_MODULE_DIRECTORY" \
  "$@"

if [ -n "$RUSTC_COMMIT_HASH" ] && [ -d "$RUSTC_SYSROOT/lib/rustlib/src/rust" ]; then
  set -- -iex "set substitute-path /rustc/$RUSTC_COMMIT_HASH $RUSTC_SYSROOT/lib/rustlib/src/rust" "$@"
fi

if [ -z "${RUSTAUTO_PREFIX:-}" ]; then
  if [ -d "$(dirname -- "$DIR")/share/rustauto" ]; then
    RUSTAUTO_PREFIX="$(dirname -- "$DIR")"
  else
    RUSTAUTO_PREFIX="$RUSTC_SYSROOT"
  fi
fi
export RUSTAUTO_PREFIX

PYTHONPATH="${PYTHONPATH:+${PYTHONPATH}:}$GDB_PYTHON_MODULE_DIRECTORY"
export PYTHONPATH
exec "$RUST_GDB" "$@"
EOF
  chmod 0755 "${PREFIX}/bin/rust-gdb"
  for drv in "${STAGE1}"/lib/librustc_driver*.so; do
    if [[ -f "${drv}" ]]; then
      copy_if_newer "${drv}" "${PREFIX}/lib/$(basename "${drv}")"
    fi
  done
  for old_drv in "${PREFIX}"/lib/librustc_driver*.so; do
    if [[ -f "${old_drv}" && ! -f "${STAGE1}/lib/$(basename "${old_drv}")" ]]; then
      rm -f "${old_drv}"
    fi
  done
  for llvm_lib in "${STAGE1}"/lib/libLLVM*.so*; do
    if [[ -f "${llvm_lib}" ]]; then
      copy_if_newer "${llvm_lib}" "${PREFIX}/lib/$(basename "${llvm_lib}")"
    fi
  done

  for tool in llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
    if [[ -x "${HOST_BIN_SRC}/${tool}" ]]; then
      copy_if_newer "${HOST_BIN_SRC}/${tool}" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/${tool}"
    fi
  done
  if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
    copy_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
  elif [[ -x "${HOST_BIN_SRC}/rust-lld" ]]; then
    copy_if_newer "${HOST_BIN_SRC}/rust-lld" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
  fi
  if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/llvm-objdump" ]]; then
    copy_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/llvm-objdump" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-objdump"
  fi
  if [[ -d "${HOST_LIB_SRC}" ]]; then
    HOST_LIB_DST="${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/lib"
    sync_dir_incremental "${HOST_LIB_SRC}" "${HOST_LIB_DST}"
  fi

  for tool in llvm-ar llvm-nm llvm-objcopy llvm-objdump llvm-size; do
    if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" ]]; then
      copy_deref_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" "${PREFIX}/bin/${tool}"
    fi
  done
  for tool in llvm-profdata llvm-cov; do
    if [[ ! -x "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" ]]; then
      echo "ERROR: ${ROOT_DIR}/build/llvm-rustc/bin/${tool} not found or not executable; build LLVM coverage tools first." >&2
      exit 1
    fi
    copy_deref_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" "${PREFIX}/bin/${tool}"
  done
  if [[ ! -x "${ROOT_DIR}/target/release/rustauto-runner" && ! -x "${ROOT_DIR}/target/debug/rustauto-runner" ]]; then
    env -u RUSTC "${cargo_src}" build --offline --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-qemu-runner --bin rustauto-runner
  fi
  if [[ ! -x "${ROOT_DIR}/target/release/rustauto-image" && ! -x "${ROOT_DIR}/target/debug/rustauto-image" ]]; then
    env -u RUSTC "${cargo_src}" build --offline --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-image --bin rustauto-image
  fi
  if [[ ! -x "${ROOT_DIR}/target/release/rustauto-size" && ! -x "${ROOT_DIR}/target/debug/rustauto-size" ]]; then
    env -u RUSTC "${cargo_src}" build --offline --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-size --bin rustauto-size
  fi
  if [[ ! -x "${ROOT_DIR}/target/release/rustauto-prof" && ! -x "${ROOT_DIR}/target/debug/rustauto-prof" ]]; then
    env -u RUSTC "${cargo_src}" build --offline --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-prof --bin rustauto-prof
  fi
  if [[ ! -x "${ROOT_DIR}/target/release/rustauto-a2l" && ! -x "${ROOT_DIR}/target/debug/rustauto-a2l" ]]; then
    env -u RUSTC "${cargo_src}" build --offline --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-a2l --bin rustauto-a2l
  fi
  for tool in "${RUSTAUTO_CLI_BINS[@]}"; do
    if [[ -x "${ROOT_DIR}/target/release/${tool}" ]]; then
      copy_if_newer "${ROOT_DIR}/target/release/${tool}" "${PREFIX}/bin/${tool}"
    elif [[ -x "${ROOT_DIR}/target/debug/${tool}" ]]; then
      copy_if_newer "${ROOT_DIR}/target/debug/${tool}" "${PREFIX}/bin/${tool}"
    else
      echo "ERROR: required RustAuto binary '${tool}' not found in ${ROOT_DIR}/target/release or ${ROOT_DIR}/target/debug; run 'make build-safety-tools' first." >&2
      exit 1
    fi
  done
  for helper in "${HELPER_SCRIPTS[@]}"; do
    if [[ ! -x "${ROOT_DIR}/scripts/${helper}" ]]; then
      echo "ERROR: helper script ${ROOT_DIR}/scripts/${helper} not found or not executable." >&2
      exit 1
    fi
    copy_if_newer "${ROOT_DIR}/scripts/${helper}" "${PREFIX}/scripts/${helper}"
  done
  for helper_mod in "${HELPER_MODULES[@]}"; do
    if [[ ! -f "${ROOT_DIR}/scripts/${helper_mod}" ]]; then
      echo "ERROR: helper module ${ROOT_DIR}/scripts/${helper_mod} not found." >&2
      exit 1
    fi
    copy_if_newer "${ROOT_DIR}/scripts/${helper_mod}" "${PREFIX}/scripts/${helper_mod}"
  done
  if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/lld" ]]; then
    copy_deref_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/lld" "${PREFIX}/bin/lld"
    ensure_symlink "lld" "${PREFIX}/bin/ld.lld"
  fi
  if [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/clang" ]]; then
    copy_deref_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/clang" "${PREFIX}/bin/clang-22"
    ensure_symlink "clang-22" "${PREFIX}/bin/clang"
    ensure_symlink "clang-22" "${PREFIX}/bin/clang++"
    if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/include" ]]; then
      sync_dir_incremental "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/include" "${PREFIX}/lib/clang/22/include"
    fi
    if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/lib" ]]; then
      sync_dir_incremental "${ROOT_DIR}/build/llvm-rustc/lib/clang/22/lib" "${PREFIX}/lib/clang/22/lib"
    fi
    if [[ -d "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes" ]]; then
      sync_dir_incremental "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes" "${PREFIX}/lib/clang-runtimes"
    fi
  fi
  for clang_tool in clangd clang-tidy; do
    if [[ ! -x "${ROOT_DIR}/build/llvm-rustc/bin/${clang_tool}" ]]; then
      echo "ERROR: ${ROOT_DIR}/build/llvm-rustc/bin/${clang_tool} not found or not executable; run 'make build-llvm' first." >&2
      exit 1
    fi
    copy_deref_if_newer "${ROOT_DIR}/build/llvm-rustc/bin/${clang_tool}" "${PREFIX}/bin/${clang_tool}"
  done
  stage_libclang "${PREFIX}"
  stage_ffi_tool "bindgen" "bindgen-cli" "${BINDGEN_CLI_VERSION}" "RUSTAUTO_BINDGEN_BIN" "${cargo_src}" "${PREFIX}"
  stage_ffi_tool "cbindgen" "cbindgen" "${CBINDGEN_VERSION}" "RUSTAUTO_CBINDGEN_BIN" "${cargo_src}" "${PREFIX}"
  if [[ -d "${ROOT_DIR}/cmake/clang-tidy" ]]; then
    sync_dir_incremental "${ROOT_DIR}/cmake/clang-tidy" "${PREFIX}/share/rustauto/clang-tidy"
  fi
  if [[ -d "${ROOT_DIR}/qualification/clippy" ]]; then
    sync_dir_incremental "${ROOT_DIR}/qualification/clippy" "${PREFIX}/share/rustauto/clippy"
  fi
  local LLVM_MC="${LLVM_MC:-${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc}"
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
      copy_if_newer "${src_dir}/${lib}" "${dst_dir}/${lib}"
    done
    for opt_lib in "${OPTIONAL_SYSROOT_RLIBS[@]}"; do
      if [[ -f "${src_dir}/${opt_lib}" ]]; then
        copy_if_newer "${src_dir}/${opt_lib}" "${dst_dir}/${opt_lib}"
      fi
    done

    mc_extra_flags=()
    rt_sub=""
    case "${tgt}" in
      tricore-tc162-unknown-none-eabi)
        mc_triple="tricore-unknown-none-eabi"
        mc_cpu="tc37x"
        rt_sub="tricore/tc162"
        start_src="${ROOT_DIR}/bsp/tricore-tc3xx/start_qemu.s"
        ld_src="${ROOT_DIR}/bsp/tricore-tc3xx/qemu-testboard.x"
        echo "[install-toolchain] WARNING: staging QEMU-only defaults (start_qemu.s / qemu-testboard.x, DSPR0=0xD0000000) for tricore-tc162-unknown-none-eabi; for physical AURIX TC3xx silicon use bsp/tricore-tc3xx/start.s and memory.x (see bsp/tricore-tc3xx/README.md)." >&2
        ;;
      tricore-tc18-unknown-none-eabi)
        mc_triple="tricore-unknown-none-eabi"
        mc_cpu="tc49x"
        rt_sub="tricore/tc18"
        start_src="${ROOT_DIR}/bsp/tricore-tc4xx/start.s"
        ld_src="${ROOT_DIR}/bsp/tricore-tc4xx/memory.x"
        ;;
      rh850-g3m-unknown-none-eabi)
        mc_triple="rh850-unknown-none-eabi"
        mc_cpu="rh850g3m"
        rt_sub="rh850/g3m"
        start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
        ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
        ;;
      rh850-g4mh-unknown-none-eabi)
        mc_triple="rh850-unknown-none-eabi"
        mc_cpu="rh850g4mh"
        rt_sub="rh850/g4mh"
        start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
        ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
        ;;
      rh850-g3m-unknown-none-ccrh)
        mc_triple="rh850-unknown-none-ccrh"
        mc_cpu="rh850g3m"
        rt_sub="rh850/g3m-ccrh"
        start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
        ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
        mc_extra_flags=(-defsym=RH850_CCRH=1)
        ;;
      rh850-g4mh-unknown-none-ccrh)
        mc_triple="rh850-unknown-none-ccrh"
        mc_cpu="rh850g4mh"
        rt_sub="rh850/g4mh-ccrh"
        start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
        ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
        mc_extra_flags=(-defsym=RH850_CCRH=1)
        ;;
      *)
        echo "ERROR: no BSP startup/linker mapping configured for ${tgt}" >&2
        exit 1
        ;;
    esac

    mkdir -p "${dst_dir}/self-contained"
    if (( ${#mc_extra_flags[@]} > 0 )); then
      "${LLVM_MC}" -triple="${mc_triple}" -mcpu="${mc_cpu}" -I "${ROOT_DIR}" -I "${ROOT_DIR}/bsp/common" "${mc_extra_flags[@]}" -filetype=obj "${start_src}" -o "${dst_dir}/start.o"
    else
      "${LLVM_MC}" -triple="${mc_triple}" -mcpu="${mc_cpu}" -I "${ROOT_DIR}" -I "${ROOT_DIR}/bsp/common" -filetype=obj "${start_src}" -o "${dst_dir}/start.o"
    fi
    cp -f "${dst_dir}/start.o" "${dst_dir}/self-contained/start.o"
    cp -f "${ld_src}" "${dst_dir}/default.ld"
    cp -f "${ld_src}" "${dst_dir}/self-contained/default.ld"
    if [[ -n "${rt_sub}" && -f "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes/${rt_sub}/lib/libc.a" ]]; then
      copy_if_newer "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes/${rt_sub}/lib/libc.a" "${dst_dir}/libc.a"
      copy_if_newer "${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes/${rt_sub}/lib/libc.a" "${dst_dir}/self-contained/libc.a"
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
    for old_f in "${dst_dir}"/*.rlib "${dst_dir}"/*.rmeta; do
      if [[ -f "${old_f}" && ! -f "${src_dir}/$(basename "${old_f}")" ]]; then
        rm -f "${old_f}"
      fi
    done
    for f in "${src_dir}"/*.rlib "${src_dir}"/*.rmeta; do
      if [[ -f "${f}" ]]; then
        copy_if_newer "${f}" "${dst_dir}/$(basename "${f}")"
      fi
    done
    if [[ -d "${rt_dir}" ]]; then
      mkdir -p "${dst_dir}/self-contained"
      for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
        if [[ -f "${rt_dir}/${rt_f}" ]]; then
          copy_if_newer "${rt_dir}/${rt_f}" "${dst_dir}/${rt_f}"
          copy_if_newer "${rt_dir}/${rt_f}" "${dst_dir}/self-contained/${rt_f}"
        fi
      done
    fi
  done

  local share_dir="${PREFIX}/share/rustauto"
  mkdir -p "${share_dir}/crates"
  for asset_dir in "${SHARE_ASSET_DIRS[@]}"; do
    if [[ -d "${ROOT_DIR}/${asset_dir}" ]]; then
      sync_dir_incremental "${ROOT_DIR}/${asset_dir}" "${share_dir}/${asset_dir}" 1
    fi
  done
  mkdir -p "${share_dir}/validation"
  local val_file
  for val_file in "${VALIDATION_SOURCE_FILES[@]}"; do
    if [[ ! -f "${ROOT_DIR}/tests/validation/${val_file}" ]]; then
      echo "ERROR: required validation source ${ROOT_DIR}/tests/validation/${val_file} not found." >&2
      exit 1
    fi
    copy_if_newer "${ROOT_DIR}/tests/validation/${val_file}" "${share_dir}/validation/${val_file}"
  done
  for companion_crate in "${COMPANION_CRATES[@]}"; do
    if [[ -d "${ROOT_DIR}/crates/${companion_crate}" ]]; then
      sync_dir_incremental "${ROOT_DIR}/crates/${companion_crate}" "${share_dir}/crates/${companion_crate}" 2
    fi
  done

  if [[ -f "${ROOT_DIR}/scripts/generate-sbom.py" ]]; then
    local sbom_version="${RUSTAUTO_VERSION:-0.4.0}"
    local sbom_epoch="${SOURCE_DATE_EPOCH:-$(git -C "${ROOT_DIR}" log -1 --format=%ct 2>/dev/null || echo 1700000000)}"
    python3 "${ROOT_DIR}/scripts/generate-sbom.py" \
      --root "${ROOT_DIR}" \
      --version "${sbom_version}" \
      --pkg-name "rustauto-${sbom_version}-linux-x86_64" \
      --source-date-epoch "${sbom_epoch}" \
      --output "${PREFIX}/SBOM.spdx.json"
  fi

  echo "[install-toolchain] Staged self-contained toolchain at ${PREFIX}"
}

install_persistent_manager_binary() {
  local src_bin="${PREFIX}/bin/rustauto-up"
  local dst_dir="${INSTALL_ROOT}/bin"
  local dst_bin="${dst_dir}/rustauto-up"
  if [[ ! -x "${src_bin}" ]]; then
    return 0
  fi
  local src_abs
  local dst_abs
  src_abs="$(resolve_abs_path "${src_bin}")"
  dst_abs="$(resolve_abs_path "${dst_bin}")"
  if [[ "${src_abs}" == "${dst_abs}" ]]; then
    return 0
  fi
  mkdir -p "${dst_dir}"
  local tmp_bin
  tmp_bin="$(mktemp "${dst_dir}/.rustauto-up.XXXXXX")"
  cp -pf "${src_bin}" "${tmp_bin}"
  chmod 0755 "${tmp_bin}"
  mv -f "${tmp_bin}" "${dst_bin}"
  echo "[install-toolchain] Installed persistent manager binary to ${dst_bin}"
}

if (( ARCHIVE_MODE == 1 )); then
  install_from_archive
else
  install_from_source_tree
fi

if (( MANAGED_VERSIONED_INSTALL == 1 )); then
  install_persistent_manager_binary
  activate_version "${VERSION}"
elif (( LINK_SET == 1 )); then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; cannot link '${LINK_NAME}'." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${PREFIX}"
  echo "[install-toolchain] Linked rustup toolchain '${LINK_NAME}' -> ${PREFIX}"
fi

if (( ARCHIVE_MODE == 1 )); then
  if (( MANAGED_VERSIONED_INSTALL == 1 )); then
    cat <<EOF

[install-toolchain] Setup instructions:
  Add rustauto-up and active toolchain binaries to PATH:
    export PATH="${INSTALL_ROOT}/bin:${INSTALL_ROOT}/current/bin:\$PATH"
  Manage installed toolchains after deleting the extracted archive:
    rustauto-up list
    rustauto-up verify
    rustauto-up activate <version>
    rustauto-up rollback
    rustauto-up uninstall <version>
  Verify installation health:
    "${PREFIX}/bin/rustauto-self-test"
  Scaffold a starter firmware project (offline):
    cargo rustauto-new my-ecu-app --target tricore-tc162-unknown-none-eabi
EOF
  else
    cat <<EOF

[install-toolchain] Setup instructions:
  Add binaries to PATH:
    export PATH="${PREFIX}/bin:\$PATH"
  Verify installation health:
    "${PREFIX}/bin/rustauto-self-test"
  Scaffold a starter firmware project (offline):
    cargo rustauto-new my-ecu-app --target tricore-tc162-unknown-none-eabi
EOF
  fi
  if (( MANAGED_VERSIONED_INSTALL == 1 && LINK_SET == 1 )) && [[ "${LINK_NAME}" == "rustauto" ]]; then
    cat <<EOF
  Pin this release in a Cargo project (rust-toolchain.toml):
    [toolchain]
    channel = "rustauto-${VERSION}"
  Build with Cargo via rustup (or plain 'cargo build' when rust-toolchain.toml is present):
    cargo +rustauto-${VERSION} build --offline --release --target tricore-tc162-unknown-none-eabi
EOF
  elif (( LINK_SET == 1 )); then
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
