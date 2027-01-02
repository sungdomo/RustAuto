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
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "constant positive in-range f32 result (16.0) fits in u32"
    )]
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

pub fn render_workspace_core_lib_rs() -> &'static str {
    r#"#![cfg_attr(not(test), no_std)]

/// Hardware-independent control logic compiled `#![no_std]` on MCU targets
/// and tested natively on the host with `cargo test`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlConfig {
    pub gain: i32,
    pub offset: i32,
    pub min_out: i32,
    pub max_out: i32,
}

impl ControlConfig {
    pub const fn default_ecu() -> Self {
        Self {
            gain: 3,
            offset: 10,
            min_out: 0,
            max_out: 1000,
        }
    }

    pub const fn evaluate(&self, sample: i32) -> i32 {
        let scaled = sample.saturating_mul(self.gain).saturating_add(self.offset);
        if scaled < self.min_out {
            self.min_out
        } else if scaled > self.max_out {
            self.max_out
        } else {
            scaled
        }
    }
}

pub const fn step_core_workload(core_id: u32, sample: i32) -> u32 {
    let cfg = ControlConfig::default_ecu();
    let output = cfg.evaluate(sample);
    let clamped = if output < 0 { 0 } else { output.unsigned_abs() };
    clamped.wrapping_add(core_id.wrapping_mul(16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_within_bounds() {
        let cfg = ControlConfig::default_ecu();
        assert_eq!(cfg.evaluate(20), 70);
    }

    #[test]
    fn clamps_low_and_high_outputs() {
        let cfg = ControlConfig::default_ecu();
        assert_eq!(cfg.evaluate(-100), 0);
        assert_eq!(cfg.evaluate(1000), 1000);
    }

    #[test]
    fn distinguishes_per_core_workloads() {
        assert_eq!(step_core_workload(0, 20), 70);
        assert_eq!(step_core_workload(1, 20), 86);
    }
}
"#
}

pub fn render_workspace_firmware_main_rs_for(
    package_name: &str,
    target: &CatalogTarget,
    board: BoardMode,
    core_index: Option<usize>,
) -> String {
    let core_crate_ident = workspace_core_package_name(package_name).replace('-', "_");
    let core_id = core_index.unwrap_or(0);
    let include_boot_header = board == BoardMode::Silicon && core_id == 0;
    let base = format!(
        r#"#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use {core_crate_ident}::step_core_workload;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {{
    loop {{
        core::hint::spin_loop();
    }}
}}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {{
    step_core_workload({core_id}, black_box(20))
}}
"#
    );
    if include_boot_header {
        let header = render_silicon_boot_header(target, board);
        format!("{base}{header}")
    } else {
        base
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

pub fn render_multicore_main_rs(target: &CatalogTarget, cores: usize) -> String {
    match target.arch {
        Architecture::TriCore => {
            const FULL_CORES: usize = 6;
            const MASK_NAMES: [&str; FULL_CORES] = [
                "MASK_CPU0",
                "MASK_CPU1",
                "MASK_CPU2",
                "MASK_CPU3",
                "MASK_CPU4",
                "MASK_CPU5",
            ];
            let active_cores = cores.clamp(1, FULL_CORES);
            let (mask_imports, expected_mask_expr) = if active_cores == FULL_CORES {
                ("MASK_ALL_CORES".to_string(), "MASK_ALL_CORES".to_string())
            } else {
                let selected = &MASK_NAMES[..active_cores];
                (selected.join(", "), selected.join(" | "))
            };

            let mut out = format!(
                r#"#![no_std]
#![no_main]

use core::panic::PanicInfo;
use core::sync::atomic::{{AtomicU32, Ordering}};
use rustauto_tricore::smp::{{BarrierError, CoreId, {mask_imports}, SyncBarrier}};

const BARRIER_TIMEOUT_SPINS: u32 = 1_000_000;
const EXPECTED_CORE_MASK: u8 = {expected_mask_expr};

static BOOT_BARRIER: SyncBarrier = SyncBarrier::new();
static ACTIVE_CORES: AtomicU32 = AtomicU32::new(0);

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {{
    loop {{
        core::hint::spin_loop();
    }}
}}

fn run_core(core: CoreId) -> u32 {{
    match BOOT_BARRIER.wait_with_timeout(core, EXPECTED_CORE_MASK, BARRIER_TIMEOUT_SPINS) {{
        Ok(()) => {{
            ACTIVE_CORES.fetch_or(u32::from(core.bit_mask()), Ordering::AcqRel);
            ACTIVE_CORES.load(Ordering::Acquire)
        }}
        Err(BarrierError::Timeout {{ missing_mask }}) => 0x8000_0000 | u32::from(missing_mask),
        Err(BarrierError::InvalidMask | BarrierError::CoreNotInMask(_)) => 0xFFFF_FFFF,
    }}
}}
"#
            );

            if active_cores > 1 && active_cores < FULL_CORES {
                let release_fn = match target.cpu_profile {
                    CpuProfile::Tc18 => "rustauto_tricore::smp::tc4xx::release_secondary_cores",
                    _ => "rustauto_tricore::smp::tc3xx::release_secondary_cores",
                };
                out.push_str(&format!(
                    r#"
/// Release only the configured secondary TriCore CPUs into `_start`.
///
/// # Safety
/// Invoked automatically by `start.s` on `CPU0` after `.data`/`.bss`
/// initialization. Every core selected by `EXPECTED_CORE_MASK` must be
/// physically present on the target MCU.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_release_secondary_cores() {{
    unsafe extern "C" {{
        fn _start();
    }}

    let entry_ptr: *const () = _start as *const ();
    if let Ok(entry_addr) = u32::try_from(entry_ptr.addr()) {{
        // SAFETY: `start.s` invokes this hook once on `CPU0` after shared memory
        // initialization, and `EXPECTED_CORE_MASK` selects only configured cores.
        unsafe {{
            {release_fn}(EXPECTED_CORE_MASK, entry_addr);
        }}
    }}
}}
"#
                ));
            }

            out.push_str(
                r#"
#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    run_core(CoreId::Cpu0)
}
"#,
            );

            for idx in 1..active_cores {
                out.push_str(&format!(
                    r#"
#[unsafe(no_mangle)]
pub extern "C" fn rust_main_core{idx}() -> u32 {{
    run_core(CoreId::Cpu{idx})
}}
"#
                ));
            }

            out
        }
        Architecture::Rh850 => {
            const FULL_PES: usize = 4;
            const MASK_NAMES: [&str; FULL_PES] = ["MASK_PE0", "MASK_PE1", "MASK_PE2", "MASK_PE3"];
            let active_pes = cores.clamp(1, FULL_PES);
            let (mask_imports, expected_mask_expr) = if active_pes == FULL_PES {
                ("MASK_ALL_PES".to_string(), "MASK_ALL_PES".to_string())
            } else {
                let selected = &MASK_NAMES[..active_pes];
                (selected.join(", "), selected.join(" | "))
            };

            let mut out = format!(
                r#"#![no_std]
#![no_main]

use core::panic::PanicInfo;
use core::sync::atomic::{{AtomicU32, Ordering}};
use rustauto_rh850::smp::{{BarrierError, {mask_imports}, PeId, SyncBarrier}};

const BARRIER_TIMEOUT_SPINS: u32 = 1_000_000;
const EXPECTED_PE_MASK: u8 = {expected_mask_expr};

/// Placed in `.shared_bss` (`CLUSTER_RAM`) so active PEs observe the same
/// barrier instance (default `.bss` maps to private per-PE `LOCAL_RAM`).
#[unsafe(link_section = ".shared_bss")]
static BOOT_BARRIER: SyncBarrier = SyncBarrier::new();

#[unsafe(link_section = ".shared_bss")]
static ACTIVE_PES: AtomicU32 = AtomicU32::new(0);

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {{
    loop {{
        core::hint::spin_loop();
    }}
}}

fn run_pe(pe: PeId) -> u32 {{
    match BOOT_BARRIER.wait_with_timeout(pe, EXPECTED_PE_MASK, BARRIER_TIMEOUT_SPINS) {{
        Ok(()) => {{
            ACTIVE_PES.fetch_or(u32::from(pe.bit_mask()), Ordering::AcqRel);
            ACTIVE_PES.load(Ordering::Acquire)
        }}
        Err(BarrierError::Timeout {{ missing_mask }}) => 0x8000_0000 | u32::from(missing_mask),
        Err(BarrierError::InvalidMask | BarrierError::PeNotInMask(_)) => 0xFFFF_FFFF,
    }}
}}
"#
            );

            if active_pes > 1 && active_pes < FULL_PES {
                out.push_str(
                    r#"
/// Release only the configured secondary RH850 PEs via `BOOTCTRL`.
///
/// # Safety
/// Invoked automatically by `start.s` on `PE0` after shared memory
/// initialization. Every PE selected by `EXPECTED_PE_MASK` must be physically
/// present on the target MCU.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_release_secondary_cores() {
    // SAFETY: `start.s` invokes this hook once on `PE0` after shared memory
    // initialization, and `EXPECTED_PE_MASK` selects only configured PEs.
    unsafe {
        rustauto_rh850::smp::release_secondary_pes(EXPECTED_PE_MASK);
    }
}
"#,
                );
            }

            out.push_str(
                r#"
#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    run_pe(PeId::Pe0)
}
"#,
            );

            for idx in 1..active_pes {
                out.push_str(&format!(
                    r#"
#[unsafe(no_mangle)]
pub extern "C" fn rust_main_pe{idx}() -> u32 {{
    run_pe(PeId::Pe{idx})
}}
"#
                ));
            }

            out
        }
    }
}

