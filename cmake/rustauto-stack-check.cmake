# Reusable post-link strict stack and CSA verification helper for RustAuto CMake builds.
#
# Usage:
#   include(rustauto-stack-check) # automatically included by tricore/rh850 toolchain files
#   rustauto_add_stack_check(my_firmware.elf
#     CONFIG "${CMAKE_CURRENT_SOURCE_DIR}/stack_config.json"
#     CSV "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.stack.csv"
#     SARIF "${CMAKE_CURRENT_BINARY_DIR}/my_firmware.stack.sarif"
#   )

if(NOT DEFINED RUSTAUTO_STACK_ANALYZER OR NOT EXISTS "${RUSTAUTO_STACK_ANALYZER}")
  set(_ra_analyzer_hints "")
  if(DEFINED ENV{RUSTAUTO_STACK_ANALYZER})
    list(APPEND _ra_analyzer_hints "$ENV{RUSTAUTO_STACK_ANALYZER}")
  endif()
  if(DEFINED RUSTAUTO_TOOLCHAIN_DIR)
    list(APPEND _ra_analyzer_hints "${RUSTAUTO_TOOLCHAIN_DIR}/bin")
  endif()
  list(APPEND _ra_analyzer_hints
    "${CMAKE_CURRENT_LIST_DIR}/../build/toolchain/bin"
    "${CMAKE_CURRENT_LIST_DIR}/../target/release"
    "${CMAKE_CURRENT_LIST_DIR}/../target/debug"
  )
  find_program(RUSTAUTO_STACK_ANALYZER
    NAMES rustauto-stack-analyzer
    HINTS ${_ra_analyzer_hints}
  )
endif()

function(rustauto_add_stack_check TARGET_NAME)
  set(options NO_STRICT)
  set(oneValueArgs CONFIG CSV SARIF DOT MAX_STACK MAX_CSA)
  set(multiValueArgs ENTRY ISR EXTRA_ARGS)
  cmake_parse_arguments(RASC "${options}" "${oneValueArgs}" "${multiValueArgs}" ${ARGN})

  if(NOT RUSTAUTO_STACK_ANALYZER)
    message(FATAL_ERROR
      "rustauto-stack-analyzer not found. Build it with 'cargo build --release -p rustauto-stack-analyzer' "
      "or set -DRUSTAUTO_STACK_ANALYZER=/path/to/rustauto-stack-analyzer."
    )
  endif()

  set(_cmd "${RUSTAUTO_STACK_ANALYZER}" "$<TARGET_FILE:${TARGET_NAME}>")
  if(NOT RASC_NO_STRICT)
    list(APPEND _cmd "--strict")
  endif()
  if(RASC_CONFIG)
    list(APPEND _cmd "--config" "${RASC_CONFIG}")
  endif()
  if(RASC_MAX_STACK)
    list(APPEND _cmd "--max-stack" "${RASC_MAX_STACK}")
  endif()
  if(RASC_MAX_CSA)
    list(APPEND _cmd "--max-csa" "${RASC_MAX_CSA}")
  endif()
  if(RASC_CSV)
    list(APPEND _cmd "--csv" "${RASC_CSV}")
  endif()
  if(RASC_SARIF)
    list(APPEND _cmd "--sarif" "${RASC_SARIF}")
  endif()
  if(RASC_DOT)
    list(APPEND _cmd "--dot" "${RASC_DOT}")
  endif()
  foreach(_entry IN LISTS RASC_ENTRY)
    list(APPEND _cmd "--entry" "${_entry}")
  endforeach()
  foreach(_isr IN LISTS RASC_ISR)
    list(APPEND _cmd "--isr" "${_isr}")
  endforeach()
  if(RASC_EXTRA_ARGS)
    list(APPEND _cmd ${RASC_EXTRA_ARGS})
  endif()

  add_custom_command(TARGET "${TARGET_NAME}" POST_BUILD
    COMMAND ${_cmd}
    COMMENT "Running rustauto-stack-analyzer on $<TARGET_FILE_NAME:${TARGET_NAME}>"
    VERBATIM
  )

  add_custom_target("${TARGET_NAME}_stack_check"
    COMMAND ${_cmd}
    DEPENDS "${TARGET_NAME}"
    COMMENT "Verifying worst-case stack and CSA budgets for ${TARGET_NAME}"
    VERBATIM
  )
endfunction()
