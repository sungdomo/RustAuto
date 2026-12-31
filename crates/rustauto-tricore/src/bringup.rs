//! Opt-in Flash startup hook exports and status inspection helpers wired via
//! Cargo features.
//!
//! Each hook overrides the corresponding `.weak` no-op stub in
//! `bsp/tricore-tc3xx/start.s` and `bsp/tricore-tc4xx/start.s` only when its
//! Cargo feature is explicitly enabled.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::clock::ClockError;
use crate::mtu::MtuError;

/// Upper 24-bit magic prefix distinguishing a recorded boot status word from
/// arbitrary uninitialized `.noinit` RAM contents at cold reset.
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
    /// System PLL configuration succeeded and switched `CLKSEL` to `f_PLL0`.
    Ok = 1,
    /// PLL, Peripheral PLL, bus divider, or Flash wait-state validation failed.
    InvalidDivider = 2,
    /// System PLL, Peripheral PLL, or `K2RDY` did not lock within the timeout budget.
    LockTimeout = 3,
    /// A `CCUCON` register remained busy (`LCK == 1`) past the timeout budget.
    CcuBusyTimeout = 4,
    /// Hardware denied the register-protection unlock (`ENDINIT` timeout or `PROT` state transition denied).
    ProtectionDenied = 5,
}

impl ClockInitStatus {
    /// Convert a [`ClockError`] into its corresponding [`ClockInitStatus`].
    #[inline(always)]
    pub const fn from_error(err: ClockError) -> Self {
        match err {
            ClockError::InvalidDivider => Self::InvalidDivider,
            ClockError::LockTimeout => Self::LockTimeout,
            ClockError::CcuBusyTimeout => Self::CcuBusyTimeout,
            ClockError::ProtectionDenied => Self::ProtectionDenied,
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
            5 => Self::ProtectionDenied,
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

/// Recorded outcome of an opt-in early safety bring-up hook
/// (`_rustauto_sram_ecc_init`, `_rustauto_mbist_init`, or `_rustauto_cache_init`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafetyInitStatus {
    /// The bring-up hook has not executed (or its Cargo feature is disabled).
    NotRun = 0,
    /// The bring-up step completed successfully.
    Ok = 1,
    /// Invalid hardware index or configuration parameter was supplied.
    InvalidConfig = 2,
    /// Hardware MTU clock enable or MBIST/ECC operation timed out.
    Timeout = 3,
    /// Hardware MBIST or SRAM ECC initialization reported a memory fault.
    FaultDetected = 4,
    /// Hardware denied the register-protection unlock (`ENDINIT` timeout or `PROT` state transition denied).
    ProtectionDenied = 5,
}

impl SafetyInitStatus {
    /// Convert an [`MtuError`] into its corresponding [`SafetyInitStatus`].
    #[inline(always)]
    pub const fn from_mtu_error(err: MtuError) -> Self {
        match err {
            MtuError::InvalidSshIndex => Self::InvalidConfig,
            MtuError::ClockEnableTimeout | MtuError::MbistTimeout => Self::Timeout,
            MtuError::MbistFault(_) => Self::FaultDetected,
            MtuError::ProtectionDenied => Self::ProtectionDenied,
        }
    }

    /// Decode a raw status byte stored in a safety bring-up atomic status cell.
    #[inline(always)]
    pub const fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::NotRun,
            1 => Self::Ok,
            2 => Self::InvalidConfig,
            3 => Self::Timeout,
            4 => Self::FaultDetected,
            5 => Self::ProtectionDenied,
            _ => Self::NotRun,
        }
    }

    /// Return the numeric status code passed to `_rustauto_safety_bringup_failed`.
    #[inline(always)]
    pub const fn as_code(self) -> u32 {
        self as u8 as u32
    }
}

#[cfg(any(
    feature = "bringup-sram-ecc",
    feature = "bringup-mbist",
    feature = "bringup-cache-default",
    test
))]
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

#[unsafe(link_section = ".noinit")]
static SRAM_ECC_INIT_STATUS: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".noinit")]
static MBIST_INIT_STATUS: AtomicU32 = AtomicU32::new(0);
#[unsafe(link_section = ".noinit")]
static CACHE_INIT_STATUS: AtomicU32 = AtomicU32::new(0);

