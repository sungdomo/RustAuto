#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Multi-core safe 64-bit atomics (`AtomicU64`, `AtomicI64`) and `__atomic_*_8`
//! runtime libcalls for RustAuto bare-metal targets (`max_atomic_width = 32`).
//!
//! # Drop-in `core::sync::atomic` Parity
//!
//! [`AtomicU64`], [`AtomicI64`], and the re-exported [`Ordering`] match the
//! signatures, trait implementations (`Default`, `Debug`, `From`, `Send`,
//! `Sync`, `RefUnwindSafe`), and ordering validation panic rules of
//! `core::sync::atomic`. Portable `#![no_std]` firmware can select between
//! `core::sync::atomic` on 64-bit hosts and `rustauto_atomic64` on TriCore or
//! RH850 via a single conditional type alias.
//!
//! # Concurrency and Locking Model
//!
//! Every 64-bit atomic operation executes inside a critical section backed by
//! a 16-bucket address-hashed spinlock table (`(addr >> 3) & 15`) combined with
//! local interrupt masking:
//!
//! - **TriCore (`target_arch = "tricore"`)**: saves and disables interrupts via
//!   `disable` + `dsync`, acquires the bucket lock with hardware-atomic
//!   `swap.w`, executes the 64-bit volatile access, releases the lock, and
//!   restores the previous interrupt state via `dsync` + `restore`.
//! - **RH850 (`target_arch = "rh850"`)**: saves `PSW.ID` and disables EI-level
//!   interrupts via `stsr`/`di` + `syncm`, acquires the bucket lock with
//!   hardware-atomic `ldl.w`/`stc.w`, executes the 64-bit volatile access,
//!   releases the lock, and restores `PSW.ID` via `syncm` + `ei`.
//! - **Host / non-target fallback**: on all other architectures (such as
//!   `x86_64` host test runners), IRQ save/disable and restore are no-ops
//!   because unprivileged host processes cannot mask hardware interrupts; the
//!   16-bucket atomic spinlock still serializes concurrent host threads.
//!
//! # Memory Ordering Semantics
//!
//! All methods validate their [`Ordering`] arguments using the same panic rules
//! as `core::sync::atomic` (for example, `load` rejects `Release` and `AcqRel`,
//! `store` rejects `Acquire` and `AcqRel`, and `compare_exchange` rejects
//! `Release` and `AcqRel` for `failure`). Because every operation acquires and
//! releases a spinlock with `Acquire`/`Release` semantics surrounded by target
//! data-synchronization barriers (`dsync` on TriCore, `syncm` on RH850), weaker
//! requested orderings are transparently upgraded to at least acquire-release
//! strength with full hardware barrier visibility.

use core::cell::UnsafeCell;
use core::fmt;
use core::hint::spin_loop;
use core::panic::RefUnwindSafe;
use core::sync::atomic::AtomicU32;

/// Atomic memory ordering, re-exported from [`core::sync::atomic::Ordering`].
pub use core::sync::atomic::Ordering;

const LOCK_BUCKETS: usize = 16;
static LOCKS: [AtomicU32; LOCK_BUCKETS] = [const { AtomicU32::new(0) }; LOCK_BUCKETS];

#[inline(always)]
fn lock_bucket(addr: usize) -> &'static AtomicU32 {
    &LOCKS[(addr >> 3) & (LOCK_BUCKETS - 1)]
}

#[inline(always)]
fn ordering_to_c(order: Ordering) -> i32 {
    match order {
        Ordering::Relaxed => 0,
        Ordering::Acquire => 2,
        Ordering::Release => 3,
        Ordering::AcqRel => 4,
        Ordering::SeqCst => 5,
        _ => unreachable!("unsupported atomic ordering"),
    }
}

