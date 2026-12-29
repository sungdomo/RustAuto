//! Opt-in Flash startup hook exports wired via Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/rh850-u2x/start.s` only when its Cargo feature is explicitly enabled.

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
/// If clock initialization fails, invokes the weak `extern "C"` fault hook
/// `_rustauto_clock_init_failed(error_code: u32)`, which halts in `_halt` by
/// default unless overridden by a strong `#[unsafe(no_mangle)]` symbol.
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

    if let Err(err) =
        unsafe { crate::clock::configure_basic_clocks(&crate::clock::ClockConfig::DEFAULT_PLL) }
    {
        unsafe { _rustauto_clock_init_failed(err.code()) };
    }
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
