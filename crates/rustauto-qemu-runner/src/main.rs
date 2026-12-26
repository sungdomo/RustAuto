use rustauto_elf::{EM_TRICORE, EM_V800, find_symbol_value_elf32, parse_elf32, validate_for_arch};
use rustauto_qemu_runner::{
    DEFAULT_GDB_PORT, DEFAULT_TRICORE_CPU, run_tricore_elf_gdb, run_tricore_elf_smoke_at,
};
use rustauto_targets::Architecture;
use rustauto_targets::cli::{ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

const DEFAULT_TIMEOUT_MS: u64 = 5000;
const DEFAULT_HALT_SYMBOL: &str = "_halt";

#[derive(Debug, Clone, PartialEq, Eq)]
struct RunnerConfig {
    elf_path: PathBuf,
    cpu: String,
    timeout_ms: u64,
    halt_symbol: String,
    gdb_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(RunnerConfig),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: rustauto-runner [OPTIONS] <ELF_PATH>
       cargo +rustauto run --target <TARGET> [-- [OPTIONS]]

RustAuto Cargo runner and QEMU/GDB launcher for TriCore and RH850 ELF32 images.

Options:
  --gdb [PORT]         Start QEMU paused for remote GDB attachment (-gdb tcp::<PORT> -S).
                       Defaults to port {DEFAULT_GDB_PORT} when PORT is omitted.
                       Also enabled via RUSTAUTO_GDB=1 (or RUSTAUTO_GDB=<PORT>).
  --cpu <CPU>          QEMU TriCore CPU model (default: {DEFAULT_TRICORE_CPU}, or RUSTAUTO_QEMU_CPU).
  --timeout-ms <MS>    Batch run timeout in milliseconds (default: {DEFAULT_TIMEOUT_MS},
                       or RUSTAUTO_QEMU_TIMEOUT_MS). Ignored in --gdb mode.
  --symbol <NAME>      Halt symbol name to inspect d2 at (default: {DEFAULT_HALT_SYMBOL}).
  -h, --help           Show this help message and exit.
  -V, --version        Show version information and exit.

Environment:
  RUSTAUTO_GDB             Set to 1/true/yes (port {DEFAULT_GDB_PORT}) or a TCP port number.
  RUSTAUTO_GDB_PORT        Override default GDB TCP port when RUSTAUTO_GDB is enabled.
  RUSTAUTO_QEMU_BIN        Override qemu-system-tricore executable path.
  RUSTAUTO_QEMU_CPU        Default QEMU TriCore CPU model.
  RUSTAUTO_QEMU_TIMEOUT_MS Default batch run timeout in milliseconds."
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

fn parse_args_with_env(
    args: &[String],
    env_gdb: Option<&str>,
    env_gdb_port: Option<&str>,
    env_cpu: Option<&str>,
    env_timeout_ms: Option<&str>,
) -> Result<ParseOutcome, String> {
    let mut cpu = env_cpu
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_TRICORE_CPU)
        .to_string();
    let mut timeout_ms = match env_timeout_ms.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => raw.parse::<u64>().map_err(|_| {
            format!("invalid RUSTAUTO_QEMU_TIMEOUT_MS '{raw}' (expected positive integer)")
        })?,
        None => DEFAULT_TIMEOUT_MS,
    };
    let mut halt_symbol = DEFAULT_HALT_SYMBOL.to_string();
    let mut gdb_port = parse_gdb_env(env_gdb, env_gdb_port)?;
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
                name: "--gdb",
                inline_value,
            } => {
                gdb_port = match inline_value {
                    Some(val) => Some(parse_port(val, "--gdb")?),
                    None => Some(
                        env_gdb_port
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|p| parse_port(p, "RUSTAUTO_GDB_PORT"))
                            .transpose()?
                            .unwrap_or(DEFAULT_GDB_PORT),
                    ),
                };
            }
            ArgToken::Flag {
                name: "--cpu",
                inline_value,
            } => {
                let val = parser.take_value("--cpu", inline_value, Some("<CPU>"))?;
                if val.trim().is_empty() {
                    return Err("--cpu must not be empty".to_string());
                }
                cpu = val.to_string();
            }
            ArgToken::Flag {
                name: "--timeout-ms",
                inline_value,
            } => {
                let val = parser.take_value("--timeout-ms", inline_value, Some("<MS>"))?;
                timeout_ms = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout-ms '{val}' (expected integer > 0)"))?;
                if timeout_ms == 0 {
                    return Err("--timeout-ms must be greater than 0".to_string());
                }
            }
            ArgToken::Flag {
                name: "--symbol",
                inline_value,
            } => {
                let val = parser.take_value("--symbol", inline_value, Some("<SYMBOL>"))?;
                if val.trim().is_empty() {
                    return Err("--symbol must not be empty".to_string());
                }
                halt_symbol = val.to_string();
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

    Ok(ParseOutcome::Run(RunnerConfig {
        elf_path,
        cpu,
        timeout_ms,
        halt_symbol,
        gdb_port,
    }))
}

