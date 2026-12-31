use crate::profile::{
    QemuLengthStrategy, TargetProfile, WINIDEA_MAILBOX_MAGIC, WINIDEA_MAILBOX_SIZE, WinIdeaConfig,
    check_ram_range, format_ram_windows_arg, format_startup_regs_arg, parse_gdb_tcp_target,
    validate_winidea_addresses_for_profile, validate_winidea_elf32_image_for_profile,
};
use crate::rapr::{RAPR_HEADER_SIZE, RAPR_MAGIC, parse_rapr_header_total_len};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub const DEFAULT_MAX_CAPTURE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_CAPTURE_BYTES_CEILING: usize = 64 * 1024 * 1024;
pub const QEMU_CONNECT_ATTEMPTS: usize = 60;
pub const QEMU_CONNECT_POLL_INTERVAL: Duration = Duration::from_millis(50);

const MAX_RSP_SKIP_BYTES: usize = 4096;
const MAX_RSP_PACKET_BYTES: usize = 65_536;
pub const RSP_READ_BUF_CAPACITY: usize = 16 * 1024;
const RSP_MEM_CHUNK_MAX: usize = 4096;
const RSP_MEM_CHUNK_MIN: usize = 256;
const RSP_MEM_WRITE_CHUNK_MAX: usize = 1024;
const RSP_MEM_WRITE_CHUNK_MIN: usize = 64;
const MAX_GDB_LOAD_SEGMENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_GDB_TOTAL_LOAD_BYTES: usize = 64 * 1024 * 1024;
const MAX_QEMU_STDERR_BYTES: usize = 16 * 1024;

/// Pure-Rust ELF32 symbol lookup over `.symtab` + `.strtab`.
pub fn find_elf32_symbol(bytes: &[u8], target_name: &str) -> Result<u32, String> {
    rustauto_elf::find_symbol_value_elf32(bytes, target_name)?
        .ok_or_else(|| format!("symbol '{target_name}' not found in ELF32 symtab"))
}

/// List all section names in an ELF32 binary.
pub fn list_elf32_sections(bytes: &[u8]) -> Result<Vec<String>, String> {
    let (hdr, _) = rustauto_elf::parse_elf32(bytes)?;
    let sections = rustauto_elf::parse_elf32_sections(bytes, &hdr)?;
    let shstrndx = hdr.e_shstrndx as usize;
    if shstrndx == 0 || shstrndx >= sections.len() {
        return Err("ELF has no valid section header string table".to_string());
    }
    let shstr_off = sections[shstrndx].sh_offset as usize;
    let shstr_size = sections[shstrndx].sh_size as usize;
    shstr_off
        .checked_add(shstr_size)
        .and_then(|end| bytes.get(shstr_off..end))
        .ok_or_else(|| "shstrtab out of bounds".to_string())?;

    Ok(sections.into_iter().map(|sh| sh.name).collect())
}

pub fn parse_llvm_nm_symbols(
    stdout: &str,
    syms: &[&str],
    results: &mut [Option<u32>],
) -> Result<(), String> {
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 {
            for (slot, &sym) in results.iter_mut().zip(syms.iter()) {
                if slot.is_none() && parts[2] == sym {
                    let addr = u32::from_str_radix(parts[0], 16)
                        .map_err(|e| format!("invalid address '{}' for {sym}: {e}", parts[0]))?;
                    *slot = Some(addr);
                }
            }
        }
    }
    Ok(())
}

/// Resolve multiple symbols from an in-memory ELF32 buffer first, optionally spawning
/// `llvm-nm` at most once if any of the first `fallback_trigger_count` symbols
/// are missing from `.symtab` and `llvm_nm` is provided.
///
/// The first `required_count` symbols are mandatory; missing required symbols
/// (or an `llvm-nm` failure while any required symbol is still unresolved)
/// return `Err`. Symbols beyond `required_count` are optional and remain `None`
/// if unresolved or if `llvm-nm` fails.
pub fn lookup_symbols_with_fallback_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    syms: &[&str],
    required_count: usize,
    fallback_trigger_count: usize,
    llvm_nm: Option<&Path>,
) -> Result<Vec<Option<u32>>, String> {
    let mut results = rustauto_elf::find_symbol_values_elf32(elf_bytes, syms)
        .unwrap_or_else(|_| vec![None; syms.len()]);

    let need_fallback = results
        .iter()
        .take(fallback_trigger_count.min(results.len()))
        .any(Option::is_none);

    if need_fallback && let Some(nm_path) = llvm_nm {
        let first_missing_required = results
            .iter()
            .take(required_count.min(results.len()))
            .zip(syms.iter())
            .find_map(|(slot, &sym)| slot.is_none().then_some(sym));

        match Command::new(nm_path).arg(elf).output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                parse_llvm_nm_symbols(&stdout, syms, &mut results)?;
            }
            Ok(_) => {
                if first_missing_required.is_some() {
                    return Err(format!("llvm-nm failed for {}", elf.display()));
                }
            }
            Err(e) => {
                if let Some(sym) = first_missing_required {
                    return Err(format!(
                        "symbol '{sym}' not in ELF32 symtab and llvm-nm failed: {e}"
                    ));
                }
            }
        }
    }

    for (slot, &sym) in results
        .iter()
        .take(required_count.min(results.len()))
        .zip(syms.iter())
    {
        if slot.is_none() {
            return Err(format!("symbol '{sym}' not found in {}", elf.display()));
        }
    }

    Ok(results)
}

pub fn lookup_symbol_with_fallback(
    elf: &Path,
    sym: &str,
    llvm_nm: Option<&Path>,
) -> Result<u32, String> {
    let bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    let addrs = lookup_symbols_with_fallback_bytes(elf, &bytes, &[sym], 1, 1, llvm_nm)?;
    addrs[0].ok_or_else(|| format!("symbol '{sym}' not found in {}", elf.display()))
}

/// Encode a GDB-RSP packet `$<payload>#<xx>`.
pub fn encode_rsp_packet(payload: &str) -> Vec<u8> {
    let checksum: u8 = payload
        .as_bytes()
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    format!("${payload}#{checksum:02x}").into_bytes()
}

/// Decode TriCore register `d2` (little-endian u32 at hex offset 16..24 of GDB `g` reply).
pub fn decode_tricore_d2(regs_hex: &str) -> Result<u32, String> {
    if regs_hex.len() < 24 {
        return Err(format!(
            "GDB register reply too short ({} chars, need >= 24)",
            regs_hex.len()
        ));
    }
    let hex_bytes = decode_hex(&regs_hex[16..24])?;
    Ok(u32::from_le_bytes([
        hex_bytes[0],
        hex_bytes[1],
        hex_bytes[2],
        hex_bytes[3],
    ]))
}

pub fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd-length hex string ({} bytes)", s.len()));
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let hex_val = |b: u8| -> Result<u8, String> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(format!("invalid hex digit '{}'", b as char)),
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_val(bytes[i])?;
        let lo = hex_val(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn parse_hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex digit 0x{b:02x}")),
    }
}

