use std::sync::Arc;
use std::thread;

/// Generates an identical test suite parameterized by the atomic provider
/// module (`core::sync::atomic` or `rustauto_atomic64`) to prove drop-in
/// type-alias substitution compiles and produces identical results.
macro_rules! define_parity_suite {
    ($mod_name:ident, $atomic_mod:path) => {
        mod $mod_name {
            use $atomic_mod::{AtomicI64, AtomicU64, Ordering};

            pub fn run_u64_suite() -> (u64, String) {
                // Default, From, get_mut, into_inner, as_ptr, from_ptr
                let mut a = AtomicU64::default();
                assert_eq!(a.load(Ordering::Relaxed), 0);
                *a.get_mut() = 0x0000_0001_0000_000A;
                assert_eq!(a.into_inner(), 0x0000_0001_0000_000A);

                let a = AtomicU64::from(0x0000_0001_0000_000A);
                let ptr = a.as_ptr();
                let a_ref = unsafe { AtomicU64::from_ptr(ptr) };
                assert_eq!(a_ref.load(Ordering::Acquire), 0x0000_0001_0000_000A);

                // store / swap / load
                a.store(0x0000_0003_0000_000F, Ordering::Release);
                assert_eq!(
                    a.swap(0x0000_0001_0000_0020, Ordering::AcqRel),
                    0x0000_0003_0000_000F
                );

                // compare_exchange & compare_exchange_weak (including failure > success)
                assert_eq!(
                    a.compare_exchange(0x9999, 0x7777, Ordering::Relaxed, Ordering::SeqCst),
                    Err(0x0000_0001_0000_0020)
                );
                assert_eq!(
                    a.compare_exchange(
                        0x0000_0001_0000_0020,
                        0x0000_0005_0000_0030,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    ),
                    Ok(0x0000_0001_0000_0020)
                );
                assert_eq!(
                    a.compare_exchange_weak(0x1234, 0x5678, Ordering::SeqCst, Ordering::Relaxed),
                    Err(0x0000_0005_0000_0030)
                );
                let mut cur = a.load(Ordering::Relaxed);
                while let Err(next) = a.compare_exchange_weak(
                    cur,
                    0x0000_0005_0000_0040,
                    Ordering::SeqCst,
                    Ordering::Relaxed,
                ) {
                    cur = next;
                }
                assert_eq!(a.load(Ordering::SeqCst), 0x0000_0005_0000_0040);

                // fetch_add / fetch_sub / bitwise / fetch_max / fetch_min / fetch_update
                assert_eq!(
                    a.fetch_add(0x0000_0001_0000_0004, Ordering::Relaxed),
                    0x0000_0005_0000_0040
                );
                assert_eq!(
                    a.fetch_sub(0x0000_0000_0000_0004, Ordering::Acquire),
                    0x0000_0006_0000_0044
                );
                assert_eq!(
                    a.fetch_or(0x0000_0000_0000_000F, Ordering::Release),
                    0x0000_0006_0000_0040
                );
                assert_eq!(
                    a.fetch_and(0x0000_0007_0000_004F, Ordering::AcqRel),
                    0x0000_0006_0000_004F
                );
                assert_eq!(
                    a.fetch_xor(0x0000_0002_0000_0005, Ordering::SeqCst),
                    0x0000_0006_0000_004F
                );
                assert_eq!(
                    a.fetch_nand(0xFFFF_FFFF_FFFF_FFFF, Ordering::AcqRel),
                    0x0000_0004_0000_004A
                );
                assert_eq!(a.load(Ordering::Acquire), !0x0000_0004_0000_004A);

                a.store(100, Ordering::Release);
                assert_eq!(a.fetch_max(50, Ordering::SeqCst), 100);
                assert_eq!(a.fetch_max(250, Ordering::SeqCst), 100);
                assert_eq!(a.fetch_min(300, Ordering::SeqCst), 250);
                assert_eq!(a.fetch_min(42, Ordering::SeqCst), 250);
                assert_eq!(a.load(Ordering::Acquire), 42);

                assert_eq!(
                    a.fetch_update(Ordering::SeqCst, Ordering::Acquire, |v| {
                        if v < 10 { Some(v + 1) } else { None }
                    }),
                    Err(42)
                );
                assert_eq!(
                    a.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |v| Some(v * 2)),
                    Ok(42)
                );

                let final_val = a.load(Ordering::SeqCst);
                let dbg = format!("{a:?}");
                (final_val, dbg)
            }

            pub fn run_i64_suite() -> (i64, String) {
                let mut a = AtomicI64::default();
                assert_eq!(a.load(Ordering::Relaxed), 0);
                *a.get_mut() = -42;
                assert_eq!(a.into_inner(), -42);

                let a = AtomicI64::from(-20);
                let ptr = a.as_ptr();
                let a_ref = unsafe { AtomicI64::from_ptr(ptr) };
                assert_eq!(a_ref.load(Ordering::Acquire), -20);

                a.store(-100, Ordering::Release);
                assert_eq!(a.swap(15, Ordering::AcqRel), -100);
                assert_eq!(
                    a.compare_exchange(0, 1, Ordering::Relaxed, Ordering::SeqCst),
                    Err(15)
                );
                assert_eq!(
                    a.compare_exchange(15, -15, Ordering::AcqRel, Ordering::Acquire),
                    Ok(15)
                );
                assert_eq!(
                    a.compare_exchange_weak(0, 1, Ordering::SeqCst, Ordering::Relaxed),
                    Err(-15)
                );

                // Signed fetch_max / fetch_min across negative/positive and extremes
                assert_eq!(a.fetch_max(5, Ordering::SeqCst), -15);
                assert_eq!(a.load(Ordering::Acquire), 5);
                assert_eq!(a.fetch_max(-100, Ordering::SeqCst), 5);
                assert_eq!(a.load(Ordering::Acquire), 5);

                assert_eq!(a.fetch_min(-10, Ordering::SeqCst), 5);
                assert_eq!(a.load(Ordering::Acquire), -10);
                assert_eq!(a.fetch_min(100, Ordering::SeqCst), -10);
                assert_eq!(a.load(Ordering::Acquire), -10);

                assert_eq!(a.fetch_min(i64::MIN, Ordering::SeqCst), -10);
                assert_eq!(a.load(Ordering::Acquire), i64::MIN);
                assert_eq!(a.fetch_max(i64::MAX, Ordering::SeqCst), i64::MIN);
                assert_eq!(a.load(Ordering::Acquire), i64::MAX);

                // Wrapping signed fetch_add / fetch_sub
                assert_eq!(a.fetch_add(1, Ordering::AcqRel), i64::MAX);
                assert_eq!(a.load(Ordering::Acquire), i64::MIN);
                assert_eq!(a.fetch_sub(1, Ordering::AcqRel), i64::MIN);
                assert_eq!(a.load(Ordering::Acquire), i64::MAX);

                // Bitwise ops on signed values
                a.store(-1, Ordering::Release);
                assert_eq!(a.fetch_and(0x0F, Ordering::Relaxed), -1);
                assert_eq!(a.fetch_or(0xF0, Ordering::Relaxed), 0x0F);
                assert_eq!(a.fetch_xor(0x55, Ordering::Relaxed), 0xFF);
                assert_eq!(a.fetch_nand(0xFF, Ordering::Relaxed), 0xAA);
                assert_eq!(a.load(Ordering::Acquire), !0xAA);

                // fetch_update
                a.store(-5, Ordering::Release);
                assert_eq!(
                    a.fetch_update(Ordering::SeqCst, Ordering::Acquire, |_| None),
                    Err(-5)
                );
                assert_eq!(
                    a.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |v| Some(v - 10)),
                    Ok(-5)
                );

                let final_val = a.load(Ordering::SeqCst);
                let dbg = format!("{a:?}");
                (final_val, dbg)
            }
        }
    };
}

