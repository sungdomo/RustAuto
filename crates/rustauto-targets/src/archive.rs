//! Pure-`std` in-process `.tar.gz` / `.tar` extraction and deterministic `.tar.gz` creation
//! (RFC 1952 Gzip + RFC 1951 DEFLATE inflate + POSIX ustar / GNU / PAX tar).
//!
//! Zero external crate dependencies and zero reliance on Unix `tar` or `gzip` binaries.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

// ============================================================================
// CRC-32 (IEEE 802.3, polynomial 0xedb88320)
// ============================================================================

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    crc = !crc;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xedb8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

// ============================================================================
// RFC 1951 DEFLATE Decompressor
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn ensure_bits(&mut self, n: u32) -> Result<(), String> {
        while self.bit_count < n {
            if self.byte_pos >= self.data.len() {
                return Err("unexpected end of DEFLATE stream".to_string());
            }
            self.bit_buf |= u64::from(self.data[self.byte_pos]) << self.bit_count;
            self.byte_pos += 1;
            self.bit_count += 8;
        }
        Ok(())
    }

    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.ensure_bits(n)?;
        let mask = (1u64 << n) - 1;
        let val = (self.bit_buf & mask) as u32;
        self.bit_buf >>= n;
        self.bit_count -= n;
        Ok(val)
    }

    fn align_to_byte(&mut self) {
        let discard = self.bit_count % 8;
        self.bit_buf >>= discard;
        self.bit_count -= discard;
    }

    fn read_aligned_u16_le(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }

    fn read_aligned_bytes(&mut self, len: usize, out: &mut Vec<u8>) -> Result<(), String> {
        for _ in 0..len {
            let b = self.read_bits(8)? as u8;
            out.push(b);
        }
        Ok(())
    }

    fn byte_position(&self) -> usize {
        self.byte_pos - (self.bit_count as usize / 8)
    }
}

struct HuffmanTree {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffmanTree {
    fn from_lengths(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err(format!("invalid Huffman code length {len}"));
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
            }
        }

        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total
                .checked_add(counts[bits])
                .ok_or_else(|| "Huffman symbol count overflow".to_string())?;
        }

        let mut symbols = vec![0u16; usize::from(total)];
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let idx = usize::from(offsets[usize::from(len)]);
                symbols[idx] = sym as u16;
                offsets[usize::from(len)] += 1;
            }
        }

        Ok(Self { counts, symbols })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= reader.read_bits(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let sym_idx = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(sym_idx)
                    .copied()
                    .ok_or_else(|| "Huffman symbol index out of range".to_string());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code in DEFLATE stream".to_string())
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_huffman_trees() -> Result<(HuffmanTree, HuffmanTree), String> {
    let mut lit_lengths = [0u8; 288];
    lit_lengths[0..=143].fill(8);
    lit_lengths[144..=255].fill(9);
    lit_lengths[256..=279].fill(7);
    lit_lengths[280..=287].fill(8);
    let dist_lengths = [5u8; 32];
    Ok((
        HuffmanTree::from_lengths(&lit_lengths)?,
        HuffmanTree::from_lengths(&dist_lengths)?,
    ))
}

fn dynamic_huffman_trees(reader: &mut BitReader<'_>) -> Result<(HuffmanTree, HuffmanTree), String> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err("invalid dynamic Huffman header counts".to_string());
    }

    let mut code_lengths = [0u8; 19];
    for &idx in &CODE_LENGTH_ORDER[..hclen] {
        code_lengths[idx] = reader.read_bits(3)? as u8;
    }
    let cl_tree = HuffmanTree::from_lengths(&code_lengths)?;

    let total = hlit + hdist;
    let mut lengths = Vec::with_capacity(total);
    while lengths.len() < total {
        let sym = cl_tree.decode(reader)?;
        match sym {
            0..=15 => lengths.push(sym as u8),
            16 => {
                let prev = *lengths
                    .last()
                    .ok_or_else(|| "DEFLATE repeat code 16 with no previous length".to_string())?;
                let repeat = reader.read_bits(2)? as usize + 3;
                for _ in 0..repeat {
                    lengths.push(prev);
                }
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                lengths.resize(lengths.len() + repeat, 0);
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                lengths.resize(lengths.len() + repeat, 0);
            }
            _ => return Err(format!("invalid code length symbol {sym}")),
        }
    }
    if lengths.len() != total {
        return Err("DEFLATE dynamic Huffman lengths exceeded table size".to_string());
    }

    let lit_tree = HuffmanTree::from_lengths(&lengths[..hlit])?;
    let dist_tree = HuffmanTree::from_lengths(&lengths[hlit..])?;
    Ok((lit_tree, dist_tree))
}

