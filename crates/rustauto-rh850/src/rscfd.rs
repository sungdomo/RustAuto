//! Renesas Scalable CAN-FD (`RSCFD`) controller driver for Renesas RH850/U2x.
//!
//! Provides typed CAN-FD frame construction and DLC conversion (0..=64 bytes),
//! integer nominal (`CnNCFG`) and data-phase (`CnDCFG`) bit-timing calculation,
//! bounded global/channel mode transitions (`GRAMINIT`, `GCTR`/`GSTS`,
//! `CnCTR`/`CnSTS`), internal loopback test mode, TX buffer staging, and
//! [`crate::intc`] interrupt routing integration.

use core::ptr::{read_volatile, write_volatile};

use crate::intc::VectorMode;
use crate::smp::PeId;
use crate::{syncm, syncp};

/// Base address of `RSCFD0` on RH850/U2x (`0xFFDF_0000`).
pub const RSCFD0_BASE: usize = 0xFFDF_0000;
/// Base address of `RSCFD1` on RH850/U2x (`0xFFDE_0000`).
pub const RSCFD1_BASE: usize = 0xFFDE_0000;
/// Maximum channel index per RSCFD unit (`0..=7`).
pub const MAX_CHANNEL: u8 = 7;

/// Maximum payload length of a CAN-FD frame in bytes (`64`).
pub const MAX_CANFD_DATA_LEN: usize = 64;

/// Default polling budget for RSCFD RAM-init, mode transitions, and TX waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// RSCFD register byte offsets relative to an `RSCFDx` unit base address.
pub mod regs {
    /// Channel `ch` Nominal Bitrate Configuration (`CFD0CmNCFG`, stride `0x10`).
    #[inline(always)]
    pub const fn ch_ncfg(ch: u8) -> usize {
        (ch as usize) * 0x10
    }
    /// Channel `ch` Control Register (`CFD0CmCTR`, stride `0x10`, `+0x04`).
    #[inline(always)]
    pub const fn ch_ctr(ch: u8) -> usize {
        (ch as usize) * 0x10 + 0x04
    }
    /// Channel `ch` Status Register (`CFD0CmSTS`, stride `0x10`, `+0x08`).
    #[inline(always)]
    pub const fn ch_sts(ch: u8) -> usize {
        (ch as usize) * 0x10 + 0x08
    }
    /// Channel `ch` Error Flag Register (`CFD0CmERFL`, stride `0x10`, `+0x0C`).
    #[inline(always)]
    pub const fn ch_erfl(ch: u8) -> usize {
        (ch as usize) * 0x10 + 0x0C
    }

    /// Global Configuration Register (`CFD0GCFG`, `+0x0084`).
    pub const GCFG: usize = 0x0084;
    /// Global Control Register (`CFD0GCTR`, `+0x0088`).
    pub const GCTR: usize = 0x0088;
    /// Global Status Register (`CFD0GSTS`, `+0x008C`).
    pub const GSTS: usize = 0x008C;
    /// Global Error Flag Register (`CFD0GERFL`, `+0x0090`).
    pub const GERFL: usize = 0x0090;

    /// Channel `ch` Data Bitrate Configuration (`CFD0CmDCFG`, `+0x1400 + ch * 0x20`).
    #[inline(always)]
    pub const fn ch_dcfg(ch: u8) -> usize {
        0x1400 + (ch as usize) * 0x20
    }
    /// Channel `ch` CAN-FD Configuration (`CFD0CmFDCFG`, `+0x1404 + ch * 0x20`).
    #[inline(always)]
    pub const fn ch_fdcfg(ch: u8) -> usize {
        0x1404 + (ch as usize) * 0x20
    }

