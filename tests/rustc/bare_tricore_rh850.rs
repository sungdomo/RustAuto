#![allow(internal_features)]
#![feature(no_core, lang_items, intrinsics, auto_traits)]
#![no_core]
#![crate_type = "lib"]

#[lang = "pointee_sized"]
pub trait PointeeSized {}

#[lang = "meta_sized"]
pub trait MetaSized: PointeeSized {}

#[lang = "sized"]
pub trait Sized: MetaSized {}

#[lang = "copy"]
pub trait Copy {}

#[lang = "freeze"]
unsafe auto trait Freeze {}

impl Copy for i32 {}

#[rustc_intrinsic]
const fn wrapping_add<T: Copy>(a: T, b: T) -> T;

#[rustc_intrinsic]
const fn wrapping_sub<T: Copy>(a: T, b: T) -> T;

#[no_mangle]
pub extern "C" fn ret_five() -> i32 {
    5
}

#[no_mangle]
pub extern "C" fn add_two(a: i32, b: i32) -> i32 {
    wrapping_add(a, b)
}

#[no_mangle]
pub extern "C" fn sub_two(a: i32, b: i32) -> i32 {
    wrapping_sub(a, b)
}
