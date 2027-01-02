use rustauto_capture::{
    DEFAULT_HALT_SYMBOL, DEFAULT_MAX_CAPTURE_BYTES, ENV_RUSTAUTO_GDB_TARGET, GdbCaptureParams,
    MAX_CAPTURE_BYTES_CEILING, QEMU_CONNECT_ATTEMPTS, QEMU_CONNECT_POLL_INTERVAL,
    QemuCaptureParams, RAPR_HEADER_SIZE, RunnerKind, TargetProfile, WinIdeaCaptureParams,
    WinIdeaConfig, capture_gdb_bytes, capture_qemu_bytes, capture_winidea_to_file,
    lookup_target_profile, parse_gdb_tcp_target, parse_u32_hex_or_dec, read_reassembled_chunks,
    resolve_target_profile_from_elf, validate_capture_bounds,
};
use rustauto_prof::{
    AnalyzeOptions, BudgetConfig, FormatOptions, FunctionBudget, SortKey, SymbolResolver,
    TRACE_MAGIC, analyze_trace_with_options, compute_diff, evaluate_budget, evaluate_diff_budget,
    filter_trace_by_core, format_budget_summary_with_options, format_chrome_trace_with_options,
    format_diff_json_with_options, format_diff_table_with_options,
    format_folded_stacks_with_options, format_json_with_options, format_table_with_options,
    merge_function_budget, missing_elf_hint, parse_budget_json, parse_max_delta_spec,
    parse_profile_report_json, parse_trace,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_version,
};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-prof";
const USAGE_LINE: &str = "rustauto-prof [report|check|diff|capture] [TRACE] [OPTIONS]";
const DEFAULT_TRACE_BUF_SYMBOL: &str = "g_trace_buf";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subcommand {
    Report,
    Check,
    Diff,
    Capture,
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

#[derive(Debug, Clone, PartialEq)]
struct CaptureConfig {
    runner: RunnerKind,
    out_path: Option<PathBuf>,
    target_profile: Option<String>,
    halt_symbol: String,
    buf_symbol: String,
    len_symbol: Option<String>,
    max_capture_bytes: usize,
    qemu_bin: Option<String>,
    qemu_machine: Option<String>,
    qemu_cpu: Option<String>,
    gdb_target: Option<String>,
    gdb_no_load: bool,
    winidea: WinIdeaConfig,
    mailbox_addr_explicit: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            runner: RunnerKind::Qemu,
            out_path: None,
            target_profile: None,
            halt_symbol: DEFAULT_HALT_SYMBOL.to_string(),
            buf_symbol: DEFAULT_TRACE_BUF_SYMBOL.to_string(),
            len_symbol: None,
            max_capture_bytes: DEFAULT_MAX_CAPTURE_BYTES,
            qemu_bin: None,
            qemu_machine: None,
            qemu_cpu: None,
            gdb_target: None,
            gdb_no_load: false,
            winidea: WinIdeaConfig::default(),
            mailbox_addr_explicit: false,
        }
    }
}

impl CaptureConfig {
    fn effective_mailbox_addr(&self, profile: &TargetProfile) -> u32 {
        if self.mailbox_addr_explicit {
            self.winidea.mailbox_addr
        } else {
            profile.default_mailbox_addr
        }
    }

    fn effective_qemu_bin<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        self.qemu_bin.as_deref().unwrap_or(profile.default_qemu_bin)
    }

    fn effective_qemu_machine<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        self.qemu_machine
            .as_deref()
            .unwrap_or(profile.default_qemu_machine)
    }

    fn effective_qemu_cpu<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        self.qemu_cpu.as_deref().unwrap_or(profile.default_qemu_cpu)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct CliConfig {
    subcommand: Subcommand,
    trace_path: Option<PathBuf>,
    baseline_path: Option<PathBuf>,
    reassemble_chunks: Vec<PathBuf>,
    elf_path: Option<PathBuf>,
    baseline_elf_path: Option<PathBuf>,
    format: OutputFormat,
    chrome_trace_out: Option<PathBuf>,
    folded_out: Option<PathBuf>,
    budget_path: Option<PathBuf>,
    max_deltas: Vec<(String, FunctionBudget)>,
    allow_missing_symbols: bool,
    cpu_hz_override: Option<u32>,
    sort: SortKey,
    per_core: bool,
    core_filter: Option<u16>,
    demangle: bool,
    capture: CaptureConfig,
}

