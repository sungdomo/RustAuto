//! Typed Memory Protection Unit (MPU) driver for Renesas RH850G4MH / RH850/U2x.
//!
//! Wraps the G4MH SelID 5 MPU system registers (`MPM`, `MPRC`, `MPIDX`,
//! `MPLAN`, `MPUAN`, `MPATN`) without requiring raw `ldsr`/`stsr` calls.

use crate::{read_sr, sr, synci, syncp, write_sr};

/// Maximum number of G4MH MPU protection channels (`0..=31`).
pub const MAX_CHANNELS: u8 = 32;

/// Required byte alignment for RH850 `MPLAN`/`MPUAN` address bounds (4 bytes).
pub const RANGE_ALIGNMENT: u32 = 4;

/// `MPM.MPE` (bit 0): Memory Protection Enable.
pub const MPM_MPE_MASK: u32 = 1 << 0;
/// `MPM.SVP` (bit 1): Supervisor Mode Protection Enable.
pub const MPM_SVP_MASK: u32 = 1 << 1;
/// `MPM.GMPE` (bit 2): Guest Mode Protection Enable (G4MH virtualization).
pub const MPM_GMPE_MASK: u32 = 1 << 2;
/// `MPM.DR` (bit 8): Default Read permission in supervisor mode.
pub const MPM_DR_MASK: u32 = 1 << 8;
/// `MPM.DW` (bit 9): Default Write permission in supervisor mode.
pub const MPM_DW_MASK: u32 = 1 << 9;
/// `MPM.DX` (bit 10): Default Execute permission in supervisor mode.
pub const MPM_DX_MASK: u32 = 1 << 10;

/// `MPATn.UR` (bit 0): User-mode Read enable.
pub const MPAT_UR_MASK: u32 = 1 << 0;
/// `MPATn.UW` (bit 1): User-mode Write enable.
pub const MPAT_UW_MASK: u32 = 1 << 1;
/// `MPATn.UX` (bit 2): User-mode Execute enable.
pub const MPAT_UX_MASK: u32 = 1 << 2;
/// `MPATn.SR` (bit 3): Supervisor-mode Read enable.
pub const MPAT_SR_MASK: u32 = 1 << 3;
/// `MPATn.SW` (bit 4): Supervisor-mode Write enable.
pub const MPAT_SW_MASK: u32 = 1 << 4;
/// `MPATn.SX` (bit 5): Supervisor-mode Execute enable.
pub const MPAT_SX_MASK: u32 = 1 << 5;
/// `MPATn.G` (bit 6): Global region (matches all ASID/SPID values).
pub const MPAT_G_MASK: u32 = 1 << 6;
/// `MPATn.E` (bit 7): Entry valid / enabled.
pub const MPAT_E_MASK: u32 = 1 << 7;
/// `MPATn.WMPID` bit shift (bits `[23:16]`): write MPID enable bitmask.
pub const MPAT_WMPID_SHIFT: u32 = 16;
/// `MPATn.RMPID` bit shift (bits `[31:24]`): read MPID enable bitmask.
pub const MPAT_RMPID_SHIFT: u32 = 24;

/// Error returned when validating or applying an RH850 G4MH MPU configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MpuError {
    /// Channel index exceeds [`MAX_CHANNELS`] (`0..=31`).
    InvalidChannel,
    /// Region bounds are not 4-byte aligned or `lower > upper`.
    InvalidRange,
}

/// Permission and validity attributes encoded into `MPATn` (`SR22, 5`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpuAttributes {
    /// Permit User-mode reads (`UR`, bit 0).
    pub user_read: bool,
    /// Permit User-mode writes (`UW`, bit 1).
    pub user_write: bool,
    /// Permit User-mode instruction fetches (`UX`, bit 2).
    pub user_exec: bool,
    /// Permit Supervisor-mode reads (`SR`, bit 3).
    pub supervisor_read: bool,
    /// Permit Supervisor-mode writes (`SW`, bit 4).
    pub supervisor_write: bool,
    /// Permit Supervisor-mode instruction fetches (`SX`, bit 5).
    pub supervisor_exec: bool,
    /// Ignore ASID/SPID matching (`G`, bit 6).
    pub global: bool,
    /// Enable this MPU entry (`E`, bit 7).
    pub enabled: bool,
    /// G4MH write MPID enable bitmask (`WMPID[7:0]`, bits `[23:16]`).
    pub wmpid_mask: u8,
    /// G4MH read MPID enable bitmask (`RMPID[7:0]`, bits `[31:24]`).
    pub rmpid_mask: u8,
}

