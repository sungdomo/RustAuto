//! Zero-dependency static worst-case stack-usage and call-graph analyzer for
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects/executables.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const EM_V800: u16 = 36;
pub const EM_TRICORE: u16 = 44;
const ET_REL: u16 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_PROGBITS: u32 = 1;
const SHF_EXECINSTR: u32 = 0x4;
const STT_FUNC: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuncInfo {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub frame_bytes: u64,
    pub has_stack_size: bool,
    pub has_svlcx: bool,
    pub direct_calls: BTreeSet<String>,
    pub indirect_calls: usize,
    pub bound_indirect_callees: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryReport {
    pub entry: String,
    pub worst_stack_bytes: u64,
    pub worst_csa_frames: u64,
    pub critical_chain: Vec<String>,
    pub has_cycle: bool,
    pub unresolved_indirect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisReport {
    pub arch: String,
    pub e_machine: u16,
    pub functions: BTreeMap<String, FuncInfo>,
    pub recursive_sccs: Vec<Vec<String>>,
    pub unresolved_indirect_callers: Vec<String>,
    pub entries: Vec<EntryReport>,
}

#[derive(Clone)]
struct SectionHeader {
    name: String,
    sh_type: u32,
    sh_flags: u32,
    sh_addr: u32,
    sh_offset: u32,
    sh_size: u32,
    sh_link: u32,
    sh_info: u32,
    sh_entsize: u32,
}

#[derive(Clone)]
struct ElfSym {
    name: String,
    value: u32,
    size: u32,
    st_type: u8,
    shndx: u16,
}

fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b
        .get(off..off + 2)
        .ok_or_else(|| format!("truncated u16 at {off}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b
        .get(off..off + 4)
        .ok_or_else(|| format!("truncated u32 at {off}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn cstr(tab: &[u8], off: usize) -> String {
    if off >= tab.len() {
        return String::new();
    }
    let end = tab[off..]
        .iter()
        .position(|&c| c == 0)
        .map(|i| off + i)
        .unwrap_or(tab.len());
    String::from_utf8_lossy(&tab[off..end]).into_owned()
}

pub fn decode_uleb128(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut val = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *data
            .get(*pos)
            .ok_or_else(|| "truncated ULEB128 in .stack_sizes".to_string())?;
        *pos += 1;
        val |= u64::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
        if shift >= 64 {
            return Err("ULEB128 overflow in .stack_sizes".to_string());
        }
    }
}

fn sext(val: u32, bits: u32) -> i64 {
    let shift = 32 - bits;
    ((val << shift) as i32 >> shift) as i64
}

fn parse_indirect_bounds(spec: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for line in spec.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((caller, callees)) = trimmed.split_once(':') {
            let entry = out.entry(caller.trim().to_string()).or_default();
            for c in callees.split(',') {
                let cn = c.trim();
                if !cn.is_empty() {
                    entry.insert(cn.to_string());
                }
            }
        }
    }
    out
}

/// Decode direct calls, cross-function tail jumps, indirect calls, and `svlcx`
/// inside a single TriCore function's machine bytes.
pub fn decode_tricore_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<String>,
    indirect_out: &mut usize,
    has_svlcx: &mut bool,
) {
    let mut off = 0usize;
    while off < code.len() {
        let b0 = code[off];
        let pc = base_addr.wrapping_add(off as u32);
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            match b0 {
                0xDC => {
                    // ji aN (16-bit indirect jump, potentially tail call)
                    let reg = (hw >> 8) & 0xF;
                    if reg != 11 {
                        // A11 is return address (`ret` is 0x9000, not 0xDC)
                        *indirect_out += 1;
                    }
                }
                0x3C => {
                    // j disp8 (16-bit unconditional jump; cross-func = tail call)
                    let disp = sext(((hw >> 8) as u32) & 0xFF, 8) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if target < base_addr || target >= func_end {
                        if let Some(name) = addr_to_func.get(&target) {
                            direct_out.insert(name.clone());
                        }
                    }
                }
                _ => {}
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let b1 = code[off + 1];
            let b2 = code[off + 2];
            let b3 = code[off + 3];
            let insn = u32::from_le_bytes([b0, b1, b2, b3]);
            match b0 {
                0x6D | 0x61 | 0x1D => {
                    // CALL32 (0x6D), FCALL32 (0x61), J32 (0x1D) — 24-bit PC-rel
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let disp = sext(d24, 24) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if b0 != 0x1D || target < base_addr || target >= func_end {
                        if let Some(name) = addr_to_func.get(&target) {
                            direct_out.insert(name.clone());
                        }
                    }
                }
                0xED => {
                    // CALLA32 — 24-bit absolute segmented target
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    if let Some(name) = addr_to_func.get(&target) {
                        direct_out.insert(name.clone());
                    }
                }
                0x2D => {
                    // CALLI (op2 = 0x00 or 0x01)
                    let op2 = (insn >> 20) & 0xFF;
                    if op2 == 0x00 || op2 == 0x01 {
                        *indirect_out += 1;
                    }
                }
                0x0D => {
                    // SVLCX: op1=0x0D, op2 (bits 27-22) = 0x08
                    if ((insn >> 22) & 0x3F) == 0x08 {
                        *has_svlcx = true;
                    }
                }
                _ => {}
            }
            off += 4;
        }
    }
}

/// Decode direct calls, cross-function tail jumps, and indirect calls inside a
/// single RH850 function's machine bytes.
pub fn decode_rh850_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<String>,
    indirect_out: &mut usize,
) {
    let mut off = 0usize;
    while off < code.len() {
        if off + 2 > code.len() {
            break;
        }
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        let pc = base_addr.wrapping_add(off as u32);

        // 16-bit jmp [reg1]: 0000_0000_011r_rrrr (lp=r31 is normal return)
        if (hw0 & 0xFFE0) == 0x0060 {
            let reg1 = hw0 & 0x1F;
            if reg1 != 31 {
                *indirect_out += 1;
            }
            off += 2;
            continue;
        }

        // 32-bit jarl/jr disp22: hw0 = (reg2 << 11) | 0x0780 | disp22{21-16}
        if (hw0 & 0x07C0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let reg2 = (hw0 >> 11) & 0x1F;
            let disp22 = ((u32::from(hw0 & 0x3F) << 16) | u32::from(hw1)) & 0x3F_FFFE;
            let disp = sext(disp22, 22);
            let target = (pc as i64 + disp) as u32;
            if reg2 != 0 || target < base_addr || target >= func_end {
                if let Some(name) = addr_to_func.get(&target) {
                    direct_out.insert(name.clone());
                }
            }
            off += 4;
            continue;
        }

        // 48-bit jarl/jr disp32: hw0 = (reg2 << 11) | 0x02E0
        if (hw0 & 0x07FF) == 0x02E0 && off + 6 <= code.len() {
            let disp32 =
                u32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]])
                    as i32;
            let reg2 = (hw0 >> 11) & 0x1F;
            let target = (pc as i64 + disp32 as i64) as u32;
            if reg2 != 0 || target < base_addr || target >= func_end {
                if let Some(name) = addr_to_func.get(&target) {
                    direct_out.insert(name.clone());
                }
            }
            off += 6;
            continue;
        }

        // 32-bit jarl [reg1], reg2: hw0 = 0x07E0 | reg1, hw1 = (reg2 << 11) | 0x0160
        if (hw0 & 0xFFE0) == 0x07E0 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            if (hw1 & 0x07FF) == 0x0160 {
                *indirect_out += 1;
                off += 4;
                continue;
            }
        }

        // Advance conservatively by instruction width (2 bytes for most RH850 forms).
        let hi_bits = (hw0 & 0x07E0) >> 5;
        let is_48 = (hw0 & 0x07FF) == 0x0620
            || (hw0 & 0x07FF) == 0x02E0
            || (hw0 & 0x07C0) == 0x0600 && (hw0 & 0x1F) != 0;
        if is_48 && off + 6 <= code.len() {
            off += 6;
        } else if (hi_bits >= 0x30 || (hw0 & 0x0780) == 0x0780) && off + 4 <= code.len() {
            off += 4;
        } else {
            off += 2;
        }
    }
}

