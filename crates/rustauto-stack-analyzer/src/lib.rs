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
    Dynamic,
    Unknown,
}

impl StackSizeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Section => "section",
            Self::Disasm => "disasm",
            Self::Override => "override",
            Self::Dynamic => "dynamic",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallEdgeKind {
    /// Standard call (`CALL32`, `CALLA32`, `CALLI` on TriCore; `jarl` on RH850).
    /// Charges 1 upper-context CSA frame on TriCore.
    Call,
    /// TriCore fast call (`FCALL32`). Charges 1 lower-context CSA frame.
    FastCall,
    /// Cross-function tail jump (`J32`, `J16`, `JI` on TriCore; `jr`, `jmp` on RH850).
    /// Charges 0 CSA frames.
    TailJump,
}

impl CallEdgeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Call => "call",
            Self::FastCall => "fcall",
            Self::TailJump => "tail_jump",
        }
    }

    pub fn tricore_csa_cost(self) -> (u64, u64) {
        match self {
            Self::Call => (1, 0),
            Self::FastCall => (0, 1),
            Self::TailJump => (0, 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallEdge {
    pub target: String,
    pub kind: CallEdgeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndirectCallSite {
    pub offset: u32,
    pub kind: CallEdgeKind,
    pub bound_callees: BTreeSet<String>,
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
    pub direct_calls: BTreeSet<CallEdge>,
    pub indirect_calls: usize,
    pub indirect_call_sites: Vec<IndirectCallSite>,
    pub bound_indirect_callees: BTreeSet<String>,
}

impl FuncInfo {
    pub fn has_unresolved_indirect(&self) -> bool {
        if !self.indirect_call_sites.is_empty() {
            self.indirect_call_sites
                .iter()
                .any(|s| s.bound_callees.is_empty())
        } else {
            self.indirect_calls > 0 && self.bound_indirect_callees.is_empty()
        }
    }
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
    pub worst_upper_csa_frames: u64,
    pub worst_lower_csa_frames: u64,
    pub critical_chain: Vec<String>,
    pub has_cycle: bool,
    pub unresolved_indirect: bool,
    pub has_unknown_frame: bool,
    pub has_dynamic_stack: bool,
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
    pub worst_upper_csa_frames: u64,
    pub worst_lower_csa_frames: u64,
    pub critical_chain: Vec<String>,
    pub has_cycle: bool,
    pub unresolved_indirect: bool,
    pub has_unknown_frame: bool,
    pub has_dynamic_stack: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalysisReport {
    pub arch: String,
    pub e_machine: u16,
    pub functions: BTreeMap<String, FuncInfo>,
    pub recursive_sccs: Vec<Vec<String>>,
    pub unresolved_indirect_callers: Vec<String>,
    pub unknown_frame_functions: Vec<String>,
    pub dynamic_stack_functions: Vec<String>,
    pub entries: Vec<EntryReport>,
    pub isrs: Vec<IsrReport>,
    pub isr_preemption_levels: Vec<IsrLevelReport>,
    pub system_worst_stack_bytes: u64,
    pub system_worst_csa_frames: u64,
    pub elf_stack_budget_bytes: Option<u64>,
    pub elf_csa_budget_frames: Option<u64>,
    pub effective_max_stack_bytes: Option<u64>,
    pub effective_max_csa_frames: Option<u64>,
}

impl AnalysisReport {
    pub fn strict_passed(&self) -> bool {
        self.recursive_sccs.is_empty()
            && self.unresolved_indirect_callers.is_empty()
            && self.unknown_frame_functions.is_empty()
            && self.dynamic_stack_functions.is_empty()
    }

    pub fn entry_budget_passed(&self, entry: &EntryReport) -> bool {
        let stack_ok = self
            .effective_max_stack_bytes
            .is_none_or(|limit| entry.worst_stack_bytes <= limit);
        let csa_ok = self
            .effective_max_csa_frames
            .is_none_or(|limit| entry.worst_csa_frames <= limit);
        stack_ok && csa_ok
    }

    pub fn budget_passed(&self) -> bool {
        let entries_ok = self.entries.iter().all(|e| self.entry_budget_passed(e));
        let sys_stack_ok = self
            .effective_max_stack_bytes
            .is_none_or(|limit| self.system_worst_stack_bytes <= limit);
        let sys_csa_ok = self
            .effective_max_csa_frames
            .is_none_or(|limit| self.system_worst_csa_frames <= limit);
        entries_ok && sys_stack_ok && sys_csa_ok
    }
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
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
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
            missing.push((isr.symbol.clone(), format!("isrs (priority {})", isr.priority)));
        }
    }
    for (caller_key, callees) in &cfg.indirect_calls {
        let (caller_name, _site_offset) = parse_indirect_key(caller_key);
        if !funcs.contains_key(caller_name) {
            missing.push((caller_name.to_string(), "indirect_calls caller".to_string()));
        }
        for callee in callees {
            if !funcs.contains_key(callee) {
                missing.push((
                    callee.clone(),
                    format!("indirect_calls callee for '{caller_key}'"),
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

/// Decode direct calls, fast calls, cross-function tail jumps, indirect call
/// sites, and `svlcx` inside a single TriCore function's machine bytes.
pub fn decode_tricore_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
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
                    // ji aN (16-bit indirect jump, potentially tail call; 0 CSA)
                    let reg = (hw >> 8) & 0xF;
                    if reg != 11 {
                        // A11 is return address (`ret` is 0x9000, not 0xDC)
                        indirect_sites_out.push(IndirectCallSite {
                            offset: off as u32,
                            kind: CallEdgeKind::TailJump,
                            bound_callees: BTreeSet::new(),
                        });
                    }
                }
                0x3C => {
                    // j disp8 (16-bit unconditional jump; cross-func = tail call, 0 CSA)
                    let disp = sext(((hw >> 8) as u32) & 0xFF, 8) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if (target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind: CallEdgeKind::TailJump,
                        });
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
                    // CALL32 (0x6D -> Call), FCALL32 (0x61 -> FastCall), J32 (0x1D -> TailJump)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let disp = sext(d24, 24) << 1;
                    let target = (pc as i64 + disp) as u32;
                    let kind = match b0 {
                        0x6D => CallEdgeKind::Call,
                        0x61 => CallEdgeKind::FastCall,
                        _ => CallEdgeKind::TailJump,
                    };
                    if (b0 != 0x1D || target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind,
                        });
                    }
                }
                0xED => {
                    // CALLA32 — 24-bit absolute segmented target (upper CSA)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    if let Some(name) = addr_to_func.get(&target) {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind: CallEdgeKind::Call,
                        });
                    }
                }
                0x2D => {
                    // CALLI (op2 = 0x00 or 0x01) — indirect call (upper CSA)
                    let op2 = (insn >> 20) & 0xFF;
                    if op2 == 0x00 || op2 == 0x01 {
                        indirect_sites_out.push(IndirectCallSite {
                            offset: off as u32,
                            kind: CallEdgeKind::Call,
                            bound_callees: BTreeSet::new(),
                        });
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

/// Decode direct calls, cross-function tail jumps, and indirect call sites
/// inside a single RH850 function's machine bytes.
pub fn decode_rh850_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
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
                indirect_sites_out.push(IndirectCallSite {
                    offset: off as u32,
                    kind: CallEdgeKind::TailJump,
                    bound_callees: BTreeSet::new(),
                });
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
                direct_out.insert(CallEdge {
                    target: name.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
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
                direct_out.insert(CallEdge {
                    target: name.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
            }
            off += 6;
            continue;
        }

        // 32-bit jarl [reg1], reg2: hw0 = 0x07E0 | reg1, hw1 = (reg2 << 11) | 0x0160
        if (hw0 & 0xFFE0) == 0x07E0 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            if (hw1 & 0x07FF) == 0x0160 {
                indirect_sites_out.push(IndirectCallSite {
                    offset: off as u32,
                    kind: CallEdgeKind::Call,
                    bound_callees: BTreeSet::new(),
                });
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

/// Scan a TriCore function body for register-based stack-pointer (`a10`) writes
/// or dynamic frame-pointer (`a14 <- a10`) setups indicating dynamic stack
/// allocation (`alloca` / VLAs).
pub fn detect_tricore_dynamic_stack(code: &[u8]) -> bool {
    let mut off = 0usize;
    while off < code.len() {
        let b0 = code[off];
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            let rd = (hw >> 8) & 0xF;
            let rs = (hw >> 12) & 0xF;
            match b0 {
                // MOV_AA16: mov.aa rd, rs
                0x40 if (rd == 10 && rs != 10) || (rd == 14 && rs == 10) => return true,
                // MOV_A16_rd: mov.a rd, dN; ADD_A16_rr: add.a rd, rs2
                0x60 | 0x30 if rd == 10 => return true,
                _ => {}
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let insn = u32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
            if b0 == 0x01 {
                let rd = (insn >> 28) & 0xF;
                let rs2 = (insn >> 12) & 0xF;
                let op2 = (insn >> 20) & 0xFF;
                match op2 {
                    // MOV_AA32: mov.aa rd, rs2
                    0x00 if (rd == 10 && rs2 != 10) || (rd == 14 && rs2 == 10) => return true,
                    // ADD_A32_rr (0x01), SUB_A32_rr (0x02), ADDSC_A32 (0x60), MOV_A32_rd (0x63)
                    0x01 | 0x02 | 0x60 | 0x63 if rd == 10 => return true,
                    _ => {}
                }
            }
            off += 4;
        }
    }
    false
}

/// Scan an RH850 function body for register-based stack-pointer (`r3`) writes
/// or dynamic frame-pointer (`r29 <- r3`) setups indicating dynamic stack
/// allocation (`alloca` / VLAs).
pub fn detect_rh850_dynamic_stack(code: &[u8]) -> bool {
    let mut off = 0usize;
    while off + 2 <= code.len() {
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        // 48-bit jarl/jr disp32 or mov imm32
        let is_48 = (hw0 & 0x07FF) == 0x0620
            || (hw0 & 0x07FF) == 0x02E0
            || (hw0 & 0x07C0) == 0x0600 && (hw0 & 0x1F) != 0;
        if is_48 && off + 6 <= code.len() {
            off += 6;
            continue;
        }
        // 32-bit PREPARE32 / DISPOSE32 / jarl / jr disp22
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            if ((insn >> 6) & 0x3FF) == 0b0000011110 && ((insn >> 16) & 0x1F) == 0b00001 {
                off += 4;
                continue;
            }
            if ((insn >> 6) & 0x3FF) == 0b0000011001 {
                off += 4;
                continue;
            }
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160)
                || (hw0 & 0x07C0) == 0x0780
            {
                off += 4;
                continue;
            }
            let op6 = (hw0 >> 5) & 0x3F;
            // ADDI32_ri (0b110000) / MOVEA32_ri (0b110001)
            if op6 == 0b110000 || op6 == 0b110001 {
                let reg1 = hw0 & 0x1F;
                let reg2 = (hw0 >> 11) & 0x1F;
                if (reg2 == 3 && reg1 != 3) || (reg2 == 29 && reg1 == 3) {
                    return true;
                }
                off += 4;
                continue;
            }
            let hi_bits = (hw0 & 0x07E0) >> 5;
            if hi_bits >= 0x30 || (hw0 & 0x0780) == 0x0780 {
                off += 4;
                continue;
            }
        }

        // 16-bit register-register instructions
        let op6 = (hw0 >> 5) & 0x3F;
        let reg1 = hw0 & 0x1F;
        let reg2 = (hw0 >> 11) & 0x1F;
        match op6 {
            // MOV16_rr: mov reg1, reg2
            0b000000 if (reg2 == 3 && reg1 != 3) || (reg2 == 29 && reg1 == 3) => return true,
            // SUBR16_rr (0b001100), SUB16_rr (0b001101), ADD16_rr (0b001110)
            0b001100..=0b001110 if reg2 == 3 => return true,
            _ => {}
        }
        off += 2;
    }
    false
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
                    .map(|e| &e.target)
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
                        fi.direct_calls.iter().any(|e| e.target == scc[0])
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

#[derive(Debug, Clone)]
struct WorstResult {
    stack_bytes: u64,
    upper_csa: u64,
    lower_csa: u64,
    chain: Vec<String>,
    has_cycle: bool,
    unresolved_indirect: bool,
    has_unknown_frame: bool,
    has_dynamic_stack: bool,
}

impl WorstResult {
    fn total_csa(&self) -> u64 {
        self.upper_csa + self.lower_csa
    }
}

fn collect_reachable(roots: &[String], funcs: &BTreeMap<String, FuncInfo>) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut stack: Vec<String> = roots.to_vec();
    while let Some(cur) = stack.pop() {
        if !visited.insert(cur.clone()) {
            continue;
        }
        if let Some(fi) = funcs.get(&cur) {
            for edge in &fi.direct_calls {
                if !visited.contains(&edge.target) {
                    stack.push(edge.target.clone());
                }
            }
            for callee in &fi.bound_indirect_callees {
                if !visited.contains(callee) {
                    stack.push(callee.clone());
                }
            }
        }
    }
    visited
}

fn compute_worst(
    name: &str,
    funcs: &BTreeMap<String, FuncInfo>,
    is_tricore: bool,
    visiting: &mut HashSet<String>,
    memo: &mut HashMap<String, WorstResult>,
) -> Result<WorstResult, String> {
    if let Some(cached) = memo.get(name) {
        return Ok(cached.clone());
    }
    let Some(info) = funcs.get(name) else {
        return Ok(WorstResult {
            stack_bytes: 0,
            upper_csa: 0,
            lower_csa: 0,
            chain: vec![name.to_string()],
            has_cycle: false,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        });
    };
    if !visiting.insert(name.to_string()) {
        return Ok(WorstResult {
            stack_bytes: 0,
            upper_csa: 0,
            lower_csa: 0,
            chain: vec![format!("{name} (cycle)")],
            has_cycle: true,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        });
    }

    let mut best_child_stack = 0u64;
    let mut best_child_stack_csa = 0u64;
    let mut best_child_upper_csa = 0u64;
    let mut best_child_lower_csa = 0u64;
    let mut best_chain = Vec::new();
    let mut has_cycle = false;
    let mut unresolved = info.has_unresolved_indirect();
    let mut has_unknown = info.stack_size_source == StackSizeSource::Unknown;
    let mut has_dynamic = info.stack_size_source == StackSizeSource::Dynamic;

    // Collect all outgoing typed call edges (direct + indirect sites).
    let mut outgoing: Vec<(&str, CallEdgeKind)> = Vec::new();
    for edge in &info.direct_calls {
        outgoing.push((edge.target.as_str(), edge.kind));
    }
    if !info.indirect_call_sites.is_empty() {
        for site in &info.indirect_call_sites {
            if site.bound_callees.is_empty() {
                if is_tricore {
                    let (eu, el) = site.kind.tricore_csa_cost();
                    if eu + el > best_child_upper_csa + best_child_lower_csa {
                        best_child_upper_csa = eu;
                        best_child_lower_csa = el;
                    }
                }
            } else {
                for callee in &site.bound_callees {
                    outgoing.push((callee.as_str(), site.kind));
                }
            }
        }
    } else if info.indirect_calls > 0 || !info.bound_indirect_callees.is_empty() {
        if info.bound_indirect_callees.is_empty() {
            if is_tricore && best_child_upper_csa + best_child_lower_csa < 1 {
                best_child_upper_csa = 1;
                best_child_lower_csa = 0;
            }
        } else {
            for callee in &info.bound_indirect_callees {
                outgoing.push((callee.as_str(), CallEdgeKind::Call));
            }
        }
    }

    for (callee, kind) in outgoing {
        let (edge_upper, edge_lower) = if is_tricore {
            kind.tricore_csa_cost()
        } else {
            (0, 0)
        };
        if callee == name {
            has_cycle = true;
            if edge_upper + edge_lower > best_child_upper_csa + best_child_lower_csa {
                best_child_upper_csa = edge_upper;
                best_child_lower_csa = edge_lower;
            }
            continue;
        }
        let child = compute_worst(callee, funcs, is_tricore, visiting, memo)?;
        has_cycle |= child.has_cycle;
        unresolved |= child.unresolved_indirect;
        has_unknown |= child.has_unknown_frame;
        has_dynamic |= child.has_dynamic_stack;

        let path_upper = edge_upper
            .checked_add(child.upper_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_lower = edge_lower
            .checked_add(child.lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_csa = path_upper
            .checked_add(path_lower)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;

        if path_csa > best_child_upper_csa + best_child_lower_csa {
            best_child_upper_csa = path_upper;
            best_child_lower_csa = path_lower;
        }
        if child.stack_bytes > best_child_stack
            || (child.stack_bytes == best_child_stack && path_csa > best_child_stack_csa)
        {
            best_child_stack = child.stack_bytes;
            best_child_stack_csa = path_csa;
            best_chain = child.chain;
        }
    }

    visiting.remove(name);

    let self_lower_csa = if is_tricore && info.has_svlcx { 1u64 } else { 0u64 };

    let mut chain = vec![name.to_string()];
    chain.extend(best_chain);
    let total_stack = info
        .frame_bytes
        .checked_add(best_child_stack)
        .ok_or_else(|| format!("stack usage overflow while analyzing '{name}'"))?;
    let total_lower = self_lower_csa
        .checked_add(best_child_lower_csa)
        .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
    best_child_upper_csa
        .checked_add(total_lower)
        .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
    let res = WorstResult {
        stack_bytes: total_stack,
        upper_csa: best_child_upper_csa,
        lower_csa: total_lower,
        chain,
        has_cycle,
        unresolved_indirect: unresolved,
        has_unknown_frame: has_unknown,
        has_dynamic_stack: has_dynamic,
    };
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
                    0x3C | 0xDC | 0x7C | 0xFC | 0x1E | 0x5E | 0x6E | 0x7E | 0x9E | 0xBE | 0xDE
                        | 0xEE | 0xFE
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
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160)
                || (hw0 & 0x07C0) == 0x0780
            {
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

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn parse_indirect_key(key: &str) -> (&str, Option<u32>) {
    if let Some((caller, off_str)) = key.rsplit_once('@') {
        let off_trimmed = off_str.trim();
        let parsed = if let Some(hex) = off_trimmed
            .strip_prefix("0x")
            .or_else(|| off_trimmed.strip_prefix("0X"))
        {
            u32::from_str_radix(hex, 16).ok()
        } else {
            off_trimmed.parse::<u32>().ok()
        };
        if let Some(off) = parsed {
            return (caller.trim(), Some(off));
        }
    }
    (key.trim(), None)
}

fn extract_elf_budgets(
    sections: &[SectionHeader],
    syms: &[ElfSym],
    is_tricore: bool,
) -> (Option<u64>, Option<u64>) {
    let sym_addr = |name: &str| -> Option<u32> {
        syms.iter()
            .find(|s| s.name == name)
            .map(|s| s.value)
    };

    let stack_budget = sections
        .iter()
        .find(|s| s.name == ".stack" && s.sh_size > 0)
        .map(|s| u64::from(s.sh_size))
        .or_else(|| {
            let begin = sym_addr("__STACK_BEGIN")?;
            let end = sym_addr("__STACK_END")?;
            let diff = u64::from(begin.abs_diff(end));
            (diff > 0).then_some(diff)
        });

    let csa_budget = if is_tricore {
        sections
            .iter()
            .find(|s| s.name == ".csa" && s.sh_size > 0)
            .map(|s| u64::from(s.sh_size) / 64)
            .or_else(|| {
                let begin = sym_addr("__CSA_BEGIN")?;
                let end = sym_addr("__CSA_END")?;
                let frames = u64::from(begin.abs_diff(end)) / 64;
                (frames > 0).then_some(frames)
            })
    } else {
        None
    };

    (stack_budget, csa_budget)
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
            addr_to_func.entry(abs_addr).or_insert_with(|| sym.name.clone());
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
                indirect_call_sites: Vec::new(),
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

    // Decode call instructions, dynamic stack allocations, and disassembly
    // frame-size fallback.
    let is_tricore = e_machine == EM_TRICORE;
    let (elf_stack_budget_bytes, elf_csa_budget_frames) =
        extract_elf_budgets(&sections, &syms, is_tricore);
    let effective_max_stack_bytes = cfg.max_stack.or(elf_stack_budget_bytes);
    let effective_max_csa_frames = cfg.max_csa.or(elf_csa_budget_frames);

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
        let mut indirect_sites = Vec::new();
        let mut has_svlcx = false;
        let (est_frame, is_dynamic) = if is_tricore {
            decode_tricore_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirect_sites,
                &mut has_svlcx,
            );
            (
                estimate_tricore_frame_bytes(code),
                detect_tricore_dynamic_stack(code),
            )
        } else {
            decode_rh850_calls(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &mut directs,
                &mut indirect_sites,
            );
            (
                estimate_rh850_frame_bytes(code),
                detect_rh850_dynamic_stack(code),
            )
        };
        if let Some(fi) = funcs.get_mut(&name) {
            fi.direct_calls = directs;
            fi.indirect_calls = indirect_sites.len();
            fi.indirect_call_sites = indirect_sites;
            fi.has_svlcx = has_svlcx;
            if is_dynamic {
                if !fi.has_stack_size
                    && let Some(bytes_est) = est_frame
                {
                    fi.frame_bytes = bytes_est;
                }
                fi.stack_size_source = StackSizeSource::Dynamic;
            } else if !fi.has_stack_size
                && let Some(bytes_est) = est_frame
            {
                fi.frame_bytes = bytes_est;
                fi.stack_size_source = StackSizeSource::Disasm;
            }
        }
    }

    // Apply indirect-call bindings (both function-level `caller` and
    // call-site-level `caller@offset`).
    let mut fn_level_indirect: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut site_level_indirect: BTreeMap<(String, u32), BTreeSet<String>> = BTreeMap::new();
    for (raw_key, callees) in &cfg.indirect_calls {
        let (caller, site_off) = parse_indirect_key(raw_key);
        if let Some(off) = site_off {
            site_level_indirect
                .entry((caller.to_string(), off))
                .or_default()
                .extend(callees.iter().cloned());
        } else {
            fn_level_indirect
                .entry(caller.to_string())
                .or_default()
                .extend(callees.iter().cloned());
        }
    }
    for (name, fi) in funcs.iter_mut() {
        let fn_callees = fn_level_indirect.get(name);
        if fi.indirect_call_sites.is_empty() {
            if let Some(callees) = fn_callees {
                fi.bound_indirect_callees.extend(callees.iter().cloned());
            }
        } else {
            for site in &mut fi.indirect_call_sites {
                if let Some(site_callees) = site_level_indirect.get(&(name.clone(), site.offset)) {
                    site.bound_callees.extend(site_callees.iter().cloned());
                } else if let Some(callees) = fn_callees {
                    site.bound_callees.extend(callees.iter().cloned());
                }
                fi.bound_indirect_callees
                    .extend(site.bound_callees.iter().cloned());
            }
        }
    }

    // Apply explicit stack_overrides last so user bounds take precedence
    // over Unknown and Dynamic classifications.
    for (sym, override_bytes) in &cfg.stack_overrides {
        if let Some(fi) = funcs.get_mut(sym) {
            fi.frame_bytes = *override_bytes;
            fi.stack_size_source = StackSizeSource::Override;
        }
    }

    let recursive_sccs = find_sccs(&funcs);
    let unresolved_indirect_callers: Vec<String> = funcs
        .values()
        .filter(|f| f.has_unresolved_indirect())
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

    let mut all_roots = roots.clone();
    for spec in &cfg.isrs {
        all_roots.push(spec.symbol.clone());
    }
    let reachable = collect_reachable(&all_roots, &funcs);
    let unknown_frame_functions: Vec<String> = reachable
        .iter()
        .filter(|name| {
            funcs
                .get(*name)
                .is_some_and(|fi| fi.stack_size_source == StackSizeSource::Unknown)
        })
        .cloned()
        .collect();
    let dynamic_stack_functions: Vec<String> = reachable
        .iter()
        .filter(|name| {
            funcs
                .get(*name)
                .is_some_and(|fi| fi.stack_size_source == StackSizeSource::Dynamic)
        })
        .cloned()
        .collect();

    let mut entries = Vec::new();
    let mut memo = HashMap::new();
    for root in roots {
        let mut visiting = HashSet::new();
        let res = compute_worst(&root, &funcs, is_tricore, &mut visiting, &mut memo)?;
        entries.push(EntryReport {
            entry: root,
            worst_stack_bytes: res.stack_bytes,
            worst_csa_frames: res.total_csa(),
            worst_upper_csa_frames: res.upper_csa,
            worst_lower_csa_frames: res.lower_csa,
            critical_chain: res.chain,
            has_cycle: res.has_cycle,
            unresolved_indirect: res.unresolved_indirect,
            has_unknown_frame: res.has_unknown_frame,
            has_dynamic_stack: res.has_dynamic_stack,
        });
    }

    // Compute per-ISR worst case and preemption-priority nesting budget.
    let mut isrs = Vec::new();
    let mut levels: BTreeMap<u32, IsrLevelReport> = BTreeMap::new();
    for spec in &cfg.isrs {
        let mut visiting = HashSet::new();
        let res = compute_worst(&spec.symbol, &funcs, is_tricore, &mut visiting, &mut memo)?;
        // Hardware entry into a TriCore ISR saves 1 upper-context CSA frame.
        let wc_upper = if is_tricore {
            res.upper_csa
                .checked_add(1)
                .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?
        } else {
            res.upper_csa
        };
        let wc_lower = res.lower_csa;
        let wc = wc_upper
            .checked_add(wc_lower)
            .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?;
        let ws = res.stack_bytes;
        let lvl = levels.entry(spec.priority).or_insert_with(|| IsrLevelReport {
            priority: spec.priority,
            max_stack_bytes: 0,
            max_csa_frames: 0,
            worst_isr: spec.symbol.clone(),
        });
        if ws > lvl.max_stack_bytes
            || (ws == lvl.max_stack_bytes && wc > lvl.max_csa_frames)
        {
            lvl.max_stack_bytes = ws;
            lvl.max_csa_frames = wc;
            lvl.worst_isr = spec.symbol.clone();
        }
        isrs.push(IsrReport {
            symbol: spec.symbol.clone(),
            priority: spec.priority,
            worst_stack_bytes: ws,
            worst_csa_frames: wc,
            worst_upper_csa_frames: wc_upper,
            worst_lower_csa_frames: wc_lower,
            critical_chain: res.chain,
            has_cycle: res.has_cycle,
            unresolved_indirect: res.unresolved_indirect,
            has_unknown_frame: res.has_unknown_frame,
            has_dynamic_stack: res.has_dynamic_stack,
        });
    }

    let isr_preemption_levels: Vec<IsrLevelReport> = levels.into_values().collect();
    let max_entry_stack = entries.iter().map(|e| e.worst_stack_bytes).max().unwrap_or(0);
    let max_entry_csa = entries.iter().map(|e| e.worst_csa_frames).max().unwrap_or(0);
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
        unknown_frame_functions,
        dynamic_stack_functions,
        entries,
        isrs,
        isr_preemption_levels,
        system_worst_stack_bytes,
        system_worst_csa_frames,
        elf_stack_budget_bytes,
        elf_csa_budget_frames,
        effective_max_stack_bytes,
        effective_max_csa_frames,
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
        for edge in &fi.direct_calls {
            let escaped_callee = dot_escape(&edge.target);
            match edge.kind {
                CallEdgeKind::Call => {
                    out.push_str(&format!("  \"{escaped_name}\" -> \"{escaped_callee}\";\n"));
                }
                CallEdgeKind::FastCall => {
                    out.push_str(&format!(
                        "  \"{escaped_name}\" -> \"{escaped_callee}\" [label=\"fcall\"];\n"
                    ));
                }
                CallEdgeKind::TailJump => {
                    out.push_str(&format!(
                        "  \"{escaped_name}\" -> \"{escaped_callee}\" [style=dotted, label=\"tail\"];\n"
                    ));
                }
            }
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

fn fmt_opt_u64(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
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
    s.push_str(&format!(
        "  \"elf_stack_budget_bytes\": {},\n",
        fmt_opt_u64(report.elf_stack_budget_bytes)
    ));
    s.push_str(&format!(
        "  \"elf_csa_budget_frames\": {},\n",
        fmt_opt_u64(report.elf_csa_budget_frames)
    ));
    s.push_str(&format!(
        "  \"effective_max_stack_bytes\": {},\n",
        fmt_opt_u64(report.effective_max_stack_bytes)
    ));
    s.push_str(&format!(
        "  \"effective_max_csa_frames\": {},\n",
        fmt_opt_u64(report.effective_max_csa_frames)
    ));
    s.push_str(&format!(
        "  \"budget_passed\": {},\n",
        report.budget_passed()
    ));
    s.push_str(&format!(
        "  \"strict_passed\": {},\n",
        report.strict_passed()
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
    s.push_str("  \"unknown_frame_functions\": [");
    for (i, n) in report.unknown_frame_functions.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&format!("\"{}\"", json_escape(n)));
    }
    s.push_str("],\n");
    s.push_str("  \"dynamic_stack_functions\": [");
    for (i, n) in report.dynamic_stack_functions.iter().enumerate() {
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
        s.push_str(&format!("      \"entry\": \"{}\",\n", json_escape(&e.entry)));
        s.push_str(&format!(
            "      \"worst_stack_bytes\": {},\n",
            e.worst_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_csa_frames\": {},\n",
            e.worst_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_upper_csa_frames\": {},\n",
            e.worst_upper_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_lower_csa_frames\": {},\n",
            e.worst_lower_csa_frames
        ));
        s.push_str(&format!("      \"has_cycle\": {},\n", e.has_cycle));
        s.push_str(&format!(
            "      \"unresolved_indirect\": {},\n",
            e.unresolved_indirect
        ));
        s.push_str(&format!(
            "      \"has_unknown_frame\": {},\n",
            e.has_unknown_frame
        ));
        s.push_str(&format!(
            "      \"has_dynamic_stack\": {},\n",
            e.has_dynamic_stack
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
        s.push_str(&format!(
            "      \"worst_upper_csa_frames\": {},\n",
            isr.worst_upper_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_lower_csa_frames\": {},\n",
            isr.worst_lower_csa_frames
        ));
        s.push_str(&format!("      \"has_cycle\": {},\n", isr.has_cycle));
        s.push_str(&format!(
            "      \"unresolved_indirect\": {},\n",
            isr.unresolved_indirect
        ));
        s.push_str(&format!(
            "      \"has_unknown_frame\": {},\n",
            isr.has_unknown_frame
        ));
        s.push_str(&format!(
            "      \"has_dynamic_stack\": {},\n",
            isr.has_dynamic_stack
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

/// Render a deterministic CSV audit report containing functions, entry chains,
/// ISR preemption levels, frame sources, unknown/dynamic flags, and budget
/// pass/fail status.
pub fn render_csv(report: &AnalysisReport) -> String {
    let mut out = String::from(
        "record_type,name,priority,frame_bytes,worst_stack_bytes,worst_csa_frames,\
         upper_csa_frames,lower_csa_frames,stack_budget_bytes,csa_budget_frames,\
         stack_size_source,has_unknown_frame,has_dynamic_stack,has_cycle,\
         unresolved_indirect,budget_status,critical_chain\n",
    );
    let stack_budget = report
        .effective_max_stack_bytes
        .map(|v| v.to_string())
        .unwrap_or_default();
    let csa_budget = report
        .effective_max_csa_frames
        .map(|v| v.to_string())
        .unwrap_or_default();

    for fi in report.functions.values() {
        let is_unknown = fi.stack_size_source == StackSizeSource::Unknown;
        let is_dynamic = fi.stack_size_source == StackSizeSource::Dynamic;
        out.push_str(&format!(
            "function,{},,{},,,,,,{},{},{},{},{},false,{},,\n",
            csv_escape(&fi.name),
            fi.frame_bytes,
            stack_budget,
            csa_budget,
            fi.stack_size_source.as_str(),
            is_unknown,
            is_dynamic,
            fi.has_unresolved_indirect(),
        ));
    }

    for e in &report.entries {
        let status = if report.entry_budget_passed(e) {
            "pass"
        } else {
            "fail"
        };
        let src = report
            .functions
            .get(&e.entry)
            .map(|f| f.stack_size_source.as_str())
            .unwrap_or("unknown");
        let frame = report
            .functions
            .get(&e.entry)
            .map(|f| f.frame_bytes)
            .unwrap_or(0);
        out.push_str(&format!(
            "entry,{},,{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&e.entry),
            frame,
            e.worst_stack_bytes,
            e.worst_csa_frames,
            e.worst_upper_csa_frames,
            e.worst_lower_csa_frames,
            stack_budget,
            csa_budget,
            src,
            e.has_unknown_frame,
            e.has_dynamic_stack,
            e.has_cycle,
            e.unresolved_indirect,
            status,
            csv_escape(&e.critical_chain.join(" -> ")),
        ));
    }

    for isr in &report.isrs {
        let src = report
            .functions
            .get(&isr.symbol)
            .map(|f| f.stack_size_source.as_str())
            .unwrap_or("unknown");
        let frame = report
            .functions
            .get(&isr.symbol)
            .map(|f| f.frame_bytes)
            .unwrap_or(0);
        let isr_ok = report
            .effective_max_stack_bytes
            .is_none_or(|l| isr.worst_stack_bytes <= l)
            && report
                .effective_max_csa_frames
                .is_none_or(|l| isr.worst_csa_frames <= l);
        out.push_str(&format!(
            "isr,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&isr.symbol),
            isr.priority,
            frame,
            isr.worst_stack_bytes,
            isr.worst_csa_frames,
            isr.worst_upper_csa_frames,
            isr.worst_lower_csa_frames,
            stack_budget,
            csa_budget,
            src,
            isr.has_unknown_frame,
            isr.has_dynamic_stack,
            isr.has_cycle,
            isr.unresolved_indirect,
            if isr_ok { "pass" } else { "fail" },
            csv_escape(&isr.critical_chain.join(" -> ")),
        ));
    }

    for lvl in &report.isr_preemption_levels {
        out.push_str(&format!(
            "isr_level,{},{},,{},{},,,{},{},,false,false,false,false,,\n",
            csv_escape(&lvl.worst_isr),
            lvl.priority,
            lvl.max_stack_bytes,
            lvl.max_csa_frames,
            stack_budget,
            csa_budget,
        ));
    }

    let sys_status = if report.budget_passed() {
        "pass"
    } else {
        "fail"
    };
    out.push_str(&format!(
        "system,system_total,,,{},{},,,{},{},,{},{},{},{},{},\n",
        report.system_worst_stack_bytes,
        report.system_worst_csa_frames,
        stack_budget,
        csa_budget,
        !report.unknown_frame_functions.is_empty(),
        !report.dynamic_stack_functions.is_empty(),
        !report.recursive_sccs.is_empty(),
        !report.unresolved_indirect_callers.is_empty(),
        sys_status,
    ));

    out
}

/// Render a deterministic SARIF 2.1.0 audit report including all entry points,
/// ISR preemption levels, budget limits, budget violations, and strict-mode
/// findings.
pub fn render_sarif(report: &AnalysisReport, elf_path: Option<&str>) -> String {
    let artifact_uri = elf_path.unwrap_or("firmware.elf");

    struct SarifResult {
        rule_id: &'static str,
        level: &'static str,
        message: String,
        symbol: Option<String>,
        props: Vec<(String, String)>,
    }

    let mut results: Vec<SarifResult> = Vec::new();

    // Strict-mode findings (sorted/deterministic).
    for sym in &report.unknown_frame_functions {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-001",
            level: "error",
            message: format!(
                "Reachable function '{sym}' has an unknown stack frame size; add a stack_overrides entry or emit .stack_sizes"
            ),
            symbol: Some(sym.clone()),
            props: vec![
                ("symbol".into(), format!("\"{}\"", json_escape(sym))),
                ("stack_size_source".into(), "\"unknown\"".into()),
            ],
        });
    }
    for sym in &report.dynamic_stack_functions {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-002",
            level: "error",
            message: format!(
                "Reachable function '{sym}' performs dynamic stack allocation; bound it explicitly via stack_overrides"
            ),
            symbol: Some(sym.clone()),
            props: vec![
                ("symbol".into(), format!("\"{}\"", json_escape(sym))),
                ("stack_size_source".into(), "\"dynamic\"".into()),
            ],
        });
    }
    for scc in &report.recursive_sccs {
        let joined = scc.join(", ");
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-003",
            level: "error",
            message: format!("Recursive call cycle detected: [{joined}]"),
            symbol: scc.first().cloned(),
            props: vec![("scc".into(), format!("\"{}\"", json_escape(&joined)))],
        });
    }
    for caller in &report.unresolved_indirect_callers {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-004",
            level: "error",
            message: format!(
                "Function '{caller}' has unresolved indirect call site(s); bind callees via indirect_calls"
            ),
            symbol: Some(caller.clone()),
            props: vec![("symbol".into(), format!("\"{}\"", json_escape(caller)))],
        });
    }

    // Budget checks and audit notes for every entry point.
    for e in &report.entries {
        if let Some(limit) = report.effective_max_stack_bytes
            && e.worst_stack_bytes > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-005",
                level: "error",
                message: format!(
                    "Stack budget exceeded for entry '{}': {} B > {} B (chain: {})",
                    e.entry,
                    e.worst_stack_bytes,
                    limit,
                    e.critical_chain.join(" -> ")
                ),
                symbol: Some(e.entry.clone()),
                props: vec![
                    ("entry".into(), format!("\"{}\"", json_escape(&e.entry))),
                    ("worst_stack_bytes".into(), e.worst_stack_bytes.to_string()),
                    ("stack_budget_bytes".into(), limit.to_string()),
                ],
            });
        }
        if let Some(limit) = report.effective_max_csa_frames
            && e.worst_csa_frames > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-006",
                level: "error",
                message: format!(
                    "CSA budget exceeded for entry '{}': {} frames > {} frames (upper={}, lower={})",
                    e.entry,
                    e.worst_csa_frames,
                    limit,
                    e.worst_upper_csa_frames,
                    e.worst_lower_csa_frames
                ),
                symbol: Some(e.entry.clone()),
                props: vec![
                    ("entry".into(), format!("\"{}\"", json_escape(&e.entry))),
                    ("worst_csa_frames".into(), e.worst_csa_frames.to_string()),
                    ("csa_budget_frames".into(), limit.to_string()),
                ],
            });
        }
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-007",
            level: "note",
            message: format!(
                "Entry '{}' worst_stack={} B worst_csa={} (upper={}, lower={}) status={} chain={}",
                e.entry,
                e.worst_stack_bytes,
                e.worst_csa_frames,
                e.worst_upper_csa_frames,
                e.worst_lower_csa_frames,
                if report.entry_budget_passed(e) {
                    "pass"
                } else {
                    "fail"
                },
                e.critical_chain.join(" -> ")
            ),
            symbol: Some(e.entry.clone()),
            props: vec![
                ("record_type".into(), "\"entry\"".into()),
                ("entry".into(), format!("\"{}\"", json_escape(&e.entry))),
                ("worst_stack_bytes".into(), e.worst_stack_bytes.to_string()),
                ("worst_csa_frames".into(), e.worst_csa_frames.to_string()),
                (
                    "worst_upper_csa_frames".into(),
                    e.worst_upper_csa_frames.to_string(),
                ),
                (
                    "worst_lower_csa_frames".into(),
                    e.worst_lower_csa_frames.to_string(),
                ),
                (
                    "stack_budget_bytes".into(),
                    fmt_opt_u64(report.effective_max_stack_bytes),
                ),
                (
                    "csa_budget_frames".into(),
                    fmt_opt_u64(report.effective_max_csa_frames),
                ),
                (
                    "budget_status".into(),
                    format!(
                        "\"{}\"",
                        if report.entry_budget_passed(e) {
                            "pass"
                        } else {
                            "fail"
                        }
                    ),
                ),
            ],
        });
    }

    // ISR preemption levels audit notes.
    for lvl in &report.isr_preemption_levels {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-007",
            level: "note",
            message: format!(
                "ISR priority level {} worst_isr='{}' max_stack={} B max_csa={}",
                lvl.priority, lvl.worst_isr, lvl.max_stack_bytes, lvl.max_csa_frames
            ),
            symbol: Some(lvl.worst_isr.clone()),
            props: vec![
                ("record_type".into(), "\"isr_level\"".into()),
                ("priority".into(), lvl.priority.to_string()),
                (
                    "worst_isr".into(),
                    format!("\"{}\"", json_escape(&lvl.worst_isr)),
                ),
                ("max_stack_bytes".into(), lvl.max_stack_bytes.to_string()),
                ("max_csa_frames".into(), lvl.max_csa_frames.to_string()),
            ],
        });
    }

    // System-level budget violations (entries + ISR preemption sum).
    if let Some(limit) = report.effective_max_stack_bytes
        && !report.isrs.is_empty()
        && report.system_worst_stack_bytes > limit
    {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-005",
            level: "error",
            message: format!(
                "System stack budget exceeded (entries + ISR preemption): {} B > {} B",
                report.system_worst_stack_bytes, limit
            ),
            symbol: None,
            props: vec![
                (
                    "system_worst_stack_bytes".into(),
                    report.system_worst_stack_bytes.to_string(),
                ),
                ("stack_budget_bytes".into(), limit.to_string()),
            ],
        });
    }
    if let Some(limit) = report.effective_max_csa_frames
        && !report.isrs.is_empty()
        && report.system_worst_csa_frames > limit
    {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-006",
            level: "error",
            message: format!(
                "System CSA budget exceeded (entries + ISR preemption): {} frames > {} frames",
                report.system_worst_csa_frames, limit
            ),
            symbol: None,
            props: vec![
                (
                    "system_worst_csa_frames".into(),
                    report.system_worst_csa_frames.to_string(),
                ),
                ("csa_budget_frames".into(), limit.to_string()),
            ],
        });
    }

    let mut s = String::new();
    s.push_str("{\n");
    s.push_str("  \"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\",\n");
    s.push_str("  \"version\": \"2.1.0\",\n");
    s.push_str("  \"runs\": [\n");
    s.push_str("    {\n");
    s.push_str("      \"tool\": {\n");
    s.push_str("        \"driver\": {\n");
    s.push_str("          \"name\": \"rustauto-stack-analyzer\",\n");
    s.push_str(&format!(
        "          \"version\": \"{}\",\n",
        env!("CARGO_PKG_VERSION")
    ));
    s.push_str("          \"rules\": [\n");
    let rules = [
        (
            "RUSTAUTO-STACK-001",
            "UnknownStackFrame",
            "Reachable function has an unknown stack frame size",
        ),
        (
            "RUSTAUTO-STACK-002",
            "DynamicStackAllocation",
            "Reachable function performs dynamic stack allocation",
        ),
        (
            "RUSTAUTO-STACK-003",
            "RecursiveCallCycle",
            "Recursive call cycle detected in call graph",
        ),
        (
            "RUSTAUTO-STACK-004",
            "UnresolvedIndirectCall",
            "Unresolved indirect call site detected",
        ),
        (
            "RUSTAUTO-STACK-005",
            "StackBudgetExceeded",
            "Worst-case stack bytes exceed configured or ELF linker budget",
        ),
        (
            "RUSTAUTO-STACK-006",
            "CsaBudgetExceeded",
            "Worst-case TriCore CSA frames exceed configured or ELF linker budget",
        ),
        (
            "RUSTAUTO-STACK-007",
            "StackAuditSummary",
            "Entry point and ISR preemption stack usage audit summary",
        ),
    ];
    for (idx, (id, name, desc)) in rules.iter().enumerate() {
        s.push_str("            {\n");
        s.push_str(&format!("              \"id\": \"{id}\",\n"));
        s.push_str(&format!("              \"name\": \"{name}\",\n"));
        s.push_str(&format!(
            "              \"shortDescription\": {{\"text\": \"{desc}\"}}\n"
        ));
        s.push_str(if idx + 1 < rules.len() {
            "            },\n"
        } else {
            "            }\n"
        });
    }
    s.push_str("          ]\n");
    s.push_str("        }\n");
    s.push_str("      },\n");
    s.push_str("      \"properties\": {\n");
    s.push_str(&format!("        \"arch\": \"{}\",\n", report.arch));
    s.push_str(&format!(
        "        \"system_worst_stack_bytes\": {},\n",
        report.system_worst_stack_bytes
    ));
    s.push_str(&format!(
        "        \"system_worst_csa_frames\": {},\n",
        report.system_worst_csa_frames
    ));
    s.push_str(&format!(
        "        \"effective_max_stack_bytes\": {},\n",
        fmt_opt_u64(report.effective_max_stack_bytes)
    ));
    s.push_str(&format!(
        "        \"effective_max_csa_frames\": {},\n",
        fmt_opt_u64(report.effective_max_csa_frames)
    ));
    s.push_str(&format!(
        "        \"budget_passed\": {},\n",
        report.budget_passed()
    ));
    s.push_str(&format!(
        "        \"strict_passed\": {}\n",
        report.strict_passed()
    ));
    s.push_str("      },\n");
    s.push_str("      \"results\": [\n");
    for (idx, r) in results.iter().enumerate() {
        s.push_str("        {\n");
        s.push_str(&format!("          \"ruleId\": \"{}\",\n", r.rule_id));
        s.push_str(&format!("          \"level\": \"{}\",\n", r.level));
        s.push_str(&format!(
            "          \"message\": {{\"text\": \"{}\"}},\n",
            json_escape(&r.message)
        ));
        s.push_str("          \"locations\": [\n");
        s.push_str("            {\n");
        s.push_str(&format!(
            "              \"physicalLocation\": {{\"artifactLocation\": {{\"uri\": \"{}\"}}}}",
            json_escape(artifact_uri)
        ));
        if let Some(sym) = &r.symbol {
            s.push_str(",\n");
            s.push_str(&format!(
                "              \"logicalLocations\": [{{\"name\": \"{}\", \"kind\": \"function\"}}]\n",
                json_escape(sym)
            ));
        } else {
            s.push('\n');
        }
        s.push_str("            }\n");
        s.push_str("          ],\n");
        s.push_str("          \"properties\": {");
        for (pi, (pk, pv)) in r.props.iter().enumerate() {
            if pi > 0 {
                s.push_str(", ");
            }
            s.push_str(&format!("\"{}\": {}", json_escape(pk), pv));
        }
        s.push_str("}\n");
        s.push_str(if idx + 1 < results.len() {
            "        },\n"
        } else {
            "        }\n"
        });
    }
    s.push_str("      ]\n");
    s.push_str("    }\n");
    s.push_str("  ]\n");
    s.push_str("}\n");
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
        let mut ind_sites = Vec::new();
        let mut svlcx = false;
        decode_tricore_calls(
            &code,
            0x1000,
            0x100C,
            &map,
            &mut directs,
            &mut ind_sites,
            &mut svlcx,
        );
        assert!(svlcx);
        assert!(directs.contains(&CallEdge {
            target: "callee".to_string(),
            kind: CallEdgeKind::Call,
        }));
        assert_eq!(ind_sites.len(), 1);
        assert_eq!(ind_sites[0].offset, 8);
        assert_eq!(ind_sites[0].kind, CallEdgeKind::Call);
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
        let mut ind_sites = Vec::new();
        decode_rh850_calls(&code, 0x2000, 0x2008, &map, &mut directs, &mut ind_sites);
        assert!(directs.contains(&CallEdge {
            target: "rh_callee".to_string(),
            kind: CallEdgeKind::Call,
        }));
        assert_eq!(ind_sites.len(), 1);
        assert_eq!(ind_sites[0].offset, 4);
        assert_eq!(ind_sites[0].kind, CallEdgeKind::TailJump);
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
                direct_calls: BTreeSet::from([CallEdge {
                    target: "mid".to_string(),
                    kind: CallEdgeKind::Call,
                }]),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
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
                direct_calls: BTreeSet::from([CallEdge {
                    target: "leaf".to_string(),
                    kind: CallEdgeKind::Call,
                }]),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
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
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        assert!(find_sccs(&funcs).is_empty());
        let mut visiting = HashSet::new();
        let mut memo = HashMap::new();
        let res = compute_worst("root", &funcs, true, &mut visiting, &mut memo).unwrap();
        assert_eq!(res.stack_bytes, 112);
        assert_eq!(res.total_csa(), 3); // root upper+lower (svlcx) + mid upper
        assert_eq!(res.upper_csa, 2);
        assert_eq!(res.lower_csa, 1);
        assert_eq!(res.chain, vec!["root", "mid", "leaf"]);
        assert!(!res.has_cycle && !res.unresolved_indirect);

        funcs.get_mut("leaf").unwrap().direct_calls.insert(CallEdge {
            target: "mid".into(),
            kind: CallEdgeKind::Call,
        });
        let sccs = find_sccs(&funcs);
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0], vec!["leaf", "mid"]);
    }

    #[test]
    fn test_tricore_disasm_frame_estimation() {
        // sub.a a10, 0x30 (48 B)
        assert_eq!(estimate_tricore_frame_bytes(&[0x20, 0x30, 0x00, 0x90]), Some(48));

        // lea a10, [a10]-64 (BO: off10 = 0x3C0 -> hi4=0xF, lo6=0x00, op2=0x28)
        let lea_bo: u32 = 0x49 | (10 << 8) | (10 << 12) | (0x00 << 16) | (0x28 << 22) | (0xF << 28);
        assert_eq!(estimate_tricore_frame_bytes(&lea_bo.to_le_bytes()), Some(64));

        // lea a10, [a10]-512 (BOL: off16 = 0xFE00 -> lo6=0x00, mid4=0x8, hi6=0x3F)
        let off16 = (-512i16) as u16 as u32;
        let lea_bol: u32 = 0xD9
            | (10 << 8)
            | (10 << 12)
            | ((off16 & 0x3F) << 16)
            | (((off16 >> 10) & 0x3F) << 22)
            | (((off16 >> 6) & 0xF) << 28);
        assert_eq!(estimate_tricore_frame_bytes(&lea_bol.to_le_bytes()), Some(512));

        // Stops at ret (0x9000) before a later sub.a a10, 80.
        assert_eq!(estimate_tricore_frame_bytes(&[0x00, 0x90, 0x20, 0x50]), None);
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
        assert_eq!(report.functions["isr_hi"].stack_size_source, StackSizeSource::Override);
        assert_eq!(report.functions["isr_hi"].frame_bytes, 96);
        assert_eq!(report.functions["isr_lo_a"].stack_size_source, StackSizeSource::Disasm);
        assert_eq!(report.functions["isr_lo_b"].stack_size_source, StackSizeSource::Disasm);
        assert_eq!(report.isr_preemption_levels.len(), 2);
        // prio 2: max(isr_lo_a=32, isr_lo_b=64) = 64 B, 1 CSA
        // prio 10: isr_hi=96 B (override), 1 CSA
        // entry rust_main=16 B, 0 CSA
        assert_eq!(report.system_worst_stack_bytes, 16 + 64 + 96);
        assert_eq!(report.system_worst_csa_frames, 0 + 1 + 1);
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

    struct ElfBuilder {
        e_machine: u16,
        text_base: u32,
        text: Vec<u8>,
        syms: Vec<(String, u32, u32, u8, u16)>,
        stack_sizes: Vec<(u32, u64)>,
        stack_sec_size: Option<u32>,
        csa_sec_size: Option<u32>,
    }

    impl ElfBuilder {
        fn new(e_machine: u16) -> Self {
            Self {
                e_machine,
                text_base: 0x1000,
                text: Vec::new(),
                syms: Vec::new(),
                stack_sizes: Vec::new(),
                stack_sec_size: None,
                csa_sec_size: None,
            }
        }

        fn add_func(&mut self, name: &str, code: &[u8]) -> u32 {
            let addr = self.text_base + self.text.len() as u32;
            self.text.extend_from_slice(code);
            self.syms
                .push((name.to_string(), addr, code.len() as u32, STT_FUNC, 1));
            addr
        }

        fn add_abs_sym(&mut self, name: &str, value: u32) {
            self.syms.push((name.to_string(), value, 0, 0, 0xFFF1));
        }

        fn add_stack_size(&mut self, addr: u32, frame_bytes: u64) {
            self.stack_sizes.push((addr, frame_bytes));
        }

        fn build(&self) -> Vec<u8> {
            let mut shstr = Vec::from(&b"\0.text\0.symtab\0.strtab\0.shstrtab\0"[..]);
            let sh_text_name = 1u32;
            let sh_sym_name = 7u32;
            let sh_str_name = 15u32;
            let sh_shstr_name = 23u32;

            let sh_ss_name = if !self.stack_sizes.is_empty() {
                let off = shstr.len() as u32;
                shstr.extend_from_slice(b".stack_sizes\0");
                Some(off)
            } else {
                None
            };
            let sh_stack_name = self.stack_sec_size.map(|_| {
                let off = shstr.len() as u32;
                shstr.extend_from_slice(b".stack\0");
                off
            });
            let sh_csa_name = self.csa_sec_size.map(|_| {
                let off = shstr.len() as u32;
                shstr.extend_from_slice(b".csa\0");
                off
            });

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

            let mut ss_bytes = Vec::new();
            for &(addr, mut val) in &self.stack_sizes {
                ss_bytes.extend_from_slice(&addr.to_le_bytes());
                loop {
                    let mut byte = (val & 0x7F) as u8;
                    val >>= 7;
                    if val != 0 {
                        byte |= 0x80;
                    }
                    ss_bytes.push(byte);
                    if val == 0 {
                        break;
                    }
                }
            }

            let mut buf = vec![0u8; 52];
            let text_off = buf.len() as u32;
            buf.extend_from_slice(&self.text);
            let sym_off = buf.len() as u32;
            buf.extend_from_slice(&symtab);
            let str_off = buf.len() as u32;
            buf.extend_from_slice(&strtab);
            let shstr_off = buf.len() as u32;
            buf.extend_from_slice(&shstr);
            let ss_off = buf.len() as u32;
            buf.extend_from_slice(&ss_bytes);
            let shoff = buf.len() as u32;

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
            push_sh(
                &mut buf,
                sh_text_name,
                SHT_PROGBITS,
                SHF_EXECINSTR | 2,
                self.text_base,
                text_off,
                self.text.len() as u32,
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
            if let Some(name) = sh_ss_name {
                push_sh(
                    &mut buf,
                    name,
                    SHT_PROGBITS,
                    0,
                    0,
                    ss_off,
                    ss_bytes.len() as u32,
                    0,
                    0,
                    0,
                );
            }
            if let (Some(name), Some(sz)) = (sh_stack_name, self.stack_sec_size) {
                // SHT_NOBITS = 8
                push_sh(&mut buf, name, 8, 3, 0x7000_2000, 0, sz, 0, 0, 0);
            }
            if let (Some(name), Some(sz)) = (sh_csa_name, self.csa_sec_size) {
                push_sh(&mut buf, name, 8, 3, 0x7000_0000, 0, sz, 0, 0, 0);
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
            buf[50..52].copy_from_slice(&4u16.to_le_bytes());
            buf
        }
    }

    fn encode_tc_rel24(op: u8, pc: u32, target: u32) -> [u8; 4] {
        let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
        let b1 = ((disp >> 16) & 0xFF) as u8;
        let b2 = (disp & 0xFF) as u8;
        let b3 = ((disp >> 8) & 0xFF) as u8;
        [op, b1, b2, b3]
    }

    fn encode_tc_calla(target: u32) -> [u8; 4] {
        let seg = (target >> 28) & 0xF;
        let off = (target >> 1) & 0xF_FFFF;
        let d24 = (seg << 20) | off;
        let b1 = ((d24 >> 16) & 0xFF) as u8;
        let b2 = (d24 & 0xFF) as u8;
        let b3 = ((d24 >> 8) & 0xFF) as u8;
        [0xED, b1, b2, b3]
    }

    #[test]
    fn test_tricore_typed_csa_edges_call_calla_fcall_svlcx_tail_jumps() {
        // Build functions:
        //   leaf (0x1000): sub.a a10, 16; ret (4 bytes)
        //   f_call32 (0x1004): sub.a a10, 16; call leaf; ret (8 bytes) -> 1 upper, 0 lower
        //   f_calla32 (0x100C): sub.a a10, 16; calla leaf; ret (8 bytes) -> 1 upper, 0 lower
        //   f_fcall32 (0x1014): sub.a a10, 16; fcall leaf; ret (8 bytes) -> 0 upper, 1 lower
        //   f_svlcx (0x101C): svlcx; sub.a a10, 16; ret (8 bytes) -> 0 upper, 1 lower
        //   f_j32_tail (0x1024): sub.a a10, 16; j32 leaf (6 bytes) -> 0 upper, 0 lower
        //   f_j16_tail (0x102A): sub.a a10, 16; j16 leaf (4 bytes) -> 0 upper, 0 lower
        let mut eb = ElfBuilder::new(EM_TRICORE);
        let leaf_addr = eb.add_func("leaf", &[0x20, 16, 0x00, 0x90]);

        let mut c_call32 = vec![0x20, 16];
        c_call32.extend_from_slice(&encode_tc_rel24(0x6D, 0x1006, leaf_addr));
        c_call32.extend_from_slice(&[0x00, 0x90]);
        eb.add_func("f_call32", &c_call32);

        let mut c_calla32 = vec![0x20, 16];
        c_calla32.extend_from_slice(&encode_tc_calla(leaf_addr));
        c_calla32.extend_from_slice(&[0x00, 0x90]);
        eb.add_func("f_calla32", &c_calla32);

        let mut c_fcall32 = vec![0x20, 16];
        c_fcall32.extend_from_slice(&encode_tc_rel24(0x61, 0x1016, leaf_addr));
        c_fcall32.extend_from_slice(&[0x00, 0x90]);
        eb.add_func("f_fcall32", &c_fcall32);

        let c_svlcx = [0x0D, 0x00, 0x00, 0x02, 0x20, 16, 0x00, 0x90];
        eb.add_func("f_svlcx", &c_svlcx);

        let mut c_j32 = vec![0x20, 16];
        c_j32.extend_from_slice(&encode_tc_rel24(0x1D, 0x1026, leaf_addr));
        eb.add_func("f_j32_tail", &c_j32);

        // J16 at pc=0x102C to target=0x1000 -> disp = -44 -> disp8 = -22 = 0xEA
        let disp8 = (((leaf_addr as i64 - 0x102Ci64) >> 1) as i8) as u8;
        let c_j16 = [0x20, 16, 0x3C, disp8];
        eb.add_func("f_j16_tail", &c_j16);

        let cfg = AnalyzerConfig {
            entries: vec![
                "f_call32".into(),
                "f_calla32".into(),
                "f_fcall32".into(),
                "f_svlcx".into(),
                "f_j32_tail".into(),
                "f_j16_tail".into(),
            ],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&eb.build(), &cfg).unwrap();

        let by_entry: BTreeMap<_, _> = report
            .entries
            .iter()
            .map(|e| (e.entry.as_str(), e))
            .collect();

        // CALL32: 1 upper, 0 lower
        assert_eq!(by_entry["f_call32"].worst_upper_csa_frames, 1);
        assert_eq!(by_entry["f_call32"].worst_lower_csa_frames, 0);
        assert_eq!(by_entry["f_call32"].worst_csa_frames, 1);

        // CALLA32: 1 upper, 0 lower
        assert_eq!(by_entry["f_calla32"].worst_upper_csa_frames, 1);
        assert_eq!(by_entry["f_calla32"].worst_lower_csa_frames, 0);
        assert_eq!(by_entry["f_calla32"].worst_csa_frames, 1);

        // FCALL32: 0 upper, 1 lower
        assert_eq!(by_entry["f_fcall32"].worst_upper_csa_frames, 0);
        assert_eq!(by_entry["f_fcall32"].worst_lower_csa_frames, 1);
        assert_eq!(by_entry["f_fcall32"].worst_csa_frames, 1);

        // SVLCX: 0 upper, 1 lower
        assert_eq!(by_entry["f_svlcx"].worst_upper_csa_frames, 0);
        assert_eq!(by_entry["f_svlcx"].worst_lower_csa_frames, 1);
        assert_eq!(by_entry["f_svlcx"].worst_csa_frames, 1);

        // J32 tail jump: 0 upper, 0 lower (still sums stack bytes!)
        assert_eq!(by_entry["f_j32_tail"].worst_upper_csa_frames, 0);
        assert_eq!(by_entry["f_j32_tail"].worst_lower_csa_frames, 0);
        assert_eq!(by_entry["f_j32_tail"].worst_csa_frames, 0);
        assert_eq!(by_entry["f_j32_tail"].worst_stack_bytes, 32);

        // J16 tail jump: 0 upper, 0 lower
        assert_eq!(by_entry["f_j16_tail"].worst_upper_csa_frames, 0);
        assert_eq!(by_entry["f_j16_tail"].worst_lower_csa_frames, 0);
        assert_eq!(by_entry["f_j16_tail"].worst_csa_frames, 0);
        assert_eq!(by_entry["f_j16_tail"].worst_stack_bytes, 32);
    }

    #[test]
    fn test_tricore_and_rh850_dynamic_stack_detection_and_override() {
        // TriCore dynamic encodings
        let tc_mov_a10_d4: u16 = 0x0060 | (10 << 8) | (4 << 12);
        let tc_mov_aa_fp: u16 = 0x0040 | (14 << 8) | (10 << 12);
        let tc_sub_a32_sp: u32 = 0x01 | (10 << 8) | (4 << 12) | (0x02 << 20) | (10 << 28);
        assert!(detect_tricore_dynamic_stack(&tc_mov_a10_d4.to_le_bytes()));
        assert!(detect_tricore_dynamic_stack(&tc_mov_aa_fp.to_le_bytes()));
        assert!(detect_tricore_dynamic_stack(&tc_sub_a32_sp.to_le_bytes()));
        assert!(!detect_tricore_dynamic_stack(&[0x20, 32, 0x00, 0x90]));

        // RH850 dynamic encodings
        let rh_sub_r6_r3: u16 = (3 << 11) | (0b001101 << 5) | 6;
        let rh_mov_r3_r29: u16 = (29 << 11) | (0b000000 << 5) | 3;
        let rh_mov_r6_r3: u16 = (3 << 11) | (0b000000 << 5) | 6;
        assert!(detect_rh850_dynamic_stack(&rh_sub_r6_r3.to_le_bytes()));
        assert!(detect_rh850_dynamic_stack(&rh_mov_r3_r29.to_le_bytes()));
        assert!(detect_rh850_dynamic_stack(&rh_mov_r6_r3.to_le_bytes()));
        let rh_static_addi: [u8; 4] = [
            ((3u16 << 11) | (0b110000 << 5) | 3).to_le_bytes()[0],
            ((3u16 << 11) | (0b110000 << 5) | 3).to_le_bytes()[1],
            ((-32i16) as u16).to_le_bytes()[0],
            ((-32i16) as u16).to_le_bytes()[1],
        ];
        assert!(!detect_rh850_dynamic_stack(&rh_static_addi));

        // End-to-end TriCore ELF: dynamic function with .stack_sizes still classified Dynamic
        let mut eb = ElfBuilder::new(EM_TRICORE);
        let mut vla_code = Vec::new();
        vla_code.extend_from_slice(&tc_mov_aa_fp.to_le_bytes());
        vla_code.extend_from_slice(&[0x20, 16]);
        vla_code.extend_from_slice(&tc_mov_a10_d4.to_le_bytes());
        vla_code.extend_from_slice(&[0x00, 0x90]);
        let vla_addr = eb.add_func("vla_fn", &vla_code);
        eb.add_stack_size(vla_addr, 16);
        let elf = eb.build();

        let cfg = AnalyzerConfig {
            entries: vec!["vla_fn".into()],
            strict: true,
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert_eq!(report.functions["vla_fn"].stack_size_source, StackSizeSource::Dynamic);
        assert_eq!(report.dynamic_stack_functions, vec!["vla_fn"]);
        assert!(report.entries[0].has_dynamic_stack);
        assert!(!report.strict_passed());

        // Override clears dynamic finding
        let mut cfg_override = cfg;
        cfg_override.stack_overrides.insert("vla_fn".into(), 256);
        let report_ok = analyze_elf_with_config(&elf, &cfg_override).unwrap();
        assert_eq!(report_ok.functions["vla_fn"].stack_size_source, StackSizeSource::Override);
        assert_eq!(report_ok.entries[0].worst_stack_bytes, 256);
        assert!(report_ok.dynamic_stack_functions.is_empty());
        assert!(report_ok.strict_passed());
    }

    #[test]
    fn test_strict_unknown_reachable_vs_unreachable_and_override() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        let unk_addr = eb.add_func("vendor_asm", &[0x00, 0x90]); // Unknown
        let mut main_code = vec![0x20, 16];
        main_code.extend_from_slice(&encode_tc_rel24(0x6D, 0x1004, unk_addr));
        main_code.extend_from_slice(&[0x00, 0x90]);
        eb.add_func("rust_main", &main_code);
        eb.add_func("dead_asm", &[0x00, 0x90]); // Unreachable Unknown
        let elf = eb.build();

        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".into()],
            strict: true,
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert_eq!(report.unknown_frame_functions, vec!["vendor_asm"]);
        assert!(report.entries[0].has_unknown_frame);
        assert!(!report.strict_passed());

        let mut cfg_ok = cfg;
        cfg_ok.stack_overrides.insert("vendor_asm".into(), 48);
        let report_ok = analyze_elf_with_config(&elf, &cfg_ok).unwrap();
        assert!(report_ok.unknown_frame_functions.is_empty());
        assert_eq!(report_ok.entries[0].worst_stack_bytes, 64);
        assert!(report_ok.strict_passed());
    }

    #[test]
    fn test_elf_budgets_from_sections_symbols_and_cli_overrides() {
        // 1. TriCore ELF with .stack (16384 B) and .csa (8192 B = 128 frames)
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
        eb.stack_sec_size = Some(16384);
        eb.csa_sec_size = Some(8192);
        let elf = eb.build();

        let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
        assert_eq!(report.elf_stack_budget_bytes, Some(16384));
        assert_eq!(report.elf_csa_budget_frames, Some(128));
        assert_eq!(report.effective_max_stack_bytes, Some(16384));
        assert_eq!(report.effective_max_csa_frames, Some(128));
        assert!(report.budget_passed());

        // CLI override takes precedence
        let cfg_override = AnalyzerConfig {
            max_stack: Some(32),
            max_csa: Some(4),
            ..AnalyzerConfig::default()
        };
        let report_ov = analyze_elf_with_config(&elf, &cfg_override).unwrap();
        assert_eq!(report_ov.effective_max_stack_bytes, Some(32));
        assert_eq!(report_ov.effective_max_csa_frames, Some(4));
        assert!(!report_ov.budget_passed());

        // 2. Fallback to __STACK_BEGIN/__STACK_END and __CSA_BEGIN/__CSA_END symbols
        let mut eb_sym = ElfBuilder::new(EM_TRICORE);
        eb_sym.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
        eb_sym.add_abs_sym("__STACK_END", 0x7000_2000);
        eb_sym.add_abs_sym("__STACK_BEGIN", 0x7000_6000); // 16K descending stack
        eb_sym.add_abs_sym("__CSA_BEGIN", 0x7000_0000);
        eb_sym.add_abs_sym("__CSA_END", 0x7000_1000); // 4K = 64 CSA frames
        let report_sym = analyze_elf_with_config(&eb_sym.build(), &AnalyzerConfig::default()).unwrap();
        assert_eq!(report_sym.elf_stack_budget_bytes, Some(16384));
        assert_eq!(report_sym.elf_csa_budget_frames, Some(64));

        // 3. RH850 ELF with .stack only (no CSA)
        let mut eb_rh = ElfBuilder::new(EM_V800);
        let add16: u16 = (3 << 11) | (0b010010 << 5) | ((-12i32 & 0x1F) as u16);
        let mut rh_code = Vec::new();
        rh_code.extend_from_slice(&add16.to_le_bytes());
        rh_code.extend_from_slice(&0x007Fu16.to_le_bytes());
        eb_rh.add_func("rust_main", &rh_code);
        eb_rh.stack_sec_size = Some(16384);
        let report_rh = analyze_elf_with_config(&eb_rh.build(), &AnalyzerConfig::default()).unwrap();
        assert_eq!(report_rh.elf_stack_budget_bytes, Some(16384));
        assert_eq!(report_rh.elf_csa_budget_frames, None);
    }

    #[test]
    fn test_call_site_indirect_bindings_precision() {
        // dispatch:
        //   0x00: sub.a a10, 16 (2 B)
        //   0x02: calli a3      (4 B, Call -> 1 upper CSA)
        //   0x06: ji a4         (2 B, TailJump -> 0 CSA)
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func(
            "dispatch",
            &[0x20, 16, 0x2D, 0x03, 0x00, 0x00, 0xDC, 0x04],
        );
        eb.add_func("cb_call", &[0x20, 32, 0x00, 0x90]);
        eb.add_func("cb_tail", &[0x20, 80, 0x00, 0x90]);
        let elf = eb.build();

        // Partial site binding leaves offset 0x6 unresolved
        let mut cfg_partial = AnalyzerConfig {
            entries: vec!["dispatch".into()],
            strict: true,
            ..AnalyzerConfig::default()
        };
        cfg_partial
            .indirect_calls
            .insert("dispatch@0x2".into(), BTreeSet::from(["cb_call".into()]));
        let rep_partial = analyze_elf_with_config(&elf, &cfg_partial).unwrap();
        assert_eq!(rep_partial.unresolved_indirect_callers, vec!["dispatch"]);
        assert!(!rep_partial.strict_passed());

        // Full site binding resolves both sites with distinct CSA costs
        let mut cfg_full = cfg_partial;
        cfg_full
            .indirect_calls
            .insert("dispatch@6".into(), BTreeSet::from(["cb_tail".into()]));
        let rep_full = analyze_elf_with_config(&elf, &cfg_full).unwrap();
        assert!(rep_full.unresolved_indirect_callers.is_empty());
        assert!(rep_full.strict_passed());
        // Worst stack path goes through cb_tail (16 + 80 = 96 B), worst CSA is 1 upper via calli at 0x2
        assert_eq!(rep_full.entries[0].worst_stack_bytes, 96);
        assert_eq!(rep_full.entries[0].worst_upper_csa_frames, 1);
        assert_eq!(rep_full.entries[0].worst_lower_csa_frames, 0);
    }

    #[test]
    fn test_csv_and_sarif_deterministic_audit_outputs() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
        eb.add_func("isr_hi", &[0x20, 48, 0x00, 0x90]);
        eb.stack_sec_size = Some(96); // system total = 64 + 48 = 112 > 96
        eb.csa_sec_size = Some(128); // 2 frames
        let elf = eb.build();

        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".into()],
            isrs: vec![IsrSpec {
                symbol: "isr_hi".into(),
                priority: 5,
            }],
            strict: true,
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();

        let csv1 = render_csv(&report);
        let csv2 = render_csv(&report);
        assert_eq!(csv1, csv2);
        assert!(csv1.contains("entry,rust_main,"));
        assert!(csv1.contains("isr_level,isr_hi,5,"));
        assert!(csv1.contains("system,system_total,,,112,1,,,96,2,,false,false,false,false,fail,"));

        let sarif1 = render_sarif(&report, Some("build/app.elf"));
        let sarif2 = render_sarif(&report, Some("build/app.elf"));
        assert_eq!(sarif1, sarif2);
        // Validate SARIF is syntactically valid JSON using our zero-dep parser
        let mut parser = JsonParser {
            bytes: sarif1.as_bytes(),
            pos: 0,
            depth: 0,
        };
        let val = parser.parse_val().expect("SARIF must be valid JSON");
        assert!(matches!(val, JsonVal::Obj(_)));
        assert!(sarif1.contains("\"version\": \"2.1.0\""));
        assert!(sarif1.contains("RUSTAUTO-STACK-005"));
        assert!(sarif1.contains("RUSTAUTO-STACK-007"));
        assert!(sarif1.contains("isr_hi"));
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
                direct_calls: BTreeSet::from([CallEdge {
                    target: ctrl.to_string(),
                    kind: CallEdgeKind::Call,
                }]),
                indirect_calls: 1,
                indirect_call_sites: Vec::new(),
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
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );

        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: EM_TRICORE,
            functions,
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            entries: Vec::new(),
            isrs: Vec::new(),
            isr_preemption_levels: Vec::new(),
            system_worst_stack_bytes: 0,
            system_worst_csa_frames: 0,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: None,
            effective_max_csa_frames: None,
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
        assert!(dot.contains(&format!("  \"{esc_ctrl}\" [label=\"{esc_ctrl}\\n16 B\"];\n")));
        // No raw control characters (other than structural '\n' line terminators).
        assert!(
            dot.bytes()
                .all(|b| b == b'\n' || !(b < 0x20 || b == 0x7f))
        );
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
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );

        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: EM_TRICORE,
            functions,
            recursive_sccs: vec![vec![sym.to_string()]],
            unresolved_indirect_callers: vec![sym.to_string()],
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            entries: vec![EntryReport {
                entry: sym.to_string(),
                worst_stack_bytes: 24,
                worst_csa_frames: 0,
                worst_upper_csa_frames: 0,
                worst_lower_csa_frames: 0,
                critical_chain: vec![sym.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isrs: vec![IsrReport {
                symbol: sym.to_string(),
                priority: 1,
                worst_stack_bytes: 24,
                worst_csa_frames: 1,
                worst_upper_csa_frames: 1,
                worst_lower_csa_frames: 0,
                critical_chain: vec![sym.to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isr_preemption_levels: vec![IsrLevelReport {
                priority: 1,
                max_stack_bytes: 24,
                max_csa_frames: 1,
                worst_isr: sym.to_string(),
            }],
            system_worst_stack_bytes: 48,
            system_worst_csa_frames: 1,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: None,
            effective_max_csa_frames: None,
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
        assert!(err.contains("'disptch' (in indirect_calls caller)"), "err={err}");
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
        assert!(err_missing_colon.contains("line 3"), "err={err_missing_colon}");
        assert!(
            err_missing_colon.contains("missing ':'"),
            "err={err_missing_colon}"
        );

        let err_empty_caller = parse_indirect_bounds("a: b\n   : cb_a\n").unwrap_err();
        assert!(err_empty_caller.contains("line 2"), "err={err_empty_caller}");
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
