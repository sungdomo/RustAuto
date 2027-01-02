#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/release-common.sh
source "${ROOT_DIR}/scripts/release-common.sh"

VERSION="${RUSTAUTO_VERSION:-0.4.0}"
PKG_NAME="rustauto-${VERSION}-linux-x86_64"
DEFAULT_OUT="${ROOT_DIR}/build/release/${PKG_NAME}.tar.gz"
WITH_TOOLCHAIN=0
SBOM_OUT=""
SBOM_WRITTEN=0
OUT_FILES=()

while (( $# > 0 )); do
  case "$1" in
    --with-toolchain)
      WITH_TOOLCHAIN=1
      shift
      ;;
    --sbom-out)
      if (( $# < 2 )) || [[ -z "$2" || "$2" == --* ]]; then
        echo "ERROR: --sbom-out requires a non-empty path argument." >&2
        exit 1
      fi
      SBOM_OUT="$2"
      shift 2
      ;;
    --)
      shift
      OUT_FILES+=("$@")
      break
      ;;
    -*)
      echo "ERROR: unknown option '$1'" >&2
      exit 1
      ;;
    *)
      OUT_FILES+=("$1")
      shift
      ;;
  esac
done

if (( ${#OUT_FILES[@]} == 0 )); then
  OUT_FILES=("${DEFAULT_OUT}")
fi

SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git -C "${ROOT_DIR}" log -1 --format=%ct 2>/dev/null || echo 1700000000)}"
export SOURCE_DATE_EPOCH
export TZ=UTC

PARALLEL_JOBS="$(resolve_parallel_jobs)"

STD_TARGET_SPECS=(
  "tricore-tc162-unknown-rustauto-eabi:tricore/tc162"
  "tricore-tc18-unknown-rustauto-eabi:tricore/tc18"
  "rh850-g3m-unknown-rustauto-eabi:rh850/g3m"
  "rh850-g4mh-unknown-rustauto-eabi:rh850/g4mh"
)

STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"
ACTIVE_STAGE_ROOT=""
cleanup_stage_root() {
  if [[ -n "${ACTIVE_STAGE_ROOT}" && -d "${ACTIVE_STAGE_ROOT}" ]]; then
    rm -rf "${ACTIVE_STAGE_ROOT}"
  fi
}
trap cleanup_stage_root EXIT

build_tarball() {
  local out_path="$1"
  local stage_root
  stage_root="$(mktemp -d)"
  ACTIVE_STAGE_ROOT="${stage_root}"

  local pkg_dir="${stage_root}/${PKG_NAME}"
  mkdir -p \
    "${pkg_dir}/targets" \
    "${pkg_dir}/patches" \
    "${pkg_dir}/cmake" \
    "${pkg_dir}/bsp/common" \
    "${pkg_dir}/bsp/tricore-tc3xx" \
    "${pkg_dir}/bsp/tricore-tc4xx" \
    "${pkg_dir}/bsp/rh850-u2x" \
    "${pkg_dir}/qualification" \
    "${pkg_dir}/validation" \
    "${pkg_dir}/sysroot"

  cp "${ROOT_DIR}"/targets/*.json "${pkg_dir}/targets/"
  cp "${ROOT_DIR}"/patches/*.patch "${pkg_dir}/patches/"
  cp "${ROOT_DIR}"/cmake/*.cmake "${pkg_dir}/cmake/"
  if [[ -d "${ROOT_DIR}/cmake/clang-tidy" ]]; then
    mkdir -p "${pkg_dir}/cmake/clang-tidy"
    cp "${ROOT_DIR}"/cmake/clang-tidy/*.clang-tidy "${pkg_dir}/cmake/clang-tidy/"
    cp "${ROOT_DIR}"/cmake/clang-tidy/*.json "${pkg_dir}/cmake/clang-tidy/"
  fi
  cp -a "${ROOT_DIR}/bsp/common/." "${pkg_dir}/bsp/common/"
  cp -a "${ROOT_DIR}/bsp/tricore-tc3xx/." "${pkg_dir}/bsp/tricore-tc3xx/"
  cp -a "${ROOT_DIR}/bsp/tricore-tc4xx/." "${pkg_dir}/bsp/tricore-tc4xx/"
  cp -a "${ROOT_DIR}/bsp/rh850-u2x/." "${pkg_dir}/bsp/rh850-u2x/"
  cp "${ROOT_DIR}"/qualification/*.md "${pkg_dir}/qualification/"
  if compgen -G "${ROOT_DIR}/qualification/*.json" >/dev/null; then
    cp "${ROOT_DIR}"/qualification/*.json "${pkg_dir}/qualification/"
  fi
  if [[ -d "${ROOT_DIR}/qualification/clippy" ]]; then
    mkdir -p "${pkg_dir}/qualification/clippy"
    cp "${ROOT_DIR}"/qualification/clippy/*.json "${pkg_dir}/qualification/clippy/"
  fi
  for val_file in \
    val_fls_suite.rs \
    val_fls_panic_abort.rs \
    val_fls_stack_canary.rs \
    val_compiler_builtins.rs \
    val_core_alloc_suite.rs \
    nostd_test_harness.rs; do
    if [[ ! -f "${ROOT_DIR}/tests/validation/${val_file}" ]]; then
      echo "ERROR: missing required validation source ${ROOT_DIR}/tests/validation/${val_file}." >&2
      exit 1
    fi
    cp -p "${ROOT_DIR}/tests/validation/${val_file}" "${pkg_dir}/validation/${val_file}"
  done

  for bsp_dir in tricore-tc3xx tricore-tc4xx rh850-u2x; do
    for dbg_file in debug.cmm .gdbinit launch.json; do
      if [[ ! -f "${pkg_dir}/bsp/${bsp_dir}/${dbg_file}" ]]; then
        echo "ERROR: missing starter debugger template ${pkg_dir}/bsp/${bsp_dir}/${dbg_file}" >&2
        exit 1
      fi
    done
  done

  for tgt in "${NOSTD_TARGETS[@]}"; do
    local src_dir="${ROOT_DIR}/build/sysroot/${tgt}"
    local dst_dir="${pkg_dir}/sysroot/${tgt}"
    mkdir -p "${dst_dir}"
    for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib; do
      if [[ ! -f "${src_dir}/${lib}" ]]; then
        echo "ERROR: missing ${src_dir}/${lib}; run 'make build-sysroot' first." >&2
        exit 1
      fi
      cp "${src_dir}/${lib}" "${dst_dir}/${lib}"
    done
    for opt_lib in \
      librustauto_atomic64.rlib \
      librustauto_rh850.rlib \
      librustauto_tricore.rlib \
      libprofiler_builtins.rlib; do
      if [[ -f "${src_dir}/${opt_lib}" ]]; then
        cp "${src_dir}/${opt_lib}" "${dst_dir}/${opt_lib}"
      fi
    done
  done

  for entry in "${STD_TARGET_SPECS[@]}"; do
    local tgt="${entry%%:*}"
    local rt_sub="${entry#*:}"
    local src_dir="${STAGE1}/lib/rustlib/${tgt}/lib"
    local rt_dir="${ROOT_DIR}/build/llvm-rustc/lib/clang-runtimes/${rt_sub}/lib"
    if [[ ! -d "${src_dir}" ]]; then
      if (( WITH_TOOLCHAIN == 1 )); then
        echo "ERROR: missing std target sysroot ${src_dir}; rebuild stage-1 rustc with std targets." >&2
        exit 1
      fi
      continue
    fi
    local dst_dir="${pkg_dir}/sysroot/${tgt}"
    mkdir -p "${dst_dir}"
    for f in "${src_dir}"/*.rlib "${src_dir}"/*.rmeta; do
      if [[ -f "${f}" ]]; then
        cp "${f}" "${dst_dir}/"
      fi
    done
    if [[ -d "${rt_dir}" ]]; then
      mkdir -p "${dst_dir}/self-contained"
      for rt_f in crt0.o libc.a libm.a libunwind.a default.ld; do
        if [[ -f "${rt_dir}/${rt_f}" ]]; then
          cp "${rt_dir}/${rt_f}" "${dst_dir}/${rt_f}"
          cp "${rt_dir}/${rt_f}" "${dst_dir}/self-contained/${rt_f}"
        fi
      done
    fi
  done

  if (( WITH_TOOLCHAIN == 1 )); then
    local staged_tc="${ROOT_DIR}/build/toolchain"
    local staged_stamp="${ROOT_DIR}/build/stamps/install-toolchain.stamp"
    local can_reuse_staged=0
    if [[ -d "${staged_tc}" && -f "${staged_stamp}" ]]; then
      can_reuse_staged=1
      for dep_stamp in \
        "${ROOT_DIR}/build/stamps/sysroot.stamp" \
        "${ROOT_DIR}/build/stamps/atomic64.stamp" \
        "${ROOT_DIR}/build/stamps/rh850-hal.stamp" \
        "${ROOT_DIR}/build/stamps/tricore-hal.stamp" \
        "${ROOT_DIR}/build/stamps/c-runtime.stamp" \
        "${ROOT_DIR}/build/stamps/safety-tools.stamp"; do
        if [[ -f "${dep_stamp}" && "${dep_stamp}" -nt "${staged_stamp}" ]]; then
          can_reuse_staged=0
          break
        fi
      done
      if (( can_reuse_staged == 1 )); then
        for dep_file in \
          "${ROOT_DIR}/scripts/install-toolchain.sh" \
          "${ROOT_DIR}/scripts/generate-sbom.py" \
          "${ROOT_DIR}/scripts/lsl-to-ld.py" \
          "${ROOT_DIR}/scripts/rlink-to-ld.py" \
          "${ROOT_DIR}/scripts/cargo-stack-check.sh" \
          "${ROOT_DIR}/scripts/verify-tricore-flash-elf.py" \
          "${ROOT_DIR}/scripts/clang-tidy-report.py" \
          "${ROOT_DIR}/scripts/clippy-report.py" \
          "${ROOT_DIR}/scripts/rustauto_tools/__init__.py" \
          "${ROOT_DIR}/scripts/rustauto_tools/compliance.py" \
          "${ROOT_DIR}/scripts/run-qkit.py" \
          "${ROOT_DIR}/scripts/verify-traceability.py" \
          "${ROOT_DIR}/scripts/test-fls-validation.py" \
          "${ROOT_DIR}/scripts/test-core-alloc.py" \
          "${ROOT_DIR}/scripts/audit-target-libs.py" \
          "${ROOT_DIR}/tests/validation/val_fls_suite.rs" \
          "${ROOT_DIR}/tests/validation/val_fls_panic_abort.rs" \
          "${ROOT_DIR}/tests/validation/val_fls_stack_canary.rs" \
          "${ROOT_DIR}/tests/validation/val_compiler_builtins.rs" \
          "${ROOT_DIR}/tests/validation/val_core_alloc_suite.rs" \
          "${ROOT_DIR}/tests/validation/nostd_test_harness.rs" \
          "${ROOT_DIR}/scripts/elf32_util.py" \
          "${ROOT_DIR}/scripts/cli_util.py" \
          "${ROOT_DIR}/scripts/qemu_util.py" \
          "${STAGE1}/bin/rustc"; do
          if [[ -e "${dep_file}" && "${dep_file}" -nt "${staged_stamp}" ]]; then
            can_reuse_staged=0
            break
          fi
        done
      fi
      if (( can_reuse_staged == 1 )); then
        local dep_dirs=(
          "${ROOT_DIR}/bsp"
          "${ROOT_DIR}/cmake"
          "${ROOT_DIR}/qualification"
          "${ROOT_DIR}/crates/rustauto-cc"
          "${ROOT_DIR}/crates/rustauto-bmhd"
          "${ROOT_DIR}/crates/rustauto-profile"
          "${ROOT_DIR}/crates/rustauto-tricore"
          "${ROOT_DIR}/crates/rustauto-rh850"
        )
        for spec in "${STD_TARGET_SPECS[@]}"; do
          local std_tgt="${spec%%:*}"
          dep_dirs+=("${STAGE1}/lib/rustlib/${std_tgt}/lib")
        done
        for dep_dir in "${dep_dirs[@]}"; do
          if [[ -e "${dep_dir}" ]] && [[ -n "$(find -L "${dep_dir}" \( -name __pycache__ -o -name target \) -prune -o -type f -newer "${staged_stamp}" -print -quit 2>/dev/null)" ]]; then
            can_reuse_staged=0
            break
          fi
        done
      fi
      if (( can_reuse_staged == 1 )); then
        if ! verify_toolchain_layout "${staged_tc}" >/dev/null 2>&1 \
          || ! verify_helper_scripts "${staged_tc}/scripts" >/dev/null 2>&1; then
          can_reuse_staged=0
        fi
      fi
    fi

    if (( can_reuse_staged == 1 )); then
      rm -rf "${pkg_dir}/toolchain"
      cp -a "${staged_tc}" "${pkg_dir}/toolchain"
      rm -f \
        "${pkg_dir}/toolchain/BUILD_METADATA.txt" \
        "${pkg_dir}/toolchain/SBOM.spdx.json" \
        "${pkg_dir}/toolchain/MANIFEST.sha256"
    else
      bash "${ROOT_DIR}/scripts/install-toolchain.sh" --prefix "${pkg_dir}/toolchain" >/dev/null
    fi

    verify_toolchain_layout "${pkg_dir}/toolchain"

    mkdir -p "${pkg_dir}/scripts" "${pkg_dir}/crates" "${pkg_dir}/examples" "${pkg_dir}/docs" "${pkg_dir}/build/bsp"
    cp -p "${ROOT_DIR}/scripts/install-toolchain.sh" "${pkg_dir}/scripts/"
    for helper in "${HELPER_SCRIPTS[@]}"; do
      if [[ ! -x "${ROOT_DIR}/scripts/${helper}" ]]; then
        echo "ERROR: missing required executable helper script ${ROOT_DIR}/scripts/${helper}." >&2
        exit 1
      fi
      cp -p "${ROOT_DIR}/scripts/${helper}" "${pkg_dir}/scripts/"
    done
    for mod in "${HELPER_MODULES[@]}"; do
      if [[ ! -f "${ROOT_DIR}/scripts/${mod}" ]]; then
        echo "ERROR: missing required helper module ${ROOT_DIR}/scripts/${mod}." >&2
        exit 1
      fi
      mkdir -p "$(dirname "${pkg_dir}/scripts/${mod}")"
      cp -p "${ROOT_DIR}/scripts/${mod}" "${pkg_dir}/scripts/${mod}"
    done
    verify_helper_scripts "${pkg_dir}/scripts" "release archive"
    verify_helper_scripts "${pkg_dir}/toolchain/scripts" "staged toolchain"
    for companion_crate in rustauto-cc rustauto-bmhd rustauto-profile rustauto-tricore rustauto-rh850; do
      cp -a "${ROOT_DIR}/crates/${companion_crate}" "${pkg_dir}/crates/${companion_crate}"
      rm -rf "${pkg_dir}/crates/${companion_crate}/target"
    done
    if [[ -f "${ROOT_DIR}/docs/IDE_SETUP.md" ]]; then
      cp "${ROOT_DIR}/docs/IDE_SETUP.md" "${pkg_dir}/docs/"
    fi
    cp -a "${ROOT_DIR}/examples/cargo-nostd-demo" "${pkg_dir}/examples/cargo-nostd-demo"
    cp -a "${ROOT_DIR}/examples/cmake-cpp-demo" "${pkg_dir}/examples/cmake-cpp-demo"
    cp -a "${ROOT_DIR}/examples/cargo-c-ffi-demo" "${pkg_dir}/examples/cargo-c-ffi-demo"
    cp -a "${ROOT_DIR}/examples/cargo-std-demo" "${pkg_dir}/examples/cargo-std-demo"
    for demo in cargo-nostd-demo cargo-c-ffi-demo cargo-std-demo; do
      if [[ -f "${pkg_dir}/examples/${demo}/rust-toolchain.toml" ]]; then
        sed -i "s|^channel = \"rustauto-[^\"]*\"|channel = \"rustauto-${VERSION}\"|" \
          "${pkg_dir}/examples/${demo}/rust-toolchain.toml"
      fi
    done
    rm -rf \
      "${pkg_dir}/examples/cargo-nostd-demo/target" \
      "${pkg_dir}/examples/cargo-c-ffi-demo/target" \
      "${pkg_dir}/examples/cargo-std-demo/target" \
      "${pkg_dir}/examples/cmake-cpp-demo/build" \
      "${pkg_dir}/examples/cmake-cpp-demo/rust_dsp/target"

    if [[ -f "${ROOT_DIR}/build/bsp/tricore_start_qemu.o" ]]; then
      cp "${ROOT_DIR}/build/bsp/tricore_start_qemu.o" "${pkg_dir}/build/bsp/tricore_start_qemu.o"
    elif [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc" ]]; then
      "${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc" -triple=tricore-unknown-none-eabi -mcpu=tc37x \
        -I "${ROOT_DIR}" -I "${ROOT_DIR}/bsp/common" -filetype=obj \
        "${ROOT_DIR}/bsp/tricore-tc3xx/start_qemu.s" -o "${pkg_dir}/build/bsp/tricore_start_qemu.o"
    fi
    if [[ -f "${ROOT_DIR}/build/bsp/rh850_start.o" ]]; then
      cp "${ROOT_DIR}/build/bsp/rh850_start.o" "${pkg_dir}/build/bsp/rh850_start.o"
    elif [[ -x "${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc" ]]; then
      "${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc" -triple=rh850-unknown-none-eabi -mcpu=rh850g4mh \
        -I "${ROOT_DIR}" -I "${ROOT_DIR}/bsp/common" -filetype=obj \
        "${ROOT_DIR}/bsp/rh850-u2x/start.s" -o "${pkg_dir}/build/bsp/rh850_start.o"
    fi
  fi

  find "${pkg_dir}" -type d -name '__pycache__' -exec rm -rf {} +
  find "${pkg_dir}" -type f \( -name '*.pyc' -o -name '*.pyo' \) -delete

  cat > "${pkg_dir}/BUILD_METADATA.txt" <<EOF
Product: RustAuto Compiler Distribution
Version: ${VERSION}
LLVM_Baseline: llvmorg-22.1.8
Rust_Baseline: 1.101.0
Clang_C_CXX: Standalone C11 / C++17 (multilib.yaml: tc162, tc18, g3m, g4mh, g4mh-fxu, g3m-ccrh, g4mh-ccrh, g4mh-fxu-ccrh)
IDE_Tools: rust-src, clippy-driver, cargo-clippy, rustfmt, cargo-fmt, rust-analyzer-proc-macro-srv, rust-gdb, gdb-pretty-printers, clangd, clang-tidy
FFI_Tools: libclang (llvmorg-22.1.8, Apache-2.0 WITH LLVM-exception), bindgen (0.72.1, BSD-3-Clause), cbindgen (0.29.2, MPL-2.0)
Source_Date_Epoch: ${SOURCE_DATE_EPOCH}
Targets: ${NOSTD_TARGETS[*]}
Std_Targets: ${STD_TARGETS[*]}
EOF

  python3 "${ROOT_DIR}/scripts/generate-sbom.py" \
    --root "${ROOT_DIR}" \
    --version "${VERSION}" \
    --pkg-name "${PKG_NAME}" \
    --source-date-epoch "${SOURCE_DATE_EPOCH}" \
    --output "${pkg_dir}/SBOM.spdx.json"
  if (( WITH_TOOLCHAIN == 1 )); then
    cp -p "${pkg_dir}/BUILD_METADATA.txt" "${pkg_dir}/toolchain/BUILD_METADATA.txt"
    cp -f "${pkg_dir}/SBOM.spdx.json" "${pkg_dir}/toolchain/SBOM.spdx.json"
  fi

  generate_sha256_manifest "${pkg_dir}" "${pkg_dir}/MANIFEST.sha256"

  local compress_cmd=(gzip -n)
  if [[ "${RUSTAUTO_USE_PIGZ:-0}" == "1" ]] && command -v pigz >/dev/null 2>&1; then
    compress_cmd=(pigz -n -p "${PARALLEL_JOBS}")
  fi

  mkdir -p "$(dirname "${out_path}")"
  tar --sort=name \
      --mtime="@${SOURCE_DATE_EPOCH}" \
      --owner=0 \
      --group=0 \
      --numeric-owner \
      -cf - -C "${stage_root}" "${PKG_NAME}" | "${compress_cmd[@]}" > "${out_path}"

  if [[ -n "${SBOM_OUT}" ]]; then
    if (( SBOM_WRITTEN == 0 )); then
      mkdir -p "$(dirname "${SBOM_OUT}")"
      cp -f "${pkg_dir}/SBOM.spdx.json" "${SBOM_OUT}"
      SBOM_WRITTEN=1
    elif ! cmp -s "${pkg_dir}/SBOM.spdx.json" "${SBOM_OUT}"; then
      echo "ERROR: generated SBOM diverged across output archives (${SBOM_OUT})" >&2
      exit 1
    fi
  fi

  rm -rf "${stage_root}"
  ACTIVE_STAGE_ROOT=""
}

echo "[package-release] Running target catalog parity preflight check..."
if [[ -x "${ROOT_DIR}/target/release/rustauto-targets" ]]; then
  "${ROOT_DIR}/target/release/rustauto-targets" check --root "${ROOT_DIR}"
else
  CARGO_BIN="${CARGO:-}"
  if [[ -z "${CARGO_BIN}" ]]; then
    if [[ -x "${HOME}/.cargo/bin/cargo" ]]; then
      CARGO_BIN="${HOME}/.cargo/bin/cargo"
    else
      CARGO_BIN="$(command -v cargo)"
    fi
  fi
  "${CARGO_BIN}" run --offline --release --quiet --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-targets --bin rustauto-targets -- check --root "${ROOT_DIR}"
fi

for out_file in "${OUT_FILES[@]}"; do
  build_tarball "${out_file}"
  echo "[package-release] Built ${out_file}"
done
