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

    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "tricore" => Ok(Self::TriCore),
            "rh850" => Ok(Self::Rh850),
            "unknown" => Ok(Self::Unknown),
            other => Err(format!(
                "unknown trace architecture '{other}' (expected tricore, rh850, or unknown)"
            )),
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
    SelfMax,
    SelfMean,
    SelfP99,
    SelfTotal,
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
            "self-max" | "self_max" => Ok(Self::SelfMax),
            "self-mean" | "self_mean" | "self-avg" => Ok(Self::SelfMean),
            "self-p99" | "self_p99" => Ok(Self::SelfP99),
            "self-total" | "self_total" => Ok(Self::SelfTotal),
            "calls" => Ok(Self::Calls),
            "name" => Ok(Self::Name),
            other => Err(format!(
                "invalid --sort '{other}' (expected max, mean, p99, total, self-max, self-mean, self-p99, self-total, calls, or name)"
            )),
        }
    }
}

/// Options controlling trace analysis grouping, filtering, and sorting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalyzeOptions {
    pub sort: SortKey,
    pub per_core: bool,
    pub core_filter: Option<u16>,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        Self {
            sort: SortKey::Max,
            per_core: false,
            core_filter: None,
        }
    }
}

/// Snapshot filtering metadata emitted in JSON reports to guard against partial baselines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapshotFilters {
    pub core_id: Option<u16>,
    pub per_core: bool,
    pub is_partial: bool,
}

/// Aggregated execution-time statistics for a single profiled function (or `(core_id, function)`).
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionStats {
    pub name: String,
    pub address: u32,
    pub core_id: Option<u16>,
    pub calls: u64,
    pub total_cycles: u64,
    pub min_cycles: u64,
    pub mean_cycles: f64,
    pub p99_cycles: u64,
    pub max_cycles: u64,
    pub self_total_cycles: u64,
    pub self_min_cycles: u64,
    pub self_mean_cycles: f64,
    pub self_p99_cycles: u64,
    pub self_max_cycles: u64,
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
    pub snapshot_filters: SnapshotFilters,
    pub functions: Vec<FunctionStats>,
    pub budget: Option<BudgetResult>,
}

/// Static and delta WCET budget constraints for a single function.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FunctionBudget {
    pub max_cycles: Option<u64>,
    pub self_max_cycles: Option<u64>,
    pub max_delta_cycles: Option<u64>,
    pub max_delta_percent: Option<f64>,
    pub self_max_delta_cycles: Option<u64>,
    pub self_max_delta_percent: Option<f64>,
}

impl FunctionBudget {
    pub fn has_delta_rules(&self) -> bool {
        self.max_delta_cycles.is_some()
            || self.max_delta_percent.is_some()
            || self.self_max_delta_cycles.is_some()
            || self.self_max_delta_percent.is_some()
    }
}

/// Optional WCET budget configuration parsed from JSON (`--budget <FILE>`) and `--max-delta`.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetConfig {
    pub functions: BTreeMap<String, FunctionBudget>,
    pub max_dropped: Option<u32>,
    pub fail_on_overflow: bool,
    pub allow_missing: bool,
}

impl Default for BudgetConfig {
    fn default() -> Self {
        Self {
            functions: BTreeMap::new(),
            max_dropped: None,
            fail_on_overflow: true,
            allow_missing: false,
        }
    }
}

impl BudgetConfig {
    pub fn has_delta_rules(&self) -> bool {
        self.functions.values().any(FunctionBudget::has_delta_rules)
    }
}

/// A single budget threshold violation.
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetViolation {
    pub target: String,
    pub kind: String,
    pub limit: u64,
    pub observed: u64,
    pub limit_percent: Option<f64>,
    pub observed_percent: Option<f64>,
    pub message: Option<String>,
}

/// Outcome of evaluating a [`BudgetConfig`] against a [`ProfileReport`] or [`ProfileDiff`].
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetResult {
    pub passed: bool,
    pub checked_functions: usize,
    pub matched_functions: usize,
    pub missing_functions: usize,
    pub violations: Vec<BudgetViolation>,
    pub hint: Option<String>,
}

struct ActiveSpanFrame {
    span_idx: usize,
    func_addr: u32,
    end_cycles: u64,
    depth: u16,
    self_cycles: u64,
}

