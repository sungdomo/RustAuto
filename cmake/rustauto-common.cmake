# Shared toolchain discovery, validation, and configuration helper for RustAuto CMake toolchain files.
# Minimum supported CMake version: 3.20.

include_guard()

function(rustauto_init_toolchain)
  set(options "")
  set(oneValueArgs TARGET_NAME TARGET_TRIPLE DEFAULT_CPU DEFAULT_ABI)
  set(multiValueArgs ALLOWED_CPUS ALLOWED_ABIS ALLOWED_BOARDS)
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
  if(NOT _ra_TARGET_NAME OR NOT _ra_TARGET_TRIPLE OR NOT _ra_DEFAULT_CPU OR NOT _ra_ALLOWED_CPUS)
    message(FATAL_ERROR
      "rustauto_init_toolchain() requires TARGET_NAME, TARGET_TRIPLE, DEFAULT_CPU, and ALLOWED_CPUS"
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
    elseif(EXISTS "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain/bin/clang"
           AND NOT IS_DIRECTORY "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain/bin/clang")
      get_filename_component(_ra_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain" ABSOLUTE)
      set(RUSTAUTO_TOOLCHAIN_DIR "${_ra_root}" CACHE PATH "RustAuto toolchain root" FORCE)
    elseif(EXISTS "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain/bin/clang"
           AND NOT IS_DIRECTORY "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain/bin/clang")
      get_filename_component(_ra_root "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../toolchain" ABSOLUTE)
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

  if(NOT _ra_DEFAULT_ABI)
    set(_ra_DEFAULT_ABI "eabi")
  endif()
  if(NOT _ra_ALLOWED_ABIS)
    set(_ra_ALLOWED_ABIS eabi)
  endif()
  string(JOIN ", " _ra_allowed_abis_str ${_ra_ALLOWED_ABIS})
  set(RUSTAUTO_ABI "${_ra_DEFAULT_ABI}" CACHE STRING "${_ra_TARGET_NAME} ABI (${_ra_allowed_abis_str})")
  set_property(CACHE RUSTAUTO_ABI PROPERTY STRINGS ${_ra_ALLOWED_ABIS})

  if(NOT "${RUSTAUTO_ABI}" IN_LIST _ra_ALLOWED_ABIS)
    message(FATAL_ERROR
      "Unsupported RUSTAUTO_ABI='${RUSTAUTO_ABI}' for ${_ra_TARGET_NAME}. "
      "Supported values: ${_ra_allowed_abis_str}."
    )
  endif()

  if(NOT _ra_ALLOWED_BOARDS)
    if("${_ra_TARGET_NAME}" STREQUAL "TriCore")
      set(_ra_ALLOWED_BOARDS qemu silicon ram-hil)
    elseif("${_ra_TARGET_NAME}" STREQUAL "RH850")
      set(_ra_ALLOWED_BOARDS iss silicon ram-hil)
    else()
      set(_ra_ALLOWED_BOARDS qemu iss silicon ram-hil)
    endif()
  endif()
  string(JOIN ", " _ra_allowed_boards_str ${_ra_ALLOWED_BOARDS})
  set(RUSTAUTO_BOARD "" CACHE STRING "${_ra_TARGET_NAME} board mode (${_ra_allowed_boards_str}; empty = default sysroot)")
  set_property(CACHE RUSTAUTO_BOARD PROPERTY STRINGS "" ${_ra_ALLOWED_BOARDS})

  if(NOT "${RUSTAUTO_BOARD}" STREQUAL "" AND NOT "${RUSTAUTO_BOARD}" IN_LIST _ra_ALLOWED_BOARDS)
    message(FATAL_ERROR
      "Unsupported RUSTAUTO_BOARD='${RUSTAUTO_BOARD}' for ${_ra_TARGET_NAME}. "
      "Supported values: ${_ra_allowed_boards_str}."
    )
  endif()

  option(
    RUSTAUTO_ENABLE_AUTOSAR_HEADERS
    "Add opt-in RustAuto AUTOSAR Classic headers (include/autosar) to C/C++ compiler include paths"
    OFF
  )
  option(
    RUSTAUTO_PRINT_MEMORY_USAGE
    "Pass -Wl,--print-memory-usage to ld.lld for link-time Flash and RAM utilization summaries"
    ON
  )
  option(
    RUSTAUTO_LINKER_MAP
    "Pass -Wl,-Map=<target>.map to ld.lld for executable linker map generation"
    ON
  )
  option(
    RUSTAUTO_LINKER_CREF
    "Pass -Wl,--cref to ld.lld for executable cross-reference symbol retention tables"
    ON
  )

  list(APPEND CMAKE_TRY_COMPILE_PLATFORM_VARIABLES
    RUSTAUTO_TOOLCHAIN_DIR
    RUSTAUTO_CPU
    RUSTAUTO_SAFETY_CHECK
    RUSTAUTO_ABI
    RUSTAUTO_BOARD
    RUSTAUTO_ENABLE_AUTOSAR_HEADERS
    RUSTAUTO_PRINT_MEMORY_USAGE
    RUSTAUTO_LINKER_MAP
    RUSTAUTO_LINKER_CREF
    RUSTAUTO_STACK_ANALYZER
    RUSTAUTO_IMAGE
    RUSTAUTO_CLANG_TIDY
    RUSTAUTO_RUSTC
    RUSTAUTO_CARGO
    RUSTAUTO_CBINDGEN
  )
  set(CMAKE_TRY_COMPILE_PLATFORM_VARIABLES "${CMAKE_TRY_COMPILE_PLATFORM_VARIABLES}" PARENT_SCOPE)

  set(_ra_bin "${RUSTAUTO_TOOLCHAIN_DIR}/bin")

  set(CMAKE_C_COMPILER "${_ra_bin}/clang" PARENT_SCOPE)
  set(CMAKE_CXX_COMPILER "${_ra_bin}/clang++" PARENT_SCOPE)
  set(CMAKE_ASM_COMPILER "${_ra_bin}/clang" PARENT_SCOPE)
  rustauto_resolve_safety_check(
    _ra_safety_check_enabled
    _ra_safety_check_explicit
    _ra_safety_check_source
  )
  if(_ra_safety_check_enabled)
    set(_ra_safety_check_bin "${_ra_bin}/rustauto-safety-check")
    if(EXISTS "${_ra_safety_check_bin}" AND NOT IS_DIRECTORY "${_ra_safety_check_bin}")
      set(CMAKE_C_COMPILER_LAUNCHER "${_ra_safety_check_bin}" PARENT_SCOPE)
      set(CMAKE_CXX_COMPILER_LAUNCHER "${_ra_safety_check_bin}" PARENT_SCOPE)
    elseif(_ra_safety_check_explicit)
      message(FATAL_ERROR
        "Safety-check enforcement was explicitly enabled via ${_ra_safety_check_source}, "
        "but required launcher binary '${_ra_safety_check_bin}' was not found. "
        "Install 'rustauto-safety-check' into '${_ra_bin}' or pass "
        "-DRUSTAUTO_SAFETY_CHECK=OFF (or RUSTAUTO_SAFETY_CHECK=0) to opt out."
      )
    else()
      message(WARNING
        "RustAuto safety-check launcher '${_ra_safety_check_bin}' was not found; "
        "continuing without compiler-launcher safety enforcement. "
        "Install 'rustauto-safety-check' into '${_ra_bin}' or pass "
        "-DRUSTAUTO_SAFETY_CHECK=OFF (or RUSTAUTO_SAFETY_CHECK=0) to silence this warning."
      )
    endif()
  endif()
  set(CMAKE_AR "${_ra_bin}/llvm-ar" CACHE FILEPATH "Archiver")
  set(CMAKE_C_ARCHIVE_CREATE "<CMAKE_AR> rcsD <TARGET> <OBJECTS>" PARENT_SCOPE)
  set(CMAKE_CXX_ARCHIVE_CREATE "<CMAKE_AR> rcsD <TARGET> <OBJECTS>" PARENT_SCOPE)
  set(CMAKE_C_ARCHIVE_FINISH "true" PARENT_SCOPE)
  set(CMAKE_CXX_ARCHIVE_FINISH "true" PARENT_SCOPE)
  set(CMAKE_OBJCOPY "${_ra_bin}/llvm-objcopy" CACHE FILEPATH "Objcopy")
  set(CMAKE_OBJDUMP "${_ra_bin}/llvm-objdump" CACHE FILEPATH "Objdump")
  set(CMAKE_SIZE "${_ra_bin}/llvm-size" CACHE FILEPATH "Size")
  set(CMAKE_LINKER "${_ra_bin}/ld.lld" CACHE FILEPATH "Linker")

  set(_ra_effective_triple "${_ra_TARGET_TRIPLE}")
  set(_ra_abi_flag "")
  if("${RUSTAUTO_ABI}" STREQUAL "ccrh")
    string(REGEX REPLACE "-eabi$" "-ccrh" _ra_effective_triple "${_ra_TARGET_TRIPLE}")
    set(_ra_abi_flag " -mabi=ccrh")
  endif()

  set(CMAKE_C_COMPILER_TARGET "${_ra_effective_triple}" PARENT_SCOPE)
  set(CMAKE_CXX_COMPILER_TARGET "${_ra_effective_triple}" PARENT_SCOPE)
  set(CMAKE_ASM_COMPILER_TARGET "${_ra_effective_triple}" PARENT_SCOPE)

  set(_ra_prefix_map "")
  if(CMAKE_SOURCE_DIR)
    set(_ra_prefix_map " \"-ffile-prefix-map=${CMAKE_SOURCE_DIR}=/src\"")
  endif()

  set(_ra_autosar_flag "")
  if(RUSTAUTO_ENABLE_AUTOSAR_HEADERS)
    rustauto_resolve_multilib_dir(
      _ra_multilib_dir
      TARGET_NAME "${_ra_TARGET_NAME}"
      CPU "${RUSTAUTO_CPU}"
      ABI "${RUSTAUTO_ABI}"
    )
    set(_ra_autosar_inc "${RUSTAUTO_TOOLCHAIN_DIR}/lib/clang-runtimes/${_ra_multilib_dir}/include/autosar")
    set(_ra_autosar_flag " -isystem \"${_ra_autosar_inc}\"")
    set(RUSTAUTO_AUTOSAR_INCLUDE_DIR "${_ra_autosar_inc}" PARENT_SCOPE)
  else()
    set(RUSTAUTO_AUTOSAR_INCLUDE_DIR "" PARENT_SCOPE)
  endif()

  set(_ra_print_memory_usage_flag "")
  if(RUSTAUTO_PRINT_MEMORY_USAGE)
    set(_ra_print_memory_usage_flag " -Wl,--print-memory-usage")
  endif()

  set(CMAKE_C_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}${_ra_abi_flag} -ffunction-sections -fdata-sections -fstack-size-section${_ra_prefix_map}${_ra_autosar_flag}" PARENT_SCOPE)
  set(CMAKE_CXX_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}${_ra_abi_flag} -fno-exceptions -fno-rtti -ffunction-sections -fdata-sections -fstack-size-section${_ra_prefix_map}${_ra_autosar_flag}" PARENT_SCOPE)
  set(CMAKE_ASM_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}${_ra_abi_flag}" PARENT_SCOPE)
  set(CMAKE_EXE_LINKER_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}${_ra_abi_flag} -Wl,--gc-sections${_ra_print_memory_usage_flag}" PARENT_SCOPE)

  if(RUSTAUTO_LINKER_MAP)
    add_link_options(
      "$<$<STREQUAL:$<TARGET_PROPERTY:TYPE>,EXECUTABLE>:-Wl,-Map=$<TARGET_PROPERTY:BINARY_DIR>/$<TARGET_PROPERTY:NAME>.map>"
    )
  endif()
  if(RUSTAUTO_LINKER_CREF)
    add_link_options(
      "$<$<STREQUAL:$<TARGET_PROPERTY:TYPE>,EXECUTABLE>:-Wl,--cref>"
    )
  endif()

  set(CMAKE_C_FLAGS_RELEASE "-O2 -DNDEBUG" CACHE STRING "Flags used by the C compiler during RELEASE builds.")
  set(CMAKE_CXX_FLAGS_RELEASE "-O2 -DNDEBUG -fno-exceptions -fno-rtti" CACHE STRING "Flags used by the CXX compiler during RELEASE builds.")
  set(CMAKE_C_FLAGS_MINSIZEREL "-Oz -DNDEBUG" CACHE STRING "Flags used by the C compiler during MINSIZEREL builds.")
  set(CMAKE_CXX_FLAGS_MINSIZEREL "-Oz -DNDEBUG -fno-exceptions -fno-rtti" CACHE STRING "Flags used by the CXX compiler during MINSIZEREL builds.")

  set(CMAKE_FIND_ROOT_PATH "${RUSTAUTO_TOOLCHAIN_DIR}/lib/clang-runtimes")
  set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
  set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
  set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
  set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
  set(CMAKE_FIND_ROOT_PATH "${CMAKE_FIND_ROOT_PATH}" PARENT_SCOPE)
  set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM "${CMAKE_FIND_ROOT_PATH_MODE_PROGRAM}" PARENT_SCOPE)
  set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY "${CMAKE_FIND_ROOT_PATH_MODE_LIBRARY}" PARENT_SCOPE)
  set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE "${CMAKE_FIND_ROOT_PATH_MODE_INCLUDE}" PARENT_SCOPE)
  set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE "${CMAKE_FIND_ROOT_PATH_MODE_PACKAGE}" PARENT_SCOPE)
