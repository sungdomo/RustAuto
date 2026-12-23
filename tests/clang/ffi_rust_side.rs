#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Pair {
    pub a: u32,
    pub b: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Big {
    pub w: [u32; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MixedPI {
    pub p: *const i32,
    pub n: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct TwoPtr {
    pub a: *const i32,
    pub b: *const i32,
}

unsafe extern "C" {
    fn c_sum_pair(p: Pair) -> u32;
    fn c_make_pair(a: u32, b: u32) -> Pair;
    fn c_sum_big(b: Big) -> u32;
    fn c_make_big(seed: u32) -> Big;
    fn c_vararg_sum(n: u32, ...) -> u32;
    fn c_add_f32(a: f32, b: f32) -> f32;
    fn c_mixed_pi_eval(m: MixedPI) -> i32;
    fn c_two_ptr_sum(t: TwoPtr) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_callback(x: u32, y: u32) -> u32 {
    x.wrapping_mul(3).wrapping_add(y)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    unsafe {
        let p = c_make_pair(4, 6);        // {7, 11}
        let s1 = c_sum_pair(p);           // 7*3 + 11 = 32
        let b = c_make_big(5);            // {5, 15, 25, 35}
        let s2 = c_sum_big(b);            // 80
        let s3 = c_vararg_sum(3u32, 10u32, 20u32, 30u32); // 60
        let f = c_add_f32(2.5f32, 1.5f32); // 4.0
        let s4 = if f.to_bits() == 4.0f32.to_bits() { 100u32 } else { 0u32 };
        let va: i32 = 13;
        let vb: i32 = 29;
        let s5 = c_mixed_pi_eval(MixedPI { p: &va, n: 8 }) as u32; // 21
        let s6 = c_two_ptr_sum(TwoPtr { a: &va, b: &vb }) as u32; // 42
        // Expected: 32 + 80 + 60 + 100 + 21 + 42 = 335
        s1.wrapping_add(s2)
            .wrapping_add(s3)
            .wrapping_add(s4)
            .wrapping_add(s5)
            .wrapping_add(s6)
    }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}
