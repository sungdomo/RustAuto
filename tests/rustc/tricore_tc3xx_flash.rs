#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

#[used]
static mut FLASH_DATA: u32 = 0x1020_3040;
#[used]
static mut FLASH_BSS: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata")]
static mut FLASH_SDATA: u32 = 0x1122_3344;
#[used]
#[unsafe(link_section = ".sbss")]
static mut FLASH_SBSS: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata3")]
static mut FLASH_SDATA3: u32 = 0x5566_7788;
#[used]
#[unsafe(link_section = ".sbss3")]
static mut FLASH_SBSS3: u32 = 0;

#[used]
#[unsafe(link_section = ".sdata4")]
static mut FLASH_SDATA4: u32 = 0x99AA_BBCC;
#[used]
#[unsafe(link_section = ".sbss4")]
static mut FLASH_SBSS4: u32 = 0;

#[unsafe(link_section = ".pspr")]
#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn pspr_hot_mix(a: u32, b: u32) -> u32 {
    black_box(a).wrapping_add(black_box(b)).rotate_left(3)
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    let sda_fold = unsafe {
        let d = read_volatile(addr_of_mut!(FLASH_DATA));
        let s0 = read_volatile(addr_of_mut!(FLASH_SDATA));
        let s3 = read_volatile(addr_of_mut!(FLASH_SDATA3));
        let s4 = read_volatile(addr_of_mut!(FLASH_SDATA4));
        let z = read_volatile(addr_of_mut!(FLASH_BSS))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS3))
            ^ read_volatile(addr_of_mut!(FLASH_SBSS4));
        let sum = d.wrapping_add(s0).wrapping_add(s3).wrapping_add(s4).wrapping_add(z);
        write_volatile(addr_of_mut!(FLASH_BSS), sum);
        write_volatile(addr_of_mut!(FLASH_SBSS), s0);
        write_volatile(addr_of_mut!(FLASH_SBSS3), s3);
        write_volatile(addr_of_mut!(FLASH_SBSS4), s4);
        sum
    };
    let hot = black_box(pspr_hot_mix as extern "C" fn(u32, u32) -> u32)(sda_fold, 7);
    hot
}
