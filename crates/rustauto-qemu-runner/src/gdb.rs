use crate::{PrivateTempDir, write_private_file};
use rustauto_elf::{PT_LOAD, find_symbol_value_elf32, parse_elf32, validate_for_arch};
use rustauto_targets::Architecture;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub const HIL_MAILBOX_SIZE: usize = 64;
/// Maximum allowed `p_memsz` for a single `PT_LOAD` segment (64 MiB).
pub const MAX_LOAD_SEGMENT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum allowed cumulative `p_memsz` across all `PT_LOAD` segments (64 MiB).
pub const MAX_TOTAL_LOAD_BYTES: usize = 64 * 1024 * 1024;

const MAILBOX_MAGIC_BASE: u32 = 0x5248_3835; // "RH85"
const MAILBOX_MAGIC_EXT: u32 = 0x5248_4558; // "RHEX"
const MAILBOX_MAGIC_HV: u32 = 0x5248_4856; // "RHHV"
const MAILBOX_MAGIC_STD: u32 = 0x5248_5354; // "RHST"

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GdbMode {
    Batch,
    Interactive,
}

impl GdbMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "batch" => Ok(Self::Batch),
            "interactive" => Ok(Self::Interactive),
            other => Err(format!(
                "invalid --gdb-mode '{other}' (expected batch or interactive)"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GdbConfig {
    pub target: String,
    pub gdb_bin: Option<String>,
    pub mode: GdbMode,
    pub halt_symbol: String,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxReport {
    pub mode: &'static str,
    pub magic: u32,
    pub status: u32,
    pub passed: bool,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GdbRunReport {
    pub arch: Architecture,
    pub entry: u32,
    pub halt_addr: Option<u32>,
    pub return_register: &'static str,
    pub return_value: Option<u32>,
    pub mailbox: Option<MailboxReport>,
    pub raw_stdout: String,
}

pub fn return_register_for_arch(arch: Architecture) -> &'static str {
    match arch {
        Architecture::TriCore => "d2",
        Architecture::Rh850 => "r10",
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        (meta.permissions().mode() & 0o111) != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Resolves the GDB executable path from an explicit CLI/env value or searches `PATH`
/// for architecture-compatible GDB binaries.
pub fn resolve_gdb_bin(explicit: Option<&str>, arch: Architecture) -> Result<String, String> {
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        let path = Path::new(raw);
        if is_executable_file(path) {
            return Ok(raw.to_string());
        }
        if !raw.contains(std::path::MAIN_SEPARATOR)
            && let Some(found) = find_in_path(raw)
        {
            return Ok(found.display().to_string());
        }
        return Err(format!(
            "configured GDB binary '{raw}' not found or not executable (check --gdb-bin or RUSTAUTO_GDB_BIN)"
        ));
    }

    let candidates: &[&str] = match arch {
        Architecture::Rh850 => &["gdb-multiarch", "rh850-elf-gdb", "v850-elf-gdb", "gdb"],
        Architecture::TriCore => &["gdb-multiarch", "tricore-elf-gdb", "gdb"],
    };

    for candidate in candidates {
        if let Some(found) = find_in_path(candidate) {
            return Ok(found.display().to_string());
        }
    }

    Err(format!(
        "no compatible GDB binary found on PATH (tried {}). Install gdb-multiarch or pass --gdb-bin / RUSTAUTO_GDB_BIN.",
        candidates.join(", ")
    ))
}

/// Extracts all non-empty `PT_LOAD` segments from an ELF32 image, zero-padding each
/// segment up to `p_memsz`, while enforcing per-segment and cumulative size limits.
pub fn extract_load_segments(elf_bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let (_hdr, phdrs) = parse_elf32(elf_bytes)?;
    let mut validated: Vec<(u32, &[u8], usize)> = Vec::new();
    let mut total_memsz: usize = 0;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != PT_LOAD {
            continue;
        }
        if ph.p_memsz < ph.p_filesz {
            return Err(format!("PT_LOAD segment {idx} has p_memsz < p_filesz"));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let memsz = ph.p_memsz as usize;
        if memsz > MAX_LOAD_SEGMENT_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} p_memsz ({memsz} bytes) exceeds per-segment limit ({MAX_LOAD_SEGMENT_BYTES} bytes)"
            ));
        }
        total_memsz = total_memsz.checked_add(memsz).ok_or_else(|| {
            format!(
                "PT_LOAD segment {idx} cumulative p_memsz overflow (limit {MAX_TOTAL_LOAD_BYTES} bytes)"
            )
        })?;
        if total_memsz > MAX_TOTAL_LOAD_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} cumulative p_memsz ({total_memsz} bytes) exceeds total limit ({MAX_TOTAL_LOAD_BYTES} bytes)"
            ));
        }
        let last_offset = ph.p_memsz - 1;
        if ph.p_paddr.checked_add(last_offset).is_none() {
            return Err(format!(
                "PT_LOAD segment {idx} physical address wraps 32-bit space (p_paddr=0x{:08x}, p_memsz=0x{:x})",
                ph.p_paddr, ph.p_memsz
            ));
        }
        if ph.p_vaddr.checked_add(last_offset).is_none() {
            return Err(format!(
                "PT_LOAD segment {idx} virtual address wraps 32-bit space (p_vaddr=0x{:08x}, p_memsz=0x{:x})",
                ph.p_vaddr, ph.p_memsz
            ));
        }
        let off = ph.p_offset as usize;
        let filesz = ph.p_filesz as usize;
        let end = off
            .checked_add(filesz)
            .ok_or_else(|| format!("PT_LOAD segment {idx} offset overflow"))?;
        let payload = elf_bytes
            .get(off..end)
            .ok_or_else(|| format!("PT_LOAD segment {idx} extends past EOF"))?;
        let load_addr = if ph.p_paddr != 0 {
            ph.p_paddr
        } else {
            ph.p_vaddr
        };
        validated.push((load_addr, payload, memsz));
    }

    let mut segments = Vec::with_capacity(validated.len());
    for (idx, (load_addr, payload, memsz)) in validated.into_iter().enumerate() {
        let mut data = Vec::new();
        data.try_reserve_exact(memsz).map_err(|e| {
            format!("failed to allocate {memsz} bytes for PT_LOAD segment {idx}: {e}")
        })?;
        data.extend_from_slice(payload);
        if memsz > payload.len() {
            data.resize(memsz, 0);
        }
        segments.push((load_addr, data));
    }
    Ok(segments)
}

