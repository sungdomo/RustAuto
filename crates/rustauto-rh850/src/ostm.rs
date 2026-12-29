//! OS Timer (`OSTM`) peripheral HAL for Renesas RH850/U2x (`RH850G4MH` / `U2A` / `U2B`).
//!
//! Provides typed configuration for Interval Timer and Free-Running Compare
//! modes, bounded start/stop polling, counter-based delay helpers, [`crate::intc`]
//! interrupt routing integration, and an optional `embedded-hal` 1.0
//! [`DelayNs`](embedded_hal::delay::DelayNs) bridge behind the `embedded-hal`
//! Cargo feature.

use core::ptr::{read_volatile, write_volatile};

use crate::intc::VectorMode;
use crate::smp::PeId;
use crate::{syncm, syncp};

/// Base address of `OSTM0` on RH850/U2x (`0xFFBF_0000`).
pub const OSTM0_BASE: usize = 0xFFBF_0000;
/// Byte stride between consecutive `OSTMx` instances (`0x1000`).
pub const OSTM_STRIDE: usize = 0x1000;
/// Maximum OSTM instance index on RH850/U2x (`0..=9`).
pub const MAX_INSTANCE: u8 = 9;

/// Default `INTC2` interrupt channel for `OSTM0` on RH850/U2x (`199`).
pub const OSTM0_INTC2_CHANNEL: u16 = 199;

/// Return the MMIO base address of `OSTM<instance>` (`0..=9`).
///
/// # Panics
/// Panics if `instance > MAX_INSTANCE` (`9`).
#[inline(always)]
pub const fn ostm_base(instance: u8) -> usize {
    assert!(
        instance <= MAX_INSTANCE,
        "RH850/U2x OSTM instance must be in 0..=9"
    );
    OSTM0_BASE + (instance as usize) * OSTM_STRIDE
}

/// OSTM register byte offsets relative to an `OSTMx` base address.
pub mod regs {
    /// Compare Register (`OSTMnCMP`, 32-bit, `+0x00`).
    pub const CMP: usize = 0x00;
    /// Counter Register (`OSTMnCNT`, 32-bit read-only, `+0x04`).
    pub const CNT: usize = 0x04;
    /// Timer Output Register (`OSTMnTO`, 8-bit, `+0x08`).
    pub const TO: usize = 0x08;
    /// Timer Output Enable Register (`OSTMnTOE`, 8-bit, `+0x0C`).
    pub const TOE: usize = 0x0C;
    /// Counter Enable Status Register (`OSTMnTE`, 8-bit read-only, `+0x10`).
    pub const TE: usize = 0x10;
    /// Counter Start Trigger Register (`OSTMnTS`, 8-bit write-only, `+0x14`).
    pub const TS: usize = 0x14;
    /// Counter Stop Trigger Register (`OSTMnTT`, 8-bit write-only, `+0x18`).
    pub const TT: usize = 0x18;
    /// Control Register (`OSTMnCTL`, 8-bit, `+0x20`).
    pub const CTL: usize = 0x20;
    /// Emulation Register (`OSTMnEMU`, 8-bit, `+0x24`).
    pub const EMU: usize = 0x24;
}

/// `OSTMnTE.TE` / `TS.TS` / `TT.TT` bit mask (bit 0).
pub const OSTM_TRIGGER_MASK: u8 = 1 << 0;
/// `OSTMnCTL.MD0` bit mask (bit 0: generate interrupt on count start).
pub const CTL_MD0_START_IRQ: u8 = 1 << 0;
/// `OSTMnCTL.MD1` bit mask (bit 1: `0` = Interval Timer, `1` = Free-Running Compare).
pub const CTL_MD1_FREE_RUNNING: u8 = 1 << 1;

/// Default polling budget for bounded OSTM start/stop/delay waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// Error returned by OSTM configuration or bounded wait operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OstmError {
    /// Base address was null/unaligned or peripheral clock frequency was zero.
    InvalidConfig = 1,
    /// `OSTMnTE` state transition or counter advance did not complete within `timeout_loops`.
    Timeout = 2,
}

impl OstmError {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// OSTM operating mode (`OSTMnCTL.MD1`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OstmMode {
    /// Interval timer mode: counts down from `CMP` to `0`, generates IRQ, reloads `CMP`.
    Interval = 0,
    /// Free-running compare mode: counts up from `0` to `0xFFFF_FFFF`, generates IRQ on `CNT == CMP`.
    FreeRunningCompare = 1,
}

