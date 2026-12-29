//! Opt-in Flash startup hook exports and status inspection helpers wired via
//! Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/rh850-u2x/start.s` only when its Cargo feature is explicitly enabled.

use core::sync::atomic::{AtomicU8, Ordering};

use crate::clock::ClockError;

/// Recorded outcome of the opt-in Flash startup clock initialization hook
/// (`_rustauto_clock_init`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockInitStatus {
    /// `_rustauto_clock_init` has not executed (or `bringup-clock-default` is disabled).
    NotRun = 0,
    /// MainOSC/PLL clock configuration succeeded.
    Ok = 1,
    /// `MOSCS.MOSCSTAB` did not assert within `timeout_loops`.
    MoscTimeout = 2,
    /// `PLLS.PLLSTAB` did not assert within `timeout_loops`.
    PllTimeout = 3,
    /// `CKSC_CPUS` did not reflect the requested clock source within `timeout_loops`.
    ClockSwitchTimeout = 4,
}

impl ClockInitStatus {
    /// Convert a [`ClockError`] into its corresponding [`ClockInitStatus`].
    #[inline(always)]
    pub const fn from_error(err: ClockError) -> Self {
        match err {
            ClockError::MoscTimeout => Self::MoscTimeout,
            ClockError::PllTimeout => Self::PllTimeout,
            ClockError::ClockSwitchTimeout => Self::ClockSwitchTimeout,
        }
    }

    /// Decode a raw status byte stored in [`CLOCK_INIT_STATUS`].
    #[inline(always)]
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::NotRun,
            1 => Self::Ok,
            2 => Self::MoscTimeout,
            3 => Self::PllTimeout,
            4 => Self::ClockSwitchTimeout,
            _ => Self::NotRun,
        }
    }

    /// Return the non-zero numeric error code passed to `_rustauto_clock_init_failed`.
    #[inline(always)]
    pub const fn as_code(self) -> u32 {
        self as u8 as u32
    }
}

static CLOCK_INIT_STATUS: AtomicU8 = AtomicU8::new(ClockInitStatus::NotRun as u8);

/// Return the recorded outcome of [`_rustauto_clock_init`] (read-only).
///
/// Startup error hooks (`_rustauto_clock_init_failed`) and application code can
/// inspect this status instead of silently continuing on the internal
/// oscillator.
#[inline(always)]
pub fn clock_init_status() -> ClockInitStatus {
    ClockInitStatus::from_raw(CLOCK_INIT_STATUS.load(Ordering::Acquire))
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
            CLOCK_INIT_STATUS.store(ClockInitStatus::Ok as u8, Ordering::Release);
            ClockInitStatus::Ok
        }
        Err(err) => {
            let status = ClockInitStatus::from_error(err);
            CLOCK_INIT_STATUS.store(status as u8, Ordering::Release);
            unsafe {
                on_failure(status.as_code());
            }
            status
        }
    }
}

/// Strong Flash startup hook servicing `WDTA0` during early boot.
///
/// Enabled via the `bringup-watchdog` (or `bringup-flash`) Cargo feature.
///
/// # Safety
/// Invoked automatically by `bsp/rh850-u2x/start.s` on PE0 before `.data` and
/// `.shared_bss` initialization. Configures `WDTA0` for maximum open window
/// and issues the initial `0xAC` service trigger.
#[cfg(feature = "bringup-watchdog")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_watchdog_init() {
    unsafe {
        crate::watchdog::service_boot_watchdog();
    }
}

/// Strong Flash startup hook configuring default RH850/U2x MainOSC/PLL clocks.
///
/// Enabled via the `bringup-clock-default` (or `bringup-flash`) Cargo feature.
/// Records the initialization status in [`clock_init_status`] and invokes the
/// overridable weak `_rustauto_clock_init_failed(error_code)` hook on error
/// (which halts in `_halt` by default unless overridden by a strong
/// `#[unsafe(no_mangle)]` symbol) instead of silently continuing on the
/// internal oscillator.
///
/// # Safety
/// Invoked automatically by `bsp/rh850-u2x/start.s` on PE0 after
/// `_rustauto_watchdog_init` and before `.data`/`.shared_bss` initialization.
/// Any custom `_rustauto_clock_init_failed` override must not rely on
/// initialized static memory. Modifies CPG oscillator, PLL, and CPU clock
/// selection registers.
#[cfg(feature = "bringup-clock-default")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_clock_init() {
    unsafe extern "C" {
        fn _rustauto_clock_init_failed(error_code: u32);
    }

    let res =
        unsafe { crate::clock::configure_basic_clocks(&crate::clock::ClockConfig::DEFAULT_PLL) };
    record_clock_init_result(res, _rustauto_clock_init_failed);
}

/// Strong Flash startup hook releasing selected secondary PEs (`PE1..PE3`).
///
/// Enabled via `bringup-release-pe1`, `bringup-release-all-pes`, or
/// `bringup-flash-smp`.
///
/// # Safety
/// Invoked automatically by `bsp/rh850-u2x/start.s` on PE0 after shared data
/// and BSS initialization. Releases secondary PEs via `BOOTCTRL` to run
/// `_start` and enter `rust_main_pe1`..`rust_main_pe3`.
#[cfg(any(feature = "bringup-release-pe1", feature = "bringup-release-all-pes"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_release_secondary_cores() {
    const PE_MASK: u8 = if cfg!(feature = "bringup-release-all-pes") {
        crate::smp::MASK_ALL_SECONDARY
    } else {
        crate::smp::MASK_PE1
    };

    unsafe {
        crate::smp::release_secondary_pes(PE_MASK);
    }
}
