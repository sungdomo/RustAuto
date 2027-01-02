pub mod external;
pub mod flash;
pub mod gdb;

use rustauto_elf::{
    EM_TRICORE, build_minimal_exec_elf32, find_symbol_value_elf32, validate_for_arch,
};
use rustauto_targets::Architecture;
use rustauto_targets::temp_fs::{PrivateTempDir, write_private_file};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

pub(crate) fn wait_child_with_timeout(
    child: &mut Child,
    timeout: Duration,
) -> io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(None);
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        }
    }
}

pub const TRICORE_TESTBOARD_ENTRY: u32 = 0x8000_0000;
pub const DEFAULT_TRICORE_CPU: &str = "tc37x";
pub const DEFAULT_TRICORE_MACHINE: &str = "tricore_testboard";
pub const DEFAULT_RH850_MACHINE: &str = "rh850-u2b";
pub const DEFAULT_RH850_CPU: &str = "g4mh2";
pub const DEFAULT_GDB_PORT: u16 = 1234;
pub const SEGGER_RTT_SYMBOL: &str = "_SEGGER_RTT";
pub const SEGGER_RTT_DROPPED_SYMBOL: &str = "_rustauto_rtt_dropped";
pub const DEFAULT_RTT_POLL_INTERVAL_MS: u64 = 50;
const SEGGER_RTT_MAGIC: &[u8; 10] = b"SEGGER RTT";
pub(crate) const SEGGER_RTT_CB_MIN_SIZE_32: usize = 48;
pub(crate) const SEGGER_RTT_CB_SIZE_32: usize = 72;
pub(crate) const SEGGER_RTT_DESC_SIZE_32: usize = 24;
pub(crate) const MAX_RTT_BUFFER_SIZE: u32 = 64 * 1024;
const MAX_QMP_EVENT_LINES: usize = 64;
const MAX_TRACE_LOG_BYTES: u64 = 32 * 1024 * 1024;
const TRACE_READ_CHUNK_BYTES: usize = 64 * 1024;

/// Resolves the QEMU TriCore executable path from `RUSTAUTO_QEMU_BIN` or defaults to
/// `"qemu-system-tricore"`.
pub fn qemu_tricore_bin() -> String {
    std::env::var("RUSTAUTO_QEMU_BIN")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "qemu-system-tricore".to_string())
}

/// Resolves the QEMU RH850 executable path from `QEMU_RH850`, `RUSTAUTO_QEMU_RH850_BIN`,
/// `PATH`, or `~/bin/qemu-system-rh850`.
pub fn qemu_rh850_bin() -> Option<String> {
    for key in ["QEMU_RH850", "RUSTAUTO_QEMU_RH850_BIN"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && Path::new(trimmed).is_file() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join("qemu-system-rh850");
            if cand.is_file() {
                return Some(cand.display().to_string());
            }
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let cand = PathBuf::from(home).join("bin").join("qemu-system-rh850");
        if cand.is_file() {
            return Some(cand.display().to_string());
        }
    }
    None
}

/// Parses the last `r10=0xXXXXXXXX` register dump following `pc=0x{target_pc:08x}`
/// in a `qemu-system-rh850 -d cpu` trace log.
pub fn parse_rh850_r10_at_pc(log: &str, target_pc: u32) -> Option<u32> {
    let prefix = format!("pc=0x{target_pc:08x}");
    let mut in_target = false;
    let mut r10 = None;
    for line in log.lines() {
        let t = line.trim();
        if t.starts_with("pc=") {
            in_target = t.starts_with(&prefix)
                && t.as_bytes()
                    .get(prefix.len())
                    .is_none_or(|b| b.is_ascii_whitespace());
            continue;
        }
        if in_target && let Some(pos) = t.find("r10=0x") {
            let start = pos + 6;
            if let Some(hex_slice) = t.get(start..start + 8)
                && let Ok(val) = u32::from_str_radix(hex_slice, 16)
            {
                r10 = Some(val);
            }
        }
    }
    r10
}

/// Maps RustAuto RH850 CPU names (`rh850g4mh`, `rh850g4mh-fxu`, `rh850g3m`, `rh850g3kh`)
/// to a valid `qemu-system-rh850` `-cpu` model, passing through explicit QEMU CPU models.
pub fn map_rh850_qemu_cpu(cpu: &str) -> &str {
    let trimmed = cpu.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "rh850g4mh" | "rh850g4mh-fxu" | "rh850g3m" | "rh850g3kh" => DEFAULT_RH850_CPU,
        _ => trimmed,
    }
}

/// Validates an RH850 ELF32 image and executes it on `qemu-system-rh850` until `halt_symbol`
/// is reached, returning the value of `r10`.
pub fn run_rh850_elf_capture_r10(
    elf_path: &Path,
    halt_symbol: &str,
    timeout: Duration,
) -> Result<u32, String> {
    run_rh850_elf_capture_r10_for_machine(
        elf_path,
        DEFAULT_RH850_MACHINE,
        DEFAULT_RH850_CPU,
        halt_symbol,
        timeout,
    )
}

