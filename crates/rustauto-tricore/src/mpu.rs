//! Typed Memory Protection Unit (MPU) driver for Infineon TriCore TC1.6.2 / TC1.8
//! (AURIX TC3xx / TC4xx).
//!
//! Configures Data Protection Ranges (`DPR0..DPR17`), Code Protection Ranges
//! (`CPR0..CPR9`), Protection Register Sets (`DPRE_0..3`, `DPWE_0..3`,
//! `CPXE_0..3`), `PSW.PRS`, and `SYSCON.PROTEN`.

use crate::{csfr, isync, mfcr, mtcr};

/// `SYSCON.PROTEN` / `CORECON.PROTEN` bit mask (bit 1): enables memory protection.
pub const SYSCON_PROTEN_MASK: u32 = 1 << 1;

/// `PSW.PRS` bitfield shift (bits `[13:12]` select protection register set `0..=3`).
pub const PSW_PRS_SHIFT: u32 = 12;

/// `PSW.PRS` bitfield mask (bits `[13:12]` plus bit `15` for extended PRS).
pub const PSW_PRS_MASK: u32 = (0b11 << PSW_PRS_SHIFT) | (1 << 15);

/// Number of TriCore Data Protection Ranges (`DPR0..DPR17`).
pub const MAX_DATA_RANGES: u8 = 18;

/// Number of TriCore Code Protection Ranges (`CPR0..CPR9`).
pub const MAX_CODE_RANGES: u8 = 10;

/// Bitmask covering all 18 valid data protection range enable bits (`DPRE`/`DPWE`).
pub const DATA_RANGE_ENABLE_MASK: u32 = (1 << 18) - 1;

/// Bitmask covering all 10 valid code protection range enable bits (`CPXE`).
pub const CODE_RANGE_ENABLE_MASK: u32 = (1 << 10) - 1;

/// Required byte alignment for TriCore `DPRn_L`/`DPRn_U` and `CPRn_L`/`CPRn_U` bounds (8 bytes).
pub const RANGE_ALIGNMENT: u32 = 8;

/// Error returned when validating or applying a TriCore MPU configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MpuError {
    /// Range bounds are not 8-byte aligned or `lower >= upper` for an enabled range.
    InvalidRange,
    /// Data range (`0..=17`) or code range (`0..=9`) index is out of hardware bounds.
    InvalidIndex,
    /// Protection set index (`0..=3`) is out of hardware bounds.
    InvalidProtectionSet,
}

/// Half-open `[lower, upper)` memory address range for a TriCore `DPR` or `CPR` entry.
///
/// TriCore hardware checks `lower <= addr < upper` with 8-byte boundary granularity.
/// A `(0, 0)` range ([`MemoryRange::DISABLED`]) matches no addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryRange {
    /// Inclusive 8-byte aligned lower bound written to `DPRn_L` / `CPRn_L`.
    pub lower: u32,
    /// Exclusive 8-byte aligned upper bound written to `DPRn_U` / `CPRn_U`.
    pub upper: u32,
}

impl MemoryRange {
    /// Empty disabled range `(0, 0)` that matches no memory accesses.
    pub const DISABLED: Self = Self { lower: 0, upper: 0 };

    /// Construct a new half-open `[lower, upper)` range.
    #[inline(always)]
    pub const fn new(lower: u32, upper: u32) -> Self {
        Self { lower, upper }
    }

    /// Construct and validate a non-empty half-open `[start, end_exclusive)`
    /// memory range with 8-byte aligned bounds.
    ///
    /// Returns [`MpuError::InvalidRange`] if either bound is not 8-byte aligned
    /// or if `start >= end_exclusive`.
    #[inline(always)]
    pub const fn from_half_open(start: u32, end_exclusive: u32) -> Result<Self, MpuError> {
        if (start & (RANGE_ALIGNMENT - 1)) != 0
            || (end_exclusive & (RANGE_ALIGNMENT - 1)) != 0
            || start >= end_exclusive
        {
            return Err(MpuError::InvalidRange);
        }
        Ok(Self {
            lower: start,
            upper: end_exclusive,
        })
    }

