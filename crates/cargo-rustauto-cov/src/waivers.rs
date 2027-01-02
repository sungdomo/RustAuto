use crate::report::{CoverageSummary, extract_metric_counts, fmt_opt_f64, json_flag_truthy};
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum line span allowed for a single waiver entry (prevents blanket file-wide waivers).
pub const MAX_WAIVER_LINE_SPAN: u64 = 64;

/// Maximum line gap expanded between consecutive LLVM coverage segments.
const MAX_SEGMENT_LINE_GAP: u64 = 1_000_000;

/// LLVM 22 `llvm::coverage::CounterMappingRegion::RegionKind` discriminants.
const LLVM_REGION_KIND_BRANCH: u64 = 4;
const LLVM_REGION_KIND_MCDC_DECISION: u64 = 5;
const LLVM_REGION_KIND_MCDC_BRANCH: u64 = 6;

const ALLOWED_ROOT_KEYS: &[&str] = &["schema_version", "waivers"];
const ALLOWED_ENTRY_KEYS: &[&str] = &[
    "id",
    "file",
    "line_start",
    "line_end",
    "line",
    "kind",
    "condition_index",
    "source_anchor",
    "category",
    "rationale",
    "author",
    "reviewer",
    "approval_date",
    "expires_on",
    "approved",
    "status",
];

/// Supported coverage item kinds for formal ISO 26262-6 waivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WaiverKind {
    McdcCondition,
    Branch,
    Line,
}

impl WaiverKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "mcdc_condition" => Ok(Self::McdcCondition),
            "branch" => Ok(Self::Branch),
            "line" => Ok(Self::Line),
            other => Err(format!(
                "invalid waiver kind '{other}' (expected mcdc_condition, branch, or line)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::McdcCondition => "mcdc_condition",
            Self::Branch => "branch",
            Self::Line => "line",
        }
    }
}

/// Outcome of optional source-line anchor verification for a matched waiver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceAnchorStatus {
    None,
    Verified,
    UnverifiedOffline,
}

impl SourceAnchorStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Verified => "verified",
            Self::UnverifiedOffline => "unverified_offline",
        }
    }
}

/// A parsed and validated waiver record from a JSON waiver manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaiverEntry {
    pub id: String,
    pub file: String,
    pub line_start: u64,
    pub line_end: u64,
    pub kind: WaiverKind,
    pub condition_index: Option<usize>,
    pub source_anchor: Option<String>,
    pub category: String,
    pub rationale: String,
    pub author: String,
    pub reviewer: String,
    pub approval_date: String,
    pub expires_on: Option<String>,
}

/// Options controlling waiver reconciliation against `llvm-cov export`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileOptions {
    /// Permit `source_anchor` waivers to pass as `unverified_offline` when the
    /// referenced source file does not exist on the host filesystem.
    pub allow_unverified_offline_anchors: bool,
}

/// A waiver record reconciled against an uncovered item in `llvm-cov export`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchedWaiver {
    pub waiver: WaiverEntry,
    pub matched_file: String,
    pub source_anchor_status: SourceAnchorStatus,
    pub credited_items: u64,
}

/// Counts of uncovered items credited by matched waivers per coverage metric.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaivedCounts {
    pub mcdc_conditions: u64,
    pub branches: u64,
    pub lines: u64,
}

impl WaivedCounts {
    pub fn total(&self) -> u64 {
        self.mcdc_conditions
            .saturating_add(self.branches)
            .saturating_add(self.lines)
    }
}

/// Full audit summary of loaded and reconciled waivers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaiverReport {
    pub manifest_files: Vec<PathBuf>,
    pub waived_counts: WaivedCounts,
    pub entries: Vec<MatchedWaiver>,
}

/// Normalize a relative source file path from a waiver manifest for deterministic matching.
///
/// Rejects empty paths, NUL bytes, absolute paths, UNC paths, Windows drive prefixes,
/// and `..` traversal segments.
pub fn normalize_waiver_path(raw: &str) -> Result<String, String> {
    if raw.contains('\0') {
        return Err("source file path must not contain NUL bytes".to_string());
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("source file path must not be empty".to_string());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(format!(
            "source file path '{raw}' must be relative (absolute/UNC paths are not allowed)"
        ));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!(
            "source file path '{raw}' must be relative (drive-letter prefixes are not allowed)"
        ));
    }
    let replaced = trimmed.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!(
                "source file path '{raw}' must not contain '..' traversal segments"
            ));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Err(format!(
            "source file path '{raw}' is empty after normalization"
        ));
    }
    Ok(parts.join("/"))
}

/// Normalize a filename emitted by `llvm-cov export` (which may be absolute) for matching.
fn normalize_export_filename(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let is_abs = replaced.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        parts.push(seg);
    }
    if is_abs {
        format!("/{}", parts.join("/"))
    } else {
        parts.join("/")
    }
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Parse and validate a strict ISO 8601 calendar date (`YYYY-MM-DD`).
pub fn parse_iso_date(raw: &str) -> Result<(u32, u8, u8), String> {
    let b = raw.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b[0..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..10].iter().all(u8::is_ascii_digit)
    {
        return Err(format!(
            "invalid ISO 8601 date '{raw}' (expected YYYY-MM-DD)"
        ));
    }
    let year: u32 = raw[0..4]
        .parse()
        .map_err(|_| format!("invalid year in date '{raw}'"))?;
    let month: u8 = raw[5..7]
        .parse()
        .map_err(|_| format!("invalid month in date '{raw}'"))?;
    let day: u8 = raw[8..10]
        .parse()
        .map_err(|_| format!("invalid day in date '{raw}'"))?;
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(format!("out-of-range ISO 8601 date '{raw}'"));
    }
    let max_day = days_in_month(year, month);
    if day == 0 || day > max_day {
        return Err(format!("invalid calendar date '{raw}'"));
    }
    Ok((year, month, day))
}

/// Convert Unix epoch days (1970-01-01 = 0) to UTC calendar `(year, month, day)`.
pub(crate) fn civil_from_days(z: i64) -> (u32, u8, u8) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year as u32, m as u8, d as u8)
}

fn current_utc_date() -> Result<(u32, u8, u8), String> {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("system clock predates UNIX_EPOCH: {e}"))?;
    let days = i64::try_from(dur.as_secs() / 86_400)
        .map_err(|_| "system clock date overflow".to_string())?;
    Ok(civil_from_days(days))
}

