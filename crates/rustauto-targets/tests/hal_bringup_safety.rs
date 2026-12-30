use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn tricore_clock_and_watchdog_unit_tests_pass_on_host() {
    let root = repo_root();
    let clock_path = root.join("crates/rustauto-tricore/src/clock.rs");
    let endinit_path = root.join("crates/rustauto-tricore/src/endinit.rs");
    let watchdog_path = root.join("crates/rustauto-tricore/src/watchdog.rs");
    let mtu_path = root.join("crates/rustauto-tricore/src/mtu.rs");
    let bringup_path = root.join("crates/rustauto-tricore/src/bringup.rs");

    let tmp = PrivateTempDir::new("rustauto_tricore_bringup_unit").expect("create temp dir");
    let harness_src = tmp.path().join("harness.rs");
    let harness_bin = tmp.path().join("harness_bin");

    let code = format!(
        r#"
#![deny(missing_docs)]
//! Host test harness for rustauto-tricore clock, watchdog, and bringup modules.

/// Host stub for TriCore `dsync`.
pub fn dsync() {{}}

/// Host stub for TriCore `isync`.
pub fn isync() {{}}

#[path = {endinit:?}]
pub mod endinit;

#[path = {clock:?}]
pub mod clock;

#[path = {watchdog:?}]
pub mod watchdog;

#[path = {mtu:?}]
pub mod mtu;

#[path = {bringup:?}]
pub mod bringup;

#[cfg(test)]
mod bringup_tests {{
    use core::sync::atomic::{{AtomicU32, Ordering}};

    use crate::bringup::{{
        ClockInitStatus, clock_init_status, load_raw_clock_init_word_for_test,
        record_clock_init_result, reset_clock_init_status, store_raw_clock_init_word_for_test,
    }};
    use crate::clock::ClockError;

    static LAST_ERR_CODE: AtomicU32 = AtomicU32::new(0);
    static FAIL_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn mock_clock_failed(code: u32) {{
        LAST_ERR_CODE.store(code, Ordering::SeqCst);
        FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
    }}

    #[test]
    fn tricore_clock_error_hook_and_status_tracking() {{
        assert_eq!(clock_init_status(), ClockInitStatus::NotRun);

        // Arbitrary uninitialized cold-boot .noinit RAM contents must decode as NotRun.
        for garbage in [
            0x0000_0000,
            0xFFFF_FFFF,
            0xDEAD_BEEF,
            0x0000_0001,
            0x1234_5601,
            0x5241_43FF,
        ] {{
            store_raw_clock_init_word_for_test(garbage);
            assert_eq!(clock_init_status(), ClockInitStatus::NotRun);
        }}

        LAST_ERR_CODE.store(0, Ordering::SeqCst);
        FAIL_CALLS.store(0, Ordering::SeqCst);
        let ok_status = record_clock_init_result(Ok(()), mock_clock_failed);
        assert_eq!(ok_status, ClockInitStatus::Ok);
        assert_eq!(clock_init_status(), ClockInitStatus::Ok);
        assert_eq!(load_raw_clock_init_word_for_test() & 0xFFFF_FF00, 0x5241_4300);
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 0);

        // Warm-reset pre-PLL reset clears stale Ok back to tagged NotRun.
        reset_clock_init_status();
        assert_eq!(clock_init_status(), ClockInitStatus::NotRun);
        assert_eq!(load_raw_clock_init_word_for_test(), 0x5241_4300);

        let inv_status =
            record_clock_init_result(Err(ClockError::InvalidDivider), mock_clock_failed);
        assert_eq!(inv_status, ClockInitStatus::InvalidDivider);
        assert_eq!(clock_init_status(), ClockInitStatus::InvalidDivider);
        assert_eq!(
            LAST_ERR_CODE.load(Ordering::SeqCst),
            ClockInitStatus::InvalidDivider.as_code()
        );
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 1);

        let lock_status =
            record_clock_init_result(Err(ClockError::LockTimeout), mock_clock_failed);
        assert_eq!(lock_status, ClockInitStatus::LockTimeout);
        assert_eq!(clock_init_status(), ClockInitStatus::LockTimeout);
        assert_eq!(
            LAST_ERR_CODE.load(Ordering::SeqCst),
            ClockInitStatus::LockTimeout.as_code()
        );
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 2);

        let busy_status =
            record_clock_init_result(Err(ClockError::CcuBusyTimeout), mock_clock_failed);
        assert_eq!(busy_status, ClockInitStatus::CcuBusyTimeout);
        assert_eq!(clock_init_status(), ClockInitStatus::CcuBusyTimeout);
        assert_eq!(
            LAST_ERR_CODE.load(Ordering::SeqCst),
            ClockInitStatus::CcuBusyTimeout.as_code()
        );
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 3);

        // Arbitrary uninitialized .noinit RAM contents must decode as NotRun for safety status cells.
        for garbage in [0x0000_0000, 0xFFFF_FFFF, 0xDEAD_BEEF, 0x0000_0001, 0x5241_53FF] {{
            crate::bringup::store_raw_safety_init_words_for_test(garbage, garbage, garbage);
            assert_eq!(
                crate::bringup::sram_ecc_init_status(),
                crate::bringup::SafetyInitStatus::NotRun
            );
            assert_eq!(
                crate::bringup::mbist_init_status(),
                crate::bringup::SafetyInitStatus::NotRun
            );
            assert_eq!(
                crate::bringup::cache_init_status(),
                crate::bringup::SafetyInitStatus::NotRun
            );
        }}
        assert_eq!(
            crate::bringup::record_cache_init_ok(),
            crate::bringup::SafetyInitStatus::Ok
        );
        assert_eq!(
            crate::bringup::cache_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
    }}
}}
"#,
        endinit = endinit_path.display().to_string(),
        clock = clock_path.display().to_string(),
        watchdog = watchdog_path.display().to_string(),
        mtu = mtu_path.display().to_string(),
        bringup = bringup_path.display().to_string(),
    );
    fs::write(&harness_src, code).expect("write TriCore harness");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&harness_src)
        .arg("-o")
        .arg(&harness_bin)
        .output()
        .expect("compile TriCore bringup harness");
    assert!(
        compile.status.success(),
        "TriCore bringup unit test compilation failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&harness_bin)
        .output()
        .expect("run TriCore bringup unit tests");
    assert!(
        run.status.success(),
        "TriCore bringup unit tests failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_clock_error_hook_and_status_tracking_pass_on_host() {
    let root = repo_root();
    let clock_path = root.join("crates/rustauto-rh850/src/clock.rs");
    let watchdog_path = root.join("crates/rustauto-rh850/src/watchdog.rs");
    let bringup_path = root.join("crates/rustauto-rh850/src/bringup.rs");

    let tmp = PrivateTempDir::new("rustauto_rh850_bringup_unit").expect("create temp dir");
    let harness_src = tmp.path().join("harness.rs");
    let harness_bin = tmp.path().join("harness_bin");

    let code = format!(
        r#"
#![deny(missing_docs)]
//! Host test harness for rustauto-rh850 clock and bringup modules.

/// Host stub for RH850 `syncm`.
pub fn syncm() {{}}

/// Host stub for RH850 `syncp`.
pub fn syncp() {{}}

#[path = {clock:?}]
pub mod clock;

#[path = {watchdog:?}]
pub mod watchdog;

#[path = {bringup:?}]
pub mod bringup;

#[cfg(test)]
mod bringup_tests {{
    use core::sync::atomic::{{AtomicU32, Ordering}};

    use crate::bringup::{{
        ClockInitStatus, clock_init_status, load_raw_clock_init_word_for_test,
        record_clock_init_result, reset_clock_init_status, store_raw_clock_init_word_for_test,
    }};
    use crate::clock::ClockError;

    static LAST_ERR_CODE: AtomicU32 = AtomicU32::new(0);
    static FAIL_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn mock_clock_failed(code: u32) {{
        LAST_ERR_CODE.store(code, Ordering::SeqCst);
        FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
    }}

    #[test]
    fn rh850_clock_error_hook_and_status_tracking() {{
        assert_eq!(clock_init_status(), ClockInitStatus::NotRun);

        // Arbitrary uninitialized cold-boot .shared_noinit RAM contents must decode as NotRun.
        for garbage in [
            0x0000_0000,
            0xFFFF_FFFF,
            0xDEAD_BEEF,
            0x0000_0001,
            0x1234_5601,
            0x5241_43FF,
        ] {{
            store_raw_clock_init_word_for_test(garbage);
            assert_eq!(clock_init_status(), ClockInitStatus::NotRun);
        }}

        let ok_status = record_clock_init_result(Ok(()), mock_clock_failed);
        assert_eq!(ok_status, ClockInitStatus::Ok);
        assert_eq!(clock_init_status(), ClockInitStatus::Ok);
        assert_eq!(load_raw_clock_init_word_for_test() & 0xFFFF_FF00, 0x5241_4300);
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 0);

        // Warm-reset pre-PLL reset clears stale Ok back to tagged NotRun.
        reset_clock_init_status();
        assert_eq!(clock_init_status(), ClockInitStatus::NotRun);
        assert_eq!(load_raw_clock_init_word_for_test(), 0x5241_4300);

        for (err, expected, calls) in [
            (ClockError::MoscTimeout, ClockInitStatus::MoscTimeout, 1),
            (ClockError::PllTimeout, ClockInitStatus::PllTimeout, 2),
            (
                ClockError::ClockSwitchTimeout,
                ClockInitStatus::ClockSwitchTimeout,
                3,
            ),
        ] {{
            let status = record_clock_init_result(Err(err), mock_clock_failed);
            assert_eq!(status, expected);
            assert_eq!(clock_init_status(), expected);
            assert_eq!(LAST_ERR_CODE.load(Ordering::SeqCst), expected.as_code());
            assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), calls);
        }}

        // Arbitrary uninitialized .shared_noinit RAM contents must decode as NotRun for safety status cells.
        for garbage in [0x0000_0000, 0xFFFF_FFFF, 0xDEAD_BEEF, 0x0000_0001, 0x5241_53FF] {{
            crate::bringup::store_raw_safety_init_word_for_test(garbage, garbage);
            assert_eq!(
                crate::bringup::ecm_init_status(),
                crate::bringup::SafetyInitStatus::NotRun
            );
            assert_eq!(
                crate::bringup::mpu_init_status(),
                crate::bringup::SafetyInitStatus::NotRun
            );
        }}
    }}
}}
"#,
        clock = clock_path.display().to_string(),
        watchdog = watchdog_path.display().to_string(),
        bringup = bringup_path.display().to_string(),
    );
    fs::write(&harness_src, code).expect("write RH850 harness");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings"])
        .arg(&harness_src)
        .arg("-o")
        .arg(&harness_bin)
        .output()
        .expect("compile RH850 bringup harness");
    assert!(
        compile.status.success(),
        "RH850 bringup unit test compilation failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&harness_bin)
        .output()
        .expect("run RH850 bringup unit tests");
    assert!(
        run.status.success(),
        "RH850 bringup unit tests failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn tricore_and_rh850_bringup_features_compile_nostd_without_warnings() {
    let root = repo_root();
    let tmp = PrivateTempDir::new("rustauto_bringup_nostd").expect("create temp dir");

    // Verify TriCore bringup compiles under #![no_std] with all bringup-* features enabled.
    let tc_src = tmp.path().join("tc_nostd.rs");
    let tc_out = tmp.path().join("libtc_nostd.rlib");
    let tc_code = format!(
        r#"
#![no_std]
#![deny(missing_docs)]
//! TriCore bring-up no_std compile check.

/// Stub dsync.
pub fn dsync() {{}}

/// Stub isync.
pub fn isync() {{}}

#[path = {endinit:?}]
pub mod endinit;

#[path = {clock:?}]
pub mod clock;

#[path = {watchdog:?}]
pub mod watchdog;

#[path = {smp:?}]
pub mod smp;

#[path = {mtu:?}]
pub mod mtu;

#[path = {bringup:?}]
pub mod bringup;
"#,
        endinit = root
            .join("crates/rustauto-tricore/src/endinit.rs")
            .display()
            .to_string(),
        clock = root
            .join("crates/rustauto-tricore/src/clock.rs")
            .display()
            .to_string(),
        watchdog = root
            .join("crates/rustauto-tricore/src/watchdog.rs")
            .display()
            .to_string(),
        smp = root
            .join("crates/rustauto-tricore/src/smp.rs")
            .display()
            .to_string(),
        mtu = root
            .join("crates/rustauto-tricore/src/mtu.rs")
            .display()
            .to_string(),
        bringup = root
            .join("crates/rustauto-tricore/src/bringup.rs")
            .display()
            .to_string(),
    );
    fs::write(&tc_src, tc_code).expect("write TriCore no_std check");

    for extra_cfgs in [
        vec![],
        vec![
            "--cfg",
            r#"feature="bringup-disable-watchdog""#,
            "--cfg",
            r#"feature="bringup-clock-default""#,
            "--cfg",
            r#"feature="bringup-release-all-cores""#,
        ],
    ] {
        let mut cmd = Command::new("rustc");
        cmd.args([
            "--edition=2024",
            "--crate-type=lib",
            "-D",
            "warnings",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            r#"cfg(feature, values("bringup-disable-watchdog", "bringup-clock-default", "bringup-release-cpu1", "bringup-release-all-cores", "bringup-sram-ecc", "bringup-mbist", "bringup-cache-default"))"#,
            "--check-cfg",
            r#"cfg(target_feature, values("tc18"))"#,
        ]);
        cmd.args(&extra_cfgs);
        let out = cmd
            .arg(&tc_src)
            .arg("-o")
            .arg(&tc_out)
            .output()
            .expect("compile TriCore no_std");
        assert!(
            out.status.success(),
            "TriCore no_std compile failed ({extra_cfgs:?}):\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Verify RH850 bringup compiles under #![no_std] with and without bringup-* features.
    let rh_src = tmp.path().join("rh_nostd.rs");
    let rh_out = tmp.path().join("librh_nostd.rlib");
    let rh_code = format!(
        r#"
#![no_std]
#![deny(missing_docs)]
//! RH850 bring-up no_std compile check.

/// Stub syncm.
pub fn syncm() {{}}

/// Stub syncp.
pub fn syncp() {{}}

/// Stub disable_and_save.
///
/// # Safety
/// Stub for host compilation.
pub unsafe fn disable_and_save() -> u32 {{
    0
}}

/// Stub restore.
///
/// # Safety
/// Stub for host compilation.
pub unsafe fn restore(_prev: u32) {{}}

/// Stub system register IDs.
pub mod sr {{
    /// Packed IDs.
    pub mod id {{
        /// PEID descriptor.
        pub const PEID: u16 = 0x0200;
    }}
}}

/// Stub read_sr.
///
/// # Safety
/// Stub for host compilation.
pub unsafe fn read_sr<const REG: u16>() -> u32 {{
    0
}}

#[path = {clock:?}]
pub mod clock;

#[path = {watchdog:?}]
pub mod watchdog;

#[path = {smp:?}]
pub mod smp;

#[path = {bringup:?}]
pub mod bringup;
"#,
        clock = root
            .join("crates/rustauto-rh850/src/clock.rs")
            .display()
            .to_string(),
        watchdog = root
            .join("crates/rustauto-rh850/src/watchdog.rs")
            .display()
            .to_string(),
        smp = root
            .join("crates/rustauto-rh850/src/smp.rs")
            .display()
            .to_string(),
        bringup = root
            .join("crates/rustauto-rh850/src/bringup.rs")
            .display()
            .to_string(),
    );
    fs::write(&rh_src, rh_code).expect("write RH850 no_std check");

    for extra_cfgs in [
        vec![],
        vec![
            "--cfg",
            r#"feature="bringup-watchdog""#,
            "--cfg",
            r#"feature="bringup-clock-default""#,
            "--cfg",
            r#"feature="bringup-release-all-pes""#,
        ],
    ] {
        let mut cmd = Command::new("rustc");
        cmd.args([
            "--edition=2024",
            "--crate-type=lib",
            "-D",
            "warnings",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            r#"cfg(feature, values("bringup-watchdog", "bringup-clock-default", "bringup-release-pe1", "bringup-release-all-pes", "bringup-ecm-default", "bringup-mpu-default"))"#,
        ]);
        cmd.args(&extra_cfgs);
        let out = cmd
            .arg(&rh_src)
            .arg("-o")
            .arg(&rh_out)
            .output()
            .expect("compile RH850 no_std");
        assert!(
            out.status.success(),
            "RH850 no_std compile failed ({extra_cfgs:?}):\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn clock_init_status_uses_noinit_sections_and_resets_before_pll() {
    let root = repo_root();

    let tc_bringup =
        fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs")).expect("read tc");
    assert!(
        tc_bringup.contains(r#"#[unsafe(link_section = ".noinit")]"#),
        "TriCore CLOCK_INIT_STATUS must be placed in .noinit"
    );
    let tc_fn = tc_bringup
        .split("pub unsafe extern \"C\" fn _rustauto_clock_init()")
        .nth(1)
        .expect("TriCore _rustauto_clock_init");
    let tc_reset_pos = tc_fn
        .find("reset_clock_init_status();")
        .expect("TriCore _rustauto_clock_init must call reset_clock_init_status()");
    let tc_pll_pos = tc_fn
        .find("configure_sys_pll")
        .expect("TriCore _rustauto_clock_init must call configure_sys_pll");
    assert!(
        tc_reset_pos < tc_pll_pos,
        "TriCore _rustauto_clock_init must reset status before configuring PLL"
    );

    let rh_bringup =
        fs::read_to_string(root.join("crates/rustauto-rh850/src/bringup.rs")).expect("read rh");
    assert!(
        rh_bringup.contains(r#"#[unsafe(link_section = ".shared_noinit")]"#),
        "RH850 CLOCK_INIT_STATUS must be placed in .shared_noinit"
    );
    let rh_fn = rh_bringup
        .split("pub unsafe extern \"C\" fn _rustauto_clock_init()")
        .nth(1)
        .expect("RH850 _rustauto_clock_init");
    let rh_reset_pos = rh_fn
        .find("reset_clock_init_status();")
        .expect("RH850 _rustauto_clock_init must call reset_clock_init_status()");
    let rh_pll_pos = rh_fn
        .find("configure_basic_clocks")
        .expect("RH850 _rustauto_clock_init must call configure_basic_clocks");
    assert!(
        rh_reset_pos < rh_pll_pos,
        "RH850 _rustauto_clock_init must reset status before configuring PLL"
    );
}