    /// TX Buffer Control Register `p` (`CFD0TMCp`, 8-bit, `+0x0250 + p`).
    #[inline(always)]
    pub const fn tmc(buf_idx: u16) -> usize {
        0x0250 + (buf_idx as usize)
    }
    /// TX Buffer Status Register `p` (`CFD0TMSTSp`, 8-bit, `+0x02D0 + p`).
    #[inline(always)]
    pub const fn tmsts(buf_idx: u16) -> usize {
        0x02D0 + (buf_idx as usize)
    }
    /// TX Buffer `p` base offset (`CFD0TMIDp`..`TMDF15p`, 80-byte stride from `+0x2000`).
    #[inline(always)]
    pub const fn tm_buf_base(buf_idx: u16) -> usize {
        0x2000 + (buf_idx as usize) * 0x50
    }
}

/// `GSTS.GRSTSTS` bit mask (bit 0: global reset status).
pub const GSTS_GRSTSTS_MASK: u32 = 1 << 0;
/// `GSTS.GSLPSTS` bit mask (bit 2: global stop/sleep status).
pub const GSTS_GSLPSTS_MASK: u32 = 1 << 2;
/// `GSTS.GRAMINIT` bit mask (bit 3: CAN RAM initialization in progress).
pub const GSTS_GRAMINIT_MASK: u32 = 1 << 3;

/// `GCTR.GMDC` Operating mode (`0b00`).
pub const GCTR_MODE_OPERATING: u32 = 0x0;
/// `GCTR.GMDC` Reset mode (`0b01`).
pub const GCTR_MODE_RESET: u32 = 0x1;
/// `GCTR.GSLPR` bit mask (bit 2: global stop request).
pub const GCTR_GSLPR_MASK: u32 = 1 << 2;

/// `CnCTR.CHMDC` Communication mode (`0b00`).
pub const CHCTR_MODE_COMM: u32 = 0x0;
/// `CnCTR.CHMDC` Reset mode (`0b01`).
pub const CHCTR_MODE_RESET: u32 = 0x1;
/// `CnCTR.CHMDC` Halt mode (`0b10`).
pub const CHCTR_MODE_HALT: u32 = 0x2;
/// `CnCTR.CSLPR` bit mask (bit 2: channel stop request).
pub const CHCTR_CSLPR_MASK: u32 = 1 << 2;
/// `CnCTR.CTME` bit mask (bit 24: communication test mode enable).
pub const CHCTR_CTME_MASK: u32 = 1 << 24;
/// `CnCTR.CTMS` internal loopback selection (`0b11 << 25`).
pub const CHCTR_CTMS_INTERNAL_LOOPBACK: u32 = 0x3 << 25;

/// `CnSTS.CRSTSTS` bit mask (bit 0: channel reset status).
pub const CHSTS_CRSTSTS_MASK: u32 = 1 << 0;
/// `CnSTS.CHLTSTS` bit mask (bit 1: channel halt status).
pub const CHSTS_CHLTSTS_MASK: u32 = 1 << 1;
/// `CnSTS.CSLPSTS` bit mask (bit 2: channel stop status).
pub const CHSTS_CSLPSTS_MASK: u32 = 1 << 2;

/// `TMCp.TMTR` bit mask (bit 0: transmit request).
pub const TMC_TMTR_MASK: u8 = 1 << 0;
/// `TMSTSp.TMTRF` transmission completed without abort (`0b10 << 1`).
pub const TMSTS_TX_COMPLETED_MASK: u8 = 0x2 << 1;
/// `TMSTSp.TMTRM` bit mask (bit 0: transmit request active).
pub const TMSTS_TMTRM_MASK: u8 = 1 << 0;

/// Error returned by RSCFD configuration or frame transfer operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RscfdError {
    /// Base address, channel index, clock, or bit-timing parameter was invalid.
    InvalidConfig = 1,
    /// Hardware status bit (`GRAMINIT`, mode status, or TX completion) timed out.
    Timeout = 2,
    /// CAN identifier or CAN-FD payload length exceeded protocol bounds.
    InvalidFrame = 3,
    /// Requested TX buffer is currently busy.
    TxBusy = 4,
}