/// Shared per-core stack reconstruction pass that partitions valid (non-overflowed) spans by
/// `core_id`, subtracts child durations from parent `self_cycles` saturating at zero, and invokes
/// `on_pop(core_id, completed_frame, active_ancestors)` whenever a frame finishes.
fn reconstruct_per_core_stacks<F>(spans: &[SpanEvent], mut on_pop: F)
where
    F: FnMut(u16, &ActiveSpanFrame, &[ActiveSpanFrame]),
{
    let mut by_core: BTreeMap<u16, Vec<(usize, SpanEvent)>> = BTreeMap::new();
    for (idx, &span) in spans.iter().enumerate() {
        if span.checked_duration_cycles().is_some() {
            by_core.entry(span.core_id).or_default().push((idx, span));
        }
    }

    for (core_id, core_spans) in &mut by_core {
        core_spans.sort_by_key(|(_, s)| (s.start_cycles, s.depth, std::cmp::Reverse(s.end_cycles)));
        let mut stack: Vec<ActiveSpanFrame> = Vec::new();

        for &(span_idx, span) in core_spans.iter() {
            while let Some(top) = stack.last() {
                if top.end_cycles <= span.start_cycles || top.depth >= span.depth {
                    if let Some(frame) = stack.pop() {
                        on_pop(*core_id, &frame, &stack);
                    }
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

            stack.push(ActiveSpanFrame {
                span_idx,
                func_addr: span.func_addr,
                end_cycles: span.end_cycles,
                depth: span.depth,
                self_cycles: dur,
            });
        }

        while let Some(frame) = stack.pop() {
            on_pop(*core_id, &frame, &stack);
        }
    }
}

/// Filter a [`ParsedTrace`] to spans belonging to a single `core_id`.
pub fn filter_trace_by_core(trace: &ParsedTrace, core_id: u16) -> ParsedTrace {
    let spans: Vec<SpanEvent> = trace
        .spans
        .iter()
        .copied()
        .filter(|s| s.core_id == core_id)
        .collect();
    let mut header = trace.header.clone();
    header.record_count = u32::try_from(spans.len()).unwrap_or(u32::MAX);
    ParsedTrace { header, spans }
}

/// Compute per-function inclusive and exclusive execution-time statistics with default options.
pub fn analyze_trace(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    sort: SortKey,
) -> ProfileReport {
    analyze_trace_with_options(
        trace,
        resolver,
        &AnalyzeOptions {
            sort,
            per_core: false,
            core_filter: None,
        },
    )
}

/// Compute per-function (or per-core, per-function) inclusive and exclusive execution-time
/// statistics, call counts, min/mean/p99/max WCET, and IPC.
pub fn analyze_trace_with_options(
    trace: &ParsedTrace,
    resolver: Option<&SymbolResolver>,
    opts: &AnalyzeOptions,
) -> ProfileReport {
    struct AddrAcc {
        first_seen: usize,
        calls: u64,
        durations: Vec<u64>,
        total_cycles: u64,
        self_durations: Vec<u64>,
        self_total_cycles: u64,
        total_instructions: u64,
        overflow_count: u64,
    }

    struct Acc {
        first_seen: usize,
        address: u32,
        calls: u64,
        durations: Vec<u64>,
        total_cycles: u64,
        self_durations: Vec<u64>,
        self_total_cycles: u64,
        total_instructions: u64,
        overflow_count: u64,
    }

    let filtered_spans: Cow<'_, [SpanEvent]> = match opts.core_filter {
        Some(target_core) => Cow::Owned(
            trace
                .spans
                .iter()
                .copied()
                .filter(|s| s.core_id == target_core)
                .collect(),
        ),
        None => Cow::Borrowed(&trace.spans),
    };

    let mut self_cycles_by_idx: Vec<Option<u64>> = vec![None; filtered_spans.len()];
    reconstruct_per_core_stacks(&filtered_spans, |_, frame, _| {
        self_cycles_by_idx[frame.span_idx] = Some(frame.self_cycles);
    });

    let mut by_addr: HashMap<(Option<u16>, u32), AddrAcc> = HashMap::new();
    let mut overflow_spans = 0u64;

    for (idx, span) in filtered_spans.iter().enumerate() {
        let key_core = if opts.per_core {
            Some(span.core_id)
        } else {
            opts.core_filter
        };
        let entry = by_addr
            .entry((key_core, span.func_addr))
            .or_insert_with(|| AddrAcc {
                first_seen: idx,
                calls: 0,
                durations: Vec::new(),
                total_cycles: 0,
                self_durations: Vec::new(),
                self_total_cycles: 0,
                total_instructions: 0,
                overflow_count: 0,
            });
        entry.calls += 1;
        match span.checked_duration_cycles() {
            Some(dur) => {
                let self_dur = self_cycles_by_idx[idx].unwrap_or(dur);
                entry.durations.push(dur);
                entry.total_cycles = entry.total_cycles.saturating_add(dur);
                entry.self_durations.push(self_dur);
                entry.self_total_cycles = entry.self_total_cycles.saturating_add(self_dur);
                entry.total_instructions =
                    entry.total_instructions.saturating_add(span.instructions);
            }
            None => {
                overflow_spans += 1;
                entry.overflow_count += 1;
            }
        }
    }

    let mut groups: HashMap<(Option<u16>, Cow<'_, str>), Acc> =
        HashMap::with_capacity(by_addr.len());
    for ((core_id, addr), mut addr_acc) in by_addr {
        let name = resolve_cow(resolver, addr);
        match groups.entry((core_id, name)) {
            Entry::Vacant(v) => {
                v.insert(Acc {
                    first_seen: addr_acc.first_seen,
                    address: addr,
                    calls: addr_acc.calls,
                    durations: addr_acc.durations,
                    total_cycles: addr_acc.total_cycles,
                    self_durations: addr_acc.self_durations,
                    self_total_cycles: addr_acc.self_total_cycles,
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
                acc.self_durations.append(&mut addr_acc.self_durations);
                acc.self_total_cycles = acc
                    .self_total_cycles
                    .saturating_add(addr_acc.self_total_cycles);
                acc.total_instructions = acc
                    .total_instructions
                    .saturating_add(addr_acc.total_instructions);
                acc.overflow_count += addr_acc.overflow_count;
            }
        }
    }

    let mut functions: Vec<FunctionStats> = groups
        .into_iter()
        .map(|((core_id, name), mut acc)| {
            acc.durations.sort_unstable();
            acc.self_durations.sort_unstable();
            let valid_calls = acc.durations.len() as u64;
            let min_cycles = *acc.durations.first().unwrap_or(&0);
            let max_cycles = *acc.durations.last().unwrap_or(&0);
            let mean_cycles = if valid_calls > 0 {
                acc.total_cycles as f64 / valid_calls as f64
            } else {
                0.0
            };
            let p99_cycles = compute_percentile(&acc.durations, 99);

            let self_valid_calls = acc.self_durations.len() as u64;
            let self_min_cycles = *acc.self_durations.first().unwrap_or(&0);
            let self_max_cycles = *acc.self_durations.last().unwrap_or(&0);
            let self_mean_cycles = if self_valid_calls > 0 {
                acc.self_total_cycles as f64 / self_valid_calls as f64
            } else {
                0.0
            };
            let self_p99_cycles = compute_percentile(&acc.self_durations, 99);

            let ipc = if acc.total_instructions > 0 && acc.total_cycles > 0 {
                Some(acc.total_instructions as f64 / acc.total_cycles as f64)
            } else {
                None
            };
            FunctionStats {
                name: name.into_owned(),
                address: acc.address,
                core_id,
                calls: acc.calls,
                total_cycles: acc.total_cycles,
                min_cycles,
                mean_cycles,
                p99_cycles,
                max_cycles,
                self_total_cycles: acc.self_total_cycles,
                self_min_cycles,
                self_mean_cycles,
                self_p99_cycles,
                self_max_cycles,
                total_instructions: acc.total_instructions,
                ipc,
                overflow_count: acc.overflow_count,
            }
        })
        .collect();

    sort_function_stats(&mut functions, opts.sort);

    ProfileReport {
        arch: trace.header.arch,
        cpu_hz: trace.header.cpu_hz,
        total_spans: filtered_spans.len() as u64,
        dropped_spans: trace.header.dropped_count,
        overflow_spans,
        snapshot_filters: SnapshotFilters {
            core_id: opts.core_filter,
            per_core: opts.per_core,
            is_partial: opts.core_filter.is_some(),
        },
        functions,
        budget: None,
    }
}

fn sort_function_stats(functions: &mut [FunctionStats], sort: SortKey) {
    functions.sort_by(|a, b| {
        let primary = match sort {
            SortKey::Max => b.max_cycles.cmp(&a.max_cycles),
            SortKey::Mean => b.mean_cycles.total_cmp(&a.mean_cycles),
            SortKey::P99 => b.p99_cycles.cmp(&a.p99_cycles),
            SortKey::Total => b.total_cycles.cmp(&a.total_cycles),
            SortKey::SelfMax => b.self_max_cycles.cmp(&a.self_max_cycles),
            SortKey::SelfMean => b.self_mean_cycles.total_cmp(&a.self_mean_cycles),
            SortKey::SelfP99 => b.self_p99_cycles.cmp(&a.self_p99_cycles),
            SortKey::SelfTotal => b.self_total_cycles.cmp(&a.self_total_cycles),
            SortKey::Calls => b.calls.cmp(&a.calls),
            SortKey::Name => a.name.cmp(&b.name),
        };
        primary
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.core_id.cmp(&b.core_id))
    });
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

fn parse_non_neg_u64_str(raw: &str, context: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix('+').unwrap_or(trimmed).trim();
    trimmed.parse::<u64>().map_err(|_| {
        format!("invalid cycle limit '{raw}' in '{context}': expected non-negative integer")
    })
}

/// Parse a CLI `--max-delta <FN>:<LIMIT>` specification.
///
/// Examples:
/// - `control_loop:100` (inclusive `max_cycles` delta <= +100 cycles)
/// - `control_loop:+100`
/// - `control_loop:5%` (inclusive `max_cycles` relative growth <= +5.0%)
/// - `control_loop:self:50` (exclusive `self_max_cycles` delta <= +50 cycles)
/// - `ecu::control_loop:self:10%` (preserves `::` in Rust/C++ symbol names)
pub fn parse_max_delta_spec(spec: &str) -> Result<(String, FunctionBudget), String> {
    let Some((raw_left, raw_limit)) = spec.rsplit_once(':') else {
        return Err(format!(
            "invalid --max-delta value '{spec}': expected '<FN>:<CYCLES|PCT%>' or '<FN>:self:<CYCLES|PCT%>'"
        ));
    };
    let (fn_name, is_self) = if let Some(stripped) = raw_left.strip_suffix(":self") {
        (stripped.trim(), true)
    } else {
        (raw_left.trim(), false)
    };
    if fn_name.is_empty() {
        return Err(format!(
            "invalid --max-delta value '{spec}': function name cannot be empty"
        ));
    }
    let trimmed = raw_limit.trim();
    let trimmed = trimmed.strip_prefix('+').unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        return Err(format!(
            "invalid --max-delta value '{spec}': delta limit cannot be empty"
        ));
    }
    let mut budget = FunctionBudget::default();
    if let Some(pct_str) = trimmed.strip_suffix('%') {
        let pct: f64 = pct_str.trim().parse().map_err(|_| {
            format!("invalid delta percentage '{raw_limit}' in '{spec}': expected finite number")
        })?;
        if !pct.is_finite() || pct < 0.0 {
            return Err(format!(
                "invalid delta percentage '{raw_limit}' in '{spec}': expected non-negative finite number"
            ));
        }
        if is_self {
            budget.self_max_delta_percent = Some(pct);
        } else {
            budget.max_delta_percent = Some(pct);
        }
    } else {
        let cycles = parse_non_neg_u64_str(trimmed, spec)?;
        if is_self {
            budget.self_max_delta_cycles = Some(cycles);
        } else {
            budget.max_delta_cycles = Some(cycles);
        }
    }
    Ok((fn_name.to_string(), budget))
}

/// Merge a [`FunctionBudget`] override into `config` for `fn_name`.
pub fn merge_function_budget(config: &mut BudgetConfig, fn_name: String, incoming: FunctionBudget) {
    let entry = config.functions.entry(fn_name).or_default();
    if incoming.max_cycles.is_some() {
        entry.max_cycles = incoming.max_cycles;
    }
    if incoming.self_max_cycles.is_some() {
        entry.self_max_cycles = incoming.self_max_cycles;
    }
    if incoming.max_delta_cycles.is_some() {
        entry.max_delta_cycles = incoming.max_delta_cycles;
    }
    if incoming.max_delta_percent.is_some() {
        entry.max_delta_percent = incoming.max_delta_percent;
    }
    if incoming.self_max_delta_cycles.is_some() {
        entry.self_max_delta_cycles = incoming.self_max_delta_cycles;
    }
    if incoming.self_max_delta_percent.is_some() {
        entry.self_max_delta_percent = incoming.self_max_delta_percent;
    }
}

fn parse_json_function_budget(fn_name: &str, val: &JsonValue) -> Result<FunctionBudget, String> {
    match val {
        JsonValue::Number(_) => {
            let Some(limit) = val.as_u64() else {
                return Err(format!(
                    "budget for function '{fn_name}' must be a non-negative integer"
                ));
            };
            Ok(FunctionBudget {
                max_cycles: Some(limit),
                ..FunctionBudget::default()
            })
        }
        JsonValue::Object(map) => {
            let mut max_cycles = None;
            let mut self_max_cycles = None;
            let mut max_delta_cycles = None;
            let mut max_delta_percent = None;
            let mut self_max_delta_cycles = None;
            let mut self_max_delta_percent = None;
            let mut metric_is_self = false;

            for (k, v) in map {
                match k.as_str() {
                    "metric" => {
                        let Some(s) = v.as_str() else {
                            return Err(format!(
                                "budget for function '{fn_name}'.metric must be a string"
                            ));
                        };
                        match s {
                            "inclusive" | "gross" => metric_is_self = false,
                            "self" | "exclusive" | "net" => metric_is_self = true,
                            other => {
                                return Err(format!(
                                    "invalid metric '{other}' for function '{fn_name}' (expected 'inclusive' or 'self')"
                                ));
                            }
                        }
                    }
                    "max_cycles" => match v {
                        JsonValue::Null => max_cycles = None,
                        _ => {
                            let Some(n) = v.as_u64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.max_cycles must be a non-negative integer"
                                ));
                            };
                            max_cycles = Some(n);
                        }
                    },
                    "self_max_cycles" | "max_self_cycles" => match v {
                        JsonValue::Null => self_max_cycles = None,
                        _ => {
                            let Some(n) = v.as_u64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.{k} must be a non-negative integer"
                                ));
                            };
                            self_max_cycles = Some(n);
                        }
                    },
                    "max_delta_cycles" => match v {
                        JsonValue::Null => max_delta_cycles = None,
                        JsonValue::String(s) => {
                            max_delta_cycles = Some(parse_non_neg_u64_str(s, fn_name)?);
                        }
                        _ => {
                            let Some(n) = v.as_u64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.max_delta_cycles must be a non-negative integer"
                                ));
                            };
                            max_delta_cycles = Some(n);
                        }
                    },
                    "max_delta_percent" => match v {
                        JsonValue::Null => max_delta_percent = None,
                        _ => {
                            let Some(pct) = v.as_f64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.max_delta_percent must be a number"
                                ));
                            };
                            if !pct.is_finite() || pct < 0.0 {
                                return Err(format!(
                                    "budget for function '{fn_name}'.max_delta_percent must be a non-negative finite number"
                                ));
                            }
                            max_delta_percent = Some(pct);
                        }
                    },
                    "self_max_delta_cycles" | "max_self_delta_cycles" => match v {
                        JsonValue::Null => self_max_delta_cycles = None,
                        JsonValue::String(s) => {
                            self_max_delta_cycles = Some(parse_non_neg_u64_str(s, fn_name)?);
                        }
                        _ => {
                            let Some(n) = v.as_u64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.{k} must be a non-negative integer"
                                ));
                            };
                            self_max_delta_cycles = Some(n);
                        }
                    },
                    "self_max_delta_percent" | "max_self_delta_percent" => match v {
                        JsonValue::Null => self_max_delta_percent = None,
                        _ => {
                            let Some(pct) = v.as_f64() else {
                                return Err(format!(
                                    "budget for function '{fn_name}'.{k} must be a number"
                                ));
                            };
                            if !pct.is_finite() || pct < 0.0 {
                                return Err(format!(
                                    "budget for function '{fn_name}'.{k} must be a non-negative finite number"
                                ));
                            }
                            self_max_delta_percent = Some(pct);
                        }
                    },
                    other => {
                        return Err(format!(
                            "unknown key '{other}' in budget for function '{fn_name}'"
                        ));
                    }
                }
            }

            if metric_is_self {
                if self_max_cycles.is_none() {
                    self_max_cycles = max_cycles.take();
                }
                if self_max_delta_cycles.is_none() {
                    self_max_delta_cycles = max_delta_cycles.take();
                }
                if self_max_delta_percent.is_none() {
                    self_max_delta_percent = max_delta_percent.take();
                }
            }

            if max_cycles.is_none()
                && self_max_cycles.is_none()
                && max_delta_cycles.is_none()
                && max_delta_percent.is_none()
                && self_max_delta_cycles.is_none()
                && self_max_delta_percent.is_none()
            {
                return Err(format!(
                    "budget object for function '{fn_name}' must specify at least one cycle or delta limit"
                ));
            }

            Ok(FunctionBudget {
                max_cycles,
                self_max_cycles,
                max_delta_cycles,
                max_delta_percent,
                self_max_delta_cycles,
                self_max_delta_percent,
            })
        }
        _ => Err(format!(
            "budget for function '{fn_name}' must be a non-negative integer or rule object"
        )),
    }
}