fn format_iso_date((y, m, d): (u32, u8, u8)) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

fn require_non_empty_string<'a>(
    obj: &'a BTreeMap<String, JsonValue>,
    field: &str,
    ctx: &str,
) -> Result<&'a str, String> {
    let Some(val) = obj.get(field) else {
        return Err(format!("{ctx}: missing required field '{field}'"));
    };
    let Some(s) = val.as_str() else {
        return Err(format!(
            "{ctx}: field '{field}' must be a string (found {})",
            val.type_name()
        ));
    };
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err(format!("{ctx}: field '{field}' must not be empty"));
    }
    Ok(trimmed)
}

fn parse_line_span(obj: &BTreeMap<String, JsonValue>, ctx: &str) -> Result<(u64, u64), String> {
    let has_start = obj.contains_key("line_start");
    let has_end = obj.contains_key("line_end");
    let has_line = obj.contains_key("line");

    let (start, end) = if has_start || has_end {
        if has_line {
            return Err(format!(
                "{ctx}: specify either 'line_start'/'line_end' or 'line', not both"
            ));
        }
        let start = obj
            .get("line_start")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| format!("{ctx}: missing or invalid integer 'line_start'"))?;
        let end = obj
            .get("line_end")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| format!("{ctx}: missing or invalid integer 'line_end'"))?;
        (start, end)
    } else if has_line {
        let line = obj
            .get("line")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| format!("{ctx}: invalid integer 'line'"))?;
        (line, line)
    } else {
        return Err(format!(
            "{ctx}: missing required line span ('line_start' and 'line_end', or 'line')"
        ));
    };

    if start == 0 || end == 0 {
        return Err(format!("{ctx}: line numbers must be >= 1"));
    }
    if end < start {
        return Err(format!(
            "{ctx}: invalid line span ({start}..={end}): line_end must be >= line_start"
        ));
    }
    let span_len = end.saturating_sub(start).saturating_add(1);
    if span_len > MAX_WAIVER_LINE_SPAN {
        return Err(format!(
            "{ctx}: line span ({start}..={end}) covers {span_len} lines, exceeding maximum allowed span of {MAX_WAIVER_LINE_SPAN} lines"
        ));
    }
    Ok((start, end))
}

/// Parse a single JSON waiver manifest string into validated [`WaiverEntry`] records,
/// validating expiration dates against the current UTC date.
pub fn parse_waiver_manifest_json(
    raw: &str,
    source_label: &str,
) -> Result<Vec<WaiverEntry>, String> {
    let today = current_utc_date()?;
    parse_waiver_manifest_json_as_of(raw, source_label, today)
}

/// Parse a single JSON waiver manifest string into validated [`WaiverEntry`] records,
/// validating expiration dates against an explicit UTC `(year, month, day)` date.
pub fn parse_waiver_manifest_json_as_of(
    raw: &str,
    source_label: &str,
    today_utc: (u32, u8, u8),
) -> Result<Vec<WaiverEntry>, String> {
    let root = parse_json(raw)
        .map_err(|e| format!("failed to parse waiver manifest '{source_label}': {e}"))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| format!("waiver manifest '{source_label}': root must be a JSON object"))?;

    for key in root_obj.keys() {
        if !ALLOWED_ROOT_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "waiver manifest '{source_label}': unknown root field '{key}'"
            ));
        }
    }

    let sv = root_obj.get("schema_version").ok_or_else(|| {
        format!("waiver manifest '{source_label}': missing required field 'schema_version'")
    })?;
    let Some(version) = sv.as_u64() else {
        return Err(format!(
            "waiver manifest '{source_label}': 'schema_version' must be an integer"
        ));
    };
    if version != 1 {
        return Err(format!(
            "waiver manifest '{source_label}': unsupported schema_version {version} (expected 1)"
        ));
    }

    let waivers_arr = root_obj
        .get("waivers")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| {
            format!("waiver manifest '{source_label}': missing required 'waivers' array")
        })?;

    let mut entries = Vec::with_capacity(waivers_arr.len());
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    for (idx, item) in waivers_arr.iter().enumerate() {
        let item_ctx = format!("waiver manifest '{source_label}' entry[{idx}]");
        let obj = item
            .as_object()
            .ok_or_else(|| format!("{item_ctx}: waiver entry must be a JSON object"))?;

        let id = require_non_empty_string(obj, "id", &item_ctx)?.to_string();
        let ctx = format!("waiver '{id}' in '{source_label}'");
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate waiver id '{id}' in '{source_label}'"));
        }

        for key in obj.keys() {
            if !ALLOWED_ENTRY_KEYS.contains(&key.as_str()) {
                return Err(format!("{ctx}: unknown field '{key}'"));
            }
        }

        // Explicit approval fields are required and fail closed before any other evaluation.
        let approved_val = obj.get("approved").ok_or_else(|| {
            format!("{ctx}: missing required field 'approved' (waiver is unapproved)")
        })?;
        match approved_val.as_bool() {
            Some(true) => {}
            Some(false) => {
                return Err(format!("{ctx}: waiver is unapproved (approved=false)"));
            }
            None => {
                return Err(format!(
                    "{ctx}: field 'approved' must be a boolean (found {})",
                    approved_val.type_name()
                ));
            }
        }
        let status_val = obj.get("status").ok_or_else(|| {
            format!("{ctx}: missing required field 'status' (waiver is unapproved)")
        })?;
        let Some(status) = status_val.as_str() else {
            return Err(format!(
                "{ctx}: field 'status' must be a string (found {})",
                status_val.type_name()
            ));
        };
        if status.trim() != "approved" {
            return Err(format!(
                "{ctx}: waiver is unapproved (status='{}', expected 'approved')",
                status.trim()
            ));
        }

        let raw_file = require_non_empty_string(obj, "file", &ctx)?;
        let file = normalize_waiver_path(raw_file).map_err(|e| format!("{ctx}: {e}"))?;
        let (line_start, line_end) = parse_line_span(obj, &ctx)?;

        let kind_str = require_non_empty_string(obj, "kind", &ctx)?;
        let kind = WaiverKind::parse(kind_str).map_err(|e| format!("{ctx}: {e}"))?;

        let condition_index = match obj.get("condition_index") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let raw_idx = v.as_u64().ok_or_else(|| {
                    format!("{ctx}: field 'condition_index' must be a non-negative integer")
                })?;
                if kind == WaiverKind::Line {
                    return Err(format!(
                        "{ctx}: 'condition_index' is not valid for kind 'line'"
                    ));
                }
                let idx_usize = usize::try_from(raw_idx)
                    .map_err(|_| format!("{ctx}: 'condition_index' {raw_idx} out of range"))?;
                Some(idx_usize)
            }
        };

        let source_anchor = match obj.get("source_anchor") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let s = v.as_str().ok_or_else(|| {
                    format!(
                        "{ctx}: field 'source_anchor' must be a string (found {})",
                        v.type_name()
                    )
                })?;
                if s.trim().is_empty() {
                    return Err(format!("{ctx}: field 'source_anchor' must not be empty"));
                }
                Some(s.to_string())
            }
        };

        let category = require_non_empty_string(obj, "category", &ctx)?.to_string();
        let rationale = require_non_empty_string(obj, "rationale", &ctx)?.to_string();
        let author = require_non_empty_string(obj, "author", &ctx)?.to_string();
        let reviewer = require_non_empty_string(obj, "reviewer", &ctx)
            .map_err(|e| format!("{e} (waiver is unapproved)"))?
            .to_string();
        let approval_date = require_non_empty_string(obj, "approval_date", &ctx)
            .map_err(|e| format!("{e} (waiver is unapproved)"))?
            .to_string();
        let parsed_approval_date = parse_iso_date(&approval_date)
            .map_err(|e| format!("{ctx}: field 'approval_date': {e}"))?;

        let expires_on = match obj.get("expires_on") {
            None | Some(JsonValue::Null) => None,
            Some(v) => {
                let s = v.as_str().ok_or_else(|| {
                    format!(
                        "{ctx}: field 'expires_on' must be a string (found {})",
                        v.type_name()
                    )
                })?;
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    return Err(format!("{ctx}: field 'expires_on' must not be empty"));
                }
                let parsed_expiry = parse_iso_date(trimmed)
                    .map_err(|e| format!("{ctx}: field 'expires_on': {e}"))?;
                if parsed_expiry < parsed_approval_date {
                    return Err(format!(
                        "{ctx}: 'expires_on' ({trimmed}) must not precede 'approval_date' ({approval_date})"
                    ));
                }
                if today_utc > parsed_expiry {
                    return Err(format!(
                        "{ctx}: waiver expired on '{trimmed}' (current UTC date is '{}')",
                        format_iso_date(today_utc)
                    ));
                }
                Some(trimmed.to_string())
            }
        };

        entries.push(WaiverEntry {
            id,
            file,
            line_start,
            line_end,
            kind,
            condition_index,
            source_anchor,
            category,
            rationale,
            author,
            reviewer,
            approval_date,
            expires_on,
        });
    }

    Ok(entries)
}

