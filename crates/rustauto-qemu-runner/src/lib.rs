use rustauto_elf::{build_minimal_exec_elf32, validate_for_arch, EM_TRICORE};
use rustauto_targets::Architecture;
use std::collections::hash_map::RandomState;
use std::fs::{self, DirBuilder, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_TEMP_DIR_ATTEMPTS: usize = 64;

struct PrivateTempDir {
    path: PathBuf,
}

impl PrivateTempDir {
    fn new(prefix: &str) -> Result<Self, String> {
        Self::new_in(&std::env::temp_dir(), prefix)
    }

    fn new_in(base_dir: &Path, prefix: &str) -> Result<Self, String> {
        let pid = std::process::id();
        let mut builder = DirBuilder::new();
        builder.recursive(false);
        #[cfg(unix)]
        builder.mode(0o700);

        for _ in 0..MAX_TEMP_DIR_ATTEMPTS {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let rand_hex = random_hex_128(pid, seq);
            let candidate = base_dir.join(format!("{prefix}-{pid}-{seq}-{rand_hex}"));
            match builder.create(&candidate) {
                Ok(()) => return Ok(Self { path: candidate }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(format!(
                        "failed to create private temp dir {}: {e}",
                        candidate.display()
                    ));
                }
            }
        }

        Err(format!(
            "failed to create private temp dir under {} after {MAX_TEMP_DIR_ATTEMPTS} attempts: path collisions",
            base_dir.display()
        ))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn random_hex_128(pid: u32, seq: u64) -> String {
    let mut bytes = [0u8; 16];
    let filled_from_os = fill_os_random(&mut bytes);
    if !filled_from_os {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u32(pid);
        h1.write_u64(seq);
        h1.write_u128(nanos);
        let a = h1.finish();

        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(a);
        h2.write_u64(seq.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let b = h2.finish();

        bytes[..8].copy_from_slice(&a.to_le_bytes());
        bytes[8..].copy_from_slice(&b.to_le_bytes());
    }

    let mut hex = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(unix)]
fn fill_os_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(buf))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_buf: &mut [u8]) -> bool {
    false
}

fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(path)?;
    file.write_all(contents)
}

pub const TRICORE_TESTBOARD_ENTRY: u32 = 0x8000_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QemuTraceResult {
    pub raw_log: String,
    pub pc_visited_entry: bool,
    pub d2_value: Option<u32>,
}

/// Builds a minimal TriCore TC1.6.2 ELF32 smoke image loaded at 0x8000_0000:
///   0x8000_0000: nop            (0x00, 0x00)
///   0x8000_0002: mov d2, #5     (0x82, 0x52)  [SRC 16-bit format]
///   0x8000_0004: j 0            (0x3c, 0x00)  [SB 16-bit self-loop]
pub fn build_tricore_smoke_elf() -> Vec<u8> {
    let code: [u8; 6] = [
        0x00, 0x00, // nop
        0x82, 0x52, // mov d2, #5
        0x3c, 0x00, // j 0
    ];
    build_minimal_exec_elf32(
        EM_TRICORE,
        0,
        TRICORE_TESTBOARD_ENTRY,
        TRICORE_TESTBOARD_ENTRY,
        &code,
    )
}

pub fn run_tricore_elf_smoke(
    elf_bytes: &[u8],
    cpu: &str,
    timeout_ms: u64,
) -> Result<QemuTraceResult, String> {
    run_tricore_elf_smoke_at(elf_bytes, cpu, Some(0x8000_0004), timeout_ms)
}

pub fn run_tricore_elf_smoke_at(
    elf_bytes: &[u8],
    cpu: &str,
    stop_pc: Option<u32>,
    timeout_ms: u64,
) -> Result<QemuTraceResult, String> {
    validate_for_arch(elf_bytes, Architecture::TriCore)?;

    let temp_dir = PrivateTempDir::new("rustauto-qemu")?;
    let elf_path = temp_dir.path().join("image.elf");
    let log_path = temp_dir.path().join("qemu.log");

    write_private_file(&elf_path, elf_bytes)
        .map_err(|e| format!("failed to write temp ELF {}: {e}", elf_path.display()))?;

    let mut child = Command::new("qemu-system-tricore")
        .arg("-M")
        .arg("tricore_testboard")
        .arg("-cpu")
        .arg(cpu)
        .arg("-nographic")
        .arg("-monitor")
        .arg("none")
        .arg("-serial")
        .arg("none")
        .arg("-d")
        .arg("cpu")
        .arg("-D")
        .arg(&log_path)
        .arg("-kernel")
        .arg(&elf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn qemu-system-tricore: {e}"))?;

    let start = Instant::now();
    let deadline = Duration::from_millis(timeout_ms);
    let mut raw_log = String::new();

    while start.elapsed() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("qemu-system-tricore exited unexpectedly with {status}"));
        }
        let log_len = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
        if log_len >= 32 * 1024 * 1024 {
            break;
        }
        if let Ok(contents) = fs::read_to_string(&log_path) {
            if let Some(pc) = stop_pc {
                if parse_d2_at_pc(&contents, pc).is_some() {
                    raw_log = contents;
                    break;
                }
            }
            raw_log = contents;
        }
        thread::sleep(Duration::from_millis(25));
    }

    let _ = child.kill();
    let _ = child.wait();

    let needs_reread = raw_log.is_empty()
        || stop_pc.is_some_and(|pc| parse_d2_at_pc(&raw_log, pc).is_none());
    if needs_reread {
        if let Ok(contents) = fs::read_to_string(&log_path) {
            if !contents.is_empty() {
                raw_log = contents;
            }
        }
    }

    drop(temp_dir);

    let pc_visited_entry = raw_log.contains("PC: 80000000");
    let d2_value = match stop_pc {
        Some(pc) => parse_d2_at_pc(&raw_log, pc),
        None => parse_d2_from_log(&raw_log),
    };

    Ok(QemuTraceResult {
        raw_log,
        pc_visited_entry,
        d2_value,
    })
}

