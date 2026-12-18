#![no_std]
#![no_main]
#![allow(internal_features)]
#![feature(core_intrinsics)]

use core::hint::black_box;
use core::intrinsics::{fabs, fmaf32, sqrtf32};
use core::panic::PanicInfo;
use rustauto_atomic64::AtomicU64;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

static AU64: AtomicU64 = AtomicU64::new(0x0000_0001_0000_000A);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let mut acc: u32 = 0;

    // 1. Hardware 32-bit signed/unsigned div & rem
    let sd = black_box(-100i32) / black_box(7i32); // -14
    let sr = black_box(-100i32) % black_box(7i32); // -2
    let ud = black_box(100u32) / black_box(7u32); // 14
    let ur = black_box(100u32) % black_box(7u32); // 2
    acc = acc.wrapping_add(((sd + sr) + 100) as u32); // 84
    acc = acc.wrapping_add(ud.wrapping_add(ur)); // +16 -> 100

    // 2. Hardware f32 FMA (madd.f / fmaf.s) and fabs/fneg/sqrt
    let fma_v = fmaf32(black_box(2.0f32), black_box(3.0f32), black_box(4.0f32)); // 10.0
    let abs_v = fabs(black_box(-5.25f32)); // 5.25
    let neg_v = black_box(-black_box(-7.5f32)); // 7.5
    let sqrt_v = sqrtf32(black_box(16.0f32)); // 4.0
    let f_sum = (fma_v + abs_v + neg_v + sqrt_v) as u32; // 26
    acc = acc.wrapping_add(f_sum); // +26 -> 126

    // 3. 64-bit atomic shim (IRQ-disabled __atomic_*_8)
    let init = AU64.load();
    AU64.store(init.wrapping_add(0x0000_0002_0000_0005)); // 0x3_0000_000F
    let old_swap = AU64.swap(0x0000_0001_0000_0020);
    let err_cas = match AU64.compare_exchange(0x9999, 0x7777) {
        Ok(v) => v,
        Err(v) => v, // 0x1_0000_0020
    };
    let ok_cas = match AU64.compare_exchange(0x0000_0001_0000_0020, 0x0000_0005_0000_0030) {
        Ok(v) => v,
        Err(v) => v,
    };
    let a1 = AU64.fetch_add(0x0000_0001_0000_0004);
    let a2 = AU64.fetch_sub(0x0000_0000_0000_0002);
    let a3 = AU64.fetch_or(0x0000_0000_0000_000D);
    let a4 = AU64.fetch_and(0x0000_0007_0000_000F);
    let a5 = AU64.fetch_xor(0x0000_0002_0000_0005);
    let fin = AU64.load();

    let tot64 = init
        .wrapping_add(old_swap)
        .wrapping_add(err_cas)
        .wrapping_add(ok_cas)
        .wrapping_add(a1)
        .wrapping_add(a2)
        .wrapping_add(a3)
        .wrapping_add(a4)
        .wrapping_add(a5)
        .wrapping_add(fin);
    let fold32 = (tot64 as u32).wrapping_add((tot64 >> 32) as u32);
    acc = acc.wrapping_add(fold32);

    black_box(acc)
}
