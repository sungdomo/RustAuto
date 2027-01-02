use crate::{AnalysisReport, CallEdgeKind, EM_TRICORE, StackSizeSource};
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

fn fmt_chain(chain: &[String], sep: &str, demangle: bool) -> String {
    if !demangle {
        return chain.join(sep);
    }
    chain
        .iter()
        .map(|s| demangle_with_suffix(s))
        .collect::<Vec<_>>()
        .join(sep)
}

pub(super) fn csv_escape(s: &str) -> String {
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

pub(super) fn dot_escape(s: &str) -> String {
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

pub fn render_dot(report: &AnalysisReport) -> String {
    render_dot_with_options(report, false)
}

pub fn render_dot_with_options(report: &AnalysisReport, demangle: bool) -> String {
    let mut out = String::from("digraph callgraph {\n  node [shape=box];\n");
    for fi in report.functions.values() {
        let escaped_name = dot_escape(&fi.name);
        let display_name = dot_escape(&fmt_sym(&fi.name, demangle));
        let label = if report.e_machine == EM_TRICORE && fi.has_svlcx {
            format!("{display_name}\\n{} B (svlcx)", fi.frame_bytes)
        } else {
            format!("{display_name}\\n{} B", fi.frame_bytes)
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

pub(super) fn fmt_opt_u64(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

pub fn render_json(report: &AnalysisReport) -> String {
    render_json_with_options(report, false)
}

pub fn render_json_with_options(report: &AnalysisReport, demangle: bool) -> String {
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
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
        }
        s.push(']');
    }
    s.push_str("],\n");
    s.push_str("  \"unresolved_indirect_callers\": [");
    for (i, n) in report.unresolved_indirect_callers.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
    }
    s.push_str("],\n");
    s.push_str("  \"unknown_frame_functions\": [");
    for (i, n) in report.unknown_frame_functions.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
    }
    s.push_str("],\n");
    s.push_str("  \"dynamic_stack_functions\": [");
    for (i, n) in report.dynamic_stack_functions.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
    }
    s.push_str("],\n");
    s.push_str("  \"functions\": {\n");
    for (i, fi) in report.functions.values().enumerate() {
        if demangle {
            s.push_str(&format!(
                "    {}: {{\"demangled_name\": {}, \"frame_bytes\": {}, \"stack_size_source\": \"{}\", \
                 \"has_svlcx\": {}}}",
                escape_json_string(&fi.name),
                escape_json_string(&fmt_sym(&fi.name, true)),
                fi.frame_bytes,
                fi.stack_size_source.as_str(),
                fi.has_svlcx
            ));
        } else {
            s.push_str(&format!(
                "    {}: {{\"frame_bytes\": {}, \"stack_size_source\": \"{}\", \
                 \"has_svlcx\": {}}}",
                escape_json_string(&fi.name),
                fi.frame_bytes,
                fi.stack_size_source.as_str(),
                fi.has_svlcx
            ));
        }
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
            escape_json_string(&fmt_sym(&e.entry, demangle))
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
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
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
            escape_json_string(&fmt_sym(&isr.symbol, demangle))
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
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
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
            escape_json_string(&fmt_sym(&lvl.worst_isr, demangle))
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
            escape_json_string(&fmt_sym(&tr.symbol, demangle))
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
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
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
        s.push_str(&format!("      \"unified_stack\": {},\n", c.unified_stack));
        s.push_str("      \"entries\": [");
        for (j, n) in c.entries.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
        }
        s.push_str("],\n");
        s.push_str("      \"isrs\": [");
        for (j, n) in c.isrs.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
        }
        s.push_str("],\n");
        s.push_str("      \"traps\": [");
        for (j, n) in c.traps.iter().enumerate() {
            if j > 0 {
                s.push_str(", ");
            }
            s.push_str(&escape_json_string(&fmt_sym(n, demangle)));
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
            "      \"worst_total_stack_bytes\": {},\n",
            c.worst_total_stack_bytes()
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
    render_csv_with_options(report, false)
}

pub fn render_csv_with_options(report: &AnalysisReport, demangle: bool) -> String {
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
            csv_escape(&fmt_sym(&fi.name, demangle)),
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
            csv_escape(&fmt_sym(&e.entry, demangle)),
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
            csv_escape(&fmt_chain(&e.critical_chain, " -> ", demangle)),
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
            csv_escape(&fmt_sym(&isr.symbol, demangle)),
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
            csv_escape(&fmt_chain(&isr.critical_chain, " -> ", demangle)),
        ));
    }

    for lvl in &report.isr_preemption_levels {
        out.push_str(&format!(
            "isr_level,{},{},,{},{},,,{},{},,false,false,false,false,,\n",
            csv_escape(&fmt_sym(&lvl.worst_isr, demangle)),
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
        let trap_ok = report
            .effective_max_stack_bytes
            .is_none_or(|l| tr.worst_stack_bytes <= l)
            && report
                .effective_max_csa_frames
                .is_none_or(|l| tr.worst_csa_frames <= l);
        out.push_str(&format!(
            "trap,{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&fmt_sym(&tr.symbol, demangle)),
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
            if trap_ok { "pass" } else { "fail" },
            csv_escape(&tr.critical_chain.join(" -> ")),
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
        let (ustack_row_budget, ustack_row_status) = if c.unified_stack {
            // Unified-stack cores have no separate user-only stack budget; the
            // combined budget and pass/fail status belong to the `core` row.
            ("", "pass")
        } else {
            (ub.as_str(), if c.ustack_passed() { "pass" } else { "fail" })
        };
        out.push_str(&format!(
            "core_ustack,{},,,{},{},,,{},{},,false,false,false,false,{},{}\n",
            csv_escape(&c.name),
            c.worst_ustack_bytes,
            c.worst_user_csa_frames,
            ustack_row_budget,
            cb,
            ustack_row_status,
            csv_escape(&fmt_chain(&c.entries, "; ", demangle)),
        ));
        out.push_str(&format!(
            "core_istack,{},,,{},{},,,{},{},,false,false,false,false,{},{}\n",
            csv_escape(&c.name),
            c.worst_istack_bytes,
            c.worst_isr_csa_frames + c.worst_trap_csa_frames,
            ib,
            cb,
            if c.istack_passed() { "pass" } else { "fail" },
            csv_escape(&fmt_chain(&c.isrs, "; ", demangle)),
        ));
        out.push_str(&format!(
            "core,{},,,{},{},,,{},{},,false,false,false,false,{},\n",
            csv_escape(&c.name),
            c.worst_total_stack_bytes(),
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
    render_sarif_with_options(report, elf_path, false)
}

pub fn render_sarif_with_options(
    report: &AnalysisReport,
    elf_path: Option<&str>,
    demangle: bool,
) -> String {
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
        let dsym = fmt_sym(sym, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-001",
            level: "error",
            message: format!(
                "Reachable function '{dsym}' has an unknown stack frame size; add a stack_overrides entry or emit .stack_sizes"
            ),
            symbol: Some(dsym.clone().into_owned()),
            props: vec![
                ("symbol".into(), escape_json_string(&dsym)),
                ("stack_size_source".into(), "\"unknown\"".into()),
            ],
        });
    }
    for sym in &report.dynamic_stack_functions {
        let dsym = fmt_sym(sym, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-002",
            level: "error",
            message: format!(
                "Reachable function '{dsym}' performs dynamic stack allocation; bound it explicitly via stack_overrides"
            ),
            symbol: Some(dsym.clone().into_owned()),
            props: vec![
                ("symbol".into(), escape_json_string(&dsym)),
                ("stack_size_source".into(), "\"dynamic\"".into()),
            ],
        });
    }
    for scc in &report.recursive_sccs {
        let joined = fmt_chain(scc, ", ", demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-003",
            level: "error",
            message: format!("Recursive call cycle detected: [{joined}]"),
            symbol: scc.first().map(|s| fmt_sym(s, demangle).into_owned()),
            props: vec![("scc".into(), escape_json_string(&joined))],
        });
    }
    for caller in &report.unresolved_indirect_callers {
        let dcaller = fmt_sym(caller, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-004",
            level: "error",
            message: format!(
                "Function '{dcaller}' has unresolved indirect call site(s); bind callees via indirect_calls"
            ),
            symbol: Some(dcaller.clone().into_owned()),
            props: vec![("symbol".into(), escape_json_string(&dcaller))],
        });
    }

    // Budget checks and audit notes for every entry point.
    for e in &report.entries {
        let dentry = fmt_sym(&e.entry, demangle);
        let dchain = fmt_chain(&e.critical_chain, " -> ", demangle);
        if let Some(limit) = report.effective_max_stack_bytes
            && e.worst_stack_bytes > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-005",
                level: "error",
                message: format!(
                    "Stack budget exceeded for entry '{dentry}': {} B > {} B (chain: {dchain})",
                    e.worst_stack_bytes, limit
                ),
                symbol: Some(dentry.clone().into_owned()),
                props: vec![
                    ("entry".into(), escape_json_string(&dentry)),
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
                    "CSA budget exceeded for entry '{dentry}': {} frames > {} frames (upper={}, lower={})",
                    e.worst_csa_frames,
                    limit,
                    e.worst_upper_csa_frames,
                    e.worst_lower_csa_frames
                ),
                symbol: Some(dentry.clone().into_owned()),
                props: vec![
                    ("entry".into(), escape_json_string(&dentry)),
                    ("worst_csa_frames".into(), e.worst_csa_frames.to_string()),
                    ("csa_budget_frames".into(), limit.to_string()),
                ],
            });
        }
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-007",
            level: "note",
            message: format!(
                "Entry '{dentry}' worst_stack={} B worst_csa={} (upper={}, lower={}) status={} chain={dchain}",
                e.worst_stack_bytes,
                e.worst_csa_frames,
                e.worst_upper_csa_frames,
                e.worst_lower_csa_frames,
                if report.entry_budget_passed(e) {
                    "pass"
                } else {
                    "fail"
                }
            ),
            symbol: Some(dentry.clone().into_owned()),
            props: vec![
                ("record_type".into(), "\"entry\"".into()),
                ("entry".into(), escape_json_string(&dentry)),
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
        let dworst = fmt_sym(&lvl.worst_isr, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-007",
            level: "note",
            message: format!(
                "ISR priority level {} worst_isr='{dworst}' max_stack={} B max_csa={}",
                lvl.priority, lvl.max_stack_bytes, lvl.max_csa_frames
            ),
            symbol: Some(dworst.clone().into_owned()),
            props: vec![
                ("record_type".into(), "\"isr_level\"".into()),
                ("priority".into(), lvl.priority.to_string()),
                ("worst_isr".into(), escape_json_string(&dworst)),
                ("max_stack_bytes".into(), lvl.max_stack_bytes.to_string()),
                ("max_csa_frames".into(), lvl.max_csa_frames.to_string()),
            ],
        });
    }

    // Per-core budget violations and audit summaries (TriCore split-stack and RH850 unified-stack).
    for c in &report.cores {
        if c.unified_stack {
            if let Some(limit) = c.effective_ustack_budget_bytes
                && c.worst_total_stack_bytes() > limit
            {
                results.push(SarifResult {
                    rule_id: "RUSTAUTO-STACK-008",
                    level: "error",
                    message: format!(
                        "Core '{}' stack budget exceeded: {} B > {} B (user={} B, isr={} B, trap={} B)",
                        c.name,
                        c.worst_total_stack_bytes(),
                        limit,
                        c.worst_ustack_bytes,
                        c.worst_isr_stack_bytes,
                        c.worst_trap_stack_bytes
                    ),
                    symbol: c.entries.first().cloned(),
                    props: vec![
                        ("core".into(), escape_json_string(&c.name)),
                        ("core_id".into(), c.core_id.to_string()),
                        (
                            "worst_total_stack_bytes".into(),
                            c.worst_total_stack_bytes().to_string(),
                        ),
                        ("stack_budget_bytes".into(), limit.to_string()),
                    ],
                });
            }
        } else if let Some(limit) = c.effective_ustack_budget_bytes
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
        let summary_msg = if c.unified_stack {
            format!(
                "Core '{}' stack={} B (budget={}, user={} B, isr={} B, trap={} B) status={}",
                c.name,
                c.worst_total_stack_bytes(),
                fmt_opt_u64(c.effective_ustack_budget_bytes),
                c.worst_ustack_bytes,
                c.worst_isr_stack_bytes,
                c.worst_trap_stack_bytes,
                if c.budget_passed() { "pass" } else { "fail" },
            )
        } else {
            format!(
                "Core '{}' ustack={} B (budget={}) istack={} B (budget={}) csa={} (budget={}) status={}",
                c.name,
                c.worst_ustack_bytes,
                fmt_opt_u64(c.effective_ustack_budget_bytes),
                c.worst_istack_bytes,
                fmt_opt_u64(c.effective_istack_budget_bytes),
                c.worst_csa_frames,
                fmt_opt_u64(c.effective_csa_budget_frames),
                if c.budget_passed() { "pass" } else { "fail" },
            )
        };
        let summary_props = if c.unified_stack {
            vec![
                ("record_type".into(), "\"core\"".into()),
                ("core".into(), escape_json_string(&c.name)),
                ("core_id".into(), c.core_id.to_string()),
                ("unified_stack".into(), "true".into()),
                (
                    "worst_total_stack_bytes".into(),
                    c.worst_total_stack_bytes().to_string(),
                ),
                (
                    "worst_ustack_bytes".into(),
                    c.worst_ustack_bytes.to_string(),
                ),
                (
                    "worst_istack_bytes".into(),
                    c.worst_istack_bytes.to_string(),
                ),
                (
                    "worst_isr_stack_bytes".into(),
                    c.worst_isr_stack_bytes.to_string(),
                ),
                (
                    "worst_trap_stack_bytes".into(),
                    c.worst_trap_stack_bytes.to_string(),
                ),
                (
                    "stack_budget_bytes".into(),
                    fmt_opt_u64(c.effective_ustack_budget_bytes),
                ),
                (
                    "budget_status".into(),
                    format!("\"{}\"", if c.budget_passed() { "pass" } else { "fail" }),
                ),
            ]
        } else {
            vec![
                ("record_type".into(), "\"core\"".into()),
                ("core".into(), escape_json_string(&c.name)),
                ("core_id".into(), c.core_id.to_string()),
                ("unified_stack".into(), "false".into()),
                (
                    "worst_total_stack_bytes".into(),
                    c.worst_total_stack_bytes().to_string(),
                ),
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
            ]
        };
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-011",
            level: "note",
            message: summary_msg,
            symbol: c.entries.first().cloned(),
            props: summary_props,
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
        let system_scope = match (!report.isrs.is_empty(), !report.traps.is_empty()) {
            (true, true) => Some("entries + ISR preemption + trap handlers"),
            (true, false) => Some("entries + ISR preemption"),
            (false, true) => Some("entries + trap handlers"),
            (false, false) => None,
        };
        if let Some(limit) = report.effective_max_stack_bytes
            && let Some(scope) = system_scope
            && report.system_worst_stack_bytes > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-005",
                level: "error",
                message: format!(
                    "System stack budget exceeded ({scope}): {} B > {} B",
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
            && let Some(scope) = system_scope
            && report.system_worst_csa_frames > limit
        {
            results.push(SarifResult {
                rule_id: "RUSTAUTO-STACK-006",
                level: "error",
                message: format!(
                    "System CSA budget exceeded ({scope}): {} frames > {} frames",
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
            "Per-core stack/USTACK usage exceeds configured or ELF linker budget",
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
            "Per-core stack (USTACK/ISTACK/unified) and CSA usage audit summary",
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
