core::arch::global_asm!(
    include_str!("../../bsp/tricore-tc4xx/start_ram.s"),
    options(raw)
);

core::arch::global_asm!(
    r#"
    .section .text.trap_table,"ax",@progbits
    .globl __TRAP_TABLE
    .p2align 8
__TRAP_TABLE:
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    .p2align 5
    j .
    "#,
    options(raw)
);

core::arch::global_asm!(
    r#"
    .section .text.cpu1_entry,"ax",@progbits
    .globl __tc4d9_cpu1_entry
    .p2align 2
    .type __tc4d9_cpu1_entry,@function
__tc4d9_cpu1_entry:
    disable
    movh d9, 0x6000
    mov d0, 0
    mov d5, d9
    addi d6, d9, 0x6000
.Lcpu1_zero:
    jge.u d5, d6, .Lcpu1_zero_done
    mov.a a2, d5
    st.w [a2]0, d0
    addi d5, d5, 4
    j .Lcpu1_zero
.Lcpu1_zero_done:
    /* Stack 0x6000_0000..0x6000_4000 (16 KiB), CSA 0x6000_4000..0x6000_6000 (8 KiB). */
    addi d1, d9, 0x4000
    mov.a a10, d1
    mtcr 0xFE28, d1
    isync
    addi d1, d9, 0x4000
    addi d2, d9, 0x6000
    mov d8, 16
    extr.u d3, d1, 28, 4
    sh d4, d3, d8
    extr.u d5, d1, 6, 16
    or d6, d4, d5
    mtcr 0xFE00, d0
    mtcr 0xFE38, d6
.Lcpu1_csa:
    addi d7, d1, 64
    jge.u d7, d2, .Lcpu1_csa_last
    extr.u d3, d7, 28, 4
    sh d4, d3, d8
    extr.u d5, d7, 6, 16
    or d6, d4, d5
    mov.a a2, d1
    st.w [a2]0, d6
    mov d1, d7
    j .Lcpu1_csa
.Lcpu1_csa_last:
    mov.a a2, d1
    st.w [a2]0, d0
    addi d1, d1, -128
    extr.u d3, d1, 28, 4
    sh d4, d3, d8
    extr.u d5, d1, 6, 16
    or d6, d4, d5
    mtcr 0xFE3C, d6
    dsync
    isync
    movh d1, hi:_SMALL_DATA_
    addi d1, d1, lo:_SMALL_DATA_
    mov.a a0, d1
    movh d1, hi:_SMALL_DATA2_
    addi d1, d1, lo:_SMALL_DATA2_
    mov.a a1, d1
    movh d1, hi:_SMALL_DATA3_
    addi d1, d1, lo:_SMALL_DATA3_
    mov.a a8, d1
    movh d1, hi:_SMALL_DATA4_
    addi d1, d1, lo:_SMALL_DATA4_
    mov.a a9, d1
    movh d1, hi:__TRAP_TABLE
    addi d1, d1, lo:__TRAP_TABLE
    mtcr 0xFE24, d1
    isync
    call cpu1_main
.Lcpu1_park:
    wait
    j .Lcpu1_park
    "#,
    options(raw)
);

use std::panic::{catch_unwind, panic_any};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

const MAILBOX_ADDR: usize = 0x7003_0000;
const MAGIC_OK: u32 = 0x5354_5350; // "STSP"
const MAGIC_CPU1_FAIL: u32 = 0xFA11_C101;
const DONE_TOKEN: u32 = 0xC1D0_4E01;

#[repr(C)]
struct StdSmpMailbox {
    magic: u32,
    cpu0_id: u32,
    cpu1_id: u32,
    mutex_sum: u32,
    rwlock_sum: u32,
    once_val: u32,
    cpu0_tls: u32,
    cpu1_tls: u32,
    cpu0_heap_ok: u32,
    cpu1_heap_ok: u32,
    cpu0_unwind_sum: u32,
    cpu1_unwind_sum: u32,
}

