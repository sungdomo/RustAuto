#!/usr/bin/env bash
# Reusable post-link strict stack verification runner for Cargo and CI builds.
#
# Usage as a Cargo post-link runner (in .cargo/config.toml):
#   [target.tricore-tc162-unknown-none-eabi]
#   runner = ["../../scripts/cargo-stack-check.sh"]
#
# Usage directly:
#   scripts/cargo-stack-check.sh <firmware.elf> [extra rustauto-stack-analyzer args...]
#
# Optional environment variables:
#   RUSTAUTO_STACK_ANALYZER  Path to rustauto-stack-analyzer binary
#   RUSTAUTO_STACK_CONFIG    Path to analyzer JSON config file
#   RUSTAUTO_STACK_CSV       Path to write deterministic CSV audit report
#   RUSTAUTO_STACK_SARIF     Path to write deterministic SARIF 2.1.0 audit report
#   RUSTAUTO_STACK_ARGS      Additional whitespace-separated CLI arguments

set -euo pipefail

usage() {
  cat <<EOF
Usage: $0 <elf32> [rustauto-stack-analyzer args...]
       $0 -h | --help

Reusable post-link strict stack verification runner for Cargo and CI builds.

Environment variables:
  RUSTAUTO_STACK_ANALYZER  Path to rustauto-stack-analyzer binary
  RUSTAUTO_STACK_CONFIG    Path to analyzer JSON config file
  RUSTAUTO_STACK_CSV       Path to write deterministic CSV audit report
  RUSTAUTO_STACK_SARIF     Path to write deterministic SARIF 2.1.0 audit report
  RUSTAUTO_STACK_ARGS      Additional whitespace-separated CLI arguments
EOF
}

if [[ $# -lt 1 ]]; then
  usage >&2
  exit 2
fi

case "$1" in
  -h|--help)
    usage
    exit 0
    ;;
  -*)
    echo "ERROR: unknown option: $1" >&2
    usage >&2
    exit 1
    ;;
esac

ELF_PATH="$1"
shift

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

ANALYZER="${RUSTAUTO_STACK_ANALYZER:-}"
if [[ -z "${ANALYZER}" ]]; then
  for cand in \
    "${RUSTAUTO_TOOLCHAIN_DIR:+${RUSTAUTO_TOOLCHAIN_DIR}/bin/rustauto-stack-analyzer}" \
    "${REPO_ROOT}/bin/rustauto-stack-analyzer" \
    "${REPO_ROOT}/toolchain/bin/rustauto-stack-analyzer" \
    "${REPO_ROOT}/target/release/rustauto-stack-analyzer" \
    "${REPO_ROOT}/target/debug/rustauto-stack-analyzer" \
    "${REPO_ROOT}/build/toolchain/bin/rustauto-stack-analyzer" \
    "$(command -v rustauto-stack-analyzer 2>/dev/null || true)"; do
    if [[ -n "${cand}" && -x "${cand}" ]]; then
      ANALYZER="${cand}"
      break
    fi
  done
fi

if [[ -z "${ANALYZER}" ]]; then
  if [[ -f "${REPO_ROOT}/Cargo.toml" && -d "${REPO_ROOT}/crates/rustauto-stack-analyzer" ]]; then
    cargo build --release --manifest-path "${REPO_ROOT}/Cargo.toml" -p rustauto-stack-analyzer >&2
    ANALYZER="${REPO_ROOT}/target/release/rustauto-stack-analyzer"
  else
    echo "ERROR: rustauto-stack-analyzer was not found in installed prefix or PATH and no RustAuto source checkout exists at ${REPO_ROOT}." >&2
    echo "  Verify your installed toolchain with 'rustauto-self-test', add '<prefix>/bin' to PATH, or set RUSTAUTO_STACK_ANALYZER=/path/to/rustauto-stack-analyzer." >&2
    exit 1
  fi
fi

if [[ "${ANALYZER}" == */* ]]; then
  if [[ ! -f "${ANALYZER}" || ! -x "${ANALYZER}" ]]; then
    echo "ERROR: rustauto-stack-analyzer is not an executable file: ${ANALYZER}" >&2
    echo "  Build with 'cargo build --release -p rustauto-stack-analyzer' or set RUSTAUTO_STACK_ANALYZER." >&2
    exit 1
  fi
elif ! command -v "${ANALYZER}" >/dev/null 2>&1; then
  echo "ERROR: rustauto-stack-analyzer command not found in PATH: ${ANALYZER}" >&2
  echo "  Build with 'cargo build --release -p rustauto-stack-analyzer' or set RUSTAUTO_STACK_ANALYZER." >&2
  exit 1
fi

CMD=("${ANALYZER}" "${ELF_PATH}" "--strict")
if [[ -n "${RUSTAUTO_STACK_CONFIG:-}" ]]; then
  CMD+=("--config" "${RUSTAUTO_STACK_CONFIG}")
fi
if [[ -n "${RUSTAUTO_STACK_CSV:-}" ]]; then
  CMD+=("--csv" "${RUSTAUTO_STACK_CSV}")
fi
if [[ -n "${RUSTAUTO_STACK_SARIF:-}" ]]; then
  CMD+=("--sarif" "${RUSTAUTO_STACK_SARIF}")
fi
if [[ -n "${RUSTAUTO_STACK_ARGS:-}" ]]; then
  # shellcheck disable=SC2206
  EXTRA_ARR=(${RUSTAUTO_STACK_ARGS})
  CMD+=("${EXTRA_ARR[@]}")
fi
CMD+=("$@")

exec "${CMD[@]}"
