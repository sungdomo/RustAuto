#![no_std]
#![crate_type = "lib"]

use core::hint::black_box;

#[unsafe(no_mangle)]
pub extern "C" fn fpu_arith(a: f32, b: f32, c: f32) -> f32 {
    let sum = black_box(a) + black_box(b);
    let diff = black_box(sum) - black_box(c);
    let prod = black_box(diff) * black_box(a);
    black_box(prod) / black_box(b)
}

#[unsafe(no_mangle)]
pub extern "C" fn fpu_conv_cmp(x: f32, n: i32, u: u32) -> i32 {
    let fn_val = black_box(n) as f32;
    let fu_val = black_box(u) as f32;
    let chosen = if black_box(x) < black_box(fn_val) {
        black_box(fu_val)
    } else {
        black_box(x)
    };
    let eq_bonus = if black_box(chosen) == black_box(fn_val) {
        1i32
    } else {
        0i32
    };
    let trunc_s = black_box(chosen) as i32;
    let trunc_u = black_box(chosen) as u32;
    trunc_s.wrapping_add(trunc_u as i32).wrapping_add(eq_bonus)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn irq_critical_section(val: &mut u32) -> u32 {
    #[cfg(target_arch = "tricore")]
    unsafe {
        core::arch::asm!("disable", options(nomem, preserves_flags));
    }
    #[cfg(target_arch = "rh850")]
    unsafe {
        core::arch::asm!("di", options(nomem, preserves_flags));
    }
    let next = black_box(*val).wrapping_add(1);
    *val = next;
    #[cfg(target_arch = "tricore")]
    unsafe {
        core::arch::asm!("enable", options(nomem, preserves_flags));
    }
    #[cfg(target_arch = "rh850")]
    unsafe {
        core::arch::asm!("ei", options(nomem, preserves_flags));
    }
    next
}