unsafe extern "C" {
    static __TRAP_TABLE: u8;
    fn __rustauto_crt_start() -> i32;
    fn __tc4d9_cpu1_entry();
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> i32 {
    unsafe { __rustauto_crt_start() }
}

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_core_id() -> u32 {
    let id: u32;
    unsafe {
        core::arch::asm!("mfcr {}, 0xFE1C", out(reg) id, options(nomem, nostack));
    }
    id & 0x7
}

#[inline(never)]
fn dsync() {
    unsafe {
        core::arch::asm!("dsync", options(nostack));
    }
}

static CPU1_READY: AtomicU32 = AtomicU32::new(0);
static GO: AtomicU32 = AtomicU32::new(0);
static TLS_BARRIER: AtomicU32 = AtomicU32::new(0);
static CPU1_DONE: AtomicU32 = AtomicU32::new(0);

static SHARED_MUTEX: Mutex<u32> = Mutex::new(0);
static SHARED_RWLOCK: RwLock<u32> = RwLock::new(0);
static SHARED_ONCE: OnceLock<u32> = OnceLock::new();

static CPU1_ID: AtomicU32 = AtomicU32::new(0xFFFF_FFFF);
static CPU1_ONCE: AtomicU32 = AtomicU32::new(0);
static CPU1_TLS: AtomicU32 = AtomicU32::new(0);
static CPU1_HEAP_OK: AtomicU32 = AtomicU32::new(0);
static CPU1_UNWIND_SUM: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static CORE_TLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

struct DropGuard<'a>(&'a AtomicU32);

impl Drop for DropGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[inline(never)]
fn raise_u32(val: u32, drops: &AtomicU32) -> ! {
    let _g = DropGuard(drops);
    panic_any(val);
}

fn run_shared_stress(once_out: &mut u32) -> bool {
    *once_out = *SHARED_ONCE.get_or_init(|| 0x777);
    if *once_out != 0x777 {
        return false;
    }

    for _ in 0..2000u32 {
        let mut g = match SHARED_MUTEX.lock() {
            Ok(g) => g,
            Err(_) => return false,
        };
        *g += 1;
    }

    for i in 0..1000u32 {
        let mut w = match SHARED_RWLOCK.write() {
            Ok(w) => w,
            Err(_) => return false,
        };
        *w += 1;
        drop(w);
        if i % 10 == 0 {
            let r = match SHARED_RWLOCK.read() {
                Ok(r) => r,
                Err(_) => return false,
            };
            if *r == 0 {
                return false;
            }
        }
    }
    true
}

fn run_heap_stress(seed: u32) -> u32 {
    let mut ok = 0u32;
    for i in 0..64u32 {
        let pat = seed ^ i.wrapping_mul(0x0102_0304);
        let b = Box::new([pat, !pat, pat ^ 0x55AA_55AA, i]);
        let mut v: Vec<u32> = Vec::with_capacity(4);
        v.push(pat);
        v.push(!pat);
        v.push(pat ^ 0x55AA_55AA);
        v.push(i);
        if b[0] == pat && b[1] == !pat && b[2] == (pat ^ 0x55AA_55AA) && b[3] == i && v[0] == pat
        {
            ok += 1;
        }
    }
    ok
}

fn run_unwind_stress(scale: u32) -> u32 {
    let drops = AtomicU32::new(0);
    let mut sum = 0u32;
    for i in 1..=20u32 {
        let val = i * scale;
        let res = catch_unwind(|| {
            raise_u32(val, &drops);
        });
        if let Err(e) = res
            && let Some(&v) = e.downcast_ref::<u32>()
        {
            sum += v;
        }
    }
    if drops.load(Ordering::SeqCst) != 20 {
        return 0;
    }
    sum
}

#[unsafe(no_mangle)]
pub extern "C" fn cpu1_main() {
    CPU1_ID.store(_rustauto_core_id(), Ordering::Release);
    CPU1_READY.store(1, Ordering::Release);
    while GO.load(Ordering::Acquire) == 0 {
        core::hint::spin_loop();
    }

    CORE_TLS.with(|c| c.set(202));
    TLS_BARRIER.fetch_add(1, Ordering::AcqRel);
    while TLS_BARRIER.load(Ordering::Acquire) < 2 {
        core::hint::spin_loop();
    }
    let tls_val = CORE_TLS.with(|c| c.get());
    CPU1_TLS.store(tls_val, Ordering::Release);

    let mut once_val = 0u32;
    let stress_ok = run_shared_stress(&mut once_val);
    CPU1_ONCE.store(if stress_ok { once_val } else { 0 }, Ordering::Release);
    CPU1_HEAP_OK.store(run_heap_stress(0xC100_0000), Ordering::Release);
    CPU1_UNWIND_SUM.store(run_unwind_stress(10), Ordering::Release);

    dsync();
    CPU1_DONE.store(DONE_TOKEN, Ordering::Release);
}

#[inline(never)]
fn unlock_if_default(addr: usize) {
    let r = addr as *mut u32;
    unsafe {
        if core::ptr::read_volatile(r) == 0x1000_0003 {
            core::ptr::write_volatile(r, 0x1000_003F);
        }
    }
}

