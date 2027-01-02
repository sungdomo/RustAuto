pub use rustauto_capture::{
    DEFAULT_HALT_SYMBOL, DEFAULT_HIL_MAILBOX_ADDR, ENV_RUSTAUTO_GDB_TARGET, QemuLengthStrategy,
    RH850_U2B24E_MAILBOX_ADDR, RH850_U2B24E_PROFILE, RunnerKind, TARGET_PROFILES,
    TC3XX_DSPR0_RANGE, TC3XX_PROFILE, TC3XX_PSPR0_RANGE, TC4D9_DSPR0_RANGE, TC4D9_PSPR0_RANGE,
    TC4D9XP_PROFILE, TargetProfile, U2B24E_CLUSTER_RAM_RANGE, U2B24E_LOCAL_RAM_RANGE,
    WINIDEA_MAILBOX_MAGIC, WINIDEA_MAILBOX_SIZE, WinIdeaConfig, lookup_target_profile,
    parse_gdb_tcp_target, parse_u32_hex_or_dec, resolve_target_profile,
};
use rustauto_targets::Architecture;
use rustauto_targets::cli::{ArgParser, ArgToken};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DEFAULT_TARGET: &str = "tricore-tc162-unknown-none-eabi";
pub const DEFAULT_MIN_MCDC: f64 = 100.0;
pub const DEFAULT_BUF_SYMBOL: &str = "g_prof_buf";
pub const MIN_PROFRAW_BYTES: usize = 128;
pub const DEFAULT_MAX_PROFRAW_BYTES: usize = rustauto_capture::DEFAULT_MAX_CAPTURE_BYTES;
pub const MAX_PROFRAW_BYTES_CEILING: usize = rustauto_capture::MAX_CAPTURE_BYTES_CEILING;
pub const ENV_RUSTAUTO_COV_MODE: &str = "RUSTAUTO_COV_MODE";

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportFormat {
    Html,
    Lcov,
    LlvmJson,
    Cobertura,
}

impl ReportFormat {
    pub const ALL: [Self; 4] = [Self::Html, Self::Lcov, Self::LlvmJson, Self::Cobertura];

    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "html" => Ok(Self::Html),
            "lcov" => Ok(Self::Lcov),
            "llvm-json" => Ok(Self::LlvmJson),
            "cobertura" => Ok(Self::Cobertura),
            other => Err(format!(
                "unknown report format '{other}' (expected html, lcov, llvm-json, or cobertura)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Lcov => "lcov",
            Self::LlvmJson => "llvm-json",
            Self::Cobertura => "cobertura",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CliConfig {
    pub manifest_path: Option<PathBuf>,
    pub bin: Option<String>,
    pub target: String,
    pub target_profile: Option<String>,
    pub features: Vec<String>,
    pub no_default_features: bool,
    pub release: bool,
    pub elf: Option<PathBuf>,
    pub objects: Vec<PathBuf>,
    pub profraw: Vec<PathBuf>,
    pub profraw_dirs: Vec<PathBuf>,
    pub reassemble_chunks: Vec<PathBuf>,
    pub runner: RunnerKind,
    pub qemu_bin: String,
    pub qemu_machine: Option<String>,
    pub qemu_cpu: String,
    pub gdb_target: Option<String>,
    pub gdb_no_load: bool,
    pub halt_symbol: String,
    pub buf_symbol: String,
    pub max_profraw_bytes: usize,
    pub toolchain_dir: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub thresholds: ThresholdConfig,
    pub json_stdout: bool,
    pub json_out: Option<PathBuf>,
    pub formats: Vec<ReportFormat>,
    pub audit_bundle: Option<PathBuf>,
    pub justifications: Vec<PathBuf>,
    pub allow_unverified_offline_anchors: bool,
    pub ignore_filename_regex: Vec<String>,
    pub winidea: WinIdeaConfig,
    pub(super) target_explicit: bool,
    pub(super) qemu_bin_explicit: bool,
    pub(super) qemu_cpu_explicit: bool,
    pub(super) mailbox_addr_explicit: bool,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            manifest_path: None,
            bin: None,
            target: DEFAULT_TARGET.to_string(),
            target_profile: None,
            features: Vec::new(),
            no_default_features: false,
            release: false,
            elf: None,
            objects: Vec::new(),
            profraw: Vec::new(),
            profraw_dirs: Vec::new(),
            reassemble_chunks: Vec::new(),
            runner: RunnerKind::Qemu,
            qemu_bin: String::from("qemu-system-tricore"),
            qemu_machine: None,
            qemu_cpu: String::from("tc37x"),
            gdb_target: None,
            gdb_no_load: false,
            halt_symbol: DEFAULT_HALT_SYMBOL.to_string(),
            buf_symbol: DEFAULT_BUF_SYMBOL.to_string(),
            max_profraw_bytes: DEFAULT_MAX_PROFRAW_BYTES,
            toolchain_dir: None,
            out_dir: PathBuf::from("target/rustauto-cov"),
            thresholds: ThresholdConfig::default(),
            json_stdout: false,
            json_out: None,
            formats: Vec::new(),
            audit_bundle: None,
            justifications: Vec::new(),
            allow_unverified_offline_anchors: false,
            ignore_filename_regex: Vec::new(),
            winidea: WinIdeaConfig::default(),
            target_explicit: false,
            qemu_bin_explicit: false,
            qemu_cpu_explicit: false,
            mailbox_addr_explicit: false,
        }
    }
}

impl CliConfig {
    /// Return whether `--target` was explicitly specified by the caller.
    pub fn has_explicit_target(&self) -> bool {
        self.target_explicit || self.target != DEFAULT_TARGET
    }

    /// Re-apply target profile defaults to non-explicit runner and mailbox fields.
    pub fn apply_profile_defaults(&mut self) {
        if let Ok(profile) = self.resolve_profile() {
            if !self.mailbox_addr_explicit {
                self.winidea.mailbox_addr = profile.default_mailbox_addr;
            }
            if !self.qemu_bin_explicit {
                self.qemu_bin = profile.default_qemu_bin.to_string();
            }
            if !self.qemu_cpu_explicit {
                self.qemu_cpu = profile.default_qemu_cpu.to_string();
            }
        }
    }