impl MpuAttributes {
    /// Disabled MPU entry (`MPATn = 0`).
    pub const DISABLED: Self = Self {
        user_read: false,
        user_write: false,
        user_exec: false,
        supervisor_read: false,
        supervisor_write: false,
        supervisor_exec: false,
        global: false,
        enabled: false,
        wmpid_mask: 0,
        rmpid_mask: 0,
    };

    /// Enabled global region with full Supervisor read/write/execute access.
    pub const SUPERVISOR_RWX: Self = Self {
        user_read: false,
        user_write: false,
        user_exec: false,
        supervisor_read: true,
        supervisor_write: true,
        supervisor_exec: true,
        global: true,
        enabled: true,
        wmpid_mask: 0,
        rmpid_mask: 0,
    };

    /// Enabled global region with User and Supervisor read-only access.
    pub const USER_RO: Self = Self {
        user_read: true,
        user_write: false,
        user_exec: false,
        supervisor_read: true,
        supervisor_write: false,
        supervisor_exec: false,
        global: true,
        enabled: true,
        wmpid_mask: 0,
        rmpid_mask: 0,
    };

    /// Enabled global region with User and Supervisor read/write access (non-executable).
    pub const USER_RW: Self = Self {
        user_read: true,
        user_write: true,
        user_exec: false,
        supervisor_read: true,
        supervisor_write: true,
        supervisor_exec: false,
        global: true,
        enabled: true,
        wmpid_mask: 0,
        rmpid_mask: 0,
    };

    /// Enabled global region with User and Supervisor read/execute access (read-only code).
    pub const USER_RX: Self = Self {
        user_read: true,
        user_write: false,
        user_exec: true,
        supervisor_read: true,
        supervisor_write: false,
        supervisor_exec: true,
        global: true,
        enabled: true,
        wmpid_mask: 0,
        rmpid_mask: 0,
    };

    /// Encode these attributes into a 32-bit `MPATn` register value.
    #[inline(always)]
    pub const fn encode(&self) -> u32 {
        let mut val = 0u32;
        if self.user_read {
            val |= MPAT_UR_MASK;
        }
        if self.user_write {
            val |= MPAT_UW_MASK;
        }
        if self.user_exec {
            val |= MPAT_UX_MASK;
        }
        if self.supervisor_read {
            val |= MPAT_SR_MASK;
        }
        if self.supervisor_write {
            val |= MPAT_SW_MASK;
        }
        if self.supervisor_exec {
            val |= MPAT_SX_MASK;
        }
        if self.global {
            val |= MPAT_G_MASK;
        }
        if self.enabled {
            val |= MPAT_E_MASK;
        }
        val |= (self.wmpid_mask as u32) << MPAT_WMPID_SHIFT;
        val |= (self.rmpid_mask as u32) << MPAT_RMPID_SHIFT;
        val
    }

    /// Decode a raw 32-bit `MPATn` value into [`MpuAttributes`].
    #[inline(always)]
    pub const fn from_raw(raw: u32) -> Self {
        Self {
            user_read: (raw & MPAT_UR_MASK) != 0,
            user_write: (raw & MPAT_UW_MASK) != 0,
            user_exec: (raw & MPAT_UX_MASK) != 0,
            supervisor_read: (raw & MPAT_SR_MASK) != 0,
            supervisor_write: (raw & MPAT_SW_MASK) != 0,
            supervisor_exec: (raw & MPAT_SX_MASK) != 0,
            global: (raw & MPAT_G_MASK) != 0,
            enabled: (raw & MPAT_E_MASK) != 0,
            wmpid_mask: ((raw >> MPAT_WMPID_SHIFT) & 0xFF) as u8,
            rmpid_mask: ((raw >> MPAT_RMPID_SHIFT) & 0xFF) as u8,
        }
    }
}

