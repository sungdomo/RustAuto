#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${RUSTAUTO_VERSION:-0.4.0}"
PKG_NAME="rustauto-${VERSION}-linux-x86_64"
DEFAULT_OUT="${ROOT_DIR}/build/release/${PKG_NAME}.tar.gz"
WITH_TOOLCHAIN=0
OUT_FILES=()

for arg in "$@"; do
  if [[ "$arg" == "--with-toolchain" ]]; then
    WITH_TOOLCHAIN=1
  else
    OUT_FILES+=("$arg")
  fi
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
    for lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib; do
      if [[ ! -f "${src_dir}/${lib}" ]]; then
        echo "ERROR: missing ${src_dir}/${lib}; run 'make build-sysroot' first." >&2
        exit 1
      fi
      cp "${src_dir}/${lib}" "${dst_dir}/${lib}"
    done
    if [[ -f "${src_dir}/librustauto_atomic64.rlib" ]]; then
      cp "${src_dir}/librustauto_atomic64.rlib" "${dst_dir}/librustauto_atomic64.rlib"
    fi
  done

  if (( WITH_TOOLCHAIN == 1 )); then
    bash "${ROOT_DIR}/scripts/install-toolchain.sh" --prefix "${pkg_dir}/toolchain" >/dev/null
    mkdir -p "${pkg_dir}/scripts" "${pkg_dir}/examples/cargo-nostd-demo/.cargo" "${pkg_dir}/examples/cargo-nostd-demo/src"
    cp "${ROOT_DIR}/scripts/install-toolchain.sh" "${pkg_dir}/scripts/"
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/Cargo.toml" "${pkg_dir}/examples/cargo-nostd-demo/"
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/.cargo/config.toml" "${pkg_dir}/examples/cargo-nostd-demo/.cargo/"
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/src/main.rs" "${pkg_dir}/examples/cargo-nostd-demo/src/"
    cp -a "${ROOT_DIR}/examples/cmake-cpp-demo" "${pkg_dir}/examples/cmake-cpp-demo"
    cp -a "${ROOT_DIR}/examples/cargo-c-ffi-demo" "${pkg_dir}/examples/cargo-c-ffi-demo"
    cp -a "${ROOT_DIR}/examples/cargo-std-demo" "${pkg_dir}/examples/cargo-std-demo"
  fi

  cat > "${pkg_dir}/BUILD_METADATA.txt" <<EOF
Product: RustAuto Compiler Distribution
Version: ${VERSION}
LLVM_Baseline: llvmorg-22.1.8
Rust_Baseline: 1.100.1
Clang_C_CXX: Standalone C11 / C++17 (multilib.yaml: tc162, tc18, g3m, g4mh, g4mh-fxu)
Source_Date_Epoch: ${SOURCE_DATE_EPOCH}
Targets: ${TARGETS[*]}
Std_Targets: ${STD_TARGETS[*]}
EOF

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

CARGO_BIN="${CARGO:-}"
if [[ -z "${CARGO_BIN}" ]]; then
  if [[ -x "${HOME}/.cargo/bin/cargo" ]]; then
    CARGO_BIN="${HOME}/.cargo/bin/cargo"
  else
    CARGO_BIN="$(command -v cargo)"
  fi
fi

echo "[package-release] Running target catalog parity preflight check..."
"${CARGO_BIN}" run --quiet --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-targets -- check --root "${ROOT_DIR}"

for out_file in "${OUT_FILES[@]}"; do
  build_tarball "${out_file}"
  echo "[package-release] Built ${out_file}"
done
