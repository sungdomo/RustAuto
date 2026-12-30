use rustauto_bmhd::{
    BMHD_ID, BMHD_SIZE, CONFIRMATION_CONFIRMED, CONFIRMATION_UNLOCKED, RH850_OPBT_ORIGIN,
    RH850_OPBT_SECTION, RH850_OPBT_SIZE, Rh850OptionBytes, ieee802_3_crc32,
};
use rustauto_elf::{
    ET_EXEC, Elf32Shdr, PT_LOAD, SHT_PROGBITS, parse_elf32, parse_elf32_sections, read_u16_le,
    read_u32_le, validate_for_arch,
};
use rustauto_targets::Architecture;
use std::collections::BTreeSet;

/// ELF section header flag indicating the section occupies memory during execution/loading.
const SHF_ALLOC: u32 = 0x2;

/// ELF `e_flags` marker for Infineon AURIX TC4xx (TC1.8).
pub const EF_TRICORE_TC18: u32 = 0x0008_0000;
/// ELF `e_flags` marker for Infineon AURIX TC3xx (TC1.6.2).
pub const EF_TRICORE_TC162: u32 = 0x0010_0000;

/// Half-open `[start, end)` address windows for Flash and boot configuration regions.
const TRICORE_PFLASH_CACHED: (u32, u32) = (0x8000_0000, 0x8100_0000);
const TRICORE_PFLASH_UNCACHED: (u32, u32) = (0xA000_0000, 0xA100_0000);
const TRICORE_TC3XX_UCB: (u32, u32) = (0xAF40_0000, 0xAF40_6000);
const TRICORE_TC4XX_UCB: (u32, u32) = (0xAE40_0000, 0xAE40_8000);

const RH850_CFLASH: (u32, u32) = (0x0000_0000, 0x0180_0000);
const RH850_OPBT_WINDOW: (u32, u32) = (0xFF32_0000, 0xFF32_0400);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlashValidationOptions {
    /// Explicitly allow programming AURIX UCB blocks with `CONFIRMATION_CONFIRMED` (`0x57B5_327F`).
    /// Disabled by default to prevent accidental permanent UCB/debug lockout on physical silicon.
    pub allow_confirmed_ucb: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashValidationReport {
    pub arch: Architecture,
    pub entry: u32,
    pub flash_load_segments: usize,
    pub bmhd_blocks_verified: usize,
    pub confirmed_ucb_present: bool,
    pub opbt_verified: bool,
}

fn range_in_window(start: u32, len: u32, window: (u32, u32)) -> bool {
    if len == 0 {
        return start >= window.0 && start <= window.1;
    }
    let Some(last) = start.checked_add(len - 1) else {
        return false;
    };
    start >= window.0 && last < window.1
}

fn addr_in_window(addr: u32, window: (u32, u32)) -> bool {
    addr >= window.0 && addr < window.1
}

fn is_tricore_pflash(start: u32, len: u32) -> bool {
    range_in_window(start, len, TRICORE_PFLASH_CACHED)
        || range_in_window(start, len, TRICORE_PFLASH_UNCACHED)
}

fn is_tricore_ucb(start: u32, len: u32) -> bool {
    range_in_window(start, len, TRICORE_TC3XX_UCB) || range_in_window(start, len, TRICORE_TC4XX_UCB)
}

fn is_rh850_cflash(start: u32, len: u32) -> bool {
    range_in_window(start, len, RH850_CFLASH)
}

fn is_rh850_opbt(start: u32, len: u32) -> bool {
    range_in_window(start, len, RH850_OPBT_WINDOW)
}

fn tricore_pflash_offset(addr: u32) -> Option<(u32, &'static str)> {
    if addr_in_window(addr, TRICORE_PFLASH_CACHED) {
        Some((addr - TRICORE_PFLASH_CACHED.0, "cached"))
    } else if addr_in_window(addr, TRICORE_PFLASH_UNCACHED) {
        Some((addr - TRICORE_PFLASH_UNCACHED.0, "uncached"))
    } else {
        None
    }
}

struct LoadSegment<'a> {
    load_addr: u32,
    p_offset: u32,
    p_filesz: u32,
    payload: &'a [u8],
}

fn section_covered_by_segment(sh: &Elf32Shdr, seg: &LoadSegment<'_>) -> bool {
    if sh.sh_type != SHT_PROGBITS || (sh.sh_flags & SHF_ALLOC) == 0 || sh.sh_size == 0 {
        return false;
    }
    let Some(sh_file_end) = sh.sh_offset.checked_add(sh.sh_size) else {
        return false;
    };
    let Some(seg_file_end) = seg.p_offset.checked_add(seg.p_filesz) else {
        return false;
    };
    if sh.sh_offset < seg.p_offset || sh_file_end > seg_file_end {
        return false;
    }
    let Some(sh_addr_end) = sh.sh_addr.checked_add(sh.sh_size) else {
        return false;
    };
    let Some(seg_addr_end) = seg.load_addr.checked_add(seg.p_filesz) else {
        return false;
    };
    if sh.sh_addr < seg.load_addr || sh_addr_end > seg_addr_end {
        return false;
    }
    (sh.sh_offset - seg.p_offset) == (sh.sh_addr - seg.load_addr)
}