/// Load and validate one or more JSON waiver manifest files, enforcing globally unique waiver IDs.
pub fn load_waiver_manifests(paths: &[PathBuf]) -> Result<Vec<WaiverEntry>, String> {
    let mut all = Vec::new();
    let mut seen_ids: BTreeMap<String, PathBuf> = BTreeMap::new();

    for path in paths {
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read waiver manifest '{}': {e}", path.display()))?;
        let label = path.display().to_string();
        let entries = parse_waiver_manifest_json(&raw, &label)?;
        for entry in entries {
            if let Some(first_path) = seen_ids.get(&entry.id) {
                return Err(format!(
                    "duplicate waiver id '{}' found in '{}' and '{}'",
                    entry.id,
                    first_path.display(),
                    path.display()
                ));
            }
            seen_ids.insert(entry.id.clone(), path.clone());
            all.push(entry);
        }
    }

    Ok(all)
}

struct McdcRecordData {
    line_start: u64,
    line_end: u64,
    conditions: Vec<bool>,
}

struct BranchRecordData {
    line_start: u64,
    line_end: u64,
    true_covered: bool,
    false_covered: bool,
}

struct ExportFileData {
    raw_filename: String,
    normalized_filename: String,
    mcdc_records: Vec<McdcRecordData>,
    branches: Vec<BranchRecordData>,
    line_hits: BTreeMap<u64, u64>,
}

struct ExportIndex {
    files: Vec<ExportFileData>,
    mcdc_covered: u64,
    mcdc_total: u64,
    branch_covered: u64,
    branch_total: u64,
    line_covered: u64,
    line_total: u64,
}

#[derive(Clone, Copy)]
struct SegmentData {
    line: u64,
    col: u64,
    count: u64,
    has_count: bool,
    is_region_entry: bool,
    is_gap: bool,
}

impl SegmentData {
    fn is_start_of_region(self) -> bool {
        !self.is_gap && self.has_count && self.is_region_entry
    }
}