endfunction()

function(rustauto_resolve_safety_check out_enabled out_explicit out_source)
  set(_ra_sc_source "")
  set(_ra_sc_raw "")
  if(DEFINED RUSTAUTO_SAFETY_CHECK)
    set(_ra_sc_source "RUSTAUTO_SAFETY_CHECK")
    set(_ra_sc_raw "${RUSTAUTO_SAFETY_CHECK}")
  elseif(DEFINED ENV{RUSTAUTO_SAFETY_CHECK})
    string(STRIP "$ENV{RUSTAUTO_SAFETY_CHECK}" _ra_env_sc_trimmed)
    if(_ra_env_sc_trimmed STREQUAL "")
      set(${out_enabled} TRUE PARENT_SCOPE)
      set(${out_explicit} FALSE PARENT_SCOPE)
      set(${out_source} "default" PARENT_SCOPE)
      return()
    endif()
    set(_ra_sc_source "ENV{RUSTAUTO_SAFETY_CHECK}")
    set(_ra_sc_raw "$ENV{RUSTAUTO_SAFETY_CHECK}")
  else()
    set(${out_enabled} TRUE PARENT_SCOPE)
    set(${out_explicit} FALSE PARENT_SCOPE)
    set(${out_source} "default" PARENT_SCOPE)
    return()
  endif()

  string(STRIP "${_ra_sc_raw}" _ra_sc_trimmed)
  string(TOLOWER "${_ra_sc_trimmed}" _ra_sc_lower)
  if(_ra_sc_lower STREQUAL "1"
     OR _ra_sc_lower STREQUAL "true"
     OR _ra_sc_lower STREQUAL "on"
     OR _ra_sc_lower STREQUAL "yes")
    set(${out_enabled} TRUE PARENT_SCOPE)
    set(${out_explicit} TRUE PARENT_SCOPE)
    set(${out_source} "${_ra_sc_source}" PARENT_SCOPE)
  elseif(_ra_sc_lower STREQUAL "0"
         OR _ra_sc_lower STREQUAL "false"
         OR _ra_sc_lower STREQUAL "off"
         OR _ra_sc_lower STREQUAL "no")
    set(${out_enabled} FALSE PARENT_SCOPE)
    set(${out_explicit} FALSE PARENT_SCOPE)
    set(${out_source} "${_ra_sc_source}" PARENT_SCOPE)
  else()
    message(FATAL_ERROR
      "Invalid ${_ra_sc_source}='${_ra_sc_raw}'. "
      "Expected one of: 1, true, on, yes, 0, false, off, no."
    )
  endif()
