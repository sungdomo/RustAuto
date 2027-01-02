//! Zero-dependency ECU flash image library for RustAuto.
//!
//! Parses ELF32 `PT_LOAD` segments via [`rustauto_elf`], applies optional Flash
//! address-window clipping, deterministic gap fill, and post-link application
//! CRC-32 calculation, and emits bit-for-bit reproducible Intel HEX (I32HEX),
//! Motorola S-Record (S19, S28, S37), and raw binary (`.bin`) images.

pub mod bin;
pub mod crc;
pub mod diff;
pub mod ihex;
pub mod manifest;
pub mod sha256;
pub mod signer;
pub mod srec;
pub mod verify;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, PT_LOAD, ResolvedLoadableSymbol, parse_elf32,
    resolve_loadable_symbols_elf32,
};

pub use bin::{BinOptions, DEFAULT_MAX_BIN_BYTES, encode_bin};
pub use crc::{Crc16Profile, Crc32Profile, CrcEndianness, CrcProfile};
pub use diff::{
    DIFF_PREVIEW_BYTES, DiffKind, DiffOptions, DiffReport, DiffSpan, EntryDiff, diff_images,
};
pub use ihex::{DEFAULT_IHEX_WIDTH, DecodedIhex, IhexOptions, decode_ihex, encode_ihex};
pub use manifest::{
    ImageFormat, ImageManifest, ManifestA2l, ManifestCrc, ManifestCrcBlock, ManifestHash,
    ManifestPatch, ManifestPatchData, ManifestSignature,
};
pub use sha256::{SHA256_LEN, Sha256, format_digest_hex, sha256};
pub use signer::{SignBlockConfig, SignBlockResult, SignHandoff, SignInputMode};
pub use srec::{
    DEFAULT_SREC_WIDTH, DecodedSrec, SrecOptions, SrecVariant, decode_srec, encode_srec,
};
pub use verify::{
    CrcVerifyResult, HashVerifyResult, SignVerifyResult, VerifySignBlockConfig, verify_crc_blocks,
    verify_hash_blocks, verify_sign_blocks,
};

/// Half-open 32-bit address range `[start, end)` where `end <= 0x1_0000_0000`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddressRange {
    pub start: u32,
    pub end: u64,
}

impl AddressRange {
    /// Construct a validated non-empty half-open address range `[start, end)`.
    pub fn new(start: u32, end: u64) -> Result<Self, String> {
        if end > 0x1_0000_0000 {
            return Err(format!(
                "address range end 0x{end:x} exceeds 32-bit address space (0x100000000)"
            ));
        }
        if end <= u64::from(start) {
            return Err(format!(
                "address range 0x{start:08x}..0x{end:08x} must be non-empty (end > start)"
            ));
        }
        Ok(Self { start, end })
    }

    /// Parse `<START>..<END>` (half-open) or `<START>..=<END>` (inclusive) with hex (`0x`) or decimal values.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let trimmed = spec.trim();
        if let Some((lhs, rhs)) = trimmed.split_once("..=") {
            let start = parse_u32_addr(lhs)?;
            let last = parse_u32_addr(rhs)?;
            if last < start {
                return Err(format!(
                    "invalid inclusive address range '{spec}': end 0x{last:08x} < start 0x{start:08x}"
                ));
            }
            return Self::new(start, u64::from(last) + 1);
        }
        if let Some((lhs, rhs)) = trimmed.split_once("..") {
            let start = parse_u32_addr(lhs)?;
            let end = parse_u64_addr(rhs)?;
            return Self::new(start, end);
        }
        Err(format!(
            "invalid address range '{spec}' (expected <START>..<END> or <START>..=<END>, e.g. 0x80000000..0x80010000)"
        ))
    }

    /// Length of this address range in bytes.
    #[must_use]
    pub const fn len(self) -> u64 {
        self.end - self.start as u64
    }

    /// Always false for validated ranges, provided for Clippy/API consistency.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Returns true if `[start, end)` overlaps `[other.start, other.end)`.
    #[must_use]
    pub const fn overlaps(self, other: Self) -> bool {
        (self.start as u64) < other.end && (other.start as u64) < self.end
    }
}

/// Parse a `u32` address or scalar in `0x`/`0X` hexadecimal or decimal form (underscores allowed).
pub fn parse_u32_addr(raw: &str) -> Result<u32, String> {
    let cleaned = raw.trim().replace('_', "");
    if cleaned.is_empty() {
        return Err("empty address value".to_string());
    }
    if let Some(hex) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).map_err(|_| format!("invalid hexadecimal u32 address '{raw}'"))
    } else {
        cleaned
            .parse::<u32>()
            .map_err(|_| format!("invalid decimal u32 address '{raw}'"))
    }
}

fn parse_u64_addr(raw: &str) -> Result<u64, String> {
    let cleaned = raw.trim().replace('_', "");
    if cleaned.is_empty() {
        return Err("empty address value".to_string());
    }
    if let Some(hex) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hexadecimal address '{raw}'"))
    } else {
        cleaned
            .parse::<u64>()
            .map_err(|_| format!("invalid decimal address '{raw}'"))
    }
}

/// Parse a single byte in `0x`/`0X` hex or decimal form (e.g. `0xFF`, `255`, `0`).
pub fn parse_u8_byte(raw: &str) -> Result<u8, String> {
    let cleaned = raw.trim().replace('_', "");
    if cleaned.is_empty() {
        return Err("empty byte value".to_string());
    }
    if let Some(hex) = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
    {
        u8::from_str_radix(hex, 16)
            .map_err(|_| format!("invalid hexadecimal byte '{raw}' (expected 0x00..=0xFF)"))
    } else {
        cleaned
            .parse::<u8>()
            .map_err(|_| format!("invalid byte '{raw}' (expected 0..=255 or 0x00..=0xFF)"))
    }
}

/// Parse a signed 64-bit address delta (e.g. `+0x20000000`, `-0x1000`, `4096`).
pub fn parse_i64_offset(raw: &str) -> Result<i64, String> {
    let cleaned = raw.trim().replace('_', "");
    if cleaned.is_empty() {
        return Err("empty offset value".to_string());
    }
    let (negative, rest) = if let Some(r) = cleaned.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = cleaned.strip_prefix('+') {
        (false, r)
    } else {
        (false, cleaned.as_str())
    };
    if rest.is_empty() {
        return Err(format!("invalid offset '{raw}'"));
    }
    let magnitude = if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hexadecimal offset '{raw}'"))?
    } else {
        rest.parse::<u64>()
            .map_err(|_| format!("invalid decimal offset '{raw}'"))?
    };
    if negative {
        if magnitude == (i64::MAX as u64) + 1 {
            Ok(i64::MIN)
        } else {
            let signed = i64::try_from(magnitude)
                .map_err(|_| format!("offset '{raw}' overflows signed 64-bit range"))?;
            Ok(-signed)
        }
    } else {
        i64::try_from(magnitude)
            .map_err(|_| format!("offset '{raw}' overflows signed 64-bit range"))
    }
}

/// Parse a non-empty hexadecimal byte string (optional `0x` prefix, `_` and whitespace ignored).
pub fn parse_hex_bytes(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    let without_prefix = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    let cleaned: String = without_prefix
        .chars()
        .filter(|c| *c != '_' && !c.is_ascii_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Err("hex byte string must not be empty".to_string());
    }
    if !cleaned.len().is_multiple_of(2) {
        return Err(format!(
            "hex byte string '{raw}' must have an even number of hex digits"
        ));
    }
    if !cleaned.is_ascii() {
        return Err(format!(
            "hex byte string '{raw}' contains non-ASCII characters"
        ));
    }
    let bytes_in = cleaned.as_bytes();
    let mut out = Vec::with_capacity(bytes_in.len() / 2);
    for pair in bytes_in.as_chunks::<2>().0 {
        let s =
            std::str::from_utf8(pair).map_err(|_| format!("invalid hex byte string '{raw}'"))?;
        let b =
            u8::from_str_radix(s, 16).map_err(|_| format!("invalid hex byte '{s}' in '{raw}'"))?;
        out.push(b);
    }
    Ok(out)
}

/// Contiguous address-ordered byte region in a flash image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub start: u32,
    pub data: Vec<u8>,
}

impl Region {
    /// Exclusive end address as `u64` (up to `0x1_0000_0000`).
    #[must_use]
    pub fn end(&self) -> u64 {
        u64::from(self.start) + self.data.len() as u64
    }
}

/// Target location where a post-link 32-bit CRC checksum will be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrcTarget {
    /// Explicit 32-bit load address.
    Address(u32),
    /// ELF32 `.symtab` symbol name whose `st_value` gives the target address.
    Symbol(String),
}

/// Configuration for post-link application CRC-32 calculation and placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcConfig {
    /// Address window `[start, end)` covered by the CRC-32 calculation.
    pub range: AddressRange,
    /// Target address or ELF symbol where the 4-byte checksum is written.
    pub target: CrcTarget,
    /// CRC-32 polynomial/parameter profile (default: IEEE 802.3).
    pub profile: Crc32Profile,
    /// Byte order of the stored 4-byte checksum (default: little-endian).
    pub endianness: CrcEndianness,
    /// Fill byte substituted for any unpopulated gaps inside `range` (default: `0xFF`).
    pub fill_byte: u8,
}

/// Result metadata produced when an application CRC-32 is computed and written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcResult {
    pub profile: Crc32Profile,
    pub endianness: CrcEndianness,
    pub range: AddressRange,
    pub target_addr: u32,
    pub checksum: u32,
}

/// Configuration for a single post-link CRC-32 or CRC-16 block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcBlockConfig {
    /// Address window `[start, end)` covered by the CRC calculation.
    pub range: AddressRange,
    /// Target address or ELF symbol where the checksum is written.
    pub target: CrcTarget,
    /// CRC-32 or CRC-16 profile (default: IEEE 802.3 CRC-32).
    pub profile: CrcProfile,
    /// Byte order of the stored checksum (default: little-endian).
    pub endianness: CrcEndianness,
    /// Fill byte substituted for any unpopulated gaps inside `range` (default: `0xFF`).
    pub fill_byte: u8,
}

/// Result metadata produced when a CRC-32 or CRC-16 block is computed and written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrcBlockResult {
    pub profile: CrcProfile,
    pub endianness: CrcEndianness,
    pub range: AddressRange,
    pub target_addr: u32,
    pub checksum: u32,
}

/// Address remapping specification shifting all regions by a signed delta or
/// moving a source range to a new target base address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemapSpec {
    /// Shift every loaded region by `delta` bytes.
    Offset { delta: i64 },
    /// Move bytes inside `source` so `source.start` maps to `target_base`.
    Range {
        source: AddressRange,
        target_base: u32,
    },
}

impl RemapSpec {
    /// Parse a remap specification from `<START..END>-><TARGET>`, signed delta
    /// (`+0x20000000`, `-0x1000`), or key=value (`offset=...` / `range=...,target=...`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("--remap specification must not be empty".to_string());
        }
        if let Some((lhs, rhs)) = trimmed.split_once("->") {
            let source = AddressRange::parse(lhs)?;
            let target_base = parse_u32_addr(rhs)?;
            return Ok(Self::Range {
                source,
                target_base,
            });
        }
        if trimmed.contains('=') {
            let mut offset: Option<i64> = None;
            let mut source: Option<AddressRange> = None;
            let mut target_base: Option<u32> = None;
            for part in trimmed.split(',') {
                let entry = part.trim();
                if entry.is_empty() {
                    return Err(format!("empty field in --remap specification '{trimmed}'"));
                }
                let Some((k, v)) = entry.split_once('=') else {
                    return Err(format!(
                        "invalid --remap entry '{entry}' (expected key=value, <START..END>-><TARGET>, or +<DELTA>/-<DELTA>)"
                    ));
                };
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if val.is_empty() {
                    return Err(format!("empty value for '{key}' in --remap '{trimmed}'"));
                }
                match key.as_str() {
                    "offset" | "delta" => {
                        if offset.is_some() {
                            return Err(format!("duplicate 'offset' key in --remap '{trimmed}'"));
                        }
                        offset = Some(parse_i64_offset(val)?);
                    }
                    "range" | "source" | "from" => {
                        if source.is_some() {
                            return Err(format!("duplicate 'range' key in --remap '{trimmed}'"));
                        }
                        source = Some(AddressRange::parse(val)?);
                    }
                    "target" | "to" | "target-base" | "target_base" => {
                        if target_base.is_some() {
                            return Err(format!("duplicate 'target' key in --remap '{trimmed}'"));
                        }
                        target_base = Some(parse_u32_addr(val)?);
                    }
                    other => {
                        return Err(format!(
                            "unknown key '{other}' in --remap '{trimmed}' (expected: offset, range, target)"
                        ));
                    }
                }
            }
            if offset.is_some() && (source.is_some() || target_base.is_some()) {
                return Err(format!(
                    "--remap '{trimmed}' cannot combine 'offset' with 'range'/'target'"
                ));
            }
            if let Some(delta) = offset {
                return Ok(Self::Offset { delta });
            }
            return match (source, target_base) {
                (Some(source), Some(target_base)) => Ok(Self::Range {
                    source,
                    target_base,
                }),
                _ => Err(format!(
                    "--remap '{trimmed}' requires either 'offset=<DELTA>' or both 'range=<START..END>' and 'target=<ADDR>'"
                )),
            };
        }
        let delta = parse_i64_offset(trimmed)?;
        Ok(Self::Offset { delta })
    }
}

/// Result metadata produced when an address remap is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemapResult {
    pub spec: RemapSpec,
    pub moved_regions: usize,
    pub moved_bytes: u64,
}

/// Result metadata produced when flash-page alignment is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignResult {
    pub alignment: u32,
    pub fill_byte: u8,
    pub regions_before: usize,
    pub regions_after: usize,
    pub padded_bytes: u64,
}

/// Configuration for an explicit constant or header patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchBlockConfig {
    pub target: CrcTarget,
    pub bytes: Vec<u8>,
}

/// Result metadata produced when a constant or header patch is applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchBlockResult {
    pub target_addr: u32,
    pub bytes_len: usize,
    pub sha256: [u8; SHA256_LEN],
}

/// Supported cryptographic hash algorithms for `--hash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HashAlgo {
    #[default]
    Sha256,
}

impl HashAlgo {
    /// Parse a hash algorithm name (`sha256` / `sha-256`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sha256" | "sha-256" | "sha_256" => Ok(Self::Sha256),
            other => Err(format!(
                "unsupported hash algorithm '{other}' (expected: sha256)"
            )),
        }
    }

    /// Canonical lowercase algorithm name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sha256 => "sha256",
        }
    }

    /// Digest output length in bytes.
    #[must_use]
    pub const fn digest_len(self) -> usize {
        match self {
            Self::Sha256 => SHA256_LEN,
        }
    }
}

/// Configuration for a single cryptographic hash block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashBlockConfig {
    pub algo: HashAlgo,
    pub range: AddressRange,
    pub target: Option<CrcTarget>,
    pub out_path: Option<PathBuf>,
    pub fill_byte: u8,
}

/// Result metadata produced when a cryptographic hash block is computed and written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashBlockResult {
    pub algo: HashAlgo,
    pub range: AddressRange,
    pub target_addr: Option<u32>,
    pub out_path: Option<PathBuf>,
    pub digest: [u8; SHA256_LEN],
}

/// Named flash image paired with its input source label for overlap diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedImage {
    pub source: String,
    pub image: FlashImage,
}

/// Loaded ELF32 input buffer paired with its source label for symbol resolution.
#[derive(Debug, Clone, Copy)]
pub struct ElfSource<'a> {
    pub source: &'a str,
    pub bytes: &'a [u8],
}

/// Address-ordered, non-overlapping ECU flash image decoded from one or more inputs.
#[derive(Debug, Clone, Eq)]
pub struct FlashImage {
    machine: u16,
    entry: Option<u32>,
    regions: Vec<Region>,
    applied_remaps: Vec<RemapSpec>,
}

impl PartialEq for FlashImage {
    fn eq(&self, other: &Self) -> bool {
        self.machine == other.machine && self.entry == other.entry && self.regions == other.regions
    }
}

impl FlashImage {
    /// Build a [`FlashImage`] from raw ELF32 bytes by extracting all `PT_LOAD`
    /// segments with `p_filesz > 0` at their physical load address (`p_paddr`).
    pub fn from_elf32(elf_bytes: &[u8]) -> Result<Self, String> {
        let (hdr, phdrs) = parse_elf32(elf_bytes)?;
        if hdr.e_type != ET_EXEC {
            return Err(format!(
                "expected ET_EXEC ({ET_EXEC}) ELF32 image, got e_type={}",
                hdr.e_type
            ));
        }

        let mut validated_segments: Vec<(u32, &[u8])> = Vec::new();
        let mut total_bytes: u64 = 0;
        for (idx, ph) in phdrs.iter().enumerate() {
            if ph.p_type != PT_LOAD || ph.p_filesz == 0 {
                continue;
            }
            if ph.p_memsz < ph.p_filesz {
                return Err(format!(
                    "PT_LOAD segment {idx} has p_memsz ({}) < p_filesz ({})",
                    ph.p_memsz, ph.p_filesz
                ));
            }
            let off = ph.p_offset as usize;
            let len = ph.p_filesz as usize;
            let payload = off
                .checked_add(len)
                .and_then(|end| elf_bytes.get(off..end))
                .ok_or_else(|| format!("PT_LOAD segment {idx} extends past EOF"))?;

            let seg_end = u64::from(ph.p_paddr) + len as u64;
            if seg_end > 0x1_0000_0000 {
                return Err(format!(
                    "PT_LOAD segment {idx} at 0x{:08x} (filesz=0x{len:x}) overflows 32-bit address space",
                    ph.p_paddr
                ));
            }

            total_bytes = total_bytes
                .checked_add(u64::from(ph.p_filesz))
                .ok_or_else(|| {
                    format!(
                        "cumulative PT_LOAD size overflows u64 at segment {idx} (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
                    )
                })?;
            if total_bytes > DEFAULT_MAX_BIN_BYTES {
                return Err(format!(
                    "cumulative PT_LOAD size ({total_bytes} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
                ));
            }

            validated_segments.push((ph.p_paddr, payload));
        }

        if validated_segments.is_empty() {
            return Err("ELF32 image contains zero non-empty PT_LOAD segments".to_string());
        }

        let mut raw_regions = Vec::with_capacity(validated_segments.len());
        for (start, payload) in validated_segments {
            raw_regions.push(Region {
                start,
                data: payload.to_vec(),
            });
        }

        let regions = merge_regions(raw_regions)?;
        Ok(Self {
            machine: hdr.e_machine,
            entry: Some(hdr.e_entry),
            regions,
            applied_remaps: Vec::new(),
        })
    }

    /// Construct a [`FlashImage`] by decoding Intel HEX text via [`decode_ihex`].
    pub fn from_ihex(text: &str) -> Result<Self, String> {
        let decoded = decode_ihex(text)?;
        Ok(Self {
            machine: 0,
            entry: decoded.start_address,
            regions: decoded.regions,
            applied_remaps: Vec::new(),
        })
    }

    /// Construct a [`FlashImage`] by decoding Motorola S-Record text via [`decode_srec`].
    pub fn from_srec(text: &str) -> Result<Self, String> {
        let decoded = decode_srec(text)?;
        Ok(Self {
            machine: 0,
            entry: decoded.start_address,
            regions: decoded.regions,
            applied_remaps: Vec::new(),
        })
    }

