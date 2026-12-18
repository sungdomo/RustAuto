#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

static WEIGHTS: [u32; 4] = [3, 5, 7, 11];

#[unsafe(link_section = ".vectortable")]
#[used]
static RESET_VECTOR: [u32; 4] = [0; 4];

#[inline(never)]
fn mix_i64(a: i64, b: i64) -> i64 {
    black_box(a).wrapping_mul(b).wrapping_add(17)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sum: u32 = WEIGHTS.iter().copied().sum();
    let opt = if sum > 0 { Some(sum as i64) } else { None };
    let val = match opt {
        Some(v) => mix_i64(v, 3),
        None => 0,
    };
    val as u32
}

#[unsafe(link_section = ".text._start")]
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    let _res = black_box(rust_main());
    loop {}
}
