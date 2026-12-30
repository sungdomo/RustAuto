use super::*;
use crate::ResolvedAssets;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::CatalogTarget;

pub fn render_silicon_boot_header(target: &CatalogTarget, board: BoardMode) -> &'static str {
    if board != BoardMode::Silicon {
        return "";
    }
    match target.cpu_profile {
        CpuProfile::Tc162 => {
            r#"
use rustauto_bmhd::{BMI_TC3XX_DEFAULT, Tc3xxBmhd};

#[unsafe(link_section = ".bmhd_0")]
#[used]
static BMHD0_ORIG: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);

#[unsafe(link_section = ".bmhd_0_copy")]
#[used]
static BMHD0_COPY: Tc3xxBmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
"#
        }
        CpuProfile::Tc18 => {
            r#"
use rustauto_bmhd::{BMI_TC4XX_DEFAULT, Tc4xxBmhd};

#[unsafe(link_section = ".bmhd_0")]
#[used]
static BMHD0_ORIG: Tc4xxBmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);

#[unsafe(link_section = ".bmhd_0_copy")]
#[used]
static BMHD0_COPY: Tc4xxBmhd = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0x8000_0000);
"#
        }
        CpuProfile::G3m | CpuProfile::G4mh => {
            r#"
use rustauto_bmhd::Rh850OptionBytes;

#[unsafe(link_section = ".opbt")]
#[used]
static RH850_OPBT: Rh850OptionBytes = Rh850OptionBytes::default_u2x();
"#
        }
    }
}

pub fn render_nostd_main_rs() -> &'static str {
    r#"#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(10);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let prev = COUNTER.fetch_add(black_box(15), Ordering::SeqCst);
    let cur = COUNTER.load(Ordering::Acquire);
    let q = (black_box(125u32) / black_box(5u32))
        .wrapping_add(prev)
        .wrapping_add(cur);
    let fp = ((black_box(3.5f32) * black_box(4.0f32)) + black_box(2.0f32)) as u32;
    q.wrapping_add(fp)
}
"#
}

pub fn render_nostd_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_nostd_main_rs();
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_std_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_std_main_rs();
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_c_ffi_main_rs_for(target: &CatalogTarget, board: BoardMode) -> String {
    let base = render_c_ffi_main_rs(target);
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base.to_string()
    } else {
        format!("{base}{header}")
    }
}

pub fn render_std_main_rs() -> &'static str {
    r#"use std::panic::catch_unwind;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

const CAP: usize = 128;
static BUF: [AtomicU8; CAP] = [const { AtomicU8::new(0) }; CAP];
static LEN: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_putc(c: i32) -> i32 {
    let idx = LEN.fetch_add(1, Ordering::Relaxed);
    if idx < CAP {
        BUF[idx].store(c as u8, Ordering::Relaxed);
    }
    c & 0xFF
}

fn main() -> ExitCode {
    let values: Vec<u32> = (1..=5u32).map(|i| i * i).collect();
    let sum: u32 = values.iter().sum();
    if sum != 55 {
        return ExitCode::from(1);
    }

    let msg = format!("sum={sum}");
    println!("{msg}");

    let caught = catch_unwind(|| -> i32 {
        panic!("rustauto-std-check");
    });
    if caught.is_ok() {
        return ExitCode::from(2);
    }

    ExitCode::from(0)
}
"#
}

pub fn render_c_ffi_main_rs(target: &CatalogTarget) -> &'static str {
    if target.os == "rustauto" {
        r#"use std::hint::black_box;
use std::process::ExitCode;

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

use ffi::{SensorSample, c_sensor_scale, cpp_pid_eval};

fn main() -> ExitCode {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // SAFETY: `c_sensor_scale` is a C ABI function compiled into `libnative_drivers.a`
    // that reads `sample` by value and writes an initialized `i32` to `bias`.
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // SAFETY: `cpp_pid_eval` is a C ABI wrapper over stateless C++17 arithmetic
    // compiled into `libnative_drivers.a` with no pointer dereferences.
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    let total = c_res + bias + cpp_res;
    if total == 182 {
        ExitCode::from(0)
    } else {
        ExitCode::from(1)
    }
}
"#
    } else {
        r#"#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

use ffi::{SensorSample, c_sensor_scale, cpp_pid_eval};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // SAFETY: `c_sensor_scale` is a C ABI function compiled into `libnative_drivers.a`
    // that reads `sample` by value and writes an initialized `i32` to `bias`.
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // SAFETY: `cpp_pid_eval` is a C ABI wrapper over stateless C++17 arithmetic
    // compiled into `libnative_drivers.a` with no pointer dereferences.
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    (c_res + bias + cpp_res) as u32
}
"#
    }
}

