# CMake toolchain file for RustAuto Renesas RH850 (C11 / C++17)
# Note: rustauto-common.cmake and rustauto-stack-check.cmake must remain in the
# same directory as this toolchain file.

set(CMAKE_SYSTEM_NAME Generic)
set(CMAKE_SYSTEM_PROCESSOR rh850)
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-common.cmake")
rustauto_init_toolchain(
  TARGET_NAME "RH850"
  DEFAULT_CPU "rh850g4mh"
  ALLOWED_CPUS rh850g3m rh850g3kh rh850g4mh rh850g4mh-fxu
)

set(_ra_triple "rh850-unknown-none-eabi")
set(_ra_bin "${RUSTAUTO_TOOLCHAIN_DIR}/bin")

set(CMAKE_C_COMPILER "${_ra_bin}/clang")
set(CMAKE_CXX_COMPILER "${_ra_bin}/clang++")
set(CMAKE_ASM_COMPILER "${_ra_bin}/clang")
set(CMAKE_AR "${_ra_bin}/llvm-ar" CACHE FILEPATH "Archiver")
set(CMAKE_C_ARCHIVE_CREATE "<CMAKE_AR> rcsD <TARGET> <OBJECTS>")
set(CMAKE_CXX_ARCHIVE_CREATE "<CMAKE_AR> rcsD <TARGET> <OBJECTS>")
set(CMAKE_C_ARCHIVE_FINISH "true")
set(CMAKE_CXX_ARCHIVE_FINISH "true")
set(CMAKE_OBJCOPY "${_ra_bin}/llvm-objcopy" CACHE FILEPATH "Objcopy")
set(CMAKE_OBJDUMP "${_ra_bin}/llvm-objdump" CACHE FILEPATH "Objdump")
set(CMAKE_SIZE "${_ra_bin}/llvm-size" CACHE FILEPATH "Size")
set(CMAKE_LINKER "${_ra_bin}/ld.lld" CACHE FILEPATH "Linker")

set(CMAKE_C_COMPILER_TARGET "${_ra_triple}")
set(CMAKE_CXX_COMPILER_TARGET "${_ra_triple}")
set(CMAKE_ASM_COMPILER_TARGET "${_ra_triple}")

set(CMAKE_C_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}")
set(CMAKE_CXX_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}")
set(CMAKE_ASM_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}")
set(CMAKE_EXE_LINKER_FLAGS_INIT "-mcpu=${RUSTAUTO_CPU}")

set(CMAKE_FIND_ROOT_PATH "${RUSTAUTO_TOOLCHAIN_DIR}/lib/clang-runtimes")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)

include("${CMAKE_CURRENT_LIST_DIR}/rustauto-stack-check.cmake")
