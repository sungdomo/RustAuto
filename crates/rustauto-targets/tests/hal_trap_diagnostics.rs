mod common;

use common::repo_root;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

fn has_clippy_driver() -> bool {
    Command::new("clippy-driver")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn tricore_fault_csfrs_defined_in_lib_rs() {
    let src = fs::read_to_string(repo_root().join("crates/rustauto-tricore/src/lib.rs"))
        .expect("read rustauto-tricore/src/lib.rs");

    for (name, addr) in [
        ("DSTR", "0x9010"),
        ("DATR", "0x9018"),
        ("DEADD", "0x901C"),
        ("PSTR", "0x9200"),
        ("PIEAR", "0x9210"),
    ] {
        let needle = format!("pub const {name}: u16 = {addr};");
        assert!(
            src.contains(&needle),
            "crates/rustauto-tricore/src/lib.rs missing CSFR constant `{needle}`"
        );
    }

    assert!(
        src.contains("pub mod trap;"),
        "crates/rustauto-tricore/src/lib.rs must export `pub mod trap;`"
    );
    assert!(
        src.contains("pub use trap::{TrapClass, TrapInfo};"),
        "crates/rustauto-tricore/src/lib.rs must re-export TrapClass and TrapInfo"
    );
}

#[test]
fn tricore_trap_module_compiles_with_deny_docs_clippy_and_passes_runtime_and_macro_tests() {
    let root = repo_root();
    let trap_src = fs::read_to_string(root.join("crates/rustauto-tricore/src/trap.rs"))
        .expect("read rustauto-tricore/src/trap.rs");

    let tmp = PrivateTempDir::new("rustauto_tricore_trap").expect("create temp dir");

    // 1. Compile trap.rs directly under #![no_std], #![deny(missing_docs)],
    //    #![deny(clippy::missing_safety_doc)], and clippy-driver -D warnings.
    {
        fs::write(tmp.path().join("trap.rs"), &trap_src).expect("write trap.rs");
        let lib_rs = tmp.path().join("lib.rs");
        fs::write(
            &lib_rs,
            r#"#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Host compile harness for TriCore trap diagnostics module.

/// Mock CSFR constants matching crates/rustauto-tricore/src/lib.rs.
pub mod csfr {
    /// PCXI.
    pub const PCXI: u16 = 0xFE00;
    /// PSW.
    pub const PSW: u16 = 0xFE04;
    /// CORE_ID.
    pub const CORE_ID: u16 = 0xFE1C;
    /// DSTR.
    pub const DSTR: u16 = 0x9010;
    /// DATR.
    pub const DATR: u16 = 0x9018;
    /// DEADD.
    pub const DEADD: u16 = 0x901C;
    /// PSTR.
    pub const PSTR: u16 = 0x9200;
    /// PIEAR.
    pub const PIEAR: u16 = 0x9210;
}

/// Mock CSFR reader.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn mfcr<const ADDR: u16>() -> u32 {
    ADDR as u32
}

pub mod trap;
pub use trap::{TrapClass, TrapInfo};
"#,
        )
        .expect("write lib.rs");

        let rlib = tmp.path().join("libtc_trap.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=tc_trap",
                "--crate-type=lib",
                "--check-cfg",
                "cfg(target_arch, values(\"tricore\"))",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("compile tc_trap");
        assert!(
            out.status.success(),
            "TriCore trap.rs failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy_driver() {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=tc_trap",
                    "--crate-type=lib",
                    "--check-cfg",
                    "cfg(target_arch, values(\"tricore\"))",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy on tc_trap");
            assert!(
                clippy.status.success(),
                "TriCore trap.rs failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }
    }

    // 2. Host runtime test verifying TrapInfo layout/offsets, capture_trap_info,
    //    and tricore_trap! macro expansion for all 8 standard + 8 HV classes,
    //    including the Class 3 FCX/LCX depletion guard.
    let trap_capture = trap_src.replace("core::arch::global_asm!", "capture_global_asm!");
    let bin_src = tmp.path().join("tc_trap_runtime.rs");
    let bin_exe = tmp.path().join("tc_trap_runtime");

    let harness = format!(
        r#"
use std::sync::atomic::{{AtomicU32, Ordering}};

macro_rules! capture_global_asm {{
    ($asm:expr , handler = sym $h:path $(,)?) => {{
        const _: &str = $asm;
    }};
}}

pub mod csfr {{
    pub const PCXI: u16 = 0xFE00;
    pub const PSW: u16 = 0xFE04;
    pub const CORE_ID: u16 = 0xFE1C;
    pub const DSTR: u16 = 0x9010;
    pub const DATR: u16 = 0x9018;
    pub const DEADD: u16 = 0x901C;
    pub const PSTR: u16 = 0x9200;
    pub const PIEAR: u16 = 0x9210;
}}

static MOCK_PCXI: AtomicU32 = AtomicU32::new(0x0047_0001);
static MOCK_PSW: AtomicU32 = AtomicU32::new(0x0000_0B80);
static MOCK_DSTR: AtomicU32 = AtomicU32::new(0x0000_0008);
static MOCK_DEADD: AtomicU32 = AtomicU32::new(0xF003_C000);
static MOCK_DATR: AtomicU32 = AtomicU32::new(0x0000_0010);
static MOCK_PSTR: AtomicU32 = AtomicU32::new(0x0000_0002);
static MOCK_PIEAR: AtomicU32 = AtomicU32::new(0x8000_1200);
static MOCK_CORE_ID: AtomicU32 = AtomicU32::new(0x0000_0003);

pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    match ADDR {{
        csfr::PCXI => MOCK_PCXI.load(Ordering::SeqCst),
        csfr::PSW => MOCK_PSW.load(Ordering::SeqCst),
        csfr::DSTR => MOCK_DSTR.load(Ordering::SeqCst),
        csfr::DEADD => MOCK_DEADD.load(Ordering::SeqCst),
        csfr::DATR => MOCK_DATR.load(Ordering::SeqCst),
        csfr::PSTR => MOCK_PSTR.load(Ordering::SeqCst),
        csfr::PIEAR => MOCK_PIEAR.load(Ordering::SeqCst),
        csfr::CORE_ID => MOCK_CORE_ID.load(Ordering::SeqCst),
        _ => panic!("unexpected CSFR 0x{{ADDR:04X}}"),
    }}
}}

pub mod trap {{
{trap_capture}
}}

extern "C" fn safe_trap_handler(_info: &trap::TrapInfo) {{}}
unsafe extern "C" fn unsafe_trap_handler(_info: &trap::TrapInfo) {{}}

// Verify all 8 standard classes + all 8 TC1.8 hypervisor classes expand and type-check.
tricore_trap!(Mmu, safe_trap_handler);
tricore_trap!(InternalProtection, safe_trap_handler);
tricore_trap!(InstructionErrors, safe_trap_handler);
tricore_trap!(ContextManagement, unsafe_trap_handler);
tricore_trap!(SystemBusAndPeripheralErrors, safe_trap_handler);
tricore_trap!(Assertion, safe_trap_handler);
tricore_trap!(SystemCall, safe_trap_handler);
tricore_trap!(NonMaskableInterrupt, safe_trap_handler);

tricore_trap!(hv, HvCall, safe_trap_handler);
tricore_trap!(hv, InternalProtection, safe_trap_handler);
tricore_trap!(hv, InstructionErrors, safe_trap_handler);
tricore_trap!(hv, ContextManagement, unsafe_trap_handler);
tricore_trap!(hv, SystemBusAndPeripheralErrors, safe_trap_handler);
tricore_trap!(hv, Assertion, safe_trap_handler);
tricore_trap!(hv, SystemCall, safe_trap_handler);
tricore_trap!(hv, NonMaskableInterrupt, safe_trap_handler);

fn main() {{
    // Layout and exact #[repr(C)] field offsets matching bsp/common/tricore_traptab.inc.
    assert_eq!(core::mem::size_of::<trap::TrapInfo>(), 44);
    assert_eq!(core::mem::align_of::<trap::TrapInfo>(), 4);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, trap_class), 0);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, tin), 4);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, return_addr), 8);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, pcxi), 12);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, psw), 16);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, dstr), 20);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, deadd), 24);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, datr), 28);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, pstr), 32);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, piear), 36);
    assert_eq!(core::mem::offset_of!(trap::TrapInfo, core_id), 40);

    // TrapClass round-trip & symbol names.
    for raw in 0u32..=7 {{
        let cls = trap::TrapClass::from_raw(raw).expect("valid class");
        assert_eq!(cls.as_u32(), raw);
        assert!(cls.symbol_name().starts_with("_trap_class"));
        assert!(cls.hv_symbol_name().starts_with("_hv_trap_class"));
    }}
    assert_eq!(trap::TrapClass::from_raw(8), None);

    // capture_trap_info populates all fields from CSFRs.
    let info = unsafe {{
        trap::capture_trap_info(trap::TrapClass::SystemBusAndPeripheralErrors, 2, 0x8000_1234)
    }};
    assert_eq!(info.class(), Some(trap::TrapClass::SystemBusAndPeripheralErrors));
    assert_eq!(info.trap_class, 4);
    assert_eq!(info.tin, 2);
    assert_eq!(info.return_addr, 0x8000_1234);
    assert_eq!(info.pcxi, 0x0047_0001);
    assert_eq!(info.psw, 0x0000_0B80);
    assert_eq!(info.dstr, 0x0000_0008);
    assert_eq!(info.deadd, 0xF003_C000);
    assert_eq!(info.datr, 0x0000_0010);
    assert_eq!(info.pstr, 0x0000_0002);
    assert_eq!(info.piear, 0x8000_1200);
    assert_eq!(info.core_id, 3);
    assert_eq!(info.cpu_id(), 3);

    // Global _rustauto_last_trap static round-trip.
    unsafe {{
        core::ptr::write_volatile(&raw mut trap::_rustauto_last_trap, info);
    }}
    assert_eq!(trap::last_trap(), info);
}}
"#
    );
    fs::write(&bin_src, harness).expect("write tc_trap_runtime.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--check-cfg",
            "cfg(target_arch, values(\"tricore\"))",
            "-o",
        ])
        .arg(&bin_exe)
        .arg(&bin_src)
        .output()
        .expect("compile tc_trap_runtime");
    assert!(
        compile.status.success(),
        "TriCore trap runtime test failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_exe)
        .output()
        .expect("run tc_trap_runtime");
    assert!(
        run.status.success(),
        "TriCore trap runtime test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    // 3. Verify Class 3 macro checks FCX/LCX BEFORE any svlcx/call to prevent double-trap.
    let class3_macro_start = trap_src
        .find("macro_rules! __tricore_trap_emit_class3")
        .expect("missing __tricore_trap_emit_class3");
    let class3_macro_end = trap_src[class3_macro_start..]
        .find("/// Bind a typed Rust trap handler")
        .map(|off| class3_macro_start + off)
        .expect("missing end of __tricore_trap_emit_class3");
    let class3_body = &trap_src[class3_macro_start..class3_macro_end];

    let fcx_pos = class3_body
        .find("mfcr d12, 0xFE38")
        .expect("Class 3 macro must read FCX (0xFE38)");
    let lcx_pos = class3_body
        .find("mfcr d13, 0xFE3C")
        .expect("Class 3 macro must read LCX (0xFE3C)");
    let svlcx_pos = class3_body
        .find("svlcx")
        .expect("Class 3 macro should call svlcx only after FCX/LCX check");
    let call_pos = class3_body
        .find("call {handler}")
        .expect("Class 3 macro should invoke handler only after FCX/LCX check");
    assert!(
        fcx_pos < svlcx_pos && lcx_pos < svlcx_pos && svlcx_pos < call_pos,
        "Class 3 trap trampoline must check FCX and LCX before svlcx and call"
    );
}

#[test]
fn rh850_exception_module_compiles_with_deny_docs_clippy_and_passes_runtime_and_macro_tests() {
    let root = repo_root();
    let exc_src = fs::read_to_string(root.join("crates/rustauto-rh850/src/exception.rs"))
        .expect("read rustauto-rh850/src/exception.rs");
    let lib_src = fs::read_to_string(root.join("crates/rustauto-rh850/src/lib.rs"))
        .expect("read rustauto-rh850/src/lib.rs");

    assert!(
        lib_src.contains("pub mod exception;"),
        "crates/rustauto-rh850/src/lib.rs must export `pub mod exception;`"
    );
    assert!(
        lib_src.contains("pub use exception::{ExceptionInfo, ExceptionVector};"),
        "crates/rustauto-rh850/src/lib.rs must re-export ExceptionInfo and ExceptionVector"
    );

    let tmp = PrivateTempDir::new("rustauto_rh850_exc").expect("create temp dir");

    // 1. Compile exception.rs under #![no_std], #![deny(missing_docs)],
    //    #![deny(clippy::missing_safety_doc)], and clippy-driver -D warnings.
    {
        fs::write(tmp.path().join("exception.rs"), &exc_src).expect("write exception.rs");
        let lib_rs = tmp.path().join("lib.rs");
        fs::write(
            &lib_rs,
            r#"#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Host compile harness for RH850 exception diagnostics module.

/// Mock SR descriptor table matching crates/rustauto-rh850/src/lib.rs.
pub mod sr {
    /// Packed descriptors.
    pub mod id {
        /// EIPC (`SR0, 0`).
        pub const EIPC: u16 = 0x0000;
        /// FEPC (`SR2, 0`).
        pub const FEPC: u16 = 0x0002;
        /// PSW (`SR5, 0`).
        pub const PSW: u16 = 0x0005;
        /// EIIC (`SR13, 0`).
        pub const EIIC: u16 = 0x000D;
        /// FEIC (`SR14, 0`).
        pub const FEIC: u16 = 0x000E;
        /// PEID (`SR0, 2`).
        pub const PEID: u16 = 0x0200;
        /// MEA (`SR6, 2`).
        pub const MEA: u16 = 0x0206;
        /// MEI (`SR8, 2`).
        pub const MEI: u16 = 0x0208;
    }
}

/// Mock SR reader.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn read_sr<const REG: u16>() -> u32 {
    REG as u32
}

pub mod exception;
pub use exception::{ExceptionInfo, ExceptionVector};
"#,
        )
        .expect("write lib.rs");

        let rlib = tmp.path().join("librh_exc.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=rh_exc",
                "--crate-type=lib",
                "--check-cfg",
                "cfg(target_arch, values(\"rh850\"))",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("compile rh_exc");
        assert!(
            out.status.success(),
            "RH850 exception.rs failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy_driver() {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=rh_exc",
                    "--crate-type=lib",
                    "--check-cfg",
                    "cfg(target_arch, values(\"rh850\"))",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy on rh_exc");
            assert!(
                clippy.status.success(),
                "RH850 exception.rs failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }
    }

    // 2. Host runtime test verifying ExceptionInfo layout/offsets, capture_exception_info,
    //    and rh850_exception! expansion across all 31 weak vector symbols.
    let exc_capture = exc_src.replace("core::arch::global_asm!", "capture_global_asm!");
    let bin_src = tmp.path().join("rh_exc_runtime.rs");
    let bin_exe = tmp.path().join("rh_exc_runtime");

    let harness = format!(
        r#"
use std::sync::atomic::{{AtomicU32, Ordering}};

macro_rules! capture_global_asm {{
    ($asm:expr , handler = sym $h:path $(,)?) => {{
        const _: &str = $asm;
    }};
}}

pub mod sr {{
    pub mod id {{
        pub const EIPC: u16 = 0x0000;
        pub const FEPC: u16 = 0x0002;
        pub const PSW: u16 = 0x0005;
        pub const EIIC: u16 = 0x000D;
        pub const FEIC: u16 = 0x000E;
        pub const PEID: u16 = 0x0200;
        pub const MEA: u16 = 0x0206;
        pub const MEI: u16 = 0x0208;
    }}
}}

static MOCK_FEIC: AtomicU32 = AtomicU32::new(0x0091);
static MOCK_EIIC: AtomicU32 = AtomicU32::new(0x0041);
static MOCK_FEPC: AtomicU32 = AtomicU32::new(0x0000_4100);
static MOCK_EIPC: AtomicU32 = AtomicU32::new(0x0000_8200);
static MOCK_PSW: AtomicU32 = AtomicU32::new(0x0000_80A0);
static MOCK_MEA: AtomicU32 = AtomicU32::new(0xFE00_1234);
static MOCK_MEI: AtomicU32 = AtomicU32::new(0x0000_0005);
static MOCK_PEID: AtomicU32 = AtomicU32::new(0x0000_0002);

pub unsafe fn read_sr<const REG: u16>() -> u32 {{
    match REG {{
        sr::id::FEIC => MOCK_FEIC.load(Ordering::SeqCst),
        sr::id::EIIC => MOCK_EIIC.load(Ordering::SeqCst),
        sr::id::FEPC => MOCK_FEPC.load(Ordering::SeqCst),
        sr::id::EIPC => MOCK_EIPC.load(Ordering::SeqCst),
        sr::id::PSW => MOCK_PSW.load(Ordering::SeqCst),
        sr::id::MEA => MOCK_MEA.load(Ordering::SeqCst),
        sr::id::MEI => MOCK_MEI.load(Ordering::SeqCst),
        sr::id::PEID => MOCK_PEID.load(Ordering::SeqCst),
        _ => panic!("unexpected SR 0x{{REG:04X}}"),
    }}
}}

pub mod exception {{
{exc_capture}
}}

extern "C" fn safe_exc_handler(_info: &exception::ExceptionInfo) {{}}
unsafe extern "C" fn unsafe_exc_handler(_info: &exception::ExceptionInfo) {{}}

// Verify all 31 weak vector symbols expand and type-check.
rh850_exception!(Syserr, safe_exc_handler);
rh850_exception!(Hvtrap, safe_exc_handler);
rh850_exception!(Fetrap, safe_exc_handler);
rh850_exception!(Trap0, safe_exc_handler);
rh850_exception!(Trap1, safe_exc_handler);
rh850_exception!(Rie, safe_exc_handler);
rh850_exception!(Fpe, safe_exc_handler);
rh850_exception!(Ucpop, safe_exc_handler);
rh850_exception!(Mip, unsafe_exc_handler);
rh850_exception!(Pie, safe_exc_handler);
rh850_exception!(Rfu0b0, safe_exc_handler);
rh850_exception!(Mae, safe_exc_handler);
rh850_exception!(Rfu0d0, safe_exc_handler);
rh850_exception!(Fenmi, safe_exc_handler);
rh850_exception!(Feint, safe_exc_handler);
rh850_exception!(Eiint0, safe_exc_handler);
rh850_exception!(Eiint1, safe_exc_handler);
rh850_exception!(Eiint2, safe_exc_handler);
rh850_exception!(Eiint3, safe_exc_handler);
rh850_exception!(Eiint4, safe_exc_handler);
rh850_exception!(Eiint5, safe_exc_handler);
rh850_exception!(Eiint6, safe_exc_handler);
rh850_exception!(Eiint7, safe_exc_handler);
rh850_exception!(Eiint8, safe_exc_handler);
rh850_exception!(Eiint9, safe_exc_handler);
rh850_exception!(Eiint10, safe_exc_handler);
rh850_exception!(Eiint11, safe_exc_handler);
rh850_exception!(Eiint12, safe_exc_handler);
rh850_exception!(Eiint13, safe_exc_handler);
rh850_exception!(Eiint14, safe_exc_handler);
rh850_exception!(Eiint15, safe_exc_handler);

fn main() {{
    // Layout and exact #[repr(C)] field offsets matching bsp/common/rh850_vectors.inc.
    assert_eq!(core::mem::size_of::<exception::ExceptionInfo>(), 36);
    assert_eq!(core::mem::align_of::<exception::ExceptionInfo>(), 4);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, vector_slot), 0);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, feic), 4);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, eiic), 8);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, fepc), 12);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, eipc), 16);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, psw), 20);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, mea), 24);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, mei), 28);
    assert_eq!(core::mem::offset_of!(exception::ExceptionInfo, peid), 32);

    // ExceptionVector round-trip & FE vs EI classification.
    for slot in 1u32..=31 {{
        let vec = exception::ExceptionVector::from_slot(slot).expect("valid slot");
        assert_eq!(vec.slot_id(), slot);
        assert!(vec.symbol_name().starts_with('_'));
        assert!(vec.symbol_name().ends_with("_handler"));
    }}
    assert_eq!(exception::ExceptionVector::from_slot(0), None);
    assert_eq!(exception::ExceptionVector::from_slot(32), None);
    assert!(exception::ExceptionVector::Syserr.is_fe_level());
    assert!(exception::ExceptionVector::Fetrap.is_fe_level());
    assert!(exception::ExceptionVector::Mip.is_fe_level());
    assert!(exception::ExceptionVector::Fenmi.is_fe_level());
    assert!(exception::ExceptionVector::Feint.is_fe_level());
    assert!(!exception::ExceptionVector::Trap0.is_fe_level());
    assert!(!exception::ExceptionVector::Hvtrap.is_fe_level());
    assert!(!exception::ExceptionVector::Mae.is_fe_level());

    // capture_exception_info populates FE-level and EI-level snapshots accurately.
    let fe = unsafe {{ exception::capture_exception_info(exception::ExceptionVector::Mip.slot_id()) }};
    assert!(fe.is_fe_level());
    assert_eq!(fe.cause_code(), 0x0091);
    assert_eq!(fe.return_pc(), 0x0000_4100);
    assert_eq!(fe.mea, 0xFE00_1234);
    assert_eq!(fe.mei, 0x0000_0005);
    assert_eq!(fe.pe_number(), 2);

    let ei = unsafe {{ exception::capture_exception_info(exception::ExceptionVector::Trap0.slot_id()) }};
    assert!(!ei.is_fe_level());
    assert_eq!(ei.cause_code(), 0x0041);
    assert_eq!(ei.return_pc(), 0x0000_8200);

    // Global _rustauto_last_exception static round-trip.
    unsafe {{
        core::ptr::write_volatile(&raw mut exception::_rustauto_last_exception, fe);
    }}
    assert_eq!(exception::last_exception(), fe);
}}
"#
    );
    fs::write(&bin_src, harness).expect("write rh_exc_runtime.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--check-cfg",
            "cfg(target_arch, values(\"rh850\"))",
            "-o",
        ])
        .arg(&bin_exe)
        .arg(&bin_src)
        .output()
        .expect("compile rh_exc_runtime");
    assert!(
        compile.status.success(),
        "RH850 exception runtime test failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_exe).output().expect("run rh_exc_runtime");
    assert!(
        run.status.success(),
        "RH850 exception runtime test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    // 3. Verify FE-level vectors emit `feret` and EI-level vectors emit `eiret`.
    for (vec_name, expected_ret) in [
        ("Syserr", "feret"),
        ("Fetrap", "feret"),
        ("Mip", "feret"),
        ("Fenmi", "feret"),
        ("Feint", "feret"),
        ("Hvtrap", "eiret"),
        ("Trap0", "eiret"),
        ("Trap1", "eiret"),
        ("Rie", "eiret"),
        ("Fpe", "eiret"),
        ("Ucpop", "eiret"),
        ("Pie", "eiret"),
        ("Mae", "eiret"),
        ("Eiint0", "eiret"),
        ("Eiint15", "eiret"),
    ] {
        let arm = format!("({vec_name}, $handler:path $(,)?) => {{");
        let pos = exc_src
            .find(&arm)
            .unwrap_or_else(|| panic!("missing rh850_exception! arm for {vec_name}"));
        let snippet = &exc_src[pos..pos + 140.min(exc_src.len() - pos)];
        assert!(
            snippet.contains(&format!("\"{expected_ret}\"")),
            "rh850_exception!({vec_name}, ...) must return via `{expected_ret}`, got:\n{snippet}"
        );
    }
}