pub fn render_c_ffi_header() -> &'static str {
    r#"#ifndef RUSTAUTO_NATIVE_H
#define RUSTAUTO_NATIVE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SensorSample {
  int32_t raw;
  int32_t gain;
} SensorSample;

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out);
int32_t cpp_pid_eval(int32_t e0, int32_t e1);

#ifdef __cplusplus
}
#endif

#endif
"#
}

pub fn render_c_ffi_c() -> &'static str {
    r#"#include "native.h"

int32_t c_sensor_scale(SensorSample s, int32_t *bias_out) {
  int32_t scaled = s.raw * s.gain;
  if (bias_out)
    *bias_out = scaled + 7;
  return scaled - 3;
}
"#
}

pub fn render_c_ffi_cpp() -> &'static str {
    r#"#include "native.h"

#include <cstdint>

class PidAccumulator {
  int32_t kp_;
  int32_t ki_;
  int32_t integral_{0};

public:
  constexpr PidAccumulator(int32_t kp, int32_t ki) : kp_(kp), ki_(ki) {}
  int32_t step(int32_t err) {
    integral_ += err;
    return kp_ * err + ki_ * integral_;
  }
};

extern "C" int32_t cpp_pid_eval(int32_t e0, int32_t e1) {
  PidAccumulator pid(3, 2);
  return pid.step(e0) + pid.step(e1);
}
"#
}

pub fn render_cmake_lists(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = assets.cmake_dir.join(toolchain_file_name);
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));
    let memory_profile = if target.arch == Architecture::Rh850 {
        "rh850-u2x"
    } else if target.triple.contains("tc18") {
        "tricore-tc4xx"
    } else {
        "tricore-tc3xx"
    };

    format!(
        r#"cmake_minimum_required(VERSION 3.20)
# Configure and build with CMakePresets.json:
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="{toolchain_dir}" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(dsp_c STATIC src/dsp_c.c)
target_include_directories(dsp_c PUBLIC src)
target_compile_options(dsp_c PRIVATE -Wall -Werror -g)

add_executable({project_name}.elf src/main.cpp)
target_link_libraries({project_name}.elf PRIVATE dsp_c m)
target_compile_options({project_name}.elf PRIVATE -fno-exceptions -fno-rtti -Wall -Werror -g)

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust staticlib into {project_name}.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C/C++ and Rust staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_dsp_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_dsp_extra_args THIN_LTO)
    target_compile_options(dsp_c PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_dsp
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp"
    HEADER "rust_dsp.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp/cbindgen.toml"
    OFFLINE
    ${{_rust_dsp_extra_args}}
  )
  target_link_libraries({project_name}.elf PRIVATE rust_dsp)
  target_compile_definitions({project_name}.elf PRIVATE RUSTAUTO_WITH_RUST_STATICLIB=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check({project_name}.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images({project_name}.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.srec"
  )
endif()

option(RUSTAUTO_ENABLE_MEMORY_REPORT "Report per-region Flash and RAM usage via rustauto-size after linking" ON)
if(RUSTAUTO_ENABLE_MEMORY_REPORT AND COMMAND rustauto_add_memory_report)
  rustauto_add_memory_report({project_name}.elf
    PROFILE {memory_profile}
    JSON "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.size.json"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C/C++ sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(dsp_c
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy({project_name}.elf
    PRESET cpp17
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
        cpu = cpu,
        cmake_ident = cmake_ident,
        project_name = project_name,
    )
}

pub fn render_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = escape_quoted(&path_str(&assets.cmake_dir.join(toolchain_file_name)));
    let toolchain_dir = escape_quoted(&path_str(&assets.prefix_dir));
    let project_label = escape_quoted(project_name);
    let cpu_escaped = escape_quoted(cpu);
    let abi_escaped = escape_quoted(target.abi);

    format!(
        r#"{{
  "version": 6,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 25,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "{toolchain_dir}",
        "RUSTAUTO_CPU": "{cpu_escaped}",
        "RUSTAUTO_ABI": "{abi_escaped}",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "{project_label} Debug ({cpu_escaped})",
      "description": "Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "{project_label} Release ({cpu_escaped})",
      "description": "Optimized release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "{project_label} Analyze ({cpu_escaped})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu_escaped})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu_escaped})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu_escaped})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
    )
}

