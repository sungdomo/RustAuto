use rustauto_prof::{
    SortKey, SymbolResolver, analyze_trace, evaluate_budget, format_chrome_trace,
    format_folded_stacks, format_json, format_table, parse_budget_json, parse_trace,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_version,
};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

const TOOL_NAME: &str = "rustauto-prof";
const USAGE_LINE: &str = "rustauto-prof [report|check] <TRACE> [OPTIONS]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subcommand {
    Report,
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Table,
    Json,
    ChromeTrace,
    Folded,
}

impl OutputFormat {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "table" => Ok(Self::Table),
            "json" => Ok(Self::Json),
            "chrome-trace" | "chrome" | "perfetto" => Ok(Self::ChromeTrace),
            "folded" | "flamegraph" => Ok(Self::Folded),
            other => Err(format!(
                "invalid --format '{other}' (expected table, json, chrome-trace, or folded)"
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    subcommand: Subcommand,
    trace_path: PathBuf,
    elf_path: Option<PathBuf>,
    format: OutputFormat,
    chrome_trace_out: Option<PathBuf>,
    folded_out: Option<PathBuf>,
    budget_path: Option<PathBuf>,
    cpu_hz_override: Option<u32>,
    sort: SortKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(Box<CliConfig>),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: {USAGE_LINE}

Offline execution-time profiler, WCET analyzer, Chrome Trace exporter, and
flamegraph generator for RustAuto TriCore and RH850 binary span traces (RAPR v1).

Subcommands:
  report <TRACE>            Analyze trace and print WCET summary / export traces (default).
  check <TRACE>             Evaluate trace against a --budget JSON file and exit non-zero on violations.

Options:
  --trace <PATH>            Input binary RAPR v1 trace file (alternative to positional <TRACE>).
  --elf <PATH>              ELF32 binary for offline function symbol resolution via rustauto-elf.
  --format <FMT>            Stdout format: table (default), json, chrome-trace, or folded.
  --json                    Shorthand for --format json.
  --chrome-trace <PATH>     Write Chrome Trace Event JSON (Perfetto / chrome://tracing) to <PATH>.
  --folded <PATH>           Write folded flamegraph stacks to <PATH>.
  --budget <PATH>           Check WCET / dropped-span thresholds against JSON budget file <PATH>.
  --cpu-hz <HZ>             Override CPU frequency in Hz for Chrome Trace microsecond timestamps.
  --sort <KEY>              Sort functions by: max (default), mean, p99, total, calls, or name.
  -h, --help                Show this help message and exit.
  -V, --version             Show version information and exit."
    );
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut subcommand: Option<Subcommand> = None;
    let mut trace_path: Option<PathBuf> = None;
    let mut elf_path: Option<PathBuf> = None;
    let mut format = OutputFormat::Table;
    let mut chrome_trace_out: Option<PathBuf> = None;
    let mut folded_out: Option<PathBuf> = None;
    let mut budget_path: Option<PathBuf> = None;
    let mut cpu_hz_override: Option<u32> = None;
    let mut sort = SortKey::Max;

    let mut parser = ArgParser::new(args);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Version);
            }
            ArgToken::Flag {
                name: "--trace",
                inline_value,
            } => {
                let val = parser.take_value("--trace", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--trace path must not be empty".to_string());
                }
                trace_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--elf",
                inline_value,
            } => {
                let val = parser.take_value("--elf", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--elf path must not be empty".to_string());
                }
                elf_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--format",
                inline_value,
            } => {
                let val = parser.take_value(
                    "--format",
                    inline_value,
                    Some("<table|json|chrome-trace|folded>"),
                )?;
                format = OutputFormat::parse(val)?;
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                format = OutputFormat::Json;
            }
            ArgToken::Flag {
                name: "--chrome-trace",
                inline_value,
            } => {
                let val = parser.take_value("--chrome-trace", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--chrome-trace path must not be empty".to_string());
                }
                chrome_trace_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--folded",
                inline_value,
            } => {
                let val = parser.take_value("--folded", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--folded path must not be empty".to_string());
                }
                folded_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--budget",
                inline_value,
            } => {
                let val = parser.take_value("--budget", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--budget path must not be empty".to_string());
                }
                budget_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--cpu-hz",
                inline_value,
            } => {
                let val = parser.take_value("--cpu-hz", inline_value, Some("<HZ>"))?;
                let hz = val
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --cpu-hz '{val}' (expected positive integer)"))?;
                if hz == 0 {
                    return Err("--cpu-hz must be greater than zero".to_string());
                }
                cpu_hz_override = Some(hz);
            }
            ArgToken::Flag {
                name: "--sort",
                inline_value,
            } => {
                let val = parser.take_value("--sort", inline_value, Some("<KEY>"))?;
                sort = SortKey::parse(val)?;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}'"));
            }
            ArgToken::Positional(val) => {
                if subcommand.is_none() && trace_path.is_none() && val == "report" {
                    subcommand = Some(Subcommand::Report);
                } else if subcommand.is_none() && trace_path.is_none() && val == "check" {
                    subcommand = Some(Subcommand::Check);
                } else if trace_path.is_none() {
                    trace_path = Some(PathBuf::from(val));
                } else {
                    return Err(format!("unexpected positional argument '{val}'"));
                }
            }
        }
    }

    let sub = subcommand.unwrap_or(Subcommand::Report);
    let Some(trace_path) = trace_path else {
        return Err("missing required <TRACE> path".to_string());
    };
    if sub == Subcommand::Check && budget_path.is_none() {
        return Err("'check' subcommand requires --budget <PATH>".to_string());
    }

    Ok(ParseOutcome::Run(Box::new(CliConfig {
        subcommand: sub,
        trace_path,
        elf_path,
        format,
        chrome_trace_out,
        folded_out,
        budget_path,
        cpu_hz_override,
        sort,
    })))
}

