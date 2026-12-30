//! `RLIN3` UART, `STBC` module-standby, `CKS_RLINC` clock, and `PORT` pin-mux
//! driver for Renesas RH850/U2B-E (`R01UH1046EJ0150`).
//!
//! Covers:
//! - Even/odd channel base address mapping (`RLIN30 = 0xFFC7_C000`,
//!   `RLIN33 = 0xFF89_B300`, `RLIN323 = 0xFF97_8000`).
//! - Clock selection (`CKS_RLINC` / `CKS_RLINS`) and module standby release
//!   (`MSRKCPROT` / `MSR_RLIN3`).
//! - Port pin multiplexing (`PORT_BASE = 0xFFD9_0000`, `PKCPROT` / `PWE`).
//! - Baud-rate solver (`compute_baud`) and polled `8N1` UART I/O using
//!   `INTC2` `INTRLIN3nUR1` pending flags for RX readiness.

use core::ptr::{read_volatile, write_volatile};

use crate::clock::with_clk_write_enabled;
use crate::intc::EicReg;
use crate::{syncm, syncp};

/// `RLIN30` MMIO base address (P-Bus Group 5, `0xFFC7_C000`).
pub const RLIN30_BASE: usize = 0xFFC7_C000;
/// `RLIN31` MMIO base address (P-Bus Group 11H, `0xFF89_B100`).
pub const RLIN31_BASE: usize = 0xFF89_B100;
/// `RLIN33` MMIO base address (P-Bus Group 11H, `0xFF89_B300`; USB-C UART on `Y-RH850-U2B24E-TB`).
pub const RLIN33_BASE: usize = 0xFF89_B300;
/// `RLIN323` MMIO base address (P-Bus Group 8L, `0xFF97_8000`).
pub const RLIN323_BASE: usize = 0xFF97_8000;

/// `CLK_RLIN3` selector control register (`CKS_RLINC`, `0xFF98_0140`).
pub const CKS_RLINC: usize = 0xFF98_0140;
/// `CLK_RLIN3` selector status register (`CKS_RLINS`, `0xFF98_0148`).
pub const CKS_RLINS: usize = 0xFF98_0148;

/// `CKS_RLINC.RLINSCSID` value selecting `CLKC_HSB`.
pub const RLIN_CLK_HSB: u32 = 1;
/// `CKS_RLINC.RLINSCSID` value selecting `CLK_MOSC` (20 MHz on `Y-RH850-U2B24E-TB`).
pub const RLIN_CLK_MOSC: u32 = 2;
/// `CKS_RLINC.RLINSCSID` value selecting `CLK_MOSC / 4`.
pub const RLIN_CLK_MOSC_DIV4: u32 = 3;
/// `CKS_RLINC.RLINSCSID` value selecting `CLK_MOSC / 8`.
pub const RLIN_CLK_MOSC_DIV8: u32 = 4;

/// Standby controller key-code protection register (`MSRKCPROT`, `0xFF98_1710`).
pub const MSRKCPROT: usize = 0xFF98_1710;
/// Module standby register for `RLIN30..RLIN323` (`MSR_RLIN3`, `0xFF98_1060`).
pub const MSR_RLIN3: usize = 0xFF98_1060;
/// Key-code value enabling writes to `MSR_*` registers (`0xA5A5_A501`).
pub const KEYCODE_ENABLE: u32 = 0xA5A5_A501;
/// Key-code value disabling writes to `MSR_*` registers (`0xA5A5_A500`).
pub const KEYCODE_DISABLE: u32 = 0xA5A5_A500;

/// General port register base address (`PORT_BASE`, `0xFFD9_0000`).
pub const PORT_BASE: usize = 0xFFD9_0000;
/// Port key-code protection register (`PKCPROT`, `PORT_BASE + 0x2F40`).
pub const PORT_PKCPROT: usize = PORT_BASE + 0x2F40;
/// Port write-enable register (`PWE`, `PORT_BASE + 0x2F44`).
pub const PORT_PWE: usize = PORT_BASE + 0x2F44;
/// `PWE.PWEP20` bit position (`11`) enabling writes to port group `P20`.
pub const PWEP20_BIT: u8 = 11;

