mod common;

use common::repo_root;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

/// Extract the body of a Rust function definition starting from `fn <name>` up to its matching `}`.
fn extract_fn_source<'a>(src: &'a str, fn_name: &str) -> &'a str {
    let needle = format!("fn {fn_name}");
    let start = src
        .match_indices(&needle)
        .find(|(idx, _)| {
            let after = &src[idx + needle.len()..];
            after.starts_with('(') || after.starts_with('<')
        })
        .map(|(idx, _)| idx)
        .unwrap_or_else(|| panic!("could not find function `{fn_name}`"));

    let brace_open = src[start..]
        .find('{')
        .map(|off| start + off)
        .unwrap_or_else(|| panic!("missing opening brace for `{fn_name}`"));

    let mut depth = 0usize;
    for (off, ch) in src[brace_open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[start..=brace_open + off];
                }
            }
            _ => {}
        }
    }
    panic!("unclosed brace for `{fn_name}`");
}

/// Extract the `CriticalSection` struct, its impl blocks, and `without_interrupts`
/// (including their doc comments and attributes) from a HAL crate's `lib.rs`.
fn extract_critical_section_section(src: &str) -> &str {
    let start = src
        .find("/// Scoped RAII critical-section guard")
        .expect("missing CriticalSection doc comment");
    let without_fn = src[start..]
        .find("pub unsafe fn without_interrupts")
        .map(|off| start + off)
        .expect("missing without_interrupts");
    let brace_open = src[without_fn..]
        .find('{')
        .map(|off| without_fn + off)
        .expect("missing without_interrupts opening brace");
    let mut depth = 0usize;
    for (off, ch) in src[brace_open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[start..=brace_open + off];
                }
            }
            _ => {}
        }
    }
    panic!("unclosed without_interrupts brace");
}

fn extract_llvm_fn<'a>(ir: &'a str, symbol: &str) -> &'a str {
    let marker = format!("@{symbol}(");
    let sym_pos = ir
        .find(&marker)
        .unwrap_or_else(|| panic!("LLVM IR missing symbol `{symbol}`:\n{ir}"));
    let start = ir[..sym_pos]
        .rfind("define ")
        .expect("missing define before symbol");
    let end = ir[start..]
        .find("\n}\n")
        .map(|off| start + off + 3)
        .unwrap_or(ir.len());
    &ir[start..end]
}

#[test]
fn tricore_hal_side_effecting_asm_omits_nomem_and_dsp_retains_pure_nomem() {
    let path = repo_root().join("crates/rustauto-tricore/src/lib.rs");
    let src = fs::read_to_string(&path).expect("read rustauto-tricore/src/lib.rs");

    let side_effecting_fns = [
        "mfcr",
        "mtcr",
        "mfdcr",
        "mtdcr",
        "dsync",
        "isync",
        "lsync",
        "enable",
        "disable",
        "disable_and_save",
        "restore",
        "wait",
        "debug",
        "syscall",
        "hvcall",
    ];
    assert_eq!(side_effecting_fns.len(), 15);

    for name in side_effecting_fns {
        let body = extract_fn_source(&src, name);
        assert!(
            body.contains("core::arch::asm!"),
            "TriCore `{name}` should contain inline asm"
        );
        assert!(
            !body.contains("nomem"),
            "TriCore side-effecting `{name}` must not pass `nomem`:\n{body}"
        );
    }

    let pure_dsp_fns = [
        "add_h", "sub_h", "adds_h", "subs_h", "mul_q", "madd_q", "msub_q", "ftoq31z", "q31tof",
    ];
    for name in pure_dsp_fns {
        let body = extract_fn_source(&src, name);
        assert!(
            body.contains("pure") && body.contains("nomem"),
            "TriCore pure DSP `{name}` must retain `pure` and `nomem`:\n{body}"
        );
    }
}

#[test]
fn rh850_hal_side_effecting_asm_omits_nomem_and_restore_has_release_fence() {
    let path = repo_root().join("crates/rustauto-rh850/src/lib.rs");
    let src = fs::read_to_string(&path).expect("read rustauto-rh850/src/lib.rs");

    let side_effecting_fns = [
        "stsr",
        "ldsr",
        "read_sr",
        "write_sr",
        "syncm",
        "syncp",
        "synci",
        "synce",
        "di",
        "ei",
        "disable_and_save",
        "halt",
        "snooze",
        "cll",
        "fetrap",
        "syscall",
        "hvtrap",
        "trap0",
        "rie",
    ];
    assert_eq!(side_effecting_fns.len(), 19);

    for name in side_effecting_fns {
        let body = extract_fn_source(&src, name);
        assert!(
            body.contains("core::arch::asm!"),
            "RH850 `{name}` should contain inline asm"
        );
        assert!(
            !body.contains("nomem"),
            "RH850 side-effecting `{name}` must not pass `nomem`:\n{body}"
        );
    }

    let pure_alu_fns = [
        "bsw", "bsh", "hsw", "hsh", "sch0r", "sch1r", "sch0l", "sch1l", "satadd", "satsub",
    ];
    for name in pure_alu_fns {
        let body = extract_fn_source(&src, name);
        assert!(
            body.contains("pure") && body.contains("nomem"),
            "RH850 pure ALU `{name}` must retain `pure` and `nomem`:\n{body}"
        );
    }

    let restore_body = extract_fn_source(&src, "restore");
    assert!(
        restore_body.contains("compiler_fence") && restore_body.contains("Ordering::Release"),
        "RH850 `restore` must issue `compiler_fence(Ordering::Release)`:\n{restore_body}"
    );
}

