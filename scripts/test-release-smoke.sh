#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${RUSTAUTO_VERSION:-0.4.0}"
ARCHIVE="${ROOT_DIR}/build/release/rustauto-${VERSION}-linux-x86_64-full.tar.gz"
CARGO_BIN="${CARGO:-$(command -v cargo || echo "${HOME}/.cargo/bin/cargo")}"
LINK_NAME="rustauto-smoke-$$"
NO_LINK=0

usage() {
  cat <<EOF
Usage: $0 [OPTIONS] [ARCHIVE_TAR_GZ]

Extract a full RustAuto release archive into an isolated temporary directory,
run the packaged release installer, and build all four bundled examples.

Options:
  --no-link       Install without rustup linking (uses RUSTC/RUSTAUTO_TOOLCHAIN_DIR)
  -h, --help      Show this help message and exit

Environment:
  RUSTAUTO_VERSION  Default archive version when ARCHIVE_TAR_GZ is omitted (default: 0.4.0)
  CARGO             Cargo binary to invoke (default: cargo on PATH)
EOF
}

POSITIONAL=()
while (( $# > 0 )); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --no-link)
      NO_LINK=1
      shift 1
      ;;
    -*)
      echo "ERROR: unknown option '$1'." >&2
      usage >&2
      exit 1
      ;;
    *)
      POSITIONAL+=("$1")
      shift 1
      ;;
  esac
done

