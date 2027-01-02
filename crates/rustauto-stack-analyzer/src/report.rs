use crate::{
    AnalysisReport, CallEdgeKind, DeltaGateEvaluation, DiffStatus, EM_TRICORE, FunctionDiffStatus,
    StackDiffReport, StackSizeSource,
};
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

fn fmt_signed_delta(delta: i64) -> String {
    if delta > 0 {
        format!("+{delta}")
    } else {
        delta.to_string()
    }
}

fn fmt_opt_u64_dash(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "-".to_string(),
    }
}

fn fmt_opt_u64_csv(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => String::new(),
    }
}

fn fmt_opt_bool_json(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "null",
    }
}

fn fmt_opt_bool_csv(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    }
}

fn fmt_opt_u32_json(v: Option<u32>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

fn fmt_opt_str_json(v: Option<&str>) -> String {
    match v {
        Some(s) => escape_json_string(s),
        None => "null".to_string(),
    }
}

fn push_json_str_array(s: &mut String, items: &[String], demangle: bool) {
    s.push('[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&escape_json_string(&fmt_sym(item, demangle)));
    }
    s.push(']');
}

/// Render a human-readable diff report showing system totals, per-core deltas,
/// per-entry/ISR/trap deltas with critical call-chain changes, per-function
/// frame/SVLCX changes, and delta gate violations.
pub fn render_diff_human(diff: &StackDiffReport, eval: &DeltaGateEvaluation) -> String {
    render_diff_human_with_options(diff, eval, None, None, false)
}

pub fn render_diff_human_with_options(
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
    baseline_label: Option<&str>,
    current_label: Option<&str>,
    demangle: bool,
) -> String {
    let mut out = String::new();
    match (baseline_label, current_label) {
        (Some(b), Some(c)) => {
            let _ = writeln!(
                out,
                "rustauto-stack-analyzer diff: {} ({b} -> {c})",
                diff.arch
            );
        }
        _ => {
            let _ = writeln!(out, "rustauto-stack-analyzer diff: {}", diff.arch);
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Summary:");
    let stack_gate = match eval.max_delta_stack {
        Some(limit) => {
            let status = if i128::from(diff.delta_stack_bytes) <= i128::from(limit) {
                "PASS"
            } else {
                "FAIL"
            };
            format!(" (max delta: +{limit} B) [{status}]")
        }
        None => String::new(),
    };
    let _ = writeln!(
        out,
        "  System worst stack: {} B -> {} B ({} B){stack_gate}",
        diff.baseline_worst_stack_bytes,
        diff.current_worst_stack_bytes,
        fmt_signed_delta(diff.delta_stack_bytes),
    );
    let csa_gate = match eval.max_delta_csa {
        Some(limit) => {
            let status = if i128::from(diff.delta_csa_frames) <= i128::from(limit) {
                "PASS"
            } else {
                "FAIL"
            };
            format!(" (max delta: +{limit} frames) [{status}]")
        }
        None => String::new(),
    };
    let _ = writeln!(
        out,
        "  System worst CSA:   {} -> {} ({} frames){csa_gate}",
        diff.baseline_worst_csa_frames,
        diff.current_worst_csa_frames,
        fmt_signed_delta(diff.delta_csa_frames),
    );

    if !diff.cores.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Cores:");
        for c in &diff.cores {
            if c.unified_stack {
                let _ = writeln!(
                    out,
                    "  core={} [{}] stack={} B -> {} B ({} B)",
                    c.name,
                    c.status.as_str(),
                    c.baseline_total_stack_bytes,
                    c.current_total_stack_bytes,
                    fmt_signed_delta(c.delta_total_stack_bytes),
                );
            } else {
                let _ = writeln!(
                    out,
                    "  core={} [{}] ustack={} B -> {} B ({} B) istack={} B -> {} B ({} B) csa={} -> {} ({})",
                    c.name,
                    c.status.as_str(),
                    c.baseline_ustack_bytes,
                    c.current_ustack_bytes,
                    fmt_signed_delta(c.delta_ustack_bytes),
                    c.baseline_istack_bytes,
                    c.current_istack_bytes,
                    fmt_signed_delta(c.delta_istack_bytes),
                    c.baseline_csa_frames,
                    c.current_csa_frames,
                    fmt_signed_delta(c.delta_csa_frames),
                );
            }
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Entries:");
    if diff.entries.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for e in &diff.entries {
            let _ = writeln!(
                out,
                "  {} [{}]: stack {} B -> {} B ({} B), CSA {} -> {} ({})",
                fmt_sym(&e.entry, demangle),
                e.status.as_str(),
                fmt_opt_u64_dash(e.baseline_worst_stack_bytes),
                fmt_opt_u64_dash(e.current_worst_stack_bytes),
                fmt_signed_delta(e.delta_stack_bytes),
                fmt_opt_u64_dash(e.baseline_worst_csa_frames),
                fmt_opt_u64_dash(e.current_worst_csa_frames),
                fmt_signed_delta(e.delta_csa_frames),
            );
            if e.chain_changed {
                let old_c = if e.baseline_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&e.baseline_critical_chain, " -> ", demangle)
                };
                let new_c = if e.current_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&e.current_critical_chain, " -> ", demangle)
                };
                let _ = writeln!(out, "    old chain: {old_c}");
                let _ = writeln!(out, "    new chain: {new_c}");
            }
        }
    }

    if !diff.isrs.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "ISRs:");
        for isr in &diff.isrs {
            let prio_str = match (isr.baseline_priority, isr.current_priority) {
                (Some(bp), Some(cp)) if bp == cp => format!("prio {cp}"),
                (Some(bp), Some(cp)) => format!("prio {bp} -> {cp}"),
                (None, Some(cp)) => format!("prio {cp}"),
                (Some(bp), None) => format!("prio {bp}"),
                (None, None) => "prio -".to_string(),
            };
            let _ = writeln!(
                out,
                "  {} ({prio_str}) [{}]: stack {} B -> {} B ({} B), CSA {} -> {} ({})",
                fmt_sym(&isr.symbol, demangle),
                isr.status.as_str(),
                fmt_opt_u64_dash(isr.baseline_worst_stack_bytes),
                fmt_opt_u64_dash(isr.current_worst_stack_bytes),
                fmt_signed_delta(isr.delta_stack_bytes),
                fmt_opt_u64_dash(isr.baseline_worst_csa_frames),
                fmt_opt_u64_dash(isr.current_worst_csa_frames),
                fmt_signed_delta(isr.delta_csa_frames),
            );
            if isr.chain_changed {
                let old_c = if isr.baseline_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&isr.baseline_critical_chain, " -> ", demangle)
                };
                let new_c = if isr.current_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&isr.current_critical_chain, " -> ", demangle)
                };
                let _ = writeln!(out, "    old chain: {old_c}");
                let _ = writeln!(out, "    new chain: {new_c}");
            }
        }
    }

    if !diff.traps.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Traps:");
        for tr in &diff.traps {
            let _ = writeln!(
                out,
                "  {} (table={}, class={}) [{}]: stack {} B -> {} B ({} B), CSA {} -> {} ({})",
                fmt_sym(&tr.symbol, demangle),
                tr.table_kind.as_str(),
                tr.trap_class,
                tr.status.as_str(),
                fmt_opt_u64_dash(tr.baseline_worst_stack_bytes),
                fmt_opt_u64_dash(tr.current_worst_stack_bytes),
                fmt_signed_delta(tr.delta_stack_bytes),
                fmt_opt_u64_dash(tr.baseline_worst_csa_frames),
                fmt_opt_u64_dash(tr.current_worst_csa_frames),
                fmt_signed_delta(tr.delta_csa_frames),
            );
            if tr.chain_changed {
                let old_c = if tr.baseline_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&tr.baseline_critical_chain, " -> ", demangle)
                };
                let new_c = if tr.current_critical_chain.is_empty() {
                    "(none)".to_string()
                } else {
                    fmt_chain(&tr.current_critical_chain, " -> ", demangle)
                };
                let _ = writeln!(out, "    old chain: {old_c}");
                let _ = writeln!(out, "    new chain: {new_c}");
            }
        }
    }

    let _ = writeln!(out);
    let fs = &diff.function_summary;
    let _ = writeln!(
        out,
        "Functions (total={}, added={}, removed={}, grown={}, shrunk={}, changed={}, unchanged={}):",
        fs.total, fs.added, fs.removed, fs.grown, fs.shrunk, fs.changed, fs.unchanged
    );
    let mut changed_funcs: Vec<_> = diff
        .functions
        .iter()
        .filter(|f| f.status != FunctionDiffStatus::Unchanged)
        .collect();
    changed_funcs.sort_by(|a, b| {
        b.delta_frame_bytes
            .unsigned_abs()
            .cmp(&a.delta_frame_bytes.unsigned_abs())
            .then_with(|| a.name.cmp(&b.name))
    });
    if changed_funcs.is_empty() {
        let _ = writeln!(out, "  no function frame changes");
    } else {
        for f in changed_funcs {
            let svlcx_note = if f.svlcx_changed {
                format!(
                    " [svlcx: {} -> {}]",
                    f.baseline_has_svlcx
                        .map(|b| b.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                    f.current_has_svlcx
                        .map(|b| b.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                )
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "  [{}] {}: {} B -> {} B ({} B){svlcx_note}",
                f.status.as_str(),
                fmt_sym(&f.name, demangle),
                fmt_opt_u64_dash(f.baseline_frame_bytes),
                fmt_opt_u64_dash(f.current_frame_bytes),
                fmt_signed_delta(f.delta_frame_bytes),
            );
        }
    }

    if !eval.violations.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Delta Gate Violations ({}):", eval.violations.len());
        for v in &eval.violations {
            let _ = writeln!(out, "  - {}", v.message);
        }
    }

    out
}

