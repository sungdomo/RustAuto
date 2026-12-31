mod common;

use common::repo_root;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

#[test]
fn tricore_clock_and_watchdog_unit_tests_pass_on_host() {
    let root = repo_root();
    let clock_path = root.join("crates/rustauto-tricore/src/clock.rs");
    let endinit_path = root.join("crates/rustauto-tricore/src/endinit.rs");
    let watchdog_path = root.join("crates/rustauto-tricore/src/watchdog.rs");
    let smp_path = root.join("crates/rustauto-tricore/src/smp.rs");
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

/// Host stub for TriCore CSFR constants.
pub mod csfr {{
    /// Core Identification Register (`0xFE1C`).
    pub const CORE_ID: u16 = 0xFE1C;
}}

/// Host stub for TriCore `mfcr`.
///
/// # Safety
/// Host test stub.
pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    0
}}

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

        let prot_status =
            record_clock_init_result(Err(ClockError::ProtectionDenied), mock_clock_failed);
        assert_eq!(prot_status, ClockInitStatus::ProtectionDenied);
        assert_eq!(clock_init_status(), ClockInitStatus::ProtectionDenied);
        assert_eq!(
            LAST_ERR_CODE.load(Ordering::SeqCst),
            ClockInitStatus::ProtectionDenied.as_code()
        );
        assert_eq!(FAIL_CALLS.load(Ordering::SeqCst), 4);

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

        // Warm-reset safety status resets must clear stale Ok words back to magic-tagged NotRun.
        crate::bringup::store_raw_safety_init_words_for_test(0x5241_5301, 0x5241_5301, 0x5241_5301);
        assert_eq!(
            crate::bringup::sram_ecc_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
        assert_eq!(
            crate::bringup::mbist_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
        assert_eq!(
            crate::bringup::cache_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
        crate::bringup::reset_sram_ecc_init_status();
        crate::bringup::reset_mbist_init_status();
        crate::bringup::reset_cache_init_status();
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
        assert_eq!(
            crate::bringup::load_raw_safety_init_words_for_test(),
            (0x5241_5300, 0x5241_5300, 0x5241_5300)
        );
    }}
}}
"#,
        endinit = endinit_path.display().to_string(),
        clock = clock_path.display().to_string(),
        watchdog = watchdog_path.display().to_string(),
        smp = smp_path.display().to_string(),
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

        // Warm-reset safety status resets must clear stale Ok words back to magic-tagged NotRun.
        crate::bringup::store_raw_safety_init_word_for_test(0x5241_5301, 0x5241_5301);
        assert_eq!(
            crate::bringup::ecm_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
        assert_eq!(
            crate::bringup::mpu_init_status(),
            crate::bringup::SafetyInitStatus::Ok
        );
        crate::bringup::reset_ecm_init_status();
        crate::bringup::reset_mpu_init_status();
        assert_eq!(
            crate::bringup::ecm_init_status(),
            crate::bringup::SafetyInitStatus::NotRun
        );
        assert_eq!(
            crate::bringup::mpu_init_status(),
            crate::bringup::SafetyInitStatus::NotRun
        );
        assert_eq!(
            crate::bringup::load_raw_safety_init_words_for_test(),
            (0x5241_5300, 0x5241_5300)
        );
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

/// Stub CSFR offsets.
pub mod csfr {{
    /// Core Identification Register (`0xFE1C`).
    pub const CORE_ID: u16 = 0xFE1C;
}}

/// Stub mfcr.
///
/// # Safety
/// Host compile stub.
pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    0
}}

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

/// Stub snooze.
///
/// # Safety
/// Stub for host compilation.
pub unsafe fn snooze() {{}}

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

// --- Merged from hal_safety_bringup.rs ---

