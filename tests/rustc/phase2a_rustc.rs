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

#[lang = "drop_glue"]
pub const unsafe fn drop_glue<T: PointeeSized>(_: &mut T) {}

impl Copy for i32 {}
impl Copy for u32 {}
impl Copy for i16 {}
impl Copy for u16 {}
impl Copy for i8 {}
impl Copy for u8 {}
impl Copy for i64 {}
impl Copy for [i32; 140] {}
impl Copy for [i32; 20] {}
impl Copy for BigFrame {}

#[rustc_intrinsic]
const fn wrapping_add<T: Copy>(a: T, b: T) -> T;

static mut COUNTER: i32 = 10;

#[no_mangle]
pub unsafe extern "C" fn rustc_subword_rw(
    p_i8: *mut i8,
    p_u8: *const u8,
    p_i16: *mut i16,
    p_u16: *const u16,
) -> i32 {
    let a = *p_i8 as i32;
    let b = *p_u8 as i32;
    let c = *p_i16 as i32;
    let d = *p_u16 as i32;
    let v = wrapping_add(wrapping_add(a, b), wrapping_add(c, d));
    *p_i8 = v as i8;
    *p_i16 = v as i16;
    v
}

#[no_mangle]
pub extern "C" fn rustc_i64_add(a: i64, b: i64) -> i64 {
    wrapping_add(a, b)
}

#[no_mangle]
pub extern "C" fn rustc_select_val(cond: i32, a: i32, b: i32) -> i32 {
    match cond {
        0 => b,
        _ => a,
    }
}

#[no_mangle]
pub unsafe extern "C" fn rustc_global_and_indirect(
    f: extern "C" fn(i32) -> i32,
    delta: i32,
) -> i32 {
    let next = wrapping_add(COUNTER, delta);
    COUNTER = next;
    f(next)
}

#[repr(C)]
pub struct BigFrame {
    pub head: i32,
    pub pad_a: [i32; 140],
    pub mid: i32,
    pub pad_b: [i32; 20],
    pub tail: i32,
}

#[no_mangle]
pub unsafe extern "C" fn rustc_large_frame(
    sink: extern "C" fn(*mut BigFrame) -> i32,
    x: i32,
) -> i32 {
    let mut frame = BigFrame {
        head: x,
        pad_a: [0; 140],
        mid: wrapping_add(x, 3),
        pad_b: [0; 20],
        tail: wrapping_add(x, 7),
    };
    let r = sink(&mut frame);
    wrapping_add(r, frame.tail)
}