    /// Construct a [`FlashImage`] from raw binary bytes loaded at `base_addr`.
    pub fn from_bin(base_addr: u32, bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("raw binary input is empty".to_string());
        }
        let regions = merge_regions(vec![Region {
            start: base_addr,
            data: bytes.to_vec(),
        }])?;
        Ok(Self {
            machine: 0,
            entry: None,
            regions,
            applied_remaps: Vec::new(),
        })
    }

    /// Merge one or more named [`FlashImage`] inputs into a single deterministic,
    /// non-overlapping [`FlashImage`].
    ///
    /// Rejects conflicting byte ranges across any two inputs (naming both conflicting
    /// sources and the overlapping address range) and rejects conflicting non-zero
    /// ELF32 `e_machine` architectures.
    pub fn merge_named(inputs: Vec<NamedImage>) -> Result<Self, String> {
        if inputs.is_empty() {
            return Err("at least one input image is required".to_string());
        }

        let mut machine: u16 = 0;
        let mut machine_source: Option<String> = None;
        let mut entry: Option<u32> = None;
        let mut labeled_regions: Vec<(Region, String)> = Vec::new();

        for input in inputs {
            if input.image.machine != 0 {
                if machine == 0 {
                    machine = input.image.machine;
                    machine_source = Some(input.source.clone());
                } else if machine != input.image.machine {
                    return Err(format!(
                        "conflicting ELF32 architectures between '{}' (e_machine={machine}) and '{}' (e_machine={})",
                        machine_source.as_deref().unwrap_or("<unknown>"),
                        input.source,
                        input.image.machine
                    ));
                }
            }
            if let Some(input_entry) = input.image.entry {
                entry = Some(match entry {
                    Some(prev) => prev.min(input_entry),
                    None => input_entry,
                });
            }
            for region in input.image.regions {
                if !region.data.is_empty() {
                    labeled_regions.push((region, input.source.clone()));
                }
            }
        }

        labeled_regions.sort_by(|(a, a_src), (b, b_src)| {
            a.start
                .cmp(&b.start)
                .then_with(|| a.end().cmp(&b.end()))
                .then_with(|| a_src.cmp(b_src))
        });

        for pair in labeled_regions.windows(2) {
            let (prev, prev_src) = &pair[0];
            let (cur, cur_src) = &pair[1];
            let prev_end = prev.end();
            let cur_start = u64::from(cur.start);
            if cur_start < prev_end {
                let overlap_end = prev_end.min(cur.end());
                return Err(format!(
                    "overlapping address range 0x{cur_start:08x}..0x{overlap_end:08x} between '{prev_src}' (0x{:08x}..0x{prev_end:08x}) and '{cur_src}' (0x{:08x}..0x{:08x})",
                    prev.start,
                    cur.start,
                    cur.end()
                ));
            }
        }

        let raw_regions: Vec<Region> = labeled_regions.into_iter().map(|(r, _)| r).collect();
        let regions = merge_regions(raw_regions)?;
        Ok(Self {
            machine,
            entry,
            regions,
            applied_remaps: Vec::new(),
        })
    }

    /// Construct a [`FlashImage`] directly from regions (used in tests and custom pipelines).
    pub fn from_regions(
        machine: u16,
        entry: Option<u32>,
        regions: Vec<Region>,
    ) -> Result<Self, String> {
        let merged = merge_regions(regions)?;
        Ok(Self {
            machine,
            entry,
            regions: merged,
            applied_remaps: Vec::new(),
        })
    }

    /// ELF32 `e_machine` identifier (e.g. `EM_TRICORE` = 44, `EM_V800` = 36).
    #[must_use]
    pub const fn machine(&self) -> u16 {
        self.machine
    }

    /// Human-readable architecture label for reports.
    #[must_use]
    pub fn arch_label(&self) -> String {
        match self.machine {
            EM_TRICORE => "tricore".to_string(),
            EM_V800 => "rh850".to_string(),
            0 => "generic".to_string(),
            other => format!("elf32({other})"),
        }
    }

    /// Optional entry point address (`e_entry`, Intel HEX `05`, or S-Record `S7`/`S8`/`S9`).
    #[must_use]
    pub const fn entry(&self) -> Option<u32> {
        self.entry
    }

    /// Sorted, non-overlapping, merged address regions.
    #[must_use]
    pub fn regions(&self) -> &[Region] {
        &self.regions
    }

    /// Total number of populated bytes across all regions.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.regions.iter().map(|r| r.data.len() as u64).sum()
    }

    /// Address remaps recorded on this image in exact application order.
    #[must_use]
    pub fn applied_remaps(&self) -> &[RemapSpec] {
        &self.applied_remaps
    }

    /// Transform a raw symbol span `[raw_addr, raw_addr + width)` through every
    /// remap recorded on this image in exact application order.
    pub fn remap_symbol_span(&self, raw_addr: u32, width: u64) -> Result<u32, String> {
        if width == 0 {
            return Err("symbol target width must be > 0".to_string());
        }
        let mut cur_start = u64::from(raw_addr);
        let mut cur_end = cur_start.checked_add(width).ok_or_else(|| {
            format!("address 0x{raw_addr:08x} ({width} bytes) overflows 32-bit address space")
        })?;
        if cur_end > 0x1_0000_0000 {
            return Err(format!(
                "address 0x{raw_addr:08x} ({width} bytes) overflows 32-bit address space"
            ));
        }

        for spec in &self.applied_remaps {
            match *spec {
                RemapSpec::Offset { delta } => {
                    let new_start = (cur_start as i64).checked_add(delta).ok_or_else(|| {
                        format!(
                            "remap offset {delta} overflows address calculation for span 0x{cur_start:08x}..0x{cur_end:08x}"
                        )
                    })?;
                    let new_end = (cur_end as i64).checked_add(delta).ok_or_else(|| {
                        format!(
                            "remap offset {delta} overflows address calculation for span 0x{cur_start:08x}..0x{cur_end:08x}"
                        )
                    })?;
                    if new_start < 0 || new_end > 0x1_0000_0000 {
                        return Err(format!(
                            "remap offset {delta} moves span 0x{cur_start:08x}..0x{cur_end:08x} outside 32-bit address space"
                        ));
                    }
                    cur_start = new_start as u64;
                    cur_end = new_end as u64;
                }
                RemapSpec::Range {
                    source,
                    target_base,
                } => {
                    let src_start = u64::from(source.start);
                    let src_end = source.end;
                    if cur_end <= src_start || cur_start >= src_end {
                        continue;
                    }
                    if cur_start >= src_start && cur_end <= src_end {
                        let new_start = u64::from(target_base) + (cur_start - src_start);
                        let new_end = new_start + width;
                        if new_end > 0x1_0000_0000 {
                            return Err(format!(
                                "remap 0x{:08x}..0x{:08x} -> 0x{target_base:08x} moves span 0x{cur_start:08x}..0x{cur_end:08x} outside 32-bit address space",
                                source.start, source.end
                            ));
                        }
                        cur_start = new_start;
                        cur_end = new_end;
                    } else {
                        return Err(format!(
                            "span 0x{cur_start:08x}..0x{cur_end:08x} straddles remap range 0x{:08x}..0x{:08x} -> 0x{target_base:08x}",
                            source.start, source.end
                        ));
                    }
                }
            }
        }

        Ok(cur_start as u32)
    }

    /// Record address remaps for symbol-address translation without mutating loaded
    /// region bytes (used when verifying an already-remapped flash image against an
    /// unremapped ELF32 symbol table).
    pub fn record_remaps(&mut self, remaps: &[RemapSpec]) {
        self.applied_remaps.extend_from_slice(remaps);
    }

    /// Returns `true` if every byte in `range` is populated in this image.
    #[must_use]
    pub fn is_range_populated(&self, range: AddressRange) -> bool {
        let mut cursor = u64::from(range.start);
        for region in &self.regions {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            if r_end <= cursor {
                continue;
            }
            if r_start > cursor {
                return false;
            }
            cursor = r_end;
            if cursor >= range.end {
                return true;
            }
        }
        cursor >= range.end
    }

    fn contains_span(&self, addr: u32, width: u64) -> bool {
        if width == 0 {
            return false;
        }
        let Some(end) = u64::from(addr).checked_add(width) else {
            return false;
        };
        if end > 0x1_0000_0000 {
            return false;
        }
        let idx = self.regions.partition_point(|r| r.start <= addr);
        idx > 0 && end <= self.regions[idx - 1].end()
    }

    fn resolve_target_addr_inner(
        &self,
        target: &CrcTarget,
        resolved_symbols: &HashMap<&str, ResolvedLoadableSymbol>,
        width: u64,
        kind: &str,
        require_loaded_span: bool,
    ) -> Result<u32, String> {
        match target {
            CrcTarget::Address(addr) => Ok(*addr),
            CrcTarget::Symbol(sym) => {
                let sym_info = resolved_symbols.get(sym.as_str()).ok_or_else(|| {
                    format!("{kind} target symbol '{sym}' not found in ELF32 symbol table")
                })?;
                sym_info
                    .validate_span(sym, width)
                    .map_err(|err| format!("{kind} target {err}"))?;
                let target_addr = self
                    .remap_symbol_span(sym_info.lma, width)
                    .map_err(|err| format!("{kind} target symbol '{sym}': {err}"))?;
                if require_loaded_span && !self.contains_span(target_addr, width) {
                    let target_end = u64::from(target_addr) + width;
                    return Err(format!(
                        "{kind} target symbol '{sym}' (VMA 0x{:08x}, LMA 0x{:08x}) write span 0x{target_addr:08x}..0x{target_end:08x} ({width} bytes) falls outside loaded flash regions",
                        sym_info.vma, sym_info.lma
                    ));
                }
                Ok(target_addr)
            }
        }
    }

    fn resolve_target_addr(
        &self,
        target: &CrcTarget,
        resolved_symbols: &HashMap<&str, ResolvedLoadableSymbol>,
        width: u64,
        kind: &str,
    ) -> Result<u32, String> {
        self.resolve_target_addr_inner(target, resolved_symbols, width, kind, true)
    }

    pub(crate) fn resolve_target_addr_for_verify(
        &self,
        target: &CrcTarget,
        resolved_symbols: &HashMap<&str, ResolvedLoadableSymbol>,
        width: u64,
        kind: &str,
    ) -> Result<u32, String> {
        self.resolve_target_addr_inner(target, resolved_symbols, width, kind, false)
    }

    /// Clip the image to only retain bytes inside `window`.
    pub fn apply_window(&mut self, window: AddressRange) {
        let mut clipped = Vec::new();
        for region in &self.regions {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            let lo = r_start.max(u64::from(window.start));
            let hi = r_end.min(window.end);
            if lo < hi {
                let off_start = (lo - r_start) as usize;
                let off_end = (hi - r_start) as usize;
                clipped.push(Region {
                    start: lo as u32,
                    data: region.data[off_start..off_end].to_vec(),
                });
            }
        }
        self.regions = clipped;
    }

    /// Fill all unpopulated addresses inside `range` with `fill_byte`, preserving
    /// any existing loaded bytes.
    pub fn apply_gap_fill(&mut self, range: AddressRange, fill_byte: u8) -> Result<(), String> {
        if range.len() > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "gap-fill range 0x{:08x}..0x{:08x} spans {} bytes (limit: {DEFAULT_MAX_BIN_BYTES} bytes)",
                range.start,
                range.end,
                range.len()
            ));
        }
        let mut gaps: Vec<(u32, usize)> = Vec::new();
        let mut cursor = u64::from(range.start);
        let mut total_bytes = self.total_bytes();

        for region in &self.regions {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            if r_end <= cursor {
                continue;
            }
            if r_start >= range.end {
                break;
            }
            if r_start > cursor {
                let gap_u64 = r_start - cursor;
                total_bytes = total_bytes.checked_add(gap_u64).ok_or_else(|| {
                    format!(
                        "cumulative image size overflows u64 during gap fill (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
                    )
                })?;
                if total_bytes > DEFAULT_MAX_BIN_BYTES {
                    return Err(format!(
                        "cumulative image size after gap fill ({total_bytes} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
                    ));
                }
                let gap_len = usize::try_from(gap_u64)
                    .map_err(|_| "gap-fill size exceeds host address space".to_string())?;
                gaps.push((cursor as u32, gap_len));
            }
            cursor = cursor.max(r_end).min(range.end);
        }

        if cursor < range.end {
            let gap_u64 = range.end - cursor;
            total_bytes = total_bytes.checked_add(gap_u64).ok_or_else(|| {
                format!(
                    "cumulative image size overflows u64 during gap fill (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
                )
            })?;
            if total_bytes > DEFAULT_MAX_BIN_BYTES {
                return Err(format!(
                    "cumulative image size after gap fill ({total_bytes} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
                ));
            }
            let gap_len = usize::try_from(gap_u64)
                .map_err(|_| "gap-fill size exceeds host address space".to_string())?;
            gaps.push((cursor as u32, gap_len));
        }

        if !gaps.is_empty() {
            let mut combined = std::mem::take(&mut self.regions);
            combined.reserve(gaps.len());
            for (start, gap_len) in gaps {
                combined.push(Region {
                    start,
                    data: vec![fill_byte; gap_len],
                });
            }
            self.regions = merge_regions(combined)?;
        }
        Ok(())
    }

    /// Read a contiguous slice of bytes across `range`, substituting `fill_byte`
    /// for any unpopulated addresses.
    pub fn read_range(&self, range: AddressRange, fill_byte: u8) -> Result<Vec<u8>, String> {
        if range.len() > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "requested range 0x{:08x}..0x{:08x} spans {} bytes (limit: {DEFAULT_MAX_BIN_BYTES} bytes)",
                range.start,
                range.end,
                range.len()
            ));
        }
        let len = usize::try_from(range.len())
            .map_err(|_| "requested range exceeds host address space".to_string())?;
        let mut buf = vec![fill_byte; len];
        let win_start = u64::from(range.start);

        for region in &self.regions {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            let lo = r_start.max(win_start);
            let hi = r_end.min(range.end);
            if lo < hi {
                let src_start = (lo - r_start) as usize;
                let src_end = (hi - r_start) as usize;
                let dst_start = (lo - win_start) as usize;
                let dst_end = (hi - win_start) as usize;
                buf[dst_start..dst_end].copy_from_slice(&region.data[src_start..src_end]);
            }
        }
        Ok(buf)
    }

    /// Overwrite or insert `bytes` at `addr` (replacing any existing bytes in `[addr, addr + bytes.len())`).
    pub fn write_bytes(&mut self, addr: u32, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let w_start = u64::from(addr);
        let w_end = w_start.checked_add(bytes.len() as u64).ok_or_else(|| {
            format!(
                "write at 0x{addr:08x} ({} bytes) overflows 32-bit address space",
                bytes.len()
            )
        })?;
        if w_end > 0x1_0000_0000 {
            return Err(format!(
                "write at 0x{addr:08x} ({} bytes) overflows 32-bit address space",
                bytes.len()
            ));
        }

        let idx = self.regions.partition_point(|r| r.start <= addr);
        if idx > 0 {
            let region = &mut self.regions[idx - 1];
            if w_end <= region.end() {
                let offset = (w_start - u64::from(region.start)) as usize;
                region.data[offset..offset + bytes.len()].copy_from_slice(bytes);
                return Ok(());
            }
        }

        let first = self.regions.partition_point(|r| r.end() < w_start);
        let last = self
            .regions
            .partition_point(|r| u64::from(r.start) <= w_end);

        let (merged_start, merged_end, removed_bytes) = if first == last {
            (w_start, w_end, 0u64)
        } else {
            let merged_start = w_start.min(u64::from(self.regions[first].start));
            let merged_end = w_end.max(self.regions[last - 1].end());
            let removed_bytes: u64 = self.regions[first..last]
                .iter()
                .map(|r| r.data.len() as u64)
                .sum();
            (merged_start, merged_end, removed_bytes)
        };
        let added_bytes = merged_end - merged_start;
        let new_total = (self.total_bytes() - removed_bytes)
            .checked_add(added_bytes)
            .ok_or_else(|| {
                format!(
                    "cumulative image size overflows u64 (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
                )
            })?;
        if new_total > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "cumulative image size ({new_total} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
            ));
        }
        let merged_len = usize::try_from(added_bytes)
            .map_err(|_| "write size exceeds host address space".to_string())?;

        if first == last {
            self.regions.insert(
                first,
                Region {
                    start: addr,
                    data: bytes.to_vec(),
                },
            );
            return Ok(());
        }

        if first + 1 == last
            && u64::from(self.regions[first].start) <= w_start
            && self.regions[first].end() <= w_end
        {
            let region = &mut self.regions[first];
            let prefix_len = (w_start - u64::from(region.start)) as usize;
            region.data.truncate(prefix_len);
            region.data.extend_from_slice(bytes);
            return Ok(());
        }

        let mut merged_data = Vec::with_capacity(merged_len);
        let first_start = u64::from(self.regions[first].start);
        if first_start < w_start {
            let prefix_len = (w_start - first_start) as usize;
            merged_data.extend_from_slice(&self.regions[first].data[..prefix_len]);
        }
        merged_data.extend_from_slice(bytes);
        let last_region = &self.regions[last - 1];
        if last_region.end() > w_end {
            let suffix_off = (w_end - u64::from(last_region.start)) as usize;
            merged_data.extend_from_slice(&last_region.data[suffix_off..]);
        }

        self.regions.splice(
            first..last,
            std::iter::once(Region {
                start: merged_start as u32,
                data: merged_data,
            }),
        );
        Ok(())
    }

    fn write_sorted_non_overlapping_bytes(
        &mut self,
        writes: &[(u32, &[u8])],
    ) -> Result<(), String> {
        if writes.is_empty() {
            return Ok(());
        }
        if writes.len() == 1 {
            return self.write_bytes(writes[0].0, writes[0].1);
        }

        let mut spans: Vec<(u32, u64)> = Vec::with_capacity(self.regions.len() + writes.len());
        let mut ri = 0usize;
        let mut wi = 0usize;
        while ri < self.regions.len() || wi < writes.len() {
            let (start, end) = match (self.regions.get(ri), writes.get(wi)) {
                (Some(r), Some(&(w_addr, w_bytes))) => {
                    if r.start <= w_addr {
                        ri += 1;
                        (r.start, r.end())
                    } else {
                        wi += 1;
                        (w_addr, u64::from(w_addr) + w_bytes.len() as u64)
                    }
                }
                (Some(r), None) => {
                    ri += 1;
                    (r.start, r.end())
                }
                (None, Some(&(w_addr, w_bytes))) => {
                    wi += 1;
                    (w_addr, u64::from(w_addr) + w_bytes.len() as u64)
                }
                (None, None) => break,
            };
            if let Some(last) = spans.last_mut()
                && u64::from(start) <= last.1
            {
                last.1 = last.1.max(end);
            } else {
                spans.push((start, end));
            }
        }

        let mut total_bytes: u64 = 0;
        for &(start, end) in &spans {
            let span_len = end - u64::from(start);
            total_bytes = total_bytes.checked_add(span_len).ok_or_else(|| {
                format!(
                    "cumulative image size overflows u64 (limit: {DEFAULT_MAX_BIN_BYTES} bytes)"
                )
            })?;
            if total_bytes > DEFAULT_MAX_BIN_BYTES {
                return Err(format!(
                    "cumulative image size ({total_bytes} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
                ));
            }
            usize::try_from(span_len)
                .map_err(|_| "write span exceeds host address space".to_string())?;
        }

        let old_regions = std::mem::take(&mut self.regions);
        let mut old_iter = old_regions.into_iter().peekable();
        let mut next_regions = Vec::with_capacity(spans.len());
        let mut wi = 0usize;

        for (span_start, span_end) in spans {
            let span_start_u64 = u64::from(span_start);
            let w_lo = wi;
            while wi < writes.len() && u64::from(writes[wi].0) < span_end {
                wi += 1;
            }
            let span_writes = &writes[w_lo..wi];

            if span_writes.is_empty() {
                if let Some(r) = old_iter.next() {
                    next_regions.push(r);
                }
                continue;
            }

            if let Some(mut r) = old_iter.next_if(|r| r.start == span_start && r.end() == span_end)
            {
                for &(w_addr, w_bytes) in span_writes {
                    let off = (u64::from(w_addr) - span_start_u64) as usize;
                    r.data[off..off + w_bytes.len()].copy_from_slice(w_bytes);
                }
                next_regions.push(r);
                continue;
            }

            let span_len = (span_end - span_start_u64) as usize;
            let mut buf = vec![0u8; span_len];
            while let Some(r) = old_iter.next_if(|r| u64::from(r.start) < span_end) {
                let off = (u64::from(r.start) - span_start_u64) as usize;
                buf[off..off + r.data.len()].copy_from_slice(&r.data);
            }
            for &(w_addr, w_bytes) in span_writes {
                let off = (u64::from(w_addr) - span_start_u64) as usize;
                buf[off..off + w_bytes.len()].copy_from_slice(w_bytes);
            }
            next_regions.push(Region {
                start: span_start,
                data: buf,
            });
        }

        self.regions = next_regions;
        Ok(())
    }

    /// Compute an application CRC-32 over `cfg.range` and write the 4-byte checksum
    /// at the configured address or ELF symbol.
    pub fn apply_crc32(&mut self, elf_bytes: &[u8], cfg: &CrcConfig) -> Result<CrcResult, String> {
        let block = CrcBlockConfig {
            range: cfg.range,
            target: cfg.target.clone(),
            profile: CrcProfile::Crc32(cfg.profile),
            endianness: cfg.endianness,
            fill_byte: cfg.fill_byte,
        };
        let elf_sources = [ElfSource {
            source: "<elf32>",
            bytes: elf_bytes,
        }];
        let mut results = self.apply_crc_blocks(&elf_sources, &[block], None)?;
        let res = results.remove(0);
        Ok(CrcResult {
            profile: cfg.profile,
            endianness: res.endianness,
            range: res.range,
            target_addr: res.target_addr,
            checksum: res.checksum,
        })
    }

    /// Compute and write one or more CRC-32 or CRC-16 blocks in order.
    ///
    /// Resolves any symbol-based targets against `elf_sources` (rejecting missing or
    /// ambiguous symbols across multiple ELF32 inputs) and validates every CRC range
    /// (both per-block and cumulative byte budget against [`DEFAULT_MAX_BIN_BYTES`])
    /// and every CRC target against 32-bit overflow, its own input range, every other
    /// CRC target range, and any active `output_window` before mutating the image.
    pub fn apply_crc_blocks(
        &mut self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[CrcBlockConfig],
        output_window: Option<AddressRange>,
    ) -> Result<Vec<CrcBlockResult>, String> {
        if blocks.is_empty() {
            return Ok(Vec::new());
        }

        let syms = resolve_target_symbols(elf_sources, blocks.iter().map(|b| &b.target), "CRC")?;
        let mut val = TargetValidation::new("CRC", &syms, &[], output_window);
        let mut total_crc_bytes = 0u64;
        for block in blocks {
            enforce_range_byte_budget(block.range, &mut total_crc_bytes, "CRC")?;
            let w = block.profile.width_bytes() as u64;
            self.validate_target(&block.target, w, Some(block.range), &mut val)?;
        }

        let mut results = Vec::with_capacity(blocks.len());
        for (block, r) in blocks.iter().zip(val.batch) {
            let checksum = self.compute_crc_range(block.range, block.profile, block.fill_byte);
            let encoded = block.profile.encode_checksum(checksum, block.endianness);
            self.write_bytes(r.start, &encoded)?;
            results.push(CrcBlockResult {
                profile: block.profile,
                endianness: block.endianness,
                range: block.range,
                target_addr: r.start,
                checksum,
            });
        }
        Ok(results)
    }

    fn visit_range_bytes(&self, range: AddressRange, fill_byte: u8, mut sink: impl FnMut(&[u8])) {
        fn emit_fill<F: FnMut(&[u8])>(fill_chunk: &[u8; 4096], mut rem: u64, sink: &mut F) {
            while rem > 0 {
                let n = rem.min(fill_chunk.len() as u64) as usize;
                sink(&fill_chunk[..n]);
                rem -= n as u64;
            }
        }

        let fill_chunk = [fill_byte; 4096];
        let mut cursor = u64::from(range.start);
        for region in &self.regions {
            let (r_start, r_end) = (u64::from(region.start), region.end());
            if r_end <= cursor {
                continue;
            }
            if r_start >= range.end {
                break;
            }
            let (lo, hi) = (r_start.max(cursor), r_end.min(range.end));
            if lo > cursor {
                emit_fill(&fill_chunk, lo - cursor, &mut sink);
            }
            sink(&region.data[(lo - r_start) as usize..(hi - r_start) as usize]);
            cursor = hi;
        }
        if cursor < range.end {
            emit_fill(&fill_chunk, range.end - cursor, &mut sink);
        }
    }

    pub(crate) fn compute_crc_range(
        &self,
        range: AddressRange,
        profile: CrcProfile,
        fill_byte: u8,
    ) -> u32 {
        match profile {
            CrcProfile::Crc32(p32) => {
                let mut state = p32.init();
                self.visit_range_bytes(range, fill_byte, |c| state = p32.update(state, c));
                p32.finalize(state)
            }
            CrcProfile::Crc16(p16) => {
                let mut state = p16.init();
                self.visit_range_bytes(range, fill_byte, |c| state = p16.update(state, c));
                u32::from(p16.finalize(state))
            }
        }
    }

    /// Remap loaded regions by a signed delta or source-range to target-base mapping.
    ///
    /// Validates every remapped region against 32-bit underflow/overflow and rejects
    /// remaps that create overlapping regions before mutating the image.
    pub fn apply_remap(&mut self, spec: &RemapSpec) -> Result<RemapResult, String> {
        match *spec {
            RemapSpec::Offset { delta } => {
                let mut moved_bytes: u64 = 0;
                for region in &self.regions {
                    let new_start = i64::from(region.start).checked_add(delta).ok_or_else(|| {
                        format!(
                            "remap offset {delta} overflows address calculation for region 0x{:08x}..0x{:08x}",
                            region.start,
                            region.end()
                        )
                    })?;
                    let new_end = (region.end() as i64).checked_add(delta).ok_or_else(|| {
                        format!(
                            "remap offset {delta} overflows address calculation for region 0x{:08x}..0x{:08x}",
                            region.start,
                            region.end()
                        )
                    })?;
                    if new_start < 0 || new_end > 0x1_0000_0000 {
                        return Err(format!(
                            "remap offset {delta} moves region 0x{:08x}..0x{:08x} outside 32-bit address space",
                            region.start,
                            region.end()
                        ));
                    }
                    moved_bytes += region.data.len() as u64;
                }
                let mut next_entry = self.entry;
                if let Some(entry_addr) = next_entry {
                    let shifted = i64::from(entry_addr).checked_add(delta).ok_or_else(|| {
                        format!(
                            "remap offset {delta} overflows address calculation for entry 0x{entry_addr:08x}"
                        )
                    })?;
                    if !(0..=i64::from(u32::MAX)).contains(&shifted) {
                        return Err(format!(
                            "remap offset {delta} moves entry 0x{entry_addr:08x} outside 32-bit address space"
                        ));
                    }
                    next_entry = Some(shifted as u32);
                }
                for region in &mut self.regions {
                    region.start = (i64::from(region.start) + delta) as u32;
                }
                self.entry = next_entry;
                self.applied_remaps.push(*spec);
                Ok(RemapResult {
                    spec: *spec,
                    moved_regions: self.regions.len(),
                    moved_bytes,
                })
            }
            RemapSpec::Range {
                source,
                target_base,
            } => {
                let mut next_regions: Vec<Region> = Vec::with_capacity(self.regions.len());
                let mut moved_regions: usize = 0;
                let mut moved_bytes: u64 = 0;
                let mut next_entry = self.entry;
                let target_range_end = u64::from(target_base) + source.len();
                if target_range_end > 0x1_0000_0000 {
                    return Err(format!(
                        "remap 0x{:08x}..0x{:08x} -> 0x{target_base:08x} overflows 32-bit address space (end 0x{target_range_end:x})",
                        source.start, source.end
                    ));
                }
                let src_start = u64::from(source.start);
                let src_end = source.end;
                for region in &self.regions {
                    let r_start = u64::from(region.start);
                    let r_end = region.end();
                    if r_end <= src_start || r_start >= src_end {
                        next_regions.push(region.clone());
                        continue;
                    }
                    if r_start < src_start {
                        let prefix_len = (src_start - r_start) as usize;
                        next_regions.push(Region {
                            start: region.start,
                            data: region.data[..prefix_len].to_vec(),
                        });
                    }
                    let lo = r_start.max(src_start);
                    let hi = r_end.min(src_end);
                    let slice_start = (lo - r_start) as usize;
                    let slice_end = (hi - r_start) as usize;
                    let new_start = u64::from(target_base) + (lo - src_start);
                    let new_end = new_start + (hi - lo);
                    if new_end > 0x1_0000_0000 {
                        return Err(format!(
                            "remap 0x{:08x}..0x{:08x} -> 0x{target_base:08x} overflows 32-bit address space",
                            source.start, source.end
                        ));
                    }
                    moved_regions += 1;
                    moved_bytes += hi - lo;
                    next_regions.push(Region {
                        start: new_start as u32,
                        data: region.data[slice_start..slice_end].to_vec(),
                    });
                    if r_end > src_end {
                        let suffix_off = (src_end - r_start) as usize;
                        next_regions.push(Region {
                            start: src_end as u32,
                            data: region.data[suffix_off..].to_vec(),
                        });
                    }
                }
                if let Some(entry_addr) = next_entry {
                    let e = u64::from(entry_addr);
                    if e >= src_start && e < src_end {
                        next_entry = Some((u64::from(target_base) + (e - src_start)) as u32);
                    }
                }

                let merged = merge_regions(next_regions)
                    .map_err(|e| format!("remap produced invalid memory layout: {e}"))?;
                self.regions = merged;
                self.entry = next_entry;
                self.applied_remaps.push(*spec);
                Ok(RemapResult {
                    spec: *spec,
                    moved_regions,
                    moved_bytes,
                })
            }
        }
    }

    /// Pad each loaded region start down and end up to a power-of-two `alignment`
    /// boundary using `fill_byte`, coalescing regions that fall into the same page.
    pub fn apply_align(&mut self, alignment: u32, fill_byte: u8) -> Result<AlignResult, String> {
        if alignment == 0 || !alignment.is_power_of_two() {
            return Err(format!(
                "alignment {alignment} must be a non-zero power of two"
            ));
        }
        let regions_before = self.regions.len();
        if alignment == 1 || self.regions.is_empty() {
            return Ok(AlignResult {
                alignment,
                fill_byte,
                regions_before,
                regions_after: regions_before,
                padded_bytes: 0,
            });
        }

        let align_u64 = u64::from(alignment);
        let mask = align_u64 - 1;
        let mut spans: Vec<(u32, u64)> = Vec::with_capacity(self.regions.len());

        for region in &self.regions {
            let aligned_start = (u64::from(region.start) & !mask) as u32;
            let aligned_end = region
                .end()
                .checked_add(mask)
                .map(|v| v & !mask)
                .ok_or_else(|| {
                    format!(
                        "aligning region 0x{:08x}..0x{:08x} to {alignment} bytes overflows u64",
                        region.start,
                        region.end()
                    )
                })?;
            if aligned_end > 0x1_0000_0000 {
                return Err(format!(
                    "aligning region 0x{:08x}..0x{:08x} to {alignment} bytes overflows 32-bit address space (end 0x{aligned_end:x})",
                    region.start,
                    region.end()
                ));
            }
            if let Some(last) = spans.last_mut()
                && u64::from(aligned_start) <= last.1
            {
                last.1 = last.1.max(aligned_end);
                continue;
            }
            spans.push((aligned_start, aligned_end));
        }

        let total_aligned: u64 = spans.iter().try_fold(0u64, |acc, &(s, e)| {
            let span_len = e - u64::from(s);
            usize::try_from(span_len)
                .map_err(|_| "aligned span exceeds host address space".to_string())?;
            acc.checked_add(span_len).ok_or_else(|| {
                format!("aligned image size overflows u64 (limit: {DEFAULT_MAX_BIN_BYTES} bytes)")
            })
        })?;
        if total_aligned > DEFAULT_MAX_BIN_BYTES {
            return Err(format!(
                "aligned image size ({total_aligned} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes"
            ));
        }

        let bytes_before = self.total_bytes();
        let old_regions = std::mem::take(&mut self.regions);
        let mut old_iter = old_regions.into_iter().peekable();
        let mut aligned_regions = Vec::with_capacity(spans.len());

        for (span_start, span_end) in spans {
            if let Some(region) = old_iter.next_if(|r| r.start == span_start && r.end() == span_end)
            {
                aligned_regions.push(region);
                continue;
            }
            let span_start_u64 = u64::from(span_start);
            let span_len = (span_end - span_start_u64) as usize;
            let mut buf = vec![fill_byte; span_len];
            while let Some(region) = old_iter.next_if(|r| u64::from(r.start) < span_end) {
                let offset = (u64::from(region.start) - span_start_u64) as usize;
                buf[offset..offset + region.data.len()].copy_from_slice(&region.data);
            }
            aligned_regions.push(Region {
                start: span_start,
                data: buf,
            });
        }

        self.regions = aligned_regions;
        Ok(AlignResult {
            alignment,
            fill_byte,
            regions_before,
            regions_after: self.regions.len(),
            padded_bytes: total_aligned.saturating_sub(bytes_before),
        })
    }

    /// Validate and apply one or more explicit constant/header patches in order.
    ///
    /// Resolves any symbol-based targets against `elf_sources` and validates every
    /// patch target against empty payloads, 32-bit overflow, overlapping patch
    /// targets, and `output_window` before mutating the image.
    pub fn apply_patches(
        &mut self,
        elf_sources: &[ElfSource<'_>],
        patches: &[PatchBlockConfig],
        output_window: Option<AddressRange>,
    ) -> Result<Vec<PatchBlockResult>, String> {
        if patches.is_empty() {
            return Ok(Vec::new());
        }

        let resolved_symbols =
            resolve_target_symbols(elf_sources, patches.iter().map(|p| &p.target), "patch")?;

        let mut resolved_targets: Vec<(u32, AddressRange, String)> =
            Vec::with_capacity(patches.len());
        for patch in patches {
            if patch.bytes.is_empty() {
                return Err("patch payload must not be empty".to_string());
            }
            let width = patch.bytes.len() as u64;
            let target_addr =
                self.resolve_target_addr(&patch.target, &resolved_symbols, width, "patch")?;
            let target_end = u64::from(target_addr) + width;
            if target_end > 0x1_0000_0000 {
                return Err(format!(
                    "patch target 0x{target_addr:08x} ({} bytes) overflows 32-bit address space",
                    patch.bytes.len()
                ));
            }
            let target_label = format_target_label(&patch.target, target_addr, target_end);
            let target_range = AddressRange::new(target_addr, target_end)?;
            if let Some(window) = output_window
                && (u64::from(target_range.start) < u64::from(window.start)
                    || target_range.end > window.end)
            {
                return Err(format!(
                    "patch target {target_label} falls outside output --range 0x{:08x}..0x{:08x}",
                    window.start, window.end
                ));
            }
            resolved_targets.push((target_addr, target_range, target_label));
        }

        let mut order: Vec<usize> = (0..patches.len()).collect();
        order.sort_by_key(|&idx| (resolved_targets[idx].1.start, idx));
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if resolved_targets[a].1.overlaps(resolved_targets[b].1) {
                let (earlier, later) = if a < b { (a, b) } else { (b, a) };
                let prev_target = resolved_targets[earlier].1;
                let target_label = &resolved_targets[later].2;
                return Err(format!(
                    "patch target {target_label} overlaps another patch target 0x{:08x}..0x{:08x}",
                    prev_target.start, prev_target.end
                ));
            }
        }

        let sorted_writes: Vec<(u32, &[u8])> = order
            .iter()
            .map(|&idx| (resolved_targets[idx].0, patches[idx].bytes.as_slice()))
            .collect();
        self.write_sorted_non_overlapping_bytes(&sorted_writes)?;

        let mut results = Vec::with_capacity(patches.len());
        for (patch, (target_addr, _, _)) in patches.iter().zip(resolved_targets) {
            results.push(PatchBlockResult {
                target_addr,
                bytes_len: patch.bytes.len(),
                sha256: sha256(&patch.bytes),
            });
        }
        Ok(results)
    }

    /// Compute the FIPS 180-4 SHA-256 digest over `range`, substituting `fill_byte`
    /// for any unpopulated addresses without allocating the full range.
    #[must_use]
    pub fn compute_sha256_range(&self, range: AddressRange, fill_byte: u8) -> [u8; SHA256_LEN] {
        let mut hasher = Sha256::new();
        self.visit_range_bytes(range, fill_byte, |chunk| hasher.update(chunk));
        hasher.finalize()
    }

    /// Validate and compute one or more cryptographic hash blocks in order, writing
    /// each 32-byte digest into the image at its target address/symbol when configured.
    ///
    /// Sidecar output paths (`out_path`) are returned in [`HashBlockResult`] for the
    /// caller to persist, or written by callers after validation succeeds.
    pub fn apply_hash_blocks(
        &mut self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[HashBlockConfig],
        reserved_targets: &[AddressRange],
        output_window: Option<AddressRange>,
    ) -> Result<Vec<HashBlockResult>, String> {
        if blocks.is_empty() {
            return Ok(Vec::new());
        }

        let syms = resolve_target_symbols(
            elf_sources,
            blocks.iter().filter_map(|b| b.target.as_ref()),
            "hash",
        )?;
        let mut val = TargetValidation::new("hash", &syms, reserved_targets, output_window);
        let mut resolved_targets = Vec::with_capacity(blocks.len());
        let mut total_hash_bytes = 0u64;
        for block in blocks {
            enforce_range_byte_budget(block.range, &mut total_hash_bytes, "hash")?;
            if block.target.is_none() && block.out_path.is_none() {
                return Err(
                    "hash block requires at least one output target (addr, symbol, or out)"
                        .to_string(),
                );
            }
            let w = block.algo.digest_len() as u64;
            resolved_targets.push(
                block
                    .target
                    .as_ref()
                    .map(|t| self.validate_target(t, w, Some(block.range), &mut val))
                    .transpose()?,
            );
        }

        let mut results = Vec::with_capacity(blocks.len());
        for (block, target_addr) in blocks.iter().zip(resolved_targets) {
            let digest = match block.algo {
                HashAlgo::Sha256 => self.compute_sha256_range(block.range, block.fill_byte),
            };
            if let Some(addr) = target_addr {
                self.write_bytes(addr, &digest)?;
            }
            results.push(HashBlockResult {
                algo: block.algo,
                range: block.range,
                target_addr,
                out_path: block.out_path.clone(),
                digest,
            });
        }
        Ok(results)
    }

    /// Validate all signature targets, invoke each configured external signer
    /// directly without a shell, verify the returned signature length, and patch
    /// the signature bytes into the image.
    pub fn apply_sign_blocks(
        &mut self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[SignBlockConfig],
        reserved_targets: &[AddressRange],
        output_window: Option<AddressRange>,
    ) -> Result<Vec<SignBlockResult>, String> {
        if blocks.is_empty() {
            return Ok(Vec::new());
        }

        let syms =
            resolve_target_symbols(elf_sources, blocks.iter().map(|b| &b.target), "signature")?;
        let mut val = TargetValidation::new("signature", &syms, reserved_targets, output_window);
        let mut total_sign_bytes = 0u64;
        for block in blocks {
            enforce_range_byte_budget(block.range, &mut total_sign_bytes, "signature")?;
            if block.cmd.trim().is_empty() {
                return Err("signature block command must not be empty".to_string());
            }
            if block.sig_len == 0 {
                return Err("signature block expected length (sig_len) must be > 0".to_string());
            }
            let w = block.sig_len as u64;
            if w > DEFAULT_MAX_BIN_BYTES {
                return Err(format!(
                    "signature length {w} exceeds limit ({DEFAULT_MAX_BIN_BYTES} bytes)"
                ));
            }
            self.validate_target(&block.target, w, Some(block.range), &mut val)?;
        }

        let mut results = Vec::with_capacity(blocks.len());
        for (block, r) in blocks.iter().zip(val.batch) {
            let digest = self.compute_sha256_range(block.range, block.fill_byte);
            let raw_buf: Vec<u8>;
            let payload: &[u8] = match block.input_mode {
                SignInputMode::Digest => &digest,
                SignInputMode::Raw => {
                    raw_buf = self.read_range(block.range, block.fill_byte)?;
                    &raw_buf
                }
            };
            let sig_bytes = signer::invoke_external_signer(block, r.start, &digest, payload)?;
            let signature_sha256 = sha256(&sig_bytes);
            self.write_bytes(r.start, &sig_bytes)?;
            results.push(SignBlockResult {
                cmd: block.cmd.clone(),
                input_mode: block.input_mode,
                handoff: block.handoff,
                range: block.range,
                target_addr: r.start,
                sig_len: sig_bytes.len(),
                digest,
                signature_sha256,
            });
        }
        Ok(results)
    }

    /// Compare this image against `other` by physical address without mutating either image.
    pub fn diff(&self, other: &Self, opts: &DiffOptions) -> Result<DiffReport, String> {
        diff::diff_images(self, other, opts)
    }

    /// Verify one or more CRC-32 or CRC-16 blocks against stored image bytes without mutating.
    pub fn verify_crc_blocks(
        &self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[CrcBlockConfig],
    ) -> Result<Vec<CrcVerifyResult>, String> {
        verify::verify_crc_blocks(self, elf_sources, blocks)
    }

    /// Verify one or more SHA-256 hash blocks against embedded bytes and/or sidecar files.
    pub fn verify_hash_blocks(
        &self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[HashBlockConfig],
    ) -> Result<Vec<HashVerifyResult>, String> {
        verify::verify_hash_blocks(self, elf_sources, blocks)
    }

    /// Verify one or more external signature blocks via direct command execution (no shell).
    pub fn verify_sign_blocks(
        &self,
        elf_sources: &[ElfSource<'_>],
        blocks: &[VerifySignBlockConfig],
    ) -> Result<Vec<SignVerifyResult>, String> {
        verify::verify_sign_blocks(self, elf_sources, blocks)
    }

    fn validate_target(
        &self,
        target: &CrcTarget,
        width: u64,
        input_range: Option<AddressRange>,
        val: &mut TargetValidation<'_>,
    ) -> Result<u32, String> {
        let kind = val.kind;
        let addr = self.resolve_target_addr(target, val.symbols, width, kind)?;
        let end = u64::from(addr) + width;
        if end > 0x1_0000_0000 {
            return Err(format!(
                "{kind} target address 0x{addr:08x} ({width} bytes) overflows 32-bit address space"
            ));
        }
        let label = format_target_label(target, addr, end);
        let range = AddressRange::new(addr, end)?;
        if let Some(in_range) = input_range
            && in_range.overlaps(range)
        {
            return Err(format!(
                "{kind} target {label} overlaps {} input range 0x{:08x}..0x{:08x}",
                val.input_label, in_range.start, in_range.end
            ));
        }
        if let Some(w) = val.window
            && (u64::from(range.start) < u64::from(w.start) || range.end > w.end)
        {
            return Err(format!(
                "{kind} target {label} falls outside output --range 0x{:08x}..0x{:08x}",
                w.start, w.end
            ));
        }
        if let Some(r) = val.reserved.iter().find(|r| r.overlaps(range)) {
            return Err(format!(
                "{kind} target {label} overlaps existing target 0x{:08x}..0x{:08x}",
                r.start, r.end
            ));
        }
        if let Some(p) = val.batch.iter().find(|p| p.overlaps(range)) {
            return Err(format!(
                "{kind} target {label} overlaps another {kind} target 0x{:08x}..0x{:08x}",
                p.start, p.end
            ));
        }
        val.batch.push(range);
        Ok(addr)
    }

    /// Encode this image to Intel HEX (I32HEX).
    pub fn to_ihex(&self, opts: &IhexOptions) -> Result<String, String> {
        encode_ihex(self, opts)
    }

    /// Encode this image to Motorola S-Record (S19, S28, or S37).
    pub fn to_srec(&self, opts: &SrecOptions) -> Result<String, String> {
        encode_srec(self, opts)
    }

    /// Encode this image to raw binary (`.bin`).
    pub fn to_bin(&self, opts: &BinOptions) -> Result<Vec<u8>, String> {
        encode_bin(self, opts)
    }
}

