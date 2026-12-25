#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${RUSTAUTO_VERSION:-0.4.0}"
PKG_NAME="rustauto-${VERSION}-linux-x86_64"
DEFAULT_OUT="${ROOT_DIR}/build/release/${PKG_NAME}.tar.gz"
WITH_TOOLCHAIN=0
NO_STD_ONLY=0
OUT_FILES=()

usage() {
  cat <<EOF
Usage: $0 [OPTIONS] [OUTPUT_TARBALL ...]

Build one or more reproducible RustAuto release tarballs with SHA-256 manifests.

Options:
  --with-toolchain  Include the staged binary toolchain, release installer, and examples
  --no-std-only     When used with --with-toolchain, stage only no_std targets (no std sysroots)
  -h, --help        Show this help message and exit

Environment:
  RUSTAUTO_VERSION  Release version string (default: 0.4.0)
  SOURCE_DATE_EPOCH Unix timestamp for reproducible tar metadata
EOF
}

END_OF_OPTS=0
for arg in "$@"; do
  if (( END_OF_OPTS == 1 )); then
    OUT_FILES+=("$arg")
    continue
  fi
  case "$arg" in
    -h|--help)
      usage
      exit 0
      ;;
    --with-toolchain)
      WITH_TOOLCHAIN=1
      ;;
    --no-std-only)
      NO_STD_ONLY=1
      ;;
    --)
      END_OF_OPTS=1
      ;;
    -*)
      echo "ERROR: unknown option '$arg'." >&2
      usage >&2
      exit 1
      ;;
    *)
      OUT_FILES+=("$arg")
      ;;
  esac
done

