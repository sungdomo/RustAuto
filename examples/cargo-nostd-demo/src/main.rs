#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

static COUNTER: AtomicU32 = AtomicU32::new(10);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let prev = COUNTER.fetch_add(black_box(15), Ordering::SeqCst);
    let cur = COUNTER.load(Ordering::Acquire);
    let q = (black_box(125u32) / black_box(5u32))
        .wrapping_add(prev)
        .wrapping_add(cur);
    let fp = ((black_box(3.5f32) * black_box(4.0f32)) + black_box(2.0f32)) as u32;
    q.wrapping_add(fp) // 25 + 10 + 25 + 16 = 76
}
