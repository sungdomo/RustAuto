#![no_std]
#![no_main]
#![allow(internal_features)]
#![feature(core_intrinsics)]

use core::hint::black_box;
use core::intrinsics::{fabs, fmaf64};
use core::panic::PanicInfo;
use rustauto_tricore as tc;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

extern "C" fn isr_body() {
    tc::dsync();
}

extern "C" fn hv_body() {
    tc::lsync();
}

tc::tricore_isr!(pub timer_isr => isr_body);
tc::tricore_hv_isr!(pub hypervisor_isr => hv_body);

#[used]
static ISR_TABLE: [unsafe extern "C" fn(); 2] = [timer_isr, hypervisor_isr];

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    // Fixed ENABLE / DISABLE + TC1.8 LSYNC + +hv virtualized ops + reg_pair inline asm
    unsafe {
        tc::disable();
        tc::enable();
        tc::lsync();
        tc::hvcall::<7>();
        let vcon = tc::mfdcr::<{ tc::csfr::VCON0 }>();
        tc::mtdcr::<{ tc::csfr::VCON0 }>(vcon);
        let dummy = 0x7000_0000usize as *const u8;
        tc::cachea_wi_vm(dummy);
    }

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

    let _tbl = black_box(&ISR_TABLE as *const _);
    (di as u32)
        .wrapping_add(fs as u32)
        .wrapping_add(pair_out as u32)
}
