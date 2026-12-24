#![no_std]

#[panic_handler]
fn _panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_safety_decision(speed_ok: i32, obstacle: i32, manual_override: i32) -> i32 {
    if speed_ok != 0 && (obstacle != 0 || manual_override != 0) {
        1
    } else {
        0
    }
}
