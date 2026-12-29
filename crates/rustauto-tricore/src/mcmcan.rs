//! Multi-Controller Area Network with Flexible Data-Rate (`MCMCAN` / M_CAN)
//! driver for Infineon AURIX TC3xx (`TC1.6.2`) and TC4xx (`TC1.8`).
//!
//! Provides typed CAN-FD frame construction and DLC conversion (0..=64 bytes),
//! integer nominal and data-phase bit-timing calculation (`NBTP`/`DBTP`),
//! bounded `CCCR.INIT`/`CCE` configuration transitions, internal loopback mode,
//! message-RAM TX/RX buffer encoding, and [`crate::ir::SrcReg`] interrupt routing.

use core::ptr::{read_volatile, write_volatile};

use crate::ir::SrcReg;
use crate::{dsync, isync};

/// AURIX TC3xx `CAN0..CAN2` module/node addresses and interrupt router nodes.
pub mod tc3xx {
    use crate::ir::SrcReg;

    /// Base address of `CAN0` (`0xF020_0000`).
    pub const CAN0_BASE: usize = 0xF020_0000;
    /// Byte stride between consecutive MCMCAN modules (`0x1_0000`).
    pub const CAN_MODULE_STRIDE: usize = 0x0001_0000;
    /// Offset of `Node0` within an MCMCAN module (`0x8100`).
    pub const NODE0_OFFSET: usize = 0x8100;
    /// Byte stride between consecutive nodes within a module (`0x400`).
    pub const NODE_STRIDE: usize = 0x0400;
    /// Maximum MCMCAN module index on TC39x (`0..=2`).
    pub const MAX_MODULE: u8 = 2;
    /// Maximum node index per MCMCAN module (`0..=3`).
    pub const MAX_NODE: u8 = 3;

    /// Base address of `SRC_CAN0INT0` in the TC3xx Interrupt Router (`0xF003_85B0`).
    pub const SRC_CAN0_INT0: usize = 0xF003_85B0;
    /// Byte stride between consecutive module SRC banks (`0x40`, 16 lines per module).
    pub const SRC_CAN_MODULE_STRIDE: usize = 0x40;

    /// Return the MMIO base address of TC3xx `CAN<module>` (`0..=2`).
    ///
    /// # Panics
    /// Panics if `module > MAX_MODULE` (`2`).
    #[inline(always)]
    pub const fn module_base(module: u8) -> usize {
        assert!(
            module <= MAX_MODULE,
            "TC3xx MCMCAN module index must be in 0..=2"
        );
        CAN0_BASE + (module as usize) * CAN_MODULE_STRIDE
    }

    /// Return the MMIO base address of TC3xx `CAN<module>.N<node>` (`module` in `0..=2`, `node` in `0..=3`).
    ///
    /// # Panics
    /// Panics if `module > 2` or `node > 3`.
    #[inline(always)]
    pub const fn node_base(module: u8, node: u8) -> usize {
        assert!(node <= MAX_NODE, "MCMCAN node index must be in 0..=3");
        module_base(module) + NODE0_OFFSET + (node as usize) * NODE_STRIDE
    }

    /// Return the [`SrcReg`] handle for `SRC_CAN<module>INT<line>` (`line` in `0..=15`).
    ///
    /// # Panics
    /// Panics if `module > 2` or `line > 15`.
    #[inline(always)]
    pub const fn can_src(module: u8, line: u8) -> SrcReg {
        assert!(
            module <= MAX_MODULE,
            "TC3xx MCMCAN module index must be in 0..=2"
        );
        assert!(line <= 15, "MCMCAN interrupt line must be in 0..=15");
        SrcReg::new(SRC_CAN0_INT0 + (module as usize) * SRC_CAN_MODULE_STRIDE + (line as usize) * 4)
    }
}

/// AURIX TC4xx `CAN0..CAN4` module/node addresses and interrupt router nodes.
pub mod tc4xx {
    use crate::ir::SrcReg;

