//! Zero-dependency static worst-case stack-usage and call-graph analyzer for
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects/executables.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

pub const EM_V800: u16 = 36;
pub const EM_TRICORE: u16 = 44;
const ET_REL: u16 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_PROGBITS: u32 = 1;
const SHF_EXECINSTR: u32 = 0x4;
const STT_FUNC: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackSizeSource {
    Section,
    Disasm,
    Override,
    Unknown,
}

impl StackSizeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Section => "section",
            Self::Disasm => "disasm",
            Self::Override => "override",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuncInfo {
    pub name: String,
    pub addr: u32,
    pub size: u32,
    pub frame_bytes: u64,
    pub has_stack_size: bool,
    pub stack_size_source: StackSizeSource,
    pub has_svlcx: bool,
    pub direct_calls: BTreeSet<String>,
    pub indirect_calls: usize,
    pub bound_indirect_callees: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsrSpec {
    pub symbol: String,
    pub priority: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsrReport {
    pub symbol: String,
    pub priority: u32,
    pub worst_stack_bytes: u64,
    pub worst_csa_frames: u64,
    pub critical_chain: Vec<String>,
    pub has_cycle: bool,
    pub unresolved_indirect: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsrLevelReport {
    pub priority: u32,
    pub max_stack_bytes: u64,
    pub max_csa_frames: u64,
    pub worst_isr: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyzerConfig {
    pub entries: Vec<String>,
    pub isrs: Vec<IsrSpec>,
    pub indirect_calls: BTreeMap<String, BTreeSet<String>>,
    pub stack_overrides: BTreeMap<String, u64>,
    pub max_stack: Option<u64>,
    pub max_csa: Option<u64>,
    pub strict: bool,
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
    pub isrs: Vec<IsrReport>,
    pub isr_preemption_levels: Vec<IsrLevelReport>,
    pub system_worst_stack_bytes: u64,
    pub system_worst_csa_frames: u64,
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
    let end = off
        .checked_add(2)
        .ok_or_else(|| format!("truncated u16 at {off}"))?;
    let s = b
        .get(off..end)
        .ok_or_else(|| format!("truncated u16 at {off}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let end = off
        .checked_add(4)
        .ok_or_else(|| format!("truncated u32 at {off}"))?;
    let s = b
        .get(off..end)
        .ok_or_else(|| format!("truncated u32 at {off}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn section_slice<'a>(bytes: &'a [u8], off: u32, size: u32, err: &str) -> Result<&'a [u8], String> {
    let start = off as usize;
    let end = start
        .checked_add(size as usize)
        .ok_or_else(|| err.to_string())?;
    bytes.get(start..end).ok_or_else(|| err.to_string())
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

/// Parse indirect-call bounds lines of the form `<caller>: <callee1>, <callee2>`.
/// Blank lines and `#` comments are ignored. Malformed lines return an error
/// containing the 1-based line number and reason.
pub fn parse_indirect_bounds(spec: &str) -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (idx, line) in spec.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((caller_raw, callees_raw)) = trimmed.split_once(':') else {
            return Err(format!(
                "line {line_no}: expected '<caller>: <callee1>, <callee2>' (missing ':')"
            ));
        };
        let caller = caller_raw.trim();
        if caller.is_empty() {
            return Err(format!("line {line_no}: empty caller before ':'"));
        }
        let mut parsed_callees = Vec::new();
        for c in callees_raw.split(',') {
            let cn = c.trim();
            if !cn.is_empty() {
                parsed_callees.push(cn.to_string());
            }
        }
        if parsed_callees.is_empty() {
            return Err(format!(
                "line {line_no}: caller '{caller}' lists no callees"
            ));
        }
        let entry = out.entry(caller.to_string()).or_default();
        entry.extend(parsed_callees);
    }
    Ok(out)
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

fn suggest_close_symbols(
    target: &str,
    funcs: &BTreeMap<String, FuncInfo>,
    limit: usize,
) -> Vec<String> {
    if target.is_empty() || funcs.is_empty() || limit == 0 {
        return Vec::new();
    }
    let target_lower = target.to_ascii_lowercase();
    let target_len = target_lower.chars().count();
    let max_dist = if target_len <= 2 {
        1
    } else {
        (target_len / 2).clamp(2, 4)
    };

    let mut scored: Vec<(usize, usize, &str)> = Vec::new();
    for name in funcs.keys() {
        let cand_lower = name.to_ascii_lowercase();
        let dist = levenshtein_distance(&target_lower, &cand_lower);
        let is_substr = target_len >= 3
            && (cand_lower.contains(&target_lower) || target_lower.contains(&cand_lower));
        if dist <= max_dist || is_substr {
            let exact_dist = levenshtein_distance(target, name);
            scored.push((dist, exact_dist, name.as_str()));
        }
    }
    scored.sort_unstable();
    scored
        .into_iter()
        .take(limit)
        .map(|(_, _, name)| name.to_string())
        .collect()
}

fn validate_config_symbols(
    cfg: &AnalyzerConfig,
    funcs: &BTreeMap<String, FuncInfo>,
) -> Result<(), String> {
    let mut missing: Vec<(String, String)> = Vec::new();

    for entry in &cfg.entries {
        if !funcs.contains_key(entry) {
            missing.push((entry.clone(), "entries".to_string()));
        }
    }
    for isr in &cfg.isrs {
        if !funcs.contains_key(&isr.symbol) {
            missing.push((
                isr.symbol.clone(),
                format!("isrs (priority {})", isr.priority),
            ));
        }
    }
    for (caller, callees) in &cfg.indirect_calls {
        if !funcs.contains_key(caller) {
            missing.push((caller.clone(), "indirect_calls caller".to_string()));
        }
        for callee in callees {
            if !funcs.contains_key(callee) {
                missing.push((
                    callee.clone(),
                    format!("indirect_calls callee for '{caller}'"),
                ));
            }
        }
    }
    for sym in cfg.stack_overrides.keys() {
        if !funcs.contains_key(sym) {
            missing.push((sym.clone(), "stack_overrides".to_string()));
        }
    }

    if missing.is_empty() {
        return Ok(());
    }

    let mut msg = String::from("unknown symbol(s) in configuration:");
    for (sym, source) in missing {
        let suggestions = suggest_close_symbols(&sym, funcs, 3);
        if suggestions.is_empty() {
            msg.push_str(&format!("\n  - '{sym}' (in {source})"));
        } else {
            msg.push_str(&format!(
                "\n  - '{sym}' (in {source}); did you mean: {}?",
                suggestions.join(", ")
            ));
        }
    }
    Err(msg)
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
                    if (target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(name.clone());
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
                    if (b0 != 0x1D || target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(name.clone());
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

        // 32-bit PREPARE32 shares (hw0 & 0x07C0) == 0x0780 with jarl/jr disp22.
        if (hw0 & 0xFFC0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            if ((insn >> 16) & 0x1F) == 0b00001 {
                off += 4;
                continue;
            }
        }

        // 32-bit jarl/jr disp22: hw0 = (reg2 << 11) | 0x0780 | disp22{21-16}
        if (hw0 & 0x07C0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let reg2 = (hw0 >> 11) & 0x1F;
            let disp22 = ((u32::from(hw0 & 0x3F) << 16) | u32::from(hw1)) & 0x3F_FFFE;
            let disp = sext(disp22, 22);
            let target = (pc as i64 + disp) as u32;
            if (reg2 != 0 || target < base_addr || target >= func_end)
                && let Some(name) = addr_to_func.get(&target)
            {
                direct_out.insert(name.clone());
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
            if (reg2 != 0 || target < base_addr || target >= func_end)
                && let Some(name) = addr_to_func.get(&target)
            {
                direct_out.insert(name.clone());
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
) -> Result<(u64, u64, Vec<String>, bool, bool), String> {
    if let Some(cached) = memo.get(name) {
        return Ok(cached.clone());
    }
    let Some(info) = funcs.get(name) else {
        return Ok((0, 0, vec![name.to_string()], false, false));
    };
    if !visiting.insert(name.to_string()) {
        return Ok((0, 0, vec![format!("{name} (cycle)")], true, false));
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
        let (cs, cc, cchain, cyc, unr) = compute_worst(callee, funcs, is_tricore, visiting, memo)?;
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
    let total_stack = info
        .frame_bytes
        .checked_add(best_child_stack)
        .ok_or_else(|| format!("stack usage overflow while analyzing '{name}'"))?;
    let total_csa = self_csa
        .checked_add(best_child_csa)
        .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
    let res = (total_stack, total_csa, chain, has_cycle, unresolved);
    memo.insert(name.to_string(), res.clone());
    Ok(res)
}

/// Estimate a TriCore function's static frame allocation from its prologue
/// bytes when `.stack_sizes` metadata is missing.
/// Stops at the first branch, call, or return instruction.
pub fn estimate_tricore_frame_bytes(code: &[u8]) -> Option<u64> {
    let mut off = 0usize;
    let mut frame = 0u64;
    let mut found = false;
    while off < code.len() {
        let b0 = code[off];
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            if b0 == 0x20 {
                // SUB_A16_sp: sub.a a10, imm8
                let imm8 = u64::from(code[off + 1]);
                if imm8 > 0 {
                    frame = frame.saturating_add(imm8);
                    found = true;
                }
            } else if hw == 0x9000
                || matches!(
                    b0,
                    0x3C | 0xDC
                        | 0x7C
                        | 0xFC
                        | 0x1E
                        | 0x5E
                        | 0x6E
                        | 0x7E
                        | 0x9E
                        | 0xBE
                        | 0xDE
                        | 0xEE
                        | 0xFE
                )
            {
                break;
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let insn = u32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
            let rd = (insn >> 8) & 0xF;
            let rs1 = (insn >> 12) & 0xF;
            match b0 {
                0x49 => {
                    // LEA32 (BO): lea a10, [a10]off10
                    let op2 = (insn >> 22) & 0x3F;
                    if rd == 10 && rs1 == 10 && op2 == 0x28 {
                        let off10 = (((insn >> 28) & 0xF) << 6) | ((insn >> 16) & 0x3F);
                        let delta = sext(off10, 10);
                        if delta < 0 {
                            frame = frame.saturating_add((-delta) as u64);
                            found = true;
                        }
                    }
                }
                0xD9 => {
                    // LEA32_bol (BOL): lea a10, [a10]off16
                    if rd == 10 && rs1 == 10 {
                        let off16 = (((insn >> 22) & 0x3F) << 10)
                            | (((insn >> 28) & 0xF) << 6)
                            | ((insn >> 16) & 0x3F);
                        let delta = sext(off16, 16);
                        if delta < 0 {
                            frame = frame.saturating_add((-delta) as u64);
                            found = true;
                        }
                    }
                }
                0x6D | 0x61 | 0xED | 0x2D | 0x1D | 0x9D | 0x5D | 0x1F | 0x3F | 0x5F | 0x6F
                | 0x7F | 0x9F | 0xBF | 0xDF | 0xEF | 0xFF => break,
                0x0D => {
                    // Stop on SYS ret (0x00) / rfe (0x07), but keep scanning past svlcx (0x08).
                    let op2 = (insn >> 22) & 0x3F;
                    if op2 == 0x00 || op2 == 0x07 {
                        break;
                    }
                }
                _ => {}
            }
            off += 4;
        }
    }
    if found { Some(frame) } else { None }
}

/// Estimate an RH850 function's static frame allocation from its prologue bytes
/// when `.stack_sizes` metadata is missing.
/// Stops at the first branch, call, dispose, or return instruction.
pub fn estimate_rh850_frame_bytes(code: &[u8]) -> Option<u64> {
    let mut off = 0usize;
    let mut frame = 0u64;
    let mut found = false;
    while off + 2 <= code.len() {
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        // 16-bit jmp [reg1] or bcond disp9
        if (hw0 & 0xFFE0) == 0x0060 || (hw0 & 0x0780) == 0x0580 {
            break;
        }
        // 16-bit add imm5, reg2 (r3 = sp)
        if ((hw0 >> 5) & 0x3F) == 0b010010 {
            let reg2 = (hw0 >> 11) & 0x1F;
            let imm5 = sext(u32::from(hw0 & 0x1F), 5);
            if reg2 == 3 && imm5 < 0 {
                frame = frame.saturating_add((-imm5) as u64);
                found = true;
            }
            off += 2;
            continue;
        }
        // 48-bit jarl/jr disp32
        if (hw0 & 0x07FF) == 0x02E0 {
            break;
        }
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            // PREPARE32: list12 (saved regs) + imm5 (extra words).
            // Check BEFORE jarl/jr disp22 since both match (hw0 & 0x07C0) == 0x0780.
            if ((insn >> 6) & 0x3FF) == 0b0000011110 && ((insn >> 16) & 0x1F) == 0b00001 {
                let list12 = ((insn >> 21) << 1) | (insn & 1);
                let imm5 = (insn >> 1) & 0x1F;
                let total = u64::from(list12.count_ones() + imm5) * 4;
                if total > 0 {
                    frame = frame.saturating_add(total);
                    found = true;
                }
                off += 4;
                continue;
            }
            // DISPOSE32 / DISPOSE32_RET
            if ((insn >> 6) & 0x3FF) == 0b0000011001 {
                break;
            }
            // 32-bit jarl [reg1], reg2 or jarl/jr disp22
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160) || (hw0 & 0x07C0) == 0x0780 {
                break;
            }
            // ADDI32_ri (0b110000) / MOVEA32_ri (0b110001): reg1=r3, reg2=r3, imm16<0
            let op6 = (hw0 >> 5) & 0x3F;
            if op6 == 0b110000 || op6 == 0b110001 {
                let reg1 = hw0 & 0x1F;
                let reg2 = (hw0 >> 11) & 0x1F;
                let imm16 = (hw1 as i16) as i64;
                if reg1 == 3 && reg2 == 3 && imm16 < 0 {
                    frame = frame.saturating_add((-imm16) as u64);
                    found = true;
                }
                off += 4;
                continue;
            }
        } else if (hw0 & 0x07C0) == 0x0780 {
            break;
        }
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
    if found { Some(frame) } else { None }
}

#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(u64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(BTreeMap<String, JsonVal>),
}

/// Maximum allowed nesting depth for JSON configuration manifests.
pub const MAX_JSON_DEPTH: usize = 128;

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == ch => {
                self.pos += 1;
                Ok(())
            }
            _ => Err(format!(
                "JSON parse error at byte {}: expected '{}'",
                self.pos, ch as char
            )),
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "JSON parse error: truncated escape".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => {
                            return Err(format!(
                                "JSON parse error at byte {}: unsupported escape \\{}",
                                self.pos, esc as char
                            ));
                        }
                    }
                }
                c if c.is_ascii() => out.push(c as char),
                _ => {
                    let start = self.pos - 1;
                    while self
                        .bytes
                        .get(self.pos)
                        .is_some_and(|&x| (x & 0xC0) == 0x80)
                    {
                        self.pos += 1;
                    }
                    let s = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|_| format!("JSON parse error at byte {start}: invalid UTF-8"))?;
                    out.push_str(s);
                }
            }
        }
        Err("JSON parse error: unterminated string".to_string())
    }

    fn parse_u64(&mut self) -> Result<u64, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!(
                "JSON parse error at byte {}: expected unsigned integer",
                self.pos
            ));
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "invalid number".to_string())?;
        s.parse::<u64>()
            .map_err(|_| format!("JSON parse error at byte {start}: invalid integer '{s}'"))
    }

    fn with_depth<F>(&mut self, f: F) -> Result<JsonVal, String>
    where
        F: FnOnce(&mut Self) -> Result<JsonVal, String>,
    {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(format!(
                "JSON parse error at byte {}: maximum nesting depth ({MAX_JSON_DEPTH}) exceeded",
                self.pos
            ));
        }
        self.depth += 1;
        let res = f(self);
        self.depth -= 1;
        res
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'"') => Ok(JsonVal::Str(self.parse_str()?)),
            Some(b'0'..=b'9') => Ok(JsonVal::Num(self.parse_u64()?)),
            Some(b't') if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(JsonVal::Bool(false))
            }
            Some(b'n') if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(JsonVal::Null)
            }
            Some(b'[') => self.with_depth(|p| {
                p.pos += 1;
                let mut arr = Vec::new();
                p.skip_ws();
                if p.peek() == Some(b']') {
                    p.pos += 1;
                    return Ok(JsonVal::Arr(arr));
                }
                loop {
                    arr.push(p.parse_val()?);
                    p.skip_ws();
                    match p.peek() {
                        Some(b',') => p.pos += 1,
                        Some(b']') => {
                            p.pos += 1;
                            return Ok(JsonVal::Arr(arr));
                        }
                        _ => {
                            return Err(format!(
                                "JSON parse error at byte {}: expected ',' or ']'",
                                p.pos
                            ));
                        }
                    }
                }
            }),
            Some(b'{') => self.with_depth(|p| {
                p.pos += 1;
                let mut map = BTreeMap::new();
                p.skip_ws();
                if p.peek() == Some(b'}') {
                    p.pos += 1;
                    return Ok(JsonVal::Obj(map));
                }
                loop {
                    let k = p.parse_str()?;
                    p.expect(b':')?;
                    let v = p.parse_val()?;
                    map.insert(k, v);
                    p.skip_ws();
                    match p.peek() {
                        Some(b',') => p.pos += 1,
                        Some(b'}') => {
                            p.pos += 1;
                            return Ok(JsonVal::Obj(map));
                        }
                        _ => {
                            return Err(format!(
                                "JSON parse error at byte {}: expected ',' or '}}'",
                                p.pos
                            ));
                        }
                    }
                }
            }),
            _ => Err(format!("JSON parse error at byte {}", self.pos)),
        }
    }
}

