#![no_std]
#![no_main]
#![feature(portable_simd)]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};
use core::simd::num::{SimdFloat, SimdInt};
use core::simd::{f32x4, i32x4};
use rustauto_rh850::{
    bsh, bsw, cache, callt, hsh, hsw, hvtrap, ldm_gsr, ldsr, nop, pref, rh850_ei_fxu_isr,
    rh850_ei_nested_isr, rie, satadd, satsub, sch0l, sch0r, sch1l, sch1r, sr, stm_gsr, stsr, syncm,
    trap0,
};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[unsafe(no_mangle)]
pub extern "C" fn ei_handler_body() {
    syncm();
}

#[unsafe(no_mangle)]
pub extern "C" fn fe_handler_body() {
    unsafe {
        let psw = stsr::<{ sr::PSW.0 }, { sr::PSW.1 }>();
        ldsr::<{ sr::EIPSW.0 }, { sr::EIPSW.1 }>(psw);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn banked_handler_body() {
    syncm();
}

#[allow(deprecated)]
mod legacy_isr_trampolines {
    use super::*;
    use rustauto_rh850::{rh850_banked_isr, rh850_ei_isr, rh850_fe_isr};

    rh850_ei_isr!(pub rh850_ei_trampoline => ei_handler_body);
    rh850_fe_isr!(pub rh850_fe_trampoline => fe_handler_body);
    rh850_banked_isr!(pub rh850_banked_trampoline => banked_handler_body);
}
use legacy_isr_trampolines::{rh850_banked_trampoline, rh850_ei_trampoline, rh850_fe_trampoline};
rh850_ei_nested_isr!(pub rh850_ei_nested_trampoline => ei_handler_body);
rh850_ei_fxu_isr!(pub rh850_ei_fxu_trampoline => ei_handler_body);

#[used]
static mut NATIVE_EI_TICKS: u32 = 0;

#[unsafe(no_mangle)]
pub unsafe extern "rh850-interrupt-ei" fn native_ei_isr() {
    unsafe {
        let cur = read_volatile(addr_of_mut!(NATIVE_EI_TICKS));
        write_volatile(addr_of_mut!(NATIVE_EI_TICKS), cur.wrapping_add(1));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "rh850-interrupt-fe" fn native_fe_isr() {
    unsafe {
        let psw = stsr::<{ sr::PSW.0 }, { sr::PSW.1 }>();
        ldsr::<{ sr::EIPSW.0 }, { sr::EIPSW.1 }>(psw);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "rh850-interrupt-ei-bank" fn native_banked_isr() {
    syncm();
}

#[used]
static ISR_TABLE: [unsafe extern "C" fn(); 5] = [
    rh850_ei_trampoline,
    rh850_fe_trampoline,
    rh850_banked_trampoline,
    rh850_ei_nested_trampoline,
    rh850_ei_fxu_trampoline,
];

#[used]
static NATIVE_EI_TABLE: [unsafe extern "rh850-interrupt-ei" fn(); 1] = [native_ei_isr];

#[repr(transparent)]
struct VectorPtr(*const ());
unsafe impl Sync for VectorPtr {}

#[used]
static NATIVE_VECTOR_PTRS: [VectorPtr; 3] = [
    VectorPtr(native_ei_isr as *const ()),
    VectorPtr(native_fe_isr as *const ()),
    VectorPtr(native_banked_isr as *const ()),
];

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5d_hal_ops(buf: &mut [u32; 8]) -> u32 {
    unsafe {
        let peid = stsr::<{ sr::PEID.0 }, { sr::PEID.1 }>();
        ldsr::<{ sr::EIWR.0 }, { sr::EIWR.1 }>(peid);
        nop();
        cache::<0>(buf.as_ptr().cast());
        pref::<0>(buf.as_ptr().cast());
        callt::<3>();
        trap0();
        rie();
        hvtrap::<1>();
        stm_gsr(buf.as_mut_ptr());
        ldm_gsr(buf.as_ptr());
        let x = black_box(peid ^ 0x1234_5678);
        let bit_fold = bsw(x)
            ^ bsh(x)
            ^ hsw(x)
            ^ hsh(x)
            ^ sch0r(x)
            ^ sch1r(x)
            ^ sch0l(x)
            ^ sch1l(x)
            ^ (satadd(black_box(x as i32), black_box(0x7000_0000)) as u32)
            ^ (satsub(black_box(x as i32), black_box(-0x7000_0000)) as u32);
        peid ^ bit_fold
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5d_bins(dst: u32, src: u32) -> u32 {
    (black_box(dst) & !0x0000_0FF0) | ((black_box(src) & 0xFF) << 4)
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5d_div(a: i32, b: i32, ua: u32, ub: u32) -> u32 {
    let q = black_box(a) / black_box(b);
    let uq = black_box(ua) / black_box(ub);
    (q as u32).wrapping_add(uq)
}

#[inline(never)]
pub fn rh850_5d_simd(a: f32x4, b: f32x4, iv: i32x4) -> i32x4 {
    let fv: f32x4 = black_box(iv).cast();
    let sum = (black_box(a) + black_box(b)) * fv;
    unsafe { sum.to_int_unchecked() }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5d_mac(acc: i64, a: i32, b: i32) -> i64 {
    black_box(acc).wrapping_add((black_box(a) as i64).wrapping_mul(black_box(b) as i64))
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn rh850_5d_macu(acc: u64, a: u32, b: u32) -> u64 {
    black_box(acc).wrapping_add((black_box(a) as u64).wrapping_mul(black_box(b) as u64))
}

#[inline(never)]
pub fn rh850_5d_wreg_asm(a: f32x4, b: f32x4) -> f32x4 {
    let out: f32x4;
    unsafe {
        core::arch::asm!(
            "addf.s4 {b}, {a}, {out}",
            a = in(wreg) a,
            b = in(wreg) b,
            out = out(wreg) out,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let mut gsr_buf = [0u32; 8];
    let peid = rh850_5d_hal_ops(&mut gsr_buf);
    let b = rh850_5d_bins(0x1234_5678, 0xAB);
    let d = rh850_5d_div(-99, 7, 100, 3);
    let m = rh850_5d_mac(10, -3, 7) as u32;
    let mu = rh850_5d_macu(10, 3, 7) as u32;
    let v = rh850_5d_simd(
        f32x4::from_array([1.0, 2.0, 3.0, 4.0]),
        f32x4::from_array([0.5, 1.5, 2.5, 3.5]),
        i32x4::from_array([2, 2, 2, 2]),
    );
    let va = v.to_array();
    let wa = rh850_5d_wreg_asm(
        f32x4::from_array([1.0, 2.0, 3.0, 4.0]),
        f32x4::from_array([5.0, 6.0, 7.0, 8.0]),
    )
    .to_array();
    let _native_tbl = black_box(&NATIVE_EI_TABLE as *const _);
    let _native_ptrs = black_box(&NATIVE_VECTOR_PTRS as *const _);
    peid.wrapping_add(b)
        .wrapping_add(d)
        .wrapping_add(m)
        .wrapping_add(mu)
        .wrapping_add(va[0] as u32)
        .wrapping_add(wa[0] as u32)
}