pub fn render_cmake_dsp_h() -> &'static str {
    r#"#ifndef RUSTAUTO_DSP_C_H
#define RUSTAUTO_DSP_C_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
  int32_t acc;
  uint32_t crc;
} DspState;

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain);

#ifdef __cplusplus
}
#endif

#endif
"#
}

pub fn render_cmake_dsp_c() -> &'static str {
    r#"#include "dsp_c.h"

#include <math.h>

void dsp_update(DspState *st, const int16_t *samples, size_t n, float gain) {
  if (!st || !samples)
    return;
  uint32_t h = st->crc ? st->crc : 2166136261u;
  int32_t acc = st->acc;
  for (size_t i = 0; i < n; ++i) {
    float scaled = (float)samples[i] * gain;
    int32_t v = (int32_t)floorf(scaled + 0.5f);
    acc += v;
    h = (h ^ (uint32_t)acc) * 16777619u;
  }
  st->acc = acc;
  st->crc = h;
}
"#
}

pub fn render_cmake_main_cpp() -> &'static str {
    r#"#include "dsp_c.h"
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
#include "rust_dsp.h"
#endif

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <optional>

static std::optional<int32_t> bounded_bias(int32_t x) {
  if (x < -100 || x > 100)
    return std::nullopt;
  return std::clamp(x, -50, 50);
}

int main() {
  std::array<int16_t, 6> samples{4, -8, 12, 7, -3, 19};
  DspState st{0, 0};
  dsp_update(&st, samples.data(), samples.size(), 1.5f);

  std::unique_ptr<int32_t> extra(new int32_t(bounded_bias(72).value_or(0)));
#ifdef RUSTAUTO_WITH_RUST_STATICLIB
  RustDspInput rust_in{st.acc, st.crc};
  uint32_t h = rust_dsp_mix(rust_in, *extra);
#else
  uint32_t h = st.crc ^ static_cast<uint32_t>(st.acc + *extra);
#endif
  return static_cast<int>((h % 120u) + 5u);
}
"#
}

pub fn render_rust_dsp_cargo_toml() -> &'static str {
    r#"[package]
name = "rust_dsp"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[profile.dev]
panic = "abort"

[profile.release]
opt-level = 2
panic = "abort"
lto = false
"#
}

pub fn render_rust_dsp_cbindgen_toml(project_name: &str) -> String {
    format!(
        r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_DSP_H"
pragma_once = false
autogen_warning = "/* Generated by cbindgen from {project_name}/rust_dsp — do not edit manually. */"
style = "both"
"#
    )
}

pub fn render_rust_dsp_lib_rs() -> &'static str {
    r#"#![no_std]