impl RscfdError {
    /// Return the stable non-zero numeric error code.
    #[inline(always)]
    pub const fn code(self) -> u32 {
        self as u32
    }
}

/// CAN 2.0 / CAN-FD identifier (11-bit standard or 29-bit extended).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanId {
    /// 11-bit standard identifier (`0..=0x7FF`).
    Standard(u16),
    /// 29-bit extended identifier (`0..=0x1FFF_FFFF`).
    Extended(u32),
}

impl CanId {
    /// Validate that the identifier fits within 11-bit or 29-bit CAN bounds.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), RscfdError> {
        match *self {
            Self::Standard(id) if id <= 0x7FF => Ok(()),
            Self::Extended(id) if id <= 0x1FFF_FFFF => Ok(()),
            _ => Err(RscfdError::InvalidFrame),
        }
    }

    /// Encode the RSCFD `TMIDp` register word (`ID[28:0]`, `RTR` bit 30, `IDE` bit 31).
    #[inline(always)]
    pub const fn encode_tmid(&self, rtr: bool) -> u32 {
        let base = match *self {
            Self::Standard(id) => (id as u32) & 0x7FF,
            Self::Extended(id) => (id & 0x1FFF_FFFF) | (1u32 << 31),
        };
        if rtr { base | (1u32 << 30) } else { base }
    }
}

/// Convert a CAN-FD payload length in bytes (`0..=64`) to its 4-bit DLC encoding (`0..=15`).
pub const fn len_to_dlc(len: usize) -> Option<u8> {
    match len {
        0..=8 => Some(len as u8),
        12 => Some(9),
        16 => Some(10),
        20 => Some(11),
        24 => Some(12),
        32 => Some(13),
        48 => Some(14),
        64 => Some(15),
        _ => None,
    }
}

/// Convert a 4-bit CAN-FD DLC (`0..=15`) to its payload length in bytes (`0..=64`).
pub const fn dlc_to_len(dlc: u8) -> usize {
    match dlc & 0x0F {
        0..=8 => (dlc & 0x0F) as usize,
        9 => 12,
        10 => 16,
        11 => 20,
        12 => 24,
        13 => 32,
        14 => 48,
        _ => 64,
    }
}

/// Typed CAN 2.0 / CAN-FD frame (up to 64 payload bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanFdFrame {
    /// Standard (11-bit) or extended (29-bit) CAN identifier.
    pub id: CanId,
    /// Enable CAN-FD format (`TMFDF = 1`).
    pub fd: bool,
    /// Enable CAN-FD bit-rate switching (`TMBRS = 1`, only valid when `fd == true`).
    pub brs: bool,
    /// Remote transmission request (`RTR = 1`, classical CAN only).
    pub rtr: bool,
    /// 4-bit CAN-FD DLC (`0..=15`).
    pub dlc: u8,
    /// Frame payload bytes (valid bytes are `0..dlc_to_len(self.dlc)`).
    pub data: [u8; MAX_CANFD_DATA_LEN],
}

impl CanFdFrame {
    /// Create a new CAN-FD data frame from `id`, `payload`, and `brs`.
    pub fn new_fd(id: CanId, payload: &[u8], brs: bool) -> Result<Self, RscfdError> {
        id.validate()?;
        let dlc = len_to_dlc(payload.len()).ok_or(RscfdError::InvalidFrame)?;
        let mut data = [0u8; MAX_CANFD_DATA_LEN];
        data[..payload.len()].copy_from_slice(payload);
        Ok(Self {
            id,
            fd: true,
            brs,
            rtr: false,
            dlc,
            data,
        })
    }

    /// Create a new classical CAN 2.0 data frame (`0..=8` bytes).
    pub fn new_classic(id: CanId, payload: &[u8]) -> Result<Self, RscfdError> {
        id.validate()?;
        if payload.len() > 8 {
            return Err(RscfdError::InvalidFrame);
        }
        let mut data = [0u8; MAX_CANFD_DATA_LEN];
        data[..payload.len()].copy_from_slice(payload);
        Ok(Self {
            id,
            fd: false,
            brs: false,
            rtr: false,
            dlc: payload.len() as u8,
            data,
        })
    }

