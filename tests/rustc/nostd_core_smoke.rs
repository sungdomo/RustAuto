#![no_std]
#![crate_type = "lib"]

use core::hint::black_box;
use core::sync::atomic::{fence, AtomicU32, Ordering};

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nostd_mmio_and_slice(
    addr: *mut u16,
    val: u16,
    buf: &[u8],
) -> u32 {
    let cur = unsafe { core::ptr::read_volatile(addr) };
    unsafe { core::ptr::write_volatile(addr, val) };
    let mut acc = (cur as u32).wrapping_add(black_box(val) as u32);
    for &b in buf {
        acc = acc.wrapping_add(b as u32);
    }
    acc
}

#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn nostd_option_and_i64(opt: Option<i64>, fallback: i64) -> i64 {
    match opt {
        Some(v) => v.wrapping_mul(3).wrapping_add(fallback),
        None => fallback.wrapping_sub(7),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn nostd_atomic_smoke(cell: &AtomicU32, expected: u32, desired: u32) -> u32 {
    fence(Ordering::SeqCst);
    let prev = cell.load(Ordering::Acquire);
    let _ = cell.compare_exchange(expected, desired, Ordering::SeqCst, Ordering::Relaxed);
    cell.store(desired, Ordering::Release);
    prev
}
