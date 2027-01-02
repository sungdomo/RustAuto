use rustauto_elf::memory::{SectionPlacement, SymbolKind, SymbolPlacement, parse_ld_size_literal};
use rustauto_elf::{
    Architecture, MemoryRegion, MemoryUsageReport, PlacementKind, RegionUsage, UnmappedSection,
    demangle_or_raw, demangle_symbol, extract_crate_name, parse_linker_script_memory,
};
use rustauto_targets::json::{JsonValue, parse_json};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub mod map_report;
pub use map_report::{
    ArchiveMemberUsage, GcSummary, MapAnalysisOptions, MapAnalysisReport, MapRegionUsage,
    MapSectionAttribution, MapSymbolUsage, analyze_lld_map, evaluate_map_budgets, render_map_csv,
    render_map_json, render_map_table, render_overflow_csv, render_overflow_json,
    render_overflow_table,
};

const EMBEDDED_TARGETS_JSON: &str = include_str!("../../../bsp/common/ld/targets.json");
const EMBEDDED_RH850_MEMORY_X: &str = include_str!("../../../bsp/rh850-u2x/memory.x");

/// Maximum usage and growth constraints for a single memory region.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegionBudget {
    pub max_bytes: Option<u64>,
    pub max_percent: Option<f64>,
    pub max_delta_bytes: Option<u64>,
    pub max_delta_percent: Option<f64>,
}

/// Complete budget policy loaded from `--budget` JSON and/or `--max-usage` CLI flags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BudgetConfig {
    pub regions: BTreeMap<String, RegionBudget>,
    pub fail_on_unmapped: bool,
}

/// A single budget violation discovered during evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetViolation {
    pub region: String,
    pub message: String,
}

/// Result of evaluating a [`MemoryUsageReport`] against a [`BudgetConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetEvaluation {
    pub passed: bool,
    pub violations: Vec<BudgetViolation>,
}

/// Parse a CLI `--max-usage <REGION>:<BYTES|PCT>` specification.
///
/// Examples:
/// - `PFLASH0:80%`
/// - `PFLASH0:85.5%`
/// - `DSPR0:64K`
/// - `LOCAL_RAM:32768`
pub fn parse_max_usage_spec(spec: &str) -> Result<(String, RegionBudget), String> {
    let Some((raw_region, raw_limit)) = spec.split_once(':') else {
        return Err(format!(
            "invalid --max-usage value '{spec}': expected '<REGION>:<BYTES|PCT>'"
        ));
    };
    let region = raw_region.trim();
    if region.is_empty() {
        return Err(format!(
            "invalid --max-usage value '{spec}': region name cannot be empty"
        ));
    }
    let limit = parse_limit_str(raw_limit.trim(), spec)?;
    Ok((region.to_string(), limit))
}

fn parse_limit_str(raw: &str, context: &str) -> Result<RegionBudget, String> {
    if raw.is_empty() {
        return Err(format!(
            "invalid budget limit in '{context}': limit cannot be empty"
        ));
    }
    if let Some(pct_str) = raw.strip_suffix('%') {
        let pct: f64 = pct_str.trim().parse().map_err(|_| {
            format!("invalid percentage '{raw}' in '{context}': expected finite number")
        })?;
        if !pct.is_finite() || !(0.0..=100.0).contains(&pct) {
            return Err(format!(
                "invalid percentage '{raw}' in '{context}': expected value in 0..=100"
            ));
        }
        Ok(RegionBudget {
            max_bytes: None,
            max_percent: Some(pct),
            max_delta_bytes: None,
            max_delta_percent: None,
        })
    } else {
        let bytes = parse_ld_size_literal(raw)
            .map_err(|e| format!("invalid byte limit '{raw}' in '{context}': {e}"))?;
        Ok(RegionBudget {
            max_bytes: Some(bytes),
            max_percent: None,
            max_delta_bytes: None,
            max_delta_percent: None,
        })
    }
}

/// Parse a CLI `--max-delta <REGION>:<BYTES|PCT>` specification.
///
/// Examples:
/// - `PFLASH0:4K`
/// - `PFLASH0:+4096`
/// - `DSPR0:5%`
/// - `DSPR0:+2.5%`
pub fn parse_max_delta_spec(spec: &str) -> Result<(String, RegionBudget), String> {
    let Some((raw_region, raw_limit)) = spec.split_once(':') else {
        return Err(format!(
            "invalid --max-delta value '{spec}': expected '<REGION>:<BYTES|PCT>'"
        ));
    };
    let region = raw_region.trim();
    if region.is_empty() {
        return Err(format!(
            "invalid --max-delta value '{spec}': region name cannot be empty"
        ));
    }
    let trimmed = raw_limit.trim();
    let trimmed = trimmed.strip_prefix('+').unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        return Err(format!(
            "invalid --max-delta value '{spec}': delta limit cannot be empty"
        ));
    }
    if let Some(pct_str) = trimmed.strip_suffix('%') {
        let pct: f64 = pct_str.trim().parse().map_err(|_| {
            format!("invalid delta percentage '{raw_limit}' in '{spec}': expected finite number")
        })?;
        if !pct.is_finite() || pct < 0.0 {
            return Err(format!(
                "invalid delta percentage '{raw_limit}' in '{spec}': expected non-negative finite number"
            ));
        }
        Ok((
            region.to_string(),
            RegionBudget {
                max_bytes: None,
                max_percent: None,
                max_delta_bytes: None,
                max_delta_percent: Some(pct),
            },
        ))
    } else {
        let bytes = parse_ld_size_literal(trimmed)
            .map_err(|e| format!("invalid delta byte limit '{raw_limit}' in '{spec}': {e}"))?;
        Ok((
            region.to_string(),
            RegionBudget {
                max_bytes: None,
                max_percent: None,
                max_delta_bytes: Some(bytes),
                max_delta_percent: None,
            },
        ))
    }
}

/// Merge a [`RegionBudget`] override into `config` for `region`.
pub fn merge_region_budget(config: &mut BudgetConfig, region: String, incoming: RegionBudget) {
    let entry = config.regions.entry(region).or_default();
    if incoming.max_bytes.is_some() {
        entry.max_bytes = incoming.max_bytes;
    }
    if incoming.max_percent.is_some() {
        entry.max_percent = incoming.max_percent;
    }
    if incoming.max_delta_bytes.is_some() {
        entry.max_delta_bytes = incoming.max_delta_bytes;
    }
    if incoming.max_delta_percent.is_some() {
        entry.max_delta_percent = incoming.max_delta_percent;
    }
}

/// Parse a JSON budget manifest (`--budget <file.json>`).
///
/// Supported schema:
/// ```json
/// {
///   "regions": {
///     "PFLASH0": { "max_bytes": 2097152, "max_percent": 80.0 },
///     "DSPR0": "75%",
///     "PSPR0": 32768
///   },
///   "fail_on_unmapped": false
/// }
/// ```
pub fn parse_budget_json(raw: &str) -> Result<BudgetConfig, String> {
    let root = parse_json(raw)?;
    let Some(obj) = root.as_object() else {
        return Err(format!(
            "budget JSON root must be an object, got {}",
            root.type_name()
        ));
    };

    let mut cfg = BudgetConfig::default();

    for (key, val) in obj {
        match key.as_str() {
            "regions" => {
                let Some(regions_obj) = val.as_object() else {
                    return Err(format!(
                        "'regions' must be an object, got {}",
                        val.type_name()
                    ));
                };
                for (region_name, spec_val) in regions_obj {
                    if region_name.trim().is_empty() {
                        return Err("region name in 'regions' cannot be empty".to_string());
                    }
                    let budget = parse_json_region_budget(region_name, spec_val)?;
                    merge_region_budget(&mut cfg, region_name.clone(), budget);
                }
            }
            "fail_on_unmapped" => {
                let Some(flag) = val.as_bool() else {
                    return Err(format!(
                        "'fail_on_unmapped' must be a boolean, got {}",
                        val.type_name()
                    ));
                };
                cfg.fail_on_unmapped = flag;
            }
            other => {
                return Err(format!(
                    "unknown top-level key '{other}' in budget JSON (expected 'regions' or 'fail_on_unmapped')"
                ));
            }
        }
    }

    Ok(cfg)
}

fn parse_json_region_budget(region: &str, val: &JsonValue) -> Result<RegionBudget, String> {
    match val {
        JsonValue::Number(n) => {
            let bytes = u64::try_from(*n).map_err(|_| {
                format!("region '{region}' byte budget must be a non-negative integer, got {n}")
            })?;
            Ok(RegionBudget {
                max_bytes: Some(bytes),
                max_percent: None,
                max_delta_bytes: None,
                max_delta_percent: None,
            })
        }
        JsonValue::String(s) => parse_limit_str(s.trim(), region),
        JsonValue::Object(map) => {
            let mut max_bytes: Option<u64> = None;
            let mut max_percent: Option<f64> = None;
            let mut max_delta_bytes: Option<u64> = None;
            let mut max_delta_percent: Option<f64> = None;
            for (k, v) in map {
                match k.as_str() {
                    "max_bytes" => match v {
                        JsonValue::Null => max_bytes = None,
                        JsonValue::Number(n) => {
                            let b = u64::try_from(*n).map_err(|_| {
                                format!("region '{region}'.max_bytes must be non-negative, got {n}")
                            })?;
                            max_bytes = Some(b);
                        }
                        JsonValue::String(s) => {
                            let b = parse_ld_size_literal(s).map_err(|e| {
                                format!("region '{region}'.max_bytes invalid '{s}': {e}")
                            })?;
                            max_bytes = Some(b);
                        }
                        other => {
                            return Err(format!(
                                "region '{region}'.max_bytes must be an integer or size string, got {}",
                                other.type_name()
                            ));
                        }
                    },
                    "max_percent" => match v {
                        JsonValue::Null => max_percent = None,
                        _ => {
                            let Some(pct) = v.as_f64() else {
                                return Err(format!(
                                    "region '{region}'.max_percent must be a number, got {}",
                                    v.type_name()
                                ));
                            };
                            if !pct.is_finite() || !(0.0..=100.0).contains(&pct) {
                                return Err(format!(
                                    "region '{region}'.max_percent must be in 0..=100, got {pct}"
                                ));
                            }
                            max_percent = Some(pct);
                        }
                    },
                    "max_delta_bytes" => match v {
                        JsonValue::Null => max_delta_bytes = None,
                        JsonValue::Number(n) => {
                            let b = u64::try_from(*n).map_err(|_| {
                                format!(
                                    "region '{region}'.max_delta_bytes must be non-negative, got {n}"
                                )
                            })?;
                            max_delta_bytes = Some(b);
                        }
                        JsonValue::String(s) => {
                            let trimmed = s.trim();
                            let trimmed = trimmed.strip_prefix('+').unwrap_or(trimmed).trim();
                            let b = parse_ld_size_literal(trimmed).map_err(|e| {
                                format!("region '{region}'.max_delta_bytes invalid '{s}': {e}")
                            })?;
                            max_delta_bytes = Some(b);
                        }
                        other => {
                            return Err(format!(
                                "region '{region}'.max_delta_bytes must be an integer or size string, got {}",
                                other.type_name()
                            ));
                        }
                    },
                    "max_delta_percent" => match v {
                        JsonValue::Null => max_delta_percent = None,
                        _ => {
                            let Some(pct) = v.as_f64() else {
                                return Err(format!(
                                    "region '{region}'.max_delta_percent must be a number, got {}",
                                    v.type_name()
                                ));
                            };
                            if !pct.is_finite() || pct < 0.0 {
                                return Err(format!(
                                    "region '{region}'.max_delta_percent must be a non-negative finite number, got {pct}"
                                ));
                            }
                            max_delta_percent = Some(pct);
                        }
                    },
                    other => {
                        return Err(format!(
                            "unknown key '{other}' for region '{region}' (expected 'max_bytes', 'max_percent', 'max_delta_bytes', or 'max_delta_percent')"
                        ));
                    }
                }
            }
            if max_bytes.is_none()
                && max_percent.is_none()
                && max_delta_bytes.is_none()
                && max_delta_percent.is_none()
            {
                return Err(format!(
                    "region '{region}' budget object must specify at least one of 'max_bytes', 'max_percent', 'max_delta_bytes', or 'max_delta_percent'"
                ));
            }
            Ok(RegionBudget {
                max_bytes,
                max_percent,
                max_delta_bytes,
                max_delta_percent,
            })
        }
        other => Err(format!(
            "region '{region}' budget must be an integer, string, or object, got {}",
            other.type_name()
        )),
    }
}

/// Evaluate static usage budgets (`max_bytes`, `max_percent`, `fail_on_unmapped`)
/// against `report`, naming every violating or unknown region.
fn evaluate_static_budgets(report: &MemoryUsageReport, budget: &BudgetConfig) -> BudgetEvaluation {
    let mut violations = Vec::new();

    if budget.fail_on_unmapped && !report.unmapped_sections.is_empty() {
        let names: Vec<&str> = report
            .unmapped_sections
            .iter()
            .map(|u| u.name.as_str())
            .collect();
        violations.push(BudgetViolation {
            region: "<unmapped>".to_string(),
            message: format!(
                "unmapped SHF_ALLOC sections detected ({}): {}",
                names.len(),
                names.join(", ")
            ),
        });
    }

    for (region_name, limit) in &budget.regions {
        let Some(usage) = report
            .regions
            .iter()
            .find(|r| r.region.name == *region_name)
        else {
            violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "budget references unknown memory region '{region_name}' (not defined in linker script)"
                ),
            });
            continue;
        };

        if let Some(max_bytes) = limit.max_bytes
            && usage.used_bytes > max_bytes
        {
            violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "region '{region_name}' exceeds byte budget: {} B > {} B ({:.2}% of {} B)",
                    usage.used_bytes, max_bytes, usage.used_percent, usage.region.length
                ),
            });
        }

        if let Some(max_pct) = limit.max_percent
            && usage.used_percent > max_pct + 1e-9
        {
            violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "region '{region_name}' exceeds percentage budget: {:.2}% > {:.2}% ({} B / {} B)",
                    usage.used_percent, max_pct, usage.used_bytes, usage.region.length
                ),
            });
        }
    }

    BudgetEvaluation {
        passed: violations.is_empty(),
        violations,
    }
}