/// Parse a WCET budget JSON file.
///
/// Accepts either:
/// - Structured object: `{"functions": {"fn_a": 1000, "fn_b": {"max_cycles": 2000, "max_delta_cycles": 100, "max_delta_percent": 5.0}}, "max_dropped": 0, "fail_on_overflow": true, "allow_missing": false}`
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

    let mut cfg = BudgetConfig::default();

    if is_structured {
        for (k, v) in &obj {
            match k.as_str() {
                "functions" | "max_cycles" => {
                    let JsonValue::Object(map) = v else {
                        return Err(format!("budget key '{k}' must be an object"));
                    };
                    for (fn_name, limit_val) in map {
                        let parsed = parse_json_function_budget(fn_name, limit_val)?;
                        merge_function_budget(&mut cfg, fn_name.clone(), parsed);
                    }
                }
                "max_dropped" => match v {
                    JsonValue::Null => cfg.max_dropped = None,
                    _ => {
                        let Some(n) = v.as_u64() else {
                            return Err(
                                "budget 'max_dropped' must be a non-negative integer".into()
                            );
                        };
                        let n_u32 = u32::try_from(n)
                            .map_err(|_| "budget 'max_dropped' exceeds u32::MAX".to_string())?;
                        cfg.max_dropped = Some(n_u32);
                    }
                },
                "fail_on_overflow" => {
                    let JsonValue::Bool(b) = v else {
                        return Err("budget 'fail_on_overflow' must be a boolean".to_string());
                    };
                    cfg.fail_on_overflow = *b;
                }
                "allow_missing" => {
                    let JsonValue::Bool(b) = v else {
                        return Err("budget 'allow_missing' must be a boolean".to_string());
                    };
                    cfg.allow_missing = *b;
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
            let parsed = parse_json_function_budget(fn_name, limit_val)?;
            merge_function_budget(&mut cfg, fn_name.clone(), parsed);
        }
    }

    Ok(cfg)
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

fn evaluate_static_function_limits(
    fn_name: &str,
    limit: &FunctionBudget,
    max_cycles: u64,
    self_max_cycles: u64,
    violations: &mut Vec<BudgetViolation>,
) {
    if let Some(max_lim) = limit.max_cycles
        && max_cycles > max_lim
    {
        violations.push(BudgetViolation {
            target: fn_name.to_string(),
            kind: "max_cycles".to_string(),
            limit: max_lim,
            observed: max_cycles,
            limit_percent: None,
            observed_percent: None,
            message: None,
        });
    }
    if let Some(self_lim) = limit.self_max_cycles
        && self_max_cycles > self_lim
    {
        violations.push(BudgetViolation {
            target: fn_name.to_string(),
            kind: "self_max_cycles".to_string(),
            limit: self_lim,
            observed: self_max_cycles,
            limit_percent: None,
            observed_percent: None,
            message: None,
        });
    }
}

fn evaluate_trace_level_budget(
    report: &ProfileReport,
    budget: &BudgetConfig,
    violations: &mut Vec<BudgetViolation>,
) {
    if let Some(max_dropped) = budget.max_dropped
        && report.dropped_spans > max_dropped
    {
        violations.push(BudgetViolation {
            target: "<trace>".to_string(),
            kind: "max_dropped".to_string(),
            limit: u64::from(max_dropped),
            observed: u64::from(report.dropped_spans),
            limit_percent: None,
            observed_percent: None,
            message: None,
        });
    }

    if budget.fail_on_overflow && report.overflow_spans > 0 {
        violations.push(BudgetViolation {
            target: "<trace>".to_string(),
            kind: "overflow_spans".to_string(),
            limit: 0,
            observed: report.overflow_spans,
            limit_percent: None,
            observed_percent: None,
            message: None,
        });
    }
}

/// Evaluate `budget` against `report` in single-trace mode (without a baseline), failing closed
/// if any function specifies delta rules without `--baseline` or `diff`.
pub fn evaluate_budget(report: &ProfileReport, budget: &BudgetConfig) -> BudgetResult {
    let mut violations = Vec::new();
    let mut matched_functions = 0usize;
    let mut missing_functions = 0usize;

    // Aggregate worst-case max_cycles and self_max_cycles per function name across cores
    // so --per-core reports never mask a regression on another core.
    let mut by_name: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for f in &report.functions {
        let entry = by_name.entry(f.name.as_str()).or_insert((0, 0));
        entry.0 = entry.0.max(f.max_cycles);
        entry.1 = entry.1.max(f.self_max_cycles);
    }

    for (fn_name, limit) in &budget.functions {
        if let Some(&(max_cycles, self_max_cycles)) = by_name.get(fn_name.as_str()) {
            matched_functions += 1;
            evaluate_static_function_limits(
                fn_name,
                limit,
                max_cycles,
                self_max_cycles,
                &mut violations,
            );
        } else {
            missing_functions += 1;
            if !budget.allow_missing {
                let display_limit = limit
                    .max_cycles
                    .or(limit.self_max_cycles)
                    .or(limit.max_delta_cycles)
                    .or(limit.self_max_delta_cycles)
                    .unwrap_or(0);
                violations.push(BudgetViolation {
                    target: fn_name.clone(),
                    kind: "missing_symbol".to_string(),
                    limit: display_limit,
                    observed: 0,
                    limit_percent: None,
                    observed_percent: None,
                    message: None,
                });
            }
        }

        if limit.has_delta_rules() {
            let mut delta_keys = Vec::new();
            if limit.max_delta_cycles.is_some() {
                delta_keys.push("max_delta_cycles");
            }
            if limit.max_delta_percent.is_some() {
                delta_keys.push("max_delta_percent");
            }
            if limit.self_max_delta_cycles.is_some() {
                delta_keys.push("self_max_delta_cycles");
            }
            if limit.self_max_delta_percent.is_some() {
                delta_keys.push("self_max_delta_percent");
            }
            violations.push(BudgetViolation {
                target: fn_name.clone(),
                kind: "missing_baseline".to_string(),
                limit: 0,
                observed: 0,
                limit_percent: None,
                observed_percent: None,
                message: Some(format!(
                    "defines {} without a baseline; supply --baseline <PATH> or use 'diff <old> <new>'",
                    delta_keys.join(", ")
                )),
            });
        }
    }

    evaluate_trace_level_budget(report, budget, &mut violations);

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
            if let Some(msg) = &v.message {
                let _ = writeln!(out, "  - {} ({}): {}", target, v.kind, msg);
            } else if v.kind == "missing_symbol" {
                let _ = writeln!(
                    out,
                    "  - {} ({}): symbol not found in trace (limit {})",
                    target, v.kind, v.limit
                );
            } else if let (Some(lp), Some(op)) = (v.limit_percent, v.observed_percent) {
                let _ = writeln!(
                    out,
                    "  - {} ({}): observed {:+.2}% > limit {:.2}%",
                    target, v.kind, op, lp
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
    let show_core = report.snapshot_filters.per_core
        || report.snapshot_filters.core_id.is_some()
        || report.functions.iter().any(|f| f.core_id.is_some());

    if let Some(cid) = report.snapshot_filters.core_id {
        let _ = writeln!(
            out,
            "RustAuto Execution Profile Summary (arch={}, cpu_hz={}, core={}, spans={}, dropped={}, overflow={})",
            report.arch.as_str(),
            report.cpu_hz,
            cid,
            report.total_spans,
            report.dropped_spans,
            report.overflow_spans
        );
    } else {
        let _ = writeln!(
            out,
            "RustAuto Execution Profile Summary (arch={}, cpu_hz={}, spans={}, dropped={}, overflow={})",
            report.arch.as_str(),
            report.cpu_hz,
            report.total_spans,
            report.dropped_spans,
            report.overflow_spans
        );
    }

    if show_core {
        let _ = writeln!(
            out,
            "{:<5} {:<26} {:>6} {:>9} {:>9} {:>9} {:>10} {:>11} {:>10} {:>10} {:>11} {:>6}",
            "Core",
            "Function",
            "Calls",
            "Min(cyc)",
            "Mean(cyc)",
            "P99(cyc)",
            "Max(WCET)",
            "Total(cyc)",
            "SelfMax",
            "SelfMean",
            "SelfTotal",
            "IPC"
        );
        let _ = writeln!(out, "{}", "-".repeat(134));
    } else {
        let _ = writeln!(
            out,
            "{:<28} {:>6} {:>9} {:>9} {:>9} {:>10} {:>11} {:>10} {:>10} {:>11} {:>6}",
            "Function",
            "Calls",
            "Min(cyc)",
            "Mean(cyc)",
            "P99(cyc)",
            "Max(WCET)",
            "Total(cyc)",
            "SelfMax",
            "SelfMean",
            "SelfTotal",
            "IPC"
        );
        let _ = writeln!(out, "{}", "-".repeat(130));
    }

    for f in &report.functions {
        let ipc_str = match f.ipc {
            Some(v) => format!("{v:.2}"),
            None => "-".to_string(),
        };
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        if show_core {
            let core_str = match f.core_id {
                Some(cid) => cid.to_string(),
                None => "-".to_string(),
            };
            let _ = writeln!(
                out,
                "{:<5} {:<26} {:>6} {:>9} {:>9.1} {:>9} {:>10} {:>11} {:>10} {:>10.1} {:>11} {:>6}",
                core_str,
                display_name,
                f.calls,
                f.min_cycles,
                f.mean_cycles,
                f.p99_cycles,
                f.max_cycles,
                f.total_cycles,
                f.self_max_cycles,
                f.self_mean_cycles,
                f.self_total_cycles,
                ipc_str
            );
        } else {
            let _ = writeln!(
                out,
                "{:<28} {:>6} {:>9} {:>9.1} {:>9} {:>10} {:>11} {:>10} {:>10.1} {:>11} {:>6}",
                display_name,
                f.calls,
                f.min_cycles,
                f.mean_cycles,
                f.p99_cycles,
                f.max_cycles,
                f.total_cycles,
                f.self_max_cycles,
                f.self_mean_cycles,
                f.self_total_cycles,
                ipc_str
            );
        }
    }

    if let Some(budget) = &report.budget {
        let _ = writeln!(out);
        out.push_str(&format_budget_summary_with_options(budget, opts));
    }

    out
}

fn write_budget_check_json(out: &mut String, budget: &BudgetResult, opts: &FormatOptions) {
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
        let limit_str = match v.limit_percent {
            Some(lp) => format!("{lp:.2}"),
            None => v.limit.to_string(),
        };
        let observed_str = match v.observed_percent {
            Some(op) if op.is_finite() => format!("{op:.2}"),
            Some(_) => "null".to_string(),
            None => v.observed.to_string(),
        };
        if let Some(msg) = &v.message {
            let _ = writeln!(
                out,
                "      {{\"target\": {}, \"kind\": {}, \"limit\": {}, \"observed\": {}, \"message\": {}}}{}",
                escape_json_string(&target),
                escape_json_string(&v.kind),
                limit_str,
                observed_str,
                escape_json_string(msg),
                comma
            );
        } else {
            let _ = writeln!(
                out,
                "      {{\"target\": {}, \"kind\": {}, \"limit\": {}, \"observed\": {}}}{}",
                escape_json_string(&target),
                escape_json_string(&v.kind),
                limit_str,
                observed_str,
                comma
            );
        }
    }
    out.push_str("    ]\n");
    out.push_str("  }\n");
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
    if let Some(cid) = report.snapshot_filters.core_id {
        let _ = writeln!(
            out,
            "  \"snapshot_filters\": {{\"core_id\": {}, \"per_core\": {}, \"is_partial\": {}}},",
            cid, report.snapshot_filters.per_core, report.snapshot_filters.is_partial
        );
    } else {
        let _ = writeln!(
            out,
            "  \"snapshot_filters\": {{\"per_core\": {}, \"is_partial\": {}}},",
            report.snapshot_filters.per_core, report.snapshot_filters.is_partial
        );
    }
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
        let core_prefix = match f.core_id {
            Some(cid) => format!("\"core_id\": {cid}, "),
            None => String::new(),
        };
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        let _ = writeln!(
            out,
            "    {{\"name\": {}, {}\"address\": \"0x{:08x}\", \"calls\": {}, \"min_cycles\": {}, \"mean_cycles\": {:.2}, \"p99_cycles\": {}, \"max_cycles\": {}, \"total_cycles\": {}, \"self_min_cycles\": {}, \"self_mean_cycles\": {:.2}, \"self_p99_cycles\": {}, \"self_max_cycles\": {}, \"self_total_cycles\": {}, \"total_instructions\": {}, \"ipc\": {}, \"overflow_count\": {}}}{}",
            escape_json_string(&display_name),
            core_prefix,
            f.address,
            f.calls,
            f.min_cycles,
            f.mean_cycles,
            f.p99_cycles,
            f.max_cycles,
            f.total_cycles,
            f.self_min_cycles,
            f.self_mean_cycles,
            f.self_p99_cycles,
            f.self_max_cycles,
            f.self_total_cycles,
            f.total_instructions,
            ipc_json,
            f.overflow_count,
            comma
        );
    }
    if let Some(budget) = &report.budget {
        out.push_str("  ],\n");
        write_budget_check_json(&mut out, budget, opts);
    } else {
        out.push_str("  ]\n");
    }
    out.push_str("}\n");
    out
}

/// Parse an unfiltered `rustauto-prof --json` snapshot into a [`ProfileReport`] for baseline diffing.
///
/// Rejects snapshots marked as partial or filtered (e.g. `snapshot_filters.is_partial == true`
/// or `snapshot_filters.core_id` set).
pub fn parse_profile_report_json(input: &str) -> Result<ProfileReport, String> {
    let root = parse_json(input)?;
    let Some(obj) = root.as_object() else {
        return Err(format!(
            "baseline JSON root must be an object, got {}",
            root.type_name()
        ));
    };

    if obj.get("is_partial").and_then(JsonValue::as_bool) == Some(true)
        || obj.get("filtered").and_then(JsonValue::as_bool) == Some(true)
    {
        return Err(
            "baseline JSON is a partial/filtered snapshot and cannot be used as a diff baseline; regenerate an unfiltered snapshot without --core"
                .to_string(),
        );
    }

    let mut snapshot_filters = SnapshotFilters::default();
    if let Some(sf_val) = obj.get("snapshot_filters") {
        let Some(sf_obj) = sf_val.as_object() else {
            return Err(format!(
                "baseline JSON 'snapshot_filters' must be an object, got {}",
                sf_val.type_name()
            ));
        };
        if let Some(is_partial_val) = sf_obj.get("is_partial") {
            let Some(is_partial) = is_partial_val.as_bool() else {
                return Err(format!(
                    "baseline JSON 'snapshot_filters.is_partial' must be a boolean, got {}",
                    is_partial_val.type_name()
                ));
            };
            if is_partial {
                return Err(
                    "baseline JSON is a partial/filtered snapshot (snapshot_filters.is_partial=true) and cannot be used as a diff baseline; regenerate an unfiltered snapshot without --core"
                        .to_string(),
                );
            }
            snapshot_filters.is_partial = is_partial;
        }
        if let Some(core_val) = sf_obj.get("core_id")
            && !matches!(core_val, JsonValue::Null)
        {
            return Err(
                "baseline JSON is filtered to a single core (snapshot_filters.core_id is set) and cannot be used as a diff baseline; regenerate an unfiltered snapshot without --core"
                    .to_string(),
            );
        }
        if let Some(per_core_val) = sf_obj.get("per_core") {
            let Some(per_core) = per_core_val.as_bool() else {
                return Err(format!(
                    "baseline JSON 'snapshot_filters.per_core' must be a boolean, got {}",
                    per_core_val.type_name()
                ));
            };
            snapshot_filters.per_core = per_core;
        }
    }

    let arch_str = obj
        .get("arch")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "baseline JSON missing string field 'arch'".to_string())?;
    let arch = TraceArch::parse(arch_str)?;

    let cpu_hz_u64 = obj
        .get("cpu_hz")
        .and_then(JsonValue::as_u64)
        .ok_or_else(|| "baseline JSON missing integer field 'cpu_hz'".to_string())?;
    let cpu_hz = u32::try_from(cpu_hz_u64)
        .map_err(|_| format!("baseline JSON 'cpu_hz' {cpu_hz_u64} exceeds u32::MAX"))?;

    let total_spans = obj
        .get("total_spans")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0);
    let dropped_spans = obj
        .get("dropped_spans")
        .and_then(JsonValue::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let overflow_spans = obj
        .get("overflow_spans")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0);

    let funcs_arr = obj
        .get("functions")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "baseline JSON missing array field 'functions'".to_string())?;

    let mut functions = Vec::with_capacity(funcs_arr.len());
    for (idx, item) in funcs_arr.iter().enumerate() {
        let Some(fobj) = item.as_object() else {
            return Err(format!(
                "baseline JSON functions[{idx}] must be an object, got {}",
                item.type_name()
            ));
        };
        let name = fobj
            .get("name")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| format!("baseline JSON functions[{idx}] missing string field 'name'"))?
            .to_string();

        let address = match fobj.get("address") {
            Some(JsonValue::String(s)) => {
                let hex = s
                    .strip_prefix("0x")
                    .or_else(|| s.strip_prefix("0X"))
                    .unwrap_or(s);
                u32::from_str_radix(hex, 16).map_err(|_| {
                    format!("baseline JSON functions[{idx}] has invalid address '{s}'")
                })?
            }
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("baseline JSON functions[{idx}] has invalid 'address'"))?,
            None => 0,
        };

        let core_id = match fobj.get("core_id") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let raw = v.as_u64().ok_or_else(|| {
                    format!("baseline JSON functions[{idx}].core_id must be a non-negative integer")
                })?;
                let cid = u16::try_from(raw).map_err(|_| {
                    format!("baseline JSON functions[{idx}].core_id {raw} exceeds u16::MAX")
                })?;
                Some(cid)
            }
        };

        let req_u64 = |field: &str| -> Result<u64, String> {
            fobj.get(field).and_then(JsonValue::as_u64).ok_or_else(|| {
                format!("baseline JSON functions[{idx}] missing non-negative integer '{field}'")
            })
        };

        let calls = req_u64("calls")?;
        let min_cycles = req_u64("min_cycles")?;
        let mean_cycles = fobj
            .get("mean_cycles")
            .and_then(JsonValue::as_f64)
            .ok_or_else(|| {
                format!("baseline JSON functions[{idx}] missing number 'mean_cycles'")
            })?;
        let p99_cycles = req_u64("p99_cycles")?;
        let max_cycles = req_u64("max_cycles")?;
        let total_cycles = req_u64("total_cycles")?;

        let self_min_cycles = fobj
            .get("self_min_cycles")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let self_mean_cycles = fobj
            .get("self_mean_cycles")
            .and_then(JsonValue::as_f64)
            .unwrap_or(0.0);
        let self_p99_cycles = fobj
            .get("self_p99_cycles")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let self_max_cycles = fobj
            .get("self_max_cycles")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let self_total_cycles = fobj
            .get("self_total_cycles")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);

        let total_instructions = fobj
            .get("total_instructions")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);
        let ipc = match fobj.get("ipc") {
            None | Some(JsonValue::Null) => None,
            Some(v) => v.as_f64(),
        };
        let overflow_count = fobj
            .get("overflow_count")
            .and_then(JsonValue::as_u64)
            .unwrap_or(0);

        functions.push(FunctionStats {
            name,
            address,
            core_id,
            calls,
            total_cycles,
            min_cycles,
            mean_cycles,
            p99_cycles,
            max_cycles,
            self_total_cycles,
            self_min_cycles,
            self_mean_cycles,
            self_p99_cycles,
            self_max_cycles,
            total_instructions,
            ipc,
            overflow_count,
        });
    }

    Ok(ProfileReport {
        arch,
        cpu_hz,
        total_spans,
        dropped_spans,
        overflow_spans,
        snapshot_filters,
        functions,
        budget: None,
    })
}