/// Return the recorded outcome of `_rustauto_sram_ecc_init`.
#[inline(always)]
pub fn sram_ecc_init_status() -> SafetyInitStatus {
    decode_safety_init_status(SRAM_ECC_INIT_STATUS.load(Ordering::Acquire))
}

/// Return the recorded outcome of `_rustauto_mbist_init`.
#[inline(always)]
pub fn mbist_init_status() -> SafetyInitStatus {
    decode_safety_init_status(MBIST_INIT_STATUS.load(Ordering::Acquire))
}

/// Return the recorded outcome of `_rustauto_cache_init`.
#[inline(always)]
pub fn cache_init_status() -> SafetyInitStatus {
    decode_safety_init_status(CACHE_INIT_STATUS.load(Ordering::Acquire))
}

/// Reset `SRAM_ECC_INIT_STATUS` to the magic-tagged [`SafetyInitStatus::NotRun`]
/// value before running SRAM ECC initialization so stale warm-reset values
/// cannot mislead callers.
#[cfg(any(feature = "bringup-sram-ecc", test))]
pub(crate) fn reset_sram_ecc_init_status() {
    SRAM_ECC_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::NotRun),
        Ordering::Release,
    );
}

/// Reset `MBIST_INIT_STATUS` to the magic-tagged [`SafetyInitStatus::NotRun`]
/// value before running MBIST initialization so stale warm-reset values cannot
/// mislead callers.
#[cfg(any(feature = "bringup-mbist", test))]
pub(crate) fn reset_mbist_init_status() {
    MBIST_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::NotRun),
        Ordering::Release,
    );
}

/// Reset `CACHE_INIT_STATUS` to the magic-tagged [`SafetyInitStatus::NotRun`]
/// value before running cache initialization so stale warm-reset values cannot
/// mislead callers.
#[cfg(any(feature = "bringup-cache-default", test))]
pub(crate) fn reset_cache_init_status() {
    CACHE_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::NotRun),
        Ordering::Release,
    );
}

#[cfg(test)]
pub(crate) fn store_raw_safety_init_words_for_test(ecc: u32, mbist: u32, cache: u32) {
    SRAM_ECC_INIT_STATUS.store(ecc, Ordering::Release);
    MBIST_INIT_STATUS.store(mbist, Ordering::Release);
    CACHE_INIT_STATUS.store(cache, Ordering::Release);
}

#[cfg(test)]
pub(crate) fn load_raw_safety_init_words_for_test() -> (u32, u32, u32) {
    (
        SRAM_ECC_INIT_STATUS.load(Ordering::Acquire),
        MBIST_INIT_STATUS.load(Ordering::Acquire),
        CACHE_INIT_STATUS.load(Ordering::Acquire),
    )
}

/// Record the outcome of an MTU-backed safety bring-up step into `cell` and
/// invoke `on_failure` with the non-zero status code when `result` is `Err`.
#[cfg(any(feature = "bringup-sram-ecc", feature = "bringup-mbist"))]
pub(crate) fn record_mtu_init_result(
    cell: &AtomicU32,
    result: Result<(), MtuError>,
    on_failure: unsafe extern "C" fn(u32),
) -> SafetyInitStatus {
    match result {
        Ok(()) => {
            cell.store(
                encode_safety_init_status(SafetyInitStatus::Ok),
                Ordering::Release,
            );
            SafetyInitStatus::Ok
        }
        Err(err) => {
            let status = SafetyInitStatus::from_mtu_error(err);
            cell.store(encode_safety_init_status(status), Ordering::Release);
            unsafe {
                on_failure(status.as_code());
            }
            status
        }
    }
}

