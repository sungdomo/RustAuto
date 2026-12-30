//! Zero-dependency ECU flash image library for RustAuto.
//!
//! Parses ELF32 `PT_LOAD` segments via [`rustauto_elf`], applies optional Flash
//! address-window clipping, deterministic gap fill, and post-link application
//! CRC-32 calculation, and emits bit-for-bit reproducible Intel HEX (I32HEX),
//! Motorola S-Record (S19, S28, S37), and raw binary (`.bin`) images.

pub mod bin;
pub mod crc;
pub mod ihex;
pub mod srec;

use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC, PT_LOAD, find_symbol_value_elf32, parse_elf32};

pub use bin::{BinOptions, DEFAULT_MAX_BIN_BYTES, encode_bin};
pub use crc::{Crc32Profile, CrcEndianness};
pub use ihex::{DEFAULT_IHEX_WIDTH, DecodedIhex, IhexOptions, decode_ihex, encode_ihex};
pub use srec::{
    DEFAULT_SREC_WIDTH, DecodedSrec, SrecOptions, SrecVariant, decode_srec, encode_srec,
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

/// Address-ordered, non-overlapping ECU flash image decoded from an ELF32 binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashImage {
    machine: u16,
    entry: u32,
    regions: Vec<Region>,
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
            entry: hdr.e_entry,
            regions,
        })
    }

    /// Construct a [`FlashImage`] directly from regions (used in tests and custom pipelines).
    pub fn from_regions(machine: u16, entry: u32, regions: Vec<Region>) -> Result<Self, String> {
        let merged = merge_regions(regions)?;
        Ok(Self {
            machine,
            entry,
            regions: merged,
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
            other => format!("elf32({other})"),
        }
    }

    /// ELF32 entry point address (`e_entry`).
    #[must_use]
    pub const fn entry(&self) -> u32 {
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
        let w_end = w_start + bytes.len() as u64;
        if w_end > 0x1_0000_0000 {
            return Err(format!(
                "write at 0x{addr:08x} ({} bytes) overflows 32-bit address space",
                bytes.len()
            ));
        }

        let mut next = Vec::with_capacity(self.regions.len() + 2);
        for region in self.regions.drain(..) {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            if r_end <= w_start || r_start >= w_end {
                next.push(region);
                continue;
            }
            if r_start < w_start {
                let prefix_len = (w_start - r_start) as usize;
                next.push(Region {
                    start: region.start,
                    data: region.data[..prefix_len].to_vec(),
                });
            }
            if r_end > w_end {
                let suffix_off = (w_end - r_start) as usize;
                next.push(Region {
                    start: w_end as u32,
                    data: region.data[suffix_off..].to_vec(),
                });
            }
        }

        next.push(Region {
            start: addr,
            data: bytes.to_vec(),
        });
        self.regions = merge_regions(next)?;
        Ok(())
    }

    /// Compute an application CRC-32 over `cfg.range` and write the 4-byte checksum
    /// at the configured address or ELF symbol.
    pub fn apply_crc32(&mut self, elf_bytes: &[u8], cfg: &CrcConfig) -> Result<CrcResult, String> {
        let target_addr = match &cfg.target {
            CrcTarget::Address(addr) => *addr,
            CrcTarget::Symbol(sym) => {
                find_symbol_value_elf32(elf_bytes, sym)?.ok_or_else(|| {
                    format!("CRC target symbol '{sym}' not found in ELF32 symbol table")
                })?
            }
        };

        let target_end = u64::from(target_addr) + 4;
        if target_end > 0x1_0000_0000 {
            return Err(format!(
                "CRC target address 0x{target_addr:08x} overflows 32-bit address space"
            ));
        }
        let target_range = AddressRange::new(target_addr, target_end)?;
        if cfg.range.overlaps(target_range) {
            return Err(format!(
                "CRC target 0x{target_addr:08x}..0x{target_end:08x} overlaps CRC input range 0x{:08x}..0x{:08x}",
                cfg.range.start, cfg.range.end
            ));
        }

        let fill_chunk = [cfg.fill_byte; 4096];
        let feed_fill = |state: &mut u32, mut count: u64| {
            while count > 0 {
                let n = count.min(fill_chunk.len() as u64) as usize;
                *state = cfg.profile.update(*state, &fill_chunk[..n]);
                count -= n as u64;
            }
        };

        let mut crc_state = cfg.profile.init();
        let mut cursor = u64::from(cfg.range.start);
        let win_end = cfg.range.end;
        for region in &self.regions {
            let r_start = u64::from(region.start);
            let r_end = region.end();
            if r_end <= cursor {
                continue;
            }
            if r_start >= win_end {
                break;
            }
            let lo = r_start.max(cursor);
            let hi = r_end.min(win_end);
            if lo > cursor {
                feed_fill(&mut crc_state, lo - cursor);
            }
            let src_start = (lo - r_start) as usize;
            let src_end = (hi - r_start) as usize;
            crc_state = cfg
                .profile
                .update(crc_state, &region.data[src_start..src_end]);
            cursor = hi;
        }
        if cursor < win_end {
            feed_fill(&mut crc_state, win_end - cursor);
        }
        let checksum = cfg.profile.finalize(crc_state);
        let encoded = cfg.endianness.to_bytes(checksum);
        self.write_bytes(target_addr, &encoded)?;

        Ok(CrcResult {
            profile: cfg.profile,
            endianness: cfg.endianness,
            range: cfg.range,
            target_addr,
            checksum,
        })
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
        let bmhd = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000).to_bytes();

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(0x0008_0000)
            // Intentionally add segments out of address order to verify deterministic sorting.
            .add_phdr(ProgramHeaderSpec::load_bytes(TC4XX_UCB_BMHD0_ORIG, &bmhd))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &rodata))
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let text_idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let mut ro_sec = SectionSpec::progbits(".rodata", &rodata);
        ro_sec.sh_addr = 0x8000_0040;
        ro_sec.sh_flags = SHF_ALLOC;
        b.add_section(ro_sec);
        b.add_symbol(SymbolSpec {
            name: "__app_crc32".to_string(),
            st_value: 0x8000_00FC,
            st_size: 4,
            st_info: (STB_GLOBAL << 4) | 1, // STB_GLOBAL | STT_OBJECT
            st_other: 0,
            st_shndx: text_idx,
        });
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
        let elf = build_tricore_flash_elf_with_crc_slot();
        let img = FlashImage::from_elf32(&elf).unwrap();
        assert_eq!(img.arch_label(), "tricore");
        assert_eq!(img.entry(), 0x8000_0000);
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
        assert_eq!(img.regions().len(), 2);
        assert_eq!(img.regions()[0].start, 0x0000_0000);
        assert_eq!(img.regions()[1].start, RH850_OPBT_ORIGIN);

        let hex = img.to_ihex(&IhexOptions::default()).unwrap();
        let decoded_hex = decode_ihex(&hex).unwrap();
        assert_eq!(decoded_hex.regions, img.regions());

        let s37 = img.to_srec(&SrecOptions::default()).unwrap();
        let decoded_s37 = decode_srec(&s37).unwrap();
        assert_eq!(decoded_s37.regions, img.regions());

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
            0x8000_0000,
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
            0x8000_0000,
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
            0x8000_FFF8,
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
}
