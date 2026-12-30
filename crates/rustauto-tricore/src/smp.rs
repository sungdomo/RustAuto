//! Multi-core (SMP) secondary-core release helpers and boot synchronization
//! barriers for AURIX TC3xx (`SYSCON`/`PC`) and AURIX TC4xx (`BOOTCON`/`PC`).

use core::sync::atomic::{AtomicU32, Ordering};

/// TriCore CPU core identifier (`CPU0..CPU5`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreId {
    /// Core 0 (primary boot core).
    Cpu0 = 0,
    /// Core 1.
    Cpu1 = 1,
    /// Core 2.
    Cpu2 = 2,
    /// Core 3.
    Cpu3 = 3,
    /// Core 4.
    Cpu4 = 4,
    /// Core 5.
    Cpu5 = 5,
}

impl CoreId {
    /// Convert a raw core index (`0..=5`) into a [`CoreId`].
    #[inline(always)]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            0 => Some(Self::Cpu0),
            1 => Some(Self::Cpu1),
            2 => Some(Self::Cpu2),
            3 => Some(Self::Cpu3),
            4 => Some(Self::Cpu4),
            5 => Some(Self::Cpu5),
            _ => None,
        }
    }

    /// Return the single-bit mask (`1 << core`) for this core.
    #[inline(always)]
    pub const fn bit_mask(self) -> u8 {
        1u8 << (self as u8)
    }
}

/// Bitmask selecting `CPU0`.
pub const MASK_CPU0: u8 = 1 << 0;
/// Bitmask selecting `CPU1`.
pub const MASK_CPU1: u8 = 1 << 1;
/// Bitmask selecting `CPU2`.
pub const MASK_CPU2: u8 = 1 << 2;
/// Bitmask selecting `CPU3`.
pub const MASK_CPU3: u8 = 1 << 3;
/// Bitmask selecting `CPU4`.
pub const MASK_CPU4: u8 = 1 << 4;
/// Bitmask selecting `CPU5`.
pub const MASK_CPU5: u8 = 1 << 5;
/// Bitmask selecting all secondary cores (`CPU1..CPU5`).
pub const MASK_ALL_SECONDARY: u8 = MASK_CPU1 | MASK_CPU2 | MASK_CPU3 | MASK_CPU4 | MASK_CPU5;
/// Bitmask selecting all TriCore cores (`CPU0..CPU5`).
pub const MASK_ALL_CORES: u8 = MASK_CPU0 | MASK_ALL_SECONDARY;

/// Error returned by [`SyncBarrier`] synchronization operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierError {
    /// The expected core bitmask is empty (`0`) or selects bits outside `CPU0..CPU5`.
    InvalidMask,
    /// The calling core's bit is not set in `expected_mask`.
    CoreNotInMask(CoreId),
    /// Timed out waiting for peer cores to arrive at the barrier.
    Timeout {
        /// Bitmask of expected cores (`1 << core`) that had not arrived when `max_spins` elapsed.
        missing_mask: u8,
    },
}

/// Multi-core boot and phase synchronization barrier for AURIX TriCore (`CPU0..CPU5`).
///
/// Tracks arrived cores using an atomic bitmask and enforces global data
/// visibility with `dsync` before publishing arrival and after all participating
/// cores have arrived.
///
/// # Non-Cached Segment Requirement (`0x7000_xxxx` / `0xB000_xxxx`)
///
/// Shared `SyncBarrier` statics **must** reside in non-cached shared LMU/DLMU
/// RAM (e.g., `0xB000_xxxx` uncached LMU or `0x7000_xxxx` DSPR global alias)
/// so peer cores observe atomic updates immediately without stale D-cache lines.
///
/// `SyncBarrier::new()` is zero-initialized, so statics may reside directly in
/// `.bss` (such as shared LMU/DLMU RAM visible to all participating cores).
pub struct SyncBarrier {
    arrived: AtomicU32,
    generation: AtomicU32,
}

impl SyncBarrier {
    /// Create a new, zero-initialized [`SyncBarrier`] with no cores arrived.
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

    /// Return the bitmask of cores that have currently arrived at this barrier.
    #[inline(always)]
    pub fn arrived_mask(&self) -> u8 {
        (self.arrived.load(Ordering::Acquire) & u32::from(MASK_ALL_CORES)) as u8
    }