/// On `Y-RH850-U2B24E-TB-RAA271084`, `RLIN33TX` routes to `P20_0` (verify `alt_fn` in Renesas
/// Appendix `E02-02_List of Port Functions.xlsx` before flashing physical silicon).
pub const Y_RH850_U2B24E_TB_RLIN33_TX_PIN: (u8, u8) = (20, 0);
/// On `Y-RH850-U2B24E-TB-RAA271084`, `RLIN33RX` routes to `P20_3` (verify `alt_fn` in Renesas
/// Appendix `E02-02_List of Port Functions.xlsx` before flashing physical silicon).
pub const Y_RH850_U2B24E_TB_RLIN33_RX_PIN: (u8, u8) = (20, 3);

/// `RLIN3` register byte offsets (`R01UH1046EJ0150` §22.3.4).
pub mod regs {
    /// Wake-up / bit-sampling & prescaler select register (`LWBR`, 8-bit).
    pub const LWBR: usize = 0x01;
    /// Baud-rate prescaler register (`LBRP01`, 16-bit).
    pub const LBRP01: usize = 0x02;
    /// Mode select register (`LMD`, 8-bit; `0x01` = UART mode).
    pub const LMD: usize = 0x08;
    /// Configuration register (`LBFC`, 8-bit; `0x00` = `8N1`, LSB-first).
    pub const LBFC: usize = 0x09;
    /// Error detection enable register (`LEDE`, 8-bit).
    pub const LEDE: usize = 0x0D;
    /// Control register (`LCUC`, 8-bit; bit 0 `OM0`: `0` = reset, `1` = active).
    pub const LCUC: usize = 0x0E;
    /// Mode status register (`LMST`, 8-bit; bit 0 `OMM0`).
    pub const LMST: usize = 0x11;
    /// Status register (`LST`, 8-bit; `URS`=bit 5, `UTS`=bit 4, `ERR`=bit 3, `FTC`=bit 0).
    pub const LST: usize = 0x12;
    /// Error status register (`LEST`, 8-bit).
    pub const LEST: usize = 0x13;
    /// UART operation enable register (`LUOER`, 8-bit; `UROE`=bit 1, `UTOE`=bit 0).
    pub const LUOER: usize = 0x20;
    /// UART option register 1 (`LUOR1`, 8-bit).
    pub const LUOR1: usize = 0x21;
    /// UART transmit data register low byte (`LUTDRL`, 8-bit).
    pub const LUTDRL: usize = 0x24;
    /// UART receive data register low byte (`LURDRL`, 8-bit).
    pub const LURDRL: usize = 0x26;

    /// `LCUC.OM0` / `LMST.OMM0`: exit LIN reset mode (`1`).
    pub const LCUC_OM0: u8 = 1 << 0;
    /// `LMD.LMD[1:0]`: UART mode (`01b`).
    pub const LMD_UART_MODE: u8 = 0x01;
    /// `LST.ERR` (bit 3): error detected in `LEST`.
    pub const LST_ERR: u8 = 1 << 3;
    /// `LST.UTS` (bit 4): transmission in progress.
    pub const LST_UTS: u8 = 1 << 4;
    /// `LUOER.UTOE` (bit 0): transmit enable.
    pub const LUOER_UTOE: u8 = 1 << 0;
    /// `LUOER.UROE` (bit 1): receive enable.
    pub const LUOER_UROE: u8 = 1 << 1;
}

/// Errors returned by [`Rlin3Uart`] and clock/standby setup helpers.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UartError {
    /// Invalid `RLIN3` channel number or clock selector ID.
    InvalidChannel = 1,
    /// Polling loop exceeded `timeout_loops`.
    Timeout = 2,
    /// `RLIN3` reported a framing, parity, or overrun error in `LST.ERR`.
    HardwareError = 3,
}

