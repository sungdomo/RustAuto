use rustauto_elf::{
    Architecture, EM_TRICORE, EM_V800, MemoryAnalysisOptions, analyze_elf32_memory_with_options,
    parse_elf32_header, parse_linker_script_memory,
};
use rustauto_size::{
    BudgetConfig, GroupBy, RegionBudget, RenderOptions, compute_diff_with_options,
    evaluate_budgets, evaluate_diff_budgets, load_profile_regions, merge_region_budget,
    parse_budget_json, parse_max_delta_spec, parse_max_usage_spec, parse_size_report_json,
    render_csv_with_options, render_diff_csv, render_diff_json, render_diff_table,
    render_json_with_options, render_table_with_options, validate_region_filters,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, discover_repo_root, print_arg_error,
    print_help, print_version,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-size";
const USAGE_LINE: &str =
    "rustauto-size <elf32> [OPTIONS] | rustauto-size diff <old> <new> [OPTIONS]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Table,
    Json,
    Csv,
}

#[derive(Debug, Clone, PartialEq)]
struct CliArgs {
    elf_path: String,
    baseline_path: Option<String>,
    diff_subcommand: bool,
    script_path: Option<String>,
    profile: Option<String>,
    targets_json_path: Option<String>,
    budget_path: Option<String>,
    max_usages: Vec<(String, RegionBudget)>,
    max_deltas: Vec<(String, RegionBudget)>,
    sections: bool,
    symbols: bool,
    demangle: bool,
    group_by: GroupBy,
    top: Option<usize>,
    regions: Vec<String>,
    format: OutputFormat,
    json_out: Option<String>,
    csv_out: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum CliOutcome {
    Help,
    Version,
    Run(Box<CliArgs>),
}

fn help_text() -> &'static str {
    "\
Usage: rustauto-size <elf32> [OPTIONS]
       rustauto-size diff <old> <new> [OPTIONS]

Per-region Flash and RAM utilization reporter, ELF32 symbol attribution/diffing
tool, and CI budget gate for TriCore (EM_TRICORE) and RH850 (EM_V800) binaries.

Arguments:
  <elf32>                       Path to ELF32 executable or object (use '--' before paths starting with '-')
  diff <old> <new>              Compare baseline <old> (ELF32 or unfiltered JSON snapshot) against <new> ELF32;
                                diff tables show both Cap % (capacity change) and Growth % (relative growth)

Options:
  --script <path>               GNU linker script (.x / .ld) defining MEMORY regions
  --profile <name>              Board profile fallback from bsp/common/ld/targets.json
                                (tricore-tc3xx, tricore-tc4xx, tricore-tc3xx-illd,
                                 tricore-tc4xx-illd, tricore-tc4xx-ram-hil,
                                 tricore-tc4xx-ram-hil-std, rh850-u2x)
  --targets-json <path>         Override path to bsp/common/ld/targets.json for profile fallback
  --baseline <path>             Compare against baseline ELF32 binary or unfiltered JSON snapshot
                                (partial JSON snapshots with snapshot_filters.is_partial=true are rejected)
  --sections                    Include per-section VMA and LMA breakdown under each region
  --symbols                     Include per-symbol (.symtab) attribution or symbol deltas
  --demangle                    Demangle Rust (v0/legacy) and common C++ Itanium symbols in output
  --group-by <region|crate|file>
                                Group size usage/deltas by memory region (default), Rust crate, or
                                DWARF/STT_FILE source file (grouped byte sums match region totals)
  --top <N>                     Limit displayed symbols to the top <N> entries (1..=i64::MAX)
  --region <NAME>               Filter output to a specific memory region (repeatable; exits 1 on
                                unknown region and prints both filtered and overall totals in tables)
  --max-usage <REGION>:<LIMIT>  Fail if region exceeds <BYTES> (e.g. 64K, 2M) or <PCT>% (repeatable)
  --max-delta <REGION>:<LIMIT>  Fail if region grows more than <BYTES> or <PCT>% relative growth vs baseline (repeatable)
  --budget <file.json>          Load JSON region budget manifest (fails closed with exit 1 if
                                max_delta_bytes or max_delta_percent is set without --baseline or diff)
  --json                        Emit deterministic JSON report to stdout (single-ELF JSON includes
                                snapshot_filters; partial snapshots with is_partial=true are rejected as baselines)
  --csv                         Emit deterministic CSV report to stdout (region diff CSV includes
                                both delta_percent capacity change and growth_percent relative growth)
  --json-out <path>             Write deterministic JSON report to <path>
  --csv-out <path>              Write deterministic CSV report to <path>
  -h, --help                    Print this help message and exit 0
  -V, --version                 Print version information and exit 0

Exit codes:
  0  Report succeeded and all configured region budgets passed (or --help / --version)
  1  Budget/delta breach, unenforced delta budget without baseline, unknown --region filter,
     partial baseline snapshot, I/O error, ELF validation error, linker-script or JSON parse error
  2  Invalid command-line arguments

Budget schema (--budget <file.json>):
  regions          {\"<REGION>\": u64 | \"<BYTES|PCT>\" | {\"max_bytes\"?: u64, \"max_percent\"?: f64, \"max_delta_bytes\"?: u64, \"max_delta_percent\"?: f64}}
  fail_on_unmapped bool         Fail if any SHF_ALLOC section does not map to a declared region
  Note: max_delta_* rules require --baseline <path> or diff <old> <new> (single-ELF mode exits 1);
        max_delta_percent evaluates relative growth (Growth % / growth_percent).
"
}

fn parse_cli_args(args: &[String]) -> Result<CliOutcome, String> {
    if args.is_empty() {
        return Err("missing required <elf32> input file".to_string());
    }

    let mut diff_subcommand = false;
    let mut positionals: Vec<String> = Vec::new();
    let mut baseline_flag: Option<String> = None;
    let mut script_path: Option<String> = None;
    let mut profile: Option<String> = None;
    let mut targets_json_path: Option<String> = None;
    let mut budget_path: Option<String> = None;
    let mut max_usages: Vec<(String, RegionBudget)> = Vec::new();
    let mut max_deltas: Vec<(String, RegionBudget)> = Vec::new();
    let mut sections = false;
    let mut symbols = false;
    let mut demangle = false;
    let mut group_by = GroupBy::Region;
    let mut top: Option<usize> = None;
    let mut regions: Vec<String> = Vec::new();
    let mut as_json = false;
    let mut as_csv = false;
    let mut json_out: Option<String> = None;
    let mut csv_out: Option<String> = None;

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
                name: "--script",
                inline_value,
            } => {
                script_path = Some(
                    parser
                        .take_value("--script", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--profile",
                inline_value,
            } => {
                profile = Some(
                    parser
                        .take_value("--profile", inline_value, Some("<name>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--targets-json",
                inline_value,
            } => {
                targets_json_path = Some(
                    parser
                        .take_value("--targets-json", inline_value, Some("<path>"))?
                        .to_string(),
                );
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
                name: "--budget",
                inline_value,
            } => {
                budget_path = Some(
                    parser
                        .take_value("--budget", inline_value, Some("<file.json>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--max-usage",
                inline_value,
            } => {
                let spec =
                    parser.take_value("--max-usage", inline_value, Some("<REGION>:<LIMIT>"))?;
                let parsed = parse_max_usage_spec(spec)?;
                max_usages.push(parsed);
            }
            ArgToken::Flag {
                name: "--max-delta",
                inline_value,
            } => {
                let spec =
                    parser.take_value("--max-delta", inline_value, Some("<REGION>:<LIMIT>"))?;
                let parsed = parse_max_delta_spec(spec)?;
                max_deltas.push(parsed);
            }
            ArgToken::Flag {
                name: "--sections",
                inline_value,
            } => {
                ArgParser::reject_value("--sections", inline_value)?;
                sections = true;
            }
            ArgToken::Flag {
                name: "--symbols",
                inline_value,
            } => {
                ArgParser::reject_value("--symbols", inline_value)?;
                symbols = true;
            }
            ArgToken::Flag {
                name: "--demangle",
                inline_value,
            } => {
                ArgParser::reject_value("--demangle", inline_value)?;
                demangle = true;
            }
            ArgToken::Flag {
                name: "--group-by",
                inline_value,
            } => {
                let raw =
                    parser.take_value("--group-by", inline_value, Some("<region|crate|file>"))?;
                group_by = GroupBy::parse(raw)?;
            }
            ArgToken::Flag {
                name: "--top",
                inline_value,
            } => {
                let raw = parser.take_value("--top", inline_value, Some("<N>"))?;
                let n: usize = raw.parse().map_err(|_| {
                    format!("invalid --top value '{raw}': expected positive integer")
                })?;
                if n == 0 {
                    return Err("invalid --top value '0': must be >= 1".to_string());
                }
                if i64::try_from(n).is_err() {
                    return Err(format!(
                        "invalid --top value '{raw}': must be <= {}",
                        i64::MAX
                    ));
                }
                top = Some(n);
            }
            ArgToken::Flag {
                name: "--region",
                inline_value,
            } => {
                let r = parser.take_value("--region", inline_value, Some("<NAME>"))?;
                if r.trim().is_empty() {
                    return Err("invalid --region value: region name cannot be empty".to_string());
                }
                regions.push(r.trim().to_string());
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                as_json = true;
            }
            ArgToken::Flag {
                name: "--csv",
                inline_value,
            } => {
                ArgParser::reject_value("--csv", inline_value)?;
                as_csv = true;
            }
            ArgToken::Flag {
                name: "--json-out",
                inline_value,
            } => {
                json_out = Some(
                    parser
                        .take_value("--json-out", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--csv-out",
                inline_value,
            } => {
                csv_out = Some(
                    parser
                        .take_value("--csv-out", inline_value, Some("<path>"))?
                        .to_string(),
                );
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

    if as_json && as_csv {
        return Err("cannot combine --json and --csv on stdout (use --json-out / --csv-out for file exports)".to_string());
    }
    if script_path.is_some() && profile.is_some() {
        return Err("cannot combine --script and --profile".to_string());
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

    if !max_deltas.is_empty() && baseline_path.is_none() {
        return Err("--max-delta requires --baseline or 'diff <old> <new>' mode".to_string());
    }

    // In explicit `diff <old> <new>` mode, default to showing section and symbol deltas.
    if diff_subcommand {
        sections = true;
        symbols = true;
    }

    let format = if as_json {
        OutputFormat::Json
    } else if as_csv {
        OutputFormat::Csv
    } else {
        OutputFormat::Table
    };

    Ok(CliOutcome::Run(Box::new(CliArgs {
        elf_path,
        baseline_path,
        diff_subcommand,
        script_path,
        profile,
        targets_json_path,
        budget_path,
        max_usages,
        max_deltas,
        sections,
        symbols,
        demangle,
        group_by,
        top,
        regions,
        format,
        json_out,
        csv_out,
    })))
}

fn discover_targets_json_on_disk() -> Option<PathBuf> {
    if let Ok(tc) = env::var("RUSTAUTO_TOOLCHAIN_DIR") {
        let p = PathBuf::from(tc).join("share/rustauto/bsp/common/ld/targets.json");
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(cwd) = env::current_dir()
        && let Ok(root) = discover_repo_root(&cwd)
    {
        let p = root.join("bsp/common/ld/targets.json");
        if p.is_file() {
            return Some(p);
        }
    }
    None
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

    let bytes = fs::read(&cli.elf_path).unwrap_or_else(|e| {
        eprintln!("{TOOL_NAME}: error reading '{}': {e}", cli.elf_path);
        process::exit(EXIT_ERROR);
    });

    let (source_label, regions) = if let Some(script_path) = &cli.script_path {
        let raw_script = fs::read_to_string(script_path).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: error reading linker script '{script_path}': {e}");
            process::exit(EXIT_ERROR);
        });
        let parsed = parse_linker_script_memory(&raw_script).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: linker script parse error in '{script_path}': {e}");
            process::exit(EXIT_ERROR);
        });
        (script_path.clone(), parsed)
    } else {
        let hdr = parse_elf32_header(&bytes).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: ELF32 error in '{}': {e}", cli.elf_path);
            process::exit(EXIT_ERROR);
        });
        let arch = match hdr.e_machine {
            EM_TRICORE => Architecture::TriCore,
            EM_V800 => Architecture::Rh850,
            other => {
                eprintln!(
                    "{TOOL_NAME}: unsupported ELF32 e_machine {other} in '{}' (expected EM_TRICORE={EM_TRICORE} or EM_V800={EM_V800})",
                    cli.elf_path
                );
                process::exit(EXIT_ERROR);
            }
        };
        let targets_json_raw = if let Some(p) = &cli.targets_json_path {
            Some(fs::read_to_string(p).unwrap_or_else(|e| {
                eprintln!("{TOOL_NAME}: error reading targets.json '{p}': {e}");
                process::exit(EXIT_ERROR);
            }))
        } else {
            discover_targets_json_on_disk().and_then(|p| fs::read_to_string(p).ok())
        };
        let (prof_name, parsed) =
            load_profile_regions(cli.profile.as_deref(), arch, targets_json_raw.as_deref())
                .unwrap_or_else(|e| {
                    eprintln!("{TOOL_NAME}: profile error: {e}");
                    process::exit(EXIT_ERROR);
                });
        (format!("profile:{prof_name}"), parsed)
    };

    let mut budget_cfg = if let Some(bp) = &cli.budget_path {
        let raw = fs::read_to_string(bp).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: error reading budget file '{bp}': {e}");
            process::exit(EXIT_ERROR);
        });
        parse_budget_json(&raw).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: budget JSON error in '{bp}': {e}");
            process::exit(EXIT_ERROR);
        })
    } else {
        BudgetConfig::default()
    };

    for (region, limit) in cli.max_usages {
        merge_region_budget(&mut budget_cfg, region, limit);
    }
    for (region, limit) in cli.max_deltas {
        merge_region_budget(&mut budget_cfg, region, limit);
    }

    let analysis_opts = MemoryAnalysisOptions {
        include_symbols: cli.symbols || cli.group_by != GroupBy::Region,
    };

    let report =
        analyze_elf32_memory_with_options(&bytes, &regions, analysis_opts).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: analysis error: {e}");
            process::exit(EXIT_ERROR);
        });

    let has_budgets = !budget_cfg.regions.is_empty() || budget_cfg.fail_on_unmapped;

    if let Some(baseline_path) = &cli.baseline_path {
        let baseline_bytes = fs::read(baseline_path).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: error reading baseline '{baseline_path}': {e}");
            process::exit(EXIT_ERROR);
        });
        let baseline_report = if baseline_bytes.starts_with(&[0x7F, b'E', b'L', b'F']) {
            analyze_elf32_memory_with_options(&baseline_bytes, &regions, analysis_opts)
                .unwrap_or_else(|e| {
                    eprintln!("{TOOL_NAME}: baseline ELF32 error in '{baseline_path}': {e}");
                    process::exit(EXIT_ERROR);
                })
        } else {
            let raw_json = std::str::from_utf8(&baseline_bytes).unwrap_or_else(|e| {
                eprintln!("{TOOL_NAME}: baseline '{baseline_path}' is neither ELF32 nor valid UTF-8 JSON: {e}");
                process::exit(EXIT_ERROR);
            });
            parse_size_report_json(raw_json).unwrap_or_else(|e| {
                eprintln!("{TOOL_NAME}: baseline JSON error in '{baseline_path}': {e}");
                process::exit(EXIT_ERROR);
            })
        };

