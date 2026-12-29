//! Asynchronous/Synchronous Interface (`ASCLIN`) UART driver for Infineon AURIX
//! TC3xx (`TC1.6.2`) and TC4xx (`TC1.8`).
//!
//! Configures `ASCLIN` in ASC (UART) mode with integer fractional baud-rate
//! calculation (`BITCON` + `BRG`), TX/RX FIFO control, bounded polling timeouts,
//! `core::fmt::Write` support, [`crate::ir::SrcReg`] interrupt routing helpers,
//! and optional `embedded-hal-nb` 1.0 serial trait implementations behind the
//! `embedded-hal` Cargo feature.

use core::fmt;
use core::ptr::{read_volatile, write_volatile};

use crate::ir::SrcReg;
use crate::{dsync, isync};

/// AURIX TC3xx `ASCLIN0..ASCLIN11` MMIO base addresses and interrupt router nodes.
pub mod tc3xx {
    use crate::ir::SrcReg;

    /// Base address of `ASCLIN0` (`0xF000_0600`).
    pub const ASCLIN0_BASE: usize = 0xF000_0600;
    /// Byte stride between consecutive TC3xx `ASCLINx` instances (`0x100`).
    pub const ASCLIN_STRIDE: usize = 0x0100;
    /// Maximum ASCLIN instance index on TC39x (`0..=11`).
    pub const MAX_INSTANCE: u8 = 11;

    /// Base address of `SRC_ASCLIN0TX` in the TC3xx Interrupt Router (`0xF003_8080`).
    pub const SRC_ASCLIN0_TX: usize = 0xF003_8080;
    /// Byte stride between consecutive ASCLIN SRC groups (`0x0C`: `TX`, `RX`, `EX`).
    pub const SRC_ASCLIN_STRIDE: usize = 0x0C;

    /// Return the MMIO base address of TC3xx `ASCLIN<instance>` (`0..=11`).
    ///
    /// # Panics
    /// Panics if `instance > MAX_INSTANCE` (`11`).
    #[inline(always)]
    pub const fn asclin_base(instance: u8) -> usize {
        assert!(
            instance <= MAX_INSTANCE,
            "TC3xx ASCLIN instance must be in 0..=11"
        );
        ASCLIN0_BASE + (instance as usize) * ASCLIN_STRIDE
    }

    /// Return the [`SrcReg`] handles `(tx, rx, ex)` for TC3xx `ASCLIN<instance>`.
    ///
    /// # Panics
    /// Panics if `instance > 11`.
    #[inline(always)]
    pub const fn asclin_srcs(instance: u8) -> (SrcReg, SrcReg, SrcReg) {
        assert!(
            instance <= MAX_INSTANCE,
            "TC3xx ASCLIN instance must be in 0..=11"
        );
        let base = SRC_ASCLIN0_TX + (instance as usize) * SRC_ASCLIN_STRIDE;
        (
            SrcReg::new(base),
            SrcReg::new(base + 4),
            SrcReg::new(base + 8),
        )
    }
}

/// AURIX TC4xx `ASCLIN0..ASCLIN27` MMIO base addresses and interrupt router nodes.
pub mod tc4xx {
    use crate::ir::SrcReg;

    /// Base address of `ASCLIN0` (`0xF000_0600`).
    pub const ASCLIN0_BASE: usize = 0xF000_0600;
    /// Byte stride between consecutive TC4xx `ASCLINx` instances (`0x400`).
    pub const ASCLIN_STRIDE: usize = 0x0400;
    /// Maximum ASCLIN instance index on TC49x/TC4Dx (`0..=27`).
    pub const MAX_INSTANCE: u8 = 27;

    /// Base address of `SRC_ASCLIN0TX` in the TC4xx Interrupt Router (`0xF443_2080`).
    pub const SRC_ASCLIN0_TX: usize = 0xF443_2080;
    /// Byte stride between consecutive ASCLIN SRC groups (`0x0C`: `TX`, `RX`, `EX`).
    pub const SRC_ASCLIN_STRIDE: usize = 0x0C;

    /// Return the MMIO base address of TC4xx `ASCLIN<instance>` (`0..=27`).
    ///
    /// # Panics
    /// Panics if `instance > MAX_INSTANCE` (`27`).
    #[inline(always)]
    pub const fn asclin_base(instance: u8) -> usize {
        assert!(
            instance <= MAX_INSTANCE,
            "TC4xx ASCLIN instance must be in 0..=27"
        );
        ASCLIN0_BASE + (instance as usize) * ASCLIN_STRIDE
    }

