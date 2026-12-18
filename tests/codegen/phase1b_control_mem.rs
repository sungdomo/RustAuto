#![no_std]
#![crate_type = "lib"]

extern "C" {
    fn ext_helper(v: i32) -> i32;
}

#[no_mangle]
pub extern "C" fn sum_to_n(n: i32) -> i32 {
    let mut i = 1i32;
    let mut acc = 0i32;
    while i <= n {
        acc = acc.wrapping_add(i);
        i = i.wrapping_add(1);
    }
    acc
}

#[no_mangle]
pub unsafe extern "C" fn mmio_rw(addr: *mut u32, val: u32) -> u32 {
    core::ptr::write_volatile(addr, val);
    core::ptr::read_volatile(addr)
}

#[no_mangle]
pub extern "C" fn mix_const_shift_mul(a: i32, b: i32) -> i32 {
    let c = (a.wrapping_mul(b)) ^ 0x1234_5678u32 as i32;
    (c << 2) ^ ((c as u32 >> 3) as i32) ^ (c >> 1)
}

#[no_mangle]
pub extern "C" fn call_external(x: i32) -> i32 {
    unsafe { ext_helper(x.wrapping_add(1)) }
}
