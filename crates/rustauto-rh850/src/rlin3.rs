//! UART/LIN Interface (`RLIN3`) UART driver for Renesas RH850/U2x.
//!
//! Configures `RLIN3` in UART mode (`LMD = 0x01`) with integer baud-rate
//! calculation (`LWBR` + `LBRP01`), bounded reset/active mode transitions
//! (`LCUC`/`LMST`), bounded TX/RX polling, `core::fmt::Write` support,
//! [`crate::intc`] interrupt routing helpers, and optional `embedded-hal-nb` 1.0
//! serial trait implementations behind the `embedded-hal` Cargo feature.

use core::fmt;
use core::ptr::{read_volatile, write_volatile};

use crate::intc::VectorMode;
use crate::smp::PeId;
use crate::{syncm, syncp};

/// Base address of `RLIN30` on RH850/U2x (`0xFFCE_0000`).
pub const RLIN30_BASE: usize = 0xFFCE_0000;
/// Byte stride between consecutive `RLIN3x` channels (`0x40`).
pub const RLIN3_STRIDE: usize = 0x0040;
/// Maximum `RLIN3` channel index on RH850/U2x (`0..=23`).
pub const MAX_INSTANCE: u8 = 23;

/// Return the MMIO base address of `RLIN3<instance>` (`0..=23`).
///
/// # Panics
/// Panics if `instance > MAX_INSTANCE` (`23`).
#[inline(always)]
pub const fn rlin3_base(instance: u8) -> usize {
    assert!(
        instance <= MAX_INSTANCE,
        "RH850/U2x RLIN3 instance must be in 0..=23"
    );
    RLIN30_BASE + (instance as usize) * RLIN3_STRIDE
}

/// RLIN3 register byte offsets relative to an `RLIN3x` base address.
pub mod regs {
    /// Wake-up Baud Rate Select Register (`RLN3nLWBR`, 8-bit, `+0x01`).
    pub const LWBR: usize = 0x01;
    /// Baud Rate Prescaler 0/1 Register (`RLN3nLBRP01`, 16-bit, `+0x02`).
    pub const LBRP01: usize = 0x02;
    /// Mode Register (`RLN3nLMD`, 8-bit, `+0x08`).
    pub const LMD: usize = 0x08;
    /// UART Configuration Register (`RLN3nLBFC`, 8-bit, `+0x09`).
    pub const LBFC: usize = 0x09;
    /// Space Configuration Register (`RLN3nLSC`, 8-bit, `+0x0A`).
    pub const LSC: usize = 0x0A;
    /// Interrupt Enable Register (`RLN3nLIE`, 8-bit, `+0x0C`).
    pub const LIE: usize = 0x0C;
    /// Error Detection Enable Register (`RLN3nLEDE`, 8-bit, `+0x0D`).
    pub const LEDE: usize = 0x0D;
    /// Control Register (`RLN3nLCUC`, 8-bit, `+0x0E`).
    pub const LCUC: usize = 0x0E;
    /// Transmission Control Register (`RLN3nLTRC`, 8-bit, `+0x10`).
    pub const LTRC: usize = 0x10;
    /// Mode Status Register (`RLN3nLMST`, 8-bit, `+0x11`).
    pub const LMST: usize = 0x11;
    /// Status Register (`RLN3nLST`, 8-bit, `+0x12`).
    pub const LST: usize = 0x12;
    /// Error Status Register (`RLN3nLEST`, 8-bit, `+0x13`).
    pub const LEST: usize = 0x13;
    /// UART Operation Enable Register (`RLN3nLUOER`, 8-bit, `+0x20`).
    pub const LUOER: usize = 0x20;
    /// UART Option Register 1 (`RLN3nLUOR1`, 8-bit, `+0x21`).
    pub const LUOR1: usize = 0x21;
    /// UART Transmission Data Register (`RLN3nLUTDR`, 16-bit, `+0x24`).
    pub const LUTDR: usize = 0x24;
    /// UART Reception Data Register (`RLN3nLURDR`, 16-bit, `+0x26`).
    pub const LURDR: usize = 0x26;
}