fn inflate_deflate(data: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut reader = BitReader::new(data);
    let mut out = Vec::new();

    loop {
        let bfinal = reader.read_bits(1)?;
        let btype = reader.read_bits(2)?;

        match btype {
            0 => {
                reader.align_to_byte();
                let len = reader.read_aligned_u16_le()?;
                let nlen = reader.read_aligned_u16_le()?;
                if len != !nlen {
                    return Err("corrupted DEFLATE stored block length check".to_string());
                }
                reader.read_aligned_bytes(usize::from(len), &mut out)?;
            }
            1 | 2 => {
                let (lit_tree, dist_tree) = if btype == 1 {
                    fixed_huffman_trees()?
                } else {
                    dynamic_huffman_trees(&mut reader)?
                };
                loop {
                    let sym = lit_tree.decode(&mut reader)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let len_idx = usize::from(sym - 257);
                        if len_idx >= LENGTH_BASE.len() {
                            return Err(format!("invalid DEFLATE length symbol {sym}"));
                        }
                        let length = usize::from(LENGTH_BASE[len_idx])
                            + reader.read_bits(LENGTH_EXTRA[len_idx])? as usize;

                        let dist_sym = dist_tree.decode(&mut reader)? as usize;
                        if dist_sym >= DIST_BASE.len() {
                            return Err(format!("invalid DEFLATE distance symbol {dist_sym}"));
                        }
                        let dist = usize::from(DIST_BASE[dist_sym])
                            + reader.read_bits(DIST_EXTRA[dist_sym])? as usize;

                        if dist == 0 || dist > out.len() {
                            return Err(format!(
                                "invalid DEFLATE back-reference distance {dist} (output len {})",
                                out.len()
                            ));
                        }
                        let start = out.len() - dist;
                        for i in 0..length {
                            let b = out[start + (i % dist)];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err(format!("invalid DEFLATE block type {btype}")),
        }

        if bfinal != 0 {
            break;
        }
    }

    reader.align_to_byte();
    Ok((out, reader.byte_position()))
}

// ============================================================================
// RFC 1952 Gzip Decoder & Deterministic Encoder
// ============================================================================

/// Decompress a `.gz` byte slice (supports concatenated gzip members).
pub fn gunzip(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut pos = 0usize;
    let mut all_out = Vec::new();

    if input.len() < 18 {
        return Err("gzip stream too short".to_string());
    }

    while pos < input.len() {
        if input.len() - pos < 18 {
            return Err("truncated gzip member header".to_string());
        }
        if input[pos] != 0x1f || input[pos + 1] != 0x8b {
            return Err("invalid gzip magic bytes".to_string());
        }
        if input[pos + 2] != 8 {
            return Err(format!(
                "unsupported gzip compression method {}",
                input[pos + 2]
            ));
        }
        let flg = input[pos + 3];
        if (flg & 0xe0) != 0 {
            return Err("reserved gzip header flags set".to_string());
        }
        pos += 10;

        // FEXTRA
        if (flg & 0x04) != 0 {
            if pos + 2 > input.len() {
                return Err("truncated gzip FEXTRA length".to_string());
            }
            let xlen = u16::from_le_bytes([input[pos], input[pos + 1]]) as usize;
            pos += 2;
            if pos + xlen > input.len() {
                return Err("truncated gzip FEXTRA payload".to_string());
            }
            pos += xlen;
        }
        // FNAME
        if (flg & 0x08) != 0 {
            while pos < input.len() && input[pos] != 0 {
                pos += 1;
            }
            if pos >= input.len() {
                return Err("unterminated gzip FNAME".to_string());
            }
            pos += 1;
        }
        // FCOMMENT
        if (flg & 0x10) != 0 {
            while pos < input.len() && input[pos] != 0 {
                pos += 1;
            }
            if pos >= input.len() {
                return Err("unterminated gzip FCOMMENT".to_string());
            }
            pos += 1;
        }
        // FHCRC
        if (flg & 0x02) != 0 {
            if pos + 2 > input.len() {
                return Err("truncated gzip FHCRC".to_string());
            }
            pos += 2;
        }

        let (member_out, consumed) = inflate_deflate(&input[pos..])?;
        pos += consumed;
        if pos + 8 > input.len() {
            return Err("truncated gzip trailer".to_string());
        }
        let expected_crc =
            u32::from_le_bytes([input[pos], input[pos + 1], input[pos + 2], input[pos + 3]]);
        let expected_isize = u32::from_le_bytes([
            input[pos + 4],
            input[pos + 5],
            input[pos + 6],
            input[pos + 7],
        ]);
        pos += 8;

        let actual_crc = crc32_update(0, &member_out);
        if actual_crc != expected_crc {
            return Err(format!(
                "gzip CRC-32 mismatch (expected 0x{expected_crc:08x}, got 0x{actual_crc:08x})"
            ));
        }
        let actual_isize = (member_out.len() as u64 & 0xffff_ffff) as u32;
        if actual_isize != expected_isize {
            return Err(format!(
                "gzip ISIZE mismatch (expected {expected_isize}, got {actual_isize})"
            ));
        }
        all_out.extend_from_slice(&member_out);
    }

    Ok(all_out)
}

/// Deterministically wrap `data` in an RFC 1952 gzip container using RFC 1951 stored blocks
/// with zeroed mtime and OS=3 (Unix) for bit-for-bit reproducibility across platforms.
pub fn gzip_deterministic(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 32 + (data.len() / 65535 + 1) * 5);
    // Gzip header: ID1, ID2, CM=8, FLG=0, MTIME=0, XFL=0, OS=3
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03]);

    if data.is_empty() {
        // Single final empty stored block.
        out.push(0x01);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(!0u16).to_le_bytes());
    } else {
        let chunks: Vec<&[u8]> = data.chunks(65535).collect();
        for (idx, chunk) in chunks.iter().enumerate() {
            let is_final = idx + 1 == chunks.len();
            out.push(u8::from(is_final));
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }

    let crc = crc32_update(0, data);
    let isize_val = (data.len() as u64 & 0xffff_ffff) as u32;
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&isize_val.to_le_bytes());
    out
}

