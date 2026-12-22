#![no_std]
#![no_main]

use core::hint::black_box;
use core::panic::PanicInfo;
use core::ptr::write_volatile;
use rustauto_rh850 as rh;

#[repr(C)]
pub struct HilMailbox {
    pub magic: u32,
    pub version: u32,
    pub peid: u32,
    pub fib10: u32,
    pub sum64_lo: u32,
    pub sum64_hi: u32,
    pub f32_bits: u32,
    pub f64_lo: u32,
    pub f64_hi: u32,
    pub crc32: u32,
    pub status: u32,
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".hil_mailbox")]
pub static mut HIL_MAILBOX: HilMailbox = HilMailbox {
    magic: 0,
    version: 0,
    peid: 0,
    fib10: 0,
    sum64_lo: 0,
    sum64_hi: 0,
    f32_bits: 0,
    f64_lo: 0,
    f64_hi: 0,
    crc32: 0,
    status: 0,
};

#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn fib(n: u32) -> u32 {
    let n = black_box(n);
    if n <= 1 {
        n
    } else {
        fib(n - 1) + fib(n - 2)
    }
}

fn crc32_update(mut crc: u32, byte: u8) -> u32 {
    crc ^= byte as u32;
    let mut i = 0;
    while i < 8 {
        if (crc & 1) != 0 {
            crc = (crc >> 1) ^ 0xEDB8_8320;
        } else {
            crc >>= 1;
        }
        i += 1;
    }
    crc
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    // SAFETY: PEID (SR0, 2) is readable in supervisor mode after reset.
    let peid = unsafe { rh::stsr::<{ rh::sr::PEID.0 }, { rh::sr::PEID.1 }>() };
    let f10 = fib(10);

    let a: u64 = black_box(0x0000_0001_8000_0005);
    let b: u64 = black_box(0x0000_0002_8000_000A);
    let sum64 = a.wrapping_add(b);

    let xf = black_box(1.5f32) * black_box(4.0f32) + black_box(0.25f32);
    let xd = black_box(3.5f64) * black_box(2.0f64) + black_box(0.125f64);
    let d_bits = xd.to_bits();

    let mut crc: u32 = 0xFFFF_FFFF;
    let mut i = 0u8;
    while i < 16 {
        crc = crc32_update(crc, i.wrapping_mul(7).wrapping_add(3));
        i += 1;
    }
    crc = !crc;

    let ok = f10 == 55
        && sum64 == 0x0000_0004_0000_000F
        && xf.to_bits() == 6.25f32.to_bits()
        && d_bits == 7.125f64.to_bits();

    let mb = core::ptr::addr_of_mut!(HIL_MAILBOX);
    unsafe {
        write_volatile(core::ptr::addr_of_mut!((*mb).magic), 0x5248_3835);
        write_volatile(core::ptr::addr_of_mut!((*mb).version), 1);
        write_volatile(core::ptr::addr_of_mut!((*mb).peid), peid);
        write_volatile(core::ptr::addr_of_mut!((*mb).fib10), f10);
        write_volatile(core::ptr::addr_of_mut!((*mb).sum64_lo), sum64 as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).sum64_hi), (sum64 >> 32) as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).f32_bits), xf.to_bits());
        write_volatile(core::ptr::addr_of_mut!((*mb).f64_lo), d_bits as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).f64_hi), (d_bits >> 32) as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).crc32), crc);
        write_volatile(core::ptr::addr_of_mut!((*mb).status), if ok { 1 } else { 0xDEAD_0001 });
    }
    if ok { 0 } else { 1 }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe { rh::halt() };
    }
}
