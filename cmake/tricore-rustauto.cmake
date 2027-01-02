# CMake toolchain file for RustAuto Infineon AURIX TriCore (C11 / C++17)
# Note: rustauto-common.cmake, rustauto-stack-check.cmake,
# rustauto-memory-report.cmake, rustauto-clang-tidy.cmake,
# rustauto-cargo-staticlib.cmake, and rustauto-cargo-build.cmake must remain in
# the same directory as this toolchain file.

set(CMAKE_SYSTEM_NAME Generic)
set(CMAKE_SYSTEM_PROCESSOR tricore)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-common.cmake")
rustauto_init_toolchain(
  TARGET_NAME "TriCore"
  TARGET_TRIPLE "tricore-unknown-none-eabi"
  DEFAULT_CPU "tc37x"
  ALLOWED_CPUS tc27x tc37x tc39x tc49x tc4dx
  DEFAULT_ABI "eabi"
  ALLOWED_ABIS eabi
  ALLOWED_BOARDS qemu silicon ram-hil
)
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-stack-check.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-memory-report.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-clang-tidy.cmake")
include("${CMAKE_CURRENT_LIST_DIR}/rustauto-cargo-staticlib.cmake")
