use rustauto_elf::{STT_FUNC, parse_elf32, parse_elf32_sections, parse_elf32_symbols};
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

/// 4-byte magic prefix for RustAuto binary timing trace streams (`"RAPR"`).
pub const TRACE_MAGIC: [u8; 4] = *b"RAPR";

/// Supported binary timing trace format version (`1`).
pub const TRACE_VERSION: u16 = 1;

/// Fixed byte size of the `RAPR` v1 header (`32` bytes).
pub const TRACE_HEADER_SIZE: usize = 32;

/// Fixed byte size of each `RAPR` v1 span record (`40` bytes).
pub const SPAN_RECORD_SIZE: usize = 40;

/// Header flag bit 0: trace contains non-zero instruction counts.
pub const HEADER_FLAG_HAS_INSTRUCTIONS: u16 = 1 << 0;

/// Header flag bit 1: at least one span flagged a PMU overflow.
pub const HEADER_FLAG_OVERFLOW_SEEN: u16 = 1 << 1;

/// Span flag bit 0: PMU counter overflowed during this span.
pub const SPAN_FLAG_OVERFLOW: u16 = 1 << 0;

/// Architecture encoded in the binary trace header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceArch {
    Unknown,
    TriCore,
    Rh850,
}

impl TraceArch {
    pub fn from_u32(val: u32) -> Self {
        match val {
            1 => Self::TriCore,
            2 => Self::Rh850,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::TriCore => "tricore",
            Self::Rh850 => "rh850",
        }
    }
}

/// Parsed `RAPR` v1 trace stream header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceHeader {
    pub version: u16,
    pub flags: u16,
    pub arch: TraceArch,
    pub cpu_hz: u32,
    pub record_count: u32,
    pub dropped_count: u32,
    pub record_size: u32,
}

/// Parsed timing span record from a `RAPR` v1 binary dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanEvent {
    pub func_addr: u32,
    pub caller_addr: u32,
    pub start_cycles: u64,
    pub end_cycles: u64,
    pub instructions: u64,
    pub core_id: u16,
    pub depth: u16,
    pub flags: u16,
}

impl SpanEvent {
    pub fn duration_cycles(&self) -> u64 {
        self.end_cycles.saturating_sub(self.start_cycles)
    }

    /// Return elapsed cycles if this span did not overflow and `end_cycles >= start_cycles`,
    /// or `None` when [`SPAN_FLAG_OVERFLOW`] is set or the counter wrapped/regressed.
    pub fn checked_duration_cycles(&self) -> Option<u64> {
        if self.overflowed() || self.end_cycles < self.start_cycles {
            None
        } else {
            Some(self.end_cycles - self.start_cycles)
        }
    }

    pub fn overflowed(&self) -> bool {
        (self.flags & SPAN_FLAG_OVERFLOW) != 0
    }
}

/// Parsed binary timing trace containing header metadata and all span records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTrace {
    pub header: TraceHeader,
    pub spans: Vec<SpanEvent>,
}

/// Parse a `RAPR` v1 binary timing trace buffer.
pub fn parse_trace(bytes: &[u8]) -> Result<ParsedTrace, String> {
    if bytes.len() < TRACE_HEADER_SIZE {
        return Err(format!(
            "trace buffer too small: {} bytes (minimum {TRACE_HEADER_SIZE})",
            bytes.len()
        ));
    }
    if bytes[0..4] != TRACE_MAGIC {
        return Err("invalid trace magic bytes (expected 'RAPR')".to_string());
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != TRACE_VERSION {
        return Err(format!(
            "unsupported trace format version {version} (expected {TRACE_VERSION})"
        ));
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let arch = TraceArch::from_u32(u32::from_le_bytes([
        bytes[8], bytes[9], bytes[10], bytes[11],
    ]));
    let cpu_hz = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let record_count = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let dropped_count = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    let record_size = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);

    if (record_size as usize) != SPAN_RECORD_SIZE {
        return Err(format!(
            "unsupported span record size {record_size} (expected {SPAN_RECORD_SIZE})"
        ));
    }

    let expected_len = (record_count as usize)
        .checked_mul(SPAN_RECORD_SIZE)
        .and_then(|n| n.checked_add(TRACE_HEADER_SIZE))
        .ok_or_else(|| "trace record_count overflow".to_string())?;
    if bytes.len() < expected_len {
        return Err(format!(
            "truncated trace: header declares {record_count} records ({expected_len} bytes), got {} bytes",
            bytes.len()
        ));
    }

    let mut spans = Vec::with_capacity(record_count as usize);
    for i in 0..(record_count as usize) {
        let off = TRACE_HEADER_SIZE + i * SPAN_RECORD_SIZE;
        let rec = &bytes[off..off + SPAN_RECORD_SIZE];
        spans.push(SpanEvent {
            func_addr: u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]),
            caller_addr: u32::from_le_bytes([rec[4], rec[5], rec[6], rec[7]]),
            start_cycles: u64::from_le_bytes([
                rec[8], rec[9], rec[10], rec[11], rec[12], rec[13], rec[14], rec[15],
            ]),
            end_cycles: u64::from_le_bytes([
                rec[16], rec[17], rec[18], rec[19], rec[20], rec[21], rec[22], rec[23],
            ]),
            instructions: u64::from_le_bytes([
                rec[24], rec[25], rec[26], rec[27], rec[28], rec[29], rec[30], rec[31],
            ]),
            core_id: u16::from_le_bytes([rec[32], rec[33]]),
            depth: u16::from_le_bytes([rec[34], rec[35]]),
            flags: u16::from_le_bytes([rec[36], rec[37]]),
        });
    }

    Ok(ParsedTrace {
        header: TraceHeader {
            version,
            flags,
            arch,
            cpu_hz,
            record_count,
            dropped_count,
            record_size,
        },
        spans,
    })
}

/// Offline ELF32 symbol table index for resolving function addresses to names.
#[derive(Debug, Clone, Default)]
pub struct SymbolResolver {
    exact: BTreeMap<u32, String>,
    ranges: Vec<(u32, u32, String)>,
}

impl SymbolResolver {
    /// Build a [`SymbolResolver`] from an ELF32 binary's `.symtab` section.
    pub fn from_elf32(bytes: &[u8]) -> Result<Self, String> {
        let (hdr, _) = parse_elf32(bytes)?;
        let sections = parse_elf32_sections(bytes, &hdr)?;
        let syms = parse_elf32_symbols(bytes, &sections)?;

        let mut exact = BTreeMap::new();
        let mut ranges = Vec::new();

        // First pass: prefer STT_FUNC symbols.
        for sym in &syms {
            if sym.name.is_empty() || sym.st_shndx == 0 {
                continue;
            }
            if sym.st_type() == STT_FUNC {
                exact
                    .entry(sym.st_value)
                    .or_insert_with(|| sym.name.clone());
                if sym.st_size > 0 {
                    let end = sym.st_value.saturating_add(sym.st_size);
                    ranges.push((sym.st_value, end, sym.name.clone()));
                }
            }
        }

        // Second pass: fall back to non-FUNC named symbols for exact matches.
        for sym in &syms {
            if sym.name.is_empty() || sym.st_shndx == 0 || sym.st_type() == STT_FUNC {
                continue;
            }
            exact
                .entry(sym.st_value)
                .or_insert_with(|| sym.name.clone());
        }

        ranges.sort_by_key(|(start, end, _)| (*start, *end));
        let mut normalized = Vec::with_capacity(ranges.len());
        let mut covered_end = 0u32;
        for (start, end, name) in ranges {
            let effective_start = start.max(covered_end);
            if effective_start < end {
                normalized.push((effective_start, end, name));
                covered_end = end;
            }
        }
        Ok(Self {
            exact,
            ranges: normalized,
        })
    }

