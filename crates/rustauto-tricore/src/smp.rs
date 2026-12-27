//! Multi-core (SMP) secondary-core release helpers for AURIX TC3xx (`SYSCON`/`PC`)
//! and AURIX TC4xx (`BOOTCON`/`PC`).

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