/// Return the MMIO base address for `RLIN3<channel>` (`channel <= 23`).
///
/// Matches `R01UH1046EJ0150` Table 22.7: even channels `0..=22` live on P-Bus
/// Group 5 starting at `0xFFC7_C000`, odd channels `1..=21` live on P-Bus
/// Group 11H starting at `0xFF89_B100`, and channel `23` lives at `0xFF97_8000`.
#[inline(always)]
pub const fn rlin3_base(channel: u8) -> Option<usize> {
    if channel <= 22 && channel.is_multiple_of(2) {
        Some(RLIN30_BASE + ((channel as usize) / 2) * 0x200)
    } else if channel <= 21 {
        Some(RLIN31_BASE + (((channel as usize) - 1) / 2) * 0x200)
    } else if channel == 23 {
        Some(RLIN323_BASE)
    } else {
        None
    }
}

/// Return the dedicated `INTC2` receive-completion interrupt channel
/// (`INTRLIN3nUR1`) for `RLIN30..RLIN35` (`R01UH1046EJ0150` Table 22.9).
#[inline(always)]
pub const fn rlin3_rx_eic_channel(channel: u8) -> Option<u16> {
    match channel {
        0 => Some(622),
        1 => Some(627),
        2 => Some(632),
        3 => Some(637),
        4 => Some(642),
        5 => Some(646),
        _ => None,
    }
}

/// Select the `CLK_RLIN3` clock source for channels `0..=22` via `CKS_RLINC`
/// and wait for `CKS_RLINS` to reflect `clk_id`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to access `CLKKCPROT1`,
/// `CKS_RLINC`, and `CKS_RLINS`.
pub unsafe fn select_rlin3_clock(clk_id: u32, timeout_loops: u32) -> Result<(), UartError> {
    if clk_id > 4 {
        return Err(UartError::InvalidChannel);
    }
    // SAFETY: Caller guarantees RH850/U2x silicon and supervisor privilege.
    unsafe {
        with_clk_write_enabled(|| {
            let cur = read_volatile(CKS_RLINC as *const u32);
            write_volatile(CKS_RLINC as *mut u32, (cur & !0x7) | clk_id);
        });
    }
    for _ in 0..timeout_loops {
        // SAFETY: Reading status register `CKS_RLINS`.
        let st = unsafe { read_volatile(CKS_RLINS as *const u32) };
        if (st & 0x7) == clk_id {
            return Ok(());
        }
    }
    Err(UartError::Timeout)
}

/// Release module standby for `RLIN3<channel>` (`channel <= 23`) via
/// `MSRKCPROT` and `MSR_RLIN3`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to access `MSRKCPROT`
/// and `MSR_RLIN3`.
pub unsafe fn release_rlin3_standby(channel: u8, timeout_loops: u32) -> Result<(), UartError> {
    if channel > 23 {
        return Err(UartError::InvalidChannel);
    }
    let mask = 1u32 << channel;
    // SAFETY: Caller guarantees RH850/U2x silicon and supervisor privilege.
    unsafe {
        write_volatile(MSRKCPROT as *mut u32, KEYCODE_ENABLE);
        syncm();
        let cur = read_volatile(MSR_RLIN3 as *const u32);
        write_volatile(MSR_RLIN3 as *mut u32, cur & !mask);
        syncm();
    }
    let mut ready = false;
    for _ in 0..timeout_loops {
        // SAFETY: Reading `MSR_RLIN3` standby status bit.
        let cur = unsafe { read_volatile(MSR_RLIN3 as *const u32) };
        if (cur & mask) == 0 {
            ready = true;
            break;
        }
    }
    // SAFETY: Always re-lock `MSRKCPROT` before returning.
    unsafe {
        write_volatile(MSRKCPROT as *mut u32, KEYCODE_DISABLE);
    }
    syncm();
    syncp();
    if ready {
        Ok(())
    } else {
        Err(UartError::Timeout)
    }
}

/// Pin multiplexing descriptor for a general-purpose RH850/U2B-E port pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortPinMux {
    /// Port group index (`n` in `Pn_m`, e.g., `20` for `P20`).
    pub port: u8,
    /// Bit index within the port group (`m` in `Pn_m`, `0..=15`).
    pub pin: u8,
    /// 4-bit alternate-function code mapped onto `(PFCEAE, PFCAE, PFCE, PFC)`.
    pub alt_fn: u8,
    /// `true` for peripheral output (`PM = 0`), `false` for input (`PM = 1, PIBC = 1`).
    pub is_output: bool,
    /// Bit index in `PWE` enabling writes to this port group (e.g., [`PWEP20_BIT`]).
    pub pwe_bit: u8,
}

