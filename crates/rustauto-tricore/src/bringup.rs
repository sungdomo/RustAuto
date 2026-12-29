//! Opt-in Flash startup hook exports and status inspection helpers wired via
//! Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/tricore-tc3xx/start.s` and `bsp/tricore-tc4xx/start.s` only when its
//! Cargo feature is explicitly enabled.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::clock::ClockError;

/// Upper 24-bit magic prefix distinguishing a recorded boot status word from
/// arbitrary uninitialized `.noinit` RAM contents at cold reset.
const CLOCK_INIT_MAGIC_MASK: u32 = 0xFFFF_FF00;
const CLOCK_INIT_MAGIC: u32 = 0x5241_4300;

/// Recorded outcome of the opt-in Flash startup clock initialization hook
/// (`_rustauto_clock_init`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockInitStatus {
    /// `_rustauto_clock_init` has not executed (or `bringup-clock-default` is disabled).
    NotRun = 0,
    /// System PLL configuration succeeded and switched `CLKSEL` to `f_PLL0`.
    Ok = 1,
    /// PLL, Peripheral PLL, bus divider, or Flash wait-state validation failed.
    InvalidDivider = 2,
    /// System PLL, Peripheral PLL, or `K2RDY` did not lock within the timeout budget.
    LockTimeout = 3,
    /// A `CCUCON` register remained busy (`LCK == 1`) past the timeout budget.
    CcuBusyTimeout = 4,
}

impl ClockInitStatus {
    /// Convert a [`ClockError`] into its corresponding [`ClockInitStatus`].
    #[inline(always)]
    pub const fn from_error(err: ClockError) -> Self {
        match err {
            ClockError::InvalidDivider => Self::InvalidDivider,
            ClockError::LockTimeout => Self::LockTimeout,
            ClockError::CcuBusyTimeout => Self::CcuBusyTimeout,
        }
    }

    /// Decode a raw status discriminant byte.
    #[inline(always)]
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::NotRun,
            1 => Self::Ok,
            2 => Self::InvalidDivider,
            3 => Self::LockTimeout,
            4 => Self::CcuBusyTimeout,
            _ => Self::NotRun,
        }
    }

    /// Return the non-zero numeric error code passed to `_rustauto_clock_init_failed`.
    #[inline(always)]
    pub const fn as_code(self) -> u32 {
        self as u8 as u32
    }
}

/// Placed in `.noinit` so startup `__clear_table` zeroing preserves the status
/// written by `_rustauto_clock_init` before `.bss` clearing runs.
#[unsafe(link_section = ".noinit")]
static CLOCK_INIT_STATUS: AtomicU32 = AtomicU32::new(0);

#[cfg(any(feature = "bringup-clock-default", test))]
#[inline(always)]
const fn encode_clock_init_status(status: ClockInitStatus) -> u32 {
    CLOCK_INIT_MAGIC | (status as u8 as u32)
}

#[inline(always)]
const fn decode_clock_init_status(word: u32) -> ClockInitStatus {
    if (word & CLOCK_INIT_MAGIC_MASK) != CLOCK_INIT_MAGIC {
        return ClockInitStatus::NotRun;
    }
    ClockInitStatus::from_raw((word & 0xFF) as u8)
}

/// Return the recorded outcome of `_rustauto_clock_init` (read-only).
///
/// Startup error hooks (`_rustauto_clock_init_failed`) and application code can
/// inspect this status instead of silently continuing on the backup oscillator.
/// Uninitialized cold-boot memory without the magic prefix decodes as
/// [`ClockInitStatus::NotRun`].
#[inline(always)]
pub fn clock_init_status() -> ClockInitStatus {
    decode_clock_init_status(CLOCK_INIT_STATUS.load(Ordering::Acquire))
}

/// Reset `CLOCK_INIT_STATUS` to the magic-tagged [`ClockInitStatus::NotRun`]
/// value before running PLL configuration so stale warm-reset values cannot
/// mislead callers.
#[cfg(any(feature = "bringup-clock-default", test))]
pub(crate) fn reset_clock_init_status() {
    CLOCK_INIT_STATUS.store(
        encode_clock_init_status(ClockInitStatus::NotRun),
        Ordering::Release,
    );
}

