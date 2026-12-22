#![no_std]
#![no_main]

use core::arch::{asm, global_asm};
use core::hint::black_box;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU16, AtomicU32, AtomicU8, Ordering};
use rustauto_tricore as tc;

// 256-byte aligned RAM trap vector table placed in PSPR0 via ram-hil.x.
global_asm!(
    r#"
    .section .text.trap_table,"ax",@progbits
    .globl __TRAP_TABLE
    .p2align 8
__TRAP_TABLE:
    .p2align 5
    debug
    rfe
    .p2align 5
    debug
    rfe
    .p2align 5
    debug
    rfe
    .p2align 5
    debug
    rfe
    .p2align 5
    debug
    rfe
    .p2align 5
    debug
    rfe
    .p2align 5
    svlcx
    mov d4, d15
    call rust_syscall_trap
    rslcx
    rfe
    .p2align 5
    debug
    rfe
"#
);

unsafe extern "C" {
    static __TRAP_TABLE: u8;
}

#[unsafe(link_section = ".sdata")]
static mut SDA_VAL: u32 = 0x1234_0000;

static ATOM_U32: AtomicU32 = AtomicU32::new(10);
static ATOM_U16: AtomicU16 = AtomicU16::new(20);
static ATOM_U8: AtomicU8 = AtomicU8::new(30);
static TRAP_COUNT: AtomicU32 = AtomicU32::new(0);
static LAST_TIN: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn rust_syscall_trap(tin: u32) {
    TRAP_COUNT.fetch_add(1, Ordering::SeqCst);
    LAST_TIN.store(tin, Ordering::SeqCst);
}

#[repr(C)]
struct Big24 {
    w: [u32; 6],
}

#[inline(never)]
extern "C" fn make_big(x: u32) -> Big24 {
    Big24 {
        w: [
            x,
            x.wrapping_add(1),
            x.wrapping_add(2),
            x.wrapping_add(3),
            x.wrapping_add(4),
            x.wrapping_add(99),
        ],
    }
}

#[repr(C)]
struct ExtResult {
    magic: u32,
    done: u32,
    atom_u32: u32,
    atom_u16: u32,
    atom_u8: u32,
    trap_btv_orig: u32,
    trap_btv_after: u32,
    trap_count: u32,
    last_tin: u32,
    fp_edge_mask: u32,
    hp_bits: u32,
    hp_roundtrip_bits: u32,
    sda_val: u32,
    sret_fold: u32,
    bench_crc: u32,
    bench_cycles: u32,
    cctrl_orig: u32,
    cctrl_active: u32,
}

const MAILBOX_ADDR: usize = 0x7003_0000;

#[inline(never)]
fn crc16_u16(crc: u16, data: u16) -> u16 {
    let mut c = crc;
    let mut d = data;
    for _ in 0..16 {
        let carry = ((c ^ d) & 1) != 0;
        c >>= 1;
        d >>= 1;
        if carry {
            c ^= 0xA001;
        }
    }
    c
}

#[inline(never)]
fn coremark_style_bench() -> u32 {
    let mut nodes: [(u32, usize); 16] = [(0, 0); 16];
    let mut i = 0;
    while i < 16 {
        nodes[i] = ((i as u32).wrapping_mul(17).wrapping_add(3), (i + 1) & 15);
        i += 1;
    }

    let mut a = [[0i32; 4]; 4];
    let mut b = [[0i32; 4]; 4];
    let mut c = [[0i32; 4]; 4];
    for r in 0..4 {
        for k in 0..4 {
            a[r][k] = (r * 5 + k + 1) as i32;
            b[r][k] = (k * 7 - r + 2) as i32;
        }
    }

    let mut crc: u16 = 0;
    let mut idx = 0usize;
    let mut state = 0u32;

    for iter in 0..64u32 {
        // Linked list traversal
        let mut sum = 0u32;
        for _ in 0..16 {
            let (v, next) = nodes[idx];
            sum = sum.wrapping_add(v ^ iter);
            idx = next;
        }

        // 4x4 integer matrix multiply
        for r in 0..4 {
            for col in 0..4 {
                let mut acc = 0i32;
                for k in 0..4 {
                    acc = acc.wrapping_add(a[r][k].wrapping_mul(b[k][col]));
                }
                c[r][col] = acc.wrapping_add(iter as i32);
            }
        }

        // Simple state machine
        let mut sm = state;
        for k in 0..8 {
            let token = (sum.wrapping_add(c[k & 3][(k >> 2) & 3] as u32)) & 3;
            sm = match (sm & 3, token) {
                (0, 1) => sm.wrapping_add(3),
                (1, 2) => sm.wrapping_mul(5).wrapping_add(1),
                (2, 0) => sm ^ 0x5A,
                _ => sm.wrapping_add(token).wrapping_add(1),
            };
        }
        state = sm;
        crc = crc16_u16(crc, (sum ^ state) as u16);
        crc = crc16_u16(crc, c[3][3] as u16);
    }

    (crc as u32) | ((state & 0xFFFF) << 16)
}