impl PortPinMux {
    /// Return the base offset `0x40 * port` for the `Pn_*` control registers.
    #[inline(always)]
    pub const fn group_offset(self) -> usize {
        0x40 * (self.port as usize)
    }
}

/// Configure a port pin's alternate function following `R01UH1046EJ0150`
/// Figure 2.12 (unlock `PKCPROT`/`PWE`, configure `PFC*`, `PMC`, `PM`/`PIBC`,
/// and re-lock `PWE`/`PKCPROT`).
///
/// # Safety
/// Requires RH850/U2x silicon, supervisor privilege, and valid `port`/`pin`/`pwe_bit`
/// indices matching the target package pinout.
pub unsafe fn configure_port_pin(mux: PortPinMux) {
    let off = mux.group_offset();
    let pm = (PORT_BASE + 0x0010 + off) as *mut u16;
    let pmc = (PORT_BASE + 0x0014 + off) as *mut u16;
    let pfc = (PORT_BASE + 0x0018 + off) as *mut u16;
    let pfce = (PORT_BASE + 0x001C + off) as *mut u16;
    let pfcae = (PORT_BASE + 0x0028 + off) as *mut u16;
    let pfceae = (PORT_BASE + 0x002C + off) as *mut u16;
    let pibc = (PORT_BASE + 0x4000 + off) as *mut u16;
    let pipc = (PORT_BASE + 0x4008 + off) as *mut u16;
    let bit = 1u16 << (mux.pin & 0x0F);
    let pwe_mask = 1u32 << (mux.pwe_bit & 0x1F);

    let set_bit = |reg: *mut u16, on: bool| {
        // SAFETY: Caller guarantees valid RH850/U2x port MMIO register.
        unsafe {
            let v = read_volatile(reg);
            let nv = if on { v | bit } else { v & !bit };
            write_volatile(reg, nv);
        }
    };

    // SAFETY: Caller guarantees supervisor privilege and valid pin mapping.
    unsafe {
        write_volatile(PORT_PKCPROT as *mut u32, KEYCODE_ENABLE);
        let pwe = read_volatile(PORT_PWE as *const u32);
        write_volatile(PORT_PWE as *mut u32, pwe | pwe_mask);
        syncm();

        set_bit(pibc, false);
        set_bit(pmc, false);
        set_bit(pipc, false);
        set_bit(pfc, (mux.alt_fn & 0x01) != 0);
        set_bit(pfce, (mux.alt_fn & 0x02) != 0);
        set_bit(pfcae, (mux.alt_fn & 0x04) != 0);
        set_bit(pfceae, (mux.alt_fn & 0x08) != 0);
        set_bit(pmc, true);
        if mux.is_output {
            set_bit(pm, false);
        } else {
            set_bit(pm, true);
            set_bit(pibc, true);
        }

        syncm();
        let pwe_cur = read_volatile(PORT_PWE as *const u32);
        write_volatile(PORT_PWE as *mut u32, pwe_cur & !pwe_mask);
        write_volatile(PORT_PKCPROT as *mut u32, KEYCODE_DISABLE);
    }
    syncm();
    syncp();
}

/// Precomputed `RLIN3` UART baud-rate register values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlin3BaudParams {
    /// Value to write to `RLN3nLWBR`.
    pub lwbr: u8,
    /// Value to write to `RLN3nLBRP01`.
    pub lbrp: u16,
    /// Resulting actual baud rate in bits/second.
    pub actual_baud: u32,
    /// Absolute baud-rate error in parts per million (`ppm`).
    pub error_ppm: u32,
}