#[cfg(test)]
pub(crate) fn store_raw_clock_init_word_for_test(word: u32) {
    CLOCK_INIT_STATUS.store(word, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn load_raw_clock_init_word_for_test() -> u32 {
    CLOCK_INIT_STATUS.load(Ordering::Acquire)
}

/// Record the outcome of clock initialization and invoke `on_failure` with the
/// non-zero status code when `result` is `Err`.
#[cfg(any(feature = "bringup-clock-default", test))]
pub(crate) fn record_clock_init_result(
    result: Result<(), ClockError>,
    on_failure: unsafe extern "C" fn(u32),
) -> ClockInitStatus {
    match result {
        Ok(()) => {
            CLOCK_INIT_STATUS.store(
                encode_clock_init_status(ClockInitStatus::Ok),
                Ordering::Release,
            );
            ClockInitStatus::Ok
        }
        Err(err) => {
            let status = ClockInitStatus::from_error(err);
            CLOCK_INIT_STATUS.store(encode_clock_init_status(status), Ordering::Release);
            unsafe {
                on_failure(status.as_code());
            }
            status
        }
    }
}

/// Strong Flash startup hook disabling CPU0 and Safety/Security watchdogs.
///
/// Enabled via the `bringup-disable-watchdog` (or `bringup-flash`) Cargo feature.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 before `.data`/`.bss`
/// initialization. Disables hardware watchdog supervision; omit this feature in
/// safety-critical projects that manage watchdogs externally.
#[cfg(feature = "bringup-disable-watchdog")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_watchdog_init() {
    #[cfg(target_feature = "tc18")]
    unsafe {
        crate::watchdog::tc4xx::disable_all_for_bringup();
    }
    #[cfg(not(target_feature = "tc18"))]
    unsafe {
        crate::watchdog::tc3xx::disable_all_for_bringup();
    }
}

/// Strong Flash startup hook disabling a secondary core's CPU watchdog (`WDTCPU1..5`).
///
/// Enabled via the `bringup-disable-watchdog` (or `bringup-flash` /
/// `bringup-flash-smp`) Cargo feature, matching Infineon iLLD `Ifx_Ssw_Tc1..5`.
/// `core_id` is clamped to `1..=5`.
///
/// # Safety
/// Invoked automatically by `start.s` on `CPU1..CPU5` before
/// `rust_main_core1..5`. Disables hardware watchdog supervision for the active
/// secondary core; omit this feature in safety-critical projects that manage
/// watchdogs externally.
#[cfg(feature = "bringup-disable-watchdog")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_secondary_watchdog_init(core_id: u32) {
    let cpu = crate::watchdog::clamp_secondary_core_id(core_id);
    #[cfg(target_feature = "tc18")]
    unsafe {
        crate::watchdog::tc4xx::disable_cpu_watchdog(cpu);
    }
    #[cfg(not(target_feature = "tc18"))]
    unsafe {
        crate::watchdog::tc3xx::disable_cpu_watchdog(cpu);
    }
}

/// Strong Flash startup hook configuring the default system PLL.
///
/// Enabled via the `bringup-clock-default` (or `bringup-flash`) Cargo feature.
/// Records the initialization status in [`clock_init_status`] and invokes the
/// overridable weak `_rustauto_clock_init_failed(error_code)` hook on error
/// (which halts in `_halt` by default unless overridden by a strong
/// `#[unsafe(no_mangle)]` symbol) instead of silently continuing on the backup
/// oscillator.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after `_rustauto_watchdog_init`
/// and before `.data`/`.bss` initialization. Any custom
/// `_rustauto_clock_init_failed` override must not rely on initialized static
/// memory. Modifies PFLASH wait-state, system/peripheral PLL, and
/// clock-distribution registers for the target AURIX family.
#[cfg(feature = "bringup-clock-default")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_clock_init() {
    unsafe extern "C" {
        fn _rustauto_clock_init_failed(error_code: u32);
    }

    reset_clock_init_status();

    #[cfg(target_feature = "tc18")]
    let res = unsafe {
        crate::clock::tc4xx::configure_sys_pll(&crate::clock::tc4xx::DEFAULT_400MHZ_FROM_25MHZ)
    };
    #[cfg(not(target_feature = "tc18"))]
    let res = unsafe {
        crate::clock::tc3xx::configure_sys_pll(&crate::clock::tc3xx::DEFAULT_300MHZ_FROM_20MHZ)
    };
    record_clock_init_result(res, _rustauto_clock_init_failed);
}

/// Strong Flash startup hook releasing selected secondary cores into `_start`.
///
/// Enabled via `bringup-release-cpu1`, `bringup-release-all-cores`, or
/// `bringup-flash-smp`.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after `.data`/`.bss` and
/// `.init_array` initialization. Releases secondary cores to execute `_start`
/// concurrently on their per-core stacks and CSAs.
#[cfg(any(
    feature = "bringup-release-cpu1",
    feature = "bringup-release-all-cores"
))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_release_secondary_cores() {
    unsafe extern "C" {
        fn _start();
    }

    const CORE_MASK: u8 = if cfg!(feature = "bringup-release-all-cores") {
        crate::smp::MASK_ALL_SECONDARY
    } else {
        crate::smp::MASK_CPU1
    };

    let entry_addr = _start as *const () as usize as u32;
    #[cfg(target_feature = "tc18")]
    unsafe {
        crate::smp::tc4xx::release_secondary_cores(CORE_MASK, entry_addr);
    }
    #[cfg(not(target_feature = "tc18"))]
    unsafe {
        crate::smp::tc3xx::release_secondary_cores(CORE_MASK, entry_addr);
    }
}
