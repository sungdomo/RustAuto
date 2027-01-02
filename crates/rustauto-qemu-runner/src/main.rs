use rustauto_elf::{EM_TRICORE, EM_V800, find_symbol_value_elf32, parse_elf32, validate_for_arch};
use rustauto_qemu_runner::external::{
    DEFAULT_E2_GDB_PORT, E2_GDB_SERVER_CANDIDATES, ExternalFlashConfig, ExternalSimConfig,
    build_e2_server_argv, resolve_vendor_bin, run_elf_external, run_elf_flash_external,
    run_elf_renesas_iss,
};
use rustauto_qemu_runner::flash::{FlashValidationOptions, validate_elf_for_flash};
use rustauto_qemu_runner::gdb::{
    GdbConfig, GdbMode, GdbProbe, run_elf_gdb_with_stream, validate_gdb_target,
    validate_halt_symbol,
};
use rustauto_qemu_runner::{
    DEFAULT_GDB_PORT, DEFAULT_RH850_CPU, DEFAULT_RH850_MACHINE, DEFAULT_RTT_POLL_INTERVAL_MS,
    DEFAULT_TRICORE_CPU, DEFAULT_TRICORE_MACHINE, SEGGER_RTT_SYMBOL, TricoreQemuOptions,
    map_rh850_qemu_cpu, qemu_rh850_bin, run_rh850_elf_capture_r10_for_machine,
    run_rh850_elf_gdb_for_machine, run_tricore_elf_gdb_for_machine_with_smp,
    run_tricore_elf_with_options,
};
use rustauto_targets::Architecture;
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error,
};
use std::env;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::process;
use std::time::Duration;

const TOOL_NAME: &str = "rustauto-runner";
const USAGE_LINE: &str = "rustauto-runner [OPTIONS] <ELF_PATH>";
const DEFAULT_TIMEOUT_MS: u64 = 5000;
const DEFAULT_FLASH_TIMEOUT_MS: u64 = 60_000;
const DEFAULT_HALT_SYMBOL: &str = "_halt";
const MAX_QEMU_SMP: u32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunnerBackend {
    Qemu,
    Gdb,
    External,
    RenesasIss,
    E2Gdb,
}

