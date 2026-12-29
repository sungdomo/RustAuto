//! Typed Error Control Module (`ECM`) driver for Renesas RH850/U2x.
//!
//! Configures Master/Checker error source status (`MESSTRn`/`CESSTRn`/`ESSTCn`),
//! fault reactions (`MICFGn` maskable interrupt, `NMICFGn` NMI/FEINT, `IRCFGn`
//! internal reset, `EMKn` mask), error-pin state (`ESTS`/`ECLR`), and key-code
//! write protection (`ECMKCPROT`).

use core::marker::PhantomData;
use core::ptr::{read_volatile, write_volatile};

use crate::{syncm, syncp};

/// Base address of the RH850/U2x Error Control Module (`ECM`, `0xFFD2_0000`).
pub const ECM_BASE: usize = 0xFFD2_0000;
/// `ECMKCPROT` Key-Code Protection Register (`0xFFD2_0000`).
pub const ECM_KCPROT: usize = ECM_BASE;
/// Base address of Master Error Source Status Registers `ECMMESSTR0..3` (`+0x0010`).
pub const ECM_MESSTR0: usize = ECM_BASE + 0x0010;
/// Base address of Checker Error Source Status Registers `ECMCESSTR0..3` (`+0x0020`).
pub const ECM_CESSTR0: usize = ECM_BASE + 0x0020;
/// Base address of Error Source Status Clear Registers `ECMESSTC0..3` (`+0x0030`).
pub const ECM_ESSTC0: usize = ECM_BASE + 0x0030;
/// Base address of Maskable Interrupt Config Registers `ECMMICFG0..3` (`+0x0040`).
pub const ECM_MICFG0: usize = ECM_BASE + 0x0040;
/// Base address of Non-Maskable Interrupt Config Registers `ECMNMICFG0..3` (`+0x0050`).
pub const ECM_NMICFG0: usize = ECM_BASE + 0x0050;
/// Base address of Internal Reset Config Registers `ECMIRCFG0..3` (`+0x0060`).
pub const ECM_IRCFG0: usize = ECM_BASE + 0x0060;
/// Base address of Error Mask Registers `ECMEMK0..3` (`+0x0070`).
pub const ECM_EMK0: usize = ECM_BASE + 0x0070;
/// Error Pin Configuration Register `ECMEPCFG` (`+0x0080`).
pub const ECM_EPCFG: usize = ECM_BASE + 0x0080;
/// Error Pin Clear Register `ECMECLR` (`+0x0084`).
pub const ECM_ECLR: usize = ECM_BASE + 0x0084;
/// Error Pin Status Register `ECMESTS` (`+0x0088`).
pub const ECM_ESTS: usize = ECM_BASE + 0x0088;
/// Base address of Pseudo Error Trigger Registers `ECMETRG0..3` (`+0x0090`).
pub const ECM_ETRG0: usize = ECM_BASE + 0x0090;

/// Key-code value enabling writes to protected ECM registers (`0xA5A5_A501`).
pub const ECMKCPROT_ENABLE_WRITE: u32 = 0xA5A5_A501;
/// Key-code value disabling writes to protected ECM registers (`0xA5A5_A500`).
pub const ECMKCPROT_DISABLE_WRITE: u32 = 0xA5A5_A500;

/// `ECMESTS` bit 0: `1` indicates the external error output pin is active.
pub const ESTS_ERROR_PIN_ACTIVE_MASK: u32 = 1 << 0;

/// Number of 32-bit error source register banks (`0..=3`, 128 sources total).
pub const NUM_ERROR_BANKS: u8 = 4;
/// Total number of ECM error sources (`0..=127`).
pub const MAX_ERROR_SOURCES: u16 = (NUM_ERROR_BANKS as u16) * 32;

/// Error returned by RH850/U2x ECM configuration or status helpers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EcmError {
    /// Error source index (`0..=127`) or bank (`0..=3`) is out of hardware range.
    InvalidSource,
}

/// Fault reaction configuration for a single RH850/U2x ECM error source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultReaction {
    /// Route fault to maskable interrupt (`ECMMICFGn`).
    pub maskable_interrupt: bool,
    /// Route fault to non-maskable interrupt / FEINT (`ECMNMICFGn`).
    pub non_maskable_interrupt: bool,
    /// Route fault to internal reset (`ECMIRCFGn`).
    pub internal_reset: bool,
    /// Mask the error source (`ECMEMKn = 1` suppresses reaction).
    pub masked: bool,
}

impl FaultReaction {
    /// No active reaction, unmasked.
    pub const NONE: Self = Self {
        maskable_interrupt: false,
        non_maskable_interrupt: false,
        internal_reset: false,
        masked: false,
    };

    /// Route fault to maskable interrupt (`EIINT`).
    pub const INTERRUPT: Self = Self {
        maskable_interrupt: true,
        non_maskable_interrupt: false,
        internal_reset: false,
        masked: false,
    };

    /// Route fault to non-maskable interrupt (`FEINT` / NMI).
    pub const NMI: Self = Self {
        maskable_interrupt: false,
        non_maskable_interrupt: true,
        internal_reset: false,
        masked: false,
    };

    /// Route fault to internal chip reset.
    pub const INTERNAL_RESET: Self = Self {
        maskable_interrupt: false,
        non_maskable_interrupt: false,
        internal_reset: true,
        masked: false,
    };

    /// Suppress all reactions for this fault source (`ECMEMKn = 1`).
    pub const MASKED: Self = Self {
        maskable_interrupt: false,
        non_maskable_interrupt: false,
        internal_reset: false,
        masked: true,
    };
}

