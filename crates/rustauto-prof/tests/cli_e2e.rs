use rustauto_elf::test_support::Elf32Builder;
use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_EXECINSTR};
use rustauto_profile::timing::{CycleSource, SpanRingBuffer, TraceArch};
use rustauto_targets::json::{JsonValue, parse_json};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

struct TestClock {
    cycles: AtomicU64,
    insns: AtomicU64,
}

impl TestClock {
    const fn new() -> Self {
        Self {
            cycles: AtomicU64::new(0),
            insns: AtomicU64::new(0),
        }
    }
    fn advance(&self, dc: u64, di: u64) {
        self.cycles.fetch_add(dc, Ordering::Relaxed);
        self.insns.fetch_add(di, Ordering::Relaxed);
    }
}

impl CycleSource for TestClock {
    fn read_cycles(&self) -> u64 {
        self.cycles.load(Ordering::Relaxed)
    }
    fn read_instructions(&self) -> u64 {
        self.insns.load(Ordering::Relaxed)
    }
}

fn write_test_fixtures(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
    b.add_func_symbol("control_loop", 0x8000_0100, 0x80, text)
        .add_func_symbol("pid_step", 0x8000_0200, 0x40, text);
    let elf_path = dir.join("ecu.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let ring: SpanRingBuffer<16> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
    let clk = TestClock::new();
    clk.advance(500, 0);
    for iter in 0..2u64 {
        let _outer = ring.enter_span(0x8000_0100, &clk);
        clk.advance(100, 90);
        {
            let _inner = ring.enter_span(0x8000_0200, &clk);
            clk.advance(300 + iter * 200, 270 + iter * 180);
        }
        clk.advance(50, 45);
    }
    let mut scratch = [0u8; 40];
    let mut trace_bytes = Vec::new();
    ring.stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
        trace_bytes.extend_from_slice(chunk);
        Ok(())
    })
    .unwrap();
    let trace_path = dir.join("trace.rapr");
    fs::write(&trace_path, trace_bytes).unwrap();
    (elf_path, trace_path)
}

#[test]
fn cli_report_exports_json_chrome_trace_and_folded_stacks() {
    let td = PrivateTempDir::new("rustauto-prof-e2e").unwrap();
    let (elf_path, trace_path) = write_test_fixtures(td.path());
    let chrome_path = td.path().join("timeline.json");
    let folded_path = td.path().join("stacks.folded");

    let output = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--json",
            "--chrome-trace",
            chrome_path.to_str().unwrap(),
            "--folded",
            folded_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let json = parse_json(&stdout).unwrap();
    let JsonValue::Object(root) = json else {
        panic!("expected JSON object");
    };
    assert_eq!(root.get("total_spans").and_then(JsonValue::as_u64), Some(4));

    let chrome = fs::read_to_string(&chrome_path).unwrap();
    assert!(matches!(parse_json(&chrome).unwrap(), JsonValue::Object(_)));

    let folded = fs::read_to_string(&folded_path).unwrap();
    assert!(folded.contains("control_loop 300\n"), "{folded}");
    assert!(folded.contains("control_loop;pid_step 800\n"), "{folded}");
}

#[test]
fn cli_check_budget_exits_zero_on_pass_and_nonzero_on_violation() {
    let td = PrivateTempDir::new("rustauto-prof-budget").unwrap();
    let (elf_path, trace_path) = write_test_fixtures(td.path());

    let pass_budget = td.path().join("pass.json");
    fs::write(&pass_budget, r#"{"control_loop": 700, "pid_step": 500}"#).unwrap();
    let pass_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            pass_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(pass_out.status.code(), Some(0));
    let pass_str = String::from_utf8(pass_out.stdout).unwrap();
    assert!(pass_str.contains("\"passed\": true"), "{pass_str}");

    let fail_budget = td.path().join("fail.json");
    fs::write(&fail_budget, r#"{"control_loop": 600, "pid_step": 450}"#).unwrap();
    let fail_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            fail_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_str = String::from_utf8(fail_out.stdout).unwrap();
    assert!(fail_str.contains("\"passed\": false"), "{fail_str}");
    assert!(fail_str.contains("\"control_loop\""), "{fail_str}");
    assert!(fail_str.contains("\"pid_step\""), "{fail_str}");
}

#[test]
fn cli_overlapping_ranges_and_matching_format_flags_preserve_parity() {
    let td = PrivateTempDir::new("rustauto-prof-overlap-parity").unwrap();

    // Build an ELF with overlapping STT_FUNC ranges.
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
    b.add_func_symbol("outer_fn", 0x8000_0100, 0x80, text)
        .add_func_symbol("overlap_tail", 0x8000_0140, 0x80, text);
    let elf_path = td.path().join("overlap.elf");
    fs::write(&elf_path, b.build()).unwrap();

    // Emit spans at interior addresses:
    // - 0x8000_0150 is inside both outer_fn [0x100, 0x180) and overlap_tail [0x140, 0x1c0)
    //   -> first-match precedence resolves to outer_fn.
    // - 0x8000_0190 is only inside overlap_tail [0x140, 0x1c0) -> resolves to overlap_tail.
    let ring: SpanRingBuffer<16> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
    let clk = TestClock::new();
    clk.advance(100, 0);
    {
        let _outer = ring.enter_span(0x8000_0150, &clk);
        clk.advance(80, 60);
        {
            let _inner = ring.enter_span(0x8000_0190, &clk);
            clk.advance(120, 100);
        }
        clk.advance(40, 30);
    }
    let mut scratch = [0u8; 40];
    let mut trace_bytes = Vec::new();
    ring.stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
        trace_bytes.extend_from_slice(chunk);
        Ok(())
    })
    .unwrap();
    let trace_path = td.path().join("overlap.rapr");
    fs::write(&trace_path, trace_bytes).unwrap();

    // 1. Matching --format chrome-trace and --chrome-trace <PATH>
    let chrome_path = td.path().join("out.chrome.json");
    let chrome_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--format",
            "chrome-trace",
            "--chrome-trace",
            chrome_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        chrome_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&chrome_out.stderr)
    );
    let chrome_stdout = String::from_utf8(chrome_out.stdout).unwrap();
    let chrome_file = fs::read_to_string(&chrome_path).unwrap();
    assert_eq!(chrome_stdout, chrome_file);
    assert!(
        chrome_stdout.contains("\"name\": \"outer_fn\""),
        "{chrome_stdout}"
    );
    assert!(
        chrome_stdout.contains("\"name\": \"overlap_tail\""),
        "{chrome_stdout}"
    );

    // 2. Matching --format folded and --folded <PATH>
    let folded_path = td.path().join("out.folded");
    let folded_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--format",
            "folded",
            "--folded",
            folded_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        folded_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&folded_out.stderr)
    );
    let folded_stdout = String::from_utf8(folded_out.stdout).unwrap();
    let folded_file = fs::read_to_string(&folded_path).unwrap();
    assert_eq!(folded_stdout, folded_file);
    assert_eq!(folded_stdout, "outer_fn 120\nouter_fn;overlap_tail 120\n");

    // 3. --format folded with --budget still evaluates budget and fails on violation
    let budget_path = td.path().join("budget.json");
    fs::write(&budget_path, r#"{"outer_fn": 200}"#).unwrap();
    let budget_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            budget_path.to_str().unwrap(),
            "--format",
            "folded",
        ])
        .output()
        .unwrap();
    assert_eq!(budget_out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8(budget_out.stdout).unwrap(),
        "outer_fn 120\nouter_fn;overlap_tail 120\n"
    );
}
