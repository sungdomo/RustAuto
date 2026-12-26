#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

use ffi::{SensorSample, c_sensor_scale, cpp_pid_eval};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sample = SensorSample {
        raw: black_box(12),
        gain: black_box(5),
    };
    let mut bias: i32 = 0;
    // scaled = 60, c_res = 57, bias = 67
    // SAFETY: `c_sensor_scale` is a C ABI function compiled into `libmixed_native.a`
    // that reads `sample` by value and writes an initialized `i32` to `bias`.
    let c_res = unsafe { c_sensor_scale(sample, &mut bias) };
    // step(4) = 12 + 8 = 20; step(6) = 18 + 20 = 38; total = 58
    // SAFETY: `cpp_pid_eval` is a C ABI wrapper over stateless C++17 arithmetic
    // compiled into `libmixed_native.a` with no pointer dereferences.
    let cpp_res = unsafe { cpp_pid_eval(black_box(4), black_box(6)) };
    // 57 + 67 + 58 = 182
    (c_res + bias + cpp_res) as u32
}
