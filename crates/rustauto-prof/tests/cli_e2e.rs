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

fn build_capture_ram_elf(dir: &std::path::Path) -> (std::path::PathBuf, u32, u32) {
    use rustauto_elf::test_support::{ProgramHeaderSpec, SymbolSpec};
    let halt_addr: u32 = 0x7010_0020;
    let buf_addr: u32 = 0x7002_0000;
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x7010_0000);
    let text = b.add_text(0x7010_0000, SHF_EXECINSTR, &[0u8; 0x300]);
    b.add_phdr(ProgramHeaderSpec::load_bytes(0x7010_0000, &[0u8; 0x300]))
        .add_func_symbol("_halt", halt_addr, 4, text)
        .add_func_symbol("control_loop", 0x7010_0100, 0x80, text)
        .add_func_symbol("pid_step", 0x7010_0200, 0x40, text)
        .add_symbol(SymbolSpec::typed("g_trace_buf", buf_addr, 4096, 0x11, text));
    let elf_path = dir.join("capture_ram.elf");
    fs::write(&elf_path, b.build()).unwrap();
    (elf_path, halt_addr, buf_addr)
}

fn make_capture_trace_bytes() -> Vec<u8> {
    let ring: SpanRingBuffer<16> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
    let clk = TestClock::new();
    clk.advance(500, 0);
    for iter in 0..2u64 {
        let _outer = ring.enter_span(0x7010_0100, &clk);
        clk.advance(100, 90);
        {
            let _inner = ring.enter_span(0x7010_0200, &clk);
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
    trace_bytes
}

fn spawn_mock_gdb_rsp_server(
    buf_addr: u32,
    ram_payload: Vec<u8>,
) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
    use rustauto_capture::{encode_hex_lower, encode_rsp_packet};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let read_pkt = |s: &mut std::net::TcpStream| -> Option<String> {
            let mut b = [0u8; 1];
            loop {
                if s.read_exact(&mut b).is_err() {
                    return None;
                }
                if b[0] == b'$' {
                    break;
                }
            }
            let mut payload = Vec::new();
            loop {
                s.read_exact(&mut b).ok()?;
                if b[0] == b'#' {
                    break;
                }
                payload.push(b[0]);
            }
            let mut csum = [0u8; 2];
            s.read_exact(&mut csum).ok()?;
            let _ = s.write_all(b"+");
            String::from_utf8(payload).ok()
        };

        while let Some(pkt) = read_pkt(&mut stream) {
            if pkt.starts_with('M') || pkt.starts_with("Z0,") || pkt.starts_with("z0,") {
                let _ = stream.write_all(&encode_rsp_packet("OK"));
            } else if pkt.starts_with('c') {
                let _ = stream.write_all(&encode_rsp_packet("S05"));
            } else if let Some(rest) = pkt.strip_prefix('m') {
                let (a_s, l_s) = rest.split_once(',').unwrap();
                let req_addr = u32::from_str_radix(a_s, 16).unwrap();
                let req_len = usize::from_str_radix(l_s, 16).unwrap();
                let off = req_addr.saturating_sub(buf_addr) as usize;
                let end = (off + req_len).min(ram_payload.len());
                let slice = if off < ram_payload.len() {
                    &ram_payload[off..end]
                } else {
                    &[]
                };
                let _ = stream.write_all(&encode_rsp_packet(&encode_hex_lower(slice)));
            } else if pkt == "D" || pkt == "k" {
                if pkt == "D" {
                    let _ = stream.write_all(&encode_rsp_packet("OK"));
                }
                break;
            } else {
                let _ = stream.write_all(&encode_rsp_packet(""));
            }
        }
    });
    (addr, handle)
}