if (( ${#OUT_FILES[@]} == 0 )); then
  OUT_FILES=("${DEFAULT_OUT}")
fi

SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git -C "${ROOT_DIR}" log -1 --format=%ct 2>/dev/null || echo 1700000000)}"
export TZ=UTC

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

EXAMPLES=(
  cargo-nostd-demo
  cargo-c-ffi-demo
  cargo-std-demo
  cmake-cpp-demo
)

build_tarball() {
  local out_path="$1"
  local stage_root
  stage_root="$(mktemp -d)"
  trap 'rm -rf "${stage_root}"' RETURN

  local pkg_dir="${stage_root}/${PKG_NAME}"
  mkdir -p \
    "${pkg_dir}/targets" \
    "${pkg_dir}/patches" \
    "${pkg_dir}/cmake" \
    "${pkg_dir}/bsp/tricore-tc3xx" \
    "${pkg_dir}/bsp/tricore-tc4xx" \
    "${pkg_dir}/bsp/rh850-u2x" \
    "${pkg_dir}/qualification" \
    "${pkg_dir}/sysroot"

  cp "${ROOT_DIR}"/targets/*.json "${pkg_dir}/targets/"
  cp "${ROOT_DIR}"/patches/*.patch "${pkg_dir}/patches/"
  cp "${ROOT_DIR}"/cmake/*.cmake "${pkg_dir}/cmake/"
  cp "${ROOT_DIR}"/bsp/tricore-tc3xx/* "${pkg_dir}/bsp/tricore-tc3xx/"
  cp "${ROOT_DIR}"/bsp/tricore-tc4xx/* "${pkg_dir}/bsp/tricore-tc4xx/"
  cp "${ROOT_DIR}"/bsp/rh850-u2x/* "${pkg_dir}/bsp/rh850-u2x/"
  cp "${ROOT_DIR}"/qualification/*.md "${pkg_dir}/qualification/"

  for tgt in "${TARGETS[@]}"; do
    local src_dir="${ROOT_DIR}/build/sysroot/${tgt}"
    local dst_dir="${pkg_dir}/sysroot/${tgt}"
    mkdir -p "${dst_dir}"
    for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib; do
      if [[ ! -f "${src_dir}/${lib}" ]]; then
        echo "ERROR: missing ${src_dir}/${lib}; run 'make build-sysroot' first." >&2
        exit 1
      fi
      cp "${src_dir}/${lib}" "${dst_dir}/${lib}"
    done
    if [[ ! -f "${src_dir}/librustauto_atomic64.rlib" ]]; then
      echo "ERROR: missing ${src_dir}/librustauto_atomic64.rlib; run 'make build-atomic64' first." >&2
      exit 1
    fi
    cp "${src_dir}/librustauto_atomic64.rlib" "${dst_dir}/librustauto_atomic64.rlib"
    case "${tgt}" in
      tricore-*)
        if [[ ! -f "${src_dir}/librustauto_tricore.rlib" ]]; then
          echo "ERROR: missing ${src_dir}/librustauto_tricore.rlib; run 'make build-tricore-hal' first." >&2
          exit 1
        fi
        cp "${src_dir}/librustauto_tricore.rlib" "${dst_dir}/librustauto_tricore.rlib"
        ;;
      rh850-*)
        if [[ ! -f "${src_dir}/librustauto_rh850.rlib" ]]; then
          echo "ERROR: missing ${src_dir}/librustauto_rh850.rlib; run 'make build-rh850-hal' first." >&2
          exit 1
        fi
        cp "${src_dir}/librustauto_rh850.rlib" "${dst_dir}/librustauto_rh850.rlib"
        ;;
    esac
  done

  local has_std_sysroot=0
  if (( WITH_TOOLCHAIN == 1 )); then
    local stage_args=(--prefix "${pkg_dir}/toolchain")
    if (( NO_STD_ONLY == 1 )); then
      stage_args+=(--no-std-only)
    fi
    bash "${ROOT_DIR}/scripts/install-toolchain.sh" "${stage_args[@]}" >/dev/null

    mkdir -p "${pkg_dir}/scripts" "${pkg_dir}/examples"
    cp "${ROOT_DIR}/scripts/install-release.sh" "${pkg_dir}/scripts/install-release.sh"
    chmod +x "${pkg_dir}/scripts/install-release.sh"

    for ex in "${EXAMPLES[@]}"; do
      cp -a "${ROOT_DIR}/examples/${ex}" "${pkg_dir}/examples/${ex}"
      rm -rf "${pkg_dir}/examples/${ex}/target" "${pkg_dir}/examples/${ex}/build"
    done

    if (( NO_STD_ONLY == 0 )); then
      has_std_sysroot=1
      for stgt in "${STD_TARGETS[@]}"; do
        if [[ ! -d "${pkg_dir}/toolchain/lib/rustlib/${stgt}/lib" ]]; then
          has_std_sysroot=0
          break
        fi
      done
    fi
  fi

  {
    cat <<EOF
Product: RustAuto Compiler Distribution
Version: ${VERSION}
LLVM_Baseline: llvmorg-22.1.8
Rust_Baseline: 1.100.1
Clang_C_CXX: Standalone C11 / C++17 (multilib.yaml: tc162, tc18, g3m, g4mh, g4mh-fxu)
Source_Date_Epoch: ${SOURCE_DATE_EPOCH}
Targets: ${TARGETS[*]}
EOF
    if (( has_std_sysroot == 1 )); then
      echo "Std_Targets: ${STD_TARGETS[*]}"
    fi
  } > "${pkg_dir}/BUILD_METADATA.txt"

  (
    cd "${pkg_dir}"
    find . -type f ! -name MANIFEST.sha256 | LC_ALL=C sort | xargs sha256sum > MANIFEST.sha256
    sha256sum -c MANIFEST.sha256 >/dev/null
  )

  mkdir -p "$(dirname "${out_path}")"
  tar --sort=name \
      --mtime="@${SOURCE_DATE_EPOCH}" \
      --owner=0 \
      --group=0 \
      --numeric-owner \
      -cf - -C "${stage_root}" "${PKG_NAME}" | gzip -n > "${out_path}"

  rm -rf "${stage_root}"
  trap - RETURN
}

for out_file in "${OUT_FILES[@]}"; do
  build_tarball "${out_file}"
  echo "[package-release] Built ${out_file}"
done