define_parity_suite!(core_suite, core::sync::atomic);
define_parity_suite!(rustauto_suite, rustauto_atomic64);

#[test]
fn drop_in_alias_parity_u64() {
    assert_eq!(core_suite::run_u64_suite(), rustauto_suite::run_u64_suite());
}

#[test]
fn drop_in_alias_parity_i64() {
    assert_eq!(core_suite::run_i64_suite(), rustauto_suite::run_i64_suite());
}

#[test]
fn layout_matches_core_atomic() {
    assert_eq!(
        core::mem::size_of::<rustauto_atomic64::AtomicU64>(),
        core::mem::size_of::<core::sync::atomic::AtomicU64>()
    );
    assert_eq!(
        core::mem::align_of::<rustauto_atomic64::AtomicU64>(),
        core::mem::align_of::<core::sync::atomic::AtomicU64>()
    );
    assert_eq!(
        core::mem::size_of::<rustauto_atomic64::AtomicI64>(),
        core::mem::size_of::<core::sync::atomic::AtomicI64>()
    );
    assert_eq!(
        core::mem::align_of::<rustauto_atomic64::AtomicI64>(),
        core::mem::align_of::<core::sync::atomic::AtomicI64>()
    );
}

#[test]
#[should_panic(expected = "release load")]
fn u64_load_release_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    let _ = a.load(rustauto_atomic64::Ordering::Release);
}

#[test]
#[should_panic(expected = "acquire-release load")]
fn u64_load_acqrel_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    let _ = a.load(rustauto_atomic64::Ordering::AcqRel);
}

