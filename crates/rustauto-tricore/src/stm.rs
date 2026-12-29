//! System Timer (`STM`) peripheral HAL for Infineon AURIX TC3xx (`TC1.6.2`)
//! and TC4xx (`TC1.8`).
//!
//! Provides typed configuration, atomic 64-bit counter reads (`TIM0` + `CAP`),
//! compare-match configuration (`CMP0`/`CMP1`, `CMCON`, `ICR`, `ISCR`),
//! bounded delay helpers, [`crate::ir::SrcReg`] interrupt routing integration,
//! and an optional `embedded-hal` 1.0 [`DelayNs`](embedded_hal::delay::DelayNs)
//! bridge behind the `embedded-hal` Cargo feature.

use core::ptr::{read_volatile, write_volatile};

use crate::ir::SrcReg;
use crate::{dsync, isync};

/// AURIX TC3xx `STM0..STM5` MMIO base addresses and interrupt router nodes.
pub mod tc3xx {
    use crate::ir::SrcReg;

    /// Base address of `STM0` (`0xF000_1000`).
    pub const STM0_BASE: usize = 0xF000_1000;
    /// Byte stride between consecutive `STMx` instances (`0x100`).
    pub const STM_STRIDE: usize = 0x0100;
    /// Maximum STM instance index on TC39x (`0..=5`).
    pub const MAX_INSTANCE: u8 = 5;

    /// Base address of `SRC_STM0SR0` in the TC3xx Interrupt Router (`0xF003_8300`).
    pub const SRC_STM0_SR0: usize = 0xF003_8300;
    /// Byte stride between consecutive STM SRC groups (`0x08`, two nodes `SR0`/`SR1` each).
    pub const SRC_STM_STRIDE: usize = 0x08;

    /// Return the MMIO base address of `STM<instance>` (`0..=5`).
    ///
    /// # Panics
    /// Panics if `instance > MAX_INSTANCE` (`5`).
    #[inline(always)]
    pub const fn stm_base(instance: u8) -> usize {
        assert!(
            instance <= MAX_INSTANCE,
            "TC3xx STM instance must be in 0..=5"
        );
        STM0_BASE + (instance as usize) * STM_STRIDE
    }

    /// Return the [`SrcReg`] handle for `SRC_STM<instance>SR<node>` (`instance` in `0..=5`, `node` in `0..=1`).
    ///
    /// # Panics
    /// Panics if `instance > 5` or `node > 1`.
    #[inline(always)]
    pub const fn stm_src(instance: u8, node: u8) -> SrcReg {
        assert!(
            instance <= MAX_INSTANCE,
            "TC3xx STM instance must be in 0..=5"
        );
        assert!(node <= 1, "STM service request node must be 0 or 1");
        SrcReg::new(SRC_STM0_SR0 + (instance as usize) * SRC_STM_STRIDE + (node as usize) * 4)
    }
}

/// AURIX TC4xx `STM0..STM5` MMIO base addresses and interrupt router nodes.
pub mod tc4xx {
    use crate::ir::SrcReg;

    /// Base address of `CPU0` System Timer `STM0` (`0xF880_1000`).
    pub const STM0_BASE: usize = 0xF880_1000;
    /// Byte stride between consecutive CPU-local `STMx` blocks (`0x0004_0000`).
    pub const STM_STRIDE: usize = 0x0004_0000;
    /// Maximum STM instance index on TC49x/TC4Dx (`0..=5`).
    pub const MAX_INSTANCE: u8 = 5;

    /// Base address of `SRC_STM0SR0` in the TC4xx Interrupt Router (`0xF443_2300`).
    pub const SRC_STM0_SR0: usize = 0xF443_2300;
    /// Byte stride between consecutive STM SRC groups (`0x08`, two nodes `SR0`/`SR1` each).
    pub const SRC_STM_STRIDE: usize = 0x08;

    /// Return the MMIO base address of `STM<instance>` (`0..=5`).
    ///
    /// # Panics
    /// Panics if `instance > MAX_INSTANCE` (`5`).
    #[inline(always)]
    pub const fn stm_base(instance: u8) -> usize {
        assert!(
            instance <= MAX_INSTANCE,
            "TC4xx STM instance must be in 0..=5"
        );
        STM0_BASE + (instance as usize) * STM_STRIDE
    }