fn has_clippy_driver() -> bool {
    Command::new("clippy-driver")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn patch_volatile_imports(src: &str) -> String {
    src.replace(
        "use core::ptr::{read_volatile, write_volatile};",
        "use crate::mock_mmio::{read_volatile, write_volatile};",
    )
    .replace(
        "use core::ptr::write_volatile;",
        "use crate::mock_mmio::write_volatile;",
    )
}

fn extract_mod_block(src: &str, header: &str) -> String {
    let start = src
        .find(header)
        .unwrap_or_else(|| panic!("missing block header `{header}`"));
    let mut depth = 0usize;
    let mut opened = false;
    for (idx, ch) in src[start..].char_indices() {
        if ch == '{' {
            depth += 1;
            opened = true;
        } else if ch == '}' {
            depth -= 1;
            if opened && depth == 0 {
                return src[start..=start + idx].to_string();
            }
        }
    }
    panic!("unclosed block `{header}`");
}

#[test]
fn tricore_safety_modules_compile_nostd_and_clippy_tc3xx_and_tc4xx() {
    let root = repo_root();
    let has_clippy = has_clippy_driver();

    let tc_lib = fs::read_to_string(root.join("crates/rustauto-tricore/src/lib.rs"))
        .expect("read tricore lib.rs");
    let csfr_mod = extract_mod_block(&tc_lib, "pub mod csfr {");

    let tc_endinit = fs::read_to_string(root.join("crates/rustauto-tricore/src/endinit.rs"))
        .expect("read tricore endinit.rs");
    let tc_clock = fs::read_to_string(root.join("crates/rustauto-tricore/src/clock.rs"))
        .expect("read tricore clock.rs");
    let tc_mpu = fs::read_to_string(root.join("crates/rustauto-tricore/src/mpu.rs"))
        .expect("read tricore mpu.rs");
    let tc_smu = fs::read_to_string(root.join("crates/rustauto-tricore/src/smu.rs"))
        .expect("read tricore smu.rs");
    let tc_cache = fs::read_to_string(root.join("crates/rustauto-tricore/src/cache.rs"))
        .expect("read tricore cache.rs");
    let tc_smp = fs::read_to_string(root.join("crates/rustauto-tricore/src/smp.rs"))
        .expect("read tricore smp.rs");
    let tc_mtu = fs::read_to_string(root.join("crates/rustauto-tricore/src/mtu.rs"))
        .expect("read tricore mtu.rs");
    let tc_bringup = fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs"))
        .expect("read tricore bringup.rs");

    for (label, is_tc4xx) in [("tc3xx_all_safety", false), ("tc4xx_all_safety", true)] {
        let tmp = PrivateTempDir::new(label).expect("create temp dir");
        fs::write(tmp.path().join("endinit.rs"), &tc_endinit).expect("write endinit.rs");
        fs::write(tmp.path().join("clock.rs"), &tc_clock).expect("write clock.rs");
        fs::write(tmp.path().join("mpu.rs"), &tc_mpu).expect("write mpu.rs");
        fs::write(tmp.path().join("smu.rs"), &tc_smu).expect("write smu.rs");
        fs::write(tmp.path().join("cache.rs"), &tc_cache).expect("write cache.rs");
        fs::write(tmp.path().join("smp.rs"), &tc_smp).expect("write smp.rs");
        fs::write(tmp.path().join("mtu.rs"), &tc_mtu).expect("write mtu.rs");
        let bringup_src = if is_tc4xx {
            tc_bringup.replace("target_feature = \"tc18\"", "feature = \"mock-tc18\"")
        } else {
            tc_bringup.clone()
        };
        fs::write(tmp.path().join("bringup.rs"), &bringup_src).expect("write bringup.rs");

        let lib_rs = tmp.path().join("lib.rs");
        let harness = format!(
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Host compile harness for TriCore safety bring-up modules.\n\
             /// Named Core Special Function Register offsets.\n\
             {csfr_mod}\n\
             /// Mock mfcr.\n\
             ///\n\
             /// # Safety\n\
             /// Mock only.\n\
             #[inline(always)] pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{ 0 }}\n\
             /// Mock mtcr.\n\
             ///\n\
             /// # Safety\n\
             /// Mock only.\n\
             #[inline(always)] pub unsafe fn mtcr<const ADDR: u16>(_val: u32) {{}}\n\
             /// Mock dsync.\n\
             #[inline(always)] pub fn dsync() {{}}\n\
             /// Mock isync.\n\
             #[inline(always)] pub fn isync() {{}}\n\
             pub mod bringup;\n\
             pub mod cache;\n\
             pub mod clock;\n\
             pub mod endinit;\n\
             pub mod mpu;\n\
             pub mod mtu;\n\
             pub mod smp;\n\
             pub mod smu;\n"
        );
        fs::write(&lib_rs, harness).expect("write tc lib.rs");

        let rlib = tmp.path().join("libtc_safety.rlib");
        let check_cfg_feats = "cfg(feature, values(\"bringup-clock-default\", \"bringup-disable-watchdog\", \"bringup-release-cpu1\", \"bringup-release-all-cores\", \"bringup-sram-ecc\", \"bringup-mbist\", \"bringup-cache-default\", \"mock-tc18\"))";

        for tool in if has_clippy {
            vec!["rustc", "clippy-driver"]
        } else {
            vec!["rustc"]
        } {
            let mut cmd = Command::new(tool);
            cmd.args([
                "--edition=2024",
                "--crate-name=tc_safety",
                "--crate-type=lib",
                "--cfg",
                "feature=\"bringup-sram-ecc\"",
                "--cfg",
                "feature=\"bringup-mbist\"",
                "--cfg",
                "feature=\"bringup-cache-default\"",
                "--check-cfg",
                "cfg(test)",
                "--check-cfg",
                check_cfg_feats,
                "--check-cfg",
                "cfg(target_feature, values(\"tc18\"))",
                "-D",
                "warnings",
            ]);
            if is_tc4xx {
                cmd.args(["--cfg", "feature=\"mock-tc18\""]);
            }
            cmd.arg("-o").arg(&rlib).arg(&lib_rs);
            let out = cmd.output().expect("run compiler on tc safety");
            assert!(
                out.status.success(),
                "{tool} failed for {label}:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
fn rh850_safety_modules_compile_nostd_and_clippy() {
    let root = repo_root();
    let has_clippy = has_clippy_driver();

    let rh_lib = fs::read_to_string(root.join("crates/rustauto-rh850/src/lib.rs"))
        .expect("read rh850 lib.rs");
    let sr_mod = extract_mod_block(&rh_lib, "pub mod sr {");
    let rh_clock = fs::read_to_string(root.join("crates/rustauto-rh850/src/clock.rs"))
        .expect("read rh850 clock.rs");
    let rh_mpu = fs::read_to_string(root.join("crates/rustauto-rh850/src/mpu.rs"))
        .expect("read rh850 mpu.rs");
    let rh_ecm = fs::read_to_string(root.join("crates/rustauto-rh850/src/ecm.rs"))
        .expect("read rh850 ecm.rs");
    let rh_bringup = fs::read_to_string(root.join("crates/rustauto-rh850/src/bringup.rs"))
        .expect("read rh850 bringup.rs");

    let tmp = PrivateTempDir::new("rh850_safety_nostd").expect("create temp dir");
    fs::write(tmp.path().join("clock.rs"), &rh_clock).expect("write rh clock.rs");
    fs::write(tmp.path().join("mpu.rs"), &rh_mpu).expect("write rh mpu.rs");
    fs::write(tmp.path().join("ecm.rs"), &rh_ecm).expect("write rh ecm.rs");
    fs::write(tmp.path().join("bringup.rs"), &rh_bringup).expect("write rh bringup.rs");

    let lib_rs = tmp.path().join("lib.rs");
    let harness = format!(
        "#![no_std]\n\
         #![deny(missing_docs)]\n\
         #![deny(clippy::missing_safety_doc)]\n\
         //! Host compile harness for RH850 safety bring-up modules.\n\
         /// Pack (regID, selID) into u16.\n\
         #[inline(always)] pub const fn pack_sr(reg: (u8, u8)) -> u16 {{\n\
             ((reg.1 as u16) << 8) | (reg.0 as u16)\n\
         }}\n\
         /// Named RH850 system registers.\n\
         {sr_mod}\n\
         /// Mock read_sr.\n\
         ///\n\
         /// # Safety\n\
         /// Mock only.\n\
         #[inline(always)] pub unsafe fn read_sr<const REG: u16>() -> u32 {{ 0 }}\n\
         /// Mock write_sr.\n\
         ///\n\
         /// # Safety\n\
         /// Mock only.\n\
         #[inline(always)] pub unsafe fn write_sr<const REG: u16>(_val: u32) {{}}\n\
         /// Mock syncm.\n\
         #[inline(always)] pub fn syncm() {{}}\n\
         /// Mock syncp.\n\
         #[inline(always)] pub fn syncp() {{}}\n\
         /// Mock synci.\n\
         #[inline(always)] pub fn synci() {{}}\n\
         /// Mock disable_and_save.\n\
         ///\n\
         /// # Safety\n\
         /// Mock only.\n\
         #[inline(always)] pub unsafe fn disable_and_save() -> u32 {{ 0 }}\n\
         /// Mock restore.\n\
         ///\n\
         /// # Safety\n\
         /// Mock only.\n\
         #[inline(always)] pub unsafe fn restore(_prev: u32) {{}}\n\
         pub mod bringup;\n\
         pub mod clock;\n\
         pub mod ecm;\n\
         pub mod mpu;\n"
    );
    fs::write(&lib_rs, harness).expect("write rh lib.rs");

    let rlib = tmp.path().join("librh_safety.rlib");
    let check_cfg_feats = "cfg(feature, values(\"bringup-clock-default\", \"bringup-watchdog\", \"bringup-release-pe1\", \"bringup-release-all-pes\", \"bringup-ecm-default\", \"bringup-mpu-default\"))";

    for tool in if has_clippy {
        vec!["rustc", "clippy-driver"]
    } else {
        vec!["rustc"]
    } {
        let out = Command::new(tool)
            .args([
                "--edition=2024",
                "--crate-name=rh_safety",
                "--crate-type=lib",
                "--cfg",
                "feature=\"bringup-ecm-default\"",
                "--cfg",
                "feature=\"bringup-mpu-default\"",
                "--check-cfg",
                "cfg(test)",
                "--check-cfg",
                check_cfg_feats,
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("run compiler on rh850 safety");
        assert!(
            out.status.success(),
            "{tool} failed for rh850 safety:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn tricore_mpu_smu_mtu_cache_and_bringup_behavioral_tests() {
    let root = repo_root();
    let tc_lib = fs::read_to_string(root.join("crates/rustauto-tricore/src/lib.rs"))
        .expect("read tricore lib.rs");
    let csfr_mod = extract_mod_block(&tc_lib, "pub mod csfr {");

    let tmp = PrivateTempDir::new("tc_safety_behavior").expect("create temp dir");
    for name in [
        "endinit.rs",
        "clock.rs",
        "mpu.rs",
        "smu.rs",
        "cache.rs",
        "smp.rs",
        "mtu.rs",
        "bringup.rs",
    ] {
        let raw = fs::read_to_string(root.join("crates/rustauto-tricore/src").join(name))
            .expect("read tricore module");
        let patched = patch_volatile_imports(&raw);
        fs::write(tmp.path().join(name), patched).expect("write patched module");
    }

    let main_rs = tmp.path().join("main.rs");
    let exe = tmp.path().join("tc_safety_behavior_bin");
    let driver = format!(
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{{AtomicU32, Ordering}};

{csfr_mod}

pub fn dsync() {{}}
pub fn isync() {{}}

thread_local! {{
    static CSFRS: RefCell<BTreeMap<u16, u32>> = RefCell::new(BTreeMap::new());
    static CACHE_STATUS_ON_FIRST_MTCR: RefCell<Option<bringup::SafetyInitStatus>> = RefCell::new(None);
    static CAPTURE_CACHE_STATUS: RefCell<bool> = RefCell::new(false);
}}

pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    CSFRS.with(|c| *c.borrow().get(&ADDR).unwrap_or(&0))
}}

pub unsafe fn mtcr<const ADDR: u16>(val: u32) {{
    CAPTURE_CACHE_STATUS.with(|flag| {{
        if *flag.borrow() {{
            CACHE_STATUS_ON_FIRST_MTCR.with(|slot| {{
                if slot.borrow().is_none() {{
                    *slot.borrow_mut() = Some(bringup::cache_init_status());
                }}
            }});
        }}
    }});
    CSFRS.with(|c| {{
        c.borrow_mut().insert(ADDR, val);
    }});
}}

mod mock_mmio {{
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    thread_local! {{
        pub static REGS32: RefCell<BTreeMap<usize, u32>> = RefCell::new(BTreeMap::new());
        pub static REGS16: RefCell<BTreeMap<usize, u16>> = RefCell::new(BTreeMap::new());
        pub static WRITES32: RefCell<BTreeMap<usize, Vec<u32>>> = RefCell::new(BTreeMap::new());
        pub static WRITES16: RefCell<BTreeMap<usize, Vec<u16>>> = RefCell::new(BTreeMap::new());
        pub static CAPTURE_ECC_STATUS: RefCell<bool> = RefCell::new(false);
        pub static ECC_STATUS_ON_FIRST_MMIO: RefCell<Option<crate::bringup::SafetyInitStatus>> = RefCell::new(None);
        pub static CAPTURE_MBIST_STATUS: RefCell<bool> = RefCell::new(false);
        pub static MBIST_STATUS_ON_FIRST_MMIO: RefCell<Option<crate::bringup::SafetyInitStatus>> = RefCell::new(None);
    }}

    fn maybe_capture_status() {{
        CAPTURE_ECC_STATUS.with(|flag| {{
            if *flag.borrow() {{
                ECC_STATUS_ON_FIRST_MMIO.with(|slot| {{
                    if slot.borrow().is_none() {{
                        *slot.borrow_mut() = Some(crate::bringup::sram_ecc_init_status());
                    }}
                }});
            }}
        }});
        CAPTURE_MBIST_STATUS.with(|flag| {{
            if *flag.borrow() {{
                MBIST_STATUS_ON_FIRST_MMIO.with(|slot| {{
                    if slot.borrow().is_none() {{
                        *slot.borrow_mut() = Some(crate::bringup::mbist_init_status());
                    }}
                }});
            }}
        }});
    }}

    pub trait MmioWord: Copy {{
        fn read_addr(addr: usize) -> Self;
        fn write_addr(addr: usize, val: Self);
    }}

    impl MmioWord for u32 {{
        fn read_addr(addr: usize) -> Self {{
            maybe_capture_status();
            REGS32.with(|r| *r.borrow().get(&addr).unwrap_or(&0))
        }}
        fn write_addr(addr: usize, val: Self) {{
            maybe_capture_status();
            REGS32.with(|r| {{ r.borrow_mut().insert(addr, val); }});
            WRITES32.with(|w| {{ w.borrow_mut().entry(addr).or_default().push(val); }});
        }}
    }}

    impl MmioWord for u16 {{
        fn read_addr(addr: usize) -> Self {{
            maybe_capture_status();
            REGS16.with(|r| *r.borrow().get(&addr).unwrap_or(&0))
        }}
        fn write_addr(addr: usize, val: Self) {{
            maybe_capture_status();
            REGS16.with(|r| {{ r.borrow_mut().insert(addr, val); }});
            WRITES16.with(|w| {{ w.borrow_mut().entry(addr).or_default().push(val); }});
        }}
    }}

    pub unsafe fn read_volatile<T: MmioWord>(ptr: *const T) -> T {{
        T::read_addr(ptr as usize)
    }}

    pub unsafe fn write_volatile<T: MmioWord>(ptr: *mut T, val: T) {{
        T::write_addr(ptr as usize, val);
    }}
}}

pub mod bringup;
pub mod cache;
pub mod clock;
pub mod endinit;
pub mod mpu;
pub mod mtu;
pub mod smp;
pub mod smu;

static LAST_FAIL_CODE: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_safety_bringup_failed(code: u32) {{
    LAST_FAIL_CODE.store(code, Ordering::SeqCst);
}}

fn main() {{
    // 1. Verify TriCore MPU CSFR constants and range/protection-set validation.
    assert_eq!(csfr::SYSCON, 0xFE14);
    assert_eq!(csfr::DPR0_L, 0xC000);
    assert_eq!(csfr::DPR17_U, 0xC08C);
    assert_eq!(csfr::CPR0_L, 0xD000);
    assert_eq!(csfr::CPR9_U, 0xD04C);
    assert_eq!(csfr::CPXE_0, 0xE000);
    assert_eq!(csfr::DPRE_0, 0xE010);
    assert_eq!(csfr::DPWE_0, 0xE020);
    assert_eq!(csfr::PCON0, 0x920C);
    assert_eq!(csfr::DCON0, 0x9040);

    assert_eq!(mpu::MemoryRange::DISABLED.validate(), Ok(()));
    assert_eq!(mpu::MemoryRange::new(0x7000_0000, 0x7000_1000).validate(), Ok(()));
    assert_eq!(mpu::MemoryRange::new(0x7000_0004, 0x7000_1000).validate(), Err(mpu::MpuError::InvalidRange));
    assert_eq!(mpu::MemoryRange::new(0x7000_1000, 0x7000_1000).validate(), Err(mpu::MpuError::InvalidRange));

    let half_open = mpu::MemoryRange::from_half_open(0x7000_0000, 0x7000_1000).unwrap();
    assert_eq!(half_open.lower, 0x7000_0000);
    assert_eq!(half_open.upper, 0x7000_1000);
    assert_eq!(mpu::MemoryRange::from_half_open(0x7000_0004, 0x7000_1000), Err(mpu::MpuError::InvalidRange));
    assert_eq!(mpu::MemoryRange::from_half_open(0x7000_0000, 0x7000_1004), Err(mpu::MpuError::InvalidRange));
    assert_eq!(mpu::MemoryRange::from_half_open(0x7000_1000, 0x7000_1000), Err(mpu::MpuError::InvalidRange));
    assert_eq!(mpu::MemoryRange::from_half_open(0x7000_2000, 0x7000_1000), Err(mpu::MpuError::InvalidRange));

    let cfg = mpu::ProtectionSetConfig::EMPTY
        .with_data_rw(0).unwrap()
        .with_data_read(17).unwrap()
        .with_code_exec(9).unwrap();
    assert_eq!(cfg.encode_dpre(), (1 << 0) | (1 << 17));
    assert_eq!(cfg.encode_dpwe(), 1 << 0);
    assert_eq!(cfg.encode_cpxe(), 1 << 9);
    assert_eq!(cfg.with_data_read(18), Err(mpu::MpuError::InvalidIndex));
    assert_eq!(cfg.with_code_exec(10), Err(mpu::MpuError::InvalidIndex));

    unsafe {{
        mpu::set_data_range(0, mpu::MemoryRange::new(0x7000_0000, 0x7000_8000)).unwrap();
        mpu::set_code_range(0, mpu::MemoryRange::new(0x8000_0000, 0x8010_0000)).unwrap();
        assert_eq!(mpu::set_data_range(18, mpu::MemoryRange::DISABLED), Err(mpu::MpuError::InvalidIndex));
        assert_eq!(mpu::set_code_range(10, mpu::MemoryRange::DISABLED), Err(mpu::MpuError::InvalidIndex));
        mpu::configure_protection_set(mpu::ProtectionSet::Set1, &cfg);
        mpu::select_protection_set(mpu::ProtectionSet::Set1);
        assert!(!mpu::is_enabled());
        mpu::enable();
        assert!(mpu::is_enabled());
        assert_eq!(mfcr::<{{ csfr::DPR0_L }}>(), 0x7000_0000);
        assert_eq!(mfcr::<{{ csfr::DPR0_U }}>(), 0x7000_8000);
        assert_eq!(mfcr::<{{ csfr::DPRE_1 }}>(), (1 << 0) | (1 << 17));
        assert_eq!(mfcr::<{{ csfr::CPXE_1 }}>(), 1 << 9);
        assert_eq!(mfcr::<{{ csfr::PSW }}>() & mpu::PSW_PRS_MASK, 1 << mpu::PSW_PRS_SHIFT);
        mpu::disable();
        assert!(!mpu::is_enabled());
    }}

    // 2. Verify TriCore Cache configuration (PCON0/PCON1/DCON0).
    assert_eq!(cache::CacheConfig::DEFAULT_ENABLED.encode_pcon0(), 0);
    assert_eq!(cache::CacheConfig::DEFAULT_ENABLED.encode_dcon0(), 0);
    assert_eq!(cache::CacheConfig::BYPASS_ALL.encode_pcon0(), cache::PCON0_PCBYP_MASK);
    assert_eq!(cache::CacheConfig::BYPASS_ALL.encode_dcon0(), cache::DCON0_DCBYP_MASK);
    unsafe {{
        cache::configure(&cache::CacheConfig::BYPASS_ALL);
        assert!(!cache::is_pcache_enabled());
        assert!(!cache::is_dcache_enabled());
        bringup::_rustauto_cache_init();
        assert!(cache::is_pcache_enabled());
        assert!(cache::is_dcache_enabled());
        assert_eq!(bringup::cache_init_status(), bringup::SafetyInitStatus::Ok);

        // Warm-reset: stale Ok in CACHE_INIT_STATUS must be reset to NotRun before hardware mtcr.
        CACHE_STATUS_ON_FIRST_MTCR.with(|s| *s.borrow_mut() = None);
        CAPTURE_CACHE_STATUS.with(|f| *f.borrow_mut() = true);
        bringup::_rustauto_cache_init();
        CAPTURE_CACHE_STATUS.with(|f| *f.borrow_mut() = false);
        assert_eq!(
            CACHE_STATUS_ON_FIRST_MTCR.with(|s| *s.borrow()),
            Some(bringup::SafetyInitStatus::NotRun)
        );
        assert_eq!(bringup::cache_init_status(), bringup::SafetyInitStatus::Ok);
    }}

    // 3. Verify TriCore SMU TC3xx & TC4xx alarm reaction encoding and RAII lock guard.
    assert_eq!(smu::AlarmReaction::Nmi.cf_bits(), (true, false, true));
    assert_eq!(smu::AlarmReaction::Reset.cf_bits(), (false, true, true));
    assert_eq!(smu::AlarmReaction::from_cf_bits(true, false, true), smu::AlarmReaction::Nmi);
    assert_eq!(smu::encode_cmd(smu::SmuCommand::Asce, 0), 5);
    unsafe {{
        {{
            let _guard = smu::tc3xx::SmuConfigGuard::unlock().unwrap();
            smu::tc3xx::configure_alarm_reaction(
                smu::AlarmId::new(2, 5),
                smu::AlarmReaction::Nmi,
            ).unwrap();
        }}
        // Guard drop must re-lock SMU_KEYS to 0.
        assert_eq!(mock_mmio::read_volatile(smu::tc3xx::SMU_KEYS as *const u32), 0);
        let (cf0, cf1, cf2) = smu::tc3xx::ag_cf_addrs(2).unwrap();
        assert_eq!(mock_mmio::read_volatile(cf0 as *const u32) & (1 << 5), 1 << 5);
        assert_eq!(mock_mmio::read_volatile(cf1 as *const u32) & (1 << 5), 0);
        assert_eq!(mock_mmio::read_volatile(cf2 as *const u32) & (1 << 5), 1 << 5);
        assert_eq!(
            smu::tc3xx::read_alarm_group(12),
            Err(smu::SmuError::InvalidAlarmGroup)
        );

        {{
            let _guard = smu::tc4xx::SmuConfigGuard::unlock().unwrap();
            smu::tc4xx::configure_alarm_reaction(
                smu::AlarmId::new(15, 3),
                smu::AlarmReaction::Reset,
            ).unwrap();
        }}
        assert_eq!(mock_mmio::read_volatile(smu::tc4xx::SMU_KEYS as *const u32), 0);
        let (cf0, cf1, cf2) = smu::tc4xx::ag_cf_addrs(15).unwrap();
        assert_eq!(mock_mmio::read_volatile(cf0 as *const u32) & (1 << 3), 0);
        assert_eq!(mock_mmio::read_volatile(cf1 as *const u32) & (1 << 3), 1 << 3);
        assert_eq!(mock_mmio::read_volatile(cf2 as *const u32) & (1 << 3), 1 << 3);
    }}

    // 4. Verify TriCore MTU SRAM ECC init, MBIST pass/fail, and bring-up status hooks.
    unsafe {{
        let pspr_mstatus = (mtu::tc3xx::mc_base_addr(mtu::tc3xx::ssh::CPU0_PSPR).unwrap()
            + mtu::tc3xx::MC_OFFSET_MSTATUS) as *mut u16;
        let dlmu_mstatus = (mtu::tc3xx::mc_base_addr(mtu::tc3xx::ssh::CPU0_DLMU).unwrap()
            + mtu::tc3xx::MC_OFFSET_MSTATUS) as *mut u16;
        mock_mmio::write_volatile(pspr_mstatus, mtu::MSTATUS_DONE);
        mock_mmio::write_volatile(dlmu_mstatus, mtu::MSTATUS_DONE);

        bringup::_rustauto_sram_ecc_init();
        assert_eq!(bringup::sram_ecc_init_status(), bringup::SafetyInitStatus::Ok);
        assert_eq!(LAST_FAIL_CODE.load(Ordering::SeqCst), 0);

        // Warm-reset: stale Ok in SRAM_ECC_INIT_STATUS must be reset to NotRun before MTU MMIO.
        mock_mmio::ECC_STATUS_ON_FIRST_MMIO.with(|s| *s.borrow_mut() = None);
        mock_mmio::CAPTURE_ECC_STATUS.with(|f| *f.borrow_mut() = true);
        bringup::_rustauto_sram_ecc_init();
        mock_mmio::CAPTURE_ECC_STATUS.with(|f| *f.borrow_mut() = false);
        assert_eq!(
            mock_mmio::ECC_STATUS_ON_FIRST_MMIO.with(|s| *s.borrow()),
            Some(bringup::SafetyInitStatus::NotRun)
        );
        assert_eq!(bringup::sram_ecc_init_status(), bringup::SafetyInitStatus::Ok);

        // First run MBIST to Ok, then verify warm-reset clears stale Ok to NotRun before MTU MMIO.
        bringup::_rustauto_mbist_init();
        assert_eq!(bringup::mbist_init_status(), bringup::SafetyInitStatus::Ok);

        // Simulate MBIST fault on DLMU0 and confirm status was reset to NotRun on entry.
        mock_mmio::write_volatile(dlmu_mstatus, mtu::MSTATUS_DONE | mtu::MSTATUS_FAIL);
        mock_mmio::MBIST_STATUS_ON_FIRST_MMIO.with(|s| *s.borrow_mut() = None);
        mock_mmio::CAPTURE_MBIST_STATUS.with(|f| *f.borrow_mut() = true);
        bringup::_rustauto_mbist_init();
        mock_mmio::CAPTURE_MBIST_STATUS.with(|f| *f.borrow_mut() = false);
        assert_eq!(
            mock_mmio::MBIST_STATUS_ON_FIRST_MMIO.with(|s| *s.borrow()),
            Some(bringup::SafetyInitStatus::NotRun)
        );
        assert_eq!(bringup::mbist_init_status(), bringup::SafetyInitStatus::FaultDetected);
        assert_eq!(
            LAST_FAIL_CODE.load(Ordering::SeqCst),
            bringup::SafetyInitStatus::FaultDetected.as_code()
        );
    }}
}}
"#
    );
    fs::write(&main_rs, driver).expect("write tc main.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-sram-ecc\"",
            "--cfg",
            "feature=\"bringup-mbist\"",
            "--cfg",
            "feature=\"bringup-cache-default\"",
            "-o",
        ])
        .arg(&exe)
        .arg(&main_rs)
        .output()
        .expect("compile tc safety behavioral test");
    assert!(
        compile.status.success(),
        "failed to compile tc safety behavioral test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe)
        .output()
        .expect("run tc safety behavioral test");
    assert!(
        run.status.success(),
        "tc safety behavioral test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_mpu_ecm_and_bringup_behavioral_tests() {
    let root = repo_root();
    let rh_lib = fs::read_to_string(root.join("crates/rustauto-rh850/src/lib.rs"))
        .expect("read rh850 lib.rs");
    let sr_mod = extract_mod_block(&rh_lib, "pub mod sr {");

    let tmp = PrivateTempDir::new("rh850_safety_behavior").expect("create temp dir");
    for name in ["clock.rs", "mpu.rs", "ecm.rs", "bringup.rs"] {
        let raw = fs::read_to_string(root.join("crates/rustauto-rh850/src").join(name))
            .expect("read rh850 module");
        let patched = patch_volatile_imports(&raw);
        fs::write(tmp.path().join(name), patched).expect("write patched rh850 module");
    }

    let main_rs = tmp.path().join("main.rs");
    let exe = tmp.path().join("rh850_safety_behavior_bin");
    let driver = format!(
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{{AtomicU32, Ordering}};

#[inline(always)]
pub const fn pack_sr(reg: (u8, u8)) -> u16 {{
    ((reg.1 as u16) << 8) | (reg.0 as u16)
}}

{sr_mod}

pub fn syncm() {{}}
pub fn syncp() {{}}
pub fn synci() {{}}
pub unsafe fn disable_and_save() -> u32 {{
    0
}}
pub unsafe fn restore(_prev: u32) {{}}

thread_local! {{
    static SRS: RefCell<BTreeMap<u16, u32>> = RefCell::new(BTreeMap::new());
}}

pub unsafe fn read_sr<const REG: u16>() -> u32 {{
    SRS.with(|s| *s.borrow().get(&REG).unwrap_or(&0))
}}

pub unsafe fn write_sr<const REG: u16>(val: u32) {{
    SRS.with(|s| {{
        s.borrow_mut().insert(REG, val);
    }});
}}

mod mock_mmio {{
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    thread_local! {{
        pub static REGS32: RefCell<BTreeMap<usize, u32>> = RefCell::new(BTreeMap::new());
        pub static WRITES32: RefCell<BTreeMap<usize, Vec<u32>>> = RefCell::new(BTreeMap::new());
        pub static CAPTURE_SAFETY_STATUS: RefCell<bool> = RefCell::new(false);
        pub static STATUS_ON_FIRST_ECM_MMIO: RefCell<Option<(crate::bringup::SafetyInitStatus, crate::bringup::SafetyInitStatus)>> = RefCell::new(None);
    }}

    fn maybe_capture_status() {{
        CAPTURE_SAFETY_STATUS.with(|flag| {{
            if *flag.borrow() {{
                STATUS_ON_FIRST_ECM_MMIO.with(|slot| {{
                    if slot.borrow().is_none() {{
                        *slot.borrow_mut() = Some((
                            crate::bringup::ecm_init_status(),
                            crate::bringup::mpu_init_status(),
                        ));
                    }}
                }});
            }}
        }});
    }}

    pub unsafe fn read_volatile(ptr: *const u32) -> u32 {{
        maybe_capture_status();
        REGS32.with(|r| *r.borrow().get(&(ptr as usize)).unwrap_or(&0))
    }}

    pub unsafe fn write_volatile(ptr: *mut u32, val: u32) {{
        maybe_capture_status();
        REGS32.with(|r| {{ r.borrow_mut().insert(ptr as usize, val); }});
        WRITES32.with(|w| {{ w.borrow_mut().entry(ptr as usize).or_default().push(val); }});
    }}
}}

pub mod bringup;
pub mod clock;
pub mod ecm;
pub mod mpu;

static LAST_FAIL_CODE: AtomicU32 = AtomicU32::new(0);
static FAIL_CALL_COUNT: AtomicU32 = AtomicU32::new(0);

thread_local! {{
    static BOARD_REGIONS: RefCell<Vec<mpu::MpuRegion>> = RefCell::new(Vec::new());
    static MPU_STATUS_IN_REGION_HOOK: RefCell<Option<bringup::SafetyInitStatus>> = RefCell::new(None);
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_safety_init_failed(code: u32) {{
    LAST_FAIL_CODE.store(code, Ordering::SeqCst);
    FAIL_CALL_COUNT.fetch_add(1, Ordering::SeqCst);
}}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_mpu_board_regions(out_ptr: *mut *const mpu::MpuRegion) -> usize {{
    MPU_STATUS_IN_REGION_HOOK.with(|slot| {{
        *slot.borrow_mut() = Some(bringup::mpu_init_status());
    }});
    BOARD_REGIONS.with(|regions| {{
        let r = regions.borrow();
        if r.is_empty() {{
            0
        }} else {{
            unsafe {{
                *out_ptr = r.as_ptr();
            }}
            r.len()
        }}
    }})
}}

fn main() {{
    // 1. Verify RH850 G4MH MPU system register descriptors and region encoding.
    assert_eq!(sr::MPM, (0, 5));
    assert_eq!(sr::MPRC, (1, 5));
    assert_eq!(sr::MPIDX, (16, 5));
    assert_eq!(sr::MPLAN, (20, 5));
    assert_eq!(sr::MPUAN, (21, 5));
    assert_eq!(sr::MPATN, (22, 5));

    let attrs = mpu::MpuAttributes::USER_RW;
    let encoded = attrs.encode();
    assert_eq!(mpu::MpuAttributes::from_raw(encoded), attrs);
    assert_ne!(encoded & mpu::MPAT_E_MASK, 0);
    assert_eq!(encoded & mpu::MPAT_UX_MASK, 0);

    let bad_align = mpu::MpuRegion::from_inclusive_word_bounds(0xFE00_0002, 0xFE00_1000, attrs);
    assert_eq!(bad_align.validate(), Err(mpu::MpuError::InvalidRange));
    let bad_order = mpu::MpuRegion::from_inclusive_word_bounds(0xFE00_2000, 0xFE00_1000, attrs);
    assert_eq!(bad_order.validate(), Err(mpu::MpuError::InvalidRange));

    // Verify half-open [start, end_exclusive) constructor and inclusive word conversion.
    let good = mpu::MpuRegion::from_half_open(0xFE00_0000, 0xFE06_0000, attrs).unwrap();
    assert_eq!(good.lower, 0xFE00_0000);
    assert_eq!(good.upper, 0xFE05_FFFC);
    assert_eq!(good.validate(), Ok(()));
    assert_eq!(
        mpu::MpuRegion::from_half_open(0xFE00_0000, 0xFE00_0000, attrs),
        Err(mpu::MpuError::InvalidRange)
    );
    assert_eq!(
        mpu::MpuRegion::from_half_open(0xFE00_2000, 0xFE00_1000, attrs),
        Err(mpu::MpuError::InvalidRange)
    );
    assert_eq!(
        mpu::MpuRegion::from_half_open(0xFE00_0002, 0xFE06_0000, attrs),
        Err(mpu::MpuError::InvalidRange)
    );
    assert_eq!(
        mpu::MpuRegion::from_half_open(0xFE00_0000, 0xFE06_0002, attrs),
        Err(mpu::MpuError::InvalidRange)
    );

    unsafe {{
        mpu::configure_region(3, &good).unwrap();
        assert_eq!(mpu::configure_region(32, &good), Err(mpu::MpuError::InvalidChannel));
        assert_eq!(read_sr::<{{ sr::id::MPIDX }}>(), 3);
        assert_eq!(read_sr::<{{ sr::id::MPLAN }}>(), 0xFE00_0000);
        assert_eq!(read_sr::<{{ sr::id::MPUAN }}>(), 0xFE05_FFFC);
        assert_eq!(read_sr::<{{ sr::id::MPATN }}>(), encoded);
        assert_eq!(mpu::read_mprc(), 1 << 3);

        // Configure channel 5 enabled, then disable channel 3 via disabled region and channel 5 via disable_region.
        mpu::configure_region(5, &good).unwrap();
        assert_eq!(mpu::read_mprc(), (1 << 3) | (1 << 5));
        mpu::configure_region(3, &mpu::MpuRegion::DISABLED).unwrap();
        assert_eq!(mpu::read_mprc(), 1 << 5);
        mpu::disable_region(5).unwrap();
        assert_eq!(mpu::read_mprc(), 0);

        mpu::enable(true);
        assert!(mpu::is_enabled());
        assert_eq!(
            read_sr::<{{ sr::id::MPM }}>() & (mpu::MPM_MPE_MASK | mpu::MPM_SVP_MASK),
            mpu::MPM_MPE_MASK | mpu::MPM_SVP_MASK
        );
        mpu::disable();
        assert!(!mpu::is_enabled());
    }}

    // 2. Verify RH850/U2x ECM fault reaction routing, KCPROT guard, and status/error pin.
    assert_eq!(ecm::source_bank_and_mask(0), Ok((0, 1)));
    assert_eq!(ecm::source_bank_and_mask(35), Ok((1, 1 << 3)));
    assert_eq!(ecm::source_bank_and_mask(128), Err(ecm::EcmError::InvalidSource));

    unsafe {{
        ecm::configure_fault_reaction(35, ecm::FaultReaction::INTERNAL_RESET).unwrap();
        let kcprot_writes = mock_mmio::WRITES32.with(|w| {{
            w.borrow().get(&ecm::ECM_KCPROT).cloned().unwrap_or_default()
        }});
        assert_eq!(kcprot_writes[0], ecm::ECMKCPROT_ENABLE_WRITE);
        assert_eq!(*kcprot_writes.last().unwrap(), ecm::ECMKCPROT_DISABLE_WRITE);
        assert_eq!(
            mock_mmio::read_volatile((ecm::ECM_IRCFG0 + 4) as *const u32) & (1 << 3),
            1 << 3
        );
        assert_eq!(
            mock_mmio::read_volatile((ecm::ECM_MICFG0 + 4) as *const u32) & (1 << 3),
            0
        );

        // 3. Verify _rustauto_safety_init rejects zero board regions, leaves MPU disabled,
        //    records InvalidConfig, and invokes _rustauto_safety_init_failed.
        mock_mmio::write_volatile(ecm::ECM_ESTS as *mut u32, 0);
        LAST_FAIL_CODE.store(0, Ordering::SeqCst);
        FAIL_CALL_COUNT.store(0, Ordering::SeqCst);
        BOARD_REGIONS.with(|r| r.borrow_mut().clear());
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::ecm_init_status(), bringup::SafetyInitStatus::Ok);
        assert_eq!(bringup::mpu_init_status(), bringup::SafetyInitStatus::InvalidConfig);
        assert!(!mpu::is_enabled());
        assert_eq!(
            LAST_FAIL_CODE.load(Ordering::SeqCst),
            bringup::SafetyInitStatus::InvalidConfig.as_code()
        );
        assert_eq!(FAIL_CALL_COUNT.load(Ordering::SeqCst), 1);

        // All-disabled regions must also be rejected without enabling the MPU.
        BOARD_REGIONS.with(|r| *r.borrow_mut() = vec![mpu::MpuRegion::DISABLED]);
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::mpu_init_status(), bringup::SafetyInitStatus::InvalidConfig);
        assert!(!mpu::is_enabled());
        assert_eq!(FAIL_CALL_COUNT.load(Ordering::SeqCst), 2);

        // Invalid region bounds must be rejected without enabling the MPU.
        BOARD_REGIONS.with(|r| *r.borrow_mut() = vec![bad_align]);
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::mpu_init_status(), bringup::SafetyInitStatus::InvalidConfig);
        assert!(!mpu::is_enabled());
        assert_eq!(FAIL_CALL_COUNT.load(Ordering::SeqCst), 3);

        // 4. Verify _rustauto_safety_init configures valid board regions, sets MPRC, and enables MPU.
        let code_region = mpu::MpuRegion::from_half_open(
            0x0000_0000,
            0x0020_0000,
            mpu::MpuAttributes::SUPERVISOR_RWX,
        ).unwrap();
        let ram_region = mpu::MpuRegion::from_half_open(
            0xFE00_0000,
            0xFE06_0000,
            mpu::MpuAttributes::USER_RW,
        ).unwrap();
        BOARD_REGIONS.with(|r| *r.borrow_mut() = vec![code_region, ram_region]);
        LAST_FAIL_CODE.store(0, Ordering::SeqCst);
        FAIL_CALL_COUNT.store(0, Ordering::SeqCst);
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::ecm_init_status(), bringup::SafetyInitStatus::Ok);
        assert_eq!(bringup::mpu_init_status(), bringup::SafetyInitStatus::Ok);
        assert!(mpu::is_enabled());
        assert_eq!(mpu::read_mprc(), (1 << 0) | (1 << 1));
        assert_eq!(LAST_FAIL_CODE.load(Ordering::SeqCst), 0);
        assert_eq!(FAIL_CALL_COUNT.load(Ordering::SeqCst), 0);

        // 5. Warm-reset: stale Ok in ECM_INIT_STATUS & MPU_INIT_STATUS must be reset to NotRun
        //    on entry before ECM MMIO or board region query runs.
        mock_mmio::STATUS_ON_FIRST_ECM_MMIO.with(|s| *s.borrow_mut() = None);
        MPU_STATUS_IN_REGION_HOOK.with(|s| *s.borrow_mut() = None);
        mock_mmio::CAPTURE_SAFETY_STATUS.with(|f| *f.borrow_mut() = true);
        bringup::_rustauto_safety_init();
        mock_mmio::CAPTURE_SAFETY_STATUS.with(|f| *f.borrow_mut() = false);
        assert_eq!(
            mock_mmio::STATUS_ON_FIRST_ECM_MMIO.with(|s| *s.borrow()),
            Some((
                bringup::SafetyInitStatus::NotRun,
                bringup::SafetyInitStatus::NotRun,
            ))
        );
        assert_eq!(
            MPU_STATUS_IN_REGION_HOOK.with(|s| *s.borrow()),
            Some(bringup::SafetyInitStatus::NotRun)
        );

        // 6. Simulate persistent error pin -> ErrorPinActive and failure callback invoked.
        mock_mmio::write_volatile(ecm::ECM_ESTS as *mut u32, ecm::ESTS_ERROR_PIN_ACTIVE_MASK);
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::ecm_init_status(), bringup::SafetyInitStatus::ErrorPinActive);
        assert_eq!(
            LAST_FAIL_CODE.load(Ordering::SeqCst),
            bringup::SafetyInitStatus::ErrorPinActive.as_code()
        );
    }}
}}
"#
    );
    fs::write(&main_rs, driver).expect("write rh850 main.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-ecm-default\"",
            "--cfg",
            "feature=\"bringup-mpu-default\"",
            "-o",
        ])
        .arg(&exe)
        .arg(&main_rs)
        .output()
        .expect("compile rh850 safety behavioral test");
    assert!(
        compile.status.success(),
        "failed to compile rh850 safety behavioral test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe)
        .output()
        .expect("run rh850 safety behavioral test");
    assert!(
        run.status.success(),
        "rh850 safety behavioral test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn tricore_smp_sync_barrier_unit_tests_pass_on_host() {
    let root = repo_root();
    let smp_path = root.join("crates/rustauto-tricore/src/smp.rs");

    let tmp = PrivateTempDir::new("rustauto_tricore_smp_unit").expect("create temp dir");
    let harness_src = tmp.path().join("harness.rs");
    let harness_bin = tmp.path().join("harness_bin");

    let code = format!(
        r#"
#![deny(missing_docs)]
//! Host test harness for rustauto-tricore::smp::SyncBarrier.

use std::sync::atomic::{{AtomicU32, Ordering}};

static DSYNC_CALLS: AtomicU32 = AtomicU32::new(0);

/// Host stub for TriCore `dsync`.
pub fn dsync() {{
    DSYNC_CALLS.fetch_add(1, Ordering::Relaxed);
    std::sync::atomic::fence(Ordering::SeqCst);
}}

/// Host stub for TriCore `isync`.
pub fn isync() {{}}

#[path = {smp:?}]
pub mod smp;

#[cfg(test)]
mod concurrent_tests {{
    use std::sync::Arc;
    use std::thread;

    use crate::DSYNC_CALLS;
    use crate::smp::{{CoreId, MASK_ALL_CORES, SyncBarrier}};
    use std::sync::atomic::Ordering;

    #[test]
    fn six_core_concurrent_rendezvous_succeeds_and_issues_dsync() {{
        let barrier = Arc::new(SyncBarrier::new());
        let before = DSYNC_CALLS.load(Ordering::Relaxed);
        let cores = [
            CoreId::Cpu0,
            CoreId::Cpu1,
            CoreId::Cpu2,
            CoreId::Cpu3,
            CoreId::Cpu4,
            CoreId::Cpu5,
        ];
        let handles: Vec<_> = cores
            .into_iter()
            .map(|core| {{
                let b = Arc::clone(&barrier);
                thread::spawn(move || b.arrive_and_wait(core, MASK_ALL_CORES))
            }})
            .collect();
        for handle in handles {{
            assert_eq!(handle.join().expect("thread panicked"), Ok(()));
        }}
        assert_eq!(barrier.arrived_mask(), MASK_ALL_CORES);
        assert!(DSYNC_CALLS.load(Ordering::Relaxed) > before);
    }}
}}
"#,
        smp = smp_path.display().to_string(),
    );
    fs::write(&harness_src, code).expect("write TriCore SMP harness");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings", "-o"])
        .arg(&harness_bin)
        .arg(&harness_src)
        .output()
        .expect("compile TriCore SMP harness");
    assert!(
        compile.status.success(),
        "failed to compile TriCore SMP harness:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&harness_bin)
        .output()
        .expect("run TriCore SMP harness");
    assert!(
        run.status.success(),
        "TriCore SMP unit tests failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_smp_sync_barrier_unit_tests_pass_on_host() {
    let root = repo_root();
    let smp_path = root.join("crates/rustauto-rh850/src/smp.rs");

    let tmp = PrivateTempDir::new("rustauto_rh850_smp_unit").expect("create temp dir");
    let harness_src = tmp.path().join("harness.rs");
    let harness_bin = tmp.path().join("harness_bin");

    let code = format!(
        r#"
#![deny(missing_docs)]
//! Host test harness for rustauto-rh850::smp::SyncBarrier.

use std::sync::atomic::{{AtomicU32, Ordering}};

static SYNCM_CALLS: AtomicU32 = AtomicU32::new(0);
static SNOOZE_CALLS: AtomicU32 = AtomicU32::new(0);

/// Host stub for RH850 `sr` descriptors.
pub mod sr {{
    /// Packed descriptors.
    pub mod id {{
        /// PEID descriptor.
        pub const PEID: u16 = 0x0200;
    }}
}}

/// Host stub for RH850 `read_sr`.
///
/// # Safety
/// Stubbed for host tests.
pub unsafe fn read_sr<const REG: u16>() -> u32 {{
    0
}}

/// Host stub for RH850 `syncm`.
pub fn syncm() {{
    SYNCM_CALLS.fetch_add(1, Ordering::Relaxed);
    std::sync::atomic::fence(Ordering::SeqCst);
}}

/// Host stub for RH850 `syncp`.
pub fn syncp() {{}}

/// Host stub for RH850 `snooze`.
///
/// # Safety
/// Stubbed for host tests.
pub unsafe fn snooze() {{
    SNOOZE_CALLS.fetch_add(1, Ordering::Relaxed);
    core::hint::spin_loop();
}}

/// Host stub for RH850 `disable_and_save`.
///
/// # Safety
/// Stubbed for host tests.
pub unsafe fn disable_and_save() -> u32 {{
    0
}}

/// Host stub for RH850 `restore`.
///
/// # Safety
/// Stubbed for host tests.
pub unsafe fn restore(_prev: u32) {{}}

#[path = {smp:?}]
pub mod smp;

#[cfg(test)]
mod concurrent_tests {{
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::thread;

    use crate::{{SNOOZE_CALLS, SYNCM_CALLS}};
    use crate::smp::{{BarrierError, MASK_ALL_PES, MASK_PE0, MASK_PE1, PeId, SyncBarrier}};

    #[test]
    fn four_pe_concurrent_rendezvous_succeeds_and_issues_syncm_and_snooze() {{
        let barrier = Arc::new(SyncBarrier::new());
        let syncm_before = SYNCM_CALLS.load(Ordering::Relaxed);
        let pes = [PeId::Pe0, PeId::Pe1, PeId::Pe2, PeId::Pe3];
        let handles: Vec<_> = pes
            .into_iter()
            .map(|pe| {{
                let b = Arc::clone(&barrier);
                thread::spawn(move || b.arrive_and_wait(pe, MASK_ALL_PES))
            }})
            .collect();
        for handle in handles {{
            assert_eq!(handle.join().expect("thread panicked"), Ok(()));
        }}
        assert_eq!(barrier.arrived_mask(), MASK_ALL_PES);
        assert!(SYNCM_CALLS.load(Ordering::Relaxed) > syncm_before);

        // Verify snooze is issued while spinning on a timed-out barrier.
        let snooze_before = SNOOZE_CALLS.load(Ordering::Relaxed);
        let stalled = SyncBarrier::new();
        assert_eq!(
            stalled.wait_with_timeout(PeId::Pe0, MASK_PE0 | MASK_PE1, 5),
            Err(BarrierError::Timeout {{
                missing_mask: MASK_PE1,
            }})
        );
        assert!(SNOOZE_CALLS.load(Ordering::Relaxed) >= snooze_before + 5);
    }}
}}
"#,
        smp = smp_path.display().to_string(),
    );
    fs::write(&harness_src, code).expect("write RH850 SMP harness");

    let compile = Command::new("rustc")
        .args(["--edition=2024", "--test", "-D", "warnings", "-o"])
        .arg(&harness_bin)
        .arg(&harness_src)
        .output()
        .expect("compile RH850 SMP harness");
    assert!(
        compile.status.success(),
        "failed to compile RH850 SMP harness:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&harness_bin)
        .output()
        .expect("run RH850 SMP harness");
    assert!(
        run.status.success(),
        "RH850 SMP unit tests failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
