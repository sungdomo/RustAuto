# Reusable opt-in clang-tidy automotive safety static analysis helper for
# RustAuto CMake builds (mirroring rustauto-stack-check.cmake).
#
# Usage:
#   include(rustauto-clang-tidy) # automatically included by tricore/rh850 toolchain files
#   rustauto_add_clang_tidy(my_firmware.elf
#     PRESET cpp17
#     JOBS 4
#     TEXT "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.clang-tidy.txt"
#     SARIF "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.clang-tidy.sarif"
#     COMPLIANCE_MATRIX "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.compliance.json"
#     COMPLIANCE_MATRIX_MD "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.compliance.md"
#     DEVIATION_REGISTER "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.deviations.json"
#     STRICT_DEVIATIONS
#   )

set(RUSTAUTO_CLANG_TIDY_JOBS "0" CACHE STRING
  "Default parallel worker count for rustauto_add_clang_tidy (0 = auto, 1 = serial)"
)

if(NOT DEFINED RUSTAUTO_CLANG_TIDY OR NOT EXISTS "${RUSTAUTO_CLANG_TIDY}")
  set(_ra_tidy_hints "")
  if(DEFINED ENV{RUSTAUTO_CLANG_TIDY} AND NOT "$ENV{RUSTAUTO_CLANG_TIDY}" STREQUAL "")
    set(_ra_env_tidy "$ENV{RUSTAUTO_CLANG_TIDY}")
    if(EXISTS "${_ra_env_tidy}" AND NOT IS_DIRECTORY "${_ra_env_tidy}")
      get_filename_component(_ra_env_abs "${_ra_env_tidy}" ABSOLUTE)
      get_filename_component(_ra_env_dir "${_ra_env_abs}" DIRECTORY)
      get_filename_component(_ra_env_name "${_ra_env_abs}" NAME)
      find_program(RUSTAUTO_CLANG_TIDY
        NAMES "${_ra_env_name}"
        PATHS "${_ra_env_dir}"
        NO_DEFAULT_PATH
      )
    elseif(IS_DIRECTORY "${_ra_env_tidy}")
      list(APPEND _ra_tidy_hints "${_ra_env_tidy}")
    endif()
  endif()
  if(NOT RUSTAUTO_CLANG_TIDY)
    if(DEFINED RUSTAUTO_TOOLCHAIN_DIR)
      list(APPEND _ra_tidy_hints "${RUSTAUTO_TOOLCHAIN_DIR}/bin")
    endif()
    list(APPEND _ra_tidy_hints
      "${CMAKE_CURRENT_LIST_DIR}/../build/toolchain/bin"
      "${CMAKE_CURRENT_LIST_DIR}/../build/llvm-rustc/bin"
    )
    find_program(RUSTAUTO_CLANG_TIDY
      NAMES clang-tidy
      HINTS ${_ra_tidy_hints}
    )
  endif()
endif()

if(NOT DEFINED RUSTAUTO_CLANG_TIDY_REPORT OR NOT EXISTS "${RUSTAUTO_CLANG_TIDY_REPORT}")
  set(_ra_report_hints "")
  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR)
    list(APPEND _ra_report_hints "${RUSTAUTO_TOOLCHAIN_DIR}/scripts")
  endif()
  if(RUSTAUTO_CLANG_TIDY AND EXISTS "${RUSTAUTO_CLANG_TIDY}")
    get_filename_component(_ra_tidy_bin_dir "${RUSTAUTO_CLANG_TIDY}" DIRECTORY)
    list(APPEND _ra_report_hints "${_ra_tidy_bin_dir}/../scripts")
  endif()
  list(APPEND _ra_report_hints "${CMAKE_CURRENT_LIST_DIR}/../scripts")
  find_file(RUSTAUTO_CLANG_TIDY_REPORT
    NAMES clang-tidy-report.py
    HINTS ${_ra_report_hints}
    NO_DEFAULT_PATH
  )
endif()

function(_rustauto_resolve_clang_tidy_preset PRESET_NAME OUT_VAR)
  if(PRESET_NAME STREQUAL "c11")
    set(_preset_file "c11-automotive.clang-tidy")
  elseif(PRESET_NAME STREQUAL "cpp17")
    set(_preset_file "cpp17-automotive.clang-tidy")
  else()
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(): unsupported PRESET='${PRESET_NAME}'. "
      "Supported values: c11, cpp17."
    )
  endif()

  set(_candidates
    "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/clang-tidy/${_preset_file}"
  )
  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR)
    list(APPEND _candidates
      "${RUSTAUTO_TOOLCHAIN_DIR}/share/rustauto/clang-tidy/${_preset_file}"
    )
  endif()
  list(APPEND _candidates
    "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../share/rustauto/clang-tidy/${_preset_file}"
  )

  foreach(_cand IN LISTS _candidates)
    if(EXISTS "${_cand}" AND NOT IS_DIRECTORY "${_cand}")
      get_filename_component(_cand_abs "${_cand}" ABSOLUTE)
      set(${OUT_VAR} "${_cand_abs}" PARENT_SCOPE)
      return()
    endif()
  endforeach()

  message(FATAL_ERROR
    "rustauto_add_clang_tidy(): could not locate curated preset '${_preset_file}' "
    "(searched: ${_candidates})."
  )