impl RunnerBackend {
    fn parse(raw: &str, source: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "qemu" => Ok(Self::Qemu),
            "gdb" => Ok(Self::Gdb),
            "external" => Ok(Self::External),
            "renesas-iss" | "iss" => Ok(Self::RenesasIss),
            "e2-gdb" | "e2" => Ok(Self::E2Gdb),
            other => Err(format!(
                "invalid backend '{other}' from {source} (expected qemu, gdb, external, renesas-iss, or e2-gdb)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlasherBackend {
    GdbLoad,
    External,
}

impl FlasherBackend {
    fn parse(raw: &str, source: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gdb-load" => Ok(Self::GdbLoad),
            "external" => Ok(Self::External),
            other => Err(format!(
                "invalid flasher '{other}' from {source} (expected gdb-load or external)"
            )),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct RunnerEnv<'a> {
    backend: Option<&'a str>,
    gdb: Option<&'a str>,
    gdb_port: Option<&'a str>,
    gdb_target: Option<&'a str>,
    gdb_bin: Option<&'a str>,
    rtt_entry_symbol: Option<&'a str>,
    gdb_poll_ms: Option<&'a str>,
    gdb_probe: Option<&'a str>,
    sim_cmd: Option<&'a str>,
    flasher: Option<&'a str>,
    flash_cmd: Option<&'a str>,
    machine: Option<&'a str>,
    cpu: Option<&'a str>,
    smp: Option<&'a str>,
    timeout_ms: Option<&'a str>,
    quiet: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RunnerConfig {
    elf_path: PathBuf,
    backend: Option<RunnerBackend>,
    machine: Option<String>,
    cpu: Option<String>,
    smp: u32,
    timeout_ms: u64,
    halt_symbol: String,
    gdb_port: Option<u16>,
    gdb_target: Option<String>,
    gdb_bin: Option<String>,
    gdb_mode: GdbMode,
    gdb_probe: GdbProbe,
    gdb_stream: bool,
    rtt_entry_symbol: Option<String>,
    gdb_poll_ms: u64,
    sim_cmd: Option<String>,
    flash: bool,
    no_load: bool,
    flasher: Option<FlasherBackend>,
    flash_cmd: Option<String>,
    allow_confirmed_ucb: bool,
    quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(Box<RunnerConfig>),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: rustauto-runner [OPTIONS] <ELF_PATH>
       cargo run --target <TARGET> [-- [OPTIONS]]  (via rust-toolchain.toml or RUSTC)

RustAuto Cargo runner and QEMU/GDB/external simulator launcher for TriCore and RH850 ELF32 images.

Options:
  --backend <BACKEND>    Execution backend: qemu, gdb, external, renesas-iss, or e2-gdb
                         (env: RUSTAUTO_RUNNER_BACKEND; default: qemu for TriCore and RH850).
  --machine <NAME>       QEMU machine model (default: {DEFAULT_TRICORE_MACHINE} for TriCore,
                         {DEFAULT_RH850_MACHINE} for RH850, or RUSTAUTO_QEMU_MACHINE).
  --cpu <CPU>            Target/QEMU CPU model (default: {DEFAULT_TRICORE_CPU} for TriCore,
                         {DEFAULT_RH850_CPU} for RH850 QEMU, or RUSTAUTO_QEMU_CPU).
  --smp <N>              QEMU SMP core count in 1..=6 (default: 1, or RUSTAUTO_QEMU_SMP;
                         TriCore and RH850 QEMU are single-core and reject N > 1).
  --timeout-ms <MS>      Batch run timeout in milliseconds (default: {DEFAULT_TIMEOUT_MS},
                         or {DEFAULT_FLASH_TIMEOUT_MS} when --flash is enabled, or RUSTAUTO_QEMU_TIMEOUT_MS).
                         Ignored in interactive GDB modes.
  --symbol <NAME>        Halt symbol name to inspect/break at (default: {DEFAULT_HALT_SYMBOL}).
  --gdb [PORT]           Start QEMU paused for remote GDB attachment (-gdb tcp::<PORT> -S).
                         Defaults to port {DEFAULT_GDB_PORT} when PORT is omitted.
                         Also enabled via RUSTAUTO_GDB=1 (or RUSTAUTO_GDB=<PORT>).
  --gdb-target <H:P>     Remote GDB server address for --backend gdb (env: RUSTAUTO_GDB_TARGET).
  --gdb-bin <PATH>       GDB executable path or name for --backend gdb (env: RUSTAUTO_GDB_BIN).
  --gdb-mode <MODE>      GDB execution mode: batch (default) or interactive.
  --gdb-probe <PROBE>    GDB server probe profile for --flash reset commands: openocd (default),
                         jlink, or generic (env: RUSTAUTO_GDB_PROBE).
  --gdb-stream           Use GDB-MI memory reads/writes for _SEGGER_RTT console streaming in --backend gdb.
  --attach, --no-load    Attach to a running or pre-flashed target with ELF symbols only (skip RAM
                         restore, $pc reset, HIL_MAILBOX zeroing, and RTT down-buffer injection).
                         Supported with --backend gdb and --backend e2-gdb; incompatible with --flash.
  --rtt-entry-symbol <S> Post-startup entry symbol for deferred RTT stdin injection in --backend gdb
                         (default: rust_main, then main; env: RUSTAUTO_RTT_ENTRY_SYMBOL).
  --gdb-poll-ms <MS>     GDB-MI RTT polling interval in milliseconds for --gdb-stream
                         (default: {DEFAULT_RTT_POLL_INTERVAL_MS}, or RUSTAUTO_GDB_POLL_MS).
  --sim-cmd <TEMPLATE>   External simulator command template for --backend external
                         (env: RUSTAUTO_SIM_CMD). Placeholders: {{elf}}, {{cpu}}, {{halt_symbol}}, {{timeout_ms}}.
  --flash                Opt-in Flash programming mode (default: RAM-only execution). Validates Flash
                         address windows, AURIX BMHD CRC-32/UCB state, and RH850 Option Bytes first.
                         Works with --backend gdb, --backend e2-gdb (RH850), or --backend external;
                         simulator backends (qemu, renesas-iss) do not support --flash.
  --flasher <FLASHER>    Flash programming backend for --flash: gdb-load or external
                         (env: RUSTAUTO_FLASHER).
  --flash-cmd <TEMPLATE> External vendor flasher CLI template for --flash --flasher external
                         (env: RUSTAUTO_FLASH_CMD; e.g. AurixFlasher, MemTool, PLS UDE, rfp-cli).
                         Placeholders: {{elf}}, {{hex}}, {{srec}}, {{bin}}, {{cpu}}, {{halt_symbol}}, {{timeout_ms}}.
  --allow-confirmed-ucb  Allow flashing AURIX UCB blocks with CONFIRMATION_CONFIRMED (0x57B5327F).
                         Blocked by default to prevent permanent debug lockout on physical silicon.
  -q, --quiet            Suppress target _SEGGER_RTT console output (print only the summary).
  --no-console           Alias for --quiet (also enabled via RUSTAUTO_QEMU_QUIET=1).
  -h, --help             Show this help message and exit.
  -V, --version          Show version information and exit.

Environment:
  RUSTAUTO_RUNNER_BACKEND  Default execution backend (qemu, gdb, external, renesas-iss, or e2-gdb).
  RUSTAUTO_RENESAS_ISS_BIN Override Renesas CS+ / ISS executable path for --backend renesas-iss.
  RUSTAUTO_E2_SERVER_BIN   Override Renesas e2-server-gdb executable path for --backend e2-gdb.
  RUSTAUTO_E2_GDB_TARGET   Default remote GDB target (<HOST:PORT>) for --backend e2-gdb (run and --flash).
  RUSTAUTO_GDB             Set to 1/true/yes (port {DEFAULT_GDB_PORT}) or a TCP port number for QEMU GDB stub.
  RUSTAUTO_GDB_PORT        Override default QEMU GDB TCP port when RUSTAUTO_GDB is enabled.
  RUSTAUTO_GDB_TARGET      Default remote GDB target (<HOST:PORT>) for --backend gdb.
  RUSTAUTO_GDB_BIN         Override GDB executable path for --backend gdb.
  RUSTAUTO_RTT_ENTRY_SYMBOL Override post-startup entry symbol for deferred RTT stdin injection.
  RUSTAUTO_GDB_POLL_MS     Override GDB-MI RTT polling interval in milliseconds.
  RUSTAUTO_GDB_PROBE       Default GDB probe profile for --flash (openocd, jlink, or generic).
  RUSTAUTO_SIM_CMD         Default external simulator command template for --backend external.
  RUSTAUTO_FLASHER         Default flasher backend (gdb-load or external) when --flash is enabled.
  RUSTAUTO_FLASH_CMD       Default external flasher CLI template when --flash --flasher external is enabled.
  RUSTAUTO_QEMU_BIN        Override qemu-system-tricore executable path.
  RUSTAUTO_QEMU_RH850_BIN  Override qemu-system-rh850 executable path (also checked via QEMU_RH850).
  RUSTAUTO_QEMU_MACHINE    Default QEMU machine model (tricore_testboard / rh850-u2b).
  RUSTAUTO_QEMU_CPU        Default QEMU CPU model (tc37x / g4mh2).
  RUSTAUTO_QEMU_SMP        Default QEMU SMP core count in 1..=6 (TriCore and RH850 QEMU reject > 1).
  RUSTAUTO_QEMU_TIMEOUT_MS Default batch run timeout in milliseconds.
  RUSTAUTO_QEMU_QUIET      Set to 1/true/yes to suppress target RTT console streaming."
    );
}

fn parse_port(raw: &str, source: &str) -> Result<u16, String> {
    let port: u16 = raw
        .parse()
        .map_err(|_| format!("invalid GDB port '{raw}' from {source} (expected 1..=65535)"))?;
    if port == 0 {
        return Err(format!(
            "invalid GDB port '0' from {source} (expected 1..=65535)"
        ));
    }
    Ok(port)
}

fn parse_gdb_env(
    rustauto_gdb: Option<&str>,
    rustauto_gdb_port: Option<&str>,
) -> Result<Option<u16>, String> {
    let Some(raw) = rustauto_gdb.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    if matches!(lower.as_str(), "0" | "false" | "no" | "off") {
        return Ok(None);
    }
    if matches!(lower.as_str(), "1" | "true" | "yes" | "on") {
        if let Some(port_raw) = rustauto_gdb_port.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(Some(parse_port(port_raw, "RUSTAUTO_GDB_PORT")?));
        }
        return Ok(Some(DEFAULT_GDB_PORT));
    }
    Ok(Some(parse_port(raw, "RUSTAUTO_GDB")?))
}

fn non_empty_trimmed(opt: Option<&str>) -> Option<String> {
    opt.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn parse_bool_env(raw: Option<&str>, name: &str) -> Result<bool, String> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(false);
    };
    match val.to_ascii_lowercase().as_str() {
        "0" | "false" | "no" | "off" => Ok(false),
        "1" | "true" | "yes" | "on" => Ok(true),
        _ => Err(format!(
            "invalid {name} '{val}' (expected 0/1/true/false/yes/no/on/off)"
        )),
    }
}

fn parse_args_with_env(args: &[String], env_vars: RunnerEnv<'_>) -> Result<ParseOutcome, String> {
    let mut backend = match env_vars.backend.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(RunnerBackend::parse(raw, "RUSTAUTO_RUNNER_BACKEND")?),
        None => None,
    };
    let mut machine = non_empty_trimmed(env_vars.machine);
    let mut cpu = non_empty_trimmed(env_vars.cpu);
    let mut smp = match env_vars.smp.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let parsed = raw.parse::<u32>().map_err(|_| {
                format!(
                    "invalid RUSTAUTO_QEMU_SMP '{raw}' (expected integer in 1..={MAX_QEMU_SMP})"
                )
            })?;
            if !(1..=MAX_QEMU_SMP).contains(&parsed) {
                return Err(format!(
                    "RUSTAUTO_QEMU_SMP must be in 1..={MAX_QEMU_SMP} (got {parsed})"
                ));
            }
            parsed
        }
        None => 1,
    };
    let mut explicit_timeout_ms = match env_vars.timeout_ms.map(str::trim).filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let parsed = raw.parse::<u64>().map_err(|_| {
                format!("invalid RUSTAUTO_QEMU_TIMEOUT_MS '{raw}' (expected positive integer)")
            })?;
            if parsed == 0 {
                return Err("RUSTAUTO_QEMU_TIMEOUT_MS must be greater than 0".to_string());
            }
            Some(parsed)
        }
        None => None,
    };
    let mut halt_symbol = DEFAULT_HALT_SYMBOL.to_string();
    let mut gdb_port = parse_gdb_env(env_vars.gdb, env_vars.gdb_port)?;
    let mut gdb_target = match env_vars.gdb_target {
        Some(raw) if !raw.is_empty() => {
            validate_gdb_target(raw).map_err(|e| format!("invalid RUSTAUTO_GDB_TARGET: {e}"))?;
            Some(raw.to_string())
        }
        _ => None,
    };
    let mut gdb_bin = non_empty_trimmed(env_vars.gdb_bin);
    let mut gdb_mode = GdbMode::Batch;
    let mut gdb_probe = match env_vars.gdb_probe.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => GdbProbe::parse(raw, "RUSTAUTO_GDB_PROBE")?,
        None => GdbProbe::OpenOcd,
    };
    let mut gdb_stream = false;
    let mut rtt_entry_symbol = match env_vars
        .rtt_entry_symbol
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            validate_halt_symbol(raw)
                .map_err(|e| format!("invalid RUSTAUTO_RTT_ENTRY_SYMBOL: {e}"))?;
            Some(raw.to_string())
        }
        None => None,
    };
    let mut gdb_poll_ms = match env_vars
        .gdb_poll_ms
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => {
            let parsed = raw.parse::<u64>().map_err(|_| {
                format!("invalid RUSTAUTO_GDB_POLL_MS '{raw}' (expected positive integer)")
            })?;
            if parsed == 0 {
                return Err("RUSTAUTO_GDB_POLL_MS must be greater than 0".to_string());
            }
            parsed
        }
        None => DEFAULT_RTT_POLL_INTERVAL_MS,
    };
    let mut sim_cmd = non_empty_trimmed(env_vars.sim_cmd);
    let mut flash = false;
    let mut no_load = false;
    let mut flasher = match env_vars.flasher.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(FlasherBackend::parse(raw, "RUSTAUTO_FLASHER")?),
        None => None,
    };
    let mut flash_cmd = non_empty_trimmed(env_vars.flash_cmd);
    let mut allow_confirmed_ucb = false;
    let mut quiet = parse_bool_env(env_vars.quiet, "RUSTAUTO_QEMU_QUIET")?;
    let mut elf_path: Option<PathBuf> = None;

    // Track whether the next raw token was consumed as an optional port for `--gdb`.
    let mut i = 0usize;
    let mut normalized: Vec<String> = Vec::with_capacity(args.len());
    while i < args.len() {
        let token = &args[i];
        if token == "--" {
            normalized.extend_from_slice(&args[i..]);
            break;
        }
        if token == "--gdb" {
            if let Some(next) = args.get(i + 1)
                && !next.starts_with('-')
                && next.chars().all(|c| c.is_ascii_digit())
            {
                normalized.push(format!("--gdb={next}"));
                i += 2;
                continue;
            }
            normalized.push("--gdb".to_string());
            i += 1;
            continue;
        }
        normalized.push(token.clone());
        i += 1;
    }

    let mut parser = ArgParser::new(&normalized);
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
                name: "--backend",
                inline_value,
            } => {
                let val = parser.take_value(
                    "--backend",
                    inline_value,
                    Some("<qemu|gdb|external|renesas-iss|e2-gdb>"),
                )?;
                backend = Some(RunnerBackend::parse(val, "--backend")?);
            }
            ArgToken::Flag {
                name: "--machine",
                inline_value,
            } => {
                let val = parser.take_value("--machine", inline_value, Some("<NAME>"))?;
                if val.trim().is_empty() {
                    return Err("--machine must not be empty".to_string());
                }
                machine = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--gdb",
                inline_value,
            } => {
                gdb_port = match inline_value {
                    Some(val) => Some(parse_port(val, "--gdb")?),
                    None => Some(
                        env_vars
                            .gdb_port
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|p| parse_port(p, "RUSTAUTO_GDB_PORT"))
                            .transpose()?
                            .unwrap_or(DEFAULT_GDB_PORT),
                    ),
                };
            }
            ArgToken::Flag {
                name: "--gdb-target",
                inline_value,
            } => {
                let val = parser.take_value("--gdb-target", inline_value, Some("<HOST:PORT>"))?;
                validate_gdb_target(val).map_err(|e| format!("invalid --gdb-target: {e}"))?;
                gdb_target = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--gdb-bin",
                inline_value,
            } => {
                let val = parser.take_value("--gdb-bin", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--gdb-bin must not be empty".to_string());
                }
                gdb_bin = Some(val.trim().to_string());
            }
            ArgToken::Flag {
                name: "--gdb-mode",
                inline_value,
            } => {
                let val =
                    parser.take_value("--gdb-mode", inline_value, Some("<batch|interactive>"))?;
                gdb_mode = GdbMode::parse(val)?;
            }
            ArgToken::Flag {
                name: "--gdb-probe",
                inline_value,
            } => {
                let val = parser.take_value(
                    "--gdb-probe",
                    inline_value,
                    Some("<openocd|jlink|generic>"),
                )?;
                gdb_probe = GdbProbe::parse(val, "--gdb-probe")?;
            }
            ArgToken::Flag {
                name: "--gdb-stream",
                inline_value,
            } => {
                ArgParser::reject_value("--gdb-stream", inline_value)?;
                gdb_stream = true;
            }
            ArgToken::Flag {
                name: name @ ("--attach" | "--no-load"),
                inline_value,
            } => {
                ArgParser::reject_value(name, inline_value)?;
                no_load = true;
            }
            ArgToken::Flag {
                name: "--rtt-entry-symbol",
                inline_value,
            } => {
                let val =
                    parser.take_value("--rtt-entry-symbol", inline_value, Some("<SYMBOL>"))?;
                validate_halt_symbol(val)
                    .map_err(|e| format!("invalid --rtt-entry-symbol: {e}"))?;
                rtt_entry_symbol = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--gdb-poll-ms",
                inline_value,
            } => {
                let val = parser.take_value("--gdb-poll-ms", inline_value, Some("<MS>"))?;
                gdb_poll_ms = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --gdb-poll-ms '{val}' (expected integer > 0)"))?;
                if gdb_poll_ms == 0 {
                    return Err("--gdb-poll-ms must be greater than 0".to_string());
                }
            }
            ArgToken::Flag {
                name: "--sim-cmd",
                inline_value,
            } => {
                let val = parser.take_value("--sim-cmd", inline_value, Some("<TEMPLATE>"))?;
                if val.trim().is_empty() {
                    return Err("--sim-cmd must not be empty".to_string());
                }
                sim_cmd = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--flash",
                inline_value,
            } => {
                ArgParser::reject_value("--flash", inline_value)?;
                flash = true;
            }
            ArgToken::Flag {
                name: "--flasher",
                inline_value,
            } => {
                let val =
                    parser.take_value("--flasher", inline_value, Some("<gdb-load|external>"))?;
                flasher = Some(FlasherBackend::parse(val, "--flasher")?);
            }
            ArgToken::Flag {
                name: "--flash-cmd",
                inline_value,
            } => {
                let val = parser.take_value("--flash-cmd", inline_value, Some("<TEMPLATE>"))?;
                if val.trim().is_empty() {
                    return Err("--flash-cmd must not be empty".to_string());
                }
                flash_cmd = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--allow-confirmed-ucb",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-confirmed-ucb", inline_value)?;
                allow_confirmed_ucb = true;
            }
            ArgToken::Flag {
                name: "--cpu",
                inline_value,
            } => {
                let val = parser.take_value("--cpu", inline_value, Some("<CPU>"))?;
                if val.trim().is_empty() {
                    return Err("--cpu must not be empty".to_string());
                }
                cpu = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--smp",
                inline_value,
            } => {
                let val = parser.take_value("--smp", inline_value, Some("<N>"))?;
                let parsed = val.parse::<u32>().map_err(|_| {
                    format!("invalid --smp '{val}' (expected integer in 1..={MAX_QEMU_SMP})")
                })?;
                if !(1..=MAX_QEMU_SMP).contains(&parsed) {
                    return Err(format!(
                        "--smp must be in 1..={MAX_QEMU_SMP} (got {parsed})"
                    ));
                }
                smp = parsed;
            }
            ArgToken::Flag {
                name: "--timeout-ms",
                inline_value,
            } => {
                let val = parser.take_value("--timeout-ms", inline_value, Some("<MS>"))?;
                let parsed = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout-ms '{val}' (expected integer > 0)"))?;
                if parsed == 0 {
                    return Err("--timeout-ms must be greater than 0".to_string());
                }
                explicit_timeout_ms = Some(parsed);
            }
            ArgToken::Flag {
                name: "--symbol",
                inline_value,
            } => {
                let val = parser.take_value("--symbol", inline_value, Some("<SYMBOL>"))?;
                validate_halt_symbol(val).map_err(|e| format!("invalid --symbol: {e}"))?;
                halt_symbol = val.to_string();
            }
            ArgToken::Flag {
                name: name @ ("-q" | "--quiet" | "--no-console"),
                inline_value,
            } => {
                ArgParser::reject_value(name, inline_value)?;
                quiet = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' (use --help for usage)"));
            }
            ArgToken::Positional(pos) => {
                if elf_path.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                elf_path = Some(PathBuf::from(pos));
            }
        }
    }

    let Some(elf_path) = elf_path else {
        return Err("missing required <ELF_PATH> argument (use --help for usage)".to_string());
    };

    let timeout_ms = explicit_timeout_ms.unwrap_or(if flash {
        DEFAULT_FLASH_TIMEOUT_MS
    } else {
        DEFAULT_TIMEOUT_MS
    });

    Ok(ParseOutcome::Run(Box::new(RunnerConfig {
        elf_path,
        backend,
        machine,
        cpu,
        smp,
        timeout_ms,
        halt_symbol,
        gdb_port,
        gdb_target,
        gdb_bin,
        gdb_mode,
        gdb_probe,
        gdb_stream,
        rtt_entry_symbol,
        gdb_poll_ms,
        sim_cmd,
        flash,
        no_load,
        flasher,
        flash_cmd,
        allow_confirmed_ucb,
        quiet,
    })))
}