/// Evaluate `report` against `budget` in single-ELF mode (without a baseline),
/// failing closed if any region specifies `max_delta_bytes` or `max_delta_percent`.
pub fn evaluate_budgets(report: &MemoryUsageReport, budget: &BudgetConfig) -> BudgetEvaluation {
    let mut eval = evaluate_static_budgets(report, budget);

    for (region_name, limit) in &budget.regions {
        let mut delta_keys = Vec::new();
        if limit.max_delta_bytes.is_some() {
            delta_keys.push("max_delta_bytes");
        }
        if limit.max_delta_percent.is_some() {
            delta_keys.push("max_delta_percent");
        }
        if !delta_keys.is_empty() {
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "region '{region_name}' defines {} without a baseline; supply --baseline <path> or use 'diff <old> <new>'",
                    delta_keys.join(" and ")
                ),
            });
        }
    }

    eval.passed = eval.violations.is_empty();
    eval
}

/// Resolve board profile `MEMORY` regions by explicit profile name without
/// needing an ELF32 binary to infer architecture.
pub fn load_profile_regions_by_name(
    profile: &str,
    targets_json_raw: Option<&str>,
) -> Result<(String, Vec<MemoryRegion>), String> {
    load_profile_regions(Some(profile), Architecture::TriCore, targets_json_raw)
}

/// Resolve board profile `MEMORY` regions from `bsp/common/ld/targets.json`
/// (with embedded `targets.json` and `bsp/rh850-u2x/memory.x` fallback).
pub fn load_profile_regions(
    profile: Option<&str>,
    arch: Architecture,
    targets_json_raw: Option<&str>,
) -> Result<(String, Vec<MemoryRegion>), String> {
    let resolved_name = match profile {
        Some(p) => p.trim(),
        None => match arch {
            Architecture::TriCore => "tricore-tc3xx",
            Architecture::Rh850 => "rh850-u2x",
        },
    };

    if resolved_name.eq_ignore_ascii_case("rh850-u2x") || resolved_name == "bsp/rh850-u2x/memory.x"
    {
        let regions = parse_linker_script_memory(EMBEDDED_RH850_MEMORY_X)?;
        return Ok(("rh850-u2x".to_string(), regions));
    }

    let raw_json = targets_json_raw.unwrap_or(EMBEDDED_TARGETS_JSON);
    let parsed = parse_json(raw_json).map_err(|e| format!("failed to parse targets.json: {e}"))?;
    let targets = parsed
        .as_object()
        .and_then(|o| o.get("targets"))
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "targets.json missing 'targets' array".to_string())?;

    let target_output = match resolved_name {
        "tricore-tc3xx" => "bsp/tricore-tc3xx/memory.x",
        "tricore-tc4xx" => "bsp/tricore-tc4xx/memory.x",
        "tricore-tc3xx-illd" => "bsp/tricore-tc3xx/aurix-tc3xx-illd.ld",
        "tricore-tc4xx-illd" => "bsp/tricore-tc4xx/aurix-tc4dx-illd.ld",
        "tricore-tc4xx-ram-hil" => "bsp/tricore-tc4xx/ram-hil.x",
        "tricore-tc4xx-ram-hil-std" => "bsp/tricore-tc4xx/ram-hil-std.x",
        other => other,
    };

    for entry in targets {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let Some(output) = obj.get("output").and_then(JsonValue::as_str) else {
            continue;
        };
        if output != target_output {
            continue;
        }
        let Some(groups) = obj.get("memory_groups").and_then(JsonValue::as_array) else {
            return Err(format!(
                "profile '{resolved_name}' ({output}) in targets.json does not define 'memory_groups'"
            ));
        };
        let mut regions = Vec::new();
        for group in groups {
            let Some(rows) = group.as_array() else {
                continue;
            };
            for row in rows {
                let Some(cols) = row.as_array() else {
                    continue;
                };
                if cols.len() < 4 {
                    return Err(format!(
                        "malformed memory_groups row in targets.json for '{output}'"
                    ));
                }
                let name = cols[0].as_str().ok_or_else(|| {
                    format!("non-string region name in targets.json for '{output}'")
                })?;
                let attrs_raw = cols[1].as_str().ok_or_else(|| {
                    format!("non-string region attrs in targets.json for '{output}'")
                })?;
                let origin_s = cols[2]
                    .as_str()
                    .ok_or_else(|| format!("non-string origin in targets.json for '{output}'"))?;
                let length_s = cols[3]
                    .as_str()
                    .ok_or_else(|| format!("non-string length in targets.json for '{output}'"))?;

                let attributes = attrs_raw
                    .trim()
                    .trim_start_matches('(')
                    .trim_end_matches(')')
                    .to_string();
                let origin = parse_ld_size_literal(origin_s)?;
                let length = parse_ld_size_literal(length_s)?;
                regions.push(MemoryRegion {
                    name: name.to_string(),
                    origin,
                    length,
                    attributes,
                });
            }
        }
        if regions.is_empty() {
            return Err(format!(
                "profile '{resolved_name}' ({output}) defines zero memory regions"
            ));
        }
        return Ok((resolved_name.to_string(), regions));
    }

    Err(format!(
        "unknown board profile '{resolved_name}' (supported: tricore-tc3xx, tricore-tc4xx, tricore-tc3xx-illd, tricore-tc4xx-illd, tricore-tc4xx-ram-hil, tricore-tc4xx-ram-hil-std, rh850-u2x)"
    ))
}

fn arch_str(arch: Architecture) -> &'static str {
    match arch {
        Architecture::TriCore => "tricore",
        Architecture::Rh850 => "rh850",
    }
}

fn round_pct_2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

fn format_signed_bytes_i128(delta: i128) -> String {
    if delta > 0 {
        format!("+{delta}")
    } else {
        format!("{delta}")
    }
}

fn format_signed_bytes(delta: i64) -> String {
    format_signed_bytes_i128(i128::from(delta))
}

fn signed_byte_delta(old_bytes: u64, new_bytes: u64) -> i128 {
    i128::from(new_bytes) - i128::from(old_bytes)
}

fn format_signed_pct(delta: f64) -> String {
    if delta > 0.0 {
        format!("+{delta:.2}%")
    } else {
        format!("{delta:.2}%")
    }
}

/// Label for symbols without a resolved crate or source file.
pub const UNKNOWN_GROUP_LABEL: &str = "<unknown>";
/// Label for region bytes not covered by any `.symtab` symbol (e.g. padding, unattributed sections, or stripped binaries).
pub const UNATTRIBUTED_GROUP_LABEL: &str = "<unattributed>";

/// Grouping mode for `rustauto-size` reports (`--group-by`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GroupBy {
    #[default]
    Region,
    Crate,
    File,
}

impl GroupBy {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "region" => Ok(Self::Region),
            "crate" => Ok(Self::Crate),
            "file" => Ok(Self::File),
            other => Err(format!(
                "invalid --group-by value '{other}': expected 'region', 'crate', or 'file'"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Crate => "crate",
            Self::File => "file",
        }
    }

    fn column_header(self) -> &'static str {
        match self {
            Self::Region => "Region",
            Self::Crate => "Crate",
            Self::File => "File",
        }
    }
}

/// Aggregated byte usage for a single crate or compile-unit file group.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupedUsage {
    pub name: String,
    pub used_bytes: u64,
    pub symbol_count: usize,
    pub share_percent: f64,
}

/// Aggregated byte delta for a single crate or compile-unit file group.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupDiff {
    pub name: String,
    pub old_bytes: u64,
    pub new_bytes: u64,
    pub delta_bytes: i64,
    pub growth_percent: Option<f64>,
    pub status: DiffStatus,
}

/// Rendering options shared by single-ELF and diff reporters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
    pub show_sections: bool,
    pub show_symbols: bool,
    pub demangle: bool,
    pub group_by: GroupBy,
    pub top: Option<usize>,
    pub regions: Vec<String>,
    pub warnings: Vec<String>,
}

impl RenderOptions {
    fn matches_region(&self, region_name: &str) -> bool {
        self.regions.is_empty() || self.regions.iter().any(|r| r == region_name)
    }
}

/// Validate that every requested `--region` filter exists in `available_regions`.
/// Returns an error naming unknown region(s) and listing all available regions.
pub fn validate_region_filters(
    requested: &[String],
    available_regions: &[&str],
) -> Result<(), String> {
    let mut unknown = Vec::new();
    for req in requested {
        if !available_regions.contains(&req.as_str()) && !unknown.contains(req) {
            unknown.push(req.clone());
        }
    }
    if !unknown.is_empty() {
        return Err(format!(
            "unknown --region filter(s): {} (available regions: {})",
            unknown.join(", "),
            available_regions.join(", ")
        ));
    }
    Ok(())
}

fn parse_hex_or_u64(val: &JsonValue, field: &str) -> Result<u64, String> {
    match val {
        JsonValue::Number(n) => {
            u64::try_from(*n).map_err(|_| format!("'{field}' must be non-negative, got {n}"))
        }
        JsonValue::String(s) => parse_ld_size_literal(s)
            .map_err(|e| format!("invalid address/size '{s}' for '{field}': {e}")),
        other => Err(format!(
            "'{field}' must be a hex string or integer, got {}",
            other.type_name()
        )),
    }
}

fn parse_placement_kind(s: &str) -> Result<PlacementKind, String> {
    match s.to_ascii_uppercase().as_str() {
        "VMA" => Ok(PlacementKind::Vma),
        "LMA" => Ok(PlacementKind::Lma),
        other => Err(format!(
            "invalid placement '{other}' (expected 'VMA' or 'LMA')"
        )),
    }
}

fn parse_symbol_kind(s: &str) -> Result<SymbolKind, String> {
    match s.to_ascii_uppercase().as_str() {
        "FUNC" => Ok(SymbolKind::Func),
        "OBJECT" => Ok(SymbolKind::Object),
        other => Err(format!(
            "invalid symbol kind '{other}' (expected 'FUNC' or 'OBJECT')"
        )),
    }
}

/// Parse a prior `rustauto-size --json` report snapshot into a [`MemoryUsageReport`]
/// for baseline diffing.
pub fn parse_size_report_json(raw: &str) -> Result<MemoryUsageReport, String> {
    let root = parse_json(raw)?;
    let Some(obj) = root.as_object() else {
        return Err(format!(
            "baseline JSON root must be an object, got {}",
            root.type_name()
        ));
    };

    if let Some(tool) = obj.get("tool").and_then(JsonValue::as_str)
        && tool != "rustauto-size"
    {
        return Err(format!(
            "baseline JSON has unexpected tool '{tool}' (expected 'rustauto-size')"
        ));
    }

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
                    "baseline JSON is a partial snapshot (filtered by --region or truncated by --top) and cannot be used as a diff baseline; regenerate an unfiltered snapshot without --region or --top"
                        .to_string(),
                );
            }
        }
    }

    let arch_s = obj
        .get("arch")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "baseline JSON missing string field 'arch'".to_string())?;
    let arch = match arch_s {
        "tricore" => Architecture::TriCore,
        "rh850" => Architecture::Rh850,
        other => {
            return Err(format!(
                "baseline JSON has unsupported arch '{other}' (expected 'tricore' or 'rh850')"
            ));
        }
    };

    let entry = match obj.get("entry") {
        Some(v) => u32::try_from(parse_hex_or_u64(v, "entry")?)
            .map_err(|_| "baseline JSON 'entry' exceeds 32-bit range".to_string())?,
        None => 0,
    };

    let regions_arr = obj
        .get("regions")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "baseline JSON missing array field 'regions'".to_string())?;

    let mut saw_symbols_field = false;
    let mut regions = Vec::with_capacity(regions_arr.len());
    for entry_val in regions_arr {
        let Some(ro) = entry_val.as_object() else {
            return Err("baseline JSON 'regions' entry must be an object".to_string());
        };
        let name = ro
            .get("name")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| "baseline JSON region missing 'name'".to_string())?
            .to_string();
        let attributes = ro
            .get("attributes")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();
        let origin = match ro.get("origin") {
            Some(v) => parse_hex_or_u64(v, "origin")?,
            None => 0,
        };
        let total_bytes = ro
            .get("total_bytes")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| format!("baseline JSON region '{name}' missing 'total_bytes'"))?;
        let used_bytes = ro
            .get("used_bytes")
            .and_then(JsonValue::as_u64)
            .ok_or_else(|| format!("baseline JSON region '{name}' missing 'used_bytes'"))?;
        let free_bytes = ro
            .get("free_bytes")
            .and_then(JsonValue::as_u64)
            .unwrap_or_else(|| total_bytes.saturating_sub(used_bytes));
        let overflow_bytes = ro
            .get("overflow_bytes")
            .and_then(JsonValue::as_u64)
            .unwrap_or_else(|| used_bytes.saturating_sub(total_bytes));
        let used_percent = ro
            .get("used_percent")
            .and_then(JsonValue::as_f64)
            .unwrap_or(if total_bytes > 0 {
                (used_bytes as f64 / total_bytes as f64) * 100.0
            } else {
                0.0
            });

        let mut sections = Vec::new();
        if let Some(secs_arr) = ro.get("sections").and_then(JsonValue::as_array) {
            for sv in secs_arr {
                let Some(so) = sv.as_object() else {
                    return Err(format!(
                        "baseline JSON region '{name}' section entry must be an object"
                    ));
                };
                let sec_name = so
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .ok_or_else(|| format!("baseline JSON section in '{name}' missing 'name'"))?
                    .to_string();
                let placement = match so.get("placement").and_then(JsonValue::as_str) {
                    Some(p) => parse_placement_kind(p)?,
                    None => PlacementKind::Vma,
                };
                let size = so
                    .get("size_bytes")
                    .and_then(JsonValue::as_u64)
                    .ok_or_else(|| {
                        format!("baseline JSON section '{sec_name}' missing 'size_bytes'")
                    })?;
                let vma = match so.get("vma") {
                    Some(v) => parse_hex_or_u64(v, "vma")?,
                    None => 0,
                };
                let lma = match so.get("lma") {
                    Some(v) => parse_hex_or_u64(v, "lma")?,
                    None => vma,
                };
                sections.push(SectionPlacement {
                    name: sec_name,
                    sh_type: 0,
                    sh_flags: 0,
                    vma,
                    lma,
                    size,
                    placement,
                });
            }
        }

        let mut symbols = Vec::new();
        if let Some(syms_arr) = ro.get("symbols").and_then(JsonValue::as_array) {
            saw_symbols_field = true;
            for sv in syms_arr {
                let Some(so) = sv.as_object() else {
                    return Err(format!(
                        "baseline JSON region '{name}' symbol entry must be an object"
                    ));
                };
                let sym_name = so
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .ok_or_else(|| format!("baseline JSON symbol in '{name}' missing 'name'"))?
                    .to_string();
                let kind = match so.get("kind").and_then(JsonValue::as_str) {
                    Some(k) => parse_symbol_kind(k)?,
                    None => SymbolKind::Func,
                };
                let section = so
                    .get("section")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string();
                let placement = match so.get("placement").and_then(JsonValue::as_str) {
                    Some(p) => parse_placement_kind(p)?,
                    None => PlacementKind::Vma,
                };
                let addr = match so.get("addr") {
                    Some(v) => parse_hex_or_u64(v, "addr")?,
                    None => 0,
                };
                let size = so
                    .get("size_bytes")
                    .and_then(JsonValue::as_u64)
                    .ok_or_else(|| {
                        format!("baseline JSON symbol '{sym_name}' missing 'size_bytes'")
                    })?;
                let demangled_name = so
                    .get("demangled_name")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
                    .or_else(|| demangle_symbol(&sym_name));
                let crate_name = so
                    .get("crate_name")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string)
                    .or_else(|| extract_crate_name(&sym_name));
                let file = so
                    .get("file")
                    .and_then(JsonValue::as_str)
                    .map(str::to_string);
                let aliases = so
                    .get("aliases")
                    .and_then(JsonValue::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                symbols.push(SymbolPlacement {
                    name: sym_name,
                    demangled_name,
                    crate_name,
                    kind,
                    section,
                    placement,
                    addr,
                    size,
                    file,
                    aliases,
                });
            }
        }

        regions.push(RegionUsage {
            region: MemoryRegion {
                name,
                origin,
                length: total_bytes,
                attributes,
            },
            used_bytes,
            free_bytes,
            overflow_bytes,
            used_percent,
            sections,
            symbols,
        });
    }

    let mut unmapped_sections = Vec::new();
    if let Some(unmapped_arr) = obj.get("unmapped_sections").and_then(JsonValue::as_array) {
        for uv in unmapped_arr {
            let Some(uo) = uv.as_object() else {
                continue;
            };
            let name = uo
                .get("name")
                .and_then(JsonValue::as_str)
                .unwrap_or("")
                .to_string();
            let placement = match uo.get("placement").and_then(JsonValue::as_str) {
                Some(p) => parse_placement_kind(p)?,
                None => PlacementKind::Vma,
            };
            let size = uo
                .get("size_bytes")
                .and_then(JsonValue::as_u64)
                .unwrap_or(0);
            let vma = match uo.get("vma") {
                Some(v) => parse_hex_or_u64(v, "vma")?,
                None => 0,
            };
            let lma = match uo.get("lma") {
                Some(v) => parse_hex_or_u64(v, "lma")?,
                None => vma,
            };
            unmapped_sections.push(UnmappedSection {
                name,
                vma,
                lma,
                size,
                placement,
            });
        }
    }

    let total_flash_used = obj
        .get("total_flash_used_bytes")
        .and_then(JsonValue::as_u64)
        .unwrap_or_else(|| {
            regions
                .iter()
                .filter(|r| r.region.is_flash_like())
                .fold(0u64, |acc, r| acc.saturating_add(r.used_bytes))
        });
    let total_ram_used = obj
        .get("total_ram_used_bytes")
        .and_then(JsonValue::as_u64)
        .unwrap_or_else(|| {
            regions
                .iter()
                .filter(|r| !r.region.is_flash_like() && r.region.is_ram_like())
                .fold(0u64, |acc, r| acc.saturating_add(r.used_bytes))
        });

    let has_symtab = obj
        .get("has_symtab")
        .and_then(JsonValue::as_bool)
        .unwrap_or(saw_symbols_field);
    let has_debug_info = obj
        .get("has_debug_info")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    Ok(MemoryUsageReport {
        arch,
        entry,
        has_symtab,
        has_debug_info,
        regions,
        unmapped_sections,
        unmapped_symbols: Vec::new(),
        total_flash_used,
        total_ram_used,
    })
}