/// RH850 G4MH MPU region descriptor (`MPLAN`, `MPUAN`, `MPATN`).
///
/// RH850 hardware matches `MPLAN <= addr <= (MPUAN | 3)` with 4-byte aligned
/// lower and upper word addresses. Prefer [`MpuRegion::from_half_open`] for
/// half-open `[start, end_exclusive)` ranges or
/// [`MpuRegion::from_inclusive_word_bounds`] when passing raw `MPLAN`/`MPUAN`
/// word addresses directly.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpuRegion {
    /// 4-byte aligned inclusive lower bound written to `MPLAN`.
    pub lower: u32,
    /// 4-byte aligned inclusive upper word address written to `MPUAN`.
    pub upper: u32,
    /// Access permissions and validity flags written to `MPATN`.
    pub attributes: MpuAttributes,
}

impl MpuRegion {
    /// Disabled MPU region descriptor (`MPLAN = 0`, `MPUAN = 0`, `MPATN = 0`).
    pub const DISABLED: Self = Self {
        lower: 0,
        upper: 0,
        attributes: MpuAttributes::DISABLED,
    };

    /// Construct a new [`MpuRegion`] from raw inclusive 4-byte aligned word
    /// bounds `(lower, upper)`.
    #[deprecated(
        note = "use `MpuRegion::from_half_open` or `MpuRegion::from_inclusive_word_bounds` to make upper-bound inclusivity explicit"
    )]
    #[inline(always)]
    pub const fn new(lower: u32, upper: u32, attributes: MpuAttributes) -> Self {
        Self::from_inclusive_word_bounds(lower, upper, attributes)
    }

    /// Construct a new [`MpuRegion`] from explicit inclusive 4-byte aligned
    /// word bounds `(lower, upper_word)` matching `lower <= addr <= (upper_word | 3)`.
    #[inline(always)]
    pub const fn from_inclusive_word_bounds(
        lower: u32,
        upper_word: u32,
        attributes: MpuAttributes,
    ) -> Self {
        Self {
            lower,
            upper: upper_word,
            attributes,
        }
    }

    /// Construct and validate a non-empty [`MpuRegion`] from a half-open
    /// `[start, end_exclusive)` byte range with 4-byte aligned bounds.
    ///
    /// Converts `end_exclusive` to the inclusive upper word address
    /// `end_exclusive - 4` stored in `MPUAN`. Returns [`MpuError::InvalidRange`]
    /// if either bound is not 4-byte aligned or if `start >= end_exclusive`.
    #[inline(always)]
    pub const fn from_half_open(
        start: u32,
        end_exclusive: u32,
        attributes: MpuAttributes,
    ) -> Result<Self, MpuError> {
        if (start & (RANGE_ALIGNMENT - 1)) != 0
            || (end_exclusive & (RANGE_ALIGNMENT - 1)) != 0
            || start >= end_exclusive
        {
            return Err(MpuError::InvalidRange);
        }
        Ok(Self {
            lower: start,
            upper: end_exclusive - RANGE_ALIGNMENT,
            attributes,
        })
    }

    /// Validate that `lower` and `upper` are 4-byte aligned and `lower <= upper`
    /// (disabled regions with `lower == 0 && upper == 0` are always valid).
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), MpuError> {
        if !self.attributes.enabled && self.lower == 0 && self.upper == 0 {
            return Ok(());
        }
        if (self.lower & (RANGE_ALIGNMENT - 1)) != 0
            || (self.upper & (RANGE_ALIGNMENT - 1)) != 0
            || self.lower > self.upper
        {
            return Err(MpuError::InvalidRange);
        }
        Ok(())
    }
}

