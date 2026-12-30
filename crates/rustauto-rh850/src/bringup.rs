//! Opt-in Flash startup hook exports and status inspection helpers wired via
//! Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/rh850-u2x/start.s` only when its Cargo feature is explicitly enabled.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::clock::ClockError;

/// Upper 24-bit magic prefix distinguishing a recorded boot status word from
/// arbitrary uninitialized `.shared_noinit` RAM contents at cold reset.
const CLOCK_INIT_MAGIC_MASK: u32 = 0xFFFF_FF00;
const CLOCK_INIT_MAGIC: u32 = 0x5241_4300;
const SAFETY_INIT_MAGIC_MASK: u32 = 0xFFFF_FF00;
const SAFETY_INIT_MAGIC: u32 = 0x5241_5300;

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

    /// Decode a raw status discriminant byte.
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

/// Placed in `.shared_noinit` (`CLUSTER_RAM`, outside `.shared_bss`) so PE0's
/// early `_rustauto_clock_init` outcome survives `rh850_init_shared_ram` and is
/// visible across PE0..PE3.
#[unsafe(link_section = ".shared_noinit")]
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

/// Recorded outcome of the opt-in RH850/U2x safety bring-up hook
/// (`_rustauto_safety_init`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyInitStatus {
    /// The safety bring-up step has not executed (or its Cargo feature is disabled).
    NotRun = 0,
    /// The safety bring-up step completed successfully.
    Ok = 1,
    /// Invalid MPU or ECM configuration parameter was encountered.
    InvalidConfig = 2,
    /// The external ECM error pin remained asserted after clearing.
    ErrorPinActive = 3,
}

impl SafetyInitStatus {
    /// Decode a raw status byte stored in a safety bring-up atomic status cell.
    #[inline(always)]
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::NotRun,
            1 => Self::Ok,
            2 => Self::InvalidConfig,
            3 => Self::ErrorPinActive,
            _ => Self::NotRun,
        }
    }

    /// Return the numeric status code passed to `_rustauto_safety_init_failed`.
    #[inline(always)]
    pub const fn as_code(self) -> u32 {
        self as u8 as u32
    }
}

#[cfg(any(feature = "bringup-ecm-default", feature = "bringup-mpu-default", test))]
#[inline(always)]
const fn encode_safety_init_status(status: SafetyInitStatus) -> u32 {
    SAFETY_INIT_MAGIC | (status as u8 as u32)
}

#[inline(always)]
const fn decode_safety_init_status(word: u32) -> SafetyInitStatus {
    if (word & SAFETY_INIT_MAGIC_MASK) != SAFETY_INIT_MAGIC {
        return SafetyInitStatus::NotRun;
    }
    SafetyInitStatus::from_raw((word & 0xFF) as u8)
}

#[unsafe(link_section = ".shared_noinit")]
static ECM_INIT_STATUS: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".shared_noinit")]
static MPU_INIT_STATUS: AtomicU32 = AtomicU32::new(0);

/// Return the recorded outcome of ECM initialization during `_rustauto_safety_init`.
#[inline(always)]
pub fn ecm_init_status() -> SafetyInitStatus {
    decode_safety_init_status(ECM_INIT_STATUS.load(Ordering::Acquire))
}

/// Return the recorded outcome of MPU initialization during `_rustauto_safety_init`.
#[inline(always)]
pub fn mpu_init_status() -> SafetyInitStatus {
    decode_safety_init_status(MPU_INIT_STATUS.load(Ordering::Acquire))
}

/// Reset `ECM_INIT_STATUS` to the magic-tagged [`SafetyInitStatus::NotRun`]
/// value before running ECM initialization so stale warm-reset values cannot
/// mislead callers.
#[cfg(any(feature = "bringup-ecm-default", test))]
pub(crate) fn reset_ecm_init_status() {
    ECM_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::NotRun),
        Ordering::Release,
    );
}

/// Reset `MPU_INIT_STATUS` to the magic-tagged [`SafetyInitStatus::NotRun`]
/// value before running MPU initialization so stale warm-reset values cannot
/// mislead callers.
#[cfg(any(feature = "bringup-mpu-default", test))]
pub(crate) fn reset_mpu_init_status() {
    MPU_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::NotRun),
        Ordering::Release,
    );
}