/// Classification of a section or symbol size change between baseline and current builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiffStatus {
    Added,
    Removed,
    Grown,
    Shrunk,
    Unchanged,
}

impl DiffStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DiffStatus::Added => "added",
            DiffStatus::Removed => "removed",
            DiffStatus::Grown => "grown",
            DiffStatus::Shrunk => "shrunk",
            DiffStatus::Unchanged => "unchanged",
        }
    }
}

/// Memory class of a region used to keep flash and RAM totals separate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionMemoryClass {
    Flash,
    Ram,
    Other,
}

impl RegionMemoryClass {
    fn from_region(region: &MemoryRegion) -> Self {
        if region.is_flash_like() {
            Self::Flash
        } else if region.is_ram_like() {
            Self::Ram
        } else {
            Self::Other
        }
    }
}

/// Per-region delta between baseline and current builds.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionDiff {
    pub name: String,
    pub memory_class: RegionMemoryClass,
    pub total_bytes: u64,
    pub old_used_bytes: u64,
    pub new_used_bytes: u64,
    pub delta_bytes: i64,
    pub old_percent: f64,
    pub new_percent: f64,
    pub delta_percent: f64,
    pub growth_percent: Option<f64>,
}

/// Per-section delta between baseline and current builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionDiff {
    pub region: String,
    pub section: String,
    pub placement: PlacementKind,
    pub old_size: u64,
    pub new_size: u64,
    pub delta_bytes: i64,
    pub status: DiffStatus,
}

/// Per-symbol delta between baseline and current builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolDiff {
    pub region: String,
    pub section: String,
    pub placement: PlacementKind,
    pub kind: SymbolKind,
    pub name: String,
    pub demangled_name: Option<String>,
    pub crate_name: Option<String>,
    pub file: Option<String>,
    pub old_size: u64,
    pub new_size: u64,
    pub delta_bytes: i64,
    pub status: DiffStatus,
}

/// Full region, section, and symbol diff between a baseline and current report.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffReport {
    pub arch: Architecture,
    pub has_symbol_diff: bool,
    pub regions: Vec<RegionDiff>,
    pub sections: Vec<SectionDiff>,
    pub symbols: Vec<SymbolDiff>,
    pub crate_diffs: Vec<GroupDiff>,
    pub file_diffs: Vec<GroupDiff>,
    pub total_flash_old: u64,
    pub total_flash_new: u64,
    pub total_flash_delta: i64,
    pub total_ram_old: u64,
    pub total_ram_new: u64,
    pub total_ram_delta: i64,
    // Per-region group byte breakdowns for exact filtered diff grouping.
    baseline_region_crates: BTreeMap<String, BTreeMap<String, u64>>,
    current_region_crates: BTreeMap<String, BTreeMap<String, u64>>,
    baseline_region_files: BTreeMap<String, BTreeMap<String, u64>>,
    current_region_files: BTreeMap<String, BTreeMap<String, u64>>,
}

fn collect_region_group_bytes(
    report: &MemoryUsageReport,
    group_by: GroupBy,
) -> BTreeMap<String, BTreeMap<String, u64>> {
    let mut per_region = BTreeMap::new();
    for r in &report.regions {
        let mut groups: BTreeMap<String, u64> = BTreeMap::new();
        let mut attributed: u64 = 0;
        for sym in &r.symbols {
            let key = match group_by {
                GroupBy::Crate => sym
                    .crate_name
                    .as_deref()
                    .unwrap_or(UNKNOWN_GROUP_LABEL)
                    .to_string(),
                GroupBy::File => sym
                    .file
                    .as_deref()
                    .unwrap_or(UNKNOWN_GROUP_LABEL)
                    .to_string(),
                GroupBy::Region => r.region.name.clone(),
            };
            let entry = groups.entry(key).or_insert(0);
            *entry = entry.saturating_add(sym.size);
            attributed = attributed.saturating_add(sym.size);
        }
        let unattributed = r.used_bytes.saturating_sub(attributed);
        if unattributed > 0 {
            let entry = groups
                .entry(UNATTRIBUTED_GROUP_LABEL.to_string())
                .or_insert(0);
            *entry = entry.saturating_add(unattributed);
        }
        per_region.insert(r.region.name.clone(), groups);
    }
    per_region
}

/// Aggregate region usage by `opts.group_by` (`Crate` or `File`), accounting for
/// `<unknown>` symbols and `<unattributed>` region bytes so the sum of grouped bytes
/// equals the total used bytes across filtered regions.
pub fn aggregate_grouped_usage(
    report: &MemoryUsageReport,
    opts: &RenderOptions,
) -> Vec<GroupedUsage> {
    let filtered_regions: Vec<&RegionUsage> = report
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.region.name))
        .collect();
    let total_bytes: u64 = filtered_regions
        .iter()
        .fold(0u64, |acc, r| acc.saturating_add(r.used_bytes));

    let mut groups: BTreeMap<String, (u64, usize)> = BTreeMap::new();
    for r in &filtered_regions {
        let mut attributed: u64 = 0;
        for sym in &r.symbols {
            let key = match opts.group_by {
                GroupBy::Crate => sym
                    .crate_name
                    .as_deref()
                    .unwrap_or(UNKNOWN_GROUP_LABEL)
                    .to_string(),
                GroupBy::File => sym
                    .file
                    .as_deref()
                    .unwrap_or(UNKNOWN_GROUP_LABEL)
                    .to_string(),
                GroupBy::Region => r.region.name.clone(),
            };
            let entry = groups.entry(key).or_insert((0, 0));
            entry.0 = entry.0.saturating_add(sym.size);
            entry.1 = entry.1.saturating_add(1);
            attributed = attributed.saturating_add(sym.size);
        }
        let unattributed = r.used_bytes.saturating_sub(attributed);
        if unattributed > 0 {
            let entry = groups
                .entry(UNATTRIBUTED_GROUP_LABEL.to_string())
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(unattributed);
        }
    }

    let mut result: Vec<GroupedUsage> = groups
        .into_iter()
        .map(|(name, (used_bytes, symbol_count))| {
            let share_percent = if total_bytes > 0 {
                (used_bytes as f64 / total_bytes as f64) * 100.0
            } else {
                0.0
            };
            GroupedUsage {
                name,
                used_bytes,
                symbol_count,
                share_percent,
            }
        })
        .collect();

    result.sort_by(|a, b| {
        b.used_bytes
            .cmp(&a.used_bytes)
            .then_with(|| a.name.cmp(&b.name))
    });
    result
}