    /// Return the [`SrcReg`] handles `(tx, rx, ex)` for TC4xx `ASCLIN<instance>`.
    ///
    /// # Panics
    /// Panics if `instance > 27`.
    #[inline(always)]
    pub const fn asclin_srcs(instance: u8) -> (SrcReg, SrcReg, SrcReg) {
        assert!(
            instance <= MAX_INSTANCE,
            "TC4xx ASCLIN instance must be in 0..=27"
        );
        let base = SRC_ASCLIN0_TX + (instance as usize) * SRC_ASCLIN_STRIDE;
        (
            SrcReg::new(base),
            SrcReg::new(base + 4),
            SrcReg::new(base + 8),
        )
    }
}

/// ASCLIN register byte offsets relative to an `ASCLINx` base address.
pub mod regs {
    /// Clock Control Register (`CLC`, `+0x00`).
    pub const CLC: usize = 0x00;
    /// Input and Output Control Register (`IOCR`, `+0x04`).
    pub const IOCR: usize = 0x04;
    /// Module Identification Register (`ID`, `+0x08`).
    pub const ID: usize = 0x08;
    /// TX FIFO Configuration Register (`TXFIFOCON`, `+0x0C`).
    pub const TXFIFOCON: usize = 0x0C;
    /// RX FIFO Configuration Register (`RXFIFOCON`, `+0x10`).
    pub const RXFIFOCON: usize = 0x10;
    /// Bit Configuration Register (`BITCON`, `+0x14`).
    pub const BITCON: usize = 0x14;
    /// Frame Control Register (`FRAMECON`, `+0x18`).
    pub const FRAMECON: usize = 0x18;
    /// Data Configuration Register (`DATCON`, `+0x1C`).
    pub const DATCON: usize = 0x1C;
    /// Baud Rate Generation Register (`BRG`, `+0x20`).
    pub const BRG: usize = 0x20;
    /// Flags Register (`FLAGS`, `+0x34`).
    pub const FLAGS: usize = 0x34;
    /// Flags Set Register (`FLAGSSET`, `+0x38`).
    pub const FLAGSSET: usize = 0x38;
    /// Flags Clear Register (`FLAGSCLEAR`, `+0x3C`).
    pub const FLAGSCLEAR: usize = 0x3C;
    /// Flags Enable Register (`FLAGSENABLE`, `+0x40`).
    pub const FLAGSENABLE: usize = 0x40;
    /// Transmit Data Register (`TXDATA`, `+0x44`).
    pub const TXDATA: usize = 0x44;
    /// Receive Data Register (`RXDATA`, `+0x48`).
    pub const RXDATA: usize = 0x48;
    /// Clock Selection Register (`CSR`, `+0x4C`).
    pub const CSR: usize = 0x4C;
}

/// `CLC.DISR` bit mask (bit 0).
pub const CLC_DISR_MASK: u32 = 1 << 0;
/// `CLC.DISS` bit mask (bit 1: `0` = enabled).
pub const CLC_DISS_MASK: u32 = 1 << 1;

/// `IOCR.LB` bit mask (bit 29: internal loopback mode).
pub const IOCR_LB_MASK: u32 = 1 << 29;

/// `TXFIFOCON.FLUSH` bit mask (bit 0).
pub const TXFIFOCON_FLUSH_MASK: u32 = 1 << 0;
/// `TXFIFOCON.ENO` bit mask (bit 1: TX outlet enable).
pub const TXFIFOCON_ENO_MASK: u32 = 1 << 1;
/// `TXFIFOCON.INW` 1-byte inlet width encoding (`1 << 6`).
pub const TXFIFOCON_INW_1BYTE: u32 = 1 << 6;

/// `RXFIFOCON.FLUSH` bit mask (bit 0).
pub const RXFIFOCON_FLUSH_MASK: u32 = 1 << 0;
/// `RXFIFOCON.ENI` bit mask (bit 1: RX inlet enable).
pub const RXFIFOCON_ENI_MASK: u32 = 1 << 1;
/// `RXFIFOCON.OUTW` 1-byte outlet width encoding (`1 << 6`).
pub const RXFIFOCON_OUTW_1BYTE: u32 = 1 << 6;