pub fn recv_rsp_packet(reader: &mut BufReader<TcpStream>) -> Result<String, String> {
    let mut skipped = 0usize;
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("QEMU GDB-RSP read error: {e}")),
        };
        if buf.is_empty() {
            return Err("QEMU GDB-RSP EOF while waiting for '$'".to_string());
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'$') {
            skipped += pos;
            if skipped > MAX_RSP_SKIP_BYTES {
                return Err(format!(
                    "QEMU GDB-RSP exceeded maximum {MAX_RSP_SKIP_BYTES} skipped bytes before '$'"
                ));
            }
            reader.consume(pos + 1);
            break;
        }
        let len = buf.len();
        skipped += len;
        reader.consume(len);
        if skipped > MAX_RSP_SKIP_BYTES {
            return Err(format!(
                "QEMU GDB-RSP exceeded maximum {MAX_RSP_SKIP_BYTES} skipped bytes before '$'"
            ));
        }
    }

    let mut payload = Vec::new();
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("QEMU GDB-RSP read error: {e}")),
        };
        if buf.is_empty() {
            return Err("QEMU GDB-RSP EOF inside packet".to_string());
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'#') {
            if payload.len() + pos > MAX_RSP_PACKET_BYTES {
                return Err(format!(
                    "QEMU GDB-RSP packet payload exceeded maximum size of {MAX_RSP_PACKET_BYTES} bytes"
                ));
            }
            payload.extend_from_slice(&buf[..pos]);
            reader.consume(pos + 1);
            break;
        }
        let len = buf.len();
        if payload.len() + len > MAX_RSP_PACKET_BYTES {
            return Err(format!(
                "QEMU GDB-RSP packet payload exceeded maximum size of {MAX_RSP_PACKET_BYTES} bytes"
            ));
        }
        payload.extend_from_slice(buf);
        reader.consume(len);
    }

    let mut csum = [0u8; 2];
    reader
        .read_exact(&mut csum)
        .map_err(|e| format!("QEMU GDB-RSP checksum read error: {e}"))?;
    let expected = match (parse_hex_nibble(csum[0]), parse_hex_nibble(csum[1])) {
        (Ok(hi), Ok(lo)) => (hi << 4) | lo,
        _ => {
            let _ = reader.get_mut().write_all(b"-");
            return Err(format!(
                "QEMU GDB-RSP invalid checksum hex bytes: {:02x} {:02x}",
                csum[0], csum[1]
            ));
        }
    };
    let actual: u8 = payload.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    if actual != expected {
        let _ = reader.get_mut().write_all(b"-");
        return Err(format!(
            "QEMU GDB-RSP checksum mismatch: expected #{expected:02x}, computed #{actual:02x}"
        ));
    }
    // Send '+' ACK
    let _ = reader.get_mut().write_all(b"+");
    Ok(String::from_utf8_lossy(&payload).into_owned())
}

pub fn read_rsp_memory(
    reader: &mut BufReader<TcpStream>,
    buf_addr: u32,
    len: usize,
) -> Result<Vec<u8>, String> {
    if len > 0 {
        let last_off = u32::try_from(len - 1).map_err(|_| {
            format!("GDB-RSP memory read length ({len} bytes) overflows 32-bit address space")
        })?;
        if buf_addr.checked_add(last_off).is_none() {
            return Err(format!(
                "GDB-RSP memory read range wraps 32-bit space (addr=0x{buf_addr:08x}, len={len})"
            ));
        }
    }
    let mut data = Vec::new();
    data.try_reserve_exact(len)
        .map_err(|e| format!("failed to allocate {len} bytes for GDB-RSP memory read: {e}"))?;
    let mut off = 0usize;
    let mut max_chunk = RSP_MEM_CHUNK_MAX;
    while off < len {
        let chunk = (len - off).min(max_chunk);
        let addr = buf_addr.wrapping_add(off as u32);
        reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!("m{addr:x},{chunk:x}")))
            .map_err(|e| format!("GDB-RSP memory read failed: {e}"))?;
        let resp = recv_rsp_packet(reader)?;
        if resp.starts_with('E') {
            if chunk > RSP_MEM_CHUNK_MIN {
                max_chunk = (chunk / 2).max(RSP_MEM_CHUNK_MIN);
                continue;
            }
            return Err(format!("GDB-RSP memory read error at 0x{addr:08x}: {resp}"));
        }
        let decoded = decode_hex(&resp)?;
        if decoded.is_empty() {
            return Err(format!(
                "GDB-RSP memory read returned empty response at 0x{addr:08x}"
            ));
        }
        let remaining = len - off;
        let take = decoded.len().min(remaining);
        data.extend_from_slice(&decoded[..take]);
        off += take;
    }
    Ok(data)
}

pub fn write_rsp_memory(
    reader: &mut BufReader<TcpStream>,
    base_addr: u32,
    data: &[u8],
) -> Result<(), String> {
    let mut off = 0usize;
    let mut max_chunk = RSP_MEM_WRITE_CHUNK_MAX;
    while off < data.len() {
        let chunk = (data.len() - off).min(max_chunk);
        let addr = base_addr.wrapping_add(off as u32);
        let hex = encode_hex_lower(&data[off..off + chunk]);
        reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!("M{addr:x},{chunk:x}:{hex}")))
            .map_err(|e| format!("GDB-RSP memory write failed at 0x{addr:08x}: {e}"))?;
        let resp = recv_rsp_packet(reader)?;
        if resp == "OK" {
            off += chunk;
            continue;
        }
        if resp.starts_with('E') && chunk > RSP_MEM_WRITE_CHUNK_MIN {
            max_chunk = (chunk / 2).max(RSP_MEM_WRITE_CHUNK_MIN);
            continue;
        }
        return Err(format!(
            "GDB-RSP memory write error at 0x{addr:08x} ({chunk} bytes): '{resp}'"
        ));
    }
    Ok(())
}

pub fn extract_elf32_load_segments(elf_bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let (_hdr, phdrs) = rustauto_elf::parse_elf32(elf_bytes)?;
    let mut validated: Vec<(u32, &[u8], usize)> = Vec::new();
    let mut total_memsz: usize = 0;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != rustauto_elf::PT_LOAD {
            continue;
        }
        if ph.p_memsz < ph.p_filesz {
            return Err(format!(
                "invalid PT_LOAD segment {idx}: p_filesz (0x{:x}) > p_memsz (0x{:x})",
                ph.p_filesz, ph.p_memsz
            ));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let memsz = ph.p_memsz as usize;
        if memsz > MAX_GDB_LOAD_SEGMENT_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} p_memsz ({memsz} bytes) exceeds per-segment limit ({MAX_GDB_LOAD_SEGMENT_BYTES} bytes)"
            ));
        }
        total_memsz = total_memsz.checked_add(memsz).ok_or_else(|| {
            format!(
                "PT_LOAD segment {idx} cumulative p_memsz overflow (limit {MAX_GDB_TOTAL_LOAD_BYTES} bytes)"
            )
        })?;
        if total_memsz > MAX_GDB_TOTAL_LOAD_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} cumulative p_memsz ({total_memsz} bytes) exceeds total limit ({MAX_GDB_TOTAL_LOAD_BYTES} bytes)"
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
            .ok_or_else(|| format!("PT_LOAD segment {idx} file offset overflow"))?;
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

