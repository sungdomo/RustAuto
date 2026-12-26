use rustauto_targets::cli::{ArgParser, ArgToken};
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub const DEFAULT_TARGET: &str = "tricore-tc162-unknown-none-eabi";
pub const DEFAULT_MIN_MCDC: f64 = 100.0;
pub const DEFAULT_HALT_SYMBOL: &str = "_halt";
pub const DEFAULT_BUF_SYMBOL: &str = "g_prof_buf";
pub const DEFAULT_HIL_MAILBOX_ADDR: u32 = 0x7003_0000;

/// Canonical TC4D9XP RAM windows `[lo, hi)` matching `scripts/elf32_util.py`.
pub const TC4D9_PSPR0_RANGE: (u32, u32) = (0x7010_0000, 0x7011_0000);
pub const TC4D9_DSPR0_RANGE: (u32, u32) = (0x7001_0000, 0x7003_8000);
const TC4D9_RAM_WINDOWS: [(u32, u32); 2] = [TC4D9_PSPR0_RANGE, TC4D9_DSPR0_RANGE];
const WINIDEA_MAILBOX_SIZE: u32 = 16;

/// LLVM Raw Profile v10 32-bit magic (`0xff 'l' 'p' 'r' 'o' 'f' 'R' 0x81`).
pub const PROF_RAW_MAGIC_32: u64 = ((255u64) << 56)
    | ((b'l' as u64) << 48)
    | ((b'p' as u64) << 40)
    | ((b'r' as u64) << 32)
    | ((b'o' as u64) << 24)
    | ((b'f' as u64) << 16)
    | ((b'R' as u64) << 8)
    | 129u64;

pub const PROF_RAW_VERSION: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerKind {
    Qemu,
    WinIdea,
    None,
}

impl RunnerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::WinIdea => "winidea",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WinIdeaConfig {
    pub workspace: String,
    pub winidea_bin: String,
    pub host: String,
    pub port: u16,
    pub mailbox_addr: u32,
    pub timeout_ms: u32,
    pub launch: bool,
    pub reboot_flash: bool,
}

impl Default for WinIdeaConfig {
    fn default() -> Self {
        Self {
            workspace: String::from("~/Documents/RustAuto.xjrf"),
            winidea_bin: String::from("/snap/bin/winidea"),
            host: String::from("127.0.0.1"),
            port: 5315,
            mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
            timeout_ms: 5000,
            launch: true,
            reboot_flash: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThresholdConfig {
    pub min_mcdc: f64,
    pub min_branch: Option<f64>,
    pub min_line: Option<f64>,
}

impl Default for ThresholdConfig {
    fn default() -> Self {
        Self {
            min_mcdc: DEFAULT_MIN_MCDC,
            min_branch: None,
            min_line: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CliConfig {
    pub manifest_path: Option<PathBuf>,
    pub bin: Option<String>,
    pub target: String,
    pub features: Vec<String>,
    pub no_default_features: bool,
    pub release: bool,
    pub elf: Option<PathBuf>,
    pub profraw: Option<PathBuf>,
    pub reassemble_chunks: Vec<PathBuf>,
    pub runner: RunnerKind,
    pub qemu_bin: String,
    pub qemu_cpu: String,
    pub halt_symbol: String,
    pub buf_symbol: String,
    pub toolchain_dir: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub thresholds: ThresholdConfig,
    pub json_stdout: bool,
    pub json_out: Option<PathBuf>,
    pub ignore_filename_regex: Vec<String>,
    pub winidea: WinIdeaConfig,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            manifest_path: None,
            bin: None,
            target: DEFAULT_TARGET.to_string(),
            features: Vec::new(),
            no_default_features: false,
            release: false,
            elf: None,
            profraw: None,
            reassemble_chunks: Vec::new(),
            runner: RunnerKind::Qemu,
            qemu_bin: String::from("qemu-system-tricore"),
            qemu_cpu: String::from("tc37x"),
            halt_symbol: DEFAULT_HALT_SYMBOL.to_string(),
            buf_symbol: DEFAULT_BUF_SYMBOL.to_string(),
            toolchain_dir: None,
            out_dir: PathBuf::from("target/rustauto-cov"),
            thresholds: ThresholdConfig::default(),
            json_stdout: false,
            json_out: None,
            ignore_filename_regex: Vec::new(),
            winidea: WinIdeaConfig::default(),
        }
    }
}

pub fn usage_text() -> &'static str {
    "Usage: cargo-rustauto-cov [OPTIONS]\n\
     \n\
     Build Options:\n\
       --manifest-path <Cargo.toml>   Path to Cargo.toml of #![no_std] crate\n\
       --bin <name>                   Binary target to build\n\
       --target <triple>              Target triple (default: tricore-tc162-unknown-none-eabi)\n\
       --features <list>              Comma-separated Cargo features\n\
       --no-default-features          Disable default Cargo features\n\
       --release                      Build in release profile (still keeps -C opt-level=0 for MC/DC)\n\
       --toolchain-dir <dir>          Path to staged RustAuto toolchain (default: auto-detect)\n\
     \n\
     Execution / Input Options:\n\
       --elf <path>                   Use prebuilt instrumented ELF instead of invoking Cargo\n\
       --profraw <path>               Use existing .profraw file instead of running target\n\
       --reassemble-chunks <path>...  Reassemble chunk files (or directory) into .profraw\n\
       --runner <qemu|winidea|none>   Target execution backend (default: qemu)\n\
       --build-only                   Alias for --runner none (build & verify ELF sections only)\n\
       --qemu-bin <path>              QEMU binary (default: qemu-system-tricore)\n\
       --qemu-cpu <cpu>               QEMU CPU model (default: tc37x)\n\
       --halt-symbol <sym>            Halt breakpoint symbol (default: _halt)\n\
       --buf-symbol <sym>             Profile buffer symbol (default: g_prof_buf)\n\
     \n\
     winIDEA HIL Options:\n\
       --workspace <path>             winIDEA .xjrf workspace path\n\
       --winidea <path>               winIDEA executable path\n\
       --host <ip>                    winIDEA host (default: 127.0.0.1)\n\
       --port <port>                  winIDEA port (default: 5315)\n\
       --mailbox-addr <hex>           HIL mailbox address (default: 0x70030000)\n\
       --timeout-ms <ms>              HIL execution timeout (default: 5000)\n\
       --no-launch                    Do not launch winIDEA if not listening\n\
       --reboot-flash                 Reset and run target after HIL capture\n\
     \n\
     Coverage & Report Options:\n\
       --out-dir <dir>                Output directory for .profraw/.profdata (default: target/rustauto-cov)\n\
       --min-mcdc <pct>               Minimum required MC/DC coverage % (default: 100.0)\n\
       --min-branch <pct>             Optional minimum branch coverage %\n\
       --min-line <pct>               Optional minimum line coverage %\n\
       --json                         Print machine-readable JSON report to stdout\n\
       --json-out <path>              Write machine-readable JSON report to file\n\
       --ignore-filename-regex <re>   Skip files matching regex in llvm-cov report (repeatable)\n\
       -h, --help                     Print this help message\n\
       -V, --version                  Print version information"
}

#[derive(Debug, Clone, PartialEq)]
pub enum CliAction {
    Help,
    Version,
    Run(Box<CliConfig>),
}

fn parse_percentage(s: &str, label: &str) -> Result<f64, String> {
    let v = s
        .parse::<f64>()
        .map_err(|e| format!("invalid {label} '{s}': {e}"))?;
    if !v.is_finite() || !(0.0..=100.0).contains(&v) {
        return Err(format!(
            "invalid {label} '{s}': must be a finite percentage in 0.0..=100.0"
        ));
    }
    Ok(if v == 0.0 { 0.0 } else { v })
}

fn parse_u32_hex_or_dec(s: &str) -> Result<u32, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).map_err(|e| format!("invalid hex value '{s}': {e}"))
    } else {
        s.parse::<u32>()
            .map_err(|e| format!("invalid integer value '{s}': {e}"))
    }
}

