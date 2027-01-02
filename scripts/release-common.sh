#!/usr/bin/env bash
# Shared target lists and artifact verification helpers for repository release scripts.
# Sourced by scripts/package-release.sh and scripts/test-release-tarball.sh.
# Not packaged into release tarballs (scripts/install-toolchain.sh stays standalone).

NOSTD_TARGETS=(
  tricore-tc162-unknown-none-eabi
  tricore-tc18-unknown-none-eabi
  rh850-g3m-unknown-none-eabi
  rh850-g4mh-unknown-none-eabi
  rh850-g3m-unknown-none-ccrh
  rh850-g4mh-unknown-none-ccrh
)

STD_TARGETS=(
  tricore-tc162-unknown-rustauto-eabi
  tricore-tc18-unknown-rustauto-eabi
  rh850-g3m-unknown-rustauto-eabi
  rh850-g4mh-unknown-rustauto-eabi
)

BUNDLED_NOSTD_CARGO_DEMOS=(
  cargo-nostd-demo
  cargo-c-ffi-demo
  cargo-multicore-demo
)

BUNDLED_STD_CARGO_DEMOS=(
  cargo-std-demo
)

TOOLCHAIN_BINARIES=(
  rustc
  cargo
  clang
  clang++
  clangd
  clang-tidy
  bindgen
  cbindgen
  lld
  llvm-profdata
  llvm-cov
  rustauto-self-test
  rustauto-up
  rustauto-stack-analyzer
  rustauto-safety-check
  cargo-rustauto-cov
  cargo-rustauto-new
  rustauto-runner
  rustauto-image
  rustauto-size
  rustauto-prof
  rustauto-a2l
  clippy-driver
  cargo-clippy
  rustfmt
  cargo-fmt
  rust-analyzer-proc-macro-srv
  rust-gdb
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

verify_toolchain_binaries() {
  local bin_dir="$1"
  local context="${2:-}"
  local bin

  for bin in "${TOOLCHAIN_BINARIES[@]}"; do
    if [[ ! -x "${bin_dir}/${bin}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing executable ${bin_dir}/${bin}" >&2
      else
        echo "ERROR: missing required toolchain binary ${bin_dir}/${bin}." >&2
      fi
      return 1
    fi
  done
}

verify_helper_scripts() {
  local scripts_dir="$1"
  local context="${2:-}"
  local script

  for script in "${HELPER_SCRIPTS[@]}"; do
    if [[ ! -x "${scripts_dir}/${script}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing executable helper script ${scripts_dir}/${script}" >&2
      else
        echo "ERROR: missing required executable helper script ${scripts_dir}/${script}." >&2
      fi
      return 1
    fi
  done

  for script in "${HELPER_MODULES[@]}"; do
    if [[ ! -f "${scripts_dir}/${script}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing helper module ${scripts_dir}/${script}" >&2
      else
        echo "ERROR: missing required helper module ${scripts_dir}/${script}." >&2
      fi
      return 1
    fi
  done
}

verify_bundled_cargo_demos() {
  local examples_dir="$1"
  local context="${2:-}"
  local demo

  for demo in "${BUNDLED_NOSTD_CARGO_DEMOS[@]}" "${BUNDLED_STD_CARGO_DEMOS[@]}"; do
    if [[ ! -f "${examples_dir}/${demo}/Cargo.toml" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing bundled Cargo demo ${examples_dir}/${demo}/Cargo.toml" >&2
      else
        echo "ERROR: missing bundled Cargo demo ${examples_dir}/${demo}/Cargo.toml." >&2
      fi
      return 1
    fi
    if [[ ! -f "${examples_dir}/${demo}/rust-toolchain.toml" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing toolchain pin ${examples_dir}/${demo}/rust-toolchain.toml" >&2
      else
        echo "ERROR: missing toolchain pin ${examples_dir}/${demo}/rust-toolchain.toml." >&2
      fi
      return 1
    fi
  done
}

verify_toolchain_ide_assets() {
  local toolchain_dir="$1"
  local context="${2:-}"
  local proc_macro_srv="${toolchain_dir}/libexec/rust-analyzer-proc-macro-srv"
  local rust_src_root="${toolchain_dir}/lib/rustlib/src/rust/library"
  local req_src

  if [[ ! -x "${proc_macro_srv}" ]]; then
    if [[ -n "${context}" ]]; then
      echo "ERROR: ${context} missing executable ${proc_macro_srv}" >&2
    else
      echo "ERROR: missing required proc-macro server ${proc_macro_srv}." >&2
    fi
    return 1
  fi

  for req_src in core/src/lib.rs alloc/src/lib.rs std/src/lib.rs proc_macro/src/lib.rs; do
    if [[ ! -f "${rust_src_root}/${req_src}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing rust-src file ${rust_src_root}/${req_src}" >&2
      else
        echo "ERROR: missing required rust-src file ${rust_src_root}/${req_src}." >&2
      fi
      return 1
    fi
  done
}

verify_nostd_sysroot_dir() {
  local tgt="$1"
  local lib_dir="$2"
  local context="${3:-}"
  local req_lib

  for req_lib in libcore.rlib libcompiler_builtins.rlib liballoc.rlib libprofiler_builtins.rlib; do
    if [[ ! -f "${lib_dir}/${req_lib}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: missing ${lib_dir}/${req_lib} (${context})." >&2
      else
        echo "ERROR: missing ${lib_dir}/${req_lib}." >&2
      fi
      return 1
    fi
  done

  case "${tgt}" in
    tricore-*)
      if [[ ! -f "${lib_dir}/librustauto_tricore.rlib" ]]; then
        echo "ERROR: missing ${lib_dir}/librustauto_tricore.rlib; run 'make build-tricore-hal' first." >&2
        return 1
      fi
      ;;
    rh850-*)
      if [[ ! -f "${lib_dir}/librustauto_rh850.rlib" ]]; then
        echo "ERROR: missing ${lib_dir}/librustauto_rh850.rlib; run 'make build-rh850-hal' first." >&2
        return 1
      fi
      ;;
  esac
}

verify_std_sysroot_dir() {
  local tgt="$1"
  local lib_dir="$2"
  local context="${3:-}"

  if ! compgen -G "${lib_dir}/libstd*.rlib" >/dev/null; then
    if [[ -n "${context}" ]]; then
      echo "ERROR: missing std sysroot (libstd*.rlib) for ${tgt} in ${lib_dir} (${context}); run 'make build-std-sysroot' first." >&2
    else
      echo "ERROR: missing std sysroot (libstd*.rlib) for ${tgt} in ${lib_dir}; run 'make build-std-sysroot' first." >&2
    fi
    return 1
  fi
}

verify_share_assets() {
  local toolchain_dir="$1"
  local context="${2:-}"
  local share_dir="${toolchain_dir}/share/rustauto"
  local req_file

  for req_file in \
    bsp/common/tricore_startup.inc \
    bsp/common/rh850_startup.inc \
    bsp/common/lsl/arch_tricore.lsl \
    bsp/common/lsl/tc27x.lsl \
    bsp/common/lsl/tc3xx.lsl \
    bsp/common/lsl/tc37x.lsl \
    bsp/common/lsl/tc39x.lsl \
    bsp/common/lsl/tc4dx.lsl \
    bsp/tricore-tc3xx/start.s \
    bsp/tricore-tc3xx/memory.x \
    bsp/tricore-tc4xx/start.s \
    bsp/tricore-tc4xx/memory.x \
    bsp/rh850-u2x/start.s \
    bsp/rh850-u2x/memory.x \
    cmake/tricore-rustauto.cmake \
    cmake/rh850-rustauto.cmake \
    qualification/SAFETY_MANUAL.md \
    validation/val_fls_suite.rs \
    validation/val_fls_panic_abort.rs \
    validation/val_fls_stack_canary.rs \
    validation/val_compiler_builtins.rs \
    validation/val_core_alloc_suite.rs \
    validation/nostd_test_harness.rs \
    crates/rustauto-cc/Cargo.toml \
    crates/rustauto-bmhd/Cargo.toml \
    crates/rustauto-profile/Cargo.toml \
    crates/rustauto-tricore/Cargo.toml \
    crates/rustauto-rh850/Cargo.toml; do
    if [[ ! -f "${share_dir}/${req_file}" ]]; then
      if [[ -n "${context}" ]]; then
        echo "ERROR: ${context} missing staged share asset ${share_dir}/${req_file}" >&2
      else
        echo "ERROR: missing required staged share asset ${share_dir}/${req_file}." >&2
      fi
      return 1
    fi
  done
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

generate_sha256_manifest() {
  local target_dir="$1"
  local out_manifest="$2"
  local jobs
  jobs="$(resolve_parallel_jobs)" || return 1

  local expected_count
  expected_count="$(cd "${target_dir}" && find . -type f ! -name MANIFEST.sha256 -printf '.\n' | wc -l)"
  if (( expected_count == 0 )); then
    echo "ERROR: no files found to hash in ${target_dir}." >&2
    return 1
  fi

  local tmp_manifest
  tmp_manifest="$(mktemp)"
  if ! (
    cd "${target_dir}"
    find . -type f ! -name MANIFEST.sha256 -print0 \
      | xargs -0 -r -n 8 -P "${jobs}" sha256sum \
      | LC_ALL=C sort -k 2
  ) > "${tmp_manifest}"; then
    rm -f "${tmp_manifest}"
    return 1
  fi

  if [[ ! -s "${tmp_manifest}" ]]; then
    echo "ERROR: generated manifest ${out_manifest} is empty." >&2
    rm -f "${tmp_manifest}"
    return 1
  fi

  local actual_count
  actual_count="$(wc -l < "${tmp_manifest}")"
  if (( actual_count != expected_count )); then
    echo "ERROR: manifest entry count (${actual_count}) does not match staged file count (${expected_count}) in ${target_dir}." >&2
    rm -f "${tmp_manifest}"
    return 1
  fi

  mv -f "${tmp_manifest}" "${out_manifest}"
}

clone_archive_dir() {
  local src_dir="$1"
  local dst_dir="$2"

  rm -rf "${dst_dir}"
  if ! cp -al "${src_dir}" "${dst_dir}" 2>/dev/null; then
    rm -rf "${dst_dir}"
    cp -a "${src_dir}" "${dst_dir}"
  fi
}

patch_sha256_manifest() {
  local target_dir="$1"
  local manifest_path="$2"
  shift 2

  if [[ ! -f "${manifest_path}" || ! -s "${manifest_path}" ]]; then
    echo "ERROR: manifest file missing or empty: ${manifest_path}." >&2
    return 1
  fi
  if (( $# == 0 )); then
    echo "ERROR: patch_sha256_manifest requires at least one relative file path." >&2
    return 1
  fi

  local orig_count
  orig_count="$(wc -l < "${manifest_path}")"

  local tmp_updates tmp_manifest
  tmp_updates="$(mktemp)"
  tmp_manifest="$(mktemp)"

  local rel_path normalized
  local normalized_paths=()
  for rel_path in "$@"; do
    normalized="./${rel_path#./}"
    if [[ ! -f "${target_dir}/${normalized}" ]]; then
      echo "ERROR: file to patch in manifest not found: ${target_dir}/${normalized}." >&2
      rm -f "${tmp_updates}" "${tmp_manifest}"
      return 1
    fi
    normalized_paths+=("${normalized}")
  done

  if ! (cd "${target_dir}" && sha256sum "${normalized_paths[@]}") > "${tmp_updates}"; then
    rm -f "${tmp_updates}" "${tmp_manifest}"
    return 1
  fi

  if ! awk -v updates_file="${tmp_updates}" '
    BEGIN {
      while ((getline line < updates_file) > 0) {
        idx = index(line, "  ")
        if (idx > 0) {
          key = substr(line, idx + 2)
          repl[key] = line
          seen[key] = 0
        }
      }
      close(updates_file)
    }
    {
      idx = index($0, "  ")
      if (idx > 0) {
        key = substr($0, idx + 2)
        if (key in repl) {
          print repl[key]
          seen[key] = 1
          next
        }
      }
      print $0
    }
    END {
      for (k in repl) {
        if (!seen[k]) {
          printf "ERROR: manifest entry not found for %s\n", k > "/dev/stderr"
          exit 1
        }
      }
    }
  ' "${manifest_path}" > "${tmp_manifest}"; then
    rm -f "${tmp_updates}" "${tmp_manifest}"
    return 1
  fi

  local new_count
  new_count="$(wc -l < "${tmp_manifest}")"
  if (( new_count != orig_count )); then
    echo "ERROR: patched manifest line count (${new_count}) does not match original (${orig_count})." >&2
    rm -f "${tmp_updates}" "${tmp_manifest}"
    return 1
  fi

  rm -f "${tmp_updates}" "${manifest_path}"
  mv -f "${tmp_manifest}" "${manifest_path}"
}

verify_toolchain_ffi_libs() {
  local toolchain_dir="$1"
  local context="${2:-}"
  local libclang_so="${toolchain_dir}/lib/libclang.so"

  if [[ ! -f "${libclang_so}" ]]; then
    if [[ -n "${context}" ]]; then
      echo "ERROR: ${context} missing target-aware shared library ${libclang_so}" >&2
    else
      echo "ERROR: missing required target-aware shared library ${libclang_so}." >&2
    fi
    return 1
  fi
}

verify_toolchain_layout() {
  local toolchain_dir="$1"
  local sysroot_dir="${2:-}"
  local tgt

  verify_toolchain_binaries "${toolchain_dir}/bin" || return 1
  verify_toolchain_ffi_libs "${toolchain_dir}" || return 1
  verify_toolchain_ide_assets "${toolchain_dir}" || return 1
  verify_share_assets "${toolchain_dir}" || return 1

  for tgt in "${NOSTD_TARGETS[@]}"; do
    verify_nostd_sysroot_dir "${tgt}" "${toolchain_dir}/lib/rustlib/${tgt}/lib" || return 1
    if [[ -n "${sysroot_dir}" ]]; then
      verify_nostd_sysroot_dir "${tgt}" "${sysroot_dir}/${tgt}" || return 1
    fi
  done

  for tgt in "${STD_TARGETS[@]}"; do
    verify_std_sysroot_dir "${tgt}" "${toolchain_dir}/lib/rustlib/${tgt}/lib" || return 1
    if [[ -n "${sysroot_dir}" ]]; then
      verify_std_sysroot_dir "${tgt}" "${sysroot_dir}/${tgt}" || return 1
    fi
  done
}