#[inline(always)]
fn validate_load_ordering(order: Ordering) -> i32 {
    match order {
        Ordering::Relaxed => 0,
        Ordering::Acquire => 2,
        Ordering::SeqCst => 5,
        Ordering::Release => panic!("there is no such thing as a release load"),
        Ordering::AcqRel => panic!("there is no such thing as an acquire-release load"),
        _ => unreachable!("unsupported atomic ordering"),
    }
}

#[inline(always)]
fn validate_store_ordering(order: Ordering) -> i32 {
    match order {
        Ordering::Relaxed => 0,
        Ordering::Release => 3,
        Ordering::SeqCst => 5,
        Ordering::Acquire => panic!("there is no such thing as an acquire store"),
        Ordering::AcqRel => panic!("there is no such thing as an acquire-release store"),
        _ => unreachable!("unsupported atomic ordering"),
    }
}

#[inline(always)]
fn validate_failure_ordering(order: Ordering) -> i32 {
    match order {
        Ordering::Relaxed => 0,
        Ordering::Acquire => 2,
        Ordering::SeqCst => 5,
        Ordering::Release => panic!("there is no such thing as a release failure ordering"),
        Ordering::AcqRel => {
            panic!("there is no such thing as an acquire-release failure ordering")
        }
        _ => unreachable!("unsupported atomic ordering"),
    }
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

/// Saves the current interrupt state and disables local interrupts.
///
/// On non-TriCore / non-RH850 host targets, this is an intentional no-op
/// returning `0` because host user-space processes cannot mask hardware IRQs;
/// cross-thread mutual exclusion is still enforced by the 16-bucket spinlock.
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
        // Host fallback: unprivileged targets cannot mask hardware IRQs.
        0
    }
}

/// Restores the interrupt state previously returned by [`irq_save_disable`].
///
/// On non-TriCore / non-RH850 host targets, this is an intentional no-op that
/// discards the dummy `saved` token.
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
        // Host fallback: no interrupt state was modified by `irq_save_disable`.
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

/// An unsigned 64-bit integer type which can be safely shared between threads
/// and cores, with drop-in API parity to `core::sync::atomic::AtomicU64`.
///
/// Operations are synchronized by a 16-bucket IRQ-state-preserving hashed
/// spinlock (`swap.w`+`dsync` on TriCore; `ldl.w`+`stc.w`+`syncm` on RH850).
#[repr(C, align(8))]
pub struct AtomicU64 {
    val: UnsafeCell<u64>,
}

unsafe impl Send for AtomicU64 {}
unsafe impl Sync for AtomicU64 {}
impl RefUnwindSafe for AtomicU64 {}

impl AtomicU64 {
    /// Creates a new atomic unsigned 64-bit integer initialized to `v`.
    #[inline]
    pub const fn new(v: u64) -> Self {
        Self {
            val: UnsafeCell::new(v),
        }
    }

    /// Returns a mutable reference to the underlying `u64`.
    ///
    /// Because this takes `&mut self`, no synchronization is required.
    #[inline]
    pub fn get_mut(&mut self) -> &mut u64 {
        self.val.get_mut()
    }

    /// Consumes the atomic and returns the contained `u64` value.
    #[inline]
    pub const fn into_inner(self) -> u64 {
        self.val.into_inner()
    }

    /// Returns a raw mutable pointer to the underlying `u64`.
    #[inline]
    pub const fn as_ptr(&self) -> *mut u64 {
        self.val.get()
    }

    /// Creates a new shared reference to an [`AtomicU64`] from a raw pointer.
    ///
    /// # Safety
    /// - `ptr` must be non-null, properly 8-byte aligned, and valid for both
    ///   reads and writes for the entire lifetime `'a`.
    /// - No non-atomic accesses to the pointed-to memory may race with atomic
    ///   operations performed through the returned reference during `'a`.
    #[inline]
    pub const unsafe fn from_ptr<'a>(ptr: *mut u64) -> &'a Self {
        unsafe { &*ptr.cast::<Self>() }
    }