/// Parse a zero-dependency JSON analyzer configuration manifest.
pub fn parse_config_json(input: &str) -> Result<AnalyzerConfig, String> {
    let mut p = JsonParser {
        bytes: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let root = p.parse_val()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(format!(
            "JSON parse error: trailing bytes at offset {}",
            p.pos
        ));
    }
    let JsonVal::Obj(obj) = root else {
        return Err("config root must be a JSON object".to_string());
    };

    let mut cfg = AnalyzerConfig::default();
    for (k, v) in obj {
        match (k.as_str(), v) {
            ("entries", JsonVal::Arr(arr)) => {
                for item in arr {
                    let JsonVal::Str(s) = item else {
                        return Err("config 'entries' elements must be strings".to_string());
                    };
                    cfg.entries.push(s);
                }
            }
            ("isrs", JsonVal::Arr(arr)) => {
                for item in arr {
                    let JsonVal::Obj(o) = item else {
                        return Err("config 'isrs' elements must be objects".to_string());
                    };
                    let Some(JsonVal::Str(symbol)) = o.get("symbol") else {
                        return Err("ISR entry missing string 'symbol'".to_string());
                    };
                    let Some(JsonVal::Num(priority)) = o.get("priority") else {
                        return Err(format!("ISR '{symbol}' missing integer 'priority'"));
                    };
                    let prio_u32 = u32::try_from(*priority)
                        .map_err(|_| format!("ISR '{symbol}' priority overflows u32"))?;
                    cfg.isrs.push(IsrSpec {
                        symbol: symbol.clone(),
                        priority: prio_u32,
                    });
                }
            }
            ("indirect_calls", JsonVal::Obj(map)) => {
                for (caller, callees) in map {
                    let JsonVal::Arr(arr) = callees else {
                        return Err(format!(
                            "indirect_calls['{caller}'] must be an array of strings"
                        ));
                    };
                    let set = cfg.indirect_calls.entry(caller).or_default();
                    for item in arr {
                        let JsonVal::Str(s) = item else {
                            return Err("indirect_calls callee must be a string".to_string());
                        };
                        set.insert(s);
                    }
                }
            }
            ("stack_overrides", JsonVal::Obj(map)) => {
                for (sym, bytes) in map {
                    let JsonVal::Num(b) = bytes else {
                        return Err(format!("stack_overrides['{sym}'] must be an integer"));
                    };
                    cfg.stack_overrides.insert(sym, b);
                }
            }
            ("max_stack", JsonVal::Num(b)) => cfg.max_stack = Some(b),
            ("max_stack", JsonVal::Null) => cfg.max_stack = None,
            ("max_csa", JsonVal::Num(c)) => cfg.max_csa = Some(c),
            ("max_csa", JsonVal::Null) => cfg.max_csa = None,
            ("strict", JsonVal::Bool(b)) => cfg.strict = b,
            (other, _) => return Err(format!("unknown or invalid config key '{other}'")),
        }
    }
    Ok(cfg)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

fn dot_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_control() => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Analyze a little-endian ELF32 image with full configuration support.
pub fn analyze_elf_with_config(
    bytes: &[u8],
    cfg: &AnalyzerConfig,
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

    let shstr_hdr_off = e_shstrndx
        .checked_mul(e_shentsize)
        .and_then(|o| e_shoff.checked_add(o))
        .ok_or_else(|| "ELF section header table offset overflow".to_string())?;
    let shstr_off = rd_u32(
        bytes,
        shstr_hdr_off
            .checked_add(16)
            .ok_or_else(|| "ELF section header offset overflow".to_string())?,
    )?;
    let shstr_sz = rd_u32(
        bytes,
        shstr_hdr_off
            .checked_add(20)
            .ok_or_else(|| "ELF section header offset overflow".to_string())?,
    )?;
    let shstrtab = section_slice(bytes, shstr_off, shstr_sz, "truncated .shstrtab")?;

    let mut sections = Vec::with_capacity(e_shnum);
    for i in 0..e_shnum {
        let base = i
            .checked_mul(e_shentsize)
            .and_then(|o| e_shoff.checked_add(o))
            .ok_or_else(|| "ELF section header offset overflow".to_string())?;
        let field = |delta: usize| {
            base.checked_add(delta)
                .ok_or_else(|| "ELF section header offset overflow".to_string())
        };
        sections.push(SectionHeader {
            name: cstr(shstrtab, rd_u32(bytes, base)? as usize),
            sh_type: rd_u32(bytes, field(4)?)?,
            sh_flags: rd_u32(bytes, field(8)?)?,
            sh_addr: rd_u32(bytes, field(12)?)?,
            sh_offset: rd_u32(bytes, field(16)?)?,
            sh_size: rd_u32(bytes, field(20)?)?,
            sh_link: rd_u32(bytes, field(24)?)?,
            sh_info: rd_u32(bytes, field(28)?)?,
            sh_entsize: rd_u32(bytes, field(36)?)?,
        });
    }

    let mut syms = Vec::new();
    for sh in &sections {
        if sh.sh_type == SHT_SYMTAB && sh.sh_entsize >= 16 {
            let link_idx = sh.sh_link as usize;
            if link_idx >= sections.len() || sections[link_idx].sh_type != SHT_STRTAB {
                continue;
            }
            let strtab = section_slice(
                bytes,
                sections[link_idx].sh_offset,
                sections[link_idx].sh_size,
                "truncated .strtab",
            )?;
            let count = (sh.sh_size / sh.sh_entsize) as usize;
            for i in 0..count {
                let pos = i
                    .checked_mul(sh.sh_entsize as usize)
                    .and_then(|o| (sh.sh_offset as usize).checked_add(o))
                    .ok_or_else(|| "truncated .symtab".to_string())?;
                let field = |delta: usize| {
                    pos.checked_add(delta)
                        .ok_or_else(|| "truncated .symtab".to_string())
                };
                let st_name = rd_u32(bytes, pos)? as usize;
                let st_value = rd_u32(bytes, field(4)?)?;
                let st_size = rd_u32(bytes, field(8)?)?;
                let st_info = *bytes.get(field(12)?).unwrap_or(&0);
                let shndx = rd_u16(bytes, field(14)?)?;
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
            let sec = sections.get(sym.shndx as usize).ok_or_else(|| {
                format!(
                    "symbol '{}' has out-of-bounds section index {}",
                    sym.name, sym.shndx
                )
            })?;
            let abs_addr = if e_type == ET_REL {
                sec.sh_addr.wrapping_add(sym.value)
            } else {
                sym.value
            };
            addr_to_func
                .entry(abs_addr)
                .or_insert_with(|| sym.name.clone());
            funcs.entry(sym.name.clone()).or_insert_with(|| FuncInfo {
                name: sym.name.clone(),
                addr: abs_addr,
                size: sym.size,
                frame_bytes: 0,
                has_stack_size: false,
                stack_size_source: StackSizeSource::Unknown,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            });
        }
    }

    validate_config_symbols(cfg, &funcs)?;

    // Parse `.stack_sizes` sections (handling optional `.rela.stack_sizes` in ET_REL).
    let mut relas_by_sec: HashMap<usize, BTreeMap<u32, u32>> = HashMap::new();
    for sh in &sections {
        if sh.sh_type == SHT_RELA && sh.sh_entsize >= 12 {
            let target_sec = sh.sh_info as usize;
            let count = (sh.sh_size / sh.sh_entsize) as usize;
            let map = relas_by_sec.entry(target_sec).or_default();
            for i in 0..count {
                let pos = i
                    .checked_mul(sh.sh_entsize as usize)
                    .and_then(|o| (sh.sh_offset as usize).checked_add(o))
                    .ok_or_else(|| "truncated .rela section".to_string())?;
                let r_offset = rd_u32(bytes, pos)?;
                let r_info = rd_u32(
                    bytes,
                    pos.checked_add(4)
                        .ok_or_else(|| "truncated .rela section".to_string())?,
                )?;
                let sym_idx = r_info >> 8;
                map.insert(r_offset, sym_idx);
            }
        }
    }

    for (sec_idx, sh) in sections.iter().enumerate() {
        if sh.name != ".stack_sizes" {
            continue;
        }
        let data = section_slice(bytes, sh.sh_offset, sh.sh_size, "truncated .stack_sizes")?;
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
            if let Some(name) = target_name
                && let Some(fi) = funcs.get_mut(&name)
            {
                fi.frame_bytes = fi.frame_bytes.max(frame_sz);
                fi.has_stack_size = true;
                fi.stack_size_source = StackSizeSource::Section;
            }
        }
    }

    // Apply indirect-call bindings from config.
    for (caller, callees) in &cfg.indirect_calls {
        if let Some(fi) = funcs.get_mut(caller) {
            fi.bound_indirect_callees.extend(callees.iter().cloned());
        }
    }

    // Decode call instructions and disassembly frame-size fallback.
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
        let Some(f_off) = (sec.sh_offset as usize).checked_add(rel) else {
            continue;
        };
        let Some(f_end) = f_off.checked_add(size as usize) else {
            continue;
        };
        let Some(code) = bytes.get(f_off..f_end) else {
            continue;
        };
        let mut directs = BTreeSet::new();
        let mut indirects = 0usize;
        let mut has_svlcx = false;
        let est_frame = if is_tricore {
            decode_tricore_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirects,
                &mut has_svlcx,
            );
            estimate_tricore_frame_bytes(code)
        } else {
            decode_rh850_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirects,
            );
            estimate_rh850_frame_bytes(code)
        };
        if let Some(fi) = funcs.get_mut(&name) {
            fi.direct_calls = directs;
            fi.indirect_calls = indirects;
            fi.has_svlcx = has_svlcx;
            if !fi.has_stack_size
                && let Some(bytes_est) = est_frame
            {
                fi.frame_bytes = bytes_est;
                fi.stack_size_source = StackSizeSource::Disasm;
            }
        }
    }

    // Apply explicit stack_overrides last so user bounds take precedence.
    for (sym, override_bytes) in &cfg.stack_overrides {
        if let Some(fi) = funcs.get_mut(sym) {
            fi.frame_bytes = *override_bytes;
            fi.stack_size_source = StackSizeSource::Override;
        }
    }

    let recursive_sccs = find_sccs(&funcs);
    let unresolved_indirect_callers: Vec<String> = funcs
        .values()
        .filter(|f| f.indirect_calls > 0 && f.bound_indirect_callees.is_empty())
        .map(|f| f.name.clone())
        .collect();

    let mut roots: Vec<String> = cfg.entries.clone();
    if roots.is_empty() {
        for cand in ["_start", "main", "rust_main"] {
            if funcs.contains_key(cand) {
                roots.push(cand.to_string());
            }
        }
        for fi in funcs.values() {
            if fi.has_svlcx
                && !roots.contains(&fi.name)
                && !cfg.isrs.iter().any(|isr| isr.symbol == fi.name)
            {
                roots.push(fi.name.clone());
            }
        }
        if roots.is_empty()
            && let Some(first) = funcs.keys().next()
        {
            roots.push(first.clone());
        }
    }

    let mut entries = Vec::new();
    let mut memo = HashMap::new();
    for root in roots {
        let mut visiting = HashSet::new();
        let (ws, wc, chain, cyc, unr) =
            compute_worst(&root, &funcs, is_tricore, &mut visiting, &mut memo)?;
        entries.push(EntryReport {
            entry: root,
            worst_stack_bytes: ws,
            worst_csa_frames: wc,
            critical_chain: chain,
            has_cycle: cyc,
            unresolved_indirect: unr,
        });
    }

    // Compute per-ISR worst case and preemption-priority nesting budget.
    let mut isrs = Vec::new();
    let mut levels: BTreeMap<u32, IsrLevelReport> = BTreeMap::new();
    for spec in &cfg.isrs {
        let mut visiting = HashSet::new();
        let (ws, wc_body, chain, cyc, unr) =
            compute_worst(&spec.symbol, &funcs, is_tricore, &mut visiting, &mut memo)?;
        // Hardware entry into a TriCore ISR saves 1 upper-context CSA frame.
        let wc = if is_tricore {
            wc_body
                .checked_add(1)
                .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?
        } else {
            wc_body
        };
        let lvl = levels
            .entry(spec.priority)
            .or_insert_with(|| IsrLevelReport {
                priority: spec.priority,
                max_stack_bytes: 0,
                max_csa_frames: 0,
                worst_isr: spec.symbol.clone(),
            });
        if ws > lvl.max_stack_bytes || (ws == lvl.max_stack_bytes && wc > lvl.max_csa_frames) {
            lvl.max_stack_bytes = ws;
            lvl.max_csa_frames = wc;
            lvl.worst_isr = spec.symbol.clone();
        }
        isrs.push(IsrReport {
            symbol: spec.symbol.clone(),
            priority: spec.priority,
            worst_stack_bytes: ws,
            worst_csa_frames: wc,
            critical_chain: chain,
            has_cycle: cyc,
            unresolved_indirect: unr,
        });
    }

    let isr_preemption_levels: Vec<IsrLevelReport> = levels.into_values().collect();
    let max_entry_stack = entries
        .iter()
        .map(|e| e.worst_stack_bytes)
        .max()
        .unwrap_or(0);
    let max_entry_csa = entries
        .iter()
        .map(|e| e.worst_csa_frames)
        .max()
        .unwrap_or(0);
    let isr_stack_sum = isr_preemption_levels
        .iter()
        .try_fold(0u64, |acc, l| acc.checked_add(l.max_stack_bytes))
        .ok_or_else(|| "stack usage overflow across ISR preemption levels".to_string())?;
    let isr_csa_sum = isr_preemption_levels
        .iter()
        .try_fold(0u64, |acc, l| acc.checked_add(l.max_csa_frames))
        .ok_or_else(|| "CSA frame count overflow across ISR preemption levels".to_string())?;
    let system_worst_stack_bytes = max_entry_stack
        .checked_add(isr_stack_sum)
        .ok_or_else(|| "system stack usage overflow".to_string())?;
    let system_worst_csa_frames = max_entry_csa
        .checked_add(isr_csa_sum)
        .ok_or_else(|| "system CSA frame count overflow".to_string())?;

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
        isrs,
        isr_preemption_levels,
        system_worst_stack_bytes,
        system_worst_csa_frames,
    })
}

