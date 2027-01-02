# Reusable post-link memory-usage reporting and CI budget-gating helper for RustAuto CMake builds.
#
# Usage:
#   include(rustauto-memory-report) # automatically included by tricore/rh850 toolchain files
#   rustauto_add_memory_report(my_firmware.elf
#     SCRIPT "${CMAKE_CURRENT_SOURCE_DIR}/memory.x"
#     BUDGET "${CMAKE_CURRENT_SOURCE_DIR}/memory_budget.json"
#     BASELINE "${CMAKE_CURRENT_SOURCE_DIR}/baseline.size.json"
#     MAX_USAGE "PFLASH0:80%" "DSPR0:75%"
#     MAX_DELTA "PFLASH0:4K" "DSPR0:5%"
#     TOP 20
#     JSON "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.size.json"
#     CSV "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.size.csv"
#     SECTIONS
#     SYMBOLS
#   )

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-common.cmake")

_rustauto_find_tool(_ra_size
  CACHE_VAR RUSTAUTO_SIZE
  EXECUTABLE rustauto-size
  DOC "Path to rustauto-size executable"
  OPTIONAL
  ALLOW_PATH_FALLBACK
  EXTRA_HINTS
    "${CMAKE_CURRENT_LIST_DIR}/../build/toolchain/bin"
    "${CMAKE_CURRENT_LIST_DIR}/../target/release"
    "${CMAKE_CURRENT_LIST_DIR}/../target/debug"
)
unset(_ra_size)

function(rustauto_add_memory_report TARGET_NAME)
  set(options SECTIONS SYMBOLS DEMANGLE)
  set(oneValueArgs SCRIPT PROFILE BUDGET BASELINE TOP JSON CSV MAP_FILE CREF_FILE GC_LOG MAP_JSON MAP_CSV)
  set(multiValueArgs MAX_USAGE MAX_DELTA REGION SEARCH_PATH EXTRA_ARGS)
  cmake_parse_arguments(RAMR "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(RAMR_UNPARSED_ARGUMENTS)
    message(FATAL_ERROR
      "rustauto_add_memory_report(${TARGET_NAME}): unexpected or unrecognized argument(s): ${RAMR_UNPARSED_ARGUMENTS}"
    )
  endif()
  if(RAMR_KEYWORDS_MISSING_VALUES)
    message(FATAL_ERROR
      "rustauto_add_memory_report(${TARGET_NAME}): missing value(s) for keyword(s): ${RAMR_KEYWORDS_MISSING_VALUES}"
    )
  endif()

  if(NOT RUSTAUTO_SIZE)
    message(FATAL_ERROR
      "rustauto-size not found. Build it with 'cargo build --release -p rustauto-size' "
      "or set -DRUSTAUTO_SIZE=/path/to/rustauto-size."
    )
  endif()

  set(_cmd "${RUSTAUTO_SIZE}" "$<TARGET_FILE:${TARGET_NAME}>")
  if(RAMR_SCRIPT)
    list(APPEND _cmd "--script" "${RAMR_SCRIPT}")
  endif()
  foreach(_sp IN LISTS RAMR_SEARCH_PATH)
    list(APPEND _cmd "-L" "${_sp}")
  endforeach()
  if(RAMR_PROFILE)
    list(APPEND _cmd "--profile" "${RAMR_PROFILE}")
  endif()
  if(RAMR_BUDGET)
    list(APPEND _cmd "--budget" "${RAMR_BUDGET}")
  endif()
  if(RAMR_BASELINE)
    list(APPEND _cmd "--baseline" "${RAMR_BASELINE}")
  endif()
  if(RAMR_SECTIONS)
    list(APPEND _cmd "--sections")
  endif()
  if(RAMR_SYMBOLS)
    list(APPEND _cmd "--symbols")
  endif()
  if(RAMR_DEMANGLE)
    list(APPEND _cmd "--demangle")
  endif()
  if(RAMR_TOP)
    list(APPEND _cmd "--top" "${RAMR_TOP}")
  endif()
  if(RAMR_JSON)
    list(APPEND _cmd "--json-out" "${RAMR_JSON}")
  endif()
  if(RAMR_CSV)
    list(APPEND _cmd "--csv-out" "${RAMR_CSV}")
  endif()
  foreach(_limit IN LISTS RAMR_MAX_USAGE)
    list(APPEND _cmd "--max-usage" "${_limit}")
  endforeach()
  foreach(_delta IN LISTS RAMR_MAX_DELTA)
    list(APPEND _cmd "--max-delta" "${_delta}")
  endforeach()
  foreach(_region IN LISTS RAMR_REGION)
    list(APPEND _cmd "--region" "${_region}")
  endforeach()
  if(RAMR_EXTRA_ARGS)
    list(APPEND _cmd ${RAMR_EXTRA_ARGS})
  endif()

  add_custom_command(TARGET "${TARGET_NAME}" POST_BUILD
    COMMAND ${_cmd}
    COMMENT "Running rustauto-size on $<TARGET_FILE_NAME:${TARGET_NAME}>"
    VERBATIM
  )

  add_custom_target("${TARGET_NAME}_memory_report"
    COMMAND ${_cmd}
    DEPENDS "${TARGET_NAME}"
    COMMENT "Reporting Flash and RAM utilization for ${TARGET_NAME}"
    VERBATIM
  )

  if(RAMR_MAP_FILE)
    set(_map_file "${RAMR_MAP_FILE}")
  else()
    set(_map_file "$<TARGET_PROPERTY:${TARGET_NAME},BINARY_DIR>/${TARGET_NAME}.map")
  endif()

  set(_map_cmd "${RUSTAUTO_SIZE}" "map" "${_map_file}")
  if(RAMR_SCRIPT)
    list(APPEND _map_cmd "--script" "${RAMR_SCRIPT}")
  endif()
  foreach(_sp IN LISTS RAMR_SEARCH_PATH)
    list(APPEND _map_cmd "-L" "${_sp}")
  endforeach()
  if(RAMR_PROFILE)
    list(APPEND _map_cmd "--profile" "${RAMR_PROFILE}")
  endif()
  if(RAMR_CREF_FILE)
    list(APPEND _map_cmd "--cref" "${RAMR_CREF_FILE}")
  endif()
  if(RAMR_GC_LOG)
    list(APPEND _map_cmd "--gc-sections-log" "${RAMR_GC_LOG}")
  endif()
  if(RAMR_SECTIONS)
    list(APPEND _map_cmd "--sections")
  endif()
  if(RAMR_SYMBOLS)
    list(APPEND _map_cmd "--symbols")
  endif()
  if(RAMR_DEMANGLE)
    list(APPEND _map_cmd "--demangle")
  endif()
  if(RAMR_TOP)
    list(APPEND _map_cmd "--top" "${RAMR_TOP}")
  endif()
  if(RAMR_MAP_JSON)
    list(APPEND _map_cmd "--json-out" "${RAMR_MAP_JSON}")
  endif()
  if(RAMR_MAP_CSV)
    list(APPEND _map_cmd "--csv-out" "${RAMR_MAP_CSV}")
  endif()
  foreach(_region IN LISTS RAMR_REGION)
    list(APPEND _map_cmd "--region" "${_region}")
  endforeach()

  # Standalone target (intentionally no DEPENDS on TARGET_NAME) so developers
  # can inspect the generated LLD map file even when linking fails on overflow.
  add_custom_target("${TARGET_NAME}_map_report"
    COMMAND ${_map_cmd}
    COMMENT "Analyzing LLD linker map for ${TARGET_NAME}"
    VERBATIM
  )
endfunction()