fn validate_tricore_bmhd_blob(
    label: &str,
    addr: u32,
    blob: &[u8],
    e_flags: u32,
    e_entry: u32,
    opts: &FlashValidationOptions,
) -> Result<bool, String> {
    if blob.len() < BMHD_SIZE {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} is too small ({} bytes, expected at least {BMHD_SIZE} bytes)",
            blob.len()
        ));
    }

    let in_tc3xx = range_in_window(addr, BMHD_SIZE as u32, TRICORE_TC3XX_UCB);
    let in_tc4xx = range_in_window(addr, BMHD_SIZE as u32, TRICORE_TC4XX_UCB);
    if !in_tc3xx && !in_tc4xx {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} is outside valid UCB space \
             (expected TC3xx 0x{:08x}..0x{:08x} or TC4xx 0x{:08x}..0x{:08x})",
            TRICORE_TC3XX_UCB.0, TRICORE_TC3XX_UCB.1, TRICORE_TC4XX_UCB.0, TRICORE_TC4XX_UCB.1
        ));
    }

    if in_tc3xx && e_flags == EF_TRICORE_TC18 {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} targets TC3xx UCB space, but ELF e_flags=0x{e_flags:08x} indicates TC4xx (TC1.8)"
        ));
    }
    if in_tc4xx && e_flags == EF_TRICORE_TC162 {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} targets TC4xx DMU UCB space, but ELF e_flags=0x{e_flags:08x} indicates TC3xx (TC1.6.2)"
        ));
    }

    let (bmhdid, stad, crcbmhd, crcbmhd_n, expected_crc) = if in_tc4xx {
        let sal = read_u32_le(blob, 0)?;
        if sal != addr {
            return Err(format!(
                "TC4xx BMHD {label} SAL field 0x{sal:08x} does not match section/segment address 0x{addr:08x}"
            ));
        }
        let bmhdid = read_u16_le(blob, 6)?;
        let stad = read_u32_le(blob, 8)?;
        let crcbmhd = read_u32_le(blob, 12)?;
        let crcbmhd_n = read_u32_le(blob, 16)?;
        let expected_crc = ieee802_3_crc32(&blob[0..12]);
        (bmhdid, stad, crcbmhd, crcbmhd_n, expected_crc)
    } else {
        let bmhdid = read_u16_le(blob, 2)?;
        let stad = read_u32_le(blob, 4)?;
        let crcbmhd = read_u32_le(blob, 8)?;
        let crcbmhd_n = read_u32_le(blob, 12)?;
        let expected_crc = ieee802_3_crc32(&blob[0..8]);
        (bmhdid, stad, crcbmhd, crcbmhd_n, expected_crc)
    };

    if bmhdid != BMHD_ID {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has invalid BMHDID 0x{bmhdid:04x} (expected 0x{BMHD_ID:04x})"
        ));
    }
    if crcbmhd != expected_crc {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has invalid IEEE 802.3 CRC-32 0x{crcbmhd:08x} (expected 0x{expected_crc:08x})"
        ));
    }
    if crcbmhd_n != !expected_crc {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has invalid inverted CRC-32 0x{crcbmhd_n:08x} (expected 0x{:08x})",
            !expected_crc
        ));
    }
    let Some((stad_off, stad_alias)) = tricore_pflash_offset(stad) else {
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has start address STAD=0x{stad:08x} outside PFLASH \
             (expected cached 0x{:08x}..0x{:08x} or uncached 0x{:08x}..0x{:08x})",
            TRICORE_PFLASH_CACHED.0,
            TRICORE_PFLASH_CACHED.1,
            TRICORE_PFLASH_UNCACHED.0,
            TRICORE_PFLASH_UNCACHED.1
        ));
    };
    if stad != e_entry {
        if let Some((entry_off, entry_alias)) = tricore_pflash_offset(e_entry) {
            if stad_off == entry_off {
                return Err(format!(
                    "AURIX BMHD {label} at 0x{addr:08x} has start address STAD=0x{stad:08x} ({stad_alias} PFLASH), \
                     which uses a different PFLASH alias than ELF e_entry=0x{e_entry:08x} ({entry_alias} PFLASH, \
                     same offset +0x{stad_off:x}): update STAD or the linker script PFLASH origin so STAD matches e_entry (_start)"
                ));
            }
            return Err(format!(
                "AURIX BMHD {label} at 0x{addr:08x} has start address STAD=0x{stad:08x} ({stad_alias} PFLASH), \
                 which does not match ELF e_entry=0x{e_entry:08x} ({entry_alias} PFLASH): \
                 update BMHD STAD to 0x{e_entry:08x} or place _start at 0x{stad:08x} in memory.x"
            ));
        }
        return Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has start address STAD=0x{stad:08x} ({stad_alias} PFLASH), \
             which does not match ELF e_entry=0x{e_entry:08x}"
        ));
    }

    let confirmation = read_u32_le(blob, 0x1F0)?;
    match confirmation {
        CONFIRMATION_UNLOCKED => Ok(false),
        CONFIRMATION_CONFIRMED => {
            if !opts.allow_confirmed_ucb {
                return Err(format!(
                    "refusing to flash AURIX BMHD {label} at 0x{addr:08x} with CONFIRMATION_CONFIRMED \
                     (0x{CONFIRMATION_CONFIRMED:08x}): confirmed UCB writes can permanently lock debug access \
                     on physical silicon. Use CONFIRMATION_UNLOCKED (0x{CONFIRMATION_UNLOCKED:08x}) or pass --allow-confirmed-ucb."
                ));
            }
            Ok(true)
        }
        other => Err(format!(
            "AURIX BMHD {label} at 0x{addr:08x} has invalid UCB confirmation word 0x{other:08x} \
             (expected UNLOCKED 0x{CONFIRMATION_UNLOCKED:08x} or CONFIRMED 0x{CONFIRMATION_CONFIRMED:08x})"
        )),
    }
}