        if baseline_report.arch != report.arch {
            eprintln!(
                "{TOOL_NAME}: architecture mismatch between baseline '{}' ({:?}) and current '{}' ({:?})",
                baseline_path, baseline_report.arch, cli.elf_path, report.arch
            );
            process::exit(EXIT_ERROR);
        }

        let mut warnings = Vec::new();
        if cli.symbols || cli.group_by != GroupBy::Region {
            if !report.has_symtab {
                let msg = format!(
                    "'{}' has no .symtab (stripped binary); falling back to section-level diffing",
                    cli.elf_path
                );
                eprintln!("{TOOL_NAME}: warning: {msg}");
                warnings.push(msg);
            }
            if !baseline_report.has_symtab {
                let msg = format!(
                    "baseline '{}' has no .symtab or symbol data; falling back to section-level diffing",
                    baseline_path
                );
                eprintln!("{TOOL_NAME}: warning: {msg}");
                warnings.push(msg);
            }
        }
        if cli.group_by == GroupBy::File {
            if report.has_symtab && !report.has_debug_info {
                let msg = format!(
                    "'{}' has no DWARF .debug_info; global/weak symbols without STT_FILE will be grouped under <unknown>",
                    cli.elf_path
                );
                eprintln!("{TOOL_NAME}: warning: {msg}");
                warnings.push(msg);
            }
            if baseline_report.has_symtab && !baseline_report.has_debug_info {
                let msg = format!(
                    "baseline '{}' has no DWARF .debug_info; global/weak symbols without file attribution will be grouped under <unknown>",
                    baseline_path
                );
                eprintln!("{TOOL_NAME}: warning: {msg}");
                warnings.push(msg);
            }
        }