/// Solve for the lowest-error `(LWBR, LBRP01)` configuration for `clk_hz` and
/// `target_baud` across `nspb = 6..=16` and `lprs = 0..=7`.
///
/// Prefers higher oversampling (`nspb`) on exact error ties.
pub const fn compute_baud(clk_hz: u32, target_baud: u32) -> Option<Rlin3BaudParams> {
    if clk_hz == 0 || target_baud == 0 {
        return None;
    }
    let mut best: Option<Rlin3BaudParams> = None;
    let mut nspb: u32 = 16;
    while nspb >= 6 {
        let lwbr_nspb: u8 = if nspb == 16 { 0 } else { (nspb - 1) as u8 };
        let mut lprs: u32 = 0;
        while lprs <= 7 {
            let pclk = clk_hz >> lprs;
            let denom = (nspb as u64) * (target_baud as u64);
            let div = ((pclk as u64) + denom / 2) / denom;
            if div >= 1 && div <= 65536 {
                let lbrp = (div - 1) as u16;
                let actual_denom = (nspb as u64) * div;
                let actual = ((pclk as u64) + actual_denom / 2) / actual_denom;
                let diff = if actual >= target_baud as u64 {
                    actual - target_baud as u64
                } else {
                    target_baud as u64 - actual
                };
                let ppm = (diff * 1_000_000) / (target_baud as u64);
                let replace = match best {
                    None => true,
                    Some(prev) => (ppm as u32) < prev.error_ppm,
                };
                if replace {
                    best = Some(Rlin3BaudParams {
                        lwbr: (lwbr_nspb << 4) | ((lprs as u8) << 1),
                        lbrp,
                        actual_baud: actual as u32,
                        error_ppm: ppm as u32,
                    });
                }
            }
            lprs += 1;
        }
        nspb -= 1;
    }
    best
}

/// Polled `8N1` UART driver for a Renesas RH850/U2B-E `RLIN3` channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlin3Uart {
    base: usize,
    rx_eic_channel: Option<u16>,
}

impl Rlin3Uart {
    /// Construct a new [`Rlin3Uart`] handle for `base` and optional `INTRLIN3nUR1`
    /// `INTC2` channel `rx_eic_channel`.
    #[inline(always)]
    pub const fn new(base: usize, rx_eic_channel: Option<u16>) -> Self {
        Self {
            base,
            rx_eic_channel,
        }
    }

    /// Construct a new [`Rlin3Uart`] handle for `RLIN3<channel>` (`channel <= 23`).
    #[inline(always)]
    pub const fn for_channel(channel: u8) -> Option<Self> {
        let Some(base) = rlin3_base(channel) else {
            return None;
        };
        Some(Self::new(base, rlin3_rx_eic_channel(channel)))
    }

    /// Return the MMIO base address of this `RLIN3` instance.
    #[inline(always)]
    pub const fn base(self) -> usize {
        self.base
    }

    /// Return the `INTC2` RX pending interrupt channel, if known.
    #[inline(always)]
    pub const fn rx_eic_channel(self) -> Option<u16> {
        self.rx_eic_channel
    }

    #[inline(always)]
    unsafe fn read8(self, offset: usize) -> u8 {
        // SAFETY: Caller guarantees `self.base` is a mapped `RLIN3` MMIO base.
        unsafe { read_volatile((self.base + offset) as *const u8) }
    }

    #[inline(always)]
    unsafe fn write8(self, offset: usize, val: u8) {
        // SAFETY: Caller guarantees `self.base` is a mapped `RLIN3` MMIO base.
        unsafe { write_volatile((self.base + offset) as *mut u8, val) }
    }

    #[inline(always)]
    unsafe fn write16(self, offset: usize, val: u16) {
        // SAFETY: Caller guarantees `self.base` is a mapped `RLIN3` MMIO base.
        unsafe { write_volatile((self.base + offset) as *mut u16, val) }
    }