#[cfg(test)]
pub(crate) fn store_raw_safety_init_word_for_test(ecm_word: u32, mpu_word: u32) {
    ECM_INIT_STATUS.store(ecm_word, Ordering::Release);
    MPU_INIT_STATUS.store(mpu_word, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn load_raw_safety_init_words_for_test() -> (u32, u32) {
    (
        ECM_INIT_STATUS.load(Ordering::Acquire),
        MPU_INIT_STATUS.load(Ordering::Acquire),
    )
}

/// Record the outcome of an RH850 safety bring-up step into `cell` and invoke
/// `on_failure` when `status` is neither `NotRun` nor `Ok`.
#[cfg(any(feature = "bringup-ecm-default", feature = "bringup-mpu-default"))]
pub(crate) fn record_safety_init_status(
    cell: &AtomicU32,
    status: SafetyInitStatus,
    on_failure: unsafe extern "C" fn(u32),
) -> SafetyInitStatus {
    cell.store(encode_safety_init_status(status), Ordering::Release);
    if status != SafetyInitStatus::Ok && status != SafetyInitStatus::NotRun {
        unsafe {
            on_failure(status.as_code());
        }
    }
    status
}

/// Return the recorded outcome of `_rustauto_clock_init` (read-only).
///
/// Startup error hooks (`_rustauto_clock_init_failed`) and application code on
/// PE0..PE3 can inspect this shared status instead of silently continuing on
/// the internal oscillator. Uninitialized cold-boot memory without the magic
/// prefix decodes as [`ClockInitStatus::NotRun`].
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

    reset_clock_init_status();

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

/// Strong Flash startup hook performing opt-in ECM and/or MPU bring-up on PE0.
///
/// Enabled via `bringup-ecm-default`, `bringup-mpu-default`, or `bringup-safety`.
/// Resets each enabled status cell to magic-tagged [`SafetyInitStatus::NotRun`]
/// on entry, records outcomes in [`ecm_init_status`] and [`mpu_init_status`],
/// and invokes `_rustauto_safety_init_failed(error_code)` on error.
///
/// When `bringup-mpu-default` is enabled, `_rustauto_safety_init` requests the
/// board's region table from the weak overridable `_rustauto_mpu_board_regions`
/// hook (which returns `0` by default in `bsp/rh850-u2x/start.s`). At least one
/// valid enabled region must be configured before `MPM.MPE` is enabled;
/// otherwise `MPU_INIT_STATUS` is set to [`SafetyInitStatus::InvalidConfig`],
/// the MPU remains disabled, and `_rustauto_safety_init_failed` is invoked.
///
/// # Safety
/// Invoked automatically by `bsp/rh850-u2x/start.s` on PE0 after Cluster RAM
/// ECC zeroing and shared RAM initialization, and before `.init_array` and
/// secondary PE release. Any strong `_rustauto_mpu_board_regions` override must
/// return a count `<= mpu::MAX_CHANNELS` and write a valid pointer to at least
/// that many [`crate::mpu::MpuRegion`] entries into `out_ptr`.
#[cfg(any(feature = "bringup-ecm-default", feature = "bringup-mpu-default"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_safety_init() {
    unsafe extern "C" {
        fn _rustauto_safety_init_failed(error_code: u32);
        #[cfg(feature = "bringup-mpu-default")]
        fn _rustauto_mpu_board_regions(out_ptr: *mut *const crate::mpu::MpuRegion) -> usize;
    }

    #[cfg(feature = "bringup-ecm-default")]
    reset_ecm_init_status();
    #[cfg(feature = "bringup-mpu-default")]
    reset_mpu_init_status();

    #[cfg(feature = "bringup-ecm-default")]
    {
        unsafe {
            crate::ecm::clear_error_pin();
        }
        let status = if unsafe { crate::ecm::is_error_pin_active() } {
            SafetyInitStatus::ErrorPinActive
        } else {
            SafetyInitStatus::Ok
        };
        record_safety_init_status(&ECM_INIT_STATUS, status, _rustauto_safety_init_failed);
    }

    #[cfg(feature = "bringup-mpu-default")]
    {
        let mut regions_ptr: *const crate::mpu::MpuRegion = core::ptr::null();
        let count = unsafe { _rustauto_mpu_board_regions(&raw mut regions_ptr) };

        let status =
            if count == 0 || regions_ptr.is_null() || count > usize::from(crate::mpu::MAX_CHANNELS)
            {
                SafetyInitStatus::InvalidConfig
            } else {
                let regions = unsafe { core::slice::from_raw_parts(regions_ptr, count) };
                let mut valid = true;
                let mut enabled_count = 0usize;
                for region in regions {
                    if region.validate().is_err() {
                        valid = false;
                        break;
                    }
                    if region.attributes.enabled {
                        enabled_count += 1;
                    }
                }

                if !valid || enabled_count == 0 {
                    SafetyInitStatus::InvalidConfig
                } else {
                    let mut configured = true;
                    for (channel, region) in regions.iter().enumerate() {
                        if unsafe { crate::mpu::configure_region(channel as u8, region) }.is_err() {
                            configured = false;
                            break;
                        }
                    }
                    if configured {
                        unsafe {
                            crate::mpu::enable(false);
                        }
                        SafetyInitStatus::Ok
                    } else {
                        SafetyInitStatus::InvalidConfig
                    }
                }
            };

        record_safety_init_status(&MPU_INIT_STATUS, status, _rustauto_safety_init_failed);
    }
}