fn unlock_cpu0_cpu1_apus() {
    for cpu in 0..2usize {
        let base = 0xF880_0000 + cpu * 0x4_0000;
        unlock_if_default(base + 0xE020);
        unlock_if_default(base + 0xE060);
        unlock_if_default(base + 0xE0A0);
        unlock_if_default(base + 0xE0E0);
        for i in 0..=32usize {
            unlock_if_default(base + 0xE200 + i * 0x20);
        }
    }
    unsafe {
        core::arch::asm!("dsync\nisync", options(nostack));
    }
}

fn main() {
    let trap_addr = core::ptr::addr_of!(__TRAP_TABLE) as u32;
    unsafe {
        core::arch::asm!("mtcr 0xFE24, {}\nisync", in(reg) trap_addr, options(nostack));
    }
    let mb = MAILBOX_ADDR as *mut StdSmpMailbox;
    let cpu0_id = _rustauto_core_id();

    unlock_cpu0_cpu1_apus();

    // Wake CPU1 directly at __tc4d9_cpu1_entry (PSPR0).
    let entry_addr = __tc4d9_cpu1_entry as *const () as usize as u32;
    unsafe {
        core::ptr::write_volatile(0xF885_FE08 as *mut u32, entry_addr);
        core::arch::asm!("dsync\nisync", options(nostack));
        core::ptr::write_volatile(0xF885_FE60 as *mut u32, 0);
        core::arch::asm!("dsync\nisync", options(nostack));
    }

    let mut wait_loops = 0u32;
    while CPU1_READY.load(Ordering::Acquire) == 0 && wait_loops < 2_000_000 {
        wait_loops += 1;
    }
    if CPU1_READY.load(Ordering::Acquire) == 0 {
        unsafe {
            core::ptr::write_volatile(&mut (*mb).cpu0_id, cpu0_id);
            core::ptr::write_volatile(&mut (*mb).cpu1_id, 0xDEAD_0001);
            dsync();
            core::ptr::write_volatile(&mut (*mb).magic, MAGIC_CPU1_FAIL);
        }
        return;
    }

    GO.store(1, Ordering::Release);

    CORE_TLS.with(|c| c.set(101));
    TLS_BARRIER.fetch_add(1, Ordering::AcqRel);
    while TLS_BARRIER.load(Ordering::Acquire) < 2 {
        core::hint::spin_loop();
    }
    let cpu0_tls = CORE_TLS.with(|c| c.get());

    let mut cpu0_once = 0u32;
    let cpu0_stress_ok = run_shared_stress(&mut cpu0_once);
    let cpu0_heap_ok = run_heap_stress(0xC000_0000);
    let cpu0_unwind_sum = run_unwind_stress(1);

    while CPU1_DONE.load(Ordering::Acquire) != DONE_TOKEN {
        core::hint::spin_loop();
    }

    let mutex_sum = match SHARED_MUTEX.lock() {
        Ok(g) => *g,
        Err(_) => 0,
    };
    let rwlock_sum = match SHARED_RWLOCK.read() {
        Ok(r) => *r,
        Err(_) => 0,
    };
    let once_val = if cpu0_stress_ok && cpu0_once == CPU1_ONCE.load(Ordering::Acquire) {
        cpu0_once
    } else {
        0
    };

    unsafe {
        core::ptr::write_volatile(&mut (*mb).cpu0_id, cpu0_id);
        core::ptr::write_volatile(&mut (*mb).cpu1_id, CPU1_ID.load(Ordering::Acquire));
        core::ptr::write_volatile(&mut (*mb).mutex_sum, mutex_sum);
        core::ptr::write_volatile(&mut (*mb).rwlock_sum, rwlock_sum);
        core::ptr::write_volatile(&mut (*mb).once_val, once_val);
        core::ptr::write_volatile(&mut (*mb).cpu0_tls, cpu0_tls);
        core::ptr::write_volatile(&mut (*mb).cpu1_tls, CPU1_TLS.load(Ordering::Acquire));
        core::ptr::write_volatile(&mut (*mb).cpu0_heap_ok, cpu0_heap_ok);
        core::ptr::write_volatile(
            &mut (*mb).cpu1_heap_ok,
            CPU1_HEAP_OK.load(Ordering::Acquire),
        );
        core::ptr::write_volatile(&mut (*mb).cpu0_unwind_sum, cpu0_unwind_sum);
        core::ptr::write_volatile(
            &mut (*mb).cpu1_unwind_sum,
            CPU1_UNWIND_SUM.load(Ordering::Acquire),
        );
        dsync();
        core::ptr::write_volatile(&mut (*mb).magic, MAGIC_OK);
    }
}