#[test]
fn atomic64_asm_blocks_omit_nomem_and_compile_on_host() {
    let path = repo_root().join("crates/rustauto-atomic64/src/lib.rs");
    let src = fs::read_to_string(&path).expect("read rustauto-atomic64/src/lib.rs");

    assert_eq!(
        src.matches("core::arch::asm!").count(),
        5,
        "expected 5 inline asm blocks in rustauto-atomic64"
    );
    assert!(
        !src.contains("nomem"),
        "rustauto-atomic64 must not pass `nomem` to any IRQ/barrier asm! block"
    );

    let tmp = PrivateTempDir::new("rustauto_atomic64_build").expect("create temp dir");
    let out = tmp.path().join("librustauto_atomic64.rlib");
    let output = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib", "-O", "-D", "warnings"])
        .arg(&path)
        .arg("-o")
        .arg(&out)
        .output()
        .expect("run rustc on rustauto-atomic64");
    assert!(
        output.status.success(),
        "rustauto-atomic64 failed to compile on host:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn llvm_ir_emits_memory_clobbers_and_preserves_loads_and_spin_waits_at_opt() {
    let tmp = PrivateTempDir::new("rustauto_llvm_ir_clobbers").expect("create temp dir");
    let src_path = tmp.path().join("clobber_proof.rs");
    let ll_path = tmp.path().join("clobber_proof.ll");

    let proof_src = r#"
#![no_std]

use core::sync::atomic::{Ordering, compiler_fence};

const PSW_ID_MASK: u32 = 1 << 5;

#[unsafe(no_mangle)]
pub extern "C" fn asm_nostack_preserves_flags() {
    unsafe { core::arch::asm!("", options(nostack, preserves_flags)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn asm_nostack() {
    unsafe { core::arch::asm!("", options(nostack)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn asm_preserves_flags() {
    unsafe { core::arch::asm!("", options(preserves_flags)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn asm_pure_nomem_dsp(x: usize) -> usize {
    let out: usize;
    unsafe {
        core::arch::asm!(
            "/* dsp {0} */",
            inout(reg) x => out,
            options(pure, nomem, nostack, preserves_flags),
        );
    }
    out
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn barrier_preserves_reload(ptr: *const u32) -> u64 {
    let before = unsafe { *ptr };
    unsafe { core::arch::asm!("", options(nostack, preserves_flags)) };
    let after = unsafe { *ptr };
    (before as u64) | ((after as u64) << 32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn spin_wait_preserves_loop_load(flag: *const u32) {
    while unsafe { *flag == 0 } {
        unsafe { core::arch::asm!("", options(nostack, preserves_flags)) };
    }
}

#[inline(always)]
unsafe fn rh850_like_restore(prev: u32) {
    compiler_fence(Ordering::Release);
    if (prev & PSW_ID_MASK) == 0 {
        unsafe { core::arch::asm!("", options(nostack, preserves_flags)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rh850_nested_restore_fence(ptr: *mut u32) {
    unsafe { *ptr = 1 };
    unsafe { rh850_like_restore(PSW_ID_MASK) };
    unsafe { *ptr = 2 };
}
"#;
    fs::write(&src_path, proof_src).expect("write clobber_proof.rs");

    let output = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-type=lib",
            "-O",
            "--emit=llvm-ir",
            "-o",
        ])
        .arg(&ll_path)
        .arg(&src_path)
        .output()
        .expect("run rustc --emit=llvm-ir");
    assert!(
        output.status.success(),
        "rustc --emit=llvm-ir failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let ir = fs::read_to_string(&ll_path).expect("read LLVM IR");

    for sym in [
        "asm_nostack_preserves_flags",
        "asm_nostack",
        "asm_preserves_flags",
    ] {
        let fn_ir = extract_llvm_fn(&ir, sym);
        assert!(
            fn_ir.contains("~{memory}"),
            "expected `~{{memory}}` clobber in `{sym}` IR:\n{fn_ir}"
        );
    }

    let dsp_ir = extract_llvm_fn(&ir, "asm_pure_nomem_dsp");
    assert!(
        !dsp_ir.contains("~{memory}"),
        "pure DSP intrinsic must not emit `~{{memory}}`:\n{dsp_ir}"
    );

    let reload_ir = extract_llvm_fn(&ir, "barrier_preserves_reload");
    assert!(
        reload_ir.contains("~{memory}"),
        "barrier_preserves_reload missing `~{{memory}}`:\n{reload_ir}"
    );
    let load_count = reload_ir.matches("load i32,").count();
    assert!(
        load_count >= 2,
        "expected >= 2 `load i32` instructions across barrier, found {load_count}:\n{reload_ir}"
    );

    let spin_ir = extract_llvm_fn(&ir, "spin_wait_preserves_loop_load");
    assert!(
        spin_ir.contains("~{memory}"),
        "spin_wait_preserves_loop_load missing `~{{memory}}`:\n{spin_ir}"
    );
    // The loop must reload `*flag` after the asm barrier inside the loop body
    // rather than hoisting a single load before an infinite loop.
    let asm_pos = spin_ir.find("~{memory}").expect("asm clobber in spin_wait");
    assert!(
        spin_ir[asm_pos..].contains("load i32,"),
        "spin-wait loop must reload `*flag` after the barrier inside the loop:\n{spin_ir}"
    );

    let fence_ir = extract_llvm_fn(&ir, "rh850_nested_restore_fence");
    assert!(
        fence_ir.contains("fence syncscope(\"singlethread\") release"),
        "nested RH850 restore must emit a Release compiler fence even when ei is skipped:\n{fence_ir}"
    );
}

fn clippy_driver_available() -> bool {
    Command::new("clippy-driver")
        .arg("--version")
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

#[test]
fn tricore_and_rh850_critical_section_compile_nostd_deny_docs_and_reject_send() {
    let root = repo_root();
    let has_clippy = clippy_driver_available();
    let crates = [
        ("tricore", root.join("crates/rustauto-tricore/src/lib.rs")),
        ("rh850", root.join("crates/rustauto-rh850/src/lib.rs")),
    ];

    for (arch, path) in crates {
        let src = fs::read_to_string(&path).expect("read HAL lib.rs");
        let section = extract_critical_section_section(&src);
        let tmp =
            PrivateTempDir::new(&format!("rustauto_cs_check_{arch}")).expect("create temp dir");

        // 1. Verify #![no_std] + #![deny(missing_docs)] + #![deny(clippy::missing_safety_doc)]
        let lib_path = tmp.path().join("lib.rs");
        let rlib_path = tmp.path().join("libcs.rlib");
        let harness = format!(
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Test harness for `{arch}` CriticalSection.\n\
             /// Mock disable_and_save.\n\
             /// # Safety\n\
             /// Mock.\n\
             pub unsafe fn disable_and_save() -> u32 {{ 0 }}\n\
             /// Mock restore.\n\
             /// # Safety\n\
             /// Mock.\n\
             pub unsafe fn restore(_prev: u32) {{}}\n\
             {section}\n"
        );
        fs::write(&lib_path, &harness).expect("write harness lib.rs");

        let rustc_out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=cs_check",
                "--crate-type=lib",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib_path)
            .arg(&lib_path)
            .output()
            .expect("run rustc on CriticalSection harness");
        assert!(
            rustc_out.status.success(),
            "{arch} CriticalSection failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&rustc_out.stderr)
        );

        // Also run clippy-driver when the clippy component is installed to enforce
        // clippy::missing_safety_doc. Checking `clippy-driver --version` avoids
        // failing on rustup's proxy shim under `--profile minimal` toolchains.
        if has_clippy {
            let clippy_out = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=cs_check",
                    "--crate-type=lib",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib_path)
                .arg(&lib_path)
                .output()
                .expect("run clippy-driver on CriticalSection harness");
            assert!(
                clippy_out.status.success(),
                "{arch} CriticalSection failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy_out.stderr)
            );
        }

        // 2. Verify CriticalSection is !Send.
        let not_send_path = tmp.path().join("not_send.rs");
        let not_send_out = tmp.path().join("libnot_send.rlib");
        let not_send_src = format!(
            "#![no_std]\n\
             pub unsafe fn disable_and_save() -> u32 {{ 0 }}\n\
             pub unsafe fn restore(_prev: u32) {{}}\n\
             {section}\n\
             fn assert_send<T: Send>() {{}}\n\
             pub fn check() {{ assert_send::<CriticalSection>(); }}\n"
        );
        fs::write(&not_send_path, &not_send_src).expect("write not_send.rs");
        let send_check = Command::new("rustc")
            .args(["--edition=2024", "--crate-type=lib", "-o"])
            .arg(&not_send_out)
            .arg(&not_send_path)
            .output()
            .expect("run rustc !Send check");
        assert!(
            !send_check.status.success(),
            "{arch} CriticalSection must NOT implement Send"
        );
        let stderr = String::from_utf8_lossy(&send_check.stderr);
        assert!(
            stderr.contains("Send"),
            "{arch} !Send check failed for unexpected reason:\n{stderr}"
        );
    }
}

#[test]
fn tricore_and_rh850_raii_guards_restore_on_normal_early_return_nested_and_unwind() {
    let root = repo_root();
    let tc_src = fs::read_to_string(root.join("crates/rustauto-tricore/src/lib.rs"))
        .expect("read tricore lib.rs");
    let rh_src = fs::read_to_string(root.join("crates/rustauto-rh850/src/lib.rs"))
        .expect("read rh850 lib.rs");

    let tc_section = extract_critical_section_section(&tc_src);
    let rh_section = extract_critical_section_section(&rh_src);

    let tmp = PrivateTempDir::new("rustauto_raii_runtime").expect("create temp dir");
    let bin_src = tmp.path().join("raii_test.rs");
    let bin_exe = tmp.path().join("raii_test");

    let runner = format!(
        r#"
mod tricore_mock {{
    use std::cell::Cell;

    thread_local! {{
        // TriCore ICR.IE: 1 = enabled, 0 = disabled.
        static ICR_IE: Cell<u32> = const {{ Cell::new(1) }};
        static RESTORE_CALLS: Cell<u32> = const {{ Cell::new(0) }};
    }}

    pub fn set_enabled(enabled: bool) {{
        ICR_IE.set(u32::from(enabled));
        RESTORE_CALLS.set(0);
    }}

    pub fn is_enabled() -> bool {{
        ICR_IE.get() != 0
    }}

    pub fn restore_calls() -> u32 {{
        RESTORE_CALLS.get()
    }}

    pub unsafe fn disable_and_save() -> u32 {{
        let prev = ICR_IE.get();
        ICR_IE.set(0);
        prev
    }}

    pub unsafe fn restore(prev: u32) {{
        RESTORE_CALLS.set(RESTORE_CALLS.get() + 1);
        ICR_IE.set(prev);
    }}

    {tc_section}
}}

mod rh850_mock {{
    use std::cell::Cell;
    use core::sync::atomic::{{Ordering, compiler_fence}};

    pub const PSW_ID_MASK: u32 = 1 << 5;

    thread_local! {{
        // RH850 PSW.ID: 0 = enabled, PSW_ID_MASK = disabled.
        static PSW: Cell<u32> = const {{ Cell::new(0) }};
        static EI_CALLS: Cell<u32> = const {{ Cell::new(0) }};
    }}

    pub fn set_enabled(enabled: bool) {{
        PSW.set(if enabled {{ 0 }} else {{ PSW_ID_MASK }});
        EI_CALLS.set(0);
    }}

    pub fn is_enabled() -> bool {{
        (PSW.get() & PSW_ID_MASK) == 0
    }}

    pub fn ei_calls() -> u32 {{
        EI_CALLS.get()
    }}

    pub unsafe fn ei() {{
        EI_CALLS.set(EI_CALLS.get() + 1);
        PSW.set(PSW.get() & !PSW_ID_MASK);
    }}

    pub unsafe fn disable_and_save() -> u32 {{
        let prev = PSW.get();
        PSW.set(prev | PSW_ID_MASK);
        prev
    }}

    pub unsafe fn restore(prev: u32) {{
        compiler_fence(Ordering::Release);
        if (prev & PSW_ID_MASK) == 0 {{
            unsafe {{ ei() }};
        }}
    }}

    {rh_section}
}}

fn tricore_early_return(flag: bool) -> Result<u32, &'static str> {{
    let _guard = unsafe {{ tricore_mock::CriticalSection::enter() }};
    assert!(!tricore_mock::is_enabled());
    if flag {{
        return Err("early exit");
    }}
    Ok(7)
}}

fn rh850_early_return(flag: bool) -> Result<u32, &'static str> {{
    let _guard = unsafe {{ rh850_mock::CriticalSection::enter() }};
    assert!(!rh850_mock::is_enabled());
    if flag {{
        return Err("early exit");
    }}
    Ok(9)
}}

fn main() {{
    // --- TriCore ---
    // 1. Normal scope exit
    tricore_mock::set_enabled(true);
    {{
        let guard = unsafe {{ tricore_mock::CriticalSection::enter() }};
        assert_eq!(guard.saved_state(), 1);
        assert!(!tricore_mock::is_enabled());
    }}
    assert!(tricore_mock::is_enabled());
    assert_eq!(tricore_mock::restore_calls(), 1);

    // 2. Normal closure return
    tricore_mock::set_enabled(true);
    let v = unsafe {{
        tricore_mock::without_interrupts(|| {{
            assert!(!tricore_mock::is_enabled());
            42u32
        }})
    }};
    assert_eq!(v, 42);
    assert!(tricore_mock::is_enabled());

    // 3. Early return
    tricore_mock::set_enabled(true);
    assert_eq!(tricore_early_return(true), Err("early exit"));
    assert!(tricore_mock::is_enabled());

    // 4. Nested critical sections
    tricore_mock::set_enabled(true);
    {{
        let _outer = unsafe {{ tricore_mock::CriticalSection::enter() }};
        assert!(!tricore_mock::is_enabled());
        {{
            let inner = unsafe {{ tricore_mock::CriticalSection::enter() }};
            assert_eq!(inner.saved_state(), 0);
            assert!(!tricore_mock::is_enabled());
        }}
        assert!(!tricore_mock::is_enabled());
    }}
    assert!(tricore_mock::is_enabled());
    assert_eq!(tricore_mock::restore_calls(), 2);

    // 5. Unwinding panic (CriticalSection and without_interrupts)
    tricore_mock::set_enabled(true);
    let res = std::panic::catch_unwind(|| {{
        let _guard = unsafe {{ tricore_mock::CriticalSection::enter() }};
        assert!(!tricore_mock::is_enabled());
        panic!("boom in tricore guard");
    }});
    assert!(res.is_err());
    assert!(tricore_mock::is_enabled());

    tricore_mock::set_enabled(true);
    let res = std::panic::catch_unwind(|| unsafe {{
        tricore_mock::without_interrupts(|| {{
            assert!(!tricore_mock::is_enabled());
            panic!("boom in tricore closure");
        }})
    }});
    assert!(res.is_err());
    assert!(tricore_mock::is_enabled());

    // --- RH850 ---
    // 1. Normal scope exit
    rh850_mock::set_enabled(true);
    {{
        let guard = unsafe {{ rh850_mock::CriticalSection::enter() }};
        assert_eq!(guard.saved_state(), 0);
        assert!(!rh850_mock::is_enabled());
    }}
    assert!(rh850_mock::is_enabled());
    assert_eq!(rh850_mock::ei_calls(), 1);

    // 2. Normal closure return
    rh850_mock::set_enabled(true);
    let v = unsafe {{
        rh850_mock::without_interrupts(|| {{
            assert!(!rh850_mock::is_enabled());
            99u32
        }})
    }};
    assert_eq!(v, 99);
    assert!(rh850_mock::is_enabled());
    assert_eq!(rh850_mock::ei_calls(), 1);

    // 3. Early return
    rh850_mock::set_enabled(true);
    assert_eq!(rh850_early_return(true), Err("early exit"));
    assert!(rh850_mock::is_enabled());

    // 4. Nested critical sections: inner drop must NOT call ei; outer drop calls ei once
    rh850_mock::set_enabled(true);
    {{
        let _outer = unsafe {{ rh850_mock::CriticalSection::enter() }};
        assert!(!rh850_mock::is_enabled());
        {{
            let inner = unsafe {{ rh850_mock::CriticalSection::enter() }};
            assert_eq!(inner.saved_state() & rh850_mock::PSW_ID_MASK, rh850_mock::PSW_ID_MASK);
            assert!(!rh850_mock::is_enabled());
        }}
        assert!(!rh850_mock::is_enabled());
        assert_eq!(rh850_mock::ei_calls(), 0);
    }}
    assert!(rh850_mock::is_enabled());
    assert_eq!(rh850_mock::ei_calls(), 1);

    // 5. Unwinding panic (CriticalSection and without_interrupts)
    rh850_mock::set_enabled(true);
    let res = std::panic::catch_unwind(|| {{
        let _guard = unsafe {{ rh850_mock::CriticalSection::enter() }};
        assert!(!rh850_mock::is_enabled());
        panic!("boom in rh850 guard");
    }});
    assert!(res.is_err());
    assert!(rh850_mock::is_enabled());
    assert_eq!(rh850_mock::ei_calls(), 1);

    rh850_mock::set_enabled(true);
    let res = std::panic::catch_unwind(|| unsafe {{
        rh850_mock::without_interrupts(|| {{
            assert!(!rh850_mock::is_enabled());
            panic!("boom in rh850 closure");
        }})
    }});
    assert!(res.is_err());
    assert!(rh850_mock::is_enabled());
    assert_eq!(rh850_mock::ei_calls(), 1);
}}
"#
    );

    fs::write(&bin_src, runner).expect("write raii_test.rs");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "-C", "panic=unwind", "-o"])
        .arg(&bin_exe)
        .arg(&bin_src)
        .output()
        .expect("compile raii_test.rs");
    assert!(
        compile.status.success(),
        "failed to compile RAII runtime test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_exe)
        .output()
        .expect("execute raii_test binary");
    assert!(
        run.status.success(),
        "RAII runtime test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

fn extract_rh850_isr_macros_section(src: &str) -> &str {
    let start = src
        .find("/// Generates an EI-level hardware interrupt trampoline")
        .expect("find start of RH850 ISR macros section");
    &src[start..]
}

#[test]
fn rh850_isr_macros_compile_with_deny_docs_and_expand_expected_trampolines() {
    let path = repo_root().join("crates/rustauto-rh850/src/lib.rs");
    let src = fs::read_to_string(&path).expect("read crates/rustauto-rh850/src/lib.rs");
    let macros_section = extract_rh850_isr_macros_section(&src);

    // 1. Verify macro definitions compile cleanly under #![no_std] + #![deny(missing_docs)] + -D warnings.
    let tmp = PrivateTempDir::new("rustauto_rh850_isr_macros").expect("create temp dir");
    let lib_src = tmp.path().join("isr_macros_lib.rs");
    let lib_rlib = tmp.path().join("libisr_macros.rlib");
    let lib_harness = format!(
        "#![no_std]\n\
         #![deny(missing_docs)]\n\
         #![deny(clippy::missing_safety_doc)]\n\
         //! Test harness for RH850 ISR trampoline macros.\n\
         {macros_section}\n"
    );
    fs::write(&lib_src, &lib_harness).expect("write isr_macros_lib.rs");

    let rustc_lib = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-name=isr_macros_check",
            "--crate-type=lib",
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&lib_rlib)
        .arg(&lib_src)
        .output()
        .expect("run rustc on RH850 ISR macro harness");
    assert!(
        rustc_lib.status.success(),
        "RH850 ISR macros failed #![no_std]/missing_docs check:\n{}",
        String::from_utf8_lossy(&rustc_lib.stderr)
    );

    if clippy_driver_available() {
        let clippy_lib = Command::new("clippy-driver")
            .args([
                "--edition=2024",
                "--crate-name=isr_macros_check",
                "--crate-type=lib",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&lib_rlib)
            .arg(&lib_src)
            .output()
            .expect("run clippy-driver on RH850 ISR macro harness");
        assert!(
            clippy_lib.status.success(),
            "RH850 ISR macros failed clippy check:\n{}",
            String::from_utf8_lossy(&clippy_lib.stderr)
        );
    }

    // 2. Compile & execute macro expansion harness (replacing `core::arch::naked_asm!`
    //    with a host capture macro and toggling `target_feature = "fpu"` via cfg flag)
    //    to verify exact emitted trampoline assembly for all 5 ISR macros.
    let capture_macros = macros_section
        .replace("core::arch::naked_asm!", "capture_naked_asm!")
        .replace("#[unsafe(naked)]\n", "")
        .replace("#[unsafe(no_mangle)]\n", "")
        .replace("target_feature = \"fpu\"", "feature = \"mock_fpu\"");

    let expand_src = tmp.path().join("isr_expand_test.rs");
    let expand_harness = format!(
        r#"
use std::cell::RefCell;

thread_local! {{
    static LAST_ASM: RefCell<Vec<&'static str>> = const {{ RefCell::new(Vec::new()) }};
}}

macro_rules! capture_naked_asm {{
    ($($line:literal),+ , handler = sym $h:path $(,)?) => {{
        let _ = $h as extern "C" fn();
        LAST_ASM.with(|cell| {{
            *cell.borrow_mut() = vec![$($line),+];
        }});
    }};
}}

{capture_macros}

extern "C" fn dummy_handler() {{}}

rh850_ei_isr!(pub isr_ei => dummy_handler);
rh850_fe_isr!(pub isr_fe => dummy_handler);
rh850_banked_isr!(pub isr_banked => dummy_handler);
rh850_ei_nested_isr!(pub isr_nested => dummy_handler);
rh850_ei_fxu_isr!(pub isr_fxu => dummy_handler);

fn capture(f: unsafe extern "C" fn()) -> Vec<&'static str> {{
    unsafe {{ f() }};
    LAST_ASM.with(|cell| cell.borrow().clone())
}}

fn pos(asm: &[&str], needle: &str) -> usize {{
    asm.iter()
        .position(|&s| s == needle)
        .unwrap_or_else(|| panic!("missing instruction `{{needle}}` in:\n{{asm:#?}}"))
}}

fn main() {{
    let has_fpu = cfg!(feature = "mock_fpu");

    // 1. rh850_ei_isr!
    let ei = capture(isr_ei);
    assert_eq!(ei.last().copied(), Some("eiret"));
    let jarl_ei = pos(&ei, "jarl {{handler}}, r31");
    if has_fpu {{
        assert!(pos(&ei, "shr 16, r1") < pos(&ei, "stsr 6, r1, 0"));
        assert!(pos(&ei, "stsr 6, r1, 0") < jarl_ei);
        assert!(pos(&ei, "ldsr r1, 6, 0") > jarl_ei);
    }} else {{
        assert!(!ei.contains(&"stsr 6, r1, 0"));
        assert!(!ei.contains(&"ldsr r1, 6, 0"));
    }}

    // 2. rh850_fe_isr!
    let fe = capture(isr_fe);
    assert_eq!(fe.last().copied(), Some("feret"));
    let jarl_fe = pos(&fe, "jarl {{handler}}, r31");
    if has_fpu {{
        assert!(pos(&fe, "shr 16, r1") < pos(&fe, "stsr 6, r1, 0"));
        assert!(pos(&fe, "stsr 6, r1, 0") < jarl_fe);
        assert!(pos(&fe, "ldsr r1, 6, 0") > jarl_fe);
    }} else {{
        assert!(!fe.contains(&"stsr 6, r1, 0"));
        assert!(!fe.contains(&"ldsr r1, 6, 0"));
    }}

    // 3. rh850_banked_isr!
    let banked = capture(isr_banked);
    let resbank_idx = pos(&banked, "resbank");
    let eiret_idx = pos(&banked, "eiret");
    assert!(resbank_idx < eiret_idx);
    if has_fpu {{
        let cu0_shift = pos(&banked, "shr 16, r1");
        let save_fpsr = pos(&banked, "stsr 6, r1, 0");
        let jarl_b = pos(&banked, "jarl {{handler}}, r31");
        let restore_fpsr = pos(&banked, "ldsr r1, 6, 0");
        assert!(cu0_shift < save_fpsr);
        assert!(save_fpsr < jarl_b);
        assert!(jarl_b < restore_fpsr);
        assert!(restore_fpsr < resbank_idx);
    }} else {{
        assert!(!banked.contains(&"stsr 6, r1, 0"));
        assert!(!banked.contains(&"ldsr r1, 6, 0"));
    }}

    // 4. rh850_ei_nested_isr!
    let nested = capture(isr_nested);
    let save_eipc = pos(&nested, "stsr 0, r6, 0");
    let save_eipsw = pos(&nested, "stsr 1, r7, 0");
    let ei_idx = pos(&nested, "ei");
    let jarl_n = pos(&nested, "jarl {{handler}}, r31");
    let di_idx = pos(&nested, "di");
    let restore_eipsw = pos(&nested, "ldsr r7, 1, 0");
    let restore_eipc = pos(&nested, "ldsr r6, 0, 0");
    let eiret_n = pos(&nested, "eiret");
    assert!(save_eipc < ei_idx && save_eipsw < ei_idx);
    assert!(ei_idx < jarl_n && jarl_n < di_idx);
    assert!(di_idx < restore_eipsw && restore_eipsw < restore_eipc && restore_eipc < eiret_n);
    if has_fpu {{
        assert!(pos(&nested, "shr 16, r1") < pos(&nested, "stsr 6, r1, 0"));
        assert!(pos(&nested, "stsr 6, r1, 0") < ei_idx);
        assert!(pos(&nested, "ldsr r1, 6, 0") > di_idx);
    }} else {{
        assert!(!nested.contains(&"stsr 6, r1, 0"));
        assert!(!nested.contains(&"ldsr r1, 6, 0"));
    }}

    // 5. rh850_ei_fxu_isr!
    let fxu = capture(isr_fxu);
    let cu1_shift = pos(&fxu, "shr 17, r1");
    let psw_read = fxu[..cu1_shift]
        .iter()
        .rposition(|s| *s == "stsr 5, r1, 0")
        .expect("missing PSW read before CU1 shift");
    let cu1_mask = fxu[cu1_shift..]
        .iter()
        .position(|s| *s == "andi 1, r1, r1")
        .map(|i| cu1_shift + i)
        .expect("missing CU1 mask after CU1 shift");
    let save_fxsr = pos(&fxu, "stsr 6, r2, 10");
    let jarl_f = pos(&fxu, "jarl {{handler}}, r31");
    let restore_fxsr = pos(&fxu, "ldsr r2, 6, 10");
    let eiret_f = pos(&fxu, "eiret");
    assert!(psw_read < cu1_shift && cu1_shift < cu1_mask && cu1_mask < save_fxsr);
    assert!(save_fxsr < jarl_f && jarl_f < restore_fxsr && restore_fxsr < eiret_f);
    assert_eq!(fxu.iter().filter(|s| s.starts_with("stv.w ")).count(), 128);
    assert_eq!(fxu.iter().filter(|s| s.starts_with("ldv.w ")).count(), 128);
    assert!(fxu.contains(&"stv.w 0, wr0, 0[r3]"));
    assert!(fxu.contains(&"stv.w 3, wr31, 508[r3]"));
    assert!(fxu.contains(&"ldv.w 1, 0[r3], wr0"));
    assert!(fxu.contains(&"ldv.w 8, 508[r3], wr31"));
    if has_fpu {{
        assert!(pos(&fxu, "shr 16, r1") < pos(&fxu, "stsr 6, r1, 0"));
        assert!(pos(&fxu, "stsr 6, r1, 0") < psw_read);
        assert!(pos(&fxu, "ldsr r1, 6, 0") > restore_fxsr);
    }} else {{
        assert!(!fxu.contains(&"stsr 6, r1, 0"));
        assert!(!fxu.contains(&"ldsr r1, 6, 0"));
    }}
}}
"#
    );
    fs::write(&expand_src, expand_harness).expect("write isr_expand_test.rs");

    for (label, extra_args) in [
        ("with_fpu", vec!["--cfg", "feature=\"mock_fpu\""]),
        ("without_fpu", vec![]),
    ] {
        let exe = tmp.path().join(format!("isr_expand_{label}"));
        let mut cmd = Command::new("rustc");
        cmd.args(["--edition=2024", "-o"]).arg(&exe);
        cmd.args(&extra_args);
        cmd.arg(&expand_src);
        let compile = cmd.output().expect("compile isr_expand_test.rs");
        assert!(
            compile.status.success(),
            "RH850 ISR macro expansion test ({label}) failed to compile:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );

        let run = Command::new(&exe)
            .output()
            .expect("execute isr_expand_test binary");
        assert!(
            run.status.success(),
            "RH850 ISR macro expansion test ({label}) failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }
}

#[test]
fn tricore_ir_module_compiles_with_deny_docs_clippy_and_passes_mmio_and_macro_tests() {
    let root = repo_root();
    let ir_src = fs::read_to_string(root.join("crates/rustauto-tricore/src/ir.rs"))
        .expect("read crates/rustauto-tricore/src/ir.rs");
    let smp_src = fs::read_to_string(root.join("crates/rustauto-tricore/src/smp.rs"))
        .expect("read crates/rustauto-tricore/src/smp.rs");

    // 1. Verify ir.rs compiles cleanly under #![no_std], #![deny(missing_docs)],
    //    #![deny(clippy::missing_safety_doc)], and -D warnings (rustc + clippy-driver).
    let tmp = PrivateTempDir::new("rustauto_tricore_ir_check").expect("create temp dir");
    let lib_src = tmp.path().join("tricore_ir_check.rs");
    let lib_rlib = tmp.path().join("libtricore_ir_check.rlib");
    let lib_harness = format!(
        "#![no_std]\n\
         #![deny(missing_docs)]\n\
         #![deny(clippy::missing_safety_doc)]\n\
         //! Host compile & lint harness for `rustauto-tricore::ir`.\n\
         /// Minimal CSFR constants.\n\
         pub mod csfr {{ /// Interrupt Control Register.\n pub const ICR: u16 = 0xFE2C; }}\n\
         /// Mock `mfcr`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{ 0 }}\n\
         /// Mock `dsync`.\n\
         pub fn dsync() {{}}\n\
         /// Mock `isync`.\n\
         pub fn isync() {{}}\n\
         /// Mock `disable_and_save`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn disable_and_save() -> u32 {{ 0 }}\n\
         /// Mock `restore`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn restore(_prev: u32) {{}}\n\
         pub mod smp {{\n{smp_src}\n}}\n\
         pub mod ir {{\n{ir_src}\n}}\n"
    );
    fs::write(&lib_src, &lib_harness).expect("write tricore_ir_check.rs");

    let rustc_lib = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-name=tricore_ir_check",
            "--crate-type=lib",
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&lib_rlib)
        .arg(&lib_src)
        .output()
        .expect("run rustc on TriCore IR harness");
    assert!(
        rustc_lib.status.success(),
        "TriCore IR module failed #![no_std]/missing_docs check:\n{}",
        String::from_utf8_lossy(&rustc_lib.stderr)
    );

    if clippy_driver_available() {
        let clippy_lib = Command::new("clippy-driver")
            .args([
                "--edition=2024",
                "--crate-name=tricore_ir_check",
                "--crate-type=lib",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&lib_rlib)
            .arg(&lib_src)
            .output()
            .expect("run clippy-driver on TriCore IR harness");
        assert!(
            clippy_lib.status.success(),
            "TriCore IR module failed clippy check:\n{}",
            String::from_utf8_lossy(&clippy_lib.stderr)
        );
    }

    // 2. Runtime harness testing TC3xx & TC4xx SRC encoding/decoding, volatile MMIO +
    //    dsync/isync barriers, software request -> ISR dispatch -> clear -> return, and
    //    `tricore_interrupt!` / `tricore_inttab!` macro expansion.
    let ir_capture = ir_src.replace("core::arch::global_asm!", "capture_global_asm!");
    let bin_src = tmp.path().join("tricore_ir_runtime.rs");
    let bin_exe = tmp.path().join("tricore_ir_runtime");
    let runtime_harness = format!(
        r#"
use std::cell::RefCell;
use std::sync::atomic::{{AtomicUsize, Ordering}};

static DSYNC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ISYNC_COUNT: AtomicUsize = AtomicUsize::new(0);
static MOCK_ICR: AtomicUsize = AtomicUsize::new((1 << 15) | 10);

thread_local! {{
    static CAPTURED_ASM: RefCell<Vec<String>> = const {{ RefCell::new(Vec::new()) }};
}}

macro_rules! capture_global_asm {{
    ($asm:expr $(, handler = sym $h:path)? $(,)?) => {{
        const _: &str = $asm;
    }};
}}

pub mod csfr {{
    pub const ICR: u16 = 0xFE2C;
}}

pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    assert_eq!(ADDR, csfr::ICR);
    MOCK_ICR.load(Ordering::SeqCst) as u32
}}

pub fn dsync() {{
    DSYNC_COUNT.fetch_add(1, Ordering::SeqCst);
}}

pub fn isync() {{
    ISYNC_COUNT.fetch_add(1, Ordering::SeqCst);
}}

pub unsafe fn disable_and_save() -> u32 {{
    0
}}

pub unsafe fn restore(_prev: u32) {{}}

pub mod smp {{
{smp_src}
}}

pub mod ir {{
{ir_capture}
}}

static ISR_HITS: AtomicUsize = AtomicUsize::new(0);
static mut MOCK_SRC_STORAGE: u32 = 0;

extern "C" fn test_sw_isr() {{
    ISR_HITS.fetch_add(1, Ordering::SeqCst);
    let src = ir::SrcReg::new(core::ptr::addr_of_mut!(MOCK_SRC_STORAGE) as usize);
    unsafe {{ ir::tc3xx::clear_request(src) }};
}}

tricore_interrupt!(Cpu0, 10, test_sw_isr);
tricore_interrupt!(nested, Cpu1, 20, test_sw_isr);
tricore_inttab!(Cpu1);

fn main() {{
    // ICR helpers
    unsafe {{
        assert_eq!(ir::current_cpu_priority(), 10);
        assert!(ir::interrupts_enabled());
    }}

    // TC3xx TOS mapping: Cpu0=0, Dma=1, Cpu1=2..Cpu5=6
    assert_eq!(ir::tc3xx::Tos::from_core(smp::CoreId::Cpu0) as u8, 0);
    assert_eq!(ir::tc3xx::Tos::from_core(smp::CoreId::Cpu1) as u8, 2);
    assert_eq!(ir::tc3xx::Tos::from_core(smp::CoreId::Cpu5) as u8, 6);
    assert_eq!(ir::tc3xx::gpsr_addr(0, 0), 0xF003_8990);
    assert_eq!(ir::tc3xx::gpsr_addr(1, 3), 0xF003_8990 + 0x20 + 0x0C);

    let enc3 = ir::tc3xx::encode_src(10, ir::tc3xx::Tos::Cpu1, true);
    assert_eq!(ir::tc3xx::decode_priority(enc3), 10);
    assert_eq!(ir::tc3xx::decode_tos(enc3), Some(ir::tc3xx::Tos::Cpu1));
    assert!(ir::tc3xx::is_enabled_raw(enc3));

    // TC4xx TOS mapping: Cpu0=0..Cpu5=5, Dma0=6, Dma1=7, CpuCs=8 + VM field
    assert_eq!(ir::tc4xx::Tos::from_core(smp::CoreId::Cpu0) as u8, 0);
    assert_eq!(ir::tc4xx::Tos::from_core(smp::CoreId::Cpu1) as u8, 1);
    assert_eq!(ir::tc4xx::Tos::from_core(smp::CoreId::Cpu5) as u8, 5);
    let enc4 = ir::tc4xx::encode_src_vm(42, ir::tc4xx::Tos::Cpu3, 2, true);
    assert_eq!(ir::tc4xx::decode_priority(enc4), 42);
    assert_eq!(ir::tc4xx::decode_tos(enc4), Some(ir::tc4xx::Tos::Cpu3));
    assert_eq!(ir::tc4xx::decode_vm(enc4), 2);
    assert!(ir::tc4xx::is_enabled_raw(enc4));

    // Volatile MMIO + dsync/isync + software request -> ISR -> clear -> clean return
    let src = ir::SrcReg::new(core::ptr::addr_of_mut!(MOCK_SRC_STORAGE) as usize);
    DSYNC_COUNT.store(0, Ordering::SeqCst);
    ISYNC_COUNT.store(0, Ordering::SeqCst);
    unsafe {{
        ir::tc3xx::init_for_core(src, smp::CoreId::Cpu1, 10);
        assert!(!ir::tc3xx::is_enabled(src));
        ir::tc3xx::enable(src);
        assert!(ir::tc3xx::is_enabled(src));
        ir::tc3xx::set_request(src);
        // Simulate hardware latching SRR when SETR is written
        let raw = core::ptr::read_volatile(src.as_ptr());
        assert_ne!(raw & ir::SETR_MASK, 0);
        core::ptr::write_volatile(src.as_mut_ptr(), (raw & !ir::SRC_WRITE_ACTION_MASK) | ir::SRR_MASK);
        assert!(ir::tc3xx::is_pending(src));
        // Dispatch registered ISR
        test_sw_isr();
        let after = core::ptr::read_volatile(src.as_ptr());
        assert_ne!(after & ir::CLRR_MASK, 0);
        assert_ne!(after & ir::SWSCLR_MASK, 0);
        assert_eq!(after & ir::SETR_MASK, 0);
        // Hardware clears SRR when CLRR is written
        core::ptr::write_volatile(src.as_mut_ptr(), after & !(ir::SRR_MASK | ir::SRC_WRITE_ACTION_MASK));
        assert!(!ir::tc3xx::is_pending(src));
    }}
    assert_eq!(ISR_HITS.load(Ordering::SeqCst), 1);
    assert_eq!(DSYNC_COUNT.load(Ordering::SeqCst), 4);
    assert_eq!(ISYNC_COUNT.load(Ordering::SeqCst), 4);

    // TC4xx MMIO roundtrip
    let mut tc4_src_word = 0u32;
    let tc4_src = ir::SrcReg::new(&mut tc4_src_word as *mut u32 as usize);
    unsafe {{
        ir::tc4xx::init_for_vm(tc4_src, ir::tc4xx::Tos::Cpu2, 3, 15);
        ir::tc4xx::enable(tc4_src);
        assert!(ir::tc4xx::is_enabled(tc4_src));
        let raw = core::ptr::read_volatile(tc4_src.as_ptr());
        assert_eq!(ir::tc4xx::decode_priority(raw), 15);
        assert_eq!(ir::tc4xx::decode_tos(raw), Some(ir::tc4xx::Tos::Cpu2));
        assert_eq!(ir::tc4xx::decode_vm(raw), 3);
        ir::tc4xx::disable(tc4_src);
        assert!(!ir::tc4xx::is_enabled(tc4_src));
    }}
}}
"#
    );
    fs::write(&bin_src, runtime_harness).expect("write tricore_ir_runtime.rs");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "-o"])
        .arg(&bin_exe)
        .arg(&bin_src)
        .output()
        .expect("compile tricore_ir_runtime.rs");
    assert!(
        compile.status.success(),
        "TriCore IR runtime test failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_exe)
        .output()
        .expect("execute tricore_ir_runtime");
    assert!(
        run.status.success(),
        "TriCore IR runtime test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_intc_module_compiles_with_deny_docs_clippy_and_passes_mmio_and_macro_tests() {
    let root = repo_root();
    let intc_src = fs::read_to_string(root.join("crates/rustauto-rh850/src/intc.rs"))
        .expect("read crates/rustauto-rh850/src/intc.rs");
    let smp_src = fs::read_to_string(root.join("crates/rustauto-rh850/src/smp.rs"))
        .expect("read crates/rustauto-rh850/src/smp.rs");

    // 1. Verify intc.rs compiles cleanly under #![no_std], #![deny(missing_docs)],
    //    #![deny(clippy::missing_safety_doc)], and -D warnings (rustc + clippy-driver).
    let tmp = PrivateTempDir::new("rustauto_rh850_intc_check").expect("create temp dir");
    let lib_src = tmp.path().join("rh850_intc_check.rs");
    let lib_rlib = tmp.path().join("librh850_intc_check.rlib");
    let lib_harness = format!(
        "#![no_std]\n\
         #![deny(missing_docs)]\n\
         #![deny(clippy::missing_safety_doc)]\n\
         //! Host compile & lint harness for `rustauto-rh850::intc`.\n\
         /// Minimal SR constants.\n\
         pub mod sr {{ /// Packed descriptors.\n pub mod id {{ /// PEID.\n pub const PEID: u16 = 0x0200; }} }}\n\
         /// Mock `read_sr`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn read_sr<const REG: u16>() -> u32 {{ 0 }}\n\
         /// Mock `syncm`.\n\
         pub fn syncm() {{}}\n\
         /// Mock `syncp`.\n\
         pub fn syncp() {{}}\n\
         /// Mock `snooze`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn snooze() {{}}\n\
         /// Mock `disable_and_save`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn disable_and_save() -> u32 {{ 0 }}\n\
         /// Mock `restore`.\n\
         /// # Safety\n\
         /// Host mock.\n\
         pub unsafe fn restore(_prev: u32) {{}}\n\
         pub mod smp {{\n{smp_src}\n}}\n\
         pub mod intc {{\n{intc_src}\n}}\n"
    );
    fs::write(&lib_src, &lib_harness).expect("write rh850_intc_check.rs");

    let rustc_lib = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-name=rh850_intc_check",
            "--crate-type=lib",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            "cfg(target_arch, values(\"rh850\"))",
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&lib_rlib)
        .arg(&lib_src)
        .output()
        .expect("run rustc on RH850 INTC harness");
    assert!(
        rustc_lib.status.success(),
        "RH850 INTC module failed #![no_std]/missing_docs check:\n{}",
        String::from_utf8_lossy(&rustc_lib.stderr)
    );

    if clippy_driver_available() {
        let clippy_lib = Command::new("clippy-driver")
            .args([
                "--edition=2024",
                "--crate-name=rh850_intc_check",
                "--crate-type=lib",
                "--check-cfg",
                "cfg(test)",
                "--check-cfg",
                "cfg(target_arch, values(\"rh850\"))",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&lib_rlib)
            .arg(&lib_src)
            .output()
            .expect("run clippy-driver on RH850 INTC harness");
        assert!(
            clippy_lib.status.success(),
            "RH850 INTC module failed clippy check:\n{}",
            String::from_utf8_lossy(&clippy_lib.stderr)
        );
    }

    // 2. Runtime harness testing INTC1/INTC2 address routing, EIC/EIBD encoding,
    //    volatile MMIO + syncm/syncp barriers, table-reference software request ->
    //    .eiint_table dispatch -> clear -> return, and `rh850_eiint_vector!` macro expansion.
    let intc_capture = intc_src.replace("core::arch::global_asm!", "capture_global_asm!");
    let bin_src = tmp.path().join("rh850_intc_runtime.rs");
    let bin_exe = tmp.path().join("rh850_intc_runtime");
    let runtime_harness = format!(
        r#"
use std::sync::atomic::{{AtomicUsize, Ordering}};

static SYNCM_COUNT: AtomicUsize = AtomicUsize::new(0);
static SYNCP_COUNT: AtomicUsize = AtomicUsize::new(0);

macro_rules! capture_global_asm {{
    ($asm:expr , handler = sym $h:path $(,)?) => {{
        const _: &str = $asm;
    }};
}}

pub mod sr {{
    pub mod id {{
        pub const PEID: u16 = 0x0200;
    }}
}}

pub unsafe fn read_sr<const REG: u16>() -> u32 {{
    0
}}

pub fn syncm() {{
    SYNCM_COUNT.fetch_add(1, Ordering::SeqCst);
}}

pub fn syncp() {{
    SYNCP_COUNT.fetch_add(1, Ordering::SeqCst);
}}

pub unsafe fn snooze() {{}}

pub unsafe fn disable_and_save() -> u32 {{
    0
}}

pub unsafe fn restore(_prev: u32) {{}}

pub mod smp {{
{smp_src}
}}

pub mod intc {{
{intc_capture}
}}

static EIINT_HITS: AtomicUsize = AtomicUsize::new(0);
static mut MOCK_EIC: u16 = 0x0080; // masked after reset

extern "C" fn ch32_eiint_handler() {{
    EIINT_HITS.fetch_add(1, Ordering::SeqCst);
    let eic_addr = core::ptr::addr_of_mut!(MOCK_EIC) as usize;
    unsafe {{ intc::clear_pending_at(eic_addr) }};
}}

rh850_eiint_vector!(32 => ch32_eiint_handler);

fn main() {{
    // Address routing for INTC1 (0..=31) and INTC2 (32..=1023)
    assert!(intc::is_intc1_channel(0));
    assert!(intc::is_intc1_channel(31));
    assert!(!intc::is_intc1_channel(32));
    assert!(intc::is_intc2_channel(32));
    assert!(intc::is_intc2_channel(1023));

    assert_eq!(intc::eic_addr(0), 0xFFFC_0000);
    assert_eq!(intc::eic_addr(31), 0xFFFC_003E);
    assert_eq!(intc::eic_addr(32), 0xFFF8_0040);
    assert_eq!(intc::eic_addr(1023), 0xFFF8_07FE);
    assert_eq!(intc::intc1_pe_eic_addr(smp::PeId::Pe1, 5), 0xFFFC_800A);
    assert_eq!(intc::eibd_addr(0), 0xFFFC_0100);
    assert_eq!(intc::eibd_addr(32), 0xFFF8_2080);

    // Bitfield encode/decode
    let eic = intc::encode_eic(3, intc::VectorMode::TableReference, false);
    assert_eq!(intc::decode_priority(eic), 3);
    assert_eq!(intc::decode_vector_mode(eic), intc::VectorMode::TableReference);
    assert!(!intc::is_masked_raw(eic));
    assert!(!intc::is_pending_raw(eic));

    let eibd_host = intc::encode_eibd(smp::PeId::Pe1);
    assert_eq!(intc::decode_eibd_pe(eibd_host), Some(smp::PeId::Pe1));
    assert_eq!(eibd_host & intc::EIBD_GM_MASK, 0);
    let eibd_guest = intc::encode_eibd_guest(smp::PeId::Pe2, 4);
    assert_eq!(intc::decode_eibd_pe(eibd_guest), Some(smp::PeId::Pe2));
    assert_ne!(eibd_guest & intc::EIBD_GM_MASK, 0);
    assert_eq!((eibd_guest & intc::EIBD_GPID_MASK) >> intc::EIBD_GPID_SHIFT, 4);

    // Volatile MMIO + syncm/syncp + table-reference dispatch simulation
    let eic_addr = core::ptr::addr_of_mut!(MOCK_EIC) as usize;
    let mut mock_eibd = 0u32;
    let eibd_addr = &mut mock_eibd as *mut u32 as usize;

    // Mock 512-byte aligned .eiint_table[32] -> ch32_eiint_handler
    let mut eiint_table: [Option<extern "C" fn()>; 64] = [None; 64];
    eiint_table[32] = Some(ch32_eiint_handler);

    SYNCM_COUNT.store(0, Ordering::SeqCst);
    SYNCP_COUNT.store(0, Ordering::SeqCst);
    unsafe {{
        intc::disable_at(eic_addr);
        assert!(intc::is_masked_at(eic_addr));
        intc::bind_pe_at(eibd_addr, smp::PeId::Pe1);
        assert_eq!(intc::decode_eibd_pe(intc::read_eibd_at(eibd_addr)), Some(smp::PeId::Pe1));
        intc::configure_at(eic_addr, 4, intc::VectorMode::TableReference, false);
        assert!(!intc::is_masked_at(eic_addr));
        assert_eq!(intc::decode_vector_mode(core::ptr::read_volatile(eic_addr as *const u16)), intc::VectorMode::TableReference);
        intc::set_pending_at(eic_addr);
        assert!(intc::is_pending_at(eic_addr));

        // Hardware table-reference dispatch when EITB=1, EIMK=0, EIRF=1
        let raw = core::ptr::read_volatile(eic_addr as *const u16);
        assert_eq!(intc::decode_vector_mode(raw), intc::VectorMode::TableReference);
        assert!(!intc::is_masked_raw(raw));
        assert!(intc::is_pending_raw(raw));
        (eiint_table[32].expect("channel 32 registered"))();
        assert!(!intc::is_pending_at(eic_addr));
    }}
    assert_eq!(EIINT_HITS.load(Ordering::SeqCst), 1);
    assert_eq!(SYNCM_COUNT.load(Ordering::SeqCst), 5);
    assert_eq!(SYNCP_COUNT.load(Ordering::SeqCst), 5);

    // Byte-safe EICn control updates must preserve EIRF (bit 12) and EICT (bit 15) in the high byte.
    let mut mock_eic_preserved: u16 = intc::EIC_EICT_MASK | intc::EIC_EIRF_MASK | intc::EIC_EIMK_MASK | 0x0007;
    let preserved_addr = &mut mock_eic_preserved as *mut u16 as usize;
    unsafe {{
        intc::enable_at(preserved_addr);
        assert!(!intc::is_masked_at(preserved_addr));
        assert!(intc::is_pending_at(preserved_addr));
        assert_ne!(core::ptr::read_volatile(preserved_addr as *const u16) & intc::EIC_EICT_MASK, 0);

        intc::disable_at(preserved_addr);
        assert!(intc::is_masked_at(preserved_addr));
        assert!(intc::is_pending_at(preserved_addr));

        intc::set_priority_at(preserved_addr, 3);
        assert_eq!(intc::decode_priority(core::ptr::read_volatile(preserved_addr as *const u16)), 3);
        assert!(intc::is_pending_at(preserved_addr));

        intc::set_vector_mode_at(preserved_addr, intc::VectorMode::TableReference);
        assert_eq!(
            intc::decode_vector_mode(core::ptr::read_volatile(preserved_addr as *const u16)),
            intc::VectorMode::TableReference
        );
        assert!(intc::is_pending_at(preserved_addr));

        intc::set_vector_mode_at(preserved_addr, intc::VectorMode::Direct);
        assert_eq!(
            intc::decode_vector_mode(core::ptr::read_volatile(preserved_addr as *const u16)),
            intc::VectorMode::Direct
        );
        assert!(intc::is_pending_at(preserved_addr));
    }}

    // Typed EicReg handle constructors and methods
    assert_eq!(intc::EicReg::from_channel(0).addr(), intc::eic_addr(0));
    assert_eq!(intc::EicReg::from_channel(32).addr(), intc::eic_addr(32));
    assert_eq!(
        intc::EicReg::for_pe_channel(smp::PeId::Pe1, 5).addr(),
        intc::intc1_pe_eic_addr(smp::PeId::Pe1, 5)
    );
    assert!(std::panic::catch_unwind(|| intc::EicReg::new(0xFFFC_0001)).is_err());

    let mut mock_handle_eic: u16 = intc::EIC_EICT_MASK | intc::EIC_EIRF_MASK;
    let eic_handle = intc::EicReg::new(&mut mock_handle_eic as *mut u16 as usize);
    unsafe {{
        eic_handle.init(6, intc::VectorMode::TableReference);
        assert!(!eic_handle.is_enabled());
        assert!(!eic_handle.is_pending());
        let raw = core::ptr::read_volatile(eic_handle.as_ptr());
        assert_eq!(intc::decode_priority(raw), 6);
        assert_eq!(intc::decode_vector_mode(raw), intc::VectorMode::TableReference);
        assert_ne!(raw & intc::EIC_EICT_MASK, 0);

        eic_handle.set_request();
        assert!(eic_handle.is_pending());

        eic_handle.enable();
        assert!(eic_handle.is_enabled());
        assert!(eic_handle.is_pending());

        eic_handle.set_priority(2);
        assert_eq!(intc::decode_priority(core::ptr::read_volatile(eic_handle.as_ptr())), 2);
        assert!(eic_handle.is_pending());

        eic_handle.set_vector_mode(intc::VectorMode::Direct);
        assert_eq!(
            intc::decode_vector_mode(core::ptr::read_volatile(eic_handle.as_ptr())),
            intc::VectorMode::Direct
        );
        assert!(eic_handle.is_pending());

        eic_handle.disable();
        assert!(!eic_handle.is_enabled());
        assert!(eic_handle.is_pending());

        eic_handle.clear_request();
        assert!(!eic_handle.is_pending());
    }}
}}
"#
    );
    fs::write(&bin_src, runtime_harness).expect("write rh850_intc_runtime.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            "cfg(target_arch, values(\"rh850\"))",
            "-o",
        ])
        .arg(&bin_exe)
        .arg(&bin_src)
        .output()
        .expect("compile rh850_intc_runtime.rs");
    assert!(
        compile.status.success(),
        "RH850 INTC runtime test failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_exe)
        .output()
        .expect("execute rh850_intc_runtime");
    assert!(
        run.status.success(),
        "RH850 INTC runtime test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    // 3. Verify asynchronously latched EIRF (set in the high byte between read and write)
    //    is never clobbered by enable_at, disable_at, set_priority_at, or set_vector_mode_at.
    let intc_mock = intc_capture.replace(
        "use core::ptr::{read_volatile, write_volatile};",
        "use crate::mock_eic_mmio::{read_volatile, write_volatile};",
    );
    let async_src = tmp.path().join("rh850_intc_async_eirf.rs");
    let async_exe = tmp.path().join("rh850_intc_async_eirf");
    let async_harness = format!(
        r#"
use std::cell::RefCell;

macro_rules! capture_global_asm {{
    ($asm:expr , handler = sym $h:path $(,)?) => {{
        const _: &str = $asm;
    }};
}}

pub mod sr {{
    pub mod id {{
        pub const PEID: u16 = 0x0200;
    }}
}}

pub unsafe fn read_sr<const REG: u16>() -> u32 {{ 0 }}
pub fn syncm() {{}}
pub fn syncp() {{}}
pub unsafe fn disable_and_save() -> u32 {{ 0 }}
pub unsafe fn restore(_prev: u32) {{}}
pub unsafe fn snooze() {{}}

mod mock_eic_mmio {{
    use super::*;

    pub struct MockEic {{
        pub bytes: [u8; 2],
        pub latch_eirf_on_read: bool,
        pub hi_byte_writes: usize,
        pub u16_writes: usize,
    }}

    thread_local! {{
        pub static STATE: RefCell<MockEic> = const {{
            RefCell::new(MockEic {{
                bytes: [0, 0],
                latch_eirf_on_read: false,
                hi_byte_writes: 0,
                u16_writes: 0,
            }})
        }};
    }}

    pub const BASE_ADDR: usize = 0x1000;

    pub fn reset(initial: u16, latch_eirf_on_read: bool) {{
        STATE.with(|s| {{
            let mut st = s.borrow_mut();
            st.bytes = initial.to_le_bytes();
            st.latch_eirf_on_read = latch_eirf_on_read;
            st.hi_byte_writes = 0;
            st.u16_writes = 0;
        }});
    }}

    pub fn current_u16() -> u16 {{
        STATE.with(|s| u16::from_le_bytes(s.borrow().bytes))
    }}

    pub fn hi_byte_writes() -> usize {{
        STATE.with(|s| s.borrow().hi_byte_writes)
    }}

    pub fn u16_writes() -> usize {{
        STATE.with(|s| s.borrow().u16_writes)
    }}

    pub trait MmioVal: Copy {{
        fn read_from(addr: usize) -> Self;
        fn write_to(addr: usize, val: Self);
    }}

    impl MmioVal for u8 {{
        fn read_from(addr: usize) -> Self {{
            STATE.with(|s| {{
                let mut st = s.borrow_mut();
                let off = addr - BASE_ADDR;
                let val = st.bytes[off];
                if st.latch_eirf_on_read {{
                    // Simulate hardware asynchronously setting EIRF (bit 12 = hi byte bit 4)
                    // right after the CPU reads the register and before it writes back.
                    st.bytes[1] |= 1 << 4;
                }}
                val
            }})
        }}

        fn write_to(addr: usize, val: Self) {{
            STATE.with(|s| {{
                let mut st = s.borrow_mut();
                let off = addr - BASE_ADDR;
                if off == 1 {{
                    st.hi_byte_writes += 1;
                }}
                st.bytes[off] = val;
            }})
        }}
    }}

    impl MmioVal for u16 {{
        fn read_from(addr: usize) -> Self {{
            assert_eq!(addr, BASE_ADDR);
            STATE.with(|s| {{
                let mut st = s.borrow_mut();
                let val = u16::from_le_bytes(st.bytes);
                if st.latch_eirf_on_read {{
                    st.bytes[1] |= 1 << 4;
                }}
                val
            }})
        }}

        fn write_to(addr: usize, val: Self) {{
            assert_eq!(addr, BASE_ADDR);
            STATE.with(|s| {{
                let mut st = s.borrow_mut();
                st.u16_writes += 1;
                st.bytes = val.to_le_bytes();
            }})
        }}
    }}

    impl MmioVal for u32 {{
        fn read_from(_addr: usize) -> Self {{ 0 }}
        fn write_to(_addr: usize, _val: Self) {{}}
    }}

    pub unsafe fn read_volatile<T: MmioVal>(ptr: *const T) -> T {{
        T::read_from(ptr as usize)
    }}

    pub unsafe fn write_volatile<T: MmioVal>(ptr: *mut T, val: T) {{
        T::write_to(ptr as usize, val);
    }}
}}

pub mod smp {{
{smp_src}
}}

pub mod intc {{
{intc_mock}
}}

fn main() {{
    let addr = mock_eic_mmio::BASE_ADDR;

    // 1. enable_at must preserve asynchronously latched EIRF and never write the high byte.
    mock_eic_mmio::reset(intc::EIC_EIMK_MASK | 0x0005, true);
    unsafe {{ intc::enable_at(addr) }};
    let v = mock_eic_mmio::current_u16();
    assert!(!intc::is_masked_raw(v));
    assert!(intc::is_pending_raw(v), "enable_at clobbered asynchronously set EIRF");
    assert_eq!(mock_eic_mmio::hi_byte_writes(), 0);
    assert_eq!(mock_eic_mmio::u16_writes(), 0);

    // 2. disable_at must preserve asynchronously latched EIRF and never write the high byte.
    mock_eic_mmio::reset(0x0005, true);
    unsafe {{ intc::disable_at(addr) }};
    let v = mock_eic_mmio::current_u16();
    assert!(intc::is_masked_raw(v));
    assert!(intc::is_pending_raw(v), "disable_at clobbered asynchronously set EIRF");
    assert_eq!(mock_eic_mmio::hi_byte_writes(), 0);
    assert_eq!(mock_eic_mmio::u16_writes(), 0);

    // 3. set_priority_at must preserve asynchronously latched EIRF and never write the high byte.
    mock_eic_mmio::reset(0x0005, true);
    unsafe {{ intc::set_priority_at(addr, 9) }};
    let v = mock_eic_mmio::current_u16();
    assert_eq!(intc::decode_priority(v), 9);
    assert!(intc::is_pending_raw(v), "set_priority_at clobbered asynchronously set EIRF");
    assert_eq!(mock_eic_mmio::hi_byte_writes(), 0);
    assert_eq!(mock_eic_mmio::u16_writes(), 0);

    // 4. set_vector_mode_at must preserve asynchronously latched EIRF and never write the high byte.
    mock_eic_mmio::reset(0x0005, true);
    unsafe {{ intc::set_vector_mode_at(addr, intc::VectorMode::TableReference) }};
    let v = mock_eic_mmio::current_u16();
    assert_eq!(intc::decode_vector_mode(v), intc::VectorMode::TableReference);
    assert!(intc::is_pending_raw(v), "set_vector_mode_at clobbered asynchronously set EIRF");
    assert_eq!(mock_eic_mmio::hi_byte_writes(), 0);
    assert_eq!(mock_eic_mmio::u16_writes(), 0);
}}
"#
    );
    fs::write(&async_src, async_harness).expect("write rh850_intc_async_eirf.rs");

    let async_compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--check-cfg",
            "cfg(target_arch, values(\"rh850\"))",
            "--check-cfg",
            "cfg(test)",
            "-o",
        ])
        .arg(&async_exe)
        .arg(&async_src)
        .output()
        .expect("compile rh850_intc_async_eirf.rs");
    assert!(
        async_compile.status.success(),
        "RH850 async EIRF test failed to compile:\n{}",
        String::from_utf8_lossy(&async_compile.stderr)
    );

    let async_run = Command::new(&async_exe)
        .output()
        .expect("execute rh850_intc_async_eirf");
    assert!(
        async_run.status.success(),
        "RH850 async EIRF test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&async_run.stdout),
        String::from_utf8_lossy(&async_run.stderr)
    );
}