/// `LCUC.OM0` / `LMST.OMM0` bit mask (bit 0: `0` = reset mode, `1` = operation mode).
pub const MODE_ACTIVE_MASK: u8 = 1 << 0;
/// `LMD.LMD[1:0]` UART mode encoding (`0x01`).
pub const LMD_UART_MODE: u8 = 0x01;
/// `LEDE` enable mask for bit/overrun/framing/parity error detection (`BERE | OERE | FERE`).
pub const LEDE_UART_ERRORS: u8 = (1 << 0) | (1 << 2) | (1 << 3);

/// `LST.FTC` bit mask (bit 0: transmission complete).
pub const LST_FTC_MASK: u8 = 1 << 0;
/// `LST.ERR` bit mask (bit 3: error flag summary).
pub const LST_ERR_MASK: u8 = 1 << 3;
/// `LST.UTS` bit mask (bit 4: UART transmission status; `1` = busy).
pub const LST_UTS_MASK: u8 = 1 << 4;
/// `LST.URS` bit mask (bit 5: UART reception status; `1` = data ready / active).
pub const LST_URS_MASK: u8 = 1 << 5;

/// `LEST.BER` bit mask (bit 0: bit error).
pub const LEST_BER_MASK: u8 = 1 << 0;
/// `LEST.OER` bit mask (bit 2: overrun error).
pub const LEST_OER_MASK: u8 = 1 << 2;
/// `LEST.FER` bit mask (bit 3: framing error).
pub const LEST_FER_MASK: u8 = 1 << 3;
/// `LEST.PER` bit mask (bit 6: parity error).
pub const LEST_PER_MASK: u8 = 1 << 6;

/// `LUOER.UTOE` bit mask (bit 0: UART TX enable).
pub const LUOER_UTOE_MASK: u8 = 1 << 0;
/// `LUOER.UROE` bit mask (bit 1: UART RX enable).
pub const LUOER_UROE_MASK: u8 = 1 << 1;

/// Default polling budget for RLIN3 mode transitions and TX/RX waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// Error returned by RLIN3 UART initialization or transfer operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rlin3Error {
    /// Base address, clock frequency, or target baud rate was invalid.
    InvalidConfig = 1,
    /// Hardware status bit (`LMST`, `LST.UTS`, or `LST.URS`) did not settle within `timeout_loops`.
    Timeout = 2,
    /// Receive overrun error (`LEST.OER`) detected.
    Overrun = 3,
    /// Framing error (`LEST.FER`) detected.
    Framing = 4,
    /// Parity error (`LEST.PER`) detected.
    Parity = 5,
    /// Bit/noise error (`LEST.BER`) detected.
    Noise = 6,
}

impl Rlin3Error {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// UART parity configuration (`LBFC.UPS[4:3]`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    /// No parity (`UPS = 0b00`).
    None = 0,
    /// Even parity (`UPS = 0b01`).
    Even = 1,
    /// Odd parity (`UPS = 0b11`).
    Odd = 3,
}

/// UART stop-bit configuration (`LBFC.USBLS`, bit 2).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopBits {
    /// 1 stop bit (`USBLS = 0`).
    One = 0,
    /// 2 stop bits (`USBLS = 1`).
    Two = 1,
}

/// Computed RLIN3 UART baud-rate parameters (`LWBR` and `LBRP01`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaudParams {
    /// `LWBR.LPRS` prescaler exponent (`0..=7` -> divides by `1 << lprs`).
    pub lprs: u8,
    /// Samples per bit (`4..=16`; encoded in `LWBR.NSPB` as `0` for 16, or `samples - 1`).
    pub samples_per_bit: u8,
    /// `LBRP01` 16-bit reload divider (`0..=65535` -> divides by `brp + 1`).
    pub brp: u16,
}

impl BaudParams {
    /// Encode the 8-bit `LWBR` register value (`LPRS[3:1]`, `NSPB[7:4]`).
    #[inline(always)]
    pub const fn encode_lwbr(&self) -> u8 {
        let nspb = if self.samples_per_bit == 16 {
            0u8
        } else {
            (self.samples_per_bit.saturating_sub(1)) & 0x0F
        };
        ((self.lprs & 0x07) << 1) | (nspb << 4)
    }

    /// Return the 16-bit `LBRP01` register value.
    #[inline(always)]
    pub const fn encode_lbrp01(&self) -> u16 {
        self.brp
    }

    /// Compute the effective achieved baud rate in bps for `clock_hz`.
    #[inline(always)]
    pub const fn effective_baud(&self, clock_hz: u32) -> u32 {
        let div =
            (1u64 << (self.lprs & 0x07)) * (self.samples_per_bit as u64) * ((self.brp as u64) + 1);
        if div == 0 {
            return 0;
        }
        ((clock_hz as u64) / div) as u32
    }
}

