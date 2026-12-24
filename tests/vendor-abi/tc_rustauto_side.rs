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

#[repr(C)]
#[derive(Copy, Clone)]
pub struct TwoPtr {
    pub a: *const i32,
    pub b: *const i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Big {
    pub w: [u32; 4],
}

#[repr(C)]
pub struct AbiMailbox {
    pub magic: u32,
    pub pass_mask: u32,
    pub fail_mask: u32,
    pub values: [u32; 10],
    pub reserved: [u32; 3],
}

unsafe extern "C" {
    static mut __MAILBOX_BEGIN: u32;

    fn tc_gcc_mix(p0: *const u32, x1: i32, p2: *const u32, y3: i64, x4: i32) -> *const u32;
    fn tc_gcc_make_pair(a: u32, b: u32) -> Pair;
    fn tc_gcc_sum_pair(p: Pair) -> u32;
    fn tc_gcc_make_mixed(p: *const i32, n: i32) -> MixedPI;
    fn tc_gcc_eval_mixed(m: MixedPI) -> i32;
    fn tc_gcc_make_twoptr(a: *const i32, b: *const i32) -> TwoPtr;
    fn tc_gcc_sum_twoptr(t: TwoPtr) -> i32;
    fn tc_gcc_make_big(seed: u32) -> Big;
    fn tc_gcc_sum_big(b: Big) -> u32;
    fn tc_gcc_add_i64(a: i64, b: i64) -> i64;
    fn tc_gcc_add_f32(a: f32, b: f32) -> f32;
    fn tc_gcc_add_f64(a: f64, b: f64) -> f64;
    fn tc_gcc_many_args(a: u32, b: u32, c: u32, d: u32, e: u32, f: u32) -> u32;
    fn tc_gcc_vararg_sum(n: u32, ...) -> u32;
    fn tc_gcc_chain(x: u32, y: u32, p: *const u32) -> u32;
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rust_abi_cb(x: u32, y: u32, ptr: *const u32) -> u32 {
    unsafe { x.wrapping_mul(5).wrapping_add(y).wrapping_add(*ptr) }
}

#[inline(always)]
fn check(mb: *mut AbiMailbox, idx: usize, got: u32, exp: u32) {
    unsafe {
        core::ptr::write_volatile(&mut (*mb).values[idx], got);
        if got == exp {
            let m = core::ptr::read_volatile(&(*mb).pass_mask);
            core::ptr::write_volatile(&mut (*mb).pass_mask, m | (1u32 << idx));
        } else {
            let m = core::ptr::read_volatile(&(*mb).fail_mask);
            core::ptr::write_volatile(&mut (*mb).fail_mask, m | (1u32 << idx));
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    unsafe {
        let mb = core::ptr::addr_of_mut!(__MAILBOX_BEGIN) as *mut AbiMailbox;
        core::ptr::write_volatile(&mut (*mb).magic, 0xAB10_4D90);
        core::ptr::write_volatile(&mut (*mb).pass_mask, 0);
        core::ptr::write_volatile(&mut (*mb).fail_mask, 0);

        // 0: mixed ptr/data + 64-bit even-pair split + d5 backfill + a2 ptr return
        let arr: [u32; 4] = [10, 20, 30, 40];
        // acc = 10 + 30 + 5 + 2 + 1 + 5 = 53; 53 & 3 = 1 -> arr[1] = 20
        let r0 = *tc_gcc_mix(arr.as_ptr(), 5, arr.as_ptr().add(2), 0x0000_0001_0000_0002, 5);
        check(mb, 0, r0, 20);

        // 1: <= 8B int struct (Pair) return + arg
        let p = tc_gcc_make_pair(4, 6); // {15, 29}
        let r1 = tc_gcc_sum_pair(p); // 15*3 + 29 = 74
        check(mb, 1, r1, 74);

        // 2: <= 8B MixedPI { *const i32, i32 } return + arg
        let va: i32 = 13;
        let vb: i32 = 29;
        let m = tc_gcc_make_mixed(&va, 8); // {&va, 15}
        let r2 = tc_gcc_eval_mixed(m) as u32; // 28
        check(mb, 2, r2, 28);

        // 3: <= 8B TwoPtr { *const i32, *const i32 } return + arg
        let tp = tc_gcc_make_twoptr(&va, &vb); // {&vb, &va}
        let r3 = tc_gcc_sum_twoptr(tp) as u32; // 29*2 + 13 = 71
        check(mb, 3, r3, 71);

        // 4: 16B Big struct sret + indirect arg
        let big = tc_gcc_make_big(5); // {5, 15, 25, 35}
        let r4 = tc_gcc_sum_big(big); // 80
        check(mb, 4, r4, 80);

        // 5: i64 even-pair arg + return across 32-bit carry
        let s64 = tc_gcc_add_i64(0x0000_0001_FFFF_FF10, 0x0000_0002_0000_0123);
        let ok5 = if s64 == 0x0000_0004_0000_0033 { 1u32 } else { 0u32 };
        check(mb, 5, ok5, 1);

        // 6: f32 + f64 DFPU arg/return
        let f32r = tc_gcc_add_f32(2.5, 1.5);
        let f64r = tc_gcc_add_f64(1.25, 2.5);
        let ok6 = if f32r.to_bits() == 4.0f32.to_bits() && f64r.to_bits() == 3.75f64.to_bits() {
            1
        } else {
            0
        };
        check(mb, 6, ok6, 1);

        // 7: 6-arg stack spill ([sp+0], [sp+4])
        // 1 + 4 + 9 + 16 + 25 + 36 = 91
        let r7 = tc_gcc_many_args(1, 2, 3, 4, 5, 6);
        check(mb, 7, r7, 91);

        // 8: stack-only varargs
        let r8 = tc_gcc_vararg_sum(5, 10u32, 20u32, 30u32, 40u32, 50u32);
        check(mb, 8, r8, 150);

        // 9: 3-way chain rust_main -> GCC -> rustc -> Clang -> GCC
        // r = rust_abi_cb(4, 7, &10) = 4*5 + 7 + 10 = 37
        // arr=[1,2,3,4], acc=1+2+1+2+1+3=10 -> 10&3=2 -> *p = 3
        // sum_big(10) = 10+20+30+40 = 100
        // c = (37^3) + 5 + 4 + 5 + 6 + 3 + 100 = 38 + 123 = 161
        // total = 37 + 161 = 198
        let r9 = tc_gcc_chain(3, 5, arr.as_ptr());
        check(mb, 9, r9, 198);

        core::ptr::read_volatile(&(*mb).fail_mask)
    }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {}
}