    /// Initialize this `RLIN3` unit into `8N1` UART mode with `baud`.
    ///
    /// # Safety
    /// Requires `self.base` (and `self.rx_eic_channel`, if set) to reference a
    /// powered, clocked RH850/U2x `RLIN3` instance with supervisor privilege.
    pub unsafe fn init_uart(
        &self,
        baud: Rlin3BaudParams,
        timeout_loops: u32,
    ) -> Result<(), UartError> {
        // SAFETY: Caller guarantees valid mapped `RLIN3` MMIO base.
        unsafe {
            self.write8(regs::LCUC, 0x00);
        }
        let mut reset_ok = false;
        for _ in 0..timeout_loops {
            // SAFETY: Reading `LMST.OMM0`.
            if (unsafe { self.read8(regs::LMST) } & regs::LCUC_OM0) == 0 {
                reset_ok = true;
                break;
            }
        }
        if !reset_ok {
            return Err(UartError::Timeout);
        }

        // SAFETY: Configuring `RLIN3` while in reset mode (`LMST.OMM0 == 0`).
        unsafe {
            self.write8(regs::LWBR, baud.lwbr);
            self.write16(regs::LBRP01, baud.lbrp);
            self.write8(regs::LMD, regs::LMD_UART_MODE);
            self.write8(regs::LBFC, 0x00);
            self.write8(regs::LEDE, 0x00);
            self.write8(regs::LUOR1, 0x00);
            self.write8(regs::LEST, 0x00);
            self.write8(regs::LCUC, regs::LCUC_OM0);
        }
        let mut active_ok = false;
        for _ in 0..timeout_loops {
            // SAFETY: Reading `LMST.OMM0`.
            if (unsafe { self.read8(regs::LMST) } & regs::LCUC_OM0) != 0 {
                active_ok = true;
                break;
            }
        }
        if !active_ok {
            return Err(UartError::Timeout);
        }

        // SAFETY: Enabling TX/RX after leaving reset mode.
        unsafe {
            self.write8(regs::LUOER, regs::LUOER_UTOE | regs::LUOER_UROE);
        }
        if let Some(ch) = self.rx_eic_channel {
            // SAFETY: Clear any stale `INTRLIN3nUR1` pending flag.
            unsafe {
                EicReg::from_channel(ch).clear_request();
            }
        }
        syncm();
        syncp();
        Ok(())
    }

    /// Transmit a single byte, waiting up to `timeout_loops` for `LST.UTS == 0`.
    ///
    /// # Safety
    /// Requires an initialized `RLIN3` instance at `self.base`.
    pub unsafe fn write_byte(&self, byte: u8, timeout_loops: u32) -> Result<(), UartError> {
        let mut ready = false;
        for _ in 0..timeout_loops {
            // SAFETY: Polling `LST.UTS`.
            if (unsafe { self.read8(regs::LST) } & regs::LST_UTS) == 0 {
                ready = true;
                break;
            }
        }
        if !ready {
            return Err(UartError::Timeout);
        }
        // SAFETY: Writing TX byte while `UTS == 0`.
        unsafe {
            self.write8(regs::LUTDRL, byte);
        }
        Ok(())
    }

    /// Transmit all bytes in `bytes`.
    ///
    /// # Safety
    /// Requires an initialized `RLIN3` instance at `self.base`.
    pub unsafe fn write_bytes(&self, bytes: &[u8], timeout_loops: u32) -> Result<(), UartError> {
        for &b in bytes {
            // SAFETY: Caller upholds initialized `RLIN3` precondition.
            unsafe {
                self.write_byte(b, timeout_loops)?;
            }
        }
        Ok(())
    }

    /// Wait until any in-progress transmission completes (`LST.UTS == 0`).
    ///
    /// # Safety
    /// Requires an initialized `RLIN3` instance at `self.base`.
    pub unsafe fn flush(&self, timeout_loops: u32) -> Result<(), UartError> {
        for _ in 0..timeout_loops {
            // SAFETY: Polling `LST.UTS`.
            if (unsafe { self.read8(regs::LST) } & regs::LST_UTS) == 0 {
                return Ok(());
            }
        }
        Err(UartError::Timeout)
    }