/// Match status for a function entry in a [`ProfileDiff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Matched,
    Added,
    Removed,
}

impl DiffStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Added => "added",
            Self::Removed => "removed",
        }
    }
}

/// Per-function (or `(core_id, function)`) cycle comparison between baseline and current traces.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionDiff {
    pub name: String,
    pub core_id: Option<u16>,
    pub status: DiffStatus,
    pub baseline_calls: u64,
    pub current_calls: u64,
    pub baseline_max_cycles: u64,
    pub current_max_cycles: u64,
    pub delta_max_cycles: i64,
    pub growth_max_percent: Option<f64>,
    pub baseline_total_cycles: u64,
    pub current_total_cycles: u64,
    pub delta_total_cycles: i64,
    pub growth_total_percent: Option<f64>,
    pub baseline_self_max_cycles: u64,
    pub current_self_max_cycles: u64,
    pub delta_self_max_cycles: i64,
    pub growth_self_max_percent: Option<f64>,
    pub baseline_self_total_cycles: u64,
    pub current_self_total_cycles: u64,
    pub delta_self_total_cycles: i64,
    pub growth_self_total_percent: Option<f64>,
}

/// Complete trace diff report comparing a baseline against a current profile report.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileDiff {
    pub arch: TraceArch,
    pub baseline_cpu_hz: u32,
    pub current_cpu_hz: u32,
    pub cpu_hz_changed: bool,
    pub per_core: bool,
    pub core_filter: Option<u16>,
    pub warnings: Vec<String>,
    pub functions: Vec<FunctionDiff>,
    pub budget: Option<BudgetResult>,
}

