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
pub struct MixedPI {
    pub p: *const i32,
    pub n: i32,
}

unsafe extern "C" {
    #[link_name = "_rh_scalars"]
    fn rh_scalars(a: u32, b: u32, c: u32, d: u32) -> u32;
    #[link_name = "_rh_many_args"]
    fn rh_many_args(a: u32, b: u32, c: u32, d: u32, e: u32, f: u32) -> u32;
    #[link_name = "_rh_add_f32"]
    fn rh_add_f32(a: f32, b: f32) -> f32;
    #[link_name = "_rh_add_f64"]
    fn rh_add_f64(a: f64, b: f64) -> f64;
    #[link_name = "_rh_sum_pair"]
    fn rh_sum_pair(p: Pair) -> u32;
    #[link_name = "_rh_eval_mixed"]
    fn rh_eval_mixed(m: MixedPI) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    unsafe {
        let v: i32 = 13;
        let a = rh_scalars(1, 2, 3, 4);
        let b = rh_many_args(1, 2, 3, 4, 5, 6);
        let c = rh_add_f32(2.5, 1.5) as u32;
        let d = rh_add_f64(1.25, 2.75) as u32;
        let e = rh_sum_pair(Pair { a: 7, b: 11 });
        let f = rh_eval_mixed(MixedPI { p: &v, n: 8 }) as u32;
        a + b + c + d + e + f
    }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}
