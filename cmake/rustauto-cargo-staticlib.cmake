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
# Single-file rustc mode (without Cargo):
#   rustauto_add_rust_staticlib(rust_atomic64
#     SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/atomic64.rs"
#     CRATE_NAME rustauto_atomic64
#   )

include_guard()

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

function(_rustauto_find_rustc OUT_VAR)
  if(DEFINED RUSTAUTO_RUSTC AND NOT "${RUSTAUTO_RUSTC}" STREQUAL "")
    if(NOT EXISTS "${RUSTAUTO_RUSTC}" OR IS_DIRECTORY "${RUSTAUTO_RUSTC}")
      message(FATAL_ERROR
        "Invalid RUSTAUTO_RUSTC='${RUSTAUTO_RUSTC}': file does not exist. "
        "Point -DRUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary."
      )
    endif()
    set("${OUT_VAR}" "${RUSTAUTO_RUSTC}" PARENT_SCOPE)
    return()
  endif()

  if(DEFINED ENV{RUSTAUTO_RUSTC} AND NOT "$ENV{RUSTAUTO_RUSTC}" STREQUAL "")
    set(_env_rustc "$ENV{RUSTAUTO_RUSTC}")
    if(EXISTS "${_env_rustc}" AND NOT IS_DIRECTORY "${_env_rustc}")
      get_filename_component(_env_abs "${_env_rustc}" ABSOLUTE)
      set(RUSTAUTO_RUSTC "${_env_abs}" CACHE FILEPATH "RustAuto rustc compiler")
      set("${OUT_VAR}" "${_env_abs}" PARENT_SCOPE)
      return()
    elseif(IS_DIRECTORY "${_env_rustc}")
      set(_env_cand "${_env_rustc}/rustc")
      if(EXISTS "${_env_cand}" AND NOT IS_DIRECTORY "${_env_cand}")
        get_filename_component(_env_abs "${_env_cand}" ABSOLUTE)
        set(RUSTAUTO_RUSTC "${_env_abs}" CACHE FILEPATH "RustAuto rustc compiler")
        set("${OUT_VAR}" "${_env_abs}" PARENT_SCOPE)
        return()
      endif()
      message(FATAL_ERROR
        "Invalid ENV{RUSTAUTO_RUSTC}='${_env_rustc}': directory does not contain 'rustc'. "
        "Point RUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary or bin directory."
      )
    else()
      message(FATAL_ERROR
        "Invalid ENV{RUSTAUTO_RUSTC}='${_env_rustc}': path does not exist. "
        "Point RUSTAUTO_RUSTC or -DRUSTAUTO_RUSTC to the RustAuto toolchain's rustc binary."
      )
    endif()
  endif()

  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    set(_cand "${RUSTAUTO_TOOLCHAIN_DIR}/bin/rustc")
    if(EXISTS "${_cand}" AND NOT IS_DIRECTORY "${_cand}")
      set(RUSTAUTO_RUSTC "${_cand}" CACHE FILEPATH "RustAuto rustc compiler")
      set("${OUT_VAR}" "${_cand}" PARENT_SCOPE)
      return()
    endif()
    message(FATAL_ERROR
      "RustAuto rustc not found at '${_cand}'. "
      "Ensure RUSTAUTO_TOOLCHAIN_DIR='${RUSTAUTO_TOOLCHAIN_DIR}' contains a staged RustAuto toolchain "
      "or set -DRUSTAUTO_RUSTC=/path/to/rustc."
    )
  endif()

  message(FATAL_ERROR
    "Could not locate RustAuto rustc: RUSTAUTO_TOOLCHAIN_DIR is not set and RUSTAUTO_RUSTC was not provided. "
    "Set -DRUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain or -DRUSTAUTO_RUSTC=/path/to/rustc (or export RUSTAUTO_RUSTC)."
  )
endfunction()