#[derive(Debug, Clone, PartialEq)]
enum ParseOutcome {
    Run(Box<CliConfig>),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: {USAGE_LINE}
       rustauto-prof diff <OLD> <NEW> [OPTIONS]

Live target-capture and offline execution-time profiler, WCET analyzer, Chrome Trace
exporter, and flamegraph generator for RustAuto TriCore and RH850 binary span traces (RAPR v1).

Subcommands:
  report <TRACE>            Analyze trace and print WCET summary / export traces (default).
  check <TRACE>             Evaluate trace against --budget / --max-delta and exit non-zero on violations.
  diff <OLD> <NEW>          Compare baseline <OLD> (RAPR v1 trace or unfiltered JSON snapshot) against <NEW> trace.
  capture --elf <PATH>      Capture a live RAPR v1 trace from QEMU, GDB-RSP, or winIDEA and analyze it.

Input & Analysis Options:
  --trace <PATH>            Input binary RAPR v1 trace file (alternative to positional <TRACE>).
  --baseline <PATH>         Compare against a baseline RAPR v1 trace or unfiltered --json snapshot (on report/check/capture).
  --baseline-elf <PATH>     Optional ELF32 binary for symbol resolution of a binary RAPR v1 baseline (defaults to --elf).
  --reassemble-chunks <PATH> Combine streamed RAPR v1 chunk files or a chunk directory in lexical order (repeatable).
  --elf <PATH>              ELF32 binary for offline symbol resolution (and required for 'capture').
  --format <FMT>            Stdout format: table (default), json, chrome-trace, or folded.
  --json                    Shorthand for --format json.
  --chrome-trace <PATH>     Write Chrome Trace Event JSON (Perfetto / chrome://tracing) to <PATH>.
  --folded <PATH>           Write folded flamegraph stacks to <PATH>.
  --budget <PATH>           Check WCET / self-time / delta / dropped-span thresholds against JSON budget file <PATH>.
  --max-delta <FN>:<LIMIT>  Fail if function max_cycles grows more than <CYCLES> or <PCT>% vs baseline (repeatable;
                            use <FN>:self:<LIMIT> to gate exclusive self_max_cycles).
  --allow-missing-symbols   Allow budgeted symbols absent from the trace without failing (default: strict).
  --cpu-hz <HZ>             Override CPU frequency in Hz for Chrome Trace microsecond timestamps.
  --per-core                Group function statistics by (core_id, function) in table and JSON outputs.
  --core <ID>               Filter analysis and exports to a single core ID (marks JSON snapshots as partial).
  --sort <KEY>              Sort functions by: max (default), mean, p99, total, self-max, self-mean,
                            self-p99, self-total, calls, or name.
  --demangle                Demangle Rust (v0/legacy) and common C++ Itanium symbols in output.

Live Capture Options ('capture' subcommand):
  --runner <BACKEND>        Target execution backend: qemu (default), gdb, or winidea.
  --out <PATH>              Write captured (or reassembled) RAPR v1 trace to <PATH>.
  --target-profile <PROF>   Target profile: tc4d9xp, tc3xx, or rh850-u2b24e (default: inferred from ELF).
  --halt-symbol <SYM>       Halt breakpoint symbol (default: _halt).
  --buf-symbol <SYM>        Trace buffer symbol in target RAM (default: g_trace_buf).
  --len-symbol <SYM>        Optional 32-bit length symbol fallback if RAPR header is absent.
  --max-capture-bytes <N>   Maximum capture size in bytes (default: 16777216, range: 32..=67108864).
  --qemu-bin <PATH>         QEMU executable path (default: profile-selected).
  --qemu-machine <MACHINE>  QEMU machine model for -M (default: profile-selected).
  --qemu-cpu <CPU>          QEMU CPU model for -cpu (default: profile-selected).
  --gdb-target <HOST:PORT>  Remote GDB-RSP TCP server address for --runner gdb (or RUSTAUTO_GDB_TARGET).
  --gdb-no-load             Skip writing ELF PT_LOAD segments over GDB-RSP (for pre-flashed targets).
  --workspace <PATH>        winIDEA .xjrf workspace path.
  --winidea <PATH>          winIDEA executable path.
  --host <IP>               winIDEA host (default: 127.0.0.1).
  --port <PORT>             winIDEA port (default: 5315).
  --mailbox-addr <HEX>      HIL mailbox address (default: profile-selected).
  --timeout-ms <MS>         GDB/HIL execution timeout in milliseconds (default: 5000).
  --no-launch               Do not launch winIDEA if not already listening.
  --reboot-flash            Reset and run target after winIDEA capture.

General Options:
  -h, --help                Show this help message and exit.
  -V, --version             Show version information and exit."
    );
}