    /// Base address of `CAN0` (`0xF020_0000`).
    pub const CAN0_BASE: usize = 0xF020_0000;
    /// Byte stride between consecutive MCMCAN modules (`0x1_0000`).
    pub const CAN_MODULE_STRIDE: usize = 0x0001_0000;
    /// Offset of `Node0` within an MCMCAN module (`0x8100`).
    pub const NODE0_OFFSET: usize = 0x8100;
    /// Byte stride between consecutive nodes within a module (`0x400`).
    pub const NODE_STRIDE: usize = 0x0400;
    /// Maximum MCMCAN module index on TC49x/TC4Dx (`0..=4`).
    pub const MAX_MODULE: u8 = 4;
    /// Maximum node index per MCMCAN module (`0..=3`).
    pub const MAX_NODE: u8 = 3;

    /// Base address of `SRC_CAN0INT0` in the TC4xx Interrupt Router (`0xF443_25B0`).
    pub const SRC_CAN0_INT0: usize = 0xF443_25B0;
    /// Byte stride between consecutive module SRC banks (`0x40`, 16 lines per module).
    pub const SRC_CAN_MODULE_STRIDE: usize = 0x40;

    /// Return the MMIO base address of TC4xx `CAN<module>` (`0..=4`).
    ///
    /// # Panics
    /// Panics if `module > MAX_MODULE` (`4`).
    #[inline(always)]
    pub const fn module_base(module: u8) -> usize {
        assert!(
            module <= MAX_MODULE,
            "TC4xx MCMCAN module index must be in 0..=4"
        );
        CAN0_BASE + (module as usize) * CAN_MODULE_STRIDE
    }

    /// Return the MMIO base address of TC4xx `CAN<module>.N<node>` (`module` in `0..=4`, `node` in `0..=3`).
    ///
    /// # Panics
    /// Panics if `module > 4` or `node > 3`.
    #[inline(always)]
    pub const fn node_base(module: u8, node: u8) -> usize {
        assert!(node <= MAX_NODE, "MCMCAN node index must be in 0..=3");
        module_base(module) + NODE0_OFFSET + (node as usize) * NODE_STRIDE
    }

    /// Return the [`SrcReg`] handle for `SRC_CAN<module>INT<line>` (`line` in `0..=15`).
    ///
    /// # Panics
    /// Panics if `module > 4` or `line > 15`.
    #[inline(always)]
    pub const fn can_src(module: u8, line: u8) -> SrcReg {
        assert!(
            module <= MAX_MODULE,
            "TC4xx MCMCAN module index must be in 0..=4"
        );
        assert!(line <= 15, "MCMCAN interrupt line must be in 0..=15");
        SrcReg::new(SRC_CAN0_INT0 + (module as usize) * SRC_CAN_MODULE_STRIDE + (line as usize) * 4)
    }
}

/// MCMCAN module-level and M_CAN node-level register byte offsets.
pub mod regs {
    /// Module Clock Control Register (`CLC`, relative to module base, `+0x00`).
    pub const MOD_CLC: usize = 0x00;
    /// Module Control Register (`MCR`, relative to module base, `+0x30`).
    pub const MOD_MCR: usize = 0x30;

