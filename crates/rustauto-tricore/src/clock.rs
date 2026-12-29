//! Typed system PLL and clock-distribution bring-up helpers for AURIX TC3xx
//! (`SCU` CCU/PLL) and AURIX TC4xx (`CLOCK` / `SYSPLL`).

/// Error returned when PLL configuration or lock acquisition fails.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    /// One or more PLL divider parameters (`p_div`, `n_div`, `k2_div`) were zero
    /// or out of hardware range.
    InvalidDivider = 1,
    /// The system PLL or CCU update lock did not clear/assert within the
    /// configured polling budget.
    LockTimeout = 2,
}

impl ClockError {
    /// Return the stable non-zero numeric error code passed to
    /// `_rustauto_clock_init_failed`.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// System PLL divider and lock-timeout configuration (`f_pll = f_osc * N / (P * K2)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PllConfig {
    /// Input pre-divider `P` (`1..=8`, encoded as `P - 1`).
    pub p_div: u8,
    /// Feedback multiplier `N` (`1..=128`, encoded as `N - 1`).
    pub n_div: u8,
    /// Output post-divider `K2` (`1..=8`, encoded as `K2 - 1`).
    pub k2_div: u8,
    /// Maximum number of status-poll iterations to wait for PLL lock.
    pub timeout_loops: u32,
}

impl PllConfig {
    /// Create a new [`PllConfig`] with explicit divider values and lock timeout.
    #[inline(always)]
    pub const fn new(p_div: u8, n_div: u8, k2_div: u8, timeout_loops: u32) -> Self {
        Self {
            p_div,
            n_div,
            k2_div,
            timeout_loops,
        }
    }

    /// Validate that `p_div`, `n_div`, and `k2_div` fall within hardware bounds.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), ClockError> {
        if self.p_div == 0
            || self.p_div > 8
            || self.n_div == 0
            || self.n_div > 128
            || self.k2_div == 0
            || self.k2_div > 8
        {
            return Err(ClockError::InvalidDivider);
        }
        Ok(())
    }

    /// Encode `SYSPLLCON0` (`INSEL=1` XTAL, `PLLPWR=1`, `PDIV`, `NDIV`).
    #[inline(always)]
    pub const fn encode_syspllcon0(&self) -> u32 {
        let pdiv = ((self.p_div.saturating_sub(1)) as u32) & 0x7;
        let ndiv = ((self.n_div.saturating_sub(1)) as u32) & 0x7F;
        // INSEL = 1 (bits [31:30]), PDIV (bits [26:24]), PLLPWR = 1 (bit 16), NDIV (bits [15:9])
        (1 << 30) | (pdiv << 24) | (1 << 16) | (ndiv << 9)
    }

    /// Encode `SYSPLLCON1` (`K2DIV` in bits `[2:0]`).
    #[inline(always)]
    pub const fn encode_syspllcon1(&self) -> u32 {
        ((self.k2_div.saturating_sub(1)) as u32) & 0x7
    }
}

/// AURIX TC3xx SCU Clock Control Unit (`CCU`) and System PLL helpers.
pub mod tc3xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{ClockError, PllConfig};
    use crate::dsync;
    use crate::endinit::tc3xx::{self as endinit, SCU_BASE};

    /// Oscillator Control Register (`SCU_OSCCON`, `0xF003_6010`).
    pub const SCU_OSCCON: usize = SCU_BASE + 0x0010;
    /// System PLL Status Register (`SCU_SYSPLLSTAT`, `0xF003_6014`).
    pub const SCU_SYSPLLSTAT: usize = SCU_BASE + 0x0014;
    /// System PLL Configuration Register 0 (`SCU_SYSPLLCON0`, `0xF003_6018`).
    pub const SCU_SYSPLLCON0: usize = SCU_BASE + 0x0018;
    /// System PLL Configuration Register 1 (`SCU_SYSPLLCON1`, `0xF003_601C`).
    pub const SCU_SYSPLLCON1: usize = SCU_BASE + 0x001C;
    /// CCU Clock Control Register 0 (`SCU_CCUCON0`, `0xF003_6030`).
    pub const SCU_CCUCON0: usize = SCU_BASE + 0x0030;
    /// CCU Clock Control Register 1 (`SCU_CCUCON1`, `0xF003_6034`).
    pub const SCU_CCUCON1: usize = SCU_BASE + 0x0034;

    /// `SCU_SYSPLLSTAT.LOCK` bit mask (bit 2).
    pub const SYSPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `SCU_CCUCON0.CLKSEL` value selecting `f_PLL0` (bits `[29:28] = 0b01`).
    pub const CCUCON0_CLKSEL_PLL0: u32 = 1 << 28;
    /// `SCU_CCUCON0.UP` update-request bit mask (bit 30).
    pub const CCUCON0_UP_MASK: u32 = 1 << 30;
    /// `SCU_CCUCON0.LCK` busy-lock bit mask (bit 31).
    pub const CCUCON0_LCK_MASK: u32 = 1 << 31;

    /// Default TC3xx system PLL configuration targeting 300 MHz from a 20 MHz
    /// crystal (`P=2, N=60, K2=2`).
    pub const DEFAULT_300MHZ_FROM_20MHZ: PllConfig = PllConfig::new(2, 60, 2, 1_000_000);

    /// Return `true` if `SCU_SYSPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC3xx silicon with valid access to `SCU_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_sys_pll_locked() -> bool {
        (unsafe { read_volatile(SCU_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_LOCK_MASK) != 0
    }

    /// Configure the TC3xx System PLL using `cfg`, wait for lock, and switch
    /// `SCU_CCUCON0.CLKSEL` to `f_PLL0`.
    ///
    /// # Safety
    /// Alters the core and peripheral clock tree and temporarily unlocks Safety
    /// `ENDINIT`. Requires TC3xx silicon, supervisor privilege, and valid flash
    /// wait-state configuration for the target frequency.
    #[inline]
    pub unsafe fn configure_sys_pll(cfg: &PllConfig) -> Result<(), ClockError> {
        cfg.validate()?;

        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                write_volatile(SCU_SYSPLLCON0 as *mut u32, cfg.encode_syspllcon0());
                write_volatile(SCU_SYSPLLCON1 as *mut u32, cfg.encode_syspllcon1());
                dsync();
            });
        }

        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_sys_pll_locked() } {
            if remaining == 0 {
                return Err(ClockError::LockTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                let ccu0 = SCU_CCUCON0 as *mut u32;
                let mut remaining = cfg.timeout_loops;
                while (read_volatile(ccu0) & CCUCON0_LCK_MASK) != 0 {
                    if remaining == 0 {
                        return Err(ClockError::LockTimeout);
                    }
                    remaining -= 1;
                    core::hint::spin_loop();
                }
                let val =
                    (read_volatile(ccu0) & !(0x3 << 28)) | CCUCON0_CLKSEL_PLL0 | CCUCON0_UP_MASK;
                write_volatile(ccu0, val);
                dsync();
                Ok(())
            })
        }
    }
}