fn build_group_diffs(
    old_per_region: &BTreeMap<String, BTreeMap<String, u64>>,
    new_per_region: &BTreeMap<String, BTreeMap<String, u64>>,
    opts: Option<&RenderOptions>,
) -> Vec<GroupDiff> {
    let mut old_totals: BTreeMap<String, u64> = BTreeMap::new();
    for (region, map) in old_per_region {
        if opts.is_some_and(|o| !o.matches_region(region)) {
            continue;
        }
        for (group, bytes) in map {
            let entry = old_totals.entry(group.clone()).or_insert(0);
            *entry = entry.saturating_add(*bytes);
        }
    }
    let mut new_totals: BTreeMap<String, u64> = BTreeMap::new();
    for (region, map) in new_per_region {
        if opts.is_some_and(|o| !o.matches_region(region)) {
            continue;
        }
        for (group, bytes) in map {
            let entry = new_totals.entry(group.clone()).or_insert(0);
            *entry = entry.saturating_add(*bytes);
        }
    }

    let keys: BTreeSet<String> = old_totals
        .keys()
        .chain(new_totals.keys())
        .cloned()
        .collect();
    let mut diffs = Vec::with_capacity(keys.len());
    for name in keys {
        let old_bytes = old_totals.get(&name).copied().unwrap_or(0);
        let new_bytes = new_totals.get(&name).copied().unwrap_or(0);
        let delta_bytes = new_bytes as i64 - old_bytes as i64;
        let growth_percent = if old_bytes > 0 {
            Some((delta_bytes as f64 / old_bytes as f64) * 100.0)
        } else if delta_bytes == 0 {
            Some(0.0)
        } else {
            None
        };
        let status = classify_delta(old_bytes, new_bytes);
        diffs.push(GroupDiff {
            name,
            old_bytes,
            new_bytes,
            delta_bytes,
            growth_percent,
            status,
        });
    }
    diffs.sort_by(|a, b| {
        b.delta_bytes
            .unsigned_abs()
            .cmp(&a.delta_bytes.unsigned_abs())
            .then_with(|| b.new_bytes.cmp(&a.new_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });
    diffs
}

impl DiffReport {
    /// Return grouped deltas for `opts.group_by` filtered by `opts.regions`.
    pub fn grouped_diffs(&self, opts: &RenderOptions) -> Vec<GroupDiff> {
        match opts.group_by {
            GroupBy::Crate => build_group_diffs(
                &self.baseline_region_crates,
                &self.current_region_crates,
                Some(opts),
            ),
            GroupBy::File => build_group_diffs(
                &self.baseline_region_files,
                &self.current_region_files,
                Some(opts),
            ),
            GroupBy::Region => Vec::new(),
        }
    }
}

fn classify_delta(old_size: u64, new_size: u64) -> DiffStatus {
    match (old_size, new_size) {
        (0, n) if n > 0 => DiffStatus::Added,
        (o, 0) if o > 0 => DiffStatus::Removed,
        (o, n) if n > o => DiffStatus::Grown,
        (o, n) if n < o => DiffStatus::Shrunk,
        _ => DiffStatus::Unchanged,
    }
}

/// Compute deterministic region, section, and symbol deltas between `baseline` and `current`.
pub fn compute_diff(baseline: &MemoryUsageReport, current: &MemoryUsageReport) -> DiffReport {
    compute_diff_with_options(baseline, current, true)
}

/// Compute deterministic region, section, and optional symbol deltas between
/// `baseline` and `current`. When `include_symbols` is `false`, symbol map
/// construction is skipped while preserving `has_symbol_diff` metadata.
pub fn compute_diff_with_options(
    baseline: &MemoryUsageReport,
    current: &MemoryUsageReport,
    include_symbols: bool,
) -> DiffReport {
    let old_regions: BTreeMap<&str, &RegionUsage> = baseline
        .regions
        .iter()
        .map(|r| (r.region.name.as_str(), r))
        .collect();
    let new_regions: BTreeMap<&str, &RegionUsage> = current
        .regions
        .iter()
        .map(|r| (r.region.name.as_str(), r))
        .collect();

    let mut region_order: Vec<&str> = current
        .regions
        .iter()
        .map(|r| r.region.name.as_str())
        .collect();
    for r in &baseline.regions {
        if !new_regions.contains_key(r.region.name.as_str()) {
            region_order.push(r.region.name.as_str());
        }
    }

    let mut region_diffs = Vec::with_capacity(region_order.len());
    for name in region_order {
        let old_r = old_regions.get(name).copied();
        let new_r = new_regions.get(name).copied();
        let total_bytes = new_r
            .map(|r| r.region.length)
            .or_else(|| old_r.map(|r| r.region.length))
            .unwrap_or(0);
        let old_used_bytes = old_r.map(|r| r.used_bytes).unwrap_or(0);
        let new_used_bytes = new_r.map(|r| r.used_bytes).unwrap_or(0);
        let delta_bytes = new_used_bytes as i64 - old_used_bytes as i64;
        let old_percent = old_r.map(|r| r.used_percent).unwrap_or(0.0);
        let new_percent = new_r.map(|r| r.used_percent).unwrap_or(0.0);
        let delta_percent = new_percent - old_percent;
        let growth_percent = if old_used_bytes > 0 {
            Some((delta_bytes as f64 / old_used_bytes as f64) * 100.0)
        } else if delta_bytes == 0 {
            Some(0.0)
        } else {
            None
        };

        let memory_class = new_r
            .or(old_r)
            .map(|r| RegionMemoryClass::from_region(&r.region))
            .unwrap_or(RegionMemoryClass::Other);
        region_diffs.push(RegionDiff {
            name: name.to_string(),
            memory_class,
            total_bytes,
            old_used_bytes,
            new_used_bytes,
            delta_bytes,
            old_percent,
            new_percent,
            delta_percent,
            growth_percent,
        });
    }

    // Section deltas keyed by borrowed (region, section, placement).
    let mut old_secs: BTreeMap<(&str, &str, PlacementKind), u64> = BTreeMap::new();
    for r in &baseline.regions {
        for s in &r.sections {
            *old_secs
                .entry((r.region.name.as_str(), s.name.as_str(), s.placement))
                .or_insert(0) += s.size;
        }
    }
    let mut new_secs: BTreeMap<(&str, &str, PlacementKind), u64> = BTreeMap::new();
    for r in &current.regions {
        for s in &r.sections {
            *new_secs
                .entry((r.region.name.as_str(), s.name.as_str(), s.placement))
                .or_insert(0) += s.size;
        }
    }
    let mut section_diffs = Vec::new();
    let mut old_sec_iter = old_secs.into_iter();
    let mut new_sec_iter = new_secs.into_iter();
    let mut next_old_sec = old_sec_iter.next();
    let mut next_new_sec = new_sec_iter.next();
    loop {
        let (key, old_size, new_size) = match (next_old_sec, next_new_sec) {
            (Some((ok, os)), Some((nk, ns))) => match ok.cmp(&nk) {
                Ordering::Less => {
                    next_old_sec = old_sec_iter.next();
                    next_new_sec = Some((nk, ns));
                    (ok, os, 0)
                }
                Ordering::Greater => {
                    next_old_sec = Some((ok, os));
                    next_new_sec = new_sec_iter.next();
                    (nk, 0, ns)
                }
                Ordering::Equal => {
                    next_old_sec = old_sec_iter.next();
                    next_new_sec = new_sec_iter.next();
                    (ok, os, ns)
                }
            },
            (Some((ok, os)), None) => {
                next_old_sec = old_sec_iter.next();
                next_new_sec = None;
                (ok, os, 0)
            }
            (None, Some((nk, ns))) => {
                next_old_sec = None;
                next_new_sec = new_sec_iter.next();
                (nk, 0, ns)
            }
            (None, None) => break,
        };
        let delta_bytes = new_size as i64 - old_size as i64;
        if delta_bytes == 0 {
            continue;
        }
        let status = classify_delta(old_size, new_size);
        section_diffs.push(SectionDiff {
            region: key.0.to_string(),
            section: key.1.to_string(),
            placement: key.2,
            old_size,
            new_size,
            delta_bytes,
            status,
        });
    }
    section_diffs.sort_by(|a, b| {
        b.delta_bytes
            .unsigned_abs()
            .cmp(&a.delta_bytes.unsigned_abs())
            .then_with(|| b.delta_bytes.cmp(&a.delta_bytes))
            .then_with(|| a.section.cmp(&b.section))
            .then_with(|| a.region.cmp(&b.region))
            .then_with(|| a.placement.cmp(&b.placement))
    });

    // Symbol deltas when both baseline and current carry symbol tables.
    let has_symbol_diff = baseline.has_symtab && current.has_symtab;
    let mut symbol_diffs = Vec::new();
    if include_symbols && has_symbol_diff {
        struct SymAgg<'a> {
            size: u64,
            kind: SymbolKind,
            demangled_name: Option<&'a str>,
            crate_name: Option<&'a str>,
            file: Option<&'a str>,
        }
        let mut old_syms: BTreeMap<(&str, &str, PlacementKind, &str), SymAgg<'_>> = BTreeMap::new();
        for r in &baseline.regions {
            for sym in &r.symbols {
                let entry = old_syms
                    .entry((
                        r.region.name.as_str(),
                        sym.section.as_str(),
                        sym.placement,
                        sym.name.as_str(),
                    ))
                    .or_insert_with(|| SymAgg {
                        size: 0,
                        kind: sym.kind,
                        demangled_name: sym.demangled_name.as_deref(),
                        crate_name: sym.crate_name.as_deref(),
                        file: sym.file.as_deref(),
                    });
                entry.size = entry.size.saturating_add(sym.size);
                if entry.demangled_name.is_none() && sym.demangled_name.is_some() {
                    entry.demangled_name = sym.demangled_name.as_deref();
                }
                if entry.crate_name.is_none() && sym.crate_name.is_some() {
                    entry.crate_name = sym.crate_name.as_deref();
                }
                if entry.file.is_none() && sym.file.is_some() {
                    entry.file = sym.file.as_deref();
                }
            }
        }

        let mut new_syms: BTreeMap<(&str, &str, PlacementKind, &str), SymAgg<'_>> = BTreeMap::new();
        for r in &current.regions {
            for sym in &r.symbols {
                let entry = new_syms
                    .entry((
                        r.region.name.as_str(),
                        sym.section.as_str(),
                        sym.placement,
                        sym.name.as_str(),
                    ))
                    .or_insert_with(|| SymAgg {
                        size: 0,
                        kind: sym.kind,
                        demangled_name: sym.demangled_name.as_deref(),
                        crate_name: sym.crate_name.as_deref(),
                        file: sym.file.as_deref(),
                    });
                entry.size = entry.size.saturating_add(sym.size);
                if entry.demangled_name.is_none() && sym.demangled_name.is_some() {
                    entry.demangled_name = sym.demangled_name.as_deref();
                }
                if entry.crate_name.is_none() && sym.crate_name.is_some() {
                    entry.crate_name = sym.crate_name.as_deref();
                }
                if entry.file.is_none() && sym.file.is_some() {
                    entry.file = sym.file.as_deref();
                }
            }
        }

        let mut old_sym_iter = old_syms.into_iter();
        let mut new_sym_iter = new_syms.into_iter();
        let mut next_old_sym = old_sym_iter.next();
        let mut next_new_sym = new_sym_iter.next();
        loop {
            let (key, old_entry, new_entry) = match (next_old_sym, next_new_sym) {
                (Some((ok, oe)), Some((nk, ne))) => match ok.cmp(&nk) {
                    Ordering::Less => {
                        next_old_sym = old_sym_iter.next();
                        next_new_sym = Some((nk, ne));
                        (ok, Some(oe), None)
                    }
                    Ordering::Greater => {
                        next_old_sym = Some((ok, oe));
                        next_new_sym = new_sym_iter.next();
                        (nk, None, Some(ne))
                    }
                    Ordering::Equal => {
                        next_old_sym = old_sym_iter.next();
                        next_new_sym = new_sym_iter.next();
                        (ok, Some(oe), Some(ne))
                    }
                },
                (Some((ok, oe)), None) => {
                    next_old_sym = old_sym_iter.next();
                    next_new_sym = None;
                    (ok, Some(oe), None)
                }
                (None, Some((nk, ne))) => {
                    next_old_sym = None;
                    next_new_sym = new_sym_iter.next();
                    (nk, None, Some(ne))
                }
                (None, None) => break,
            };
            let old_size = old_entry.as_ref().map(|e| e.size).unwrap_or(0);
            let new_size = new_entry.as_ref().map(|e| e.size).unwrap_or(0);
            let delta_bytes = new_size as i64 - old_size as i64;
            if delta_bytes == 0 {
                continue;
            }
            let kind = new_entry
                .as_ref()
                .map(|e| e.kind)
                .or_else(|| old_entry.as_ref().map(|e| e.kind))
                .unwrap_or(SymbolKind::Func);
            let demangled_name = new_entry
                .as_ref()
                .and_then(|e| e.demangled_name)
                .or_else(|| old_entry.as_ref().and_then(|e| e.demangled_name))
                .map(str::to_string)
                .or_else(|| demangle_symbol(key.3));
            let crate_name = new_entry
                .as_ref()
                .and_then(|e| e.crate_name)
                .or_else(|| old_entry.as_ref().and_then(|e| e.crate_name))
                .map(str::to_string)
                .or_else(|| extract_crate_name(key.3));
            let file = new_entry
                .and_then(|e| e.file)
                .or_else(|| old_entry.and_then(|e| e.file))
                .map(str::to_string);
            let status = classify_delta(old_size, new_size);
            symbol_diffs.push(SymbolDiff {
                region: key.0.to_string(),
                section: key.1.to_string(),
                placement: key.2,
                kind,
                name: key.3.to_string(),
                demangled_name,
                crate_name,
                file,
                old_size,
                new_size,
                delta_bytes,
                status,
            });
        }
        symbol_diffs.sort_by(|a, b| {
            b.delta_bytes
                .unsigned_abs()
                .cmp(&a.delta_bytes.unsigned_abs())
                .then_with(|| b.delta_bytes.cmp(&a.delta_bytes))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.section.cmp(&b.section))
                .then_with(|| a.region.cmp(&b.region))
                .then_with(|| a.placement.cmp(&b.placement))
        });
    }

    let baseline_region_crates = collect_region_group_bytes(baseline, GroupBy::Crate);
    let current_region_crates = collect_region_group_bytes(current, GroupBy::Crate);
    let baseline_region_files = collect_region_group_bytes(baseline, GroupBy::File);
    let current_region_files = collect_region_group_bytes(current, GroupBy::File);
    let crate_diffs = build_group_diffs(&baseline_region_crates, &current_region_crates, None);
    let file_diffs = build_group_diffs(&baseline_region_files, &current_region_files, None);

    DiffReport {
        arch: current.arch,
        has_symbol_diff,
        regions: region_diffs,
        sections: section_diffs,
        symbols: symbol_diffs,
        crate_diffs,
        file_diffs,
        total_flash_old: baseline.total_flash_used,
        total_flash_new: current.total_flash_used,
        total_flash_delta: current.total_flash_used as i64 - baseline.total_flash_used as i64,
        total_ram_old: baseline.total_ram_used,
        total_ram_new: current.total_ram_used,
        total_ram_delta: current.total_ram_used as i64 - baseline.total_ram_used as i64,
        baseline_region_crates,
        current_region_crates,
        baseline_region_files,
        current_region_files,
    }
}

/// Evaluate both static budgets (against `current`) and delta budgets (against `diff`).
pub fn evaluate_diff_budgets(
    current: &MemoryUsageReport,
    diff: &DiffReport,
    budget: &BudgetConfig,
) -> BudgetEvaluation {
    let mut eval = evaluate_static_budgets(current, budget);

    for (region_name, limit) in &budget.regions {
        let Some(rd) = diff.regions.iter().find(|r| r.name == *region_name) else {
            // Unknown region already reported by evaluate_static_budgets above.
            continue;
        };

        if let Some(max_delta_bytes) = limit.max_delta_bytes
            && rd.delta_bytes > 0
            && (rd.delta_bytes as u64) > max_delta_bytes
        {
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "region '{region_name}' exceeds byte delta budget: +{} B > +{} B ({} B -> {} B)",
                    rd.delta_bytes, max_delta_bytes, rd.old_used_bytes, rd.new_used_bytes
                ),
            });
        }

        if let Some(max_delta_pct) = limit.max_delta_percent
            && rd.delta_bytes > 0
        {
            match rd.growth_percent {
                Some(growth_pct) if growth_pct > max_delta_pct + 1e-9 => {
                    eval.violations.push(BudgetViolation {
                        region: region_name.clone(),
                        message: format!(
                            "region '{region_name}' exceeds percentage delta budget (relative growth): +{:.2}% > +{:.2}% ({} B -> {} B)",
                            growth_pct, max_delta_pct, rd.old_used_bytes, rd.new_used_bytes
                        ),
                    });
                }
                None => {
                    eval.violations.push(BudgetViolation {
                        region: region_name.clone(),
                        message: format!(
                            "region '{region_name}' grew from 0 B to {} B (relative growth n/a; exceeds percentage delta budget +{:.2}%)",
                            rd.new_used_bytes, max_delta_pct
                        ),
                    });
                }
                _ => {}
            }
        }
    }

    eval.passed = eval.violations.is_empty();
    eval
}

fn display_symbol_name(sym: &SymbolPlacement, demangle: bool) -> &str {
    if demangle {
        sym.demangled_name.as_deref().unwrap_or(&sym.name)
    } else {
        &sym.name
    }
}

fn display_symbol_diff_name(sym: &SymbolDiff, demangle: bool) -> &str {
    if demangle {
        sym.demangled_name.as_deref().unwrap_or(&sym.name)
    } else {
        &sym.name
    }
}

/// Render a human-readable per-region memory utilization table.
pub fn render_table(
    report: &MemoryUsageReport,
    source_label: &str,
    show_sections: bool,
    eval: Option<&BudgetEvaluation>,
) -> String {
    let opts = RenderOptions {
        show_sections,
        ..RenderOptions::default()
    };
    render_table_with_options(report, source_label, &opts, eval)
}