    /// Resolve a 32-bit function address to a borrowed symbol name if present in the ELF.
    fn resolve_symbol(&self, addr: u32) -> Option<&str> {
        if let Some(name) = self.exact.get(&addr) {
            return Some(name.as_str());
        }
        let idx = self.ranges.partition_point(|(start, _, _)| *start <= addr);
        if idx > 0 {
            let (_, end, name) = &self.ranges[idx - 1];
            if addr < *end {
                return Some(name.as_str());
            }
        }
        None
    }

    /// Resolve a 32-bit function address to its symbol name, or `"0x<addr:08x>"` if unknown.
    pub fn resolve(&self, addr: u32) -> String {
        match self.resolve_symbol(addr) {
            Some(name) => name.to_string(),
            None => format!("0x{addr:08x}"),
        }
    }
}

fn resolve_cow<'a>(resolver: Option<&'a SymbolResolver>, addr: u32) -> Cow<'a, str> {
    match resolver.and_then(|r| r.resolve_symbol(addr)) {
        Some(name) => Cow::Borrowed(name),
        None => Cow::Owned(format!("0x{addr:08x}")),
    }
}

/// Sort order for per-function summary tables and JSON reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Max,
    Mean,
    P99,
    Total,
    Calls,
    Name,
}

impl SortKey {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "max" | "wcet" => Ok(Self::Max),
            "mean" | "avg" => Ok(Self::Mean),
            "p99" => Ok(Self::P99),
            "total" => Ok(Self::Total),
            "calls" => Ok(Self::Calls),
            "name" => Ok(Self::Name),
            other => Err(format!(
                "invalid --sort '{other}' (expected max, mean, p99, total, calls, or name)"
            )),
        }
    }
}

/// Aggregated execution-time statistics for a single profiled function.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionStats {
    pub name: String,
    pub address: u32,
    pub calls: u64,
    pub total_cycles: u64,
    pub min_cycles: u64,
    pub mean_cycles: f64,
    pub p99_cycles: u64,
    pub max_cycles: u64,
    pub total_instructions: u64,
    pub ipc: Option<f64>,
    pub overflow_count: u64,
}

/// Complete offline profiling report.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileReport {
    pub arch: TraceArch,
    pub cpu_hz: u32,
    pub total_spans: u64,
    pub dropped_spans: u32,
    pub overflow_spans: u64,
    pub functions: Vec<FunctionStats>,
    pub budget: Option<BudgetResult>,
}

/// Optional WCET budget configuration parsed from JSON (`--budget <FILE>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetConfig {
    pub functions: BTreeMap<String, u64>,
    pub max_dropped: Option<u32>,
    pub fail_on_overflow: bool,
    pub allow_missing: bool,
}

/// A single budget threshold violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetViolation {
    pub target: String,
    pub kind: String,
    pub limit: u64,
    pub observed: u64,
}

/// Outcome of evaluating a [`BudgetConfig`] against a [`ProfileReport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetResult {
    pub passed: bool,
    pub checked_functions: usize,
    pub matched_functions: usize,
    pub missing_functions: usize,
    pub violations: Vec<BudgetViolation>,
    pub hint: Option<String>,
}

/// Compute per-function call count, min, mean, p99, max WCET, and IPC statistics.
pub fn analyze_trace(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    sort: SortKey,
) -> ProfileReport {
    struct AddrAcc {
        first_seen: usize,
        calls: u64,
        durations: Vec<u64>,
        total_cycles: u64,
        total_instructions: u64,
        overflow_count: u64,
    }

    struct Acc {
        first_seen: usize,
        address: u32,
        calls: u64,
        durations: Vec<u64>,
        total_cycles: u64,
        total_instructions: u64,
        overflow_count: u64,
    }

    let mut by_addr: HashMap<u32, AddrAcc> = HashMap::new();
    let mut overflow_spans = 0u64;

    for (idx, span) in trace.spans.iter().enumerate() {
        let entry = by_addr.entry(span.func_addr).or_insert_with(|| AddrAcc {
            first_seen: idx,
            calls: 0,
            durations: Vec::new(),
            total_cycles: 0,
            total_instructions: 0,
            overflow_count: 0,
        });
        entry.calls += 1;
        match span.checked_duration_cycles() {
            Some(dur) => {
                entry.durations.push(dur);
                entry.total_cycles = entry.total_cycles.saturating_add(dur);
                entry.total_instructions =
                    entry.total_instructions.saturating_add(span.instructions);
            }
            None => {
                overflow_spans += 1;
                entry.overflow_count += 1;
            }
        }
    }

    let mut groups: HashMap<Cow<'_, str>, Acc> = HashMap::with_capacity(by_addr.len());
    for (addr, mut addr_acc) in by_addr {
        let name = resolve_cow(resolver, addr);
        match groups.entry(name) {
            Entry::Vacant(v) => {
                v.insert(Acc {
                    first_seen: addr_acc.first_seen,
                    address: addr,
                    calls: addr_acc.calls,
                    durations: addr_acc.durations,
                    total_cycles: addr_acc.total_cycles,
                    total_instructions: addr_acc.total_instructions,
                    overflow_count: addr_acc.overflow_count,
                });
            }
            Entry::Occupied(mut o) => {
                let acc = o.get_mut();
                if addr_acc.first_seen < acc.first_seen {
                    acc.first_seen = addr_acc.first_seen;
                    acc.address = addr;
                }
                acc.calls += addr_acc.calls;
                acc.durations.append(&mut addr_acc.durations);
                acc.total_cycles = acc.total_cycles.saturating_add(addr_acc.total_cycles);
                acc.total_instructions = acc
                    .total_instructions
                    .saturating_add(addr_acc.total_instructions);
                acc.overflow_count += addr_acc.overflow_count;
            }
        }
    }

    let mut functions: Vec<FunctionStats> = groups
        .into_iter()
        .map(|(name, mut acc)| {
            acc.durations.sort_unstable();
            let valid_calls = acc.durations.len() as u64;
            let min_cycles = *acc.durations.first().unwrap_or(&0);
            let max_cycles = *acc.durations.last().unwrap_or(&0);
            let mean_cycles = if valid_calls > 0 {
                acc.total_cycles as f64 / valid_calls as f64
            } else {
                0.0
            };
            let p99_cycles = compute_percentile(&acc.durations, 99);
            let ipc = if acc.total_instructions > 0 && acc.total_cycles > 0 {
                Some(acc.total_instructions as f64 / acc.total_cycles as f64)
            } else {
                None
            };
            FunctionStats {
                name: name.into_owned(),
                address: acc.address,
                calls: acc.calls,
                total_cycles: acc.total_cycles,
                min_cycles,
                mean_cycles,
                p99_cycles,
                max_cycles,
                total_instructions: acc.total_instructions,
                ipc,
                overflow_count: acc.overflow_count,
            }
        })
        .collect();

    functions.sort_by(|a, b| match sort {
        SortKey::Max => b
            .max_cycles
            .cmp(&a.max_cycles)
            .then_with(|| a.name.cmp(&b.name)),
        SortKey::Mean => b
            .mean_cycles
            .total_cmp(&a.mean_cycles)
            .then_with(|| a.name.cmp(&b.name)),
        SortKey::P99 => b
            .p99_cycles
            .cmp(&a.p99_cycles)
            .then_with(|| a.name.cmp(&b.name)),
        SortKey::Total => b
            .total_cycles
            .cmp(&a.total_cycles)
            .then_with(|| a.name.cmp(&b.name)),
        SortKey::Calls => b.calls.cmp(&a.calls).then_with(|| a.name.cmp(&b.name)),
        SortKey::Name => a.name.cmp(&b.name),
    });

    ProfileReport {
        arch: trace.header.arch,
        cpu_hz: trace.header.cpu_hz,
        total_spans: trace.spans.len() as u64,
        dropped_spans: trace.header.dropped_count,
        overflow_spans,
        functions,
        budget: None,
    }
}

