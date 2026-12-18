#![no_std]
#![crate_type = "lib"]

use core::sync::atomic::{compiler_fence, fence, AtomicU32, Ordering};

static mut GLOBAL_STATE: u32 = 0x1234_5678;

#[no_mangle]
pub unsafe extern "C" fn subword_loads_stores(
    p_i8: *mut i8,
    p_u8: *const u8,
    p_i16: *mut i16,
    p_u16: *const u16,
) -> i32 {
    let a = core::ptr::read_volatile(p_i8 as *const i8) as i32;
    let b = core::ptr::read_volatile(p_u8) as i32;
    let c = core::ptr::read_volatile(p_i16 as *const i16) as i32;
    let d = core::ptr::read_volatile(p_u16) as i32;
    core::ptr::write_volatile(p_i8, (a.wrapping_add(b)) as i8);
    core::ptr::write_volatile(p_i16, (c.wrapping_add(d)) as i16);
    a.wrapping_add(b).wrapping_add(c).wrapping_add(d)
}

#[no_mangle]
pub extern "C" fn i64_arith_shift(a: i64, b: i64, sh: u32) -> i64 {
    let s = (a.wrapping_add(b)).wrapping_sub(a ^ b);
    let m = s.wrapping_mul(3);
    m.wrapping_add(a << (sh & 7))
}

#[no_mangle]
pub unsafe extern "C" fn global_and_indirect_call(
    cb: extern "C" fn(i32) -> i32,
    delta: u32,
) -> i32 {
    let ptr = core::ptr::addr_of_mut!(GLOBAL_STATE);
    let cur = core::ptr::read_volatile(ptr);
    let next = cur.wrapping_add(delta);
    core::ptr::write_volatile(ptr, next);
    cb(next as i32)
}

#[no_mangle]
pub extern "C" fn select_div_bitops(a: u32, b: u32, cond: i32) -> u32 {
    let chosen = if cond != 0 { a } else { b };
    let denom = if b == 0 { 1 } else { b };
    let q = chosen / denom;
    let r = chosen % denom;
    q.wrapping_add(r)
        .wrapping_add(chosen.leading_zeros())
        .wrapping_add(chosen.swap_bytes())
}

#[no_mangle]
pub extern "C" fn atomic_ops_test(cell: &AtomicU32, expected: u32, desired: u32) -> u32 {
    fence(Ordering::SeqCst);
    compiler_fence(Ordering::AcqRel);
    let prev = cell.load(Ordering::Acquire);
    let _ = cell.compare_exchange(expected, desired, Ordering::SeqCst, Ordering::Relaxed);
    cell.store(desired, Ordering::Release);
    prev
}

#[repr(C)]
struct LargeFrame {
    head: i32,
    pad: [u32; 160],
    tail: i32,
}

#[no_mangle]
#[inline(never)]
pub extern "C" fn large_stack_frame(x: i32) -> i32 {
    let mut frame = LargeFrame {
        head: x,
        pad: [0; 160],
        tail: x.wrapping_mul(3),
    };
    let mid_ptr = core::ptr::addr_of_mut!(frame.pad[159]);
    let head_ptr = core::ptr::addr_of_mut!(frame.head);
    let tail_ptr = core::ptr::addr_of_mut!(frame.tail);
    unsafe {
        core::ptr::write_volatile(mid_ptr, x as u32);
        let h = core::ptr::read_volatile(head_ptr);
        let m = core::ptr::read_volatile(mid_ptr) as i32;
        let t = core::ptr::read_volatile(tail_ptr);
        core::ptr::write_volatile(tail_ptr, h.wrapping_add(m).wrapping_add(t));
        core::ptr::read_volatile(tail_ptr)
    }
}
