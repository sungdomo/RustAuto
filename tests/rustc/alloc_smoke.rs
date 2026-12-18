#![no_std]
#![crate_type = "lib"]

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

#[unsafe(no_mangle)]
pub extern "C" fn alloc_sum_box(n: usize) -> u32 {
    let mut v = Vec::new();
    let mut i = 0usize;
    while i < n {
        v.push(i as u32);
        i += 1;
    }
    let mut acc = 0u32;
    for &x in v.iter() {
        acc = acc.wrapping_add(x);
    }
    let boxed = Box::new(acc);
    *boxed
}
