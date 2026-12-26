#![no_std]

use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::sync::atomic::{AtomicU32, Ordering};

const LOCK_BUCKETS: usize = 16;
static LOCKS: [AtomicU32; LOCK_BUCKETS] = [const { AtomicU32::new(0) }; LOCK_BUCKETS];

#[inline(always)]
fn lock_bucket(addr: usize) -> &'static AtomicU32 {
    &LOCKS[(addr >> 3) & (LOCK_BUCKETS - 1)]
}

#[cfg(target_arch = "rh850")]
mod rh850_irq {
    //! Mirrors `rustauto_rh850::{PSW_ID_MASK, disable_and_save, restore, syncm}`
    //! so `rustauto-atomic64` remains `#![no_std]` with zero external crate
    //! dependencies when built ahead of HAL crates in the sysroot.

    /// `PSW.ID` (bit 5): EI-level interrupt disable flag (`1` = disabled, `0` = enabled).
    const PSW_ID_MASK: u32 = 1 << 5;

    #[inline(always)]
    pub(super) unsafe fn disable_and_save() -> u32 {
        let saved: u32;
        unsafe {
            core::arch::asm!(
                "stsr 5, {saved}, 0",
                "di",
                saved = out(reg) saved,
                options(nostack, preserves_flags),
            );
        }
        saved
    }

    #[inline(always)]
    pub(super) unsafe fn restore(saved: u32) {
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Release);
        if (saved & PSW_ID_MASK) == 0 {
            unsafe {
                core::arch::asm!("ei", options(nostack, preserves_flags));
            }
        }
    }

    #[inline(always)]
    pub(super) fn syncm() {
        unsafe {
            core::arch::asm!("syncm", options(nostack, preserves_flags));
        }
    }
}

#[inline(always)]
unsafe fn irq_save_disable() -> u32 {
    #[cfg(target_arch = "tricore")]
    unsafe {
        let saved: u32;
        core::arch::asm!(
            "disable {saved}",
            "dsync",
            saved = out(reg) saved,
            options(preserves_flags)
        );
        saved
    }
    #[cfg(target_arch = "rh850")]
    unsafe {
        let saved = rh850_irq::disable_and_save();
        rh850_irq::syncm();
        saved
    }
    #[cfg(not(any(target_arch = "tricore", target_arch = "rh850")))]
    {
        0
    }
}

#[inline(always)]
unsafe fn irq_restore(saved: u32) {
    #[cfg(target_arch = "tricore")]
    unsafe {
        core::arch::asm!(
            "dsync",
            "restore {saved}",
            saved = in(reg) saved,
            options(preserves_flags)
        );
    }
    #[cfg(target_arch = "rh850")]
    unsafe {
        rh850_irq::syncm();
        rh850_irq::restore(saved);
    }
    #[cfg(not(any(target_arch = "tricore", target_arch = "rh850")))]
    {
        let _ = saved;
    }
}

/// Multi-core safe critical section: preserves local IRQ mask and acquires a
/// hashed hardware-atomic spinlock (`swap.w`+`dsync` / `ldl.w`+`stc.w`+`syncm`).
#[inline(always)]
unsafe fn with_critical_section<R>(addr: usize, f: impl FnOnce() -> R) -> R {
    let saved = unsafe { irq_save_disable() };
    let lock = lock_bucket(addr);
    while lock.swap(1, Ordering::Acquire) != 0 {
        spin_loop();
    }
    let ret = f();
    lock.store(0, Ordering::Release);
    unsafe { irq_restore(saved) };
    ret
}

/// Atomic 64-bit load libcall (`__atomic_load_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_load_8(ptr: *const u64, _order: i32) -> u64 {
    unsafe { with_critical_section(ptr as usize, || ptr.read_volatile()) }
}

/// Atomic 64-bit store libcall (`__atomic_store_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_store_8(ptr: *mut u64, val: u64, _order: i32) {
    unsafe { with_critical_section(ptr as usize, || ptr.write_volatile(val)) }
}