fn find_sccs(funcs: &BTreeMap<String, FuncInfo>) -> Vec<Vec<String>> {
    struct Tarjan<'a> {
        funcs: &'a BTreeMap<String, FuncInfo>,
        index: usize,
        indices: HashMap<String, usize>,
        low: HashMap<String, usize>,
        stack: Vec<String>,
        on_stack: HashSet<String>,
        sccs: Vec<Vec<String>>,
    }
    impl<'a> Tarjan<'a> {
        fn strongconnect(&mut self, v: &str) {
            self.indices.insert(v.to_string(), self.index);
            self.low.insert(v.to_string(), self.index);
            self.index += 1;
            self.stack.push(v.to_string());
            self.on_stack.insert(v.to_string());

            if let Some(info) = self.funcs.get(v) {
                for w in info
                    .direct_calls
                    .iter()
                    .chain(info.bound_indirect_callees.iter())
                {
                    if !self.funcs.contains_key(w) {
                        continue;
                    }
                    if !self.indices.contains_key(w) {
                        self.strongconnect(w);
                        let lw = self.low[w];
                        let lv = self.low[v];
                        if lw < lv {
                            self.low.insert(v.to_string(), lw);
                        }
                    } else if self.on_stack.contains(w) {
                        let iw = self.indices[w];
                        let lv = self.low[v];
                        if iw < lv {
                            self.low.insert(v.to_string(), iw);
                        }
                    }
                }
            }

            if self.low[v] == self.indices[v] {
                let mut scc = Vec::new();
                while let Some(w) = self.stack.pop() {
                    self.on_stack.remove(&w);
                    let done = w == v;
                    scc.push(w);
                    if done {
                        break;
                    }
                }
                let is_self_loop = scc.len() == 1
                    && self.funcs.get(&scc[0]).is_some_and(|fi| {
                        fi.direct_calls.contains(&scc[0])
                            || fi.bound_indirect_callees.contains(&scc[0])
                    });
                if scc.len() > 1 || is_self_loop {
                    scc.sort();
                    self.sccs.push(scc);
                }
            }
        }
    }

    let mut t = Tarjan {
        funcs,
        index: 0,
        indices: HashMap::new(),
        low: HashMap::new(),
        stack: Vec::new(),
        on_stack: HashSet::new(),
        sccs: Vec::new(),
    };
    for name in funcs.keys() {
        if !t.indices.contains_key(name) {
            t.strongconnect(name);
        }
    }
    t.sccs
}