pub fn render_multicore_main_rs_for(
    target: &CatalogTarget,
    board: BoardMode,
    cores: usize,
) -> String {
    let base = render_multicore_main_rs(target, cores);
    let header = render_silicon_boot_header(target, board);
    if header.is_empty() {
        base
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
    (c_res + bias + cpp_res).cast_unsigned()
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

fn cmake_toolchain_file_name(arch: Architecture) -> &'static str {
    match arch {
        Architecture::TriCore => "tricore-rustauto.cmake",
        Architecture::Rh850 => "rh850-rustauto.cmake",
    }
}

struct CmakeListsConfig {
    preset_comment_suffix: &'static str,
    enable_autosar_headers: bool,
    enable_cxx: bool,
    lib_name: &'static str,
    lib_source: &'static str,
    lib_include_dir: &'static str,
    main_source: &'static str,
    exe_link_libs: &'static str,
    exe_compile_options: &'static str,
    rust_crate: &'static str,
    rust_staticlib_label: &'static str,
    rust_staticlib_default: &'static str,
    thin_lto_description: &'static str,
    rust_define: &'static str,
    enable_flash_images: bool,
    enable_memory_report: bool,
    clang_tidy_description: &'static str,
    exe_clang_tidy_preset: &'static str,
}

fn render_cmake_lists_with_config(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    config: &CmakeListsConfig,
) -> String {
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file = assets
        .cmake_dir
        .join(cmake_toolchain_file_name(target.arch));
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));
    let board_str = board.as_str();
    let autosar_configure_line = if config.enable_autosar_headers {
        "\n#     -DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON \\"
    } else {
        ""
    };
    let project_languages = if config.enable_cxx { "C CXX" } else { "C" };
    let cxx_standard_block = if config.enable_cxx {
        "\nset(CMAKE_CXX_STANDARD 17)\nset(CMAKE_CXX_STANDARD_REQUIRED ON)"
    } else {
        ""
    };
    let memory_profile = if target.arch == Architecture::Rh850 {
        "rh850-u2x"
    } else if target.triple.contains("tc18") {
        "tricore-tc4xx"
    } else {
        "tricore-tc3xx"
    };
    let flash_images_block = if config.enable_flash_images {
        format!(
            r#"
option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images({project_name}.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.srec"
  )
endif()
"#
        )
    } else {
        String::new()
    };
    let memory_report_block = if config.enable_memory_report {
        format!(
            r#"
option(RUSTAUTO_ENABLE_MEMORY_REPORT "Report per-region Flash and RAM usage via rustauto-size after linking" ON)
if(RUSTAUTO_ENABLE_MEMORY_REPORT AND COMMAND rustauto_add_memory_report)
  rustauto_add_memory_report({project_name}.elf
    PROFILE {memory_profile}
    JSON "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.size.json"
  )
endif()
"#
        )
    } else {
        String::new()
    };
    let rust_staticlib_call = format!(
        r#"  rustauto_add_rust_staticlib({rust_crate}
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/{rust_crate}"
    HEADER "{rust_crate}.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/{rust_crate}/cbindgen.toml"
    OFFLINE
    ${{_{rust_crate}_extra_args}}
  )"#,
        rust_crate = config.rust_crate,
    );

    format!(
        r#"cmake_minimum_required(VERSION 3.21)
# Configure and build with CMakePresets.json{preset_comment_suffix}:
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="{toolchain_dir}" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DRUSTAUTO_BOARD={board_str} \{autosar_configure_line}
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES {project_languages})

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON){cxx_standard_block}
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library({lib_name} STATIC {lib_source})
target_include_directories({lib_name} PUBLIC {lib_include_dir})
target_compile_options({lib_name} PRIVATE -Wall -Werror -g)