if (( ${#POSITIONAL[@]} > 1 )); then
  echo "ERROR: expected at most one archive path." >&2
  usage >&2
  exit 1
elif (( ${#POSITIONAL[@]} == 1 )); then
  ARCHIVE="${POSITIONAL[0]}"
fi

if [[ ! -f "${ARCHIVE}" ]]; then
  echo "ERROR: release archive not found: ${ARCHIVE}" >&2
  echo "Run 'make package-toolchain' first or pass a path to a full release tarball." >&2
  exit 1
fi

TMP_ROOT="$(mktemp -d)"
LINKED=0
cleanup() {
  if (( LINKED == 1 )) && command -v rustup >/dev/null 2>&1; then
    rustup toolchain uninstall "${LINK_NAME}" >/dev/null 2>&1 || true
  fi
  rm -rf "${TMP_ROOT}"
}
trap cleanup EXIT

echo "[release-smoke] Extracting ${ARCHIVE} into isolated directory ${TMP_ROOT}/extract"
mkdir -p "${TMP_ROOT}/extract"
tar -xzf "${ARCHIVE}" -C "${TMP_ROOT}/extract"

EXTRACTED_DIR="$(find "${TMP_ROOT}/extract" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
if [[ -z "${EXTRACTED_DIR}" || ! -f "${EXTRACTED_DIR}/MANIFEST.sha256" ]]; then
  echo "ERROR: extracted archive is missing top-level directory or MANIFEST.sha256." >&2
  exit 1
fi

echo "[release-smoke] Verifying MANIFEST.sha256 and BUILD_METADATA.txt"
(cd "${EXTRACTED_DIR}" && sha256sum -c MANIFEST.sha256 >/dev/null)
grep -q "^Version: " "${EXTRACTED_DIR}/BUILD_METADATA.txt"
grep -q "^Targets: " "${EXTRACTED_DIR}/BUILD_METADATA.txt"
grep -q "^Std_Targets: " "${EXTRACTED_DIR}/BUILD_METADATA.txt"

if [[ -f "${EXTRACTED_DIR}/scripts/install-toolchain.sh" ]]; then
  echo "ERROR: archive should ship scripts/install-release.sh, not source-only scripts/install-toolchain.sh." >&2
  exit 1
fi

INSTALL_PREFIX="${TMP_ROOT}/installed-toolchain"
echo "[release-smoke] Running packaged scripts/install-release.sh"
if (( NO_LINK == 0 )) && command -v rustup >/dev/null 2>&1; then
  bash "${EXTRACTED_DIR}/scripts/install-release.sh" --prefix "${INSTALL_PREFIX}" --link "${LINK_NAME}"
  LINKED=1
  rustup toolchain list | grep -q "^${LINK_NAME}"
else
  bash "${EXTRACTED_DIR}/scripts/install-release.sh" --prefix "${INSTALL_PREFIX}" --no-link
fi

run_cargo_build() {
  local ex_dir="$1"
  local target_dir="$2"
  local tgt="$3"
  if (( LINKED == 1 )); then
    (
      cd "${ex_dir}"
      CARGO_TARGET_DIR="${target_dir}" \
      PATH="${HOME}/.cargo/bin:${PATH}" \
        "${CARGO_BIN}" "+${LINK_NAME}" build --offline --release --target "${tgt}"
    )
  else
    (
      cd "${ex_dir}"
      CARGO_TARGET_DIR="${target_dir}" \
      RUSTC="${INSTALL_PREFIX}/bin/rustc" \
      RUSTAUTO_TOOLCHAIN_DIR="${INSTALL_PREFIX}" \
      PATH="${HOME}/.cargo/bin:${PATH}" \
        "${CARGO_BIN}" build --offline --release --target "${tgt}"
    )
  fi
}

check_elf() {
  local elf="$1"
  local expected_mach="$2"
  local expected_eflags="$3"
  readelf -h "${elf}" | grep -q "EXEC (Executable file)"
  readelf -h "${elf}" | grep -q "${expected_mach}"
  readelf -h "${elf}" | grep -q "${expected_eflags}"
}

NOSTD_SPECS=(
  "tricore-tc162-unknown-none-eabi:Siemens Tricore:0x100000"
  "tricore-tc18-unknown-none-eabi:Siemens Tricore:0x80000"
  "rh850-g3m-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x101501"
  "rh850-g4mh-unknown-none-eabi:Renesas V850 (using RH850 ABI):0x301501"
)

STD_SPECS=(
  "tricore-tc162-unknown-rustauto-eabi:Siemens Tricore:0x100000"
  "tricore-tc18-unknown-rustauto-eabi:Siemens Tricore:0x80000"
  "rh850-g3m-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x101501"
  "rh850-g4mh-unknown-rustauto-eabi:Renesas V850 (using RH850 ABI):0x301501"
)

CMAKE_SPECS=(
  "tricore-rustauto.cmake:tc37x:Siemens Tricore:0x100000"
  "tricore-rustauto.cmake:tc49x:Siemens Tricore:0x80000"
  "rh850-rustauto.cmake:rh850g3m:Renesas V850 (using RH850 ABI):0x101501"
  "rh850-rustauto.cmake:rh850g4mh:Renesas V850 (using RH850 ABI):0x301501"
)

echo "[release-smoke] Building examples/cargo-nostd-demo across all 4 targets"
for spec in "${NOSTD_SPECS[@]}"; do
  tgt="${spec%%:*}"; rest="${spec#*:}"; mach="${rest%%:*}"; ef="${rest#*:}"
  run_cargo_build "${EXTRACTED_DIR}/examples/cargo-nostd-demo" "${TMP_ROOT}/target-nostd" "${tgt}"
  check_elf "${TMP_ROOT}/target-nostd/${tgt}/release/cargo-nostd-demo" "${mach}" "${ef}"
done

echo "[release-smoke] Building examples/cargo-c-ffi-demo across all 4 targets"
for spec in "${NOSTD_SPECS[@]}"; do
  tgt="${spec%%:*}"; rest="${spec#*:}"; mach="${rest%%:*}"; ef="${rest#*:}"
  run_cargo_build "${EXTRACTED_DIR}/examples/cargo-c-ffi-demo" "${TMP_ROOT}/target-c-ffi" "${tgt}"
  check_elf "${TMP_ROOT}/target-c-ffi/${tgt}/release/cargo-c-ffi-demo" "${mach}" "${ef}"
done

echo "[release-smoke] Building examples/cargo-std-demo across all 4 std targets"
for spec in "${STD_SPECS[@]}"; do
  tgt="${spec%%:*}"; rest="${spec#*:}"; mach="${rest%%:*}"; ef="${rest#*:}"
  run_cargo_build "${EXTRACTED_DIR}/examples/cargo-std-demo" "${TMP_ROOT}/target-std" "${tgt}"
  check_elf "${TMP_ROOT}/target-std/${tgt}/release/cargo-std-demo" "${mach}" "${ef}"
done

echo "[release-smoke] Building examples/cmake-cpp-demo across all 4 CPUs"
for spec in "${CMAKE_SPECS[@]}"; do
  tc="${spec%%:*}"; rest="${spec#*:}"
  cpu="${rest%%:*}"; rest="${rest#*:}"
  mach="${rest%%:*}"; ef="${rest#*:}"
  bdir="${TMP_ROOT}/cmake-${cpu}"
  cmake -S "${EXTRACTED_DIR}/examples/cmake-cpp-demo" -B "${bdir}" \
    -DCMAKE_TOOLCHAIN_FILE="${EXTRACTED_DIR}/cmake/${tc}" \
    -DRUSTAUTO_TOOLCHAIN_DIR="${INSTALL_PREFIX}" \
    -DRUSTAUTO_CPU="${cpu}" \
    -DCMAKE_BUILD_TYPE=Release >/dev/null
  cmake --build "${bdir}" -j"$(nproc)" >/dev/null
  check_elf "${bdir}/cmake_cpp_demo.elf" "${mach}" "${ef}"
done

echo "[release-smoke] Clean-room release smoke test PASSED for all 4 examples across all targets."
