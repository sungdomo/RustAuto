core::arch::global_asm!(
    include_str!("../../bsp/tricore-tc4xx/start_ram.s"),
    options(raw)
);

use std::alloc::{Layout, alloc, dealloc};
use std::collections::{BTreeMap, HashMap};
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

const MAILBOX_ADDR: usize = 0x7003_0000;
const MAGIC_OK: u32 = 0x57D1_C4D9;
const MAGIC_FAIL_PREFIX: u32 = 0xDEAD_0000;

#[repr(C)]
struct Mailbox {
    magic: u32,
    core_id: u32,
    collections_sum: u32,
    aligned_ok: u32,
    sync_tls_val: u32,
    println_ok: u32,
    unwind_drop_trace: u32,
    resume_ok: u32,
    stress_caught: u32,
    dfpu_int: u32,
}

#[inline(never)]
fn mbox_ptr() -> *mut Mailbox {
    MAILBOX_ADDR as *mut Mailbox
}

#[inline(never)]
fn fail(step: u32) {
    unsafe {
        core::ptr::write_volatile(&mut (*mbox_ptr()).magic, MAGIC_FAIL_PREFIX | step);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_main() -> i32 {
    unsafe extern "C" {
        fn __rustauto_crt_start() -> i32;
    }
    unsafe { __rustauto_crt_start() }
}

mod capture {
    use super::{AtomicU8, AtomicUsize, Ordering};

    const CAP: usize = 256;
    static BUF: [AtomicU8; CAP] = [const { AtomicU8::new(0) }; CAP];
    static LEN: AtomicUsize = AtomicUsize::new(0);

    #[unsafe(no_mangle)]
    pub extern "C" fn _rustauto_putc(c: i32) -> i32 {
        let idx = LEN.fetch_add(1, Ordering::Relaxed);
        if idx < CAP {
            BUF[idx].store(c as u8, Ordering::Relaxed);
        }
        c & 0xFF
    }

    pub fn contains(needle: &[u8]) -> bool {
        let len = LEN.load(Ordering::Relaxed).min(CAP);
        if needle.is_empty() || len < needle.len() {
            return false;
        }
        let mut tmp = [0u8; CAP];
        for (i, slot) in tmp.iter_mut().take(len).enumerate() {
            *slot = BUF[i].load(Ordering::Relaxed);
        }
        tmp[..len].windows(needle.len()).any(|w| w == needle)
    }
}

thread_local! {
    static TLS_VAL: std::cell::Cell<u32> = const { std::cell::Cell::new(7) };
}

static ONCE_CELL: OnceLock<u32> = OnceLock::new();
static GLOBAL_MTX: Mutex<u32> = Mutex::new(10);
static GLOBAL_RW: RwLock<u32> = RwLock::new(20);

static DROP_TRACE: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
static DROP_IDX: AtomicUsize = AtomicUsize::new(0);

struct DropGuard(usize);

impl Drop for DropGuard {
    fn drop(&mut self) {
        let i = DROP_IDX.fetch_add(1, Ordering::SeqCst);
        if i < DROP_TRACE.len() {
            DROP_TRACE[i].store(self.0, Ordering::SeqCst);
        }
    }
}

#[inline(never)]
fn inner_panic(tag: usize) -> ! {
    let _g = DropGuard(tag);
    panic!("rustauto-tc4d9-ok");
}

#[inline(never)]
fn middle_frame(tag: usize) {
    let _g = DropGuard(tag);
    inner_panic(tag + 1);
}

#[inline(never)]
fn outer_frame(tag: usize) {
    let _g = DropGuard(tag);
    middle_frame(tag + 1);
}

#[inline(never)]
fn panic_string(n: u32) -> ! {
    let _g = DropGuard(99);
    panic!("val={n}", n = n);
}

#[inline(never)]
fn read_core_id() -> u32 {
    let val: u32;
    unsafe {
        core::arch::asm!("mfcr {}, 0xFE1C", out(reg) val, options(nomem, nostack));
    }
    val & 0x7
}

fn main() {
    let m = mbox_ptr();
    let core_id = read_core_id();
    unsafe {
        core::ptr::write_volatile(&mut (*m).core_id, core_id);
    }

    // 1. Collections: Vec + Box + HashMap + BTreeMap => 55 + 1234 + 100 + 100 = 1489.
    let mut v: Vec<u32> = Vec::new();
    for i in 1..=5u32 {
        v.push(i * i);
    }
    let v_sum: u32 = v.iter().sum();

    let b = Box::new(1234u32);

    let mut hm: HashMap<u32, u32> = HashMap::new();
    hm.insert(3, 30);
    hm.insert(7, 70);
    let hm_sum = match (hm.get(&3).copied(), hm.get(&7).copied()) {
        (Some(a), Some(c)) => a + c,
        _ => {
            fail(1);
            return;
        }
    };

    let mut bm: BTreeMap<u32, u32> = BTreeMap::new();
    bm.insert(9, 90);
    bm.insert(1, 10);
    let bm_sum = match (bm.first_key_value(), bm.last_key_value()) {
        (Some((&1, &lo)), Some((&9, &hi))) => lo + hi,
        _ => {
            fail(2);
            return;
        }
    };

    let collections_sum = v_sum + *b + hm_sum + bm_sum;
    unsafe {
        core::ptr::write_volatile(&mut (*m).collections_sum, collections_sum);
    }

    // 2. Over-aligned allocation (64-byte alignment > MIN_ALIGN=8).
    let layout = match Layout::from_size_align(64, 64) {
        Ok(l) => l,
        Err(_) => {
            fail(3);
            return;
        }
    };
    let ptr = unsafe { alloc(layout) };
    let mut aligned_ok = 0u32;
    if !ptr.is_null() && (ptr as usize).is_multiple_of(64) {
        unsafe {
            ptr.write(0xA5);
            if ptr.read() == 0xA5 {
                aligned_ok = 1;
            }
            dealloc(ptr, layout);
        }
    }
    unsafe {
        core::ptr::write_volatile(&mut (*m).aligned_ok, aligned_ok);
    }

    // 3. Sync primitives & TLS: 15 + 42 + 77 + 42 = 176.
    let mtx_val = {
        let mut g = match GLOBAL_MTX.lock() {
            Ok(g) => g,
            Err(_) => {
                fail(4);
                return;
            }
        };
        *g += 5;
        *g
    };
    let rw_val = {
        let mut w = match GLOBAL_RW.write() {
            Ok(w) => w,
            Err(_) => {
                fail(5);
                return;
            }
        };
        *w += 22;
        drop(w);
        match GLOBAL_RW.read() {
            Ok(r) => *r,
            Err(_) => {
                fail(6);
                return;
            }
        }
    };
    let once_1 = *ONCE_CELL.get_or_init(|| 77);
    let once_2 = *ONCE_CELL.get_or_init(|| 99);
    if once_1 != once_2 {
        fail(7);
        return;
    }
    let tls_before = TLS_VAL.with(|c| c.get());
    TLS_VAL.with(|c| c.set(tls_before + 35));
    let tls_after = TLS_VAL.with(|c| c.get());
    let sync_tls_val = mtx_val + rw_val + once_1 + tls_after;
    unsafe {
        core::ptr::write_volatile(&mut (*m).sync_tls_val, sync_tls_val);
    }

    // 4. format! + println! via _rustauto_putc capture buffer.
    let msg = format!("tc4d9={tls_after}");
    println!("{msg}");
    let println_ok = u32::from(capture::contains(b"tc4d9=42"));
    unsafe {
        core::ptr::write_volatile(&mut (*m).println_ok, println_ok);
    }

    // 5. Multi-frame unwind with LIFO Drop order and &str payload downcast.
    DROP_IDX.store(0, Ordering::SeqCst);
    let r = catch_unwind(|| {
        outer_frame(1);
    });
    let unwind_drop_trace = match r {
        Err(e) => match e.downcast_ref::<&str>() {
            Some(&"rustauto-tc4d9-ok") if DROP_IDX.load(Ordering::SeqCst) == 3 => {
                let t0 = DROP_TRACE[0].load(Ordering::SeqCst) as u32;
                let t1 = DROP_TRACE[1].load(Ordering::SeqCst) as u32;
                let t2 = DROP_TRACE[2].load(Ordering::SeqCst) as u32;
                (t0 << 8) | (t1 << 4) | t2
            }
            _ => {
                fail(8);
                return;
            }
        },
        Ok(()) => {
            fail(9);
            return;
        }
    };
    unsafe {
        core::ptr::write_volatile(&mut (*m).unwind_drop_trace, unwind_drop_trace);
    }

    // 6. Nested catch_unwind + String payload downcast + resume_unwind.
    DROP_IDX.store(0, Ordering::SeqCst);
    let r2 = catch_unwind(AssertUnwindSafe(|| {
        let inner = catch_unwind(|| {
            panic_string(42);
        });
        let Err(e) = inner;
        resume_unwind(e);
    }));
    let resume_ok = match r2 {
        Err(e) => match e.downcast_ref::<String>() {
            Some(s) if s == "val=42" && DROP_IDX.load(Ordering::SeqCst) == 1 => {
                DROP_TRACE[0].load(Ordering::SeqCst) as u32
            }
            _ => {
                fail(10);
                return;
            }
        },
        Ok(()) => {
            fail(11);
            return;
        }
    };
    unsafe {
        core::ptr::write_volatile(&mut (*m).resume_ok, resume_ok);
    }

    // 7. 40x repeated throw/catch stress loop (>32 TriCore CSAs).
    let mut caught = 0u32;
    for i in 0u32..40 {
        let res = catch_unwind(|| {
            let _g = DropGuard(i as usize);
            if i.is_multiple_of(2) {
                panic!("even");
            }
            i + 1
        });
        match res {
            Err(_) if i.is_multiple_of(2) => caught += 1,
            Ok(v) if !i.is_multiple_of(2) && v == i + 1 => {}
            _ => {
                fail(12);
                return;
            }
        }
    }
    unsafe {
        core::ptr::write_volatile(&mut (*m).stress_caught, caught);
    }

    // 8. Live TC1.8 hardware f64 DFPU arithmetic inside std.
    let dfpu_val = (black_box(12.5_f64) + black_box(3.25_f64)) * black_box(4.0_f64);
    let dfpu_int = dfpu_val as u32;
    unsafe {
        core::ptr::write_volatile(&mut (*m).dfpu_int, dfpu_int);
        // Commit barrier: write magic last.
        core::ptr::write_volatile(&mut (*m).magic, MAGIC_OK);
    }
}