/// Configuration for initializing an RH850/U2x `OSTM` instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OstmConfig {
    /// MMIO base address of the OSTM module (e.g., [`ostm_base`]`(0)`).
    pub base_addr: usize,
    /// Active OSTM peripheral clock frequency in Hz (`PCLK`, must be non-zero).
    pub clock_hz: u32,
    /// Operating mode (Interval or Free-Running Compare).
    pub mode: OstmMode,
    /// Initial 32-bit compare register (`OSTMnCMP`) value.
    pub compare_value: u32,
    /// Generate an interrupt immediately when counting starts (`CTL.MD0`).
    pub start_interrupt: bool,
    /// Maximum polling iterations for bounded start/stop/delay waits.
    pub timeout_loops: u32,
}

impl OstmConfig {
    /// Create a free-running [`OstmConfig`] suitable for monotonic timestamps and `DelayNs`.
    #[inline(always)]
    pub const fn free_running(base_addr: usize, clock_hz: u32) -> Self {
        Self {
            base_addr,
            clock_hz,
            mode: OstmMode::FreeRunningCompare,
            compare_value: 0xFFFF_FFFF,
            start_interrupt: false,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Create an interval-timer [`OstmConfig`] with reload count `compare_value`.
    #[inline(always)]
    pub const fn interval(base_addr: usize, clock_hz: u32, compare_value: u32) -> Self {
        Self {
            base_addr,
            clock_hz,
            mode: OstmMode::Interval,
            compare_value,
            start_interrupt: false,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Override the bounded polling timeout budget.
    #[inline(always)]
    pub const fn with_timeout_loops(mut self, timeout_loops: u32) -> Self {
        self.timeout_loops = timeout_loops;
        self
    }

    /// Validate that `base_addr` is 4-byte aligned and `clock_hz` is non-zero.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), OstmError> {
        if self.base_addr == 0 || !self.base_addr.is_multiple_of(4) || self.clock_hz == 0 {
            return Err(OstmError::InvalidConfig);
        }
        Ok(())
    }

    /// Encode the 8-bit `OSTMnCTL` register value.
    #[inline(always)]
    pub const fn encode_ctl(&self) -> u8 {
        let mut ctl = 0u8;
        if matches!(self.mode, OstmMode::FreeRunningCompare) {
            ctl |= CTL_MD1_FREE_RUNNING;
        }
        if self.start_interrupt {
            ctl |= CTL_MD0_START_IRQ;
        }
        ctl
    }
}

/// Convert a duration in nanoseconds into OSTM counter ticks (rounded up).
#[inline(always)]
pub const fn ticks_from_ns(clock_hz: u32, ns: u32) -> u32 {
    let ticks = ((clock_hz as u64) * (ns as u64)).div_ceil(1_000_000_000);
    if ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        ticks as u32
    }
}

/// Convert a duration in microseconds into OSTM counter ticks (rounded up).
#[inline(always)]
pub const fn ticks_from_us(clock_hz: u32, us: u32) -> u32 {
    let ticks = ((clock_hz as u64) * (us as u64)).div_ceil(1_000_000);
    if ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        ticks as u32
    }
}

/// Convert a duration in milliseconds into OSTM counter ticks (rounded up).
#[inline(always)]
pub const fn ticks_from_ms(clock_hz: u32, ms: u32) -> u32 {
    let ticks = ((clock_hz as u64) * (ms as u64)).div_ceil(1_000);
    if ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        ticks as u32
    }
}

/// Typed handle to a Renesas RH850/U2x OS Timer (`OSTM`) peripheral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ostm {
    base_addr: usize,
    clock_hz: u32,
    mode: OstmMode,
    timeout_loops: u32,
}

impl Ostm {
    /// Stop, configure, and start an `OSTM` peripheral according to `cfg`.
    ///
    /// # Safety
    /// `cfg.base_addr` must point to a valid RH850/U2x `OSTM` MMIO register block
    /// clocked at `cfg.clock_hz`.
    #[inline]
    pub unsafe fn init(cfg: &OstmConfig) -> Result<Self, OstmError> {
        cfg.validate()?;
        let timer = Self {
            base_addr: cfg.base_addr,
            clock_hz: cfg.clock_hz,
            mode: cfg.mode,
            timeout_loops: cfg.timeout_loops,
        };
        timer.stop()?;
        unsafe {
            write_volatile((cfg.base_addr + regs::CTL) as *mut u8, cfg.encode_ctl());
            write_volatile((cfg.base_addr + regs::CMP) as *mut u32, cfg.compare_value);
        }
        syncm();
        syncp();
        timer.start()?;
        Ok(timer)
    }

    /// Return the MMIO base address of this OSTM instance.
    #[inline(always)]
    pub const fn base_addr(&self) -> usize {
        self.base_addr
    }

    /// Return the configured peripheral clock frequency in Hz.
    #[inline(always)]
    pub const fn clock_hz(&self) -> u32 {
        self.clock_hz
    }

    /// Return `true` if the counter is currently running (`OSTMnTE.TE == 1`).
    #[inline(always)]
    pub fn is_running(&self) -> bool {
        // SAFETY: `TE` is a read-only 8-bit status register in the validated OSTM block.
        (unsafe { read_volatile((self.base_addr + regs::TE) as *const u8) } & OSTM_TRIGGER_MASK)
            != 0
    }

