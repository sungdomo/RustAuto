use crate::{
    AnalysisReport, AnalyzerConfig, ArchProfile, CoreReport, EM_TRICORE, EM_V800, EntryReport,
    FuncInfo, IsrLevelReport, IsrReport, StackSizeSource, TrapReport, VectorTableKind,
};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};

fn signed_delta(baseline: u64, current: u64) -> i64 {
    (i128::from(current) - i128::from(baseline)).clamp(i128::from(i64::MIN), i128::from(i64::MAX))
        as i64
}

fn json_u64_field(
    obj: &BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<u64, String> {
    let val = obj
        .get(field)
        .ok_or_else(|| format!("{ctx} missing required field '{field}'"))?;
    val.as_u64()
        .ok_or_else(|| format!("{ctx}.{field} must be a non-negative integer"))
}

fn json_opt_u64_field(
    obj: &BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<Option<u64>, String> {
    match obj.get(field) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{ctx}.{field} must be a non-negative integer or null")),
    }
}

fn json_bool_field(
    obj: &BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<bool, String> {
    match obj.get(field) {
        Some(JsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{ctx}.{field} must be a boolean")),
        None => Err(format!("{ctx} missing required field '{field}'")),
    }
}

fn json_opt_bool_field(
    obj: &BTreeMap<String, JsonValue>,
    field: &str,
    default: bool,
    ctx: &str,
) -> Result<bool, String> {
    match obj.get(field) {
        None => Ok(default),
        Some(JsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{ctx}.{field} must be a boolean")),
    }
}

fn json_str_field<'a>(
    obj: &'a BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<&'a str, String> {
    match obj.get(field) {
        Some(JsonValue::String(s)) => Ok(s.as_str()),
        Some(_) => Err(format!("{ctx}.{field} must be a string")),
        None => Err(format!("{ctx} missing required field '{field}'")),
    }
}

fn json_opt_str_array(
    obj: &BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<Vec<String>, String> {
    let Some(val) = obj.get(field) else {
        return Ok(Vec::new());
    };
    let JsonValue::Array(arr) = val else {
        return Err(format!("{ctx}.{field} must be an array of strings"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let JsonValue::String(s) = item else {
            return Err(format!("{ctx}.{field}[{idx}] must be a string"));
        };
        out.push(s.clone());
    }
    Ok(out)
}

fn parse_stack_size_source(s: &str) -> Result<StackSizeSource, String> {
    match s {
        "section" => Ok(StackSizeSource::Section),
        "disasm" => Ok(StackSizeSource::Disasm),
        "override" => Ok(StackSizeSource::Override),
        "dynamic" => Ok(StackSizeSource::Dynamic),
        "unknown" => Ok(StackSizeSource::Unknown),
        other => Err(format!("unknown stack_size_source '{other}'")),
    }
}

fn parse_vector_table_kind(s: &str) -> Result<VectorTableKind, String> {
    match s {
        "trap" => Ok(VectorTableKind::Trap),
        "interrupt" => Ok(VectorTableKind::Interrupt),
        "hv_trap" => Ok(VectorTableKind::HypervisorTrap),
        other => Err(format!("unknown trap table_kind '{other}'")),
    }
}

/// Parse a previously saved `AnalysisReport` JSON snapshot (produced by
/// `render_json` / `--json` / `--json-out`) using the zero-dependency JSON
/// parser. Rejects snapshots with unsupported or inconsistent `e_machine` /
/// `arch` fields or missing raw symbol keys.
pub fn parse_analysis_report_json(input: &str) -> Result<AnalysisReport, String> {
    let root = parse_json(input)?;
    let JsonValue::Object(obj) = root else {
        return Err("baseline JSON root must be an object".to_string());
    };

    if obj.get("mode").and_then(|v| match v {
        JsonValue::String(s) => Some(s.as_str()),
        _ => None,
    }) == Some("diff")
    {
        return Err(
            "baseline JSON is a diff report, not a single-ELF AnalysisReport snapshot".to_string(),
        );
    }

    let arch = json_str_field(&obj, "arch", "baseline")?.to_string();
    let e_machine_u64 = json_u64_field(&obj, "e_machine", "baseline")?;
    let e_machine = u16::try_from(e_machine_u64)
        .map_err(|_| format!("baseline.e_machine {e_machine_u64} overflows u16"))?;
    let profile = ArchProfile::from_machine(e_machine)?;
    if arch != profile.name() {
        return Err(format!(
            "baseline architecture mismatch: arch '{arch}' does not match e_machine {e_machine} (expected '{}')",
            profile.name()
        ));
    }

    let system_worst_stack_bytes = json_u64_field(&obj, "system_worst_stack_bytes", "baseline")?;
    let system_worst_csa_frames = json_u64_field(&obj, "system_worst_csa_frames", "baseline")?;
    let elf_stack_budget_bytes = json_opt_u64_field(&obj, "elf_stack_budget_bytes", "baseline")?;
    let elf_csa_budget_frames = json_opt_u64_field(&obj, "elf_csa_budget_frames", "baseline")?;
    let effective_max_stack_bytes =
        json_opt_u64_field(&obj, "effective_max_stack_bytes", "baseline")?;
    let effective_max_csa_frames =
        json_opt_u64_field(&obj, "effective_max_csa_frames", "baseline")?;

    let Some(JsonValue::Object(funcs_obj)) = obj.get("functions") else {
        return Err(
            "baseline JSON missing required 'functions' object with raw symbol keys".to_string(),
        );
    };

    let mut functions = BTreeMap::new();
    let mut has_demangled_fields = false;
    for (raw_name, val) in funcs_obj {
        if raw_name.is_empty() {
            return Err("baseline.functions contains an empty symbol key".to_string());
        }
        let JsonValue::Object(fo) = val else {
            return Err(format!(
                "baseline.functions['{raw_name}'] must be an object"
            ));
        };
        if fo.contains_key("demangled_name") {
            has_demangled_fields = true;
        }
        let ctx = format!("baseline.functions['{raw_name}']");
        let frame_bytes = json_u64_field(fo, "frame_bytes", &ctx)?;
        let has_svlcx = json_bool_field(fo, "has_svlcx", &ctx)?;
        let stack_size_source = match fo.get("stack_size_source") {
            Some(JsonValue::String(s)) => parse_stack_size_source(s)?,
            Some(_) => return Err(format!("{ctx}.stack_size_source must be a string")),
            None => StackSizeSource::Section,
        };
        let has_stack_size = !matches!(
            stack_size_source,
            StackSizeSource::Unknown | StackSizeSource::Dynamic
        );
        functions.insert(
            raw_name.clone(),
            FuncInfo {
                name: raw_name.clone(),
                addr: 0,
                size: 0,
                frame_bytes,
                has_stack_size,
                stack_size_source,
                has_svlcx,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
    }

    let Some(JsonValue::Array(entries_arr)) = obj.get("entries") else {
        return Err("baseline JSON missing required 'entries' array".to_string());
    };
    let mut entries = Vec::with_capacity(entries_arr.len());
    for (idx, item) in entries_arr.iter().enumerate() {
        let ctx = format!("baseline.entries[{idx}]");
        let JsonValue::Object(eo) = item else {
            return Err(format!("{ctx} must be an object"));
        };
        let entry = json_str_field(eo, "entry", &ctx)?.to_string();
        if entry.is_empty() {
            return Err(format!("{ctx}.entry cannot be empty"));
        }
        let worst_stack_bytes = json_u64_field(eo, "worst_stack_bytes", &ctx)?;
        let worst_csa_frames = json_u64_field(eo, "worst_csa_frames", &ctx)?;
        let worst_upper_csa_frames =
            json_opt_u64_field(eo, "worst_upper_csa_frames", &ctx)?.unwrap_or(0);
        let worst_lower_csa_frames =
            json_opt_u64_field(eo, "worst_lower_csa_frames", &ctx)?.unwrap_or(0);
        let has_cycle = json_opt_bool_field(eo, "has_cycle", false, &ctx)?;
        let unresolved_indirect = json_opt_bool_field(eo, "unresolved_indirect", false, &ctx)?;
        let has_unknown_frame = json_opt_bool_field(eo, "has_unknown_frame", false, &ctx)?;
        let has_dynamic_stack = json_opt_bool_field(eo, "has_dynamic_stack", false, &ctx)?;
        let critical_chain = json_opt_str_array(eo, "critical_chain", &ctx)?;
        entries.push(EntryReport {
            entry,
            worst_stack_bytes,
            worst_csa_frames,
            worst_upper_csa_frames,
            worst_lower_csa_frames,
            critical_chain,
            has_cycle,
            unresolved_indirect,
            has_unknown_frame,
            has_dynamic_stack,
        });
    }

    let Some(JsonValue::Array(isrs_arr)) = obj.get("isrs") else {
        return Err("baseline JSON missing required 'isrs' array".to_string());
    };
    let mut isrs = Vec::with_capacity(isrs_arr.len());
    for (idx, item) in isrs_arr.iter().enumerate() {
        let ctx = format!("baseline.isrs[{idx}]");
        let JsonValue::Object(io) = item else {
            return Err(format!("{ctx} must be an object"));
        };
        let symbol = json_str_field(io, "symbol", &ctx)?.to_string();
        if symbol.is_empty() {
            return Err(format!("{ctx}.symbol cannot be empty"));
        }
        let prio_u64 = json_u64_field(io, "priority", &ctx)?;
        let priority =
            u32::try_from(prio_u64).map_err(|_| format!("{ctx}.priority overflows u32"))?;
        let worst_stack_bytes = json_u64_field(io, "worst_stack_bytes", &ctx)?;
        let worst_csa_frames = json_u64_field(io, "worst_csa_frames", &ctx)?;
        let worst_upper_csa_frames =
            json_opt_u64_field(io, "worst_upper_csa_frames", &ctx)?.unwrap_or(0);
        let worst_lower_csa_frames =
            json_opt_u64_field(io, "worst_lower_csa_frames", &ctx)?.unwrap_or(0);
        let has_cycle = json_opt_bool_field(io, "has_cycle", false, &ctx)?;
        let unresolved_indirect = json_opt_bool_field(io, "unresolved_indirect", false, &ctx)?;
        let has_unknown_frame = json_opt_bool_field(io, "has_unknown_frame", false, &ctx)?;
        let has_dynamic_stack = json_opt_bool_field(io, "has_dynamic_stack", false, &ctx)?;
        let critical_chain = json_opt_str_array(io, "critical_chain", &ctx)?;
        isrs.push(IsrReport {
            symbol,
            priority,
            worst_stack_bytes,
            worst_csa_frames,
            worst_upper_csa_frames,
            worst_lower_csa_frames,
            critical_chain,
            has_cycle,
            unresolved_indirect,
            has_unknown_frame,
            has_dynamic_stack,
        });
    }

    let mut isr_preemption_levels = Vec::new();
    if let Some(val) = obj.get("isr_preemption_levels") {
        let JsonValue::Array(arr) = val else {
            return Err("baseline.isr_preemption_levels must be an array".to_string());
        };
        for (idx, item) in arr.iter().enumerate() {
            let ctx = format!("baseline.isr_preemption_levels[{idx}]");
            let JsonValue::Object(lo) = item else {
                return Err(format!("{ctx} must be an object"));
            };
            let prio_u64 = json_u64_field(lo, "priority", &ctx)?;
            let priority =
                u32::try_from(prio_u64).map_err(|_| format!("{ctx}.priority overflows u32"))?;
            let max_stack_bytes = json_u64_field(lo, "max_stack_bytes", &ctx)?;
            let max_csa_frames = json_u64_field(lo, "max_csa_frames", &ctx)?;
            let worst_isr = json_str_field(lo, "worst_isr", &ctx)?.to_string();
            isr_preemption_levels.push(IsrLevelReport {
                priority,
                max_stack_bytes,
                max_csa_frames,
                worst_isr,
            });
        }
    }

    let mut traps = Vec::new();
    if let Some(val) = obj.get("traps") {
        let JsonValue::Array(arr) = val else {
            return Err("baseline.traps must be an array".to_string());
        };
        for (idx, item) in arr.iter().enumerate() {
            let ctx = format!("baseline.traps[{idx}]");
            let JsonValue::Object(to) = item else {
                return Err(format!("{ctx} must be an object"));
            };
            let symbol = json_str_field(to, "symbol", &ctx)?.to_string();
            if symbol.is_empty() {
                return Err(format!("{ctx}.symbol cannot be empty"));
            }
            let table_kind = parse_vector_table_kind(json_str_field(to, "table_kind", &ctx)?)?;
            let tc_u64 = json_u64_field(to, "trap_class", &ctx)?;
            let trap_class =
                u32::try_from(tc_u64).map_err(|_| format!("{ctx}.trap_class overflows u32"))?;
            let worst_stack_bytes = json_u64_field(to, "worst_stack_bytes", &ctx)?;
            let worst_csa_frames = json_u64_field(to, "worst_csa_frames", &ctx)?;
            let worst_upper_csa_frames =
                json_opt_u64_field(to, "worst_upper_csa_frames", &ctx)?.unwrap_or(0);
            let worst_lower_csa_frames =
                json_opt_u64_field(to, "worst_lower_csa_frames", &ctx)?.unwrap_or(0);
            let critical_chain = json_opt_str_array(to, "critical_chain", &ctx)?;
            traps.push(TrapReport {
                symbol,
                table_kind,
                trap_class,
                worst_stack_bytes,
                worst_csa_frames,
                worst_upper_csa_frames,
                worst_lower_csa_frames,
                critical_chain,
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            });
        }
    }

    let mut cores = Vec::new();
    if let Some(val) = obj.get("cores") {
        let JsonValue::Array(arr) = val else {
            return Err("baseline.cores must be an array".to_string());
        };
        for (idx, item) in arr.iter().enumerate() {
            let ctx = format!("baseline.cores[{idx}]");
            let JsonValue::Object(co) = item else {
                return Err(format!("{ctx} must be an object"));
            };
            let cid_u64 = json_u64_field(co, "core_id", &ctx)?;
            let core_id =
                u8::try_from(cid_u64).map_err(|_| format!("{ctx}.core_id overflows u8"))?;
            let name = json_str_field(co, "name", &ctx)?.to_string();
            let unified_stack =
                json_opt_bool_field(co, "unified_stack", e_machine == EM_V800, &ctx)?;
            let core_entries = json_opt_str_array(co, "entries", &ctx)?;
            let core_isrs = json_opt_str_array(co, "isrs", &ctx)?;
            let core_traps = json_opt_str_array(co, "traps", &ctx)?;
            let worst_ustack_bytes = json_u64_field(co, "worst_ustack_bytes", &ctx)?;
            let worst_istack_bytes = json_u64_field(co, "worst_istack_bytes", &ctx)?;
            let worst_isr_stack_bytes =
                json_opt_u64_field(co, "worst_isr_stack_bytes", &ctx)?.unwrap_or(0);
            let worst_trap_stack_bytes =
                json_opt_u64_field(co, "worst_trap_stack_bytes", &ctx)?.unwrap_or(0);
            let worst_user_csa_frames =
                json_opt_u64_field(co, "worst_user_csa_frames", &ctx)?.unwrap_or(0);
            let worst_isr_csa_frames =
                json_opt_u64_field(co, "worst_isr_csa_frames", &ctx)?.unwrap_or(0);
            let worst_trap_csa_frames =
                json_opt_u64_field(co, "worst_trap_csa_frames", &ctx)?.unwrap_or(0);
            let worst_csa_frames = json_u64_field(co, "worst_csa_frames", &ctx)?;
            let elf_ustack_budget_bytes = json_opt_u64_field(co, "elf_ustack_budget_bytes", &ctx)?;
            let elf_istack_budget_bytes = json_opt_u64_field(co, "elf_istack_budget_bytes", &ctx)?;
            let elf_csa_budget_frames = json_opt_u64_field(co, "elf_csa_budget_frames", &ctx)?;
            let effective_ustack_budget_bytes =
                json_opt_u64_field(co, "effective_ustack_budget_bytes", &ctx)?;
            let effective_istack_budget_bytes =
                json_opt_u64_field(co, "effective_istack_budget_bytes", &ctx)?;
            let effective_csa_budget_frames =
                json_opt_u64_field(co, "effective_csa_budget_frames", &ctx)?;
            cores.push(CoreReport {
                core_id,
                name,
                unified_stack,
                entries: core_entries,
                isrs: core_isrs,
                traps: core_traps,
                isr_preemption_levels: Vec::new(),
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

    // Reject snapshots generated with `--demangle` whose entry/ISR/trap/chain
    // symbols cannot be matched to raw symbol keys in `functions`.
    if has_demangled_fields {
        let missing_raw = entries.iter().any(|e| {
            !functions.contains_key(&e.entry)
                || e.critical_chain.iter().any(|s| !functions.contains_key(s))
        }) || isrs.iter().any(|i| {
            !functions.contains_key(&i.symbol)
                || i.critical_chain.iter().any(|s| !functions.contains_key(s))
        }) || traps.iter().any(|t| {
            !functions.contains_key(&t.symbol)
                || t.critical_chain.iter().any(|s| !functions.contains_key(s))
        });
        if missing_raw {
            return Err(
                "baseline JSON snapshot was generated with --demangle and is missing raw symbol keys; regenerate baseline without --demangle (e.g. via --json-out)"
                    .to_string(),
            );
        }
    }

    let mut recursive_sccs = Vec::new();
    if let Some(val) = obj.get("recursive_sccs") {
        let JsonValue::Array(arr) = val else {
            return Err("baseline.recursive_sccs must be an array".to_string());
        };
        for (idx, item) in arr.iter().enumerate() {
            let JsonValue::Array(inner) = item else {
                return Err(format!("baseline.recursive_sccs[{idx}] must be an array"));
            };
            let mut scc = Vec::with_capacity(inner.len());
            for (j, sym) in inner.iter().enumerate() {
                let JsonValue::String(s) = sym else {
                    return Err(format!(
                        "baseline.recursive_sccs[{idx}][{j}] must be a string"
                    ));
                };
                scc.push(s.clone());
            }
            recursive_sccs.push(scc);
        }
    }
    let unresolved_indirect_callers =
        json_opt_str_array(&obj, "unresolved_indirect_callers", "baseline")?;
    let unknown_frame_functions = json_opt_str_array(&obj, "unknown_frame_functions", "baseline")?;
    let dynamic_stack_functions = json_opt_str_array(&obj, "dynamic_stack_functions", "baseline")?;
    let diagnostics = json_opt_str_array(&obj, "diagnostics", "baseline")?;

    Ok(AnalysisReport {
        arch,
        e_machine,
        functions,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Added,
    Removed,
    Changed,
    Unchanged,
}

impl DiffStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Changed => "changed",
            Self::Unchanged => "unchanged",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionDiffStatus {
    Added,
    Removed,
    Grown,
    Shrunk,
    Changed,
    Unchanged,
}

impl FunctionDiffStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Grown => "grown",
            Self::Shrunk => "shrunk",
            Self::Changed => "changed",
            Self::Unchanged => "unchanged",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionDiffSummary {
    pub total: usize,
    pub added: usize,
    pub removed: usize,
    pub grown: usize,
    pub shrunk: usize,
    pub changed: usize,
    pub unchanged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionDiff {
    pub name: String,
    pub status: FunctionDiffStatus,
    pub baseline_frame_bytes: Option<u64>,
    pub current_frame_bytes: Option<u64>,
    pub delta_frame_bytes: i64,
    pub baseline_has_svlcx: Option<bool>,
    pub current_has_svlcx: Option<bool>,
    pub svlcx_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryDiff {
    pub entry: String,
    pub status: DiffStatus,
    pub baseline_worst_stack_bytes: Option<u64>,
    pub current_worst_stack_bytes: Option<u64>,
    pub delta_stack_bytes: i64,
    pub baseline_worst_csa_frames: Option<u64>,
    pub current_worst_csa_frames: Option<u64>,
    pub delta_csa_frames: i64,
    pub baseline_critical_chain: Vec<String>,
    pub current_critical_chain: Vec<String>,
    pub chain_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsrDiff {
    pub symbol: String,
    pub status: DiffStatus,
    pub baseline_priority: Option<u32>,
    pub current_priority: Option<u32>,
    pub baseline_worst_stack_bytes: Option<u64>,
    pub current_worst_stack_bytes: Option<u64>,
    pub delta_stack_bytes: i64,
    pub baseline_worst_csa_frames: Option<u64>,
    pub current_worst_csa_frames: Option<u64>,
    pub delta_csa_frames: i64,
    pub baseline_critical_chain: Vec<String>,
    pub current_critical_chain: Vec<String>,
    pub chain_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrapDiff {
    pub symbol: String,
    pub table_kind: VectorTableKind,
    pub trap_class: u32,
    pub status: DiffStatus,
    pub baseline_worst_stack_bytes: Option<u64>,
    pub current_worst_stack_bytes: Option<u64>,
    pub delta_stack_bytes: i64,
    pub baseline_worst_csa_frames: Option<u64>,
    pub current_worst_csa_frames: Option<u64>,
    pub delta_csa_frames: i64,
    pub baseline_critical_chain: Vec<String>,
    pub current_critical_chain: Vec<String>,
    pub chain_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreDiff {
    pub core_id: u8,
    pub name: String,
    pub status: DiffStatus,
    pub unified_stack: bool,
    pub baseline_ustack_bytes: u64,
    pub current_ustack_bytes: u64,
    pub delta_ustack_bytes: i64,
    pub baseline_istack_bytes: u64,
    pub current_istack_bytes: u64,
    pub delta_istack_bytes: i64,
    pub baseline_total_stack_bytes: u64,
    pub current_total_stack_bytes: u64,
    pub delta_total_stack_bytes: i64,
    pub baseline_csa_frames: u64,
    pub current_csa_frames: u64,
    pub delta_csa_frames: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackDiffReport {
    pub arch: String,
    pub e_machine: u16,
    pub baseline_worst_stack_bytes: u64,
    pub current_worst_stack_bytes: u64,
    pub delta_stack_bytes: i64,
    pub baseline_worst_csa_frames: u64,
    pub current_worst_csa_frames: u64,
    pub delta_csa_frames: i64,
    pub cores: Vec<CoreDiff>,
    pub entries: Vec<EntryDiff>,
    pub isrs: Vec<IsrDiff>,
    pub traps: Vec<TrapDiff>,
    pub function_summary: FunctionDiffSummary,
    pub functions: Vec<FunctionDiff>,
}

/// Compute a deterministic structured diff between `baseline` and `current`
/// across system totals, per-core totals, per-entry/ISR/trap totals and
/// critical chains, and per-function `frame_bytes` / `has_svlcx` changes.
pub fn compute_stack_diff(
    baseline: &AnalysisReport,
    current: &AnalysisReport,
) -> Result<StackDiffReport, String> {
    if baseline.e_machine != current.e_machine || baseline.arch != current.arch {
        return Err(format!(
            "architecture mismatch between baseline ({}, e_machine={}) and current ({}, e_machine={})",
            baseline.arch, baseline.e_machine, current.arch, current.e_machine
        ));
    }

    // 1. System totals.
    let delta_stack_bytes = signed_delta(
        baseline.system_worst_stack_bytes,
        current.system_worst_stack_bytes,
    );
    let delta_csa_frames = signed_delta(
        baseline.system_worst_csa_frames,
        current.system_worst_csa_frames,
    );

    // 2. Per-core totals (keyed by core_id).
    let base_cores: BTreeMap<u8, &CoreReport> =
        baseline.cores.iter().map(|c| (c.core_id, c)).collect();
    let curr_cores: BTreeMap<u8, &CoreReport> =
        current.cores.iter().map(|c| (c.core_id, c)).collect();
    let all_core_ids: BTreeSet<u8> = base_cores
        .keys()
        .chain(curr_cores.keys())
        .copied()
        .collect();
    let mut cores = Vec::with_capacity(all_core_ids.len());
    for core_id in all_core_ids {
        match (base_cores.get(&core_id), curr_cores.get(&core_id)) {
            (Some(b), Some(c)) => {
                let d_u = signed_delta(b.worst_ustack_bytes, c.worst_ustack_bytes);
                let d_i = signed_delta(b.worst_istack_bytes, c.worst_istack_bytes);
                let b_tot = b.worst_total_stack_bytes();
                let c_tot = c.worst_total_stack_bytes();
                let d_tot = signed_delta(b_tot, c_tot);
                let d_csa = signed_delta(b.worst_csa_frames, c.worst_csa_frames);
                let status = if d_u != 0 || d_i != 0 || d_tot != 0 || d_csa != 0 {
                    DiffStatus::Changed
                } else {
                    DiffStatus::Unchanged
                };
                cores.push(CoreDiff {
                    core_id,
                    name: c.name.clone(),
                    status,
                    unified_stack: c.unified_stack,
                    baseline_ustack_bytes: b.worst_ustack_bytes,
                    current_ustack_bytes: c.worst_ustack_bytes,
                    delta_ustack_bytes: d_u,
                    baseline_istack_bytes: b.worst_istack_bytes,
                    current_istack_bytes: c.worst_istack_bytes,
                    delta_istack_bytes: d_i,
                    baseline_total_stack_bytes: b_tot,
                    current_total_stack_bytes: c_tot,
                    delta_total_stack_bytes: d_tot,
                    baseline_csa_frames: b.worst_csa_frames,
                    current_csa_frames: c.worst_csa_frames,
                    delta_csa_frames: d_csa,
                });
            }
            (None, Some(c)) => {
                let c_tot = c.worst_total_stack_bytes();
                cores.push(CoreDiff {
                    core_id,
                    name: c.name.clone(),
                    status: DiffStatus::Added,
                    unified_stack: c.unified_stack,
                    baseline_ustack_bytes: 0,
                    current_ustack_bytes: c.worst_ustack_bytes,
                    delta_ustack_bytes: signed_delta(0, c.worst_ustack_bytes),
                    baseline_istack_bytes: 0,
                    current_istack_bytes: c.worst_istack_bytes,
                    delta_istack_bytes: signed_delta(0, c.worst_istack_bytes),
                    baseline_total_stack_bytes: 0,
                    current_total_stack_bytes: c_tot,
                    delta_total_stack_bytes: signed_delta(0, c_tot),
                    baseline_csa_frames: 0,
                    current_csa_frames: c.worst_csa_frames,
                    delta_csa_frames: signed_delta(0, c.worst_csa_frames),
                });
            }
            (Some(b), None) => {
                let b_tot = b.worst_total_stack_bytes();
                cores.push(CoreDiff {
                    core_id,
                    name: b.name.clone(),
                    status: DiffStatus::Removed,
                    unified_stack: b.unified_stack,
                    baseline_ustack_bytes: b.worst_ustack_bytes,
                    current_ustack_bytes: 0,
                    delta_ustack_bytes: signed_delta(b.worst_ustack_bytes, 0),
                    baseline_istack_bytes: b.worst_istack_bytes,
                    current_istack_bytes: 0,
                    delta_istack_bytes: signed_delta(b.worst_istack_bytes, 0),
                    baseline_total_stack_bytes: b_tot,
                    current_total_stack_bytes: 0,
                    delta_total_stack_bytes: signed_delta(b_tot, 0),
                    baseline_csa_frames: b.worst_csa_frames,
                    current_csa_frames: 0,
                    delta_csa_frames: signed_delta(b.worst_csa_frames, 0),
                });
            }
            (None, None) => {}
        }
    }

    // 3a. Per-entry diffs (keyed by raw entry symbol).
    let base_entries: BTreeMap<&str, &EntryReport> = baseline
        .entries
        .iter()
        .map(|e| (e.entry.as_str(), e))
        .collect();
    let curr_entries: BTreeMap<&str, &EntryReport> = current
        .entries
        .iter()
        .map(|e| (e.entry.as_str(), e))
        .collect();
    let all_entries: BTreeSet<&str> = base_entries
        .keys()
        .chain(curr_entries.keys())
        .copied()
        .collect();
    let mut entries = Vec::with_capacity(all_entries.len());
    for name in all_entries {
        match (base_entries.get(name), curr_entries.get(name)) {
            (Some(b), Some(c)) => {
                let d_stack = signed_delta(b.worst_stack_bytes, c.worst_stack_bytes);
                let d_csa = signed_delta(b.worst_csa_frames, c.worst_csa_frames);
                let chain_changed = b.critical_chain != c.critical_chain;
                let status = if d_stack != 0 || d_csa != 0 || chain_changed {
                    DiffStatus::Changed
                } else {
                    DiffStatus::Unchanged
                };
                entries.push(EntryDiff {
                    entry: name.to_string(),
                    status,
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: d_stack,
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: d_csa,
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed,
                });
            }
            (None, Some(c)) => {
                entries.push(EntryDiff {
                    entry: name.to_string(),
                    status: DiffStatus::Added,
                    baseline_worst_stack_bytes: None,
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: signed_delta(0, c.worst_stack_bytes),
                    baseline_worst_csa_frames: None,
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: signed_delta(0, c.worst_csa_frames),
                    baseline_critical_chain: Vec::new(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed: !c.critical_chain.is_empty(),
                });
            }
            (Some(b), None) => {
                entries.push(EntryDiff {
                    entry: name.to_string(),
                    status: DiffStatus::Removed,
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: None,
                    delta_stack_bytes: signed_delta(b.worst_stack_bytes, 0),
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: None,
                    delta_csa_frames: signed_delta(b.worst_csa_frames, 0),
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: Vec::new(),
                    chain_changed: !b.critical_chain.is_empty(),
                });
            }
            (None, None) => {}
        }
    }

    // 3b. Per-ISR diffs (keyed by raw ISR symbol).
    let base_isrs: BTreeMap<&str, &IsrReport> = baseline
        .isrs
        .iter()
        .map(|i| (i.symbol.as_str(), i))
        .collect();
    let curr_isrs: BTreeMap<&str, &IsrReport> = current
        .isrs
        .iter()
        .map(|i| (i.symbol.as_str(), i))
        .collect();
    let all_isrs: BTreeSet<&str> = base_isrs.keys().chain(curr_isrs.keys()).copied().collect();
    let mut isrs = Vec::with_capacity(all_isrs.len());
    for sym in all_isrs {
        match (base_isrs.get(sym), curr_isrs.get(sym)) {
            (Some(b), Some(c)) => {
                let d_stack = signed_delta(b.worst_stack_bytes, c.worst_stack_bytes);
                let d_csa = signed_delta(b.worst_csa_frames, c.worst_csa_frames);
                let chain_changed = b.critical_chain != c.critical_chain;
                let status =
                    if d_stack != 0 || d_csa != 0 || chain_changed || b.priority != c.priority {
                        DiffStatus::Changed
                    } else {
                        DiffStatus::Unchanged
                    };
                isrs.push(IsrDiff {
                    symbol: sym.to_string(),
                    status,
                    baseline_priority: Some(b.priority),
                    current_priority: Some(c.priority),
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: d_stack,
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: d_csa,
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed,
                });
            }
            (None, Some(c)) => {
                isrs.push(IsrDiff {
                    symbol: sym.to_string(),
                    status: DiffStatus::Added,
                    baseline_priority: None,
                    current_priority: Some(c.priority),
                    baseline_worst_stack_bytes: None,
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: signed_delta(0, c.worst_stack_bytes),
                    baseline_worst_csa_frames: None,
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: signed_delta(0, c.worst_csa_frames),
                    baseline_critical_chain: Vec::new(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed: !c.critical_chain.is_empty(),
                });
            }
            (Some(b), None) => {
                isrs.push(IsrDiff {
                    symbol: sym.to_string(),
                    status: DiffStatus::Removed,
                    baseline_priority: Some(b.priority),
                    current_priority: None,
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: None,
                    delta_stack_bytes: signed_delta(b.worst_stack_bytes, 0),
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: None,
                    delta_csa_frames: signed_delta(b.worst_csa_frames, 0),
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: Vec::new(),
                    chain_changed: !b.critical_chain.is_empty(),
                });
            }
            (None, None) => {}
        }
    }

    // 3c. Per-trap diffs (keyed by table_kind, trap_class, raw symbol).
    fn trap_key(t: &TrapReport) -> (&'static str, u32, &str) {
        (t.table_kind.as_str(), t.trap_class, t.symbol.as_str())
    }
    let base_traps: BTreeMap<(&'static str, u32, &str), &TrapReport> =
        baseline.traps.iter().map(|t| (trap_key(t), t)).collect();
    let curr_traps: BTreeMap<(&'static str, u32, &str), &TrapReport> =
        current.traps.iter().map(|t| (trap_key(t), t)).collect();
    let all_traps: BTreeSet<(&'static str, u32, &str)> = base_traps
        .keys()
        .chain(curr_traps.keys())
        .copied()
        .collect();
    let mut traps = Vec::with_capacity(all_traps.len());
    for key in all_traps {
        match (base_traps.get(&key), curr_traps.get(&key)) {
            (Some(b), Some(c)) => {
                let d_stack = signed_delta(b.worst_stack_bytes, c.worst_stack_bytes);
                let d_csa = signed_delta(b.worst_csa_frames, c.worst_csa_frames);
                let chain_changed = b.critical_chain != c.critical_chain;
                let status = if d_stack != 0 || d_csa != 0 || chain_changed {
                    DiffStatus::Changed
                } else {
                    DiffStatus::Unchanged
                };
                traps.push(TrapDiff {
                    symbol: c.symbol.clone(),
                    table_kind: c.table_kind,
                    trap_class: c.trap_class,
                    status,
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: d_stack,
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: d_csa,
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed,
                });
            }
            (None, Some(c)) => {
                traps.push(TrapDiff {
                    symbol: c.symbol.clone(),
                    table_kind: c.table_kind,
                    trap_class: c.trap_class,
                    status: DiffStatus::Added,
                    baseline_worst_stack_bytes: None,
                    current_worst_stack_bytes: Some(c.worst_stack_bytes),
                    delta_stack_bytes: signed_delta(0, c.worst_stack_bytes),
                    baseline_worst_csa_frames: None,
                    current_worst_csa_frames: Some(c.worst_csa_frames),
                    delta_csa_frames: signed_delta(0, c.worst_csa_frames),
                    baseline_critical_chain: Vec::new(),
                    current_critical_chain: c.critical_chain.clone(),
                    chain_changed: !c.critical_chain.is_empty(),
                });
            }
            (Some(b), None) => {
                traps.push(TrapDiff {
                    symbol: b.symbol.clone(),
                    table_kind: b.table_kind,
                    trap_class: b.trap_class,
                    status: DiffStatus::Removed,
                    baseline_worst_stack_bytes: Some(b.worst_stack_bytes),
                    current_worst_stack_bytes: None,
                    delta_stack_bytes: signed_delta(b.worst_stack_bytes, 0),
                    baseline_worst_csa_frames: Some(b.worst_csa_frames),
                    current_worst_csa_frames: None,
                    delta_csa_frames: signed_delta(b.worst_csa_frames, 0),
                    baseline_critical_chain: b.critical_chain.clone(),
                    current_critical_chain: Vec::new(),
                    chain_changed: !b.critical_chain.is_empty(),
                });
            }
            (None, None) => {}
        }
    }

    // 4. Per-function frame_bytes and has_svlcx diffs (matched by raw mangled symbol).
    let all_funcs: BTreeSet<&str> = baseline
        .functions
        .keys()
        .chain(current.functions.keys())
        .map(String::as_str)
        .collect();
    let mut functions = Vec::with_capacity(all_funcs.len());
    let mut summary = FunctionDiffSummary {
        total: all_funcs.len(),
        ..FunctionDiffSummary::default()
    };
    for name in all_funcs {
        match (baseline.functions.get(name), current.functions.get(name)) {
            (Some(b), Some(c)) => {
                let delta = signed_delta(b.frame_bytes, c.frame_bytes);
                let svlcx_changed = b.has_svlcx != c.has_svlcx;
                let status = if delta > 0 {
                    summary.grown += 1;
                    FunctionDiffStatus::Grown
                } else if delta < 0 {
                    summary.shrunk += 1;
                    FunctionDiffStatus::Shrunk
                } else if svlcx_changed {
                    summary.changed += 1;
                    FunctionDiffStatus::Changed
                } else {
                    summary.unchanged += 1;
                    FunctionDiffStatus::Unchanged
                };
                functions.push(FunctionDiff {
                    name: name.to_string(),
                    status,
                    baseline_frame_bytes: Some(b.frame_bytes),
                    current_frame_bytes: Some(c.frame_bytes),
                    delta_frame_bytes: delta,
                    baseline_has_svlcx: Some(b.has_svlcx),
                    current_has_svlcx: Some(c.has_svlcx),
                    svlcx_changed,
                });
            }
            (None, Some(c)) => {
                summary.added += 1;
                functions.push(FunctionDiff {
                    name: name.to_string(),
                    status: FunctionDiffStatus::Added,
                    baseline_frame_bytes: None,
                    current_frame_bytes: Some(c.frame_bytes),
                    delta_frame_bytes: signed_delta(0, c.frame_bytes),
                    baseline_has_svlcx: None,
                    current_has_svlcx: Some(c.has_svlcx),
                    svlcx_changed: c.has_svlcx,
                });
            }
            (Some(b), None) => {
                summary.removed += 1;
                functions.push(FunctionDiff {
                    name: name.to_string(),
                    status: FunctionDiffStatus::Removed,
                    baseline_frame_bytes: Some(b.frame_bytes),
                    current_frame_bytes: None,
                    delta_frame_bytes: signed_delta(b.frame_bytes, 0),
                    baseline_has_svlcx: Some(b.has_svlcx),
                    current_has_svlcx: None,
                    svlcx_changed: b.has_svlcx,
                });
            }
            (None, None) => {}
        }
    }

    Ok(StackDiffReport {
        arch: current.arch.clone(),
        e_machine: current.e_machine,
        baseline_worst_stack_bytes: baseline.system_worst_stack_bytes,
        current_worst_stack_bytes: current.system_worst_stack_bytes,
        delta_stack_bytes,
        baseline_worst_csa_frames: baseline.system_worst_csa_frames,
        current_worst_csa_frames: current.system_worst_csa_frames,
        delta_csa_frames,
        cores,
        entries,
        isrs,
        traps,
        function_summary: summary,
        functions,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeltaViolationKind {
    SystemStack,
    SystemCsa,
    CoreUstack,
    CoreIstack,
    CoreCsa,
}

impl DeltaViolationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SystemStack => "system_stack",
            Self::SystemCsa => "system_csa",
            Self::CoreUstack => "core_ustack",
            Self::CoreIstack => "core_istack",
            Self::CoreCsa => "core_csa",
        }
    }

    pub fn sarif_rule_id(self) -> &'static str {
        match self {
            Self::SystemStack => "RUSTAUTO-STACK-012",
            Self::SystemCsa => "RUSTAUTO-STACK-013",
            Self::CoreUstack => "RUSTAUTO-STACK-014",
            Self::CoreIstack => "RUSTAUTO-STACK-015",
            Self::CoreCsa => "RUSTAUTO-STACK-016",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaViolation {
    pub kind: DeltaViolationKind,
    pub core_id: Option<u8>,
    pub core_name: Option<String>,
    pub baseline_value: u64,
    pub current_value: u64,
    pub delta: i64,
    pub limit: u64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaGateEvaluation {
    pub passed: bool,
    pub max_delta_stack: Option<u64>,
    pub max_delta_csa: Option<u64>,
    pub violations: Vec<DeltaViolation>,
}

/// Evaluate system-level and per-core delta regression gates against a
/// computed `StackDiffReport`.
pub fn evaluate_delta_gates(diff: &StackDiffReport, cfg: &AnalyzerConfig) -> DeltaGateEvaluation {
    let mut violations = Vec::new();

    if let Some(limit) = cfg.max_delta_stack
        && i128::from(diff.delta_stack_bytes) > i128::from(limit)
    {
        violations.push(DeltaViolation {
            kind: DeltaViolationKind::SystemStack,
            core_id: None,
            core_name: None,
            baseline_value: diff.baseline_worst_stack_bytes,
            current_value: diff.current_worst_stack_bytes,
            delta: diff.delta_stack_bytes,
            limit,
            message: format!(
                "system worst-case stack delta exceeded: {:+} B > +{} B ({} B -> {} B)",
                diff.delta_stack_bytes,
                limit,
                diff.baseline_worst_stack_bytes,
                diff.current_worst_stack_bytes
            ),
        });
    }

    if let Some(limit) = cfg.max_delta_csa
        && i128::from(diff.delta_csa_frames) > i128::from(limit)
    {
        violations.push(DeltaViolation {
            kind: DeltaViolationKind::SystemCsa,
            core_id: None,
            core_name: None,
            baseline_value: diff.baseline_worst_csa_frames,
            current_value: diff.current_worst_csa_frames,
            delta: diff.delta_csa_frames,
            limit,
            message: format!(
                "system worst-case CSA delta exceeded: {:+} frames > +{} frames ({} -> {})",
                diff.delta_csa_frames,
                limit,
                diff.baseline_worst_csa_frames,
                diff.current_worst_csa_frames
            ),
        });
    }

    for core in &diff.cores {
        let Some(core_cfg) = cfg.cores.get(&core.core_id) else {
            continue;
        };
        if let Some(limit) = core_cfg.max_delta_ustack_bytes {
            let (base_v, curr_v, delta_v, label) = if core.unified_stack {
                (
                    core.baseline_total_stack_bytes,
                    core.current_total_stack_bytes,
                    core.delta_total_stack_bytes,
                    "stack",
                )
            } else {
                (
                    core.baseline_ustack_bytes,
                    core.current_ustack_bytes,
                    core.delta_ustack_bytes,
                    "USTACK",
                )
            };
            if i128::from(delta_v) > i128::from(limit) {
                violations.push(DeltaViolation {
                    kind: DeltaViolationKind::CoreUstack,
                    core_id: Some(core.core_id),
                    core_name: Some(core.name.clone()),
                    baseline_value: base_v,
                    current_value: curr_v,
                    delta: delta_v,
                    limit,
                    message: format!(
                        "{label} delta exceeded for {}: {:+} B > +{} B ({} B -> {} B)",
                        core.name, delta_v, limit, base_v, curr_v
                    ),
                });
            }
        }
        if let Some(limit) = core_cfg.max_delta_istack_bytes
            && i128::from(core.delta_istack_bytes) > i128::from(limit)
        {
            violations.push(DeltaViolation {
                kind: DeltaViolationKind::CoreIstack,
                core_id: Some(core.core_id),
                core_name: Some(core.name.clone()),
                baseline_value: core.baseline_istack_bytes,
                current_value: core.current_istack_bytes,
                delta: core.delta_istack_bytes,
                limit,
                message: format!(
                    "ISTACK delta exceeded for {}: {:+} B > +{} B ({} B -> {} B)",
                    core.name,
                    core.delta_istack_bytes,
                    limit,
                    core.baseline_istack_bytes,
                    core.current_istack_bytes
                ),
            });
        }
        if diff.e_machine == EM_TRICORE
            && let Some(limit) = core_cfg.max_delta_csa_frames
            && i128::from(core.delta_csa_frames) > i128::from(limit)
        {
            violations.push(DeltaViolation {
                kind: DeltaViolationKind::CoreCsa,
                core_id: Some(core.core_id),
                core_name: Some(core.name.clone()),
                baseline_value: core.baseline_csa_frames,
                current_value: core.current_csa_frames,
                delta: core.delta_csa_frames,
                limit,
                message: format!(
                    "CSA delta exceeded for {}: {:+} frames > +{} frames ({} -> {})",
                    core.name,
                    core.delta_csa_frames,
                    limit,
                    core.baseline_csa_frames,
                    core.current_csa_frames
                ),
            });
        }
    }

    DeltaGateEvaluation {
        passed: violations.is_empty(),
        max_delta_stack: cfg.max_delta_stack,
        max_delta_csa: cfg.max_delta_csa,
        violations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::ElfBuilder;
    use crate::{
        CoreConfig, IsrSpec, analyze_elf_with_config, parse_config_json, render_diff_csv,
        render_diff_human_with_options, render_diff_json_with_options,
        render_diff_sarif_with_options, render_json, render_json_with_options,
    };

    fn tricore_ret16() -> &'static [u8] {
        &[0x00, 0x90]
    }

    fn tricore_sub_a10_ret(imm8: u8) -> [u8; 4] {
        [0x20, imm8, 0x00, 0x90]
    }

    fn tricore_svlcx_sub_a10_ret(imm8: u8) -> [u8; 8] {
        // svlcx (0x0200_000D) + sub.a a10, imm8 (0x20 imm8) + ret (0x00 0x90)
        [0x0D, 0x00, 0x00, 0x02, 0x20, imm8, 0x00, 0x90]
    }

    #[test]
    fn test_parse_analysis_report_json_roundtrip() {
        let mut elf = ElfBuilder::new(EM_TRICORE);
        elf.add_func("rust_main", &tricore_sub_a10_ret(32));
        elf.add_func("isr_tick", &tricore_sub_a10_ret(16));
        elf.add_func("helper_svlcx", &tricore_svlcx_sub_a10_ret(24));
        let bytes = elf.build();

        let cfg = AnalyzerConfig {
            entries: vec!["rust_main".to_string()],
            isrs: vec![IsrSpec {
                symbol: "isr_tick".to_string(),
                priority: 5,
            }],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&bytes, &cfg).unwrap();
        let json = render_json(&report);
        let parsed = parse_analysis_report_json(&json).unwrap();

        assert_eq!(parsed.arch, report.arch);
        assert_eq!(parsed.e_machine, report.e_machine);
        assert_eq!(
            parsed.system_worst_stack_bytes,
            report.system_worst_stack_bytes
        );
        assert_eq!(
            parsed.system_worst_csa_frames,
            report.system_worst_csa_frames
        );
        assert_eq!(parsed.functions.len(), report.functions.len());
        assert_eq!(
            parsed.functions["helper_svlcx"].has_svlcx,
            report.functions["helper_svlcx"].has_svlcx
        );
        assert_eq!(parsed.entries.len(), report.entries.len());
        assert_eq!(parsed.entries[0].entry, "rust_main");
        assert_eq!(parsed.isrs.len(), report.isrs.len());
        assert_eq!(parsed.isrs[0].symbol, "isr_tick");
        assert_eq!(parsed.isrs[0].priority, 5);
    }

    #[test]
    fn test_parse_analysis_report_json_rejects_invalid_and_demangled_snapshots() {
        // Missing functions key.
        let err = parse_analysis_report_json(
            r#"{"arch": "tricore", "e_machine": 44, "system_worst_stack_bytes": 0, "system_worst_csa_frames": 0, "entries": [], "isrs": []}"#,
        )
        .unwrap_err();
        assert!(err.contains("functions"), "err={err}");

        // Arch vs e_machine mismatch.
        let err = parse_analysis_report_json(
            r#"{"arch": "rh850", "e_machine": 44, "system_worst_stack_bytes": 0, "system_worst_csa_frames": 0, "functions": {}, "entries": [], "isrs": []}"#,
        )
        .unwrap_err();
        assert!(err.contains("architecture mismatch"), "err={err}");

        // Diff JSON passed as baseline.
        let err = parse_analysis_report_json(r#"{"mode": "diff", "arch": "tricore"}"#).unwrap_err();
        assert!(err.contains("diff report"), "err={err}");

        // Demangled snapshot missing raw symbol keys in entries.
        let mut elf = ElfBuilder::new(EM_TRICORE);
        elf.add_func("_RNvCs1234_7ecu_app4step", &tricore_sub_a10_ret(32));
        let bytes = elf.build();
        let cfg = AnalyzerConfig {
            entries: vec!["_RNvCs1234_7ecu_app4step".to_string()],
            ..AnalyzerConfig::default()
        };
        let report = analyze_elf_with_config(&bytes, &cfg).unwrap();
        let demangled_json = render_json_with_options(&report, true);
        let err = parse_analysis_report_json(&demangled_json).unwrap_err();
        assert!(err.contains("missing raw symbol keys"), "err={err}");
    }

    #[test]
    fn test_compute_stack_diff_rejects_architecture_mismatch() {
        let mut tc_elf = ElfBuilder::new(EM_TRICORE);
        tc_elf.add_func("rust_main", &tricore_sub_a10_ret(16));
        let tc_report =
            analyze_elf_with_config(&tc_elf.build(), &AnalyzerConfig::default()).unwrap();

        let mut rh_elf = ElfBuilder::new(EM_V800);
        // RH850 `jmp [lp]` (0x7F 0x00)
        rh_elf.add_func("rust_main", &[0x7F, 0x00]);
        let rh_report =
            analyze_elf_with_config(&rh_elf.build(), &AnalyzerConfig::default()).unwrap();

        let err = compute_stack_diff(&tc_report, &rh_report).unwrap_err();
        assert!(err.contains("architecture mismatch"), "err={err}");
    }

    #[test]
    fn test_compute_stack_diff_four_scopes_and_delta_gates() {
        let make_func = |name: &str, frame: u64, svlcx: bool| FuncInfo {
            name: name.to_string(),
            addr: 0,
            size: 0,
            frame_bytes: frame,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: svlcx,
            direct_calls: BTreeSet::new(),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        };

        let mut base_funcs = BTreeMap::new();
        base_funcs.insert("rust_main".to_string(), make_func("rust_main", 32, false));
        base_funcs.insert("path_a".to_string(), make_func("path_a", 64, false));
        base_funcs.insert("removed_fn".to_string(), make_func("removed_fn", 16, false));
        base_funcs.insert("shrunk_fn".to_string(), make_func("shrunk_fn", 48, false));
        base_funcs.insert("svlcx_fn".to_string(), make_func("svlcx_fn", 16, false));

        let mut curr_funcs = BTreeMap::new();
        curr_funcs.insert("rust_main".to_string(), make_func("rust_main", 48, false));
        curr_funcs.insert("path_a".to_string(), make_func("path_a", 64, false));
        curr_funcs.insert("path_b".to_string(), make_func("path_b", 128, true));
        curr_funcs.insert("shrunk_fn".to_string(), make_func("shrunk_fn", 24, false));
        curr_funcs.insert("svlcx_fn".to_string(), make_func("svlcx_fn", 16, true));

        let baseline = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: EM_TRICORE,
            functions: base_funcs,
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            entries: vec![EntryReport {
                entry: "rust_main".to_string(),
                worst_stack_bytes: 96,
                worst_csa_frames: 2,
                worst_upper_csa_frames: 2,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["rust_main".to_string(), "path_a".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isrs: vec![IsrReport {
                symbol: "isr_fast".to_string(),
                priority: 10,
                worst_stack_bytes: 32,
                worst_csa_frames: 1,
                worst_upper_csa_frames: 1,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["isr_fast".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isr_preemption_levels: Vec::new(),
            traps: vec![TrapReport {
                symbol: "trap_bus".to_string(),
                table_kind: VectorTableKind::Trap,
                trap_class: 4,
                worst_stack_bytes: 16,
                worst_csa_frames: 1,
                worst_upper_csa_frames: 1,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["trap_bus".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            cores: vec![CoreReport {
                core_id: 0,
                name: "cpu0".to_string(),
                unified_stack: false,
                entries: vec!["rust_main".to_string()],
                isrs: vec!["isr_fast".to_string()],
                traps: vec!["trap_bus".to_string()],
                isr_preemption_levels: Vec::new(),
                worst_ustack_bytes: 96,
                worst_istack_bytes: 48,
                worst_isr_stack_bytes: 32,
                worst_trap_stack_bytes: 16,
                worst_user_csa_frames: 2,
                worst_isr_csa_frames: 1,
                worst_trap_csa_frames: 1,
                worst_csa_frames: 4,
                elf_ustack_budget_bytes: None,
                elf_istack_budget_bytes: None,
                elf_csa_budget_frames: None,
                effective_ustack_budget_bytes: None,
                effective_istack_budget_bytes: None,
                effective_csa_budget_frames: None,
            }],
            diagnostics: Vec::new(),
            system_worst_stack_bytes: 128,
            system_worst_csa_frames: 4,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: None,
            effective_max_csa_frames: None,
        };

        let current = AnalysisReport {
            functions: curr_funcs,
            entries: vec![EntryReport {
                entry: "rust_main".to_string(),
                worst_stack_bytes: 176,
                worst_csa_frames: 4,
                worst_upper_csa_frames: 3,
                worst_lower_csa_frames: 1,
                critical_chain: vec!["rust_main".to_string(), "path_b".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isrs: vec![IsrReport {
                symbol: "isr_fast".to_string(),
                priority: 10,
                worst_stack_bytes: 64,
                worst_csa_frames: 2,
                worst_upper_csa_frames: 2,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["isr_fast".to_string(), "path_b".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            traps: vec![TrapReport {
                symbol: "trap_bus".to_string(),
                table_kind: VectorTableKind::Trap,
                trap_class: 4,
                worst_stack_bytes: 32,
                worst_csa_frames: 1,
                worst_upper_csa_frames: 1,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["trap_bus".to_string(), "path_a".to_string()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            cores: vec![CoreReport {
                core_id: 0,
                name: "cpu0".to_string(),
                unified_stack: false,
                entries: vec!["rust_main".to_string()],
                isrs: vec!["isr_fast".to_string()],
                traps: vec!["trap_bus".to_string()],
                isr_preemption_levels: Vec::new(),
                worst_ustack_bytes: 176,
                worst_istack_bytes: 96,
                worst_isr_stack_bytes: 64,
                worst_trap_stack_bytes: 32,
                worst_user_csa_frames: 4,
                worst_isr_csa_frames: 2,
                worst_trap_csa_frames: 1,
                worst_csa_frames: 7,
                elf_ustack_budget_bytes: None,
                elf_istack_budget_bytes: None,
                elf_csa_budget_frames: None,
                effective_ustack_budget_bytes: None,
                effective_istack_budget_bytes: None,
                effective_csa_budget_frames: None,
            }],
            system_worst_stack_bytes: 240,
            system_worst_csa_frames: 7,
            ..baseline.clone()
        };

        let diff = compute_stack_diff(&baseline, &current).unwrap();
        assert_eq!(diff.delta_stack_bytes, 112);
        assert_eq!(diff.delta_csa_frames, 3);
        assert_eq!(diff.cores.len(), 1);
        assert_eq!(diff.cores[0].delta_ustack_bytes, 80);
        assert_eq!(diff.cores[0].delta_istack_bytes, 48);
        assert_eq!(diff.cores[0].delta_csa_frames, 3);
        assert_eq!(diff.entries[0].delta_stack_bytes, 80);
        assert!(diff.entries[0].chain_changed);
        assert_eq!(
            diff.entries[0].baseline_critical_chain,
            vec!["rust_main", "path_a"]
        );
        assert_eq!(
            diff.entries[0].current_critical_chain,
            vec!["rust_main", "path_b"]
        );
        assert!(diff.isrs[0].chain_changed);
        assert!(diff.traps[0].chain_changed);
        assert_eq!(diff.function_summary.added, 1);
        assert_eq!(diff.function_summary.removed, 1);
        assert_eq!(diff.function_summary.grown, 1);
        assert_eq!(diff.function_summary.shrunk, 1);
        assert_eq!(diff.function_summary.changed, 1);
        assert_eq!(diff.function_summary.unchanged, 1);

        // Evaluate delta gates: all 5 limits breached.
        let mut cfg = AnalyzerConfig {
            max_delta_stack: Some(64),
            max_delta_csa: Some(2),
            ..AnalyzerConfig::default()
        };
        cfg.cores.insert(
            0,
            CoreConfig {
                max_delta_ustack_bytes: Some(32),
                max_delta_istack_bytes: Some(16),
                max_delta_csa_frames: Some(1),
                ..CoreConfig::default()
            },
        );
        let eval = evaluate_delta_gates(&diff, &cfg);
        assert!(!eval.passed);
        assert_eq!(eval.violations.len(), 5);

        // Renderers produce valid output.
        let human =
            render_diff_human_with_options(&diff, &eval, Some("old.elf"), Some("new.elf"), false);
        assert!(human.contains("old chain: rust_main -> path_a"), "{human}");
        assert!(human.contains("new chain: rust_main -> path_b"), "{human}");
        assert!(human.contains("[svlcx: false -> true]"), "{human}");

        let json = render_diff_json_with_options(
            &current,
            &diff,
            &eval,
            Some("old.elf"),
            Some("new.elf"),
            false,
        );
        parse_json(&json).expect("diff JSON must be valid");
        assert!(json.contains("\"delta_gates_passed\": false"), "{json}");

        let csv = render_diff_csv(&diff, &eval);
        assert!(
            csv.contains("system,system_total,changed,128,240,112,4,7,3,,,64,fail"),
            "{csv}"
        );

        let sarif = render_diff_sarif_with_options(&current, &diff, &eval, Some("new.elf"), false);
        parse_json(&sarif).expect("diff SARIF must be valid");
        assert!(sarif.contains("RUSTAUTO-STACK-012"), "{sarif}");
        assert!(sarif.contains("RUSTAUTO-STACK-013"), "{sarif}");
        assert!(sarif.contains("RUSTAUTO-STACK-014"), "{sarif}");
        assert!(sarif.contains("RUSTAUTO-STACK-015"), "{sarif}");
        assert!(sarif.contains("RUSTAUTO-STACK-016"), "{sarif}");
    }

    #[test]
    fn test_parse_config_json_delta_fields_and_negative_rejection() {
        let cfg = parse_config_json(
            r#"{
                "max_delta_stack": 64,
                "max_delta_csa": 2,
                "cores": {
                    "cpu0": {
                        "max_delta_ustack_bytes": 32,
                        "max_delta_istack_bytes": 16,
                        "max_delta_csa_frames": 1
                    }
                }
            }"#,
        )
        .unwrap();
        assert!(cfg.has_delta_gates());
        assert_eq!(cfg.max_delta_stack, Some(64));
        assert_eq!(cfg.max_delta_csa, Some(2));
        let c0 = &cfg.cores[&0];
        assert_eq!(c0.max_delta_ustack_bytes, Some(32));
        assert_eq!(c0.max_delta_istack_bytes, Some(16));
        assert_eq!(c0.max_delta_csa_frames, Some(1));

        // Negative values must be rejected.
        assert!(parse_config_json(r#"{"max_delta_stack": -1}"#).is_err());
        assert!(parse_config_json(r#"{"max_delta_csa": -1}"#).is_err());
        assert!(parse_config_json(r#"{"cores": {"0": {"max_delta_ustack_bytes": -4}}}"#).is_err());
        let _ = tricore_ret16();
    }
}