// ============================================================================
// POSIX ustar / GNU / PAX Tar Extractor
// ============================================================================

fn parse_tar_octal(field: &[u8]) -> Result<u64, String> {
    // Handle GNU base-256 binary encoding (MSB bit set).
    if let Some(&first) = field.first()
        && (first & 0x80) != 0
    {
        let mut val = u64::from(first & 0x7f);
        for &b in &field[1..] {
            val = val
                .checked_shl(8)
                .ok_or_else(|| "tar binary size overflow".to_string())?
                | u64::from(b);
        }
        return Ok(val);
    }

    let s = std::str::from_utf8(field)
        .map_err(|_| "non-UTF-8 numeric field in tar header".to_string())?
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|e| format!("invalid octal field '{s}' in tar header: {e}"))
}

fn parse_tar_string(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn verify_tar_header_checksum(header: &[u8; 512]) -> Result<(), String> {
    let expected = parse_tar_octal(&header[148..156])?;
    let mut unsigned_sum = 0u64;
    let mut signed_sum = 0i64;
    for (idx, &b) in header.iter().enumerate() {
        let byte = if (148..156).contains(&idx) { b' ' } else { b };
        unsigned_sum += u64::from(byte);
        signed_sum += i64::from(byte as i8);
    }
    if expected == unsigned_sum || (signed_sum >= 0 && expected == signed_sum as u64) {
        Ok(())
    } else {
        Err(format!(
            "tar header checksum mismatch (expected {expected}, got {unsigned_sum})"
        ))
    }
}

fn parse_pax_records(data: &[u8]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let Some(sp_rel) = data[pos..].iter().position(|&b| b == b' ') else {
            break;
        };
        let Ok(len_str) = std::str::from_utf8(&data[pos..pos + sp_rel]) else {
            break;
        };
        let Ok(rec_len) = len_str.parse::<usize>() else {
            break;
        };
        if rec_len == 0 || pos + rec_len > data.len() {
            break;
        }
        let body = &data[pos + sp_rel + 1..pos + rec_len];
        let body = body.strip_suffix(b"\n").unwrap_or(body);
        if let Some(eq) = body.iter().position(|&b| b == b'=') {
            let key = String::from_utf8_lossy(&body[..eq]).into_owned();
            let val = String::from_utf8_lossy(&body[eq + 1..]).into_owned();
            map.insert(key, val);
        }
        pos += rec_len;
    }
    map
}