fn format_rh850_diagnostic(elf_path: &std::path::Path) -> String {
    format!(
        "RH850 ELF32 ({}) cannot be executed locally because upstream QEMU does not ship an RH850 CPU emulator.\n\
         Run on physical RH850/U2x silicon instead using:\n\
         - HIL runner (GDB probe / E2 / J-Link or dry-run):\n\
             python3 scripts/hil-u2b24e.py --elf {} --backend gdb --gdb-target localhost:2331\n\
             python3 scripts/hil-u2b24e.py --elf {} --backend dry-run\n\
         - BSP debugger templates under bsp/rh850-u2x/:\n\
             bsp/rh850-u2x/debug.cmm (Lauterbach TRACE32)\n\
             bsp/rh850-u2x/.gdbinit (GDB remote target)\n\
             bsp/rh850-u2x/launch.json (VS Code)",
        elf_path.display(),
        elf_path.display(),
        elf_path.display(),
    )
}

fn run(cfg: &RunnerConfig) -> Result<(), String> {
    let elf_bytes = fs::read(&cfg.elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", cfg.elf_path.display()))?;
    let (hdr, _) = parse_elf32(&elf_bytes)?;

    match hdr.e_machine {
        EM_TRICORE => {
            validate_for_arch(&elf_bytes, Architecture::TriCore)?;
            if let Some(port) = cfg.gdb_port {
                let status = run_tricore_elf_gdb(&cfg.elf_path, &cfg.cpu, port)?;
                if !status.success() {
                    return Err(format!("qemu-system-tricore exited with {status}"));
                }
                return Ok(());
            }

            let stop_pc = find_symbol_value_elf32(&elf_bytes, &cfg.halt_symbol).unwrap_or_default();

            let res = run_tricore_elf_smoke_at(&elf_bytes, &cfg.cpu, stop_pc, cfg.timeout_ms)?;
            let entry_status = if res.pc_visited_entry { "ok" } else { "missed" };

            match (stop_pc, res.d2_value) {
                (Some(halt_pc), Some(d2)) => {
                    println!(
                        "[rustauto-runner] {} (cpu={}, entry=0x{:08x} [{}], {}=0x{:08x}): d2 = {} (0x{:08x})",
                        cfg.elf_path.display(),
                        cfg.cpu,
                        hdr.e_entry,
                        entry_status,
                        cfg.halt_symbol,
                        halt_pc,
                        d2,
                        d2,
                    );
                    Ok(())
                }
                (Some(halt_pc), None) => Err(format!(
                    "QEMU timed out after {}ms before reaching {} (0x{:08x}); entry=0x{:08x} [{}]. \
                     Try --timeout-ms or --gdb to inspect execution.",
                    cfg.timeout_ms, cfg.halt_symbol, halt_pc, hdr.e_entry, entry_status
                )),
                (None, Some(d2)) => {
                    println!(
                        "[rustauto-runner] {} (cpu={}, entry=0x{:08x} [{}], {} not found): d2 = {} (0x{:08x})",
                        cfg.elf_path.display(),
                        cfg.cpu,
                        hdr.e_entry,
                        entry_status,
                        cfg.halt_symbol,
                        d2,
                        d2,
                    );
                    Ok(())
                }
                (None, None) => Err(format!(
                    "QEMU produced no TriCore register trace for {} (entry=0x{:08x} [{}])",
                    cfg.elf_path.display(),
                    hdr.e_entry,
                    entry_status
                )),
            }
        }
        EM_V800 => {
            validate_for_arch(&elf_bytes, Architecture::Rh850)?;
            Err(format_rh850_diagnostic(&cfg.elf_path))
        }
        other => Err(format!(
            "unsupported ELF32 e_machine={other} in {} (expected TriCore={} or RH850={})",
            cfg.elf_path.display(),
            EM_TRICORE,
            EM_V800
        )),
    }
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let env_gdb = env::var("RUSTAUTO_GDB").ok();
    let env_gdb_port = env::var("RUSTAUTO_GDB_PORT").ok();
    let env_cpu = env::var("RUSTAUTO_QEMU_CPU").ok();
    let env_timeout_ms = env::var("RUSTAUTO_QEMU_TIMEOUT_MS").ok();

    match parse_args_with_env(
        &raw_args,
        env_gdb.as_deref(),
        env_gdb_port.as_deref(),
        env_cpu.as_deref(),
        env_timeout_ms.as_deref(),
    ) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Version) => {
            println!("rustauto-runner {}", env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Run(cfg)) => {
            if let Err(err) = run(&cfg) {
                eprintln!("ERROR: {err}");
                process::exit(EXIT_ERROR);
            }
            process::exit(EXIT_OK);
        }
        Err(err) => {
            eprintln!("ERROR: {err}");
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
        let out = parse_args_with_env(&s(&["app.elf"]), None, None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
            })
        );

        let out =
            parse_args_with_env(&s(&["app.elf", "--gdb", "2345"]), None, None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(2345),
            })
        );

        let out = parse_args_with_env(&s(&["--gdb", "app.elf"]), None, None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(DEFAULT_GDB_PORT),
            })
        );

        let out =
            parse_args_with_env(&s(&["app.elf", "--gdb=3333"]), None, None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(3333),
            })
        );
    }

    #[test]
    fn parses_env_overrides() {
        let out = parse_args_with_env(
            &s(&["app.elf"]),
            Some("1"),
            Some("4444"),
            Some("tc27x"),
            Some("2500"),
        )
        .unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc27x".to_string(),
                timeout_ms: 2500,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(4444),
            })
        );

        let out = parse_args_with_env(&s(&["app.elf"]), Some("0"), None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: None,
            })
        );

        let out = parse_args_with_env(&s(&["app.elf"]), Some("5555"), None, None, None).unwrap();
        assert_eq!(
            out,
            ParseOutcome::Run(RunnerConfig {
                elf_path: PathBuf::from("app.elf"),
                cpu: "tc37x".to_string(),
                timeout_ms: DEFAULT_TIMEOUT_MS,
                halt_symbol: "_halt".to_string(),
                gdb_port: Some(5555),
            })
        );
    }

    #[test]
    fn rejects_invalid_ports_and_missing_elf() {
        assert!(parse_args_with_env(&s(&[]), None, None, None, None).is_err());
        assert!(parse_args_with_env(&s(&["app.elf", "--gdb=0"]), None, None, None, None).is_err());
        assert!(
            parse_args_with_env(&s(&["app.elf", "--gdb=70000"]), None, None, None, None).is_err()
        );
        assert!(parse_args_with_env(&s(&["app.elf", "--bogus"]), None, None, None, None).is_err());
    }

    #[test]
    fn rh850_diagnostic_points_to_hil_and_bsp_templates() {
        let msg = format_rh850_diagnostic(std::path::Path::new("target/app.elf"));
        assert!(msg.contains("scripts/hil-u2b24e.py"));
        assert!(msg.contains("bsp/rh850-u2x/debug.cmm"));
        assert!(msg.contains("bsp/rh850-u2x/.gdbinit"));
        assert!(msg.contains("bsp/rh850-u2x/launch.json"));
    }
}