fn compute_worst(
    name: &str,
    funcs: &BTreeMap<String, FuncInfo>,
    is_tricore: bool,
    visiting: &mut HashSet<String>,
    memo: &mut HashMap<String, (u64, u64, Vec<String>, bool, bool)>,
) -> (u64, u64, Vec<String>, bool, bool) {
    if let Some(cached) = memo.get(name) {
        return cached.clone();
    }
    let Some(info) = funcs.get(name) else {
        return (0, 0, vec![name.to_string()], false, false);
    };
    if !visiting.insert(name.to_string()) {
        return (0, 0, vec![format!("{name} (cycle)")], true, false);
    }

    let mut best_child_stack = 0u64;
    let mut best_child_csa = 0u64;
    let mut best_chain = Vec::new();
    let mut has_cycle = false;
    let mut unresolved = info.indirect_calls > 0 && info.bound_indirect_callees.is_empty();

    let mut has_any_callee = false;
    for callee in info
        .direct_calls
        .iter()
        .chain(info.bound_indirect_callees.iter())
    {
        if callee == name {
            has_cycle = true;
            continue;
        }
        has_any_callee = true;
        let (cs, cc, cchain, cyc, unr) = compute_worst(callee, funcs, is_tricore, visiting, memo);
        has_cycle |= cyc;
        unresolved |= unr;
        if cs > best_child_stack || (cs == best_child_stack && cc > best_child_csa) {
            best_child_stack = cs;
            best_child_csa = cc;
            best_chain = cchain;
        }
    }

    visiting.remove(name);

    let self_csa = if is_tricore {
        let upper = if has_any_callee || info.indirect_calls > 0 {
            1u64
        } else {
            0u64
        };
        let lower = if info.has_svlcx { 1u64 } else { 0u64 };
        upper + lower
    } else {
        0
    };

    let mut chain = vec![name.to_string()];
    chain.extend(best_chain);
    let res = (
        info.frame_bytes + best_child_stack,
        self_csa + best_child_csa,
        chain,
        has_cycle,
        unresolved,
    );
    memo.insert(name.to_string(), res.clone());
    res
}