fn sanitize_archive_rel_path(raw: &str) -> Result<Option<PathBuf>, String> {
    if raw.contains('\0') {
        return Err("archive entry path contains NUL byte".to_string());
    }
    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Ok(None);
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return Err(format!("archive entry has absolute path '{raw}'"));
    }
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains('\\') {
                    return Err(format!("archive entry contains backslash '{raw}'"));
                }
                out.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!("archive entry contains path traversal '{raw}'"));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("archive entry has invalid prefix '{raw}'"));
            }
        }
    }
    if out.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

/// Extract a `.tar.gz`, `.tgz`, or uncompressed `.tar` archive in-process into `dest_dir`.
pub fn extract_tar_archive(archive_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let raw = fs::read(archive_path)
        .map_err(|e| format!("failed to read archive '{}': {e}", archive_path.display()))?;
    let tar_bytes = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        gunzip(&raw)
            .map_err(|e| format!("failed to decompress '{}': {e}", archive_path.display()))?
    } else {
        raw
    };
    extract_tar_bytes(&tar_bytes, dest_dir)
}

/// Extract uncompressed tar bytes into `dest_dir`.
pub fn extract_tar_bytes(tar: &[u8], dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|e| {
        format!(
            "failed to create extraction dir '{}': {e}",
            dest_dir.display()
        )
    })?;

    let mut pos = 0usize;
    let mut gnu_long_name: Option<String> = None;
    let mut gnu_long_link: Option<String> = None;
    let mut pax_global: BTreeMap<String, String> = BTreeMap::new();
    let mut pax_next: BTreeMap<String, String> = BTreeMap::new();
    let mut deferred_links: Vec<(PathBuf, String, bool)> = Vec::new();

    while pos + 512 <= tar.len() {
        let header: &[u8; 512] = tar[pos..pos + 512].try_into().expect("512-byte header");
        pos += 512;

        if header.iter().all(|&b| b == 0) {
            break;
        }
        verify_tar_header_checksum(header)?;

        let typeflag = header[156];
        let mode = parse_tar_octal(&header[100..108])? as u32;
        let mut size = parse_tar_octal(&header[124..136])? as usize;

        if let Some(pax_size) = pax_next
            .get("size")
            .or_else(|| pax_global.get("size"))
            .and_then(|s| s.parse::<usize>().ok())
        {
            size = pax_size;
        }

        let padded_size = size.div_ceil(512) * 512;
        if pos + size > tar.len() {
            return Err("truncated tar entry payload".to_string());
        }
        let payload = &tar[pos..pos + size];
        pos = (pos + padded_size).min(tar.len());

        match typeflag {
            b'L' => {
                let s = parse_tar_string(payload);
                gnu_long_name = Some(s);
                continue;
            }
            b'K' => {
                let s = parse_tar_string(payload);
                gnu_long_link = Some(s);
                continue;
            }
            b'x' => {
                pax_next = parse_pax_records(payload);
                continue;
            }
            b'g' => {
                pax_global.extend(parse_pax_records(payload));
                continue;
            }
            _ => {}
        }

        let name_field = parse_tar_string(&header[0..100]);
        let prefix_field = parse_tar_string(&header[345..500]);
        let default_path = if prefix_field.is_empty() {
            name_field
        } else {
            format!("{prefix_field}/{name_field}")
        };
        let raw_path = pax_next
            .remove("path")
            .or_else(|| gnu_long_name.take())
            .unwrap_or(default_path);
        let raw_link = pax_next
            .remove("linkpath")
            .or_else(|| gnu_long_link.take())
            .unwrap_or_else(|| parse_tar_string(&header[157..257]));
        pax_next.clear();

        let Some(rel_path) = sanitize_archive_rel_path(&raw_path)? else {
            continue;
        };
        let out_path = dest_dir.join(&rel_path);

        match typeflag {
            b'5' => {
                fs::create_dir_all(&out_path)
                    .map_err(|e| format!("failed to create dir '{}': {e}", out_path.display()))?;
            }
            b'0' | 0 => {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        format!("failed to create parent dir '{}': {e}", parent.display())
                    })?;
                }
                fs::write(&out_path, payload)
                    .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;
                apply_unix_mode(&out_path, mode)?;
            }
            b'2' => {
                // Symlink
                deferred_links.push((out_path, raw_link, true));
            }
            b'1' => {
                // Hardlink
                deferred_links.push((out_path, raw_link, false));
            }
            _ => {
                // Ignore unsupported special entries (FIFOs, device nodes, etc.).
            }
        }
    }

    // Materialize symlinks and hardlinks after all regular files/directories exist.
    for (link_path, target_raw, is_symlink) in deferred_links {
        if let Some(parent) = link_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create parent dir '{}': {e}", parent.display()))?;
        }
        if is_symlink {
            materialize_symlink(&link_path, &target_raw, dest_dir)?;
        } else {
            let Some(rel_target) = sanitize_archive_rel_path(&target_raw)? else {
                return Err(format!("invalid hardlink target '{target_raw}'"));
            };
            let target_path = dest_dir.join(rel_target);
            if fs::hard_link(&target_path, &link_path).is_err() {
                fs::copy(&target_path, &link_path).map_err(|e| {
                    format!(
                        "failed to materialize hardlink '{}' -> '{}': {e}",
                        link_path.display(),
                        target_path.display()
                    )
                })?;
            }
        }
    }

    Ok(())
}