#[test]
fn cli_capture_gdb_writes_out_chains_exports_and_gates_budget() {
    let td = PrivateTempDir::new("rustauto-prof-capture-gdb").unwrap();
    let (elf_path, _halt_addr, buf_addr) = build_capture_ram_elf(td.path());
    let trace_bytes = make_capture_trace_bytes();

    // 1. Capture + --out + --json + --chrome-trace + --folded + passing --budget
    let (addr1, srv1) = spawn_mock_gdb_rsp_server(buf_addr, trace_bytes.clone());
    let out_rapr = td.path().join("captured.rapr");
    let chrome_out = td.path().join("captured.chrome.json");
    let folded_out = td.path().join("captured.folded");
    let pass_budget = td.path().join("pass.json");
    fs::write(&pass_budget, r#"{"control_loop": 700, "pid_step": 500}"#).unwrap();

    let res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "capture",
            "--elf",
            elf_path.to_str().unwrap(),
            "--runner",
            "gdb",
            "--gdb-target",
            &addr1.to_string(),
            "--target-profile",
            "tc4d9xp",
            "--out",
            out_rapr.to_str().unwrap(),
            "--budget",
            pass_budget.to_str().unwrap(),
            "--json",
            "--chrome-trace",
            chrome_out.to_str().unwrap(),
            "--folded",
            folded_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    srv1.join().unwrap();

    assert_eq!(
        res.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    assert_eq!(fs::read(&out_rapr).unwrap(), trace_bytes);
    let stdout = String::from_utf8(res.stdout).unwrap();
    assert!(stdout.contains("\"passed\": true"), "{stdout}");
    assert!(stdout.contains("\"control_loop\""), "{stdout}");
    assert!(chrome_out.is_file());
    assert!(
        fs::read_to_string(&folded_out)
            .unwrap()
            .contains("control_loop;pid_step 800\n")
    );

    // 2. Capture with violating --budget returns exit code 1
    let (addr2, srv2) = spawn_mock_gdb_rsp_server(buf_addr, trace_bytes);
    let fail_budget = td.path().join("fail.json");
    fs::write(&fail_budget, r#"{"control_loop": 500}"#).unwrap();

    let res2 = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "capture",
            "--elf",
            elf_path.to_str().unwrap(),
            "--runner",
            "gdb",
            "--gdb-target",
            &addr2.to_string(),
            "--gdb-no-load",
            "--target-profile",
            "tc4d9xp",
            "--budget",
            fail_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    srv2.join().unwrap();

    assert_eq!(res2.status.code(), Some(1));
    let stdout2 = String::from_utf8(res2.stdout).unwrap();
    assert!(stdout2.contains("\"passed\": false"), "{stdout2}");
}

#[test]
fn cli_capture_qemu_with_mock_qemu_binary_writes_out_and_reports() {
    use std::os::unix::fs::PermissionsExt;

    let td = PrivateTempDir::new("rustauto-prof-capture-qemu").unwrap();
    let (elf_path, _halt_addr, buf_addr) = build_capture_ram_elf(td.path());
    let trace_bytes = make_capture_trace_bytes();
    let payload_path = td.path().join("mock_ram.bin");
    fs::write(&payload_path, &trace_bytes).unwrap();

    let mock_qemu = td.path().join("mock-qemu.py");
    let script = format!(
        r##"#!/usr/bin/env python3
import socket, sys
from pathlib import Path

port = None
for i, a in enumerate(sys.argv):
    if a == "-gdb" and i + 1 < len(sys.argv):
        port = int(sys.argv[i + 1].rsplit(":", 1)[1])
assert port is not None

payload = Path({payload:?}).read_bytes()
buf_addr = {buf_addr}

def pkt(s):
    cs = sum(s.encode()) & 0xff
    return f"${{s}}#{{cs:02x}}".encode()

srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", port))
srv.listen(1)
conn, _ = srv.accept()

def recv_pkt():
    while True:
        b = conn.recv(1)
        if not b:
            return None
        if b == b"$":
            break
    data = bytearray()
    while True:
        b = conn.recv(1)
        if not b:
            return None
        if b == b"#":
            break
        data.extend(b)
    conn.recv(2)
    conn.sendall(b"+")
    return data.decode()

while True:
    p = recv_pkt()
    if p is None or p == "k":
        break
    if p.startswith("Z0,"):
        conn.sendall(pkt("OK"))
    elif p.startswith("c"):
        conn.sendall(pkt("S05"))
    elif p.startswith("m"):
        a_s, l_s = p[1:].split(",")
        ra, rl = int(a_s, 16), int(l_s, 16)
        off = ra - buf_addr
        conn.sendall(pkt(payload[off:off + rl].hex()))
    else:
        conn.sendall(pkt(""))
conn.close()
srv.close()
"##,
        payload = payload_path.to_str().unwrap(),
        buf_addr = buf_addr
    );
    fs::write(&mock_qemu, script).unwrap();
    let mut perms = fs::metadata(&mock_qemu).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&mock_qemu, perms).unwrap();

    let out_rapr = td.path().join("qemu_out.rapr");
    let res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "capture",
            "--elf",
            elf_path.to_str().unwrap(),
            "--runner",
            "qemu",
            "--qemu-bin",
            mock_qemu.to_str().unwrap(),
            "--target-profile",
            "tc3xx",
            "--out",
            out_rapr.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();

    assert_eq!(
        res.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    assert_eq!(fs::read(&out_rapr).unwrap(), trace_bytes);
    let stdout = String::from_utf8(res.stdout).unwrap();
    assert!(stdout.contains("\"total_spans\": 4"), "{stdout}");
}

#[test]
fn cli_capture_winidea_with_mock_python_bridge_writes_out_and_reports() {
    let td = PrivateTempDir::new("rustauto-prof-capture-winidea").unwrap();
    let (elf_path, _halt_addr, buf_addr) = build_capture_ram_elf(td.path());
    let trace_bytes = make_capture_trace_bytes();
    let payload_path = td.path().join("winidea_ram.bin");
    fs::write(&payload_path, &trace_bytes).unwrap();

    // Create mock isystem.connect Python package on PYTHONPATH
    let mock_pkg = td.path().join("pylib").join("isystem");
    fs::create_dir_all(&mock_pkg).unwrap();
    fs::write(mock_pkg.join("__init__.py"), "").unwrap();
    let connect_py = format!(
        r#"from pathlib import Path
PAYLOAD = Path({payload:?}).read_bytes()
BUF_ADDR = {buf_addr}

class IConnectDebug:
    fMonitor = 0

class VectorBYTE(bytes):
    pass

class CValueType:
    def __init__(self, bits, val):
        self.bits = bits
        self.val = val

class ConnectionMgr:
    def connect(self, host, port): pass
    def disconnect(self): pass

class CSessionCtrl:
    def __init__(self, cmgr): pass
    def begin_attach(self): pass

class CExecutionController:
    def __init__(self, cmgr): pass
    def reset(self): pass
    def waitUntilStopped(self, ms): return True
    def runUntilAddress(self, area, addr): pass
    def run(self): pass
    def stop(self): pass

class CDataController:
    def __init__(self, cmgr): pass
    def writeMemory(self, flags, area, addr, size, width, data): pass
    def writeRegister(self, flags, name, val): pass
    def readMemory(self, flags, area, addr, size, width):
        if addr >= BUF_ADDR and addr + size <= BUF_ADDR + len(PAYLOAD):
            off = addr - BUF_ADDR
            return PAYLOAD[off:off + size]
        return bytes(size)
"#,
        payload = payload_path.to_str().unwrap(),
        buf_addr = buf_addr
    );
    fs::write(mock_pkg.join("connect.py"), connect_py).unwrap();

    let out_rapr = td.path().join("winidea_out.rapr");
    let res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .env("PYTHONPATH", td.path().join("pylib"))
        .args([
            "capture",
            "--elf",
            elf_path.to_str().unwrap(),
            "--runner",
            "winidea",
            "--target-profile",
            "tc4d9xp",
            "--out",
            out_rapr.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();

    assert_eq!(
        res.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&res.stderr)
    );
    assert_eq!(fs::read(&out_rapr).unwrap(), trace_bytes);
    let stdout = String::from_utf8(res.stdout).unwrap();
    assert!(stdout.contains("\"total_spans\": 4"), "{stdout}");
    assert!(stdout.contains("\"control_loop\""), "{stdout}");
}

#[test]
fn cli_reassemble_chunks_combines_valid_rapr_and_rejects_truncated_or_bad_magic() {
    let td = PrivateTempDir::new("rustauto-prof-chunks").unwrap();
    let (elf_path, _halt_addr, _buf_addr) = build_capture_ram_elf(td.path());
    let trace_bytes = make_capture_trace_bytes();

    // Split trace into 3 lexically ordered chunk files in a directory
    let chunks_dir = td.path().join("chunks");
    fs::create_dir_all(&chunks_dir).unwrap();
    fs::write(chunks_dir.join("001.bin"), &trace_bytes[..32]).unwrap();
    fs::write(chunks_dir.join("002.bin"), &trace_bytes[32..112]).unwrap();
    fs::write(chunks_dir.join("003.bin"), &trace_bytes[112..]).unwrap();

    let reassembled_out = td.path().join("reassembled.rapr");
    let ok_res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            "--reassemble-chunks",
            chunks_dir.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--out",
            reassembled_out.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_res.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&ok_res.stderr)
    );
    assert_eq!(fs::read(&reassembled_out).unwrap(), trace_bytes);
    let ok_stdout = String::from_utf8(ok_res.stdout).unwrap();
    assert!(ok_stdout.contains("\"total_spans\": 4"), "{ok_stdout}");

    // Truncated chunks (missing final chunk) -> rejected with clear error
    let trunc_res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            "--reassemble-chunks",
            chunks_dir.join("001.bin").to_str().unwrap(),
            "--reassemble-chunks",
            chunks_dir.join("002.bin").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(trunc_res.status.code(), Some(1));
    let trunc_stderr = String::from_utf8(trunc_res.stderr).unwrap();
    assert!(trunc_stderr.contains("truncated trace"), "{trunc_stderr}");

    // Invalid-magic chunks -> rejected with clear error
    let bad_dir = td.path().join("bad_magic");
    fs::create_dir_all(&bad_dir).unwrap();
    let mut bad_bytes = trace_bytes;
    bad_bytes[0..4].copy_from_slice(b"XXXX");
    fs::write(bad_dir.join("001.bin"), &bad_bytes[..40]).unwrap();
    fs::write(bad_dir.join("002.bin"), &bad_bytes[40..]).unwrap();

    let bad_res = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args(["report", "--reassemble-chunks", bad_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(bad_res.status.code(), Some(1));
    let bad_stderr = String::from_utf8(bad_res.stderr).unwrap();
    assert!(bad_stderr.contains("invalid trace magic"), "{bad_stderr}");
}

#[test]
fn cli_check_fails_closed_on_wrapped_tricore_ccnt_trace_by_default() {
    use rustauto_profile::timing::{SPAN_FLAG_OVERFLOW, SpanRecord};

    let td = PrivateTempDir::new("rustauto-prof-overflow-e2e").unwrap();
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
    b.add_func_symbol("control_loop", 0x8000_0100, 0x80, text);
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let ring: SpanRingBuffer<8> = SpanRingBuffer::new(TraceArch::TriCore, 300_000_000);
    assert!(ring.record_span(SpanRecord {
        func_addr: 0x8000_0100,
        caller_addr: 0,
        start_cycles: 0x7fff_ff00,
        end_cycles: 0x0000_0100,
        instructions: 0,
        core_id: 0,
        depth: 0,
        flags: SPAN_FLAG_OVERFLOW,
        reserved: 0,
    }));
    let mut trace_bytes = vec![0u8; ring.buffer_size()];
    ring.write_buffer(&mut trace_bytes).unwrap();
    let trace_path = td.path().join("wrapped.rapr");
    fs::write(&trace_path, trace_bytes).unwrap();

    // Flat 100-cycle budget must fail closed with exit code 1 and overflow_spans violation.
    let flat_budget = td.path().join("flat.json");
    fs::write(&flat_budget, r#"{"control_loop": 100}"#).unwrap();
    let fail_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            flat_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        fail_out.status.code(),
        Some(1),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&fail_out.stdout),
        String::from_utf8_lossy(&fail_out.stderr)
    );
    let fail_stdout = String::from_utf8(fail_out.stdout).unwrap();
    assert!(fail_stdout.contains("\"passed\": false"), "{fail_stdout}");
    assert!(
        fail_stdout.contains("\"kind\": \"overflow_spans\""),
        "{fail_stdout}"
    );
    assert!(
        fail_stdout.contains("\"overflow_spans\": 1"),
        "{fail_stdout}"
    );

    // Explicit opt-out via "fail_on_overflow": false exits 0.
    let opt_out_budget = td.path().join("opt_out.json");
    fs::write(
        &opt_out_budget,
        r#"{"functions": {"control_loop": 100}, "fail_on_overflow": false}"#,
    )
    .unwrap();
    let pass_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            opt_out_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        pass_out.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&pass_out.stdout),
        String::from_utf8_lossy(&pass_out.stderr)
    );
    let pass_stdout = String::from_utf8(pass_out.stdout).unwrap();
    assert!(pass_stdout.contains("\"passed\": true"), "{pass_stdout}");
}

#[test]
fn cli_check_fails_closed_on_missing_symbols_with_elf_hint_and_supports_opt_out() {
    let td = PrivateTempDir::new("rustauto-prof-missing-syms").unwrap();
    let (elf_path, trace_path) = write_test_fixtures(td.path());

    // 1. Named symbol budget without --elf -> exit 1, missing_symbol violation, and --elf hint.
    let named_budget = td.path().join("named.json");
    fs::write(&named_budget, r#"{"control_loop": 100}"#).unwrap();

    let table_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--budget",
            named_budget.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(table_out.status.code(), Some(1));
    let table_stdout = String::from_utf8(table_out.stdout).unwrap();
    assert!(table_stdout.contains("missing_symbol"), "{table_stdout}");
    assert!(table_stdout.contains("control_loop"), "{table_stdout}");
    assert!(table_stdout.contains("--elf <PATH>"), "{table_stdout}");
    assert!(
        table_stdout.contains("0/1 budgeted function(s) matched, 1 missing"),
        "{table_stdout}"
    );

    // Same check with --json -> valid JSON on stdout with matched/missing counts, hint on stderr.
    let json_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--budget",
            named_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(json_out.status.code(), Some(1));
    let json_stdout = String::from_utf8(json_out.stdout).unwrap();
    let parsed_json = parse_json(&json_stdout).unwrap();
    let JsonValue::Object(root) = parsed_json else {
        panic!("expected JSON object");
    };
    let Some(JsonValue::Object(bc)) = root.get("budget_check") else {
        panic!("expected budget_check object");
    };
    assert_eq!(bc.get("passed"), Some(&JsonValue::Bool(false)));
    assert_eq!(
        bc.get("checked_functions").and_then(JsonValue::as_u64),
        Some(1)
    );
    assert_eq!(
        bc.get("matched_functions").and_then(JsonValue::as_u64),
        Some(0)
    );
    assert_eq!(
        bc.get("missing_functions").and_then(JsonValue::as_u64),
        Some(1)
    );
    assert!(json_stdout.contains("\"missing_symbol\""), "{json_stdout}");
    let json_stderr = String::from_utf8(json_out.stderr).unwrap();
    assert!(json_stderr.contains("--elf <PATH>"), "{json_stderr}");

    // 2. Raw hex address budget without --elf -> passes without requiring --elf.
    let hex_budget = td.path().join("hex.json");
    fs::write(&hex_budget, r#"{"0x80000100": 700, "0x80000200": 500}"#).unwrap();
    let hex_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--budget",
            hex_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        hex_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&hex_out.stderr)
    );
    let hex_stdout = String::from_utf8(hex_out.stdout).unwrap();
    assert!(hex_stdout.contains("\"passed\": true"), "{hex_stdout}");
    assert!(
        hex_stdout.contains("\"matched_functions\": 2"),
        "{hex_stdout}"
    );
    assert!(
        hex_stdout.contains("\"missing_functions\": 0"),
        "{hex_stdout}"
    );

    // 3. Partial trace opt-out via --allow-missing-symbols CLI flag.
    let partial_budget = td.path().join("partial.json");
    fs::write(
        &partial_budget,
        r#"{"control_loop": 700, "unexecuted_fn": 200}"#,
    )
    .unwrap();
    let cli_opt_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            partial_budget.to_str().unwrap(),
            "--allow-missing-symbols",
        ])
        .output()
        .unwrap();
    assert_eq!(
        cli_opt_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&cli_opt_out.stderr)
    );
    let cli_opt_stdout = String::from_utf8(cli_opt_out.stdout).unwrap();
    assert!(
        cli_opt_stdout
            .contains("Budget check: PASS (1/2 budgeted function(s) matched, 1 missing allowed)"),
        "{cli_opt_stdout}"
    );

    // 4. Partial trace opt-out via structured budget JSON "allow_missing": true.
    let json_opt_budget = td.path().join("partial_json.json");
    fs::write(
        &json_opt_budget,
        r#"{"functions": {"control_loop": 700, "unexecuted_fn": 200}, "allow_missing": true}"#,
    )
    .unwrap();
    let json_opt_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            json_opt_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        json_opt_out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&json_opt_out.stderr)
    );
    let json_opt_stdout = String::from_utf8(json_opt_out.stdout).unwrap();
    assert!(
        json_opt_stdout.contains("\"passed\": true"),
        "{json_opt_stdout}"
    );
    assert!(
        json_opt_stdout.contains("\"matched_functions\": 1"),
        "{json_opt_stdout}"
    );
    assert!(
        json_opt_stdout.contains("\"missing_functions\": 1"),
        "{json_opt_stdout}"
    );
}