/// `FLAGS.PE` bit mask (bit 16: parity error).
pub const FLAGS_PE_MASK: u32 = 1 << 16;
/// `FLAGS.FE` bit mask (bit 18: framing error).
pub const FLAGS_FE_MASK: u32 = 1 << 18;
/// `FLAGS.RFO` bit mask (bit 26: RX FIFO overflow).
pub const FLAGS_RFO_MASK: u32 = 1 << 26;
/// `FLAGS.RFL` bit mask (bit 28: RX FIFO fill level / data available).
pub const FLAGS_RFL_MASK: u32 = 1 << 28;
/// `FLAGS.TFL` bit mask (bit 31: TX FIFO fill level / ready for byte).
pub const FLAGS_TFL_MASK: u32 = 1 << 31;
/// `FLAGS.TC` bit mask (bit 1: transmission completed).
pub const FLAGS_TC_MASK: u32 = 1 << 1;

/// `CSR.CON` bit mask (bit 31: clock active status).
pub const CSR_CON_MASK: u32 = 1 << 31;

/// Default polling budget for ASCLIN clock/TX/RX waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// Error returned by ASCLIN UART initialization or transfer operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsclinError {
    /// Base address, clock frequency, baud rate, or pin-mux selector was invalid.
    InvalidConfig = 1,
    /// Hardware status bit did not reach the expected state within `timeout_loops`.
    Timeout = 2,
    /// Receive FIFO overflow (`FLAGS.RFO`) detected.
    Overrun = 3,
    /// Framing error (`FLAGS.FE`) detected on received byte.
    Framing = 4,
    /// Parity error (`FLAGS.PE`) detected on received byte.
    Parity = 5,
}

impl AsclinError {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// UART parity configuration.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    /// No parity bit (`PEN = 0`).
    None = 0,
    /// Even parity (`PEN = 1, ODD = 0`).
    Even = 1,
    /// Odd parity (`PEN = 1, ODD = 1`).
    Odd = 2,
}

/// UART stop-bit configuration (`FRAMECON.STOP`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopBits {
    /// 1 stop bit (`STOP = 1`).
    One = 1,
    /// 2 stop bits (`STOP = 2`).
    Two = 2,
}

/// ASCLIN clock source selection (`CSR.CLKSEL`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSource {
    /// No clock (`0`).
    NoClock = 0,
    /// `f_ASCLINF` fast peripheral clock (`2`).
    Fast = 2,
    /// `f_ASCLINS` slow peripheral clock (`4`).
    Slow = 4,
}

/// Computed ASCLIN fractional baud-rate parameters (`BITCON` and `BRG`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaudParams {
    /// `BITCON.PRESCALER` (`0..=4095`, divides by `prescaler + 1`).
    pub prescaler: u16,
    /// `BITCON.OVERSAMPLING` (`3..=15`, samples per bit = `oversampling + 1`).
    pub oversampling: u8,
    /// `BRG.NUMERATOR` (`1..=4095`).
    pub numerator: u16,
    /// `BRG.DENOMINATOR` (`1..=4095`, `>= numerator`).
    pub denominator: u16,
}

impl BaudParams {
    /// Encode the `BITCON` register word (`PRESCALER[11:0]`, `OVERSAMPLING[19:16]`,
    /// `SAMPLEPOINT[27:24]`, 3-sample median voting `SM = 1` at bit 31).
    #[inline(always)]
    pub const fn encode_bitcon(&self) -> u32 {
        let sample_point = (self.oversampling / 2) + 1;
        ((self.prescaler as u32) & 0x0FFF)
            | (((self.oversampling as u32) & 0x0F) << 16)
            | (((sample_point as u32) & 0x0F) << 24)
            | (1u32 << 31)
    }

    /// Encode the `BRG` register word (`DENOMINATOR[11:0]`, `NUMERATOR[27:16]`).
    #[inline(always)]
    pub const fn encode_brg(&self) -> u32 {
        ((self.denominator as u32) & 0x0FFF) | (((self.numerator as u32) & 0x0FFF) << 16)
    }

    /// Compute the effective achieved baud rate in bps for `clock_hz`.
    #[inline(always)]
    pub const fn effective_baud(&self, clock_hz: u32) -> u32 {
        let div = ((self.prescaler as u64) + 1)
            * ((self.oversampling as u64) + 1)
            * (self.denominator as u64);
        if div == 0 {
            return 0;
        }
        (((clock_hz as u64) * (self.numerator as u64)) / div) as u32
    }
}

