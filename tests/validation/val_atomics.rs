#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicU16, AtomicU32, AtomicU8, Ordering, fence,
};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

static AU32: AtomicU32 = AtomicU32::new(10);
static AI32: AtomicI32 = AtomicI32::new(-5);
static AU16: AtomicU16 = AtomicU16::new(0x1234);
static AU8: AtomicU8 = AtomicU8::new(0x41);
static ABOOL: AtomicBool = AtomicBool::new(false);
static mut VAL_A: u32 = 111;
static mut VAL_B: u32 = 222;
static APTR: AtomicPtr<u32> = AtomicPtr::new(core::ptr::null_mut());

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let mut acc: u32 = 0;

    fence(Ordering::SeqCst);
    fence(Ordering::Acquire);
    fence(Ordering::Release);

    // 32-bit unsigned atomic operations
    acc = acc.wrapping_add(black_box(AU32.load(Ordering::Acquire))); // +10 -> 10
    AU32.store(black_box(25), Ordering::Release);
    let old_swap = AU32.swap(black_box(40), Ordering::SeqCst);
    acc = acc.wrapping_add(old_swap); // +25 -> 35

    let cas_err = match AU32.compare_exchange(
        black_box(99),
        black_box(77),
        Ordering::SeqCst,
        Ordering::Acquire,
    ) {
        Ok(v) => v.wrapping_add(1000),
        Err(v) => v,
    };
    acc = acc.wrapping_add(cas_err); // +40 -> 75

    let cas_ok = match AU32.compare_exchange(
        black_box(40),
        black_box(77),
        Ordering::SeqCst,
        Ordering::Acquire,
    ) {
        Ok(v) => v,
        Err(v) => v.wrapping_add(2000),
    };
    acc = acc.wrapping_add(cas_ok); // +40 -> 115

    let mut cur = 77u32;
    loop {
        match AU32.compare_exchange_weak(
            cur,
            black_box(80),
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(v) => {
                acc = acc.wrapping_add(v); // +77 -> 192
                break;
            }
            Err(actual) => cur = actual,
        }
    }

    acc = acc.wrapping_add(AU32.fetch_add(black_box(15), Ordering::SeqCst)); // +80 -> 272 (now 95)
    acc = acc.wrapping_add(AU32.fetch_sub(black_box(5), Ordering::AcqRel)); // +95 -> 367 (now 90)
    acc = acc.wrapping_add(AU32.fetch_or(black_box(0x0F), Ordering::Relaxed)); // +90 -> 457 (now 95=0x5F)
    acc = acc.wrapping_add(AU32.fetch_and(black_box(0x3F), Ordering::Acquire)); // +95 -> 552 (now 31=0x1F)
    acc = acc.wrapping_add(AU32.fetch_xor(black_box(0x10), Ordering::Release)); // +31 -> 583 (now 15=0x0F)
    acc = acc.wrapping_add(AU32.fetch_max(black_box(50), Ordering::SeqCst)); // +15 -> 598 (now 50)
    acc = acc.wrapping_add(AU32.fetch_min(black_box(20), Ordering::SeqCst)); // +50 -> 648 (now 20)
    acc = acc.wrapping_add(AU32.load(Ordering::SeqCst)); // +20 -> 668

    // Signed 32-bit atomics (fetch_min/fetch_max signed semantics)
    let ai_old1 = AI32.fetch_add(black_box(12), Ordering::SeqCst); // -5 -> 7
    let ai_old2 = AI32.fetch_min(black_box(-10), Ordering::SeqCst); // 7 -> -10
    let ai_old3 = AI32.fetch_max(black_box(-2), Ordering::SeqCst); // -10 -> -2
    let ai_cur = AI32.load(Ordering::Acquire); // -2
    acc = acc.wrapping_add((ai_old1 + ai_old2 + ai_old3 + ai_cur + 100) as u32); // +90 -> 758

    // 16-bit partword CAS loop + fetch_add
    let u16_old = AU16.fetch_add(black_box(0x0100), Ordering::SeqCst); // 0x1234 -> 0x1334
    acc = acc.wrapping_add(u16_old as u32); // +0x1234 (4660) -> 5418
    let u16_cas_err = match AU16.compare_exchange(
        black_box(0x0000),
        black_box(0x9999),
        Ordering::SeqCst,
        Ordering::Relaxed,
    ) {
        Ok(v) => v as u32,
        Err(v) => (v as u32).wrapping_add(1),
    };
    acc = acc.wrapping_add(u16_cas_err); // +0x1335 (4917) -> 10335
    let u16_cas_ok = match AU16.compare_exchange(
        black_box(0x1334),
        black_box(0x5678),
        Ordering::SeqCst,
        Ordering::Relaxed,
    ) {
        Ok(v) => v as u32,
        Err(_) => 0,
    };
    acc = acc.wrapping_add(u16_cas_ok); // +0x1334 (4916) -> 15251
    acc = acc.wrapping_add(AU16.load(Ordering::Relaxed) as u32); // +0x5678 (22136) -> 37387

    // 8-bit partword CAS loop + AtomicBool
    let u8_old1 = AU8.fetch_or(black_box(0x20), Ordering::SeqCst); // 0x41 -> 0x61
    let u8_old2 = AU8.fetch_sub(black_box(1), Ordering::SeqCst); // 0x61 -> 0x60
    let u8_cas = match AU8.compare_exchange(
        black_box(0x60),
        black_box(0x7A),
        Ordering::SeqCst,
        Ordering::Relaxed,
    ) {
        Ok(v) => v as u32,
        Err(_) => 0,
    };
    acc = acc.wrapping_add(u8_old1 as u32 + u8_old2 as u32 + u8_cas + AU8.load(Ordering::Acquire) as u32);
    // + (65 + 97 + 96 + 122 = 380) -> 37767

    let b_ok = match ABOOL.compare_exchange(
        black_box(false),
        black_box(true),
        Ordering::SeqCst,
        Ordering::Acquire,
    ) {
        Ok(false) => 1u32,
        _ => 0u32,
    };
    acc = acc.wrapping_add(b_ok + if ABOOL.load(Ordering::Acquire) { 2 } else { 0 }); // +3 -> 37770

    // AtomicPtr load/store/CAS
    unsafe {
        let p_a = &raw mut VAL_A;
        let p_b = &raw mut VAL_B;
        APTR.store(p_a, Ordering::Release);
        let switched = APTR.compare_exchange(p_a, p_b, Ordering::SeqCst, Ordering::Acquire).is_ok();
        let loaded_ptr = APTR.load(Ordering::Acquire);
        let val = if switched && !loaded_ptr.is_null() {
            black_box(*loaded_ptr)
        } else {
            0
        };
        acc = acc.wrapping_add(val); // +222 -> 37992
    }

    black_box(acc)
}
