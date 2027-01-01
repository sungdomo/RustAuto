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

fn build_rustauto_profile_rlib(out_dir: &std::path::Path) -> std::path::PathBuf {
    let rlib = out_dir.join("librustauto_profile.rlib");
    let out = Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-name=rustauto_profile",
            "--crate-type=rlib",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            r#"cfg(target_arch, values("tricore", "rh850"))"#,
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&rlib)
        .arg(repo_root().join("crates/rustauto-profile/src/lib.rs"))
        .output()
        .expect("compile rustauto-profile rlib");
    assert!(
        out.status.success(),
        "rustauto-profile rlib build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    rlib
}

fn check_no_std_and_clippy(
    crate_name: &str,
    lib_rs: &std::path::Path,
    rlib: &std::path::Path,
    profile_rlib: Option<&std::path::Path>,
) {
    let mut rustc_cmd = Command::new("rustc");
    rustc_cmd.args([
        "--edition=2024",
        &format!("--crate-name={crate_name}"),
        "--crate-type=lib",
        "--check-cfg",
        "cfg(test)",
        "--check-cfg",
        r#"cfg(feature, values("profile"))"#,
        "-D",
        "warnings",
    ]);
    if let Some(profile_rlib) = profile_rlib {
        rustc_cmd.args(["--cfg", r#"feature="profile""#, "--extern"]);
        rustc_cmd.arg(format!("rustauto_profile={}", profile_rlib.display()));
    }
    let out = rustc_cmd
        .arg("-o")
        .arg(rlib)
        .arg(lib_rs)
        .output()
        .expect("run rustc");
    assert!(
        out.status.success(),
        "{crate_name} failed #![no_std]/missing_docs check:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    if has_clippy_driver() {
        let mut clippy_cmd = Command::new("clippy-driver");
        clippy_cmd.args([
            "--edition=2024",
            &format!("--crate-name={crate_name}"),
            "--crate-type=lib",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            r#"cfg(feature, values("profile"))"#,
            "-D",
            "warnings",
            "--emit=metadata",
        ]);
        if let Some(profile_rlib) = profile_rlib {
            clippy_cmd.args(["--cfg", r#"feature="profile""#, "--extern"]);
            clippy_cmd.arg(format!("rustauto_profile={}", profile_rlib.display()));
        }
        let clippy = clippy_cmd
            .arg("-o")
            .arg(rlib.with_extension("rmeta"))
            .arg(lib_rs)
            .output()
            .expect("run clippy-driver");
        assert!(
            clippy.status.success(),
            "{crate_name} failed clippy-driver -D warnings:\n{}",
            String::from_utf8_lossy(&clippy.stderr)
        );
    }
}

#[test]
fn rh850_pmu_registers_use_selid_14_for_event_counters_and_unsafe_writes() {
    let src = fs::read_to_string(repo_root().join("crates/rustauto-rh850/src/lib.rs"))
        .expect("read rustauto-rh850/src/lib.rs");

    for (name, spec) in [
        ("TSCOUNTL", "(0, 11)"),
        ("TSCOUNTH", "(1, 11)"),
        ("TSCTRL", "(2, 11)"),
        ("PMCTRL0", "(0, 14)"),
        ("PMCTRL1", "(1, 14)"),
        ("PMCTRL2", "(2, 14)"),
        ("PMCTRL3", "(3, 14)"),
        ("PMCOUNT0", "(16, 14)"),
        ("PMCOUNT1", "(17, 14)"),
        ("PMCOUNT2", "(18, 14)"),
        ("PMCOUNT3", "(19, 14)"),
    ] {
        let needle = format!("pub const {name}: (u8, u8) = {spec};");
        assert!(
            src.contains(&needle),
            "crates/rustauto-rh850/src/lib.rs missing `{needle}`"
        );
    }

    let pmu_src = fs::read_to_string(repo_root().join("crates/rustauto-rh850/src/pmu.rs"))
        .expect("read rustauto-rh850/src/pmu.rs");
    for sig in [
        "pub unsafe fn start()",
        "pub unsafe fn stop()",
        "pub unsafe fn reset()",
        "pub unsafe fn reset_and_start()",
        "pub unsafe fn configure_event(",
        "pub unsafe fn enable_event(",
        "pub unsafe fn disable_event(",
        "pub unsafe fn reset_event(",
    ] {
        assert!(
            pmu_src.contains(sig),
            "crates/rustauto-rh850/src/pmu.rs missing `{sig}`"
        );
    }
}

#[test]
fn tricore_and_rh850_pmu_modules_compile_no_std_with_clippy() {
    let root = repo_root();
    let tc_pmu = fs::read_to_string(root.join("crates/rustauto-tricore/src/pmu.rs"))
        .expect("read rustauto-tricore/src/pmu.rs");
    let rh_pmu = fs::read_to_string(root.join("crates/rustauto-rh850/src/pmu.rs"))
        .expect("read rustauto-rh850/src/pmu.rs");

    for sig in [
        "pub unsafe fn start()",
        "pub unsafe fn stop()",
        "pub unsafe fn reset()",
        "pub unsafe fn reset_and_start()",
    ] {
        assert!(
            tc_pmu.contains(sig),
            "crates/rustauto-tricore/src/pmu.rs missing `{sig}`"
        );
    }

    let profile_tmp = PrivateTempDir::new("rustauto_profile_rlib").expect("create temp dir");
    let profile_rlib = build_rustauto_profile_rlib(profile_tmp.path());

    // TriCore PMU
    let tc_tmp = PrivateTempDir::new("rustauto_tricore_pmu").expect("create temp dir");
    fs::write(tc_tmp.path().join("pmu.rs"), &tc_pmu).expect("write tricore pmu.rs");
    let tc_lib = tc_tmp.path().join("lib.rs");
    fs::write(
        &tc_lib,
        r#"#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Host compile harness for TriCore PMU driver.

/// Mock TriCore CSFR addresses.
pub mod csfr {
    /// CORE_ID.
    pub const CORE_ID: u16 = 0xFE1C;
    /// CCTRL.
    pub const CCTRL: u16 = 0xFC00;
    /// CCNT.
    pub const CCNT: u16 = 0xFC04;
    /// ICNT.
    pub const ICNT: u16 = 0xFC08;
}

/// Mock `mfcr`.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn mfcr<const ADDR: u16>() -> u32 {
    ADDR as u32
}

/// Mock `mtcr`.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn mtcr<const ADDR: u16>(_val: u32) {}

/// Mock `isync`.
#[inline(always)]
pub fn isync() {}

pub mod pmu;
"#,
    )
    .expect("write tricore lib.rs");
    check_no_std_and_clippy(
        "tc_pmu",
        &tc_lib,
        &tc_tmp.path().join("libtc_pmu.rlib"),
        None,
    );
    check_no_std_and_clippy(
        "tc_pmu_profile",
        &tc_lib,
        &tc_tmp.path().join("libtc_pmu_profile.rlib"),
        Some(&profile_rlib),
    );

    // RH850 PMU
    let rh_tmp = PrivateTempDir::new("rustauto_rh850_pmu").expect("create temp dir");
    fs::write(rh_tmp.path().join("pmu.rs"), &rh_pmu).expect("write rh850 pmu.rs");
    let rh_lib = rh_tmp.path().join("lib.rs");
    fs::write(
        &rh_lib,
        r#"#![no_std]
#![deny(missing_docs)]
#![deny(clippy::missing_safety_doc)]

//! Host compile harness for RH850 PMU driver.

/// Mock RH850 system register descriptors.
pub mod sr {
    /// Pack `(reg_id, sel_id)` into a `u16`.
    pub const fn pack_sr(spec: (u8, u8)) -> u16 {
        ((spec.1 as u16) << 8) | (spec.0 as u16)
    }

    /// Packed system register IDs.
    pub mod id {
        /// TSCOUNTL (SR0, 11).
        pub const TSCOUNTL: u16 = super::pack_sr((0, 11));
        /// TSCOUNTH (SR1, 11).
        pub const TSCOUNTH: u16 = super::pack_sr((1, 11));
        /// TSCTRL (SR2, 11).
        pub const TSCTRL: u16 = super::pack_sr((2, 11));
        /// PMCTRL0 (SR0, 14).
        pub const PMCTRL0: u16 = super::pack_sr((0, 14));
        /// PMCTRL1 (SR1, 14).
        pub const PMCTRL1: u16 = super::pack_sr((1, 14));
        /// PMCTRL2 (SR2, 14).
        pub const PMCTRL2: u16 = super::pack_sr((2, 14));
        /// PMCTRL3 (SR3, 14).
        pub const PMCTRL3: u16 = super::pack_sr((3, 14));
        /// PMCOUNT0 (SR16, 14).
        pub const PMCOUNT0: u16 = super::pack_sr((16, 14));
        /// PMCOUNT1 (SR17, 14).
        pub const PMCOUNT1: u16 = super::pack_sr((17, 14));
        /// PMCOUNT2 (SR18, 14).
        pub const PMCOUNT2: u16 = super::pack_sr((18, 14));
        /// PMCOUNT3 (SR19, 14).
        pub const PMCOUNT3: u16 = super::pack_sr((19, 14));
    }
}

/// Mock `read_sr`.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn read_sr<const ID: u16>() -> u32 {
    ID as u32
}

/// Mock `write_sr`.
///
/// # Safety
/// Host stub for compile-time verification.
#[inline(always)]
pub unsafe fn write_sr<const ID: u16>(_val: u32) {}

/// Mock `syncp`.
#[inline(always)]
pub fn syncp() {}

/// Mock RH850 SMP helpers.
pub mod smp {
    /// Mock `current_pe_id`.
    ///
    /// # Safety
    /// Host stub for compile-time verification.
    #[inline(always)]
    pub unsafe fn current_pe_id() -> u8 {
        0
    }
}

pub mod pmu;
"#,
    )
    .expect("write rh850 lib.rs");
    check_no_std_and_clippy(
        "rh_pmu",
        &rh_lib,
        &rh_tmp.path().join("librh_pmu.rlib"),
        None,
    );
    check_no_std_and_clippy(
        "rh_pmu_profile",
        &rh_lib,
        &rh_tmp.path().join("librh_pmu_profile.rlib"),
        Some(&profile_rlib),
    );
}
