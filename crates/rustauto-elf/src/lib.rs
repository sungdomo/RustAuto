use rustauto_targets::Architecture;

pub const EM_V800: u16 = 36;
pub const EM_TRICORE: u16 = 44;

pub const ET_REL: u16 = 1;
pub const ET_EXEC: u16 = 2;

pub const PT_LOAD: u32 = 1;

pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;
pub const PF_R: u32 = 4;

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
pub struct Elf32ValidationReport {
    pub arch: Architecture,
    pub entry: u32,
    pub load_segments: usize,
    pub total_filesz: u32,
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, String> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| format!("truncated ELF u16 at offset {off}"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| format!("truncated ELF u32 at offset {off}"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub fn parse_elf32(bytes: &[u8]) -> Result<(Elf32Header, Vec<Elf32Phdr>), String> {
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

    let mut phdrs = Vec::new();
    if hdr.e_phnum > 0 {
        if hdr.e_phentsize < 32 {
            return Err(format!("invalid e_phentsize: {}", hdr.e_phentsize));
        }
        let phoff = hdr.e_phoff as usize;
        let entsz = hdr.e_phentsize as usize;
        for idx in 0..hdr.e_phnum as usize {
            let base = phoff + idx * entsz;
            if base + 32 > bytes.len() {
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

pub fn validate_for_arch(
    bytes: &[u8],
    arch: Architecture,
) -> Result<Elf32ValidationReport, String> {
    let (hdr, phdrs) = parse_elf32(bytes)?;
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
    for ph in &phdrs {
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

pub fn extract_text_section_from_rel_elf32(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    if hdr.e_type != ET_REL {
        return Err(format!("expected ET_REL (1), got {}", hdr.e_type));
    }
    if hdr.e_shoff == 0 || hdr.e_shnum == 0 || hdr.e_shentsize < 40 {
        return Err("ELF32 object has no valid section header table".to_string());
    }
    let shoff = hdr.e_shoff as usize;
    let shentsz = hdr.e_shentsize as usize;
    let shnum = hdr.e_shnum as usize;
    let shstrndx = hdr.e_shstrndx as usize;
    if shstrndx >= shnum {
        return Err("invalid e_shstrndx in ELF32 header".to_string());
    }

    let shstr_base = shoff + shstrndx * shentsz;
    if shstr_base + 40 > bytes.len() {
        return Err("shstrtab section header out of bounds".to_string());
    }
    let strtab_off = read_u32_le(bytes, shstr_base + 16)? as usize;
    let strtab_sz = read_u32_le(bytes, shstr_base + 20)? as usize;
    let strtab = bytes
        .get(strtab_off..strtab_off + strtab_sz)
        .ok_or_else(|| "shstrtab data out of bounds".to_string())?;

    let mut fallback_text_subsection: Option<Vec<u8>> = None;
    for idx in 0..shnum {
        let base = shoff + idx * shentsz;
        if base + 40 > bytes.len() {
            return Err(format!("section header {idx} out of bounds"));
        }
        let sh_name = read_u32_le(bytes, base)? as usize;
        let sh_type = read_u32_le(bytes, base + 4)?;
        let sh_offset = read_u32_le(bytes, base + 16)? as usize;
        let sh_size = read_u32_le(bytes, base + 20)? as usize;

        if sh_type == 1 && sh_name < strtab.len() {
            let name_bytes = &strtab[sh_name..];
            let end = name_bytes
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(name_bytes.len());
            let sec_name = &name_bytes[..end];
            if sec_name == b".text" && sh_size > 0 {
                let text = bytes
                    .get(sh_offset..sh_offset + sh_size)
                    .ok_or_else(|| ".text section out of bounds".to_string())?;
                return Ok(text.to_vec());
            }
            if sec_name.starts_with(b".text.") && sh_size > 0 && fallback_text_subsection.is_none()
            {
                let text = bytes
                    .get(sh_offset..sh_offset + sh_size)
                    .ok_or_else(|| ".text.* section out of bounds".to_string())?;
                fallback_text_subsection = Some(text.to_vec());
            }
        }
    }

    fallback_text_subsection
        .ok_or_else(|| "no non-empty .text section found in ELF32 object".to_string())
}

pub fn find_symbol_value_elf32(bytes: &[u8], sym_name: &str) -> Result<Option<u32>, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    if hdr.e_shoff == 0 || hdr.e_shnum == 0 || hdr.e_shentsize < 40 {
        return Err("ELF32 image has no valid section header table".to_string());
    }
    let shoff = hdr.e_shoff as usize;
    let shentsz = hdr.e_shentsize as usize;
    let shnum = hdr.e_shnum as usize;

    for idx in 0..shnum {
        let base = shoff + idx * shentsz;
        if base + 40 > bytes.len() {
            return Err(format!("section header {idx} out of bounds"));
        }
        let sh_type = read_u32_le(bytes, base + 4)?;
        if sh_type != 2 {
            // SHT_SYMTAB = 2
            continue;
        }
        let sym_off = read_u32_le(bytes, base + 16)? as usize;
        let sym_size = read_u32_le(bytes, base + 20)? as usize;
        let str_shndx = read_u32_le(bytes, base + 24)? as usize;
        let sym_entsz = read_u32_le(bytes, base + 36)? as usize;
        if sym_entsz < 16 || str_shndx >= shnum {
            continue;
        }
        let str_hdr = shoff + str_shndx * shentsz;
        if str_hdr + 40 > bytes.len() {
            continue;
        }
        let str_off = read_u32_le(bytes, str_hdr + 16)? as usize;
        let str_size = read_u32_le(bytes, str_hdr + 20)? as usize;
        let strtab = bytes
            .get(str_off..str_off + str_size)
            .ok_or_else(|| "symtab strtab out of bounds".to_string())?;

        let count = sym_size / sym_entsz;
        for s_idx in 0..count {
            let entry = sym_off + s_idx * sym_entsz;
            if entry + 16 > bytes.len() {
                break;
            }
            let st_name = read_u32_le(bytes, entry)? as usize;
            if st_name < strtab.len() {
                let tail = &strtab[st_name..];
                let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
                if &tail[..end] == sym_name.as_bytes() {
                    return Ok(Some(read_u32_le(bytes, entry + 4)?));
                }
            }
        }
    }
    Ok(None)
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
}
