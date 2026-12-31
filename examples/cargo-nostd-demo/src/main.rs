#![no_std]
#![no_main]

use core::fmt::{self, Write};
use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU32, Ordering};

unsafe extern "C" {
    fn _rustauto_write(buf: *const u8, len: usize) -> usize;
    fn _halt() -> !;
}

struct RttConsole;

impl Write for RttConsole {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if !s.is_empty() {
            // SAFETY: `_rustauto_write` is a C runtime/BSP hook that writes a byte slice to the console.
            unsafe {
                _rustauto_write(s.as_ptr(), s.len());
            }
        }
        Ok(())
    }
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let mut console = RttConsole;
    let _ = writeln!(console, "PANIC: {info}");
    // SAFETY: `_halt` is the BSP terminal halt symbol reached on fatal exit.
    unsafe { _halt() }
}

static COUNTER: AtomicU32 = AtomicU32::new(10);

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let prev = COUNTER.fetch_add(black_box(15), Ordering::SeqCst);
    let cur = COUNTER.load(Ordering::Acquire);
    let q = (black_box(125u32) / black_box(5u32))
        .wrapping_add(prev)
        .wrapping_add(cur);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "constant positive in-range f32 result (16.0) fits in u32"
    )]
    let fp = ((black_box(3.5f32) * black_box(4.0f32)) + black_box(2.0f32)) as u32;
    q.wrapping_add(fp) // 25 + 10 + 25 + 16 = 76
}