fn parse_args_with_env<F>(args: &[String], get_env: F) -> Result<ParseOutcome, String>
where
    F: Fn(&str) -> Option<String>,
{
    let mut subcommand: Option<Subcommand> = None;
    let mut trace_path: Option<PathBuf> = None;
    let mut baseline_flag: Option<PathBuf> = None;
    let mut positionals: Vec<PathBuf> = Vec::new();
    let mut reassemble_chunks: Vec<PathBuf> = Vec::new();
    let mut elf_path: Option<PathBuf> = None;
    let mut baseline_elf_path: Option<PathBuf> = None;
    let mut format = OutputFormat::Table;
    let mut chrome_trace_out: Option<PathBuf> = None;
    let mut folded_out: Option<PathBuf> = None;
    let mut budget_path: Option<PathBuf> = None;
    let mut max_deltas: Vec<(String, FunctionBudget)> = Vec::new();
    let mut allow_missing_symbols = false;
    let mut cpu_hz_override: Option<u32> = None;
    let mut sort = SortKey::Max;
    let mut per_core = false;
    let mut core_filter: Option<u16> = None;
    let mut demangle = false;
    let mut capture = CaptureConfig::default();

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
                name: "--baseline",
                inline_value,
            } => {
                let val = parser.take_value("--baseline", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--baseline path must not be empty".to_string());
                }
                baseline_flag = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--baseline-elf",
                inline_value,
            } => {
                let val = parser.take_value("--baseline-elf", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--baseline-elf path must not be empty".to_string());
                }
                baseline_elf_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--reassemble-chunks",
                inline_value,
            } => {
                let val = parser.take_value("--reassemble-chunks", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--reassemble-chunks path must not be empty".to_string());
                }
                reassemble_chunks.push(PathBuf::from(val));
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
                name: "--max-delta",
                inline_value,
            } => {
                let spec = parser.take_value("--max-delta", inline_value, Some("<FN>:<LIMIT>"))?;
                max_deltas.push(parse_max_delta_spec(spec)?);
            }
            ArgToken::Flag {
                name: "--allow-missing-symbols",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-missing-symbols", inline_value)?;
                allow_missing_symbols = true;
            }
            ArgToken::Flag {
                name: "--per-core",
                inline_value,
            } => {
                ArgParser::reject_value("--per-core", inline_value)?;
                per_core = true;
            }
            ArgToken::Flag {
                name: "--core",
                inline_value,
            } => {
                let val = parser.take_value("--core", inline_value, Some("<ID>"))?;
                let cid = val.parse::<u16>().map_err(|_| {
                    format!("invalid --core '{val}' (expected non-negative core ID 0..=65535)")
                })?;
                core_filter = Some(cid);
            }
            ArgToken::Flag {
                name: "--demangle",
                inline_value,
            } => {
                ArgParser::reject_value("--demangle", inline_value)?;
                demangle = true;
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
            ArgToken::Flag {
                name: "--runner",
                inline_value,
            } => {
                let val =
                    parser.take_value("--runner", inline_value, Some("<qemu|gdb|winidea>"))?;
                capture.runner = match val {
                    "qemu" => RunnerKind::Qemu,
                    "gdb" => RunnerKind::Gdb,
                    "winidea" => RunnerKind::WinIdea,
                    other => {
                        return Err(format!(
                            "invalid --runner '{other}' (expected qemu, gdb, or winidea)"
                        ));
                    }
                };
            }
            ArgToken::Flag {
                name: "--out",
                inline_value,
            } => {
                let val = parser.take_value("--out", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--out path must not be empty".to_string());
                }
                capture.out_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--target-profile",
                inline_value,
            } => {
                let val = parser.take_value(
                    "--target-profile",
                    inline_value,
                    Some("<tc4d9xp|tc3xx|rh850-u2b24e>"),
                )?;
                let profile = lookup_target_profile(val)?;
                capture.target_profile = Some(profile.name.to_string());
            }
            ArgToken::Flag {
                name: "--halt-symbol",
                inline_value,
            } => {
                let val = parser.take_value("--halt-symbol", inline_value, Some("<SYM>"))?;
                if val.trim().is_empty() {
                    return Err("--halt-symbol must not be empty".to_string());
                }
                capture.halt_symbol = val.to_string();
            }
            ArgToken::Flag {
                name: "--buf-symbol",
                inline_value,
            } => {
                let val = parser.take_value("--buf-symbol", inline_value, Some("<SYM>"))?;
                if val.trim().is_empty() {
                    return Err("--buf-symbol must not be empty".to_string());
                }
                capture.buf_symbol = val.to_string();
            }
            ArgToken::Flag {
                name: "--len-symbol",
                inline_value,
            } => {
                let val = parser.take_value("--len-symbol", inline_value, Some("<SYM>"))?;
                if val.trim().is_empty() {
                    return Err("--len-symbol must not be empty".to_string());
                }
                capture.len_symbol = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--max-capture-bytes",
                inline_value,
            } => {
                let val =
                    parser.take_value("--max-capture-bytes", inline_value, Some("<BYTES>"))?;
                let bytes = val.parse::<usize>().map_err(|e| {
                    format!(
                        "invalid --max-capture-bytes '{val}': {e} (expected integer in {RAPR_HEADER_SIZE}..={MAX_CAPTURE_BYTES_CEILING})"
                    )
                })?;
                validate_capture_bounds(RAPR_HEADER_SIZE, bytes)?;
                capture.max_capture_bytes = bytes;
            }
            ArgToken::Flag {
                name: "--qemu-bin",
                inline_value,
            } => {
                let val = parser.take_value("--qemu-bin", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--qemu-bin must not be empty".to_string());
                }
                capture.qemu_bin = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--qemu-machine",
                inline_value,
            } => {
                let val = parser.take_value("--qemu-machine", inline_value, Some("<MACHINE>"))?;
                if val.trim().is_empty() {
                    return Err("--qemu-machine must not be empty".to_string());
                }
                capture.qemu_machine = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--qemu-cpu",
                inline_value,
            } => {
                let val = parser.take_value("--qemu-cpu", inline_value, Some("<CPU>"))?;
                if val.trim().is_empty() {
                    return Err("--qemu-cpu must not be empty".to_string());
                }
                capture.qemu_cpu = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--gdb-target",
                inline_value,
            } => {
                let val = parser.take_value("--gdb-target", inline_value, Some("<HOST:PORT>"))?;
                let normalized = parse_gdb_tcp_target(val)?;
                capture.gdb_target = Some(normalized);
            }
            ArgToken::Flag {
                name: "--gdb-no-load",
                inline_value,
            } => {
                ArgParser::reject_value("--gdb-no-load", inline_value)?;
                capture.gdb_no_load = true;
            }
            ArgToken::Flag {
                name: "--workspace",
                inline_value,
            } => {
                capture.winidea.workspace = parser
                    .take_value("--workspace", inline_value, Some("<PATH>"))?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--winidea",
                inline_value,
            } => {
                capture.winidea.winidea_bin = parser
                    .take_value("--winidea", inline_value, Some("<PATH>"))?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--host",
                inline_value,
            } => {
                capture.winidea.host = parser
                    .take_value("--host", inline_value, Some("<IP>"))?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--port",
                inline_value,
            } => {
                let val = parser.take_value("--port", inline_value, Some("<PORT>"))?;
                capture.winidea.port = val
                    .parse::<u16>()
                    .map_err(|e| format!("invalid --port '{val}': {e}"))?;
            }
            ArgToken::Flag {
                name: "--mailbox-addr",
                inline_value,
            } => {
                let val = parser.take_value("--mailbox-addr", inline_value, Some("<HEX>"))?;
                capture.winidea.mailbox_addr = parse_u32_hex_or_dec(val)?;
                capture.mailbox_addr_explicit = true;
            }
            ArgToken::Flag {
                name: "--timeout-ms",
                inline_value,
            } => {
                let val = parser.take_value("--timeout-ms", inline_value, Some("<MS>"))?;
                capture.winidea.timeout_ms = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid --timeout-ms '{val}': {e}"))?;
            }
            ArgToken::Flag {
                name: "--no-launch",
                inline_value,
            } => {
                ArgParser::reject_value("--no-launch", inline_value)?;
                capture.winidea.launch = false;
            }
            ArgToken::Flag {
                name: "--reboot-flash",
                inline_value,
            } => {
                ArgParser::reject_value("--reboot-flash", inline_value)?;
                capture.winidea.reboot_flash = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}'"));
            }
            ArgToken::Positional(val) => {
                if subcommand.is_none()
                    && positionals.is_empty()
                    && trace_path.is_none()
                    && !parser.is_positional_only()
                    && val == "report"
                {
                    subcommand = Some(Subcommand::Report);
                } else if subcommand.is_none()
                    && positionals.is_empty()
                    && trace_path.is_none()
                    && !parser.is_positional_only()
                    && val == "check"
                {
                    subcommand = Some(Subcommand::Check);
                } else if subcommand.is_none()
                    && positionals.is_empty()
                    && trace_path.is_none()
                    && !parser.is_positional_only()
                    && val == "diff"
                {
                    subcommand = Some(Subcommand::Diff);
                } else if subcommand.is_none()
                    && positionals.is_empty()
                    && trace_path.is_none()
                    && !parser.is_positional_only()
                    && val == "capture"
                {
                    subcommand = Some(Subcommand::Capture);
                } else {
                    positionals.push(PathBuf::from(val));
                }
            }
        }
    }

    if capture.gdb_target.is_none()
        && let Some(raw) = get_env(ENV_RUSTAUTO_GDB_TARGET)
    {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            capture.gdb_target = Some(parse_gdb_tcp_target(trimmed)?);
        }
    }

    let sub = subcommand.unwrap_or(Subcommand::Report);
    let baseline_path = match sub {
        Subcommand::Diff => {
            if baseline_flag.is_some() {
                return Err("cannot combine 'diff <old> <new>' with --baseline".to_string());
            }
            if trace_path.is_some() {
                return Err(
                    "'diff' subcommand takes positional <old> <new> paths instead of --trace"
                        .to_string(),
                );
            }
            if !reassemble_chunks.is_empty() {
                return Err(
                    "'diff' subcommand cannot be combined with --reassemble-chunks".to_string(),
                );
            }
            match positionals.len() {
                0 => return Err("'diff' subcommand requires <old> and <new> arguments".to_string()),
                1 => {
                    return Err(
                        "'diff' subcommand requires a second <new> trace argument".to_string()
                    );
                }
                2 => {
                    trace_path = Some(positionals[1].clone());
                    Some(positionals[0].clone())
                }
                _ => {
                    return Err(format!(
                        "unexpected positional argument '{}' in diff mode",
                        positionals[2].display()
                    ));
                }
            }
        }
        Subcommand::Capture => {
            if !positionals.is_empty() || trace_path.is_some() {
                return Err(
                    "'capture' subcommand does not accept an input <TRACE> path".to_string()
                );
            }
            if elf_path.is_none() {
                return Err("'capture' subcommand requires --elf <PATH>".to_string());
            }
            if !reassemble_chunks.is_empty() {
                return Err(
                    "'capture' subcommand cannot be combined with --reassemble-chunks".to_string(),
                );
            }
            if capture.runner == RunnerKind::Gdb && capture.gdb_target.is_none() {
                return Err(
                    "--runner gdb requires --gdb-target <host:port> or RUSTAUTO_GDB_TARGET"
                        .to_string(),
                );
            }
            baseline_flag
        }
        Subcommand::Report | Subcommand::Check => {
            if trace_path.is_none() {
                match positionals.len() {
                    0 => {}
                    1 => trace_path = Some(positionals[0].clone()),
                    _ => {
                        return Err(format!(
                            "unexpected positional argument '{}'",
                            positionals[1].display()
                        ));
                    }
                }
            } else if !positionals.is_empty() {
                return Err(format!(
                    "unexpected positional argument '{}'",
                    positionals[0].display()
                ));
            }
            if trace_path.is_none() && reassemble_chunks.is_empty() {
                return Err(
                    "missing required <TRACE> path (or pass --reassemble-chunks <PATH>)"
                        .to_string(),
                );
            }
            if trace_path.is_some() && !reassemble_chunks.is_empty() {
                return Err(
                    "cannot specify both <TRACE>/--trace and --reassemble-chunks".to_string(),
                );
            }
            if sub == Subcommand::Check && budget_path.is_none() && max_deltas.is_empty() {
                return Err(
                    "'check' subcommand requires --budget <PATH> or --max-delta <FN>:<LIMIT>"
                        .to_string(),
                );
            }
            baseline_flag
        }
    };

    Ok(ParseOutcome::Run(Box::new(CliConfig {
        subcommand: sub,
        trace_path,
        baseline_path,
        reassemble_chunks,
        elf_path,
        baseline_elf_path,
        format,
        chrome_trace_out,
        folded_out,
        budget_path,
        max_deltas,
        allow_missing_symbols,
        cpu_hz_override,
        sort,
        per_core,
        core_filter,
        demangle,
        capture,
    })))
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    parse_args_with_env(args, |k| env::var(k).ok())
}