const DEFAULT_RH850_TARGET_CPU: &str = "rh850g4mh";

fn resolve_qemu_machine(arch: Architecture, explicit: Option<&str>) -> &str {
    if let Some(machine) = explicit {
        return machine;
    }
    match arch {
        Architecture::TriCore => DEFAULT_TRICORE_MACHINE,
        Architecture::Rh850 => DEFAULT_RH850_MACHINE,
    }
}

fn resolve_qemu_cpu(arch: Architecture, explicit: Option<&str>) -> &str {
    match (arch, explicit) {
        (Architecture::TriCore, Some(cpu)) => cpu,
        (Architecture::TriCore, None) => DEFAULT_TRICORE_CPU,
        (Architecture::Rh850, Some(cpu)) => map_rh850_qemu_cpu(cpu),
        (Architecture::Rh850, None) => DEFAULT_RH850_CPU,
    }
}

fn resolve_target_cpu(arch: Architecture, explicit: Option<&str>) -> &str {
    if let Some(cpu) = explicit {
        return cpu;
    }
    match arch {
        Architecture::TriCore => DEFAULT_TRICORE_CPU,
        Architecture::Rh850 => DEFAULT_RH850_TARGET_CPU,
    }
}

fn format_rh850_diagnostic(elf_path: &std::path::Path) -> String {
    let elf = elf_path.display();
    format!(
        "qemu-system-rh850 not found for RH850 ELF32 ({elf}).\n\
         Install qemu-system-rh850 on PATH or in ~/bin/qemu-system-rh850, or point to it with:\n\
           export QEMU_RH850=/path/to/qemu-system-rh850\n\
           # or:\n\
           export RUSTAUTO_QEMU_RH850_BIN=/path/to/qemu-system-rh850\n\
         Alternatively, select a Renesas ISS / E2 preset, GDB probe, or external simulator backend:\n\
         - Renesas ISS simulator preset:\n\
             rustauto-runner --backend renesas-iss --cpu rh850g4mh {elf}\n\
             (set RUSTAUTO_RENESAS_ISS_BIN=/path/to/csplus-iss if not on PATH)\n\
         - Renesas E2 GDB server preset:\n\
             rustauto-runner --backend e2-gdb --gdb-target localhost:61234 {elf}\n\
             (or set RUSTAUTO_E2_SERVER_BIN=/path/to/e2-server-gdb / RUSTAUTO_E2_GDB_TARGET=localhost:61234)\n\
         - GDB-RSP probe or Renesas ISS GDB server:\n\
             rustauto-runner --backend gdb --gdb-target localhost:2331 {elf}\n\
             (or set RUSTAUTO_RUNNER_BACKEND=gdb RUSTAUTO_GDB_TARGET=localhost:2331 [RUSTAUTO_GDB_BIN=gdb-multiarch])\n\
         - External simulator (Renesas CS+ ISS, vendor simulator, etc.):\n\
             rustauto-runner --backend external --sim-cmd \"<SIMULATOR> {{elf}}\" {elf}\n\
             (or set RUSTAUTO_RUNNER_BACKEND=external RUSTAUTO_SIM_CMD=\"<SIMULATOR> {{elf}}\")\n\
         - Legacy HIL helper script (GDB probe / E2 / J-Link or dry-run):\n\
             python3 scripts/hil-u2b24e.py --elf {elf} --backend gdb --gdb-target localhost:2331\n\
             python3 scripts/hil-u2b24e.py --elf {elf} --backend dry-run\n\
         - BSP debugger templates under bsp/rh850-u2x/:\n\
             bsp/rh850-u2x/debug.cmm (Lauterbach TRACE32)\n\
             bsp/rh850-u2x/.gdbinit (GDB remote target)\n\
             bsp/rh850-u2x/launch.json (VS Code)"
    )
}

fn run_qemu_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    arch: Architecture,
    entry: u32,
) -> Result<i32, String> {
    match arch {
        Architecture::TriCore => run_tricore_qemu_backend(cfg, elf_bytes, entry),
        Architecture::Rh850 => run_rh850_qemu_backend(cfg, elf_bytes, entry),
    }
}

fn run_tricore_qemu_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    entry: u32,
) -> Result<i32, String> {
    let machine = resolve_qemu_machine(Architecture::TriCore, cfg.machine.as_deref());
    let cpu = resolve_qemu_cpu(Architecture::TriCore, cfg.cpu.as_deref());
    if cfg.smp > 1 {
        return Err(format!(
            "TriCore QEMU machine '{machine}' is single-core and does not support --smp {}",
            cfg.smp
        ));
    }
    if let Some(port) = cfg.gdb_port {
        let status =
            run_tricore_elf_gdb_for_machine_with_smp(&cfg.elf_path, machine, cpu, port, cfg.smp)?;
        if !status.success() {
            return Err(format!("qemu-system-tricore exited with {status}"));
        }
        return Ok(EXIT_OK);
    }

    let stop_pc = find_symbol_value_elf32(elf_bytes, &cfg.halt_symbol).unwrap_or_default();

    let res = if cfg.quiet {
        run_tricore_elf_with_options(
            elf_bytes,
            TricoreQemuOptions {
                machine,
                cpu,
                smp: cfg.smp,
                stop_pc,
                timeout_ms: cfg.timeout_ms,
                capture_rtt: false,
            },
            None,
        )?
    } else {
        let mut stdout = io::stdout();
        run_tricore_elf_with_options(
            elf_bytes,
            TricoreQemuOptions {
                machine,
                cpu,
                smp: cfg.smp,
                stop_pc,
                timeout_ms: cfg.timeout_ms,
                capture_rtt: true,
            },
            Some(&mut stdout),
        )?
    };
    if !cfg.quiet && !res.console_output.is_empty() && !res.console_output.ends_with('\n') {
        println!();
    }
    let entry_status = if res.pc_visited_entry { "ok" } else { "missed" };

    match (stop_pc, res.d2_value) {
        (Some(halt_pc), Some(d2)) => {
            println!(
                "[rustauto-runner] {} (cpu={}, entry=0x{:08x} [{}], {}=0x{:08x}): d2 = {} (0x{:08x})",
                cfg.elf_path.display(),
                cpu,
                entry,
                entry_status,
                cfg.halt_symbol,
                halt_pc,
                d2,
                d2,
            );
            Ok(EXIT_OK)
        }
        (Some(halt_pc), None) => Err(format!(
            "QEMU timed out after {}ms before reaching {} (0x{:08x}); entry=0x{:08x} [{}]. \
             Try --timeout-ms or --gdb to inspect execution.",
            cfg.timeout_ms, cfg.halt_symbol, halt_pc, entry, entry_status
        )),
        (None, Some(d2)) => {
            println!(
                "[rustauto-runner] {} (cpu={}, entry=0x{:08x} [{}], {} not found): d2 = {} (0x{:08x})",
                cfg.elf_path.display(),
                cpu,
                entry,
                entry_status,
                cfg.halt_symbol,
                d2,
                d2,
            );
            Ok(EXIT_OK)
        }
        (None, None) => Err(format!(
            "QEMU produced no TriCore register trace for {} (entry=0x{:08x} [{}])",
            cfg.elf_path.display(),
            entry,
            entry_status
        )),
    }
}