    /// Return the [`SrcReg`] handle for `SRC_STM<instance>SR<node>` (`instance` in `0..=5`, `node` in `0..=1`).
    ///
    /// # Panics
    /// Panics if `instance > 5` or `node > 1`.
    #[inline(always)]
    pub const fn stm_src(instance: u8, node: u8) -> SrcReg {
        assert!(
            instance <= MAX_INSTANCE,
            "TC4xx STM instance must be in 0..=5"
        );
        assert!(node <= 1, "STM service request node must be 0 or 1");
        SrcReg::new(SRC_STM0_SR0 + (instance as usize) * SRC_STM_STRIDE + (node as usize) * 4)
    }
}

/// STM register byte offsets relative to an `STMx` base address.
pub mod regs {
    /// Clock Control Register (`CLC`, `+0x00`).
    pub const CLC: usize = 0x00;
    /// Module Identification Register (`ID`, `+0x08`).
    pub const ID: usize = 0x08;
    /// Timer Register 0: bits `[31:0]` of the 64-bit counter (`TIM0`, `+0x10`).
    pub const TIM0: usize = 0x10;
    /// Timer Register 1: bits `[35:4]` (`TIM1`, `+0x14`).
    pub const TIM1: usize = 0x14;
    /// Timer Register 2: bits `[39:8]` (`TIM2`, `+0x18`).
    pub const TIM2: usize = 0x18;
    /// Timer Register 3: bits `[43:12]` (`TIM3`, `+0x1C`).
    pub const TIM3: usize = 0x1C;
    /// Timer Register 4: bits `[47:16]` (`TIM4`, `+0x20`).
    pub const TIM4: usize = 0x20;
    /// Timer Register 5: bits `[51:20]` (`TIM5`, `+0x24`).
    pub const TIM5: usize = 0x24;
    /// Timer Register 6: bits `[63:32]` (`TIM6`, `+0x28`).
    pub const TIM6: usize = 0x28;
    /// Timer Capture Register: latched bits `[63:32]` on `TIM0` read (`CAP`, `+0x2C`).
    pub const CAP: usize = 0x2C;
    /// Compare Register 0 (`CMP0`, `+0x30`).
    pub const CMP0: usize = 0x30;
    /// Compare Register 1 (`CMP1`, `+0x34`).
    pub const CMP1: usize = 0x34;
    /// Compare Match Control Register (`CMCON`, `+0x38`).
    pub const CMCON: usize = 0x38;
    /// Interrupt Control Register (`ICR`, `+0x3C`).
    pub const ICR: usize = 0x3C;
    /// Interrupt Set/Clear Register (`ISCR`, `+0x40`).
    pub const ISCR: usize = 0x40;
    /// OCDS Control and Status Register (`OCS`, `+0xE8`).
    pub const OCS: usize = 0xE8;
}

/// `CLC.DISR` bit mask (bit 0: module disable request).
pub const CLC_DISR_MASK: u32 = 1 << 0;
/// `CLC.DISS` bit mask (bit 1: module disable status; `0` = enabled).
pub const CLC_DISS_MASK: u32 = 1 << 1;

/// `ICR.CMP0EN` bit mask (bit 0: enable compare 0 interrupt).
pub const ICR_CMP0EN_MASK: u32 = 1 << 0;
/// `ICR.CMP0IR` bit mask (bit 1: compare 0 interrupt flag).
pub const ICR_CMP0IR_MASK: u32 = 1 << 1;
/// `ICR.CMP0OS` bit mask (bit 2: `0` = route to `SR0`, `1` = route to `SR1`).
pub const ICR_CMP0OS_MASK: u32 = 1 << 2;
/// `ICR.CMP1EN` bit mask (bit 4: enable compare 1 interrupt).
pub const ICR_CMP1EN_MASK: u32 = 1 << 4;
/// `ICR.CMP1IR` bit mask (bit 5: compare 1 interrupt flag).
pub const ICR_CMP1IR_MASK: u32 = 1 << 5;
/// `ICR.CMP1OS` bit mask (bit 6: `0` = route to `SR0`, `1` = route to `SR1`).
pub const ICR_CMP1OS_MASK: u32 = 1 << 6;