fn signed_delta(current: u64, baseline: u64) -> i64 {
    let diff = (current as i128) - (baseline as i128);
    diff.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn relative_growth_percent(current: u64, baseline: u64) -> Option<f64> {
    if baseline == 0 {
        if current == 0 { Some(0.0) } else { None }
    } else {
        let delta = (current as i128) - (baseline as i128);
        Some((delta as f64) * 100.0 / (baseline as f64))
    }
}

fn aggregate_functions_by_name(functions: &[FunctionStats]) -> Vec<FunctionStats> {
    let mut by_name: BTreeMap<&str, FunctionStats> = BTreeMap::new();
    for f in functions {
        by_name
            .entry(f.name.as_str())
            .and_modify(|acc| {
                acc.calls = acc.calls.saturating_add(f.calls);
                acc.total_cycles = acc.total_cycles.saturating_add(f.total_cycles);
                acc.min_cycles = acc.min_cycles.min(f.min_cycles);
                acc.p99_cycles = acc.p99_cycles.max(f.p99_cycles);
                acc.max_cycles = acc.max_cycles.max(f.max_cycles);
                acc.self_total_cycles = acc.self_total_cycles.saturating_add(f.self_total_cycles);
                acc.self_min_cycles = acc.self_min_cycles.min(f.self_min_cycles);
                acc.self_p99_cycles = acc.self_p99_cycles.max(f.self_p99_cycles);
                acc.self_max_cycles = acc.self_max_cycles.max(f.self_max_cycles);
                acc.total_instructions =
                    acc.total_instructions.saturating_add(f.total_instructions);
                acc.overflow_count = acc.overflow_count.saturating_add(f.overflow_count);
                let valid = acc.calls.saturating_sub(acc.overflow_count);
                acc.mean_cycles = if valid > 0 {
                    acc.total_cycles as f64 / valid as f64
                } else {
                    0.0
                };
                acc.self_mean_cycles = if valid > 0 {
                    acc.self_total_cycles as f64 / valid as f64
                } else {
                    0.0
                };
                acc.ipc = if acc.total_instructions > 0 && acc.total_cycles > 0 {
                    Some(acc.total_instructions as f64 / acc.total_cycles as f64)
                } else {
                    None
                };
            })
            .or_insert_with(|| {
                let mut cloned = f.clone();
                cloned.core_id = None;
                cloned
            });
    }
    by_name.into_values().collect()
}

/// Compute a deterministic diff between `baseline` and `current` [`ProfileReport`]s.
///
/// Rejects architecture mismatches and incompatible per-core vs merged JSON baselines.
/// Flags `cpu_hz` changes clearly in [`ProfileDiff::cpu_hz_changed`] and [`ProfileDiff::warnings`].
pub fn compute_diff(
    baseline: &ProfileReport,
    current: &ProfileReport,
    sort: SortKey,
) -> Result<ProfileDiff, String> {
    if baseline.arch != current.arch {
        return Err(format!(
            "architecture mismatch between baseline ({}) and current ({})",
            baseline.arch.as_str(),
            current.arch.as_str()
        ));
    }

    let target_per_core = current.snapshot_filters.per_core;
    let target_core = current.snapshot_filters.core_id;

    let baseline_funcs: Vec<FunctionStats> = if let Some(cid) = target_core {
        if baseline.snapshot_filters.core_id == Some(cid) {
            baseline.functions.clone()
        } else if baseline.snapshot_filters.per_core
            || baseline.functions.iter().all(|f| f.core_id.is_some())
        {
            baseline
                .functions
                .iter()
                .filter(|f| f.core_id == Some(cid))
                .cloned()
                .collect()
        } else {
            return Err(format!(
                "baseline snapshot was generated without --per-core and cannot be filtered to --core {cid}; regenerate baseline with --per-core or pass a RAPR v1 trace"
            ));
        }
    } else if target_per_core {
        if !baseline.snapshot_filters.per_core
            && baseline.functions.iter().any(|f| f.core_id.is_none())
        {
            return Err(
                "baseline snapshot was generated without --per-core and cannot be compared in --per-core mode; regenerate baseline with --per-core or pass a RAPR v1 trace"
                    .to_string(),
            );
        }
        baseline.functions.clone()
    } else if baseline.snapshot_filters.per_core
        || baseline.functions.iter().any(|f| f.core_id.is_some())
    {
        aggregate_functions_by_name(&baseline.functions)
    } else {
        baseline.functions.clone()
    };

    let key_for = |f: &FunctionStats| -> (Option<u16>, String) {
        let cid = if target_per_core {
            f.core_id
        } else {
            target_core
        };
        (cid, f.name.clone())
    };

    let mut base_map: BTreeMap<(Option<u16>, String), &FunctionStats> = BTreeMap::new();
    for f in &baseline_funcs {
        base_map.insert(key_for(f), f);
    }

    let mut curr_map: BTreeMap<(Option<u16>, String), &FunctionStats> = BTreeMap::new();
    for f in &current.functions {
        curr_map.insert(key_for(f), f);
    }

    let mut all_keys: Vec<(Option<u16>, String)> =
        base_map.keys().chain(curr_map.keys()).cloned().collect();
    all_keys.sort();
    all_keys.dedup();

    let mut functions = Vec::with_capacity(all_keys.len());
    for key in all_keys {
        let base = base_map.get(&key).copied();
        let curr = curr_map.get(&key).copied();
        let status = match (base, curr) {
            (Some(_), Some(_)) => DiffStatus::Matched,
            (None, Some(_)) => DiffStatus::Added,
            (Some(_), None) => DiffStatus::Removed,
            (None, None) => continue,
        };

        let b_calls = base.map_or(0, |f| f.calls);
        let c_calls = curr.map_or(0, |f| f.calls);
        let b_max = base.map_or(0, |f| f.max_cycles);
        let c_max = curr.map_or(0, |f| f.max_cycles);
        let b_tot = base.map_or(0, |f| f.total_cycles);
        let c_tot = curr.map_or(0, |f| f.total_cycles);
        let b_smax = base.map_or(0, |f| f.self_max_cycles);
        let c_smax = curr.map_or(0, |f| f.self_max_cycles);
        let b_stot = base.map_or(0, |f| f.self_total_cycles);
        let c_stot = curr.map_or(0, |f| f.self_total_cycles);

        functions.push(FunctionDiff {
            name: key.1,
            core_id: key.0,
            status,
            baseline_calls: b_calls,
            current_calls: c_calls,
            baseline_max_cycles: b_max,
            current_max_cycles: c_max,
            delta_max_cycles: signed_delta(c_max, b_max),
            growth_max_percent: relative_growth_percent(c_max, b_max),
            baseline_total_cycles: b_tot,
            current_total_cycles: c_tot,
            delta_total_cycles: signed_delta(c_tot, b_tot),
            growth_total_percent: relative_growth_percent(c_tot, b_tot),
            baseline_self_max_cycles: b_smax,
            current_self_max_cycles: c_smax,
            delta_self_max_cycles: signed_delta(c_smax, b_smax),
            growth_self_max_percent: relative_growth_percent(c_smax, b_smax),
            baseline_self_total_cycles: b_stot,
            current_self_total_cycles: c_stot,
            delta_self_total_cycles: signed_delta(c_stot, b_stot),
            growth_self_total_percent: relative_growth_percent(c_stot, b_stot),
        });
    }

    functions.sort_by(|a, b| {
        let primary = match sort {
            SortKey::Max | SortKey::Mean | SortKey::P99 => b
                .delta_max_cycles
                .cmp(&a.delta_max_cycles)
                .then_with(|| b.current_max_cycles.cmp(&a.current_max_cycles)),
            SortKey::Total => b
                .delta_total_cycles
                .cmp(&a.delta_total_cycles)
                .then_with(|| b.current_total_cycles.cmp(&a.current_total_cycles)),
            SortKey::SelfMax | SortKey::SelfMean | SortKey::SelfP99 => b
                .delta_self_max_cycles
                .cmp(&a.delta_self_max_cycles)
                .then_with(|| b.current_self_max_cycles.cmp(&a.current_self_max_cycles)),
            SortKey::SelfTotal => b
                .delta_self_total_cycles
                .cmp(&a.delta_self_total_cycles)
                .then_with(|| {
                    b.current_self_total_cycles
                        .cmp(&a.current_self_total_cycles)
                }),
            SortKey::Calls => b.current_calls.cmp(&a.current_calls),
            SortKey::Name => a.name.cmp(&b.name),
        };
        primary
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.core_id.cmp(&b.core_id))
    });

    let cpu_hz_changed = baseline.cpu_hz != current.cpu_hz;
    let mut warnings = Vec::new();
    if cpu_hz_changed {
        warnings.push(format!(
            "cpu_hz changed from {} Hz (baseline) to {} Hz (current); wall-clock times differ for the same cycle count",
            baseline.cpu_hz, current.cpu_hz
        ));
    }

    Ok(ProfileDiff {
        arch: current.arch,
        baseline_cpu_hz: baseline.cpu_hz,
        current_cpu_hz: current.cpu_hz,
        cpu_hz_changed,
        per_core: target_per_core,
        core_filter: target_core,
        warnings,
        functions,
        budget: None,
    })
}

