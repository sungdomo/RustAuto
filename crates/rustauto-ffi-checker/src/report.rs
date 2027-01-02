//! Deterministic human-readable text, JSON, CSV, and SARIF 2.1.0 reporters.

use crate::FfiReport;
use crate::policy::AccessKind;
use rustauto_elf::demangle_with_suffix;
use rustauto_targets::json::escape_json_string;
use std::borrow::Cow;
use std::fmt::Write as _;

fn fmt_sym(name: &str, demangle: bool) -> Cow<'_, str> {
    if demangle {
        demangle_with_suffix(name)
    } else {
        Cow::Borrowed(name)
    }
}

fn csv_escape(s: &str) -> String {
    let is_formula_trigger = |c: char| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r');
    let needs_formula_prefix = s.chars().next().is_some_and(is_formula_trigger)
        || s.trim_start()
            .chars()
            .next()
            .is_some_and(is_formula_trigger);
    let neutralized: Cow<'_, str> = if needs_formula_prefix {
        Cow::Owned(format!("'{s}"))
    } else {
        Cow::Borrowed(s)
    };
    if neutralized.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized.into_owned()
    }
}

fn fmt_opt_hex(v: Option<u32>) -> String {
    match v {
        Some(n) => format!("\"0x{n:08x}\""),
        None => "null".to_string(),
    }
}

fn fmt_opt_offset_json(v: Option<u32>) -> String {
    match v {
        Some(n) => format!("\"0x{n:x}\""),
        None => "null".to_string(),
    }
}

#[must_use]
pub fn render_text(report: &FfiReport) -> String {
    render_text_with_options(report, false)
}

#[must_use]
pub fn render_text_with_options(report: &FfiReport, demangle: bool) -> String {
    let mut out = String::new();
    let status = if report.passed() { "PASS" } else { "FAIL" };
    let _ = writeln!(
        out,
        "rustauto-ffi-checker: {} ({}, {} functions) [{}]",
        report.arch,
        report.elf_type,
        report.functions.len(),
        status
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "Summary:");
    let _ = writeln!(out, "  Strict mode:           {}", report.strict);
    let _ = writeln!(out, "  Checked calls:         {}", report.checked_calls);
    let _ = writeln!(out, "  Checked reads:         {}", report.checked_reads);
    let _ = writeln!(out, "  Checked writes:        {}", report.checked_writes);
    let _ = writeln!(
        out,
        "  Gateway calls allowed: {}",
        report.gateway_calls_allowed
    );
    let _ = writeln!(out, "  Policy violations:     {}", report.violations.len());
    let _ = writeln!(
        out,
        "  Unresolved indirects:  {}",
        report.unresolved_indirects.len()
    );
    let _ = writeln!(
        out,
        "  Unresolved stores:     {}",
        report.unresolved_stores.len()
    );
    let _ = writeln!(
        out,
        "  Unclassified symbols:  {}",
        report.unclassified_symbols.len()
    );

    let _ = writeln!(out);
    let _ = writeln!(out, "Violations:");
    if report.violations.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for v in &report.violations {
            let src = fmt_sym(&v.source_symbol, demangle);
            let dst = fmt_sym(&v.target_symbol, demangle);
            let off_s = v.offset.map(|o| format!("+0x{o:x}")).unwrap_or_default();
            let _ = writeln!(
                out,
                "  [{}] {src}{off_s} ({}) -> {dst} ({}) via {}: {}",
                v.access_kind.as_str(),
                v.source_partition,
                v.target_partition,
                v.transfer_kind.as_str(),
                v.reason
            );
        }
    }

    if !report.unresolved_indirects.is_empty()
        || !report.unresolved_stores.is_empty()
        || !report.unclassified_symbols.is_empty()
    {
        let _ = writeln!(out);
        let _ = writeln!(out, "Strict Findings:");
        for u in &report.unresolved_indirects {
            let src = fmt_sym(&u.source_symbol, demangle);
            let part = u.source_partition.as_deref().unwrap_or("UNCLASSIFIED");
            let _ = writeln!(
                out,
                "  [unresolved_indirect] {src}+0x{:x} ({part}) kind={}",
                u.offset,
                u.kind.as_str()
            );
        }
        for s in &report.unresolved_stores {
            let src = fmt_sym(&s.source_symbol, demangle);
            let part = s.source_partition.as_deref().unwrap_or("UNCLASSIFIED");
            let _ = writeln!(
                out,
                "  [unresolved_store] {src}+0x{:x} ({part}) base_reg={}",
                s.offset, s.base_reg
            );
        }
        for sym in &report.unclassified_symbols {
            let d = fmt_sym(sym, demangle);
            let _ = writeln!(out, "  [unclassified_symbol] {d}");
        }
    }

    out
}