/// Render a human-readable per-region memory utilization table with full display options.
pub fn render_table_with_options(
    report: &MemoryUsageReport,
    source_label: &str,
    opts: &RenderOptions,
    eval: Option<&BudgetEvaluation>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "rustauto-size: {} ({})",
        arch_str(report.arch),
        source_label
    );

    let filtered_regions: Vec<&RegionUsage> = report
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.region.name))
        .collect();

    let name_w = filtered_regions
        .iter()
        .map(|r| r.region.name.len())
        .max()
        .unwrap_or(6)
        .max("Region".len());

    let _ = writeln!(
        out,
        "{:<name_w$}  {:>10}  {:>10}  {:>10}  {:>7}",
        "Region", "Used (B)", "Total (B)", "Free (B)", "Used %"
    );
    let _ = writeln!(
        out,
        "{:-<name_w$}  {:-<10}  {:-<10}  {:-<10}  {:-<7}",
        "", "", "", "", ""
    );

    for r in &filtered_regions {
        let _ = writeln!(
            out,
            "{:<name_w$}  {:>10}  {:>10}  {:>10}  {:>6.2}%",
            r.region.name, r.used_bytes, r.region.length, r.free_bytes, r.used_percent
        );
        if opts.show_sections {
            for s in &r.sections {
                let _ = writeln!(
                    out,
                    "  [{:<3}] {:<24} {:>10} B  vma=0x{:08x}  lma=0x{:08x}",
                    s.placement.as_str(),
                    s.name,
                    s.size,
                    s.vma,
                    s.lma
                );
            }
        }
    }

    if opts.regions.is_empty() {
        let _ = writeln!(
            out,
            "Totals: flash={} B, ram={} B",
            report.total_flash_used, report.total_ram_used
        );
    } else {
        let filtered_flash = filtered_regions
            .iter()
            .filter(|r| r.region.is_flash_like())
            .fold(0u64, |acc, r| acc.saturating_add(r.used_bytes));
        let filtered_ram = filtered_regions
            .iter()
            .filter(|r| !r.region.is_flash_like() && r.region.is_ram_like())
            .fold(0u64, |acc, r| acc.saturating_add(r.used_bytes));
        let _ = writeln!(
            out,
            "Filtered totals: flash={} B, ram={} B",
            filtered_flash, filtered_ram
        );
        let _ = writeln!(
            out,
            "Overall totals: flash={} B, ram={} B",
            report.total_flash_used, report.total_ram_used
        );
    }

    if opts.group_by != GroupBy::Region {
        let grouped = aggregate_grouped_usage(report, opts);
        let group_col = opts.group_by.column_header();
        let gw = grouped
            .iter()
            .map(|g| g.name.len())
            .max()
            .unwrap_or(6)
            .max(group_col.len());
        let _ = writeln!(out, "Usage grouped by {}:", opts.group_by.as_str());
        let _ = writeln!(
            out,
            "{:<gw$}  {:>10}  {:>7}  {:>7}",
            group_col, "Used (B)", "Symbols", "Share %"
        );
        let _ = writeln!(out, "{:-<gw$}  {:-<10}  {:-<7}  {:-<7}", "", "", "", "");
        let mut grouped_total: u64 = 0;
        for g in &grouped {
            grouped_total = grouped_total.saturating_add(g.used_bytes);
            let _ = writeln!(
                out,
                "{:<gw$}  {:>10}  {:>7}  {:>6.2}%",
                g.name, g.used_bytes, g.symbol_count, g.share_percent
            );
        }
        let _ = writeln!(out, "Grouped total: {} B", grouped_total);
    }

    if opts.show_symbols {
        let any_syms = filtered_regions.iter().any(|r| !r.symbols.is_empty());
        if any_syms {
            let _ = writeln!(out, "Symbols (grouped by region):");
            for r in &filtered_regions {
                if r.symbols.is_empty() {
                    continue;
                }
                let total = r.symbols.len();
                let limit = opts.top.unwrap_or(total).min(total);
                if limit < total {
                    let _ = writeln!(
                        out,
                        "  {} (showing top {} of {} symbol(s)):",
                        r.region.name, limit, total
                    );
                } else {
                    let _ = writeln!(out, "  {} ({} symbol(s)):", r.region.name, total);
                }
                for sym in r.symbols.iter().take(limit) {
                    let file_suffix = sym
                        .file
                        .as_deref()
                        .map(|f| format!("  ({f})"))
                        .unwrap_or_default();
                    let alias_suffix = if sym.aliases.is_empty() {
                        String::new()
                    } else if opts.demangle {
                        let rendered: Vec<String> = sym
                            .aliases
                            .iter()
                            .map(|a| demangle_or_raw(a).into_owned())
                            .collect();
                        format!("  [aliases: {}]", rendered.join(", "))
                    } else {
                        format!("  [aliases: {}]", sym.aliases.join(", "))
                    };
                    let _ = writeln!(
                        out,
                        "    {:<6} [{:<3}] {:<20} {:<28} {:>8} B  0x{:08x}{}{}",
                        sym.kind.as_str(),
                        sym.placement.as_str(),
                        sym.section,
                        display_symbol_name(sym, opts.demangle),
                        sym.size,
                        sym.addr,
                        file_suffix,
                        alias_suffix
                    );
                }
            }
        } else if !report.has_symtab {
            let _ = writeln!(
                out,
                "Symbols: unavailable (binary has no .symtab; stripped)"
            );
        } else {
            let _ = writeln!(out, "Symbols: none");
        }
    }

    if !report.unmapped_sections.is_empty() {
        let _ = writeln!(
            out,
            "Unmapped SHF_ALLOC sections ({}):",
            report.unmapped_sections.len()
        );
        for u in &report.unmapped_sections {
            let _ = writeln!(
                out,
                "  [{:<3}] {:<24} {:>10} B  vma=0x{:08x}  lma=0x{:08x}",
                u.placement.as_str(),
                u.name,
                u.size,
                u.vma,
                u.lma
            );
        }
    }

    if let Some(ev) = eval {
        if ev.passed {
            let _ = writeln!(out, "Budget status: PASS");
        } else {
            let _ = writeln!(
                out,
                "Budget status: FAIL ({} violation(s))",
                ev.violations.len()
            );
            for v in &ev.violations {
                let _ = writeln!(out, "  FAIL [{}]: {}", v.region, v.message);
            }
        }
    }

    out
}

/// Render a deterministic, byte-identical JSON report.
pub fn render_json(
    report: &MemoryUsageReport,
    source_label: &str,
    show_sections: bool,
    eval: &BudgetEvaluation,
) -> String {
    let opts = RenderOptions {
        show_sections,
        ..RenderOptions::default()
    };
    render_json_with_options(report, source_label, &opts, eval)
}

/// Render a deterministic, byte-identical JSON report with full display options.
pub fn render_json_with_options(
    report: &MemoryUsageReport,
    source_label: &str,
    opts: &RenderOptions,
    eval: &BudgetEvaluation,
) -> String {
    let mut root = BTreeMap::new();
    root.insert(
        "tool".to_string(),
        JsonValue::String("rustauto-size".to_string()),
    );
    root.insert(
        "arch".to_string(),
        JsonValue::String(arch_str(report.arch).to_string()),
    );
    root.insert(
        "entry".to_string(),
        JsonValue::String(format!("0x{:08x}", report.entry)),
    );
    root.insert(
        "memory_source".to_string(),
        JsonValue::String(source_label.to_string()),
    );
    root.insert(
        "total_flash_used_bytes".to_string(),
        JsonValue::Number(report.total_flash_used as i64),
    );
    root.insert(
        "total_ram_used_bytes".to_string(),
        JsonValue::Number(report.total_ram_used as i64),
    );
    root.insert("budget_passed".to_string(), JsonValue::Bool(eval.passed));
    if opts.show_symbols || opts.group_by != GroupBy::Region {
        root.insert("has_symtab".to_string(), JsonValue::Bool(report.has_symtab));
        root.insert(
            "has_debug_info".to_string(),
            JsonValue::Bool(report.has_debug_info),
        );
    }
    if !opts.warnings.is_empty() {
        root.insert(
            "warnings".to_string(),
            JsonValue::Array(
                opts.warnings
                    .iter()
                    .map(|w| JsonValue::String(w.clone()))
                    .collect(),
            ),
        );
    }

    let violations_json: Vec<JsonValue> = eval
        .violations
        .iter()
        .map(|v| {
            let mut m = BTreeMap::new();
            m.insert("region".to_string(), JsonValue::String(v.region.clone()));
            m.insert("message".to_string(), JsonValue::String(v.message.clone()));
            JsonValue::Object(m)
        })
        .collect();
    root.insert(
        "budget_violations".to_string(),
        JsonValue::Array(violations_json),
    );

    let filtered_regions: Vec<&RegionUsage> = report
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.region.name))
        .collect();
    let any_region_omitted = filtered_regions.len() < report.regions.len();
    let any_symbol_truncated = opts.show_symbols
        && opts
            .top
            .is_some_and(|top| filtered_regions.iter().any(|r| r.symbols.len() > top));
    let is_partial = any_region_omitted || any_symbol_truncated;

    let mut snapshot_filters = BTreeMap::new();
    if !opts.regions.is_empty() {
        snapshot_filters.insert(
            "regions".to_string(),
            JsonValue::Array(
                opts.regions
                    .iter()
                    .map(|r| JsonValue::String(r.clone()))
                    .collect(),
            ),
        );
    }
    if let Some(top) = opts.top {
        snapshot_filters.insert(
            "top".to_string(),
            JsonValue::Number(i64::try_from(top).unwrap_or(i64::MAX)),
        );
    }
    snapshot_filters.insert("is_partial".to_string(), JsonValue::Bool(is_partial));
    root.insert(
        "snapshot_filters".to_string(),
        JsonValue::Object(snapshot_filters),
    );

    let regions_json: Vec<JsonValue> = filtered_regions
        .into_iter()
        .map(|r| {
            let mut m = BTreeMap::new();
            m.insert("name".to_string(), JsonValue::String(r.region.name.clone()));
            m.insert(
                "attributes".to_string(),
                JsonValue::String(r.region.attributes.clone()),
            );
            m.insert(
                "origin".to_string(),
                JsonValue::String(format!("0x{:08x}", r.region.origin)),
            );
            m.insert(
                "total_bytes".to_string(),
                JsonValue::Number(r.region.length as i64),
            );
            m.insert(
                "used_bytes".to_string(),
                JsonValue::Number(r.used_bytes as i64),
            );
            m.insert(
                "free_bytes".to_string(),
                JsonValue::Number(r.free_bytes as i64),
            );
            m.insert(
                "overflow_bytes".to_string(),
                JsonValue::Number(r.overflow_bytes as i64),
            );
            m.insert(
                "used_percent".to_string(),
                JsonValue::Float(round_pct_2(r.used_percent)),
            );
            if opts.show_sections {
                let secs: Vec<JsonValue> = r
                    .sections
                    .iter()
                    .map(|s| {
                        let mut sm = BTreeMap::new();
                        sm.insert("name".to_string(), JsonValue::String(s.name.clone()));
                        sm.insert(
                            "placement".to_string(),
                            JsonValue::String(s.placement.as_str().to_string()),
                        );
                        sm.insert("size_bytes".to_string(), JsonValue::Number(s.size as i64));
                        sm.insert(
                            "vma".to_string(),
                            JsonValue::String(format!("0x{:08x}", s.vma)),
                        );
                        sm.insert(
                            "lma".to_string(),
                            JsonValue::String(format!("0x{:08x}", s.lma)),
                        );
                        JsonValue::Object(sm)
                    })
                    .collect();
                m.insert("sections".to_string(), JsonValue::Array(secs));
            }
            if opts.show_symbols {
                let limit = opts.top.unwrap_or(r.symbols.len()).min(r.symbols.len());
                let syms: Vec<JsonValue> = r
                    .symbols
                    .iter()
                    .take(limit)
                    .map(|sym| {
                        let mut sm = BTreeMap::new();
                        sm.insert("name".to_string(), JsonValue::String(sym.name.clone()));
                        if let Some(d) = &sym.demangled_name {
                            sm.insert("demangled_name".to_string(), JsonValue::String(d.clone()));
                        }
                        if let Some(c) = &sym.crate_name {
                            sm.insert("crate_name".to_string(), JsonValue::String(c.clone()));
                        }
                        sm.insert(
                            "kind".to_string(),
                            JsonValue::String(sym.kind.as_str().to_string()),
                        );
                        sm.insert(
                            "section".to_string(),
                            JsonValue::String(sym.section.clone()),
                        );
                        sm.insert(
                            "placement".to_string(),
                            JsonValue::String(sym.placement.as_str().to_string()),
                        );
                        sm.insert(
                            "addr".to_string(),
                            JsonValue::String(format!("0x{:08x}", sym.addr)),
                        );
                        sm.insert("size_bytes".to_string(), JsonValue::Number(sym.size as i64));
                        if let Some(f) = &sym.file {
                            sm.insert("file".to_string(), JsonValue::String(f.clone()));
                        }
                        if !sym.aliases.is_empty() {
                            sm.insert(
                                "aliases".to_string(),
                                JsonValue::Array(
                                    sym.aliases
                                        .iter()
                                        .map(|a| JsonValue::String(a.clone()))
                                        .collect(),
                                ),
                            );
                        }
                        JsonValue::Object(sm)
                    })
                    .collect();
                m.insert("symbols".to_string(), JsonValue::Array(syms));
            }
            JsonValue::Object(m)
        })
        .collect();
    root.insert("regions".to_string(), JsonValue::Array(regions_json));

    if opts.group_by != GroupBy::Region {
        let grouped = aggregate_grouped_usage(report, opts);
        let grouped_total: u64 = grouped
            .iter()
            .fold(0u64, |acc, g| acc.saturating_add(g.used_bytes));
        root.insert(
            "group_by".to_string(),
            JsonValue::String(opts.group_by.as_str().to_string()),
        );
        root.insert(
            "grouped_total_bytes".to_string(),
            JsonValue::Number(grouped_total as i64),
        );
        let groups_json: Vec<JsonValue> = grouped
            .into_iter()
            .map(|g| {
                let mut gm = BTreeMap::new();
                gm.insert("name".to_string(), JsonValue::String(g.name));
                gm.insert(
                    "used_bytes".to_string(),
                    JsonValue::Number(g.used_bytes as i64),
                );
                gm.insert(
                    "symbol_count".to_string(),
                    JsonValue::Number(g.symbol_count as i64),
                );
                gm.insert(
                    "share_percent".to_string(),
                    JsonValue::Float(round_pct_2(g.share_percent)),
                );
                JsonValue::Object(gm)
            })
            .collect();
        root.insert("groups".to_string(), JsonValue::Array(groups_json));
    }

    let unmapped_json: Vec<JsonValue> = report
        .unmapped_sections
        .iter()
        .map(|u| {
            let mut m = BTreeMap::new();
            m.insert("name".to_string(), JsonValue::String(u.name.clone()));
            m.insert(
                "placement".to_string(),
                JsonValue::String(u.placement.as_str().to_string()),
            );
            m.insert("size_bytes".to_string(), JsonValue::Number(u.size as i64));
            m.insert(
                "vma".to_string(),
                JsonValue::String(format!("0x{:08x}", u.vma)),
            );
            m.insert(
                "lma".to_string(),
                JsonValue::String(format!("0x{:08x}", u.lma)),
            );
            JsonValue::Object(m)
        })
        .collect();
    root.insert(
        "unmapped_sections".to_string(),
        JsonValue::Array(unmapped_json),
    );

    JsonValue::Object(root).to_json_pretty()
}

pub(crate) fn csv_escape(field: &str) -> String {
    let is_formula_trigger = |c: char| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r');
    let needs_formula_prefix = field.chars().next().is_some_and(is_formula_trigger)
        || field
            .trim_start()
            .chars()
            .next()
            .is_some_and(is_formula_trigger);
    let neutralized: std::borrow::Cow<'_, str> = if needs_formula_prefix {
        std::borrow::Cow::Owned(format!("'{field}"))
    } else {
        std::borrow::Cow::Borrowed(field)
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized.into_owned()
    }
}