#[test]
fn cli_check_writes_stderr_diagnostics_under_folded_and_chrome_trace_formats() {
    let td = PrivateTempDir::new("rustauto-prof-stderr-diag").unwrap();
    let (elf_path, trace_path) = write_test_fixtures(td.path());

    // 1. Failing max_cycles budget under --format folded: stdout is valid folded stacks, stderr has summary.
    let fail_budget = td.path().join("fail.json");
    fs::write(&fail_budget, r#"{"control_loop": 500}"#).unwrap();
    let folded_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            fail_budget.to_str().unwrap(),
            "--format",
            "folded",
        ])
        .output()
        .unwrap();
    assert_eq!(folded_out.status.code(), Some(1));
    let folded_stdout = String::from_utf8(folded_out.stdout).unwrap();
    assert_eq!(
        folded_stdout,
        "control_loop 300\ncontrol_loop;pid_step 800\n"
    );
    let folded_stderr = String::from_utf8(folded_out.stderr).unwrap();
    assert!(
        folded_stderr.contains("Budget check: FAIL"),
        "{folded_stderr}"
    );
    assert!(
        folded_stderr.contains("control_loop (max_cycles)"),
        "{folded_stderr}"
    );
    assert!(folded_stderr.contains("limit 500"), "{folded_stderr}");

    // 2. Failing missing_symbol budget without --elf under --format chrome-trace:
    //    stdout is strictly valid Chrome Trace JSON, stderr has missing_symbol + --elf hint.
    let missing_budget = td.path().join("missing.json");
    fs::write(&missing_budget, r#"{"control_loop": 500}"#).unwrap();
    let chrome_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            trace_path.to_str().unwrap(),
            "--budget",
            missing_budget.to_str().unwrap(),
            "--format",
            "chrome-trace",
        ])
        .output()
        .unwrap();
    assert_eq!(chrome_out.status.code(), Some(1));
    let chrome_stdout = String::from_utf8(chrome_out.stdout).unwrap();
    let chrome_json = parse_json(&chrome_stdout).unwrap();
    let JsonValue::Object(chrome_root) = chrome_json else {
        panic!("expected valid Chrome Trace JSON object on stdout");
    };
    assert!(chrome_root.contains_key("traceEvents"));
    let chrome_stderr = String::from_utf8(chrome_out.stderr).unwrap();
    assert!(
        chrome_stderr.contains("Budget check: FAIL"),
        "{chrome_stderr}"
    );
    assert!(
        chrome_stderr.contains("control_loop (missing_symbol)"),
        "{chrome_stderr}"
    );
    assert!(chrome_stderr.contains("--elf <PATH>"), "{chrome_stderr}");
}

