//! Typed Window Watchdog Timer A (`WDTA0`..`WDTA3`) control helpers for Renesas RH850/U2x.
//!
//! On RH850/U2x silicon, `WDTA` timers started automatically by option bytes
//! cannot be stopped by software; firmware services them by writing the trigger
//! code `0xAC` to `WDTA_WDTE` (or the varying-code sequence to `WDTA_EVAC`)
//! and optionally configuring `WDTA_MD` before the first trigger.

use core::ptr::{read_volatile, write_volatile};

use crate::syncp;

/// Base address of `WDTA0` on RH850/U2x (`0xFF9A_0000`).
pub const WDTA0_BASE: usize = 0xFF9A_0000;
/// Byte stride between consecutive `WDTA` channels (`0x1000`).
pub const WDTA_STRIDE: usize = 0x1000;

/// Offset of `WDTAnWDTE` (8-bit enable/trigger register, `+0x00`).
pub const OFFSET_WDTE: usize = 0x00;
/// Offset of `WDTAnEVAC` (8-bit varying-code trigger register, `+0x04`).
pub const OFFSET_EVAC: usize = 0x04;
/// Offset of `WDTAnREF` (8-bit varying-code reference register, `+0x08`).
pub const OFFSET_REF: usize = 0x08;
/// Offset of `WDTAnMD` (8-bit mode register, `+0x0C`).
pub const OFFSET_MD: usize = 0x0C;

/// Fixed trigger code written to `WDTAnWDTE` (`0xAC`) to start or service the watchdog.
pub const WDTE_TRIGGER_CODE: u8 = 0xAC;

/// Default `WDTAnMD` mode value selecting the longest overflow interval (`2^16 / f_WDTA`)
/// with a 100% open window and reset on error (`0x7F`).
pub const MD_MAX_WINDOW_RESET: u8 = 0x7F;

/// RH850/U2x Window Watchdog Timer A channel identifier (`WDTA0..WDTA3`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// Watchdog channel 0 (`PE0` / system default).
    Wdta0 = 0,
    /// Watchdog channel 1 (`PE1`).
    Wdta1 = 1,
    /// Watchdog channel 2 (`PE2`).
    Wdta2 = 2,
    /// Watchdog channel 3 (`PE3`).
    Wdta3 = 3,
}

impl Channel {
    /// Return the MMIO base address of this `WDTA` channel.
    #[inline(always)]
    pub const fn base_addr(self) -> usize {
        WDTA0_BASE + (self as usize) * WDTA_STRIDE
    }
}

/// Compute the RH850 `WDTAnEVAC` varying-code trigger byte from a `WDTAnREF` value.
#[inline(always)]
pub const fn encode_varying_trigger(ref_val: u8) -> u8 {
    WDTE_TRIGGER_CODE.wrapping_sub(ref_val)
}

/// Configure `WDTAnMD` for `channel`.
///
/// On RH850/U2x hardware, `WDTAnMD` can only be modified once before the first
/// trigger after reset.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to write `WDTAnMD`.
#[inline]
pub unsafe fn configure_mode(channel: Channel, mode: u8) {
    let md = (channel.base_addr() + OFFSET_MD) as *mut u8;
    unsafe {
        write_volatile(md, mode);
    }
    syncp();
}

/// Service (or start) `channel` using the fixed trigger code (`0xAC`) on `WDTAnWDTE`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege. Servicing outside the
/// configured open window triggers a watchdog error (NMI or reset).
#[inline]
pub unsafe fn service(channel: Channel) {
    let wdte = (channel.base_addr() + OFFSET_WDTE) as *mut u8;
    unsafe {
        write_volatile(wdte, WDTE_TRIGGER_CODE);
    }
    syncp();
}

/// Service `channel` in Varying Activation Code (VAC) mode by reading `WDTAnREF`
/// and writing `0xACu8.wrapping_sub(ref_val)` to `WDTAnEVAC`.
///
/// # Safety
/// Requires RH850/U2x silicon configured for VAC mode and supervisor privilege.
#[inline]
pub unsafe fn service_varying(channel: Channel) {
    let ref_reg = (channel.base_addr() + OFFSET_REF) as *const u8;
    let evac = (channel.base_addr() + OFFSET_EVAC) as *mut u8;
    unsafe {
        let ref_val = read_volatile(ref_reg);
        write_volatile(evac, encode_varying_trigger(ref_val));
    }
    syncp();
}

/// Perform initial boot-time watchdog setup on `WDTA0` (configure maximum open
/// window and issue the first `0xAC` service trigger).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege. Intended for early
/// Flash startup before `rust_main` takes over periodic watchdog servicing.
#[inline]
pub unsafe fn service_boot_watchdog() {
    unsafe {
        configure_mode(Channel::Wdta0, MD_MAX_WINDOW_RESET);
        service(Channel::Wdta0);
    }
}
