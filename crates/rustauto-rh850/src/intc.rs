//! Interrupt Controller (`INTC1` / `INTC2`) driver for Renesas RH850/U2x
//! (`RH850G4MH` / `U2A` / `U2B`).
//!
//! Provides volatile MMIO accessors with explicit `syncm`/`syncp` memory
//! barriers for configuring channel priority (`EIP`), mask (`EIMK`), pending
//! request flag (`EIRF`), vector dispatch mode (`EITB`), and PE binding
//! (`EIBD`), alongside the [`crate::rh850_eiint_vector!`] compile-time
//! `.eiint_table` registration macro.
//!
//! # Channel Map
//! - `0..=31`: `INTC1` (PE-local channels, self-view at `0xFFFC_0000`).
//! - `32..=1023`: `INTC2` (shared peripheral channels, base `0xFFF8_0000`).
//!
//! # Priority Convention
//! On RH850, `EIP = 0` is the **highest** priority and `EIP = 15` is the
//! **lowest** priority.

use core::ptr::{read_volatile, write_volatile};

use crate::smp::PeId;
use crate::{syncm, syncp};

/// Base address of the calling PE's self-mapped `INTC1` bank (`0xFFFC_0000`).
pub const INTC1_SELF_BASE: usize = 0xFFFC_0000;
/// Base address of `PE0`'s global `INTC1` bank (`0xFFFC_4000`).
pub const INTC1_PE0_BASE: usize = 0xFFFC_4000;
/// Byte stride between per-PE global `INTC1` banks (`0x4000`).
pub const INTC1_PE_STRIDE: usize = 0x4000;
/// Base address of the shared peripheral `INTC2` bank (`0xFFF8_0000`).
pub const INTC2_BASE: usize = 0xFFF8_0000;

/// Offset of `EIBD0..31` within an `INTC1` bank (`+0x0100`).
pub const INTC1_EIBD_OFFSET: usize = 0x0100;
/// Offset of `EIBD0..1023` within `INTC2` (`+0x2000`; channel 32 is at `+0x2080`).
pub const INTC2_EIBD_OFFSET: usize = 0x2000;

/// Maximum `INTC1` (PE-local) channel index (`31`).
pub const INTC1_MAX_CHANNEL: u16 = 31;
/// Minimum `INTC2` (shared peripheral) channel index (`32`).
pub const INTC2_MIN_CHANNEL: u16 = 32;
/// Maximum `INTC2` channel index on RH850/U2B (`1023`).
pub const INTC2_MAX_CHANNEL: u16 = 1023;
/// Number of entries in the default `.eiint_table` (`1024`, channels `0..=1023`).
pub const EIINT_TABLE_LEN: usize = 1024;
/// Maximum `EIC.EIP` priority value (`15`, lowest priority; `0` is highest).
pub const MAX_PRIORITY: u8 = 15;

/// `EIC.EIP[3:0]` (bits `[3:0]`): Interrupt Priority (`0` = highest, `15` = lowest).
pub const EIC_EIP_MASK: u16 = 0x000F;
/// `EIC.EITB` (bit `6`): Vector Method (`0` = direct branch, `1` = `INTBP` table reference).
pub const EIC_EITB_MASK: u16 = 1 << 6;
/// `EIC.EIMK` (bit `7`): Interrupt Mask (`0` = enabled/unmasked, `1` = disabled/masked).
pub const EIC_EIMK_MASK: u16 = 1 << 7;
/// `EIC.EIRF` (bit `12`): Interrupt Request Flag (`1` = pending; writable to trigger/clear).
pub const EIC_EIRF_MASK: u16 = 1 << 12;
/// `EIC.EICT` (bit `15`): Interrupt Detection Type (`0` = edge, `1` = level).
pub const EIC_EICT_MASK: u16 = 1 << 15;

/// `EIBD.PEID[2:0]` (bits `[2:0]`): Target Processor Element ID (`PE0..PE3`).
pub const EIBD_PEID_MASK: u32 = 0x0000_0007;
/// Bit shift of `EIBD.GPID[2:0]` (bits `[10:8]`): Guest Processor ID.
pub const EIBD_GPID_SHIFT: u32 = 8;
/// Bit mask of `EIBD.GPID[2:0]` (`0x7 << 8`).
pub const EIBD_GPID_MASK: u32 = 0x7 << EIBD_GPID_SHIFT;
/// `EIBD.GM` (bit `15`): Guest Mode Binding (`0` = Host, `1` = Guest).
pub const EIBD_GM_MASK: u32 = 1 << 15;