#[test]
#[should_panic(expected = "acquire store")]
fn u64_store_acquire_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    a.store(1, rustauto_atomic64::Ordering::Acquire);
}

#[test]
#[should_panic(expected = "acquire-release store")]
fn u64_store_acqrel_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    a.store(1, rustauto_atomic64::Ordering::AcqRel);
}

#[test]
#[should_panic(expected = "release failure ordering")]
fn u64_cas_failure_release_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    let _ = a.compare_exchange(
        0,
        1,
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::Release,
    );
}

#[test]
#[should_panic(expected = "acquire-release failure ordering")]
fn u64_cas_weak_failure_acqrel_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    let _ = a.compare_exchange_weak(
        0,
        1,
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::AcqRel,
    );
}

#[test]
#[should_panic(expected = "release load")]
fn u64_fetch_update_release_fetch_order_panics() {
    let a = rustauto_atomic64::AtomicU64::new(0);
    let _ = a.fetch_update(
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::Release,
        Some,
    );
}

#[test]
#[should_panic(expected = "release load")]
fn i64_load_release_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    let _ = a.load(rustauto_atomic64::Ordering::Release);
}

#[test]
#[should_panic(expected = "acquire-release load")]
fn i64_load_acqrel_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    let _ = a.load(rustauto_atomic64::Ordering::AcqRel);
}

#[test]
#[should_panic(expected = "acquire store")]
fn i64_store_acquire_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    a.store(1, rustauto_atomic64::Ordering::Acquire);
}

#[test]
#[should_panic(expected = "acquire-release store")]
fn i64_store_acqrel_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    a.store(1, rustauto_atomic64::Ordering::AcqRel);
}

#[test]
#[should_panic(expected = "release failure ordering")]
fn i64_cas_failure_release_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    let _ = a.compare_exchange(
        0,
        1,
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::Release,
    );
}

#[test]
#[should_panic(expected = "acquire-release failure ordering")]
fn i64_cas_weak_failure_acqrel_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    let _ = a.compare_exchange_weak(
        0,
        1,
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::AcqRel,
    );
}

#[test]
#[should_panic(expected = "acquire-release load")]
fn i64_fetch_update_acqrel_fetch_order_panics() {
    let a = rustauto_atomic64::AtomicI64::new(0);
    let _ = a.fetch_update(
        rustauto_atomic64::Ordering::SeqCst,
        rustauto_atomic64::Ordering::AcqRel,
        Some,
    );
}

#[test]
fn multithreaded_carry_contention() {
    let counter_u = Arc::new(rustauto_atomic64::AtomicU64::new(0x0000_0001_FFFF_FE00));
    let counter_i = Arc::new(rustauto_atomic64::AtomicI64::new(-2_000));

    let mut handles = Vec::new();
    for _ in 0..4 {
        let cu = Arc::clone(&counter_u);
        let ci = Arc::clone(&counter_i);
        handles.push(thread::spawn(move || {
            for _ in 0..1_000 {
                cu.fetch_add(1, rustauto_atomic64::Ordering::AcqRel);
                ci.fetch_add(1, rustauto_atomic64::Ordering::AcqRel);
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    assert_eq!(
        counter_u.load(rustauto_atomic64::Ordering::SeqCst),
        0x0000_0001_FFFF_FE00 + 4_000
    );
    assert_eq!(counter_i.load(rustauto_atomic64::Ordering::SeqCst), 2_000);
}

#[test]
fn c_abi_libcalls_preserved() {
    let mut slot: u64 = 10;
    let ptr = &raw mut slot;
    unsafe {
        assert_eq!(rustauto_atomic64::__atomic_load_8(ptr, 5), 10);
        rustauto_atomic64::__atomic_store_8(ptr, 20, 5);
        assert_eq!(rustauto_atomic64::__atomic_exchange_8(ptr, 30, 5), 20);
        let mut expected = 30u64;
        assert!(rustauto_atomic64::__atomic_compare_exchange_8(
            ptr,
            &raw mut expected,
            40,
            5,
            5
        ));
        assert_eq!(rustauto_atomic64::__atomic_fetch_add_8(ptr, 5, 5), 40);
        assert_eq!(rustauto_atomic64::__atomic_fetch_sub_8(ptr, 3, 5), 45);
        assert_eq!(rustauto_atomic64::__atomic_fetch_or_8(ptr, 0x100, 5), 42);
        assert_eq!(rustauto_atomic64::__atomic_fetch_and_8(ptr, 0xFF, 5), 0x12A);
        assert_eq!(rustauto_atomic64::__atomic_fetch_xor_8(ptr, 0x0F, 5), 42);
        assert_eq!(rustauto_atomic64::__atomic_load_8(ptr, 5), 42 ^ 0x0F);
    }
}