/// Validates an RH850 ELF32 image and executes it on `qemu-system-rh850` with an explicit
/// machine (`-M`) and CPU (`-cpu`, mapped via [`map_rh850_qemu_cpu`]) until `halt_symbol`
/// is reached, returning the value of `r10`.
pub fn run_rh850_elf_capture_r10_for_machine(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    halt_symbol: &str,
    timeout: Duration,
) -> Result<u32, String> {
    let qemu_bin = qemu_rh850_bin().ok_or_else(|| {
        "qemu-system-rh850 not found (set QEMU_RH850 or RUSTAUTO_QEMU_RH850_BIN, or install in ~/bin)".to_string()
    })?;
    let qemu_cpu = map_rh850_qemu_cpu(cpu);
    let elf_bytes = fs::read(elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", elf_path.display()))?;
    validate_for_arch(&elf_bytes, Architecture::Rh850)?;
    let halt_pc = find_symbol_value_elf32(&elf_bytes, halt_symbol)?
        .ok_or_else(|| format!("symbol '{halt_symbol}' not found in {}", elf_path.display()))?;

    let tmp_dir = PrivateTempDir::new("rustauto-rh850-qemu")
        .map_err(|e| format!("failed to create temp dir: {e}"))?;
    let log_path = tmp_dir.path().join("trace.log");

    let mut child = Command::new(&qemu_bin)
        .args([
            "-M",
            machine,
            "-cpu",
            qemu_cpu,
            "-nographic",
            "-monitor",
            "none",
            "-serial",
            "none",
            "-d",
            "cpu",
            "-D",
        ])
        .arg(&log_path)
        .arg("-kernel")
        .arg(elf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn {qemu_bin}: {e}"))?;

    let start = Instant::now();
    let mut result = None;
    while start.elapsed() < timeout {
        if let Ok(text) = fs::read_to_string(&log_path)
            && let Some(val) = parse_rh850_r10_at_pc(&text, halt_pc)
        {
            result = Some(val);
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if result.is_none()
        && let Ok(text) = fs::read_to_string(&log_path)
    {
        result = parse_rh850_r10_at_pc(&text, halt_pc);
    }
    result.ok_or_else(|| {
        format!(
            "RH850 QEMU timeout after {}ms waiting for {} (PC=0x{halt_pc:08x}) on {}. Try --timeout-ms or --gdb to inspect execution.",
            timeout.as_millis(),
            halt_symbol,
            elf_path.display()
        )
    })
}

/// Builds the `qemu-system-rh850` arguments for interactive GDB stub debugging
/// on the default `rh850-u2b` machine.
pub fn build_rh850_gdb_args(elf_path: &Path, cpu: &str, gdb_port: u16) -> Vec<String> {
    build_rh850_gdb_args_for_machine(elf_path, DEFAULT_RH850_MACHINE, cpu, gdb_port)
}

/// Builds the `qemu-system-rh850` arguments for interactive GDB stub debugging
/// with an explicit QEMU machine (`-M <machine>`).
pub fn build_rh850_gdb_args_for_machine(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
) -> Vec<String> {
    let qemu_cpu = map_rh850_qemu_cpu(cpu);
    vec![
        "-M".to_string(),
        machine.to_string(),
        "-cpu".to_string(),
        qemu_cpu.to_string(),
        "-nographic".to_string(),
        "-gdb".to_string(),
        format!("tcp::{gdb_port}"),
        "-S".to_string(),
        "-kernel".to_string(),
        elf_path.display().to_string(),
    ]
}

/// Validates an RH850 ELF32 image and launches `qemu-system-rh850` paused on the
/// requested GDB TCP port (`-gdb tcp::<port> -S`) on the default `rh850-u2b`
/// machine until QEMU exits.
pub fn run_rh850_elf_gdb(
    elf_path: &Path,
    cpu: &str,
    gdb_port: u16,
) -> Result<std::process::ExitStatus, String> {
    run_rh850_elf_gdb_for_machine(elf_path, DEFAULT_RH850_MACHINE, cpu, gdb_port)
}

/// Validates an RH850 ELF32 image and launches `qemu-system-rh850` paused on the
/// requested GDB TCP port (`-gdb tcp::<port> -S`) for the specified QEMU machine.
pub fn run_rh850_elf_gdb_for_machine(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
) -> Result<std::process::ExitStatus, String> {
    let elf_bytes = fs::read(elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", elf_path.display()))?;
    validate_for_arch(&elf_bytes, Architecture::Rh850)?;

    let qemu_bin = qemu_rh850_bin().ok_or_else(|| {
        "qemu-system-rh850 not found (set QEMU_RH850 or RUSTAUTO_QEMU_RH850_BIN, or install in ~/bin)".to_string()
    })?;
    let qemu_cpu = map_rh850_qemu_cpu(cpu);
    let args = build_rh850_gdb_args_for_machine(elf_path, machine, qemu_cpu, gdb_port);

    eprintln!(
        "[rustauto-runner] Starting {qemu_bin} (-M {machine} -cpu {qemu_cpu}) paused for GDB on tcp::{gdb_port}"
    );
    eprintln!(
        "[rustauto-runner] Attach with:\n  gdb-multiarch -ex \"target remote :{gdb_port}\" {}",
        elf_path.display()
    );

    let mut child = Command::new(&qemu_bin)
        .args(&args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            format!("failed to spawn {qemu_bin}: {e} (set QEMU_RH850 or RUSTAUTO_QEMU_RH850_BIN)")
        })?;

    child
        .wait()
        .map_err(|e| format!("failed while waiting for {qemu_bin}: {e}"))
}

/// Builds the `qemu-system-tricore` arguments for interactive GDB stub debugging
/// on the default `tricore_testboard` machine.
///
/// Uses `-gdb tcp::<port> -S` so QEMU pauses the CPU at reset until a GDB client
/// attaches, without batch trace scraping (`-d cpu` / `-D`) or early timeout kill.
pub fn build_tricore_gdb_args(elf_path: &Path, cpu: &str, gdb_port: u16) -> Vec<String> {
    build_tricore_gdb_args_for_machine(elf_path, DEFAULT_TRICORE_MACHINE, cpu, gdb_port)
}

/// Builds the `qemu-system-tricore` arguments for interactive GDB stub debugging
/// with an explicit QEMU machine (`-M <machine>`).
pub fn build_tricore_gdb_args_for_machine(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
) -> Vec<String> {
    build_tricore_gdb_args_for_machine_with_smp(elf_path, machine, cpu, gdb_port, 1)
}

/// Builds the `qemu-system-tricore` arguments for interactive GDB stub debugging
/// with an explicit QEMU machine (`-M <machine>`) and optional SMP core count (`-smp <N>` when `smp > 1`).
pub fn build_tricore_gdb_args_for_machine_with_smp(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
    smp: u32,
) -> Vec<String> {
    let mut args = vec![
        "-M".to_string(),
        machine.to_string(),
        "-cpu".to_string(),
        cpu.to_string(),
    ];
    if smp > 1 {
        args.push("-smp".to_string());
        args.push(smp.to_string());
    }
    args.extend([
        "-nographic".to_string(),
        "-gdb".to_string(),
        format!("tcp::{gdb_port}"),
        "-S".to_string(),
        "-kernel".to_string(),
        elf_path.display().to_string(),
    ]);
    args
}

/// Validates a TriCore ELF32 image and launches `qemu-system-tricore` paused on the
/// requested GDB TCP port (`-gdb tcp::<port> -S`) on the default `tricore_testboard`
/// machine until QEMU exits.
pub fn run_tricore_elf_gdb(
    elf_path: &Path,
    cpu: &str,
    gdb_port: u16,
) -> Result<std::process::ExitStatus, String> {
    run_tricore_elf_gdb_for_machine(elf_path, DEFAULT_TRICORE_MACHINE, cpu, gdb_port)
}

/// Validates a TriCore ELF32 image and launches `qemu-system-tricore` paused on the
/// requested GDB TCP port (`-gdb tcp::<port> -S`) for the specified QEMU machine.
pub fn run_tricore_elf_gdb_for_machine(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
) -> Result<std::process::ExitStatus, String> {
    run_tricore_elf_gdb_for_machine_with_smp(elf_path, machine, cpu, gdb_port, 1)
}

/// Validates a TriCore ELF32 image and launches `qemu-system-tricore` paused on the
/// requested GDB TCP port (`-gdb tcp::<port> -S`) for the specified QEMU machine and SMP core count.
pub fn run_tricore_elf_gdb_for_machine_with_smp(
    elf_path: &Path,
    machine: &str,
    cpu: &str,
    gdb_port: u16,
    smp: u32,
) -> Result<std::process::ExitStatus, String> {
    let elf_bytes = fs::read(elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", elf_path.display()))?;
    validate_for_arch(&elf_bytes, Architecture::TriCore)?;

    let qemu_bin = qemu_tricore_bin();
    let args = build_tricore_gdb_args_for_machine_with_smp(elf_path, machine, cpu, gdb_port, smp);

    if smp > 1 {
        eprintln!(
            "[rustauto-runner] Starting {qemu_bin} (-M {machine} -cpu {cpu} -smp {smp}) paused for GDB on tcp::{gdb_port}"
        );
    } else {
        eprintln!(
            "[rustauto-runner] Starting {qemu_bin} (-M {machine} -cpu {cpu}) paused for GDB on tcp::{gdb_port}"
        );
    }
    eprintln!(
        "[rustauto-runner] Attach with:\n  gdb-multiarch -ex \"target remote :{gdb_port}\" {}",
        elf_path.display()
    );

    let mut child = Command::new(&qemu_bin)
        .args(&args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            format!(
                "failed to spawn {qemu_bin}: {e} (install qemu-system-misc or set RUSTAUTO_QEMU_BIN)"
            )
        })?;

    child
        .wait()
        .map_err(|e| format!("failed while waiting for {qemu_bin}: {e}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QemuTraceResult {
    pub raw_log: String,
    pub pc_visited_entry: bool,
    pub d2_value: Option<u32>,
    pub console_output: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RttBufferDescriptor32 {
    pub(crate) p_buffer: u32,
    pub(crate) size: u32,
    pub(crate) wr_off: u32,
    pub(crate) rd_off: u32,
    pub(crate) flags: u32,
}

impl RttBufferDescriptor32 {
    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < SEGGER_RTT_DESC_SIZE_32 {
            return None;
        }
        let p_buffer = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        let size = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
        let wr_off = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
        let rd_off = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
        let flags = u32::from_le_bytes(bytes[20..24].try_into().ok()?);
        if p_buffer == 0 || size <= 1 || size > MAX_RTT_BUFFER_SIZE {
            return None;
        }
        if wr_off >= size || rd_off >= size {
            return None;
        }
        p_buffer.checked_add(size - 1)?;
        Some(Self {
            p_buffer,
            size,
            wr_off,
            rd_off,
            flags,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RttDownWritePlan {
    pub(crate) chunks: Vec<(u32, Vec<u8>)>,
    pub(crate) new_wr_off: u32,
    pub(crate) written: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RttControlBlock32 {
    pub(crate) max_num_up_buffers: i32,
    pub(crate) max_num_down_buffers: i32,
    pub(crate) up: RttBufferDescriptor32,
    pub(crate) down: Option<RttBufferDescriptor32>,
}

impl RttControlBlock32 {
    pub(crate) fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < SEGGER_RTT_CB_MIN_SIZE_32 {
            return None;
        }
        if &bytes[..SEGGER_RTT_MAGIC.len()] != SEGGER_RTT_MAGIC {
            return None;
        }
        let max_num_up_buffers = i32::from_le_bytes(bytes[16..20].try_into().ok()?);
        let max_num_down_buffers = i32::from_le_bytes(bytes[20..24].try_into().ok()?);
        if max_num_up_buffers < 1 || max_num_down_buffers < 0 {
            return None;
        }
        let up = RttBufferDescriptor32::parse(&bytes[24..48])?;

        let down = if max_num_down_buffers >= 1 {
            let down0_off = 24usize
                .checked_add((max_num_up_buffers as usize).checked_mul(SEGGER_RTT_DESC_SIZE_32)?)?;
            let down0_end = down0_off.checked_add(SEGGER_RTT_DESC_SIZE_32)?;
            if bytes.len() >= down0_end {
                Some(RttBufferDescriptor32::parse(&bytes[down0_off..down0_end])?)
            } else {
                None
            }
        } else {
            None
        };

        Some(Self {
            max_num_up_buffers,
            max_num_down_buffers,
            up,
            down,
        })
    }

    pub(crate) fn up_rd_off_addr(&self, cb_addr: u32) -> Option<u32> {
        cb_addr.checked_add(24 + 16)
    }

    pub(crate) fn down_wr_off_addr(&self, cb_addr: u32) -> Option<u32> {
        if self.max_num_down_buffers < 1 {
            return None;
        }
        let up_bytes = u32::try_from(self.max_num_up_buffers)
            .ok()?
            .checked_mul(SEGGER_RTT_DESC_SIZE_32 as u32)?;
        cb_addr
            .checked_add(24)?
            .checked_add(up_bytes)?
            .checked_add(12)
    }

    pub(crate) fn plan_down_write(&self, input: &[u8]) -> Option<RttDownWritePlan> {
        let down = self.down?;
        let cap = down.size - 1;
        let used = if down.wr_off >= down.rd_off {
            down.wr_off - down.rd_off
        } else {
            down.size - down.rd_off + down.wr_off
        };
        let free_space = cap.saturating_sub(used);
        let n = input.len().min(free_space as usize);
        if n == 0 {
            return Some(RttDownWritePlan {
                chunks: Vec::new(),
                new_wr_off: down.wr_off,
                written: 0,
            });
        }
        let tail = (down.size - down.wr_off) as usize;
        let first = n.min(tail);
        let mut chunks = Vec::with_capacity(2);
        let first_addr = down.p_buffer.checked_add(down.wr_off)?;
        chunks.push((first_addr, input[..first].to_vec()));
        let second = n - first;
        if second > 0 {
            chunks.push((down.p_buffer, input[first..n].to_vec()));
        }
        let mut new_wr_off = down.wr_off + n as u32;
        if new_wr_off >= down.size {
            new_wr_off -= down.size;
        }
        Some(RttDownWritePlan {
            chunks,
            new_wr_off,
            written: n,
        })
    }
}

#[derive(Default)]
pub(crate) struct RttStreamState {
    host_rd_off: Option<u32>,
    last_target_rd_off: Option<u32>,
}

impl RttStreamState {
    pub(crate) fn host_rd_off(&self) -> Option<u32> {
        self.host_rd_off
    }

    pub(crate) fn drain_with<F>(&mut self, cb: &RttControlBlock32, mut read_mem: F) -> Vec<u8>
    where
        F: FnMut(u32, usize) -> Option<Vec<u8>>,
    {
        if self.host_rd_off.is_none() || self.last_target_rd_off != Some(cb.up.rd_off) {
            self.host_rd_off = Some(cb.up.rd_off);
            self.last_target_rd_off = Some(cb.up.rd_off);
        }
        let rd = self.host_rd_off.unwrap_or(cb.up.rd_off);
        let wr = cb.up.wr_off;
        if rd == wr {
            return Vec::new();
        }

        let mut out = Vec::new();
        if wr > rd {
            let Some(start) = cb.up.p_buffer.checked_add(rd) else {
                return Vec::new();
            };
            let len = (wr - rd) as usize;
            let Some(chunk) = read_mem(start, len) else {
                return Vec::new();
            };
            out.extend_from_slice(&chunk);
        } else {
            let Some(tail_start) = cb.up.p_buffer.checked_add(rd) else {
                return Vec::new();
            };
            let tail_len = (cb.up.size - rd) as usize;
            let Some(tail) = read_mem(tail_start, tail_len) else {
                return Vec::new();
            };
            out.extend_from_slice(&tail);
            if wr > 0 {
                let Some(head) = read_mem(cb.up.p_buffer, wr as usize) else {
                    return Vec::new();
                };
                out.extend_from_slice(&head);
            }
        }
        self.host_rd_off = Some(wr);
        out
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

const QMP_IO_TIMEOUT: Duration = Duration::from_secs(2);

struct QmpSession {
    stdin: ChildStdin,
    line_rx: mpsc::Receiver<io::Result<String>>,
    dump_path: PathBuf,
}

impl QmpSession {
    fn spawn_reader(stdout: ChildStdout) -> mpsc::Receiver<io::Result<String>> {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        });
        rx
    }

    fn handshake(stdin: ChildStdin, stdout: ChildStdout, dump_path: PathBuf) -> Option<Self> {
        Self::handshake_with_timeout(stdin, stdout, dump_path, QMP_IO_TIMEOUT)
    }

    fn handshake_with_timeout(
        mut stdin: ChildStdin,
        stdout: ChildStdout,
        dump_path: PathBuf,
        timeout: Duration,
    ) -> Option<Self> {
        let line_rx = Self::spawn_reader(stdout);
        let greeting = match line_rx.recv_timeout(timeout) {
            Ok(Ok(line)) => line,
            _ => return None,
        };
        if !greeting.contains("QMP") {
            return None;
        }
        stdin
            .write_all(b"{\"execute\":\"qmp_capabilities\"}\n")
            .ok()?;
        stdin.flush().ok()?;
        let mut session = Self {
            stdin,
            line_rx,
            dump_path,
        };
        if !session.wait_for_return_with_timeout(timeout) {
            return None;
        }
        Some(session)
    }

    fn wait_for_return(&mut self) -> bool {
        self.wait_for_return_with_timeout(QMP_IO_TIMEOUT)
    }

    fn wait_for_return_with_timeout(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        for _ in 0..MAX_QMP_EVENT_LINES {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            match self.line_rx.recv_timeout(remaining) {
                Ok(Ok(line)) => {
                    if line.contains("\"return\"") {
                        return true;
                    }
                    if line.contains("\"error\"") {
                        return false;
                    }
                }
                _ => return false,
            }
        }
        false
    }

    fn read_phys_mem(&mut self, addr: u32, size: usize) -> Option<Vec<u8>> {
        if size == 0 {
            return Some(Vec::new());
        }
        let path_str = self.dump_path.to_string_lossy();
        let escaped = escape_json_str(&path_str);
        let cmd = format!(
            "{{\"execute\":\"pmemsave\",\"arguments\":{{\"val\":{addr},\"size\":{size},\"filename\":\"{escaped}\"}}}}\n"
        );
        self.stdin.write_all(cmd.as_bytes()).ok()?;
        self.stdin.flush().ok()?;
        if !self.wait_for_return() {
            return None;
        }
        let data = fs::read(&self.dump_path).ok()?;
        if data.len() < size {
            return None;
        }
        Some(data[..size].to_vec())
    }
}

fn poll_rtt_console(
    qmp: &mut QmpSession,
    rtt_addr: u32,
    state: &mut RttStreamState,
    console_output: &mut String,
    stream_to: &mut Option<&mut dyn Write>,
) {
    let Some(cb_bytes) = qmp.read_phys_mem(rtt_addr, SEGGER_RTT_CB_MIN_SIZE_32) else {
        return;
    };
    let Some(cb) = RttControlBlock32::parse(&cb_bytes) else {
        return;
    };
    let bytes = state.drain_with(&cb, |addr, len| qmp.read_phys_mem(addr, len));
    if bytes.is_empty() {
        return;
    }
    if let Some(writer) = stream_to.as_deref_mut() {
        let _ = writer.write_all(&bytes);
        let _ = writer.flush();
    }
    console_output.push_str(&String::from_utf8_lossy(&bytes));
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
    run_tricore_elf_for_machine_with_rtt(
        elf_bytes,
        DEFAULT_TRICORE_MACHINE,
        cpu,
        stop_pc,
        timeout_ms,
        true,
        None,
    )
}

pub fn run_tricore_elf_smoke_for_machine(
    elf_bytes: &[u8],
    machine: &str,
    cpu: &str,
    stop_pc: Option<u32>,
    timeout_ms: u64,
) -> Result<QemuTraceResult, String> {
    run_tricore_elf_for_machine_with_rtt(elf_bytes, machine, cpu, stop_pc, timeout_ms, true, None)
}

pub fn run_tricore_elf_with_rtt(
    elf_bytes: &[u8],
    cpu: &str,
    stop_pc: Option<u32>,
    timeout_ms: u64,
    capture_rtt: bool,
    stream_to: Option<&mut dyn Write>,
) -> Result<QemuTraceResult, String> {
    run_tricore_elf_for_machine_with_rtt(
        elf_bytes,
        DEFAULT_TRICORE_MACHINE,
        cpu,
        stop_pc,
        timeout_ms,
        capture_rtt,
        stream_to,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TricoreQemuOptions<'a> {
    pub machine: &'a str,
    pub cpu: &'a str,
    pub smp: u32,
    pub stop_pc: Option<u32>,
    pub timeout_ms: u64,
    pub capture_rtt: bool,
}

pub fn run_tricore_elf_for_machine_with_rtt(
    elf_bytes: &[u8],
    machine: &str,
    cpu: &str,
    stop_pc: Option<u32>,
    timeout_ms: u64,
    capture_rtt: bool,
    stream_to: Option<&mut dyn Write>,
) -> Result<QemuTraceResult, String> {
    run_tricore_elf_with_options(
        elf_bytes,
        TricoreQemuOptions {
            machine,
            cpu,
            smp: 1,
            stop_pc,
            timeout_ms,
            capture_rtt,
        },
        stream_to,
    )
}

pub fn run_tricore_elf_with_options(
    elf_bytes: &[u8],
    options: TricoreQemuOptions<'_>,
    mut stream_to: Option<&mut dyn Write>,
) -> Result<QemuTraceResult, String> {
    let TricoreQemuOptions {
        machine,
        cpu,
        smp,
        stop_pc,
        timeout_ms,
        capture_rtt,
    } = options;
    let report = validate_for_arch(elf_bytes, Architecture::TriCore)?;

    let rtt_addr = if capture_rtt {
        find_symbol_value_elf32(elf_bytes, SEGGER_RTT_SYMBOL).unwrap_or_default()
    } else {
        None
    };

    let temp_dir = PrivateTempDir::new("rustauto-qemu")?;
    let elf_path = temp_dir.path().join("image.elf");
    let log_path = temp_dir.path().join("qemu.log");
    let rtt_dump_path = temp_dir.path().join("rtt.bin");

    write_private_file(&elf_path, elf_bytes)
        .map_err(|e| format!("failed to write temp ELF {}: {e}", elf_path.display()))?;

    let qemu_bin = qemu_tricore_bin();
    let mut cmd = Command::new(&qemu_bin);
    cmd.arg("-M").arg(machine).arg("-cpu").arg(cpu);
    if smp > 1 {
        cmd.arg("-smp").arg(smp.to_string());
    }
    cmd.arg("-nographic");
    if rtt_addr.is_some() {
        cmd.arg("-qmp").arg("stdio");
    } else {
        cmd.arg("-monitor").arg("none");
    }
    cmd.arg("-serial")
        .arg("none")
        .arg("-d")
        .arg("cpu")
        .arg("-D")
        .arg(&log_path)
        .arg("-kernel")
        .arg(&elf_path)
        .stderr(Stdio::piped());
    if rtt_addr.is_some() {
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null()).stdout(Stdio::null());
    }

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed to spawn {qemu_bin}: {e} (install qemu-system-misc or set RUSTAUTO_QEMU_BIN)"
        )
    })?;

    const MAX_CAPTURED_STDERR_BYTES: usize = 64 * 1024;
    let stderr_handle = child.stderr.take().map(|mut err_pipe| {
        thread::spawn(move || {
            use std::io::Read;
            let mut kept = Vec::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = err_pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if kept.len() < MAX_CAPTURED_STDERR_BYTES {
                    let room = MAX_CAPTURED_STDERR_BYTES - kept.len();
                    let take = n.min(room);
                    kept.extend_from_slice(&buf[..take]);
                }
            }
            kept
        })
    });

    let mut qmp = if rtt_addr.is_some() {
        match (child.stdin.take(), child.stdout.take()) {
            (Some(stdin), Some(stdout)) => QmpSession::handshake(stdin, stdout, rtt_dump_path),
            _ => None,
        }
    } else {
        None
    };
    let mut rtt_state = RttStreamState::default();
    let mut console_output = String::new();

    let start = Instant::now();
    let deadline = Duration::from_millis(timeout_ms);
    let mut tailer = TraceLogTailer::with_entry(report.entry, stop_pc, MAX_TRACE_LOG_BYTES);

    while start.elapsed() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            tailer.close();
            return Err(format!(
                "qemu-system-tricore exited unexpectedly with {status}"
            ));
        }
        tailer.drain(&log_path);
        if let (Some(addr), Some(session)) = (rtt_addr, qmp.as_mut()) {
            poll_rtt_console(
                session,
                addr,
                &mut rtt_state,
                &mut console_output,
                &mut stream_to,
            );
        }
        if (stop_pc.is_some() && tailer.d2_value().is_some())
            || tailer.bytes_read() >= MAX_TRACE_LOG_BYTES
        {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    if let (Some(addr), Some(session)) = (rtt_addr, qmp.as_mut()) {
        poll_rtt_console(
            session,
            addr,
            &mut rtt_state,
            &mut console_output,
            &mut stream_to,
        );
    }
    drop(qmp);

    let _ = child.kill();
    let _ = child.wait();
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }

    if tailer.raw_log().is_empty() || stop_pc.is_none() || tailer.d2_value().is_none() {
        tailer.drain(&log_path);
    }
    tailer.close();

    drop(temp_dir);

    let (raw_log, pc_visited_entry, d2_value) = tailer.into_parts();

    Ok(QemuTraceResult {
        raw_log,
        pc_visited_entry,
        d2_value,
        console_output,
    })
}

#[cfg(test)]
fn preview_log(log: &str) -> String {
    if log.len() <= 4000 {
        return log.to_string();
    }
    let head_end = log.floor_char_boundary(1500);
    let tail_start = log.ceil_char_boundary(log.len().saturating_sub(1500));
    format!(
        "{}\n...<truncated>...\n{}",
        &log[..head_end],
        &log[tail_start..]
    )
}

fn parse_gpr_d00_line(trimmed: &str) -> Option<u32> {
    // QEMU prints TriCore GPR rows as:
    //   "GPR D00: <d0> <d1> <d2> <d3>"
    // Validate four 8-character hex columns in place without heap allocations.
    let rest = trimmed.strip_prefix("GPR D00:")?;
    let mut count = 0usize;
    let mut d2_hex = None;
    for col in rest.split_whitespace() {
        if col.len() != 8 {
            return None;
        }
        if count == 2 {
            d2_hex = Some(col);
        }
        count += 1;
    }
    if count < 4 {
        return None;
    }
    u32::from_str_radix(d2_hex?, 16).ok()
}

struct TraceStreamParser {
    entry_marker: String,
    pc_prefix: Option<String>,
    in_target: bool,
    pc_visited_entry: bool,
    d2_value: Option<u32>,
    carry: String,
}

impl TraceStreamParser {
    fn with_entry(entry_pc: u32, target_pc: Option<u32>) -> Self {
        Self {
            entry_marker: format!("PC: {entry_pc:08x}"),
            pc_prefix: target_pc.map(|pc| format!("PC: {pc:08x}")),
            in_target: false,
            pc_visited_entry: false,
            d2_value: None,
            carry: String::new(),
        }
    }

    fn new(target_pc: Option<u32>) -> Self {
        Self::with_entry(TRICORE_TESTBOARD_ENTRY, target_pc)
    }

    fn feed(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        let rest = if self.carry.is_empty() {
            chunk
        } else if let Some(first_nl) = chunk.find('\n') {
            let mut line_buf = std::mem::take(&mut self.carry);
            line_buf.push_str(&chunk[..=first_nl]);
            self.process_line(&line_buf);
            line_buf.clear();
            self.carry = line_buf;
            &chunk[first_nl + 1..]
        } else {
            self.carry.push_str(chunk);
            return;
        };

        if let Some(last_nl) = rest.rfind('\n') {
            for line in rest[..=last_nl].split_inclusive('\n') {
                self.process_line(line);
            }
            if last_nl + 1 < rest.len() {
                self.carry.push_str(&rest[last_nl + 1..]);
            }
        } else if !rest.is_empty() {
            self.carry.push_str(rest);
        }
    }

    fn process_line(&mut self, line: &str) {
        if !self.pc_visited_entry && line.contains(self.entry_marker.as_str()) {
            self.pc_visited_entry = true;
        }
        let trimmed = line.trim();
        if let Some(ref pc_prefix) = self.pc_prefix {
            if trimmed.starts_with("PC:") {
                self.in_target = trimmed.starts_with(pc_prefix.as_str())
                    && trimmed
                        .as_bytes()
                        .get(pc_prefix.len())
                        .is_none_or(|b| b.is_ascii_whitespace());
                return;
            }
            if self.in_target
                && let Some(val) = parse_gpr_d00_line(trimmed)
            {
                self.d2_value = Some(val);
            }
        } else if let Some(val) = parse_gpr_d00_line(trimmed) {
            self.d2_value = Some(val);
        }
    }

    fn pc_visited_entry(&self) -> bool {
        self.pc_visited_entry || self.carry.contains(self.entry_marker.as_str())
    }

    fn d2_value(&self) -> Option<u32> {
        self.d2_value
    }
}

struct TraceLogTailer {
    stop_on_match: bool,
    max_bytes: u64,
    bytes_read: u64,
    file: Option<fs::File>,
    buf: Vec<u8>,
    raw_log: String,
    parser: TraceStreamParser,
}

impl TraceLogTailer {
    fn with_entry(entry_pc: u32, stop_pc: Option<u32>, max_bytes: u64) -> Self {
        Self {
            stop_on_match: stop_pc.is_some(),
            max_bytes,
            bytes_read: 0,
            file: None,
            buf: vec![0u8; TRACE_READ_CHUNK_BYTES],
            raw_log: String::new(),
            parser: TraceStreamParser::with_entry(entry_pc, stop_pc),
        }
    }

    #[cfg(test)]
    fn new(stop_pc: Option<u32>, max_bytes: u64) -> Self {
        Self::with_entry(TRICORE_TESTBOARD_ENTRY, stop_pc, max_bytes)
    }

    fn drain(&mut self, log_path: &Path) {
        if self.file.is_none() {
            match fs::File::open(log_path) {
                Ok(f) => self.file = Some(f),
                Err(_) => return,
            }
        }
        let Some(file) = self.file.as_mut() else {
            return;
        };
        while self.bytes_read < self.max_bytes {
            let remaining = (self.max_bytes - self.bytes_read) as usize;
            let to_read = self.buf.len().min(remaining);
            match file.read(&mut self.buf[..to_read]) {
                Ok(0) => break,
                Ok(n) => {
                    self.bytes_read += n as u64;
                    let chunk = String::from_utf8_lossy(&self.buf[..n]);
                    self.raw_log.push_str(&chunk);
                    self.parser.feed(&chunk);
                    if self.stop_on_match && self.parser.d2_value().is_some() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    }

    fn close(&mut self) {
        self.file = None;
    }

    fn bytes_read(&self) -> u64 {
        self.bytes_read
    }

    fn raw_log(&self) -> &str {
        &self.raw_log
    }

    fn d2_value(&self) -> Option<u32> {
        self.parser.d2_value()
    }

    fn into_parts(self) -> (String, bool, Option<u32>) {
        let pc_visited_entry = self.parser.pc_visited_entry();
        let d2_value = self.parser.d2_value();
        (self.raw_log, pc_visited_entry, d2_value)
    }
}

#[allow(dead_code)]
fn parse_d2_from_log(log: &str) -> Option<u32> {
    let mut parser = TraceStreamParser::new(None);
    parser.feed(log);
    parser.d2_value()
}

#[allow(dead_code)]
fn parse_d2_at_pc(log: &str, target_pc: u32) -> Option<u32> {
    let mut parser = TraceStreamParser::new(Some(target_pc));
    parser.feed(log);
    parser.d2_value()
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
    fn streaming_parser_handles_arbitrary_chunk_boundaries() {
        let trace = "PC: 80000000 PSW: 00000b80 ICR: 00000000\n\
GPR A08: 00000000 00000000 d0006f40 80000c6e\n\
GPR D00: d0006ff4 000000b6 00a0903e fffffff0\n\
PC: 80000c6e PSW: 08000b82 ICR: 00000000\n\
GPR A08: 00000000 00000000 d0006f40 80000c6e\n\
GPR D00: d0006ff4 00000000 0000c7d9 00000000\n\
PC: 80000c6e PSW: 08000b82 ICR: 00000000\n\
GPR D00: d0006ff4 00000000 0000beef";

        let expected = parse_d2_at_pc(trace, 0x8000_0c6e);
        assert_eq!(expected, Some(0xc7d9));

        for chunk_size in [1usize, 2, 3, 5, 7, 11, 17, 32, 64, 128, trace.len()] {
            let mut parser = TraceStreamParser::new(Some(0x8000_0c6e));
            let bytes = trace.as_bytes();
            let mut offset = 0;
            while offset < bytes.len() {
                let end = (offset + chunk_size).min(bytes.len());
                let chunk = std::str::from_utf8(&bytes[offset..end]).unwrap();
                parser.feed(chunk);
                offset = end;
            }
            assert!(
                parser.pc_visited_entry(),
                "expected entry PC visited for chunk_size={chunk_size}"
            );
            assert_eq!(
                parser.d2_value(),
                expected,
                "mismatch for chunk_size={chunk_size}"
            );
        }

        // Verify splitting directly across PC: and GPR D00: lines then completing the final line.
        let mut parser = TraceStreamParser::new(Some(0x8000_0c6e));
        parser.feed("PC: 80000");
        assert!(!parser.pc_visited_entry());
        parser.feed("000 PSW: 00000b80\nGPR A08: 00000000 00000000 d0006f40 80000c6e\n");
        assert!(parser.pc_visited_entry());
        assert_eq!(parser.d2_value(), None);

        parser.feed("PC: 8000");
        parser.feed("0c6e PSW: 08000b82\nGPR D00: d0006ff4 00000000 0000");
        assert_eq!(parser.d2_value(), None);
        parser.feed("c7d9 00000000");
        // Still unterminated -> must remain None.
        assert_eq!(parser.d2_value(), None);
        parser.feed("\n");
        assert_eq!(parser.d2_value(), Some(0xc7d9));
    }

    #[test]
    fn trace_log_tailer_reads_incrementally_without_rereading_and_enforces_cap() {
        use std::io::Write;

        let temp_dir =
            PrivateTempDir::new("rustauto-tailer-test").expect("failed to create temp dir");
        let log_path = temp_dir.path().join("trace.log");

        let mut tailer = TraceLogTailer::new(Some(0x8000_0c6e), 1024);
        // Draining before the file exists is a safe no-op.
        tailer.drain(&log_path);
        assert_eq!(tailer.bytes_read(), 0);
        assert_eq!(tailer.d2_value(), None);

        let part1 = "PC: 80000000 PSW: 00000b80 ICR: 00000000\n\
GPR A08: 00000000 00000000 d0006f40 80000c6e\n\
GPR D00: d0006ff4 000000b6 00a0903e fffffff0\n\
PC: 80000c6e PSW: 08000b82 ICR: 00000000\n\
GPR D00: d0006ff4 00000000 ";
        let part2 = "0000c7d9 00000000\n";

        let mut writer = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&log_path)
            .expect("failed to create temp trace file");
        writer.write_all(part1.as_bytes()).unwrap();
        writer.flush().unwrap();

        tailer.drain(&log_path);
        assert_eq!(tailer.bytes_read(), part1.len() as u64);
        assert_eq!(tailer.d2_value(), None);

        // Repeated drain with no new bytes reads 0 additional bytes.
        tailer.drain(&log_path);
        assert_eq!(tailer.bytes_read(), part1.len() as u64);

        writer.write_all(part2.as_bytes()).unwrap();
        writer.flush().unwrap();

        tailer.drain(&log_path);
        assert_eq!(tailer.bytes_read(), (part1.len() + part2.len()) as u64);
        assert_eq!(tailer.d2_value(), Some(0xc7d9));

        tailer.close();
        let (raw_log, pc_visited_entry, d2_value) = tailer.into_parts();
        assert!(pc_visited_entry);
        assert_eq!(d2_value, Some(0xc7d9));
        assert_eq!(raw_log, format!("{part1}{part2}"));

        // Verify max_bytes cap is respected even if file is larger.
        let big_noise = "PC: 80000004 PSW: 00000b80 ICR: 00000000\n".repeat(40);
        writer.write_all(big_noise.as_bytes()).unwrap();
        writer.flush().unwrap();
        drop(writer);

        let mut capped = TraceLogTailer::new(Some(0x8000_0fff), 256);
        capped.drain(&log_path);
        assert_eq!(capped.bytes_read(), 256);
        assert_eq!(capped.raw_log().len(), 256);
        capped.close();

        let _ = fs::remove_file(&log_path);
    }

    #[test]
    fn parse_d2_from_log_validates_four_columns_without_alloc() {
        let log = "GPR D00: d0006ff4 00000000 00000005 00000000\n\
GPR D00: d0006ff4 00000000 0000002a 00000000\n\
GPR D00: d0006ff4 00000000 000000ff\n";
        assert_eq!(parse_d2_from_log(log), Some(0x2a));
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
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let primary = root.join("build").join("llvm").join("bin").join("llc");
        if primary.exists() {
            primary
        } else {
            root.join("build")
                .join("llvm-rustc")
                .join("bin")
                .join("llc")
        }
    }

    fn run_llc_tricore_on_qemu(ir: &str, tag: &str) -> Option<(Vec<u8>, QemuTraceResult)> {
        let llc_path = find_llc_binary();
        if !llc_path.exists() {
            eprintln!(
                "Skipping QEMU test {tag}: {} not built yet",
                llc_path.display()
            );
            return None;
        }

        let temp_dir = PrivateTempDir::new(&format!("rustauto-{tag}"))
            .expect("failed to create private temp dir");
        let ll_path = temp_dir.path().join("input.ll");
        let obj_path = temp_dir.path().join("output.o");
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
            text.len() >= 4 && text.ends_with(&[0x00, 0x90]),
            "expected TriCore machine code ending in `ret` (00 90), got: {text:02x?}"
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
        let res = run_tricore_elf_smoke_at(
            &exec_elf,
            "tc37x",
            Some(TRICORE_TESTBOARD_ENTRY + text.len() as u32 - 2),
            1500,
        )
        .expect("QEMU execution of llc-compiled TriCore machine code failed");
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit entry 0x80000000; log:\n{}",
            res.raw_log
        );
        Some((text, res))
    }

    #[test]
    fn test_llc_compiled_tricore_ret_five_on_qemu() {
        let ir = "target datalayout = \"e-m:e-p:32:32-i64:32-n32-S64\"\n\
                  target triple = \"tricore-unknown-none-eabi\"\n\n\
                  define i32 @ret_five() {\n\
                  entry:\n\
                    ret i32 5\n\
                  }\n";
        let Some((text, res)) = run_llc_tricore_on_qemu(ir, "ret5") else {
            return;
        };
        assert!(
            text.starts_with(&[0x82, 0x52]),
            "unexpected TriCore machine bytes from llc: {text:02x?}"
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
        let Some((text, res)) = run_llc_tricore_on_qemu(ir, "sum5") else {
            return;
        };
        assert!(
            text.len() >= 6,
            "expected TriCore loop machine code of at least 6 bytes, got: {text:02x?}"
        );
        assert_eq!(
            res.d2_value,
            Some(15),
            "expected d2 == 15 (sum 1..=5) from llc-compiled TriCore loop; log:\n{}",
            res.raw_log
        );
    }

    fn run_stage1_rustc_tricore_on_qemu(
        src: &str,
        tag: &str,
    ) -> Option<(Vec<u8>, QemuTraceResult)> {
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
            eprintln!(
                "Skipping QEMU test {tag}: {} not built yet",
                rustc_path.display()
            );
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
        let res = run_tricore_elf_smoke_at(
            &exec_elf,
            "tc37x",
            Some(TRICORE_TESTBOARD_ENTRY + text.len() as u32 - 2),
            1500,
        )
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
                   #[unsafe(no_mangle)]\n\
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
                   #[unsafe(no_mangle)]\n\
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
        run_validation_tricore_elf("build/rustc/tricore_exec_smoke.elf", 108, 2000);
    }

    #[test]
    fn test_lld_linked_tricore_fpu_exec_on_qemu() {
        run_validation_tricore_elf("build/rustc/tricore_fpu_exec.elf", 42, 2000);
    }

    #[test]
    fn test_lld_linked_tricore_oz_exec_on_qemu() {
        run_validation_tricore_elf("build/rustc/tricore_exec_oz.elf", 108, 2000);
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
        assert!(
            report.entry >= TRICORE_TESTBOARD_ENTRY
                && report.entry < TRICORE_TESTBOARD_ENTRY + 0x0030_0000,
            "expected TriCore PFLASH0 entry for {}, got 0x{:08x}",
            elf_rel_path,
            report.entry
        );
        let halt_pc = find_symbol_value_elf32(&elf_bytes, "_halt")
            .expect("failed to inspect ELF symtab")
            .unwrap_or_else(|| panic!("missing _halt symbol in {}", elf_rel_path));

        let res = run_tricore_elf_smoke_at(&elf_bytes, "tc37x", Some(halt_pc), timeout_ms)
            .unwrap_or_else(|e| panic!("QEMU execution of {} failed: {e}", elf_rel_path));
        assert!(
            res.pc_visited_entry,
            "expected QEMU trace to visit _start 0x{:08x} for {}; log:\n{}",
            report.entry,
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
        run_validation_tricore_elf("build/validation/val_isa_ext.elf", 579, 5000);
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
    fn test_run_tricore_elf_smoke_does_not_follow_predicted_symlink() {
        use std::os::unix::fs::symlink;

        const CHILD_ENV: &str = "RUSTAUTO_SYMLINK_REGRESSION_CHILD";
        const CANARY_ENV: &str = "RUSTAUTO_SYMLINK_CANARY_PATH";
        const SENTINEL: &[u8] = b"CANARY-MUST-NOT-BE-OVERWRITTEN\n";

        if std::env::var_os(CHILD_ENV).is_some() {
            let scratch_tmp = std::env::temp_dir();
            let canary_path =
                PathBuf::from(std::env::var_os(CANARY_ENV).expect("missing canary path env var"));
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
        let canary_dir =
            PrivateTempDir::new("rustauto-symlink-canary").expect("failed to create canary dir");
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

    #[test]
    fn build_tricore_gdb_args_uses_gdb_stub_without_trace_scraping() {
        let args = build_tricore_gdb_args(Path::new("/tmp/app.elf"), "tc37x", 2345);
        assert_eq!(
            args,
            vec![
                "-M",
                "tricore_testboard",
                "-cpu",
                "tc37x",
                "-nographic",
                "-gdb",
                "tcp::2345",
                "-S",
                "-kernel",
                "/tmp/app.elf",
            ]
        );
        assert!(!args.iter().any(|a| a == "-d" || a == "-D"));

        let custom = build_tricore_gdb_args_for_machine(
            Path::new("/tmp/tc49x.elf"),
            "tricore_tc49x",
            "tc49x",
            3333,
        );
        assert_eq!(
            custom,
            vec![
                "-M",
                "tricore_tc49x",
                "-cpu",
                "tc49x",
                "-nographic",
                "-gdb",
                "tcp::3333",
                "-S",
                "-kernel",
                "/tmp/tc49x.elf",
            ]
        );
    }

    #[test]
    fn build_tricore_gdb_args_with_smp_emits_or_omits_smp_flag() {
        let single = build_tricore_gdb_args_for_machine_with_smp(
            Path::new("/tmp/app.elf"),
            "tricore_testboard",
            "tc37x",
            1234,
            1,
        );
        assert!(
            !single.iter().any(|a| a == "-smp"),
            "expected no -smp for smp=1, got {single:?}"
        );

        let dual = build_tricore_gdb_args_for_machine_with_smp(
            Path::new("/tmp/app.elf"),
            "tricore_testboard",
            "tc37x",
            1234,
            2,
        );
        assert_eq!(
            dual,
            vec![
                "-M",
                "tricore_testboard",
                "-cpu",
                "tc37x",
                "-smp",
                "2",
                "-nographic",
                "-gdb",
                "tcp::1234",
                "-S",
                "-kernel",
                "/tmp/app.elf",
            ]
        );
    }

    #[test]
    fn run_tricore_elf_gdb_rejects_non_tricore_elf() {
        let temp_dir = PrivateTempDir::new("rustauto-gdb-reject").unwrap();
        let rh850_path = temp_dir.path().join("rh850.elf");
        let rh850_elf = build_minimal_exec_elf32(
            rustauto_elf::EM_V800,
            0,
            0xFE00_0000,
            0xFE00_0000,
            &[0x00, 0x00],
        );
        write_private_file(&rh850_path, &rh850_elf).unwrap();
        let err = run_tricore_elf_gdb(&rh850_path, "tc37x", DEFAULT_GDB_PORT).unwrap_err();
        assert!(err.contains("e_machine mismatch"), "{err}");
    }

    fn encode_rtt_cb(p_buf: u32, size: u32, wr: u32, rd: u32) -> [u8; SEGGER_RTT_CB_MIN_SIZE_32] {
        let mut cb = [0u8; SEGGER_RTT_CB_MIN_SIZE_32];
        cb[..10].copy_from_slice(SEGGER_RTT_MAGIC);
        cb[16..20].copy_from_slice(&1i32.to_le_bytes());
        cb[20..24].copy_from_slice(&0i32.to_le_bytes());
        cb[24..28].copy_from_slice(&0x8000_1000u32.to_le_bytes());
        cb[28..32].copy_from_slice(&p_buf.to_le_bytes());
        cb[32..36].copy_from_slice(&size.to_le_bytes());
        cb[36..40].copy_from_slice(&wr.to_le_bytes());
        cb[40..44].copy_from_slice(&rd.to_le_bytes());
        cb[44..48].copy_from_slice(&0u32.to_le_bytes());
        cb
    }

    fn encode_rtt_cb_bidir(
        up: (u32, u32, u32, u32),
        down: (u32, u32, u32, u32),
    ) -> [u8; SEGGER_RTT_CB_SIZE_32] {
        let mut cb = [0u8; SEGGER_RTT_CB_SIZE_32];
        cb[..10].copy_from_slice(SEGGER_RTT_MAGIC);
        cb[16..20].copy_from_slice(&1i32.to_le_bytes());
        cb[20..24].copy_from_slice(&1i32.to_le_bytes());
        // aUp[0]
        cb[24..28].copy_from_slice(&0x8000_1000u32.to_le_bytes());
        cb[28..32].copy_from_slice(&up.0.to_le_bytes());
        cb[32..36].copy_from_slice(&up.1.to_le_bytes());
        cb[36..40].copy_from_slice(&up.2.to_le_bytes());
        cb[40..44].copy_from_slice(&up.3.to_le_bytes());
        cb[44..48].copy_from_slice(&0u32.to_le_bytes());
        // aDown[0]
        cb[48..52].copy_from_slice(&0x8000_1000u32.to_le_bytes());
        cb[52..56].copy_from_slice(&down.0.to_le_bytes());
        cb[56..60].copy_from_slice(&down.1.to_le_bytes());
        cb[60..64].copy_from_slice(&down.2.to_le_bytes());
        cb[64..68].copy_from_slice(&down.3.to_le_bytes());
        cb[68..72].copy_from_slice(&0u32.to_le_bytes());
        cb
    }

    #[test]
    fn rtt_control_block_parses_down_buffer_and_plans_writes() {
        let valid = encode_rtt_cb_bidir((0xD000_2000, 1024, 0, 0), (0xD000_3000, 16, 12, 4));
        let cb = RttControlBlock32::parse(&valid).expect("valid 72B CB should parse");
        assert_eq!(cb.max_num_up_buffers, 1);
        assert_eq!(cb.max_num_down_buffers, 1);
        let down = cb.down.expect("down descriptor should be parsed");
        assert_eq!(down.p_buffer, 0xD000_3000);
        assert_eq!(down.size, 16);
        assert_eq!(down.wr_off, 12);
        assert_eq!(down.rd_off, 4);
        assert_eq!(cb.up_rd_off_addr(0xD000_0100), Some(0xD000_0128));
        assert_eq!(cb.down_wr_off_addr(0xD000_0100), Some(0xD000_013C));

        // Free space: cap=15, used=8 => free=7. Writing 10 bytes clamps to 7 and wraps around.
        let plan = cb.plan_down_write(b"0123456789").unwrap();
        assert_eq!(plan.written, 7);
        assert_eq!(plan.new_wr_off, 3);
        assert_eq!(
            plan.chunks,
            vec![
                (0xD000_300C, b"0123".to_vec()),
                (0xD000_3000, b"456".to_vec())
            ]
        );

        // Invalid down descriptor bounds must be rejected.
        let bad_down_wr = encode_rtt_cb_bidir((0xD000_2000, 1024, 0, 0), (0xD000_3000, 16, 16, 0));
        assert!(RttControlBlock32::parse(&bad_down_wr).is_none());

        let bad_down_ptr = encode_rtt_cb_bidir((0xD000_2000, 1024, 0, 0), (0, 16, 0, 0));
        assert!(RttControlBlock32::parse(&bad_down_ptr).is_none());

        let bad_down_sz = encode_rtt_cb_bidir((0xD000_2000, 1024, 0, 0), (0xD000_3000, 1, 0, 0));
        assert!(RttControlBlock32::parse(&bad_down_sz).is_none());
    }

    #[test]
    fn rtt_control_block_parse_and_stream_wraparound() {
        let mut bad = encode_rtt_cb(0xD000_2000, 16, 4, 0);
        bad[0] = b'X';
        assert!(RttControlBlock32::parse(&bad).is_none());

        // Out-of-range WrOff rejected
        let oob = encode_rtt_cb(0xD000_2000, 16, 16, 0);
        assert!(RttControlBlock32::parse(&oob).is_none());

        let base = 0xD000_2000u32;
        let mut ram = [0u8; 16];
        let mut state = RttStreamState::default();

        // Write "demo=42\n" (8 bytes at 0..8)
        ram[0..8].copy_from_slice(b"demo=42\n");
        let cb1 = RttControlBlock32::parse(&encode_rtt_cb(base, 16, 8, 0)).unwrap();
        let got1 = state.drain_with(&cb1, |addr, len| {
            let off = (addr - base) as usize;
            Some(ram[off..off + len].to_vec())
        });
        assert_eq!(got1, b"demo=42\n");

        // Second poll with no new bytes returns empty
        let got_empty = state.drain_with(&cb1, |addr, len| {
            let off = (addr - base) as usize;
            Some(ram[off..off + len].to_vec())
        });
        assert!(got_empty.is_empty());

        // Wraparound write: "panic!\n" across 8..15 -> 0..0 (wr=15, then wrap to 4)
        ram[8..16].copy_from_slice(b"12345678");
        ram[0..4].copy_from_slice(b"ABCD");
        let cb2 = RttControlBlock32::parse(&encode_rtt_cb(base, 16, 4, 0)).unwrap();
        let got2 = state.drain_with(&cb2, |addr, len| {
            let off = (addr - base) as usize;
            Some(ram[off..off + len].to_vec())
        });
        assert_eq!(got2, b"12345678ABCD");

        // Target drop-oldest overwrite advances target RdOff -> host resyncs to new RdOff
        ram[6..16].copy_from_slice(b"0123456789");
        ram[0..5].copy_from_slice(b"hello");
        let cb3 = RttControlBlock32::parse(&encode_rtt_cb(base, 16, 5, 6)).unwrap();
        let got3 = state.drain_with(&cb3, |addr, len| {
            let off = (addr - base) as usize;
            Some(ram[off..off + len].to_vec())
        });
        assert_eq!(got3, b"0123456789hello");
    }

    #[cfg(unix)]
    fn build_tricore_elf_with_rtt_symbol(rtt_addr: u32, halt_addr: u32) -> Vec<u8> {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
        };
        let code: [u8; 6] = [0x00, 0x00, 0x82, 0x52, 0x3c, 0x00];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, EM_TRICORE);
        builder
            .entry(TRICORE_TESTBOARD_ENTRY)
            .flags(0x0010_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TRICORE_TESTBOARD_ENTRY,
                &code,
            ));
        let text_idx = builder.add_text(
            TRICORE_TESTBOARD_ENTRY,
            rustauto_elf::SHF_EXECINSTR | SHF_ALLOC,
            &code,
        );
        builder
            .add_symbol(SymbolSpec::typed(
                "_halt",
                halt_addr,
                48,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_SYMBOL,
                rtt_addr,
                48,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ));
        builder.build()
    }

    #[cfg(unix)]
    #[test]
    fn mock_qemu_qmp_streams_rtt_console_and_respects_quiet() {
        use std::os::unix::fs::PermissionsExt;

        const CHILD_ENV: &str = "RUSTAUTO_MOCK_QMP_CHILD";
        const MOCK_BIN_ENV: &str = "RUSTAUTO_MOCK_QMP_BIN";

        if std::env::var_os(CHILD_ENV).is_some() {
            let mock_bin = std::env::var(MOCK_BIN_ENV).expect("missing mock bin env");
            // SAFETY: single-threaded child process spawned solely for this test.
            unsafe {
                std::env::set_var("RUSTAUTO_QEMU_BIN", &mock_bin);
            }
            let rtt_addr = 0xD000_0100u32;
            let halt_addr = 0x8000_0004u32;
            let elf = build_tricore_elf_with_rtt_symbol(rtt_addr, halt_addr);
            assert_eq!(
                find_symbol_value_elf32(&elf, SEGGER_RTT_SYMBOL).unwrap(),
                Some(rtt_addr)
            );

            // 1. Streaming enabled: captures "demo=42\n" and d2=66
            let mut streamed = Vec::new();
            let res = run_tricore_elf_with_rtt(
                &elf,
                "tc37x",
                Some(halt_addr),
                2000,
                true,
                Some(&mut streamed),
            )
            .expect("mock QMP run failed");
            assert!(res.pc_visited_entry);
            assert_eq!(res.d2_value, Some(66));
            assert_eq!(res.console_output, "demo=42\n");
            assert_eq!(streamed, b"demo=42\n");

            // 2. Quiet mode (capture_rtt=false): no console output, d2=66 still works
            let quiet_res =
                run_tricore_elf_with_rtt(&elf, "tc37x", Some(halt_addr), 2000, false, None)
                    .expect("mock quiet run failed");
            assert_eq!(quiet_res.d2_value, Some(66));
            assert!(quiet_res.console_output.is_empty());
            return;
        }

        let temp_dir = PrivateTempDir::new("rustauto-mock-qmp").unwrap();
        let mock_path = temp_dir.path().join("mock-qemu.py");
        let mock_script = r#"#!/usr/bin/env python3
import json, struct, sys, time

args = sys.argv[1:]
log_path = args[args.index("-D") + 1]
use_qmp = "-qmp" in args

with open(log_path, "w", encoding="utf-8") as lf:
    lf.write("PC: 80000000 PSW: 00000b80 ICR: 00000000\n")
    lf.write("PC: 80000004 PSW: 00000b80 ICR: 00000000\n")
    lf.write("GPR D00: 00000000 00000000 00000042 00000000\n")
    lf.flush()

rtt_addr = 0xD0000100
buf_addr = 0xD0000200
msg = b"demo=42\n"
cb = bytearray(48)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<iiIIIIII", cb, 16, 1, 0, 0x80001000, buf_addr, 1024, len(msg), 0, 0)
ram = bytearray(1024)
ram[0:len(msg)] = msg

if use_qmp:
    sys.stdout.write(json.dumps({"QMP": {"version": {"qemu": {"major": 8}}}}) + "\n")
    sys.stdout.flush()
    for raw in sys.stdin:
        req = json.loads(raw)
        cmd = req.get("execute")
        if cmd == "qmp_capabilities":
            sys.stdout.write('{"return": {}}\n')
            sys.stdout.flush()
        elif cmd == "pmemsave":
            a = req["arguments"]
            val, size, fn = a["val"], a["size"], a["filename"]
            if val == rtt_addr:
                data = bytes(cb[:size])
            elif buf_addr <= val < buf_addr + len(ram):
                off = val - buf_addr
                data = bytes(ram[off:off + size])
            else:
                data = b"\x00" * size
            with open(fn, "wb") as f:
                f.write(data)
            sys.stdout.write('{"return": {}}\n')
            sys.stdout.flush()
else:
    time.sleep(5)
"#;
        write_private_file(&mock_path, mock_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_path).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_path, perms).unwrap();

        let exe = std::env::current_exe().unwrap();
        let output = Command::new(exe)
            .arg("--exact")
            .arg("tests::mock_qemu_qmp_streams_rtt_console_and_respects_quiet")
            .arg("--nocapture")
            .env(CHILD_ENV, "1")
            .env(MOCK_BIN_ENV, &mock_path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "mock QMP child failed ({}):\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[cfg(unix)]
    #[test]
    fn wait_child_with_timeout_returns_exit_status_for_normal_exit() {
        let mut ok_child = Command::new("sh")
            .args(["-c", "exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("failed to spawn sh");
        let status = wait_child_with_timeout(&mut ok_child, Duration::from_secs(2))
            .expect("wait_child_with_timeout failed")
            .expect("child should exit before timeout");
        assert!(status.success());

        let mut err_child = Command::new("sh")
            .args(["-c", "exit 7"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("failed to spawn sh");
        let status = wait_child_with_timeout(&mut err_child, Duration::from_secs(2))
            .expect("wait_child_with_timeout failed")
            .expect("child should exit before timeout");
        assert_eq!(status.code(), Some(7));
    }

    #[cfg(unix)]
    #[test]
    fn wait_child_with_timeout_kills_and_reaps_timed_out_child() {
        let mut child = Command::new("sh")
            .args(["-c", "sleep 5"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("failed to spawn sleeping child");
        let result = wait_child_with_timeout(&mut child, Duration::from_millis(50))
            .expect("wait_child_with_timeout should not return io error on timeout");
        assert!(result.is_none(), "expected timeout to return Ok(None)");
        assert!(
            matches!(child.try_wait(), Ok(Some(_))),
            "timed out child should already be killed and reaped"
        );
    }

    #[test]
    fn parse_rh850_r10_at_pc_extracts_halt_register() {
        let log = "\
pc=0x00001400 psw=0x00000020 rbase=0x00000000
r8 =0x00000000 r9 =0x00000000 r10=0x00000011 r11=0x00000000
pc=0x00001646 psw=0x00010020 rbase=0x00000000
r8 =0x00000000 r9 =0x00000000 r10=0x0000014f r11=0x00000000
pc=0x000016460 psw=0x00010020 rbase=0x00000000
r8 =0x00000000 r9 =0x00000000 r10=0xdeadbeef r11=0x00000000
";
        assert_eq!(parse_rh850_r10_at_pc(log, 0x1646), Some(335));
        assert_eq!(parse_rh850_r10_at_pc(log, 0x9999), None);
    }

    #[test]
    fn maps_rh850_cpus_and_builds_gdb_args() {
        for rustauto_cpu in [
            "rh850g4mh",
            "rh850g4mh-fxu",
            "rh850g3m",
            "rh850g3kh",
            "RH850G4MH",
            "  rh850g3m  ",
            "",
        ] {
            assert_eq!(
                map_rh850_qemu_cpu(rustauto_cpu),
                DEFAULT_RH850_CPU,
                "unexpected mapping for '{rustauto_cpu}'"
            );
        }
        assert_eq!(map_rh850_qemu_cpu("g4mh2"), "g4mh2");
        assert_eq!(map_rh850_qemu_cpu("custom-rh850"), "custom-rh850");

        let elf = Path::new("/tmp/rh850_demo.elf");
        assert_eq!(
            build_rh850_gdb_args(elf, "rh850g4mh", 1234),
            vec![
                "-M",
                DEFAULT_RH850_MACHINE,
                "-cpu",
                DEFAULT_RH850_CPU,
                "-nographic",
                "-gdb",
                "tcp::1234",
                "-S",
                "-kernel",
                "/tmp/rh850_demo.elf",
            ]
        );
        assert_eq!(
            build_rh850_gdb_args_for_machine(elf, "rh850-custom", "rh850g3m", 3333),
            vec![
                "-M",
                "rh850-custom",
                "-cpu",
                DEFAULT_RH850_CPU,
                "-nographic",
                "-gdb",
                "tcp::3333",
                "-S",
                "-kernel",
                "/tmp/rh850_demo.elf",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn mock_qemu_rh850_batch_and_gdb_stub_invocation() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SymbolSpec};
        use std::os::unix::fs::PermissionsExt;

        const CHILD_ENV: &str = "TEST_MOCK_RH850_CHILD";
        if std::env::var_os(CHILD_ENV).is_some() {
            let elf_path = PathBuf::from(std::env::var("TEST_RH850_ELF").unwrap());
            let r10 = run_rh850_elf_capture_r10_for_machine(
                &elf_path,
                DEFAULT_RH850_MACHINE,
                "rh850g4mh",
                "_halt",
                Duration::from_secs(2),
            )
            .expect("mock RH850 batch run failed");
            assert_eq!(r10, 108);

            let status =
                run_rh850_elf_gdb(&elf_path, "rh850g3m", 2345).expect("mock RH850 GDB stub failed");
            assert!(status.success());
            return;
        }

        let temp_dir = PrivateTempDir::new("rustauto-mock-rh850").unwrap();
        let elf_path = temp_dir.path().join("rh850.elf");
        let code = [0x00u8, 0x00, 0x00, 0x00];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        builder
            .entry(0x0000_1000)
            .flags(0x0030_1501)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_1000, &code))
            .add_symbol(SymbolSpec::func("_halt", 0x0000_1004, 4, 1));
        write_private_file(&elf_path, &builder.build()).unwrap();

        let mock_bin = temp_dir.path().join("qemu-system-rh850");
        let mock_script = r#"#!/usr/bin/env python3
import sys

args = sys.argv[1:]
assert "-M" in args and args[args.index("-M") + 1] == "rh850-u2b", args
assert "-cpu" in args and args[args.index("-cpu") + 1] == "g4mh2", args
assert "-smp" not in args, args

if "-gdb" in args:
    assert args[args.index("-gdb") + 1] == "tcp::2345", args
    assert "-S" in args, args
    sys.exit(0)

log_path = args[args.index("-D") + 1]
with open(log_path, "w", encoding="utf-8") as lf:
    lf.write("pc=0x00001000 psw=0x00000020\n")
    lf.write("r8 =0x00000000 r9 =0x00000000 r10=0x00000001 r11=0x00000000\n")
    lf.write("pc=0x00001004 psw=0x00000020\n")
    lf.write("r8 =0x00000000 r9 =0x00000000 r10=0x0000006c r11=0x00000000\n")
"#;
        write_private_file(&mock_bin, mock_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_bin).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_bin, perms).unwrap();

        let exe = std::env::current_exe().unwrap();
        let output = Command::new(exe)
            .arg("--exact")
            .arg("tests::mock_qemu_rh850_batch_and_gdb_stub_invocation")
            .arg("--nocapture")
            .env(CHILD_ENV, "1")
            .env("QEMU_RH850", &mock_bin)
            .env("TEST_RH850_ELF", &elf_path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "mock RH850 child failed ({}):\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            stderr
        );
        assert!(
            stderr.contains("[rustauto-runner] Starting ")
                && stderr.contains("-M rh850-u2b -cpu g4mh2")
                && stderr.contains("paused for GDB on tcp::2345"),
            "missing Starting banner in stderr:\n{stderr}"
        );
        assert!(
            stderr.contains("[rustauto-runner] Attach with:")
                && stderr.contains("target remote :2345"),
            "missing Attach banner in stderr:\n{stderr}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn qmp_handshake_times_out_on_stalled_pipe() {
        let mut child = Command::new("sh")
            .args(["-c", "sleep 5"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn stalled qmp mock");
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let start = Instant::now();
        let res = QmpSession::handshake_with_timeout(
            stdin,
            stdout,
            PathBuf::from("/tmp/unused_qmp.bin"),
            Duration::from_millis(80),
        );
        assert!(res.is_none(), "expected QMP handshake timeout");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "QMP handshake blocked too long: {:?}",
            start.elapsed()
        );
        let _ = child.kill();
        let _ = child.wait();
    }
}