function(_rustauto_find_cargo OUT_VAR)
  if(DEFINED RUSTAUTO_CARGO AND NOT "${RUSTAUTO_CARGO}" STREQUAL "")
    if(NOT EXISTS "${RUSTAUTO_CARGO}" OR IS_DIRECTORY "${RUSTAUTO_CARGO}")
      message(FATAL_ERROR
        "Invalid RUSTAUTO_CARGO='${RUSTAUTO_CARGO}': file does not exist."
      )
    endif()
    set("${OUT_VAR}" "${RUSTAUTO_CARGO}" PARENT_SCOPE)
    return()
  endif()

  set(_hints "")
  if(DEFINED ENV{RUSTAUTO_CARGO} AND NOT "$ENV{RUSTAUTO_CARGO}" STREQUAL "")
    set(_env_cargo "$ENV{RUSTAUTO_CARGO}")
    if(EXISTS "${_env_cargo}" AND NOT IS_DIRECTORY "${_env_cargo}")
      get_filename_component(_env_abs "${_env_cargo}" ABSOLUTE)
      set(RUSTAUTO_CARGO "${_env_abs}" CACHE FILEPATH "RustAuto cargo driver")
      set("${OUT_VAR}" "${_env_abs}" PARENT_SCOPE)
      return()
    elseif(IS_DIRECTORY "${_env_cargo}")
      set(_env_cand "${_env_cargo}/cargo")
      if(EXISTS "${_env_cand}" AND NOT IS_DIRECTORY "${_env_cand}")
        get_filename_component(_env_abs "${_env_cand}" ABSOLUTE)
        set(RUSTAUTO_CARGO "${_env_abs}" CACHE FILEPATH "RustAuto cargo driver")
        set("${OUT_VAR}" "${_env_abs}" PARENT_SCOPE)
        return()
      endif()
      list(APPEND _hints "${_env_cargo}")
    else()
      message(FATAL_ERROR
        "Invalid ENV{RUSTAUTO_CARGO}='${_env_cargo}': path does not exist. "
        "Install cargo or set -DRUSTAUTO_CARGO=/path/to/cargo."
      )
    endif()
  endif()

  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    set(_cand "${RUSTAUTO_TOOLCHAIN_DIR}/bin/cargo")
    if(EXISTS "${_cand}" AND NOT IS_DIRECTORY "${_cand}")
      set(RUSTAUTO_CARGO "${_cand}" CACHE FILEPATH "RustAuto cargo driver")
      set("${OUT_VAR}" "${_cand}" PARENT_SCOPE)
      return()
    endif()
  endif()

  find_program(_found_cargo NAMES cargo HINTS ${_hints})
  if(_found_cargo)
    set(RUSTAUTO_CARGO "${_found_cargo}" CACHE FILEPATH "RustAuto cargo driver")
    set("${OUT_VAR}" "${_found_cargo}" PARENT_SCOPE)
    return()
  endif()

  message(FATAL_ERROR
    "cargo not found. Install cargo or set -DRUSTAUTO_CARGO=/path/to/cargo (or export RUSTAUTO_CARGO)."
  )
endfunction()

function(_rustauto_find_cbindgen OUT_VAR)
  if(DEFINED RUSTAUTO_CBINDGEN AND NOT "${RUSTAUTO_CBINDGEN}" STREQUAL "")
    if(NOT EXISTS "${RUSTAUTO_CBINDGEN}" OR IS_DIRECTORY "${RUSTAUTO_CBINDGEN}")
      message(FATAL_ERROR
        "Invalid RUSTAUTO_CBINDGEN='${RUSTAUTO_CBINDGEN}': file does not exist. "
        "Install cbindgen ('cargo install cbindgen') or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen."
      )
    endif()
    set("${OUT_VAR}" "${RUSTAUTO_CBINDGEN}" PARENT_SCOPE)
    return()
  endif()

  set(_hints "")
  if(DEFINED ENV{RUSTAUTO_CBINDGEN} AND NOT "$ENV{RUSTAUTO_CBINDGEN}" STREQUAL "")
    set(_env_cb "$ENV{RUSTAUTO_CBINDGEN}")
    if(EXISTS "${_env_cb}" AND NOT IS_DIRECTORY "${_env_cb}")
      get_filename_component(_env_abs "${_env_cb}" ABSOLUTE)
      set(RUSTAUTO_CBINDGEN "${_env_abs}" CACHE FILEPATH "cbindgen header generator")
      set("${OUT_VAR}" "${_env_abs}" PARENT_SCOPE)
      return()
    elseif(IS_DIRECTORY "${_env_cb}")
      list(APPEND _hints "${_env_cb}")
    else()
      message(FATAL_ERROR
        "Invalid ENV{RUSTAUTO_CBINDGEN}='${_env_cb}': path does not exist. "
        "Install cbindgen or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen."
      )
    endif()
  endif()

  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    list(APPEND _hints "${RUSTAUTO_TOOLCHAIN_DIR}/bin")
  endif()

  find_program(_found_cbindgen
    NAMES cbindgen
    HINTS ${_hints}
  )
  if(NOT _found_cbindgen)
    message(FATAL_ERROR
      "cbindgen not found, but HEADER generation was requested in rustauto_add_rust_staticlib(). "
      "Install cbindgen ('cargo install cbindgen') or set -DRUSTAUTO_CBINDGEN=/path/to/cbindgen "
      "(or export RUSTAUTO_CBINDGEN)."
    )
  endif()

  set(RUSTAUTO_CBINDGEN "${_found_cbindgen}" CACHE FILEPATH "cbindgen header generator")
  set("${OUT_VAR}" "${_found_cbindgen}" PARENT_SCOPE)
endfunction()