/// Configure G4MH MPU `channel` (`0..=31`) via `MPIDX`, `MPLAN`, `MPUAN`,
/// `MPATN`, and `MPRC`, followed by `syncp`.
///
/// Sets bit `channel` in `MPRC` (`SR1, 5`) when `region.attributes.enabled` is
/// `true`, or clears it when `false`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Modifying an active MPU
/// region while `MPM.MPE == 1` may immediately trigger an `MDP` or `MIP`
/// memory protection exception if the active code or stack falls outside
/// permitted regions.
#[inline]
pub unsafe fn configure_region(channel: u8, region: &MpuRegion) -> Result<(), MpuError> {
    if channel >= MAX_CHANNELS {
        return Err(MpuError::InvalidChannel);
    }
    region.validate()?;
    let channel_bit = 1u32 << channel;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        write_sr::<{ sr::id::MPIDX }>(u32::from(channel));
        write_sr::<{ sr::id::MPLAN }>(region.lower);
        write_sr::<{ sr::id::MPUAN }>(region.upper);
        write_sr::<{ sr::id::MPATN }>(region.attributes.encode());
        let mprc = read_sr::<{ sr::id::MPRC }>();
        let next_mprc = if region.attributes.enabled {
            mprc | channel_bit
        } else {
            mprc & !channel_bit
        };
        write_sr::<{ sr::id::MPRC }>(next_mprc);
    }
    syncp();
    unsafe { crate::restore(irq) };
    Ok(())
}

/// Disable G4MH MPU `channel` (`0..=31`) by clearing `MPATN` via `MPIDX` and
/// clearing bit `channel` in `MPRC` (`SR1, 5`), followed by `syncp`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Must not disable a region
/// required by currently executing supervisor or user code while `MPM.MPE == 1`.
#[inline]
pub unsafe fn disable_region(channel: u8) -> Result<(), MpuError> {
    if channel >= MAX_CHANNELS {
        return Err(MpuError::InvalidChannel);
    }
    let channel_bit = 1u32 << channel;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        write_sr::<{ sr::id::MPIDX }>(u32::from(channel));
        write_sr::<{ sr::id::MPATN }>(0);
        let mprc = read_sr::<{ sr::id::MPRC }>();
        write_sr::<{ sr::id::MPRC }>(mprc & !channel_bit);
    }
    syncp();
    unsafe { crate::restore(irq) };
    Ok(())
}

/// Enable the RH850 G4MH MPU by setting `MPM.MPE` (and optionally `MPM.SVP`
/// for supervisor-mode protection) and issuing `synci`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Valid MPU regions covering
/// executing code, stack, and exception vectors must be configured before
/// enabling supervisor protection.
#[inline]
pub unsafe fn enable(supervisor_protect: bool) {
    unsafe {
        let mut mpm = read_sr::<{ sr::id::MPM }>();
        mpm |= MPM_MPE_MASK;
        if supervisor_protect {
            mpm |= MPM_SVP_MASK;
        } else {
            mpm &= !MPM_SVP_MASK;
        }
        write_sr::<{ sr::id::MPM }>(mpm);
    }
    synci();
}

/// Disable the RH850 G4MH MPU by clearing `MPM.MPE` and issuing `synci`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`). Disabling the MPU removes
/// hardware memory partitioning.
#[inline]
pub unsafe fn disable() {
    unsafe {
        let mpm = read_sr::<{ sr::id::MPM }>();
        write_sr::<{ sr::id::MPM }>(mpm & !MPM_MPE_MASK);
    }
    synci();
}

/// Return `true` if `MPM.MPE` (MPU Enable) is currently set.
///
/// # Safety
/// Reads `MPM` (`SR0, 5`) via `stsr`.
#[inline(always)]
pub unsafe fn is_enabled() -> bool {
    (unsafe { read_sr::<{ sr::id::MPM }>() } & MPM_MPE_MASK) != 0
}

/// Read the `MPRC` (`SR1, 5`) region enable bitmask.
///
/// # Safety
/// Reads `MPRC` (`SR1, 5`) via `stsr`.
#[inline(always)]
pub unsafe fn read_mprc() -> u32 {
    unsafe { read_sr::<{ sr::id::MPRC }>() }
}

/// Write the `MPRC` (`SR1, 5`) region enable bitmask and synchronize (`syncp`).
///
/// # Safety
/// Requires supervisor privilege (`PSW.UM == 0`).
#[inline(always)]
pub unsafe fn set_mprc(mask: u32) {
    unsafe {
        write_sr::<{ sr::id::MPRC }>(mask);
    }
    syncp();
}
