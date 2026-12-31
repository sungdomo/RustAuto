use crate::{SEGGER_RTT_DROPPED_SYMBOL, SEGGER_RTT_SYMBOL, wait_child_with_timeout};
use rustauto_elf::{
    PT_LOAD, find_symbol_value_elf32, find_symbol_values_elf32, parse_elf32, validate_for_arch,
};
use rustauto_targets::Architecture;
use rustauto_targets::self_test::is_executable_file;
use rustauto_targets::temp_fs::{PrivateTempDir, write_private_file};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

mod mi;
mod script;
#[cfg(test)]
mod tests;

use mi::{GdbElfSymbols, run_elf_gdb_mi};
pub use script::{
    build_gdb_attach_batch_script_with_rtt, build_gdb_attach_interactive_script,
    build_gdb_batch_script, build_gdb_batch_script_with_rtt, build_gdb_flash_batch_script,
    build_gdb_flash_interactive_script, build_gdb_interactive_script,
    build_gdb_interactive_script_with_rtt, build_gdb_timeout_diag_script, parse_gdb_return_value,
    parse_gdb_rtt_dropped, verify_gdb_flash_output,
};
use script::{decode_rtt_dump, validate_gdb_path};

pub(super) const MAX_RTT_UP_BUFFERS: usize = 64;
const GDB_TIMEOUT_DIAG_GRACE_MS: u64 = 2000;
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
    pub no_load: bool,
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

pub(super) fn trap_registers_for_arch(arch: Architecture) -> &'static [&'static str] {
    match arch {
        Architecture::TriCore => &["pc", "psw", "fcx", "pcxi"],
        Architecture::Rh850 => &["pc", "psw", "feic", "eiic", "fepc", "eipc"],
    }
}

fn capture_batch_timeout_diagnostics(
    gdb_bin: &str,
    elf_path: &Path,
    target: &str,
    arch: Architecture,
    temp_dir: &Path,
) -> Result<String, String> {
    let diag_script = build_gdb_timeout_diag_script(target, arch)?;
    let diag_script_path = temp_dir.join("timeout_diag.gdb");
    write_private_file(&diag_script_path, diag_script.as_bytes()).map_err(|e| {
        format!(
            "failed to write timeout diagnostic script {}: {e}",
            diag_script_path.display()
        )
    })?;

    let mut diag_child = Command::new(gdb_bin)
        .arg("-nx")
        .arg("-batch")
        .arg("-x")
        .arg(&diag_script_path)
        .arg(elf_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn diagnostic GDB '{gdb_bin}': {e}"))?;

    let stdout_handle = diag_child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = diag_child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let diag_status = wait_child_with_timeout(
        &mut diag_child,
        Duration::from_millis(GDB_TIMEOUT_DIAG_GRACE_MS),
    )
    .map_err(|e| format!("failed while waiting for diagnostic GDB '{gdb_bin}': {e}"))?;

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let diag_stdout = String::from_utf8_lossy(&stdout_bytes).into_owned();
    let diag_stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();

    let Some(status) = diag_status else {
        return Err(format!(
            "diagnostic GDB probe timed out after {GDB_TIMEOUT_DIAG_GRACE_MS}ms"
        ));
    };

    if !diag_stdout.trim().is_empty() {
        return Ok(diag_stdout.trim_end().to_string());
    }

    let stderr_trimmed = diag_stderr.trim();
    if !stderr_trimmed.is_empty() {
        return Err(format!(
            "diagnostic GDB probe exited with {status}: {stderr_trimmed}"
        ));
    }
    Err(format!(
        "diagnostic GDB probe exited with {status} with no register or backtrace output"
    ))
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
    validate_gdb_path(elf_path)?;
    if let Some(ref entry_sym) = cfg.rtt_entry_symbol {
        validate_halt_symbol(entry_sym)?;
    }
    validate_for_arch(elf_bytes, arch)?;
    let (hdr, _) = parse_elf32(elf_bytes)?;
    let segments = if cfg.flash || cfg.no_load {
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

    let rtt_entry_addr = if !cfg.no_load && rtt_addr.is_some() && !cfg.stdin_data.is_empty() {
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
    let rtt_down_in = if !cfg.no_load
        && let Some(addr) = rtt_addr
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
        } else if cfg.no_load {
            build_gdb_attach_interactive_script(&cfg.target, &cfg.halt_symbol, halt_addr)?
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
        if !cfg.no_load {
            write_private_file(&zero_bin, &[0u8; HIL_MAILBOX_SIZE]).map_err(|e| {
                format!(
                    "failed to write mailbox zero file {}: {e}",
                    zero_bin.display()
                )
            })?;
        }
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
        let mi_zero_bin = if cfg.no_load {
            None
        } else {
            mb_addr.map(|_| zero_bin.as_path())
        };
        return run_elf_gdb_mi(
            elf_path,
            arch,
            syms,
            ret_reg,
            &seg_refs,
            mi_zero_bin,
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
    } else if cfg.no_load {
        build_gdb_attach_batch_script_with_rtt(
            &cfg.target,
            &cfg.halt_symbol,
            halt_addr,
            ret_reg,
            mb_addr.map(|addr| (addr, out_bin.as_path())),
            rtt_script_cfg,
        )?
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
    cmd.arg("-nx")
        .arg("-batch")
        .arg("-x")
        .arg(&script_path)
        .arg(elf_path);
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
        let mut err_msg = format!(
            "GDB ({gdb_bin}) timed out after {}ms connecting to {} for {}",
            cfg.timeout_ms,
            cfg.target,
            elf_path.display()
        );
        match capture_batch_timeout_diagnostics(
            &gdb_bin,
            elf_path,
            &cfg.target,
            arch,
            temp_dir.path(),
        ) {
            Ok(diag) => {
                err_msg.push_str("\nTIMEOUT_DIAGNOSTICS:\n");
                err_msg.push_str(&diag);
            }
            Err(diag_err) => {
                err_msg.push_str(&format!(
                    "\n(timeout diagnostic register/backtrace capture failed: {diag_err})"
                ));
            }
        }
        return Err(err_msg);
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
