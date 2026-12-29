//! Basic Clock Pulse Generator (`CPG`) bring-up helpers for Renesas RH850/U2x.
//!
//! Covers key-code write protection (`CLKKCPROT1`), MainOSC (`MOSCE`/`MOSCS`),
//! system PLL (`PLLE`/`PLLS`), and CPU clock source selection (`CKSC_CPUC`/`CKSC_CPUS`).

use core::marker::PhantomData;
use core::ptr::{read_volatile, write_volatile};

use crate::{syncm, syncp};

/// Base address of the RH850/U2x Clock Pulse Generator (`CPG`, `0xFF98_0000`).
pub const CPG_BASE: usize = 0xFF98_0000;
/// Clock Key-Code Protection Register 1 (`CLKKCPROT1`, `0xFF98_0700`).
pub const CLKKCPROT1: usize = CPG_BASE + 0x0700;
/// MainOSC Enable Register (`MOSCE`, `0xFF98_8000`).
pub const MOSCE: usize = CPG_BASE + 0x8000;
/// MainOSC Status Register (`MOSCS`, `0xFF98_8004`).
pub const MOSCS: usize = CPG_BASE + 0x8004;
/// System PLL Enable Register (`PLLE`, `0xFF98_0000`).
pub const PLLE: usize = CPG_BASE;
/// System PLL Status Register (`PLLS`, `0xFF98_0004`).
pub const PLLS: usize = CPG_BASE + 0x0004;
/// CPU Clock Source Control Register (`CKSC_CPUC`, `0xFF98_0100`).
pub const CKSC_CPUC: usize = CPG_BASE + 0x0100;
/// CPU Clock Source Status Register (`CKSC_CPUS`, `0xFF98_0108`).
pub const CKSC_CPUS: usize = CPG_BASE + 0x0108;

/// Key-code value enabling writes to protected CPG registers (`0xA5A5_A501`).
pub const CLKKCPROT1_ENABLE_WRITE: u32 = 0xA5A5_A501;
/// Key-code value disabling writes to protected CPG registers (`0xA5A5_A500`).
pub const CLKKCPROT1_DISABLE_WRITE: u32 = 0xA5A5_A500;

/// Oscillator/PLL enable trigger bit (`ENTRG`, bit 0).
pub const CLK_ENTRG_MASK: u32 = 1 << 0;
/// Oscillator/PLL stabilized status flag (`MOSCSTAB` / `PLLSTAB`, bit 2).
pub const CLK_STAB_MASK: u32 = 1 << 2;

/// `CKSC_CPUC` selection value choosing the system PLL output (`0x0000_0000`).
pub const CPU_CLK_SEL_PLL: u32 = 0x0000_0000;
/// `CKSC_CPUC` selection value choosing the internal oscillator (`IOSC`, `0x0000_0001`).
pub const CPU_CLK_SEL_IOSC: u32 = 0x0000_0001;

/// Error returned during RH850/U2x clock bring-up.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    /// `MOSCS.MOSCSTAB` did not assert within `timeout_loops`.
    MoscTimeout = 2,
    /// `PLLS.PLLSTAB` did not assert within `timeout_loops`.
    PllTimeout = 3,
    /// `CKSC_CPUS` did not reflect the requested `cpu_clk_sel` within `timeout_loops`.
    ClockSwitchTimeout = 4,
}

impl ClockError {
    /// Return the stable non-zero numeric error code passed to
    /// `_rustauto_clock_init_failed`.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Basic RH850/U2x clock bring-up configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockConfig {
    /// Enable the external MainOSC (`MOSCE`) and wait for `MOSCS.MOSCSTAB`.
    pub enable_mosc: bool,
    /// Enable the system PLL (`PLLE`) and wait for `PLLS.PLLSTAB`.
    pub enable_pll: bool,
    /// Target `CKSC_CPUC` clock selector value (e.g., [`CPU_CLK_SEL_PLL`]).
    pub cpu_clk_sel: u32,
    /// Maximum polling iterations for each stabilization wait loop.
    pub timeout_loops: u32,
}

impl ClockConfig {
    /// Default RH850/U2x bring-up profile enabling MainOSC and system PLL and
    /// selecting PLL as the CPU clock source.
    pub const DEFAULT_PLL: Self = Self {
        enable_mosc: true,
        enable_pll: true,
        cpu_clk_sel: CPU_CLK_SEL_PLL,
        timeout_loops: 1_000_000,
    };

