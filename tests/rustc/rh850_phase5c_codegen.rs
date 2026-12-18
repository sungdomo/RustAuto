#![no_std]
#![no_main]
#![allow(internal_features)]
#![feature(core_intrinsics)]

use core::hint::black_box;
use core::intrinsics::{fabs, fmaf32, sqrtf64};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU16, AtomicU8, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

static AU8: AtomicU8 = AtomicU8::new(0x12);
static AU16: AtomicU16 = AtomicU16::new(0x1234);

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_cmov_and_bit(a: u32, b: u32, c: i32) -> u32 {
    let sel = if black_box(c) < 7 {
        black_box(a)
    } else {
        black_box(b)
    };
    let sw = sel.swap_bytes();
    let lz = sw.leading_zeros();
    let tz = sw.trailing_zeros();
    let rot = sw.rotate_left(5);
    let sx8 = (c as i8) as i32;
    let sx16 = (c as i16) as i32;
    let sat_a = black_box(c).saturating_add(sx8);
    let sat_s = sat_a.saturating_sub(sx16);
    rot.wrapping_add(lz).wrapping_add(tz).wrapping_add(sat_s as u32)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_math64(x: u64, y: u64, sx: i64, sy: i64) -> u64 {
    let sum = black_box(x).wrapping_add(black_box(y));
    let diff = sum.wrapping_sub(black_box(sx as u64));
    let prod = black_box(x).wrapping_mul(black_box(y));
    let sprod = (black_box(sx).wrapping_mul(black_box(sy))) as u64;
    diff.wrapping_add(prod).wrapping_add(sprod)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_div(a: i32, b: i32, u: u32, v: u32) -> u32 {
    let sq = black_box(a) / black_box(b | 1);
    let uq = black_box(u) / black_box(v | 1);
    (sq as u32).wrapping_add(uq)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_fpu64(
    x: f64,
    y: f64,
    s: f32,
    i: i32,
    u: u32,
    mem: &mut f64,
) -> f64 {
    let a = black_box(x) + black_box(y);
    let b = black_box(x) - black_box(y);
    let c = a * b;
    let d = c / (fabs(black_box(y)) + 1.0);
    let sq = sqrtf64(fabs(black_box(-d)));
    let mn = sq.min(black_box(x));
    let mx = mn.max(black_box(y));
    let from_s = black_box(s) as f64;
    let from_i = black_box(i) as f64;
    let from_u = black_box(u) as f64;
    *mem = mx;
    let loaded = black_box(*mem);
    if black_box(x) < black_box(y) {
        loaded + from_s
    } else {
        from_i + from_u
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_fpu32_ext(a: f32, b: f32, c: f32) -> f32 {
    let mn = black_box(a).min(black_box(b));
    let mx = black_box(b).max(black_box(c));
    let fms = fmaf32(black_box(a), black_box(b), -black_box(c));
    let sel = if black_box(a) < black_box(c) { mn } else { mx };
    let t = sel as i32;
    sel + fms + (t as f32)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5c_atomics_subword() -> u32 {
    let a = AU8.fetch_add(1, Ordering::SeqCst) as u32;
    let b = AU16.fetch_or(0x00F0, Ordering::SeqCst) as u32;
    a.wrapping_add(b)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let v0 = rh850_5c_cmov_and_bit(0x1122_3344, 0x5566_7788, -3);
    let v1 = rh850_5c_math64(0x1_0000_0002, 0x2_0000_0003, -7, 9) as u32;
    let v2 = rh850_5c_div(-100, 7, 100, 7);
    let mut slot = 0.0f64;
    let v3 = rh850_5c_fpu64(3.5, 1.25, 2.0f32, -5, 11, &mut slot) as i32 as u32;
    let v4 = rh850_5c_fpu32_ext(1.5, 2.5, 3.5) as u32;
    let v5 = rh850_5c_atomics_subword();
    v0.wrapping_add(v1).wrapping_add(v2).wrapping_add(v3).wrapping_add(v4).wrapping_add(v5)
}
