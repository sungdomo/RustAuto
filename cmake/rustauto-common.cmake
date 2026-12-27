# Shared toolchain discovery and validation helper for RustAuto CMake toolchain files.
# Minimum supported CMake version: 3.20.

include_guard()

function(rustauto_init_toolchain)
  set(options "")
  set(oneValueArgs TARGET_NAME DEFAULT_CPU)
  set(multiValueArgs ALLOWED_CPUS)
  cmake_parse_arguments(_ra "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(_ra_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_init_toolchain(): unexpected argument(s): ${_ra_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(_ra_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_init_toolchain(): missing value(s) for keyword(s): ${_ra_KEYWORDS_MISSING_VALUES}"
    )
  endif()
  if(NOT _ra_TARGET_NAME OR NOT _ra_DEFAULT_CPU OR NOT _ra_ALLOWED_CPUS)
    message(FATAL_ERROR
      "rustauto_init_toolchain() requires TARGET_NAME, DEFAULT_CPU, and ALLOWED_CPUS"
    )
  endif()

  if(NOT DEFINED RUSTAUTO_TOOLCHAIN_DIR OR "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    get_filename_component(_ra_cmake_dir "${CMAKE_CURRENT_FUNCTION_LIST_DIR}" ABSOLUTE)
    set(_ra_home "")
    if(DEFINED ENV{RUSTAUTO_HOME} AND NOT "$ENV{RUSTAUTO_HOME}" STREQUAL "")
      set(_ra_home "$ENV{RUSTAUTO_HOME}")
    elseif(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL "")
      set(_ra_home "$ENV{HOME}/.local/rustauto")
    endif()
    if(DEFINED ENV{RUSTAUTO_TOOLCHAIN_DIR} AND NOT "$ENV{RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
      set(RUSTAUTO_TOOLCHAIN_DIR "$ENV{RUSTAUTO_TOOLCHAIN_DIR}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(DEFINED ENV{RUSTAUTO_PREFIX} AND NOT "$ENV{RUSTAUTO_PREFIX}" STREQUAL "")
      set(RUSTAUTO_TOOLCHAIN_DIR "$ENV{RUSTAUTO_PREFIX}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(DEFINED ENV{RUSTAUTO_TOOLCHAIN} AND NOT "$ENV{RUSTAUTO_TOOLCHAIN}" STREQUAL "")
      set(RUSTAUTO_TOOLCHAIN_DIR "$ENV{RUSTAUTO_TOOLCHAIN}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(_ra_cmake_dir MATCHES "/share/rustauto/cmake$"
           AND EXISTS "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../../../bin/clang"
           AND NOT IS_DIRECTORY "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../../../bin/clang")
      get_filename_component(_ra_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../../.." ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL ""
           AND EXISTS "$ENV{HOME}/.local/rustauto/current/bin/clang"
           AND NOT IS_DIRECTORY "$ENV{HOME}/.local/rustauto/current/bin/clang")
      get_filename_component(_ra_root "$ENV{HOME}/.local/rustauto/current" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(DEFINED ENV{HOME} AND NOT "$ENV{HOME}" STREQUAL ""
           AND EXISTS "$ENV{HOME}/.local/rustauto/bin/clang"
           AND NOT IS_DIRECTORY "$ENV{HOME}/.local/rustauto/bin/clang")
      get_filename_component(_ra_root "$ENV{HOME}/.local/rustauto" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(EXISTS "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain/bin/clang"
           AND NOT IS_DIRECTORY "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain/bin/clang")
      get_filename_component(_ra_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(EXISTS "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain/bin/clang"
           AND NOT IS_DIRECTORY "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain/bin/clang")
      get_filename_component(_ra_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(NOT "${_ra_home}" STREQUAL ""
           AND EXISTS "${_ra_home}/current/bin/clang"
           AND NOT IS_DIRECTORY "${_ra_home}/current/bin/clang")
      get_filename_component(_ra_root "${_ra_home}/current" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(NOT "${_ra_home}" STREQUAL ""
           AND EXISTS "${_ra_home}/bin/clang"
           AND NOT IS_DIRECTORY "${_ra_home}/bin/clang")
      get_filename_component(_ra_root "${_ra_home}" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    else()
      message(FATAL_ERROR
        "RUSTAUTO_TOOLCHAIN_DIR not found; checked ENV{RUSTAUTO_TOOLCHAIN_DIR}, "
        "ENV{RUSTAUTO_PREFIX}, ENV{RUSTAUTO_TOOLCHAIN}, ~/.local/rustauto/current, "
        "~/.local/rustauto, and relative build/toolchain. "
        "Set -DRUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain or export RUSTAUTO_TOOLCHAIN_DIR, "
        "RUSTAUTO_PREFIX, or RUSTAUTO_TOOLCHAIN."
      )
    endif()
  endif()

  foreach(_ra_tool IN ITEMS clang clang++ ld.lld)
    set(_ra_tool_path "${RUSTAUTO_TOOLCHAIN_DIR}/bin/${_ra_tool}")
    if(NOT EXISTS "${_ra_tool_path}" OR IS_DIRECTORY "${_ra_tool_path}")
      message(FATAL_ERROR
        "Invalid RUSTAUTO_TOOLCHAIN_DIR='${RUSTAUTO_TOOLCHAIN_DIR}': "
        "missing required toolchain binary '${_ra_tool_path}'. "
        "Set -DRUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain (or ENV{RUSTAUTO_TOOLCHAIN_DIR}) "
        "to a valid RustAuto toolchain root."
      )
    endif()
  endforeach()

  string(JOIN ", " _ra_allowed_cpus_str ${_ra_ALLOWED_CPUS})
  set(RUSTAUTO_CPU "${_ra_DEFAULT_CPU}" CACHE STRING "${_ra_TARGET_NAME} CPU (${_ra_allowed_cpus_str})")
  set_property(CACHE RUSTAUTO_CPU PROPERTY STRINGS ${_ra_ALLOWED_CPUS})

  if(NOT "${RUSTAUTO_CPU}" IN_LIST _ra_ALLOWED_CPUS)
    message(FATAL_ERROR
      "Unsupported RUSTAUTO_CPU='${RUSTAUTO_CPU}' for ${_ra_TARGET_NAME}. "
      "Supported values: ${_ra_allowed_cpus_str}."
    )
  endif()

  list(APPEND CMAKE_TRY_COMPILE_PLATFORM_VARIABLES
    RUSTAUTO_TOOLCHAIN_DIR
    RUSTAUTO_CPU
    RUSTAUTO_SAFETY_CHECK
    RUSTAUTO_STACK_ANALYZER
    RUSTAUTO_CLANG_TIDY
    RUSTAUTO_RUSTC
    RUSTAUTO_CARGO
    RUSTAUTO_CBINDGEN
  )
  set(CMAKE_TRY_COMPILE_PLATFORM_VARIABLES "${CMAKE_TRY_COMPILE_PLATFORM_VARIABLES}" PARENT_SCOPE)
endfunction()

function(rustauto_resolve_safety_check out_var)
  set(_ra_sc_source "")
  set(_ra_sc_raw "")
  if(DEFINED RUSTAUTO_SAFETY_CHECK)
    set(_ra_sc_source "RUSTAUTO_SAFETY_CHECK")
    set(_ra_sc_raw "${RUSTAUTO_SAFETY_CHECK}")
  elseif(DEFINED ENV{RUSTAUTO_SAFETY_CHECK})
    string(STRIP "$ENV{RUSTAUTO_SAFETY_CHECK}" _ra_env_sc_trimmed)
    if(_ra_env_sc_trimmed STREQUAL "")
      set(${out_var} TRUE PARENT_SCOPE)
      return()
    endif()
    set(_ra_sc_source "ENV{RUSTAUTO_SAFETY_CHECK}")
    set(_ra_sc_raw "$ENV{RUSTAUTO_SAFETY_CHECK}")
  else()
    set(${out_var} TRUE PARENT_SCOPE)
    return()
  endif()

  string(STRIP "${_ra_sc_raw}" _ra_sc_trimmed)
  string(TOLOWER "${_ra_sc_trimmed}" _ra_sc_lower)
  if(_ra_sc_lower STREQUAL "1"
     OR _ra_sc_lower STREQUAL "true"
     OR _ra_sc_lower STREQUAL "on"
     OR _ra_sc_lower STREQUAL "yes")
    set(${out_var} TRUE PARENT_SCOPE)
  elseif(_ra_sc_lower STREQUAL "0"
         OR _ra_sc_lower STREQUAL "false"
         OR _ra_sc_lower STREQUAL "off"
         OR _ra_sc_lower STREQUAL "no")
    set(${out_var} FALSE PARENT_SCOPE)
  else()
    message(FATAL_ERROR
      "Invalid ${_ra_sc_source}='${_ra_sc_raw}'. "
      "Expected one of: 1, true, on, yes, 0, false, off, no."
    )
  endif()
endfunction()