/// Expand LLVM `segments` into per-line executable hit counts following LLVM 22's
/// `LineCoverageStats` (`llvm/lib/ProfileData/Coverage/CoverageMapping.cpp`).
fn expand_segment_line_hits(segments: &[JsonValue]) -> Result<BTreeMap<u64, u64>, String> {
    let mut parsed: Vec<SegmentData> = Vec::with_capacity(segments.len());
    for seg in segments {
        let Some(arr) = seg.as_array() else {
            continue;
        };
        if arr.len() < 6 {
            continue;
        }
        let Some(line) = arr[0].as_u64() else {
            continue;
        };
        let Some(col) = arr[1].as_u64() else {
            continue;
        };
        if line == 0 {
            continue;
        }
        let has_count = json_flag_truthy(&arr[3]);
        parsed.push(SegmentData {
            line,
            col,
            count: if has_count {
                arr[2].as_u64().unwrap_or(0)
            } else {
                0
            },
            has_count,
            is_region_entry: json_flag_truthy(&arr[4]),
            is_gap: json_flag_truthy(&arr[5]),
        });
    }
    parsed.sort_by_key(|s| (s.line, s.col));

    let mut line_hits: BTreeMap<u64, u64> = BTreeMap::new();
    let mut wrapped: Option<SegmentData> = None;
    let mut prev_line: u64 = 0;
    let mut idx = 0usize;

    while idx < parsed.len() {
        let curr_line = parsed[idx].line;
        let group_start = idx;
        while idx < parsed.len() && parsed[idx].line == curr_line {
            idx += 1;
        }
        let line_segs = &parsed[group_start..idx];

        // Interior lines with no segments of their own inherit the wrapped segment
        // whenever `WrappedSegment && WrappedSegment->HasCount`.
        if let Some(w) = wrapped
            && w.has_count
            && curr_line > prev_line.saturating_add(1)
        {
            let gap = curr_line - prev_line - 1;
            if gap > MAX_SEGMENT_LINE_GAP {
                return Err(format!(
                    "LLVM JSON export segment line gap ({prev_line}..{curr_line}) exceeds limit"
                ));
            }
            for mid in (prev_line + 1)..curr_line {
                line_hits.insert(mid, w.count);
            }
        }

        let has_region_start = line_segs.iter().any(|seg| seg.is_start_of_region());
        let start_of_skipped_region = line_segs
            .first()
            .is_some_and(|first| !first.has_count && first.is_region_entry);
        let mapped = (!start_of_skipped_region
            && (wrapped.is_some_and(|w| w.has_count) || has_region_start))
            || line_segs
                .iter()
                .any(|seg| seg.is_region_entry && seg.has_count);

        if mapped {
            let mut execution_count = wrapped.filter(|w| w.has_count).map_or(0, |w| w.count);
            for seg in line_segs {
                if seg.is_start_of_region() {
                    execution_count = execution_count.max(seg.count);
                }
            }
            line_hits.insert(curr_line, execution_count);
        }

        wrapped = line_segs.last().copied();
        prev_line = curr_line;
    }

    Ok(line_hits)
}

fn spans_overlap(a_start: u64, a_end: u64, b_start: u64, b_end: u64) -> bool {
    a_start <= b_end && a_end >= b_start
}

fn parse_llvm_export_index(llvm_json: &str) -> Result<ExportIndex, String> {
    let root =
        parse_json(llvm_json).map_err(|e| format!("failed to parse LLVM JSON export: {e}"))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "LLVM JSON export root must be a JSON object".to_string())?;
    let data_arr = root_obj
        .get("data")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "LLVM JSON export missing 'data' array".to_string())?;

    let mut files = Vec::new();
    let mut totals_mcdc = (0u64, 0u64);
    let mut totals_branch = (0u64, 0u64);
    let mut totals_line = (0u64, 0u64);
    let mut has_totals_mcdc = false;
    let mut has_totals_branch = false;
    let mut has_totals_line = false;

    let mut sum_mcdc = (0u64, 0u64);
    let mut sum_branch = (0u64, 0u64);
    let mut sum_line = (0u64, 0u64);
    let mut has_file_summary_mcdc = false;

    for entry in data_arr {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        if let Some(totals) = entry_obj.get("totals").and_then(JsonValue::as_object) {
            if totals.contains_key("mcdc") {
                has_totals_mcdc = true;
                let (c, t) = extract_metric_counts(totals, "mcdc");
                totals_mcdc.0 = totals_mcdc.0.saturating_add(c);
                totals_mcdc.1 = totals_mcdc.1.saturating_add(t);
            }
            if totals.contains_key("branches") {
                has_totals_branch = true;
                let (c, t) = extract_metric_counts(totals, "branches");
                totals_branch.0 = totals_branch.0.saturating_add(c);
                totals_branch.1 = totals_branch.1.saturating_add(t);
            }
            if totals.contains_key("lines") {
                has_totals_line = true;
                let (c, t) = extract_metric_counts(totals, "lines");
                totals_line.0 = totals_line.0.saturating_add(c);
                totals_line.1 = totals_line.1.saturating_add(t);
            }
        }

        let Some(file_arr) = entry_obj.get("files").and_then(JsonValue::as_array) else {
            continue;
        };
        for file_val in file_arr {
            let Some(file_obj) = file_val.as_object() else {
                continue;
            };
            let Some(filename) = file_obj.get("filename").and_then(JsonValue::as_str) else {
                continue;
            };
            let normalized_filename = normalize_export_filename(filename);

            // LLVM 22 `v3.1.0` `mcdc_records` tuple:
            // [LineStart, ColStart, LineEnd, ColEnd, ExecutionCount, FalseExecutionCount,
            //  FileID, ExpandedFileID, RegionKind(5=MCDCDecisionRegion), [bool, ...]]
            let mut mcdc_records = Vec::new();
            if let Some(recs) = file_obj.get("mcdc_records").and_then(JsonValue::as_array) {
                for rec in recs {
                    let Some(arr) = rec.as_array() else {
                        continue;
                    };
                    if arr.len() < 10 {
                        continue;
                    }
                    if arr[8].as_u64() != Some(LLVM_REGION_KIND_MCDC_DECISION) {
                        continue;
                    }
                    let Some(line_start) = arr[0].as_u64() else {
                        continue;
                    };
                    let Some(line_end) = arr[2].as_u64() else {
                        continue;
                    };
                    let Some(conds_arr) = arr[9].as_array() else {
                        continue;
                    };
                    let Some(conditions) = conds_arr
                        .iter()
                        .map(JsonValue::as_bool)
                        .collect::<Option<Vec<bool>>>()
                    else {
                        continue;
                    };
                    mcdc_records.push(McdcRecordData {
                        line_start,
                        line_end: line_end.max(line_start),
                        conditions,
                    });
                }
            }

            let line_hits = match file_obj.get("segments").and_then(JsonValue::as_array) {
                Some(segments) => expand_segment_line_hits(segments)?,
                None => BTreeMap::new(),
            };

            // LLVM 22 `v3.1.0` `branches` tuple:
            // [LineStart, ColStart, LineEnd, ColEnd, TrueCount, FalseCount,
            //  FileID, ExpandedFileID, RegionKind(4=BranchRegion | 6=MCDCBranchRegion)]
            let mut branches = Vec::new();
            if let Some(br_arr) = file_obj.get("branches").and_then(JsonValue::as_array) {
                for br in br_arr {
                    let Some(arr) = br.as_array() else {
                        continue;
                    };
                    if arr.len() < 9 {
                        continue;
                    }
                    if !matches!(
                        arr[8].as_u64(),
                        Some(LLVM_REGION_KIND_BRANCH | LLVM_REGION_KIND_MCDC_BRANCH)
                    ) {
                        continue;
                    }
                    let Some(line_start) = arr[0].as_u64() else {
                        continue;
                    };
                    let line_end = arr[2].as_u64().unwrap_or(line_start).max(line_start);
                    let true_cnt = arr[4].as_u64().unwrap_or(0);
                    let false_cnt = arr[5].as_u64().unwrap_or(0);
                    branches.push(BranchRecordData {
                        line_start,
                        line_end,
                        true_covered: true_cnt > 0,
                        false_covered: false_cnt > 0,
                    });
                }
            }

            if let Some(summary) = file_obj.get("summary").and_then(JsonValue::as_object) {
                if summary.contains_key("mcdc") {
                    has_file_summary_mcdc = true;
                    let (c, t) = extract_metric_counts(summary, "mcdc");
                    sum_mcdc.0 = sum_mcdc.0.saturating_add(c);
                    sum_mcdc.1 = sum_mcdc.1.saturating_add(t);
                }
                let (bc, bt) = extract_metric_counts(summary, "branches");
                sum_branch.0 = sum_branch.0.saturating_add(bc);
                sum_branch.1 = sum_branch.1.saturating_add(bt);
                let (lc, lt) = extract_metric_counts(summary, "lines");
                sum_line.0 = sum_line.0.saturating_add(lc);
                sum_line.1 = sum_line.1.saturating_add(lt);
            } else {
                let lv = line_hits.len() as u64;
                let lc = line_hits.values().filter(|&&h| h > 0).count() as u64;
                sum_line.0 = sum_line.0.saturating_add(lc);
                sum_line.1 = sum_line.1.saturating_add(lv);
                for br in &branches {
                    sum_branch.0 = sum_branch
                        .0
                        .saturating_add(u64::from(br.true_covered) + u64::from(br.false_covered));
                    sum_branch.1 = sum_branch.1.saturating_add(2);
                }
            }

            files.push(ExportFileData {
                raw_filename: filename.to_string(),
                normalized_filename,
                mcdc_records,
                branches,
                line_hits,
            });
        }
    }

    let (mcdc_covered, mcdc_total) = if has_totals_mcdc {
        totals_mcdc
    } else if has_file_summary_mcdc {
        sum_mcdc
    } else {
        let mut cov = 0u64;
        let mut tot = 0u64;
        for f in &files {
            for r in &f.mcdc_records {
                tot = tot.saturating_add(r.conditions.len() as u64);
                cov = cov.saturating_add(r.conditions.iter().filter(|&&c| c).count() as u64);
            }
        }
        (cov, tot)
    };

    let (branch_covered, branch_total) = if has_totals_branch {
        totals_branch
    } else {
        sum_branch
    };

    let (line_covered, line_total) = if has_totals_line {
        totals_line
    } else {
        sum_line
    };

    Ok(ExportIndex {
        files,
        mcdc_covered,
        mcdc_total,
        branch_covered,
        branch_total,
        line_covered,
        line_total,
    })
}

