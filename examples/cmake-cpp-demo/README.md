# `cmake-cpp-demo`

Standalone CMake example building a C11 static library (`dsp_c`) linked into a freestanding C++17 executable (`cmake_cpp_demo.elf`) using RustAuto's CMake toolchain files (`../../cmake/tricore-rustauto.cmake` and `../../cmake/rh850-rustauto.cmake`) and Clang `multilib.yaml` runtimes.

## Supported Toolchain & CPU Configurations

| Toolchain File | `-DRUSTAUTO_CPU=` | Multilib | ELF `e_flags` |
| :--- | :--- | :--- | :---: |
| `../../cmake/tricore-rustauto.cmake` | `tc37x` | `tricore/tc162` | `0x100000` |
| `../../cmake/tricore-rustauto.cmake` | `tc49x` | `tricore/tc18` | `0x80000` |
| `../../cmake/rh850-rustauto.cmake` | `rh850g3m` | `rh850/g3m` | `0x101501` |
| `../../cmake/rh850-rustauto.cmake` | `rh850g4mh` | `rh850/g4mh` | `0x301501` |

## Prerequisites

The CMake toolchain files automatically detect the RustAuto toolchain from:
1. `-DRUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain` (or `RUSTAUTO_TOOLCHAIN_DIR` environment variable)
2. `../../build/toolchain` (source checkout after `make install-toolchain`)
3. `../../toolchain` (extracted release archive)

## Build Commands

From this directory (`examples/cmake-cpp-demo`):

```bash
# TriCore TC1.6.2 (tc37x)
cmake -S . -B build/tc37x -DCMAKE_TOOLCHAIN_FILE=../../cmake/tricore-rustauto.cmake -DRUSTAUTO_CPU=tc37x -DCMAKE_BUILD_TYPE=Release
cmake --build build/tc37x

# TriCore TC1.8 (tc49x)
cmake -S . -B build/tc49x -DCMAKE_TOOLCHAIN_FILE=../../cmake/tricore-rustauto.cmake -DRUSTAUTO_CPU=tc49x -DCMAKE_BUILD_TYPE=Release
cmake --build build/tc49x

# RH850 G3M (rh850g3m)
cmake -S . -B build/rh850g3m -DCMAKE_TOOLCHAIN_FILE=../../cmake/rh850-rustauto.cmake -DRUSTAUTO_CPU=rh850g3m -DCMAKE_BUILD_TYPE=Release
cmake --build build/rh850g3m

# RH850 G4MH (rh850g4mh)
cmake -S . -B build/rh850g4mh -DCMAKE_TOOLCHAIN_FILE=../../cmake/rh850-rustauto.cmake -DRUSTAUTO_CPU=rh850g4mh -DCMAKE_BUILD_TYPE=Release
cmake --build build/rh850g4mh
```

If you installed the toolchain to a custom prefix via `./scripts/install-release.sh --prefix /opt/rustauto`, pass `-DRUSTAUTO_TOOLCHAIN_DIR=/opt/rustauto` to `cmake`.
