use std::alloc::{Layout, alloc, dealloc};
use std::collections::{BTreeMap, HashMap};
use std::process::ExitCode;
use std::sync::{Mutex, OnceLock, RwLock};

#[cfg(target_os = "rustauto")]
mod capture {
    use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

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

#[cfg(panic = "unwind")]
mod unwind_tests {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};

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
        panic!("rustauto-unwind-ok");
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
        panic!("val={n}");
    }

    pub fn run() -> bool {
        // 1. Multi-frame unwind with LIFO Drop order and &str payload downcast.
        DROP_IDX.store(0, Ordering::SeqCst);
        let r = catch_unwind(|| {
            outer_frame(1);
        });
        let err = match r {
            Err(e) => e,
            Ok(()) => return false,
        };
        match err.downcast_ref::<&str>() {
            Some(&"rustauto-unwind-ok") => {}
            _ => return false,
        }
        if DROP_IDX.load(Ordering::SeqCst) != 3 {
            return false;
        }
        if DROP_TRACE[0].load(Ordering::SeqCst) != 3
            || DROP_TRACE[1].load(Ordering::SeqCst) != 2
            || DROP_TRACE[2].load(Ordering::SeqCst) != 1
        {
            return false;
        }

        // 2. String payload downcast + nested catch_unwind + resume_unwind.
        DROP_IDX.store(0, Ordering::SeqCst);
        let r2 = catch_unwind(AssertUnwindSafe(|| {
            let inner = catch_unwind(|| {
                panic_string(42);
            });
            match inner {
                Err(e) => resume_unwind(e),
                Ok(()) => {}
            }
        }));
        let err2 = match r2 {
            Err(e) => e,
            Ok(()) => return false,
        };
        match err2.downcast_ref::<String>() {
            Some(s) if s == "val=42" => {}
            _ => return false,
        }
        if DROP_IDX.load(Ordering::SeqCst) != 1 || DROP_TRACE[0].load(Ordering::SeqCst) != 99 {
            return false;
        }

        // 3. 40x repeated throw/catch stress loop (>32 TriCore CSAs).
        let mut caught = 0u32;
        for i in 0u32..40 {
            let res = catch_unwind(|| {
                let _g = DropGuard(i as usize);
                if i % 2 == 0 {
                    panic!("even");
                }
                i + 1
            });
            match res {
                Err(_) if i % 2 == 0 => caught += 1,
                Ok(v) if i % 2 == 1 && v == i + 1 => {}
                _ => return false,
            }
        }
        caught == 20
    }
}

fn main() -> ExitCode {
    let mut v: Vec<u32> = Vec::new();
    for i in 1..=5u32 {
        v.push(i * i);
    }
    let sum: u32 = v.iter().sum();
    if sum != 55 {
        return ExitCode::from(1);
    }

    let b = Box::new(1234u32);
    if *b != 1234 {
        return ExitCode::from(2);
    }

    let mut hm: HashMap<u32, u32> = HashMap::new();
    hm.insert(3, 30);
    hm.insert(7, 70);
    if hm.get(&3).copied() != Some(30) || hm.get(&7).copied() != Some(70) {
        return ExitCode::from(3);
    }

    let mut bm: BTreeMap<u32, u32> = BTreeMap::new();
    bm.insert(9, 90);
    bm.insert(1, 10);
    if bm.first_key_value() != Some((&1, &10)) || bm.last_key_value() != Some((&9, &90)) {
        return ExitCode::from(4);
    }

    // Over-aligned allocation check (64-byte alignment > MIN_ALIGN=8).
    let layout = match Layout::from_size_align(64, 64) {
        Ok(l) => l,
        Err(_) => return ExitCode::from(5),
    };
    let ptr = unsafe { alloc(layout) };
    if ptr.is_null() || (ptr as usize) % 64 != 0 {
        return ExitCode::from(6);
    }
    unsafe {
        ptr.write(0xA5);
        if ptr.read() != 0xA5 {
            return ExitCode::from(7);
        }
        dealloc(ptr, layout);
    }

    // Sync primitives & TLS.
    {
        let mut g = match GLOBAL_MTX.lock() {
            Ok(g) => g,
            Err(_) => return ExitCode::from(8),
        };
        *g += 5;
    }
    if *match GLOBAL_MTX.lock() {
        Ok(g) => g,
        Err(_) => return ExitCode::from(9),
    } != 15
    {
        return ExitCode::from(10);
    }

    {
        let mut w = match GLOBAL_RW.write() {
            Ok(w) => w,
            Err(_) => return ExitCode::from(11),
        };
        *w += 22;
    }
    if *match GLOBAL_RW.read() {
        Ok(r) => r,
        Err(_) => return ExitCode::from(12),
    } != 42
    {
        return ExitCode::from(13);
    }

    if *ONCE_CELL.get_or_init(|| 77) != 77 || *ONCE_CELL.get_or_init(|| 99) != 77 {
        return ExitCode::from(14);
    }

    let tls_before = TLS_VAL.with(|c| c.get());
    TLS_VAL.with(|c| c.set(tls_before + 35));
    let tls_after = TLS_VAL.with(|c| c.get());
    if tls_after != 42 {
        return ExitCode::from(15);
    }

    let msg = format!("ok={tls_after}");
    println!("{msg}");
    #[cfg(target_os = "rustauto")]
    if !capture::contains(b"ok=42") {
        return ExitCode::from(16);
    }

    #[cfg(panic = "unwind")]
    if !unwind_tests::run() {
        return ExitCode::from(17);
    }

    ExitCode::from(85)
}