/// Calculate ASCLIN `BITCON` + `BRG` fractional divider parameters for `clock_hz` and `baud_rate`.
///
/// Uses exact integer arithmetic (no floating point) with 16x oversampling (`OVERSAMPLING = 15`).
pub const fn calculate_baud_params(
    clock_hz: u32,
    baud_rate: u32,
) -> Result<BaudParams, AsclinError> {
    if clock_hz == 0 || baud_rate == 0 {
        return Err(AsclinError::InvalidConfig);
    }
    let oversampling: u8 = 15; // 16x oversampling
    let os_factor: u64 = (oversampling as u64) + 1;
    let target_sample_clk: u64 = (baud_rate as u64) * os_factor;
    if target_sample_clk > (clock_hz as u64) {
        return Err(AsclinError::InvalidConfig);
    }

    // Choose the smallest prescaler such that clock_hz / (prescaler + 1) fits well with
    // denominator = 1000..4095 and numerator <= denominator.
    let min_presc = (clock_hz as u64) / (target_sample_clk * 4095);
    let prescaler_u64 = if min_presc > 0 { min_presc } else { 0 };
    if prescaler_u64 > 4095 {
        return Err(AsclinError::InvalidConfig);
    }

    // Use denominator = 4095 (highest fractional resolution) or scale down if numerator == 0.
    let denom: u64 = 4095;
    let presc_div = prescaler_u64 + 1;
    let scaled_clk = (clock_hz as u64) / presc_div;
    if scaled_clk == 0 {
        return Err(AsclinError::InvalidConfig);
    }
    // numerator = round(target_sample_clk * denom / scaled_clk)
    let mut num = (target_sample_clk * denom + (scaled_clk / 2)) / scaled_clk;
    let mut final_presc = prescaler_u64;
    if num == 0 {
        // Increase prescaler so numerator >= 1.
        let needed_div = (clock_hz as u64) / target_sample_clk;
        if needed_div == 0 || needed_div > 4096 {
            return Err(AsclinError::InvalidConfig);
        }
        final_presc = needed_div - 1;
        let scaled2 = (clock_hz as u64) / (final_presc + 1);
        num = (target_sample_clk * denom + (scaled2 / 2)) / scaled2;
    }
    if num == 0 {
        num = 1;
    }
    if num > denom {
        num = denom;
    }

    Ok(BaudParams {
        prescaler: final_presc as u16,
        oversampling,
        numerator: num as u16,
        denominator: denom as u16,
    })
}

/// Configuration for initializing an AURIX `ASCLIN` module in UART (ASC) mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsclinConfig {
    /// MMIO base address of the ASCLIN module.
    pub base_addr: usize,
    /// Active ASCLIN input clock frequency in Hz (`f_ASCLINF` or `f_ASCLINS`).
    pub clock_hz: u32,
    /// Target UART baud rate in bps (e.g., `115_200`).
    pub baud_rate: u32,
    /// Clock source selected in `CSR.CLKSEL`.
    pub clock_source: ClockSource,
    /// Parity setting (`None`, `Even`, `Odd`).
    pub parity: Parity,
    /// Stop-bit setting (`One` or `Two`).
    pub stop_bits: StopBits,
    /// Alternate RX input multiplexer (`IOCR.ALTI`, `0..=7`).
    pub rx_alt_input: u8,
    /// Enable internal TX->RX loopback (`IOCR.LB`).
    pub loopback: bool,
    /// Maximum polling iterations for bounded hardware waits.
    pub timeout_loops: u32,
}