/// Handle to a 16-bit RH850 Interrupt Control (`EICn`) MMIO register.
///
/// Mirrors TriCore's `SrcReg` handle idiom while using
/// byte-safe low-byte accesses for control updates and atomic `set1`/`clr1`
/// instructions on RH850 targets for `EIRF` so asynchronously latched requests
/// are never clobbered.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EicReg {
    addr: usize,
}

impl EicReg {
    /// Construct a new [`EicReg`] handle for the 2-byte-aligned MMIO address `addr`.
    ///
    /// # Panics
    /// Panics if `addr` is not 2-byte aligned.
    #[inline(always)]
    pub const fn new(addr: usize) -> Self {
        assert!(
            addr.is_multiple_of(2),
            "EIC register address must be 2-byte aligned"
        );
        Self { addr }
    }

    /// Construct an [`EicReg`] handle for `EIC<channel>` (`0..=1023`, self-view
    /// for `INTC1` channels `0..=31` and shared `INTC2` for `32..=1023`).
    ///
    /// # Panics
    /// Panics if `channel > 1023`.
    #[inline(always)]
    pub const fn from_channel(channel: u16) -> Self {
        Self::new(eic_addr(channel))
    }

    /// Construct an [`EicReg`] handle for a specific PE's global `INTC1`
    /// `EIC<channel>` register (`0..=31`).
    ///
    /// # Panics
    /// Panics if `channel > 31`.
    #[inline(always)]
    pub const fn for_pe_channel(pe: PeId, channel: u16) -> Self {
        Self::new(intc1_pe_eic_addr(pe, channel))
    }

    /// Return the raw MMIO byte address of this `EICn` register.
    #[inline(always)]
    pub const fn addr(self) -> usize {
        self.addr
    }

    /// Return a mutable pointer to this 16-bit `EICn` register.
    #[inline(always)]
    pub const fn as_mut_ptr(self) -> *mut u16 {
        self.addr as *mut u16
    }

    /// Return a const pointer to this 16-bit `EICn` register.
    #[inline(always)]
    pub const fn as_ptr(self) -> *const u16 {
        self.addr as *const u16
    }

    /// Initialize this `EICn` register with `priority` (`0..=15`) and `mode`
    /// (`EITB`), leaving the channel disabled/masked (`EIMK = 1`), preserving
    /// `EICT`, and clearing any stale `EIRF` request flag.
    ///
    /// # Panics
    /// Panics if `priority > 15`.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register and requires
    /// supervisor privilege.
    #[inline]
    pub unsafe fn init(self, priority: u8, mode: VectorMode) {
        unsafe { configure_at(self.addr, priority, mode, true) };
    }

    /// Unmask (enable) this interrupt channel (`EIMK = 0`) using a byte-safe
    /// low-byte access that leaves `EIRF` in the high byte untouched.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register and the
    /// corresponding vector entry must be configured before unmasking.
    #[inline]
    pub unsafe fn enable(self) {
        unsafe { enable_at(self.addr) };
    }

    /// Mask (disable) this interrupt channel (`EIMK = 1`) using a byte-safe
    /// low-byte access that leaves `EIRF` in the high byte untouched.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn disable(self) {
        unsafe { disable_at(self.addr) };
    }

    /// Return `true` if this interrupt channel is currently enabled/unmasked
    /// (`EIMK == 0`).
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn is_enabled(self) -> bool {
        !unsafe { is_masked_at(self.addr) }
    }

    /// Set the pending interrupt request flag (`EIRF = 1`) to trigger a
    /// software EIINT request.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register; if unmasked
    /// and EI interrupts are enabled, the registered handler may execute
    /// immediately.
    #[inline]
    pub unsafe fn set_request(self) {
        unsafe { set_pending_at(self.addr) };
    }

    /// Clear the pending interrupt request flag (`EIRF = 0`).
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn clear_request(self) {
        unsafe { clear_pending_at(self.addr) };
    }

    /// Return `true` if this interrupt channel currently has a pending request
    /// (`EIRF == 1`).
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn is_pending(self) -> bool {
        unsafe { is_pending_at(self.addr) }
    }

    /// Update `EIP` (`0..=15`) using a byte-safe low-byte access that leaves
    /// `EIRF` in the high byte untouched.
    ///
    /// # Panics
    /// Panics if `priority > 15`.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn set_priority(self, priority: u8) {
        unsafe { set_priority_at(self.addr, priority) };
    }

    /// Update `EITB` (vector dispatch mode) using a byte-safe low-byte access
    /// that leaves `EIRF` in the high byte untouched.
    ///
    /// # Safety
    /// `self` must reference a valid RH850 `EICn` MMIO register.
    #[inline]
    pub unsafe fn set_vector_mode(self, mode: VectorMode) {
        unsafe { set_vector_mode_at(self.addr, mode) };
    }
}