/// Resolve an ECM error `source` (`0..=127`) into `(bank_index, bit_mask)`.
#[inline(always)]
pub const fn source_bank_and_mask(source: u16) -> Result<(usize, u32), EcmError> {
    if source >= MAX_ERROR_SOURCES {
        return Err(EcmError::InvalidSource);
    }
    let bank = (source / 32) as usize;
    let bit = (source % 32) as u32;
    Ok((bank, 1u32 << bit))
}

/// Update a single bit `mask` in `reg_val` according to `set`.
#[inline(always)]
const fn update_bit(reg_val: u32, mask: u32, set: bool) -> u32 {
    if set { reg_val | mask } else { reg_val & !mask }
}

/// Scoped RAII guard that unlocks ECM write protection via `ECMKCPROT` on entry
/// and re-locks it on drop.
///
/// This type is `!Send` and `!Sync` so that an ECM write-enable acquired on one
/// PE cannot be transferred to another.
#[must_use = "dropping the guard immediately re-locks ECMKCPROT"]
pub struct EcmWriteGuard {
    _not_send: PhantomData<*mut ()>,
}

impl EcmWriteGuard {
    /// Unlock ECM write protection via `ECMKCPROT` and return a guard that
    /// re-locks it when dropped.
    ///
    /// # Safety
    /// Requires RH850/U2x silicon and supervisor privilege.
    #[inline]
    pub unsafe fn unlock() -> Self {
        unsafe {
            write_volatile(ECM_KCPROT as *mut u32, ECMKCPROT_ENABLE_WRITE);
        }
        syncm();
        syncp();
        Self {
            _not_send: PhantomData,
        }
    }
}

impl Drop for EcmWriteGuard {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: The guard was constructed via `EcmWriteGuard::unlock`.
        unsafe {
            write_volatile(ECM_KCPROT as *mut u32, ECMKCPROT_DISABLE_WRITE);
        }
        syncm();
        syncp();
    }
}

/// Execute closure `f` with `ECMKCPROT` unlocked, re-locking it when `f`
/// returns or unwinds.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn with_write_enabled<R>(f: impl FnOnce() -> R) -> R {
    let _guard = unsafe { EcmWriteGuard::unlock() };
    f()
}

/// Configure interrupt, NMI, internal reset, and mask reactions for ECM error
/// `source` (`0..=127`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn configure_fault_reaction(
    source: u16,
    reaction: FaultReaction,
) -> Result<(), EcmError> {
    let (bank, mask) = source_bank_and_mask(source)?;
    let offset = bank * 4;
    let micfg = (ECM_MICFG0 + offset) as *mut u32;
    let nmicfg = (ECM_NMICFG0 + offset) as *mut u32;
    let ircfg = (ECM_IRCFG0 + offset) as *mut u32;
    let emk = (ECM_EMK0 + offset) as *mut u32;

    unsafe {
        with_write_enabled(|| {
            write_volatile(
                micfg,
                update_bit(read_volatile(micfg), mask, reaction.maskable_interrupt),
            );
            write_volatile(
                nmicfg,
                update_bit(read_volatile(nmicfg), mask, reaction.non_maskable_interrupt),
            );
            write_volatile(
                ircfg,
                update_bit(read_volatile(ircfg), mask, reaction.internal_reset),
            );
            write_volatile(emk, update_bit(read_volatile(emk), mask, reaction.masked));
        });
    }
    Ok(())
}

/// Read Master ECM error source status register `ECMMESSTR<bank>` (`0..=3`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn read_master_status(bank: u8) -> Result<u32, EcmError> {
    if bank >= NUM_ERROR_BANKS {
        return Err(EcmError::InvalidSource);
    }
    Ok(unsafe { read_volatile((ECM_MESSTR0 + (bank as usize) * 4) as *const u32) })
}

/// Read Checker ECM error source status register `ECMCESSTR<bank>` (`0..=3`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn read_checker_status(bank: u8) -> Result<u32, EcmError> {
    if bank >= NUM_ERROR_BANKS {
        return Err(EcmError::InvalidSource);
    }
    Ok(unsafe { read_volatile((ECM_CESSTR0 + (bank as usize) * 4) as *const u32) })
}

/// Clear a latched error flag for `source` (`0..=127`) via `ECMESSTC<bank>`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn clear_fault(source: u16) -> Result<(), EcmError> {
    let (bank, mask) = source_bank_and_mask(source)?;
    let esstc = (ECM_ESSTC0 + bank * 4) as *mut u32;
    unsafe {
        with_write_enabled(|| {
            write_volatile(esstc, mask);
        });
    }
    Ok(())
}

/// Return `true` if the external ECM error output pin is currently asserted (`ECMESTS.bit0 == 1`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline(always)]
pub unsafe fn is_error_pin_active() -> bool {
    (unsafe { read_volatile(ECM_ESTS as *const u32) } & ESTS_ERROR_PIN_ACTIVE_MASK) != 0
}

/// Request clearing of the external ECM error output pin via `ECMECLR`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn clear_error_pin() {
    unsafe {
        with_write_enabled(|| {
            write_volatile(ECM_ECLR as *mut u32, ESTS_ERROR_PIN_ACTIVE_MASK);
        });
    }
}

/// Trigger a pseudo-error on `source` (`0..=127`) via `ECMETRG<bank>` for
/// safety-mechanism diagnostics.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege. Triggering a pseudo-error
/// will invoke whatever interrupt, NMI, or reset reaction is configured for
/// `source`.
#[inline]
pub unsafe fn trigger_pseudo_error(source: u16) -> Result<(), EcmError> {
    let (bank, mask) = source_bank_and_mask(source)?;
    let etrg = (ECM_ETRG0 + bank * 4) as *mut u32;
    unsafe {
        with_write_enabled(|| {
            write_volatile(etrg, mask);
        });
    }
    Ok(())
}
