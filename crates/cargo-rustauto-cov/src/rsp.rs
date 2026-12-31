use crate::cli::{
    CliConfig, MIN_PROFRAW_BYTES, TargetProfile, ToolchainPaths,
    format_unsupported_qemu_diagnostic, validate_max_profraw_bytes,
};
use rustauto_capture::{
    GdbCaptureParams, QemuCaptureParams, WinIdeaCaptureParams, build_qemu_args, capture_gdb_bytes,
    capture_qemu_bytes, capture_winidea_to_file,
};
pub use rustauto_capture::{
    QEMU_CONNECT_ATTEMPTS, QEMU_CONNECT_POLL_INTERVAL, QemuLenSource, RSP_READ_BUF_CAPACITY,
    WINIDEA_BRIDGE_PY, decode_hex, decode_tricore_d2, encode_hex_lower, encode_rsp_packet,
    extract_elf32_load_segments, find_elf32_symbol, format_ram_windows_arg,
    format_startup_regs_arg, list_elf32_sections, parse_llvm_nm_symbols, read_rsp_memory,
    recv_rsp_packet, validate_winidea_elf32, validate_winidea_elf32_for_profile, write_rsp_memory,
};
#[cfg(test)]
use rustauto_capture::{RspSessionOptions, run_rsp_session_with_options};
use std::env;
use std::fs;
#[cfg(test)]
use std::io::BufReader;
#[cfg(test)]
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

#[cfg(test)]
pub(super) const MAX_RSP_SKIP_BYTES: usize = 4096;
#[cfg(test)]
pub(super) const MAX_RSP_PACKET_BYTES: usize = 65_536;

#[cfg(test)]
pub(super) fn lookup_symbols_with_fallback_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    syms: &[&str],
    required_count: usize,
    fallback_trigger_count: usize,
    llvm_nm: &Path,
) -> Result<Vec<Option<u32>>, String> {
    rustauto_capture::lookup_symbols_with_fallback_bytes(
        elf,
        elf_bytes,
        syms,
        required_count,
        fallback_trigger_count,
        Some(llvm_nm),
    )
}

pub fn lookup_symbol_with_fallback(elf: &Path, sym: &str, llvm_nm: &Path) -> Result<u32, String> {
    rustauto_capture::lookup_symbol_with_fallback(elf, sym, Some(llvm_nm))
}

/// Build the QEMU binary and argument list for `profile` without hardcoding
/// `tricore_testboard` or TriCore CPU defaults for non-TriCore targets.
pub fn build_qemu_command_args(
    cfg: &CliConfig,
    profile: &TargetProfile,
    elf: &Path,
    gdb_port: u16,
) -> (String, Vec<String>) {
    build_qemu_args(
        cfg.effective_qemu_bin(profile),
        cfg.effective_qemu_machine(profile),
        cfg.effective_qemu_cpu(profile),
        elf,
        gdb_port,
    )
}

#[cfg(test)]
pub(crate) fn run_qemu_rsp_session_with_max_bytes(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
    max_profraw_bytes: usize,
) -> Result<Vec<u8>, String> {
    let max_bytes = validate_max_profraw_bytes(max_profraw_bytes)?;
    run_rsp_session_with_options(
        reader,
        halt_addr,
        buf_addr,
        len_source,
        breakpoint_kind,
        None,
        RspSessionOptions {
            allow_hw_breakpoint_fallback: false,
            detach_on_exit: false,
            min_bytes: MIN_PROFRAW_BYTES,
            max_bytes,
            ram_windows: None,
        },
    )
}

#[cfg(test)]
pub(crate) fn run_qemu_rsp_session(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
) -> Result<Vec<u8>, String> {
    run_qemu_rsp_session_with_max_bytes(
        reader,
        halt_addr,
        buf_addr,
        len_source,
        breakpoint_kind,
        crate::cli::DEFAULT_MAX_PROFRAW_BYTES,
    )
}

fn write_profraw_output(out_profraw: &Path, data: &[u8]) -> Result<usize, String> {
    if let Some(parent) = out_profraw.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(out_profraw, data)
        .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
    Ok(data.len())
}

/// Execute the ELF on QEMU via native Rust GDB-RSP using the active [`TargetProfile`]
/// and dump `g_prof_buf` upon hitting `_halt`.
pub fn extract_profile_qemu(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    extract_profile_qemu_with_timeout(
        elf,
        out_profraw,
        cfg,
        tc,
        QEMU_CONNECT_ATTEMPTS,
        QEMU_CONNECT_POLL_INTERVAL,
    )
}

/// Like [`extract_profile_qemu`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_qemu_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    extract_profile_qemu_with_bytes_and_timeout(
        elf,
        elf_bytes,
        out_profraw,
        cfg,
        tc,
        QEMU_CONNECT_ATTEMPTS,
        QEMU_CONNECT_POLL_INTERVAL,
    )
}

pub(crate) fn extract_profile_qemu_with_timeout(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    connect_attempts: usize,
    poll_interval: Duration,
) -> Result<usize, String> {
    let profile = cfg.resolve_profile()?;
    if !profile.upstream_qemu_supported && !cfg.has_explicit_qemu_bin(profile) {
        return Err(format_unsupported_qemu_diagnostic(&cfg.target, profile));
    }
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_qemu_with_bytes_and_timeout(
        elf,
        &elf_bytes,
        out_profraw,
        cfg,
        tc,
        connect_attempts,
        poll_interval,
    )
}

