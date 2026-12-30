//! Zero-dependency static worst-case stack-usage and call-graph analyzer for
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects/executables.

pub use rustauto_targets::json::MAX_JSON_DEPTH;
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

pub use rustauto_elf::{EM_TRICORE, EM_V800};
use rustauto_elf::{
    ET_REL, Elf32Shdr, Elf32Sym, SHF_EXECINSTR, SHT_PROGBITS, SHT_RELA, STT_FUNC, parse_elf32,
    parse_elf32_sections, parse_elf32_symbols, read_u32_le,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorTableKind {
    Trap,
    Interrupt,
    HypervisorTrap,
}

impl VectorTableKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trap => "trap",
            Self::Interrupt => "interrupt",
            Self::HypervisorTrap => "hv_trap",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrapReport {
    pub symbol: String,
    pub table_kind: VectorTableKind,
    pub trap_class: u32,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoreConfig {
    pub entries: Vec<String>,
    pub isrs: Vec<IsrSpec>,
    pub ustack_budget_bytes: Option<u64>,
    pub istack_budget_bytes: Option<u64>,
    pub csa_budget_frames: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreReport {
    pub core_id: u8,
    pub name: String,
    pub entries: Vec<String>,
    pub isrs: Vec<String>,
    pub traps: Vec<String>,
    pub isr_preemption_levels: Vec<IsrLevelReport>,
    pub worst_ustack_bytes: u64,
    pub worst_istack_bytes: u64,
    pub worst_isr_stack_bytes: u64,
    pub worst_trap_stack_bytes: u64,
    pub worst_user_csa_frames: u64,
    pub worst_isr_csa_frames: u64,
    pub worst_trap_csa_frames: u64,
    pub worst_csa_frames: u64,
    pub elf_ustack_budget_bytes: Option<u64>,
    pub elf_istack_budget_bytes: Option<u64>,
    pub elf_csa_budget_frames: Option<u64>,
    pub effective_ustack_budget_bytes: Option<u64>,
    pub effective_istack_budget_bytes: Option<u64>,
    pub effective_csa_budget_frames: Option<u64>,
}

impl CoreReport {
    pub fn ustack_passed(&self) -> bool {
        self.effective_ustack_budget_bytes
            .is_none_or(|limit| self.worst_ustack_bytes <= limit)
    }

    pub fn istack_passed(&self) -> bool {
        self.effective_istack_budget_bytes
            .is_none_or(|limit| self.worst_istack_bytes <= limit)
    }

    pub fn csa_passed(&self) -> bool {
        self.effective_csa_budget_frames
            .is_none_or(|limit| self.worst_csa_frames <= limit)
    }

    pub fn budget_passed(&self) -> bool {
        self.ustack_passed() && self.istack_passed() && self.csa_passed()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnalyzerConfig {
    pub entries: Vec<String>,
    pub isrs: Vec<IsrSpec>,
    pub indirect_calls: BTreeMap<String, BTreeSet<String>>,
    pub stack_overrides: BTreeMap<String, u64>,
    pub recursion_bounds: BTreeMap<String, u32>,
    pub isr_cores: BTreeMap<String, Vec<u8>>,
    pub cores: BTreeMap<u8, CoreConfig>,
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
    pub traps: Vec<TrapReport>,
    pub cores: Vec<CoreReport>,
    pub diagnostics: Vec<String>,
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
        if !self.cores.is_empty() {
            return self.cores.iter().all(CoreReport::budget_passed);
        }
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

fn section_slice<'a>(bytes: &'a [u8], off: u32, size: u32, err: &str) -> Result<&'a [u8], String> {
    let start = off as usize;
    let end = start
        .checked_add(size as usize)
        .ok_or_else(|| err.to_string())?;
    bytes.get(start..end).ok_or_else(|| err.to_string())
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
    for (caller_key, callees) in &cfg.indirect_calls {
        let (caller_name, _site_offset) = resolve_indirect_key(caller_key, funcs);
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
    for sym in cfg.recursion_bounds.keys() {
        if !funcs.contains_key(sym) {
            missing.push((sym.clone(), "recursion_bounds".to_string()));
        }
    }
    for sym in cfg.isr_cores.keys() {
        if !funcs.contains_key(sym) {
            missing.push((sym.clone(), "isr_cores".to_string()));
        }
    }
    for (&core_id, core_cfg) in &cfg.cores {
        for entry in &core_cfg.entries {
            if !funcs.contains_key(entry) {
                missing.push((entry.clone(), format!("cores.cpu{core_id}.entries")));
            }
        }
        for isr in &core_cfg.isrs {
            if !funcs.contains_key(&isr.symbol) {
                missing.push((
                    isr.symbol.clone(),
                    format!("cores.cpu{core_id}.isrs (priority {})", isr.priority),
                ));
            }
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

const SHF_WRITE: u32 = 0x1;
const SHF_ALLOC: u32 = 0x2;
const STT_SECTION: u8 = 3;

/// Return the byte length (2, 4, or 6) of the RH850 instruction at `off`
/// (assuming `PREPARE32` and 32-bit `jarl`/`jr` forms were checked first when needed).
fn rh850_insn_len(code: &[u8], off: usize) -> usize {
    if off + 2 > code.len() {
        return 2;
    }
    let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
    let hi_bits = (hw0 & 0x07E0) >> 5;
    let is_disp23_48 = off + 4 <= code.len()
        && ((hw0 & 0xFFE0) == 0x07A0 || (hw0 & 0xFFE0) == 0x0780)
        && (u16::from_le_bytes([code[off + 2], code[off + 3]]) & 1) == 1;
    let is_48 = (hw0 & 0xFFE0) == 0x0620
        || (hw0 & 0x07FF) == 0x02E0
        || ((hw0 & 0x07C0) == 0x0600 && (hw0 & 0x1F) != 0)
        || is_disp23_48;
    if is_48 && off + 6 <= code.len() {
        6
    } else if (hi_bits >= 0x30 || (hw0 & 0x0780) == 0x0780) && off + 4 <= code.len() {
        4
    } else {
        2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegProv {
    Unknown,
    Const(u32),
    /// Index scaled by 4 bytes (`shl 2, rN` on RH850).
    Scaled4,
    /// Address of a candidate jump table in `.rodata` (indexed by `addsc.a ..., 2` or scaled add).
    TablePtr(u32),
    /// Target loaded from `TablePtr(vaddr)` entry.
    TableEntry(u32),
}

fn read_rodata_u32(rodata: &[(u32, &[u8])], vaddr: u32) -> Option<u32> {
    if (vaddr & 3) != 0 {
        return None;
    }
    for &(sec_addr, data) in rodata {
        let sec_end = sec_addr.checked_add(data.len() as u32)?;
        if vaddr >= sec_addr && vaddr.checked_add(4).is_some_and(|e| e <= sec_end) {
            let off = (vaddr - sec_addr) as usize;
            let bytes = data.get(off..off + 4)?;
            return Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        }
    }
    None
}

/// Return `true` only when `table_vaddr` points to a read-only, 4-byte-aligned
/// jump table whose entries stay strictly inside `(func_start, func_end)` and
/// do not point to another function entry in `addr_to_func` (fail closed).
fn is_intra_function_jump_table(
    rodata: &[(u32, &[u8])],
    table_vaddr: u32,
    func_start: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
) -> bool {
    if rodata.is_empty() || (table_vaddr & 3) != 0 || func_end <= func_start {
        return false;
    }
    let Some(first) = read_rodata_u32(rodata, table_vaddr) else {
        return false;
    };
    if first <= func_start || first >= func_end || (first & 1) != 0 {
        return false;
    }
    if addr_to_func.contains_key(&first) {
        return false;
    }
    for i in 1u32..64 {
        let Some(entry_addr) = table_vaddr.checked_add(i * 4) else {
            break;
        };
        let Some(target) = read_rodata_u32(rodata, entry_addr) else {
            break;
        };
        if target > func_start && target < func_end && (target & 1) == 0 {
            if addr_to_func.contains_key(&target) {
                return false;
            }
            continue;
        }
        // Fail closed if the adjacent table word targets another function entry.
        if addr_to_func.contains_key(&target) {
            return false;
        }
        break;
    }
    true
}

fn decode_tricore_bol_off(insn: u32) -> i64 {
    let lo = (insn >> 16) & 0x3F;
    let mid = (insn >> 28) & 0x0F;
    let hi = (insn >> 22) & 0x3F;
    sext(lo | (mid << 6) | (hi << 10), 16)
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
    decode_tricore_calls_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        &[],
        direct_out,
        indirect_sites_out,
        has_svlcx,
    );
}

/// Like [`decode_tricore_calls`], also suppressing `ji aN` sites proven to
/// load from an intra-function read-only switch jump table.
#[allow(clippy::too_many_arguments)]
pub fn decode_tricore_calls_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
    has_svlcx: &mut bool,
) {
    let mut dreg = [RegProv::Unknown; 16];
    let mut areg = [RegProv::Unknown; 16];
    let clear_caller_saved = |d: &mut [RegProv; 16], a: &mut [RegProv; 16]| {
        for r in [0usize, 1, 2, 3, 4, 5, 6, 7] {
            d[r] = RegProv::Unknown;
        }
        for r in [2usize, 3, 4, 5, 6, 7] {
            a[r] = RegProv::Unknown;
        }
    };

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
                    let reg = ((hw >> 8) & 0xF) as usize;
                    let is_switch_jt = matches!(
                        areg[reg],
                        RegProv::TableEntry(tbl)
                            if is_intra_function_jump_table(
                                rodata, tbl, base_addr, func_end, addr_to_func
                            )
                    );
                    if reg != 11 && !is_switch_jt {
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
                0x60 => {
                    // mov.a aN, dM (16-bit)
                    let dst = ((hw >> 8) & 0xF) as usize;
                    let src = ((hw >> 12) & 0xF) as usize;
                    areg[dst] = dreg[src];
                }
                0x54 => {
                    // ld.w dN, [aM] (16-bit)
                    let dst = ((hw >> 8) & 0xF) as usize;
                    let base = ((hw >> 12) & 0xF) as usize;
                    dreg[dst] = match areg[base] {
                        RegProv::TablePtr(tbl) => RegProv::TableEntry(tbl),
                        _ => RegProv::Unknown,
                    };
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
                    if b0 != 0x1D {
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0xED | 0x9D => {
                    // CALLA32 (0xED -> Call) / JA32 (0x9D -> TailJump) — 24-bit absolute segmented target
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    let is_call = b0 == 0xED;
                    if (is_call || target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind: if is_call {
                                CallEdgeKind::Call
                            } else {
                                CallEdgeKind::TailJump
                            },
                        });
                    }
                    if is_call {
                        clear_caller_saved(&mut dreg, &mut areg);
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
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0x0D => {
                    // SVLCX: op1=0x0D, op2 (bits 27-22) = 0x08
                    if ((insn >> 22) & 0x3F) == 0x08 {
                        *has_svlcx = true;
                    }
                }
                0x7B => {
                    // movh dN, imm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let imm16 = (insn >> 12) & 0xFFFF;
                    dreg[rd] = RegProv::Const(imm16 << 16);
                }
                0x1B => {
                    // addi dN, dM, simm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs1 = ((insn >> 8) & 0xF) as usize;
                    let simm = sext((insn >> 12) & 0xFFFF, 16);
                    dreg[rd] = match dreg[rs1] {
                        RegProv::Const(v) => RegProv::Const((v as i64 + simm) as u32),
                        _ => RegProv::Unknown,
                    };
                }
                0x91 => {
                    // movh.a aN, imm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let imm16 = (insn >> 12) & 0xFFFF;
                    areg[rd] = RegProv::Const(imm16 << 16);
                }
                0xD9 => {
                    // lea aN, [aM]simm16
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    areg[rd] = match areg[rs1] {
                        RegProv::Const(v) => RegProv::Const((v as i64 + disp) as u32),
                        _ => RegProv::Unknown,
                    };
                }
                0x01 => {
                    // addsc.a aN, aM, dK, shift (op1=0x01, op2=0x60)
                    let op2 = (insn >> 20) & 0xFF;
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs2_a = ((insn >> 12) & 0xF) as usize;
                    let shift = (insn >> 16) & 0x3;
                    if op2 == 0x60 && shift == 2 {
                        areg[rd] = match areg[rs2_a] {
                            RegProv::Const(v) => RegProv::TablePtr(v),
                            RegProv::TablePtr(v) => RegProv::TablePtr(v),
                            _ => RegProv::Unknown,
                        };
                    }
                }
                0x19 => {
                    // ld.w dN, [aM]simm16 (BOL)
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    dreg[rd] = match areg[rs1] {
                        RegProv::TablePtr(tbl) if disp == 0 => RegProv::TableEntry(tbl),
                        _ => RegProv::Unknown,
                    };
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
    decode_rh850_calls_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        &[],
        direct_out,
        indirect_sites_out,
    );
}

/// Like [`decode_rh850_calls`], also suppressing `jmp [rN]` sites proven to
/// load from an intra-function read-only switch jump table.
pub fn decode_rh850_calls_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
) {
    let mut reg = [RegProv::Unknown; 32];
    reg[0] = RegProv::Const(0);
    let clear_regs = |r: &mut [RegProv; 32]| {
        r.fill(RegProv::Unknown);
        r[0] = RegProv::Const(0);
    };
    let mut off = 0usize;
    while off < code.len() {
        if off + 2 > code.len() {
            break;
        }
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        let pc = base_addr.wrapping_add(off as u32);

        // 16-bit jmp [reg1]: 0000_0000_011r_rrrr (lp=r31 is normal return)
        if (hw0 & 0xFFE0) == 0x0060 {
            let reg1 = (hw0 & 0x1F) as usize;
            let is_switch_jt = matches!(
                reg[reg1],
                RegProv::TableEntry(tbl)
                    if is_intra_function_jump_table(
                        rodata, tbl, base_addr, func_end, addr_to_func
                    )
            );
            if reg1 != 31 && !is_switch_jt {
                indirect_sites_out.push(IndirectCallSite {
                    offset: off as u32,
                    kind: CallEdgeKind::TailJump,
                    bound_callees: BTreeSet::new(),
                });
            }
            off += 2;
            continue;
        }

        // 48-bit mov imm32, reg1: hw0 = 0x0620 | reg1, followed by imm32
        if (hw0 & 0xFFE0) == 0x0620 && off + 6 <= code.len() {
            let reg1 = (hw0 & 0x1F) as usize;
            let imm32 =
                u32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]]);
            if reg1 != 0 {
                reg[reg1] = RegProv::Const(imm32);
            }
            off += 6;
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
            if reg2 != 0 {
                clear_regs(&mut reg);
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
            if reg2 != 0 {
                clear_regs(&mut reg);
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
                clear_regs(&mut reg);
                off += 4;
                continue;
            }
        }

        // Track 32-bit RH850 provenance instructions for switch jump tables.
        let op6 = (hw0 >> 5) & 0x3F;
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let r1 = (hw0 & 0x1F) as usize;
            let r2 = ((hw0 >> 11) & 0x1F) as usize;
            match op6 {
                // MOVHI32_ri: movhi imm16, reg1, reg2
                0b110010 => {
                    if r2 != 0 {
                        let hi = u32::from(hw1) << 16;
                        reg[r2] = match reg[r1] {
                            RegProv::Const(v) => RegProv::Const(v.wrapping_add(hi)),
                            _ => RegProv::Unknown,
                        };
                    }
                    off += 4;
                    continue;
                }
                // MOVEA32_ri: movea simm16, reg1, reg2
                0b110001 => {
                    if r2 != 0 {
                        let simm = (hw1 as i16) as i64;
                        reg[r2] = match reg[r1] {
                            RegProv::Const(v) => RegProv::Const((v as i64 + simm) as u32),
                            _ => RegProv::Unknown,
                        };
                    }
                    off += 4;
                    continue;
                }
                // LD32_w (disp16 bit0 == 1) / LD32_h (disp16 bit0 == 0)
                0b111001 => {
                    if r2 != 0 {
                        let is_word = (hw1 & 1) == 1;
                        let disp = ((hw1 as i16) & !1) as i64;
                        reg[r2] = if is_word && disp == 0 {
                            match reg[r1] {
                                RegProv::TablePtr(tbl) => RegProv::TableEntry(tbl),
                                _ => RegProv::Unknown,
                            }
                        } else {
                            RegProv::Unknown
                        };
                    }
                    off += 4;
                    continue;
                }
                // ADDI32_ri, LD32_b, LD32_hu: invalidate destination register.
                0b110000 | 0b111000 | 0b111111 => {
                    if r2 != 0 {
                        reg[r2] = RegProv::Unknown;
                    }
                    off += 4;
                    continue;
                }
                _ => {}
            }
        }

        // Track 16-bit RH850 provenance instructions for switch jump tables.
        let r1 = (hw0 & 0x1F) as usize;
        let r2 = ((hw0 >> 11) & 0x1F) as usize;
        match op6 {
            // MOV16_rr: mov reg1, reg2
            0b000000 => {
                if r2 != 0 {
                    reg[r2] = reg[r1];
                }
            }
            // SHL16_ri: shl imm5, reg2
            0b010110 => {
                if r2 != 0 {
                    reg[r2] = if r1 == 2 {
                        RegProv::Scaled4
                    } else {
                        RegProv::Unknown
                    };
                }
            }
            // ADD16_rr: add reg1, reg2
            0b001110 => {
                if r2 != 0 {
                    reg[r2] = match (reg[r2], reg[r1]) {
                        (RegProv::Const(tbl), RegProv::Scaled4)
                        | (RegProv::Scaled4, RegProv::Const(tbl))
                        | (RegProv::TablePtr(tbl), _) => RegProv::TablePtr(tbl),
                        _ => RegProv::Unknown,
                    };
                }
            }
            // SUBR16_rr, SUB16_rr, MOV16_ri, ADD16_ri: invalidate reg2.
            0b001100 | 0b001101 | 0b010000 | 0b010010 if r2 != 0 => {
                reg[r2] = RegProv::Unknown;
            }
            _ => {}
        }

        // Advance conservatively by instruction width (2, 4, or 6 bytes).
        off += rh850_insn_len(code, off);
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
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160) || (hw0 & 0x07C0) == 0x0780 {
                off += rh850_insn_len(code, off);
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
            let len = rh850_insn_len(code, off);
            if len > 2 {
                off += len;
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

#[derive(Clone, Copy)]
struct WorstMemo {
    stack_bytes: u64,
    upper_csa: u64,
    lower_csa: u64,
    best_callee: Option<usize>,
    has_cycle: bool,
    unresolved_indirect: bool,
    has_unknown_frame: bool,
    has_dynamic_stack: bool,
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

struct SccPartition {
    /// Maps each node ID `0..n` to its SCC index `0..sccs.len()`.
    node_scc: Vec<usize>,
    /// Member node IDs for each SCC, in Tarjan reverse topological order (sinks first).
    sccs: Vec<Vec<usize>>,
    /// Whether each SCC contains a cycle (`len > 1` or a self-loop).
    is_cyclic: Vec<bool>,
    /// Sorted symbol names for each cyclic SCC (for `AnalysisReport::recursive_sccs`).
    recursive_sccs: Vec<Vec<String>>,
}

struct NodeAccum {
    best_child_stack: u64,
    best_child_stack_csa: u64,
    best_child_upper_csa: u64,
    best_child_lower_csa: u64,
    best_callee: Option<usize>,
    has_cycle: bool,
    unresolved: bool,
    has_unknown: bool,
    has_dynamic: bool,
}

impl NodeAccum {
    fn new(graph: &CallGraph<'_>, node_id: usize, is_tricore: bool) -> Self {
        let (best_child_upper_csa, best_child_lower_csa) = if is_tricore {
            let u = graph.unbound_indirect_csa[node_id];
            let e = graph.external_edge_csa[node_id];
            if e.0 + e.1 > u.0 + u.1 { e } else { u }
        } else {
            (0, 0)
        };
        Self {
            best_child_stack: 0,
            best_child_stack_csa: 0,
            best_child_upper_csa,
            best_child_lower_csa,
            best_callee: None,
            has_cycle: false,
            unresolved: graph.has_unresolved_indirect[node_id],
            has_unknown: graph.has_unknown_frame[node_id],
            has_dynamic: graph.has_dynamic_stack[node_id],
        }
    }

    fn apply_self_loop(&mut self, kind: CallEdgeKind, is_tricore: bool) {
        let (edge_upper, edge_lower) = if is_tricore {
            kind.tricore_csa_cost()
        } else {
            (0, 0)
        };
        self.has_cycle = true;
        if edge_upper + edge_lower > self.best_child_upper_csa + self.best_child_lower_csa {
            self.best_child_upper_csa = edge_upper;
            self.best_child_lower_csa = edge_lower;
        }
    }

    fn apply_child(
        &mut self,
        callee_id: usize,
        kind: CallEdgeKind,
        child: WorstMemo,
        is_tricore: bool,
        name: &str,
    ) -> Result<(), String> {
        let (edge_upper, edge_lower) = if is_tricore {
            kind.tricore_csa_cost()
        } else {
            (0, 0)
        };
        self.has_cycle |= child.has_cycle;
        self.unresolved |= child.unresolved_indirect;
        self.has_unknown |= child.has_unknown_frame;
        self.has_dynamic |= child.has_dynamic_stack;

        let path_upper = edge_upper
            .checked_add(child.upper_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_lower = edge_lower
            .checked_add(child.lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        let path_csa = path_upper
            .checked_add(path_lower)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;

        if path_csa > self.best_child_upper_csa + self.best_child_lower_csa {
            self.best_child_upper_csa = path_upper;
            self.best_child_lower_csa = path_lower;
        }
        if child.stack_bytes > self.best_child_stack
            || (child.stack_bytes == self.best_child_stack && path_csa > self.best_child_stack_csa)
        {
            self.best_child_stack = child.stack_bytes;
            self.best_child_stack_csa = path_csa;
            self.best_callee = Some(callee_id);
        }
        Ok(())
    }

    fn finish(
        self,
        graph: &CallGraph<'_>,
        node_id: usize,
        is_tricore: bool,
    ) -> Result<WorstMemo, String> {
        let name = graph.names[node_id];
        let self_lower_csa = if is_tricore && graph.has_svlcx[node_id] {
            1u64
        } else {
            0u64
        };
        let total_stack = graph.frame_bytes[node_id]
            .checked_add(self.best_child_stack)
            .ok_or_else(|| format!("stack usage overflow while analyzing '{name}'"))?;
        let total_lower = self_lower_csa
            .checked_add(self.best_child_lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;
        self.best_child_upper_csa
            .checked_add(total_lower)
            .ok_or_else(|| format!("CSA frame count overflow while analyzing '{name}'"))?;

        Ok(WorstMemo {
            stack_bytes: total_stack,
            upper_csa: self.best_child_upper_csa,
            lower_csa: total_lower,
            best_callee: self.best_callee,
            has_cycle: self.has_cycle,
            unresolved_indirect: self.unresolved,
            has_unknown_frame: self.has_unknown,
            has_dynamic_stack: self.has_dynamic,
        })
    }
}

struct CallGraph<'a> {
    names: Vec<&'a str>,
    name_to_id: HashMap<&'a str, usize>,
    frame_bytes: Vec<u64>,
    has_svlcx: Vec<bool>,
    has_unresolved_indirect: Vec<bool>,
    has_unknown_frame: Vec<bool>,
    has_dynamic_stack: Vec<bool>,
    /// Max `(upper, lower)` TriCore CSA cost from unbound indirect call sites.
    unbound_indirect_csa: Vec<(u64, u64)>,
    /// Max `(upper, lower)` TriCore CSA cost from resolved external call edges.
    external_edge_csa: Vec<(u64, u64)>,
    /// Dense internal outgoing edges `(callee_id, kind)`.
    adj: Vec<Vec<(usize, CallEdgeKind)>>,
}

impl<'a> CallGraph<'a> {
    fn from_funcs(funcs: &'a BTreeMap<String, FuncInfo>) -> Self {
        let n = funcs.len();
        let mut names = Vec::with_capacity(n);
        let mut name_to_id = HashMap::with_capacity(n);
        let mut frame_bytes = Vec::with_capacity(n);
        let mut has_svlcx = Vec::with_capacity(n);
        let mut has_unresolved_indirect = Vec::with_capacity(n);
        let mut has_unknown_frame = Vec::with_capacity(n);
        let mut has_dynamic_stack = Vec::with_capacity(n);

        for (id, (name, info)) in funcs.iter().enumerate() {
            names.push(name.as_str());
            name_to_id.insert(name.as_str(), id);
            frame_bytes.push(info.frame_bytes);
            has_svlcx.push(info.has_svlcx);
            has_unresolved_indirect.push(info.has_unresolved_indirect());
            has_unknown_frame.push(info.stack_size_source == StackSizeSource::Unknown);
            has_dynamic_stack.push(info.stack_size_source == StackSizeSource::Dynamic);
        }

        let mut unbound_indirect_csa = vec![(0u64, 0u64); n];
        let mut external_edge_csa = vec![(0u64, 0u64); n];
        let mut adj = Vec::with_capacity(n);

        let bump_max = |slot: &mut (u64, u64), cand: (u64, u64)| {
            if cand.0 + cand.1 > slot.0 + slot.1 {
                *slot = cand;
            }
        };

        for (id, info) in funcs.values().enumerate() {
            let mut callees =
                Vec::with_capacity(info.direct_calls.len() + info.bound_indirect_callees.len());
            for edge in &info.direct_calls {
                if let Some(&callee_id) = name_to_id.get(edge.target.as_str()) {
                    callees.push((callee_id, edge.kind));
                } else {
                    bump_max(&mut external_edge_csa[id], edge.kind.tricore_csa_cost());
                }
            }
            if !info.indirect_call_sites.is_empty() {
                for site in &info.indirect_call_sites {
                    if site.bound_callees.is_empty() {
                        bump_max(&mut unbound_indirect_csa[id], site.kind.tricore_csa_cost());
                    } else {
                        for callee in &site.bound_callees {
                            if let Some(&callee_id) = name_to_id.get(callee.as_str()) {
                                callees.push((callee_id, site.kind));
                            } else {
                                bump_max(&mut external_edge_csa[id], site.kind.tricore_csa_cost());
                            }
                        }
                    }
                }
            } else if info.indirect_calls > 0 || !info.bound_indirect_callees.is_empty() {
                if info.bound_indirect_callees.is_empty() {
                    bump_max(&mut unbound_indirect_csa[id], (1, 0));
                } else {
                    for callee in &info.bound_indirect_callees {
                        if let Some(&callee_id) = name_to_id.get(callee.as_str()) {
                            callees.push((callee_id, CallEdgeKind::Call));
                        } else {
                            bump_max(&mut external_edge_csa[id], (1, 0));
                        }
                    }
                }
            }
            adj.push(callees);
        }

        Self {
            names,
            name_to_id,
            frame_bytes,
            has_svlcx,
            has_unresolved_indirect,
            has_unknown_frame,
            has_dynamic_stack,
            unbound_indirect_csa,
            external_edge_csa,
            adj,
        }
    }

    fn len(&self) -> usize {
        self.names.len()
    }

    #[cfg(test)]
    fn compute_scc_partition(&self) -> SccPartition {
        self.compute_scc_partition_with_bounds(&BTreeMap::new()).0
    }

    fn is_scc_fully_bounded(&self, scc_ids: &[usize], bounds: &[Option<u32>]) -> bool {
        if !scc_ids.iter().any(|&id| bounds[id].is_some()) {
            return false;
        }
        let scc_set: BTreeSet<usize> = scc_ids.iter().copied().collect();
        let unbounded: Vec<usize> = scc_ids
            .iter()
            .copied()
            .filter(|&id| bounds[id].is_none())
            .collect();
        if unbounded.is_empty() {
            return true;
        }
        let mut in_deg: HashMap<usize, usize> = unbounded.iter().map(|&id| (id, 0usize)).collect();
        let mut sub_adj: HashMap<usize, Vec<usize>> = HashMap::new();
        for &u in &unbounded {
            for &(v, _) in &self.adj[u] {
                if scc_set.contains(&v) && bounds[v].is_none() {
                    if v == u {
                        return false;
                    }
                    sub_adj.entry(u).or_default().push(v);
                    if let Some(d) = in_deg.get_mut(&v) {
                        *d += 1;
                    }
                }
            }
        }
        let mut queue: Vec<usize> = in_deg
            .iter()
            .filter_map(|(&u, &d)| (d == 0).then_some(u))
            .collect();
        let mut visited = 0usize;
        while let Some(u) = queue.pop() {
            visited += 1;
            if let Some(neighbors) = sub_adj.get(&u) {
                for &v in neighbors {
                    if let Some(d) = in_deg.get_mut(&v) {
                        *d -= 1;
                        if *d == 0 {
                            queue.push(v);
                        }
                    }
                }
            }
        }
        visited == unbounded.len()
    }

    fn compute_scc_partition_with_bounds(
        &self,
        recursion_bounds: &BTreeMap<String, u32>,
    ) -> (SccPartition, Vec<bool>) {
        let n = self.len();
        let mut bounds = vec![None; n];
        for (sym, &limit) in recursion_bounds {
            if let Some(&id) = self.name_to_id.get(sym.as_str()) {
                bounds[id] = Some(limit);
            }
        }
        let mut in_bounded_scc = vec![false; n];
        let mut index = 0usize;
        let mut indices = vec![None; n];
        let mut low = vec![0usize; n];
        let mut stack = Vec::new();
        let mut on_stack = vec![false; n];
        let mut node_scc = vec![0usize; n];
        let mut sccs = Vec::new();
        let mut is_cyclic = Vec::new();
        let mut recursive_sccs = Vec::new();
        let mut frames: Vec<(usize, usize)> = Vec::new();

        for start in 0..n {
            if indices[start].is_some() {
                continue;
            }
            indices[start] = Some(index);
            low[start] = index;
            index += 1;
            stack.push(start);
            on_stack[start] = true;
            frames.push((start, 0));

            while let Some(&mut (v, ref mut edge_idx)) = frames.last_mut() {
                if *edge_idx < self.adj[v].len() {
                    let (w, _) = self.adj[v][*edge_idx];
                    *edge_idx += 1;
                    if indices[w].is_none() {
                        indices[w] = Some(index);
                        low[w] = index;
                        index += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        frames.push((w, 0));
                    } else if on_stack[w] {
                        let iw = indices[w].unwrap();
                        if iw < low[v] {
                            low[v] = iw;
                        }
                    }
                } else {
                    frames.pop();
                    if low[v] == indices[v].unwrap() {
                        let scc_id = sccs.len();
                        let mut scc_ids = Vec::new();
                        while let Some(w) = stack.pop() {
                            on_stack[w] = false;
                            node_scc[w] = scc_id;
                            scc_ids.push(w);
                            if w == v {
                                break;
                            }
                        }
                        let is_self_loop = scc_ids.len() == 1
                            && self.adj[scc_ids[0]].iter().any(|&(w, _)| w == scc_ids[0]);
                        let cyclic = scc_ids.len() > 1 || is_self_loop;
                        if cyclic {
                            scc_ids.sort_unstable();
                            if self.is_scc_fully_bounded(&scc_ids, &bounds) {
                                for &id in &scc_ids {
                                    in_bounded_scc[id] = true;
                                }
                            } else {
                                recursive_sccs.push(
                                    scc_ids
                                        .iter()
                                        .map(|&id| self.names[id].to_string())
                                        .collect(),
                                );
                            }
                        }
                        sccs.push(scc_ids);
                        is_cyclic.push(cyclic);
                    }
                    if let Some(&(parent, _)) = frames.last()
                        && low[v] < low[parent]
                    {
                        low[parent] = low[v];
                    }
                }
            }
        }
        (
            SccPartition {
                node_scc,
                sccs,
                is_cyclic,
                recursive_sccs,
            },
            in_bounded_scc,
        )
    }

    #[cfg(test)]
    fn find_sccs(&self) -> Vec<Vec<String>> {
        self.compute_scc_partition().recursive_sccs
    }

    fn compute_scc_memo(
        &self,
        scc_id: usize,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
        scratch_rank: &mut Option<Vec<usize>>,
    ) -> Result<(), String> {
        const CYCLE_MEMO: WorstMemo = WorstMemo {
            stack_bytes: 0,
            upper_csa: 0,
            lower_csa: 0,
            best_callee: None,
            has_cycle: true,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        };

        let scc = &partition.sccs[scc_id];
        if !partition.is_cyclic[scc_id] {
            let u = scc[0];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                let child = memo[v].unwrap();
                acc.apply_child(v, kind, child, is_tricore, self.names[u])?;
            }
            memo[u] = Some(acc.finish(self, u, is_tricore)?);
            return Ok(());
        }

        if scc.len() == 1 {
            let u = scc[0];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                if v == u {
                    acc.apply_self_loop(kind, is_tricore);
                } else {
                    let child = memo[v].unwrap();
                    acc.apply_child(v, kind, child, is_tricore, self.names[u])?;
                }
            }
            let mut res = acc.finish(self, u, is_tricore)?;
            res.has_cycle = true;
            memo[u] = Some(res);
            return Ok(());
        }

        // Multi-node cyclic SCC: collapse intra-SCC traversal onto a single
        // O(|V_C| + |E_C|) acyclic pass and propagate diagnostic flags across
        // all member nodes and cross-SCC exits.
        let m = scc.len();
        let rank_buf = scratch_rank.get_or_insert_with(|| vec![usize::MAX; self.len()]);
        let mut scc_unresolved = false;
        let mut scc_unknown = false;
        let mut scc_dynamic = false;
        let mut best_exit: Option<(usize, u64, u64)> = None;

        for (local_idx, &u) in scc.iter().enumerate() {
            rank_buf[u] = local_idx;
            scc_unresolved |= self.has_unresolved_indirect[u];
            scc_unknown |= self.has_unknown_frame[u];
            scc_dynamic |= self.has_dynamic_stack[u];
            for &(v, kind) in &self.adj[u] {
                if partition.node_scc[v] != scc_id {
                    let child = memo[v].unwrap();
                    scc_unresolved |= child.unresolved_indirect;
                    scc_unknown |= child.has_unknown_frame;
                    scc_dynamic |= child.has_dynamic_stack;
                    let (eu, el) = if is_tricore {
                        kind.tricore_csa_cost()
                    } else {
                        (0, 0)
                    };
                    let path_csa = eu
                        .saturating_add(child.upper_csa)
                        .saturating_add(el)
                        .saturating_add(child.lower_csa);
                    let replace = match best_exit {
                        None => true,
                        Some((_, best_stack, best_csa)) => {
                            (child.stack_bytes, path_csa) > (best_stack, best_csa)
                        }
                    };
                    if replace {
                        best_exit = Some((local_idx, child.stack_bytes, path_csa));
                    }
                }
            }
        }

        // Build an acyclic evaluation order over the cyclic SCC:
        // - If the SCC has cross-SCC exits, run an iterative DFS on the
        //   reverse intra-SCC graph from `exit_root` and reverse its
        //   post-order so `exit_root` is evaluated first and every member
        //   node preserves a simple path to the best exit.
        // - Otherwise, run an iterative forward DFS from `scc[0]` and use its
        //   post-order directly.
        let mut eval_order = Vec::with_capacity(m);
        if let Some((exit_local, _, _)) = best_exit {
            let mut rev_adj = vec![Vec::new(); m];
            for (u_local, &u) in scc.iter().enumerate() {
                for &(v, _) in &self.adj[u] {
                    if v != u && partition.node_scc[v] == scc_id {
                        let v_local = rank_buf[v];
                        rev_adj[v_local].push(u_local);
                    }
                }
            }
            let mut visited = vec![false; m];
            let mut dfs_stack = vec![(exit_local, 0usize)];
            visited[exit_local] = true;
            while let Some(&mut (cur, ref mut ei)) = dfs_stack.last_mut() {
                if *ei < rev_adj[cur].len() {
                    let next = rev_adj[cur][*ei];
                    *ei += 1;
                    if !visited[next] {
                        visited[next] = true;
                        dfs_stack.push((next, 0));
                    }
                } else {
                    dfs_stack.pop();
                    eval_order.push(scc[cur]);
                }
            }
            eval_order.reverse();
        } else {
            let mut visited = vec![false; m];
            let mut dfs_stack = vec![(0usize, 0usize)];
            visited[0] = true;
            while let Some(&mut (cur_local, ref mut ei)) = dfs_stack.last_mut() {
                let u = scc[cur_local];
                if *ei < self.adj[u].len() {
                    let (v, _) = self.adj[u][*ei];
                    *ei += 1;
                    if v != u && partition.node_scc[v] == scc_id {
                        let v_local = rank_buf[v];
                        if !visited[v_local] {
                            visited[v_local] = true;
                            dfs_stack.push((v_local, 0));
                        }
                    }
                } else {
                    dfs_stack.pop();
                    eval_order.push(u);
                }
            }
        }

        for (r, &u) in eval_order.iter().enumerate() {
            rank_buf[u] = r;
        }

        let mut dp_result = Ok(());
        for &u in &eval_order {
            let u_rank = rank_buf[u];
            let mut acc = NodeAccum::new(self, u, is_tricore);
            for &(v, kind) in &self.adj[u] {
                if v == u {
                    acc.apply_self_loop(kind, is_tricore);
                } else if partition.node_scc[v] != scc_id || rank_buf[v] < u_rank {
                    let child = memo[v].unwrap();
                    if let Err(err) = acc.apply_child(v, kind, child, is_tricore, self.names[u]) {
                        dp_result = Err(err);
                        break;
                    }
                } else if let Err(err) =
                    acc.apply_child(v, kind, CYCLE_MEMO, is_tricore, self.names[u])
                {
                    dp_result = Err(err);
                    break;
                }
            }
            if dp_result.is_err() {
                break;
            }
            match acc.finish(self, u, is_tricore) {
                Ok(mut res) => {
                    res.has_cycle = true;
                    res.unresolved_indirect = scc_unresolved;
                    res.has_unknown_frame = scc_unknown;
                    res.has_dynamic_stack = scc_dynamic;
                    memo[u] = Some(res);
                }
                Err(err) => {
                    dp_result = Err(err);
                    break;
                }
            }
        }

        for &u in scc {
            rank_buf[u] = usize::MAX;
        }
        dp_result
    }

    fn compute_worst_id(
        &self,
        id: usize,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
    ) -> Result<WorstMemo, String> {
        if let Some(cached) = memo[id] {
            return Ok(cached);
        }

        struct SccFrame {
            scc_id: usize,
            node_idx: usize,
            edge_idx: usize,
        }

        let start_scc = partition.node_scc[id];
        let mut scc_stack = vec![SccFrame {
            scc_id: start_scc,
            node_idx: 0,
            edge_idx: 0,
        }];
        let mut scratch_rank: Option<Vec<usize>> = None;

        while !scc_stack.is_empty() {
            let mut next_child_scc = None;
            {
                let frame = scc_stack.last_mut().unwrap();
                let scc_id = frame.scc_id;
                let nodes = &partition.sccs[scc_id];

                while frame.node_idx < nodes.len() {
                    let u = nodes[frame.node_idx];
                    let edges = &self.adj[u];
                    while frame.edge_idx < edges.len() {
                        let (v, _) = edges[frame.edge_idx];
                        frame.edge_idx += 1;
                        let callee_scc = partition.node_scc[v];
                        if callee_scc != scc_id && memo[partition.sccs[callee_scc][0]].is_none() {
                            next_child_scc = Some(callee_scc);
                            break;
                        }
                    }
                    if next_child_scc.is_some() {
                        break;
                    }
                    frame.node_idx += 1;
                    frame.edge_idx = 0;
                }
            }

            if let Some(callee_scc) = next_child_scc {
                scc_stack.push(SccFrame {
                    scc_id: callee_scc,
                    node_idx: 0,
                    edge_idx: 0,
                });
            } else {
                let finished_scc = scc_stack.pop().unwrap().scc_id;
                self.compute_scc_memo(
                    finished_scc,
                    is_tricore,
                    partition,
                    memo,
                    &mut scratch_rank,
                )?;
            }
        }

        Ok(memo[id].unwrap())
    }

    fn reconstruct_chain(&self, start: usize, memo: &[Option<WorstMemo>]) -> Vec<String> {
        let mut chain = Vec::new();
        let mut visited = vec![0u64; self.names.len().div_ceil(64)];
        let mut cur = Some(start);
        while let Some(id) = cur {
            let word = id / 64;
            let bit = 1u64 << (id % 64);
            if (visited[word] & bit) != 0 {
                break;
            }
            visited[word] |= bit;
            chain.push(self.names[id].to_string());
            cur = memo[id].and_then(|m| m.best_callee);
        }
        chain
    }

    fn compute_worst_root(
        &self,
        name: &str,
        is_tricore: bool,
        partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
    ) -> Result<WorstResult, String> {
        let Some(&id) = self.name_to_id.get(name) else {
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
        let res = self.compute_worst_id(id, is_tricore, partition, memo)?;
        let chain = self.reconstruct_chain(id, memo);
        Ok(WorstResult {
            stack_bytes: res.stack_bytes,
            upper_csa: res.upper_csa,
            lower_csa: res.lower_csa,
            chain,
            has_cycle: res.has_cycle,
            unresolved_indirect: res.unresolved_indirect,
            has_unknown_frame: res.has_unknown_frame,
            has_dynamic_stack: res.has_dynamic_stack,
        })
    }

    fn compute_worst_root_bounded(
        &self,
        name: &str,
        is_tricore: bool,
        scc_partition: &SccPartition,
        memo: &mut [Option<WorstMemo>],
        rec_ctx: &RecursionBoundsCtx,
        scratch: &mut WorstScratch,
    ) -> Result<WorstResult, String> {
        if !rec_ctx.has_any_bounded {
            return self.compute_worst_root(name, is_tricore, scc_partition, memo);
        }
        let Some(&start_id) = self.name_to_id.get(name) else {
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

        if let Some(cached) = scratch.memo[start_id] {
            let chain = self
                .reconstruct_chain_ids(start_id, scratch)
                .into_iter()
                .map(|id| self.names[id].to_string())
                .collect();
            return Ok(WorstResult {
                stack_bytes: cached.stack_bytes,
                upper_csa: cached.upper_csa,
                lower_csa: cached.lower_csa,
                chain,
                has_cycle: cached.has_cycle,
                unresolved_indirect: cached.unresolved_indirect,
                has_unknown_frame: cached.has_unknown_frame,
                has_dynamic_stack: cached.has_dynamic_stack,
            });
        }

        struct BoundedFrame {
            id: usize,
            depth: usize,
            min_backedge_depth: usize,
            next_edge: usize,
            best_child_stack: u64,
            best_child_stack_csa: u64,
            best_child_upper_csa: u64,
            best_child_lower_csa: u64,
            best_child_chain: Vec<usize>,
            has_cycle: bool,
            unresolved: bool,
            has_unknown: bool,
            has_dynamic: bool,
        }

        let make_frame = |node_id: usize, depth: usize| -> BoundedFrame {
            let (best_child_upper_csa, best_child_lower_csa) = if is_tricore {
                let u = self.unbound_indirect_csa[node_id];
                let e = self.external_edge_csa[node_id];
                if e.0 + e.1 > u.0 + u.1 { e } else { u }
            } else {
                (0, 0)
            };
            BoundedFrame {
                id: node_id,
                depth,
                min_backedge_depth: usize::MAX,
                next_edge: 0,
                best_child_stack: 0,
                best_child_stack_csa: 0,
                best_child_upper_csa,
                best_child_lower_csa,
                best_child_chain: Vec::new(),
                has_cycle: false,
                unresolved: self.has_unresolved_indirect[node_id],
                has_unknown: self.has_unknown_frame[node_id],
                has_dynamic: self.has_dynamic_stack[node_id],
            }
        };

        let apply_child = |parent: &mut BoundedFrame,
                           kind: CallEdgeKind,
                           child: WorstMemo,
                           child_chain: Vec<usize>,
                           parent_name: &str|
         -> Result<(), String> {
            let (edge_upper, edge_lower) = if is_tricore {
                kind.tricore_csa_cost()
            } else {
                (0, 0)
            };
            parent.has_cycle |= child.has_cycle;
            parent.unresolved |= child.unresolved_indirect;
            parent.has_unknown |= child.has_unknown_frame;
            parent.has_dynamic |= child.has_dynamic_stack;

            let path_upper = edge_upper.checked_add(child.upper_csa).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;
            let path_lower = edge_lower.checked_add(child.lower_csa).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;
            let path_csa = path_upper.checked_add(path_lower).ok_or_else(|| {
                format!("CSA frame count overflow while analyzing '{parent_name}'")
            })?;

            if path_csa > parent.best_child_upper_csa + parent.best_child_lower_csa {
                parent.best_child_upper_csa = path_upper;
                parent.best_child_lower_csa = path_lower;
            }
            if child.stack_bytes > parent.best_child_stack
                || (child.stack_bytes == parent.best_child_stack
                    && path_csa > parent.best_child_stack_csa)
            {
                parent.best_child_stack = child.stack_bytes;
                parent.best_child_stack_csa = path_csa;
                parent.best_child_chain = child_chain;
            }
            Ok(())
        };

        scratch.active_count[start_id] = 1;
        scratch.active_depth[start_id] = Some(0);
        let mut frames = vec![make_frame(start_id, 0)];

        let result: Result<WorstResult, String> = (|| {
            loop {
                let frame = frames.last_mut().unwrap();
                let node_id = frame.id;
                if frame.next_edge < self.adj[node_id].len() {
                    let (callee_id, kind) = self.adj[node_id][frame.next_edge];
                    frame.next_edge += 1;

                    if rec_ctx.in_bounded_scc[callee_id] {
                        if scc_partition.node_scc[node_id] != scc_partition.node_scc[callee_id]
                            && let Some(cached) = scratch.memo[callee_id]
                        {
                            let cached_chain = self.reconstruct_chain_ids(callee_id, scratch);
                            apply_child(frame, kind, cached, cached_chain, self.names[node_id])?;
                            continue;
                        }
                        if let Some(limit) = rec_ctx.bounds[callee_id]
                            && scratch.active_count[callee_id] >= limit
                        {
                            continue;
                        }
                        let next_depth = frame.depth + 1;
                        scratch.active_count[callee_id] += 1;
                        if scratch.active_depth[callee_id].is_none() {
                            scratch.active_depth[callee_id] = Some(next_depth);
                        }
                        frames.push(make_frame(callee_id, next_depth));
                        continue;
                    }

                    if callee_id == node_id {
                        let (edge_upper, edge_lower) = if is_tricore {
                            kind.tricore_csa_cost()
                        } else {
                            (0, 0)
                        };
                        frame.has_cycle = true;
                        frame.min_backedge_depth = frame.min_backedge_depth.min(frame.depth);
                        if edge_upper + edge_lower
                            > frame.best_child_upper_csa + frame.best_child_lower_csa
                        {
                            frame.best_child_upper_csa = edge_upper;
                            frame.best_child_lower_csa = edge_lower;
                        }
                        continue;
                    }

                    if let Some(cached) = scratch.memo[callee_id] {
                        let cached_chain = self.reconstruct_chain_ids(callee_id, scratch);
                        apply_child(frame, kind, cached, cached_chain, self.names[node_id])?;
                    } else if let Some(anc_depth) = scratch.active_depth[callee_id] {
                        frame.min_backedge_depth = frame.min_backedge_depth.min(anc_depth);
                        const CYCLE_MEMO: WorstMemo = WorstMemo {
                            stack_bytes: 0,
                            upper_csa: 0,
                            lower_csa: 0,
                            best_callee: None,
                            has_cycle: true,
                            unresolved_indirect: false,
                            has_unknown_frame: false,
                            has_dynamic_stack: false,
                        };
                        apply_child(frame, kind, CYCLE_MEMO, Vec::new(), self.names[node_id])?;
                    } else {
                        let next_depth = frame.depth + 1;
                        scratch.active_count[callee_id] += 1;
                        scratch.active_depth[callee_id] = Some(next_depth);
                        frames.push(make_frame(callee_id, next_depth));
                    }
                } else {
                    let frame = frames.pop().unwrap();
                    scratch.active_count[frame.id] -= 1;
                    if scratch.active_count[frame.id] == 0 {
                        scratch.active_depth[frame.id] = None;
                    }
                    let node_name = self.names[frame.id];

                    let self_lower_csa = if is_tricore && self.has_svlcx[frame.id] {
                        1u64
                    } else {
                        0u64
                    };
                    let total_stack = self.frame_bytes[frame.id]
                        .checked_add(frame.best_child_stack)
                        .ok_or_else(|| {
                            format!("stack usage overflow while analyzing '{node_name}'")
                        })?;
                    let total_lower = self_lower_csa
                        .checked_add(frame.best_child_lower_csa)
                        .ok_or_else(|| {
                            format!("CSA frame count overflow while analyzing '{node_name}'")
                        })?;
                    frame
                        .best_child_upper_csa
                        .checked_add(total_lower)
                        .ok_or_else(|| {
                            format!("CSA frame count overflow while analyzing '{node_name}'")
                        })?;

                    let best_callee = frame.best_child_chain.first().copied();
                    let res = WorstMemo {
                        stack_bytes: total_stack,
                        upper_csa: frame.best_child_upper_csa,
                        lower_csa: total_lower,
                        best_callee,
                        has_cycle: frame.has_cycle,
                        unresolved_indirect: frame.unresolved,
                        has_unknown_frame: frame.has_unknown,
                        has_dynamic_stack: frame.has_dynamic,
                    };

                    let mut full_chain = Vec::with_capacity(1 + frame.best_child_chain.len());
                    full_chain.push(frame.id);
                    full_chain.extend_from_slice(&frame.best_child_chain);

                    if frame.min_backedge_depth > frame.depth {
                        if !rec_ctx.in_bounded_scc[frame.id] {
                            scratch.memo[frame.id] = Some(res);
                        } else if frames.last().is_none_or(|parent| {
                            scc_partition.node_scc[parent.id] != scc_partition.node_scc[frame.id]
                        }) {
                            scratch.memo[frame.id] = Some(res);
                            scratch.bounded_entry_chains[frame.id] = Some(full_chain.clone());
                        }
                    }

                    if let Some(parent) = frames.last_mut() {
                        if frame.min_backedge_depth < frame.depth {
                            parent.min_backedge_depth =
                                parent.min_backedge_depth.min(frame.min_backedge_depth);
                        }
                        let (_, kind) = self.adj[parent.id][parent.next_edge - 1];
                        apply_child(parent, kind, res, full_chain, self.names[parent.id])?;
                    } else {
                        let chain = full_chain
                            .into_iter()
                            .map(|id| self.names[id].to_string())
                            .collect();
                        return Ok(WorstResult {
                            stack_bytes: res.stack_bytes,
                            upper_csa: res.upper_csa,
                            lower_csa: res.lower_csa,
                            chain,
                            has_cycle: res.has_cycle,
                            unresolved_indirect: res.unresolved_indirect,
                            has_unknown_frame: res.has_unknown_frame,
                            has_dynamic_stack: res.has_dynamic_stack,
                        });
                    }
                }
            }
        })();

        if result.is_err() {
            for f in &frames {
                scratch.active_count[f.id] = 0;
                scratch.active_depth[f.id] = None;
            }
        }
        result
    }

    fn reconstruct_chain_ids(&self, start: usize, scratch: &mut WorstScratch) -> Vec<usize> {
        let mut chain = Vec::new();
        let visit_stamp = scratch.next_visit_gen();
        let mut cur = Some(start);
        while let Some(id) = cur {
            if let Some(entry_chain) = &scratch.bounded_entry_chains[id] {
                chain.extend_from_slice(entry_chain);
                break;
            }
            if scratch.visit_gen[id] == visit_stamp {
                break;
            }
            scratch.visit_gen[id] = visit_stamp;
            chain.push(id);
            cur = scratch.memo[id].and_then(|m| m.best_callee);
        }
        chain
    }
}

struct RecursionBoundsCtx {
    bounds: Vec<Option<u32>>,
    in_bounded_scc: Vec<bool>,
    has_any_bounded: bool,
}

impl RecursionBoundsCtx {
    fn build(
        graph: &CallGraph<'_>,
        recursion_bounds: &BTreeMap<String, u32>,
        in_bounded_scc: Vec<bool>,
    ) -> Self {
        let mut bounds = vec![None; graph.len()];
        for (sym, &limit) in recursion_bounds {
            if let Some(&id) = graph.name_to_id.get(sym.as_str()) {
                bounds[id] = Some(limit);
            }
        }
        let has_any_bounded = in_bounded_scc.iter().any(|&b| b);
        Self {
            bounds,
            in_bounded_scc,
            has_any_bounded,
        }
    }
}

struct WorstScratch {
    memo: Vec<Option<WorstMemo>>,
    bounded_entry_chains: Vec<Option<Vec<usize>>>,
    active_count: Vec<u32>,
    active_depth: Vec<Option<usize>>,
    visit_gen: Vec<u32>,
    current_gen: u32,
}

impl WorstScratch {
    fn new(len: usize) -> Self {
        Self {
            memo: vec![None; len],
            bounded_entry_chains: vec![None; len],
            active_count: vec![0; len],
            active_depth: vec![None; len],
            visit_gen: vec![0; len],
            current_gen: 0,
        }
    }

    fn next_visit_gen(&mut self) -> u32 {
        self.current_gen = self.current_gen.wrapping_add(1);
        if self.current_gen == 0 {
            self.visit_gen.fill(0);
            self.current_gen = 1;
        }
        self.current_gen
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
            // PUSHSP r{rh}-r{rt}: Inst{31-27}=rt, Inst{26-16}=0b00101100000,
            // Inst{15-5}=0b01000111111, Inst{4-0}=rh.
            if (hw0 & 0xFFE0) == 0x47E0 && (hw1 & 0x07FF) == 0x0160 {
                let rh = hw0 & 0x1F;
                let rt = (hw1 >> 11) & 0x1F;
                if rt >= rh {
                    let pushed = u64::from(rt - rh + 1) * 4;
                    frame = frame.saturating_add(pushed);
                    found = true;
                }
                off += 4;
                continue;
            }
            // POPSP r{rh}-r{rt}: epilogue boundary.
            if (hw0 & 0xFFE0) == 0x67E0 && (hw1 & 0x07FF) == 0x0160 {
                break;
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
        off += rh850_insn_len(code, off);
    }
    if found { Some(frame) } else { None }
}

fn parse_core_id_str(s: &str) -> Result<u8, String> {
    let trimmed = s.trim().to_ascii_lowercase();
    let num_str = trimmed
        .strip_prefix("cpu")
        .or_else(|| trimmed.strip_prefix("tc"))
        .unwrap_or(&trimmed);
    let id: u8 = num_str
        .parse()
        .map_err(|_| format!("invalid core identifier '{s}': expected 0..=5 or 'cpu0'..'cpu5'"))?;
    if id > 5 {
        return Err(format!(
            "core identifier '{s}' out of range: AURIX supports cores 0..=5"
        ));
    }
    Ok(id)
}

fn parse_core_id_json(v: &JsonValue, ctx: &str) -> Result<u8, String> {
    match v {
        JsonValue::Number(_) => {
            let n = v
                .as_u64()
                .ok_or_else(|| format!("{ctx} must be a core id 0..=5 or 'cpu0'..'cpu5'"))?;
            if n > 5 {
                return Err(format!("{ctx} core id {n} out of range (expected 0..=5)"));
            }
            Ok(n as u8)
        }
        JsonValue::String(s) => parse_core_id_str(s),
        _ => Err(format!("{ctx} must be a core id 0..=5 or 'cpu0'..'cpu5'")),
    }
}

fn parse_core_list_json(v: &JsonValue, ctx: &str) -> Result<Vec<u8>, String> {
    let mut set = BTreeSet::new();
    match v {
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                return Err(format!("{ctx} core list cannot be empty"));
            }
            for item in arr {
                set.insert(parse_core_id_json(item, ctx)?);
            }
        }
        other => {
            set.insert(parse_core_id_json(other, ctx)?);
        }
    }
    Ok(set.into_iter().collect())
}

fn parse_isr_spec_json(item: &JsonValue, ctx: &str) -> Result<(IsrSpec, Option<Vec<u8>>), String> {
    let JsonValue::Object(o) = item else {
        return Err(format!("{ctx} elements must be objects"));
    };
    let Some(JsonValue::String(symbol)) = o.get("symbol") else {
        return Err(format!("{ctx} entry missing string 'symbol'"));
    };
    let Some(priority) = o.get("priority").and_then(JsonValue::as_u64) else {
        return Err(format!(
            "ISR '{symbol}' missing unsigned integer 'priority'"
        ));
    };
    let prio_u32 =
        u32::try_from(priority).map_err(|_| format!("ISR '{symbol}' priority overflows u32"))?;
    let mut bound_cores: Option<Vec<u8>> = None;
    if let Some(c_val) = o.get("core") {
        bound_cores = Some(parse_core_list_json(
            c_val,
            &format!("ISR '{symbol}' core"),
        )?);
    }
    if let Some(cs_val) = o.get("cores") {
        let mut parsed = parse_core_list_json(cs_val, &format!("ISR '{symbol}' cores"))?;
        if let Some(existing) = &mut bound_cores {
            existing.append(&mut parsed);
            existing.sort_unstable();
            existing.dedup();
        } else {
            bound_cores = Some(parsed);
        }
    }
    Ok((
        IsrSpec {
            symbol: symbol.clone(),
            priority: prio_u32,
        },
        bound_cores,
    ))
}

fn json_type_name(v: &JsonValue) -> &'static str {
    match v {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(_) => "number",
        JsonValue::Float(_) => "float",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    }
}
/// Parse a zero-dependency JSON analyzer configuration manifest.
pub fn parse_config_json(input: &str) -> Result<AnalyzerConfig, String> {
    let root = parse_json(input)?;
    let JsonValue::Object(obj) = root else {
        return Err("config root must be a JSON object".to_string());
    };

    let mut cfg = AnalyzerConfig::default();
    for (k, v) in obj {
        match k.as_str() {
            "entries" => {
                let JsonValue::Array(arr) = v else {
                    return Err(format!(
                        "config 'entries' must be an array of strings (got {})",
                        json_type_name(&v)
                    ));
                };
                for item in arr {
                    let JsonValue::String(s) = item else {
                        return Err("config 'entries' elements must be strings".to_string());
                    };
                    cfg.entries.push(s);
                }
            }
            "isrs" => {
                let JsonValue::Array(arr) = v else {
                    return Err(format!(
                        "config 'isrs' must be an array of {{\"symbol\", \"priority\"}} objects (got {})",
                        json_type_name(&v)
                    ));
                };
                for item in arr {
                    let (spec, bound_cores) = parse_isr_spec_json(&item, "config 'isrs'")?;
                    if let Some(cores) = bound_cores {
                        let entry = cfg.isr_cores.entry(spec.symbol.clone()).or_default();
                        entry.extend(cores);
                        entry.sort_unstable();
                        entry.dedup();
                    }
                    cfg.isrs.push(spec);
                }
            }
            "indirect_calls" => {
                let JsonValue::Object(map) = v else {
                    return Err(format!(
                        "config 'indirect_calls' must be an object mapping caller to string array (got {})",
                        json_type_name(&v)
                    ));
                };
                for (caller, callees) in map {
                    let JsonValue::Array(arr) = callees else {
                        return Err(format!(
                            "indirect_calls['{caller}'] must be an array of strings"
                        ));
                    };
                    let set = cfg.indirect_calls.entry(caller).or_default();
                    for item in arr {
                        let JsonValue::String(s) = item else {
                            return Err("indirect_calls callee must be a string".to_string());
                        };
                        set.insert(s);
                    }
                }
            }
            "stack_overrides" => {
                let JsonValue::Object(map) = v else {
                    return Err(format!(
                        "config 'stack_overrides' must be an object mapping symbol to non-negative integer bytes (got {})",
                        json_type_name(&v)
                    ));
                };
                for (sym, bytes) in map {
                    let Some(b) = bytes.as_u64() else {
                        return Err(format!(
                            "stack_overrides['{sym}'] must be an unsigned integer"
                        ));
                    };
                    cfg.stack_overrides.insert(sym, b);
                }
            }
            "recursion_bounds" => {
                let JsonValue::Object(map) = v else {
                    return Err(format!(
                        "config 'recursion_bounds' must be an object mapping symbol to positive integer depth (got {})",
                        json_type_name(&v)
                    ));
                };
                for (sym, depth_val) in map {
                    let Some(d) = depth_val.as_u64() else {
                        return Err(format!(
                            "recursion_bounds['{sym}'] must be a positive integer (>= 1)"
                        ));
                    };
                    if d == 0 {
                        return Err(format!(
                            "recursion_bounds['{sym}'] must be at least 1 (got 0)"
                        ));
                    }
                    let depth_u32 = u32::try_from(d)
                        .map_err(|_| format!("recursion_bounds['{sym}'] overflows u32"))?;
                    cfg.recursion_bounds.insert(sym, depth_u32);
                }
            }
            "isr_cores" => {
                let JsonValue::Object(map) = v else {
                    return Err(format!(
                        "config 'isr_cores' must be an object mapping ISR symbol to core id or array (got {})",
                        json_type_name(&v)
                    ));
                };
                for (sym, core_val) in map {
                    let cores = parse_core_list_json(&core_val, &format!("isr_cores['{sym}']"))?;
                    let entry = cfg.isr_cores.entry(sym).or_default();
                    entry.extend(cores);
                    entry.sort_unstable();
                    entry.dedup();
                }
            }
            "cores" => {
                let JsonValue::Object(map) = v else {
                    return Err(format!(
                        "config 'cores' must be an object mapping core id to core config object (got {})",
                        json_type_name(&v)
                    ));
                };
                for (core_key, core_val) in map {
                    let core_id = parse_core_id_str(&core_key)?;
                    let JsonValue::Object(co) = core_val else {
                        return Err(format!("cores['{core_key}'] must be a JSON object"));
                    };
                    let core_cfg = cfg.cores.entry(core_id).or_default();
                    for (ck, cv) in co {
                        match (ck.as_str(), cv) {
                            ("entries", JsonValue::Array(arr)) => {
                                for item in arr {
                                    let JsonValue::String(s) = item else {
                                        return Err(format!(
                                            "cores['{core_key}'].entries elements must be strings"
                                        ));
                                    };
                                    core_cfg.entries.push(s);
                                }
                            }
                            ("isrs", JsonValue::Array(arr)) => {
                                for item in arr {
                                    let (spec, _) = parse_isr_spec_json(
                                        &item,
                                        &format!("cores['{core_key}'].isrs"),
                                    )?;
                                    let entry =
                                        cfg.isr_cores.entry(spec.symbol.clone()).or_default();
                                    entry.push(core_id);
                                    entry.sort_unstable();
                                    entry.dedup();
                                    core_cfg.isrs.push(spec);
                                }
                            }
                            ("ustack_budget_bytes" | "max_ustack", val @ JsonValue::Number(_)) => {
                                let Some(b) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.ustack_budget_bytes = Some(b);
                            }
                            ("ustack_budget_bytes" | "max_ustack", JsonValue::Null) => {
                                core_cfg.ustack_budget_bytes = None;
                            }
                            ("istack_budget_bytes" | "max_istack", val @ JsonValue::Number(_)) => {
                                let Some(b) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.istack_budget_bytes = Some(b);
                            }
                            ("istack_budget_bytes" | "max_istack", JsonValue::Null) => {
                                core_cfg.istack_budget_bytes = None;
                            }
                            ("csa_budget_frames" | "max_csa", val @ JsonValue::Number(_)) => {
                                let Some(c) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.csa_budget_frames = Some(c);
                            }
                            ("csa_budget_frames" | "max_csa", JsonValue::Null) => {
                                core_cfg.csa_budget_frames = None;
                            }
                            (other, _) => {
                                return Err(format!(
                                    "unknown or invalid key '{other}' in cores['{core_key}']"
                                ));
                            }
                        }
                    }
                }
            }
            "max_stack" => match v {
                val @ JsonValue::Number(_) => {
                    let Some(b) = val.as_u64() else {
                        return Err("config 'max_stack' must be a non-negative integer".to_string());
                    };
                    cfg.max_stack = Some(b);
                }
                JsonValue::Null => cfg.max_stack = None,
                other => {
                    return Err(format!(
                        "config 'max_stack' must be a non-negative integer or null (got {})",
                        json_type_name(&other)
                    ));
                }
            },
            "max_csa" => match v {
                val @ JsonValue::Number(_) => {
                    let Some(c) = val.as_u64() else {
                        return Err("config 'max_csa' must be a non-negative integer".to_string());
                    };
                    cfg.max_csa = Some(c);
                }
                JsonValue::Null => cfg.max_csa = None,
                other => {
                    return Err(format!(
                        "config 'max_csa' must be a non-negative integer or null (got {})",
                        json_type_name(&other)
                    ));
                }
            },
            "strict" => {
                let JsonValue::Bool(b) = v else {
                    return Err(format!(
                        "config 'strict' must be a boolean (got {})",
                        json_type_name(&v)
                    ));
                };
                cfg.strict = b;
            }
            other => {
                return Err(format!(
                    "unknown config key '{other}'; valid keys are: \
                     entries, isrs, indirect_calls, stack_overrides, recursion_bounds, isr_cores, \
                     cores, max_stack, max_csa, strict"
                ));
            }
        }
    }
    Ok(cfg)
}

fn csv_escape(s: &str) -> String {
    let is_formula_trigger = |c: char| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r');
    let needs_formula_prefix = s.chars().next().is_some_and(is_formula_trigger)
        || s.trim_start()
            .chars()
            .next()
            .is_some_and(is_formula_trigger);
    let neutralized: std::borrow::Cow<'_, str> = if needs_formula_prefix {
        std::borrow::Cow::Owned(format!("'{s}"))
    } else {
        std::borrow::Cow::Borrowed(s)
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized.into_owned()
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

fn resolve_indirect_key<'a>(
    key: &'a str,
    funcs: &BTreeMap<String, FuncInfo>,
) -> (&'a str, Option<u32>) {
    let trimmed = key.trim();
    if funcs.contains_key(trimmed) {
        return (trimmed, None);
    }
    parse_indirect_key(trimmed)
}

fn extract_elf_budgets(
    sections: &[Elf32Shdr],
    syms: &[Elf32Sym],
    is_tricore: bool,
) -> (Option<u64>, Option<u64>) {
    let sym_addr =
        |name: &str| -> Option<u32> { syms.iter().find(|s| s.name == name).map(|s| s.st_value) };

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CoreElfBudgets {
    ustack_budget_bytes: Option<u64>,
    istack_budget_bytes: Option<u64>,
    csa_budget_frames: Option<u64>,
    has_split_stack_hint: bool,
}

fn extract_tricore_core_budgets(
    sections: &[Elf32Shdr],
    syms: &[Elf32Sym],
) -> BTreeMap<u8, CoreElfBudgets> {
    let sym_addr =
        |name: &str| -> Option<u32> { syms.iter().find(|s| s.name == name).map(|s| s.st_value) };
    let sec_size = |names: &[&str]| -> Option<u64> {
        for &name in names {
            if let Some(sh) = sections.iter().find(|s| s.name == name && s.sh_size > 0) {
                return Some(u64::from(sh.sh_size));
            }
        }
        None
    };

    let mut out = BTreeMap::new();
    for core_id in 0u8..=5 {
        let ustack_sec = if core_id == 0 {
            sec_size(&[".ustack_tc0", ".ustack0", ".ustack"])
        } else {
            let s1 = format!(".ustack_tc{core_id}");
            let s2 = format!(".ustack{core_id}");
            sec_size(&[&s1, &s2])
        };
        let ustack_sym = {
            let end_sym = format!("__USTACK{core_id}_END");
            let base_sym = format!("__USTACK{core_id}");
            let size_sym = format!("__USTACK{core_id}_SIZE");
            match (sym_addr(&end_sym), sym_addr(&base_sym)) {
                (Some(a), Some(b)) => {
                    let diff = u64::from(a.abs_diff(b));
                    (diff > 0).then_some(diff)
                }
                _ => sym_addr(&size_sym).and_then(|sz| (sz > 0).then_some(u64::from(sz))),
            }
        };
        let ustack_budget_bytes = ustack_sec.or(ustack_sym);

        let istack_sec = if core_id == 0 {
            sec_size(&[".istack_tc0", ".istack0", ".istack"])
        } else {
            let s1 = format!(".istack_tc{core_id}");
            let s2 = format!(".istack{core_id}");
            sec_size(&[&s1, &s2])
        };
        let istack_sym = {
            let end_sym = format!("__ISTACK{core_id}_END");
            let base_sym = format!("__ISTACK{core_id}");
            let size_sym = format!("__ISTACK{core_id}_SIZE");
            match (sym_addr(&end_sym), sym_addr(&base_sym)) {
                (Some(a), Some(b)) => {
                    let diff = u64::from(a.abs_diff(b));
                    (diff > 0).then_some(diff)
                }
                _ => sym_addr(&size_sym).and_then(|sz| (sz > 0).then_some(u64::from(sz))),
            }
        };
        let istack_budget_bytes = istack_sec.or(istack_sym);

        let csa_sec_named = if core_id == 0 {
            sec_size(&[".csa_tc0", ".csa0"])
        } else {
            let s1 = format!(".csa_tc{core_id}");
            let s2 = format!(".csa{core_id}");
            sec_size(&[&s1, &s2])
        };
        let csa_sec_fallback = if core_id == 0 {
            sec_size(&[".csa"])
        } else {
            None
        };
        let csa_sym_named = {
            let begin_sym = format!("__CSA{core_id}_BEGIN");
            let alt_begin = format!("__CSA{core_id}");
            let end_sym = format!("__CSA{core_id}_END");
            let size_sym = format!("__CSA{core_id}_SIZE");
            match (
                sym_addr(&begin_sym).or_else(|| sym_addr(&alt_begin)),
                sym_addr(&end_sym),
            ) {
                (Some(a), Some(b)) => {
                    let frames = u64::from(a.abs_diff(b)) / 64;
                    (frames > 0).then_some(frames)
                }
                _ => sym_addr(&size_sym).and_then(|sz| {
                    let frames = u64::from(sz) / 64;
                    (frames > 0).then_some(frames)
                }),
            }
        };
        let csa_sym_fallback = if core_id == 0 {
            match (sym_addr("__CSA_BEGIN"), sym_addr("__CSA_END")) {
                (Some(a), Some(b)) => {
                    let frames = u64::from(a.abs_diff(b)) / 64;
                    (frames > 0).then_some(frames)
                }
                _ => None,
            }
        } else {
            None
        };
        let csa_budget_frames = csa_sec_named
            .map(|sz| sz / 64)
            .filter(|&f| f > 0)
            .or(csa_sym_named)
            .or_else(|| csa_sec_fallback.map(|sz| sz / 64).filter(|&f| f > 0))
            .or(csa_sym_fallback);

        let has_split_stack_hint = ustack_budget_bytes.is_some()
            || istack_budget_bytes.is_some()
            || (core_id > 0 && csa_budget_frames.is_some())
            || csa_sec_named.is_some()
            || csa_sym_named.is_some();

        if ustack_budget_bytes.is_some()
            || istack_budget_bytes.is_some()
            || csa_budget_frames.is_some()
        {
            out.insert(
                core_id,
                CoreElfBudgets {
                    ustack_budget_bytes,
                    istack_budget_bytes,
                    csa_budget_frames,
                    has_split_stack_hint,
                },
            );
        }
    }
    out
}

#[derive(Debug, Clone)]
struct DiscoveredVector {
    table_kind: VectorTableKind,
    section_name: String,
    table_core: Option<u8>,
    slot_index: u32,
    symbol: String,
    extra_upper_csa: u64,
    extra_lower_csa: u64,
}

fn parse_vector_section_kind(name: &str) -> Option<(VectorTableKind, Option<u8>)> {
    let parse_suffix = |rest: &str| -> Option<Option<u8>> {
        if rest.is_empty() {
            return Some(None);
        }
        let digits = rest
            .strip_prefix("_tc")
            .or_else(|| rest.strip_prefix("_cpu"))
            .or_else(|| rest.strip_prefix('.'))?;
        let core_id: u8 = digits.parse().ok()?;
        (core_id <= 5).then_some(Some(core_id))
    };

    if let Some(rest) = name.strip_prefix(".traptab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::Trap, c));
    }
    if let Some(rest) = name.strip_prefix(".inttab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::Interrupt, c));
    }
    if let Some(rest) = name.strip_prefix(".hvtab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::HypervisorTrap, c));
    }
    None
}

fn decode_tricore_vector_slot(
    slot: &[u8],
    slot_addr: u32,
    addr_to_func: &BTreeMap<u32, String>,
    addr_to_exec_sym: &BTreeMap<u32, String>,
) -> Option<(String, u64, u64)> {
    let mut off = 0usize;
    let mut slot_has_svlcx = false;
    while off < slot.len() {
        let b0 = slot[off];
        let pc = slot_addr.wrapping_add(off as u32);
        if (b0 & 1) == 0 {
            if off + 2 > slot.len() {
                break;
            }
            let hw = u16::from_le_bytes([slot[off], slot[off + 1]]);
            if b0 == 0x3C {
                // J16: j disp8
                let disp = sext(((hw >> 8) as u32) & 0xFF, 8) << 1;
                let target = (pc as i64 + disp) as u32;
                if let Some(name) = addr_to_func
                    .get(&target)
                    .or_else(|| addr_to_exec_sym.get(&target))
                {
                    return Some((name.clone(), 0, u64::from(slot_has_svlcx)));
                }
            } else if hw == 0x9000 || hw == 0x00A0 {
                // ret (0x9000) or debug (0x00A0)
                break;
            }
            off += 2;
        } else {
            if off + 4 > slot.len() {
                break;
            }
            let b1 = slot[off + 1];
            let b2 = slot[off + 2];
            let b3 = slot[off + 3];
            let insn = u32::from_le_bytes([b0, b1, b2, b3]);
            match b0 {
                0x1D | 0x6D | 0x61 => {
                    // J32 (0x1D), CALL32 (0x6D), FCALL32 (0x61)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let disp = sext(d24, 24) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if let Some(name) = addr_to_func
                        .get(&target)
                        .or_else(|| addr_to_exec_sym.get(&target))
                    {
                        let extra_upper = u64::from(b0 == 0x6D);
                        let extra_lower = u64::from(slot_has_svlcx) + u64::from(b0 == 0x61);
                        return Some((name.clone(), extra_upper, extra_lower));
                    }
                }
                0x9D | 0xED | 0xE1 => {
                    // JA32 (0x9D), CALLA32 (0xED), FCALLA32 (0xE1)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    if let Some(name) = addr_to_func
                        .get(&target)
                        .or_else(|| addr_to_exec_sym.get(&target))
                    {
                        let extra_upper = u64::from(b0 == 0xED);
                        let extra_lower = u64::from(slot_has_svlcx) + u64::from(b0 == 0xE1);
                        return Some((name.clone(), extra_upper, extra_lower));
                    }
                }
                0x0D => {
                    let op2 = (insn >> 22) & 0x3F;
                    if op2 == 0x08 {
                        // SVLCX
                        slot_has_svlcx = true;
                    } else if op2 == 0x00 || op2 == 0x07 {
                        // ret / rfe
                        break;
                    }
                }
                _ => {}
            }
            off += 4;
        }
    }
    None
}

fn discover_tricore_vectors(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    addr_to_func: &BTreeMap<u32, String>,
    addr_to_exec_sym: &BTreeMap<u32, String>,
) -> Vec<DiscoveredVector> {
    let mut out = Vec::new();
    for sh in sections {
        if sh.sh_type != SHT_PROGBITS || sh.sh_size < 32 {
            continue;
        }
        let Some((table_kind, table_core)) = parse_vector_section_kind(&sh.name) else {
            continue;
        };
        let Ok(data) = section_slice(bytes, sh.sh_offset, sh.sh_size, "truncated vector section")
        else {
            continue;
        };
        let max_slots = match table_kind {
            VectorTableKind::Trap | VectorTableKind::HypervisorTrap => 8usize,
            VectorTableKind::Interrupt => 256usize,
        };
        let slot_count = (data.len() / 32).min(max_slots);
        for slot_idx in 0..slot_count {
            let slot_off = slot_idx * 32;
            let slot = &data[slot_off..slot_off + 32];
            let slot_addr = sh.sh_addr.wrapping_add(slot_off as u32);
            if let Some((symbol, extra_upper_csa, extra_lower_csa)) =
                decode_tricore_vector_slot(slot, slot_addr, addr_to_func, addr_to_exec_sym)
            {
                out.push(DiscoveredVector {
                    table_kind,
                    section_name: sh.name.clone(),
                    table_core,
                    slot_index: slot_idx as u32,
                    symbol,
                    extra_upper_csa,
                    extra_lower_csa,
                });
            }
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
    let (hdr, _) = parse_elf32(bytes)?;
    let e_type = hdr.e_type;
    let e_machine = hdr.e_machine;
    if e_machine != EM_TRICORE && e_machine != EM_V800 {
        return Err(format!(
            "Unsupported e_machine {e_machine} (expected EM_TRICORE=44 or EM_V800=36)"
        ));
    }
    let sections = parse_elf32_sections(bytes, &hdr)?;
    let syms = parse_elf32_symbols(bytes, &sections)?;

    let mut funcs: BTreeMap<String, FuncInfo> = BTreeMap::new();
    let mut func_shndx: HashMap<String, usize> = HashMap::new();
    let mut addr_to_func: BTreeMap<u32, String> = BTreeMap::new();
    let mut addr_to_exec_sym: BTreeMap<u32, String> = BTreeMap::new();
    let mut sec_off_to_func: HashMap<(usize, u32), String> = HashMap::new();
    for sym in &syms {
        if !sym.name.is_empty()
            && sym.st_shndx != 0
            && sym.st_shndx < 0xFF00
            && let Some(sec) = sections.get(sym.st_shndx as usize)
            && (sec.sh_flags & SHF_EXECINSTR) != 0
        {
            let abs_addr = if e_type == ET_REL {
                sec.sh_addr.wrapping_add(sym.st_value)
            } else {
                sym.st_value
            };
            addr_to_exec_sym
                .entry(abs_addr)
                .or_insert_with(|| sym.name.clone());
        }
        if sym.st_type() == STT_FUNC
            && !sym.name.is_empty()
            && sym.st_shndx != 0
            && sym.st_shndx < 0xFF00
        {
            let sec_idx = sym.st_shndx as usize;
            let sec = sections.get(sec_idx).ok_or_else(|| {
                format!(
                    "symbol '{}' has out-of-bounds section index {}",
                    sym.name, sym.st_shndx
                )
            })?;
            let abs_addr = if e_type == ET_REL {
                sec.sh_addr.wrapping_add(sym.st_value)
            } else {
                sym.st_value
            };
            if let Some(existing) = sec_off_to_func.get(&(sec_idx, sym.st_value))
                && funcs.get(existing).is_some_and(|f| f.name == sym.name)
            {
                continue;
            }
            let key = if let Some(existing) = funcs.get(&sym.name) {
                if existing.addr == abs_addr && func_shndx.get(&sym.name) == Some(&sec_idx) {
                    sym.name.clone()
                } else {
                    let disambig = if existing.addr != abs_addr {
                        format!("{}@0x{:x}", sym.name, abs_addr)
                    } else {
                        format!("{}@sec{sec_idx}", sym.name)
                    };
                    if funcs.contains_key(&disambig) {
                        format!("{}@sec{sec_idx}+0x{:x}", sym.name, sym.st_value)
                    } else {
                        disambig
                    }
                }
            } else {
                sym.name.clone()
            };
            sec_off_to_func
                .entry((sec_idx, sym.st_value))
                .or_insert_with(|| key.clone());
            if e_type != ET_REL {
                addr_to_func.entry(abs_addr).or_insert_with(|| key.clone());
            }
            func_shndx.entry(key.clone()).or_insert(sec_idx);
            funcs.entry(key.clone()).or_insert_with(|| FuncInfo {
                name: key,
                addr: abs_addr,
                size: sym.st_size,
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
    let stack_size_sec_indices: BTreeSet<usize> = sections
        .iter()
        .enumerate()
        .filter_map(|(idx, sh)| (sh.name == ".stack_sizes").then_some(idx))
        .collect();
    let mut relas_by_sec: HashMap<usize, BTreeMap<u32, (u32, i32)>> = HashMap::new();
    for sh in &sections {
        if sh.sh_type == SHT_RELA && sh.sh_entsize >= 12 {
            let target_sec = sh.sh_info as usize;
            if !stack_size_sec_indices.contains(&target_sec) {
                continue;
            }
            let count = (sh.sh_size / sh.sh_entsize) as usize;
            let map = relas_by_sec.entry(target_sec).or_default();
            for i in 0..count {
                let pos = i
                    .checked_mul(sh.sh_entsize as usize)
                    .and_then(|o| (sh.sh_offset as usize).checked_add(o))
                    .ok_or_else(|| "truncated .rela section".to_string())?;
                let r_offset = read_u32_le(bytes, pos)?;
                let r_info = read_u32_le(
                    bytes,
                    pos.checked_add(4)
                        .ok_or_else(|| "truncated .rela section".to_string())?,
                )?;
                let r_addend = read_u32_le(
                    bytes,
                    pos.checked_add(8)
                        .ok_or_else(|| "truncated .rela section".to_string())?,
                )? as i32;
                let sym_idx = r_info >> 8;
                map.insert(r_offset, (sym_idx, r_addend));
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
            let addr = read_u32_le(data, pos)?;
            pos += 4;
            let frame_sz = decode_uleb128(data, &mut pos)?;
            let target_name =
                if let Some(&(sym_idx, r_addend)) = rela_map.and_then(|m| m.get(&entry_off)) {
                    syms.get(sym_idx as usize).and_then(|s| {
                        if s.st_type() == STT_SECTION || s.name.is_empty() {
                            let target_off = (r_addend as u32).wrapping_add(addr);
                            sec_off_to_func
                                .get(&(s.st_shndx as usize, target_off))
                                .cloned()
                        } else {
                            sec_off_to_func
                                .get(&(s.st_shndx as usize, s.st_value))
                                .cloned()
                                .or_else(|| Some(s.name.clone()))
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
    let rodata_sections: Vec<(u32, &[u8])> = sections
        .iter()
        .filter(|s| {
            s.sh_type == SHT_PROGBITS
                && (s.sh_flags & SHF_ALLOC) != 0
                && (s.sh_flags & SHF_WRITE) == 0
                && s.sh_size > 0
        })
        .filter_map(|s| {
            let start = s.sh_offset as usize;
            let end = start.checked_add(s.sh_size as usize)?;
            Some((s.sh_addr, bytes.get(start..end)?))
        })
        .collect();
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
        let fits_sec = |s: &Elf32Shdr| {
            s.sh_type == SHT_PROGBITS
                && (s.sh_flags & SHF_EXECINSTR) != 0
                && addr >= s.sh_addr
                && addr.saturating_add(size) <= s.sh_addr.saturating_add(s.sh_size)
        };
        let Some(sec) = func_shndx
            .get(&name)
            .and_then(|&idx| sections.get(idx))
            .filter(|s| fits_sec(s))
            .or_else(|| sections.iter().find(|s| fits_sec(s)))
        else {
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
            decode_tricore_calls_with_rodata(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &rodata_sections,
                &mut directs,
                &mut indirect_sites,
                &mut has_svlcx,
            );
            (
                estimate_tricore_frame_bytes(code),
                detect_tricore_dynamic_stack(code),
            )
        } else {
            decode_rh850_calls_with_rodata(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &rodata_sections,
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
        let (caller, site_off) = resolve_indirect_key(raw_key, &funcs);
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

    let graph = CallGraph::from_funcs(&funcs);
    let (scc_partition, in_bounded_scc) =
        graph.compute_scc_partition_with_bounds(&cfg.recursion_bounds);
    let recursive_sccs = scc_partition.recursive_sccs.clone();
    let rec_ctx = RecursionBoundsCtx::build(&graph, &cfg.recursion_bounds, in_bounded_scc);
    let unresolved_indirect_callers: Vec<String> = funcs
        .values()
        .filter(|f| f.has_unresolved_indirect())
        .map(|f| f.name.clone())
        .collect();

    // Auto-discover TriCore vector tables (.traptab_tc*, .inttab_tc*, .hvtab_tc*)
    // and per-core memory pools (USTACK/ISTACK/CSA for CPU0..CPU5).
    let core_elf_budgets = if is_tricore {
        extract_tricore_core_budgets(&sections, &syms)
    } else {
        BTreeMap::new()
    };
    let discovered_vectors = if is_tricore {
        discover_tricore_vectors(bytes, &sections, &addr_to_func, &addr_to_exec_sym)
    } else {
        Vec::new()
    };

    // Determine whether multi-core / split-stack TriCore mode is active.
    let has_secondary_main = (1u8..=5).any(|c| funcs.contains_key(&format!("rust_main_core{c}")));
    let has_split_budget_hint = core_elf_budgets.values().any(|b| b.has_split_stack_hint);
    let is_tricore_multicore_mode = is_tricore
        && (has_split_budget_hint
            || has_secondary_main
            || !cfg.cores.is_empty()
            || !cfg.isr_cores.is_empty());

    // Build effective ISR list (explicit cfg.isrs + cfg.cores[*].isrs + discovered .inttab*).
    struct EffectiveIsr {
        symbol: String,
        priority: u32,
        extra_upper_csa: u64,
        extra_lower_csa: u64,
        discovered_table_core: Option<u8>,
        discovered_section: Option<String>,
    }
    let mut effective_isrs: Vec<EffectiveIsr> = Vec::new();
    let mut isr_index_by_sym: HashMap<String, usize> = HashMap::new();
    for spec in &cfg.isrs {
        if let Some(&idx) = isr_index_by_sym.get(&spec.symbol) {
            effective_isrs[idx].priority = spec.priority;
        } else {
            isr_index_by_sym.insert(spec.symbol.clone(), effective_isrs.len());
            effective_isrs.push(EffectiveIsr {
                symbol: spec.symbol.clone(),
                priority: spec.priority,
                extra_upper_csa: 0,
                extra_lower_csa: 0,
                discovered_table_core: None,
                discovered_section: None,
            });
        }
    }
    for core_cfg in cfg.cores.values() {
        for spec in &core_cfg.isrs {
            if let Some(&idx) = isr_index_by_sym.get(&spec.symbol) {
                effective_isrs[idx].priority = spec.priority;
            } else {
                isr_index_by_sym.insert(spec.symbol.clone(), effective_isrs.len());
                effective_isrs.push(EffectiveIsr {
                    symbol: spec.symbol.clone(),
                    priority: spec.priority,
                    extra_upper_csa: 0,
                    extra_lower_csa: 0,
                    discovered_table_core: None,
                    discovered_section: None,
                });
            }
        }
    }
    let mut discovered_traps: Vec<DiscoveredVector> = Vec::new();
    let mut seen_trap_keys: BTreeSet<(String, u32, String)> = BTreeSet::new();
    for vec_entry in discovered_vectors {
        match vec_entry.table_kind {
            VectorTableKind::Interrupt => {
                if let Some(&idx) = isr_index_by_sym.get(&vec_entry.symbol) {
                    effective_isrs[idx].extra_upper_csa = effective_isrs[idx]
                        .extra_upper_csa
                        .max(vec_entry.extra_upper_csa);
                    effective_isrs[idx].extra_lower_csa = effective_isrs[idx]
                        .extra_lower_csa
                        .max(vec_entry.extra_lower_csa);
                    if effective_isrs[idx].discovered_section.is_none() {
                        effective_isrs[idx].discovered_table_core = vec_entry.table_core;
                        effective_isrs[idx].discovered_section =
                            Some(vec_entry.section_name.clone());
                    }
                } else {
                    isr_index_by_sym.insert(vec_entry.symbol.clone(), effective_isrs.len());
                    effective_isrs.push(EffectiveIsr {
                        symbol: vec_entry.symbol,
                        priority: vec_entry.slot_index,
                        extra_upper_csa: vec_entry.extra_upper_csa,
                        extra_lower_csa: vec_entry.extra_lower_csa,
                        discovered_table_core: vec_entry.table_core,
                        discovered_section: Some(vec_entry.section_name),
                    });
                }
            }
            VectorTableKind::Trap | VectorTableKind::HypervisorTrap => {
                let key = (
                    vec_entry.section_name.clone(),
                    vec_entry.slot_index,
                    vec_entry.symbol.clone(),
                );
                if seen_trap_keys.insert(key) {
                    discovered_traps.push(vec_entry);
                }
            }
        }
    }

    // Determine active cores and per-core entry roots when in multi-core / split-stack mode.
    let mut active_core_ids: BTreeSet<u8> = BTreeSet::new();
    if is_tricore_multicore_mode {
        for (&cid, b) in &core_elf_budgets {
            if b.ustack_budget_bytes.is_some()
                || b.istack_budget_bytes.is_some()
                || b.csa_budget_frames.is_some()
            {
                active_core_ids.insert(cid);
            }
        }
        if funcs.contains_key("rust_main")
            || funcs.contains_key("main")
            || funcs.contains_key("_start")
        {
            active_core_ids.insert(0);
        }
        for c in 1u8..=5 {
            if funcs.contains_key(&format!("rust_main_core{c}")) {
                active_core_ids.insert(c);
            }
        }
        for &cid in cfg.cores.keys() {
            active_core_ids.insert(cid);
        }
        for cids in cfg.isr_cores.values() {
            for &cid in cids {
                active_core_ids.insert(cid);
            }
        }
        if active_core_ids.is_empty() {
            active_core_ids.insert(0);
        }
    }

    let mut per_core_entries: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    let mut roots: Vec<String> = Vec::new();
    if is_tricore_multicore_mode {
        for &cid in &active_core_ids {
            let mut c_entries = Vec::new();
            if let Some(core_cfg) = cfg.cores.get(&cid)
                && !core_cfg.entries.is_empty()
            {
                c_entries.extend(core_cfg.entries.iter().cloned());
            } else if cid == 0 {
                if !cfg.entries.is_empty() {
                    c_entries.extend(cfg.entries.iter().cloned());
                } else if funcs.contains_key("rust_main") {
                    c_entries.push("rust_main".to_string());
                } else if funcs.contains_key("main") {
                    c_entries.push("main".to_string());
                } else if funcs.contains_key("_start") {
                    c_entries.push("_start".to_string());
                }
            } else {
                let sym = format!("rust_main_core{cid}");
                if funcs.contains_key(&sym) {
                    c_entries.push(sym);
                }
            }
            for e in &c_entries {
                if !roots.contains(e) {
                    roots.push(e.clone());
                }
            }
            per_core_entries.insert(cid, c_entries);
        }
    } else {
        roots = cfg.entries.clone();
        if roots.is_empty() {
            for cand in ["_start", "main", "rust_main"] {
                if funcs.contains_key(cand) {
                    roots.push(cand.to_string());
                }
            }
            for fi in funcs.values() {
                if fi.has_svlcx
                    && !roots.contains(&fi.name)
                    && !effective_isrs.iter().any(|isr| isr.symbol == fi.name)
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
    }

    let mut all_roots = roots.clone();
    for spec in &effective_isrs {
        all_roots.push(spec.symbol.clone());
    }
    for trap in &discovered_traps {
        all_roots.push(trap.symbol.clone());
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
    let mut entry_by_name: HashMap<String, usize> = HashMap::new();
    let mut memo = vec![None; graph.len()];
    let mut scratch = WorstScratch::new(graph.len());
    for root in roots {
        let res = graph.compute_worst_root_bounded(
            &root,
            is_tricore,
            &scc_partition,
            &mut memo,
            &rec_ctx,
            &mut scratch,
        )?;
        entry_by_name.insert(root.clone(), entries.len());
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
    for spec in &effective_isrs {
        let res = graph.compute_worst_root_bounded(
            &spec.symbol,
            is_tricore,
            &scc_partition,
            &mut memo,
            &rec_ctx,
            &mut scratch,
        )?;
        // Hardware entry into a TriCore ISR saves 1 upper-context CSA frame,
        // plus any dispatch call/svlcx in the vector table slot.
        let wc_upper = if is_tricore {
            res.upper_csa
                .checked_add(1)
                .and_then(|v| v.checked_add(spec.extra_upper_csa))
                .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?
        } else {
            res.upper_csa
        };
        let wc_lower = if is_tricore {
            res.lower_csa
                .checked_add(spec.extra_lower_csa)
                .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?
        } else {
            res.lower_csa
        };
        let wc = wc_upper
            .checked_add(wc_lower)
            .ok_or_else(|| format!("CSA frame count overflow for ISR '{}'", spec.symbol))?;
        let ws = res.stack_bytes;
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
            worst_upper_csa_frames: wc_upper,
            worst_lower_csa_frames: wc_lower,
            critical_chain: res.chain,
            has_cycle: res.has_cycle,
            unresolved_indirect: res.unresolved_indirect,
            has_unknown_frame: res.has_unknown_frame,
            has_dynamic_stack: res.has_dynamic_stack,
        });
    }

    // Compute per-trap worst case (hardware trap entry saves 1 upper CSA on TriCore).
    let mut traps = Vec::new();
    for tv in &discovered_traps {
        let res = graph.compute_worst_root_bounded(
            &tv.symbol,
            is_tricore,
            &scc_partition,
            &mut memo,
            &rec_ctx,
            &mut scratch,
        )?;
        let wc_upper = res
            .upper_csa
            .checked_add(1)
            .and_then(|v| v.checked_add(tv.extra_upper_csa))
            .ok_or_else(|| format!("CSA frame count overflow for trap '{}'", tv.symbol))?;
        let wc_lower = res
            .lower_csa
            .checked_add(tv.extra_lower_csa)
            .ok_or_else(|| format!("CSA frame count overflow for trap '{}'", tv.symbol))?;
        let wc = wc_upper
            .checked_add(wc_lower)
            .ok_or_else(|| format!("CSA frame count overflow for trap '{}'", tv.symbol))?;
        traps.push(TrapReport {
            symbol: tv.symbol.clone(),
            table_kind: tv.table_kind,
            trap_class: tv.slot_index,
            worst_stack_bytes: res.stack_bytes,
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

    // Assemble per-core reports when in TriCore multi-core / split-stack mode.
    let mut cores = Vec::new();
    let mut diagnostics = Vec::new();
    if is_tricore_multicore_mode {
        let active_vec: Vec<u8> = active_core_ids.iter().copied().collect();
        let active_names: Vec<String> = active_vec.iter().map(|c| format!("cpu{c}")).collect();
        let has_secondary_inttab = effective_isrs
            .iter()
            .any(|i| matches!(i.discovered_table_core, Some(c) if c > 0));
        let has_secondary_traptab = discovered_traps.iter().any(|t| {
            t.table_kind == VectorTableKind::Trap && matches!(t.table_core, Some(c) if c > 0)
        });
        let has_secondary_hvtab = discovered_traps.iter().any(|t| {
            t.table_kind == VectorTableKind::HypervisorTrap
                && matches!(t.table_core, Some(c) if c > 0)
        });

        let mut core_isr_indices: BTreeMap<u8, Vec<usize>> =
            active_vec.iter().map(|&c| (c, Vec::new())).collect();
        let mut core_trap_indices: BTreeMap<u8, Vec<usize>> =
            active_vec.iter().map(|&c| (c, Vec::new())).collect();
        let mut shared_table_notes: BTreeSet<String> = BTreeSet::new();

        for (idx, eff) in effective_isrs.iter().enumerate() {
            if let Some(bound_cores) = cfg.isr_cores.get(&eff.symbol) {
                for &cid in bound_cores {
                    if let Some(list) = core_isr_indices.get_mut(&cid) {
                        list.push(idx);
                    }
                }
            } else if active_vec.len() == 1 {
                core_isr_indices.get_mut(&active_vec[0]).unwrap().push(idx);
            } else if let Some(tc) = eff.discovered_table_core
                && (has_secondary_inttab || tc > 0)
            {
                if let Some(list) = core_isr_indices.get_mut(&tc) {
                    list.push(idx);
                }
            } else {
                for &cid in &active_vec {
                    core_isr_indices.get_mut(&cid).unwrap().push(idx);
                }
                if let Some(sec_name) = &eff.discovered_section {
                    shared_table_notes.insert(sec_name.clone());
                } else {
                    shared_table_notes.insert("unbound CLI/config ISRs".to_string());
                }
            }
        }

        for (idx, tv) in discovered_traps.iter().enumerate() {
            let has_secondary_for_kind = match tv.table_kind {
                VectorTableKind::Trap => has_secondary_traptab,
                VectorTableKind::HypervisorTrap => has_secondary_hvtab,
                VectorTableKind::Interrupt => has_secondary_inttab,
            };
            if active_vec.len() == 1 {
                core_trap_indices.get_mut(&active_vec[0]).unwrap().push(idx);
            } else if let Some(tc) = tv.table_core
                && (has_secondary_for_kind || tc > 0)
            {
                if let Some(list) = core_trap_indices.get_mut(&tc) {
                    list.push(idx);
                }
            } else {
                for &cid in &active_vec {
                    core_trap_indices.get_mut(&cid).unwrap().push(idx);
                }
                shared_table_notes.insert(tv.section_name.clone());
            }
        }

        for src in shared_table_notes {
            diagnostics.push(format!(
                "shared vector table '{src}' conservatively attributed to all active cores [{}]; specify core ownership via --config 'isr_cores' or 'cores' to tighten attribution",
                active_names.join(", ")
            ));
        }

        for &cid in &active_vec {
            let c_entries = per_core_entries.get(&cid).cloned().unwrap_or_default();
            let worst_ustack_bytes = c_entries
                .iter()
                .filter_map(|name| {
                    entry_by_name
                        .get(name)
                        .map(|&i| entries[i].worst_stack_bytes)
                })
                .max()
                .unwrap_or(0);
            let worst_user_csa_frames = c_entries
                .iter()
                .filter_map(|name| {
                    entry_by_name
                        .get(name)
                        .map(|&i| entries[i].worst_csa_frames)
                })
                .max()
                .unwrap_or(0);

            let mut c_levels: BTreeMap<u32, IsrLevelReport> = BTreeMap::new();
            let mut c_isr_names = Vec::new();
            for &idx in &core_isr_indices[&cid] {
                let isr = &isrs[idx];
                c_isr_names.push(isr.symbol.clone());
                let lvl = c_levels
                    .entry(isr.priority)
                    .or_insert_with(|| IsrLevelReport {
                        priority: isr.priority,
                        max_stack_bytes: 0,
                        max_csa_frames: 0,
                        worst_isr: isr.symbol.clone(),
                    });
                if isr.worst_stack_bytes > lvl.max_stack_bytes
                    || (isr.worst_stack_bytes == lvl.max_stack_bytes
                        && isr.worst_csa_frames > lvl.max_csa_frames)
                {
                    lvl.max_stack_bytes = isr.worst_stack_bytes;
                    lvl.max_csa_frames = isr.worst_csa_frames;
                    lvl.worst_isr = isr.symbol.clone();
                }
            }
            let c_isr_levels: Vec<IsrLevelReport> = c_levels.into_values().collect();
            let worst_isr_stack_bytes = c_isr_levels
                .iter()
                .try_fold(0u64, |acc, l| acc.checked_add(l.max_stack_bytes))
                .ok_or_else(|| format!("ISR stack overflow on cpu{cid}"))?;
            let worst_isr_csa_frames = c_isr_levels
                .iter()
                .try_fold(0u64, |acc, l| acc.checked_add(l.max_csa_frames))
                .ok_or_else(|| format!("ISR CSA overflow on cpu{cid}"))?;

            let mut c_trap_names = Vec::new();
            let mut worst_trap_stack_bytes = 0u64;
            let mut worst_trap_csa_frames = 0u64;
            for &idx in &core_trap_indices[&cid] {
                let tr = &traps[idx];
                if !c_trap_names.contains(&tr.symbol) {
                    c_trap_names.push(tr.symbol.clone());
                }
                worst_trap_stack_bytes = worst_trap_stack_bytes.max(tr.worst_stack_bytes);
                worst_trap_csa_frames = worst_trap_csa_frames.max(tr.worst_csa_frames);
            }

            let worst_istack_bytes = worst_isr_stack_bytes
                .checked_add(worst_trap_stack_bytes)
                .ok_or_else(|| format!("ISTACK usage overflow on cpu{cid}"))?;
            let worst_csa_frames = worst_user_csa_frames
                .checked_add(worst_isr_csa_frames)
                .and_then(|v| v.checked_add(worst_trap_csa_frames))
                .ok_or_else(|| format!("CSA usage overflow on cpu{cid}"))?;

            let elf_b = core_elf_budgets.get(&cid);
            let cfg_b = cfg.cores.get(&cid);
            let elf_ustack_budget_bytes = elf_b.and_then(|b| b.ustack_budget_bytes);
            let elf_istack_budget_bytes = elf_b.and_then(|b| b.istack_budget_bytes);
            let elf_csa_budget_frames = elf_b.and_then(|b| b.csa_budget_frames);
            let effective_ustack_budget_bytes = cfg_b
                .and_then(|c| c.ustack_budget_bytes)
                .or(cfg.max_stack)
                .or(elf_ustack_budget_bytes);
            let effective_istack_budget_bytes = cfg_b
                .and_then(|c| c.istack_budget_bytes)
                .or(elf_istack_budget_bytes);
            let effective_csa_budget_frames = cfg_b
                .and_then(|c| c.csa_budget_frames)
                .or(cfg.max_csa)
                .or(elf_csa_budget_frames);

            cores.push(CoreReport {
                core_id: cid,
                name: format!("cpu{cid}"),
                entries: c_entries,
                isrs: c_isr_names,
                traps: c_trap_names,
                isr_preemption_levels: c_isr_levels,
                worst_ustack_bytes,
                worst_istack_bytes,
                worst_isr_stack_bytes,
                worst_trap_stack_bytes,
                worst_user_csa_frames,
                worst_isr_csa_frames,
                worst_trap_csa_frames,
                worst_csa_frames,
                elf_ustack_budget_bytes,
                elf_istack_budget_bytes,
                elf_csa_budget_frames,
                effective_ustack_budget_bytes,
                effective_istack_budget_bytes,
                effective_csa_budget_frames,
            });
        }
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
    let system_worst_csa_frames = if !cores.is_empty() {
        cores.iter().map(|c| c.worst_csa_frames).max().unwrap_or(0)
    } else {
        max_entry_csa
            .checked_add(isr_csa_sum)
            .ok_or_else(|| "system CSA frame count overflow".to_string())?
    };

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
        traps,
        cores,
        diagnostics,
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
    s.push_str(&format!(
        "  \"arch\": {},\n",
        escape_json_string(&report.arch)
    ));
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
            s.push_str(&escape_json_string(n));
        }
        s.push(']');
    }
    s.push_str("],\n");
    s.push_str("  \"unresolved_indirect_callers\": [");
    for (i, n) in report.unresolved_indirect_callers.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(n));
    }
    s.push_str("],\n");
    s.push_str("  \"unknown_frame_functions\": [");
    for (i, n) in report.unknown_frame_functions.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(n));
    }
    s.push_str("],\n");
    s.push_str("  \"dynamic_stack_functions\": [");
    for (i, n) in report.dynamic_stack_functions.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(n));
    }
    s.push_str("],\n");
    s.push_str("  \"functions\": {\n");
    for (i, fi) in report.functions.values().enumerate() {
        s.push_str(&format!(
            "    {}: {{\"frame_bytes\": {}, \"stack_size_source\": \"{}\", \
             \"has_svlcx\": {}}}",
            escape_json_string(&fi.name),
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
            "      \"entry\": {},\n",
            escape_json_string(&e.entry)
        ));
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
            s.push_str(&escape_json_string(n));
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
            "      \"symbol\": {},\n",
            escape_json_string(&isr.symbol)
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
            s.push_str(&escape_json_string(n));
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
             \"worst_isr\": {}}}",
            lvl.priority,
            lvl.max_stack_bytes,
            lvl.max_csa_frames,
            escape_json_string(&lvl.worst_isr)
        ));
        s.push_str(if i + 1 < report.isr_preemption_levels.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    s.push_str("  ],\n");
    s.push_str("  \"traps\": [\n");
    for (i, tr) in report.traps.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"symbol\": {},\n",
            escape_json_string(&tr.symbol)
        ));
        s.push_str(&format!(
            "      \"table_kind\": {},\n",
            escape_json_string(tr.table_kind.as_str())
        ));
        s.push_str(&format!("      \"trap_class\": {},\n", tr.trap_class));
        s.push_str(&format!(
            "      \"worst_stack_bytes\": {},\n",
            tr.worst_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_csa_frames\": {},\n",
            tr.worst_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_upper_csa_frames\": {},\n",
            tr.worst_upper_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_lower_csa_frames\": {},\n",
            tr.worst_lower_csa_frames
        ));
        s.push_str("      \"critical_chain\": [");
        for (j, n) in tr.critical_chain.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(n));
        }
        s.push_str("]\n");
        s.push_str(if i + 1 < report.traps.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ],\n");
    s.push_str("  \"cores\": [\n");
    for (i, c) in report.cores.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!("      \"core_id\": {},\n", c.core_id));
        s.push_str(&format!(
            "      \"name\": {},\n",
            escape_json_string(&c.name)
        ));
        s.push_str("      \"entries\": [");
        for (j, n) in c.entries.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(n));
        }
        s.push_str("],\n");
        s.push_str("      \"isrs\": [");
        for (j, n) in c.isrs.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(n));
        }
        s.push_str("],\n");
        s.push_str("      \"traps\": [");
        for (j, n) in c.traps.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(n));
        }
        s.push_str("],\n");
        s.push_str(&format!(
            "      \"worst_ustack_bytes\": {},\n",
            c.worst_ustack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_istack_bytes\": {},\n",
            c.worst_istack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_isr_stack_bytes\": {},\n",
            c.worst_isr_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_trap_stack_bytes\": {},\n",
            c.worst_trap_stack_bytes
        ));
        s.push_str(&format!(
            "      \"worst_user_csa_frames\": {},\n",
            c.worst_user_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_isr_csa_frames\": {},\n",
            c.worst_isr_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_trap_csa_frames\": {},\n",
            c.worst_trap_csa_frames
        ));
        s.push_str(&format!(
            "      \"worst_csa_frames\": {},\n",
            c.worst_csa_frames
        ));
        s.push_str(&format!(
            "      \"elf_ustack_budget_bytes\": {},\n",
            fmt_opt_u64(c.elf_ustack_budget_bytes)
        ));
        s.push_str(&format!(
            "      \"elf_istack_budget_bytes\": {},\n",
            fmt_opt_u64(c.elf_istack_budget_bytes)
        ));
        s.push_str(&format!(
            "      \"elf_csa_budget_frames\": {},\n",
            fmt_opt_u64(c.elf_csa_budget_frames)
        ));
        s.push_str(&format!(
            "      \"effective_ustack_budget_bytes\": {},\n",
            fmt_opt_u64(c.effective_ustack_budget_bytes)
        ));
        s.push_str(&format!(
            "      \"effective_istack_budget_bytes\": {},\n",
            fmt_opt_u64(c.effective_istack_budget_bytes)
        ));
        s.push_str(&format!(
            "      \"effective_csa_budget_frames\": {},\n",
            fmt_opt_u64(c.effective_csa_budget_frames)
        ));
        s.push_str(&format!(
            "      \"ustack_passed\": {},\n",
            c.ustack_passed()
        ));
        s.push_str(&format!(
            "      \"istack_passed\": {},\n",
            c.istack_passed()
        ));
        s.push_str(&format!("      \"csa_passed\": {},\n", c.csa_passed()));
        s.push_str(&format!("      \"budget_passed\": {}\n", c.budget_passed()));
        s.push_str(if i + 1 < report.cores.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ],\n");
    s.push_str("  \"diagnostics\": [");
    for (i, note) in report.diagnostics.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(note));
    }
    s.push_str("]\n}\n");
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

    for tr in &report.traps {
        let src = report
            .functions
            .get(&tr.symbol)
            .map(|f| f.stack_size_source.as_str())
            .unwrap_or("unknown");
        let frame = report
            .functions
            .get(&tr.symbol)
            .map(|f| f.frame_bytes)
            .unwrap_or(0);
        out.push_str(&format!(
            "trap,{},{},{},{},{},{},{},{},{},{},{},{},{},{},,\n",
            csv_escape(&tr.symbol),
            tr.trap_class,
            frame,
            tr.worst_stack_bytes,
            tr.worst_csa_frames,
            tr.worst_upper_csa_frames,
            tr.worst_lower_csa_frames,
            stack_budget,
            csa_budget,
            src,
            tr.has_unknown_frame,
            tr.has_dynamic_stack,
            tr.has_cycle,
            tr.unresolved_indirect,
        ));
    }

    for c in &report.cores {
        let ub = c
            .effective_ustack_budget_bytes
            .map(|v| v.to_string())
            .unwrap_or_default();
        let ib = c
            .effective_istack_budget_bytes
            .map(|v| v.to_string())
            .unwrap_or_default();
        let cb = c
            .effective_csa_budget_frames
            .map(|v| v.to_string())
            .unwrap_or_default();
        out.push_str(&format!(
            "core_ustack,{},,,{},{},,,{},{},,false,false,false,false,{},{}\n",
            csv_escape(&c.name),
            c.worst_ustack_bytes,
            c.worst_user_csa_frames,
            ub,
            cb,
            if c.ustack_passed() { "pass" } else { "fail" },
            csv_escape(&c.entries.join("; ")),
        ));
        out.push_str(&format!(
            "core_istack,{},,,{},{},,,{},{},,false,false,false,false,{},{}\n",
            csv_escape(&c.name),
            c.worst_istack_bytes,
            c.worst_isr_csa_frames + c.worst_trap_csa_frames,
            ib,
            cb,
            if c.istack_passed() { "pass" } else { "fail" },
            csv_escape(&c.isrs.join("; ")),
        ));
        out.push_str(&format!(
            "core,{},,,{},{},,,{},{},,false,false,false,false,{},\n",
            csv_escape(&c.name),
            c.worst_ustack_bytes.max(c.worst_istack_bytes),
            c.worst_csa_frames,
            ub,
            cb,
            if c.budget_passed() { "pass" } else { "fail" },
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
                ("symbol".into(), escape_json_string(sym)),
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
                ("symbol".into(), escape_json_string(sym)),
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
            props: vec![("scc".into(), escape_json_string(&joined))],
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
            props: vec![("symbol".into(), escape_json_string(caller))],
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
                    ("entry".into(), escape_json_string(&e.entry)),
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
                    ("entry".into(), escape_json_string(&e.entry)),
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
                ("entry".into(), escape_json_string(&e.entry)),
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
                ("worst_isr".into(), escape_json_string(&lvl.worst_isr)),
                ("max_stack_bytes".into(), lvl.max_stack_bytes.to_string()),
                ("max_csa_frames".into(), lvl.max_csa_frames.to_string()),
            ],
        });
    }

    // Per-core budget violations and audit summaries (TriCore multi-core / split-stack).
    for c in &report.cores {
        if let Some(limit) = c.effective_ustack_budget_bytes
            && c.worst_ustack_bytes > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-008",
                level: "error",
                message: format!(
                    "Core '{}' USTACK budget exceeded: {} B > {} B",
                    c.name, c.worst_ustack_bytes, limit
                ),
                symbol: c.entries.first().cloned(),
                props: vec![
                    ("core".into(), escape_json_string(&c.name)),
                    ("core_id".into(), c.core_id.to_string()),
                    (
                        "worst_ustack_bytes".into(),
                        c.worst_ustack_bytes.to_string(),
                    ),
                    ("ustack_budget_bytes".into(), limit.to_string()),
                ],
            });
        }
        if let Some(limit) = c.effective_istack_budget_bytes
            && c.worst_istack_bytes > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-009",
                level: "error",
                message: format!(
                    "Core '{}' ISTACK budget exceeded: {} B > {} B (isr={} B, trap={} B)",
                    c.name,
                    c.worst_istack_bytes,
                    limit,
                    c.worst_isr_stack_bytes,
                    c.worst_trap_stack_bytes
                ),
                symbol: c.isrs.first().or_else(|| c.traps.first()).cloned(),
                props: vec![
                    ("core".into(), escape_json_string(&c.name)),
                    ("core_id".into(), c.core_id.to_string()),
                    (
                        "worst_istack_bytes".into(),
                        c.worst_istack_bytes.to_string(),
                    ),
                    ("istack_budget_bytes".into(), limit.to_string()),
                ],
            });
        }
        if let Some(limit) = c.effective_csa_budget_frames
            && c.worst_csa_frames > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-010",
                level: "error",
                message: format!(
                    "Core '{}' CSA budget exceeded: {} frames > {} frames (user={}, isr={}, trap={})",
                    c.name,
                    c.worst_csa_frames,
                    limit,
                    c.worst_user_csa_frames,
                    c.worst_isr_csa_frames,
                    c.worst_trap_csa_frames
                ),
                symbol: c.entries.first().cloned(),
                props: vec![
                    ("core".into(), escape_json_string(&c.name)),
                    ("core_id".into(), c.core_id.to_string()),
                    ("worst_csa_frames".into(), c.worst_csa_frames.to_string()),
                    ("csa_budget_frames".into(), limit.to_string()),
                ],
            });
        }
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-011",
            level: "note",
            message: format!(
                "Core '{}' ustack={} B (budget={}) istack={} B (budget={}) csa={} (budget={}) status={}",
                c.name,
                c.worst_ustack_bytes,
                fmt_opt_u64(c.effective_ustack_budget_bytes),
                c.worst_istack_bytes,
                fmt_opt_u64(c.effective_istack_budget_bytes),
                c.worst_csa_frames,
                fmt_opt_u64(c.effective_csa_budget_frames),
                if c.budget_passed() { "pass" } else { "fail" },
            ),
            symbol: c.entries.first().cloned(),
            props: vec![
                ("record_type".into(), "\"core\"".into()),
                ("core".into(), escape_json_string(&c.name)),
                ("core_id".into(), c.core_id.to_string()),
                (
                    "worst_ustack_bytes".into(),
                    c.worst_ustack_bytes.to_string(),
                ),
                (
                    "worst_istack_bytes".into(),
                    c.worst_istack_bytes.to_string(),
                ),
                ("worst_csa_frames".into(), c.worst_csa_frames.to_string()),
                (
                    "ustack_budget_bytes".into(),
                    fmt_opt_u64(c.effective_ustack_budget_bytes),
                ),
                (
                    "istack_budget_bytes".into(),
                    fmt_opt_u64(c.effective_istack_budget_bytes),
                ),
                (
                    "csa_budget_frames".into(),
                    fmt_opt_u64(c.effective_csa_budget_frames),
                ),
                (
                    "budget_status".into(),
                    format!("\"{}\"", if c.budget_passed() { "pass" } else { "fail" }),
                ),
            ],
        });
    }
    for note in &report.diagnostics {
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-011",
            level: "note",
            message: note.clone(),
            symbol: None,
            props: vec![("record_type".into(), "\"diagnostic\"".into())],
        });
    }

    // System-level budget violations (legacy single-stack mode only).
    if report.cores.is_empty() {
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
        (
            "RUSTAUTO-STACK-008",
            "CoreUstackBudgetExceeded",
            "Per-core TriCore USTACK usage exceeds configured or ELF linker budget",
        ),
        (
            "RUSTAUTO-STACK-009",
            "CoreIstackBudgetExceeded",
            "Per-core TriCore ISTACK usage exceeds configured or ELF linker budget",
        ),
        (
            "RUSTAUTO-STACK-010",
            "CoreCsaBudgetExceeded",
            "Per-core TriCore joint CSA usage exceeds configured or ELF linker budget",
        ),
        (
            "RUSTAUTO-STACK-011",
            "CoreStackAuditSummary",
            "Per-core TriCore USTACK, ISTACK, and CSA usage audit summary",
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
            "          \"message\": {{\"text\": {}}},\n",
            escape_json_string(&r.message)
        ));
        s.push_str("          \"locations\": [\n");
        s.push_str("            {\n");
        s.push_str(&format!(
            "              \"physicalLocation\": {{\"artifactLocation\": {{\"uri\": {}}}}}",
            escape_json_string(artifact_uri)
        ));
        if let Some(sym) = &r.symbol {
            s.push_str(",\n");
            s.push_str(&format!(
                "              \"logicalLocations\": [{{\"name\": {}, \"kind\": \"function\"}}]\n",
                escape_json_string(sym)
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
            s.push_str(&format!("{}: {}", escape_json_string(pk), pv));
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
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{ElfBuilder, RawSection, encode_uleb128};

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
        let graph = CallGraph::from_funcs(&funcs);
        let partition = graph.compute_scc_partition();
        assert!(partition.recursive_sccs.is_empty());
        let mut memo = vec![None; graph.len()];
        let res = graph
            .compute_worst_root("root", true, &partition, &mut memo)
            .unwrap();
        assert_eq!(res.stack_bytes, 112);
        assert_eq!(res.total_csa(), 3); // root upper+lower (svlcx) + mid upper
        assert_eq!(res.upper_csa, 2);
        assert_eq!(res.lower_csa, 1);
        assert_eq!(res.chain, vec!["root", "mid", "leaf"]);
        assert!(!res.has_cycle && !res.unresolved_indirect);

        funcs
            .get_mut("leaf")
            .unwrap()
            .direct_calls
            .insert(CallEdge {
                target: "mid".into(),
                kind: CallEdgeKind::Call,
            });
        let graph = CallGraph::from_funcs(&funcs);
        let sccs = graph.find_sccs();
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0], vec!["leaf", "mid"]);
    }

    fn encode_tricore_call32(pc: u32, target: u32) -> [u8; 4] {
        let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0x00FF_FFFF;
        [
            0x6D,
            ((disp >> 16) & 0xFF) as u8,
            (disp & 0xFF) as u8,
            ((disp >> 8) & 0xFF) as u8,
        ]
    }

    #[test]
    fn test_deep_diamond_dag_multi_section_with_stack_sizes() {
        const STAGES: usize = 64;
        const BASE_ADDR: u32 = 0x8000_0000;
        const FUNC_SIZE: u32 = 12;

        let total_funcs = STAGES * 3 + 1;
        let leaf_idx = STAGES * 3;
        let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

        let mut names = Vec::with_capacity(total_funcs);
        for s in 0..STAGES {
            names.push(if s == 0 {
                "rust_main".to_string()
            } else {
                format!("stage_{s:02}_entry")
            });
            names.push(format!("stage_{s:02}_heavy"));
            names.push(format!("stage_{s:02}_light"));
        }
        names.push("leaf".to_string());

        let mut eb = ElfBuilder::new(EM_TRICORE);

        for (idx, name) in names.iter().enumerate() {
            let pc = addr_of(idx);
            let mut code = Vec::with_capacity(FUNC_SIZE as usize);
            if idx == leaf_idx {
                code.extend_from_slice(&[0x20, 24]);
                code.extend_from_slice(&[0x00, 0x90]);
                code.resize(FUNC_SIZE as usize, 0x00);
            } else {
                code.extend_from_slice(&[0x20, 200]);
                let s = idx / 3;
                let role = idx % 3;
                match role {
                    0 => {
                        let heavy = addr_of(3 * s + 1);
                        let light = addr_of(3 * s + 2);
                        code.extend_from_slice(&encode_tricore_call32(pc + 2, heavy));
                        code.extend_from_slice(&encode_tricore_call32(pc + 6, light));
                    }
                    1 | 2 => {
                        let next = addr_of(if s + 1 < STAGES {
                            3 * (s + 1)
                        } else {
                            leaf_idx
                        });
                        code.extend_from_slice(&encode_tricore_call32(pc + 2, next));
                        code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                    }
                    _ => unreachable!(),
                }
                code.extend_from_slice(&[0x00, 0x90]);
                let frame_sz = match role {
                    0 => 8u64,
                    1 => 40u64,
                    2 => 16u64,
                    _ => unreachable!(),
                };
                eb.add_stack_size(pc, frame_sz);
            }
            eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
        }

        eb.add_raw_section(RawSection {
            name: ".rela.text.rust_main".to_string(),
            sh_type: SHT_RELA,
            sh_flags: 0,
            sh_addr: 0,
            sh_link: 0,
            sh_info: 1,
            sh_entsize: 12,
            data: vec![0u8; 24],
        });

        let buf = eb.build();

        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&buf, &cfg).unwrap();
        assert_eq!(report.functions.len(), total_funcs);
        assert!(report.recursive_sccs.is_empty());
        assert_eq!(
            report.functions["rust_main"].stack_size_source,
            StackSizeSource::Section
        );
        assert_eq!(report.functions["rust_main"].frame_bytes, 8);
        assert_eq!(
            report.functions["leaf"].stack_size_source,
            StackSizeSource::Disasm
        );
        assert_eq!(report.functions["leaf"].frame_bytes, 24);

        let mut expected_chain = Vec::with_capacity(STAGES * 2 + 1);
        for s in 0..STAGES {
            expected_chain.push(if s == 0 {
                "rust_main".to_string()
            } else {
                format!("stage_{s:02}_entry")
            });
            expected_chain.push(format!("stage_{s:02}_heavy"));
        }
        expected_chain.push("leaf".to_string());

        let entry = &report.entries[0];
        assert_eq!(entry.entry, "rust_main");
        assert_eq!(entry.worst_stack_bytes, (STAGES as u64) * (8 + 40) + 24);
        assert_eq!(entry.worst_csa_frames, (STAGES as u64) * 2);
        assert!(!entry.has_cycle);
        assert!(!entry.unresolved_indirect);
        assert_eq!(entry.critical_chain, expected_chain);
    }

    #[test]
    fn test_reconstruct_chain_cycle_guard() {
        let mut funcs = BTreeMap::new();
        for name in ["a", "b"] {
            funcs.insert(
                name.to_string(),
                FuncInfo {
                    name: name.to_string(),
                    addr: 0,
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
        }
        let graph = CallGraph::from_funcs(&funcs);
        let memo = vec![
            Some(WorstMemo {
                stack_bytes: 32,
                upper_csa: 1,
                lower_csa: 0,
                best_callee: Some(1),
                has_cycle: true,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }),
            Some(WorstMemo {
                stack_bytes: 32,
                upper_csa: 1,
                lower_csa: 0,
                best_callee: Some(0),
                has_cycle: true,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }),
        ];
        assert_eq!(graph.reconstruct_chain(0, &memo), vec!["a", "b"]);
    }

    #[test]
    fn test_tricore_disasm_frame_estimation() {
        // sub.a a10, 0x30 (48 B)
        assert_eq!(
            estimate_tricore_frame_bytes(&[0x20, 0x30, 0x00, 0x90]),
            Some(48)
        );

        // lea a10, [a10]-64 (BO: off10 = 0x3C0 -> hi4=0xF, lo6=0x00, op2=0x28)
        let lea_bo: u32 = (0x49 | (10 << 8) | (10 << 12)) | (0x28 << 22) | (0xF << 28);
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

        // PUSHSP + ADDI32_ri ISR trampoline prologue (e.g. rh850_ei_fxu_isr! with FPU):
        // pushsp r1-r2 (8 B) + pushsp r6-r19 (56 B) + pushsp r30-r31 (8 B)
        // + pushsp r1-r1 (4 B, FPSR) + addi -520, r3, r3 (520 B, FXU) => 596 B.
        let encode_pushsp = |rh: u16, rt: u16| -> [u8; 4] {
            let p_hw0: u16 = 0x47E0 | (rh & 0x1F);
            let p_hw1: u16 = ((rt & 0x1F) << 11) | 0x0160;
            let mut out = [0u8; 4];
            out[0..2].copy_from_slice(&p_hw0.to_le_bytes());
            out[2..4].copy_from_slice(&p_hw1.to_le_bytes());
            out
        };
        let mut isr_code = Vec::new();
        isr_code.extend_from_slice(&encode_pushsp(1, 2));
        isr_code.extend_from_slice(&encode_pushsp(6, 19));
        isr_code.extend_from_slice(&encode_pushsp(30, 31));
        isr_code.extend_from_slice(&encode_pushsp(1, 1));
        isr_code.extend_from_slice(&addi_hw0.to_le_bytes());
        isr_code.extend_from_slice(&((-520i16) as u16).to_le_bytes());
        assert_eq!(estimate_rh850_frame_bytes(&isr_code), Some(596));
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

    #[test]
    fn test_parse_config_json_rejects_50000_deep_json_without_stack_overflow() {
        let deep_arr = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
        let err = parse_config_json(&deep_arr).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte 128"),
            "unexpected error: {err}"
        );

        let deep_obj = format!("{}{}{}", "{\"a\":".repeat(50_000), "1", "}".repeat(50_000));
        let err = parse_config_json(&deep_obj).unwrap_err();
        assert!(
            err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_config_json_utf8_null_limits_and_negative_rejection() {
        let cfg = parse_config_json(
            r#"{
                "entries": ["réseau_main", "タスク"],
                "indirect_calls": {"呼び出し": ["calleé_🚗"]},
                "stack_overrides": {"réseau_main": 128},
                "max_stack": null,
                "max_csa": null
            }"#,
        )
        .unwrap();
        assert_eq!(cfg.entries, vec!["réseau_main", "タスク"]);
        assert_eq!(
            cfg.indirect_calls
                .get("呼び出し")
                .map(|s| s.iter().cloned().collect::<Vec<_>>()),
            Some(vec!["calleé_🚗".to_string()])
        );
        assert_eq!(cfg.stack_overrides.get("réseau_main"), Some(&128));
        assert_eq!(cfg.max_stack, None);
        assert_eq!(cfg.max_csa, None);

        // Negative integers must be rejected for all unsigned fields.
        assert!(parse_config_json(r#"{"isrs": [{"symbol": "isr_a", "priority": -1}]}"#).is_err());
        assert!(parse_config_json(r#"{"stack_overrides": {"fn_a": -16}}"#).is_err());
        assert!(parse_config_json(r#"{"max_stack": -64}"#).is_err());
        assert!(parse_config_json(r#"{"max_csa": -2}"#).is_err());
    }

    #[test]
    fn test_parse_config_json_unknown_key_and_type_mismatch_errors() {
        let err = parse_config_json(r#"{"bogus_key": 1}"#).unwrap_err();
        assert!(err.contains("unknown config key 'bogus_key'"), "err={err}");
        for key in [
            "entries",
            "isrs",
            "indirect_calls",
            "stack_overrides",
            "max_stack",
            "max_csa",
            "strict",
        ] {
            assert!(err.contains(key), "expected '{key}' in err={err}");
        }

        let cases = [
            (
                r#"{"entries": "rust_main"}"#,
                "entries",
                "array",
                "got string",
            ),
            (r#"{"isrs": {}}"#, "isrs", "array", "got object"),
            (
                r#"{"indirect_calls": []}"#,
                "indirect_calls",
                "object",
                "got array",
            ),
            (
                r#"{"stack_overrides": 128}"#,
                "stack_overrides",
                "object",
                "got number",
            ),
            (
                r#"{"max_stack": "2048"}"#,
                "max_stack",
                "integer",
                "got string",
            ),
            (r#"{"max_csa": true}"#, "max_csa", "integer", "got boolean"),
            (r#"{"strict": "yes"}"#, "strict", "boolean", "got string"),
        ];
        for (input, key, expected_type, actual_type) in cases {
            let err = parse_config_json(input).unwrap_err();
            assert!(!err.contains("unknown config key"), "err={err}");
            assert!(err.contains(key), "err={err}");
            assert!(err.contains(expected_type), "err={err}");
            assert!(err.contains(actual_type), "err={err}");
        }
    }

    fn build_synthetic_tricore_elf() -> Vec<u8> {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        // Give rust_main=sub.a 16, isr_lo_a=sub.a 32, isr_lo_b=sub.a 64, remaining=ret
        eb.add_func("rust_main", &[0x20, 16]);
        eb.add_func("isr_lo_a", &[0x20, 32]);
        eb.add_func("isr_lo_b", &[0x20, 64]);
        eb.add_func("isr_hi", &[0x00, 0x90]);
        eb.add_func("ext_asm", &[0x00, 0x90]);
        eb.add_func("dispatch", &[0x00, 0x90]);
        eb.add_func("cb_a", &[0x00, 0x90]);
        eb.build()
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
        let rh_mov_r3_r29: u16 = (29 << 11) | 3;
        let rh_mov_r6_r3: u16 = (3 << 11) | 6;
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
        assert_eq!(
            report.functions["vla_fn"].stack_size_source,
            StackSizeSource::Dynamic
        );
        assert_eq!(report.dynamic_stack_functions, vec!["vla_fn"]);
        assert!(report.entries[0].has_dynamic_stack);
        assert!(!report.strict_passed());

        // Override clears dynamic finding
        let mut cfg_override = cfg;
        cfg_override.stack_overrides.insert("vla_fn".into(), 256);
        let report_ok = analyze_elf_with_config(&elf, &cfg_override).unwrap();
        assert_eq!(
            report_ok.functions["vla_fn"].stack_size_source,
            StackSizeSource::Override
        );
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
        let report_sym =
            analyze_elf_with_config(&eb_sym.build(), &AnalyzerConfig::default()).unwrap();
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
        let report_rh =
            analyze_elf_with_config(&eb_rh.build(), &AnalyzerConfig::default()).unwrap();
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
        eb.add_func("dispatch", &[0x20, 16, 0x2D, 0x03, 0x00, 0x00, 0xDC, 0x04]);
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
        let val = parse_json(&sarif1).expect("SARIF must be valid JSON");
        assert!(matches!(val, JsonValue::Object(_)));
        assert!(sarif1.contains("\"version\": \"2.1.0\""));
        assert!(sarif1.contains("RUSTAUTO-STACK-005"));
        assert!(sarif1.contains("RUSTAUTO-STACK-007"));
        assert!(sarif1.contains("isr_hi"));
    }

    #[test]
    fn test_csv_escape_and_render_csv_formula_neutralization() {
        // Normal identifiers and empty string remain unchanged
        assert_eq!(csv_escape(""), "");
        assert_eq!(csv_escape("rust_main"), "rust_main");
        assert_eq!(csv_escape("isr_hi"), "isr_hi");
        assert_eq!(csv_escape("system_total"), "system_total");
        assert_eq!(csv_escape("  normal_indented"), "  normal_indented");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");

        // Direct formula trigger prefixes
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("+1+1"), "'+1+1");
        assert_eq!(csv_escape("-1+1"), "'-1+1");
        assert_eq!(csv_escape("@SUM"), "'@SUM");
        assert_eq!(csv_escape("\t=1+1"), "'\t=1+1");
        assert_eq!(csv_escape("\tfoo"), "'\tfoo");
        assert_eq!(csv_escape("\r=1+1"), "\"'\r=1+1\"");
        assert_eq!(csv_escape("\rfoo"), "\"'\rfoo\"");

        // Leading whitespace before formula trigger
        assert_eq!(csv_escape("  =1+1"), "'  =1+1");
        assert_eq!(csv_escape(" +cmd"), "' +cmd");
        assert_eq!(csv_escape("\n=1+1"), "\"'\n=1+1\"");

        // Formula trigger combined with RFC 4180 delimiters
        assert_eq!(csv_escape("@SUM(1,1)"), "\"'@SUM(1,1)\"");
        assert_eq!(csv_escape("=a,\"b\""), "\"'=a,\"\"b\"\"\"");

        // End-to-end render_csv check across function, entry, isr, isr_level, and critical_chain
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func("=1+1", &[0x20, 32, 0x00, 0x90]);
        eb.add_func("+1+1", &[0x20, 16, 0x00, 0x90]);
        eb.add_func("-1+1", &[0x20, 24, 0x00, 0x90]);
        eb.add_func("@SUM(1,1)", &[0x20, 40, 0x00, 0x90]);
        eb.add_func("\t=tab", &[0x20, 16, 0x00, 0x90]);
        eb.add_func("\r=cr", &[0x20, 16, 0x00, 0x90]);
        let elf = eb.build();

        let cfg = AnalyzerConfig {
            entries: vec!["=1+1".into(), "@SUM(1,1)".into()],
            isrs: vec![IsrSpec {
                symbol: "-1+1".into(),
                priority: 3,
            }],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        let csv = render_csv(&report);

        assert!(csv.contains("function,'=1+1,,32,"));
        assert!(csv.contains("function,'+1+1,,16,"));
        assert!(csv.contains("function,'-1+1,,24,"));
        assert!(csv.contains("function,\"'@SUM(1,1)\",,40,"));
        assert!(csv.contains("function,'\t=tab,,16,"));
        assert!(csv.contains("function,\"'\r=cr\",,16,"));
        assert!(csv.contains("entry,'=1+1,,32,32,"));
        assert!(csv.contains(",pass,'=1+1\n"));
        assert!(csv.contains("entry,\"'@SUM(1,1)\",,40,40,"));
        assert!(csv.contains(",pass,\"'@SUM(1,1)\"\n"));
        assert!(csv.contains("isr,'-1+1,3,24,"));
        assert!(csv.contains(",pass,'-1+1\n"));
        assert!(csv.contains("isr_level,'-1+1,3,"));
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
            traps: Vec::new(),
            cores: Vec::new(),
            diagnostics: Vec::new(),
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
        assert!(dot.contains(&format!(
            "  \"{esc_ctrl}\" [label=\"{esc_ctrl}\\n16 B\"];\n"
        )));
        // No raw control characters (other than structural '\n' line terminators).
        assert!(dot.bytes().all(|b| b == b'\n' || !(b < 0x20 || b == 0x7f)));
    }

    fn build_tricore_elf_with_stack_sizes(
        stack_sizes_payload: Option<&[u8]>,
        custom_stack_sizes_sh: Option<(u32, u32)>,
    ) -> Vec<u8> {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        // main at 0x1000 (size 6): call +6 (0x1006 -> callee) + ret
        // CALL32 disp24 = (0x1006 - 0x1000) / 2 = 3 -> [0x6D, 0x00, 0x03, 0x00]
        // callee at 0x1006 (size 2): ret [0x00, 0x90]
        eb.add_func("main", &[0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]);
        eb.add_func("callee", &[0x00, 0x90]);
        if let Some((sh_offset, sh_size)) = custom_stack_sizes_sh {
            eb.set_stack_sizes_header_override(sh_offset, sh_size);
        } else if let Some(payload) = stack_sizes_payload {
            eb.set_raw_stack_sizes(payload);
        }
        eb.build()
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
        assert_eq!(escape_json_string("normal_sym"), "\"normal_sym\"");
        assert_eq!(
            escape_json_string("a\"b\\c\x08\x0c\n\r\t\x00\x01\x1f"),
            "\"a\\\"b\\\\c\\b\\f\\n\\r\\t\\u0000\\u0001\\u001f\""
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
            traps: Vec::new(),
            cores: Vec::new(),
            diagnostics: Vec::new(),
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

    #[test]
    fn test_deep_40000_node_chain_find_sccs_and_compute_worst_root() {
        const DEPTH: usize = 40_000;
        const FRAME_BYTES: u64 = 16;

        let mut funcs = BTreeMap::new();
        for i in 0..DEPTH {
            let name = format!("f_{i:05}");
            let mut direct_calls = BTreeSet::new();
            if i + 1 < DEPTH {
                direct_calls.insert(CallEdge {
                    target: format!("f_{:05}", i + 1),
                    kind: CallEdgeKind::Call,
                });
            }
            funcs.insert(
                name.clone(),
                FuncInfo {
                    name,
                    addr: (i as u32) * 4,
                    size: 4,
                    frame_bytes: FRAME_BYTES,
                    has_stack_size: true,
                    stack_size_source: StackSizeSource::Section,
                    has_svlcx: false,
                    direct_calls,
                    indirect_calls: 0,
                    indirect_call_sites: Vec::new(),
                    bound_indirect_callees: BTreeSet::new(),
                },
            );
        }

        let graph = CallGraph::from_funcs(&funcs);
        let partition = graph.compute_scc_partition();
        assert!(partition.recursive_sccs.is_empty());

        let mut memo = vec![None; graph.len()];
        let res = graph
            .compute_worst_root("f_00000", true, &partition, &mut memo)
            .unwrap();
        assert_eq!(res.stack_bytes, (DEPTH as u64) * FRAME_BYTES);
        assert_eq!(res.upper_csa, (DEPTH - 1) as u64);
        assert_eq!(res.lower_csa, 0);
        assert_eq!(res.total_csa(), (DEPTH - 1) as u64);
        assert_eq!(res.chain.len(), DEPTH);
        assert_eq!(res.chain.first().map(String::as_str), Some("f_00000"));
        assert_eq!(res.chain.last().map(String::as_str), Some("f_39999"));
        assert!(!res.has_cycle);
        assert!(!res.unresolved_indirect);

        // Closing the chain into a 40,000-node cycle must also succeed iteratively.
        funcs
            .get_mut("f_39999")
            .unwrap()
            .direct_calls
            .insert(CallEdge {
                target: "f_00000".to_string(),
                kind: CallEdgeKind::Call,
            });
        let cyclic_graph = CallGraph::from_funcs(&funcs);
        let cyclic_partition = cyclic_graph.compute_scc_partition();
        let sccs = &cyclic_partition.recursive_sccs;
        assert_eq!(sccs.len(), 1);
        assert_eq!(sccs[0].len(), DEPTH);
        assert_eq!(sccs[0].first().map(String::as_str), Some("f_00000"));
        assert_eq!(sccs[0].last().map(String::as_str), Some("f_39999"));

        let mut memo = vec![None; cyclic_graph.len()];
        let cyclic_res = cyclic_graph
            .compute_worst_root("f_00000", true, &cyclic_partition, &mut memo)
            .unwrap();
        assert!(cyclic_res.has_cycle);
        assert_eq!(cyclic_res.stack_bytes, (DEPTH as u64) * FRAME_BYTES);
        assert_eq!(cyclic_res.upper_csa, DEPTH as u64);
        assert_eq!(cyclic_res.lower_csa, 0);
        assert_eq!(cyclic_res.chain.len(), DEPTH);
    }

    #[test]
    fn test_tricore_switch_jump_table_vs_fptr_table() {
        let base_addr: u32 = 0x8000_0000;
        let func_end: u32 = 0x8000_0080;
        let jt_addr: u32 = 0x8001_0000;
        let ext_func: u32 = 0x8000_0200;

        let mut addr_to_func = BTreeMap::new();
        addr_to_func.insert(base_addr, "switch_fn".to_string());
        addr_to_func.insert(ext_func, "ext_fn".to_string());

        let movh_a = |rd: u32, imm16: u32| -> [u8; 4] {
            (0x91u32 | (imm16 << 12) | (rd << 28)).to_le_bytes()
        };
        let lea_bol = |rd: u32, rs1: u32, off16: u32| -> [u8; 4] {
            let lo = off16 & 0x3F;
            let mid = (off16 >> 6) & 0x0F;
            let hi = (off16 >> 10) & 0x3F;
            (0xD9u32 | (rd << 8) | (rs1 << 12) | (lo << 16) | (hi << 22) | (mid << 28))
                .to_le_bytes()
        };
        let addsc_a = |rd: u32, rs2_a: u32, rs1_d: u32, shift: u32| -> [u8; 4] {
            (0x01u32 | (rs1_d << 8) | (rs2_a << 12) | (shift << 16) | (0x60 << 20) | (rd << 28))
                .to_le_bytes()
        };
        let ld_w_16 = |d_dst: u32, a_base: u32| -> [u8; 2] {
            (0x54u16 | ((d_dst as u16) << 8) | ((a_base as u16) << 12)).to_le_bytes()
        };
        let mov_a_16 = |a_dst: u32, d_src: u32| -> [u8; 2] {
            (0x60u16 | ((a_dst as u16) << 8) | ((d_src as u16) << 12)).to_le_bytes()
        };
        let ji_16 = |a_reg: u32| -> [u8; 2] { (0xDCu16 | ((a_reg as u16) << 8)).to_le_bytes() };

        let mut code = Vec::new();
        code.extend_from_slice(&movh_a(2, jt_addr >> 16));
        code.extend_from_slice(&lea_bol(2, 2, jt_addr & 0xFFFF));
        code.extend_from_slice(&addsc_a(2, 2, 4, 2));
        code.extend_from_slice(&ld_w_16(2, 2));
        code.extend_from_slice(&mov_a_16(2, 2));
        code.extend_from_slice(&ji_16(2));

        // Intra-function jump table: suppressed.
        let mut jt_bytes = Vec::new();
        jt_bytes.extend_from_slice(&0x8000_0020u32.to_le_bytes());
        jt_bytes.extend_from_slice(&0x8000_0040u32.to_le_bytes());
        jt_bytes.extend_from_slice(&0x8000_0060u32.to_le_bytes());
        let mut directs = BTreeSet::new();
        let mut indirects = Vec::new();
        let mut has_svlcx = false;
        decode_tricore_calls_with_rodata(
            &code,
            base_addr,
            func_end,
            &addr_to_func,
            &[(jt_addr, &jt_bytes)],
            &mut directs,
            &mut indirects,
            &mut has_svlcx,
        );
        assert!(indirects.is_empty(), "expected switch JT to be suppressed");

        // Function-pointer table targeting an external function: fail closed.
        let mut fptr_bytes = Vec::new();
        fptr_bytes.extend_from_slice(&0x8000_0020u32.to_le_bytes());
        fptr_bytes.extend_from_slice(&ext_func.to_le_bytes());
        indirects.clear();
        decode_tricore_calls_with_rodata(
            &code,
            base_addr,
            func_end,
            &addr_to_func,
            &[(jt_addr, &fptr_bytes)],
            &mut directs,
            &mut indirects,
            &mut has_svlcx,
        );
        assert_eq!(
            indirects.len(),
            1,
            "expected external fptr table to remain reported"
        );
    }

    #[test]
    fn test_rh850_switch_jump_table_vs_fptr_table() {
        let base_addr: u32 = 0x1000;
        let func_end: u32 = 0x1080;
        let jt_addr: u32 = 0x2000;
        let ext_func: u32 = 0x1200;

        let mut addr_to_func = BTreeMap::new();
        addr_to_func.insert(base_addr, "switch_fn".to_string());
        addr_to_func.insert(ext_func, "ext_fn".to_string());

        let mov48 = |r1: u16, imm32: u32| -> [u8; 6] {
            let hw0 = (0x0620u16 | r1).to_le_bytes();
            let im = imm32.to_le_bytes();
            [hw0[0], hw0[1], im[0], im[1], im[2], im[3]]
        };
        let shl16 =
            |r2: u16, imm5: u16| -> [u8; 2] { ((r2 << 11) | (0b010110 << 5) | imm5).to_le_bytes() };
        let add16 =
            |r2: u16, r1: u16| -> [u8; 2] { ((r2 << 11) | (0b001110 << 5) | r1).to_le_bytes() };
        let ld_w32 = |r2: u16, r1: u16, disp: u16| -> [u8; 4] {
            let hw0 = ((r2 << 11) | (0b111001 << 5) | r1).to_le_bytes();
            let hw1 = (disp | 1).to_le_bytes();
            [hw0[0], hw0[1], hw1[0], hw1[1]]
        };
        let jmp16 = |r1: u16| -> [u8; 2] { (0x0060u16 | r1).to_le_bytes() };

        // shl 2, r6; mov jt_addr, r7; add r6, r7; ld.w 0[r7], r8; jmp [r8]
        let mut code = Vec::new();
        code.extend_from_slice(&shl16(6, 2));
        code.extend_from_slice(&mov48(7, jt_addr));
        code.extend_from_slice(&add16(7, 6));
        code.extend_from_slice(&ld_w32(8, 7, 0));
        code.extend_from_slice(&jmp16(8));

        let mut jt_bytes = Vec::new();
        jt_bytes.extend_from_slice(&0x1020u32.to_le_bytes());
        jt_bytes.extend_from_slice(&0x1040u32.to_le_bytes());
        let mut directs = BTreeSet::new();
        let mut indirects = Vec::new();
        decode_rh850_calls_with_rodata(
            &code,
            base_addr,
            func_end,
            &addr_to_func,
            &[(jt_addr, &jt_bytes)],
            &mut directs,
            &mut indirects,
        );
        assert!(indirects.is_empty(), "expected RH850 switch JT suppressed");

        let mut fptr_bytes = Vec::new();
        fptr_bytes.extend_from_slice(&0x1020u32.to_le_bytes());
        fptr_bytes.extend_from_slice(&ext_func.to_le_bytes());
        indirects.clear();
        decode_rh850_calls_with_rodata(
            &code,
            base_addr,
            func_end,
            &addr_to_func,
            &[(jt_addr, &fptr_bytes)],
            &mut directs,
            &mut indirects,
        );
        assert_eq!(
            indirects.len(),
            1,
            "expected RH850 external fptr table to remain reported"
        );
    }

    #[test]
    fn test_cycle_memoization_does_not_underreport_alternate_entry() {
        let mk_fn = |name: &str, frame: u64, callees: &[&str]| -> (String, FuncInfo) {
            let direct_calls = callees
                .iter()
                .map(|c| CallEdge {
                    target: (*c).to_string(),
                    kind: CallEdgeKind::Call,
                })
                .collect();
            (
                name.to_string(),
                FuncInfo {
                    name: name.to_string(),
                    addr: 0,
                    size: 0,
                    frame_bytes: frame,
                    has_stack_size: true,
                    stack_size_source: StackSizeSource::Section,
                    has_svlcx: false,
                    direct_calls,
                    indirect_calls: 0,
                    indirect_call_sites: Vec::new(),
                    bound_indirect_callees: BTreeSet::new(),
                },
            )
        };

        // A -> B -> A and A -> D (1024 B).
        let mut funcs = BTreeMap::new();
        for (k, v) in [
            mk_fn("A", 32, &["B", "D"]),
            mk_fn("B", 64, &["A"]),
            mk_fn("D", 1024, &[]),
        ] {
            funcs.insert(k, v);
        }
        let graph = CallGraph::from_funcs(&funcs);
        let partition = graph.compute_scc_partition();

        // Traversal order 1: A first, then B.
        let mut memo = vec![None; graph.len()];
        let res_a = graph
            .compute_worst_root("A", false, &partition, &mut memo)
            .unwrap();
        assert_eq!(res_a.stack_bytes, 32 + 1024);
        assert!(res_a.has_cycle);
        let res_b = graph
            .compute_worst_root("B", false, &partition, &mut memo)
            .unwrap();
        assert_eq!(res_b.stack_bytes, 64 + 32 + 1024);
        assert!(res_b.has_cycle);

        // Traversal order 2: B first, then A.
        let mut memo = vec![None; graph.len()];
        let res_b2 = graph
            .compute_worst_root("B", false, &partition, &mut memo)
            .unwrap();
        assert_eq!(res_b2.stack_bytes, 64 + 32 + 1024);
        assert!(res_b2.has_cycle);
        let res_a2 = graph
            .compute_worst_root("A", false, &partition, &mut memo)
            .unwrap();
        assert_eq!(res_a2.stack_bytes, 32 + 1024);
        assert!(res_a2.has_cycle);
    }

    #[test]
    fn test_rh850_insn_len_handles_disp23_48bit() {
        // LD48_dw: hw0 = 0x07A0 | r1, hw1 = (r3 << 11) | 0b01001, hw2 = disp[22:7]
        let ld48 = [0xA6u8, 0x07, 0x09, 0x00, 0x00, 0x00];
        assert_eq!(rh850_insn_len(&ld48, 0), 6);
        // ST48_dw: hw0 = 0x07A0 | r1, hw1 = (r3 << 11) | 0b01111, hw2 = disp[22:7]
        let st48 = [0xA6u8, 0x07, 0x0F, 0x00, 0x00, 0x00];
        assert_eq!(rh850_insn_len(&st48, 0), 6);
        // 32-bit JR disp22: hw0 = 0x0780, hw1 = 0x0000 (bit0 == 0)
        let jr32 = [0x80u8, 0x07, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(rh850_insn_len(&jr32, 0), 4);
        // 16-bit NOP: 0x0000
        let nop16 = [0x00u8, 0x00];
        assert_eq!(rh850_insn_len(&nop16, 0), 2);
    }

    #[test]
    fn test_duplicate_static_func_names_disambiguated() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func("helper", &[0x20, 0x10, 0x00, 0x90]);
        eb.add_func("helper", &[0x20, 0x20, 0x00, 0x90]);
        let elf = eb.build();
        let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
        assert_eq!(
            report.functions.len(),
            2,
            "duplicate static symbols must not collide: {:?}",
            report.functions.keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_cyclic_24_stage_diamond_linear_time() {
        const STAGES: usize = 24;
        const BASE_ADDR: u32 = 0x8000_0000;
        const FUNC_SIZE: u32 = 12;

        let total_funcs = STAGES * 3 + 1;
        let leaf_idx = STAGES * 3;
        let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

        let mut names = Vec::with_capacity(total_funcs);
        for s in 0..STAGES {
            names.push(if s == 0 {
                "rust_main".to_string()
            } else {
                format!("stage_{s:02}_entry")
            });
            names.push(format!("stage_{s:02}_heavy"));
            names.push(format!("stage_{s:02}_light"));
        }
        names.push("leaf".to_string());

        let mut eb = ElfBuilder::new(EM_TRICORE);
        for (idx, name) in names.iter().enumerate() {
            let pc = addr_of(idx);
            let mut code = Vec::with_capacity(FUNC_SIZE as usize);
            code.extend_from_slice(&[0x20, 200]);
            if idx == leaf_idx {
                // Back-edge from leaf to rust_main closes all 73 functions into one cyclic SCC.
                code.extend_from_slice(&encode_tricore_call32(pc + 2, addr_of(0)));
                code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
                eb.add_stack_size(pc, 24);
            } else {
                let s = idx / 3;
                let role = idx % 3;
                match role {
                    0 => {
                        let heavy = addr_of(3 * s + 1);
                        let light = addr_of(3 * s + 2);
                        code.extend_from_slice(&encode_tricore_call32(pc + 2, heavy));
                        code.extend_from_slice(&encode_tricore_call32(pc + 6, light));
                    }
                    1 | 2 => {
                        let next = addr_of(if s + 1 < STAGES {
                            3 * (s + 1)
                        } else {
                            leaf_idx
                        });
                        code.extend_from_slice(&encode_tricore_call32(pc + 2, next));
                        code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                    }
                    _ => unreachable!(),
                }
                code.extend_from_slice(&[0x00, 0x90]);
                let frame_sz = match role {
                    0 => 8u64,
                    1 => 40u64,
                    2 => 16u64,
                    _ => unreachable!(),
                };
                eb.add_stack_size(pc, frame_sz);
            }
            eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
        }

        let buf = eb.build();
        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            ..AnalyzerConfig::default()
        };
        let start = std::time::Instant::now();
        let report = analyze_elf_with_config(&buf, &cfg).unwrap();
        let elapsed = start.elapsed();

        assert_eq!(report.functions.len(), total_funcs);
        assert_eq!(report.recursive_sccs.len(), 1);
        assert_eq!(report.recursive_sccs[0].len(), total_funcs);
        assert!(!report.strict_passed());

        let entry = &report.entries[0];
        assert_eq!(entry.entry, "rust_main");
        assert!(entry.has_cycle);
        assert!(entry.worst_stack_bytes >= (STAGES as u64) * (8 + 40));
        assert!(entry.worst_csa_frames >= (STAGES as u64) * 2);
        assert!(!entry.critical_chain.is_empty());
        assert_eq!(entry.critical_chain[0], "rust_main");
        assert!(
            elapsed.as_millis() < 500,
            "24-stage cyclic diamond took too long: {elapsed:?}"
        );
    }

    #[test]
    fn test_cyclic_scc_propagates_diagnostics_and_preserves_self_loop_csa() {
        let mk_fn = |name: &str,
                     frame: u64,
                     source: StackSizeSource,
                     indirect_calls: usize,
                     callees: &[(&str, CallEdgeKind)]|
         -> (String, FuncInfo) {
            let direct_calls = callees
                .iter()
                .map(|&(c, kind)| CallEdge {
                    target: c.to_string(),
                    kind,
                })
                .collect();
            (
                name.to_string(),
                FuncInfo {
                    name: name.to_string(),
                    addr: 0,
                    size: 0,
                    frame_bytes: frame,
                    has_stack_size: source == StackSizeSource::Section,
                    stack_size_source: source,
                    has_svlcx: false,
                    direct_calls,
                    indirect_calls,
                    indirect_call_sites: Vec::new(),
                    bound_indirect_callees: BTreeSet::new(),
                },
            )
        };

        // Cyclic SCC {a, b} with exit b -> ext_dyn (Dynamic), a has unresolved indirect call,
        // and self-loop node `self_rec` with an Fcall self-loop (lower CSA = 1).
        let mut funcs = BTreeMap::new();
        for (k, v) in [
            mk_fn(
                "a",
                32,
                StackSizeSource::Unknown,
                1,
                &[("b", CallEdgeKind::Call)],
            ),
            mk_fn(
                "b",
                64,
                StackSizeSource::Section,
                0,
                &[("a", CallEdgeKind::Call), ("ext_dyn", CallEdgeKind::Call)],
            ),
            mk_fn("ext_dyn", 128, StackSizeSource::Dynamic, 0, &[]),
            mk_fn(
                "self_rec",
                48,
                StackSizeSource::Section,
                0,
                &[("self_rec", CallEdgeKind::FastCall)],
            ),
        ] {
            funcs.insert(k, v);
        }

        let graph = CallGraph::from_funcs(&funcs);
        let partition = graph.compute_scc_partition();
        assert_eq!(partition.recursive_sccs.len(), 2);

        let mut memo = vec![None; graph.len()];
        let res_b = graph
            .compute_worst_root("b", true, &partition, &mut memo)
            .unwrap();
        assert!(res_b.has_cycle);
        assert!(res_b.unresolved_indirect);
        assert!(res_b.has_unknown_frame);
        assert!(res_b.has_dynamic_stack);
        assert_eq!(res_b.stack_bytes, 64 + 128);

        let res_a = graph
            .compute_worst_root("a", true, &partition, &mut memo)
            .unwrap();
        assert!(res_a.has_cycle);
        assert!(res_a.unresolved_indirect);
        assert!(res_a.has_unknown_frame);
        assert!(res_a.has_dynamic_stack);
        assert_eq!(res_a.stack_bytes, 32 + 64 + 128);

        let res_self = graph
            .compute_worst_root("self_rec", true, &partition, &mut memo)
            .unwrap();
        assert!(res_self.has_cycle);
        assert_eq!(res_self.stack_bytes, 48);
        assert_eq!(res_self.upper_csa, 0);
        assert_eq!(res_self.lower_csa, 1);
        assert_eq!(res_self.chain, vec!["self_rec"]);
    }

    fn encode_tricore_rel24(opcode: u8, pc: u32, target: u32) -> [u8; 4] {
        let disp = (target as i64 - pc as i64) >> 1;
        let d24 = (disp as u32) & 0xFF_FFFF;
        let b1 = ((d24 >> 16) & 0xFF) as u8;
        let b2 = (d24 & 0xFF) as u8;
        let b3 = ((d24 >> 8) & 0xFF) as u8;
        [opcode, b1, b2, b3]
    }

    fn encode_tricore_abs24(opcode: u8, target: u32) -> [u8; 4] {
        let seg = (target >> 28) & 0xF;
        let off = (target >> 1) & 0xF_FFFF;
        let d24 = (seg << 20) | off;
        let b1 = ((d24 >> 16) & 0xFF) as u8;
        let b2 = (d24 & 0xFF) as u8;
        let b3 = ((d24 >> 8) & 0xFF) as u8;
        [opcode, b1, b2, b3]
    }

    #[test]
    fn test_multicore_six_core_elf_budgets_and_entry_discovery() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x8000_4000;
        let a0 = eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
        let a1 = eb.add_func("rust_main_core1", &[0x20, 48, 0x00, 0x90]);
        let a2 = eb.add_func("rust_main_core2", &[0x20, 32, 0x00, 0x90]);
        let a3 = eb.add_func("rust_main_core3", &[0x20, 24, 0x00, 0x90]);
        let a4 = eb.add_func("rust_main_core4", &[0x20, 16, 0x00, 0x90]);
        let a5 = eb.add_func("rust_main_core5", &[0x20, 80, 0x00, 0x90]);
        eb.add_stack_size(a0, 512);
        eb.add_stack_size(a1, 256);
        eb.add_stack_size(a2, 128);
        eb.add_stack_size(a3, 192);
        eb.add_stack_size(a4, 64);
        eb.add_stack_size(a5, 320);

        // Define iLLD-style per-core symbols for CPU0..CPU5.
        for cid in 0u32..6 {
            let base = 0x7000_0000 - cid * 0x1000_0000;
            let ustack_sz = if cid == 0 { 16384 } else { 8192 };
            let istack_sz = 4096;
            let csa_sz = 8192; // 128 frames
            eb.add_abs_sym(&format!("__CSA{cid}_BEGIN"), base);
            eb.add_abs_sym(&format!("__CSA{cid}_END"), base + csa_sz);
            eb.add_abs_sym(&format!("__ISTACK{cid}_END"), base + 0x4000);
            eb.add_abs_sym(&format!("__ISTACK{cid}"), base + 0x4000 + istack_sz);
            eb.add_abs_sym(&format!("__USTACK{cid}_END"), base + 0x8000);
            eb.add_abs_sym(&format!("__USTACK{cid}"), base + 0x8000 + ustack_sz);
        }

        let elf = eb.build();
        let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
        assert_eq!(report.cores.len(), 6);
        assert!(report.budget_passed());
        assert!(report.strict_passed());

        let expected_ustack = [512u64, 256, 128, 192, 64, 320];
        for (i, core) in report.cores.iter().enumerate() {
            assert_eq!(core.core_id, i as u8);
            assert_eq!(core.name, format!("cpu{i}"));
            assert_eq!(core.worst_ustack_bytes, expected_ustack[i]);
            assert_eq!(
                core.elf_ustack_budget_bytes,
                Some(if i == 0 { 16384 } else { 8192 })
            );
            assert_eq!(core.elf_istack_budget_bytes, Some(4096));
            assert_eq!(core.elf_csa_budget_frames, Some(128));
            assert!(core.budget_passed());
        }
        assert_eq!(report.cores[0].entries, vec!["rust_main"]);
        assert_eq!(report.cores[5].entries, vec!["rust_main_core5"]);
    }

    #[test]
    fn test_split_ustack_istack_and_joint_csa_verification() {
        // USTACK0 = 16 KB, ISTACK0 = 4 KB, main = 14 KB.
        // Case 1: ISR uses 3 KB -> PASSES (USTACK 14 KB <= 16 KB, ISTACK 3 KB <= 4 KB).
        // Case 2: ISR uses 5 KB -> FAILS ISTACK0 (5 KB > 4 KB), while USTACK0 still passes.
        // Case 3: Joint CSA (user + ISR + trap) exceeds CSA0 pool -> FAILS CSA0.
        let build_case = |isr_bytes: u64, csa_frames: u32| -> AnalysisReport {
            let mut eb = ElfBuilder::new(EM_TRICORE);
            eb.text_base = 0x8000_4000;
            let main_addr = eb.add_func("rust_main", &[0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]); // calls worker (+6)
            let worker_addr = eb.add_func("worker", &[0x00, 0x90]);
            let isr_addr = eb.add_func("isr_timer", &[0x00, 0x90]);
            eb.add_stack_size(main_addr, 12 * 1024);
            eb.add_stack_size(worker_addr, 2 * 1024); // total main = 14 KB
            eb.add_stack_size(isr_addr, isr_bytes);

            eb.add_abs_sym("__USTACK0_END", 0x7000_8000);
            eb.add_abs_sym("__USTACK0", 0x7000_8000 + 16 * 1024);
            eb.add_abs_sym("__STACK_END", 0x7000_8000);
            eb.add_abs_sym("__STACK_BEGIN", 0x7000_8000 + 16 * 1024);
            eb.add_abs_sym("__ISTACK0_END", 0x7000_4000);
            eb.add_abs_sym("__ISTACK0", 0x7000_4000 + 4 * 1024);
            eb.add_abs_sym("__CSA0_BEGIN", 0x7000_0000);
            eb.add_abs_sym("__CSA0_END", 0x7000_0000 + csa_frames * 64);

            // Auto-discover isr_timer via .inttab_tc0 slot 4 using J32.
            let inttab_addr = 0x8000_2000u32;
            let mut inttab = vec![0u8; 5 * 32];
            let slot4_pc = inttab_addr + 4 * 32;
            let j_ins = encode_tricore_rel24(0x1D, slot4_pc, isr_addr);
            inttab[4 * 32..4 * 32 + 4].copy_from_slice(&j_ins);
            eb.add_raw_section(RawSection {
                name: ".inttab_tc0".to_string(),
                sh_type: SHT_PROGBITS,
                sh_flags: SHF_ALLOC | SHF_EXECINSTR,
                sh_addr: inttab_addr,
                sh_link: 0,
                sh_info: 0,
                sh_entsize: 0,
                data: inttab,
            });

            let elf = eb.build();
            analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap()
        };

        // 14 KB main + 3 KB ISR with 16 KB USTACK / 4 KB ISTACK -> PASS
        let pass_rep = build_case(3 * 1024, 16);
        assert_eq!(pass_rep.cores.len(), 1);
        let c0 = &pass_rep.cores[0];
        assert_eq!(c0.worst_ustack_bytes, 14 * 1024);
        assert_eq!(c0.worst_istack_bytes, 3 * 1024);
        assert_eq!(c0.worst_user_csa_frames, 1); // rust_main -> worker
        assert_eq!(c0.worst_isr_csa_frames, 1); // hardware ISR entry
        assert_eq!(c0.worst_csa_frames, 2);
        assert!(c0.ustack_passed());
        assert!(c0.istack_passed());
        assert!(c0.csa_passed());
        assert!(pass_rep.budget_passed());

        // 14 KB main + 5 KB ISR -> FAIL ISTACK0
        let fail_istack = build_case(5 * 1024, 16);
        assert!(fail_istack.cores[0].ustack_passed());
        assert!(!fail_istack.cores[0].istack_passed());
        assert!(!fail_istack.budget_passed());

        // Joint CSA = 2 > 1 -> FAIL CSA0
        let fail_csa = build_case(3 * 1024, 1);
        assert!(fail_csa.cores[0].ustack_passed());
        assert!(fail_csa.cores[0].istack_passed());
        assert!(!fail_csa.cores[0].csa_passed());
        assert!(!fail_csa.budget_passed());
    }

    #[test]
    fn test_vector_table_auto_discovery_j_ja_call_calla_and_shared_cores() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x8000_4000;
        let m0 = eb.add_func("rust_main", &[0x00, 0x90]);
        let m1 = eb.add_func("rust_main_core1", &[0x00, 0x90]);
        let trap0 = eb.add_func("trap_mmu_handler", &[0x00, 0x90]);
        let trap1 = eb.add_func("trap_bus_handler", &[0x00, 0x90]);
        let isr_j = eb.add_func("isr_via_j", &[0x00, 0x90]);
        let isr_ja = eb.add_func("isr_via_ja", &[0x00, 0x90]);
        let isr_call = eb.add_func("isr_via_call", &[0x00, 0x90]);
        let isr_calla = eb.add_func("isr_via_calla", &[0x00, 0x90]);
        let hv0 = eb.add_func("hv_trap0_handler", &[0x00, 0x90]);

        eb.add_stack_size(m0, 128);
        eb.add_stack_size(m1, 64);
        eb.add_stack_size(trap0, 96);
        eb.add_stack_size(trap1, 160);
        eb.add_stack_size(isr_j, 32);
        eb.add_stack_size(isr_ja, 48);
        eb.add_stack_size(isr_call, 64);
        eb.add_stack_size(isr_calla, 80);
        eb.add_stack_size(hv0, 200);

        for cid in 0u32..2 {
            let base = 0x7000_0000 - cid * 0x1000_0000;
            eb.add_abs_sym(&format!("__USTACK{cid}_END"), base + 0x8000);
            eb.add_abs_sym(&format!("__USTACK{cid}"), base + 0xC000);
            eb.add_abs_sym(&format!("__ISTACK{cid}_END"), base + 0x4000);
            eb.add_abs_sym(&format!("__ISTACK{cid}"), base + 0x5000);
            eb.add_abs_sym(&format!("__CSA{cid}_BEGIN"), base);
            eb.add_abs_sym(&format!("__CSA{cid}_END"), base + 0x2000);
        }

        // .traptab_tc0: slot 0 uses J32 -> trap_mmu_handler, slot 4 uses JA32 -> trap_bus_handler
        let traptab_addr = 0x8000_0100u32;
        let mut traptab = vec![0u8; 8 * 32];
        traptab[0..4].copy_from_slice(&encode_tricore_rel24(0x1D, traptab_addr, trap0));
        traptab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, trap1));
        eb.add_raw_section(RawSection {
            name: ".traptab_tc0".to_string(),
            sh_type: SHT_PROGBITS,
            sh_flags: SHF_ALLOC | SHF_EXECINSTR,
            sh_addr: traptab_addr,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: traptab,
        });

        // .inttab_tc0: slot 1=J32, slot 2=JA32, slot 3=CALL32, slot 4=CALLA32
        let inttab_addr = 0x8000_2000u32;
        let mut inttab = vec![0u8; 5 * 32];
        inttab[32..36].copy_from_slice(&encode_tricore_rel24(0x1D, inttab_addr + 32, isr_j));
        inttab[2 * 32..2 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, isr_ja));
        inttab[3 * 32..3 * 32 + 4].copy_from_slice(&encode_tricore_rel24(
            0x6D,
            inttab_addr + 3 * 32,
            isr_call,
        ));
        inttab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0xED, isr_calla));
        eb.add_raw_section(RawSection {
            name: ".inttab_tc0".to_string(),
            sh_type: SHT_PROGBITS,
            sh_flags: SHF_ALLOC | SHF_EXECINSTR,
            sh_addr: inttab_addr,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: inttab,
        });

        // .hvtab_tc0: slot 0 uses CALLA32 -> hv_trap0_handler
        let hvtab_addr = 0x8000_3000u32;
        let mut hvtab = vec![0u8; 8 * 32];
        hvtab[0..4].copy_from_slice(&encode_tricore_abs24(0xED, hv0));
        eb.add_raw_section(RawSection {
            name: ".hvtab_tc0".to_string(),
            sh_type: SHT_PROGBITS,
            sh_flags: SHF_ALLOC | SHF_EXECINSTR,
            sh_addr: hvtab_addr,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: hvtab,
        });

        let elf = eb.build();

        // Without config bindings: shared tables attributed conservatively to both CPU0 & CPU1.
        let rep = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
        assert_eq!(rep.isrs.len(), 4);
        assert_eq!(rep.traps.len(), 3);
        assert_eq!(rep.isrs[0].symbol, "isr_via_j");
        assert_eq!(rep.isrs[0].priority, 1);
        assert_eq!(rep.isrs[0].worst_csa_frames, 1); // hardware entry only
        assert_eq!(rep.isrs[1].symbol, "isr_via_ja");
        assert_eq!(rep.isrs[1].priority, 2);
        assert_eq!(rep.isrs[1].worst_csa_frames, 1);
        assert_eq!(rep.isrs[2].symbol, "isr_via_call");
        assert_eq!(rep.isrs[2].priority, 3);
        assert_eq!(rep.isrs[2].worst_csa_frames, 2); // hardware entry + CALL32
        assert_eq!(rep.isrs[3].symbol, "isr_via_calla");
        assert_eq!(rep.isrs[3].priority, 4);
        assert_eq!(rep.isrs[3].worst_csa_frames, 2); // hardware entry + CALLA32

        assert_eq!(rep.cores.len(), 2);
        // Both cores get all 4 ISRs (32+48+64+80 = 224) + worst trap (hv0 = 200) = 424 B ISTACK
        assert_eq!(rep.cores[0].worst_istack_bytes, 224 + 200);
        assert_eq!(rep.cores[1].worst_istack_bytes, 224 + 200);
        assert!(
            rep.diagnostics
                .iter()
                .any(|d| d.contains(".inttab_tc0") && d.contains("conservatively attributed")),
            "expected shared vector table diagnostic, got: {:?}",
            rep.diagnostics
        );

        // With config isr_cores bindings: route isr_via_j/ja to cpu0, isr_via_call/calla to cpu1.
        let cfg = parse_config_json(
            r#"{
                "isr_cores": {
                    "isr_via_j": "cpu0",
                    "isr_via_ja": 0,
                    "isr_via_call": ["cpu1"],
                    "isr_via_calla": [1]
                }
            }"#,
        )
        .unwrap();
        let rep_bound = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert_eq!(rep_bound.cores[0].worst_isr_stack_bytes, 32 + 48);
        assert_eq!(rep_bound.cores[1].worst_isr_stack_bytes, 64 + 80);
    }

    #[test]
    fn test_bounded_recursion_self_and_mutual_passes_strict() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x1000;
        // main (0x1000, 6B): call fact (+6) ; ret
        let call_fact = encode_tricore_rel24(0x6D, 0x1000, 0x1006);
        let mut main_code = call_fact.to_vec();
        main_code.extend_from_slice(&[0x00, 0x90]);
        let main_addr = eb.add_func("rust_main", &main_code);

        // fact (0x1006, 6B): call fact (0) ; ret
        let call_self = encode_tricore_rel24(0x6D, 0x1006, 0x1006);
        let mut fact_code = call_self.to_vec();
        fact_code.extend_from_slice(&[0x00, 0x90]);
        let fact_addr = eb.add_func("fact", &fact_code);

        // ping (0x100C, 6B) -> pong (0x1012, 6B) -> ping (0x100C)
        let call_pong = encode_tricore_rel24(0x6D, 0x100C, 0x1012);
        let mut ping_code = call_pong.to_vec();
        ping_code.extend_from_slice(&[0x00, 0x90]);
        let ping_addr = eb.add_func("ping", &ping_code);

        let call_ping = encode_tricore_rel24(0x6D, 0x1012, 0x100C);
        let mut pong_code = call_ping.to_vec();
        pong_code.extend_from_slice(&[0x00, 0x90]);
        let pong_addr = eb.add_func("pong", &pong_code);

        eb.add_stack_size(main_addr, 16);
        eb.add_stack_size(fact_addr, 32);
        eb.add_stack_size(ping_addr, 40);
        eb.add_stack_size(pong_addr, 24);
        let elf = eb.build();

        // Without recursion_bounds: strict fails with 2 recursive SCCs.
        let unbounded = analyze_elf_with_config(
            &elf,
            &AnalyzerConfig {
                entries: vec!["rust_main".into(), "ping".into()],
                strict: true,
                ..AnalyzerConfig::default()
            },
        )
        .unwrap();
        assert!(!unbounded.strict_passed());
        assert_eq!(unbounded.recursive_sccs.len(), 2);

        // With recursion_bounds: fact<=4, ping<=2 -> deterministic stack/CSA and strict passes!
        let cfg = parse_config_json(
            r#"{
                "entries": ["rust_main", "ping"],
                "recursion_bounds": {"fact": 4, "ping": 2},
                "strict": true
            }"#,
        )
        .unwrap();
        let bounded = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert!(bounded.strict_passed());
        assert!(bounded.recursive_sccs.is_empty());

        // rust_main (16) + 4 * fact (32) = 144 B; CSA = 1 (main->fact) + 3 (fact->fact) = 4
        assert_eq!(bounded.entries[0].entry, "rust_main");
        assert_eq!(bounded.entries[0].worst_stack_bytes, 16 + 4 * 32);
        assert_eq!(bounded.entries[0].worst_csa_frames, 4);
        assert!(!bounded.entries[0].has_cycle);
        assert_eq!(
            bounded.entries[0].critical_chain,
            vec!["rust_main", "fact", "fact", "fact", "fact"]
        );

        // ping (40) -> pong (24) -> ping (40) -> pong (24) = 128 B; CSA = 3
        assert_eq!(bounded.entries[1].entry, "ping");
        assert_eq!(bounded.entries[1].worst_stack_bytes, 2 * (40 + 24));
        assert_eq!(bounded.entries[1].worst_csa_frames, 3);
        assert!(!bounded.entries[1].has_cycle);

        // Zero recursion bound must be rejected by config parser.
        assert!(parse_config_json(r#"{"recursion_bounds": {"fact": 0}}"#).is_err());
    }

    #[test]
    fn test_per_core_deterministic_json_csv_and_sarif_rendering() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x8000_4000;
        let m0 = eb.add_func("rust_main", &[0x00, 0x90]);
        let isr0 = eb.add_func("isr_fast", &[0x00, 0x90]);
        eb.add_stack_size(m0, 1024);
        eb.add_stack_size(isr0, 512);
        eb.add_abs_sym("__USTACK0_END", 0x7000_8000);
        eb.add_abs_sym("__USTACK0", 0x7000_8000 + 2048);
        eb.add_abs_sym("__ISTACK0_END", 0x7000_4000);
        eb.add_abs_sym("__ISTACK0", 0x7000_4000 + 256); // 512 > 256 -> ISTACK fail
        eb.add_abs_sym("__CSA0_BEGIN", 0x7000_0000);
        eb.add_abs_sym("__CSA0_END", 0x7000_0400);

        let cfg = AnalyzerConfig {
            isrs: vec![IsrSpec {
                symbol: "isr_fast".into(),
                priority: 4,
            }],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&eb.build(), &cfg).unwrap();
        assert!(!report.budget_passed());

        let json1 = render_json(&report);
        let json2 = render_json(&report);
        assert_eq!(json1, json2);
        let parsed_json = parse_json(&json1).expect("per-core JSON must be valid");
        assert!(matches!(parsed_json, JsonValue::Object(_)));
        assert!(json1.contains("\"cores\": ["));
        assert!(json1.contains("\"worst_ustack_bytes\": 1024"));
        assert!(json1.contains("\"worst_istack_bytes\": 512"));
        assert!(json1.contains("\"istack_passed\": false"));

        let csv1 = render_csv(&report);
        let csv2 = render_csv(&report);
        assert_eq!(csv1, csv2);
        assert!(csv1.contains("core_ustack,cpu0,,,1024,0,,,2048,16,"));
        assert!(csv1.contains("core_istack,cpu0,,,512,1,,,256,16,,false,false,false,false,fail,"));

        let sarif1 = render_sarif(&report, Some("fw.elf"));
        let sarif2 = render_sarif(&report, Some("fw.elf"));
        assert_eq!(sarif1, sarif2);
        let parsed_sarif = parse_json(&sarif1).expect("per-core SARIF must be valid");
        assert!(matches!(parsed_sarif, JsonValue::Object(_)));
        assert!(sarif1.contains("RUSTAUTO-STACK-009"));
        assert!(sarif1.contains("RUSTAUTO-STACK-011"));
    }

    #[test]
    fn test_bounded_recursion_diamond_dag_linear_time_and_exact_chain() {
        const DEPTH: usize = 22;
        const BASE_ADDR: u32 = 0x8000_0000;
        const FUNC_SIZE: u32 = 12;

        // 1 (rust_main) + 22 * 2 (l{d}_a, l{d}_b) + 1 (rec_leaf) = 46 functions
        let total_funcs = 1 + DEPTH * 2 + 1;
        let leaf_idx = total_funcs - 1;
        let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

        let mut names = Vec::with_capacity(total_funcs);
        names.push("rust_main".to_string());
        for d in 0..DEPTH {
            names.push(format!("l{d:02}_a"));
            names.push(format!("l{d:02}_b"));
        }
        names.push("rec_leaf".to_string());

        let mut eb = ElfBuilder::new(EM_TRICORE);
        for (idx, name) in names.iter().enumerate() {
            let pc = addr_of(idx);
            let mut code = Vec::with_capacity(FUNC_SIZE as usize);
            if idx == 0 {
                // rust_main -> l00_a, l00_b ; ret
                code.extend_from_slice(&encode_tricore_call32(pc, addr_of(1)));
                code.extend_from_slice(&encode_tricore_call32(pc + 4, addr_of(2)));
                code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                eb.add_stack_size(pc, 16);
            } else if idx == leaf_idx {
                // rec_leaf -> rec_leaf ; ret
                code.extend_from_slice(&encode_tricore_call32(pc, addr_of(leaf_idx)));
                code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
                eb.add_stack_size(pc, 40);
            } else {
                let d = (idx - 1) / 2;
                let is_a = (idx - 1) % 2 == 0;
                if d + 1 < DEPTH {
                    let next_a = addr_of(1 + (d + 1) * 2);
                    let next_b = addr_of(1 + (d + 1) * 2 + 1);
                    code.extend_from_slice(&encode_tricore_call32(pc, next_a));
                    code.extend_from_slice(&encode_tricore_call32(pc + 4, next_b));
                    code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                } else {
                    code.extend_from_slice(&encode_tricore_call32(pc, addr_of(leaf_idx)));
                    code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
                }
                eb.add_stack_size(pc, if is_a { 32 } else { 16 });
            }
            eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
        }

        let elf = eb.build();
        let mut recursion_bounds = BTreeMap::new();
        recursion_bounds.insert("rec_leaf".to_string(), 4);
        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            recursion_bounds,
            strict: true,
            ..AnalyzerConfig::default()
        };

        let start = std::time::Instant::now();
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        let elapsed = start.elapsed();

        assert!(report.strict_passed());
        assert!(report.recursive_sccs.is_empty());
        assert_eq!(report.entries.len(), 1);
        let entry = &report.entries[0];
        assert!(!entry.has_cycle);
        assert_eq!(entry.worst_stack_bytes, 16 + (DEPTH as u64) * 32 + 4 * 40);
        // 1 (rust_main->l00_a) + (DEPTH-1) (between levels) + 1 (l21_a->rec_leaf) + 3 (self-calls)
        assert_eq!(entry.worst_csa_frames, (DEPTH as u64) + 1 + 3);

        let mut expected_chain = Vec::with_capacity(1 + DEPTH + 4);
        expected_chain.push("rust_main".to_string());
        for d in 0..DEPTH {
            expected_chain.push(format!("l{d:02}_a"));
        }
        for _ in 0..4 {
            expected_chain.push("rec_leaf".to_string());
        }
        assert_eq!(entry.critical_chain, expected_chain);
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "bounded 22-stage diamond DAG should run in linear time, took {elapsed:?}"
        );
    }

    #[test]
    fn test_bounded_mutual_recursion_multiple_entries_no_cache_poisoning() {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x1000;
        // entry_a (0x1000, 6B): call ping (0x100C) ; ret
        let mut entry_a_code = encode_tricore_rel24(0x6D, 0x1000, 0x100C).to_vec();
        entry_a_code.extend_from_slice(&[0x00, 0x90]);
        let entry_a_addr = eb.add_func("entry_a", &entry_a_code);

        // entry_b (0x1006, 6B): call pong (0x1012) ; ret
        let mut entry_b_code = encode_tricore_rel24(0x6D, 0x1006, 0x1012).to_vec();
        entry_b_code.extend_from_slice(&[0x00, 0x90]);
        let entry_b_addr = eb.add_func("entry_b", &entry_b_code);

        // ping (0x100C, 6B): call pong (0x1012) ; ret
        let mut ping_code = encode_tricore_rel24(0x6D, 0x100C, 0x1012).to_vec();
        ping_code.extend_from_slice(&[0x00, 0x90]);
        let ping_addr = eb.add_func("ping", &ping_code);

        // pong (0x1012, 6B): call ping (0x100C) ; ret
        let mut pong_code = encode_tricore_rel24(0x6D, 0x1012, 0x100C).to_vec();
        pong_code.extend_from_slice(&[0x00, 0x90]);
        let pong_addr = eb.add_func("pong", &pong_code);

        eb.add_stack_size(entry_a_addr, 16);
        eb.add_stack_size(entry_b_addr, 12);
        eb.add_stack_size(ping_addr, 40);
        eb.add_stack_size(pong_addr, 24);
        let elf = eb.build();

        let mut recursion_bounds = BTreeMap::new();
        recursion_bounds.insert("ping".to_string(), 2);
        let cfg = AnalyzerConfig {
            entries: vec![
                "entry_a".to_string(),
                "entry_b".to_string(),
                "ping".to_string(),
                "pong".to_string(),
            ],
            recursion_bounds,
            strict: true,
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert!(report.strict_passed());
        assert!(report.recursive_sccs.is_empty());

        // entry_a -> ping -> pong -> ping -> pong
        assert_eq!(report.entries[0].entry, "entry_a");
        assert_eq!(report.entries[0].worst_stack_bytes, 16 + 2 * (40 + 24));
        assert_eq!(report.entries[0].worst_csa_frames, 4);
        assert_eq!(
            report.entries[0].critical_chain,
            vec!["entry_a", "ping", "pong", "ping", "pong"]
        );

        // entry_b -> pong -> ping -> pong -> ping -> pong (pong must not be poisoned by entry_a)
        assert_eq!(report.entries[1].entry, "entry_b");
        assert_eq!(report.entries[1].worst_stack_bytes, 12 + 3 * 24 + 2 * 40);
        assert_eq!(report.entries[1].worst_csa_frames, 5);
        assert_eq!(
            report.entries[1].critical_chain,
            vec!["entry_b", "pong", "ping", "pong", "ping", "pong"]
        );

        // Direct cached root hits for ping and pong
        assert_eq!(report.entries[2].entry, "ping");
        assert_eq!(report.entries[2].worst_stack_bytes, 2 * (40 + 24));
        assert_eq!(report.entries[2].worst_csa_frames, 3);
        assert_eq!(
            report.entries[2].critical_chain,
            vec!["ping", "pong", "ping", "pong"]
        );

        assert_eq!(report.entries[3].entry, "pong");
        assert_eq!(report.entries[3].worst_stack_bytes, 3 * 24 + 2 * 40);
        assert_eq!(report.entries[3].worst_csa_frames, 4);
        assert_eq!(
            report.entries[3].critical_chain,
            vec!["pong", "ping", "pong", "ping", "pong"]
        );
    }

    #[test]
    fn test_chained_bounded_sccs_preserve_exact_costs_and_chains() {
        const BASE_ADDR: u32 = 0x8000_0000;
        const FUNC_SIZE: u32 = 12;
        let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

        // 0: root_a -> d1_hi, d1_lo
        // 1: root_b -> d1_hi (hits cached DAG node above both SCCs)
        // 2: root_c -> scc1 (hits cached first bounded SCC directly)
        // 3: d1_hi -> scc1
        // 4: d1_lo -> scc1
        // 5: scc1 -> scc1, mid (bounded: 3)
        // 6: mid -> d2_hi, d2_lo
        // 7: d2_hi -> scc2
        // 8: d2_lo -> scc2
        // 9: scc2 -> scc2, leaf (bounded: 2)
        // 10: leaf -> ret
        let names = [
            "root_a", "root_b", "root_c", "d1_hi", "d1_lo", "scc1", "mid", "d2_hi", "d2_lo",
            "scc2", "leaf",
        ];
        let stacks = [16u64, 20, 8, 32, 12, 40, 24, 28, 10, 36, 14];
        let edges: &[&[usize]] = &[
            &[3, 4],
            &[3],
            &[5],
            &[5],
            &[5],
            &[5, 6],
            &[7, 8],
            &[9],
            &[9],
            &[9, 10],
            &[],
        ];

        let mut eb = ElfBuilder::new(EM_TRICORE);
        for (idx, name) in names.iter().enumerate() {
            let pc = addr_of(idx);
            let mut code = Vec::with_capacity(FUNC_SIZE as usize);
            let mut off = 0u32;
            for &callee in edges[idx] {
                code.extend_from_slice(&encode_tricore_call32(pc + off, addr_of(callee)));
                off += 4;
            }
            while code.len() < FUNC_SIZE as usize {
                code.extend_from_slice(&[0x00, 0x90]);
            }
            eb.add_stack_size(pc, stacks[idx]);
            eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
        }

        let elf = eb.build();
        let mut recursion_bounds = BTreeMap::new();
        recursion_bounds.insert("scc1".to_string(), 3);
        recursion_bounds.insert("scc2".to_string(), 2);
        let cfg = AnalyzerConfig {
            entries: vec![
                "root_a".to_string(),
                "root_b".to_string(),
                "root_c".to_string(),
            ],
            recursion_bounds,
            strict: true,
            ..AnalyzerConfig::default()
        };

        let report = analyze_elf_with_config(&elf, &cfg).unwrap();
        assert!(report.strict_passed());
        assert!(report.recursive_sccs.is_empty());

        // scc2 (2x36) + leaf (14) = 86; CSA: scc2->scc2 (1) + scc2->leaf (1) = 2
        // mid (24) + d2_hi (28) + 86 = 138; CSA: +2 = 4
        // scc1 (3x40) + 138 = 258; CSA: 2 (self) + 1 (scc1->mid) + 4 = 7
        // d1_hi (32) + 258 = 290; CSA: +1 = 8
        let scc1_stack = 3 * 40 + 24 + 28 + 2 * 36 + 14;
        let scc1_csa = 2 + 1 + 1 + 1 + 1 + 1;
        assert_eq!(report.entries[0].worst_stack_bytes, 16 + 32 + scc1_stack);
        assert_eq!(report.entries[0].worst_csa_frames, 2 + scc1_csa);
        assert_eq!(
            report.entries[0].critical_chain,
            vec![
                "root_a", "d1_hi", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
            ]
        );

        assert_eq!(report.entries[1].worst_stack_bytes, 20 + 32 + scc1_stack);
        assert_eq!(report.entries[1].worst_csa_frames, 2 + scc1_csa);
        assert_eq!(
            report.entries[1].critical_chain,
            vec![
                "root_b", "d1_hi", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
            ]
        );

        assert_eq!(report.entries[2].worst_stack_bytes, 8 + scc1_stack);
        assert_eq!(report.entries[2].worst_csa_frames, 1 + scc1_csa);
        assert_eq!(
            report.entries[2].critical_chain,
            vec![
                "root_c", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
            ]
        );
    }

    #[test]
    fn test_bounded_overflow_error_leaves_scratch_clean_for_subsequent_roots() {
        let make_func = |name: &str, frame_bytes: u64, callee: &str| FuncInfo {
            name: name.to_string(),
            addr: 0,
            size: 4,
            frame_bytes,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: false,
            direct_calls: BTreeSet::from([CallEdge {
                target: callee.to_string(),
                kind: CallEdgeKind::Call,
            }]),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        };

        let mut funcs = BTreeMap::new();
        funcs.insert(
            "bad_root".to_string(),
            make_func("bad_root", 16, "overflow_rec"),
        );
        funcs.insert(
            "overflow_rec".to_string(),
            make_func("overflow_rec", u64::MAX - 8, "overflow_rec"),
        );
        funcs.insert("ok_root".to_string(), make_func("ok_root", 24, "ok_rec"));
        funcs.insert("ok_rec".to_string(), make_func("ok_rec", 32, "ok_rec"));

        let graph = CallGraph::from_funcs(&funcs);
        let mut bounds = BTreeMap::new();
        bounds.insert("overflow_rec".to_string(), 2);
        bounds.insert("ok_rec".to_string(), 3);
        let (scc_partition, in_bounded_scc) = graph.compute_scc_partition_with_bounds(&bounds);
        let rec_ctx = RecursionBoundsCtx::build(&graph, &bounds, in_bounded_scc);
        let mut memo = vec![None; graph.len()];
        let mut scratch = WorstScratch::new(graph.len());

        let err = graph
            .compute_worst_root_bounded(
                "bad_root",
                true,
                &scc_partition,
                &mut memo,
                &rec_ctx,
                &mut scratch,
            )
            .unwrap_err();
        assert!(err.contains("stack usage overflow"));
        assert!(scratch.active_count.iter().all(|&c| c == 0));
        assert!(scratch.active_depth.iter().all(Option::is_none));

        let ok = graph
            .compute_worst_root_bounded(
                "ok_root",
                true,
                &scc_partition,
                &mut memo,
                &rec_ctx,
                &mut scratch,
            )
            .unwrap();
        assert_eq!(ok.stack_bytes, 24 + 3 * 32);
        assert_eq!(ok.total_csa(), 3);
        assert_eq!(ok.chain, vec!["ok_root", "ok_rec", "ok_rec", "ok_rec"]);
    }

    #[test]
    fn resolve_indirect_key_preserves_disambiguated_sym_at_addr() {
        let mut funcs = BTreeMap::new();
        funcs.insert(
            "helper@0x80001000".to_string(),
            FuncInfo {
                name: "helper@0x80001000".to_string(),
                addr: 0x8000_1000,
                size: 16,
                frame_bytes: 0,
                has_stack_size: false,
                stack_size_source: StackSizeSource::Unknown,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        assert_eq!(
            resolve_indirect_key("helper@0x80001000", &funcs),
            ("helper@0x80001000", None)
        );
        assert_eq!(
            resolve_indirect_key("helper@0x80001000@0x10", &funcs),
            ("helper@0x80001000", Some(0x10))
        );
        assert_eq!(
            resolve_indirect_key("dispatch@0x20", &funcs),
            ("dispatch", Some(0x20))
        );
    }
}
