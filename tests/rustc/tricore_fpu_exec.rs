#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    unsafe {
        core::arch::asm!("disable", "enable", options(nomem, preserves_flags));
    }

    let a = ((black_box(3.0f32) * black_box(2.5f32)) + black_box(4.5f32)) / black_box(1.5f32);
    let b = black_box(a) - black_box(1.25f32);
    let t1 = black_box(b) as i32;
    let t2 = black_box(-3.9f32) as i32;
    let u1 = black_box(40u32) as f32;
    let u2 = black_box(u1) as u32;
    let cmp_ok = if black_box(a) > black_box(b) && !(black_box(f32::NAN) == black_box(f32::NAN)) {
        1i32
    } else {
        0i32
    };
    let i2f = (black_box(-2i32) as f32) as i32;

    ((u2 as i32) + t1 + t2 + cmp_ok + i2f) as u32
}
