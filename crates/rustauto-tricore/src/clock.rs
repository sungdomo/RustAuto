//! Typed system PLL and clock-distribution bring-up helpers for AURIX TC3xx
//! (`SCU` CCU/PLL) and AURIX TC4xx (`CLOCK` / `SYSPLL`).
//!
//! Aligns Flash bring-up with Infineon iLLD `IfxScuCcu_init`:
//! 1. Configure PFLASH wait states (`DMU_HF_PWAIT` / `FLASH0_FCON`) before
//!    raising system frequency.
//! 2. Configure peripheral and bus dividers (`CCUCON1..5` and `CCUCON0`).
//! 3. Lock the System PLL at a safe initial `K2DIV` (and Peripheral PLL
//!    `PERPLLCON0/1` when configured).
//! 4. Switch `CLKSEL` to `f_PLL0`.
//! 5. Step `K2DIV` down to the target frequency with `K2RDY` checks and
//!    stabilization delays between steps to avoid current-inrush brownout
//!    resets.

/// Maximum number of descending `K2` ramp steps (`k2_initial` up to `8` down
/// to `1` yields at most `7` steps).
pub const MAX_K2_STEPS: usize = 7;

/// Error returned when PLL configuration or lock acquisition fails.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    /// One or more PLL, peripheral PLL, bus divider, or Flash wait-state
    /// parameters were zero or out of hardware range.
    InvalidDivider = 2,
    /// The System PLL or Peripheral PLL did not assert its `LOCK` (or `K2RDY`)
    /// status bit within the configured polling budget.
    LockTimeout = 3,
    /// A `CCUCON` register remained busy (`LCK == 1`) past the configured
    /// polling budget.
    CcuBusyTimeout = 4,
}

impl ClockError {
    /// Return the stable non-zero numeric error code passed to
    /// `_rustauto_clock_init_failed`.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// Program Flash (PFLASH) wait-state configuration applied before raising
/// system clock frequency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlashWaitConfig {
    /// PFLASH read wait states (`0..=63` for TC3xx `DMU_HF_PWAIT.RFLASH`,
    /// `0..=15` for TC4xx `FLASH0_FCON.WSPFLASH`).
    pub pflash_wait_states: u8,
    /// PFLASH ECC error-correction wait states (`0..=7` for TC3xx
    /// `DMU_HF_PWAIT.RPF`, `0..=3` for TC4xx `FLASH0_FCON.WSECPF`).
    pub pflash_ecc_wait_states: u8,
}

impl FlashWaitConfig {
    /// Default PFLASH wait states for TC3xx at 300 MHz `f_SRI` (`RFLASH = 5`, `RPF = 1`).
    pub const TC3XX_300MHZ: Self = Self {
        pflash_wait_states: 5,
        pflash_ecc_wait_states: 1,
    };

    /// Default PFLASH wait states for TC4xx at 400 MHz `f_SRI` (`WSPFLASH = 7`, `WSECPF = 2`).
    pub const TC4XX_400MHZ: Self = Self {
        pflash_wait_states: 7,
        pflash_ecc_wait_states: 2,
    };

    /// Create a new [`FlashWaitConfig`].
    #[inline(always)]
    pub const fn new(pflash_wait_states: u8, pflash_ecc_wait_states: u8) -> Self {
        Self {
            pflash_wait_states,
            pflash_ecc_wait_states,
        }
    }

    /// Validate that wait-state fields fit within hardware bitfields.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), ClockError> {
        if self.pflash_wait_states > 63 || self.pflash_ecc_wait_states > 7 {
            return Err(ClockError::InvalidDivider);
        }
        Ok(())
    }

    /// Encode AURIX TC3xx `DMU_HF_PWAIT` (`RFLASH` in `[5:0]`, `RPF` in `[10:8]`).
    #[inline(always)]
    pub const fn encode_dmu_hf_pwait(&self) -> u32 {
        ((self.pflash_wait_states as u32) & 0x3F)
            | (((self.pflash_ecc_wait_states as u32) & 0x7) << 8)
    }

    /// Encode AURIX TC4xx `FLASH0_FCON` (`WSPFLASH` in `[3:0]`, `WSECPF` in `[5:4]`).
    #[inline(always)]
    pub const fn encode_flash0_fcon(&self) -> u32 {
        ((self.pflash_wait_states as u32) & 0xF)
            | (((self.pflash_ecc_wait_states as u32) & 0x3) << 4)
    }
}

/// Peripheral PLL divider configuration (`PERPLLCON0` and `PERPLLCON1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerPllConfig {
    /// Input pre-divider `P` (`1..=8`, encoded as `P - 1`).
    pub p_div: u8,
    /// Feedback multiplier `N` (`1..=128`, encoded as `N - 1`).
    pub n_div: u8,
    /// `f_PLL1` output post-divider `K2` (`1..=8`, encoded as `K2 - 1`).
    pub k2_div: u8,
    /// `f_PLL2` output post-divider `K3` (`1..=8`, encoded as `K3 - 1`).
    pub k3_div: u8,
}

impl PerPllConfig {
    /// Default TC3xx Peripheral PLL from a 20 MHz crystal
    /// (`P=1, N=32, K2=2, K3=2` -> `f_DCO = 640 MHz`, `f_PLL1 = 320 MHz`, `f_PLL2 = 200 MHz`).
    pub const TC3XX_FROM_20MHZ: Self = Self {
        p_div: 1,
        n_div: 32,
        k2_div: 2,
        k3_div: 2,
    };

    /// Default TC4xx Peripheral PLL from a 25 MHz crystal
    /// (`P=1, N=32, K2=2, K3=2` -> `f_DCO = 800 MHz`, `f_PLL1 = 400 MHz`).
    pub const TC4XX_FROM_25MHZ: Self = Self {
        p_div: 1,
        n_div: 32,
        k2_div: 2,
        k3_div: 2,
    };