use core::panic::PanicInfo;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RustDspInput {
    pub acc: i32,
    pub crc: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_dsp_mix(input: RustDspInput, extra: i32) -> u32 {
    input.crc ^ (input.acc.wrapping_add(extra) as u32)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
"#
}

pub fn render_autosar_cmake_lists(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = assets.cmake_dir.join(toolchain_file_name);
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));
    let memory_profile = if target.arch == Architecture::Rh850 {
        "rh850-u2x"
    } else if target.triple.contains("tc18") {
        "tricore-tc4xx"
    } else {
        "tricore-tc3xx"
    };

    format!(
        r#"cmake_minimum_required(VERSION 3.20)
# Configure and build with CMakePresets.json (enables opt-in AUTOSAR Classic headers):
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="{toolchain_dir}" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON \
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(bsw_stub STATIC src/bsw_stub.c)
target_include_directories(bsw_stub PUBLIC include)
target_compile_options(bsw_stub PRIVATE -Wall -Werror -g)

add_executable({project_name}.elf src/main.c)
target_link_libraries({project_name}.elf PRIVATE bsw_stub)
target_compile_options({project_name}.elf PRIVATE -Wall -Werror -g)

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust SW-C staticlib into {project_name}.elf" ON)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C BSW and Rust SW-C staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_swc_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_swc_extra_args THIN_LTO)
    target_compile_options(bsw_stub PRIVATE -flto=thin)
  endif()
  find_program(_rustauto_cbindgen cbindgen)
  if(_rustauto_cbindgen)
    rustauto_add_rust_staticlib(rust_swc
      CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc"
      HEADER "rust_swc.h"
      CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc/cbindgen.toml"
      OFFLINE
      ${{_rust_swc_extra_args}}
    )
  else()
    rustauto_add_rust_staticlib(rust_swc
      CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc"
      OFFLINE
      ${{_rust_swc_extra_args}}
    )
  endif()
  target_link_libraries({project_name}.elf PRIVATE rust_swc)
  target_compile_definitions({project_name}.elf PRIVATE RUSTAUTO_WITH_RUST_SWC=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check({project_name}.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images({project_name}.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.srec"
  )
endif()

option(RUSTAUTO_ENABLE_MEMORY_REPORT "Report per-region Flash and RAM usage via rustauto-size after linking" ON)
if(RUSTAUTO_ENABLE_MEMORY_REPORT AND COMMAND rustauto_add_memory_report)
  rustauto_add_memory_report({project_name}.elf
    PROFILE {memory_profile}
    JSON "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.size.json"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C BSW sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(bsw_stub
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy({project_name}.elf
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
        cpu = cpu,
        cmake_ident = cmake_ident,
        project_name = project_name,
    )
}

pub fn render_autosar_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    assets: &ResolvedAssets,
) -> String {
    let toolchain_file_name = match target.arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    };
    let toolchain_file = escape_quoted(&path_str(&assets.cmake_dir.join(toolchain_file_name)));
    let toolchain_dir = escape_quoted(&path_str(&assets.prefix_dir));
    let project_label = escape_quoted(project_name);
    let cpu_escaped = escape_quoted(cpu);
    let abi_escaped = escape_quoted(target.abi);

    format!(
        r#"{{
  "version": 6,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 25,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "{toolchain_dir}",
        "RUSTAUTO_CPU": "{cpu_escaped}",
        "RUSTAUTO_ABI": "{abi_escaped}",
        "RUSTAUTO_ENABLE_AUTOSAR_HEADERS": "ON",
        "RUSTAUTO_ENABLE_RUST_STATICLIB": "ON",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "{project_label} Debug ({cpu_escaped})",
      "description": "AUTOSAR Classic Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "{project_label} Release ({cpu_escaped})",
      "description": "Optimized AUTOSAR Classic release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "{project_label} Analyze ({cpu_escaped})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu_escaped})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu_escaped})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu_escaped})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
    )
}

pub fn render_autosar_compiler_cfg_h() -> &'static str {
    r#"#ifndef COMPILER_CFG_H
#define COMPILER_CFG_H

/* Project-local AUTOSAR Classic 4.x Compiler_Cfg.h overrides. */

#define APPL_CODE
#define APPL_CONST
#define APPL_DATA

#define BSW_CODE
#define BSW_CONST
#define BSW_VAR_INIT
#define BSW_VAR_CLEARED
#define BSW_VAR_NO_INIT
#define BSW_APPL_DATA
#define BSW_APPL_CONST

#define SWC_CODE
#define SWC_CONST
#define SWC_VAR_INIT
#define SWC_VAR_CLEARED
#define SWC_VAR_NO_INIT
#define SWC_APPL_DATA
#define SWC_APPL_CONST