        let diff = compute_diff_with_options(&baseline_report, &report, cli.symbols);
        let available_regions: Vec<&str> = diff.regions.iter().map(|r| r.name.as_str()).collect();
        if let Err(e) = validate_region_filters(&cli.regions, &available_regions) {
            eprintln!("{TOOL_NAME}: {e}");
            process::exit(EXIT_ERROR);
        }
        let eval = evaluate_diff_budgets(&report, &diff, &budget_cfg);
        let opts = RenderOptions {
            show_sections: cli.sections,
            show_symbols: cli.symbols,
            demangle: cli.demangle,
            group_by: cli.group_by,
            top: cli.top,
            regions: cli.regions,
            warnings,
        };

        if let Some(jp) = &cli.json_out {
            write_output_file(
                jp,
                render_diff_json(
                    &diff,
                    baseline_path,
                    &cli.elf_path,
                    &source_label,
                    &opts,
                    &eval,
                ),
            )
            .unwrap_or_else(|e| {
                eprintln!("{TOOL_NAME}: error writing JSON '{jp}': {e}");
                process::exit(EXIT_ERROR);
            });
        }
        if let Some(cp) = &cli.csv_out {
            write_output_file(cp, render_diff_csv(&diff, &opts)).unwrap_or_else(|e| {
                eprintln!("{TOOL_NAME}: error writing CSV '{cp}': {e}");
                process::exit(EXIT_ERROR);
            });
        }