/// Fallback length source when a `RAPR` v1 header is absent at the buffer address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackLenSource {
    /// Decode TriCore `$d2` from the GDB-RSP `g` register reply.
    TriCoreRegD2,
    /// Read a little-endian `u32` byte length from target RAM at `addr`.
    SymbolU32(u32),
    /// Read the 16-byte HIL mailbox `[magic, size, reserved, ok]` at `addr`.
    Mailbox(u32),
}

/// Resolved source for reading the dumped payload byte length over GDB-RSP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QemuLenSource {
    /// Decode TriCore `$d2` from the GDB-RSP `g` register reply.
    TriCoreRegD2,
    /// Read a little-endian `u32` byte length from target RAM at `addr`.
    SymbolU32(u32),
    /// Read the 16-byte HIL mailbox `[magic, size, reserved, ok]` at `addr`.
    Mailbox(u32),
    /// Read the 32-byte `RAPR` v1 header at `buf_addr` to compute `32 + record_count * record_size`,
    /// with optional fallback to an explicit length symbol, HIL mailbox, or TriCore `$d2`.
    RaprHeader { fallback: Option<FallbackLenSource> },
}

#[derive(Debug, Clone, Copy)]
pub struct RspSessionOptions {
    pub allow_hw_breakpoint_fallback: bool,
    pub detach_on_exit: bool,
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub ram_windows: Option<(&'static str, &'static [(u32, u32)])>,
}

pub fn validate_capture_bounds(
    min_bytes: usize,
    max_bytes: usize,
) -> Result<(usize, usize), String> {
    if min_bytes == 0 || min_bytes > MAX_CAPTURE_BYTES_CEILING {
        return Err(format!(
            "invalid minimum capture size '{min_bytes}': must be in 1..={MAX_CAPTURE_BYTES_CEILING} bytes"
        ));
    }
    if !(min_bytes..=MAX_CAPTURE_BYTES_CEILING).contains(&max_bytes) {
        return Err(format!(
            "invalid maximum capture size '{max_bytes}': must be in {min_bytes}..={MAX_CAPTURE_BYTES_CEILING} bytes"
        ));
    }
    Ok((min_bytes, max_bytes))
}

fn validate_ram_if_configured(
    addr: u32,
    len: usize,
    label: &str,
    ram_windows: Option<(&'static str, &'static [(u32, u32)])>,
) -> Result<(), String> {
    if let Some((profile_name, windows)) = ram_windows {
        let len_u32 = u32::try_from(len).map_err(|_| {
            format!("refusing oversized {label}: {len} bytes exceeds 32-bit address space")
        })?;
        check_ram_range(addr, len_u32, label, profile_name, windows)?;
    }
    Ok(())
}

fn resolve_fallback_len(
    reader: &mut BufReader<TcpStream>,
    source: FallbackLenSource,
    min_bytes: usize,
    max_bytes: usize,
    ram_windows: Option<(&'static str, &'static [(u32, u32)])>,
) -> Result<usize, String> {
    match source {
        FallbackLenSource::TriCoreRegD2 => {
            reader
                .get_mut()
                .write_all(&encode_rsp_packet("g"))
                .map_err(|e| format!("GDB-RSP read regs failed: {e}"))?;
            let regs_hex = recv_rsp_packet(reader)?;
            let len = decode_tricore_d2(&regs_hex)? as usize;
            if !(min_bytes..=max_bytes).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length in d2={len} (expected {min_bytes}..={max_bytes})"
                ));
            }
            Ok(len)
        }
        FallbackLenSource::SymbolU32(len_addr) => {
            validate_ram_if_configured(len_addr, 4, "length symbol read", ram_windows)?;
            let raw = read_rsp_memory(reader, len_addr, 4)?;
            let len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
            if !(min_bytes..=max_bytes).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length at 0x{len_addr:08x}={len} (expected {min_bytes}..={max_bytes})"
                ));
            }
            Ok(len)
        }
        FallbackLenSource::Mailbox(mbox_addr) => {
            validate_ram_if_configured(
                mbox_addr,
                WINIDEA_MAILBOX_SIZE as usize,
                "HIL mailbox read",
                ram_windows,
            )?;
            let raw = read_rsp_memory(reader, mbox_addr, WINIDEA_MAILBOX_SIZE as usize)?;
            let magic = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let sz = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
            let ok = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
            if magic != WINIDEA_MAILBOX_MAGIC || ok != 1 || !(min_bytes..=max_bytes).contains(&sz) {
                return Err(format!(
                    "QEMU mailbox error at 0x{mbox_addr:08x}: magic=0x{magic:08x} sz={sz} ok={ok} (expected {min_bytes}..={max_bytes})"
                ));
            }
            Ok(sz)
        }
    }
}