struct DeltaMetricCheck<'a> {
    fn_name: &'a str,
    delta_kind: &'a str,
    pct_kind: &'a str,
    baseline_val: u64,
    current_val: u64,
    delta_cycles: i64,
    growth_pct: Option<f64>,
    max_delta_cycles: Option<u64>,
    max_delta_percent: Option<f64>,
}

fn check_delta_metric(check: &DeltaMetricCheck<'_>, violations: &mut Vec<BudgetViolation>) {
    if let Some(lim) = check.max_delta_cycles
        && check.delta_cycles > 0
        && (check.delta_cycles as u64) > lim
    {
        violations.push(BudgetViolation {
            target: check.fn_name.to_string(),
            kind: check.delta_kind.to_string(),
            limit: lim,
            observed: check.delta_cycles as u64,
            limit_percent: None,
            observed_percent: None,
            message: Some(format!(
                "grew by +{} cycles ({} -> {}) > limit +{lim}",
                check.delta_cycles, check.baseline_val, check.current_val
            )),
        });
    }
    if let Some(pct_lim) = check.max_delta_percent {
        match check.growth_pct {
            Some(pct) if pct > pct_lim + 1e-9 => {
                violations.push(BudgetViolation {
                    target: check.fn_name.to_string(),
                    kind: check.pct_kind.to_string(),
                    limit: pct_lim.round() as u64,
                    observed: pct.max(0.0).round() as u64,
                    limit_percent: Some(pct_lim),
                    observed_percent: Some(pct),
                    message: Some(format!(
                        "grew by {pct:+.2}% ({} -> {}) > limit +{pct_lim:.2}%",
                        check.baseline_val, check.current_val
                    )),
                });
            }
            None if check.current_val > 0 => {
                violations.push(BudgetViolation {
                    target: check.fn_name.to_string(),
                    kind: check.pct_kind.to_string(),
                    limit: pct_lim.round() as u64,
                    observed: check.current_val,
                    limit_percent: Some(pct_lim),
                    observed_percent: Some(f64::INFINITY),
                    message: Some(format!(
                        "grew from 0 to {} cycles (infinite %) > limit +{pct_lim:.2}%",
                        check.current_val
                    )),
                });
            }
            _ => {}
        }
    }
}

/// Evaluate both static and delta budget rules against a [`ProfileReport`] and [`ProfileDiff`].
pub fn evaluate_diff_budget(
    current: &ProfileReport,
    diff: &ProfileDiff,
    budget: &BudgetConfig,
) -> BudgetResult {
    let mut violations = Vec::new();
    let mut matched_functions = 0usize;
    let mut missing_functions = 0usize;

    // Group diff rows by function name (handles both merged and --per-core diffs without losing
    // any core's regression).
    let mut by_name: BTreeMap<&str, Vec<&FunctionDiff>> = BTreeMap::new();
    for fd in &diff.functions {
        if fd.status != DiffStatus::Removed {
            by_name.entry(fd.name.as_str()).or_default().push(fd);
        }
    }

    for (fn_name, limit) in &budget.functions {
        if let Some(entries) = by_name.get(fn_name.as_str()) {
            matched_functions += 1;
            let max_cycles = entries
                .iter()
                .map(|e| e.current_max_cycles)
                .max()
                .unwrap_or(0);
            let self_max_cycles = entries
                .iter()
                .map(|e| e.current_self_max_cycles)
                .max()
                .unwrap_or(0);
            evaluate_static_function_limits(
                fn_name,
                limit,
                max_cycles,
                self_max_cycles,
                &mut violations,
            );

            // Evaluate delta limits on each core entry (or single merged entry) so a regression
            // on any core is caught.
            for entry in entries {
                let target_label = match entry.core_id {
                    Some(cid) if diff.per_core => format!("{fn_name}@core{cid}"),
                    _ => fn_name.clone(),
                };
                check_delta_metric(
                    &DeltaMetricCheck {
                        fn_name: &target_label,
                        delta_kind: "max_delta_cycles",
                        pct_kind: "max_delta_percent",
                        baseline_val: entry.baseline_max_cycles,
                        current_val: entry.current_max_cycles,
                        delta_cycles: entry.delta_max_cycles,
                        growth_pct: entry.growth_max_percent,
                        max_delta_cycles: limit.max_delta_cycles,
                        max_delta_percent: limit.max_delta_percent,
                    },
                    &mut violations,
                );
                check_delta_metric(
                    &DeltaMetricCheck {
                        fn_name: &target_label,
                        delta_kind: "self_max_delta_cycles",
                        pct_kind: "self_max_delta_percent",
                        baseline_val: entry.baseline_self_max_cycles,
                        current_val: entry.current_self_max_cycles,
                        delta_cycles: entry.delta_self_max_cycles,
                        growth_pct: entry.growth_self_max_percent,
                        max_delta_cycles: limit.self_max_delta_cycles,
                        max_delta_percent: limit.self_max_delta_percent,
                    },
                    &mut violations,
                );
            }
        } else {
            missing_functions += 1;
            if !budget.allow_missing {
                let display_limit = limit
                    .max_cycles
                    .or(limit.self_max_cycles)
                    .or(limit.max_delta_cycles)
                    .or(limit.self_max_delta_cycles)
                    .unwrap_or(0);
                violations.push(BudgetViolation {
                    target: fn_name.clone(),
                    kind: "missing_symbol".to_string(),
                    limit: display_limit,
                    observed: 0,
                    limit_percent: None,
                    observed_percent: None,
                    message: None,
                });
            }
        }
    }

    evaluate_trace_level_budget(current, budget, &mut violations);

    BudgetResult {
        passed: violations.is_empty(),
        checked_functions: budget.functions.len(),
        matched_functions,
        missing_functions,
        violations,
        hint: None,
    }
}

fn fmt_signed_delta(delta: i64) -> String {
    if delta > 0 {
        format!("+{delta}")
    } else {
        delta.to_string()
    }
}

fn fmt_growth_pct(pct: Option<f64>) -> String {
    match pct {
        Some(v) if v > 0.0 => format!("+{v:.1}%"),
        Some(v) => format!("{v:.1}%"),
        None => "n/a".to_string(),
    }
}

/// Format a deterministic human-readable trace diff table.
pub fn format_diff_table(diff: &ProfileDiff) -> String {
    format_diff_table_with_options(diff, &FormatOptions::default())
}