    /// Resolve `target` from Cargo's environment and ancestor config hierarchy
    /// (when `--target` was not explicitly passed) and refresh profile defaults.
    pub fn resolve_cargo_config(&mut self) {
        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        self.resolve_cargo_config_with_env(&cwd, |k| env::var(k).ok());
    }

    /// Deterministic version of [`CliConfig::resolve_cargo_config`] using an
    /// explicit working directory and environment lookup closure.
    pub fn resolve_cargo_config_with_env<F>(&mut self, cwd: &Path, get_env: F)
    where
        F: Fn(&str) -> Option<String>,
    {
        if !self.has_explicit_target() {
            self.target = resolve_cargo_config_target_with_env(self, cwd, &get_env);
        }
        if self.gdb_target.is_none()
            && let Some(raw) = get_env(ENV_RUSTAUTO_GDB_TARGET)
        {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                self.gdb_target = Some(trimmed.to_string());
            }
        }
        self.apply_profile_defaults();
    }

    /// Resolve the active [`TargetProfile`] for this CLI configuration.
    pub fn resolve_profile(&self) -> Result<&'static TargetProfile, String> {
        resolve_target_profile(&self.target, self.target_profile.as_deref())
    }

    /// Return the effective HIL mailbox address, falling back to the active
    /// profile's canonical mailbox address when `--mailbox-addr` was not overridden.
    pub fn effective_mailbox_addr(&self, profile: &TargetProfile) -> u32 {
        if self.mailbox_addr_explicit || self.winidea.mailbox_addr != DEFAULT_HIL_MAILBOX_ADDR {
            self.winidea.mailbox_addr
        } else {
            profile.default_mailbox_addr
        }
    }

    /// Return whether this configuration requires live QEMU execution.
    pub fn requires_live_qemu(&self) -> bool {
        self.runner == RunnerKind::Qemu
            && self.profraw.is_empty()
            && self.profraw_dirs.is_empty()
            && self.reassemble_chunks.is_empty()
    }

    /// Return whether this configuration requires live remote GDB server execution.
    pub fn requires_live_gdb(&self) -> bool {
        self.runner == RunnerKind::Gdb
            && self.profraw.is_empty()
            && self.profraw_dirs.is_empty()
            && self.reassemble_chunks.is_empty()
    }

    /// Return whether `--qemu-bin` was explicitly overridden by the caller.
    pub fn has_explicit_qemu_bin(&self, profile: &TargetProfile) -> bool {
        self.qemu_bin_explicit
            || (self.qemu_bin != "qemu-system-tricore" && self.qemu_bin != profile.default_qemu_bin)
    }

    /// Return the effective QEMU binary for `profile`.
    pub fn effective_qemu_bin<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        if self.has_explicit_qemu_bin(profile) {
            &self.qemu_bin
        } else {
            profile.default_qemu_bin
        }
    }

    /// Return the effective QEMU machine (`-M`) for `profile`.
    pub fn effective_qemu_machine<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        self.qemu_machine
            .as_deref()
            .unwrap_or(profile.default_qemu_machine)
    }

    /// Return the effective QEMU CPU (`-cpu`) for `profile`.
    pub fn effective_qemu_cpu<'a>(&'a self, profile: &'a TargetProfile) -> &'a str {
        if self.qemu_cpu_explicit || self.qemu_cpu != "tc37x" {
            &self.qemu_cpu
        } else {
            profile.default_qemu_cpu
        }
    }
}

/// Format an actionable diagnostic when a target profile does not have an
/// upstream QEMU emulator and no custom `--qemu-bin` was provided.
pub fn format_unsupported_qemu_diagnostic(target: &str, profile: &TargetProfile) -> String {
    let arch_reason = match profile.arch {
        Architecture::Rh850 => "upstream QEMU does not ship an RH850 CPU emulator",
        Architecture::TriCore => "upstream QEMU does not support this target profile by default",
    };
    format!(
        "target '{target}' (profile '{}') cannot run with the default QEMU backend because {arch_reason}.\n\
         Choose one of the supported alternatives instead:\n\
         - Remote GDB server (J-Link, OpenOCD, Renesas E2, TRACE32):\n\
             cargo-rustauto-cov --target {target} --runner gdb --gdb-target <host:port>\n\
         - Hardware-in-the-loop (winIDEA):\n\
             cargo-rustauto-cov --target {target} --runner winidea\n\
         - Offline coverage report from existing .profraw capture(s):\n\
             cargo-rustauto-cov --target {target} --profraw <file.profraw>\n\
             cargo-rustauto-cov --target {target} --profraw-dir <dir>\n\
             cargo-rustauto-cov --target {target} --reassemble-chunks <path>\n\
         - Build and verify instrumented ELF sections only:\n\
             cargo-rustauto-cov --target {target} --build-only\n\
         - Custom QEMU fork with target support:\n\
             cargo-rustauto-cov --target {target} --qemu-bin <path>",
        profile.name
    )
}

/// Validate runner readiness before invoking Cargo compilation.
///
/// Fails fast when:
/// - Live QEMU execution is requested for a target profile that upstream QEMU
///   does not support (such as RH850) unless `--qemu-bin` is explicitly provided.
/// - Live remote GDB server execution is requested without a valid
///   `--gdb-target <host:port>` (or `RUSTAUTO_GDB_TARGET`).
pub fn validate_runner_preflight(cfg: &CliConfig) -> Result<(), String> {
    if cfg.requires_live_gdb() {
        let _profile = cfg.resolve_profile()?;
        let Some(target) = cfg.gdb_target.as_deref() else {
            return Err(
                "--runner gdb requires --gdb-target <host:port> or RUSTAUTO_GDB_TARGET".to_string(),
            );
        };
        parse_gdb_tcp_target(target)?;
        return Ok(());
    }
    if !cfg.requires_live_qemu() {
        return Ok(());
    }
    let profile = cfg.resolve_profile()?;
    if !profile.upstream_qemu_supported && !cfg.has_explicit_qemu_bin(profile) {
        return Err(format_unsupported_qemu_diagnostic(&cfg.target, profile));
    }
    Ok(())
}

