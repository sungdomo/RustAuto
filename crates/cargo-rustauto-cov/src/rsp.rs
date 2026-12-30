use crate::cli::{
    CliConfig, MIN_PROFRAW_BYTES, QemuLengthStrategy, TC4D9XP_PROFILE, TargetProfile,
    ToolchainPaths, WINIDEA_MAILBOX_MAGIC, WINIDEA_MAILBOX_SIZE,
    format_unsupported_qemu_diagnostic, parse_gdb_tcp_target, validate_max_profraw_bytes,
};
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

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

pub(super) fn parse_llvm_nm_symbols(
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

/// Resolve multiple symbols from an in-memory ELF32 buffer first, spawning
/// `llvm-nm` at most once if any of the first `fallback_trigger_count` symbols
/// are missing from `.symtab`.
///
/// The first `required_count` symbols are mandatory; missing required symbols
/// (or an `llvm-nm` failure while any required symbol is still unresolved)
/// return `Err`. Symbols beyond `required_count` are optional and remain `None`
/// if unresolved or if `llvm-nm` fails.
pub(super) fn lookup_symbols_with_fallback_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    syms: &[&str],
    required_count: usize,
    fallback_trigger_count: usize,
    llvm_nm: &Path,
) -> Result<Vec<Option<u32>>, String> {
    let mut results = rustauto_elf::find_symbol_values_elf32(elf_bytes, syms)
        .unwrap_or_else(|_| vec![None; syms.len()]);

    let need_fallback = results
        .iter()
        .take(fallback_trigger_count.min(results.len()))
        .any(Option::is_none);

    if need_fallback {
        let first_missing_required = results
            .iter()
            .take(required_count.min(results.len()))
            .zip(syms.iter())
            .find_map(|(slot, &sym)| slot.is_none().then_some(sym));

        match Command::new(llvm_nm).arg(elf).output() {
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

pub fn lookup_symbol_with_fallback(elf: &Path, sym: &str, llvm_nm: &Path) -> Result<u32, String> {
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

pub(super) fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(super) const MAX_RSP_SKIP_BYTES: usize = 4096;
pub(super) const MAX_RSP_PACKET_BYTES: usize = 65_536;
pub(super) const RSP_READ_BUF_CAPACITY: usize = 16 * 1024;
pub(super) const RSP_MEM_CHUNK_MAX: usize = 4096;
pub(super) const RSP_MEM_CHUNK_MIN: usize = 256;
pub(super) const RSP_MEM_WRITE_CHUNK_MAX: usize = 1024;
pub(super) const RSP_MEM_WRITE_CHUNK_MIN: usize = 64;
pub(super) const MAX_GDB_LOAD_SEGMENT_BYTES: usize = 64 * 1024 * 1024;
pub(super) const MAX_GDB_TOTAL_LOAD_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn parse_hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex digit 0x{b:02x}")),
    }
}

pub(super) fn recv_rsp_packet(reader: &mut BufReader<TcpStream>) -> Result<String, String> {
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

pub(super) fn read_rsp_memory(
    reader: &mut BufReader<TcpStream>,
    buf_addr: u32,
    prof_len: usize,
) -> Result<Vec<u8>, String> {
    if prof_len > 0 {
        let last_off = u32::try_from(prof_len - 1).map_err(|_| {
            format!("GDB-RSP memory read length ({prof_len} bytes) overflows 32-bit address space")
        })?;
        if buf_addr.checked_add(last_off).is_none() {
            return Err(format!(
                "GDB-RSP memory read range wraps 32-bit space (addr=0x{buf_addr:08x}, len={prof_len})"
            ));
        }
    }
    let mut data = Vec::new();
    data.try_reserve_exact(prof_len)
        .map_err(|e| format!("failed to allocate {prof_len} bytes for GDB-RSP memory read: {e}"))?;
    let mut off = 0usize;
    let mut max_chunk = RSP_MEM_CHUNK_MAX;
    while off < prof_len {
        let chunk = (prof_len - off).min(max_chunk);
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
        let remaining = prof_len - off;
        let take = decoded.len().min(remaining);
        data.extend_from_slice(&decoded[..take]);
        off += take;
    }
    Ok(data)
}

/// Resolved source for reading the dumped `.profraw` byte length over GDB-RSP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QemuLenSource {
    /// Decode TriCore `$d2` from the GDB-RSP `g` register reply.
    TriCoreRegD2,
    /// Read a little-endian `u32` byte length from target RAM at `addr`.
    SymbolU32(u32),
    /// Read the 16-byte HIL mailbox `[magic, size, reserved, ok]` at `addr`.
    Mailbox(u32),
}

/// Build the QEMU binary and argument list for `profile` without hardcoding
/// `tricore_testboard` or TriCore CPU defaults for non-TriCore targets.
pub fn build_qemu_command_args(
    cfg: &CliConfig,
    profile: &TargetProfile,
    elf: &Path,
    gdb_port: u16,
) -> (String, Vec<String>) {
    let qemu_bin = cfg.effective_qemu_bin(profile).to_string();
    let machine = cfg.effective_qemu_machine(profile).to_string();
    let cpu = cfg.effective_qemu_cpu(profile).to_string();
    let args = vec![
        "-M".to_string(),
        machine,
        "-cpu".to_string(),
        cpu,
        "-nographic".to_string(),
        "-S".to_string(),
        "-gdb".to_string(),
        format!("tcp:127.0.0.1:{gdb_port}"),
        "-kernel".to_string(),
        elf.display().to_string(),
    ];
    (qemu_bin, args)
}

pub(super) fn write_rsp_memory(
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

pub(super) fn extract_elf32_load_segments(elf_bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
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

#[derive(Debug, Clone, Copy)]
pub(super) struct RspSessionOptions {
    allow_hw_breakpoint_fallback: bool,
    detach_on_exit: bool,
    max_profraw_bytes: usize,
}

pub(super) fn run_rsp_session_with_options(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
    entry_addr: Option<u32>,
    options: RspSessionOptions,
) -> Result<Vec<u8>, String> {
    let max_bytes = validate_max_profraw_bytes(options.max_profraw_bytes)?;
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

    let prof_len = match len_source {
        QemuLenSource::TriCoreRegD2 => {
            reader
                .get_mut()
                .write_all(&encode_rsp_packet("g"))
                .map_err(|e| format!("GDB-RSP read regs failed: {e}"))?;
            let regs_hex = recv_rsp_packet(reader)?;
            let len = decode_tricore_d2(&regs_hex)? as usize;
            if !(MIN_PROFRAW_BYTES..=max_bytes).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length in d2={len} (expected {MIN_PROFRAW_BYTES}..={max_bytes})"
                ));
            }
            len
        }
        QemuLenSource::SymbolU32(len_addr) => {
            let raw = read_rsp_memory(reader, len_addr, 4)?;
            let len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
            if !(MIN_PROFRAW_BYTES..=max_bytes).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length at 0x{len_addr:08x}={len} (expected {MIN_PROFRAW_BYTES}..={max_bytes})"
                ));
            }
            len
        }
        QemuLenSource::Mailbox(mbox_addr) => {
            let raw = read_rsp_memory(reader, mbox_addr, WINIDEA_MAILBOX_SIZE as usize)?;
            let magic = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let sz = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
            let ok = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
            if magic != WINIDEA_MAILBOX_MAGIC
                || ok != 1
                || !(MIN_PROFRAW_BYTES..=max_bytes).contains(&sz)
            {
                return Err(format!(
                    "QEMU mailbox error at 0x{mbox_addr:08x}: magic=0x{magic:08x} sz={sz} ok={ok} (expected {MIN_PROFRAW_BYTES}..={max_bytes})"
                ));
            }
            sz
        }
    };

    let data = read_rsp_memory(reader, buf_addr, prof_len)?;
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