fn compute_percentile(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let n = sorted.len();
    // Nearest-rank percentile: ceil(pct / 100 * n) - 1, using exact integer arithmetic.
    let idx = (pct * n).div_ceil(100).saturating_sub(1).min(n - 1);
    sorted[idx]
}

/// Parse a WCET budget JSON file.
///
/// Accepts either:
/// - Structured object: `{"functions": {"fn_a": 1000}, "max_dropped": 0, "fail_on_overflow": true, "allow_missing": false}`
/// - Flat map shorthand: `{"fn_a": 1000, "fn_b": 2500}`
///
/// `fail_on_overflow` defaults to `true` (fail-closed) for both flat and structured
/// budgets unless the structured budget explicitly sets `"fail_on_overflow": false`.
pub fn parse_budget_json(input: &str) -> Result<BudgetConfig, String> {
    let root = parse_json(input)?;
    let JsonValue::Object(obj) = root else {
        return Err("budget JSON root must be an object".to_string());
    };

    let is_structured = obj.contains_key("functions")
        || obj.contains_key("max_cycles")
        || obj.contains_key("max_dropped")
        || obj.contains_key("fail_on_overflow")
        || obj.contains_key("allow_missing");

    let mut functions = BTreeMap::new();
    let mut max_dropped = None;
    let mut fail_on_overflow = true;
    let mut allow_missing = false;

    if is_structured {
        for (k, v) in &obj {
            match k.as_str() {
                "functions" | "max_cycles" => {
                    let JsonValue::Object(map) = v else {
                        return Err(format!("budget key '{k}' must be an object"));
                    };
                    for (fn_name, limit_val) in map {
                        let Some(limit) = limit_val.as_u64() else {
                            return Err(format!(
                                "budget for function '{fn_name}' must be a non-negative integer"
                            ));
                        };
                        functions.insert(fn_name.clone(), limit);
                    }
                }
                "max_dropped" => match v {
                    JsonValue::Null => max_dropped = None,
                    _ => {
                        let Some(n) = v.as_u64() else {
                            return Err(
                                "budget 'max_dropped' must be a non-negative integer".into()
                            );
                        };
                        let n_u32 = u32::try_from(n)
                            .map_err(|_| "budget 'max_dropped' exceeds u32::MAX".to_string())?;
                        max_dropped = Some(n_u32);
                    }
                },
                "fail_on_overflow" => {
                    let JsonValue::Bool(b) = v else {
                        return Err("budget 'fail_on_overflow' must be a boolean".to_string());
                    };
                    fail_on_overflow = *b;
                }
                "allow_missing" => {
                    let JsonValue::Bool(b) = v else {
                        return Err("budget 'allow_missing' must be a boolean".to_string());
                    };
                    allow_missing = *b;
                }
                other => {
                    return Err(format!(
                        "unknown top-level key '{other}' in structured budget JSON"
                    ));
                }
            }
        }
    } else {
        for (fn_name, limit_val) in &obj {
            let Some(limit) = limit_val.as_u64() else {
                return Err(format!(
                    "budget for function '{fn_name}' must be a non-negative integer"
                ));
            };
            functions.insert(fn_name.clone(), limit);
        }
    }

    Ok(BudgetConfig {
        functions,
        max_dropped,
        fail_on_overflow,
        allow_missing,
    })
}

/// Returns `true` if `name` is formatted as a raw 32-bit hex address such as `0x80001000`.
pub fn is_hex_address(name: &str) -> bool {
    name.strip_prefix("0x")
        .or_else(|| name.strip_prefix("0X"))
        .is_some_and(|hex| {
            !hex.is_empty() && hex.len() <= 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Build an actionable `--elf <PATH>` hint when `--elf` was omitted and non-hex budgeted symbols
/// were missing from the trace.
pub fn missing_elf_hint(budget: &BudgetResult, has_elf: bool) -> Option<String> {
    if has_elf {
        return None;
    }
    let has_missing_non_hex = budget
        .violations
        .iter()
        .any(|v| v.kind == "missing_symbol" && !is_hex_address(&v.target));
    if has_missing_non_hex {
        Some(
            "--elf <PATH> was not provided, so trace spans are identified by raw hex addresses (e.g. 0x80001000). Pass --elf <PATH> to resolve function symbol names.".to_string(),
        )
    } else {
        None
    }
}

/// Evaluate `budget` against `report`, returning all deterministic violations.
pub fn evaluate_budget(report: &ProfileReport, budget: &BudgetConfig) -> BudgetResult {
    let mut violations = Vec::new();
    let mut matched_functions = 0usize;
    let mut missing_functions = 0usize;
    let by_name: BTreeMap<&str, &FunctionStats> = report
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();

    for (fn_name, &limit) in &budget.functions {
        if let Some(stats) = by_name.get(fn_name.as_str()) {
            matched_functions += 1;
            if stats.max_cycles > limit {
                violations.push(BudgetViolation {
                    target: fn_name.clone(),
                    kind: "max_cycles".to_string(),
                    limit,
                    observed: stats.max_cycles,
                });
            }
        } else {
            missing_functions += 1;
            if !budget.allow_missing {
                violations.push(BudgetViolation {
                    target: fn_name.clone(),
                    kind: "missing_symbol".to_string(),
                    limit,
                    observed: 0,
                });
            }
        }
    }

    if let Some(max_dropped) = budget.max_dropped
        && report.dropped_spans > max_dropped
    {
        violations.push(BudgetViolation {
            target: "<trace>".to_string(),
            kind: "max_dropped".to_string(),
            limit: u64::from(max_dropped),
            observed: u64::from(report.dropped_spans),
        });
    }

    if budget.fail_on_overflow && report.overflow_spans > 0 {
        violations.push(BudgetViolation {
            target: "<trace>".to_string(),
            kind: "overflow_spans".to_string(),
            limit: 0,
            observed: report.overflow_spans,
        });
    }

    BudgetResult {
        passed: violations.is_empty(),
        checked_functions: budget.functions.len(),
        matched_functions,
        missing_functions,
        violations,
        hint: None,
    }
}

/// Formatting options for `rustauto-prof` output renderers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FormatOptions {
    pub demangle: bool,
}

fn fmt_symbol_name(name: &str, demangle: bool) -> Cow<'_, str> {
    if demangle {
        rustauto_elf::demangle_with_suffix(name)
    } else {
        Cow::Borrowed(name)
    }
}

fn sanitize_folded_frame(name: &str) -> Cow<'_, str> {
    if name.contains([';', '\r', '\n']) {
        Cow::Owned(name.replace(';', ",").replace(['\r', '\n'], " "))
    } else {
        Cow::Borrowed(name)
    }
}

/// Format a concise plain-text budget check summary suitable for tables or `stderr` diagnostics.
pub fn format_budget_summary(budget: &BudgetResult) -> String {
    format_budget_summary_with_options(budget, &FormatOptions::default())
}

/// Format a concise plain-text budget check summary with formatting options.
pub fn format_budget_summary_with_options(budget: &BudgetResult, opts: &FormatOptions) -> String {
    let mut out = String::new();
    if budget.passed {
        if budget.missing_functions > 0 {
            let _ = writeln!(
                out,
                "Budget check: PASS ({}/{} budgeted function(s) matched, {} missing allowed)",
                budget.matched_functions, budget.checked_functions, budget.missing_functions
            );
        } else {
            let _ = writeln!(
                out,
                "Budget check: PASS ({}/{} budgeted function(s) matched)",
                budget.matched_functions, budget.checked_functions
            );
        }
    } else {
        if budget.missing_functions > 0 {
            let _ = writeln!(
                out,
                "Budget check: FAIL ({} violation(s); {}/{} budgeted function(s) matched, {} missing)",
                budget.violations.len(),
                budget.matched_functions,
                budget.checked_functions,
                budget.missing_functions
            );
        } else {
            let _ = writeln!(
                out,
                "Budget check: FAIL ({} violation(s); {}/{} budgeted function(s) matched)",
                budget.violations.len(),
                budget.matched_functions,
                budget.checked_functions
            );
        }
        for v in &budget.violations {
            let target = fmt_symbol_name(&v.target, opts.demangle);
            if v.kind == "missing_symbol" {
                let _ = writeln!(
                    out,
                    "  - {} ({}): symbol not found in trace (limit {})",
                    target, v.kind, v.limit
                );
            } else {
                let _ = writeln!(
                    out,
                    "  - {} ({}): observed {} > limit {}",
                    target, v.kind, v.observed, v.limit
                );
            }
        }
        if let Some(hint) = &budget.hint {
            let _ = writeln!(out, "Hint: {hint}");
        }
    }
    out
}