    /// Start the OSTM counter (`TS = 1`) and poll `TE == 1` with a bounded timeout.
    #[inline]
    pub fn start(&self) -> Result<(), OstmError> {
        // SAFETY: `TS` is a write-only trigger register in the validated OSTM block.
        unsafe {
            write_volatile((self.base_addr + regs::TS) as *mut u8, OSTM_TRIGGER_MASK);
        }
        syncm();
        let mut remaining = self.timeout_loops;
        while !self.is_running() {
            if remaining == 0 {
                return Err(OstmError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        syncp();
        Ok(())
    }

    /// Stop the OSTM counter (`TT = 1`) and poll `TE == 0` with a bounded timeout.
    #[inline]
    pub fn stop(&self) -> Result<(), OstmError> {
        // SAFETY: `TT` is a write-only trigger register in the validated OSTM block.
        unsafe {
            write_volatile((self.base_addr + regs::TT) as *mut u8, OSTM_TRIGGER_MASK);
        }
        syncm();
        let mut remaining = self.timeout_loops;
        while self.is_running() {
            if remaining == 0 {
                return Err(OstmError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        syncp();
        Ok(())
    }

    /// Read the current 32-bit counter register (`OSTMnCNT`).
    #[inline(always)]
    pub fn count(&self) -> u32 {
        // SAFETY: `CNT` is a read-only 32-bit counter register in the validated OSTM block.
        unsafe { read_volatile((self.base_addr + regs::CNT) as *const u32) }
    }

    /// Update the 32-bit compare register (`OSTMnCMP`).
    #[inline(always)]
    pub fn set_compare(&self, value: u32) {
        // SAFETY: `CMP` is a read/write 32-bit compare register in the validated OSTM block.
        unsafe {
            write_volatile((self.base_addr + regs::CMP) as *mut u32, value);
        }
        syncm();
    }

    /// Busy-wait for at least `ticks` OSTM ticks (counting up in Free-Running Compare mode,
    /// or counting down in Interval mode), bounded by `max_polls` loop iterations.
    #[inline]
    pub fn try_delay_ticks(&self, ticks: u32, max_polls: u32) -> Result<(), OstmError> {
        if ticks == 0 {
            return Ok(());
        }
        let start = self.count();
        let mut remaining = max_polls;
        loop {
            let now = self.count();
            let elapsed = match self.mode {
                OstmMode::FreeRunningCompare => now.wrapping_sub(start),
                OstmMode::Interval => start.wrapping_sub(now),
            };
            if elapsed >= ticks {
                return Ok(());
            }
            if remaining == 0 {
                return Err(OstmError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    /// Busy-wait for at least `ns` nanoseconds with bounded polling.
    #[inline]
    pub fn try_delay_ns(&self, ns: u32) -> Result<(), OstmError> {
        self.try_delay_ticks(ticks_from_ns(self.clock_hz, ns), self.timeout_loops)
    }

    /// Busy-wait for at least `us` microseconds with bounded polling.
    #[inline]
    pub fn try_delay_us(&self, us: u32) -> Result<(), OstmError> {
        self.try_delay_ticks(ticks_from_us(self.clock_hz, us), self.timeout_loops)
    }

    /// Busy-wait for at least `ms` milliseconds with bounded polling.
    #[inline]
    pub fn try_delay_ms(&self, ms: u32) -> Result<(), OstmError> {
        self.try_delay_ticks(ticks_from_ms(self.clock_hz, ms), self.timeout_loops)
    }

    /// Configure and bind an `INTC2` channel for this OSTM instance via [`crate::intc`].
    ///
    /// # Safety
    /// `channel` must be the valid `INTC2` channel (`32..=1023`) for this OSTM instance,
    /// `priority` must be in `0..=15`, and if `unmask` is `true`, the corresponding vector
    /// slot in `INTBP`/`EBASE` must be installed.
    #[inline]
    pub unsafe fn route_irq(
        &self,
        channel: u16,
        pe: PeId,
        priority: u8,
        mode: VectorMode,
        unmask: bool,
    ) {
        unsafe {
            crate::intc::disable(channel);
            crate::intc::bind_pe(channel, pe);
            crate::intc::configure(channel, priority, mode, !unmask);
        }
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::delay::DelayNs for Ostm {
    #[inline]
    fn delay_ns(&mut self, ns: u32) {
        let _ = self.try_delay_ns(ns);
    }

    #[inline]
    fn delay_us(&mut self, us: u32) {
        let _ = self.try_delay_us(us);
    }

    #[inline]
    fn delay_ms(&mut self, ms: u32) {
        let _ = self.try_delay_ms(ms);
    }
}
