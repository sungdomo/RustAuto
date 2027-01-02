# CMake toolchain file for RustAuto Renesas RH850 (C11 / C++17)
# Note: rustauto-common.cmake, rustauto-stack-check.cmake,
# rustauto-memory-report.cmake, rustauto-clang-tidy.cmake,
# rustauto-cargo-staticlib.cmake, and rustauto-cargo-build.cmake must remain in
# the same directory as this toolchain file.

set(CMAKE_SYSTEM_NAME Generic)
set(CMAKE_SYSTEM_PROCESSOR rh850)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-common.cmake")
rustauto_init_toolchain(
  TARGET_NAME "RH850"
  TARGET_TRIPLE "rh850-unknown-none-eabi"
  DEFAULT_CPU "rh850g4mh"
  ALLOWED_CPUS rh850g3m rh850g3kh rh850g4mh rh850g4mh-fxu
  DEFAULT_ABI "eabi"
  ALLOWED_ABIS eabi ccrh
  ALLOWED_BOARDS qemu iss silicon ram-hil
)
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-stack-check.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-memory-report.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-clang-tidy.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-cargo-staticlib.cmake")