    /// Validate that bounds are 8-byte aligned and either `(0, 0)` or `lower < upper`.
    #[inline(always)]
    pub const fn validate(&self) -> Result<(), MpuError> {
        if self.lower == 0 && self.upper == 0 {
            return Ok(());
        }
        if (self.lower & (RANGE_ALIGNMENT - 1)) != 0
            || (self.upper & (RANGE_ALIGNMENT - 1)) != 0
            || self.lower >= self.upper
        {
            return Err(MpuError::InvalidRange);
        }
        Ok(())
    }
}

/// TriCore Protection Register Set (`0..=3`), selected by `PSW.PRS[13:12]`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtectionSet {
    /// Protection Register Set 0 (default supervisor/boot set).
    Set0 = 0,
    /// Protection Register Set 1.
    Set1 = 1,
    /// Protection Register Set 2.
    Set2 = 2,
    /// Protection Register Set 3.
    Set3 = 3,
}

impl ProtectionSet {
    /// Convert a raw protection set index (`0..=3`) into a [`ProtectionSet`].
    #[inline(always)]
    pub const fn from_index(index: u8) -> Result<Self, MpuError> {
        match index {
            0 => Ok(Self::Set0),
            1 => Ok(Self::Set1),
            2 => Ok(Self::Set2),
            3 => Ok(Self::Set3),
            _ => Err(MpuError::InvalidProtectionSet),
        }
    }

    /// Encode this protection set into its `PSW.PRS[13:12]` bit position.
    #[inline(always)]
    pub const fn encode_psw_bits(self) -> u32 {
        ((self as u32) & 0b11) << PSW_PRS_SHIFT
    }
}

/// Permission bitmasks for a single TriCore Protection Register Set (`DPRE`, `DPWE`, `CPXE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtectionSetConfig {
    /// Bitmask of enabled Data Protection Read ranges (`DPR0..DPR17`, bits `[17:0]`).
    pub read_mask: u32,
    /// Bitmask of enabled Data Protection Write ranges (`DPR0..DPR17`, bits `[17:0]`).
    pub write_mask: u32,
    /// Bitmask of enabled Code Protection Execute ranges (`CPR0..CPR9`, bits `[9:0]`).
    pub exec_mask: u32,
}

impl ProtectionSetConfig {
    /// Empty protection set permitting no data reads, data writes, or code fetches.
    pub const EMPTY: Self = Self {
        read_mask: 0,
        write_mask: 0,
        exec_mask: 0,
    };

    /// Create a new [`ProtectionSetConfig`] with explicit raw bitmasks.
    #[inline(always)]
    pub const fn new(read_mask: u32, write_mask: u32, exec_mask: u32) -> Self {
        Self {
            read_mask: read_mask & DATA_RANGE_ENABLE_MASK,
            write_mask: write_mask & DATA_RANGE_ENABLE_MASK,
            exec_mask: exec_mask & CODE_RANGE_ENABLE_MASK,
        }
    }

    /// Enable data read access for data range `index` (`0..=17`).
    #[inline(always)]
    pub const fn with_data_read(mut self, index: u8) -> Result<Self, MpuError> {
        if index >= MAX_DATA_RANGES {
            return Err(MpuError::InvalidIndex);
        }
        self.read_mask |= 1u32 << index;
        Ok(self)
    }

    /// Enable data write access for data range `index` (`0..=17`).
    #[inline(always)]
    pub const fn with_data_write(mut self, index: u8) -> Result<Self, MpuError> {
        if index >= MAX_DATA_RANGES {
            return Err(MpuError::InvalidIndex);
        }
        self.write_mask |= 1u32 << index;
        Ok(self)
    }