fn write_trace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create '{}': {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("failed to write trace '{}': {e}", path.display()))
}

fn capture_live_trace(
    elf_path: &Path,
    elf_bytes: &[u8],
    cap: &CaptureConfig,
) -> Result<Vec<u8>, String> {
    let profile = resolve_target_profile_from_elf(elf_bytes, cap.target_profile.as_deref())?;
    let mailbox_addr = cap.effective_mailbox_addr(profile);

    match cap.runner {
        RunnerKind::Qemu => {
            if !profile.upstream_qemu_supported && cap.qemu_bin.is_none() {
                return Err(format!(
                    "target profile '{}' does not have an upstream QEMU emulator; pass --qemu-bin <path>, --runner gdb --gdb-target <host:port>, or --runner winidea",
                    profile.name
                ));
            }
            capture_qemu_bytes(&QemuCaptureParams {
                elf: elf_path,
                elf_bytes,
                profile,
                qemu_bin: cap.effective_qemu_bin(profile),
                qemu_machine: cap.effective_qemu_machine(profile),
                qemu_cpu: cap.effective_qemu_cpu(profile),
                halt_symbol: &cap.halt_symbol,
                buf_symbol: &cap.buf_symbol,
                len_symbol: cap.len_symbol.as_deref(),
                mailbox_addr,
                prefer_rapr_header: true,
                enforce_ram_windows: true,
                min_bytes: RAPR_HEADER_SIZE,
                max_bytes: cap.max_capture_bytes,
                llvm_nm: None,
                connect_attempts: QEMU_CONNECT_ATTEMPTS,
                poll_interval: QEMU_CONNECT_POLL_INTERVAL,
            })
        }
        RunnerKind::Gdb => {
            let gdb_target = cap.gdb_target.as_deref().ok_or_else(|| {
                "--runner gdb requires --gdb-target <host:port> or RUSTAUTO_GDB_TARGET".to_string()
            })?;
            capture_gdb_bytes(&GdbCaptureParams {
                elf: elf_path,
                elf_bytes,
                profile,
                gdb_target,
                gdb_no_load: cap.gdb_no_load,
                halt_symbol: &cap.halt_symbol,
                buf_symbol: &cap.buf_symbol,
                len_symbol: cap.len_symbol.as_deref(),
                mailbox_addr,
                timeout_ms: cap.winidea.timeout_ms,
                prefer_rapr_header: true,
                enforce_ram_windows: true,
                min_bytes: RAPR_HEADER_SIZE,
                max_bytes: cap.max_capture_bytes,
                llvm_nm: None,
            })
        }
        RunnerKind::WinIdea => {
            let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
            let td = PrivateTempDir::new("rustauto-prof-winidea")
                .map_err(|e| format!("failed to create temporary directory: {e}"))?;
            let tmp_out = td.path().join("capture.rapr");
            capture_winidea_to_file(&WinIdeaCaptureParams {
                elf: elf_path,
                elf_bytes,
                out_path: &tmp_out,
                profile,
                winidea: &cap.winidea,
                mailbox_addr,
                halt_symbol: &cap.halt_symbol,
                buf_symbol: &cap.buf_symbol,
                len_symbol: cap.len_symbol.as_deref(),
                prefer_rapr_header: true,
                min_bytes: RAPR_HEADER_SIZE,
                max_bytes: cap.max_capture_bytes,
                llvm_nm: None,
                python_bin: &python,
                extra_env: &[],
            })?;
            fs::read(&tmp_out).map_err(|e| format!("failed to read captured winIDEA trace: {e}"))
        }
        RunnerKind::None => Err("invalid capture runner 'none'".to_string()),
    }
}

