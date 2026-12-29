cmake_minimum_required(VERSION 3.20)
project(rustauto_cmake_demo LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(dsp_c STATIC src/dsp_c.c)
target_include_directories(dsp_c PUBLIC src)
target_compile_options(dsp_c PRIVATE -Wall -Werror -g)

add_executable(cmake_cpp_demo.elf src/main.cpp)
target_link_libraries(cmake_cpp_demo.elf PRIVATE dsp_c m)
target_compile_options(cmake_cpp_demo.elf PRIVATE -fno-exceptions -fno-rtti -Wall -Werror -g)

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust staticlib into cmake_cpp_demo.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C/C++ and Rust staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_dsp_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_dsp_extra_args THIN_LTO)
    target_compile_options(dsp_c PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_dsp
    CRATE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/rust_dsp"
    HEADER "rust_dsp.h"
    CBINDGEN_CONFIG "${CMAKE_CURRENT_SOURCE_DIR}/rust_dsp/cbindgen.toml"
    OFFLINE
    ${_rust_dsp_extra_args}
  )
  target_link_libraries(cmake_cpp_demo.elf PRIVATE rust_dsp)
  target_compile_definitions(cmake_cpp_demo.elf PRIVATE RUSTAUTO_WITH_RUST_STATICLIB=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check(cmake_cpp_demo.elf
    CSV "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.stack.csv"
    SARIF "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" OFF)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images(cmake_cpp_demo.elf
    HEX "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.hex"
    SREC "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.srec"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C/C++ sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  rustauto_add_clang_tidy(dsp_c
    PRESET c11
    TEXT "${CMAKE_CURRENT_BINARY_DIR}/dsp_c.clang-tidy.txt"
    SARIF "${CMAKE_CURRENT_BINARY_DIR}/dsp_c.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy(cmake_cpp_demo.elf
    PRESET cpp17
    TEXT "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.clang-tidy.txt"
    SARIF "${CMAKE_CURRENT_BINARY_DIR}/cmake_cpp_demo.clang-tidy.sarif"
  )
endif()