    /// Loads a value from the atomic integer.
    ///
    /// # Panics
    /// Panics if `order` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn load(&self, order: Ordering) -> u64 {
        let ord = validate_load_ordering(order);
        unsafe { __atomic_load_8(self.val.get(), ord) }
    }

    /// Stores a value into the atomic integer.
    ///
    /// # Panics
    /// Panics if `order` is [`Ordering::Acquire`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn store(&self, val: u64, order: Ordering) {
        let ord = validate_store_ordering(order);
        unsafe { __atomic_store_8(self.val.get(), val, ord) }
    }

    /// Stores a value into the atomic integer, returning the previous value.
    #[inline]
    pub fn swap(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_exchange_8(self.val.get(), val, ord) }
    }

    /// Stores a value into the atomic integer if the current value is the same
    /// as `current`.
    ///
    /// Returns `Ok(current)` on success or `Err(actual)` on mismatch without
    /// inserting any hidden backoff or spin-loop hint.
    ///
    /// # Panics
    /// Panics if `failure` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn compare_exchange(
        &self,
        mut current: u64,
        new: u64,
        success: Ordering,
        failure: Ordering,
    ) -> Result<u64, u64> {
        let success_ord = ordering_to_c(success);
        let failure_ord = validate_failure_ordering(failure);
        let ok = unsafe {
            __atomic_compare_exchange_8(
                self.val.get(),
                &raw mut current,
                new,
                success_ord,
                failure_ord,
            )
        };
        if ok { Ok(current) } else { Err(current) }
    }

    /// Stores a value into the atomic integer if the current value is the same
    /// as `current`.
    ///
    /// Because this implementation uses a hashed spinlock rather than LL/SC,
    /// spurious failures do not occur and this delegates directly to
    /// [`AtomicU64::compare_exchange`].
    ///
    /// # Panics
    /// Panics if `failure` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn compare_exchange_weak(
        &self,
        current: u64,
        new: u64,
        success: Ordering,
        failure: Ordering,
    ) -> Result<u64, u64> {
        self.compare_exchange(current, new, success, failure)
    }

    /// Adds to the current value, returning the previous value (wrapping on
    /// overflow).
    #[inline]
    pub fn fetch_add(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_add_8(self.val.get(), val, ord) }
    }

    /// Subtracts from the current value, returning the previous value (wrapping
    /// on underflow).
    #[inline]
    pub fn fetch_sub(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_sub_8(self.val.get(), val, ord) }
    }

    /// Bitwise "and" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_and(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_and_8(self.val.get(), val, ord) }
    }

    /// Bitwise "nand" (`!(prev & val)`) with the current value, returning the
    /// previous value.
    #[inline]
    pub fn fetch_nand(&self, val: u64, order: Ordering) -> u64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(!(prev & val));
                prev
            })
        }
    }

    /// Bitwise "or" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_or(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_or_8(self.val.get(), val, ord) }
    }

    /// Bitwise "xor" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_xor(&self, val: u64, order: Ordering) -> u64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_xor_8(self.val.get(), val, ord) }
    }

    /// Stores the maximum of the current value and `val`, returning the
    /// previous value.
    #[inline]
    pub fn fetch_max(&self, val: u64, order: Ordering) -> u64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(prev.max(val));
                prev
            })
        }
    }

    /// Stores the minimum of the current value and `val`, returning the
    /// previous value.
    #[inline]
    pub fn fetch_min(&self, val: u64, order: Ordering) -> u64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(prev.min(val));
                prev
            })
        }
    }

    /// Fetches the value, and applies a function to it that returns an optional
    /// new value. Returns `Ok(previous)` if the update succeeded, or
    /// `Err(latest)` if `f` returned `None`.
    ///
    /// # Panics
    /// Panics if `fetch_order` is [`Ordering::Release`] or
    /// [`Ordering::AcqRel`].
    #[inline]
    pub fn fetch_update<F>(
        &self,
        set_order: Ordering,
        fetch_order: Ordering,
        mut f: F,
    ) -> Result<u64, u64>
    where
        F: FnMut(u64) -> Option<u64>,
    {
        let mut prev = self.load(fetch_order);
        while let Some(next) = f(prev) {
            match self.compare_exchange_weak(prev, next, set_order, fetch_order) {
                Ok(x) => return Ok(x),
                Err(next_prev) => prev = next_prev,
            }
        }
        Err(prev)
    }
}