/// Render a deterministic, byte-identical CSV report.
pub fn render_csv(report: &MemoryUsageReport, show_sections: bool) -> String {
    let opts = RenderOptions {
        show_sections,
        ..RenderOptions::default()
    };
    render_csv_with_options(report, &opts)
}

/// Render a deterministic, byte-identical CSV report with full display options.
pub fn render_csv_with_options(report: &MemoryUsageReport, opts: &RenderOptions) -> String {
    let mut out = String::new();
    let filtered_regions: Vec<&RegionUsage> = report
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.region.name))
        .collect();

    if opts.group_by != GroupBy::Region {
        let _ = writeln!(
            out,
            "{},used_bytes,symbol_count,share_percent",
            opts.group_by.as_str()
        );
        for g in aggregate_grouped_usage(report, opts) {
            let _ = writeln!(
                out,
                "{},{},{},{:.2}",
                csv_escape(&g.name),
                g.used_bytes,
                g.symbol_count,
                g.share_percent
            );
        }
    } else if opts.show_symbols {
        out.push_str("region,section,placement,kind,symbol,file,addr,size_bytes\n");
        for r in &filtered_regions {
            let limit = opts.top.unwrap_or(r.symbols.len()).min(r.symbols.len());
            for sym in r.symbols.iter().take(limit) {
                let _ = writeln!(
                    out,
                    "{},{},{},{},{},{},0x{:08x},{}",
                    csv_escape(&r.region.name),
                    csv_escape(&sym.section),
                    sym.placement.as_str(),
                    sym.kind.as_str(),
                    csv_escape(display_symbol_name(sym, opts.demangle)),
                    csv_escape(sym.file.as_deref().unwrap_or("")),
                    sym.addr,
                    sym.size
                );
            }
        }
    } else if opts.show_sections {
        out.push_str("region,section,placement,vma,lma,size_bytes\n");
        for r in &filtered_regions {
            for s in &r.sections {
                let _ = writeln!(
                    out,
                    "{},{},{},0x{:08x},0x{:08x},{}",
                    csv_escape(&r.region.name),
                    csv_escape(&s.name),
                    s.placement.as_str(),
                    s.vma,
                    s.lma,
                    s.size
                );
            }
        }
        if opts.regions.is_empty() {
            for u in &report.unmapped_sections {
                let _ = writeln!(
                    out,
                    "UNMAPPED,{},{},0x{:08x},0x{:08x},{}",
                    csv_escape(&u.name),
                    u.placement.as_str(),
                    u.vma,
                    u.lma,
                    u.size
                );
            }
        }
    } else {
        out.push_str("region,attributes,origin,used_bytes,total_bytes,free_bytes,used_percent\n");
        for r in &filtered_regions {
            let _ = writeln!(
                out,
                "{},{},0x{:08x},{},{},{},{:.2}",
                csv_escape(&r.region.name),
                csv_escape(&r.region.attributes),
                r.region.origin,
                r.used_bytes,
                r.region.length,
                r.free_bytes,
                r.used_percent
            );
        }
    }
    out
}

/// Render a human-readable diff table comparing baseline and current builds.
pub fn render_diff_table(
    diff: &DiffReport,
    baseline_label: &str,
    current_label: &str,
    source_label: &str,
    opts: &RenderOptions,
    eval: Option<&BudgetEvaluation>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "rustauto-size diff: {} ({}) [{} -> {}]",
        arch_str(diff.arch),
        source_label,
        baseline_label,
        current_label
    );

    let filtered_regions: Vec<&RegionDiff> = diff
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.name))
        .collect();

    let name_w = filtered_regions
        .iter()
        .map(|r| r.name.len())
        .max()
        .unwrap_or(6)
        .max("Region".len());

    let _ = writeln!(
        out,
        "{:<name_w$}  {:>10}  {:>10}  {:>10}  {:>10}  {:>8}  {:>9}",
        "Region", "Old (B)", "New (B)", "Delta (B)", "Total (B)", "Cap %", "Growth %"
    );
    let _ = writeln!(
        out,
        "{:-<name_w$}  {:-<10}  {:-<10}  {:-<10}  {:-<10}  {:-<8}  {:-<9}",
        "", "", "", "", "", "", ""
    );

    for r in &filtered_regions {
        let growth_str = match r.growth_percent {
            Some(g) => format_signed_pct(g),
            None => "n/a".to_string(),
        };
        let _ = writeln!(
            out,
            "{:<name_w$}  {:>10}  {:>10}  {:>10}  {:>10}  {:>8}  {:>9}",
            r.name,
            r.old_used_bytes,
            r.new_used_bytes,
            format_signed_bytes(r.delta_bytes),
            r.total_bytes,
            format_signed_pct(r.delta_percent),
            growth_str
        );
    }

    if opts.regions.is_empty() {
        let _ = writeln!(
            out,
            "Totals: flash={} B ({} B), ram={} B ({} B)",
            diff.total_flash_new,
            format_signed_bytes(diff.total_flash_delta),
            diff.total_ram_new,
            format_signed_bytes(diff.total_ram_delta)
        );
    } else {
        let filtered_flash_old = filtered_regions
            .iter()
            .filter(|r| r.memory_class == RegionMemoryClass::Flash)
            .fold(0u64, |acc, r| acc.saturating_add(r.old_used_bytes));
        let filtered_flash_new = filtered_regions
            .iter()
            .filter(|r| r.memory_class == RegionMemoryClass::Flash)
            .fold(0u64, |acc, r| acc.saturating_add(r.new_used_bytes));
        let filtered_flash_delta = signed_byte_delta(filtered_flash_old, filtered_flash_new);
        let filtered_ram_old = filtered_regions
            .iter()
            .filter(|r| r.memory_class == RegionMemoryClass::Ram)
            .fold(0u64, |acc, r| acc.saturating_add(r.old_used_bytes));
        let filtered_ram_new = filtered_regions
            .iter()
            .filter(|r| r.memory_class == RegionMemoryClass::Ram)
            .fold(0u64, |acc, r| acc.saturating_add(r.new_used_bytes));
        let filtered_ram_delta = signed_byte_delta(filtered_ram_old, filtered_ram_new);
        let _ = writeln!(
            out,
            "Filtered totals: flash={} B ({} B), ram={} B ({} B)",
            filtered_flash_new,
            format_signed_bytes_i128(filtered_flash_delta),
            filtered_ram_new,
            format_signed_bytes_i128(filtered_ram_delta)
        );
        let _ = writeln!(
            out,
            "Overall totals: flash={} B ({} B), ram={} B ({} B)",
            diff.total_flash_new,
            format_signed_bytes(diff.total_flash_delta),
            diff.total_ram_new,
            format_signed_bytes(diff.total_ram_delta)
        );
    }

    if opts.group_by != GroupBy::Region {
        let grouped = diff.grouped_diffs(opts);
        let group_col = opts.group_by.column_header();
        let gw = grouped
            .iter()
            .map(|g| g.name.len())
            .max()
            .unwrap_or(6)
            .max(group_col.len());
        let _ = writeln!(out, "Usage deltas grouped by {}:", opts.group_by.as_str());
        let _ = writeln!(
            out,
            "{:<gw$}  {:>10}  {:>10}  {:>10}  {:>9}  {:<9}",
            group_col, "Old (B)", "New (B)", "Delta (B)", "Growth %", "Status"
        );
        let _ = writeln!(
            out,
            "{:-<gw$}  {:-<10}  {:-<10}  {:-<10}  {:-<9}  {:-<9}",
            "", "", "", "", "", ""
        );
        for g in &grouped {
            let growth_str = match g.growth_percent {
                Some(pct) => format_signed_pct(pct),
                None => "n/a".to_string(),
            };
            let _ = writeln!(
                out,
                "{:<gw$}  {:>10}  {:>10}  {:>10}  {:>9}  {:<9}",
                g.name,
                g.old_bytes,
                g.new_bytes,
                format_signed_bytes(g.delta_bytes),
                growth_str,
                g.status.as_str()
            );
        }
    }

    if opts.show_sections {
        let filtered_secs: Vec<&SectionDiff> = diff
            .sections
            .iter()
            .filter(|s| opts.matches_region(&s.region))
            .collect();
        if !filtered_secs.is_empty() {
            let _ = writeln!(out, "Section deltas ({}):", filtered_secs.len());
            for s in filtered_secs {
                let _ = writeln!(
                    out,
                    "  {:<12} [{:<3}] {:<22} {:<7} {:>8} -> {:>8} B ({:>8} B)",
                    s.region,
                    s.placement.as_str(),
                    s.section,
                    s.status.as_str(),
                    s.old_size,
                    s.new_size,
                    format_signed_bytes(s.delta_bytes)
                );
            }
        }
    }

    if opts.show_symbols {
        if diff.has_symbol_diff {
            let filtered_syms: Vec<&SymbolDiff> = diff
                .symbols
                .iter()
                .filter(|s| opts.matches_region(&s.region))
                .collect();
            if filtered_syms.is_empty() {
                let _ = writeln!(out, "Symbol deltas: none");
            } else {
                let total = filtered_syms.len();
                let limit = opts.top.unwrap_or(total).min(total);
                if limit < total {
                    let _ = writeln!(out, "Symbol deltas (showing top {} of {}):", limit, total);
                } else {
                    let _ = writeln!(out, "Symbol deltas ({}):", total);
                }
                for sym in filtered_syms.into_iter().take(limit) {
                    let file_suffix = sym
                        .file
                        .as_deref()
                        .map(|f| format!("  ({f})"))
                        .unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "  {:<12} [{:<3}] {:<6} {:<18} {:<26} {:<7} {:>8} -> {:>8} B ({:>8} B){}",
                        sym.region,
                        sym.placement.as_str(),
                        sym.kind.as_str(),
                        sym.section,
                        display_symbol_diff_name(sym, opts.demangle),
                        sym.status.as_str(),
                        sym.old_size,
                        sym.new_size,
                        format_signed_bytes(sym.delta_bytes),
                        file_suffix
                    );
                }
            }
        } else {
            let _ = writeln!(
                out,
                "Symbol deltas: unavailable (missing .symtab or symbol data in baseline/current)"
            );
        }
    }

    if let Some(ev) = eval {
        if ev.passed {
            let _ = writeln!(out, "Budget status: PASS");
        } else {
            let _ = writeln!(
                out,
                "Budget status: FAIL ({} violation(s))",
                ev.violations.len()
            );
            for v in &ev.violations {
                let _ = writeln!(out, "  FAIL [{}]: {}", v.region, v.message);
            }
        }
    }

    out
}