#[cfg(unix)]
fn apply_unix_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let masked = mode & 0o777;
    if masked != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(masked))
            .map_err(|e| format!("failed to set permissions on '{}': {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn apply_unix_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn materialize_symlink(link_path: &Path, target_raw: &str, dest_dir: &Path) -> Result<(), String> {
    let target_path = Path::new(target_raw);
    if target_path.is_absolute() {
        return Err(format!(
            "refusing absolute symlink target '{target_raw}' in archive"
        ));
    }
    let resolved = normalize_lexical(&link_path.parent().unwrap_or(dest_dir).join(target_path));
    let dest_norm = normalize_lexical(dest_dir);
    if !resolved.starts_with(&dest_norm) {
        return Err(format!(
            "refusing symlink '{}' escaping extraction root via '{target_raw}'",
            link_path.display()
        ));
    }
    let _ = fs::remove_file(link_path);
    std::os::unix::fs::symlink(target_path, link_path).map_err(|e| {
        format!(
            "failed to create symlink '{}' -> '{target_raw}': {e}",
            link_path.display()
        )
    })
}

#[cfg(not(unix))]
fn materialize_symlink(link_path: &Path, target_raw: &str, dest_dir: &Path) -> Result<(), String> {
    let target_path = Path::new(target_raw);
    if target_path.is_absolute() {
        return Err(format!(
            "refusing absolute symlink target '{target_raw}' in archive"
        ));
    }
    let resolved = normalize_lexical(&link_path.parent().unwrap_or(dest_dir).join(target_path));
    let dest_norm = normalize_lexical(dest_dir);
    if !resolved.starts_with(&dest_norm) {
        return Err(format!(
            "refusing symlink '{}' escaping extraction root via '{target_raw}'",
            link_path.display()
        ));
    }
    if resolved.is_dir() {
        copy_dir_recursive(&resolved, link_path)?;
    } else if resolved.is_file() {
        fs::copy(&resolved, link_path).map_err(|e| {
            format!(
                "failed to copy symlink target '{}' to '{}': {e}",
                resolved.display(),
                link_path.display()
            )
        })?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create directory '{}': {e}", dst.display()))?;
    for entry in fs::read_dir(src)
        .map_err(|e| format!("failed to read directory '{}': {e}", src.display()))?
    {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", src.display()))?;
        let s = entry.path();
        let d = dst.join(entry.file_name());
        if s.is_dir() {
            copy_dir_recursive(&s, &d)?;
        } else if s.is_file() {
            fs::copy(&s, &d).map_err(|e| {
                format!("failed to copy '{}' to '{}': {e}", s.display(), d.display())
            })?;
        }
    }
    Ok(())
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

// ============================================================================
// Deterministic POSIX ustar / PAX `.tar.gz` Writer
// ============================================================================

/// Create a deterministic `.tar.gz` archive containing `stage_root/<pkg_name>` with
/// sorted entries, fixed `mtime`, `uid=0`, `gid=0`, and zeroed gzip header timestamp.
pub fn create_deterministic_tar_gz(
    stage_root: &Path,
    pkg_name: &str,
    mtime: u64,
    out_path: &Path,
) -> Result<(), String> {
    let root_entry = stage_root.join(pkg_name);
    if !root_entry.is_dir() {
        return Err(format!(
            "archive staging directory '{}' does not exist",
            root_entry.display()
        ));
    }

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    collect_tar_entries(stage_root, &root_entry, &mut entries)?;
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let mut tar_buf: Vec<u8> = Vec::new();
    for (rel_posix, full_path) in entries {
        let meta = fs::symlink_metadata(&full_path)
            .map_err(|e| format!("failed to stat '{}': {e}", full_path.display()))?;
        let ft = meta.file_type();
        if ft.is_dir() {
            let dir_name = if rel_posix.ends_with('/') {
                rel_posix
            } else {
                format!("{rel_posix}/")
            };
            write_tar_entry(&mut tar_buf, &dir_name, b'5', 0o755, mtime, None, &[])?;
        } else if ft.is_symlink() {
            let link_target = fs::read_link(&full_path)
                .map_err(|e| format!("failed to read symlink '{}': {e}", full_path.display()))?;
            let target_str = link_target.to_string_lossy().replace('\\', "/");
            write_tar_entry(
                &mut tar_buf,
                &rel_posix,
                b'2',
                0o777,
                mtime,
                Some(&target_str),
                &[],
            )?;
        } else if ft.is_file() {
            let mut data = Vec::new();
            File::open(&full_path)
                .and_then(|mut f| f.read_to_end(&mut data))
                .map_err(|e| format!("failed to read '{}': {e}", full_path.display()))?;
            let mode = file_mode_for_tar(&meta);
            write_tar_entry(&mut tar_buf, &rel_posix, b'0', mode, mtime, None, &data)?;
        }
    }

    // Two 512-byte zero blocks terminate a POSIX tar archive.
    tar_buf.resize(tar_buf.len() + 1024, 0);

    let gz_bytes = gzip_deterministic(&tar_buf);
    let mut out_file = File::create(out_path)
        .map_err(|e| format!("failed to create '{}': {e}", out_path.display()))?;
    out_file
        .write_all(&gz_bytes)
        .map_err(|e| format!("failed to write '{}': {e}", out_path.display()))?;
    Ok(())
}

#[cfg(unix)]
fn file_mode_for_tar(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777
}

#[cfg(not(unix))]
fn file_mode_for_tar(_meta: &fs::Metadata) -> u32 {
    0o755
}

fn collect_tar_entries(
    base: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let rel = dir
        .strip_prefix(base)
        .map_err(|e| format!("failed to strip prefix from '{}': {e}", dir.display()))?;
    let rel_str = path_to_posix(rel);
    if !rel_str.is_empty() {
        out.push((rel_str, dir.to_path_buf()));
    }
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read '{}': {e}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
        let p = entry.path();
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("failed to stat '{}': {e}", p.display()))?;
        if meta.file_type().is_dir() {
            collect_tar_entries(base, &p, out)?;
        } else {
            let rel_child = p
                .strip_prefix(base)
                .map_err(|e| format!("failed to strip prefix from '{}': {e}", p.display()))?;
            out.push((path_to_posix(rel_child), p));
        }
    }
    Ok(())
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn format_pax_record(key: &str, value: &str) -> Vec<u8> {
    let body = format!(" {key}={value}\n");
    let mut total = body.len() + 1;
    loop {
        let digits = total.to_string().len();
        let candidate = digits + body.len();
        if candidate == total {
            return format!("{total}{body}").into_bytes();
        }
        total = candidate;
    }
}

fn write_tar_entry(
    out: &mut Vec<u8>,
    name: &str,
    typeflag: u8,
    mode: u32,
    mtime: u64,
    linkname: Option<&str>,
    data: &[u8],
) -> Result<(), String> {
    let mut pax_payload = Vec::new();
    if name.len() > 100 {
        pax_payload.extend_from_slice(&format_pax_record("path", name));
    }
    if let Some(link) = linkname
        && link.len() > 100
    {
        pax_payload.extend_from_slice(&format_pax_record("linkpath", link));
    }
    if !pax_payload.is_empty() {
        let pax_hdr = build_ustar_header(
            "PaxHeaders/entry",
            b'x',
            0o644,
            pax_payload.len() as u64,
            mtime,
            None,
        )?;
        out.extend_from_slice(&pax_hdr);
        out.extend_from_slice(&pax_payload);
        let rem = pax_payload.len() % 512;
        if rem != 0 {
            out.resize(out.len() + (512 - rem), 0);
        }
    }

    let short_name = if name.len() > 100 { &name[..100] } else { name };
    let short_link = linkname.map(|l| if l.len() > 100 { &l[..100] } else { l });

    let hdr = build_ustar_header(
        short_name,
        typeflag,
        mode,
        data.len() as u64,
        mtime,
        short_link,
    )?;
    out.extend_from_slice(&hdr);
    out.extend_from_slice(data);
    let rem = data.len() % 512;
    if rem != 0 {
        out.resize(out.len() + (512 - rem), 0);
    }
    Ok(())
}

fn build_ustar_header(
    name: &str,
    typeflag: u8,
    mode: u32,
    size: u64,
    mtime: u64,
    linkname: Option<&str>,
) -> Result<[u8; 512], String> {
    let mut hdr = [0u8; 512];
    let name_bytes = name.as_bytes();
    let copy_len = name_bytes.len().min(100);
    hdr[0..copy_len].copy_from_slice(&name_bytes[..copy_len]);

    write_octal_field(&mut hdr[100..108], u64::from(mode))?;
    write_octal_field(&mut hdr[108..116], 0)?; // uid
    write_octal_field(&mut hdr[116..124], 0)?; // gid
    write_octal_field(&mut hdr[124..136], size)?;
    write_octal_field(&mut hdr[136..148], mtime)?;

    hdr[148..156].fill(b' ');
    hdr[156] = typeflag;

    if let Some(link) = linkname {
        let lb = link.as_bytes();
        let llen = lb.len().min(100);
        hdr[157..157 + llen].copy_from_slice(&lb[..llen]);
    }

    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");

    let checksum: u64 = hdr.iter().map(|&b| u64::from(b)).sum();
    let chk_str = format!("{checksum:06o}\0 ");
    hdr[148..156].copy_from_slice(chk_str.as_bytes());
    Ok(hdr)
}

fn write_octal_field(dst: &mut [u8], value: u64) -> Result<(), String> {
    let width = dst.len() - 1;
    let formatted = format!("{value:0width$o}");
    if formatted.len() > width {
        return Err(format!(
            "tar octal field overflow for value {value} (width {width})"
        ));
    }
    dst[..width].copy_from_slice(formatted.as_bytes());
    dst[width] = 0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_fs::PrivateTempDir;
    use std::process::Command;

    #[test]
    fn roundtrip_deterministic_tar_gz_and_extract() {
        let tmp = PrivateTempDir::new("rustauto-archive-test").unwrap();
        let stage = tmp.path().join("stage");
        let pkg = stage.join("rustauto-0.4.0-test");
        fs::create_dir_all(pkg.join("toolchain/bin")).unwrap();
        fs::write(pkg.join("BUILD_METADATA.txt"), "Version: 0.4.0\n").unwrap();
        fs::write(pkg.join("toolchain/bin/rustc"), "#!/bin/sh\necho ok\n").unwrap();

        let archive_a = tmp.path().join("a.tar.gz");
        let archive_b = tmp.path().join("b.tar.gz");
        create_deterministic_tar_gz(&stage, "rustauto-0.4.0-test", 1_700_000_000, &archive_a)
            .unwrap();
        create_deterministic_tar_gz(&stage, "rustauto-0.4.0-test", 1_700_000_000, &archive_b)
            .unwrap();

        // Bit-for-bit reproducible
        assert_eq!(fs::read(&archive_a).unwrap(), fs::read(&archive_b).unwrap());

        let extract_dir = tmp.path().join("extracted");
        extract_tar_archive(&archive_a, &extract_dir).unwrap();
        assert_eq!(
            fs::read_to_string(extract_dir.join("rustauto-0.4.0-test/BUILD_METADATA.txt")).unwrap(),
            "Version: 0.4.0\n"
        );
        assert_eq!(
            fs::read_to_string(extract_dir.join("rustauto-0.4.0-test/toolchain/bin/rustc"))
                .unwrap(),
            "#!/bin/sh\necho ok\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn extracts_gnu_tar_gzip_dynamic_huffman_archive() {
        let tmp = PrivateTempDir::new("rustauto-gnutar-test").unwrap();
        let src = tmp.path().join("src");
        let deep = src.join("pkg/a/very/deep/directory/structure/for/testing/long/paths/that/exceed/one/hundred/characters/in/total/length");
        fs::create_dir_all(&deep).unwrap();
        let payload =
            "RustAuto deterministic automotive compiler distribution payload!\n".repeat(200);
        fs::write(deep.join("file.txt"), &payload).unwrap();

        let tarball = tmp.path().join("gnu.tar.gz");
        let status = Command::new("tar")
            .args(["-czf"])
            .arg(&tarball)
            .arg("-C")
            .arg(&src)
            .arg("pkg")
            .status()
            .unwrap();
        assert!(status.success());

        let out = tmp.path().join("out");
        extract_tar_archive(&tarball, &out).unwrap();
        let extracted = out.join("pkg/a/very/deep/directory/structure/for/testing/long/paths/that/exceed/one/hundred/characters/in/total/length/file.txt");
        assert_eq!(fs::read_to_string(extracted).unwrap(), payload);
    }

    #[test]
    fn rejects_path_traversal_and_corrupted_crc() {
        let mut tar = Vec::new();
        let hdr = build_ustar_header("../escape.txt", b'0', 0o644, 4, 0, None).unwrap();
        tar.extend_from_slice(&hdr);
        tar.extend_from_slice(b"evil");
        tar.resize(tar.len() + 508 + 1024, 0);

        let tmp = PrivateTempDir::new("rustauto-traversal-test").unwrap();
        let err = extract_tar_bytes(&tar, tmp.path()).unwrap_err();
        assert!(err.contains("traversal"), "unexpected error: {err}");

        let mut gz = gzip_deterministic(b"hello world");
        let last = gz.len() - 5;
        gz[last] ^= 0xff; // corrupt CRC
        let crc_err = gunzip(&gz).unwrap_err();
        assert!(crc_err.contains("CRC-32"), "unexpected error: {crc_err}");
    }
}