/// RH850 EIINT vector dispatch method (`EIC.EITB`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorMode {
    /// Direct vector method (`EITB = 0`): branches to `EBASE + 0x100 + priority * 0x10`.
    Direct = 0,
    /// Table reference method (`EITB = 1`): loads 32-bit handler address from `INTBP + channel * 4`.
    TableReference = 1,
}

/// Return `true` if `channel` belongs to `INTC1` (`0..=31`).
#[inline(always)]
pub const fn is_intc1_channel(channel: u16) -> bool {
    channel <= INTC1_MAX_CHANNEL
}

/// Return `true` if `channel` belongs to `INTC2` (`32..=1023`).
#[inline(always)]
pub const fn is_intc2_channel(channel: u16) -> bool {
    channel >= INTC2_MIN_CHANNEL && channel <= INTC2_MAX_CHANNEL
}

/// Return the MMIO address of the 16-bit `EIC<channel>` register (self-view for `INTC1`
/// channels `0..=31`, shared `INTC2` for channels `32..=1023`).
///
/// # Panics
/// Panics if `channel > 1023`.
#[inline(always)]
pub const fn eic_addr(channel: u16) -> usize {
    assert!(
        channel <= INTC2_MAX_CHANNEL,
        "RH850 INTC channel must be in 0..=1023"
    );
    if is_intc1_channel(channel) {
        INTC1_SELF_BASE + (channel as usize) * 2
    } else {
        INTC2_BASE + (channel as usize) * 2
    }
}

/// Return the global MMIO address of a specific PE's `INTC1` `EIC<channel>` register
/// (`channel` in `0..=31`).
///
/// # Panics
/// Panics if `channel > 31`.
#[inline(always)]
pub const fn intc1_pe_eic_addr(pe: PeId, channel: u16) -> usize {
    assert!(
        channel <= INTC1_MAX_CHANNEL,
        "INTC1 channel must be in 0..=31"
    );
    INTC1_PE0_BASE + (pe as usize) * INTC1_PE_STRIDE + (channel as usize) * 2
}

/// Return the MMIO address of the 32-bit `EIBD<channel>` bind register (`0..=1023`).
///
/// # Panics
/// Panics if `channel > 1023`.
#[inline(always)]
pub const fn eibd_addr(channel: u16) -> usize {
    assert!(
        channel <= INTC2_MAX_CHANNEL,
        "RH850 INTC channel must be in 0..=1023"
    );
    if is_intc1_channel(channel) {
        INTC1_SELF_BASE + INTC1_EIBD_OFFSET + (channel as usize) * 4
    } else {
        INTC2_BASE + INTC2_EIBD_OFFSET + (channel as usize) * 4
    }
}

/// Encode a 16-bit `EIC` register value from `priority` (`0..=15`, `0` = highest),
/// `mode` (`EITB`), and `masked` (`EIMK`).
///
/// # Panics
/// Panics if `priority > 15`.
#[inline(always)]
pub const fn encode_eic(priority: u8, mode: VectorMode, masked: bool) -> u16 {
    assert!(
        priority <= MAX_PRIORITY,
        "RH850 EIP priority must be in 0..=15"
    );
    let mut val = (priority as u16) & EIC_EIP_MASK;
    if matches!(mode, VectorMode::TableReference) {
        val |= EIC_EITB_MASK;
    }
    if masked {
        val |= EIC_EIMK_MASK;
    }
    val
}

/// Decode `EIP` (`0..=15`) from a raw 16-bit `EIC` register value.
#[inline(always)]
pub const fn decode_priority(eic: u16) -> u8 {
    (eic & EIC_EIP_MASK) as u8
}

/// Decode `EITB` vector dispatch mode from a raw 16-bit `EIC` register value.
#[inline(always)]
pub const fn decode_vector_mode(eic: u16) -> VectorMode {
    if (eic & EIC_EITB_MASK) != 0 {
        VectorMode::TableReference
    } else {
        VectorMode::Direct
    }
}