pub fn analyze_elf(
    bytes: &[u8],
    requested_entries: &[String],
    indirect_spec: Option<&str>,
) -> Result<AnalysisReport, String> {
    let mut cfg = AnalyzerConfig {
        entries: requested_entries.to_vec(),
        ..AnalyzerConfig::default()
    };
    if let Some(spec) = indirect_spec {
        cfg.indirect_calls = parse_indirect_bounds(spec)?;
    }
    analyze_elf_with_config(bytes, &cfg)
}

pub fn render_dot(report: &AnalysisReport) -> String {
    let mut out = String::from("digraph callgraph {\n  node [shape=box];\n");
    for fi in report.functions.values() {
        let escaped_name = dot_escape(&fi.name);
        let label = if report.e_machine == EM_TRICORE && fi.has_svlcx {
            format!("{escaped_name}\\n{} B (svlcx)", fi.frame_bytes)
        } else {
            format!("{escaped_name}\\n{} B", fi.frame_bytes)
        };
        out.push_str(&format!("  \"{escaped_name}\" [label=\"{label}\"];\n"));
        for c in &fi.direct_calls {
            let escaped_callee = dot_escape(c);
            out.push_str(&format!("  \"{escaped_name}\" -> \"{escaped_callee}\";\n"));
        }
        for c in &fi.bound_indirect_callees {
            let escaped_callee = dot_escape(c);
            out.push_str(&format!(
                "  \"{escaped_name}\" -> \"{escaped_callee}\" [style=dashed];\n"
            ));
        }
    }
    out.push_str("}\n");
    out
}