fn run_rh850_qemu_backend(cfg: &RunnerConfig, elf_bytes: &[u8], entry: u32) -> Result<i32, String> {
    let machine = resolve_qemu_machine(Architecture::Rh850, cfg.machine.as_deref());
    let cpu = resolve_qemu_cpu(Architecture::Rh850, cfg.cpu.as_deref());
    if cfg.smp > 1 {
        return Err(format!(
            "RH850 QEMU machine '{machine}' is single-core and does not support --smp {}",
            cfg.smp
        ));
    }
    if qemu_rh850_bin().is_none() {
        return Err(format_rh850_diagnostic(&cfg.elf_path));
    }
    if let Some(port) = cfg.gdb_port {
        let status = run_rh850_elf_gdb_for_machine(&cfg.elf_path, machine, cpu, port)?;
        if !status.success() {
            return Err(format!("qemu-system-rh850 exited with {status}"));
        }
        return Ok(EXIT_OK);
    }

    let halt_pc = find_symbol_value_elf32(elf_bytes, &cfg.halt_symbol)?.ok_or_else(|| {
        format!(
            "symbol '{}' not found in {} (pass --symbol <NAME> or --gdb to inspect execution)",
            cfg.halt_symbol,
            cfg.elf_path.display()
        )
    })?;

    let r10 = run_rh850_elf_capture_r10_for_machine(
        &cfg.elf_path,
        machine,
        cpu,
        &cfg.halt_symbol,
        Duration::from_millis(cfg.timeout_ms),
    )?;
    println!(
        "[rustauto-runner] {} (machine={}, cpu={}, entry=0x{:08x}, {}=0x{:08x}): r10 = {} (0x{:08x})",
        cfg.elf_path.display(),
        machine,
        cpu,
        entry,
        cfg.halt_symbol,
        halt_pc,
        r10,
        r10,
    );
    Ok(EXIT_OK)
}

fn read_piped_stdin_for_rtt(elf_bytes: &[u8]) -> Vec<u8> {
    if find_symbol_value_elf32(elf_bytes, SEGGER_RTT_SYMBOL)
        .unwrap_or(None)
        .is_none()
    {
        return Vec::new();
    }
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return Vec::new();
    }
    let mut buf = Vec::new();
    let _ = stdin.take(64 * 1024).read_to_end(&mut buf);
    buf
}

fn run_gdb_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    arch: Architecture,
) -> Result<i32, String> {
    let Some(target) = cfg.gdb_target.as_deref() else {
        return Err(
            "--backend gdb requires --gdb-target <HOST:PORT> or RUSTAUTO_GDB_TARGET".to_string(),
        );
    };
    run_gdb_backend_for_target(cfg, elf_bytes, arch, target, "gdb")
}

fn run_gdb_backend_for_target(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    arch: Architecture,
    target: &str,
    backend_label: &str,
) -> Result<i32, String> {
    let stdin_data = if cfg.gdb_mode == GdbMode::Batch && !cfg.no_load {
        read_piped_stdin_for_rtt(elf_bytes)
    } else {
        Vec::new()
    };
    let gdb_cfg = GdbConfig {
        target: target.to_string(),
        gdb_bin: cfg.gdb_bin.clone(),
        mode: cfg.gdb_mode,
        probe: cfg.gdb_probe,
        halt_symbol: cfg.halt_symbol.clone(),
        timeout_ms: cfg.timeout_ms,
        capture_rtt: !cfg.quiet,
        stream_rtt: cfg.gdb_stream,
        stdin_data,
        flash: false,
        no_load: cfg.no_load,
        rtt_entry_symbol: cfg.rtt_entry_symbol.clone(),
        rtt_poll_interval_ms: cfg.gdb_poll_ms,
    };

    let report = if !cfg.quiet && cfg.gdb_stream && cfg.gdb_mode == GdbMode::Batch {
        let mut stdout = io::stdout();
        run_elf_gdb_with_stream(&cfg.elf_path, elf_bytes, arch, &gdb_cfg, Some(&mut stdout))?
    } else {
        run_elf_gdb_with_stream(&cfg.elf_path, elf_bytes, arch, &gdb_cfg, None)?
    };

    if cfg.gdb_mode == GdbMode::Batch {
        if !cfg.quiet && !report.console_output.is_empty() {
            if !cfg.gdb_stream {
                let mut stdout = io::stdout();
                let _ = stdout.write_all(report.console_output.as_bytes());
                let _ = stdout.flush();
            }
            if !report.console_output.ends_with('\n') {
                println!();
            }
        }
        let halt_desc = match report.halt_addr {
            Some(addr) => format!("{}=0x{addr:08x}", cfg.halt_symbol),
            None => format!("{} (unresolved)", cfg.halt_symbol),
        };
        let mut details = Vec::new();
        if let Some(val) = report.return_value {
            details.push(format!(
                "{} = {} (0x{:08x})",
                report.return_register, val, val
            ));
        }
        if let Some(ref mb) = report.mailbox {
            details.push(format!("HIL_MAILBOX [{}]", mb.summary));
        }
        let suffix = if details.is_empty() {
            "ok".to_string()
        } else {
            details.join(", ")
        };
        println!(
            "[rustauto-runner] {} (backend={}, target={}, entry=0x{:08x}, {}): {}",
            cfg.elf_path.display(),
            backend_label,
            target,
            report.entry,
            halt_desc,
            suffix,
        );
    }

    Ok(EXIT_OK)
}

fn run_renesas_iss_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    entry: u32,
) -> Result<i32, String> {
    let explicit_bin = env::var("RUSTAUTO_RENESAS_ISS_BIN").ok();
    let cpu = resolve_target_cpu(Architecture::Rh850, cfg.cpu.as_deref());
    let halt_addr = find_symbol_value_elf32(elf_bytes, &cfg.halt_symbol).unwrap_or_default();
    let code = run_elf_renesas_iss(
        &cfg.elf_path,
        elf_bytes,
        cpu,
        &cfg.halt_symbol,
        cfg.timeout_ms,
        explicit_bin.as_deref(),
        cfg.sim_cmd.as_deref(),
    )?;
    let halt_desc = match halt_addr {
        Some(addr) => format!("{}=0x{addr:08x}", cfg.halt_symbol),
        None => format!("{} (unresolved)", cfg.halt_symbol),
    };
    println!(
        "[rustauto-runner] {} (backend=renesas-iss, cpu={}, entry=0x{:08x}, {}): exit={}",
        cfg.elf_path.display(),
        cpu,
        entry,
        halt_desc,
        code,
    );
    Ok(code)
}

struct E2GdbSession {
    target: String,
    server_child: Option<process::Child>,
}

impl E2GdbSession {
    fn connect_or_spawn(cfg: &RunnerConfig) -> Result<Self, String> {
        let env_e2_target = env::var("RUSTAUTO_E2_GDB_TARGET").ok();
        let explicit_target = cfg.gdb_target.as_deref().or_else(|| {
            env_e2_target
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });

        if let Some(target) = explicit_target {
            validate_gdb_target(target).map_err(|e| format!("invalid E2 GDB target: {e}"))?;
            return Ok(Self {
                target: target.to_string(),
                server_child: None,
            });
        }

        let explicit_server = env::var("RUSTAUTO_E2_SERVER_BIN").ok();
        let server_bin = resolve_vendor_bin(
            explicit_server.as_deref(),
            E2_GDB_SERVER_CANDIDATES,
            "RUSTAUTO_E2_SERVER_BIN",
            "Install Renesas e2 studio (with E2 GDB Server `e2-server-gdb`), set RUSTAUTO_E2_SERVER_BIN, or start e2-server-gdb and pass --gdb-target localhost:61234.",
        )?;
        let port = cfg.gdb_port.unwrap_or(DEFAULT_E2_GDB_PORT);
        let cpu = resolve_target_cpu(Architecture::Rh850, cfg.cpu.as_deref());
        let server_argv = build_e2_server_argv(&server_bin, cpu, port)?;

        let server_child = process::Command::new(&server_argv[0])
            .args(&server_argv[1..])
            .stdin(process::Stdio::null())
            .stdout(process::Stdio::null())
            .stderr(process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn E2 GDB server '{}': {e}", server_argv[0]))?;

        let mut session = Self {
            target: format!("localhost:{port}"),
            server_child: Some(server_child),
        };

        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let mut ready = false;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut early_status = None;
        while std::time::Instant::now() < deadline {
            if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(50))
                .is_ok()
            {
                ready = true;
                break;
            }
            if let Some(child) = session.server_child.as_mut()
                && let Some(status) = child.try_wait().map_err(|e| {
                    format!("failed to poll E2 GDB server '{}': {e}", server_argv[0])
                })?
            {
                early_status = Some(status);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        if !ready {
            let mut stderr_buf = String::new();
            if let Some(mut child) = session.server_child.take() {
                if early_status.is_none() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut stderr_buf);
                }
            }
            let stderr_trimmed = stderr_buf.trim();
            let detail = if stderr_trimmed.is_empty() {
                String::new()
            } else {
                format!("\nSTDERR:\n{stderr_trimmed}")
            };
            if let Some(status) = early_status {
                return Err(format!(
                    "E2 GDB server '{}' exited early ({status}) before listening on 127.0.0.1:{port}{detail}",
                    server_argv[0]
                ));
            }
            return Err(format!(
                "timed out after 5s waiting for E2 GDB server '{}' to listen on 127.0.0.1:{port}{detail}",
                server_argv[0]
            ));
        }

        Ok(session)
    }

    fn target(&self) -> &str {
        &self.target
    }
}