/// Format a deterministic human-readable trace diff table with formatting options.
pub fn format_diff_table_with_options(diff: &ProfileDiff, opts: &FormatOptions) -> String {
    let mut out = String::new();
    let show_core = diff.per_core
        || diff.core_filter.is_some()
        || diff.functions.iter().any(|f| f.core_id.is_some());

    let hz_part = if diff.cpu_hz_changed {
        format!(
            "cpu_hz={} -> {} [CHANGED]",
            diff.baseline_cpu_hz, diff.current_cpu_hz
        )
    } else {
        format!("cpu_hz={}", diff.current_cpu_hz)
    };
    if let Some(cid) = diff.core_filter {
        let _ = writeln!(
            out,
            "RustAuto Execution Profile Diff (arch={}, {}, core={}, functions={})",
            diff.arch.as_str(),
            hz_part,
            cid,
            diff.functions.len()
        );
    } else {
        let _ = writeln!(
            out,
            "RustAuto Execution Profile Diff (arch={}, {}, functions={})",
            diff.arch.as_str(),
            hz_part,
            diff.functions.len()
        );
    }
    for w in &diff.warnings {
        let _ = writeln!(out, "Warning: {w}");
    }

    if show_core {
        let _ = writeln!(
            out,
            "{:<5} {:<24} {:<8} {:>9} {:>9} {:>9} {:>8} {:>9} {:>9} {:>9} {:>8}",
            "Core",
            "Function",
            "Status",
            "BaseMax",
            "CurrMax",
            "DeltaMax",
            "Growth%",
            "BaseSelf",
            "CurrSelf",
            "DeltaSelf",
            "SelfGr%"
        );
        let _ = writeln!(out, "{}", "-".repeat(126));
    } else {
        let _ = writeln!(
            out,
            "{:<26} {:<8} {:>9} {:>9} {:>9} {:>8} {:>9} {:>9} {:>9} {:>8}",
            "Function",
            "Status",
            "BaseMax",
            "CurrMax",
            "DeltaMax",
            "Growth%",
            "BaseSelf",
            "CurrSelf",
            "DeltaSelf",
            "SelfGr%"
        );
        let _ = writeln!(out, "{}", "-".repeat(122));
    }

    for f in &diff.functions {
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        let dmax = fmt_signed_delta(f.delta_max_cycles);
        let gmax = fmt_growth_pct(f.growth_max_percent);
        let dsmax = fmt_signed_delta(f.delta_self_max_cycles);
        let gsmax = fmt_growth_pct(f.growth_self_max_percent);
        if show_core {
            let core_str = match f.core_id {
                Some(cid) => cid.to_string(),
                None => "-".to_string(),
            };
            let _ = writeln!(
                out,
                "{:<5} {:<24} {:<8} {:>9} {:>9} {:>9} {:>8} {:>9} {:>9} {:>9} {:>8}",
                core_str,
                display_name,
                f.status.as_str(),
                f.baseline_max_cycles,
                f.current_max_cycles,
                dmax,
                gmax,
                f.baseline_self_max_cycles,
                f.current_self_max_cycles,
                dsmax,
                gsmax
            );
        } else {
            let _ = writeln!(
                out,
                "{:<26} {:<8} {:>9} {:>9} {:>9} {:>8} {:>9} {:>9} {:>9} {:>8}",
                display_name,
                f.status.as_str(),
                f.baseline_max_cycles,
                f.current_max_cycles,
                dmax,
                gmax,
                f.baseline_self_max_cycles,
                f.current_self_max_cycles,
                dsmax,
                gsmax
            );
        }
    }

    if let Some(budget) = &diff.budget {
        let _ = writeln!(out);
        out.push_str(&format_budget_summary_with_options(budget, opts));
    }

    out
}

/// Format a deterministic machine-readable JSON trace diff report.
pub fn format_diff_json(diff: &ProfileDiff) -> String {
    format_diff_json_with_options(diff, &FormatOptions::default())
}

