use std::panic::catch_unwind;
use std::process::ExitCode;

unsafe extern "C" {
    fn cpp_throw_and_catch(x: i32) -> i32;
}

unsafe extern "C-unwind" {
    fn cpp_call_rust_with_raii(cb: extern "C-unwind" fn(), cleanup_flag: *mut u32);
}

#[inline(never)]
extern "C-unwind" fn rust_panicking_cb() {
    panic!("rust-through-cpp");
}

fn main() -> ExitCode {
    // 1. C++17 throw/catch + RAII inside a Rust std binary.
    if unsafe { cpp_throw_and_catch(12) } != 42 {
        return ExitCode::from(1);
    }

    // 2. Rust panic! unwinding through C++ RAII cleanup landing pad to Rust catch_unwind.
    let mut cleanup_flag: u32 = 0;
    let flag_ptr = &raw mut cleanup_flag;
    let res = catch_unwind(|| unsafe {
        cpp_call_rust_with_raii(rust_panicking_cb, flag_ptr);
    });
    match res {
        Err(e) => match e.downcast_ref::<&str>() {
            Some(&"rust-through-cpp") => {}
            _ => return ExitCode::from(2),
        },
        Ok(()) => return ExitCode::from(3),
    }
    if unsafe { core::ptr::read_volatile(flag_ptr) } != 0xC0DE {
        return ExitCode::from(4);
    }

    // 3. Verify C++17 EH state remains clean after foreign Rust unwind.
    if unsafe { cpp_throw_and_catch(19) } != 49 {
        return ExitCode::from(5);
    }

    ExitCode::from(91)
}
