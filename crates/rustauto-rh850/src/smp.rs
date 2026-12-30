//! Multi-PE (SMP) secondary processor-element (`PE1..PE3`) release helpers and
//! Cluster RAM boot synchronization barriers for Renesas RH850/U2x (`BOOTCTRL`).

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering};

use crate::{read_sr, snooze, sr, syncm, syncp};

/// RH850/U2x Multi-PE Boot Control Register (`BOOTCTRL`, `0xFFFB_2000`).
///
/// Bits `[3:0]` release `PE0..PE3` from boot-hold state when set to `1`.
pub const BOOTCTRL: usize = 0xFFFB_2000;

/// Bitmask selecting `PE0` (bit 0).
pub const MASK_PE0: u8 = 1 << 0;
/// Bitmask selecting `PE1` (bit 1).
pub const MASK_PE1: u8 = 1 << 1;
/// Bitmask selecting `PE2` (bit 2).
pub const MASK_PE2: u8 = 1 << 2;
/// Bitmask selecting `PE3` (bit 3).
pub const MASK_PE3: u8 = 1 << 3;
/// Bitmask selecting all secondary PEs (`PE1..PE3`).
pub const MASK_ALL_SECONDARY: u8 = MASK_PE1 | MASK_PE2 | MASK_PE3;
/// Bitmask selecting all Processor Elements (`PE0..PE3`).
pub const MASK_ALL_PES: u8 = MASK_PE0 | MASK_ALL_SECONDARY;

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

/// Error returned by [`SyncBarrier`] synchronization operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierError {
    /// The expected PE bitmask is empty (`0`) or selects bits outside `PE0..PE3`.
    InvalidMask,
    /// The calling PE's bit is not set in `expected_mask`.
    PeNotInMask(PeId),
    /// Timed out waiting for peer PEs to arrive at the barrier.
    Timeout {
        /// Bitmask of expected PEs (`1 << pe`) that had not arrived when `max_spins` elapsed.
        missing_mask: u8,
    },
}

/// Multi-PE boot and phase synchronization barrier for Renesas RH850/U2x (`PE0..PE3`).
///
/// Tracks arrived PEs using an atomic bitmask, enforces global Cluster RAM
/// visibility with `syncm` before publishing arrival and after release, and
/// issues `snooze` spin-wait hints to reduce bus contention while polling.
///
/// # Linker Placement (`CLUSTER_RAM`)
///
/// On RH850/U2x (`bsp/rh850-u2x/memory.x`), the default `.bss` section is
/// mapped to private per-PE `LOCAL_RAM`, so each PE observes a separate copy.
/// Shared `SyncBarrier` statics **must** be placed in `.shared_bss` inside
/// `CLUSTER_RAM` so all PEs synchronize on the same physical address:
///
/// ```text
/// #[unsafe(link_section = ".shared_bss")]
/// static BOOT_BARRIER: SyncBarrier = SyncBarrier::new();
/// ```
///
/// `SyncBarrier::new()` is zero-initialized, matching `.shared_bss` (`NOLOAD`).
pub struct SyncBarrier {
    arrived: AtomicU32,
    generation: AtomicU32,
}