/// Return `true` if `EIMK` (masked/disabled) is set in a raw `EIC` value.
#[inline(always)]
pub const fn is_masked_raw(eic: u16) -> bool {
    (eic & EIC_EIMK_MASK) != 0
}

/// Return `true` if `EIRF` (pending request) is set in a raw `EIC` value.
#[inline(always)]
pub const fn is_pending_raw(eic: u16) -> bool {
    (eic & EIC_EIRF_MASK) != 0
}

/// Encode a 32-bit host-mode `EIBD` value binding a channel to `pe`.
#[inline(always)]
pub const fn encode_eibd(pe: PeId) -> u32 {
    (pe as u32) & EIBD_PEID_MASK
}

/// Encode a 32-bit guest-mode `EIBD` value binding a channel to `pe` and `gpid` (`0..=7`).
///
/// # Panics
/// Panics if `gpid > 7`.
#[inline(always)]
pub const fn encode_eibd_guest(pe: PeId, gpid: u8) -> u32 {
    assert!(gpid <= 7, "RH850 EIBD GPID must be in 0..=7");
    EIBD_GM_MASK | (((gpid as u32) << EIBD_GPID_SHIFT) & EIBD_GPID_MASK) | encode_eibd(pe)
}

/// Decode the target [`PeId`] from a raw 32-bit `EIBD` value.
#[inline(always)]
pub const fn decode_eibd_pe(eibd: u32) -> Option<PeId> {
    PeId::from_index((eibd & EIBD_PEID_MASK) as u8)
}

/// Configure a 16-bit `EIC` register at `addr` with `priority` (`0..=15`),
/// `mode` (`EITB`), and `masked` (`EIMK`), preserving `EICT` and clearing `EIRF`.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register and
/// requires supervisor privilege.
#[inline]
pub unsafe fn configure_at(addr: usize, priority: u8, mode: VectorMode, masked: bool) {
    let ptr = addr as *mut u16;
    let encoded = encode_eic(priority, mode, masked);
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(ptr) & EIC_EICT_MASK;
        write_volatile(ptr, cur | encoded);
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Update `EIP` (`0..=15`) in the low byte of the `EIC` register at `addr`
/// using an 8-bit volatile access so bit 12 (`EIRF`) in the high byte stays
/// untouched.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn set_priority_at(addr: usize, priority: u8) {
    assert!(
        priority <= MAX_PRIORITY,
        "RH850 EIP priority must be in 0..=15"
    );
    let ptr = addr as *mut u8;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(ptr);
        write_volatile(ptr, (cur & !(EIC_EIP_MASK as u8)) | priority);
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Update `EITB` (vector dispatch mode) in the low byte of the `EIC` register
/// at `addr` using an 8-bit volatile access so bit 12 (`EIRF`) in the high
/// byte stays untouched.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn set_vector_mode_at(addr: usize, mode: VectorMode) {
    let ptr = addr as *mut u8;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(ptr);
        let next = match mode {
            VectorMode::Direct => cur & !(EIC_EITB_MASK as u8),
            VectorMode::TableReference => cur | (EIC_EITB_MASK as u8),
        };
        write_volatile(ptr, next);
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Unmask (enable) the interrupt at `EIC` register `addr` (`EIMK = 0`) using
/// an 8-bit volatile access to the low byte so bit 12 (`EIRF`) in the high
/// byte stays untouched.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register and
/// the corresponding vector entry must be configured before unmasking.
#[inline]
pub unsafe fn enable_at(addr: usize) {
    let ptr = addr as *mut u8;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(ptr);
        write_volatile(ptr, cur & !(EIC_EIMK_MASK as u8));
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Mask (disable) the interrupt at `EIC` register `addr` (`EIMK = 1`) using
/// an 8-bit volatile access to the low byte so bit 12 (`EIRF`) in the high
/// byte stays untouched.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn disable_at(addr: usize) {
    let ptr = addr as *mut u8;
    let irq = unsafe { crate::disable_and_save() };
    unsafe {
        let cur = read_volatile(ptr);
        write_volatile(ptr, cur | (EIC_EIMK_MASK as u8));
    }
    syncm();
    syncp();
    unsafe { crate::restore(irq) };
}

/// Return `true` if `EIMK == 1` (masked) at `EIC` register `addr`.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn is_masked_at(addr: usize) -> bool {
    is_masked_raw(unsafe { read_volatile(addr as *const u16) })
}