pub fn run_rsp_session_with_options(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
    entry_addr: Option<u32>,
    options: RspSessionOptions,
) -> Result<Vec<u8>, String> {
    let (min_bytes, max_bytes) = validate_capture_bounds(options.min_bytes, options.max_bytes)?;
    validate_ram_if_configured(buf_addr, 1, "capture buffer address", options.ram_windows)?;

    let mut bp_type = '0';
    reader
        .get_mut()
        .write_all(&encode_rsp_packet(&format!(
            "Z0,{halt_addr:x},{breakpoint_kind}"
        )))
        .map_err(|e| format!("GDB-RSP send breakpoint failed: {e}"))?;
    let z0_reply = recv_rsp_packet(reader)?;
    if z0_reply != "OK" {
        if options.allow_hw_breakpoint_fallback {
            reader
                .get_mut()
                .write_all(&encode_rsp_packet(&format!(
                    "Z1,{halt_addr:x},{breakpoint_kind}"
                )))
                .map_err(|e| format!("GDB-RSP send hardware breakpoint failed: {e}"))?;
            let z1_reply = recv_rsp_packet(reader)?;
            if z1_reply != "OK" {
                return Err(format!(
                    "GDB-RSP breakpoints Z0 ('{z0_reply}') and Z1 ('{z1_reply}') at 0x{halt_addr:08x} rejected"
                ));
            }
            bp_type = '1';
        } else {
            return Err(format!(
                "GDB-RSP breakpoint Z0 at 0x{halt_addr:08x} rejected: '{z0_reply}'"
            ));
        }
    }

    let continue_pkt = match entry_addr {
        Some(entry) => format!("c{entry:x}"),
        None => "c".to_string(),
    };
    reader
        .get_mut()
        .write_all(&encode_rsp_packet(&continue_pkt))
        .map_err(|e| format!("GDB-RSP continue failed: {e}"))?;
    let c_reply = recv_rsp_packet(reader)?;
    if c_reply.starts_with('W') || c_reply.starts_with('X') {
        return Err(format!(
            "target exited prematurely before halt breakpoint 0x{halt_addr:08x}: '{c_reply}'"
        ));
    }
    if !c_reply.starts_with('S') && !c_reply.starts_with('T') {
        return Err(format!(
            "GDB-RSP continue returned unexpected reply (expected stop 'S'/'T'): '{c_reply}'"
        ));
    }

    let data = match len_source {
        QemuLenSource::TriCoreRegD2 => {
            let len = resolve_fallback_len(
                reader,
                FallbackLenSource::TriCoreRegD2,
                min_bytes,
                max_bytes,
                options.ram_windows,
            )?;
            validate_ram_if_configured(buf_addr, len, "capture buffer read", options.ram_windows)?;
            read_rsp_memory(reader, buf_addr, len)?
        }
        QemuLenSource::SymbolU32(len_addr) => {
            let len = resolve_fallback_len(
                reader,
                FallbackLenSource::SymbolU32(len_addr),
                min_bytes,
                max_bytes,
                options.ram_windows,
            )?;
            validate_ram_if_configured(buf_addr, len, "capture buffer read", options.ram_windows)?;
            read_rsp_memory(reader, buf_addr, len)?
        }
        QemuLenSource::Mailbox(mbox_addr) => {
            let len = resolve_fallback_len(
                reader,
                FallbackLenSource::Mailbox(mbox_addr),
                min_bytes,
                max_bytes,
                options.ram_windows,
            )?;
            validate_ram_if_configured(buf_addr, len, "capture buffer read", options.ram_windows)?;
            read_rsp_memory(reader, buf_addr, len)?
        }
        QemuLenSource::RaprHeader { fallback } => {
            validate_ram_if_configured(
                buf_addr,
                RAPR_HEADER_SIZE,
                "RAPR header read",
                options.ram_windows,
            )?;
            let mut hdr = read_rsp_memory(reader, buf_addr, RAPR_HEADER_SIZE)?;
            let total_len = if hdr.len() == RAPR_HEADER_SIZE && hdr[0..4] == RAPR_MAGIC {
                let len = parse_rapr_header_total_len(&hdr)?;
                if !(min_bytes..=max_bytes).contains(&len) {
                    return Err(format!(
                        "RAPR header declared capture length {len} bytes outside allowed bounds ({min_bytes}..={max_bytes})"
                    ));
                }
                len
            } else if let Some(fb) = fallback {
                resolve_fallback_len(reader, fb, min_bytes, max_bytes, options.ram_windows)?
            } else {
                return Err(format!(
                    "invalid RAPR trace magic at 0x{buf_addr:08x} (expected 'RAPR') and no fallback length source"
                ));
            };

            validate_ram_if_configured(
                buf_addr,
                total_len,
                "RAPR trace buffer read",
                options.ram_windows,
            )?;

            if total_len <= hdr.len() {
                hdr.truncate(total_len);
                hdr
            } else {
                let remaining = total_len - hdr.len();
                let next_addr = buf_addr
                    .checked_add(hdr.len() as u32)
                    .ok_or_else(|| format!("RAPR buffer address overflow at 0x{buf_addr:08x}"))?;
                let rest = read_rsp_memory(reader, next_addr, remaining)?;
                hdr.extend_from_slice(&rest);
                hdr
            }
        }
    };

    if options.detach_on_exit {
        let _ = reader
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(200)));
        if reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!(
                "z{bp_type},{halt_addr:x},{breakpoint_kind}"
            )))
            .is_ok()
        {
            let _ = reader.get_mut().flush();
            let _ = recv_rsp_packet(reader);
        }
        let _ = reader.get_mut().write_all(&encode_rsp_packet("D"));
        let _ = reader.get_mut().flush();
        let _ = recv_rsp_packet(reader);
    } else {
        let _ = reader.get_mut().write_all(&encode_rsp_packet("k"));
        let _ = reader.get_mut().flush();
    }
    Ok(data)
}

#[derive(Default)]
struct CapturedStderr {
    bytes: Vec<u8>,
    truncated: bool,
}

fn spawn_stderr_drain(
    mut stderr: impl Read + Send + 'static,
) -> thread::JoinHandle<CapturedStderr> {
    thread::spawn(move || {
        let mut captured = CapturedStderr::default();
        let mut buf = [0u8; 1024];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let remaining = MAX_QEMU_STDERR_BYTES.saturating_sub(captured.bytes.len());
                    if remaining > 0 {
                        let take = remaining.min(n);
                        captured.bytes.extend_from_slice(&buf[..take]);
                        if n > take {
                            captured.truncated = true;
                        }
                    } else {
                        captured.truncated = true;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        captured
    })
}

fn format_qemu_command(qemu_bin: &str, qemu_args: &[String]) -> String {
    let mut parts = Vec::with_capacity(1 + qemu_args.len());
    parts.push(qemu_bin.to_string());
    parts.extend(qemu_args.iter().cloned());
    parts.join(" ")
}

fn append_qemu_stderr(err: String, captured: &CapturedStderr) -> String {
    let text = String::from_utf8_lossy(&captured.bytes);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return err;
    }
    if captured.truncated {
        format!("{err}\nQEMU stderr (truncated to {MAX_QEMU_STDERR_BYTES} bytes):\n{trimmed}")
    } else {
        format!("{err}\nQEMU stderr:\n{trimmed}")
    }
}

pub fn build_qemu_args(
    qemu_bin: &str,
    machine: &str,
    cpu: &str,
    elf: &Path,
    gdb_port: u16,
) -> (String, Vec<String>) {
    let args = vec![
        "-M".to_string(),
        machine.to_string(),
        "-cpu".to_string(),
        cpu.to_string(),
        "-nographic".to_string(),
        "-S".to_string(),
        "-gdb".to_string(),
        format!("tcp:127.0.0.1:{gdb_port}"),
        "-kernel".to_string(),
        elf.display().to_string(),
    ];
    (qemu_bin.to_string(), args)
}

pub fn connect_gdb_tcp(target: &str, timeout: Duration) -> Result<TcpStream, String> {
    let normalized = parse_gdb_tcp_target(target)?;
    let addrs: Vec<_> = normalized
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve remote GDB target '{target}': {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!(
            "remote GDB target '{target}' resolved to no socket addresses"
        ));
    }
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    let err = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "unknown connection error".to_string());
    Err(format!(
        "failed to connect to remote GDB server '{target}': {err}"
    ))
}

/// Resolved target symbols and length source for a GDB-RSP or QEMU capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedCaptureTargets {
    pub halt_addr: u32,
    pub buf_addr: u32,
    pub len_source: QemuLenSource,
    pub explicit_len_addr: Option<u32>,
}

