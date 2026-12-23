#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SensorSample {
    pub raw: i32,
    pub gain: i32,
}

unsafe extern "C" {
    fn c_sensor_scale(s: SensorSample, bias_out: *mut i32) -> i32;
    fn cpp_pid_eval(e0: i32, e1: i32) -> i32;
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // scaled = 60, c_res = 57, bias = 67
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // step(4) = 12 + 8 = 20; step(6) = 18 + 20 = 38; total = 58
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    // 57 + 67 + 58 = 182
    (c_res + bias + cpp_res) as u32
}
