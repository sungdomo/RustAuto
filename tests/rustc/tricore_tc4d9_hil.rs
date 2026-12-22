#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use rustauto_tricore as tc;

#[repr(C)]
struct HilResult {
    magic: u32,
    done: u32,
    fnv1a: u32,
    u64_lo: u32,
    u64_hi: u32,
    div64_fold: u32,
    fpu_bits: u32,
    fpu_int: u32,
    dfpu_lo: u32,
    dfpu_hi: u32,
    dsp_fold: u32,
    fib10: u32,
    cpu_id: u32,
    core_id: u32,
}

const MAILBOX_ADDR: usize = 0x7003_0000;
const LABEL: &[u8] = b"RustAuto-TC1.8-TC4D9XP";

#[inline(never)]
fn fnv1a_32(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    let mut i = 0;
    while i < data.len() {
        h ^= data[i] as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += 1;
    }
    h
}

#[inline(never)]
fn fib(n: u32) -> u32 {
    if n <= 1 {
        n
    } else {
        fib(n - 1).wrapping_add(fib(n - 2))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() {
    tc::lsync();

    let fnv = fnv1a_32(black_box(LABEL));

    let a: u64 = black_box(0x1234_5678u64);
    let b: u64 = black_box(0x9ABC_DEF1u64);
    let m: u64 = black_box(0x0F0F_F0F0_1357_9BDFu64);
    let u64_val = a.wrapping_mul(b) ^ m;

    // Native TC1.8 64-bit div/rem (div64, rem64, div64.u, rem64.u)
    let sd = black_box(-1_000_000_000_007i64) / black_box(123_456_789i64);
    let sr = black_box(-1_000_000_000_013i64) % black_box(123_456_791i64);
    let ud = black_box(10_000_000_000_019u64) / black_box(987_654_321u64);
    let ur = black_box(10_000_000_000_023u64) % black_box(987_654_323u64);
    let div64_fold = (sd as u32)
        .wrapping_add(sr as u32)
        .wrapping_add(ud as u32)
        .wrapping_add(ur as u32);

    // TC1.8 single-precision FPU (Inst{18-16} = 1H)
    let x: f32 = black_box(3.5f32);
    let y: f32 = black_box(4.0f32);
    let f_res = (x * y + black_box(2.0f32)) / black_box(2.0f32);

    // TC1.8 double-precision FPU (Inst{18-16} = 2H, +dfpu)
    let dx: f64 = black_box(3.5f64);
    let dy: f64 = black_box(2.25f64);
    let d_res = (dx * dy + black_box(1.125f64)) / black_box(2.0f64);
    let d_bits = d_res.to_bits();

    // TC1.8 packed 16-bit & Q-format DSP
    let dsp_fold = tc::dsp::add_h(black_box(0x0003_0005), black_box(0x0004_0007))
        ^ tc::dsp::adds_h(black_box(0x7FF0_0010), black_box(0x0020_0005))
        ^ tc::dsp::subs_h(black_box(0x8005_0010), black_box(0x0010_0005))
        ^ (tc::dsp::mul_q::<1>(black_box(0x4000_0000), black_box(0x4000_0000)) as u32);

    // Nested call exercising hardware CSA save/restore
    let fib10 = fib(black_box(10));

    // Live TC4D9XP Core Special Function Registers
    let cpu_id = unsafe { tc::mfcr::<{ tc::csfr::CPU_ID }>() };
    let core_id = unsafe { tc::mfcr::<{ tc::csfr::CORE_ID }>() };

    let out = MAILBOX_ADDR as *mut HilResult;
    unsafe {
        core::ptr::write_volatile(
            out,
            HilResult {
                magic: 0x5255_5354,
                done: 0xCAFE_BABE,
                fnv1a: fnv,
                u64_lo: u64_val as u32,
                u64_hi: (u64_val >> 32) as u32,
                div64_fold,
                fpu_bits: f_res.to_bits(),
                fpu_int: f_res as u32,
                dfpu_lo: d_bits as u32,
                dfpu_hi: (d_bits >> 32) as u32,
                dsp_fold,
                fib10,
                cpu_id,
                core_id,
            },
        );
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    tc::debug();
    loop {}
}
