use crate::{
    ELF_MAGIC, ELFCLASS32, ELFDATA2LSB, EV_CURRENT, PF_R, PF_X, PT_LOAD, SHT_PROGBITS, SHT_STRTAB,
    SHT_SYMTAB, STT_FUNC,
};

pub const SHF_ALLOC: u32 = 0x2;
pub const SHN_ABS: u16 = 0xFFF1;
pub const STB_GLOBAL: u8 = 1;
pub const SHT_NOBITS: u32 = 8;

#[derive(Debug, Clone)]
pub enum SegmentPayload {
    /// No payload bytes are emitted for this program header; `p_offset` is written verbatim.
    None,
    /// Explicit payload bytes emitted into the image.
    Bytes(Vec<u8>),
    /// Repeated fill byte of length `p_filesz` emitted into the image.
    Fill(u8),
}

#[derive(Debug, Clone)]
pub struct ProgramHeaderSpec {
    pub p_type: u32,
    pub p_offset: Option<u32>,
    pub p_vaddr: u32,
    pub p_paddr: u32,
    pub p_filesz: u32,
    pub p_memsz: u32,
    pub p_flags: u32,
    pub p_align: u32,
    pub payload: SegmentPayload,
}

impl ProgramHeaderSpec {
    pub fn load_bytes(vaddr: u32, data: &[u8]) -> Self {
        let len = data.len() as u32;
        Self {
            p_type: PT_LOAD,
            p_offset: None,
            p_vaddr: vaddr,
            p_paddr: vaddr,
            p_filesz: len,
            p_memsz: len,
            p_flags: PF_R | PF_X,
            p_align: 0x100,
            payload: SegmentPayload::Bytes(data.to_vec()),
        }
    }

    pub fn load_fill(paddr: u32, filesz: u32, memsz: u32, fill: u8) -> Self {
        Self {
            p_type: PT_LOAD,
            p_offset: None,
            p_vaddr: paddr,
            p_paddr: paddr,
            p_filesz: filesz,
            p_memsz: memsz,
            p_flags: PF_R | PF_X,
            p_align: 4,
            payload: SegmentPayload::Fill(fill),
        }
    }