/// Render a deterministic JSON diff report.
pub fn render_diff_json(
    current: &AnalysisReport,
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
) -> String {
    render_diff_json_with_options(current, diff, eval, None, None, false)
}

pub fn render_diff_json_with_options(
    current: &AnalysisReport,
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
    baseline_label: Option<&str>,
    current_label: Option<&str>,
    demangle: bool,
) -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str("  \"mode\": \"diff\",\n");
    s.push_str(&format!(
        "  \"arch\": {},\n",
        escape_json_string(&diff.arch)
    ));
    s.push_str(&format!("  \"e_machine\": {},\n", diff.e_machine));
    s.push_str(&format!(
        "  \"baseline\": {},\n",
        fmt_opt_str_json(baseline_label)
    ));
    s.push_str(&format!(
        "  \"current\": {},\n",
        fmt_opt_str_json(current_label)
    ));
    s.push_str(&format!(
        "  \"budget_passed\": {},\n",
        current.budget_passed()
    ));
    s.push_str(&format!(
        "  \"strict_passed\": {},\n",
        current.strict_passed()
    ));
    s.push_str(&format!("  \"delta_gates_passed\": {},\n", eval.passed));
    s.push_str("  \"system\": {\n");
    s.push_str(&format!(
        "    \"baseline_worst_stack_bytes\": {},\n",
        diff.baseline_worst_stack_bytes
    ));
    s.push_str(&format!(
        "    \"current_worst_stack_bytes\": {},\n",
        diff.current_worst_stack_bytes
    ));
    s.push_str(&format!(
        "    \"delta_stack_bytes\": {},\n",
        diff.delta_stack_bytes
    ));
    s.push_str(&format!(
        "    \"baseline_worst_csa_frames\": {},\n",
        diff.baseline_worst_csa_frames
    ));
    s.push_str(&format!(
        "    \"current_worst_csa_frames\": {},\n",
        diff.current_worst_csa_frames
    ));
    s.push_str(&format!(
        "    \"delta_csa_frames\": {}\n",
        diff.delta_csa_frames
    ));
    s.push_str("  },\n");

    s.push_str("  \"delta_gates\": {\n");
    s.push_str(&format!("    \"passed\": {},\n", eval.passed));
    s.push_str(&format!(
        "    \"max_delta_stack\": {},\n",
        fmt_opt_u64(eval.max_delta_stack)
    ));
    s.push_str(&format!(
        "    \"max_delta_csa\": {},\n",
        fmt_opt_u64(eval.max_delta_csa)
    ));
    s.push_str("    \"violations\": [");
    if !eval.violations.is_empty() {
        s.push('\n');
    }
    for (i, v) in eval.violations.iter().enumerate() {
        s.push_str("      {\n");
        s.push_str(&format!("        \"kind\": \"{}\",\n", v.kind.as_str()));
        s.push_str(&format!(
            "        \"rule_id\": \"{}\",\n",
            v.kind.sarif_rule_id()
        ));
        s.push_str(&format!(
            "        \"core_id\": {},\n",
            v.core_id
                .map(|c| c.to_string())
                .unwrap_or_else(|| "null".to_string())
        ));
        s.push_str(&format!(
            "        \"core\": {},\n",
            fmt_opt_str_json(v.core_name.as_deref())
        ));
        s.push_str(&format!(
            "        \"baseline_value\": {},\n",
            v.baseline_value
        ));
        s.push_str(&format!(
            "        \"current_value\": {},\n",
            v.current_value
        ));
        s.push_str(&format!("        \"delta\": {},\n", v.delta));
        s.push_str(&format!("        \"limit\": {},\n", v.limit));
        s.push_str(&format!(
            "        \"message\": {}\n",
            escape_json_string(&v.message)
        ));
        s.push_str(if i + 1 < eval.violations.len() {
            "      },\n"
        } else {
            "      }\n    "
        });
    }
    s.push_str("]\n");
    s.push_str("  },\n");

    s.push_str("  \"cores\": [");
    if !diff.cores.is_empty() {
        s.push('\n');
    }
    for (i, c) in diff.cores.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!("      \"core_id\": {},\n", c.core_id));
        s.push_str(&format!(
            "      \"name\": {},\n",
            escape_json_string(&c.name)
        ));
        s.push_str(&format!("      \"status\": \"{}\",\n", c.status.as_str()));
        s.push_str(&format!("      \"unified_stack\": {},\n", c.unified_stack));
        s.push_str(&format!(
            "      \"baseline_ustack_bytes\": {},\n",
            c.baseline_ustack_bytes
        ));
        s.push_str(&format!(
            "      \"current_ustack_bytes\": {},\n",
            c.current_ustack_bytes
        ));
        s.push_str(&format!(
            "      \"delta_ustack_bytes\": {},\n",
            c.delta_ustack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_istack_bytes\": {},\n",
            c.baseline_istack_bytes
        ));
        s.push_str(&format!(
            "      \"current_istack_bytes\": {},\n",
            c.current_istack_bytes
        ));
        s.push_str(&format!(
            "      \"delta_istack_bytes\": {},\n",
            c.delta_istack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_total_stack_bytes\": {},\n",
            c.baseline_total_stack_bytes
        ));
        s.push_str(&format!(
            "      \"current_total_stack_bytes\": {},\n",
            c.current_total_stack_bytes
        ));
        s.push_str(&format!(
            "      \"delta_total_stack_bytes\": {},\n",
            c.delta_total_stack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_csa_frames\": {},\n",
            c.baseline_csa_frames
        ));
        s.push_str(&format!(
            "      \"current_csa_frames\": {},\n",
            c.current_csa_frames
        ));
        s.push_str(&format!(
            "      \"delta_csa_frames\": {}\n",
            c.delta_csa_frames
        ));
        s.push_str(if i + 1 < diff.cores.len() {
            "    },\n"
        } else {
            "    }\n  "
        });
    }
    s.push_str("],\n");

    s.push_str("  \"entries\": [");
    if !diff.entries.is_empty() {
        s.push('\n');
    }
    for (i, e) in diff.entries.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"entry\": {},\n",
            escape_json_string(&e.entry)
        ));
        if demangle {
            s.push_str(&format!(
                "      \"demangled_name\": {},\n",
                escape_json_string(&fmt_sym(&e.entry, true))
            ));
        }
        s.push_str(&format!("      \"status\": \"{}\",\n", e.status.as_str()));
        s.push_str(&format!(
            "      \"baseline_worst_stack_bytes\": {},\n",
            fmt_opt_u64(e.baseline_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"current_worst_stack_bytes\": {},\n",
            fmt_opt_u64(e.current_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"delta_stack_bytes\": {},\n",
            e.delta_stack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_worst_csa_frames\": {},\n",
            fmt_opt_u64(e.baseline_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"current_worst_csa_frames\": {},\n",
            fmt_opt_u64(e.current_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"delta_csa_frames\": {},\n",
            e.delta_csa_frames
        ));
        s.push_str(&format!("      \"chain_changed\": {},\n", e.chain_changed));
        s.push_str("      \"baseline_critical_chain\": ");
        push_json_str_array(&mut s, &e.baseline_critical_chain, demangle);
        s.push_str(",\n");
        s.push_str("      \"current_critical_chain\": ");
        push_json_str_array(&mut s, &e.current_critical_chain, demangle);
        s.push('\n');
        s.push_str(if i + 1 < diff.entries.len() {
            "    },\n"
        } else {
            "    }\n  "
        });
    }
    s.push_str("],\n");

    s.push_str("  \"isrs\": [");
    if !diff.isrs.is_empty() {
        s.push('\n');
    }
    for (i, isr) in diff.isrs.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"symbol\": {},\n",
            escape_json_string(&isr.symbol)
        ));
        if demangle {
            s.push_str(&format!(
                "      \"demangled_name\": {},\n",
                escape_json_string(&fmt_sym(&isr.symbol, true))
            ));
        }
        s.push_str(&format!("      \"status\": \"{}\",\n", isr.status.as_str()));
        s.push_str(&format!(
            "      \"baseline_priority\": {},\n",
            fmt_opt_u32_json(isr.baseline_priority)
        ));
        s.push_str(&format!(
            "      \"current_priority\": {},\n",
            fmt_opt_u32_json(isr.current_priority)
        ));
        s.push_str(&format!(
            "      \"baseline_worst_stack_bytes\": {},\n",
            fmt_opt_u64(isr.baseline_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"current_worst_stack_bytes\": {},\n",
            fmt_opt_u64(isr.current_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"delta_stack_bytes\": {},\n",
            isr.delta_stack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_worst_csa_frames\": {},\n",
            fmt_opt_u64(isr.baseline_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"current_worst_csa_frames\": {},\n",
            fmt_opt_u64(isr.current_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"delta_csa_frames\": {},\n",
            isr.delta_csa_frames
        ));
        s.push_str(&format!(
            "      \"chain_changed\": {},\n",
            isr.chain_changed
        ));
        s.push_str("      \"baseline_critical_chain\": ");
        push_json_str_array(&mut s, &isr.baseline_critical_chain, demangle);
        s.push_str(",\n");
        s.push_str("      \"current_critical_chain\": ");
        push_json_str_array(&mut s, &isr.current_critical_chain, demangle);
        s.push('\n');
        s.push_str(if i + 1 < diff.isrs.len() {
            "    },\n"
        } else {
            "    }\n  "
        });
    }
    s.push_str("],\n");

    s.push_str("  \"traps\": [");
    if !diff.traps.is_empty() {
        s.push('\n');
    }
    for (i, tr) in diff.traps.iter().enumerate() {
        s.push_str("    {\n");
        s.push_str(&format!(
            "      \"symbol\": {},\n",
            escape_json_string(&tr.symbol)
        ));
        if demangle {
            s.push_str(&format!(
                "      \"demangled_name\": {},\n",
                escape_json_string(&fmt_sym(&tr.symbol, true))
            ));
        }
        s.push_str(&format!(
            "      \"table_kind\": {},\n",
            escape_json_string(tr.table_kind.as_str())
        ));
        s.push_str(&format!("      \"trap_class\": {},\n", tr.trap_class));
        s.push_str(&format!("      \"status\": \"{}\",\n", tr.status.as_str()));
        s.push_str(&format!(
            "      \"baseline_worst_stack_bytes\": {},\n",
            fmt_opt_u64(tr.baseline_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"current_worst_stack_bytes\": {},\n",
            fmt_opt_u64(tr.current_worst_stack_bytes)
        ));
        s.push_str(&format!(
            "      \"delta_stack_bytes\": {},\n",
            tr.delta_stack_bytes
        ));
        s.push_str(&format!(
            "      \"baseline_worst_csa_frames\": {},\n",
            fmt_opt_u64(tr.baseline_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"current_worst_csa_frames\": {},\n",
            fmt_opt_u64(tr.current_worst_csa_frames)
        ));
        s.push_str(&format!(
            "      \"delta_csa_frames\": {},\n",
            tr.delta_csa_frames
        ));
        s.push_str(&format!("      \"chain_changed\": {},\n", tr.chain_changed));
        s.push_str("      \"baseline_critical_chain\": ");
        push_json_str_array(&mut s, &tr.baseline_critical_chain, demangle);
        s.push_str(",\n");
        s.push_str("      \"current_critical_chain\": ");
        push_json_str_array(&mut s, &tr.current_critical_chain, demangle);
        s.push('\n');
        s.push_str(if i + 1 < diff.traps.len() {
            "    },\n"
        } else {
            "    }\n  "
        });
    }
    s.push_str("],\n");

    let fs = &diff.function_summary;
    s.push_str(&format!(
        "  \"function_summary\": {{\"total\": {}, \"added\": {}, \"removed\": {}, \"grown\": {}, \"shrunk\": {}, \"changed\": {}, \"unchanged\": {}}},\n",
        fs.total, fs.added, fs.removed, fs.grown, fs.shrunk, fs.changed, fs.unchanged
    ));

    s.push_str("  \"functions\": [");
    if !diff.functions.is_empty() {
        s.push('\n');
    }
    for (i, f) in diff.functions.iter().enumerate() {
        s.push_str("    {");
        s.push_str(&format!("\"symbol\": {}", escape_json_string(&f.name)));
        if demangle {
            s.push_str(&format!(
                ", \"demangled_name\": {}",
                escape_json_string(&fmt_sym(&f.name, true))
            ));
        }
        s.push_str(&format!(
            ", \"status\": \"{}\", \"baseline_frame_bytes\": {}, \"current_frame_bytes\": {}, \"delta_frame_bytes\": {}, \"baseline_has_svlcx\": {}, \"current_has_svlcx\": {}, \"svlcx_changed\": {}}}",
            f.status.as_str(),
            fmt_opt_u64(f.baseline_frame_bytes),
            fmt_opt_u64(f.current_frame_bytes),
            f.delta_frame_bytes,
            fmt_opt_bool_json(f.baseline_has_svlcx),
            fmt_opt_bool_json(f.current_has_svlcx),
            f.svlcx_changed,
        ));
        s.push_str(if i + 1 < diff.functions.len() {
            ",\n"
        } else {
            "\n  "
        });
    }
    s.push_str("]\n");
    s.push_str("}\n");
    s
}

/// Render a deterministic CSV diff report.
pub fn render_diff_csv(diff: &StackDiffReport, eval: &DeltaGateEvaluation) -> String {
    render_diff_csv_with_options(diff, eval, false)
}

pub fn render_diff_csv_with_options(
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
    demangle: bool,
) -> String {
    let mut out = String::from(
        "record_type,name,status,baseline_stack_bytes,current_stack_bytes,delta_stack_bytes,\
         baseline_csa_frames,current_csa_frames,delta_csa_frames,baseline_has_svlcx,\
         current_has_svlcx,delta_limit,delta_status,baseline_critical_chain,current_critical_chain\n",
    );

    for f in &diff.functions {
        out.push_str(&format!(
            "function,{},{},{},{},{},,,,{},{},,,,\n",
            csv_escape(&fmt_sym(&f.name, demangle)),
            f.status.as_str(),
            fmt_opt_u64_csv(f.baseline_frame_bytes),
            fmt_opt_u64_csv(f.current_frame_bytes),
            f.delta_frame_bytes,
            fmt_opt_bool_csv(f.baseline_has_svlcx),
            fmt_opt_bool_csv(f.current_has_svlcx),
        ));
    }

    for e in &diff.entries {
        out.push_str(&format!(
            "entry,{},{},{},{},{},{},{},{},,,,,{},{}\n",
            csv_escape(&fmt_sym(&e.entry, demangle)),
            e.status.as_str(),
            fmt_opt_u64_csv(e.baseline_worst_stack_bytes),
            fmt_opt_u64_csv(e.current_worst_stack_bytes),
            e.delta_stack_bytes,
            fmt_opt_u64_csv(e.baseline_worst_csa_frames),
            fmt_opt_u64_csv(e.current_worst_csa_frames),
            e.delta_csa_frames,
            csv_escape(&fmt_chain(&e.baseline_critical_chain, " -> ", demangle)),
            csv_escape(&fmt_chain(&e.current_critical_chain, " -> ", demangle)),
        ));
    }

    for isr in &diff.isrs {
        out.push_str(&format!(
            "isr,{},{},{},{},{},{},{},{},,,,,{},{}\n",
            csv_escape(&fmt_sym(&isr.symbol, demangle)),
            isr.status.as_str(),
            fmt_opt_u64_csv(isr.baseline_worst_stack_bytes),
            fmt_opt_u64_csv(isr.current_worst_stack_bytes),
            isr.delta_stack_bytes,
            fmt_opt_u64_csv(isr.baseline_worst_csa_frames),
            fmt_opt_u64_csv(isr.current_worst_csa_frames),
            isr.delta_csa_frames,
            csv_escape(&fmt_chain(&isr.baseline_critical_chain, " -> ", demangle)),
            csv_escape(&fmt_chain(&isr.current_critical_chain, " -> ", demangle)),
        ));
    }

    for tr in &diff.traps {
        out.push_str(&format!(
            "trap,{},{},{},{},{},{},{},{},,,,,{},{}\n",
            csv_escape(&fmt_sym(&tr.symbol, demangle)),
            tr.status.as_str(),
            fmt_opt_u64_csv(tr.baseline_worst_stack_bytes),
            fmt_opt_u64_csv(tr.current_worst_stack_bytes),
            tr.delta_stack_bytes,
            fmt_opt_u64_csv(tr.baseline_worst_csa_frames),
            fmt_opt_u64_csv(tr.current_worst_csa_frames),
            tr.delta_csa_frames,
            csv_escape(&fmt_chain(&tr.baseline_critical_chain, " -> ", demangle)),
            csv_escape(&fmt_chain(&tr.current_critical_chain, " -> ", demangle)),
        ));
    }

    for c in &diff.cores {
        let core_failed = eval.violations.iter().any(|v| v.core_id == Some(c.core_id));
        let c_status = if core_failed { "fail" } else { "pass" };
        out.push_str(&format!(
            "core_ustack,{},{},{},{},{},,,,,,,,,\n",
            csv_escape(&c.name),
            c.status.as_str(),
            c.baseline_ustack_bytes,
            c.current_ustack_bytes,
            c.delta_ustack_bytes,
        ));
        out.push_str(&format!(
            "core_istack,{},{},{},{},{},,,,,,,,,\n",
            csv_escape(&c.name),
            c.status.as_str(),
            c.baseline_istack_bytes,
            c.current_istack_bytes,
            c.delta_istack_bytes,
        ));
        out.push_str(&format!(
            "core,{},{},{},{},{},{},{},{},,,,{},{},\n",
            csv_escape(&c.name),
            c.status.as_str(),
            c.baseline_total_stack_bytes,
            c.current_total_stack_bytes,
            c.delta_total_stack_bytes,
            c.baseline_csa_frames,
            c.current_csa_frames,
            c.delta_csa_frames,
            "",
            c_status,
        ));
    }

    let sys_limit = eval
        .max_delta_stack
        .map(|v| v.to_string())
        .unwrap_or_default();
    let sys_status = if eval.passed { "pass" } else { "fail" };
    let sys_change = if diff.delta_stack_bytes != 0 || diff.delta_csa_frames != 0 {
        DiffStatus::Changed.as_str()
    } else {
        DiffStatus::Unchanged.as_str()
    };
    out.push_str(&format!(
        "system,system_total,{},{},{},{},{},{},{},,,{},{},,\n",
        sys_change,
        diff.baseline_worst_stack_bytes,
        diff.current_worst_stack_bytes,
        diff.delta_stack_bytes,
        diff.baseline_worst_csa_frames,
        diff.current_worst_csa_frames,
        diff.delta_csa_frames,
        sys_limit,
        sys_status,
    ));

    out
}

/// Render a deterministic SARIF 2.1.0 diff report including delta-gate
/// violations and diff audit summaries alongside current strict/budget checks.
pub fn render_diff_sarif(
    current: &AnalysisReport,
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
    elf_path: Option<&str>,
) -> String {
    render_diff_sarif_with_options(current, diff, eval, elf_path, false)
}

pub fn render_diff_sarif_with_options(
    current: &AnalysisReport,
    diff: &StackDiffReport,
    eval: &DeltaGateEvaluation,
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

    // Delta gate breaches (errors).
    for v in &eval.violations {
        let mut props = vec![
            ("kind".into(), escape_json_string(v.kind.as_str())),
            ("baseline_value".into(), v.baseline_value.to_string()),
            ("current_value".into(), v.current_value.to_string()),
            ("delta".into(), v.delta.to_string()),
            ("limit".into(), v.limit.to_string()),
        ];
        if let Some(cid) = v.core_id {
            props.push(("core_id".into(), cid.to_string()));
        }
        if let Some(cname) = &v.core_name {
            props.push(("core".into(), escape_json_string(cname)));
        }
        results.push(SarifResult {
            rule_id: v.kind.sarif_rule_id(),
            level: "error",
            message: v.message.clone(),
            symbol: None,
            props,
        });
    }

    // Current strict-mode findings (sorted/deterministic).
    for sym in &current.unknown_frame_functions {
        let dsym = fmt_sym(sym, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-001",
            level: "error",
            message: format!(
                "Reachable function '{dsym}' has an unknown stack frame size; add a stack_overrides entry or emit .stack_sizes"
            ),
            symbol: Some(dsym.clone().into_owned()),
            props: vec![("symbol".into(), escape_json_string(&dsym))],
        });
    }
    for sym in &current.dynamic_stack_functions {
        let dsym = fmt_sym(sym, demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-002",
            level: "error",
            message: format!(
                "Reachable function '{dsym}' performs dynamic stack allocation; bound it explicitly via stack_overrides"
            ),
            symbol: Some(dsym.clone().into_owned()),
            props: vec![("symbol".into(), escape_json_string(&dsym))],
        });
    }
    for scc in &current.recursive_sccs {
        let joined = fmt_chain(scc, ", ", demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-003",
            level: "error",
            message: format!("Recursive call cycle detected: [{joined}]"),
            symbol: scc.first().map(|s| fmt_sym(s, demangle).into_owned()),
            props: vec![("scc".into(), escape_json_string(&joined))],
        });
    }
    for caller in &current.unresolved_indirect_callers {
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

    // Diff summary notes for system, cores, and changed entries/ISRs/traps.
    results.push(SarifResult {
        rule_id: "RUSTAUTO-STACK-017",
        level: "note",
        message: format!(
            "System diff: stack {} B -> {} B ({} B), CSA {} -> {} ({} frames), delta_gates={}",
            diff.baseline_worst_stack_bytes,
            diff.current_worst_stack_bytes,
            fmt_signed_delta(diff.delta_stack_bytes),
            diff.baseline_worst_csa_frames,
            diff.current_worst_csa_frames,
            fmt_signed_delta(diff.delta_csa_frames),
            if eval.passed { "pass" } else { "fail" },
        ),
        symbol: None,
        props: vec![
            ("record_type".into(), "\"system_diff\"".into()),
            (
                "baseline_worst_stack_bytes".into(),
                diff.baseline_worst_stack_bytes.to_string(),
            ),
            (
                "current_worst_stack_bytes".into(),
                diff.current_worst_stack_bytes.to_string(),
            ),
            (
                "delta_stack_bytes".into(),
                diff.delta_stack_bytes.to_string(),
            ),
            (
                "baseline_worst_csa_frames".into(),
                diff.baseline_worst_csa_frames.to_string(),
            ),
            (
                "current_worst_csa_frames".into(),
                diff.current_worst_csa_frames.to_string(),
            ),
            ("delta_csa_frames".into(), diff.delta_csa_frames.to_string()),
            ("delta_gates_passed".into(), eval.passed.to_string()),
        ],
    });

    for e in &diff.entries {
        if e.status == DiffStatus::Unchanged {
            continue;
        }
        let dentry = fmt_sym(&e.entry, demangle);
        let old_c = fmt_chain(&e.baseline_critical_chain, " -> ", demangle);
        let new_c = fmt_chain(&e.current_critical_chain, " -> ", demangle);
        results.push(SarifResult {
            rule_id: "RUSTAUTO-STACK-017",
            level: "note",
            message: format!(
                "Entry '{dentry}' [{}]: stack {} B -> {} B ({} B), CSA {} -> {} ({}), chain_changed={}",
                e.status.as_str(),
                fmt_opt_u64_dash(e.baseline_worst_stack_bytes),
                fmt_opt_u64_dash(e.current_worst_stack_bytes),
                fmt_signed_delta(e.delta_stack_bytes),
                fmt_opt_u64_dash(e.baseline_worst_csa_frames),
                fmt_opt_u64_dash(e.current_worst_csa_frames),
                fmt_signed_delta(e.delta_csa_frames),
                e.chain_changed,
            ),
            symbol: Some(dentry.clone().into_owned()),
            props: vec![
                ("record_type".into(), "\"entry_diff\"".into()),
                ("entry".into(), escape_json_string(&dentry)),
                ("delta_stack_bytes".into(), e.delta_stack_bytes.to_string()),
                ("delta_csa_frames".into(), e.delta_csa_frames.to_string()),
                ("chain_changed".into(), e.chain_changed.to_string()),
                ("baseline_critical_chain".into(), escape_json_string(&old_c)),
                ("current_critical_chain".into(), escape_json_string(&new_c)),
            ],
        });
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
            "RUSTAUTO-STACK-012",
            "StackDeltaExceeded",
            "System worst-case stack growth exceeds configured max_delta_stack limit",
        ),
        (
            "RUSTAUTO-STACK-013",
            "CsaDeltaExceeded",
            "System worst-case TriCore CSA growth exceeds configured max_delta_csa limit",
        ),
        (
            "RUSTAUTO-STACK-014",
            "CoreUstackDeltaExceeded",
            "Per-core stack/USTACK growth exceeds configured max_delta_ustack_bytes limit",
        ),
        (
            "RUSTAUTO-STACK-015",
            "CoreIstackDeltaExceeded",
            "Per-core TriCore ISTACK growth exceeds configured max_delta_istack_bytes limit",
        ),
        (
            "RUSTAUTO-STACK-016",
            "CoreCsaDeltaExceeded",
            "Per-core TriCore CSA growth exceeds configured max_delta_csa_frames limit",
        ),
        (
            "RUSTAUTO-STACK-017",
            "StackDiffSummary",
            "Stack and CSA baseline diff audit summary",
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
    s.push_str("        \"mode\": \"diff\",\n");
    s.push_str(&format!("        \"arch\": \"{}\",\n", diff.arch));
    s.push_str(&format!(
        "        \"baseline_worst_stack_bytes\": {},\n",
        diff.baseline_worst_stack_bytes
    ));
    s.push_str(&format!(
        "        \"current_worst_stack_bytes\": {},\n",
        diff.current_worst_stack_bytes
    ));
    s.push_str(&format!(
        "        \"delta_stack_bytes\": {},\n",
        diff.delta_stack_bytes
    ));
    s.push_str(&format!(
        "        \"baseline_worst_csa_frames\": {},\n",
        diff.baseline_worst_csa_frames
    ));
    s.push_str(&format!(
        "        \"current_worst_csa_frames\": {},\n",
        diff.current_worst_csa_frames
    ));
    s.push_str(&format!(
        "        \"delta_csa_frames\": {},\n",
        diff.delta_csa_frames
    ));
    s.push_str(&format!(
        "        \"delta_gates_passed\": {},\n",
        eval.passed
    ));
    s.push_str(&format!(
        "        \"budget_passed\": {},\n",
        current.budget_passed()
    ));
    s.push_str(&format!(
        "        \"strict_passed\": {}\n",
        current.strict_passed()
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
