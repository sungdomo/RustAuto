use rustauto_elf::demangle_with_suffix;
use rustauto_stack_analyzer::{
    AnalysisReport, AnalyzerConfig, IsrSpec, analyze_elf_with_config, compute_stack_diff,
    evaluate_delta_gates, parse_analysis_report_json, parse_config_json, parse_indirect_bounds,
    render_csv_with_options, render_diff_csv_with_options, render_diff_human_with_options,
    render_diff_json_with_options, render_diff_sarif_with_options, render_dot_with_options,
    render_json_with_options, render_sarif_with_options,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use rustauto_targets::json::escape_json_string;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process;

const TOOL_NAME: &str = "rustauto-stack-analyzer";
const USAGE_LINE: &str = "rustauto-stack-analyzer <elf32> [OPTIONS] | rustauto-stack-analyzer diff <old> <new> [OPTIONS]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    elf_path: String,
    baseline_path: Option<String>,
    diff_subcommand: bool,
    config_path: Option<String>,
    entries: Vec<String>,
    isrs: Vec<IsrSpec>,
    max_stack: Option<u64>,
    max_csa: Option<u64>,
    max_delta_stack: Option<u64>,
    max_delta_csa: Option<u64>,
    indirect_path: Option<String>,
    dot_path: Option<String>,
    csv_path: Option<String>,
    sarif_path: Option<String>,
    json_out_path: Option<String>,
    strict: Option<bool>,
    as_json: bool,
    demangle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliOutcome {
    Help,
    Version,
    Run(Box<CliArgs>),
}

fn help_text() -> &'static str {
    "\
Usage: rustauto-stack-analyzer <elf32> [OPTIONS]
       rustauto-stack-analyzer diff <old> <new> [OPTIONS]

Static worst-case stack-usage, TriCore CSA frame, and call-graph analyzer
for TriCore (EM_TRICORE) and RH850 (EM_V800) ELF32 binaries.

Arguments:
  <elf32>                   Path to ELF32 object or executable (use '--' before paths starting with '-')
  diff <old> <new>          Compare baseline <old> (ELF32 or AnalysisReport JSON snapshot) against <new> ELF32

Options:
  --baseline <path>         Compare against baseline ELF32 binary or saved AnalysisReport JSON snapshot
  --config <file.json>      Load JSON analyzer configuration manifest
  --entry <sym>             Add entry-point symbol (repeatable)
  --isr <sym>:<prio>        Add ISR symbol and numeric priority (repeatable)
  --max-stack <bytes>       Fail if worst-case stack exceeds <bytes>
  --max-csa <frames>        Fail if worst-case TriCore CSA frames exceed <frames>
  --max-delta-stack <bytes> Fail if worst-case stack grows by more than <bytes> vs baseline
  --max-delta-csa <frames>  Fail if worst-case TriCore CSA frames grow by more than <frames> vs baseline
  --indirect-calls <file>   Load indirect-call bounds ('caller[@offset]: callee1, callee2')
  --dot <path>              Write Graphviz DOT call graph to <path>
  --csv <path>              Write deterministic CSV audit/diff report to <path>
  --sarif <path>            Write deterministic SARIF 2.1.0 audit/diff report to <path>
  --json-out <path>         Write deterministic JSON snapshot (or diff JSON) to <path>
  --strict                  Fail on recursion, unresolved indirect calls, unknown or dynamic frames
  --no-strict               Disable strict mode (overrides 'strict: true' from --config)
  --demangle                Demangle Rust (v0/legacy) and common C++ Itanium symbols in output
  --json                    Emit machine-readable JSON report to stdout
  -h, --help                Print this help message and exit 0
  -V, --version             Print version information and exit 0

Exit codes:
  0  Analysis passed (or --help / --version displayed)
  1  File, config, symbol validation, baseline mismatch, strict, budget, or delta gate error
  2  Invalid command-line arguments

Config schema (--config <file.json>):
  entries          string[]                                     Entry-point symbols (merged with --entry)
  isrs             [{\"symbol\": str, \"priority\": u32,            ISRs for preemption nesting (merged with --isr);
                    \"core\"?: u8|[u8], \"cores\"?: u8|[u8]}]       optional per-ISR core binding(s)
  indirect_calls   {\"caller[@offset]\": string[]}                Indirect-call target bounds (merged with --indirect-calls)
  stack_overrides  {\"symbol\": u64}                              Manual frame-size overrides in bytes
  recursion_bounds {\"symbol\": u32}                              Positive recursion depth bounds (>= 1) for bounded cycles
  isr_cores        {\"symbol\": u8 | u8[]}                        Bind ISR symbols to specific core IDs
  cores            {\"<id>\": {\"entries\"?, \"isrs\"?,                Per-core entries, ISRs, absolute budgets, and
                    \"ustack_budget_bytes\"|\"max_ustack\"?,        delta regression limits
                    \"istack_budget_bytes\"|\"max_istack\"?,
                    \"csa_budget_frames\"|\"max_csa\"?,
                    \"max_delta_ustack_bytes\"?,
                    \"max_delta_istack_bytes\"?,
                    \"max_delta_csa_frames\"?}}
  max_stack        u64 | null                                   Max stack budget in bytes (overridden by --max-stack)
  max_csa          u64 | null                                   Max TriCore CSA frames (overridden by --max-csa)
  max_delta_stack  u64 | null                                   Max stack growth in bytes vs baseline (requires --baseline or diff)
  max_delta_csa    u64 | null                                   Max CSA frame growth vs baseline (requires --baseline or diff)
  strict           bool                                         Enable strict mode (overridden by --strict/--no-strict)
"
}

fn parse_cli_args(args: &[String]) -> Result<CliOutcome, String> {
    if args.is_empty() {
        return Err("missing required <elf32> input file".to_string());
    }

    let mut diff_subcommand = false;
    let mut positionals: Vec<String> = Vec::new();
    let mut baseline_flag: Option<String> = None;
    let mut config_path: Option<String> = None;
    let mut entries: Vec<String> = Vec::new();
    let mut isrs: Vec<IsrSpec> = Vec::new();
    let mut max_stack: Option<u64> = None;
    let mut max_csa: Option<u64> = None;
    let mut max_delta_stack: Option<u64> = None;
    let mut max_delta_csa: Option<u64> = None;
    let mut indirect_path: Option<String> = None;
    let mut dot_path: Option<String> = None;
    let mut csv_path: Option<String> = None;
    let mut sarif_path: Option<String> = None;
    let mut json_out_path: Option<String> = None;
    let mut strict: Option<bool> = None;
    let mut as_json = false;
    let mut demangle = false;

    let mut parser = ArgParser::new(args);
    while let Some(token) = parser.next_token() {
        match token {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliOutcome::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliOutcome::Version);
            }
            ArgToken::Flag {
                name: "--baseline",
                inline_value,
            } => {
                baseline_flag = Some(
                    parser
                        .take_value("--baseline", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--config",
                inline_value,
            } => {
                config_path = Some(
                    parser
                        .take_value("--config", inline_value, Some("<file.json>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--entry",
                inline_value,
            } => {
                entries.push(
                    parser
                        .take_value("--entry", inline_value, Some("<sym>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--isr",
                inline_value,
            } => {
                let spec = parser.take_value("--isr", inline_value, Some("<sym>:<prio>"))?;
                let Some((sym, prio_s)) = spec.split_once(':') else {
                    return Err(format!(
                        "invalid --isr value '{spec}': expected '<sym>:<prio>'"
                    ));
                };
                if sym.trim().is_empty() {
                    return Err(format!(
                        "invalid --isr value '{spec}': symbol name before ':' cannot be empty"
                    ));
                }
                let priority: u32 = prio_s.parse().map_err(|_| {
                    format!(
                        "invalid --isr priority '{prio_s}' in '{spec}': expected unsigned 32-bit integer"
                    )
                })?;
                isrs.push(IsrSpec {
                    symbol: sym.to_string(),
                    priority,
                });
            }
            ArgToken::Flag {
                name: "--max-stack",
                inline_value,
            } => {
                let v = parser.take_value("--max-stack", inline_value, Some("<bytes>"))?;
                let parsed: u64 = v.parse().map_err(|_| {
                    format!("invalid --max-stack value '{v}': expected non-negative integer")
                })?;
                max_stack = Some(parsed);
            }
            ArgToken::Flag {
                name: "--max-csa",
                inline_value,
            } => {
                let v = parser.take_value("--max-csa", inline_value, Some("<frames>"))?;
                let parsed: u64 = v.parse().map_err(|_| {
                    format!("invalid --max-csa value '{v}': expected non-negative integer")
                })?;
                max_csa = Some(parsed);
            }
            ArgToken::Flag {
                name: "--max-delta-stack",
                inline_value,
            } => {
                let v = parser.take_value("--max-delta-stack", inline_value, Some("<bytes>"))?;
                let parsed: u64 = v.parse().map_err(|_| {
                    format!("invalid --max-delta-stack value '{v}': expected non-negative integer")
                })?;
                max_delta_stack = Some(parsed);
            }
            ArgToken::Flag {
                name: "--max-delta-csa",
                inline_value,
            } => {
                let v = parser.take_value("--max-delta-csa", inline_value, Some("<frames>"))?;
                let parsed: u64 = v.parse().map_err(|_| {
                    format!("invalid --max-delta-csa value '{v}': expected non-negative integer")
                })?;
                max_delta_csa = Some(parsed);
            }
            ArgToken::Flag {
                name: "--indirect-calls",
                inline_value,
            } => {
                indirect_path = Some(
                    parser
                        .take_value("--indirect-calls", inline_value, Some("<file>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--dot",
                inline_value,
            } => {
                dot_path = Some(
                    parser
                        .take_value("--dot", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--csv",
                inline_value,
            } => {
                csv_path = Some(
                    parser
                        .take_value("--csv", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--sarif",
                inline_value,
            } => {
                sarif_path = Some(
                    parser
                        .take_value("--sarif", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--json-out",
                inline_value,
            } => {
                json_out_path = Some(
                    parser
                        .take_value("--json-out", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--strict",
                inline_value,
            } => {
                ArgParser::reject_value("--strict", inline_value)?;
                strict = Some(true);
            }
            ArgToken::Flag {
                name: "--no-strict",
                inline_value,
            } => {
                ArgParser::reject_value("--no-strict", inline_value)?;
                strict = Some(false);
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                as_json = true;
            }
            ArgToken::Flag {
                name: "--demangle",
                inline_value,
            } => {
                ArgParser::reject_value("--demangle", inline_value)?;
                demangle = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown flag '{name}'"));
            }
            ArgToken::Positional(other) => {
                if !diff_subcommand
                    && positionals.is_empty()
                    && !parser.is_positional_only()
                    && other == "diff"
                {
                    diff_subcommand = true;
                } else {
                    positionals.push(other.to_string());
                }
            }
        }
    }

    let (elf_path, baseline_path) = if diff_subcommand {
        if baseline_flag.is_some() {
            return Err("cannot combine 'diff <old> <new>' with --baseline".to_string());
        }
        match positionals.len() {
            0 => return Err("diff requires <old> and <new> arguments".to_string()),
            1 => return Err("diff requires a second <new> ELF32 argument".to_string()),
            2 => (positionals[1].clone(), Some(positionals[0].clone())),
            _ => {
                return Err(format!(
                    "unexpected positional argument '{}' in diff mode",
                    positionals[2]
                ));
            }
        }
    } else {
        match positionals.len() {
            0 => return Err("missing required <elf32> input file".to_string()),
            1 => (positionals[0].clone(), baseline_flag),
            _ => {
                return Err(format!(
                    "unexpected positional argument '{}' (ELF path already set to '{}')",
                    positionals[1], positionals[0]
                ));
            }
        }
    };

    Ok(CliOutcome::Run(Box::new(CliArgs {
        elf_path,
        baseline_path,
        diff_subcommand,
        config_path,
        entries,
        isrs,
        max_stack,
        max_csa,
        max_delta_stack,
        max_delta_csa,
        indirect_path,
        dot_path,
        csv_path,
        sarif_path,
        json_out_path,
        strict,
        as_json,
        demangle,
    })))
}

fn fmt_sym(name: &str, demangle: bool) -> std::borrow::Cow<'_, str> {
    if demangle {
        demangle_with_suffix(name)
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

fn fmt_list(items: &[String], sep: &str, demangle: bool) -> String {
    if !demangle {
        return items.join(sep);
    }
    items
        .iter()
        .map(|s| demangle_with_suffix(s))
        .collect::<Vec<_>>()
        .join(sep)
}

fn format_scc_chain(scc: &[String], demangle: bool) -> String {
    match scc {
        [] => String::new(),
        [single] => {
            let d = fmt_sym(single, demangle);
            format!("{d} -> {d}")
        }
        many => format!(
            "{} -> {}",
            fmt_list(many, " -> ", demangle),
            fmt_sym(&many[0], demangle)
        ),
    }
}

fn format_frames(n: u64) -> String {
    if n == 1 {
        "1 frame".to_string()
    } else {
        format!("{n} frames")
    }
}

fn format_budget_status(used: u64, limit: Option<u64>, unit_fn: fn(u64) -> String) -> String {
    match limit {
        Some(max) => {
            let status = if used <= max { "PASS" } else { "FAIL" };
            format!("{} / {} [{status}]", unit_fn(used), unit_fn(max))
        }
        None => format!("{} (budget: none)", unit_fn(used)),
    }
}

fn format_bytes(n: u64) -> String {
    format!("{n} B")
}

fn collect_issue_flags(
    has_cycle: bool,
    unresolved_indirect: bool,
    has_unknown_frame: bool,
    has_dynamic_stack: bool,
) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if has_cycle {
        flags.push("recursive cycle");
    }
    if unresolved_indirect {
        flags.push("unresolved indirect");
    }
    if has_unknown_frame {
        flags.push("unknown frame");
    }
    if has_dynamic_stack {
        flags.push("dynamic stack");
    }
    flags
}

fn format_human_report(report: &AnalysisReport, demangle: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "rustauto-stack-analyzer: {} ({} functions)",
        report.arch,
        report.functions.len()
    );

    let _ = writeln!(out);
    let _ = writeln!(out, "Summary:");
    let _ = writeln!(
        out,
        "  System worst stack: {}",
        format_budget_status(
            report.system_worst_stack_bytes,
            report.effective_max_stack_bytes,
            format_bytes,
        )
    );
    let _ = writeln!(
        out,
        "  System worst CSA:   {}",
        format_budget_status(
            report.system_worst_csa_frames,
            report.effective_max_csa_frames,
            format_frames,
        )
    );

    let has_any_budget =
        report.effective_max_stack_bytes.is_some() || report.effective_max_csa_frames.is_some();

    let _ = writeln!(out);
    let _ = writeln!(out, "Entries:");
    if report.entries.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for e in &report.entries {
            let status = if has_any_budget {
                if report.entry_budget_passed(e) {
                    " [PASS]"
                } else {
                    " [FAIL]"
                }
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "  {}: {} B, {} CSA (upper {}, lower {}){status}",
                fmt_sym(&e.entry, demangle),
                e.worst_stack_bytes,
                e.worst_csa_frames,
                e.worst_upper_csa_frames,
                e.worst_lower_csa_frames
            );
            let flags = collect_issue_flags(
                e.has_cycle,
                e.unresolved_indirect,
                e.has_unknown_frame,
                e.has_dynamic_stack,
            );
            if !flags.is_empty() {
                let _ = writeln!(out, "    flags: {}", flags.join(", "));
            }
            if !e.critical_chain.is_empty() {
                let _ = writeln!(
                    out,
                    "    chain: {}",
                    fmt_list(&e.critical_chain, " -> ", demangle)
                );
            }
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "ISRs:");
    if report.isrs.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for isr in &report.isrs {
            let _ = writeln!(
                out,
                "  {} (prio {}): {} B, {} CSA (upper {}, lower {})",
                fmt_sym(&isr.symbol, demangle),
                isr.priority,
                isr.worst_stack_bytes,
                isr.worst_csa_frames,
                isr.worst_upper_csa_frames,
                isr.worst_lower_csa_frames
            );
            let flags = collect_issue_flags(
                isr.has_cycle,
                isr.unresolved_indirect,
                isr.has_unknown_frame,
                isr.has_dynamic_stack,
            );
            if !flags.is_empty() {
                let _ = writeln!(out, "    flags: {}", flags.join(", "));
            }
            if !isr.critical_chain.is_empty() {
                let _ = writeln!(
                    out,
                    "    chain: {}",
                    fmt_list(&isr.critical_chain, " -> ", demangle)
                );
            }
        }
    }

    if !report.traps.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Traps:");
        for tr in &report.traps {
            let _ = writeln!(
                out,
                "  trap={} table={} class={} worst_stack={} B worst_csa={} (upper={} lower={}) chain={}",
                fmt_sym(&tr.symbol, demangle),
                tr.table_kind.as_str(),
                tr.trap_class,
                tr.worst_stack_bytes,
                tr.worst_csa_frames,
                tr.worst_upper_csa_frames,
                tr.worst_lower_csa_frames,
                fmt_list(&tr.critical_chain, " -> ", demangle)
            );
        }
    }

    if !report.cores.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Cores:");
        let fmt_b = |v: Option<u64>| match v {
            Some(n) => n.to_string(),
            None => "-".to_string(),
        };
        for c in &report.cores {
            if c.unified_stack {
                let _ = writeln!(
                    out,
                    "  core={} stack={}/{} B ({}) [user={} B, isr={} B, trap={} B] entries=[{}] isrs=[{}] traps=[{}]",
                    c.name,
                    c.worst_total_stack_bytes(),
                    fmt_b(c.effective_ustack_budget_bytes),
                    if c.ustack_passed() { "pass" } else { "fail" },
                    c.worst_ustack_bytes,
                    c.worst_isr_stack_bytes,
                    c.worst_trap_stack_bytes,
                    fmt_list(&c.entries, ", ", demangle),
                    fmt_list(&c.isrs, ", ", demangle),
                    fmt_list(&c.traps, ", ", demangle),
                );
            } else {
                let _ = writeln!(
                    out,
                    "  core={} ustack={}/{} B ({}) istack={}/{} B ({}) csa={}/{} ({}) entries=[{}] isrs=[{}] traps=[{}]",
                    c.name,
                    c.worst_ustack_bytes,
                    fmt_b(c.effective_ustack_budget_bytes),
                    if c.ustack_passed() { "pass" } else { "fail" },
                    c.worst_istack_bytes,
                    fmt_b(c.effective_istack_budget_bytes),
                    if c.istack_passed() { "pass" } else { "fail" },
                    c.worst_csa_frames,
                    fmt_b(c.effective_csa_budget_frames),
                    if c.csa_passed() { "pass" } else { "fail" },
                    fmt_list(&c.entries, ", ", demangle),
                    fmt_list(&c.isrs, ", ", demangle),
                    fmt_list(&c.traps, ", ", demangle),
                );
            }
        }
    }

    if !report.diagnostics.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Diagnostics:");
        for note in &report.diagnostics {
            let _ = writeln!(out, "  note: {note}");
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Issues:");
    if report.strict_passed() {
        let _ = writeln!(out, "  none");
    } else {
        if !report.recursive_sccs.is_empty() {
            let _ = writeln!(
                out,
                "  Recursive call cycles ({}):",
                report.recursive_sccs.len()
            );
            for scc in &report.recursive_sccs {
                let _ = writeln!(out, "    - {}", format_scc_chain(scc, demangle));
            }
        }
        if !report.unresolved_indirect_callers.is_empty() {
            let _ = writeln!(
                out,
                "  Unresolved indirect callers ({}): {}",
                report.unresolved_indirect_callers.len(),
                fmt_list(&report.unresolved_indirect_callers, ", ", demangle)
            );
        }
        if !report.unknown_frame_functions.is_empty() {
            let _ = writeln!(
                out,
                "  Unknown frame functions ({}): {}",
                report.unknown_frame_functions.len(),
                fmt_list(&report.unknown_frame_functions, ", ", demangle)
            );
        }
        if !report.dynamic_stack_functions.is_empty() {
            let _ = writeln!(
                out,
                "  Dynamic stack functions ({}): {}",
                report.dynamic_stack_functions.len(),
                fmt_list(&report.dynamic_stack_functions, ", ", demangle)
            );
        }
    }

    out
}

fn write_output_file(path: &str, contents: String) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, contents).map_err(|e| e.to_string())
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let cli = match parse_cli_args(&raw_args) {
        Ok(CliOutcome::Help) => {
            print_help(help_text());
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Run(cli)) => cli,
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    };

    let mut cfg = if let Some(cp) = &cli.config_path {
        let raw = fs::read_to_string(cp).unwrap_or_else(|e| {
            eprintln!("error reading config {cp}: {e}");
            process::exit(EXIT_ERROR);
        });
        parse_config_json(&raw).unwrap_or_else(|e| {
            eprintln!("config parse error in {cp}: {e}");
            process::exit(EXIT_ERROR);
        })
    } else {
        AnalyzerConfig::default()
    };

    cfg.entries.extend(cli.entries.clone());
    cfg.isrs.extend(cli.isrs.clone());
    if let Some(p) = &cli.indirect_path {
        let raw = fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("error reading indirect-calls file {p}: {e}");
            process::exit(EXIT_ERROR);
        });
        let parsed = parse_indirect_bounds(&raw).unwrap_or_else(|e| {
            eprintln!("indirect-calls parse error in {p}: {e}");
            process::exit(EXIT_ERROR);
        });
        for (caller, callees) in parsed {
            cfg.indirect_calls
                .entry(caller)
                .or_default()
                .extend(callees);
        }
    }
    if cli.max_stack.is_some() {
        cfg.max_stack = cli.max_stack;
    }
    if cli.max_csa.is_some() {
        cfg.max_csa = cli.max_csa;
    }
    if cli.max_delta_stack.is_some() {
        cfg.max_delta_stack = cli.max_delta_stack;
    }
    if cli.max_delta_csa.is_some() {
        cfg.max_delta_csa = cli.max_delta_csa;
    }
    if let Some(strict) = cli.strict {
        cfg.strict = strict;
    }

    // Fail closed if any delta gate is configured without --baseline or diff.
    if cli.baseline_path.is_none() && cfg.has_delta_gates() {
        eprintln!(
            "{TOOL_NAME}: delta gate configured (--max-delta-stack/--max-delta-csa or config max_delta_*) without --baseline or 'diff <old> <new>'"
        );
        process::exit(EXIT_ERROR);
    }

    let bytes = fs::read(&cli.elf_path).unwrap_or_else(|e| {
        eprintln!("error reading {}: {e}", cli.elf_path);
        process::exit(EXIT_ERROR);
    });

    let report = analyze_elf_with_config(&bytes, &cfg).unwrap_or_else(|e| {
        eprintln!("analysis error: {e}");
        process::exit(EXIT_ERROR);
    });

    if let Some(dp) = &cli.dot_path {
        write_output_file(dp, render_dot_with_options(&report, cli.demangle)).unwrap_or_else(|e| {
            eprintln!("error writing DOT {dp}: {e}");
            process::exit(EXIT_ERROR);
        });
    }

    let mut delta_failed = false;
    if let Some(baseline_path) = &cli.baseline_path {
        let baseline_bytes = fs::read(baseline_path).unwrap_or_else(|e| {
            eprintln!("error reading baseline {baseline_path}: {e}");
            process::exit(EXIT_ERROR);
        });
        let baseline_report = if baseline_bytes.starts_with(&[0x7F, b'E', b'L', b'F']) {
            analyze_elf_with_config(&baseline_bytes, &cfg).unwrap_or_else(|e| {
                eprintln!("baseline ELF32 analysis error in {baseline_path}: {e}");
                process::exit(EXIT_ERROR);
            })
        } else {
            let raw_json = std::str::from_utf8(&baseline_bytes).unwrap_or_else(|e| {
                eprintln!("baseline {baseline_path} is neither ELF32 nor valid UTF-8 JSON: {e}");
                process::exit(EXIT_ERROR);
            });
            parse_analysis_report_json(raw_json).unwrap_or_else(|e| {
                eprintln!("baseline JSON error in {baseline_path}: {e}");
                process::exit(EXIT_ERROR);
            })
        };

        let diff = compute_stack_diff(&baseline_report, &report).unwrap_or_else(|e| {
            eprintln!("diff error: {e}");
            process::exit(EXIT_ERROR);
        });
        let eval = evaluate_delta_gates(&diff, &cfg);

        if let Some(jp) = &cli.json_out_path {
            write_output_file(
                jp,
                render_diff_json_with_options(
                    &report,
                    &diff,
                    &eval,
                    Some(baseline_path),
                    Some(&cli.elf_path),
                    cli.demangle,
                ),
            )
            .unwrap_or_else(|e| {
                eprintln!("error writing JSON {jp}: {e}");
                process::exit(EXIT_ERROR);
            });
        }
        if let Some(cp) = &cli.csv_path {
            write_output_file(cp, render_diff_csv_with_options(&diff, &eval, cli.demangle))
                .unwrap_or_else(|e| {
                    eprintln!("error writing CSV {cp}: {e}");
                    process::exit(EXIT_ERROR);
                });
        }
        if let Some(sp) = &cli.sarif_path {
            write_output_file(
                sp,
                render_diff_sarif_with_options(
                    &report,
                    &diff,
                    &eval,
                    Some(&cli.elf_path),
                    cli.demangle,
                ),
            )
            .unwrap_or_else(|e| {
                eprintln!("error writing SARIF {sp}: {e}");
                process::exit(EXIT_ERROR);
            });
        }

        if cli.as_json {
            print!(
                "{}",
                render_diff_json_with_options(
                    &report,
                    &diff,
                    &eval,
                    Some(baseline_path),
                    Some(&cli.elf_path),
                    cli.demangle,
                )
            );
        } else {
            print!(
                "{}",
                render_diff_human_with_options(
                    &diff,
                    &eval,
                    Some(baseline_path),
                    Some(&cli.elf_path),
                    cli.demangle,
                )
            );
        }

        if !eval.passed {
            for v in &eval.violations {
                eprintln!("delta gate failed: {}", v.message);
            }
            delta_failed = true;
        }
    } else {
        if let Some(jp) = &cli.json_out_path {
            // Always emit raw symbol keys for reusable baseline JSON snapshots.
            write_output_file(jp, render_json_with_options(&report, false)).unwrap_or_else(|e| {
                eprintln!("error writing JSON {jp}: {e}");
                process::exit(EXIT_ERROR);
            });
        }
        if let Some(cp) = &cli.csv_path {
            write_output_file(cp, render_csv_with_options(&report, cli.demangle)).unwrap_or_else(
                |e| {
                    eprintln!("error writing CSV {cp}: {e}");
                    process::exit(EXIT_ERROR);
                },
            );
        }
        if let Some(sp) = &cli.sarif_path {
            write_output_file(
                sp,
                render_sarif_with_options(&report, Some(&cli.elf_path), cli.demangle),
            )
            .unwrap_or_else(|e| {
                eprintln!("error writing SARIF {sp}: {e}");
                process::exit(EXIT_ERROR);
            });
        }

        if cli.as_json {
            print!("{}", render_json_with_options(&report, cli.demangle));
        } else {
            print!("{}", format_human_report(&report, cli.demangle));
        }
    }

    let mut failed = delta_failed;
    if cfg.strict {
        if !report.recursive_sccs.is_empty() || !report.unresolved_indirect_callers.is_empty() {
            eprintln!("strict check failed: recursion or unresolved indirect calls detected");
            if !report.recursive_sccs.is_empty() {
                let chains: Vec<String> = report
                    .recursive_sccs
                    .iter()
                    .map(|scc| format_scc_chain(scc, cli.demangle))
                    .collect();
                eprintln!(
                    "  recursive call cycles ({}): {}",
                    chains.len(),
                    chains.join("; ")
                );
            }
            if !report.unresolved_indirect_callers.is_empty() {
                eprintln!(
                    "  unresolved indirect callers ({}): {}",
                    report.unresolved_indirect_callers.len(),
                    report.unresolved_indirect_callers.join(", ")
                );
                let example_caller = escape_json_string(&report.unresolved_indirect_callers[0]);
                eprintln!(
                    "  hint: bound indirect targets in --config JSON, e.g.:\n    {{\"indirect_calls\": {{{example_caller}: [\"<callee>\"]}}}}"
                );
            }
            failed = true;
        }
        if !report.unknown_frame_functions.is_empty() {
            eprintln!(
                "strict check failed: unknown stack frame size in reachable functions (add stack_overrides): {}",
                report.unknown_frame_functions.join(", ")
            );
            let example_sym = escape_json_string(&report.unknown_frame_functions[0]);
            eprintln!(
                "  hint: add manual frame sizes in --config JSON, e.g.:\n    {{\"stack_overrides\": {{{example_sym}: 64}}}}"
            );
            failed = true;
        }
        if !report.dynamic_stack_functions.is_empty() {
            eprintln!(
                "strict check failed: dynamic stack allocation in reachable functions (add stack_overrides): {}",
                report.dynamic_stack_functions.join(", ")
            );
            let example_sym = escape_json_string(&report.dynamic_stack_functions[0]);
            eprintln!(
                "  hint: add manual frame sizes in --config JSON, e.g.:\n    {{\"stack_overrides\": {{{example_sym}: 64}}}}"
            );
            failed = true;
        }
    }
    if !report.cores.is_empty() {
        for c in &report.cores {
            if c.unified_stack {
                if let Some(limit) = c.effective_ustack_budget_bytes
                    && c.worst_total_stack_bytes() > limit
                {
                    eprintln!(
                        "stack budget exceeded for {}: {} B > {} B (user={} B, isr={} B, trap={} B)",
                        c.name,
                        c.worst_total_stack_bytes(),
                        limit,
                        c.worst_ustack_bytes,
                        c.worst_isr_stack_bytes,
                        c.worst_trap_stack_bytes
                    );
                    failed = true;
                }
            } else if let Some(limit) = c.effective_ustack_budget_bytes
                && c.worst_ustack_bytes > limit
            {
                eprintln!(
                    "USTACK budget exceeded for {}: {} B > {} B",
                    c.name, c.worst_ustack_bytes, limit
                );
                failed = true;
            }
            if let Some(limit) = c.effective_istack_budget_bytes
                && c.worst_istack_bytes > limit
            {
                eprintln!(
                    "ISTACK budget exceeded for {}: {} B > {} B (isr={} B, trap={} B)",
                    c.name,
                    c.worst_istack_bytes,
                    limit,
                    c.worst_isr_stack_bytes,
                    c.worst_trap_stack_bytes
                );
                failed = true;
            }
            if let Some(limit) = c.effective_csa_budget_frames
                && c.worst_csa_frames > limit
            {
                eprintln!(
                    "CSA budget exceeded for {}: {} > {} (user={}, isr={}, trap={})",
                    c.name,
                    c.worst_csa_frames,
                    limit,
                    c.worst_user_csa_frames,
                    c.worst_isr_csa_frames,
                    c.worst_trap_csa_frames
                );
                failed = true;
            }
        }
    } else {
        let has_isrs = !report.isrs.is_empty();
        let has_traps = !report.traps.is_empty();
        let system_scope = match (has_isrs, has_traps) {
            (true, true) => Some("entries + ISR preemption + trap handlers"),
            (true, false) => Some("entries + ISR preemption"),
            (false, true) => Some("entries + trap handlers"),
            (false, false) => None,
        };
        if let Some(limit) = report.effective_max_stack_bytes {
            for e in &report.entries {
                if e.worst_stack_bytes > limit {
                    eprintln!(
                        "stack budget exceeded for {}: {} B > {} B",
                        e.entry, e.worst_stack_bytes, limit
                    );
                    failed = true;
                }
            }
            if let Some(scope) = system_scope
                && report.system_worst_stack_bytes > limit
            {
                eprintln!(
                    "system stack budget exceeded ({scope}): {} B > {} B",
                    report.system_worst_stack_bytes, limit
                );
                failed = true;
            }
        }
        if let Some(limit) = report.effective_max_csa_frames {
            for e in &report.entries {
                if e.worst_csa_frames > limit {
                    eprintln!(
                        "CSA budget exceeded for {}: {} > {}",
                        e.entry, e.worst_csa_frames, limit
                    );
                    failed = true;
                }
            }
            if let Some(scope) = system_scope
                && report.system_worst_csa_frames > limit
            {
                eprintln!(
                    "system CSA budget exceeded ({scope}): {} > {}",
                    report.system_worst_csa_frames, limit
                );
                failed = true;
            }
        }
    }
    if failed {
        process::exit(EXIT_ERROR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn test_parse_cli_help_flags() {
        assert_eq!(parse_cli_args(&s(&["--help"])), Ok(CliOutcome::Help));
        assert_eq!(parse_cli_args(&s(&["-h"])), Ok(CliOutcome::Help));
        assert_eq!(
            parse_cli_args(&s(&["app.elf", "--help"])),
            Ok(CliOutcome::Help)
        );
        assert_eq!(parse_cli_args(&s(&["--version"])), Ok(CliOutcome::Version));
        assert_eq!(parse_cli_args(&s(&["-V"])), Ok(CliOutcome::Version));
        assert!(help_text().contains("--max-stack"));
        assert!(help_text().contains("--strict"));
        assert!(help_text().contains("--no-strict"));
        assert!(help_text().contains("--version"));
        assert!(help_text().contains("Config schema"));
        for key in [
            "entries",
            "isrs",
            "indirect_calls",
            "stack_overrides",
            "recursion_bounds",
            "isr_cores",
            "cores",
            "max_stack",
            "max_csa",
            "strict",
        ] {
            assert!(
                help_text().contains(key),
                "expected config key '{key}' in help_text"
            );
        }
    }

    #[test]
    fn test_parse_cli_valid_args() {
        let out = parse_cli_args(&s(&[
            "fw.elf",
            "--config",
            "cfg.json",
            "--entry",
            "rust_main",
            "--isr",
            "isr_fast:8",
            "--max-stack",
            "2048",
            "--max-csa",
            "12",
            "--indirect-calls",
            "ind.txt",
            "--dot",
            "out.dot",
            "--csv",
            "out.csv",
            "--sarif",
            "out.sarif",
            "--strict",
            "--json",
        ]))
        .unwrap();

        assert_eq!(
            out,
            CliOutcome::Run(Box::new(CliArgs {
                elf_path: "fw.elf".to_string(),
                baseline_path: None,
                diff_subcommand: false,
                config_path: Some("cfg.json".to_string()),
                entries: vec!["rust_main".to_string()],
                isrs: vec![IsrSpec {
                    symbol: "isr_fast".to_string(),
                    priority: 8,
                }],
                max_stack: Some(2048),
                max_csa: Some(12),
                max_delta_stack: None,
                max_delta_csa: None,
                indirect_path: Some("ind.txt".to_string()),
                dot_path: Some("out.dot".to_string()),
                csv_path: Some("out.csv".to_string()),
                sarif_path: Some("out.sarif".to_string()),
                json_out_path: None,
                strict: Some(true),
                as_json: true,
                demangle: false,
            }))
        );
    }

    #[test]
    fn test_parse_cli_equals_flags_no_strict_and_double_dash() {
        let out = parse_cli_args(&s(&[
            "--config=cfg.json",
            "--entry=rust_main",
            "--isr=isr_fast:8",
            "--max-stack=1024",
            "--max-csa=6",
            "--indirect-calls=ind.txt",
            "--dot=out.dot",
            "--csv=out.csv",
            "--sarif=out.sarif",
            "--strict",
            "--no-strict",
            "--",
            "-weird.elf",
        ]))
        .unwrap();

        assert_eq!(
            out,
            CliOutcome::Run(Box::new(CliArgs {
                elf_path: "-weird.elf".to_string(),
                baseline_path: None,
                diff_subcommand: false,
                config_path: Some("cfg.json".to_string()),
                entries: vec!["rust_main".to_string()],
                isrs: vec![IsrSpec {
                    symbol: "isr_fast".to_string(),
                    priority: 8,
                }],
                max_stack: Some(1024),
                max_csa: Some(6),
                max_delta_stack: None,
                max_delta_csa: None,
                indirect_path: Some("ind.txt".to_string()),
                dot_path: Some("out.dot".to_string()),
                csv_path: Some("out.csv".to_string()),
                sarif_path: Some("out.sarif".to_string()),
                json_out_path: None,
                strict: Some(false),
                as_json: false,
                demangle: false,
            }))
        );
    }

    #[test]
    fn test_parse_cli_diff_baseline_and_delta_flags() {
        let out = parse_cli_args(&s(&[
            "diff",
            "old.elf",
            "new.elf",
            "--max-delta-stack",
            "64",
            "--max-delta-csa=2",
            "--json-out",
            "diff.json",
        ]))
        .unwrap();
        let CliOutcome::Run(cli) = out else {
            panic!("expected Run");
        };
        assert!(cli.diff_subcommand);
        assert_eq!(cli.baseline_path.as_deref(), Some("old.elf"));
        assert_eq!(cli.elf_path, "new.elf");
        assert_eq!(cli.max_delta_stack, Some(64));
        assert_eq!(cli.max_delta_csa, Some(2));
        assert_eq!(cli.json_out_path.as_deref(), Some("diff.json"));

        // `--` before `diff` treats `diff` as an ELF filename, not a subcommand.
        let out = parse_cli_args(&s(&["--", "diff"])).unwrap();
        let CliOutcome::Run(cli) = out else {
            panic!("expected Run");
        };
        assert!(!cli.diff_subcommand);
        assert_eq!(cli.elf_path, "diff");

        // Reject combining `diff` with `--baseline`.
        let err = parse_cli_args(&s(&["diff", "old.elf", "new.elf", "--baseline", "b.json"]))
            .unwrap_err();
        assert!(
            err.contains("cannot combine 'diff <old> <new>' with --baseline"),
            "{err}"
        );

        // Reject missing diff operands.
        let err = parse_cli_args(&s(&["diff"])).unwrap_err();
        assert!(err.contains("diff requires <old> and <new>"), "{err}");
        let err = parse_cli_args(&s(&["diff", "old.elf"])).unwrap_err();
        assert!(err.contains("diff requires a second <new>"), "{err}");
    }

    #[test]
    fn test_parse_cli_errors() {
        let err = parse_cli_args(&s(&[])).unwrap_err();
        assert!(err.contains("missing required <elf32>"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--bogus"])).unwrap_err();
        assert!(err.contains("unknown flag '--bogus'"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--entry"])).unwrap_err();
        assert!(err.contains("missing value for --entry"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--isr", "foo"])).unwrap_err();
        assert!(err.contains("invalid --isr value 'foo'"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--isr", ":4"])).unwrap_err();
        assert!(err.contains("cannot be empty"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--isr", "isr_a:notnum"])).unwrap_err();
        assert!(err.contains("invalid --isr priority 'notnum'"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--max-stack", "abc"])).unwrap_err();
        assert!(err.contains("invalid --max-stack value 'abc'"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "--max-csa", "-1"])).unwrap_err();
        assert!(err.contains("invalid --max-csa value '-1'"), "err={err}");

        let err = parse_cli_args(&s(&["fw.elf", "extra.elf"])).unwrap_err();
        assert!(
            err.contains("unexpected positional argument 'extra.elf'"),
            "err={err}"
        );
    }

    #[test]
    fn test_format_scc_chain() {
        assert_eq!(format_scc_chain(&[], false), "");
        assert_eq!(
            format_scc_chain(&s(&["self_rec"]), false),
            "self_rec -> self_rec"
        );
        assert_eq!(
            format_scc_chain(&s(&["alpha", "beta"]), false),
            "alpha -> beta -> alpha"
        );
        assert_eq!(
            format_scc_chain(&s(&["_RNvCs1234_7ecu_app4step", "_ZN3can4sendEj"]), true),
            "ecu_app::step -> can::send(unsigned int) -> ecu_app::step"
        );
    }

    #[test]
    fn test_format_human_report_budgets_and_no_budgets() {
        use rustauto_stack_analyzer::{EntryReport, IsrReport};
        use std::collections::BTreeMap;

        let mut report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: 44,
            functions: BTreeMap::new(),
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            traps: Vec::new(),
            cores: Vec::new(),
            diagnostics: Vec::new(),
            entries: vec![EntryReport {
                entry: "rust_main".to_string(),
                worst_stack_bytes: 128,
                worst_csa_frames: 2,
                worst_upper_csa_frames: 2,
                worst_lower_csa_frames: 0,
                critical_chain: vec!["rust_main".to_string(), "helper".to_string()],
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
            system_worst_stack_bytes: 160,
            system_worst_csa_frames: 3,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: None,
            effective_max_csa_frames: None,
        };

        // No budgets configured: prints (budget: none) and omits PASS/FAIL.
        let no_budget_out = format_human_report(&report, false);
        assert!(no_budget_out.contains("rustauto-stack-analyzer: tricore"));
        assert!(no_budget_out.contains("Summary:"));
        assert!(no_budget_out.contains("System worst stack: 160 B (budget: none)"));
        assert!(no_budget_out.contains("System worst CSA:   3 frames (budget: none)"));
        assert!(no_budget_out.contains("Entries:"));
        assert!(no_budget_out.contains("ISRs:"));
        assert!(no_budget_out.contains("Issues:\n  none"));
        assert!(!no_budget_out.contains("[PASS]"));
        assert!(!no_budget_out.contains("[FAIL]"));

        // Passing budgets: prints [PASS].
        report.effective_max_stack_bytes = Some(256);
        report.effective_max_csa_frames = Some(8);
        let pass_out = format_human_report(&report, false);
        assert!(pass_out.contains("System worst stack: 160 B / 256 B [PASS]"));
        assert!(pass_out.contains("System worst CSA:   3 frames / 8 frames [PASS]"));
        assert!(pass_out.contains("rust_main: 128 B, 2 CSA (upper 2, lower 0) [PASS]"));
        assert!(pass_out.contains("isr_fast (prio 10): 32 B, 1 CSA (upper 1, lower 0)"));

        // Failing stack budget + issues: prints [FAIL] and plain-language issues.
        report.effective_max_stack_bytes = Some(64);
        report
            .recursive_sccs
            .push(vec!["a".to_string(), "b".to_string()]);
        report
            .unresolved_indirect_callers
            .push("dispatch".to_string());
        report.unknown_frame_functions.push("ext_asm".to_string());
        report.dynamic_stack_functions.push("dyn_fn".to_string());
        let fail_out = format_human_report(&report, false);
        assert!(fail_out.contains("System worst stack: 160 B / 64 B [FAIL]"));
        assert!(fail_out.contains("rust_main: 128 B, 2 CSA (upper 2, lower 0) [FAIL]"));
        assert!(fail_out.contains("Recursive call cycles (1):"));
        assert!(fail_out.contains("a -> b -> a"));
        assert!(fail_out.contains("Unresolved indirect callers (1): dispatch"));
        assert!(fail_out.contains("Unknown frame functions (1): ext_asm"));
        assert!(fail_out.contains("Dynamic stack functions (1): dyn_fn"));
        assert!(!fail_out.contains("recursive_scc"));
    }

    #[test]
    fn test_demangle_flag_and_renderers() {
        use rustauto_stack_analyzer::{EntryReport, FuncInfo, StackSizeSource};
        use std::collections::{BTreeMap, BTreeSet};

        let parsed = parse_cli_args(&s(&["fw.elf", "--demangle"])).unwrap();
        let CliOutcome::Run(cli) = parsed else {
            panic!("expected Run");
        };
        assert!(cli.demangle);
        assert!(help_text().contains("--demangle"));

        let raw_entry = "_RNvCs1234_7ecu_app4step".to_string();
        let raw_callee = "_ZN3can4sendEj".to_string();
        let mut functions = BTreeMap::new();
        functions.insert(
            raw_entry.clone(),
            FuncInfo {
                name: raw_entry.clone(),
                addr: 0x8000_0000,
                size: 32,
                frame_bytes: 64,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: 44,
            functions,
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            traps: Vec::new(),
            cores: Vec::new(),
            diagnostics: Vec::new(),
            entries: vec![EntryReport {
                entry: raw_entry.clone(),
                worst_stack_bytes: 96,
                worst_csa_frames: 2,
                worst_upper_csa_frames: 2,
                worst_lower_csa_frames: 0,
                critical_chain: vec![raw_entry.clone(), raw_callee.clone()],
                has_cycle: false,
                unresolved_indirect: false,
                has_unknown_frame: false,
                has_dynamic_stack: false,
            }],
            isrs: Vec::new(),
            isr_preemption_levels: Vec::new(),
            system_worst_stack_bytes: 96,
            system_worst_csa_frames: 2,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: Some(128),
            effective_max_csa_frames: None,
        };

        let human = format_human_report(&report, true);
        assert!(human.contains("ecu_app::step: 96 B"), "{human}");
        assert!(
            human.contains("chain: ecu_app::step -> can::send(unsigned int)"),
            "{human}"
        );

        let dot = render_dot_with_options(&report, true);
        assert!(
            dot.contains("\"_RNvCs1234_7ecu_app4step\" [label=\"ecu_app::step\\n64 B\"]"),
            "{dot}"
        );

        let csv = render_csv_with_options(&report, true);
        assert!(csv.contains("ecu_app::step"), "{csv}");
        assert!(csv.contains("can::send(unsigned int)"), "{csv}");

        let json = render_json_with_options(&report, true);
        assert!(json.contains("\"ecu_app::step\""), "{json}");
        assert!(json.contains("\"can::send(unsigned int)\""), "{json}");
        assert!(
            json.contains("\"_RNvCs1234_7ecu_app4step\": {\"demangled_name\": \"ecu_app::step\""),
            "{json}"
        );

        let sarif = render_sarif_with_options(&report, Some("fw.elf"), true);
        assert!(sarif.contains("ecu_app::step"), "{sarif}");
        assert!(sarif.contains("can::send(unsigned int)"), "{sarif}");
    }

    #[test]
    fn json_demangle_avoids_duplicate_function_keys_on_hash_collisions() {
        use rustauto_stack_analyzer::{FuncInfo, StackSizeSource};
        use std::collections::{BTreeMap, BTreeSet};

        let mut functions = BTreeMap::new();
        for (raw, frame_bytes) in [
            ("_ZN8my_crate3foo17h0000000000000001E", 16u64),
            ("_ZN8my_crate3foo17h0000000000000002E", 32u64),
        ] {
            functions.insert(
                raw.to_string(),
                FuncInfo {
                    name: raw.to_string(),
                    addr: 0x8000_0000,
                    size: 16,
                    frame_bytes,
                    has_stack_size: true,
                    stack_size_source: StackSizeSource::Section,
                    has_svlcx: false,
                    direct_calls: BTreeSet::new(),
                    indirect_calls: 0,
                    indirect_call_sites: Vec::new(),
                    bound_indirect_callees: BTreeSet::new(),
                },
            );
        }

        let report = AnalysisReport {
            arch: "tricore".to_string(),
            e_machine: 44,
            functions,
            recursive_sccs: Vec::new(),
            unresolved_indirect_callers: Vec::new(),
            unknown_frame_functions: Vec::new(),
            dynamic_stack_functions: Vec::new(),
            traps: Vec::new(),
            cores: Vec::new(),
            diagnostics: Vec::new(),
            entries: Vec::new(),
            isrs: Vec::new(),
            isr_preemption_levels: Vec::new(),
            system_worst_stack_bytes: 32,
            system_worst_csa_frames: 1,
            elf_stack_budget_bytes: None,
            elf_csa_budget_frames: None,
            effective_max_stack_bytes: None,
            effective_max_csa_frames: None,
        };

        let json = render_json_with_options(&report, true);
        assert!(
            json.contains(
                "\"_ZN8my_crate3foo17h0000000000000001E\": {\"demangled_name\": \"my_crate::foo\""
            ),
            "{json}"
        );
        assert!(
            json.contains(
                "\"_ZN8my_crate3foo17h0000000000000002E\": {\"demangled_name\": \"my_crate::foo\""
            ),
            "{json}"
        );
        assert_eq!(json.matches("\"my_crate::foo\":").count(), 0, "{json}");
    }
}