    /// Data Bit Timing & Prescaler Register (`DBTP`, relative to node base, `+0x0C`).
    pub const DBTP: usize = 0x0C;
    /// Test Register (`TEST`, relative to node base, `+0x10`).
    pub const TEST: usize = 0x10;
    /// CC Control Register (`CCCR`, relative to node base, `+0x18`).
    pub const CCCR: usize = 0x18;
    /// Nominal Bit Timing & Prescaler Register (`NBTP`, relative to node base, `+0x1C`).
    pub const NBTP: usize = 0x1C;
    /// Protocol Status Register (`PSR`, relative to node base, `+0x44`).
    pub const PSR: usize = 0x44;
    /// Interrupt Register (`IR`, relative to node base, `+0x50`).
    pub const IR: usize = 0x50;
    /// Interrupt Enable Register (`IE`, relative to node base, `+0x54`).
    pub const IE: usize = 0x54;
    /// Interrupt Line Select Register (`ILS`, relative to node base, `+0x58`).
    pub const ILS: usize = 0x58;
    /// Interrupt Line Enable Register (`ILE`, relative to node base, `+0x5C`).
    pub const ILE: usize = 0x5C;
    /// RX FIFO 0 Configuration (`RXF0C`, relative to node base, `+0xA0`).
    pub const RXF0C: usize = 0xA0;
    /// RX FIFO 0 Status (`RXF0S`, relative to node base, `+0xA4`).
    pub const RXF0S: usize = 0xA4;
    /// RX FIFO 0 Acknowledge (`RXF0A`, relative to node base, `+0xA8`).
    pub const RXF0A: usize = 0xA8;
    /// RX Buffer/FIFO Element Size Configuration (`RXESC`, relative to node base, `+0xBC`).
    pub const RXESC: usize = 0xBC;
    /// TX Buffer Configuration (`TXBC`, relative to node base, `+0xC0`).
    pub const TXBC: usize = 0xC0;
    /// TX FIFO/Queue Status (`TXFQS`, relative to node base, `+0xC4`).
    pub const TXFQS: usize = 0xC4;
    /// TX Buffer Element Size Configuration (`TXESC`, relative to node base, `+0xC8`).
    pub const TXESC: usize = 0xC8;
    /// TX Buffer Request Pending (`TXBRP`, relative to node base, `+0xCC`).
    pub const TXBRP: usize = 0xCC;
    /// TX Buffer Add Request (`TXBAR`, relative to node base, `+0xD0`).
    pub const TXBAR: usize = 0xD0;
    /// TX Buffer Transmission Occurred (`TXBTO`, relative to node base, `+0xD8`).
    pub const TXBTO: usize = 0xD8;
    /// AURIX Node Port Control Register (`NPCR`, relative to node base, `+0x140`).
    pub const NPCR: usize = 0x140;
}

/// `CLC.DISR` bit mask (bit 0).
pub const CLC_DISR_MASK: u32 = 1 << 0;
/// `CLC.DISS` bit mask (bit 1: `0` = enabled).
pub const CLC_DISS_MASK: u32 = 1 << 1;

/// `CCCR.INIT` bit mask (bit 0: initialization mode).
pub const CCCR_INIT_MASK: u32 = 1 << 0;
/// `CCCR.CCE` bit mask (bit 1: configuration change enable).
pub const CCCR_CCE_MASK: u32 = 1 << 1;
/// `CCCR.TEST` bit mask (bit 7: test mode enable).
pub const CCCR_TEST_MASK: u32 = 1 << 7;
/// `CCCR.FDOE` bit mask (bit 8: CAN-FD operation enable).
pub const CCCR_FDOE_MASK: u32 = 1 << 8;
/// `CCCR.BRSE` bit mask (bit 9: bit-rate switch enable).
pub const CCCR_BRSE_MASK: u32 = 1 << 9;

/// `TEST.LBCK` bit mask (bit 4: internal loopback mode).
pub const TEST_LBCK_MASK: u32 = 1 << 4;
/// `NPCR.LBM` bit mask (bit 8: AURIX node loopback mode).
pub const NPCR_LBM_MASK: u32 = 1 << 8;

/// `IR.RF0N` bit mask (bit 0: RX FIFO 0 new message).
pub const IR_RF0N_MASK: u32 = 1 << 0;
/// `IR.TC` bit mask (bit 9: transmission completed).
pub const IR_TC_MASK: u32 = 1 << 9;

/// Default polling budget for MCMCAN mode transitions and TX completion waits.
pub const DEFAULT_TIMEOUT_LOOPS: u32 = 100_000;

/// Maximum payload length of a CAN-FD frame in bytes (`64`).
pub const MAX_CANFD_DATA_LEN: usize = 64;

/// Error returned by MCMCAN configuration or frame operations.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McmcanError {
    /// Base address, clock, bit-timing, or frame parameter was invalid.
    InvalidConfig = 1,
    /// Hardware status bit (`CLC.DISS`, `CCCR.INIT`, or TX completion) timed out.
    Timeout = 2,
    /// Standard/extended CAN identifier or payload length exceeded protocol limits.
    InvalidFrame = 3,
    /// TX buffer index is out of range or busy.
    TxBusy = 4,
    /// RX FIFO 0 is empty.
    RxEmpty = 5,
}