/// Calculate RLIN3 `LWBR` + `LBRP01` baud-rate parameters for `clock_hz` and `baud_rate`.
///
/// Uses exact integer arithmetic (no floating point), preferring 16 samples/bit when feasible.
pub const fn calculate_baud_params(
    clock_hz: u32,
    baud_rate: u32,
) -> Result<BaudParams, Rlin3Error> {
    if clock_hz == 0 || baud_rate == 0 {
        return Err(Rlin3Error::InvalidConfig);
    }
    let samples: u8 = 16;
    let base_div = (baud_rate as u64) * (samples as u64);
    if base_div > (clock_hz as u64) {
        return Err(Rlin3Error::InvalidConfig);
    }

    let mut lprs: u8 = 0;
    while lprs <= 7 {
        let presc = 1u64 << lprs;
        let denom = base_div * presc;
        if denom == 0 {
            return Err(Rlin3Error::InvalidConfig);
        }
        // Rounded integer divider = round(clock_hz / denom)
        let div = ((clock_hz as u64) + (denom / 2)) / denom;
        if div >= 1 && div <= 65_536 {
            return Ok(BaudParams {
                lprs,
                samples_per_bit: samples,
                brp: (div - 1) as u16,
            });
        }
        lprs += 1;
    }
    Err(Rlin3Error::InvalidConfig)
}

/// Configuration for initializing an RH850/U2x `RLIN3` channel in UART mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlin3Config {
    /// MMIO base address of the RLIN3 channel (e.g., [`rlin3_base`]`(0)`).
    pub base_addr: usize,
    /// Active RLIN3 peripheral clock frequency in Hz (`PCLK` / `CLK_RLIN`).
    pub clock_hz: u32,
    /// Target UART baud rate in bps (e.g., `115_200`).
    pub baud_rate: u32,
    /// Parity setting (`None`, `Even`, `Odd`).
    pub parity: Parity,
    /// Stop-bit setting (`One` or `Two`).
    pub stop_bits: StopBits,
    /// Maximum polling iterations for bounded hardware waits.
    pub timeout_loops: u32,
}

