#![no_std]
#![no_main]

use core::arch::global_asm;
use core::hint::black_box;
use core::panic::PanicInfo;
use core::ptr::write_volatile;
use core::sync::atomic::{AtomicU16, AtomicU32, AtomicU8, Ordering};
use rustauto_rh850 as rh;

// Override weak _trap0_handler from start_ram.s for live `trap 0` verification.
global_asm!(
    r#"
    .section .text.trap_table,"ax",@progbits
    .globl _trap0_handler
    .p2align 2
_trap0_handler:
    pushsp r1-r2
    pushsp r6-r19
    pushsp r30-r31
    stsr 13, r6, 0
    jarl rust_trap0_handler, r31
    popsp r30-r31
    popsp r6-r19
    popsp r1-r2
    eiret
"#
);

#[unsafe(link_section = ".sdata")]
static mut SDA_VAL: u32 = 0x1234_0000;

static ATOM_U32: AtomicU32 = AtomicU32::new(10);
static ATOM_U16: AtomicU16 = AtomicU16::new(20);
static ATOM_U8: AtomicU8 = AtomicU8::new(30);
static TRAP_COUNT: AtomicU32 = AtomicU32::new(0);
static LAST_EIIC: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn rust_trap0_handler(eiic: u32) {
    TRAP_COUNT.fetch_add(1, Ordering::Relaxed);
    LAST_EIIC.store(eiic, Ordering::Relaxed);
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Big6 {
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub e: u32,
    pub f: u32,
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn make_big6(seed: u32) -> Big6 {
    let s = black_box(seed);
    Big6 {
        a: s,
        b: s.wrapping_add(11),
        c: s.wrapping_add(22),
        d: s.wrapping_add(33),
        e: s.wrapping_add(44),
        f: s.wrapping_add(55),
    }
}

#[inline(never)]
#[unsafe(no_mangle)]
pub extern "C" fn sum_big6(v: Big6) -> u32 {
    v.a.wrapping_add(v.b)
        .wrapping_add(v.c)
        .wrapping_add(v.d)
        .wrapping_add(v.e)
        .wrapping_add(v.f)
}

#[repr(C)]
pub struct ExtMailbox {
    pub magic: u32,
    pub version: u32,
    pub atom32: u32,
    pub atom16: u32,
    pub atom8: u32,
    pub trap_count: u32,
    pub last_eiic: u32,
    pub fp_edge_mask: u32,
    pub sda_val: u32,
    pub sret_sum: u32,
    pub bench_crc: u32,
    pub bench_cycles_lo: u32,
    pub bench_cycles_hi: u32,
    pub status: u32,
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".hil_mailbox")]
pub static mut HIL_MAILBOX: ExtMailbox = ExtMailbox {
    magic: 0,
    version: 0,
    atom32: 0,
    atom16: 0,
    atom8: 0,
    trap_count: 0,
    last_eiic: 0,
    fp_edge_mask: 0,
    sda_val: 0,
    sret_sum: 0,
    bench_crc: 0,
    bench_cycles_lo: 0,
    bench_cycles_hi: 0,
    status: 0,
};

#[inline(never)]
fn coremark_style_bench() -> u32 {
    let mut state: u32 = black_box(0x1357_9BDF);
    let mut acc: u32 = 0;
    let mut iter = 0u32;
    while iter < 128 {
        let mut i = 0u32;
        while i < 16 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let a = (state >> 16) as i32;
            let b = ((state & 0xFFFF) as i32).wrapping_sub(0x4000);
            acc = acc.wrapping_add((a.wrapping_mul(b) ^ (iter as i32)) as u32);
            i += 1;
        }
        iter += 1;
    }
    acc ^ state
}

