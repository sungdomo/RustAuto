#![allow(dead_code)]

use rustauto_elf::{SHF_EXECINSTR, SHT_PROGBITS, SHT_STRTAB, SHT_SYMTAB, STT_FUNC};

const SHT_NOBITS: u32 = 8;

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
        self.syms.push((name.to_string(), value, 0, 0, 0xFFF1));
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
        let mut shstr = vec![0u8];
        let mut add_shstr = |name: &str| -> u32 {
            let off = shstr.len() as u32;
            shstr.extend_from_slice(name.as_bytes());
            shstr.push(0);
            off
        };

        let text_sh_names: Vec<u32> = if self.text_sections.is_empty() {
            vec![add_shstr(".text")]
        } else {
            self.text_sections
                .iter()
                .map(|(name, _, _)| add_shstr(name))
                .collect()
        };
        let sh_sym_name = add_shstr(".symtab");
        let sh_str_name = add_shstr(".strtab");
        let sh_shstr_name = add_shstr(".shstrtab");

        let extra_sh_names: Vec<u32> = self
            .extra_sections
            .iter()
            .map(|sec| add_shstr(&sec.name))
            .collect();

        let has_stack_sizes = self.stack_sizes_sh_override.is_some()
            || self.raw_stack_sizes.is_some()
            || !self.stack_sizes.is_empty();
        let sh_ss_name = has_stack_sizes.then(|| add_shstr(".stack_sizes"));
        let sh_stack_name = self.stack_sec_size.map(|_| add_shstr(".stack"));
        let sh_csa_name = self.csa_sec_size.map(|_| add_shstr(".csa"));

        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; 16];
        for (name, val, sz, ty, shndx) in &self.syms {
            let name_off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut s = [0u8; 16];
            s[0..4].copy_from_slice(&name_off.to_le_bytes());
            s[4..8].copy_from_slice(&val.to_le_bytes());
            s[8..12].copy_from_slice(&sz.to_le_bytes());
            s[12] = (1 << 4) | (*ty & 0xF);
            s[14..16].copy_from_slice(&shndx.to_le_bytes());
            symtab.extend_from_slice(&s);
        }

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

        let mut buf = vec![0u8; 52];
        let text_offs: Vec<u32> = if self.text_sections.is_empty() {
            let off = buf.len() as u32;
            buf.extend_from_slice(&self.text);
            vec![off]
        } else {
            self.text_sections
                .iter()
                .map(|(_, _, blob)| {
                    let off = buf.len() as u32;
                    buf.extend_from_slice(blob);
                    off
                })
                .collect()
        };
        let sym_off = buf.len() as u32;
        buf.extend_from_slice(&symtab);
        let str_off = buf.len() as u32;
        buf.extend_from_slice(&strtab);
        let shstr_off = buf.len() as u32;
        buf.extend_from_slice(&shstr);
        let extra_offs: Vec<u32> = self
            .extra_sections
            .iter()
            .map(|sec| {
                let off = buf.len() as u32;
                buf.extend_from_slice(&sec.data);
                off
            })
            .collect();
        let (ss_off, ss_sz) = if let Some((o, s)) = self.stack_sizes_sh_override {
            (o, s)
        } else if has_stack_sizes {
            let off = buf.len() as u32;
            buf.extend_from_slice(&ss_bytes);
            (off, ss_bytes.len() as u32)
        } else {
            (0, 0)
        };
        let shoff = buf.len() as u32;

        let text_count = text_sh_names.len() as u32;
        let str_idx = text_count + 2;
        let shstr_idx = (text_count + 3) as u16;

        let mut sh_count = 0u16;
        let mut push_sh = |b: &mut Vec<u8>,
                           name: u32,
                           ty: u32,
                           flags: u32,
                           addr: u32,
                           off: u32,
                           sz: u32,
                           link: u32,
                           info: u32,
                           entsize: u32| {
            let mut sh = [0u8; 40];
            sh[0..4].copy_from_slice(&name.to_le_bytes());
            sh[4..8].copy_from_slice(&ty.to_le_bytes());
            sh[8..12].copy_from_slice(&flags.to_le_bytes());
            sh[12..16].copy_from_slice(&addr.to_le_bytes());
            sh[16..20].copy_from_slice(&off.to_le_bytes());
            sh[20..24].copy_from_slice(&sz.to_le_bytes());
            sh[24..28].copy_from_slice(&link.to_le_bytes());
            sh[28..32].copy_from_slice(&info.to_le_bytes());
            sh[36..40].copy_from_slice(&entsize.to_le_bytes());
            b.extend_from_slice(&sh);
            sh_count += 1;
        };

        push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        if self.text_sections.is_empty() {
            push_sh(
                &mut buf,
                text_sh_names[0],
                SHT_PROGBITS,
                SHF_EXECINSTR | 2,
                self.text_base,
                text_offs[0],
                self.text.len() as u32,
                0,
                0,
                0,
            );
        } else {
            for (idx, (_, addr, blob)) in self.text_sections.iter().enumerate() {
                push_sh(
                    &mut buf,
                    text_sh_names[idx],
                    SHT_PROGBITS,
                    SHF_EXECINSTR | 2,
                    *addr,
                    text_offs[idx],
                    blob.len() as u32,
                    0,
                    0,
                    0,
                );
            }
        }
        push_sh(
            &mut buf,
            sh_sym_name,
            SHT_SYMTAB,
            0,
            0,
            sym_off,
            symtab.len() as u32,
            str_idx,
            1,
            16,
        );
        push_sh(
            &mut buf,
            sh_str_name,
            SHT_STRTAB,
            0,
            0,
            str_off,
            strtab.len() as u32,
            0,
            0,
            0,
        );
        push_sh(
            &mut buf,
            sh_shstr_name,
            SHT_STRTAB,
            0,
            0,
            shstr_off,
            shstr.len() as u32,
            0,
            0,
            0,
        );
        for (idx, sec) in self.extra_sections.iter().enumerate() {
            push_sh(
                &mut buf,
                extra_sh_names[idx],
                sec.sh_type,
                sec.sh_flags,
                sec.sh_addr,
                extra_offs[idx],
                sec.data.len() as u32,
                sec.sh_link,
                sec.sh_info,
                sec.sh_entsize,
            );
        }
        if let Some(name) = sh_ss_name {
            push_sh(&mut buf, name, SHT_PROGBITS, 0, 0, ss_off, ss_sz, 0, 0, 0);
        }
        if let (Some(name), Some(sz)) = (sh_stack_name, self.stack_sec_size) {
            push_sh(&mut buf, name, SHT_NOBITS, 3, 0x7000_2000, 0, sz, 0, 0, 0);
        }
        if let (Some(name), Some(sz)) = (sh_csa_name, self.csa_sec_size) {
            push_sh(&mut buf, name, SHT_NOBITS, 3, 0x7000_0000, 0, sz, 0, 0, 0);
        }

        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 1;
        buf[5] = 1;
        buf[6] = 1;
        buf[16..18].copy_from_slice(&2u16.to_le_bytes());
        buf[18..20].copy_from_slice(&self.e_machine.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&shoff.to_le_bytes());
        buf[40..42].copy_from_slice(&52u16.to_le_bytes());
        buf[46..48].copy_from_slice(&40u16.to_le_bytes());
        buf[48..50].copy_from_slice(&sh_count.to_le_bytes());
        buf[50..52].copy_from_slice(&shstr_idx.to_le_bytes());
        buf
    }
}
