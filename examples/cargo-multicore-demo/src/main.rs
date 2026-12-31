#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(target_arch = "tricore")]
mod tricore_smp_demo {
    extern crate rustauto_tricore;

    use core::sync::atomic::{AtomicU32, Ordering};
    use rustauto_tricore::smp::{
        BarrierError, CoreId, MASK_ALL_CORES, MASK_ALL_SECONDARY, SyncBarrier,
    };

    const BARRIER_TIMEOUT_SPINS: u32 = 1_000_000;

    rustauto_tricore::dlmu_bss! {
        /// Placed in `.dlmu_bss_tc0` (`DLMU0`) so `CPU0..CPU5` share non-cached
        /// DLMU synchronization state as documented in `rustauto_tricore::smp::SyncBarrier`.
        static BOOT_BARRIER: SyncBarrier = SyncBarrier::new();
        static ACTIVE_CORES: AtomicU32 = AtomicU32::new(0);
    }

    unsafe extern "C" {
        fn _start();
    }

    fn release_secondaries() {
        let entry_addr = (_start as *const () as usize) as u32;
        #[cfg(target_feature = "tc18")]
        {
            // SAFETY: `_start` is the BSP multi-core entry point with initialized
            // per-core stacks and CSA regions for CPU1..CPU5 on TC4xx silicon.
            unsafe {
                rustauto_tricore::smp::tc4xx::release_secondary_cores(
                    MASK_ALL_SECONDARY,
                    entry_addr,
                );
            }
        }
        #[cfg(not(target_feature = "tc18"))]
        {
            // SAFETY: `_start` is the BSP multi-core entry point with initialized
            // per-core stacks and CSA regions for CPU1..CPU5 on TC3xx silicon.
            unsafe {
                rustauto_tricore::smp::tc3xx::release_secondary_cores(
                    MASK_ALL_SECONDARY,
                    entry_addr,
                );
            }
        }
    }

    fn rendezvous(core: CoreId) -> u32 {
        match BOOT_BARRIER.wait_with_timeout(core, MASK_ALL_CORES, BARRIER_TIMEOUT_SPINS) {
            Ok(()) => {
                ACTIVE_CORES.fetch_or(u32::from(core.bit_mask()), Ordering::AcqRel);
                ACTIVE_CORES.load(Ordering::Acquire)
            }
            Err(BarrierError::Timeout { missing_mask }) => 0x8000_0000 | u32::from(missing_mask),
            Err(BarrierError::InvalidMask | BarrierError::CoreNotInMask(_)) => 0xFFFF_FFFF,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main() -> u32 {
        release_secondaries();
        rendezvous(CoreId::Cpu0)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_core1() -> u32 {
        rendezvous(CoreId::Cpu1)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_core2() -> u32 {
        rendezvous(CoreId::Cpu2)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_core3() -> u32 {
        rendezvous(CoreId::Cpu3)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_core4() -> u32 {
        rendezvous(CoreId::Cpu4)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_core5() -> u32 {
        rendezvous(CoreId::Cpu5)
    }
}

#[cfg(target_arch = "rh850")]
mod rh850_smp_demo {
    extern crate rustauto_rh850;

    use core::sync::atomic::{AtomicU32, Ordering};
    use rustauto_rh850::smp::{
        BarrierError, MASK_ALL_PES, MASK_ALL_SECONDARY, PeId, SyncBarrier, release_secondary_pes,
    };

    const BARRIER_TIMEOUT_SPINS: u32 = 1_000_000;

    rustauto_rh850::shared_bss! {
        /// Placed in `.shared_bss` (`CLUSTER_RAM`) so `PE0..PE3` share the same
        /// barrier address rather than private per-PE `LOCAL_RAM` `.bss`.
        static BOOT_BARRIER: SyncBarrier = SyncBarrier::new();
        static ACTIVE_PES: AtomicU32 = AtomicU32::new(0);
    }

    fn rendezvous(pe: PeId) -> u32 {
        match BOOT_BARRIER.wait_with_timeout(pe, MASK_ALL_PES, BARRIER_TIMEOUT_SPINS) {
            Ok(()) => {
                ACTIVE_PES.fetch_or(u32::from(pe.bit_mask()), Ordering::AcqRel);
                ACTIVE_PES.load(Ordering::Acquire)
            }
            Err(BarrierError::Timeout { missing_mask }) => 0x8000_0000 | u32::from(missing_mask),
            Err(BarrierError::InvalidMask | BarrierError::PeNotInMask(_)) => 0xFFFF_FFFF,
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main() -> u32 {
        // SAFETY: `bsp/rh850-u2x/start.s` initializes each PE's Local RAM and
        // dispatches `PE1..PE3` to `rust_main_pe1..rust_main_pe3`.
        unsafe {
            release_secondary_pes(MASK_ALL_SECONDARY);
        }
        rendezvous(PeId::Pe0)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_pe1() -> u32 {
        rendezvous(PeId::Pe1)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_pe2() -> u32 {
        rendezvous(PeId::Pe2)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn rust_main_pe3() -> u32 {
        rendezvous(PeId::Pe3)
    }
}