    /// Create a new [`PerPllConfig`].
    #[inline(always)]
    pub const fn new(p_div: u8, n_div: u8, k2_div: u8, k3_div: u8) -> Self {
        Self {
            p_div,
            n_div,
            k2_div,
            k3_div,
        }
    }

    /// Validate that `p_div`, `n_div`, `k2_div`, and `k3_div` are within hardware bounds.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), ClockError> {
        if self.p_div == 0
            || self.p_div > 8
            || self.n_div == 0
            || self.n_div > 128
            || self.k2_div == 0
            || self.k2_div > 8
            || self.k3_div == 0
            || self.k3_div > 8
        {
            return Err(ClockError::InvalidDivider);
        }
        Ok(())
    }

    /// Encode `PERPLLCON0` (`PLLPWR=1`, `PDIV` in `[26:24]`, `NDIV` in `[15:9]`).
    #[inline(always)]
    pub const fn encode_perpllcon0(&self) -> u32 {
        let pdiv = ((self.p_div.saturating_sub(1)) as u32) & 0x7;
        let ndiv = ((self.n_div.saturating_sub(1)) as u32) & 0x7F;
        (pdiv << 24) | (1 << 16) | (ndiv << 9)
    }

    /// Encode `PERPLLCON1` (`K2DIV` in `[2:0]`, `K3DIV` in `[10:8]`).
    #[inline(always)]
    pub const fn encode_perpllcon1(&self) -> u32 {
        let k2 = ((self.k2_div.saturating_sub(1)) as u32) & 0x7;
        let k3 = ((self.k3_div.saturating_sub(1)) as u32) & 0x7;
        k2 | (k3 << 8)
    }
}

/// CCU bus and peripheral clock divider configuration (`CCUCON0` divider fields
/// plus `CCUCON1..5`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusDividerConfig {
    /// STM system timer divider (`1..=15`, `CCUCON0[3:0]`).
    pub stm_div: u8,
    /// GTM timer divider (`1..=15`, `CCUCON0[7:4]`).
    pub gtm_div: u8,
    /// SRI bus divider (`1..=15`, `CCUCON0[11:8]`).
    pub sri_div: u8,
    /// SPB peripheral bus divider (`1..=15`, `CCUCON0[19:16]`).
    pub spb_div: u8,
    /// BBB back-bone bus divider (`1..=15`, `CCUCON0[23:20]`).
    pub bbb_div: u8,
    /// FSI Flash interface divider (`1..=3`, `CCUCON0[25:24]`).
    pub fsi_div: u8,
    /// FSI2 Flash interface divider (`1..=3`, `CCUCON0[27:26]`).
    pub fsi2_div: u8,
    /// `CCUCON1` peripheral divider word (excluding `LCK`/`UP` bits).
    pub ccucon1: u32,
    /// `CCUCON2` peripheral divider word (excluding `LCK`/`UP` bits).
    pub ccucon2: u32,
    /// `CCUCON3` clock divider/monitor word (excluding `LCK`/`UP` bits).
    pub ccucon3: u32,
    /// `CCUCON4` clock divider/monitor word (excluding `LCK`/`UP` bits).
    pub ccucon4: u32,
    /// `CCUCON5` peripheral divider word (excluding `LCK`/`UP` bits).
    pub ccucon5: u32,
}

impl BusDividerConfig {
    /// Default TC3xx bus dividers for 300 MHz `f_SOURCE0` (`f_SRI = 300 MHz`,
    /// `f_BBB = 150 MHz`, `f_SPB = 100 MHz`, `f_STM = 100 MHz`, `f_GTM = 150 MHz`).
    pub const TC3XX_300MHZ: Self = Self {
        stm_div: 3,
        gtm_div: 2,
        sri_div: 1,
        spb_div: 3,
        bbb_div: 2,
        fsi_div: 3,
        fsi2_div: 1,
        ccucon1: 0x2121_0012,
        ccucon2: 0x0000_0101,
        ccucon3: 0x0000_0000,
        ccucon4: 0x0000_0000,
        ccucon5: 0x0000_0032,
    };

    /// Default TC4xx bus dividers for 400 MHz `f_SOURCE0` (`f_SRI = 400 MHz`,
    /// `f_BBB = 200 MHz`, `f_SPB = 100 MHz`, `f_STM = 100 MHz`, `f_GTM = 200 MHz`).
    pub const TC4XX_400MHZ: Self = Self {
        stm_div: 4,
        gtm_div: 2,
        sri_div: 1,
        spb_div: 4,
        bbb_div: 2,
        fsi_div: 3,
        fsi2_div: 1,
        ccucon1: 0x2121_0012,
        ccucon2: 0x0000_0101,
        ccucon3: 0x0000_0000,
        ccucon4: 0x0000_0000,
        ccucon5: 0x0000_0042,
    };

    /// Validate that all `CCUCON0` divider fields fall within hardware bounds.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), ClockError> {
        if self.stm_div == 0
            || self.stm_div > 15
            || self.gtm_div == 0
            || self.gtm_div > 15
            || self.sri_div == 0
            || self.sri_div > 15
            || self.spb_div == 0
            || self.spb_div > 15
            || self.bbb_div == 0
            || self.bbb_div > 15
            || self.fsi_div == 0
            || self.fsi_div > 3
            || self.fsi2_div == 0
            || self.fsi2_div > 3
        {
            return Err(ClockError::InvalidDivider);
        }
        Ok(())
    }

    /// Encode the divider bitfields (`bits [27:0]`) of `CCUCON0`.
    #[inline(always)]
    pub const fn encode_ccucon0_dividers(&self) -> u32 {
        ((self.stm_div as u32) & 0xF)
            | (((self.gtm_div as u32) & 0xF) << 4)
            | (((self.sri_div as u32) & 0xF) << 8)
            | (((self.spb_div as u32) & 0xF) << 16)
            | (((self.bbb_div as u32) & 0xF) << 20)
            | (((self.fsi_div as u32) & 0x3) << 24)
            | (((self.fsi2_div as u32) & 0x3) << 26)
    }
}