#[must_use]
pub fn render_json(report: &FfiReport) -> String {
    render_json_with_options(report, false)
}

#[must_use]
pub fn render_json_with_options(report: &FfiReport, demangle: bool) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    let _ = writeln!(s, "  \"arch\": {},", escape_json_string(&report.arch));
    let _ = writeln!(s, "  \"e_machine\": {},", report.e_machine);
    let _ = writeln!(
        s,
        "  \"elf_type\": {},",
        escape_json_string(&report.elf_type)
    );
    let _ = writeln!(s, "  \"strict\": {},", report.strict);
    let _ = writeln!(s, "  \"passed\": {},", report.passed());
    let _ = writeln!(s, "  \"policy_passed\": {},", report.policy_passed());
    let _ = writeln!(s, "  \"strict_passed\": {},", report.strict_passed());
    let _ = writeln!(s, "  \"function_count\": {},", report.functions.len());
    let _ = writeln!(s, "  \"checked_calls\": {},", report.checked_calls);
    let _ = writeln!(s, "  \"checked_reads\": {},", report.checked_reads);
    let _ = writeln!(s, "  \"checked_writes\": {},", report.checked_writes);
    let _ = writeln!(
        s,
        "  \"gateway_calls_allowed\": {},",
        report.gateway_calls_allowed
    );

    s.push_str("  \"violations\": [\n");
    for (i, v) in report.violations.iter().enumerate() {
        s.push_str("    {\n");
        let _ = writeln!(
            s,
            "      \"source_symbol\": {},",
            escape_json_string(&fmt_sym(&v.source_symbol, demangle))
        );
        let _ = writeln!(
            s,
            "      \"source_partition\": {},",
            escape_json_string(&v.source_partition)
        );
        let _ = writeln!(
            s,
            "      \"target_symbol\": {},",
            escape_json_string(&fmt_sym(&v.target_symbol, demangle))
        );
        let _ = writeln!(
            s,
            "      \"target_partition\": {},",
            escape_json_string(&v.target_partition)
        );
        let _ = writeln!(s, "      \"target_addr\": {},", fmt_opt_hex(v.target_addr));
        let _ = writeln!(s, "      \"offset\": {},", fmt_opt_offset_json(v.offset));
        let _ = writeln!(
            s,
            "      \"access_kind\": {},",
            escape_json_string(v.access_kind.as_str())
        );
        let _ = writeln!(
            s,
            "      \"transfer_kind\": {},",
            escape_json_string(v.transfer_kind.as_str())
        );
        let _ = writeln!(s, "      \"reason\": {}", escape_json_string(&v.reason));
        s.push_str(if i + 1 < report.violations.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    s.push_str("  ],\n");

    s.push_str("  \"unresolved_indirects\": [\n");
    for (i, u) in report.unresolved_indirects.iter().enumerate() {
        let part_json = match &u.source_partition {
            Some(p) => escape_json_string(p),
            None => "null".to_string(),
        };
        let _ = write!(
            s,
            "    {{\"source_symbol\": {}, \"source_partition\": {}, \"offset\": \"0x{:x}\", \"kind\": {}}}",
            escape_json_string(&fmt_sym(&u.source_symbol, demangle)),
            part_json,
            u.offset,
            escape_json_string(u.kind.as_str())
        );
        s.push_str(if i + 1 < report.unresolved_indirects.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    s.push_str("  ],\n");

    s.push_str("  \"unresolved_stores\": [\n");
    for (i, st) in report.unresolved_stores.iter().enumerate() {
        let part_json = match &st.source_partition {
            Some(p) => escape_json_string(p),
            None => "null".to_string(),
        };
        let _ = write!(
            s,
            "    {{\"source_symbol\": {}, \"source_partition\": {}, \"offset\": \"0x{:x}\", \"base_reg\": {}}}",
            escape_json_string(&fmt_sym(&st.source_symbol, demangle)),
            part_json,
            st.offset,
            escape_json_string(&st.base_reg)
        );
        s.push_str(if i + 1 < report.unresolved_stores.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    s.push_str("  ],\n");

    s.push_str("  \"unclassified_symbols\": [");
    for (i, sym) in report.unclassified_symbols.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(&fmt_sym(sym, demangle)));
    }
    s.push_str("]\n");
    s.push_str("}\n");
    s
}

#[must_use]
pub fn render_csv(report: &FfiReport) -> String {
    render_csv_with_options(report, false)
}

#[must_use]
pub fn render_csv_with_options(report: &FfiReport, demangle: bool) -> String {
    let mut s = String::from(
        "record_type,source_symbol,source_partition,target_symbol,target_partition,access_kind,transfer_kind,offset,reason\n",
    );

    for v in &report.violations {
        let off = v.offset.map(|o| format!("0x{o:x}")).unwrap_or_default();
        let _ = writeln!(
            s,
            "violation,{},{},{},{},{},{},{},{}",
            csv_escape(&fmt_sym(&v.source_symbol, demangle)),
            csv_escape(&v.source_partition),
            csv_escape(&fmt_sym(&v.target_symbol, demangle)),
            csv_escape(&v.target_partition),
            csv_escape(v.access_kind.as_str()),
            csv_escape(v.transfer_kind.as_str()),
            csv_escape(&off),
            csv_escape(&v.reason)
        );
    }

    for u in &report.unresolved_indirects {
        let off = format!("0x{:x}", u.offset);
        let part = u.source_partition.as_deref().unwrap_or("UNCLASSIFIED");
        let _ = writeln!(
            s,
            "unresolved_indirect,{},{},,UNRESOLVED,execute,{},{},unresolved indirect call site",
            csv_escape(&fmt_sym(&u.source_symbol, demangle)),
            csv_escape(part),
            csv_escape(u.kind.as_str()),
            csv_escape(&off)
        );
    }

    for st in &report.unresolved_stores {
        let off = format!("0x{:x}", st.offset);
        let part = st.source_partition.as_deref().unwrap_or("UNCLASSIFIED");
        let reason = format!("unresolvable dynamic store via {}", st.base_reg);
        let _ = writeln!(
            s,
            "unresolved_store,{},{},,UNRESOLVED,write,memory_write,{},{}",
            csv_escape(&fmt_sym(&st.source_symbol, demangle)),
            csv_escape(part),
            csv_escape(&off),
            csv_escape(&reason)
        );
    }

    for sym in &report.unclassified_symbols {
        let _ = writeln!(
            s,
            "unclassified_symbol,{},UNCLASSIFIED,,,,,,symbol not mapped to any safety partition",
            csv_escape(&fmt_sym(sym, demangle))
        );
    }

    s
}

struct SarifResult {
    rule_id: &'static str,
    level: &'static str,
    message: String,
    symbol: Option<String>,
    props: Vec<(String, String)>,
}

#[must_use]
pub fn render_sarif(report: &FfiReport, artifact_uri: Option<&str>) -> String {
    render_sarif_with_options(report, artifact_uri, false)
}

#[must_use]
pub fn render_sarif_with_options(
    report: &FfiReport,
    artifact_uri: Option<&str>,
    demangle: bool,
) -> String {
    let uri = artifact_uri.unwrap_or("firmware.elf");
    let strict_level = if report.strict { "error" } else { "warning" };
    let mut results: Vec<SarifResult> = Vec::new();

    for v in &report.violations {
        let rule_id = match v.access_kind {
            AccessKind::Execute => "RUSTAUTO-FFI-001",
            AccessKind::Write => "RUSTAUTO-FFI-002",
            AccessKind::Read => "RUSTAUTO-FFI-003",
        };
        let src = fmt_sym(&v.source_symbol, demangle).into_owned();
        let dst = fmt_sym(&v.target_symbol, demangle).into_owned();
        let mut props = vec![
            ("source_symbol".into(), escape_json_string(&src)),
            (
                "source_partition".into(),
                escape_json_string(&v.source_partition),
            ),
            ("target_symbol".into(), escape_json_string(&dst)),
            (
                "target_partition".into(),
                escape_json_string(&v.target_partition),
            ),
            (
                "access_kind".into(),
                escape_json_string(v.access_kind.as_str()),
            ),
            (
                "transfer_kind".into(),
                escape_json_string(v.transfer_kind.as_str()),
            ),
        ];
        if let Some(off) = v.offset {
            props.push(("offset".into(), format!("\"0x{off:x}\"")));
        }
        if let Some(addr) = v.target_addr {
            props.push(("target_addr".into(), format!("\"0x{addr:08x}\"")));
        }
        results.push(SarifResult {
            rule_id,
            level: "error",
            message: format!(
                "Illegal {} from '{src}' ({}) to '{dst}' ({}) via {}: {}",
                v.access_kind.as_str(),
                v.source_partition,
                v.target_partition,
                v.transfer_kind.as_str(),
                v.reason
            ),
            symbol: Some(src),
            props,
        });
    }

    for u in &report.unresolved_indirects {
        let src = fmt_sym(&u.source_symbol, demangle).into_owned();
        results.push(SarifResult {
            rule_id: "RUSTAUTO-FFI-004",
            level: strict_level,
            message: format!(
                "Unresolved indirect {} in '{src}' at offset 0x{:x}",
                u.kind.as_str(),
                u.offset
            ),
            symbol: Some(src.clone()),
            props: vec![
                ("source_symbol".into(), escape_json_string(&src)),
                ("offset".into(), format!("\"0x{:x}\"", u.offset)),
                ("kind".into(), escape_json_string(u.kind.as_str())),
            ],
        });
    }

    for st in &report.unresolved_stores {
        let src = fmt_sym(&st.source_symbol, demangle).into_owned();
        results.push(SarifResult {
            rule_id: "RUSTAUTO-FFI-005",
            level: strict_level,
            message: format!(
                "Unresolvable dynamic store in '{src}' at offset 0x{:x} via register {}",
                st.offset, st.base_reg
            ),
            symbol: Some(src.clone()),
            props: vec![
                ("source_symbol".into(), escape_json_string(&src)),
                ("offset".into(), format!("\"0x{:x}\"", st.offset)),
                ("base_reg".into(), escape_json_string(&st.base_reg)),
            ],
        });
    }

    for sym in &report.unclassified_symbols {
        let d = fmt_sym(sym, demangle).into_owned();
        results.push(SarifResult {
            rule_id: "RUSTAUTO-FFI-006",
            level: strict_level,
            message: format!("Symbol '{d}' is not mapped to any AUTOSAR safety partition"),
            symbol: Some(d.clone()),
            props: vec![("symbol".into(), escape_json_string(&d))],
        });
    }

    let rules = [
        (
            "RUSTAUTO-FFI-001",
            "IllegalCrossPartitionCall",
            "Direct call, fast call, tail jump, or bound indirect call violates partition execute policy",
        ),
        (
            "RUSTAUTO-FFI-002",
            "IllegalCrossPartitionWrite",
            "Data store violates partition write policy or targets a read-only section",
        ),
        (
            "RUSTAUTO-FFI-003",
            "IllegalCrossPartitionRead",
            "Data load violates partition read policy",
        ),
        (
            "RUSTAUTO-FFI-004",
            "UnresolvedIndirectCall",
            "Indirect call or tail jump has no configured target bounds",
        ),
        (
            "RUSTAUTO-FFI-005",
            "UnresolvedDynamicStore",
            "Register-indirect store target address cannot be statically resolved",
        ),
        (
            "RUSTAUTO-FFI-006",
            "UnclassifiedSymbol",
            "Function or accessed data symbol does not belong to any classified safety partition",
        ),
    ];

    let mut s = String::new();
    s.push_str("{\n");
    s.push_str("  \"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\",\n");
    s.push_str("  \"version\": \"2.1.0\",\n");
    s.push_str("  \"runs\": [\n");
    s.push_str("    {\n");
    s.push_str("      \"tool\": {\n");
    s.push_str("        \"driver\": {\n");
    s.push_str("          \"name\": \"rustauto-ffi-checker\",\n");
    let _ = writeln!(
        s,
        "          \"version\": \"{}\",",
        env!("CARGO_PKG_VERSION")
    );
    s.push_str("          \"rules\": [\n");
    for (idx, (id, name, desc)) in rules.iter().enumerate() {
        s.push_str("            {\n");
        let _ = writeln!(s, "              \"id\": \"{id}\",");
        let _ = writeln!(s, "              \"name\": \"{name}\",");
        let _ = writeln!(
            s,
            "              \"shortDescription\": {{\"text\": \"{desc}\"}}"
        );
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
    let _ = writeln!(s, "        \"arch\": {},", escape_json_string(&report.arch));
    let _ = writeln!(
        s,
        "        \"elf_type\": {},",
        escape_json_string(&report.elf_type)
    );
    let _ = writeln!(s, "        \"strict\": {},", report.strict);
    let _ = writeln!(s, "        \"passed\": {},", report.passed());
    let _ = writeln!(s, "        \"policy_passed\": {},", report.policy_passed());
    let _ = writeln!(s, "        \"strict_passed\": {}", report.strict_passed());
    s.push_str("      },\n");
    s.push_str("      \"results\": [\n");
    for (idx, r) in results.iter().enumerate() {
        s.push_str("        {\n");
        let _ = writeln!(s, "          \"ruleId\": \"{}\",", r.rule_id);
        let _ = writeln!(s, "          \"level\": \"{}\",", r.level);
        let _ = writeln!(
            s,
            "          \"message\": {{\"text\": {}}},",
            escape_json_string(&r.message)
        );
        s.push_str("          \"locations\": [\n");
        s.push_str("            {\n");
        let _ = write!(
            s,
            "              \"physicalLocation\": {{\"artifactLocation\": {{\"uri\": {}}}}}",
            escape_json_string(uri)
        );
        if let Some(sym) = &r.symbol {
            s.push_str(",\n");
            let _ = writeln!(
                s,
                "              \"logicalLocations\": [{{\"name\": {}, \"kind\": \"function\"}}]",
                escape_json_string(sym)
            );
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
            let _ = write!(s, "{}: {}", escape_json_string(pk), pv);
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