/// Record the outcome of cache initialization into [`CACHE_INIT_STATUS`].
#[cfg(any(feature = "bringup-cache-default", test))]
pub(crate) fn record_cache_init_ok() -> SafetyInitStatus {
    CACHE_INIT_STATUS.store(
        encode_safety_init_status(SafetyInitStatus::Ok),
        Ordering::Release,
    );
    SafetyInitStatus::Ok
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
        crate::watchdog::tc4xx::disable_all_for_bringup().ok();
    }
    #[cfg(not(target_feature = "tc18"))]
    unsafe {
        crate::watchdog::tc3xx::disable_all_for_bringup().ok();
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
        crate::watchdog::tc4xx::disable_cpu_watchdog(cpu).ok();
    }
    #[cfg(not(target_feature = "tc18"))]
    unsafe {
        crate::watchdog::tc3xx::disable_cpu_watchdog(cpu).ok();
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

/// Strong Flash startup hook initializing CPU0 `PSPR0` and `DLMU0` SRAM ECC
/// via the hardware MTU.
///
/// Enabled via the `bringup-sram-ecc` (or `bringup-safety`) Cargo feature.
/// Records the outcome in [`sram_ecc_init_status`] and invokes
/// `_rustauto_safety_bringup_failed(error_code)` on error.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after `_rustauto_watchdog_init`
/// and before copy/clear tables populate SRAM. Destroys prior contents of
/// `PSPR0` and `DLMU0`.
#[cfg(feature = "bringup-sram-ecc")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_sram_ecc_init() {
    unsafe extern "C" {
        fn _rustauto_safety_bringup_failed(error_code: u32);
    }

    reset_sram_ecc_init_status();

    #[cfg(feature = "bringup-release-all-cores")]
    let core_mask = crate::smp::MASK_ALL_CORES;
    #[cfg(all(
        feature = "bringup-release-cpu1",
        not(feature = "bringup-release-all-cores")
    ))]
    let core_mask = crate::smp::MASK_CPU0 | crate::smp::MASK_CPU1;
    #[cfg(all(
        not(feature = "bringup-release-cpu1"),
        not(feature = "bringup-release-all-cores")
    ))]
    let core_mask = crate::smp::MASK_CPU0;

    #[cfg(target_feature = "tc18")]
    let res = unsafe {
        crate::mtu::tc4xx::init_multicore_srams_ecc(core_mask, crate::mtu::DEFAULT_TIMEOUT_LOOPS)
    };
    #[cfg(not(target_feature = "tc18"))]
    let res = unsafe {
        crate::mtu::tc3xx::init_multicore_srams_ecc(core_mask, crate::mtu::DEFAULT_TIMEOUT_LOOPS)
    };
    record_mtu_init_result(&SRAM_ECC_INIT_STATUS, res, _rustauto_safety_bringup_failed);
}

/// Strong Flash startup hook executing MBIST on CPU0 `PSPR0` and `DLMU0` via
/// the hardware MTU.
///
/// Enabled via the `bringup-mbist` Cargo feature. Records the outcome in
/// [`mbist_init_status`] and invokes `_rustauto_safety_bringup_failed(error_code)`
/// on timeout or fault.
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after `_rustauto_sram_ecc_init`
/// and before copy/clear tables populate SRAM. Destructive MBIST overwrites
/// `PSPR0` and `DLMU0`.
#[cfg(feature = "bringup-mbist")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_mbist_init() {
    unsafe extern "C" {
        fn _rustauto_safety_bringup_failed(error_code: u32);
    }

    reset_mbist_init_status();

    #[cfg(target_feature = "tc18")]
    let res = unsafe {
        crate::mtu::tc4xx::enable_mtu_clock(crate::mtu::DEFAULT_TIMEOUT_LOOPS).and_then(|()| {
            crate::mtu::tc4xx::run_mbist(
                crate::mtu::tc4xx::ssh::CPU0_PSPR,
                1,
                0,
                crate::mtu::DEFAULT_TIMEOUT_LOOPS,
            )
            .and_then(|_| {
                crate::mtu::tc4xx::run_mbist(
                    crate::mtu::tc4xx::ssh::CPU0_DLMU,
                    1,
                    0,
                    crate::mtu::DEFAULT_TIMEOUT_LOOPS,
                )
            })
            .map(|_| ())
        })
    };
    #[cfg(not(target_feature = "tc18"))]
    let res = unsafe {
        crate::mtu::tc3xx::enable_mtu_clock(crate::mtu::DEFAULT_TIMEOUT_LOOPS).and_then(|()| {
            crate::mtu::tc3xx::run_mbist(
                crate::mtu::tc3xx::ssh::CPU0_PSPR,
                1,
                0,
                crate::mtu::DEFAULT_TIMEOUT_LOOPS,
            )
            .and_then(|_| {
                crate::mtu::tc3xx::run_mbist(
                    crate::mtu::tc3xx::ssh::CPU0_DLMU,
                    1,
                    0,
                    crate::mtu::DEFAULT_TIMEOUT_LOOPS,
                )
            })
            .map(|_| ())
        })
    };
    record_mtu_init_result(&MBIST_INIT_STATUS, res, _rustauto_safety_bringup_failed);
}