/// System PLL divider, `K2` ramping, Flash wait-state, Peripheral PLL, and bus
/// divider configuration (`f_pll = f_osc * N / (P * K2)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PllConfig {
    /// Input pre-divider `P` (`1..=8`, encoded as `P - 1`).
    pub p_div: u8,
    /// Feedback multiplier `N` (`1..=128`, encoded as `N - 1`).
    pub n_div: u8,
    /// Target output post-divider `K2` (`1..=8`, encoded as `K2 - 1`).
    pub k2_div: u8,
    /// Safe initial post-divider `K2` used during PLL lock and clock switch
    /// (`1..=8`) before stepping down to `k2_div`. If `k2_div >= k2_initial`,
    /// `k2_div` is programmed directly and no extra ramp writes are issued.
    pub k2_initial: u8,
    /// Spin-loop stabilization delay executed after each descending `K2` step.
    pub k2_step_delay_loops: u32,
    /// Maximum number of status-poll iterations to wait for PLL lock, `K2RDY`,
    /// or `CCUCON.LCK`.
    pub timeout_loops: u32,
    /// PFLASH wait-state settings programmed before raising clock frequency.
    pub flash_wait: FlashWaitConfig,
    /// Optional Peripheral PLL configuration (`PERPLLCON0` / `PERPLLCON1`).
    pub per_pll: Option<PerPllConfig>,
    /// CCU bus divider configuration (`CCUCON0` dividers and `CCUCON1..5`).
    pub bus_dividers: BusDividerConfig,
}

impl PllConfig {
    /// Default safe initial `K2` divider (`6`, yielding `100 MHz` from a `600 MHz` DCO).
    pub const DEFAULT_K2_INITIAL: u8 = 6;
    /// Default stabilization spin iterations between consecutive `K2` ramp steps.
    pub const DEFAULT_K2_STEP_DELAY_LOOPS: u32 = 2_000;

    /// Create a new [`PllConfig`] with explicit divider values and lock timeout,
    /// using safe defaults for `K2` ramping, PFLASH wait states, and bus dividers.
    #[inline(always)]
    pub const fn new(p_div: u8, n_div: u8, k2_div: u8, timeout_loops: u32) -> Self {
        Self {
            p_div,
            n_div,
            k2_div,
            k2_initial: Self::DEFAULT_K2_INITIAL,
            k2_step_delay_loops: Self::DEFAULT_K2_STEP_DELAY_LOOPS,
            timeout_loops,
            flash_wait: FlashWaitConfig::TC3XX_300MHZ,
            per_pll: None,
            bus_dividers: BusDividerConfig::TC3XX_300MHZ,
        }
    }

    /// Return a copy of this configuration with explicit `K2` ramp parameters.
    #[inline(always)]
    pub const fn with_k2_ramp(mut self, k2_initial: u8, k2_step_delay_loops: u32) -> Self {
        self.k2_initial = k2_initial;
        self.k2_step_delay_loops = k2_step_delay_loops;
        self
    }

    /// Return a copy of this configuration with explicit PFLASH wait states.
    #[inline(always)]
    pub const fn with_flash_wait(mut self, flash_wait: FlashWaitConfig) -> Self {
        self.flash_wait = flash_wait;
        self
    }

    /// Return a copy of this configuration with an explicit Peripheral PLL setup.
    #[inline(always)]
    pub const fn with_per_pll(mut self, per_pll: Option<PerPllConfig>) -> Self {
        self.per_pll = per_pll;
        self
    }

    /// Return a copy of this configuration with explicit CCU bus dividers.
    #[inline(always)]
    pub const fn with_bus_dividers(mut self, bus_dividers: BusDividerConfig) -> Self {
        self.bus_dividers = bus_dividers;
        self
    }

    /// Validate that all PLL, `K2` ramp, Flash wait-state, Peripheral PLL, and
    /// bus divider parameters fall within hardware bounds.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), ClockError> {
        if self.p_div == 0
            || self.p_div > 8
            || self.n_div == 0
            || self.n_div > 128
            || self.k2_div == 0
            || self.k2_div > 8
            || self.k2_initial == 0
            || self.k2_initial > 8
        {
            return Err(ClockError::InvalidDivider);
        }
        if let Err(err) = self.flash_wait.validate() {
            return Err(err);
        }
        if let Some(per) = self.per_pll
            && let Err(err) = per.validate()
        {
            return Err(err);
        }
        if let Err(err) = self.bus_dividers.validate() {
            return Err(err);
        }
        Ok(())
    }

    /// Return the initial `K2` divider written before waiting for PLL lock.
    ///
    /// When `k2_div >= k2_initial`, returns `k2_div` directly so no redundant
    /// ramp writes occur.
    #[inline(always)]
    pub const fn effective_initial_k2(&self) -> u8 {
        if self.k2_div >= self.k2_initial {
            self.k2_div
        } else {
            self.k2_initial
        }
    }

    /// Compute the descending `K2` divider ramp steps (`k2_initial - 1` down to
    /// `k2_div`) applied after PLL lock and clock-source switch.
    ///
    /// Returns `(steps, len)` where `&steps[..len]` are the ordered `K2` values
    /// to write. When `k2_div >= k2_initial`, `len` is `0`.
    #[inline(always)]
    pub const fn k2_ramp_steps(&self) -> ([u8; MAX_K2_STEPS], usize) {
        let mut steps = [0u8; MAX_K2_STEPS];
        if self.k2_div >= self.k2_initial {
            return (steps, 0);
        }
        let mut idx = 0usize;
        let mut cur = self.k2_initial - 1;
        while cur >= self.k2_div && idx < MAX_K2_STEPS {
            steps[idx] = cur;
            idx += 1;
            if cur == self.k2_div {
                break;
            }
            cur -= 1;
        }
        (steps, idx)
    }

    /// Encode `SYSPLLCON0` (`INSEL=1` XTAL, `PLLPWR=1`, `PDIV`, `NDIV`).
    #[inline(always)]
    pub const fn encode_syspllcon0(&self) -> u32 {
        let pdiv = ((self.p_div.saturating_sub(1)) as u32) & 0x7;
        let ndiv = ((self.n_div.saturating_sub(1)) as u32) & 0x7F;
        // INSEL = 1 (bits [31:30]), PDIV (bits [26:24]), PLLPWR = 1 (bit 16), NDIV (bits [15:9])
        (1 << 30) | (pdiv << 24) | (1 << 16) | (ndiv << 9)
    }

    /// Encode `SYSPLLCON1` for an explicit `k2_div` value (`K2DIV` in bits `[2:0]`).
    #[inline(always)]
    pub const fn encode_syspllcon1_for_k2(k2_div: u8) -> u32 {
        ((k2_div.saturating_sub(1)) as u32) & 0x7
    }

    /// Encode `SYSPLLCON1` for the final target `k2_div` (`K2DIV` in bits `[2:0]`).
    #[inline(always)]
    pub const fn encode_syspllcon1(&self) -> u32 {
        Self::encode_syspllcon1_for_k2(self.k2_div)
    }
}

