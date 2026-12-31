# Reusable CMake helper to build and link #![no_std] Rust staticlib archives
# (with optional cbindgen header generation and cross-language ThinLTO).
#
# Automatically included by cmake/tricore-rustauto.cmake and cmake/rh850-rustauto.cmake.
#
# Usage:
#   rustauto_add_rust_staticlib(rust_dsp
#     CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/rust_dsp"
#     HEADER "rust_dsp.h"
#     CBINDGEN_CONFIG "${CMAKE_CURRENT_SOURCE_DIR}/rust_dsp/cbindgen.toml"
#     THIN_LTO
#   )
#   target_link_libraries(my_firmware.elf PRIVATE rust_dsp)
#
# Workspace member mode:
#   rustauto_add_rust_staticlib(rust_dsp
#     MANIFEST_PATH "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml"
#     PACKAGE rust_dsp
#     HEADER "rust_dsp.h"
#     # Optional explicit override (otherwise resolved via `cargo metadata`):
#     # PACKAGE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/crates/rust_dsp"
#   )
#
# Single-file rustc mode (without Cargo):
#   rustauto_add_rust_staticlib(rust_atomic64
#     SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/atomic64.rs"
#     CRATE_NAME rustauto_atomic64
#   )

include_guard()

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-common.cmake")

set(_RUSTAUTO_CARGO_BUILD_SCRIPT "${CMAKE_CURRENT_LIST_DIR}/rustauto-cargo-build.cmake")

function(rustauto_resolve_rust_target OUT_VAR)
  set(options "")
  set(oneValueArgs ABI PROCESSOR CPU)
  set(multiValueArgs "")
  cmake_parse_arguments(_rart "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(_rart_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_resolve_rust_target(): unexpected argument(s): ${_rart_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(_rart_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_resolve_rust_target(): missing value(s) for keyword(s): ${_rart_KEYWORDS_MISSING_VALUES}"
    )
  endif()

  if(_rart_PROCESSOR)
    set(_proc "${_rart_PROCESSOR}")
  else()
    set(_proc "${CMAKE_SYSTEM_PROCESSOR}")
  endif()

  if(_rart_CPU)
    set(_cpu "${_rart_CPU}")
  else()
    set(_cpu "${RUSTAUTO_CPU}")
  endif()

  if(_rart_ABI)
    set(_abi "${_rart_ABI}")
  elseif(DEFINED RUSTAUTO_ABI AND NOT "${RUSTAUTO_ABI}" STREQUAL "")
    set(_abi "${RUSTAUTO_ABI}")
  else()
    set(_abi "eabi")
  endif()

  if(NOT "${_abi}" STREQUAL "eabi" AND NOT "${_abi}" STREQUAL "ccrh")
    message(FATAL_ERROR
      "rustauto_resolve_rust_target(): unsupported ABI '${_abi}' (expected 'eabi' or 'ccrh')."
    )
  endif()

  set(_triple "")
  if("${_proc}" STREQUAL "tricore")
    if(NOT "${_abi}" STREQUAL "eabi")
      message(FATAL_ERROR
        "rustauto_resolve_rust_target(): ABI '${_abi}' is not supported for TriCore (use 'eabi')."
      )
    endif()
    if("${_cpu}" STREQUAL "tc27x" OR "${_cpu}" STREQUAL "tc37x" OR "${_cpu}" STREQUAL "tc39x")
      set(_triple "tricore-tc162-unknown-none-eabi")
    elseif("${_cpu}" STREQUAL "tc49x" OR "${_cpu}" STREQUAL "tc4dx")
      set(_triple "tricore-tc18-unknown-none-eabi")
    else()
      message(FATAL_ERROR
        "rustauto_resolve_rust_target(): unsupported TriCore RUSTAUTO_CPU='${_cpu}'. "
        "Supported values: tc27x, tc37x, tc39x, tc49x, tc4dx."
      )
    endif()
  elseif("${_proc}" STREQUAL "rh850")
    if("${_cpu}" STREQUAL "rh850g3m" OR "${_cpu}" STREQUAL "rh850g3kh")
      set(_triple "rh850-g3m-unknown-none-${_abi}")
    elseif("${_cpu}" STREQUAL "rh850g4mh" OR "${_cpu}" STREQUAL "rh850g4mh-fxu")
      set(_triple "rh850-g4mh-unknown-none-${_abi}")
    else()
      message(FATAL_ERROR
        "rustauto_resolve_rust_target(): unsupported RH850 RUSTAUTO_CPU='${_cpu}'. "
        "Supported values: rh850g3m, rh850g3kh, rh850g4mh, rh850g4mh-fxu."
      )
    endif()
  else()
    message(FATAL_ERROR
      "rustauto_resolve_rust_target(): unsupported CMAKE_SYSTEM_PROCESSOR='${_proc}'. "
      "Expected 'tricore' or 'rh850', or pass an explicit TARGET <triple> to rustauto_add_rust_staticlib()."
    )
  endif()

  set("${OUT_VAR}" "${_triple}" PARENT_SCOPE)