    /// Return the valid payload byte length of this frame (`0..=64`).
    #[inline(always)]
    pub const fn len(&self) -> usize {
        dlc_to_len(self.dlc)
    }

    /// Return `true` if the payload length is zero.
    #[inline(always)]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Encode `(TMIDp, TMPTRp, TMFDCTRp)` header words for an RSCFD TX buffer.
    #[inline(always)]
    pub const fn encode_tx_headers(&self) -> (u32, u32, u32) {
        let tmid = self.id.encode_tmid(self.rtr);
        let tmptr = ((self.dlc as u32) & 0x0F) << 28;
        let mut tmfdctr = 0u32;
        if self.fd {
            tmfdctr |= 1u32 << 2; // TMFDF
            if self.brs {
                tmfdctr |= 1u32 << 1; // TMBRS
            }
        }
        (tmid, tmptr, tmfdctr)
    }
}

/// Bit-timing parameters for RSCFD nominal (`CnNCFG`) or CAN-FD data (`CnDCFG`) phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitTiming {
    /// Prescaler (`1..=1024` nominal, `1..=256` data; encoded as `prescaler - 1`).
    pub prescaler: u16,
    /// Time segment 1 in time quanta (`2..=128` nominal, `2..=16` data; encoded as `tseg1 - 1`).
    pub tseg1: u8,
    /// Time segment 2 in time quanta (`2..=64` nominal, `2..=8` data; encoded as `tseg2 - 1`).
    pub tseg2: u8,
    /// Synchronization jump width in time quanta (`1..=64` nominal, `1..=8` data; encoded as `sjw - 1`).
    pub sjw: u8,
}

impl BitTiming {
    /// Compute bit-timing parameters for `can_clock_hz` and `bitrate_bps` targeting ~80% sample point.
    pub const fn calculate(
        can_clock_hz: u32,
        bitrate_bps: u32,
        is_data_phase: bool,
    ) -> Result<Self, RscfdError> {
        if can_clock_hz == 0 || bitrate_bps == 0 || bitrate_bps > can_clock_hz {
            return Err(RscfdError::InvalidConfig);
        }
        let max_presc: u32 = if is_data_phase { 256 } else { 1024 };
        let max_tseg1: u32 = if is_data_phase { 16 } else { 128 };
        let max_tseg2: u32 = if is_data_phase { 8 } else { 64 };

        let mut presc: u32 = 1;
        while presc <= max_presc {
            if can_clock_hz.is_multiple_of(bitrate_bps.saturating_mul(presc)) {
                let tq = can_clock_hz / (bitrate_bps * presc);
                if tq >= 5 && tq <= (1 + max_tseg1 + max_tseg2) {
                    let tseg2 = if (tq / 5) >= 2 { tq / 5 } else { 2 };
                    let tseg2 = if tseg2 > max_tseg2 { max_tseg2 } else { tseg2 };
                    let tseg1 = tq - 1 - tseg2;
                    if tseg1 >= 2 && tseg1 <= max_tseg1 {
                        let sjw = if tseg2 > 4 { 4 } else { tseg2 };
                        return Ok(Self {
                            prescaler: presc as u16,
                            tseg1: tseg1 as u8,
                            tseg2: tseg2 as u8,
                            sjw: sjw as u8,
                        });
                    }
                }
            }
            presc += 1;
        }
        Err(RscfdError::InvalidConfig)
    }