impl SyncBarrier {
    /// Create a new, zero-initialized [`SyncBarrier`] with no PEs arrived.
    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            arrived: AtomicU32::new(0),
            generation: AtomicU32::new(0),
        }
    }

    /// Return the current barrier phase generation counter.
    #[inline(always)]
    pub fn generation(&self) -> u32 {
        self.generation.load(Ordering::Acquire)
    }

    /// Return the bitmask of PEs that have currently arrived at this barrier.
    #[inline(always)]
    pub fn arrived_mask(&self) -> u8 {
        (self.arrived.load(Ordering::Acquire) & u32::from(MASK_ALL_PES)) as u8
    }

    /// Clear all recorded PE arrivals and advance the barrier generation so
    /// the barrier can be reused for a subsequent synchronization phase without
    /// stranding peer PEs still polling the previous phase.
    #[inline]
    pub fn reset(&self) {
        syncm();
        self.arrived.store(0, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
        syncm();
    }

    /// Record `pe`'s arrival and spin (with `snooze` hints) until every PE in
    /// `expected_mask` has arrived.
    ///
    /// Returns [`BarrierError::InvalidMask`] if `expected_mask` is `0` or has
    /// bits set outside [`MASK_ALL_PES`], or [`BarrierError::PeNotInMask`] if
    /// `pe` is not included in `expected_mask`.
    #[inline]
    pub fn arrive_and_wait(&self, pe: PeId, expected_mask: u8) -> Result<(), BarrierError> {
        let (expected, bit) = validate_mask_and_pe(pe, expected_mask)?;
        syncm();
        let phase = self.generation.load(Ordering::Acquire);
        let prev = self.arrived.fetch_or(bit, Ordering::AcqRel);
        syncm();

        let mut arrived = prev | bit;
        while (arrived & expected) != expected && self.generation.load(Ordering::Acquire) == phase {
            spin_hint();
            arrived = self.arrived.load(Ordering::Acquire);
        }
        syncm();
        Ok(())
    }

    /// Record `pe`'s arrival and spin (with `snooze` hints) up to `max_spins`
    /// iterations waiting for every PE in `expected_mask` to arrive.
    ///
    /// If all expected PEs have already arrived when `pe` publishes its bit,
    /// this method returns `Ok(())` immediately even when `max_spins == 0`.
    /// Otherwise, if the spin budget expires before all peer PEs arrive,
    /// returns [`BarrierError::Timeout`] with `missing_mask` identifying the
    /// PEs that have not yet arrived.
    #[inline]
    pub fn wait_with_timeout(
        &self,
        pe: PeId,
        expected_mask: u8,
        max_spins: u32,
    ) -> Result<(), BarrierError> {
        let (expected, bit) = validate_mask_and_pe(pe, expected_mask)?;
        syncm();
        let phase = self.generation.load(Ordering::Acquire);
        let prev = self.arrived.fetch_or(bit, Ordering::AcqRel);
        syncm();

        let mut arrived = prev | bit;
        if (arrived & expected) == expected || self.generation.load(Ordering::Acquire) != phase {
            syncm();
            return Ok(());
        }

        let mut spins = 0u32;
        while spins < max_spins {
            spin_hint();
            if self.generation.load(Ordering::Acquire) != phase {
                syncm();
                return Ok(());
            }
            arrived = self.arrived.load(Ordering::Acquire);
            if (arrived & expected) == expected {
                syncm();
                return Ok(());
            }
            spins += 1;
        }

        let missing_mask = (expected & !arrived) as u8;
        Err(BarrierError::Timeout { missing_mask })
    }
}

impl Default for SyncBarrier {
    #[inline(always)]
    fn default() -> Self {
        Self::new()
    }
}

#[inline(always)]
fn spin_hint() {
    // SAFETY: `snooze` is a low-power pipeline pause hint used inside SMP
    // spin-wait loops to reduce shared Cluster RAM bus contention.
    unsafe { snooze() };
}

#[inline(always)]
const fn validate_mask_and_pe(pe: PeId, expected_mask: u8) -> Result<(u32, u32), BarrierError> {
    if expected_mask == 0 || (expected_mask & !MASK_ALL_PES) != 0 {
        return Err(BarrierError::InvalidMask);
    }
    let bit = pe.bit_mask();
    if (expected_mask & bit) == 0 {
        return Err(BarrierError::PeNotInMask(pe));
    }
    Ok((expected_mask as u32, bit as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_pe_barrier_completes_immediately() {
        let barrier = SyncBarrier::new();
        assert_eq!(barrier.arrived_mask(), 0);
        assert_eq!(barrier.wait_with_timeout(PeId::Pe0, MASK_PE0, 0), Ok(()));
        assert_eq!(barrier.arrived_mask(), MASK_PE0);
        assert_eq!(barrier.arrive_and_wait(PeId::Pe0, MASK_PE0), Ok(()));
    }

    #[test]
    fn multi_pe_partial_arrival_times_out_then_completes() {
        let barrier = SyncBarrier::new();
        let mask = MASK_PE0 | MASK_PE1 | MASK_PE2;

        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe0, mask, 4),
            Err(BarrierError::Timeout {
                missing_mask: MASK_PE1 | MASK_PE2,
            })
        );
        assert_eq!(barrier.arrived_mask(), MASK_PE0);

        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe1, mask, 2),
            Err(BarrierError::Timeout {
                missing_mask: MASK_PE2,
            })
        );
        assert_eq!(barrier.arrived_mask(), MASK_PE0 | MASK_PE1);

        // Final peer PE arrives and completes immediately even with max_spins == 0.
        assert_eq!(barrier.wait_with_timeout(PeId::Pe2, mask, 0), Ok(()));
        assert_eq!(barrier.arrived_mask(), mask);

        // Subsequent reset clears arrival state for reuse.
        barrier.reset();
        assert_eq!(barrier.arrived_mask(), 0);
        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe0, mask, 0),
            Err(BarrierError::Timeout {
                missing_mask: MASK_PE1 | MASK_PE2,
            })
        );
    }

    #[test]
    fn invalid_and_empty_masks_are_rejected() {
        let barrier = SyncBarrier::default();
        assert_eq!(
            barrier.arrive_and_wait(PeId::Pe0, 0),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe0, 0, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe0, 0x10, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe0, 0xFF, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(PeId::Pe3, MASK_PE0 | MASK_PE1, 10),
            Err(BarrierError::PeNotInMask(PeId::Pe3))
        );
        assert_eq!(barrier.arrived_mask(), 0);
    }
}