    /// Clear all recorded core arrivals and advance the barrier generation so
    /// the barrier can be reused for a subsequent synchronization phase without
    /// stranding peer cores still polling the previous phase.
    #[inline]
    pub fn reset(&self) {
        crate::dsync();
        self.arrived.store(0, Ordering::Release);
        self.generation.fetch_add(1, Ordering::Release);
        crate::dsync();
    }

    /// Record `core`'s arrival and spin until every core in `expected_mask`
    /// has arrived.
    ///
    /// Returns [`BarrierError::InvalidMask`] if `expected_mask` is `0` or has
    /// bits set outside [`MASK_ALL_CORES`], or [`BarrierError::CoreNotInMask`]
    /// if `core` is not included in `expected_mask`.
    #[inline]
    pub fn arrive_and_wait(&self, core: CoreId, expected_mask: u8) -> Result<(), BarrierError> {
        let (expected, bit) = validate_mask_and_core(core, expected_mask)?;
        crate::dsync();
        let phase = self.generation.load(Ordering::Acquire);
        let prev = self.arrived.fetch_or(bit, Ordering::AcqRel);
        crate::dsync();

        let mut arrived = prev | bit;
        while (arrived & expected) != expected && self.generation.load(Ordering::Acquire) == phase {
            core::hint::spin_loop();
            arrived = self.arrived.load(Ordering::Acquire);
        }
        crate::dsync();
        Ok(())
    }