/// Format a deterministic machine-readable JSON trace diff report with formatting options.
pub fn format_diff_json_with_options(diff: &ProfileDiff, opts: &FormatOptions) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    let _ = writeln!(out, "  \"arch\": \"{}\",", diff.arch.as_str());
    let _ = writeln!(out, "  \"baseline_cpu_hz\": {},", diff.baseline_cpu_hz);
    let _ = writeln!(out, "  \"current_cpu_hz\": {},", diff.current_cpu_hz);
    let _ = writeln!(out, "  \"cpu_hz_changed\": {},", diff.cpu_hz_changed);
    let _ = writeln!(out, "  \"per_core\": {},", diff.per_core);
    if let Some(cid) = diff.core_filter {
        let _ = writeln!(out, "  \"core_id\": {cid},");
    }
    out.push_str("  \"warnings\": [");
    for (idx, w) in diff.warnings.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&escape_json_string(w));
    }
    out.push_str("],\n");
    out.push_str("  \"functions\": [\n");
    for (idx, f) in diff.functions.iter().enumerate() {
        let comma = if idx + 1 < diff.functions.len() {
            ","
        } else {
            ""
        };
        let core_prefix = match f.core_id {
            Some(cid) => format!("\"core_id\": {cid}, "),
            None => String::new(),
        };
        let fmt_opt_f64 = |v: Option<f64>| match v {
            Some(n) if n.is_finite() => format!("{n:.2}"),
            _ => "null".to_string(),
        };
        let display_name = fmt_symbol_name(&f.name, opts.demangle);
        let _ = writeln!(
            out,
            "    {{\"name\": {}, {}\"status\": \"{}\", \"baseline_calls\": {}, \"current_calls\": {}, \"baseline_max_cycles\": {}, \"current_max_cycles\": {}, \"delta_max_cycles\": {}, \"growth_max_percent\": {}, \"baseline_total_cycles\": {}, \"current_total_cycles\": {}, \"delta_total_cycles\": {}, \"growth_total_percent\": {}, \"baseline_self_max_cycles\": {}, \"current_self_max_cycles\": {}, \"delta_self_max_cycles\": {}, \"growth_self_max_percent\": {}, \"baseline_self_total_cycles\": {}, \"current_self_total_cycles\": {}, \"delta_self_total_cycles\": {}, \"growth_self_total_percent\": {}}}{}",
            escape_json_string(&display_name),
            core_prefix,
            f.status.as_str(),
            f.baseline_calls,
            f.current_calls,
            f.baseline_max_cycles,
            f.current_max_cycles,
            f.delta_max_cycles,
            fmt_opt_f64(f.growth_max_percent),
            f.baseline_total_cycles,
            f.current_total_cycles,
            f.delta_total_cycles,
            fmt_opt_f64(f.growth_total_percent),
            f.baseline_self_max_cycles,
            f.current_self_max_cycles,
            f.delta_self_max_cycles,
            fmt_opt_f64(f.growth_self_max_percent),
            f.baseline_self_total_cycles,
            f.current_self_total_cycles,
            f.delta_self_total_cycles,
            fmt_opt_f64(f.growth_self_total_percent),
            comma
        );
    }
    if let Some(budget) = &diff.budget {
        out.push_str("  ],\n");
        write_budget_check_json(&mut out, budget, opts);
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
    let mut folded: BTreeMap<String, u64> = BTreeMap::new();
    let mut name_cache: HashMap<u32, Cow<'_, str>> = HashMap::new();
    let mut key_buf = String::new();

    fn push_folded_name<'a>(
        key_buf: &mut String,
        cache: &mut HashMap<u32, Cow<'a, str>>,
        resolver: Option<&'a SymbolResolver>,
        demangle: bool,
        func_addr: u32,
    ) {
        let name = cache.entry(func_addr).or_insert_with(|| {
            let resolved = resolve_cow(resolver, func_addr);
            if demangle {
                let demangled = rustauto_elf::demangle_with_suffix(resolved.as_ref());
                Cow::Owned(sanitize_folded_frame(demangled.as_ref()).into_owned())
            } else {
                resolved
            }
        });
        key_buf.push_str(name.as_ref());
    }

    reconstruct_per_core_stacks(&trace.spans, |_core_id, frame, ancestors| {
        if frame.self_cycles == 0 {
            return;
        }
        key_buf.clear();
        for ancestor in ancestors {
            push_folded_name(
                &mut key_buf,
                &mut name_cache,
                resolver,
                opts.demangle,
                ancestor.func_addr,
            );
            key_buf.push(';');
        }
        push_folded_name(
            &mut key_buf,
            &mut name_cache,
            resolver,
            opts.demangle,
            frame.func_addr,
        );
        if let Some(cycles) = folded.get_mut(key_buf.as_str()) {
            *cycles += frame.self_cycles;
        } else {
            folded.insert(key_buf.clone(), frame.self_cycles);
        }
    });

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

    #[test]
    fn self_time_matches_folded_stacks_and_supports_self_sort_keys() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();
        let parsed = parse_trace(&build_sample_trace()).unwrap();

        let report = analyze_trace(&parsed, Some(&resolver), SortKey::Max);
        let control = report
            .functions
            .iter()
            .find(|f| f.name == "control_loop")
            .unwrap();
        let pid = report
            .functions
            .iter()
            .find(|f| f.name == "pid_step")
            .unwrap();

        // control_loop: 3 calls, inclusive [350, 450, 550], exclusive [150, 150, 150]
        assert_eq!(control.self_total_cycles, 450);
        assert_eq!(control.self_min_cycles, 150);
        assert_eq!(control.self_max_cycles, 150);
        assert_eq!(control.self_p99_cycles, 150);
        assert!((control.self_mean_cycles - 150.0).abs() < 1e-9);

        // pid_step: 3 calls, inclusive == exclusive [200, 300, 400]
        assert_eq!(pid.self_total_cycles, 900);
        assert_eq!(pid.self_min_cycles, 200);
        assert_eq!(pid.self_max_cycles, 400);
        assert_eq!(pid.self_p99_cycles, 400);
        assert!((pid.self_mean_cycles - 300.0).abs() < 1e-9);

        // Verify exact parity with folded stacks totals.
        let folded = format_folded_stacks(&parsed, Some(&resolver));
        let mut folded_by_leaf: BTreeMap<String, u64> = BTreeMap::new();
        for line in folded.lines() {
            let (stack, cycles_str) = line.rsplit_once(' ').unwrap();
            let leaf = stack.rsplit(';').next().unwrap().to_string();
            *folded_by_leaf.entry(leaf).or_default() += cycles_str.parse::<u64>().unwrap();
        }
        assert_eq!(
            folded_by_leaf.get("control_loop").copied(),
            Some(control.self_total_cycles)
        );
        assert_eq!(
            folded_by_leaf.get("pid_step").copied(),
            Some(pid.self_total_cycles)
        );

        // Sorting by self-max, self-mean, self-p99, self-total puts pid_step first.
        for key in [
            SortKey::SelfMax,
            SortKey::SelfMean,
            SortKey::SelfP99,
            SortKey::SelfTotal,
        ] {
            let sorted = analyze_trace(&parsed, Some(&resolver), key);
            assert_eq!(sorted.functions[0].name, "pid_step");
            assert_eq!(sorted.functions[1].name, "control_loop");
        }
    }

    #[test]
    fn per_core_grouping_and_single_core_filtering_preserve_core_id() {
        let elf = build_sample_elf();
        let resolver = SymbolResolver::from_elf32(&elf).unwrap();

        let trace = ParsedTrace {
            header: TraceHeader {
                version: TRACE_VERSION,
                flags: 0,
                arch: TraceArch::TriCore,
                cpu_hz: 300_000_000,
                record_count: 4,
                dropped_count: 0,
                record_size: SPAN_RECORD_SIZE as u32,
            },
            spans: vec![
                // Core 0: control_loop(500) -> pid_step(100) => control_loop self=400, pid_step self=100
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 100,
                    end_cycles: 600,
                    instructions: 300,
                    core_id: 0,
                    depth: 0,
                    flags: 0,
                },
                SpanEvent {
                    func_addr: 0x8000_0200,
                    caller_addr: 0x8000_0100,
                    start_cycles: 200,
                    end_cycles: 300,
                    instructions: 80,
                    core_id: 0,
                    depth: 1,
                    flags: 0,
                },
                // Core 1: control_loop(900) -> pid_step(800) => control_loop self=100, pid_step self=800
                SpanEvent {
                    func_addr: 0x8000_0100,
                    caller_addr: 0,
                    start_cycles: 100,
                    end_cycles: 1000,
                    instructions: 600,
                    core_id: 1,
                    depth: 0,
                    flags: 0,
                },
                SpanEvent {
                    func_addr: 0x8000_0200,
                    caller_addr: 0x8000_0100,
                    start_cycles: 150,
                    end_cycles: 950,
                    instructions: 500,
                    core_id: 1,
                    depth: 1,
                    flags: 0,
                },
            ],
        };

        let per_core = analyze_trace_with_options(
            &trace,
            Some(&resolver),
            &AnalyzeOptions {
                sort: SortKey::SelfMax,
                per_core: true,
                core_filter: None,
            },
        );
        assert_eq!(per_core.functions.len(), 4);
        assert!(per_core.snapshot_filters.per_core);
        assert!(!per_core.snapshot_filters.is_partial);
        assert_eq!(per_core.functions[0].name, "pid_step");
        assert_eq!(per_core.functions[0].core_id, Some(1));
        assert_eq!(per_core.functions[0].self_max_cycles, 800);
        assert_eq!(per_core.functions[1].name, "control_loop");
        assert_eq!(per_core.functions[1].core_id, Some(0));
        assert_eq!(per_core.functions[1].self_max_cycles, 400);

        let table = format_table(&per_core);
        assert!(table.contains("Core"), "{table}");
        assert!(table.contains("SelfMax"), "{table}");

        // Single-core filter marks snapshot as partial and retains only core 1.
        let core1 = analyze_trace_with_options(
            &trace,
            Some(&resolver),
            &AnalyzeOptions {
                sort: SortKey::SelfMax,
                per_core: false,
                core_filter: Some(1),
            },
        );
        assert_eq!(core1.total_spans, 2);
        assert_eq!(core1.functions.len(), 2);
        assert!(core1.snapshot_filters.is_partial);
        assert_eq!(core1.snapshot_filters.core_id, Some(1));
        assert_eq!(core1.functions[0].name, "pid_step");
        assert_eq!(core1.functions[0].core_id, Some(1));
        assert_eq!(core1.functions[0].self_max_cycles, 800);

        // Filtered JSON snapshot must be rejected as a baseline.
        let partial_json = format_json(&core1);
        let err = parse_profile_report_json(&partial_json).unwrap_err();
        assert!(err.contains("partial"), "{err}");

        // Unfiltered per-core JSON snapshot round-trips cleanly.
        let full_json = format_json(&per_core);
        let reparsed = parse_profile_report_json(&full_json).unwrap();
        assert_eq!(reparsed.functions.len(), 4);
        assert!(reparsed.snapshot_filters.per_core);
        assert!(!reparsed.snapshot_filters.is_partial);
    }

    #[test]
    fn diff_and_delta_budgets_handle_matched_added_removed_cpu_hz_and_arch_mismatch() {
        let base_report = ProfileReport {
            arch: TraceArch::TriCore,
            cpu_hz: 200_000_000,
            total_spans: 2,
            dropped_spans: 0,
            overflow_spans: 0,
            snapshot_filters: SnapshotFilters::default(),
            functions: vec![
                FunctionStats {
                    name: "control_loop".to_string(),
                    address: 0x8000_0100,
                    core_id: None,
                    calls: 2,
                    total_cycles: 800,
                    min_cycles: 400,
                    mean_cycles: 400.0,
                    p99_cycles: 400,
                    max_cycles: 400,
                    self_total_cycles: 300,
                    self_min_cycles: 150,
                    self_mean_cycles: 150.0,
                    self_p99_cycles: 150,
                    self_max_cycles: 150,
                    total_instructions: 600,
                    ipc: Some(0.75),
                    overflow_count: 0,
                },
                FunctionStats {
                    name: "legacy_fn".to_string(),
                    address: 0x8000_0300,
                    core_id: None,
                    calls: 1,
                    total_cycles: 100,
                    min_cycles: 100,
                    mean_cycles: 100.0,
                    p99_cycles: 100,
                    max_cycles: 100,
                    self_total_cycles: 100,
                    self_min_cycles: 100,
                    self_mean_cycles: 100.0,
                    self_p99_cycles: 100,
                    self_max_cycles: 100,
                    total_instructions: 80,
                    ipc: Some(0.8),
                    overflow_count: 0,
                },
            ],
            budget: None,
        };

        let curr_report = ProfileReport {
            arch: TraceArch::TriCore,
            cpu_hz: 300_000_000,
            total_spans: 2,
            dropped_spans: 0,
            overflow_spans: 0,
            snapshot_filters: SnapshotFilters::default(),
            functions: vec![
                FunctionStats {
                    name: "control_loop".to_string(),
                    address: 0x8000_0100,
                    core_id: None,
                    calls: 2,
                    total_cycles: 1000,
                    min_cycles: 500,
                    mean_cycles: 500.0,
                    p99_cycles: 500,
                    max_cycles: 500,
                    self_total_cycles: 400,
                    self_min_cycles: 200,
                    self_mean_cycles: 200.0,
                    self_p99_cycles: 200,
                    self_max_cycles: 200,
                    total_instructions: 700,
                    ipc: Some(0.70),
                    overflow_count: 0,
                },
                FunctionStats {
                    name: "new_fn".to_string(),
                    address: 0x8000_0400,
                    core_id: None,
                    calls: 1,
                    total_cycles: 250,
                    min_cycles: 250,
                    mean_cycles: 250.0,
                    p99_cycles: 250,
                    max_cycles: 250,
                    self_total_cycles: 250,
                    self_min_cycles: 250,
                    self_mean_cycles: 250.0,
                    self_p99_cycles: 250,
                    self_max_cycles: 250,
                    total_instructions: 200,
                    ipc: Some(0.8),
                    overflow_count: 0,
                },
            ],
            budget: None,
        };

        let mut diff = compute_diff(&base_report, &curr_report, SortKey::Max).unwrap();
        assert!(diff.cpu_hz_changed);
        assert_eq!(diff.warnings.len(), 1);
        assert_eq!(diff.functions.len(), 3);

        let matched = diff
            .functions
            .iter()
            .find(|f| f.name == "control_loop")
            .unwrap();
        assert_eq!(matched.status, DiffStatus::Matched);
        assert_eq!(matched.delta_max_cycles, 100);
        assert!((matched.growth_max_percent.unwrap() - 25.0).abs() < 1e-9);
        assert_eq!(matched.delta_self_max_cycles, 50);

        let added = diff.functions.iter().find(|f| f.name == "new_fn").unwrap();
        assert_eq!(added.status, DiffStatus::Added);
        assert_eq!(added.delta_max_cycles, 250);
        assert_eq!(added.growth_max_percent, None);

        let removed = diff
            .functions
            .iter()
            .find(|f| f.name == "legacy_fn")
            .unwrap();
        assert_eq!(removed.status, DiffStatus::Removed);
        assert_eq!(removed.delta_max_cycles, -100);

        // Structured delta budget fails on control_loop (+100 > +50, +25% > 10%, self +50 > +20).
        let budget = parse_budget_json(
            r#"{
              "functions": {
                "control_loop": {
                  "max_delta_cycles": 50,
                  "max_delta_percent": 10.0,
                  "self_max_delta_cycles": 20
                }
              }
            }"#,
        )
        .unwrap();
        let diff_res = evaluate_diff_budget(&curr_report, &diff, &budget);
        assert!(!diff_res.passed);
        assert_eq!(diff_res.violations.len(), 3);
        diff.budget = Some(diff_res);

        // Diff JSON parses cleanly and includes cpu_hz_changed and budget_check.
        let diff_json = format_diff_json(&diff);
        let parsed_json = parse_json(&diff_json).unwrap();
        let JsonValue::Object(root) = parsed_json else {
            panic!("expected JSON object");
        };
        assert_eq!(root.get("cpu_hz_changed"), Some(&JsonValue::Bool(true)));
        assert!(root.contains_key("budget_check"));

        let diff_table = format_diff_table(&diff);
        assert!(diff_table.contains("[CHANGED]"), "{diff_table}");
        assert!(diff_table.contains("+100"), "{diff_table}");
        assert!(diff_table.contains("+25.0%"), "{diff_table}");

        // Single-trace evaluate_budget fails closed when delta rules have no baseline.
        let no_base_res = evaluate_budget(&curr_report, &budget);
        assert!(!no_base_res.passed);
        assert!(
            no_base_res
                .violations
                .iter()
                .any(|v| v.kind == "missing_baseline")
        );

        // Architecture mismatch is rejected.
        let mut rh850 = curr_report.clone();
        rh850.arch = TraceArch::Rh850;
        let arch_err = compute_diff(&base_report, &rh850, SortKey::Max).unwrap_err();
        assert!(arch_err.contains("architecture mismatch"), "{arch_err}");

        // --max-delta parser preserves :: in Rust/C++ symbol names and supports :self: suffix.
        let (fn1, b1) = parse_max_delta_spec("ecu::control_loop:+120").unwrap();
        assert_eq!(fn1, "ecu::control_loop");
        assert_eq!(b1.max_delta_cycles, Some(120));
        let (fn2, b2) = parse_max_delta_spec("ecu::control_loop:self:5.5%").unwrap();
        assert_eq!(fn2, "ecu::control_loop");
        assert_eq!(b2.self_max_delta_percent, Some(5.5));
    }
}