fn check_fp_edges() -> u32 {
    let mut mask = 0u32;
    let inf32 = black_box(f32::INFINITY);
    let ninf32 = black_box(f32::NEG_INFINITY);
    let nan32 = black_box(f32::NAN);
    let zero32 = black_box(0.0f32);
    let one32 = black_box(1.0f32);
    if (inf32 + one32).is_infinite() { mask |= 1 << 0; }
    if (ninf32 - one32).is_infinite() { mask |= 1 << 1; }
    if (zero32 / zero32).is_nan() { mask |= 1 << 2; }
    if nan32.is_nan() { mask |= 1 << 3; }
    if (one32 / zero32).is_infinite() { mask |= 1 << 4; }

    let sub64 = black_box(f64::from_bits(1));
    if (sub64 + sub64).to_bits() == 2 { mask |= 1 << 5; }
    if (black_box(f64::INFINITY) * black_box(0.0f64)).is_nan() { mask |= 1 << 6; }
    if (black_box(3.0f64) * black_box(3.0f64)).to_bits() == 9.0f64.to_bits() { mask |= 1 << 7; }
    let neg32 = black_box(-2.5f32);
    if (if neg32 < 0.0f32 { -neg32 } else { neg32 }).to_bits() == 2.5f32.to_bits() { mask |= 1 << 8; }
    if black_box(2.0f64).min(black_box(-3.0f64)).to_bits() == (-3.0f64).to_bits() { mask |= 1 << 9; }
    mask
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> u32 {
    // 1. Hardware LL/SC atomics (ldl.w/stc.w, ldl.hu/stc.h, ldl.bu/stc.b)
    let _ = ATOM_U32.fetch_add(50, Ordering::SeqCst);
    let _ = ATOM_U32.compare_exchange(60, 67, Ordering::SeqCst, Ordering::SeqCst);
    let atom32 = ATOM_U32.load(Ordering::Acquire);

    let _ = ATOM_U16.fetch_add(15, Ordering::SeqCst);
    let _ = ATOM_U16.compare_exchange(35, 40, Ordering::SeqCst, Ordering::SeqCst);
    let atom16 = ATOM_U16.load(Ordering::Acquire) as u32;

    let _ = ATOM_U8.fetch_add(20, Ordering::SeqCst);
    let _ = ATOM_U8.compare_exchange(50, 57, Ordering::SeqCst, Ordering::SeqCst);
    let atom8 = ATOM_U8.load(Ordering::Acquire) as u32;

    // 2. RAM EBASE `trap 0` round-trip
    unsafe {
        core::arch::asm!("trap 0", options(nomem, nostack));
    }
    let trap_count = TRAP_COUNT.load(Ordering::Acquire);
    let last_eiic = LAST_EIIC.load(Ordering::Acquire);

    // 3. IEEE 754 edge cases (f32 + f64)
    let fp_mask = check_fp_edges();

    // 4. GP-relative Small Data Area (.sdata)
    let sda_val = unsafe {
        let p = core::ptr::addr_of_mut!(SDA_VAL);
        let v = core::ptr::read_volatile(p).wrapping_add(0x5678);
        core::ptr::write_volatile(p, v);
        core::ptr::read_volatile(p)
    };

    // 5. Large sret + byval round-trip
    let sret_sum = sum_big6(make_big6(black_box(100)));

    // 6. PMU 64-bit timestamp counter benchmark
    unsafe { rh::enable_tscount(true) };
    let t0 = rh::read_tscount64();
    let crc = coremark_style_bench();
    let t1 = rh::read_tscount64();
    let cycles = t1.wrapping_sub(t0);

    let ok = atom32 == 67
        && atom16 == 40
        && atom8 == 57
        && trap_count == 1
        && fp_mask == 0x03FF
        && sda_val == 0x1234_5678
        && sret_sum == 765;

    let mb = core::ptr::addr_of_mut!(HIL_MAILBOX);
    unsafe {
        write_volatile(core::ptr::addr_of_mut!((*mb).magic), 0x5248_4558);
        write_volatile(core::ptr::addr_of_mut!((*mb).version), 1);
        write_volatile(core::ptr::addr_of_mut!((*mb).atom32), atom32);
        write_volatile(core::ptr::addr_of_mut!((*mb).atom16), atom16);
        write_volatile(core::ptr::addr_of_mut!((*mb).atom8), atom8);
        write_volatile(core::ptr::addr_of_mut!((*mb).trap_count), trap_count);
        write_volatile(core::ptr::addr_of_mut!((*mb).last_eiic), last_eiic);
        write_volatile(core::ptr::addr_of_mut!((*mb).fp_edge_mask), fp_mask);
        write_volatile(core::ptr::addr_of_mut!((*mb).sda_val), sda_val);
        write_volatile(core::ptr::addr_of_mut!((*mb).sret_sum), sret_sum);
        write_volatile(core::ptr::addr_of_mut!((*mb).bench_crc), crc);
        write_volatile(core::ptr::addr_of_mut!((*mb).bench_cycles_lo), cycles as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).bench_cycles_hi), (cycles >> 32) as u32);
        write_volatile(core::ptr::addr_of_mut!((*mb).status), if ok { 1 } else { 0xDEAD_0002 });
    }
    if ok { 0 } else { 1 }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {
        unsafe { rh::halt() };
    }
}