impl Rlin3Config {
    /// Create a default 8N1 [`Rlin3Config`] for an explicit base address, clock, and baud rate.
    #[inline(always)]
    pub const fn new_8n1(base_addr: usize, clock_hz: u32, baud_rate: u32) -> Self {
        Self {
            base_addr,
            clock_hz,
            baud_rate,
            parity: Parity::None,
            stop_bits: StopBits::One,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Create a default 8N1 [`Rlin3Config`] for `RLIN3<instance>` (`0..=23`).
    ///
    /// # Panics
    /// Panics if `instance > 23`.
    #[inline(always)]
    pub const fn instance_8n1(instance: u8, clock_hz: u32, baud_rate: u32) -> Self {
        Self::new_8n1(rlin3_base(instance), clock_hz, baud_rate)
    }

    /// Override the bounded polling timeout budget.
    #[inline(always)]
    pub const fn with_timeout_loops(mut self, timeout_loops: u32) -> Self {
        self.timeout_loops = timeout_loops;
        self
    }

    /// Validate configuration parameters and compute [`BaudParams`].
    #[inline]
    pub const fn validate(&self) -> Result<BaudParams, Rlin3Error> {
        if self.base_addr == 0 || !self.base_addr.is_multiple_of(4) {
            return Err(Rlin3Error::InvalidConfig);
        }
        calculate_baud_params(self.clock_hz, self.baud_rate)
    }

    /// Encode the 8-bit `LBFC` register word (8-bit LSB-first UART frame).
    #[inline(always)]
    pub const fn encode_lbfc(&self) -> u8 {
        let stop = (self.stop_bits as u8) << 2;
        let parity = (self.parity as u8) << 3;
        stop | parity
    }
}

/// Typed Renesas RH850/U2x `RLIN3` UART driver handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlin3Uart {
    base_addr: usize,
    timeout_loops: u32,
}

impl Rlin3Uart {
    /// Initialize an `RLIN3` peripheral in UART mode according to `cfg`.
    ///
    /// 1. Transitions into Reset mode (`LCUC = 0`, bounded poll `LMST.OMM0 == 0`).
    /// 2. Programs `LWBR`, `LBRP01`, `LMD` (UART mode), `LBFC`, `LEDE`.
    /// 3. Transitions into Operation mode (`LCUC = 1`, bounded poll `LMST.OMM0 == 1`).
    /// 4. Enables TX and RX in `LUOER`.
    ///
    /// # Safety
    /// `cfg.base_addr` must point to a valid RH850/U2x `RLIN3` MMIO register block
    /// clocked at `cfg.clock_hz`, with TX/RX pins muxed via [`crate::gpio`].
    #[inline]
    pub unsafe fn init(cfg: &Rlin3Config) -> Result<Self, Rlin3Error> {
        let baud = cfg.validate()?;
        let base = cfg.base_addr;

        // 1. Enter Reset mode.
        unsafe {
            write_volatile((base + regs::LCUC) as *mut u8, 0);
        }
        syncm();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile((base + regs::LMST) as *const u8) } & MODE_ACTIVE_MASK) != 0 {
            if remaining == 0 {
                return Err(Rlin3Error::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 2. Configure baud rate, UART mode, frame format, and error detection.
        unsafe {
            write_volatile((base + regs::LWBR) as *mut u8, baud.encode_lwbr());
            write_volatile((base + regs::LBRP01) as *mut u16, baud.encode_lbrp01());
            write_volatile((base + regs::LMD) as *mut u8, LMD_UART_MODE);
            write_volatile((base + regs::LBFC) as *mut u8, cfg.encode_lbfc());
            write_volatile((base + regs::LEDE) as *mut u8, LEDE_UART_ERRORS);
            write_volatile((base + regs::LEST) as *mut u8, 0);
            syncm();

            // 3. Enter Operation mode.
            write_volatile((base + regs::LCUC) as *mut u8, MODE_ACTIVE_MASK);
        }
        syncm();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile((base + regs::LMST) as *const u8) } & MODE_ACTIVE_MASK) == 0 {
            if remaining == 0 {
                return Err(Rlin3Error::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 4. Enable UART TX and RX.
        unsafe {
            write_volatile(
                (base + regs::LUOER) as *mut u8,
                LUOER_UTOE_MASK | LUOER_UROE_MASK,
            );
        }
        syncm();
        syncp();

        Ok(Self {
            base_addr: base,
            timeout_loops: cfg.timeout_loops,
        })
    }

    /// Return the MMIO base address of this RLIN3 instance.
    #[inline(always)]
    pub const fn base_addr(&self) -> usize {
        self.base_addr
    }

    /// Read the 8-bit `LST` status register.
    #[inline(always)]
    pub fn status(&self) -> u8 {
        // SAFETY: `LST` is a readable 8-bit status register in the validated RLIN3 block.
        unsafe { read_volatile((self.base_addr + regs::LST) as *const u8) }
    }

    /// Read the 8-bit `LEST` error status register.
    #[inline(always)]
    pub fn error_status(&self) -> u8 {
        // SAFETY: `LEST` is a readable 8-bit error register in the validated RLIN3 block.
        unsafe { read_volatile((self.base_addr + regs::LEST) as *const u8) }
    }

    /// Clear all latched error flags in `LEST`.
    #[inline(always)]
    pub fn clear_errors(&self) {
        // SAFETY: Writing `0` clears latched error bits in `LEST`.
        unsafe {
            write_volatile((self.base_addr + regs::LEST) as *mut u8, 0);
        }
        syncm();
    }

    /// Check `LEST` for hardware receive errors and clear them if present.
    #[inline]
    fn check_rx_errors(&self) -> Result<(), Rlin3Error> {
        let lest = self.error_status();
        if lest == 0 {
            return Ok(());
        }
        self.clear_errors();
        if (lest & LEST_OER_MASK) != 0 {
            return Err(Rlin3Error::Overrun);
        }
        if (lest & LEST_FER_MASK) != 0 {
            return Err(Rlin3Error::Framing);
        }
        if (lest & LEST_PER_MASK) != 0 {
            return Err(Rlin3Error::Parity);
        }
        if (lest & LEST_BER_MASK) != 0 {
            return Err(Rlin3Error::Noise);
        }
        Ok(())
    }

    /// Transmit a single byte with bounded polling for `LST.UTS == 0`.
    #[inline]
    pub fn write_byte(&mut self, byte: u8) -> Result<(), Rlin3Error> {
        let mut remaining = self.timeout_loops;
        while (self.status() & LST_UTS_MASK) != 0 {
            if remaining == 0 {
                return Err(Rlin3Error::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        // SAFETY: `LUTDR` is the 16-bit UART transmit data register.
        unsafe {
            write_volatile((self.base_addr + regs::LUTDR) as *mut u16, byte as u16);
        }
        syncm();
        Ok(())
    }

    /// Transmit all bytes in `buf` with bounded polling per byte.
    #[inline]
    pub fn write_bytes(&mut self, buf: &[u8]) -> Result<(), Rlin3Error> {
        for &b in buf {
            self.write_byte(b)?;
        }
        Ok(())
    }

    /// Wait with bounded polling until the current transmission finishes (`LST.UTS == 0`).
    #[inline]
    pub fn flush(&mut self) -> Result<(), Rlin3Error> {
        let mut remaining = self.timeout_loops;
        while (self.status() & LST_UTS_MASK) != 0 {
            if remaining == 0 {
                return Err(Rlin3Error::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    /// Receive a single byte with bounded polling for `LST.URS != 0`, reporting hardware errors.
    #[inline]
    pub fn read_byte(&mut self) -> Result<u8, Rlin3Error> {
        let mut remaining = self.timeout_loops;
        loop {
            self.check_rx_errors()?;
            if (self.status() & LST_URS_MASK) != 0 {
                // SAFETY: `LURDR` is the 16-bit UART receive data register.
                let raw = unsafe { read_volatile((self.base_addr + regs::LURDR) as *const u16) };
                return Ok((raw & 0xFF) as u8);
            }
            if remaining == 0 {
                return Err(Rlin3Error::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
    }

    /// Configure and bind an `INTC2` interrupt channel for this RLIN3 UART via [`crate::intc`].
    ///
    /// # Safety
    /// `channel` must be a valid `INTC2` channel (`32..=1023`) for this RLIN3 TX/RX/Status IRQ,
    /// `priority` must be in `0..=15`, and if `unmask` is `true`, the corresponding ISR vector
    /// must be installed.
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

impl fmt::Write for Rlin3Uart {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.write_bytes(s.as_bytes()).map_err(|_| fmt::Error)
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Error for Rlin3Error {
    #[inline]
    fn kind(&self) -> embedded_hal_nb::serial::ErrorKind {
        match self {
            Self::Overrun => embedded_hal_nb::serial::ErrorKind::Overrun,
            Self::Framing => embedded_hal_nb::serial::ErrorKind::FrameFormat,
            Self::Parity => embedded_hal_nb::serial::ErrorKind::Parity,
            Self::Noise => embedded_hal_nb::serial::ErrorKind::Noise,
            Self::InvalidConfig | Self::Timeout => embedded_hal_nb::serial::ErrorKind::Other,
        }
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::ErrorType for Rlin3Uart {
    type Error = Rlin3Error;
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Write<u8> for Rlin3Uart {
    #[inline]
    fn write(&mut self, word: u8) -> embedded_hal_nb::nb::Result<(), Self::Error> {
        if (self.status() & LST_UTS_MASK) != 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        // SAFETY: `LUTDR` is the 16-bit UART transmit data register.
        unsafe {
            write_volatile((self.base_addr + regs::LUTDR) as *mut u16, word as u16);
        }
        syncm();
        Ok(())
    }

    #[inline]
    fn flush(&mut self) -> embedded_hal_nb::nb::Result<(), Self::Error> {
        if (self.status() & LST_UTS_MASK) != 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        Ok(())
    }
}

#[cfg(feature = "embedded-hal")]
impl embedded_hal_nb::serial::Read<u8> for Rlin3Uart {
    #[inline]
    fn read(&mut self) -> embedded_hal_nb::nb::Result<u8, Self::Error> {
        if let Err(err) = self.check_rx_errors() {
            return Err(embedded_hal_nb::nb::Error::Other(err));
        }
        if (self.status() & LST_URS_MASK) == 0 {
            return Err(embedded_hal_nb::nb::Error::WouldBlock);
        }
        // SAFETY: `LURDR` is the 16-bit UART receive data register.
        let raw = unsafe { read_volatile((self.base_addr + regs::LURDR) as *const u16) };
        Ok((raw & 0xFF) as u8)
    }
}
