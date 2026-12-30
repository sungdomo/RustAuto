use rustauto_targets::Architecture;
use rustauto_targets::cli::{ArgParser, ArgToken};
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub const DEFAULT_TARGET: &str = "tricore-tc162-unknown-none-eabi";
pub const DEFAULT_MIN_MCDC: f64 = 100.0;
pub const DEFAULT_HALT_SYMBOL: &str = "_halt";
pub const DEFAULT_BUF_SYMBOL: &str = "g_prof_buf";
pub const DEFAULT_HIL_MAILBOX_ADDR: u32 = 0x7003_0000;
pub const RH850_U2B24E_MAILBOX_ADDR: u32 = 0xFDE0_0000;
pub const ENV_RUSTAUTO_COV_MODE: &str = "RUSTAUTO_COV_MODE";
pub const ENV_RUSTAUTO_GDB_TARGET: &str = "RUSTAUTO_GDB_TARGET";

/// Canonical TC4D9XP RAM windows `[lo, hi)` matching `scripts/elf32_util.py`.
pub const TC4D9_PSPR0_RANGE: (u32, u32) = (0x7010_0000, 0x7011_0000);
pub const TC4D9_DSPR0_RANGE: (u32, u32) = (0x7001_0000, 0x7003_8000);

/// Canonical AURIX TC3xx CPU0 RAM windows `[lo, hi)` matching `bsp/tricore-tc3xx/memory.x`.
pub const TC3XX_PSPR0_RANGE: (u32, u32) = (0x7010_0000, 0x7011_0000);
pub const TC3XX_DSPR0_RANGE: (u32, u32) = (0x7000_0000, 0x7003_C000);

/// Canonical Renesas RH850/U2B24E RAM windows `[lo, hi)` matching `scripts/elf32_util.py`
/// and `scripts/hil-u2b24e.py`.
pub const U2B24E_LOCAL_RAM_RANGE: (u32, u32) = (0xFDE0_0000, 0xFDE1_0000);
pub const U2B24E_CLUSTER_RAM_RANGE: (u32, u32) = (0xFE00_0000, 0xFE06_0000);

const WINIDEA_MAILBOX_SIZE: u32 = 16;
const WINIDEA_MAILBOX_MAGIC: u32 = 0xC0DE_0010;

/// How QEMU GDB-RSP retrieves the dumped `.profraw` byte length after hitting `_halt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QemuLengthStrategy {
    /// Read TriCore `$d2` from the GDB-RSP `g` register packet.
    TriCoreRegD2,
    /// Read a 32-bit little-endian byte length from a named ELF symbol (e.g. `g_prof_len`)
    /// or fall back to the target's HIL mailbox header `[magic, size, reserved, ok]`.
    SymbolOrMailbox { len_symbol: &'static str },
}

/// Built-in target extraction profile describing RAM windows, HIL registers/mailbox,
/// and QEMU GDB-RSP settings for a supported microcontroller family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetProfile {
    pub name: &'static str,
    pub arch: Architecture,
    pub expected_elf_machine: u16,
    pub ram_windows: &'static [(u32, u32)],
    pub default_mailbox_addr: u32,
    pub winidea_startup_regs: &'static [(&'static str, u32)],
    pub default_qemu_bin: &'static str,
    pub default_qemu_machine: &'static str,
    pub default_qemu_cpu: &'static str,
    pub upstream_qemu_supported: bool,
    pub qemu_breakpoint_kind: u8,
    pub qemu_length_strategy: QemuLengthStrategy,
}

const TC4D9XP_RAM_WINDOWS: &[(u32, u32)] = &[TC4D9_PSPR0_RANGE, TC4D9_DSPR0_RANGE];
const TC3XX_RAM_WINDOWS: &[(u32, u32)] = &[TC3XX_PSPR0_RANGE, TC3XX_DSPR0_RANGE];
const U2B24E_RAM_WINDOWS: &[(u32, u32)] = &[U2B24E_LOCAL_RAM_RANGE, U2B24E_CLUSTER_RAM_RANGE];
const TRICORE_STARTUP_REGS: &[(&str, u32)] = &[("PSW", 0x0000_0B80)];
const RH850_STARTUP_REGS: &[(&str, u32)] = &[];

pub const TC4D9XP_PROFILE: TargetProfile = TargetProfile {
    name: "tc4d9xp",
    arch: Architecture::TriCore,
    expected_elf_machine: rustauto_elf::EM_TRICORE,
    ram_windows: TC4D9XP_RAM_WINDOWS,
    default_mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
    winidea_startup_regs: TRICORE_STARTUP_REGS,
    default_qemu_bin: "qemu-system-tricore",
    default_qemu_machine: "tricore_testboard",
    default_qemu_cpu: "tc49x",
    upstream_qemu_supported: true,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::TriCoreRegD2,
};

pub const TC3XX_PROFILE: TargetProfile = TargetProfile {
    name: "tc3xx",
    arch: Architecture::TriCore,
    expected_elf_machine: rustauto_elf::EM_TRICORE,
    ram_windows: TC3XX_RAM_WINDOWS,
    default_mailbox_addr: DEFAULT_HIL_MAILBOX_ADDR,
    winidea_startup_regs: TRICORE_STARTUP_REGS,
    default_qemu_bin: "qemu-system-tricore",
    default_qemu_machine: "tricore_testboard",
    default_qemu_cpu: "tc37x",
    upstream_qemu_supported: true,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::TriCoreRegD2,
};

pub const RH850_U2B24E_PROFILE: TargetProfile = TargetProfile {
    name: "rh850-u2b24e",
    arch: Architecture::Rh850,
    expected_elf_machine: rustauto_elf::EM_V800,
    ram_windows: U2B24E_RAM_WINDOWS,
    default_mailbox_addr: RH850_U2B24E_MAILBOX_ADDR,
    winidea_startup_regs: RH850_STARTUP_REGS,
    default_qemu_bin: "qemu-system-rh850",
    default_qemu_machine: "rh850-u2b24e",
    default_qemu_cpu: "rh850g4mh",
    upstream_qemu_supported: false,
    qemu_breakpoint_kind: 2,
    qemu_length_strategy: QemuLengthStrategy::SymbolOrMailbox {
        len_symbol: "g_prof_len",
    },
};

pub const TARGET_PROFILES: &[&TargetProfile] =
    &[&TC4D9XP_PROFILE, &TC3XX_PROFILE, &RH850_U2B24E_PROFILE];

/// Look up a built-in [`TargetProfile`] by profile name or canonical alias.
pub fn lookup_target_profile(name: &str) -> Result<&'static TargetProfile, String> {
    match name.trim().to_ascii_lowercase().as_str() {
        "tc4d9xp" | "tc4d9" | "tc4xx" | "tc49x" => Ok(&TC4D9XP_PROFILE),
        "tc3xx" | "tc37x" | "tc39x" => Ok(&TC3XX_PROFILE),
        "rh850-u2b24e" | "u2b24e" | "rh850" => Ok(&RH850_U2B24E_PROFILE),
        other => Err(format!(
            "unknown target profile '{other}' (expected one of: tc4d9xp, tc3xx, rh850-u2b24e)"
        )),
    }
}

/// Resolve the active [`TargetProfile`] from an optional explicit `--target-profile`
/// override or automatically from the `--target` triple.
pub fn resolve_target_profile(
    target: &str,
    explicit_profile: Option<&str>,
) -> Result<&'static TargetProfile, String> {
    if let Some(profile_name) = explicit_profile {
        return lookup_target_profile(profile_name);
    }
    let lowered = target.trim().to_ascii_lowercase();
    if lowered.starts_with("tricore-tc18") {
        Ok(&TC4D9XP_PROFILE)
    } else if lowered.starts_with("tricore-tc162") || lowered.starts_with("tricore") {
        Ok(&TC3XX_PROFILE)
    } else if lowered.starts_with("rh850") {
        Ok(&RH850_U2B24E_PROFILE)
    } else {
        Err(format!(
            "cannot infer target extraction profile for target '{target}' (specify --target-profile tc4d9xp|tc3xx|rh850-u2b24e)"
        ))
    }
}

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
    Gdb,
    WinIdea,
    None,
}

impl RunnerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::Gdb => "gdb",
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
    pub toolchain_dir: Option<PathBuf>,
    pub out_dir: PathBuf,
    pub thresholds: ThresholdConfig,
    pub json_stdout: bool,
    pub json_out: Option<PathBuf>,
    pub formats: Vec<ReportFormat>,
    pub audit_bundle: Option<PathBuf>,
    pub ignore_filename_regex: Vec<String>,
    pub winidea: WinIdeaConfig,
    target_explicit: bool,
    qemu_bin_explicit: bool,
    qemu_cpu_explicit: bool,
    mailbox_addr_explicit: bool,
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
            toolchain_dir: None,
            out_dir: PathBuf::from("target/rustauto-cov"),
            thresholds: ThresholdConfig::default(),
            json_stdout: false,
            json_out: None,
            formats: Vec::new(),
            audit_bundle: None,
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

fn parse_gdb_port(port_str: &str) -> Result<u16, String> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "invalid port '{port_str}' in GDB target (expected 1..=65535)"
        ));
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| format!("invalid port '{port_str}' in GDB target (expected 1..=65535)"))?;
    if port == 0 {
        return Err("invalid port '0' in GDB target (expected 1..=65535)".to_string());
    }
    Ok(port)
}

fn is_valid_ipv6_addr(addr: &str) -> bool {
    if addr.is_empty() || !addr.contains(':') {
        return false;
    }
    let (host, zone) = match addr.split_once('%') {
        Some((h, z)) => (h, Some(z)),
        None => (addr, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.')
    {
        return false;
    }
    if let Some(z) = zone
        && (z.is_empty()
            || !z
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')))
    {
        return false;
    }
    true
}

/// Validate a remote TCP GDB server address (`<host>:<port>`, `:<port>`, or
/// `[<ipv6>]:<port>`) and return a normalized address suitable for TCP connection.
pub fn parse_gdb_tcp_target(target: &str) -> Result<String, String> {
    if target.is_empty() {
        return Err("GDB target must not be empty (expected <host>:<port>)".to_string());
    }
    if target.starts_with('|') {
        return Err("GDB pipe targets starting with '|' are not supported over TCP".to_string());
    }
    if target
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || !c.is_ascii())
    {
        return Err(
            "GDB target must not contain whitespace, newlines, or control characters".to_string(),
        );
    }

    if let Some(rest) = target.strip_prefix('[') {
        let Some((addr, port_str)) = rest.split_once("]:") else {
            return Err(format!(
                "invalid IPv6 GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        };
        if !is_valid_ipv6_addr(addr) {
            return Err(format!(
                "invalid IPv6 address in GDB target '{target}' (expected [ipv6]:<port>)"
            ));
        }
        let port = parse_gdb_port(port_str)?;
        return Ok(format!("[{addr}]:{port}"));
    }

    if let Some((host, port_str)) = target.split_once(':') {
        if port_str.contains(':') {
            return Err(format!(
                "invalid GDB target '{target}' (use [ipv6]:<port> for IPv6 addresses)"
            ));
        }
        let port = parse_gdb_port(port_str)?;
        if host.is_empty() {
            return Ok(format!("127.0.0.1:{port}"));
        }
        if host.starts_with('-')
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(format!(
                "invalid host '{host}' in GDB target '{target}' (expected <host>:<port> or [ipv6]:<port>)"
            ));
        }
        return Ok(format!("{host}:{port}"));
    }

    Err(format!(
        "invalid GDB target '{target}' (expected <host>:<port> or [ipv6]:<port>)"
    ))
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

pub fn discover_toolchain(explicit: Option<&Path>) -> Result<ToolchainPaths, String> {
    let resolved = rustauto_targets::toolchain::discover_toolchain_root(explicit)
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
    let resolved =
        rustauto_targets::toolchain::discover_toolchain_root_with_env(ctx, get_env, |path, _| {
            rustauto_targets::toolchain::is_toolchain_root(path)
        })
        .map_err(|err| err.to_string())?;
    Ok(toolchain_paths_from_root(resolved.root))
}

fn toolchain_paths_from_root(root: PathBuf) -> ToolchainPaths {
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

fn normalize_lexical_path(path: &Path) -> PathBuf {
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

fn same_file_path(a: &Path, b: &Path) -> bool {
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
fn strip_toml_comment(raw_line: &str) -> &str {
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

fn parse_toml_section_inner(line: &str) -> Option<&str> {
    if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
        Some(line[1..line.len() - 1].trim())
    } else {
        None
    }
}

fn section_matches_target(inner: &str, target: &str) -> bool {
    let Some(dot) = inner.find('.') else {
        return false;
    };
    if inner[..dot].trim() != "target" {
        return false;
    }
    let rest = inner[dot + 1..].trim();
    if rest == target {
        return true;
    }
    if let Some(unquoted) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return unquoted == target;
    }
    if let Some(unquoted) = rest.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return unquoted == target;
    }
    false
}

/// Match `key = <value>` on a trimmed TOML line, ensuring `key` is not merely a
/// prefix of a longer identifier such as `target-dir`.
fn strip_toml_key_assignment<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '=') {
        return None;
    }
    rest.trim_start().strip_prefix('=').map(str::trim_start)
}

/// Parse the first single- or double-quoted TOML string from `s`, returning the
/// decoded string and the remaining unconsumed slice.
fn parse_toml_string_literal(s: &str) -> Option<(String, &str)> {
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

/// Parse `rustflags = [...]` (or `rustflags = "..."`) under `[build]` and
/// `[target.<triple>]` (unquoted, double-quoted, or single-quoted) from a
/// `.cargo/config.toml` string so invoking `cargo build` with `CARGO_ENCODED_RUSTFLAGS`
/// does not discard project linker scripts or global flags.
pub fn parse_target_rustflags_from_config(config_toml: &str, target: &str) -> Vec<String> {
    let mut in_section = false;
    let mut in_array = false;
    let mut flags = Vec::new();

    for raw_line in config_toml.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if !in_array && let Some(inner) = parse_toml_section_inner(line) {
            in_section = inner == "build" || section_matches_target(inner, target);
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

    // Preserve any `[build]` / `[target.<triple>]` rustflags defined across the
    // ancestor `.cargo/config(.toml)` and `$CARGO_HOME` hierarchy because setting
    // `CARGO_ENCODED_RUSTFLAGS` overrides Cargo config rustflags.
    let start_dir = cargo_config_start_dir(cfg.manifest_path.as_deref(), cwd);
    let config_paths = discover_cargo_config_paths(&start_dir, cwd, &get_env);
    let mut flag_parts: Vec<String> = Vec::new();
    for config_path in config_paths.iter().rev() {
        if let Ok(config_txt) = fs::read_to_string(config_path) {
            flag_parts.extend(parse_target_rustflags_from_config(
                &config_txt,
                &effective_target,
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

fn parse_llvm_nm_symbols(
    stdout: &str,
    syms: &[&str],
    results: &mut [Option<u32>],
) -> Result<(), String> {
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 {
            for (slot, &sym) in results.iter_mut().zip(syms.iter()) {
                if slot.is_none() && parts[2] == sym {
                    let addr = u32::from_str_radix(parts[0], 16)
                        .map_err(|e| format!("invalid address '{}' for {sym}: {e}", parts[0]))?;
                    *slot = Some(addr);
                }
            }
        }
    }
    Ok(())
}

/// Resolve multiple symbols from an in-memory ELF32 buffer first, spawning
/// `llvm-nm` at most once if any of the first `fallback_trigger_count` symbols
/// are missing from `.symtab`.
///
/// The first `required_count` symbols are mandatory; missing required symbols
/// (or an `llvm-nm` failure while any required symbol is still unresolved)
/// return `Err`. Symbols beyond `required_count` are optional and remain `None`
/// if unresolved or if `llvm-nm` fails.
fn lookup_symbols_with_fallback_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    syms: &[&str],
    required_count: usize,
    fallback_trigger_count: usize,
    llvm_nm: &Path,
) -> Result<Vec<Option<u32>>, String> {
    let mut results = rustauto_elf::find_symbol_values_elf32(elf_bytes, syms)
        .unwrap_or_else(|_| vec![None; syms.len()]);

    let need_fallback = results
        .iter()
        .take(fallback_trigger_count.min(results.len()))
        .any(Option::is_none);

    if need_fallback {
        let first_missing_required = results
            .iter()
            .take(required_count.min(results.len()))
            .zip(syms.iter())
            .find_map(|(slot, &sym)| slot.is_none().then_some(sym));

        match Command::new(llvm_nm).arg(elf).output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                parse_llvm_nm_symbols(&stdout, syms, &mut results)?;
            }
            Ok(_) => {
                if first_missing_required.is_some() {
                    return Err(format!("llvm-nm failed for {}", elf.display()));
                }
            }
            Err(e) => {
                if let Some(sym) = first_missing_required {
                    return Err(format!(
                        "symbol '{sym}' not in ELF32 symtab and llvm-nm failed: {e}"
                    ));
                }
            }
        }
    }

    for (slot, &sym) in results
        .iter()
        .take(required_count.min(results.len()))
        .zip(syms.iter())
    {
        if slot.is_none() {
            return Err(format!("symbol '{sym}' not found in {}", elf.display()));
        }
    }

    Ok(results)
}

pub fn lookup_symbol_with_fallback(elf: &Path, sym: &str, llvm_nm: &Path) -> Result<u32, String> {
    let bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    let addrs = lookup_symbols_with_fallback_bytes(elf, &bytes, &[sym], 1, 1, llvm_nm)?;
    addrs[0].ok_or_else(|| format!("symbol '{sym}' not found in {}", elf.display()))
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

fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

const MAX_RSP_SKIP_BYTES: usize = 4096;
const MAX_RSP_PACKET_BYTES: usize = 65_536;
const RSP_READ_BUF_CAPACITY: usize = 16 * 1024;
const RSP_MEM_CHUNK_MAX: usize = 4096;
const RSP_MEM_CHUNK_MIN: usize = 256;
const RSP_MEM_WRITE_CHUNK_MAX: usize = 1024;
const RSP_MEM_WRITE_CHUNK_MIN: usize = 64;
const MAX_GDB_LOAD_SEGMENT_BYTES: usize = 64 * 1024 * 1024;
const MAX_GDB_TOTAL_LOAD_BYTES: usize = 64 * 1024 * 1024;

fn parse_hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex digit 0x{b:02x}")),
    }
}

fn recv_rsp_packet(reader: &mut BufReader<TcpStream>) -> Result<String, String> {
    let mut skipped = 0usize;
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("QEMU GDB-RSP read error: {e}")),
        };
        if buf.is_empty() {
            return Err("QEMU GDB-RSP EOF while waiting for '$'".to_string());
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'$') {
            skipped += pos;
            if skipped > MAX_RSP_SKIP_BYTES {
                return Err(format!(
                    "QEMU GDB-RSP exceeded maximum {MAX_RSP_SKIP_BYTES} skipped bytes before '$'"
                ));
            }
            reader.consume(pos + 1);
            break;
        }
        let len = buf.len();
        skipped += len;
        reader.consume(len);
        if skipped > MAX_RSP_SKIP_BYTES {
            return Err(format!(
                "QEMU GDB-RSP exceeded maximum {MAX_RSP_SKIP_BYTES} skipped bytes before '$'"
            ));
        }
    }

    let mut payload = Vec::new();
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("QEMU GDB-RSP read error: {e}")),
        };
        if buf.is_empty() {
            return Err("QEMU GDB-RSP EOF inside packet".to_string());
        }
        if let Some(pos) = buf.iter().position(|&b| b == b'#') {
            if payload.len() + pos > MAX_RSP_PACKET_BYTES {
                return Err(format!(
                    "QEMU GDB-RSP packet payload exceeded maximum size of {MAX_RSP_PACKET_BYTES} bytes"
                ));
            }
            payload.extend_from_slice(&buf[..pos]);
            reader.consume(pos + 1);
            break;
        }
        let len = buf.len();
        if payload.len() + len > MAX_RSP_PACKET_BYTES {
            return Err(format!(
                "QEMU GDB-RSP packet payload exceeded maximum size of {MAX_RSP_PACKET_BYTES} bytes"
            ));
        }
        payload.extend_from_slice(buf);
        reader.consume(len);
    }

    let mut csum = [0u8; 2];
    reader
        .read_exact(&mut csum)
        .map_err(|e| format!("QEMU GDB-RSP checksum read error: {e}"))?;
    let expected = match (parse_hex_nibble(csum[0]), parse_hex_nibble(csum[1])) {
        (Ok(hi), Ok(lo)) => (hi << 4) | lo,
        _ => {
            let _ = reader.get_mut().write_all(b"-");
            return Err(format!(
                "QEMU GDB-RSP invalid checksum hex bytes: {:02x} {:02x}",
                csum[0], csum[1]
            ));
        }
    };
    let actual: u8 = payload.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    if actual != expected {
        let _ = reader.get_mut().write_all(b"-");
        return Err(format!(
            "QEMU GDB-RSP checksum mismatch: expected #{expected:02x}, computed #{actual:02x}"
        ));
    }
    // Send '+' ACK
    let _ = reader.get_mut().write_all(b"+");
    Ok(String::from_utf8_lossy(&payload).into_owned())
}

fn read_rsp_memory(
    reader: &mut BufReader<TcpStream>,
    buf_addr: u32,
    prof_len: usize,
) -> Result<Vec<u8>, String> {
    let mut data = Vec::with_capacity(prof_len);
    let mut off = 0usize;
    let mut max_chunk = RSP_MEM_CHUNK_MAX;
    while off < prof_len {
        let chunk = (prof_len - off).min(max_chunk);
        let addr = buf_addr.wrapping_add(off as u32);
        reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!("m{addr:x},{chunk:x}")))
            .map_err(|e| format!("GDB-RSP memory read failed: {e}"))?;
        let resp = recv_rsp_packet(reader)?;
        if resp.starts_with('E') {
            if chunk > RSP_MEM_CHUNK_MIN {
                max_chunk = (chunk / 2).max(RSP_MEM_CHUNK_MIN);
                continue;
            }
            return Err(format!("GDB-RSP memory read error at 0x{addr:08x}: {resp}"));
        }
        let decoded = decode_hex(&resp)?;
        if decoded.is_empty() {
            return Err(format!(
                "GDB-RSP memory read returned empty response at 0x{addr:08x}"
            ));
        }
        let remaining = prof_len - off;
        let take = decoded.len().min(remaining);
        data.extend_from_slice(&decoded[..take]);
        off += take;
    }
    Ok(data)
}