        match cli.format {
            OutputFormat::Table => {
                print!(
                    "{}",
                    render_diff_table(
                        &diff,
                        baseline_path,
                        &cli.elf_path,
                        &source_label,
                        &opts,
                        has_budgets.then_some(&eval),
                    )
                );
            }
            OutputFormat::Json => {
                print!(
                    "{}",
                    render_diff_json(
                        &diff,
                        baseline_path,
                        &cli.elf_path,
                        &source_label,
                        &opts,
                        &eval
                    )
                );
            }
            OutputFormat::Csv => {
                print!("{}", render_diff_csv(&diff, &opts));
            }
        }

        if !eval.passed {
            for v in &eval.violations {
                eprintln!(
                    "{TOOL_NAME}: budget violation [{}]: {}",
                    v.region, v.message
                );
            }
            process::exit(EXIT_ERROR);
        }
        return;
    }

    let mut warnings = Vec::new();
    if (cli.symbols || cli.group_by != GroupBy::Region) && !report.has_symtab {
        let msg = format!(
            "'{}' has no .symtab (stripped binary); falling back to section-level reporting",
            cli.elf_path
        );
        eprintln!("{TOOL_NAME}: warning: {msg}");
        warnings.push(msg);
    }
    if cli.group_by == GroupBy::File && report.has_symtab && !report.has_debug_info {
        let msg = format!(
            "'{}' has no DWARF .debug_info; global/weak symbols without STT_FILE will be grouped under <unknown>",
            cli.elf_path
        );
        eprintln!("{TOOL_NAME}: warning: {msg}");
        warnings.push(msg);
    }

    let available_regions: Vec<&str> = report
        .regions
        .iter()
        .map(|r| r.region.name.as_str())
        .collect();
    if let Err(e) = validate_region_filters(&cli.regions, &available_regions) {
        eprintln!("{TOOL_NAME}: {e}");
        process::exit(EXIT_ERROR);
    }

    let eval = evaluate_budgets(&report, &budget_cfg);
    let opts = RenderOptions {
        show_sections: cli.sections,
        show_symbols: cli.symbols,
        demangle: cli.demangle,
        group_by: cli.group_by,
        top: cli.top,
        regions: cli.regions,
        warnings,
    };

    if let Some(jp) = &cli.json_out {
        write_output_file(
            jp,
            render_json_with_options(&report, &source_label, &opts, &eval),
        )
        .unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: error writing JSON '{jp}': {e}");
            process::exit(EXIT_ERROR);
        });
    }
    if let Some(cp) = &cli.csv_out {
        write_output_file(cp, render_csv_with_options(&report, &opts)).unwrap_or_else(|e| {
            eprintln!("{TOOL_NAME}: error writing CSV '{cp}': {e}");
            process::exit(EXIT_ERROR);
        });
    }

    match cli.format {
        OutputFormat::Table => {
            print!(
                "{}",
                render_table_with_options(
                    &report,
                    &source_label,
                    &opts,
                    has_budgets.then_some(&eval),
                )
            );
        }
        OutputFormat::Json => {
            print!(
                "{}",
                render_json_with_options(&report, &source_label, &opts, &eval)
            );
        }
        OutputFormat::Csv => {
            print!("{}", render_csv_with_options(&report, &opts));
        }
    }

    if !eval.passed {
        for v in &eval.violations {
            eprintln!(
                "{TOOL_NAME}: budget violation [{}]: {}",
                v.region, v.message
            );
        }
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
    fn parses_help_and_version_flags() {
        assert_eq!(parse_cli_args(&s(&["--help"])), Ok(CliOutcome::Help));
        assert_eq!(parse_cli_args(&s(&["-h"])), Ok(CliOutcome::Help));
        assert_eq!(parse_cli_args(&s(&["--version"])), Ok(CliOutcome::Version));
        assert_eq!(parse_cli_args(&s(&["-V"])), Ok(CliOutcome::Version));
    }

    #[test]
    fn rejects_conflicting_stdout_formats_and_unknown_flags() {
        assert!(parse_cli_args(&s(&["app.elf", "--json", "--csv"])).is_err());
        assert!(parse_cli_args(&s(&["app.elf", "--bogus"])).is_err());
        assert!(parse_cli_args(&s(&[])).is_err());
    }

    #[test]
    fn parses_all_options_cleanly() {
        let out = parse_cli_args(&s(&[
            "fw.elf",
            "--script",
            "bsp/tricore-tc3xx/memory.x",
            "--sections",
            "--max-usage",
            "PFLASH0:80%",
            "--max-usage=DSPR0:64K",
            "--budget",
            "budget.json",
            "--json-out",
            "out.json",
            "--csv-out",
            "out.csv",
        ]))
        .unwrap();
        let CliOutcome::Run(cli) = out else {
            panic!("expected Run");
        };
        assert_eq!(cli.elf_path, "fw.elf");
        assert_eq!(
            cli.script_path.as_deref(),
            Some("bsp/tricore-tc3xx/memory.x")
        );
        assert!(cli.sections);
        assert_eq!(cli.max_usages.len(), 2);
        assert_eq!(cli.format, OutputFormat::Table);
        assert_eq!(cli.json_out.as_deref(), Some("out.json"));
        assert_eq!(cli.csv_out.as_deref(), Some("out.csv"));
    }

    #[test]
    fn parses_diff_subcommand_and_symbol_delta_flags() {
        let out = parse_cli_args(&s(&[
            "diff",
            "old.elf",
            "new.elf",
            "--top",
            "10",
            "--region",
            "PFLASH0",
            "--max-delta",
            "PFLASH0:4K",
            "--max-delta=DSPR0:5%",
        ]))
        .unwrap();
        let CliOutcome::Run(cli) = out else {
            panic!("expected Run");
        };
        assert!(cli.diff_subcommand);
        assert_eq!(cli.baseline_path.as_deref(), Some("old.elf"));
        assert_eq!(cli.elf_path, "new.elf");
        assert!(cli.sections);
        assert!(cli.symbols);
        assert_eq!(cli.top, Some(10));
        assert_eq!(cli.regions, vec!["PFLASH0"]);
        assert_eq!(cli.max_deltas.len(), 2);

        // --max-delta without --baseline or diff is rejected
        assert!(parse_cli_args(&s(&["fw.elf", "--max-delta", "PFLASH0:4K"])).is_err());
        // diff combined with --baseline is rejected
        assert!(
            parse_cli_args(&s(&["diff", "old.elf", "new.elf", "--baseline", "x.elf"])).is_err()
        );
        // --top 0 is rejected
        assert!(parse_cli_args(&s(&["fw.elf", "--symbols", "--top", "0"])).is_err());
        // --top > i64::MAX is rejected (prevents signed wrap in JSON snapshot_filters)
        let over_i64 = (i64::MAX as u128 + 1).to_string();
        assert!(
            parse_cli_args(&s(&["fw.elf", "--symbols", "--top", &over_i64])).is_err(),
            "expected --top {over_i64} to be rejected"
        );
    }

    #[test]
    fn help_text_documents_fail_closed_and_diff_growth_behaviors() {
        let help = help_text();
        assert!(
            help.contains("Cap %") && help.contains("Growth %"),
            "{help}"
        );
        assert!(help.contains("growth_percent"), "{help}");
        assert!(help.contains("is_partial"), "{help}");
        assert!(
            help.contains("unknown --region") || help.contains("unknown region"),
            "{help}"
        );
        assert!(
            help.contains("max_delta_bytes") && help.contains("without --baseline"),
            "{help}"
        );
    }

    #[test]
    fn rejects_conflicting_script_and_profile() {
        let err = parse_cli_args(&s(&[
            "fw.elf",
            "--script",
            "memory.x",
            "--profile",
            "tricore-tc3xx",
        ]))
        .unwrap_err();
        assert!(
            err.contains("--script") && err.contains("--profile"),
            "{err}"
        );
    }

    #[test]
    fn write_output_file_creates_missing_parent_dirs() {
        let dir = rustauto_targets::temp_fs::PrivateTempDir::new("rustauto_size_out").unwrap();
        let target = dir.path().join("nested/dir/report.json");
        let target_str = target.to_str().unwrap();
        write_output_file(target_str, "{}".to_string()).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "{}");
    }

    #[test]
    fn parses_demangle_and_group_by_flags_and_rejects_invalid() {
        let out = parse_cli_args(&s(&[
            "fw.elf",
            "--symbols",
            "--demangle",
            "--group-by",
            "crate",
        ]))
        .unwrap();
        let CliOutcome::Run(cli) = out else {
            panic!("expected Run");
        };
        assert!(cli.demangle);
        assert_eq!(cli.group_by, GroupBy::Crate);

        let out_file = parse_cli_args(&s(&["fw.elf", "--group-by=file"])).unwrap();
        let CliOutcome::Run(cli_file) = out_file else {
            panic!("expected Run");
        };
        assert_eq!(cli_file.group_by, GroupBy::File);

        assert!(parse_cli_args(&s(&["fw.elf", "--group-by", "section"])).is_err());
        assert!(parse_cli_args(&s(&["fw.elf", "--demangle=true"])).is_err());
        assert!(help_text().contains("--demangle"));
        assert!(help_text().contains("--group-by"));
    }
}