/// Specification for resolving target symbols and length source from an ELF32 binary.
pub struct CaptureTargetSpec<'a> {
    pub elf: &'a Path,
    pub elf_bytes: &'a [u8],
    pub halt_symbol: &'a str,
    pub buf_symbol: &'a str,
    pub explicit_len_symbol: Option<&'a str>,
    pub mailbox_addr: u32,
    pub profile: &'static TargetProfile,
    pub prefer_rapr_header: bool,
    pub llvm_nm: Option<&'a Path>,
}

/// Resolve `halt_symbol`, `buf_symbol`, and the active length source from an ELF32 binary.
///
/// When `prefer_rapr_header` is true, selects [`QemuLenSource::RaprHeader`] with a fallback
/// chain preferring `explicit_len_symbol` (if present), then the profile's default length
/// strategy (`g_prof_len` / `HIL_MAILBOX` / TriCore `$d2`).
pub fn resolve_capture_targets(
    spec: &CaptureTargetSpec<'_>,
) -> Result<ResolvedCaptureTargets, String> {
    if let Some(len_sym) = spec.explicit_len_symbol {
        let addrs = lookup_symbols_with_fallback_bytes(
            spec.elf,
            spec.elf_bytes,
            &[spec.halt_symbol, spec.buf_symbol, len_sym],
            3,
            3,
            spec.llvm_nm,
        )?;
        let halt_addr = addrs[0].unwrap();
        let buf_addr = addrs[1].unwrap();
        let len_addr = addrs[2].unwrap();
        let len_source = if spec.prefer_rapr_header {
            QemuLenSource::RaprHeader {
                fallback: Some(FallbackLenSource::SymbolU32(len_addr)),
            }
        } else {
            QemuLenSource::SymbolU32(len_addr)
        };
        return Ok(ResolvedCaptureTargets {
            halt_addr,
            buf_addr,
            len_source,
            explicit_len_addr: Some(len_addr),
        });
    }

    let (halt_addr, buf_addr, fallback_src, explicit_len_addr) =
        match spec.profile.qemu_length_strategy {
            QemuLengthStrategy::TriCoreRegD2 => {
                if spec.prefer_rapr_header {
                    let addrs = lookup_symbols_with_fallback_bytes(
                        spec.elf,
                        spec.elf_bytes,
                        &[spec.halt_symbol, spec.buf_symbol, "HIL_MAILBOX"],
                        2,
                        2,
                        spec.llvm_nm,
                    )?;
                    let fb = if let Some(mbox) = addrs[2] {
                        FallbackLenSource::Mailbox(mbox)
                    } else {
                        FallbackLenSource::TriCoreRegD2
                    };
                    (addrs[0].unwrap(), addrs[1].unwrap(), fb, None)
                } else {
                    let addrs = lookup_symbols_with_fallback_bytes(
                        spec.elf,
                        spec.elf_bytes,
                        &[spec.halt_symbol, spec.buf_symbol],
                        2,
                        2,
                        spec.llvm_nm,
                    )?;
                    (
                        addrs[0].unwrap(),
                        addrs[1].unwrap(),
                        FallbackLenSource::TriCoreRegD2,
                        None,
                    )
                }
            }
            QemuLengthStrategy::SymbolOrMailbox { len_symbol } => {
                let addrs = lookup_symbols_with_fallback_bytes(
                    spec.elf,
                    spec.elf_bytes,
                    &[spec.halt_symbol, spec.buf_symbol, len_symbol, "HIL_MAILBOX"],
                    2,
                    3,
                    spec.llvm_nm,
                )?;
                let (fb, len_addr_opt) = if let Some(len_addr) = addrs[2] {
                    (FallbackLenSource::SymbolU32(len_addr), Some(len_addr))
                } else {
                    let mbox = addrs[3].unwrap_or(spec.mailbox_addr);
                    (FallbackLenSource::Mailbox(mbox), None)
                };
                (addrs[0].unwrap(), addrs[1].unwrap(), fb, len_addr_opt)
            }
        };

    let len_source = if spec.prefer_rapr_header {
        QemuLenSource::RaprHeader {
            fallback: Some(fallback_src),
        }
    } else {
        match fallback_src {
            FallbackLenSource::TriCoreRegD2 => QemuLenSource::TriCoreRegD2,
            FallbackLenSource::SymbolU32(a) => QemuLenSource::SymbolU32(a),
            FallbackLenSource::Mailbox(a) => QemuLenSource::Mailbox(a),
        }
    };

    Ok(ResolvedCaptureTargets {
        halt_addr,
        buf_addr,
        len_source,
        explicit_len_addr,
    })
}

/// Parameters for launching a local QEMU GDB-RSP capture.
pub struct QemuCaptureParams<'a> {
    pub elf: &'a Path,
    pub elf_bytes: &'a [u8],
    pub profile: &'static TargetProfile,
    pub qemu_bin: &'a str,
    pub qemu_machine: &'a str,
    pub qemu_cpu: &'a str,
    pub halt_symbol: &'a str,
    pub buf_symbol: &'a str,
    pub len_symbol: Option<&'a str>,
    pub mailbox_addr: u32,
    pub prefer_rapr_header: bool,
    pub enforce_ram_windows: bool,
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub llvm_nm: Option<&'a Path>,
    pub connect_attempts: usize,
    pub poll_interval: Duration,
}