fn check_fp_edges() -> (u32, u32, u32) {
    let mut mask = 0u32;

    // f32 NaN unordered comparisons, -0.0, subnormals
    let f_nan = f32::from_bits(black_box(0x7FC0_0000));
    let f_one = black_box(1.0f32);
    let f_pz = black_box(0.0f32);
    let f_nz = black_box(-0.0f32);
    let f_sub = f32::from_bits(black_box(1));
    if f_nan != f_nan {
        mask |= 1 << 0;
    }
    if !(f_nan == f_nan) {
        mask |= 1 << 1;
    }
    if !(f_nan < f_one) {
        mask |= 1 << 2;
    }
    if !(f_nan > f_one) {
        mask |= 1 << 3;
    }
    if f_pz == f_nz && f_nz.to_bits() == 0x8000_0000 {
        mask |= 1 << 4;
    }
    // TC1.8 Vol 2 ADD.F (Inst{18-16}=1H) flushes f32 subnormals to zero
    // (sp_subnorm_to_zero), whereas ADD.DF (2H) preserves f64 subnormals.
    if (f_sub + f_sub).to_bits() == 0 {
        mask |= 1 << 5;
    }

    // f64 NaN unordered comparisons, -0.0, subnormals
    let d_nan = f64::from_bits(black_box(0x7FF8_0000_0000_0000));
    let d_one = black_box(1.0f64);
    let d_pz = black_box(0.0f64);
    let d_nz = black_box(-0.0f64);
    let d_sub = f64::from_bits(black_box(1));
    if d_nan != d_nan {
        mask |= 1 << 6;
    }
    if !(d_nan == d_nan) {
        mask |= 1 << 7;
    }
    if !(d_nan < d_one) {
        mask |= 1 << 8;
    }
    if !(d_nan > d_one) {
        mask |= 1 << 9;
    }
    if d_pz == d_nz && d_nz.to_bits() == 0x8000_0000_0000_0000 {
        mask |= 1 << 10;
    }
    if (d_sub + d_sub).to_bits() == 2 {
        mask |= 1 << 11;
    }

    // TC1.8 ftohp / hptof hardware half-precision round-trip: 1.5f32 -> 0x3E00 -> 1.5f32
    let src: f32 = black_box(1.5f32);
    let hp_bits: u32;
    let rt_f: f32;
    unsafe {
        asm!(
            "ftohp {hp}, {s}",
            "hptof {rt}, {hp}",
            s = in(reg_data) src,
            hp = out(reg_data) hp_bits,
            rt = out(reg_data) rt_f,
            options(nomem, nostack, preserves_flags),
        );
    }
    (mask, hp_bits & 0xFFFF, rt_f.to_bits())
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() {
    tc::lsync();

    // 1. Hardware atomics (u32, u16, u8)
    let _ = ATOM_U32.compare_exchange(10, 25, Ordering::SeqCst, Ordering::SeqCst);
    let prev32 = ATOM_U32.swap(40, Ordering::SeqCst);
    let _ = ATOM_U32.fetch_add(prev32 + 2, Ordering::SeqCst); // 40 + 25 + 2 = 67
    let atom_u32 = ATOM_U32.load(Ordering::SeqCst);

    let _ = ATOM_U16.compare_exchange(20, 35, Ordering::SeqCst, Ordering::SeqCst);
    let atom_u16 = ATOM_U16.fetch_add(5, Ordering::SeqCst).wrapping_add(5) as u32; // 40

    let _ = ATOM_U8.compare_exchange(30, 50, Ordering::SeqCst, Ordering::SeqCst);
    let atom_u8 = ATOM_U8.fetch_add(7, Ordering::SeqCst).wrapping_add(7) as u32; // 57

    // 2. Trap / ISR check via RAM BTV (do NOT touch WDT/SCU safety registers)
    let trap_table_addr = core::ptr::addr_of!(__TRAP_TABLE) as u32;
    let trap_btv_orig = unsafe { tc::mfcr::<{ tc::csfr::BTV }>() };
    if trap_btv_orig != trap_table_addr {
        unsafe {
            tc::mtcr::<{ tc::csfr::BTV }>(trap_table_addr);
            tc::isync();
        }
    }
    let trap_btv_after = unsafe { tc::mfcr::<{ tc::csfr::BTV }>() };
    if trap_btv_after == trap_table_addr {
        unsafe {
            asm!("syscall 3", options(nostack));
            tc::isync();
        }
        if trap_btv_orig != trap_table_addr {
            unsafe {
                tc::mtcr::<{ tc::csfr::BTV }>(trap_btv_orig);
                tc::isync();
            }
        }
    }

    // 3. IEEE 754-2019 f32/f64 edge cases & TC1.8 ftohp/hptof
    let (fp_edge_mask, hp_bits, hp_roundtrip_bits) = check_fp_edges();

    // 4. SDA (.sdata via [a0]) and sret (24-byte struct return via A4/A2)
    let sda_val = unsafe {
        let p = core::ptr::addr_of_mut!(SDA_VAL);
        let v = core::ptr::read_volatile(p).wrapping_add(black_box(0x5678));
        core::ptr::write_volatile(p, v);
        core::ptr::read_volatile(p)
    };
    let big = make_big(black_box(100));
    let sret_fold = big.w[0]
        .wrapping_add(big.w[1])
        .wrapping_add(big.w[2])
        .wrapping_add(big.w[3])
        .wrapping_add(big.w[4])
        .wrapping_add(big.w[5]); // 100+101+102+103+104+199 = 709

    // 5. Cycle-accurate CCNT CoreMark-style benchmark
    let cctrl_orig = unsafe { tc::mfcr::<{ tc::csfr::CCTRL }>() };
    unsafe {
        tc::mtcr::<{ tc::csfr::CCTRL }>(cctrl_orig | 0x2);
        tc::isync();
    }
    let cctrl_active = unsafe { tc::mfcr::<{ tc::csfr::CCTRL }>() };
    let c0 = unsafe { tc::mfcr::<{ tc::csfr::CCNT }>() };
    let bench_crc = coremark_style_bench();
    tc::isync();
    let c1 = unsafe { tc::mfcr::<{ tc::csfr::CCNT }>() };
    let bench_cycles = c1.wrapping_sub(c0);
    unsafe {
        tc::mtcr::<{ tc::csfr::CCTRL }>(cctrl_orig);
        tc::isync();
    }

    let out = MAILBOX_ADDR as *mut ExtResult;
    unsafe {
        core::ptr::write_volatile(
            out,
            ExtResult {
                magic: 0x4558_5431, // "EXT1"
                done: 0xCAFE_BABE,
                atom_u32,
                atom_u16,
                atom_u8,
                trap_btv_orig,
                trap_btv_after,
                trap_count: TRAP_COUNT.load(Ordering::SeqCst),
                last_tin: LAST_TIN.load(Ordering::SeqCst),
                fp_edge_mask,
                hp_bits,
                hp_roundtrip_bits,
                sda_val,
                sret_fold,
                bench_crc,
                bench_cycles,
                cctrl_orig,
                cctrl_active,
            },
        );
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    tc::debug();
    loop {}
}