impl Default for AtomicU64 {
    #[inline]
    fn default() -> Self {
        Self::new(0)
    }
}

impl From<u64> for AtomicU64 {
    #[inline]
    fn from(v: u64) -> Self {
        Self::new(v)
    }
}

impl fmt::Debug for AtomicU64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.load(Ordering::Relaxed), f)
    }
}

/// A signed 64-bit integer type which can be safely shared between threads and
/// cores, with drop-in API parity to `core::sync::atomic::AtomicI64`.
///
/// Operations are synchronized by a 16-bucket IRQ-state-preserving hashed
/// spinlock (`swap.w`+`dsync` on TriCore; `ldl.w`+`stc.w`+`syncm` on RH850).
#[repr(C, align(8))]
pub struct AtomicI64 {
    val: UnsafeCell<i64>,
}

unsafe impl Send for AtomicI64 {}
unsafe impl Sync for AtomicI64 {}
impl RefUnwindSafe for AtomicI64 {}

impl AtomicI64 {
    /// Creates a new atomic signed 64-bit integer initialized to `v`.
    #[inline]
    pub const fn new(v: i64) -> Self {
        Self {
            val: UnsafeCell::new(v),
        }
    }

    /// Returns a mutable reference to the underlying `i64`.
    ///
    /// Because this takes `&mut self`, no synchronization is required.
    #[inline]
    pub fn get_mut(&mut self) -> &mut i64 {
        self.val.get_mut()
    }

    /// Consumes the atomic and returns the contained `i64` value.
    #[inline]
    pub const fn into_inner(self) -> i64 {
        self.val.into_inner()
    }

    /// Returns a raw mutable pointer to the underlying `i64`.
    #[inline]
    pub const fn as_ptr(&self) -> *mut i64 {
        self.val.get()
    }

    /// Creates a new shared reference to an [`AtomicI64`] from a raw pointer.
    ///
    /// # Safety
    /// - `ptr` must be non-null, properly 8-byte aligned, and valid for both
    ///   reads and writes for the entire lifetime `'a`.
    /// - No non-atomic accesses to the pointed-to memory may race with atomic
    ///   operations performed through the returned reference during `'a`.
    #[inline]
    pub const unsafe fn from_ptr<'a>(ptr: *mut i64) -> &'a Self {
        unsafe { &*ptr.cast::<Self>() }
    }