/// Execute `elf` on QEMU via native Rust GDB-RSP and return the captured payload bytes.
pub fn capture_qemu_bytes(params: &QemuCaptureParams<'_>) -> Result<Vec<u8>, String> {
    let (min_bytes, max_bytes) = validate_capture_bounds(params.min_bytes, params.max_bytes)?;
    let targets = resolve_capture_targets(&CaptureTargetSpec {
        elf: params.elf,
        elf_bytes: params.elf_bytes,
        halt_symbol: params.halt_symbol,
        buf_symbol: params.buf_symbol,
        explicit_len_symbol: params.len_symbol,
        mailbox_addr: params.mailbox_addr,
        profile: params.profile,
        prefer_rapr_header: params.prefer_rapr_header,
        llvm_nm: params.llvm_nm,
    })?;

    let ram_windows = params
        .enforce_ram_windows
        .then_some((params.profile.name, params.profile.ram_windows));
    validate_ram_if_configured(targets.buf_addr, 1, "capture buffer address", ram_windows)?;

    const MAX_PORT_ATTEMPTS: usize = 3;
    let mut last_err = String::new();
    for attempt in 0..MAX_PORT_ATTEMPTS {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to allocate ephemeral port: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("failed to inspect local port: {e}"))?
            .port();
        drop(listener);

        let (qemu_bin, qemu_args) = build_qemu_args(
            params.qemu_bin,
            params.qemu_machine,
            params.qemu_cpu,
            params.elf,
            port,
        );
        let cmd_display = format_qemu_command(&qemu_bin, &qemu_args);
        let mut child = Command::new(&qemu_bin)
            .args(&qemu_args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    format!(
                        "failed to spawn QEMU binary '{qemu_bin}' (executable not found): {e}\n\
                         command: {cmd_display}\n\
                         hint: install '{qemu_bin}' on PATH or pass --qemu-bin <path> to specify a QEMU executable"
                    )
                } else {
                    format!(
                        "failed to spawn QEMU binary '{qemu_bin}': {e}\n\
                         command: {cmd_display}\n\
                         hint: verify '{qemu_bin}' is executable or pass --qemu-bin <path>"
                    )
                }
            })?;

        let stderr_thread = child.stderr.take().map(spawn_stderr_drain);
        let mut exited_early = false;
        let connect_timeout_ms = params.poll_interval.as_millis() * params.connect_attempts as u128;

        let result = (|| -> Result<Vec<u8>, String> {
            let mut stream = None;
            for _ in 0..params.connect_attempts {
                if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
                    stream = Some(s);
                    break;
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exited_early = true;
                        return Err(format!(
                            "QEMU exited before GDB-RSP server became ready ({status})\ncommand: {cmd_display}"
                        ));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        return Err(format!(
                            "failed to poll QEMU process status: {e}\ncommand: {cmd_display}"
                        ));
                    }
                }
                thread::sleep(params.poll_interval);
            }
            let stream = match stream {
                Some(s) => s,
                None => {
                    if let Ok(Some(status)) = child.try_wait() {
                        exited_early = true;
                        return Err(format!(
                            "QEMU exited before GDB-RSP server became ready ({status})\ncommand: {cmd_display}"
                        ));
                    }
                    return Err(format!(
                        "could not connect to QEMU GDB-RSP server on 127.0.0.1:{port} after {connect_timeout_ms}ms\ncommand: {cmd_display}"
                    ));
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .map_err(|e| {
                    format!("failed to set GDB-RSP timeout: {e}\ncommand: {cmd_display}")
                })?;
            stream.set_nodelay(true).map_err(|e| {
                format!(
                    "failed to enable TCP_NODELAY on GDB-RSP socket: {e}\ncommand: {cmd_display}"
                )
            })?;
            let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, stream);

            run_rsp_session_with_options(
                &mut reader,
                targets.halt_addr,
                targets.buf_addr,
                targets.len_source,
                params.profile.qemu_breakpoint_kind,
                None,
                RspSessionOptions {
                    allow_hw_breakpoint_fallback: false,
                    detach_on_exit: false,
                    min_bytes,
                    max_bytes,
                    ram_windows,
                },
            )
            .map_err(|e| format!("{e}\ncommand: {cmd_display}"))
        })();

        if !exited_early {
            let _ = child.kill();
            let _ = child.wait();
        }
        let stderr_capture = stderr_thread
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        match result {
            Ok(data) => return Ok(data),
            Err(err) => {
                let lower = String::from_utf8_lossy(&stderr_capture.bytes).to_ascii_lowercase();
                let port_in_use = exited_early
                    && (lower.contains("address already in use")
                        || lower.contains("failed to bind")
                        || lower.contains("bind failed"));
                last_err = append_qemu_stderr(err, &stderr_capture);
                if port_in_use && attempt + 1 < MAX_PORT_ATTEMPTS {
                    continue;
                }
                return Err(last_err);
            }
        }
    }
    Err(last_err)
}

/// Parameters for capturing from a remote GDB-RSP TCP server.
pub struct GdbCaptureParams<'a> {
    pub elf: &'a Path,
    pub elf_bytes: &'a [u8],
    pub profile: &'static TargetProfile,
    pub gdb_target: &'a str,
    pub gdb_no_load: bool,
    pub halt_symbol: &'a str,
    pub buf_symbol: &'a str,
    pub len_symbol: Option<&'a str>,
    pub mailbox_addr: u32,
    pub timeout_ms: u32,
    pub prefer_rapr_header: bool,
    pub enforce_ram_windows: bool,
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub llvm_nm: Option<&'a Path>,
}

/// Connect to a remote GDB-RSP TCP server, optionally load `PT_LOAD` segments,
/// run to `halt_symbol`, read the capture buffer, detach cleanly, and return the bytes.
pub fn capture_gdb_bytes(params: &GdbCaptureParams<'_>) -> Result<Vec<u8>, String> {
    let (min_bytes, max_bytes) = validate_capture_bounds(params.min_bytes, params.max_bytes)?;
    let targets = resolve_capture_targets(&CaptureTargetSpec {
        elf: params.elf,
        elf_bytes: params.elf_bytes,
        halt_symbol: params.halt_symbol,
        buf_symbol: params.buf_symbol,
        explicit_len_symbol: params.len_symbol,
        mailbox_addr: params.mailbox_addr,
        profile: params.profile,
        prefer_rapr_header: params.prefer_rapr_header,
        llvm_nm: params.llvm_nm,
    })?;

    let ram_windows = params
        .enforce_ram_windows
        .then_some((params.profile.name, params.profile.ram_windows));
    validate_ram_if_configured(targets.buf_addr, 1, "capture buffer address", ram_windows)?;

    let (segments, entry_addr) = if params.gdb_no_load {
        (Vec::new(), None)
    } else {
        let (ehdr, _phdrs) = rustauto_elf::parse_elf32(params.elf_bytes)?;
        (
            extract_elf32_load_segments(params.elf_bytes)?,
            Some(ehdr.e_entry),
        )
    };

    let timeout = Duration::from_millis(u64::from(params.timeout_ms.max(1)));
    let stream = connect_gdb_tcp(params.gdb_target, timeout)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("failed to set remote GDB-RSP read timeout: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("failed to set remote GDB-RSP write timeout: {e}"))?;
    stream
        .set_nodelay(true)
        .map_err(|e| format!("failed to enable TCP_NODELAY on remote GDB-RSP socket: {e}"))?;
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, stream);

    for (load_addr, seg_data) in &segments {
        write_rsp_memory(&mut reader, *load_addr, seg_data)
            .map_err(|e| format!("remote GDB server '{}': {e}", params.gdb_target))?;
    }

    run_rsp_session_with_options(
        &mut reader,
        targets.halt_addr,
        targets.buf_addr,
        targets.len_source,
        params.profile.qemu_breakpoint_kind,
        entry_addr,
        RspSessionOptions {
            allow_hw_breakpoint_fallback: true,
            detach_on_exit: true,
            min_bytes,
            max_bytes,
            ram_windows,
        },
    )
    .map_err(|e| format!("remote GDB server '{}': {e}", params.gdb_target))
}

pub const WINIDEA_BRIDGE_PY: &str = r#"
import os, struct, subprocess, sys, time
from pathlib import Path
import isystem.connect as ic

BSS_CHUNK_SIZE = 4096
PROFRAW_READ_CHUNK_SIZE = 4096
RAPR_HEADER_SIZE = 32
RAPR_SPAN_RECORD_SIZE = 40
MAX_PROFRAW_BYTES_CEILING = 67108864

def parse_ram_windows(spec):
    windows = []
    for item in spec.split(","):
        item = item.strip()
        if not item:
            continue
        lo_s, hi_s = item.split(":", 1)
        windows.append((int(lo_s, 0), int(hi_s, 0)))
    if not windows:
        raise RuntimeError("RAM windows specification must not be empty")
    return tuple(windows)