    /// Enable both data read and write access for data range `index` (`0..=17`).
    #[inline(always)]
    pub const fn with_data_rw(mut self, index: u8) -> Result<Self, MpuError> {
        if index >= MAX_DATA_RANGES {
            return Err(MpuError::InvalidIndex);
        }
        let bit = 1u32 << index;
        self.read_mask |= bit;
        self.write_mask |= bit;
        Ok(self)
    }

    /// Enable instruction fetch/execute access for code range `index` (`0..=9`).
    #[inline(always)]
    pub const fn with_code_exec(mut self, index: u8) -> Result<Self, MpuError> {
        if index >= MAX_CODE_RANGES {
            return Err(MpuError::InvalidIndex);
        }
        self.exec_mask |= 1u32 << index;
        Ok(self)
    }

    /// Return the masked 18-bit `DPRE_n` register encoding.
    #[inline(always)]
    pub const fn encode_dpre(&self) -> u32 {
        self.read_mask & DATA_RANGE_ENABLE_MASK
    }

    /// Return the masked 18-bit `DPWE_n` register encoding.
    #[inline(always)]
    pub const fn encode_dpwe(&self) -> u32 {
        self.write_mask & DATA_RANGE_ENABLE_MASK
    }

    /// Return the masked 10-bit `CPXE_n` register encoding.
    #[inline(always)]
    pub const fn encode_cpxe(&self) -> u32 {
        self.exec_mask & CODE_RANGE_ENABLE_MASK
    }
}

/// Program a Data Protection Range pair (`DPR<index>_L`, `DPR<index>_U`) and issue `isync`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.IO == 0b10`). Modifying an active data
/// protection range while `SYSCON.PROTEN == 1` may immediately trigger a
/// Class-1 Memory Protection trap if the current stack or data falls outside
/// permitted ranges.
#[inline]
pub unsafe fn set_data_range(index: u8, range: MemoryRange) -> Result<(), MpuError> {
    range.validate()?;
    unsafe {
        match index {
            0 => {
                mtcr::<{ csfr::DPR0_L }>(range.lower);
                mtcr::<{ csfr::DPR0_U }>(range.upper);
            }
            1 => {
                mtcr::<{ csfr::DPR1_L }>(range.lower);
                mtcr::<{ csfr::DPR1_U }>(range.upper);
            }
            2 => {
                mtcr::<{ csfr::DPR2_L }>(range.lower);
                mtcr::<{ csfr::DPR2_U }>(range.upper);
            }
            3 => {
                mtcr::<{ csfr::DPR3_L }>(range.lower);
                mtcr::<{ csfr::DPR3_U }>(range.upper);
            }
            4 => {
                mtcr::<{ csfr::DPR4_L }>(range.lower);
                mtcr::<{ csfr::DPR4_U }>(range.upper);
            }
            5 => {
                mtcr::<{ csfr::DPR5_L }>(range.lower);
                mtcr::<{ csfr::DPR5_U }>(range.upper);
            }
            6 => {
                mtcr::<{ csfr::DPR6_L }>(range.lower);
                mtcr::<{ csfr::DPR6_U }>(range.upper);
            }
            7 => {
                mtcr::<{ csfr::DPR7_L }>(range.lower);
                mtcr::<{ csfr::DPR7_U }>(range.upper);
            }
            8 => {
                mtcr::<{ csfr::DPR8_L }>(range.lower);
                mtcr::<{ csfr::DPR8_U }>(range.upper);
            }
            9 => {
                mtcr::<{ csfr::DPR9_L }>(range.lower);
                mtcr::<{ csfr::DPR9_U }>(range.upper);
            }
            10 => {
                mtcr::<{ csfr::DPR10_L }>(range.lower);
                mtcr::<{ csfr::DPR10_U }>(range.upper);
            }
            11 => {
                mtcr::<{ csfr::DPR11_L }>(range.lower);
                mtcr::<{ csfr::DPR11_U }>(range.upper);
            }
            12 => {
                mtcr::<{ csfr::DPR12_L }>(range.lower);
                mtcr::<{ csfr::DPR12_U }>(range.upper);
            }
            13 => {
                mtcr::<{ csfr::DPR13_L }>(range.lower);
                mtcr::<{ csfr::DPR13_U }>(range.upper);
            }
            14 => {
                mtcr::<{ csfr::DPR14_L }>(range.lower);
                mtcr::<{ csfr::DPR14_U }>(range.upper);
            }
            15 => {
                mtcr::<{ csfr::DPR15_L }>(range.lower);
                mtcr::<{ csfr::DPR15_U }>(range.upper);
            }
            16 => {
                mtcr::<{ csfr::DPR16_L }>(range.lower);
                mtcr::<{ csfr::DPR16_U }>(range.upper);
            }
            17 => {
                mtcr::<{ csfr::DPR17_L }>(range.lower);
                mtcr::<{ csfr::DPR17_U }>(range.upper);
            }
            _ => return Err(MpuError::InvalidIndex),
        }
    }
    isync();
    Ok(())
}