pub(super) fn extract_profile_qemu_with_bytes_and_timeout(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    connect_attempts: usize,
    poll_interval: Duration,
) -> Result<usize, String> {
    let max_profraw_bytes = validate_max_profraw_bytes(cfg.max_profraw_bytes)?;
    let profile = cfg.resolve_profile()?;
    if !profile.upstream_qemu_supported && !cfg.has_explicit_qemu_bin(profile) {
        return Err(format_unsupported_qemu_diagnostic(&cfg.target, profile));
    }

    let data = capture_qemu_bytes(&QemuCaptureParams {
        elf,
        elf_bytes,
        profile,
        qemu_bin: cfg.effective_qemu_bin(profile),
        qemu_machine: cfg.effective_qemu_machine(profile),
        qemu_cpu: cfg.effective_qemu_cpu(profile),
        halt_symbol: &cfg.halt_symbol,
        buf_symbol: &cfg.buf_symbol,
        len_symbol: None,
        mailbox_addr: cfg.effective_mailbox_addr(profile),
        prefer_rapr_header: false,
        enforce_ram_windows: false,
        min_bytes: MIN_PROFRAW_BYTES,
        max_bytes: max_profraw_bytes,
        llvm_nm: Some(&tc.llvm_nm),
        connect_attempts,
        poll_interval,
    })?;
    write_profraw_output(out_profraw, &data)
}

/// Connect to a remote GDB-RSP TCP server (J-Link, OpenOCD, Renesas E2, TRACE32, etc.),
/// optionally load ELF `PT_LOAD` segments via `M` packets, run to `_halt` with `Z0`/`Z1`
/// breakpoint fallback, dump `g_prof_buf`, and detach cleanly with `D`.
pub fn extract_profile_gdb(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_gdb_with_bytes(elf, &elf_bytes, out_profraw, cfg, tc)
}

/// Like [`extract_profile_gdb`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_gdb_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let max_profraw_bytes = validate_max_profraw_bytes(cfg.max_profraw_bytes)?;
    let profile = cfg.resolve_profile()?;
    let target = cfg.gdb_target.as_deref().ok_or_else(|| {
        "--runner gdb requires --gdb-target <host:port> or RUSTAUTO_GDB_TARGET".to_string()
    })?;

    let data = capture_gdb_bytes(&GdbCaptureParams {
        elf,
        elf_bytes,
        profile,
        gdb_target: target,
        gdb_no_load: cfg.gdb_no_load,
        halt_symbol: &cfg.halt_symbol,
        buf_symbol: &cfg.buf_symbol,
        len_symbol: None,
        mailbox_addr: cfg.effective_mailbox_addr(profile),
        timeout_ms: cfg.winidea.timeout_ms,
        prefer_rapr_header: false,
        enforce_ram_windows: false,
        min_bytes: MIN_PROFRAW_BYTES,
        max_bytes: max_profraw_bytes,
        llvm_nm: Some(&tc.llvm_nm),
    })?;
    write_profraw_output(out_profraw, &data)
}

/// Extract `.profraw` from target silicon (or a mock `isystem.connect` bridge)
/// using the active [`TargetProfile`]'s RAM windows, mailbox address, and
/// architecture-specific startup register writes.
pub fn extract_profile_winidea_with_python(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    python_bin: &str,
    extra_env: &[(&str, &str)],
) -> Result<usize, String> {
    let _ = cfg.resolve_profile()?;
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_winidea_with_python_bytes(
        elf,
        &elf_bytes,
        out_profraw,
        cfg,
        tc,
        python_bin,
        extra_env,
    )
}

pub(super) fn extract_profile_winidea_with_python_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    python_bin: &str,
    extra_env: &[(&str, &str)],
) -> Result<usize, String> {
    let max_profraw_bytes = validate_max_profraw_bytes(cfg.max_profraw_bytes)?;
    let profile = cfg.resolve_profile()?;
    let mailbox_addr = cfg.effective_mailbox_addr(profile);

    capture_winidea_to_file(&WinIdeaCaptureParams {
        elf,
        elf_bytes,
        out_path: out_profraw,
        profile,
        winidea: &cfg.winidea,
        mailbox_addr,
        halt_symbol: &cfg.halt_symbol,
        buf_symbol: &cfg.buf_symbol,
        len_symbol: None,
        prefer_rapr_header: false,
        min_bytes: MIN_PROFRAW_BYTES,
        max_bytes: max_profraw_bytes,
        llvm_nm: Some(&tc.llvm_nm),
        python_bin,
        extra_env,
    })
}

/// Extract `.profraw` from live silicon via winIDEA `isystem.connect` using the
/// active [`TargetProfile`].
pub fn extract_profile_winidea(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
    extract_profile_winidea_with_python(elf, out_profraw, cfg, tc, &python, &[])
}

/// Like [`extract_profile_winidea`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_winidea_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
    extract_profile_winidea_with_python_bytes(elf, elf_bytes, out_profraw, cfg, tc, &python, &[])
}