def parse_startup_regs(spec):
    regs = []
    for item in spec.split(","):
        item = item.strip()
        if not item:
            continue
        name, val_s = item.split("=", 1)
        regs.append((name.strip(), int(val_s, 0)))
    return regs

elf_path, out_path = Path(sys.argv[1]), Path(sys.argv[2])
host, port = sys.argv[3], int(sys.argv[4])
halt_addr, buf_addr = int(sys.argv[5], 16), int(sys.argv[6], 16)
mbox_addr, timeout_ms = int(sys.argv[7], 16), int(sys.argv[8])
reboot_flash = sys.argv[9] == "1"
RAM_WINDOWS = parse_ram_windows(sys.argv[10])
STARTUP_REGS = parse_startup_regs(sys.argv[11])
workspace = os.path.expanduser(sys.argv[12]) if len(sys.argv) > 12 else ""
winidea_bin = os.path.expanduser(sys.argv[13]) if len(sys.argv) > 13 else ""
launch_winidea = (sys.argv[14] == "1") if len(sys.argv) > 14 else False
max_profraw_bytes = int(sys.argv[15]) if len(sys.argv) > 15 else 16777216
capture_mode = sys.argv[16] if len(sys.argv) > 16 and sys.argv[16] else "profraw"
min_capture_bytes = int(sys.argv[17]) if len(sys.argv) > 17 and sys.argv[17] else (32 if capture_mode == "rapr" else 128)
len_addr = int(sys.argv[18], 16) if len(sys.argv) > 18 and sys.argv[18] else None
if not (min_capture_bytes <= max_profraw_bytes <= MAX_PROFRAW_BYTES_CEILING):
    raise RuntimeError(
        f"Invalid max_profraw_bytes={max_profraw_bytes} (expected {min_capture_bytes}..={MAX_PROFRAW_BYTES_CEILING})"
    )

def check_ram(addr, size, label):
    if addr < 0 or size < 0 or addr + size > 0x100000000:
        raise RuntimeError(f"Refusing out-of-bounds {label}: addr=0x{addr:08x} size=0x{size:x}")
    end = addr + size
    if not any(addr >= lo and end <= hi and (size > 0 or addr < hi) for lo, hi in RAM_WINDOWS):
        allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in RAM_WINDOWS)
        raise RuntimeError(f"Refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed: {allowed})")

data = elf_path.read_bytes()
if len(data) < 52 or data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1 or data[6] != 1:
    raise RuntimeError(f"Invalid ELF32 little-endian header in {elf_path}")
e_entry, e_phoff = struct.unpack_from("<II", data, 24)
e_phentsize, e_phnum = struct.unpack_from("<HH", data, 42)
if e_phnum > 0 and e_phentsize < 32:
    raise RuntimeError(f"Invalid ELF32 e_phentsize={e_phentsize}")

check_ram(e_entry, 1, "ELF entry address")
check_ram(halt_addr, 1, "halt symbol address")
check_ram(buf_addr, 1, "profile buffer address")
check_ram(mbox_addr, 16, "winIDEA mailbox range")
if len_addr is not None:
    check_ram(len_addr, 4, "length symbol address")

load_segments = []
for i in range(e_phnum):
    ph_off = e_phoff + i * e_phentsize
    if ph_off + 32 > len(data):
        raise RuntimeError(f"ELF32 program header {i} out of bounds")
    p_type, p_off, _vaddr, p_paddr, p_filesz, p_memsz = struct.unpack_from("<IIIIII", data, ph_off)
    if p_type != 1:
        continue
    if p_filesz > p_memsz:
        raise RuntimeError(f"Invalid PT_LOAD segment {i}: p_filesz=0x{p_filesz:x} > p_memsz=0x{p_memsz:x}")
    if p_memsz == 0:
        continue
    if p_off + p_filesz > len(data):
        raise RuntimeError(f"PT_LOAD segment {i} exceeds ELF file size")
    check_ram(p_paddr, p_memsz, f"PT_LOAD segment {i}")
    load_segments.append((p_paddr, p_off, p_filesz, p_memsz))

cmgr = ic.ConnectionMgr()
try:
    try:
        cmgr.connect(host, port)
    except Exception:
        if not launch_winidea or not winidea_bin:
            raise
        cmd = [winidea_bin]
        if workspace:
            cmd.append(workspace)
        subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline = time.monotonic() + max(timeout_ms, 1000) / 1000.0
        last_exc = None
        while time.monotonic() < deadline:
            time.sleep(0.25)
            try:
                cmgr.connect(host, port)
                last_exc = None
                break
            except Exception as exc:
                last_exc = exc
        if last_exc is not None:
            raise last_exc
    sess = ic.CSessionCtrl(cmgr)
    exec_c = ic.CExecutionController(cmgr)
    data_c = ic.CDataController(cmgr)
    sess.begin_attach()
    exec_c.reset()
    exec_c.waitUntilStopped(5000)

    for p_paddr, p_off, p_filesz, p_memsz in load_segments:
        if p_filesz > 0:
            payload = data[p_off:p_off + p_filesz]
            data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, p_paddr, len(payload), 1, ic.VectorBYTE(payload))
        if p_memsz > p_filesz:
            bss_addr = p_paddr + p_filesz
            remaining = p_memsz - p_filesz
            zero_chunk = bytes(min(remaining, BSS_CHUNK_SIZE))
            while remaining > 0:
                n = min(remaining, BSS_CHUNK_SIZE)
                chunk = zero_chunk if n == len(zero_chunk) else bytes(n)
                data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, bss_addr, n, 1, ic.VectorBYTE(chunk))
                bss_addr += n
                remaining -= n

    data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1, ic.VectorBYTE(bytes(16)))
    for reg_name, reg_val in STARTUP_REGS:
        data_c.writeRegister(ic.IConnectDebug.fMonitor, reg_name, ic.CValueType(32, reg_val))
    data_c.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, e_entry))
    try:
        exec_c.runUntilAddress(0, halt_addr)
        stopped = exec_c.waitUntilStopped(timeout_ms)
    except Exception:
        stopped = False
    if not stopped:
        exec_c.run()
        time.sleep(0.5)
        exec_c.stop()
        exec_c.waitUntilStopped(2000)

    raw = bytearray()
    off = 0
    if capture_mode == "rapr":
        check_ram(buf_addr, RAPR_HEADER_SIZE, "RAPR header read")
        hdr = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, buf_addr, RAPR_HEADER_SIZE, 1))[:RAPR_HEADER_SIZE]
        if len(hdr) != RAPR_HEADER_SIZE:
            raise RuntimeError(f"winIDEA short RAPR header read at 0x{buf_addr:08x}: expected {RAPR_HEADER_SIZE}, got {len(hdr)}")
        if hdr[:4] == b"RAPR":
            version, _flags, _arch, _cpu_hz, record_count, _dropped, record_size = struct.unpack_from("<HHIIIII", hdr, 4)
            if version != 1:
                raise RuntimeError(f"unsupported RAPR trace format version {version} (expected 1)")
            if record_size != RAPR_SPAN_RECORD_SIZE:
                raise RuntimeError(f"unsupported RAPR span record size {record_size} (expected {RAPR_SPAN_RECORD_SIZE})")
            sz = RAPR_HEADER_SIZE + record_count * record_size
            if not (min_capture_bytes <= sz <= max_profraw_bytes):
                raise RuntimeError(
                    f"RAPR header declared capture length {sz} bytes outside allowed bounds ({min_capture_bytes}..={max_profraw_bytes})"
                )
            raw.extend(hdr)
            off = RAPR_HEADER_SIZE
        elif len_addr is not None:
            lb = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, len_addr, 4, 1))[:4]
            if len(lb) != 4:
                raise RuntimeError(f"winIDEA short length read at 0x{len_addr:08x}")
            (sz,) = struct.unpack("<I", lb)
            if not (min_capture_bytes <= sz <= max_profraw_bytes):
                raise RuntimeError(
                    f"unexpected trace buffer length at 0x{len_addr:08x}={sz} (expected {min_capture_bytes}..={max_profraw_bytes})"
                )
        else:
            mb = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1))[:16]
            magic, sz, _r, ok = struct.unpack("<IIII", mb)
            if magic != 0xC0DE0010 or ok != 1 or not (min_capture_bytes <= sz <= max_profraw_bytes):
                raise RuntimeError(
                    f"winIDEA mailbox error: magic=0x{magic:08x} sz={sz} ok={ok} (expected {min_capture_bytes}..={max_profraw_bytes})"
                )
    else:
        mb = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1))[:16]
        magic, sz, _r, ok = struct.unpack("<IIII", mb)
        if magic != 0xC0DE0010 or ok != 1 or not (min_capture_bytes <= sz <= max_profraw_bytes):
            raise RuntimeError(
                f"winIDEA mailbox error: magic=0x{magic:08x} sz={sz} ok={ok} (expected {min_capture_bytes}..={max_profraw_bytes})"
            )

    check_ram(buf_addr, sz, "profile buffer read")
    while off < sz:
        n = min(sz - off, PROFRAW_READ_CHUNK_SIZE)
        chunk = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, buf_addr + off, n, 1))[:n]
        if len(chunk) != n:
            raise RuntimeError(
                f"winIDEA short profile read at 0x{buf_addr + off:08x}: expected {n} bytes, got {len(chunk)}"
            )
        raw.extend(chunk)
        off += n
    out_path.write_bytes(bytes(raw[:sz]))
    if reboot_flash:
        exec_c.reset()
        exec_c.run()