pub fn usage_text() -> &'static str {
    "Usage: cargo-rustauto-cov [OPTIONS]\n\
     \n\
     Build Options:\n\
       --manifest-path <Cargo.toml>   Path to Cargo.toml of #![no_std] crate\n\
       --bin <name>                   Binary target to build\n\
       --target <triple>              Target triple (default: CARGO_BUILD_TARGET, .cargo/config.toml, or tricore-tc162-unknown-none-eabi)\n\
       --target-profile <profile>     Target extraction profile: tc4d9xp, tc3xx, rh850-u2b24e (default: auto from --target)\n\
       --features <list>              Comma-separated Cargo features\n\
       --no-default-features          Disable default Cargo features\n\
       --release                      Build in release profile (still keeps -C opt-level=0 for MC/DC)\n\
       --toolchain-dir <dir>          Path to staged RustAuto toolchain (alias: --prefix; default: auto-detect)\n\
       --prefix <dir>                 Alias for --toolchain-dir\n\
     \n\
     Execution / Input Options:\n\
       --elf <path>                   Use prebuilt instrumented ELF instead of invoking Cargo\n\
       --object <path>                Additional instrumented ELF image for llvm-cov aggregation (repeatable)\n\
       --profraw <path>               Use existing .profraw file instead of running target (repeatable)\n\
       --profraw-dir <dir>            Collect all .profraw files in directory in lexical order (repeatable)\n\
       --reassemble-chunks <path>...  Reassemble chunk files (or directory) into .profraw\n\
       --runner <qemu|gdb|winidea|none> Target execution backend (default: qemu)\n\
       --build-only                   Alias for --runner none (build & verify ELF sections only)\n\
       --qemu-bin <path>              QEMU binary (default: profile-selected)\n\
       --qemu-machine <machine>       QEMU machine model for -M (default: profile-selected)\n\
       --qemu-cpu <cpu>               QEMU CPU model (default: profile-selected)\n\
       --gdb-target <host:port>       Remote GDB server address for --runner gdb (default: RUSTAUTO_GDB_TARGET)\n\
       --gdb-no-load                  Skip writing ELF PT_LOAD segments over GDB-RSP (for pre-flashed boards)\n\
       --halt-symbol <sym>            Halt breakpoint symbol (default: _halt)\n\
       --buf-symbol <sym>             Profile buffer symbol (default: g_prof_buf)\n\
       --max-profraw-bytes <bytes>    Maximum .profraw capture size in bytes (default: 16777216, range: 128..=67108864)\n\
     \n\
     winIDEA / Remote GDB Options:\n\
       --workspace <path>             winIDEA .xjrf workspace path\n\
       --winidea <path>               winIDEA executable path\n\
       --host <ip>                    winIDEA host (default: 127.0.0.1)\n\
       --port <port>                  winIDEA port (default: 5315)\n\
       --mailbox-addr <hex>           HIL mailbox address (default: profile-selected)\n\
       --timeout-ms <ms>              GDB/HIL execution timeout in milliseconds (default: 5000)\n\
       --no-launch                    Do not launch winIDEA if not listening\n\
       --reboot-flash                 Reset and run target after HIL capture\n\
     \n\
     Coverage & Report Options:\n\
       --out-dir <dir>                Output directory for .profraw/.profdata (default: target/rustauto-cov)\n\
       --format <fmt>                 Export report format: html, lcov, llvm-json, cobertura (repeatable)\n\
       --audit-bundle <dir>           Write merged .profdata, requested exports, and audit-manifest.json to <dir>\n\
       --min-mcdc <pct>               Minimum required MC/DC coverage % (default: 100.0)\n\
       --min-branch <pct>             Optional minimum branch coverage %\n\
       --min-line <pct>               Optional minimum line coverage %\n\
       --json                         Print machine-readable JSON report to stdout\n\
       --json-out <path>              Write machine-readable JSON report to file\n\
       --justifications <path>        JSON waiver manifest for justified uncovered items (repeatable)\n\
       --allow-unverified-offline-anchors\n\
                                      Permit source_anchor waivers when source files are absent offline\n\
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

