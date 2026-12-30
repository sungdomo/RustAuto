//! Multi-PE (SMP) secondary processor-element (`PE1..PE3`) release helpers for
//! Renesas RH850/U2x (`BOOTCTRL`).

use core::ptr::{read_volatile, write_volatile};

use crate::{read_sr, sr, syncm, syncp};

/// RH850/U2x Multi-PE Boot Control Register (`BOOTCTRL`, `0xFFFB_2000`).
///
/// Bits `[3:0]` release `PE0..PE3` from boot-hold state when set to `1`.
pub const BOOTCTRL: usize = 0xFFFB_2000;

/// Bitmask selecting `PE1` (bit 1).
pub const MASK_PE1: u8 = 1 << 1;
/// Bitmask selecting `PE2` (bit 2).
pub const MASK_PE2: u8 = 1 << 2;
/// Bitmask selecting `PE3` (bit 3).
pub const MASK_PE3: u8 = 1 << 3;
/// Bitmask selecting all secondary PEs (`PE1..PE3`).
pub const MASK_ALL_SECONDARY: u8 = MASK_PE1 | MASK_PE2 | MASK_PE3;

/// RH850/U2x Processor Element identifier (`PE0..PE3`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeId {
    /// Processor Element 0 (primary boot PE).
    Pe0 = 0,
    /// Processor Element 1.
    Pe1 = 1,
    /// Processor Element 2.
    Pe2 = 2,
    /// Processor Element 3.
    Pe3 = 3,
}

impl PeId {
    /// Convert a raw PE index (`0..=3`) into a [`PeId`].
    #[inline(always)]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Pe0),
            1 => Some(Self::Pe1),
            2 => Some(Self::Pe2),
            3 => Some(Self::Pe3),
            _ => None,
        }
    }

    /// Return the single-bit mask (`1 << pe`) for this PE in `BOOTCTRL`.
    #[inline(always)]
    pub const fn bit_mask(self) -> u8 {
        1u8 << (self as u8)
    }
}

/// Read the current core's Processor Element ID (`PEID`, `SR0, 2`, low 3 bits).
///
/// # Safety
/// Executes `stsr 0, dst, 2`, which requires supervisor privilege on RH850 cores.
#[inline(always)]
pub unsafe fn current_pe_id() -> u8 {
    (unsafe { read_sr::<{ sr::id::PEID }>() } & 0x7) as u8
}

/// Return `true` if `pe` is currently marked released in `BOOTCTRL`.
///
/// # Safety
/// Requires RH850/U2x silicon with valid access to `BOOTCTRL`.
#[inline(always)]
pub unsafe fn is_pe_released(pe: PeId) -> bool {
    let val = unsafe { read_volatile(BOOTCTRL as *const u32) };
    (val & u32::from(pe.bit_mask())) != 0
}

/// Release a single Processor Element (`pe`) by setting its bit in `BOOTCTRL`.
///
/// # Safety
/// The targeted PE must be physically present on the RH850/U2x derivative and
/// the reset vector / startup code (`bsp/rh850-u2x/start.s`) must be ready to
/// initialize that PE's Local RAM, stack, and `rust_main_pe*` entry point.
#[inline]
pub unsafe fn release_pe(pe: PeId) {
    let reg = BOOTCTRL as *mut u32;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(reg);
        write_volatile(reg, cur | u32::from(pe.bit_mask()));
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Release all secondary Processor Elements (`PE1..PE3`) selected by `pe_mask`
/// in a single `BOOTCTRL` update.
///
/// Bit 0 (`PE0`) and bits above bit 3 are ignored.
///
/// # Safety
/// Every PE selected in `pe_mask` must be physically present on the target
/// RH850/U2x derivative and ready to execute `_start` concurrently.
#[inline]
pub unsafe fn release_secondary_pes(pe_mask: u8) {
    let bits = u32::from(pe_mask & MASK_ALL_SECONDARY);
    if bits == 0 {
        return;
    }
    let reg = BOOTCTRL as *mut u32;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(reg);
        write_volatile(reg, cur | bits);
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}