    /// Poll for a received byte without blocking.
    ///
    /// Checks `EicReg::from_channel(ch).is_pending()` on `INTRLIN3nUR1`, clears
    /// the pending flag, and reads `LURDRL`. Clears `LEST` if `LST.ERR != 0`.
    ///
    /// # Safety
    /// Requires an initialized `RLIN3` instance at `self.base` with a valid
    /// `rx_eic_channel`.
    pub unsafe fn try_read_byte(&self) -> Option<u8> {
        // SAFETY: Reading status register and clearing any latched RX errors.
        let lst = unsafe { self.read8(regs::LST) };
        if (lst & regs::LST_ERR) != 0 {
            // SAFETY: Clearing error status bits by writing 0.
            unsafe {
                self.write8(regs::LEST, 0x00);
            }
        }
        let ch = self.rx_eic_channel?;
        let eic = EicReg::from_channel(ch);
        // SAFETY: Caller guarantees valid `INTC2` channel for this `RLIN3`.
        if !unsafe { eic.is_pending() } {
            return None;
        }
        // SAFETY: Acknowledge pending flag and read received byte from `LURDRL`.
        unsafe {
            eic.clear_request();
            Some(self.read8(regs::LURDRL))
        }
    }

    /// Block up to `timeout_loops` polling iterations for the next received byte.
    ///
    /// # Safety
    /// Requires an initialized `RLIN3` instance at `self.base` with a valid
    /// `rx_eic_channel`.
    pub unsafe fn read_byte(&self, timeout_loops: u32) -> Result<u8, UartError> {
        for _ in 0..timeout_loops {
            // SAFETY: Caller upholds initialized `RLIN3` precondition.
            if let Some(b) = unsafe { self.try_read_byte() } {
                return Ok(b);
            }
        }
        Err(UartError::Timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rlin3_base_addresses_match_u2b_table_22_7() {
        assert_eq!(rlin3_base(0), Some(0xFFC7_C000));
        assert_eq!(rlin3_base(1), Some(0xFF89_B100));
        assert_eq!(rlin3_base(2), Some(0xFFC7_C200));
        assert_eq!(rlin3_base(3), Some(0xFF89_B300));
        assert_eq!(rlin3_base(22), Some(0xFFC7_D600));
        assert_eq!(rlin3_base(23), Some(0xFF97_8000));
        assert_eq!(rlin3_base(24), None);
    }

    #[test]
    fn rlin3_rx_eic_channels_match_u2b_table_22_9() {
        assert_eq!(rlin3_rx_eic_channel(0), Some(622));
        assert_eq!(rlin3_rx_eic_channel(1), Some(627));
        assert_eq!(rlin3_rx_eic_channel(2), Some(632));
        assert_eq!(rlin3_rx_eic_channel(3), Some(637));
        assert_eq!(rlin3_rx_eic_channel(4), Some(642));
        assert_eq!(rlin3_rx_eic_channel(5), Some(646));
        assert_eq!(rlin3_rx_eic_channel(6), None);
    }

    #[test]
    fn compute_baud_20mhz_and_80mhz_115200() {
        let b20 = compute_baud(20_000_000, 115_200).expect("20 MHz 115200");
        assert!(b20.error_ppm < 5_000, "20 MHz error_ppm={}", b20.error_ppm);

        let b80 = compute_baud(80_000_000, 115_200).expect("80 MHz 115200");
        assert!(b80.error_ppm < 5_000, "80 MHz error_ppm={}", b80.error_ppm);

        assert_eq!(compute_baud(0, 115_200), None);
        assert_eq!(compute_baud(20_000_000, 0), None);
    }

    #[test]
    fn port_pin_mux_group_offset_p20() {
        let tx = PortPinMux {
            port: Y_RH850_U2B24E_TB_RLIN33_TX_PIN.0,
            pin: Y_RH850_U2B24E_TB_RLIN33_TX_PIN.1,
            alt_fn: 1,
            is_output: true,
            pwe_bit: PWEP20_BIT,
        };
        assert_eq!(tx.group_offset(), 0x40 * 20);
        assert_eq!(PORT_BASE + 0x0010 + tx.group_offset(), 0xFFD9_0510);
        assert_eq!(PORT_BASE + 0x4000 + tx.group_offset(), 0xFFD9_4500);
        assert_eq!(PORT_PKCPROT, 0xFFD9_2F40);
        assert_eq!(PORT_PWE, 0xFFD9_2F44);
    }
}