/// AURIX TC4xx (TC1.8) `CLOCK` / System PLL helpers.
pub mod tc4xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{ClockError, PllConfig};
    use crate::dsync;
    use crate::endinit::tc4xx::{self as prot, SMM_PROTSE};

    /// Base address of the AURIX TC4xx `CLOCK` module (`0xF006_0000`).
    pub const CLOCK_BASE: usize = 0xF006_0000;
    /// Oscillator Control Register (`CLOCK_OSCCON`).
    pub const CLOCK_OSCCON: usize = CLOCK_BASE + 0x0100;
    /// System PLL Status Register (`CLOCK_SYSPLLSTAT`).
    pub const CLOCK_SYSPLLSTAT: usize = CLOCK_BASE + 0x0104;
    /// System PLL Configuration Register 0 (`CLOCK_SYSPLLCON0`).
    pub const CLOCK_SYSPLLCON0: usize = CLOCK_BASE + 0x0108;
    /// System PLL Configuration Register 1 (`CLOCK_SYSPLLCON1`).
    pub const CLOCK_SYSPLLCON1: usize = CLOCK_BASE + 0x010C;
    /// CCU Clock Control Register (`CLOCK_CCUCON`).
    pub const CLOCK_CCUCON: usize = CLOCK_BASE + 0x0120;

    /// `CLOCK_SYSPLLSTAT.LOCK` bit mask (bit 2).
    pub const SYSPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `CLOCK_CCUCON.CLKSEL` value selecting `f_PLL0` (bits `[29:28] = 0b01`).
    pub const CCUCON_CLKSEL_PLL0: u32 = 1 << 28;
    /// `CLOCK_CCUCON.UP` update-request bit mask (bit 30).
    pub const CCUCON_UP_MASK: u32 = 1 << 30;

    /// Default TC4xx system PLL configuration targeting 400 MHz from a 25 MHz
    /// crystal (`P=1, N=32, K2=2`).
    pub const DEFAULT_400MHZ_FROM_25MHZ: PllConfig = PllConfig::new(1, 32, 2, 1_000_000);

    /// Return `true` if `CLOCK_SYSPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC4xx silicon with valid access to `CLOCK_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_sys_pll_locked() -> bool {
        (unsafe { read_volatile(CLOCK_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_LOCK_MASK) != 0
    }

    /// Configure the TC4xx System PLL using `cfg`, wait for lock, and switch
    /// `CLOCK_CCUCON.CLKSEL` to `f_PLL0` under `SMM_PROTSE`.
    ///
    /// # Safety
    /// Alters the core and peripheral clock tree and temporarily transitions
    /// `SMM_PROTSE` into `CONFIG` state. Requires TC4xx silicon and valid flash
    /// wait-state configuration for the target frequency.
    #[inline]
    pub unsafe fn configure_sys_pll(cfg: &PllConfig) -> Result<(), ClockError> {
        cfg.validate()?;

        unsafe {
            prot::with_prot_config(SMM_PROTSE, || {
                write_volatile(CLOCK_SYSPLLCON0 as *mut u32, cfg.encode_syspllcon0());
                write_volatile(CLOCK_SYSPLLCON1 as *mut u32, cfg.encode_syspllcon1());
                dsync();
            });
        }

        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_sys_pll_locked() } {
            if remaining == 0 {
                return Err(ClockError::LockTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        unsafe {
            prot::with_prot_config(SMM_PROTSE, || {
                let ccu = CLOCK_CCUCON as *mut u32;
                let val = (read_volatile(ccu) & !(0x3 << 28)) | CCUCON_CLKSEL_PLL0 | CCUCON_UP_MASK;
                write_volatile(ccu, val);
                dsync();
            });
        }

        Ok(())
    }
}
