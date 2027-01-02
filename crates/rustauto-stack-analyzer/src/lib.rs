//! Zero-dependency static worst-case stack-usage and call-graph analyzer for
//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 objects/executables.

pub use rustauto_targets::json::MAX_JSON_DEPTH;
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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
    pub max_delta_ustack_bytes: Option<u64>,
    pub max_delta_istack_bytes: Option<u64>,
    pub max_delta_csa_frames: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreReport {
    pub core_id: u8,
    pub name: String,
    pub unified_stack: bool,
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
    pub fn worst_total_stack_bytes(&self) -> u64 {
        if self.unified_stack {
            self.worst_ustack_bytes
                .saturating_add(self.worst_istack_bytes)
        } else {
            self.worst_ustack_bytes.max(self.worst_istack_bytes)
        }
    }

    pub fn ustack_passed(&self) -> bool {
        let usage = if self.unified_stack {
            self.worst_ustack_bytes
                .saturating_add(self.worst_istack_bytes)
        } else {
            self.worst_ustack_bytes
        };
        self.effective_ustack_budget_bytes
            .is_none_or(|limit| usage <= limit)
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
    pub max_delta_stack: Option<u64>,
    pub max_delta_csa: Option<u64>,
    pub strict: bool,
}

impl AnalyzerConfig {
    /// Returns true if any system-level or per-core delta gate is configured.
    pub fn has_delta_gates(&self) -> bool {
        self.max_delta_stack.is_some()
            || self.max_delta_csa.is_some()
            || self.cores.values().any(|c| {
                c.max_delta_ustack_bytes.is_some()
                    || c.max_delta_istack_bytes.is_some()
                    || c.max_delta_csa_frames.is_some()
            })
    }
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

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
mod decode;
mod diff;
mod graph;
mod report;
#[cfg(test)]
mod tests;

pub use decode::{
    decode_rh850_calls, decode_rh850_calls_with_rodata, decode_tricore_calls,
    decode_tricore_calls_with_rodata, decode_uleb128, detect_rh850_dynamic_stack,
    detect_tricore_dynamic_stack, estimate_rh850_frame_bytes, estimate_tricore_frame_bytes,
};
use decode::{
    decode_rh850_calls_and_dynamic_with_rodata, decode_tricore_calls_and_dynamic_with_rodata,
    discover_rh850_vectors, discover_tricore_vectors, parse_rh850_vector_section_kind,
    parse_vector_section_kind, section_slice,
};
pub use diff::{
    CoreDiff, DeltaGateEvaluation, DeltaViolation, DeltaViolationKind, DiffStatus, EntryDiff,
    FunctionDiff, FunctionDiffStatus, FunctionDiffSummary, IsrDiff, StackDiffReport, TrapDiff,
    compute_stack_diff, evaluate_delta_gates, parse_analysis_report_json,
};
use graph::{CallGraph, RecursionBoundsCtx, WorstScratch};
pub use report::{
    render_csv, render_csv_with_options, render_diff_csv, render_diff_csv_with_options,
    render_diff_human, render_diff_human_with_options, render_diff_json,
    render_diff_json_with_options, render_diff_sarif, render_diff_sarif_with_options, render_dot,
    render_dot_with_options, render_json, render_json_with_options, render_sarif,
    render_sarif_with_options,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchProfile {
    TriCore,
    Rh850,
}

impl ArchProfile {
    fn from_machine(e_machine: u16) -> Result<Self, String> {
        match e_machine {
            EM_TRICORE => Ok(Self::TriCore),
            EM_V800 => Ok(Self::Rh850),
            _ => Err(format!(
                "Unsupported e_machine {e_machine} (expected EM_TRICORE=44 or EM_V800=36)"
            )),
        }
    }

    fn is_tricore(self) -> bool {
        self == Self::TriCore
    }

    fn is_rh850(self) -> bool {
        self == Self::Rh850
    }

    fn name(self) -> &'static str {
        match self {
            Self::TriCore => "tricore",
            Self::Rh850 => "rh850",
        }
    }

    fn core_label(self, core_id: u8) -> String {
        match self {
            Self::TriCore => format!("cpu{core_id}"),
            Self::Rh850 => format!("pe{core_id}"),
        }
    }

    fn has_split_interrupt_stack_default(self) -> bool {
        self.is_tricore()
    }

    fn max_core_id(self) -> u8 {
        match self {
            Self::TriCore => 5,
            Self::Rh850 => 3,
        }
    }

    fn primary_entry_candidates(self) -> &'static [&'static str] {
        match self {
            Self::TriCore => &["rust_main", "main", "_start"],
            Self::Rh850 => &["rust_main", "_rust_main", "main", "_main", "_start"],
        }
    }

    fn single_core_entry_candidates(self) -> &'static [&'static str] {
        match self {
            Self::TriCore => &["_start", "main", "rust_main"],
            Self::Rh850 => &["_start", "main", "_main", "rust_main", "_rust_main"],
        }
    }

    fn secondary_core_range(self) -> std::ops::RangeInclusive<u8> {
        1..=self.max_core_id()
    }

    fn secondary_main_for_core(
        self,
        core_id: u8,
        funcs: &BTreeMap<String, FuncInfo>,
    ) -> Option<String> {
        if core_id == 0 {
            return None;
        }
        match self {
            Self::TriCore => {
                let sym = format!("rust_main_core{core_id}");
                funcs.contains_key(&sym).then_some(sym)
            }
            Self::Rh850 => {
                let sym = format!("rust_main_pe{core_id}");
                if funcs.contains_key(&sym) {
                    return Some(sym);
                }
                let ccrh_sym = format!("_rust_main_pe{core_id}");
                funcs.contains_key(&ccrh_sym).then_some(ccrh_sym)
            }
        }
    }

    fn has_secondary_main(self, funcs: &BTreeMap<String, FuncInfo>) -> bool {
        self.secondary_core_range()
            .any(|c| self.secondary_main_for_core(c, funcs).is_some())
    }
}