#define RTE_CODE
#define RTE_CONST
#define RTE_APPL_CODE
#define RTE_APPL_DATA
#define RTE_APPL_CONST
#define RTE_VAR_NO_INIT
#define RTE_VAR_CLEARED
#define RTE_VAR_INIT

#define OS_CODE
#define OS_CONST
#define OS_VAR_NO_INIT
#define OS_VAR_CLEARED
#define OS_VAR_INIT
#define OS_APPL_DATA

#define DET_CODE
#define DET_APPL_DATA

#endif /* COMPILER_CFG_H */
"#
}

pub fn render_autosar_memmap_h() -> &'static str {
    r#"/*
 * Project-local AUTOSAR Classic 4.x MemMap.h (intentionally has NO include guard).
 * Maps SW-C and BSW memory sections onto RustAuto #pragma section primitives
 * (TASKING on TriCore, CC-RH on RH850).
 */

#define MEMMAP_ERROR

#if defined(BSW_START_SEC_CODE)
#undef BSW_START_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code ".text.bsw_code"
#elif defined(__RH850__)
#pragma section text .text.bsw_code
#endif

#elif defined(BSW_STOP_SEC_CODE)
#undef BSW_STOP_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code restore
#elif defined(__RH850__)
#pragma section text default
#endif

#elif defined(BSW_START_SEC_CONST_32)
#undef BSW_START_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section farrom ".rodata.bsw_const"
#elif defined(__RH850__)
#pragma section const ".rodata.bsw_const"
#endif

#elif defined(BSW_STOP_SEC_CONST_32)
#undef BSW_STOP_SEC_CONST_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(BSW_START_SEC_VAR_INIT_32)
#undef BSW_START_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section fardata ".data.bsw_data"
#elif defined(__RH850__)
#pragma section data .data.bsw_data
#endif

#elif defined(BSW_STOP_SEC_VAR_INIT_32)
#undef BSW_STOP_SEC_VAR_INIT_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(BSW_START_SEC_VAR_CLEARED_32)
#undef BSW_START_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section farbss ".bss.bsw_bss"
#elif defined(__RH850__)
#pragma section bss .bss.bsw_bss
#endif

#elif defined(BSW_STOP_SEC_VAR_CLEARED_32)
#undef BSW_STOP_SEC_VAR_CLEARED_32
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section restore
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                        \
    defined(SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED)
#undef BSW_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma noclear
#elif defined(__RH850__)
#pragma section bss .noinit.bsw_noinit
#endif

#elif defined(BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED) ||                         \
    defined(SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED)
#undef BSW_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma endnoclear
#elif defined(__RH850__)
#pragma section default
#endif

#elif defined(SWC_START_SEC_CODE) || defined(RTE_START_SEC_CODE)
#undef SWC_START_SEC_CODE
#undef RTE_START_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code ".text.swc_code"
#elif defined(__RH850__)
#pragma section text .text.swc_code
#endif

#elif defined(SWC_STOP_SEC_CODE) || defined(RTE_STOP_SEC_CODE)
#undef SWC_STOP_SEC_CODE
#undef RTE_STOP_SEC_CODE
#undef MEMMAP_ERROR
#if defined(__TRICORE__)
#pragma section code restore
#elif defined(__RH850__)
#pragma section text default
#endif
#endif

#ifdef MEMMAP_ERROR
#error "MemMap.h: unknown or missing AUTOSAR memory section macro"
#endif
"#
}

pub fn render_autosar_swc_memmap_h() -> &'static str {
    r#"/*
 * Project-local AUTOSAR Classic 4.1+ Swc_MemMap.h (intentionally has NO include guard).
 * Delegates SWC_* section macros to project-local MemMap.h.
 */

#if defined(SWC_START_SEC_CODE) || defined(SWC_STOP_SEC_CODE) ||               \
    defined(SWC_START_SEC_VAR_NO_INIT_UNSPECIFIED) ||                          \
    defined(SWC_STOP_SEC_VAR_NO_INIT_UNSPECIFIED)