    /// Encode `CFD0CmNCFG` (`NBRP[9:0]`, `NSJW[17:11]`, `NTSEG1[24:18]`, `NTSEG2[30:25]`).
    #[inline(always)]
    pub const fn encode_ncfg(&self) -> u32 {
        let nbrp = ((self.prescaler.saturating_sub(1)) as u32) & 0x3FF;
        let nsjw = ((self.sjw.saturating_sub(1)) as u32) & 0x7F;
        let ntseg1 = ((self.tseg1.saturating_sub(1)) as u32) & 0x7F;
        let ntseg2 = ((self.tseg2.saturating_sub(1)) as u32) & 0x3F;
        nbrp | (nsjw << 11) | (ntseg1 << 18) | (ntseg2 << 25)
    }

    /// Encode `CFD0CmDCFG` (`DBRP[7:0]`, `DTSEG1[19:16]`, `DTSEG2[22:20]`, `DSJW[26:24]`).
    #[inline(always)]
    pub const fn encode_dcfg(&self) -> u32 {
        let dbrp = ((self.prescaler.saturating_sub(1)) as u32) & 0xFF;
        let dtseg1 = ((self.tseg1.saturating_sub(1)) as u32) & 0x0F;
        let dtseg2 = ((self.tseg2.saturating_sub(1)) as u32) & 0x07;
        let dsjw = ((self.sjw.saturating_sub(1)) as u32) & 0x07;
        dbrp | (dtseg1 << 16) | (dtseg2 << 20) | (dsjw << 24)
    }
}

/// Configuration for initializing an RH850/U2x `RSCFD` channel in CAN-FD mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RscfdConfig {
    /// MMIO base address of the RSCFD unit (e.g., [`RSCFD0_BASE`] or [`RSCFD1_BASE`]).
    pub unit_base: usize,
    /// Channel index within the RSCFD unit (`0..=7`).
    pub channel: u8,
    /// Active RSCFD CAN clock frequency in Hz (e.g., `80_000_000`).
    pub can_clock_hz: u32,
    /// Nominal arbitration-phase bitrate in bps (e.g., `500_000`).
    pub nominal_bitrate: u32,
    /// CAN-FD data-phase bitrate in bps (e.g., `2_000_000`).
    pub data_bitrate: u32,
    /// Enable internal loopback test mode (`CTME = 1`, `CTMS = 0b11`).
    pub loopback: bool,
    /// Maximum polling iterations for bounded hardware waits.
    pub timeout_loops: u32,
}

