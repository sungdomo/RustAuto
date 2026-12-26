#![no_std]
#![no_main]
#![allow(internal_features)]
#![feature(core_intrinsics)]

use core::hint::black_box;
use core::intrinsics::{fabs, fmaf64};
use core::panic::PanicInfo;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use rustauto_tricore as tc;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[used]
static mut FLASH_DATA: u32 = 0x1020_3040;
#[used]
static mut FLASH_BSS: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata")]
static mut FLASH_SDATA: u32 = 0x1122_3344;
#[used]
#[unsafe(link_section = ".sbss")]
static mut FLASH_SBSS: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata3")]
static mut FLASH_SDATA3: u32 = 0x5566_7788;
#[used]
#[unsafe(link_section = ".sbss3")]
static mut FLASH_SBSS3: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata4")]
static mut FLASH_SDATA4: u32 = 0x99AA_BBCC;
#[used]
#[unsafe(link_section = ".sbss4")]
static mut FLASH_SBSS4: u32 = 0;

#[unsafe(link_section = ".pspr")]
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn pspr_hot_mix(a: u32, b: u32) -> u32 {
    black_box(a).wrapping_add(black_box(b)).rotate_left(3)
}

extern "C" fn isr_body() {
    tc::dsync();
}

extern "C" fn hv_body() {
    tc::lsync();
}

#[allow(deprecated)]
mod legacy_isr_trampolines {
    use super::*;

    tc::tricore_isr!(pub timer_isr => isr_body);
    tc::tricore_hv_isr!(pub hypervisor_isr => hv_body);
}
use legacy_isr_trampolines::{hypervisor_isr, timer_isr};

#[unsafe(no_mangle)]
pub unsafe extern "tricore-interrupt" fn native_timer_isr() {
    tc::dsync();
}

#[unsafe(no_mangle)]
pub unsafe extern "tricore-interrupt-trap" fn native_trap_isr() {
    tc::dsync();
}

#[unsafe(no_mangle)]
pub unsafe extern "tricore-interrupt-hv" fn native_hv_isr() {
    tc::lsync();
}

#[used]
static ISR_TABLE: [unsafe extern "C" fn(); 2] = [timer_isr, hypervisor_isr];

#[used]
static NATIVE_ISR_TABLE: [unsafe extern "tricore-interrupt" fn(); 1] = [native_timer_isr];

#[repr(transparent)]
struct VectorPtr(*const ());
unsafe impl Sync for VectorPtr {}