    /// Loads a value from the atomic integer.
    ///
    /// # Panics
    /// Panics if `order` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn load(&self, order: Ordering) -> i64 {
        let ord = validate_load_ordering(order);
        unsafe { __atomic_load_8(self.val.get().cast::<u64>(), ord) as i64 }
    }

    /// Stores a value into the atomic integer.
    ///
    /// # Panics
    /// Panics if `order` is [`Ordering::Acquire`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn store(&self, val: i64, order: Ordering) {
        let ord = validate_store_ordering(order);
        unsafe { __atomic_store_8(self.val.get().cast::<u64>(), val as u64, ord) }
    }

    /// Stores a value into the atomic integer, returning the previous value.
    #[inline]
    pub fn swap(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_exchange_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Stores a value into the atomic integer if the current value is the same
    /// as `current`.
    ///
    /// Returns `Ok(current)` on success or `Err(actual)` on mismatch without
    /// inserting any hidden backoff or spin-loop hint.
    ///
    /// # Panics
    /// Panics if `failure` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn compare_exchange(
        &self,
        current: i64,
        new: i64,
        success: Ordering,
        failure: Ordering,
    ) -> Result<i64, i64> {
        let success_ord = ordering_to_c(success);
        let failure_ord = validate_failure_ordering(failure);
        let mut cur_bits = current as u64;
        let ok = unsafe {
            __atomic_compare_exchange_8(
                self.val.get().cast::<u64>(),
                &raw mut cur_bits,
                new as u64,
                success_ord,
                failure_ord,
            )
        };
        if ok {
            Ok(cur_bits as i64)
        } else {
            Err(cur_bits as i64)
        }
    }

    /// Stores a value into the atomic integer if the current value is the same
    /// as `current`.
    ///
    /// Because this implementation uses a hashed spinlock rather than LL/SC,
    /// spurious failures do not occur and this delegates directly to
    /// [`AtomicI64::compare_exchange`].
    ///
    /// # Panics
    /// Panics if `failure` is [`Ordering::Release`] or [`Ordering::AcqRel`].
    #[inline]
    pub fn compare_exchange_weak(
        &self,
        current: i64,
        new: i64,
        success: Ordering,
        failure: Ordering,
    ) -> Result<i64, i64> {
        self.compare_exchange(current, new, success, failure)
    }

    /// Adds to the current value, returning the previous value (wrapping on
    /// overflow).
    #[inline]
    pub fn fetch_add(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_add_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Subtracts from the current value, returning the previous value (wrapping
    /// on underflow).
    #[inline]
    pub fn fetch_sub(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_sub_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Bitwise "and" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_and(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_and_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Bitwise "nand" (`!(prev & val)`) with the current value, returning the
    /// previous value.
    #[inline]
    pub fn fetch_nand(&self, val: i64, order: Ordering) -> i64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(!(prev & val));
                prev
            })
        }
    }

    /// Bitwise "or" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_or(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_or_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Bitwise "xor" with the current value, returning the previous value.
    #[inline]
    pub fn fetch_xor(&self, val: i64, order: Ordering) -> i64 {
        let ord = ordering_to_c(order);
        unsafe { __atomic_fetch_xor_8(self.val.get().cast::<u64>(), val as u64, ord) as i64 }
    }

    /// Stores the signed maximum of the current value and `val`, returning the
    /// previous value.
    #[inline]
    pub fn fetch_max(&self, val: i64, order: Ordering) -> i64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(prev.max(val));
                prev
            })
        }
    }

    /// Stores the signed minimum of the current value and `val`, returning the
    /// previous value.
    #[inline]
    pub fn fetch_min(&self, val: i64, order: Ordering) -> i64 {
        let _ = ordering_to_c(order);
        let ptr = self.val.get();
        unsafe {
            with_critical_section(ptr as usize, || {
                let prev = ptr.read_volatile();
                ptr.write_volatile(prev.min(val));
                prev
            })
        }
    }

    /// Fetches the value, and applies a function to it that returns an optional
    /// new value. Returns `Ok(previous)` if the update succeeded, or
    /// `Err(latest)` if `f` returned `None`.
    ///
    /// # Panics
    /// Panics if `fetch_order` is [`Ordering::Release`] or
    /// [`Ordering::AcqRel`].
    #[inline]
    pub fn fetch_update<F>(
        &self,
        set_order: Ordering,
        fetch_order: Ordering,
        mut f: F,
    ) -> Result<i64, i64>
    where
        F: FnMut(i64) -> Option<i64>,
    {
        let mut prev = self.load(fetch_order);
        while let Some(next) = f(prev) {
            match self.compare_exchange_weak(prev, next, set_order, fetch_order) {
                Ok(x) => return Ok(x),
                Err(next_prev) => prev = next_prev,
            }
        }
        Err(prev)
    }
}

impl Default for AtomicI64 {
    #[inline]
    fn default() -> Self {
        Self::new(0)
    }
}

impl From<i64> for AtomicI64 {
    #[inline]
    fn from(v: i64) -> Self {
        Self::new(v)
    }
}

impl fmt::Debug for AtomicI64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.load(Ordering::Relaxed), f)
    }
}