fn validate_config_symbols(
    cfg: &AnalyzerConfig,
    funcs: &BTreeMap<String, FuncInfo>,
    arch: ArchProfile,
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
    let max_core = arch.max_core_id();
    for (&core_id, core_cfg) in &cfg.cores {
        if core_id > max_core {
            return Err(format!(
                "core id {core_id} in configuration 'cores' out of range for {}: expected 0..={max_core}",
                arch.name()
            ));
        }
        let core_label = arch.core_label(core_id);
        for entry in &core_cfg.entries {
            if !funcs.contains_key(entry) {
                missing.push((entry.clone(), format!("cores.{core_label}.entries")));
            }
        }
        for isr in &core_cfg.isrs {
            if !funcs.contains_key(&isr.symbol) {
                missing.push((
                    isr.symbol.clone(),
                    format!("cores.{core_label}.isrs (priority {})", isr.priority),
                ));
            }
        }
    }
    for (sym, cids) in &cfg.isr_cores {
        for &core_id in cids {
            if core_id > max_core {
                return Err(format!(
                    "core id {core_id} in configuration 'isr_cores.{sym}' out of range for {}: expected 0..={max_core}",
                    arch.name()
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

fn parse_core_id_str(s: &str) -> Result<u8, String> {
    let trimmed = s.trim().to_ascii_lowercase();
    let num_str = trimmed
        .strip_prefix("core")
        .or_else(|| trimmed.strip_prefix("cpu"))
        .or_else(|| trimmed.strip_prefix("pe"))
        .or_else(|| trimmed.strip_prefix("tc"))
        .unwrap_or(&trimmed);
    if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid core identifier '{s}': expected 0..=255 or 'pe0'/'core0'/'cpu0'/'tc0'"
        ));
    }
    let id: u8 = num_str
        .parse()
        .map_err(|_| format!("core identifier '{s}' out of range: expected core id 0..=255"))?;
    Ok(id)
}

fn parse_core_id_json(v: &JsonValue, ctx: &str) -> Result<u8, String> {
    match v {
        JsonValue::Number(_) => {
            let n = v.as_u64().ok_or_else(|| {
                format!("{ctx} must be a core id 0..=255 or 'pe0'/'core0'/'cpu0'/'tc0'")
            })?;
            u8::try_from(n)
                .map_err(|_| format!("{ctx} core id {n} out of range (expected 0..=255)"))
        }
        JsonValue::String(s) => parse_core_id_str(s),
        _ => Err(format!(
            "{ctx} must be a core id 0..=255 or 'pe0'/'core0'/'cpu0'/'tc0'"
        )),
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
                            (
                                "max_delta_ustack_bytes" | "max_delta_ustack",
                                val @ JsonValue::Number(_),
                            ) => {
                                let Some(b) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.max_delta_ustack_bytes = Some(b);
                            }
                            ("max_delta_ustack_bytes" | "max_delta_ustack", JsonValue::Null) => {
                                core_cfg.max_delta_ustack_bytes = None;
                            }
                            (
                                "max_delta_istack_bytes" | "max_delta_istack",
                                val @ JsonValue::Number(_),
                            ) => {
                                let Some(b) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.max_delta_istack_bytes = Some(b);
                            }
                            ("max_delta_istack_bytes" | "max_delta_istack", JsonValue::Null) => {
                                core_cfg.max_delta_istack_bytes = None;
                            }
                            (
                                "max_delta_csa_frames" | "max_delta_csa",
                                val @ JsonValue::Number(_),
                            ) => {
                                let Some(c) = val.as_u64() else {
                                    return Err(format!(
                                        "cores['{core_key}'].{ck} must be a non-negative integer"
                                    ));
                                };
                                core_cfg.max_delta_csa_frames = Some(c);
                            }
                            ("max_delta_csa_frames" | "max_delta_csa", JsonValue::Null) => {
                                core_cfg.max_delta_csa_frames = None;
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
            "max_delta_stack" => match v {
                val @ JsonValue::Number(_) => {
                    let Some(b) = val.as_u64() else {
                        return Err(
                            "config 'max_delta_stack' must be a non-negative integer".to_string()
                        );
                    };
                    cfg.max_delta_stack = Some(b);
                }
                JsonValue::Null => cfg.max_delta_stack = None,
                other => {
                    return Err(format!(
                        "config 'max_delta_stack' must be a non-negative integer or null (got {})",
                        json_type_name(&other)
                    ));
                }
            },
            "max_delta_csa" => match v {
                val @ JsonValue::Number(_) => {
                    let Some(c) = val.as_u64() else {
                        return Err(
                            "config 'max_delta_csa' must be a non-negative integer".to_string()
                        );
                    };
                    cfg.max_delta_csa = Some(c);
                }
                JsonValue::Null => cfg.max_delta_csa = None,
                other => {
                    return Err(format!(
                        "config 'max_delta_csa' must be a non-negative integer or null (got {})",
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
                     cores, max_stack, max_csa, max_delta_stack, max_delta_csa, strict"
                ));
            }
        }
    }
    Ok(cfg)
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

const CORE_USTACK_SECS: [&[&str]; 6] = [
    &[".ustack_tc0", ".ustack0", ".ustack"],
    &[".ustack_tc1", ".ustack1"],
    &[".ustack_tc2", ".ustack2"],
    &[".ustack_tc3", ".ustack3"],
    &[".ustack_tc4", ".ustack4"],
    &[".ustack_tc5", ".ustack5"],
];

const CORE_ISTACK_SECS: [&[&str]; 6] = [
    &[".istack_tc0", ".istack0", ".istack"],
    &[".istack_tc1", ".istack1"],
    &[".istack_tc2", ".istack2"],
    &[".istack_tc3", ".istack3"],
    &[".istack_tc4", ".istack4"],
    &[".istack_tc5", ".istack5"],
];

const CORE_CSA_SECS: [&[&str]; 6] = [
    &[".csa_tc0", ".csa0"],
    &[".csa_tc1", ".csa1"],
    &[".csa_tc2", ".csa2"],
    &[".csa_tc3", ".csa3"],
    &[".csa_tc4", ".csa4"],
    &[".csa_tc5", ".csa5"],
];

const CORE_USTACK_SYMS: [(&str, &str, &str); 6] = [
    ("__USTACK0_END", "__USTACK0", "__USTACK0_SIZE"),
    ("__USTACK1_END", "__USTACK1", "__USTACK1_SIZE"),
    ("__USTACK2_END", "__USTACK2", "__USTACK2_SIZE"),
    ("__USTACK3_END", "__USTACK3", "__USTACK3_SIZE"),
    ("__USTACK4_END", "__USTACK4", "__USTACK4_SIZE"),
    ("__USTACK5_END", "__USTACK5", "__USTACK5_SIZE"),
];

const CORE_ISTACK_SYMS: [(&str, &str, &str); 6] = [
    ("__ISTACK0_END", "__ISTACK0", "__ISTACK0_SIZE"),
    ("__ISTACK1_END", "__ISTACK1", "__ISTACK1_SIZE"),
    ("__ISTACK2_END", "__ISTACK2", "__ISTACK2_SIZE"),
    ("__ISTACK3_END", "__ISTACK3", "__ISTACK3_SIZE"),
    ("__ISTACK4_END", "__ISTACK4", "__ISTACK4_SIZE"),
    ("__ISTACK5_END", "__ISTACK5", "__ISTACK5_SIZE"),
];

const CORE_CSA_SYMS: [(&str, &str, &str, &str); 6] = [
    ("__CSA0_BEGIN", "__CSA0", "__CSA0_END", "__CSA0_SIZE"),
    ("__CSA1_BEGIN", "__CSA1", "__CSA1_END", "__CSA1_SIZE"),
    ("__CSA2_BEGIN", "__CSA2", "__CSA2_END", "__CSA2_SIZE"),
    ("__CSA3_BEGIN", "__CSA3", "__CSA3_END", "__CSA3_SIZE"),
    ("__CSA4_BEGIN", "__CSA4", "__CSA4_END", "__CSA4_SIZE"),
    ("__CSA5_BEGIN", "__CSA5", "__CSA5_END", "__CSA5_SIZE"),
];

const RH850_PE_STACK_SECS: [&[&str]; 4] = [
    &[".stack_pe0", ".stack0"],
    &[".stack_pe1", ".stack1"],
    &[".stack_pe2", ".stack2"],
    &[".stack_pe3", ".stack3"],
];

const RH850_PE_STACK_SYMS: [(&str, &str, &str, &str, &str); 4] = [
    (
        "__STACK_PE0_BEGIN",
        "__STACK_PE0_END",
        "___STACK_PE0_BEGIN",
        "___STACK_PE0_END",
        "__STACK_PE0_SIZE",
    ),
    (
        "__STACK_PE1_BEGIN",
        "__STACK_PE1_END",
        "___STACK_PE1_BEGIN",
        "___STACK_PE1_END",
        "__STACK_PE1_SIZE",
    ),
    (
        "__STACK_PE2_BEGIN",
        "__STACK_PE2_END",
        "___STACK_PE2_BEGIN",
        "___STACK_PE2_END",
        "__STACK_PE2_SIZE",
    ),
    (
        "__STACK_PE3_BEGIN",
        "__STACK_PE3_END",
        "___STACK_PE3_BEGIN",
        "___STACK_PE3_END",
        "__STACK_PE3_SIZE",
    ),
];

struct ElfBudgetIndex<'a> {
    sections: HashMap<&'a str, u64>,
    syms: HashMap<&'a str, u32>,
}

impl<'a> ElfBudgetIndex<'a> {
    fn build(sections: &'a [Elf32Shdr], syms: &'a [Elf32Sym], arch: ArchProfile) -> Self {
        let is_tricore = arch.is_tricore();
        let is_rh850 = arch.is_rh850();
        let mut budget_sections = HashMap::new();
        for s in sections {
            if s.sh_size > 0
                && (s.name == ".stack"
                    || (is_tricore
                        && (s.name.starts_with(".ustack")
                            || s.name.starts_with(".istack")
                            || s.name.starts_with(".csa")))
                    || (is_rh850
                        && (s.name.starts_with(".stack_pe")
                            || matches!(
                                s.name.as_str(),
                                ".stack0" | ".stack1" | ".stack2" | ".stack3"
                            ))))
            {
                budget_sections
                    .entry(s.name.as_str())
                    .or_insert(u64::from(s.sh_size));
            }
        }

        let mut budget_syms = HashMap::new();
        for s in syms {
            if matches!(
                s.name.as_str(),
                "__STACK_BEGIN"
                    | "__STACK_END"
                    | "___STACK_BEGIN"
                    | "___STACK_END"
                    | "__STACK_SIZE"
            ) || (is_tricore
                && (s.name.starts_with("__USTACK")
                    || s.name.starts_with("__ISTACK")
                    || s.name.starts_with("__CSA")))
                || (is_rh850
                    && (s.name.starts_with("__STACK_PE") || s.name.starts_with("___STACK_PE")))
            {
                budget_syms.entry(s.name.as_str()).or_insert(s.st_value);
            }
        }

        Self {
            sections: budget_sections,
            syms: budget_syms,
        }
    }

    fn sym_addr(&self, name: &str) -> Option<u32> {
        self.syms.get(name).copied()
    }

    fn sec_size(&self, names: &[&str]) -> Option<u64> {
        for &name in names {
            if let Some(&sz) = self.sections.get(name) {
                return Some(sz);
            }
        }
        None
    }
}

fn extract_elf_budgets(
    index: &ElfBudgetIndex<'_>,
    arch: ArchProfile,
) -> (Option<u64>, Option<u64>) {
    let stack_budget = index
        .sec_size(&[".stack"])
        .or_else(|| {
            let begin = index
                .sym_addr("__STACK_BEGIN")
                .or_else(|| index.sym_addr("___STACK_BEGIN"))?;
            let end = index
                .sym_addr("__STACK_END")
                .or_else(|| index.sym_addr("___STACK_END"))?;
            let diff = u64::from(begin.abs_diff(end));
            (diff > 0).then_some(diff)
        })
        .or_else(|| {
            index
                .sym_addr("__STACK_SIZE")
                .and_then(|sz| (sz > 0).then_some(u64::from(sz)))
        });

    let csa_budget = if arch.is_tricore() {
        index.sec_size(&[".csa"]).map(|sz| sz / 64).or_else(|| {
            let begin = index.sym_addr("__CSA_BEGIN")?;
            let end = index.sym_addr("__CSA_END")?;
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

fn extract_tricore_core_budgets(index: &ElfBudgetIndex<'_>) -> BTreeMap<u8, CoreElfBudgets> {
    let mut out = BTreeMap::new();
    for core_id in 0u8..=5 {
        let idx = core_id as usize;
        let ustack_sec = index.sec_size(CORE_USTACK_SECS[idx]);
        let ustack_budget_bytes = ustack_sec.or_else(|| {
            let (end_sym, base_sym, size_sym) = CORE_USTACK_SYMS[idx];
            match (index.sym_addr(end_sym), index.sym_addr(base_sym)) {
                (Some(a), Some(b)) => {
                    let diff = u64::from(a.abs_diff(b));
                    (diff > 0).then_some(diff)
                }
                _ => index
                    .sym_addr(size_sym)
                    .and_then(|sz| (sz > 0).then_some(u64::from(sz))),
            }
        });

        let istack_sec = index.sec_size(CORE_ISTACK_SECS[idx]);
        let istack_budget_bytes = istack_sec.or_else(|| {
            let (end_sym, base_sym, size_sym) = CORE_ISTACK_SYMS[idx];
            match (index.sym_addr(end_sym), index.sym_addr(base_sym)) {
                (Some(a), Some(b)) => {
                    let diff = u64::from(a.abs_diff(b));
                    (diff > 0).then_some(diff)
                }
                _ => index
                    .sym_addr(size_sym)
                    .and_then(|sz| (sz > 0).then_some(u64::from(sz))),
            }
        });

        let csa_sec_named = index.sec_size(CORE_CSA_SECS[idx]);
        let csa_sec_fallback = if core_id == 0 {
            index.sec_size(&[".csa"])
        } else {
            None
        };
        let csa_sym_named = {
            let (begin_sym, alt_begin, end_sym, size_sym) = CORE_CSA_SYMS[idx];
            match (
                index
                    .sym_addr(begin_sym)
                    .or_else(|| index.sym_addr(alt_begin)),
                index.sym_addr(end_sym),
            ) {
                (Some(a), Some(b)) => {
                    let frames = u64::from(a.abs_diff(b)) / 64;
                    (frames > 0).then_some(frames)
                }
                _ => index.sym_addr(size_sym).and_then(|sz| {
                    let frames = u64::from(sz) / 64;
                    (frames > 0).then_some(frames)
                }),
            }
        };
        let csa_sym_fallback = if core_id == 0 {
            match (index.sym_addr("__CSA_BEGIN"), index.sym_addr("__CSA_END")) {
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

fn extract_rh850_core_budgets(index: &ElfBudgetIndex<'_>) -> BTreeMap<u8, CoreElfBudgets> {
    let mut out = BTreeMap::new();
    for core_id in 0u8..=3 {
        let idx = core_id as usize;
        let stack_budget_bytes = index.sec_size(RH850_PE_STACK_SECS[idx]).or_else(|| {
            let (begin_sym, end_sym, ccrh_begin, ccrh_end, size_sym) = RH850_PE_STACK_SYMS[idx];
            match (
                index
                    .sym_addr(begin_sym)
                    .or_else(|| index.sym_addr(ccrh_begin)),
                index.sym_addr(end_sym).or_else(|| index.sym_addr(ccrh_end)),
            ) {
                (Some(a), Some(b)) => {
                    let diff = u64::from(a.abs_diff(b));
                    (diff > 0).then_some(diff)
                }
                _ => index
                    .sym_addr(size_sym)
                    .and_then(|sz| (sz > 0).then_some(u64::from(sz))),
            }
        });
        if let Some(bytes) = stack_budget_bytes {
            out.insert(
                core_id,
                CoreElfBudgets {
                    ustack_budget_bytes: Some(bytes),
                    istack_budget_bytes: None,
                    csa_budget_frames: None,
                    has_split_stack_hint: true,
                },
            );
        }
    }
    out
}

#[derive(Debug, Clone)]
pub(crate) struct DiscoveredVector {
    table_kind: VectorTableKind,
    section_name: String,
    table_core: Option<u8>,
    slot_index: u32,
    symbol: String,
    extra_upper_csa: u64,
    extra_lower_csa: u64,
}

/// Analyze a little-endian ELF32 image with full configuration support.
pub fn analyze_elf_with_config(
    bytes: &[u8],
    cfg: &AnalyzerConfig,
) -> Result<AnalysisReport, String> {
    let (hdr, _) = parse_elf32(bytes)?;
    let e_type = hdr.e_type;
    let e_machine = hdr.e_machine;
    let arch = ArchProfile::from_machine(e_machine)?;
    let is_tricore = arch.is_tricore();
    let sections = parse_elf32_sections(bytes, &hdr)?;
    let syms = parse_elf32_symbols(bytes, &sections)?;
    let has_tricore_vectors = is_tricore
        && sections.iter().any(|sh| {
            sh.sh_type == SHT_PROGBITS
                && sh.sh_size >= 32
                && parse_vector_section_kind(&sh.name).is_some()
        });
    let has_rh850_vectors = arch.is_rh850()
        && sections.iter().any(|sh| {
            sh.sh_type == SHT_PROGBITS
                && sh.sh_size >= 4
                && parse_rh850_vector_section_kind(&sh.name).is_some()
        });
    let mut funcs: BTreeMap<String, FuncInfo> = BTreeMap::new();
    let mut func_shndx: HashMap<String, usize> = HashMap::new();
    let mut addr_to_func: BTreeMap<u32, String> = BTreeMap::new();
    let mut addr_to_exec_sym: BTreeMap<u32, String> = BTreeMap::new();
    let mut sec_off_to_func: HashMap<(usize, u32), String> = HashMap::new();
    for sym in &syms {
        if has_tricore_vectors
            && !sym.name.is_empty()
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

    validate_config_symbols(cfg, &funcs, arch)?;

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
    let budget_index = ElfBudgetIndex::build(&sections, &syms, arch);
    let (elf_stack_budget_bytes, elf_csa_budget_frames) = extract_elf_budgets(&budget_index, arch);
    let effective_max_stack_bytes = cfg.max_stack.or(elf_stack_budget_bytes);
    let effective_max_csa_frames = cfg.max_csa.or(elf_csa_budget_frames);

    for (name, fi) in funcs.iter_mut() {
        let addr = fi.addr;
        let size = fi.size;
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
            .get(name)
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
        let (has_svlcx, is_dynamic) = if is_tricore {
            decode_tricore_calls_and_dynamic_with_rodata(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &rodata_sections,
                &mut directs,
                &mut indirect_sites,
            )
        } else {
            let is_dyn = decode_rh850_calls_and_dynamic_with_rodata(
                code,
                addr,
                addr.wrapping_add(size),
                &addr_to_func,
                &rodata_sections,
                &mut directs,
                &mut indirect_sites,
            );
            (false, is_dyn)
        };
        let est_frame = if !fi.has_stack_size {
            if is_tricore {
                estimate_tricore_frame_bytes(code)
            } else {
                estimate_rh850_frame_bytes(code)
            }
        } else {
            None
        };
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

    // Auto-discover architecture-specific vector tables and per-core memory budgets.
    let core_elf_budgets = match arch {
        ArchProfile::TriCore => extract_tricore_core_budgets(&budget_index),
        ArchProfile::Rh850 => extract_rh850_core_budgets(&budget_index),
    };
    let discovered_vectors = if has_tricore_vectors {
        discover_tricore_vectors(bytes, &sections, &addr_to_func, &addr_to_exec_sym)
    } else if has_rh850_vectors {
        discover_rh850_vectors(bytes, &sections, &addr_to_func)
    } else {
        Vec::new()
    };

    // Determine whether multi-core mode is active for the target architecture.
    let has_secondary_main = arch.has_secondary_main(&funcs);
    let has_per_core_budget_hint = core_elf_budgets.values().any(|b| b.has_split_stack_hint);
    let is_multicore_mode = has_per_core_budget_hint
        || has_secondary_main
        || !cfg.cores.is_empty()
        || !cfg.isr_cores.is_empty();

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

    // Determine active cores and per-core entry roots when in multi-core mode.
    let mut active_core_ids: BTreeSet<u8> = BTreeSet::new();
    if is_multicore_mode {
        for (&cid, b) in &core_elf_budgets {
            if b.ustack_budget_bytes.is_some()
                || b.istack_budget_bytes.is_some()
                || b.csa_budget_frames.is_some()
            {
                active_core_ids.insert(cid);
            }
        }
        if arch
            .primary_entry_candidates()
            .iter()
            .any(|cand| funcs.contains_key(*cand))
        {
            active_core_ids.insert(0);
        }
        for c in arch.secondary_core_range() {
            if arch.secondary_main_for_core(c, &funcs).is_some() {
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
    if is_multicore_mode {
        for &cid in &active_core_ids {
            let mut c_entries = Vec::new();
            if let Some(core_cfg) = cfg.cores.get(&cid)
                && !core_cfg.entries.is_empty()
            {
                c_entries.extend(core_cfg.entries.iter().cloned());
            } else if cid == 0 {
                if !cfg.entries.is_empty() {
                    c_entries.extend(cfg.entries.iter().cloned());
                } else {
                    for &cand in arch.primary_entry_candidates() {
                        if funcs.contains_key(cand) {
                            c_entries.push(cand.to_string());
                            break;
                        }
                    }
                }
            } else if let Some(sym) = arch.secondary_main_for_core(cid, &funcs) {
                c_entries.push(sym);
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
            for &cand in arch.single_core_entry_candidates() {
                if funcs.contains_key(cand) {
                    roots.push(cand.to_string());
                }
            }
            for fi in funcs.values() {
                if fi.has_svlcx
                    && !roots.contains(&fi.name)
                    && !effective_isrs.iter().any(|isr| isr.symbol == fi.name)
                    && !discovered_traps.iter().any(|trap| trap.symbol == fi.name)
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

    let reachable = graph.collect_reachable_mask(
        roots
            .iter()
            .map(String::as_str)
            .chain(effective_isrs.iter().map(|spec| spec.symbol.as_str()))
            .chain(discovered_traps.iter().map(|trap| trap.symbol.as_str())),
    );
    let mut unknown_frame_functions = Vec::new();
    let mut dynamic_stack_functions = Vec::new();
    for (id, &is_reachable) in reachable.iter().enumerate() {
        if !is_reachable {
            continue;
        }
        if graph.has_unknown_frame[id] {
            unknown_frame_functions.push(graph.names[id].to_string());
        }
        if graph.has_dynamic_stack[id] {
            dynamic_stack_functions.push(graph.names[id].to_string());
        }
    }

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

    // Compute per-trap worst case (hardware trap entry saves 1 upper CSA on TriCore;
    // RH850 does not use CSA frames).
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
        let wc_upper = if is_tricore {
            res.upper_csa
                .checked_add(1)
                .and_then(|v| v.checked_add(tv.extra_upper_csa))
                .ok_or_else(|| format!("CSA frame count overflow for trap '{}'", tv.symbol))?
        } else {
            0
        };
        let wc_lower = if is_tricore {
            res.lower_csa
                .checked_add(tv.extra_lower_csa)
                .ok_or_else(|| format!("CSA frame count overflow for trap '{}'", tv.symbol))?
        } else {
            0
        };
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

    // Assemble per-core reports when in multi-core mode.
    let mut cores = Vec::new();
    let mut diagnostics = Vec::new();
    if is_multicore_mode {
        let active_vec: Vec<u8> = active_core_ids.iter().copied().collect();
        let active_names: Vec<String> = active_vec.iter().map(|&c| arch.core_label(c)).collect();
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
            let core_label = arch.core_label(cid);
            let c_isr_levels: Vec<IsrLevelReport> = c_levels.into_values().collect();
            let worst_isr_stack_bytes = c_isr_levels
                .iter()
                .try_fold(0u64, |acc, l| acc.checked_add(l.max_stack_bytes))
                .ok_or_else(|| format!("ISR stack overflow on {core_label}"))?;
            let worst_isr_csa_frames = c_isr_levels
                .iter()
                .try_fold(0u64, |acc, l| acc.checked_add(l.max_csa_frames))
                .ok_or_else(|| format!("ISR CSA overflow on {core_label}"))?;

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
                .ok_or_else(|| format!("ISTACK usage overflow on {core_label}"))?;
            let worst_csa_frames = worst_user_csa_frames
                .checked_add(worst_isr_csa_frames)
                .and_then(|v| v.checked_add(worst_trap_csa_frames))
                .ok_or_else(|| format!("CSA usage overflow on {core_label}"))?;

            let elf_b = core_elf_budgets.get(&cid);
            let cfg_b = cfg.cores.get(&cid);
            let elf_ustack_budget_bytes = elf_b.and_then(|b| b.ustack_budget_bytes).or_else(|| {
                if arch.is_rh850() {
                    elf_stack_budget_bytes
                } else {
                    None
                }
            });
            let elf_istack_budget_bytes = elf_b.and_then(|b| b.istack_budget_bytes);
            let elf_csa_budget_frames = elf_b.and_then(|b| b.csa_budget_frames);
            let effective_ustack_budget_bytes = cfg_b
                .and_then(|c| c.ustack_budget_bytes)
                .or(cfg.max_stack)
                .or(elf_ustack_budget_bytes);
            let effective_istack_budget_bytes = cfg_b
                .and_then(|c| c.istack_budget_bytes)
                .or(elf_istack_budget_bytes);
            let effective_csa_budget_frames = if is_tricore {
                cfg_b
                    .and_then(|c| c.csa_budget_frames)
                    .or(cfg.max_csa)
                    .or(elf_csa_budget_frames)
            } else {
                None
            };
            let unified_stack = !arch.has_split_interrupt_stack_default()
                && effective_istack_budget_bytes.is_none();
            if unified_stack {
                let _ = worst_ustack_bytes
                    .checked_add(worst_istack_bytes)
                    .ok_or_else(|| format!("unified stack usage overflow on {core_label}"))?;
            }

            cores.push(CoreReport {
                core_id: cid,
                name: core_label,
                unified_stack,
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
    let worst_trap_stack_bytes = traps.iter().map(|t| t.worst_stack_bytes).max().unwrap_or(0);
    let worst_trap_csa_frames = traps.iter().map(|t| t.worst_csa_frames).max().unwrap_or(0);
    let system_worst_stack_bytes = if !cores.is_empty() && arch.is_rh850() {
        cores
            .iter()
            .map(CoreReport::worst_total_stack_bytes)
            .max()
            .unwrap_or(0)
    } else if !cores.is_empty() {
        max_entry_stack
            .checked_add(isr_stack_sum)
            .ok_or_else(|| "system stack usage overflow".to_string())?
    } else {
        max_entry_stack
            .checked_add(isr_stack_sum)
            .and_then(|v| v.checked_add(worst_trap_stack_bytes))
            .ok_or_else(|| "system stack usage overflow".to_string())?
    };
    let system_worst_csa_frames = if !cores.is_empty() {
        cores.iter().map(|c| c.worst_csa_frames).max().unwrap_or(0)
    } else {
        max_entry_csa
            .checked_add(isr_csa_sum)
            .and_then(|v| v.checked_add(worst_trap_csa_frames))
            .ok_or_else(|| "system CSA frame count overflow".to_string())?
    };

    Ok(AnalysisReport {
        arch: arch.name().to_string(),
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