impl McmcanError {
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
    pub const fn validate(&self) -> Result<(), McmcanError> {
        match *self {
            Self::Standard(id) if id <= 0x7FF => Ok(()),
            Self::Extended(id) if id <= 0x1FFF_FFFF => Ok(()),
            _ => Err(McmcanError::InvalidFrame),
        }
    }

    /// Encode the M_CAN message RAM `T0` / `R0` identifier word.
    #[inline(always)]
    pub const fn encode_mcan_word0(&self, rtr: bool) -> u32 {
        let base = match *self {
            Self::Standard(id) => ((id as u32) & 0x7FF) << 18,
            Self::Extended(id) => (id & 0x1FFF_FFFF) | (1u32 << 30), // XTD = bit 30
        };
        if rtr { base | (1u32 << 29) } else { base }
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

/// Typed CAN 2.0 / CAN-FD frame (up to 64 data bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanFdFrame {
    /// Standard (11-bit) or extended (29-bit) CAN identifier.
    pub id: CanId,
    /// Enable CAN-FD format (`FDF = 1`).
    pub fd: bool,
    /// Enable CAN-FD bit-rate switching (`BRS = 1`, only valid when `fd == true`).
    pub brs: bool,
    /// Remote transmission request (`RTR = 1`, classical frames only).
    pub rtr: bool,
    /// 4-bit CAN-FD DLC (`0..=15`).
    pub dlc: u8,
    /// Frame payload bytes (valid bytes are `0..dlc_to_len(self.dlc)`).
    pub data: [u8; MAX_CANFD_DATA_LEN],
}

impl CanFdFrame {
    /// Create a new CAN-FD data frame from `id`, `payload` (length must be a valid CAN-FD DLC size),
    /// and `brs` (bit-rate switch).
    pub fn new_fd(id: CanId, payload: &[u8], brs: bool) -> Result<Self, McmcanError> {
        id.validate()?;
        let dlc = len_to_dlc(payload.len()).ok_or(McmcanError::InvalidFrame)?;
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
    pub fn new_classic(id: CanId, payload: &[u8]) -> Result<Self, McmcanError> {
        id.validate()?;
        if payload.len() > 8 {
            return Err(McmcanError::InvalidFrame);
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

    /// Encode the M_CAN TX Buffer `T0` and `T1` header words.
    #[inline(always)]
    pub const fn encode_tx_header(&self) -> (u32, u32) {
        let t0 = self.id.encode_mcan_word0(self.rtr);
        let mut t1 = ((self.dlc as u32) & 0x0F) << 16;
        if self.fd {
            t1 |= 1u32 << 21; // FDF
            if self.brs {
                t1 |= 1u32 << 20; // BRS
            }
        }
        (t0, t1)
    }
}

/// Bit-timing parameters for CAN nominal (`NBTP`) or CAN-FD data (`DBTP`) phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitTiming {
    /// Bit-rate prescaler (`1..=512` for nominal, `1..=32` for data; stored as `prescaler - 1`).
    pub prescaler: u16,
    /// Time segment 1 in time quanta (`1..=256` nominal, `1..=32` data; stored as `tseg1 - 1`).
    pub tseg1: u16,
    /// Time segment 2 in time quanta (`1..=128` nominal, `1..=16` data; stored as `tseg2 - 1`).
    pub tseg2: u8,
    /// Synchronization jump width in time quanta (`1..=128` nominal, `1..=16` data; stored as `sjw - 1`).
    pub sjw: u8,
}

impl BitTiming {
    /// Compute bit-timing parameters for `can_clock_hz` and `bitrate_bps` targeting ~80% sample point.
    pub const fn calculate(
        can_clock_hz: u32,
        bitrate_bps: u32,
        is_data_phase: bool,
    ) -> Result<Self, McmcanError> {
        if can_clock_hz == 0 || bitrate_bps == 0 || bitrate_bps > can_clock_hz {
            return Err(McmcanError::InvalidConfig);
        }
        let max_presc: u32 = if is_data_phase { 32 } else { 512 };
        let max_tseg1: u32 = if is_data_phase { 32 } else { 256 };
        let max_tseg2: u32 = if is_data_phase { 16 } else { 128 };
        let total_tq_needed = can_clock_hz / bitrate_bps;
        if total_tq_needed < 4 {
            return Err(McmcanError::InvalidConfig);
        }

        // Prefer 16 TQ or 20 TQ per bit when divisible, otherwise find a clean prescaler.
        let mut presc: u32 = 1;
        while presc <= max_presc {
            if can_clock_hz.is_multiple_of(bitrate_bps.saturating_mul(presc)) {
                let tq = can_clock_hz / (bitrate_bps * presc);
                if tq >= 4 && tq <= (1 + max_tseg1 + max_tseg2) {
                    let tseg2 = if (tq / 5) >= 1 { tq / 5 } else { 1 };
                    let tseg2 = if tseg2 > max_tseg2 { max_tseg2 } else { tseg2 };
                    let tseg1 = tq - 1 - tseg2;
                    if tseg1 >= 1 && tseg1 <= max_tseg1 {
                        let sjw = if tseg2 > 4 { 4 } else { tseg2 };
                        return Ok(Self {
                            prescaler: presc as u16,
                            tseg1: tseg1 as u16,
                            tseg2: tseg2 as u8,
                            sjw: sjw as u8,
                        });
                    }
                }
            }
            presc += 1;
        }
        Err(McmcanError::InvalidConfig)
    }

    /// Encode M_CAN `NBTP` (`NTSEG2[6:0]`, `NTSEG1[15:8]`, `NBRP[24:16]`, `NSJW[31:25]`).
    #[inline(always)]
    pub const fn encode_nbtp(&self) -> u32 {
        let ntseg2 = ((self.tseg2.saturating_sub(1)) as u32) & 0x7F;
        let ntseg1 = ((self.tseg1.saturating_sub(1)) as u32) & 0xFF;
        let nbrp = ((self.prescaler.saturating_sub(1)) as u32) & 0x1FF;
        let nsjw = ((self.sjw.saturating_sub(1)) as u32) & 0x7F;
        ntseg2 | (ntseg1 << 8) | (nbrp << 16) | (nsjw << 25)
    }

    /// Encode M_CAN `DBTP` (`DSJW[3:0]`, `DTSEG2[7:4]`, `DTSEG1[12:8]`, `DBRP[20:16]`).
    #[inline(always)]
    pub const fn encode_dbtp(&self) -> u32 {
        let dsjw = ((self.sjw.saturating_sub(1)) as u32) & 0x0F;
        let dtseg2 = ((self.tseg2.saturating_sub(1)) as u32) & 0x0F;
        let dtseg1 = ((self.tseg1.saturating_sub(1)) as u32) & 0x1F;
        let dbrp = ((self.prescaler.saturating_sub(1)) as u32) & 0x1F;
        dsjw | (dtseg2 << 4) | (dtseg1 << 8) | (dbrp << 16)
    }
}

/// Configuration for initializing an AURIX MCMCAN node in CAN-FD mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McmcanConfig {
    /// MMIO base address of the owning MCMCAN module (`CAN0..CAN4`).
    pub module_base: usize,
    /// MMIO base address of the target node (`CANx.Ny`).
    pub node_base: usize,
    /// Optional Message RAM base address for TX/RX buffers (0 if only configuring node registers).
    pub message_ram_base: usize,
    /// Active MCMCAN kernel clock frequency in Hz (e.g., `80_000_000` for 80 MHz `f_MCAN`).
    pub can_clock_hz: u32,
    /// Nominal arbitration-phase bitrate in bps (e.g., `500_000`).
    pub nominal_bitrate: u32,
    /// CAN-FD data-phase bitrate in bps (e.g., `2_000_000`).
    pub data_bitrate: u32,
    /// Enable CAN-FD mode (`CCCR.FDOE`).
    pub enable_fd: bool,
    /// Enable CAN-FD bit-rate switch (`CCCR.BRSE`).
    pub enable_brs: bool,
    /// Enable internal loopback mode (`TEST.LBCK` + `NPCR.LBM`).
    pub loopback: bool,
    /// RX pin multiplexer (`NPCR.RXSEL`, `0..=7`).
    pub rx_sel: u8,
    /// Maximum polling iterations for bounded hardware waits.
    pub timeout_loops: u32,
}

impl McmcanConfig {
    /// Create a CAN-FD [`McmcanConfig`] (500 kbps nominal, 2 Mbps data) for explicit addresses.
    #[inline(always)]
    pub const fn new_canfd(
        module_base: usize,
        node_base: usize,
        can_clock_hz: u32,
        nominal_bitrate: u32,
        data_bitrate: u32,
    ) -> Self {
        Self {
            module_base,
            node_base,
            message_ram_base: 0,
            can_clock_hz,
            nominal_bitrate,
            data_bitrate,
            enable_fd: true,
            enable_brs: true,
            loopback: false,
            rx_sel: 0,
            timeout_loops: DEFAULT_TIMEOUT_LOOPS,
        }
    }