/// Program a Code Protection Range pair (`CPR<index>_L`, `CPR<index>_U`) and issue `isync`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.IO == 0b10`). Modifying an active code
/// protection range while `SYSCON.PROTEN == 1` may immediately trigger a
/// Class-1 Memory Protection trap if the executing instruction stream falls
/// outside permitted ranges.
#[inline]
pub unsafe fn set_code_range(index: u8, range: MemoryRange) -> Result<(), MpuError> {
    range.validate()?;
    unsafe {
        match index {
            0 => {
                mtcr::<{ csfr::CPR0_L }>(range.lower);
                mtcr::<{ csfr::CPR0_U }>(range.upper);
            }
            1 => {
                mtcr::<{ csfr::CPR1_L }>(range.lower);
                mtcr::<{ csfr::CPR1_U }>(range.upper);
            }
            2 => {
                mtcr::<{ csfr::CPR2_L }>(range.lower);
                mtcr::<{ csfr::CPR2_U }>(range.upper);
            }
            3 => {
                mtcr::<{ csfr::CPR3_L }>(range.lower);
                mtcr::<{ csfr::CPR3_U }>(range.upper);
            }
            4 => {
                mtcr::<{ csfr::CPR4_L }>(range.lower);
                mtcr::<{ csfr::CPR4_U }>(range.upper);
            }
            5 => {
                mtcr::<{ csfr::CPR5_L }>(range.lower);
                mtcr::<{ csfr::CPR5_U }>(range.upper);
            }
            6 => {
                mtcr::<{ csfr::CPR6_L }>(range.lower);
                mtcr::<{ csfr::CPR6_U }>(range.upper);
            }
            7 => {
                mtcr::<{ csfr::CPR7_L }>(range.lower);
                mtcr::<{ csfr::CPR7_U }>(range.upper);
            }
            8 => {
                mtcr::<{ csfr::CPR8_L }>(range.lower);
                mtcr::<{ csfr::CPR8_U }>(range.upper);
            }
            9 => {
                mtcr::<{ csfr::CPR9_L }>(range.lower);
                mtcr::<{ csfr::CPR9_U }>(range.upper);
            }
            _ => return Err(MpuError::InvalidIndex),
        }
    }
    isync();
    Ok(())
}