fn find_matching_file_index(
    waiver: &WaiverEntry,
    files: &[ExportFileData],
) -> Result<usize, String> {
    let mut exact_matches = Vec::new();
    let mut suffix_matches = Vec::new();
    let suffix_pattern = format!("/{}", waiver.file);

    for (idx, file) in files.iter().enumerate() {
        if file.normalized_filename == waiver.file {
            exact_matches.push(idx);
        } else if !waiver.file.starts_with('/')
            && file.normalized_filename.ends_with(&suffix_pattern)
        {
            suffix_matches.push(idx);
        }
    }

    let matches = if !exact_matches.is_empty() {
        exact_matches
    } else {
        suffix_matches
    };

    match matches.len() {
        0 => Err(format!(
            "waiver '{}': target file '{}' not found in llvm-cov export",
            waiver.id, waiver.file
        )),
        1 => Ok(matches[0]),
        _ => {
            let names: Vec<&str> = matches
                .iter()
                .map(|&i| files[i].raw_filename.as_str())
                .collect();
            Err(format!(
                "waiver '{}': target file '{}' ambiguously matches multiple files ({})",
                waiver.id,
                waiver.file,
                names.join(", ")
            ))
        }
    }
}

fn verify_source_anchor(
    waiver: &WaiverEntry,
    matched_file: &str,
    allow_unverified_offline_anchors: bool,
) -> Result<SourceAnchorStatus, String> {
    let Some(anchor) = waiver.source_anchor.as_deref() else {
        return Ok(SourceAnchorStatus::None);
    };

    let candidate_paths = [Path::new(matched_file), Path::new(&waiver.file)];
    let existing_path = candidate_paths.into_iter().find(|p| p.is_file());
    let Some(path) = existing_path else {
        if allow_unverified_offline_anchors {
            return Ok(SourceAnchorStatus::UnverifiedOffline);
        }
        return Err(format!(
            "waiver '{}': source file '{}' not found on disk to verify source_anchor (pass --allow-unverified-offline-anchors to permit offline verification without source files)",
            waiver.id, waiver.file
        ));
    };

    let content = fs::read_to_string(path).map_err(|e| {
        format!(
            "waiver '{}': failed to read source file '{}' for source_anchor verification: {e}",
            waiver.id,
            path.display()
        )
    })?;
    let lines: Vec<&str> = content.lines().collect();
    let start_idx = usize::try_from(waiver.line_start - 1).map_err(|_| {
        format!(
            "waiver '{}': line_start {} out of range for host pointer width",
            waiver.id, waiver.line_start
        )
    })?;
    let end_idx = usize::try_from(waiver.line_end).map_err(|_| {
        format!(
            "waiver '{}': line_end {} out of range for host pointer width",
            waiver.id, waiver.line_end
        )
    })?;
    if end_idx > lines.len() {
        return Err(format!(
            "waiver '{}': source anchor check failed at {}:{}-{} (file only has {} line(s))",
            waiver.id,
            waiver.file,
            waiver.line_start,
            waiver.line_end,
            lines.len()
        ));
    }
    let span_text = lines[start_idx..end_idx].join("\n");
    if !span_text.contains(anchor) {
        return Err(format!(
            "waiver '{}': source anchor check failed at {}:{}-{} (expected anchor {:?} not found in source lines)",
            waiver.id, waiver.file, waiver.line_start, waiver.line_end, anchor
        ));
    }

    Ok(SourceAnchorStatus::Verified)
}