impl Drop for E2GdbSession {
    fn drop(&mut self) {
        if let Some(ref mut child) = self.server_child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run_e2_gdb_backend(cfg: &RunnerConfig, elf_bytes: &[u8]) -> Result<i32, String> {
    validate_for_arch(elf_bytes, Architecture::Rh850)?;
    let session = E2GdbSession::connect_or_spawn(cfg)?;
    run_gdb_backend_for_target(
        cfg,
        elf_bytes,
        Architecture::Rh850,
        session.target(),
        "e2-gdb",
    )
}

fn run_external_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    arch: Architecture,
) -> Result<i32, String> {
    let Some(template) = cfg.sim_cmd.as_deref() else {
        return Err(
            "--backend external requires --sim-cmd <TEMPLATE> or RUSTAUTO_SIM_CMD".to_string(),
        );
    };
    let ext_cfg = ExternalSimConfig {
        template: template.to_string(),
        cpu: resolve_target_cpu(arch, cfg.cpu.as_deref()).to_string(),
        halt_symbol: cfg.halt_symbol.clone(),
        timeout_ms: cfg.timeout_ms,
    };
    run_elf_external(&cfg.elf_path, elf_bytes, arch, &ext_cfg)
}

fn validate_backend_for_arch(
    arch: Architecture,
    backend: Option<RunnerBackend>,
) -> Result<(), String> {
    match (arch, backend) {
        (Architecture::TriCore, Some(RunnerBackend::RenesasIss | RunnerBackend::E2Gdb)) => Err(
            "backends 'renesas-iss' and 'e2-gdb' are only supported for RH850 ELF32 images (use --backend qemu, gdb, or external for TriCore)"
                .to_string(),
        ),
        _ => Ok(()),
    }
}

fn reject_simulator_backend_for_flash(backend: Option<RunnerBackend>) -> Result<(), String> {
    let Some(backend) = backend else {
        return Ok(());
    };
    match backend {
        RunnerBackend::Qemu => Err(
            "--flash is not supported with --backend qemu; use --flasher gdb-load with --gdb-target \
             or --flasher external with --flash-cmd"
                .to_string(),
        ),
        RunnerBackend::RenesasIss => Err(
            "--flash is not supported with --backend renesas-iss (simulator-only); use --backend e2-gdb, \
             --flasher gdb-load with --gdb-target, or --flasher external with --flash-cmd"
                .to_string(),
        ),
        RunnerBackend::Gdb | RunnerBackend::External | RunnerBackend::E2Gdb => Ok(()),
    }
}

fn select_flasher(cfg: &RunnerConfig) -> Result<FlasherBackend, String> {
    reject_simulator_backend_for_flash(cfg.backend)?;
    match cfg.flasher {
        Some(f) => Ok(f),
        None => match cfg.backend {
            Some(RunnerBackend::Gdb | RunnerBackend::E2Gdb) => Ok(FlasherBackend::GdbLoad),
            Some(RunnerBackend::External) => Ok(FlasherBackend::External),
            Some(RunnerBackend::Qemu | RunnerBackend::RenesasIss) => {
                unreachable!("simulator backends rejected before flasher selection")
            }
            None if cfg.flash_cmd.is_some() => Ok(FlasherBackend::External),
            None if cfg.gdb_target.is_some() => Ok(FlasherBackend::GdbLoad),
            None => Err(
                "--flash requires --flasher gdb-load (with --gdb-target / RUSTAUTO_GDB_TARGET) \
                 or --flasher external (with --flash-cmd / RUSTAUTO_FLASH_CMD)"
                    .to_string(),
            ),
        },
    }
}

fn run_flash_backend(
    cfg: &RunnerConfig,
    elf_bytes: &[u8],
    arch: Architecture,
) -> Result<i32, String> {
    reject_simulator_backend_for_flash(cfg.backend)?;

    let report = validate_elf_for_flash(
        elf_bytes,
        arch,
        &FlashValidationOptions {
            allow_confirmed_ucb: cfg.allow_confirmed_ucb,
        },
    )?;

    let flasher = select_flasher(cfg)?;

    match flasher {
        FlasherBackend::GdbLoad => {
            let (target, _e2_session) = if cfg.backend == Some(RunnerBackend::E2Gdb) {
                let session = E2GdbSession::connect_or_spawn(cfg)?;
                let target = session.target().to_string();
                (target, Some(session))
            } else {
                let Some(target) = cfg.gdb_target.as_deref() else {
                    return Err(
                        "--flash --flasher gdb-load requires --gdb-target <HOST:PORT> or RUSTAUTO_GDB_TARGET"
                            .to_string(),
                    );
                };
                (target.to_string(), None)
            };
            let gdb_cfg = GdbConfig {
                target: target.clone(),
                gdb_bin: cfg.gdb_bin.clone(),
                mode: cfg.gdb_mode,
                probe: cfg.gdb_probe,
                halt_symbol: cfg.halt_symbol.clone(),
                timeout_ms: cfg.timeout_ms,
                capture_rtt: false,
                stream_rtt: false,
                stdin_data: Vec::new(),
                flash: true,
                no_load: false,
                rtt_entry_symbol: None,
                rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
            };
            let run_report =
                run_elf_gdb_with_stream(&cfg.elf_path, elf_bytes, arch, &gdb_cfg, None)?;
            if cfg.gdb_mode == GdbMode::Batch {
                if run_report.flash_verified_sections == 0 {
                    return Err(format!(
                        "GDB flash verification confirmed 0 sections for {} on {}",
                        cfg.elf_path.display(),
                        target
                    ));
                }
                println!(
                    "[rustauto-runner] {} (flash=gdb-load, target={}, entry=0x{:08x}, flash_segs={}, bmhd={}, opbt={}): verified",
                    cfg.elf_path.display(),
                    target,
                    run_report.entry,
                    report.flash_load_segments,
                    report.bmhd_blocks_verified,
                    report.opbt_verified,
                );
            }
            Ok(EXIT_OK)
        }
        FlasherBackend::External => {
            let Some(template) = cfg.flash_cmd.as_deref() else {
                return Err(
                    "--flash --flasher external requires --flash-cmd <TEMPLATE> or RUSTAUTO_FLASH_CMD"
                        .to_string(),
                );
            };
            let ext_cfg = ExternalFlashConfig {
                template: template.to_string(),
                cpu: resolve_target_cpu(arch, cfg.cpu.as_deref()).to_string(),
                halt_symbol: cfg.halt_symbol.clone(),
                timeout_ms: cfg.timeout_ms,
            };
            run_elf_flash_external(&cfg.elf_path, elf_bytes, arch, &ext_cfg)
        }
    }
}

fn run(cfg: &RunnerConfig) -> Result<i32, String> {
    if cfg.no_load && cfg.flash {
        return Err("--attach / --no-load cannot be combined with --flash".to_string());
    }

    let elf_bytes = fs::read(&cfg.elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", cfg.elf_path.display()))?;
    let (hdr, _) = parse_elf32(&elf_bytes)?;

    let arch = match hdr.e_machine {
        EM_TRICORE => Architecture::TriCore,
        EM_V800 => Architecture::Rh850,
        other => {
            return Err(format!(
                "unsupported ELF32 e_machine={other} in {} (expected TriCore={} or RH850={})",
                cfg.elf_path.display(),
                EM_TRICORE,
                EM_V800
            ));
        }
    };

    validate_for_arch(&elf_bytes, arch)?;
    validate_backend_for_arch(arch, cfg.backend)?;

    if cfg.flash {
        return run_flash_backend(cfg, &elf_bytes, arch);
    }

    let backend = match (arch, cfg.backend) {
        (Architecture::TriCore, None) | (Architecture::Rh850, None) => RunnerBackend::Qemu,
        (Architecture::TriCore, Some(RunnerBackend::RenesasIss | RunnerBackend::E2Gdb)) => {
            unreachable!("RH850-only backends rejected by validate_backend_for_arch")
        }
        (_, Some(b)) => b,
    };

    if cfg.no_load && !matches!(backend, RunnerBackend::Gdb | RunnerBackend::E2Gdb) {
        return Err(
            "--attach / --no-load is only supported with --backend gdb or --backend e2-gdb"
                .to_string(),
        );
    }

    match backend {
        RunnerBackend::Qemu => run_qemu_backend(cfg, &elf_bytes, arch, hdr.e_entry),
        RunnerBackend::Gdb => run_gdb_backend(cfg, &elf_bytes, arch),
        RunnerBackend::External => run_external_backend(cfg, &elf_bytes, arch),
        RunnerBackend::RenesasIss => run_renesas_iss_backend(cfg, &elf_bytes, hdr.e_entry),
        RunnerBackend::E2Gdb => run_e2_gdb_backend(cfg, &elf_bytes),
    }
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let env_backend = env::var("RUSTAUTO_RUNNER_BACKEND").ok();
    let env_gdb = env::var("RUSTAUTO_GDB").ok();
    let env_gdb_port = env::var("RUSTAUTO_GDB_PORT").ok();
    let env_gdb_target = env::var("RUSTAUTO_GDB_TARGET").ok();
    let env_gdb_bin = env::var("RUSTAUTO_GDB_BIN").ok();
    let env_rtt_entry_symbol = env::var("RUSTAUTO_RTT_ENTRY_SYMBOL").ok();
    let env_gdb_poll_ms = env::var("RUSTAUTO_GDB_POLL_MS").ok();
    let env_gdb_probe = env::var("RUSTAUTO_GDB_PROBE").ok();
    let env_sim_cmd = env::var("RUSTAUTO_SIM_CMD").ok();
    let env_flasher = env::var("RUSTAUTO_FLASHER").ok();
    let env_flash_cmd = env::var("RUSTAUTO_FLASH_CMD").ok();
    let env_machine = env::var("RUSTAUTO_QEMU_MACHINE").ok();
    let env_cpu = env::var("RUSTAUTO_QEMU_CPU").ok();
    let env_smp = env::var("RUSTAUTO_QEMU_SMP").ok();
    let env_timeout_ms = env::var("RUSTAUTO_QEMU_TIMEOUT_MS").ok();
    let env_quiet = env::var("RUSTAUTO_QEMU_QUIET").ok();

    let env_vars = RunnerEnv {
        backend: env_backend.as_deref(),
        gdb: env_gdb.as_deref(),
        gdb_port: env_gdb_port.as_deref(),
        gdb_target: env_gdb_target.as_deref(),
        gdb_bin: env_gdb_bin.as_deref(),
        rtt_entry_symbol: env_rtt_entry_symbol.as_deref(),
        gdb_poll_ms: env_gdb_poll_ms.as_deref(),
        gdb_probe: env_gdb_probe.as_deref(),
        sim_cmd: env_sim_cmd.as_deref(),
        flasher: env_flasher.as_deref(),
        flash_cmd: env_flash_cmd.as_deref(),
        machine: env_machine.as_deref(),
        cpu: env_cpu.as_deref(),
        smp: env_smp.as_deref(),
        timeout_ms: env_timeout_ms.as_deref(),
        quiet: env_quiet.as_deref(),
    };

    match parse_args_with_env(&raw_args, env_vars) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Version) => {
            println!("rustauto-runner {}", env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Run(cfg)) => match run(&cfg) {
            Ok(code) => process::exit(code),
            Err(err) => {
                eprintln!("ERROR: {err}");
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

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn parses_standard_and_gdb_variants() {
        let out = parse_args_with_env(&s(&["app.elf"]), RunnerEnv::default()).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        let out =
            parse_args_with_env(&s(&["app.elf", "--gdb", "2345"]), RunnerEnv::default()).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(2345),
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        let out = parse_args_with_env(&s(&["--gdb", "app.elf"]), RunnerEnv::default()).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(DEFAULT_GDB_PORT),
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        let out =
            parse_args_with_env(&s(&["app.elf", "--gdb=3333"]), RunnerEnv::default()).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(3333),
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        for flag in ["-q", "--quiet", "--no-console"] {
            let out = parse_args_with_env(&s(&[flag, "app.elf"]), RunnerEnv::default()).unwrap();
            assert_eq!(
                out,
                ParseOutcome::Run(Box::new(RunnerConfig {
                    elf_path: PathBuf::from("app.elf"),
                    backend: None,
                    machine: None,
                    cpu: None,
                    smp: 1,
                    timeout_ms: DEFAULT_TIMEOUT_MS,
                    halt_symbol: "_halt".to_string(),
                    gdb_port: None,
                    gdb_target: None,
                    gdb_bin: None,
                    gdb_mode: GdbMode::Batch,
                    gdb_probe: GdbProbe::OpenOcd,
                    gdb_stream: false,
                    rtt_entry_symbol: None,
                    gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                    sim_cmd: None,
                    flash: false,
                    no_load: false,
                    flasher: None,
                    flash_cmd: None,
                    allow_confirmed_ucb: false,
                    quiet: true,
                }))
            );
        }
    }

    #[test]
    fn parses_env_overrides() {
        let out = parse_args_with_env(
            &s(&["app.elf"]),
            RunnerEnv {
                gdb: Some("1"),
                gdb_port: Some("4444"),
                machine: Some("tc49x_board"),
                cpu: Some("tc27x"),
                timeout_ms: Some("2500"),
                quiet: Some("1"),
                ..RunnerEnv::default()
            },
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: Some("tc49x_board".to_string()),
                cpu: Some("tc27x".to_string()),
                smp: 1,
                timeout_ms: 2500,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(4444),
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: true,
            }))
        );

        let out = parse_args_with_env(
            &s(&["app.elf"]),
            RunnerEnv {
                gdb: Some("0"),
                quiet: Some("false"),
                ..RunnerEnv::default()
            },
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        let out = parse_args_with_env(
            &s(&["app.elf"]),
            RunnerEnv {
                gdb: Some("5555"),
                ..RunnerEnv::default()
            },
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: None,
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(5555),
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );
    }

    #[test]
    fn parses_backend_gdb_external_and_machine_flags() {
        let out = parse_args_with_env(
            &s(&[
                "--backend",
                "gdb",
                "--gdb-target",
                "localhost:2331",
                "--gdb-bin",
                "/usr/bin/gdb-multiarch",
                "--gdb-mode",
                "interactive",
                "--gdb-stream",
                "rh850.elf",
            ]),
            RunnerEnv::default(),
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("rh850.elf"),
                backend: Some(RunnerBackend::Gdb),
                machine: None,
                cpu: None,
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
                gdb_target: Some("localhost:2331".to_string()),
                gdb_bin: Some("/usr/bin/gdb-multiarch".to_string()),
                gdb_mode: GdbMode::Interactive,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: true,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: None,
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );

        let out = parse_args_with_env(
            &s(&["app.elf", "--machine", "custom_board", "--cpu", "tc49x"]),
            RunnerEnv {
                backend: Some("external"),
                sim_cmd: Some("tsim --cpu={cpu} {elf}"),
                ..RunnerEnv::default()
            },
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(Box::new(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                backend: Some(RunnerBackend::External),
                machine: Some("custom_board".to_string()),
                cpu: Some("tc49x".to_string()),
                smp: 1,
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
                gdb_target: None,
                gdb_bin: None,
                gdb_mode: GdbMode::Batch,
                gdb_probe: GdbProbe::OpenOcd,
                gdb_stream: false,
                rtt_entry_symbol: None,
                gdb_poll_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
                sim_cmd: Some("tsim --cpu={cpu} {elf}".to_string()),
                flash: false,
                no_load: false,
                flasher: None,
                flash_cmd: None,
                allow_confirmed_ucb: false,
                quiet: false,
            }))
        );
    }

    #[test]
    fn rejects_invalid_ports_backends_and_missing_elf() {
        assert!(parse_args_with_env(&s(&[]), RunnerEnv::default()).is_err());
        assert!(parse_args_with_env(&s(&["app.elf", "--gdb=0"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(&s(&["app.elf", "--gdb=70000"]), RunnerEnv::default()).is_err()
        );
        assert!(parse_args_with_env(&s(&["app.elf", "--bogus"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(&s(&["app.elf", "--backend=nope"]), RunnerEnv::default()).is_err()
        );
        assert!(
            parse_args_with_env(&s(&["app.elf", "--gdb-mode=bogus"]), RunnerEnv::default())
                .is_err()
        );
        assert!(
            parse_args_with_env(&s(&["app.elf", "--machine", ""]), RunnerEnv::default()).is_err()
        );
        assert!(parse_args_with_env(&s(&["app.elf", "--quiet=1"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(
                &s(&["app.elf"]),
                RunnerEnv {
                    quiet: Some("maybe"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf", "--gdb-target", "127.0.0.1:2331\nquit"]),
                RunnerEnv::default(),
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf", "--gdb-target", "|sh -c id"]),
                RunnerEnv::default(),
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf"]),
                RunnerEnv {
                    gdb_target: Some("127.0.0.1:2331\rquit"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf", "--symbol", "_halt\nquit"]),
                RunnerEnv::default(),
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf", "--symbol", "*0xfe000000"]),
                RunnerEnv::default(),
            )
            .is_err()
        );
    }

    #[test]
    fn rh850_diagnostic_points_to_backends_hil_and_bsp_templates() {
        let msg = format_rh850_diagnostic(std::path::Path::new("target/app.elf"));
        assert!(msg.contains("QEMU_RH850"));
        assert!(msg.contains("RUSTAUTO_QEMU_RH850_BIN"));
        assert!(msg.contains("--backend gdb"));
        assert!(msg.contains("--gdb-target"));
        assert!(msg.contains("--backend external"));
        assert!(msg.contains("--sim-cmd"));
        assert!(msg.contains("RUSTAUTO_RUNNER_BACKEND"));
        assert!(msg.contains("RUSTAUTO_GDB_TARGET"));
        assert!(msg.contains("RUSTAUTO_SIM_CMD"));
        assert!(msg.contains("scripts/hil-u2b24e.py"));
        assert!(msg.contains("bsp/rh850-u2x/debug.cmm"));
        assert!(msg.contains("bsp/rh850-u2x/.gdbinit"));
        assert!(msg.contains("bsp/rh850-u2x/launch.json"));
    }

    #[test]
    fn parses_flash_flags_and_keeps_ram_only_default() {
        // Setting RUSTAUTO_FLASHER / RUSTAUTO_FLASH_CMD alone must never enable flash mode.
        let ParseOutcome::Run(default_cfg) = parse_args_with_env(
            &s(&["app.elf"]),
            RunnerEnv {
                flasher: Some("external"),
                flash_cmd: Some("rfp-cli -file {elf}"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert!(!default_cfg.flash);
        assert_eq!(default_cfg.flasher, Some(FlasherBackend::External));
        assert_eq!(
            default_cfg.flash_cmd.as_deref(),
            Some("rfp-cli -file {elf}")
        );
        assert!(!default_cfg.allow_confirmed_ucb);

        // Explicit --flash with --flasher gdb-load
        let ParseOutcome::Run(gdb_flash) = parse_args_with_env(
            &s(&[
                "--backend",
                "gdb",
                "--flash",
                "--flasher",
                "gdb-load",
                "--gdb-target",
                "localhost:2331",
                "--allow-confirmed-ucb",
                "ecu.elf",
            ]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert!(gdb_flash.flash);
        assert_eq!(gdb_flash.flasher, Some(FlasherBackend::GdbLoad));
        assert!(gdb_flash.allow_confirmed_ucb);

        // Invalid flasher rejected
        assert!(
            parse_args_with_env(
                &s(&["--flash", "--flasher=bogus", "ecu.elf"]),
                RunnerEnv::default()
            )
            .is_err()
        );
        assert!(parse_args_with_env(&s(&["--flash=1", "ecu.elf"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(
                &s(&["--flash", "--flash-cmd", "   ", "ecu.elf"]),
                RunnerEnv::default()
            )
            .is_err()
        );
    }

    #[test]
    fn parses_rtt_entry_symbol_and_gdb_poll_ms_flags_and_env() {
        let ParseOutcome::Run(cfg) = parse_args_with_env(
            &s(&[
                "--backend",
                "gdb",
                "--gdb-stream",
                "--rtt-entry-symbol",
                "app_main",
                "--gdb-poll-ms",
                "25",
                "ecu.elf",
            ]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cfg.rtt_entry_symbol.as_deref(), Some("app_main"));
        assert_eq!(cfg.gdb_poll_ms, 25);

        let ParseOutcome::Run(env_cfg) = parse_args_with_env(
            &s(&["ecu.elf"]),
            RunnerEnv {
                rtt_entry_symbol: Some("custom_entry"),
                gdb_poll_ms: Some("15"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(env_cfg.rtt_entry_symbol.as_deref(), Some("custom_entry"));
        assert_eq!(env_cfg.gdb_poll_ms, 15);

        assert!(
            parse_args_with_env(
                &s(&["--rtt-entry-symbol", "bad\nquit", "ecu.elf"]),
                RunnerEnv::default()
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(&s(&["--gdb-poll-ms", "0", "ecu.elf"]), RunnerEnv::default())
                .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["ecu.elf"]),
                RunnerEnv {
                    gdb_poll_ms: Some("0"),
                    ..RunnerEnv::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn flash_defaults_to_60s_timeout_and_respects_explicit_override() {
        // Non-flash runs keep the 5000 ms default timeout
        let ParseOutcome::Run(non_flash) =
            parse_args_with_env(&s(&["app.elf"]), RunnerEnv::default()).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(non_flash.timeout_ms, DEFAULT_TIMEOUT_MS);

        // --flash defaults to 60000 ms when no explicit timeout is given
        let ParseOutcome::Run(flash_default) =
            parse_args_with_env(&s(&["--flash", "ecu.elf"]), RunnerEnv::default()).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(flash_default.timeout_ms, DEFAULT_FLASH_TIMEOUT_MS);
        assert_eq!(flash_default.timeout_ms, 60_000);

        // Explicit --timeout-ms overrides the flash default regardless of flag order
        let ParseOutcome::Run(flash_override_after) = parse_args_with_env(
            &s(&["--flash", "--timeout-ms", "15000", "ecu.elf"]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(flash_override_after.timeout_ms, 15_000);

        let ParseOutcome::Run(flash_override_before) = parse_args_with_env(
            &s(&["--timeout-ms", "90000", "--flash", "ecu.elf"]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(flash_override_before.timeout_ms, 90_000);

        // Explicit env timeout also overrides the flash default
        let ParseOutcome::Run(flash_env_override) = parse_args_with_env(
            &s(&["--flash", "ecu.elf"]),
            RunnerEnv {
                timeout_ms: Some("45000"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(flash_env_override.timeout_ms, 45_000);
    }

    #[test]
    fn parses_gdb_probe_flag_and_env_var() {
        // Default is OpenOCD
        let ParseOutcome::Run(default_cfg) =
            parse_args_with_env(&s(&["app.elf"]), RunnerEnv::default()).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(default_cfg.gdb_probe, GdbProbe::OpenOcd);

        // Env var RUSTAUTO_GDB_PROBE sets default
        let ParseOutcome::Run(env_cfg) = parse_args_with_env(
            &s(&["--flash", "ecu.elf"]),
            RunnerEnv {
                gdb_probe: Some("jlink"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(env_cfg.gdb_probe, GdbProbe::JLink);

        // CLI --gdb-probe overrides env var
        let ParseOutcome::Run(cli_cfg) = parse_args_with_env(
            &s(&["--flash", "--gdb-probe", "generic", "ecu.elf"]),
            RunnerEnv {
                gdb_probe: Some("jlink"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli_cfg.gdb_probe, GdbProbe::Generic);

        // Invalid probe rejected from CLI and env
        assert!(
            parse_args_with_env(&s(&["--gdb-probe=bogus", "ecu.elf"]), RunnerEnv::default())
                .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["ecu.elf"]),
                RunnerEnv {
                    gdb_probe: Some("bogus"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );
    }

    #[test]
    fn parses_renesas_iss_and_e2_gdb_presets_and_diagnostic_mentions_them() {
        let ParseOutcome::Run(iss_cfg) = parse_args_with_env(
            &s(&[
                "--backend",
                "renesas-iss",
                "--cpu",
                "rh850g4mh",
                "rh850.elf",
            ]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(iss_cfg.backend, Some(RunnerBackend::RenesasIss));
        assert_eq!(iss_cfg.cpu.as_deref(), Some("rh850g4mh"));

        let ParseOutcome::Run(e2_cfg) = parse_args_with_env(
            &s(&["--backend", "e2-gdb", "rh850.elf"]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(e2_cfg.backend, Some(RunnerBackend::E2Gdb));

        // Aliases via env var also work
        let ParseOutcome::Run(env_iss) = parse_args_with_env(
            &s(&["rh850.elf"]),
            RunnerEnv {
                backend: Some("iss"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(env_iss.backend, Some(RunnerBackend::RenesasIss));

        let ParseOutcome::Run(env_e2) = parse_args_with_env(
            &s(&["rh850.elf"]),
            RunnerEnv {
                backend: Some("e2"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(env_e2.backend, Some(RunnerBackend::E2Gdb));

        let msg = format_rh850_diagnostic(std::path::Path::new("target/app.elf"));
        assert!(msg.contains("--backend renesas-iss"), "{msg}");
        assert!(msg.contains("--backend e2-gdb"), "{msg}");
        assert!(msg.contains("RUSTAUTO_RENESAS_ISS_BIN"), "{msg}");
        assert!(msg.contains("RUSTAUTO_E2_SERVER_BIN"), "{msg}");
    }

    #[test]
    fn validates_backend_for_arch_and_rejects_simulator_backends_in_flash_mode() {
        // RH850-only backends are rejected for TriCore before flash or run dispatch.
        for backend in [RunnerBackend::RenesasIss, RunnerBackend::E2Gdb] {
            let err = validate_backend_for_arch(Architecture::TriCore, Some(backend)).unwrap_err();
            assert!(err.contains("RH850"), "{err}");
            assert!(validate_backend_for_arch(Architecture::Rh850, Some(backend)).is_ok());
        }
        for backend in [
            None,
            Some(RunnerBackend::Qemu),
            Some(RunnerBackend::Gdb),
            Some(RunnerBackend::External),
        ] {
            assert!(validate_backend_for_arch(Architecture::TriCore, backend).is_ok());
        }

        // Simulator backends are rejected in flash mode even when ambient flash env vars are set.
        for sim_backend in ["qemu", "renesas-iss"] {
            let ParseOutcome::Run(cfg) = parse_args_with_env(
                &s(&["--backend", sim_backend, "--flash", "ecu.elf"]),
                RunnerEnv {
                    flasher: Some("external"),
                    flash_cmd: Some("rfp-cli -file {elf}"),
                    gdb_target: Some("localhost:2331"),
                    ..RunnerEnv::default()
                },
            )
            .unwrap() else {
                panic!("expected Run");
            };
            let err = select_flasher(&cfg).unwrap_err();
            assert!(
                err.contains("--flash is not supported"),
                "expected flash rejection for {sim_backend}, got: {err}"
            );
            assert!(err.contains(sim_backend), "{err}");
        }

        // Explicit --backend e2-gdb selects GdbLoad and is not overridden by ambient flash_cmd.
        let ParseOutcome::Run(e2_cfg) = parse_args_with_env(
            &s(&["--backend", "e2-gdb", "--flash", "rh850.elf"]),
            RunnerEnv {
                flash_cmd: Some("rfp-cli -file {elf}"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(select_flasher(&e2_cfg).unwrap(), FlasherBackend::GdbLoad);

        // Explicit --backend external selects External and is not overridden by ambient gdb_target.
        let ParseOutcome::Run(ext_cfg) = parse_args_with_env(
            &s(&["--backend", "external", "--flash", "rh850.elf"]),
            RunnerEnv {
                gdb_target: Some("localhost:2331"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(select_flasher(&ext_cfg).unwrap(), FlasherBackend::External);

        // When no backend is set, ambient flash_cmd / gdb_target still determine the flasher.
        let ParseOutcome::Run(ambient_cmd_cfg) = parse_args_with_env(
            &s(&["--flash", "rh850.elf"]),
            RunnerEnv {
                flash_cmd: Some("rfp-cli -file {elf}"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            select_flasher(&ambient_cmd_cfg).unwrap(),
            FlasherBackend::External
        );

        let ParseOutcome::Run(ambient_gdb_cfg) = parse_args_with_env(
            &s(&["--flash", "rh850.elf"]),
            RunnerEnv {
                gdb_target: Some("localhost:2331"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            select_flasher(&ambient_gdb_cfg).unwrap(),
            FlasherBackend::GdbLoad
        );
    }

    #[test]
    fn parses_attach_and_no_load_flags_and_rejects_flash_or_non_gdb_backends() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
        use rustauto_targets::temp_fs::{PrivateTempDir, write_private_file};

        for flag in ["--attach", "--no-load"] {
            let ParseOutcome::Run(cfg) = parse_args_with_env(
                &s(&[
                    "--backend",
                    "gdb",
                    "--gdb-target",
                    "localhost:2331",
                    flag,
                    "ecu.elf",
                ]),
                RunnerEnv::default(),
            )
            .unwrap() else {
                panic!("expected Run for {flag}");
            };
            assert!(cfg.no_load, "expected no_load=true for {flag}");
            assert!(!cfg.flash);
        }

        // Inline values are rejected for boolean flags.
        assert!(parse_args_with_env(&s(&["--attach=1", "ecu.elf"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(&s(&["--no-load=true", "ecu.elf"]), RunnerEnv::default()).is_err()
        );

        // --attach / --no-load combined with --flash is rejected by run().
        let ParseOutcome::Run(flash_attach) = parse_args_with_env(
            &s(&[
                "--backend",
                "gdb",
                "--gdb-target",
                "localhost:2331",
                "--flash",
                "--attach",
                "ecu.elf",
            ]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        let err = run(&flash_attach).unwrap_err();
        assert!(
            err.contains("--attach") && err.contains("--flash"),
            "unexpected error: {err}"
        );

        // Create a valid minimal TriCore ELF and verify non-GDB backends reject --attach/--no-load.
        let temp_dir = PrivateTempDir::new("rustauto-runner-attach-test").unwrap();
        let elf_path = temp_dir.path().join("tc.elf");
        let code = [0x00u8, 0x90, 0x00, 0x00];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder
            .entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        write_private_file(&elf_path, &builder.build()).unwrap();
        let elf_str = elf_path.display().to_string();

        for args in [
            vec!["--attach", &elf_str],
            vec!["--backend", "qemu", "--no-load", &elf_str],
            vec![
                "--backend",
                "external",
                "--sim-cmd",
                "true {elf}",
                "--attach",
                &elf_str,
            ],
        ] {
            let ParseOutcome::Run(cfg) =
                parse_args_with_env(&s(&args), RunnerEnv::default()).unwrap()
            else {
                panic!("expected Run");
            };
            let err = run(&cfg).unwrap_err();
            assert!(
                err.contains("--attach / --no-load is only supported with --backend gdb"),
                "unexpected error for {args:?}: {err}"
            );
        }
    }

    #[test]
    fn parses_smp_flag_and_env_and_rejects_invalid() {
        let ParseOutcome::Run(default_cfg) =
            parse_args_with_env(&s(&["app.elf"]), RunnerEnv::default()).unwrap()
        else {
            panic!("expected Run");
        };
        assert_eq!(default_cfg.smp, 1);

        let ParseOutcome::Run(cli_cfg) = parse_args_with_env(
            &s(&["--smp", "2", "--gdb", "app.elf"]),
            RunnerEnv::default(),
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cli_cfg.smp, 2);
        assert_eq!(cli_cfg.gdb_port, Some(DEFAULT_GDB_PORT));

        let ParseOutcome::Run(env_cfg) = parse_args_with_env(
            &s(&["app.elf"]),
            RunnerEnv {
                smp: Some("4"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(env_cfg.smp, 4);

        let ParseOutcome::Run(override_cfg) = parse_args_with_env(
            &s(&["--smp=6", "app.elf"]),
            RunnerEnv {
                smp: Some("4"),
                ..RunnerEnv::default()
            },
        )
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(override_cfg.smp, 6);

        assert!(parse_args_with_env(&s(&["--smp", "0", "app.elf"]), RunnerEnv::default()).is_err());
        assert!(parse_args_with_env(&s(&["--smp", "7", "app.elf"]), RunnerEnv::default()).is_err());
        assert!(parse_args_with_env(&s(&["--smp=abc", "app.elf"]), RunnerEnv::default()).is_err());
        assert!(
            parse_args_with_env(
                &s(&["app.elf"]),
                RunnerEnv {
                    smp: Some("0"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf"]),
                RunnerEnv {
                    smp: Some("7"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );
        assert!(
            parse_args_with_env(
                &s(&["app.elf"]),
                RunnerEnv {
                    smp: Some("not-a-number"),
                    ..RunnerEnv::default()
                },
            )
            .is_err()
        );

        let err = run_qemu_backend(&cli_cfg, &[], Architecture::TriCore, 0x8000_0000).unwrap_err();
        assert!(
            err.contains("single-core") && err.contains("--smp 2"),
            "unexpected error: {err}"
        );

        let rh_err = run_qemu_backend(&cli_cfg, &[], Architecture::Rh850, 0x0000_1000).unwrap_err();
        assert!(
            rh_err.contains("RH850 QEMU")
                && rh_err.contains("single-core")
                && rh_err.contains("--smp 2"),
            "unexpected RH850 SMP error: {rh_err}"
        );
    }

    #[test]
    fn resolves_arch_aware_defaults_and_rh850_cpu_mapping() {
        assert_eq!(
            resolve_qemu_machine(Architecture::TriCore, None),
            DEFAULT_TRICORE_MACHINE
        );
        assert_eq!(
            resolve_qemu_machine(Architecture::Rh850, None),
            DEFAULT_RH850_MACHINE
        );
        assert_eq!(
            resolve_qemu_machine(Architecture::Rh850, Some("rh850-custom")),
            "rh850-custom"
        );

        assert_eq!(
            resolve_qemu_cpu(Architecture::TriCore, None),
            DEFAULT_TRICORE_CPU
        );
        assert_eq!(
            resolve_qemu_cpu(Architecture::TriCore, Some("tc49x")),
            "tc49x"
        );
        assert_eq!(
            resolve_qemu_cpu(Architecture::Rh850, None),
            DEFAULT_RH850_CPU
        );
        for rustauto_cpu in ["rh850g4mh", "rh850g4mh-fxu", "rh850g3m", "rh850g3kh"] {
            assert_eq!(
                resolve_qemu_cpu(Architecture::Rh850, Some(rustauto_cpu)),
                DEFAULT_RH850_CPU
            );
        }
        assert_eq!(
            resolve_qemu_cpu(Architecture::Rh850, Some("g4mh2")),
            "g4mh2"
        );

        assert_eq!(
            resolve_target_cpu(Architecture::TriCore, None),
            DEFAULT_TRICORE_CPU
        );
        assert_eq!(
            resolve_target_cpu(Architecture::Rh850, None),
            DEFAULT_RH850_TARGET_CPU
        );
        assert_eq!(
            resolve_target_cpu(Architecture::Rh850, Some("rh850g3m")),
            "rh850g3m"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rh850_qemu_dispatch_runs_mock_batch_gdb_and_missing_binary_diagnostic() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SymbolSpec};
        use rustauto_targets::temp_fs::{PrivateTempDir, write_private_file};
        use std::os::unix::fs::PermissionsExt;

        const MODE_ENV: &str = "TEST_RH850_MAIN_MODE";
        if let Ok(mode) = env::var(MODE_ENV) {
            let elf_path = env::var("TEST_RH850_MAIN_ELF").unwrap();
            match mode.as_str() {
                "batch" => {
                    let ParseOutcome::Run(cfg) = parse_args_with_env(
                        &s(&["--cpu", "rh850g4mh", &elf_path]),
                        RunnerEnv::default(),
                    )
                    .unwrap() else {
                        panic!("expected Run");
                    };
                    let code = run(&cfg).expect("RH850 QEMU batch run should succeed");
                    assert_eq!(code, EXIT_OK);
                }
                "gdb" => {
                    let ParseOutcome::Run(cfg) = parse_args_with_env(
                        &s(&["--backend", "qemu", "--gdb", "1234", &elf_path]),
                        RunnerEnv::default(),
                    )
                    .unwrap() else {
                        panic!("expected Run");
                    };
                    let code = run(&cfg).expect("RH850 QEMU gdb run should succeed");
                    assert_eq!(code, EXIT_OK);
                }
                "missing" => {
                    let ParseOutcome::Run(cfg) =
                        parse_args_with_env(&s(&[&elf_path]), RunnerEnv::default()).unwrap()
                    else {
                        panic!("expected Run");
                    };
                    let err = run(&cfg).unwrap_err();
                    assert!(err.contains("QEMU_RH850"), "{err}");
                    assert!(err.contains("RUSTAUTO_QEMU_RH850_BIN"), "{err}");
                    assert!(err.contains("renesas-iss"), "{err}");
                    assert!(err.contains("e2-gdb"), "{err}");
                }
                other => panic!("unexpected mode: {other}"),
            }
            return;
        }

        let temp_dir = PrivateTempDir::new("rustauto-runner-rh850-main").unwrap();
        let elf_path = temp_dir.path().join("rh850_demo.elf");
        let code = [0x00u8, 0x00, 0x00, 0x00];
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
        builder
            .entry(0x0000_1000)
            .flags(0x0030_1501)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_1000, &code))
            .add_symbol(SymbolSpec::func("_halt", 0x0000_1004, 4, 1));
        write_private_file(&elf_path, &builder.build()).unwrap();

        let mock_bin = temp_dir.path().join("qemu-system-rh850");
        let mock_script = r#"#!/usr/bin/env python3
import sys

args = sys.argv[1:]
assert "-M" in args and args[args.index("-M") + 1] == "rh850-u2b", args
assert "-cpu" in args and args[args.index("-cpu") + 1] == "g4mh2", args
if "-gdb" in args:
    assert args[args.index("-gdb") + 1] == "tcp::1234", args
    assert "-S" in args, args
    sys.exit(0)
log_path = args[args.index("-D") + 1]
with open(log_path, "w", encoding="utf-8") as lf:
    lf.write("pc=0x00001004 psw=0x00000020\n")
    lf.write("r8 =0x00000000 r9 =0x00000000 r10=0x0000006c r11=0x00000000\n")
"#;
        write_private_file(&mock_bin, mock_script.as_bytes()).unwrap();
        let mut perms = fs::metadata(&mock_bin).unwrap().permissions();
        perms.set_mode(0o700);
        fs::set_permissions(&mock_bin, perms).unwrap();

        let exe = env::current_exe().unwrap();

        // 1. Batch execution prints r10 and halt PC summary
        let batch_out = process::Command::new(&exe)
            .arg("--exact")
            .arg("tests::rh850_qemu_dispatch_runs_mock_batch_gdb_and_missing_binary_diagnostic")
            .arg("--nocapture")
            .env(MODE_ENV, "batch")
            .env("TEST_RH850_MAIN_ELF", &elf_path)
            .env("QEMU_RH850", &mock_bin)
            .output()
            .unwrap();
        let batch_stdout = String::from_utf8_lossy(&batch_out.stdout);
        assert!(
            batch_out.status.success(),
            "batch child failed:\nstdout:\n{batch_stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&batch_out.stderr)
        );
        assert!(
            batch_stdout.contains("machine=rh850-u2b")
                && batch_stdout.contains("cpu=g4mh2")
                && batch_stdout.contains("_halt=0x00001004")
                && batch_stdout.contains("r10 = 108 (0x0000006c)"),
            "unexpected batch stdout:\n{batch_stdout}"
        );

        // 2. GDB stub mode prints Starting and Attach banners
        let gdb_out = process::Command::new(&exe)
            .arg("--exact")
            .arg("tests::rh850_qemu_dispatch_runs_mock_batch_gdb_and_missing_binary_diagnostic")
            .arg("--nocapture")
            .env(MODE_ENV, "gdb")
            .env("TEST_RH850_MAIN_ELF", &elf_path)
            .env("RUSTAUTO_QEMU_RH850_BIN", &mock_bin)
            .env_remove("QEMU_RH850")
            .output()
            .unwrap();
        let gdb_stderr = String::from_utf8_lossy(&gdb_out.stderr);
        assert!(
            gdb_out.status.success(),
            "gdb child failed:\nstdout:\n{}\nstderr:\n{gdb_stderr}",
            String::from_utf8_lossy(&gdb_out.stdout)
        );
        assert!(
            gdb_stderr.contains("[rustauto-runner] Starting ")
                && gdb_stderr.contains("[rustauto-runner] Attach with:")
                && gdb_stderr.contains("tcp::1234"),
            "unexpected gdb stderr:\n{gdb_stderr}"
        );

        // 3. Missing qemu-system-rh850 returns actionable setup + fallback diagnostic
        let empty_dir = temp_dir.path().join("empty");
        fs::create_dir_all(&empty_dir).unwrap();
        let missing_out = process::Command::new(&exe)
            .arg("--exact")
            .arg("tests::rh850_qemu_dispatch_runs_mock_batch_gdb_and_missing_binary_diagnostic")
            .arg("--nocapture")
            .env(MODE_ENV, "missing")
            .env("TEST_RH850_MAIN_ELF", &elf_path)
            .env("PATH", &empty_dir)
            .env("HOME", &empty_dir)
            .env_remove("QEMU_RH850")
            .env_remove("RUSTAUTO_QEMU_RH850_BIN")
            .output()
            .unwrap();
        assert!(
            missing_out.status.success(),
            "missing child failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&missing_out.stdout),
            String::from_utf8_lossy(&missing_out.stderr)
        );
    }
}