pub fn analyze_elf(
    bytes: &[u8],
    requested_entries: &[String],
    indirect_spec: Option<&str>,
) -> Result<AnalysisReport, String> {
    if bytes.len() < 52 || &bytes[0..4] != b"\x7fELF" || bytes[4] != 1 || bytes[5] != 1 {
        return Err("Expected little-endian ELF32 image".to_string());
    }
    let e_type = rd_u16(bytes, 16)?;
    let e_machine = rd_u16(bytes, 18)?;
    if e_machine != EM_TRICORE && e_machine != EM_V800 {
        return Err(format!(
            "Unsupported e_machine {e_machine} (expected EM_TRICORE=44 or EM_V800=36)"
        ));
    }
    let e_shoff = rd_u32(bytes, 32)? as usize;
    let e_shentsize = rd_u16(bytes, 46)? as usize;
    let e_shnum = rd_u16(bytes, 48)? as usize;
    let e_shstrndx = rd_u16(bytes, 50)? as usize;
    if e_shoff == 0 || e_shnum == 0 || e_shstrndx >= e_shnum {
        return Err("ELF is missing section headers".to_string());
    }

    let shstr_hdr_off = e_shoff + e_shstrndx * e_shentsize;
    let shstr_off = rd_u32(bytes, shstr_hdr_off + 16)? as usize;
    let shstr_sz = rd_u32(bytes, shstr_hdr_off + 20)? as usize;
    let shstrtab = bytes
        .get(shstr_off..shstr_off + shstr_sz)
        .ok_or_else(|| "truncated .shstrtab".to_string())?;

    let mut sections = Vec::with_capacity(e_shnum);
    for i in 0..e_shnum {
        let base = e_shoff + i * e_shentsize;
        sections.push(SectionHeader {
            name: cstr(shstrtab, rd_u32(bytes, base)? as usize),
            sh_type: rd_u32(bytes, base + 4)?,
            sh_flags: rd_u32(bytes, base + 8)?,
            sh_addr: rd_u32(bytes, base + 12)?,
            sh_offset: rd_u32(bytes, base + 16)?,
            sh_size: rd_u32(bytes, base + 20)?,
            sh_link: rd_u32(bytes, base + 24)?,
            sh_info: rd_u32(bytes, base + 28)?,
            sh_entsize: rd_u32(bytes, base + 36)?,
        });
    }

    let mut syms = Vec::new();
    for sh in &sections {
        if sh.sh_type == SHT_SYMTAB && sh.sh_entsize >= 16 {
            let link_idx = sh.sh_link as usize;
            if link_idx >= sections.len() || sections[link_idx].sh_type != SHT_STRTAB {
                continue;
            }
            let st_off = sections[link_idx].sh_offset as usize;
            let st_sz = sections[link_idx].sh_size as usize;
            let strtab = bytes
                .get(st_off..st_off + st_sz)
                .ok_or_else(|| "truncated .strtab".to_string())?;
            let count = (sh.sh_size / sh.sh_entsize) as usize;
            for i in 0..count {
                let pos = sh.sh_offset as usize + i * sh.sh_entsize as usize;
                let st_name = rd_u32(bytes, pos)? as usize;
                let st_value = rd_u32(bytes, pos + 4)?;
                let st_size = rd_u32(bytes, pos + 8)?;
                let st_info = *bytes.get(pos + 12).unwrap_or(&0);
                let shndx = rd_u16(bytes, pos + 14)?;
                syms.push(ElfSym {
                    name: cstr(strtab, st_name),
                    value: st_value,
                    size: st_size,
                    st_type: st_info & 0xF,
                    shndx,
                });
            }
            break;
        }
    }

    let mut funcs: BTreeMap<String, FuncInfo> = BTreeMap::new();
    let mut addr_to_func: BTreeMap<u32, String> = BTreeMap::new();
    for sym in &syms {
        if sym.st_type == STT_FUNC && !sym.name.is_empty() && sym.shndx != 0 && sym.shndx < 0xFF00 {
            let sec = &sections[sym.shndx as usize];
            let abs_addr = if e_type == ET_REL {
                sec.sh_addr.wrapping_add(sym.value)
            } else {
                sym.value
            };
            addr_to_func.entry(abs_addr).or_insert_with(|| sym.name.clone());
            funcs.entry(sym.name.clone()).or_insert_with(|| FuncInfo {
                name: sym.name.clone(),
                addr: abs_addr,
                size: sym.size,
                frame_bytes: 0,
                has_stack_size: false,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            });
        }
    }

    // Parse `.stack_sizes` sections (handling optional `.rela.stack_sizes` in ET_REL).
    let mut relas_by_sec: HashMap<usize, BTreeMap<u32, u32>> = HashMap::new();
    for sh in &sections {
        if sh.sh_type == SHT_RELA && sh.sh_entsize >= 12 {
            let target_sec = sh.sh_info as usize;
            let count = (sh.sh_size / sh.sh_entsize) as usize;
            let map = relas_by_sec.entry(target_sec).or_default();
            for i in 0..count {
                let pos = sh.sh_offset as usize + i * sh.sh_entsize as usize;
                let r_offset = rd_u32(bytes, pos)?;
                let r_info = rd_u32(bytes, pos + 4)?;
                let sym_idx = r_info >> 8;
                map.insert(r_offset, sym_idx);
            }
        }
    }

    for (sec_idx, sh) in sections.iter().enumerate() {
        if sh.name != ".stack_sizes" {
            continue;
        }
        let data = bytes
            .get(sh.sh_offset as usize..(sh.sh_offset + sh.sh_size) as usize)
            .ok_or_else(|| "truncated .stack_sizes".to_string())?;
        let rela_map = relas_by_sec.get(&sec_idx);
        let mut pos = 0usize;
        while pos < data.len() {
            let entry_off = pos as u32;
            let addr = rd_u32(data, pos)?;
            pos += 4;
            let frame_sz = decode_uleb128(data, &mut pos)?;
            let target_name = if let Some(sym_idx) = rela_map.and_then(|m| m.get(&entry_off)) {
                syms.get(*sym_idx as usize).and_then(|s| {
                    if !s.name.is_empty() {
                        Some(s.name.clone())
                    } else {
                        None
                    }
                })
            } else {
                addr_to_func.get(&addr).cloned()
            };
            if let Some(name) = target_name {
                if let Some(fi) = funcs.get_mut(&name) {
                    fi.frame_bytes = fi.frame_bytes.max(frame_sz);
                    fi.has_stack_size = true;
                }
            }
        }
    }

    // Apply optional indirect-call bounding file.
    if let Some(spec) = indirect_spec {
        for (caller, callees) in parse_indirect_bounds(spec) {
            if let Some(fi) = funcs.get_mut(&caller) {
                fi.bound_indirect_callees.extend(callees);
            }
        }
    }

    // Decode call instructions inside every executable function.
    let is_tricore = e_machine == EM_TRICORE;
    let func_list: Vec<(String, u32, u32)> = funcs
        .values()
        .map(|f| (f.name.clone(), f.addr, f.size))
        .collect();
    for (name, addr, size) in func_list {
        if size == 0 {
            continue;
        }
        let Some(sec) = sections.iter().find(|s| {
            s.sh_type == SHT_PROGBITS
                && (s.sh_flags & SHF_EXECINSTR) != 0
                && addr >= s.sh_addr
                && addr.saturating_add(size) <= s.sh_addr.saturating_add(s.sh_size)
        }) else {
            continue;
        };
        let rel = (addr - sec.sh_addr) as usize;
        let f_off = sec.sh_offset as usize + rel;
        let Some(code) = bytes.get(f_off..f_off + size as usize) else {
            continue;
        };
        let mut directs = BTreeSet::new();
        let mut indirects = 0usize;
        let mut has_svlcx = false;
        if is_tricore {
            decode_tricore_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirects,
                &mut has_svlcx,
            );
        } else {
            decode_rh850_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirects,
            );
        }
        if let Some(fi) = funcs.get_mut(&name) {
            fi.direct_calls = directs;
            fi.indirect_calls = indirects;
            fi.has_svlcx = has_svlcx;
        }
    }

    let recursive_sccs = find_sccs(&funcs);
    let unresolved_indirect_callers: Vec<String> = funcs
        .values()
        .filter(|f| f.indirect_calls > 0 && f.bound_indirect_callees.is_empty())
        .map(|f| f.name.clone())
        .collect();

    let mut roots: Vec<String> = requested_entries.to_vec();
    if roots.is_empty() {
        for cand in ["_start", "main", "rust_main"] {
            if funcs.contains_key(cand) {
                roots.push(cand.to_string());
            }
        }
        for fi in funcs.values() {
            if fi.has_svlcx && !roots.contains(&fi.name) {
                roots.push(fi.name.clone());
            }
        }
        if roots.is_empty() {
            if let Some(first) = funcs.keys().next() {
                roots.push(first.clone());
            }
        }
    }

    let mut entries = Vec::new();
    let mut memo = HashMap::new();
    for root in roots {
        let mut visiting = HashSet::new();
        let (ws, wc, chain, cyc, unr) =
            compute_worst(&root, &funcs, is_tricore, &mut visiting, &mut memo);
        entries.push(EntryReport {
            entry: root,
            worst_stack_bytes: ws,
            worst_csa_frames: wc,
            critical_chain: chain,
            has_cycle: cyc,
            unresolved_indirect: unr,
        });
    }

    Ok(AnalysisReport {
        arch: if is_tricore {
            "tricore".to_string()
        } else {
            "rh850".to_string()
        },
        e_machine,
        functions: funcs,
        recursive_sccs,
        unresolved_indirect_callers,
        entries,
    })
}