/// Render a deterministic, byte-identical JSON diff report.
pub fn render_diff_json(
    diff: &DiffReport,
    baseline_label: &str,
    current_label: &str,
    source_label: &str,
    opts: &RenderOptions,
    eval: &BudgetEvaluation,
) -> String {
    let mut root = BTreeMap::new();
    root.insert(
        "tool".to_string(),
        JsonValue::String("rustauto-size".to_string()),
    );
    root.insert("mode".to_string(), JsonValue::String("diff".to_string()));
    root.insert(
        "arch".to_string(),
        JsonValue::String(arch_str(diff.arch).to_string()),
    );
    root.insert(
        "baseline".to_string(),
        JsonValue::String(baseline_label.to_string()),
    );
    root.insert(
        "current".to_string(),
        JsonValue::String(current_label.to_string()),
    );
    root.insert(
        "memory_source".to_string(),
        JsonValue::String(source_label.to_string()),
    );
    root.insert(
        "has_symbol_diff".to_string(),
        JsonValue::Bool(diff.has_symbol_diff),
    );
    root.insert(
        "total_flash_old_bytes".to_string(),
        JsonValue::Number(diff.total_flash_old as i64),
    );
    root.insert(
        "total_flash_new_bytes".to_string(),
        JsonValue::Number(diff.total_flash_new as i64),
    );
    root.insert(
        "total_flash_delta_bytes".to_string(),
        JsonValue::Number(diff.total_flash_delta),
    );
    root.insert(
        "total_ram_old_bytes".to_string(),
        JsonValue::Number(diff.total_ram_old as i64),
    );
    root.insert(
        "total_ram_new_bytes".to_string(),
        JsonValue::Number(diff.total_ram_new as i64),
    );
    root.insert(
        "total_ram_delta_bytes".to_string(),
        JsonValue::Number(diff.total_ram_delta),
    );
    root.insert("budget_passed".to_string(), JsonValue::Bool(eval.passed));

    if !opts.warnings.is_empty() {
        root.insert(
            "warnings".to_string(),
            JsonValue::Array(
                opts.warnings
                    .iter()
                    .map(|w| JsonValue::String(w.clone()))
                    .collect(),
            ),
        );
    }

    let violations_json: Vec<JsonValue> = eval
        .violations
        .iter()
        .map(|v| {
            let mut m = BTreeMap::new();
            m.insert("region".to_string(), JsonValue::String(v.region.clone()));
            m.insert("message".to_string(), JsonValue::String(v.message.clone()));
            JsonValue::Object(m)
        })
        .collect();
    root.insert(
        "budget_violations".to_string(),
        JsonValue::Array(violations_json),
    );

    let regions_json: Vec<JsonValue> = diff
        .regions
        .iter()
        .filter(|r| opts.matches_region(&r.name))
        .map(|r| {
            let mut m = BTreeMap::new();
            m.insert("name".to_string(), JsonValue::String(r.name.clone()));
            m.insert(
                "total_bytes".to_string(),
                JsonValue::Number(r.total_bytes as i64),
            );
            m.insert(
                "old_used_bytes".to_string(),
                JsonValue::Number(r.old_used_bytes as i64),
            );
            m.insert(
                "new_used_bytes".to_string(),
                JsonValue::Number(r.new_used_bytes as i64),
            );
            m.insert("delta_bytes".to_string(), JsonValue::Number(r.delta_bytes));
            m.insert(
                "old_percent".to_string(),
                JsonValue::Float(round_pct_2(r.old_percent)),
            );
            m.insert(
                "new_percent".to_string(),
                JsonValue::Float(round_pct_2(r.new_percent)),
            );
            m.insert(
                "delta_percent".to_string(),
                JsonValue::Float(round_pct_2(r.delta_percent)),
            );
            m.insert(
                "growth_percent".to_string(),
                match r.growth_percent {
                    Some(g) => JsonValue::Float(round_pct_2(g)),
                    None => JsonValue::Null,
                },
            );
            JsonValue::Object(m)
        })
        .collect();
    root.insert("regions".to_string(), JsonValue::Array(regions_json));

    let sections_json: Vec<JsonValue> = diff
        .sections
        .iter()
        .filter(|s| opts.matches_region(&s.region))
        .map(|s| {
            let mut m = BTreeMap::new();
            m.insert("region".to_string(), JsonValue::String(s.region.clone()));
            m.insert("section".to_string(), JsonValue::String(s.section.clone()));
            m.insert(
                "placement".to_string(),
                JsonValue::String(s.placement.as_str().to_string()),
            );
            m.insert(
                "status".to_string(),
                JsonValue::String(s.status.as_str().to_string()),
            );
            m.insert(
                "old_bytes".to_string(),
                JsonValue::Number(s.old_size as i64),
            );
            m.insert(
                "new_bytes".to_string(),
                JsonValue::Number(s.new_size as i64),
            );
            m.insert("delta_bytes".to_string(), JsonValue::Number(s.delta_bytes));
            JsonValue::Object(m)
        })
        .collect();
    root.insert("sections".to_string(), JsonValue::Array(sections_json));

    if opts.show_symbols {
        let filtered_syms: Vec<&SymbolDiff> = diff
            .symbols
            .iter()
            .filter(|s| opts.matches_region(&s.region))
            .collect();
        let limit = opts
            .top
            .unwrap_or(filtered_syms.len())
            .min(filtered_syms.len());
        let symbols_json: Vec<JsonValue> = filtered_syms
            .into_iter()
            .take(limit)
            .map(|sym| {
                let mut m = BTreeMap::new();
                m.insert("region".to_string(), JsonValue::String(sym.region.clone()));
                m.insert(
                    "section".to_string(),
                    JsonValue::String(sym.section.clone()),
                );
                m.insert(
                    "placement".to_string(),
                    JsonValue::String(sym.placement.as_str().to_string()),
                );
                m.insert(
                    "kind".to_string(),
                    JsonValue::String(sym.kind.as_str().to_string()),
                );
                m.insert("name".to_string(), JsonValue::String(sym.name.clone()));
                if let Some(d) = &sym.demangled_name {
                    m.insert("demangled_name".to_string(), JsonValue::String(d.clone()));
                }
                if let Some(c) = &sym.crate_name {
                    m.insert("crate_name".to_string(), JsonValue::String(c.clone()));
                }
                m.insert(
                    "status".to_string(),
                    JsonValue::String(sym.status.as_str().to_string()),
                );
                m.insert(
                    "old_bytes".to_string(),
                    JsonValue::Number(sym.old_size as i64),
                );
                m.insert(
                    "new_bytes".to_string(),
                    JsonValue::Number(sym.new_size as i64),
                );
                m.insert(
                    "delta_bytes".to_string(),
                    JsonValue::Number(sym.delta_bytes),
                );
                if let Some(f) = &sym.file {
                    m.insert("file".to_string(), JsonValue::String(f.clone()));
                }
                JsonValue::Object(m)
            })
            .collect();
        root.insert("symbols".to_string(), JsonValue::Array(symbols_json));
    }

    if opts.group_by != GroupBy::Region {
        let grouped = diff.grouped_diffs(opts);
        root.insert(
            "group_by".to_string(),
            JsonValue::String(opts.group_by.as_str().to_string()),
        );
        let groups_json: Vec<JsonValue> = grouped
            .into_iter()
            .map(|g| {
                let mut gm = BTreeMap::new();
                gm.insert("name".to_string(), JsonValue::String(g.name));
                gm.insert(
                    "old_bytes".to_string(),
                    JsonValue::Number(g.old_bytes as i64),
                );
                gm.insert(
                    "new_bytes".to_string(),
                    JsonValue::Number(g.new_bytes as i64),
                );
                gm.insert("delta_bytes".to_string(), JsonValue::Number(g.delta_bytes));
                gm.insert(
                    "growth_percent".to_string(),
                    match g.growth_percent {
                        Some(pct) => JsonValue::Float(round_pct_2(pct)),
                        None => JsonValue::Null,
                    },
                );
                gm.insert(
                    "status".to_string(),
                    JsonValue::String(g.status.as_str().to_string()),
                );
                JsonValue::Object(gm)
            })
            .collect();
        root.insert("groups".to_string(), JsonValue::Array(groups_json));
    }

    JsonValue::Object(root).to_json_pretty()
}

