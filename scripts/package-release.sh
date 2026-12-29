#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/release-common.sh
source "${ROOT_DIR}/scripts/release-common.sh"

VERSION="${RUSTAUTO_VERSION:-0.4.0}"
HOST_TARGET="${RUSTAUTO_HOST_TARGET:-linux-x86_64}"
PKG_NAME="rustauto-${VERSION}-${HOST_TARGET}"
DEFAULT_OUT="${ROOT_DIR}/build/release/${PKG_NAME}.tar.gz"
WITH_TOOLCHAIN=0
SBOM_OUT=""
SBOM_WRITTEN=0
INDEX_OUT="${RUSTAUTO_RELEASE_INDEX_OUT:-}"
INDEX_WRITTEN=0
SIGNING_KEY="${RUSTAUTO_SIGNING_KEY:-}"
SIGN_HOOK="${RUSTAUTO_SIGN_HOOK:-}"
SIGNING_KEY_ID="${RUSTAUTO_SIGNING_KEY_ID:-}"
ALLOW_UNSIGNED="${RUSTAUTO_ALLOW_UNSIGNED:-0}"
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
    --signing-key)
      if (( $# < 2 )) || [[ -z "$2" || "$2" == --* ]]; then
        echo "ERROR: --signing-key requires a non-empty key file path." >&2
        exit 1
      fi
      SIGNING_KEY="$2"
      shift 2
      ;;
    --sign-hook)
      if (( $# < 2 )) || [[ -z "$2" || "$2" == --* ]]; then
        echo "ERROR: --sign-hook requires a non-empty executable path or command." >&2
        exit 1
      fi
      SIGN_HOOK="$2"
      shift 2
      ;;
    --key-id)
      if (( $# < 2 )) || [[ -z "$2" || "$2" == --* ]]; then
        echo "ERROR: --key-id requires a non-empty identifier." >&2
        exit 1
      fi
      SIGNING_KEY_ID="$2"
      shift 2
      ;;
    --index-out)
      if (( $# < 2 )) || [[ -z "$2" || "$2" == --* ]]; then
        echo "ERROR: --index-out requires a non-empty output path." >&2
        exit 1
      fi
      INDEX_OUT="$2"
      shift 2
      ;;
    --allow-unsigned)
      ALLOW_UNSIGNED=1
      shift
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

if [[ -n "${SIGNING_KEY}" && -n "${SIGN_HOOK}" ]]; then
  echo "ERROR: specify either --signing-key (RUSTAUTO_SIGNING_KEY) or --sign-hook (RUSTAUTO_SIGN_HOOK), not both." >&2
  exit 1
fi

if [[ -n "${SIGNING_KEY}" && ! -f "${SIGNING_KEY}" ]]; then
  echo "ERROR: signing key file not found: ${SIGNING_KEY}" >&2
  exit 1
fi

if [[ -z "${SIGNING_KEY}" && -z "${SIGN_HOOK}" && "${ALLOW_UNSIGNED}" != "1" ]]; then
  echo "ERROR: no Ed25519 signing key or HSM hook configured. Pass --signing-key <path> (RUSTAUTO_SIGNING_KEY), --sign-hook <cmd> (RUSTAUTO_SIGN_HOOK), or --allow-unsigned for unsigned local dev builds." >&2
  exit 1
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
    bash "${ROOT_DIR}/scripts/install-toolchain.sh" --prefix "${pkg_dir}/toolchain" >/dev/null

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
      cp -p "${ROOT_DIR}/scripts/${mod}" "${pkg_dir}/scripts/"
    done
    verify_helper_scripts "${pkg_dir}/scripts" "release archive"
    verify_helper_scripts "${pkg_dir}/toolchain/scripts" "staged toolchain"
    for companion_crate in rustauto-cc rustauto-bmhd rustauto-profile; do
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

  cat > "${pkg_dir}/BUILD_METADATA.txt" <<EOF
Product: RustAuto Compiler Distribution
Version: ${VERSION}
LLVM_Baseline: llvmorg-22.1.8
Rust_Baseline: 1.101.0
Clang_C_CXX: Standalone C11 / C++17 (multilib.yaml: tc162, tc18, g3m, g4mh, g4mh-fxu, g3m-ccrh, g4mh-ccrh, g4mh-fxu-ccrh)
IDE_Tools: rust-src, clippy-driver, cargo-clippy, rustfmt, cargo-fmt, rust-analyzer-proc-macro-srv, clangd, clang-tidy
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

  sign_manifest_file "${pkg_dir}/MANIFEST.sha256" "${pkg_dir}/MANIFEST.sha256.sig"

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

  if [[ -n "${INDEX_OUT}" && INDEX_WRITTEN -eq 0 ]]; then
    write_release_index "${out_path}" "${INDEX_OUT}"
    INDEX_WRITTEN=1
  fi

  rm -rf "${stage_root}"
  ACTIVE_STAGE_ROOT=""
}

sign_manifest_file() {
  local manifest_path="$1"
  local sig_path="$2"

  if [[ -n "${SIGN_HOOK}" ]]; then
    echo "[package-release] Signing MANIFEST.sha256 via external hook..."
    RUSTAUTO_SIGN_INPUT="${manifest_path}" \
      RUSTAUTO_SIGN_OUTPUT="${sig_path}" \
      RUSTAUTO_SIGNING_KEY_ID="${SIGNING_KEY_ID}" \
      "${SIGN_HOOK}" "${manifest_path}" "${sig_path}"
    if [[ ! -s "${sig_path}" ]]; then
      echo "ERROR: external signing hook did not produce a non-empty signature at ${sig_path}." >&2
      exit 1
    fi
  elif [[ -n "${SIGNING_KEY}" ]]; then
    local sign_args=(sign --key "${SIGNING_KEY}" "${manifest_path}" --output "${sig_path}")
    if [[ -n "${SIGNING_KEY_ID}" ]]; then
      sign_args+=(--key-id "${SIGNING_KEY_ID}")
    fi
    "${CARGO_BIN}" run --offline --quiet --manifest-path "${ROOT_DIR}/Cargo.toml" \
      -p rustauto-targets --bin rustauto-up -- "${sign_args[@]}" >/dev/null
    if [[ ! -s "${sig_path}" ]]; then
      echo "ERROR: Ed25519 signing failed to produce ${sig_path}." >&2
      exit 1
    fi
  else
    echo "[package-release] WARNING: packaging unsigned archive (--allow-unsigned); do not publish to production mirrors." >&2
  fi
}

write_release_index() {
  local archive_path="$1"
  local index_path="$2"
  local archive_name archive_sha
  archive_name="$(basename "${archive_path}")"
  archive_sha="$(sha256sum "${archive_path}" | awk '{print $1}')"

  mkdir -p "$(dirname "${index_path}")"
  cat > "${index_path}" <<EOF
{
  "version": "${VERSION}",
  "source_date_epoch": ${SOURCE_DATE_EPOCH},
  "targets": {
    "${HOST_TARGET}": {
      "archive": "${archive_name}",
      "sha256": "${archive_sha}",
      "manifest": "MANIFEST.sha256",
      "signature": "MANIFEST.sha256.sig",
      "sbom": "SBOM.spdx.json"
    }
  }
}
EOF
  echo "[package-release] Wrote release index entry to ${index_path}"
}

CARGO_BIN="${CARGO:-}"
if [[ -z "${CARGO_BIN}" ]]; then
  if [[ -x "${HOME}/.cargo/bin/cargo" ]]; then
    CARGO_BIN="${HOME}/.cargo/bin/cargo"
  else
    CARGO_BIN="$(command -v cargo)"
  fi
fi

echo "[package-release] Running target catalog parity preflight check..."
"${CARGO_BIN}" run --offline --quiet --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-targets --bin rustauto-targets -- check --root "${ROOT_DIR}"

for out_file in "${OUT_FILES[@]}"; do
  build_tarball "${out_file}"
  echo "[package-release] Built ${out_file}"
done