/// `ISCR.CMP0IRR` bit mask (bit 0: clear compare 0 interrupt flag).
pub const ISCR_CMP0IRR_MASK: u32 = 1 << 0;
/// `ISCR.CMP0IRS` bit mask (bit 1: set compare 0 interrupt flag).
pub const ISCR_CMP0IRS_MASK: u32 = 1 << 1;
/// `ISCR.CMP1IRR` bit mask (bit 2: clear compare 1 interrupt flag).
pub const ISCR_CMP1IRR_MASK: u32 = 1 << 2;
/// `ISCR.CMP1IRS` bit mask (bit 3: set compare 1 interrupt flag).
pub const ISCR_CMP1IRS_MASK: u32 = 1 << 3;

/// Default polling budget for STM module enable and compare waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// Error returned by STM configuration or bounded wait operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StmError {
    /// Peripheral clock frequency was zero or compare bitfield parameters were out of range.
    InvalidConfig = 1,
    /// Hardware status bit (`CLC.DISS` or counter progression) did not settle within `timeout_loops`.
    Timeout = 2,
}

impl StmError {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// STM compare channel selector (`CMP0` or `CMP1`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparator {
    /// Compare register 0 (`CMP0`).
    Cmp0 = 0,
    /// Compare register 1 (`CMP1`).
    Cmp1 = 1,
}

/// STM service request output line (`SR0` or `SR1`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceRequestLine {
    /// Service request output 0 (`SR0`).
    Sr0 = 0,
    /// Service request output 1 (`SR1`).
    Sr1 = 1,
}

/// Configuration for an AURIX `STM` instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StmConfig {
    /// MMIO base address of the STM module (e.g., [`tc3xx::STM0_BASE`] or [`tc4xx::STM0_BASE`]).
    pub base_addr: usize,
    /// Active `f_STM` clock frequency in Hz (must be non-zero; derived from `clock::BusDividerConfig`).
    pub stm_clock_hz: u32,
    /// Maximum polling iterations for bounded hardware waits.
    pub timeout_loops: u32,
}

impl StmConfig {
    /// Create a new [`StmConfig`] for an explicit MMIO base address and `f_STM` clock frequency.
    #[inline(always)]
    pub const fn new(base_addr: usize, stm_clock_hz: u32) -> Self {
        Self {
            base_addr,
            stm_clock_hz,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Create a new [`StmConfig`] for TC3xx `STM<instance>` (`0..=5`).
    ///
    /// # Panics
    /// Panics if `instance > 5`.
    #[inline(always)]
    pub const fn tc3xx(instance: u8, stm_clock_hz: u32) -> Self {
        Self::new(tc3xx::stm_base(instance), stm_clock_hz)
    }

    /// Create a new [`StmConfig`] for TC4xx `STM<instance>` (`0..=5`).
    ///
    /// # Panics
    /// Panics if `instance > 5`.
    #[inline(always)]
    pub const fn tc4xx(instance: u8, stm_clock_hz: u32) -> Self {
        Self::new(tc4xx::stm_base(instance), stm_clock_hz)
    }

    /// Override the bounded polling timeout budget.
    #[inline(always)]
    pub const fn with_timeout_loops(mut self, timeout_loops: u32) -> Self {
        self.timeout_loops = timeout_loops;
        self
    }

    /// Validate that `base_addr` is 4-byte aligned and `stm_clock_hz` is non-zero.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), StmError> {
        if self.base_addr == 0 || !self.base_addr.is_multiple_of(4) || self.stm_clock_hz == 0 {
            return Err(StmError::InvalidConfig);
        }
        Ok(())
    }
}

/// Compare-match window configuration for `CMCON` (`MSIZE` and `MSTART`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompareConfig {
    /// Target comparator (`CMP0` or `CMP1`).
    pub comparator: Comparator,
    /// Number of bits compared minus one (`0..=31`, where `31` compares all 32 bits).
    pub msize: u8,
    /// Lowest bit index of the 64-bit STM counter compared (`0..=31`).
    pub mstart: u8,
    /// Service request line (`SR0` or `SR1`) triggered on match.
    pub output_line: ServiceRequestLine,
    /// Enable interrupt generation in `ICR` immediately.
    pub enable_irq: bool,
}

