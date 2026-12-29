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
}

#[test]
fn flash_drivers_compile_nostd_deny_docs_and_clippy() {
    let root = repo_root();
    let has_clippy = has_clippy_driver();

    let tc_endinit = fs::read_to_string(root.join("crates/rustauto-tricore/src/endinit.rs"))
        .expect("read tricore endinit.rs");
    let tc_flash = fs::read_to_string(root.join("crates/rustauto-tricore/src/flash.rs"))
        .expect("read tricore flash.rs");
    let rh_flash = fs::read_to_string(root.join("crates/rustauto-rh850/src/flash.rs"))
        .expect("read rh850 flash.rs");

    // 1. TriCore DMU flash driver (#![no_std], #![deny(missing_docs)], clippy)
    {
        let tmp = TempDir::new("tc_flash_nostd");
        fs::write(tmp.path.join("endinit.rs"), &tc_endinit).expect("write endinit.rs");
        fs::write(tmp.path.join("flash.rs"), &tc_flash).expect("write flash.rs");
        let lib_rs = tmp.path.join("lib.rs");
        fs::write(
            &lib_rs,
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Host compile harness for TriCore DMU flash driver.\n\
             /// Mock dsync.\n\
             #[inline(always)] pub fn dsync() {}\n\
             /// Mock isync.\n\
             #[inline(always)] pub fn isync() {}\n\
             pub mod endinit;\n\
             pub mod flash;\n",
        )
        .expect("write tc lib.rs");

        let rlib = tmp.path.join("libtc_flash.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=tc_flash",
                "--crate-type=lib",
                "--check-cfg",
                "cfg(test)",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("run rustc on tc flash");
        assert!(
            out.status.success(),
            "TriCore flash.rs failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=tc_flash",
                    "--crate-type=lib",
                    "--check-cfg",
                    "cfg(test)",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy-driver on tc flash");
            assert!(
                clippy.status.success(),
                "TriCore flash.rs failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }
    }

    // 2. RH850 FACI flash driver (#![no_std], #![deny(missing_docs)], clippy)
    {
        let tmp = TempDir::new("rh_flash_nostd");
        fs::write(tmp.path.join("flash.rs"), &rh_flash).expect("write flash.rs");
        let lib_rs = tmp.path.join("lib.rs");
        fs::write(
            &lib_rs,
            "#![no_std]\n\
             #![deny(missing_docs)]\n\
             #![deny(clippy::missing_safety_doc)]\n\
             //! Host compile harness for RH850 FACI flash driver.\n\
             /// Mock syncm.\n\
             #[inline(always)] pub fn syncm() {}\n\
             /// Mock syncp.\n\
             #[inline(always)] pub fn syncp() {}\n\
             pub mod flash;\n",
        )
        .expect("write rh lib.rs");

        let rlib = tmp.path.join("librh_flash.rlib");
        let out = Command::new("rustc")
            .args([
                "--edition=2024",
                "--crate-name=rh_flash",
                "--crate-type=lib",
                "--check-cfg",
                "cfg(test)",
                "-D",
                "warnings",
                "-o",
            ])
            .arg(&rlib)
            .arg(&lib_rs)
            .output()
            .expect("run rustc on rh flash");
        assert!(
            out.status.success(),
            "RH850 flash.rs failed #![no_std]/missing_docs check:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );

        if has_clippy {
            let clippy = Command::new("clippy-driver")
                .args([
                    "--edition=2024",
                    "--crate-name=rh_flash",
                    "--crate-type=lib",
                    "--check-cfg",
                    "cfg(test)",
                    "-D",
                    "warnings",
                    "-o",
                ])
                .arg(&rlib)
                .arg(&lib_rs)
                .output()
                .expect("run clippy-driver on rh flash");
            assert!(
                clippy.status.success(),
                "RH850 flash.rs failed clippy check:\n{}",
                String::from_utf8_lossy(&clippy.stderr)
            );
        }
    }
}

#[test]
fn tricore_dmu_flash_mock_mmio_erase_program_error_and_swap() {
    let root = repo_root();
    let tmp = TempDir::new("tc_flash_mmio");

    let tc_endinit = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-tricore/src/endinit.rs"))
            .expect("read endinit.rs"),
    );
    let tc_flash = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-tricore/src/flash.rs"))
            .expect("read flash.rs"),
    );

    fs::write(tmp.path.join("endinit.rs"), tc_endinit).expect("write endinit.rs");
    fs::write(tmp.path.join("flash.rs"), tc_flash).expect("write flash.rs");

    let main_rs = tmp.path.join("main.rs");
    fs::write(
        &main_rs,
        r#"
#![allow(dead_code)]

pub fn dsync() {}
pub fn isync() {}

mod mock_mmio {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct MockBus {
        pub regs: BTreeMap<usize, u32>,
        pub mem: BTreeMap<usize, u8>,
        pub writes: Vec<(usize, u32)>,
        pub busy_polls: u32,
        pub force_errsr: u32,
        pub page_buf: Vec<u32>,
        pub pending_addr: u32,
        pub pending_count: u32,
        pub page_mode: u32,
    }

    thread_local! {
        pub static BUS: RefCell<MockBus> = RefCell::new(MockBus::default());
    }

    pub fn reset() {
        BUS.with(|b| *b.borrow_mut() = MockBus::default());
    }

    pub unsafe fn read_volatile<T: Copy>(src: *const T) -> T {
        let addr = src as usize;
        if core::mem::size_of::<T>() == 1 {
            let val = BUS.with(|b| *b.borrow().mem.get(&addr).unwrap_or(&0x00));
            return unsafe { core::mem::transmute_copy(&val) };
        }
        let val = BUS.with(|b| {
            let mut bus = b.borrow_mut();
            if addr == crate::flash::DMU_BASE + crate::flash::DMU_HF_STATUS_OFFSET {
                if bus.busy_polls > 0 {
                    bus.busy_polls -= 1;
                    return 0x01; // busy
                }
                return 0x00;
            }
            if addr == crate::flash::DMU_BASE + crate::flash::DMU_HF_ERRSR_OFFSET {
                return bus.force_errsr;
            }
            *bus.regs.get(&addr).unwrap_or(&0)
        });
        unsafe { core::mem::transmute_copy(&val) }
    }

    pub unsafe fn write_volatile<T: Copy>(dst: *mut T, src: T) {
        let addr = dst as usize;
        let val: u32 = if core::mem::size_of::<T>() == 4 {
            unsafe { core::mem::transmute_copy(&src) }
        } else {
            0
        };
        BUS.with(|b| {
            let mut bus = b.borrow_mut();
            bus.writes.push((addr, val));

            // Simulate TC3xx WDTCON0 ENDINIT updates
            if addr == crate::endinit::tc3xx::SCU_WDTSCON0 {
                if (val & crate::endinit::tc3xx::WDTCON0_LCK_MASK) != 0 {
                    let cur = *bus.regs.get(&addr).unwrap_or(&0x0000_00F1);
                    let next = (cur & !1) | (val & 1);
                    bus.regs.insert(addr, next);
                }
                return;
            }
            // Simulate TC4xx PROT state transitions
            if addr == crate::endinit::tc4xx::SMM_PROTSE {
                bus.regs.insert(addr, val & 0x7);
                return;
            }

            let off = addr & 0xFFFF;
            match off {
                0x5554 => {
                    if val == 0xFA {
                        // Clear status (unless test explicitly injected sticky error)
                    } else if val == 0x50 || val == 0x5D {
                        bus.page_mode = val;
                        bus.page_buf.clear();
                    }
                }
                0x55F0 | 0x55F4 => {
                    bus.page_buf.push(val);
                }
                0xAA50 => {
                    bus.pending_addr = val;
                }
                0xAA58 => {
                    bus.pending_count = val;
                }
                0xAAA8 => {
                    if val == 0x50 {
                        // Erase logical sectors -> zero out memory
                        let base = bus.pending_addr as usize;
                        let count = bus.pending_count as usize;
                        let sector_sz = if base >= 0xAF40_0000 || (0xAE40_0000..0xAE50_0000).contains(&base) {
                            512
                        } else if base >= 0xAE00_0000 {
                            4096
                        } else {
                            16384
                        };
                        for i in 0..(count * sector_sz.min(512)) {
                            bus.mem.insert(base + i, 0x00);
                        }
                    } else if val == 0xAA {
                        // Write page -> commit page_buf to mem
                        let base = bus.pending_addr as usize;
                        let words = bus.page_buf.clone();
                        for (idx, w) in words.iter().enumerate() {
                            let bytes = w.to_le_bytes();
                            for j in 0..4 {
                                bus.mem.insert(base + idx * 4 + j, bytes[j]);
                            }
                        }
                        bus.page_buf.clear();
                    }
                }
                _ => {
                    bus.regs.insert(addr, val);
                }
            }
        });
    }
}

pub mod endinit;
pub mod flash;

fn main() {
    use flash::*;

    // 1. TC3xx PFLASH erase + 32-byte page program + readback verify
    mock_mmio::reset();
    let tc3 = DmuFlash::new_tc3xx();
    unsafe {
        // Alignment & count validation
        assert_eq!(
            tc3.erase_logical_sectors(FlashRegion::Pflash, 0x8000_0004, 1, 100),
            Err(FlashError::UnalignedAddress)
        );
        assert_eq!(
            tc3.erase_logical_sectors(FlashRegion::Pflash, 0x8000_0000, 0, 100),
            Err(FlashError::InvalidSectorCount)
        );

        // Erase with 2 busy polls
        mock_mmio::BUS.with(|b| b.borrow_mut().busy_polls = 2);
        tc3.erase_logical_sectors(FlashRegion::Pflash, 0x8030_0000, 1, 100)
            .expect("PFLASH erase");
        tc3.verify_erased(0x8030_0000, 32).expect("verify erased");

        // Program 32-byte page and verify
        let mut page = [0u8; PFLASH_PAGE_SIZE];
        for (i, b) in page.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(7).wrapping_add(3);
        }
        tc3.program_pflash_page(0x8030_0000, &page, 100)
            .expect("PFLASH page program");
        tc3.verify_bytes(0x8030_0000, &page).expect("verify bytes");

        // Verify mismatch detection
        let mut wrong = page;
        wrong[11] ^= 0xFF;
        assert_eq!(
            tc3.verify_bytes(0x8030_0000, &wrong),
            Err(FlashError::VerifyMismatch {
                offset: 11,
                expected: wrong[11],
                actual: page[11],
            })
        );
    }

    // 2. Bounded timeout & hardware error decoding
    mock_mmio::reset();
    unsafe {
        mock_mmio::BUS.with(|b| b.borrow_mut().busy_polls = 50);
        assert_eq!(tc3.wait_ready(5), Err(FlashError::Timeout));

        mock_mmio::BUS.with(|b| {
            let mut bus = b.borrow_mut();
            bus.busy_polls = 0;
            bus.force_errsr = DMU_ERRSR_PROER;
        });
        assert_eq!(tc3.wait_ready(5), Err(FlashError::ProtectionError));

        mock_mmio::BUS.with(|b| b.borrow_mut().force_errsr = DMU_ERRSR_SQER);
        assert_eq!(tc3.wait_ready(5), Err(FlashError::SequenceError));
    }

    // 3. TC3xx atomic UCB_SWAP update (COPY first, then ORIG) with Safety ENDINIT
    mock_mmio::reset();
    mock_mmio::BUS.with(|b| b.borrow_mut().regs.insert(endinit::tc3xx::SCU_WDTSCON0, 0x0000_00F1));
    unsafe {
        tc3.update_ucb_swap(SwapBank::BankB, 0xAF40_2E00, 0xAF40_3E00, 0, 100)
            .expect("TC3xx UCB_SWAP update");
        let expected_copy = build_ucb_swap_image(DmuFamily::Tc3xx, 0xAF40_3E00, SwapBank::BankB, 0).unwrap();
        let expected_orig = build_ucb_swap_image(DmuFamily::Tc3xx, 0xAF40_2E00, SwapBank::BankB, 0).unwrap();
        tc3.verify_bytes(0xAF40_3E00, &expected_copy).expect("COPY matches");
        tc3.verify_bytes(0xAF40_2E00, &expected_orig).expect("ORIG matches");
        // Verify Safety ENDINIT was re-locked to 1
        let wdt = mock_mmio::BUS.with(|b| *b.borrow().regs.get(&endinit::tc3xx::SCU_WDTSCON0).unwrap());
        assert_eq!(wdt & 1, 1);
    }

    // 4. TC4xx atomic UCB_SWAP update with PROTConfigGuard
    mock_mmio::reset();
    let tc4 = DmuFlash::new_tc4xx();
    unsafe {
        tc4.update_ucb_swap(SwapBank::BankA, 0xAE40_2000, 0xAE40_2800, 1, 100)
            .expect("TC4xx UCB_SWAP update");
        let expected_orig = build_ucb_swap_image(DmuFamily::Tc4xx, 0xAE40_2000, SwapBank::BankA, 1).unwrap();
        tc4.verify_bytes(0xAE40_2000, &expected_orig).expect("TC4xx ORIG matches");
        let prot = mock_mmio::BUS.with(|b| *b.borrow().regs.get(&endinit::tc4xx::SMM_PROTSE).unwrap());
        assert_eq!(prot, endinit::tc4xx::ProtState::Run as u32);
    }
}
"#,
    )
    .expect("write tc main.rs");

    let bin = tmp.path.join("tc_flash_mmio_test");
    let out = Command::new("rustc")
        .args(["--edition=2024", "-D", "warnings", "--cfg", "test", "-o"])
        .arg(&bin)
        .arg(&main_rs)
        .output()
        .expect("compile tc mock-mmio test");
    assert!(
        out.status.success(),
        "TriCore flash mock-MMIO test failed to compile:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let run = Command::new(&bin).output().expect("run tc mock-mmio test");
    assert!(
        run.status.success(),
        "TriCore flash mock-MMIO test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn rh850_faci_flash_mock_mmio_erase_program_error_and_dualmap_swap() {
    let root = repo_root();
    let tmp = TempDir::new("rh_flash_mmio");

    let rh_flash = patch_volatile_imports(
        &fs::read_to_string(root.join("crates/rustauto-rh850/src/flash.rs"))
            .expect("read rh850 flash.rs"),
    );
    fs::write(tmp.path.join("flash.rs"), rh_flash).expect("write flash.rs");

    let main_rs = tmp.path.join("main.rs");
    fs::write(
        &main_rs,
        r#"
#![allow(dead_code)]

pub fn syncm() {}
pub fn syncp() {}

mod mock_mmio {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    pub struct MockFaci {
        pub fentryr: u16,
        pub fsaddr: u32,
        pub force_fstatr_err: u32,
        pub force_fastat_err: u32,
        pub busy_polls: u32,
        pub mem: BTreeMap<usize, u8>,
        pub cmd_state: u8,
        pub expected_hws: usize,
        pub hw_buf: Vec<u16>,
    }

    thread_local! {
        pub static FACI: RefCell<MockFaci> = RefCell::new(MockFaci::default());
    }

    pub fn reset() {
        FACI.with(|f| *f.borrow_mut() = MockFaci::default());
    }

    pub unsafe fn read_volatile<T: Copy>(src: *const T) -> T {
        let addr = src as usize;
        if core::mem::size_of::<T>() == 1 {
            let v = FACI.with(|f| *f.borrow().mem.get(&addr).unwrap_or(&0xFF));
            return unsafe { core::mem::transmute_copy(&v) };
        }
        if core::mem::size_of::<T>() == 2 {
            let v = FACI.with(|f| f.borrow().fentryr);
            return unsafe { core::mem::transmute_copy(&v) };
        }
        let v: u32 = FACI.with(|f| {
            let mut faci = f.borrow_mut();
            if addr == crate::flash::FACI_REG_BASE + crate::flash::FACI_FSTATR_OFFSET {
                if faci.busy_polls > 0 {
                    faci.busy_polls -= 1;
                    return 0; // FRDY = 0 (busy)
                }
                return crate::flash::FSTATR_FRDY | faci.force_fstatr_err;
            }
            if addr == crate::flash::FACI_REG_BASE + crate::flash::FACI_FASTAT_OFFSET {
                return faci.force_fastat_err;
            }
            0
        });
        unsafe { core::mem::transmute_copy(&v) }
    }

    pub unsafe fn write_volatile<T: Copy>(dst: *mut T, src: T) {
        let addr = dst as usize;
        let sz = core::mem::size_of::<T>();
        FACI.with(|f| {
            let mut faci = f.borrow_mut();
            if addr == crate::flash::FACI_REG_BASE + crate::flash::FACI_FENTRYR_OFFSET && sz == 2 {
                let raw: u16 = unsafe { core::mem::transmute_copy(&src) };
                if (raw & 0xFF00) == crate::flash::FENTRYR_KEY {
                    faci.fentryr = raw & 0x00FF;
                }
                return;
            }
            if addr == crate::flash::FACI_REG_BASE + crate::flash::FACI_FSADDR_OFFSET && sz == 4 {
                let raw: u32 = unsafe { core::mem::transmute_copy(&src) };
                faci.fsaddr = raw;
                return;
            }
            if addr == crate::flash::FACI_CMD_AREA {
                if sz == 1 {
                    let b: u8 = unsafe { core::mem::transmute_copy(&src) };
                    if faci.cmd_state == 0 {
                        match b {
                            0x50 => {
                                faci.force_fstatr_err = 0;
                                faci.force_fastat_err = 0;
                            }
                            0x20 | 0xE8 | 0x40 => {
                                faci.cmd_state = b;
                                faci.hw_buf.clear();
                                faci.expected_hws = 0;
                            }
                            _ => {}
                        }
                    } else if (faci.cmd_state == 0xE8 || faci.cmd_state == 0x40) && faci.expected_hws == 0 {
                        faci.expected_hws = b as usize;
                    } else if b == 0xD0 {
                        let base = faci.fsaddr as usize;
                        match faci.cmd_state {
                            0x20 => {
                                let erase_sz = if base >= 0xFF20_0000 { 64 } else { 256 };
                                for i in 0..erase_sz {
                                    faci.mem.insert(base + i, 0xFF);
                                }
                            }
                            0xE8 | 0x40 => {
                                let hws = faci.hw_buf.clone();
                                for (idx, hw) in hws.iter().enumerate() {
                                    let bytes = hw.to_le_bytes();
                                    faci.mem.insert(base + idx * 2, bytes[0]);
                                    faci.mem.insert(base + idx * 2 + 1, bytes[1]);
                                }
                            }
                            _ => {}
                        }
                        faci.cmd_state = 0;
                        faci.expected_hws = 0;
                        faci.hw_buf.clear();
                    }
                } else if sz == 2 {
                    let hw: u16 = unsafe { core::mem::transmute_copy(&src) };
                    faci.hw_buf.push(hw);
                }
            }
        });
    }
}

pub mod flash;

fn main() {
    use flash::*;

    let faci = FaciFlash::new_u2x();

    // 1. Code Flash block erase + 256-byte page program + verify
    mock_mmio::reset();
    unsafe {
        assert_eq!(
            faci.erase_code_flash_block(0x0030_0004, 100),
            Err(FlashError::UnalignedAddress)
        );
        mock_mmio::FACI.with(|f| f.borrow_mut().busy_polls = 2);
        faci.erase_code_flash_block(0x0030_0000, 100)
            .expect("Code Flash erase");
        assert_eq!(mock_mmio::FACI.with(|f| f.borrow().fentryr), FENTRYR_READ_MODE);

        let mut page = [0u8; CODE_FLASH_PAGE_SIZE];
        for (i, b) in page.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(3).wrapping_add(1);
        }
        faci.program_code_flash_page(0x0030_0000, &page, 100)
            .expect("Code Flash program");
        faci.verify_bytes(0x0030_0000, &page).expect("Code Flash verify");
    }

    // 2. Data Flash block erase + 4-byte word program + verify
    mock_mmio::reset();
    unsafe {
        faci.erase_data_flash_block(RH850_DFLASH_BASE, 100)
            .expect("Data Flash erase");
        let word = [0xDE, 0xAD, 0xBE, 0xEF];
        faci.program_data_flash_word(RH850_DFLASH_BASE, &word, 100)
            .expect("Data Flash program");
        faci.verify_bytes(RH850_DFLASH_BASE as usize, &word)
            .expect("Data Flash verify");
    }

    // 3. Error handling & bounded timeout
    mock_mmio::reset();
    unsafe {
        mock_mmio::FACI.with(|f| f.borrow_mut().busy_polls = 50);
        assert_eq!(faci.wait_ready(5), Err(FlashError::Timeout));

        mock_mmio::FACI.with(|f| {
            let mut m = f.borrow_mut();
            m.busy_polls = 0;
            m.force_fstatr_err = FSTATR_ERSERR;
        });
        assert_eq!(faci.wait_ready(5), Err(FlashError::EraseError));

        mock_mmio::FACI.with(|f| {
            let mut m = f.borrow_mut();
            m.force_fstatr_err = 0;
            m.force_fastat_err = FACI_CMDLK;
        });
        assert_eq!(faci.wait_ready(5), Err(FlashError::CommandLocked));
        faci.clear_status(5).expect("clear status unlocks FACI");
    }

    // 4. Dual-Map A/B bank switch via FACI Configuration Set
    mock_mmio::reset();
    unsafe {
        let initial_opbt = [0xFFFF_FFFFu32; 8];
        let switched_b = faci
            .switch_dual_map_bank(DualMapBank::BankB, &initial_opbt, 100)
            .expect("switch to Bank B");
        assert_eq!(switched_b[3] & OPBT3_SINGLE_MAP_BIT, 0);
        assert_eq!(switched_b[3] & OPBT3_BANK_A_ACTIVE_BIT, 0);
        // Verify OPBT bytes were written to RH850_OPBT_BASE (0xFF32_0080)
        let mut expected_bytes = [0u8; 32];
        for (i, w) in switched_b.iter().enumerate() {
            expected_bytes[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        faci.verify_bytes(RH850_OPBT_BASE as usize, &expected_bytes)
            .expect("OPBT Bank B written");

        let switched_a = faci
            .switch_dual_map_bank(DualMapBank::BankA, &switched_b, 100)
            .expect("switch to Bank A");
        assert_eq!(switched_a[3] & OPBT3_SINGLE_MAP_BIT, 0);
        assert_ne!(switched_a[3] & OPBT3_BANK_A_ACTIVE_BIT, 0);
    }
}
"#,
    )
    .expect("write rh main.rs");

    let bin = tmp.path.join("rh_flash_mmio_test");
    let out = Command::new("rustc")
        .args(["--edition=2024", "-D", "warnings", "--cfg", "test", "-o"])
        .arg(&bin)
        .arg(&main_rs)
        .output()
        .expect("compile rh mock-mmio test");
    assert!(
        out.status.success(),
        "RH850 flash mock-MMIO test failed to compile:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let run = Command::new(&bin).output().expect("run rh mock-mmio test");
    assert!(
        run.status.success(),
        "RH850 flash mock-MMIO test failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}