#[used]
static NATIVE_VECTOR_PTRS: [VectorPtr; 3] = [
    VectorPtr(native_timer_isr as *const ()),
    VectorPtr(native_trap_isr as *const ()),
    VectorPtr(native_hv_isr as *const ()),
];

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    // Fixed ENABLE / DISABLE + TC1.8 LSYNC + +hv virtualized ops + C-parity HAL primitives
    let mut atomic_word = black_box(0x1234_5678u32);
    let hal_fold = unsafe {
        tc::disable();
        tc::enable();
        tc::nop();
        tc::lsync();
        tc::hvcall::<7>();
        let vcon = tc::mfdcr::<{ tc::csfr::VCON0 }>();
        tc::mtdcr::<{ tc::csfr::VCON0 }>(vcon);
        let dummy = 0x7000_0000usize as *const u8;
        tc::cachea_wi_vm(dummy);
        let s0 = tc::swap(&mut atomic_word, 0x0000_0025);
        let s1 = tc::cmpswap(&mut atomic_word, 0x0000_0099, 0x0000_0025);
        let s2 = tc::swapmskw(&mut atomic_word, 0x0000_0006, 0x0000_000F);
        tc::ldmst(&mut atomic_word, 0x0000_00F0, 0x0000_00A0);
        tc::imaskldmst::<8, 4>(&mut atomic_word, 0x5);
        tc::st_t::<0x7000_0000, 3, 1>();
        tc::bisr::<1>();
        s0 ^ s1 ^ s2 ^ black_box(atomic_word)
    };

    // TC1.8 double-precision IEEE 754-2019 FPU (+dfpu)
    let x = black_box(3.5f64);
    let y = black_box(2.25f64);
    let sum = x + y;
    let diff = sum - y;
    let prod = diff * x;
    let quot = prod / y;
    let fma = fmaf64(quot, x, y);
    let adj = if fma > x { -fabs(fma) } else { fma };
    let di = adj as i32;

    // TC1.8 single-precision FPU (Inst{18-16} = 1H)
    let fx = black_box(1.5f32);
    let fy = black_box(2.5f32);
    let fs = fabs(fx + fy);

    // Verify reg_pair with f64
    let mut pair_out: f64;
    unsafe {
        core::arch::asm!(
            "add.df {dst}, {src}, {src}",
            dst = out(reg_pair) pair_out,
            src = in(reg_pair) x,
            options(nomem, nostack, preserves_flags),
        );
    }

    // Native TC1.8 64-bit div/rem (div64, div64.u, rem64, rem64.u)
    let sd = black_box(-1_000_000_000_007i64) / black_box(123_456_789i64);
    let sr = black_box(-1_000_000_000_013i64) % black_box(123_456_791i64);
    let ud = black_box(10_000_000_000_019u64) / black_box(987_654_321u64);
    let ur = black_box(10_000_000_000_023u64) % black_box(987_654_323u64);
    let div_fold = (sd as u32)
        .wrapping_add(sr as u32)
        .wrapping_add(ud as u32)
        .wrapping_add(ur as u32);

    // Packed 16-bit & Q-format DSP HAL wrappers
    let dsp_fold = tc::dsp::add_h(black_box(0x0003_0005), black_box(0x0004_0007))
        ^ tc::dsp::sub_h(black_box(0x0009_0008), black_box(0x0002_0003))
        ^ tc::dsp::adds_h(black_box(0x7FF0_0010), black_box(0x0020_0005))
        ^ tc::dsp::subs_h(black_box(0x8005_0010), black_box(0x0010_0005))
        ^ (tc::dsp::mul_q::<1>(black_box(0x4000_0000), black_box(0x4000_0000)) as u32)
        ^ (tc::dsp::madd_q::<1>(black_box(0x1000_0000), black_box(0x4000_0000), black_box(0x4000_0000)) as u32)
        ^ (tc::dsp::msub_q::<1>(black_box(0x5000_0000), black_box(0x4000_0000), black_box(0x4000_0000)) as u32)
        ^ (tc::dsp::ftoq31z(black_box(0.5f32), black_box(0)) as u32)
        ^ tc::dsp::q31tof(black_box(0x4000_0000), black_box(0)).to_bits();

    let sda_fold = unsafe {
        let d = read_volatile(addr_of_mut!(FLASH_DATA));
        let s0 = read_volatile(addr_of_mut!(FLASH_SDATA));
        let s3 = read_volatile(addr_of_mut!(FLASH_SDATA3));
        let s4 = read_volatile(addr_of_mut!(FLASH_SDATA4));
        let z = read_volatile(addr_of_mut!(FLASH_BSS))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS3))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS4));
        let sum = d.wrapping_add(s0).wrapping_add(s3).wrapping_add(s4).wrapping_add(z);
        write_volatile(addr_of_mut!(FLASH_BSS), sum);
        write_volatile(addr_of_mut!(FLASH_SBSS), s0);
        write_volatile(addr_of_mut!(FLASH_SBSS3), s3);
        write_volatile(addr_of_mut!(FLASH_SBSS4), s4);
        sum
    };
    let pspr_fold = black_box(pspr_hot_mix as extern "C" fn(u32, u32) -> u32)(sda_fold, 7);

    let _tbl = black_box(&ISR_TABLE as *const _);
    let _native_tbl = black_box(&NATIVE_ISR_TABLE as *const _);
    let _native_ptrs = black_box(&NATIVE_VECTOR_PTRS as *const _);
    (di as u32)
        .wrapping_add(fs as u32)
        .wrapping_add(pair_out as u32)
        .wrapping_add(div_fold)
        .wrapping_add(dsp_fold)
        .wrapping_add(pspr_fold)
        .wrapping_add(hal_fold)
}