pub fn render_json(report: &AnalysisReport) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str(&format!("  \"arch\": \"{}\",\n", json_escape(&report.arch)));
    s.push_str(&format!("  \"e_machine\": {},\n", report.e_machine));
    s.push_str(&format!(
        "  \"function_count\": {},\n",
        report.functions.len()
    ));
    s.push_str(&format!(
        "  \"system_worst_stack_bytes\": {},\n",
        report.system_worst_stack_bytes
    ));
    s.push_str(&format!(
        "  \"system_worst_csa_frames\": {},\n",
        report.system_worst_csa_frames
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
            s.push_str(&format!("\"{}\"", json_escape(n)));
        }
        s.push(']');
    }
    s.push_str("],\n");
    s.push_str("  \"unresolved_indirect_callers\": [");
    for (i, n) in report.unresolved_indirect_callers.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&format!("\"{}\"", json_escape(n)));
    }
    s.push_str("],\n");
    s.push_str("  \"functions\": {\n");
    for (i, fi) in report.functions.values().enumerate() {
        s.push_str(&format!(
            "    \"{}\": {{\"frame_bytes\": {}, \"stack_size_source\": \"{}\", \
             \"has_svlcx\": {}}}",
            json_escape(&fi.name),
            fi.frame_bytes,
            fi.stack_size_source.as_str(),
            fi.has_svlcx
        ));
        s.push_str(if i + 1 < report.functions.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    s.push_str("  },\n");
    s.push_str("  \"entries\": [\n");
    for (i, e) in report.entries.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"entry\": \"{}\",\n",
            json_escape(&e.entry)
        ));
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
            s.push_str(&format!("\"{}\"", json_escape(n)));
        }
        s.push_str("]\n");
        s.push_str(if i + 1 < report.entries.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ],\n");
    s.push_str("  \"isrs\": [\n");
    for (i, isr) in report.isrs.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"symbol\": \"{}\",\n",
            json_escape(&isr.symbol)
        ));
        s.push_str(&format!("      \"priority\": {},\n", isr.priority));
        s.push_str(&format!(
            "      \"worst_stack_bytes\": {},\n",
            isr.worst_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_csa_frames\": {},\n",
            isr.worst_csa_frames
        ));
        s.push_str(&format!("      \"has_cycle\": {},\n", isr.has_cycle));
        s.push_str(&format!(
            "      \"unresolved_indirect\": {},\n",
            isr.unresolved_indirect
        ));
        s.push_str("      \"critical_chain\": [");
        for (j, n) in isr.critical_chain.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("\"{}\"", json_escape(n)));
        }
        s.push_str("]\n");
        s.push_str(if i + 1 < report.isrs.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ],\n");
    s.push_str("  \"isr_preemption_levels\": [\n");
    for (i, lvl) in report.isr_preemption_levels.iter().enumerate() {
        s.push_str(&format!(
            "    {{\"priority\": {}, \"max_stack_bytes\": {}, \"max_csa_frames\": {}, \
             \"worst_isr\": \"{}\"}}",
            lvl.priority,
            lvl.max_stack_bytes,
            lvl.max_csa_frames,
            json_escape(&lvl.worst_isr)
        ));
        s.push_str(if i + 1 < report.isr_preemption_levels.len() {
            ",\n"
        } else {
            "\n"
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
        decode_tricore_calls(
            &code,
            0x1000,
            0x100C,
            &map,
            &mut directs,
            &mut ind,
            &mut svlcx,
        );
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
                stack_size_source: StackSizeSource::Section,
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
                stack_size_source: StackSizeSource::Section,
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
                stack_size_source: StackSizeSource::Section,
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
            compute_worst("root", &funcs, true, &mut visiting, &mut memo).unwrap();
        assert_eq!(ws, 112);
        assert_eq!(wc, 3); // root upper+lower (svlcx) + mid upper
        assert_eq!(chain, vec!["root", "mid", "leaf"]);
        assert!(!cyc && !unr);

        funcs
            .get_mut("leaf")
            .unwrap()
            .direct_calls
            .insert("mid".into());
        let sccs = find_sccs(&funcs);
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0], vec!["leaf", "mid"]);
    }

    #[test]
    fn test_tricore_disasm_frame_estimation() {
        // sub.a a10, 0x30 (48 B)
        assert_eq!(
            estimate_tricore_frame_bytes(&[0x20, 0x30, 0x00, 0x90]),
            Some(48)
        );

        // lea a10, [a10]-64 (BO: off10 = 0x3C0 -> hi4=0xF, lo6=0x00, op2=0x28)
        let lea_bo: u32 = 0x49 | (10 << 8) | (10 << 12) | (0x28 << 22) | (0xF << 28);
        assert_eq!(
            estimate_tricore_frame_bytes(&lea_bo.to_le_bytes()),
            Some(64)
        );

        // lea a10, [a10]-512 (BOL: off16 = 0xFE00 -> lo6=0x00, mid4=0x8, hi6=0x3F)
        let off16 = (-512i16) as u16 as u32;
        let lea_bol: u32 = 0xD9
            | (10 << 8)
            | (10 << 12)
            | ((off16 & 0x3F) << 16)
            | (((off16 >> 10) & 0x3F) << 22)
            | (((off16 >> 6) & 0xF) << 28);
        assert_eq!(
            estimate_tricore_frame_bytes(&lea_bol.to_le_bytes()),
            Some(512)
        );

        // Stops at ret (0x9000) before a later sub.a a10, 80.
        assert_eq!(
            estimate_tricore_frame_bytes(&[0x00, 0x90, 0x20, 0x50]),
            None
        );
    }

    #[test]
    fn test_rh850_disasm_frame_estimation() {
        // prepare {r30, r31}, 3 -> list12=0x003 (2 regs=8 B), imm5=3 (12 B) => 20 B
        let list12 = 0x003u32;
        let imm5 = 3u32;
        let prep = (list12 & 1)
            | (imm5 << 1)
            | (0b0000011110 << 6)
            | (0b00001 << 16)
            | ((list12 >> 1) << 21);
        let hw0 = (prep & 0xFFFF) as u16;
        let hw1 = (prep >> 16) as u16;
        let mut code = Vec::new();
        code.extend_from_slice(&hw0.to_le_bytes());
        code.extend_from_slice(&hw1.to_le_bytes());
        // Followed by addi -64, r3, r3
        let addi_hw0: u16 = (3 << 11) | (0b110000 << 5) | 3;
        let addi_hw1: u16 = (-64i16) as u16;
        code.extend_from_slice(&addi_hw0.to_le_bytes());
        code.extend_from_slice(&addi_hw1.to_le_bytes());
        assert_eq!(estimate_rh850_frame_bytes(&code), Some(84));

        // 16-bit add -12, r3
        let add16: u16 = (3 << 11) | (0b010010 << 5) | ((-12i32 & 0x1F) as u16);
        assert_eq!(estimate_rh850_frame_bytes(&add16.to_le_bytes()), Some(12));

        // Stops at jmp [lp] before addi -32, r3, r3.
        let mut stopped = Vec::new();
        stopped.extend_from_slice(&0x007Fu16.to_le_bytes());
        stopped.extend_from_slice(&addi_hw0.to_le_bytes());
        stopped.extend_from_slice(&((-32i16) as u16).to_le_bytes());
        assert_eq!(estimate_rh850_frame_bytes(&stopped), None);
    }

    #[test]
    fn test_config_json_and_isr_preemption_nesting() {
        let cfg = parse_config_json(
            r#"{
                "entries": ["rust_main"],
                "isrs": [
                    {"symbol": "isr_lo_a", "priority": 2},
                    {"symbol": "isr_lo_b", "priority": 2},
                    {"symbol": "isr_hi", "priority": 10}
                ],
                "indirect_calls": {"dispatch": ["cb_a"]},
                "stack_overrides": {"isr_hi": 96},
                "max_stack": 512,
                "max_csa": 8,
                "strict": true
            }"#,
        )
        .unwrap();
        assert_eq!(cfg.entries, vec!["rust_main"]);
        assert_eq!(cfg.isrs.len(), 3);
        assert_eq!(cfg.stack_overrides.get("isr_hi"), Some(&96));
        assert_eq!(cfg.max_stack, Some(512));
        assert_eq!(cfg.max_csa, Some(8));
        assert!(cfg.strict);

        // Verify distinct priorities sum and equal priorities take max via synthetic ELF32.
        let elf = build_synthetic_tricore_elf();
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert_eq!(
            report.functions["isr_hi"].stack_size_source,
            StackSizeSource::Override
        );
        assert_eq!(report.functions["isr_hi"].frame_bytes, 96);
        assert_eq!(
            report.functions["isr_lo_a"].stack_size_source,
            StackSizeSource::Disasm
        );
        assert_eq!(
            report.functions["isr_lo_b"].stack_size_source,
            StackSizeSource::Disasm
        );
        assert_eq!(report.isr_preemption_levels.len(), 2);
        // prio 2: max(isr_lo_a=32, isr_lo_b=64) = 64 B, 1 CSA
        // prio 10: isr_hi=96 B (override), 1 CSA
        // entry rust_main=16 B, 0 CSA
        assert_eq!(report.system_worst_stack_bytes, 16 + 64 + 96);
        assert_eq!(report.system_worst_csa_frames, 1 + 1);
    }

    #[test]
    fn test_out_of_bounds_symbol_shndx_returns_err() {
        for e_type in [2u16 /* ET_EXEC */, ET_REL] {
            let mut elf = build_synthetic_tricore_elf();
            elf[16..18].copy_from_slice(&e_type.to_le_bytes());

            // Locate .symtab via section header #2 (offset 52 + ...).
            let shoff = u32::from_le_bytes(elf[32..36].try_into().unwrap()) as usize;
            let sym_sh = shoff + 2 * 40;
            let sym_off =
                u32::from_le_bytes(elf[sym_sh + 16..sym_sh + 20].try_into().unwrap()) as usize;
            // Entry 1 ("rust_main") is at sym_off + 16; st_shndx is at +14..+16.
            elf[sym_off + 16 + 14..sym_off + 16 + 16].copy_from_slice(&0x1234u16.to_le_bytes());

            let err = analyze_elf_with_config(&elf, &AnalyzerConfig::default())
                .expect_err("out-of-bounds st_shndx must return Err instead of panicking");
            assert!(
                err.contains("rust_main") && err.contains("out-of-bounds section index 4660"),
                "unexpected error message: {err}"
            );
        }
    }

    #[test]
    fn test_special_symbol_shndx_preserved() {
        let mut elf = build_synthetic_tricore_elf();
        let shoff = u32::from_le_bytes(elf[32..36].try_into().unwrap()) as usize;
        let sym_sh = shoff + 2 * 40;
        let sym_off =
            u32::from_le_bytes(elf[sym_sh + 16..sym_sh + 20].try_into().unwrap()) as usize;
        // Entry 1 ("rust_main") -> SHN_UNDEF (0), Entry 2 ("isr_lo_a") -> SHN_ABS (0xFFF1).
        elf[sym_off + 16 + 14..sym_off + 16 + 16].copy_from_slice(&0u16.to_le_bytes());
        elf[sym_off + 32 + 14..sym_off + 32 + 16].copy_from_slice(&0xFFF1u16.to_le_bytes());

        let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
        assert!(!report.functions.contains_key("rust_main"));
        assert!(!report.functions.contains_key("isr_lo_a"));
        assert!(report.functions.contains_key("isr_lo_b"));
    }

    fn parse_raw_json_val(input: &str) -> Result<JsonVal, String> {
        let mut p = JsonParser {
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
        };
        let v = p.parse_val()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return Err(format!("trailing bytes at offset {}", p.pos));
        }
        Ok(v)
    }

    fn nested_arrays(depth: usize) -> String {
        format!("{}{}", "[".repeat(depth), "]".repeat(depth))
    }

    fn nested_objects(depth: usize) -> String {
        let mut s = String::new();
        for _ in 0..depth {
            s.push_str("{\"a\":");
        }
        s.push('1');
        for _ in 0..depth {
            s.push('}');
        }
        s
    }

    fn nested_mixed(depth: usize) -> String {
        let mut s = String::new();
        let mut closers = Vec::with_capacity(depth);
        for i in 0..depth {
            if i % 2 == 0 {
                s.push('[');
                closers.push(']');
            } else {
                s.push_str("{\"a\":");
                closers.push('}');
            }
        }
        s.push('1');
        for c in closers.into_iter().rev() {
            s.push(c);
        }
        s
    }

    #[test]
    fn test_json_depth_limit_arrays_objects_and_mixed() {
        // Boundary depth is allowed for arrays, objects, and mixed nesting.
        assert!(parse_raw_json_val(&nested_arrays(MAX_JSON_DEPTH)).is_ok());
        assert!(parse_raw_json_val(&nested_objects(MAX_JSON_DEPTH)).is_ok());
        assert!(parse_raw_json_val(&nested_mixed(MAX_JSON_DEPTH)).is_ok());

        // Exceeding boundary depth by 1 fails with byte offset and limit.
        let arr_err = parse_raw_json_val(&nested_arrays(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            arr_err.contains(&MAX_JSON_DEPTH.to_string()) && arr_err.contains("byte 128"),
            "unexpected error: {arr_err}"
        );

        let obj_err = parse_raw_json_val(&nested_objects(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            obj_err.contains(&MAX_JSON_DEPTH.to_string()) && obj_err.contains("byte"),
            "unexpected error: {obj_err}"
        );

        let mixed_err = parse_raw_json_val(&nested_mixed(MAX_JSON_DEPTH + 1)).unwrap_err();
        assert!(
            mixed_err.contains(&MAX_JSON_DEPTH.to_string()) && mixed_err.contains("byte"),
            "unexpected error: {mixed_err}"
        );

        // Many sibling containers at shallow depth succeed (depth decrements on exit).
        let siblings = vec!["{}"; MAX_JSON_DEPTH + 64].join(",");
        assert!(parse_raw_json_val(&format!("[{siblings}]")).is_ok());
    }

    #[test]
    fn test_parse_config_json_rejects_50000_deep_json_without_stack_overflow() {
        let deep_arr = nested_arrays(50_000);
        let err = parse_config_json(&deep_arr).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte 128"),
            "unexpected error: {err}"
        );

        let deep_obj = nested_objects(50_000);
        let err = parse_config_json(&deep_obj).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte"),
            "unexpected error: {err}"
        );
    }

    fn build_synthetic_tricore_elf() -> Vec<u8> {
        let mut shstr = Vec::from(&b"\0.text\0.symtab\0.strtab\0.shstrtab\0"[..]);
        let sh_text_name = 1u32;
        let sh_sym_name = 7u32;
        let sh_str_name = 15u32;
        let sh_shstr_name = 23u32;

        // 7 functions, each a single 2-byte `ret` (0x00, 0x90).
        let names = [
            "rust_main",
            "isr_lo_a",
            "isr_lo_b",
            "isr_hi",
            "ext_asm",
            "dispatch",
            "cb_a",
        ];
        let text: Vec<u8> = [0x00u8, 0x90].repeat(names.len());
        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; 16]; // STN_UNDEF
        for (idx, name) in names.iter().enumerate() {
            let name_off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut s = [0u8; 16];
            s[0..4].copy_from_slice(&name_off.to_le_bytes());
            s[4..8].copy_from_slice(&(0x1000u32 + (idx as u32) * 2).to_le_bytes());
            s[8..12].copy_from_slice(&2u32.to_le_bytes());
            s[12] = (1 << 4) | STT_FUNC;
            s[14..16].copy_from_slice(&1u16.to_le_bytes());
            symtab.extend_from_slice(&s);
        }
        // Give rust_main=sub.a 16, isr_lo_a=sub.a 32, isr_lo_b=sub.a 64, isr_hi=ret (override 96)
        let mut text_patched = text;
        text_patched[0..2].copy_from_slice(&[0x20, 16]);
        text_patched[2..4].copy_from_slice(&[0x20, 32]);
        text_patched[4..6].copy_from_slice(&[0x20, 64]);

        let mut buf = vec![0u8; 52];
        let text_off = buf.len() as u32;
        buf.extend_from_slice(&text_patched);
        let sym_off = buf.len() as u32;
        buf.extend_from_slice(&symtab);
        let str_off = buf.len() as u32;
        buf.extend_from_slice(&strtab);
        let shstr_off = buf.len() as u32;
        buf.extend_from_slice(&shstr);
        let shoff = buf.len() as u32;

        let push_sh = |b: &mut Vec<u8>,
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
        };
        push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        push_sh(
            &mut buf,
            sh_text_name,
            SHT_PROGBITS,
            SHF_EXECINSTR | 2,
            0x1000,
            text_off,
            text_patched.len() as u32,
            0,
            0,
            0,
        );
        push_sh(
            &mut buf,
            sh_sym_name,
            SHT_SYMTAB,
            0,
            0,
            sym_off,
            symtab.len() as u32,
            3,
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

        // ELF32 header
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 1; // ELFCLASS32
        buf[5] = 1; // ELFDATA2LSB
        buf[6] = 1; // EV_CURRENT
        buf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&shoff.to_le_bytes());
        buf[40..42].copy_from_slice(&52u16.to_le_bytes());
        buf[46..48].copy_from_slice(&40u16.to_le_bytes());
        buf[48..50].copy_from_slice(&5u16.to_le_bytes());
        buf[50..52].copy_from_slice(&4u16.to_le_bytes());
        let _ = &mut shstr;
        buf
    }

    #[test]
    fn test_dot_escape_and_render_dot_special_symbols() {
        assert_eq!(dot_escape("normal_sym"), "normal_sym");
        assert_eq!(
            dot_escape("a\"b\\c\nd\re\tf\x01g\x7f"),
            "a\\\"b\\\\c\\nd\\re\\tf\\x01g\\x7f"
        );

        let inj = "f\" [comment=\"INJECTED_DOT_MARKER\"]; //";
        let ctrl = "ctrl\nline\r\t\x01\\end";
        let indirect_callee = "ind\"callee\\\n\x01";

        let mut functions = BTreeMap::new();
        functions.insert(
            inj.to_string(),
            FuncInfo {
                name: inj.to_string(),
                addr: 0x1000,
                size: 4,
                frame_bytes: 32,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: true,
                direct_calls: BTreeSet::from([ctrl.to_string()]),
                indirect_calls: 1,
                bound_indirect_callees: BTreeSet::from([indirect_callee.to_string()]),
            },
        );
        functions.insert(
            ctrl.to_string(),
            FuncInfo {
                name: ctrl.to_string(),
                addr: 0x1004,
                size: 4,
                frame_bytes: 16,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            },
        );

        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: EM_TRICORE,
            functions,
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            entries: Vec::new(),
            isrs: Vec::new(),
            isr_preemption_levels: Vec::new(),
            system_worst_stack_bytes: 0,
            system_worst_csa_frames: 0,
        };

        let dot = render_dot(&report);
        // Must not contain unescaped DOT attribute injection payload.
        assert!(!dot.contains("\"f\" [comment=\"INJECTED_DOT_MARKER\"]; //"));
        // Escaped node ID and label (preserving intentional \n before byte count).
        let esc_inj = "f\\\" [comment=\\\"INJECTED_DOT_MARKER\\\"]; //";
        let esc_ctrl = "ctrl\\nline\\r\\t\\x01\\\\end";
        let esc_ind = "ind\\\"callee\\\\\\n\\x01";
        assert!(dot.contains(&format!(
            "  \"{esc_inj}\" [label=\"{esc_inj}\\n32 B (svlcx)\"];\n"
        )));
        assert!(dot.contains(&format!("  \"{esc_inj}\" -> \"{esc_ctrl}\";\n")));
        assert!(dot.contains(&format!(
            "  \"{esc_inj}\" -> \"{esc_ind}\" [style=dashed];\n"
        )));
        assert!(dot.contains(&format!(
            "  \"{esc_ctrl}\" [label=\"{esc_ctrl}\\n16 B\"];\n"
        )));
        // No raw control characters (other than structural '\n' line terminators).
        assert!(dot.bytes().all(|b| b == b'\n' || !(b < 0x20 || b == 0x7f)));
    }

    fn encode_uleb128(mut val: u64) -> Vec<u8> {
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

    fn build_tricore_elf_with_stack_sizes(
        stack_sizes_payload: Option<&[u8]>,
        custom_stack_sizes_sh: Option<(u32, u32)>,
    ) -> Vec<u8> {
        let shstr = b"\0.text\0.symtab\0.strtab\0.shstrtab\0.stack_sizes\0";
        let sh_text_name = 1u32;
        let sh_sym_name = 7u32;
        let sh_str_name = 15u32;
        let sh_shstr_name = 23u32;
        let sh_stack_sizes_name = 33u32;

        // main at 0x1000 (size 6): call +6 (0x1006 -> callee) + ret
        // CALL32 disp24 = (0x1006 - 0x1000) / 2 = 3 -> [0x6D, 0x00, 0x03, 0x00]
        // callee at 0x1006 (size 2): ret [0x00, 0x90]
        let text: Vec<u8> = vec![0x6D, 0x00, 0x03, 0x00, 0x00, 0x90, 0x00, 0x90];

        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; 16]; // STN_UNDEF
        for (name, addr, size) in [("main", 0x1000u32, 6u32), ("callee", 0x1006u32, 2u32)] {
            let name_off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut s = [0u8; 16];
            s[0..4].copy_from_slice(&name_off.to_le_bytes());
            s[4..8].copy_from_slice(&addr.to_le_bytes());
            s[8..12].copy_from_slice(&size.to_le_bytes());
            s[12] = (1 << 4) | STT_FUNC;
            s[14..16].copy_from_slice(&1u16.to_le_bytes());
            symtab.extend_from_slice(&s);
        }

        let mut buf = vec![0u8; 52];
        let text_off = buf.len() as u32;
        buf.extend_from_slice(&text);
        let sym_off = buf.len() as u32;
        buf.extend_from_slice(&symtab);
        let str_off = buf.len() as u32;
        buf.extend_from_slice(&strtab);
        let shstr_off = buf.len() as u32;
        buf.extend_from_slice(shstr);
        let (ss_off, ss_sz) = if let Some((o, s)) = custom_stack_sizes_sh {
            (o, s)
        } else if let Some(payload) = stack_sizes_payload {
            let o = buf.len() as u32;
            buf.extend_from_slice(payload);
            (o, payload.len() as u32)
        } else {
            (0, 0)
        };
        let shoff = buf.len() as u32;

        let push_sh = |b: &mut Vec<u8>,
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
        };
        push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        push_sh(
            &mut buf,
            sh_text_name,
            SHT_PROGBITS,
            SHF_EXECINSTR | 2,
            0x1000,
            text_off,
            text.len() as u32,
            0,
            0,
            0,
        );
        push_sh(
            &mut buf,
            sh_sym_name,
            SHT_SYMTAB,
            0,
            0,
            sym_off,
            symtab.len() as u32,
            3,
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
        push_sh(
            &mut buf,
            sh_stack_sizes_name,
            SHT_PROGBITS,
            0,
            0,
            ss_off,
            ss_sz,
            0,
            0,
            0,
        );

        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 1; // ELFCLASS32
        buf[5] = 1; // ELFDATA2LSB
        buf[6] = 1; // EV_CURRENT
        buf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&shoff.to_le_bytes());
        buf[40..42].copy_from_slice(&52u16.to_le_bytes());
        buf[46..48].copy_from_slice(&40u16.to_le_bytes());
        buf[48..50].copy_from_slice(&6u16.to_le_bytes());
        buf[50..52].copy_from_slice(&4u16.to_le_bytes());
        buf
    }

    #[test]
    fn test_call_chain_stack_overflow_returns_err() {
        let mut ss = Vec::new();
        ss.extend_from_slice(&0x1000u32.to_le_bytes());
        ss.extend_from_slice(&encode_uleb128(u64::MAX - 15));
        ss.extend_from_slice(&0x1006u32.to_le_bytes());
        ss.extend_from_slice(&encode_uleb128(32));

        let elf = build_tricore_elf_with_stack_sizes(Some(&ss), None);
        let cfg = AnalyzerConfig {
            entries: vec!["main".to_string()],
            ..AnalyzerConfig::default()
        };
        let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
        assert!(
            err.contains("stack usage overflow"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_json_escape_and_render_json_control_chars() {
        assert_eq!(json_escape("normal_sym"), "normal_sym");
        assert_eq!(
            json_escape("a\"b\\c\x08\x0c\n\r\t\x00\x01\x1f"),
            "a\\\"b\\\\c\\b\\f\\n\\r\\t\\u0000\\u0001\\u001f"
        );

        let sym = "sym\"\\\x08\x0c\n\r\t\x01";
        let mut functions = BTreeMap::new();
        functions.insert(
            sym.to_string(),
            FuncInfo {
                name: sym.to_string(),
                addr: 0x1000,
                size: 4,
                frame_bytes: 24,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                bound_indirect_callees: BTreeSet::new(),
            },
        );

        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: EM_TRICORE,
            functions,
            recursive_sccs: vec![vec![sym.to_string()]],
            unresolved_indirect_callers: vec![sym.to_string()],
            entries: vec![EntryReport {
                entry: sym.to_string(),
                worst_stack_bytes: 24,
                worst_csa_frames: 0,
                critical_chain: vec![sym.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
            }],
            isrs: vec![IsrReport {
                symbol: sym.to_string(),
                priority: 1,
                worst_stack_bytes: 24,
                worst_csa_frames: 1,
                critical_chain: vec![sym.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
            }],
            isr_preemption_levels: vec![IsrLevelReport {
                priority: 1,
                max_stack_bytes: 24,
                max_csa_frames: 1,
                worst_isr: sym.to_string(),
            }],
            system_worst_stack_bytes: 48,
            system_worst_csa_frames: 1,
        };

        let json = render_json(&report);
        let expected_escaped = "sym\\\"\\\\\\b\\f\\n\\r\\t\\u0001";
        assert!(json.contains(&format!("\"{expected_escaped}\"")));
        // Every non-structural byte must not be an unescaped ASCII control character.
        assert!(json.bytes().all(|b| b == b'\n' || b >= 0x20));
    }

    #[test]
    fn test_isr_preemption_and_system_stack_overflow_returns_err() {
        let elf = build_synthetic_tricore_elf();

        // Two distinct ISR priority levels whose frames sum past u64::MAX.
        let mut cfg = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            isrs: vec![
                IsrSpec {
                    symbol: "isr_lo_a".to_string(),
                    priority: 2,
                },
                IsrSpec {
                    symbol: "isr_hi".to_string(),
                    priority: 10,
                },
            ],
            ..AnalyzerConfig::default()
        };
        cfg.stack_overrides
            .insert("isr_lo_a".to_string(), u64::MAX - 10);
        cfg.stack_overrides.insert("isr_hi".to_string(), 32);
        let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
        assert!(
            err.contains("stack usage overflow"),
            "unexpected error: {err}"
        );

        // Single ISR at u64::MAX combined with entry stack (16 B) overflows system total.
        let mut cfg_sys = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            isrs: vec![IsrSpec {
                symbol: "isr_hi".to_string(),
                priority: 10,
            }],
            ..AnalyzerConfig::default()
        };
        cfg_sys
            .stack_overrides
            .insert("isr_hi".to_string(), u64::MAX);
        let err_sys = analyze_elf_with_config(&elf, &cfg_sys).unwrap_err();
        assert!(
            err_sys.contains("stack usage overflow"),
            "unexpected error: {err_sys}"
        );
    }

    #[test]
    fn test_validate_missing_symbols_all_sources_and_suggestions() {
        let elf = build_synthetic_tricore_elf();
        let mut cfg = AnalyzerConfig::default();
        cfg.entries.push("rust_mian".to_string());
        cfg.isrs.push(IsrSpec {
            symbol: "isr_lo".to_string(),
            priority: 4,
        });
        cfg.indirect_calls
            .entry("disptch".to_string())
            .or_default()
            .insert("cb_b".to_string());
        cfg.stack_overrides.insert("ext_asmm".to_string(), 128);
        cfg.stack_overrides
            .insert("zzz_completely_unknown".to_string(), 64);

        let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
        assert!(err.contains("'rust_mian' (in entries)"), "err={err}");
        assert!(err.contains("rust_main"), "err={err}");
        assert!(err.contains("'isr_lo' (in isrs (priority 4))"), "err={err}");
        assert!(err.contains("isr_lo_a"), "err={err}");
        assert!(
            err.contains("'disptch' (in indirect_calls caller)"),
            "err={err}"
        );
        assert!(err.contains("dispatch"), "err={err}");
        assert!(
            err.contains("'cb_b' (in indirect_calls callee for 'disptch')"),
            "err={err}"
        );
        assert!(err.contains("cb_a"), "err={err}");
        assert!(err.contains("'ext_asmm' (in stack_overrides)"), "err={err}");
        assert!(err.contains("ext_asm"), "err={err}");
        assert!(
            err.contains("'zzz_completely_unknown' (in stack_overrides)"),
            "err={err}"
        );
    }

    #[test]
    fn test_stack_sizes_section_header_offset_overflow_returns_err() {
        let elf = build_tricore_elf_with_stack_sizes(None, Some((0xFFFF_FFF0, 0x20)));
        let cfg = AnalyzerConfig {
            entries: vec!["main".to_string()],
            ..AnalyzerConfig::default()
        };
        let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
        assert_eq!(err, "truncated .stack_sizes");
    }

    #[test]
    fn test_parse_indirect_bounds_valid_and_malformed() {
        let ok = parse_indirect_bounds(
            "\n# header comment\n  dispatch : cb_a, cb_b # trailing comment\n\nfoo: bar\n",
        )
        .unwrap();
        assert_eq!(
            ok.get("dispatch"),
            Some(&BTreeSet::from(["cb_a".to_string(), "cb_b".to_string()]))
        );
        assert_eq!(ok.get("foo"), Some(&BTreeSet::from(["bar".to_string()])));

        let err_missing_colon = parse_indirect_bounds("# ok\n\ndispatch cb_a\n").unwrap_err();
        assert!(
            err_missing_colon.contains("line 3"),
            "err={err_missing_colon}"
        );
        assert!(
            err_missing_colon.contains("missing ':'"),
            "err={err_missing_colon}"
        );

        let err_empty_caller = parse_indirect_bounds("a: b\n   : cb_a\n").unwrap_err();
        assert!(
            err_empty_caller.contains("line 2"),
            "err={err_empty_caller}"
        );
        assert!(
            err_empty_caller.contains("empty caller"),
            "err={err_empty_caller}"
        );

        let err_empty_callees = parse_indirect_bounds("dispatch: , , # comment\n").unwrap_err();
        assert!(
            err_empty_callees.contains("line 1"),
            "err={err_empty_callees}"
        );
        assert!(
            err_empty_callees.contains("no callees"),
            "err={err_empty_callees}"
        );
    }
}