fn run(cfg: &CliConfig) -> Result<i32, String> {
    let trace_bytes = fs::read(&cfg.trace_path)
        .map_err(|e| format!("failed to read trace '{}': {e}", cfg.trace_path.display()))?;
    let parsed = parse_trace(&trace_bytes)?;

    let resolver = match &cfg.elf_path {
        Some(path) => {
            let elf_bytes = fs::read(path)
                .map_err(|e| format!("failed to read ELF '{}': {e}", path.display()))?;
            Some(SymbolResolver::from_elf32(&elf_bytes)?)
        }
        None => None,
    };

    let needs_report =
        matches!(cfg.format, OutputFormat::Table | OutputFormat::Json) || cfg.budget_path.is_some();
    let mut report = needs_report.then(|| analyze_trace(&parsed, resolver.as_ref(), cfg.sort));

    let mut budget_failed = false;
    if let Some(budget_path) = &cfg.budget_path {
        let budget_text = fs::read_to_string(budget_path)
            .map_err(|e| format!("failed to read budget '{}': {e}", budget_path.display()))?;
        let budget_cfg = parse_budget_json(&budget_text)?;
        let report_mut = report
            .as_mut()
            .expect("report must be computed when --budget is set");
        let budget_res = evaluate_budget(report_mut, &budget_cfg);
        budget_failed = !budget_res.passed;
        report_mut.budget = Some(budget_res);
    }

    let mut cached_chrome = None;
    if let Some(out_path) = &cfg.chrome_trace_out {
        let chrome = format_chrome_trace(&parsed, resolver.as_ref(), cfg.cpu_hz_override);
        fs::write(out_path, &chrome).map_err(|e| {
            format!(
                "failed to write Chrome Trace JSON '{}': {e}",
                out_path.display()
            )
        })?;
        if cfg.format == OutputFormat::ChromeTrace {
            cached_chrome = Some(chrome);
        }
    }

    let mut cached_folded = None;
    if let Some(out_path) = &cfg.folded_out {
        let folded = format_folded_stacks(&parsed, resolver.as_ref());
        fs::write(out_path, &folded).map_err(|e| {
            format!(
                "failed to write folded stacks '{}': {e}",
                out_path.display()
            )
        })?;
        if cfg.format == OutputFormat::Folded {
            cached_folded = Some(folded);
        }
    }

    let stdout_payload = match cfg.format {
        OutputFormat::Table => format_table(report.as_ref().expect("report computed for Table")),
        OutputFormat::Json => format_json(report.as_ref().expect("report computed for Json")),
        OutputFormat::ChromeTrace => cached_chrome.unwrap_or_else(|| {
            format_chrome_trace(&parsed, resolver.as_ref(), cfg.cpu_hz_override)
        }),
        OutputFormat::Folded => {
            cached_folded.unwrap_or_else(|| format_folded_stacks(&parsed, resolver.as_ref()))
        }
    };
    print!("{stdout_payload}");

    if budget_failed {
        Ok(EXIT_ERROR)
    } else {
        Ok(EXIT_OK)
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Run(cfg)) => match run(&cfg) {
            Ok(code) => process::exit(code),
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
        },
        Err(err) => {
            print_arg_error(TOOL_NAME, &err, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_report_and_check_subcommands() {
        let r = parse_args(&svec(&[
            "report",
            "trace.bin",
            "--elf",
            "app.elf",
            "--json",
            "--chrome-trace",
            "out.json",
            "--folded",
            "out.folded",
        ]))
        .unwrap();
        let ParseOutcome::Run(cfg) = r else {
            panic!("expected Run");
        };
        assert_eq!(cfg.subcommand, Subcommand::Report);
        assert_eq!(cfg.trace_path, PathBuf::from("trace.bin"));
        assert_eq!(cfg.elf_path, Some(PathBuf::from("app.elf")));
        assert_eq!(cfg.format, OutputFormat::Json);
        assert_eq!(cfg.chrome_trace_out, Some(PathBuf::from("out.json")));
        assert_eq!(cfg.folded_out, Some(PathBuf::from("out.folded")));

        let err = parse_args(&svec(&["check", "trace.bin"])).unwrap_err();
        assert!(err.contains("--budget"), "{err}");
    }
}
