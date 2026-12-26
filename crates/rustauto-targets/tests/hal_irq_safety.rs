use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("rustauto_{prefix}_{pid}_{id}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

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

    let tmp = TempDir::new("atomic64_build");
    let out = tmp.path.join("librustauto_atomic64.rlib");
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
    let tmp = TempDir::new("llvm_ir_clobbers");
    let src_path = tmp.path.join("clobber_proof.rs");
    let ll_path = tmp.path.join("clobber_proof.ll");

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
        let tmp = TempDir::new(&format!("cs_check_{arch}"));

        // 1. Verify #![no_std] + #![deny(missing_docs)] + #![deny(clippy::missing_safety_doc)]
        let lib_path = tmp.path.join("lib.rs");
        let rlib_path = tmp.path.join("libcs.rlib");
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
        let not_send_path = tmp.path.join("not_send.rs");
        let not_send_out = tmp.path.join("libnot_send.rlib");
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

    let tmp = TempDir::new("raii_runtime");
    let bin_src = tmp.path.join("raii_test.rs");
    let bin_exe = tmp.path.join("raii_test");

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
    let tmp = TempDir::new("rh850_isr_macros");
    let lib_src = tmp.path.join("isr_macros_lib.rs");
    let lib_rlib = tmp.path.join("libisr_macros.rlib");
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

    let expand_src = tmp.path.join("isr_expand_test.rs");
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
        let save_fpsr = pos(&banked, "stsr 6, r1, 0");
        let jarl_b = pos(&banked, "jarl {{handler}}, r31");
        let restore_fpsr = pos(&banked, "ldsr r1, 6, 0");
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
        assert!(pos(&nested, "stsr 6, r1, 0") < ei_idx);
        assert!(pos(&nested, "ldsr r1, 6, 0") > di_idx);
    }} else {{
        assert!(!nested.contains(&"stsr 6, r1, 0"));
        assert!(!nested.contains(&"ldsr r1, 6, 0"));
    }}

    // 5. rh850_ei_fxu_isr!
    let fxu = capture(isr_fxu);
    let psw_read = pos(&fxu, "stsr 5, r1, 0");
    let cu1_shift = pos(&fxu, "shr 17, r1");
    let cu1_mask = pos(&fxu, "andi 1, r1, r1");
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
        let exe = tmp.path.join(format!("isr_expand_{label}"));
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