#include "MemMap.h"
#else
#error "Swc_MemMap.h: unknown or missing AUTOSAR SW-C memory section macro"
#endif
"#
}

pub fn render_autosar_rte_swc_h() -> &'static str {
    r#"#ifndef RTE_SWC_H
#define RTE_SWC_H

/*
 * Project-local AUTOSAR Classic 4.x RTE header for the starter SW-C.
 * Connects C BSW stubs to the Rust SW-C runnable via AUTOSAR types.
 */

#include <Rte_Type.h>
#include <Std_Types.h>
#include "bsw_stub.h"

#ifdef RUSTAUTO_WITH_RUST_SWC
#include "rust_swc.h"
#endif

#ifdef __cplusplus
extern "C" {
#endif

LOCAL_INLINE FUNC(Std_ReturnType, RTE_CODE) Rte_Read_Sensor_Value(
    P2VAR(uint32, AUTOMATIC, RTE_APPL_DATA) data) {
  return Bsw_ReadSensor(data);
}

LOCAL_INLINE FUNC(Std_ReturnType, RTE_CODE) Rte_Write_Actuator_Command(
    uint32 data) {
  return Bsw_ReportActuator(data);
}

FUNC(Std_ReturnType, SWC_CODE) Swc_RunCycle(
    uint32 sensor_val, P2VAR(uint32, AUTOMATIC, RTE_APPL_DATA) out_cmd);

#ifdef __cplusplus
}
#endif

#endif /* RTE_SWC_H */
"#
}

pub fn render_autosar_bsw_stub_h() -> &'static str {
    r#"#ifndef RUSTAUTO_BSW_STUB_H
#define RUSTAUTO_BSW_STUB_H

#include <Std_Types.h>

#ifdef __cplusplus
extern "C" {
#endif

FUNC(Std_ReturnType, BSW_CODE) Bsw_Init(void);
FUNC(Std_ReturnType, BSW_CODE) Bsw_ReadSensor(
    P2VAR(uint32, AUTOMATIC, BSW_APPL_DATA) out_value);
FUNC(Std_ReturnType, BSW_CODE) Bsw_ReportActuator(uint32 command);

#ifdef __cplusplus
}
#endif

#endif /* RUSTAUTO_BSW_STUB_H */
"#
}

pub fn render_autosar_bsw_stub_c() -> &'static str {
    r#"#include "bsw_stub.h"

#define BSW_START_SEC_CONST_32
#include "MemMap.h"
STATIC CONST(uint32, BSW_CONST) k_bsw_sensor_bias = 12U;
#define BSW_STOP_SEC_CONST_32
#include "MemMap.h"

#define BSW_START_SEC_VAR_INIT_32
#include "MemMap.h"
STATIC VAR(uint32, BSW_VAR_INIT) g_bsw_sensor_raw = 30U;
#define BSW_STOP_SEC_VAR_INIT_32
#include "MemMap.h"

#define BSW_START_SEC_VAR_CLEARED_32
#include "MemMap.h"
STATIC VAR(uint32, BSW_VAR_CLEARED) g_bsw_last_command = 0U;
#define BSW_STOP_SEC_VAR_CLEARED_32
#include "MemMap.h"

#define BSW_START_SEC_CODE
#include "MemMap.h"
FUNC(Std_ReturnType, BSW_CODE) Bsw_Init(void) {
  g_bsw_last_command = 0U;
  return E_OK;
}

FUNC(Std_ReturnType, BSW_CODE) Bsw_ReadSensor(
    P2VAR(uint32, AUTOMATIC, BSW_APPL_DATA) out_value) {
  if (out_value == NULL_PTR) {
    return E_NOT_OK;
  }
  *out_value = g_bsw_sensor_raw + k_bsw_sensor_bias;
  return E_OK;
}

FUNC(Std_ReturnType, BSW_CODE) Bsw_ReportActuator(uint32 command) {
  g_bsw_last_command = command;
  return E_OK;
}
#define BSW_STOP_SEC_CODE
#include "MemMap.h"
"#
}

pub fn render_autosar_main_c() -> &'static str {
    r#"#include "Rte_Swc.h"