    /// Create a TC3xx CAN-FD [`McmcanConfig`] for `CAN<module>.N<node>`.
    ///
    /// # Panics
    /// Panics if `module > 2` or `node > 3`.
    #[inline(always)]
    pub const fn tc3xx_canfd(
        module: u8,
        node: u8,
        can_clock_hz: u32,
        nominal_bitrate: u32,
        data_bitrate: u32,
    ) -> Self {
        Self::new_canfd(
            tc3xx::module_base(module),
            tc3xx::node_base(module, node),
            can_clock_hz,
            nominal_bitrate,
            data_bitrate,
        )
    }

    /// Create a TC4xx CAN-FD [`McmcanConfig`] for `CAN<module>.N<node>`.
    ///
    /// # Panics
    /// Panics if `module > 4` or `node > 3`.
    #[inline(always)]
    pub const fn tc4xx_canfd(
        module: u8,
        node: u8,
        can_clock_hz: u32,
        nominal_bitrate: u32,
        data_bitrate: u32,
    ) -> Self {
        Self::new_canfd(
            tc4xx::module_base(module),
            tc4xx::node_base(module, node),
            can_clock_hz,
            nominal_bitrate,
            data_bitrate,
        )
    }

    /// Enable or disable internal loopback mode.
    #[inline(always)]
    pub const fn with_loopback(mut self, loopback: bool) -> Self {
        self.loopback = loopback;
        self
    }

