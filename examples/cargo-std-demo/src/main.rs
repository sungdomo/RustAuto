use std::collections::HashMap;
use std::panic::catch_unwind;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

static GLOBAL_MTX: Mutex<u32> = Mutex::new(10);
static DROP_TRACE: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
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
    panic!("cargo-std-ok");
}

#[inline(never)]
fn outer_frame(tag: usize) {
    let _g = DropGuard(tag);
    inner_panic(tag + 1);
}

fn main() -> ExitCode {
    let mut v: Vec<u32> = Vec::new();
    for i in 1..=5u32 {
        v.push(i * i);
    }
    if v.iter().sum::<u32>() != 55 {
        return ExitCode::from(1);
    }

    let mut hm: HashMap<u32, u32> = HashMap::new();
    hm.insert(2, 20);
    hm.insert(4, 40);
    if hm.get(&2).copied() != Some(20) || hm.get(&4).copied() != Some(40) {
        return ExitCode::from(2);
    }

    let val = {
        let mut g = match GLOBAL_MTX.lock() {
            Ok(g) => g,
            Err(_) => return ExitCode::from(3),
        };
        *g += 32;
        *g
    };
    if val != 42 {
        return ExitCode::from(4);
    }

    let msg = format!("demo={val}");
    if msg != "demo=42" {
        return ExitCode::from(5);
    }
    println!("{msg}");

    DROP_IDX.store(0, Ordering::SeqCst);
    let r = catch_unwind(|| outer_frame(1));
    match r {
        Err(e) => match e.downcast_ref::<&str>() {
            Some(&"cargo-std-ok") => {}
            _ => return ExitCode::from(6),
        },
        Ok(()) => return ExitCode::from(6),
    }
    if DROP_IDX.load(Ordering::SeqCst) != 2
        || DROP_TRACE[0].load(Ordering::SeqCst) != 2
        || DROP_TRACE[1].load(Ordering::SeqCst) != 1
    {
        return ExitCode::from(7);
    }

    ExitCode::from(66)
}