    /// Record `core`'s arrival and spin up to `max_spins` iterations waiting
    /// for every core in `expected_mask` to arrive.
    ///
    /// If all expected cores have already arrived when `core` publishes its
    /// bit, this method returns `Ok(())` immediately even when `max_spins == 0`.
    /// Otherwise, if the spin budget expires before all peer cores arrive,
    /// returns [`BarrierError::Timeout`] with `missing_mask` identifying the
    /// cores that have not yet arrived.
    #[inline]
    pub fn wait_with_timeout(
        &self,
        core: CoreId,
        expected_mask: u8,
        max_spins: u32,
    ) -> Result<(), BarrierError> {
        let (expected, bit) = validate_mask_and_core(core, expected_mask)?;
        crate::dsync();
        let phase = self.generation.load(Ordering::Acquire);
        let prev = self.arrived.fetch_or(bit, Ordering::AcqRel);
        crate::dsync();

        let mut arrived = prev | bit;
        if (arrived & expected) == expected || self.generation.load(Ordering::Acquire) != phase {
            crate::dsync();
            return Ok(());
        }

        let mut spins = 0u32;
        while spins < max_spins {
            core::hint::spin_loop();
            if self.generation.load(Ordering::Acquire) != phase {
                crate::dsync();
                return Ok(());
            }
            arrived = self.arrived.load(Ordering::Acquire);
            if (arrived & expected) == expected {
                crate::dsync();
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
const fn validate_mask_and_core(
    core: CoreId,
    expected_mask: u8,
) -> Result<(u32, u32), BarrierError> {
    if expected_mask == 0 || (expected_mask & !MASK_ALL_CORES) != 0 {
        return Err(BarrierError::InvalidMask);
    }
    let bit = core.bit_mask();
    if (expected_mask & bit) == 0 {
        return Err(BarrierError::CoreNotInMask(core));
    }
    Ok((expected_mask as u32, bit as u32))
}

/// AURIX TC3xx (`TC1.6.2`) secondary-core release helpers using `CPUx_PC` and `CPUx_SYSCON`.
pub mod tc3xx {
    use core::ptr::{read_volatile, write_volatile};

    use super::{CoreId, MASK_ALL_SECONDARY};
    use crate::{dsync, isync};

    /// Base address of `CPU0` CSFR MMIO window (`0xF881_0000`).
    pub const CPU0_CSFR_BASE: usize = 0xF881_0000;
    /// Stride between consecutive TC3xx CPU CSFR MMIO windows (`0x2_0000`).
    pub const CPU_CSFR_STRIDE: usize = 0x0002_0000;
    /// Offset of `PC` within a CPU CSFR MMIO window (`0xFE08`).
    pub const CSFR_PC_OFFSET: usize = 0xFE08;
    /// Offset of `SYSCON` within a CPU CSFR MMIO window (`0xFE14`).
    pub const CSFR_SYSCON_OFFSET: usize = 0xFE14;
    /// `SYSCON.BHALT` boot-halt bit mask (bit 24).
    pub const SYSCON_BHALT_MASK: u32 = 1 << 24;

    /// Return the MMIO base address of the CSFR window for `core`.
    #[inline(always)]
    pub const fn cpu_csfr_base(core: CoreId) -> usize {
        CPU0_CSFR_BASE + (core as usize) * CPU_CSFR_STRIDE
    }

    /// Return the MMIO address of `CPU<core>_PC`.
    #[inline(always)]
    pub const fn cpu_pc_addr(core: CoreId) -> usize {
        cpu_csfr_base(core) + CSFR_PC_OFFSET
    }

    /// Return the MMIO address of `CPU<core>_SYSCON`.
    #[inline(always)]
    pub const fn cpu_syscon_addr(core: CoreId) -> usize {
        cpu_csfr_base(core) + CSFR_SYSCON_OFFSET
    }

    /// Program `CPU<core>_PC` to `entry_addr` and clear `CPU<core>_SYSCON.BHALT`
    /// to release `core` from boot-halt state.
    ///
    /// # Safety
    /// `entry_addr` must point to valid TriCore entry code (such as `_start` or
    /// a dedicated secondary-core entry trampoline) with initialized stacks and
    /// CSA regions for `core`. Requires TC3xx silicon and supervisor privilege.
    #[inline]
    pub unsafe fn start_core(core: CoreId, entry_addr: u32) {
        let pc = cpu_pc_addr(core) as *mut u32;
        let syscon = cpu_syscon_addr(core) as *mut u32;
        unsafe {
            write_volatile(pc, entry_addr);
            dsync();
            isync();
            let val = read_volatile(syscon);
            write_volatile(syscon, val & !SYSCON_BHALT_MASK);
            dsync();
            isync();
        }
    }

    /// Release every secondary core (`CPU1..CPU5`) whose bit is set in `core_mask`,
    /// starting each at `entry_addr`.
    ///
    /// Bit 0 (`CPU0`) and bits above bit 5 are ignored.
    ///
    /// # Safety
    /// Every core selected in `core_mask` must be physically present on the
    /// target TC3xx derivative and `entry_addr` must be safe to execute
    /// concurrently on those cores.
    #[inline]
    pub unsafe fn release_secondary_cores(core_mask: u8, entry_addr: u32) {
        let mask = core_mask & MASK_ALL_SECONDARY;
        let mut idx = 1u8;
        while idx <= 5 {
            if (mask & (1u8 << idx)) != 0
                && let Some(core) = CoreId::from_index(idx)
            {
                unsafe { start_core(core, entry_addr) };
            }
            idx += 1;
        }
    }
}

/// AURIX TC4xx (`TC1.8`) secondary-core release helpers using `CPUx_PC` and `CPUx_BOOTCON`.
pub mod tc4xx {
    use core::ptr::write_volatile;

    use super::{CoreId, MASK_ALL_SECONDARY};
    use crate::{dsync, isync};

    /// Base address of `CPU0` CSFR MMIO window (`0xF881_0000`).
    pub const CPU0_CSFR_BASE: usize = 0xF881_0000;
    /// Stride between consecutive TC4xx CPU CSFR MMIO windows (`0x4_0000`).
    pub const CPU_CSFR_STRIDE: usize = 0x0004_0000;
    /// Offset of `PC` within a CPU CSFR MMIO window (`0xFE08`).
    pub const CSFR_PC_OFFSET: usize = 0xFE08;
    /// Offset of `BOOTCON` within a CPU CSFR MMIO window (`0xFE60`).
    pub const CSFR_BOOTCON_OFFSET: usize = 0xFE60;

    /// Return the MMIO base address of the CSFR window for `core`.
    #[inline(always)]
    pub const fn cpu_csfr_base(core: CoreId) -> usize {
        CPU0_CSFR_BASE + (core as usize) * CPU_CSFR_STRIDE
    }

    /// Return the MMIO address of `CPU<core>_PC` (e.g., `0xF885_FE08` for `CPU1`).
    #[inline(always)]
    pub const fn cpu_pc_addr(core: CoreId) -> usize {
        cpu_csfr_base(core) + CSFR_PC_OFFSET
    }

    /// Return the MMIO address of `CPU<core>_BOOTCON` (e.g., `0xF885_FE60` for `CPU1`).
    #[inline(always)]
    pub const fn cpu_bootcon_addr(core: CoreId) -> usize {
        cpu_csfr_base(core) + CSFR_BOOTCON_OFFSET
    }

    /// Program `CPU<core>_PC` to `entry_addr` and write `0` to `CPU<core>_BOOTCON`
    /// to release `core` from boot-halt state.
    ///
    /// # Safety
    /// `entry_addr` must point to valid TC1.8 entry code (such as `_start` or a
    /// dedicated secondary-core entry trampoline) with initialized stacks, CSA
    /// regions, and APU permissions for `core`. Requires TC4xx silicon and
    /// supervisor privilege.
    #[inline]
    pub unsafe fn start_core(core: CoreId, entry_addr: u32) {
        let pc = cpu_pc_addr(core) as *mut u32;
        let bootcon = cpu_bootcon_addr(core) as *mut u32;
        unsafe {
            write_volatile(pc, entry_addr);
            dsync();
            isync();
            write_volatile(bootcon, 0);
            dsync();
            isync();
        }
    }

    /// Release every secondary core (`CPU1..CPU5`) whose bit is set in `core_mask`,
    /// starting each at `entry_addr`.
    ///
    /// Bit 0 (`CPU0`) and bits above bit 5 are ignored.
    ///
    /// # Safety
    /// Every core selected in `core_mask` must be physically present on the
    /// target TC4xx derivative and `entry_addr` must be safe to execute
    /// concurrently on those cores.
    #[inline]
    pub unsafe fn release_secondary_cores(core_mask: u8, entry_addr: u32) {
        let mask = core_mask & MASK_ALL_SECONDARY;
        let mut idx = 1u8;
        while idx <= 5 {
            if (mask & (1u8 << idx)) != 0
                && let Some(core) = CoreId::from_index(idx)
            {
                unsafe { start_core(core, entry_addr) };
            }
            idx += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_core_barrier_completes_immediately() {
        let barrier = SyncBarrier::new();
        assert_eq!(barrier.arrived_mask(), 0);
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, MASK_CPU0, 0),
            Ok(())
        );
        assert_eq!(barrier.arrived_mask(), MASK_CPU0);
        assert_eq!(barrier.arrive_and_wait(CoreId::Cpu0, MASK_CPU0), Ok(()));
    }

    #[test]
    fn multi_core_partial_arrival_times_out_then_completes() {
        let barrier = SyncBarrier::new();
        let mask = MASK_CPU0 | MASK_CPU1 | MASK_CPU2;

        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, mask, 4),
            Err(BarrierError::Timeout {
                missing_mask: MASK_CPU1 | MASK_CPU2,
            })
        );
        assert_eq!(barrier.arrived_mask(), MASK_CPU0);

        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu1, mask, 2),
            Err(BarrierError::Timeout {
                missing_mask: MASK_CPU2,
            })
        );
        assert_eq!(barrier.arrived_mask(), MASK_CPU0 | MASK_CPU1);

        // Final peer arrives and completes immediately even with max_spins == 0.
        assert_eq!(barrier.wait_with_timeout(CoreId::Cpu2, mask, 0), Ok(()));
        assert_eq!(barrier.arrived_mask(), mask);

        // Subsequent reset clears arrival state for reuse.
        barrier.reset();
        assert_eq!(barrier.arrived_mask(), 0);
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, mask, 0),
            Err(BarrierError::Timeout {
                missing_mask: MASK_CPU1 | MASK_CPU2,
            })
        );
    }

    #[test]
    fn invalid_and_empty_masks_are_rejected() {
        let barrier = SyncBarrier::default();
        assert_eq!(
            barrier.arrive_and_wait(CoreId::Cpu0, 0),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, 0, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, 0x40, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu0, 0xFF, 10),
            Err(BarrierError::InvalidMask)
        );
        assert_eq!(
            barrier.wait_with_timeout(CoreId::Cpu3, MASK_CPU0 | MASK_CPU1, 10),
            Err(BarrierError::CoreNotInMask(CoreId::Cpu3))
        );
        assert_eq!(barrier.arrived_mask(), 0);
    }
}
