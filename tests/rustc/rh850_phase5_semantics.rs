#![no_std]
#![no_main]

use core::arch::asm;
use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[repr(C, packed)]
pub struct PackedOdd {
    tag: u8,
    half: u16,
    word: u32,
}

static ATOM: AtomicU32 = AtomicU32::new(7);

#[inline(never)]
pub extern "C" fn helper_add(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}

#[inline(never)]
pub extern "C" fn stack_args_and_csr(
    a0: u32,
    a1: u32,
    a2: u32,
    a3: u32,
    s0: u32,
    s1: u32,
) -> u32 {
    let x0 = black_box(a0).wrapping_mul(black_box(3));
    let x1 = black_box(a1).wrapping_mul(black_box(5));
    let x2 = black_box(a2).wrapping_mul(black_box(7));
    let x3 = black_box(a3).wrapping_mul(black_box(11));
    let y0 = black_box(s0);
    let y1 = black_box(s1);
    let sum = helper_add(x0 as i32, x1 as i32) as u32;
    sum.wrapping_add(x2)
        .wrapping_add(x3)
        .wrapping_add(y0)
        .wrapping_add(y1)
}

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn indirect_call_and_cmp(
    f: extern "C" fn(i32, i32) -> i32,
    s_lhs: i32,
    s_rhs: i32,
    u_lhs: u32,
    u_rhs: u32,
) -> u32 {
    let mut r = f(s_lhs, s_rhs) as u32;
    let b_slt = (s_lhs < s_rhs) as u32;
    let b_sge = (s_lhs >= s_rhs) as u32;
    let b_ult = (u_lhs < u_rhs) as u32;
    let b_uge = (u_lhs >= u_rhs) as u32;
    r = r.wrapping_add(b_slt | (b_sge << 1) | (b_ult << 2) | (b_uge << 3));

    // Force a >256-byte conditional branch span so Bcond disp17 relaxation fires.
    if black_box(s_lhs) < black_box(s_rhs) {
        unsafe {
            asm!(".space 320", options(nomem, nostack));
        }
        r = r.wrapping_add(100);
    }
    r
}

#[inline(never)]
pub extern "C" fn packed_odd_rw(p: &mut PackedOdd) -> u32 {
    let h = p.half;
    let w = p.word;
    p.half = h.wrapping_add(1);
    p.word = w.wrapping_add(2);
    (h as u32).wrapping_add(w)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let mut pk = PackedOdd {
        tag: 1,
        half: 0x1234,
        word: 0x5678_9abc,
    };
    let a = indirect_call_and_cmp(
        black_box(helper_add),
        black_box(-5),
        black_box(3),
        black_box(0xFFFF_FFFE),
        black_box(2),
    );
    let b = stack_args_and_csr(1, 2, 3, 4, 5, 6);
    let c = packed_odd_rw(black_box(&mut pk));
    let cas = match ATOM.compare_exchange(7, 9, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(v) => v,
        Err(v) => v,
    };
    a.wrapping_add(b).wrapping_add(c).wrapping_add(cas)
}