fn compute_adjusted_pct(
    metric: &str,
    raw_pct: Option<f64>,
    raw_covered: u64,
    raw_total: u64,
    waived: u64,
) -> Result<Option<f64>, String> {
    if waived == 0 {
        return Ok(raw_pct);
    }
    if raw_total == 0 {
        return Err(format!(
            "coverage accounting error: waived {waived} {metric} item(s) but llvm-cov reports 0 total {metric} items"
        ));
    }
    let adjusted_covered = raw_covered
        .checked_add(waived)
        .ok_or_else(|| format!("coverage accounting error: {metric} waived count overflow"))?;
    if adjusted_covered > raw_total {
        return Err(format!(
            "coverage accounting error: adjusted {metric} covered count ({adjusted_covered} = {raw_covered} raw + {waived} waived) exceeds total ({raw_total})"
        ));
    }
    Ok(Some((adjusted_covered as f64 / raw_total as f64) * 100.0))
}

/// Reconcile validated waivers against `llvm-cov export --format=text` JSON without altering
/// raw coverage counts, and compute adjusted coverage metrics for threshold evaluation.
///
/// Fails closed if a waiver with `source_anchor` references a source file absent on disk;
/// use [`reconcile_waivers_against_llvm_json_with_options`] to opt in to offline anchor bypass.
pub fn reconcile_waivers_against_llvm_json(
    waivers: &[WaiverEntry],
    llvm_json: &str,
    raw_summary: &CoverageSummary,
    manifest_files: &[PathBuf],
) -> Result<(CoverageSummary, WaiverReport), String> {
    reconcile_waivers_against_llvm_json_with_options(
        waivers,
        llvm_json,
        raw_summary,
        manifest_files,
        &ReconcileOptions::default(),
    )
}