add_executable({project_name}.elf {main_source})
target_link_libraries({project_name}.elf PRIVATE {exe_link_libs})
target_compile_options({project_name}.elf PRIVATE {exe_compile_options})
if(COMMAND rustauto_configure_board)
  rustauto_configure_board({project_name}.elf)
endif()

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] {rust_staticlib_label} into {project_name}.elf" {rust_staticlib_default})
option(RUSTAUTO_ENABLE_THIN_LTO "{thin_lto_description}" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_{rust_crate}_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _{rust_crate}_extra_args THIN_LTO)
    target_compile_options({lib_name} PRIVATE -flto=thin)
  endif()
{rust_staticlib_call}
  target_link_libraries({project_name}.elf PRIVATE {rust_crate})
  target_compile_definitions({project_name}.elf PRIVATE {rust_define})
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check({project_name}.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.stack.sarif"
  )
endif()
{flash_images_block}{memory_report_block}
option(RUSTAUTO_ENABLE_CLANG_TIDY "{clang_tidy_description}" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy({lib_name}
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{lib_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{lib_name}.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy({project_name}.elf
    PRESET {exe_clang_tidy_preset}
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        preset_comment_suffix = config.preset_comment_suffix,
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
        cpu = cpu,
        cmake_ident = cmake_ident,
        project_name = project_name,
        lib_name = config.lib_name,
        lib_source = config.lib_source,
        lib_include_dir = config.lib_include_dir,
        main_source = config.main_source,
        exe_link_libs = config.exe_link_libs,
        exe_compile_options = config.exe_compile_options,
        rust_crate = config.rust_crate,
        rust_staticlib_label = config.rust_staticlib_label,
        rust_staticlib_default = config.rust_staticlib_default,
        thin_lto_description = config.thin_lto_description,
        rust_define = config.rust_define,
        clang_tidy_description = config.clang_tidy_description,
        exe_clang_tidy_preset = config.exe_clang_tidy_preset,
    )
}

struct CmakePresetsConfig {
    enable_autosar_headers: bool,
    debug_description: &'static str,
    release_description: &'static str,
}

fn render_cmake_presets_with_config(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
    config: &CmakePresetsConfig,
) -> String {
    let toolchain_file = escape_quoted(&path_str(
        &assets
            .cmake_dir
            .join(cmake_toolchain_file_name(target.arch)),
    ));
    let toolchain_dir = escape_quoted(&path_str(&assets.prefix_dir));
    let project_label = escape_quoted(project_name);
    let cpu_escaped = escape_quoted(cpu);
    let abi_escaped = escape_quoted(target.abi);
    let board_escaped = escape_quoted(board.as_str());
    let autosar_headers_var = if config.enable_autosar_headers {
        "\n        \"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\",\n        \"RUSTAUTO_ENABLE_RUST_STATICLIB\": \"ON\","
    } else {
        ""
    };

    format!(
        r#"{{
  "version": 3,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 21,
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
        "RUSTAUTO_BOARD": "{board_escaped}",{autosar_headers_var}
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "{project_label} Debug ({cpu_escaped})",
      "description": "{debug_description}",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "{project_label} Release ({cpu_escaped})",
      "description": "{release_description}",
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
"#,
        debug_description = config.debug_description,
        release_description = config.release_description,
    )
}

fn render_cbindgen_toml(project_name: &str, crate_dir: &str, include_guard: &str) -> String {
    format!(
        r#"language = "C"
cpp_compat = true
include_guard = "{include_guard}"
pragma_once = false
autogen_warning = "/* Generated by cbindgen from {project_name}/{crate_dir} — do not edit manually. */"
style = "both"
"#
    )
}

pub fn render_cmake_lists(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    render_cmake_lists_with_config(
        project_name,
        target,
        cpu,
        board,
        assets,
        &CmakeListsConfig {
            preset_comment_suffix: "",
            enable_autosar_headers: false,
            enable_cxx: true,
            lib_name: "dsp_c",
            lib_source: "src/dsp_c.c",
            lib_include_dir: "src",
            main_source: "src/main.cpp",
            exe_link_libs: "dsp_c m",
            exe_compile_options: "-fno-exceptions -fno-rtti -Wall -Werror -g",
            rust_crate: "rust_dsp",
            rust_staticlib_label: "Rust staticlib",
            rust_staticlib_default: "OFF",
            thin_lto_description: "Enable cross-language ThinLTO between C/C++ and Rust staticlib",
            rust_define: "RUSTAUTO_WITH_RUST_STATICLIB=1",
            enable_flash_images: true,
            enable_memory_report: true,
            clang_tidy_description: "Run clang-tidy automotive safety checks on C/C++ sources",
            exe_clang_tidy_preset: "cpp17",
        },
    )
}

pub fn render_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    render_cmake_presets_with_config(
        project_name,
        target,
        cpu,
        board,
        assets,
        &CmakePresetsConfig {
            enable_autosar_headers: false,
            debug_description: "Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
            release_description: "Optimized release firmware build",
        },
    )
}

pub fn render_imported_workspace_cargo_toml() -> &'static str {
    r#"[workspace]
members = ["rust_dsp"]
resolver = "2"
"#
}

