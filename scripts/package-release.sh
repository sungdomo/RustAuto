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

STD_TARGET_SPECS=(
  "tricore-tc162-unknown-rustauto-eabi:tricore/tc162"
  "tricore-tc18-unknown-rustauto-eabi:tricore/tc18"
  "rh850-g3m-unknown-rustauto-eabi:rh850/g3m"
  "rh850-g4mh-unknown-rustauto-eabi:rh850/g4mh"
)

STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"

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
    "${pkg_dir}/bsp/common" \
    "${pkg_dir}/bsp/tricore-tc3xx" \
    "${pkg_dir}/bsp/tricore-tc4xx" \
    "${pkg_dir}/bsp/rh850-u2x" \
    "${pkg_dir}/qualification" \
    "${pkg_dir}/sysroot"

  cp "${ROOT_DIR}"/targets/*.json "${pkg_dir}/targets/"
  cp "${ROOT_DIR}"/patches/*.patch "${pkg_dir}/patches/"
  cp "${ROOT_DIR}"/cmake/*.cmake "${pkg_dir}/cmake/"
  cp "${ROOT_DIR}"/bsp/common/* "${pkg_dir}/bsp/common/"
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

    for bin in rustc cargo clang clang++ lld; do
      if [[ ! -x "${pkg_dir}/toolchain/bin/${bin}" ]]; then
        echo "ERROR: missing required toolchain binary ${pkg_dir}/toolchain/bin/${bin}." >&2
        exit 1
      fi
    done
    for tgt in "${TARGETS[@]}"; do
      local tc_lib_dir="${pkg_dir}/toolchain/lib/rustlib/${tgt}/lib"
      for req_lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib; do
        if [[ ! -f "${tc_lib_dir}/${req_lib}" ]]; then
          echo "ERROR: missing ${tc_lib_dir}/${req_lib} in staged toolchain." >&2
          exit 1
        fi
      done
      case "${tgt}" in
        tricore-*)
          if [[ ! -f "${tc_lib_dir}/librustauto_tricore.rlib" ]]; then
            echo "ERROR: missing ${tc_lib_dir}/librustauto_tricore.rlib; run 'make build-tricore-hal' first." >&2
            exit 1
          fi
          ;;
        rh850-*)
          if [[ ! -f "${tc_lib_dir}/librustauto_rh850.rlib" ]]; then
            echo "ERROR: missing ${tc_lib_dir}/librustauto_rh850.rlib; run 'make build-rh850-hal' first." >&2
            exit 1
          fi
          ;;
      esac
    done
    for tgt in "${STD_TARGETS[@]}"; do
      local std_lib_dir="${pkg_dir}/toolchain/lib/rustlib/${tgt}/lib"
      if ! compgen -G "${std_lib_dir}/libstd*.rlib" >/dev/null; then
        echo "ERROR: missing std sysroot (libstd*.rlib) for ${tgt} in ${std_lib_dir}; run 'make build-std-sysroot' first." >&2
        exit 1
      fi
    done

    mkdir -p "${pkg_dir}/scripts" "${pkg_dir}/examples/cargo-nostd-demo/.cargo" "${pkg_dir}/examples/cargo-nostd-demo/src" "${pkg_dir}/build/bsp"
    cp -p "${ROOT_DIR}/scripts/install-toolchain.sh" "${pkg_dir}/scripts/"
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/Cargo.toml" "${pkg_dir}/examples/cargo-nostd-demo/"
    if [[ -f "${ROOT_DIR}/examples/cargo-nostd-demo/Cargo.lock" ]]; then
      cp "${ROOT_DIR}/examples/cargo-nostd-demo/Cargo.lock" "${pkg_dir}/examples/cargo-nostd-demo/"
    fi
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/.cargo/config.toml" "${pkg_dir}/examples/cargo-nostd-demo/.cargo/"
    cp "${ROOT_DIR}/examples/cargo-nostd-demo/src/main.rs" "${pkg_dir}/examples/cargo-nostd-demo/src/"
    cp -a "${ROOT_DIR}/examples/cmake-cpp-demo" "${pkg_dir}/examples/cmake-cpp-demo"
    cp -a "${ROOT_DIR}/examples/cargo-c-ffi-demo" "${pkg_dir}/examples/cargo-c-ffi-demo"
    cp -a "${ROOT_DIR}/examples/cargo-std-demo" "${pkg_dir}/examples/cargo-std-demo"
    rm -rf \
      "${pkg_dir}/examples/cargo-nostd-demo/target" \
      "${pkg_dir}/examples/cargo-c-ffi-demo/target" \
      "${pkg_dir}/examples/cargo-std-demo/target" \
      "${pkg_dir}/examples/cmake-cpp-demo/build"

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
Rust_Baseline: 1.100.1
Clang_C_CXX: Standalone C11 / C++17 (multilib.yaml: tc162, tc18, g3m, g4mh, g4mh-fxu)
Source_Date_Epoch: ${SOURCE_DATE_EPOCH}
Targets: ${TARGETS[*]}
Std_Targets: ${STD_TARGETS[*]}
EOF

  (
    cd "${pkg_dir}"
    find . -type f ! -name MANIFEST.sha256 | LC_ALL=C sort | xargs sha256sum > "${stage_root}/MANIFEST.sha256"
    mv "${stage_root}/MANIFEST.sha256" MANIFEST.sha256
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
"${CARGO_BIN}" run --quiet --manifest-path "${ROOT_DIR}/Cargo.toml" -p rustauto-targets --bin rustauto-targets -- check --root "${ROOT_DIR}"

for out_file in "${OUT_FILES[@]}"; do
  build_tarball "${out_file}"
  echo "[package-release] Built ${out_file}"
done