endfunction()

function(_rustauto_find_tool OUT_VAR)
  set(options CHECK_DIRECT_PATHS ALLOW_PATH_FALLBACK OPTIONAL)
  set(oneValueArgs
    CACHE_VAR
    EXECUTABLE
    DOC
    INVALID_CACHE_HINT
    INVALID_ENV_HINT
    INVALID_ENV_DIR_HINT
    NOT_FOUND_MESSAGE
  )
  set(multiValueArgs EXTRA_HINTS)
  cmake_parse_arguments(_rft "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(_rft_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "_rustauto_find_tool(): unexpected argument(s): ${_rft_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(_rft_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "_rustauto_find_tool(): missing value(s) for keyword(s): ${_rft_KEYWORDS_MISSING_VALUES}"
    )
  endif()

  set(_rft_var "${_rft_CACHE_VAR}")
  set(_rft_exe "${_rft_EXECUTABLE}")

  if(DEFINED ${_rft_var} AND NOT "${${_rft_var}}" STREQUAL "")
    set(_rft_val "${${_rft_var}}")
    if(NOT EXISTS "${_rft_val}" OR IS_DIRECTORY "${_rft_val}")
      if(NOT _rft_OPTIONAL)
        set(_rft_msg "Invalid ${_rft_var}='${_rft_val}': file does not exist.")
        if(_rft_INVALID_CACHE_HINT)
          string(APPEND _rft_msg " ${_rft_INVALID_CACHE_HINT}")
        endif()
        message(FATAL_ERROR "${_rft_msg}")
      endif()
    else()
      set("${OUT_VAR}" "${_rft_val}" PARENT_SCOPE)
      return()
    endif()
  endif()

  set(_rft_hints "")
  if(DEFINED ENV{${_rft_var}} AND NOT "$ENV{${_rft_var}}" STREQUAL "")
    set(_rft_env "$ENV{${_rft_var}}")
    if(EXISTS "${_rft_env}" AND NOT IS_DIRECTORY "${_rft_env}")
      get_filename_component(_rft_abs "${_rft_env}" ABSOLUTE)
      set("${_rft_var}" "${_rft_abs}" CACHE FILEPATH "${_rft_DOC}" FORCE)
      set("${OUT_VAR}" "${_rft_abs}" PARENT_SCOPE)
      return()
    elseif(IS_DIRECTORY "${_rft_env}")
      if(_rft_CHECK_DIRECT_PATHS)
        set(_rft_env_cand "${_rft_env}/${_rft_exe}")
        if(EXISTS "${_rft_env_cand}" AND NOT IS_DIRECTORY "${_rft_env_cand}")
          get_filename_component(_rft_abs "${_rft_env_cand}" ABSOLUTE)
          set("${_rft_var}" "${_rft_abs}" CACHE FILEPATH "${_rft_DOC}" FORCE)
          set("${OUT_VAR}" "${_rft_abs}" PARENT_SCOPE)
          return()
        endif()
        if(NOT _rft_ALLOW_PATH_FALLBACK AND NOT _rft_OPTIONAL)
          set(_rft_msg "Invalid ENV{${_rft_var}}='${_rft_env}': directory does not contain '${_rft_exe}'.")
          if(_rft_INVALID_ENV_DIR_HINT)
            string(APPEND _rft_msg " ${_rft_INVALID_ENV_DIR_HINT}")
          endif()
          message(FATAL_ERROR "${_rft_msg}")
        endif()
      endif()
      list(APPEND _rft_hints "${_rft_env}")
    elseif(NOT _rft_OPTIONAL)
      set(_rft_msg "Invalid ENV{${_rft_var}}='${_rft_env}': path does not exist.")
      if(_rft_INVALID_ENV_HINT)
        string(APPEND _rft_msg " ${_rft_INVALID_ENV_HINT}")
      endif()
      message(FATAL_ERROR "${_rft_msg}")
    endif()
  endif()

  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
    if(_rft_CHECK_DIRECT_PATHS)
      set(_rft_cand "${RUSTAUTO_TOOLCHAIN_DIR}/bin/${_rft_exe}")
      if(EXISTS "${_rft_cand}" AND NOT IS_DIRECTORY "${_rft_cand}")
        set("${_rft_var}" "${_rft_cand}" CACHE FILEPATH "${_rft_DOC}" FORCE)
        set("${OUT_VAR}" "${_rft_cand}" PARENT_SCOPE)
        return()
      endif()
      if(NOT _rft_ALLOW_PATH_FALLBACK AND NOT _rft_OPTIONAL)
        message(FATAL_ERROR
          "RustAuto ${_rft_exe} not found at '${_rft_cand}'. "
          "Ensure RUSTAUTO_TOOLCHAIN_DIR='${RUSTAUTO_TOOLCHAIN_DIR}' contains a staged RustAuto toolchain "
          "or set -D${_rft_var}=/path/to/${_rft_exe}."
        )
      endif()
    else()
      list(APPEND _rft_hints "${RUSTAUTO_TOOLCHAIN_DIR}/bin")
    endif()
  endif()

  if(_rft_EXTRA_HINTS)
    list(APPEND _rft_hints ${_rft_EXTRA_HINTS})
  endif()

  if(_rft_ALLOW_PATH_FALLBACK)
    set(_rft_found_var "_found_${_rft_exe}")
    unset("${_rft_found_var}" CACHE)
    find_program("${_rft_found_var}" NAMES "${_rft_exe}" HINTS ${_rft_hints})
    set(_rft_found_val "${${_rft_found_var}}")
    unset("${_rft_found_var}" CACHE)
    if(_rft_found_val)
      set("${_rft_var}" "${_rft_found_val}" CACHE FILEPATH "${_rft_DOC}" FORCE)
      set("${OUT_VAR}" "${_rft_found_val}" PARENT_SCOPE)
      return()
    endif()
  endif()

  if(_rft_OPTIONAL)
    set("${_rft_var}" "${_rft_var}-NOTFOUND" CACHE FILEPATH "${_rft_DOC}" FORCE)
    set("${OUT_VAR}" "" PARENT_SCOPE)
    return()
  endif()

  message(FATAL_ERROR "${_rft_NOT_FOUND_MESSAGE}")
endfunction()

# Post-link ECU flash image generation helper (.hex, .srec, .bin) via rustauto-image.
#
# Usage:
#   rustauto_add_flash_images(my_firmware.elf
#     HEX "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.hex"
#     SREC "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.srec"
#     BIN "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.bin"
#     GAP_FILL "0x80000000..0x80010000"
#     FILL_BYTE 0xFF
#     CRC_RANGE "0x80000000..0x8000FFFC"
#     CRC_ADDR 0x8000FFFC
#     CRC_ALGO ieee
#   )
#
# If none of HEX, SREC, or BIN are specified, defaults to generating
# <target_dir>/<target_base>.hex and <target_dir>/<target_base>.srec.
function(rustauto_add_flash_images TARGET_NAME)
  set(options NO_START_ADDRESS)
  set(oneValueArgs
    HEX SREC BIN SREC_FORMAT WIDTH RANGE FILL_BYTE
    CRC_RANGE CRC_ADDR CRC_SYMBOL CRC_ALGO CRC_ENDIAN
  )
  set(multiValueArgs GAP_FILL EXTRA_ARGS)
  cmake_parse_arguments(RAFI "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(RAFI_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_add_flash_images(${TARGET_NAME}): unexpected or unrecognized argument(s): ${RAFI_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(RAFI_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_add_flash_images(${TARGET_NAME}): missing value(s) for keyword(s): ${RAFI_KEYWORDS_MISSING_VALUES}"
    )
  endif()

  if(NOT DEFINED RUSTAUTO_IMAGE OR NOT EXISTS "${RUSTAUTO_IMAGE}")
    set(_ra_image_hints "")
    if(DEFINED ENV{RUSTAUTO_IMAGE} AND NOT "$ENV{RUSTAUTO_IMAGE}" STREQUAL "")
      set(_ra_env_image "$ENV{RUSTAUTO_IMAGE}")
      if(EXISTS "${_ra_env_image}" AND NOT IS_DIRECTORY "${_ra_env_image}")
        get_filename_component(_ra_env_abs "${_ra_env_image}" ABSOLUTE)
        get_filename_component(_ra_env_dir "${_ra_env_abs}" DIRECTORY)
        get_filename_component(_ra_env_name "${_ra_env_abs}" NAME)
        find_program(RUSTAUTO_IMAGE
          NAMES "${_ra_env_name}"
          PATHS "${_ra_env_dir}"
          NO_DEFAULT_PATH
        )
      elseif(IS_DIRECTORY "${_ra_env_image}")
        list(APPEND _ra_image_hints "${_ra_env_image}")
      endif()
    endif()
    if(NOT RUSTAUTO_IMAGE)
      if(DEFINED RUSTAUTO_TOOLCHAIN_DIR)
        list(APPEND _ra_image_hints "${RUSTAUTO_TOOLCHAIN_DIR}/bin")
      endif()
      list(APPEND _ra_image_hints
        "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../build/toolchain/bin"
        "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../target/release"
        "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../target/debug"
      )
      find_program(RUSTAUTO_IMAGE
        NAMES rustauto-image
        HINTS ${_ra_image_hints}
      )
    endif()
  endif()

  if(NOT RUSTAUTO_IMAGE)
    message(FATAL_ERROR
      "rustauto-image not found. Build it with 'cargo build --release -p rustauto-image' "
      "or set -DRUSTAUTO_IMAGE=/path/to/rustauto-image."
    )
  endif()

  set(_hex "${RAFI_HEX}")
  set(_srec "${RAFI_SREC}")
  set(_bin "${RAFI_BIN}")
  if(NOT _hex AND NOT _srec AND NOT _bin)
    set(_hex "$<TARGET_FILE_DIR:${TARGET_NAME}>/$<TARGET_FILE_BASE_NAME:${TARGET_NAME}>.hex")
    set(_srec "$<TARGET_FILE_DIR:${TARGET_NAME}>/$<TARGET_FILE_BASE_NAME:${TARGET_NAME}>.srec")
  endif()

  set(_cmd "${RUSTAUTO_IMAGE}" "$<TARGET_FILE:${TARGET_NAME}>")
  if(_hex)
    list(APPEND _cmd "--hex" "${_hex}")
  endif()
  if(_srec)
    list(APPEND _cmd "--srec" "${_srec}")
  endif()
  if(_bin)
    list(APPEND _cmd "--bin" "${_bin}")
  endif()
  if(RAFI_SREC_FORMAT)
    list(APPEND _cmd "--srec-format" "${RAFI_SREC_FORMAT}")
  endif()
  if(RAFI_WIDTH)
    list(APPEND _cmd "--width" "${RAFI_WIDTH}")
  endif()
  if(RAFI_RANGE)
    list(APPEND _cmd "--range" "${RAFI_RANGE}")
  endif()
  foreach(_gap IN LISTS RAFI_GAP_FILL)
    list(APPEND _cmd "--gap-fill" "${_gap}")
  endforeach()
  if(DEFINED RAFI_FILL_BYTE AND NOT "${RAFI_FILL_BYTE}" STREQUAL "")
    list(APPEND _cmd "--fill-byte" "${RAFI_FILL_BYTE}")
  endif()
  if(RAFI_CRC_RANGE)
    list(APPEND _cmd "--crc-range" "${RAFI_CRC_RANGE}")
  endif()
  if(RAFI_CRC_ADDR)
    list(APPEND _cmd "--crc-addr" "${RAFI_CRC_ADDR}")
  endif()
  if(RAFI_CRC_SYMBOL)
    list(APPEND _cmd "--crc-symbol" "${RAFI_CRC_SYMBOL}")
  endif()
  if(RAFI_CRC_ALGO)
    list(APPEND _cmd "--crc-algo" "${RAFI_CRC_ALGO}")
  endif()
  if(RAFI_CRC_ENDIAN)
    list(APPEND _cmd "--crc-endian" "${RAFI_CRC_ENDIAN}")
  endif()
  if(RAFI_NO_START_ADDRESS)
    list(APPEND _cmd "--no-start-address")
  endif()
  if(RAFI_EXTRA_ARGS)
    list(APPEND _cmd ${RAFI_EXTRA_ARGS})
  endif()

  add_custom_command(TARGET "${TARGET_NAME}" POST_BUILD
    COMMAND ${_cmd}
    COMMENT "Generating flash images for $<TARGET_FILE_NAME:${TARGET_NAME}>"
    VERBATIM
  )

  add_custom_target("${TARGET_NAME}_flash_images"
    COMMAND ${_cmd}
    DEPENDS "${TARGET_NAME}"
    COMMENT "Generating flash images for ${TARGET_NAME}"
    VERBATIM
  )
endfunction()

function(rustauto_resolve_multilib_dir out_dir)
  set(oneValueArgs TARGET_NAME CPU ABI)
  cmake_parse_arguments(_ramd "" "${oneValueArgs}" "" ${ARGN})

  if("${_ramd_TARGET_NAME}" STREQUAL "TriCore")
    if("${_ramd_CPU}" STREQUAL "tc27x" OR "${_ramd_CPU}" STREQUAL "tc37x" OR "${_ramd_CPU}" STREQUAL "tc39x")
      set(_dir "tricore/tc162")
    elseif("${_ramd_CPU}" STREQUAL "tc49x" OR "${_ramd_CPU}" STREQUAL "tc4dx")
      set(_dir "tricore/tc18")
    else()
      message(FATAL_ERROR "Unsupported TriCore CPU '${_ramd_CPU}' for multilib resolution.")
    endif()
  elseif("${_ramd_TARGET_NAME}" STREQUAL "RH850")
    if("${_ramd_CPU}" STREQUAL "rh850g3m" OR "${_ramd_CPU}" STREQUAL "rh850g3kh")
      set(_base "rh850/g3m")
    elseif("${_ramd_CPU}" STREQUAL "rh850g4mh")
      set(_base "rh850/g4mh")
    elseif("${_ramd_CPU}" STREQUAL "rh850g4mh-fxu")
      set(_base "rh850/g4mh-fxu")
    else()
      message(FATAL_ERROR "Unsupported RH850 CPU '${_ramd_CPU}' for multilib resolution.")
    endif()
    if("${_ramd_ABI}" STREQUAL "ccrh")
      set(_dir "${_base}-ccrh")
    else()
      set(_dir "${_base}")
    endif()
  else()
    message(FATAL_ERROR "Unsupported target '${_ramd_TARGET_NAME}' for multilib resolution.")
  endif()

  set(${out_dir} "${_dir}" PARENT_SCOPE)
endfunction()

function(_rustauto_write_if_changed OUT_PATH CONTENT)
  set(_existing "")
  if(EXISTS "${OUT_PATH}")
    file(READ "${OUT_PATH}" _existing)
  endif()
  if(NOT EXISTS "${OUT_PATH}" OR NOT "${_existing}" STREQUAL "${CONTENT}")
    file(WRITE "${OUT_PATH}" "${CONTENT}")
  endif()
endfunction()

# Attach BSP linker script (-T), startup assembly (start.s / start_ram.s / start_qemu.s),
# and silicon boot header (AURIX BMHD or RH850 OPBT) to an executable target based on
# RUSTAUTO_BOARD (or explicit BOARD override).
#
# When RUSTAUTO_BOARD is empty and BOARD is not specified, this function is a no-op so
# existing CMake projects retain default sysroot linking behavior.
#
# Usage:
#   rustauto_configure_board(my_firmware.elf
#     [BOARD <qemu|iss|silicon|ram-hil>]
#     [BSP_DIR <path/to/bsp>]
#     [SKIP_LINKER_SCRIPT]
#     [SKIP_STARTUP]
#     [SKIP_BOOT_HEADER]
#   )
function(rustauto_configure_board TARGET_NAME)
  set(options SKIP_LINKER_SCRIPT SKIP_STARTUP SKIP_BOOT_HEADER)
  set(oneValueArgs BOARD BSP_DIR)
  set(multiValueArgs "")
  cmake_parse_arguments(RACB "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(RACB_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_configure_board(${TARGET_NAME}): unexpected or unrecognized argument(s): ${RACB_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(RACB_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_configure_board(${TARGET_NAME}): missing value(s) for keyword(s): ${RACB_KEYWORDS_MISSING_VALUES}"
    )
  endif()
  if(NOT TARGET "${TARGET_NAME}")
    message(FATAL_ERROR
      "rustauto_configure_board(): target '${TARGET_NAME}' does not exist."
    )
  endif()

  if(DEFINED RACB_BOARD AND NOT "${RACB_BOARD}" STREQUAL "")
    set(_board "${RACB_BOARD}")
  elseif(DEFINED RUSTAUTO_BOARD AND NOT "${RUSTAUTO_BOARD}" STREQUAL "")
    set(_board "${RUSTAUTO_BOARD}")
  else()
    # Keep default sysroot linking behavior when RUSTAUTO_BOARD is unset.
    return()
  endif()

  set(_proc "${CMAKE_SYSTEM_PROCESSOR}")
  set(_cpu "${RUSTAUTO_CPU}")
  set(_abi "eabi")
  if(DEFINED RUSTAUTO_ABI AND NOT "${RUSTAUTO_ABI}" STREQUAL "")
    set(_abi "${RUSTAUTO_ABI}")
  endif()

  set(_bsp_subdir "")
  set(_linker_script "")
  set(_start_asm "")
  set(_boot_header "")

  if("${_proc}" STREQUAL "tricore")
    set(_allowed_boards qemu silicon ram-hil)
    if(NOT "${_board}" IN_LIST _allowed_boards)
      message(FATAL_ERROR
        "rustauto_configure_board(${TARGET_NAME}): unsupported RUSTAUTO_BOARD='${_board}' for TriCore. "
        "Supported values: qemu, silicon, ram-hil."
      )
    endif()
    if("${_cpu}" STREQUAL "tc27x" OR "${_cpu}" STREQUAL "tc37x" OR "${_cpu}" STREQUAL "tc39x")
      set(_bsp_subdir "tricore-tc3xx")
      if("${_board}" STREQUAL "qemu")
        set(_linker_script "qemu-testboard.x")
        set(_start_asm "start_qemu.s")
      elseif("${_board}" STREQUAL "silicon")
        set(_linker_script "memory.x")
        set(_start_asm "start.s")
        set(_boot_header "tc3xx_bmhd")
      elseif("${_board}" STREQUAL "ram-hil")
        set(_linker_script "memory.x")
        set(_start_asm "start.s")
      endif()
    elseif("${_cpu}" STREQUAL "tc49x" OR "${_cpu}" STREQUAL "tc4dx")
      set(_bsp_subdir "tricore-tc4xx")
      if("${_board}" STREQUAL "qemu")
        set(_linker_script "memory.x")
        set(_start_asm "start.s")
      elseif("${_board}" STREQUAL "silicon")
        set(_linker_script "memory.x")
        set(_start_asm "start.s")
        set(_boot_header "tc4xx_bmhd")
      elseif("${_board}" STREQUAL "ram-hil")
        set(_linker_script "ram-hil.x")
        set(_start_asm "start_ram.s")
      endif()
    else()
      message(FATAL_ERROR
        "rustauto_configure_board(${TARGET_NAME}): unsupported TriCore RUSTAUTO_CPU='${_cpu}'."
      )
    endif()
  elseif("${_proc}" STREQUAL "rh850")
    set(_allowed_boards iss silicon ram-hil)
    if(NOT "${_board}" IN_LIST _allowed_boards)
      message(FATAL_ERROR
        "rustauto_configure_board(${TARGET_NAME}): unsupported RUSTAUTO_BOARD='${_board}' for RH850. "
        "Supported values: iss, silicon, ram-hil."
      )
    endif()
    set(_bsp_subdir "rh850-u2x")
    if("${_board}" STREQUAL "iss")
      set(_linker_script "memory.x")
      set(_start_asm "start.s")
    elseif("${_board}" STREQUAL "silicon")
      set(_linker_script "memory.x")
      set(_start_asm "start.s")
      set(_boot_header "rh850_opbt")
    elseif("${_board}" STREQUAL "ram-hil")
      set(_linker_script "ram-hil-u2b.x")
      set(_start_asm "start_ram.s")
    endif()
  else()
    message(FATAL_ERROR
      "rustauto_configure_board(${TARGET_NAME}): unsupported CMAKE_SYSTEM_PROCESSOR='${_proc}'. "
      "Expected 'tricore' or 'rh850'."
    )
  endif()

  set(_bsp_dir "")
  if(RACB_BSP_DIR)
    get_filename_component(_bsp_dir "${RACB_BSP_DIR}" ABSOLUTE)
  else()
    set(_bsp_candidates "")
    if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
      list(APPEND _bsp_candidates "${RUSTAUTO_TOOLCHAIN_DIR}/share/rustauto/bsp")
    endif()
    list(APPEND _bsp_candidates
      "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../bsp"
      "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../share/rustauto/bsp"
    )
    foreach(_cand IN LISTS _bsp_candidates)
      if(IS_DIRECTORY "${_cand}/${_bsp_subdir}")
        get_filename_component(_bsp_dir "${_cand}" ABSOLUTE)
        break()
      endif()
    endforeach()
  endif()

  if("${_bsp_dir}" STREQUAL "" OR NOT IS_DIRECTORY "${_bsp_dir}/${_bsp_subdir}")
    message(FATAL_ERROR
      "rustauto_configure_board(${TARGET_NAME}): could not locate BSP directory '${_bsp_subdir}'. "
      "Ensure RUSTAUTO_TOOLCHAIN_DIR contains share/rustauto/bsp or pass BSP_DIR <dir>."
    )
  endif()

  set(_linker_script_path "${_bsp_dir}/${_bsp_subdir}/${_linker_script}")
  set(_start_asm_path "${_bsp_dir}/${_bsp_subdir}/${_start_asm}")

  if(NOT RACB_SKIP_LINKER_SCRIPT)
    if(NOT EXISTS "${_linker_script_path}")
      message(FATAL_ERROR
        "rustauto_configure_board(${TARGET_NAME}): BSP linker script not found at '${_linker_script_path}'."
      )
    endif()
    target_link_options("${TARGET_NAME}" PRIVATE "-T${_linker_script_path}")
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY LINK_DEPENDS "${_linker_script_path}")
  endif()

  string(REGEX REPLACE "[^A-Za-z0-9_.-]" "_" _safe_target "${TARGET_NAME}")
  set(_board_dir "${CMAKE_CURRENT_BINARY_DIR}/rustauto_board/${_safe_target}")
  file(MAKE_DIRECTORY "${_board_dir}")

  set(_board_c_sources "")
  set(_use_cxx FALSE)
  if(NOT CMAKE_C_COMPILER_LOADED AND CMAKE_CXX_COMPILER_LOADED)
    set(_use_cxx TRUE)
  endif()

  if(NOT RACB_SKIP_STARTUP)
    if(NOT EXISTS "${_start_asm_path}")
      message(FATAL_ERROR
        "rustauto_configure_board(${TARGET_NAME}): BSP startup assembly not found at '${_start_asm_path}'."
      )
    endif()

    get_filename_component(_bsp_parent_dir "${_bsp_dir}" DIRECTORY)
    set(_start_obj "${_board_dir}/rustauto_board_start.o")
    set(_ra_effective_triple "${CMAKE_C_COMPILER_TARGET}")
    if("${_ra_effective_triple}" STREQUAL "")
      if("${_proc}" STREQUAL "tricore")
        set(_ra_effective_triple "tricore-unknown-none-eabi")
      else()
        set(_ra_effective_triple "rh850-unknown-none-${_abi}")
      endif()
    endif()

    set(_ra_llvm_mc "")
    if(DEFINED RUSTAUTO_TOOLCHAIN_DIR AND NOT "${RUSTAUTO_TOOLCHAIN_DIR}" STREQUAL "")
      set(_mc_cand "${RUSTAUTO_TOOLCHAIN_DIR}/bin/llvm-mc")
      if(EXISTS "${_mc_cand}" AND NOT IS_DIRECTORY "${_mc_cand}")
        set(_ra_llvm_mc "${_mc_cand}")
      endif()
    endif()

    if(NOT "${_ra_llvm_mc}" STREQUAL "")
      set(_asm_cmd
        "${_ra_llvm_mc}"
        "-triple=${_ra_effective_triple}"
        "-mcpu=${_cpu}"
        "-I" "${_bsp_parent_dir}"
        "-I" "${_bsp_dir}/common"
        "-filetype=obj"
      )
      if("${_abi}" STREQUAL "ccrh")
        list(APPEND _asm_cmd "-defsym=RH850_CCRH=1")
      endif()
      list(APPEND _asm_cmd "${_start_asm_path}" "-o" "${_start_obj}")
    else()
      set(_asm_compiler "${CMAKE_C_COMPILER}")
      if("${_asm_compiler}" STREQUAL "")
        set(_asm_compiler "${CMAKE_CXX_COMPILER}")
      endif()
      set(_asm_cmd
        "${_asm_compiler}"
        "--target=${_ra_effective_triple}"
        "-mcpu=${_cpu}"
        "-I" "${_bsp_parent_dir}"
        "-I" "${_bsp_dir}/common"
      )
      if("${_abi}" STREQUAL "ccrh")
        list(APPEND _asm_cmd "-mabi=ccrh" "-Wa,-defsym,RH850_CCRH=1")
      endif()
      list(APPEND _asm_cmd "-c" "${_start_asm_path}" "-o" "${_start_obj}")
    endif()

    file(GLOB _bsp_common_incs "${_bsp_dir}/common/*.inc")
    add_custom_command(
      OUTPUT "${_start_obj}"
      COMMAND ${_asm_cmd}
      DEPENDS "${_start_asm_path}" ${_bsp_common_incs}
      COMMENT "Assembling RustAuto BSP startup ${_bsp_subdir}/${_start_asm} for ${TARGET_NAME} (${_board})"
      VERBATIM
    )

    set(_start_target "${_safe_target}_rustauto_board_start")
    add_custom_target("${_start_target}" DEPENDS "${_start_obj}")
    add_dependencies("${TARGET_NAME}" "${_start_target}")
    target_link_options("${TARGET_NAME}" PRIVATE "-nostartfiles")
    target_link_libraries("${TARGET_NAME}" PRIVATE "${_start_obj}")
    set_property(TARGET "${TARGET_NAME}" APPEND PROPERTY LINK_DEPENDS "${_start_obj}")

    if(_use_cxx)
      set(_entry_src "${_board_dir}/rustauto_board_entry.cpp")
      set(_entry_content
"extern int main(int argc, char **argv);\n\nextern \"C\" __attribute__((weak)) int rust_main(void) {\n  return main(0, static_cast<char **>(0));\n}\n"
      )
    else()
      set(_entry_src "${_board_dir}/rustauto_board_entry.c")
      set(_entry_content
"extern int main(int argc, char **argv);\n\n__attribute__((weak)) int rust_main(void) {\n  return main(0, (char **)0);\n}\n"
      )
    endif()
    _rustauto_write_if_changed("${_entry_src}" "${_entry_content}")
    list(APPEND _board_c_sources "${_entry_src}")
  endif()

  if(NOT RACB_SKIP_BOOT_HEADER AND NOT "${_boot_header}" STREQUAL "")
    if(_use_cxx)
      set(_boot_src "${_board_dir}/rustauto_boot_header.cpp")
      set(_extern_c_prefix "extern \"C\" ")
    else()
      set(_boot_src "${_board_dir}/rustauto_boot_header.c")
      set(_extern_c_prefix "")
    endif()

    if("${_boot_header}" STREQUAL "tc3xx_bmhd")
      # AURIX TC3xx UCB_BMHD0_ORIG & COPY (512 bytes each, BMI=0x00FE, BMHDID=0xB359,
      # STAD=0x80000000, IEEE 802.3 CRC-32=0x1E9D71CA, ~CRC=0xE1628E35, UNLOCKED=0x43211234).
      set(_boot_content
"#include <stdint.h>\n\ntypedef struct {\n  uint16_t bmi;\n  uint16_t bmhdid;\n  uint32_t stad;\n  uint32_t crcbmhd;\n  uint32_t crcbmhd_n;\n  uint8_t reserved0[480];\n  uint32_t confirmation;\n  uint8_t reserved1[12];\n} RustAutoTc3xxBmhd;\n\ntypedef char rustauto_tc3xx_bmhd_size_check[(sizeof(RustAutoTc3xxBmhd) == 512u) ? 1 : -1];\n\n${_extern_c_prefix}const RustAutoTc3xxBmhd __attribute__((section(\".bmhd_0\"), used, aligned(4)))\nRUSTAUTO_BMHD0_ORIG = {\n  0x00FEu,\n  0xB359u,\n  0x80000000u,\n  0x1E9D71CAu,\n  0xE1628E35u,\n  {0},\n  0x43211234u,\n  {0}\n};\n\n${_extern_c_prefix}const RustAutoTc3xxBmhd __attribute__((section(\".bmhd_0_copy\"), used, aligned(4)))\nRUSTAUTO_BMHD0_COPY = {\n  0x00FEu,\n  0xB359u,\n  0x80000000u,\n  0x1E9D71CAu,\n  0xE1628E35u,\n  {0},\n  0x43211234u,\n  {0}\n};\n"
      )
    elseif("${_boot_header}" STREQUAL "tc4xx_bmhd")
      # AURIX TC4xx DMU UCB_RTC_BMHD0_ORIG (SAL=0xAE404800, CRC=0xEDFCDA6C, ~CRC=0x12032593)
      # and COPY (SAL=0xAE405000, CRC=0xF9C9FFE2, ~CRC=0x0636001D), 512 bytes each.
      set(_boot_content
"#include <stdint.h>\n\ntypedef struct {\n  uint32_t sal;\n  uint16_t bmi;\n  uint16_t bmhdid;\n  uint32_t stad;\n  uint32_t crcbmhd;\n  uint32_t crcbmhd_n;\n  uint8_t reserved0[476];\n  uint32_t confirmation;\n  uint8_t reserved1[12];\n} RustAutoTc4xxBmhd;\n\ntypedef char rustauto_tc4xx_bmhd_size_check[(sizeof(RustAutoTc4xxBmhd) == 512u) ? 1 : -1];\n\n${_extern_c_prefix}const RustAutoTc4xxBmhd __attribute__((section(\".bmhd_0\"), used, aligned(4)))\nRUSTAUTO_BMHD0_ORIG = {\n  0xAE404800u,\n  0x000Fu,\n  0xB359u,\n  0x80000000u,\n  0xEDFCDA6Cu,\n  0x12032593u,\n  {0},\n  0x43211234u,\n  {0}\n};\n\n${_extern_c_prefix}const RustAutoTc4xxBmhd __attribute__((section(\".bmhd_0_copy\"), used, aligned(4)))\nRUSTAUTO_BMHD0_COPY = {\n  0xAE405000u,\n  0x000Fu,\n  0xB359u,\n  0x80000000u,\n  0xF9C9FFE2u,\n  0x0636001Du,\n  {0},\n  0x43211234u,\n  {0}\n};\n"
      )
    elseif("${_boot_header}" STREQUAL "rh850_opbt")
      # Renesas RH850/U2x Option Bytes (OPBT0..OPBT7, 32 bytes at 0xFF320080, OCD enabled).
      set(_boot_content
"#include <stdint.h>\n\ntypedef struct {\n  uint32_t words[8];\n} RustAutoRh850Opbt;\n\ntypedef char rustauto_rh850_opbt_size_check[(sizeof(RustAutoRh850Opbt) == 32u) ? 1 : -1];\n\n${_extern_c_prefix}const RustAutoRh850Opbt __attribute__((section(\".opbt\"), used, aligned(4)))\nRUSTAUTO_RH850_OPBT = {\n  {\n    0xFFFFFFFFu, 0xFFFFFFFFu, 0xFFFFFFFFu, 0xFFFFFFFFu,\n    0xFFFFFFFFu, 0xFFFFFFFFu, 0xFFFFFFFFu, 0xFFFFFFFFu\n  }\n};\n"
      )
    endif()

    _rustauto_write_if_changed("${_boot_src}" "${_boot_content}")
    list(APPEND _board_c_sources "${_boot_src}")
  endif()

  if(_board_c_sources)
    set(_board_obj_lib "${_safe_target}_rustauto_board")
    add_library("${_board_obj_lib}" OBJECT ${_board_c_sources})
    target_link_libraries("${TARGET_NAME}" PRIVATE "${_board_obj_lib}")
  endif()
endfunction()