pub(crate) fn run_qemu_rsp_session_with_max_bytes(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
    max_profraw_bytes: usize,
) -> Result<Vec<u8>, String> {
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
            max_profraw_bytes,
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

pub(super) const QEMU_CONNECT_ATTEMPTS: usize = 60;
pub(super) const QEMU_CONNECT_POLL_INTERVAL: Duration = Duration::from_millis(50);
pub(super) const MAX_QEMU_STDERR_BYTES: usize = 16 * 1024;

#[derive(Default)]
pub(super) struct CapturedStderr {
    bytes: Vec<u8>,
    truncated: bool,
}

pub(super) fn spawn_stderr_drain(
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

pub(super) fn format_qemu_command(qemu_bin: &str, qemu_args: &[String]) -> String {
    let mut parts = Vec::with_capacity(1 + qemu_args.len());
    parts.push(qemu_bin.to_string());
    parts.extend(qemu_args.iter().cloned());
    parts.join(" ")
}

pub(super) fn append_qemu_stderr(err: String, captured: &CapturedStderr) -> String {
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

pub(super) fn resolve_rsp_extraction_targets(
    elf: &Path,
    elf_bytes: &[u8],
    cfg: &CliConfig,
    profile: &TargetProfile,
    tc: &ToolchainPaths,
) -> Result<(u32, u32, QemuLenSource), String> {
    match profile.qemu_length_strategy {
        QemuLengthStrategy::TriCoreRegD2 => {
            let addrs = lookup_symbols_with_fallback_bytes(
                elf,
                elf_bytes,
                &[cfg.halt_symbol.as_str(), cfg.buf_symbol.as_str()],
                2,
                2,
                &tc.llvm_nm,
            )?;
            Ok((
                addrs[0].unwrap(),
                addrs[1].unwrap(),
                QemuLenSource::TriCoreRegD2,
            ))
        }
        QemuLengthStrategy::SymbolOrMailbox { len_symbol } => {
            // Only spawn llvm-nm if halt_symbol, buf_symbol, or len_symbol is missing.
            // If len_symbol is already present in .symtab, HIL_MAILBOX is not needed.
            let addrs = lookup_symbols_with_fallback_bytes(
                elf,
                elf_bytes,
                &[
                    cfg.halt_symbol.as_str(),
                    cfg.buf_symbol.as_str(),
                    len_symbol,
                    "HIL_MAILBOX",
                ],
                2,
                3,
                &tc.llvm_nm,
            )?;
            let len_src = if let Some(len_addr) = addrs[2] {
                QemuLenSource::SymbolU32(len_addr)
            } else {
                let mbox_addr = addrs[3].unwrap_or_else(|| cfg.effective_mailbox_addr(profile));
                QemuLenSource::Mailbox(mbox_addr)
            };
            Ok((addrs[0].unwrap(), addrs[1].unwrap(), len_src))
        }
    }
}

pub(super) fn connect_gdb_tcp(target: &str, timeout: Duration) -> Result<TcpStream, String> {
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
    let (halt_addr, buf_addr, len_source) =
        resolve_rsp_extraction_targets(elf, elf_bytes, cfg, profile, tc)?;

    let (segments, entry_addr) = if cfg.gdb_no_load {
        (Vec::new(), None)
    } else {
        let (ehdr, _phdrs) = rustauto_elf::parse_elf32(elf_bytes)?;
        (extract_elf32_load_segments(elf_bytes)?, Some(ehdr.e_entry))
    };

    let timeout = Duration::from_millis(u64::from(cfg.winidea.timeout_ms.max(1)));
    let stream = connect_gdb_tcp(target, timeout)?;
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
            .map_err(|e| format!("remote GDB server '{target}': {e}"))?;
    }

    let data = run_rsp_session_with_options(
        &mut reader,
        halt_addr,
        buf_addr,
        len_source,
        profile.qemu_breakpoint_kind,
        entry_addr,
        RspSessionOptions {
            allow_hw_breakpoint_fallback: true,
            detach_on_exit: true,
            max_profraw_bytes,
        },
    )
    .map_err(|e| format!("remote GDB server '{target}': {e}"))?;

    if let Some(parent) = out_profraw.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(out_profraw, &data)
        .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
    Ok(data.len())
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

    let (halt_addr, buf_addr, len_source) =
        resolve_rsp_extraction_targets(elf, elf_bytes, cfg, profile, tc)?;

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

        let (qemu_bin, qemu_args) = build_qemu_command_args(cfg, profile, elf, port);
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
        let connect_timeout_ms = poll_interval.as_millis() * connect_attempts as u128;

        let result = (|| -> Result<usize, String> {
            let mut stream = None;
            for _ in 0..connect_attempts {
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
                thread::sleep(poll_interval);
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

            let data = run_qemu_rsp_session_with_max_bytes(
                &mut reader,
                halt_addr,
                buf_addr,
                len_source,
                profile.qemu_breakpoint_kind,
                max_profraw_bytes,
            )
            .map_err(|e| format!("{e}\ncommand: {cmd_display}"))?;

            if let Some(parent) = out_profraw.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            fs::write(out_profraw, &data)
                .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
            Ok(data.len())
        })();

        if !exited_early {
            let _ = child.kill();
            let _ = child.wait();
        }
        let stderr_capture = stderr_thread
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        match result {
            Ok(n) => return Ok(n),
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

pub(super) fn in_ram_windows(addr: u32, size: u32, windows: &[(u32, u32)]) -> bool {
    let Some(end) = addr.checked_add(size) else {
        return false;
    };
    windows
        .iter()
        .any(|&(lo, hi)| addr >= lo && end <= hi && (size > 0 || addr < hi))
}

pub(super) fn format_ram_windows(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}..0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Format RAM windows for the embedded winIDEA Python bridge (`0xlo:0xhi,...`).
pub fn format_ram_windows_arg(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}:0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Format architecture-specific startup register writes for the embedded winIDEA
/// Python bridge (`REG=0xval,...`, or empty string when none are required).
pub fn format_startup_regs_arg(regs: &[(&str, u32)]) -> String {
    regs.iter()
        .map(|&(name, val)| format!("{name}=0x{val:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn check_profile_ram_range(
    addr: u32,
    size: u32,
    label: &str,
    profile: &TargetProfile,
) -> Result<(), String> {
    if !in_ram_windows(addr, size, profile.ram_windows) {
        return Err(format!(
            "refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed {} RAM windows: {})",
            profile.name,
            format_ram_windows(profile.ram_windows)
        ));
    }
    Ok(())
}

pub(super) fn validate_winidea_elf32_image_for_profile(
    bytes: &[u8],
    profile: &TargetProfile,
) -> Result<(), String> {
    let (hdr, phdrs) = rustauto_elf::parse_elf32(bytes)?;
    if hdr.e_machine != profile.expected_elf_machine {
        return Err(format!(
            "ELF e_machine mismatch for profile '{}': expected {} ({:?}), got {}",
            profile.name, profile.expected_elf_machine, profile.arch, hdr.e_machine
        ));
    }
    check_profile_ram_range(hdr.e_entry, 1, "ELF entry address", profile)?;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != rustauto_elf::PT_LOAD {
            continue;
        }
        if ph.p_filesz > ph.p_memsz {
            return Err(format!(
                "invalid PT_LOAD segment {idx}: p_filesz (0x{:x}) > p_memsz (0x{:x})",
                ph.p_filesz, ph.p_memsz
            ));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let file_end = ph
            .p_offset
            .checked_add(ph.p_filesz)
            .ok_or_else(|| format!("PT_LOAD segment {idx} file offset overflow"))?;
        if (file_end as usize) > bytes.len() {
            return Err(format!(
                "PT_LOAD segment {idx} exceeds ELF file size: p_offset=0x{:x} p_filesz=0x{:x} elf_len=0x{:x}",
                ph.p_offset,
                ph.p_filesz,
                bytes.len()
            ));
        }
        check_profile_ram_range(
            ph.p_paddr,
            ph.p_memsz,
            &format!("PT_LOAD segment {idx}"),
            profile,
        )?;
    }

    Ok(())
}

pub(super) fn validate_winidea_addresses_for_profile(
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    check_profile_ram_range(halt_addr, 1, "halt symbol address", profile)?;
    check_profile_ram_range(buf_addr, 1, "profile buffer address", profile)?;
    check_profile_ram_range(
        mailbox_addr,
        WINIDEA_MAILBOX_SIZE,
        "winIDEA mailbox range",
        profile,
    )?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against `profile`'s allowed RAM
/// windows and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32_for_profile(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    validate_winidea_elf32_image_for_profile(bytes, profile)?;
    validate_winidea_addresses_for_profile(halt_addr, buf_addr, mailbox_addr, profile)?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against allowed TC4D9XP RAM windows
/// and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
) -> Result<(), String> {
    validate_winidea_elf32_for_profile(bytes, halt_addr, buf_addr, mailbox_addr, &TC4D9XP_PROFILE)
}

pub(super) const WINIDEA_BRIDGE_PY: &str = r#"
import os, struct, subprocess, sys, time
from pathlib import Path
import isystem.connect as ic

BSS_CHUNK_SIZE = 4096
PROFRAW_READ_CHUNK_SIZE = 4096
MIN_PROFRAW_BYTES = 128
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
if not (MIN_PROFRAW_BYTES <= max_profraw_bytes <= MAX_PROFRAW_BYTES_CEILING):
    raise RuntimeError(
        f"Invalid max_profraw_bytes={max_profraw_bytes} (expected {MIN_PROFRAW_BYTES}..={MAX_PROFRAW_BYTES_CEILING})"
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

    mb = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1))[:16]
    magic, sz, _r, ok = struct.unpack("<IIII", mb)
    if magic != 0xC0DE0010 or ok != 1 or not (MIN_PROFRAW_BYTES <= sz <= max_profraw_bytes):
        raise RuntimeError(
            f"winIDEA mailbox error: magic=0x{magic:08x} sz={sz} ok={ok} (expected {MIN_PROFRAW_BYTES}..={max_profraw_bytes})"
        )
    check_ram(buf_addr, sz, "profile buffer read")
    raw = bytearray()
    off = 0
    while off < sz:
        n = min(sz - off, PROFRAW_READ_CHUNK_SIZE)
        chunk = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, buf_addr + off, n, 1))[:n]
        if len(chunk) != n:
            raise RuntimeError(
                f"winIDEA short profile read at 0x{buf_addr + off:08x}: expected {n} bytes, got {len(chunk)}"
            )
        raw.extend(chunk)
        off += n
    out_path.write_bytes(bytes(raw))
    if reboot_flash:
        exec_c.reset()
        exec_c.run()
finally:
    try:
        cmgr.disconnect()
    except Exception:
        pass
"#;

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

    validate_winidea_elf32_image_for_profile(elf_bytes, profile)?;

    let addrs = lookup_symbols_with_fallback_bytes(
        elf,
        elf_bytes,
        &[cfg.halt_symbol.as_str(), cfg.buf_symbol.as_str()],
        2,
        2,
        &tc.llvm_nm,
    )?;
    let halt_addr = addrs[0].unwrap();
    let buf_addr = addrs[1].unwrap();
    validate_winidea_addresses_for_profile(halt_addr, buf_addr, mailbox_addr, profile)?;

    let ram_windows_arg = format_ram_windows_arg(profile.ram_windows);
    let startup_regs_arg = format_startup_regs_arg(profile.winidea_startup_regs);

    let mut cmd = Command::new(python_bin);
    cmd.args([
        "-c",
        WINIDEA_BRIDGE_PY,
        elf.to_str().ok_or("invalid elf path")?,
        out_profraw.to_str().ok_or("invalid profraw path")?,
        &cfg.winidea.host,
        &cfg.winidea.port.to_string(),
        &format!("0x{halt_addr:08x}"),
        &format!("0x{buf_addr:08x}"),
        &format!("0x{mailbox_addr:08x}"),
        &cfg.winidea.timeout_ms.to_string(),
        if cfg.winidea.reboot_flash { "1" } else { "0" },
        &ram_windows_arg,
        &startup_regs_arg,
        &cfg.winidea.workspace,
        &cfg.winidea.winidea_bin,
        if cfg.winidea.launch { "1" } else { "0" },
        &max_profraw_bytes.to_string(),
    ]);
    for &(k, v) in extra_env {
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
    let meta = fs::metadata(out_profraw)
        .map_err(|e| format!("failed to stat {}: {e}", out_profraw.display()))?;
    Ok(meta.len() as usize)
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