pub fn parse_cli_args(raw_args: &[String]) -> Result<CliAction, String> {
    let mut cfg = CliConfig::default();
    let mut args = raw_args;
    // When invoked as `cargo rustauto-cov ...`, Cargo inserts `"rustauto-cov"` as args[0].
    if args.first().map(|s| s.as_str()) == Some("rustauto-cov") {
        args = &args[1..];
    }

    let mut parser = ArgParser::new(args);
    while let Some(token) = parser.next_token() {
        match token {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Version);
            }
            ArgToken::Flag {
                name: "--manifest-path",
                inline_value,
            } => {
                cfg.manifest_path = Some(PathBuf::from(parser.take_value(
                    "--manifest-path",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--bin",
                inline_value,
            } => {
                cfg.bin = Some(parser.take_value("--bin", inline_value, None)?.to_string());
            }
            ArgToken::Flag {
                name: "--target",
                inline_value,
            } => {
                cfg.target = parser
                    .take_value("--target", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--features",
                inline_value,
            } => {
                cfg.features.push(
                    parser
                        .take_value("--features", inline_value, None)?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--no-default-features",
                inline_value,
            } => {
                ArgParser::reject_value("--no-default-features", inline_value)?;
                cfg.no_default_features = true;
            }
            ArgToken::Flag {
                name: "--release",
                inline_value,
            } => {
                ArgParser::reject_value("--release", inline_value)?;
                cfg.release = true;
            }
            ArgToken::Flag {
                name: "--elf",
                inline_value,
            } => {
                cfg.elf = Some(PathBuf::from(parser.take_value(
                    "--elf",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--profraw",
                inline_value,
            } => {
                cfg.profraw = Some(PathBuf::from(parser.take_value(
                    "--profraw",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--reassemble-chunks",
                inline_value,
            } => {
                cfg.reassemble_chunks.push(PathBuf::from(parser.take_value(
                    "--reassemble-chunks",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--runner",
                inline_value,
            } => {
                let v = parser.take_value("--runner", inline_value, None)?;
                cfg.runner = match v {
                    "qemu" => RunnerKind::Qemu,
                    "winidea" => RunnerKind::WinIdea,
                    "none" => RunnerKind::None,
                    other => {
                        return Err(format!(
                            "unknown runner '{other}' (expected qemu, winidea, or none)"
                        ));
                    }
                };
            }
            ArgToken::Flag {
                name: "--build-only",
                inline_value,
            } => {
                ArgParser::reject_value("--build-only", inline_value)?;
                cfg.runner = RunnerKind::None;
            }
            ArgToken::Flag {
                name: "--qemu-bin",
                inline_value,
            } => {
                cfg.qemu_bin = parser
                    .take_value("--qemu-bin", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--qemu-cpu",
                inline_value,
            } => {
                cfg.qemu_cpu = parser
                    .take_value("--qemu-cpu", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--halt-symbol",
                inline_value,
            } => {
                cfg.halt_symbol = parser
                    .take_value("--halt-symbol", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--buf-symbol",
                inline_value,
            } => {
                cfg.buf_symbol = parser
                    .take_value("--buf-symbol", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--toolchain-dir",
                inline_value,
            } => {
                cfg.toolchain_dir = Some(PathBuf::from(parser.take_value(
                    "--toolchain-dir",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--out-dir",
                inline_value,
            } => {
                cfg.out_dir = PathBuf::from(parser.take_value("--out-dir", inline_value, None)?);
            }
            ArgToken::Flag {
                name: "--min-mcdc",
                inline_value,
            } => {
                let v = parser.take_value("--min-mcdc", inline_value, None)?;
                cfg.thresholds.min_mcdc = parse_percentage(v, "--min-mcdc")?;
            }
            ArgToken::Flag {
                name: "--min-branch",
                inline_value,
            } => {
                let v = parser.take_value("--min-branch", inline_value, None)?;
                cfg.thresholds.min_branch = Some(parse_percentage(v, "--min-branch")?);
            }
            ArgToken::Flag {
                name: "--min-line",
                inline_value,
            } => {
                let v = parser.take_value("--min-line", inline_value, None)?;
                cfg.thresholds.min_line = Some(parse_percentage(v, "--min-line")?);
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                cfg.json_stdout = true;
            }
            ArgToken::Flag {
                name: "--json-out",
                inline_value,
            } => {
                cfg.json_out = Some(PathBuf::from(parser.take_value(
                    "--json-out",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--ignore-filename-regex",
                inline_value,
            } => {
                cfg.ignore_filename_regex.push(
                    parser
                        .take_value("--ignore-filename-regex", inline_value, None)?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--workspace",
                inline_value,
            } => {
                cfg.winidea.workspace = parser
                    .take_value("--workspace", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--winidea",
                inline_value,
            } => {
                cfg.winidea.winidea_bin = parser
                    .take_value("--winidea", inline_value, None)?
                    .to_string();
            }
            ArgToken::Flag {
                name: "--host",
                inline_value,
            } => {
                cfg.winidea.host = parser.take_value("--host", inline_value, None)?.to_string();
            }
            ArgToken::Flag {
                name: "--port",
                inline_value,
            } => {
                let v = parser.take_value("--port", inline_value, None)?;
                cfg.winidea.port = v
                    .parse::<u16>()
                    .map_err(|e| format!("invalid --port '{v}': {e}"))?;
            }
            ArgToken::Flag {
                name: "--mailbox-addr",
                inline_value,
            } => {
                let v = parser.take_value("--mailbox-addr", inline_value, None)?;
                cfg.winidea.mailbox_addr = parse_u32_hex_or_dec(v)?;
            }
            ArgToken::Flag {
                name: "--timeout-ms",
                inline_value,
            } => {
                let v = parser.take_value("--timeout-ms", inline_value, None)?;
                cfg.winidea.timeout_ms = v
                    .parse::<u32>()
                    .map_err(|e| format!("invalid --timeout-ms '{v}': {e}"))?;
            }
            ArgToken::Flag {
                name: "--no-launch",
                inline_value,
            } => {
                ArgParser::reject_value("--no-launch", inline_value)?;
                cfg.winidea.launch = false;
            }
            ArgToken::Flag {
                name: "--reboot-flash",
                inline_value,
            } => {
                ArgParser::reject_value("--reboot-flash", inline_value)?;
                cfg.winidea.reboot_flash = true;
            }
            ArgToken::Flag { name, .. } => return Err(format!("unrecognized argument: {name}")),
            ArgToken::Positional(other) => return Err(format!("unrecognized argument: {other}")),
        }
    }

    Ok(CliAction::Run(Box::new(cfg)))
}

pub fn parse_args(raw_args: &[String]) -> Result<Option<CliConfig>, String> {
    match parse_cli_args(raw_args)? {
        CliAction::Help | CliAction::Version => Ok(None),
        CliAction::Run(cfg) => Ok(Some(*cfg)),
    }
}

#[derive(Debug, Clone)]
pub struct ToolchainPaths {
    pub rustc: PathBuf,
    pub llvm_profdata: PathBuf,
    pub llvm_cov: PathBuf,
    pub llvm_nm: PathBuf,
    pub toolchain_dir: Option<PathBuf>,
}

fn find_tool(toolchain_dir: Option<&Path>, name: &str) -> PathBuf {
    if let Some(dir) = toolchain_dir {
        let candidate = dir.join("bin").join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(name)
}

pub fn discover_toolchain(explicit: Option<&Path>) -> ToolchainPaths {
    let tc_dir = explicit
        .map(PathBuf::from)
        .or_else(|| env::var_os("RUSTAUTO_TOOLCHAIN").map(PathBuf::from))
        .or_else(|| {
            let local = PathBuf::from("build/toolchain");
            if local.join("bin/rustc").is_file() {
                Some(local)
            } else {
                None
            }
        });

    let tc_ref = tc_dir.as_deref();
    ToolchainPaths {
        rustc: find_tool(tc_ref, "rustc"),
        llvm_profdata: find_tool(tc_ref, "llvm-profdata"),
        llvm_cov: find_tool(tc_ref, "llvm-cov"),
        llvm_nm: find_tool(tc_ref, "llvm-nm"),
        toolchain_dir: tc_dir,
    }
}

/// Extract `"executable":"..."` from a `cargo build --message-format=json` output stream.
pub fn extract_cargo_executable_from_json(stdout: &str) -> Option<PathBuf> {
    let mut last_exec: Option<PathBuf> = None;
    for line in stdout.lines() {
        if !line.contains("\"compiler-artifact\"") {
            continue;
        }
        let Ok(val) = parse_json(line) else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        if obj.get("reason").and_then(JsonValue::as_str) != Some("compiler-artifact") {
            continue;
        }
        if let Some(exec) = obj.get("executable").and_then(JsonValue::as_str)
            && !exec.is_empty()
        {
            last_exec = Some(PathBuf::from(exec));
        }
    }
    last_exec
}

/// Parse `rustflags = [...]` under `[target.<triple>]` from a `.cargo/config.toml` string
/// so invoking `cargo build` with `RUSTFLAGS` does not discard project linker scripts.
pub fn parse_target_rustflags_from_config(config_toml: &str, target: &str) -> Vec<String> {
    let header_plain = format!("[target.{target}]");
    let header_quoted = format!("[target.\"{target}\"]");
    let mut in_section = false;
    let mut in_array = false;
    let mut flags = Vec::new();

    for raw_line in config_toml.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && !in_array {
            in_section = line == header_plain || line == header_quoted;
            continue;
        }
        if !in_section {
            continue;
        }
        let scan_str = if !in_array {
            if let Some(rest) = line.strip_prefix("rustflags") {
                let rest = rest.trim_start();
                if let Some(after_eq) = rest.strip_prefix('=') {
                    let after_eq = after_eq.trim_start();
                    if let Some(after_br) = after_eq.strip_prefix('[') {
                        in_array = true;
                        after_br
                    } else {
                        continue;
                    }
                } else {
                    continue;
                }
            } else {
                continue;
            }
        } else {
            line
        };

        let bytes = scan_str.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b']' => {
                    in_array = false;
                    break;
                }
                b'"' => {
                    i += 1;
                    let mut val = String::new();
                    while i < bytes.len() && bytes[i] != b'"' {
                        if bytes[i] == b'\\' && i + 1 < bytes.len() {
                            i += 1;
                        }
                        val.push(bytes[i] as char);
                        i += 1;
                    }
                    flags.push(val);
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }

    flags
}

/// Build the target Cargo crate with the stabilized `-C instrument-coverage=mcdc` flag
/// and zero `-Z` flags.
pub fn build_cargo_mcdc(cfg: &CliConfig, tc: &ToolchainPaths) -> Result<PathBuf, String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(&cargo);
    cmd.args(["build", "--message-format=json", "--target", &cfg.target]);
    if let Some(mp) = &cfg.manifest_path {
        cmd.arg("--manifest-path").arg(mp);
    }
    if let Some(bin) = &cfg.bin {
        cmd.arg("--bin").arg(bin);
    }
    if cfg.no_default_features {
        cmd.arg("--no-default-features");
    }
    for feat in &cfg.features {
        cmd.arg("--features").arg(feat);
    }
    if cfg.release {
        cmd.arg("--release");
    }

    // Preserve any target rustflags defined in the project's `.cargo/config.toml`
    // because setting `RUSTFLAGS` in the environment overrides Cargo config rustflags.
    let project_dir = cfg
        .manifest_path
        .as_deref()
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let config_path = project_dir.join(".cargo").join("config.toml");
    let mut flag_parts: Vec<String> = Vec::new();
    if let Ok(config_txt) = fs::read_to_string(&config_path) {
        flag_parts.extend(parse_target_rustflags_from_config(&config_txt, &cfg.target));
    }
    if let Ok(existing_flags) = env::var("RUSTFLAGS")
        && !existing_flags.trim().is_empty()
    {
        flag_parts.push(existing_flags);
    }
    // Inject stabilized MC/DC instrumentation flags with ZERO unstable `-Z` flags.
    flag_parts.push("-C instrument-coverage=mcdc -C opt-level=0 -g".to_string());
    cmd.env("RUSTFLAGS", flag_parts.join(" "));
    if tc.rustc.is_file() {
        cmd.env("RUSTC", &tc.rustc);
    }

    let output = cmd
        .output()
        .map_err(|e| format!("failed to spawn cargo build: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(format!("cargo build failed ({}):\n{stderr}", output.status));
    }

    extract_cargo_executable_from_json(&stdout).ok_or_else(|| {
        format!(
            "cargo build succeeded but produced no executable artifact for target {}\nstderr:\n{stderr}",
            cfg.target
        )
    })
}

/// Pure-Rust ELF32 symbol lookup over `.symtab` + `.strtab`.
pub fn find_elf32_symbol(bytes: &[u8], target_name: &str) -> Result<u32, String> {
    rustauto_elf::find_symbol_value_elf32(bytes, target_name)?
        .ok_or_else(|| format!("symbol '{target_name}' not found in ELF32 symtab"))
}

/// List all section names in an ELF32 binary.
pub fn list_elf32_sections(bytes: &[u8]) -> Result<Vec<String>, String> {
    let (hdr, _) = rustauto_elf::parse_elf32(bytes)?;
    let sections = rustauto_elf::parse_elf32_sections(bytes, &hdr)?;
    let shstrndx = hdr.e_shstrndx as usize;
    if shstrndx == 0 || shstrndx >= sections.len() {
        return Err("ELF has no valid section header string table".to_string());
    }
    let shstr_off = sections[shstrndx].sh_offset as usize;
    let shstr_size = sections[shstrndx].sh_size as usize;
    shstr_off
        .checked_add(shstr_size)
        .and_then(|end| bytes.get(shstr_off..end))
        .ok_or_else(|| "shstrtab out of bounds".to_string())?;

    Ok(sections.into_iter().map(|sh| sh.name).collect())
}

pub fn lookup_symbol_with_fallback(elf: &Path, sym: &str, llvm_nm: &Path) -> Result<u32, String> {
    let bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    if let Ok(addr) = find_elf32_symbol(&bytes, sym) {
        return Ok(addr);
    }
    let out = Command::new(llvm_nm)
        .arg(elf)
        .output()
        .map_err(|e| format!("symbol '{sym}' not in ELF32 symtab and llvm-nm failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("llvm-nm failed for {}", elf.display()));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 && parts[2] == sym {
            return u32::from_str_radix(parts[0], 16)
                .map_err(|e| format!("invalid address '{}' for {sym}: {e}", parts[0]));
        }
    }
    Err(format!("symbol '{sym}' not found in {}", elf.display()))
}

/// Encode a GDB-RSP packet `$<payload>#<xx>`.
pub fn encode_rsp_packet(payload: &str) -> Vec<u8> {
    let checksum: u8 = payload
        .as_bytes()
        .iter()
        .fold(0u8, |acc, &b| acc.wrapping_add(b));
    format!("${payload}#{checksum:02x}").into_bytes()
}

/// Decode TriCore register `d2` (little-endian u32 at hex offset 16..24 of GDB `g` reply).
pub fn decode_tricore_d2(regs_hex: &str) -> Result<u32, String> {
    if regs_hex.len() < 24 {
        return Err(format!(
            "GDB register reply too short ({} chars, need >= 24)",
            regs_hex.len()
        ));
    }
    let hex_bytes = decode_hex(&regs_hex[16..24])?;
    Ok(u32::from_le_bytes([
        hex_bytes[0],
        hex_bytes[1],
        hex_bytes[2],
        hex_bytes[3],
    ]))
}

pub fn decode_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd-length hex string ({} bytes)", s.len()));
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let hex_val = |b: u8| -> Result<u8, String> {
        match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            b'A'..=b'F' => Ok(b - b'A' + 10),
            _ => Err(format!("invalid hex digit '{}'", b as char)),
        }
    };
    let mut i = 0;
    while i < bytes.len() {
        let hi = hex_val(bytes[i])?;
        let lo = hex_val(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

const MAX_RSP_SKIP_BYTES: usize = 4096;
const MAX_RSP_PACKET_BYTES: usize = 65_536;

fn parse_hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex digit 0x{b:02x}")),
    }
}

fn recv_rsp_packet(stream: &mut TcpStream) -> Result<String, String> {
    let mut byte = [0u8; 1];
    let mut skipped = 0usize;
    loop {
        let n = stream
            .read(&mut byte)
            .map_err(|e| format!("QEMU GDB-RSP read error: {e}"))?;
        if n == 0 {
            return Err("QEMU GDB-RSP EOF while waiting for '$'".to_string());
        }
        if byte[0] == b'$' {
            break;
        }
        skipped += 1;
        if skipped > MAX_RSP_SKIP_BYTES {
            return Err(format!(
                "QEMU GDB-RSP exceeded maximum {MAX_RSP_SKIP_BYTES} skipped bytes before '$'"
            ));
        }
    }
    let mut payload = Vec::new();
    loop {
        let n = stream
            .read(&mut byte)
            .map_err(|e| format!("QEMU GDB-RSP read error: {e}"))?;
        if n == 0 {
            return Err("QEMU GDB-RSP EOF inside packet".to_string());
        }
        if byte[0] == b'#' {
            let mut csum = [0u8; 2];
            stream
                .read_exact(&mut csum)
                .map_err(|e| format!("QEMU GDB-RSP checksum read error: {e}"))?;
            let expected = match (parse_hex_nibble(csum[0]), parse_hex_nibble(csum[1])) {
                (Ok(hi), Ok(lo)) => (hi << 4) | lo,
                _ => {
                    let _ = stream.write_all(b"-");
                    return Err(format!(
                        "QEMU GDB-RSP invalid checksum hex bytes: {:02x} {:02x}",
                        csum[0], csum[1]
                    ));
                }
            };
            let actual: u8 = payload.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            if actual != expected {
                let _ = stream.write_all(b"-");
                return Err(format!(
                    "QEMU GDB-RSP checksum mismatch: expected #{expected:02x}, computed #{actual:02x}"
                ));
            }
            // Send '+' ACK
            let _ = stream.write_all(b"+");
            return Ok(String::from_utf8_lossy(&payload).into_owned());
        }
        if payload.len() >= MAX_RSP_PACKET_BYTES {
            return Err(format!(
                "QEMU GDB-RSP packet payload exceeded maximum size of {MAX_RSP_PACKET_BYTES} bytes"
            ));
        }
        payload.push(byte[0]);
    }
}

/// Execute the ELF on QEMU `tricore_testboard` via native Rust GDB-RSP and dump
/// `g_prof_buf` of length `$d2` upon hitting `_halt`.
pub fn extract_profile_qemu(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let halt_addr = lookup_symbol_with_fallback(elf, &cfg.halt_symbol, &tc.llvm_nm)?;
    let buf_addr = lookup_symbol_with_fallback(elf, &cfg.buf_symbol, &tc.llvm_nm)?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("failed to allocate ephemeral port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed to inspect local port: {e}"))?
        .port();
    drop(listener);

    let mut child = Command::new(&cfg.qemu_bin)
        .args([
            "-M",
            "tricore_testboard",
            "-cpu",
            &cfg.qemu_cpu,
            "-nographic",
            "-S",
            "-gdb",
            &format!("tcp:127.0.0.1:{port}"),
            "-kernel",
        ])
        .arg(elf)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to spawn {}: {e}", cfg.qemu_bin))?;

    let result = (|| -> Result<usize, String> {
        let mut stream = None;
        for _ in 0..60 {
            if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
                stream = Some(s);
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let mut stream = stream.ok_or("could not connect to QEMU GDB-RSP server")?;
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| format!("failed to set GDB-RSP timeout: {e}"))?;

        stream
            .write_all(&encode_rsp_packet(&format!("Z0,{halt_addr:x},2")))
            .map_err(|e| format!("GDB-RSP send breakpoint failed: {e}"))?;
        let _ = recv_rsp_packet(&mut stream)?;

        stream
            .write_all(&encode_rsp_packet("c"))
            .map_err(|e| format!("GDB-RSP continue failed: {e}"))?;
        let _ = recv_rsp_packet(&mut stream)?;

        stream
            .write_all(&encode_rsp_packet("g"))
            .map_err(|e| format!("GDB-RSP read regs failed: {e}"))?;
        let regs_hex = recv_rsp_packet(&mut stream)?;
        let prof_len = decode_tricore_d2(&regs_hex)? as usize;
        if !(128..=65536).contains(&prof_len) {
            return Err(format!(
                "unexpected profile buffer length in d2={prof_len} (expected 128..=65536)"
            ));
        }

        let mut data = Vec::with_capacity(prof_len);
        let mut off = 0usize;
        while off < prof_len {
            let chunk = (prof_len - off).min(256);
            let addr = buf_addr.wrapping_add(off as u32);
            stream
                .write_all(&encode_rsp_packet(&format!("m{addr:x},{chunk:x}")))
                .map_err(|e| format!("GDB-RSP memory read failed: {e}"))?;
            let resp = recv_rsp_packet(&mut stream)?;
            if resp.starts_with('E') {
                return Err(format!("GDB-RSP memory read error at 0x{addr:08x}: {resp}"));
            }
            data.extend_from_slice(&decode_hex(&resp)?);
            off += chunk;
        }

        let _ = stream.write_all(&encode_rsp_packet("k"));
        if let Some(parent) = out_profraw.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
        }
        fs::write(out_profraw, &data)
            .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
        Ok(data.len())
    })();

    let _ = child.kill();
    let _ = child.wait();
    result
}

fn in_tc4d9_ram(addr: u32, size: u32) -> bool {
    let Some(end) = addr.checked_add(size) else {
        return false;
    };
    TC4D9_RAM_WINDOWS
        .iter()
        .any(|&(lo, hi)| addr >= lo && end <= hi && (size > 0 || addr < hi))
}

fn format_tc4d9_ram_windows() -> String {
    TC4D9_RAM_WINDOWS
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}..0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn check_tc4d9_ram_range(addr: u32, size: u32, label: &str) -> Result<(), String> {
    if !in_tc4d9_ram(addr, size) {
        return Err(format!(
            "refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed TC4D9XP RAM windows: {})",
            format_tc4d9_ram_windows()
        ));
    }
    Ok(())
}

fn validate_winidea_elf32_image(bytes: &[u8]) -> Result<(), String> {
    let (hdr, phdrs) = rustauto_elf::parse_elf32(bytes)?;
    check_tc4d9_ram_range(hdr.e_entry, 1, "ELF entry address")?;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != rustauto_elf::PT_LOAD {
            continue;
        }
        if ph.p_filesz > ph.p_memsz {
            return Err(format!(
                "invalid PT_LOAD segment {idx}: p_filesz (0x{:x}) > p_memsz (0x{:x})",
                ph.p_filesz, ph.p_memsz
            ));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let file_end = ph
            .p_offset
            .checked_add(ph.p_filesz)
            .ok_or_else(|| format!("PT_LOAD segment {idx} file offset overflow"))?;
        if (file_end as usize) > bytes.len() {
            return Err(format!(
                "PT_LOAD segment {idx} exceeds ELF file size: p_offset=0x{:x} p_filesz=0x{:x} elf_len=0x{:x}",
                ph.p_offset,
                ph.p_filesz,
                bytes.len()
            ));
        }
        check_tc4d9_ram_range(ph.p_paddr, ph.p_memsz, &format!("PT_LOAD segment {idx}"))?;
    }

    Ok(())
}

fn validate_winidea_addresses(
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
) -> Result<(), String> {
    check_tc4d9_ram_range(halt_addr, 1, "halt symbol address")?;
    check_tc4d9_ram_range(buf_addr, 1, "profile buffer address")?;
    check_tc4d9_ram_range(mailbox_addr, WINIDEA_MAILBOX_SIZE, "winIDEA mailbox range")?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against allowed TC4D9XP RAM windows
/// and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
) -> Result<(), String> {
    validate_winidea_elf32_image(bytes)?;
    validate_winidea_addresses(halt_addr, buf_addr, mailbox_addr)?;
    Ok(())
}

/// Extract `.profraw` from live AURIX TC4D9XP silicon via winIDEA `isystem.connect`.
pub fn extract_profile_winidea(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    validate_winidea_elf32_image(&elf_bytes)?;

    let halt_addr = lookup_symbol_with_fallback(elf, &cfg.halt_symbol, &tc.llvm_nm)?;
    let buf_addr = lookup_symbol_with_fallback(elf, &cfg.buf_symbol, &tc.llvm_nm)?;
    validate_winidea_addresses(halt_addr, buf_addr, cfg.winidea.mailbox_addr)?;

    let py_script = r#"
import struct, sys, time
from pathlib import Path
import isystem.connect as ic

RAM_WINDOWS = ((0x70100000, 0x70110000), (0x70010000, 0x70038000))
BSS_CHUNK_SIZE = 4096

def check_ram(addr, size, label):
    if addr < 0 or size < 0 or addr + size > 0x100000000:
        raise RuntimeError(f"Refusing out-of-bounds {label}: addr=0x{addr:08x} size=0x{size:x}")
    end = addr + size
    if not any(addr >= lo and end <= hi and (size > 0 or addr < hi) for lo, hi in RAM_WINDOWS):
        allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in RAM_WINDOWS)
        raise RuntimeError(f"Refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed: {allowed})")

elf_path, out_path = Path(sys.argv[1]), Path(sys.argv[2])
host, port = sys.argv[3], int(sys.argv[4])
halt_addr, buf_addr = int(sys.argv[5], 16), int(sys.argv[6], 16)
mbox_addr, timeout_ms = int(sys.argv[7], 16), int(sys.argv[8])
reboot_flash = sys.argv[9] == "1"

data = elf_path.read_bytes()
if len(data) < 52 or data[:4] != b"\x7fELF" or data[4] != 1 or data[5] != 1 or data[6] != 1:
    raise RuntimeError(f"Invalid ELF32 little-endian header in {elf_path}")
e_entry, e_phoff = struct.unpack_from("<II", data, 24)
e_phentsize, e_phnum = struct.unpack_from("<HH", data, 42)
if e_phnum > 0 and e_phentsize < 32:
    raise RuntimeError(f"Invalid ELF32 e_phentsize={e_phentsize}")

check_ram(e_entry, 1, "ELF entry address")
check_ram(halt_addr, 1, "halt symbol address")
check_ram(buf_addr, 1, "profile buffer address")
check_ram(mbox_addr, 16, "winIDEA mailbox range")

load_segments = []
for i in range(e_phnum):
    ph_off = e_phoff + i * e_phentsize
    if ph_off + 32 > len(data):
        raise RuntimeError(f"ELF32 program header {i} out of bounds")
    p_type, p_off, _vaddr, p_paddr, p_filesz, p_memsz = struct.unpack_from("<IIIIII", data, ph_off)
    if p_type != 1:
        continue
    if p_filesz > p_memsz:
        raise RuntimeError(f"Invalid PT_LOAD segment {i}: p_filesz=0x{p_filesz:x} > p_memsz=0x{p_memsz:x}")
    if p_memsz == 0:
        continue
    if p_off + p_filesz > len(data):
        raise RuntimeError(f"PT_LOAD segment {i} exceeds ELF file size")
    check_ram(p_paddr, p_memsz, f"PT_LOAD segment {i}")
    load_segments.append((p_paddr, p_off, p_filesz, p_memsz))

cmgr = ic.ConnectionMgr()
try:
    cmgr.connect(host, port)
    sess = ic.CSessionCtrl(cmgr)
    exec_c = ic.CExecutionController(cmgr)
    data_c = ic.CDataController(cmgr)
    sess.begin_attach()
    exec_c.reset()
    exec_c.waitUntilStopped(5000)

    for p_paddr, p_off, p_filesz, p_memsz in load_segments:
        if p_filesz > 0:
            payload = data[p_off:p_off + p_filesz]
            data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, p_paddr, len(payload), 1, ic.VectorBYTE(payload))
        if p_memsz > p_filesz:
            bss_addr = p_paddr + p_filesz
            remaining = p_memsz - p_filesz
            zero_chunk = bytes(min(remaining, BSS_CHUNK_SIZE))
            while remaining > 0:
                n = min(remaining, BSS_CHUNK_SIZE)
                chunk = zero_chunk if n == len(zero_chunk) else bytes(n)
                data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, bss_addr, n, 1, ic.VectorBYTE(chunk))
                bss_addr += n
                remaining -= n

    data_c.writeMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1, ic.VectorBYTE(bytes(16)))
    data_c.writeRegister(ic.IConnectDebug.fMonitor, "PSW", ic.CValueType(32, 0x00000B80))
    data_c.writeRegister(ic.IConnectDebug.fMonitor, "PC", ic.CValueType(32, e_entry))
    try:
        exec_c.runUntilAddress(0, halt_addr)
        stopped = exec_c.waitUntilStopped(timeout_ms)
    except Exception:
        stopped = False
    if not stopped:
        exec_c.run()
        time.sleep(0.5)
        exec_c.stop()
        exec_c.waitUntilStopped(2000)

    mb = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, mbox_addr, 16, 1))[:16]
    magic, sz, _r, ok = struct.unpack("<IIII", mb)
    if magic != 0xC0DE0010 or ok != 1 or not (128 <= sz <= 65536):
        raise RuntimeError(f"winIDEA mailbox error: magic=0x{magic:08x} sz={sz} ok={ok}")
    check_ram(buf_addr, sz, "profile buffer read")
    raw = bytes(data_c.readMemory(ic.IConnectDebug.fMonitor, 0, buf_addr, sz, 1))[:sz]
    out_path.write_bytes(raw)
    if reboot_flash:
        exec_c.reset()
        exec_c.run()
finally:
    try:
        cmgr.disconnect()
    except Exception:
        pass
"#;

    let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
    let output = Command::new(&python)
        .args([
            "-c",
            py_script,
            elf.to_str().ok_or("invalid elf path")?,
            out_profraw.to_str().ok_or("invalid profraw path")?,
            &cfg.winidea.host,
            &cfg.winidea.port.to_string(),
            &format!("0x{halt_addr:08x}"),
            &format!("0x{buf_addr:08x}"),
            &format!("0x{:08x}", cfg.winidea.mailbox_addr),
            &cfg.winidea.timeout_ms.to_string(),
            if cfg.winidea.reboot_flash { "1" } else { "0" },
        ])
        .output()
        .map_err(|e| format!("failed to run winIDEA HIL python bridge: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "winIDEA extraction failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let meta = fs::metadata(out_profraw)
        .map_err(|e| format!("failed to stat {}: {e}", out_profraw.display()))?;
    Ok(meta.len() as usize)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfRawHeaderInfo {
    pub magic: u64,
    pub version: u64,
    pub num_data: u64,
    pub num_counters: u64,
    pub num_bitmap_bytes: u64,
    pub names_size: u64,
}

/// Validate an LLVM Raw Profile v10 32-bit header.
pub fn validate_profraw_v10_header(bytes: &[u8]) -> Result<ProfRawHeaderInfo, String> {
    if bytes.len() < 128 {
        return Err(format!(
            "profraw payload too small ({} bytes, need >= 128-byte v10 header)",
            bytes.len()
        ));
    }
    let u64_at = |idx: usize| -> u64 {
        let off = idx * 8;
        u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap())
    };
    let magic = u64_at(0);
    let version = u64_at(1);
    if magic != PROF_RAW_MAGIC_32 {
        return Err(format!(
            "invalid LLVM Raw Profile magic: 0x{magic:016x} (expected 0x{PROF_RAW_MAGIC_32:016x})"
        ));
    }
    if version != PROF_RAW_VERSION {
        return Err(format!(
            "unsupported LLVM Raw Profile version: {version} (expected {PROF_RAW_VERSION})"
        ));
    }
    Ok(ProfRawHeaderInfo {
        magic,
        version,
        num_data: u64_at(3),
        num_counters: u64_at(5),
        num_bitmap_bytes: u64_at(7),
        names_size: u64_at(9),
    })
}

/// Reassemble streamed `.profraw` chunks (either explicit chunk file list or a directory
/// of lexically ordered chunk files) into a single validated `.profraw` file.
pub fn reassemble_chunks(inputs: &[PathBuf], out_profraw: &Path) -> Result<usize, String> {
    let mut files = Vec::new();
    for p in inputs {
        if p.is_dir() {
            let mut dir_entries: Vec<PathBuf> = fs::read_dir(p)
                .map_err(|e| format!("failed to read chunk dir {}: {e}", p.display()))?
                .filter_map(|e| e.ok().map(|de| de.path()))
                .filter(|path| path.is_file())
                .collect();
            dir_entries.sort();
            files.extend(dir_entries);
        } else {
            files.push(p.clone());
        }
    }
    if files.is_empty() {
        return Err("no chunk files found to reassemble".to_string());
    }

    let mut combined = Vec::new();
    for f in &files {
        let chunk =
            fs::read(f).map_err(|e| format!("failed to read chunk {}: {e}", f.display()))?;
        combined.extend_from_slice(&chunk);
    }

    validate_profraw_v10_header(&combined)?;
    if let Some(parent) = out_profraw.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(out_profraw, &combined)
        .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
    Ok(combined.len())
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverageSummary {
    pub region_pct: Option<f64>,
    pub function_pct: Option<f64>,
    pub line_pct: Option<f64>,
    pub branch_pct: Option<f64>,
    pub mcdc_pct: f64,
}

/// Parse the `TOTAL` summary row from `llvm-cov report --show-mcdc-summary`.
///
/// Standard LLVM 22 `llvm-cov report --show-mcdc-summary` columns are:
/// `Regions | Missed | Cover | Functions | Missed | Executed | Lines | Missed | Cover | Branches | Missed | Cover | MC/DC Conditions | Missed | Cover`
pub fn parse_llvm_cov_report(report: &str) -> Result<CoverageSummary, String> {
    for line in report.lines() {
        if !line.starts_with("TOTAL") {
            continue;
        }
        let mut pcts: Vec<f64> = Vec::new();
        for tok in line.split_whitespace() {
            if let Some(num_s) = tok.strip_suffix('%') {
                let v = parse_percentage(num_s, "llvm-cov TOTAL percentage")?;
                pcts.push(v);
            }
        }
        if pcts.is_empty() {
            return Err(format!("TOTAL row has no percentages:\n{report}"));
        }
        let mcdc_pct = *pcts.last().unwrap();
        let (region_pct, function_pct, line_pct, branch_pct) = if pcts.len() >= 5 {
            (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), Some(pcts[3]))
        } else if pcts.len() == 4 {
            (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), None)
        } else {
            (None, None, None, None)
        };
        return Ok(CoverageSummary {
            region_pct,
            function_pct,
            line_pct,
            branch_pct,
            mcdc_pct,
        });
    }
    Err(format!(
        "could not find TOTAL summary row in llvm-cov report:\n{report}"
    ))
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThresholdVerdict {
    pub passed: bool,
    pub failures: Vec<String>,
}

fn check_threshold(metric: &str, actual: Option<f64>, threshold: f64, failures: &mut Vec<String>) {
    match actual {
        Some(val) if !(val.is_finite() && threshold.is_finite() && val + 1e-9 >= threshold) => {
            if !val.is_finite() || !threshold.is_finite() {
                failures.push(format!(
                    "{metric} coverage evaluation failed due to non-finite value (actual={val}, threshold={threshold})"
                ));
            } else {
                failures.push(format!(
                    "{metric} coverage {val:.2}% is below required threshold {threshold:.2}%"
                ));
            }
        }
        None if !threshold.is_finite() => {
            failures.push(format!(
                "{metric} coverage unavailable and threshold is non-finite ({threshold})"
            ));
        }
        None => {
            failures.push(format!(
                "{metric} coverage unavailable (required >= {threshold:.2}%)"
            ));
        }
        Some(_) => {}
    }
}

pub fn evaluate_thresholds(
    summary: &CoverageSummary,
    thresholds: &ThresholdConfig,
) -> ThresholdVerdict {
    let mut failures = Vec::new();
    check_threshold(
        "MC/DC",
        Some(summary.mcdc_pct),
        thresholds.min_mcdc,
        &mut failures,
    );
    if let Some(min_br) = thresholds.min_branch {
        check_threshold("Branch", summary.branch_pct, min_br, &mut failures);
    }
    if let Some(min_ln) = thresholds.min_line {
        check_threshold("Line", summary.line_pct, min_ln, &mut failures);
    }
    ThresholdVerdict {
        passed: failures.is_empty(),
        failures,
    }
}

pub fn run_llvm_coverage_pipeline(
    elf: &Path,
    profraw: &Path,
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    let merge = Command::new(&tc.llvm_profdata)
        .args(["merge", "-sparse"])
        .arg(profraw)
        .arg("-o")
        .arg(profdata)
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_profdata.display()))?;
    if !merge.status.success() {
        return Err(format!(
            "llvm-profdata merge failed:\n{}",
            String::from_utf8_lossy(&merge.stderr)
        ));
    }

    let mut rep_cmd = Command::new(&tc.llvm_cov);
    rep_cmd
        .arg("report")
        .arg(elf)
        .arg(format!("-instr-profile={}", profdata.display()))
        .arg("--show-mcdc-summary");
    for re in ignore_filename_regex {
        rep_cmd.arg(format!("--ignore-filename-regex={re}"));
    }
    let rep = rep_cmd
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
    if !rep.status.success() {
        return Err(format!(
            "llvm-cov report failed:\n{}",
            String::from_utf8_lossy(&rep.stderr)
        ));
    }
    let report_text = String::from_utf8_lossy(&rep.stdout).into_owned();
    let summary = parse_llvm_cov_report(&report_text)?;
    Ok((summary, report_text))
}

#[derive(Debug, Clone)]
pub struct CoverageReport {
    pub target: String,
    pub runner: RunnerKind,
    pub elf: PathBuf,
    pub profraw: Option<PathBuf>,
    pub profdata: Option<PathBuf>,
    pub summary: Option<CoverageSummary>,
    pub thresholds: ThresholdConfig,
    pub verdict: ThresholdVerdict,
    pub raw_report: Option<String>,
}

fn fmt_f64(x: f64) -> String {
    if x.is_finite() {
        let normalized = if x == 0.0 { 0.0 } else { x };
        format!("{normalized:.2}")
    } else {
        "null".to_string()
    }
}

fn fmt_opt_f64(v: Option<f64>) -> String {
    match v {
        Some(x) => fmt_f64(x),
        None => "null".to_string(),
    }
}

fn fmt_opt_path(p: Option<&Path>) -> String {
    match p {
        Some(path) => escape_json_string(&path.display().to_string()),
        None => "null".to_string(),
    }
}

pub fn render_json_report(rep: &CoverageReport) -> String {
    let failures_json: Vec<String> = rep
        .verdict
        .failures
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let (mcdc_str, region_str, fn_str, line_str, branch_str) = match &rep.summary {
        Some(s) => (
            fmt_f64(s.mcdc_pct),
            fmt_opt_f64(s.region_pct),
            fmt_opt_f64(s.function_pct),
            fmt_opt_f64(s.line_pct),
            fmt_opt_f64(s.branch_pct),
        ),
        None => (
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
        ),
    };
    let raw_str = match &rep.raw_report {
        Some(r) => escape_json_string(r),
        None => "null".to_string(),
    };

    format!(
        "{{\n\
  \"tool\": \"cargo-rustauto-cov\",\n\
  \"target\": {},\n\
  \"runner\": {},\n\
  \"elf\": {},\n\
  \"profraw\": {},\n\
  \"profdata\": {},\n\
  \"coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"thresholds\": {{\n\
    \"min_mcdc\": {},\n\
    \"min_branch\": {},\n\
    \"min_line\": {}\n\
  }},\n\
  \"passed\": {},\n\
  \"failures\": [{}],\n\
  \"llvm_cov_report\": {}\n\
}}\n",
        escape_json_string(&rep.target),
        escape_json_string(rep.runner.as_str()),
        escape_json_string(&rep.elf.display().to_string()),
        fmt_opt_path(rep.profraw.as_deref()),
        fmt_opt_path(rep.profdata.as_deref()),
        region_str,
        fn_str,
        line_str,
        branch_str,
        mcdc_str,
        fmt_f64(rep.thresholds.min_mcdc),
        fmt_opt_f64(rep.thresholds.min_branch),
        fmt_opt_f64(rep.thresholds.min_line),
        rep.verdict.passed,
        failures_json.join(", "),
        raw_str,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_args_strips_cargo_subcommand_and_parses_flags() {
        let args = svec(&[
            "rustauto-cov",
            "--manifest-path",
            "tests/mcdc/Cargo.toml",
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--no-default-features",
            "--features",
            "streaming",
            "--runner",
            "none",
            "--min-mcdc",
            "95.5",
            "--min-branch",
            "90.0",
            "--json",
            "--json-out",
            "/tmp/cov.json",
        ]);
        let cfg = parse_args(&args).unwrap().unwrap();
        assert_eq!(
            cfg.manifest_path,
            Some(PathBuf::from("tests/mcdc/Cargo.toml"))
        );
        assert_eq!(cfg.target, "rh850-g4mh-unknown-none-eabi");
        assert!(cfg.no_default_features);
        assert_eq!(cfg.features, vec!["streaming"]);
        assert_eq!(cfg.runner, RunnerKind::None);
        assert_eq!(cfg.thresholds.min_mcdc, 95.5);
        assert_eq!(cfg.thresholds.min_branch, Some(90.0));
        assert!(cfg.json_stdout);
        assert_eq!(cfg.json_out, Some(PathBuf::from("/tmp/cov.json")));
    }

    #[test]
    fn parse_cli_args_supports_equals_syntax_help_and_version() {
        assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliAction::Help));
        assert_eq!(
            parse_cli_args(&svec(&["rustauto-cov", "--version"])),
            Ok(CliAction::Version)
        );
        assert_eq!(parse_cli_args(&svec(&["-V"])), Ok(CliAction::Version));

        let args = svec(&[
            "--manifest-path=tests/mcdc/Cargo.toml",
            "--bin=mcdc-runner",
            "--target=tricore-tc162-unknown-none-eabi",
            "--features=streaming",
            "--elf=/tmp/app.elf",
            "--profraw=/tmp/app.profraw",
            "--reassemble-chunks=/tmp/chunks",
            "--runner=winidea",
            "--qemu-bin=/usr/bin/qemu",
            "--qemu-cpu=tc39x",
            "--halt-symbol=my_halt",
            "--buf-symbol=my_buf",
            "--toolchain-dir=/opt/rustauto",
            "--out-dir=/tmp/out",
            "--min-mcdc=98.5",
            "--min-branch=91.0",
            "--min-line=92.0",
            "--json-out=/tmp/report.json",
            "--ignore-filename-regex=tests/.*",
            "--workspace=/tmp/ws.xjrf",
            "--winidea=/opt/winidea",
            "--host=10.0.0.1",
            "--port=6000",
            "--mailbox-addr=0x70031000",
            "--timeout-ms=2500",
            "--no-launch",
            "--reboot-flash",
        ]);
        let CliAction::Run(cfg) = parse_cli_args(&args).unwrap() else {
            panic!("expected Run action");
        };
        assert_eq!(
            cfg.manifest_path,
            Some(PathBuf::from("tests/mcdc/Cargo.toml"))
        );
        assert_eq!(cfg.bin.as_deref(), Some("mcdc-runner"));
        assert_eq!(cfg.target, "tricore-tc162-unknown-none-eabi");
        assert_eq!(cfg.features, vec!["streaming"]);
        assert_eq!(cfg.elf, Some(PathBuf::from("/tmp/app.elf")));
        assert_eq!(cfg.profraw, Some(PathBuf::from("/tmp/app.profraw")));
        assert_eq!(cfg.reassemble_chunks, vec![PathBuf::from("/tmp/chunks")]);
        assert_eq!(cfg.runner, RunnerKind::WinIdea);
        assert_eq!(cfg.qemu_bin, "/usr/bin/qemu");
        assert_eq!(cfg.qemu_cpu, "tc39x");
        assert_eq!(cfg.halt_symbol, "my_halt");
        assert_eq!(cfg.buf_symbol, "my_buf");
        assert_eq!(cfg.toolchain_dir, Some(PathBuf::from("/opt/rustauto")));
        assert_eq!(cfg.out_dir, PathBuf::from("/tmp/out"));
        assert_eq!(cfg.thresholds.min_mcdc, 98.5);
        assert_eq!(cfg.thresholds.min_branch, Some(91.0));
        assert_eq!(cfg.thresholds.min_line, Some(92.0));
        assert_eq!(cfg.json_out, Some(PathBuf::from("/tmp/report.json")));
        assert_eq!(cfg.ignore_filename_regex, vec!["tests/.*"]);
        assert_eq!(cfg.winidea.workspace, "/tmp/ws.xjrf");
        assert_eq!(cfg.winidea.winidea_bin, "/opt/winidea");
        assert_eq!(cfg.winidea.host, "10.0.0.1");
        assert_eq!(cfg.winidea.port, 6000);
        assert_eq!(cfg.winidea.mailbox_addr, 0x7003_1000);
        assert_eq!(cfg.winidea.timeout_ms, 2500);
        assert!(!cfg.winidea.launch);
        assert!(cfg.winidea.reboot_flash);

        assert!(
            parse_cli_args(&svec(&["--json=true"]))
                .unwrap_err()
                .contains("does not take a value")
        );
        assert!(
            parse_cli_args(&svec(&["--", "unexpected"]))
                .unwrap_err()
                .contains("unrecognized argument: unexpected")
        );
    }

    #[test]
    fn parse_llvm_cov_report_extracts_full_and_partial_mcdc() {
        let full_report = "\
Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover    MC/DC Conditions   Missed Conditions     Cover
-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
mcdc_safety.rs                      7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 0   100.00%                   3                   0   100.00%
-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                               7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 0   100.00%                   3                   0   100.00%
";
        let sum = parse_llvm_cov_report(full_report).unwrap();
        assert_eq!(sum.region_pct, Some(100.0));
        assert_eq!(sum.function_pct, Some(100.0));
        assert_eq!(sum.line_pct, Some(100.0));
        assert_eq!(sum.branch_pct, Some(100.0));
        assert_eq!(sum.mcdc_pct, 100.0);
        assert!(evaluate_thresholds(&sum, &ThresholdConfig::default()).passed);

        let partial_report = "\
TOTAL                               7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 1    83.33%                   3                   1    66.67%
";
        let psum = parse_llvm_cov_report(partial_report).unwrap();
        assert_eq!(psum.branch_pct, Some(83.33));
        assert_eq!(psum.mcdc_pct, 66.67);

        let verdict = evaluate_thresholds(&psum, &ThresholdConfig::default());
        assert!(!verdict.passed);
        assert_eq!(verdict.failures.len(), 1);
        assert!(verdict.failures[0].contains("66.67%"));
    }

    #[test]
    fn gdb_rsp_encoding_and_tricore_d2_decoding() {
        let pkt = encode_rsp_packet("g");
        assert_eq!(pkt, b"$g#67");

        // d0=0, d1=0, d2=0x00000240 (576 LE -> "40020000")
        let regs = "00000000000000004002000011223344";
        assert_eq!(decode_tricore_d2(regs).unwrap(), 576);
    }

    #[test]
    fn cargo_json_executable_extraction() {
        let sample = "\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///app/mcdc#0.1.0\",\"executable\":null}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///app/mcdc#0.1.0\",\"executable\":\"/app/target/tricore-tc162-unknown-none-eabi/debug/mcdc-runner\"}\n\
{\"reason\":\"build-finished\",\"success\":true}\n";
        let path = extract_cargo_executable_from_json(sample).unwrap();
        assert_eq!(
            path,
            PathBuf::from("/app/target/tricore-tc162-unknown-none-eabi/debug/mcdc-runner")
        );
    }

    #[test]
    fn elf32_symtab_symbol_and_section_lookup() {
        // Construct a minimal valid ELF32 LE image with 3 sections:
        // 0: NULL, 1: .shstrtab, 2: .strtab, 3: .symtab
        let shstrtab = b"\0.shstrtab\0.strtab\0.symtab\0__llvm_prf_names\0";
        let strtab = b"\0_halt\0g_prof_buf\0";

        let mut symtab = Vec::new();
        // Symbol 0: STN_UNDEF (16 bytes)
        symtab.extend_from_slice(&[0u8; 16]);
        // Symbol 1: _halt at 0x80000120 (name offset 1)
        symtab.extend_from_slice(&1u32.to_le_bytes());
        symtab.extend_from_slice(&0x8000_0120u32.to_le_bytes());
        symtab.extend_from_slice(&4u32.to_le_bytes());
        symtab.extend_from_slice(&[0x12, 0, 1, 0]);
        // Symbol 2: g_prof_buf at 0xD0000400 (name offset 7)
        symtab.extend_from_slice(&7u32.to_le_bytes());
        symtab.extend_from_slice(&0xD000_0400u32.to_le_bytes());
        symtab.extend_from_slice(&2048u32.to_le_bytes());
        symtab.extend_from_slice(&[0x11, 0, 1, 0]);

        let shstr_off = 52u32;
        let str_off = shstr_off + shstrtab.len() as u32;
        let sym_off = str_off + strtab.len() as u32;
        let shoff = sym_off + symtab.len() as u32;

        let mut elf = vec![0u8; 52];
        elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        elf[4] = 1; // ELFCLASS32
        elf[5] = 1; // ELFDATA2LSB
        elf[6] = 1; // EV_CURRENT
        elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        elf[18..20].copy_from_slice(&44u16.to_le_bytes()); // EM_TRICORE
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[32..36].copy_from_slice(&shoff.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        elf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize
        elf[48..50].copy_from_slice(&4u16.to_le_bytes()); // e_shnum
        elf[50..52].copy_from_slice(&1u16.to_le_bytes()); // e_shstrndx

        elf.extend_from_slice(shstrtab);
        elf.extend_from_slice(strtab);
        elf.extend_from_slice(&symtab);

        let push_shdr =
            |buf: &mut Vec<u8>, name: u32, ty: u32, off: u32, sz: u32, link: u32, entsz: u32| {
                buf.extend_from_slice(&name.to_le_bytes());
                buf.extend_from_slice(&ty.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes()); // flags
                buf.extend_from_slice(&0u32.to_le_bytes()); // addr
                buf.extend_from_slice(&off.to_le_bytes());
                buf.extend_from_slice(&sz.to_le_bytes());
                buf.extend_from_slice(&link.to_le_bytes());
                buf.extend_from_slice(&0u32.to_le_bytes()); // info
                buf.extend_from_slice(&1u32.to_le_bytes()); // align
                buf.extend_from_slice(&entsz.to_le_bytes());
            };
        push_shdr(&mut elf, 0, 0, 0, 0, 0, 0);
        push_shdr(&mut elf, 1, 3, shstr_off, shstrtab.len() as u32, 0, 0);
        push_shdr(&mut elf, 11, 3, str_off, strtab.len() as u32, 0, 0);
        push_shdr(&mut elf, 19, 2, sym_off, symtab.len() as u32, 2, 16);

        assert_eq!(find_elf32_symbol(&elf, "_halt").unwrap(), 0x8000_0120);
        assert_eq!(find_elf32_symbol(&elf, "g_prof_buf").unwrap(), 0xD000_0400);
        assert!(find_elf32_symbol(&elf, "missing").is_err());

        let secs = list_elf32_sections(&elf).unwrap();
        assert!(secs.iter().any(|s| s == ".symtab"));
    }

    fn build_minimal_elf32_with_sections() -> (Vec<u8>, usize) {
        let shstrtab = b"\0.shstrtab\0__llvm_prf_names\0";
        let shstr_off = 52u32;
        let shoff = shstr_off + shstrtab.len() as u32;

        let mut elf = vec![0u8; 52];
        elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        elf[4] = 1; // ELFCLASS32
        elf[5] = 1; // ELFDATA2LSB
        elf[6] = 1; // EV_CURRENT
        elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
        elf[18..20].copy_from_slice(&44u16.to_le_bytes()); // EM_TRICORE
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[32..36].copy_from_slice(&shoff.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
        elf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize
        elf[48..50].copy_from_slice(&3u16.to_le_bytes()); // e_shnum
        elf[50..52].copy_from_slice(&1u16.to_le_bytes()); // e_shstrndx

        elf.extend_from_slice(shstrtab);

        let push_shdr = |buf: &mut Vec<u8>, name: u32, ty: u32, off: u32, sz: u32| {
            buf.extend_from_slice(&name.to_le_bytes());
            buf.extend_from_slice(&ty.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes()); // flags
            buf.extend_from_slice(&0u32.to_le_bytes()); // addr
            buf.extend_from_slice(&off.to_le_bytes());
            buf.extend_from_slice(&sz.to_le_bytes());
            buf.extend_from_slice(&0u32.to_le_bytes()); // link
            buf.extend_from_slice(&0u32.to_le_bytes()); // info
            buf.extend_from_slice(&1u32.to_le_bytes()); // align
            buf.extend_from_slice(&0u32.to_le_bytes()); // entsize
        };
        push_shdr(&mut elf, 0, 0, 0, 0);
        push_shdr(&mut elf, 1, 3, shstr_off, shstrtab.len() as u32);
        push_shdr(&mut elf, 11, 1, 0, 0);

        (elf, shoff as usize)
    }

    #[test]
    fn list_elf32_sections_rejects_invalid_shstrndx_and_oob_shstrtab() {
        let (base_elf, shoff) = build_minimal_elf32_with_sections();
        let secs = list_elf32_sections(&base_elf).unwrap();
        assert_eq!(secs, vec!["", ".shstrtab", "__llvm_prf_names"]);

        // e_shstrndx == 0 (SHN_UNDEF)
        let mut zero_shstrndx = base_elf.clone();
        zero_shstrndx[50..52].copy_from_slice(&0u16.to_le_bytes());
        let err = list_elf32_sections(&zero_shstrndx).unwrap_err();
        assert!(err.contains("string table"), "{err}");

        // e_shstrndx >= e_shnum
        let mut oob_shstrndx = base_elf.clone();
        oob_shstrndx[50..52].copy_from_slice(&99u16.to_le_bytes());
        let err = list_elf32_sections(&oob_shstrndx).unwrap_err();
        assert!(err.contains("string table"), "{err}");

        // .shstrtab extends past EOF
        let mut oob_shstrtab = base_elf.clone();
        let shstr_hdr = shoff + 40;
        oob_shstrtab[shstr_hdr + 20..shstr_hdr + 24].copy_from_slice(&4096u32.to_le_bytes());
        let err = list_elf32_sections(&oob_shstrtab).unwrap_err();
        assert!(err.contains("shstrtab out of bounds"), "{err}");

        // .shstrtab offset + size overflows u32 / exceeds EOF
        let mut overflow_shstrtab = base_elf.clone();
        overflow_shstrtab[shstr_hdr + 16..shstr_hdr + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        overflow_shstrtab[shstr_hdr + 20..shstr_hdr + 24].copy_from_slice(&16u32.to_le_bytes());
        let err = list_elf32_sections(&overflow_shstrtab).unwrap_err();
        assert!(err.contains("shstrtab out of bounds"), "{err}");
    }

    #[test]
    fn elf32_parsers_reject_invalid_shentsize_and_truncated_or_overflowing_shdrs() {
        let (base_elf, _) = build_minimal_elf32_with_sections();

        // e_shentsize < 40
        let mut small_shentsize = base_elf.clone();
        small_shentsize[46..48].copy_from_slice(&36u16.to_le_bytes());
        assert!(list_elf32_sections(&small_shentsize).is_err());
        assert!(find_elf32_symbol(&small_shentsize, "_halt").is_err());

        // Truncated section header table
        let mut truncated = base_elf.clone();
        truncated.truncate(truncated.len() - 10);
        let err = list_elf32_sections(&truncated).unwrap_err();
        assert!(err.contains("out of bounds"), "{err}");
        let err = find_elf32_symbol(&truncated, "_halt").unwrap_err();
        assert!(err.contains("out of bounds"), "{err}");

        // Overflowing / out-of-bounds e_shoff
        let mut overflowing = base_elf;
        overflowing[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(list_elf32_sections(&overflowing).is_err());
        assert!(find_elf32_symbol(&overflowing, "_halt").is_err());
    }

    #[test]
    fn chunk_reassembly_validates_raw_profile_v10_header() {
        let mut payload = vec![0u8; 192];
        payload[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
        payload[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
        payload[24..32].copy_from_slice(&1u64.to_le_bytes()); // NumData
        payload[40..48].copy_from_slice(&4u64.to_le_bytes()); // NumCounters
        payload[56..64].copy_from_slice(&2u64.to_le_bytes()); // NumBitmapBytes
        payload[72..80].copy_from_slice(&16u64.to_le_bytes()); // NamesSize

        let tmp = env::temp_dir().join("rustauto_cov_chunk_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("chunk_00.bin"), &payload[..64]).unwrap();
        fs::write(tmp.join("chunk_01.bin"), &payload[64..128]).unwrap();
        fs::write(tmp.join("chunk_02.bin"), &payload[128..]).unwrap();

        let out_file = tmp.join("reassembled.profraw");
        let n = reassemble_chunks(std::slice::from_ref(&tmp), &out_file).unwrap();
        assert_eq!(n, 192);
        assert_eq!(fs::read(&out_file).unwrap(), payload);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn json_report_contains_expected_fields() {
        let rep = CoverageReport {
            target: DEFAULT_TARGET.to_string(),
            runner: RunnerKind::Qemu,
            elf: PathBuf::from("build/mcdc/app.elf"),
            profraw: Some(PathBuf::from("build/mcdc/app.profraw")),
            profdata: Some(PathBuf::from("build/mcdc/app.profdata")),
            summary: Some(CoverageSummary {
                region_pct: Some(100.0),
                function_pct: Some(100.0),
                line_pct: Some(100.0),
                branch_pct: Some(100.0),
                mcdc_pct: 100.0,
            }),
            thresholds: ThresholdConfig::default(),
            verdict: ThresholdVerdict {
                passed: true,
                failures: Vec::new(),
            },
            raw_report: Some("TOTAL 100.00%".to_string()),
        };
        let json = render_json_report(&rep);
        assert!(json.contains("\"tool\": \"cargo-rustauto-cov\""));
        assert!(json.contains("\"mcdc_percent\": 100.00"));
        assert!(json.contains("\"passed\": true"));
    }

    #[test]
    fn parses_target_rustflags_from_cargo_config() {
        let cfg_toml = r#"
[target.tricore-tc162-unknown-none-eabi]
rustflags = [
  "-C", "link-arg=-T../../bsp/tricore-tc3xx/qemu-testboard.x",
  "-C", "link-arg=../../build/mcdc/start_tc37x.o",
]

[target.rh850-g4mh-unknown-none-eabi]
rustflags = ["-C", "link-arg=-T../../bsp/rh850-u2x/memory.x"]
"#;
        let tc = parse_target_rustflags_from_config(cfg_toml, "tricore-tc162-unknown-none-eabi");
        assert_eq!(
            tc,
            vec![
                "-C",
                "link-arg=-T../../bsp/tricore-tc3xx/qemu-testboard.x",
                "-C",
                "link-arg=../../build/mcdc/start_tc37x.o",
            ]
        );
        let rh = parse_target_rustflags_from_config(cfg_toml, "rh850-g4mh-unknown-none-eabi");
        assert_eq!(rh, vec!["-C", "link-arg=-T../../bsp/rh850-u2x/memory.x"]);
    }

    fn run_rsp_server_test(server_bytes: Vec<u8>) -> (Result<String, String>, Vec<u8>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let _ = conn.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = conn.write_all(&server_bytes);
            let _ = conn.shutdown(std::net::Shutdown::Write);
            let mut ack_buf = Vec::new();
            let _ = conn.read_to_end(&mut ack_buf);
            ack_buf
        });

        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let res = recv_rsp_packet(&mut client);
        drop(client);

        let ack_buf = server.join().unwrap();
        (res, ack_buf)
    }

    #[test]
    fn recv_rsp_packet_accepts_valid_packets_and_leading_acks() {
        // Lowercase hex checksum with leading '+' ACK bytes
        let (res, ack) = run_rsp_server_test(b"+++$OK#9a".to_vec());
        assert_eq!(res.unwrap(), "OK");
        assert_eq!(ack, b"+");

        // Uppercase hex checksum
        let (res, ack) = run_rsp_server_test(b"$OK#9A".to_vec());
        assert_eq!(res.unwrap(), "OK");
        assert_eq!(ack, b"+");

        // Empty payload
        let (res, ack) = run_rsp_server_test(b"$#00".to_vec());
        assert_eq!(res.unwrap(), "");
        assert_eq!(ack, b"+");

        // Exact boundary: MAX_RSP_SKIP_BYTES leading bytes before '$'
        let mut boundary_skip = vec![b'+'; MAX_RSP_SKIP_BYTES];
        boundary_skip.extend_from_slice(b"$OK#9a");
        let (res, ack) = run_rsp_server_test(boundary_skip);
        assert_eq!(res.unwrap(), "OK");
        assert_eq!(ack, b"+");

        // Exact boundary: MAX_RSP_PACKET_BYTES payload bytes
        let max_payload = "a".repeat(MAX_RSP_PACKET_BYTES);
        let (res, ack) = run_rsp_server_test(encode_rsp_packet(&max_payload));
        assert_eq!(res.unwrap().len(), MAX_RSP_PACKET_BYTES);
        assert_eq!(ack, b"+");
    }

    #[test]
    fn recv_rsp_packet_rejects_invalid_checksum() {
        // Mismatched checksum ($OK#9b instead of #9a)
        let (res, ack) = run_rsp_server_test(b"$OK#9b".to_vec());
        let err = res.unwrap_err();
        assert!(err.contains("checksum mismatch"), "unexpected error: {err}");
        assert_eq!(ack, b"-");

        // Non-hex checksum digits
        let (res, ack) = run_rsp_server_test(b"$OK#zz".to_vec());
        let err = res.unwrap_err();
        assert!(
            err.contains("invalid checksum hex"),
            "unexpected error: {err}"
        );
        assert_eq!(ack, b"-");
    }

    #[test]
    fn recv_rsp_packet_rejects_oversized_payload() {
        let mut oversized = Vec::with_capacity(MAX_RSP_PACKET_BYTES + 5);
        oversized.push(b'$');
        oversized.resize(1 + MAX_RSP_PACKET_BYTES + 1, b'a');
        oversized.extend_from_slice(b"#00");

        let (res, ack) = run_rsp_server_test(oversized);
        let err = res.unwrap_err();
        assert!(
            err.contains("exceeded maximum size"),
            "unexpected error: {err}"
        );
        assert!(
            !ack.contains(&b'+'),
            "must not send '+' ACK on oversized packet"
        );
    }

    #[test]
    fn recv_rsp_packet_rejects_excessive_pre_packet_noise() {
        let mut noisy = vec![b'+'; MAX_RSP_SKIP_BYTES + 1];
        noisy.extend_from_slice(b"$OK#9a");

        let (res, ack) = run_rsp_server_test(noisy);
        let err = res.unwrap_err();
        assert!(
            err.contains("exceeded maximum") && err.contains("skipped bytes"),
            "unexpected error: {err}"
        );
        assert!(
            !ack.contains(&b'+'),
            "must not send '+' ACK on excessive noise"
        );
    }

    fn build_winidea_test_elf32(
        entry: u32,
        phdrs: &[(u32, u32, u32, u32, u32)],
        extra_payload_len: usize,
    ) -> Vec<u8> {
        let phoff = 52u32;
        let header_and_phdrs = 52 + phdrs.len() * 32;
        let mut elf = vec![0u8; header_and_phdrs + extra_payload_len];
        elf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
        elf[4] = 1; // ELFCLASS32
        elf[5] = 1; // ELFDATA2LSB
        elf[6] = 1; // EV_CURRENT
        elf[16..18].copy_from_slice(&rustauto_elf::ET_EXEC.to_le_bytes());
        elf[18..20].copy_from_slice(&rustauto_elf::EM_TRICORE.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[24..28].copy_from_slice(&entry.to_le_bytes());
        elf[28..32].copy_from_slice(&phoff.to_le_bytes());
        elf[40..42].copy_from_slice(&52u16.to_le_bytes());
        elf[42..44].copy_from_slice(&32u16.to_le_bytes());
        elf[44..46].copy_from_slice(&(phdrs.len() as u16).to_le_bytes());

        for (i, &(p_type, p_offset, p_paddr, p_filesz, p_memsz)) in phdrs.iter().enumerate() {
            let base = 52 + i * 32;
            elf[base..base + 4].copy_from_slice(&p_type.to_le_bytes());
            elf[base + 4..base + 8].copy_from_slice(&p_offset.to_le_bytes());
            elf[base + 8..base + 12].copy_from_slice(&p_paddr.to_le_bytes());
            elf[base + 12..base + 16].copy_from_slice(&p_paddr.to_le_bytes());
            elf[base + 16..base + 20].copy_from_slice(&p_filesz.to_le_bytes());
            elf[base + 20..base + 24].copy_from_slice(&p_memsz.to_le_bytes());
            elf[base + 24..base + 28]
                .copy_from_slice(&(rustauto_elf::PF_R | rustauto_elf::PF_X).to_le_bytes());
            elf[base + 28..base + 32].copy_from_slice(&4u32.to_le_bytes());
        }
        elf
    }

    #[test]
    fn winidea_validator_accepts_ram_only_elf32() {
        let data_off = (52 + 4 * 32) as u32;
        let elf = build_winidea_test_elf32(
            0x7010_0000,
            &[
                // PSPR0 code segment
                (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
                // DSPR0 data + BSS segment
                (rustauto_elf::PT_LOAD, data_off + 16, 0x7001_0000, 8, 0x1000),
                // Empty PT_LOAD (p_filesz == 0, p_memsz == 0) is ignored
                (rustauto_elf::PT_LOAD, 0, 0x8000_0000, 0, 0),
                // Non-PT_LOAD segment (PT_NOTE = 4) is ignored
                (4, 0, 0x8000_0000, 0, 16),
            ],
            64,
        );
        validate_winidea_elf32(&elf, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR).unwrap();
    }

    #[test]
    fn winidea_validator_rejects_pflash_segment() {
        let data_off = (52 + 32) as u32;
        let elf = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x8000_0000, 4, 4)],
            16,
        );
        let err = validate_winidea_elf32(&elf, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
            .unwrap_err();
        assert!(err.contains("refusing non-RAM"), "{err}");
        assert!(err.contains("0x80000000"), "{err}");
    }

    #[test]
    fn winidea_validator_rejects_filesz_gt_memsz_and_truncated_offsets() {
        let data_off = (52 + 32) as u32;

        // p_filesz > p_memsz (non-zero memsz)
        let bad_sz = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 8)],
            32,
        );
        let err =
            validate_winidea_elf32(&bad_sz, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
                .unwrap_err();
        assert!(err.contains("p_filesz"), "{err}");

        // p_memsz == 0 with p_filesz > 0 must be rejected, not skipped
        let bad_zero_memsz = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 0)],
            16,
        );
        let err_zero = validate_winidea_elf32(
            &bad_zero_memsz,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err();
        assert!(err_zero.contains("p_filesz"), "{err_zero}");

        // Truncated file offset (p_offset + p_filesz > elf.len())
        let truncated = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 64, 64)],
            8,
        );
        let err_trunc = validate_winidea_elf32(
            &truncated,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err();
        assert!(err_trunc.contains("exceeds ELF file size"), "{err_trunc}");

        // u32 overflow in p_offset + p_filesz
        let overflow_off = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, u32::MAX - 4, 0x7010_0000, 16, 16)],
            16,
        );
        let err_ovf = validate_winidea_elf32(
            &overflow_off,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err();
        assert!(err_ovf.contains("overflow"), "{err_ovf}");
    }

    #[test]
    fn winidea_validator_rejects_oversized_bss_and_non_ram_addresses() {
        let data_off = (52 + 32) as u32;

        // Oversized BSS segment (p_filesz = 0, p_memsz = 0xFFFF_0000) overflows u32 and leaves RAM
        let oom_bss = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7003_0000, 0, 0xFFFF_0000)],
            0,
        );
        let err =
            validate_winidea_elf32(&oom_bss, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
                .unwrap_err();
        assert!(err.contains("refusing non-RAM"), "{err}");

        // Valid segment, invalid e_entry / halt_addr / buf_addr / mailbox_addr
        let valid_seg = build_winidea_test_elf32(
            0x8000_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 4)],
            16,
        );
        assert!(
            validate_winidea_elf32(
                &valid_seg,
                0x7010_0020,
                0x7002_0000,
                DEFAULT_HIL_MAILBOX_ADDR,
            )
            .unwrap_err()
            .contains("ELF entry")
        );

        let valid_elf = build_winidea_test_elf32(
            0x7010_0000,
            &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 4)],
            16,
        );
        assert!(
            validate_winidea_elf32(
                &valid_elf,
                0x8000_0000,
                0x7002_0000,
                DEFAULT_HIL_MAILBOX_ADDR,
            )
            .unwrap_err()
            .contains("halt symbol")
        );
        assert!(
            validate_winidea_elf32(
                &valid_elf,
                0x7010_0020,
                0xF000_0000,
                DEFAULT_HIL_MAILBOX_ADDR,
            )
            .unwrap_err()
            .contains("profile buffer")
        );
        // Mailbox straddling end of DSPR0 (0x7003_8000)
        assert!(
            validate_winidea_elf32(&valid_elf, 0x7010_0020, 0x7002_0000, 0x7003_7FF4)
                .unwrap_err()
                .contains("mailbox")
        );
    }

    #[test]
    fn parse_args_rejects_non_finite_and_out_of_range_thresholds() {
        for flag in ["--min-mcdc", "--min-branch", "--min-line"] {
            for bad in ["NaN", "inf", "-inf", "-1.0", "101.0"] {
                let args = svec(&[flag, bad]);
                assert!(
                    parse_args(&args).is_err(),
                    "expected {flag} {bad} to be rejected"
                );
            }
        }

        // Valid boundary values including -0.0 (normalized to 0.0) and 100.0.
        let args = svec(&[
            "--min-mcdc",
            "100.0",
            "--min-branch",
            "-0.0",
            "--min-line",
            "0.0",
        ]);
        let cfg = parse_args(&args).unwrap().unwrap();
        assert_eq!(cfg.thresholds.min_mcdc, 100.0);
        assert_eq!(cfg.thresholds.min_branch, Some(0.0));
        assert!(!cfg.thresholds.min_branch.unwrap().is_sign_negative());
        assert_eq!(cfg.thresholds.min_line, Some(0.0));
    }

    #[test]
    fn parse_llvm_cov_report_rejects_non_finite_and_out_of_range_percentages() {
        for bad in ["NaN%", "inf%", "-inf%", "-1.00%", "101.00%"] {
            let report =
                format!("TOTAL 7 0 100.00% 1 0 100.00% 7 0 100.00% 6 0 100.00% 3 0 {bad}\n");
            assert!(
                parse_llvm_cov_report(&report).is_err(),
                "expected TOTAL row with {bad} to be rejected"
            );
        }

        let neg_zero = "TOTAL 7 0 100.00% 1 0 100.00% 7 0 100.00% 6 0 100.00% 3 0 -0.00%\n";
        let sum = parse_llvm_cov_report(neg_zero).unwrap();
        assert_eq!(sum.mcdc_pct, 0.0);
        assert!(!sum.mcdc_pct.is_sign_negative());
    }

    #[test]
    fn evaluate_thresholds_fails_closed_on_non_finite_values() {
        let non_finite = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

        // Non-finite measured values against valid thresholds must fail closed.
        let strict_thresholds = ThresholdConfig {
            min_mcdc: 100.0,
            min_branch: Some(100.0),
            min_line: Some(100.0),
        };
        for bad in non_finite {
            let sum = CoverageSummary {
                region_pct: Some(100.0),
                function_pct: Some(100.0),
                line_pct: Some(bad),
                branch_pct: Some(bad),
                mcdc_pct: bad,
            };
            let verdict = evaluate_thresholds(&sum, &strict_thresholds);
            assert!(
                !verdict.passed,
                "expected non-finite measured value {bad} to fail"
            );
            assert_eq!(verdict.failures.len(), 3);
        }

        // Non-finite configured thresholds against 0% or 100% measurements must fail closed.
        let zero_summary = CoverageSummary {
            region_pct: Some(0.0),
            function_pct: Some(0.0),
            line_pct: Some(0.0),
            branch_pct: Some(0.0),
            mcdc_pct: 0.0,
        };
        for bad in non_finite {
            let thresholds = ThresholdConfig {
                min_mcdc: bad,
                min_branch: Some(bad),
                min_line: Some(bad),
            };
            let verdict = evaluate_thresholds(&zero_summary, &thresholds);
            assert!(
                !verdict.passed,
                "expected non-finite threshold {bad} to fail"
            );
            assert_eq!(verdict.failures.len(), 3);
        }

        // Preserve 1e-9 tolerance for floating-point rounding near 100.0.
        let near_100 = CoverageSummary {
            region_pct: Some(100.0),
            function_pct: Some(100.0),
            line_pct: Some(99.9999999995),
            branch_pct: Some(99.9999999995),
            mcdc_pct: 99.9999999995,
        };
        let verdict = evaluate_thresholds(&near_100, &strict_thresholds);
        assert!(verdict.passed);
        assert!(verdict.failures.is_empty());
    }

    #[test]
    fn render_json_report_handles_non_finite_as_null_and_normalizes_neg_zero() {
        let rep = CoverageReport {
            target: DEFAULT_TARGET.to_string(),
            runner: RunnerKind::Qemu,
            elf: PathBuf::from("app.elf"),
            profraw: None,
            profdata: None,
            summary: Some(CoverageSummary {
                region_pct: Some(f64::NAN),
                function_pct: Some(f64::INFINITY),
                line_pct: Some(f64::NEG_INFINITY),
                branch_pct: Some(-0.0),
                mcdc_pct: f64::NAN,
            }),
            thresholds: ThresholdConfig {
                min_mcdc: f64::NAN,
                min_branch: Some(f64::INFINITY),
                min_line: Some(-0.0),
            },
            verdict: ThresholdVerdict {
                passed: false,
                failures: vec!["non-finite".to_string()],
            },
            raw_report: None,
        };
        let json = render_json_report(&rep);
        assert!(!json.contains("NaN"));
        assert!(!json.contains("inf"));
        assert!(!json.contains("-0.00"));
        assert!(json.contains("\"region_percent\": null"));
        assert!(json.contains("\"function_percent\": null"));
        assert!(json.contains("\"line_percent\": null"));
        assert!(json.contains("\"branch_percent\": 0.00"));
        assert!(json.contains("\"mcdc_percent\": null"));
        assert!(json.contains("\"min_mcdc\": null"));
        assert!(json.contains("\"min_branch\": null"));
        assert!(json.contains("\"min_line\": 0.00"));
        assert!(json.contains("\"passed\": false"));
    }

    #[test]
    fn cargo_json_executable_extraction_decodes_utf8_unicode_escapes_and_skips_invalid() {
        let sample = "\
{\"reason\":\"compiler-message\",\"message\":{\"rendered\":\"note: \\\"compiler-artifact\\\" mentioned\"}}\n\
not valid json mentioning \"compiler-artifact\" and \"executable\":\"/bad/path\"\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"target\":{\"kind\":[\"lib\"],\"name\":\"helper\"},\"profile\":{\"opt_level\":\"0\",\"debuginfo\":2,\"debug_assertions\":true,\"overflow_checks\":true,\"test\":false},\"features\":[],\"filenames\":[],\"executable\":\"\",\"fresh\":false}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"target\":{\"kind\":[\"bin\"],\"name\":\"mcdc-runner\"},\"profile\":{\"opt_level\":\"0\",\"debuginfo\":2,\"debug_assertions\":true,\"overflow_checks\":true,\"test\":false},\"features\":[],\"filenames\":[\"/work/réseau/日本語/\\u006dcdc-\\u65e5\\u672c\"],\"executable\":\"/work/réseau/日本語/\\u006dcdc-\\u65e5\\u672c\",\"fresh\":false}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"executable\":null}\n\
{\"reason\":\"build-finished\",\"success\":true}\n";
        let path = extract_cargo_executable_from_json(sample).unwrap();
        assert_eq!(path, PathBuf::from("/work/réseau/日本語/mcdc-日本"));

        let empty_only = "{\"reason\":\"compiler-artifact\",\"executable\":\"\"}\n\
                          {\"reason\":\"compiler-artifact\",\"executable\":null}\n";
        assert_eq!(extract_cargo_executable_from_json(empty_only), None);
    }

    #[test]
    fn json_report_escapes_control_chars_with_shared_helper() {
        let rep = CoverageReport {
            target: "target\"\\\x08\x0c\n\r\t\x01".to_string(),
            runner: RunnerKind::None,
            elf: PathBuf::from("dir/app\"\x08.elf"),
            profraw: None,
            profdata: None,
            summary: None,
            thresholds: ThresholdConfig::default(),
            verdict: ThresholdVerdict {
                passed: false,
                failures: vec!["fail:\x08\x0c\n\r\t\x02\"\\".to_string()],
            },
            raw_report: Some("line1\x08\x0c\nline2\t\"\\".to_string()),
        };
        let json = render_json_report(&rep);
        assert!(json.contains("\"target\": \"target\\\"\\\\\\b\\f\\n\\r\\t\\u0001\""));
        assert!(json.contains("\"elf\": \"dir/app\\\"\\b.elf\""));
        assert!(json.contains("\"failures\": [\"fail:\\b\\f\\n\\r\\t\\u0002\\\"\\\\\"]"));
        assert!(json.contains("\"llvm_cov_report\": \"line1\\b\\f\\nline2\\t\\\"\\\\\""));
    }
}