    pub fn raw(p_type: u32, p_offset: u32, p_paddr: u32, p_filesz: u32, p_memsz: u32) -> Self {
        Self {
            p_type,
            p_offset: Some(p_offset),
            p_vaddr: p_paddr,
            p_paddr,
            p_filesz,
            p_memsz,
            p_flags: PF_R | PF_X,
            p_align: 4,
            payload: SegmentPayload::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SectionSpec {
    pub name: String,
    pub sh_type: u32,
    pub sh_flags: u32,
    pub sh_addr: u32,
    pub sh_link: u32,
    pub sh_info: u32,
    pub sh_addralign: u32,
    pub sh_entsize: u32,
    pub data: Vec<u8>,
    pub sh_offset_override: Option<u32>,
    pub sh_size_override: Option<u32>,
}

impl SectionSpec {
    pub fn progbits(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.to_string(),
            sh_type: SHT_PROGBITS,
            sh_flags: 0,
            sh_addr: 0,
            sh_link: 0,
            sh_info: 0,
            sh_addralign: 1,
            sh_entsize: 0,
            data: data.to_vec(),
            sh_offset_override: None,
            sh_size_override: None,
        }
    }

    pub fn nobits(name: &str, sh_flags: u32, sh_addr: u32, sh_size: u32) -> Self {
        Self {
            name: name.to_string(),
            sh_type: SHT_NOBITS,
            sh_flags,
            sh_addr,
            sh_link: 0,
            sh_info: 0,
            sh_addralign: 1,
            sh_entsize: 0,
            data: Vec::new(),
            sh_offset_override: Some(0),
            sh_size_override: Some(sh_size),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SymbolSpec {
    pub name: String,
    pub st_value: u32,
    pub st_size: u32,
    pub st_info: u8,
    pub st_other: u8,
    pub st_shndx: u16,
}

impl SymbolSpec {
    pub fn func(name: &str, st_value: u32, st_size: u32, st_shndx: u16) -> Self {
        Self {
            name: name.to_string(),
            st_value,
            st_size,
            st_info: (STB_GLOBAL << 4) | STT_FUNC,
            st_other: 0,
            st_shndx,
        }
    }

    pub fn typed(name: &str, st_value: u32, st_size: u32, st_info: u8, st_shndx: u16) -> Self {
        Self {
            name: name.to_string(),
            st_value,
            st_size,
            st_info,
            st_other: 0,
            st_shndx,
        }
    }

    pub fn abs(name: &str, st_value: u32) -> Self {
        Self {
            name: name.to_string(),
            st_value,
            st_size: 0,
            st_info: STB_GLOBAL << 4,
            st_other: 0,
            st_shndx: SHN_ABS,
        }
    }
}

#[derive(Debug, Clone)]
struct TextSection {
    name: String,
    sh_addr: u32,
    sh_flags: u32,
    data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Elf32Builder {
    e_type: u16,
    e_machine: u16,
    e_entry: u32,
    e_flags: u32,
    e_shstrndx_override: Option<u16>,
    force_symtab: bool,
    phdrs: Vec<ProgramHeaderSpec>,
    extra_zero_payload: usize,
    text_sections: Vec<TextSection>,
    symbols: Vec<SymbolSpec>,
    sections: Vec<SectionSpec>,
}

impl Elf32Builder {
    pub fn new(e_type: u16, e_machine: u16) -> Self {
        Self {
            e_type,
            e_machine,
            e_entry: 0,
            e_flags: 0,
            e_shstrndx_override: None,
            force_symtab: false,
            phdrs: Vec::new(),
            extra_zero_payload: 0,
            text_sections: Vec::new(),
            symbols: Vec::new(),
            sections: Vec::new(),
        }
    }

    pub fn entry(&mut self, e_entry: u32) -> &mut Self {
        self.e_entry = e_entry;
        self
    }

    pub fn flags(&mut self, e_flags: u32) -> &mut Self {
        self.e_flags = e_flags;
        self
    }

    pub fn shstrndx_override(&mut self, shstrndx: u16) -> &mut Self {
        self.e_shstrndx_override = Some(shstrndx);
        self
    }

    pub fn with_symtab(&mut self) -> &mut Self {
        self.force_symtab = true;
        self
    }

    pub fn add_phdr(&mut self, phdr: ProgramHeaderSpec) -> &mut Self {
        self.phdrs.push(phdr);
        self
    }

    pub fn extra_zero_payload(&mut self, len: usize) -> &mut Self {
        self.extra_zero_payload = len;
        self
    }

    pub fn add_text(&mut self, sh_addr: u32, sh_flags: u32, data: &[u8]) -> u16 {
        self.add_text_section(".text", sh_addr, sh_flags, data)
    }

    pub fn add_text_section(
        &mut self,
        name: &str,
        sh_addr: u32,
        sh_flags: u32,
        data: &[u8],
    ) -> u16 {
        self.text_sections.push(TextSection {
            name: name.to_string(),
            sh_addr,
            sh_flags,
            data: data.to_vec(),
        });
        self.text_sections.len() as u16
    }

    pub fn add_section(&mut self, section: SectionSpec) -> &mut Self {
        self.sections.push(section);
        self
    }

    pub fn add_func_symbol(
        &mut self,
        name: &str,
        st_value: u32,
        st_size: u32,
        st_shndx: u16,
    ) -> &mut Self {
        self.symbols
            .push(SymbolSpec::func(name, st_value, st_size, st_shndx));
        self
    }

    pub fn add_symbol(&mut self, sym: SymbolSpec) -> &mut Self {
        self.symbols.push(sym);
        self
    }

    pub fn add_abs_symbol(&mut self, name: &str, st_value: u32) -> &mut Self {
        self.symbols.push(SymbolSpec::abs(name, st_value));
        self
    }

    pub fn build(&self) -> Vec<u8> {
        self.build_with_shoff().0
    }

    pub fn build_with_shoff(&self) -> (Vec<u8>, usize) {
        let header_and_phdrs = 52 + self.phdrs.len() * 32;
        let mut buf = vec![0u8; header_and_phdrs];

        let mut ph_offsets = Vec::with_capacity(self.phdrs.len());
        for ph in &self.phdrs {
            let resolved_off = match (&ph.p_offset, &ph.payload) {
                (Some(explicit), SegmentPayload::None) => *explicit,
                (Some(explicit), SegmentPayload::Bytes(data)) => {
                    buf.extend_from_slice(data);
                    *explicit
                }
                (Some(explicit), SegmentPayload::Fill(byte)) => {
                    buf.resize(buf.len() + ph.p_filesz as usize, *byte);
                    *explicit
                }
                (None, SegmentPayload::None) => 0,
                (None, SegmentPayload::Bytes(data)) => {
                    align_for_vaddr(&mut buf, ph.p_vaddr, ph.p_align);
                    let off = buf.len() as u32;
                    buf.extend_from_slice(data);
                    off
                }
                (None, SegmentPayload::Fill(byte)) => {
                    align_for_vaddr(&mut buf, ph.p_vaddr, ph.p_align);
                    let off = buf.len() as u32;
                    buf.resize(buf.len() + ph.p_filesz as usize, *byte);
                    off
                }
            };
            ph_offsets.push(resolved_off);
        }

        if self.extra_zero_payload > 0 {
            buf.resize(buf.len() + self.extra_zero_payload, 0);
        }

        let emit_symtab = self.force_symtab || !self.symbols.is_empty();
        let has_sections = !self.text_sections.is_empty()
            || emit_symtab
            || !self.sections.is_empty()
            || self.e_shstrndx_override.is_some();

        let (shoff, sh_count, shstr_idx) = if has_sections {
            let mut shstr = vec![0u8];
            let mut add_shstr = |name: &str| -> u32 {
                let off = shstr.len() as u32;
                shstr.extend_from_slice(name.as_bytes());
                shstr.push(0);
                off
            };

            let text_sh_names: Vec<u32> = self
                .text_sections
                .iter()
                .map(|sec| add_shstr(&sec.name))
                .collect();
            let sym_sh_name = emit_symtab.then(|| add_shstr(".symtab"));
            let str_sh_name = emit_symtab.then(|| add_shstr(".strtab"));
            let shstr_sh_name = add_shstr(".shstrtab");
            let custom_sh_names: Vec<u32> = self
                .sections
                .iter()
                .map(|sec| add_shstr(&sec.name))
                .collect();

            let mut strtab = vec![0u8];
            let mut symtab = vec![0u8; 16]; // index 0: STN_UNDEF
            if emit_symtab {
                for sym in &self.symbols {
                    let name_off = strtab.len() as u32;
                    strtab.extend_from_slice(sym.name.as_bytes());
                    strtab.push(0);
                    let mut raw = [0u8; 16];
                    raw[0..4].copy_from_slice(&name_off.to_le_bytes());
                    raw[4..8].copy_from_slice(&sym.st_value.to_le_bytes());
                    raw[8..12].copy_from_slice(&sym.st_size.to_le_bytes());
                    raw[12] = sym.st_info;
                    raw[13] = sym.st_other;
                    raw[14..16].copy_from_slice(&sym.st_shndx.to_le_bytes());
                    symtab.extend_from_slice(&raw);
                }
            }

            let text_offs: Vec<u32> = self
                .text_sections
                .iter()
                .map(|sec| {
                    let off = buf.len() as u32;
                    buf.extend_from_slice(&sec.data);
                    off
                })
                .collect();

            let (sym_off, str_off) = if emit_symtab {
                let sym_off = buf.len() as u32;
                buf.extend_from_slice(&symtab);
                let str_off = buf.len() as u32;
                buf.extend_from_slice(&strtab);
                (sym_off, str_off)
            } else {
                (0, 0)
            };

            let shstr_off = buf.len() as u32;
            buf.extend_from_slice(&shstr);

            let custom_offs_and_sizes: Vec<(u32, u32)> = self
                .sections
                .iter()
                .map(|sec| {
                    if let Some(override_off) = sec.sh_offset_override {
                        (
                            override_off,
                            sec.sh_size_override.unwrap_or(sec.data.len() as u32),
                        )
                    } else {
                        let off = buf.len() as u32;
                        buf.extend_from_slice(&sec.data);
                        (off, sec.sh_size_override.unwrap_or(sec.data.len() as u32))
                    }
                })
                .collect();

            let shoff = buf.len() as u32;
            let text_count = self.text_sections.len() as u32;
            let str_idx = text_count + 2;
            let default_shstr_idx = if emit_symtab {
                (text_count + 3) as u16
            } else {
                (text_count + 1) as u16
            };

            let mut sh_count = 0u16;
            // Section 0: SHT_NULL
            push_shdr(&mut buf, ShdrFields::null(), &mut sh_count);

            for (idx, sec) in self.text_sections.iter().enumerate() {
                push_shdr(
                    &mut buf,
                    ShdrFields {
                        sh_name: text_sh_names[idx],
                        sh_type: SHT_PROGBITS,
                        sh_flags: sec.sh_flags,
                        sh_addr: sec.sh_addr,
                        sh_offset: text_offs[idx],
                        sh_size: sec.data.len() as u32,
                        sh_link: 0,
                        sh_info: 0,
                        sh_addralign: 4,
                        sh_entsize: 0,
                    },
                    &mut sh_count,
                );
            }

            if let (Some(sym_name), Some(str_name)) = (sym_sh_name, str_sh_name) {
                push_shdr(
                    &mut buf,
                    ShdrFields {
                        sh_name: sym_name,
                        sh_type: SHT_SYMTAB,
                        sh_flags: 0,
                        sh_addr: 0,
                        sh_offset: sym_off,
                        sh_size: symtab.len() as u32,
                        sh_link: str_idx,
                        sh_info: 1,
                        sh_addralign: 4,
                        sh_entsize: 16,
                    },
                    &mut sh_count,
                );
                push_shdr(
                    &mut buf,
                    ShdrFields {
                        sh_name: str_name,
                        sh_type: SHT_STRTAB,
                        sh_flags: 0,
                        sh_addr: 0,
                        sh_offset: str_off,
                        sh_size: strtab.len() as u32,
                        sh_link: 0,
                        sh_info: 0,
                        sh_addralign: 1,
                        sh_entsize: 0,
                    },
                    &mut sh_count,
                );
            }

            push_shdr(
                &mut buf,
                ShdrFields {
                    sh_name: shstr_sh_name,
                    sh_type: SHT_STRTAB,
                    sh_flags: 0,
                    sh_addr: 0,
                    sh_offset: shstr_off,
                    sh_size: shstr.len() as u32,
                    sh_link: 0,
                    sh_info: 0,
                    sh_addralign: 1,
                    sh_entsize: 0,
                },
                &mut sh_count,
            );

            for (idx, sec) in self.sections.iter().enumerate() {
                let (off, sz) = custom_offs_and_sizes[idx];
                push_shdr(
                    &mut buf,
                    ShdrFields {
                        sh_name: custom_sh_names[idx],
                        sh_type: sec.sh_type,
                        sh_flags: sec.sh_flags,
                        sh_addr: sec.sh_addr,
                        sh_offset: off,
                        sh_size: sz,
                        sh_link: sec.sh_link,
                        sh_info: sec.sh_info,
                        sh_addralign: sec.sh_addralign,
                        sh_entsize: sec.sh_entsize,
                    },
                    &mut sh_count,
                );
            }

            (
                shoff,
                sh_count,
                self.e_shstrndx_override.unwrap_or(default_shstr_idx),
            )
        } else {
            (0, 0, 0)
        };

        // Write ELF32 header (52 bytes)
        let (e_phoff, e_phentsize, e_phnum) = if self.phdrs.is_empty() {
            (0u32, 0u16, 0u16)
        } else {
            (52u32, 32u16, self.phdrs.len() as u16)
        };
        let e_shentsize = if sh_count > 0 { 40u16 } else { 0u16 };

        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS32;
        buf[5] = ELFDATA2LSB;
        buf[6] = EV_CURRENT;
        buf[16..18].copy_from_slice(&self.e_type.to_le_bytes());
        buf[18..20].copy_from_slice(&self.e_machine.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[24..28].copy_from_slice(&self.e_entry.to_le_bytes());
        buf[28..32].copy_from_slice(&e_phoff.to_le_bytes());
        buf[32..36].copy_from_slice(&shoff.to_le_bytes());
        buf[36..40].copy_from_slice(&self.e_flags.to_le_bytes());
        buf[40..42].copy_from_slice(&52u16.to_le_bytes());
        buf[42..44].copy_from_slice(&e_phentsize.to_le_bytes());
        buf[44..46].copy_from_slice(&e_phnum.to_le_bytes());
        buf[46..48].copy_from_slice(&e_shentsize.to_le_bytes());
        buf[48..50].copy_from_slice(&sh_count.to_le_bytes());
        buf[50..52].copy_from_slice(&shstr_idx.to_le_bytes());

        // Write program headers
        for (idx, ph) in self.phdrs.iter().enumerate() {
            let base = 52 + idx * 32;
            buf[base..base + 4].copy_from_slice(&ph.p_type.to_le_bytes());
            buf[base + 4..base + 8].copy_from_slice(&ph_offsets[idx].to_le_bytes());
            buf[base + 8..base + 12].copy_from_slice(&ph.p_vaddr.to_le_bytes());
            buf[base + 12..base + 16].copy_from_slice(&ph.p_paddr.to_le_bytes());
            buf[base + 16..base + 20].copy_from_slice(&ph.p_filesz.to_le_bytes());
            buf[base + 20..base + 24].copy_from_slice(&ph.p_memsz.to_le_bytes());
            buf[base + 24..base + 28].copy_from_slice(&ph.p_flags.to_le_bytes());
            buf[base + 28..base + 32].copy_from_slice(&ph.p_align.to_le_bytes());
        }

        (buf, shoff as usize)
    }
}

fn align_for_vaddr(buf: &mut Vec<u8>, p_vaddr: u32, p_align: u32) {
    if p_align <= 1 {
        return;
    }
    let cur = (buf.len() as u32) % p_align;
    let want = p_vaddr % p_align;
    let pad = (want + p_align - cur) % p_align;
    if pad > 0 {
        buf.resize(buf.len() + pad as usize, 0);
    }
}

struct ShdrFields {
    sh_name: u32,
    sh_type: u32,
    sh_flags: u32,
    sh_addr: u32,
    sh_offset: u32,
    sh_size: u32,
    sh_link: u32,
    sh_info: u32,
    sh_addralign: u32,
    sh_entsize: u32,
}

impl ShdrFields {
    fn null() -> Self {
        Self {
            sh_name: 0,
            sh_type: 0,
            sh_flags: 0,
            sh_addr: 0,
            sh_offset: 0,
            sh_size: 0,
            sh_link: 0,
            sh_info: 0,
            sh_addralign: 0,
            sh_entsize: 0,
        }
    }
}

fn push_shdr(buf: &mut Vec<u8>, fields: ShdrFields, sh_count: &mut u16) {
    let mut sh = [0u8; 40];
    sh[0..4].copy_from_slice(&fields.sh_name.to_le_bytes());
    sh[4..8].copy_from_slice(&fields.sh_type.to_le_bytes());
    sh[8..12].copy_from_slice(&fields.sh_flags.to_le_bytes());
    sh[12..16].copy_from_slice(&fields.sh_addr.to_le_bytes());
    sh[16..20].copy_from_slice(&fields.sh_offset.to_le_bytes());
    sh[20..24].copy_from_slice(&fields.sh_size.to_le_bytes());
    sh[24..28].copy_from_slice(&fields.sh_link.to_le_bytes());
    sh[28..32].copy_from_slice(&fields.sh_info.to_le_bytes());
    sh[32..36].copy_from_slice(&fields.sh_addralign.to_le_bytes());
    sh[36..40].copy_from_slice(&fields.sh_entsize.to_le_bytes());
    buf.extend_from_slice(&sh);
    *sh_count += 1;
}