struct TargetValidation<'a> {
    kind: &'static str,
    input_label: &'static str,
    symbols: &'a HashMap<&'a str, ResolvedLoadableSymbol>,
    reserved: &'a [AddressRange],
    window: Option<AddressRange>,
    batch: Vec<AddressRange>,
}

impl<'a> TargetValidation<'a> {
    fn new(
        kind: &'static str,
        symbols: &'a HashMap<&'a str, ResolvedLoadableSymbol>,
        reserved: &'a [AddressRange],
        window: Option<AddressRange>,
    ) -> Self {
        let input_label = if kind == "signature" { "signed" } else { kind };
        Self {
            kind,
            input_label,
            symbols,
            reserved,
            window,
            batch: Vec::new(),
        }
    }
}

fn resolve_target_symbols<'a>(
    elf_sources: &[ElfSource<'_>],
    targets: impl IntoIterator<Item = &'a CrcTarget>,
    kind: &str,
) -> Result<HashMap<&'a str, ResolvedLoadableSymbol>, String> {
    let mut seen = HashSet::new();
    let syms: Vec<&'a str> = targets
        .into_iter()
        .filter_map(|t| match t {
            CrcTarget::Symbol(s) if seen.insert(s.as_str()) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    resolve_symbols_across_elfs(elf_sources, &syms, kind)
}

fn enforce_range_byte_budget(
    range: AddressRange,
    total: &mut u64,
    kind: &str,
) -> Result<(), String> {
    let (len, limit) = (range.len(), DEFAULT_MAX_BIN_BYTES);
    if len > limit {
        return Err(format!(
            "{kind} range size {len} bytes (0x{:08x}..0x{:08x}) exceeds limit ({limit} bytes)",
            range.start, range.end
        ));
    }
    *total = total
        .checked_add(len)
        .ok_or_else(|| format!("cumulative {kind} range size overflows u64"))?;
    if *total > limit {
        return Err(format!(
            "cumulative {kind} range size ({total} bytes) exceeds limit ({limit} bytes)"
        ));
    }
    Ok(())
}

pub(crate) fn format_target_label(target: &CrcTarget, target_addr: u32, target_end: u64) -> String {
    match target {
        CrcTarget::Address(_) => format!("0x{target_addr:08x}..0x{target_end:08x}"),
        CrcTarget::Symbol(sym) => {
            format!("symbol '{sym}' (0x{target_addr:08x}..0x{target_end:08x})")
        }
    }
}

pub(crate) fn resolve_symbols_across_elfs<'a>(
    elf_sources: &[ElfSource<'_>],
    sym_names: &[&'a str],
    kind: &str,
) -> Result<HashMap<&'a str, ResolvedLoadableSymbol>, String> {
    if sym_names.is_empty() {
        return Ok(HashMap::new());
    }
    if elf_sources.is_empty() {
        return Err(format!(
            "{kind} target symbol '{}' cannot be resolved because no ELF32 input was loaded",
            sym_names[0]
        ));
    }

    let mut matches_per_sym: Vec<Vec<(&str, ResolvedLoadableSymbol)>> =
        vec![Vec::new(); sym_names.len()];
    for elf in elf_sources {
        let values = resolve_loadable_symbols_elf32(elf.bytes, sym_names)
            .map_err(|err| format!("{kind} target in '{}': {err}", elf.source))?;
        for (matches, value) in matches_per_sym.iter_mut().zip(values) {
            if let Some(sym_info) = value {
                matches.push((elf.source, sym_info));
            }
        }
    }

    let mut resolved = HashMap::with_capacity(sym_names.len());
    for (&sym, matches) in sym_names.iter().zip(matches_per_sym.iter_mut()) {
        match matches.as_slice() {
            [] => {
                return Err(format!(
                    "{kind} target symbol '{sym}' not found in ELF32 symbol table"
                ));
            }
            [(_, sym_info)] => {
                resolved.insert(sym, sym_info.clone());
            }
            _ => {
                matches.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.lma.cmp(&b.1.lma)));
                let details: Vec<String> = matches
                    .iter()
                    .map(|(src, sym_info)| format!("'{src}' (0x{:08x})", sym_info.lma))
                    .collect();
                return Err(format!(
                    "{kind} target symbol '{sym}' is ambiguous across multiple ELF32 inputs: {}",
                    details.join(", ")
                ));
            }
        }
    }
    Ok(resolved)
}

