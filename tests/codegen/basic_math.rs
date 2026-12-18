#![no_std]
#![crate_type = "lib"]

#[no_mangle]
pub extern "C" fn ret_five() -> i32 {
    5
}

#[no_mangle]
pub extern "C" fn add_two(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}

#[no_mangle]
pub extern "C" fn sub_two(a: i32, b: i32) -> i32 {
    a.wrapping_sub(b)
}