fn run(cfg: &CliConfig) -> Result<i32, String> {
    let mut cached_elf_bytes: Option<Vec<u8>> = None;

    let trace_bytes = match cfg.subcommand {
        Subcommand::Capture => {
            let elf_path = cfg
                .elf_path
                .as_deref()
                .ok_or_else(|| "'capture' subcommand requires --elf <PATH>".to_string())?;
            let elf_bytes = fs::read(elf_path)
                .map_err(|e| format!("failed to read ELF '{}': {e}", elf_path.display()))?;
            let captured = capture_live_trace(elf_path, &elf_bytes, &cfg.capture)?;
            cached_elf_bytes = Some(elf_bytes);
            captured
        }
        Subcommand::Report | Subcommand::Check | Subcommand::Diff => {
            if !cfg.reassemble_chunks.is_empty() {
                read_reassembled_chunks(&cfg.reassemble_chunks)?
            } else {
                let trace_path = cfg
                    .trace_path
                    .as_deref()
                    .ok_or_else(|| "missing required <TRACE> path".to_string())?;
                fs::read(trace_path)
                    .map_err(|e| format!("failed to read trace '{}': {e}", trace_path.display()))?
            }
        }
    };

    let parsed = parse_trace(&trace_bytes)?;

    if let Some(out_path) = &cfg.capture.out_path {
        write_trace_file(out_path, &trace_bytes)?;
    }

    let resolver = match (&cfg.elf_path, &cached_elf_bytes) {
        (_, Some(bytes)) => Some(SymbolResolver::from_elf32(bytes)?),
        (Some(path), None) => {
            let elf_bytes = fs::read(path)
                .map_err(|e| format!("failed to read ELF '{}': {e}", path.display()))?;
            Some(SymbolResolver::from_elf32(&elf_bytes)?)
        }
        (None, None) => None,
    };

    let analyze_opts = AnalyzeOptions {
        sort: cfg.sort,
        per_core: cfg.per_core,
        core_filter: cfg.core_filter,
    };

    let has_budget = cfg.budget_path.is_some() || !cfg.max_deltas.is_empty();
    let needs_report = matches!(cfg.format, OutputFormat::Table | OutputFormat::Json)
        || has_budget
        || cfg.baseline_path.is_some();
    let mut report =
        needs_report.then(|| analyze_trace_with_options(&parsed, resolver.as_ref(), &analyze_opts));

    let mut budget_cfg = if let Some(budget_path) = &cfg.budget_path {
        let budget_text = fs::read_to_string(budget_path)
            .map_err(|e| format!("failed to read budget '{}': {e}", budget_path.display()))?;
        Some(parse_budget_json(&budget_text)?)
    } else if !cfg.max_deltas.is_empty() {
        Some(BudgetConfig::default())
    } else {
        None
    };

    if let Some(bcfg) = budget_cfg.as_mut() {
        bcfg.allow_missing |= cfg.allow_missing_symbols;
        for (fn_name, incoming) in &cfg.max_deltas {
            merge_function_budget(bcfg, fn_name.clone(), incoming.clone());
        }
    }

    let mut diff_report = if let Some(baseline_path) = &cfg.baseline_path {
        let baseline_bytes = fs::read(baseline_path)
            .map_err(|e| format!("failed to read baseline '{}': {e}", baseline_path.display()))?;
        let baseline_report = if baseline_bytes.starts_with(&TRACE_MAGIC) {
            let baseline_trace = parse_trace(&baseline_bytes).map_err(|e| {
                format!(
                    "failed to parse baseline RAPR trace '{}': {e}",
                    baseline_path.display()
                )
            })?;
            let baseline_resolver = if let Some(b_elf) = &cfg.baseline_elf_path {
                let bytes = fs::read(b_elf).map_err(|e| {
                    format!("failed to read baseline ELF '{}': {e}", b_elf.display())
                })?;
                Some(SymbolResolver::from_elf32(&bytes)?)
            } else {
                None
            };
            let effective_resolver = baseline_resolver.as_ref().or(resolver.as_ref());
            analyze_trace_with_options(&baseline_trace, effective_resolver, &analyze_opts)
        } else {
            let raw_json = std::str::from_utf8(&baseline_bytes).map_err(|e| {
                format!(
                    "baseline '{}' is neither a RAPR v1 trace nor valid UTF-8 JSON: {e}",
                    baseline_path.display()
                )
            })?;
            parse_profile_report_json(raw_json).map_err(|e| {
                format!(
                    "invalid baseline JSON snapshot '{}': {e}",
                    baseline_path.display()
                )
            })?
        };
        let current_report = report
            .as_ref()
            .expect("report must be computed when baseline is set");
        Some(compute_diff(&baseline_report, current_report, cfg.sort)?)
    } else {
        None
    };

    let mut budget_failed = false;
    if let Some(bcfg) = &budget_cfg {
        let current_report = report
            .as_mut()
            .expect("report must be computed when budget/max-delta is set");
        if let Some(diff_mut) = diff_report.as_mut() {
            let mut budget_res = evaluate_diff_budget(current_report, diff_mut, bcfg);
            budget_res.hint = missing_elf_hint(&budget_res, resolver.is_some());
            budget_failed = !budget_res.passed;
            diff_mut.budget = Some(budget_res);
        } else {
            let mut budget_res = evaluate_budget(current_report, bcfg);
            budget_res.hint = missing_elf_hint(&budget_res, resolver.is_some());
            budget_failed = !budget_res.passed;
            current_report.budget = Some(budget_res);
        }
    }

    let fmt_opts = FormatOptions {
        demangle: cfg.demangle,
    };

    let export_trace = cfg
        .core_filter
        .map(|cid| filter_trace_by_core(&parsed, cid));
    let trace_for_export = export_trace.as_ref().unwrap_or(&parsed);

    let mut cached_chrome = None;
    if let Some(out_path) = &cfg.chrome_trace_out {
        let chrome = format_chrome_trace_with_options(
            trace_for_export,
            resolver.as_ref(),
            cfg.cpu_hz_override,
            &fmt_opts,
        );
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
        let folded =
            format_folded_stacks_with_options(trace_for_export, resolver.as_ref(), &fmt_opts);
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
        OutputFormat::Table => {
            if let Some(diff) = &diff_report {
                format_diff_table_with_options(diff, &fmt_opts)
            } else {
                format_table_with_options(
                    report.as_ref().expect("report computed for Table"),
                    &fmt_opts,
                )
            }
        }
        OutputFormat::Json => {
            if let Some(diff) = &diff_report {
                format_diff_json_with_options(diff, &fmt_opts)
            } else {
                format_json_with_options(
                    report.as_ref().expect("report computed for Json"),
                    &fmt_opts,
                )
            }
        }
        OutputFormat::ChromeTrace => cached_chrome.unwrap_or_else(|| {
            format_chrome_trace_with_options(
                trace_for_export,
                resolver.as_ref(),
                cfg.cpu_hz_override,
                &fmt_opts,
            )
        }),
        OutputFormat::Folded => cached_folded.unwrap_or_else(|| {
            format_folded_stacks_with_options(trace_for_export, resolver.as_ref(), &fmt_opts)
        }),
    };
    print!("{stdout_payload}");

    if budget_failed {
        let active_budget = diff_report
            .as_ref()
            .and_then(|d| d.budget.as_ref())
            .or_else(|| report.as_ref().and_then(|r| r.budget.as_ref()));
        if let Some(budget) = active_budget {
            match cfg.format {
                OutputFormat::ChromeTrace | OutputFormat::Folded => {
                    eprint!("{}", format_budget_summary_with_options(budget, &fmt_opts));
                }
                OutputFormat::Json => {
                    if let Some(hint) = &budget.hint {
                        eprintln!("Hint: {hint}");
                    }
                }
                OutputFormat::Table => {}
            }
        }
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
        assert_eq!(cfg.trace_path, Some(PathBuf::from("trace.bin")));
        assert_eq!(cfg.elf_path, Some(PathBuf::from("app.elf")));
        assert_eq!(cfg.format, OutputFormat::Json);
        assert_eq!(cfg.chrome_trace_out, Some(PathBuf::from("out.json")));
        assert_eq!(cfg.folded_out, Some(PathBuf::from("out.folded")));

        let err = parse_args(&svec(&["check", "trace.bin"])).unwrap_err();
        assert!(err.contains("--budget"), "{err}");

        assert!(!cfg.allow_missing_symbols);

        let r_allow = parse_args(&svec(&[
            "check",
            "trace.bin",
            "--budget",
            "wcet.json",
            "--allow-missing-symbols",
        ]))
        .unwrap();
        let ParseOutcome::Run(cfg_allow) = r_allow else {
            panic!("expected Run");
        };
        assert_eq!(cfg_allow.subcommand, Subcommand::Check);
        assert!(cfg_allow.allow_missing_symbols);

        let err_inline = parse_args(&svec(&[
            "check",
            "trace.bin",
            "--budget",
            "wcet.json",
            "--allow-missing-symbols=true",
        ]))
        .unwrap_err();
        assert!(
            err_inline.contains("--allow-missing-symbols"),
            "{err_inline}"
        );

        assert!(!cfg.demangle);
        let r_demangle = parse_args(&svec(&["report", "trace.bin", "--demangle"])).unwrap();
        let ParseOutcome::Run(cfg_demangle) = r_demangle else {
            panic!("expected Run");
        };
        assert!(cfg_demangle.demangle);

        let err_demangle_inline =
            parse_args(&svec(&["report", "trace.bin", "--demangle=true"])).unwrap_err();
        assert!(
            err_demangle_inline.contains("--demangle"),
            "{err_demangle_inline}"
        );
    }

    #[test]
    fn parses_capture_subcommand_and_reassemble_chunks() {
        let r = parse_args_with_env(
            &svec(&[
                "capture",
                "--elf",
                "app.elf",
                "--runner",
                "gdb",
                "--gdb-target",
                "127.0.0.1:3333",
                "--out",
                "trace.rapr",
                "--target-profile",
                "tc4d9xp",
                "--halt-symbol",
                "_my_halt",
                "--buf-symbol",
                "g_my_trace",
                "--len-symbol",
                "g_my_len",
                "--budget",
                "wcet.json",
                "--json",
            ]),
            |_| None,
        )
        .unwrap();
        let ParseOutcome::Run(cfg) = r else {
            panic!("expected Run");
        };
        assert_eq!(cfg.subcommand, Subcommand::Capture);
        assert_eq!(cfg.elf_path, Some(PathBuf::from("app.elf")));
        assert_eq!(cfg.capture.runner, RunnerKind::Gdb);
        assert_eq!(cfg.capture.gdb_target.as_deref(), Some("127.0.0.1:3333"));
        assert_eq!(cfg.capture.out_path, Some(PathBuf::from("trace.rapr")));
        assert_eq!(cfg.capture.target_profile.as_deref(), Some("tc4d9xp"));
        assert_eq!(cfg.capture.halt_symbol, "_my_halt");
        assert_eq!(cfg.capture.buf_symbol, "g_my_trace");
        assert_eq!(cfg.capture.len_symbol.as_deref(), Some("g_my_len"));
        assert_eq!(cfg.budget_path, Some(PathBuf::from("wcet.json")));
        assert_eq!(cfg.format, OutputFormat::Json);

        let r2 = parse_args_with_env(
            &svec(&[
                "report",
                "--reassemble-chunks",
                "chunks_dir",
                "--out",
                "combined.rapr",
            ]),
            |_| None,
        )
        .unwrap();
        let ParseOutcome::Run(cfg2) = r2 else {
            panic!("expected Run");
        };
        assert_eq!(cfg2.subcommand, Subcommand::Report);
        assert_eq!(cfg2.trace_path, None);
        assert_eq!(cfg2.reassemble_chunks, vec![PathBuf::from("chunks_dir")]);
        assert_eq!(cfg2.capture.out_path, Some(PathBuf::from("combined.rapr")));

        let err =
            parse_args_with_env(&svec(&["capture", "--runner", "qemu"]), |_| None).unwrap_err();
        assert!(err.contains("--elf"), "{err}");

        let err2 = parse_args_with_env(
            &svec(&["capture", "--elf", "app.elf", "--runner", "gdb"]),
            |_| None,
        )
        .unwrap_err();
        assert!(err2.contains("--gdb-target"), "{err2}");
    }

    #[test]
    fn parses_diff_baseline_per_core_core_and_max_delta_flags() {
        let r = parse_args(&svec(&[
            "diff",
            "old.json",
            "new.rapr",
            "--elf",
            "app.elf",
            "--per-core",
            "--sort",
            "self-max",
            "--max-delta",
            "control_loop:50",
            "--max-delta",
            "ecu::pid:self:5%",
            "--json",
        ]))
        .unwrap();
        let ParseOutcome::Run(cfg) = r else {
            panic!("expected Run");
        };
        assert_eq!(cfg.subcommand, Subcommand::Diff);
        assert_eq!(cfg.baseline_path, Some(PathBuf::from("old.json")));
        assert_eq!(cfg.trace_path, Some(PathBuf::from("new.rapr")));
        assert!(cfg.per_core);
        assert_eq!(cfg.sort, SortKey::SelfMax);
        assert_eq!(cfg.max_deltas.len(), 2);
        assert_eq!(cfg.format, OutputFormat::Json);

        // diff + --baseline is rejected.
        let err = parse_args(&svec(&[
            "diff",
            "old.rapr",
            "new.rapr",
            "--baseline",
            "other.rapr",
        ]))
        .unwrap_err();
        assert!(err.contains("--baseline"), "{err}");

        // report + --baseline + --core parses cleanly.
        let r2 = parse_args(&svec(&[
            "report",
            "new.rapr",
            "--baseline",
            "old.rapr",
            "--core",
            "1",
        ]))
        .unwrap();
        let ParseOutcome::Run(cfg2) = r2 else {
            panic!("expected Run");
        };
        assert_eq!(cfg2.subcommand, Subcommand::Report);
        assert_eq!(cfg2.baseline_path, Some(PathBuf::from("old.rapr")));
        assert_eq!(cfg2.core_filter, Some(1));

        // check accepts --max-delta without --budget.
        let r3 = parse_args(&svec(&[
            "check",
            "new.rapr",
            "--baseline",
            "old.rapr",
            "--max-delta",
            "control_loop:10%",
        ]))
        .unwrap();
        let ParseOutcome::Run(cfg3) = r3 else {
            panic!("expected Run");
        };
        assert_eq!(cfg3.subcommand, Subcommand::Check);
        assert_eq!(cfg3.max_deltas.len(), 1);
    }
}