pub struct ImportedCmakeParams<'a> {
    pub project_name: &'a str,
    pub target: &'static CatalogTarget,
    pub cpu: &'a str,
    pub board: BoardMode,
    pub assets: &'a ResolvedAssets,
    pub source_files: &'a [String],
    pub include_paths: &'a [String],
    pub c_include_paths: &'a [String],
    pub cxx_include_paths: &'a [String],
    pub asm_include_paths: &'a [String],
    pub macros: &'a [String],
    pub c_macros: &'a [String],
    pub cxx_macros: &'a [String],
    pub asm_macros: &'a [String],
    pub compile_flags: &'a [String],
    pub c_compile_flags: &'a [String],
    pub cxx_compile_flags: &'a [String],
    pub asm_compile_flags: &'a [String],
    pub file_overrides: &'a [crate::ide_import::FileCompileOverride],
    pub link_flags: &'a [String],
    pub link_libraries: &'a [String],
    pub linker_script_rel: Option<&'a str>,
    pub source_ide_label: &'a str,
}

fn escape_cmake_quoted(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace(';', "\\;")
}

/// Escapes a string for use inside a double-quoted CMake argument in a context
/// where CMake evaluates generator expressions (including inside
/// `$<$<COMPILE_LANGUAGE:...>:...>`).
///
/// - Neutralizes `$<` as `$<1:\$><` so CMake never evaluates injected generator
///   expressions at generate time (`\$<` is unescaped by CMake's parser to live
///   `$<` before generator-expression evaluation).
/// - Neutralizes `>` as `$<ANGLE-R>` so values cannot close or break out of an
///   enclosing `$<$<COMPILE_LANGUAGE:...>:...>` generator expression.
/// - Escapes `\`, `"`, remaining `$`, and `;` for CMake quoted arguments.
fn escape_cmake_genex_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            ';' => out.push_str("\\;"),
            '>' => out.push_str("$<ANGLE-R>"),
            '$' => {
                if chars.peek() == Some(&'<') {
                    chars.next();
                    out.push_str("$<1:\\$><");
                } else {
                    out.push_str("\\$");
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

pub fn render_imported_cmake_lists(params: &ImportedCmakeParams<'_>) -> String {
    let project_name = params.project_name;
    let target = params.target;
    let cpu = params.cpu;
    let board_str = params.board.as_str();
    let assets = params.assets;
    let source_files = params.source_files;
    let include_paths = params.include_paths;
    let c_include_paths = params.c_include_paths;
    let cxx_include_paths = params.cxx_include_paths;
    let asm_include_paths = params.asm_include_paths;
    let macros = params.macros;
    let c_macros = params.c_macros;
    let cxx_macros = params.cxx_macros;
    let asm_macros = params.asm_macros;
    let compile_flags = params.compile_flags;
    let c_compile_flags = params.c_compile_flags;
    let cxx_compile_flags = params.cxx_compile_flags;
    let asm_compile_flags = params.asm_compile_flags;
    let file_overrides = params.file_overrides;
    let link_flags = params.link_flags;
    let link_libraries = params.link_libraries;
    let linker_script_rel = params.linker_script_rel;
    let source_ide_label = params.source_ide_label;
    let cmake_ident = sanitize_cmake_ident(project_name);
    let toolchain_file = assets
        .cmake_dir
        .join(cmake_toolchain_file_name(target.arch));
    let toolchain_dir = sanitize_comment(&path_str(&assets.prefix_dir));

    let has_cxx = source_files.iter().any(|s| {
        let lower = s.to_ascii_lowercase();
        lower.ends_with(".cpp") || lower.ends_with(".cc") || lower.ends_with(".cxx")
    });
    let has_asm = source_files.iter().any(|s| {
        let lower = s.to_ascii_lowercase();
        lower.ends_with(".s") || lower.ends_with(".asm")
    });

    let mut langs = vec!["C"];
    if has_cxx {
        langs.push("CXX");
    }
    if has_asm {
        langs.push("ASM");
    }
    let project_languages = langs.join(" ");
    let cxx_standard_block = if has_cxx {
        "\nset(CMAKE_CXX_STANDARD 17)\nset(CMAKE_CXX_STANDARD_REQUIRED ON)"
    } else {
        ""
    };

    let memory_profile = if target.arch == Architecture::Rh850 {
        "rh850-u2x"
    } else if target.triple.contains("tc18") {
        "tricore-tc4xx"
    } else {
        "tricore-tc3xx"
    };

    let sources_block = if source_files.is_empty() {
        "  # No C/C++ source files were discovered in the vendor project\n".to_string()
    } else {
        source_files
            .iter()
            .map(|s| format!("  \"imported/{}\"\n", escape_cmake_genex_quoted(s)))
            .collect::<String>()
    };

    let mut include_items: Vec<String> = include_paths
        .iter()
        .map(|inc| {
            format!(
                "  \"${{CMAKE_CURRENT_SOURCE_DIR}}/imported/{}\"\n",
                escape_cmake_genex_quoted(inc)
            )
        })
        .collect();
    for (lang, scoped_incs) in [
        ("C", c_include_paths),
        ("CXX", cxx_include_paths),
        ("ASM", asm_include_paths),
    ] {
        for inc in scoped_incs {
            if !include_paths.contains(inc) {
                include_items.push(format!(
                    "  \"$<$<COMPILE_LANGUAGE:{lang}>:${{CMAKE_CURRENT_SOURCE_DIR}}/imported/{}>\"\n",
                    escape_cmake_genex_quoted(inc)
                ));
            }
        }
    }
    let includes_block = if include_items.is_empty() {
        String::new()
    } else {
        format!(
            "target_include_directories({project_name}.elf PRIVATE\n{})\n\n",
            include_items.concat()
        )
    };

    let mut macro_items: Vec<String> = macros
        .iter()
        .map(|m| format!("  \"{}\"\n", escape_cmake_genex_quoted(m)))
        .collect();
    for (lang, scoped_macros) in [("C", c_macros), ("CXX", cxx_macros), ("ASM", asm_macros)] {
        for m in scoped_macros {
            if !macros.contains(m) {
                macro_items.push(format!(
                    "  \"$<$<COMPILE_LANGUAGE:{lang}>:{}>\"\n",
                    escape_cmake_genex_quoted(m)
                ));
            }
        }
    }
    let macros_block = if macro_items.is_empty() {
        String::new()
    } else {
        format!(
            "target_compile_definitions({project_name}.elf PRIVATE\n{})\n\n",
            macro_items.concat()
        )
    };

    let mut compile_items: Vec<String> = compile_flags
        .iter()
        .map(|f| format!("  \"{}\"\n", escape_cmake_genex_quoted(f)))
        .collect();
    for (lang, scoped_flags) in [
        ("C", c_compile_flags),
        ("CXX", cxx_compile_flags),
        ("ASM", asm_compile_flags),
    ] {
        for f in scoped_flags {
            if !compile_flags.contains(f) {
                compile_items.push(format!(
                    "  \"$<$<COMPILE_LANGUAGE:{lang}>:{}>\"\n",
                    escape_cmake_genex_quoted(f)
                ));
            }
        }
    }
    let compile_opts_block = if compile_items.is_empty() {
        String::new()
    } else {
        format!(
            "target_compile_options({project_name}.elf PRIVATE\n{})\n\n",
            compile_items.concat()
        )
    };

    let mut file_overrides_block = String::new();
    for ov in file_overrides {
        let mut prop_lines = Vec::new();
        if !ov.compile_flags.is_empty() {
            let joined = ov
                .compile_flags
                .iter()
                .map(|f| escape_cmake_genex_quoted(f))
                .collect::<Vec<_>>()
                .join(";");
            prop_lines.push(format!("  COMPILE_OPTIONS \"{joined}\"\n"));
        }
        if !ov.macros.is_empty() {
            let joined = ov
                .macros
                .iter()
                .map(|m| escape_cmake_genex_quoted(m))
                .collect::<Vec<_>>()
                .join(";");
            prop_lines.push(format!("  COMPILE_DEFINITIONS \"{joined}\"\n"));
        }
        if !ov.include_paths.is_empty() {
            let joined = ov
                .include_paths
                .iter()
                .map(|inc| {
                    format!(
                        "${{CMAKE_CURRENT_SOURCE_DIR}}/imported/{}",
                        escape_cmake_genex_quoted(inc)
                    )
                })
                .collect::<Vec<_>>()
                .join(";");
            prop_lines.push(format!("  INCLUDE_DIRECTORIES \"{joined}\"\n"));
        }
        if !prop_lines.is_empty() {
            file_overrides_block.push_str(&format!(
                "set_source_files_properties(\"imported/{}\" PROPERTIES\n{})\n\n",
                escape_cmake_quoted(&ov.file_rel_path),
                prop_lines.concat()
            ));
        }
    }

    let mut link_opts: Vec<String> = link_flags
        .iter()
        .map(|f| format!("  \"{}\"\n", escape_cmake_genex_quoted(f)))
        .collect();
    if let Some(ld_rel) = linker_script_rel {
        link_opts.push(format!(
            "  \"-T${{CMAKE_CURRENT_SOURCE_DIR}}/{}\"\n",
            escape_cmake_genex_quoted(ld_rel)
        ));
    }
    let link_opts_block = if link_opts.is_empty() {
        String::new()
    } else {
        format!(
            "target_link_options({project_name}.elf PRIVATE\n{})\n\n",
            link_opts.concat()
        )
    };

    let link_libs_block = if link_libraries.is_empty() {
        String::new()
    } else {
        let items: String = link_libraries
            .iter()
            .map(|lib| {
                format!(
                    "  \"${{CMAKE_CURRENT_SOURCE_DIR}}/{}\"\n",
                    escape_cmake_genex_quoted(lib)
                )
            })
            .collect();
        format!("target_link_libraries({project_name}.elf PRIVATE\n{items})\n\n")
    };

    let clang_tidy_preset = if has_cxx { "cpp17" } else { "c11" };
    let board_configure_block = if linker_script_rel.is_some() {
        format!(
            "if(COMMAND rustauto_configure_board)\n  rustauto_configure_board({project_name}.elf SKIP_LINKER_SCRIPT SKIP_STARTUP SKIP_BOOT_HEADER)\nendif()\n\n"
        )
    } else {
        format!(
            "if(COMMAND rustauto_configure_board)\n  rustauto_configure_board({project_name}.elf)\nendif()\n\n"
        )
    };

    format!(
        r#"cmake_minimum_required(VERSION 3.21)
# Imported from {ide_comment} by cargo-rustauto-new --from-ide.
# See IMPORT_REPORT.md for translated flags, linker script status, and manual review notes.
#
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
#     -DRUSTAUTO_BOARD={board_str} \
#     -DCMAKE_BUILD_TYPE=Release
project({cmake_ident} LANGUAGES {project_languages})

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON){cxx_standard_block}
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_executable({project_name}.elf
{sources_block})

{includes_block}{macros_block}{compile_opts_block}{file_overrides_block}{link_opts_block}{link_libs_block}{board_configure_block}option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust staticlib into {project_name}.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C/C++ and Rust staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_dsp_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_dsp_extra_args THIN_LTO)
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

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on imported C/C++ sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy({project_name}.elf
    PRESET {clang_tidy_preset}
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/{project_name}.clang-tidy.sarif"
  )
endif()
"#,
        ide_comment = sanitize_comment(source_ide_label),
        toolchain_file = sanitize_comment(&path_str(&toolchain_file)),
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
    render_cbindgen_toml(project_name, "rust_dsp", "RUSTAUTO_RUST_DSP_H")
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
    input.crc ^ input.acc.wrapping_add(extra).cast_unsigned()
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
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    render_cmake_lists_with_config(
        project_name,
        target,
        cpu,
        board,
        assets,
        &CmakeListsConfig {
            preset_comment_suffix: " (enables opt-in AUTOSAR Classic headers)",
            enable_autosar_headers: true,
            enable_cxx: false,
            lib_name: "bsw_stub",
            lib_source: "src/bsw_stub.c",
            lib_include_dir: "include",
            main_source: "src/main.c",
            exe_link_libs: "bsw_stub",
            exe_compile_options: "-Wall -Werror -g",
            rust_crate: "rust_swc",
            rust_staticlib_label: "Rust SW-C staticlib",
            rust_staticlib_default: "ON",
            thin_lto_description: "Enable cross-language ThinLTO between C BSW and Rust SW-C staticlib",
            rust_define: "RUSTAUTO_WITH_RUST_SWC=1",
            enable_flash_images: true,
            enable_memory_report: false,
            clang_tidy_description: "Run clang-tidy automotive safety checks on C BSW sources",
            exe_clang_tidy_preset: "c11",
        },
    )
}

pub fn render_autosar_cmake_presets(
    project_name: &str,
    target: &CatalogTarget,
    cpu: &str,
    board: BoardMode,
    assets: &ResolvedAssets,
) -> String {
    render_cmake_presets_with_config(
        project_name,
        target,
        cpu,
        board,
        assets,
        &CmakePresetsConfig {
            enable_autosar_headers: true,
            debug_description: "AUTOSAR Classic Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
            release_description: "Optimized AUTOSAR Classic release firmware build",
        },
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
unreachable = "deny"
unimplemented = "deny"
todo = "deny"
cast_possible_truncation = "deny"
cast_sign_loss = "deny"
cast_possible_wrap = "deny"
cast_lossless = "deny"
float_cmp = "deny"
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"
fn_to_numeric_cast_any = "deny"
ptr_as_ptr = "deny"
transmute_ptr_to_ptr = "deny"
mem_forget = "deny"
large_stack_arrays = "deny"
empty_loop = "deny"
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
