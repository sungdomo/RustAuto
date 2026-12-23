cmake_minimum_required(VERSION 3.20)
project(rustauto_cmake_demo LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

add_library(dsp_c STATIC src/dsp_c.c)
target_include_directories(dsp_c PUBLIC src)
target_compile_options(dsp_c PRIVATE -Wall -Werror -g)

add_executable(cmake_cpp_demo.elf src/main.cpp)
target_link_libraries(cmake_cpp_demo.elf PRIVATE dsp_c m)
target_compile_options(cmake_cpp_demo.elf PRIVATE -fno-exceptions -fno-rtti -Wall -Werror -g)
