use std::ops::ControlFlow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    TriCore,
    Rh850,
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub mod demangle;
pub use demangle::{
    SymbolMangling, demangle_or_raw, demangle_symbol, demangle_with_suffix, detect_mangling,
    extract_crate_name,
};

pub mod dwarf;
pub use dwarf::{
    BitfieldInfo, DWARF_TOMBSTONE_ADDR, DwarfCompileUnit, DwarfDebugInfo, DwarfMember,
    DwarfResolveError, DwarfVariable, OffsetResolveOutcome, ResolvedSymbol, ResolvedType,
    ScalarEncoding,
};

pub mod map;
pub use map::{
    CrefEntry, CrefTable, DEFAULT_MAX_RETENTION_DEPTH, GcDiscardedSection, LldMapReport,
    LldOverflowMessage, MapInputSection, MapOutputSection, MapPaddingGap, MapSymbol, PaddingKind,
    RetentionChain, RetentionStep, build_retention_chain, parse_gc_sections_log, parse_lld_cref,
    parse_lld_map, parse_lld_overflow_diagnostics,
};

pub mod memory;
pub use memory::{
    DEFAULT_MAX_INCLUDE_DEPTH, DEFAULT_MAX_INCLUDE_FILES, LinkerScriptIncludeOptions,
    MemoryAnalysisOptions, MemoryRegion, MemoryUsageReport, PlacementKind, RegionUsage,
    SectionPlacement, SymbolKind, SymbolPlacement, UnmappedSection, analyze_elf32_memory,
    analyze_elf32_memory_with_options, parse_linker_script_memory,
    parse_linker_script_memory_from_file, parse_linker_script_memory_from_file_with_options,
    resolve_linker_script_includes_from_file,
};

pub const EM_V800: u16 = 36;
pub const EM_TRICORE: u16 = 44;

pub const ET_REL: u16 = 1;
pub const ET_EXEC: u16 = 2;

pub const PT_LOAD: u32 = 1;

/// Maximum allowed `p_memsz` for a single `PT_LOAD` segment (64 MiB).
pub const MAX_LOAD_SEGMENT_BYTES: usize = 64 * 1024 * 1024;
/// Maximum allowed cumulative `p_memsz` across all `PT_LOAD` segments (64 MiB).
pub const MAX_TOTAL_LOAD_BYTES: usize = 64 * 1024 * 1024;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

pub const SHT_PROGBITS: u32 = 1;
pub const SHT_SYMTAB: u32 = 2;
pub const SHT_STRTAB: u32 = 3;
pub const SHT_RELA: u32 = 4;
pub const SHT_NOBITS: u32 = 8;

pub const SHF_WRITE: u32 = 0x1;
pub const SHF_ALLOC: u32 = 0x2;
pub const SHF_EXECINSTR: u32 = 0x4;

pub const STT_OBJECT: u8 = 1;
pub const STT_FUNC: u8 = 2;
pub const STT_FILE: u8 = 4;

pub const STB_LOCAL: u8 = 0;
pub const STB_GLOBAL: u8 = 1;
pub const STB_WEAK: u8 = 2;

pub const SHN_UNDEF: u16 = 0;
pub const SHN_LORESERVE: u16 = 0xff00;
pub const SHN_ABS: u16 = 0xfff1;