endfunction()

function(rustauto_add_clang_tidy TARGET_NAME)
  set(options NO_WARNINGS_AS_ERRORS NO_POST_BUILD STRICT_DEVIATIONS)
  set(oneValueArgs
    PRESET CONFIG BUILD_DIR TEXT SARIF HEADER_FILTER JOBS
    COMPLIANCE_MATRIX COMPLIANCE_MATRIX_MD COMPLIANCE_MATRIX_CSV
    DEVIATION_REGISTER TAXONOMY SUPPRESSIONS
  )
  set(multiValueArgs SOURCES EXTRA_ARGS)
  cmake_parse_arguments(RACT "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(RACT_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(${TARGET_NAME}): unexpected or unrecognized argument(s): ${RACT_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(RACT_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(${TARGET_NAME}): missing value(s) for keyword(s): ${RACT_KEYWORDS_MISSING_VALUES}"
    )
  endif()
  if(RACT_PRESET AND RACT_CONFIG)
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(${TARGET_NAME}): cannot specify both PRESET and CONFIG."
    )
  endif()

  if(DEFINED RACT_JOBS)
    set(_jobs "${RACT_JOBS}")
  elseif(DEFINED RUSTAUTO_CLANG_TIDY_JOBS)
    set(_jobs "${RUSTAUTO_CLANG_TIDY_JOBS}")
  else()
    set(_jobs "0")
  endif()
  if(NOT "${_jobs}" MATCHES "^[0-9]+$")
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(${TARGET_NAME}): invalid JOBS='${_jobs}'. "
      "Expected a non-negative integer (0 for auto, 1 for serial)."
    )
  endif()

  if(NOT RUSTAUTO_CLANG_TIDY)
    message(FATAL_ERROR
      "clang-tidy not found. Build it with 'make build-llvm && make install-toolchain' "
      "or set -DRUSTAUTO_CLANG_TIDY=/path/to/clang-tidy."
    )
  endif()

  set(_config_file "")
  if(RACT_PRESET)
    _rustauto_resolve_clang_tidy_preset("${RACT_PRESET}" _config_file)
  elseif(RACT_CONFIG)
    if(NOT EXISTS "${RACT_CONFIG}" OR IS_DIRECTORY "${RACT_CONFIG}")
      message(FATAL_ERROR
        "rustauto_add_clang_tidy(${TARGET_NAME}): CONFIG file '${RACT_CONFIG}' does not exist."
      )
    endif()
    get_filename_component(_config_file "${RACT_CONFIG}" ABSOLUTE)
  endif()

  set(_build_dir "${CMAKE_BINARY_DIR}")
  if(RACT_BUILD_DIR)
    set(_build_dir "${RACT_BUILD_DIR}")
  endif()

  set(_sources "")
  if(RACT_SOURCES)
    set(_raw_sources ${RACT_SOURCES})
  else()
    get_target_property(_raw_sources "${TARGET_NAME}" SOURCES)
    if(NOT _raw_sources)
      set(_raw_sources "")
    endif()
  endif()

  get_target_property(_target_src_dir "${TARGET_NAME}" SOURCE_DIR)
  if(NOT _target_src_dir)
    set(_target_src_dir "${CMAKE_CURRENT_SOURCE_DIR}")
  endif()

  foreach(_src IN LISTS _raw_sources)
    if(_src MATCHES "\\.(c|cc|cpp|cxx)$")
      if(IS_ABSOLUTE "${_src}")
        list(APPEND _sources "${_src}")
      else()
        list(APPEND _sources "${_target_src_dir}/${_src}")
      endif()
    endif()
  endforeach()

  if(NOT _sources)
    message(FATAL_ERROR
      "rustauto_add_clang_tidy(${TARGET_NAME}): no C/C++ source files found; pass SOURCES explicitly."
    )
  endif()

  set_target_properties("${TARGET_NAME}" PROPERTIES EXPORT_COMPILE_COMMANDS ON)

  list(LENGTH _sources _num_sources)
  set(_use_report_wrapper FALSE)
  if(RACT_TEXT OR RACT_SARIF OR RACT_COMPLIANCE_MATRIX OR RACT_COMPLIANCE_MATRIX_MD OR RACT_COMPLIANCE_MATRIX_CSV OR RACT_DEVIATION_REGISTER OR RACT_STRICT_DEVIATIONS OR RACT_TAXONOMY OR RACT_SUPPRESSIONS)
    if(NOT RUSTAUTO_CLANG_TIDY_REPORT OR NOT EXISTS "${RUSTAUTO_CLANG_TIDY_REPORT}")
      message(FATAL_ERROR
        "rustauto_add_clang_tidy(${TARGET_NAME}): clang-tidy-report.py is required for TEXT/SARIF/compliance export "
        "but was not found in '${RUSTAUTO_TOOLCHAIN_DIR}/scripts' or '${CMAKE_CURRENT_FUNCTION_LIST_DIR}/../scripts'."
      )
    endif()
    find_package(Python3 REQUIRED COMPONENTS Interpreter)
    set(_use_report_wrapper TRUE)
  elseif(_num_sources GREATER 1 AND RUSTAUTO_CLANG_TIDY_REPORT AND EXISTS "${RUSTAUTO_CLANG_TIDY_REPORT}")
    find_package(Python3 QUIET COMPONENTS Interpreter)
    if(Python3_Interpreter_FOUND)
      set(_use_report_wrapper TRUE)
    endif()
  endif()

  if(_use_report_wrapper)
    set(_cmd
      "${Python3_EXECUTABLE}"
      "${RUSTAUTO_CLANG_TIDY_REPORT}"
      "--clang-tidy" "${RUSTAUTO_CLANG_TIDY}"
      "-p" "${_build_dir}"
      "--jobs" "${_jobs}"
    )
    if(_config_file)
      list(APPEND _cmd "--config-file" "${_config_file}")
    endif()
    if(RACT_HEADER_FILTER)
      list(APPEND _cmd "--header-filter" "${RACT_HEADER_FILTER}")
    endif()
    if(RACT_NO_WARNINGS_AS_ERRORS)
      list(APPEND _cmd "--warnings-as-errors=")
    else()
      list(APPEND _cmd "--warnings-as-errors=*")
    endif()
    if(RACT_TEXT)
      list(APPEND _cmd "--text" "${RACT_TEXT}")
    endif()
    if(RACT_SARIF)
      list(APPEND _cmd "--sarif" "${RACT_SARIF}")
    endif()
    if(RACT_TAXONOMY)
      list(APPEND _cmd "--taxonomy" "${RACT_TAXONOMY}")
    endif()
    if(RACT_SUPPRESSIONS)
      list(APPEND _cmd "--suppressions" "${RACT_SUPPRESSIONS}")
    endif()
    if(RACT_COMPLIANCE_MATRIX)
      list(APPEND _cmd "--compliance-matrix" "${RACT_COMPLIANCE_MATRIX}")
    endif()
    if(RACT_COMPLIANCE_MATRIX_MD)
      list(APPEND _cmd "--compliance-matrix-md" "${RACT_COMPLIANCE_MATRIX_MD}")
    endif()
    if(RACT_COMPLIANCE_MATRIX_CSV)
      list(APPEND _cmd "--compliance-matrix-csv" "${RACT_COMPLIANCE_MATRIX_CSV}")
    endif()
    if(RACT_DEVIATION_REGISTER)
      list(APPEND _cmd "--deviation-register" "${RACT_DEVIATION_REGISTER}")
    endif()
    if(RACT_STRICT_DEVIATIONS)
      list(APPEND _cmd "--strict-deviations")
    endif()
    foreach(_arg IN LISTS RACT_EXTRA_ARGS)
      list(APPEND _cmd "--extra-arg=${_arg}")
    endforeach()
    list(APPEND _cmd ${_sources})
  else()
    set(_cmd "${RUSTAUTO_CLANG_TIDY}" "-p" "${_build_dir}")
    if(_config_file)
      list(APPEND _cmd "--config-file=${_config_file}")
    endif()
    if(RACT_HEADER_FILTER)
      list(APPEND _cmd "--header-filter=${RACT_HEADER_FILTER}")
    endif()
    if(RACT_NO_WARNINGS_AS_ERRORS)
      list(APPEND _cmd "--warnings-as-errors=")
    else()
      list(APPEND _cmd "--warnings-as-errors=*")
    endif()
    if(RACT_EXTRA_ARGS)
      list(APPEND _cmd ${RACT_EXTRA_ARGS})
    endif()
    list(APPEND _cmd ${_sources})
  endif()

  if(NOT RACT_NO_POST_BUILD)
    add_custom_command(TARGET "${TARGET_NAME}" POST_BUILD
      COMMAND ${_cmd}
      COMMENT "Running clang-tidy automotive safety checks on ${TARGET_NAME}"
      VERBATIM
    )
  endif()

  add_custom_target("${TARGET_NAME}_clang_tidy"
    COMMAND ${_cmd}
    COMMENT "Running clang-tidy automotive safety checks on ${TARGET_NAME}"
    VERBATIM
  )
endfunction()