/// Render a deterministic, byte-identical CSV diff report.
pub fn render_diff_csv(diff: &DiffReport, opts: &RenderOptions) -> String {
    let mut out = String::new();
    if opts.group_by != GroupBy::Region {
        let _ = writeln!(
            out,
            "{},status,old_bytes,new_bytes,delta_bytes,growth_percent",
            opts.group_by.as_str()
        );
        for g in diff.grouped_diffs(opts) {
            let growth_str = match g.growth_percent {
                Some(pct) => format!("{pct:.2}"),
                None => String::new(),
            };
            let _ = writeln!(
                out,
                "{},{},{},{},{},{}",
                csv_escape(&g.name),
                g.status.as_str(),
                g.old_bytes,
                g.new_bytes,
                g.delta_bytes,
                growth_str
            );
        }
    } else if opts.show_symbols && diff.has_symbol_diff {
        out.push_str(
            "region,section,placement,kind,symbol,file,status,old_bytes,new_bytes,delta_bytes\n",
        );
        let filtered: Vec<&SymbolDiff> = diff
            .symbols
            .iter()
            .filter(|s| opts.matches_region(&s.region))
            .collect();
        let limit = opts.top.unwrap_or(filtered.len()).min(filtered.len());
        for sym in filtered.into_iter().take(limit) {
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{},{},{},{}",
                csv_escape(&sym.region),
                csv_escape(&sym.section),
                sym.placement.as_str(),
                sym.kind.as_str(),
                csv_escape(display_symbol_diff_name(sym, opts.demangle)),
                csv_escape(sym.file.as_deref().unwrap_or("")),
                sym.status.as_str(),
                sym.old_size,
                sym.new_size,
                sym.delta_bytes
            );
        }
    } else if opts.show_sections {
        out.push_str("region,section,placement,status,old_bytes,new_bytes,delta_bytes\n");
        for s in diff
            .sections
            .iter()
            .filter(|s| opts.matches_region(&s.region))
        {
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{}",
                csv_escape(&s.region),
                csv_escape(&s.section),
                s.placement.as_str(),
                s.status.as_str(),
                s.old_size,
                s.new_size,
                s.delta_bytes
            );
        }
    } else {
        out.push_str(
            "region,old_bytes,new_bytes,delta_bytes,total_bytes,old_percent,new_percent,delta_percent,growth_percent\n",
        );
        for r in diff.regions.iter().filter(|r| opts.matches_region(&r.name)) {
            let growth_str = match r.growth_percent {
                Some(g) => format!("{g:.2}"),
                None => String::new(),
            };
            let _ = writeln!(
                out,
                "{},{},{},{},{},{:.2},{:.2},{:.2},{}",
                csv_escape(&r.name),
                r.old_used_bytes,
                r.new_used_bytes,
                r.delta_bytes,
                r.total_bytes,
                r.old_percent,
                r.new_percent,
                r.delta_percent,
                growth_str
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_max_usage_specs_and_rejects_invalid() {
        assert_eq!(
            parse_max_usage_spec("PFLASH0:80%").unwrap(),
            (
                "PFLASH0".to_string(),
                RegionBudget {
                    max_bytes: None,
                    max_percent: Some(80.0),
                    max_delta_bytes: None,
                    max_delta_percent: None,
                }
            )
        );
        assert_eq!(
            parse_max_usage_spec("DSPR0:64K").unwrap(),
            (
                "DSPR0".to_string(),
                RegionBudget {
                    max_bytes: Some(64 * 1024),
                    max_percent: None,
                    max_delta_bytes: None,
                    max_delta_percent: None,
                }
            )
        );
        assert!(parse_max_usage_spec("PFLASH0").is_err());
        assert!(parse_max_usage_spec(":80%").is_err());
        assert!(parse_max_usage_spec("PFLASH0:101%").is_err());
        assert!(parse_max_usage_spec("PFLASH0:-5%").is_err());
    }

    #[test]
    fn parses_max_delta_specs_and_budget_json_delta_fields() {
        assert_eq!(
            parse_max_delta_spec("PFLASH0:+4K").unwrap(),
            (
                "PFLASH0".to_string(),
                RegionBudget {
                    max_bytes: None,
                    max_percent: None,
                    max_delta_bytes: Some(4096),
                    max_delta_percent: None,
                }
            )
        );
        assert_eq!(
            parse_max_delta_spec("DSPR0:5.5%").unwrap(),
            (
                "DSPR0".to_string(),
                RegionBudget {
                    max_bytes: None,
                    max_percent: None,
                    max_delta_bytes: None,
                    max_delta_percent: Some(5.5),
                }
            )
        );
        assert!(parse_max_delta_spec("PFLASH0:-10%").is_err());
        assert!(parse_max_delta_spec("PFLASH0").is_err());

        let cfg = parse_budget_json(
            r#"{
                "regions": {
                    "PFLASH0": { "max_delta_bytes": "8K", "max_delta_percent": 10.0 },
                    "DSPR0": { "max_bytes": 65536, "max_delta_bytes": 1024 }
                }
            }"#,
        )
        .unwrap();
        assert_eq!(cfg.regions["PFLASH0"].max_delta_bytes, Some(8192));
        assert_eq!(cfg.regions["PFLASH0"].max_delta_percent, Some(10.0));
        assert_eq!(cfg.regions["DSPR0"].max_bytes, Some(65536));
        assert_eq!(cfg.regions["DSPR0"].max_delta_bytes, Some(1024));
    }

    #[test]
    fn parses_budget_json_and_rejects_unknown_keys() {
        let cfg = parse_budget_json(
            r#"{
                "regions": {
                    "PFLASH0": { "max_bytes": 2097152, "max_percent": 80.0 },
                    "DSPR0": "75%",
                    "PSPR0": 32768
                },
                "fail_on_unmapped": true
            }"#,
        )
        .unwrap();
        assert!(cfg.fail_on_unmapped);
        assert_eq!(cfg.regions["PFLASH0"].max_bytes, Some(2_097_152));
        assert_eq!(cfg.regions["PFLASH0"].max_percent, Some(80.0));
        assert_eq!(cfg.regions["DSPR0"].max_percent, Some(75.0));
        assert_eq!(cfg.regions["PSPR0"].max_bytes, Some(32768));

        assert!(parse_budget_json(r#"{"unknown": 1}"#).is_err());
        assert!(parse_budget_json(r#"{"regions": {"PFLASH0": {}}}"#).is_err());
    }

    #[test]
    fn loads_embedded_profiles_for_tricore_and_rh850() {
        let (name3, r3) = load_profile_regions(None, Architecture::TriCore, None).unwrap();
        assert_eq!(name3, "tricore-tc3xx");
        assert!(r3.iter().any(|r| r.name == "PFLASH0"));

        let (name4, r4) =
            load_profile_regions(Some("tricore-tc4xx"), Architecture::TriCore, None).unwrap();
        assert_eq!(name4, "tricore-tc4xx");
        assert!(r4.iter().any(|r| r.name == "PFLASH00"));

        let (name_rh, r_rh) = load_profile_regions(None, Architecture::Rh850, None).unwrap();
        assert_eq!(name_rh, "rh850-u2x");
        assert!(r_rh.iter().any(|r| r.name == "CFLASH"));
    }

    #[test]
    fn csv_escape_neutralizes_formula_prefixes_and_preserves_quoting() {
        // Normal strings and RFC 4180 delimiters without formula triggers.
        assert_eq!(csv_escape(""), "");
        assert_eq!(csv_escape(".text"), ".text");
        assert_eq!(csv_escape("PFLASH0"), "PFLASH0");
        assert_eq!(csv_escape("  normal_indented"), "  normal_indented");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");

        // Direct formula trigger characters.
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("+1+1"), "'+1+1");
        assert_eq!(csv_escape("-1+1"), "'-1+1");
        assert_eq!(csv_escape("@SUM"), "'@SUM");
        assert_eq!(csv_escape("\t=1+1"), "'\t=1+1");
        assert_eq!(csv_escape("\tfoo"), "'\tfoo");
        assert_eq!(csv_escape("\r=1+1"), "\"'\r=1+1\"");
        assert_eq!(csv_escape("\rfoo"), "\"'\rfoo\"");

        // Whitespace-prefixed formula triggers.
        assert_eq!(csv_escape("  =1+1"), "'  =1+1");
        assert_eq!(csv_escape(" +cmd"), "' +cmd");
        assert_eq!(csv_escape("\n=1+1"), "\"'\n=1+1\"");

        // Formula triggers combined with RFC 4180 quoting characters.
        assert_eq!(csv_escape("@SUM(1,1)"), "\"'@SUM(1,1)\"");
        assert_eq!(csv_escape("=a,\"b\""), "\"'=a,\"\"b\"\"\"");
    }

    #[test]
    fn render_csv_neutralizes_string_fields_and_preserves_numeric_columns() {
        use rustauto_elf::{PlacementKind, RegionUsage, SectionPlacement, UnmappedSection};

        let report = MemoryUsageReport {
            arch: Architecture::TriCore,
            entry: 0x8000_0000,
            regions: vec![RegionUsage {
                region: MemoryRegion {
                    name: "+FLASH".to_string(),
                    attributes: "  =rx".to_string(),
                    origin: 0x8000_0000,
                    length: 1024,
                },
                used_bytes: 16,
                free_bytes: 1008,
                overflow_bytes: 0,
                used_percent: 1.5625,
                sections: vec![SectionPlacement {
                    name: "=1+1".to_string(),
                    sh_type: 1,
                    sh_flags: 2,
                    vma: 0x8000_0000,
                    lma: 0x8000_0000,
                    size: 16,
                    placement: PlacementKind::Vma,
                }],
                symbols: Vec::new(),
            }],
            unmapped_sections: vec![UnmappedSection {
                name: "@UNMAPPED,\"x\"".to_string(),
                vma: 0x9000_0000,
                lma: 0x9000_0000,
                size: 32,
                placement: PlacementKind::Vma,
            }],
            unmapped_symbols: Vec::new(),
            has_symtab: false,
            has_debug_info: false,
            total_flash_used: 16,
            total_ram_used: 0,
        };

        let sections_csv = render_csv(&report, true);
        assert_eq!(
            sections_csv,
            concat!(
                "region,section,placement,vma,lma,size_bytes\n",
                "'+FLASH,'=1+1,VMA,0x80000000,0x80000000,16\n",
                "UNMAPPED,\"'@UNMAPPED,\"\"x\"\"\",VMA,0x90000000,0x90000000,32\n",
            )
        );

        let regions_csv = render_csv(&report, false);
        assert_eq!(
            regions_csv,
            concat!(
                "region,attributes,origin,used_bytes,total_bytes,free_bytes,used_percent\n",
                "'+FLASH,'  =rx,0x80000000,16,1024,1008,1.56\n",
            )
        );
    }

    fn sample_report(pflash_used: u64, dspr_used: u64, sym_count: usize) -> MemoryUsageReport {
        let symbols: Vec<SymbolPlacement> = (0..sym_count)
            .map(|i| SymbolPlacement {
                name: format!("fn_{i}"),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0000 + (i as u64) * 64,
                size: 64,
                file: None,
                aliases: Vec::new(),
            })
            .collect();

        MemoryUsageReport {
            arch: Architecture::TriCore,
            entry: 0x8000_0000,
            has_symtab: sym_count > 0,
            has_debug_info: false,
            regions: vec![
                RegionUsage {
                    region: MemoryRegion {
                        name: "PFLASH0".to_string(),
                        origin: 0x8000_0000,
                        length: 65536,
                        attributes: "rx".to_string(),
                    },
                    used_bytes: pflash_used,
                    free_bytes: 65536u64.saturating_sub(pflash_used),
                    overflow_bytes: pflash_used.saturating_sub(65536),
                    used_percent: (pflash_used as f64 / 65536.0) * 100.0,
                    sections: Vec::new(),
                    symbols,
                },
                RegionUsage {
                    region: MemoryRegion {
                        name: "DSPR0".to_string(),
                        origin: 0x7000_0000,
                        length: 16384,
                        attributes: "rw".to_string(),
                    },
                    used_bytes: dspr_used,
                    free_bytes: 16384u64.saturating_sub(dspr_used),
                    overflow_bytes: dspr_used.saturating_sub(16384),
                    used_percent: (dspr_used as f64 / 16384.0) * 100.0,
                    sections: Vec::new(),
                    symbols: Vec::new(),
                },
            ],
            unmapped_sections: Vec::new(),
            unmapped_symbols: Vec::new(),
            total_flash_used: pflash_used,
            total_ram_used: dspr_used,
        }
    }

    #[test]
    fn evaluate_budgets_fails_closed_when_delta_rules_lack_baseline() {
        let report = sample_report(4096, 1024, 0);
        let cfg = parse_budget_json(
            r#"{
                "regions": {
                    "PFLASH0": { "max_bytes": 65536, "max_delta_bytes": "4K" },
                    "DSPR0": { "max_delta_percent": 5.0 }
                }
            }"#,
        )
        .unwrap();

        let eval = evaluate_budgets(&report, &cfg);
        assert!(!eval.passed);
        assert_eq!(eval.violations.len(), 2);
        assert!(
            eval.violations.iter().any(|v| {
                v.region == "PFLASH0"
                    && v.message.contains("max_delta_bytes")
                    && v.message.contains("--baseline")
            }),
            "{:?}",
            eval.violations
        );
        assert!(
            eval.violations.iter().any(|v| {
                v.region == "DSPR0"
                    && v.message.contains("max_delta_percent")
                    && v.message.contains("diff <old> <new>")
            }),
            "{:?}",
            eval.violations
        );
    }

    #[test]
    fn diff_table_csv_and_budget_messages_expose_cap_and_growth_percent() {
        let old = sample_report(1000, 0, 0);
        let new = sample_report(1500, 256, 0);
        let diff = compute_diff(&old, &new);

        let table = render_diff_table(
            &diff,
            "old.elf",
            "new.elf",
            "memory.x",
            &RenderOptions::default(),
            None,
        );
        assert!(
            table.contains("Cap %") && table.contains("Growth %"),
            "{table}"
        );
        assert!(table.contains("+50.00%"), "{table}");
        assert!(table.contains("n/a"), "{table}");

        let csv = render_diff_csv(&diff, &RenderOptions::default());
        assert!(
            csv.starts_with(
                "region,old_bytes,new_bytes,delta_bytes,total_bytes,old_percent,new_percent,delta_percent,growth_percent\n"
            ),
            "{csv}"
        );
        assert!(
            csv.contains("PFLASH0,1000,1500,500,65536,1.53,2.29,0.76,50.00\n"),
            "{csv}"
        );
        assert!(
            csv.contains("DSPR0,0,256,256,16384,0.00,1.56,1.56,\n"),
            "{csv}"
        );

        let cfg = parse_budget_json(
            r#"{"regions": {"PFLASH0": {"max_delta_percent": 10.0}, "DSPR0": {"max_delta_percent": 10.0}}}"#,
        )
        .unwrap();
        let eval = evaluate_diff_budgets(&new, &diff, &cfg);
        assert!(!eval.passed);
        assert!(
            eval.violations
                .iter()
                .any(|v| v.region == "PFLASH0" && v.message.contains("relative growth")),
            "{:?}",
            eval.violations
        );
        assert!(
            eval.violations
                .iter()
                .any(|v| v.region == "DSPR0" && v.message.contains("relative growth n/a")),
            "{:?}",
            eval.violations
        );
    }

    #[test]
    fn json_snapshot_filters_reject_partial_and_accept_unfiltered_or_legacy() {
        let report = sample_report(4096, 1024, 4);
        let eval = BudgetEvaluation {
            passed: true,
            violations: Vec::new(),
        };

        // Unfiltered JSON has snapshot_filters.is_partial == false and parses cleanly.
        let full_json = render_json_with_options(
            &report,
            "memory.x",
            &RenderOptions {
                show_symbols: true,
                ..RenderOptions::default()
            },
            &eval,
        );
        assert!(full_json.contains("\"snapshot_filters\""), "{full_json}");
        assert!(full_json.contains("\"is_partial\": false"), "{full_json}");
        assert!(parse_size_report_json(&full_json).is_ok());

        // Region-filtered JSON sets is_partial == true and is rejected.
        let region_filtered = render_json_with_options(
            &report,
            "memory.x",
            &RenderOptions {
                regions: vec!["PFLASH0".to_string()],
                ..RenderOptions::default()
            },
            &eval,
        );
        assert!(
            region_filtered.contains("\"is_partial\": true"),
            "{region_filtered}"
        );
        let err = parse_size_report_json(&region_filtered).unwrap_err();
        assert!(
            err.contains("partial snapshot") && err.contains("--region") && err.contains("--top"),
            "{err}"
        );

        // Top-truncated JSON sets is_partial == true and is rejected.
        let top_truncated = render_json_with_options(
            &report,
            "memory.x",
            &RenderOptions {
                show_symbols: true,
                top: Some(2),
                ..RenderOptions::default()
            },
            &eval,
        );
        assert!(
            top_truncated.contains("\"is_partial\": true"),
            "{top_truncated}"
        );
        assert!(parse_size_report_json(&top_truncated).is_err());

        // Legacy JSON without snapshot_filters remains accepted.
        let legacy_json = r#"{
            "tool": "rustauto-size",
            "arch": "tricore",
            "entry": "0x80000000",
            "regions": [
                { "name": "PFLASH0", "attributes": "rx", "origin": "0x80000000", "total_bytes": 65536, "used_bytes": 4096 }
            ]
        }"#;
        assert!(parse_size_report_json(legacy_json).is_ok());
    }

    #[test]
    fn validate_region_filters_reports_unknown_and_lists_available() {
        assert!(validate_region_filters(&[], &["PFLASH0", "DSPR0"]).is_ok());
        assert!(validate_region_filters(&["PFLASH0".to_string()], &["PFLASH0", "DSPR0"]).is_ok());
        let err =
            validate_region_filters(&["BOGUS".to_string()], &["PFLASH0", "DSPR0"]).unwrap_err();
        assert!(
            err.contains("BOGUS") && err.contains("PFLASH0") && err.contains("DSPR0"),
            "{err}"
        );
    }

    #[test]
    fn render_json_clamps_oversized_top_without_negative_wrap() {
        let report = sample_report(4096, 1024, 2);
        let eval = BudgetEvaluation {
            passed: true,
            violations: Vec::new(),
        };
        let json = render_json_with_options(
            &report,
            "memory.x",
            &RenderOptions {
                top: Some(usize::MAX),
                ..RenderOptions::default()
            },
            &eval,
        );
        assert!(
            !json.contains("\"top\": -"),
            "oversized top must not wrap negative: {json}"
        );
        let expected = format!("\"top\": {}", i64::try_from(usize::MAX).unwrap_or(i64::MAX));
        assert!(json.contains(&expected), "expected {expected} in:\n{json}");
    }

    #[test]
    fn render_diff_table_separates_filtered_flash_and_ram_totals_without_overflow() {
        let old = sample_report(1000, 200, 0);
        let new = sample_report(1500, 500, 0);
        let diff = compute_diff(&old, &new);

        let mixed_table = render_diff_table(
            &diff,
            "old.elf",
            "new.elf",
            "memory.x",
            &RenderOptions {
                regions: vec!["PFLASH0".to_string(), "DSPR0".to_string()],
                ..RenderOptions::default()
            },
            None,
        );
        assert!(
            mixed_table.contains("Filtered totals: flash=1500 B (+500 B), ram=500 B (+300 B)"),
            "{mixed_table}"
        );

        let flash_only = render_diff_table(
            &diff,
            "old.elf",
            "new.elf",
            "memory.x",
            &RenderOptions {
                regions: vec!["PFLASH0".to_string()],
                ..RenderOptions::default()
            },
            None,
        );
        assert!(
            flash_only.contains("Filtered totals: flash=1500 B (+500 B), ram=0 B (0 B)"),
            "{flash_only}"
        );
        assert!(
            flash_only.contains("Overall totals: flash=1500 B (+500 B), ram=500 B (+300 B)"),
            "{flash_only}"
        );

        // Verify i128 signed delta handles full u64 range without wrapping.
        assert_eq!(
            format_signed_bytes_i128(signed_byte_delta(0, u64::MAX)),
            format!("+{}", u64::MAX)
        );
        assert_eq!(
            format_signed_bytes_i128(signed_byte_delta(u64::MAX, 0)),
            format!("-{}", u64::MAX)
        );
    }

    #[test]
    fn compute_diff_with_options_skips_symbols_and_merges_borrowed_keys_accurately() {
        let mut old = sample_report(1024, 256, 0);
        old.has_symtab = true;
        old.regions[0].sections.push(SectionPlacement {
            name: ".text".to_string(),
            sh_type: 1,
            sh_flags: 6,
            vma: 0x8000_0000,
            lma: 0x8000_0000,
            size: 1024,
            placement: PlacementKind::Vma,
        });
        old.regions[0].sections.push(SectionPlacement {
            name: ".rodata".to_string(),
            sh_type: 1,
            sh_flags: 2,
            vma: 0x8000_0400,
            lma: 0x8000_0400,
            size: 128,
            placement: PlacementKind::Vma,
        });
        old.regions[0].symbols = vec![
            SymbolPlacement {
                name: "unchanged_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0000,
                size: 100,
                file: Some("core.c".to_string()),
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "grown_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0100,
                size: 64,
                file: Some("old_file.c".to_string()),
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "removed_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0200,
                size: 80,
                file: Some("legacy.c".to_string()),
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "dup_obj".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Object,
                section: ".rodata".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0400,
                size: 16,
                file: None,
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "dup_obj".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Object,
                section: ".rodata".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0410,
                size: 24,
                file: Some("tables.c".to_string()),
                aliases: Vec::new(),
            },
        ];

        let mut new = sample_report(1280, 256, 0);
        new.has_symtab = true;
        new.regions[0].sections.push(SectionPlacement {
            name: ".text".to_string(),
            sh_type: 1,
            sh_flags: 6,
            vma: 0x8000_0000,
            lma: 0x8000_0000,
            size: 1280,
            placement: PlacementKind::Vma,
        });
        new.regions[0].sections.push(SectionPlacement {
            name: ".rodata".to_string(),
            sh_type: 1,
            sh_flags: 2,
            vma: 0x8000_0500,
            lma: 0x8000_0500,
            size: 128,
            placement: PlacementKind::Vma,
        });
        new.regions[0].symbols = vec![
            SymbolPlacement {
                name: "unchanged_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0000,
                size: 100,
                file: Some("core.c".to_string()),
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "grown_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0100,
                size: 192,
                file: None,
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "added_fn".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Func,
                section: ".text".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0300,
                size: 128,
                file: Some("feature.c".to_string()),
                aliases: Vec::new(),
            },
            SymbolPlacement {
                name: "dup_obj".to_string(),
                demangled_name: None,
                crate_name: None,
                kind: SymbolKind::Object,
                section: ".rodata".to_string(),
                placement: PlacementKind::Vma,
                addr: 0x8000_0500,
                size: 20,
                file: None,
                aliases: Vec::new(),
            },
        ];

        let with_syms = compute_diff(&old, &new);
        let without_syms = compute_diff_with_options(&old, &new, false);

        assert!(with_syms.has_symbol_diff);
        assert!(without_syms.has_symbol_diff);
        assert_eq!(without_syms.regions, with_syms.regions);
        assert_eq!(without_syms.sections, with_syms.sections);
        assert!(without_syms.symbols.is_empty());

        // Only `.text` changed; `.rodata` was unchanged and must be omitted.
        assert_eq!(with_syms.sections.len(), 1);
        assert_eq!(with_syms.sections[0].section, ".text");
        assert_eq!(with_syms.sections[0].delta_bytes, 256);

        // Expected symbol diffs ordered by |delta| desc, delta desc, name asc:
        // added_fn (+128), grown_fn (+128), removed_fn (-80), dup_obj (-20).
        // `unchanged_fn` is omitted.
        let names: Vec<&str> = with_syms.symbols.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["added_fn", "grown_fn", "removed_fn", "dup_obj"]);
        assert_eq!(with_syms.symbols[0].status, DiffStatus::Added);
        assert_eq!(with_syms.symbols[0].file.as_deref(), Some("feature.c"));
        // `grown_fn` inherits old file when new file is None.
        assert_eq!(with_syms.symbols[1].status, DiffStatus::Grown);
        assert_eq!(with_syms.symbols[1].file.as_deref(), Some("old_file.c"));
        assert_eq!(with_syms.symbols[2].status, DiffStatus::Removed);
        // `dup_obj` aggregated 16 + 24 = 40 in old vs 20 in new -> -20, inheriting "tables.c".
        assert_eq!(with_syms.symbols[3].old_size, 40);
        assert_eq!(with_syms.symbols[3].new_size, 20);
        assert_eq!(with_syms.symbols[3].delta_bytes, -20);
        assert_eq!(with_syms.symbols[3].status, DiffStatus::Shrunk);
        assert_eq!(with_syms.symbols[3].file.as_deref(), Some("tables.c"));
    }
}
