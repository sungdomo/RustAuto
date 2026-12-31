use rustauto_elf::memory::parse_ld_size_literal;
use rustauto_elf::{Architecture, MemoryRegion, MemoryUsageReport, parse_linker_script_memory};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const EMBEDDED_TARGETS_JSON: &str = include_str!("../../../bsp/common/ld/targets.json");
const EMBEDDED_RH850_MEMORY_X: &str = include_str!("../../../bsp/rh850-u2x/memory.x");

/// Maximum usage constraint for a single memory region.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionBudget {
    pub max_bytes: Option<u64>,
    pub max_percent: Option<f64>,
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
        })
    } else {
        let bytes = parse_ld_size_literal(raw)
            .map_err(|e| format!("invalid byte limit '{raw}' in '{context}': {e}"))?;
        Ok(RegionBudget {
            max_bytes: Some(bytes),
            max_percent: None,
        })
    }
}

/// Merge a [`RegionBudget`] override into `config` for `region`.
pub fn merge_region_budget(config: &mut BudgetConfig, region: String, incoming: RegionBudget) {
    let entry = config.regions.entry(region).or_insert(RegionBudget {
        max_bytes: None,
        max_percent: None,
    });
    if incoming.max_bytes.is_some() {
        entry.max_bytes = incoming.max_bytes;
    }
    if incoming.max_percent.is_some() {
        entry.max_percent = incoming.max_percent;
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
            })
        }
        JsonValue::String(s) => parse_limit_str(s.trim(), region),
        JsonValue::Object(map) => {
            let mut max_bytes: Option<u64> = None;
            let mut max_percent: Option<f64> = None;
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
                    other => {
                        return Err(format!(
                            "unknown key '{other}' for region '{region}' (expected 'max_bytes' or 'max_percent')"
                        ));
                    }
                }
            }
            if max_bytes.is_none() && max_percent.is_none() {
                return Err(format!(
                    "region '{region}' budget object must specify 'max_bytes' and/or 'max_percent'"
                ));
            }
            Ok(RegionBudget {
                max_bytes,
                max_percent,
            })
        }
        other => Err(format!(
            "region '{region}' budget must be an integer, string, or object, got {}",
            other.type_name()
        )),
    }
}

/// Evaluate `report` against `budget`, naming every violating or unknown region.
pub fn evaluate_budgets(report: &MemoryUsageReport, budget: &BudgetConfig) -> BudgetEvaluation {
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

/// Render a human-readable per-region memory utilization table.
pub fn render_table(
    report: &MemoryUsageReport,
    source_label: &str,
    show_sections: bool,
    eval: Option<&BudgetEvaluation>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "rustauto-size: {} ({})",
        arch_str(report.arch),
        source_label
    );

    let name_w = report
        .regions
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

    for r in &report.regions {
        let _ = writeln!(
            out,
            "{:<name_w$}  {:>10}  {:>10}  {:>10}  {:>6.2}%",
            r.region.name, r.used_bytes, r.region.length, r.free_bytes, r.used_percent
        );
        if show_sections {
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

    let _ = writeln!(
        out,
        "Totals: flash={} B, ram={} B",
        report.total_flash_used, report.total_ram_used
    );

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

    let regions_json: Vec<JsonValue> = report
        .regions
        .iter()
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
            if show_sections {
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
            JsonValue::Object(m)
        })
        .collect();
    root.insert("regions".to_string(), JsonValue::Array(regions_json));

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

fn csv_escape(field: &str) -> String {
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
    let mut out = String::new();
    if show_sections {
        out.push_str("region,section,placement,vma,lma,size_bytes\n");
        for r in &report.regions {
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
    } else {
        out.push_str("region,attributes,origin,used_bytes,total_bytes,free_bytes,used_percent\n");
        for r in &report.regions {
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
                }
            )
        );
        assert!(parse_max_usage_spec("PFLASH0").is_err());
        assert!(parse_max_usage_spec(":80%").is_err());
        assert!(parse_max_usage_spec("PFLASH0:101%").is_err());
        assert!(parse_max_usage_spec("PFLASH0:-5%").is_err());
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
            }],
            unmapped_sections: vec![UnmappedSection {
                name: "@UNMAPPED,\"x\"".to_string(),
                vma: 0x9000_0000,
                lma: 0x9000_0000,
                size: 32,
                placement: PlacementKind::Vma,
            }],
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
}