/// Set the pending interrupt request flag (`EIRF = 1`, bit 12 / high-byte bit 4)
/// at `EIC` register `addr` to trigger a software EIINT request.
///
/// Uses the atomic RH850 `set1` bit-manipulation instruction on RH850 targets
/// and an explicit high-byte volatile update on host unit tests.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register; if
/// unmasked and EI interrupts are enabled, the registered handler may execute
/// immediately.
#[inline]
pub unsafe fn set_pending_at(addr: usize) {
    #[cfg(target_arch = "rh850")]
    unsafe {
        core::arch::asm!(
            "set1 4, 1[{addr}]",
            addr = in(reg) addr,
            options(nostack),
        );
    }
    #[cfg(not(target_arch = "rh850"))]
    unsafe {
        let hi_ptr = (addr + 1) as *mut u8;
        let cur = read_volatile(hi_ptr);
        write_volatile(hi_ptr, cur | ((EIC_EIRF_MASK >> 8) as u8));
    }
    syncm();
    syncp();
}

/// Clear the pending interrupt request flag (`EIRF = 0`, bit 12 / high-byte bit 4)
/// at `EIC` register `addr`.
///
/// Uses the atomic RH850 `clr1` bit-manipulation instruction on RH850 targets
/// and an explicit high-byte volatile update on host unit tests.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn clear_pending_at(addr: usize) {
    #[cfg(target_arch = "rh850")]
    unsafe {
        core::arch::asm!(
            "clr1 4, 1[{addr}]",
            addr = in(reg) addr,
            options(nostack),
        );
    }
    #[cfg(not(target_arch = "rh850"))]
    unsafe {
        let hi_ptr = (addr + 1) as *mut u8;
        let cur = read_volatile(hi_ptr);
        write_volatile(hi_ptr, cur & !((EIC_EIRF_MASK >> 8) as u8));
    }
    syncm();
    syncp();
}

/// Return `true` if `EIRF == 1` (pending) at `EIC` register `addr`.
///
/// # Safety
/// `addr` must point to a valid, 2-byte-aligned RH850 `EICn` MMIO register.
#[inline]
pub unsafe fn is_pending_at(addr: usize) -> bool {
    is_pending_raw(unsafe { read_volatile(addr as *const u16) })
}

/// Write `EIBD` at `addr` to bind an interrupt channel to `pe` in host mode.
///
/// # Safety
/// `addr` must point to a valid, 4-byte-aligned RH850 `EIBDn` MMIO register.
#[inline]
pub unsafe fn bind_pe_at(addr: usize, pe: PeId) {
    let ptr = addr as *mut u32;
    unsafe {
        write_volatile(ptr, encode_eibd(pe));
    }
    syncm();
    syncp();
}

/// Read the raw 32-bit `EIBD` register at `addr`.
///
/// # Safety
/// `addr` must point to a valid, 4-byte-aligned RH850 `EIBDn` MMIO register.
#[inline]
pub unsafe fn read_eibd_at(addr: usize) -> u32 {
    unsafe { read_volatile(addr as *const u32) }
}

/// Configure `EIC<channel>` (`0..=1023`) with `priority` (`0..=15`), `mode`, and `masked`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege to write `INTC1`/`INTC2`.
#[inline]
pub unsafe fn configure(channel: u16, priority: u8, mode: VectorMode, masked: bool) {
    unsafe { configure_at(eic_addr(channel), priority, mode, masked) };
}

/// Set the priority (`EIP`, `0..=15`) of `channel` (`0..=1023`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn set_priority(channel: u16, priority: u8) {
    unsafe { set_priority_at(eic_addr(channel), priority) };
}

/// Set the vector dispatch mode (`EITB`) of `channel` (`0..=1023`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn set_vector_mode(channel: u16, mode: VectorMode) {
    unsafe { set_vector_mode_at(eic_addr(channel), mode) };
}

/// Unmask (enable) `channel` (`0..=1023`, sets `EIMK = 0`).
///
/// # Safety
/// Requires RH850/U2x silicon, supervisor privilege, and a configured handler
/// for `channel`.
#[inline]
pub unsafe fn enable(channel: u16) {
    unsafe { enable_at(eic_addr(channel)) };
}

/// Mask (disable) `channel` (`0..=1023`, sets `EIMK = 1`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn disable(channel: u16) {
    unsafe { disable_at(eic_addr(channel)) };
}