    /// Create a new [`ClockConfig`] with explicit options.
    #[inline(always)]
    pub const fn new(
        enable_mosc: bool,
        enable_pll: bool,
        cpu_clk_sel: u32,
        timeout_loops: u32,
    ) -> Self {
        Self {
            enable_mosc,
            enable_pll,
            cpu_clk_sel,
            timeout_loops,
        }
    }
}

/// Scoped RAII guard that unlocks CPG write protection via `CLKKCPROT1` on
/// entry and re-locks it on drop.
///
/// Dropping this guard writes [`CLKKCPROT1_DISABLE_WRITE`] and issues
/// [`syncm`] / [`syncp`] on normal scope exit, early returns, and stack
/// unwinding (`panic = "unwind"`).
///
/// This type is `!Send` and `!Sync` so that a CPG write-enable acquired on one
/// PE cannot be transferred to another.
#[must_use = "dropping the guard immediately re-locks CLKKCPROT1"]
pub struct ClkWriteGuard {
    _not_send: PhantomData<*mut ()>,
}

impl ClkWriteGuard {
    /// Unlock CPG write protection via `CLKKCPROT1` and return a guard that
    /// re-locks it when dropped.
    ///
    /// # Safety
    /// Requires RH850/U2x silicon and supervisor privilege to access
    /// `CLKKCPROT1`.
    #[inline]
    pub unsafe fn unlock() -> Self {
        unsafe {
            write_volatile(CLKKCPROT1 as *mut u32, CLKKCPROT1_ENABLE_WRITE);
        }
        syncm();
        syncp();
        Self {
            _not_send: PhantomData,
        }
    }
}

impl Drop for ClkWriteGuard {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: The caller upheld the RH850/U2x silicon and supervisor
        // privilege requirements when calling `ClkWriteGuard::unlock`.
        unsafe {
            write_volatile(CLKKCPROT1 as *mut u32, CLKKCPROT1_DISABLE_WRITE);
        }
        syncm();
        syncp();
    }
}

/// Execute closure `f` with CPG write protection unlocked via `CLKKCPROT1`,
/// re-locking write protection when `f` returns or unwinds.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to access `CLKKCPROT1`.
#[inline]
pub unsafe fn with_clk_write_enabled<R>(f: impl FnOnce() -> R) -> R {
    let _guard = unsafe { ClkWriteGuard::unlock() };
    f()
}

/// Return `true` if MainOSC is stabilized (`MOSCS.MOSCSTAB == 1`).
///
/// # Safety
/// Requires RH850/U2x silicon with valid access to `MOSCS`.
#[inline(always)]
pub unsafe fn is_mosc_stable() -> bool {
    (unsafe { read_volatile(MOSCS as *const u32) } & CLK_STAB_MASK) != 0
}

/// Return `true` if the system PLL is stabilized (`PLLS.PLLSTAB == 1`).
///
/// # Safety
/// Requires RH850/U2x silicon with valid access to `PLLS`.
#[inline(always)]
pub unsafe fn is_pll_stable() -> bool {
    (unsafe { read_volatile(PLLS as *const u32) } & CLK_STAB_MASK) != 0
}

/// Run basic RH850/U2x clock initialization according to `cfg`.
///
/// # Safety
/// Modifies the system oscillator, PLL, and CPU clock source registers.
/// Requires RH850/U2x silicon, supervisor privilege, and appropriate flash
/// wait-state settings for the target clock frequency.
#[inline]
pub unsafe fn configure_basic_clocks(cfg: &ClockConfig) -> Result<(), ClockError> {
    if cfg.enable_mosc && !unsafe { is_mosc_stable() } {
        unsafe {
            with_clk_write_enabled(|| {
                write_volatile(MOSCE as *mut u32, CLK_ENTRG_MASK);
            });
        }
        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_mosc_stable() } {
            if remaining == 0 {
                return Err(ClockError::MoscTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    if cfg.enable_pll && !unsafe { is_pll_stable() } {
        unsafe {
            with_clk_write_enabled(|| {
                write_volatile(PLLE as *mut u32, CLK_ENTRG_MASK);
            });
        }
        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_pll_stable() } {
            if remaining == 0 {
                return Err(ClockError::PllTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    unsafe {
        with_clk_write_enabled(|| {
            write_volatile(CKSC_CPUC as *mut u32, cfg.cpu_clk_sel);
        });
    }

    let mut remaining = cfg.timeout_loops;
    while (unsafe { read_volatile(CKSC_CPUS as *const u32) } & 0x3) != (cfg.cpu_clk_sel & 0x3) {
        if remaining == 0 {
            return Err(ClockError::ClockSwitchTimeout);
        }
        remaining -= 1;
        core::hint::spin_loop();
    }

    syncp();
    Ok(())
}