impl AsclinConfig {
    /// Create a default 8N1 [`AsclinConfig`] for an explicit base address, clock, and baud rate.
    #[inline(always)]
    pub const fn new_8n1(base_addr: usize, clock_hz: u32, baud_rate: u32) -> Self {
        Self {
            base_addr,
            clock_hz,
            baud_rate,
            clock_source: ClockSource::Fast,
            parity: Parity::None,
            stop_bits: StopBits::One,
            rx_alt_input: 0,
            loopback: false,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Create a default 8N1 [`AsclinConfig`] for TC3xx `ASCLIN<instance>`.
    ///
    /// # Panics
    /// Panics if `instance > 11`.
    #[inline(always)]
    pub const fn tc3xx_8n1(instance: u8, clock_hz: u32, baud_rate: u32) -> Self {
        Self::new_8n1(tc3xx::asclin_base(instance), clock_hz, baud_rate)
    }

    /// Create a default 8N1 [`AsclinConfig`] for TC4xx `ASCLIN<instance>`.
    ///
    /// # Panics
    /// Panics if `instance > 27`.
    #[inline(always)]
    pub const fn tc4xx_8n1(instance: u8, clock_hz: u32, baud_rate: u32) -> Self {
        Self::new_8n1(tc4xx::asclin_base(instance), clock_hz, baud_rate)
    }

    /// Set the RX alternate input multiplexer (`IOCR.ALTI`, `0..=7`).
    #[inline(always)]
    pub const fn with_rx_alt_input(mut self, alti: u8) -> Self {
        self.rx_alt_input = alti;
        self
    }

    /// Enable or disable internal loopback mode (`IOCR.LB`).
    #[inline(always)]
    pub const fn with_loopback(mut self, loopback: bool) -> Self {
        self.loopback = loopback;
        self
    }

    /// Override the bounded polling timeout budget.
    #[inline(always)]
    pub const fn with_timeout_loops(mut self, timeout_loops: u32) -> Self {
        self.timeout_loops = timeout_loops;
        self
    }

    /// Validate all configuration fields and compute [`BaudParams`].
    #[inline]
    pub const fn validate(&self) -> Result<BaudParams, AsclinError> {
        if self.base_addr == 0
            || !self.base_addr.is_multiple_of(4)
            || self.rx_alt_input > 7
            || matches!(self.clock_source, ClockSource::NoClock)
        {
            return Err(AsclinError::InvalidConfig);
        }
        calculate_baud_params(self.clock_hz, self.baud_rate)
    }

    /// Encode the `FRAMECON` register word for ASC (UART) mode (`MODE = 1`).
    #[inline(always)]
    pub const fn encode_framecon_asc(&self) -> u32 {
        let stop = (self.stop_bits as u32) << 9;
        let mode_asc = 1u32 << 16;
        let parity_bits = match self.parity {
            Parity::None => 0,
            Parity::Even => 1u32 << 30,
            Parity::Odd => (1u32 << 30) | (1u32 << 31),
        };
        stop | mode_asc | parity_bits
    }

    /// Encode the `IOCR` register word (`ALTI[2:0]` and `LB` bit 29).
    #[inline(always)]
    pub const fn encode_iocr(&self) -> u32 {
        let mut val = (self.rx_alt_input as u32) & 0x7;
        if self.loopback {
            val |= IOCR_LB_MASK;
        }
        val
    }
}

/// Typed AURIX `ASCLIN` UART driver handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AsclinUart {
    base_addr: usize,
    timeout_loops: u32,
}

impl AsclinUart {
    /// Initialize an `ASCLIN` peripheral in ASC (UART) mode according to `cfg`.
    ///
    /// Sequence follows Infineon iLLD `IfxAsclin_Asc_initModule`:
    /// 1. Enable module clock (`CLC.DISR = 0`, wait for `CLC.DISS == 0`).
    /// 2. Switch to Init mode (`FRAMECON.MODE = 0`) and disable `CSR.CLKSEL`.
    /// 3. Configure `IOCR`, `BITCON`, `BRG`, `DATCON` (8-bit), `TXFIFOCON`, `RXFIFOCON`.
    /// 4. Enter ASC mode (`FRAMECON.MODE = 1`), clear flags, and enable `CSR.CLKSEL`.
    ///
    /// # Safety
    /// `cfg.base_addr` must point to a valid AURIX `ASCLIN` MMIO register block, TX/RX
    /// GPIO pins must be muxed appropriately, and on TC3xx/TC4xx writing `CLC` requires
    /// CPU `ENDINIT` (TC3xx) or module `PROT` (TC4xx) unlocked around initialization.
    #[inline]
    pub unsafe fn init(cfg: &AsclinConfig) -> Result<Self, AsclinError> {
        let baud = cfg.validate()?;
        let base = cfg.base_addr;

        // 1. Enable module clock.
        let clc = (base + regs::CLC) as *mut u32;
        unsafe {
            let cur = read_volatile(clc);
            write_volatile(clc, cur & !CLC_DISR_MASK);
        }
        dsync();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(clc as *const u32) } & CLC_DISS_MASK) != 0 {
            if remaining == 0 {
                return Err(AsclinError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 2. Disable clock source and enter Init mode before changing bit timing.
        unsafe {
            write_volatile((base + regs::CSR) as *mut u32, 0);
            write_volatile((base + regs::FRAMECON) as *mut u32, 0);
            dsync();

            // 3. Configure pin mux, loopback, bit timing, 8-bit data, and FIFOs.
            write_volatile((base + regs::IOCR) as *mut u32, cfg.encode_iocr());
            write_volatile((base + regs::BITCON) as *mut u32, baud.encode_bitcon());
            write_volatile((base + regs::BRG) as *mut u32, baud.encode_brg());
            write_volatile((base + regs::DATCON) as *mut u32, 7); // 8-bit word (DATLEN = 7)
            write_volatile(
                (base + regs::TXFIFOCON) as *mut u32,
                TXFIFOCON_FLUSH_MASK | TXFIFOCON_ENO_MASK | TXFIFOCON_INW_1BYTE,
            );
            write_volatile(
                (base + regs::RXFIFOCON) as *mut u32,
                RXFIFOCON_FLUSH_MASK | RXFIFOCON_ENI_MASK | RXFIFOCON_OUTW_1BYTE,
            );

            // 4. Switch to ASC mode, clear stale flags, and enable peripheral clock.
            write_volatile(
                (base + regs::FRAMECON) as *mut u32,
                cfg.encode_framecon_asc(),
            );
            write_volatile((base + regs::FLAGSCLEAR) as *mut u32, 0xFFFF_FFFF);
            write_volatile((base + regs::CSR) as *mut u32, cfg.clock_source as u32);
        }
        dsync();

        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile((base + regs::CSR) as *const u32) } & CSR_CON_MASK) == 0 {
            if remaining == 0 {
                return Err(AsclinError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        isync();

        Ok(Self {
            base_addr: base,
            timeout_loops: cfg.timeout_loops,
        })
    }

    /// Return the MMIO base address of this ASCLIN instance.
    #[inline(always)]
    pub const fn base_addr(&self) -> usize {
        self.base_addr
    }

    /// Read the raw `FLAGS` status register.
    #[inline(always)]
    pub fn read_flags(&self) -> u32 {
        // SAFETY: `self.base_addr` was validated during `init`.
        unsafe { read_volatile((self.base_addr + regs::FLAGS) as *const u32) }
    }

    /// Clear specific status flags via `FLAGSCLEAR`.
    #[inline(always)]
    pub fn clear_flags(&self, mask: u32) {
        // SAFETY: `FLAGSCLEAR` is a write-1-to-clear register in the validated ASCLIN block.
        unsafe {
            write_volatile((self.base_addr + regs::FLAGSCLEAR) as *mut u32, mask);
        }
        dsync();
    }

    /// Enable specific interrupt flag sources in `FLAGSENABLE`.
    #[inline(always)]
    pub fn set_flags_enable(&self, mask: u32) {
        // SAFETY: `FLAGSENABLE` is a read/write interrupt mask register in the validated ASCLIN block.
        unsafe {
            write_volatile((self.base_addr + regs::FLAGSENABLE) as *mut u32, mask);
        }
        dsync();
    }

    /// Transmit a single byte with bounded polling for TX FIFO readiness.
    #[inline]
    pub fn write_byte(&mut self, byte: u8) -> Result<(), AsclinError> {
        let mut remaining = self.timeout_loops;
        while (self.read_flags() & FLAGS_TFL_MASK) == 0 {
            if remaining == 0 {
                return Err(AsclinError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        self.clear_flags(FLAGS_TFL_MASK | FLAGS_TC_MASK);
        // SAFETY: `TXDATA` is the 32-bit transmit FIFO data register.
        unsafe {
            write_volatile((self.base_addr + regs::TXDATA) as *mut u32, byte as u32);
        }
        dsync();
        Ok(())
    }

    /// Transmit all bytes in `buf` with bounded polling per byte.
    #[inline]
    pub fn write_bytes(&mut self, buf: &[u8]) -> Result<(), AsclinError> {
        for &b in buf {
            self.write_byte(b)?;
        }
        Ok(())
    }

    /// Wait with bounded polling until the last transmission has completed (`FLAGS.TC == 1`).
    #[inline]
    pub fn flush(&mut self) -> Result<(), AsclinError> {
        let mut remaining = self.timeout_loops;
        while (self.read_flags() & FLAGS_TC_MASK) == 0 {
            if remaining == 0 {
                return Err(AsclinError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    /// Receive a single byte with bounded polling for RX FIFO data, checking framing/parity/overrun errors.
    #[inline]
    pub fn read_byte(&mut self) -> Result<u8, AsclinError> {
        let mut remaining = self.timeout_loops;
        loop {
            let flags = self.read_flags();
            if (flags & FLAGS_RFO_MASK) != 0 {
                self.clear_flags(FLAGS_RFO_MASK);
                return Err(AsclinError::Overrun);
            }
            if (flags & FLAGS_FE_MASK) != 0 {
                self.clear_flags(FLAGS_FE_MASK);
                return Err(AsclinError::Framing);
            }
            if (flags & FLAGS_PE_MASK) != 0 {
                self.clear_flags(FLAGS_PE_MASK);
                return Err(AsclinError::Parity);
            }
            if (flags & FLAGS_RFL_MASK) != 0 {
                self.clear_flags(FLAGS_RFL_MASK);
                // SAFETY: `RXDATA` is the 32-bit receive FIFO data register.
                let raw = unsafe { read_volatile((self.base_addr + regs::RXDATA) as *const u32) };
                return Ok((raw & 0xFF) as u8);
            }
            if remaining == 0 {
                return Err(AsclinError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    /// Configure a TC3xx Interrupt Router node (`TX`, `RX`, or `EX`) for this ASCLIN instance.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC_ASCLINx*` register, and if `enable` is `true`,
    /// the corresponding ISR vector must be installed in `BIV`.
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

    /// Configure a TC4xx Interrupt Router node (`TX`, `RX`, or `EX`) for this ASCLIN instance.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC_ASCLINx*` register, and if `enable` is `true`,
    /// the corresponding ISR vector must be installed in `BIV`.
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

impl fmt::Write for AsclinUart {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.write_bytes(s.as_bytes()).map_err(|_| fmt::Error)
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Error for AsclinError {
    #[inline]
    fn kind(&self) -> embedded_hal_nb::serial::ErrorKind {
        match self {
            Self::Overrun => embedded_hal_nb::serial::ErrorKind::Overrun,
            Self::Framing => embedded_hal_nb::serial::ErrorKind::FrameFormat,
            Self::Parity => embedded_hal_nb::serial::ErrorKind::Parity,
            Self::InvalidConfig | Self::Timeout => embedded_hal_nb::serial::ErrorKind::Other,
        }
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::ErrorType for AsclinUart {
    type Error = AsclinError;
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Write<u8> for AsclinUart {
    #[inline]
    fn write(&mut self, word: u8) -> embedded_hal_nb::nb::Result<(), Self::Error> {
        if (self.read_flags() & FLAGS_TFL_MASK) == 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        self.clear_flags(FLAGS_TFL_MASK | FLAGS_TC_MASK);
        // SAFETY: `TXDATA` is the 32-bit transmit FIFO data register.
        unsafe {
            write_volatile((self.base_addr + regs::TXDATA) as *mut u32, word as u32);
        }
        dsync();
        Ok(())
    }

    #[inline]
    fn flush(&mut self) -> embedded_hal_nb::nb::Result<(), Self::Error> {
        if (self.read_flags() & FLAGS_TC_MASK) == 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        Ok(())
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Read<u8> for AsclinUart {
    #[inline]
    fn read(&mut self) -> embedded_hal_nb::nb::Result<u8, Self::Error> {
        let flags = self.read_flags();
        if (flags & FLAGS_RFO_MASK) != 0 {
            self.clear_flags(FLAGS_RFO_MASK);
            return Err(embedded_hal_nb::nb::Error::Other(AsclinError::Overrun));
        }
        if (flags & FLAGS_FE_MASK) != 0 {
            self.clear_flags(FLAGS_FE_MASK);
            return Err(embedded_hal_nb::nb::Error::Other(AsclinError::Framing));
        }
        if (flags & FLAGS_PE_MASK) != 0 {
            self.clear_flags(FLAGS_PE_MASK);
            return Err(embedded_hal_nb::nb::Error::Other(AsclinError::Parity));
        }
        if (flags & FLAGS_RFL_MASK) == 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        self.clear_flags(FLAGS_RFL_MASK);
        // SAFETY: `RXDATA` is the 32-bit receive FIFO data register.
        let raw = unsafe { read_volatile((self.base_addr + regs::RXDATA) as *const u32) };
        Ok((raw & 0xFF) as u8)
    }
}