/// Return `true` if `channel` (`0..=1023`) is currently masked (`EIMK == 1`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn is_masked(channel: u16) -> bool {
    unsafe { is_masked_at(eic_addr(channel)) }
}

/// Raise a software interrupt request (`EIRF = 1`) on `channel` (`0..=1023`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege; if unmasked and EI
/// interrupts are enabled, the registered ISR may execute immediately.
#[inline]
pub unsafe fn set_pending(channel: u16) {
    unsafe { set_pending_at(eic_addr(channel)) };
}

/// Clear a pending interrupt request (`EIRF = 0`) on `channel` (`0..=1023`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn clear_pending(channel: u16) {
    unsafe { clear_pending_at(eic_addr(channel)) };
}

/// Return `true` if `channel` (`0..=1023`) currently has a pending request (`EIRF == 1`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn is_pending(channel: u16) -> bool {
    unsafe { is_pending_at(eic_addr(channel)) }
}

/// Bind `channel` (`0..=1023`) to Processor Element `pe` via `EIBD<channel>`.
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege; the channel should be
/// masked while changing PE binding.
#[inline]
pub unsafe fn bind_pe(channel: u16, pe: PeId) {
    unsafe { bind_pe_at(eibd_addr(channel), pe) };
}

/// Read the raw 32-bit `EIBD<channel>` binding register (`0..=1023`).
///
/// # Safety
/// Requires RH850/U2x silicon and supervisor privilege.
#[inline]
pub unsafe fn read_eibd(channel: u16) -> u32 {
    unsafe { read_eibd_at(eibd_addr(channel)) }
}

/// Mask `channel`, bind it to `pe` via `EIBD`, configure `priority` and `mode`,
/// and unmask `channel` in a single safe sequence.
///
/// # Safety
/// Requires RH850/U2x silicon, supervisor privilege, and a registered handler for
/// `channel` (in `.eiint_table` when `mode == VectorMode::TableReference`).
#[inline]
pub unsafe fn configure_and_bind(channel: u16, priority: u8, mode: VectorMode, pe: PeId) {
    unsafe {
        disable(channel);
        bind_pe(channel, pe);
        configure(channel, priority, mode, false);
    }
}

/// Bind an EIINT handler symbol to a specific channel index (`0..=1023`) in
/// `.eiint_table` (`INTBP` table-reference mode).
///
/// Overrides the weak `_eiint_ch<channel>_handler` symbol emitted by
/// `bsp/common/rh850_vectors.inc` with a zero-overhead global symbol alias so
/// `.eiint_table[channel]` directly holds the handler's 32-bit entry address.
///
/// # Forms
/// - `rh850_eiint_vector!(32 => my_isr_trampoline);` — binds an `extern "C" fn()`
///   or `unsafe extern "C" fn()` ISR trampoline (such as one generated by
///   [`crate::rh850_ei_nested_isr!`] or [`crate::rh850_ei_fxu_isr!`]).
/// - `rh850_eiint_vector!(native, 32 => my_native_ei_isr);` — binds a native
///   `unsafe extern "rh850-interrupt-ei" fn()` directly.
///
/// # Safety
/// - `$channel` must be an integer literal in `0..=1023` (enforced at compile time).
/// - `$handler` must be a valid EI-level interrupt entry point that preserves
///   all interrupted context and exits via `eiret` (never unwinding).
#[macro_export]
macro_rules! rh850_eiint_vector {
    ($channel:literal => $handler:path $(,)?) => {
        const _: () = {
            assert!(
                ($channel as usize) < $crate::intc::EIINT_TABLE_LEN,
                "RH850 EIINT channel must be in 0..=1023"
            );
            let _: unsafe extern "C" fn() = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".globl _eiint_ch",
                stringify!($channel),
                "_handler\n",
                ".set _eiint_ch",
                stringify!($channel),
                "_handler, {handler}\n",
            ),
            handler = sym $handler,
        );
    };
    (native, $channel:literal => $handler:path $(,)?) => {
        const _: () = {
            assert!(
                ($channel as usize) < $crate::intc::EIINT_TABLE_LEN,
                "RH850 EIINT channel must be in 0..=1023"
            );
            let _: unsafe extern "rh850-interrupt-ei" fn() = $handler;
        };
        core::arch::global_asm!(
            concat!(
                ".globl _eiint_ch",
                stringify!($channel),
                "_handler\n",
                ".set _eiint_ch",
                stringify!($channel),
                "_handler, {handler}\n",
            ),
            handler = sym $handler,
        );
    };
}