fn validate_rh850_opbt_blob(label: &str, addr: u32, blob: &[u8]) -> Result<(), String> {
    if addr != RH850_OPBT_ORIGIN {
        return Err(format!(
            "RH850 Option Byte {label} at 0x{addr:08x} is not mapped at expected OPBT origin 0x{RH850_OPBT_ORIGIN:08x}"
        ));
    }
    if blob.len() < RH850_OPBT_SIZE {
        return Err(format!(
            "RH850 Option Byte {label} at 0x{addr:08x} is too small ({} bytes, expected at least {RH850_OPBT_SIZE} bytes)",
            blob.len()
        ));
    }
    let mut raw = [0u8; RH850_OPBT_SIZE];
    raw.copy_from_slice(&blob[..RH850_OPBT_SIZE]);
    let opbt = Rh850OptionBytes::from_bytes(&raw);
    if !opbt.is_ocd_enabled() {
        return Err(format!(
            "refusing to flash RH850 Option Byte {label} at 0x{addr:08x} (OPBT0=0x{:08x}): \
             On-Chip Debug (OCD) enable bit is cleared, which can lock debug access",
            opbt.opbt0()
        ));
    }
    if !opbt.verify() {
        return Err(format!(
            "RH850 Option Byte {label} at 0x{addr:08x} failed validation (OPBT0=0x{:08x})",
            opbt.opbt0()
        ));
    }
    Ok(())
}