impl CompareConfig {
    /// Create a full 32-bit compare configuration on bits `[31:0]` of the STM counter.
    #[inline(always)]
    pub const fn full_32bit(comparator: Comparator, output_line: ServiceRequestLine) -> Self {
        Self {
            comparator,
            msize: 31,
            mstart: 0,
            output_line,
            enable_irq: true,
        }
    }

    /// Validate that `msize` and `mstart` fit within 5-bit `CMCON` fields (`0..=31`).
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), StmError> {
        if self.msize > 31 || self.mstart > 31 {
            return Err(StmError::InvalidConfig);
        }
        Ok(())
    }

    /// Encode the `CMCON` bitfield value for this comparator without modifying the other comparator.
    #[inline(always)]
    pub const fn encode_cmcon_update(&self, current_cmcon: u32) -> u32 {
        let field = ((self.msize as u32) & 0x1F) | (((self.mstart as u32) & 0x1F) << 8);
        match self.comparator {
            Comparator::Cmp0 => (current_cmcon & !0x0000_1F1F) | field,
            Comparator::Cmp1 => (current_cmcon & !0x1F1F_0000) | (field << 16),
        }
    }
}

/// Convert a duration in microseconds into STM counter ticks (rounded up, saturating).
#[inline(always)]
pub const fn ticks_from_us(stm_clock_hz: u32, us: u32) -> u64 {
    let num = (stm_clock_hz as u64) * (us as u64);
    num.div_ceil(1_000_000)
}

/// Convert a duration in nanoseconds into STM counter ticks (rounded up, saturating).
#[inline(always)]
pub const fn ticks_from_ns(stm_clock_hz: u32, ns: u32) -> u64 {
    let num = (stm_clock_hz as u64) * (ns as u64);
    num.div_ceil(1_000_000_000)
}

/// Convert a duration in milliseconds into STM counter ticks (rounded up, saturating).
#[inline(always)]
pub const fn ticks_from_ms(stm_clock_hz: u32, ms: u32) -> u64 {
    let num = (stm_clock_hz as u64) * (ms as u64);
    num.div_ceil(1_000)
}

/// Typed handle to an Infineon AURIX System Timer (`STM`) peripheral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stm {
    base_addr: usize,
    stm_clock_hz: u32,
    timeout_loops: u32,
}

impl Stm {
    /// Construct an [`Stm`] handle from a validated [`StmConfig`] without modifying hardware registers.
    ///
    /// # Safety
    /// `cfg.base_addr` must point to a valid AURIX `STM` MMIO register block matching
    /// `cfg.stm_clock_hz`.
    #[inline]
    pub unsafe fn from_config(cfg: StmConfig) -> Result<Self, StmError> {
        cfg.validate()?;
        Ok(Self {
            base_addr: cfg.base_addr,
            stm_clock_hz: cfg.stm_clock_hz,
            timeout_loops: cfg.timeout_loops,
        })
    }

    /// Return the MMIO base address of this STM instance.
    #[inline(always)]
    pub const fn base_addr(&self) -> usize {
        self.base_addr
    }

    /// Return the configured `f_STM` clock frequency in Hz.
    #[inline(always)]
    pub const fn clock_hz(&self) -> u32 {
        self.stm_clock_hz
    }

