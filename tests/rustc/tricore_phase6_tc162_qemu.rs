#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use rustauto_tricore as tc;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    // 1. Fixed ENABLE / DISABLE / DISABLE d / RESTORE d + HAL barriers + MFCR
    let prev = unsafe { tc::disable_and_save() };
    tc::dsync();
    tc::isync();
    unsafe { tc::restore(prev) };
    let _psw = unsafe { tc::mfcr::<{ tc::csfr::PSW }>() };

    // 2. Min/Max/Abs & Saturating ALU
    let a = black_box(-17i32);
    let b = black_box(25i32);
    let s_abs = a.wrapping_abs() as u32;
    let s_min = a.min(b) as u32;
    let s_max = a.max(b) as u32;
    let u_sat = black_box(0xFFFF_FFF0u32).saturating_add(0x40);
    let i_sat = black_box(i32::MAX - 5).saturating_add(20);
    let s_sub = black_box(5u32).saturating_sub(20);

    // 3. Bit ops: clz, popcnt.w, bswap (shuffle 0x01B), bitreverse (shuffle 0x11B), rotl/rotr (dextr)
    let x = black_box(0x1234_5678u32);
    let lz = x.leading_zeros();
    let pop = x.count_ones();
    let bs = x.swap_bytes();
    let br = x.reverse_bits();
    let rl = x.rotate_left(8);
    let rr = x.rotate_right(8);

    // 4. 64-bit carry-chain (addx/addc, subx/subc) & widening multiply/MAC
    let p = black_box(0x0000_0001_0000_0005u64);
    let q = black_box(0x0000_0002_FFFF_FFFFu64);
    let sum64 = p.wrapping_add(q);
    let diff64 = sum64.wrapping_sub(q);
    let prod64 = (black_box(0x0001_0002u32) as u64) * (black_box(0x0003_0004u32) as u64);
    let mac64 = diff64.wrapping_add(prod64);
    let base = black_box(0x0000_0005_0000_0020u64);
    let msub64 = base.wrapping_sub(
        (black_box(0x0001_0002u32) as u64) * (black_box(0x0003_0004u32) as u64),
    );

    // 5. Sign extension in register (extr)
    let raw = black_box(0x0000_00FEu32);
    let sx8 = (raw as i8) as i32 as u32;
    let sx16 = (black_box(0x0000_FF80u32) as i16) as i32 as u32;

    // 6. Packed 16-bit halfword & Q-format fractional DSP wrappers
    // (Note: qemu-system-tricore tc37x does not emulate ftoq31/ftoq31z/q31tof;
    // those are verified in tricore_phase6_tc18_isa.s and tricore_phase6_tc18_hal_dfpu.rs.)
    let dsp = tc::dsp::add_h(black_box(0x0003_0005), black_box(0x0004_0007))
        ^ tc::dsp::sub_h(black_box(0x0009_0008), black_box(0x0002_0003))
        ^ tc::dsp::adds_h(black_box(0x7FF0_0010), black_box(0x0020_0005))
        ^ tc::dsp::subs_h(black_box(0x8005_0010), black_box(0x0010_0005))
        ^ (tc::dsp::mul_q::<1>(black_box(0x4000_0000), black_box(0x4000_0000)) as u32)
        ^ (tc::dsp::madd_q::<1>(black_box(0x1000_0000), black_box(0x4000_0000), black_box(0x4000_0000)) as u32)
        ^ (tc::dsp::msub_q::<1>(black_box(0x5000_0000), black_box(0x4000_0000), black_box(0x4000_0000)) as u32);

    let mut acc = 0u32;
    acc = acc.wrapping_add(s_abs ^ s_min ^ s_max ^ s_sub);
    acc = acc.wrapping_add(u_sat ^ (i_sat as u32));
    acc = acc.wrapping_add(lz ^ pop ^ bs ^ br ^ rl ^ rr);
    acc = acc.wrapping_add((mac64 as u32) ^ ((mac64 >> 32) as u32));
    acc = acc.wrapping_add((msub64 as u32) ^ ((msub64 >> 32) as u32));
    acc = acc.wrapping_add(sx8 ^ sx16);
    acc = acc.wrapping_add(dsp);
    acc
}