fn parse_gdb_port(port_str: &str) -> Result<u16, String> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid port '{port_str}' in GDB target (expected 1..=65535)"
        ));
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| format!("invalid port '{port_str}' in GDB target (expected 1..=65535)"))?;
    if port == 0 {
        return Err("invalid port '0' in GDB target (expected 1..=65535)".to_string());
    }
    Ok(port)
}

fn is_valid_ipv6_addr(addr: &str) -> bool {
    if addr.is_empty() || !addr.contains(':') {
        return false;
    }
    let (host, zone) = match addr.split_once('%') {
        Some((h, z)) => (h, Some(z)),
        None => (addr, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
    {
        return false;
    }
    if let Some(z) = zone
        && (z.is_empty()
            || !z
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    {
        return false;
    }
    true
}

fn is_valid_serial_device_path(target: &str) -> bool {
    if target.starts_with('/') {
        return target.len() > 1
            && target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'));
    }
    if target.len() > 3 && target[..3].eq_ignore_ascii_case("COM") {
        let digits = &target[3..];
        return !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

/// Validates a GDB remote target specification before it is interpolated into a GDB script.
///
/// Rejects empty strings, leading pipe (`|`) targets, whitespace, newlines, carriage returns,
/// NUL bytes, and other control or non-ASCII characters. Accepts only `<host>:<port>`,
/// `:<port>`, `[<ipv6>]:<port>`, or safe serial device paths (e.g., `/dev/ttyUSB0`, `COM3`).
pub fn validate_gdb_target(target: &str) -> Result<(), String> {
    if target.is_empty() {
        return Err("GDB target must not be empty".to_string());
    }
    if target.starts_with('|') {
        return Err("GDB pipe targets starting with '|' are not allowed".to_string());
    }
    if target
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii())
    {
        return Err(
            "GDB target must not contain whitespace, newlines, or control characters".to_string(),
        );
    }

    if let Some(rest) = target.strip_prefix('[') {
        let Some((addr, port_str)) = rest.split_once("]:") else {
            return Err(format!(
                "invalid IPv6 GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        };
        if !is_valid_ipv6_addr(addr) {
            return Err(format!(
                "invalid IPv6 address in GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        }
        parse_gdb_port(port_str)?;
        return Ok(());
    }

    if is_valid_serial_device_path(target) {
        return Ok(());
    }

    if let Some((host, port_str)) = target.split_once(':') {
        if port_str.contains(':') {
            return Err(format!(
                "invalid GDB target '{target}' (use [ipv6]:<port> for IPv6 addresses)"
            ));
        }
        if !host.is_empty()
            && (host.starts_with('-')
                || !host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')))
        {
            return Err(format!(
                "invalid host '{host}' in GDB target '{target}' (expected <host>:<port>, [ipv6]:<port>, or serial device path)"
            ));
        }
        parse_gdb_port(port_str)?;
        return Ok(());
    }

    Err(format!(
        "invalid GDB target '{target}' (expected <host>:<port>, [ipv6]:<port>, or serial device path)"
    ))
}

/// Validates a halt symbol name before it is interpolated into a GDB `break` command.
///
/// Rejects empty strings, whitespace, control characters, and non-symbol syntax, allowing
/// only valid identifier characters (`A-Z`, `a-z`, `0-9`, `_`, `.`, `$`, `:`).
pub fn validate_halt_symbol(symbol: &str) -> Result<(), String> {
    if symbol.is_empty() {
        return Err("halt symbol must not be empty".to_string());
    }
    if symbol
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii())
    {
        return Err(
            "halt symbol must not contain whitespace, newlines, or control characters".to_string(),
        );
    }
    if !symbol
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b':'))
    {
        return Err(format!(
            "invalid halt symbol '{symbol}' (allowed characters: A-Z, a-z, 0-9, '_', '.', '$', ':')"
        ));
    }
    Ok(())
}

/// Builds a GDB batch command script that connects to a remote target, loads all
/// `PT_LOAD` segments, sets `$pc` to `e_entry`, breaks at `halt_symbol`, runs to
/// completion, prints the return register, optionally dumps `HIL_MAILBOX`, and detaches.
pub fn build_gdb_batch_script(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    return_register: &str,
    seg_files: &[(u32, &Path)],
    mailbox: Option<(u32, &Path, &Path)>,
) -> Result<String, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;

    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some((mb_addr, zero_bin, _out_bin)) = mailbox {
        lines.push(format!(
            "restore {} binary 0x{mb_addr:08x}",
            zero_bin.display()
        ));
    }
    for (paddr, seg_path) in seg_files {
        lines.push(format!(
            "restore {} binary 0x{paddr:08x}",
            seg_path.display()
        ));
    }
    lines.push(format!("set $pc = 0x{e_entry:08x}"));
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    lines.push("continue".to_string());
    lines.push(format!(
        "printf \"RUSTAUTO_RET=0x%08x\\n\", (unsigned int)${return_register}"
    ));
    if let Some((mb_addr, _zero_bin, out_bin)) = mailbox {
        let mb_end = mb_addr.wrapping_add(HIL_MAILBOX_SIZE as u32);
        lines.push(format!(
            "dump binary memory {} 0x{mb_addr:08x} 0x{mb_end:08x}",
            out_bin.display()
        ));
    }
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB initialization script for interactive debugging (`--gdb-mode interactive`).
pub fn build_gdb_interactive_script(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
) -> Result<String, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;

    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    for (paddr, seg_path) in seg_files {
        lines.push(format!(
            "restore {} binary 0x{paddr:08x}",
            seg_path.display()
        ));
    }
    lines.push(format!("set $pc = 0x{e_entry:08x}"));
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Parses the last `RUSTAUTO_RET=0x<hex>` marker emitted by the GDB batch script.
pub fn parse_gdb_return_value(stdout: &str) -> Option<u32> {
    let mut found = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("RUSTAUTO_RET=") {
            let token = rest.split_whitespace().next().unwrap_or("");
            let parsed = if let Some(hex) = token
                .strip_prefix("0x")
                .or_else(|| token.strip_prefix("0X"))
            {
                u32::from_str_radix(hex, 16).ok()
            } else {
                token.parse::<u32>().ok()
            };
            if let Some(val) = parsed {
                found = Some(val);
            }
        }
    }
    found
}

fn read_u32_word(raw: &[u8], word_idx: usize) -> u32 {
    let off = word_idx * 4;
    u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]])
}

/// Decodes a 64-byte `HIL_MAILBOX` memory dump (matching `scripts/hil-u2b24e.py`).
pub fn decode_hil_mailbox(raw: &[u8]) -> Result<MailboxReport, String> {
    if raw.len() < HIL_MAILBOX_SIZE {
        return Err(format!(
            "expected {HIL_MAILBOX_SIZE}B HIL_MAILBOX dump, got {}B",
            raw.len()
        ));
    }
    let magic = read_u32_word(raw, 0);
    let ver = read_u32_word(raw, 1);

    match magic {
        MAILBOX_MAGIC_BASE => {
            let status = read_u32_word(raw, 10);
            let fib10 = read_u32_word(raw, 3);
            let crc = read_u32_word(raw, 9);
            Ok(MailboxReport {
                mode: "base",
                magic,
                status,
                passed: status == 1,
                summary: format!(
                    "mode=base magic=0x{magic:08x} ver={ver} fib10={fib10} crc=0x{crc:08x} status=0x{status:08x}"
                ),
            })
        }
        MAILBOX_MAGIC_EXT => {
            let status = read_u32_word(raw, 13);
            let crc = read_u32_word(raw, 10);
            Ok(MailboxReport {
                mode: "ext",
                magic,
                status,
                passed: status == 1,
                summary: format!(
                    "mode=ext magic=0x{magic:08x} ver={ver} crc=0x{crc:08x} status=0x{status:08x}"
                ),
            })
        }
        MAILBOX_MAGIC_HV => {
            let status = read_u32_word(raw, 8);
            let hvtrap_count = read_u32_word(raw, 5);
            Ok(MailboxReport {
                mode: "hv",
                magic,
                status,
                passed: status == 1,
                summary: format!(
                    "mode=hv magic=0x{magic:08x} ver={ver} hvtrap_count={hvtrap_count} status=0x{status:08x}"
                ),
            })
        }
        MAILBOX_MAGIC_STD => {
            let status = read_u32_word(raw, 10);
            let collections = read_u32_word(raw, 2);
            Ok(MailboxReport {
                mode: "std",
                magic,
                status,
                passed: status == 1,
                summary: format!(
                    "mode=std magic=0x{magic:08x} ver={ver} collections={collections} status=0x{status:08x}"
                ),
            })
        }
        _ => {
            let status = read_u32_word(raw, 10);
            Ok(MailboxReport {
                mode: "raw",
                magic,
                status,
                passed: true,
                summary: format!("mode=raw magic=0x{magic:08x} ver={ver} status=0x{status:08x}"),
            })
        }
    }
}

/// Validates an ELF32 image and executes it over GDB-RSP using either batch or interactive mode.
pub fn run_elf_gdb(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &GdbConfig,
) -> Result<GdbRunReport, String> {
    validate_gdb_target(&cfg.target)?;
    validate_halt_symbol(&cfg.halt_symbol)?;
    validate_for_arch(elf_bytes, arch)?;
    let (hdr, _) = parse_elf32(elf_bytes)?;
    let segments = extract_load_segments(elf_bytes)?;
    let gdb_bin = resolve_gdb_bin(cfg.gdb_bin.as_deref(), arch)?;
    let halt_addr = find_symbol_value_elf32(elf_bytes, &cfg.halt_symbol).unwrap_or(None);
    let mb_addr = find_symbol_value_elf32(elf_bytes, "HIL_MAILBOX").unwrap_or(None);
    let ret_reg = return_register_for_arch(arch);

    let temp_dir = PrivateTempDir::new("rustauto-gdb")?;
    let mut seg_paths: Vec<(u32, PathBuf)> = Vec::with_capacity(segments.len());
    for (idx, (paddr, data)) in segments.iter().enumerate() {
        let seg_path = temp_dir.path().join(format!("seg_{idx}.bin"));
        write_private_file(&seg_path, data)
            .map_err(|e| format!("failed to write segment file {}: {e}", seg_path.display()))?;
        seg_paths.push((*paddr, seg_path));
    }
    let seg_refs: Vec<(u32, &Path)> = seg_paths
        .iter()
        .map(|(paddr, path)| (*paddr, path.as_path()))
        .collect();

    let script_path = temp_dir.path().join("run.gdb");

    if cfg.mode == GdbMode::Interactive {
        let script = build_gdb_interactive_script(
            &cfg.target,
            hdr.e_entry,
            &cfg.halt_symbol,
            halt_addr,
            &seg_refs,
        )?;
        write_private_file(&script_path, script.as_bytes())
            .map_err(|e| format!("failed to write GDB script {}: {e}", script_path.display()))?;

        let mut child = Command::new(&gdb_bin)
            .arg("-nx")
            .arg("-x")
            .arg(&script_path)
            .arg(elf_path)
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("failed to spawn GDB '{gdb_bin}': {e}"))?;

        let status = child
            .wait()
            .map_err(|e| format!("failed while waiting for GDB '{gdb_bin}': {e}"))?;
        if !status.success() {
            return Err(format!(
                "GDB ({gdb_bin}) exited with {status} for {} on {}",
                elf_path.display(),
                cfg.target
            ));
        }

        return Ok(GdbRunReport {
            arch,
            entry: hdr.e_entry,
            halt_addr,
            return_register: ret_reg,
            return_value: None,
            mailbox: None,
            raw_stdout: String::new(),
        });
    }

    let zero_bin = temp_dir.path().join("mailbox_zero.bin");
    let out_bin = temp_dir.path().join("mailbox_out.bin");
    let mailbox_paths = if let Some(addr) = mb_addr {
        write_private_file(&zero_bin, &[0u8; HIL_MAILBOX_SIZE]).map_err(|e| {
            format!(
                "failed to write mailbox zero file {}: {e}",
                zero_bin.display()
            )
        })?;
        Some((addr, zero_bin.as_path(), out_bin.as_path()))
    } else {
        None
    };

    let script = build_gdb_batch_script(
        &cfg.target,
        hdr.e_entry,
        &cfg.halt_symbol,
        halt_addr,
        ret_reg,
        &seg_refs,
        mailbox_paths,
    )?;
    write_private_file(&script_path, script.as_bytes())
        .map_err(|e| format!("failed to write GDB script {}: {e}", script_path.display()))?;

    let mut child = Command::new(&gdb_bin)
        .arg("-nx")
        .arg("-batch")
        .arg("-x")
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn GDB '{gdb_bin}': {e}"))?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let deadline = Duration::from_millis(cfg.timeout_ms);
    let exit_status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if start.elapsed() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed while waiting for GDB '{gdb_bin}': {e}"));
            }
        }
    };

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let raw_stdout = String::from_utf8_lossy(&stdout_bytes).into_owned();
    let raw_stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();

    let Some(status) = exit_status else {
        return Err(format!(
            "GDB ({gdb_bin}) timed out after {}ms connecting to {} for {}",
            cfg.timeout_ms,
            cfg.target,
            elf_path.display()
        ));
    };

    if !status.success() {
        return Err(format!(
            "GDB ({gdb_bin}) failed with {status} for {} on {}:\nSTDOUT:\n{raw_stdout}\nSTDERR:\n{raw_stderr}",
            elf_path.display(),
            cfg.target
        ));
    }

    let return_value = parse_gdb_return_value(&raw_stdout);
    let mailbox = if mb_addr.is_some() && out_bin.is_file() {
        let raw_mb = fs::read(&out_bin)
            .map_err(|e| format!("failed to read mailbox dump {}: {e}", out_bin.display()))?;
        let report = decode_hil_mailbox(&raw_mb)?;
        if !report.passed {
            return Err(format!(
                "HIL_MAILBOX verification failed for {} on {}: {}",
                elf_path.display(),
                cfg.target,
                report.summary
            ));
        }
        Some(report)
    } else {
        None
    };

    Ok(GdbRunReport {
        arch,
        entry: hdr.e_entry,
        halt_addr,
        return_register: ret_reg,
        return_value,
        mailbox,
        raw_stdout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_batch_script_with_segments_and_mailbox() {
        let seg0 = Path::new("/tmp/seg_0.bin");
        let seg1 = Path::new("/tmp/seg_1.bin");
        let zero = Path::new("/tmp/zero.bin");
        let out = Path::new("/tmp/out.bin");

        let script = build_gdb_batch_script(
            "localhost:2331",
            0xFE00_0000,
            "_halt",
            Some(0xFE00_0100),
            "r10",
            &[(0xFE00_0000, seg0), (0xFDE0_0040, seg1)],
            Some((0xFDE0_0000, zero, out)),
        )
        .unwrap();

        let lines: Vec<&str> = script.lines().collect();
        assert_eq!(lines[0], "set pagination off");
        assert_eq!(lines[1], "set confirm off");
        assert_eq!(lines[2], "target remote localhost:2331");
        assert_eq!(lines[3], "restore /tmp/zero.bin binary 0xfde00000");
        assert_eq!(lines[4], "restore /tmp/seg_0.bin binary 0xfe000000");
        assert_eq!(lines[5], "restore /tmp/seg_1.bin binary 0xfde00040");
        assert_eq!(lines[6], "set $pc = 0xfe000000");
        assert_eq!(lines[7], "break *0xfe000100");
        assert_eq!(lines[8], "continue");
        assert_eq!(
            lines[9],
            "printf \"RUSTAUTO_RET=0x%08x\\n\", (unsigned int)$r10"
        );
        assert_eq!(
            lines[10],
            "dump binary memory /tmp/out.bin 0xfde00000 0xfde00040"
        );
        assert_eq!(lines[11], "detach");
        assert_eq!(lines[12], "quit");
    }

    #[test]
    fn builds_interactive_script_without_continue_or_quit() {
        let seg0 = Path::new("/tmp/seg_0.bin");
        let script = build_gdb_interactive_script(
            "127.0.0.1:3333",
            0x8000_0000,
            "_halt",
            None,
            &[(0x8000_0000, seg0)],
        )
        .unwrap();
        assert!(script.contains("target remote 127.0.0.1:3333"));
        assert!(script.contains("restore /tmp/seg_0.bin binary 0x80000000"));
        assert!(script.contains("set $pc = 0x80000000"));
        assert!(script.contains("break _halt"));
        assert!(!script.contains("\ncontinue\n"));
        assert!(!script.contains("\nquit\n"));
    }

    #[test]
    fn parses_gdb_return_marker_hex_and_decimal() {
        let out = "Breakpoint 1, 0xfe000100 in _halt ()\nRUSTAUTO_RET=0x0000002a\nDetaching...\n";
        assert_eq!(parse_gdb_return_value(out), Some(42));

        let dec = "RUSTAUTO_RET=123\n";
        assert_eq!(parse_gdb_return_value(dec), Some(123));

        assert_eq!(parse_gdb_return_value("no marker here"), None);
    }

    #[test]
    fn decodes_hil_mailbox_pass_and_fail() {
        let mut raw = [0u8; HIL_MAILBOX_SIZE];
        raw[0..4].copy_from_slice(&MAILBOX_MAGIC_BASE.to_le_bytes());
        raw[4..8].copy_from_slice(&1u32.to_le_bytes());
        raw[12..16].copy_from_slice(&55u32.to_le_bytes());
        raw[40..44].copy_from_slice(&1u32.to_le_bytes());
        let ok = decode_hil_mailbox(&raw).unwrap();
        assert_eq!(ok.mode, "base");
        assert!(ok.passed);
        assert!(ok.summary.contains("fib10=55"));

        raw[40..44].copy_from_slice(&0u32.to_le_bytes());
        let fail = decode_hil_mailbox(&raw).unwrap();
        assert!(!fail.passed);
    }

    #[test]
    fn gdb_mode_parsing_accepts_valid_and_rejects_invalid() {
        assert_eq!(GdbMode::parse("batch").unwrap(), GdbMode::Batch);
        assert_eq!(GdbMode::parse("INTERACTIVE").unwrap(), GdbMode::Interactive);
        assert!(GdbMode::parse("invalid").is_err());
    }

    struct TestPhdr {
        p_type: u32,
        p_offset: u32,
        p_vaddr: u32,
        p_paddr: u32,
        p_filesz: u32,
        p_memsz: u32,
        p_flags: u32,
        p_align: u32,
    }

    fn build_test_elf32(
        e_machine: u16,
        e_entry: u32,
        phdrs: &[TestPhdr],
        payload: &[u8],
    ) -> Vec<u8> {
        let phoff = 52u32;
        let phentsize = 32u16;
        let phnum = phdrs.len() as u16;
        let mut elf = vec![0u8; 52 + phdrs.len() * 32 + payload.len()];
        elf[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
        elf[4] = 1; // ELFCLASS32
        elf[5] = 1; // ELFDATA2LSB
        elf[6] = 1; // EV_CURRENT
        elf[16..18].copy_from_slice(&rustauto_elf::ET_EXEC.to_le_bytes());
        elf[18..20].copy_from_slice(&e_machine.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
        elf[24..28].copy_from_slice(&e_entry.to_le_bytes());
        elf[28..32].copy_from_slice(&phoff.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        elf[42..44].copy_from_slice(&phentsize.to_le_bytes());
        elf[44..46].copy_from_slice(&phnum.to_le_bytes());

        for (idx, ph) in phdrs.iter().enumerate() {
            let base = 52 + idx * 32;
            elf[base..base + 4].copy_from_slice(&ph.p_type.to_le_bytes());
            elf[base + 4..base + 8].copy_from_slice(&ph.p_offset.to_le_bytes());
            elf[base + 8..base + 12].copy_from_slice(&ph.p_vaddr.to_le_bytes());
            elf[base + 12..base + 16].copy_from_slice(&ph.p_paddr.to_le_bytes());
            elf[base + 16..base + 20].copy_from_slice(&ph.p_filesz.to_le_bytes());
            elf[base + 20..base + 24].copy_from_slice(&ph.p_memsz.to_le_bytes());
            elf[base + 24..base + 28].copy_from_slice(&ph.p_flags.to_le_bytes());
            elf[base + 28..base + 32].copy_from_slice(&ph.p_align.to_le_bytes());
        }

        let payload_off = 52 + phdrs.len() * 32;
        elf[payload_off..payload_off + payload.len()].copy_from_slice(payload);
        elf
    }

    #[test]
    fn extract_load_segments_rejects_single_segment_above_limit() {
        let oversized = (MAX_LOAD_SEGMENT_BYTES as u32) + 1;
        let elf = build_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x8000_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 0,
                p_vaddr: 0x8000_0000,
                p_paddr: 0x8000_0000,
                p_filesz: 0,
                p_memsz: oversized,
                p_flags: 5,
                p_align: 4,
            }],
            &[],
        );

        let err = extract_load_segments(&elf).unwrap_err();
        assert!(
            err.contains(&oversized.to_string()),
            "error should include offending size: {err}"
        );
        assert!(
            err.contains(&MAX_LOAD_SEGMENT_BYTES.to_string()),
            "error should include per-segment limit: {err}"
        );
    }

    #[test]
    fn extract_load_segments_rejects_cumulative_size_above_limit() {
        let half_plus_one = (MAX_TOTAL_LOAD_BYTES / 2 + 4096) as u32;
        assert!((half_plus_one as usize) <= MAX_LOAD_SEGMENT_BYTES);
        let elf = build_test_elf32(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[
                TestPhdr {
                    p_type: PT_LOAD,
                    p_offset: 0,
                    p_vaddr: 0x1000_0000,
                    p_paddr: 0x1000_0000,
                    p_filesz: 0,
                    p_memsz: half_plus_one,
                    p_flags: 5,
                    p_align: 4,
                },
                TestPhdr {
                    p_type: PT_LOAD,
                    p_offset: 0,
                    p_vaddr: 0x2000_0000,
                    p_paddr: 0x2000_0000,
                    p_filesz: 0,
                    p_memsz: half_plus_one,
                    p_flags: 6,
                    p_align: 4,
                },
            ],
            &[],
        );

        let err = extract_load_segments(&elf).unwrap_err();
        assert!(
            err.contains("cumulative"),
            "error should mention cumulative limit: {err}"
        );
        assert!(
            err.contains(&MAX_TOTAL_LOAD_BYTES.to_string()),
            "error should include total limit: {err}"
        );
    }

    #[test]
    fn extract_load_segments_rejects_zero_memsz_with_nonzero_filesz() {
        let elf = build_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x8000_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 84,
                p_vaddr: 0x8000_0000,
                p_paddr: 0x8000_0000,
                p_filesz: 4,
                p_memsz: 0,
                p_flags: 5,
                p_align: 4,
            }],
            &[1, 2, 3, 4],
        );

        let err = extract_load_segments(&elf).unwrap_err();
        assert!(
            err.contains("p_memsz < p_filesz"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn extract_load_segments_rejects_32bit_address_wraparound() {
        let paddr_wrap = build_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x8000_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 0,
                p_vaddr: 0x8000_0000,
                p_paddr: 0xFFFF_F000,
                p_filesz: 0,
                p_memsz: 0x2000,
                p_flags: 5,
                p_align: 4,
            }],
            &[],
        );
        let err = extract_load_segments(&paddr_wrap).unwrap_err();
        assert!(
            err.contains("wraps 32-bit space"),
            "expected physical wraparound error: {err}"
        );

        let vaddr_wrap = build_test_elf32(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 0,
                p_vaddr: 0xFFFF_F000,
                p_paddr: 0x0000_0000,
                p_filesz: 0,
                p_memsz: 0x2000,
                p_flags: 5,
                p_align: 4,
            }],
            &[],
        );
        let err = extract_load_segments(&vaddr_wrap).unwrap_err();
        assert!(
            err.contains("wraps 32-bit space"),
            "expected virtual wraparound error: {err}"
        );

        // Segment ending exactly at 0xFFFF_FFFF does not wrap and is accepted.
        let exact_end = build_test_elf32(
            rustauto_elf::EM_V800,
            0xFFFF_F000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 0,
                p_vaddr: 0xFFFF_F000,
                p_paddr: 0xFFFF_F000,
                p_filesz: 0,
                p_memsz: 0x1000,
                p_flags: 5,
                p_align: 4,
            }],
            &[],
        );
        let segs = extract_load_segments(&exact_end).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0xFFFF_F000);
        assert_eq!(segs[0].1.len(), 0x1000);
    }

    #[test]
    fn extract_load_segments_accepts_valid_tricore_and_rh850_images() {
        let tricore_code = [0x00u8, 0x90, 0x00, 0x00];
        let tricore_elf = build_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x8000_0000,
            &[
                TestPhdr {
                    p_type: PT_LOAD,
                    p_offset: 52 + 2 * 32,
                    p_vaddr: 0x8000_0000,
                    p_paddr: 0x8000_0000,
                    p_filesz: tricore_code.len() as u32,
                    p_memsz: 16,
                    p_flags: 5,
                    p_align: 4,
                },
                TestPhdr {
                    p_type: PT_LOAD,
                    p_offset: 0,
                    p_vaddr: 0x7000_0000,
                    p_paddr: 0x7000_0000,
                    p_filesz: 0,
                    p_memsz: 0,
                    p_flags: 6,
                    p_align: 4,
                },
            ],
            &tricore_code,
        );
        let segs = extract_load_segments(&tricore_elf).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0x8000_0000);
        assert_eq!(segs[0].1.len(), 16);
        assert_eq!(&segs[0].1[..4], &tricore_code);
        assert!(segs[0].1[4..].iter().all(|&b| b == 0));

        let rh850_code = [0x7F, 0x00, 0x00, 0x00];
        let rh850_elf = build_test_elf32(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 52 + 32,
                p_vaddr: 0xFE00_0000,
                p_paddr: 0,
                p_filesz: rh850_code.len() as u32,
                p_memsz: 8,
                p_flags: 5,
                p_align: 4,
            }],
            &rh850_code,
        );
        let segs = extract_load_segments(&rh850_elf).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0xFE00_0000);
        assert_eq!(segs[0].1, vec![0x7F, 0x00, 0x00, 0x00, 0, 0, 0, 0]);
    }

    #[test]
    fn run_elf_gdb_rejects_oversized_segment_before_gdb_or_tempdir() {
        let elf = build_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x8000_0000,
            &[TestPhdr {
                p_type: PT_LOAD,
                p_offset: 0,
                p_vaddr: 0x8000_0000,
                p_paddr: 0x8000_0000,
                p_filesz: 0,
                p_memsz: 0x0800_0000, // 128 MiB
                p_flags: 5,
                p_align: 4,
            }],
            &[],
        );
        let cfg = GdbConfig {
            target: "127.0.0.1:2331".to_string(),
            gdb_bin: Some("/nonexistent/gdb".to_string()),
            mode: GdbMode::Batch,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 1000,
        };
        let err = run_elf_gdb(
            Path::new("oversized.elf"),
            &elf,
            Architecture::TriCore,
            &cfg,
        )
        .unwrap_err();
        assert!(
            err.contains("exceeds per-segment limit"),
            "expected segment limit error before GDB/tempdir: {err}"
        );
    }

    #[test]
    fn validate_gdb_target_accepts_safe_specs_and_rejects_injections() {
        for valid in [
            "localhost:2331",
            "127.0.0.1:3333",
            ":2331",
            "[::1]:2331",
            "[2001:db8::1]:3333",
            "[fe80::1%eth0]:2331",
            "probe-01.local:2331",
            "/dev/ttyUSB0",
            "/dev/serial/by-id/usb-SEGGER_J-Link-if00",
            "COM3",
        ] {
            assert!(
                validate_gdb_target(valid).is_ok(),
                "expected valid GDB target: {valid:?}"
            );
        }

        for invalid in [
            "",
            "   ",
            "|sh -c id",
            "|/bin/sh",
            "127.0.0.1:2331\nprintf \"RUSTAUTO_RET=0x13370001\\n\"\nquit",
            "127.0.0.1:2331\rquit",
            "127.0.0.1:2331\0",
            "127.0.0.1:2331 extra",
            " 127.0.0.1:2331",
            "127.0.0.1:2331 ",
            "127.0.0.1:0",
            "127.0.0.1:70000",
            "127.0.0.1:abc",
            "localhost",
            "::1:2331",
            "[::1]",
            "[]:2331",
            "[notipv6]:2331",
            "-badhost:2331",
            "/",
            "/dev/ttyUSB0;quit",
            "COM",
            "COMabc",
        ] {
            assert!(
                validate_gdb_target(invalid).is_err(),
                "expected invalid GDB target to be rejected: {invalid:?}"
            );
        }
    }

    #[test]
    fn validate_halt_symbol_accepts_valid_identifiers_and_rejects_injections() {
        for valid in [
            "_halt",
            "halt",
            "app::halt",
            "_ZN3app4halt17h1234567890abcdefE",
            ".Lhalt",
            "foo$bar",
            "mod.sub::sym_1",
        ] {
            assert!(
                validate_halt_symbol(valid).is_ok(),
                "expected valid halt symbol: {valid:?}"
            );
        }

        for invalid in [
            "",
            "   ",
            "_halt\nprintf \"RUSTAUTO_RET=0x13370002\\n\"\nquit",
            "_halt\rquit",
            "_halt\0",
            "_halt extra",
            "*0xfe000000",
            "*0xfe000000\nquit",
            "_halt;quit",
            "\"_halt\"",
        ] {
            assert!(
                validate_halt_symbol(invalid).is_err(),
                "expected invalid halt symbol to be rejected: {invalid:?}"
            );
        }
    }

    #[test]
    fn script_builders_reject_malformed_target_and_symbol() {
        let seg0 = Path::new("/tmp/seg_0.bin");
        assert!(
            build_gdb_batch_script(
                "127.0.0.1:2331\nquit",
                0xFE00_0000,
                "_halt",
                None,
                "r10",
                &[(0xFE00_0000, seg0)],
                None,
            )
            .is_err()
        );
        assert!(
            build_gdb_batch_script(
                "|/bin/sh",
                0xFE00_0000,
                "_halt",
                None,
                "r10",
                &[(0xFE00_0000, seg0)],
                None,
            )
            .is_err()
        );
        assert!(
            build_gdb_batch_script(
                "127.0.0.1:2331",
                0xFE00_0000,
                "_halt\nquit",
                None,
                "r10",
                &[(0xFE00_0000, seg0)],
                None,
            )
            .is_err()
        );
        assert!(
            build_gdb_interactive_script(
                "127.0.0.1:2331\rquit",
                0x8000_0000,
                "_halt",
                None,
                &[(0x8000_0000, seg0)],
            )
            .is_err()
        );
        assert!(
            build_gdb_interactive_script(
                "127.0.0.1:2331",
                0x8000_0000,
                "*0x80000004\nquit",
                None,
                &[(0x8000_0000, seg0)],
            )
            .is_err()
        );
    }
}
