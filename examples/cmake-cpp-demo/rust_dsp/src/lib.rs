#![no_std]

use core::panic::PanicInfo;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct RustDspInput {
    pub acc: i32,
    pub crc: u32,
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_dsp_mix(input: RustDspInput, extra: i32) -> u32 {
    input.crc ^ (input.acc.wrapping_add(extra) as u32)
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}