/// Resolved source for reading the dumped `.profraw` byte length over GDB-RSP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QemuLenSource {
    /// Decode TriCore `$d2` from the GDB-RSP `g` register reply.
    TriCoreRegD2,
    /// Read a little-endian `u32` byte length from target RAM at `addr`.
    SymbolU32(u32),
    /// Read the 16-byte HIL mailbox `[magic, size, reserved, ok]` at `addr`.
    Mailbox(u32),
}

/// Build the QEMU binary and argument list for `profile` without hardcoding
/// `tricore_testboard` or TriCore CPU defaults for non-TriCore targets.
pub fn build_qemu_command_args(
    cfg: &CliConfig,
    profile: &TargetProfile,
    elf: &Path,
    gdb_port: u16,
) -> (String, Vec<String>) {
    let qemu_bin = cfg.effective_qemu_bin(profile).to_string();
    let machine = cfg.effective_qemu_machine(profile).to_string();
    let cpu = cfg.effective_qemu_cpu(profile).to_string();
    let args = vec![
        "-M".to_string(),
        machine,
        "-cpu".to_string(),
        cpu,
        "-nographic".to_string(),
        "-S".to_string(),
        "-gdb".to_string(),
        format!("tcp:127.0.0.1:{gdb_port}"),
        "-kernel".to_string(),
        elf.display().to_string(),
    ];
    (qemu_bin, args)
}

fn write_rsp_memory(
    reader: &mut BufReader<TcpStream>,
    base_addr: u32,
    data: &[u8],
) -> Result<(), String> {
    let mut off = 0usize;
    let mut max_chunk = RSP_MEM_WRITE_CHUNK_MAX;
    while off < data.len() {
        let chunk = (data.len() - off).min(max_chunk);
        let addr = base_addr.wrapping_add(off as u32);
        let hex = encode_hex_lower(&data[off..off + chunk]);
        reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!("M{addr:x},{chunk:x}:{hex}")))
            .map_err(|e| format!("GDB-RSP memory write failed at 0x{addr:08x}: {e}"))?;
        let resp = recv_rsp_packet(reader)?;
        if resp == "OK" {
            off += chunk;
            continue;
        }
        if resp.starts_with('E') && chunk > RSP_MEM_WRITE_CHUNK_MIN {
            max_chunk = (chunk / 2).max(RSP_MEM_WRITE_CHUNK_MIN);
            continue;
        }
        return Err(format!(
            "GDB-RSP memory write error at 0x{addr:08x} ({chunk} bytes): '{resp}'"
        ));
    }
    Ok(())
}

fn extract_elf32_load_segments(elf_bytes: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let (_hdr, phdrs) = rustauto_elf::parse_elf32(elf_bytes)?;
    let mut validated: Vec<(u32, &[u8], usize)> = Vec::new();
    let mut total_memsz: usize = 0;

    for (idx, ph) in phdrs.iter().enumerate() {
        if ph.p_type != rustauto_elf::PT_LOAD {
            continue;
        }
        if ph.p_memsz < ph.p_filesz {
            return Err(format!(
                "invalid PT_LOAD segment {idx}: p_filesz (0x{:x}) > p_memsz (0x{:x})",
                ph.p_filesz, ph.p_memsz
            ));
        }
        if ph.p_memsz == 0 {
            continue;
        }
        let memsz = ph.p_memsz as usize;
        if memsz > MAX_GDB_LOAD_SEGMENT_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} p_memsz ({memsz} bytes) exceeds per-segment limit ({MAX_GDB_LOAD_SEGMENT_BYTES} bytes)"
            ));
        }
        total_memsz = total_memsz.checked_add(memsz).ok_or_else(|| {
            format!(
                "PT_LOAD segment {idx} cumulative p_memsz overflow (limit {MAX_GDB_TOTAL_LOAD_BYTES} bytes)"
            )
        })?;
        if total_memsz > MAX_GDB_TOTAL_LOAD_BYTES {
            return Err(format!(
                "PT_LOAD segment {idx} cumulative p_memsz ({total_memsz} bytes) exceeds total limit ({MAX_GDB_TOTAL_LOAD_BYTES} bytes)"
            ));
        }
        let last_offset = ph.p_memsz - 1;
        if ph.p_paddr.checked_add(last_offset).is_none() {
            return Err(format!(
                "PT_LOAD segment {idx} physical address wraps 32-bit space (p_paddr=0x{:08x}, p_memsz=0x{:x})",
                ph.p_paddr, ph.p_memsz
            ));
        }
        if ph.p_vaddr.checked_add(last_offset).is_none() {
            return Err(format!(
                "PT_LOAD segment {idx} virtual address wraps 32-bit space (p_vaddr=0x{:08x}, p_memsz=0x{:x})",
                ph.p_vaddr, ph.p_memsz
            ));
        }
        let off = ph.p_offset as usize;
        let filesz = ph.p_filesz as usize;
        let end = off
            .checked_add(filesz)
            .ok_or_else(|| format!("PT_LOAD segment {idx} file offset overflow"))?;
        let payload = elf_bytes
            .get(off..end)
            .ok_or_else(|| format!("PT_LOAD segment {idx} extends past EOF"))?;
        let load_addr = if ph.p_paddr != 0 {
            ph.p_paddr
        } else {
            ph.p_vaddr
        };
        validated.push((load_addr, payload, memsz));
    }

    let mut segments = Vec::with_capacity(validated.len());
    for (idx, (load_addr, payload, memsz)) in validated.into_iter().enumerate() {
        let mut data = Vec::new();
        data.try_reserve_exact(memsz).map_err(|e| {
            format!("failed to allocate {memsz} bytes for PT_LOAD segment {idx}: {e}")
        })?;
        data.extend_from_slice(payload);
        if memsz > payload.len() {
            data.resize(memsz, 0);
        }
        segments.push((load_addr, data));
    }
    Ok(segments)
}

#[derive(Debug, Clone, Copy)]
struct RspSessionOptions {
    allow_hw_breakpoint_fallback: bool,
    detach_on_exit: bool,
}

fn run_rsp_session_with_options(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
    entry_addr: Option<u32>,
    options: RspSessionOptions,
) -> Result<Vec<u8>, String> {
    let mut bp_type = '0';
    reader
        .get_mut()
        .write_all(&encode_rsp_packet(&format!(
            "Z0,{halt_addr:x},{breakpoint_kind}"
        )))
        .map_err(|e| format!("GDB-RSP send breakpoint failed: {e}"))?;
    let z0_reply = recv_rsp_packet(reader)?;
    if z0_reply != "OK" {
        if options.allow_hw_breakpoint_fallback {
            reader
                .get_mut()
                .write_all(&encode_rsp_packet(&format!(
                    "Z1,{halt_addr:x},{breakpoint_kind}"
                )))
                .map_err(|e| format!("GDB-RSP send hardware breakpoint failed: {e}"))?;
            let z1_reply = recv_rsp_packet(reader)?;
            if z1_reply != "OK" {
                return Err(format!(
                    "GDB-RSP breakpoints Z0 ('{z0_reply}') and Z1 ('{z1_reply}') at 0x{halt_addr:08x} rejected"
                ));
            }
            bp_type = '1';
        } else {
            return Err(format!(
                "GDB-RSP breakpoint Z0 at 0x{halt_addr:08x} rejected: '{z0_reply}'"
            ));
        }
    }

    let continue_pkt = match entry_addr {
        Some(entry) => format!("c{entry:x}"),
        None => "c".to_string(),
    };
    reader
        .get_mut()
        .write_all(&encode_rsp_packet(&continue_pkt))
        .map_err(|e| format!("GDB-RSP continue failed: {e}"))?;
    let c_reply = recv_rsp_packet(reader)?;
    if c_reply.starts_with('W') || c_reply.starts_with('X') {
        return Err(format!(
            "target exited prematurely before halt breakpoint 0x{halt_addr:08x}: '{c_reply}'"
        ));
    }
    if !c_reply.starts_with('S') && !c_reply.starts_with('T') {
        return Err(format!(
            "GDB-RSP continue returned unexpected reply (expected stop 'S'/'T'): '{c_reply}'"
        ));
    }

    let prof_len = match len_source {
        QemuLenSource::TriCoreRegD2 => {
            reader
                .get_mut()
                .write_all(&encode_rsp_packet("g"))
                .map_err(|e| format!("GDB-RSP read regs failed: {e}"))?;
            let regs_hex = recv_rsp_packet(reader)?;
            let len = decode_tricore_d2(&regs_hex)? as usize;
            if !(128..=65536).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length in d2={len} (expected 128..=65536)"
                ));
            }
            len
        }
        QemuLenSource::SymbolU32(len_addr) => {
            let raw = read_rsp_memory(reader, len_addr, 4)?;
            let len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
            if !(128..=65536).contains(&len) {
                return Err(format!(
                    "unexpected profile buffer length at 0x{len_addr:08x}={len} (expected 128..=65536)"
                ));
            }
            len
        }
        QemuLenSource::Mailbox(mbox_addr) => {
            let raw = read_rsp_memory(reader, mbox_addr, WINIDEA_MAILBOX_SIZE as usize)?;
            let magic = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let sz = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
            let ok = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
            if magic != WINIDEA_MAILBOX_MAGIC || ok != 1 || !(128..=65536).contains(&sz) {
                return Err(format!(
                    "QEMU mailbox error at 0x{mbox_addr:08x}: magic=0x{magic:08x} sz={sz} ok={ok}"
                ));
            }
            sz
        }
    };

    let data = read_rsp_memory(reader, buf_addr, prof_len)?;
    if options.detach_on_exit {
        let _ = reader
            .get_mut()
            .set_read_timeout(Some(Duration::from_millis(200)));
        if reader
            .get_mut()
            .write_all(&encode_rsp_packet(&format!(
                "z{bp_type},{halt_addr:x},{breakpoint_kind}"
            )))
            .is_ok()
        {
            let _ = reader.get_mut().flush();
            let _ = recv_rsp_packet(reader);
        }
        let _ = reader.get_mut().write_all(&encode_rsp_packet("D"));
        let _ = reader.get_mut().flush();
        let _ = recv_rsp_packet(reader);
    } else {
        let _ = reader.get_mut().write_all(&encode_rsp_packet("k"));
        let _ = reader.get_mut().flush();
    }
    Ok(data)
}

pub(crate) fn run_qemu_rsp_session(
    reader: &mut BufReader<TcpStream>,
    halt_addr: u32,
    buf_addr: u32,
    len_source: QemuLenSource,
    breakpoint_kind: u8,
) -> Result<Vec<u8>, String> {
    run_rsp_session_with_options(
        reader,
        halt_addr,
        buf_addr,
        len_source,
        breakpoint_kind,
        None,
        RspSessionOptions {
            allow_hw_breakpoint_fallback: false,
            detach_on_exit: false,
        },
    )
}

const QEMU_CONNECT_ATTEMPTS: usize = 60;
const QEMU_CONNECT_POLL_INTERVAL: Duration = Duration::from_millis(50);
const MAX_QEMU_STDERR_BYTES: usize = 16 * 1024;

#[derive(Default)]
struct CapturedStderr {
    bytes: Vec<u8>,
    truncated: bool,
}

fn spawn_stderr_drain(
    mut stderr: impl Read + Send + 'static,
) -> thread::JoinHandle<CapturedStderr> {
    thread::spawn(move || {
        let mut captured = CapturedStderr::default();
        let mut buf = [0u8; 1024];
        loop {
            match stderr.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let remaining = MAX_QEMU_STDERR_BYTES.saturating_sub(captured.bytes.len());
                    if remaining > 0 {
                        let take = remaining.min(n);
                        captured.bytes.extend_from_slice(&buf[..take]);
                        if n > take {
                            captured.truncated = true;
                        }
                    } else {
                        captured.truncated = true;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        captured
    })
}

fn format_qemu_command(qemu_bin: &str, qemu_args: &[String]) -> String {
    let mut parts = Vec::with_capacity(1 + qemu_args.len());
    parts.push(qemu_bin.to_string());
    parts.extend(qemu_args.iter().cloned());
    parts.join(" ")
}

fn append_qemu_stderr(err: String, captured: &CapturedStderr) -> String {
    let text = String::from_utf8_lossy(&captured.bytes);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return err;
    }
    if captured.truncated {
        format!("{err}\nQEMU stderr (truncated to {MAX_QEMU_STDERR_BYTES} bytes):\n{trimmed}")
    } else {
        format!("{err}\nQEMU stderr:\n{trimmed}")
    }
}

/// Execute the ELF on QEMU via native Rust GDB-RSP using the active [`TargetProfile`]
/// and dump `g_prof_buf` upon hitting `_halt`.
pub fn extract_profile_qemu(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    extract_profile_qemu_with_timeout(
        elf,
        out_profraw,
        cfg,
        tc,
        QEMU_CONNECT_ATTEMPTS,
        QEMU_CONNECT_POLL_INTERVAL,
    )
}

/// Like [`extract_profile_qemu`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_qemu_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    extract_profile_qemu_with_bytes_and_timeout(
        elf,
        elf_bytes,
        out_profraw,
        cfg,
        tc,
        QEMU_CONNECT_ATTEMPTS,
        QEMU_CONNECT_POLL_INTERVAL,
    )
}

pub(crate) fn extract_profile_qemu_with_timeout(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    connect_attempts: usize,
    poll_interval: Duration,
) -> Result<usize, String> {
    let profile = cfg.resolve_profile()?;
    if !profile.upstream_qemu_supported && !cfg.has_explicit_qemu_bin(profile) {
        return Err(format_unsupported_qemu_diagnostic(&cfg.target, profile));
    }
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_qemu_with_bytes_and_timeout(
        elf,
        &elf_bytes,
        out_profraw,
        cfg,
        tc,
        connect_attempts,
        poll_interval,
    )
}

fn resolve_rsp_extraction_targets(
    elf: &Path,
    elf_bytes: &[u8],
    cfg: &CliConfig,
    profile: &TargetProfile,
    tc: &ToolchainPaths,
) -> Result<(u32, u32, QemuLenSource), String> {
    match profile.qemu_length_strategy {
        QemuLengthStrategy::TriCoreRegD2 => {
            let addrs = lookup_symbols_with_fallback_bytes(
                elf,
                elf_bytes,
                &[cfg.halt_symbol.as_str(), cfg.buf_symbol.as_str()],
                2,
                2,
                &tc.llvm_nm,
            )?;
            Ok((
                addrs[0].unwrap(),
                addrs[1].unwrap(),
                QemuLenSource::TriCoreRegD2,
            ))
        }
        QemuLengthStrategy::SymbolOrMailbox { len_symbol } => {
            // Only spawn llvm-nm if halt_symbol, buf_symbol, or len_symbol is missing.
            // If len_symbol is already present in .symtab, HIL_MAILBOX is not needed.
            let addrs = lookup_symbols_with_fallback_bytes(
                elf,
                elf_bytes,
                &[
                    cfg.halt_symbol.as_str(),
                    cfg.buf_symbol.as_str(),
                    len_symbol,
                    "HIL_MAILBOX",
                ],
                2,
                3,
                &tc.llvm_nm,
            )?;
            let len_src = if let Some(len_addr) = addrs[2] {
                QemuLenSource::SymbolU32(len_addr)
            } else {
                let mbox_addr = addrs[3].unwrap_or_else(|| cfg.effective_mailbox_addr(profile));
                QemuLenSource::Mailbox(mbox_addr)
            };
            Ok((addrs[0].unwrap(), addrs[1].unwrap(), len_src))
        }
    }
}

fn connect_gdb_tcp(target: &str, timeout: Duration) -> Result<TcpStream, String> {
    let normalized = parse_gdb_tcp_target(target)?;
    let addrs: Vec<_> = normalized
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve remote GDB target '{target}': {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!(
            "remote GDB target '{target}' resolved to no socket addresses"
        ));
    }
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    let err = last_err
        .map(|e| e.to_string())
        .unwrap_or_else(|| "unknown connection error".to_string());
    Err(format!(
        "failed to connect to remote GDB server '{target}': {err}"
    ))
}

/// Connect to a remote GDB-RSP TCP server (J-Link, OpenOCD, Renesas E2, TRACE32, etc.),
/// optionally load ELF `PT_LOAD` segments via `M` packets, run to `_halt` with `Z0`/`Z1`
/// breakpoint fallback, dump `g_prof_buf`, and detach cleanly with `D`.
pub fn extract_profile_gdb(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_gdb_with_bytes(elf, &elf_bytes, out_profraw, cfg, tc)
}

/// Like [`extract_profile_gdb`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_gdb_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let profile = cfg.resolve_profile()?;
    let target = cfg.gdb_target.as_deref().ok_or_else(|| {
        "--runner gdb requires --gdb-target <host:port> or RUSTAUTO_GDB_TARGET".to_string()
    })?;
    let (halt_addr, buf_addr, len_source) =
        resolve_rsp_extraction_targets(elf, elf_bytes, cfg, profile, tc)?;

    let (segments, entry_addr) = if cfg.gdb_no_load {
        (Vec::new(), None)
    } else {
        let (ehdr, _phdrs) = rustauto_elf::parse_elf32(elf_bytes)?;
        (extract_elf32_load_segments(elf_bytes)?, Some(ehdr.e_entry))
    };

    let timeout = Duration::from_millis(u64::from(cfg.winidea.timeout_ms.max(1)));
    let stream = connect_gdb_tcp(target, timeout)?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("failed to set remote GDB-RSP read timeout: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("failed to set remote GDB-RSP write timeout: {e}"))?;
    stream
        .set_nodelay(true)
        .map_err(|e| format!("failed to enable TCP_NODELAY on remote GDB-RSP socket: {e}"))?;
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, stream);

    for (load_addr, seg_data) in &segments {
        write_rsp_memory(&mut reader, *load_addr, seg_data)
            .map_err(|e| format!("remote GDB server '{target}': {e}"))?;
    }

    let data = run_rsp_session_with_options(
        &mut reader,
        halt_addr,
        buf_addr,
        len_source,
        profile.qemu_breakpoint_kind,
        entry_addr,
        RspSessionOptions {
            allow_hw_breakpoint_fallback: true,
            detach_on_exit: true,
        },
    )
    .map_err(|e| format!("remote GDB server '{target}': {e}"))?;

    if let Some(parent) = out_profraw.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }
    fs::write(out_profraw, &data)
        .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
    Ok(data.len())
}

fn extract_profile_qemu_with_bytes_and_timeout(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    connect_attempts: usize,
    poll_interval: Duration,
) -> Result<usize, String> {
    let profile = cfg.resolve_profile()?;
    if !profile.upstream_qemu_supported && !cfg.has_explicit_qemu_bin(profile) {
        return Err(format_unsupported_qemu_diagnostic(&cfg.target, profile));
    }

    let (halt_addr, buf_addr, len_source) =
        resolve_rsp_extraction_targets(elf, elf_bytes, cfg, profile, tc)?;

    const MAX_PORT_ATTEMPTS: usize = 3;
    let mut last_err = String::new();
    for attempt in 0..MAX_PORT_ATTEMPTS {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to allocate ephemeral port: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("failed to inspect local port: {e}"))?
            .port();
        drop(listener);

        let (qemu_bin, qemu_args) = build_qemu_command_args(cfg, profile, elf, port);
        let cmd_display = format_qemu_command(&qemu_bin, &qemu_args);
        let mut child = Command::new(&qemu_bin)
            .args(&qemu_args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    format!(
                        "failed to spawn QEMU binary '{qemu_bin}' (executable not found): {e}\n\
                         command: {cmd_display}\n\
                         hint: install '{qemu_bin}' on PATH or pass --qemu-bin <path> to specify a QEMU executable"
                    )
                } else {
                    format!(
                        "failed to spawn QEMU binary '{qemu_bin}': {e}\n\
                         command: {cmd_display}\n\
                         hint: verify '{qemu_bin}' is executable or pass --qemu-bin <path>"
                    )
                }
            })?;

        let stderr_thread = child.stderr.take().map(spawn_stderr_drain);
        let mut exited_early = false;
        let connect_timeout_ms = poll_interval.as_millis() * connect_attempts as u128;

        let result = (|| -> Result<usize, String> {
            let mut stream = None;
            for _ in 0..connect_attempts {
                if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
                    stream = Some(s);
                    break;
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        exited_early = true;
                        return Err(format!(
                            "QEMU exited before GDB-RSP server became ready ({status})\ncommand: {cmd_display}"
                        ));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        return Err(format!(
                            "failed to poll QEMU process status: {e}\ncommand: {cmd_display}"
                        ));
                    }
                }
                thread::sleep(poll_interval);
            }
            let stream = match stream {
                Some(s) => s,
                None => {
                    if let Ok(Some(status)) = child.try_wait() {
                        exited_early = true;
                        return Err(format!(
                            "QEMU exited before GDB-RSP server became ready ({status})\ncommand: {cmd_display}"
                        ));
                    }
                    return Err(format!(
                        "could not connect to QEMU GDB-RSP server on 127.0.0.1:{port} after {connect_timeout_ms}ms\ncommand: {cmd_display}"
                    ));
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .map_err(|e| {
                    format!("failed to set GDB-RSP timeout: {e}\ncommand: {cmd_display}")
                })?;
            stream.set_nodelay(true).map_err(|e| {
                format!(
                    "failed to enable TCP_NODELAY on GDB-RSP socket: {e}\ncommand: {cmd_display}"
                )
            })?;
            let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, stream);

            let data = run_qemu_rsp_session(
                &mut reader,
                halt_addr,
                buf_addr,
                len_source,
                profile.qemu_breakpoint_kind,
            )
            .map_err(|e| format!("{e}\ncommand: {cmd_display}"))?;

            if let Some(parent) = out_profraw.parent()
                && !parent.as_os_str().is_empty()
            {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
            }
            fs::write(out_profraw, &data)
                .map_err(|e| format!("failed to write {}: {e}", out_profraw.display()))?;
            Ok(data.len())
        })();

        if !exited_early {
            let _ = child.kill();
            let _ = child.wait();
        }
        let stderr_capture = stderr_thread
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        match result {
            Ok(n) => return Ok(n),
            Err(err) => {
                let lower = String::from_utf8_lossy(&stderr_capture.bytes).to_ascii_lowercase();
                let port_in_use = exited_early
                    && (lower.contains("address already in use")
                        || lower.contains("failed to bind")
                        || lower.contains("bind failed"));
                last_err = append_qemu_stderr(err, &stderr_capture);
                if port_in_use && attempt + 1 < MAX_PORT_ATTEMPTS {
                    continue;
                }
                return Err(last_err);
            }
        }
    }
    Err(last_err)
}