/// Sort regions by start address, merge adjacent regions, and reject conflicting overlaps.
pub(crate) fn merge_regions(regions: Vec<Region>) -> Result<Vec<Region>, String> {
    merge_regions_with_limit(regions, DEFAULT_MAX_BIN_BYTES)
}

fn merge_regions_with_limit(
    mut regions: Vec<Region>,
    max_bytes: u64,
) -> Result<Vec<Region>, String> {
    regions.retain(|r| !r.data.is_empty());
    regions.sort_by_key(|r| r.start);

    let mut total_bytes: u64 = 0;
    for region in &regions {
        total_bytes = total_bytes
            .checked_add(region.data.len() as u64)
            .ok_or_else(|| {
                format!("cumulative image size overflows u64 (limit: {max_bytes} bytes)")
            })?;
        if total_bytes > max_bytes {
            return Err(format!(
                "cumulative image size ({total_bytes} bytes) exceeds limit: {max_bytes} bytes"
            ));
        }
    }

    let mut merged: Vec<Region> = Vec::with_capacity(regions.len());
    for region in regions {
        let r_end = region.end();
        if r_end > 0x1_0000_0000 {
            return Err(format!(
                "region at 0x{:08x} ({} bytes) overflows 32-bit address space",
                region.start,
                region.data.len()
            ));
        }

        if let Some(prev) = merged.last_mut() {
            let prev_end = prev.end();
            let cur_start = u64::from(region.start);
            if cur_start < prev_end {
                return Err(format!(
                    "overlapping load segments at 0x{:08x} (previous ends at 0x{prev_end:08x})",
                    region.start
                ));
            }
            if cur_start == prev_end {
                prev.data.extend_from_slice(&region.data);
                continue;
            }
        }
        merged.push(region);
    }

    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_bmhd::{
        BMI_TC4XX_DEFAULT, RH850_OPBT_ORIGIN, Rh850OptionBytes, TC4XX_UCB_BMHD0_ORIG, Tc4xxBmhd,
    };
    use rustauto_elf::test_support::{
        Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SectionSpec, SymbolSpec,
    };
    use rustauto_elf::{EM_TRICORE, EM_V800, SHF_EXECINSTR};
    use std::process::Command;

    fn build_tricore_flash_elf_with_crc_slot() -> Vec<u8> {
        let code: Vec<u8> = (0u8..32).collect();
        let rodata = [0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE];
        let crc_slot = [0xFFu8; 4];
        let bmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000).to_bytes();

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(0x0008_0000)
            // Intentionally add segments out of address order to verify deterministic sorting.
            .add_phdr(ProgramHeaderSpec::load_bytes(TC4XX_UCB_BMHD0_ORIG, &bmhd))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_00FC, &crc_slot))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &rodata))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let mut ro_sec = SectionSpec::progbits(".rodata", &rodata);
        ro_sec.sh_addr = 0x8000_0040;
        ro_sec.sh_flags = SHF_ALLOC;
        b.add_section(ro_sec);
        let crc_idx = b.add_text_section(".crc", 0x8000_00FC, SHF_ALLOC, &crc_slot);
        b.add_symbol(SymbolSpec {
            name: "__app_crc32".to_string(),
            st_value: 0x8000_00FC,
            st_size: 4,
            st_info: (STB_GLOBAL << 4) | 1, // STB_GLOBAL | STT_OBJECT
            st_other: 0,
            st_shndx: crc_idx,
        });
        b.build()
    }

    fn build_tricore_flash_elf() -> Vec<u8> {
        let code: Vec<u8> = (0u8..32).collect();
        let rodata = [0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE];
        let bmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000).to_bytes();

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(0x0008_0000)
            // Intentionally add segments out of address order to verify deterministic sorting.
            .add_phdr(ProgramHeaderSpec::load_bytes(TC4XX_UCB_BMHD0_ORIG, &bmhd))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &rodata))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let mut ro_sec = SectionSpec::progbits(".rodata", &rodata);
        ro_sec.sh_addr = 0x8000_0040;
        ro_sec.sh_flags = SHF_ALLOC;
        b.add_section(ro_sec);
        b.build()
    }

    fn build_rh850_flash_elf() -> Vec<u8> {
        let code = [0x00, 0x00, 0x60, 0x00, 0x7F, 0x00, 0x01, 0x02];
        let opbt = Rh850OptionBytes::default_u2x().to_bytes();

        let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
        b.entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &code))
            .add_phdr(ProgramHeaderSpec::load_bytes(RH850_OPBT_ORIGIN, &opbt));
        b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        b.build()
    }

    #[test]
    fn tricore_elf_roundtrips_ihex_srec_and_bin_deterministically() {
        let elf = build_tricore_flash_elf();
        let img = FlashImage::from_elf32(&elf).unwrap();
        assert_eq!(img.arch_label(), "tricore");
        assert_eq!(img.entry(), Some(0x8000_0000));
        assert_eq!(img.regions().len(), 3);
        // Sorted by address despite reverse PT_LOAD order in ELF.
        assert_eq!(img.regions()[0].start, 0x8000_0000);
        assert_eq!(img.regions()[1].start, 0x8000_0040);
        assert_eq!(img.regions()[2].start, TC4XX_UCB_BMHD0_ORIG);

        let hex1 = img.to_ihex(&IhexOptions::default()).unwrap();
        let hex2 = img.to_ihex(&IhexOptions::default()).unwrap();
        assert_eq!(hex1, hex2);
        let decoded_hex = decode_ihex(&hex1).unwrap();
        assert_eq!(decoded_hex.regions, img.regions());
        assert_eq!(decoded_hex.start_address, Some(0x8000_0000));

        let srec1 = img.to_srec(&SrecOptions::default()).unwrap();
        let srec2 = img.to_srec(&SrecOptions::default()).unwrap();
        assert_eq!(srec1, srec2);
        assert!(srec1.starts_with("S0030000FC\n"));
        let decoded_srec = decode_srec(&srec1).unwrap();
        assert_eq!(decoded_srec.regions, img.regions());
        assert_eq!(decoded_srec.start_address, Some(0x8000_0000));

        // Sparse PFLASH + UCB exceeds default 256 MiB .bin safety limit.
        let err = img.to_bin(&BinOptions::default()).unwrap_err();
        assert!(err.contains("--range"), "{err}");

        // Clipping to PFLASH window produces exact contiguous .bin.
        let mut pflash = img.clone();
        pflash.apply_window(AddressRange::parse("0x80000000..0x80000100").unwrap());
        let bin = pflash.to_bin(&BinOptions::default()).unwrap();
        assert_eq!(bin.len(), 0x48);
        assert_eq!(&bin[0..32], &(0u8..32).collect::<Vec<_>>()[..]);
        assert!(bin[32..0x40].iter().all(|&b| b == 0x00));
        assert_eq!(
            &bin[0x40..0x48],
            &[0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE]
        );
    }

    #[test]
    fn rh850_elf_roundtrips_ihex_and_srec_variants() {
        let elf = build_rh850_flash_elf();
        let img = FlashImage::from_elf32(&elf).unwrap();
        assert_eq!(img.arch_label(), "rh850");
        assert_eq!(img.entry(), Some(0x0000_0000));
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].start, 0x0000_0000);
        assert_eq!(img.regions()[1].start, RH850_OPBT_ORIGIN);

        let hex = img.to_ihex(&IhexOptions::default()).unwrap();
        let decoded_hex = decode_ihex(&hex).unwrap();
        assert_eq!(decoded_hex.regions, img.regions());
        assert_eq!(decoded_hex.start_address, Some(0x0000_0000));

        let s37 = img.to_srec(&SrecOptions::default()).unwrap();
        let decoded_s37 = decode_srec(&s37).unwrap();
        assert_eq!(decoded_s37.regions, img.regions());
        assert_eq!(decoded_s37.start_address, Some(0x0000_0000));

        // S19/S28 reject OPBT at 0xFF32_0080, but succeed when windowed to Code Flash.
        assert!(
            img.to_srec(&SrecOptions {
                variant: SrecVariant::S19,
                record_width: 16,
            })
            .is_err()
        );
        let mut cflash = img.clone();
        cflash.apply_window(AddressRange::parse("0x00000000..0x00010000").unwrap());
        let s19 = cflash
            .to_srec(&SrecOptions {
                variant: SrecVariant::S19,
                record_width: 8,
            })
            .unwrap();
        assert!(s19.contains("\nS1"));
        assert!(s19.ends_with("S9030000FC\n"));
        assert_eq!(decode_srec(&s19).unwrap().regions, cflash.regions());

        let s28 = cflash
            .to_srec(&SrecOptions {
                variant: SrecVariant::S28,
                record_width: 8,
            })
            .unwrap();
        assert!(s28.contains("\nS2"));
        assert!(s28.ends_with("S804000000FB\n"));
        assert_eq!(decode_srec(&s28).unwrap().regions, cflash.regions());
    }

    #[test]
    fn gap_fill_and_application_crc32_at_symbol_and_address() {
        let elf = build_tricore_flash_elf_with_crc_slot();
        let mut img = FlashImage::from_elf32(&elf).unwrap();

        let window = AddressRange::parse("0x80000000..0x800000FC").unwrap();
        img.apply_gap_fill(window, 0xFF).unwrap();

        // Check that loaded code/rodata stayed intact and gaps became 0xFF.
        let filled = img.read_range(window, 0x00).unwrap();
        assert_eq!(filled.len(), 0xFC);
        assert_eq!(&filled[0..32], &(0u8..32).collect::<Vec<_>>()[..]);
        assert!(filled[32..0x40].iter().all(|&b| b == 0xFF));
        assert_eq!(
            &filled[0x40..0x48],
            &[0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE]
        );
        assert!(filled[0x48..0xFC].iter().all(|&b| b == 0xFF));

        let expected_crc = rustauto_bmhd::ieee802_3_crc32(&filled);
        let res = img
            .apply_crc32(
                &elf,
                &CrcConfig {
                    range: window,
                    target: CrcTarget::Symbol("__app_crc32".to_string()),
                    profile: Crc32Profile::Ieee,
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                },
            )
            .unwrap();
        assert_eq!(res.target_addr, 0x8000_00FC);
        assert_eq!(res.checksum, expected_crc);

        let stored = img
            .read_range(AddressRange::parse("0x800000FC..0x80000100").unwrap(), 0x00)
            .unwrap();
        assert_eq!(stored, expected_crc.to_le_bytes());

        // Reject overlapping CRC target inside CRC range.
        let err = img
            .apply_crc32(
                &elf,
                &CrcConfig {
                    range: window,
                    target: CrcTarget::Address(0x8000_00F8),
                    profile: Crc32Profile::Ieee,
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                },
            )
            .unwrap_err();
        assert!(err.contains("overlaps"), "{err}");

        // Streaming CRC-32 across a sparse 16 MiB window must match direct profile update.
        let mut sparse = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: b"head".to_vec(),
                },
                Region {
                    start: 0x80FF_FFF0,
                    data: b"tail".to_vec(),
                },
            ],
        )
        .unwrap();
        let big_range = AddressRange::parse("0x80000000..0x81000000").unwrap();
        let res_big = sparse
            .apply_crc32(
                &elf,
                &CrcConfig {
                    range: big_range,
                    target: CrcTarget::Address(0x8100_0000),
                    profile: Crc32Profile::AutosarP4,
                    endianness: CrcEndianness::Big,
                    fill_byte: 0xFF,
                },
            )
            .unwrap();
        let mut st = Crc32Profile::AutosarP4.init();
        st = Crc32Profile::AutosarP4.update(st, b"head");
        let ff = [0xFFu8; 4096];
        let mut rem = 0x00FF_FFECu64;
        while rem > 0 {
            let n = rem.min(ff.len() as u64) as usize;
            st = Crc32Profile::AutosarP4.update(st, &ff[..n]);
            rem -= n as u64;
        }
        st = Crc32Profile::AutosarP4.update(st, b"tail");
        st = Crc32Profile::AutosarP4.update(st, &[0xFFu8; 12]);
        assert_eq!(res_big.checksum, Crc32Profile::AutosarP4.finalize(st));
    }

    #[test]
    fn rejects_oversized_gap_fill_and_read_range() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xAA; 4],
            }],
        )
        .unwrap();
        let huge = AddressRange::parse("0x80000000..0xFFFF0000").unwrap();
        let gap_err = img.apply_gap_fill(huge, 0xFF).unwrap_err();
        assert!(gap_err.contains("limit:"), "{gap_err}");
        let read_err = img.read_range(huge, 0xFF).unwrap_err();
        assert!(read_err.contains("limit:"), "{read_err}");
    }

    #[test]
    fn ihex_splits_records_cleanly_at_64k_boundary() {
        let img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_FFF8),
            vec![Region {
                start: 0x8000_FFF8,
                data: (0u8..24).collect(),
            }],
        )
        .unwrap();
        let hex = img.to_ihex(&IhexOptions::default()).unwrap();
        // Must switch Extended Linear Address from 0x8000 to 0x8001 right at 0x8001_0000.
        assert!(hex.contains(":0200000480007A\n"), "{hex}");
        assert!(hex.contains(":02000004800179\n"), "{hex}");
        let decoded = decode_ihex(&hex).unwrap();
        assert_eq!(decoded.regions, img.regions());
    }

    #[test]
    fn matches_objcopy_decoded_bytes_when_available() {
        let objcopy = ["llvm-objcopy", "objcopy"]
            .into_iter()
            .find(|tool| Command::new(tool).arg("--version").output().is_ok());
        let Some(objcopy) = objcopy else {
            return;
        };

        // llvm-objcopy handles EM_TRICORE/EM_V800 directly; host GNU objcopy on x86_64
        // only supports generic ELF32/i386 machines without cross-binutils.
        let machine = if objcopy == "llvm-objcopy" {
            EM_TRICORE
        } else {
            3u16 // EM_386
        };

        // Build a minimal ELF32 with two Flash segments and matching PROGBITS sections.
        let seg1: Vec<u8> = (0u8..48).collect();
        let seg2 = [0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22, 0x33, 0x44];
        let mut b = Elf32Builder::new(ET_EXEC, machine);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &seg1))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0080, &seg2));
        b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &seg1);
        let mut ro = SectionSpec::progbits(".rodata", &seg2);
        ro.sh_addr = 0x8000_0080;
        ro.sh_flags = SHF_ALLOC;
        b.add_section(ro);
        let elf = b.build();

        let td = rustauto_targets::temp_fs::PrivateTempDir::new("rustauto-image-objcopy").unwrap();
        let elf_path = td.path().join("app.elf");
        let ref_hex = td.path().join("ref.hex");
        let ref_srec = td.path().join("ref.srec");
        let ref_bin = td.path().join("ref.bin");
        std::fs::write(&elf_path, &elf).unwrap();

        let st_hex = Command::new(objcopy)
            .args(["-O", "ihex"])
            .arg(&elf_path)
            .arg(&ref_hex)
            .status()
            .unwrap();
        assert!(st_hex.success(), "{objcopy} -O ihex failed");
        assert!(
            Command::new(objcopy)
                .args(["-O", "srec"])
                .arg(&elf_path)
                .arg(&ref_srec)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new(objcopy)
                .args(["-O", "binary"])
                .arg(&elf_path)
                .arg(&ref_bin)
                .status()
                .unwrap()
                .success()
        );

        let img = FlashImage::from_elf32(&elf).unwrap();
        let our_hex = decode_ihex(&img.to_ihex(&IhexOptions::default()).unwrap()).unwrap();
        let ref_hex_dec = decode_ihex(&std::fs::read_to_string(&ref_hex).unwrap()).unwrap();
        assert_eq!(our_hex.regions, ref_hex_dec.regions);

        let our_srec = decode_srec(&img.to_srec(&SrecOptions::default()).unwrap()).unwrap();
        let ref_srec_dec = decode_srec(&std::fs::read_to_string(&ref_srec).unwrap()).unwrap();
        assert_eq!(our_srec.regions, ref_srec_dec.regions);

        let our_bin = img.to_bin(&BinOptions::default()).unwrap();
        let ref_bin_bytes = std::fs::read(&ref_bin).unwrap();
        assert_eq!(our_bin, ref_bin_bytes);
    }

    #[test]
    fn rejects_aliased_pt_load_headers_exceeding_cumulative_limit() {
        let file_size: u32 = 128 * 1024;
        let num_phdrs: u16 = 2176; // 2176 * 128 KiB = 272 MiB > 256 MiB DEFAULT_MAX_BIN_BYTES
        let e_phoff: u32 = 52;
        let e_phentsize: u16 = 32;

        let mut elf = Vec::with_capacity(file_size as usize);
        // ELF32 little-endian header (52 bytes)
        elf.extend_from_slice(&[
            0x7F, b'E', b'L', b'F', // e_ident[0..4]
            1,    // ELFCLASS32
            1,    // ELFDATA2LSB
            1,    // EV_CURRENT
            0, 0, 0, 0, 0, 0, 0, 0, 0, // padding
        ]);
        elf.extend_from_slice(&ET_EXEC.to_le_bytes()); // e_type
        elf.extend_from_slice(&EM_TRICORE.to_le_bytes()); // e_machine
        elf.extend_from_slice(&1u32.to_le_bytes()); // e_version
        elf.extend_from_slice(&0x1000_0000u32.to_le_bytes()); // e_entry
        elf.extend_from_slice(&e_phoff.to_le_bytes()); // e_phoff
        elf.extend_from_slice(&0u32.to_le_bytes()); // e_shoff
        elf.extend_from_slice(&0u32.to_le_bytes()); // e_flags
        elf.extend_from_slice(&52u16.to_le_bytes()); // e_ehsize
        elf.extend_from_slice(&e_phentsize.to_le_bytes()); // e_phentsize
        elf.extend_from_slice(&num_phdrs.to_le_bytes()); // e_phnum
        elf.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
        elf.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
        elf.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx

        for i in 0..u32::from(num_phdrs) {
            let addr = 0x1000_0000u32 + i * 0x0003_0000;
            elf.extend_from_slice(&PT_LOAD.to_le_bytes()); // p_type
            elf.extend_from_slice(&0u32.to_le_bytes()); // p_offset (aliased)
            elf.extend_from_slice(&addr.to_le_bytes()); // p_vaddr
            elf.extend_from_slice(&addr.to_le_bytes()); // p_paddr
            elf.extend_from_slice(&file_size.to_le_bytes()); // p_filesz
            elf.extend_from_slice(&file_size.to_le_bytes()); // p_memsz
            elf.extend_from_slice(&4u32.to_le_bytes()); // p_flags (PF_R)
            elf.extend_from_slice(&4u32.to_le_bytes()); // p_align
        }
        assert!(elf.len() <= file_size as usize);
        elf.resize(file_size as usize, 0);

        let err = FlashImage::from_elf32(&elf).unwrap_err();
        assert!(err.contains("exceeds limit:"), "{err}");
    }

    #[test]
    fn merge_regions_enforces_cumulative_byte_limit() {
        let within = merge_regions_with_limit(
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0xAA; 6],
                },
                Region {
                    start: 0x8000_0006,
                    data: vec![0xBB; 6],
                },
            ],
            12,
        )
        .unwrap();
        assert_eq!(within.len(), 1);
        assert_eq!(within[0].data.len(), 12);

        let err = merge_regions_with_limit(
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0xAA; 8],
                },
                Region {
                    start: 0x8000_0008,
                    data: vec![0xBB; 5],
                },
            ],
            12,
        )
        .unwrap_err();
        assert!(err.contains("exceeds limit:"), "{err}");
    }

    #[test]
    fn merges_ihex_srec_elf_and_bin_deterministically_and_detects_overlaps() {
        let boot_img = FlashImage::from_regions(
            0,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xB0, 0x07, 0x10, 0xAD],
            }],
        )
        .unwrap();
        let boot_hex = boot_img.to_ihex(&IhexOptions::default()).unwrap();
        let boot_decoded = FlashImage::from_ihex(&boot_hex).unwrap();

        let app_elf_bytes = {
            let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            b.entry(0x8001_0000)
                .add_phdr(ProgramHeaderSpec::load_bytes(0x8001_0000, &[0xA1; 16]));
            b.add_text_section(".text", 0x8001_0000, SHF_ALLOC | SHF_EXECINSTR, &[0xA1; 16]);
            b.build()
        };
        let app_img = FlashImage::from_elf32(&app_elf_bytes).unwrap();

        let cal_img = FlashImage::from_bin(0x8002_0000, &[0xCA, 0x1B, 0x00, 0x01]).unwrap();

        let extra_srec = FlashImage::from_regions(
            0,
            Some(0x8002_0100),
            vec![Region {
                start: 0x8002_0100,
                data: vec![0x55, 0xAA],
            }],
        )
        .unwrap()
        .to_srec(&SrecOptions::default())
        .unwrap();
        let extra_img = FlashImage::from_srec(&extra_srec).unwrap();

        let merged_a = FlashImage::merge_named(vec![
            NamedImage {
                source: "boot.hex".to_string(),
                image: boot_decoded.clone(),
            },
            NamedImage {
                source: "app.elf".to_string(),
                image: app_img.clone(),
            },
            NamedImage {
                source: "cal.bin@0x80020000".to_string(),
                image: cal_img.clone(),
            },
            NamedImage {
                source: "extra.srec".to_string(),
                image: extra_img.clone(),
            },
        ])
        .unwrap();

        let merged_b = FlashImage::merge_named(vec![
            NamedImage {
                source: "extra.srec".to_string(),
                image: extra_img,
            },
            NamedImage {
                source: "cal.bin@0x80020000".to_string(),
                image: cal_img,
            },
            NamedImage {
                source: "app.elf".to_string(),
                image: app_img.clone(),
            },
            NamedImage {
                source: "boot.hex".to_string(),
                image: boot_decoded,
            },
        ])
        .unwrap();

        assert_eq!(merged_a, merged_b);
        assert_eq!(merged_a.arch_label(), "tricore");
        assert_eq!(merged_a.entry(), Some(0x8000_0000));
        assert_eq!(merged_a.regions().len(), 4);
        assert_eq!(
            merged_a.to_ihex(&IhexOptions::default()).unwrap(),
            merged_b.to_ihex(&IhexOptions::default()).unwrap()
        );
        assert_eq!(
            merged_a.to_srec(&SrecOptions::default()).unwrap(),
            merged_b.to_srec(&SrecOptions::default()).unwrap()
        );

        // Overlap detection reports both conflicting sources and exact overlap range.
        let overlapping_cal = FlashImage::from_bin(0x8001_0008, &[0xFF; 16]).unwrap();
        let err = FlashImage::merge_named(vec![
            NamedImage {
                source: "app.elf".to_string(),
                image: app_img,
            },
            NamedImage {
                source: "cal.bin@0x80010008".to_string(),
                image: overlapping_cal,
            },
        ])
        .unwrap_err();
        assert!(err.contains("0x80010008..0x80010010"), "{err}");
        assert!(err.contains("app.elf"), "{err}");
        assert!(err.contains("cal.bin@0x80010008"), "{err}");
    }

    #[test]
    fn apply_crc_blocks_handles_crc32_crc16_ambiguity_and_target_collisions() {
        let build_elf_with_sym = |addr: u32, sym_addr: u32| -> Vec<u8> {
            let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            b.entry(addr)
                .add_phdr(ProgramHeaderSpec::load_bytes(addr, b"123456789"))
                .add_phdr(ProgramHeaderSpec::load_bytes(sym_addr, &[0xFF; 4]));
            b.add_text_section(".text", addr, SHF_ALLOC | SHF_EXECINSTR, b"123456789");
            let crc_idx = b.add_text_section(".crc", sym_addr, SHF_ALLOC, &[0xFF; 4]);
            b.add_symbol(SymbolSpec {
                name: "__shared_crc".to_string(),
                st_value: sym_addr,
                st_size: 4,
                st_info: (STB_GLOBAL << 4) | 1,
                st_other: 0,
                st_shndx: crc_idx,
            });
            b.build()
        };

        let elf1 = build_elf_with_sym(0x8000_0000, 0x8000_0010);
        let elf2 = build_elf_with_sym(0x8001_0000, 0x8001_0010);

        let mut img = FlashImage::merge_named(vec![
            NamedImage {
                source: "boot.elf".to_string(),
                image: FlashImage::from_elf32(&elf1).unwrap(),
            },
            NamedImage {
                source: "app.elf".to_string(),
                image: FlashImage::from_elf32(&elf2).unwrap(),
            },
        ])
        .unwrap();

        // Ambiguous symbol across two ELF inputs fails explicitly.
        let ambig_err = img
            .apply_crc_blocks(
                &[
                    ElfSource {
                        source: "boot.elf",
                        bytes: &elf1,
                    },
                    ElfSource {
                        source: "app.elf",
                        bytes: &elf2,
                    },
                ],
                &[CrcBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                    target: CrcTarget::Symbol("__shared_crc".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap_err();
        assert!(ambig_err.contains("ambiguous"), "{ambig_err}");
        assert!(ambig_err.contains("boot.elf"), "{ambig_err}");
        assert!(ambig_err.contains("app.elf"), "{ambig_err}");

        // Overlapping CRC target ranges fail before mutating the image.
        let overlap_err = img
            .apply_crc_blocks(
                &[],
                &[
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Address(0x8000_0020),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80010000..0x80010009").unwrap(),
                        target: CrcTarget::Address(0x8000_0022),
                        profile: CrcProfile::Crc16(Crc16Profile::Ccitt),
                        endianness: CrcEndianness::Big,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(
            overlap_err.contains("overlaps another CRC target"),
            "{overlap_err}"
        );

        // Valid CRC-32 + CRC-16 blocks in one pass.
        let results = img
            .apply_crc_blocks(
                &[],
                &[
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Address(0x8000_0020),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80010000..0x80010009").unwrap(),
                        target: CrcTarget::Address(0x8001_0020),
                        profile: CrcProfile::Crc16(Crc16Profile::Ccitt),
                        endianness: CrcEndianness::Big,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].checksum, 0xCBF4_3926);
        assert_eq!(results[1].checksum, 0x29B1);
        assert_eq!(
            img.read_range(AddressRange::parse("0x80000020..0x80000024").unwrap(), 0)
                .unwrap(),
            0xCBF4_3926u32.to_le_bytes()
        );
        assert_eq!(
            img.read_range(AddressRange::parse("0x80010020..0x80010022").unwrap(), 0)
                .unwrap(),
            0x29B1u16.to_be_bytes()
        );
    }

    #[test]
    fn write_bytes_overwrites_in_region_in_place_without_reallocation() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0xAA; 64],
                },
                Region {
                    start: 0xFFFF_FFF0,
                    data: vec![0xBB; 16],
                },
            ],
        )
        .unwrap();

        let ptr0 = img.regions()[0].data.as_ptr();
        let cap0 = img.regions()[0].data.capacity();
        let ptr1 = img.regions()[1].data.as_ptr();
        let cap1 = img.regions()[1].data.capacity();

        // Start, middle, and end of first region.
        img.write_bytes(0x8000_0000, &[0x11, 0x22, 0x33, 0x44])
            .unwrap();
        img.write_bytes(0x8000_0010, &[0x55, 0x66, 0x77, 0x88])
            .unwrap();
        img.write_bytes(0x8000_003C, &[0x99, 0xAB, 0xCD, 0xEF])
            .unwrap();
        // End of 32-bit address space (0xFFFF_FFFC..0x1_0000_0000).
        img.write_bytes(0xFFFF_FFFC, &[0xDE, 0xAD, 0xBE, 0xEF])
            .unwrap();

        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].data.as_ptr(), ptr0);
        assert_eq!(img.regions()[0].data.capacity(), cap0);
        assert_eq!(img.regions()[1].data.as_ptr(), ptr1);
        assert_eq!(img.regions()[1].data.capacity(), cap1);
        assert_eq!(&img.regions()[0].data[0..4], &[0x11, 0x22, 0x33, 0x44]);
        assert_eq!(&img.regions()[0].data[16..20], &[0x55, 0x66, 0x77, 0x88]);
        assert_eq!(&img.regions()[0].data[60..64], &[0x99, 0xAB, 0xCD, 0xEF]);
        assert_eq!(&img.regions()[1].data[12..16], &[0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[test]
    fn write_bytes_falls_back_to_merge_for_gaps_and_boundary_spanning_writes() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0010,
                    data: vec![0x11; 8],
                },
                Region {
                    start: 0x8000_0020,
                    data: vec![0x22; 8],
                },
            ],
        )
        .unwrap();

        // Write completely inside an unmapped gap before the first region.
        img.write_bytes(0x8000_0000, &[0x01, 0x02, 0x03, 0x04])
            .unwrap();
        assert_eq!(img.regions().len(), 3);
        assert_eq!(img.regions()[0].start, 0x8000_0000);
        assert_eq!(img.regions()[0].data, vec![0x01, 0x02, 0x03, 0x04]);

        // Write spanning the boundary from region[1] across the gap into region[2].
        img.write_bytes(0x8000_0016, &[0xAA; 12]).unwrap();
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[1].start, 0x8000_0010);
        assert_eq!(img.regions()[1].data.len(), 0x18);
        assert_eq!(&img.regions()[1].data[0..6], &[0x11; 6]);
        assert_eq!(&img.regions()[1].data[6..18], &[0xAA; 12]);
        assert_eq!(&img.regions()[1].data[18..24], &[0x22; 6]);

        // 32-bit overflow error is preserved.
        let overflow_err = img
            .write_bytes(0xFFFF_FFFE, &[0x00, 0x01, 0x02])
            .unwrap_err();
        assert!(
            overflow_err.contains("overflows 32-bit address space"),
            "{overflow_err}"
        );
    }

    #[test]
    fn apply_crc_blocks_supports_chained_hierarchical_crc_blocks() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0x00; 32],
            }],
        )
        .unwrap();
        img.write_bytes(0x8000_0000, b"123456789").unwrap();

        let results = img
            .apply_crc_blocks(
                &[],
                &[
                    // Partition CRC covers 0x8000_0000..0x8000_0009, writes to 0x8000_0010..0x8000_0014.
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Address(0x8000_0010),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    // Master CRC covers 0x8000_0000..0x8000_0014 (including the partition CRC slot),
                    // writes to 0x8000_0018..0x8000_001C.
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000014").unwrap(),
                        target: CrcTarget::Address(0x8000_0018),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap();

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].checksum, 0xCBF4_3926);

        let mut expected_master_input = vec![0x00; 20];
        expected_master_input[0..9].copy_from_slice(b"123456789");
        expected_master_input[16..20].copy_from_slice(&0xCBF4_3926u32.to_le_bytes());
        let expected_master = Crc32Profile::Ieee.compute(&expected_master_input);
        assert_eq!(results[1].checksum, expected_master);
        assert_eq!(
            img.read_range(AddressRange::parse("0x80000018..0x8000001C").unwrap(), 0)
                .unwrap(),
            expected_master.to_le_bytes()
        );
    }

    #[test]
    fn apply_crc_blocks_batch_resolves_multi_elf_symbols_and_validates_before_mutating() {
        let build_elf = |addr: u32, payload: &[u8], syms: &[(&str, u32)]| -> Vec<u8> {
            let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            b.entry(addr)
                .add_phdr(ProgramHeaderSpec::load_bytes(addr, payload));
            let idx = b.add_text_section(".text", addr, SHF_ALLOC | SHF_EXECINSTR, payload);
            for &(name, val) in syms {
                b.add_symbol(SymbolSpec {
                    name: name.to_string(),
                    st_value: val,
                    st_size: 4,
                    st_info: (STB_GLOBAL << 4) | 1,
                    st_other: 0,
                    st_shndx: idx,
                });
            }
            b.build()
        };

        let mut p1 = vec![0x00u8; 32];
        p1[0..9].copy_from_slice(b"123456789");
        let mut p2 = vec![0x00u8; 32];
        p2[0..9].copy_from_slice(b"123456789");

        let elf1 = build_elf(
            0x8000_0000,
            &p1,
            &[("__crc_boot", 0x8000_0010), ("__ambig", 0x8000_0014)],
        );
        let elf2 = build_elf(
            0x8001_0000,
            &p2,
            &[("__crc_app", 0x8001_0010), ("__ambig", 0x8001_0014)],
        );

        let base_img = FlashImage::merge_named(vec![
            NamedImage {
                source: "boot.elf".to_string(),
                image: FlashImage::from_elf32(&elf1).unwrap(),
            },
            NamedImage {
                source: "app.elf".to_string(),
                image: FlashImage::from_elf32(&elf2).unwrap(),
            },
        ])
        .unwrap();

        let elf_sources = [
            ElfSource {
                source: "boot.elf",
                bytes: &elf1,
            },
            ElfSource {
                source: "app.elf",
                bytes: &elf2,
            },
        ];

        // 1. Missing ELF input error.
        let mut img = base_img.clone();
        let no_elf_err = img
            .apply_crc_blocks(
                &[],
                &[CrcBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                    target: CrcTarget::Symbol("__crc_boot".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap_err();
        assert_eq!(
            no_elf_err,
            "CRC target symbol '__crc_boot' cannot be resolved because no ELF32 input was loaded"
        );
        assert_eq!(img, base_img);

        // 2. Missing symbol error (no mutation of earlier valid block).
        let missing_err = img
            .apply_crc_blocks(
                &elf_sources,
                &[
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Symbol("__crc_boot".to_string()),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80010000..0x80010009").unwrap(),
                        target: CrcTarget::Symbol("__does_not_exist".to_string()),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap_err();
        assert_eq!(
            missing_err,
            "CRC target symbol '__does_not_exist' not found in ELF32 symbol table"
        );
        assert_eq!(img, base_img);

        // 3. Sorted multi-ELF ambiguity error (no mutation).
        let ambig_err = img
            .apply_crc_blocks(
                &elf_sources,
                &[CrcBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                    target: CrcTarget::Symbol("__ambig".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap_err();
        assert_eq!(
            ambig_err,
            "CRC target symbol '__ambig' is ambiguous across multiple ELF32 inputs: 'app.elf' (0x80010014), 'boot.elf' (0x80000014)"
        );
        assert_eq!(img, base_img);

        // 4. Duplicate symbol name across two blocks triggers cross-target overlap without mutating.
        let dup_err = img
            .apply_crc_blocks(
                &elf_sources,
                &[
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Symbol("__crc_boot".to_string()),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80010000..0x80010009").unwrap(),
                        target: CrcTarget::Symbol("__crc_boot".to_string()),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(dup_err.contains("overlaps another CRC target"), "{dup_err}");
        assert_eq!(img, base_img);

        // 5. Valid multi-ELF batch symbol resolution writes both CRCs in place.
        let results = img
            .apply_crc_blocks(
                &elf_sources,
                &[
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80000000..0x80000009").unwrap(),
                        target: CrcTarget::Symbol("__crc_boot".to_string()),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::parse("0x80010000..0x80010009").unwrap(),
                        target: CrcTarget::Symbol("__crc_app".to_string()),
                        profile: CrcProfile::Crc16(Crc16Profile::Ccitt),
                        endianness: CrcEndianness::Big,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].target_addr, 0x8000_0010);
        assert_eq!(results[0].checksum, 0xCBF4_3926);
        assert_eq!(results[1].target_addr, 0x8001_0010);
        assert_eq!(results[1].checksum, 0x29B1);
        assert_eq!(
            img.read_range(AddressRange::parse("0x80000010..0x80000014").unwrap(), 0)
                .unwrap(),
            0xCBF4_3926u32.to_le_bytes()
        );
        assert_eq!(
            img.read_range(AddressRange::parse("0x80010010..0x80010012").unwrap(), 0)
                .unwrap(),
            0x29B1u16.to_be_bytes()
        );
    }

    #[test]
    fn apply_crc_blocks_enforces_per_block_and_cumulative_byte_budget() {
        let base_img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0x01, 0x02, 0x03, 0x04],
            }],
        )
        .unwrap();

        // 1. Single CRC block exceeding 256 MiB by 1 byte fails fast without mutating the image.
        let mut img = base_img.clone();
        let over_limit_end = 0x8000_0000u64 + DEFAULT_MAX_BIN_BYTES + 1;
        let single_err = img
            .apply_crc_blocks(
                &[],
                &[CrcBlockConfig {
                    range: AddressRange::new(0x8000_0000, over_limit_end).unwrap(),
                    target: CrcTarget::Address(0xA000_0000),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap_err();
        assert!(
            single_err.contains(&DEFAULT_MAX_BIN_BYTES.to_string()),
            "{single_err}"
        );
        assert_eq!(img, base_img);

        // Also propagated through apply_crc32.
        let crc32_err = img
            .apply_crc32(
                &[],
                &CrcConfig {
                    range: AddressRange::new(0x8000_0000, over_limit_end).unwrap(),
                    target: CrcTarget::Address(0xA000_0000),
                    profile: Crc32Profile::Ieee,
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                },
            )
            .unwrap_err();
        assert!(
            crc32_err.contains(&DEFAULT_MAX_BIN_BYTES.to_string()),
            "{crc32_err}"
        );
        assert_eq!(img, base_img);

        // 2. Multiple smaller blocks whose cumulative sum exceeds 256 MiB fail without mutating.
        let half_plus_one = (DEFAULT_MAX_BIN_BYTES / 2) + 1;
        let cumulative_err = img
            .apply_crc_blocks(
                &[],
                &[
                    CrcBlockConfig {
                        range: AddressRange::new(0x8000_0000, 0x8000_0000u64 + half_plus_one)
                            .unwrap(),
                        target: CrcTarget::Address(0xA000_0000),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                    CrcBlockConfig {
                        range: AddressRange::new(0x8000_0000, 0x8000_0000u64 + half_plus_one)
                            .unwrap(),
                        target: CrcTarget::Address(0xA000_0004),
                        profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                        endianness: CrcEndianness::Little,
                        fill_byte: 0xFF,
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(
            cumulative_err.contains("cumulative CRC range size")
                && cumulative_err.contains(&DEFAULT_MAX_BIN_BYTES.to_string()),
            "{cumulative_err}"
        );
        assert_eq!(img, base_img);

        // 3. A valid block at the exact 256 MiB boundary succeeds.
        let exact_end = 0x8000_0000u64 + DEFAULT_MAX_BIN_BYTES;
        let results = img
            .apply_crc_blocks(
                &[],
                &[CrcBlockConfig {
                    range: AddressRange::new(0x8000_0000, exact_end).unwrap(),
                    target: CrcTarget::Address(0x9000_0000),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].range.len(), DEFAULT_MAX_BIN_BYTES);
        assert_eq!(results[0].target_addr, 0x9000_0000);
        assert_eq!(
            img.read_range(AddressRange::parse("0x90000000..0x90000004").unwrap(), 0)
                .unwrap(),
            results[0].checksum.to_le_bytes()
        );
    }
    #[test]
    fn remap_shifts_offset_and_range_and_rejects_overflow_and_overlap() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0x11, 0x22, 0x33, 0x44],
                },
                Region {
                    start: 0x8001_0000,
                    data: vec![0xAA, 0xBB],
                },
            ],
        )
        .unwrap();

        // Signed offset remap (+0x20000000) shifts both regions and entry.
        let res = img
            .apply_remap(&RemapSpec::parse("+0x20000000").unwrap())
            .unwrap();
        assert_eq!(res.moved_regions, 2);
        assert_eq!(res.moved_bytes, 6);
        assert_eq!(img.entry(), Some(0xA000_0000));
        assert_eq!(img.regions()[0].start, 0xA000_0000);
        assert_eq!(img.regions()[1].start, 0xA001_0000);

        // Range remap moves only the selected range.
        let res2 = img
            .apply_remap(&RemapSpec::parse("0xA0010000..0xA0010002->0xA0020000").unwrap())
            .unwrap();
        assert_eq!(res2.moved_regions, 1);
        assert_eq!(res2.moved_bytes, 2);
        assert_eq!(img.regions()[0].start, 0xA000_0000);
        assert_eq!(img.regions()[1].start, 0xA002_0000);

        // Reject 32-bit overflow without mutating image.
        let snapshot = img.clone();
        let err = img
            .apply_remap(&RemapSpec::parse("+0x60000000").unwrap())
            .unwrap_err();
        assert!(err.contains("outside 32-bit address space"), "{err}");
        assert_eq!(img, snapshot);

        // Reject underflow without mutating image.
        let err_under = img
            .apply_remap(&RemapSpec::parse("-0xB0000000").unwrap())
            .unwrap_err();
        assert!(
            err_under.contains("outside 32-bit address space"),
            "{err_under}"
        );
        assert_eq!(img, snapshot);

        // Reject overlap created by range remap without mutating image.
        let err_overlap = img
            .apply_remap(&RemapSpec::parse("0xA0020000..0xA0020002->0xA0000000").unwrap())
            .unwrap_err();
        assert!(err_overlap.contains("overlapping"), "{err_overlap}");
        assert_eq!(img, snapshot);
    }

    #[test]
    fn align_pads_region_boundaries_to_power_of_two_and_coalesces_shared_pages() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0010),
            vec![
                Region {
                    start: 0x8000_0010,
                    data: vec![0xDE, 0xAD],
                },
                Region {
                    start: 0x8000_0040,
                    data: vec![0xBE, 0xEF],
                },
                Region {
                    start: 0x8000_0204,
                    data: vec![0xCA, 0xFE],
                },
            ],
        )
        .unwrap();

        // Reject non-power-of-two alignments.
        assert!(img.apply_align(0, 0xFF).is_err());
        assert!(img.apply_align(24, 0xFF).is_err());

        // Align to 256-byte (0x100) flash pages with 0xFF fill.
        let res = img.apply_align(256, 0xFF).unwrap();
        assert_eq!(res.alignment, 256);
        assert_eq!(res.fill_byte, 0xFF);
        assert_eq!(res.regions_before, 3);
        assert_eq!(res.regions_after, 2);
        assert_eq!(res.padded_bytes, 512 - 6);
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].start, 0x8000_0000);
        assert_eq!(img.regions()[0].data.len(), 256);
        assert!(img.regions()[0].data[0..0x10].iter().all(|&b| b == 0xFF));
        assert_eq!(&img.regions()[0].data[0x10..0x12], &[0xDE, 0xAD]);
        assert_eq!(&img.regions()[0].data[0x40..0x42], &[0xBE, 0xEF]);
        assert_eq!(img.regions()[1].start, 0x8000_0200);
        assert_eq!(img.regions()[1].data.len(), 256);
        assert_eq!(&img.regions()[1].data[0x04..0x06], &[0xCA, 0xFE]);

        // Reject 32-bit overflow during align.
        let mut high = FlashImage::from_regions(
            EM_TRICORE,
            None,
            vec![Region {
                start: 0xFFFF_FFF0,
                data: vec![0x01; 16],
            }],
        )
        .unwrap();
        assert!(high.apply_align(256, 0xFF).is_ok()); // 0xFFFF_FF00..0x1_0000_0000 fits exactly!
        assert_eq!(high.regions()[0].start, 0xFFFF_FF00);
        assert_eq!(high.regions()[0].end(), 0x1_0000_0000);
    }

    #[test]
    fn patch_and_hash_validate_targets_symbols_overlaps_and_windows() {
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let code = [0x10u8; 32];
        let hash_slot = [0xFFu8; 32];
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &hash_slot));
        let idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let hash_idx = b.add_text_section(".hash", 0x8000_0040, SHF_ALLOC, &hash_slot);
        b.add_symbol(SymbolSpec {
            name: "__fw_version".to_string(),
            st_value: 0x8000_0008,
            st_size: 4,
            st_info: (STB_GLOBAL << 4) | 1,
            st_other: 0,
            st_shndx: idx,
        });
        b.add_symbol(SymbolSpec {
            name: "__fw_sha256".to_string(),
            st_value: 0x8000_0040,
            st_size: 32,
            st_info: (STB_GLOBAL << 4) | 1,
            st_other: 0,
            st_shndx: hash_idx,
        });
        let elf = b.build();
        let elf_sources = [ElfSource {
            source: "app.elf",
            bytes: &elf,
        }];

        let mut img = FlashImage::from_elf32(&elf).unwrap();

        // Overlapping patches are rejected before mutating image.
        let snap = img.clone();
        let err = img
            .apply_patches(
                &elf_sources,
                &[
                    PatchBlockConfig {
                        target: CrcTarget::Symbol("__fw_version".to_string()),
                        bytes: vec![1, 2, 3, 4],
                    },
                    PatchBlockConfig {
                        target: CrcTarget::Address(0x8000_000A),
                        bytes: vec![9, 9],
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(err.contains("overlaps"), "{err}");
        assert_eq!(img, snap);

        // Apply valid symbol-targeted patch.
        let patched = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("__fw_version".to_string()),
                    bytes: vec![0x01, 0x02, 0x03, 0x04],
                }],
                None,
            )
            .unwrap();
        assert_eq!(patched.len(), 1);
        assert_eq!(patched[0].target_addr, 0x8000_0008);
        assert_eq!(
            img.read_range(AddressRange::parse("0x80000008..0x8000000C").unwrap(), 0)
                .unwrap(),
            vec![0x01, 0x02, 0x03, 0x04]
        );

        // Hash target overlapping its own input range is rejected.
        let err_self = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: AddressRange::parse("0x80000000..0x80000060").unwrap(),
                    target: Some(CrcTarget::Symbol("__fw_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap_err();
        assert!(err_self.contains("overlaps hash input range"), "{err_self}");

        // Valid SHA-256 hash written to ELF symbol.
        let range = AddressRange::parse("0x80000000..0x80000040").unwrap();
        let expected_digest = sha256(&img.read_range(range, 0xFF).unwrap());
        let hashes = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range,
                    target: Some(CrcTarget::Symbol("__fw_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap();
        assert_eq!(hashes.len(), 1);
        assert_eq!(hashes[0].target_addr, Some(0x8000_0040));
        assert_eq!(hashes[0].digest, expected_digest);
        assert_eq!(
            img.read_range(AddressRange::parse("0x80000040..0x80000060").unwrap(), 0)
                .unwrap(),
            expected_digest
        );
    }

    #[test]
    fn apply_hash_and_sign_blocks_enforce_byte_budget() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xAA; 16],
            }],
        )
        .unwrap();
        let half_plus_one = DEFAULT_MAX_BIN_BYTES / 2 + 1;
        let big_r1 = AddressRange::new(0x8000_0000, 0x8000_0000 + half_plus_one).unwrap();
        let big_r2 = AddressRange::new(0x9000_0000, 0x9000_0000 + half_plus_one).unwrap();
        let huge = AddressRange::new(0x8000_0000, 0x8000_0000 + DEFAULT_MAX_BIN_BYTES + 1).unwrap();

        let err = img
            .apply_hash_blocks(
                &[],
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: huge,
                    target: None,
                    out_path: Some(std::path::PathBuf::from("out.sha256")),
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap_err();
        assert!(err.contains("hash range size"), "{err}");

        let err = img
            .apply_hash_blocks(
                &[],
                &[
                    HashBlockConfig {
                        algo: HashAlgo::Sha256,
                        range: big_r1,
                        target: None,
                        out_path: Some(std::path::PathBuf::from("a.sha256")),
                        fill_byte: 0xFF,
                    },
                    HashBlockConfig {
                        algo: HashAlgo::Sha256,
                        range: big_r2,
                        target: None,
                        out_path: Some(std::path::PathBuf::from("b.sha256")),
                        fill_byte: 0xFF,
                    },
                ],
                &[],
                None,
            )
            .unwrap_err();
        assert!(err.contains("cumulative hash range size"), "{err}");

        let err = img
            .apply_sign_blocks(
                &[],
                &[SignBlockConfig {
                    range: huge,
                    target: CrcTarget::Address(0xA000_0000),
                    cmd: "false".to_string(),
                    args: Vec::new(),
                    sig_len: 64,
                    input_mode: SignInputMode::Digest,
                    handoff: SignHandoff::Stdin,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap_err();
        assert!(err.contains("signature range size"), "{err}");

        let err = img
            .apply_sign_blocks(
                &[],
                &[
                    SignBlockConfig {
                        range: big_r1,
                        target: CrcTarget::Address(0xA000_0000),
                        cmd: "false".to_string(),
                        args: Vec::new(),
                        sig_len: 64,
                        input_mode: SignInputMode::Digest,
                        handoff: SignHandoff::Stdin,
                        fill_byte: 0xFF,
                    },
                    SignBlockConfig {
                        range: big_r2,
                        target: CrcTarget::Address(0xA000_0100),
                        cmd: "false".to_string(),
                        args: Vec::new(),
                        sig_len: 64,
                        input_mode: SignInputMode::Digest,
                        handoff: SignHandoff::Stdin,
                        fill_byte: 0xFF,
                    },
                ],
                &[],
                None,
            )
            .unwrap_err();
        assert!(err.contains("cumulative signature range size"), "{err}");
    }

    #[test]
    fn remap_history_is_atomic_and_excluded_from_partial_eq() {
        let mut remapped = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0x11, 0x22, 0x33, 0x44],
            }],
        )
        .unwrap();
        let offset = RemapSpec::Offset { delta: 0x2000_0000 };
        remapped.apply_remap(&offset).unwrap();
        assert_eq!(remapped.applied_remaps(), &[offset]);

        // Equivalent image constructed directly at 0xA000_0000 compares equal despite empty remap history.
        let direct = FlashImage::from_regions(
            EM_TRICORE,
            Some(0xA000_0000),
            vec![Region {
                start: 0xA000_0000,
                data: vec![0x11, 0x22, 0x33, 0x44],
            }],
        )
        .unwrap();
        assert_eq!(direct.applied_remaps(), &[]);
        assert_eq!(remapped, direct);

        // Failed remaps (overflow and underflow) do not mutate applied_remaps.
        assert!(
            remapped
                .apply_remap(&RemapSpec::Offset { delta: 0x7000_0000 })
                .is_err()
        );
        assert!(
            remapped
                .apply_remap(&RemapSpec::Offset {
                    delta: -0xB000_0000
                })
                .is_err()
        );
        assert_eq!(remapped.applied_remaps(), &[offset]);
        assert_eq!(remapped, direct);
    }

    #[test]
    fn remap_symbol_span_handles_offset_range_chained_and_straddling() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xAA; 16],
            }],
        )
        .unwrap();

        // Chained remaps: +0x20000000 followed by 0xA0010000..0xA0020000 -> 0xA0030000.
        img.apply_remap(&RemapSpec::parse("+0x20000000").unwrap())
            .unwrap();
        img.apply_remap(&RemapSpec::parse("0xA0010000..0xA0020000->0xA0030000").unwrap())
            .unwrap();

        // Wholly outside range remap (before source.start, including exact boundary touch).
        assert_eq!(img.remap_symbol_span(0x8000_0010, 4).unwrap(), 0xA000_0010);
        assert_eq!(img.remap_symbol_span(0x8000_FFFC, 4).unwrap(), 0xA000_FFFC);

        // Wholly inside range remap (start, interior, and exact end touch).
        assert_eq!(img.remap_symbol_span(0x8001_0000, 4).unwrap(), 0xA003_0000);
        assert_eq!(img.remap_symbol_span(0x8001_0040, 32).unwrap(), 0xA003_0040);
        assert_eq!(img.remap_symbol_span(0x8001_FFFC, 4).unwrap(), 0xA003_FFFC);

        // Wholly outside range remap (at/after source.end).
        assert_eq!(img.remap_symbol_span(0x8002_0000, 4).unwrap(), 0xA002_0000);

        // Straddling start boundary, end boundary, or enclosing source range must fail.
        let err_start = img.remap_symbol_span(0x8000_FFFE, 4).unwrap_err();
        assert!(err_start.contains("straddles remap range"), "{err_start}");

        let err_end = img.remap_symbol_span(0x8001_FFFE, 4).unwrap_err();
        assert!(err_end.contains("straddles remap range"), "{err_end}");

        let err_enclose = img.remap_symbol_span(0x8000_FF00, 0x1_0200).unwrap_err();
        assert!(
            err_enclose.contains("straddles remap range"),
            "{err_enclose}"
        );

        // Offset overflow and underflow are rejected.
        let err_overflow = img.remap_symbol_span(0xE000_0000, 4).unwrap_err();
        assert!(
            err_overflow.contains("outside 32-bit address space"),
            "{err_overflow}"
        );

        let mut neg = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xBB; 16],
            }],
        )
        .unwrap();
        neg.apply_remap(&RemapSpec::Offset {
            delta: -0x1000_0000,
        })
        .unwrap();
        let err_underflow = neg.remap_symbol_span(0x0000_1000, 4).unwrap_err();
        assert!(
            err_underflow.contains("outside 32-bit address space"),
            "{err_underflow}"
        );
    }

    #[test]
    fn remapped_symbol_targets_apply_validate_and_guard_overlaps_across_all_stages() {
        let code = [0x11u8; 0x100];
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        for (name, addr, size) in [
            ("__fw_version", 0x8000_0010u32, 4u32),
            ("__app_crc32", 0x8000_007C, 4),
            ("__app_sha256", 0x8000_0080, 32),
            ("__app_sig", 0x8000_00A0, 64),
            ("__straddle", 0x8000_007E, 4),
        ] {
            b.add_symbol(SymbolSpec {
                name: name.to_string(),
                st_value: addr,
                st_size: size,
                st_info: (STB_GLOBAL << 4) | 1,
                st_other: 0,
                st_shndx: idx,
            });
        }
        let elf = b.build();
        let elf_sources = [ElfSource {
            source: "app.elf",
            bytes: &elf,
        }];

        let mut img = FlashImage::from_elf32(&elf).unwrap();
        img.apply_remap(&RemapSpec::Offset { delta: 0x2000_0000 })
            .unwrap();
        let window = AddressRange::parse("0xA0000000..0xA0000100").unwrap();

        // 1. Patch at remapped symbol + explicit post-remap numeric address.
        let patches = img
            .apply_patches(
                &elf_sources,
                &[
                    PatchBlockConfig {
                        target: CrcTarget::Symbol("__fw_version".to_string()),
                        bytes: vec![0x01, 0x02, 0x03, 0x04],
                    },
                    PatchBlockConfig {
                        target: CrcTarget::Address(0xA000_0014),
                        bytes: vec![0xDE, 0xAD, 0xBE, 0xEF],
                    },
                ],
                Some(window),
            )
            .unwrap();
        assert_eq!(patches[0].target_addr, 0xA000_0010);
        assert_eq!(patches[1].target_addr, 0xA000_0014);
        assert_eq!(img.regions().len(), 1);
        assert_eq!(img.regions()[0].start, 0xA000_0000);

        // 2. Self-overlapping CRC against remapped symbol fails without mutating and names the symbol.
        let snap = img.clone();
        let err_crc_overlap = img
            .apply_crc_blocks(
                &elf_sources,
                &[CrcBlockConfig {
                    range: AddressRange::parse("0xA0000000..0xA0000080").unwrap(),
                    target: CrcTarget::Symbol("__app_crc32".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                Some(window),
            )
            .unwrap_err();
        assert!(
            err_crc_overlap.contains("__app_crc32")
                && err_crc_overlap.contains("0xa000007c..0xa0000080")
                && err_crc_overlap.contains("overlaps CRC input range"),
            "{err_crc_overlap}"
        );
        assert_eq!(img, snap);

        // 3. apply_crc32 also resolves remapped symbol targets.
        let crc_res = img
            .apply_crc32(
                &elf,
                &CrcConfig {
                    range: AddressRange::parse("0xA0000000..0xA000007C").unwrap(),
                    target: CrcTarget::Symbol("__app_crc32".to_string()),
                    profile: Crc32Profile::Ieee,
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                },
            )
            .unwrap();
        assert_eq!(crc_res.target_addr, 0xA000_007C);
        assert_eq!(img.regions().len(), 1);
        assert_eq!(
            img.read_range(AddressRange::parse("0xA000007C..0xA0000080").unwrap(), 0)
                .unwrap(),
            crc_res.checksum.to_le_bytes()
        );

        // 4. Hash self-overlap rejected with symbol name; valid hash writes to 0xA000_0080.
        let err_hash_overlap = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: AddressRange::parse("0xA0000000..0xA0000090").unwrap(),
                    target: Some(CrcTarget::Symbol("__app_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                Some(window),
            )
            .unwrap_err();
        assert!(
            err_hash_overlap.contains("__app_sha256")
                && err_hash_overlap.contains("0xa0000080..0xa00000a0")
                && err_hash_overlap.contains("overlaps hash input range"),
            "{err_hash_overlap}"
        );

        let hash_range = AddressRange::parse("0xA0000000..0xA0000080").unwrap();
        let expected_hash = sha256(&img.read_range(hash_range, 0xFF).unwrap());
        let hash_res = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: hash_range,
                    target: Some(CrcTarget::Symbol("__app_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[AddressRange::parse("0xA000007C..0xA0000080").unwrap()],
                Some(window),
            )
            .unwrap();
        assert_eq!(hash_res[0].target_addr, Some(0xA000_0080));
        assert_eq!(hash_res[0].digest, expected_hash);
        assert_eq!(img.regions().len(), 1);

        // 5. Sign self-overlap and out-of-window checks use remapped symbol span.
        let err_sign_overlap = img
            .apply_sign_blocks(
                &elf_sources,
                &[SignBlockConfig {
                    range: AddressRange::parse("0xA0000000..0xA00000C0").unwrap(),
                    target: CrcTarget::Symbol("__app_sig".to_string()),
                    cmd: "false".to_string(),
                    args: Vec::new(),
                    sig_len: 64,
                    input_mode: SignInputMode::Digest,
                    handoff: SignHandoff::Stdin,
                    fill_byte: 0xFF,
                }],
                &[],
                Some(window),
            )
            .unwrap_err();
        assert!(
            err_sign_overlap.contains("__app_sig")
                && err_sign_overlap.contains("0xa00000a0..0xa00000e0")
                && err_sign_overlap.contains("overlaps signed input range"),
            "{err_sign_overlap}"
        );

        let tight_window = AddressRange::parse("0xA0000000..0xA00000C0").unwrap();
        let err_sign_window = img
            .apply_sign_blocks(
                &elf_sources,
                &[SignBlockConfig {
                    range: AddressRange::parse("0xA0000000..0xA00000A0").unwrap(),
                    target: CrcTarget::Symbol("__app_sig".to_string()),
                    cmd: "false".to_string(),
                    args: Vec::new(),
                    sig_len: 64,
                    input_mode: SignInputMode::Digest,
                    handoff: SignHandoff::Stdin,
                    fill_byte: 0xFF,
                }],
                &[],
                Some(tight_window),
            )
            .unwrap_err();
        assert!(
            err_sign_window.contains("__app_sig")
                && err_sign_window.contains("0xa00000a0..0xa00000e0")
                && err_sign_window.contains("falls outside output --range"),
            "{err_sign_window}"
        );

        // 6. Chained range remap relocates wholly-inside symbols and rejects straddling ones.
        img.apply_remap(&RemapSpec::parse("0xA0000080..0xA0000100->0xA0020080").unwrap())
            .unwrap();
        let err_straddle = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("__straddle".to_string()),
                    bytes: vec![0xAA; 4],
                }],
                None,
            )
            .unwrap_err();
        assert!(
            err_straddle.contains("__straddle") && err_straddle.contains("straddles remap range"),
            "{err_straddle}"
        );

        let relocated_hash = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: AddressRange::parse("0xA0000000..0xA0000080").unwrap(),
                    target: Some(CrcTarget::Symbol("__app_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap();
        assert_eq!(relocated_hash[0].target_addr, Some(0xA002_0080));
    }

    #[test]
    fn rh850_zero_entry_relocates_under_offset_and_range_remaps() {
        let code = [0x00, 0x00, 0x60, 0x00, 0x7F, 0x00, 0x01, 0x02];
        let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
        b.entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &code));
        b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let elf = b.build();

        // 1. Offset remap shifts Some(0x0000_0000) to Bank B and emits 05 + S7 for Bank B.
        let mut offset_img = FlashImage::from_elf32(&elf).unwrap();
        assert_eq!(offset_img.entry(), Some(0x0000_0000));
        offset_img
            .apply_remap(&RemapSpec::Offset { delta: 0x0020_0000 })
            .unwrap();
        assert_eq!(offset_img.entry(), Some(0x0020_0000));
        assert_eq!(offset_img.regions()[0].start, 0x0020_0000);

        let offset_hex = offset_img.to_ihex(&IhexOptions::default()).unwrap();
        assert_eq!(
            decode_ihex(&offset_hex).unwrap().start_address,
            Some(0x0020_0000)
        );
        let offset_srec = offset_img.to_srec(&SrecOptions::default()).unwrap();
        assert_eq!(
            decode_srec(&offset_srec).unwrap().start_address,
            Some(0x0020_0000)
        );

        // 2. Range remap covering 0x0000_0000 shifts Some(0x0000_0000) to Bank B and emits 05 + S7.
        let mut range_img = FlashImage::from_elf32(&elf).unwrap();
        range_img
            .apply_remap(&RemapSpec::parse("0x00000000..0x00100000->0x00400000").unwrap())
            .unwrap();
        assert_eq!(range_img.entry(), Some(0x0040_0000));
        assert_eq!(range_img.regions()[0].start, 0x0040_0000);

        let range_hex = range_img.to_ihex(&IhexOptions::default()).unwrap();
        assert_eq!(
            decode_ihex(&range_hex).unwrap().start_address,
            Some(0x0040_0000)
        );
        let range_srec = range_img.to_srec(&SrecOptions::default()).unwrap();
        assert_eq!(
            decode_srec(&range_srec).unwrap().start_address,
            Some(0x0040_0000)
        );

        // 3. Offset remap that pushes a present entry outside 32-bit address space returns an error
        //    without mutating the image, even when all regions remain in range.
        let mut underflow_img = FlashImage::from_regions(
            EM_V800,
            Some(0x0000_0000),
            vec![Region {
                start: 0x0010_0000,
                data: vec![0xAA; 8],
            }],
        )
        .unwrap();
        let snapshot = underflow_img.clone();
        let err = underflow_img
            .apply_remap(&RemapSpec::Offset { delta: -0x1000 })
            .unwrap_err();
        assert!(
            err.contains("entry 0x00000000") && err.contains("outside 32-bit address space"),
            "{err}"
        );
        assert_eq!(underflow_img, snapshot);
    }

    #[test]
    fn rh850_merge_named_preserves_zero_entry_over_nonzero_application() {
        let boot_elf = {
            let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
            b.entry(0x0000_0000)
                .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0xB0; 8]));
            b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &[0xB0; 8]);
            b.build()
        };
        let app_elf = {
            let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
            b.entry(0x0001_0000)
                .add_phdr(ProgramHeaderSpec::load_bytes(0x0001_0000, &[0xA1; 16]));
            b.add_text_section(".text", 0x0001_0000, SHF_ALLOC | SHF_EXECINSTR, &[0xA1; 16]);
            b.build()
        };

        let boot_img = FlashImage::from_elf32(&boot_elf).unwrap();
        let app_img = FlashImage::from_elf32(&app_elf).unwrap();
        let cal_img = FlashImage::from_bin(0x0002_0000, &[0xCA, 0x1B]).unwrap();
        assert_eq!(cal_img.entry(), None);

        let merged_boot_first = FlashImage::merge_named(vec![
            NamedImage {
                source: "boot.elf".to_string(),
                image: boot_img.clone(),
            },
            NamedImage {
                source: "app.elf".to_string(),
                image: app_img.clone(),
            },
            NamedImage {
                source: "cal.bin@0x00020000".to_string(),
                image: cal_img.clone(),
            },
        ])
        .unwrap();
        let merged_app_first = FlashImage::merge_named(vec![
            NamedImage {
                source: "app.elf".to_string(),
                image: app_img,
            },
            NamedImage {
                source: "cal.bin@0x00020000".to_string(),
                image: cal_img.clone(),
            },
            NamedImage {
                source: "boot.elf".to_string(),
                image: boot_img,
            },
        ])
        .unwrap();

        assert_eq!(merged_boot_first, merged_app_first);
        assert_eq!(merged_boot_first.entry(), Some(0x0000_0000));

        // Merging only raw binaries keeps entry as None.
        let merged_bins = FlashImage::merge_named(vec![NamedImage {
            source: "cal.bin@0x00020000".to_string(),
            image: cal_img,
        }])
        .unwrap();
        assert_eq!(merged_bins.entry(), None);
    }

    fn build_relocated_data_elf(data_vaddr: u32, data_lma: u32) -> Vec<u8> {
        use rustauto_elf::test_support::SegmentPayload;
        use rustauto_elf::{PF_R, PF_W, SHF_WRITE, SHN_UNDEF};

        let code = [0xAAu8; 0x40];
        let data = [0x55u8; 0x100];
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
            .add_phdr(ProgramHeaderSpec {
                p_type: PT_LOAD,
                p_offset: None,
                p_vaddr: data_vaddr,
                p_paddr: data_lma,
                p_filesz: data.len() as u32,
                p_memsz: 0x200, // 0x100 .data + 0x100 .bss tail
                p_flags: PF_R | PF_W,
                p_align: 4,
                payload: SegmentPayload::Bytes(data.to_vec()),
            });

        b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let data_idx = b.add_text_section(".data", data_vaddr, SHF_ALLOC | SHF_WRITE, &data);
        // Elf32Builder emits: [0: NULL, 1: .text, 2: .data, 3: .symtab, 4: .strtab, 5: .shstrtab, 6..: extra sections]
        b.add_section(SectionSpec::nobits(
            ".bss",
            SHF_ALLOC | SHF_WRITE,
            data_vaddr + 0x100,
            0x100,
        ));
        let bss_idx: u16 = 6;
        b.add_section(SectionSpec::progbits(".comment", b"RustAuto"));
        let comment_idx: u16 = 7;

        for (name, vma, size, shndx) in [
            ("g_cal_patch", data_vaddr + 0x10, 4u32, data_idx),
            ("g_cal_crc32", data_vaddr + 0x20, 4, data_idx),
            ("g_cal_sha256", data_vaddr + 0x40, 32, data_idx),
            ("g_cal_sig", data_vaddr + 0x80, 64, data_idx),
            ("g_straddle_unsized", data_vaddr + 0xFE, 0, data_idx),
            ("g_past_filesz", data_vaddr + 0x104, 4, data_idx),
            ("g_bss_var", data_vaddr + 0x110, 4, bss_idx),
            ("g_comment_sym", 0, 4, comment_idx),
            ("g_undef_sym", 0, 0, SHN_UNDEF),
        ] {
            b.add_symbol(SymbolSpec {
                name: name.to_string(),
                st_value: vma,
                st_size: size,
                st_info: (STB_GLOBAL << 4) | 1,
                st_other: 0,
                st_shndx: shndx,
            });
        }
        b.build()
    }

    #[test]
    fn relocated_data_symbol_resolves_to_lma_across_patch_crc_hash_sign_and_remap() {
        let elf = build_relocated_data_elf(0x7000_0000, 0x8000_1000);
        let elf_sources = [ElfSource {
            source: "ecu.elf",
            bytes: &elf,
        }];

        let mut img = FlashImage::from_elf32(&elf).unwrap();
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].start, 0x8000_0000);
        assert_eq!(img.regions()[1].start, 0x8000_1000);

        // 1. Patch relocated symbol -> writes to LMA 0x8000_1010, adds zero RAM regions.
        let patch_res = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("g_cal_patch".to_string()),
                    bytes: vec![0xDE, 0xAD, 0xBE, 0xEF],
                }],
                None,
            )
            .unwrap();
        assert_eq!(patch_res[0].target_addr, 0x8000_1010);
        assert_eq!(img.regions().len(), 2);
        assert_eq!(
            &img.regions()[1].data[0x10..0x14],
            &[0xDE, 0xAD, 0xBE, 0xEF]
        );

        // 2. CRC over .text -> writes to LMA 0x8000_1020.
        let crc_res = img
            .apply_crc_blocks(
                &elf_sources,
                &[CrcBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000040").unwrap(),
                    target: CrcTarget::Symbol("g_cal_crc32".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap();
        assert_eq!(crc_res[0].target_addr, 0x8000_1020);
        assert_eq!(img.regions().len(), 2);
        let expected_crc = rustauto_bmhd::ieee802_3_crc32(&[0xAAu8; 0x40]);
        assert_eq!(
            &img.regions()[1].data[0x20..0x24],
            &expected_crc.to_le_bytes()
        );

        // 3. Hash over .text -> writes to LMA 0x8000_1040.
        let hash_res = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: AddressRange::parse("0x80000000..0x80000040").unwrap(),
                    target: Some(CrcTarget::Symbol("g_cal_sha256".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap();
        assert_eq!(hash_res[0].target_addr, Some(0x8000_1040));
        assert_eq!(img.regions().len(), 2);
        let expected_hash = sha256(&[0xAAu8; 0x40]);
        assert_eq!(&img.regions()[1].data[0x40..0x60], &expected_hash);

        // 4. Sign over .text -> writes to LMA 0x8000_1080.
        let sign_res = img
            .apply_sign_blocks(
                &elf_sources,
                &[SignBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000040").unwrap(),
                    target: CrcTarget::Symbol("g_cal_sig".to_string()),
                    cmd: "python3".to_string(),
                    args: vec![
                        "-c".to_string(),
                        "import sys; sys.stdin.buffer.read(); sys.stdout.buffer.write(bytes([0xC3]) * 64)".to_string(),
                    ],
                    sig_len: 64,
                    input_mode: SignInputMode::Digest,
                    handoff: SignHandoff::Stdin,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap();
        assert_eq!(sign_res[0].target_addr, 0x8000_1080);
        assert_eq!(img.regions().len(), 2);
        assert_eq!(&img.regions()[1].data[0x80..0xC0], &[0xC3u8; 64]);

        // Zero RAM regions injected.
        assert!(img.regions().iter().all(|r| r.start >= 0x8000_0000));

        // 5. Remaps run on physical LMA (0x8000_1010 -> 0xA000_1010), not runtime VMA.
        img.apply_remap(&RemapSpec::Offset { delta: 0x2000_0000 })
            .unwrap();
        let remapped_patch = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("g_cal_patch".to_string()),
                    bytes: vec![0x01, 0x02, 0x03, 0x04],
                }],
                None,
            )
            .unwrap();
        assert_eq!(remapped_patch[0].target_addr, 0xA000_1010);
        assert_eq!(img.regions().len(), 2);
        assert_eq!(
            &img.regions()[1].data[0x10..0x14],
            &[0x01, 0x02, 0x03, 0x04]
        );
    }

    #[test]
    fn rejects_bss_noload_undef_and_p_filesz_straddling_symbols_without_mutating() {
        let elf = build_relocated_data_elf(0x7000_0000, 0x8000_1000);
        let elf_sources = [ElfSource {
            source: "ecu.elf",
            bytes: &elf,
        }];
        let mut img = FlashImage::from_elf32(&elf).unwrap();
        let snap = img.clone();

        // 1. SHT_NOBITS (.bss) symbol rejected.
        let bss_err = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("g_bss_var".to_string()),
                    bytes: vec![1, 2, 3, 4],
                }],
                None,
            )
            .unwrap_err();
        assert!(
            bss_err.contains("patch")
                && bss_err.contains("g_bss_var")
                && bss_err.contains("SHT_NOBITS"),
            "{bss_err}"
        );
        assert_eq!(img, snap);

        // 2. Non-SHF_ALLOC (.comment) symbol rejected.
        let comment_err = img
            .apply_crc_blocks(
                &elf_sources,
                &[CrcBlockConfig {
                    range: AddressRange::parse("0x80000000..0x80000040").unwrap(),
                    target: CrcTarget::Symbol("g_comment_sym".to_string()),
                    profile: CrcProfile::Crc32(Crc32Profile::Ieee),
                    endianness: CrcEndianness::Little,
                    fill_byte: 0xFF,
                }],
                None,
            )
            .unwrap_err();
        assert!(
            comment_err.contains("CRC")
                && comment_err.contains("g_comment_sym")
                && comment_err.contains("non-SHF_ALLOC"),
            "{comment_err}"
        );
        assert_eq!(img, snap);

        // 3. Symbol outside p_vaddr..p_vaddr + p_filesz rejected.
        let past_err = img
            .apply_hash_blocks(
                &elf_sources,
                &[HashBlockConfig {
                    algo: HashAlgo::Sha256,
                    range: AddressRange::parse("0x80000000..0x80000040").unwrap(),
                    target: Some(CrcTarget::Symbol("g_past_filesz".to_string())),
                    out_path: None,
                    fill_byte: 0xFF,
                }],
                &[],
                None,
            )
            .unwrap_err();
        assert!(
            past_err.contains("hash")
                && past_err.contains("g_past_filesz")
                && past_err.contains("PT_LOAD"),
            "{past_err}"
        );
        assert_eq!(img, snap);

        // 4. Write span straddling the end of p_filesz rejected before any mutation.
        let straddle_err = img
            .apply_patches(
                &elf_sources,
                &[
                    PatchBlockConfig {
                        target: CrcTarget::Symbol("g_cal_patch".to_string()),
                        bytes: vec![0x99; 4],
                    },
                    PatchBlockConfig {
                        target: CrcTarget::Symbol("g_straddle_unsized".to_string()),
                        bytes: vec![1, 2, 3, 4],
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(
            straddle_err.contains("patch")
                && straddle_err.contains("g_straddle_unsized")
                && straddle_err.contains("p_filesz"),
            "{straddle_err}"
        );
        assert_eq!(img, snap);

        // 5. Undefined (SHN_UNDEF) symbol returns not-found error without mutating.
        let undef_err = img
            .apply_patches(
                &elf_sources,
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("g_undef_sym".to_string()),
                    bytes: vec![1, 2, 3, 4],
                }],
                None,
            )
            .unwrap_err();
        assert!(
            undef_err.contains("patch")
                && undef_err.contains("g_undef_sym")
                && undef_err.contains("not found"),
            "{undef_err}"
        );
        assert_eq!(img, snap);
    }

    #[test]
    fn sidecar_elf32_resolves_relocated_symbols_for_ihex_and_srec_images() {
        let elf = build_relocated_data_elf(0x7000_0000, 0x8000_1000);
        let elf_sources = [ElfSource {
            source: "sidecar.elf",
            bytes: &elf,
        }];
        let base = FlashImage::from_elf32(&elf).unwrap();
        let ihex = base.to_ihex(&IhexOptions::default()).unwrap();
        let srec = base.to_srec(&SrecOptions::default()).unwrap();

        for mut img in [
            FlashImage::from_ihex(&ihex).unwrap(),
            FlashImage::from_srec(&srec).unwrap(),
        ] {
            let patch = img
                .apply_patches(
                    &elf_sources,
                    &[PatchBlockConfig {
                        target: CrcTarget::Symbol("g_cal_patch".to_string()),
                        bytes: vec![0x42, 0x43, 0x44, 0x45],
                    }],
                    None,
                )
                .unwrap();
            assert_eq!(patch[0].target_addr, 0x8000_1010);
            assert_eq!(img.regions().len(), 2);
            assert_eq!(
                img.read_range(AddressRange::parse("0x80001010..0x80001014").unwrap(), 0)
                    .unwrap(),
                vec![0x42, 0x43, 0x44, 0x45]
            );
        }
    }

    #[test]
    fn multi_elf_ambiguity_reports_physical_lmas_for_relocated_symbols() {
        let elf_a = build_relocated_data_elf(0x7000_0000, 0x8000_1000);
        let elf_b = build_relocated_data_elf(0x7000_0000, 0x8002_1000);
        let mut img = FlashImage::from_elf32(&elf_a).unwrap();

        let err = img
            .apply_patches(
                &[
                    ElfSource {
                        source: "slot_b.elf",
                        bytes: &elf_b,
                    },
                    ElfSource {
                        source: "slot_a.elf",
                        bytes: &elf_a,
                    },
                ],
                &[PatchBlockConfig {
                    target: CrcTarget::Symbol("g_cal_patch".to_string()),
                    bytes: vec![1, 2, 3, 4],
                }],
                None,
            )
            .unwrap_err();
        assert!(
            err.contains("ambiguous")
                && err.contains("'slot_a.elf' (0x80001010), 'slot_b.elf' (0x80021010)"),
            "{err}"
        );
    }

    #[test]
    fn align_multi_span_preserves_already_aligned_and_is_atomic_on_errors() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                // Already aligned to 256 bytes: should be moved without reallocation.
                Region {
                    start: 0x8000_0000,
                    data: vec![0xAA; 256],
                },
                // Two regions in the same 256-byte page (0x8000_0200..0x8000_0300).
                Region {
                    start: 0x8000_0210,
                    data: vec![0x11; 8],
                },
                Region {
                    start: 0x8000_02E0,
                    data: vec![0x22; 16],
                },
                // Region straddling a page boundary (0x8000_04F0..0x8000_0510 -> 0x8000_0400..0x8000_0600).
                Region {
                    start: 0x8000_04F0,
                    data: vec![0x33; 32],
                },
                // Adjacent aligned page coalesces with the previous span (0x8000_0604 -> 0x8000_0600..0x8000_0700).
                Region {
                    start: 0x8000_0604,
                    data: vec![0x44; 4],
                },
            ],
        )
        .unwrap();

        let aligned_ptr = img.regions()[0].data.as_ptr();
        let res = img.apply_align(256, 0xEE).unwrap();
        assert_eq!(res.regions_before, 5);
        assert_eq!(res.regions_after, 3);
        assert_eq!(
            res.padded_bytes,
            (256 + 256 + 768) - (256 + 8 + 16 + 32 + 4)
        );
        assert_eq!(img.regions()[0].start, 0x8000_0000);
        assert_eq!(img.regions()[0].data.as_ptr(), aligned_ptr);

        assert_eq!(img.regions()[1].start, 0x8000_0200);
        assert_eq!(img.regions()[1].data.len(), 256);
        assert!(img.regions()[1].data[..0x10].iter().all(|&b| b == 0xEE));
        assert_eq!(&img.regions()[1].data[0x10..0x18], &[0x11; 8]);
        assert!(img.regions()[1].data[0x18..0xE0].iter().all(|&b| b == 0xEE));
        assert_eq!(&img.regions()[1].data[0xE0..0xF0], &[0x22; 16]);
        assert!(img.regions()[1].data[0xF0..].iter().all(|&b| b == 0xEE));

        assert_eq!(img.regions()[2].start, 0x8000_0400);
        assert_eq!(img.regions()[2].data.len(), 768);
        assert_eq!(&img.regions()[2].data[0xF0..0x110], &[0x33; 32]);
        assert_eq!(&img.regions()[2].data[0x204..0x208], &[0x44; 4]);

        // 32-bit overflow is atomic when an earlier region is valid.
        let mut overflow_img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0010,
                    data: vec![0x55; 4],
                },
                Region {
                    start: 0xFFFF_FFF0,
                    data: vec![0x66; 16],
                },
            ],
        )
        .unwrap();
        let snap = overflow_img.clone();
        // Alignment 0x8000_0000 rounds 0xFFFF_FFF0..0x1_0000_0000 up to 0x1_0000_0000 (fits),
        // while aligning 0xFFFF_FFFF..0x1_0000_0000 to 0x8000_0000 also fits; use a non-zero
        // region ending at 0xFFFF_FFFF with alignment 2 to test exact fit, and test
        // DEFAULT_MAX_BIN_BYTES limit atomically below.
        let err = overflow_img.apply_align(0x4000_0000, 0xFF).unwrap_err();
        assert!(err.contains("exceeds limit"), "{err}");
        assert_eq!(overflow_img, snap);
    }

    #[test]
    fn write_bytes_coalesces_adjacent_and_bridging_writes_and_enforces_limit() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0010,
                    data: vec![0x11; 8],
                },
                Region {
                    start: 0x8000_0020,
                    data: vec![0x22; 8],
                },
                Region {
                    start: 0x8000_0030,
                    data: vec![0x33; 8],
                },
            ],
        )
        .unwrap();

        // Touching left boundary of region[0] (0x8000_000C..0x8000_0010) coalesces.
        img.write_bytes(0x8000_000C, &[0x0A; 4]).unwrap();
        assert_eq!(img.regions().len(), 3);
        assert_eq!(img.regions()[0].start, 0x8000_000C);
        assert_eq!(
            img.regions()[0].data,
            vec![
                0x0A, 0x0A, 0x0A, 0x0A, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x11
            ]
        );

        // Touching right boundary of region[2] (0x8000_0038..0x8000_003C) appends in place.
        img.write_bytes(0x8000_0038, &[0x0B; 4]).unwrap();
        assert_eq!(img.regions().len(), 3);
        assert_eq!(img.regions()[2].start, 0x8000_0030);
        assert_eq!(img.regions()[2].data.len(), 12);
        assert_eq!(&img.regions()[2].data[8..12], &[0x0B; 4]);

        // Exact gap bridge between region[0] (ends 0x18) and region[1] (starts 0x20).
        img.write_bytes(0x8000_0018, &[0xCC; 8]).unwrap();
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].start, 0x8000_000C);
        assert_eq!(img.regions()[0].end(), 0x8000_0028);
        assert_eq!(&img.regions()[0].data[12..20], &[0xCC; 8]);
        assert_eq!(&img.regions()[0].data[20..28], &[0x22; 8]);

        // Write spanning from inside region[0] all the way past region[1] end.
        img.write_bytes(0x8000_0024, &[0xDD; 28]).unwrap();
        assert_eq!(img.regions().len(), 1);
        assert_eq!(img.regions()[0].start, 0x8000_000C);
        assert_eq!(img.regions()[0].end(), 0x8000_0040);
        assert_eq!(&img.regions()[0].data[24..52], &[0xDD; 28]);

        // Atomic DEFAULT_MAX_BIN_BYTES enforcement on gap write.
        let mut big = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0xAA; DEFAULT_MAX_BIN_BYTES as usize],
            }],
        )
        .unwrap();
        let err = big.write_bytes(0x9000_0000, &[0xBB]).unwrap_err();
        assert!(err.contains("exceeds limit"), "{err}");
        assert_eq!(big.regions().len(), 1);
        assert_eq!(big.total_bytes(), DEFAULT_MAX_BIN_BYTES);
    }

    #[test]
    fn apply_patches_merges_multi_patch_batch_preserves_order_and_enforces_limit() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0x10; 32],
                },
                Region {
                    start: 0x8000_0100,
                    data: vec![0x20; 16],
                },
                Region {
                    start: 0x8000_0120,
                    data: vec![0x30; 16],
                },
                Region {
                    start: 0x8000_0200,
                    data: vec![0x40; 16],
                },
            ],
        )
        .unwrap();

        let in_place_ptr = img.regions()[0].data.as_ptr();
        let untouched_ptr = img.regions()[3].data.as_ptr();

        // Out-of-order patches: cross-boundary bridge, adjacent pair in gap, and two in-region patches.
        let patches = vec![
            PatchBlockConfig {
                target: CrcTarget::Address(0x8000_010C),
                bytes: vec![0xAA; 24], // bridges region[1] across gap into region[2]
            },
            PatchBlockConfig {
                target: CrcTarget::Address(0x8000_0084),
                bytes: vec![0xBB; 4], // adjacent to 0x8000_0080..0x8000_0084
            },
            PatchBlockConfig {
                target: CrcTarget::Address(0x8000_0008),
                bytes: vec![0xCC; 4], // wholly inside region[0]
            },
            PatchBlockConfig {
                target: CrcTarget::Address(0x8000_0080),
                bytes: vec![0xDD; 4], // in gap, adjacent to 0x8000_0084
            },
            PatchBlockConfig {
                target: CrcTarget::Address(0x8000_0010),
                bytes: vec![0xEE; 4], // second patch wholly inside region[0]
            },
        ];

        let mut expected = img.clone();
        for patch in &patches {
            let CrcTarget::Address(addr) = patch.target else {
                unreachable!()
            };
            expected.write_bytes(addr, &patch.bytes).unwrap();
        }

        let results = img.apply_patches(&[], &patches, None).unwrap();
        assert_eq!(results.len(), 5);
        assert_eq!(results[0].target_addr, 0x8000_010C);
        assert_eq!(results[1].target_addr, 0x8000_0084);
        assert_eq!(results[2].target_addr, 0x8000_0008);
        assert_eq!(results[3].target_addr, 0x8000_0080);
        assert_eq!(results[4].target_addr, 0x8000_0010);
        assert_eq!(img, expected);

        // Region[0] was patched in place without reallocation; untouched tail region was moved without copy.
        assert_eq!(img.regions()[0].data.as_ptr(), in_place_ptr);
        assert_eq!(img.regions().last().unwrap().data.as_ptr(), untouched_ptr);

        // Enforce DEFAULT_MAX_BIN_BYTES atomically across batch patches.
        let mut big = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![Region {
                start: 0x8000_0000,
                data: vec![0x55; DEFAULT_MAX_BIN_BYTES as usize - 2],
            }],
        )
        .unwrap();
        let err = big
            .apply_patches(
                &[],
                &[
                    PatchBlockConfig {
                        target: CrcTarget::Address(0x9000_0000),
                        bytes: vec![0x01, 0x02],
                    },
                    PatchBlockConfig {
                        target: CrcTarget::Address(0x9000_0010),
                        bytes: vec![0x03],
                    },
                ],
                None,
            )
            .unwrap_err();
        assert!(err.contains("exceeds limit"), "{err}");
        assert_eq!(big.regions().len(), 1);
        assert_eq!(big.total_bytes(), DEFAULT_MAX_BIN_BYTES - 2);
    }

    #[test]
    fn remap_offset_updates_in_place_without_cloning_and_is_atomic_on_later_region_overflow() {
        let mut img = FlashImage::from_regions(
            EM_TRICORE,
            Some(0x8000_0000),
            vec![
                Region {
                    start: 0x8000_0000,
                    data: vec![0x11; 64],
                },
                Region {
                    start: 0xF000_0000,
                    data: vec![0x22; 32],
                },
            ],
        )
        .unwrap();

        let ptr0 = img.regions()[0].data.as_ptr();
        let cap0 = img.regions()[0].data.capacity();
        let ptr1 = img.regions()[1].data.as_ptr();
        let cap1 = img.regions()[1].data.capacity();

        // Positive shift succeeds in place without cloning payloads.
        let res = img
            .apply_remap(&RemapSpec::Offset { delta: 0x0100_0000 })
            .unwrap();
        assert_eq!(res.moved_regions, 2);
        assert_eq!(res.moved_bytes, 96);
        assert_eq!(img.entry(), Some(0x8100_0000));
        assert_eq!(img.regions()[0].start, 0x8100_0000);
        assert_eq!(img.regions()[1].start, 0xF100_0000);
        assert_eq!(img.regions()[0].data.as_ptr(), ptr0);
        assert_eq!(img.regions()[0].data.capacity(), cap0);
        assert_eq!(img.regions()[1].data.as_ptr(), ptr1);
        assert_eq!(img.regions()[1].data.capacity(), cap1);

        // Overflow on second region (while first region is valid) must leave everything untouched.
        let snap = img.clone();
        let snap_remaps = img.applied_remaps().to_vec();
        let err = img
            .apply_remap(&RemapSpec::Offset { delta: 0x1000_0000 })
            .unwrap_err();
        assert!(err.contains("outside 32-bit address space"), "{err}");
        assert_eq!(img, snap);
        assert_eq!(img.applied_remaps(), snap_remaps.as_slice());
        assert_eq!(img.regions()[0].data.as_ptr(), ptr0);
        assert_eq!(img.regions()[1].data.as_ptr(), ptr1);

        // Underflow on first region (while second region is valid) must leave everything untouched.
        let err_under = img
            .apply_remap(&RemapSpec::Offset {
                delta: -0x8200_0000,
            })
            .unwrap_err();
        assert!(
            err_under.contains("outside 32-bit address space"),
            "{err_under}"
        );
        assert_eq!(img, snap);
        assert_eq!(img.applied_remaps(), snap_remaps.as_slice());
    }
}