const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const ELFCLASS32: u8 = 1;
const ELFDATA2LSB: u8 = 1;
const EV_CURRENT: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Header {
    pub e_type: u16,
    pub e_machine: u16,
    pub e_version: u32,
    pub e_entry: u32,
    pub e_phoff: u32,
    pub e_shoff: u32,
    pub e_flags: u32,
    pub e_ehsize: u16,
    pub e_phentsize: u16,
    pub e_phnum: u16,
    pub e_shentsize: u16,
    pub e_shnum: u16,
    pub e_shstrndx: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Phdr {
    pub p_type: u32,
    pub p_offset: u32,
    pub p_vaddr: u32,
    pub p_paddr: u32,
    pub p_filesz: u32,
    pub p_memsz: u32,
    pub p_flags: u32,
    pub p_align: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Shdr {
    pub name: String,
    pub sh_name: u32,
    pub sh_type: u32,
    pub sh_flags: u32,
    pub sh_addr: u32,
    pub sh_offset: u32,
    pub sh_size: u32,
    pub sh_link: u32,
    pub sh_info: u32,
    pub sh_addralign: u32,
    pub sh_entsize: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32Sym {
    pub name: String,
    pub st_name: u32,
    pub st_value: u32,
    pub st_size: u32,
    pub st_info: u8,
    pub st_other: u8,
    pub st_shndx: u16,
}

impl Elf32Sym {
    pub fn st_type(&self) -> u8 {
        self.st_info & 0x0f
    }

    pub fn st_bind(&self) -> u8 {
        self.st_info >> 4
    }
}

/// Zero-allocation borrowed view of an ELF32 `.symtab` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Elf32SymRef<'a> {
    pub name: &'a [u8],
    pub st_name: u32,
    pub st_value: u32,
    pub st_size: u32,
    pub st_info: u8,
    pub st_other: u8,
    pub st_shndx: u16,
}

impl Elf32SymRef<'_> {
    pub fn st_type(&self) -> u8 {
        self.st_info & 0x0f
    }

    pub fn st_bind(&self) -> u8 {
        self.st_info >> 4
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf32ValidationReport {
    pub arch: Architecture,
    pub entry: u32,
    pub load_segments: usize,
    pub total_filesz: u32,
}

pub fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, String> {
    let slice = off
        .checked_add(2)
        .and_then(|end| bytes.get(off..end))
        .ok_or_else(|| format!("truncated ELF u16 at offset {off}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

pub fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = off
        .checked_add(4)
        .and_then(|end| bytes.get(off..end))
        .ok_or_else(|| format!("truncated ELF u32 at offset {off}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub fn read_cstr_bytes(strtab: &[u8], off: usize) -> &[u8] {
    if off >= strtab.len() {
        return &[];
    }
    let tail = &strtab[off..];
    let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    &tail[..end]
}

pub fn read_cstr(strtab: &[u8], off: usize) -> String {
    String::from_utf8_lossy(read_cstr_bytes(strtab, off)).into_owned()
}

pub fn parse_elf32_header(bytes: &[u8]) -> Result<Elf32Header, String> {
    if bytes.len() < 52 {
        return Err(format!("ELF buffer too small: {} bytes", bytes.len()));
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err("invalid ELF magic bytes".to_string());
    }
    if bytes[4] != ELFCLASS32 {
        return Err(format!("expected ELFCLASS32 (1), got {}", bytes[4]));
    }
    if bytes[5] != ELFDATA2LSB {
        return Err(format!("expected ELFDATA2LSB (1), got {}", bytes[5]));
    }
    if bytes[6] != EV_CURRENT {
        return Err(format!("invalid ELF ident version: {}", bytes[6]));
    }

    let hdr = Elf32Header {
        e_type: read_u16_le(bytes, 16)?,
        e_machine: read_u16_le(bytes, 18)?,
        e_version: read_u32_le(bytes, 20)?,
        e_entry: read_u32_le(bytes, 24)?,
        e_phoff: read_u32_le(bytes, 28)?,
        e_shoff: read_u32_le(bytes, 32)?,
        e_flags: read_u32_le(bytes, 36)?,
        e_ehsize: read_u16_le(bytes, 40)?,
        e_phentsize: read_u16_le(bytes, 42)?,
        e_phnum: read_u16_le(bytes, 44)?,
        e_shentsize: read_u16_le(bytes, 46)?,
        e_shnum: read_u16_le(bytes, 48)?,
        e_shstrndx: read_u16_le(bytes, 50)?,
    };

    if hdr.e_ehsize != 52 {
        return Err(format!("unexpected e_ehsize: {}", hdr.e_ehsize));
    }
    Ok(hdr)
}

pub fn parse_elf32(bytes: &[u8]) -> Result<(Elf32Header, Vec<Elf32Phdr>), String> {
    let hdr = parse_elf32_header(bytes)?;

    let mut phdrs = Vec::new();
    if hdr.e_phnum > 0 {
        if hdr.e_phentsize < 32 {
            return Err(format!("invalid e_phentsize: {}", hdr.e_phentsize));
        }
        let phoff = hdr.e_phoff as usize;
        let entsz = hdr.e_phentsize as usize;
        let phnum = hdr.e_phnum as usize;
        let ph_table_end = phnum
            .checked_mul(entsz)
            .and_then(|sz| phoff.checked_add(sz))
            .ok_or_else(|| "program header table offset overflow".to_string())?;
        if ph_table_end > bytes.len() {
            return Err("program header table out of bounds".to_string());
        }
        for idx in 0..phnum {
            let base = idx
                .checked_mul(entsz)
                .and_then(|rel| phoff.checked_add(rel))
                .ok_or_else(|| format!("program header {idx} offset overflow"))?;
            let end = base
                .checked_add(32)
                .ok_or_else(|| format!("program header {idx} out of bounds"))?;
            if end > bytes.len() {
                return Err(format!("program header {idx} out of bounds"));
            }
            phdrs.push(Elf32Phdr {
                p_type: read_u32_le(bytes, base)?,
                p_offset: read_u32_le(bytes, base + 4)?,
                p_vaddr: read_u32_le(bytes, base + 8)?,
                p_paddr: read_u32_le(bytes, base + 12)?,
                p_filesz: read_u32_le(bytes, base + 16)?,
                p_memsz: read_u32_le(bytes, base + 20)?,
                p_flags: read_u32_le(bytes, base + 24)?,
                p_align: read_u32_le(bytes, base + 28)?,
            });
        }
    }

    Ok((hdr, phdrs))
}

pub(crate) fn validate_parsed_elf32(
    bytes: &[u8],
    hdr: &Elf32Header,
    phdrs: &[Elf32Phdr],
    arch: Architecture,
) -> Result<Elf32ValidationReport, String> {
    let expected_machine = match arch {
        Architecture::TriCore => EM_TRICORE,
        Architecture::Rh850 => EM_V800,
    };

    if hdr.e_machine != expected_machine {
        return Err(format!(
            "e_machine mismatch for {:?}: expected {expected_machine}, got {}",
            arch, hdr.e_machine
        ));
    }

    if hdr.e_type != ET_EXEC && hdr.e_type != ET_REL {
        return Err(format!("unexpected e_type: {}", hdr.e_type));
    }

    let mut load_segments = 0usize;
    let mut total_filesz = 0u32;
    for ph in phdrs {
        if ph.p_type == PT_LOAD {
            load_segments += 1;
            if ph.p_memsz < ph.p_filesz {
                return Err("PT_LOAD segment has p_memsz < p_filesz".to_string());
            }
            let end = ph
                .p_offset
                .checked_add(ph.p_filesz)
                .ok_or_else(|| "PT_LOAD segment offset overflow".to_string())?;
            if (end as usize) > bytes.len() {
                return Err("PT_LOAD segment extends past EOF".to_string());
            }
            if ph.p_align > 1 && (ph.p_vaddr % ph.p_align) != (ph.p_offset % ph.p_align) {
                return Err("PT_LOAD segment vaddr/offset alignment mismatch".to_string());
            }
            total_filesz = total_filesz.saturating_add(ph.p_filesz);
        }
    }

    if hdr.e_type == ET_EXEC && load_segments == 0 {
        return Err("ET_EXEC image has zero PT_LOAD segments".to_string());
    }

    Ok(Elf32ValidationReport {
        arch,
        entry: hdr.e_entry,
        load_segments,
        total_filesz,
    })
}

/// Extracts all non-empty `PT_LOAD` segments from an ELF32 image, zero-padding each
/// segment up to `p_memsz`, while enforcing per-segment and cumulative size limits.
pub fn extract_elf32_load_segments(elf_bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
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

pub fn validate_for_arch(
    bytes: &[u8],
    arch: Architecture,
) -> Result<Elf32ValidationReport, String> {
    let (hdr, phdrs) = parse_elf32(bytes)?;
    validate_parsed_elf32(bytes, &hdr, &phdrs, arch)
}

pub fn parse_elf32_sections(bytes: &[u8], hdr: &Elf32Header) -> Result<Vec<Elf32Shdr>, String> {
    if hdr.e_shoff == 0 || hdr.e_shnum == 0 || hdr.e_shentsize < 40 {
        return Err("ELF32 image has no valid section header table".to_string());
    }
    let shoff = hdr.e_shoff as usize;
    let shentsz = hdr.e_shentsize as usize;
    let shnum = hdr.e_shnum as usize;

    let sh_table_end = shnum
        .checked_mul(shentsz)
        .and_then(|sz| shoff.checked_add(sz))
        .ok_or_else(|| "section header table offset overflow".to_string())?;
    if sh_table_end > bytes.len() {
        return Err("section header table out of bounds".to_string());
    }

    let mut sections = Vec::with_capacity(shnum);
    for idx in 0..shnum {
        let base = idx
            .checked_mul(shentsz)
            .and_then(|rel| shoff.checked_add(rel))
            .ok_or_else(|| format!("section header {idx} offset overflow"))?;
        let end = base
            .checked_add(40)
            .ok_or_else(|| format!("section header {idx} out of bounds"))?;
        if end > bytes.len() {
            return Err(format!("section header {idx} out of bounds"));
        }
        sections.push(Elf32Shdr {
            name: String::new(),
            sh_name: read_u32_le(bytes, base)?,
            sh_type: read_u32_le(bytes, base + 4)?,
            sh_flags: read_u32_le(bytes, base + 8)?,
            sh_addr: read_u32_le(bytes, base + 12)?,
            sh_offset: read_u32_le(bytes, base + 16)?,
            sh_size: read_u32_le(bytes, base + 20)?,
            sh_link: read_u32_le(bytes, base + 24)?,
            sh_info: read_u32_le(bytes, base + 28)?,
            sh_addralign: read_u32_le(bytes, base + 32)?,
            sh_entsize: read_u32_le(bytes, base + 36)?,
        });
    }

    let shstrndx = hdr.e_shstrndx as usize;
    if shstrndx != 0 && shstrndx < sections.len() {
        let shstr_off = sections[shstrndx].sh_offset as usize;
        let shstr_sz = sections[shstrndx].sh_size as usize;
        if let Some(shstrtab) = shstr_off
            .checked_add(shstr_sz)
            .and_then(|end| bytes.get(shstr_off..end))
        {
            for sh in &mut sections {
                sh.name = read_cstr(shstrtab, sh.sh_name as usize);
            }
        }
    }

    Ok(sections)
}

/// Scan the first valid `.symtab` section in `sections` without allocating
/// a `Vec<Elf32Sym>` or per-symbol `String`s.
///
/// Validates full `.strtab` and `.symtab` bounds before invoking `visitor`, so
/// truncated tables always return an error even when `visitor` stops early.
pub fn visit_elf32_symbols<'a, F>(
    bytes: &'a [u8],
    sections: &[Elf32Shdr],
    mut visitor: F,
) -> Result<(), String>
where
    F: FnMut(Elf32SymRef<'a>) -> ControlFlow<()>,
{
    for sh in sections {
        if sh.sh_type != SHT_SYMTAB || sh.sh_entsize < 16 {
            continue;
        }
        let link_idx = sh.sh_link as usize;
        if link_idx >= sections.len() || sections[link_idx].sh_type != SHT_STRTAB {
            continue;
        }
        let str_off = sections[link_idx].sh_offset as usize;
        let str_sz = sections[link_idx].sh_size as usize;
        let strtab = str_off
            .checked_add(str_sz)
            .and_then(|end| bytes.get(str_off..end))
            .ok_or_else(|| "symtab strtab out of bounds".to_string())?;

        let sym_off = sh.sh_offset as usize;
        let sym_end = sym_off
            .checked_add(sh.sh_size as usize)
            .ok_or_else(|| "symbol table offset overflow".to_string())?;
        if sym_end > bytes.len() {
            return Err("symbol table out of bounds".to_string());
        }
        let sym_entsz = sh.sh_entsize as usize;
        let count = (sh.sh_size / sh.sh_entsize) as usize;
        for idx in 0..count {
            let entry = idx
                .checked_mul(sym_entsz)
                .and_then(|rel| sym_off.checked_add(rel))
                .ok_or_else(|| format!("symbol table entry {idx} offset overflow"))?;
            let end = entry
                .checked_add(16)
                .ok_or_else(|| format!("symbol table entry {idx} out of bounds"))?;
            if end > bytes.len() {
                return Err(format!("symbol table entry {idx} out of bounds"));
            }
            let st_name = read_u32_le(bytes, entry)?;
            let st_value = read_u32_le(bytes, entry + 4)?;
            let st_size = read_u32_le(bytes, entry + 8)?;
            let st_info = bytes[entry + 12];
            let st_other = bytes[entry + 13];
            let st_shndx = read_u16_le(bytes, entry + 14)?;
            let sym = Elf32SymRef {
                name: read_cstr_bytes(strtab, st_name as usize),
                st_name,
                st_value,
                st_size,
                st_info,
                st_other,
                st_shndx,
            };
            if visitor(sym).is_break() {
                break;
            }
        }
        break;
    }
    Ok(())
}

pub fn parse_elf32_symbols(bytes: &[u8], sections: &[Elf32Shdr]) -> Result<Vec<Elf32Sym>, String> {
    let mut syms = Vec::new();
    visit_elf32_symbols(bytes, sections, |sym| {
        syms.push(Elf32Sym {
            name: String::from_utf8_lossy(sym.name).into_owned(),
            st_name: sym.st_name,
            st_value: sym.st_value,
            st_size: sym.st_size,
            st_info: sym.st_info,
            st_other: sym.st_other,
            st_shndx: sym.st_shndx,
        });
        ControlFlow::Continue(())
    })?;
    Ok(syms)
}

pub fn extract_text_section_from_rel_elf32(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    if hdr.e_type != ET_REL {
        return Err(format!("expected ET_REL (1), got {}", hdr.e_type));
    }
    let sections = parse_elf32_sections(bytes, &hdr)?;
    let shstrndx = hdr.e_shstrndx as usize;
    if shstrndx >= sections.len() {
        return Err("invalid e_shstrndx in ELF32 header".to_string());
    }
    let shstr_off = sections[shstrndx].sh_offset as usize;
    let shstr_sz = sections[shstrndx].sh_size as usize;
    if shstr_off
        .checked_add(shstr_sz)
        .and_then(|end| bytes.get(shstr_off..end))
        .is_none()
    {
        return Err("shstrtab data out of bounds".to_string());
    }

    let mut fallback_text_subsection: Option<Vec<u8>> = None;
    for sh in &sections {
        if sh.sh_type == SHT_PROGBITS && sh.sh_size > 0 {
            if sh.name == ".text" {
                let off = sh.sh_offset as usize;
                let text = off
                    .checked_add(sh.sh_size as usize)
                    .and_then(|end| bytes.get(off..end))
                    .ok_or_else(|| ".text section out of bounds".to_string())?;
                return Ok(text.to_vec());
            }
            if sh.name.starts_with(".text.") && fallback_text_subsection.is_none() {
                let off = sh.sh_offset as usize;
                let text = off
                    .checked_add(sh.sh_size as usize)
                    .and_then(|end| bytes.get(off..end))
                    .ok_or_else(|| ".text.* section out of bounds".to_string())?;
                fallback_text_subsection = Some(text.to_vec());
            }
        }
    }

    fallback_text_subsection
        .ok_or_else(|| "no non-empty .text section found in ELF32 object".to_string())
}

/// Resolve multiple defined symbol names in a single zero-allocation pass over `.symtab`.
///
/// Skips undefined (`SHN_UNDEF`) entries, preserves first-match semantics when
/// `.symtab` contains duplicate symbol names, and stops scanning as soon as all
/// requested names have been matched.
pub fn find_symbol_values_elf32(
    bytes: &[u8],
    sym_names: &[&str],
) -> Result<Vec<Option<u32>>, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    let sections = parse_elf32_sections(bytes, &hdr)?;
    let mut results = vec![None; sym_names.len()];
    let mut remaining = sym_names.len();

    visit_elf32_symbols(bytes, &sections, |sym| {
        if remaining == 0 {
            return ControlFlow::Break(());
        }
        if sym.st_shndx == SHN_UNDEF {
            return ControlFlow::Continue(());
        }
        for (slot, target) in results.iter_mut().zip(sym_names.iter()) {
            if slot.is_none() && sym.name == target.as_bytes() {
                *slot = Some(sym.st_value);
                remaining -= 1;
            }
        }
        if remaining == 0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;

    Ok(results)
}

/// Resolve a single defined symbol name to its runtime VMA (`st_value`), skipping
/// undefined (`SHN_UNDEF`) entries.
pub fn find_symbol_value_elf32(bytes: &[u8], sym_name: &str) -> Result<Option<u32>, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    let sections = parse_elf32_sections(bytes, &hdr)?;
    let target = sym_name.as_bytes();
    let mut found = None;
    visit_elf32_symbols(bytes, &sections, |sym| {
        if sym.st_shndx == SHN_UNDEF {
            return ControlFlow::Continue(());
        }
        if sym.name == target {
            found = Some(sym.st_value);
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;
    Ok(found)
}

/// Find the owning `PT_LOAD` program header for a non-`SHT_NOBITS` section using
/// the canonical two-pass matching rules (file offset + VMA range first, then
/// VMA range within `p_filesz` for synthetic ELFs).
///
/// Returns `None` if no loadable `PT_LOAD` segment backs the section.
pub(crate) fn find_section_pt_load<'a>(
    sh: &Elf32Shdr,
    phdrs: &'a [Elf32Phdr],
) -> Option<&'a Elf32Phdr> {
    if sh.sh_type == SHT_NOBITS {
        return None;
    }

    let vma = u64::from(sh.sh_addr);
    let size = u64::from(sh.sh_size);
    let off = u64::from(sh.sh_offset);

    // First pass: match by both file offset range and virtual address range.
    for ph in phdrs {
        if ph.p_type != PT_LOAD || ph.p_filesz == 0 || ph.p_memsz < ph.p_filesz {
            continue;
        }
        let ph_off = u64::from(ph.p_offset);
        let ph_filesz = u64::from(ph.p_filesz);
        let ph_vaddr = u64::from(ph.p_vaddr);
        let ph_memsz = u64::from(ph.p_memsz);

        let in_file = off >= ph_off
            && off
                .checked_add(size)
                .is_some_and(|end| end <= ph_off.saturating_add(ph_filesz));
        let in_vaddr = vma >= ph_vaddr
            && vma
                .checked_add(size)
                .is_some_and(|end| end <= ph_vaddr.saturating_add(ph_memsz));

        if in_file && in_vaddr {
            return Some(ph);
        }
    }

    // Fallback pass: match by virtual address range within `p_filesz` (for synthetic
    // ELFs where section file offsets are laid out separately from phdr payloads).
    for ph in phdrs {
        if ph.p_type != PT_LOAD || ph.p_filesz == 0 || ph.p_memsz < ph.p_filesz {
            continue;
        }
        let ph_vaddr = u64::from(ph.p_vaddr);
        let ph_filesz = u64::from(ph.p_filesz);

        let in_vaddr = vma >= ph_vaddr
            && vma
                .checked_add(size)
                .is_some_and(|end| end <= ph_vaddr.saturating_add(ph_filesz));
        if in_vaddr {
            return Some(ph);
        }
    }

    None
}

/// A defined ELF32 symbol resolved to its physical Load Memory Address (LMA)
/// within a file-backed `PT_LOAD` segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLoadableSymbol {
    /// Runtime virtual address (`st_value`).
    pub vma: u32,
    /// Physical load address (`p_paddr + (st_value - p_vaddr)`).
    pub lma: u32,
    /// Declared ELF symbol size (`st_size`).
    pub size: u32,
    /// Exclusive upper bound of the owning `PT_LOAD` segment's file-backed LMA range
    /// (`p_paddr + p_filesz`).
    pub segment_lma_end: u64,
    /// Owning section name (empty if `SHN_ABS` or `.shstrtab` is absent).
    pub section_name: String,
}

impl ResolvedLoadableSymbol {
    /// Number of loadable flash bytes remaining from `self.lma` to the end of
    /// the owning `PT_LOAD` segment's `p_filesz`.
    #[must_use]
    pub fn available_loadable_bytes(&self) -> u64 {
        self.segment_lma_end.saturating_sub(u64::from(self.lma))
    }

    /// Validate that a write span of `width` bytes starting at `self.lma` stays
    /// inside the owning `PT_LOAD` segment's `p_filesz` bounds.
    pub fn validate_span(&self, sym_name: &str, width: u64) -> Result<(), String> {
        if width == 0 {
            return Err(format!("symbol '{sym_name}' write width must be > 0"));
        }
        let end = u64::from(self.lma).checked_add(width).ok_or_else(|| {
            format!(
                "symbol '{sym_name}' (VMA 0x{:08x}, LMA 0x{:08x}, {width} bytes) overflows address calculation",
                self.vma, self.lma
            )
        })?;
        if end > 0x1_0000_0000 {
            return Err(format!(
                "symbol '{sym_name}' (VMA 0x{:08x}, LMA 0x{:08x}, {width} bytes) overflows 32-bit address space",
                self.vma, self.lma
            ));
        }
        if end > self.segment_lma_end {
            return Err(format!(
                "symbol '{sym_name}' (VMA 0x{:08x}, LMA 0x{:08x}) write span 0x{:08x}..0x{end:08x} ({width} bytes) extends past PT_LOAD p_filesz end 0x{:08x}",
                self.vma, self.lma, self.lma, self.segment_lma_end
            ));
        }
        Ok(())
    }
}

fn format_section_label(sh: &Elf32Shdr, shndx: u16) -> String {
    if sh.name.is_empty() {
        format!("<section #{shndx}>")
    } else {
        sh.name.clone()
    }
}

fn translate_symbol_in_pt_load(
    sym_name: &str,
    st_value: u32,
    st_size: u32,
    ph: &Elf32Phdr,
    section_name: String,
    section_desc: &str,
) -> Result<ResolvedLoadableSymbol, String> {
    let vma = u64::from(st_value);
    let ph_vaddr = u64::from(ph.p_vaddr);
    let ph_filesz = u64::from(ph.p_filesz);
    let ph_paddr = u64::from(ph.p_paddr);

    let ph_vaddr_file_end = ph_vaddr.checked_add(ph_filesz).ok_or_else(|| {
        format!(
            "symbol '{sym_name}' at VMA 0x{st_value:08x} in {section_desc} has overflowing PT_LOAD VMA range"
        )
    })?;
    if vma < ph_vaddr || vma >= ph_vaddr_file_end {
        return Err(format!(
            "symbol '{sym_name}' at VMA 0x{st_value:08x} in {section_desc} falls outside owning PT_LOAD file-backed range 0x{ph_vaddr:08x}..0x{ph_vaddr_file_end:08x}"
        ));
    }

    if st_size > 0 {
        let sym_end = vma.checked_add(u64::from(st_size)).ok_or_else(|| {
            format!(
                "symbol '{sym_name}' at VMA 0x{st_value:08x} (size {st_size} bytes) overflows address calculation"
            )
        })?;
        if sym_end > ph_vaddr_file_end {
            return Err(format!(
                "symbol '{sym_name}' at VMA 0x{st_value:08x}..0x{sym_end:08x} ({st_size} bytes) in {section_desc} extends past PT_LOAD p_vaddr + p_filesz (0x{ph_vaddr_file_end:08x})"
            ));
        }
    }

    let offset_in_seg = vma - ph_vaddr;
    let lma_u64 = ph_paddr.checked_add(offset_in_seg).ok_or_else(|| {
        format!("symbol '{sym_name}' at VMA 0x{st_value:08x} overflows physical LMA calculation")
    })?;
    let segment_lma_end = ph_paddr.checked_add(ph_filesz).ok_or_else(|| {
        format!("symbol '{sym_name}' at VMA 0x{st_value:08x} has overflowing PT_LOAD LMA range")
    })?;
    if lma_u64 > u64::from(u32::MAX) || segment_lma_end > 0x1_0000_0000 {
        return Err(format!(
            "symbol '{sym_name}' at VMA 0x{st_value:08x} translates to out-of-range 32-bit LMA 0x{lma_u64:08x}"
        ));
    }

    Ok(ResolvedLoadableSymbol {
        vma: st_value,
        lma: lma_u64 as u32,
        size: st_size,
        segment_lma_end,
        section_name,
    })
}

/// Resolve multiple defined ELF32 symbols to their validated physical LMAs
/// within owning `PT_LOAD` segments in a single pass over `.symtab`.
///
/// - Skips undefined (`SHN_UNDEF`) symbols, returning `None` if no defined entry exists.
/// - Rejects symbols in `SHT_NOBITS` sections, non-`SHF_ALLOC` sections, sections not
///   backed by a file-backed `PT_LOAD` segment, reserved non-loadable section indices,
///   or symbols whose VMA/span extends past `p_vaddr + p_filesz`.
pub fn resolve_loadable_symbols_elf32(
    bytes: &[u8],
    sym_names: &[&str],
) -> Result<Vec<Option<ResolvedLoadableSymbol>>, String> {
    let (hdr, phdrs) = parse_elf32(bytes)?;
    let sections = parse_elf32_sections(bytes, &hdr)?;

    #[derive(Clone, Copy)]
    struct RawMatch {
        st_value: u32,
        st_size: u32,
        st_shndx: u16,
    }

    let mut raw_matches: Vec<Option<RawMatch>> = vec![None; sym_names.len()];
    let mut remaining = sym_names.len();

    visit_elf32_symbols(bytes, &sections, |sym| {
        if remaining == 0 {
            return ControlFlow::Break(());
        }
        if sym.st_shndx == SHN_UNDEF {
            return ControlFlow::Continue(());
        }
        for (slot, target) in raw_matches.iter_mut().zip(sym_names.iter()) {
            if slot.is_none() && sym.name == target.as_bytes() {
                *slot = Some(RawMatch {
                    st_value: sym.st_value,
                    st_size: sym.st_size,
                    st_shndx: sym.st_shndx,
                });
                remaining -= 1;
            }
        }
        if remaining == 0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })?;

    let mut resolved = Vec::with_capacity(sym_names.len());
    for (&name, raw) in sym_names.iter().zip(raw_matches) {
        let Some(m) = raw else {
            resolved.push(None);
            continue;
        };

        if m.st_shndx == SHN_ABS {
            let vma = u64::from(m.st_value);
            let owning_ph = phdrs.iter().find(|ph| {
                if ph.p_type != PT_LOAD || ph.p_filesz == 0 || ph.p_memsz < ph.p_filesz {
                    return false;
                }
                let ph_vaddr = u64::from(ph.p_vaddr);
                let ph_filesz = u64::from(ph.p_filesz);
                vma >= ph_vaddr && vma < ph_vaddr.saturating_add(ph_filesz)
            });
            let ph = owning_ph.ok_or_else(|| {
                format!(
                    "symbol '{name}' at VMA 0x{:08x} (SHN_ABS) is not backed by any loadable PT_LOAD segment",
                    m.st_value
                )
            })?;
            let sym_lma = translate_symbol_in_pt_load(
                name,
                m.st_value,
                m.st_size,
                ph,
                String::new(),
                "SHN_ABS",
            )?;
            resolved.push(Some(sym_lma));
            continue;
        }

        if m.st_shndx >= SHN_LORESERVE {
            return Err(format!(
                "symbol '{name}' at VMA 0x{:08x} has non-loadable reserved section index 0x{:04x}",
                m.st_value, m.st_shndx
            ));
        }

        let sh = sections.get(m.st_shndx as usize).ok_or_else(|| {
            format!(
                "symbol '{name}' at VMA 0x{:08x} references out-of-range section index {}",
                m.st_value, m.st_shndx
            )
        })?;
        let sec_label = format_section_label(sh, m.st_shndx);

        if sh.sh_type == SHT_NOBITS {
            return Err(format!(
                "symbol '{name}' at VMA 0x{:08x} is in SHT_NOBITS section '{sec_label}' and has no loadable flash address",
                m.st_value
            ));
        }
        if (sh.sh_flags & SHF_ALLOC) == 0 {
            return Err(format!(
                "symbol '{name}' at VMA 0x{:08x} is in non-SHF_ALLOC section '{sec_label}' and has no loadable flash address",
                m.st_value
            ));
        }

        let ph = find_section_pt_load(sh, &phdrs).ok_or_else(|| {
            format!(
                "symbol '{name}' at VMA 0x{:08x} in section '{sec_label}' is not backed by any loadable PT_LOAD segment",
                m.st_value
            )
        })?;

        let section_desc = format!("section '{sec_label}'");
        let sym_lma = translate_symbol_in_pt_load(
            name,
            m.st_value,
            m.st_size,
            ph,
            sh.name.clone(),
            &section_desc,
        )?;
        resolved.push(Some(sym_lma));
    }

    Ok(resolved)
}

/// Resolve a single defined ELF32 symbol to its validated physical LMA within
/// its owning `PT_LOAD` segment.
pub fn resolve_loadable_symbol_elf32(
    bytes: &[u8],
    sym_name: &str,
) -> Result<Option<ResolvedLoadableSymbol>, String> {
    let mut results = resolve_loadable_symbols_elf32(bytes, &[sym_name])?;
    Ok(results.pop().flatten())
}

pub fn build_minimal_exec_elf32(
    machine: u16,
    flags: u32,
    entry: u32,
    load_vaddr: u32,
    code: &[u8],
) -> Vec<u8> {
    const CODE_OFFSET: u32 = 0x100;
    let total_len = CODE_OFFSET as usize + code.len();
    let mut buf = vec![0u8; total_len];

    // e_ident (16 bytes)
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS32;
    buf[5] = ELFDATA2LSB;
    buf[6] = EV_CURRENT;

    // Elf32_Ehdr fields
    buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
    buf[18..20].copy_from_slice(&machine.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
    buf[24..28].copy_from_slice(&entry.to_le_bytes());
    buf[28..32].copy_from_slice(&52u32.to_le_bytes()); // e_phoff
    buf[32..36].copy_from_slice(&0u32.to_le_bytes()); // e_shoff
    buf[36..40].copy_from_slice(&flags.to_le_bytes());
    buf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
    buf[42..44].copy_from_slice(&32u16.to_le_bytes()); // e_phentsize
    buf[44..46].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
    buf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize

    // Elf32_Phdr at offset 52 (32 bytes)
    let ph = &mut buf[52..84];
    ph[0..4].copy_from_slice(&PT_LOAD.to_le_bytes());
    ph[4..8].copy_from_slice(&CODE_OFFSET.to_le_bytes());
    ph[8..12].copy_from_slice(&load_vaddr.to_le_bytes());
    ph[12..16].copy_from_slice(&load_vaddr.to_le_bytes());
    ph[16..20].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[20..24].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[24..28].copy_from_slice(&(PF_R | PF_X).to_le_bytes());
    ph[28..32].copy_from_slice(&0x100u32.to_le_bytes()); // p_align matches offset 0x100

    buf[CODE_OFFSET as usize..].copy_from_slice(code);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_and_validate_tricore_elf() {
        let code = [0x00, 0x00, 0x00, 0x3c]; // nop; j 0
        let elf = build_minimal_exec_elf32(EM_TRICORE, 0, 0x8000_0000, 0x8000_0000, &code);
        let report = validate_for_arch(&elf, Architecture::TriCore).unwrap();
        assert_eq!(report.entry, 0x8000_0000);
        assert_eq!(report.load_segments, 1);
        assert_eq!(report.total_filesz, 4);
    }

    #[test]
    fn build_and_validate_rh850_elf() {
        let code = [0x00, 0x00]; // nop
        let elf = build_minimal_exec_elf32(EM_V800, 0, 0x0000_0000, 0x0000_0000, &code);
        let report = validate_for_arch(&elf, Architecture::Rh850).unwrap();
        assert_eq!(report.entry, 0);
        assert_eq!(report.load_segments, 1);
    }

    #[test]
    fn rejects_wrong_machine_or_magic() {
        let elf = build_minimal_exec_elf32(EM_TRICORE, 0, 0x8000_0000, 0x8000_0000, &[0, 0]);
        let err = validate_for_arch(&elf, Architecture::Rh850).unwrap_err();
        assert!(err.contains("e_machine mismatch"), "{err}");

        let mut corrupted = elf;
        corrupted[0] = b'X';
        let err2 = validate_for_arch(&corrupted, Architecture::TriCore).unwrap_err();
        assert!(err2.contains("magic"), "{err2}");
    }

    #[test]
    fn validate_parsed_elf32_matches_validate_for_arch_on_valid_and_invalid_inputs() {
        let valid = build_minimal_exec_elf32(EM_TRICORE, 0, 0x8000_0000, 0x8000_0000, &[0; 4]);
        let (hdr, phdrs) = parse_elf32(&valid).unwrap();
        assert_eq!(
            validate_parsed_elf32(&valid, &hdr, &phdrs, Architecture::TriCore),
            validate_for_arch(&valid, Architecture::TriCore)
        );
        assert_eq!(
            validate_parsed_elf32(&valid, &hdr, &phdrs, Architecture::Rh850),
            validate_for_arch(&valid, Architecture::Rh850)
        );

        // Zero PT_LOAD segments on ET_EXEC.
        let no_load = test_support::Elf32Builder::new(ET_EXEC, EM_TRICORE).build();
        let (hdr, phdrs) = parse_elf32(&no_load).unwrap();
        assert_eq!(
            validate_parsed_elf32(&no_load, &hdr, &phdrs, Architecture::TriCore),
            validate_for_arch(&no_load, Architecture::TriCore)
        );

        // PT_LOAD with p_memsz < p_filesz.
        let mut bad_memsz_hdr = hdr.clone();
        bad_memsz_hdr.e_type = ET_EXEC;
        let bad_phdr = Elf32Phdr {
            p_type: PT_LOAD,
            p_offset: 0,
            p_vaddr: 0x8000_0000,
            p_paddr: 0x8000_0000,
            p_filesz: 16,
            p_memsz: 8,
            p_flags: PF_R | PF_X,
            p_align: 4,
        };
        let err = validate_parsed_elf32(&valid, &bad_memsz_hdr, &[bad_phdr], Architecture::TriCore)
            .unwrap_err();
        assert!(err.contains("p_memsz < p_filesz"), "{err}");

        // PT_LOAD alignment mismatch.
        let bad_align_phdr = Elf32Phdr {
            p_type: PT_LOAD,
            p_offset: 2,
            p_vaddr: 0x8000_0000,
            p_paddr: 0x8000_0000,
            p_filesz: 4,
            p_memsz: 4,
            p_flags: PF_R | PF_X,
            p_align: 4,
        };
        let err = validate_parsed_elf32(
            &valid,
            &bad_memsz_hdr,
            &[bad_align_phdr],
            Architecture::TriCore,
        )
        .unwrap_err();
        assert!(err.contains("alignment mismatch"), "{err}");
    }

    fn build_test_rel_elf32(e_shstrndx_override: Option<u16>) -> Vec<u8> {
        let mut builder = test_support::Elf32Builder::new(ET_REL, EM_TRICORE);
        let text_idx = builder.add_text(0, SHF_EXECINSTR, &[0x82, 0x52, 0x00, 0x90]);
        builder
            .add_func_symbol("foo", 0x0, 4, text_idx)
            .add_func_symbol("bar", 0x10, 8, text_idx);
        if let Some(shstrndx) = e_shstrndx_override {
            builder.shstrndx_override(shstrndx);
        }
        builder.build()
    }

    #[test]
    fn parse_sections_and_symbols_preserve_indices() {
        let elf = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        assert_eq!(sections.len(), 5);
        assert_eq!(sections[0].name, "");
        assert_eq!(sections[1].name, ".text");
        assert_eq!(sections[1].sh_type, SHT_PROGBITS);
        assert_eq!(sections[2].name, ".symtab");
        assert_eq!(sections[2].sh_type, SHT_SYMTAB);
        assert_eq!(sections[3].name, ".strtab");
        assert_eq!(sections[4].name, ".shstrtab");

        let syms = parse_elf32_symbols(&elf, &sections).unwrap();
        assert_eq!(syms.len(), 3);
        // Index 0 must remain STN_UNDEF for 1:1 relocation symbol indexing.
        assert_eq!(syms[0].name, "");
        assert_eq!(syms[0].st_shndx, 0);
        assert_eq!(syms[1].name, "foo");
        assert_eq!(syms[1].st_value, 0x0);
        assert_eq!(syms[1].st_size, 4);
        assert_eq!(syms[1].st_type(), STT_FUNC);
        assert_eq!(syms[2].name, "bar");
        assert_eq!(syms[2].st_value, 0x10);
        assert_eq!(syms[2].st_size, 8);

        assert_eq!(
            extract_text_section_from_rel_elf32(&elf).unwrap(),
            vec![0x82, 0x52, 0x00, 0x90]
        );
        assert_eq!(find_symbol_value_elf32(&elf, "bar").unwrap(), Some(0x10));
        assert_eq!(find_symbol_value_elf32(&elf, "missing").unwrap(), None);
    }

    #[test]
    fn rejects_truncated_section_table() {
        let mut elf = build_test_rel_elf32(None);
        elf.truncate(elf.len() - 10);
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let err = parse_elf32_sections(&elf, &hdr).unwrap_err();
        assert!(err.contains("out of bounds"), "{err}");
    }

    #[test]
    fn rejects_oversized_symtab_without_allocating() {
        // Synthetic 172-byte ELF32 (EM_TRICORE=44): SHT_NULL, 1-byte SHT_STRTAB,
        // and SHT_SYMTAB with sh_link=1, sh_entsize=16, sh_offset=0, sh_size=0xFFFF_FFF0.
        let mut buf = vec![0u8; 52 + 3 * 40];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS32;
        buf[5] = ELFDATA2LSB;
        buf[6] = EV_CURRENT;
        buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&52u32.to_le_bytes()); // e_shoff
        buf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        buf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize
        buf[48..50].copy_from_slice(&3u16.to_le_bytes()); // e_shnum

        // Section 1: 1-byte SHT_STRTAB at offset 0
        let s1 = &mut buf[52 + 40..52 + 80];
        s1[4..8].copy_from_slice(&SHT_STRTAB.to_le_bytes());
        s1[20..24].copy_from_slice(&1u32.to_le_bytes());
        s1[32..36].copy_from_slice(&1u32.to_le_bytes());

        // Section 2: oversized SHT_SYMTAB
        let s2 = &mut buf[52 + 80..52 + 120];
        s2[4..8].copy_from_slice(&SHT_SYMTAB.to_le_bytes());
        s2[20..24].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        s2[24..28].copy_from_slice(&1u32.to_le_bytes()); // sh_link
        s2[32..36].copy_from_slice(&4u32.to_le_bytes()); // sh_addralign
        s2[36..40].copy_from_slice(&16u32.to_le_bytes()); // sh_entsize

        assert_eq!(buf.len(), 172);
        let (hdr, _) = parse_elf32(&buf).unwrap();
        let sections = parse_elf32_sections(&buf, &hdr).unwrap();
        let err = parse_elf32_symbols(&buf, &sections).unwrap_err();
        assert!(err.contains("symbol table out of bounds"), "{err}");

        let err2 = find_symbol_value_elf32(&buf, "_halt").unwrap_err();
        assert!(err2.contains("symbol table out of bounds"), "{err2}");
    }

    #[test]
    fn rejects_oversized_section_header_table_without_allocating() {
        let mut buf = vec![0u8; 52];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS32;
        buf[5] = ELFDATA2LSB;
        buf[6] = EV_CURRENT;
        buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
        buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&52u32.to_le_bytes()); // e_shoff
        buf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        buf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize
        buf[48..50].copy_from_slice(&u16::MAX.to_le_bytes()); // e_shnum

        let (hdr, _) = parse_elf32(&buf).unwrap();
        let err = parse_elf32_sections(&buf, &hdr).unwrap_err();
        assert!(err.contains("section header table out of bounds"), "{err}");
    }

    #[test]
    fn handles_missing_or_invalid_shstrndx_cleanly() {
        // Invalid e_shstrndx (>= e_shnum): parse_elf32_sections leaves names empty,
        // find_symbol_value_elf32 still succeeds, extract_text_section_from_rel_elf32 rejects.
        let invalid_shstr = build_test_rel_elf32(Some(99));
        let (hdr, _) = parse_elf32(&invalid_shstr).unwrap();
        let sections = parse_elf32_sections(&invalid_shstr, &hdr).unwrap();
        assert_eq!(sections.len(), 5);
        assert!(sections.iter().all(|s| s.name.is_empty()));
        assert_eq!(
            find_symbol_value_elf32(&invalid_shstr, "bar").unwrap(),
            Some(0x10)
        );
        let err = extract_text_section_from_rel_elf32(&invalid_shstr).unwrap_err();
        assert!(err.contains("e_shstrndx"), "{err}");

        // Missing .shstrtab (e_shstrndx == 0): find_symbol_value_elf32 still works.
        let no_shstr = build_test_rel_elf32(Some(0));
        assert_eq!(
            find_symbol_value_elf32(&no_shstr, "foo").unwrap(),
            Some(0x0)
        );
    }

    #[test]
    fn elf32_builder_supports_segments_multi_text_sections_and_symbols() {
        use test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, SHN_ABS, STB_GLOBAL, SectionSpec,
            SymbolSpec,
        };

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .entry(0x8000_0000)
            .flags(0x0010_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_fill(0x7001_0000, 8, 0x100, 0xAA));

        let idx_a = builder.add_text_section(
            ".text.alpha",
            0x8000_0000,
            SHF_EXECINSTR | SHF_ALLOC,
            &[0x00, 0x00],
        );
        let idx_b = builder.add_text_section(
            ".text.beta",
            0x8000_0100,
            SHF_EXECINSTR | SHF_ALLOC,
            &[0x00, 0x3c],
        );
        builder
            .add_func_symbol("alpha", 0x8000_0000, 2, idx_a)
            .add_symbol(SymbolSpec::typed(
                "beta_obj",
                0x8000_0100,
                2,
                (STB_GLOBAL << 4) | 1,
                idx_b,
            ))
            .add_abs_symbol("__stack_top", 0x7002_0000)
            .add_section(SectionSpec::progbits(".custom", &[1, 2, 3, 4]));

        let (elf, shoff) = builder.build_with_shoff();
        let (hdr, phdrs) = parse_elf32(&elf).unwrap();
        assert_eq!(hdr.e_type, ET_EXEC);
        assert_eq!(hdr.e_machine, EM_TRICORE);
        assert_eq!(hdr.e_entry, 0x8000_0000);
        assert_eq!(hdr.e_flags, 0x0010_0000);
        assert_eq!(hdr.e_shoff as usize, shoff);
        assert_eq!(phdrs.len(), 2);
        assert_eq!(phdrs[0].p_vaddr, 0x8000_0000);
        assert_eq!(phdrs[0].p_filesz, 4);
        assert_eq!(phdrs[1].p_paddr, 0x7001_0000);
        assert_eq!(phdrs[1].p_filesz, 8);
        assert_eq!(phdrs[1].p_memsz, 0x100);
        assert_eq!(
            &elf[phdrs[1].p_offset as usize..phdrs[1].p_offset as usize + 8],
            &[0xAA; 8]
        );

        let report = validate_for_arch(&elf, Architecture::TriCore).unwrap();
        assert_eq!(report.load_segments, 2);
        assert_eq!(report.total_filesz, 12);

        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let names: Vec<&str> = sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "",
                ".text.alpha",
                ".text.beta",
                ".symtab",
                ".strtab",
                ".shstrtab",
                ".custom"
            ]
        );

        let syms = parse_elf32_symbols(&elf, &sections).unwrap();
        assert_eq!(syms.len(), 4);
        assert_eq!(syms[0].name, "");
        assert_eq!(syms[0].st_shndx, 0);
        assert_eq!(syms[1].name, "alpha");
        assert_eq!(syms[1].st_shndx, idx_a);
        assert_eq!(syms[2].name, "beta_obj");
        assert_eq!(syms[2].st_shndx, idx_b);
        assert_eq!(syms[3].name, "__stack_top");
        assert_eq!(syms[3].st_value, 0x7002_0000);
        assert_eq!(syms[3].st_shndx, SHN_ABS);
    }

    #[test]
    fn parse_elf32_rejects_program_header_offset_overflow() {
        let make_header = |phoff: u32, phentsize: u16, phnum: u16| {
            let mut buf = vec![0u8; 52];
            buf[0..4].copy_from_slice(&ELF_MAGIC);
            buf[4] = ELFCLASS32;
            buf[5] = ELFDATA2LSB;
            buf[6] = EV_CURRENT;
            buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
            buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
            buf[20..24].copy_from_slice(&1u32.to_le_bytes());
            buf[28..32].copy_from_slice(&phoff.to_le_bytes());
            buf[40..42].copy_from_slice(&52u16.to_le_bytes());
            buf[42..44].copy_from_slice(&phentsize.to_le_bytes());
            buf[44..46].copy_from_slice(&phnum.to_le_bytes());
            buf
        };

        let wrap_phoff = make_header(u32::MAX, 32, 2);
        assert!(parse_elf32(&wrap_phoff).is_err());

        let mul_overflow = make_header(52, 0xFFFF, 0xFFFF);
        assert!(parse_elf32(&mul_overflow).is_err());
    }

    #[test]
    fn read_cstr_bytes_handles_valid_unterminated_and_out_of_bounds() {
        let strtab = b"\0alpha\0beta";
        assert_eq!(read_cstr_bytes(strtab, 0), b"");
        assert_eq!(read_cstr_bytes(strtab, 1), b"alpha");
        assert_eq!(read_cstr_bytes(strtab, 7), b"beta");
        assert_eq!(read_cstr_bytes(strtab, strtab.len()), b"");
        assert_eq!(read_cstr_bytes(strtab, strtab.len() + 42), b"");
    }

    #[test]
    fn find_symbol_values_elf32_batch_duplicates_and_early_stop() {
        let mut builder = test_support::Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let text_idx = builder.add_text(0x8000_0000, SHF_EXECINSTR, &[0x00, 0x00, 0x00, 0x3c]);
        builder
            .add_func_symbol("_halt", 0x8000_0010, 4, text_idx)
            .add_func_symbol("dup_sym", 0x8000_0020, 4, text_idx)
            .add_func_symbol("dup_sym", 0x8000_0099, 4, text_idx)
            .add_func_symbol("HIL_MAILBOX", 0x7000_1000, 64, text_idx);
        let elf = builder.build();

        // Batch resolution preserves first-match semantics and handles duplicate queries.
        let vals = find_symbol_values_elf32(
            &elf,
            &["HIL_MAILBOX", "dup_sym", "missing", "_halt", "dup_sym"],
        )
        .unwrap();
        assert_eq!(
            vals,
            vec![
                Some(0x7000_1000),
                Some(0x8000_0020),
                None,
                Some(0x8000_0010),
                Some(0x8000_0020),
            ]
        );
        assert_eq!(
            find_symbol_value_elf32(&elf, "dup_sym").unwrap(),
            Some(0x8000_0020)
        );
        assert_eq!(
            find_symbol_values_elf32(&elf, &[]).unwrap(),
            Vec::<Option<u32>>::new()
        );

        // visit_elf32_symbols stops early when ControlFlow::Break(()) is returned.
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let mut visited = 0usize;
        visit_elf32_symbols(&elf, &sections, |sym| {
            visited += 1;
            if sym.name == b"_halt" {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap();
        // Index 0 is STN_UNDEF, index 1 is "_halt".
        assert_eq!(visited, 2);

        // Missing .shstrtab (e_shstrndx == 0) still resolves symbols cleanly.
        let no_shstr = build_test_rel_elf32(Some(0));
        assert_eq!(
            find_symbol_values_elf32(&no_shstr, &["bar", "foo"]).unwrap(),
            vec![Some(0x10), Some(0x0)]
        );
    }

    #[test]
    fn find_symbol_values_validates_bounds_before_early_return_and_handles_oob_st_name() {
        // 1. Out-of-bounds st_name offset is treated as empty byte slice without error.
        let mut elf = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let symtab = sections.iter().find(|s| s.sh_type == SHT_SYMTAB).unwrap();
        let sym1_off = symtab.sh_offset as usize + symtab.sh_entsize as usize;
        // Overwrite sym[1] ("foo") st_name with an out-of-bounds offset.
        elf[sym1_off..sym1_off + 4].copy_from_slice(&0xFFFF_0000u32.to_le_bytes());
        assert_eq!(
            find_symbol_values_elf32(&elf, &["foo", "bar"]).unwrap(),
            vec![None, Some(0x10)]
        );

        // 2. Truncated .symtab must fail even if the first symbol matches.
        let mut trunc_sym = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&trunc_sym).unwrap();
        let sections = parse_elf32_sections(&trunc_sym, &hdr).unwrap();
        let symtab_idx = sections
            .iter()
            .position(|s| s.sh_type == SHT_SYMTAB)
            .unwrap();
        let sym_shdr_off = hdr.e_shoff as usize + symtab_idx * hdr.e_shentsize as usize;
        // Inflate sh_size past EOF while keeping the first entries valid.
        trunc_sym[sym_shdr_off + 20..sym_shdr_off + 24]
            .copy_from_slice(&0x0010_0000u32.to_le_bytes());
        let err = find_symbol_values_elf32(&trunc_sym, &["foo"]).unwrap_err();
        assert!(err.contains("symbol table out of bounds"), "{err}");
        let err_single = find_symbol_value_elf32(&trunc_sym, "foo").unwrap_err();
        assert!(
            err_single.contains("symbol table out of bounds"),
            "{err_single}"
        );

        // 3. Truncated .strtab must fail with "symtab strtab out of bounds".
        let mut trunc_str = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&trunc_str).unwrap();
        let sections = parse_elf32_sections(&trunc_str, &hdr).unwrap();
        let strtab_idx = sections
            .iter()
            .find(|s| s.sh_type == SHT_SYMTAB)
            .unwrap()
            .sh_link as usize;
        let str_shdr_off = hdr.e_shoff as usize + strtab_idx * hdr.e_shentsize as usize;
        trunc_str[str_shdr_off + 20..str_shdr_off + 24]
            .copy_from_slice(&0x0010_0000u32.to_le_bytes());
        let err_str = find_symbol_values_elf32(&trunc_str, &[]).unwrap_err();
        assert!(err_str.contains("symtab strtab out of bounds"), "{err_str}");
    }

    #[test]
    fn parse_elf32_symbols_handles_oob_st_name_and_rejects_truncated_strtab() {
        // 1. Out-of-bounds st_name offset is treated as an empty string while preserving indexing.
        let mut elf = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let symtab = sections.iter().find(|s| s.sh_type == SHT_SYMTAB).unwrap();
        let sym1_off = symtab.sh_offset as usize + symtab.sh_entsize as usize;
        // Overwrite sym[1] ("foo") st_name with an out-of-bounds offset.
        elf[sym1_off..sym1_off + 4].copy_from_slice(&0xFFFF_0000u32.to_le_bytes());

        let syms = parse_elf32_symbols(&elf, &sections).unwrap();
        assert_eq!(syms.len(), 3);
        assert_eq!(syms[0].name, "");
        assert_eq!(syms[0].st_shndx, 0);
        assert_eq!(syms[1].name, "");
        assert_eq!(syms[1].st_name, 0xFFFF_0000);
        assert_eq!(syms[1].st_value, 0x0);
        assert_eq!(syms[2].name, "bar");
        assert_eq!(syms[2].st_value, 0x10);

        // 2. Truncated .strtab must fail with "symtab strtab out of bounds".
        let mut trunc_str = build_test_rel_elf32(None);
        let (hdr, _) = parse_elf32(&trunc_str).unwrap();
        let mut sections = parse_elf32_sections(&trunc_str, &hdr).unwrap();
        let strtab_idx = sections
            .iter()
            .find(|s| s.sh_type == SHT_SYMTAB)
            .unwrap()
            .sh_link as usize;
        let str_shdr_off = hdr.e_shoff as usize + strtab_idx * hdr.e_shentsize as usize;
        trunc_str[str_shdr_off + 20..str_shdr_off + 24]
            .copy_from_slice(&0x0010_0000u32.to_le_bytes());
        sections = parse_elf32_sections(&trunc_str, &hdr).unwrap();
        let err_str = parse_elf32_symbols(&trunc_str, &sections).unwrap_err();
        assert!(err_str.contains("symtab strtab out of bounds"), "{err_str}");
    }

    #[test]
    fn extract_elf32_load_segments_rejects_single_segment_above_limit() {
        use test_support::{Elf32Builder, ProgramHeaderSpec};

        let oversized = (MAX_LOAD_SEGMENT_BYTES as u32) + 1;
        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec::raw(
            PT_LOAD,
            0,
            0x8000_0000,
            0,
            oversized,
        ));
        let elf = builder.build();

        let err = extract_elf32_load_segments(&elf).unwrap_err();
        assert!(err.contains(&oversized.to_string()), "{err}");
        assert!(err.contains(&MAX_LOAD_SEGMENT_BYTES.to_string()), "{err}");
    }

    #[test]
    fn extract_elf32_load_segments_rejects_cumulative_size_above_limit() {
        use test_support::{Elf32Builder, ProgramHeaderSpec};

        let half_plus_page = (MAX_TOTAL_LOAD_BYTES / 2 + 4096) as u32;
        assert!((half_plus_page as usize) <= MAX_LOAD_SEGMENT_BYTES);
        let mut builder = Elf32Builder::new(ET_EXEC, EM_V800);
        builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::raw(
                PT_LOAD,
                0,
                0x1000_0000,
                0,
                half_plus_page,
            ))
            .add_phdr(ProgramHeaderSpec {
                p_flags: PF_R | PF_W,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x2000_0000, 0, half_plus_page)
            });
        let elf = builder.build();

        let err = extract_elf32_load_segments(&elf).unwrap_err();
        assert!(err.contains("cumulative"), "{err}");
        assert!(err.contains(&MAX_TOTAL_LOAD_BYTES.to_string()), "{err}");
    }

    #[test]
    fn extract_elf32_load_segments_rejects_memsz_less_than_filesz() {
        use test_support::{Elf32Builder, ProgramHeaderSpec, SegmentPayload};

        // Zero p_memsz with non-zero p_filesz must fail before skipping empty segments.
        let mut zero_memsz_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        zero_memsz_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec {
                payload: SegmentPayload::Bytes(vec![1, 2, 3, 4]),
                ..ProgramHeaderSpec::raw(PT_LOAD, 84, 0x8000_0000, 4, 0)
            });
        let err = extract_elf32_load_segments(&zero_memsz_builder.build()).unwrap_err();
        assert_eq!(err, "PT_LOAD segment 0 has p_memsz < p_filesz");

        // Non-zero p_memsz < p_filesz must also fail with the standardized message.
        let mut smaller_memsz_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        smaller_memsz_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec {
                payload: SegmentPayload::Bytes(vec![1, 2, 3, 4, 5, 6, 7, 8]),
                ..ProgramHeaderSpec::raw(PT_LOAD, 84, 0x8000_0000, 8, 4)
            });
        let err2 = extract_elf32_load_segments(&smaller_memsz_builder.build()).unwrap_err();
        assert_eq!(err2, "PT_LOAD segment 0 has p_memsz < p_filesz");
    }

    #[test]
    fn extract_elf32_load_segments_checks_32bit_wraparound_and_exact_boundary() {
        use test_support::{Elf32Builder, ProgramHeaderSpec};

        // Physical address wraparound.
        let mut paddr_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        paddr_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec {
                p_vaddr: 0x8000_0000,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x2000)
            });
        let err = extract_elf32_load_segments(&paddr_builder.build()).unwrap_err();
        assert!(err.contains("physical address wraps 32-bit space"), "{err}");

        // Virtual address wraparound.
        let mut vaddr_builder = Elf32Builder::new(ET_EXEC, EM_V800);
        vaddr_builder
            .entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec {
                p_vaddr: 0xFFFF_F000,
                ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x0000_0000, 0, 0x2000)
            });
        let err = extract_elf32_load_segments(&vaddr_builder.build()).unwrap_err();
        assert!(err.contains("virtual address wraps 32-bit space"), "{err}");

        // Exact 0xFFFF_FFFF boundary does not wrap and is accepted.
        let mut exact_builder = Elf32Builder::new(ET_EXEC, EM_V800);
        exact_builder
            .entry(0xFFFF_F000)
            .add_phdr(ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x1000));
        let segs = extract_elf32_load_segments(&exact_builder.build()).unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].0, 0xFFFF_F000);
        assert_eq!(segs[0].1.len(), 0x1000);
        assert!(segs[0].1.iter().all(|&b| b == 0));
    }

    #[test]
    fn extract_elf32_load_segments_handles_paddr_fallback_bss_padding_and_eof() {
        use test_support::{Elf32Builder, ProgramHeaderSpec};

        let code = [0xAA, 0xBB, 0xCC, 0xDD];
        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .entry(0x8000_0000)
            // Non-PT_LOAD segment is skipped.
            .add_phdr(ProgramHeaderSpec::raw(2, 0, 0x9000_0000, 0, 16))
            // Zero-size PT_LOAD segment is skipped.
            .add_phdr(ProgramHeaderSpec::raw(PT_LOAD, 0, 0x7000_0000, 0, 0))
            // Non-zero p_paddr preferred over p_vaddr, with .bss zero-padding.
            .add_phdr(ProgramHeaderSpec {
                p_vaddr: 0x7001_0000,
                p_paddr: 0x8001_0000,
                p_memsz: 12,
                p_align: 4,
                ..ProgramHeaderSpec::load_bytes(0x7001_0000, &code)
            })
            // p_paddr == 0 falls back to p_vaddr, with .bss zero-padding.
            .add_phdr(ProgramHeaderSpec {
                p_paddr: 0,
                p_memsz: 8,
                p_align: 4,
                ..ProgramHeaderSpec::load_bytes(0xFE00_0000, &[0x7F, 0x00, 0x00, 0x00])
            });
        let segs = extract_elf32_load_segments(&builder.build()).unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].0, 0x8001_0000);
        assert_eq!(
            segs[0].1,
            vec![0xAA, 0xBB, 0xCC, 0xDD, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(segs[1].0, 0xFE00_0000);
        assert_eq!(segs[1].1, vec![0x7F, 0x00, 0x00, 0x00, 0, 0, 0, 0]);

        // Segment extending past EOF is rejected.
        let mut eof_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        eof_builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::raw(PT_LOAD, 0x1000, 0x8000_0000, 16, 16));
        let err = extract_elf32_load_segments(&eof_builder.build()).unwrap_err();
        assert_eq!(err, "PT_LOAD segment 0 extends past EOF");
    }

    #[test]
    fn find_symbol_skips_shn_undef_and_preserves_defined_vmas() {
        use test_support::{Elf32Builder, ProgramHeaderSpec, STB_GLOBAL, SymbolSpec};

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let code = [0x00u8; 16];
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let text_idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        // Purely undefined external symbol (st_shndx == SHN_UNDEF).
        b.add_symbol(SymbolSpec {
            name: "ext_undef".to_string(),
            st_value: 0,
            st_size: 0,
            st_info: (STB_GLOBAL << 4) | STT_OBJECT,
            st_other: 0,
            st_shndx: SHN_UNDEF,
        });
        // Undefined entry preceding a defined entry of the same name.
        b.add_symbol(SymbolSpec {
            name: "shadowed_sym".to_string(),
            st_value: 0,
            st_size: 0,
            st_info: (STB_GLOBAL << 4) | STT_FUNC,
            st_other: 0,
            st_shndx: SHN_UNDEF,
        });
        b.add_func_symbol("shadowed_sym", 0x8000_0008, 4, text_idx);
        b.add_abs_symbol("__stack_top", 0x7002_0000);
        let elf = b.build();

        assert_eq!(find_symbol_value_elf32(&elf, "ext_undef").unwrap(), None);
        assert_eq!(
            find_symbol_value_elf32(&elf, "shadowed_sym").unwrap(),
            Some(0x8000_0008)
        );
        assert_eq!(
            find_symbol_value_elf32(&elf, "__stack_top").unwrap(),
            Some(0x7002_0000)
        );
        assert_eq!(
            find_symbol_values_elf32(&elf, &["ext_undef", "shadowed_sym", "__stack_top"]).unwrap(),
            vec![None, Some(0x8000_0008), Some(0x7002_0000)]
        );
    }

    #[test]
    fn resolve_loadable_symbols_translates_relocated_lma_and_rejects_non_loadable() {
        use test_support::{
            Elf32Builder, ProgramHeaderSpec, STB_GLOBAL, SectionSpec, SegmentPayload, SymbolSpec,
        };

        let code = [0x11u8; 32];
        let data = [0x22u8; 32];
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
            .add_phdr(ProgramHeaderSpec {
                p_type: PT_LOAD,
                p_offset: None,
                p_vaddr: 0x7000_0000,
                p_paddr: 0x8000_1000,
                p_filesz: data.len() as u32,
                p_memsz: 0x80, // 32B .data + 96B .bss tail
                p_flags: PF_R | PF_W,
                p_align: 4,
                payload: SegmentPayload::Bytes(data.to_vec()),
            });

        let text_idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
        let data_idx = b.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &data);
        // Elf32Builder emits: [0: NULL, 1: .text, 2: .data, 3: .symtab, 4: .strtab, 5: .shstrtab, 6..: extra sections]
        b.add_section(SectionSpec::nobits(
            ".bss",
            SHF_ALLOC | SHF_WRITE,
            0x7000_0020,
            0x60,
        ));
        let bss_idx: u16 = 6;
        b.add_section(SectionSpec::progbits(".comment", b"RustAuto"));
        let comment_idx: u16 = 7;
        let mut unmapped_sec = SectionSpec::progbits(".unmapped", &[0x33; 8]);
        unmapped_sec.sh_addr = 0x9000_0000;
        unmapped_sec.sh_flags = SHF_ALLOC;
        b.add_section(unmapped_sec);
        let unmapped_idx: u16 = 8;

        b.add_symbol(SymbolSpec::typed(
            "g_cal",
            0x7000_000C,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_edge_unsized",
            0x7000_001E,
            0,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_straddle_sized",
            0x7000_001E,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_past_filesz",
            0x7000_0024,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_bss",
            0x7000_0020,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            bss_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_comment",
            0,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            comment_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_unmapped",
            0x9000_0000,
            4,
            (STB_GLOBAL << 4) | STT_OBJECT,
            unmapped_idx,
        ));
        b.add_symbol(SymbolSpec::typed(
            "g_undef",
            0,
            0,
            (STB_GLOBAL << 4) | STT_OBJECT,
            SHN_UNDEF,
        ));
        b.add_abs_symbol("abs_in_data", 0x7000_0004);
        b.add_abs_symbol("abs_out_of_load", 0x7002_0000);
        b.add_func_symbol("fn_in_text", 0x8000_0004, 4, text_idx);
        let elf = b.build();

        // Relocated .data symbol translates VMA -> LMA.
        let cal = resolve_loadable_symbol_elf32(&elf, "g_cal")
            .unwrap()
            .expect("g_cal should resolve");
        assert_eq!(cal.vma, 0x7000_000C);
        assert_eq!(cal.lma, 0x8000_100C);
        assert_eq!(cal.size, 4);
        assert_eq!(cal.segment_lma_end, 0x8000_1020);
        assert_eq!(cal.available_loadable_bytes(), 20);
        assert_eq!(cal.section_name, ".data");
        assert!(cal.validate_span("g_cal", 4).is_ok());

        // SHN_ABS inside PT_LOAD translates VMA -> LMA; outside PT_LOAD is rejected.
        let abs_ok = resolve_loadable_symbol_elf32(&elf, "abs_in_data")
            .unwrap()
            .expect("abs_in_data should resolve");
        assert_eq!(abs_ok.lma, 0x8000_1004);
        let abs_err = resolve_loadable_symbol_elf32(&elf, "abs_out_of_load").unwrap_err();
        assert!(abs_err.contains("abs_out_of_load"), "{abs_err}");
        assert!(abs_err.contains("PT_LOAD"), "{abs_err}");

        // SHN_UNDEF returns None.
        assert_eq!(
            resolve_loadable_symbol_elf32(&elf, "g_undef").unwrap(),
            None
        );

        // Unsized symbol near end of p_filesz resolves, then validate_span catches straddling write.
        let edge = resolve_loadable_symbol_elf32(&elf, "g_edge_unsized")
            .unwrap()
            .expect("g_edge_unsized should resolve");
        assert_eq!(edge.lma, 0x8000_101E);
        assert_eq!(edge.available_loadable_bytes(), 2);
        assert!(edge.validate_span("g_edge_unsized", 2).is_ok());
        let span_err = edge.validate_span("g_edge_unsized", 4).unwrap_err();
        assert!(span_err.contains("g_edge_unsized"), "{span_err}");
        assert!(span_err.contains("p_filesz"), "{span_err}");

        // Sized symbol straddling p_vaddr + p_filesz is rejected immediately.
        let straddle_err = resolve_loadable_symbol_elf32(&elf, "g_straddle_sized").unwrap_err();
        assert!(straddle_err.contains("g_straddle_sized"), "{straddle_err}");
        assert!(straddle_err.contains("p_filesz"), "{straddle_err}");

        // Symbol past p_vaddr + p_filesz is rejected.
        let past_err = resolve_loadable_symbol_elf32(&elf, "g_past_filesz").unwrap_err();
        assert!(past_err.contains("g_past_filesz"), "{past_err}");
        assert!(past_err.contains("PT_LOAD"), "{past_err}");

        // SHT_NOBITS (.bss) is rejected.
        let bss_err = resolve_loadable_symbol_elf32(&elf, "g_bss").unwrap_err();
        assert!(bss_err.contains("g_bss"), "{bss_err}");
        assert!(bss_err.contains("SHT_NOBITS"), "{bss_err}");
        assert!(bss_err.contains(".bss"), "{bss_err}");

        // Non-SHF_ALLOC (.comment) is rejected.
        let comment_err = resolve_loadable_symbol_elf32(&elf, "g_comment").unwrap_err();
        assert!(comment_err.contains("g_comment"), "{comment_err}");
        assert!(comment_err.contains("non-SHF_ALLOC"), "{comment_err}");

        // SHF_ALLOC without backing PT_LOAD is rejected.
        let unmapped_err = resolve_loadable_symbol_elf32(&elf, "g_unmapped").unwrap_err();
        assert!(unmapped_err.contains("g_unmapped"), "{unmapped_err}");
        assert!(unmapped_err.contains("PT_LOAD"), "{unmapped_err}");
    }
}
