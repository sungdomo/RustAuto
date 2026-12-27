# CMake -P launcher script invoked by rustauto_add_rust_staticlib() in Cargo mode.
# Layers helper flags with .cargo/config.toml and outer RUSTFLAGS /
# CARGO_ENCODED_RUSTFLAGS, runs Cargo, and stages the staticlib archive via
# copy_if_different so unchanged rebuilds do not trigger C/C++ relinking.
# Minimum supported CMake version: 3.20.

if(NOT DEFINED RA_CARGO OR "${RA_CARGO}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_CARGO is required.")
endif()
if(NOT DEFINED RA_RUSTC OR "${RA_RUSTC}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_RUSTC is required.")
endif()
if(NOT DEFINED RA_MANIFEST OR "${RA_MANIFEST}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_MANIFEST is required.")
endif()
if(NOT DEFINED RA_TARGET OR "${RA_TARGET}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_TARGET is required.")
endif()
if(NOT DEFINED RA_TARGET_DIR OR "${RA_TARGET_DIR}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_TARGET_DIR is required.")
endif()
if(NOT DEFINED RA_WORKING_DIR OR "${RA_WORKING_DIR}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_WORKING_DIR is required.")
endif()
if(NOT DEFINED RA_CARGO_ARCHIVE OR "${RA_CARGO_ARCHIVE}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_CARGO_ARCHIVE is required.")
endif()
if(NOT DEFINED RA_STAGED_ARCHIVE OR "${RA_STAGED_ARCHIVE}" STREQUAL "")
  message(FATAL_ERROR "rustauto-cargo-build.cmake: RA_STAGED_ARCHIVE is required.")
endif()

set(ENV{RUSTC} "${RA_RUSTC}")

set(_cmd
  "${RA_CARGO}" "build"
  "--manifest-path" "${RA_MANIFEST}"
  "--target" "${RA_TARGET}"
  "--target-dir" "${RA_TARGET_DIR}"
)

if("${RA_PROFILE}" STREQUAL "dev" OR "${RA_PROFILE}" STREQUAL "debug" OR "${RA_PROFILE}" STREQUAL "")
  set(_profile_name "dev")
elseif("${RA_PROFILE}" STREQUAL "release")
  set(_profile_name "release")
  list(APPEND _cmd "--release")
else()
  set(_profile_name "${RA_PROFILE}")
  list(APPEND _cmd "--profile" "${RA_PROFILE}")
endif()

if(DEFINED RA_PROFILE_NAME AND NOT "${RA_PROFILE_NAME}" STREQUAL "")
  set(_profile_name "${RA_PROFILE_NAME}")
endif()

if(RA_OFFLINE)
  list(APPEND _cmd "--offline")
endif()

if(RA_DEBUGINFO)
  list(APPEND _cmd "--config" "profile.\"${_profile_name}\".debug=2")
endif()

set(_has_encoded_env FALSE)
if(DEFINED ENV{CARGO_ENCODED_RUSTFLAGS} AND NOT "$ENV{CARGO_ENCODED_RUSTFLAGS}" STREQUAL "")
  set(_has_encoded_env TRUE)
endif()

set(_has_rustflags_env FALSE)
if(DEFINED ENV{RUSTFLAGS} AND NOT "$ENV{RUSTFLAGS}" STREQUAL "")
  set(_has_rustflags_env TRUE)
endif()

string(ASCII 31 _us)
set(_outer_has_target_cpu FALSE)
if(_has_encoded_env)
  if("$ENV{CARGO_ENCODED_RUSTFLAGS}" MATCHES "(^|${_us}|-C)target-cpu=")
    set(_outer_has_target_cpu TRUE)
  endif()
elseif(_has_rustflags_env)
  if("$ENV{RUSTFLAGS}" MATCHES "(^|[[:space:]]|-C)target-cpu=")
    set(_outer_has_target_cpu TRUE)
  endif()
endif()

set(_helper_flags "")
if(DEFINED RA_TARGET_CPU AND NOT "${RA_TARGET_CPU}" STREQUAL "" AND NOT _outer_has_target_cpu)
  list(APPEND _helper_flags "-C" "target-cpu=${RA_TARGET_CPU}")
endif()
if(DEFINED RA_RUSTFLAGS AND NOT "${RA_RUSTFLAGS}" STREQUAL "")
  list(APPEND _helper_flags ${RA_RUSTFLAGS})
endif()

if(_helper_flags)
  if(_has_encoded_env)
    string(JOIN "${_us}" _encoded_extra ${_helper_flags})
    set(ENV{CARGO_ENCODED_RUSTFLAGS} "$ENV{CARGO_ENCODED_RUSTFLAGS}${_us}${_encoded_extra}")
  elseif(_has_rustflags_env)
    string(JOIN " " _rustflags_extra ${_helper_flags})
    set(ENV{RUSTFLAGS} "$ENV{RUSTFLAGS} ${_rustflags_extra}")
  else()
    set(_toml_items "")
    foreach(_flag IN LISTS _helper_flags)
      string(REPLACE "\\" "\\\\" _esc "${_flag}")
      string(REPLACE "\"" "\\\"" _esc "${_esc}")
      list(APPEND _toml_items "\"${_esc}\"")
    endforeach()
    string(JOIN "," _toml_array ${_toml_items})
    list(APPEND _cmd "--config" "target.\"${RA_TARGET}\".rustflags=[${_toml_array}]")
  endif()
endif()

if(DEFINED RA_CARGO_ARGS AND NOT "${RA_CARGO_ARGS}" STREQUAL "")
  list(APPEND _cmd ${RA_CARGO_ARGS})
endif()

execute_process(
  COMMAND ${_cmd}
  WORKING_DIRECTORY "${RA_WORKING_DIR}"
  RESULT_VARIABLE _cargo_rc
)
if(NOT _cargo_rc EQUAL 0)
  message(FATAL_ERROR "Cargo build failed with exit code ${_cargo_rc}")
endif()

if(NOT EXISTS "${RA_CARGO_ARCHIVE}")
  message(FATAL_ERROR
    "Expected Rust staticlib archive was not produced by Cargo: '${RA_CARGO_ARCHIVE}'"
  )
endif()

get_filename_component(_staged_dir "${RA_STAGED_ARCHIVE}" DIRECTORY)
file(MAKE_DIRECTORY "${_staged_dir}")
execute_process(
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${RA_CARGO_ARCHIVE}" "${RA_STAGED_ARCHIVE}"
  RESULT_VARIABLE _copy_rc
)
if(NOT _copy_rc EQUAL 0)
  message(FATAL_ERROR
    "Failed to stage Rust staticlib archive '${RA_CARGO_ARCHIVE}' to '${RA_STAGED_ARCHIVE}' (exit code ${_copy_rc})"
  )
endif()