/// Reconcile validated waivers against `llvm-cov export --format=text` JSON with explicit
/// [`ReconcileOptions`].
pub fn reconcile_waivers_against_llvm_json_with_options(
    waivers: &[WaiverEntry],
    llvm_json: &str,
    raw_summary: &CoverageSummary,
    manifest_files: &[PathBuf],
    options: &ReconcileOptions,
) -> Result<(CoverageSummary, WaiverReport), String> {
    if waivers.is_empty() {
        return Ok((
            raw_summary.clone(),
            WaiverReport {
                manifest_files: manifest_files.to_vec(),
                waived_counts: WaivedCounts::default(),
                entries: Vec::new(),
            },
        ));
    }

    let index = parse_llvm_export_index(llvm_json)?;
    let mut claimed_mcdc: BTreeMap<(usize, usize, usize), String> = BTreeMap::new();
    let mut claimed_branch: BTreeMap<(usize, usize, usize), String> = BTreeMap::new();
    let mut claimed_line: BTreeMap<(usize, u64), String> = BTreeMap::new();

    let mut waived_counts = WaivedCounts::default();
    let mut matched_entries = Vec::with_capacity(waivers.len());

    for waiver in waivers {
        let file_idx = find_matching_file_index(waiver, &index.files)?;
        let file = &index.files[file_idx];
        let anchor_status = verify_source_anchor(
            waiver,
            &file.raw_filename,
            options.allow_unverified_offline_anchors,
        )?;

        let credited_items = match waiver.kind {
            WaiverKind::McdcCondition => {
                let matching_records: Vec<(usize, &McdcRecordData)> = file
                    .mcdc_records
                    .iter()
                    .enumerate()
                    .filter(|(_, rec)| {
                        spans_overlap(
                            rec.line_start,
                            rec.line_end,
                            waiver.line_start,
                            waiver.line_end,
                        )
                    })
                    .collect();
                if matching_records.is_empty() {
                    return Err(format!(
                        "waiver '{}': target mcdc_condition at {}:{}-{} not found in llvm-cov export",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end
                    ));
                }
                if matching_records.len() > 1 {
                    return Err(format!(
                        "waiver '{}': ambiguous mcdc_condition at {}:{}-{} matched {} MC/DC decision records (narrow the line span to a single decision)",
                        waiver.id,
                        waiver.file,
                        waiver.line_start,
                        waiver.line_end,
                        matching_records.len()
                    ));
                }
                let (rec_idx, rec) = matching_records[0];
                let cond_idx = match waiver.condition_index {
                    Some(target_idx) => {
                        let Some(&is_covered) = rec.conditions.get(target_idx) else {
                            return Err(format!(
                                "waiver '{}': target mcdc_condition condition_index={target_idx} at {}:{}-{} not found (decision has {} condition(s))",
                                waiver.id,
                                waiver.file,
                                waiver.line_start,
                                waiver.line_end,
                                rec.conditions.len()
                            ));
                        };
                        if is_covered {
                            return Err(format!(
                                "waiver '{}': target mcdc_condition at {}:{}-{} (condition_index={target_idx}) is already covered",
                                waiver.id, waiver.file, waiver.line_start, waiver.line_end
                            ));
                        }
                        target_idx
                    }
                    None => {
                        let uncovered: Vec<usize> = rec
                            .conditions
                            .iter()
                            .enumerate()
                            .filter_map(|(i, &is_covered)| (!is_covered).then_some(i))
                            .collect();
                        if uncovered.is_empty() {
                            if !rec.conditions.is_empty() {
                                return Err(format!(
                                    "waiver '{}': target mcdc_condition at {}:{}-{} is already covered",
                                    waiver.id, waiver.file, waiver.line_start, waiver.line_end
                                ));
                            }
                            return Err(format!(
                                "waiver '{}': target mcdc_condition at {}:{}-{} not found in llvm-cov export",
                                waiver.id, waiver.file, waiver.line_start, waiver.line_end
                            ));
                        }
                        if uncovered.len() > 1 {
                            return Err(format!(
                                "waiver '{}': ambiguous mcdc_condition at {}:{}-{} matched {} uncovered conditions (specify 'condition_index')",
                                waiver.id,
                                waiver.file,
                                waiver.line_start,
                                waiver.line_end,
                                uncovered.len()
                            ));
                        }
                        uncovered[0]
                    }
                };
                let key = (file_idx, rec_idx, cond_idx);
                if let Some(existing) = claimed_mcdc.insert(key, waiver.id.clone()) {
                    return Err(format!(
                        "waiver '{}': mcdc_condition at {}:{}-{} (condition_index={cond_idx}) already waived by '{}'",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end, existing
                    ));
                }
                waived_counts.mcdc_conditions = waived_counts.mcdc_conditions.saturating_add(1);
                1u64
            }
            WaiverKind::Branch => {
                let mut uncovered = Vec::new();
                let mut covered = Vec::new();
                let mut flat_idx = 0usize;
                for (br_idx, br) in file.branches.iter().enumerate() {
                    if !spans_overlap(
                        br.line_start,
                        br.line_end,
                        waiver.line_start,
                        waiver.line_end,
                    ) {
                        continue;
                    }
                    for (outcome, is_covered) in
                        [(0usize, br.true_covered), (1usize, br.false_covered)]
                    {
                        let current_flat = flat_idx;
                        flat_idx += 1;
                        if let Some(target_idx) = waiver.condition_index
                            && current_flat != target_idx
                        {
                            continue;
                        }
                        if is_covered {
                            covered.push((br_idx, outcome));
                        } else {
                            uncovered.push((br_idx, outcome));
                        }
                    }
                }
                if uncovered.is_empty() {
                    if !covered.is_empty() {
                        return Err(format!(
                            "waiver '{}': target branch at {}:{}-{} is already covered",
                            waiver.id, waiver.file, waiver.line_start, waiver.line_end
                        ));
                    }
                    return Err(format!(
                        "waiver '{}': target branch at {}:{}-{} not found in llvm-cov export",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end
                    ));
                }
                if uncovered.len() > 1 {
                    return Err(format!(
                        "waiver '{}': ambiguous branch at {}:{}-{} matched {} uncovered outcomes (specify 'condition_index')",
                        waiver.id,
                        waiver.file,
                        waiver.line_start,
                        waiver.line_end,
                        uncovered.len()
                    ));
                }
                let (br_idx, outcome) = uncovered[0];
                let key = (file_idx, br_idx, outcome);
                if let Some(existing) = claimed_branch.insert(key, waiver.id.clone()) {
                    return Err(format!(
                        "waiver '{}': branch at {}:{}-{} already waived by '{}'",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end, existing
                    ));
                }
                waived_counts.branches = waived_counts.branches.saturating_add(1);
                1u64
            }
            WaiverKind::Line => {
                let mut uncovered_lines = Vec::new();
                let mut covered_lines = Vec::new();
                for (&line_no, &hits) in &file.line_hits {
                    if line_no >= waiver.line_start && line_no <= waiver.line_end {
                        if hits == 0 {
                            uncovered_lines.push(line_no);
                        } else {
                            covered_lines.push(line_no);
                        }
                    }
                }
                if uncovered_lines.is_empty() {
                    if !covered_lines.is_empty() {
                        return Err(format!(
                            "waiver '{}': target line(s) at {}:{}-{} already covered",
                            waiver.id, waiver.file, waiver.line_start, waiver.line_end
                        ));
                    }
                    return Err(format!(
                        "waiver '{}': target line(s) at {}:{}-{} not found in llvm-cov export",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end
                    ));
                }
                if !covered_lines.is_empty() {
                    let covered_list: Vec<String> =
                        covered_lines.iter().map(u64::to_string).collect();
                    return Err(format!(
                        "waiver '{}': line span {}:{}-{} includes already-covered line(s) ({}); narrow the span to uncovered lines only",
                        waiver.id,
                        waiver.file,
                        waiver.line_start,
                        waiver.line_end,
                        covered_list.join(", ")
                    ));
                }
                let (Some(&actual_start), Some(&actual_end)) =
                    (uncovered_lines.first(), uncovered_lines.last())
                else {
                    return Err(format!(
                        "waiver '{}': target line(s) at {}:{}-{} not found in llvm-cov export",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end
                    ));
                };
                if waiver.line_start != actual_start || waiver.line_end != actual_end {
                    return Err(format!(
                        "waiver '{}': line span {}:{}-{} must tightly bound uncovered executable lines (expected {actual_start}..={actual_end})",
                        waiver.id, waiver.file, waiver.line_start, waiver.line_end
                    ));
                }
                for &line_no in &uncovered_lines {
                    let key = (file_idx, line_no);
                    if let Some(existing) = claimed_line.insert(key, waiver.id.clone()) {
                        return Err(format!(
                            "waiver '{}': line {}:{} already waived by '{}'",
                            waiver.id, waiver.file, line_no, existing
                        ));
                    }
                }
                let credited = uncovered_lines.len() as u64;
                waived_counts.lines = waived_counts.lines.saturating_add(credited);
                credited
            }
        };

        matched_entries.push(MatchedWaiver {
            waiver: waiver.clone(),
            matched_file: file.raw_filename.clone(),
            source_anchor_status: anchor_status,
            credited_items,
        });
    }

    let adjusted_summary = CoverageSummary {
        region_pct: raw_summary.region_pct,
        function_pct: raw_summary.function_pct,
        line_pct: compute_adjusted_pct(
            "line",
            raw_summary.line_pct,
            index.line_covered,
            index.line_total,
            waived_counts.lines,
        )?,
        branch_pct: compute_adjusted_pct(
            "branch",
            raw_summary.branch_pct,
            index.branch_covered,
            index.branch_total,
            waived_counts.branches,
        )?,
        mcdc_pct: compute_adjusted_pct(
            "mcdc",
            raw_summary.mcdc_pct,
            index.mcdc_covered,
            index.mcdc_total,
            waived_counts.mcdc_conditions,
        )?,
    };

    Ok((
        adjusted_summary,
        WaiverReport {
            manifest_files: manifest_files.to_vec(),
            waived_counts,
            entries: matched_entries,
        },
    ))
}

fn push_indent(out: &mut String, spaces: usize) {
    for _ in 0..spaces {
        out.push(' ');
    }
}

