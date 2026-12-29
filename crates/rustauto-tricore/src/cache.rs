//! Typed Program and Data Cache (`PCON0`/`PCON1`/`DCON0`) configuration helpers
//! for Infineon TriCore TC1.6.2 / TC1.8 (AURIX TC3xx / TC4xx).

use crate::{csfr, dsync, isync, mfcr, mtcr};

/// `PCON0.PCBYP` bit mask (bit 1): `0` = program cache enabled, `1` = bypassed.
pub const PCON0_PCBYP_MASK: u32 = 1 << 1;

/// `PCON1.PCINV` bit mask (bit 0): trigger program cache invalidation.
pub const PCON1_PCINV_MASK: u32 = 1 << 0;

/// `PCON1.PBINV` bit mask (bit 1): trigger program buffer invalidation.
pub const PCON1_PBINV_MASK: u32 = 1 << 1;

/// `DCON0.DCBYP` bit mask (bit 1): `0` = data cache enabled, `1` = bypassed.
pub const DCON0_DCBYP_MASK: u32 = 1 << 1;

/// TriCore Program and Data Cache bring-up configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheConfig {
    /// Enable the Program Cache (`PCON0.PCBYP = 0`).
    pub enable_pcache: bool,
    /// Enable the Data Cache (`DCON0.DCBYP = 0`).
    pub enable_dcache: bool,
    /// Invalidate Program Cache and Program Buffer via `PCON1` before enabling.
    pub invalidate_pcache: bool,
}

impl CacheConfig {
    /// Default bring-up profile enabling both Program and Data Caches after
    /// invalidating the Program Cache.
    pub const DEFAULT_ENABLED: Self = Self {
        enable_pcache: true,
        enable_dcache: true,
        invalidate_pcache: true,
    };

    /// Bypass both Program and Data Caches (`PCBYP = 1`, `DCBYP = 1`).
    pub const BYPASS_ALL: Self = Self {
        enable_pcache: false,
        enable_dcache: false,
        invalidate_pcache: false,
    };

    /// Encode the `PCON0` register value for this configuration.
    #[inline(always)]
    pub const fn encode_pcon0(&self) -> u32 {
        if self.enable_pcache {
            0
        } else {
            PCON0_PCBYP_MASK
        }
    }

    /// Encode the `DCON0` register value for this configuration.
    #[inline(always)]
    pub const fn encode_dcon0(&self) -> u32 {
        if self.enable_dcache {
            0
        } else {
            DCON0_DCBYP_MASK
        }
    }
}

#[inline]
unsafe fn with_csfr_write_unlocked<R>(f: impl FnOnce() -> R) -> R {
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

/// Apply `config` to `PCON1`, `PCON0`, and `DCON0` with pipeline and data
/// synchronization (`isync` / `dsync`).
///
/// Performs read-modify-write updates on `PCON0` and `DCON0` (wrapped in CPU
/// `ENDINIT` unlock/lock on TC1.6.2) so unrelated control bits are preserved.
///
/// # Safety
/// Requires supervisor privilege. Enabling or disabling caches modifies memory
/// coherency behavior; callers must ensure SRAM ECC is initialized and any
/// dirty data cache lines are flushed before bypassing the data cache.
#[inline]
pub unsafe fn configure(config: &CacheConfig) {
    unsafe {
        if config.invalidate_pcache {
            mtcr::<{ csfr::PCON1 }>(PCON1_PCINV_MASK | PCON1_PBINV_MASK);
            isync();
        }
        with_csfr_write_unlocked(|| {
            let pcon0 = mfcr::<{ csfr::PCON0 }>();
            mtcr::<{ csfr::PCON0 }>((pcon0 & !PCON0_PCBYP_MASK) | config.encode_pcon0());
            isync();
            let dcon0 = mfcr::<{ csfr::DCON0 }>();
            mtcr::<{ csfr::DCON0 }>((dcon0 & !DCON0_DCBYP_MASK) | config.encode_dcon0());
            dsync();
            isync();
        });
    }
}

/// Enable the Program Cache (`PCON0.PCBYP = 0`) and synchronize the pipeline.
///
/// # Safety
/// Requires supervisor privilege.
#[inline]
pub unsafe fn enable_pcache() {
    unsafe {
        with_csfr_write_unlocked(|| {
            let val = mfcr::<{ csfr::PCON0 }>();
            mtcr::<{ csfr::PCON0 }>(val & !PCON0_PCBYP_MASK);
        });
    }
    isync();
}

/// Bypass (disable) the Program Cache (`PCON0.PCBYP = 1`) and synchronize the pipeline.
///
/// # Safety
/// Requires supervisor privilege.
#[inline]
pub unsafe fn disable_pcache() {
    unsafe {
        with_csfr_write_unlocked(|| {
            let val = mfcr::<{ csfr::PCON0 }>();
            mtcr::<{ csfr::PCON0 }>(val | PCON0_PCBYP_MASK);
        });
    }
    isync();
}

/// Enable the Data Cache (`DCON0.DCBYP = 0`) and synchronize memory/pipeline.
///
/// # Safety
/// Requires supervisor privilege.
#[inline]
pub unsafe fn enable_dcache() {
    unsafe {
        with_csfr_write_unlocked(|| {
            let val = mfcr::<{ csfr::DCON0 }>();
            mtcr::<{ csfr::DCON0 }>(val & !DCON0_DCBYP_MASK);
        });
    }
    dsync();
    isync();
}

/// Bypass (disable) the Data Cache (`DCON0.DCBYP = 1`) and synchronize memory/pipeline.
///
/// # Safety
/// Requires supervisor privilege. Any dirty data cache lines should be written
/// back before disabling the data cache.
#[inline]
pub unsafe fn disable_dcache() {
    unsafe {
        with_csfr_write_unlocked(|| {
            let val = mfcr::<{ csfr::DCON0 }>();
            mtcr::<{ csfr::DCON0 }>(val | DCON0_DCBYP_MASK);
        });
    }
    dsync();
    isync();
}

/// Return `true` if the Program Cache is enabled (`PCON0.PCBYP == 0`).
///
/// # Safety
/// Reads `PCON0` (`0x920C`) via `mfcr`.
#[inline(always)]
pub unsafe fn is_pcache_enabled() -> bool {
    (unsafe { mfcr::<{ csfr::PCON0 }>() } & PCON0_PCBYP_MASK) == 0
}

/// Return `true` if the Data Cache is enabled (`DCON0.DCBYP == 0`).
///
/// # Safety
/// Reads `DCON0` (`0x9040`) via `mfcr`.
#[inline(always)]
pub unsafe fn is_dcache_enabled() -> bool {
    (unsafe { mfcr::<{ csfr::DCON0 }>() } & DCON0_DCBYP_MASK) == 0
}
