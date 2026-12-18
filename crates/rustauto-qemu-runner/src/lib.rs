use rustauto_elf::{build_minimal_exec_elf32, validate_for_arch, EM_TRICORE};
use rustauto_targets::Architecture;
use std::fs;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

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
    validate_for_arch(elf_bytes, Architecture::TriCore)?;

    let pid = std::process::id();
    let elf_path = std::env::temp_dir().join(format!("rustauto-qemu-{pid}.elf"));
    let log_path = std::env::temp_dir().join(format!("rustauto-qemu-{pid}.log"));

    let _ = fs::remove_file(&log_path);
    fs::write(&elf_path, elf_bytes)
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
        .arg("in_asm,cpu")
        .arg("-D")
        .arg(&log_path)
        .arg("-kernel")
        .arg(&elf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            let _ = fs::remove_file(&elf_path);
            format!("failed to spawn qemu-system-tricore: {e}")
        })?;

    let start = Instant::now();
    let deadline = Duration::from_millis(timeout_ms);
    let mut raw_log = String::new();

    while start.elapsed() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            let _ = fs::remove_file(&elf_path);
            let _ = fs::remove_file(&log_path);
            return Err(format!("qemu-system-tricore exited unexpectedly with {status}"));
        }
        if let Ok(contents) = fs::read_to_string(&log_path) {
            if contents.contains("80000004") && parse_d2_from_log(&contents).is_some() {
                raw_log = contents;
                break;
            }
            raw_log = contents;
        }
        thread::sleep(Duration::from_millis(25));
    }

    let _ = child.kill();
    let _ = child.wait();

    if raw_log.is_empty() {
        raw_log = fs::read_to_string(&log_path).unwrap_or_default();
    }

    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&log_path);

    let pc_visited_entry = raw_log.contains("80000000");
    let d2_value = parse_d2_from_log(&raw_log);

    Ok(QemuTraceResult {
        raw_log,
        pc_visited_entry,
        d2_value,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::extract_text_section_from_rel_elf32;
    use std::path::PathBuf;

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

    #[test]
    fn test_llc_compiled_tricore_ret_five_on_qemu() {
        let llc_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("build")
            .join("llvm")
            .join("bin")
            .join("llc");
        if !llc_path.exists() {
            eprintln!(
                "Skipping test_llc_compiled_tricore_ret_five_on_qemu: {} not built yet",
                llc_path.display()
            );
            return;
        }

        let pid = std::process::id();
        let ll_path = std::env::temp_dir().join(format!("rustauto-ret5-{pid}.ll"));
        let obj_path = std::env::temp_dir().join(format!("rustauto-ret5-{pid}.o"));
        let ir = "target datalayout = \"e-m:e-p:32:32-i64:32-n32-S64\"\n\
                  target triple = \"tricore-unknown-none-eabi\"\n\n\
                  define i32 @ret_five() {\n\
                  entry:\n\
                    ret i32 5\n\
                  }\n";
        fs::write(&ll_path, ir).expect("failed to write temp IR");

        let status = Command::new(&llc_path)
            .arg("-mtriple=tricore-unknown-none-eabi")
            .arg("-mcpu=tc37x")
            .arg("-filetype=obj")
            .arg(&ll_path)
            .arg("-o")
            .arg(&obj_path)
            .status()
            .expect("failed to invoke llc");
        let _ = fs::remove_file(&ll_path);
        assert!(status.success(), "llc exited with {status}");

        let obj_bytes = fs::read(&obj_path).expect("failed to read llc output .o");
        let _ = fs::remove_file(&obj_path);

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
        let res = run_tricore_elf_smoke(&exec_elf, "tc37x", 1500)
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
}