/// Strong Flash startup hook enabling TriCore Program and Data Caches
/// (`PCON0`/`DCON0`).
///
/// Enabled via the `bringup-cache-default` (or `bringup-safety`) Cargo feature.
/// Records [`SafetyInitStatus::Ok`] in [`cache_init_status`].
///
/// # Safety
/// Invoked automatically by `start.s` on CPU0 after early SRAM ECC/MBIST hooks
/// and before copy/clear tables run.
#[cfg(feature = "bringup-cache-default")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_cache_init() {
    reset_cache_init_status();

    unsafe {
        crate::cache::configure(&crate::cache::CacheConfig::DEFAULT_ENABLED);
    }
    record_cache_init_ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_init_status_round_trips_including_protection_denied() {
        for status in [
            ClockInitStatus::NotRun,
            ClockInitStatus::Ok,
            ClockInitStatus::InvalidDivider,
            ClockInitStatus::LockTimeout,
            ClockInitStatus::CcuBusyTimeout,
            ClockInitStatus::ProtectionDenied,
        ] {
            let raw = status as u8;
            assert_eq!(ClockInitStatus::from_raw(raw), status);
            assert_eq!(status.as_code(), u32::from(raw));
            assert_eq!(
                decode_clock_init_status(encode_clock_init_status(status)),
                status
            );
        }
        assert_eq!(
            ClockInitStatus::from_error(ClockError::ProtectionDenied),
            ClockInitStatus::ProtectionDenied
        );
        assert_eq!(
            ClockInitStatus::ProtectionDenied.as_code(),
            ClockError::ProtectionDenied.code()
        );
        assert_eq!(ClockInitStatus::from_raw(6), ClockInitStatus::NotRun);
    }

    #[test]
    fn safety_init_status_round_trips_including_protection_denied() {
        for status in [
            SafetyInitStatus::NotRun,
            SafetyInitStatus::Ok,
            SafetyInitStatus::InvalidConfig,
            SafetyInitStatus::Timeout,
            SafetyInitStatus::FaultDetected,
            SafetyInitStatus::ProtectionDenied,
        ] {
            let raw = status as u8;
            assert_eq!(SafetyInitStatus::from_raw(raw), status);
            assert_eq!(status.as_code(), u32::from(raw));
            assert_eq!(
                decode_safety_init_status(encode_safety_init_status(status)),
                status
            );
        }
        assert_eq!(
            SafetyInitStatus::from_mtu_error(MtuError::InvalidSshIndex),
            SafetyInitStatus::InvalidConfig
        );
        assert_eq!(
            SafetyInitStatus::from_mtu_error(MtuError::ClockEnableTimeout),
            SafetyInitStatus::Timeout
        );
        assert_eq!(
            SafetyInitStatus::from_mtu_error(MtuError::MbistTimeout),
            SafetyInitStatus::Timeout
        );
        assert_eq!(
            SafetyInitStatus::from_mtu_error(MtuError::MbistFault(0x0003)),
            SafetyInitStatus::FaultDetected
        );
        assert_eq!(
            SafetyInitStatus::from_mtu_error(MtuError::ProtectionDenied),
            SafetyInitStatus::ProtectionDenied
        );
        assert_eq!(SafetyInitStatus::from_raw(6), SafetyInitStatus::NotRun);
    }
}