/// Atomic 64-bit exchange libcall (`__atomic_exchange_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_exchange_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(val);
            prev
        })
    }
}

/// Atomic 64-bit compare-exchange libcall (`__atomic_compare_exchange_8`).
///
/// # Safety
/// `ptr` and `expected` must be valid for 8-byte aligned reads and writes and
/// must not alias each other.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_compare_exchange_8(
    ptr: *mut u64,
    expected: *mut u64,
    desired: u64,
    _success_order: i32,
    _failure_order: i32,
) -> bool {
    unsafe {
        with_critical_section(ptr as usize, || {
            let cur = ptr.read_volatile();
            let exp = expected.read();
            if cur == exp {
                ptr.write_volatile(desired);
                true
            } else {
                expected.write(cur);
                false
            }
        })
    }
}

/// Atomic 64-bit fetch-add libcall (`__atomic_fetch_add_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_fetch_add_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(prev.wrapping_add(val));
            prev
        })
    }
}

/// Atomic 64-bit fetch-sub libcall (`__atomic_fetch_sub_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_fetch_sub_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(prev.wrapping_sub(val));
            prev
        })
    }
}

/// Atomic 64-bit fetch-and libcall (`__atomic_fetch_and_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_fetch_and_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(prev & val);
            prev
        })
    }
}

/// Atomic 64-bit fetch-or libcall (`__atomic_fetch_or_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_fetch_or_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(prev | val);
            prev
        })
    }
}

/// Atomic 64-bit fetch-xor libcall (`__atomic_fetch_xor_8`).
///
/// # Safety
/// `ptr` must be valid for 8-byte aligned reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __atomic_fetch_xor_8(ptr: *mut u64, val: u64, _order: i32) -> u64 {
    unsafe {
        with_critical_section(ptr as usize, || {
            let prev = ptr.read_volatile();
            ptr.write_volatile(prev ^ val);
            prev
        })
    }
}

/// Multi-core safe bare-metal 64-bit atomic wrapper backed by IRQ-state-preserving
/// hashed spinlocks (`swap.w`+`dsync` on TriCore; `ldl.w`+`stc.w`+`syncm` on RH850).
#[repr(C, align(8))]
pub struct AtomicU64 {
    val: UnsafeCell<u64>,
}

unsafe impl Send for AtomicU64 {}
unsafe impl Sync for AtomicU64 {}

impl AtomicU64 {
    pub const fn new(v: u64) -> Self {
        Self {
            val: UnsafeCell::new(v),
        }
    }

    pub fn load(&self) -> u64 {
        unsafe { __atomic_load_8(self.val.get(), 5) }
    }

    pub fn store(&self, v: u64) {
        unsafe { __atomic_store_8(self.val.get(), v, 5) }
    }

    pub fn swap(&self, v: u64) -> u64 {
        unsafe { __atomic_exchange_8(self.val.get(), v, 5) }
    }

    pub fn compare_exchange(&self, mut current: u64, new: u64) -> Result<u64, u64> {
        let ok = unsafe { __atomic_compare_exchange_8(self.val.get(), &raw mut current, new, 5, 5) };
        if ok {
            Ok(current)
        } else {
            spin_loop();
            Err(current)
        }
    }

    pub fn fetch_add(&self, v: u64) -> u64 {
        unsafe { __atomic_fetch_add_8(self.val.get(), v, 5) }
    }

    pub fn fetch_sub(&self, v: u64) -> u64 {
        unsafe { __atomic_fetch_sub_8(self.val.get(), v, 5) }
    }

    pub fn fetch_and(&self, v: u64) -> u64 {
        unsafe { __atomic_fetch_and_8(self.val.get(), v, 5) }
    }

    pub fn fetch_or(&self, v: u64) -> u64 {
        unsafe { __atomic_fetch_or_8(self.val.get(), v, 5) }
    }

    pub fn fetch_xor(&self, v: u64) -> u64 {
        unsafe { __atomic_fetch_xor_8(self.val.get(), v, 5) }
    }
}
