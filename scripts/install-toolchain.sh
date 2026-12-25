#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX="${ROOT_DIR}/build/toolchain"
LINK_NAME=""

while (( $# > 0 )); do
  case "$1" in
    --prefix)
      PREFIX="$2"
      shift 2
      ;;
    --link)
      if (( $# >= 2 )) && [[ "$2" != --* ]]; then
        LINK_NAME="$2"
        shift 2
      else
        LINK_NAME="rustauto"
        shift 1
      fi
      ;;
    *)
      echo "Usage: $0 [--prefix <dir>] [--link [toolchain-name]]" >&2
      exit 1
      ;;
  esac
done

STAGE1="${ROOT_DIR}/upstream/rust/build/x86_64-unknown-linux-gnu/stage1"
HOST_BIN_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
HOST_LIB_SRC="${STAGE1}/lib/rustlib/x86_64-unknown-linux-gnu/lib"

if [[ ! -x "${STAGE1}/bin/rustc" ]]; then
  echo "ERROR: ${STAGE1}/bin/rustc not found; build stage1 rustc first." >&2
  exit 1
fi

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
  python3 - "${src_dir}" "${dst_dir}" <<'PY'
import os
import shutil
import sys

src_root = sys.argv[1]
dst_root = sys.argv[2]

src_entries = {}
src_dirs = {""}
for dirpath, dirnames, filenames in os.walk(src_root):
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

TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
)

mkdir -p "${PREFIX}/bin" "${PREFIX}/lib" "${PREFIX}/lib/rustlib/x86_64-unknown-linux-gnu/bin"
copy_if_newer "${STAGE1}/bin/rustc" "${PREFIX}/bin/rustc"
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
  cp -Lf "${ROOT_DIR}/build/llvm-rustc/bin/${tool}" "${PREFIX}/bin/${tool}"
done
if [[ -x "${ROOT_DIR}/target/release/rustauto-stack-analyzer" ]]; then
  copy_if_newer "${ROOT_DIR}/target/release/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
elif [[ -x "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" ]]; then
  copy_if_newer "${ROOT_DIR}/target/debug/rustauto-stack-analyzer" "${PREFIX}/bin/rustauto-stack-analyzer"
fi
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

LLVM_MC="${LLVM_MC:-${ROOT_DIR}/build/llvm-rustc/bin/llvm-mc}"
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
  if [[ -f "${src_dir}/librustauto_atomic64.rlib" ]]; then
    copy_if_newer "${src_dir}/librustauto_atomic64.rlib" "${dst_dir}/librustauto_atomic64.rlib"
  fi
  if [[ -f "${src_dir}/librustauto_rh850.rlib" ]]; then
    copy_if_newer "${src_dir}/librustauto_rh850.rlib" "${dst_dir}/librustauto_rh850.rlib"
  fi
  if [[ -f "${src_dir}/librustauto_tricore.rlib" ]]; then
    copy_if_newer "${src_dir}/librustauto_tricore.rlib" "${dst_dir}/librustauto_tricore.rlib"
  fi
  if [[ -f "${src_dir}/libprofiler_builtins.rlib" ]]; then
    copy_if_newer "${src_dir}/libprofiler_builtins.rlib" "${dst_dir}/libprofiler_builtins.rlib"
  fi

  case "${tgt}" in
    tricore-tc162-unknown-none-eabi)
      mc_triple="tricore-unknown-none-eabi"
      mc_cpu="tc37x"
      start_src="${ROOT_DIR}/bsp/tricore-tc3xx/start_qemu.s"
      ld_src="${ROOT_DIR}/bsp/tricore-tc3xx/qemu-testboard.x"
      ;;
    tricore-tc18-unknown-none-eabi)
      mc_triple="tricore-unknown-none-eabi"
      mc_cpu="tc49x"
      start_src="${ROOT_DIR}/bsp/tricore-tc4xx/start.s"
      ld_src="${ROOT_DIR}/bsp/tricore-tc4xx/memory.x"
      ;;
    rh850-g3m-unknown-none-eabi)
      mc_triple="rh850-unknown-none-eabi"
      mc_cpu="rh850g3m"
      start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
      ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
      ;;
    rh850-g4mh-unknown-none-eabi)
      mc_triple="rh850-unknown-none-eabi"
      mc_cpu="rh850g4mh"
      start_src="${ROOT_DIR}/bsp/rh850-u2x/start.s"
      ld_src="${ROOT_DIR}/bsp/rh850-u2x/memory.x"
      ;;
    *)
      echo "ERROR: no BSP startup/linker mapping configured for ${tgt}" >&2
      exit 1
      ;;
  esac

  mkdir -p "${dst_dir}/self-contained"
  "${LLVM_MC}" -triple="${mc_triple}" -mcpu="${mc_cpu}" -filetype=obj "${start_src}" -o "${dst_dir}/start.o"
  cp -f "${dst_dir}/start.o" "${dst_dir}/self-contained/start.o"
  cp -f "${ld_src}" "${dst_dir}/default.ld"
  cp -f "${ld_src}" "${dst_dir}/self-contained/default.ld"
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

echo "[install-toolchain] Staged self-contained toolchain at ${PREFIX}"

if [[ -n "${LINK_NAME}" ]]; then
  if ! command -v rustup >/dev/null 2>&1; then
    echo "ERROR: rustup not found on PATH; cannot link '${LINK_NAME}'." >&2
    exit 1
  fi
  rustup toolchain link "${LINK_NAME}" "${PREFIX}"
  echo "[install-toolchain] Linked rustup toolchain '${LINK_NAME}' -> ${PREFIX}"
fi