fn in_ram_windows(addr: u32, size: u32, windows: &[(u32, u32)]) -> bool {
    let Some(end) = addr.checked_add(size) else {
        return false;
    };
    windows
        .iter()
        .any(|&(lo, hi)| addr >= lo && end <= hi && (size > 0 || addr < hi))
}

fn format_ram_windows(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}..0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Format RAM windows for the embedded winIDEA Python bridge (`0xlo:0xhi,...`).
pub fn format_ram_windows_arg(windows: &[(u32, u32)]) -> String {
    windows
        .iter()
        .map(|&(lo, hi)| format!("0x{lo:08x}:0x{hi:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Format architecture-specific startup register writes for the embedded winIDEA
/// Python bridge (`REG=0xval,...`, or empty string when none are required).
pub fn format_startup_regs_arg(regs: &[(&str, u32)]) -> String {
    regs.iter()
        .map(|&(name, val)| format!("{name}=0x{val:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn check_profile_ram_range(
    addr: u32,
    size: u32,
    label: &str,
    profile: &TargetProfile,
) -> Result<(), String> {
    if !in_ram_windows(addr, size, profile.ram_windows) {
        return Err(format!(
            "refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed {} RAM windows: {})",
            profile.name,
            format_ram_windows(profile.ram_windows)
        ));
    }
    Ok(())
}

fn validate_winidea_elf32_image_for_profile(
    bytes: &[u8],
    profile: &TargetProfile,
) -> Result<(), String> {
    let (hdr, phdrs) = rustauto_elf::parse_elf32(bytes)?;
    if hdr.e_machine != profile.expected_elf_machine {
        return Err(format!(
            "ELF e_machine mismatch for profile '{}': expected {} ({:?}), got {}",
            profile.name, profile.expected_elf_machine, profile.arch, hdr.e_machine
        ));
    }
    check_profile_ram_range(hdr.e_entry, 1, "ELF entry address", profile)?;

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
        check_profile_ram_range(
            ph.p_paddr,
            ph.p_memsz,
            &format!("PT_LOAD segment {idx}"),
            profile,
        )?;
    }

    Ok(())
}

fn validate_winidea_addresses_for_profile(
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    check_profile_ram_range(halt_addr, 1, "halt symbol address", profile)?;
    check_profile_ram_range(buf_addr, 1, "profile buffer address", profile)?;
    check_profile_ram_range(
        mailbox_addr,
        WINIDEA_MAILBOX_SIZE,
        "winIDEA mailbox range",
        profile,
    )?;
    Ok(())
}

/// Validate an ELF32 binary and target addresses against `profile`'s allowed RAM
/// windows and strict segment bounds before invoking the winIDEA Python loader.
pub fn validate_winidea_elf32_for_profile(
    bytes: &[u8],
    halt_addr: u32,
    buf_addr: u32,
    mailbox_addr: u32,
    profile: &TargetProfile,
) -> Result<(), String> {
    validate_winidea_elf32_image_for_profile(bytes, profile)?;
    validate_winidea_addresses_for_profile(halt_addr, buf_addr, mailbox_addr, profile)?;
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
    validate_winidea_elf32_for_profile(bytes, halt_addr, buf_addr, mailbox_addr, &TC4D9XP_PROFILE)
}

const WINIDEA_BRIDGE_PY: &str = r#"
import os, struct, subprocess, sys, time
from pathlib import Path
import isystem.connect as ic

BSS_CHUNK_SIZE = 4096

def parse_ram_windows(spec):
    windows = []
    for item in spec.split(","):
        item = item.strip()
        if not item:
            continue
        lo_s, hi_s = item.split(":", 1)
        windows.append((int(lo_s, 0), int(hi_s, 0)))
    if not windows:
        raise RuntimeError("RAM windows specification must not be empty")
    return tuple(windows)

def parse_startup_regs(spec):
    regs = []
    for item in spec.split(","):
        item = item.strip()
        if not item:
            continue
        name, val_s = item.split("=", 1)
        regs.append((name.strip(), int(val_s, 0)))
    return regs

elf_path, out_path = Path(sys.argv[1]), Path(sys.argv[2])
host, port = sys.argv[3], int(sys.argv[4])
halt_addr, buf_addr = int(sys.argv[5], 16), int(sys.argv[6], 16)
mbox_addr, timeout_ms = int(sys.argv[7], 16), int(sys.argv[8])
reboot_flash = sys.argv[9] == "1"
RAM_WINDOWS = parse_ram_windows(sys.argv[10])
STARTUP_REGS = parse_startup_regs(sys.argv[11])
workspace = os.path.expanduser(sys.argv[12]) if len(sys.argv) > 12 else ""
winidea_bin = os.path.expanduser(sys.argv[13]) if len(sys.argv) > 13 else ""
launch_winidea = (sys.argv[14] == "1") if len(sys.argv) > 14 else False

def check_ram(addr, size, label):
    if addr < 0 or size < 0 or addr + size > 0x100000000:
        raise RuntimeError(f"Refusing out-of-bounds {label}: addr=0x{addr:08x} size=0x{size:x}")
    end = addr + size
    if not any(addr >= lo and end <= hi and (size > 0 or addr < hi) for lo, hi in RAM_WINDOWS):
        allowed = ", ".join(f"0x{lo:08x}..0x{hi:08x}" for lo, hi in RAM_WINDOWS)
        raise RuntimeError(f"Refusing non-RAM {label}: addr=0x{addr:08x} size=0x{size:x} (allowed: {allowed})")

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
    try:
        cmgr.connect(host, port)
    except Exception:
        if not launch_winidea or not winidea_bin:
            raise
        cmd = [winidea_bin]
        if workspace:
            cmd.append(workspace)
        subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline = time.monotonic() + max(timeout_ms, 1000) / 1000.0
        last_exc = None
        while time.monotonic() < deadline:
            time.sleep(0.25)
            try:
                cmgr.connect(host, port)
                last_exc = None
                break
            except Exception as exc:
                last_exc = exc
        if last_exc is not None:
            raise last_exc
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
    for reg_name, reg_val in STARTUP_REGS:
        data_c.writeRegister(ic.IConnectDebug.fMonitor, reg_name, ic.CValueType(32, reg_val))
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

/// Extract `.profraw` from target silicon (or a mock `isystem.connect` bridge)
/// using the active [`TargetProfile`]'s RAM windows, mailbox address, and
/// architecture-specific startup register writes.
pub fn extract_profile_winidea_with_python(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    python_bin: &str,
    extra_env: &[(&str, &str)],
) -> Result<usize, String> {
    let _ = cfg.resolve_profile()?;
    let elf_bytes = fs::read(elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
    extract_profile_winidea_with_python_bytes(
        elf,
        &elf_bytes,
        out_profraw,
        cfg,
        tc,
        python_bin,
        extra_env,
    )
}

fn extract_profile_winidea_with_python_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
    python_bin: &str,
    extra_env: &[(&str, &str)],
) -> Result<usize, String> {
    let profile = cfg.resolve_profile()?;
    let mailbox_addr = cfg.effective_mailbox_addr(profile);

    validate_winidea_elf32_image_for_profile(elf_bytes, profile)?;

    let addrs = lookup_symbols_with_fallback_bytes(
        elf,
        elf_bytes,
        &[cfg.halt_symbol.as_str(), cfg.buf_symbol.as_str()],
        2,
        2,
        &tc.llvm_nm,
    )?;
    let halt_addr = addrs[0].unwrap();
    let buf_addr = addrs[1].unwrap();
    validate_winidea_addresses_for_profile(halt_addr, buf_addr, mailbox_addr, profile)?;

    let ram_windows_arg = format_ram_windows_arg(profile.ram_windows);
    let startup_regs_arg = format_startup_regs_arg(profile.winidea_startup_regs);

    let mut cmd = Command::new(python_bin);
    cmd.args([
        "-c",
        WINIDEA_BRIDGE_PY,
        elf.to_str().ok_or("invalid elf path")?,
        out_profraw.to_str().ok_or("invalid profraw path")?,
        &cfg.winidea.host,
        &cfg.winidea.port.to_string(),
        &format!("0x{halt_addr:08x}"),
        &format!("0x{buf_addr:08x}"),
        &format!("0x{mailbox_addr:08x}"),
        &cfg.winidea.timeout_ms.to_string(),
        if cfg.winidea.reboot_flash { "1" } else { "0" },
        &ram_windows_arg,
        &startup_regs_arg,
        &cfg.winidea.workspace,
        &cfg.winidea.winidea_bin,
        if cfg.winidea.launch { "1" } else { "0" },
    ]);
    for &(k, v) in extra_env {
        cmd.env(k, v);
    }

    let output = cmd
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

/// Extract `.profraw` from live silicon via winIDEA `isystem.connect` using the
/// active [`TargetProfile`].
pub fn extract_profile_winidea(
    elf: &Path,
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
    extract_profile_winidea_with_python(elf, out_profraw, cfg, tc, &python, &[])
}

/// Like [`extract_profile_winidea`], reusing a pre-read ELF byte slice to avoid
/// redundant full-file reads.
pub fn extract_profile_winidea_with_bytes(
    elf: &Path,
    elf_bytes: &[u8],
    out_profraw: &Path,
    cfg: &CliConfig,
    tc: &ToolchainPaths,
) -> Result<usize, String> {
    let python = env::var("HIL_PYTHON").unwrap_or_else(|_| "python3".to_string());
    extract_profile_winidea_with_python_bytes(elf, elf_bytes, out_profraw, cfg, tc, &python, &[])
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
    if let Some(parent) = out_profraw.parent()
        && !parent.as_os_str().is_empty()
    {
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
    pub mcdc_pct: Option<f64>,
}

fn is_report_separator_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3 && trimmed.bytes().all(|b| b == b'-')
}

/// Parse the `TOTAL` summary row from `llvm-cov report --show-mcdc-summary`.
///
/// Standard LLVM 22 `llvm-cov report --show-mcdc-summary` columns are:
/// `Regions | Missed | Cover | Functions | Missed | Executed | Lines | Missed | Cover | Branches | Missed | Cover | MC/DC Conditions | Missed | Cover`
pub fn parse_llvm_cov_report(report: &str) -> Result<CoverageSummary, String> {
    let has_separator = report.lines().any(is_report_separator_line);
    let total_line = if has_separator {
        let mut found = None;
        for line in report.lines().rev() {
            if line.trim().is_empty() {
                continue;
            }
            if is_report_separator_line(line) {
                break;
            }
            if line.split_whitespace().next() == Some("TOTAL") {
                found = Some(line);
                break;
            }
        }
        found
    } else {
        report
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .filter(|line| line.split_whitespace().next() == Some("TOTAL"))
    };

    let Some(line) = total_line else {
        return Err(format!(
            "could not find TOTAL summary row in llvm-cov report:\n{report}"
        ));
    };

    let tokens: Vec<&str> = line.split_whitespace().collect();
    // Standard LLVM 22 `llvm-cov report --show-mcdc-summary` TOTAL row has 16 tokens:
    // TOTAL + 5 triples of (Total, Missed, Cover). Cover slots are indices 3, 6, 9, 12, 15.
    if tokens.len() == 16 {
        let parse_slot = |idx: usize, label: &str| -> Result<Option<f64>, String> {
            let tok = tokens[idx];
            if tok == "-" {
                return Ok(None);
            }
            let num_s = tok.strip_suffix('%').ok_or_else(|| {
                format!("unexpected {label} value '{tok}' in TOTAL row:\n{report}")
            })?;
            parse_percentage(num_s, "llvm-cov TOTAL percentage").map(Some)
        };
        let region_pct = parse_slot(3, "region")?;
        let function_pct = parse_slot(6, "function")?;
        let line_pct = parse_slot(9, "line")?;
        let branch_pct = parse_slot(12, "branch")?;
        let mcdc_pct = parse_slot(15, "MC/DC")?;
        return Ok(CoverageSummary {
            region_pct,
            function_pct,
            line_pct,
            branch_pct,
            mcdc_pct,
        });
    }

    let mut pcts: Vec<f64> = Vec::new();
    for tok in &tokens[1..] {
        if tok == &"-" {
            continue;
        }
        if let Some(num_s) = tok.strip_suffix('%') {
            let v = parse_percentage(num_s, "llvm-cov TOTAL percentage")?;
            pcts.push(v);
        }
    }
    if pcts.is_empty() {
        return Err(format!("TOTAL row has no percentages:\n{report}"));
    }
    let mcdc_pct = if tokens.last().copied() == Some("-") {
        None
    } else {
        Some(*pcts.last().unwrap())
    };
    let (region_pct, function_pct, line_pct, branch_pct) = if mcdc_pct.is_none() {
        (
            pcts.first().copied(),
            pcts.get(1).copied(),
            pcts.get(2).copied(),
            pcts.get(3).copied(),
        )
    } else if pcts.len() >= 5 {
        (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), Some(pcts[3]))
    } else if pcts.len() == 4 {
        (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), None)
    } else {
        (None, None, None, None)
    };
    Ok(CoverageSummary {
        region_pct,
        function_pct,
        line_pct,
        branch_pct,
        mcdc_pct,
    })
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
    if !thresholds.min_mcdc.is_finite()
        || thresholds.min_mcdc > 0.0
        || summary.mcdc_pct.is_some_and(|v| !v.is_finite())
    {
        check_threshold(
            "MC/DC",
            summary.mcdc_pct,
            thresholds.min_mcdc,
            &mut failures,
        );
    }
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

/// Collect `.profraw` inputs from explicit `--profraw` files and `--profraw-dir`
/// directories in deterministic lexical order, failing if any `--profraw-dir`
/// cannot be read or contains zero `.profraw` files.
pub fn collect_profraw_inputs(
    explicit_files: &[PathBuf],
    dirs: &[PathBuf],
) -> Result<Vec<PathBuf>, String> {
    let mut collected = Vec::new();
    for dir in dirs {
        let entries = fs::read_dir(dir)
            .map_err(|e| format!("failed to read --profraw-dir '{}': {e}", dir.display()))?;
        let mut dir_files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| {
                format!(
                    "failed to iterate entry in --profraw-dir '{}': {e}",
                    dir.display()
                )
            })?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("profraw") {
                dir_files.push(path);
            }
        }
        if dir_files.is_empty() {
            return Err(format!(
                "no .profraw files found in --profraw-dir '{}'",
                dir.display()
            ));
        }
        dir_files.sort();
        collected.extend(dir_files);
    }

    collected.extend(explicit_files.iter().cloned());
    collected.sort();
    collected.dedup();
    Ok(collected)
}

/// Validate every `.profraw` file's LLVM Raw Profile v10 header before invoking `llvm-profdata`.
pub fn validate_profraw_files(files: &[PathBuf]) -> Result<Vec<ProfRawHeaderInfo>, String> {
    if files.is_empty() {
        return Err("no .profraw input files provided".to_string());
    }
    let mut infos = Vec::with_capacity(files.len());
    for path in files {
        let mut file = fs::File::open(path)
            .map_err(|e| format!("failed to read .profraw '{}': {e}", path.display()))?;
        let mut header = [0u8; 128];
        let mut read_len = 0usize;
        while read_len < header.len() {
            match file.read(&mut header[read_len..]) {
                Ok(0) => break,
                Ok(n) => read_len += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(format!("failed to read .profraw '{}': {e}", path.display()));
                }
            }
        }
        let info = validate_profraw_v10_header(&header[..read_len])
            .map_err(|e| format!("invalid .profraw '{}': {e}", path.display()))?;
        infos.push(info);
    }
    Ok(infos)
}

pub fn run_llvm_coverage_pipeline_multi(
    elf: &Path,
    profraws: &[PathBuf],
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    validate_profraw_files(profraws)?;
    if let Some(parent) = profdata.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let mut merge_cmd = Command::new(&tc.llvm_profdata);
    merge_cmd.args(["merge", "-sparse"]);
    for p in profraws {
        merge_cmd.arg(p);
    }
    merge_cmd.arg("-o").arg(profdata);
    let merge = merge_cmd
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

pub fn run_llvm_coverage_pipeline(
    elf: &Path,
    profraw: &Path,
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    run_llvm_coverage_pipeline_multi(
        elf,
        &[profraw.to_path_buf()],
        profdata,
        ignore_filename_regex,
        tc,
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeneratedArtifacts {
    pub html: Option<PathBuf>,
    pub lcov: Option<PathBuf>,
    pub llvm_json: Option<PathBuf>,
    pub cobertura: Option<PathBuf>,
}

fn run_llvm_cov_export(
    elf: &Path,
    profdata: &Path,
    format: &str,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<String, String> {
    let mut cmd = Command::new(&tc.llvm_cov);
    cmd.arg("export")
        .arg(elf)
        .arg(format!("-instr-profile={}", profdata.display()))
        .arg(format!("--format={format}"));
    for re in ignore_filename_regex {
        cmd.arg(format!("--ignore-filename-regex={re}"));
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
    if !out.status.success() {
        return Err(format!(
            "llvm-cov export --format={format} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Generate requested coverage report exports (`html`, `lcov`, `llvm-json`, `cobertura`)
/// into `artifact_dir`.
pub fn generate_coverage_exports(
    elf: &Path,
    profdata: &Path,
    artifact_dir: &Path,
    formats: &[ReportFormat],
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<GeneratedArtifacts, String> {
    if formats.is_empty() {
        return Ok(GeneratedArtifacts::default());
    }
    fs::create_dir_all(artifact_dir)
        .map_err(|e| format!("failed to create {}: {e}", artifact_dir.display()))?;

    let mut want_html = false;
    let mut want_lcov = false;
    let mut want_llvm_json = false;
    let mut want_cobertura = false;
    for &fmt in formats {
        match fmt {
            ReportFormat::Html => want_html = true,
            ReportFormat::Lcov => want_lcov = true,
            ReportFormat::LlvmJson => want_llvm_json = true,
            ReportFormat::Cobertura => want_cobertura = true,
        }
    }
    let want_text = want_llvm_json || want_cobertura;

    let (html_res, lcov_res, text_res) = thread::scope(|scope| {
        let html_handle = want_html.then(|| {
            scope.spawn(move || -> Result<PathBuf, String> {
                let html_dir = artifact_dir.join("html");
                fs::create_dir_all(&html_dir)
                    .map_err(|e| format!("failed to create {}: {e}", html_dir.display()))?;
                let mut cmd = Command::new(&tc.llvm_cov);
                cmd.arg("show")
                    .arg(elf)
                    .arg(format!("-instr-profile={}", profdata.display()))
                    .arg("--format=html")
                    .arg("--show-mcdc")
                    .arg("--show-branches=count")
                    .arg(format!("--output-dir={}", html_dir.display()));
                for re in ignore_filename_regex {
                    cmd.arg(format!("--ignore-filename-regex={re}"));
                }
                let out = cmd
                    .output()
                    .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
                if !out.status.success() {
                    return Err(format!(
                        "llvm-cov show --format=html failed:\n{}",
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
                Ok(html_dir.join("index.html"))
            })
        });

        let lcov_handle = want_lcov.then(|| {
            scope.spawn(move || -> Result<PathBuf, String> {
                let lcov_text =
                    run_llvm_cov_export(elf, profdata, "lcov", ignore_filename_regex, tc)?;
                let lcov_path = artifact_dir.join("coverage.info");
                fs::write(&lcov_path, lcov_text)
                    .map_err(|e| format!("failed to write {}: {e}", lcov_path.display()))?;
                Ok(lcov_path)
            })
        });

        let text_handle = want_text.then(|| {
            scope.spawn(
                move || -> Result<(Option<PathBuf>, Option<PathBuf>), String> {
                    let llvm_json =
                        run_llvm_cov_export(elf, profdata, "text", ignore_filename_regex, tc)?;
                    let llvm_json_path = if want_llvm_json {
                        let json_path = artifact_dir.join("coverage.llvm.json");
                        fs::write(&json_path, &llvm_json)
                            .map_err(|e| format!("failed to write {}: {e}", json_path.display()))?;
                        Some(json_path)
                    } else {
                        None
                    };
                    let cobertura_path = if want_cobertura {
                        let xml = llvm_json_to_cobertura_xml(&llvm_json)?;
                        let xml_path = artifact_dir.join("cobertura.xml");
                        fs::write(&xml_path, xml)
                            .map_err(|e| format!("failed to write {}: {e}", xml_path.display()))?;
                        Some(xml_path)
                    } else {
                        None
                    };
                    Ok((llvm_json_path, cobertura_path))
                },
            )
        });

        let html_res = html_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov html export thread panicked".to_string()))
        });
        let lcov_res = lcov_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov lcov export thread panicked".to_string()))
        });
        let text_res = text_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov text export thread panicked".to_string()))
        });

        (html_res, lcov_res, text_res)
    });

    let mut artifacts = GeneratedArtifacts::default();
    if let Some(res) = html_res {
        artifacts.html = Some(res?);
    }
    if let Some(res) = lcov_res {
        artifacts.lcov = Some(res?);
    }
    if let Some(res) = text_res {
        let (llvm_json, cobertura) = res?;
        artifacts.llvm_json = llvm_json;
        artifacts.cobertura = cobertura;
    }

    Ok(artifacts)
}

fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn fmt_rate(covered: u64, valid: u64) -> String {
    if valid == 0 {
        return "0.000000".to_string();
    }
    let rate = (covered as f64) / (valid as f64);
    let normalized = if !rate.is_finite() || rate <= 0.0 {
        0.0
    } else if rate >= 1.0 {
        1.0
    } else {
        rate
    };
    format!("{normalized:.6}")
}

fn json_flag_truthy(val: &JsonValue) -> bool {
    val.as_bool()
        .or_else(|| val.as_u64().map(|n| n != 0))
        .unwrap_or(false)
}

fn extract_metric_counts(summary: &BTreeMap<String, JsonValue>, key: &str) -> (u64, u64) {
    let Some(obj) = summary.get(key).and_then(JsonValue::as_object) else {
        return (0, 0);
    };
    let count = obj.get("count").and_then(JsonValue::as_u64).unwrap_or(0);
    let covered = obj.get("covered").and_then(JsonValue::as_u64).unwrap_or(0);
    (covered, count)
}

struct CoberturaFileData {
    filename: String,
    class_name: String,
    lines_covered: u64,
    lines_valid: u64,
    branches_covered: u64,
    branches_valid: u64,
    line_hits: BTreeMap<u64, u64>,
    line_branches: BTreeMap<u64, (u64, u64)>,
}

/// Translate an LLVM 22 `llvm-cov export --format=text` JSON payload into
/// well-formed Cobertura XML using pure Rust and zero external dependencies.
pub fn llvm_json_to_cobertura_xml(llvm_json: &str) -> Result<String, String> {
    let root =
        parse_json(llvm_json).map_err(|e| format!("failed to parse LLVM JSON export: {e}"))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "LLVM JSON export root must be a JSON object".to_string())?;
    let data_arr = root_obj
        .get("data")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "LLVM JSON export missing 'data' array".to_string())?;

    let mut total_lines_covered = 0u64;
    let mut total_lines_valid = 0u64;
    let mut total_branches_covered = 0u64;
    let mut total_branches_valid = 0u64;
    let mut has_totals = false;

    let mut packages: BTreeMap<String, Vec<CoberturaFileData>> = BTreeMap::new();

    for entry in data_arr {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        if let Some(totals) = entry_obj.get("totals").and_then(JsonValue::as_object) {
            has_totals = true;
            let (lc, lv) = extract_metric_counts(totals, "lines");
            let (bc, bv) = extract_metric_counts(totals, "branches");
            total_lines_covered = total_lines_covered.saturating_add(lc);
            total_lines_valid = total_lines_valid.saturating_add(lv);
            total_branches_covered = total_branches_covered.saturating_add(bc);
            total_branches_valid = total_branches_valid.saturating_add(bv);
        }

        let Some(files) = entry_obj.get("files").and_then(JsonValue::as_array) else {
            continue;
        };
        for file_val in files {
            let Some(file_obj) = file_val.as_object() else {
                continue;
            };
            let Some(filename) = file_obj.get("filename").and_then(JsonValue::as_str) else {
                continue;
            };

            let mut line_hits: BTreeMap<u64, u64> = BTreeMap::new();
            if let Some(segments) = file_obj.get("segments").and_then(JsonValue::as_array) {
                for seg in segments {
                    let Some(arr) = seg.as_array() else {
                        continue;
                    };
                    if arr.len() < 6 {
                        continue;
                    }
                    let Some(line) = arr[0].as_u64() else {
                        continue;
                    };
                    let count = arr[2].as_u64().unwrap_or(0);
                    let has_count = json_flag_truthy(&arr[3]);
                    let is_gap = json_flag_truthy(&arr[5]);
                    if has_count && !is_gap && line > 0 {
                        line_hits
                            .entry(line)
                            .and_modify(|h| *h = (*h).max(count))
                            .or_insert(count);
                    }
                }
            }

            let mut line_branches: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
            if let Some(branches) = file_obj.get("branches").and_then(JsonValue::as_array) {
                for br in branches {
                    let Some(arr) = br.as_array() else {
                        continue;
                    };
                    if arr.len() < 6 {
                        continue;
                    }
                    let Some(line) = arr[0].as_u64() else {
                        continue;
                    };
                    let true_cnt = arr[4].as_u64().unwrap_or(0);
                    let false_cnt = arr[5].as_u64().unwrap_or(0);
                    let covered = u64::from(true_cnt > 0) + u64::from(false_cnt > 0);
                    if line > 0 {
                        line_branches
                            .entry(line)
                            .and_modify(|(c, v)| {
                                *c = c.saturating_add(covered);
                                *v = v.saturating_add(2);
                            })
                            .or_insert((covered, 2));
                        line_hits
                            .entry(line)
                            .or_insert_with(|| true_cnt.saturating_add(false_cnt));
                    }
                }
            }

            let (lines_covered, lines_valid, branches_covered, branches_valid) =
                if let Some(summary) = file_obj.get("summary").and_then(JsonValue::as_object) {
                    let (lc, lv) = extract_metric_counts(summary, "lines");
                    let (bc, bv) = extract_metric_counts(summary, "branches");
                    (lc, lv, bc, bv)
                } else {
                    let lv = line_hits.len() as u64;
                    let lc = line_hits.values().filter(|&&h| h > 0).count() as u64;
                    let (bc, bv) = line_branches
                        .values()
                        .fold((0u64, 0u64), |(ac, av), &(c, v)| {
                            (ac.saturating_add(c), av.saturating_add(v))
                        });
                    (lc, lv, bc, bv)
                };

            let path = Path::new(filename);
            let pkg_name = path
                .parent()
                .and_then(|p| p.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(".")
                .to_string();
            let class_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(filename)
                .to_string();

            packages
                .entry(pkg_name)
                .or_default()
                .push(CoberturaFileData {
                    filename: filename.to_string(),
                    class_name,
                    lines_covered,
                    lines_valid,
                    branches_covered,
                    branches_valid,
                    line_hits,
                    line_branches,
                });
        }
    }

    if !has_totals {
        for files in packages.values() {
            for f in files {
                total_lines_covered = total_lines_covered.saturating_add(f.lines_covered);
                total_lines_valid = total_lines_valid.saturating_add(f.lines_valid);
                total_branches_covered = total_branches_covered.saturating_add(f.branches_covered);
                total_branches_valid = total_branches_valid.saturating_add(f.branches_valid);
            }
        }
    }

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<!DOCTYPE coverage SYSTEM \"http://cobertura.sourceforge.net/xml/coverage-04.dtd\">\n",
    );
    xml.push_str(&format!(
        "<coverage line-rate=\"{}\" branch-rate=\"{}\" lines-covered=\"{}\" lines-valid=\"{}\" branches-covered=\"{}\" branches-valid=\"{}\" complexity=\"0\" version=\"1.9\" timestamp=\"0\">\n",
        fmt_rate(total_lines_covered, total_lines_valid),
        fmt_rate(total_branches_covered, total_branches_valid),
        total_lines_covered,
        total_lines_valid,
        total_branches_covered,
        total_branches_valid,
    ));
    xml.push_str("  <sources>\n    <source>.</source>\n  </sources>\n");
    xml.push_str("  <packages>\n");

    for (pkg_name, mut files) in packages {
        files.sort_by(|a, b| a.filename.cmp(&b.filename));
        let (pkg_lc, pkg_lv, pkg_bc, pkg_bv) =
            files.iter().fold((0u64, 0u64, 0u64, 0u64), |acc, f| {
                (
                    acc.0.saturating_add(f.lines_covered),
                    acc.1.saturating_add(f.lines_valid),
                    acc.2.saturating_add(f.branches_covered),
                    acc.3.saturating_add(f.branches_valid),
                )
            });
        xml.push_str(&format!(
            "    <package name=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" complexity=\"0\">\n",
            escape_xml_attr(&pkg_name),
            fmt_rate(pkg_lc, pkg_lv),
            fmt_rate(pkg_bc, pkg_bv),
        ));
        xml.push_str("      <classes>\n");
        for f in &files {
            xml.push_str(&format!(
                "        <class name=\"{}\" filename=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" complexity=\"0\">\n",
                escape_xml_attr(&f.class_name),
                escape_xml_attr(&f.filename),
                fmt_rate(f.lines_covered, f.lines_valid),
                fmt_rate(f.branches_covered, f.branches_valid),
            ));
            xml.push_str("          <methods/>\n");
            xml.push_str("          <lines>\n");
            for (&line_no, &hits) in &f.line_hits {
                if let Some(&(bc, bv)) = f.line_branches.get(&line_no) {
                    let pct = if bv == 0 {
                        0u64
                    } else {
                        ((bc as f64 / bv as f64) * 100.0).round() as u64
                    };
                    xml.push_str(&format!(
                        "            <line number=\"{line_no}\" hits=\"{hits}\" branch=\"true\" condition-coverage=\"{pct}% ({bc}/{bv})\"/>\n"
                    ));
                } else {
                    xml.push_str(&format!(
                        "            <line number=\"{line_no}\" hits=\"{hits}\" branch=\"false\"/>\n"
                    ));
                }
            }
            xml.push_str("          </lines>\n");
            xml.push_str("        </class>\n");
        }
        xml.push_str("      </classes>\n");
        xml.push_str("    </package>\n");
    }

    xml.push_str("  </packages>\n");
    xml.push_str("</coverage>\n");
    Ok(xml)
}

const STT_FILE: u8 = 4;

fn is_c_cpp_source_path(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "c" | "cc" | "cpp" | "cxx"
            )
        })
}

fn detect_elf32_c_cpp_units_from_sections(
    bytes: &[u8],
    sections: &[rustauto_elf::Elf32Shdr],
) -> Vec<String> {
    let mut units = Vec::new();
    let _ = rustauto_elf::visit_elf32_symbols(bytes, sections, |sym| {
        if sym.st_type() == STT_FILE {
            let name = String::from_utf8_lossy(sym.name);
            if is_c_cpp_source_path(&name) {
                units.push(name.into_owned());
            }
        }
        std::ops::ControlFlow::Continue(())
    });

    if units.is_empty() {
        for sh in sections {
            if sh.name != ".debug_str" || sh.sh_size == 0 {
                continue;
            }
            let off = sh.sh_offset as usize;
            let sz = sh.sh_size as usize;
            let Some(slice) = off.checked_add(sz).and_then(|end| bytes.get(off..end)) else {
                continue;
            };
            for raw in slice.split(|&b| b == 0) {
                if let Ok(s) = std::str::from_utf8(raw)
                    && is_c_cpp_source_path(s)
                {
                    units.push(s.to_string());
                }
            }
        }
    }

    units.sort();
    units.dedup();
    units
}

/// Inspect an ELF32 binary for C/C++ translation units via `.symtab` `STT_FILE`
/// symbols and (when absent) `.debug_str` filename strings.
pub fn detect_elf32_c_cpp_units(bytes: &[u8]) -> Vec<String> {
    let Ok((hdr, _)) = rustauto_elf::parse_elf32(bytes) else {
        return Vec::new();
    };
    let Ok(sections) = rustauto_elf::parse_elf32_sections(bytes, &hdr) else {
        return Vec::new();
    };
    detect_elf32_c_cpp_units_from_sections(bytes, &sections)
}

/// Extract C/C++ source filenames that have coverage rows in an `llvm-cov report` table.
pub fn extract_mapped_c_cpp_files_from_report(raw_report: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in raw_report.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("---") {
            continue;
        }
        if let Some(first_tok) = trimmed.split_whitespace().next()
            && first_tok != "Filename"
            && first_tok != "TOTAL"
            && is_c_cpp_source_path(first_tok)
        {
            files.push(first_tok.to_string());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// C/C++ instrumentation audit status recorded in `audit-manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CCppInstrumentationStatus {
    pub mode: String,
    pub c_cpp_units_detected: Vec<String>,
    pub c_cpp_mapped_files: Vec<String>,
    pub missing_c_cpp_coverage: bool,
    pub warning: Option<String>,
}

impl Default for CCppInstrumentationStatus {
    fn default() -> Self {
        Self {
            mode: "mcdc".to_string(),
            c_cpp_units_detected: Vec::new(),
            c_cpp_mapped_files: Vec::new(),
            missing_c_cpp_coverage: false,
            warning: None,
        }
    }
}

/// Audit whether any C/C++ debug units in `elf_bytes` are missing LLVM coverage
/// mapping records.
pub fn inspect_c_cpp_instrumentation(
    elf_bytes: &[u8],
    raw_report: Option<&str>,
    mode: &str,
) -> CCppInstrumentationStatus {
    let sections = rustauto_elf::parse_elf32(elf_bytes)
        .ok()
        .and_then(|(hdr, _)| rustauto_elf::parse_elf32_sections(elf_bytes, &hdr).ok());

    let c_cpp_units_detected = sections
        .as_deref()
        .map(|secs| detect_elf32_c_cpp_units_from_sections(elf_bytes, secs))
        .unwrap_or_default();
    let c_cpp_mapped_files = raw_report
        .map(extract_mapped_c_cpp_files_from_report)
        .unwrap_or_default();

    let has_covmap_section = sections.as_deref().is_some_and(|secs| {
        secs.iter()
            .any(|sh| sh.name == "__llvm_covmap" && sh.sh_size > 0)
    });

    let missing_c_cpp_coverage = !c_cpp_units_detected.is_empty()
        && (!has_covmap_section || (raw_report.is_some() && c_cpp_mapped_files.is_empty()));

    let warning = if missing_c_cpp_coverage {
        Some(format!(
            "ELF contains {} C/C++ debug unit(s) ({}) with zero LLVM coverage mapping records",
            c_cpp_units_detected.len(),
            c_cpp_units_detected.join(", ")
        ))
    } else {
        None
    };

    CCppInstrumentationStatus {
        mode: mode.to_string(),
        c_cpp_units_detected,
        c_cpp_mapped_files,
        missing_c_cpp_coverage,
        warning,
    }
}

#[derive(Debug, Clone)]
pub struct AuditManifest {
    pub target: String,
    pub target_profile: String,
    pub runner: RunnerKind,
    pub elf: PathBuf,
    pub profraw_inputs: Vec<PathBuf>,
    pub profdata: PathBuf,
    pub artifacts: GeneratedArtifacts,
    pub c_cpp_instrumentation: CCppInstrumentationStatus,
    pub summary: CoverageSummary,
    pub thresholds: ThresholdConfig,
    pub verdict: ThresholdVerdict,
}

pub fn render_audit_manifest_json(manifest: &AuditManifest) -> String {
    let profraws_json: Vec<String> = manifest
        .profraw_inputs
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();
    let failures_json: Vec<String> = manifest
        .verdict
        .failures
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let detected_units_json: Vec<String> = manifest
        .c_cpp_instrumentation
        .c_cpp_units_detected
        .iter()
        .map(|u| escape_json_string(u))
        .collect();
    let mapped_files_json: Vec<String> = manifest
        .c_cpp_instrumentation
        .c_cpp_mapped_files
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let c_cpp_warning_json = match &manifest.c_cpp_instrumentation.warning {
        Some(w) => escape_json_string(w),
        None => "null".to_string(),
    };

    format!(
        "{{\n\
  \"schema_version\": 1,\n\
  \"tool\": \"cargo-rustauto-cov\",\n\
  \"target\": {},\n\
  \"target_profile\": {},\n\
  \"runner\": {},\n\
  \"elf\": {},\n\
  \"profraw_inputs\": [{}],\n\
  \"profdata\": {},\n\
  \"artifacts\": {{\n\
    \"html\": {},\n\
    \"lcov\": {},\n\
    \"llvm_json\": {},\n\
    \"cobertura\": {}\n\
  }},\n\
  \"c_cpp_instrumentation\": {{\n\
    \"mode\": {},\n\
    \"c_cpp_units_detected\": [{}],\n\
    \"c_cpp_mapped_files\": [{}],\n\
    \"missing_c_cpp_coverage\": {},\n\
    \"warning\": {}\n\
  }},\n\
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
  \"verdict\": {{\n\
    \"passed\": {},\n\
    \"failures\": [{}]\n\
  }}\n\
}}\n",
        escape_json_string(&manifest.target),
        escape_json_string(&manifest.target_profile),
        escape_json_string(manifest.runner.as_str()),
        escape_json_string(&manifest.elf.display().to_string()),
        profraws_json.join(", "),
        escape_json_string(&manifest.profdata.display().to_string()),
        fmt_opt_path(manifest.artifacts.html.as_deref()),
        fmt_opt_path(manifest.artifacts.lcov.as_deref()),
        fmt_opt_path(manifest.artifacts.llvm_json.as_deref()),
        fmt_opt_path(manifest.artifacts.cobertura.as_deref()),
        escape_json_string(&manifest.c_cpp_instrumentation.mode),
        detected_units_json.join(", "),
        mapped_files_json.join(", "),
        manifest.c_cpp_instrumentation.missing_c_cpp_coverage,
        c_cpp_warning_json,
        fmt_opt_f64(manifest.summary.region_pct),
        fmt_opt_f64(manifest.summary.function_pct),
        fmt_opt_f64(manifest.summary.line_pct),
        fmt_opt_f64(manifest.summary.branch_pct),
        fmt_opt_f64(manifest.summary.mcdc_pct),
        fmt_f64(manifest.thresholds.min_mcdc),
        fmt_opt_f64(manifest.thresholds.min_branch),
        fmt_opt_f64(manifest.thresholds.min_line),
        manifest.verdict.passed,
        failures_json.join(", "),
    )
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
            fmt_opt_f64(s.mcdc_pct),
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
        assert_eq!(cfg.profraw, vec![PathBuf::from("/tmp/app.profraw")]);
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
        assert_eq!(sum.mcdc_pct, Some(100.0));
        assert!(evaluate_thresholds(&sum, &ThresholdConfig::default()).passed);

        let partial_report = "\
TOTAL                               7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 1    83.33%                   3                   1    66.67%
";
        let psum = parse_llvm_cov_report(partial_report).unwrap();
        assert_eq!(psum.branch_pct, Some(83.33));
        assert_eq!(psum.mcdc_pct, Some(66.67));

        let verdict = evaluate_thresholds(&psum, &ThresholdConfig::default());
        assert!(!verdict.passed);
        assert_eq!(verdict.failures.len(), 1);
        assert!(verdict.failures[0].contains("66.67%"));
    }

    #[test]
    fn parse_llvm_cov_report_ignores_total_prefixed_filenames_and_uses_final_summary_row() {
        for filename in ["TOTAL_stub.rs", "TOTAL/mod.rs", "TOTAL"] {
            let report = format!(
                concat!(
                    "Filename       Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Conditions Missed Cover\n",
                    "------------------------------------------------------------------------------------------------------------------------------------\n",
                    "{filename}  1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%\n",
                    "safety_core.rs 10 5   50.00%  2  0  100.00% 10  5   50.00%  4  2   50.00%  4  2   50.00%\n",
                    "------------------------------------------------------------------------------------------------------------------------------------\n",
                    "TOTAL          11 5   54.55%  3  0  100.00% 11  5   54.55%  6  2   66.67%  6  2   66.67%\n",
                    "\n",
                    "   \n",
                ),
                filename = filename
            );
            let sum = parse_llvm_cov_report(&report).unwrap();
            assert_eq!(sum.region_pct, Some(54.55), "filename={filename}");
            assert_eq!(sum.function_pct, Some(100.0), "filename={filename}");
            assert_eq!(sum.line_pct, Some(54.55), "filename={filename}");
            assert_eq!(sum.branch_pct, Some(66.67), "filename={filename}");
            assert_eq!(sum.mcdc_pct, Some(66.67), "filename={filename}");

            let thresholds = ThresholdConfig {
                min_mcdc: 100.0,
                min_branch: Some(100.0),
                min_line: Some(100.0),
            };
            let verdict = evaluate_thresholds(&sum, &thresholds);
            assert!(!verdict.passed, "filename={filename} must not bypass gates");
            assert_eq!(verdict.failures.len(), 3, "filename={filename}");
        }
    }

    #[test]
    fn parse_llvm_cov_report_fails_closed_without_valid_final_total_row() {
        // Bare `TOTAL` file row above the last separator with no final summary row.
        let missing_after_separator = "\
Filename       Regions Missed Cover
-----------------------------------
TOTAL          1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%
-----------------------------------

";
        assert!(parse_llvm_cov_report(missing_after_separator).is_err());

        // No separator and `TOTAL` is not the last non-empty line.
        let total_not_last = "\
TOTAL          1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%
safety_core.rs 10 5   50.00%  2  0  100.00% 10  5   50.00%  4  2   50.00%  4  2   50.00%
";
        assert!(parse_llvm_cov_report(total_not_last).is_err());

        // Single-line file starting with TOTAL prefix (not exact token).
        let prefixed_only = "TOTAL_stub.rs  1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%\n";
        assert!(parse_llvm_cov_report(prefixed_only).is_err());
    }

    #[test]
    fn extract_mapped_c_cpp_files_keeps_total_prefixed_c_sources() {
        let report = "\
Filename         Regions Missed Cover
-------------------------------------
TOTAL_driver.c        10      0 100.00%
safety_core.rs         5      0 100.00%
-------------------------------------
TOTAL                 15      0 100.00%
";
        assert_eq!(
            extract_mapped_c_cpp_files_from_report(report),
            vec!["TOTAL_driver.c".to_string()]
        );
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
        use rustauto_elf::test_support::{Elf32Builder, SymbolSpec};
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        builder
            .add_symbol(SymbolSpec::typed("_halt", 0x8000_0120, 4, 0x12, 1))
            .add_symbol(SymbolSpec::typed("g_prof_buf", 0xD000_0400, 2048, 0x11, 1));
        let elf = builder.build();

        assert_eq!(find_elf32_symbol(&elf, "_halt").unwrap(), 0x8000_0120);
        assert_eq!(find_elf32_symbol(&elf, "g_prof_buf").unwrap(), 0xD000_0400);
        assert!(find_elf32_symbol(&elf, "missing").is_err());

        let secs = list_elf32_sections(&elf).unwrap();
        assert!(secs.iter().any(|s| s == ".symtab"));
    }

    fn build_minimal_elf32_with_sections() -> (Vec<u8>, usize) {
        use rustauto_elf::test_support::{Elf32Builder, SectionSpec};
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
        let mut prf_names = SectionSpec::progbits("__llvm_prf_names", &[]);
        prf_names.sh_offset_override = Some(0);
        builder.add_section(prf_names);
        builder.build_with_shoff()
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
                mcdc_pct: Some(100.0),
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

        let client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        client.set_nodelay(true).unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let res = recv_rsp_packet(&mut reader);
        drop(reader);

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

    fn parse_rsp_mem_request(pkt: &str) -> (u32, usize) {
        let rest = pkt
            .strip_prefix('m')
            .expect("expected GDB-RSP memory read command");
        let (addr_hex, len_hex) = rest.split_once(',').expect("expected addr,len");
        let addr = u32::from_str_radix(addr_hex, 16).unwrap();
        let len = usize::from_str_radix(len_hex, 16).unwrap();
        (addr, len)
    }

    #[test]
    fn recv_rsp_packet_handles_back_to_back_packets_in_single_segment() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let mut combined = Vec::new();
        combined.push(b'+');
        combined.extend_from_slice(&encode_rsp_packet("OK"));
        combined.extend_from_slice(&encode_rsp_packet("T05"));
        combined.extend_from_slice(&encode_rsp_packet("01020304"));

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let _ = conn.set_nodelay(true);
            let _ = conn.set_read_timeout(Some(Duration::from_millis(500)));
            conn.write_all(&combined).unwrap();
            conn.shutdown(std::net::Shutdown::Write).unwrap();
            let mut ack_buf = Vec::new();
            let _ = conn.read_to_end(&mut ack_buf);
            ack_buf
        });

        let client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        client.set_nodelay(true).unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);

        assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "OK");
        assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "T05");
        assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "01020304");
        drop(reader);

        let ack_buf = server.join().unwrap();
        assert_eq!(ack_buf, b"+++");
    }

    #[test]
    fn read_rsp_memory_handles_short_replies_and_rejects_empty_reply() {
        let base_addr: u32 = 0x7001_0000;
        let expected: Vec<u8> = (0..1024usize)
            .map(|i| (i.wrapping_mul(37) & 0xff) as u8)
            .collect();

        // Part 1: Server caps each reply to 300 bytes regardless of requested chunk size.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_data = expected.clone();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            let mut offsets = Vec::new();
            while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
                let (req_addr, req_len) = parse_rsp_mem_request(&req);
                let off = (req_addr - base_addr) as usize;
                offsets.push(off);
                let send_len = req_len.min(300).min(server_data.len() - off);
                let reply = encode_hex_lower(&server_data[off..off + send_len]);
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet(&reply))
                    .unwrap();
                if off + send_len >= server_data.len() {
                    break;
                }
            }
            offsets
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
        drop(reader);

        let offsets = server.join().unwrap();
        assert_eq!(got, expected);
        assert_eq!(offsets, vec![0, 300, 600, 900]);

        // Part 2: Server returns empty non-error response "$#00".
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            let _ = recv_rsp_packet(&mut srv_reader).unwrap();
            srv_reader
                .get_mut()
                .write_all(&encode_rsp_packet(""))
                .unwrap();
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let err = read_rsp_memory(&mut reader, base_addr, 256).unwrap_err();
        drop(reader);
        server.join().unwrap();
        assert!(
            err.contains("empty response"),
            "expected empty response error, got: {err}"
        );
    }

    #[test]
    fn read_rsp_memory_falls_back_from_4k_to_256_on_error() {
        let base_addr: u32 = 0x7002_0000;
        let expected: Vec<u8> = (0..4096usize).map(|i| (i & 0xff) as u8).collect();

        // Part 1: Server rejects chunks > 256 with "E01" and succeeds at 256.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_data = expected.clone();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            let mut requested_lens = Vec::new();
            while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
                let (req_addr, req_len) = parse_rsp_mem_request(&req);
                requested_lens.push(req_len);
                if req_len > 256 {
                    srv_reader
                        .get_mut()
                        .write_all(&encode_rsp_packet("E01"))
                        .unwrap();
                    continue;
                }
                let off = (req_addr - base_addr) as usize;
                let reply = encode_hex_lower(&server_data[off..off + req_len]);
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet(&reply))
                    .unwrap();
                if off + req_len >= server_data.len() {
                    break;
                }
            }
            requested_lens
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
        drop(reader);

        let requested_lens = server.join().unwrap();
        assert_eq!(got, expected);
        assert_eq!(&requested_lens[..5], &[4096, 2048, 1024, 512, 256]);
        // Subsequent chunks stay at 256 without retrying larger sizes.
        assert!(requested_lens[5..].iter().all(|&len| len == 256));

        // Part 2: Server returns E01 even at 256 bytes -> propagates error.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            while recv_rsp_packet(&mut srv_reader).is_ok() {
                if srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet("E01"))
                    .is_err()
                {
                    break;
                }
            }
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let err = read_rsp_memory(&mut reader, base_addr, 512).unwrap_err();
        drop(reader);
        server.join().unwrap();
        assert!(
            err.contains("GDB-RSP memory read error") && err.contains("E01"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn read_rsp_memory_64k_loopback_completes_under_50ms() {
        let base_addr: u32 = 0x7001_0000;
        let expected: Vec<u8> = (0..65_536usize)
            .map(|i| ((i.wrapping_mul(131) ^ (i >> 8)) & 0xff) as u8)
            .collect();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_data = expected.clone();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            let mut request_count = 0usize;
            while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
                request_count += 1;
                let (req_addr, req_len) = parse_rsp_mem_request(&req);
                let off = (req_addr - base_addr) as usize;
                let reply = encode_hex_lower(&server_data[off..off + req_len]);
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet(&reply))
                    .unwrap();
                if off + req_len >= server_data.len() {
                    break;
                }
            }
            request_count
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);

        let start = std::time::Instant::now();
        let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
        let elapsed = start.elapsed();
        drop(reader);

        let request_count = server.join().unwrap();
        assert_eq!(got, expected);
        assert_eq!(request_count, 16);
        assert!(
            elapsed < Duration::from_millis(50),
            "64 KiB loopback read took {elapsed:?} (expected < 50ms)"
        );
    }

    fn build_winidea_test_elf32(
        entry: u32,
        phdrs: &[(u32, u32, u32, u32, u32)],
        extra_payload_len: usize,
    ) -> Vec<u8> {
        build_profile_test_elf32(rustauto_elf::EM_TRICORE, entry, phdrs, extra_payload_len)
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
    fn parse_llvm_cov_report_rejects_dash_mcdc_instead_of_aliasing_branch() {
        let dash_report = "\
Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover    MC/DC Conditions   Missed Conditions     Cover
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
foo.c                               4                 0   100.00%           1                 0   100.00%           4                 0   100.00%           2                 0   100.00%                   0                   0         -
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                               4                 0   100.00%           1                 0   100.00%           4                 0   100.00%           2                 0   100.00%                   0                   0         -
";
        let sum = parse_llvm_cov_report(dash_report).unwrap();
        assert_eq!(sum.branch_pct, Some(100.0));
        assert_eq!(sum.mcdc_pct, None);

        let strict_verdict = evaluate_thresholds(&sum, &ThresholdConfig::default());
        assert!(!strict_verdict.passed);
        assert!(
            strict_verdict
                .failures
                .iter()
                .any(|f| f.contains("MC/DC coverage unavailable")),
            "failures={:?}",
            strict_verdict.failures
        );

        let branch_only = ThresholdConfig {
            min_mcdc: 0.0,
            min_branch: Some(100.0),
            min_line: None,
        };
        assert!(evaluate_thresholds(&sum, &branch_only).passed);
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
        assert_eq!(sum.mcdc_pct, Some(0.0));
        assert!(!sum.mcdc_pct.unwrap().is_sign_negative());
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
                mcdc_pct: Some(bad),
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
            mcdc_pct: Some(0.0),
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
            mcdc_pct: Some(99.9999999995),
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
                mcdc_pct: Some(f64::NAN),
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

    fn make_valid_profraw_v10_bytes() -> Vec<u8> {
        let mut payload = vec![0u8; 192];
        payload[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
        payload[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
        payload[24..32].copy_from_slice(&1u64.to_le_bytes());
        payload[40..48].copy_from_slice(&4u64.to_le_bytes());
        payload[56..64].copy_from_slice(&2u64.to_le_bytes());
        payload[72..80].copy_from_slice(&16u64.to_le_bytes());
        payload
    }

    #[test]
    fn parse_args_supports_multi_profraw_dirs_formats_and_audit_bundle() {
        let args = svec(&[
            "--profraw",
            "/tmp/b.profraw",
            "--profraw=/tmp/a.profraw",
            "--profraw-dir",
            "/tmp/dir1",
            "--profraw-dir=/tmp/dir2",
            "--format",
            "html",
            "--format=lcov,cobertura",
            "--format",
            "llvm-json",
            "--format",
            "html",
            "--audit-bundle",
            "/tmp/audit-out",
        ]);
        let cfg = parse_args(&args).unwrap().unwrap();
        assert_eq!(
            cfg.profraw,
            vec![
                PathBuf::from("/tmp/b.profraw"),
                PathBuf::from("/tmp/a.profraw")
            ]
        );
        assert_eq!(
            cfg.profraw_dirs,
            vec![PathBuf::from("/tmp/dir1"), PathBuf::from("/tmp/dir2")]
        );
        assert_eq!(
            cfg.formats,
            vec![
                ReportFormat::Html,
                ReportFormat::Lcov,
                ReportFormat::Cobertura,
                ReportFormat::LlvmJson,
            ]
        );
        assert_eq!(cfg.audit_bundle, Some(PathBuf::from("/tmp/audit-out")));

        assert!(
            parse_args(&svec(&["--format", "xml"]))
                .unwrap_err()
                .contains("unknown report format")
        );
        assert!(
            parse_args(&svec(&["--format", "html,"]))
                .unwrap_err()
                .contains("unknown report format")
        );
    }

    #[test]
    fn collect_and_validate_profraw_inputs_lexical_order_and_errors() {
        let tmp = env::temp_dir().join("rustauto_cov_multi_profraw_test");
        let _ = fs::remove_dir_all(&tmp);
        let dir_a = tmp.join("suite_a");
        let dir_empty = tmp.join("empty_dir");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_empty).unwrap();

        let valid_bytes = make_valid_profraw_v10_bytes();
        let p_z = dir_a.join("z_run.profraw");
        let p_a = dir_a.join("a_run.profraw");
        let p_explicit = tmp.join("m_explicit.profraw");
        let p_ignored = dir_a.join("notes.txt");
        fs::write(&p_z, &valid_bytes).unwrap();
        fs::write(&p_a, &valid_bytes).unwrap();
        fs::write(&p_explicit, &valid_bytes).unwrap();
        fs::write(&p_ignored, b"not a profraw").unwrap();

        let collected = collect_profraw_inputs(
            &[p_explicit.clone(), p_a.clone()],
            std::slice::from_ref(&dir_a),
        )
        .unwrap();
        assert_eq!(
            collected,
            vec![p_explicit.clone(), p_a.clone(), p_z.clone()]
        );
        assert_eq!(validate_profraw_files(&collected).unwrap().len(), 3);

        // Empty --profraw-dir fails with a clear error before llvm-profdata
        let err_empty = collect_profraw_inputs(&[], std::slice::from_ref(&dir_empty)).unwrap_err();
        assert!(err_empty.contains("no .profraw files found"), "{err_empty}");

        // Corrupted .profraw header fails validation
        let p_bad = tmp.join("corrupt.profraw");
        fs::write(&p_bad, vec![0xDEu8; 192]).unwrap();
        let err_bad = validate_profraw_files(&[p_a.clone(), p_bad]).unwrap_err();
        assert!(
            err_bad.contains("invalid LLVM Raw Profile magic"),
            "{err_bad}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn llvm_json_to_cobertura_xml_translates_rates_lines_branches_and_escapes() {
        let sample_llvm_json = r#"{
  "type": "llvm.coverage.json.export",
  "version": "2.0.1",
  "data": [
    {
      "files": [
        {
          "filename": "tests/mcdc/mcdc_safety.rs",
          "segments": [
            [9, 1, 4, true, true, false],
            [10, 5, 4, true, true, false],
            [11, 9, 2, true, true, false],
            [13, 9, 2, true, true, false],
            [14, 5, 0, false, false, false]
          ],
          "branches": [
            [10, 8, 10, 21, 3, 1, 0, 0, 4],
            [10, 26, 10, 39, 1, 2, 0, 0, 4],
            [10, 43, 10, 63, 1, 1, 0, 0, 4]
          ],
          "summary": {
            "lines": { "count": 4, "covered": 4, "percent": 100.0 },
            "branches": { "count": 6, "covered": 6, "notcovered": 0, "percent": 100.0 }
          }
        },
        {
          "filename": "src/aux&<check>.rs",
          "segments": [
            [5, 1, 1, true, true, false],
            [6, 5, 0, true, true, false]
          ],
          "branches": [
            [5, 4, 5, 12, 1, 0, 0, 0, 4]
          ],
          "summary": {
            "lines": { "count": 2, "covered": 1, "percent": 50.0 },
            "branches": { "count": 2, "covered": 1, "notcovered": 1, "percent": 50.0 }
          }
        }
      ],
      "totals": {
        "lines": { "count": 6, "covered": 5, "percent": 83.33333333333334 },
        "branches": { "count": 8, "covered": 7, "notcovered": 1, "percent": 87.5 }
      }
    }
  ]
}"#;
        let xml = llvm_json_to_cobertura_xml(sample_llvm_json).unwrap();
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("line-rate=\"0.833333\""), "{xml}");
        assert!(xml.contains("branch-rate=\"0.875000\""), "{xml}");
        assert!(
            xml.contains("lines-covered=\"5\" lines-valid=\"6\""),
            "{xml}"
        );
        assert!(
            xml.contains("branches-covered=\"7\" branches-valid=\"8\""),
            "{xml}"
        );
        assert!(
            xml.contains(
                "<line number=\"10\" hits=\"4\" branch=\"true\" condition-coverage=\"100% (6/6)\"/>"
            ),
            "{xml}"
        );
        assert!(
            xml.contains(
                "<line number=\"5\" hits=\"1\" branch=\"true\" condition-coverage=\"50% (1/2)\"/>"
            ),
            "{xml}"
        );
        assert!(
            xml.contains("filename=\"src/aux&amp;&lt;check&gt;.rs\""),
            "{xml}"
        );

        assert!(llvm_json_to_cobertura_xml("not json").is_err());
        assert!(llvm_json_to_cobertura_xml("{}").is_err());
    }

    #[test]
    fn render_audit_manifest_json_emits_valid_parseable_manifest() {
        let manifest = AuditManifest {
            target: DEFAULT_TARGET.to_string(),
            target_profile: TC3XX_PROFILE.name.to_string(),
            runner: RunnerKind::None,
            elf: PathBuf::from("build/mcdc/app.elf"),
            profraw_inputs: vec![
                PathBuf::from("build/mcdc/a.profraw"),
                PathBuf::from("build/mcdc/b.profraw"),
            ],
            profdata: PathBuf::from("build/bundle/coverage.profdata"),
            artifacts: GeneratedArtifacts {
                html: Some(PathBuf::from("build/bundle/html/index.html")),
                lcov: Some(PathBuf::from("build/bundle/coverage.info")),
                llvm_json: Some(PathBuf::from("build/bundle/coverage.llvm.json")),
                cobertura: Some(PathBuf::from("build/bundle/cobertura.xml")),
            },
            c_cpp_instrumentation: CCppInstrumentationStatus {
                mode: "mcdc".to_string(),
                c_cpp_units_detected: vec!["sensor_c.c".to_string(), "ctrl_cpp.cpp".to_string()],
                c_cpp_mapped_files: vec!["sensor_c.c".to_string(), "ctrl_cpp.cpp".to_string()],
                missing_c_cpp_coverage: false,
                warning: None,
            },
            summary: CoverageSummary {
                region_pct: Some(100.0),
                function_pct: Some(100.0),
                line_pct: Some(100.0),
                branch_pct: Some(100.0),
                mcdc_pct: Some(100.0),
            },
            thresholds: ThresholdConfig::default(),
            verdict: ThresholdVerdict {
                passed: true,
                failures: Vec::new(),
            },
        };
        let rendered = render_audit_manifest_json(&manifest);
        let parsed = parse_json(&rendered).expect("manifest JSON must parse cleanly");
        let obj = parsed.as_object().unwrap();
        assert_eq!(
            obj.get("target").and_then(JsonValue::as_str),
            Some(DEFAULT_TARGET)
        );
        assert_eq!(
            obj.get("target_profile").and_then(JsonValue::as_str),
            Some("tc3xx")
        );
        let c_cpp = obj
            .get("c_cpp_instrumentation")
            .and_then(JsonValue::as_object)
            .unwrap();
        assert_eq!(c_cpp.get("mode").and_then(JsonValue::as_str), Some("mcdc"));
        assert_eq!(
            c_cpp
                .get("missing_c_cpp_coverage")
                .and_then(JsonValue::as_bool),
            Some(false)
        );
        assert_eq!(
            obj.get("profraw_inputs")
                .and_then(JsonValue::as_array)
                .unwrap()
                .len(),
            2
        );
        let artifacts = obj.get("artifacts").and_then(JsonValue::as_object).unwrap();
        assert_eq!(
            artifacts.get("html").and_then(JsonValue::as_str),
            Some("build/bundle/html/index.html")
        );
        assert_eq!(
            artifacts.get("cobertura").and_then(JsonValue::as_str),
            Some("build/bundle/cobertura.xml")
        );
        let verdict = obj.get("verdict").and_then(JsonValue::as_object).unwrap();
        assert_eq!(
            verdict.get("passed").and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[test]
    fn build_cargo_mcdc_command_exports_cov_mode_and_zero_z_flags() {
        let cfg = CliConfig {
            target: "tricore-tc162-unknown-none-eabi".to_string(),
            ..CliConfig::default()
        };
        let tc = ToolchainPaths {
            rustc: PathBuf::from("/nonexistent/rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };
        let cmd = build_cargo_mcdc_command(&cfg, &tc);
        let envs: BTreeMap<String, String> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
            .collect();

        assert_eq!(
            envs.get(ENV_RUSTAUTO_COV_MODE).map(String::as_str),
            Some("mcdc")
        );
        let rustflags = envs
            .get("CARGO_ENCODED_RUSTFLAGS")
            .expect("CARGO_ENCODED_RUSTFLAGS set");
        assert!(
            cmd.get_envs().any(|(k, v)| k == "RUSTFLAGS" && v.is_none()),
            "RUSTFLAGS must be cleared when CARGO_ENCODED_RUSTFLAGS is set"
        );
        let parts: Vec<&str> = rustflags.split('\x1f').collect();
        assert!(
            parts
                .windows(2)
                .any(|w| w == ["-C", "instrument-coverage=mcdc"])
        );
        assert!(parts.windows(2).any(|w| w == ["-C", "opt-level=0"]));
        assert!(parts.contains(&"-g"));
        assert!(
            !parts.iter().any(|p| p.starts_with("-Z")),
            "CARGO_ENCODED_RUSTFLAGS must not contain unstable -Z flags: {parts:?}"
        );
    }

    #[test]
    fn parse_config_includes_build_and_target_rustflags() {
        let cfg = "\
[build]
rustflags = [\"-C\", \"link-arg=-Map=out.map\"]
[target.tricore-tc162-unknown-none-eabi]
rustflags = [\"-C\", \"link-arg=-Tmem.x\"]
";
        assert_eq!(
            parse_target_rustflags_from_config(cfg, "tricore-tc162-unknown-none-eabi"),
            vec!["-C", "link-arg=-Map=out.map", "-C", "link-arg=-Tmem.x"]
        );
    }

    #[test]
    fn run_qemu_rsp_session_rejects_z0_error_and_premature_exit() {
        let run_mock = |z0_reply: &'static str, c_reply: &'static str| -> Result<Vec<u8>, String> {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                let mut r = BufReader::new(stream);
                while let Ok(pkt) = recv_rsp_packet(&mut r) {
                    if pkt.starts_with("Z0,") {
                        r.get_mut().write_all(&encode_rsp_packet(z0_reply)).unwrap();
                        if z0_reply != "OK" {
                            break;
                        }
                    } else if pkt == "c" {
                        r.get_mut().write_all(&encode_rsp_packet(c_reply)).unwrap();
                        break;
                    }
                }
            });
            let client = TcpStream::connect(addr).unwrap();
            let mut reader = BufReader::new(client);
            let res =
                run_qemu_rsp_session(&mut reader, 0x1000, 0x2000, QemuLenSource::TriCoreRegD2, 2);
            drop(reader);
            srv.join().unwrap();
            res
        };

        let z0_err = run_mock("E01", "T05").unwrap_err();
        assert!(z0_err.contains("Z0"), "z0_err={z0_err}");
        let exit_err = run_mock("OK", "W00").unwrap_err();
        assert!(exit_err.contains("prematurely"), "exit_err={exit_err}");
    }

    #[test]
    fn resolves_target_profiles_from_target_triple_and_explicit_override() {
        assert_eq!(
            resolve_target_profile("tricore-tc162-unknown-none-eabi", None).unwrap(),
            &TC3XX_PROFILE
        );
        assert_eq!(
            resolve_target_profile("tricore-tc18-unknown-none-eabi", None).unwrap(),
            &TC4D9XP_PROFILE
        );
        assert_eq!(
            resolve_target_profile("rh850-g4mh-unknown-none-eabi", None).unwrap(),
            &RH850_U2B24E_PROFILE
        );
        assert_eq!(
            resolve_target_profile("rh850-g3m-unknown-none-ccrh", None).unwrap(),
            &RH850_U2B24E_PROFILE
        );
        assert_eq!(
            resolve_target_profile("tricore-tc162-unknown-none-eabi", Some("tc4d9xp")).unwrap(),
            &TC4D9XP_PROFILE
        );
        assert!(resolve_target_profile("x86_64-unknown-linux-gnu", None).is_err());
        assert!(lookup_target_profile("unknown-chip").is_err());

        // CLI parsing auto-selects RH850 mailbox and QEMU defaults unless overridden.
        let rh_cfg = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "winidea",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(rh_cfg.winidea.mailbox_addr, RH850_U2B24E_MAILBOX_ADDR);
        assert_eq!(rh_cfg.qemu_bin, "qemu-system-rh850");
        assert_eq!(rh_cfg.qemu_cpu, "rh850g4mh");
    }

    fn build_profile_test_elf32(
        e_machine: u16,
        entry: u32,
        phdrs: &[(u32, u32, u32, u32, u32)],
        extra_payload_len: usize,
    ) -> Vec<u8> {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, e_machine);
        builder.entry(entry).extra_zero_payload(extra_payload_len);
        for &(p_type, p_offset, p_paddr, p_filesz, p_memsz) in phdrs {
            builder.add_phdr(ProgramHeaderSpec::raw(
                p_type, p_offset, p_paddr, p_filesz, p_memsz,
            ));
        }
        builder.build()
    }

    #[test]
    fn elf32_ram_window_validation_covers_tc4d9xp_tc3xx_and_rh850_u2b24e() {
        let data_off = (52 + 2 * 32) as u32;

        // 1. TC4D9XP accepts PSPR0 + DSPR0 (0x7001_0000..0x7003_8000) and rejects lower DSPR0 (0x7000_0000).
        let tc4_ok = build_profile_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[
                (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
                (rustauto_elf::PT_LOAD, data_off + 16, 0x7001_0000, 8, 0x1000),
            ],
            64,
        );
        validate_winidea_elf32_for_profile(
            &tc4_ok,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
            &TC4D9XP_PROFILE,
        )
        .unwrap();

        let tc4_oob = build_profile_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[
                (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
                (rustauto_elf::PT_LOAD, data_off + 16, 0x7000_0000, 8, 0x1000),
            ],
            64,
        );
        assert!(
            validate_winidea_elf32_for_profile(
                &tc4_oob,
                0x7010_0020,
                0x7002_0000,
                DEFAULT_HIL_MAILBOX_ADDR,
                &TC4D9XP_PROFILE,
            )
            .unwrap_err()
            .contains("refusing non-RAM")
        );

        // 2. TC3xx accepts DSPR0 starting at 0x7000_0000..0x7003_C000 and rejects PFLASH (0x8000_0000).
        validate_winidea_elf32_for_profile(
            &tc4_oob,
            0x7010_0020,
            0x7003_9000,
            DEFAULT_HIL_MAILBOX_ADDR,
            &TC3XX_PROFILE,
        )
        .unwrap();
        let tc3_pflash = build_profile_test_elf32(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[
                (rustauto_elf::PT_LOAD, data_off, 0x8000_0000, 16, 16),
                (rustauto_elf::PT_LOAD, data_off + 16, 0x7000_0000, 8, 8),
            ],
            64,
        );
        assert!(
            validate_winidea_elf32_for_profile(
                &tc3_pflash,
                0x7010_0020,
                0x7001_0000,
                DEFAULT_HIL_MAILBOX_ADDR,
                &TC3XX_PROFILE,
            )
            .unwrap_err()
            .contains("refusing non-RAM")
        );

        // 3. RH850/U2B24E accepts Cluster RAM (0xFE00_0000..0xFE06_0000) + Local RAM (0xFDE0_0000..0xFDE1_0000)
        //    and rejects Code Flash (0x0000_0000) or TC4D9XP RAM (0x7010_0000).
        let rh_ok = build_profile_test_elf32(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[
                (rustauto_elf::PT_LOAD, data_off, 0xFE00_0000, 16, 16),
                (rustauto_elf::PT_LOAD, data_off + 16, 0xFDE0_0100, 8, 0x1000),
            ],
            64,
        );
        validate_winidea_elf32_for_profile(
            &rh_ok,
            0xFE00_0040,
            0xFDE0_2000,
            RH850_U2B24E_MAILBOX_ADDR,
            &RH850_U2B24E_PROFILE,
        )
        .unwrap();

        let rh_flash = build_profile_test_elf32(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[
                (rustauto_elf::PT_LOAD, data_off, 0x0000_0000, 16, 16),
                (rustauto_elf::PT_LOAD, data_off + 16, 0xFDE0_0100, 8, 8),
            ],
            64,
        );
        assert!(
            validate_winidea_elf32_for_profile(
                &rh_flash,
                0xFE00_0040,
                0xFDE0_2000,
                RH850_U2B24E_MAILBOX_ADDR,
                &RH850_U2B24E_PROFILE,
            )
            .unwrap_err()
            .contains("refusing non-RAM")
        );
    }

    fn build_elf32_with_load_and_symbols(
        e_machine: u16,
        entry: u32,
        phdrs: &[(u32, u32, u32)],   // (p_paddr, p_filesz, p_memsz)
        symbols: &[(&str, u32, u8)], // (name, st_value, st_info)
        extra_sections: &[(&str, &[u8])],
    ) -> Vec<u8> {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SectionSpec, SymbolSpec,
        };
        let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, e_machine);
        builder.entry(entry).with_symtab();
        for &(p_paddr, p_filesz, p_memsz) in phdrs {
            builder.add_phdr(ProgramHeaderSpec::load_fill(
                p_paddr, p_filesz, p_memsz, 0xAA,
            ));
        }
        for &(name, val, info) in symbols {
            builder.add_symbol(SymbolSpec::typed(name, val, 4, info, 1));
        }
        for &(name, data) in extra_sections {
            builder.add_section(SectionSpec::progbits(name, data));
        }
        builder.build()
    }

    #[test]
    fn winidea_bridge_sets_psw_for_tricore_and_skips_psw_with_rh850_mailbox() {
        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_winidea_mock_bridge_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let py_pkg = tmp.join("mock_py/isystem");
        fs::create_dir_all(&py_pkg).unwrap();
        fs::write(py_pkg.join("__init__.py"), "").unwrap();

        let mock_connect_py = r#"
import json, os, struct
from pathlib import Path

LOG_PATH = Path(os.environ["MOCK_IC_LOG"])
PROFRAW_SIZE = 192
MAILBOX_MAGIC = 0xC0DE0010

class IConnectDebug:
    fMonitor = 0

class CValueType:
    def __init__(self, bits, val):
        self.bits = bits
        self.val = val

def VectorBYTE(b):
    return bytes(b)

class ConnectionMgr:
    def connect(self, host, port):
        pass
    def disconnect(self):
        pass

class CSessionCtrl:
    def __init__(self, cmgr):
        pass
    def begin_attach(self):
        pass

class CExecutionController:
    def __init__(self, cmgr):
        pass
    def reset(self):
        pass
    def waitUntilStopped(self, timeout_ms):
        return True
    def runUntilAddress(self, area, addr):
        pass
    def run(self):
        pass
    def stop(self):
        pass

class CDataController:
    def __init__(self, cmgr):
        self.events = []
    def _record(self, ev):
        with LOG_PATH.open("a", encoding="utf-8") as f:
            f.write(json.dumps(ev) + "\n")
    def writeMemory(self, flags, area, addr, size, bpa, payload):
        self._record({"op": "writeMemory", "addr": addr, "size": size})
    def writeRegister(self, flags, name, val):
        self._record({"op": "writeRegister", "name": name, "val": val.val})
    def readMemory(self, flags, area, addr, size, bpa):
        self._record({"op": "readMemory", "addr": addr, "size": size})
        if size == 16:
            return struct.pack("<IIII", MAILBOX_MAGIC, PROFRAW_SIZE, 0, 1)
        return b"\xab" * size
"#;
        fs::write(py_pkg.join("connect.py"), mock_connect_py).unwrap();

        let tc = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };
        let py_path = tmp.join("mock_py");

        // 1. TriCore TC4D9XP profile: must write PSW=0x00000B80 and read mailbox 0x70030000.
        let tc4_elf = tmp.join("tc4d9.elf");
        let tc4_bytes = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
            &[
                ("_halt", 0x7010_0010, 0x12),
                ("g_prof_buf", 0x7002_0000, 0x11),
            ],
            &[],
        );
        fs::write(&tc4_elf, &tc4_bytes).unwrap();
        let tc4_log = tmp.join("tc4.log");
        let tc4_out = tmp.join("tc4.profraw");
        let tc4_cfg = parse_args(&svec(&[
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "--runner",
            "winidea",
        ]))
        .unwrap()
        .unwrap();
        let n = extract_profile_winidea_with_python(
            &tc4_elf,
            &tc4_out,
            &tc4_cfg,
            &tc,
            "python3",
            &[
                ("PYTHONPATH", py_path.to_str().unwrap()),
                ("MOCK_IC_LOG", tc4_log.to_str().unwrap()),
            ],
        )
        .expect("TriCore mock winIDEA extraction");
        assert_eq!(n, 192);
        let tc4_events = fs::read_to_string(&tc4_log).unwrap();
        assert!(
            tc4_events.contains("\"name\": \"PSW\", \"val\": 2944"),
            "expected PSW=0x00000B80 (2944) write for TriCore, got:\n{tc4_events}"
        );
        assert!(
            tc4_events.contains("\"op\": \"readMemory\", \"addr\": 1879244800, \"size\": 16"),
            "expected mailbox read at 0x70030000 (1879244800), got:\n{tc4_events}"
        );

        // 2. RH850/U2B24E profile: must NOT write PSW and must use mailbox 0xFDE00000.
        let rh_elf = tmp.join("rh850.elf");
        let rh_bytes = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[(0xFE00_0000, 16, 16), (0xFDE0_0100, 8, 0x1000)],
            &[
                ("_halt", 0xFE00_0020, 0x12),
                ("g_prof_buf", 0xFDE0_2000, 0x11),
            ],
            &[],
        );
        fs::write(&rh_elf, &rh_bytes).unwrap();
        let rh_log = tmp.join("rh850.log");
        let rh_out = tmp.join("rh850.profraw");
        let rh_cfg = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "winidea",
        ]))
        .unwrap()
        .unwrap();
        let n_rh = extract_profile_winidea_with_python(
            &rh_elf,
            &rh_out,
            &rh_cfg,
            &tc,
            "python3",
            &[
                ("PYTHONPATH", py_path.to_str().unwrap()),
                ("MOCK_IC_LOG", rh_log.to_str().unwrap()),
            ],
        )
        .expect("RH850 mock winIDEA extraction");
        assert_eq!(n_rh, 192);
        let rh_events = fs::read_to_string(&rh_log).unwrap();
        assert!(
            !rh_events.contains("\"PSW\""),
            "RH850 profile must skip TriCore PSW register write, got:\n{rh_events}"
        );
        assert!(
            rh_events.contains("\"name\": \"PC\", \"val\": 4261412864"),
            "expected PC=0xFE000000 (4261412864) write for RH850, got:\n{rh_events}"
        );
        assert!(
            rh_events.contains("\"op\": \"readMemory\", \"addr\": 4259315712, \"size\": 16"),
            "expected RH850 mailbox read at 0xFDE00000 (4259315712), got:\n{rh_events}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn qemu_profile_dispatch_and_non_tricore_rsp_length_retrieval() {
        // 1. Verify QEMU command construction dispatches by profile (no hardcoded tricore_testboard).
        let rh_cfg = parse_args(&svec(&["--target", "rh850-g4mh-unknown-none-eabi"]))
            .unwrap()
            .unwrap();
        let rh_profile = rh_cfg.resolve_profile().unwrap();
        let (rh_bin, rh_args) =
            build_qemu_command_args(&rh_cfg, rh_profile, Path::new("/tmp/rh850.elf"), 12345);
        assert_eq!(rh_bin, "qemu-system-rh850");
        assert_eq!(rh_args[0], "-M");
        assert_eq!(rh_args[1], "rh850-u2b24e");
        assert!(!rh_args.iter().any(|a| a == "tricore_testboard"));
        assert_eq!(rh_args[2], "-cpu");
        assert_eq!(rh_args[3], "rh850g4mh");

        // 2. Verify GDB-RSP session for RH850 reads length from symbol/mailbox and never sends 'g'.
        let buf_addr: u32 = 0xFDE0_2000;
        let mbox_addr: u32 = RH850_U2B24E_MAILBOX_ADDR;
        let payload = make_valid_profraw_v10_bytes();
        let payload_len = payload.len() as u32;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_payload = payload.clone();
        let server = thread::spawn(move || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_nodelay(true).unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
            let mut seen_cmds = Vec::new();
            while let Ok(pkt) = recv_rsp_packet(&mut srv_reader) {
                seen_cmds.push(pkt.clone());
                if pkt.starts_with("Z0,") {
                    srv_reader
                        .get_mut()
                        .write_all(&encode_rsp_packet("OK"))
                        .unwrap();
                } else if pkt == "c" {
                    srv_reader
                        .get_mut()
                        .write_all(&encode_rsp_packet("T05"))
                        .unwrap();
                } else if pkt.starts_with('m') {
                    let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                    if req_addr == mbox_addr && req_len == 16 {
                        let mut mb = Vec::with_capacity(16);
                        mb.extend_from_slice(&WINIDEA_MAILBOX_MAGIC.to_le_bytes());
                        mb.extend_from_slice(&payload_len.to_le_bytes());
                        mb.extend_from_slice(&0u32.to_le_bytes());
                        mb.extend_from_slice(&1u32.to_le_bytes());
                        let reply = encode_hex_lower(&mb);
                        srv_reader
                            .get_mut()
                            .write_all(&encode_rsp_packet(&reply))
                            .unwrap();
                    } else {
                        let off = (req_addr - buf_addr) as usize;
                        let reply = encode_hex_lower(&server_payload[off..off + req_len]);
                        srv_reader
                            .get_mut()
                            .write_all(&encode_rsp_packet(&reply))
                            .unwrap();
                    }
                } else if pkt == "k" {
                    break;
                }
            }
            seen_cmds
        });

        let client = TcpStream::connect(addr).unwrap();
        client.set_nodelay(true).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
        let got = run_qemu_rsp_session(
            &mut reader,
            0xFE00_0020,
            buf_addr,
            QemuLenSource::Mailbox(mbox_addr),
            rh_profile.qemu_breakpoint_kind,
        )
        .unwrap();
        drop(reader);

        let seen_cmds = server.join().unwrap();
        assert_eq!(got, payload);
        assert!(
            !seen_cmds.iter().any(|c| c == "g"),
            "RH850 QEMU extraction must not request TriCore 'g' register dump: {seen_cmds:?}"
        );
        assert!(
            seen_cmds
                .iter()
                .any(|c| c == &format!("m{:x},10", RH850_U2B24E_MAILBOX_ADDR)),
            "expected mailbox memory read in RSP commands: {seen_cmds:?}"
        );
    }

    #[test]
    fn inspect_c_cpp_instrumentation_warns_when_native_units_have_zero_covmap() {
        // ELF with C/C++ STT_FILE units but NO __llvm_covmap section -> warns.
        let uninstrumented = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16)],
            &[
                ("sensor_c.c", 0, STT_FILE),
                ("ctrl_cpp.cpp", 0, STT_FILE),
                ("main.rs", 0, STT_FILE),
            ],
            &[],
        );
        let rust_only_report =
            "Filename Regions Missed Cover\nmain.rs 7 0 100.00%\nTOTAL 7 0 100.00%\n";
        let status_missing =
            inspect_c_cpp_instrumentation(&uninstrumented, Some(rust_only_report), "mcdc");
        assert_eq!(
            status_missing.c_cpp_units_detected,
            vec!["ctrl_cpp.cpp", "sensor_c.c"]
        );
        assert!(status_missing.c_cpp_mapped_files.is_empty());
        assert!(status_missing.missing_c_cpp_coverage);
        assert!(
            status_missing
                .warning
                .as_deref()
                .unwrap()
                .contains("zero LLVM coverage mapping records")
        );

        // ELF with C/C++ STT_FILE units AND __llvm_covmap + C/C++ report rows -> clean.
        let instrumented = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16)],
            &[
                ("sensor_c.c", 0, STT_FILE),
                ("ctrl_cpp.cpp", 0, STT_FILE),
                ("main.rs", 0, STT_FILE),
            ],
            &[("__llvm_covmap", &[1, 2, 3, 4])],
        );
        let mixed_report = "\
Filename Regions Missed Cover
csrc/sensor_c.c 4 0 100.00%
csrc/ctrl_cpp.cpp 6 0 100.00%
src/main.rs 7 0 100.00%
TOTAL 17 0 100.00%
";
        let status_ok = inspect_c_cpp_instrumentation(&instrumented, Some(mixed_report), "mcdc");
        assert!(!status_ok.missing_c_cpp_coverage);
        assert!(status_ok.warning.is_none());
        assert_eq!(
            status_ok.c_cpp_mapped_files,
            vec!["csrc/ctrl_cpp.cpp", "csrc/sensor_c.c"]
        );
    }

    #[test]
    fn preflight_rejects_rh850_default_qemu_and_allows_overrides_and_offline_modes() {
        // TargetProfile marks upstream QEMU support accurately.
        const {
            assert!(TC4D9XP_PROFILE.upstream_qemu_supported);
            assert!(TC3XX_PROFILE.upstream_qemu_supported);
            assert!(!RH850_U2B24E_PROFILE.upstream_qemu_supported);
        }

        // 1. Default RH850 with QEMU runner fails preflight and lists all alternatives.
        let rh_default = parse_args(&svec(&["--target", "rh850-g4mh-unknown-none-elf"]))
            .unwrap()
            .unwrap();
        let err = validate_runner_preflight(&rh_default).unwrap_err();
        assert!(
            err.contains("upstream QEMU does not ship an RH850 CPU emulator"),
            "err={err}"
        );
        for flag in [
            "--runner winidea",
            "--profraw",
            "--profraw-dir",
            "--reassemble-chunks",
            "--build-only",
            "--qemu-bin <path>",
        ] {
            assert!(
                err.contains(flag),
                "expected '{flag}' in preflight error:\n{err}"
            );
        }

        // 2. Explicit --qemu-bin bypasses RH850 upstream QEMU preflight rejection.
        let rh_custom_qemu = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--qemu-bin",
            "/opt/custom/qemu-system-rh850",
        ]))
        .unwrap()
        .unwrap();
        assert!(validate_runner_preflight(&rh_custom_qemu).is_ok());

        // 3. Offline inputs, --build-only, and --runner winidea pass preflight on RH850.
        for args in [
            &["--target", "rh850-g4mh-unknown-none-elf", "--build-only"][..],
            &[
                "--target",
                "rh850-g4mh-unknown-none-elf",
                "--runner",
                "winidea",
            ][..],
            &[
                "--target",
                "rh850-g4mh-unknown-none-elf",
                "--profraw",
                "a.profraw",
            ][..],
            &[
                "--target",
                "rh850-g4mh-unknown-none-elf",
                "--profraw-dir",
                "captures",
            ][..],
            &[
                "--target",
                "rh850-g4mh-unknown-none-elf",
                "--reassemble-chunks",
                "chunks",
            ][..],
            &["--target", "tricore-tc162-unknown-none-eabi"][..],
        ] {
            let cfg = parse_args(&svec(args)).unwrap().unwrap();
            assert!(
                validate_runner_preflight(&cfg).is_ok(),
                "expected preflight Ok for args={args:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn extract_profile_qemu_reports_missing_binary_early_exit_timeout_and_rsp_stderr() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::Instant;

        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_qemu_diag_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let elf_path = tmp.join("test_app.elf");
        let elf_bytes = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
            &[
                ("_halt", 0x7010_0010, 0x12),
                ("g_prof_buf", 0x7002_0000, 0x11),
            ],
            &[],
        );
        fs::write(&elf_path, &elf_bytes).unwrap();
        let out_profraw = tmp.join("out.profraw");
        let tc = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };

        let write_script = |name: &str, body: &str| -> PathBuf {
            let p = tmp.join(name);
            fs::write(&p, body).unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
            p
        };

        // 1. Nonexistent --qemu-bin prints binary path, command, and recovery hints.
        let missing_bin = tmp.join("definitely-missing-qemu-bin");
        let cfg_missing = parse_args(&svec(&[
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--qemu-bin",
            missing_bin.to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let err_missing =
            extract_profile_qemu(&elf_path, &out_profraw, &cfg_missing, &tc).unwrap_err();
        assert!(
            err_missing.contains(missing_bin.to_str().unwrap()),
            "err_missing={err_missing}"
        );
        assert!(
            err_missing.contains("command:"),
            "err_missing={err_missing}"
        );
        assert!(
            err_missing.contains("--qemu-bin"),
            "err_missing={err_missing}"
        );

        // 2. Failing mock script exits quickly (< 250ms) with exit status, command, and stderr.
        let fail_script = write_script(
            "mock_qemu_fail.sh",
            "#!/bin/sh\necho 'qemu-mock: unsupported machine model foo' >&2\nexit 42\n",
        );
        let cfg_fail = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--qemu-bin",
            fail_script.to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let start = Instant::now();
        let err_fail = extract_profile_qemu(&elf_path, &out_profraw, &cfg_fail, &tc).unwrap_err();
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(250),
            "expected early QEMU exit to abort in <250ms, took {elapsed:?}"
        );
        assert!(
            err_fail.contains("42"),
            "expected exit code 42 in error:\n{err_fail}"
        );
        assert!(
            err_fail.contains("command:"),
            "expected command line in error:\n{err_fail}"
        );
        assert!(
            err_fail.contains("qemu-mock: unsupported machine model foo"),
            "expected captured stderr in error:\n{err_fail}"
        );

        // 3. Verbose stderr (> MAX_QEMU_STDERR_BYTES) drains without blocking and reports truncation.
        let verbose_script = write_script(
            "mock_qemu_verbose.sh",
            "#!/bin/sh\npython3 -c 'import sys; sys.stderr.write(\"E\" * 32768 + \"\\n\")'\nexit 7\n",
        );
        let cfg_verbose = parse_args(&svec(&[
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--qemu-bin",
            verbose_script.to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let err_verbose =
            extract_profile_qemu(&elf_path, &out_profraw, &cfg_verbose, &tc).unwrap_err();
        assert!(
            err_verbose.contains("truncated"),
            "expected truncation notice:\n{err_verbose}"
        );
        assert!(err_verbose.contains("EEEE"), "err_verbose={err_verbose}");

        // 4. Timeout diagnostics include invoked command and captured stderr.
        let hang_script = write_script(
            "mock_qemu_hang.sh",
            "#!/bin/sh\necho 'qemu-mock: waiting forever without opening gdb port' >&2\nexec sleep 10\n",
        );
        let cfg_hang = parse_args(&svec(&[
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--qemu-bin",
            hang_script.to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let err_timeout = extract_profile_qemu_with_timeout(
            &elf_path,
            &out_profraw,
            &cfg_hang,
            &tc,
            4,
            Duration::from_millis(25),
        )
        .unwrap_err();
        assert!(
            err_timeout.contains("could not connect to QEMU GDB-RSP server"),
            "err_timeout={err_timeout}"
        );
        assert!(
            err_timeout.contains("command:"),
            "err_timeout={err_timeout}"
        );
        assert!(
            err_timeout.contains("qemu-mock: waiting forever without opening gdb port"),
            "err_timeout={err_timeout}"
        );

        // 5. RSP session failure includes captured stderr and command.
        let rsp_drop_script = write_script(
            "mock_qemu_rsp_drop.sh",
            r#"#!/usr/bin/env python3
import socket, sys
port = None
for i, arg in enumerate(sys.argv):
    if arg == "-gdb" and i + 1 < len(sys.argv):
        port = int(sys.argv[i + 1].rsplit(":", 1)[1])
sys.stderr.write("qemu-mock: fatal guest crash during rsp\n")
sys.stderr.flush()
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", port))
s.listen(1)
conn, _ = s.accept()
conn.close()
s.close()
sys.exit(1)
"#,
        );
        let cfg_rsp_drop = parse_args(&svec(&[
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--qemu-bin",
            rsp_drop_script.to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let err_rsp =
            extract_profile_qemu(&elf_path, &out_profraw, &cfg_rsp_drop, &tc).unwrap_err();
        assert!(
            err_rsp.contains("QEMU GDB-RSP"),
            "expected RSP failure message:\n{err_rsp}"
        );
        assert!(err_rsp.contains("command:"), "err_rsp={err_rsp}");
        assert!(
            err_rsp.contains("qemu-mock: fatal guest crash during rsp"),
            "expected captured stderr in RSP failure:\n{err_rsp}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lookup_symbols_with_fallback_spawns_llvm_nm_at_most_once() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = env::temp_dir().join(format!("rustauto_cov_batch_nm_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let elf_bytes = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16)],
            &[
                ("_halt", 0x7010_0000, rustauto_elf::STT_FUNC),
                ("g_prof_buf", 0x7010_0100, 1),
            ],
            &[],
        );
        let elf_path = tmp.join("test.elf");
        fs::write(&elf_path, &elf_bytes).unwrap();

        let counter_path = tmp.join("nm_calls.txt");
        let fake_nm = tmp.join("fake-llvm-nm.sh");
        let nm_script = format!(
            "#!/bin/sh\necho x >> '{}'\nprintf '70100200 D g_prof_len\\n70100300 D HIL_MAILBOX\\n70100400 T extra_sym\\n'\n",
            counter_path.display()
        );
        fs::write(&fake_nm, nm_script).unwrap();
        let mut perms = fs::metadata(&fake_nm).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&fake_nm, perms).unwrap();

        // 1. All needed symbols present in .symtab -> 0 llvm-nm invocations.
        let hit = lookup_symbols_with_fallback_bytes(
            &elf_path,
            &elf_bytes,
            &["_halt", "g_prof_buf"],
            2,
            2,
            &fake_nm,
        )
        .unwrap();
        assert_eq!(hit, vec![Some(0x7010_0000), Some(0x7010_0100)]);
        assert!(
            !counter_path.exists(),
            "llvm-nm must not be spawned when all symbols are in .symtab"
        );

        // 2. Multiple missing symbols -> llvm-nm spawned exactly ONCE.
        let mixed = lookup_symbols_with_fallback_bytes(
            &elf_path,
            &elf_bytes,
            &["_halt", "extra_sym", "g_prof_len", "HIL_MAILBOX"],
            2,
            3,
            &fake_nm,
        )
        .unwrap();
        assert_eq!(
            mixed,
            vec![
                Some(0x7010_0000),
                Some(0x7010_0400),
                Some(0x7010_0200),
                Some(0x7010_0300),
            ]
        );
        let calls = fs::read_to_string(&counter_path).unwrap().lines().count();
        assert_eq!(calls, 1, "expected exactly 1 llvm-nm invocation");

        // 3. Optional symbol missing + failing llvm-nm -> required symbols still succeed.
        let failing_nm = tmp.join("failing-llvm-nm.sh");
        fs::write(&failing_nm, "#!/bin/sh\nexit 1\n").unwrap();
        let mut perms2 = fs::metadata(&failing_nm).unwrap().permissions();
        perms2.set_mode(0o755);
        fs::set_permissions(&failing_nm, perms2).unwrap();

        let opt_miss = lookup_symbols_with_fallback_bytes(
            &elf_path,
            &elf_bytes,
            &["_halt", "g_prof_buf", "g_prof_len", "HIL_MAILBOX"],
            2,
            3,
            &failing_nm,
        )
        .unwrap();
        assert_eq!(
            opt_miss,
            vec![Some(0x7010_0000), Some(0x7010_0100), None, None]
        );

        // 4. Required symbol missing + failing llvm-nm -> returns Err.
        let req_miss = lookup_symbols_with_fallback_bytes(
            &elf_path,
            &elf_bytes,
            &["_halt", "missing_req"],
            2,
            2,
            &failing_nm,
        );
        assert!(req_miss.is_err());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn detect_elf32_c_cpp_units_scans_stt_file_and_debug_str_fallback() {
        let elf_with_stt_file = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16)],
            &[
                ("not_a_file.c", 0x7010_0000, rustauto_elf::STT_FUNC),
                ("driver.c", 0, STT_FILE),
                ("driver.c", 0, STT_FILE),
                ("controller.cpp", 0, STT_FILE),
                ("lib.rs", 0, STT_FILE),
            ],
            &[],
        );
        assert_eq!(
            detect_elf32_c_cpp_units(&elf_with_stt_file),
            vec!["controller.cpp", "driver.c"]
        );

        // When no STT_FILE C/C++ symbols exist, falls back to .debug_str.
        let elf_debug_str = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16)],
            &[("main.rs", 0, STT_FILE)],
            &[(".debug_str", b"main.rs\0hal/can_bus.cxx\0-O2\0")],
        );
        assert_eq!(
            detect_elf32_c_cpp_units(&elf_debug_str),
            vec!["hal/can_bus.cxx"]
        );
    }

    #[test]
    fn parse_build_target_and_rustflags_handle_quotes_comments_and_target_dir() {
        let cfg = r#"
[build]
target-dir = "target/custom" # must not match `target`
target = "tricore-tc18-unknown-none-eabi" # inline comment
rustflags = "-C link-arg=-Map=global.map"

[target.'tricore-tc18-unknown-none-eabi']
rustflags = [
  "-C", "link-arg=-Ttc4dx#ram.ld", # comment after string containing '#'
  '-C', 'link-arg=-l:start.o',
]

[target."rh850-g4mh-unknown-none-eabi"]
rustflags = ["-C", "link-arg=-Trh850.ld"]
"#;
        assert_eq!(
            parse_build_target_from_config(cfg).as_deref(),
            Some("tricore-tc18-unknown-none-eabi")
        );
        assert_eq!(
            parse_target_rustflags_from_config(cfg, "tricore-tc18-unknown-none-eabi"),
            vec![
                "-C",
                "link-arg=-Map=global.map",
                "-C",
                "link-arg=-Ttc4dx#ram.ld",
                "-C",
                "link-arg=-l:start.o",
            ]
        );
        assert_eq!(
            parse_target_rustflags_from_config(cfg, "rh850-g4mh-unknown-none-eabi"),
            vec![
                "-C",
                "link-arg=-Map=global.map",
                "-C",
                "link-arg=-Trh850.ld",
            ]
        );
        assert_eq!(
            target_rustflags_env_var("tricore-tc18-unknown-none-eabi"),
            "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS"
        );
    }

    #[test]
    fn cargo_config_target_precedence_and_manifest_path_ancestor_chain() {
        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_target_precedence_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);

        let cargo_home = tmp.join("cargo_home");
        let standalone = tmp.join("standalone");
        let legacy_dir = tmp.join("legacy_proj");
        let ws_root = tmp.join("workspace");
        let ws_member = ws_root.join("crates").join("ecu-app");
        let local_override = ws_root.join("crates").join("local-app");
        let unrelated_cwd = tmp.join("unrelated_cwd");

        for dir in [
            &cargo_home,
            &standalone,
            &legacy_dir,
            &ws_member,
            &local_override,
            &unrelated_cwd,
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::create_dir_all(legacy_dir.join(".cargo")).unwrap();
        fs::create_dir_all(ws_root.join(".cargo")).unwrap();
        fs::create_dir_all(local_override.join(".cargo")).unwrap();
        fs::create_dir_all(unrelated_cwd.join(".cargo")).unwrap();

        fs::write(
            cargo_home.join("config.toml"),
            "[build]\ntarget = \"rh850-g3m-unknown-none-eabi\"\n",
        )
        .unwrap();
        fs::write(
            legacy_dir.join(".cargo/config"),
            "[build]\ntarget = \"tricore-tc18-unknown-none-eabi\"\n",
        )
        .unwrap();
        fs::write(
            ws_root.join(".cargo/config.toml"),
            "[build]\ntarget = \"tricore-tc18-unknown-none-eabi\"\n",
        )
        .unwrap();
        fs::write(
            local_override.join(".cargo/config.toml"),
            "[build]\ntarget = \"rh850-g4mh-unknown-none-eabi\"\n",
        )
        .unwrap();
        fs::write(
            unrelated_cwd.join(".cargo/config.toml"),
            "[build]\ntarget = \"rh850-g3m-unknown-none-ccrh\"\n",
        )
        .unwrap();
        fs::write(ws_member.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

        let no_env = |_: &str| -> Option<String> { None };
        let with_cargo_home = |k: &str| -> Option<String> {
            (k == "CARGO_HOME").then(|| cargo_home.display().to_string())
        };
        let with_build_target_env = |k: &str| -> Option<String> {
            match k {
                "CARGO_BUILD_TARGET" => Some("rh850-g4mh-unknown-none-ccrh".to_string()),
                "CARGO_HOME" => Some(cargo_home.display().to_string()),
                _ => None,
            }
        };

        // 1. DEFAULT_TARGET fallback when no config or env exists.
        let mut cfg_default = parse_args(&[]).unwrap().unwrap();
        cfg_default.resolve_cargo_config_with_env(&standalone, no_env);
        assert_eq!(cfg_default.target, DEFAULT_TARGET);
        assert_eq!(cfg_default.resolve_profile().unwrap(), &TC3XX_PROFILE);

        // 2. $CARGO_HOME/config.toml fallback when no local/ancestor config exists.
        let mut cfg_home = parse_args(&[]).unwrap().unwrap();
        cfg_home.resolve_cargo_config_with_env(&standalone, with_cargo_home);
        assert_eq!(cfg_home.target, "rh850-g3m-unknown-none-eabi");
        assert_eq!(cfg_home.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);

        // 3. Legacy `.cargo/config` works and beats $CARGO_HOME.
        let mut cfg_legacy = parse_args(&[]).unwrap().unwrap();
        cfg_legacy.resolve_cargo_config_with_env(&legacy_dir, with_cargo_home);
        assert_eq!(cfg_legacy.target, "tricore-tc18-unknown-none-eabi");
        assert_eq!(cfg_legacy.resolve_profile().unwrap(), &TC4D9XP_PROFILE);
        assert_eq!(cfg_legacy.qemu_cpu, "tc49x");

        // 4. Ancestor workspace `.cargo/config.toml` inherited by nested member crate.
        let mut cfg_ws = parse_args(&[]).unwrap().unwrap();
        cfg_ws.resolve_cargo_config_with_env(&ws_member, with_cargo_home);
        assert_eq!(cfg_ws.target, "tricore-tc18-unknown-none-eabi");
        assert_eq!(cfg_ws.resolve_profile().unwrap(), &TC4D9XP_PROFILE);

        // 5. Local `.cargo/config.toml` beats ancestor workspace `.cargo/config.toml`.
        let mut cfg_local = parse_args(&[]).unwrap().unwrap();
        cfg_local.resolve_cargo_config_with_env(&local_override, with_cargo_home);
        assert_eq!(cfg_local.target, "rh850-g4mh-unknown-none-eabi");
        assert_eq!(cfg_local.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);
        assert_eq!(cfg_local.winidea.mailbox_addr, RH850_U2B24E_MAILBOX_ADDR);

        // 6. CARGO_BUILD_TARGET beats local `.cargo/config.toml`.
        let mut cfg_env = parse_args(&[]).unwrap().unwrap();
        cfg_env.resolve_cargo_config_with_env(&local_override, with_build_target_env);
        assert_eq!(cfg_env.target, "rh850-g4mh-unknown-none-ccrh");

        // 7. Explicit `--target` (even when equal to DEFAULT_TARGET) beats CARGO_BUILD_TARGET and config.
        let mut cfg_explicit = parse_args(&svec(&["--target", DEFAULT_TARGET]))
            .unwrap()
            .unwrap();
        assert!(cfg_explicit.has_explicit_target());
        cfg_explicit.resolve_cargo_config_with_env(&local_override, with_build_target_env);
        assert_eq!(cfg_explicit.target, DEFAULT_TARGET);
        assert_eq!(cfg_explicit.resolve_profile().unwrap(), &TC3XX_PROFILE);

        // 8. `--manifest-path` resolves relative to manifest's ancestor chain, ignoring unrelated CWD.
        let rel_manifest = "../workspace/crates/ecu-app/Cargo.toml";
        let mut cfg_manifest = parse_args(&svec(&["--manifest-path", rel_manifest]))
            .unwrap()
            .unwrap();
        cfg_manifest.resolve_cargo_config_with_env(&unrelated_cwd, with_cargo_home);
        assert_eq!(cfg_manifest.target, "tricore-tc18-unknown-none-eabi");
        assert_eq!(cfg_manifest.resolve_profile().unwrap(), &TC4D9XP_PROFILE);

        // 9. Explicit `--target-profile` override is preserved after config target resolution.
        let mut cfg_profile_override = parse_args(&svec(&["--target-profile", "tc3xx"]))
            .unwrap()
            .unwrap();
        cfg_profile_override.resolve_cargo_config_with_env(&ws_member, with_cargo_home);
        assert_eq!(
            cfg_profile_override.target,
            "tricore-tc18-unknown-none-eabi"
        );
        assert_eq!(
            cfg_profile_override.resolve_profile().unwrap(),
            &TC3XX_PROFILE
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_cargo_mcdc_command_merges_ancestor_and_local_rustflags_and_env() {
        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_mcdc_cmd_hierarchy_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);

        let ws_root = tmp.join("ws");
        let member_dir = ws_root.join("crates").join("tc18-ecu");
        fs::create_dir_all(ws_root.join(".cargo")).unwrap();
        fs::create_dir_all(member_dir.join(".cargo")).unwrap();
        fs::write(member_dir.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

        fs::write(
            ws_root.join(".cargo/config.toml"),
            r#"
[build]
target = "tricore-tc18-unknown-none-eabi"
rustflags = ["-C", "link-arg=-Map=ws.map"]

[target.tricore-tc18-unknown-none-eabi]
rustflags = ["-C", "link-arg=-Tws-tc4dx.ld"]
"#,
        )
        .unwrap();
        fs::write(
            member_dir.join(".cargo/config.toml"),
            r#"
[target."tricore-tc18-unknown-none-eabi"]
rustflags = ["-C", "link-arg=-l:member_start.o"]
"#,
        )
        .unwrap();

        let mut cfg = parse_args(&svec(&[
            "--manifest-path",
            member_dir.join("Cargo.toml").to_str().unwrap(),
        ]))
        .unwrap()
        .unwrap();
        let tc = ToolchainPaths {
            rustc: PathBuf::from("/nonexistent/rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };
        let env_lookup = |k: &str| -> Option<String> {
            match k {
                "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS" => {
                    Some("-C link-arg=--gc-sections".to_string())
                }
                "RUSTFLAGS" => Some("-C target-cpu=tc49x".to_string()),
                _ => None,
            }
        };

        cfg.resolve_cargo_config_with_env(&tmp, env_lookup);
        assert_eq!(cfg.target, "tricore-tc18-unknown-none-eabi");

        let cmd = build_cargo_mcdc_command_with_env(&cfg, &tc, &tmp, env_lookup);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|w| w == ["--target", "tricore-tc18-unknown-none-eabi"]),
            "expected resolved TC1.8 --target in args: {args:?}"
        );

        let envs: BTreeMap<String, String> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
            .collect();
        let encoded = envs
            .get("CARGO_ENCODED_RUSTFLAGS")
            .expect("CARGO_ENCODED_RUSTFLAGS set");
        let parts: Vec<&str> = encoded.split('\x1f').collect();
        assert_eq!(
            parts,
            vec![
                "-C",
                "link-arg=-Map=ws.map",
                "-C",
                "link-arg=-Tws-tc4dx.ld",
                "-C",
                "link-arg=-l:member_start.o",
                "-C",
                "link-arg=--gc-sections",
                "-C",
                "target-cpu=tc49x",
                "-C",
                "instrument-coverage=mcdc",
                "-C",
                "opt-level=0",
                "-g",
            ]
        );
        assert!(
            cmd.get_envs().any(|(k, v)| k
                == "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS"
                && v.is_none()),
            "target-specific rustflags env var must be cleared on child command"
        );
        assert!(
            !parts.iter().any(|p| p.starts_with("-Z")),
            "must not contain -Z flags: {parts:?}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn zero_flag_rh850_config_triggers_preflight_diagnostic_and_usage_mentions_config() {
        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_rh850_zero_flag_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join(".cargo")).unwrap();
        fs::write(
            tmp.join(".cargo/config.toml"),
            "[build]\ntarget = \"rh850-g4mh-unknown-none-eabi\"\n\n[target.rh850-g4mh-unknown-none-eabi]\nrustflags = [\"-C\", \"link-arg=-Tu2b24e.ld\"]\n",
        )
        .unwrap();

        let mut cfg = parse_args(&[]).unwrap().unwrap();
        cfg.resolve_cargo_config_with_env(&tmp, |_| None);
        assert_eq!(cfg.target, "rh850-g4mh-unknown-none-eabi");
        assert_eq!(cfg.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);

        let err = validate_runner_preflight(&cfg).unwrap_err();
        assert_eq!(
            err,
            format_unsupported_qemu_diagnostic(
                "rh850-g4mh-unknown-none-eabi",
                &RH850_U2B24E_PROFILE
            )
        );

        let usage = usage_text();
        assert!(
            usage.contains("CARGO_BUILD_TARGET") && usage.contains(".cargo/config.toml"),
            "usage_text should document config-first target resolution:\n{usage}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn discover_toolchain_uses_rustauto_home_without_home_fallback() {
        let tmp =
            env::temp_dir().join(format!("rustauto_cov_rustauto_home_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let conflicting_home = tmp.join("home");
        fs::create_dir_all(conflicting_home.join(".local/rustauto/current/bin")).unwrap();

        let custom_home = tmp.join("custom_rustauto_home");
        let custom_current = custom_home.join("current");
        fs::create_dir_all(custom_current.join("bin")).unwrap();
        fs::create_dir_all(custom_home.join("bin")).unwrap();

        let outside = tmp.join("outside");
        fs::create_dir_all(&outside).unwrap();

        let ctx = rustauto_targets::toolchain::ToolchainDiscoveryContext {
            explicit: None,
            current_exe: None,
            current_dir: Some(&outside),
            home_dir: Some(&conflicting_home),
        };

        // 1. Resolves ${RUSTAUTO_HOME}/current over conflicting HOME.
        let paths = discover_toolchain_with_env(&ctx, |k| match k {
            "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
            "HOME" => Some(conflicting_home.display().to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            paths.toolchain_dir.as_deref(),
            Some(custom_current.as_path())
        );
        assert_eq!(paths.rustc, custom_current.join("bin/rustc"));

        // 2. Falls back to ${RUSTAUTO_HOME} root when current is absent.
        fs::remove_dir_all(&custom_current).unwrap();
        let paths = discover_toolchain_with_env(&ctx, |k| match k {
            "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
            "HOME" => Some(conflicting_home.display().to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(paths.toolchain_dir.as_deref(), Some(custom_home.as_path()));

        // 3. Empty RUSTAUTO_HOME fails rather than falling back to conflicting HOME.
        let empty_custom = tmp.join("empty_custom_home");
        fs::create_dir_all(&empty_custom).unwrap();
        let err = discover_toolchain_with_env(&ctx, |k| match k {
            "RUSTAUTO_HOME" => Some(empty_custom.display().to_string()),
            "HOME" => Some(conflicting_home.display().to_string()),
            _ => None,
        })
        .unwrap_err();
        assert!(
            !err.contains(".local/rustauto/current"),
            "must not fall back to ~/.local/rustauto when RUSTAUTO_HOME is set: {err}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn validate_profraw_files_reads_bounded_header_for_large_short_and_corrupt_files() {
        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_profraw_header_read_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // 1. Multi-megabyte valid .profraw validates via 128-byte header read.
        let mut large_payload = vec![0xA5u8; 2 * 1024 * 1024];
        let valid_header = make_valid_profraw_v10_bytes();
        large_payload[..128].copy_from_slice(&valid_header[..128]);
        let p_large = tmp.join("large_valid.profraw");
        fs::write(&p_large, &large_payload).unwrap();
        let infos = validate_profraw_files(std::slice::from_ref(&p_large)).unwrap();
        assert_eq!(
            infos,
            vec![ProfRawHeaderInfo {
                magic: PROF_RAW_MAGIC_32,
                version: PROF_RAW_VERSION,
                num_data: 1,
                num_counters: 4,
                num_bitmap_bytes: 2,
                names_size: 16,
            }]
        );

        // 2. Files shorter than 128 bytes (empty and partial) still reach header validation.
        let p_empty = tmp.join("empty.profraw");
        fs::write(&p_empty, b"").unwrap();
        let err_empty = validate_profraw_files(&[p_empty]).unwrap_err();
        assert!(
            err_empty.contains("profraw payload too small (0 bytes"),
            "unexpected error for empty profraw: {err_empty}"
        );

        let p_short = tmp.join("short.profraw");
        fs::write(&p_short, &valid_header[..64]).unwrap();
        let err_short = validate_profraw_files(&[p_short]).unwrap_err();
        assert!(
            err_short.contains("profraw payload too small (64 bytes"),
            "unexpected error for short profraw: {err_short}"
        );

        // 3. Corrupt headers (bad magic and bad version) are rejected.
        let p_bad_magic = tmp.join("bad_magic.profraw");
        fs::write(&p_bad_magic, vec![0xFFu8; 256]).unwrap();
        let err_magic = validate_profraw_files(&[p_bad_magic]).unwrap_err();
        assert!(
            err_magic.contains("invalid LLVM Raw Profile magic"),
            "unexpected error for bad magic: {err_magic}"
        );

        let mut bad_ver = valid_header.clone();
        bad_ver[8..16].copy_from_slice(&99u64.to_le_bytes());
        let p_bad_ver = tmp.join("bad_version.profraw");
        fs::write(&p_bad_ver, &bad_ver).unwrap();
        let err_ver = validate_profraw_files(&[p_bad_ver]).unwrap_err();
        assert!(
            err_ver.contains("unsupported LLVM Raw Profile version"),
            "unexpected error for bad version: {err_ver}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn generate_coverage_exports_runs_concurrently_with_single_text_export_and_deterministic_errors()
     {
        use std::os::unix::fs::PermissionsExt;

        let tmp = env::temp_dir().join(format!(
            "rustauto_cov_concurrent_exports_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let write_script = |name: &str, body: &str| -> PathBuf {
            let p = tmp.join(name);
            fs::write(&p, body).unwrap();
            let mut perms = fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&p, perms).unwrap();
            p
        };

        let elf = tmp.join("app.elf");
        let profdata = tmp.join("coverage.profdata");
        fs::write(&elf, b"ELF").unwrap();
        fs::write(&profdata, b"PROFDATA").unwrap();

        // 1. Barrier-synchronized mock proves html, lcov, and text execute concurrently
        //    and that ReportFormat::ALL (and duplicates) invoke `export --format=text` once.
        for (case_name, formats) in [
            ("all", ReportFormat::ALL.to_vec()),
            (
                "dedup",
                vec![
                    ReportFormat::Cobertura,
                    ReportFormat::Html,
                    ReportFormat::Lcov,
                    ReportFormat::LlvmJson,
                    ReportFormat::Html,
                    ReportFormat::Cobertura,
                ],
            ),
        ] {
            let case_dir = tmp.join(case_name);
            let barrier_dir = case_dir.join("barrier");
            let log_dir = case_dir.join("invocations");
            let out_dir = case_dir.join("artifacts");
            fs::create_dir_all(&barrier_dir).unwrap();
            fs::create_dir_all(&log_dir).unwrap();

            let script_body = format!(
                r#"#!/bin/sh
set -eu
BARRIER="{barrier}"
LOGDIR="{logdir}"
subcmd="$1"
shift
tag=""
outdir=""
case "$subcmd" in
  show)
    tag="html"
    for a in "$@"; do
      case "$a" in
        --output-dir=*) outdir="${{a#--output-dir=}}" ;;
      esac
    done
    ;;
  export)
    for a in "$@"; do
      case "$a" in
        --format=*) tag="${{a#--format=}}" ;;
      esac
    done
    ;;
  *)
    echo "unexpected subcmd: $subcmd" >&2
    exit 1
    ;;
esac

: > "$LOGDIR/${{tag}}_$$"
: > "$BARRIER/started_${{tag}}"

# Wait until all 3 independent exports have started concurrently.
i=0
while [ $i -lt 250 ]; do
  if [ -f "$BARRIER/started_html" ] && [ -f "$BARRIER/started_lcov" ] && [ -f "$BARRIER/started_text" ]; then
    break
  fi
  sleep 0.02
  i=$((i + 1))
done
if [ ! -f "$BARRIER/started_html" ] || [ ! -f "$BARRIER/started_lcov" ] || [ ! -f "$BARRIER/started_text" ]; then
  echo "exports did not run concurrently (tag=$tag)" >&2
  exit 1
fi

case "$tag" in
  html)
    mkdir -p "$outdir"
    printf '<html><body>MC/DC</body></html>\n' > "$outdir/index.html"
    ;;
  lcov)
    printf 'SF:src/lib.rs\nDA:1,1\nend_of_record\n'
    ;;
  text)
    printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[{{"files":[{{"filename":"src/lib.rs","segments":[[1,1,1,true,true,false]],"branches":[],"summary":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}],"totals":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}]}}\n'
    ;;
esac
"#,
                barrier = barrier_dir.display(),
                logdir = log_dir.display(),
            );
            let mock_cov = write_script(&format!("mock_cov_{case_name}.sh"), &script_body);
            let tc = ToolchainPaths {
                rustc: PathBuf::from("rustc"),
                llvm_profdata: PathBuf::from("llvm-profdata"),
                llvm_cov: mock_cov,
                llvm_nm: PathBuf::from("llvm-nm"),
                toolchain_dir: None,
            };

            let artifacts =
                generate_coverage_exports(&elf, &profdata, &out_dir, &formats, &[], &tc).unwrap();
            assert_eq!(artifacts.html, Some(out_dir.join("html/index.html")));
            assert_eq!(artifacts.lcov, Some(out_dir.join("coverage.info")));
            assert_eq!(
                artifacts.llvm_json,
                Some(out_dir.join("coverage.llvm.json"))
            );
            assert_eq!(artifacts.cobertura, Some(out_dir.join("cobertura.xml")));
            assert!(
                fs::read_to_string(artifacts.html.as_ref().unwrap())
                    .unwrap()
                    .contains("MC/DC")
            );
            assert!(
                fs::read_to_string(artifacts.lcov.as_ref().unwrap())
                    .unwrap()
                    .contains("end_of_record")
            );
            assert!(
                fs::read_to_string(artifacts.llvm_json.as_ref().unwrap())
                    .unwrap()
                    .contains("llvm.coverage.json.export")
            );
            assert!(
                fs::read_to_string(artifacts.cobertura.as_ref().unwrap())
                    .unwrap()
                    .contains("<coverage")
            );

            let mut html_calls = 0usize;
            let mut lcov_calls = 0usize;
            let mut text_calls = 0usize;
            for entry in fs::read_dir(&log_dir).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().into_owned();
                if name.starts_with("html_") {
                    html_calls += 1;
                } else if name.starts_with("lcov_") {
                    lcov_calls += 1;
                } else if name.starts_with("text_") {
                    text_calls += 1;
                }
            }
            assert_eq!(html_calls, 1, "case={case_name}");
            assert_eq!(lcov_calls, 1, "case={case_name}");
            assert_eq!(text_calls, 1, "case={case_name}");
        }

        // 2. Deterministic error order (Html before Lcov) and all threads joined before return.
        let err_dir = tmp.join("err_case");
        fs::create_dir_all(&err_dir).unwrap();
        let text_done = err_dir.join("text_done");
        let err_script = write_script(
            "mock_cov_err.sh",
            &format!(
                r#"#!/bin/sh
set -eu
subcmd="$1"
shift
if [ "$subcmd" = "show" ]; then
  sleep 0.05
  echo "html boom" >&2
  exit 1
fi
fmt=""
for a in "$@"; do
  case "$a" in
    --format=*) fmt="${{a#--format=}}" ;;
  esac
done
if [ "$fmt" = "lcov" ]; then
  echo "lcov boom" >&2
  exit 1
fi
sleep 0.08
: > "{text_done}"
printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[]}}\n'
"#,
                text_done = text_done.display(),
            ),
        );
        let tc_err = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: err_script,
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };
        let err = generate_coverage_exports(
            &elf,
            &profdata,
            &err_dir.join("out"),
            &[
                ReportFormat::Lcov,
                ReportFormat::LlvmJson,
                ReportFormat::Html,
            ],
            &[],
            &tc_err,
        )
        .unwrap_err();
        assert!(
            err.starts_with("llvm-cov show --format=html failed:\n"),
            "expected deterministic Html error first, got: {err}"
        );
        assert!(
            text_done.exists(),
            "expected text worker thread to be joined before returning error"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn gdb_runner_cli_parsing_env_fallback_and_preflight_validation() {
        // 1. CLI parsing supports --runner gdb, --gdb-target, --gdb-no-load, and '=' syntax.
        let cfg = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner=gdb",
            "--gdb-target=127.0.0.1:2331",
            "--gdb-no-load",
            "--timeout-ms",
            "1500",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(cfg.runner, RunnerKind::Gdb);
        assert_eq!(cfg.runner.as_str(), "gdb");
        assert_eq!(cfg.gdb_target.as_deref(), Some("127.0.0.1:2331"));
        assert!(cfg.gdb_no_load);
        assert_eq!(cfg.winidea.timeout_ms, 1500);
        assert!(validate_runner_preflight(&cfg).is_ok());

        // --gdb-no-load rejects inline values.
        assert!(parse_args(&svec(&["--gdb-no-load=1"])).is_err());

        // Usage text documents --runner gdb, --gdb-target, and --gdb-no-load.
        let usage = usage_text();
        assert!(usage.contains("<qemu|gdb|winidea|none>"), "usage={usage}");
        assert!(usage.contains("--gdb-target"), "usage={usage}");
        assert!(usage.contains("--gdb-no-load"), "usage={usage}");
        assert!(usage.contains("RUSTAUTO_GDB_TARGET"), "usage={usage}");

        // format_unsupported_qemu_diagnostic lists --runner gdb.
        let diag = format_unsupported_qemu_diagnostic(
            "rh850-g4mh-unknown-none-eabi",
            &RH850_U2B24E_PROFILE,
        );
        assert!(
            diag.contains("--runner gdb --gdb-target <host:port>"),
            "diag={diag}"
        );

        // 2. RUSTAUTO_GDB_TARGET fallback via resolve_cargo_config_with_env.
        let mut cfg_env = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
        ]))
        .unwrap()
        .unwrap();
        assert!(cfg_env.gdb_target.is_none());
        let missing_err = validate_runner_preflight(&cfg_env).unwrap_err();
        assert!(
            missing_err.contains("--gdb-target") && missing_err.contains("RUSTAUTO_GDB_TARGET"),
            "missing_err={missing_err}"
        );

        cfg_env.resolve_cargo_config_with_env(Path::new("."), |k| match k {
            ENV_RUSTAUTO_GDB_TARGET => Some("  localhost:3333  ".to_string()),
            _ => None,
        });
        assert_eq!(cfg_env.gdb_target.as_deref(), Some("localhost:3333"));
        assert!(validate_runner_preflight(&cfg_env).is_ok());

        // Explicit --gdb-target beats RUSTAUTO_GDB_TARGET.
        let mut cfg_override = parse_args(&svec(&[
            "--runner",
            "gdb",
            "--gdb-target",
            "127.0.0.1:4444",
        ]))
        .unwrap()
        .unwrap();
        cfg_override.resolve_cargo_config_with_env(Path::new("."), |k| match k {
            ENV_RUSTAUTO_GDB_TARGET => Some("localhost:3333".to_string()),
            _ => None,
        });
        assert_eq!(cfg_override.gdb_target.as_deref(), Some("127.0.0.1:4444"));

        // 3. Valid and invalid TCP target validation.
        assert_eq!(
            parse_gdb_tcp_target("127.0.0.1:2331").unwrap(),
            "127.0.0.1:2331"
        );
        assert_eq!(parse_gdb_tcp_target(":2331").unwrap(), "127.0.0.1:2331");
        assert_eq!(parse_gdb_tcp_target("[::1]:2331").unwrap(), "[::1]:2331");
        for bad in [
            "",
            "|openocd",
            "127.0.0.1",
            "127.0.0.1:0",
            "127.0.0.1:99999",
            "127.0.0.1:abc",
            "127.0.0.1:2331\nquit",
            "127.0.0.1 :2331",
            "-badhost:2331",
            "[::1:2331",
            "a:b:2331",
        ] {
            let mut bad_cfg = parse_args(&svec(&["--runner", "gdb", "--gdb-target", bad]))
                .unwrap()
                .unwrap();
            bad_cfg.gdb_target = Some(bad.to_string());
            assert!(
                validate_runner_preflight(&bad_cfg).is_err(),
                "expected invalid target '{bad}' to fail preflight"
            );
        }

        // Offline --profraw skips live GDB target requirement.
        let offline_gdb = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
            "--profraw",
            "capture.profraw",
        ]))
        .unwrap()
        .unwrap();
        assert!(validate_runner_preflight(&offline_gdb).is_ok());
    }

    #[test]
    fn extract_profile_gdb_tricore_loads_segments_reads_d2_and_detaches() {
        let tmp = env::temp_dir().join(format!("rustauto_cov_gdb_tricore_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let halt_addr = 0x7010_0008u32;
        let buf_addr = 0x7001_0000u32;
        let elf_bytes = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_TRICORE,
            0x7010_0000,
            &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 32)],
            &[
                ("_halt", halt_addr, rustauto_elf::STT_FUNC),
                ("g_prof_buf", buf_addr, 1),
            ],
            &[],
        );
        let elf_path = tmp.join("tc3xx_app.elf");
        fs::write(&elf_path, &elf_bytes).unwrap();
        let out_profraw = tmp.join("out/tc3xx.profraw");

        let payload: Vec<u8> = (0..192u32).map(|i| (i * 7 + 3) as u8).collect();
        let server_payload = payload.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut r = BufReader::new(stream);
            let mut seen_cmds = Vec::new();
            let mut writes: Vec<(u32, Vec<u8>)> = Vec::new();
            while let Ok(pkt) = recv_rsp_packet(&mut r) {
                seen_cmds.push(pkt.clone());
                if let Some(rest) = pkt.strip_prefix('M') {
                    let (meta, hex_data) = rest.split_once(':').unwrap();
                    let (addr_hex, len_hex) = meta.split_once(',').unwrap();
                    let w_addr = u32::from_str_radix(addr_hex, 16).unwrap();
                    let w_len = usize::from_str_radix(len_hex, 16).unwrap();
                    let bytes = decode_hex(hex_data).unwrap();
                    assert_eq!(bytes.len(), w_len);
                    writes.push((w_addr, bytes));
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt == format!("Z0,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt == format!("c{:x}", 0x7010_0000u32) {
                    r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
                } else if pkt == format!("z0,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt == "g" {
                    // TriCore d0 (4B), d1 (4B), d2 (4B = payload.len()), d3 (4B)
                    let mut regs = [0u8; 16];
                    regs[8..12].copy_from_slice(&(server_payload.len() as u32).to_le_bytes());
                    r.get_mut()
                        .write_all(&encode_rsp_packet(&encode_hex_lower(&regs)))
                        .unwrap();
                } else if pkt.starts_with('m') {
                    let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                    let off = (req_addr - buf_addr) as usize;
                    let reply = encode_hex_lower(&server_payload[off..off + req_len]);
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                } else if pkt == "D" {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                    break;
                } else {
                    panic!("unexpected RSP packet: {pkt}");
                }
            }
            (seen_cmds, writes)
        });

        let cfg = parse_args(&svec(&[
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--runner",
            "gdb",
            "--gdb-target",
            &addr.to_string(),
            "--timeout-ms",
            "2000",
        ]))
        .unwrap()
        .unwrap();
        let tc = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };

        let n =
            extract_profile_gdb_with_bytes(&elf_path, &elf_bytes, &out_profraw, &cfg, &tc).unwrap();
        let (seen_cmds, writes) = server.join().unwrap();

        assert_eq!(n, payload.len());
        assert_eq!(fs::read(&out_profraw).unwrap(), payload);
        assert_eq!(writes.len(), 2, "expected 2 PT_LOAD segment writes");
        assert_eq!(writes[0].0, 0x7010_0000);
        assert_eq!(writes[0].1.len(), 16);
        assert_eq!(writes[1].0, 0x7001_0000);
        assert_eq!(writes[1].1.len(), 32);
        assert!(
            writes[1].1[8..32].iter().all(|&b| b == 0),
            "expected .bss tail zero-padded in M write"
        );
        assert!(
            seen_cmds
                .iter()
                .any(|c| c == &format!("c{:x}", 0x7010_0000u32)),
            "expected c<e_entry> packet when loading segments: {seen_cmds:?}"
        );
        assert!(seen_cmds.len() >= 2, "expected z0 before D: {seen_cmds:?}");
        assert_eq!(
            seen_cmds[seen_cmds.len() - 2],
            format!("z0,{halt_addr:x},2"),
            "expected z0 breakpoint removal immediately before D: {seen_cmds:?}"
        );
        assert!(
            seen_cmds.last().map(String::as_str) == Some("D"),
            "expected 'D' detach packet at end of remote GDB session: {seen_cmds:?}"
        );
        assert!(
            !seen_cmds.iter().any(|c| c == "k"),
            "remote GDB session must not kill external GDB server with 'k': {seen_cmds:?}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn extract_profile_gdb_rh850_g_prof_len_no_load_z1_fallback_and_mailbox() {
        let tmp = env::temp_dir().join(format!("rustauto_cov_gdb_rh850_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let tc = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };

        // Case A: RH850 with g_prof_len, --gdb-no-load, Z0 rejected -> Z1 fallback, D detach.
        let halt_addr = 0xFE00_0020u32;
        let buf_addr = 0xFDE0_0400u32;
        let len_addr = 0xFDE0_0100u32;
        let elf_len = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[(0xFE00_0000, 16, 16)],
            &[
                ("_halt", halt_addr, rustauto_elf::STT_FUNC),
                ("g_prof_buf", buf_addr, 1),
                ("g_prof_len", len_addr, 1),
            ],
            &[],
        );
        let elf_len_path = tmp.join("rh850_len.elf");
        fs::write(&elf_len_path, &elf_len).unwrap();
        let out_a = tmp.join("rh850_len.profraw");

        let payload_a: Vec<u8> = (0..256u32).map(|i| (i ^ 0x5A) as u8).collect();
        let srv_payload_a = payload_a.clone();
        let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr_a = listener_a.local_addr().unwrap();

        let srv_a = thread::spawn(move || {
            let (stream, _) = listener_a.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut r = BufReader::new(stream);
            let mut seen = Vec::new();
            while let Ok(pkt) = recv_rsp_packet(&mut r) {
                seen.push(pkt.clone());
                if pkt == format!("Z0,{halt_addr:x},2") {
                    // Simulate probe rejecting software breakpoint on flash.
                    r.get_mut().write_all(&encode_rsp_packet("E01")).unwrap();
                } else if pkt == format!("Z1,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt == "c" {
                    r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
                } else if pkt == format!("z1,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt.starts_with('m') {
                    let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                    if req_addr == len_addr && req_len == 4 {
                        let reply = encode_hex_lower(&(srv_payload_a.len() as u32).to_le_bytes());
                        r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                    } else {
                        let off = (req_addr - buf_addr) as usize;
                        let reply = encode_hex_lower(&srv_payload_a[off..off + req_len]);
                        r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                    }
                } else if pkt == "D" {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                    break;
                } else {
                    panic!("unexpected RSP packet in case A: {pkt}");
                }
            }
            seen
        });

        let cfg_a = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
            "--gdb-target",
            &addr_a.to_string(),
            "--gdb-no-load",
            "--timeout-ms",
            "2000",
        ]))
        .unwrap()
        .unwrap();

        let n_a =
            extract_profile_gdb_with_bytes(&elf_len_path, &elf_len, &out_a, &cfg_a, &tc).unwrap();
        let seen_a = srv_a.join().unwrap();

        assert_eq!(n_a, payload_a.len());
        assert_eq!(fs::read(&out_a).unwrap(), payload_a);
        assert!(
            !seen_a.iter().any(|c| c.starts_with('M')),
            "--gdb-no-load must skip M segment writes: {seen_a:?}"
        );
        assert!(
            seen_a.iter().any(|c| c == &format!("Z1,{halt_addr:x},2")),
            "expected Z1 hardware breakpoint fallback: {seen_a:?}"
        );
        assert!(
            seen_a.iter().any(|c| c == "c"),
            "expected bare 'c' packet with --gdb-no-load: {seen_a:?}"
        );
        assert_eq!(
            seen_a[seen_a.len() - 2],
            format!("z1,{halt_addr:x},2"),
            "expected z1 breakpoint removal immediately before D: {seen_a:?}"
        );
        assert_eq!(seen_a.last().map(String::as_str), Some("D"));

        // Case B: RH850 without g_prof_len falls back to HIL_MAILBOX.
        let mbox_addr = RH850_U2B24E_MAILBOX_ADDR;
        let elf_mb = build_elf32_with_load_and_symbols(
            rustauto_elf::EM_V800,
            0xFE00_0000,
            &[(0xFE00_0000, 16, 16)],
            &[
                ("_halt", halt_addr, rustauto_elf::STT_FUNC),
                ("g_prof_buf", buf_addr, 1),
            ],
            &[],
        );
        let elf_mb_path = tmp.join("rh850_mb.elf");
        fs::write(&elf_mb_path, &elf_mb).unwrap();
        let out_b = tmp.join("rh850_mb.profraw");

        let payload_b: Vec<u8> = (0..160u32).map(|i| (i * 11 + 5) as u8).collect();
        let srv_payload_b = payload_b.clone();
        let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr_b = listener_b.local_addr().unwrap();

        let srv_b = thread::spawn(move || {
            let (stream, _) = listener_b.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut r = BufReader::new(stream);
            let mut seen = Vec::new();
            while let Ok(pkt) = recv_rsp_packet(&mut r) {
                seen.push(pkt.clone());
                if pkt == format!("Z0,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt == "c" {
                    r.get_mut().write_all(&encode_rsp_packet("S05")).unwrap();
                } else if pkt == format!("z0,{halt_addr:x},2") {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                } else if pkt.starts_with('m') {
                    let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                    if req_addr == mbox_addr && req_len == 16 {
                        let mut mb = Vec::with_capacity(16);
                        mb.extend_from_slice(&WINIDEA_MAILBOX_MAGIC.to_le_bytes());
                        mb.extend_from_slice(&(srv_payload_b.len() as u32).to_le_bytes());
                        mb.extend_from_slice(&0u32.to_le_bytes());
                        mb.extend_from_slice(&1u32.to_le_bytes());
                        r.get_mut()
                            .write_all(&encode_rsp_packet(&encode_hex_lower(&mb)))
                            .unwrap();
                    } else {
                        let off = (req_addr - buf_addr) as usize;
                        let reply = encode_hex_lower(&srv_payload_b[off..off + req_len]);
                        r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                    }
                } else if pkt == "D" {
                    r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                    break;
                } else {
                    panic!("unexpected RSP packet in case B: {pkt}");
                }
            }
            seen
        });

        let cfg_b = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
            "--gdb-target",
            &addr_b.to_string(),
            "--gdb-no-load",
            "--timeout-ms",
            "2000",
        ]))
        .unwrap()
        .unwrap();

        let n_b =
            extract_profile_gdb_with_bytes(&elf_mb_path, &elf_mb, &out_b, &cfg_b, &tc).unwrap();
        let seen_b = srv_b.join().unwrap();

        assert_eq!(n_b, payload_b.len());
        assert_eq!(fs::read(&out_b).unwrap(), payload_b);
        assert!(
            seen_b
                .iter()
                .any(|c| c == &format!("m{:x},10", RH850_U2B24E_MAILBOX_ADDR)),
            "expected RH850 mailbox read: {seen_b:?}"
        );
        assert_eq!(
            seen_b[seen_b.len() - 2],
            format!("z0,{halt_addr:x},2"),
            "expected z0 breakpoint removal immediately before D: {seen_b:?}"
        );
        assert_eq!(seen_b.last().map(String::as_str), Some("D"));

        // Case C: Enforces configured --timeout-ms on stalled TCP read.
        let listener_c = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr_c = listener_c.local_addr().unwrap();
        let srv_c = thread::spawn(move || {
            let (_stream, _) = listener_c.accept().unwrap();
            // Hold connection open without replying so client read times out.
            thread::sleep(Duration::from_millis(400));
        });
        let cfg_c = parse_args(&svec(&[
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
            "--gdb-target",
            &addr_c.to_string(),
            "--gdb-no-load",
            "--timeout-ms",
            "100",
        ]))
        .unwrap()
        .unwrap();
        let start = std::time::Instant::now();
        let err_c = extract_profile_gdb_with_bytes(&elf_len_path, &elf_len, &out_a, &cfg_c, &tc)
            .unwrap_err();
        let elapsed = start.elapsed();
        srv_c.join().unwrap();
        assert!(
            elapsed < Duration::from_millis(350),
            "expected timeout in ~100ms, took {elapsed:?}"
        );
        assert!(
            err_c.contains(&addr_c.to_string()),
            "expected remote target in timeout error: {err_c}"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_toml_string_literal_preserves_utf8() {
        let (val, rest) = parse_toml_string_literal("\"café-🦀\" # comment").expect("utf8 literal");
        assert_eq!(val, "café-🦀");
        assert_eq!(rest, " # comment");
    }

    #[test]
    fn winidea_bridge_passes_workspace_bin_and_launch_args() {
        assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[12]"));
        assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[13]"));
        assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[14]"));
        assert!(WINIDEA_BRIDGE_PY.contains("subprocess.Popen(cmd"));
    }
}