fn render_matched_waiver_json(entry: &MatchedWaiver, indent: usize) -> String {
    let mut out = String::new();
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    let cond_str = match entry.waiver.condition_index {
        Some(idx) => idx.to_string(),
        None => "null".to_string(),
    };
    let anchor_str = match &entry.waiver.source_anchor {
        Some(a) => escape_json_string(a),
        None => "null".to_string(),
    };
    out.push_str("{\n");
    out.push_str(&format!(
        "{inner}\"id\": {},\n",
        escape_json_string(&entry.waiver.id)
    ));
    out.push_str(&format!(
        "{inner}\"file\": {},\n",
        escape_json_string(&entry.waiver.file)
    ));
    out.push_str(&format!(
        "{inner}\"matched_file\": {},\n",
        escape_json_string(&entry.matched_file)
    ));
    out.push_str(&format!(
        "{inner}\"line_start\": {},\n",
        entry.waiver.line_start
    ));
    out.push_str(&format!(
        "{inner}\"line_end\": {},\n",
        entry.waiver.line_end
    ));
    out.push_str(&format!(
        "{inner}\"kind\": {},\n",
        escape_json_string(entry.waiver.kind.as_str())
    ));
    out.push_str(&format!("{inner}\"condition_index\": {cond_str},\n"));
    out.push_str(&format!("{inner}\"source_anchor\": {anchor_str},\n"));
    out.push_str(&format!(
        "{inner}\"source_anchor_status\": {},\n",
        escape_json_string(entry.source_anchor_status.as_str())
    ));
    out.push_str(&format!(
        "{inner}\"category\": {},\n",
        escape_json_string(&entry.waiver.category)
    ));
    out.push_str(&format!(
        "{inner}\"rationale\": {},\n",
        escape_json_string(&entry.waiver.rationale)
    ));
    out.push_str(&format!(
        "{inner}\"author\": {},\n",
        escape_json_string(&entry.waiver.author)
    ));
    out.push_str(&format!(
        "{inner}\"reviewer\": {},\n",
        escape_json_string(&entry.waiver.reviewer)
    ));
    let expires_str = match &entry.waiver.expires_on {
        Some(e) => escape_json_string(e),
        None => "null".to_string(),
    };
    out.push_str(&format!(
        "{inner}\"approval_date\": {},\n",
        escape_json_string(&entry.waiver.approval_date)
    ));
    out.push_str(&format!("{inner}\"expires_on\": {expires_str},\n"));
    out.push_str(&format!(
        "{inner}\"credited_items\": {}\n",
        entry.credited_items
    ));
    out.push_str(&format!("{pad}}}"));
    out
}

/// Render a [`WaiverReport`] JSON object block for embedding inside `audit-manifest.json`
/// and `CoverageReport` JSON output.
pub(crate) fn render_waiver_report_json_object(waivers: &WaiverReport, indent: usize) -> String {
    let manifest_files_json: Vec<String> = waivers
        .manifest_files
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();

    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 2);
    let counts_inner = " ".repeat(indent + 4);

    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!(
        "{inner}\"manifest_files\": [{}],\n",
        manifest_files_json.join(", ")
    ));
    out.push_str(&format!(
        "{inner}\"total_waivers\": {},\n",
        waivers.entries.len()
    ));
    out.push_str(&format!("{inner}\"waived_counts\": {{\n"));
    out.push_str(&format!(
        "{counts_inner}\"mcdc_conditions\": {},\n",
        waivers.waived_counts.mcdc_conditions
    ));
    out.push_str(&format!(
        "{counts_inner}\"branches\": {},\n",
        waivers.waived_counts.branches
    ));
    out.push_str(&format!(
        "{counts_inner}\"lines\": {}\n",
        waivers.waived_counts.lines
    ));
    out.push_str(&format!("{inner}}},\n"));

    if waivers.entries.is_empty() {
        out.push_str(&format!("{inner}\"entries\": []\n"));
    } else {
        out.push_str(&format!("{inner}\"entries\": [\n"));
        for (idx, entry) in waivers.entries.iter().enumerate() {
            push_indent(&mut out, indent + 4);
            out.push_str(&render_matched_waiver_json(entry, indent + 4));
            if idx + 1 < waivers.entries.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str(&format!("{inner}]\n"));
    }
    out.push_str(&format!("{pad}}}"));
    out
}

/// Render the standalone `waiver-register.json` artifact for `--audit-bundle`.
pub fn render_waiver_register_json(
    target: &str,
    raw_summary: &CoverageSummary,
    adjusted_summary: &CoverageSummary,
    waivers: &WaiverReport,
) -> String {
    let manifest_files_json: Vec<String> = waivers
        .manifest_files
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();

    let mut entries_block = String::new();
    if waivers.entries.is_empty() {
        entries_block.push_str("[]");
    } else {
        entries_block.push_str("[\n");
        for (idx, entry) in waivers.entries.iter().enumerate() {
            push_indent(&mut entries_block, 4);
            entries_block.push_str(&render_matched_waiver_json(entry, 4));
            if idx + 1 < waivers.entries.len() {
                entries_block.push(',');
            }
            entries_block.push('\n');
        }
        entries_block.push_str("  ]");
    }

    format!(
        "{{\n\
  \"schema_version\": 1,\n\
  \"tool\": \"cargo-rustauto-cov\",\n\
  \"target\": {},\n\
  \"raw_coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"adjusted_coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"manifest_files\": [{}],\n\
  \"total_waivers\": {},\n\
  \"waived_counts\": {{\n\
    \"mcdc_conditions\": {},\n\
    \"branches\": {},\n\
    \"lines\": {}\n\
  }},\n\
  \"waivers\": {}\n\
}}\n",
        escape_json_string(target),
        fmt_opt_f64(raw_summary.region_pct),
        fmt_opt_f64(raw_summary.function_pct),
        fmt_opt_f64(raw_summary.line_pct),
        fmt_opt_f64(raw_summary.branch_pct),
        fmt_opt_f64(raw_summary.mcdc_pct),
        fmt_opt_f64(adjusted_summary.region_pct),
        fmt_opt_f64(adjusted_summary.function_pct),
        fmt_opt_f64(adjusted_summary.line_pct),
        fmt_opt_f64(adjusted_summary.branch_pct),
        fmt_opt_f64(adjusted_summary.mcdc_pct),
        manifest_files_json.join(", "),
        waivers.entries.len(),
        waivers.waived_counts.mcdc_conditions,
        waivers.waived_counts.branches,
        waivers.waived_counts.lines,
        entries_block,
    )
}