/// Format a human-readable WCET summary table.
pub fn format_table(report: &ProfileReport) -> String {
    format_table_with_options(report, &FormatOptions::default())
}

/// Format a human-readable WCET summary table with formatting options.
pub fn format_table_with_options(report: &ProfileReport, opts: &FormatOptions) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "RustAuto Execution Profile Summary (arch={}, cpu_hz={}, spans={}, dropped={}, overflow={})",
        report.arch.as_str(),
        report.cpu_hz,
        report.total_spans,
        report.dropped_spans,
        report.overflow_spans
    );
    let _ = writeln!(
        out,
        "{:<28} {:>6} {:>10} {:>10} {:>10} {:>10} {:>12} {:>6}",
        "Function", "Calls", "Min(cyc)", "Mean(cyc)", "P99(cyc)", "Max(WCET)", "Total(cyc)", "IPC"
    );
    let _ = writeln!(out, "{}", "-".repeat(100));

    for f in &report.functions {
        let ipc_str = match f.ipc {
            Some(v) => format!("{v:.2}"),
            None => "-".to_string(),
        };
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        let _ = writeln!(
            out,
            "{:<28} {:>6} {:>10} {:>10.1} {:>10} {:>10} {:>12} {:>6}",
            display_name,
            f.calls,
            f.min_cycles,
            f.mean_cycles,
            f.p99_cycles,
            f.max_cycles,
            f.total_cycles,
            ipc_str
        );
    }

    if let Some(budget) = &report.budget {
        let _ = writeln!(out);
        out.push_str(&format_budget_summary_with_options(budget, opts));
    }

    out
}

/// Format a deterministic machine-readable JSON summary report.
pub fn format_json(report: &ProfileReport) -> String {
    format_json_with_options(report, &FormatOptions::default())
}

/// Format a deterministic machine-readable JSON summary report with formatting options.
pub fn format_json_with_options(report: &ProfileReport, opts: &FormatOptions) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(out, "  \"arch\": \"{}\",", report.arch.as_str());
    let _ = writeln!(out, "  \"cpu_hz\": {},", report.cpu_hz);
    let _ = writeln!(out, "  \"total_spans\": {},", report.total_spans);
    let _ = writeln!(out, "  \"dropped_spans\": {},", report.dropped_spans);
    let _ = writeln!(out, "  \"overflow_spans\": {},", report.overflow_spans);
    out.push_str("  \"functions\": [\n");
    for (idx, f) in report.functions.iter().enumerate() {
        let comma = if idx + 1 < report.functions.len() {
            ","
        } else {
            ""
        };
        let ipc_json = match f.ipc {
            Some(v) => format!("{v:.4}"),
            None => "null".to_string(),
        };
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        let _ = writeln!(
            out,
            "    {{\"name\": {}, \"address\": \"0x{:08x}\", \"calls\": {}, \"min_cycles\": {}, \"mean_cycles\": {:.2}, \"p99_cycles\": {}, \"max_cycles\": {}, \"total_cycles\": {}, \"total_instructions\": {}, \"ipc\": {}, \"overflow_count\": {}}}{}",
            escape_json_string(&display_name),
            f.address,
            f.calls,
            f.min_cycles,
            f.mean_cycles,
            f.p99_cycles,
            f.max_cycles,
            f.total_cycles,
            f.total_instructions,
            ipc_json,
            f.overflow_count,
            comma
        );
    }
    if let Some(budget) = &report.budget {
        out.push_str("  ],\n");
        out.push_str("  \"budget_check\": {\n");
        let _ = writeln!(out, "    \"passed\": {},", budget.passed);
        let _ = writeln!(
            out,
            "    \"checked_functions\": {},",
            budget.checked_functions
        );
        let _ = writeln!(
            out,
            "    \"matched_functions\": {},",
            budget.matched_functions
        );
        let _ = writeln!(
            out,
            "    \"missing_functions\": {},",
            budget.missing_functions
        );
        out.push_str("    \"violations\": [\n");
        for (idx, v) in budget.violations.iter().enumerate() {
            let comma = if idx + 1 < budget.violations.len() {
                ","
            } else {
                ""
            };
            let target = fmt_symbol_name(&v.target, opts.demangle);
            let _ = writeln!(
                out,
                "      {{\"target\": {}, \"kind\": {}, \"limit\": {}, \"observed\": {}}}{}",
                escape_json_string(&target),
                escape_json_string(&v.kind),
                v.limit,
                v.observed,
                comma
            );
        }
        out.push_str("    ]\n");
        out.push_str("  }\n");
    } else {
        out.push_str("  ]\n");
    }
    out.push_str("}\n");
    out
}

/// Export spans as Chrome Trace Event JSON compatible with Perfetto and `chrome://tracing`.
pub fn format_chrome_trace(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    cpu_hz_override: Option<u32>,
) -> String {
    format_chrome_trace_with_options(trace, resolver, cpu_hz_override, &FormatOptions::default())
}