#define SWC_START_SEC_CODE
#include "Swc_MemMap.h"
FUNC(Std_ReturnType, SWC_CODE) Swc_RunCycle(
    uint32 sensor_val, P2VAR(uint32, AUTOMATIC, RTE_APPL_DATA) out_cmd) {
  if (out_cmd == NULL_PTR) {
    return E_NOT_OK;
  }
#ifdef RUSTAUTO_WITH_RUST_SWC
  return rust_swc_step(sensor_val, 3U, out_cmd);
#else
  *out_cmd = (sensor_val * 2U) + 3U;
  return E_OK;
#endif
}
#define SWC_STOP_SEC_CODE
#include "Swc_MemMap.h"

int main(void) {
  VAR(uint32, AUTOMATIC) sensor_val = 0U;
  VAR(uint32, AUTOMATIC) cmd = 0U;

  if (Bsw_Init() != E_OK) {
    return 1;
  }
  if (Rte_Read_Sensor_Value(&sensor_val) != E_OK) {
    return 2;
  }
  if (Swc_RunCycle(sensor_val, &cmd) != E_OK) {
    return 3;
  }
  if (Rte_Write_Actuator_Command(cmd) != E_OK) {
    return 4;
  }
  return (int)(cmd % 120U);
}
"#
}

pub fn render_rust_swc_cargo_toml() -> &'static str {
    r#"[package]
name = "rust_swc"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[profile.dev]
panic = "abort"

[profile.release]
opt-level = 2
panic = "abort"
lto = false
overflow-checks = true

[lints.clippy]
panic = "deny"
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
undocumented_unsafe_blocks = "deny"
"#
}

pub fn render_rust_swc_cbindgen_toml(project_name: &str) -> String {
    format!(
        r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_SWC_H"
pragma_once = false
no_includes = true
sys_includes = ["Std_Types.h", "Rte_Type.h"]
autogen_warning = "/* Generated by cbindgen from {project_name}/rust_swc — do not edit manually. */"
style = "both"

[export]
exclude = [
  "StdReturnType",
  "Std_ReturnType",
  "AutosarUint32",
  "uint32",
  "E_OK",
  "E_NOT_OK",
]

[export.rename]
"StdReturnType" = "Std_ReturnType"
"AutosarUint32" = "uint32"
"#
    )
}

pub fn render_rust_swc_fallback_h() -> &'static str {
    r#"#ifndef RUSTAUTO_RUST_SWC_H
#define RUSTAUTO_RUST_SWC_H

/* Static fallback declaration matching rust_swc/src/lib.rs when cbindgen is unavailable. */

#include <Std_Types.h>
#include <Rte_Type.h>

#ifdef __cplusplus
extern "C" {
#endif

Std_ReturnType rust_swc_step(uint32 sensor_val, uint32 offset, uint32 *out_command);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* RUSTAUTO_RUST_SWC_H */
"#
}

pub fn render_rust_swc_lib_rs() -> &'static str {
    r#"#![no_std]

use core::panic::PanicInfo;

/// AUTOSAR Classic `Std_ReturnType` (`<Std_Types.h>`).
pub type StdReturnType = u8;

/// AUTOSAR Classic `uint32` (`<Platform_Types.h>` / `<Std_Types.h>`).
pub type AutosarUint32 = u32;

/// AUTOSAR Classic standard return code `E_OK`.
pub const E_OK: StdReturnType = 0x00;

/// AUTOSAR Classic standard return code `E_NOT_OK`.
pub const E_NOT_OK: StdReturnType = 0x01;

#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.swc_code")]
pub extern "C" fn rust_swc_step(
    sensor_val: AutosarUint32,
    offset: AutosarUint32,
    out_command: *mut AutosarUint32,
) -> StdReturnType {
    if out_command.is_null() {
        return E_NOT_OK;
    }
    let command = sensor_val.wrapping_mul(2).wrapping_add(offset);
    // SAFETY: `out_command` was checked for null above and is provided by the
    // AUTOSAR RTE/C caller as a valid writable `uint32 *` output parameter.
    unsafe {
        out_command.write(command);
    }
    E_OK
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
"#
}