endfunction()

function(rustauto_add_rust_staticlib TARGET_NAME)
  set(options THIN_LTO OFFLINE NO_DEBUG)
  set(oneValueArgs
    CRATE_DIR
    MANIFEST_PATH
    PACKAGE
    PACKAGE_DIR
    SOURCE
    CRATE_NAME
    TARGET
    ABI
    PROFILE
    HEADER
    CBINDGEN_CONFIG
    INCLUDE_DIR
    OUTPUT_DIR
  )
  set(multiValueArgs CARGO_ARGS RUSTFLAGS DEPENDS)
  cmake_parse_arguments(RARS "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(RARS_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): unexpected or unrecognized argument(s): ${RARS_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(RARS_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): missing value(s) for keyword(s): ${RARS_KEYWORDS_MISSING_VALUES}"
    )
  endif()

  set(_has_cargo FALSE)
  if(RARS_CRATE_DIR OR RARS_MANIFEST_PATH)
    set(_has_cargo TRUE)
  endif()

  if(_has_cargo AND RARS_SOURCE)
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): specify either CRATE_DIR/MANIFEST_PATH or SOURCE, not both."
    )
  endif()
  if(NOT _has_cargo AND NOT RARS_SOURCE)
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): requires either CRATE_DIR, MANIFEST_PATH, or SOURCE."
    )
  endif()
  if(NOT _has_cargo AND (RARS_PACKAGE OR RARS_PACKAGE_DIR))
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): PACKAGE and PACKAGE_DIR are only valid with CRATE_DIR or MANIFEST_PATH (not SOURCE)."
    )
  endif()

  set(_toolchain_abi "")
  if(DEFINED RUSTAUTO_ABI AND NOT "${RUSTAUTO_ABI}" STREQUAL "")
    set(_toolchain_abi "${RUSTAUTO_ABI}")
  endif()

  if(RARS_ABI AND _toolchain_abi AND NOT "${RARS_ABI}" STREQUAL "${_toolchain_abi}")
    message(FATAL_ERROR
      "rustauto_add_rust_staticlib(${TARGET_NAME}): ABI '${RARS_ABI}' conflicts with "
      "toolchain RUSTAUTO_ABI='${_toolchain_abi}'. Pass -DRUSTAUTO_ABI=${RARS_ABI} when "
      "configuring CMake or omit/align the ABI argument so C/C++ and Rust targets use the same ABI."
    )
  endif()

  set(_resolved_abi "")
  if(RARS_TARGET)
    set(_rust_triple "${RARS_TARGET}")
    if("${RARS_TARGET}" MATCHES "-ccrh$")
      set(_resolved_abi "ccrh")
    elseif("${RARS_TARGET}" MATCHES "-eabi$")
      set(_resolved_abi "eabi")
    endif()
    if(RARS_ABI AND _resolved_abi AND NOT "${RARS_ABI}" STREQUAL "${_resolved_abi}")
      message(FATAL_ERROR
        "rustauto_add_rust_staticlib(${TARGET_NAME}): ABI '${RARS_ABI}' conflicts with "
        "TARGET '${RARS_TARGET}' (ABI '${_resolved_abi}')."
      )
    endif()
    if(_resolved_abi AND _toolchain_abi AND NOT "${_resolved_abi}" STREQUAL "${_toolchain_abi}")
      message(FATAL_ERROR
        "rustauto_add_rust_staticlib(${TARGET_NAME}): TARGET '${RARS_TARGET}' (ABI '${_resolved_abi}') "
        "conflicts with toolchain RUSTAUTO_ABI='${_toolchain_abi}'. Pass -DRUSTAUTO_ABI=${_resolved_abi} "
        "when configuring CMake or select a matching TARGET so C/C++ and Rust targets use the same ABI."
      )
    endif()
  else()
    if(RARS_ABI)
      rustauto_resolve_rust_target(_rust_triple ABI "${RARS_ABI}")
      set(_resolved_abi "${RARS_ABI}")
    else()
      rustauto_resolve_rust_target(_rust_triple)
      if(_toolchain_abi)
        set(_resolved_abi "${_toolchain_abi}")
      else()
        set(_resolved_abi "eabi")
      endif()
    endif()
  endif()

  _rustauto_find_tool(_ra_rustc
    CACHE_VAR RUSTAUTO_RUSTC
    EXECUTABLE rustc
    DOC "RustAuto rustc compiler"
    CHECK_DIRECT_PATHS
    INVALID_CACHE_HINT "Point -DRUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary."
    INVALID_ENV_HINT "Point RUSTAUTO_RUSTC or -DRUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary."
    INVALID_ENV_DIR_HINT "Point RUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary or bin directory."
    NOT_FOUND_MESSAGE "Could not locate RustAuto rustc: RUSTAUTO_TOOLCHAIN_DIR is not set and RUSTAUTO_RUSTC was not provided. Set -DRUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain or -DRUSTAUTO_RUSTC=/path/to/rustc (or export RUSTAUTO_RUSTC)."
  )

  if(RARS_CRATE_NAME)
    set(_crate_name "${RARS_CRATE_NAME}")
  elseif(RARS_PACKAGE)
    string(REPLACE "-" "_" _crate_name "${RARS_PACKAGE}")
  else()
    string(REPLACE "-" "_" _crate_name "${TARGET_NAME}")
  endif()

  if(RARS_OUTPUT_DIR)
    get_filename_component(_out_dir "${RARS_OUTPUT_DIR}" ABSOLUTE)
  else()
    set(_out_dir "${CMAKE_CURRENT_BINARY_DIR}/rustauto_staticlib/${TARGET_NAME}")
  endif()

  if(RARS_INCLUDE_DIR)
    get_filename_component(_include_dir "${RARS_INCLUDE_DIR}" ABSOLUTE)
  else()
    set(_include_dir "${_out_dir}/include")
  endif()
  file(MAKE_DIRECTORY "${_out_dir}")
  file(MAKE_DIRECTORY "${_include_dir}")

  rustauto_resolve_safety_check(
    _ra_safety_check_enabled
    _ra_safety_check_explicit
    _ra_safety_check_source
  )
  set(_ra_safety_check "")
  if(_ra_safety_check_enabled
     AND DEFINED RUSTAUTO_TOOLCHAIN_DIR
     AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    set(_ra_safety_check_cand "${RUSTAUTO_TOOLCHAIN_DIR}/bin/rustauto-safety-check")
    if(EXISTS "${_ra_safety_check_cand}" AND NOT IS_DIRECTORY "${_ra_safety_check_cand}")
      set(_ra_safety_check "${_ra_safety_check_cand}")
    elseif(_ra_safety_check_explicit)
      message(FATAL_ERROR
        "Safety-check enforcement was explicitly enabled via ${_ra_safety_check_source}, "
        "but required launcher binary '${_ra_safety_check_cand}' was not found. "
        "Install 'rustauto-safety-check' into '${RUSTAUTO_TOOLCHAIN_DIR}/bin' or pass "
        "-DRUSTAUTO_SAFETY_CHECK=OFF (or RUSTAUTO_SAFETY_CHECK=0) to opt out."
      )
    endif()
  endif()

  set(_has_explicit_target_cpu FALSE)
  set(_has_explicit_emit_stack_sizes FALSE)
  set(_has_explicit_remap_path_prefix FALSE)
  set(_prev_flag "")
  foreach(_flag IN LISTS RARS_RUSTFLAGS)
    if(_flag MATCHES "(^|[[:space:]]|-C)target-cpu=")
      set(_has_explicit_target_cpu TRUE)
    endif()
    if(_flag MATCHES "(^|[ \t\r\n])-Z[ \t\r\n]*emit(-|_)stack(-|_)sizes($|[ \t\r\n])"
       OR (_prev_flag STREQUAL "-Z" AND _flag MATCHES "^emit(-|_)stack(-|_)sizes$"))
      set(_has_explicit_emit_stack_sizes TRUE)
    endif()
    if(_flag MATCHES "(^|[ \t\r\n])--remap-path-prefix(=|$|[ \t\r\n])")
      set(_has_explicit_remap_path_prefix TRUE)
    endif()
    set(_prev_flag "${_flag}")
  endforeach()

  set(_ra_target_cpu "")
  if(DEFINED RUSTAUTO_CPU AND NOT "${RUSTAUTO_CPU}" STREQUAL "" AND NOT _has_explicit_target_cpu)
    set(_ra_target_cpu "${RUSTAUTO_CPU}")
  endif()

  if(NOT _has_explicit_emit_stack_sizes)
    set(_ra_emit_stack_sizes "ON")
  else()
    set(_ra_emit_stack_sizes "OFF")
  endif()

  set(_ra_remap_path_prefix "")
  if(CMAKE_SOURCE_DIR AND NOT _has_explicit_remap_path_prefix)
    set(_ra_remap_path_prefix "${CMAKE_SOURCE_DIR}=/src")
  endif()

  set(_helper_rustflags "")
  if(RARS_THIN_LTO)
    list(APPEND _helper_rustflags "-C" "linker-plugin-lto" "-C" "lto=thin")
  endif()
  if(RARS_RUSTFLAGS)
    list(APPEND _helper_rustflags ${RARS_RUSTFLAGS})
  endif()

  set(_ra_cbindgen "")
  set(_header_path "")
  set(_cb_cfg "")
  if(RARS_HEADER)
    _rustauto_find_tool(_ra_cbindgen
      CACHE_VAR RUSTAUTO_CBINDGEN
      EXECUTABLE cbindgen
      DOC "cbindgen header generator"
      CHECK_DIRECT_PATHS
      ALLOW_PATH_FALLBACK
      INVALID_CACHE_HINT "Re-install a complete RustAuto toolchain containing bin/cbindgen or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen."
      INVALID_ENV_HINT "Re-install a complete RustAuto toolchain containing bin/cbindgen or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen."
      INVALID_ENV_DIR_HINT "Point RUSTAUTO_CBINDGEN to the cbindgen binary or a directory containing cbindgen."
      NOT_FOUND_MESSAGE "cbindgen not found in RUSTAUTO_TOOLCHAIN_DIR/bin or PATH, but HEADER generation was requested in rustauto_add_rust_staticlib(). Re-install a complete RustAuto toolchain bundle containing bin/cbindgen or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen (or export RUSTAUTO_CBINDGEN)."
    )

    if(IS_ABSOLUTE "${RARS_HEADER}")
      set(_header_path "${RARS_HEADER}")
      get_filename_component(_header_dir "${_header_path}" DIRECTORY)
      file(MAKE_DIRECTORY "${_header_dir}")
      set(_include_dir "${_header_dir}")
    else()
      set(_header_path "${_include_dir}/${RARS_HEADER}")
      get_filename_component(_header_parent "${_header_path}" DIRECTORY)
      file(MAKE_DIRECTORY "${_header_parent}")
    endif()

    if(RARS_CBINDGEN_CONFIG)
      get_filename_component(_cb_cfg "${RARS_CBINDGEN_CONFIG}" ABSOLUTE)
      if(NOT EXISTS "${_cb_cfg}")
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): CBINDGEN_CONFIG not found at '${_cb_cfg}'."
        )
      endif()
    endif()
  endif()

  set(_build_depends ${RARS_DEPENDS})
  string(TOUPPER "${CMAKE_BUILD_TYPE}" _build_type_upper)

  if(_has_cargo)
    _rustauto_find_tool(_ra_cargo
      CACHE_VAR RUSTAUTO_CARGO
      EXECUTABLE cargo
      DOC "RustAuto cargo driver"
      CHECK_DIRECT_PATHS
      ALLOW_PATH_FALLBACK
      INVALID_ENV_HINT "Install cargo or set -DRUSTAUTO_CARGO=/path/to/cargo."
      NOT_FOUND_MESSAGE "cargo not found. Install cargo or set -DRUSTAUTO_CARGO=/path/to/cargo (or export RUSTAUTO_CARGO)."
    )

    if(RARS_MANIFEST_PATH)
      get_filename_component(_manifest "${RARS_MANIFEST_PATH}" ABSOLUTE)
      get_filename_component(_crate_dir "${_manifest}" DIRECTORY)
    else()
      get_filename_component(_crate_dir "${RARS_CRATE_DIR}" ABSOLUTE)
      set(_manifest "${_crate_dir}/Cargo.toml")
    endif()

    if(NOT EXISTS "${_manifest}")
      message(FATAL_ERROR
        "rustauto_add_rust_staticlib(${TARGET_NAME}): Cargo manifest not found at '${_manifest}'."
      )
    endif()

    set(_cbindgen_input_dir "${_crate_dir}")
    if(RARS_PACKAGE_DIR)
      get_filename_component(_cbindgen_input_dir "${RARS_PACKAGE_DIR}" ABSOLUTE)
      if(NOT IS_DIRECTORY "${_cbindgen_input_dir}" OR NOT EXISTS "${_cbindgen_input_dir}/Cargo.toml")
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): PACKAGE_DIR '${_cbindgen_input_dir}' must be an existing directory containing Cargo.toml."
        )
      endif()
    elseif(RARS_PACKAGE AND RARS_HEADER)
      set(_meta_cmd
        "${_ra_cargo}" "metadata"
        "--no-deps"
        "--format-version" "1"
        "--manifest-path" "${_manifest}"
      )
      if(RARS_OFFLINE)
        list(APPEND _meta_cmd "--offline")
      endif()
      execute_process(
        COMMAND "${CMAKE_COMMAND}" -E env "RUSTC=${_ra_rustc}" ${_meta_cmd}
        WORKING_DIRECTORY "${_crate_dir}"
        OUTPUT_VARIABLE _cargo_meta_json
        ERROR_VARIABLE _cargo_meta_err
        RESULT_VARIABLE _cargo_meta_rc
      )
      if(NOT _cargo_meta_rc EQUAL 0)
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): failed to resolve member crate directory for "
          "PACKAGE '${RARS_PACKAGE}' from '${_manifest}' via 'cargo metadata' (exit code ${_cargo_meta_rc}). "
          "Pass PACKAGE_DIR <dir> explicitly or verify the Cargo workspace manifest.\n${_cargo_meta_err}"
        )
      endif()
      string(JSON _pkg_count ERROR_VARIABLE _json_err LENGTH "${_cargo_meta_json}" "packages")
      if(_json_err)
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): failed to parse 'cargo metadata' JSON for "
          "PACKAGE '${RARS_PACKAGE}' from '${_manifest}': ${_json_err}. Pass PACKAGE_DIR <dir> explicitly."
        )
      endif()
      set(_resolved_pkg_dir "")
      if(_pkg_count GREATER 0)
        math(EXPR _pkg_last "${_pkg_count} - 1")
        foreach(_pkg_idx RANGE 0 ${_pkg_last})
          string(JSON _pkg_name ERROR_VARIABLE _name_err GET "${_cargo_meta_json}" "packages" ${_pkg_idx} "name")
          if(NOT _name_err AND "${_pkg_name}" STREQUAL "${RARS_PACKAGE}")
            string(JSON _pkg_manifest ERROR_VARIABLE _mp_err GET "${_cargo_meta_json}" "packages" ${_pkg_idx} "manifest_path")
            if(NOT _mp_err AND NOT "${_pkg_manifest}" STREQUAL "")
              get_filename_component(_resolved_pkg_dir "${_pkg_manifest}" DIRECTORY)
            endif()
            break()
          endif()
        endforeach()
      endif()
      if("${_resolved_pkg_dir}" STREQUAL "" OR NOT IS_DIRECTORY "${_resolved_pkg_dir}")
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): PACKAGE '${RARS_PACKAGE}' was not found in "
          "Cargo workspace metadata for '${_manifest}'. Verify the package name or pass PACKAGE_DIR <dir> explicitly."
        )
      endif()
      set(_cbindgen_input_dir "${_resolved_pkg_dir}")
    endif()

    set(_ra_opt_level "")
    set(_ra_overflow_checks "")
    set(_ra_panic "")
    if(RARS_PROFILE)
      set(_profile "${RARS_PROFILE}")
    elseif("${_build_type_upper}" STREQUAL "" OR "${_build_type_upper}" STREQUAL "DEBUG")
      set(_profile "dev")
      set(_ra_opt_level "0")
      set(_ra_overflow_checks "true")
      set(_ra_panic "abort")
    elseif("${_build_type_upper}" STREQUAL "MINSIZEREL")
      set(_profile "release")
      set(_ra_opt_level "z")
      set(_ra_overflow_checks "true")
      set(_ra_panic "abort")
    else()
      set(_profile "release")
      set(_ra_opt_level "2")
      set(_ra_overflow_checks "true")
      set(_ra_panic "abort")
    endif()

    if("${_profile}" STREQUAL "dev" OR "${_profile}" STREQUAL "debug")
      set(_profile_dir "debug")
      set(_cargo_profile_name "dev")
    elseif("${_profile}" STREQUAL "release")
      set(_profile_dir "release")
      set(_cargo_profile_name "release")
    else()
      set(_profile_dir "${_profile}")
      set(_cargo_profile_name "${_profile}")
    endif()

    set(_cargo_target_dir "${_out_dir}/target")
    set(_cargo_archive_path "${_cargo_target_dir}/${_rust_triple}/${_profile_dir}/lib${_crate_name}.a")
    set(_archive_path "${_out_dir}/lib${_crate_name}.a")

    if(NOT RARS_NO_DEBUG)
      set(_ra_debuginfo "ON")
    else()
      set(_ra_debuginfo "OFF")
    endif()

    if(RARS_OFFLINE)
      set(_ra_offline "ON")
    else()
      set(_ra_offline "OFF")
    endif()

    string(JOIN ";" _rustflags_arg ${_helper_rustflags})
    string(JOIN ";" _cargo_args_arg ${RARS_CARGO_ARGS})

    set(_cargo_byproducts "${_archive_path}")
    set(_cargo_cbindgen_args "")
    if(RARS_HEADER)
      set(_temp_header_path "${_out_dir}/cbindgen.tmp.h")
      list(APPEND _cargo_byproducts "${_header_path}")
      if(NOT "${_cb_cfg}" STREQUAL "")
        list(APPEND _build_depends "${_cb_cfg}")
      endif()
      list(APPEND _cargo_cbindgen_args
        "-DRA_CBINDGEN=${_ra_cbindgen}"
        "-DRA_CBINDGEN_CONFIG=${_cb_cfg}"
        "-DRA_CBINDGEN_INPUT=${_cbindgen_input_dir}"
        "-DRA_TEMP_HEADER=${_temp_header_path}"
        "-DRA_STAGED_HEADER=${_header_path}"
      )
    endif()

    add_custom_target("${TARGET_NAME}_rustauto_cargo"
      COMMAND "${CMAKE_COMMAND}"
        "-DRA_CARGO=${_ra_cargo}"
        "-DRA_RUSTC=${_ra_rustc}"
        "-DRA_SAFETY_CHECK=${_ra_safety_check}"
        "-DRA_MANIFEST=${_manifest}"
        "-DRA_PACKAGE=${RARS_PACKAGE}"
        "-DRA_TARGET=${_rust_triple}"
        "-DRA_TARGET_DIR=${_cargo_target_dir}"
        "-DRA_WORKING_DIR=${_crate_dir}"
        "-DRA_PROFILE=${_profile}"
        "-DRA_PROFILE_NAME=${_cargo_profile_name}"
        "-DRA_OPT_LEVEL=${_ra_opt_level}"
        "-DRA_OVERFLOW_CHECKS=${_ra_overflow_checks}"
        "-DRA_PANIC=${_ra_panic}"
        "-DRA_DEBUGINFO=${_ra_debuginfo}"
        "-DRA_OFFLINE=${_ra_offline}"
        "-DRA_TARGET_CPU=${_ra_target_cpu}"
        "-DRA_EMIT_STACK_SIZES=${_ra_emit_stack_sizes}"
        "-DRA_REMAP_PATH_PREFIX=${_ra_remap_path_prefix}"
        "-DRA_RUSTFLAGS=${_rustflags_arg}"
        "-DRA_CARGO_ARGS=${_cargo_args_arg}"
        "-DRA_CARGO_ARCHIVE=${_cargo_archive_path}"
        "-DRA_STAGED_ARCHIVE=${_archive_path}"
        ${_cargo_cbindgen_args}
        -P "${_RUSTAUTO_CARGO_BUILD_SCRIPT}"
      DEPENDS ${_build_depends}
      BYPRODUCTS ${_cargo_byproducts}
      WORKING_DIRECTORY "${_crate_dir}"
      COMMENT "Building Rust staticlib ${TARGET_NAME} (${_rust_triple})"
      VERBATIM
    )
    set(_target_outputs "")
  else()
    get_filename_component(_source_abs "${RARS_SOURCE}" ABSOLUTE)
    get_filename_component(_crate_dir "${_source_abs}" DIRECTORY)
    if(NOT EXISTS "${_source_abs}")
      message(FATAL_ERROR
        "rustauto_add_rust_staticlib(${TARGET_NAME}): Rust source not found at '${_source_abs}'."
      )
    endif()

    set(_archive_path "${_out_dir}/lib${_crate_name}.a")
    list(APPEND _build_depends "${_source_abs}")

    set(_rustc_cmd "")
    if(NOT "${_ra_safety_check}" STREQUAL "")
      list(APPEND _rustc_cmd "${_ra_safety_check}")
    endif()
    list(APPEND _rustc_cmd
      "${_ra_rustc}"
      "--target" "${_rust_triple}"
      "--edition" "2024"
      "--crate-name" "${_crate_name}"
      "--crate-type" "staticlib"
      "-C" "panic=abort"
      "-C" "overflow-checks=yes"
    )
    if(RARS_PROFILE)
      if("${RARS_PROFILE}" STREQUAL "dev" OR "${RARS_PROFILE}" STREQUAL "debug")
        list(APPEND _rustc_cmd "-C" "opt-level=0")
      else()
        list(APPEND _rustc_cmd "-C" "opt-level=2")
      endif()
    elseif("${_build_type_upper}" STREQUAL "" OR "${_build_type_upper}" STREQUAL "DEBUG")
      list(APPEND _rustc_cmd "-C" "opt-level=0")
    elseif("${_build_type_upper}" STREQUAL "MINSIZEREL")
      list(APPEND _rustc_cmd "-C" "opt-level=z")
    else()
      list(APPEND _rustc_cmd "-C" "opt-level=2")
    endif()
    if(NOT RARS_NO_DEBUG)
      list(APPEND _rustc_cmd "-C" "debuginfo=2")
    endif()
    if(NOT "${_ra_target_cpu}" STREQUAL "")
      list(APPEND _rustc_cmd "-C" "target-cpu=${_ra_target_cpu}")
    endif()
    if(_ra_emit_stack_sizes)
      list(APPEND _rustc_cmd "-Z" "emit-stack-sizes")
    endif()
    if(NOT "${_ra_remap_path_prefix}" STREQUAL "")
      list(APPEND _rustc_cmd "--remap-path-prefix=${_ra_remap_path_prefix}")
    endif()
    if(_helper_rustflags)
      list(APPEND _rustc_cmd ${_helper_rustflags})
    endif()
    list(APPEND _rustc_cmd "${_source_abs}" "-o" "${_archive_path}")

    add_custom_command(
      OUTPUT "${_archive_path}"
      COMMAND ${_rustc_cmd}
      DEPENDS ${_build_depends}
      WORKING_DIRECTORY "${_crate_dir}"
      COMMENT "Compiling Rust staticlib ${TARGET_NAME} (${_rust_triple})"
      VERBATIM
    )
    set(_target_outputs "${_archive_path}")

    if(RARS_HEADER)
      set(_cbindgen_cmd "${_ra_cbindgen}" "--lang" "c")
      set(_header_depends ${_build_depends})
      if(NOT "${_cb_cfg}" STREQUAL "")
        list(APPEND _cbindgen_cmd "--config" "${_cb_cfg}")
        list(APPEND _header_depends "${_cb_cfg}")
      endif()
      list(APPEND _cbindgen_cmd "--output" "${_header_path}" "${_source_abs}")

      add_custom_command(
        OUTPUT "${_header_path}"
        COMMAND ${_cbindgen_cmd}
        DEPENDS ${_header_depends}
        WORKING_DIRECTORY "${_crate_dir}"
        COMMENT "Generating C header ${RARS_HEADER} for ${TARGET_NAME} via cbindgen"
        VERBATIM
      )
      list(APPEND _target_outputs "${_header_path}")
    endif()
  endif()

  add_custom_target("${TARGET_NAME}_rustauto_build"
    DEPENDS ${_target_outputs}
  )
  if(_has_cargo)
    add_dependencies("${TARGET_NAME}_rustauto_build" "${TARGET_NAME}_rustauto_cargo")
  endif()

  add_library("${TARGET_NAME}" STATIC IMPORTED GLOBAL)
  add_dependencies("${TARGET_NAME}" "${TARGET_NAME}_rustauto_build")
  set_target_properties("${TARGET_NAME}" PROPERTIES
    IMPORTED_LOCATION "${_archive_path}"
    INTERFACE_INCLUDE_DIRECTORIES "${_include_dir}"
  )

  if(RARS_THIN_LTO)
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY INTERFACE_COMPILE_OPTIONS "-flto=thin")
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY INTERFACE_LINK_OPTIONS "-flto=thin")
  endif()
  if("${_resolved_abi}" STREQUAL "ccrh")
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY INTERFACE_COMPILE_OPTIONS "-mabi=ccrh")
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY INTERFACE_LINK_OPTIONS "-mabi=ccrh")
  endif()
endfunction()
