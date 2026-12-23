#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LtoVec {
    pub x: i32,
    pub y: i32,
}

unsafe extern "C" {
    fn c_lto_kernel(v: LtoVec, salt: u32) -> u32;
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let v = LtoVec {
        x: black_box(9),
        y: black_box(14),
    };
    let k = unsafe { c_lto_kernel(v, black_box(0x55AAu32)) };
    (k % 120u32) + 9u32
}