#[cfg(test)]
fn preview_log(log: &str) -> String {
    if log.len() <= 4000 {
        return log.to_string();
    }
    let head_end = log.floor_char_boundary(1500);
    let tail_start = log.ceil_char_boundary(log.len().saturating_sub(1500));
    format!("{}\n...<truncated>...\n{}", &log[..head_end], &log[tail_start..])
}

fn parse_d2_from_log(log: &str) -> Option<u32> {
    // QEMU prints TriCore GPR rows as:
    //   "GPR D00: <d0> <d1> <d2> <d3>"
    // Take the last occurrence in the log so we observe post-mov state.
    let mut found = None;
    for line in log.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("GPR D00:") {
            let cols: Vec<&str> = rest.split_whitespace().collect();
            if let Some(d2_hex) = cols.get(2) {
                if let Ok(val) = u32::from_str_radix(d2_hex, 16) {
                    found = Some(val);
                }
            }
        }
    }
    found
}

fn parse_d2_at_pc(log: &str, target_pc: u32) -> Option<u32> {
    let pc_prefix = format!("PC: {target_pc:08x}");
    let mut in_target = false;
    let mut found = None;
    for line in log.split_inclusive('\n') {
        if !line.ends_with('\n') {
            break;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("PC:") {
            in_target = trimmed.starts_with(&pc_prefix)
                && trimmed
                    .as_bytes()
                    .get(pc_prefix.len())
                    .is_none_or(|b| b.is_ascii_whitespace());
            continue;
        }
        if in_target {
            if let Some(rest) = trimmed.strip_prefix("GPR D00:") {
                let cols: Vec<&str> = rest.split_whitespace().collect();
                if cols.len() >= 4 && cols.iter().all(|c| c.len() == 8) {
                    if let Ok(val) = u32::from_str_radix(cols[2], 16) {
                        found = Some(val);
                    }
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::{extract_text_section_from_rel_elf32, find_symbol_value_elf32};
    use std::path::PathBuf;

    #[test]
    fn parse_d2_at_pc_ignores_a11_return_address_mid_execution() {
        let mid_exec = "PC: 8000036e PSW: 08000b82 ICR: 00000000
GPR A08: 00000000 00000000 d0006f40 80000c6e
GPR D00: d0006ff4 000000b6 00a0903e fffffff0
";
        assert_eq!(parse_d2_at_pc(mid_exec, 0x8000_0c6e), None);

        let halted = "PC: 8000036e PSW: 08000b82 ICR: 00000000
GPR A08: 00000000 00000000 d0006f40 80000c6e
GPR D00: d0006ff4 000000b6 00a0903e fffffff0
PC: 80000c6e PSW: 08000b82 ICR: 00000000
GPR D00: d0006ff4 00000000 0000c7d9 00000000
";
        assert_eq!(parse_d2_at_pc(halted, 0x8000_0c6e), Some(51161));

        // Partial (unterminated) GPR D00 line must be ignored while QEMU is flushing.
        let partial = "PC: 80000c6e PSW: 08000b82 ICR: 00000000
GPR D00: d0006ff4 00000000 0000c7d9";
        assert_eq!(parse_d2_at_pc(partial, 0x8000_0c6e), None);
    }

    #[test]
    fn test_qemu_tricore_tc37x_smoke() {
        let elf = build_tricore_smoke_elf();
        let res = run_tricore_elf_smoke(&elf, "tc37x", 1500)
            .expect("QEMU TriCore smoke execution failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit entry 0x80000000; log:\n{}",
            res.raw_log
        );
        assert_eq!(
            res.d2_value,
            Some(5),
            "expected d2 == 5 in QEMU CPU dump; log:\n{}",
            res.raw_log
        );
    }

    fn find_llc_binary() -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let primary = root.join("build").join("llvm").join("bin").join("llc");
        if primary.exists() {
            primary
        } else {
            root.join("build").join("llvm-rustc").join("bin").join("llc")
        }
    }

    #[test]
    fn test_llc_compiled_tricore_ret_five_on_qemu() {
        let llc_path = find_llc_binary();
        if !llc_path.exists() {
            eprintln!(
                "Skipping test_llc_compiled_tricore_ret_five_on_qemu: {} not built yet",
                llc_path.display()
            );
            return;
        }

        let temp_dir =
            PrivateTempDir::new("rustauto-ret5").expect("failed to create private temp dir");
        let ll_path = temp_dir.path().join("input.ll");
        let obj_path = temp_dir.path().join("output.o");
        let ir = "target datalayout = \"e-m:e-p:32:32-i64:32-n32-S64\"\n\
                  target triple = \"tricore-unknown-none-eabi\"\n\n\
                  define i32 @ret_five() {\n\
                  entry:\n\
                    ret i32 5\n\
                  }\n";
        write_private_file(&ll_path, ir.as_bytes()).expect("failed to write temp IR");

        let status = Command::new(&llc_path)
            .arg("-mtriple=tricore-unknown-none-eabi")
            .arg("-mcpu=tc37x")
            .arg("-filetype=obj")
            .arg(&ll_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .expect("failed to invoke llc");
        assert!(status.success(), "llc exited with {status}");

        let obj_bytes = fs::read(&obj_path).expect("failed to read llc output .o");
        drop(temp_dir);

        let report = validate_for_arch(&obj_bytes, Architecture::TriCore)
            .expect("llc output failed TriCore ELF validation");
        assert_eq!(report.arch, Architecture::TriCore);

        let mut text = extract_text_section_from_rel_elf32(&obj_bytes)
            .expect("failed to extract .text from llc ELF32 object");
        assert!(
            text.starts_with(&[0x82, 0x52]) && text.ends_with(&[0x00, 0x90]),
            "unexpected TriCore machine bytes from llc: {text:02x?}"
        );
        // Replace trailing `ret` (00 90) with `j 0` (3c 00) since tricore_testboard
        // boots without an initialized CSA pool.
        let len = text.len();
        text[len - 2] = 0x3c;
        text[len - 1] = 0x00;

        let exec_elf = build_minimal_exec_elf32(
            EM_TRICORE,
            0,
            TRICORE_TESTBOARD_ENTRY,
            TRICORE_TESTBOARD_ENTRY,
            &text,
        );
        let res = run_tricore_elf_smoke_at(&exec_elf, "tc37x", Some(TRICORE_TESTBOARD_ENTRY + text.len() as u32 - 2), 1500)
            .expect("QEMU execution of llc-compiled TriCore machine code failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit entry 0x80000000; log:\n{}",
            res.raw_log
        );
        assert_eq!(
            res.d2_value,
            Some(5),
            "expected d2 == 5 from llc-compiled TriCore code; log:\n{}",
            res.raw_log
        );
    }

    #[test]
    fn test_llc_compiled_tricore_sum_loop_on_qemu() {
        let llc_path = find_llc_binary();
        if !llc_path.exists() {
            eprintln!(
                "Skipping test_llc_compiled_tricore_sum_loop_on_qemu: {} not built yet",
                llc_path.display()
            );
            return;
        }

        let temp_dir =
            PrivateTempDir::new("rustauto-sum5").expect("failed to create private temp dir");
        let ll_path = temp_dir.path().join("input.ll");
        let obj_path = temp_dir.path().join("output.o");
        let ir = "target datalayout = \"e-m:e-p:32:32-i64:32-n32-S64\"\n\
                  target triple = \"tricore-unknown-none-eabi\"\n\n\
                  define i32 @sum_to_5() {\n\
                  entry:\n\
                    br label %loop\n\
                  loop:\n\
                    %i = phi i32 [ 1, %entry ], [ %i.next, %loop ]\n\
                    %acc = phi i32 [ 0, %entry ], [ %acc.next, %loop ]\n\
                    %acc.next = add i32 %acc, %i\n\
                    %i.next = add i32 %i, 1\n\
                    %cond = icmp sle i32 %i.next, 5\n\
                    br i1 %cond, label %loop, label %exit\n\
                  exit:\n\
                    ret i32 %acc.next\n\
                  }\n";
        write_private_file(&ll_path, ir.as_bytes()).expect("failed to write temp loop IR");

        let status = Command::new(&llc_path)
            .arg("-mtriple=tricore-unknown-none-eabi")
            .arg("-mcpu=tc37x")
            .arg("-filetype=obj")
            .arg(&ll_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .expect("failed to invoke llc");
        assert!(status.success(), "llc exited with {status}");

        let obj_bytes = fs::read(&obj_path).expect("failed to read llc loop .o");
        drop(temp_dir);

        let report = validate_for_arch(&obj_bytes, Architecture::TriCore)
            .expect("llc loop output failed TriCore ELF validation");
        assert_eq!(report.arch, Architecture::TriCore);

        let mut text = extract_text_section_from_rel_elf32(&obj_bytes)
            .expect("failed to extract .text from llc loop ELF32 object");
        assert!(
            text.len() >= 6 && text.ends_with(&[0x00, 0x90]),
            "expected TriCore loop machine code ending in `ret` (00 90), got: {text:02x?}"
        );
        let len = text.len();
        text[len - 2] = 0x3c;
        text[len - 1] = 0x00;

        let exec_elf = build_minimal_exec_elf32(
            EM_TRICORE,
            0,
            TRICORE_TESTBOARD_ENTRY,
            TRICORE_TESTBOARD_ENTRY,
            &text,
        );
        let res = run_tricore_elf_smoke_at(&exec_elf, "tc37x", Some(TRICORE_TESTBOARD_ENTRY + text.len() as u32 - 2), 1500)
            .expect("QEMU execution of llc-compiled TriCore loop failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit entry 0x80000000; log:\n{}",
            res.raw_log
        );
        assert_eq!(
            res.d2_value,
            Some(15),
            "expected d2 == 15 (sum 1..=5) from llc-compiled TriCore loop; log:\n{}",
            res.raw_log
        );
    }

    fn run_stage1_rustc_tricore_on_qemu(src: &str, tag: &str) -> Option<(Vec<u8>, QemuTraceResult)> {
        let rustc_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("upstream")
            .join("rust")
            .join("build")
            .join("x86_64-unknown-linux-gnu")
            .join("stage1")
            .join("bin")
            .join("rustc");
        if !rustc_path.exists() {
            eprintln!("Skipping QEMU test {tag}: {} not built yet", rustc_path.display());
            return None;
        }

        let temp_dir = PrivateTempDir::new(&format!("rustauto-{tag}"))
            .expect("failed to create private temp dir");
        let rs_path = temp_dir.path().join("input.rs");
        let obj_path = temp_dir.path().join("output.o");
        write_private_file(&rs_path, src.as_bytes()).expect("failed to write temp Rust source");

        let status = Command::new(&rustc_path)
            .arg("--target")
            .arg("tricore-tc162-unknown-none-eabi")
            .arg("--emit=obj")
            .arg("-O")
            .arg("-C")
            .arg("overflow-checks=no")
            .arg(&rs_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .expect("failed to invoke stage1 rustc");
        assert!(status.success(), "stage1 rustc exited with {status}");

        let obj_bytes = fs::read(&obj_path).expect("failed to read stage1 rustc .o");
        drop(temp_dir);

        let report = validate_for_arch(&obj_bytes, Architecture::TriCore)
            .expect("stage1 rustc output failed TriCore ELF validation");
        assert_eq!(report.arch, Architecture::TriCore);

        let mut text = extract_text_section_from_rel_elf32(&obj_bytes)
            .expect("failed to extract .text from stage1 rustc ELF32 object");
        assert!(
            text.len() >= 4 && text.ends_with(&[0x00, 0x90]),
            "expected TriCore machine code ending in `ret` (00 90), got: {text:02x?}"
        );
        let len = text.len();
        text[len - 2] = 0x3c;
        text[len - 1] = 0x00;

        let exec_elf = build_minimal_exec_elf32(
            EM_TRICORE,
            0,
            TRICORE_TESTBOARD_ENTRY,
            TRICORE_TESTBOARD_ENTRY,
            &text,
        );
        let res = run_tricore_elf_smoke_at(&exec_elf, "tc37x", Some(TRICORE_TESTBOARD_ENTRY + text.len() as u32 - 2), 1500)
            .expect("QEMU execution of stage1 rustc TriCore code failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit entry 0x80000000; log:\n{}",
            res.raw_log
        );
        Some((text, res))
    }

    #[test]
    fn test_rustc_compiled_tricore_on_qemu() {
        let src = "#![allow(internal_features)]\n\
                   #![feature(no_core, lang_items)]\n\
                   #![no_core]\n\
                   #![crate_type = \"lib\"]\n\
                   #[lang = \"pointee_sized\"] pub trait PointeeSized {}\n\
                   #[lang = \"meta_sized\"] pub trait MetaSized: PointeeSized {}\n\
                   #[lang = \"sized\"] pub trait Sized: MetaSized {}\n\
                   #[no_mangle]\n\
                   pub extern \"C\" fn ret_five() -> i32 { 5 }\n";
        let Some((text, res)) = run_stage1_rustc_tricore_on_qemu(src, "rustc-ret5") else {
            return;
        };
        assert!(
            text.starts_with(&[0x82, 0x52]),
            "unexpected TriCore machine bytes from stage1 rustc: {text:02x?}"
        );
        assert_eq!(
            res.d2_value,
            Some(5),
            "expected d2 == 5 from stage1 rustc TriCore object; log:\n{}",
            res.raw_log
        );
    }

    #[test]
    fn test_rustc_compiled_tricore_select_and_i64_on_qemu() {
        let src = "#![allow(internal_features)]\n\
                   #![feature(no_core, lang_items, intrinsics, auto_traits)]\n\
                   #![no_core]\n\
                   #![crate_type = \"lib\"]\n\
                   #[lang = \"pointee_sized\"] pub trait PointeeSized {}\n\
                   #[lang = \"meta_sized\"] pub trait MetaSized: PointeeSized {}\n\
                   #[lang = \"sized\"] pub trait Sized: MetaSized {}\n\
                   #[lang = \"copy\"] pub trait Copy {}\n\
                   #[lang = \"freeze\"] unsafe auto trait Freeze {}\n\
                   impl Copy for i32 {}\n\
                   impl Copy for u32 {}\n\
                   impl Copy for i64 {}\n\
                   #[rustc_intrinsic] const fn wrapping_add<T: Copy>(a: T, b: T) -> T;\n\
                   #[rustc_intrinsic] const unsafe fn unchecked_shr<T: Copy, U: Copy>(a: T, b: U) -> T;\n\
                   #[no_mangle]\n\
                   pub extern \"C\" fn select_i64_loop(x: i32) -> i32 {\n\
                       let mut i: i32 = wrapping_add(x, 1);\n\
                       let mut acc: i64 = 0;\n\
                       loop {\n\
                           match i {\n\
                               7 => break,\n\
                               _ => {}\n\
                           }\n\
                           let step: i64 = match i {\n\
                               1 | 3 | 5 => 0x0000_0001_8000_0005_i64,\n\
                               _ => 0x0000_0002_8000_0003_i64,\n\
                           };\n\
                           acc = wrapping_add(acc, step);\n\
                           i = wrapping_add(i, 1);\n\
                       }\n\
                       let hi = unsafe { unchecked_shr(acc, 32) } as i32;\n\
                       wrapping_add(acc as i32, hi)\n\
                   }\n";
        let Some((_text, res)) = run_stage1_rustc_tricore_on_qemu(src, "rustc-sel-i64") else {
            return;
        };
        assert_eq!(
            res.d2_value,
            Some(36),
            "expected d2 == 36 from stage1 rustc TriCore select+i64 loop; log:\n{}",
            res.raw_log
        );
    }

    #[test]
    fn test_lld_linked_tricore_nostd_exec_on_qemu() {
        let elf_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("build")
            .join("rustc")
            .join("tricore_exec_smoke.elf");
        if !elf_path.exists() {
            eprintln!(
                "Skipping test_lld_linked_tricore_nostd_exec_on_qemu: {} not built yet",
                elf_path.display()
            );
            return;
        }

        let elf_bytes = fs::read(&elf_path).expect("failed to read tricore_exec_smoke.elf");
        let report = validate_for_arch(&elf_bytes, Architecture::TriCore)
            .expect("LLD-linked TriCore ELF failed validation");
        assert_eq!(report.entry, TRICORE_TESTBOARD_ENTRY);
        let halt_pc = find_symbol_value_elf32(&elf_bytes, "_halt")
            .expect("failed to inspect ELF symtab")
            .expect("missing _halt symbol in tricore_exec_smoke.elf");

        let res = run_tricore_elf_smoke_at(&elf_bytes, "tc37x", Some(halt_pc), 2000)
            .expect("QEMU execution of LLD-linked TriCore ELF failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit _start 0x80000000; log:\n{}",
            preview_log(&res.raw_log)
        );
        assert_eq!(
            res.d2_value,
            Some(108),
            "expected d2 == 108 (0x6c) from LLD-linked #![no_std] TriCore ELF; log:\n{}",
            preview_log(&res.raw_log)
        );
    }

    #[test]
    fn test_lld_linked_tricore_fpu_exec_on_qemu() {
        let elf_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("build")
            .join("rustc")
            .join("tricore_fpu_exec.elf");
        if !elf_path.exists() {
            eprintln!(
                "Skipping test_lld_linked_tricore_fpu_exec_on_qemu: {} not built yet",
                elf_path.display()
            );
            return;
        }

        let elf_bytes = fs::read(&elf_path).expect("failed to read tricore_fpu_exec.elf");
        let report = validate_for_arch(&elf_bytes, Architecture::TriCore)
            .expect("LLD-linked TriCore FPU ELF failed validation");
        assert_eq!(report.entry, TRICORE_TESTBOARD_ENTRY);
        let halt_pc = find_symbol_value_elf32(&elf_bytes, "_halt")
            .expect("failed to inspect ELF symtab")
            .expect("missing _halt symbol in tricore_fpu_exec.elf");

        let res = run_tricore_elf_smoke_at(&elf_bytes, "tc37x", Some(halt_pc), 2000)
            .expect("QEMU execution of LLD-linked TriCore FPU ELF failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit _start 0x80000000; log:\n{}",
            preview_log(&res.raw_log)
        );
        assert_eq!(
            res.d2_value,
            Some(42),
            "expected d2 == 42 from LLD-linked #![no_std] TriCore FPU ELF; log:\n{}",
            preview_log(&res.raw_log)
        );
    }

    #[test]
    fn test_lld_linked_tricore_oz_exec_on_qemu() {
        let elf_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("build")
            .join("rustc")
            .join("tricore_exec_oz.elf");
        if !elf_path.exists() {
            eprintln!(
                "Skipping test_lld_linked_tricore_oz_exec_on_qemu: {} not built yet",
                elf_path.display()
            );
            return;
        }

        let elf_bytes = fs::read(&elf_path).expect("failed to read tricore_exec_oz.elf");
        let report = validate_for_arch(&elf_bytes, Architecture::TriCore)
            .expect("LLD-linked TriCore -Oz ELF failed validation");
        assert_eq!(report.entry, TRICORE_TESTBOARD_ENTRY);
        let halt_pc = find_symbol_value_elf32(&elf_bytes, "_halt")
            .expect("failed to inspect ELF symtab")
            .expect("missing _halt symbol in tricore_exec_oz.elf");

        let res = run_tricore_elf_smoke_at(&elf_bytes, "tc37x", Some(halt_pc), 2000)
            .expect("QEMU execution of LLD-linked TriCore -Oz ELF failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit _start 0x80000000; log:\n{}",
            preview_log(&res.raw_log)
        );
        assert_eq!(
            res.d2_value,
            Some(108),
            "expected d2 == 108 (0x6c) from LLD-linked #![no_std] TriCore -Oz ELF; log:\n{}",
            preview_log(&res.raw_log)
        );
    }

    fn run_validation_tricore_elf(elf_rel_path: &str, expected_d2: u32, timeout_ms: u64) {
        let elf_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(elf_rel_path);
        if !elf_path.exists() {
            eprintln!(
                "Skipping validation QEMU test: {} not built yet",
                elf_path.display()
            );
            return;
        }

        let elf_bytes = fs::read(&elf_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", elf_path.display()));
        let report = validate_for_arch(&elf_bytes, Architecture::TriCore)
            .unwrap_or_else(|e| panic!("{} failed TriCore ELF validation: {e}", elf_rel_path));
        assert_eq!(report.entry, TRICORE_TESTBOARD_ENTRY);
        let halt_pc = find_symbol_value_elf32(&elf_bytes, "_halt")
            .expect("failed to inspect ELF symtab")
            .unwrap_or_else(|| panic!("missing _halt symbol in {}", elf_rel_path));

        let res = run_tricore_elf_smoke_at(&elf_bytes, "tc37x", Some(halt_pc), timeout_ms)
            .unwrap_or_else(|e| panic!("QEMU execution of {} failed: {e}", elf_rel_path));
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit _start 0x80000000 for {}; log:\n{}",
            elf_rel_path,
            preview_log(&res.raw_log)
        );
        assert_eq!(
            res.d2_value,
            Some(expected_d2),
            "expected d2 == {} from {}; log:\n{}",
            expected_d2,
            elf_rel_path,
            preview_log(&res.raw_log)
        );
    }

    #[test]
    fn test_validation_tricore_atomics_on_qemu() {
        run_validation_tricore_elf("build/validation/val_atomics.elf", 37992, 5000);
    }

    #[test]
    fn test_validation_tricore_semantics_opt_matrix_on_qemu() {
        for elf in [
            "build/validation/val_core_semantics_O0.elf",
            "build/validation/val_core_semantics_O2.elf",
            "build/validation/val_core_semantics_Oz.elf",
        ] {
            run_validation_tricore_elf(elf, 3546, 5000);
        }
    }

    #[test]
    fn test_validation_tricore_coremark_bench_on_qemu() {
        for elf in [
            "build/validation/val_coremark_O2.elf",
            "build/validation/val_coremark_Oz.elf",
        ] {
            run_validation_tricore_elf(elf, 51161, 5000);
        }
    }

    #[test]
    fn test_validation_tricore_isa_ext_on_qemu() {
        run_validation_tricore_elf("build/validation/val_isa_ext.elf", 492, 5000);
    }

    #[test]
    fn test_cargo_example_tricore_on_qemu() {
        run_validation_tricore_elf("build/validation/cargo_nostd_demo.tricore.elf", 76, 5000);
    }

    #[test]
    fn test_tricore_phase6_tc162_on_qemu() {
        run_validation_tricore_elf(
            "build/rustc/tricore_phase6_tc162_qemu.elf",
            0x8a77_54ae,
            1200,
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_private_temp_dir_mode_0700_and_drop_cleanup() {
        use std::os::unix::fs::PermissionsExt;

        let dir_path = {
            let temp_dir = PrivateTempDir::new("rustauto-mode-test")
                .expect("failed to create private temp dir");
            let path = temp_dir.path().to_path_buf();
            assert!(path.is_dir(), "expected temp dir to exist: {}", path.display());

            let dir_mode = fs::metadata(&path)
                .expect("failed to stat temp dir")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700, "expected mode 0o700, got {dir_mode:o}");

            let file_path = path.join("payload.bin");
            write_private_file(&file_path, b"hello").expect("failed to create private file");
            let file_mode = fs::metadata(&file_path)
                .expect("failed to stat private file")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600, "expected mode 0o600, got {file_mode:o}");

            let err = write_private_file(&file_path, b"overwrite")
                .expect_err("create_new must reject pre-existing file");
            assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);

            path
        };

        assert!(
            !dir_path.exists(),
            "expected PrivateTempDir to be removed on drop: {}",
            dir_path.display()
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_run_tricore_elf_smoke_does_not_follow_predicted_symlink() {
        use std::os::unix::fs::symlink;

        const CHILD_ENV: &str = "RUSTAUTO_SYMLINK_REGRESSION_CHILD";
        const CANARY_ENV: &str = "RUSTAUTO_SYMLINK_CANARY_PATH";
        const SENTINEL: &[u8] = b"CANARY-MUST-NOT-BE-OVERWRITTEN\n";

        if std::env::var_os(CHILD_ENV).is_some() {
            let scratch_tmp = std::env::temp_dir();
            let canary_path = PathBuf::from(
                std::env::var_os(CANARY_ENV).expect("missing canary path env var"),
            );
            let pid = std::process::id();
            let predicted_elf = scratch_tmp.join(format!("rustauto-qemu-{pid}-1.elf"));
            symlink(&canary_path, &predicted_elf).expect("failed to create predicted symlink");

            let elf = build_tricore_smoke_elf();
            let _ = run_tricore_elf_smoke(&elf, "tc37x", 200);

            let canary_after = fs::read(&canary_path).expect("failed to read canary file");
            assert_eq!(
                canary_after, SENTINEL,
                "predicted symlink target was overwritten by run_tricore_elf_smoke"
            );

            let leftover_dirs: Vec<PathBuf> = fs::read_dir(&scratch_tmp)
                .expect("failed to list scratch TMPDIR")
                .filter_map(|e| e.ok().map(|entry| entry.path()))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("rustauto-qemu-") && p.is_dir())
                })
                .collect();
            assert!(
                leftover_dirs.is_empty(),
                "expected no leftover private temp dirs, found: {leftover_dirs:?}"
            );
            return;
        }

        let scratch_tmp = PrivateTempDir::new("rustauto-symlink-scratch")
            .expect("failed to create scratch TMPDIR");
        let canary_dir = PrivateTempDir::new("rustauto-symlink-canary")
            .expect("failed to create canary dir");
        let canary_path = canary_dir.path().join("canary.txt");
        write_private_file(&canary_path, SENTINEL).expect("failed to write canary file");

        let exe = std::env::current_exe().expect("failed to locate test binary");
        let output = Command::new(exe)
            .arg("--exact")
            .arg("tests::test_run_tricore_elf_smoke_does_not_follow_predicted_symlink")
            .arg("--nocapture")
            .env(CHILD_ENV, "1")
            .env(CANARY_ENV, &canary_path)
            .env("TMPDIR", scratch_tmp.path())
            .output()
            .expect("failed to spawn child test process");

        assert!(
            output.status.success(),
            "child regression test failed ({}):\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let canary_after = fs::read(&canary_path).expect("failed to read canary after child exit");
        assert_eq!(canary_after, SENTINEL);
    }
}