finally:
    try:
        cmgr.disconnect()
    except Exception:
        pass
"#;

/// Parameters for capturing via the winIDEA `isystem.connect` Python bridge.
pub struct WinIdeaCaptureParams<'a> {
    pub elf: &'a Path,
    pub elf_bytes: &'a [u8],
    pub out_path: &'a Path,
    pub profile: &'static TargetProfile,
    pub winidea: &'a WinIdeaConfig,
    pub mailbox_addr: u32,
    pub halt_symbol: &'a str,
    pub buf_symbol: &'a str,
    pub len_symbol: Option<&'a str>,
    pub prefer_rapr_header: bool,
    pub min_bytes: usize,
    pub max_bytes: usize,
    pub llvm_nm: Option<&'a Path>,
    pub python_bin: &'a str,
    pub extra_env: &'a [(&'a str, &'a str)],
}

/// Extract a target RAM buffer via winIDEA `isystem.connect` (or a mock Python bridge)
/// and write the captured bytes to `params.out_path`, returning the byte count written.
pub fn capture_winidea_to_file(params: &WinIdeaCaptureParams<'_>) -> Result<usize, String> {
    let (min_bytes, max_bytes) = validate_capture_bounds(params.min_bytes, params.max_bytes)?;
    validate_winidea_elf32_image_for_profile(params.elf_bytes, params.profile)?;

    let (halt_addr, buf_addr, len_addr) = if let Some(len_sym) = params.len_symbol {
        let addrs = lookup_symbols_with_fallback_bytes(
            params.elf,
            params.elf_bytes,
            &[params.halt_symbol, params.buf_symbol, len_sym],
            3,
            3,
            params.llvm_nm,
        )?;
        (addrs[0].unwrap(), addrs[1].unwrap(), addrs[2])
    } else {
        let addrs = lookup_symbols_with_fallback_bytes(
            params.elf,
            params.elf_bytes,
            &[params.halt_symbol, params.buf_symbol],
            2,
            2,
            params.llvm_nm,
        )?;
        (addrs[0].unwrap(), addrs[1].unwrap(), None)
    };
    validate_winidea_addresses_for_profile(
        halt_addr,
        buf_addr,
        params.mailbox_addr,
        params.profile,
    )?;
    if let Some(la) = len_addr {
        check_ram_range(
            la,
            4,
            "length symbol address",
            params.profile.name,
            params.profile.ram_windows,
        )?;
    }

    if let Some(parent) = params.out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let ram_windows_arg = format_ram_windows_arg(params.profile.ram_windows);
    let startup_regs_arg = format_startup_regs_arg(params.profile.winidea_startup_regs);
    let capture_mode = if params.prefer_rapr_header {
        "rapr"
    } else {
        "profraw"
    };
    let len_addr_arg = len_addr.map(|a| format!("0x{a:08x}")).unwrap_or_default();

    let mut cmd = Command::new(params.python_bin);
    let mut args = vec![
        "-c".to_string(),
        WINIDEA_BRIDGE_PY.to_string(),
        params.elf.to_str().ok_or("invalid elf path")?.to_string(),
        params
            .out_path
            .to_str()
            .ok_or("invalid output path")?
            .to_string(),
        params.winidea.host.clone(),
        params.winidea.port.to_string(),
        format!("0x{halt_addr:08x}"),
        format!("0x{buf_addr:08x}"),
        format!("0x{:08x}", params.mailbox_addr),
        params.winidea.timeout_ms.to_string(),
        if params.winidea.reboot_flash {
            "1".to_string()
        } else {
            "0".to_string()
        },
        ram_windows_arg,
        startup_regs_arg,
        params.winidea.workspace.clone(),
        params.winidea.winidea_bin.clone(),
        if params.winidea.launch {
            "1".to_string()
        } else {
            "0".to_string()
        },
        max_bytes.to_string(),
    ];
    if params.prefer_rapr_header || len_addr.is_some() {
        args.push(capture_mode.to_string());
        args.push(min_bytes.to_string());
        args.push(len_addr_arg);
    }
    cmd.args(&args);
    for &(k, v) in params.extra_env {
        cmd.env(k, v);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("failed to run winIDEA HIL python bridge: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "winIDEA extraction failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let meta = fs::metadata(params.out_path)
        .map_err(|e| format!("failed to stat {}: {e}", params.out_path.display()))?;
    Ok(meta.len() as usize)
}