type RawSpan = (u32, u32, u64, u64, u64, u16, u16, u16);

fn write_raw_rapr_trace(path: &std::path::Path, arch_id: u32, cpu_hz: u32, spans: &[RawSpan]) {
    let mut bytes = Vec::with_capacity(32 + spans.len() * 40);
    bytes.extend_from_slice(b"RAPR");
    bytes.extend_from_slice(&1u16.to_le_bytes()); // version
    bytes.extend_from_slice(&1u16.to_le_bytes()); // flags (has instructions)
    bytes.extend_from_slice(&arch_id.to_le_bytes());
    bytes.extend_from_slice(&cpu_hz.to_le_bytes());
    bytes.extend_from_slice(&(spans.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes()); // dropped
    bytes.extend_from_slice(&40u32.to_le_bytes()); // record_size
    bytes.extend_from_slice(&0u32.to_le_bytes()); // reserved
    for &(func_addr, caller_addr, start, end, insns, core_id, depth, flags) in spans {
        bytes.extend_from_slice(&func_addr.to_le_bytes());
        bytes.extend_from_slice(&caller_addr.to_le_bytes());
        bytes.extend_from_slice(&start.to_le_bytes());
        bytes.extend_from_slice(&end.to_le_bytes());
        bytes.extend_from_slice(&insns.to_le_bytes());
        bytes.extend_from_slice(&core_id.to_le_bytes());
        bytes.extend_from_slice(&depth.to_le_bytes());
        bytes.extend_from_slice(&flags.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

#[test]
fn cli_report_shows_self_time_per_core_and_core_filter() {
    let td = PrivateTempDir::new("rustauto-prof-self-per-core").unwrap();
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
    b.add_func_symbol("control_loop", 0x8000_0100, 0x80, text)
        .add_func_symbol("pid_step", 0x8000_0200, 0x40, text);
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let trace_path = td.path().join("multicore.rapr");
    write_raw_rapr_trace(
        &trace_path,
        1, // TriCore
        300_000_000,
        &[
            // Core 0: control_loop(400) -> pid_step(100) => control_loop self=300, pid_step self=100
            (0x8000_0100, 0, 100, 500, 200, 0, 0, 0),
            (0x8000_0200, 0x8000_0100, 200, 300, 80, 0, 1, 0),
            // Core 1: control_loop(1000) -> pid_step(850) => control_loop self=150, pid_step self=850
            (0x8000_0100, 0, 100, 1100, 600, 1, 0, 0),
            (0x8000_0200, 0x8000_0100, 150, 1000, 500, 1, 1, 0),
        ],
    );

    // 1. --per-core --sort self-max table output
    let per_core_table = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--per-core",
            "--sort",
            "self-max",
        ])
        .output()
        .unwrap();
    assert!(per_core_table.status.success());
    let table_str = String::from_utf8(per_core_table.stdout).unwrap();
    assert!(table_str.contains("Core"), "{table_str}");
    assert!(table_str.contains("SelfMax"), "{table_str}");
    assert!(table_str.contains("850"), "{table_str}");

    // 2. --core 1 --json emits partial snapshot with only core 1 spans
    let core1_json_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            trace_path.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--core",
            "1",
            "--sort",
            "self-max",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(core1_json_out.status.success());
    let core1_str = String::from_utf8(core1_json_out.stdout).unwrap();
    let core1_val = parse_json(&core1_str).unwrap();
    let JsonValue::Object(root) = core1_val else {
        panic!("expected JSON object");
    };
    assert_eq!(root.get("total_spans").and_then(JsonValue::as_u64), Some(2));
    let sf = root
        .get("snapshot_filters")
        .and_then(JsonValue::as_object)
        .unwrap();
    assert_eq!(sf.get("is_partial"), Some(&JsonValue::Bool(true)));
    assert_eq!(sf.get("core_id").and_then(JsonValue::as_u64), Some(1));
    let funcs = root.get("functions").and_then(JsonValue::as_array).unwrap();
    assert_eq!(funcs.len(), 2);
    let first = funcs[0].as_object().unwrap();
    assert_eq!(
        first.get("name").and_then(JsonValue::as_str),
        Some("pid_step")
    );
    assert_eq!(first.get("core_id").and_then(JsonValue::as_u64), Some(1));
    assert_eq!(
        first.get("self_max_cycles").and_then(JsonValue::as_u64),
        Some(850)
    );
}

#[test]
fn cli_diff_and_delta_gating_work_with_rapr_and_json_baselines_and_reject_partial_snapshots() {
    let td = PrivateTempDir::new("rustauto-prof-diff-e2e").unwrap();
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x400]);
    b.add_func_symbol("control_loop", 0x8000_0100, 0x80, text)
        .add_func_symbol("pid_step", 0x8000_0200, 0x40, text)
        .add_func_symbol("new_filter", 0x8000_0300, 0x40, text);
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let old_trace = td.path().join("old.rapr");
    write_raw_rapr_trace(
        &old_trace,
        1,
        200_000_000,
        &[
            (0x8000_0100, 0, 100, 500, 200, 0, 0, 0),
            (0x8000_0200, 0x8000_0100, 200, 400, 150, 0, 1, 0),
        ],
    );

    let new_trace = td.path().join("new.rapr");
    write_raw_rapr_trace(
        &new_trace,
        1,
        300_000_000,
        &[
            // control_loop grew from 400 -> 500 (+100 / +25%), self grew 200 -> 260 (+60 / +30%)
            (0x8000_0100, 0, 100, 600, 250, 0, 0, 0),
            // pid_step grew from 200 -> 240 (+40 / +20%)
            (0x8000_0200, 0x8000_0100, 200, 440, 180, 0, 1, 0),
            // added function
            (0x8000_0300, 0, 700, 820, 90, 0, 0, 0),
        ],
    );

    // 1. Generate unfiltered JSON snapshot from old_trace and filtered snapshot with --core 0.
    let full_snap = td.path().join("old_full.json");
    let snap_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            old_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(snap_out.status.success());
    fs::write(&full_snap, &snap_out.stdout).unwrap();

    let partial_snap = td.path().join("old_partial.json");
    let part_out = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "report",
            old_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--core",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(part_out.status.success());
    fs::write(&partial_snap, &part_out.stdout).unwrap();

    // 2. diff <old.rapr> <new.rapr> --json detects cpu_hz change and deltas.
    let diff_rapr = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "diff",
            old_trace.to_str().unwrap(),
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(diff_rapr.status.code(), Some(0));
    let diff_json = parse_json(&String::from_utf8(diff_rapr.stdout).unwrap()).unwrap();
    let root = diff_json.as_object().unwrap();
    assert_eq!(root.get("cpu_hz_changed"), Some(&JsonValue::Bool(true)));
    let funcs = root.get("functions").and_then(JsonValue::as_array).unwrap();
    assert_eq!(funcs.len(), 3);

    // 3. diff <old_full.json> <new.rapr> --max-delta control_loop:50 exits 1 on regression.
    let diff_fail = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "diff",
            full_snap.to_str().unwrap(),
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--max-delta",
            "control_loop:50",
        ])
        .output()
        .unwrap();
    assert_eq!(diff_fail.status.code(), Some(1));
    let diff_fail_stdout = String::from_utf8(diff_fail.stdout).unwrap();
    assert!(
        diff_fail_stdout.contains("Budget check: FAIL"),
        "{diff_fail_stdout}"
    );
    assert!(
        diff_fail_stdout.contains("max_delta_cycles"),
        "{diff_fail_stdout}"
    );

    // 4. check <new.rapr> --baseline <old_full.json> --max-delta control_loop:120 passes (exit 0).
    let check_pass = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--baseline",
            full_snap.to_str().unwrap(),
            "--max-delta",
            "control_loop:120",
        ])
        .output()
        .unwrap();
    assert_eq!(check_pass.status.code(), Some(0));

    // 5. Partial JSON snapshot as baseline fails closed with exit 1 and actionable message.
    let partial_fail = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "diff",
            partial_snap.to_str().unwrap(),
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(partial_fail.status.code(), Some(1));
    let partial_stderr = String::from_utf8(partial_fail.stderr).unwrap();
    assert!(partial_stderr.contains("partial"), "{partial_stderr}");

    // 6. Delta rules without --baseline fail closed with exit 1.
    let no_base_flag = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--max-delta",
            "control_loop:50",
        ])
        .output()
        .unwrap();
    assert_eq!(no_base_flag.status.code(), Some(1));
    let no_base_stdout = String::from_utf8(no_base_flag.stdout).unwrap();
    assert!(
        no_base_stdout.contains("missing_baseline"),
        "{no_base_stdout}"
    );

    let delta_budget = td.path().join("delta_budget.json");
    fs::write(
        &delta_budget,
        r#"{"functions": {"control_loop": {"max_delta_percent": 10.0}}}"#,
    )
    .unwrap();
    let no_base_budget = Command::new(env!("CARGO_BIN_EXE_rustauto-prof"))
        .args([
            "check",
            new_trace.to_str().unwrap(),
            "--elf",
            elf_path.to_str().unwrap(),
            "--budget",
            delta_budget.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(no_base_budget.status.code(), Some(1));
    let no_base_json = String::from_utf8(no_base_budget.stdout).unwrap();
    assert!(no_base_json.contains("missing_baseline"), "{no_base_json}");
}
