#![no_std]
#![crate_type = "lib"]

use core::hint::black_box;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tricore_abi_probe(
    p0: *const u32,
    x1: i32,
    p2: *const u32,
    y3: i64,
    x4: i32,
) -> *const u32 {
    let a = unsafe { *p0 };
    let b = unsafe { *p2 };
    let y3_folded = (y3 as u32).wrapping_add((y3 >> 32) as u32);
    let acc = a
        .wrapping_add(b)
        .wrapping_add(x1 as u32)
        .wrapping_add(y3_folded)
        .wrapping_add(x4 as u32);
    p0.wrapping_add(black_box(acc as usize) & 0x3)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rh850_abi_probe(
    p0: *const u32,
    y1: i64,
    x2: u32,
    x3: i32,
) -> u64 {
    let v = unsafe { *p0 } as u64;
    v.wrapping_add(y1 as u64)
        .wrapping_add(x2 as u64)
        .wrapping_add(x3 as u64)
}
