use crate::{
    DEFAULT_RTT_POLL_INTERVAL_MS, MAX_RTT_BUFFER_SIZE, RttControlBlock32, RttStreamState,
    SEGGER_RTT_CB_MIN_SIZE_32, SEGGER_RTT_CB_SIZE_32, SEGGER_RTT_DESC_SIZE_32,
    SEGGER_RTT_DROPPED_SYMBOL, SEGGER_RTT_SYMBOL, wait_child_with_timeout,
};
use rustauto_elf::{
    PT_LOAD, find_symbol_value_elf32, find_symbol_values_elf32, parse_elf32, validate_for_arch,
};
use rustauto_targets::Architecture;
use rustauto_targets::self_test::is_executable_file;
use rustauto_targets::temp_fs::{PrivateTempDir, write_private_file};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GdbProbe {
    #[default]
    OpenOcd,
    JLink,
    Generic,
}

impl GdbProbe {
    pub fn parse(raw: &str, source: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "openocd" => Ok(Self::OpenOcd),
            "jlink" => Ok(Self::JLink),
            "generic" => Ok(Self::Generic),
            other => Err(format!(
                "invalid GDB probe '{other}' from {source} (expected openocd, jlink, or generic)"
            )),
        }
    }

    fn pre_load_reset_cmd(self) -> Option<&'static str> {
        match self {
            Self::OpenOcd => Some("monitor reset halt"),
            Self::JLink => Some("monitor reset"),
            Self::Generic => None,
        }
    }

    fn post_load_batch_reset_cmd(self) -> Option<&'static str> {
        match self {
            Self::OpenOcd => Some("monitor reset"),
            Self::JLink => Some("monitor reset"),
            Self::Generic => None,
        }
    }

    fn post_load_interactive_reset_cmd(self) -> Option<&'static str> {
        match self {
            Self::OpenOcd => Some("monitor reset halt"),
            Self::JLink => Some("monitor reset"),
            Self::Generic => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GdbConfig {
    pub target: String,
    pub gdb_bin: Option<String>,
    pub mode: GdbMode,
    pub probe: GdbProbe,
    pub halt_symbol: String,
    pub timeout_ms: u64,
    pub capture_rtt: bool,
    pub stream_rtt: bool,
    pub stdin_data: Vec<u8>,
    pub flash: bool,
    pub rtt_entry_symbol: Option<String>,
    pub rtt_poll_interval_ms: u64,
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
    pub console_output: String,
    pub raw_stdout: String,
    pub rtt_dropped: Option<u32>,
    pub flash_verified_sections: usize,
}

/// Optional `_SEGGER_RTT` file paths and symbol addresses interpolated into GDB scripts.
#[derive(Debug, Clone, Copy)]
pub struct GdbRttScriptConfig<'a> {
    pub cb_addr: u32,
    pub cb_out: Option<&'a Path>,
    pub up_out: Option<&'a Path>,
    pub down_in: Option<(&'a Path, usize)>,
    pub down_inject_addr: Option<u32>,
    pub dropped_addr: Option<u32>,
}

pub fn return_register_for_arch(arch: Architecture) -> &'static str {
    match arch {
        Architecture::TriCore => "d2",
        Architecture::Rh850 => "r10",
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

/// Resolves the post-startup entry symbol address used to defer RTT stdin injection
/// until after target `.bss` clearing and `.data` initialization complete.
///
/// When `override_symbol` is `Some`, only that symbol is queried; otherwise
/// `rust_main`, `main`, `_rust_main`, and `_main` are tried in order.
pub fn resolve_rtt_entry_symbol(
    elf_bytes: &[u8],
    override_symbol: Option<&str>,
) -> Option<(String, u32)> {
    if let Some(sym) = override_symbol.map(str::trim).filter(|s| !s.is_empty()) {
        return find_symbol_value_elf32(elf_bytes, sym)
            .ok()
            .flatten()
            .map(|addr| (sym.to_string(), addr));
    }
    const CANDIDATES: &[&str] = &["rust_main", "main", "_rust_main", "_main"];
    let Ok(vals) = find_symbol_values_elf32(elf_bytes, CANDIDATES) else {
        return None;
    };
    for (name, addr) in CANDIDATES.iter().zip(vals) {
        if let Some(addr) = addr {
            return Some(((*name).to_string(), addr));
        }
    }
    None
}

fn format_gdb_path(path: &Path) -> String {
    let raw = path.display().to_string();
    let needs_quote = raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'));
    if !needs_quote {
        return raw;
    }
    let mut quoted = String::with_capacity(raw.len() + 2);
    quoted.push('"');
    for ch in raw.chars() {
        if matches!(ch, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

fn format_mi_console_cmd(console_cmd: &str) -> String {
    let mut escaped = String::with_capacity(console_cmd.len());
    for ch in console_cmd.chars() {
        if matches!(ch, '"' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    format!("-interpreter-exec console \"{escaped}\"")
}

fn build_gdb_script_preamble(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
    mailbox_zero: Option<(u32, &Path)>,
) -> Result<Vec<String>, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;

    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some((mb_addr, zero_bin)) = mailbox_zero {
        lines.push(format!(
            "restore {} binary 0x{mb_addr:08x}",
            format_gdb_path(zero_bin)
        ));
    }
    for (paddr, seg_path) in seg_files {
        lines.push(format!(
            "restore {} binary 0x{paddr:08x}",
            format_gdb_path(seg_path)
        ));
    }
    lines.push(format!("set $pc = 0x{e_entry:08x}"));
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    Ok(lines)
}

fn append_rtt_down_inject_lines(
    lines: &mut Vec<String>,
    cb_addr: u32,
    down_path: &Path,
    down_len: usize,
) {
    if down_len == 0 {
        return;
    }
    let num_up_addr = cb_addr.wrapping_add(16);
    let num_down_addr = cb_addr.wrapping_add(20);
    lines.push(format!("set $rtt_num_up = *(int *)0x{num_up_addr:08x}"));
    lines.push(format!("set $rtt_num_down = *(int *)0x{num_down_addr:08x}"));
    lines.push(format!(
        "if $rtt_num_up >= 1 && $rtt_num_up <= {MAX_RTT_UP_BUFFERS} && $rtt_num_down >= 1"
    ));
    lines.push(format!(
        "  set $rtt_down0 = 0x{cb_addr:08x} + 24 + ($rtt_num_up * 24)"
    ));
    lines.push("  set $rtt_down_buf = *(unsigned int *)($rtt_down0 + 4)".to_string());
    lines.push("  set $rtt_down_sz = *(unsigned int *)($rtt_down0 + 8)".to_string());
    lines.push(format!(
        "  if $rtt_down_buf != 0 && $rtt_down_sz > 1 && $rtt_down_sz <= {MAX_RTT_BUFFER_SIZE}"
    ));
    lines.push(format!("    set $rtt_down_n = {down_len}"));
    lines.push("    if $rtt_down_n >= $rtt_down_sz".to_string());
    lines.push("      set $rtt_down_n = $rtt_down_sz - 1".to_string());
    lines.push("    end".to_string());
    lines.push("    if $rtt_down_n > 0".to_string());
    lines.push(format!(
        "      restore {} binary $rtt_down_buf 0 $rtt_down_n",
        format_gdb_path(down_path)
    ));
    lines.push("      set *(unsigned int *)($rtt_down0 + 12) = $rtt_down_n".to_string());
    lines.push("    end".to_string());
    lines.push("  end".to_string());
    lines.push("end".to_string());
}

fn append_deferred_rtt_down_inject_lines(
    lines: &mut Vec<String>,
    e_entry: u32,
    cb_addr: u32,
    down_path: &Path,
    down_len: usize,
    inject_addr: Option<u32>,
) {
    if down_len == 0 {
        return;
    }
    if let Some(addr) = inject_addr
        && addr != e_entry
    {
        lines.push(format!("tbreak *0x{addr:08x}"));
        lines.push("continue".to_string());
    }
    append_rtt_down_inject_lines(lines, cb_addr, down_path, down_len);
}

fn append_rtt_up_dump_lines(lines: &mut Vec<String>, cb_addr: u32, cb_out: &Path, up_out: &Path) {
    let cb_end = cb_addr.wrapping_add(SEGGER_RTT_CB_SIZE_32 as u32);
    let num_up_addr = cb_addr.wrapping_add(16);
    let up_buf_addr = cb_addr.wrapping_add(28);
    let up_sz_addr = cb_addr.wrapping_add(32);
    lines.push(format!(
        "dump binary memory {} 0x{cb_addr:08x} 0x{cb_end:08x}",
        format_gdb_path(cb_out)
    ));
    lines.push(format!("set $rtt_num_up = *(int *)0x{num_up_addr:08x}"));
    lines.push("if $rtt_num_up >= 1".to_string());
    lines.push(format!(
        "  set $rtt_up_buf = *(unsigned int *)0x{up_buf_addr:08x}"
    ));
    lines.push(format!(
        "  set $rtt_up_sz = *(unsigned int *)0x{up_sz_addr:08x}"
    ));
    lines.push(format!(
        "  if $rtt_up_buf != 0 && $rtt_up_sz > 1 && $rtt_up_sz <= {MAX_RTT_BUFFER_SIZE}"
    ));
    lines.push(format!(
        "    dump binary memory {} $rtt_up_buf ($rtt_up_buf + $rtt_up_sz)",
        format_gdb_path(up_out)
    ));
    lines.push("  end".to_string());
    lines.push("end".to_string());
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
    build_gdb_batch_script_with_rtt(
        target,
        e_entry,
        halt_symbol,
        halt_addr,
        return_register,
        seg_files,
        mailbox,
        None,
    )
}

/// Builds a GDB batch command script with optional `_SEGGER_RTT` down-buffer stdin
/// injection before `continue` and up-buffer console dumping at halt.
#[allow(clippy::too_many_arguments)]
pub fn build_gdb_batch_script_with_rtt(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    return_register: &str,
    seg_files: &[(u32, &Path)],
    mailbox: Option<(u32, &Path, &Path)>,
    rtt: Option<GdbRttScriptConfig<'_>>,
) -> Result<String, String> {
    let mut lines = build_gdb_script_preamble(
        target,
        e_entry,
        halt_symbol,
        halt_addr,
        seg_files,
        mailbox.map(|(mb_addr, zero_bin, _out_bin)| (mb_addr, zero_bin)),
    )?;
    if let Some(rtt_cfg) = rtt
        && let Some((down_path, down_len)) = rtt_cfg.down_in
    {
        append_deferred_rtt_down_inject_lines(
            &mut lines,
            e_entry,
            rtt_cfg.cb_addr,
            down_path,
            down_len,
            rtt_cfg.down_inject_addr,
        );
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
    if let Some(rtt_cfg) = rtt {
        if let (Some(cb_out), Some(up_out)) = (rtt_cfg.cb_out, rtt_cfg.up_out) {
            append_rtt_up_dump_lines(&mut lines, rtt_cfg.cb_addr, cb_out, up_out);
        }
        if let Some(dropped_addr) = rtt_cfg.dropped_addr {
            lines.push(format!(
                "printf \"RUSTAUTO_RTT_DROPPED=%u\\n\", *(unsigned int *)0x{dropped_addr:08x}"
            ));
        }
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
    build_gdb_interactive_script_with_rtt(target, e_entry, halt_symbol, halt_addr, seg_files, None)
}

/// Builds a GDB initialization script for interactive debugging with optional
/// `_SEGGER_RTT.aDown[0]` stdin preloading (deferred past startup when `down_inject_addr` is set).
pub fn build_gdb_interactive_script_with_rtt(
    target: &str,
    e_entry: u32,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    seg_files: &[(u32, &Path)],
    rtt: Option<GdbRttScriptConfig<'_>>,
) -> Result<String, String> {
    let mut lines =
        build_gdb_script_preamble(target, e_entry, halt_symbol, halt_addr, seg_files, None)?;
    if let Some(rtt_cfg) = rtt
        && let Some((down_path, down_len)) = rtt_cfg.down_in
    {
        append_deferred_rtt_down_inject_lines(
            &mut lines,
            e_entry,
            rtt_cfg.cb_addr,
            down_path,
            down_len,
            rtt_cfg.down_inject_addr,
        );
    }
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB batch script for Flash programming (`--flash`), using GDB `load`,
/// `compare-sections`, and probe-specific target reset commands instead of RAM-only `restore`.
pub fn build_gdb_flash_batch_script(target: &str, probe: GdbProbe) -> Result<String, String> {
    validate_gdb_target(target)?;
    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some(cmd) = probe.pre_load_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("load".to_string());
    lines.push("compare-sections".to_string());
    if let Some(cmd) = probe.post_load_batch_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("detach".to_string());
    lines.push("quit".to_string());
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Builds a GDB interactive script for Flash programming (`--flash --gdb-mode interactive`),
/// programming Flash with `load` and `compare-sections`, resetting to halted state using
/// probe-specific reset commands, and setting a breakpoint at `halt_symbol`.
pub fn build_gdb_flash_interactive_script(
    target: &str,
    halt_symbol: &str,
    halt_addr: Option<u32>,
    probe: GdbProbe,
) -> Result<String, String> {
    validate_gdb_target(target)?;
    validate_halt_symbol(halt_symbol)?;
    let mut lines = vec![
        "set pagination off".to_string(),
        "set confirm off".to_string(),
        format!("target remote {target}"),
    ];
    if let Some(cmd) = probe.pre_load_reset_cmd() {
        lines.push(cmd.to_string());
    }
    lines.push("load".to_string());
    lines.push("compare-sections".to_string());
    if let Some(cmd) = probe.post_load_interactive_reset_cmd() {
        lines.push(cmd.to_string());
    }
    match halt_addr {
        Some(addr) => lines.push(format!("break *0x{addr:08x}")),
        None => lines.push(format!("break {halt_symbol}")),
    }
    let mut script = lines.join("\n");
    script.push('\n');
    Ok(script)
}

/// Parses GDB `load` and `compare-sections` output from a batch flash run and returns the
/// number of verified (`matched.`) sections.
///
/// Fails if any line reports `MIS-MATCHED!`, a load/flash `Error` or `failed` diagnostic,
/// or if `compare-sections` reports zero matched sections.
pub fn verify_gdb_flash_output(raw_stdout: &str, raw_stderr: &str) -> Result<usize, String> {
    let mut mismatch_lines = Vec::new();
    let mut error_lines = Vec::new();
    let mut matched_sections = 0usize;

    for line in raw_stdout.lines().chain(raw_stderr.lines()) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("MIS-MATCHED!") {
            mismatch_lines.push(trimmed);
            continue;
        }
        if trimmed.ends_with("matched.") {
            matched_sections += 1;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("reading symbols from")
            || lower.starts_with("loading section")
            || lower.starts_with("start address")
            || lower.starts_with("transfer rate")
            || lower.starts_with("warning:")
        {
            continue;
        }
        if lower.contains("error erasing")
            || lower.contains("error writing")
            || lower.contains("error flashing")
            || lower.contains("load failed")
            || lower.contains("failed to")
            || lower.contains("memory access error")
            || lower.contains("cannot access memory")
            || lower.contains("error:")
        {
            error_lines.push(trimmed);
        }
    }

    if !mismatch_lines.is_empty() {
        return Err(format!(
            "GDB compare-sections detected flash verification mismatch:\n{}",
            mismatch_lines.join("\n")
        ));
    }

    if !error_lines.is_empty() {
        return Err(format!(
            "GDB flash programming reported errors:\n{}",
            error_lines.join("\n")
        ));
    }

    if matched_sections == 0 {
        return Err(
            "GDB compare-sections reported 0 matched sections; flash verification could not be confirmed"
                .to_string(),
        );
    }

    Ok(matched_sections)
}

/// Parses the last `RUSTAUTO_RET=0x<hex>` marker emitted by the GDB batch script.
pub fn parse_gdb_return_value(stdout: &str) -> Option<u32> {
    parse_gdb_marker_u32(stdout, "RUSTAUTO_RET=")
}

/// Parses the last `RUSTAUTO_RTT_DROPPED=<u32>` marker emitted by the GDB batch script.
pub fn parse_gdb_rtt_dropped(stdout: &str) -> Option<u32> {
    parse_gdb_marker_u32(stdout, "RUSTAUTO_RTT_DROPPED=")
}

fn parse_gdb_marker_u32(stdout: &str, prefix: &str) -> Option<u32> {
    let mut found = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(prefix) {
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

fn decode_rtt_dump(cb_path: &Path, up_path: &Path) -> String {
    let Ok(cb_bytes) = fs::read(cb_path) else {
        return String::new();
    };
    let Some(cb) = RttControlBlock32::parse(&cb_bytes) else {
        return String::new();
    };
    let Ok(up_bytes) = fs::read(up_path) else {
        return String::new();
    };
    if up_bytes.len() < cb.up.size as usize {
        return String::new();
    }
    let mut state = RttStreamState::default();
    let drained = state.drain_with(&cb, |addr, len| {
        let off = addr.checked_sub(cb.up.p_buffer)? as usize;
        let end = off.checked_add(len)?;
        up_bytes.get(off..end).map(|s| s.to_vec())
    });
    String::from_utf8_lossy(&drained).into_owned()
}

fn encode_hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let raw = hex.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        let hi = (raw[i] as char).to_digit(16)?;
        let lo = (raw[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(out)
}

fn parse_mi_memory_bytes(line: &str) -> Option<Vec<u8>> {
    let start = line.find("contents=\"")? + "contents=\"".len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    decode_hex_bytes(&rest[..end])
}

fn parse_mi_value_u32(line: &str) -> Option<u32> {
    let start = line.find("value=\"")? + "value=\"".len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let token = rest[..end].split_whitespace().next()?;
    if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse::<u32>().ok()
    }
}

const MAX_RTT_UP_BUFFERS: usize = 64;
const GDB_MI_CLEANUP_GRACE_MS: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MiStopKind {
    HaltOrExit,
    Interrupted,
}

fn classify_mi_stopped(line: &str) -> MiStopKind {
    if line.contains("reason=\"breakpoint-hit\"")
        || line.contains("reason=\"exited")
        || line.contains("reason=\"watchpoint-trigger\"")
        || (line.contains("reason=\"signal-received\"")
            && (line.contains("signal-name=\"SIGSEGV\"")
                || line.contains("signal-name=\"SIGBUS\"")
                || line.contains("signal-name=\"SIGILL\"")
                || line.contains("signal-name=\"SIGABRT\"")
                || line.contains("signal-name=\"SIGFPE\"")))
    {
        MiStopKind::HaltOrExit
    } else {
        MiStopKind::Interrupted
    }
}

fn stopped_at_addr(line: &str, expected: u32) -> bool {
    let Some(start) = line.find("addr=\"") else {
        return false;
    };
    let rest = &line[start + "addr=\"".len()..];
    let Some(end) = rest.find('"') else {
        return false;
    };
    let token = rest[..end].trim();
    let parsed = if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse::<u32>().ok()
    };
    parsed == Some(expected)
}

#[derive(Debug, Clone, Copy)]
struct GdbElfSymbols {
    entry: u32,
    halt_addr: Option<u32>,
    mb_addr: Option<u32>,
    rtt_addr: Option<u32>,
    rtt_entry_addr: Option<u32>,
    rtt_dropped_addr: Option<u32>,
}

struct GdbMiSession {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    stderr_handle: Option<thread::JoinHandle<Vec<u8>>>,
    raw_stdout: String,
}

impl GdbMiSession {
    fn spawn(gdb_bin: &str) -> Result<Self, String> {
        let mut child = Command::new(gdb_bin)
            .arg("-nx")
            .arg("--interpreter=mi2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn GDB '{gdb_bin}': {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("failed to open stdin pipe for GDB '{gdb_bin}'"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("failed to open stdout pipe for GDB '{gdb_bin}'"))?;
        let stderr_handle = child.stderr.take().map(|mut pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = pipe.read_to_end(&mut buf);
                buf
            })
        });

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if tx.send(line.clone()).is_err() {
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            child,
            stdin,
            rx,
            stderr_handle,
            raw_stdout: String::new(),
        })
    }

    fn recv_line_until(&mut self, wait_until: Instant) -> Result<Option<String>, String> {
        let now = Instant::now();
        if now >= wait_until {
            return match self.rx.try_recv() {
                Ok(line) => {
                    self.raw_stdout.push_str(&line);
                    Ok(Some(line))
                }
                Err(mpsc::TryRecvError::Empty) => Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("GDB-MI exited unexpectedly".to_string())
                }
            };
        }
        let wait = (wait_until - now).min(Duration::from_millis(50));
        match self.rx.recv_timeout(wait) {
            Ok(line) => {
                self.raw_stdout.push_str(&line);
                Ok(Some(line))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err("GDB-MI exited unexpectedly".to_string())
            }
        }
    }

    fn recv_line(&mut self, deadline: Instant) -> Result<Option<String>, String> {
        if Instant::now() >= deadline {
            return Err("GDB-MI timed out".to_string());
        }
        self.recv_line_until(deadline)
    }

    fn wait_prompt(&mut self, deadline: Instant) -> Result<(), String> {
        loop {
            if let Some(line) = self.recv_line(deadline)?
                && line.trim() == "(gdb)"
            {
                return Ok(());
            }
        }
    }

    fn send_cmd(&mut self, cmd: &str, deadline: Instant) -> Result<String, String> {
        self.stdin
            .write_all(cmd.as_bytes())
            .and_then(|_| self.stdin.write_all(b"\n"))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write GDB-MI command '{cmd}': {e}"))?;

        loop {
            if let Some(line) = self.recv_line(deadline)? {
                let trimmed = line.trim();
                if trimmed.starts_with("^done")
                    || trimmed.starts_with("^connected")
                    || trimmed.starts_with("^running")
                    || trimmed.starts_with("^exit")
                {
                    return Ok(trimmed.to_string());
                }
                if trimmed.starts_with("^error") {
                    return Err(format!("GDB-MI command '{cmd}' failed: {trimmed}"));
                }
            }
        }
    }

    fn read_memory(&mut self, addr: u32, len: usize, deadline: Instant) -> Option<Vec<u8>> {
        if len == 0 {
            return Some(Vec::new());
        }
        let resp = self
            .send_cmd(
                &format!("-data-read-memory-bytes 0x{addr:08x} {len}"),
                deadline,
            )
            .ok()?;
        let bytes = parse_mi_memory_bytes(&resp)?;
        if bytes.len() < len {
            return None;
        }
        Some(bytes[..len].to_vec())
    }

    fn write_memory(&mut self, addr: u32, bytes: &[u8], deadline: Instant) -> bool {
        if bytes.is_empty() {
            return true;
        }
        let hex = encode_hex_bytes(bytes);
        self.send_cmd(
            &format!("-data-write-memory-bytes 0x{addr:08x} {hex}"),
            deadline,
        )
        .is_ok()
    }

    fn read_u32_le(&mut self, addr: u32, deadline: Instant) -> Option<u32> {
        let bytes = self.read_memory(addr, 4, deadline)?;
        let arr: [u8; 4] = bytes.try_into().ok()?;
        Some(u32::from_le_bytes(arr))
    }

    fn read_rtt_cb(
        &mut self,
        rtt_addr: u32,
        need_down: bool,
        deadline: Instant,
    ) -> Option<RttControlBlock32> {
        let initial_len = if need_down {
            SEGGER_RTT_CB_SIZE_32
        } else {
            SEGGER_RTT_CB_MIN_SIZE_32
        };
        let mut cb_bytes = self.read_memory(rtt_addr, initial_len, deadline)?;
        if need_down && cb_bytes.len() >= 24 {
            let max_up = i32::from_le_bytes(cb_bytes[16..20].try_into().ok()?);
            let max_down = i32::from_le_bytes(cb_bytes[20..24].try_into().ok()?);
            if max_up > 1 && (max_up as usize) <= MAX_RTT_UP_BUFFERS && max_down >= 1 {
                let needed = 24usize
                    .checked_add((max_up as usize + 1).checked_mul(SEGGER_RTT_DESC_SIZE_32)?)?;
                cb_bytes = self.read_memory(rtt_addr, needed, deadline)?;
            }
        }
        RttControlBlock32::parse(&cb_bytes)
    }

    fn inject_rtt_down(&mut self, rtt_addr: u32, stdin_data: &[u8], deadline: Instant) {
        if stdin_data.is_empty() {
            return;
        }
        let Some(cb) = self.read_rtt_cb(rtt_addr, true, deadline) else {
            return;
        };
        let Some(plan) = cb.plan_down_write(stdin_data) else {
            return;
        };
        if plan.written == 0 {
            return;
        }
        for (addr, chunk) in &plan.chunks {
            if !self.write_memory(*addr, chunk, deadline) {
                return;
            }
        }
        if let Some(wr_addr) = cb.down_wr_off_addr(rtt_addr) {
            let _ = self.write_memory(wr_addr, &plan.new_wr_off.to_le_bytes(), deadline);
        }
    }

    fn poll_rtt(
        &mut self,
        rtt_addr: u32,
        state: &mut RttStreamState,
        console_output: &mut String,
        stream_to: &mut Option<&mut dyn Write>,
        deadline: Instant,
    ) {
        let Some(cb) = self.read_rtt_cb(rtt_addr, false, deadline) else {
            return;
        };
        let bytes = state.drain_with(&cb, |addr, len| self.read_memory(addr, len, deadline));
        if bytes.is_empty() {
            return;
        }
        if let (Some(rd_addr), Some(new_rd)) = (cb.up_rd_off_addr(rtt_addr), state.host_rd_off()) {
            let _ = self.write_memory(rd_addr, &new_rd.to_le_bytes(), deadline);
        }
        if let Some(writer) = stream_to.as_deref_mut() {
            let _ = writer.write_all(&bytes);
            let _ = writer.flush();
        }
        console_output.push_str(&String::from_utf8_lossy(&bytes));
    }

    fn wait_for_stop(&mut self, deadline: Instant) -> Result<String, String> {
        loop {
            if let Some(line) = self.recv_line(deadline)?
                && line.trim_start().starts_with("*stopped")
            {
                return Ok(line);
            }
        }
    }

    fn interrupt_for_poll(&mut self, deadline: Instant) -> Result<MiStopKind, String> {
        self.stdin
            .write_all(b"-exec-interrupt\n")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("failed to write GDB-MI command '-exec-interrupt': {e}"))?;

        let mut got_result = false;
        let mut stopped_kind: Option<MiStopKind> = None;
        loop {
            if let Some(line) = self.recv_line(deadline)? {
                let trimmed = line.trim();
                if trimmed.starts_with("*stopped") {
                    let kind = classify_mi_stopped(trimmed);
                    if got_result {
                        return Ok(kind);
                    }
                    stopped_kind = Some(kind);
                } else if trimmed.starts_with("^done")
                    || trimmed.starts_with("^connected")
                    || trimmed.starts_with("^running")
                {
                    if let Some(kind) = stopped_kind {
                        return Ok(kind);
                    }
                    got_result = true;
                } else if trimmed.starts_with("^error") {
                    if let Some(kind) = stopped_kind {
                        return Ok(kind);
                    }
                    let lower = trimmed.to_ascii_lowercase();
                    if lower.contains("not running") || lower.contains("no thread") {
                        return Ok(MiStopKind::HaltOrExit);
                    }
                    return Err(format!(
                        "GDB-MI command '-exec-interrupt' failed: {trimmed}"
                    ));
                }
            }
        }
    }

    fn finish(mut self, deadline: Instant) -> (String, String) {
        let exit_deadline =
            deadline.max(Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS));
        let _ = self.send_cmd("-target-detach", exit_deadline);
        let _ = self.send_cmd("-gdb-exit", exit_deadline);
        let remaining = exit_deadline.saturating_duration_since(Instant::now());
        let _ = wait_child_with_timeout(&mut self.child, remaining.min(Duration::from_millis(500)));
        let stderr_bytes = self
            .stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        (
            self.raw_stdout,
            String::from_utf8_lossy(&stderr_bytes).into_owned(),
        )
    }
}

struct GdbMiRunOutcome {
    return_value: Option<u32>,
    mailbox: Option<MailboxReport>,
    console_output: String,
    rtt_dropped: Option<u32>,
}

#[allow(clippy::too_many_arguments)]
fn run_elf_gdb_mi(
    elf_path: &Path,
    arch: Architecture,
    syms: GdbElfSymbols,
    ret_reg: &'static str,
    seg_refs: &[(u32, &Path)],
    zero_bin: Option<&Path>,
    gdb_bin: &str,
    cfg: &GdbConfig,
    mut stream_to: Option<&mut dyn Write>,
) -> Result<GdbRunReport, String> {
    let deadline = Instant::now() + Duration::from_millis(cfg.timeout_ms);
    let mut mi = GdbMiSession::spawn(gdb_bin)?;
    let poll_interval = Duration::from_millis(if cfg.rtt_poll_interval_ms == 0 {
        DEFAULT_RTT_POLL_INTERVAL_MS
    } else {
        cfg.rtt_poll_interval_ms
    });

    let run_res: Result<GdbMiRunOutcome, String> = (|| {
        mi.wait_prompt(deadline)?;
        mi.send_cmd("-gdb-set pagination off", deadline)?;
        mi.send_cmd("-gdb-set confirm off", deadline)?;
        let _ = mi.send_cmd("-gdb-set mi-async on", deadline);
        mi.send_cmd(&format!("-target-select remote {}", cfg.target), deadline)?;

        if let (Some(addr), Some(zpath)) = (syms.mb_addr, zero_bin) {
            let cmd = format!("restore {} binary 0x{addr:08x}", format_gdb_path(zpath));
            mi.send_cmd(&format_mi_console_cmd(&cmd), deadline)?;
        }
        for (paddr, seg_path) in seg_refs {
            let cmd = format!("restore {} binary 0x{paddr:08x}", format_gdb_path(seg_path));
            mi.send_cmd(&format_mi_console_cmd(&cmd), deadline)?;
        }
        mi.send_cmd(&format!("-gdb-set $pc = 0x{:08x}", syms.entry), deadline)?;
        match syms.halt_addr {
            Some(addr) => mi.send_cmd(&format!("-break-insert *0x{addr:08x}"), deadline)?,
            None => mi.send_cmd(&format!("-break-insert {}", cfg.halt_symbol), deadline)?,
        };

        let mut rtt_state = RttStreamState::default();
        let mut console_output = String::new();
        let mut already_halted = false;

        if let Some(addr) = syms.rtt_addr
            && !cfg.stdin_data.is_empty()
        {
            if let Some(inject_addr) = syms.rtt_entry_addr
                && inject_addr != syms.entry
            {
                mi.send_cmd(&format!("-break-insert -t *0x{inject_addr:08x}"), deadline)?;
                mi.send_cmd("-exec-continue", deadline)?;
                match mi.wait_for_stop(deadline) {
                    Ok(stop_line) => {
                        if let Some(halt_addr) = syms.halt_addr
                            && halt_addr != inject_addr
                            && stopped_at_addr(&stop_line, halt_addr)
                        {
                            already_halted = true;
                        } else {
                            mi.inject_rtt_down(addr, &cfg.stdin_data, deadline);
                        }
                    }
                    Err(e) => {
                        let drain_deadline =
                            Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS);
                        let _ = mi.interrupt_for_poll(drain_deadline);
                        if cfg.capture_rtt {
                            mi.poll_rtt(
                                addr,
                                &mut rtt_state,
                                &mut console_output,
                                &mut stream_to,
                                drain_deadline,
                            );
                        }
                        let mut err_msg = format!(
                            "GDB ({gdb_bin}) timed out or disconnected before RTT stdin injection while running {} on {}: {e}",
                            elf_path.display(),
                            cfg.target
                        );
                        if !console_output.is_empty() {
                            err_msg.push_str("\nRTT_CONSOLE:\n");
                            err_msg.push_str(&console_output);
                        }
                        return Err(err_msg);
                    }
                }
            } else {
                mi.inject_rtt_down(addr, &cfg.stdin_data, deadline);
            }
        }

        if !already_halted {
            mi.send_cmd("-exec-continue", deadline)?;
            let poll_rtt_live = syms.rtt_addr.is_some() && cfg.capture_rtt;
            let mut next_poll = Instant::now() + poll_interval;
            let mut timed_out = false;
            let mut disconnect_err: Option<String> = None;

            loop {
                let wait_until = if poll_rtt_live {
                    deadline.min(next_poll)
                } else {
                    deadline
                };
                match mi.recv_line_until(wait_until) {
                    Ok(Some(line)) => {
                        if line.trim_start().starts_with("*stopped") {
                            break;
                        }
                    }
                    Ok(None) => {
                        let now = Instant::now();
                        if now >= deadline {
                            timed_out = true;
                            break;
                        }
                        if poll_rtt_live
                            && now >= next_poll
                            && let Some(addr) = syms.rtt_addr
                        {
                            match mi.interrupt_for_poll(deadline) {
                                Ok(MiStopKind::HaltOrExit) => break,
                                Ok(MiStopKind::Interrupted) => {
                                    mi.poll_rtt(
                                        addr,
                                        &mut rtt_state,
                                        &mut console_output,
                                        &mut stream_to,
                                        deadline,
                                    );
                                    if Instant::now() >= deadline {
                                        timed_out = true;
                                        break;
                                    }
                                    if let Err(e) = mi.send_cmd("-exec-continue", deadline) {
                                        if Instant::now() >= deadline {
                                            timed_out = true;
                                        } else {
                                            disconnect_err = Some(e);
                                        }
                                        break;
                                    }
                                    next_poll = Instant::now() + poll_interval;
                                }
                                Err(_) => {
                                    // Async memory read fallback when stub does not require or
                                    // accept -exec-interrupt during execution.
                                    mi.poll_rtt(
                                        addr,
                                        &mut rtt_state,
                                        &mut console_output,
                                        &mut stream_to,
                                        deadline,
                                    );
                                    next_poll = Instant::now() + poll_interval;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        disconnect_err = Some(e);
                        break;
                    }
                }
            }

            if timed_out {
                let drain_deadline =
                    Instant::now() + Duration::from_millis(GDB_MI_CLEANUP_GRACE_MS);
                let _ = mi.interrupt_for_poll(drain_deadline);
                if let Some(addr) = syms.rtt_addr
                    && cfg.capture_rtt
                {
                    mi.poll_rtt(
                        addr,
                        &mut rtt_state,
                        &mut console_output,
                        &mut stream_to,
                        drain_deadline,
                    );
                }
                let mut err_msg = format!(
                    "GDB ({gdb_bin}) timed out after {}ms while running {} on {}",
                    cfg.timeout_ms,
                    elf_path.display(),
                    cfg.target
                );
                if !console_output.is_empty() {
                    err_msg.push_str("\nRTT_CONSOLE:\n");
                    err_msg.push_str(&console_output);
                }
                return Err(err_msg);
            }

            if let Some(e) = disconnect_err {
                return Err(format!(
                    "GDB ({gdb_bin}) timed out or disconnected while running {} on {}: {e}",
                    elf_path.display(),
                    cfg.target
                ));
            }
        }

        if let Some(addr) = syms.rtt_addr
            && cfg.capture_rtt
        {
            mi.poll_rtt(
                addr,
                &mut rtt_state,
                &mut console_output,
                &mut stream_to,
                deadline,
            );
        }

        let rtt_dropped = syms
            .rtt_dropped_addr
            .and_then(|addr| mi.read_u32_le(addr, deadline));
        if let Some(dropped) = rtt_dropped
            && dropped > 0
        {
            eprintln!(
                "[rustauto-runner] warning: _rustauto_rtt_dropped = {dropped} bytes were dropped while running {}",
                elf_path.display()
            );
        }

        let ret_resp = mi
            .send_cmd(
                &format!("-data-evaluate-expression \"(unsigned int)${ret_reg}\""),
                deadline,
            )
            .ok();
        let return_value = ret_resp.as_deref().and_then(parse_mi_value_u32);

        let mailbox = if let Some(addr) = syms.mb_addr {
            let raw_mb = mi
                .read_memory(addr, HIL_MAILBOX_SIZE, deadline)
                .ok_or_else(|| {
                    format!(
                        "failed to read HIL_MAILBOX over GDB-MI at 0x{addr:08x} for {}",
                        elf_path.display()
                    )
                })?;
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

        Ok(GdbMiRunOutcome {
            return_value,
            mailbox,
            console_output,
            rtt_dropped,
        })
    })();

    let (raw_stdout, raw_stderr) = mi.finish(deadline);
    match run_res {
        Ok(outcome) => Ok(GdbRunReport {
            arch,
            entry: syms.entry,
            halt_addr: syms.halt_addr,
            return_register: ret_reg,
            return_value: outcome.return_value,
            mailbox: outcome.mailbox,
            console_output: outcome.console_output,
            raw_stdout,
            rtt_dropped: outcome.rtt_dropped,
            flash_verified_sections: 0,
        }),
        Err(err) => Err(format!(
            "{err}\nSTDOUT:\n{raw_stdout}\nSTDERR:\n{raw_stderr}"
        )),
    }
}

/// Validates an ELF32 image and executes it over GDB-RSP using either batch or interactive mode.
pub fn run_elf_gdb(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &GdbConfig,
) -> Result<GdbRunReport, String> {
    run_elf_gdb_with_stream(elf_path, elf_bytes, arch, cfg, None)
}

/// Validates an ELF32 image and executes it over GDB-RSP, optionally streaming
/// `_SEGGER_RTT` console output to `stream_to` when GDB-MI streaming is enabled.
pub fn run_elf_gdb_with_stream(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &GdbConfig,
    stream_to: Option<&mut dyn Write>,
) -> Result<GdbRunReport, String> {
    validate_gdb_target(&cfg.target)?;
    validate_halt_symbol(&cfg.halt_symbol)?;
    if let Some(ref entry_sym) = cfg.rtt_entry_symbol {
        validate_halt_symbol(entry_sym)?;
    }
    validate_for_arch(elf_bytes, arch)?;
    let (hdr, _) = parse_elf32(elf_bytes)?;
    let segments = if cfg.flash {
        Vec::new()
    } else {
        extract_load_segments(elf_bytes)?
    };
    let gdb_bin = resolve_gdb_bin(cfg.gdb_bin.as_deref(), arch)?;
    let [halt_addr, mb_addr, rtt_addr, rtt_dropped_addr] = match find_symbol_values_elf32(
        elf_bytes,
        &[
            cfg.halt_symbol.as_str(),
            "HIL_MAILBOX",
            SEGGER_RTT_SYMBOL,
            SEGGER_RTT_DROPPED_SYMBOL,
        ],
    ) {
        Ok(vals) => {
            if cfg.flash {
                [vals[0], None, None, None]
            } else {
                [vals[0], vals[1], vals[2], vals[3]]
            }
        }
        Err(_) => [None, None, None, None],
    };
    let ret_reg = return_register_for_arch(arch);

    let rtt_entry_addr = if rtt_addr.is_some() && !cfg.stdin_data.is_empty() {
        match resolve_rtt_entry_symbol(elf_bytes, cfg.rtt_entry_symbol.as_deref()) {
            Some((_sym, addr)) => Some(addr),
            None => {
                if let Some(ref sym) = cfg.rtt_entry_symbol {
                    eprintln!(
                        "[rustauto-runner] warning: RTT entry symbol '{sym}' not found in {}; \
                         falling back to pre-startup stdin injection at 0x{:08x} \
                         (startup .bss/.data init may overwrite stdin)",
                        elf_path.display(),
                        hdr.e_entry
                    );
                } else {
                    eprintln!(
                        "[rustauto-runner] warning: neither 'rust_main' nor 'main' found in {}; \
                         falling back to pre-startup stdin injection at 0x{:08x} \
                         (startup .bss/.data init may overwrite stdin)",
                        elf_path.display(),
                        hdr.e_entry
                    );
                }
                None
            }
        }
    } else {
        None
    };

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
    let rtt_down_in_path = temp_dir.path().join("rtt_down_in.bin");
    let rtt_down_in = if let Some(addr) = rtt_addr
        && !cfg.stdin_data.is_empty()
    {
        write_private_file(&rtt_down_in_path, &cfg.stdin_data).map_err(|e| {
            format!(
                "failed to write RTT stdin file {}: {e}",
                rtt_down_in_path.display()
            )
        })?;
        Some((addr, rtt_down_in_path.as_path(), cfg.stdin_data.len()))
    } else {
        None
    };

    if cfg.mode == GdbMode::Interactive {
        let interactive_rtt = rtt_down_in.map(|(cb_addr, path, len)| GdbRttScriptConfig {
            cb_addr,
            cb_out: None,
            up_out: None,
            down_in: Some((path, len)),
            down_inject_addr: rtt_entry_addr,
            dropped_addr: None,
        });
        let script = if cfg.flash {
            build_gdb_flash_interactive_script(&cfg.target, &cfg.halt_symbol, halt_addr, cfg.probe)?
        } else {
            build_gdb_interactive_script_with_rtt(
                &cfg.target,
                hdr.e_entry,
                &cfg.halt_symbol,
                halt_addr,
                &seg_refs,
                interactive_rtt,
            )?
        };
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
            console_output: String::new(),
            raw_stdout: String::new(),
            rtt_dropped: None,
            flash_verified_sections: 0,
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

    if cfg.stream_rtt && rtt_addr.is_some() {
        let syms = GdbElfSymbols {
            entry: hdr.e_entry,
            halt_addr,
            mb_addr,
            rtt_addr,
            rtt_entry_addr,
            rtt_dropped_addr,
        };
        return run_elf_gdb_mi(
            elf_path,
            arch,
            syms,
            ret_reg,
            &seg_refs,
            mb_addr.map(|_| zero_bin.as_path()),
            &gdb_bin,
            cfg,
            stream_to,
        );
    }

    let rtt_cb_out = temp_dir.path().join("rtt_cb.bin");
    let rtt_up_out = temp_dir.path().join("rtt_up.bin");
    let rtt_script_cfg = rtt_addr.map(|cb_addr| GdbRttScriptConfig {
        cb_addr,
        cb_out: cfg.capture_rtt.then_some(rtt_cb_out.as_path()),
        up_out: cfg.capture_rtt.then_some(rtt_up_out.as_path()),
        down_in: rtt_down_in.map(|(_, path, len)| (path, len)),
        down_inject_addr: rtt_entry_addr,
        dropped_addr: rtt_dropped_addr,
    });

    let script = if cfg.flash {
        build_gdb_flash_batch_script(&cfg.target, cfg.probe)?
    } else {
        build_gdb_batch_script_with_rtt(
            &cfg.target,
            hdr.e_entry,
            &cfg.halt_symbol,
            halt_addr,
            ret_reg,
            &seg_refs,
            mailbox_paths,
            rtt_script_cfg,
        )?
    };
    write_private_file(&script_path, script.as_bytes())
        .map_err(|e| format!("failed to write GDB script {}: {e}", script_path.display()))?;

    let mut cmd = Command::new(&gdb_bin);
    cmd.arg("-nx").arg("-batch").arg("-x").arg(&script_path);
    if cfg.flash {
        cmd.arg(elf_path);
    }
    let mut child = cmd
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

    let exit_status = wait_child_with_timeout(&mut child, Duration::from_millis(cfg.timeout_ms))
        .map_err(|e| format!("failed while waiting for GDB '{gdb_bin}': {e}"))?;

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

    let flash_verified_sections = if cfg.flash {
        verify_gdb_flash_output(&raw_stdout, &raw_stderr)
            .map_err(|e| format!("{e}\n(target: {}, elf: {})", cfg.target, elf_path.display()))?
    } else {
        0
    };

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

    let console_output = if rtt_addr.is_some() && cfg.capture_rtt {
        decode_rtt_dump(&rtt_cb_out, &rtt_up_out)
    } else {
        String::new()
    };
    let rtt_dropped = if rtt_dropped_addr.is_some() {
        parse_gdb_rtt_dropped(&raw_stdout)
    } else {
        None
    };
    if let Some(dropped) = rtt_dropped
        && dropped > 0
    {
        eprintln!(
            "[rustauto-runner] warning: _rustauto_rtt_dropped = {dropped} bytes were dropped while running {}",
            elf_path.display()
        );
    }

    Ok(GdbRunReport {
        arch,
        entry: hdr.e_entry,
        halt_addr,
        return_register: ret_reg,
        return_value,
        mailbox,
        console_output,
        raw_stdout,
        rtt_dropped,
        flash_verified_sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SegmentPayload};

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

    #[test]
    fn extract_load_segments_rejects_single_segment_above_limit() {
        let oversized = (MAX_LOAD_SEGMENT_BYTES as u32) + 1;
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec::raw(
            PT_LOAD,
            0,
            0x8000_0000,
            0,
            oversized,
        ));
        let elf = builder.build();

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
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::raw(
                PT_LOAD,
                0,
                0x1000_0000,
                0,
                half_plus_one,
            ))
            .add_phdr(ProgramHeaderSpec {
                p_flags: 6,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x2000_0000, 0, half_plus_one)
            });
        let elf = builder.build();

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
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec {
            payload: SegmentPayload::Bytes(vec![1, 2, 3, 4]),
            ..ProgramHeaderSpec::raw(PT_LOAD, 84, 0x8000_0000, 4, 0)
        });
        let elf = builder.build();

        let err = extract_load_segments(&elf).unwrap_err();
        assert!(
            err.contains("p_memsz < p_filesz"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn extract_load_segments_rejects_32bit_address_wraparound() {
        let mut paddr_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        paddr_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec {
                p_vaddr: 0x8000_0000,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x2000)
            });
        let paddr_wrap = paddr_builder.build();
        let err = extract_load_segments(&paddr_wrap).unwrap_err();
        assert!(
            err.contains("wraps 32-bit space"),
            "expected physical wraparound error: {err}"
        );

        let mut vaddr_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        vaddr_builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec {
                p_vaddr: 0xFFFF_F000,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x0000_0000, 0, 0x2000)
            });
        let vaddr_wrap = vaddr_builder.build();
        let err = extract_load_segments(&vaddr_wrap).unwrap_err();
        assert!(
            err.contains("wraps 32-bit space"),
            "expected virtual wraparound error: {err}"
        );

        // Segment ending exactly at 0xFFFF_FFFF does not wrap and is accepted.
        let mut exact_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        exact_builder
            .entry(0xFFFF_F000)
            .add_phdr(ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x1000));
        let exact_end = exact_builder.build();
        let segs = extract_load_segments(&exact_end).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0xFFFF_F000);
        assert_eq!(segs[0].1.len(), 0x1000);
    }

    #[test]
    fn extract_load_segments_accepts_valid_tricore_and_rh850_images() {
        let tricore_code = [0x00u8, 0x90, 0x00, 0x00];
        let mut tricore_builder =
            Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        tricore_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec {
                p_memsz: 16,
                p_align: 4,
                ..ProgramHeaderSpec::load_bytes(0x8000_0000, &tricore_code)
            })
            .add_phdr(ProgramHeaderSpec {
                p_flags: 6,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x7000_0000, 0, 0)
            });
        let tricore_elf = tricore_builder.build();
        let segs = extract_load_segments(&tricore_elf).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0x8000_0000);
        assert_eq!(segs[0].1.len(), 16);
        assert_eq!(&segs[0].1[..4], &tricore_code);
        assert!(segs[0].1[4..].iter().all(|&b| b == 0));

        let rh850_code = [0x7F, 0x00, 0x00, 0x00];
        let mut rh850_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        rh850_builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec {
                p_paddr: 0,
                p_memsz: 8,
                p_align: 4,
                ..ProgramHeaderSpec::load_bytes(0xFE00_0000, &rh850_code)
            });
        let rh850_elf = rh850_builder.build();
        let segs = extract_load_segments(&rh850_elf).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0xFE00_0000);
        assert_eq!(segs[0].1, vec![0x7F, 0x00, 0x00, 0x00, 0, 0, 0, 0]);
    }

    #[test]
    fn run_elf_gdb_rejects_oversized_segment_before_gdb_or_tempdir() {
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec::raw(
            PT_LOAD,
            0,
            0x8000_0000,
            0,
            0x0800_0000, // 128 MiB
        ));
        let elf = builder.build();
        let cfg = GdbConfig {
            target: "127.0.0.1:2331".to_string(),
            gdb_bin: Some("/nonexistent/gdb".to_string()),
            mode: GdbMode::Batch,
            probe: GdbProbe::OpenOcd,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 1000,
            capture_rtt: true,
            stream_rtt: false,
            stdin_data: Vec::new(),
            flash: false,
            rtt_entry_symbol: None,
            rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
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

    #[test]
    fn builds_batch_script_with_rtt_down_injection_and_up_dump() {
        let seg0 = Path::new("/tmp/seg_0.bin");
        let cb_out = Path::new("/tmp/rtt_cb.bin");
        let up_out = Path::new("/tmp/rtt_up.bin");
        let down_in = Path::new("/tmp/rtt_down.bin");

        let script = build_gdb_batch_script_with_rtt(
            "localhost:2331",
            0xFE00_0000,
            "_halt",
            Some(0xFE00_0100),
            "r10",
            &[(0xFE00_0000, seg0)],
            None,
            Some(GdbRttScriptConfig {
                cb_addr: 0xFDE0_0100,
                cb_out: Some(cb_out),
                up_out: Some(up_out),
                down_in: Some((down_in, 5)),
                down_inject_addr: Some(0xFE00_0040),
                dropped_addr: Some(0xFDE0_0150),
            }),
        )
        .unwrap();

        let tbreak_pos = script.find("tbreak *0xfe000040\ncontinue\n").unwrap();
        let num_up_pos = script.find("set $rtt_num_up = *(int *)0xfde00110").unwrap();
        let down0_pos = script
            .find("set $rtt_down0 = 0xfde00100 + 24 + ($rtt_num_up * 24)")
            .unwrap();
        let down_pos = script
            .find("restore /tmp/rtt_down.bin binary $rtt_down_buf 0 $rtt_down_n")
            .unwrap();
        let wr_pos = script
            .find("set *(unsigned int *)($rtt_down0 + 12) = $rtt_down_n")
            .unwrap();
        let final_cont_pos = script.rfind("\ncontinue\n").unwrap();
        let cb_dump_pos = script
            .find("dump binary memory /tmp/rtt_cb.bin 0xfde00100 0xfde00148")
            .unwrap();
        let up_dump_pos = script
            .find("dump binary memory /tmp/rtt_up.bin $rtt_up_buf ($rtt_up_buf + $rtt_up_sz)")
            .unwrap();
        let dropped_pos = script
            .find("printf \"RUSTAUTO_RTT_DROPPED=%u\\n\", *(unsigned int *)0xfde00150")
            .unwrap();

        assert!(
            tbreak_pos < num_up_pos,
            "temporary entry breakpoint + continue must precede stdin injection"
        );
        assert!(
            num_up_pos < down0_pos && down0_pos < down_pos && down_pos < wr_pos,
            "aDown[0] must be computed from MaxNumUpBuffers before restore and WrOff update"
        );
        assert!(
            wr_pos < final_cont_pos,
            "aDown[0].WrOff must be updated before resuming to halt_symbol"
        );
        assert!(cb_dump_pos > final_cont_pos, "CB must be dumped at halt");
        assert!(
            up_dump_pos > cb_dump_pos,
            "up buffer must be dumped after CB"
        );
        assert!(
            dropped_pos > up_dump_pos,
            "_rustauto_rtt_dropped must be printed after up buffer dump"
        );

        // Interactive script also defers stdin injection past tbreak *entry_addr.
        let interactive = build_gdb_interactive_script_with_rtt(
            "localhost:2331",
            0xFE00_0000,
            "_halt",
            Some(0xFE00_0100),
            &[(0xFE00_0000, seg0)],
            Some(GdbRttScriptConfig {
                cb_addr: 0xFDE0_0100,
                cb_out: None,
                up_out: None,
                down_in: Some((down_in, 5)),
                down_inject_addr: Some(0xFE00_0040),
                dropped_addr: None,
            }),
        )
        .unwrap();
        let int_tbreak = interactive.find("tbreak *0xfe000040\ncontinue\n").unwrap();
        let int_down0 = interactive
            .find("set $rtt_down0 = 0xfde00100 + 24 + ($rtt_num_up * 24)")
            .unwrap();
        assert!(int_tbreak < int_down0);
        assert_eq!(interactive.matches("\ncontinue\n").count(), 1);
    }

    #[test]
    fn resolves_rtt_entry_symbol_preference_and_override() {
        use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};

        let code = [0x00u8; 16];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let text_idx =
            builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
        builder
            .add_symbol(SymbolSpec::typed(
                "rust_main",
                0x8000_0004,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                "main",
                0x8000_0008,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                "custom_entry",
                0x8000_000C,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ));
        let elf = builder.build();

        assert_eq!(
            resolve_rtt_entry_symbol(&elf, None),
            Some(("rust_main".to_string(), 0x8000_0004))
        );
        assert_eq!(
            resolve_rtt_entry_symbol(&elf, Some("custom_entry")),
            Some(("custom_entry".to_string(), 0x8000_000C))
        );
        assert_eq!(resolve_rtt_entry_symbol(&elf, Some("missing_sym")), None);

        // ELF with only `main` falls back to `main`.
        let mut c_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        c_builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
        let c_text =
            c_builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
        c_builder.add_symbol(SymbolSpec::typed(
            "main",
            0xFE00_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            c_text,
        ));
        let c_elf = c_builder.build();
        assert_eq!(
            resolve_rtt_entry_symbol(&c_elf, None),
            Some(("main".to_string(), 0xFE00_0008))
        );
    }

    #[test]
    fn parses_mi_memory_bytes_and_values() {
        let mem_line = r#"^done,memory=[{begin="0xd0000100",offset="0x00000000",end="0xd0000104",contents="48656c6c"}]"#;
        assert_eq!(parse_mi_memory_bytes(mem_line), Some(b"Hell".to_vec()));
        assert_eq!(parse_mi_memory_bytes("^done,memory=[]"), None);

        assert_eq!(parse_mi_value_u32(r#"^done,value="42""#), Some(42));
        assert_eq!(parse_mi_value_u32(r#"^done,value="0x0000002a""#), Some(42));
        assert_eq!(parse_mi_value_u32("^done"), None);
    }

    #[cfg(unix)]
    #[test]
    fn mock_gdb_mi_streams_rtt_console_and_echoes_down_buffer() {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
        };
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-test").unwrap();
        let elf_path = temp_dir.path().join("echo_rh850.elf");
        let mock_gdb = temp_dir.path().join("mock-gdb-mi.py");

        let code = [0x00u8, 0x00, 0x00, 0x00, 0x80, 0x07];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
        let text_idx =
            builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
        builder
            .add_symbol(SymbolSpec::typed(
                "_halt",
                0xFE00_0004,
                2,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_SYMBOL,
                0xFDE0_0100,
                72,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ));
        let elf_bytes = builder.build();
        write_private_file(&elf_path, &elf_bytes).unwrap();

        let mock_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
UP_ADDR = 0xFDE00200
DOWN_ADDR = 0xFDE00600
UP_SZ = 1024
DOWN_SZ = 256

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, 0, 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, DOWN_ADDR, DOWN_SZ, 0, 0, 0)
up_ram = bytearray(UP_SZ)
down_ram = bytearray(DOWN_SZ)

def read_mem(addr, length):
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    if DOWN_ADDR <= addr and addr + length <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        return bytes(down_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data
    elif UP_ADDR <= addr and addr + len(data) <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        up_ram[off:off + len(data)] = data
    elif DOWN_ADDR <= addr and addr + len(data) <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        down_ram[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        # Simulate target firmware reading down buffer and echoing into up buffer.
        down_wr, down_rd = struct.unpack_from("<II", cb, 60)
        echoed = b"echo:" + bytes(down_ram[down_rd:down_wr])
        struct.pack_into("<I", cb, 64, down_wr)
        up_ram[0:len(echoed)] = echoed
        struct.pack_into("<I", cb, 36, len(echoed))
        sys.stdout.write("^running\n(gdb)\n*stopped,reason=\"breakpoint-hit\"\n(gdb)\n")
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000009"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
        write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_gdb, perms).unwrap();

        let cfg = GdbConfig {
            target: "localhost:2331".to_string(),
            gdb_bin: Some(mock_gdb.display().to_string()),
            mode: GdbMode::Batch,
            probe: GdbProbe::OpenOcd,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 5000,
            capture_rtt: true,
            stream_rtt: true,
            stdin_data: b"ping\n".to_vec(),
            flash: false,
            rtt_entry_symbol: None,
            rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
        };

        let mut streamed = Vec::new();
        let report = run_elf_gdb_with_stream(
            &elf_path,
            &elf_bytes,
            Architecture::Rh850,
            &cfg,
            Some(&mut streamed),
        )
        .expect("GDB-MI run failed");
        assert_eq!(report.return_value, Some(9));
        assert_eq!(report.console_output, "echo:ping\n");
        assert_eq!(streamed, b"echo:ping\n");
    }

    #[test]
    fn builds_flash_batch_and_interactive_scripts_for_all_probe_profiles() {
        // OpenOCD profile (default)
        let openocd_batch =
            build_gdb_flash_batch_script("localhost:2331", GdbProbe::OpenOcd).unwrap();
        let lines: Vec<&str> = openocd_batch.lines().collect();
        assert_eq!(lines[0], "set pagination off");
        assert_eq!(lines[1], "set confirm off");
        assert_eq!(lines[2], "target remote localhost:2331");
        assert_eq!(lines[3], "monitor reset halt");
        assert_eq!(lines[4], "load");
        assert_eq!(lines[5], "compare-sections");
        assert_eq!(lines[6], "monitor reset");
        assert_eq!(lines[7], "detach");
        assert_eq!(lines[8], "quit");
        assert!(!openocd_batch.contains("restore "));

        let openocd_interactive = build_gdb_flash_interactive_script(
            "127.0.0.1:2331",
            "rust_main",
            Some(0x8000_0100),
            GdbProbe::OpenOcd,
        )
        .unwrap();
        let ilines: Vec<&str> = openocd_interactive.lines().collect();
        assert_eq!(ilines[2], "target remote 127.0.0.1:2331");
        assert_eq!(ilines[3], "monitor reset halt");
        assert_eq!(ilines[4], "load");
        assert_eq!(ilines[5], "compare-sections");
        assert_eq!(ilines[6], "monitor reset halt");
        assert_eq!(ilines[7], "break *0x80000100");
        assert!(!openocd_interactive.contains("restore "));
        assert!(!openocd_interactive.contains("\nquit\n"));

        // SEGGER J-Link profile
        let jlink_batch = build_gdb_flash_batch_script("localhost:2331", GdbProbe::JLink).unwrap();
        let jlines: Vec<&str> = jlink_batch.lines().collect();
        assert_eq!(jlines[2], "target remote localhost:2331");
        assert_eq!(jlines[3], "monitor reset");
        assert_eq!(jlines[4], "load");
        assert_eq!(jlines[5], "compare-sections");
        assert_eq!(jlines[6], "monitor reset");
        assert_eq!(jlines[7], "detach");
        assert_eq!(jlines[8], "quit");
        assert!(!jlink_batch.contains("monitor reset halt"));

        let jlink_interactive =
            build_gdb_flash_interactive_script("localhost:2331", "_halt", None, GdbProbe::JLink)
                .unwrap();
        let jilines: Vec<&str> = jlink_interactive.lines().collect();
        assert_eq!(jilines[3], "monitor reset");
        assert_eq!(jilines[4], "load");
        assert_eq!(jilines[5], "compare-sections");
        assert_eq!(jilines[6], "monitor reset");
        assert_eq!(jilines[7], "break _halt");
        assert!(!jlink_interactive.contains("monitor reset halt"));

        // Generic GDB-RSP profile (no vendor-specific monitor reset commands)
        let generic_batch =
            build_gdb_flash_batch_script("localhost:3333", GdbProbe::Generic).unwrap();
        let glines: Vec<&str> = generic_batch.lines().collect();
        assert_eq!(glines[2], "target remote localhost:3333");
        assert_eq!(glines[3], "load");
        assert_eq!(glines[4], "compare-sections");
        assert_eq!(glines[5], "detach");
        assert_eq!(glines[6], "quit");
        assert!(!generic_batch.contains("monitor reset"));

        let generic_interactive = build_gdb_flash_interactive_script(
            "localhost:3333",
            "rust_main",
            Some(0x8000_0000),
            GdbProbe::Generic,
        )
        .unwrap();
        let gilines: Vec<&str> = generic_interactive.lines().collect();
        assert_eq!(gilines[2], "target remote localhost:3333");
        assert_eq!(gilines[3], "load");
        assert_eq!(gilines[4], "compare-sections");
        assert_eq!(gilines[5], "break *0x80000000");
        assert!(!generic_interactive.contains("monitor reset"));

        // Injection rejection
        assert!(build_gdb_flash_batch_script("|/bin/sh", GdbProbe::OpenOcd).is_err());
        assert!(
            build_gdb_flash_interactive_script(
                "localhost:2331",
                "_halt\nquit",
                None,
                GdbProbe::OpenOcd
            )
            .is_err()
        );

        // Probe parser
        assert_eq!(
            GdbProbe::parse("openocd", "--gdb-probe").unwrap(),
            GdbProbe::OpenOcd
        );
        assert_eq!(
            GdbProbe::parse("JLink", "--gdb-probe").unwrap(),
            GdbProbe::JLink
        );
        assert_eq!(
            GdbProbe::parse("generic", "--gdb-probe").unwrap(),
            GdbProbe::Generic
        );
        assert!(GdbProbe::parse("unknown-probe", "--gdb-probe").is_err());
    }

    #[test]
    fn verify_gdb_flash_output_detects_mismatches_load_errors_and_empty_sections() {
        // Clean output succeeds with exact section count
        let clean_stdout = "\
Loading section .text, size 0x1234 lma 0x80000000\n\
Loading section .rodata, size 0x200 lma 0x80001234\n\
Start address 0x80000000, load size 5172\n\
Transfer rate: 40 KB/sec, 2586 bytes/write.\n\
Section .text, range 0x80000000 -- 0x80001234: matched.\n\
Section .rodata, range 0x80001234 -- 0x80001434: matched.\n";
        assert_eq!(verify_gdb_flash_output(clean_stdout, "").unwrap(), 2);

        // MIS-MATCHED! fails and includes failing section line
        let mismatch_stdout = "\
Section .text, range 0x80000000 -- 0x80001234: matched.\n\
Section .rodata, range 0x80001234 -- 0x80001434: MIS-MATCHED!\n\
warning: One or more sections of the target image does not match\n";
        let err = verify_gdb_flash_output(mismatch_stdout, "").unwrap_err();
        assert!(err.contains("MIS-MATCHED!"), "{err}");
        assert!(err.contains(".rodata"), "{err}");

        // Partial load error on stdout fails even if another section matched
        let load_err_stdout = "\
Loading section .text, size 0x100 lma 0x80000000\n\
Error erasing flash with vFlashErase packet\n\
Load failed\n\
Section .text, range 0x80000000 -- 0x80000100: matched.\n";
        let err = verify_gdb_flash_output(load_err_stdout, "").unwrap_err();
        assert!(err.contains("Error erasing flash"), "{err}");
        assert!(err.contains("Load failed"), "{err}");

        // Error on stderr fails
        let err = verify_gdb_flash_output(
            "Section .text, range 0x80000000 -- 0x80000100: matched.\n",
            "Memory access error while loading section .rodata.\n",
        )
        .unwrap_err();
        assert!(err.contains("Memory access error"), "{err}");

        // Empty compare-sections output fails
        let empty_compare = "\
Loading section .text, size 0x100 lma 0x80000000\n\
Start address 0x80000000, load size 256\n";
        let err = verify_gdb_flash_output(empty_compare, "").unwrap_err();
        assert!(err.contains("0 matched sections"), "{err}");
        assert!(verify_gdb_flash_output("", "").is_err());

        // Benign ELF/section names containing "Error" must not trigger false positives
        let benign_error_names = "\
Reading symbols from ErrorTest.elf...\n\
Loading section .text.ErrorHandler, size 0x100 lma 0x80000000\n\
Start address 0x80000000, load size 256\n\
Transfer rate: 40 KB/sec, 256 bytes/write.\n\
warning: ErrorTest.elf debug info stripped\n\
Section .text.ErrorHandler, range 0x80000000 -- 0x80000100: matched.\n";
        assert_eq!(verify_gdb_flash_output(benign_error_names, "").unwrap(), 1);

        // Specific real failure patterns are still rejected
        for line in [
            "Error writing flash at 0x80000000",
            "Error flashing device",
            "Failed to erase sector 0",
            "Cannot access memory at address 0x80000000",
            "Error: target not halted",
        ] {
            let stdout =
                format!("{line}\nSection .text, range 0x80000000 -- 0x80000100: matched.\n");
            let err = verify_gdb_flash_output(&stdout, "").unwrap_err();
            assert!(err.contains(line), "expected '{line}' in '{err}'");
        }
    }

    #[cfg(unix)]
    #[test]
    fn mock_gdb_mi_defers_stdin_past_startup_and_handles_multiple_up_buffers() {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
        };
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-defer").unwrap();
        let elf_path = temp_dir.path().join("flash_startup_tricore.elf");
        let mock_gdb = temp_dir.path().join("mock-gdb-mi-defer.py");

        let code = [0x00u8; 16];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let text_idx =
            builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
        builder
            .add_symbol(SymbolSpec::typed(
                "rust_main",
                0x8000_0008,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                "_halt",
                0x8000_000C,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_SYMBOL,
                0x7000_0100,
                120,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_DROPPED_SYMBOL,
                0x7000_0080,
                4,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ));
        let elf_bytes = builder.build();
        write_private_file(&elf_path, &elf_bytes).unwrap();

        // Mock GDB-MI server with MaxNumUpBuffers = 3 (aDown[0] at cb + 24 + 3*24 = cb + 96).
        // Before startup runs (before hitting tbreak *0x80000008), RAM is zeroed (Flash .data
        // has not been copied yet). On first -exec-continue, startup copies _SEGGER_RTT from
        // Flash and zeroes g_rtt_down_buf (.bss), then stops at rust_main (0x80000008).
        let mock_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0x70000100
DROPPED_ADDR = 0x70000080
UP_ADDR = 0x70000200
DOWN_ADDR = 0x70000600
UP_SZ = 1024
DOWN_SZ = 256
NUM_UP = 3
DOWN0_OFF = 24 + NUM_UP * 24  # 96

# Initially RAM is zeroed (simulating Flash target before startup .data copy & .bss zeroing).
cb = bytearray(DOWN0_OFF + 24)
up_ram = bytearray(UP_SZ)
down_ram = bytearray(DOWN_SZ)
dropped = bytearray(4)
tbreak_set = False
started = False

def read_mem(addr, length):
    if addr == DROPPED_ADDR and length == 4:
        return bytes(dropped)
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    if DOWN_ADDR <= addr and addr + length <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        return bytes(down_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data
    elif UP_ADDR <= addr and addr + len(data) <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        up_ram[off:off + len(data)] = data
    elif DOWN_ADDR <= addr and addr + len(data) <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        down_ram[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd == "-break-insert -t *0x80000008":
        tbreak_set = True
        sys.stdout.write('^done,bkpt={number="2",disp="del",addr="0x80000008"}\n(gdb)\n')
    elif cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        if not started and tbreak_set:
            # Startup runs: zeroes .bss (down_ram) and initializes _SEGGER_RTT (.data) with 3 up buffers.
            started = True
            down_ram[:] = b"\x00" * DOWN_SZ
            cb[:] = b"\x00" * len(cb)
            cb[0:10] = b"SEGGER RTT"
            struct.pack_into("<ii", cb, 16, NUM_UP, 1)
            struct.pack_into("<IIIIII", cb, 24, 0x80001000, UP_ADDR, UP_SZ, 0, 0, 0)
            struct.pack_into("<IIIIII", cb, DOWN0_OFF, 0x80001000, DOWN_ADDR, DOWN_SZ, 0, 0, 0)
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",disp="del",frame={addr="0x80000008"}\n(gdb)\n')
        else:
            # rust_main reads aDown[0] and echoes into aUp[0].
            down_wr, down_rd = struct.unpack_from("<II", cb, DOWN0_OFF + 12)
            echoed = b"flash-ok:" + bytes(down_ram[down_rd:down_wr])
            struct.pack_into("<I", cb, DOWN0_OFF + 16, down_wr)
            up_ram[0:len(echoed)] = echoed
            struct.pack_into("<I", cb, 36, len(echoed))
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",disp="keep",frame={addr="0x8000000c"}\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000000"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
        write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_gdb, perms).unwrap();

        let cfg = GdbConfig {
            target: "localhost:2331".to_string(),
            gdb_bin: Some(mock_gdb.display().to_string()),
            mode: GdbMode::Batch,
            probe: GdbProbe::OpenOcd,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 5000,
            capture_rtt: true,
            stream_rtt: true,
            stdin_data: b"hello-flash\n".to_vec(),
            flash: false,
            rtt_entry_symbol: None,
            rtt_poll_interval_ms: 20,
        };

        let mut streamed = Vec::new();
        let report = run_elf_gdb_with_stream(
            &elf_path,
            &elf_bytes,
            Architecture::TriCore,
            &cfg,
            Some(&mut streamed),
        )
        .expect("deferred GDB-MI run failed");
        assert_eq!(report.console_output, "flash-ok:hello-flash\n");
        assert_eq!(streamed, b"flash-ok:hello-flash\n");
        assert_eq!(report.rtt_dropped, Some(0));
    }

    #[cfg(unix)]
    #[test]
    fn mock_gdb_mi_streams_over_4kib_with_zero_drops_and_drains_on_timeout() {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
        };
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-stream-4k").unwrap();
        let elf_path = temp_dir.path().join("stream_4k_rh850.elf");
        let mock_stream_gdb = temp_dir.path().join("mock-gdb-mi-4k.py");
        let mock_timeout_gdb = temp_dir.path().join("mock-gdb-mi-timeout.py");

        let code = [0x00u8; 16];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
        let text_idx =
            builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
        builder
            .add_symbol(SymbolSpec::typed(
                "rust_main",
                0xFE00_0004,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                "_halt",
                0xFE00_0008,
                4,
                (STB_GLOBAL << 4) | 2,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_SYMBOL,
                0xFDE0_0100,
                72,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ))
            .add_symbol(SymbolSpec::typed(
                SEGGER_RTT_DROPPED_SYMBOL,
                0xFDE0_0080,
                4,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ));
        let elf_bytes = builder.build();
        write_private_file(&elf_path, &elf_bytes).unwrap();

        // 1. Mock GDB-MI target emitting 8 chunks of 640 bytes (5120 bytes > 4 KiB)
        // through a 1024-byte SEGGER_RTT_MODE_NO_BLOCK_SKIP ring buffer.
        // Without periodic polling + RdOff advancement, bytes after 1023 would be dropped.
        let stream_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
DROPPED_ADDR = 0xFDE00080
UP_ADDR = 0xFDE00200
UP_SZ = 1024
CHUNKS = [f"chunk-{i:02d}:".encode() + (bytes([ord("A") + i]) * 630) + b"\n" for i in range(8)]

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, 0, 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, 0xFDE00600, 256, 0, 0, 0)
up_ram = bytearray(UP_SZ)
dropped = 0
chunk_idx = 0

def rtt_write_no_block_skip(payload):
    global dropped
    wr, rd = struct.unpack_from("<II", cb, 36)
    cap = UP_SZ - 1
    used = (wr - rd) if wr >= rd else (UP_SZ - rd + wr)
    free_space = cap - used
    n = min(len(payload), free_space)
    if len(payload) > n:
        dropped += len(payload) - n
    for b in payload[:n]:
        up_ram[wr] = b
        wr = (wr + 1) % UP_SZ
    struct.pack_into("<I", cb, 36, wr)

def read_mem(addr, length):
    if addr == DROPPED_ADDR and length == 4:
        return struct.pack("<I", dropped)
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        if chunk_idx < len(CHUNKS):
            rtt_write_no_block_skip(CHUNKS[chunk_idx])
            chunk_idx += 1
            # Keep running until host polls via -exec-interrupt
            sys.stdout.write("^running\n(gdb)\n")
        else:
            # All chunks written; hit _halt breakpoint
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",frame={addr="0xfe000008"}\n(gdb)\n')
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000000"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
        write_private_file(&mock_stream_gdb, stream_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_stream_gdb).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_stream_gdb, perms).unwrap();

        let cfg = GdbConfig {
            target: "localhost:2331".to_string(),
            gdb_bin: Some(mock_stream_gdb.display().to_string()),
            mode: GdbMode::Batch,
            probe: GdbProbe::OpenOcd,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 5000,
            capture_rtt: true,
            stream_rtt: true,
            stdin_data: Vec::new(),
            flash: false,
            rtt_entry_symbol: None,
            rtt_poll_interval_ms: 5,
        };

        let mut streamed = Vec::new();
        let report = run_elf_gdb_with_stream(
            &elf_path,
            &elf_bytes,
            Architecture::Rh850,
            &cfg,
            Some(&mut streamed),
        )
        .expect("4 KiB GDB-MI streaming failed");

        let mut expected = String::new();
        for i in 0..8usize {
            let ch = (b'A' + i as u8) as char;
            expected.push_str(&format!("chunk-{i:02}:"));
            for _ in 0..630 {
                expected.push(ch);
            }
            expected.push('\n');
        }
        assert!(expected.len() > 4096);
        assert_eq!(report.console_output.len(), expected.len());
        assert_eq!(report.console_output, expected);
        assert_eq!(streamed, expected.as_bytes());
        assert_eq!(report.rtt_dropped, Some(0));

        // 2. Timeout test: target buffers output and never hits _halt; timeout must interrupt
        // and drain buffered RTT output before returning Err.
        let timeout_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
UP_ADDR = 0xFDE00200
UP_SZ = 1024
MSG = b"partial-before-timeout\n"

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, len(MSG), 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, 0xFDE00600, 256, 0, 0, 0)
up_ram = bytearray(UP_SZ)
up_ram[0:len(MSG)] = MSG

