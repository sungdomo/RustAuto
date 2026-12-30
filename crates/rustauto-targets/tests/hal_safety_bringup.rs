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
    let tc_mtu = fs::read_to_string(root.join("crates/rustauto-tricore/src/mtu.rs"))
        .expect("read tricore mtu.rs");
    let tc_bringup = fs::read_to_string(root.join("crates/rustauto-tricore/src/bringup.rs"))
        .expect("read tricore bringup.rs");

    for (label, is_tc4xx) in [("tc3xx_all_safety", false), ("tc4xx_all_safety", true)] {
        let tmp = TempDir::new(label);
        fs::write(tmp.path.join("endinit.rs"), &tc_endinit).expect("write endinit.rs");
        fs::write(tmp.path.join("clock.rs"), &tc_clock).expect("write clock.rs");
        fs::write(tmp.path.join("mpu.rs"), &tc_mpu).expect("write mpu.rs");
        fs::write(tmp.path.join("smu.rs"), &tc_smu).expect("write smu.rs");
        fs::write(tmp.path.join("cache.rs"), &tc_cache).expect("write cache.rs");
        fs::write(tmp.path.join("mtu.rs"), &tc_mtu).expect("write mtu.rs");
        let bringup_src = if is_tc4xx {
            tc_bringup.replace("target_feature = \"tc18\"", "feature = \"mock-tc18\"")
        } else {
            tc_bringup.clone()
        };
        fs::write(tmp.path.join("bringup.rs"), &bringup_src).expect("write bringup.rs");

        let lib_rs = tmp.path.join("lib.rs");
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
             pub mod smu;\n"
        );
        fs::write(&lib_rs, harness).expect("write tc lib.rs");

        let rlib = tmp.path.join("libtc_safety.rlib");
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

    let tmp = TempDir::new("rh850_safety_nostd");
    fs::write(tmp.path.join("clock.rs"), &rh_clock).expect("write rh clock.rs");
    fs::write(tmp.path.join("mpu.rs"), &rh_mpu).expect("write rh mpu.rs");
    fs::write(tmp.path.join("ecm.rs"), &rh_ecm).expect("write rh ecm.rs");
    fs::write(tmp.path.join("bringup.rs"), &rh_bringup).expect("write rh bringup.rs");

    let lib_rs = tmp.path.join("lib.rs");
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

    let rlib = tmp.path.join("librh_safety.rlib");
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

    let tmp = TempDir::new("tc_safety_behavior");
    for name in [
        "endinit.rs",
        "clock.rs",
        "mpu.rs",
        "smu.rs",
        "cache.rs",
        "mtu.rs",
        "bringup.rs",
    ] {
        let raw = fs::read_to_string(root.join("crates/rustauto-tricore/src").join(name))
            .expect("read tricore module");
        let patched = patch_volatile_imports(&raw);
        fs::write(tmp.path.join(name), patched).expect("write patched module");
    }

    let main_rs = tmp.path.join("main.rs");
    let exe = tmp.path.join("tc_safety_behavior_bin");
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
}}

pub unsafe fn mfcr<const ADDR: u16>() -> u32 {{
    CSFRS.with(|c| *c.borrow().get(&ADDR).unwrap_or(&0))
}}

pub unsafe fn mtcr<const ADDR: u16>(val: u32) {{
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
    }}

    pub trait MmioWord: Copy {{
        fn read_addr(addr: usize) -> Self;
        fn write_addr(addr: usize, val: Self);
    }}

    impl MmioWord for u32 {{
        fn read_addr(addr: usize) -> Self {{
            REGS32.with(|r| *r.borrow().get(&addr).unwrap_or(&0))
        }}
        fn write_addr(addr: usize, val: Self) {{
            REGS32.with(|r| {{ r.borrow_mut().insert(addr, val); }});
            WRITES32.with(|w| {{ w.borrow_mut().entry(addr).or_default().push(val); }});
        }}
    }}

    impl MmioWord for u16 {{
        fn read_addr(addr: usize) -> Self {{
            REGS16.with(|r| *r.borrow().get(&addr).unwrap_or(&0))
        }}
        fn write_addr(addr: usize, val: Self) {{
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

        // Simulate MBIST fault on DLMU0.
        mock_mmio::write_volatile(dlmu_mstatus, mtu::MSTATUS_DONE | mtu::MSTATUS_FAIL);
        bringup::_rustauto_mbist_init();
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

    let tmp = TempDir::new("rh850_safety_behavior");
    for name in ["clock.rs", "mpu.rs", "ecm.rs", "bringup.rs"] {
        let raw = fs::read_to_string(root.join("crates/rustauto-rh850/src").join(name))
            .expect("read rh850 module");
        let patched = patch_volatile_imports(&raw);
        fs::write(tmp.path.join(name), patched).expect("write patched rh850 module");
    }

    let main_rs = tmp.path.join("main.rs");
    let exe = tmp.path.join("rh850_safety_behavior_bin");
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
    }}

    pub unsafe fn read_volatile(ptr: *const u32) -> u32 {{
        REGS32.with(|r| *r.borrow().get(&(ptr as usize)).unwrap_or(&0))
    }}

    pub unsafe fn write_volatile(ptr: *mut u32, val: u32) {{
        REGS32.with(|r| {{ r.borrow_mut().insert(ptr as usize, val); }});
        WRITES32.with(|w| {{ w.borrow_mut().entry(ptr as usize).or_default().push(val); }});
    }}
}}

pub mod bringup;
pub mod clock;
pub mod ecm;
pub mod mpu;

static LAST_FAIL_CODE: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _rustauto_safety_init_failed(code: u32) {{
    LAST_FAIL_CODE.store(code, Ordering::SeqCst);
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

    let bad_align = mpu::MpuRegion::new(0xFE00_0002, 0xFE00_1000, attrs);
    assert_eq!(bad_align.validate(), Err(mpu::MpuError::InvalidRange));
    let bad_order = mpu::MpuRegion::new(0xFE00_2000, 0xFE00_1000, attrs);
    assert_eq!(bad_order.validate(), Err(mpu::MpuError::InvalidRange));

    let good = mpu::MpuRegion::new(0xFE00_0000, 0xFE05_FFFC, attrs);
    unsafe {{
        mpu::configure_region(3, &good).unwrap();
        assert_eq!(mpu::configure_region(32, &good), Err(mpu::MpuError::InvalidChannel));
        assert_eq!(read_sr::<{{ sr::id::MPIDX }}>(), 3);
        assert_eq!(read_sr::<{{ sr::id::MPLAN }}>(), 0xFE00_0000);
        assert_eq!(read_sr::<{{ sr::id::MPUAN }}>(), 0xFE05_FFFC);
        assert_eq!(read_sr::<{{ sr::id::MPATN }}>(), encoded);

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

        // 3. Verify _rustauto_safety_init records Ok when error pin is clear.
        mock_mmio::write_volatile(ecm::ECM_ESTS as *mut u32, 0);
        bringup::_rustauto_safety_init();
        assert_eq!(bringup::ecm_init_status(), bringup::SafetyInitStatus::Ok);
        assert_eq!(bringup::mpu_init_status(), bringup::SafetyInitStatus::Ok);
        assert!(mpu::is_enabled());
        assert_eq!(LAST_FAIL_CODE.load(Ordering::SeqCst), 0);

        // Simulate persistent error pin -> ErrorPinActive and failure callback invoked.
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
