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

#[test]
fn hal_register_guards_compile_nostd_deny_docs_and_reject_send_sync() {
    let root = repo_root();
    let has_clippy = has_clippy_driver();

    let tc_endinit = fs::read_to_string(root.join("crates/rustauto-tricore/src/endinit.rs"))
        .expect("read tricore endinit.rs");
    let tc_clock = fs::read_to_string(root.join("crates/rustauto-tricore/src/clock.rs"))
        .expect("read tricore clock.rs");
    let tc_mtu = fs::read_to_string(root.join("crates/rustauto-tricore/src/mtu.rs"))
        .expect("read tricore mtu.rs");
    let tc_smu = fs::read_to_string(root.join("crates/rustauto-tricore/src/smu.rs"))
        .expect("read tricore smu.rs");
    let tc_watchdog = fs::read_to_string(root.join("crates/rustauto-tricore/src/watchdog.rs"))
        .expect("read tricore watchdog.rs");
    let tc_bringup = fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs"))
        .expect("read tricore bringup.rs");

    let rh_clock = fs::read_to_string(root.join("crates/rustauto-rh850/src/clock.rs"))
        .expect("read rh850 clock.rs");
    let rh_bringup = fs::read_to_string(root.join("crates/rustauto-rh850/src/bringup.rs"))
        .expect("read rh850 bringup.rs");

    // 1. Verify TriCore endinit + clock + bringup compile cleanly under #![no_std]
    //    and #![deny(missing_docs)] / #![deny(clippy::missing_safety_doc)].
    {
        let tmp = PrivateTempDir::new("rustauto_tc_guards_nostd").expect("create temp dir");
        fs::write(tmp.path().join("endinit.rs"), &tc_endinit).expect("write endinit.rs");
        fs::write(tmp.path().join("clock.rs"), &tc_clock).expect("write clock.rs");
        fs::write(tmp.path().join("mtu.rs"), &tc_mtu).expect("write mtu.rs");
        fs::write(tmp.path().join("smu.rs"), &tc_smu).expect("write smu.rs");
        fs::write(tmp.path().join("watchdog.rs"), &tc_watchdog).expect("write watchdog.rs");
        fs::write(tmp.path().join("bringup.rs"), &tc_bringup).expect("write bringup.rs");
        let lib_rs = tmp.path().join("lib.rs");
        fs::write(
            &lib_rs,
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Host compile harness for TriCore endinit, clock, mtu, smu, watchdog, and bringup.\n\
             /// Mock dsync.\n\
             #[inline(always)] pub fn dsync() {}\n\
             /// Mock isync.\n\
             #[inline(always)] pub fn isync() {}\n\
             pub mod clock;\n\
             pub mod endinit;\n\
             pub mod mtu;\n\
             pub mod smu;\n\
             pub mod watchdog;\n\
             pub mod bringup;\n",
        )
        .expect("write tc lib.rs");

        let rlib = tmp.path().join("libtc_guards.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=tc_guards",
                "--crate-type=lib",
                "--cfg",
                "feature=\"bringup-clock-default\"",
                "--cfg",
                "feature=\"bringup-disable-watchdog\"",
                "--check-cfg",
                "cfg(test)",
                "--check-cfg",
                "cfg(feature, values(\"bringup-clock-default\", \"bringup-disable-watchdog\", \"bringup-release-cpu1\", \"bringup-release-all-cores\", \"bringup-sram-ecc\", \"bringup-mbist\", \"bringup-cache-default\"))",
                "--check-cfg",
                "cfg(target_feature, values(\"tc18\"))",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("run rustc on tc guards");
        assert!(
            out.status.success(),
            "TriCore endinit/clock/mtu/smu/watchdog/bringup failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=tc_guards",
                    "--crate-type=lib",
                    "--cfg",
                    "feature=\"bringup-clock-default\"",
                    "--cfg",
                    "feature=\"bringup-disable-watchdog\"",
                    "--check-cfg",
                    "cfg(test)",
                    "--check-cfg",
                    "cfg(feature, values(\"bringup-clock-default\", \"bringup-disable-watchdog\", \"bringup-release-cpu1\", \"bringup-release-all-cores\", \"bringup-sram-ecc\", \"bringup-mbist\", \"bringup-cache-default\"))",
                    "--check-cfg",
                    "cfg(target_feature, values(\"tc18\"))",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy-driver on tc guards");
            assert!(
                clippy.status.success(),
                "TriCore endinit/clock/bringup failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }

        // Verify CpuEndinitGuard, SafetyEndinitGuard, and ProtConfigGuard are !Send and !Sync.
        for (guard_path, trait_name) in [
            ("endinit::tc3xx::CpuEndinitGuard", "Send"),
            ("endinit::tc3xx::CpuEndinitGuard", "Sync"),
            ("endinit::tc3xx::SafetyEndinitGuard", "Send"),
            ("endinit::tc3xx::SafetyEndinitGuard", "Sync"),
            ("endinit::tc4xx::ProtConfigGuard", "Send"),
            ("endinit::tc4xx::ProtConfigGuard", "Sync"),
        ] {
            let check_rs = tmp.path().join(format!(
                "check_{}_{}.rs",
                guard_path.replace("::", "_"),
                trait_name
            ));
            let check_out = tmp.path().join("libcheck.rlib");
            fs::write(
                &check_rs,
                format!(
                    "#![no_std]\n\
                     pub fn dsync() {{}}\n\
                     pub fn isync() {{}}\n\
                     pub mod endinit;\n\
                     fn assert_trait<T: {trait_name}>() {{}}\n\
                     pub fn check() {{ assert_trait::<{guard_path}>(); }}\n"
                ),
            )
            .expect("write trait check");
            let res = Command::new("rustc")
                .args(["--edition=2024", "--crate-type=lib", "-o"])
                .arg(&check_out)
                .arg(&check_rs)
                .output()
                .expect("run rustc trait check");
            assert!(
                !res.status.success(),
                "{guard_path} must NOT implement {trait_name}"
            );
            let stderr = String::from_utf8_lossy(&res.stderr);
            assert!(
                stderr.contains(trait_name),
                "{guard_path} !{trait_name} check failed for unexpected reason:\n{stderr}"
            );
        }
    }

    // 2. Verify RH850 clock + bringup compile cleanly under #![no_std] and reject Send/Sync.
    {
        let tmp = PrivateTempDir::new("rustauto_rh_guards_nostd").expect("create temp dir");
        fs::write(tmp.path().join("clock.rs"), &rh_clock).expect("write rh clock.rs");
        fs::write(tmp.path().join("bringup.rs"), &rh_bringup).expect("write rh bringup.rs");
        let lib_rs = tmp.path().join("lib.rs");
        fs::write(
            &lib_rs,
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Host compile harness for RH850 clock and bringup.\n\
             /// Mock syncm.\n\
             #[inline(always)] pub fn syncm() {}\n\
             /// Mock syncp.\n\
             #[inline(always)] pub fn syncp() {}\n\
             pub mod clock;\n\
             pub mod bringup;\n",
        )
        .expect("write rh lib.rs");

        let rlib = tmp.path().join("librh_guards.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=rh_guards",
                "--crate-type=lib",
                "--cfg",
                "feature=\"bringup-clock-default\"",
                "--check-cfg",
                "cfg(test)",
                "--check-cfg",
                "cfg(feature, values(\"bringup-clock-default\", \"bringup-watchdog\", \"bringup-release-pe1\", \"bringup-release-all-pes\", \"bringup-ecm-default\", \"bringup-mpu-default\"))",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("run rustc on rh guards");
        assert!(
            out.status.success(),
            "RH850 clock/bringup failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=rh_guards",
                    "--crate-type=lib",
                    "--cfg",
                    "feature=\"bringup-clock-default\"",
                    "--check-cfg",
                    "cfg(test)",
                    "--check-cfg",
                    "cfg(feature, values(\"bringup-clock-default\", \"bringup-watchdog\", \"bringup-release-pe1\", \"bringup-release-all-pes\", \"bringup-ecm-default\", \"bringup-mpu-default\"))",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy-driver on rh guards");
            assert!(
                clippy.status.success(),
                "RH850 clock/bringup failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }

        for trait_name in ["Send", "Sync"] {
            let check_rs = tmp.path().join(format!("check_clk_{trait_name}.rs"));
            let check_out = tmp.path().join("libcheck.rlib");
            fs::write(
                &check_rs,
                format!(
                    "#![no_std]\n\
                     pub fn syncm() {{}}\n\
                     pub fn syncp() {{}}\n\
                     pub mod clock;\n\
                     fn assert_trait<T: {trait_name}>() {{}}\n\
                     pub fn check() {{ assert_trait::<clock::ClkWriteGuard>(); }}\n"
                ),
            )
            .expect("write rh trait check");
            let res = Command::new("rustc")
                .args(["--edition=2024", "--crate-type=lib", "-o"])
                .arg(&check_out)
                .arg(&check_rs)
                .output()
                .expect("run rustc rh trait check");
            assert!(
                !res.status.success(),
                "ClkWriteGuard must NOT implement {trait_name}"
            );
            let stderr = String::from_utf8_lossy(&res.stderr);
            assert!(
                stderr.contains(trait_name),
                "ClkWriteGuard !{trait_name} check failed for unexpected reason:\n{stderr}"
            );
        }
    }
}

#[test]
fn tricore_guards_polling_and_clock_timeout_host_runtime() {
    let root = repo_root();
    let tc_endinit = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-tricore/src/endinit.rs"))
            .expect("read tricore endinit.rs"),
    );
    let tc_clock = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-tricore/src/clock.rs"))
            .expect("read tricore clock.rs"),
    );
    let tc_bringup = fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs"))
        .expect("read tricore bringup.rs");

    let tmp = PrivateTempDir::new("rustauto_tc_guards_runtime").expect("create temp dir");
    fs::write(tmp.path().join("endinit.rs"), tc_endinit).expect("write endinit.rs");
    fs::write(tmp.path().join("clock.rs"), tc_clock).expect("write clock.rs");
    fs::write(tmp.path().join("bringup.rs"), tc_bringup).expect("write bringup.rs");

    let main_rs = tmp.path().join("main.rs");
    let exe = tmp.path().join("tc_runtime_test");
    fs::write(
        &main_rs,
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;

pub fn dsync() {}
pub fn isync() {}
pub mod mtu {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MtuError {
        InvalidSshIndex,
        ClockEnableTimeout,
        MbistTimeout,
        MbistFault(u16),
        ProtDenied(crate::endinit::tc4xx::ProtError),
    }
}

mod mock_mmio {
    use super::*;

    #[derive(Default)]
    pub struct MockBank {
        pub regs: BTreeMap<usize, u32>,
        pub writes: BTreeMap<usize, Vec<u32>>,
        pub reads: BTreeMap<usize, u32>,
        /// If set for an address, writes are recorded but do not update the stored value.
        pub frozen_addrs: BTreeMap<usize, u32>,
        /// Optional countdown per address: after `n` reads, apply `new_val`.
        pub clear_after_reads: BTreeMap<usize, (u32, u32)>,
    }

    thread_local! {
        pub static BANK: RefCell<MockBank> = RefCell::new(MockBank::default());
    }

    pub fn reset() {
        BANK.with(|b| *b.borrow_mut() = MockBank::default());
    }

    pub fn set(addr: usize, val: u32) {
        BANK.with(|b| {
            b.borrow_mut().regs.insert(addr, val);
        });
    }

    pub fn get(addr: usize) -> u32 {
        BANK.with(|b| *b.borrow().regs.get(&addr).unwrap_or(&0))
    }

    pub fn freeze(addr: usize, val: u32) {
        BANK.with(|b| {
            let mut bank = b.borrow_mut();
            bank.regs.insert(addr, val);
            bank.frozen_addrs.insert(addr, val);
        });
    }

    pub fn set_transition_after_reads(addr: usize, reads_before_change: u32, new_val: u32) {
        BANK.with(|b| {
            b.borrow_mut()
                .clear_after_reads
                .insert(addr, (reads_before_change, new_val));
        });
    }

    pub fn read_count(addr: usize) -> u32 {
        BANK.with(|b| *b.borrow().reads.get(&addr).unwrap_or(&0))
    }

    pub fn write_count(addr: usize) -> usize {
        BANK.with(|b| b.borrow().writes.get(&addr).map_or(0, Vec::len))
    }

    pub unsafe fn read_volatile(ptr: *const u32) -> u32 {
        let addr = ptr as usize;
        BANK.with(|b| {
            let mut bank = b.borrow_mut();
            let count = bank.reads.entry(addr).or_insert(0);
            *count += 1;
            let cur_count = *count;
            if let Some(&(threshold, new_val)) = bank.clear_after_reads.get(&addr) {
                if cur_count > threshold {
                    bank.regs.insert(addr, new_val);
                }
            }
            if let Some(&v) = bank.frozen_addrs.get(&addr) {
                return v;
            }
            *bank.regs.get(&addr).unwrap_or(&0)
        })
    }

    pub unsafe fn write_volatile(ptr: *mut u32, val: u32) {
        let addr = ptr as usize;
        BANK.with(|b| {
            let mut bank = b.borrow_mut();
            bank.writes.entry(addr).or_default().push(val);
            if !bank.frozen_addrs.contains_key(&addr) {
                bank.regs.insert(addr, val);
            }
        });
    }
}

pub mod clock;
pub mod endinit;
mod bringup;

use std::sync::atomic::{AtomicU32, Ordering};
static CLOCK_FAIL_CODE: AtomicU32 = AtomicU32::new(0);
static CLOCK_FAIL_CALLS: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_clock_init_failed(error_code: u32) {
    CLOCK_FAIL_CODE.store(error_code, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
}

fn main() {
    use endinit::tc3xx::{
        self, CpuEndinitGuard, DEFAULT_TIMEOUT_LOOPS, EndinitError, SCU_WDTSCON0,
        SafetyEndinitGuard, WDTCON0_ENDINIT_MASK, cpu_wdtcon0_addr, try_write_endinit,
        with_cpu_endinit_unlocked, with_safety_endinit_unlocked, write_endinit,
    };
    #[allow(deprecated)]
    use endinit::tc4xx::{
        self, ProtConfigGuard, ProtError, ProtState, SMM_PROTSE, read_state, try_set_state,
        try_with_prot_config, with_prot_config,
    };
    use clock::tc3xx::{
        CCUCON0_CLKSEL_PLL0, CCUCON0_LCK_MASK, CCUCON0_UP_MASK, PERPLLSTAT_LOCK_MASK, SCU_CCUCON0,
        SCU_PERPLLSTAT, SCU_SYSPLLSTAT, SYSPLLSTAT_K2RDY_MASK, SYSPLLSTAT_LOCK_MASK,
        configure_sys_pll,
    };
    use clock::{ClockError, PllConfig};

    // 1. CpuEndinitGuard & with_cpu_endinit_unlocked: normal return + unwinding panic.
    let cpu0_addr = cpu_wdtcon0_addr(0);
    mock_mmio::reset();
    mock_mmio::set(cpu0_addr, WDTCON0_ENDINIT_MASK);
    let val = unsafe {
        with_cpu_endinit_unlocked(0, || {
            assert_eq!(mock_mmio::get(cpu0_addr) & WDTCON0_ENDINIT_MASK, 0);
            77u32
        })
    };
    assert_eq!(val, 77);
    assert_eq!(mock_mmio::get(cpu0_addr) & WDTCON0_ENDINIT_MASK, 1);

    let res = std::panic::catch_unwind(|| unsafe {
        with_cpu_endinit_unlocked(0, || {
            assert_eq!(mock_mmio::get(cpu0_addr) & WDTCON0_ENDINIT_MASK, 0);
            panic!("cpu endinit unwind");
        });
    });
    assert!(res.is_err());
    assert_eq!(
        mock_mmio::get(cpu0_addr) & WDTCON0_ENDINIT_MASK,
        1,
        "CpuEndinitGuard must re-lock ENDINIT on panic"
    );

    // Direct CpuEndinitGuard::unlock_addr with stack mock address.
    let mock_addr = 0x1000_0000usize;
    mock_mmio::set(mock_addr, WDTCON0_ENDINIT_MASK);
    let res = std::panic::catch_unwind(|| unsafe {
        let guard = CpuEndinitGuard::unlock_addr(mock_addr);
        assert_eq!(guard.con0_addr(), mock_addr);
        assert_eq!(mock_mmio::get(mock_addr) & WDTCON0_ENDINIT_MASK, 0);
        panic!("direct cpu guard unwind");
    });
    assert!(res.is_err());
    assert_eq!(mock_mmio::get(mock_addr) & WDTCON0_ENDINIT_MASK, 1);

    // 2. SafetyEndinitGuard & with_safety_endinit_unlocked: normal return + unwinding panic.
    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    let res = std::panic::catch_unwind(|| unsafe {
        with_safety_endinit_unlocked(|| {
            assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 0);
            panic!("safety endinit unwind");
        });
    });
    assert!(res.is_err());
    assert_eq!(
        mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK,
        1,
        "SafetyEndinitGuard must re-lock Safety ENDINIT on panic"
    );

    let res = std::panic::catch_unwind(|| unsafe {
        let _guard = SafetyEndinitGuard::unlock();
        assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 0);
        panic!("direct safety guard unwind");
    });
    assert!(res.is_err());
    assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 1);

    // 3. ProtConfigGuard & with_prot_config (deprecated) + try_with_prot_config.
    mock_mmio::reset();
    mock_mmio::set(SMM_PROTSE, ProtState::Run as u32);
    #[allow(deprecated)]
    let v = unsafe {
        with_prot_config(SMM_PROTSE, || {
            assert_eq!(read_state(SMM_PROTSE), ProtState::Config as u32);
            123u32
        })
    };
    assert_eq!(v, 123);
    assert_eq!(unsafe { read_state(SMM_PROTSE) }, ProtState::Run as u32);

    let v_try = unsafe {
        try_with_prot_config(SMM_PROTSE, || {
            assert_eq!(read_state(SMM_PROTSE), ProtState::Config as u32);
            456u32
        })
    };
    assert_eq!(v_try, Ok(456));
    assert_eq!(unsafe { read_state(SMM_PROTSE) }, ProtState::Run as u32);

    let res = std::panic::catch_unwind(|| unsafe {
        #[allow(deprecated)]
        with_prot_config(SMM_PROTSE, || {
            assert_eq!(read_state(SMM_PROTSE), ProtState::Config as u32);
            panic!("prot config unwind");
        });
    });
    assert!(res.is_err());
    assert_eq!(
        unsafe { read_state(SMM_PROTSE) },
        ProtState::Run as u32,
        "ProtConfigGuard must restore ProtState::Run on panic"
    );

    let res = std::panic::catch_unwind(|| unsafe {
        #[allow(deprecated)]
        let guard = ProtConfigGuard::unlock(SMM_PROTSE);
        assert_eq!(guard.prot_addr(), SMM_PROTSE);
        assert_eq!(read_state(SMM_PROTSE), ProtState::Config as u32);
        panic!("direct prot guard unwind");
    });
    assert!(res.is_err());
    assert_eq!(unsafe { read_state(SMM_PROTSE) }, ProtState::Run as u32);

    // 4. try_write_endinit returns Err(EndinitError::Timeout) when ENDINIT never matches.
    mock_mmio::reset();
    let stuck_addr = 0x2000_0000usize;
    mock_mmio::freeze(stuck_addr, WDTCON0_ENDINIT_MASK); // stuck at 1
    let timeout_res = unsafe { try_write_endinit(stuck_addr, false, 7) };
    assert_eq!(timeout_res, Err(EndinitError::Timeout));
    // 1 initial read of con0 + (7 + 1) polling reads = 9 reads.
    assert_eq!(mock_mmio::read_count(stuck_addr), 9);

    // write_endinit also terminates within DEFAULT_TIMEOUT_LOOPS when stuck.
    mock_mmio::reset();
    mock_mmio::freeze(stuck_addr, WDTCON0_ENDINIT_MASK);
    unsafe { write_endinit(stuck_addr, false) };
    assert_eq!(mock_mmio::read_count(stuck_addr), DEFAULT_TIMEOUT_LOOPS + 2);

    // 4b. Fallible guard constructors return Ok on valid transition and Err when frozen.
    mock_mmio::reset();
    mock_mmio::set(mock_addr, WDTCON0_ENDINIT_MASK);
    {
        let guard = unsafe { CpuEndinitGuard::try_unlock_addr(mock_addr) }
            .expect("CpuEndinitGuard::try_unlock_addr should succeed on writable mock");
        assert_eq!(guard.con0_addr(), mock_addr);
        assert_eq!(mock_mmio::get(mock_addr) & WDTCON0_ENDINIT_MASK, 0);
    }
    assert_eq!(mock_mmio::get(mock_addr) & WDTCON0_ENDINIT_MASK, 1);

    mock_mmio::reset();
    mock_mmio::freeze(stuck_addr, WDTCON0_ENDINIT_MASK);
    assert!(matches!(
        unsafe { CpuEndinitGuard::try_unlock_addr(stuck_addr) },
        Err(EndinitError::Timeout)
    ));
    // Guard was not constructed on Err, so Drop must NOT perform an extra lock write pair.
    assert_eq!(mock_mmio::write_count(stuck_addr), 2);

    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    {
        let guard = unsafe { SafetyEndinitGuard::try_unlock() }
            .expect("SafetyEndinitGuard::try_unlock should succeed on writable mock");
        assert_eq!(guard.con0_addr(), SCU_WDTSCON0);
        assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 0);
    }
    assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 1);

    mock_mmio::reset();
    mock_mmio::freeze(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    assert!(matches!(
        unsafe { SafetyEndinitGuard::try_unlock() },
        Err(EndinitError::Timeout)
    ));
    assert_eq!(mock_mmio::write_count(SCU_WDTSCON0), 2);

    mock_mmio::reset();
    mock_mmio::set(SMM_PROTSE, ProtState::Run as u32);
    {
        let guard = unsafe { ProtConfigGuard::try_unlock(SMM_PROTSE) }
            .expect("ProtConfigGuard::try_unlock should succeed on writable mock");
        assert_eq!(guard.prot_addr(), SMM_PROTSE);
        assert_eq!(unsafe { read_state(SMM_PROTSE) }, ProtState::Config as u32);
    }
    assert_eq!(unsafe { read_state(SMM_PROTSE) }, ProtState::Run as u32);

    mock_mmio::reset();
    mock_mmio::freeze(SMM_PROTSE, ProtState::RunLock as u32);
    assert_eq!(
        unsafe { try_set_state(SMM_PROTSE, ProtState::Config) },
        Err(ProtError::StateTransitionDenied {
            requested: ProtState::Config,
            observed: ProtState::RunLock as u32,
        })
    );
    assert!(matches!(
        unsafe { ProtConfigGuard::try_unlock(SMM_PROTSE) },
        Err(ProtError::StateTransitionDenied {
            requested: ProtState::Config,
            observed,
        }) if observed == ProtState::RunLock as u32
    ));
    // 1 write from try_set_state + 1 write from try_unlock; no Drop lock write on Err.
    assert_eq!(mock_mmio::write_count(SMM_PROTSE), 2);

    // 5. tc3xx::configure_sys_pll returns Err(ClockError::CcuBusyTimeout) and skips writing
    //    SCU_CCUCON0 when CCUCON0_LCK_MASK stays set, while keeping Safety ENDINIT locked.
    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    mock_mmio::set(SCU_SYSPLLSTAT, SYSPLLSTAT_LOCK_MASK | SYSPLLSTAT_K2RDY_MASK);
    let initial_ccu0 = CCUCON0_LCK_MASK | 0x0000_0123;
    mock_mmio::set(SCU_CCUCON0, initial_ccu0);
    let cfg = PllConfig::new(2, 60, 2, 10).with_k2_ramp(2, 0);
    let pll_res = unsafe { configure_sys_pll(&cfg) };
    assert_eq!(pll_res, Err(ClockError::CcuBusyTimeout));
    assert_eq!(
        mock_mmio::write_count(SCU_CCUCON0),
        0,
        "SCU_CCUCON0 must NOT be written after CCUCON0_LCK_MASK timeout"
    );
    assert_eq!(mock_mmio::get(SCU_CCUCON0), initial_ccu0);
    assert_eq!(
        mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK,
        1,
        "Safety ENDINIT must be re-locked after CCUCON0_LCK_MASK timeout"
    );

    // Happy path: CCUCON0_LCK_MASK clears after 3 reads -> writes SCU_CCUCON0 and returns Ok.
    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    mock_mmio::set(SCU_SYSPLLSTAT, SYSPLLSTAT_LOCK_MASK | SYSPLLSTAT_K2RDY_MASK);
    mock_mmio::set(SCU_CCUCON0, CCUCON0_LCK_MASK | 0x0000_0123);
    mock_mmio::set_transition_after_reads(SCU_CCUCON0, 3, 0x0000_0123);
    let pll_ok = unsafe { configure_sys_pll(&cfg) };
    assert_eq!(pll_ok, Ok(()));
    assert_eq!(mock_mmio::write_count(SCU_CCUCON0), 2);
    assert_eq!(
        mock_mmio::get(SCU_CCUCON0),
        cfg.bus_dividers.encode_ccucon0_dividers() | CCUCON0_CLKSEL_PLL0 | CCUCON0_UP_MASK
    );
    assert_eq!(mock_mmio::get(SCU_WDTSCON0) & WDTCON0_ENDINIT_MASK, 1);

    // 6. _rustauto_clock_init invokes strong _rustauto_clock_init_failed override on error.
    //    Use small timeout by keeping SCU_SYSPLLSTAT unlocked (0): DEFAULT_300MHZ_FROM_20MHZ
    //    has 1_000_000 loops which takes <2ms on host.
    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    mock_mmio::set(SCU_SYSPLLSTAT, 0);
    CLOCK_FAIL_CODE.store(0, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        ClockError::LockTimeout.code()
    );

    // And does not call _rustauto_clock_init_failed on success.
    mock_mmio::reset();
    mock_mmio::set(SCU_WDTSCON0, WDTCON0_ENDINIT_MASK);
    mock_mmio::set(SCU_SYSPLLSTAT, SYSPLLSTAT_LOCK_MASK | SYSPLLSTAT_K2RDY_MASK);
    mock_mmio::set(SCU_PERPLLSTAT, PERPLLSTAT_LOCK_MASK);
    mock_mmio::set(SCU_CCUCON0, 0);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 0);
}
"#,
    )
    .expect("write tc main.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-clock-default\"",
            "-C",
            "panic=unwind",
            "-o",
        ])
        .arg(&exe)
        .arg(&main_rs)
        .output()
        .expect("compile tc runtime test");
    assert!(
        compile.status.success(),
        "failed to compile TriCore runtime test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe).output().expect("run tc runtime test");
    assert!(
        run.status.success(),
        "TriCore runtime test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );

    // 7. Also verify the TC4xx (target_feature = "tc18") branch of _rustauto_clock_init.
    let tc4_tmp = PrivateTempDir::new("rustauto_tc4_guards_runtime").expect("create temp dir");
    let tc4_endinit =
        fs::read_to_string(tmp.path().join("endinit.rs")).expect("read patched endinit");
    let tc4_clock = fs::read_to_string(tmp.path().join("clock.rs")).expect("read patched clock");
    let tc4_bringup = fs::read_to_string(tmp.path().join("bringup.rs"))
        .expect("read bringup")
        .replace("target_feature = \"tc18\"", "feature = \"mock-tc18\"");
    fs::write(tc4_tmp.path().join("endinit.rs"), tc4_endinit).expect("write tc4 endinit.rs");
    fs::write(tc4_tmp.path().join("clock.rs"), tc4_clock).expect("write tc4 clock.rs");
    fs::write(tc4_tmp.path().join("bringup.rs"), tc4_bringup).expect("write tc4 bringup.rs");

    let tc4_main = tc4_tmp.path().join("tc4_main.rs");
    let tc4_exe = tc4_tmp.path().join("tc4_runtime_test");
    fs::write(
        &tc4_main,
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

pub fn dsync() {}
pub fn isync() {}
pub mod mtu {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MtuError {
        InvalidSshIndex,
        ClockEnableTimeout,
        MbistTimeout,
        MbistFault(u16),
        ProtDenied(crate::endinit::tc4xx::ProtError),
    }
}

mod mock_mmio {
    use super::*;

    thread_local! {
        pub static REGS: RefCell<BTreeMap<usize, u32>> = const { RefCell::new(BTreeMap::new()) };
    }

    pub fn reset() {
        REGS.with(|r| r.borrow_mut().clear());
    }

    pub fn set(addr: usize, val: u32) {
        REGS.with(|r| {
            r.borrow_mut().insert(addr, val);
        });
    }

    pub unsafe fn read_volatile(ptr: *const u32) -> u32 {
        let addr = ptr as usize;
        REGS.with(|r| *r.borrow().get(&addr).unwrap_or(&0))
    }

    pub unsafe fn write_volatile(ptr: *mut u32, val: u32) {
        let addr = ptr as usize;
        REGS.with(|r| {
            r.borrow_mut().insert(addr, val);
        });
    }
}

pub mod clock;
pub mod endinit;
mod bringup;

static CLOCK_FAIL_CODE: AtomicU32 = AtomicU32::new(0);
static CLOCK_FAIL_CALLS: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_clock_init_failed(error_code: u32) {
    CLOCK_FAIL_CODE.store(error_code, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
}

fn main() {
    use clock::ClockError;
    use clock::tc4xx::{
        CLOCK_PERPLLSTAT, CLOCK_SYSPLLSTAT, PERPLLSTAT_LOCK_MASK, SYSPLLSTAT_K2RDY_MASK,
        SYSPLLSTAT_LOCK_MASK,
    };

    // Unlocked PLL triggers _rustauto_clock_init_failed(LockTimeout).
    mock_mmio::reset();
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        ClockError::LockTimeout.code()
    );

    // Locked PLL succeeds without invoking _rustauto_clock_init_failed.
    mock_mmio::reset();
    mock_mmio::set(CLOCK_SYSPLLSTAT, SYSPLLSTAT_LOCK_MASK | SYSPLLSTAT_K2RDY_MASK);
    mock_mmio::set(CLOCK_PERPLLSTAT, PERPLLSTAT_LOCK_MASK);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 0);

    // TC4xx configure_sys_pll rejects TC4xx-out-of-range FlashWaitConfig before writing FLASH0_FCON.
    mock_mmio::reset();
    let bad_pflash = clock::tc4xx::DEFAULT_400MHZ_FROM_25MHZ
        .with_flash_wait(clock::FlashWaitConfig::new(16, 2));
    assert_eq!(
        unsafe { clock::tc4xx::configure_sys_pll(&bad_pflash) },
        Err(ClockError::InvalidDivider)
    );
    let bad_ecc = clock::tc4xx::DEFAULT_400MHZ_FROM_25MHZ
        .with_flash_wait(clock::FlashWaitConfig::new(7, 4));
    assert_eq!(
        unsafe { clock::tc4xx::configure_sys_pll(&bad_ecc) },
        Err(ClockError::InvalidDivider)
    );
}
"#,
    )
    .expect("write tc4_main.rs");

    let tc4_compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-clock-default\"",
            "--cfg",
            "feature=\"mock-tc18\"",
            "-o",
        ])
        .arg(&tc4_exe)
        .arg(&tc4_main)
        .output()
        .expect("compile tc4 runtime test");
    assert!(
        tc4_compile.status.success(),
        "failed to compile TC4xx runtime test:\n{}",
        String::from_utf8_lossy(&tc4_compile.stderr)
    );

    let tc4_run = Command::new(&tc4_exe)
        .output()
        .expect("run tc4 runtime test");
    assert!(
        tc4_run.status.success(),
        "TC4xx runtime test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&tc4_run.stdout),
        String::from_utf8_lossy(&tc4_run.stderr)
    );
}