def read_mem(addr, length):
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        # Never stops on its own.
        sys.stdout.write("^running\n(gdb)\n")
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
        write_private_file(&mock_timeout_gdb, timeout_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_timeout_gdb).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_timeout_gdb, perms).unwrap();

        let timeout_cfg = GdbConfig {
            target: "localhost:2331".to_string(),
            gdb_bin: Some(mock_timeout_gdb.display().to_string()),
            mode: GdbMode::Batch,
            probe: GdbProbe::OpenOcd,
            halt_symbol: "_halt".to_string(),
            timeout_ms: 300,
            capture_rtt: true,
            stream_rtt: true,
            stdin_data: Vec::new(),
            flash: false,
            rtt_entry_symbol: None,
            // Poll interval > timeout_ms so ONLY the timeout final drain can capture the bytes!
            rtt_poll_interval_ms: 1000,
        };

        let mut timeout_streamed = Vec::new();
        let err = run_elf_gdb_with_stream(
            &elf_path,
            &elf_bytes,
            Architecture::Rh850,
            &timeout_cfg,
            Some(&mut timeout_streamed),
        )
        .unwrap_err();
        assert!(err.contains("timed out"), "expected timeout error: {err}");
        assert!(
            err.contains("partial-before-timeout"),
            "timeout error should contain drained RTT output: {err}"
        );
        assert_eq!(timeout_streamed, b"partial-before-timeout\n");
    }

    #[test]
    fn rtt_batch_bounds_num_up_buffers() {
        let mut lines = Vec::new();
        append_rtt_down_inject_lines(&mut lines, 0xFDE0_0100, Path::new("/tmp/in.bin"), 4);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("$rtt_num_up <= 64") && l.contains("$rtt_num_up >= 1")),
            "expected upper bound on $rtt_num_up: {lines:?}"
        );
    }

    #[test]
    fn resolve_rtt_entry_symbol_supports_ccrh_underscore_prefixes() {
        use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};
        use rustauto_elf::{EM_V800, ET_EXEC, SHF_EXECINSTR};
        let code = [0x00u8; 8];
        for sym in ["_rust_main", "_main"] {
            let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
            b.entry(0xFE00_0000)
                .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
            let text_idx = b.add_text(0xFE00_0000, SHF_EXECINSTR | SHF_ALLOC, &code);
            b.add_symbol(SymbolSpec::typed(
                sym,
                0xFE00_0004,
                2,
                (STB_GLOBAL << 4) | 1,
                text_idx,
            ));
            let resolved = resolve_rtt_entry_symbol(&b.build(), None);
            assert_eq!(resolved, Some((sym.to_string(), 0xFE00_0004)));
        }
    }

    #[test]
    fn classify_mi_stopped_halts_on_fatal_signals_and_resumes_on_sigint() {
        for sig in ["SIGSEGV", "SIGBUS", "SIGILL", "SIGABRT", "SIGFPE"] {
            let line = format!("*stopped,reason=\"signal-received\",signal-name=\"{sig}\"");
            assert_eq!(classify_mi_stopped(&line), MiStopKind::HaltOrExit, "{sig}");
        }
        assert_eq!(
            classify_mi_stopped("*stopped,reason=\"signal-received\",signal-name=\"SIGINT\""),
            MiStopKind::Interrupted
        );
    }

    #[test]
    fn format_gdb_path_preserves_plain_and_quotes_spaces() {
        assert_eq!(
            format_gdb_path(Path::new("/tmp/seg_0.bin")),
            "/tmp/seg_0.bin"
        );
        assert_eq!(
            format_gdb_path(Path::new("/tmp/dir with spaces/seg 0.bin")),
            "\"/tmp/dir with spaces/seg 0.bin\""
        );
        assert_eq!(
            format_mi_console_cmd("restore \"/tmp/a b.bin\" binary 0x80000000"),
            "-interpreter-exec console \"restore \\\"/tmp/a b.bin\\\" binary 0x80000000\""
        );
    }
}
