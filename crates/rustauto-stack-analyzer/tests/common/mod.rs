#![allow(dead_code)]

use rustauto_elf::test_support::{
    Elf32Builder, SHF_ALLOC, SHN_ABS, STB_GLOBAL, SectionSpec, SymbolSpec,
};
use rustauto_elf::{ET_EXEC, SHF_EXECINSTR, STT_FUNC};

pub fn encode_uleb128(mut val: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
    out
}

pub struct RawSection {
    pub name: String,
    pub sh_type: u32,
    pub sh_flags: u32,
    pub sh_addr: u32,
    pub sh_link: u32,
    pub sh_info: u32,
    pub sh_entsize: u32,
    pub data: Vec<u8>,
}

pub struct ElfBuilder {
    e_machine: u16,
    pub text_base: u32,
    text: Vec<u8>,
    text_sections: Vec<(String, u32, Vec<u8>)>,
    syms: Vec<(String, u32, u32, u8, u16)>,
    extra_sections: Vec<RawSection>,
    stack_sizes: Vec<(u32, u64)>,
    raw_stack_sizes: Option<Vec<u8>>,
    stack_sizes_sh_override: Option<(u32, u32)>,
    pub stack_sec_size: Option<u32>,
    pub csa_sec_size: Option<u32>,
}

impl ElfBuilder {
    pub fn new(e_machine: u16) -> Self {
        Self {
            e_machine,
            text_base: 0x1000,
            text: Vec::new(),
            text_sections: Vec::new(),
            syms: Vec::new(),
            extra_sections: Vec::new(),
            stack_sizes: Vec::new(),
            raw_stack_sizes: None,
            stack_sizes_sh_override: None,
            stack_sec_size: None,
            csa_sec_size: None,
        }
    }

    pub fn add_func(&mut self, name: &str, code: &[u8]) -> u32 {
        let addr = self.text_base + self.text.len() as u32;
        self.text.extend_from_slice(code);
        self.syms
            .push((name.to_string(), addr, code.len() as u32, STT_FUNC, 1));
        addr
    }

    pub fn add_text_section_func(
        &mut self,
        sec_name: &str,
        func_name: &str,
        addr: u32,
        code: &[u8],
    ) {
        self.text_sections
            .push((sec_name.to_string(), addr, code.to_vec()));
        let shndx = self.text_sections.len() as u16;
        self.syms.push((
            func_name.to_string(),
            addr,
            code.len() as u32,
            STT_FUNC,
            shndx,
        ));
    }

    pub fn add_abs_sym(&mut self, name: &str, value: u32) {
        self.syms.push((name.to_string(), value, 0, 0, SHN_ABS));
    }

    pub fn add_raw_section(&mut self, section: RawSection) {
        self.extra_sections.push(section);
    }

    pub fn add_stack_size(&mut self, addr: u32, frame_bytes: u64) {
        self.stack_sizes.push((addr, frame_bytes));
    }

    pub fn set_raw_stack_sizes(&mut self, data: &[u8]) {
        self.raw_stack_sizes = Some(data.to_vec());
    }

    pub fn set_stack_sizes_header_override(&mut self, sh_offset: u32, sh_size: u32) {
        self.stack_sizes_sh_override = Some((sh_offset, sh_size));
    }

    pub fn build(&self) -> Vec<u8> {
        let mut builder = Elf32Builder::new(ET_EXEC, self.e_machine);
        builder.with_symtab();

        if self.text_sections.is_empty() {
            builder.add_text(self.text_base, SHF_EXECINSTR | SHF_ALLOC, &self.text);
        } else {
            for (name, addr, blob) in &self.text_sections {
                builder.add_text_section(name, *addr, SHF_EXECINSTR | SHF_ALLOC, blob);
            }
        }

        for (name, val, sz, ty, shndx) in &self.syms {
            builder.add_symbol(SymbolSpec::typed(
                name,
                *val,
                *sz,
                (STB_GLOBAL << 4) | (*ty & 0xF),
                *shndx,
            ));
        }

        for sec in &self.extra_sections {
            builder.add_section(SectionSpec {
                name: sec.name.clone(),
                sh_type: sec.sh_type,
                sh_flags: sec.sh_flags,
                sh_addr: sec.sh_addr,
                sh_link: sec.sh_link,
                sh_info: sec.sh_info,
                sh_addralign: 1,
                sh_entsize: sec.sh_entsize,
                data: sec.data.clone(),
                sh_offset_override: None,
                sh_size_override: None,
            });
        }

        let has_stack_sizes = self.stack_sizes_sh_override.is_some()
            || self.raw_stack_sizes.is_some()
            || !self.stack_sizes.is_empty();
        if has_stack_sizes {
            let ss_bytes = if let Some(raw) = &self.raw_stack_sizes {
                raw.clone()
            } else {
                let mut encoded = Vec::new();
                for &(addr, val) in &self.stack_sizes {
                    encoded.extend_from_slice(&addr.to_le_bytes());
                    encoded.extend_from_slice(&encode_uleb128(val));
                }
                encoded
            };
            let mut ss_sec = SectionSpec::progbits(".stack_sizes", &ss_bytes);
            if let Some((o, s)) = self.stack_sizes_sh_override {
                ss_sec.sh_offset_override = Some(o);
                ss_sec.sh_size_override = Some(s);
            }
            builder.add_section(ss_sec);
        }

        if let Some(sz) = self.stack_sec_size {
            builder.add_section(SectionSpec::nobits(".stack", 3, 0x7000_2000, sz));
        }
        if let Some(sz) = self.csa_sec_size {
            builder.add_section(SectionSpec::nobits(".csa", 3, 0x7000_0000, sz));
        }

        builder.build()
    }
}