/// Performs pre-flash safety validation on an ELF32 binary before any Flash erase or write runs.
///
/// Checks:
/// 1. ELF32 header/architecture validity and `ET_EXEC` type.
/// 2. All non-empty `PT_LOAD` (`p_filesz > 0`) segments lie inside valid target Flash or
///    boot-configuration (UCB / OPBT) windows, rejecting RAM-only ELFs.
/// 3. At least one `PT_LOAD` segment and `e_entry` target executable program Flash.
/// 4. For TriCore: verifies AURIX BMHD magic (`0xB359`), IEEE 802.3 CRC-32, inverted CRC-32,
///    `STAD` in PFLASH (cached `0x8000_0000` or uncached `0xA000_0000`) matching `e_entry`, `SAL`
///    (TC4xx), and blocks `CONFIRMATION_CONFIRMED` unless `opts.allow_confirmed_ucb` is set.
/// 5. For RH850: verifies presence and validity of RH850 Option Bytes (`.opbt` at `0xFF32_0080`).
pub fn validate_elf_for_flash(
    elf_bytes: &[u8],
    arch: Architecture,
    opts: &FlashValidationOptions,
) -> Result<FlashValidationReport, String> {
    validate_for_arch(elf_bytes, arch)?;
    let (hdr, phdrs) = parse_elf32(elf_bytes)?;
    if hdr.e_type != ET_EXEC {
        return Err(format!(
            "pre-flash validation requires ET_EXEC ELF32 image, got e_type={}",
            hdr.e_type
        ));
    }

    let mut flash_load_segments = 0usize;
    let mut has_program_flash = false;
    let mut ucb_segments: Vec<LoadSegment<'_>> = Vec::new();
    let mut opbt_segments: Vec<LoadSegment<'_>> = Vec::new();

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != PT_LOAD || ph.p_filesz == 0 {
            continue;
        }
        let load_addr = if ph.p_paddr != 0 {
            ph.p_paddr
        } else {
            ph.p_vaddr
        };
        let off = ph.p_offset as usize;
        let filesz = ph.p_filesz as usize;
        let payload = off
            .checked_add(filesz)
            .and_then(|end| elf_bytes.get(off..end))
            .ok_or_else(|| format!("PT_LOAD segment {idx} extends past EOF"))?;

        match arch {
            Architecture::TriCore => {
                if is_tricore_pflash(load_addr, ph.p_filesz) {
                    has_program_flash = true;
                    flash_load_segments += 1;
                } else if is_tricore_ucb(load_addr, ph.p_filesz) {
                    flash_load_segments += 1;
                    ucb_segments.push(LoadSegment {
                        load_addr,
                        p_offset: ph.p_offset,
                        p_filesz: ph.p_filesz,
                        payload,
                    });
                } else {
                    return Err(format!(
                        "refusing to flash TriCore ELF: PT_LOAD segment {idx} at 0x{load_addr:08x} \
                         (filesz=0x{:x}) is outside AURIX PFLASH/UCB windows (appears to be a RAM-only ELF)",
                        ph.p_filesz
                    ));
                }
            }
            Architecture::Rh850 => {
                if is_rh850_cflash(load_addr, ph.p_filesz) {
                    has_program_flash = true;
                    flash_load_segments += 1;
                } else if is_rh850_opbt(load_addr, ph.p_filesz) {
                    flash_load_segments += 1;
                    opbt_segments.push(LoadSegment {
                        load_addr,
                        p_offset: ph.p_offset,
                        p_filesz: ph.p_filesz,
                        payload,
                    });
                } else {
                    return Err(format!(
                        "refusing to flash RH850 ELF: PT_LOAD segment {idx} at 0x{load_addr:08x} \
                         (filesz=0x{:x}) is outside RH850 CFLASH/OPBT windows (appears to be a RAM-only ELF)",
                        ph.p_filesz
                    ));
                }
            }
        }
    }

    if !has_program_flash {
        return Err(match arch {
            Architecture::TriCore => {
                "refusing to flash TriCore ELF: no PT_LOAD segment targets AURIX PFLASH (0x80000000 / 0xA0000000)".to_string()
            }
            Architecture::Rh850 => {
                "refusing to flash RH850 ELF: no PT_LOAD segment targets RH850 Code Flash (0x00000000..0x01800000)".to_string()
            }
        });
    }

    let entry_ok = match arch {
        Architecture::TriCore => {
            addr_in_window(hdr.e_entry, TRICORE_PFLASH_CACHED)
                || addr_in_window(hdr.e_entry, TRICORE_PFLASH_UNCACHED)
        }
        Architecture::Rh850 => addr_in_window(hdr.e_entry, RH850_CFLASH),
    };
    if !entry_ok {
        return Err(format!(
            "refusing to flash {:?} ELF: entry point 0x{:08x} is outside executable Flash window",
            arch, hdr.e_entry
        ));
    }

    let sections = parse_elf32_sections(elf_bytes, &hdr).ok();

    let mut bmhd_blocks_verified = 0usize;
    let mut confirmed_ucb_present = false;
    let mut opbt_verified = false;

    match arch {
        Architecture::TriCore => {
            let mut verified_bmhd_addrs: BTreeSet<u32> = BTreeSet::new();
            for seg in &ucb_segments {
                if sections.is_none() && seg.payload.len() > BMHD_SIZE {
                    return Err(format!(
                        "refusing to flash stripped TriCore ELF: PT_LOAD(UCB) segment at \
                         0x{:08x} is {} bytes (> {BMHD_SIZE}B BMHD size); trailing bytes \
                         cannot be verified without section headers",
                        seg.load_addr,
                        seg.payload.len()
                    ));
                }
                let confirmed = validate_tricore_bmhd_blob(
                    "PT_LOAD(UCB)",
                    seg.load_addr,
                    seg.payload,
                    hdr.e_flags,
                    hdr.e_entry,
                    opts,
                )?;
                confirmed_ucb_present |= confirmed;
                verified_bmhd_addrs.insert(seg.load_addr);
            }

            if let Some(ref secs) = sections {
                for seg in &ucb_segments {
                    let seg_len = seg.payload.len();
                    let mut covered: Vec<(usize, usize)> = Vec::new();
                    for sh in secs {
                        if !section_covered_by_segment(sh, seg) {
                            continue;
                        }
                        if u64::from(sh.sh_size) != BMHD_SIZE as u64 {
                            return Err(format!(
                                "refusing to flash TriCore ELF: UCB section '{}' at 0x{:08x} \
                                 has size {} bytes (expected {BMHD_SIZE}B BMHD size)",
                                sh.name, sh.sh_addr, sh.sh_size
                            ));
                        }
                        let off = sh.sh_offset as usize;
                        let sz = sh.sh_size as usize;
                        let blob = off
                            .checked_add(sz)
                            .and_then(|end| elf_bytes.get(off..end))
                            .ok_or_else(|| {
                                format!("BMHD section '{}' extends past EOF", sh.name)
                            })?;
                        let confirmed = validate_tricore_bmhd_blob(
                            &sh.name,
                            sh.sh_addr,
                            blob,
                            hdr.e_flags,
                            hdr.e_entry,
                            opts,
                        )?;
                        confirmed_ucb_present |= confirmed;
                        verified_bmhd_addrs.insert(sh.sh_addr);
                        let rel_start = (sh.sh_offset - seg.p_offset) as usize;
                        covered.push((rel_start, rel_start + sz));
                    }
                    if seg_len > BMHD_SIZE {
                        covered.sort_unstable();
                        let mut cursor = 0usize;
                        for (start, end) in covered {
                            if start > cursor && seg.payload[cursor..start].iter().any(|&b| b != 0)
                            {
                                return Err(format!(
                                    "refusing to flash TriCore ELF: PT_LOAD(UCB) segment at \
                                     0x{:08x} ({seg_len} bytes) has non-zero unverified bytes \
                                     in 0x{cursor:x}..0x{start:x} outside {BMHD_SIZE}B BMHD sections",
                                    seg.load_addr
                                ));
                            }
                            cursor = cursor.max(end);
                        }
                        if cursor < seg_len && seg.payload[cursor..seg_len].iter().any(|&b| b != 0)
                        {
                            return Err(format!(
                                "refusing to flash TriCore ELF: PT_LOAD(UCB) segment at \
                                 0x{:08x} ({seg_len} bytes) has non-zero unverified bytes \
                                 in 0x{cursor:x}..0x{seg_len:x} outside {BMHD_SIZE}B BMHD sections",
                                seg.load_addr
                            ));
                        }
                    }
                }
            }

            bmhd_blocks_verified = verified_bmhd_addrs.len();

            if ucb_segments.is_empty() || bmhd_blocks_verified == 0 {
                return Err(
                    "refusing to flash TriCore ELF: missing AURIX BMHD section (.bmhd_0) in UCB space \
                     (link a valid Tc3xxBmhd or Tc4xxBmhd via rustauto-bmhd)"
                        .to_string(),
                );
            }
        }
        Architecture::Rh850 => {
            for seg in &opbt_segments {
                validate_rh850_opbt_blob("PT_LOAD(OPBT)", seg.load_addr, seg.payload)?;
                opbt_verified = true;
            }

            if let Some(ref secs) = sections {
                for sh in secs {
                    if !opbt_segments
                        .iter()
                        .any(|seg| section_covered_by_segment(sh, seg))
                    {
                        continue;
                    }
                    let off = sh.sh_offset as usize;
                    let sz = sh.sh_size as usize;
                    let blob = off
                        .checked_add(sz)
                        .and_then(|end| elf_bytes.get(off..end))
                        .ok_or_else(|| {
                            format!("Option Byte section '{}' extends past EOF", sh.name)
                        })?;
                    validate_rh850_opbt_blob(&sh.name, sh.sh_addr, blob)?;
                    opbt_verified = true;
                }
            }

            if opbt_segments.is_empty() || !opbt_verified {
                return Err(format!(
                    "refusing to flash RH850 ELF: missing RH850 Option Byte ({RH850_OPBT_SECTION}) section \
                     at 0x{RH850_OPBT_ORIGIN:08x} (link Rh850OptionBytes via rustauto-bmhd)"
                ));
            }
        }
    }

    Ok(FlashValidationReport {
        arch,
        entry: hdr.e_entry,
        flash_load_segments,
        bmhd_blocks_verified,
        confirmed_ucb_present,
        opbt_verified,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_bmhd::{
        BMI_TC3XX_DEFAULT, BMI_TC4XX_DEFAULT, OPBT0_DEFAULT, OPBT0_OCD_ENABLE_BIT,
        TC3XX_UCB_BMHD0_COPY, TC3XX_UCB_BMHD0_ORIG, TC4XX_UCB_BMHD0_COPY, TC4XX_UCB_BMHD0_ORIG,
        Tc3xxBmhd, Tc4xxBmhd,
    };
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SectionSpec};
    use rustauto_elf::{EM_TRICORE, EM_V800, SHF_EXECINSTR};

    fn progbits_at(name: &str, addr: u32, data: &[u8]) -> SectionSpec {
        let mut s = SectionSpec::progbits(name, data);
        s.sh_addr = addr;
        s.sh_flags = SHF_ALLOC;
        s
    }

    fn build_tc3xx_flash_elf_at(
        entry: u32,
        bmhd_orig: &Tc3xxBmhd,
        bmhd_copy: Option<&Tc3xxBmhd>,
    ) -> Vec<u8> {
        let orig_bytes = bmhd_orig.to_bytes();
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(entry)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                entry,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &orig_bytes,
            ));
        b.add_text_section(
            ".text._start",
            entry,
            SHF_ALLOC | SHF_EXECINSTR,
            &[0x00, 0x00, 0x00, 0x3c],
        );
        b.add_section(progbits_at(".bmhd_0", TC3XX_UCB_BMHD0_ORIG, &orig_bytes));
        if let Some(copy) = bmhd_copy {
            let copy_bytes = copy.to_bytes();
            b.add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_COPY,
                &copy_bytes,
            ));
            b.add_section(progbits_at(
                ".bmhd_0_copy",
                TC3XX_UCB_BMHD0_COPY,
                &copy_bytes,
            ));
        }
        b.build()
    }

    fn build_tc3xx_flash_elf(bmhd_orig: &Tc3xxBmhd, bmhd_copy: Option<&Tc3xxBmhd>) -> Vec<u8> {
        build_tc3xx_flash_elf_at(0x8000_0000, bmhd_orig, bmhd_copy)
    }

    fn build_tc4xx_flash_elf_at(
        entry: u32,
        bmhd_orig: &Tc4xxBmhd,
        bmhd_copy: Option<&Tc4xxBmhd>,
    ) -> Vec<u8> {
        let orig_bytes = bmhd_orig.to_bytes();
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(entry)
            .flags(EF_TRICORE_TC18)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                entry,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC4XX_UCB_BMHD0_ORIG,
                &orig_bytes,
            ));
        b.add_text_section(
            ".text._start",
            entry,
            SHF_ALLOC | SHF_EXECINSTR,
            &[0x00, 0x00, 0x00, 0x3c],
        );
        b.add_section(progbits_at(".bmhd_0", TC4XX_UCB_BMHD0_ORIG, &orig_bytes));
        if let Some(copy) = bmhd_copy {
            let copy_bytes = copy.to_bytes();
            b.add_phdr(ProgramHeaderSpec::load_bytes(
                TC4XX_UCB_BMHD0_COPY,
                &copy_bytes,
            ));
            b.add_section(progbits_at(
                ".bmhd_0_copy",
                TC4XX_UCB_BMHD0_COPY,
                &copy_bytes,
            ));
        }
        b.build()
    }

    fn build_tc4xx_flash_elf(bmhd_orig: &Tc4xxBmhd, bmhd_copy: Option<&Tc4xxBmhd>) -> Vec<u8> {
        build_tc4xx_flash_elf_at(0x8000_0000, bmhd_orig, bmhd_copy)
    }

    fn build_rh850_flash_elf(opbt: Option<&Rh850OptionBytes>) -> Vec<u8> {
        let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
        b.entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]));
        b.add_text_section(
            ".text",
            0x0000_0000,
            SHF_ALLOC | SHF_EXECINSTR,
            &[0x00, 0x00],
        );
        if let Some(ob) = opbt {
            let raw = ob.to_bytes();
            b.add_phdr(ProgramHeaderSpec::load_bytes(RH850_OPBT_ORIGIN, &raw));
            b.add_section(progbits_at(RH850_OPBT_SECTION, RH850_OPBT_ORIGIN, &raw));
        }
        b.build()
    }

    #[test]
    fn accepts_valid_tc3xx_and_tc4xx_flash_elfs() {
        let tc3_orig = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        let tc3_copy = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        let tc3_elf = build_tc3xx_flash_elf(&tc3_orig, Some(&tc3_copy));
        let report = validate_elf_for_flash(
            &tc3_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(report.bmhd_blocks_verified, 2);
        assert!(!report.confirmed_ucb_present);
        assert_eq!(report.flash_load_segments, 3);

        let tc4_orig = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        let tc4_copy = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0x8000_0000);
        let tc4_elf = build_tc4xx_flash_elf(&tc4_orig, Some(&tc4_copy));
        let report4 = validate_elf_for_flash(
            &tc4_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(report4.bmhd_blocks_verified, 2);
        assert!(!report4.confirmed_ucb_present);
    }

    #[test]
    fn accepts_matching_uncached_pflash_alias_for_tc3xx_and_tc4xx() {
        let tc3_orig = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0xA000_0000);
        let tc3_copy = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0xA000_0000);
        let tc3_elf = build_tc3xx_flash_elf_at(0xA000_0000, &tc3_orig, Some(&tc3_copy));
        let report3 = validate_elf_for_flash(
            &tc3_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(report3.entry, 0xA000_0000);
        assert_eq!(report3.bmhd_blocks_verified, 2);

        let tc4_orig = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0xA000_0000);
        let tc4_copy = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0xA000_0000);
        let tc4_elf = build_tc4xx_flash_elf_at(0xA000_0000, &tc4_orig, Some(&tc4_copy));
        let report4 = validate_elf_for_flash(
            &tc4_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(report4.entry, 0xA000_0000);
        assert_eq!(report4.bmhd_blocks_verified, 2);
    }

    #[test]
    fn rejects_mismatched_stad_against_elf_entry_and_pflash_aliases() {
        // 1. STAD=0x8000_0000 while e_entry (_start) was pushed past trap/int tables to 0x8000_4000
        let tc3_bmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        let tc3_relocated = build_tc3xx_flash_elf_at(0x8000_4000, &tc3_bmhd, None);
        let err = validate_elf_for_flash(
            &tc3_relocated,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("STAD=0x80000000"), "{err}");
        assert!(err.contains("e_entry=0x80004000"), "{err}");
        assert!(err.contains("cached PFLASH"), "{err}");

        // 2. TC4xx STAD pointing at .traptab_tc0 (0x8000_0100) while e_entry is 0x8000_0000
        let tc4_traptab = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0100);
        let tc4_elf = build_tc4xx_flash_elf_at(0x8000_0000, &tc4_traptab, None);
        let err = validate_elf_for_flash(
            &tc4_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("STAD=0x80000100"), "{err}");
        assert!(err.contains("e_entry=0x80000000"), "{err}");

        // 3. Cached vs uncached PFLASH alias mismatch (0xA000_0000 vs 0x8000_0000)
        let tc4_uncached = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0xA000_0000);
        let tc4_alias_mismatch = build_tc4xx_flash_elf_at(0x8000_0000, &tc4_uncached, None);
        let err = validate_elf_for_flash(
            &tc4_alias_mismatch,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("different PFLASH alias"), "{err}");
        assert!(err.contains("STAD=0xa0000000 (uncached PFLASH)"), "{err}");
        assert!(err.contains("e_entry=0x80000000 (cached PFLASH"), "{err}");

        // 4. Reverse alias mismatch: cached STAD vs uncached e_entry
        let tc3_cached = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        let tc3_alias_mismatch = build_tc3xx_flash_elf_at(0xA000_0000, &tc3_cached, None);
        let err = validate_elf_for_flash(
            &tc3_alias_mismatch,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("different PFLASH alias"), "{err}");
        assert!(err.contains("STAD=0x80000000 (cached PFLASH)"), "{err}");
        assert!(err.contains("e_entry=0xa0000000 (uncached PFLASH"), "{err}");

        // 5. BMHD0_ORIG matches e_entry, but BMHD0_COPY has mismatched STAD
        let tc4_good_orig = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        let tc4_bad_copy = Tc4xxBmhd::new_copy(BMI_TC4XX_DEFAULT, 0x8000_0200);
        let tc4_copy_mismatch =
            build_tc4xx_flash_elf_at(0x8000_0000, &tc4_good_orig, Some(&tc4_bad_copy));
        let err = validate_elf_for_flash(
            &tc4_copy_mismatch,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(
            err.contains(".bmhd_0_copy") || err.contains("0xae405000"),
            "{err}"
        );
        assert!(err.contains("STAD=0x80000200"), "{err}");
        assert!(err.contains("e_entry=0x80000000"), "{err}");

        // 6. STAD outside PFLASH (DSPR0 address)
        let tc3_bad_stad = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x7000_0000);
        let tc3_bad_stad_elf = build_tc3xx_flash_elf_at(0x8000_0000, &tc3_bad_stad, None);
        let err = validate_elf_for_flash(
            &tc3_bad_stad_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("outside PFLASH"), "{err}");
    }

    #[test]
    fn rejects_ram_only_elfs_for_both_architectures() {
        let mut tc_ram = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        tc_ram
            .entry(0x7010_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x7010_0000, &[0x00, 0x00]));
        let err = validate_elf_for_flash(
            &tc_ram.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("RAM-only"), "{err}");

        let mut rh_ram = Elf32Builder::new(ET_EXEC, EM_V800);
        rh_ram
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &[0x00, 0x00]));
        let err = validate_elf_for_flash(
            &rh_ram.build(),
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("RAM-only"), "{err}");
    }

    #[test]
    fn rejects_missing_or_corrupted_bmhd_and_blocks_confirmed_ucb_unless_overridden() {
        // Missing BMHD
        let mut no_bmhd = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        no_bmhd
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0x00, 0x00]));
        let err = validate_elf_for_flash(
            &no_bmhd.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("missing AURIX BMHD"), "{err}");

        // Corrupted CRC
        let mut bad_crc = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        bad_crc.crcbmhd ^= 1;
        let bad_crc_elf = build_tc3xx_flash_elf(&bad_crc, None);
        let err = validate_elf_for_flash(
            &bad_crc_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("CRC-32"), "{err}");

        // Corrupted BMHDID
        let mut bad_id = Tc4xxBmhd::new_orig(BMI_TC4XX_DEFAULT, 0x8000_0000);
        bad_id.bmhdid = 0x1234;
        let bad_id_elf = build_tc4xx_flash_elf(&bad_id, None);
        let err = validate_elf_for_flash(
            &bad_id_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("BMHDID"), "{err}");

        // CONFIRMATION_CONFIRMED blocked by default, allowed with override
        let confirmed = Tc4xxBmhd::with_confirmation(
            TC4XX_UCB_BMHD0_ORIG,
            BMI_TC4XX_DEFAULT,
            0x8000_0000,
            CONFIRMATION_CONFIRMED,
        );
        let confirmed_elf = build_tc4xx_flash_elf(&confirmed, None);
        let err = validate_elf_for_flash(
            &confirmed_elf,
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("CONFIRMATION_CONFIRMED"), "{err}");
        assert!(err.contains("--allow-confirmed-ucb"), "{err}");

        let ok_report = validate_elf_for_flash(
            &confirmed_elf,
            Architecture::TriCore,
            &FlashValidationOptions {
                allow_confirmed_ucb: true,
            },
        )
        .unwrap();
        assert!(ok_report.confirmed_ucb_present);
        assert_eq!(ok_report.bmhd_blocks_verified, 1);
    }

    #[test]
    fn validates_rh850_flash_elf_and_option_bytes() {
        let valid_opbt = Rh850OptionBytes::default_u2x();
        let valid_elf = build_rh850_flash_elf(Some(&valid_opbt));
        let report = validate_elf_for_flash(
            &valid_elf,
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert!(report.opbt_verified);
        assert_eq!(report.flash_load_segments, 2);

        // Missing OPBT
        let missing_elf = build_rh850_flash_elf(None);
        let err = validate_elf_for_flash(
            &missing_elf,
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("missing RH850 Option Byte"), "{err}");

        // OCD-locked OPBT
        let locked_opbt = Rh850OptionBytes::with_opbt0(OPBT0_DEFAULT & !OPBT0_OCD_ENABLE_BIT);
        let locked_elf = build_rh850_flash_elf(Some(&locked_opbt));
        let err = validate_elf_for_flash(
            &locked_elf,
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("OCD"), "{err}");
    }

    #[test]
    fn rejects_unsafe_tricore_pt_load_even_with_benign_non_alloc_bmhd_section() {
        let benign = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();

        // 1. CONFIRMATION_CONFIRMED in PT_LOAD paired with benign non-SHF_ALLOC .bmhd_0
        let confirmed =
            Tc3xxBmhd::with_confirmation(BMI_TC3XX_DEFAULT, 0x8000_0000, CONFIRMATION_CONFIRMED)
                .to_bytes();
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &confirmed,
            ));
        let mut decoy = SectionSpec::progbits(".bmhd_0", &benign);
        decoy.sh_addr = TC3XX_UCB_BMHD0_ORIG;
        decoy.sh_flags = 0; // non-SHF_ALLOC
        b.add_section(decoy);
        let err = validate_elf_for_flash(
            &b.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("CONFIRMATION_CONFIRMED"), "{err}");

        // 2. Corrupted CRC in PT_LOAD paired with benign non-SHF_ALLOC .bmhd_0
        let mut bad_crc = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000);
        bad_crc.crcbmhd ^= 1;
        let bad_crc_bytes = bad_crc.to_bytes();
        let mut b2 = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b2.entry(0x8000_0000)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &bad_crc_bytes,
            ));
        let mut decoy2 = SectionSpec::progbits(".bmhd_0", &benign);
        decoy2.sh_addr = TC3XX_UCB_BMHD0_ORIG;
        decoy2.sh_flags = 0;
        b2.add_section(decoy2);
        let err = validate_elf_for_flash(
            &b2.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("CRC-32"), "{err}");
    }

    #[test]
    fn rejects_unsafe_rh850_pt_load_even_with_benign_non_alloc_opbt_section() {
        let benign = Rh850OptionBytes::default_u2x().to_bytes();
        let locked = Rh850OptionBytes::with_opbt0(OPBT0_DEFAULT & !OPBT0_OCD_ENABLE_BIT).to_bytes();

        let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
        b.entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]))
            .add_phdr(ProgramHeaderSpec::load_bytes(RH850_OPBT_ORIGIN, &locked));
        let mut decoy = SectionSpec::progbits(RH850_OPBT_SECTION, &benign);
        decoy.sh_addr = RH850_OPBT_ORIGIN;
        decoy.sh_flags = 0; // non-SHF_ALLOC
        b.add_section(decoy);

        let err = validate_elf_for_flash(
            &b.build(),
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("OCD"), "{err}");
    }

    #[test]
    fn rejects_decoy_sections_without_ucb_or_opbt_pt_load_segments() {
        let benign_bmhd = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();
        for flags in [0u32, SHF_ALLOC] {
            let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            b.entry(0x8000_0000)
                .flags(EF_TRICORE_TC162)
                .add_phdr(ProgramHeaderSpec::load_bytes(
                    0x8000_0000,
                    &[0x00, 0x00, 0x00, 0x3c],
                ));
            let mut decoy = SectionSpec::progbits(".bmhd_0", &benign_bmhd);
            decoy.sh_addr = TC3XX_UCB_BMHD0_ORIG;
            decoy.sh_flags = flags;
            b.add_section(decoy);

            let err = validate_elf_for_flash(
                &b.build(),
                Architecture::TriCore,
                &FlashValidationOptions::default(),
            )
            .unwrap_err();
            assert!(err.contains("missing AURIX BMHD"), "{err}");
        }

        let benign_opbt = Rh850OptionBytes::default_u2x().to_bytes();
        for flags in [0u32, SHF_ALLOC] {
            let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
            b.entry(0x0000_0000)
                .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]));
            let mut decoy = SectionSpec::progbits(RH850_OPBT_SECTION, &benign_opbt);
            decoy.sh_addr = RH850_OPBT_ORIGIN;
            decoy.sh_flags = flags;
            b.add_section(decoy);

            let err = validate_elf_for_flash(
                &b.build(),
                Architecture::Rh850,
                &FlashValidationOptions::default(),
            )
            .unwrap_err();
            assert!(err.contains("missing RH850 Option Byte"), "{err}");
        }
    }

    #[test]
    fn validates_stripped_elfs_and_multi_block_ucb_pt_load_segments() {
        // Stripped TriCore ELF (no section headers)
        let tc3_orig = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();
        let mut stripped_tc = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        stripped_tc
            .entry(0x8000_0000)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &tc3_orig,
            ));
        let report = validate_elf_for_flash(
            &stripped_tc.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(report.bmhd_blocks_verified, 1);

        // Stripped RH850 ELF (no section headers)
        let valid_opbt = Rh850OptionBytes::default_u2x().to_bytes();
        let mut stripped_rh = Elf32Builder::new(ET_EXEC, EM_V800);
        stripped_rh
            .entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                RH850_OPBT_ORIGIN,
                &valid_opbt,
            ));
        let rh_report = validate_elf_for_flash(
            &stripped_rh.build(),
            Architecture::Rh850,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert!(rh_report.opbt_verified);

        // Multi-block UCB PT_LOAD segment covering both .bmhd_0 (0xAF40_0000) and .bmhd_0_copy (0xAF40_1000)
        let copy_offset = (TC3XX_UCB_BMHD0_COPY - TC3XX_UCB_BMHD0_ORIG) as usize;
        let build_merged_ucb = |copy_bmhd: &[u8; BMHD_SIZE]| -> Vec<u8> {
            let mut merged = vec![0u8; copy_offset + BMHD_SIZE];
            merged[0..BMHD_SIZE].copy_from_slice(&tc3_orig);
            merged[copy_offset..copy_offset + BMHD_SIZE].copy_from_slice(copy_bmhd);

            let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            b.entry(0x8000_0000)
                .flags(EF_TRICORE_TC162)
                .add_phdr(ProgramHeaderSpec::load_bytes(
                    0x8000_0000,
                    &[0x00, 0x00, 0x00, 0x3c],
                ))
                .add_phdr(ProgramHeaderSpec::load_bytes(TC3XX_UCB_BMHD0_ORIG, &merged));
            let base_elf = b.build();
            let (_, phdrs) = parse_elf32(&base_elf).unwrap();
            let ucb_p_offset = phdrs[1].p_offset;

            let mut sec_orig = progbits_at(".bmhd_0", TC3XX_UCB_BMHD0_ORIG, &[]);
            sec_orig.sh_offset_override = Some(ucb_p_offset);
            sec_orig.sh_size_override = Some(BMHD_SIZE as u32);
            let mut sec_copy = progbits_at(".bmhd_0_copy", TC3XX_UCB_BMHD0_COPY, &[]);
            sec_copy.sh_offset_override = Some(ucb_p_offset + copy_offset as u32);
            sec_copy.sh_size_override = Some(BMHD_SIZE as u32);
            b.add_section(sec_orig).add_section(sec_copy);
            b.build()
        };

        let valid_copy = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();
        let merged_ok = validate_elf_for_flash(
            &build_merged_ucb(&valid_copy),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap();
        assert_eq!(merged_ok.bmhd_blocks_verified, 2);
        assert!(!merged_ok.confirmed_ucb_present);

        // Confirmed .bmhd_0_copy inside the merged PT_LOAD must be rejected
        let confirmed_copy =
            Tc3xxBmhd::with_confirmation(BMI_TC3XX_DEFAULT, 0x8000_0000, CONFIRMATION_CONFIRMED)
                .to_bytes();
        let err = validate_elf_for_flash(
            &build_merged_ucb(&confirmed_copy),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("CONFIRMATION_CONFIRMED"), "{err}");
    }

    #[test]
    fn rejects_stripped_oversized_ucb_pt_load_segment() {
        let tc3_orig = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();
        let confirmed_tail =
            Tc3xxBmhd::with_confirmation(BMI_TC3XX_DEFAULT, 0x8000_0000, CONFIRMATION_CONFIRMED)
                .to_bytes();
        let mut oversized = vec![0u8; BMHD_SIZE * 2];
        oversized[..BMHD_SIZE].copy_from_slice(&tc3_orig);
        oversized[BMHD_SIZE..].copy_from_slice(&confirmed_tail);

        let mut stripped = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        stripped
            .entry(0x8000_0000)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &oversized,
            ));

        let err = validate_elf_for_flash(
            &stripped.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(
            err.contains("cannot be verified without section headers"),
            "{err}"
        );
    }

    #[test]
    fn rejects_unmapped_trailing_bytes_in_ucb_pt_load_with_sections() {
        let tc3_orig = Tc3xxBmhd::new(BMI_TC3XX_DEFAULT, 0x8000_0000).to_bytes();
        let confirmed_tail =
            Tc3xxBmhd::with_confirmation(BMI_TC3XX_DEFAULT, 0x8000_0000, CONFIRMATION_CONFIRMED)
                .to_bytes();
        let mut oversized = vec![0u8; BMHD_SIZE * 2];
        oversized[..BMHD_SIZE].copy_from_slice(&tc3_orig);
        oversized[BMHD_SIZE..].copy_from_slice(&confirmed_tail);

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(EF_TRICORE_TC162)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(
                TC3XX_UCB_BMHD0_ORIG,
                &oversized,
            ));
        let bytes_pre = b.build();
        let (_, phdrs) = parse_elf32(&bytes_pre).unwrap();
        let mut sec_orig = progbits_at(".bmhd_0", TC3XX_UCB_BMHD0_ORIG, &[]);
        sec_orig.sh_offset_override = Some(phdrs[1].p_offset);
        sec_orig.sh_size_override = Some(BMHD_SIZE as u32);
        b.add_section(sec_orig);

        let err = validate_elf_for_flash(
            &b.build(),
            Architecture::TriCore,
            &FlashValidationOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("unverified bytes"), "{err}");
    }
}