pub fn render_dot(report: &AnalysisReport) -> String {
    let mut out = String::from("digraph callgraph {\n  node [shape=box];\n");
    for fi in report.functions.values() {
        let label = if report.e_machine == EM_TRICORE && fi.has_svlcx {
            format!("{}\\n{} B (svlcx)", fi.name, fi.frame_bytes)
        } else {
            format!("{}\\n{} B", fi.name, fi.frame_bytes)
        };
        out.push_str(&format!("  \"{}\" [label=\"{}\"];\n", fi.name, label));
        for c in &fi.direct_calls {
            out.push_str(&format!("  \"{}\" -> \"{}\";\n", fi.name, c));
        }
        for c in &fi.bound_indirect_callees {
            out.push_str(&format!(
                "  \"{}\" -> \"{}\" [style=dashed];\n",
                fi.name, c
            ));
        }
    }
    out.push_str("}\n");
    out
}

pub fn render_json(report: &AnalysisReport) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str(&format!("  \"arch\": \"{}\",\n", report.arch));
    s.push_str(&format!("  \"e_machine\": {},\n", report.e_machine));
    s.push_str(&format!(
        "  \"function_count\": {},\n",
        report.functions.len()
    ));
    s.push_str("  \"recursive_sccs\": [");
    for (i, scc) in report.recursive_sccs.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push('[');
        for (j, n) in scc.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("\"{n}\""));
        }
        s.push(']');
    }
    s.push_str("],\n");
    s.push_str("  \"unresolved_indirect_callers\": [");
    for (i, n) in report.unresolved_indirect_callers.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&format!("\"{n}\""));
    }
    s.push_str("],\n");
    s.push_str("  \"entries\": [\n");
    for (i, e) in report.entries.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!("      \"entry\": \"{}\",\n", e.entry));
        s.push_str(&format!(
            "      \"worst_stack_bytes\": {},\n",
            e.worst_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_csa_frames\": {},\n",
            e.worst_csa_frames
        ));
        s.push_str(&format!("      \"has_cycle\": {},\n", e.has_cycle));
        s.push_str(&format!(
            "      \"unresolved_indirect\": {},\n",
            e.unresolved_indirect
        ));
        s.push_str("      \"critical_chain\": [");
        for (j, n) in e.critical_chain.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("\"{n}\""));
        }
        s.push_str("]\n");
        s.push_str(if i + 1 < report.entries.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ]\n}\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uleb128_decoding() {
        let data = [0x00, 0x7F, 0x80, 0x01, 0xE5, 0x8E, 0x26];
        let mut p = 0;
        assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 0);
        assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 127);
        assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 128);
        assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 624_485);
    }

    #[test]
    fn test_tricore_call_and_svlcx_decode() {
        // svlcx (0d 00 00 02), call +0x10 (6d 00 08 00), calli a3 (2d 03 00 00)
        let code = [
            0x0Du8, 0x00, 0x00, 0x02, 0x6D, 0x00, 0x08, 0x00, 0x2D, 0x03, 0x00, 0x00,
        ];
        let mut map = BTreeMap::new();
        map.insert(0x1014u32, "callee".to_string());
        let mut directs = BTreeSet::new();
        let mut ind = 0;
        let mut svlcx = false;
        decode_tricore_calls(&code, 0x1000, 0x100C, &map, &mut directs, &mut ind, &mut svlcx);
        assert!(svlcx);
        assert!(directs.contains("callee"));
        assert_eq!(ind, 1);
    }

    #[test]
    fn test_rh850_jarl_and_jmp_decode() {
        // jarl +0x20, lp -> hw0=0xFF80, hw1=0x0020; jmp [r6] -> hw0=0x0066; jmp [lp] -> hw0=0x007F
        let mut code = Vec::new();
        code.extend_from_slice(&0xFF80u16.to_le_bytes());
        code.extend_from_slice(&0x0020u16.to_le_bytes());
        code.extend_from_slice(&0x0066u16.to_le_bytes());
        code.extend_from_slice(&0x007Fu16.to_le_bytes());
        let mut map = BTreeMap::new();
        map.insert(0x2020u32, "rh_callee".to_string());
        let mut directs = BTreeSet::new();
        let mut ind = 0;
        decode_rh850_calls(&code, 0x2000, 0x2008, &map, &mut directs, &mut ind);
        assert!(directs.contains("rh_callee"));
        assert_eq!(ind, 1);
    }

    #[test]
    fn test_scc_and_worst_chain_and_csa() {
        let mut funcs = BTreeMap::new();
        funcs.insert(
            "root".into(),
            FuncInfo {
                name: "root".into(),
                addr: 0,
                size: 4,
                frame_bytes: 32,
                has_stack_size: true,
                has_svlcx: true,
                direct_calls: BTreeSet::from(["mid".to_string()]),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        funcs.insert(
            "mid".into(),
            FuncInfo {
                name: "mid".into(),
                addr: 4,
                size: 4,
                frame_bytes: 64,
                has_stack_size: true,
                has_svlcx: false,
                direct_calls: BTreeSet::from(["leaf".to_string()]),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        funcs.insert(
            "leaf".into(),
            FuncInfo {
                name: "leaf".into(),
                addr: 8,
                size: 4,
                frame_bytes: 16,
                has_stack_size: true,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        assert!(find_sccs(&funcs).is_empty());
        let mut visiting = HashSet::new();
        let mut memo = HashMap::new();
        let (ws, wc, chain, cyc, unr) =
            compute_worst("root", &funcs, true, &mut visiting, &mut memo);
        assert_eq!(ws, 112);
        assert_eq!(wc, 3); // root upper+lower (svlcx) + mid upper
        assert_eq!(chain, vec!["root", "mid", "leaf"]);
        assert!(!cyc && !unr);

        funcs.get_mut("leaf").unwrap().direct_calls.insert("mid".into());
        let sccs = find_sccs(&funcs);
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0], vec!["leaf", "mid"]);
    }
}