/// Configure the read, write, and execute permission masks (`DPRE_n`, `DPWE_n`,
/// `CPXE_n`) for protection register `set` and issue `isync`.
///
/// # Safety
/// Requires supervisor privilege (`PSW.IO == 0b10`). Updating the currently
/// active protection set while `SYSCON.PROTEN == 1` must preserve access to
/// the executing code, stack, and CSA regions.
#[inline]
pub unsafe fn configure_protection_set(set: ProtectionSet, config: &ProtectionSetConfig) {
    let dpre = config.encode_dpre();
    let dpwe = config.encode_dpwe();
    let cpxe = config.encode_cpxe();
    unsafe {
        match set {
            ProtectionSet::Set0 => {
                mtcr::<{ csfr::DPRE_0 }>(dpre);
                mtcr::<{ csfr::DPWE_0 }>(dpwe);
                mtcr::<{ csfr::CPXE_0 }>(cpxe);
            }
            ProtectionSet::Set1 => {
                mtcr::<{ csfr::DPRE_1 }>(dpre);
                mtcr::<{ csfr::DPWE_1 }>(dpwe);
                mtcr::<{ csfr::CPXE_1 }>(cpxe);
            }
            ProtectionSet::Set2 => {
                mtcr::<{ csfr::DPRE_2 }>(dpre);
                mtcr::<{ csfr::DPWE_2 }>(dpwe);
                mtcr::<{ csfr::CPXE_2 }>(cpxe);
            }
            ProtectionSet::Set3 => {
                mtcr::<{ csfr::DPRE_3 }>(dpre);
                mtcr::<{ csfr::DPWE_3 }>(dpwe);
                mtcr::<{ csfr::CPXE_3 }>(cpxe);
            }
        }
    }
    isync();
}

/// Select the active Protection Register Set in `PSW.PRS[13:12]` and issue `isync`.
///
/// # Safety
/// Requires supervisor privilege. The target protection set must permit the
/// current code, stack, and CSA accesses when `SYSCON.PROTEN == 1`.
#[inline]
pub unsafe fn select_protection_set(set: ProtectionSet) {
    unsafe {
        let psw = mfcr::<{ csfr::PSW }>();
        mtcr::<{ csfr::PSW }>((psw & !PSW_PRS_MASK) | set.encode_psw_bits());
    }
    isync();
}

#[inline]
unsafe fn with_syscon_write_unlocked<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(not(target_feature = "tc18"))]
    {
        let raw_core = (unsafe { mfcr::<{ csfr::CORE_ID }>() } & 0x7) as u8;
        let cpu = if raw_core > crate::endinit::tc3xx::MAX_CPU_INDEX {
            0
        } else {
            raw_core
        };
        unsafe { crate::endinit::tc3xx::with_cpu_endinit_unlocked(cpu, f) }
    }
    #[cfg(target_feature = "tc18")]
    {
        f()
    }
}

/// Enable the TriCore Memory Protection Unit by setting `SYSCON.PROTEN = 1`
/// and issuing `isync` (wrapped in CPU `ENDINIT` unlock/lock on TC1.6.2).
///
/// # Safety
/// Requires supervisor privilege. The active protection set (`PSW.PRS`) must
/// already have valid `DPR`/`CPR` ranges and permission masks covering the
/// current code, stack, CSA, and vector table before enabling protection.
#[inline]
pub unsafe fn enable() {
    unsafe {
        with_syscon_write_unlocked(|| {
            let syscon = mfcr::<{ csfr::SYSCON }>();
            mtcr::<{ csfr::SYSCON }>(syscon | SYSCON_PROTEN_MASK);
        });
    }
    isync();
}

/// Disable the TriCore Memory Protection Unit by clearing `SYSCON.PROTEN = 0`
/// and issuing `isync` (wrapped in CPU `ENDINIT` unlock/lock on TC1.6.2).
///
/// # Safety
/// Requires supervisor privilege. Disabling memory protection removes spatial
/// isolation between software partitions.
#[inline]
pub unsafe fn disable() {
    unsafe {
        with_syscon_write_unlocked(|| {
            let syscon = mfcr::<{ csfr::SYSCON }>();
            mtcr::<{ csfr::SYSCON }>(syscon & !SYSCON_PROTEN_MASK);
        });
    }
    isync();
}

/// Return `true` if `SYSCON.PROTEN` is currently set (`1`).
///
/// # Safety
/// Reads `SYSCON` (`0xFE14`) via `mfcr`.
#[inline(always)]
pub unsafe fn is_enabled() -> bool {
    (unsafe { mfcr::<{ csfr::SYSCON }>() } & SYSCON_PROTEN_MASK) != 0
}