#[test]
fn tc4xx_prot_denied_error_propagation_and_try_companions_host_runtime() {
    let root = repo_root();

    // Verify zero #[allow(deprecated)] suppressions remain in migrated TC4xx HAL modules.
    for rel in [
        "crates/rustauto-tricore/src/mtu.rs",
        "crates/rustauto-tricore/src/smu.rs",
        "crates/rustauto-tricore/src/clock.rs",
        "crates/rustauto-tricore/src/watchdog.rs",
    ] {
        let src = fs::read_to_string(root.join(rel)).expect("read tricore module");
        assert!(
            !src.contains("#[allow(deprecated)]"),
            "{rel} must not contain #[allow(deprecated)] suppressions"
        );
    }

    let tmp = PrivateTempDir::new("rustauto_tc4_prot_denied_runtime").expect("create temp dir");
    for name in ["endinit.rs", "clock.rs", "mtu.rs", "smu.rs", "watchdog.rs"] {
        let raw = fs::read_to_string(root.join("crates/rustauto-tricore/src").join(name))
            .expect("read tricore module");
        fs::write(tmp.path().join(name), patch_volatile_imports(&raw))
            .expect("write patched tricore module");
    }
    let tc4_bringup = fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs"))
        .expect("read bringup.rs")
        .replace("target_feature = \"tc18\"", "feature = \"mock-tc18\"");
    fs::write(tmp.path().join("bringup.rs"), tc4_bringup).expect("write bringup.rs");

    let main_rs = tmp.path().join("main.rs");
    let exe = tmp.path().join("tc4_prot_denied_test");
    fs::write(
        &main_rs,
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

pub fn dsync() {}
pub fn isync() {}

mod mock_mmio {
    use super::*;

    #[derive(Default)]
    pub struct MockBank {
        pub regs32: BTreeMap<usize, u32>,
        pub regs16: BTreeMap<usize, u16>,
        pub writes32: BTreeMap<usize, Vec<u32>>,
        pub writes16: BTreeMap<usize, Vec<u16>>,
        pub frozen32: BTreeMap<usize, u32>,
    }

    thread_local! {
        pub static BANK: RefCell<MockBank> = RefCell::new(MockBank::default());
    }

    pub trait MmioWord: Copy {
        fn read_addr(addr: usize) -> Self;
        fn write_addr(addr: usize, val: Self);
    }

    impl MmioWord for u32 {
        fn read_addr(addr: usize) -> Self {
            BANK.with(|b| {
                let bank = b.borrow();
                if let Some(&v) = bank.frozen32.get(&addr) {
                    return v;
                }
                *bank.regs32.get(&addr).unwrap_or(&0)
            })
        }

        fn write_addr(addr: usize, val: Self) {
            BANK.with(|b| {
                let mut bank = b.borrow_mut();
                bank.writes32.entry(addr).or_default().push(val);
                if !bank.frozen32.contains_key(&addr) {
                    bank.regs32.insert(addr, val);
                }
            });
        }
    }

    impl MmioWord for u16 {
        fn read_addr(addr: usize) -> Self {
            BANK.with(|b| *b.borrow().regs16.get(&addr).unwrap_or(&0))
        }

        fn write_addr(addr: usize, val: Self) {
            BANK.with(|b| {
                let mut bank = b.borrow_mut();
                bank.writes16.entry(addr).or_default().push(val);
                bank.regs16.insert(addr, val);
            });
        }
    }

    pub fn reset() {
        BANK.with(|b| *b.borrow_mut() = MockBank::default());
    }

    pub fn set32(addr: usize, val: u32) {
        BANK.with(|b| {
            b.borrow_mut().regs32.insert(addr, val);
        });
    }

    pub fn get32(addr: usize) -> u32 {
        BANK.with(|b| *b.borrow().regs32.get(&addr).unwrap_or(&0))
    }

    pub fn set16(addr: usize, val: u16) {
        BANK.with(|b| {
            b.borrow_mut().regs16.insert(addr, val);
        });
    }

    pub fn freeze32(addr: usize, val: u32) {
        BANK.with(|b| {
            let mut bank = b.borrow_mut();
            bank.regs32.insert(addr, val);
            bank.frozen32.insert(addr, val);
        });
    }

    pub fn write_count32(addr: usize) -> usize {
        BANK.with(|b| b.borrow().writes32.get(&addr).map_or(0, Vec::len))
    }

    pub unsafe fn read_volatile<T: MmioWord>(ptr: *const T) -> T {
        T::read_addr(ptr as usize)
    }

    pub unsafe fn write_volatile<T: MmioWord>(ptr: *mut T, val: T) {
        T::write_addr(ptr as usize, val);
    }
}

pub mod bringup;
pub mod clock;
pub mod endinit;
pub mod mtu;
pub mod smu;
pub mod watchdog;

static CLOCK_FAIL_CODE: AtomicU32 = AtomicU32::new(0);
static CLOCK_FAIL_CALLS: AtomicU32 = AtomicU32::new(0);
static SAFETY_FAIL_CODE: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_clock_init_failed(error_code: u32) {
    CLOCK_FAIL_CODE.store(error_code, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
}

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_safety_bringup_failed(error_code: u32) {
    SAFETY_FAIL_CODE.store(error_code, Ordering::SeqCst);
}

fn main() {
    use endinit::tc4xx::{ProtError, ProtState, SMM_PROTSE, WTU_PROTSE, read_state};

    let denied = ProtError::StateTransitionDenied {
        requested: ProtState::Config,
        observed: ProtState::RunLock as u32,
    };

    // 1. TC4xx Clock: denied SMM_PROTSE returns ClockError::ProtDenied and skips FLASH0_FCON write.
    mock_mmio::reset();
    mock_mmio::freeze32(SMM_PROTSE, ProtState::RunLock as u32);
    let cfg = clock::tc4xx::DEFAULT_400MHZ_FROM_25MHZ;
    assert_eq!(
        unsafe { clock::tc4xx::configure_sys_pll(&cfg) },
        Err(clock::ClockError::ProtDenied)
    );
    assert_eq!(mock_mmio::write_count32(clock::tc4xx::FLASH0_FCON), 0);

    CLOCK_FAIL_CODE.store(0, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        clock::ClockError::ProtDenied.code()
    );
    assert_eq!(
        bringup::clock_init_status(),
        bringup::ClockInitStatus::ProtDenied
    );

    // 2. TC4xx MTU: denied MTU_PROTSE returns MtuError::ProtDenied across all functions.
    mock_mmio::reset();
    mock_mmio::freeze32(mtu::tc4xx::MTU_PROTSE, ProtState::RunLock as u32);
    assert_eq!(
        unsafe { mtu::tc4xx::enable_mtu_clock(10) },
        Err(mtu::MtuError::ProtDenied(denied))
    );
    assert_eq!(mock_mmio::write_count32(mtu::tc4xx::MTU_CLC), 0);

    assert_eq!(
        unsafe { mtu::tc4xx::init_sram_ecc(mtu::tc4xx::ssh::CPU0_PSPR, 10) },
        Err(mtu::MtuError::ProtDenied(denied))
    );
    assert_eq!(mock_mmio::write_count32(mtu::tc4xx::MTU_MEMTEST0), 0);

    assert_eq!(
        unsafe { mtu::tc4xx::run_mbist(mtu::tc4xx::ssh::CPU0_PSPR, 1, 0, 10) },
        Err(mtu::MtuError::ProtDenied(denied))
    );
    assert_eq!(mock_mmio::write_count32(mtu::tc4xx::MTU_MEMTEST0), 0);

    assert_eq!(
        unsafe { mtu::tc4xx::init_core0_srams_ecc(10) },
        Err(mtu::MtuError::ProtDenied(denied))
    );

    SAFETY_FAIL_CODE.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_sram_ecc_init() };
    assert_eq!(
        bringup::sram_ecc_init_status(),
        bringup::SafetyInitStatus::ProtDenied
    );
    assert_eq!(
        SAFETY_FAIL_CODE.load(Ordering::SeqCst),
        bringup::SafetyInitStatus::ProtDenied.as_code()
    );

    // MTU happy path when MTU_PROTSE is writable.
    mock_mmio::reset();
    mock_mmio::set32(mtu::tc4xx::MTU_PROTSE, ProtState::Run as u32);
    let pspr_mstatus = mtu::tc4xx::mc_base_addr(mtu::tc4xx::ssh::CPU0_PSPR).unwrap()
        + mtu::tc4xx::MC_OFFSET_MSTATUS;
    mock_mmio::set16(pspr_mstatus, mtu::MSTATUS_DONE);
    assert_eq!(unsafe { mtu::tc4xx::enable_mtu_clock(10) }, Ok(()));
    assert_eq!(
        unsafe { mtu::tc4xx::init_sram_ecc(mtu::tc4xx::ssh::CPU0_PSPR, 10) },
        Ok(())
    );
    assert!(unsafe { mtu::tc4xx::run_mbist(mtu::tc4xx::ssh::CPU0_PSPR, 1, 0, 10) }.is_ok());
    assert_eq!(
        unsafe { read_state(mtu::tc4xx::MTU_PROTSE) },
        ProtState::Run as u32
    );

    // 3. TC4xx SMU: denied SMU_PROTSE returns SmuError::ProtDenied; void lock_config ignores Err.
    mock_mmio::reset();
    mock_mmio::freeze32(smu::tc4xx::SMU_PROTSE, ProtState::RunLock as u32);
    assert_eq!(
        unsafe { smu::tc4xx::unlock_config() },
        Err(smu::SmuError::ProtDenied(denied))
    );
    assert!(matches!(
        unsafe { smu::tc4xx::SmuConfigGuard::unlock() },
        Err(smu::SmuError::ProtDenied(e)) if e == denied
    ));
    assert_eq!(
        unsafe { smu::tc4xx::try_lock_config() },
        Err(smu::SmuError::ProtDenied(denied))
    );
    assert_eq!(mock_mmio::write_count32(smu::tc4xx::SMU_KEYS), 0);

    // Void lock_config must not panic and must not write SMU_KEYS when PROT is denied.
    unsafe { smu::tc4xx::lock_config() };
    assert_eq!(mock_mmio::write_count32(smu::tc4xx::SMU_KEYS), 0);

    let alarm = smu::AlarmId::new(1, 4);
    assert_eq!(
        unsafe { smu::tc4xx::clear_alarm(alarm) },
        Err(smu::SmuError::ProtDenied(denied))
    );
    let ag1 = smu::tc4xx::ag_status_addr(1).unwrap();
    assert_eq!(mock_mmio::write_count32(ag1), 0);

    assert_eq!(
        unsafe { smu::tc4xx::configure_alarm_reaction(alarm, smu::AlarmReaction::Nmi) },
        Err(smu::SmuError::ProtDenied(denied))
    );
    let (cf0, _, _) = smu::tc4xx::ag_cf_addrs(1).unwrap();
    assert_eq!(mock_mmio::write_count32(cf0), 0);

    // SMU happy path: unlock, try_lock_config, SmuConfigGuard drop, clear_alarm, configure_alarm_reaction.
    mock_mmio::reset();
    mock_mmio::set32(smu::tc4xx::SMU_PROTSE, ProtState::Run as u32);
    assert_eq!(unsafe { smu::tc4xx::unlock_config() }, Ok(()));
    assert_eq!(
        mock_mmio::get32(smu::tc4xx::SMU_KEYS),
        smu::KEYS_CFGLCK_UNLOCK
    );
    assert_eq!(unsafe { smu::tc4xx::try_lock_config() }, Ok(()));
    assert_eq!(mock_mmio::get32(smu::tc4xx::SMU_KEYS), smu::KEYS_CFGLCK_LOCK);
    {
        let _guard = unsafe { smu::tc4xx::SmuConfigGuard::unlock() }.unwrap();
        assert_eq!(
            mock_mmio::get32(smu::tc4xx::SMU_KEYS),
            smu::KEYS_CFGLCK_UNLOCK
        );
        assert_eq!(
            unsafe { smu::tc4xx::configure_alarm_reaction(alarm, smu::AlarmReaction::Nmi) },
            Ok(())
        );
        assert_eq!(unsafe { smu::tc4xx::clear_alarm(alarm) }, Ok(()));
    }
    assert_eq!(mock_mmio::get32(smu::tc4xx::SMU_KEYS), smu::KEYS_CFGLCK_LOCK);
    assert_eq!(
        unsafe { read_state(smu::tc4xx::SMU_PROTSE) },
        ProtState::Run as u32
    );

    // 4. TC4xx Watchdog: denied WTU_PROTSE returns Err from try_* companions; void APIs stay infallible.
    mock_mmio::reset();
    mock_mmio::freeze32(WTU_PROTSE, ProtState::RunLock as u32);
    assert_eq!(
        unsafe { watchdog::tc4xx::try_disable_cpu_watchdog(0) },
        Err(denied)
    );
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTCPU0_CON1), 0);

    assert_eq!(
        unsafe { watchdog::tc4xx::try_disable_security_watchdog() },
        Err(denied)
    );
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTSEC_CON1), 0);

    assert_eq!(
        unsafe { watchdog::tc4xx::try_disable_all_for_bringup() },
        Err(denied)
    );
    assert_eq!(
        unsafe { watchdog::tc4xx::try_service_watchdog(watchdog::tc4xx::WTU_WDTCPU0_CON0, 0xABCD) },
        Err(denied)
    );
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTCPU0_CON0), 0);

    assert_eq!(
        unsafe { watchdog::tc4xx::try_service_cpu_watchdog(0, 0xABCD) },
        Err(denied)
    );
    assert_eq!(
        unsafe { watchdog::tc4xx::try_service_security_watchdog(0x1234) },
        Err(denied)
    );
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTSEC_CON0), 0);

    // Void watchdog APIs and bringup hooks must not panic and must not write when PROT is denied.
    unsafe {
        watchdog::tc4xx::disable_cpu_watchdog(0);
        watchdog::tc4xx::disable_security_watchdog();
        watchdog::tc4xx::disable_all_for_bringup();
        watchdog::tc4xx::service_watchdog(watchdog::tc4xx::WTU_WDTCPU0_CON0, 0xABCD);
        watchdog::tc4xx::service_cpu_watchdog(0, 0xABCD);
        watchdog::tc4xx::service_security_watchdog(0x1234);
        bringup::_rustauto_watchdog_init();
        bringup::_rustauto_secondary_watchdog_init(1);
    }
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTCPU0_CON1), 0);
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTSEC_CON1), 0);
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTCPU0_CON0), 0);
    assert_eq!(mock_mmio::write_count32(watchdog::tc4xx::WTU_WDTSEC_CON0), 0);

    // Watchdog happy path when WTU_PROTSE is writable.
    mock_mmio::reset();
    mock_mmio::set32(WTU_PROTSE, ProtState::Run as u32);
    mock_mmio::set32(watchdog::tc4xx::WTU_WDTCPU0_CON0, 0x0000_0055);
    mock_mmio::set32(watchdog::tc4xx::WTU_WDTSEC_CON0, 0x0000_00AA);
    assert_eq!(
        unsafe { watchdog::tc4xx::try_disable_all_for_bringup() },
        Ok(())
    );
    assert_eq!(
        mock_mmio::get32(watchdog::tc4xx::WTU_WDTCPU0_CON1) & watchdog::tc4xx::WDTCON1_DR_MASK,
        watchdog::tc4xx::WDTCON1_DR_MASK
    );
    assert_eq!(
        mock_mmio::get32(watchdog::tc4xx::WTU_WDTSEC_CON1) & watchdog::tc4xx::WDTCON1_DR_MASK,
        watchdog::tc4xx::WDTCON1_DR_MASK
    );
    assert_eq!(
        unsafe { watchdog::tc4xx::try_service_cpu_watchdog(0, 0xBEEF) },
        Ok(())
    );
    assert_eq!(
        mock_mmio::get32(watchdog::tc4xx::WTU_WDTCPU0_CON0),
        0xBEEF_0055
    );
    assert_eq!(
        unsafe { watchdog::tc4xx::try_service_security_watchdog(0xCAFE) },
        Ok(())
    );
    assert_eq!(
        mock_mmio::get32(watchdog::tc4xx::WTU_WDTSEC_CON0),
        0xCAFE_00AA
    );
    assert_eq!(unsafe { read_state(WTU_PROTSE) }, ProtState::Run as u32);
}
"#,
    )
    .expect("write tc4 prot denied main.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-clock-default\"",
            "--cfg",
            "feature=\"bringup-disable-watchdog\"",
            "--cfg",
            "feature=\"bringup-sram-ecc\"",
            "--cfg",
            "feature=\"bringup-mbist\"",
            "--cfg",
            "feature=\"mock-tc18\"",
            "--check-cfg",
            "cfg(test)",
            "--check-cfg",
            "cfg(feature, values(\"bringup-clock-default\", \"bringup-disable-watchdog\", \"bringup-release-cpu1\", \"bringup-release-all-cores\", \"bringup-sram-ecc\", \"bringup-mbist\", \"bringup-cache-default\", \"mock-tc18\"))",
            "--check-cfg",
            "cfg(target_feature, values(\"tc18\"))",
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&exe)
        .arg(&main_rs)
        .output()
        .expect("compile tc4 prot denied runtime test");
    assert!(
        compile.status.success(),
        "failed to compile TC4xx PROT denied runtime test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe)
        .output()
        .expect("run tc4 prot denied runtime test");
    assert!(
        run.status.success(),
        "TC4xx PROT denied runtime test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_clk_guard_and_bringup_fault_hook_host_runtime() {
    let root = repo_root();
    let rh_clock = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-rh850/src/clock.rs"))
            .expect("read rh850 clock.rs"),
    );
    let rh_bringup = fs::read_to_string(root.join("crates/rustauto-rh850/src/bringup.rs"))
        .expect("read rh850 bringup.rs");

    let tmp = PrivateTempDir::new("rustauto_rh_guards_runtime").expect("create temp dir");
    fs::write(tmp.path().join("clock.rs"), rh_clock).expect("write rh clock.rs");
    fs::write(tmp.path().join("bringup.rs"), rh_bringup).expect("write rh bringup.rs");

    let main_rs = tmp.path().join("main.rs");
    let exe = tmp.path().join("rh_runtime_test");
    fs::write(
        &main_rs,
        r#"
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

pub fn syncm() {}
pub fn syncp() {}

mod mock_mmio {
    use super::*;

    #[derive(Default)]
    pub struct MockBank {
        pub regs: BTreeMap<usize, u32>,
    }

    thread_local! {
        pub static BANK: RefCell<MockBank> = RefCell::new(MockBank::default());
    }

    pub fn reset() {
        BANK.with(|b| *b.borrow_mut() = MockBank::default());
    }

    pub fn set(addr: usize, val: u32) {
        BANK.with(|b| {
            b.borrow_mut().regs.insert(addr, val);
        });
    }

    pub fn get(addr: usize) -> u32 {
        BANK.with(|b| *b.borrow().regs.get(&addr).unwrap_or(&0))
    }

    pub unsafe fn read_volatile(ptr: *const u32) -> u32 {
        let addr = ptr as usize;
        BANK.with(|b| *b.borrow().regs.get(&addr).unwrap_or(&0))
    }

    pub unsafe fn write_volatile(ptr: *mut u32, val: u32) {
        let addr = ptr as usize;
        BANK.with(|b| {
            b.borrow_mut().regs.insert(addr, val);
        });
    }
}

pub mod clock;
mod bringup;

static CLOCK_FAIL_CODE: AtomicU32 = AtomicU32::new(0);
static CLOCK_FAIL_CALLS: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn _rustauto_clock_init_failed(error_code: u32) {
    CLOCK_FAIL_CODE.store(error_code, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.fetch_add(1, Ordering::SeqCst);
}

fn main() {
    use clock::{
        CKSC_CPUS, CLK_STAB_MASK, CLKKCPROT1, CLKKCPROT1_DISABLE_WRITE, CLKKCPROT1_ENABLE_WRITE,
        CPU_CLK_SEL_PLL, ClkWriteGuard, ClockError, MOSCS, PLLS, with_clk_write_enabled,
    };

    // 1. ClkWriteGuard & with_clk_write_enabled: normal return + unwinding panic.
    mock_mmio::reset();
    mock_mmio::set(CLKKCPROT1, CLKKCPROT1_DISABLE_WRITE);
    let v = unsafe {
        with_clk_write_enabled(|| {
            assert_eq!(mock_mmio::get(CLKKCPROT1), CLKKCPROT1_ENABLE_WRITE);
            55u32
        })
    };
    assert_eq!(v, 55);
    assert_eq!(mock_mmio::get(CLKKCPROT1), CLKKCPROT1_DISABLE_WRITE);

    let res = std::panic::catch_unwind(|| unsafe {
        with_clk_write_enabled(|| {
            assert_eq!(mock_mmio::get(CLKKCPROT1), CLKKCPROT1_ENABLE_WRITE);
            panic!("clk write unwind");
        });
    });
    assert!(res.is_err());
    assert_eq!(
        mock_mmio::get(CLKKCPROT1),
        CLKKCPROT1_DISABLE_WRITE,
        "ClkWriteGuard must re-lock CLKKCPROT1 on panic"
    );

    let res = std::panic::catch_unwind(|| unsafe {
        let _guard = ClkWriteGuard::unlock();
        assert_eq!(mock_mmio::get(CLKKCPROT1), CLKKCPROT1_ENABLE_WRITE);
        panic!("direct clk guard unwind");
    });
    assert!(res.is_err());
    assert_eq!(mock_mmio::get(CLKKCPROT1), CLKKCPROT1_DISABLE_WRITE);

    // 2. _rustauto_clock_init invokes _rustauto_clock_init_failed with MoscTimeout on MOSC failure.
    mock_mmio::reset();
    CLOCK_FAIL_CODE.store(0, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        ClockError::MoscTimeout.code()
    );

    // 3. _rustauto_clock_init invokes _rustauto_clock_init_failed with PllTimeout when MOSC is stable.
    mock_mmio::reset();
    mock_mmio::set(MOSCS, CLK_STAB_MASK);
    CLOCK_FAIL_CODE.store(0, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        ClockError::PllTimeout.code()
    );

    // 4. _rustauto_clock_init invokes _rustauto_clock_init_failed with ClockSwitchTimeout.
    mock_mmio::reset();
    mock_mmio::set(MOSCS, CLK_STAB_MASK);
    mock_mmio::set(PLLS, CLK_STAB_MASK);
    mock_mmio::set(CKSC_CPUS, 1); // does not match CPU_CLK_SEL_PLL (0)
    CLOCK_FAIL_CODE.store(0, Ordering::SeqCst);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        CLOCK_FAIL_CODE.load(Ordering::SeqCst),
        ClockError::ClockSwitchTimeout.code()
    );

    // 5. _rustauto_clock_init does NOT invoke _rustauto_clock_init_failed on success.
    mock_mmio::reset();
    mock_mmio::set(MOSCS, CLK_STAB_MASK);
    mock_mmio::set(PLLS, CLK_STAB_MASK);
    mock_mmio::set(CKSC_CPUS, CPU_CLK_SEL_PLL);
    CLOCK_FAIL_CALLS.store(0, Ordering::SeqCst);
    unsafe { bringup::_rustauto_clock_init() };
    assert_eq!(CLOCK_FAIL_CALLS.load(Ordering::SeqCst), 0);
}
"#,
    )
    .expect("write rh main.rs");

    let compile = Command::new("rustc")
        .args([
            "--edition=2024",
            "--cfg",
            "feature=\"bringup-clock-default\"",
            "-C",
            "panic=unwind",
            "-o",
        ])
        .arg(&exe)
        .arg(&main_rs)
        .output()
        .expect("compile rh runtime test");
    assert!(
        compile.status.success(),
        "failed to compile RH850 runtime test:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&exe).output().expect("run rh runtime test");
    assert!(
        run.status.success(),
        "RH850 runtime test failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn bsp_startups_and_bringup_wire_clock_init_failed_hook() {
    let root = repo_root();

    for rel in ["bsp/tricore-tc3xx/start.s", "bsp/tricore-tc4xx/start.s"] {
        let src = fs::read_to_string(root.join(rel)).expect("read tricore start.s");
        assert!(
            src.contains(".weak _rustauto_clock_init_failed"),
            "{rel} must declare .weak _rustauto_clock_init_failed"
        );
        assert!(
            src.contains("_rustauto_clock_init_failed:\n\tj _halt"),
            "{rel} default _rustauto_clock_init_failed stub must jump to _halt"
        );
    }

    let rh_start = fs::read_to_string(root.join("bsp/rh850-u2x/start.s")).expect("read rh start.s");
    assert!(
        rh_start.contains(".weak _rustauto_clock_init_failed"),
        "bsp/rh850-u2x/start.s must declare .weak _rustauto_clock_init_failed"
    );
    assert!(
        rh_start.contains(".weak __rustauto_clock_init_failed"),
        "bsp/rh850-u2x/start.s must declare .weak __rustauto_clock_init_failed under RH850_CCRH"
    );
    assert!(
        rh_start.contains("_rustauto_clock_init_failed:\n\tjr _halt"),
        "bsp/rh850-u2x/start.s default _rustauto_clock_init_failed stub must branch to _halt"
    );
    assert!(
        rh_start.contains("__rustauto_clock_init_failed:\n\tjr _halt"),
        "bsp/rh850-u2x/start.s default __rustauto_clock_init_failed stub must branch to _halt"
    );

    for rel in [
        "crates/rustauto-tricore/src/bringup.rs",
        "crates/rustauto-rh850/src/bringup.rs",
    ] {
        let src = fs::read_to_string(root.join(rel)).expect("read bringup.rs");
        assert!(
            src.contains("_rustauto_clock_init_failed"),
            "{rel} must invoke _rustauto_clock_init_failed on error"
        );
        assert!(
            !src.contains("let _ ="),
            "{rel} must not silently discard ClockError with `let _ =`"
        );
    }
}