    /// Enable the STM module clock (`CLC.DISR = 0`) and poll until `CLC.DISS == 0`.
    ///
    /// # Safety
    /// On TC3xx, writing `CLC` requires CPU `ENDINIT` unlocked (e.g., via
    /// [`crate::endinit::tc3xx::with_cpu_endinit_unlocked`]). On TC4xx, writing
    /// `CLC` requires the module's `PROT` register in `Config` state.
    #[inline]
    pub unsafe fn enable_clock(&self) -> Result<(), StmError> {
        let clc = (self.base_addr + regs::CLC) as *mut u32;
        unsafe {
            let cur = read_volatile(clc);
            write_volatile(clc, cur & !CLC_DISR_MASK);
        }
        dsync();
        let mut remaining = self.timeout_loops;
        while (unsafe { read_volatile(clc as *const u32) } & CLC_DISS_MASK) != 0 {
            if remaining == 0 {
                return Err(StmError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        isync();
        Ok(())
    }

    /// Read the 32-bit `ID` register (`STM_ID`).
    #[inline(always)]
    pub fn module_id(&self) -> u32 {
        // SAFETY: `self.base_addr` was validated at construction to point to a valid STM block.
        unsafe { read_volatile((self.base_addr + regs::ID) as *const u32) }
    }

    /// Read the lower 32 bits of the free-running STM counter (`TIM0`).
    #[inline(always)]
    pub fn read_low(&self) -> u32 {
        // SAFETY: `TIM0` is a read-only 32-bit MMIO counter register at `base_addr + 0x10`.
        unsafe { read_volatile((self.base_addr + regs::TIM0) as *const u32) }
    }

    /// Atomically read the 64-bit STM counter by reading `TIM0` followed by `CAP`.
    ///
    /// In AURIX hardware, reading `TIM0` latches bits `[63:32]` into `CAP` so the
    /// pair forms a tear-free 64-bit timestamp.
    #[inline(always)]
    pub fn now_ticks(&self) -> u64 {
        // SAFETY: Reading `TIM0` latches `CAP` in hardware; both registers are read-only MMIO.
        unsafe {
            let lo = read_volatile((self.base_addr + regs::TIM0) as *const u32);
            let hi = read_volatile((self.base_addr + regs::CAP) as *const u32);
            (lo as u64) | ((hi as u64) << 32)
        }
    }

    /// Busy-wait for at least `ticks` STM ticks, bounded by `max_polls` loop iterations
    /// to prevent hanging on a halted or unclocked timer.
    #[inline]
    pub fn try_delay_ticks(&self, ticks: u64, max_polls: u32) -> Result<(), StmError> {
        if ticks == 0 {
            return Ok(());
        }
        let start = self.now_ticks();
        let mut remaining = max_polls;
        while self.now_ticks().wrapping_sub(start) < ticks {
            if remaining == 0 {
                return Err(StmError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    /// Busy-wait for at least `ns` nanoseconds, returning [`StmError::Timeout`] if the
    /// configured polling budget expires before the timer advances.
    #[inline]
    pub fn try_delay_ns(&self, ns: u32) -> Result<(), StmError> {
        self.try_delay_ticks(ticks_from_ns(self.stm_clock_hz, ns), self.timeout_loops)
    }

    /// Busy-wait for at least `us` microseconds, returning [`StmError::Timeout`] if the
    /// configured polling budget expires before the timer advances.
    #[inline]
    pub fn try_delay_us(&self, us: u32) -> Result<(), StmError> {
        self.try_delay_ticks(ticks_from_us(self.stm_clock_hz, us), self.timeout_loops)
    }

    /// Busy-wait for at least `ms` milliseconds, returning [`StmError::Timeout`] if the
    /// configured polling budget expires before the timer advances.
    #[inline]
    pub fn try_delay_ms(&self, ms: u32) -> Result<(), StmError> {
        self.try_delay_ticks(ticks_from_ms(self.stm_clock_hz, ms), self.timeout_loops)
    }

    /// Configure a comparator (`CMP0` or `CMP1`) with `cfg` and write `compare_value`.
    ///
    /// Clears any stale pending interrupt flag in `ISCR` before updating `CMPx` and `ICR`.
    #[inline]
    pub fn configure_compare(
        &self,
        cfg: CompareConfig,
        compare_value: u32,
    ) -> Result<(), StmError> {
        cfg.validate()?;
        let cmcon_ptr = (self.base_addr + regs::CMCON) as *mut u32;
        let icr_ptr = (self.base_addr + regs::ICR) as *mut u32;
        let iscr_ptr = (self.base_addr + regs::ISCR) as *mut u32;
        let cmp_ptr = match cfg.comparator {
            Comparator::Cmp0 => (self.base_addr + regs::CMP0) as *mut u32,
            Comparator::Cmp1 => (self.base_addr + regs::CMP1) as *mut u32,
        };

        // SAFETY: `self.base_addr` points to a valid STM MMIO register block.
        unsafe {
            let cur_cmcon = read_volatile(cmcon_ptr);
            write_volatile(cmcon_ptr, cfg.encode_cmcon_update(cur_cmcon));
            write_volatile(cmp_ptr, compare_value);

            let clear_mask = match cfg.comparator {
                Comparator::Cmp0 => ISCR_CMP0IRR_MASK,
                Comparator::Cmp1 => ISCR_CMP1IRR_MASK,
            };
            write_volatile(iscr_ptr, clear_mask);

            let mut icr = read_volatile(icr_ptr);
            match cfg.comparator {
                Comparator::Cmp0 => {
                    icr &= !(ICR_CMP0EN_MASK | ICR_CMP0OS_MASK);
                    if matches!(cfg.output_line, ServiceRequestLine::Sr1) {
                        icr |= ICR_CMP0OS_MASK;
                    }
                    if cfg.enable_irq {
                        icr |= ICR_CMP0EN_MASK;
                    }
                }
                Comparator::Cmp1 => {
                    icr &= !(ICR_CMP1EN_MASK | ICR_CMP1OS_MASK);
                    if matches!(cfg.output_line, ServiceRequestLine::Sr1) {
                        icr |= ICR_CMP1OS_MASK;
                    }
                    if cfg.enable_irq {
                        icr |= ICR_CMP1EN_MASK;
                    }
                }
            }
            write_volatile(icr_ptr, icr);
        }
        dsync();
        isync();
        Ok(())
    }

    /// Clear the pending compare interrupt flag in `ISCR` for `comparator`.
    #[inline]
    pub fn clear_compare_flag(&self, comparator: Comparator) {
        let mask = match comparator {
            Comparator::Cmp0 => ISCR_CMP0IRR_MASK,
            Comparator::Cmp1 => ISCR_CMP1IRR_MASK,
        };
        // SAFETY: `ISCR` is a write-1-to-clear register within the validated STM block.
        unsafe {
            write_volatile((self.base_addr + regs::ISCR) as *mut u32, mask);
        }
        dsync();
    }

    /// Return `true` if `comparator` currently has a pending interrupt flag in `ICR`.
    #[inline]
    pub fn is_compare_pending(&self, comparator: Comparator) -> bool {
        // SAFETY: `ICR` is a readable status/control register within the validated STM block.
        let icr = unsafe { read_volatile((self.base_addr + regs::ICR) as *const u32) };
        let mask = match comparator {
            Comparator::Cmp0 => ICR_CMP0IR_MASK,
            Comparator::Cmp1 => ICR_CMP1IR_MASK,
        };
        (icr & mask) != 0
    }

    /// Configure and optionally enable a TC3xx Interrupt Router node for this STM.
    ///
    /// # Safety
    /// `src` must reference the valid TC3xx `SRC_STMxSRy` register matching this STM,
    /// and if `enable` is `true`, the corresponding vector slot in `BIV` must be installed.
    #[inline]
    pub unsafe fn route_irq_tc3xx(
        &self,
        src: SrcReg,
        tos: crate::ir::tc3xx::Tos,
        priority: u8,
        enable: bool,
    ) {
        unsafe {
            crate::ir::tc3xx::init(src, tos, priority);
            if enable {
                crate::ir::tc3xx::enable(src);
            }
        }
    }

    /// Configure and optionally enable a TC4xx Interrupt Router node for this STM.
    ///
    /// # Safety
    /// `src` must reference the valid TC4xx `SRC_STMxSRy` register matching this STM,
    /// and if `enable` is `true`, the corresponding vector slot in `BIV` must be installed.
    #[inline]
    pub unsafe fn route_irq_tc4xx(
        &self,
        src: SrcReg,
        tos: crate::ir::tc4xx::Tos,
        priority: u8,
        enable: bool,
    ) {
        unsafe {
            crate::ir::tc4xx::init(src, tos, priority);
            if enable {
                crate::ir::tc4xx::enable(src);
            }
        }
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal::delay::DelayNs for Stm {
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