    /// Set the Message RAM base address used for TX/RX elements.
    #[inline(always)]
    pub const fn with_message_ram_base(mut self, addr: usize) -> Self {
        self.message_ram_base = addr;
        self
    }

    /// Override the bounded polling timeout budget.
    #[inline(always)]
    pub const fn with_timeout_loops(mut self, timeout_loops: u32) -> Self {
        self.timeout_loops = timeout_loops;
        self
    }

    /// Validate addresses, RX mux, and compute `(nominal, data)` [`BitTiming`].
    #[inline]
    pub const fn validate(&self) -> Result<(BitTiming, BitTiming), McmcanError> {
        if self.module_base == 0
            || !self.module_base.is_multiple_of(4)
            || self.node_base == 0
            || !self.node_base.is_multiple_of(4)
            || self.rx_sel > 7
        {
            return Err(McmcanError::InvalidConfig);
        }
        let nbtp = match BitTiming::calculate(self.can_clock_hz, self.nominal_bitrate, false) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let dbtp = match BitTiming::calculate(self.can_clock_hz, self.data_bitrate, true) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        Ok((nbtp, dbtp))
    }
}

/// Typed handle to an initialized AURIX MCMCAN node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct McmcanNode {
    module_base: usize,
    node_base: usize,
    message_ram_base: usize,
    timeout_loops: u32,
}

impl McmcanNode {
    /// Initialize an MCMCAN node according to `cfg`.
    ///
    /// 1. Enables module `CLC` and waits for `CLC.DISS == 0`.
    /// 2. Requests `CCCR.INIT = 1` (bounded wait), then sets `CCCR.CCE = 1`.
    /// 3. Programs `NBTP`, `DBTP`, `TXESC`/`RXESC` (64-byte payloads), `NPCR`, and optional `TEST.LBCK`.
    /// 4. Clears `CCCR.INIT = 0` to enter normal/loopback operating mode (bounded wait).
    ///
    /// # Safety
    /// `cfg.module_base` and `cfg.node_base` must point to valid AURIX MCMCAN MMIO
    /// registers, and writing `CLC` requires CPU `ENDINIT` (TC3xx) or module `PROT`
    /// (TC4xx) unlocked around initialization.
    #[inline]
    pub unsafe fn init(cfg: &McmcanConfig) -> Result<Self, McmcanError> {
        let (nbtp, dbtp) = cfg.validate()?;

        // 1. Enable MCMCAN module clock.
        let clc = (cfg.module_base + regs::MOD_CLC) as *mut u32;
        unsafe {
            let cur = read_volatile(clc);
            write_volatile(clc, cur & !CLC_DISR_MASK);
        }
        dsync();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(clc as *const u32) } & CLC_DISS_MASK) != 0 {
            if remaining == 0 {
                return Err(McmcanError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        // 2. Enter CCCR.INIT = 1 and CCE = 1.
        let cccr = (cfg.node_base + regs::CCCR) as *mut u32;
        unsafe {
            let cur = read_volatile(cccr);
            write_volatile(cccr, cur | CCCR_INIT_MASK);
        }
        dsync();
        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(cccr as *const u32) } & CCCR_INIT_MASK) == 0 {
            if remaining == 0 {
                return Err(McmcanError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }

        let mut cccr_val = CCCR_INIT_MASK | CCCR_CCE_MASK;
        if cfg.enable_fd {
            cccr_val |= CCCR_FDOE_MASK;
            if cfg.enable_brs {
                cccr_val |= CCCR_BRSE_MASK;
            }
        }
        if cfg.loopback {
            cccr_val |= CCCR_TEST_MASK;
        }
        unsafe {
            write_volatile(cccr, cccr_val);
            dsync();

            // 3. Program bit timing, 64-byte FD element sizes (0x7), and loopback/RX mux.
            write_volatile((cfg.node_base + regs::NBTP) as *mut u32, nbtp.encode_nbtp());
            write_volatile((cfg.node_base + regs::DBTP) as *mut u32, dbtp.encode_dbtp());
            write_volatile((cfg.node_base + regs::TXESC) as *mut u32, 0x0000_0007);
            write_volatile((cfg.node_base + regs::RXESC) as *mut u32, 0x0000_0777);

            let mut npcr = (cfg.rx_sel as u32) & 0x7;
            if cfg.loopback {
                npcr |= NPCR_LBM_MASK;
                write_volatile((cfg.node_base + regs::TEST) as *mut u32, TEST_LBCK_MASK);
            }
            write_volatile((cfg.node_base + regs::NPCR) as *mut u32, npcr);
            write_volatile((cfg.node_base + regs::IR) as *mut u32, 0xFFFF_FFFF);

            // 4. Leave INIT mode.
            write_volatile(cccr, cccr_val & !(CCCR_INIT_MASK | CCCR_CCE_MASK));
        }
        dsync();

        let mut remaining = cfg.timeout_loops;
        while (unsafe { read_volatile(cccr as *const u32) } & CCCR_INIT_MASK) != 0 {
            if remaining == 0 {
                return Err(McmcanError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        isync();

        Ok(Self {
            module_base: cfg.module_base,
            node_base: cfg.node_base,
            message_ram_base: cfg.message_ram_base,
            timeout_loops: cfg.timeout_loops,
        })
    }

    /// Return the MMIO base address of the owning MCMCAN module.
    #[inline(always)]
    pub const fn module_base(&self) -> usize {
        self.module_base
    }

    /// Return the MMIO base address of this MCMCAN node.
    #[inline(always)]
    pub const fn node_base(&self) -> usize {
        self.node_base
    }

    /// Read the node Protocol Status Register (`PSR`).
    #[inline(always)]
    pub fn protocol_status(&self) -> u32 {
        // SAFETY: `self.node_base` was validated during `init`.
        unsafe { read_volatile((self.node_base + regs::PSR) as *const u32) }
    }

    /// Read the node Interrupt Register (`IR`).
    #[inline(always)]
    pub fn interrupt_flags(&self) -> u32 {
        // SAFETY: `self.node_base` was validated during `init`.
        unsafe { read_volatile((self.node_base + regs::IR) as *const u32) }
    }

    /// Clear node interrupt flags in `IR`.
    #[inline(always)]
    pub fn clear_interrupt_flags(&self, mask: u32) {
        // SAFETY: `IR` is a write-1-to-clear register in the validated node block.
        unsafe {
            write_volatile((self.node_base + regs::IR) as *mut u32, mask);
        }
        dsync();
    }

    /// Enable node interrupt sources in `IE` and enable interrupt line 0 in `ILE`.
    #[inline(always)]
    pub fn enable_interrupts(&self, ie_mask: u32) {
        // SAFETY: `IE` and `ILE` are read/write interrupt configuration registers.
        unsafe {
            write_volatile((self.node_base + regs::IE) as *mut u32, ie_mask);
            write_volatile((self.node_base + regs::ILE) as *mut u32, 1);
        }
        dsync();
    }

    /// Stage `frame` into TX buffer `tx_buf_idx` (`0..=31`) in Message RAM, request
    /// transmission via `TXBAR`, and poll `TXBTO` with a bounded timeout.
    ///
    /// # Safety
    /// `self.message_ram_base` must point to valid, mapped MCMCAN Message RAM configured
    /// for 64-byte TX buffer elements (72-byte stride: 8-byte header + 64-byte payload).
    #[inline]
    pub unsafe fn transmit_blocking(
        &mut self,
        tx_buf_idx: u8,
        frame: &CanFdFrame,
    ) -> Result<(), McmcanError> {
        if tx_buf_idx > 31 || self.message_ram_base == 0 {
            return Err(McmcanError::InvalidConfig);
        }
        frame.id.validate()?;
        let bit = 1u32 << tx_buf_idx;
        let txbrp = unsafe { read_volatile((self.node_base + regs::TXBRP) as *const u32) };
        if (txbrp & bit) != 0 {
            return Err(McmcanError::TxBusy);
        }

        // Write T0, T1, and payload words (72-byte stride per 64-byte CAN-FD TX element).
        let elem_addr = self.message_ram_base + (tx_buf_idx as usize) * 72;
        let (t0, t1) = frame.encode_tx_header();
        unsafe {
            write_volatile(elem_addr as *mut u32, t0);
            write_volatile((elem_addr + 4) as *mut u32, t1);
            let payload_len = frame.len();
            let words = payload_len.div_ceil(4);
            let mut w = 0usize;
            while w < words {
                let i = w * 4;
                let word = u32::from_le_bytes([
                    frame.data[i],
                    frame.data[i + 1],
                    frame.data[i + 2],
                    frame.data[i + 3],
                ]);
                write_volatile((elem_addr + 8 + w * 4) as *mut u32, word);
                w += 1;
            }
            dsync();
            write_volatile((self.node_base + regs::TXBAR) as *mut u32, bit);
        }
        dsync();

        let mut remaining = self.timeout_loops;
        while (unsafe { read_volatile((self.node_base + regs::TXBTO) as *const u32) } & bit) == 0 {
            if remaining == 0 {
                return Err(McmcanError::Timeout);
            }
            remaining -= 1;
            core::hint::spin_loop();
        }
        Ok(())
    }

    /// Configure a TC3xx Interrupt Router node for this MCMCAN module.
    ///
    /// # Safety
    /// `src` must reference a valid TC3xx `SRC_CANxINTy` register, and if `enable` is `true`,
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

    /// Configure a TC4xx Interrupt Router node for this MCMCAN module.
    ///
    /// # Safety
    /// `src` must reference a valid TC4xx `SRC_CANxINTy` register, and if `enable` is `true`,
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