impl RscfdConfig {
    /// Create a CAN-FD [`RscfdConfig`] for `unit_base` and `channel` (`0..=7`).
    #[inline(always)]
    pub const fn new_canfd(
        unit_base: usize,
        channel: u8,
        can_clock_hz: u32,
        nominal_bitrate: u32,
        data_bitrate: u32,
    ) -> Self {
        Self {
            unit_base,
            channel,
            can_clock_hz,
            nominal_bitrate,
            data_bitrate,
            loopback: false,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Enable or disable internal loopback test mode.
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

    /// Validate unit address, channel index, and compute `(nominal, data)` [`BitTiming`].
    #[inline]
    pub const fn validate(&self) -> Result<(BitTiming, BitTiming), RscfdError> {
        if self.unit_base == 0 || !self.unit_base.is_multiple_of(4) || self.channel > MAX_CHANNEL {
            return Err(RscfdError::InvalidConfig);
        }
        let ncfg = match BitTiming::calculate(self.can_clock_hz, self.nominal_bitrate, false) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let dcfg = match BitTiming::calculate(self.can_clock_hz, self.data_bitrate, true) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        Ok((ncfg, dcfg))
    }
}

/// Typed handle to an initialized Renesas RH850/U2x `RSCFD` CAN-FD channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RscfdChannel {
    unit_base: usize,
    channel: u8,
    timeout_loops: u32,
}

impl RscfdChannel {
    /// Initialize an `RSCFD` unit and channel according to `cfg`.
    ///
    /// 1. Waits for CAN RAM initialization (`GSTS.GRAMINIT == 0`, bounded).
    /// 2. Transitions Global mode from Stop -> Reset (`GCTR.GSLPR = 0`, `GMDC = Reset`).
    /// 3. Transitions Channel from Stop -> Reset and writes `CnNCFG`, `CnDCFG`, `CnFDCFG`.
    /// 4. Transitions Global mode to Operating (`GMDC = Operating`).
    /// 5. Optionally enables internal loopback via Channel Halt (`CTME = 1, CTMS = 0b11`)
    ///    and transitions Channel to Communication mode (`CHMDC = Comm`).
    ///
    /// # Safety
    /// `cfg.unit_base` must point to a valid RH850/U2x `RSCFD` MMIO register block
    /// clocked at `cfg.can_clock_hz`.
    #[inline]
    pub unsafe fn init(cfg: &RscfdConfig) -> Result<Self, RscfdError> {
        let (ncfg, dcfg) = cfg.validate()?;
        let base = cfg.unit_base;
        let ch = cfg.channel;

        // 1. Wait for GRAMINIT == 0.
        let gsts = (base + regs::GSTS) as *const u32;
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(gsts) } & GSTS_GRAMINIT_MASK) != 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 2. Global Stop -> Global Reset.
        let gctr = (base + regs::GCTR) as *mut u32;
        unsafe {
            write_volatile(gctr, GCTR_MODE_RESET);
        }
        syncm();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(gsts) } & GSTS_GSLPSTS_MASK) != 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 3. Channel Stop -> Channel Reset and configure bit timings.
        let ch_ctr = (base + regs::ch_ctr(ch)) as *mut u32;
        let ch_sts = (base + regs::ch_sts(ch)) as *const u32;
        unsafe {
            write_volatile(ch_ctr, CHCTR_MODE_RESET);
        }
        syncm();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(ch_sts) } & CHSTS_CSLPSTS_MASK) != 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        unsafe {
            write_volatile((base + regs::ch_ncfg(ch)) as *mut u32, ncfg.encode_ncfg());
            write_volatile((base + regs::ch_dcfg(ch)) as *mut u32, dcfg.encode_dcfg());
            // Clear CLOE (bit 30) and enable ISO CAN-FD mixed mode (default 0).
            write_volatile((base + regs::ch_fdcfg(ch)) as *mut u32, 0);
            syncm();

            // 4. Global Operating mode.
            write_volatile(gctr, GCTR_MODE_OPERATING);
        }
        syncm();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(gsts) } & GSTS_GRSTSTS_MASK) != 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 5. Optional internal loopback (configured in Channel Halt mode) -> Channel Comm mode.
        if cfg.loopback {
            unsafe {
                write_volatile(ch_ctr, CHCTR_MODE_HALT);
            }
            syncm();
            let mut remaining = cfg.timeout_loops;
            while (unsafe { read_volatile(ch_sts) } & CHSTS_CHLTSTS_MASK) == 0 {
                if remaining == 0 {
                    return Err(RscfdError::Timeout);
                }
                remaining -= 1;
                core::hint::spin_loop();
            }
            unsafe {
                write_volatile(
                    ch_ctr,
                    CHCTR_MODE_HALT | CHCTR_CTME_MASK | CHCTR_CTMS_INTERNAL_LOOPBACK,
                );
            }
            syncm();
            unsafe {
                write_volatile(
                    ch_ctr,
                    CHCTR_MODE_COMM | CHCTR_CTME_MASK | CHCTR_CTMS_INTERNAL_LOOPBACK,
                );
            }
        } else {
            unsafe {
                write_volatile(ch_ctr, CHCTR_MODE_COMM);
            }
        }
        syncm();

        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(ch_sts) } & (CHSTS_CRSTSTS_MASK | CHSTS_CHLTSTS_MASK)) != 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        syncp();

        Ok(Self {
            unit_base: base,
            channel: ch,
            timeout_loops: cfg.timeout_loops,
        })
    }

    /// Return the MMIO base address of the owning RSCFD unit.
    #[inline(always)]
    pub const fn unit_base(&self) -> usize {
        self.unit_base
    }

    /// Return the channel index (`0..=7`).
    #[inline(always)]
    pub const fn channel(&self) -> u8 {
        self.channel
    }

    /// Read the channel status register (`CFD0CmSTS`).
    #[inline(always)]
    pub fn channel_status(&self) -> u32 {
        // SAFETY: `self.unit_base` and `self.channel` were validated during `init`.
        unsafe { read_volatile((self.unit_base + regs::ch_sts(self.channel)) as *const u32) }
    }

    /// Read the channel error flag register (`CFD0CmERFL`).
    #[inline(always)]
    pub fn channel_errors(&self) -> u32 {
        // SAFETY: `self.unit_base` and `self.channel` were validated during `init`.
        unsafe { read_volatile((self.unit_base + regs::ch_erfl(self.channel)) as *const u32) }
    }

    /// Stage `frame` into TX buffer `tx_buf_idx` (`0..=31` relative to this channel),
    /// trigger transmission via `TMCp.TMTR`, and poll `TMSTSp` with a bounded timeout.
    #[inline]
    pub fn transmit_blocking(
        &mut self,
        tx_buf_idx: u8,
        frame: &CanFdFrame,
    ) -> Result<(), RscfdError> {
        if tx_buf_idx > 31 {
            return Err(RscfdError::InvalidConfig);
        }
        frame.id.validate()?;
        let global_idx = (self.channel as u16) * 32 + (tx_buf_idx as u16);
        let tmsts_ptr = (self.unit_base + regs::tmsts(global_idx)) as *mut u8;
        let tmc_ptr = (self.unit_base + regs::tmc(global_idx)) as *mut u8;

        // SAFETY: `self.unit_base` and `global_idx` are within the validated RSCFD TX buffer bank.
        unsafe {
            if (read_volatile(tmsts_ptr as *const u8) & TMSTS_TMTRM_MASK) != 0 {
                return Err(RscfdError::TxBusy);
            }
            // Clear prior completion status bits.
            write_volatile(tmsts_ptr, 0);

            let buf_base = self.unit_base + regs::tm_buf_base(global_idx);
            let (tmid, tmptr, tmfdctr) = frame.encode_tx_headers();
            write_volatile(buf_base as *mut u32, tmid);
            write_volatile((buf_base + 4) as *mut u32, tmptr);
            write_volatile((buf_base + 8) as *mut u32, tmfdctr);

            let words = frame.len().div_ceil(4);
            let mut w = 0usize;
            while w < words {
                let i = w * 4;
                let word = u32::from_le_bytes([
                    frame.data[i],
                    frame.data[i + 1],
                    frame.data[i + 2],
                    frame.data[i + 3],
                ]);
                write_volatile((buf_base + 12 + w * 4) as *mut u32, word);
                w += 1;
            }
            syncm();
            write_volatile(tmc_ptr, TMC_TMTR_MASK);
        }
        syncm();

        let mut remaining = self.timeout_loops;
        while (unsafe { read_volatile(tmsts_ptr as *const u8) } & TMSTS_TX_COMPLETED_MASK) == 0 {
            if remaining == 0 {
                return Err(RscfdError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    /// Configure and bind an `INTC2` interrupt channel for this RSCFD channel via [`crate::intc`].
    ///
    /// # Safety
    /// `channel_irq` must be a valid `INTC2` channel (`32..=1023`) for this RSCFD IRQ,
    /// `priority` must be in `0..=15`, and if `unmask` is `true`, the corresponding ISR vector
    /// must be installed.
    #[inline]
    pub unsafe fn route_irq(
        &self,
        channel_irq: u16,
        pe: PeId,
        priority: u8,
        mode: VectorMode,
        unmask: bool,
    ) {
        unsafe {
            crate::intc::disable(channel_irq);
            crate::intc::bind_pe(channel_irq, pe);
            crate::intc::configure(channel_irq, priority, mode, !unmask);
        }
    }
}