pub(super) fn parse_percentage(s: &str, label: &str) -> Result<f64, String> {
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

pub fn validate_max_profraw_bytes(bytes: usize) -> Result<usize, String> {
    if !(MIN_PROFRAW_BYTES..=MAX_PROFRAW_BYTES_CEILING).contains(&bytes) {
        return Err(format!(
            "invalid --max-profraw-bytes '{bytes}': must be in {MIN_PROFRAW_BYTES}..={MAX_PROFRAW_BYTES_CEILING} bytes"
        ));
    }
    Ok(bytes)
}

pub(super) fn parse_max_profraw_bytes(s: &str) -> Result<usize, String> {
    let bytes = s.parse::<usize>().map_err(|e| {
        format!(
            "invalid --max-profraw-bytes '{s}': {e} (expected integer in {MIN_PROFRAW_BYTES}..={MAX_PROFRAW_BYTES_CEILING})"
        )
    })?;
    validate_max_profraw_bytes(bytes)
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
                cfg.target_explicit = true;
            }
            ArgToken::Flag {
                name: "--target-profile",
                inline_value,
            } => {
                let raw = parser.take_value("--target-profile", inline_value, None)?;
                let profile = lookup_target_profile(raw)?;
                cfg.target_profile = Some(profile.name.to_string());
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
                name: "--object",
                inline_value,
            } => {
                cfg.objects.push(PathBuf::from(parser.take_value(
                    "--object",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--profraw",
                inline_value,
            } => {
                cfg.profraw.push(PathBuf::from(parser.take_value(
                    "--profraw",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--profraw-dir",
                inline_value,
            } => {
                cfg.profraw_dirs.push(PathBuf::from(parser.take_value(
                    "--profraw-dir",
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
                    "gdb" => RunnerKind::Gdb,
                    "winidea" => RunnerKind::WinIdea,
                    "none" => RunnerKind::None,
                    other => {
                        return Err(format!(
                            "unknown runner '{other}' (expected qemu, gdb, winidea, or none)"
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
                cfg.qemu_bin_explicit = true;
            }
            ArgToken::Flag {
                name: "--qemu-machine",
                inline_value,
            } => {
                cfg.qemu_machine = Some(
                    parser
                        .take_value("--qemu-machine", inline_value, None)?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--qemu-cpu",
                inline_value,
            } => {
                cfg.qemu_cpu = parser
                    .take_value("--qemu-cpu", inline_value, None)?
                    .to_string();
                cfg.qemu_cpu_explicit = true;
            }
            ArgToken::Flag {
                name: "--gdb-target",
                inline_value,
            } => {
                cfg.gdb_target = Some(
                    parser
                        .take_value("--gdb-target", inline_value, None)?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--gdb-no-load",
                inline_value,
            } => {
                ArgParser::reject_value("--gdb-no-load", inline_value)?;
                cfg.gdb_no_load = true;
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
                name: "--max-profraw-bytes",
                inline_value,
            } => {
                let v = parser.take_value("--max-profraw-bytes", inline_value, None)?;
                cfg.max_profraw_bytes = parse_max_profraw_bytes(v)?;
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                cfg.toolchain_dir = Some(parser.take_toolchain_dir(name, inline_value)?);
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
                name: "--format",
                inline_value,
            } => {
                let raw = parser.take_value("--format", inline_value, None)?;
                for part in raw.split(',') {
                    let fmt = ReportFormat::parse(part.trim())?;
                    if !cfg.formats.contains(&fmt) {
                        cfg.formats.push(fmt);
                    }
                }
            }
            ArgToken::Flag {
                name: "--audit-bundle",
                inline_value,
            } => {
                cfg.audit_bundle = Some(PathBuf::from(parser.take_value(
                    "--audit-bundle",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--justifications",
                inline_value,
            } => {
                cfg.justifications.push(PathBuf::from(parser.take_value(
                    "--justifications",
                    inline_value,
                    None,
                )?));
            }
            ArgToken::Flag {
                name: "--allow-unverified-offline-anchors",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-unverified-offline-anchors", inline_value)?;
                cfg.allow_unverified_offline_anchors = true;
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
                cfg.mailbox_addr_explicit = true;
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

    cfg.apply_profile_defaults();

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

fn is_coverage_toolchain_root(
    path: &Path,
    source: rustauto_targets::toolchain::ToolchainSource,
) -> bool {
    let bin = path.join("bin");
    let has_cov_tools = bin.join("llvm-profdata").is_file() && bin.join("llvm-cov").is_file();
    let is_explicit = matches!(
        source,
        rustauto_targets::toolchain::ToolchainSource::CliFlag
            | rustauto_targets::toolchain::ToolchainSource::EnvVar(_)
    );
    if is_explicit {
        has_cov_tools
    } else {
        rustauto_targets::toolchain::is_toolchain_root(path) && has_cov_tools
    }
}

pub fn discover_toolchain(explicit: Option<&Path>) -> Result<ToolchainPaths, String> {
    let resolved = rustauto_targets::toolchain::discover_toolchain_root_with_predicate(
        explicit,
        is_coverage_toolchain_root,
    )
    .map_err(|err| err.to_string())?;
    Ok(toolchain_paths_from_root(resolved.root))
}

pub fn discover_toolchain_with_env<F>(
    ctx: &rustauto_targets::toolchain::ToolchainDiscoveryContext<'_>,
    get_env: F,
) -> Result<ToolchainPaths, String>
where
    F: Fn(&str) -> Option<String>,
{
    let resolved = rustauto_targets::toolchain::discover_toolchain_root_with_env(
        ctx,
        get_env,
        is_coverage_toolchain_root,
    )
    .map_err(|err| err.to_string())?;
    Ok(toolchain_paths_from_root(resolved.root))
}

pub(super) fn toolchain_paths_from_root(root: PathBuf) -> ToolchainPaths {
    let bin_dir = root.join("bin");
    ToolchainPaths {
        rustc: bin_dir.join("rustc"),
        llvm_profdata: bin_dir.join("llvm-profdata"),
        llvm_cov: bin_dir.join("llvm-cov"),
        llvm_nm: bin_dir.join("llvm-nm"),
        toolchain_dir: Some(root),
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

pub(super) fn normalize_lexical_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(super) fn same_file_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Resolve the starting directory for ancestor `.cargo/config(.toml)` discovery.
///
/// Uses the parent directory of `--manifest-path` when provided (resolved relative
/// to `cwd` when relative), or `cwd` otherwise.
pub fn cargo_config_start_dir(manifest_path: Option<&Path>, cwd: &Path) -> PathBuf {
    match manifest_path {
        Some(mp) => {
            let abs = if mp.is_absolute() {
                normalize_lexical_path(mp)
            } else {
                normalize_lexical_path(&cwd.join(mp))
            };
            if abs.is_dir() {
                abs
            } else {
                abs.parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| normalize_lexical_path(cwd))
            }
        }
        None => normalize_lexical_path(cwd),
    }
}

/// Discover Cargo config files along `start_dir`'s ancestor chain and `$CARGO_HOME`.
///
/// Returns existing config file paths ordered from highest precedence (nearest
/// directory) to lowest precedence (`$CARGO_HOME`). In each directory, `config.toml`
/// takes precedence over legacy `config`.
pub fn discover_cargo_config_paths<F>(start_dir: &Path, cwd: &Path, get_env: F) -> Vec<PathBuf>
where
    F: Fn(&str) -> Option<String>,
{
    let mut configs: Vec<PathBuf> = Vec::new();
    let start = normalize_lexical_path(start_dir);

    for ancestor in start.ancestors() {
        let cargo_dir = ancestor.join(".cargo");
        let toml_path = cargo_dir.join("config.toml");
        let legacy_path = cargo_dir.join("config");
        let chosen = if toml_path.is_file() {
            Some(toml_path)
        } else if legacy_path.is_file() {
            Some(legacy_path)
        } else {
            None
        };
        if let Some(path) = chosen
            && !configs
                .iter()
                .any(|existing| same_file_path(existing, &path))
        {
            configs.push(path);
        }
    }

    let cargo_home = get_env("CARGO_HOME")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(|v| {
            let p = PathBuf::from(v);
            if p.is_absolute() {
                normalize_lexical_path(&p)
            } else {
                normalize_lexical_path(&cwd.join(p))
            }
        })
        .or_else(|| {
            get_env("HOME")
                .or_else(|| get_env("USERPROFILE"))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(|home| normalize_lexical_path(&PathBuf::from(home).join(".cargo")))
        });

    if let Some(home_dir) = cargo_home {
        let toml_path = home_dir.join("config.toml");
        let legacy_path = home_dir.join("config");
        let chosen = if toml_path.is_file() {
            Some(toml_path)
        } else if legacy_path.is_file() {
            Some(legacy_path)
        } else {
            None
        };
        if let Some(path) = chosen
            && !configs
                .iter()
                .any(|existing| same_file_path(existing, &path))
        {
            configs.push(path);
        }
    }

    configs
}

/// Strip a `# ...` TOML comment outside of single- or double-quoted strings.
pub(super) fn strip_toml_comment(raw_line: &str) -> &str {
    let bytes = raw_line.as_bytes();
    let mut in_double = false;
    let mut in_single = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if in_double => {
                i += 2;
                continue;
            }
            b'"' if !in_single => in_double = !in_double,
            b'\'' if !in_double => in_single = !in_single,
            b'#' if !in_double && !in_single => return &raw_line[..i],
            _ => {}
        }
        i += 1;
    }
    raw_line
}

pub(super) fn parse_toml_section_inner(line: &str) -> Option<&str> {
    if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
        Some(line[1..line.len() - 1].trim())
    } else {
        None
    }
}

const MAX_CFG_DEPTH: usize = 64;

/// Target `cfg(...)` facts used to evaluate Cargo `[target.'cfg(...)']` tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TargetCfgFacts {
    flags: BTreeSet<String>,
    values: BTreeMap<String, BTreeSet<String>>,
}

impl TargetCfgFacts {
    /// Insert a bare cfg flag (e.g. `unix`, `windows`).
    pub fn insert_flag(&mut self, flag: impl Into<String>) {
        self.flags.insert(flag.into());
    }

    /// Insert a key-value cfg entry (e.g. `target_os = "none"`).
    pub fn insert_kv(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values
            .entry(key.into())
            .or_default()
            .insert(value.into());
    }

    /// Returns `true` if a bare cfg flag is present.
    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }

    /// Returns `true` if `key = "value"` is present in these cfg facts.
    pub fn matches_kv(&self, key: &str, value: &str) -> bool {
        self.values
            .get(key)
            .is_some_and(|vals| vals.contains(value))
    }

    /// Returns `true` if neither flags nor key-value pairs were populated.
    pub fn is_empty(&self) -> bool {
        self.flags.is_empty() && self.values.is_empty()
    }

    /// Parse `rustc --print cfg --target <target>` stdout into [`TargetCfgFacts`].
    pub fn from_rustc_output(output: &str) -> Self {
        let mut facts = Self::default();
        for raw_line in output.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some((raw_key, raw_val)) = line.split_once('=') {
                let key = raw_key.trim();
                let val_part = raw_val.trim();
                if key.is_empty() {
                    continue;
                }
                let val = if let Some((decoded, rest)) = parse_toml_string_literal(val_part)
                    && rest.trim().is_empty()
                {
                    decoded
                } else {
                    val_part.to_string()
                };
                facts.insert_kv(key, val);
            } else {
                facts.insert_flag(line);
            }
        }
        facts
    }

    /// Derive baseline cfg facts from a target triple when `rustc` is unavailable.
    pub fn from_target_triple(target: &str) -> Self {
        let mut facts = Self::default();
        let triple = if target.ends_with(".json") {
            Path::new(target)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(target)
        } else {
            target
        };

        let parts: Vec<&str> = triple.split('-').filter(|p| !p.is_empty()).collect();
        let (raw_arch, vendor, raw_os, tail) = match parts.as_slice() {
            [arch @ ("tricore" | "rh850"), _cpu, vendor, os, tail] => (*arch, *vendor, *os, *tail),
            [arch, vendor, os, tail, ..] => (*arch, *vendor, *os, *tail),
            [arch, "none", tail] => (*arch, "unknown", "none", *tail),
            [arch, vendor, os] => (*arch, *vendor, *os, ""),
            [arch, os] => (*arch, "unknown", *os, ""),
            [arch] => (*arch, "unknown", "unknown", ""),
            [] => ("unknown", "unknown", "unknown", ""),
        };

        let arch = match raw_arch {
            "i386" | "i586" | "i686" => "x86",
            a if a.starts_with("thumb") || a.starts_with("armv") => "arm",
            a if a.starts_with("riscv32") => "riscv32",
            a if a.starts_with("riscv64") => "riscv64",
            other => other,
        };
        let os = match raw_os {
            "darwin" => "macos",
            other => other,
        };
        let (env, abi) = match tail {
            "" | "elf" => ("", ""),
            "eabi" | "eabihf" | "ccrh" | "sim" | "macabi" => ("", tail),
            "gnueabi" => ("gnu", "eabi"),
            "gnueabihf" => ("gnu", "eabihf"),
            "musleabi" => ("musl", "eabi"),
            "musleabihf" => ("musl", "eabihf"),
            "gnu" | "musl" | "msvc" | "sgx" | "uclibc" | "newlib" => (tail, ""),
            other => (other, ""),
        };
        let endian = match arch {
            "powerpc" | "powerpc64" | "s390x" | "mips" | "mips64" | "sparc" | "sparc64"
            | "m68k" => "big",
            _ => "little",
        };
        let pointer_width = match arch {
            "x86_64" | "aarch64" | "riscv64" | "powerpc64" | "mips64" | "s390x" | "sparc64"
            | "loongarch64" | "wasm64" => "64",
            "avr" | "msp430" => "16",
            _ => "32",
        };

        facts.insert_kv("target_arch", arch);
        facts.insert_kv("target_vendor", vendor);
        facts.insert_kv("target_os", os);
        facts.insert_kv("target_env", env);
        facts.insert_kv("target_abi", abi);
        facts.insert_kv("target_endian", endian);
        facts.insert_kv("target_pointer_width", pointer_width);

        match os {
            "windows" => {
                facts.insert_flag("windows");
                facts.insert_kv("target_family", "windows");
            }
            "linux" | "macos" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" | "android"
            | "ios" => {
                facts.insert_flag("unix");
                facts.insert_kv("target_family", "unix");
            }
            _ => {}
        }

        facts
    }

    /// Resolve cfg facts by invoking `rustc --print cfg --target <target>` when
    /// `rustc` exists on disk, falling back to triple-derived facts otherwise.
    pub fn resolve(target: &str, rustc: &Path, cwd: &Path) -> Self {
        if rustc.is_file()
            && let Ok(output) = Command::new(rustc)
                .current_dir(cwd)
                .args(["--print", "cfg", "--target", target])
                .output()
            && output.status.success()
        {
            let parsed = Self::from_rustc_output(&String::from_utf8_lossy(&output.stdout));
            if !parsed.is_empty() {
                return parsed;
            }
        }
        Self::from_target_triple(target)
    }
}

struct CfgParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> CfgParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn remaining(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn skip_ws(&mut self) {
        let trimmed = self.remaining().trim_start();
        self.pos = self.src.len() - trimmed.len();
    }

    fn peek_byte(&mut self) -> Option<u8> {
        self.skip_ws();
        self.src.as_bytes().get(self.pos).copied()
    }

    fn consume_char(&mut self, expected: char) -> bool {
        self.skip_ws();
        if self.remaining().starts_with(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn parse_ident(&mut self) -> Result<&'a str, String> {
        self.skip_ws();
        let start = self.pos;
        let bytes = self.src.as_bytes();
        let Some(&first) = bytes.get(start) else {
            return Err("unexpected end of cfg expression".to_string());
        };
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return Err(format!(
                "expected identifier in cfg expression near `{}`",
                self.remaining()
            ));
        }
        self.pos += 1;
        while let Some(&b) = bytes.get(self.pos) {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(&self.src[start..self.pos])
    }

    fn parse_string_literal(&mut self) -> Result<String, String> {
        self.skip_ws();
        let rem = self.remaining();
        if !rem.starts_with('"') {
            return Err(format!("expected double-quoted string value near `{rem}`"));
        }
        let Some((val, after)) = parse_toml_string_literal(rem) else {
            return Err("unterminated string literal in cfg expression".to_string());
        };
        self.pos = self.src.len() - after.len();
        Ok(val)
    }

    fn eval_predicate(&mut self, facts: &TargetCfgFacts, depth: usize) -> Result<bool, String> {
        if depth > MAX_CFG_DEPTH {
            return Err("cfg expression nesting exceeds maximum depth".to_string());
        }
        let ident = self.parse_ident()?;
        match ident {
            "all" | "any" => {
                if !self.consume_char('(') {
                    return Err(format!("expected `(` after `{ident}`"));
                }
                let is_all = ident == "all";
                let mut result = is_all;
                if self.consume_char(')') {
                    return Ok(result);
                }
                loop {
                    let item = self.eval_predicate(facts, depth + 1)?;
                    if is_all {
                        result &= item;
                    } else {
                        result |= item;
                    }
                    if self.consume_char(',') {
                        if self.consume_char(')') {
                            break;
                        }
                    } else if self.consume_char(')') {
                        break;
                    } else {
                        return Err(format!(
                            "expected `,` or `)` in `{ident}(...)` near `{}`",
                            self.remaining()
                        ));
                    }
                }
                Ok(result)
            }
            "not" => {
                if !self.consume_char('(') {
                    return Err("expected `(` after `not`".to_string());
                }
                let inner = self.eval_predicate(facts, depth + 1)?;
                if !self.consume_char(')') {
                    return Err(format!(
                        "expected `)` after `not(...)` predicate near `{}`",
                        self.remaining()
                    ));
                }
                Ok(!inner)
            }
            key => {
                if self.consume_char('=') {
                    let value = self.parse_string_literal()?;
                    Ok(facts.matches_kv(key, &value))
                } else {
                    Ok(facts.has_flag(key))
                }
            }
        }
    }
}

fn is_cfg_predicate_key(key: &str) -> bool {
    let trimmed = key.trim();
    trimmed
        .strip_prefix("cfg")
        .is_some_and(|rest| rest.trim_start().starts_with('('))
}

/// Evaluate a Cargo `cfg(...)` predicate string against [`TargetCfgFacts`].
pub(super) fn eval_cfg_predicate(expr: &str, facts: &TargetCfgFacts) -> Result<bool, String> {
    let mut parser = CfgParser::new(expr);
    let head = parser.parse_ident()?;
    if head != "cfg" {
        return Err(format!("expected `cfg(...)`, found `{head}`"));
    }
    if !parser.consume_char('(') {
        return Err("expected `(` after `cfg`".to_string());
    }
    let result = parser.eval_predicate(facts, 0)?;
    if !parser.consume_char(')') {
        return Err(format!(
            "expected closing `)` in cfg expression near `{}`",
            parser.remaining()
        ));
    }
    if parser.peek_byte().is_some() {
        return Err(format!(
            "unexpected trailing tokens after cfg expression: `{}`",
            parser.remaining()
        ));
    }
    Ok(result)
}

pub(super) fn section_matches_target_with_cfg(
    inner: &str,
    target: &str,
    cfg_facts: &TargetCfgFacts,
) -> Result<bool, String> {
    let Some(after_target) = inner.strip_prefix("target") else {
        return Ok(false);
    };
    let after_target_ws = after_target.trim_start();
    let Some(rest) = after_target_ws.strip_prefix('.').map(str::trim) else {
        return Ok(false);
    };
    if rest.is_empty() {
        return Ok(false);
    }

    if rest.starts_with('"') || rest.starts_with('\'') {
        let Some((decoded_key, trailing)) = parse_toml_string_literal(rest) else {
            let trimmed_unquoted = rest.trim_start_matches(['"', '\'']);
            if is_cfg_predicate_key(trimmed_unquoted) {
                return Err("unterminated quoted cfg target header".to_string());
            }
            return Ok(false);
        };
        if !trailing.trim().is_empty() {
            // Reject subtables such as `[target.'cfg(...)'.env]` or trailing tokens.
            return Ok(false);
        }
        if decoded_key == target {
            return Ok(true);
        }
        if is_cfg_predicate_key(&decoded_key) {
            return eval_cfg_predicate(&decoded_key, cfg_facts);
        }
        return Ok(false);
    }

    Ok(rest == target)
}

/// Match `key = <value>` on a trimmed TOML line, ensuring `key` is not merely a
/// prefix of a longer identifier such as `target-dir`.
pub(super) fn strip_toml_key_assignment<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
        return None;
    }
    rest.trim_start().strip_prefix('=').map(str::trim_start)
}

/// Parse the first single- or double-quoted TOML string from `s`, returning the
/// decoded string and the remaining unconsumed slice.
pub(super) fn parse_toml_string_literal(s: &str) -> Option<(String, &str)> {
    let bytes = s.as_bytes();
    let quote = *bytes.first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut val = Vec::new();
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if quote == b'"' && b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            val.push(bytes[i]);
            i += 1;
            continue;
        }
        if b == quote {
            let decoded = String::from_utf8(val).ok()?;
            return Some((decoded, &s[i + 1..]));
        }
        val.push(b);
        i += 1;
    }
    None
}

/// Parse `[build] target = "..."` (or the first element of `[build] target = [...]`)
/// from a Cargo config string.
pub fn parse_build_target_from_config(config_toml: &str) -> Option<String> {
    let mut in_build = false;
    let mut in_target_array = false;

    for raw_line in config_toml.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if !in_target_array && let Some(inner) = parse_toml_section_inner(line) {
            in_build = inner == "build";
            continue;
        }
        if !in_build {
            continue;
        }

        let scan_str = if !in_target_array {
            let Some(after_eq) = strip_toml_key_assignment(line, "target") else {
                continue;
            };
            if let Some((val, _)) = parse_toml_string_literal(after_eq) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
                continue;
            }
            if let Some(after_br) = after_eq.strip_prefix('[') {
                in_target_array = true;
                after_br
            } else {
                continue;
            }
        } else {
            line
        };

        let mut rest = scan_str;
        while !rest.is_empty() {
            let trimmed = rest.trim_start();
            if trimmed.starts_with(']') {
                in_target_array = false;
                break;
            }
            if let Some((val, after)) = parse_toml_string_literal(trimmed) {
                let val_trimmed = val.trim();
                if !val_trimmed.is_empty() {
                    return Some(val_trimmed.to_string());
                }
                rest = after;
            } else if let Some(next_idx) = trimmed.find(['"', '\'', ']']) {
                rest = &trimmed[next_idx..];
            } else {
                break;
            }
        }
    }

    None
}

/// Resolve the effective target triple following Cargo precedence:
/// 1. Explicit `--target` on `cfg`
/// 2. `CARGO_BUILD_TARGET` environment variable
/// 3. `[build] target` from the nearest ancestor `.cargo/config.toml` or `.cargo/config`
///    (and `$CARGO_HOME/config.toml` or `$CARGO_HOME/config`)
/// 4. [`DEFAULT_TARGET`]
pub fn resolve_cargo_config_target_with_env<F>(cfg: &CliConfig, cwd: &Path, get_env: F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    if cfg.has_explicit_target() {
        return cfg.target.clone();
    }
    if let Some(env_target) = get_env("CARGO_BUILD_TARGET")
        && !env_target.trim().is_empty()
    {
        return env_target.trim().to_string();
    }
    let start_dir = cargo_config_start_dir(cfg.manifest_path.as_deref(), cwd);
    for config_path in discover_cargo_config_paths(&start_dir, cwd, get_env) {
        if let Ok(config_txt) = fs::read_to_string(&config_path)
            && let Some(target) = parse_build_target_from_config(&config_txt)
        {
            return target;
        }
    }
    DEFAULT_TARGET.to_string()
}

/// Convert a target triple to Cargo's `CARGO_TARGET_<UPPER_TRIPLE>_RUSTFLAGS` env var name.
pub fn target_rustflags_env_var(target: &str) -> String {
    let upper: String = target
        .chars()
        .map(|c| match c {
            '-' | '.' => '_',
            other => other.to_ascii_uppercase(),
        })
        .collect();
    format!("CARGO_TARGET_{upper}_RUSTFLAGS")
}

/// Parse `rustflags = [...]` (or `rustflags = "..."`) under `[build]`,
/// `[target.<triple>]`, and `[target.'cfg(...)']` (unquoted, double-quoted, or
/// single-quoted) from a `.cargo/config.toml` string so invoking `cargo build`
/// with `CARGO_ENCODED_RUSTFLAGS` does not discard project linker scripts or
/// global flags.
pub fn parse_target_rustflags_from_config(config_toml: &str, target: &str) -> Vec<String> {
    let cfg_facts = TargetCfgFacts::from_target_triple(target);
    parse_target_rustflags_from_config_with_cfg(config_toml, target, &cfg_facts)
}

/// Like [`parse_target_rustflags_from_config`], but evaluates `[target.'cfg(...)']`
/// headers against pre-resolved [`TargetCfgFacts`].
pub fn parse_target_rustflags_from_config_with_cfg(
    config_toml: &str,
    target: &str,
    cfg_facts: &TargetCfgFacts,
) -> Vec<String> {
    let mut in_section = false;
    let mut in_array = false;
    let mut flags = Vec::new();

    for raw_line in config_toml.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if !in_array && let Some(inner) = parse_toml_section_inner(line) {
            in_section = if inner == "build" {
                true
            } else {
                match section_matches_target_with_cfg(inner, target, cfg_facts) {
                    Ok(matched) => matched,
                    Err(err) => {
                        eprintln!(
                            "cargo-rustauto-cov: warning: ignoring invalid target cfg header [{inner}]: {err}"
                        );
                        false
                    }
                }
            };
            continue;
        }
        if !in_section {
            continue;
        }
        let scan_str = if !in_array {
            let Some(after_eq) = strip_toml_key_assignment(line, "rustflags") else {
                continue;
            };
            if let Some(after_br) = after_eq.strip_prefix('[') {
                in_array = true;
                after_br
            } else if let Some((val, _)) = parse_toml_string_literal(after_eq) {
                flags.extend(val.split_whitespace().map(str::to_string));
                continue;
            } else {
                continue;
            }
        } else {
            line
        };

        let mut rest = scan_str;
        while !rest.is_empty() {
            let trimmed = rest.trim_start();
            if trimmed.starts_with(']') {
                in_array = false;
                break;
            }
            if let Some((val, after)) = parse_toml_string_literal(trimmed) {
                flags.push(val);
                rest = after;
            } else if let Some(next_idx) = trimmed.find(['"', '\'', ']']) {
                rest = &trimmed[next_idx..];
            } else {
                break;
            }
        }
    }

    flags
}

/// Construct the `cargo build` command used for MC/DC instrumentation.
///
/// Injects stabilized `-C instrument-coverage=mcdc -C opt-level=0 -g` into `RUSTFLAGS`
/// (zero unstable `-Z` flags) and exports `RUSTAUTO_COV_MODE=mcdc` so `rustauto-cc`
/// build scripts automatically instrument C and C++ translation units.
pub fn build_cargo_mcdc_command(cfg: &CliConfig, tc: &ToolchainPaths) -> Command {
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    build_cargo_mcdc_command_with_env(cfg, tc, &cwd, |k| env::var(k).ok())
}

/// Deterministic version of [`build_cargo_mcdc_command`] using an explicit working
/// directory and environment lookup closure.
pub fn build_cargo_mcdc_command_with_env<F>(
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    cwd: &Path,
    get_env: F,
) -> Command
where
    F: Fn(&str) -> Option<String>,
{
    let cargo = get_env("CARGO").unwrap_or_else(|| "cargo".to_string());
    let effective_target = resolve_cargo_config_target_with_env(cfg, cwd, &get_env);
    let mut cmd = Command::new(&cargo);
    cmd.args([
        "build",
        "--message-format=json",
        "--target",
        &effective_target,
    ]);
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

    // Preserve any `[build]`, `[target.<triple>]`, and `[target.'cfg(...)']`
    // rustflags defined across the ancestor `.cargo/config(.toml)` and
    // `$CARGO_HOME` hierarchy because setting `CARGO_ENCODED_RUSTFLAGS`
    // overrides Cargo config rustflags.
    let cfg_facts = TargetCfgFacts::resolve(&effective_target, &tc.rustc, cwd);
    let start_dir = cargo_config_start_dir(cfg.manifest_path.as_deref(), cwd);
    let config_paths = discover_cargo_config_paths(&start_dir, cwd, &get_env);
    let mut flag_parts: Vec<String> = Vec::new();
    for config_path in config_paths.iter().rev() {
        if let Ok(config_txt) = fs::read_to_string(config_path) {
            flag_parts.extend(parse_target_rustflags_from_config_with_cfg(
                &config_txt,
                &effective_target,
                &cfg_facts,
            ));
        }
    }
    let target_env_var = target_rustflags_env_var(&effective_target);
    if let Some(target_flags) = get_env(&target_env_var)
        && !target_flags.trim().is_empty()
    {
        flag_parts.extend(target_flags.split_whitespace().map(str::to_string));
    }
    if let Some(encoded) = get_env("CARGO_ENCODED_RUSTFLAGS")
        && !encoded.is_empty()
    {
        for part in encoded.split('\x1f') {
            if !part.is_empty() {
                flag_parts.push(part.to_string());
            }
        }
    } else if let Some(existing_flags) = get_env("RUSTFLAGS")
        && !existing_flags.trim().is_empty()
    {
        flag_parts.extend(existing_flags.split_whitespace().map(str::to_string));
    }
    // Inject stabilized MC/DC instrumentation flags with ZERO unstable `-Z` flags.
    flag_parts.extend([
        "-C".to_string(),
        "instrument-coverage=mcdc".to_string(),
        "-C".to_string(),
        "opt-level=0".to_string(),
        "-g".to_string(),
    ]);
    cmd.env("CARGO_ENCODED_RUSTFLAGS", flag_parts.join("\x1f"));
    cmd.env_remove("RUSTFLAGS");
    cmd.env_remove(&target_env_var);
    // Signal MC/DC coverage mode to Cargo build scripts (e.g. `rustauto-cc`).
    cmd.env(ENV_RUSTAUTO_COV_MODE, "mcdc");
    if tc.rustc.is_file() {
        cmd.env("RUSTC", &tc.rustc);
    }
    cmd
}

/// Build the target Cargo crate with the stabilized `-C instrument-coverage=mcdc` flag
/// and zero `-Z` flags, propagating `RUSTAUTO_COV_MODE=mcdc` to `rustauto-cc` build scripts.
pub fn build_cargo_mcdc(cfg: &CliConfig, tc: &ToolchainPaths) -> Result<PathBuf, String> {
    let mut cmd = build_cargo_mcdc_command(cfg, tc);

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