#[inline(always)]
fn spin_delay(loops: u32) {
    let mut rem = loops;
    while rem > 0 {
        rem -= 1;
        core::hint::spin_loop();
    }
}

/// AURIX TC3xx SCU Clock Control Unit (`CCU`) and System PLL helpers.
pub mod tc3xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{
        BusDividerConfig, ClockError, FlashWaitConfig, PerPllConfig, PllConfig, spin_delay,
    };
    use crate::dsync;
    use crate::endinit::tc3xx::{self as endinit, SCU_BASE};

    /// DMU Host Flash Program Wait-Cycle Control Register (`DMU_HF_PWAIT`, `0xF804_004C`).
    pub const DMU_HF_PWAIT: usize = 0xF804_004C;
    /// Oscillator Control Register (`SCU_OSCCON`, `0xF003_6010`).
    pub const SCU_OSCCON: usize = SCU_BASE + 0x0010;
    /// System PLL Status Register (`SCU_SYSPLLSTAT`, `0xF003_6014`).
    pub const SCU_SYSPLLSTAT: usize = SCU_BASE + 0x0014;
    /// System PLL Configuration Register 0 (`SCU_SYSPLLCON0`, `0xF003_6018`).
    pub const SCU_SYSPLLCON0: usize = SCU_BASE + 0x0018;
    /// System PLL Configuration Register 1 (`SCU_SYSPLLCON1`, `0xF003_601C`).
    pub const SCU_SYSPLLCON1: usize = SCU_BASE + 0x001C;
    /// Peripheral PLL Status Register (`SCU_PERPLLSTAT`, `0xF003_6024`).
    pub const SCU_PERPLLSTAT: usize = SCU_BASE + 0x0024;
    /// Peripheral PLL Configuration Register 0 (`SCU_PERPLLCON0`, `0xF003_6028`).
    pub const SCU_PERPLLCON0: usize = SCU_BASE + 0x0028;
    /// Peripheral PLL Configuration Register 1 (`SCU_PERPLLCON1`, `0xF003_602C`).
    pub const SCU_PERPLLCON1: usize = SCU_BASE + 0x002C;
    /// CCU Clock Control Register 0 (`SCU_CCUCON0`, `0xF003_6030`).
    pub const SCU_CCUCON0: usize = SCU_BASE + 0x0030;
    /// CCU Clock Control Register 1 (`SCU_CCUCON1`, `0xF003_6034`).
    pub const SCU_CCUCON1: usize = SCU_BASE + 0x0034;
    /// CCU Clock Control Register 2 (`SCU_CCUCON2`, `0xF003_6040`).
    pub const SCU_CCUCON2: usize = SCU_BASE + 0x0040;
    /// CCU Clock Control Register 3 (`SCU_CCUCON3`, `0xF003_6044`).
    pub const SCU_CCUCON3: usize = SCU_BASE + 0x0044;
    /// CCU Clock Control Register 4 (`SCU_CCUCON4`, `0xF003_6048`).
    pub const SCU_CCUCON4: usize = SCU_BASE + 0x0048;
    /// CCU Clock Control Register 5 (`SCU_CCUCON5`, `0xF003_604C`).
    pub const SCU_CCUCON5: usize = SCU_BASE + 0x004C;

    /// `SCU_SYSPLLSTAT.LOCK` bit mask (bit 2).
    pub const SYSPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `SCU_SYSPLLSTAT.K2RDY` bit mask (bit 5).
    pub const SYSPLLSTAT_K2RDY_MASK: u32 = 1 << 5;
    /// `SCU_PERPLLSTAT.LOCK` bit mask (bit 2).
    pub const PERPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `SCU_CCUCON0.CLKSEL` value selecting `f_PLL0` (bits `[29:28] = 0b01`).
    pub const CCUCON0_CLKSEL_PLL0: u32 = 1 << 28;
    /// `SCU_CCUCON0.UP` update-request bit mask (bit 30).
    pub const CCUCON0_UP_MASK: u32 = 1 << 30;
    /// `SCU_CCUCON0.LCK` busy-lock bit mask (bit 31).
    pub const CCUCON0_LCK_MASK: u32 = 1 << 31;

    /// Default TC3xx system PLL configuration targeting 300 MHz from a 20 MHz
    /// crystal (`P=2, N=60, K2=2`), locking at `K2=6` (100 MHz) and stepping
    /// down `6 -> 5 -> 4 -> 3 -> 2` with PFLASH wait states, Peripheral PLL,
    /// and CCU bus dividers configured.
    pub const DEFAULT_300MHZ_FROM_20MHZ: PllConfig = PllConfig::new(2, 60, 2, 1_000_000)
        .with_k2_ramp(6, PllConfig::DEFAULT_K2_STEP_DELAY_LOOPS)
        .with_flash_wait(FlashWaitConfig::TC3XX_300MHZ)
        .with_per_pll(Some(PerPllConfig::TC3XX_FROM_20MHZ))
        .with_bus_dividers(BusDividerConfig::TC3XX_300MHZ);

    /// Return `true` if `SCU_SYSPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC3xx silicon with valid access to `SCU_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_sys_pll_locked() -> bool {
        (unsafe { read_volatile(SCU_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_LOCK_MASK) != 0
    }

    /// Return `true` if `SCU_SYSPLLSTAT.K2RDY` is currently asserted.
    ///
    /// # Safety
    /// Requires TC3xx silicon with valid access to `SCU_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_k2_ready() -> bool {
        (unsafe { read_volatile(SCU_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_K2RDY_MASK) != 0
    }

    /// Return `true` if `SCU_PERPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC3xx silicon with valid access to `SCU_PERPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_per_pll_locked() -> bool {
        (unsafe { read_volatile(SCU_PERPLLSTAT as *const u32) } & PERPLLSTAT_LOCK_MASK) != 0
    }

    #[inline]
    unsafe fn wait_ccu_unlocked(reg_addr: usize, timeout_loops: u32) -> Result<(), ClockError> {
        let mut wait = timeout_loops;
        while (unsafe { read_volatile(reg_addr as *const u32) } & CCUCON0_LCK_MASK) != 0 {
            if wait == 0 {
                return Err(ClockError::CcuBusyTimeout);
            }
            wait -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    #[inline]
    unsafe fn write_ccu_reg(
        reg_addr: usize,
        val: u32,
        timeout_loops: u32,
    ) -> Result<(), ClockError> {
        unsafe { wait_ccu_unlocked(reg_addr, timeout_loops)? };
        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                write_volatile(reg_addr as *mut u32, val);
                dsync();
            });
        }
        Ok(())
    }

    /// Configure the TC3xx System PLL, PFLASH wait states (`DMU_HF_PWAIT`),
    /// Peripheral PLL (`PERPLLCON0/1`), and bus dividers (`CCUCON0..5`) using
    /// `cfg`, lock at `effective_initial_k2()`, switch `SCU_CCUCON0.CLKSEL` to
    /// `f_PLL0`, and step `K2DIV` down to `cfg.k2_div`.
    ///
    /// # Safety
    /// Alters PFLASH wait states, the core/peripheral clock tree, and
    /// temporarily unlocks Safety `ENDINIT`. Requires TC3xx silicon and
    /// supervisor privilege.
    #[inline]
    pub unsafe fn configure_sys_pll(cfg: &PllConfig) -> Result<(), ClockError> {
        cfg.validate()?;

        // 1. Program PFLASH wait states before raising frequency.
        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                write_volatile(
                    DMU_HF_PWAIT as *mut u32,
                    cfg.flash_wait.encode_dmu_hf_pwait(),
                );
                dsync();
            });
        }

        // 2. Program CCUCON1..5 and CCUCON0 bus dividers while still on backup clock.
        let div = &cfg.bus_dividers;
        unsafe {
            write_ccu_reg(
                SCU_CCUCON1,
                div.ccucon1 & !CCUCON0_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                SCU_CCUCON2,
                div.ccucon2 & !CCUCON0_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                SCU_CCUCON3,
                div.ccucon3 & !CCUCON0_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                SCU_CCUCON4,
                div.ccucon4 & !CCUCON0_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                SCU_CCUCON5,
                (div.ccucon5 & !(CCUCON0_LCK_MASK | CCUCON0_UP_MASK)) | CCUCON0_UP_MASK,
                cfg.timeout_loops,
            )?;
            wait_ccu_unlocked(SCU_CCUCON0, cfg.timeout_loops)?;
            endinit::with_safety_endinit_unlocked(|| {
                let ccu0 = SCU_CCUCON0 as *mut u32;
                let clksel = read_volatile(ccu0) & (0x3 << 28);
                write_volatile(
                    ccu0,
                    div.encode_ccucon0_dividers() | clksel | CCUCON0_UP_MASK,
                );
                dsync();
            });
        }

        // 3. Configure System PLL at safe initial K2DIV and optional Peripheral PLL.
        let initial_k2 = cfg.effective_initial_k2();
        unsafe {
            endinit::with_safety_endinit_unlocked(|| {
                write_volatile(SCU_SYSPLLCON0 as *mut u32, cfg.encode_syspllcon0());
                write_volatile(
                    SCU_SYSPLLCON1 as *mut u32,
                    PllConfig::encode_syspllcon1_for_k2(initial_k2),
                );
                if let Some(per) = cfg.per_pll {
                    write_volatile(SCU_PERPLLCON0 as *mut u32, per.encode_perpllcon0());
                    write_volatile(SCU_PERPLLCON1 as *mut u32, per.encode_perpllcon1());
                }
                dsync();
            });
        }

        // 4. Wait for System PLL (and Peripheral PLL, if enabled) lock.
        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_sys_pll_locked() } {
            if remaining == 0 {
                return Err(ClockError::LockTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        if cfg.per_pll.is_some() {
            let mut per_rem = cfg.timeout_loops;
            while !unsafe { is_per_pll_locked() } {
                if per_rem == 0 {
                    return Err(ClockError::LockTimeout);
                }
                per_rem -= 1;
                core::hint::spin_loop();
            }
        }

        // 5. Switch SCU_CCUCON0.CLKSEL to f_PLL0 at the safe initial K2DIV.
        unsafe {
            wait_ccu_unlocked(SCU_CCUCON0, cfg.timeout_loops)?;
            endinit::with_safety_endinit_unlocked(|| {
                let ccu0 = SCU_CCUCON0 as *mut u32;
                let val = div.encode_ccucon0_dividers() | CCUCON0_CLKSEL_PLL0 | CCUCON0_UP_MASK;
                write_volatile(ccu0, val);
                dsync();
            });
        }

        // 6. Step K2DIV down to target with K2RDY wait and stabilization delay.
        let (steps, step_count) = cfg.k2_ramp_steps();
        let mut idx = 0usize;
        while idx < step_count {
            let mut k2_rem = cfg.timeout_loops;
            while !unsafe { is_k2_ready() } {
                if k2_rem == 0 {
                    return Err(ClockError::LockTimeout);
                }
                k2_rem -= 1;
                core::hint::spin_loop();
            }
            let step_k2 = steps[idx];
            unsafe {
                endinit::with_safety_endinit_unlocked(|| {
                    write_volatile(
                        SCU_SYSPLLCON1 as *mut u32,
                        PllConfig::encode_syspllcon1_for_k2(step_k2),
                    );
                    dsync();
                });
            }
            spin_delay(cfg.k2_step_delay_loops);
            idx += 1;
        }

        Ok(())
    }
}

/// AURIX TC4xx (TC1.8) `CLOCK` / System PLL helpers.
pub mod tc4xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{
        BusDividerConfig, ClockError, FlashWaitConfig, PerPllConfig, PllConfig, spin_delay,
    };
    use crate::dsync;
    use crate::endinit::tc4xx::{self as prot, SMM_PROTSE};

    /// Flash Configuration Register (`FLASH0_FCON`, `0xF800_2014`) for PFLASH wait states.
    pub const FLASH0_FCON: usize = 0xF800_2014;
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
    /// Peripheral PLL Status Register (`CLOCK_PERPLLSTAT`).
    pub const CLOCK_PERPLLSTAT: usize = CLOCK_BASE + 0x0110;
    /// Peripheral PLL Configuration Register 0 (`CLOCK_PERPLLCON0`).
    pub const CLOCK_PERPLLCON0: usize = CLOCK_BASE + 0x0114;
    /// Peripheral PLL Configuration Register 1 (`CLOCK_PERPLLCON1`).
    pub const CLOCK_PERPLLCON1: usize = CLOCK_BASE + 0x0118;
    /// CCU Clock Control Register 0 (`CLOCK_CCUCON`).
    pub const CLOCK_CCUCON: usize = CLOCK_BASE + 0x0120;
    /// CCU Clock Control Register 1 (`CLOCK_CCUCON1`).
    pub const CLOCK_CCUCON1: usize = CLOCK_BASE + 0x0124;
    /// CCU Clock Control Register 2 (`CLOCK_CCUCON2`).
    pub const CLOCK_CCUCON2: usize = CLOCK_BASE + 0x0128;
    /// CCU Clock Control Register 3 (`CLOCK_CCUCON3`).
    pub const CLOCK_CCUCON3: usize = CLOCK_BASE + 0x012C;
    /// CCU Clock Control Register 4 (`CLOCK_CCUCON4`).
    pub const CLOCK_CCUCON4: usize = CLOCK_BASE + 0x0130;
    /// CCU Clock Control Register 5 (`CLOCK_CCUCON5`).
    pub const CLOCK_CCUCON5: usize = CLOCK_BASE + 0x0134;

    /// `CLOCK_SYSPLLSTAT.LOCK` bit mask (bit 2).
    pub const SYSPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `CLOCK_SYSPLLSTAT.K2RDY` bit mask (bit 5).
    pub const SYSPLLSTAT_K2RDY_MASK: u32 = 1 << 5;
    /// `CLOCK_PERPLLSTAT.LOCK` bit mask (bit 2).
    pub const PERPLLSTAT_LOCK_MASK: u32 = 1 << 2;
    /// `CLOCK_CCUCON.CLKSEL` value selecting `f_PLL0` (bits `[29:28] = 0b01`).
    pub const CCUCON_CLKSEL_PLL0: u32 = 1 << 28;
    /// `CLOCK_CCUCON.UP` update-request bit mask (bit 30).
    pub const CCUCON_UP_MASK: u32 = 1 << 30;
    /// `CLOCK_CCUCON.LCK` busy-lock bit mask (bit 31).
    pub const CCUCON_LCK_MASK: u32 = 1 << 31;

    /// Default TC4xx system PLL configuration targeting 400 MHz from a 25 MHz
    /// crystal (`P=1, N=32, K2=2`), locking at `K2=8` (100 MHz) and stepping
    /// down `8 -> 7 -> 6 -> 5 -> 4 -> 3 -> 2` with PFLASH wait states,
    /// Peripheral PLL, and CCU bus dividers configured.
    pub const DEFAULT_400MHZ_FROM_25MHZ: PllConfig = PllConfig::new(1, 32, 2, 1_000_000)
        .with_k2_ramp(8, PllConfig::DEFAULT_K2_STEP_DELAY_LOOPS)
        .with_flash_wait(FlashWaitConfig::TC4XX_400MHZ)
        .with_per_pll(Some(PerPllConfig::TC4XX_FROM_25MHZ))
        .with_bus_dividers(BusDividerConfig::TC4XX_400MHZ);

    /// Return `true` if `CLOCK_SYSPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC4xx silicon with valid access to `CLOCK_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_sys_pll_locked() -> bool {
        (unsafe { read_volatile(CLOCK_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_LOCK_MASK) != 0
    }

    /// Return `true` if `CLOCK_SYSPLLSTAT.K2RDY` is currently asserted.
    ///
    /// # Safety
    /// Requires TC4xx silicon with valid access to `CLOCK_SYSPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_k2_ready() -> bool {
        (unsafe { read_volatile(CLOCK_SYSPLLSTAT as *const u32) } & SYSPLLSTAT_K2RDY_MASK) != 0
    }

    /// Return `true` if `CLOCK_PERPLLSTAT.LOCK` is currently asserted.
    ///
    /// # Safety
    /// Requires TC4xx silicon with valid access to `CLOCK_PERPLLSTAT`.
    #[inline(always)]
    pub unsafe fn is_per_pll_locked() -> bool {
        (unsafe { read_volatile(CLOCK_PERPLLSTAT as *const u32) } & PERPLLSTAT_LOCK_MASK) != 0
    }

    #[inline]
    unsafe fn wait_ccu_unlocked(reg_addr: usize, timeout_loops: u32) -> Result<(), ClockError> {
        let mut wait = timeout_loops;
        while (unsafe { read_volatile(reg_addr as *const u32) } & CCUCON_LCK_MASK) != 0 {
            if wait == 0 {
                return Err(ClockError::CcuBusyTimeout);
            }
            wait -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    #[inline]
    unsafe fn write_ccu_reg(
        reg_addr: usize,
        val: u32,
        timeout_loops: u32,
    ) -> Result<(), ClockError> {
        unsafe { wait_ccu_unlocked(reg_addr, timeout_loops)? };
        unsafe {
            prot::with_prot_config(SMM_PROTSE, || {
                write_volatile(reg_addr as *mut u32, val);
                dsync();
            });
        }
        Ok(())
    }

    /// Configure the TC4xx System PLL, PFLASH wait states (`FLASH0_FCON`),
    /// Peripheral PLL (`PERPLLCON0/1`), and bus dividers (`CLOCK_CCUCON..5`)
    /// under `SMM_PROTSE`, lock at `effective_initial_k2()`, switch
    /// `CLOCK_CCUCON.CLKSEL` to `f_PLL0`, and step `K2DIV` down to `cfg.k2_div`.
    ///
    /// # Safety
    /// Alters PFLASH wait states, the core/peripheral clock tree, and
    /// temporarily transitions `SMM_PROTSE` into `CONFIG` state. Requires
    /// TC4xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn configure_sys_pll(cfg: &PllConfig) -> Result<(), ClockError> {
        cfg.validate()?;

        // 1. Program PFLASH wait states before raising frequency.
        unsafe {
            prot::with_prot_config(SMM_PROTSE, || {
                write_volatile(FLASH0_FCON as *mut u32, cfg.flash_wait.encode_flash0_fcon());
                dsync();
            });
        }

        // 2. Program CLOCK_CCUCON1..5 and CLOCK_CCUCON bus dividers while on backup clock.
        let div = &cfg.bus_dividers;
        unsafe {
            write_ccu_reg(
                CLOCK_CCUCON1,
                div.ccucon1 & !CCUCON_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                CLOCK_CCUCON2,
                div.ccucon2 & !CCUCON_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                CLOCK_CCUCON3,
                div.ccucon3 & !CCUCON_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                CLOCK_CCUCON4,
                div.ccucon4 & !CCUCON_LCK_MASK,
                cfg.timeout_loops,
            )?;
            write_ccu_reg(
                CLOCK_CCUCON5,
                (div.ccucon5 & !(CCUCON_LCK_MASK | CCUCON_UP_MASK)) | CCUCON_UP_MASK,
                cfg.timeout_loops,
            )?;
            wait_ccu_unlocked(CLOCK_CCUCON, cfg.timeout_loops)?;
            prot::with_prot_config(SMM_PROTSE, || {
                let ccu = CLOCK_CCUCON as *mut u32;
                let clksel = read_volatile(ccu) & (0x3 << 28);
                write_volatile(ccu, div.encode_ccucon0_dividers() | clksel | CCUCON_UP_MASK);
                dsync();
            });
        }

        // 3. Configure System PLL at safe initial K2DIV and optional Peripheral PLL.
        let initial_k2 = cfg.effective_initial_k2();
        unsafe {
            prot::with_prot_config(SMM_PROTSE, || {
                write_volatile(CLOCK_SYSPLLCON0 as *mut u32, cfg.encode_syspllcon0());
                write_volatile(
                    CLOCK_SYSPLLCON1 as *mut u32,
                    PllConfig::encode_syspllcon1_for_k2(initial_k2),
                );
                if let Some(per) = cfg.per_pll {
                    write_volatile(CLOCK_PERPLLCON0 as *mut u32, per.encode_perpllcon0());
                    write_volatile(CLOCK_PERPLLCON1 as *mut u32, per.encode_perpllcon1());
                }
                dsync();
            });
        }

        // 4. Wait for System PLL (and Peripheral PLL, if enabled) lock.
        let mut remaining = cfg.timeout_loops;
        while !unsafe { is_sys_pll_locked() } {
            if remaining == 0 {
                return Err(ClockError::LockTimeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        if cfg.per_pll.is_some() {
            let mut per_rem = cfg.timeout_loops;
            while !unsafe { is_per_pll_locked() } {
                if per_rem == 0 {
                    return Err(ClockError::LockTimeout);
                }
                per_rem -= 1;
                core::hint::spin_loop();
            }
        }

        // 5. Switch CLOCK_CCUCON.CLKSEL to f_PLL0 at the safe initial K2DIV.
        unsafe {
            wait_ccu_unlocked(CLOCK_CCUCON, cfg.timeout_loops)?;
            prot::with_prot_config(SMM_PROTSE, || {
                let ccu = CLOCK_CCUCON as *mut u32;
                let val = div.encode_ccucon0_dividers() | CCUCON_CLKSEL_PLL0 | CCUCON_UP_MASK;
                write_volatile(ccu, val);
                dsync();
            });
        }

        // 6. Step K2DIV down to target with K2RDY wait and stabilization delay.
        let (steps, step_count) = cfg.k2_ramp_steps();
        let mut idx = 0usize;
        while idx < step_count {
            let mut k2_rem = cfg.timeout_loops;
            while !unsafe { is_k2_ready() } {
                if k2_rem == 0 {
                    return Err(ClockError::LockTimeout);
                }
                k2_rem -= 1;
                core::hint::spin_loop();
            }
            let step_k2 = steps[idx];
            unsafe {
                prot::with_prot_config(SMM_PROTSE, || {
                    write_volatile(
                        CLOCK_SYSPLLCON1 as *mut u32,
                        PllConfig::encode_syspllcon1_for_k2(step_k2),
                    );
                    dsync();
                });
            }
            spin_delay(cfg.k2_step_delay_loops);
            idx += 1;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k2_step_sequence_tc3xx_default() {
        let cfg = tc3xx::DEFAULT_300MHZ_FROM_20MHZ;
        assert_eq!(cfg.validate(), Ok(()));
        assert_eq!(cfg.effective_initial_k2(), 6);
        let (steps, len) = cfg.k2_ramp_steps();
        assert_eq!(&steps[..len], &[5, 4, 3, 2]);
    }

    #[test]
    fn k2_step_sequence_tc4xx_default() {
        let cfg = tc4xx::DEFAULT_400MHZ_FROM_25MHZ;
        assert_eq!(cfg.validate(), Ok(()));
        assert_eq!(cfg.effective_initial_k2(), 8);
        let (steps, len) = cfg.k2_ramp_steps();
        assert_eq!(&steps[..len], &[7, 6, 5, 4, 3, 2]);
    }

    #[test]
    fn k2_step_sequence_skips_ramp_when_target_at_or_above_initial() {
        let equal_cfg = PllConfig::new(2, 60, 6, 1_000).with_k2_ramp(6, 100);
        assert_eq!(equal_cfg.validate(), Ok(()));
        assert_eq!(equal_cfg.effective_initial_k2(), 6);
        let (_, len_eq) = equal_cfg.k2_ramp_steps();
        assert_eq!(len_eq, 0);

        let higher_cfg = PllConfig::new(2, 60, 8, 1_000).with_k2_ramp(6, 100);
        assert_eq!(higher_cfg.validate(), Ok(()));
        assert_eq!(higher_cfg.effective_initial_k2(), 8);
        let (_, len_hi) = higher_cfg.k2_ramp_steps();
        assert_eq!(len_hi, 0);
    }

    #[test]
    fn pll_config_divider_validation_rejects_out_of_range() {
        assert_eq!(
            PllConfig::new(0, 60, 2, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(9, 60, 2, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 0, 2, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 129, 2, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 0, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 9, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 2, 10).with_k2_ramp(0, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 2, 10).with_k2_ramp(9, 10).validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 2, 10)
                .with_flash_wait(FlashWaitConfig::new(64, 1))
                .validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 2, 10)
                .with_flash_wait(FlashWaitConfig::new(5, 8))
                .validate(),
            Err(ClockError::InvalidDivider)
        );
        assert_eq!(
            PllConfig::new(2, 60, 2, 10)
                .with_per_pll(Some(PerPllConfig::new(1, 32, 0, 2)))
                .validate(),
            Err(ClockError::InvalidDivider)
        );
        let mut bad_bus = BusDividerConfig::TC3XX_300MHZ;
        bad_bus.spb_div = 0;
        assert_eq!(
            PllConfig::new(2, 60, 2, 10)
                .with_bus_dividers(bad_bus)
                .validate(),
            Err(ClockError::InvalidDivider)
        );
        let mut bad_fsi = BusDividerConfig::TC3XX_300MHZ;
        bad_fsi.fsi_div = 4;
        assert_eq!(
            PllConfig::new(2, 60, 2, 10)
                .with_bus_dividers(bad_fsi)
                .validate(),
            Err(ClockError::InvalidDivider)
        );
    }

    #[test]
    fn register_encodings_match_aurix_bitfields() {
        let tc3 = tc3xx::DEFAULT_300MHZ_FROM_20MHZ;
        // INSEL=1 (bit 30), PDIV=2-1=1 (bits 26:24), PLLPWR=1 (bit 16), NDIV=60-1=59 (bits 15:9)
        assert_eq!(
            tc3.encode_syspllcon0(),
            (1 << 30) | (1 << 24) | (1 << 16) | (59 << 9)
        );
        assert_eq!(tc3.encode_syspllcon1(), 1);
        assert_eq!(PllConfig::encode_syspllcon1_for_k2(6), 5);
        assert_eq!(tc3.flash_wait.encode_dmu_hf_pwait(), 5 | (1 << 8));
        assert_eq!(
            tc4xx::DEFAULT_400MHZ_FROM_25MHZ
                .flash_wait
                .encode_flash0_fcon(),
            7 | (2 << 4)
        );
        let per = PerPllConfig::TC3XX_FROM_20MHZ;
        assert_eq!(per.encode_perpllcon0(), (1 << 16) | (31 << 9));
        assert_eq!(per.encode_perpllcon1(), 1 | (1 << 8));
        let ccu0_div = BusDividerConfig::TC3XX_300MHZ.encode_ccucon0_dividers();
        assert_eq!(ccu0_div & 0xF, 3); // stm_div
        assert_eq!((ccu0_div >> 4) & 0xF, 2); // gtm_div
        assert_eq!((ccu0_div >> 8) & 0xF, 1); // sri_div
        assert_eq!((ccu0_div >> 16) & 0xF, 3); // spb_div
        assert_eq!((ccu0_div >> 20) & 0xF, 2); // bbb_div
        assert_eq!((ccu0_div >> 24) & 0x3, 3); // fsi_div
        assert_eq!((ccu0_div >> 26) & 0x3, 1); // fsi2_div
    }
}