function(rustauto_add_rust_staticlib TARGET_NAME)
  set(options THIN_LTO OFFLINE NO_DEBUG)
  set(oneValueArgs
    CRATE_DIR
    MANIFEST_PATH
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

  _rustauto_find_rustc(_ra_rustc)

  if(RARS_CRATE_NAME)
    set(_crate_name "${RARS_CRATE_NAME}")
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

  set(_has_explicit_target_cpu FALSE)
  foreach(_flag IN LISTS RARS_RUSTFLAGS)
    if(_flag MATCHES "(^|[[:space:]]|-C)target-cpu=")
      set(_has_explicit_target_cpu TRUE)
    endif()
  endforeach()

  set(_ra_target_cpu "")
  if(DEFINED RUSTAUTO_CPU AND NOT "${RUSTAUTO_CPU}" STREQUAL "" AND NOT _has_explicit_target_cpu)
    set(_ra_target_cpu "${RUSTAUTO_CPU}")
  endif()

  set(_helper_rustflags "")
  if(RARS_THIN_LTO)
    list(APPEND _helper_rustflags "-C" "linker-plugin-lto" "-C" "lto=thin")
  endif()
  if(RARS_RUSTFLAGS)
    list(APPEND _helper_rustflags ${RARS_RUSTFLAGS})
  endif()

  set(_build_depends ${RARS_DEPENDS})
  string(TOUPPER "${CMAKE_BUILD_TYPE}" _build_type_upper)

  if(_has_cargo)
    _rustauto_find_cargo(_ra_cargo)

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

    if(RARS_PROFILE)
      set(_profile "${RARS_PROFILE}")
    elseif("${_build_type_upper}" STREQUAL "" OR "${_build_type_upper}" STREQUAL "DEBUG")
      set(_profile "dev")
    else()
      set(_profile "release")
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

    add_custom_target("${TARGET_NAME}_rustauto_cargo"
      COMMAND "${CMAKE_COMMAND}"
        "-DRA_CARGO=${_ra_cargo}"
        "-DRA_RUSTC=${_ra_rustc}"
        "-DRA_MANIFEST=${_manifest}"
        "-DRA_TARGET=${_rust_triple}"
        "-DRA_TARGET_DIR=${_cargo_target_dir}"
        "-DRA_WORKING_DIR=${_crate_dir}"
        "-DRA_PROFILE=${_profile}"
        "-DRA_PROFILE_NAME=${_cargo_profile_name}"
        "-DRA_DEBUGINFO=${_ra_debuginfo}"
        "-DRA_OFFLINE=${_ra_offline}"
        "-DRA_TARGET_CPU=${_ra_target_cpu}"
        "-DRA_RUSTFLAGS=${_rustflags_arg}"
        "-DRA_CARGO_ARGS=${_cargo_args_arg}"
        "-DRA_CARGO_ARCHIVE=${_cargo_archive_path}"
        "-DRA_STAGED_ARCHIVE=${_archive_path}"
        -P "${_RUSTAUTO_CARGO_BUILD_SCRIPT}"
      DEPENDS ${_build_depends}
      BYPRODUCTS "${_archive_path}"
      WORKING_DIRECTORY "${_crate_dir}"
      COMMENT "Building Rust staticlib ${TARGET_NAME} (${_rust_triple})"
      VERBATIM
    )
    set(_header_base_depends "${_archive_path}" "${_manifest}" ${_build_depends})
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

    set(_rustc_cmd
      "${_ra_rustc}"
      "--target" "${_rust_triple}"
      "--edition" "2024"
      "--crate-name" "${_crate_name}"
      "--crate-type" "staticlib"
      "-C" "panic=abort"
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
    set(_header_base_depends ${_build_depends})
    set(_target_outputs "${_archive_path}")
  endif()

  if(RARS_HEADER)
    _rustauto_find_cbindgen(_ra_cbindgen)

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

    set(_cbindgen_cmd "${_ra_cbindgen}" "--lang" "c")
    set(_header_depends ${_header_base_depends})
    if(RARS_CBINDGEN_CONFIG)
      get_filename_component(_cb_cfg "${RARS_CBINDGEN_CONFIG}" ABSOLUTE)
      if(NOT EXISTS "${_cb_cfg}")
        message(FATAL_ERROR
          "rustauto_add_rust_staticlib(${TARGET_NAME}): CBINDGEN_CONFIG not found at '${_cb_cfg}'."
        )
      endif()
      list(APPEND _cbindgen_cmd "--config" "${_cb_cfg}")
      list(APPEND _header_depends "${_cb_cfg}")
    endif()
    if(_has_cargo)
      set(_cbindgen_input "${_crate_dir}")
    else()
      set(_cbindgen_input "${_source_abs}")
    endif()
    list(APPEND _cbindgen_cmd "--output" "${_header_path}" "${_cbindgen_input}")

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
