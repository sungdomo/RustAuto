//! Opt-in Flash startup hook exports wired via Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/tricore-tc3xx/start.s` and `bsp/tricore-tc4xx/start.s` only when its
//! Cargo feature is explicitly enabled.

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

/// Strong Flash startup hook configuring the default system PLL.
///
/// Enabled via the `bringup-clock-default` (or `bringup-flash`) Cargo feature.
/// If PLL configuration fails, invokes the weak `extern "C"` fault hook
/// `_rustauto_clock_init_failed(error_code: u32)`, which halts in `_halt` by
/// default unless overridden by a strong `#[unsafe(no_mangle)]` symbol.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after `_rustauto_watchdog_init`
/// and before `.data`/`.bss` initialization. Any custom
/// `_rustauto_clock_init_failed` override must not rely on initialized static
/// memory. Modifies system PLL and clock-distribution registers for the target
/// AURIX family.
#[cfg(feature = "bringup-clock-default")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_clock_init() {
    unsafe extern "C" {
        fn _rustauto_clock_init_failed(error_code: u32);
    }

    #[cfg(target_feature = "tc18")]
    let result = unsafe {
        crate::clock::tc4xx::configure_sys_pll(&crate::clock::tc4xx::DEFAULT_400MHZ_FROM_25MHZ)
    };
    #[cfg(not(target_feature = "tc18"))]
    let result = unsafe {
        crate::clock::tc3xx::configure_sys_pll(&crate::clock::tc3xx::DEFAULT_300MHZ_FROM_20MHZ)
    };

    if let Err(err) = result {
        unsafe { _rustauto_clock_init_failed(err.code()) };
    }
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