/// Export spans as Chrome Trace Event JSON with formatting options.
pub fn format_chrome_trace_with_options(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    cpu_hz_override: Option<u32>,
    opts: &FormatOptions,
) -> String {
    let cpu_hz = cpu_hz_override.unwrap_or(trace.header.cpu_hz);
    let mut ordered = trace.spans.clone();
    ordered.sort_by_key(|s| (s.start_cycles, s.depth, s.core_id, s.func_addr));

    let cycles_to_us = |cycles: u64| -> f64 {
        if cpu_hz > 0 {
            (cycles as f64) * 1_000_000.0 / (cpu_hz as f64)
        } else {
            cycles as f64
        }
    };

    let mut out = String::with_capacity(128 + ordered.len().saturating_mul(224));
    out.push_str("{\n");
    out.push_str("  \"displayTimeUnit\": \"ns\",\n");
    let _ = writeln!(
        out,
        "  \"metadata\": {{\"arch\": \"{}\", \"cpu_hz\": {}, \"dropped_spans\": {}}},\n  \"traceEvents\": [",
        trace.header.arch.as_str(),
        cpu_hz,
        trace.header.dropped_count
    );

    let mut escaped_names: HashMap<u32, String> = HashMap::new();
    for (idx, span) in ordered.iter().enumerate() {
        let comma = if idx + 1 < ordered.len() { "," } else { "" };
        let escaped_name = escaped_names.entry(span.func_addr).or_insert_with(|| {
            let raw = resolve_cow(resolver, span.func_addr);
            let display = fmt_symbol_name(raw.as_ref(), opts.demangle);
            escape_json_string(display.as_ref())
        });
        let ts_us = cycles_to_us(span.start_cycles);
        if let Some(dur_cyc) = span.checked_duration_cycles() {
            let dur_us = cycles_to_us(dur_cyc);
            let _ = writeln!(
                out,
                "    {{\"name\": {}, \"cat\": \"function\", \"ph\": \"X\", \"ts\": {:.3}, \"dur\": {:.3}, \"pid\": 1, \"tid\": {}, \"args\": {{\"addr\": \"0x{:08x}\", \"cycles\": {}, \"instructions\": {}, \"depth\": {}, \"overflow\": false}}}}{}",
                escaped_name,
                ts_us,
                dur_us,
                span.core_id,
                span.func_addr,
                dur_cyc,
                span.instructions,
                span.depth,
                comma
            );
        } else {
            let _ = writeln!(
                out,
                "    {{\"name\": {}, \"cat\": \"function\", \"ph\": \"i\", \"s\": \"t\", \"ts\": {:.3}, \"pid\": 1, \"tid\": {}, \"args\": {{\"addr\": \"0x{:08x}\", \"cycles\": null, \"instructions\": {}, \"depth\": {}, \"overflow\": true}}}}{}",
                escaped_name,
                ts_us,
                span.core_id,
                span.func_addr,
                span.instructions,
                span.depth,
                comma
            );
        }
    }

    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Export nested call stacks in Brendan Gregg folded-stack format (`root;child;leaf <self_cycles>`).
pub fn format_folded_stacks(trace: &ParsedTrace, resolver: Option<&SymbolResolver>) -> String {
    format_folded_stacks_with_options(trace, resolver, &FormatOptions::default())
}

/// Export nested call stacks in Brendan Gregg folded-stack format with formatting options.
pub fn format_folded_stacks_with_options(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    opts: &FormatOptions,
) -> String {
    let mut by_core: BTreeMap<u16, Vec<SpanEvent>> = BTreeMap::new();
    for &span in &trace.spans {
        if span.checked_duration_cycles().is_some() {
            by_core.entry(span.core_id).or_default().push(span);
        }
    }

    let mut folded: BTreeMap<String, u64> = BTreeMap::new();
    let mut addr_to_idx: HashMap<u32, usize> = HashMap::new();
    let mut names: Vec<Cow<'_, str>> = Vec::new();
    let mut key_buf = String::new();

    struct ActiveFrame {
        name_idx: usize,
        end_cycles: u64,
        depth: u16,
        self_cycles: u64,
    }

    fn pop_frame(
        stack: &mut Vec<ActiveFrame>,
        folded: &mut BTreeMap<String, u64>,
        names: &[Cow<'_, str>],
        key_buf: &mut String,
    ) {
        if let Some(frame) = stack.pop() {
            if frame.self_cycles == 0 {
                return;
            }
            key_buf.clear();
            for ancestor in stack.iter() {
                key_buf.push_str(names[ancestor.name_idx].as_ref());
                key_buf.push(';');
            }
            key_buf.push_str(names[frame.name_idx].as_ref());
            if let Some(cycles) = folded.get_mut(key_buf.as_str()) {
                *cycles += frame.self_cycles;
            } else {
                folded.insert(key_buf.clone(), frame.self_cycles);
            }
        }
    }

    for spans in by_core.values_mut() {
        spans.sort_by_key(|s| (s.start_cycles, s.depth, std::cmp::Reverse(s.end_cycles)));
        let mut stack: Vec<ActiveFrame> = Vec::new();

        for span in spans.iter() {
            while let Some(top) = stack.last() {
                if top.end_cycles <= span.start_cycles || top.depth >= span.depth {
                    pop_frame(&mut stack, &mut folded, &names, &mut key_buf);
                } else {
                    break;
                }
            }

            let Some(dur) = span.checked_duration_cycles() else {
                continue;
            };
            if let Some(parent) = stack.last_mut() {
                parent.self_cycles = parent.self_cycles.saturating_sub(dur);
            }

            let name_idx = *addr_to_idx.entry(span.func_addr).or_insert_with(|| {
                let idx = names.len();
                let resolved = resolve_cow(resolver, span.func_addr);
                let frame_name: Cow<'_, str> = if opts.demangle {
                    let demangled = rustauto_elf::demangle_with_suffix(resolved.as_ref());
                    Cow::Owned(sanitize_folded_frame(demangled.as_ref()).into_owned())
                } else {
                    resolved
                };
                names.push(frame_name);
                idx
            });
            stack.push(ActiveFrame {
                name_idx,
                end_cycles: span.end_cycles,
                depth: span.depth,
                self_cycles: dur,
            });
        }

        while !stack.is_empty() {
            pop_frame(&mut stack, &mut folded, &names, &mut key_buf);
        }
    }

    let mut out = String::new();
    for (stack_key, cycles) in folded {
        if cycles > 0 {
            let _ = writeln!(out, "{stack_key} {cycles}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::test_support::Elf32Builder;
    use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_EXECINSTR};
    use rustauto_profile::timing::{CycleSource, SpanRingBuffer, TraceArch as TargetArch};
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TestClock {
        cycles: AtomicU64,
        insns: AtomicU64,
    }

    impl TestClock {
        const fn new() -> Self {
            Self {
                cycles: AtomicU64::new(0),
                insns: AtomicU64::new(0),
            }
        }
        fn advance(&self, dc: u64, di: u64) {
            self.cycles.fetch_add(dc, Ordering::Relaxed);
            self.insns.fetch_add(di, Ordering::Relaxed);
        }
    }

    impl CycleSource for TestClock {
        fn read_cycles(&self) -> u64 {
            self.cycles.load(Ordering::Relaxed)
        }
        fn read_instructions(&self) -> u64 {
            self.insns.load(Ordering::Relaxed)
        }
    }

    fn build_sample_elf() -> Vec<u8> {
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
        b.add_func_symbol("control_loop", 0x8000_0100, 0x80, text)
            .add_func_symbol("pid_step", 0x8000_0200, 0x40, text);
        b.build()
    }

    fn build_sample_trace() -> Vec<u8> {
        let ring: SpanRingBuffer<16> = SpanRingBuffer::new(TargetArch::TriCore, 300_000_000);
        let clk = TestClock::new();
        clk.advance(1000, 0);

        for iter in 0..3u64 {
            let _outer = ring.enter_span(0x8000_0100, &clk);
            clk.advance(100, 80);
            {
                let _inner = ring.enter_span(0x8000_0200, &clk);
                clk.advance(200 + iter * 100, 180 + iter * 90);
            }
            clk.advance(50, 40);
        }

        let mut scratch = [0u8; 32];
        let mut bytes = Vec::new();
        ring.stream_chunks(&mut scratch, |chunk| -> Result<(), ()> {
            bytes.extend_from_slice(chunk);
            Ok(())
        })
        .unwrap();
        bytes
    }

    #[test]
    fn parses_trace_resolves_symbols_and_computes_wcet_chrome_and_folded() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();
        let raw = build_sample_trace();
        let parsed = parse_trace(&raw).unwrap();

        assert_eq!(parsed.header.arch, TraceArch::TriCore);
        assert_eq!(parsed.header.cpu_hz, 300_000_000);
        assert_eq!(parsed.spans.len(), 6);

        let report = analyze_trace(&parsed, Some(&resolver), SortKey::Max);
        assert_eq!(report.functions.len(), 2);
        assert_eq!(report.functions[0].name, "control_loop");
        assert_eq!(report.functions[0].calls, 3);
        assert_eq!(report.functions[0].min_cycles, 350);
        assert_eq!(report.functions[0].max_cycles, 550);
        assert_eq!(report.functions[0].p99_cycles, 550);

        assert_eq!(report.functions[1].name, "pid_step");
        assert_eq!(report.functions[1].min_cycles, 200);
        assert_eq!(report.functions[1].max_cycles, 400);

        // Verify JSON summary is valid JSON.
        let json_str = format_json(&report);
        let parsed_json = parse_json(&json_str).unwrap();
        assert!(matches!(parsed_json, JsonValue::Object(_)));

        // Verify Chrome Trace JSON is valid JSON with 6 traceEvents.
        let chrome_str = format_chrome_trace(&parsed, Some(&resolver), None);
        let chrome_json = parse_json(&chrome_str).unwrap();
        let JsonValue::Object(obj) = chrome_json else {
            panic!("expected Chrome Trace root object");
        };
        let Some(JsonValue::Array(events)) = obj.get("traceEvents") else {
            panic!("expected traceEvents array");
        };
        assert_eq!(events.len(), 6);

        // Verify folded stacks attribute self-cycles accurately:
        // control_loop self = 3 * (100 + 50) = 450
        // control_loop;pid_step self = 200 + 300 + 400 = 900
        let folded = format_folded_stacks(&parsed, Some(&resolver));
        assert!(folded.contains("control_loop 450\n"), "{folded}");
        assert!(folded.contains("control_loop;pid_step 900\n"), "{folded}");
    }

    #[test]
    fn budget_evaluation_detects_violations_and_passes_within_limits() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();
        let parsed = parse_trace(&build_sample_trace()).unwrap();
        let report = analyze_trace(&parsed, Some(&resolver), SortKey::Max);

        let ok_budget = parse_budget_json(r#"{"control_loop": 600, "pid_step": 400}"#).unwrap();
        let res_ok = evaluate_budget(&report, &ok_budget);
        assert!(res_ok.passed);
        assert!(res_ok.violations.is_empty());

        let fail_budget = parse_budget_json(
            r#"{"functions": {"control_loop": 500, "pid_step": 350}, "max_dropped": 0}"#,
        )
        .unwrap();
        let res_fail = evaluate_budget(&report, &fail_budget);
        assert!(!res_fail.passed);
        assert_eq!(res_fail.violations.len(), 2);
        assert_eq!(res_fail.violations[0].target, "control_loop");
        assert_eq!(res_fail.violations[0].observed, 550);
        assert_eq!(res_fail.violations[1].target, "pid_step");
        assert_eq!(res_fail.violations[1].observed, 400);
    }

    #[test]
    fn symbol_resolver_matches_linear_scan_for_overlaps_aliases_and_unknowns() {
        use rustauto_elf::test_support::{STB_GLOBAL, SymbolSpec};

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let text = b.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x400]);
        // Aliased symbols at identical range [0x8000_0100, 0x8000_0140)
        b.add_func_symbol("alias_first", 0x8000_0100, 0x40, text)
            .add_func_symbol("alias_second", 0x8000_0100, 0x40, text)
            // Longer range sharing the same start [0x8000_0100, 0x8000_0180)
            .add_func_symbol("alias_longer", 0x8000_0100, 0x80, text)
            // Partially overlapping range [0x8000_0160, 0x8000_01c0)
            .add_func_symbol("partial_overlap", 0x8000_0160, 0x60, text)
            // Nested range completely inside partial_overlap [0x8000_0190, 0x8000_01a0)
            .add_func_symbol("nested_inner", 0x8000_0190, 0x10, text)
            // Disjoint function [0x8000_0200, 0x8000_0220)
            .add_func_symbol("disjoint_fn", 0x8000_0200, 0x20, text)
            // Non-FUNC symbol at an interior address and a standalone address
            .add_symbol(SymbolSpec::typed(
                "interior_label",
                0x8000_0170,
                0,
                STB_GLOBAL << 4,
                text,
            ))
            .add_symbol(SymbolSpec::typed(
                "standalone_label",
                0x8000_0300,
                0,
                STB_GLOBAL << 4,
                text,
            ));

        let elf = b.build();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        // Build reference linear-scan model directly from ELF symbols.
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let syms = parse_elf32_symbols(&elf, &sections).unwrap();
        let mut ref_exact = BTreeMap::new();
        let mut ref_ranges = Vec::new();
        for sym in &syms {
            if sym.name.is_empty() || sym.st_shndx == 0 {
                continue;
            }
            if sym.st_type() == STT_FUNC {
                ref_exact
                    .entry(sym.st_value)
                    .or_insert_with(|| sym.name.clone());
                if sym.st_size > 0 {
                    ref_ranges.push((
                        sym.st_value,
                        sym.st_value.saturating_add(sym.st_size),
                        sym.name.clone(),
                    ));
                }
            }
        }
        for sym in &syms {
            if sym.name.is_empty() || sym.st_shndx == 0 || sym.st_type() == STT_FUNC {
                continue;
            }
            ref_exact
                .entry(sym.st_value)
                .or_insert_with(|| sym.name.clone());
        }
        ref_ranges.sort_by_key(|(s, e, _)| (*s, *e));

        let ref_resolve = |addr: u32| -> String {
            if let Some(name) = ref_exact.get(&addr) {
                return name.clone();
            }
            for (s, e, name) in &ref_ranges {
                if addr >= *s && addr < *e {
                    return name.clone();
                }
            }
            format!("0x{addr:08x}")
        };

        // Verify normalized ranges are strictly disjoint.
        for win in resolver.ranges.windows(2) {
            assert!(win[0].0 < win[0].1, "empty interval {:?}", win[0]);
            assert!(win[1].0 < win[1].1, "empty interval {:?}", win[1]);
            assert!(win[0].1 <= win[1].0, "overlapping intervals {:?}", win);
        }

        // Exhaustively check every address across the entire range plus boundaries and unknowns.
        for addr in (0x8000_00f0..=0x8000_0310).chain([0x0000_0000, 0x7fff_ffff, u32::MAX]) {
            assert_eq!(
                resolver.resolve(addr),
                ref_resolve(addr),
                "mismatch at addr 0x{addr:08x}"
            );
        }

        // Spot-check key precedence expectations.
        assert_eq!(resolver.resolve(0x8000_0100), "alias_first");
        assert_eq!(resolver.resolve(0x8000_0120), "alias_first");
        assert_eq!(resolver.resolve(0x8000_0140), "alias_longer");
        assert_eq!(resolver.resolve(0x8000_0160), "partial_overlap");
        assert_eq!(resolver.resolve(0x8000_0164), "alias_longer");
        assert_eq!(resolver.resolve(0x8000_0170), "interior_label");
        assert_eq!(resolver.resolve(0x8000_0180), "partial_overlap");
        assert_eq!(resolver.resolve(0x8000_0190), "nested_inner");
        assert_eq!(resolver.resolve(0x8000_0194), "partial_overlap");
        assert_eq!(resolver.resolve(0x8000_01c0), "0x800001c0");
        assert_eq!(resolver.resolve(0x8000_0210), "disjoint_fn");
        assert_eq!(resolver.resolve(0x8000_0300), "standalone_label");
    }

    #[test]
    fn analyze_trace_merges_interior_addresses_and_preserves_first_seen_address() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        let trace = ParsedTrace {
            header: TraceHeader {
                version: TRACE_VERSION,
                flags: HEADER_FLAG_HAS_INSTRUCTIONS,
                arch: TraceArch::TriCore,
                cpu_hz: 300_000_000,
                record_count: 3,
                dropped_count: 0,
                record_size: SPAN_RECORD_SIZE as u32,
            },
            spans: vec![
                // First seen span for control_loop is at interior offset +0x24
                SpanEvent {
                    func_addr: 0x8000_0124,
                    caller_addr: 0,
                    start_cycles: 100,
                    end_cycles: 250,
                    instructions: 100,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                // Second span for control_loop is at exact start +0x00
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 300,
                    end_cycles: 600,
                    instructions: 200,
                    core_id: 0,
                    depth: 0,
                    flags: SPAN_FLAG_OVERFLOW,
                },
                // Third span for control_loop is at interior offset +0x10
                SpanEvent {
                    func_addr: 0x8000_0110,
                    caller_addr: 0,
                    start_cycles: 700,
                    end_cycles: 800,
                    instructions: 50,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
            ],
        };

        let report = analyze_trace(&trace, Some(&resolver), SortKey::Max);
        assert_eq!(report.functions.len(), 1);
        let f = &report.functions[0];
        assert_eq!(f.name, "control_loop");
        assert_eq!(f.address, 0x8000_0124);
        assert_eq!(f.calls, 3);
        assert_eq!(f.min_cycles, 100);
        assert_eq!(f.max_cycles, 150);
        assert_eq!(f.total_cycles, 250);
        assert_eq!(f.total_instructions, 150);
        assert_eq!(f.overflow_count, 1);
        assert_eq!(report.overflow_spans, 1);
    }

    #[test]
    fn overflowed_spans_are_excluded_from_wcet_stats_and_ipc() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        let trace = ParsedTrace {
            header: TraceHeader {
                version: TRACE_VERSION,
                flags: HEADER_FLAG_HAS_INSTRUCTIONS | HEADER_FLAG_OVERFLOW_SEEN,
                arch: TraceArch::TriCore,
                cpu_hz: 300_000_000,
                record_count: 4,
                dropped_count: 0,
                record_size: SPAN_RECORD_SIZE as u32,
            },
            spans: vec![
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 100,
                    end_cycles: 300,
                    instructions: 150,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                // Wrapped TriCore CCNT span with SPAN_FLAG_OVERFLOW
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 0x7fff_ff00,
                    end_cycles: 0x0000_0100,
                    instructions: 0,
                    core_id: 0,
                    depth: 0,
                    flags: SPAN_FLAG_OVERFLOW,
                },
                // Unflagged regressed span must also be excluded
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 500,
                    end_cycles: 400,
                    instructions: 999,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 1000,
                    end_cycles: 1400,
                    instructions: 450,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
            ],
        };

        let report = analyze_trace(&trace, Some(&resolver), SortKey::Max);
        assert_eq!(report.overflow_spans, 2);
        assert_eq!(report.functions.len(), 1);
        let f = &report.functions[0];
        assert_eq!(f.name, "control_loop");
        assert_eq!(f.calls, 4);
        assert_eq!(f.overflow_count, 2);
        assert_eq!(f.min_cycles, 200);
        assert_eq!(f.max_cycles, 400);
        assert_eq!(f.p99_cycles, 400);
        assert_eq!(f.total_cycles, 600);
        assert!(
            (f.mean_cycles - 300.0).abs() < 1e-9,
            "mean={}",
            f.mean_cycles
        );
        assert_eq!(f.total_instructions, 600);
        assert!((f.ipc.unwrap() - 1.0).abs() < 1e-9, "ipc={:?}", f.ipc);
    }

    #[test]
    fn budget_defaults_fail_closed_on_overflow_and_allows_explicit_opt_out() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        let trace = ParsedTrace {
            header: TraceHeader {
                version: TRACE_VERSION,
                flags: HEADER_FLAG_OVERFLOW_SEEN,
                arch: TraceArch::TriCore,
                cpu_hz: 300_000_000,
                record_count: 2,
                dropped_count: 0,
                record_size: SPAN_RECORD_SIZE as u32,
            },
            spans: vec![
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 100,
                    end_cycles: 180,
                    instructions: 60,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 0x7fff_ff00,
                    end_cycles: 0x0000_0100,
                    instructions: 0,
                    core_id: 0,
                    depth: 0,
                    flags: SPAN_FLAG_OVERFLOW,
                },
            ],
        };

        let report = analyze_trace(&trace, Some(&resolver), SortKey::Max);
        assert_eq!(report.functions[0].max_cycles, 80);
        assert_eq!(report.overflow_spans, 1);

        // Flat budget map defaults to fail_on_overflow = true.
        let flat = parse_budget_json(r#"{"control_loop": 100}"#).unwrap();
        assert!(flat.fail_on_overflow);
        let flat_res = evaluate_budget(&report, &flat);
        assert!(!flat_res.passed);
        assert_eq!(flat_res.violations.len(), 1);
        assert_eq!(flat_res.violations[0].kind, "overflow_spans");
        assert_eq!(flat_res.violations[0].observed, 1);

        // Structured budget without fail_on_overflow also defaults to true.
        let structured_default =
            parse_budget_json(r#"{"functions": {"control_loop": 100}, "max_dropped": 0}"#).unwrap();
        assert!(structured_default.fail_on_overflow);
        let structured_default_res = evaluate_budget(&report, &structured_default);
        assert!(!structured_default_res.passed);
        assert_eq!(structured_default_res.violations[0].kind, "overflow_spans");

        // Explicit opt-out allows passing while still excluding overflowed durations from WCET.
        let opt_out =
            parse_budget_json(r#"{"functions": {"control_loop": 100}, "fail_on_overflow": false}"#)
                .unwrap();
        assert!(!opt_out.fail_on_overflow);
        let opt_out_res = evaluate_budget(&report, &opt_out);
        assert!(opt_out_res.passed);
        assert!(opt_out_res.violations.is_empty());
        assert_eq!(report.functions[0].min_cycles, 80);
        assert_eq!(report.functions[0].max_cycles, 80);
    }

    #[test]
    fn folded_stacks_and_chrome_trace_handle_wrapped_spans_safely() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        let trace = ParsedTrace {
            header: TraceHeader {
                version: TRACE_VERSION,
                flags: HEADER_FLAG_OVERFLOW_SEEN,
                arch: TraceArch::TriCore,
                cpu_hz: 300_000_000,
                record_count: 3,
                dropped_count: 0,
                record_size: SPAN_RECORD_SIZE as u32,
            },
            spans: vec![
                // Valid outer frame: 500 cycles
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 1000,
                    end_cycles: 1500,
                    instructions: 400,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                // Valid inner frame: 200 cycles
                SpanEvent {
                    func_addr: 0x8000_0200,
                    caller_addr: 0x8000_0100,
                    start_cycles: 1100,
                    end_cycles: 1300,
                    instructions: 180,
                    core_id: 0,
                    depth: 1,
                    flags: 0,
                },
                // Wrapped inner frame: must be skipped in folded stacks and omitted dur in Chrome Trace
                SpanEvent {
                    func_addr: 0x8000_0200,
                    caller_addr: 0x8000_0100,
                    start_cycles: 0x7fff_ff00,
                    end_cycles: 0x0000_0100,
                    instructions: 0,
                    core_id: 0,
                    depth: 1,
                    flags: SPAN_FLAG_OVERFLOW,
                },
            ],
        };

        // Folded stacks must keep outer self=300 and inner self=200 without corruption.
        let folded = format_folded_stacks(&trace, Some(&resolver));
        assert_eq!(folded, "control_loop 300\ncontrol_loop;pid_step 200\n");

        // Chrome Trace must emit valid JSON, with an instant event ("ph": "i") and no "dur" for the wrapped span.
        let chrome = format_chrome_trace(&trace, Some(&resolver), None);
        let parsed = parse_json(&chrome).unwrap();
        let JsonValue::Object(root) = parsed else {
            panic!("expected Chrome Trace root object");
        };
        let Some(JsonValue::Array(events)) = root.get("traceEvents") else {
            panic!("expected traceEvents array");
        };
        assert_eq!(events.len(), 3);

        let mut complete_count = 0usize;
        let mut overflow_instant_count = 0usize;
        for ev in events {
            let JsonValue::Object(map) = ev else {
                panic!("expected event object");
            };
            let ph = map.get("ph").and_then(JsonValue::as_str).unwrap();
            let Some(JsonValue::Object(args)) = map.get("args") else {
                panic!("expected args object");
            };
            let ovf = args.get("overflow").and_then(JsonValue::as_bool).unwrap();
            if ovf {
                overflow_instant_count += 1;
                assert_eq!(ph, "i");
                assert!(map.get("dur").is_none(), "overflow event must omit dur");
                assert_eq!(args.get("cycles"), Some(&JsonValue::Null));
            } else {
                complete_count += 1;
                assert_eq!(ph, "X");
                assert!(map.get("dur").is_some());
                assert!(args.get("cycles").and_then(JsonValue::as_u64).is_some());
            }
        }
        assert_eq!(complete_count, 2);
        assert_eq!(overflow_instant_count, 1);
    }

    #[test]
    fn budget_evaluation_fails_closed_on_missing_symbols_and_supports_allow_missing() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();
        let parsed = parse_trace(&build_sample_trace()).unwrap();
        let mut report = analyze_trace(&parsed, Some(&resolver), SortKey::Max);

        // Strict mode (default): missing symbol causes failure.
        let strict_budget =
            parse_budget_json(r#"{"control_loop": 600, "renamed_fn": 100}"#).unwrap();
        assert!(!strict_budget.allow_missing);
        let res_strict = evaluate_budget(&report, &strict_budget);
        assert!(!res_strict.passed);
        assert_eq!(res_strict.checked_functions, 2);
        assert_eq!(res_strict.matched_functions, 1);
        assert_eq!(res_strict.missing_functions, 1);
        assert_eq!(res_strict.violations.len(), 1);
        assert_eq!(res_strict.violations[0].target, "renamed_fn");
        assert_eq!(res_strict.violations[0].kind, "missing_symbol");
        assert_eq!(res_strict.violations[0].limit, 100);
        assert_eq!(res_strict.violations[0].observed, 0);

        // Verify JSON output includes backward-compatible fields plus matched/missing counts.
        report.budget = Some(res_strict.clone());
        let json_str = format_json(&report);
        let parsed_json = parse_json(&json_str).unwrap();
        let JsonValue::Object(root) = parsed_json else {
            panic!("expected JSON object");
        };
        let Some(JsonValue::Object(bc)) = root.get("budget_check") else {
            panic!("expected budget_check object");
        };
        assert_eq!(bc.get("passed"), Some(&JsonValue::Bool(false)));
        assert_eq!(
            bc.get("checked_functions").and_then(JsonValue::as_u64),
            Some(2)
        );
        assert_eq!(
            bc.get("matched_functions").and_then(JsonValue::as_u64),
            Some(1)
        );
        assert_eq!(
            bc.get("missing_functions").and_then(JsonValue::as_u64),
            Some(1)
        );

        let table_fail = format_table(&report);
        assert!(
            table_fail.contains("1/2 budgeted function(s) matched, 1 missing"),
            "{table_fail}"
        );
        assert!(
            table_fail
                .contains("renamed_fn (missing_symbol): symbol not found in trace (limit 100)"),
            "{table_fail}"
        );

        // Opt-out via structured JSON "allow_missing": true.
        let lenient_budget = parse_budget_json(
            r#"{"functions": {"control_loop": 600, "renamed_fn": 100}, "allow_missing": true}"#,
        )
        .unwrap();
        assert!(lenient_budget.allow_missing);
        let res_lenient = evaluate_budget(&report, &lenient_budget);
        assert!(res_lenient.passed);
        assert_eq!(res_lenient.checked_functions, 2);
        assert_eq!(res_lenient.matched_functions, 1);
        assert_eq!(res_lenient.missing_functions, 1);
        assert!(res_lenient.violations.is_empty());

        report.budget = Some(res_lenient);
        let table_pass = format_table(&report);
        assert!(
            table_pass.contains(
                "Budget check: PASS (1/2 budgeted function(s) matched, 1 missing allowed)"
            ),
            "{table_pass}"
        );

        // Invalid allow_missing type is rejected.
        let err = parse_budget_json(r#"{"functions": {}, "allow_missing": "yes"}"#).unwrap_err();
        assert!(err.contains("allow_missing"), "{err}");
    }

    #[test]
    fn missing_elf_hint_triggers_only_when_elf_omitted_and_non_hex_symbol_missing() {
        let parsed = parse_trace(&build_sample_trace()).unwrap();
        let report_no_elf = analyze_trace(&parsed, None, SortKey::Max);

        // Non-hex symbol missing without --elf -> triggers --elf hint.
        let named_budget = parse_budget_json(r#"{"control_loop": 100}"#).unwrap();
        let mut res_named = evaluate_budget(&report_no_elf, &named_budget);
        assert!(!res_named.passed);
        assert_eq!(res_named.violations[0].kind, "missing_symbol");
        let hint = missing_elf_hint(&res_named, false);
        assert!(hint.as_deref().is_some_and(|h| h.contains("--elf <PATH>")));
        // With --elf provided -> no --elf hint.
        assert!(missing_elf_hint(&res_named, true).is_none());

        res_named.hint = hint;
        let summary = format_budget_summary(&res_named);
        assert!(summary.contains("Hint:"), "{summary}");
        assert!(summary.contains("--elf <PATH>"), "{summary}");

        // Raw hex address budget without --elf -> matches without requiring ELF.
        let hex_ok = parse_budget_json(r#"{"0x80000100": 600, "0x80000200": 400}"#).unwrap();
        let res_hex_ok = evaluate_budget(&report_no_elf, &hex_ok);
        assert!(res_hex_ok.passed);
        assert_eq!(res_hex_ok.matched_functions, 2);
        assert_eq!(res_hex_ok.missing_functions, 0);
        assert!(missing_elf_hint(&res_hex_ok, false).is_none());

        // Missing raw hex address without --elf -> fails closed, no --elf hint.
        let hex_missing = parse_budget_json(r#"{"0x80009999": 100}"#).unwrap();
        let res_hex_missing = evaluate_budget(&report_no_elf, &hex_missing);
        assert!(!res_hex_missing.passed);
        assert_eq!(res_hex_missing.violations[0].kind, "missing_symbol");
        assert!(missing_elf_hint(&res_hex_missing, false).is_none());
    }

    #[test]
    fn demangle_formats_all_outputs_and_preserves_raw_budget_matching() {
        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let text_idx = builder.add_text(0x8000_0000, SHF_EXECINSTR, &[0u8; 0x300]);
        let mangled_outer = "_RNvCs4a1b_12ecu_firmware12control_loop";
        let mangled_inner = "_ZN12ecu_firmware8pid_step17h0123456789abcdefE";
        builder
            .add_func_symbol(mangled_outer, 0x8000_0100, 0x80, text_idx)
            .add_func_symbol(mangled_inner, 0x8000_0200, 0x40, text_idx);
        let elf = builder.build();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();
        let trace = parse_trace(&build_sample_trace()).unwrap();
        let mut report = analyze_trace(&trace, Some(&resolver), SortKey::Max);

        // Raw mangled symbol names still match budgets even when output is demangled.
        let budget = parse_budget_json(&format!(
            r#"{{"{mangled_outer}": 600, "{mangled_inner}": 100}}"#
        ))
        .unwrap();
        let res = evaluate_budget(&report, &budget);
        assert!(!res.passed);
        assert_eq!(res.matched_functions, 2);
        assert_eq!(res.missing_functions, 0);
        assert_eq!(res.violations.len(), 1);
        assert_eq!(res.violations[0].target, mangled_inner);
        report.budget = Some(res);

        let opts = FormatOptions { demangle: true };

        let table = format_table_with_options(&report, &opts);
        assert!(table.contains("ecu_firmware::control_loop"), "{table}");
        assert!(table.contains("ecu_firmware::pid_step"), "{table}");
        assert!(!table.contains(mangled_outer), "{table}");
        assert!(!table.contains(mangled_inner), "{table}");

        let json = format_json_with_options(&report, &opts);
        assert!(
            json.contains("\"name\": \"ecu_firmware::control_loop\""),
            "{json}"
        );
        assert!(
            json.contains("\"name\": \"ecu_firmware::pid_step\""),
            "{json}"
        );
        assert!(
            json.contains("\"target\": \"ecu_firmware::pid_step\""),
            "{json}"
        );

        let chrome = format_chrome_trace_with_options(&trace, Some(&resolver), None, &opts);
        assert!(
            chrome.contains("\"name\": \"ecu_firmware::control_loop\""),
            "{chrome}"
        );
        assert!(
            chrome.contains("\"name\": \"ecu_firmware::pid_step\""),
            "{chrome}"
        );

        let folded = format_folded_stacks_with_options(&trace, Some(&resolver), &opts);
        assert!(
            folded.contains("ecu_firmware::control_loop;ecu_firmware::pid_step "),
            "{folded}"
        );
        assert!(!folded.contains(mangled_outer), "{folded}");

        // Default (demangle = false) preserves raw mangled names.
        let raw_table = format_table(&report);
        assert!(raw_table.contains(mangled_outer), "{raw_table}");
    }
}
