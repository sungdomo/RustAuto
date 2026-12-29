pub mod templates;

use rustauto_targets::Architecture;
use rustauto_targets::catalog::{CatalogTarget, TARGET_CATALOG, lookup_target};
use rustauto_targets::cli::{ArgParser, ArgToken, discover_repo_root};
use rustauto_targets::toolchain::{
    TOOLCHAIN_ENV_VARS, ToolchainDiscoveryContext, ToolchainDiscoveryError, ToolchainSource,
    discover_toolchain_root_with_env, is_toolchain_root,
};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    NoStd,
    Std,
    CFfi,
    CmakeCpp,
    AutosarSwc,
}

impl TemplateKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "nostd" => Ok(Self::NoStd),
            "std" => Ok(Self::Std),
            "c-ffi" => Ok(Self::CFfi),
            "cmake-cpp" => Ok(Self::CmakeCpp),
            "autosar-swc" => Ok(Self::AutosarSwc),
            other => Err(format!(
                "unsupported template '{other}' (expected one of: nostd, std, c-ffi, cmake-cpp, autosar-swc)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoStd => "nostd",
            Self::Std => "std",
            Self::CFfi => "c-ffi",
            Self::CmakeCpp => "cmake-cpp",
            Self::AutosarSwc => "autosar-swc",
        }
    }

    pub fn default_target(self) -> &'static str {
        match self {
            Self::Std => "tricore-tc162-unknown-rustauto-eabi",
            Self::NoStd | Self::CFfi | Self::CmakeCpp | Self::AutosarSwc => {
                "tricore-tc162-unknown-none-eabi"
            }
        }
    }

    pub fn is_cmake(self) -> bool {
        matches!(self, Self::CmakeCpp | Self::AutosarSwc)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMode {
    Qemu,
    Iss,
    Silicon,
    RamHil,
}

impl BoardMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "qemu" => Ok(Self::Qemu),
            "iss" => Ok(Self::Iss),
            "silicon" => Ok(Self::Silicon),
            "ram-hil" => Ok(Self::RamHil),
            other => Err(format!(
                "unsupported board mode '{other}' (expected one of: qemu, iss, silicon, ram-hil)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::Iss => "iss",
            Self::Silicon => "silicon",
            Self::RamHil => "ram-hil",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DebuggerSelection {
    pub trace32: bool,
    pub gdb: bool,
    pub ude: bool,
    pub winidea: bool,
    pub csplus: bool,
    pub e2studio: bool,
}

impl Default for DebuggerSelection {
    fn default() -> Self {
        Self::all()
    }
}

impl DebuggerSelection {
    pub const fn all() -> Self {
        Self {
            trace32: true,
            gdb: true,
            ude: true,
            winidea: true,
            csplus: true,
            e2studio: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            trace32: false,
            gdb: false,
            ude: false,
            winidea: false,
            csplus: false,
            e2studio: false,
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(
                "invalid --debuggers value '' (expected 'all', 'none', or a comma-separated list of: trace32, gdb, ude, winidea, csplus, e2studio)"
                    .to_string(),
            );
        }
        let mut selection = Self::none();
        let mut saw_none = false;
        let mut saw_other = false;

        for token in trimmed.split(',') {
            let item = token.trim().to_ascii_lowercase();
            if item.is_empty() {
                return Err(format!(
                    "invalid --debuggers list '{raw}': empty entry (expected: all, none, trace32, gdb, ude, winidea, csplus, e2studio)"
                ));
            }
            match item.as_str() {
                "all" => {
                    selection = Self::all();
                    saw_other = true;
                }
                "none" => {
                    saw_none = true;
                }
                "trace32" | "t32" => {
                    selection.trace32 = true;
                    saw_other = true;
                }
                "gdb" => {
                    selection.gdb = true;
                    saw_other = true;
                }
                "ude" | "pls-ude" => {
                    selection.ude = true;
                    saw_other = true;
                }
                "winidea" => {
                    selection.winidea = true;
                    saw_other = true;
                }
                "csplus" | "cs+" => {
                    selection.csplus = true;
                    saw_other = true;
                }
                "e2studio" | "e2-studio" | "e2" => {
                    selection.e2studio = true;
                    saw_other = true;
                }
                other => {
                    return Err(format!(
                        "unsupported debugger '{other}' in --debuggers (expected one of: all, none, trace32, gdb, ude, winidea, csplus, e2studio)"
                    ));
                }
            }
        }

        if saw_none && saw_other {
            return Err(format!(
                "invalid --debuggers list '{raw}': cannot combine 'none' with other debuggers"
            ));
        }
        Ok(selection)
    }

    pub fn generated_descriptions(self) -> Vec<&'static str> {
        self.generated_descriptions_for(Architecture::TriCore)
    }

    pub fn generated_descriptions_for(self, arch: Architecture) -> Vec<&'static str> {
        let mut items = Vec::new();
        if self.trace32 {
            items.push("debug.cmm (TRACE32)");
        }
        if self.gdb {
            items.push(".gdbinit (GDB)");
        }
        if self.ude {
            items.push("debug.wsx (PLS UDE)");
        }
        if self.winidea {
            items.push("debug.xjrf (TASKING winIDEA)");
        }
        if arch == Architecture::Rh850 {
            if self.csplus {
                items.push("debug_csplus.mtpj + debug_csplus.py (Renesas CS+)");
            }
            if self.e2studio {
                items.push("debug-e2studio.launch (Renesas e2 studio)");
            }
        }
        items
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliConfig {
    pub project_dir: PathBuf,
    pub package_name: Option<String>,
    pub target: Option<String>,
    pub template: TemplateKind,
    pub board: Option<BoardMode>,
    pub cpu: Option<String>,
    pub prefix: Option<PathBuf>,
    pub allow_missing_prefix: bool,
    pub rustup_toolchain: Option<String>,
    pub debuggers: DebuggerSelection,
    pub vendor_crates: bool,
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Help,
    Version,
    Run(CliConfig),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAssets {
    pub prefix_dir: PathBuf,
    pub bsp_dir: PathBuf,
    pub cmake_dir: PathBuf,
    pub crates_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaffoldSummary {
    pub project_dir: PathBuf,
    pub package_name: String,
    pub target_triple: String,
    pub cpu: String,
    pub template: TemplateKind,
    pub board: BoardMode,
    pub prefix_dir: PathBuf,
    pub cmake_dir: PathBuf,
    pub rustup_toolchain: String,
    pub debuggers: DebuggerSelection,
    pub written_files: Vec<PathBuf>,
}

pub fn usage_text() -> String {
    let mut targets_list = String::new();
    for t in TARGET_CATALOG {
        targets_list.push_str(&format!(
            "    {} (default cpu: {})\n",
            t.triple, t.default_cpu
        ));
    }
    format!(
        r#"cargo-rustauto-new — Offline project scaffolding CLI for RustAuto TriCore & RH850 targets

Usage:
  cargo rustauto-new <PATH> [OPTIONS]
  cargo-rustauto-new <PATH> [OPTIONS]

Arguments:
  <PATH>                          Destination directory for the new project

Options:
  -t, --target <TRIPLE>           Target triple (default: tricore-tc162-unknown-none-eabi,
                                  or tricore-tc162-unknown-rustauto-eabi for --template std)
      --template <KIND>           Starter template: nostd, std, c-ffi, cmake-cpp, autosar-swc (default: nostd)
      --board <MODE>              Target board profile: qemu, iss, silicon, ram-hil
                                  (default: qemu for TriCore, silicon for RH850; iss is RH850-only)
      --cpu <CPU>                 Override CPU derivative (validated against target catalog)
      --name <NAME>               Override Cargo package / project name (default: <PATH> basename)
      --prefix <DIR>              RustAuto toolchain prefix containing share/rustauto/
      --toolchain-dir <DIR>       Alias for --prefix
      --allow-missing-prefix      Allow scaffolding even when no installed RustAuto toolchain prefix is found
      --rustup-toolchain <NAME>   Rustup toolchain name for rust-toolchain.toml and VS Code settings
                                  (default: rustauto-<version> from BUILD_METADATA.txt, or rustauto)
      --debuggers <LIST>          Comma-separated debugger configs to generate: trace32, gdb, ude,
                                  winidea, csplus, e2studio, all, or none (default: all)
      --vendor-crates             Copy companion crates (e.g. rustauto-cc) into project/vendor/
      --force                     Allow scaffolding into a non-empty directory / overwriting files
  -h, --help                      Print this help message
  -V, --version                   Print version information

Supported targets (6 no_std + 4 std):
{targets_list}"#
    )
}

pub fn parse_cli_args(raw_args: &[String]) -> Result<CliAction, String> {
    let slice = match raw_args.first().map(String::as_str) {
        Some("rustauto-new") => &raw_args[1..],
        _ => raw_args,
    };

    let mut parser = ArgParser::new(slice);
    let mut project_dir: Option<PathBuf> = None;
    let mut package_name: Option<String> = None;
    let mut target: Option<String> = None;
    let mut template = TemplateKind::NoStd;
    let mut board: Option<BoardMode> = None;
    let mut cpu: Option<String> = None;
    let mut prefix: Option<PathBuf> = None;
    let mut allow_missing_prefix = false;
    let mut rustup_toolchain: Option<String> = None;
    let mut debuggers = DebuggerSelection::all();
    let mut vendor_crates = false;
    let mut force = false;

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
                name: flag @ ("-t" | "--target"),
                inline_value,
            } => {
                let val = parser.take_value(flag, inline_value, Some("<triple>"))?;
                target = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--template",
                inline_value,
            } => {
                let val = parser.take_value("--template", inline_value, Some("<kind>"))?;
                template = TemplateKind::parse(val)?;
            }
            ArgToken::Flag {
                name: "--board",
                inline_value,
            } => {
                let val = parser.take_value("--board", inline_value, Some("<mode>"))?;
                board = Some(BoardMode::parse(val)?);
            }
            ArgToken::Flag {
                name: "--cpu",
                inline_value,
            } => {
                let val = parser.take_value("--cpu", inline_value, Some("<cpu>"))?;
                cpu = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--name",
                inline_value,
            } => {
                let val = parser.take_value("--name", inline_value, Some("<name>"))?;
                package_name = Some(val.to_string());
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                prefix = Some(parser.take_toolchain_dir(name, inline_value)?);
            }
            ArgToken::Flag {
                name: "--allow-missing-prefix",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-missing-prefix", inline_value)?;
                allow_missing_prefix = true;
            }
            ArgToken::Flag {
                name: "--rustup-toolchain",
                inline_value,
            } => {
                let val = parser.take_value("--rustup-toolchain", inline_value, Some("<name>"))?;
                rustup_toolchain = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--debuggers",
                inline_value,
            } => {
                let val = parser.take_value("--debuggers", inline_value, Some("<list>"))?;
                debuggers = DebuggerSelection::parse(val)?;
            }
            ArgToken::Flag {
                name: "--vendor-crates",
                inline_value,
            } => {
                ArgParser::reject_value("--vendor-crates", inline_value)?;
                vendor_crates = true;
            }
            ArgToken::Flag {
                name: "--force",
                inline_value,
            } => {
                ArgParser::reject_value("--force", inline_value)?;
                force = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}'"));
            }
            ArgToken::Positional(pos) => {
                if project_dir.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                project_dir = Some(PathBuf::from(pos));
            }
        }
    }

    let Some(project_dir) = project_dir else {
        return Err("missing required <PATH> argument".to_string());
    };

    Ok(CliAction::Run(CliConfig {
        project_dir,
        package_name,
        target,
        template,
        board,
        cpu,
        prefix,
        allow_missing_prefix,
        rustup_toolchain,
        debuggers,
        vendor_crates,
        force,
    }))
}

pub fn validate_package_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("project name must not be empty".to_string());
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("project name must not be empty".to_string());
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(format!(
            "invalid project name '{name}': must start with an ASCII letter or '_'"
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!(
            "invalid project name '{name}': only ASCII letters, digits, '-', and '_' are allowed"
        ));
    }
    Ok(())
}

pub fn resolve_target_and_cpu(
    cfg: &CliConfig,
) -> Result<(&'static CatalogTarget, &'static str), String> {
    let triple = cfg
        .target
        .as_deref()
        .unwrap_or_else(|| cfg.template.default_target());
    let target = lookup_target(triple).ok_or_else(|| {
        let supported: Vec<&str> = TARGET_CATALOG.iter().map(|t| t.triple).collect();
        format!(
            "unsupported target '{triple}'. Supported targets: {}",
            supported.join(", ")
        )
    })?;

    match cfg.template {
        TemplateKind::NoStd if target.os != "none" => {
            return Err(format!(
                "template 'nostd' requires a no_std target (*-unknown-none-*), got '{}'",
                target.triple
            ));
        }
        TemplateKind::Std if target.os != "rustauto" => {
            return Err(format!(
                "template 'std' requires a std target (*-unknown-rustauto-eabi), got '{}'",
                target.triple
            ));
        }
        _ => {}
    }

    let cpu = match cfg.cpu.as_deref() {
        Some(requested) => target
            .allowed_cpus
            .iter()
            .copied()
            .find(|&c| c == requested)
            .ok_or_else(|| {
                format!(
                    "unsupported CPU '{requested}' for target '{}' (allowed: {})",
                    target.triple,
                    target.allowed_cpus.join(", ")
                )
            })?,
        None => target.default_cpu,
    };

    Ok((target, cpu))
}

fn validate_no_control_chars_str(label: &str, value: &str) -> Result<(), String> {
    if let Some(ch) = value.chars().find(|c| c.is_ascii_control()) {
        return Err(format!(
            "invalid {label}: contains ASCII control character (0x{:02X})",
            ch as u32
        ));
    }
    Ok(())
}

fn validate_no_control_chars_path(label: &str, path: &Path) -> Result<(), String> {
    if let Some(&byte) = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .find(|b| b.is_ascii_control())
    {
        return Err(format!(
            "invalid {label}: path contains ASCII control character (0x{byte:02X})"
        ));
    }
    Ok(())
}

pub fn validate_resolved_assets(assets: &ResolvedAssets) -> Result<(), String> {
    validate_no_control_chars_path("resolved prefix_dir", &assets.prefix_dir)?;
    validate_no_control_chars_path("resolved bsp_dir", &assets.bsp_dir)?;
    let bsp_root = templates::resolve_bsp_root(&assets.bsp_dir)?;
    validate_no_control_chars_path("resolved bsp_root", bsp_root)?;
    validate_no_control_chars_path("resolved cmake_dir", &assets.cmake_dir)?;
    validate_no_control_chars_path("resolved crates_dir", &assets.crates_dir)?;
    Ok(())
}

pub fn resolve_board(
    target: &CatalogTarget,
    requested: Option<BoardMode>,
) -> Result<BoardMode, String> {
    match (target.arch, requested) {
        (Architecture::TriCore, None) => Ok(BoardMode::Qemu),
        (Architecture::Rh850, None) => Ok(BoardMode::Silicon),
        (Architecture::Rh850, Some(BoardMode::Qemu)) => Err(format!(
            "board mode 'qemu' is not supported for RH850 target '{}' (QEMU does not support RH850; use '--board iss', '--board silicon', or '--board ram-hil')",
            target.triple
        )),
        (Architecture::TriCore, Some(BoardMode::Iss)) => Err(format!(
            "board mode 'iss' is only supported for RH850 targets, not TriCore target '{}' (use '--board qemu', '--board silicon', or '--board ram-hil')",
            target.triple
        )),
        (_, Some(mode)) => Ok(mode),
    }
}

fn has_prefix_assets(prefix: &Path) -> bool {
    let share = prefix.join("share").join("rustauto");
    share.join("bsp").is_dir() || share.join("crates").is_dir() || share.join("cmake").is_dir()
}

fn assets_from_prefix(prefix: &Path) -> Option<ResolvedAssets> {
    if has_prefix_assets(prefix) {
        let share = prefix.join("share").join("rustauto");
        return Some(ResolvedAssets {
            prefix_dir: prefix.to_path_buf(),
            bsp_dir: share.join("bsp"),
            cmake_dir: share.join("cmake"),
            crates_dir: share.join("crates"),
        });
    }
    None
}

fn assets_from_repo_root(
    root: &Path,
    rustauto_home: Option<&Path>,
    home_dir: Option<&Path>,
) -> Option<ResolvedAssets> {
    if root.join("bsp").is_dir() && root.join("crates").join("rustauto-cc").is_dir() {
        let prefix_dir = if root.join("build").join("toolchain").is_dir() {
            root.join("build").join("toolchain")
        } else {
            default_home_prefix_from(rustauto_home, home_dir)
        };
        return Some(ResolvedAssets {
            prefix_dir,
            bsp_dir: root.join("bsp"),
            cmake_dir: root.join("cmake"),
            crates_dir: root.join("crates"),
        });
    }
    None
}

fn rustauto_home_dir_from(rustauto_home: Option<&Path>, home: Option<&Path>) -> PathBuf {
    if let Some(dir) = rustauto_home
        && !dir.as_os_str().is_empty()
    {
        return dir.to_path_buf();
    }
    home.filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/usr/local"))
        .join(".local")
        .join("rustauto")
}

fn default_home_prefix_from(rustauto_home: Option<&Path>, home: Option<&Path>) -> PathBuf {
    let base = rustauto_home_dir_from(rustauto_home, home);
    let current = base.join("current");
    if current.is_dir() {
        return current;
    }
    if has_prefix_assets(&base) {
        return base;
    }
    current
}

pub fn discover_assets(
    explicit_prefix: Option<&Path>,
) -> Result<ResolvedAssets, ToolchainDiscoveryError> {
    let current_exe = env::current_exe().ok();
    let current_dir = env::current_dir().ok();
    let home_dir = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let ctx = ToolchainDiscoveryContext {
        explicit: explicit_prefix,
        current_exe: current_exe.as_deref(),
        current_dir: current_dir.as_deref(),
        home_dir: home_dir.as_deref(),
    };
    discover_assets_with_env(&ctx, |key| env::var(key).ok())
}

pub fn discover_assets_with_env<F>(
    ctx: &ToolchainDiscoveryContext<'_>,
    get_env: F,
) -> Result<ResolvedAssets, ToolchainDiscoveryError>
where
    F: Fn(&str) -> Option<String>,
{
    let rustauto_home = get_env("RUSTAUTO_HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let err = match discover_toolchain_root_with_env(ctx, &get_env, |path, source| match source {
        ToolchainSource::CliFlag | ToolchainSource::EnvVar(_) => path.is_dir(),
        ToolchainSource::RepoBuildToolchain => has_prefix_assets(path) || is_toolchain_root(path),
        ToolchainSource::CurrentExe
        | ToolchainSource::HomeCurrent
        | ToolchainSource::HomeDefault => has_prefix_assets(path),
    }) {
        Ok(resolved) => {
            let abs = fs::canonicalize(&resolved.root).unwrap_or(resolved.root);
            if let Some(found) = assets_from_prefix(&abs) {
                return Ok(found);
            }
            if resolved.source == ToolchainSource::RepoBuildToolchain
                && let Some(cwd) = ctx.current_dir
                && let Ok(repo_root) = discover_repo_root(cwd)
                && let Some(found) =
                    assets_from_repo_root(&repo_root, rustauto_home.as_deref(), ctx.home_dir)
            {
                return Ok(found);
            }
            let share = abs.join("share").join("rustauto");
            return Ok(ResolvedAssets {
                prefix_dir: abs,
                bsp_dir: share.join("bsp"),
                cmake_dir: share.join("cmake"),
                crates_dir: share.join("crates"),
            });
        }
        Err(err) => err,
    };

    // Fail closed when an explicit CLI flag or toolchain environment variable was provided
    // but did not resolve to an existing directory.
    let has_explicit_env = TOOLCHAIN_ENV_VARS
        .iter()
        .any(|&var| get_env(var).is_some_and(|v| !v.trim().is_empty()));
    if ctx.explicit.is_some() || has_explicit_env {
        return Err(err);
    }

    let env_home = get_env("HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let effective_home = ctx.home_dir.or(env_home.as_deref());

    if let Some(cwd) = ctx.current_dir
        && let Ok(repo_root) = discover_repo_root(cwd)
        && let Some(found) =
            assets_from_repo_root(&repo_root, rustauto_home.as_deref(), effective_home)
    {
        return Ok(found);
    }

    Err(err)
}

fn fallback_assets_with_env<F>(ctx: &ToolchainDiscoveryContext<'_>, get_env: F) -> ResolvedAssets
where
    F: Fn(&str) -> Option<String>,
{
    let explicit_env = TOOLCHAIN_ENV_VARS.iter().find_map(|&var| {
        get_env(var)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    });
    let rustauto_home = get_env("RUSTAUTO_HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let env_home = get_env("HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let effective_home = ctx.home_dir.or(env_home.as_deref());

    let prefix_dir = ctx
        .explicit
        .map(Path::to_path_buf)
        .or(explicit_env)
        .unwrap_or_else(|| default_home_prefix_from(rustauto_home.as_deref(), effective_home));
    let share = prefix_dir.join("share").join("rustauto");
    ResolvedAssets {
        prefix_dir,
        bsp_dir: share.join("bsp"),
        cmake_dir: share.join("cmake"),
        crates_dir: share.join("crates"),
    }
}

fn check_destination_dir(dest: &Path, force: bool) -> Result<(), String> {
    if dest.exists() {
        if !dest.is_dir() {
            return Err(format!(
                "destination '{}' exists and is not a directory",
                dest.display()
            ));
        }
        let mut entries = fs::read_dir(dest)
            .map_err(|e| format!("failed to inspect destination '{}': {e}", dest.display()))?;
        if entries.next().is_some() && !force {
            return Err(format!(
                "destination directory '{}' is not empty (pass --force to overwrite existing files)",
                dest.display()
            ));
        }
    }
    Ok(())
}

fn write_project_file(
    root: &Path,
    rel_path: &str,
    content: &str,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let full = root.join(rel_path);
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    }
    fs::write(&full, content).map_err(|e| format!("failed to write '{}': {e}", full.display()))?;
    written.push(full);
    Ok(())
}

fn copy_dir_excluding_target(
    src: &Path,
    dst: &Path,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create directory '{}': {e}", dst.display()))?;
    let mut entries: Vec<_> = fs::read_dir(src)
        .map_err(|e| format!("failed to read directory '{}': {e}", src.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed to read entry in '{}': {e}", src.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        if name == "target" || name == ".git" || name == "__pycache__" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|e| format!("failed to stat '{}': {e}", src_path.display()))?;
        if file_type.is_dir() {
            copy_dir_excluding_target(&src_path, &dst_path, written)?;
        } else if file_type.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "failed to copy '{}' -> '{}': {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
            written.push(dst_path);
        }
    }
    Ok(())
}

fn parse_metadata_version(content: &str) -> Option<String> {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("Version:") {
            let trimmed = rest.trim().trim_end_matches('\r');
            if !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
            {
                return Some(trimmed.to_string());
            }
            return None;
        }
    }
    None
}

pub fn detect_rustup_toolchain(prefix_dir: &Path) -> String {
    let metadata_path = prefix_dir.join("BUILD_METADATA.txt");
    if let Ok(content) = fs::read_to_string(&metadata_path)
        && let Some(version) = parse_metadata_version(&content)
    {
        if version.starts_with("rustauto-") {
            return version;
        }
        return format!("rustauto-{version}");
    }
    String::from("rustauto")
}

pub fn scaffold_project(cfg: &CliConfig) -> Result<ScaffoldSummary, String> {
    scaffold_project_with_env(cfg, |k| env::var_os(k))
}

fn scaffold_project_with_env<F>(cfg: &CliConfig, get_env: F) -> Result<ScaffoldSummary, String>
where
    F: Fn(&str) -> Option<OsString>,
{
    let current_exe = env::current_exe().ok();
    let current_dir = env::current_dir().ok();
    scaffold_project_with_context(cfg, current_exe.as_deref(), current_dir.as_deref(), get_env)
}

fn scaffold_project_with_context<F>(
    cfg: &CliConfig,
    current_exe: Option<&Path>,
    current_dir: Option<&Path>,
    get_env: F,
) -> Result<ScaffoldSummary, String>
where
    F: Fn(&str) -> Option<OsString>,
{
    let (target, cpu) = resolve_target_and_cpu(cfg)?;
    let board = resolve_board(target, cfg.board)?;

    let package_name = match &cfg.package_name {
        Some(n) => n.clone(),
        None => cfg
            .project_dir
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| {
                format!(
                    "cannot derive project name from '{}' (pass --name <name>)",
                    cfg.project_dir.display()
                )
            })?
            .to_string(),
    };
    validate_package_name(&package_name)?;
    if let Some(explicit_tc) = cfg.rustup_toolchain.as_deref() {
        validate_no_control_chars_str("--rustup-toolchain", explicit_tc)?;
    }
    if let Some(prefix) = cfg.prefix.as_deref() {
        validate_no_control_chars_path("--prefix", prefix)?;
    } else {
        for env_key in [
            "RUSTAUTO_PREFIX",
            "RUSTAUTO_TOOLCHAIN_DIR",
            "RUSTAUTO_TOOLCHAIN",
            "RUSTAUTO_HOME",
        ] {
            if let Some(val) = get_env(env_key)
                && !val.is_empty()
            {
                validate_no_control_chars_path(env_key, Path::new(&val))?;
            }
        }
        if let Some(val) = get_env("HOME")
            && !val.is_empty()
        {
            validate_no_control_chars_path("resolved prefix_dir (HOME)", Path::new(&val))?;
        }
    }

    check_destination_dir(&cfg.project_dir, cfg.force)?;
    let home_dir = get_env("HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let ctx = ToolchainDiscoveryContext {
        explicit: cfg.prefix.as_deref(),
        current_exe,
        current_dir,
        home_dir: home_dir.as_deref(),
    };
    let get_env_str = |k: &str| get_env(k).and_then(|v| v.into_string().ok());
    let assets = match discover_assets_with_env(&ctx, get_env_str) {
        Ok(found) => found,
        Err(_) if cfg.allow_missing_prefix => fallback_assets_with_env(&ctx, get_env_str),
        Err(err) => {
            return Err(format!(
                "{err} Pass --allow-missing-prefix to scaffold without an installed toolchain."
            ));
        }
    };
    validate_resolved_assets(&assets)?;

    let rustup_toolchain = match cfg.rustup_toolchain.as_deref() {
        Some(explicit) => explicit.to_string(),
        None => detect_rustup_toolchain(&assets.prefix_dir),
    };
    validate_no_control_chars_str("--rustup-toolchain", &rustup_toolchain)?;

    let rustauto_cc_dep = if cfg.template == TemplateKind::CFfi {
        if cfg.vendor_crates {
            let src_cc = assets.crates_dir.join("rustauto-cc");
            if !src_cc.join("Cargo.toml").is_file() {
                return Err(format!(
                    "cannot vendor rustauto-cc: '{}' not found (pass --prefix <dir> pointing to an installed RustAuto prefix)",
                    src_cc.display()
                ));
            }
            Some(PathBuf::from("vendor/rustauto-cc"))
        } else {
            Some(assets.crates_dir.join("rustauto-cc"))
        }
    } else {
        None
    };

    let rustauto_bmhd_dep = if board == BoardMode::Silicon && !cfg.template.is_cmake() {
        if cfg.vendor_crates {
            let src_bmhd = assets.crates_dir.join("rustauto-bmhd");
            if !src_bmhd.join("Cargo.toml").is_file() {
                return Err(format!(
                    "cannot vendor rustauto-bmhd: '{}' not found (pass --prefix <dir> pointing to an installed RustAuto prefix)",
                    src_bmhd.display()
                ));
            }
            Some(PathBuf::from("vendor/rustauto-bmhd"))
        } else {
            Some(assets.crates_dir.join("rustauto-bmhd"))
        }
    } else {
        None
    };

    fs::create_dir_all(&cfg.project_dir).map_err(|e| {
        format!(
            "failed to create project directory '{}': {e}",
            cfg.project_dir.display()
        )
    })?;

    let mut written = Vec::new();
    let bsp = templates::select_bsp(target, cpu, board);
    let rust_toolchain_toml = templates::render_rust_toolchain_toml(&rustup_toolchain);

    if cfg.vendor_crates && rustauto_bmhd_dep.is_some() {
        let src_bmhd = assets.crates_dir.join("rustauto-bmhd");
        let dst_bmhd = cfg.project_dir.join("vendor").join("rustauto-bmhd");
        copy_dir_excluding_target(&src_bmhd, &dst_bmhd, &mut written)?;
    }

    match cfg.template {
        TemplateKind::NoStd => {
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_cargo_toml(
                    &package_name,
                    cfg.template,
                    target,
                    None,
                    rustauto_bmhd_dep.as_deref(),
                ),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust-toolchain.toml",
                &rust_toolchain_toml,
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cpu, board, &assets),
                &mut written,
            )?;
            if bsp.needs_custom_link {
                write_project_file(
                    &cfg.project_dir,
                    "build.rs",
                    &templates::render_bsp_build_rs(target, cpu, board, &assets),
                    &mut written,
                )?;
            }
            write_project_file(
                &cfg.project_dir,
                "src/main.rs",
                &templates::render_nostd_main_rs_for(target, board),
                &mut written,
            )?;
        }
        TemplateKind::Std => {
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_cargo_toml(
                    &package_name,
                    cfg.template,
                    target,
                    None,
                    rustauto_bmhd_dep.as_deref(),
                ),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust-toolchain.toml",
                &rust_toolchain_toml,
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cpu, board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/main.rs",
                &templates::render_std_main_rs_for(target, board),
                &mut written,
            )?;
        }
        TemplateKind::CFfi => {
            if cfg.vendor_crates {
                let src_cc = assets.crates_dir.join("rustauto-cc");
                let dst_cc = cfg.project_dir.join("vendor").join("rustauto-cc");
                copy_dir_excluding_target(&src_cc, &dst_cc, &mut written)?;
            }
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_cargo_toml(
                    &package_name,
                    cfg.template,
                    target,
                    rustauto_cc_dep.as_deref(),
                    rustauto_bmhd_dep.as_deref(),
                ),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust-toolchain.toml",
                &rust_toolchain_toml,
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cpu, board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "build.rs",
                &templates::render_c_ffi_build_rs(target, cpu, board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/main.rs",
                &templates::render_c_ffi_main_rs_for(target, board),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "csrc/native.h",
                templates::render_c_ffi_header(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "csrc/native_c.c",
                templates::render_c_ffi_c(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "csrc/native_cpp.cpp",
                templates::render_c_ffi_cpp(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clangd",
                &templates::render_clangd(target, cpu, cfg.template),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clang-tidy",
                templates::render_clang_tidy(),
                &mut written,
            )?;
        }
        TemplateKind::CmakeCpp => {
            write_project_file(
                &cfg.project_dir,
                "CMakeLists.txt",
                &templates::render_cmake_lists(&package_name, target, cpu, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "CMakePresets.json",
                &templates::render_cmake_presets(&package_name, target, cpu, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/dsp_c.h",
                templates::render_cmake_dsp_h(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/dsp_c.c",
                templates::render_cmake_dsp_c(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/main.cpp",
                templates::render_cmake_main_cpp(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_dsp/Cargo.toml",
                templates::render_rust_dsp_cargo_toml(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_dsp/rust-toolchain.toml",
                &rust_toolchain_toml,
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_dsp/cbindgen.toml",
                &templates::render_rust_dsp_cbindgen_toml(&package_name),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_dsp/src/lib.rs",
                templates::render_rust_dsp_lib_rs(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clangd",
                &templates::render_clangd(target, cpu, cfg.template),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clang-tidy",
                templates::render_clang_tidy(),
                &mut written,
            )?;
        }
        TemplateKind::AutosarSwc => {
            write_project_file(
                &cfg.project_dir,
                "CMakeLists.txt",
                &templates::render_autosar_cmake_lists(&package_name, target, cpu, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "CMakePresets.json",
                &templates::render_autosar_cmake_presets(&package_name, target, cpu, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "include/Compiler_Cfg.h",
                templates::render_autosar_compiler_cfg_h(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "include/MemMap.h",
                templates::render_autosar_memmap_h(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "include/bsw_stub.h",
                templates::render_autosar_bsw_stub_h(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/bsw_stub.c",
                templates::render_autosar_bsw_stub_c(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "src/main.c",
                templates::render_autosar_main_c(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_swc/Cargo.toml",
                templates::render_rust_swc_cargo_toml(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_swc/rust-toolchain.toml",
                &rust_toolchain_toml,
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_swc/cbindgen.toml",
                &templates::render_rust_swc_cbindgen_toml(&package_name),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "rust_swc/src/lib.rs",
                templates::render_rust_swc_lib_rs(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clangd",
                &templates::render_clangd(target, cpu, cfg.template),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                ".clang-tidy",
                templates::render_clang_tidy(),
                &mut written,
            )?;
        }
    }

    write_project_file(
        &cfg.project_dir,
        ".vscode/settings.json",
        &templates::render_vscode_settings(target, cfg.template, &rustup_toolchain, &assets),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/extensions.json",
        &templates::render_vscode_extensions(cfg.template),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/tasks.json",
        &templates::render_vscode_tasks(&package_name, target, cpu, cfg.template, board, &assets),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/launch.json",
        &templates::render_vscode_launch(&package_name, target, cpu, cfg.template, board, &assets),
        &mut written,
    )?;
    if cfg.debuggers.trace32 {
        write_project_file(
            &cfg.project_dir,
            "debug.cmm",
            &templates::render_debug_cmm(&package_name, target, cpu, cfg.template, board),
            &mut written,
        )?;
    }
    if cfg.debuggers.gdb {
        write_project_file(
            &cfg.project_dir,
            ".gdbinit",
            &templates::render_gdbinit(&package_name, target, cfg.template, board, &assets),
            &mut written,
        )?;
    }
    if cfg.debuggers.ude {
        write_project_file(
            &cfg.project_dir,
            "debug.wsx",
            &templates::render_pls_ude_wsx(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                &assets,
            ),
            &mut written,
        )?;
    }
    if cfg.debuggers.winidea {
        write_project_file(
            &cfg.project_dir,
            "debug.xjrf",
            &templates::render_winidea_xjrf(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                &assets,
            ),
            &mut written,
        )?;
    }
    if target.arch == Architecture::Rh850 && cfg.debuggers.csplus {
        write_project_file(
            &cfg.project_dir,
            "debug_csplus.mtpj",
            &templates::render_csplus_mtpj(&package_name, target, cpu, cfg.template, board),
            &mut written,
        )?;
        write_project_file(
            &cfg.project_dir,
            "debug_csplus.py",
            &templates::render_csplus_debug_py(&package_name, target, cpu, cfg.template, board),
            &mut written,
        )?;
    }
    if target.arch == Architecture::Rh850 && cfg.debuggers.e2studio {
        write_project_file(
            &cfg.project_dir,
            "debug-e2studio.launch",
            &templates::render_e2studio_launch(&package_name, target, cpu, cfg.template, board),
            &mut written,
        )?;
    }
    write_project_file(
        &cfg.project_dir,
        ".gitignore",
        templates::render_gitignore(cfg.template),
        &mut written,
    )?;

    Ok(ScaffoldSummary {
        project_dir: cfg.project_dir.clone(),
        package_name,
        target_triple: target.triple.to_string(),
        cpu: cpu.to_string(),
        template: cfg.template,
        board,
        prefix_dir: assets.prefix_dir,
        cmake_dir: assets.cmake_dir,
        rustup_toolchain,
        debuggers: cfg.debuggers,
        written_files: written,
    })
}

fn format_shell_path(path: &Path) -> String {
    let raw = path.display().to_string();
    if raw.chars().any(char::is_whitespace) {
        format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        raw
    }
}

pub fn render_next_steps(summary: &ScaffoldSummary) -> String {
    let cd_path = format_shell_path(&summary.project_dir);
    let mut lines = vec!["Next steps:".to_string(), format!("  cd {cd_path}")];
    let arch = lookup_target(&summary.target_triple)
        .map(|t| t.arch)
        .unwrap_or(Architecture::TriCore);
    let debugger_list = summary.debuggers.generated_descriptions_for(arch);

    match summary.template {
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi => {
            lines.push("  cargo build".to_string());
            if matches!(summary.board, BoardMode::Qemu | BoardMode::Iss) {
                lines.push("  cargo run".to_string());
            } else if !debugger_list.is_empty() {
                lines.push(format!(
                    "  # Flash or debug target/{}/debug/{} with {}",
                    summary.target_triple,
                    summary.package_name,
                    debugger_list.join(", ")
                ));
            }
        }
        TemplateKind::CmakeCpp | TemplateKind::AutosarSwc => {
            lines.push("  cmake --preset debug".to_string());
            lines.push("  cmake --build --preset debug".to_string());
            lines.push(
                "  # Release / clang-tidy presets: cmake --preset release && cmake --build --preset release"
                    .to_string(),
            );
            lines.push(
                "  # Static analysis: cmake --preset analyze && cmake --build --preset analyze"
                    .to_string(),
            );
            if summary.board == BoardMode::Qemu {
                lines.push(format!(
                    "  rustauto-runner --cpu {} build/{}.elf",
                    summary.cpu, summary.package_name
                ));
            } else if summary.board == BoardMode::Iss {
                lines.push(format!(
                    "  rustauto-runner --backend renesas-iss --cpu {} build/{}.elf",
                    summary.cpu, summary.package_name
                ));
            } else if !debugger_list.is_empty() {
                lines.push(format!(
                    "  # Flash or debug build/{}.elf with {}",
                    summary.package_name,
                    debugger_list.join(", ")
                ));
            }
        }
    }

    if !debugger_list.is_empty() {
        lines.push(format!(
            "  # Debugger configs: {}",
            debugger_list.join(", ")
        ));
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_targets::temp_fs::PrivateTempDir;

    fn make_mock_prefix(root: &Path) -> PathBuf {
        let prefix = root.join("prefix");
        let share = prefix.join("share").join("rustauto");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        fs::create_dir_all(share.join("bsp").join("common")).unwrap();
        fs::create_dir_all(share.join("bsp").join("tricore-tc3xx")).unwrap();
        fs::create_dir_all(share.join("bsp").join("tricore-tc4xx")).unwrap();
        fs::create_dir_all(share.join("bsp").join("rh850-u2x")).unwrap();
        fs::create_dir_all(share.join("cmake")).unwrap();
        fs::create_dir_all(share.join("qualification")).unwrap();
        fs::create_dir_all(share.join("crates").join("rustauto-cc").join("src")).unwrap();
        fs::write(
            share.join("crates").join("rustauto-cc").join("Cargo.toml"),
            "[package]\nname = \"rustauto-cc\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(
            share
                .join("crates")
                .join("rustauto-cc")
                .join("src")
                .join("lib.rs"),
            "// mock\n",
        )
        .unwrap();
        fs::create_dir_all(share.join("crates").join("rustauto-bmhd").join("src")).unwrap();
        fs::write(
            share
                .join("crates")
                .join("rustauto-bmhd")
                .join("Cargo.toml"),
            "[package]\nname = \"rustauto-bmhd\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        fs::write(
            share
                .join("crates")
                .join("rustauto-bmhd")
                .join("src")
                .join("lib.rs"),
            "// mock\n",
        )
        .unwrap();
        fs::write(
            share.join("bsp").join("tricore-tc3xx").join("start.s"),
            ".globl _start\n",
        )
        .unwrap();
        fs::write(
            share.join("bsp").join("tricore-tc3xx").join("memory.x"),
            "MEMORY {}\n",
        )
        .unwrap();
        prefix
    }

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_cargo_subcommand_and_direct_invocations() {
        let args = svec(&[
            "rustauto-new",
            "my-ecu",
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "--template",
            "nostd",
            "--board",
            "silicon",
        ]);
        let CliAction::Run(cfg) = parse_cli_args(&args).unwrap() else {
            panic!("expected Run action");
        };
        assert_eq!(cfg.project_dir, PathBuf::from("my-ecu"));
        assert_eq!(
            cfg.target.as_deref(),
            Some("tricore-tc162-unknown-none-eabi")
        );
        assert_eq!(cfg.template, TemplateKind::NoStd);
        assert_eq!(cfg.board, Some(BoardMode::Silicon));

        let CliAction::Run(default_cfg) = parse_cli_args(&svec(&["my-ecu"])).unwrap() else {
            panic!("expected Run action");
        };
        assert_eq!(default_cfg.board, None);

        assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliAction::Help));
        assert_eq!(
            parse_cli_args(&svec(&["rustauto-new", "--version"])),
            Ok(CliAction::Version)
        );
    }

    #[test]
    fn scaffolds_tc3xx_silicon_nostd_project_without_qemu_defaults() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "tc3xx_silicon").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);
        let dest = root.join("my-ecu");

        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.package_name, "my-ecu");
        assert_eq!(summary.cpu, "tc37x");

        let cargo_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
        assert!(cargo_cfg.contains("bsp/tricore-tc3xx/memory.x"));
        assert!(!cargo_cfg.contains("qemu-testboard.x"));
        assert!(!cargo_cfg.contains("default.ld"));
        assert!(!cargo_cfg.contains("../../"));

        let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
        assert!(build_rs.contains("bsp/tricore-tc3xx/start.s"));
        assert!(!build_rs.contains("start_qemu.s"));

        let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains("tricore-tc162-unknown-none-eabi"));
        let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
        assert!(launch.contains("target/tricore-tc162-unknown-none-eabi/debug/my-ecu"));
        assert!(launch.contains("localhost:2331"));

        let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
        assert!(cmm.contains("my-ecu"));
        assert!(cmm.contains("TC377TP"));

        let gdb = fs::read_to_string(dest.join(".gdbinit")).unwrap();
        assert!(gdb.contains("localhost:2331"));
    }

    #[test]
    fn scaffolds_rh850_c_ffi_with_prefix_and_vendor_crates() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rh850_c_ffi").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. Prefix-resolved rustauto-cc
        let dest_prefix = root.join("motor-ctrl");
        let cfg = CliConfig {
            project_dir: dest_prefix.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::CFfi,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.board, BoardMode::Silicon);

        let cargo_toml = fs::read_to_string(dest_prefix.join("Cargo.toml")).unwrap();
        assert!(cargo_toml.contains("share/rustauto/crates/rustauto-cc"));
        assert!(!cargo_toml.contains("../../"));

        let clangd = fs::read_to_string(dest_prefix.join(".clangd")).unwrap();
        assert!(clangd.contains("CompilationDatabase: target/rustauto"));
        assert!(!clangd.contains("--target="));
        assert!(!clangd.contains("-mcpu="));
        assert!(!clangd.contains("-ffreestanding"));

        let build_rs = fs::read_to_string(dest_prefix.join("build.rs")).unwrap();
        assert!(build_rs.contains(".export_compile_commands(true)"));

        // 2. Vendored rustauto-cc
        let dest_vendor = root.join("motor-ctrl-vendored");
        let cfg_vendor = CliConfig {
            project_dir: dest_vendor.clone(),
            allow_missing_prefix: false,
            vendor_crates: true,
            ..cfg
        };
        scaffold_project(&cfg_vendor).unwrap();
        let vendor_toml = fs::read_to_string(dest_vendor.join("Cargo.toml")).unwrap();
        assert!(vendor_toml.contains("path = \"vendor/rustauto-cc\""));
        assert!(!vendor_toml.contains("../../"));
        assert!(dest_vendor.join("vendor/rustauto-cc/Cargo.toml").is_file());
    }

    #[test]
    fn scaffolds_all_ten_targets_and_four_templates_with_zero_parent_relative_paths() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "matrix_all").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        for target in TARGET_CATALOG {
            let templates_for_target: &[TemplateKind] = if target.os == "rustauto" {
                &[
                    TemplateKind::Std,
                    TemplateKind::CFfi,
                    TemplateKind::CmakeCpp,
                ]
            } else {
                &[
                    TemplateKind::NoStd,
                    TemplateKind::CFfi,
                    TemplateKind::CmakeCpp,
                ]
            };

            for &tmpl in templates_for_target {
                let dir_name =
                    format!("proj-{}-{}", tmpl.as_str(), target.triple.replace('-', "_"));
                let dest = root.join(&dir_name);
                let cfg = CliConfig {
                    project_dir: dest.clone(),
                    package_name: Some("ecu-demo".to_string()),
                    target: Some(target.triple.to_string()),
                    template: tmpl,
                    board: None,
                    cpu: None,
                    prefix: Some(prefix.clone()),
                    allow_missing_prefix: false,
                    rustup_toolchain: Some("rustauto".to_string()),
                    debuggers: DebuggerSelection::all(),
                    vendor_crates: false,
                    force: false,
                };
                let summary = scaffold_project(&cfg).unwrap();
                for path in &summary.written_files {
                    let content = fs::read_to_string(path).unwrap();
                    assert!(
                        !content.contains("../../"),
                        "parent-relative path found in {}",
                        path.display()
                    );
                }
            }
        }
    }

    #[test]
    fn refuses_non_empty_directory_without_force_and_allows_with_force() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "force_guard").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);
        let dest = root.join("existing-ecu");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("sentinel.txt"), "keep\n").unwrap();

        let mut cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let err = scaffold_project(&cfg).unwrap_err();
        assert!(err.contains("--force"), "err={err}");
        assert!(!dest.join("Cargo.toml").exists());

        cfg.force = true;
        scaffold_project(&cfg).unwrap();
        assert!(dest.join("Cargo.toml").is_file());
    }

    #[test]
    fn rejects_mismatched_template_and_target_or_invalid_cpu() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "validation").unwrap();
        let root = root_guard.path().to_path_buf();
        let cfg = CliConfig {
            project_dir: root.join("bad-std"),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::Std,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: None,
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        assert!(resolve_target_and_cpu(&cfg).is_err());

        let cfg_bad_cpu = CliConfig {
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            cpu: Some("tc49x".to_string()),
            ..cfg
        };
        assert!(resolve_target_and_cpu(&cfg_bad_cpu).is_err());
    }

    #[test]
    fn scaffolds_cmake_cpp_and_ram_hil_and_ccrh_configs() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "cmake_ram_ccrh").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. cmake-cpp for RH850 G4MH CC-RH with explicit --cpu rh850g4mh-fxu
        let dest_cmake = root.join("dsp-app");
        let cfg_cmake = CliConfig {
            project_dir: dest_cmake.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-ccrh".to_string()),
            template: TemplateKind::CmakeCpp,
            board: Some(BoardMode::Silicon),
            cpu: Some("rh850g4mh-fxu".to_string()),
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg_cmake).unwrap();

        let cmake = fs::read_to_string(dest_cmake.join("CMakeLists.txt")).unwrap();
        assert!(cmake.contains("project(dsp_app LANGUAGES C CXX)"));
        assert!(cmake.contains("rh850-rustauto.cmake"));
        assert!(cmake.contains("-DRUSTAUTO_TOOLCHAIN_DIR="));
        assert!(cmake.contains("dsp-app.elf"));

        let clangd = fs::read_to_string(dest_cmake.join(".clangd")).unwrap();
        assert!(clangd.contains("CompilationDatabase: build"));
        assert!(!clangd.contains("--target="));
        assert!(!clangd.contains("-mcpu="));
        assert!(!clangd.contains("-mabi="));
        assert!(!clangd.contains("-ffreestanding"));

        let settings = fs::read_to_string(dest_cmake.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains("\"rust-analyzer.linkedProjects\""));
        assert!(settings.contains("\"rust_dsp/Cargo.toml\""));
        assert!(settings.contains("\"rust-analyzer.server.extraEnv\""));

        let launch = fs::read_to_string(dest_cmake.join(".vscode/launch.json")).unwrap();
        assert!(launch.contains("build/dsp-app.elf"));

        // 2. ram-hil on TC4xx nostd
        let dest_hil = root.join("tc4-hil");
        let cfg_hil = CliConfig {
            project_dir: dest_hil.clone(),
            package_name: None,
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::RamHil),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg_hil).unwrap();
        let hil_cfg = fs::read_to_string(dest_hil.join(".cargo/config.toml")).unwrap();
        assert!(hil_cfg.contains("bsp/tricore-tc4xx/ram-hil.x"));
        let hil_build = fs::read_to_string(dest_hil.join("build.rs")).unwrap();
        assert!(hil_build.contains("bsp/tricore-tc4xx/start_ram.s"));

        // 3. std on QEMU does not repeat manual LLD defaults
        let dest_std = root.join("eval-std");
        let cfg_std = CliConfig {
            project_dir: dest_std.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-rustauto-eabi".to_string()),
            template: TemplateKind::Std,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg_std).unwrap();
        let std_cfg = fs::read_to_string(dest_std.join(".cargo/config.toml")).unwrap();
        assert!(std_cfg.contains("runner = \"rustauto-runner --cpu tc37x\""));
        assert!(!std_cfg.contains("-Tdefault.ld"));
        assert!(!std_cfg.contains("dead-reloc-in-nonalloc"));
    }

    #[test]
    fn rejects_control_characters_in_prefix_env_and_rustup_toolchain() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "control_char_rejection")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let valid_prefix = make_mock_prefix(&root);

        for (label, bad_suffix) in [
            ("lf", "\ninert_injected_line = \"INERT_MARKER\""),
            ("cr", "\rinert_injected_line = \"INERT_MARKER\""),
            ("nul", "\0injected"),
            ("esc", "\x1binjected"),
            ("del", "\x7finjected"),
        ] {
            // 1. --prefix with control char fails closed and creates no project_dir
            let dest_prefix = root.join(format!("proj_prefix_{label}"));
            let cfg_prefix = CliConfig {
                project_dir: dest_prefix.clone(),
                package_name: Some("ecu_test".to_string()),
                target: Some("tricore-tc162-unknown-none-eabi".to_string()),
                template: TemplateKind::CFfi,
                board: Some(BoardMode::Silicon),
                cpu: None,
                prefix: Some(PathBuf::from(format!("/tmp/rustauto-prefix{bad_suffix}"))),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            };
            let err = scaffold_project(&cfg_prefix).unwrap_err();
            assert!(err.contains("--prefix"), "label={label}, err={err}");
            assert!(
                !dest_prefix.exists(),
                "project_dir should not be created on rejected --prefix ({label})"
            );

            // 2. --rustup-toolchain with control char fails closed and creates no project_dir
            let dest_tc = root.join(format!("proj_tc_{label}"));
            let cfg_tc = CliConfig {
                project_dir: dest_tc.clone(),
                package_name: Some("ecu_test".to_string()),
                target: Some("tricore-tc162-unknown-none-eabi".to_string()),
                template: TemplateKind::NoStd,
                board: Some(BoardMode::Qemu),
                cpu: None,
                prefix: Some(valid_prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some(format!("rustauto{bad_suffix}")),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            };
            let err = scaffold_project(&cfg_tc).unwrap_err();
            assert!(
                err.contains("--rustup-toolchain"),
                "label={label}, err={err}"
            );
            assert!(
                !dest_tc.exists(),
                "project_dir should not be created on rejected --rustup-toolchain ({label})"
            );

            // 3. RUSTAUTO_PREFIX env var with control char fails closed
            let dest_env = root.join(format!("proj_env_{label}"));
            let cfg_env = CliConfig {
                project_dir: dest_env.clone(),
                package_name: Some("ecu_test".to_string()),
                target: Some("tricore-tc162-unknown-none-eabi".to_string()),
                template: TemplateKind::CmakeCpp,
                board: Some(BoardMode::Qemu),
                cpu: None,
                prefix: None,
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            };
            let bad_env_val = OsString::from(format!("/tmp/rustauto-prefix{bad_suffix}"));
            let err = scaffold_project_with_env(&cfg_env, |k| {
                if k == "RUSTAUTO_PREFIX" {
                    Some(bad_env_val.clone())
                } else {
                    None
                }
            })
            .unwrap_err();
            assert!(err.contains("RUSTAUTO_PREFIX"), "label={label}, err={err}");
            assert!(
                !dest_env.exists(),
                "project_dir should not be created on rejected RUSTAUTO_PREFIX ({label})"
            );
        }

        // 4. HOME env var with control char fails closed when resolved into assets
        let dest_home = root.join("proj_home_lf");
        let cfg_home = CliConfig {
            project_dir: dest_home.clone(),
            package_name: Some("ecu_test".to_string()),
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: None,
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let err = scaffold_project_with_env(&cfg_home, |k| {
            if k == "HOME" {
                Some(OsString::from("/tmp/bad\nhome"))
            } else {
                None
            }
        })
        .unwrap_err();
        assert!(err.contains("prefix_dir"), "err={err}");
        assert!(!dest_home.exists());
    }

    fn discover_assets_with(
        explicit_prefix: Option<&Path>,
        env_prefixes: &[Option<PathBuf>],
        exe_path: Option<&Path>,
        rustauto_home: Option<&Path>,
        home: Option<&Path>,
        cwd: Option<&Path>,
    ) -> Result<ResolvedAssets, ToolchainDiscoveryError> {
        let ctx = ToolchainDiscoveryContext {
            explicit: explicit_prefix,
            current_exe: exe_path,
            current_dir: cwd,
            home_dir: home,
        };
        let p0 = env_prefixes
            .first()
            .and_then(|o| o.as_deref())
            .and_then(|p| p.to_str());
        let p1 = env_prefixes
            .get(1)
            .and_then(|o| o.as_deref())
            .and_then(|p| p.to_str());
        let rh = rustauto_home.and_then(|p| p.to_str());
        discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_PREFIX" => p0.map(str::to_string),
            "RUSTAUTO_TOOLCHAIN_DIR" => p1.map(str::to_string),
            "RUSTAUTO_HOME" => rh.map(str::to_string),
            _ => None,
        })
    }

    #[test]
    fn discover_assets_prefers_current_prefix_over_legacy_home() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "discover_current").unwrap();
        let root = root_guard.path().to_path_buf();
        let fake_home = root.join("home");
        let legacy_root = fake_home.join(".local").join("rustauto");
        let current_root = legacy_root.join("current");

        // Populate both legacy ~/.local/rustauto and ~/.local/rustauto/current
        fs::create_dir_all(legacy_root.join("share/rustauto/cmake")).unwrap();
        fs::create_dir_all(current_root.join("share/rustauto/cmake")).unwrap();

        let found_home =
            discover_assets_with(None, &[], None, None, Some(&fake_home), None).unwrap();
        assert_eq!(found_home.prefix_dir, current_root);

        // RUSTAUTO_HOME/current also takes precedence over legacy RUSTAUTO_HOME
        let custom_home = root.join("custom_rustauto_home");
        let custom_current = custom_home.join("current");
        fs::create_dir_all(custom_home.join("share/rustauto/cmake")).unwrap();
        fs::create_dir_all(custom_current.join("share/rustauto/cmake")).unwrap();

        let found_custom =
            discover_assets_with(None, &[], None, Some(&custom_home), Some(&fake_home), None)
                .unwrap();
        assert_eq!(found_custom.prefix_dir, custom_current);

        // Removing RUSTAUTO_HOME/current falls back to RUSTAUTO_HOME root (not conflicting HOME)
        fs::remove_dir_all(&custom_current).unwrap();
        let found_custom_root =
            discover_assets_with(None, &[], None, Some(&custom_home), Some(&fake_home), None)
                .unwrap();
        assert_eq!(found_custom_root.prefix_dir, custom_home);

        // When RUSTAUTO_HOME has no assets, discovery must NOT fall back to conflicting HOME/.local/rustauto
        let empty_custom_home = root.join("empty_custom_home");
        fs::create_dir_all(&empty_custom_home).unwrap();
        let err_custom = discover_assets_with(
            None,
            &[],
            None,
            Some(&empty_custom_home),
            Some(&fake_home),
            None,
        )
        .unwrap_err();
        assert!(
            !err_custom
                .checked
                .iter()
                .any(|c| c.contains(".local/rustauto")),
            "must not fall back to ~/.local/rustauto when RUSTAUTO_HOME is set: {:?}",
            err_custom.checked
        );

        // Removing current falls back to legacy ~/.local/rustauto
        fs::remove_dir_all(&current_root).unwrap();
        let found_legacy =
            discover_assets_with(None, &[], None, None, Some(&fake_home), None).unwrap();
        assert_eq!(found_legacy.prefix_dir, legacy_root);

        // When neither exists, discovery fails closed instead of fabricating a prefix
        let empty_home = root.join("empty_home");
        let err = discover_assets_with(None, &[], None, None, Some(&empty_home), None).unwrap_err();
        assert!(
            err.checked.iter().any(|c| c.contains(
                &empty_home
                    .join(".local/rustauto/current")
                    .display()
                    .to_string()
            )),
            "err={err}"
        );
    }

    #[test]
    fn escape_helpers_and_comment_renderers_never_emit_raw_control_chars() {
        let payload = "a\\b\"c\nd\re\tf\0g\x1bh\x7fi";

        let escaped = templates::escape_quoted(payload);
        assert_eq!(escaped, r#"a\\b\"c\nd\re\tf\u0000g\u001bh\u007fi"#);
        assert!(!escaped.chars().any(|c| c.is_ascii_control()));

        let rust_escaped = templates::escape_rust_string(payload);
        assert_eq!(
            rust_escaped,
            r#"a\\b\"c\nd\re\tf\u{0000}g\u{001b}h\u{007f}i"#
        );
        assert!(!rust_escaped.chars().any(|c| c.is_ascii_control()));

        let comment = templates::sanitize_comment("line1\nline2\rline3\0end");
        assert_eq!(comment, "line1 line2 line3 end");
        assert!(!comment.contains('\n'));
        assert!(!comment.contains('\r'));
        assert!(!comment.chars().any(|c| c.is_control()));

        // Verify direct template renderers neutralize injected newlines in comments and strings
        let target = lookup_target("tricore-tc162-unknown-none-eabi").unwrap();
        let injected_prefix = PathBuf::from("/tmp/prefix\ninjected_key = \"MARKER\"\rcr_line");
        let assets = ResolvedAssets {
            prefix_dir: injected_prefix.clone(),
            bsp_dir: injected_prefix.join("share/rustauto/bsp"),
            cmake_dir: injected_prefix.join("share/rustauto/cmake"),
            crates_dir: injected_prefix.join("share/rustauto/crates"),
        };

        let cargo_cfg =
            templates::render_cargo_config(target, target.default_cpu, BoardMode::Silicon, &assets);
        assert!(!cargo_cfg.contains('\r'));
        assert!(
            !cargo_cfg
                .lines()
                .any(|line| line.trim_start().starts_with("injected_key"))
        );

        let c_ffi_build =
            templates::render_c_ffi_build_rs(target, "tc37x", BoardMode::Silicon, &assets);
        assert!(!c_ffi_build.contains('\r'));
        assert!(
            !c_ffi_build
                .lines()
                .any(|line| line.trim_start().starts_with("injected_key"))
        );

        let bsp_build =
            templates::render_bsp_build_rs(target, "tc37x", BoardMode::Silicon, &assets);
        assert!(!bsp_build.contains('\r'));
        assert!(
            !bsp_build
                .lines()
                .any(|line| line.trim_start().starts_with("injected_key"))
        );

        let cmake = templates::render_cmake_lists("ecu-demo", target, "tc37x", &assets);
        assert!(!cmake.contains('\r'));
        assert!(
            !cmake
                .lines()
                .any(|line| line.trim_start().starts_with("injected_key"))
        );

        let settings = templates::render_vscode_settings(
            target,
            TemplateKind::CFfi,
            "rustauto\nINERT_TC_MARKER\rCR",
            &assets,
        );
        assert!(!settings.contains('\r'));
        assert!(
            !settings
                .lines()
                .any(|line| line.trim_start().starts_with("INERT_TC_MARKER"))
        );
        assert!(settings.contains(r#"rustauto\nINERT_TC_MARKER\rCR"#));
    }

    #[test]
    fn scaffolds_valid_paths_with_spaces_and_quotes() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "spaces_and_quotes")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = root.join("my prefix \"quoted\"");
        let share = prefix.join("share").join("rustauto");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        fs::create_dir_all(share.join("bsp").join("tricore-tc3xx")).unwrap();
        fs::create_dir_all(share.join("cmake")).unwrap();
        fs::create_dir_all(share.join("crates").join("rustauto-cc")).unwrap();

        let dest = root.join("ecu_app");
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::CFfi,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg).unwrap();

        let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains(r#"my prefix \"quoted\""#));
    }

    #[test]
    fn scaffolds_rust_toolchain_toml_for_all_templates() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rust_toolchain_toml")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        let cases = [
            (
                "proj-nostd",
                TemplateKind::NoStd,
                "tricore-tc162-unknown-none-eabi",
                "rustauto",
                "rust-toolchain.toml",
            ),
            (
                "proj-std",
                TemplateKind::Std,
                "tricore-tc162-unknown-rustauto-eabi",
                "rustauto-0.4.0",
                "rust-toolchain.toml",
            ),
            (
                "proj-cffi",
                TemplateKind::CFfi,
                "tricore-tc18-unknown-none-eabi",
                "rustauto-custom",
                "rust-toolchain.toml",
            ),
            (
                "proj-cmake",
                TemplateKind::CmakeCpp,
                "tricore-tc18-unknown-none-eabi",
                "rustauto-0.4.0",
                "rust_dsp/rust-toolchain.toml",
            ),
        ];

        for (dir_name, template, target, channel, expected_rel) in cases {
            let dest = root.join(dir_name);
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(target.to_string()),
                template,
                board: None,
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some(channel.to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            };
            scaffold_project(&cfg).unwrap();
            let tc_content = fs::read_to_string(dest.join(expected_rel)).unwrap();
            assert_eq!(
                tc_content,
                format!("[toolchain]\nchannel = \"{channel}\"\n")
            );
        }
    }

    #[test]
    fn renders_cpu_flag_in_tricore_qemu_runner_and_respects_cpu_override() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "tricore_qemu_cpu").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);
        let assets = discover_assets(Some(&prefix)).unwrap();

        let tc18 = lookup_target("tricore-tc18-unknown-none-eabi").unwrap();
        let default_cfg = templates::render_cargo_config(tc18, "tc49x", BoardMode::Qemu, &assets);
        assert!(default_cfg.contains("runner = \"rustauto-runner --cpu tc49x\""));

        let custom_cfg = templates::render_cargo_config(tc18, "tc4dx", BoardMode::Qemu, &assets);
        assert!(custom_cfg.contains("runner = \"rustauto-runner --cpu tc4dx\""));

        let dest = root.join("tc18-override");
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: Some("tc4dx".to_string()),
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.board, BoardMode::Qemu);
        assert_eq!(summary.cpu, "tc4dx");
        let written_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
        assert!(written_cfg.contains("runner = \"rustauto-runner --cpu tc4dx\""));
    }

    #[test]
    fn rh850_defaults_to_silicon_omits_runner_and_rejects_qemu() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rh850_board").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        let dest_ok = root.join("rh850-default");
        let cfg_default = CliConfig {
            project_dir: dest_ok.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg_default).unwrap();
        assert_eq!(summary.board, BoardMode::Silicon);

        let cargo_cfg = fs::read_to_string(dest_ok.join(".cargo/config.toml")).unwrap();
        assert!(!cargo_cfg.contains("runner ="));
        assert!(cargo_cfg.contains("bsp/rh850-u2x/memory.x"));

        let cfg_qemu = CliConfig {
            project_dir: root.join("rh850-qemu"),
            board: Some(BoardMode::Qemu),
            ..cfg_default
        };
        let err = scaffold_project(&cfg_qemu).unwrap_err();
        assert!(err.contains("RH850"), "err={err}");
        assert!(err.contains("silicon"), "err={err}");
        assert!(err.contains("ram-hil"), "err={err}");
    }

    #[test]
    fn renders_template_appropriate_next_steps() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "next_steps").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. TriCore QEMU Cargo project
        let tc_dest = root.join("my_ecu");
        let tc_summary = scaffold_project(&CliConfig {
            project_dir: tc_dest.clone(),
            package_name: None,
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let tc_steps = render_next_steps(&tc_summary);
        assert!(tc_steps.contains(&format!("cd {}", tc_dest.display())));
        assert!(tc_steps.contains("cargo build"));
        assert!(tc_steps.contains("cargo run"));
        assert!(tc_steps.contains("debug.cmm"));
        assert!(tc_steps.contains(".gdbinit"));
        assert!(tc_steps.contains("debug.wsx"));
        assert!(tc_steps.contains("debug.xjrf"));

        // 2. RH850 Silicon Cargo project (no cargo run)
        let rh_dest = root.join("rh_ecu");
        let rh_summary = scaffold_project(&CliConfig {
            project_dir: rh_dest.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let rh_steps = render_next_steps(&rh_summary);
        assert!(rh_steps.contains("cargo build"));
        assert!(!rh_steps.contains("cargo run"));
        assert!(rh_steps.contains("debug.cmm"));
        assert!(rh_steps.contains("debug.wsx"));
        assert!(rh_steps.contains("debug.xjrf"));

        // 3. CMake C++ project
        let cm_dest = root.join("cpp_ecu");
        let cm_summary = scaffold_project(&CliConfig {
            project_dir: cm_dest.clone(),
            package_name: None,
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::CmakeCpp,
            board: None,
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let cm_steps = render_next_steps(&cm_summary);
        assert!(cm_steps.contains("cmake --preset debug"));
        assert!(cm_steps.contains("cmake --build --preset debug"));
        assert!(cm_steps.contains("cmake --preset release"));
        assert!(cm_steps.contains("cmake --preset analyze"));
        assert!(cm_steps.contains("rustauto-runner --cpu tc49x build/cpp_ecu.elf"));
        assert!(cm_steps.contains("debug.wsx"));
        assert!(cm_steps.contains("debug.xjrf"));
    }

    #[test]
    fn validates_json_and_prelaunch_task_wiring_across_all_templates_and_architectures() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "json_and_tasks").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        let cases = [
            (
                "tc-nostd",
                TemplateKind::NoStd,
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Qemu,
            ),
            (
                "tc-std",
                TemplateKind::Std,
                "tricore-tc162-unknown-rustauto-eabi",
                BoardMode::Qemu,
            ),
            (
                "tc-cffi",
                TemplateKind::CFfi,
                "tricore-tc18-unknown-none-eabi",
                BoardMode::Qemu,
            ),
            (
                "tc-cmake",
                TemplateKind::CmakeCpp,
                "tricore-tc18-unknown-none-eabi",
                BoardMode::Qemu,
            ),
            (
                "rh-nostd",
                TemplateKind::NoStd,
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "rh-std",
                TemplateKind::Std,
                "rh850-g4mh-unknown-rustauto-eabi",
                BoardMode::RamHil,
            ),
            (
                "rh-cffi",
                TemplateKind::CFfi,
                "rh850-g3m-unknown-none-ccrh",
                BoardMode::Silicon,
            ),
            (
                "rh-cmake",
                TemplateKind::CmakeCpp,
                "rh850-g4mh-unknown-none-ccrh",
                BoardMode::Silicon,
            ),
        ];

        for (dir_name, template, target, board) in cases {
            let dest = root.join(dir_name);
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: Some("ecu-app".to_string()),
                target: Some(target.to_string()),
                template,
                board: Some(board),
                cpu: None,
                prefix: Some(prefix.clone()),
                rustup_toolchain: None,
                debuggers: DebuggerSelection::all(),
                allow_missing_prefix: false,
                vendor_crates: false,
                force: false,
            };
            scaffold_project(&cfg).unwrap();

            // 1. Validate .vscode/settings.json and .vscode/extensions.json
            let settings_raw = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
            let settings_json = rustauto_targets::json::parse_json(&settings_raw)
                .unwrap_or_else(|e| panic!("invalid settings.json for {dir_name}: {e}"));
            let settings_obj = settings_json.as_object().unwrap();
            let svd_setting = settings_obj
                .get("rustauto.svdFile")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| panic!("{dir_name}: settings.json missing rustauto.svdFile"));
            assert!(
                svd_setting.ends_with(".svd"),
                "{dir_name}: unexpected rustauto.svdFile '{svd_setting}'"
            );

            let ext_raw = fs::read_to_string(dest.join(".vscode/extensions.json")).unwrap();
            let ext_json = rustauto_targets::json::parse_json(&ext_raw)
                .unwrap_or_else(|e| panic!("invalid extensions.json for {dir_name}: {e}"));
            let recs: Vec<&str> = ext_json
                .as_object()
                .and_then(|m| m.get("recommendations"))
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("extensions.json missing recommendations for {dir_name}"))
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert!(
                recs.contains(&"mcu-debug.peripheral-viewer"),
                "{dir_name}: missing mcu-debug.peripheral-viewer in extensions.json"
            );
            assert!(
                recs.contains(&"ms-vscode.cpptools"),
                "{dir_name}: missing ms-vscode.cpptools in extensions.json"
            );

            // 2. Validate .vscode/tasks.json
            let tasks_raw = fs::read_to_string(dest.join(".vscode/tasks.json")).unwrap();
            let tasks_json = rustauto_targets::json::parse_json(&tasks_raw)
                .unwrap_or_else(|e| panic!("invalid tasks.json for {dir_name}: {e}"));
            let tasks_arr = tasks_json
                .as_object()
                .and_then(|m| m.get("tasks"))
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("tasks.json missing tasks array for {dir_name}"));
            let labels: Vec<&str> = tasks_arr
                .iter()
                .filter_map(|t| t.as_object()?.get("label")?.as_str())
                .collect();
            assert!(
                labels.contains(&"RustAuto: Build Debug"),
                "{dir_name}: missing build debug task"
            );
            if board == BoardMode::Qemu {
                assert!(
                    labels.contains(&"RustAuto: QEMU GDB Server (Debug)"),
                    "{dir_name}: missing QEMU GDB server task"
                );
                let qemu_task = tasks_arr
                    .iter()
                    .find(|t| {
                        t.as_object()
                            .and_then(|m| m.get("label"))
                            .and_then(|v| v.as_str())
                            == Some("RustAuto: QEMU GDB Server (Debug)")
                    })
                    .unwrap()
                    .as_object()
                    .unwrap();
                assert_eq!(
                    qemu_task.get("isBackground").and_then(|v| v.as_bool()),
                    Some(true)
                );
                assert_eq!(
                    qemu_task.get("command").and_then(|v| v.as_str()),
                    Some("rustauto-runner")
                );
            } else {
                assert!(
                    !labels.contains(&"RustAuto: QEMU GDB Server (Debug)"),
                    "{dir_name}: unexpected QEMU GDB server task for non-QEMU board"
                );
            }

            // 3. Validate .vscode/launch.json and preLaunchTask wiring
            let launch_raw = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
            let launch_json = rustauto_targets::json::parse_json(&launch_raw)
                .unwrap_or_else(|e| panic!("invalid launch.json for {dir_name}: {e}"));
            let configs = launch_json
                .as_object()
                .and_then(|m| m.get("configurations"))
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("launch.json missing configurations for {dir_name}"));
            assert_eq!(
                configs.len(),
                3,
                "{dir_name}: expected debug + release + crash-attach configs"
            );
            let mut saw_crash_attach = false;
            for config in configs {
                let obj = config.as_object().unwrap();
                assert_eq!(
                    obj.get("svdFile").and_then(|v| v.as_str()),
                    Some("${config:rustauto.svdFile}"),
                    "{dir_name}: launch config missing svdFile binding"
                );
                let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or("");
                if name.starts_with("Crash Attach (No Reset)") {
                    saw_crash_attach = true;
                    assert!(
                        !obj.contains_key("preLaunchTask"),
                        "{dir_name}: crash-attach profile must not run a preLaunchTask"
                    );
                } else {
                    let pre_launch = obj
                        .get("preLaunchTask")
                        .and_then(|v| v.as_str())
                        .unwrap_or_else(|| {
                            panic!("{dir_name}: launch config missing preLaunchTask")
                        });
                    assert!(
                        labels.contains(&pre_launch),
                        "{dir_name}: preLaunchTask '{pre_launch}' not found in tasks.json labels {labels:?}"
                    );
                }
            }
            assert!(
                saw_crash_attach,
                "{dir_name}: missing Crash Attach (No Reset) launch profile"
            );

            // 4. Validate CMakePresets.json for cmake-cpp
            if template == TemplateKind::CmakeCpp {
                let presets_raw = fs::read_to_string(dest.join("CMakePresets.json")).unwrap();
                let presets_json = rustauto_targets::json::parse_json(&presets_raw)
                    .unwrap_or_else(|e| panic!("invalid CMakePresets.json for {dir_name}: {e}"));
                let obj = presets_json.as_object().unwrap();
                let version = obj.get("version").and_then(|v| v.as_i64()).unwrap();
                assert!(
                    version <= 6,
                    "{dir_name}: CMakePresets.json version must be <= 6, got {version}"
                );
                let cfg_presets = obj
                    .get("configurePresets")
                    .and_then(|v| v.as_array())
                    .unwrap();
                let cfg_names: Vec<&str> = cfg_presets
                    .iter()
                    .filter_map(|p| p.as_object()?.get("name")?.as_str())
                    .collect();
                for expected in ["debug", "release", "analyze"] {
                    assert!(
                        cfg_names.contains(&expected),
                        "{dir_name}: missing configurePreset '{expected}'"
                    );
                }
                let build_presets = obj.get("buildPresets").and_then(|v| v.as_array()).unwrap();
                let build_names: Vec<&str> = build_presets
                    .iter()
                    .filter_map(|p| p.as_object()?.get("name")?.as_str())
                    .collect();
                for expected in ["debug", "release", "analyze"] {
                    assert!(
                        build_names.contains(&expected),
                        "{dir_name}: missing buildPreset '{expected}'"
                    );
                }
                if target.ends_with("-ccrh") {
                    assert!(presets_raw.contains("\"RUSTAUTO_ABI\": \"ccrh\""));
                }
            } else {
                assert!(!dest.join("CMakePresets.json").exists());
            }
        }
    }

    #[test]
    fn scaffolds_clang_tidy_for_c_and_cpp_templates_and_cmake_integration() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "clang_tidy").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        for (dir_name, template, target, expect_clang_tidy) in [
            (
                "nostd",
                TemplateKind::NoStd,
                "tricore-tc162-unknown-none-eabi",
                false,
            ),
            (
                "std",
                TemplateKind::Std,
                "tricore-tc162-unknown-rustauto-eabi",
                false,
            ),
            (
                "cffi",
                TemplateKind::CFfi,
                "tricore-tc162-unknown-none-eabi",
                true,
            ),
            (
                "cmake",
                TemplateKind::CmakeCpp,
                "tricore-tc162-unknown-none-eabi",
                true,
            ),
        ] {
            let dest = root.join(dir_name);
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: Some("ecu-tidy".to_string()),
                target: Some(target.to_string()),
                template,
                board: None,
                cpu: None,
                prefix: Some(prefix.clone()),
                rustup_toolchain: None,
                debuggers: DebuggerSelection::all(),
                allow_missing_prefix: false,
                vendor_crates: false,
                force: false,
            };
            scaffold_project(&cfg).unwrap();
            assert_eq!(dest.join(".clang-tidy").is_file(), expect_clang_tidy);
            if expect_clang_tidy {
                let tidy = fs::read_to_string(dest.join(".clang-tidy")).unwrap();
                assert!(tidy.contains("WarningsAsErrors: '*'"));
                assert!(tidy.contains("cert-*"));
                assert!(tidy.contains("cppcoreguidelines-*"));
                assert!(tidy.contains("hicpp-*"));
            }
            if template == TemplateKind::CmakeCpp {
                let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
                assert!(cmake.contains("option(RUSTAUTO_ENABLE_CLANG_TIDY"));
                assert!(cmake.contains("rustauto_add_clang_tidy(dsp_c"));
                assert!(cmake.contains("rustauto_add_clang_tidy(ecu-tidy.elf"));
            }
        }
    }

    #[test]
    fn scaffolds_pls_ude_and_winidea_and_supports_debuggers_filtering() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "debuggers").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. Default generates all four debugger configs with target-aware values
        let tc_dest = root.join("tc-all");
        scaffold_project(&CliConfig {
            project_dir: tc_dest.clone(),
            package_name: Some("tc-app".to_string()),
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: Some("tc4dx".to_string()),
            prefix: Some(prefix.clone()),
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert!(tc_dest.join("debug.cmm").is_file());
        assert!(tc_dest.join(".gdbinit").is_file());
        let wsx = fs::read_to_string(tc_dest.join("debug.wsx")).unwrap();
        assert!(wsx.contains("<Architecture>TriCore</Architecture>"));
        assert!(wsx.contains("<Device>TC4D9XP</Device>"));
        assert!(wsx.contains("target/tricore-tc18-unknown-none-eabi/debug/tc-app"));
        assert!(wsx.contains("Symbol=\"rust_main\""));
        let xjrf = fs::read_to_string(tc_dest.join("debug.xjrf")).unwrap();
        assert!(xjrf.contains("<Emulator>iC7mini</Emulator>"));
        assert!(xjrf.contains("<Device>TC4D9XP</Device>"));
        assert!(xjrf.contains("target/tricore-tc18-unknown-none-eabi/debug/tc-app"));

        // 2. CLI --debuggers ude,winidea filters out trace32 and gdb
        let CliAction::Run(mut filtered_cfg) = parse_cli_args(&svec(&[
            "rustauto-new",
            root.join("rh-filtered").to_str().unwrap(),
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--debuggers",
            "ude,winidea",
        ]))
        .unwrap() else {
            panic!("expected Run action");
        };
        filtered_cfg.prefix = Some(prefix.clone());
        scaffold_project(&filtered_cfg).unwrap();
        assert!(!filtered_cfg.project_dir.join("debug.cmm").exists());
        assert!(!filtered_cfg.project_dir.join(".gdbinit").exists());
        let rh_wsx = fs::read_to_string(filtered_cfg.project_dir.join("debug.wsx")).unwrap();
        assert!(rh_wsx.contains("<Architecture>RH850</Architecture>"));
        assert!(rh_wsx.contains("<Device>R7F702544</Device>"));
        let rh_xjrf = fs::read_to_string(filtered_cfg.project_dir.join("debug.xjrf")).unwrap();
        assert!(rh_xjrf.contains("<Architecture>RH850</Architecture>"));
        assert!(rh_xjrf.contains("<Device>R7F702544</Device>"));

        // 3. --debuggers none writes no debugger files
        let CliAction::Run(mut none_cfg) = parse_cli_args(&svec(&[
            root.join("no-dbg").to_str().unwrap(),
            "--debuggers",
            "none",
        ]))
        .unwrap() else {
            panic!("expected Run action");
        };
        none_cfg.prefix = Some(prefix);
        scaffold_project(&none_cfg).unwrap();
        assert!(!none_cfg.project_dir.join("debug.cmm").exists());
        assert!(!none_cfg.project_dir.join(".gdbinit").exists());
        assert!(!none_cfg.project_dir.join("debug.wsx").exists());
        assert!(!none_cfg.project_dir.join("debug.xjrf").exists());

        // 4. Invalid --debuggers values are rejected
        assert!(DebuggerSelection::parse("").is_err());
        assert!(DebuggerSelection::parse("unknown").is_err());
        assert!(DebuggerSelection::parse("none,gdb").is_err());
        assert!(DebuggerSelection::parse("ude,").is_err());
    }

    #[test]
    fn detects_versioned_rustup_toolchain_from_build_metadata_and_respects_override() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "metadata_version").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. Without BUILD_METADATA.txt -> falls back to "rustauto"
        let dest_fallback = root.join("fallback-app");
        let summary_fallback = scaffold_project(&CliConfig {
            project_dir: dest_fallback.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert_eq!(summary_fallback.rustup_toolchain, "rustauto");
        assert_eq!(
            fs::read_to_string(dest_fallback.join("rust-toolchain.toml")).unwrap(),
            "[toolchain]\nchannel = \"rustauto\"\n"
        );

        // 2. With BUILD_METADATA.txt -> auto-pins to "rustauto-0.4.0"
        fs::write(
            prefix.join("BUILD_METADATA.txt"),
            "Product: RustAuto Compiler Distribution\nVersion: 0.4.0\nLLVM_Baseline: llvmorg-22.1.8\n",
        )
        .unwrap();
        let dest_pinned = root.join("pinned-app");
        let summary_pinned = scaffold_project(&CliConfig {
            project_dir: dest_pinned.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert_eq!(summary_pinned.rustup_toolchain, "rustauto-0.4.0");
        assert_eq!(
            fs::read_to_string(dest_pinned.join("rust-toolchain.toml")).unwrap(),
            "[toolchain]\nchannel = \"rustauto-0.4.0\"\n"
        );
        let settings = fs::read_to_string(dest_pinned.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains("\"RUSTUP_TOOLCHAIN\": \"rustauto-0.4.0\""));

        // 3. Explicit --rustup-toolchain overrides BUILD_METADATA.txt
        let dest_override = root.join("override-app");
        let summary_override = scaffold_project(&CliConfig {
            project_dir: dest_override.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix),
            rustup_toolchain: Some("rustauto-custom".to_string()),
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert_eq!(summary_override.rustup_toolchain, "rustauto-custom");
        assert_eq!(
            fs::read_to_string(dest_override.join("rust-toolchain.toml")).unwrap(),
            "[toolchain]\nchannel = \"rustauto-custom\"\n"
        );
    }

    #[test]
    fn discover_assets_follows_shared_toolchain_precedence() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "asset_precedence").unwrap();
        let root = root_guard.path().to_path_buf();
        let env_dir = make_mock_prefix(&root.join("env_dir"));
        let env_prefix = make_mock_prefix(&root.join("env_prefix"));
        let env_tc = make_mock_prefix(&root.join("env_tc"));
        let home = root.join("home");
        let home_current = home.join(".local/rustauto/current");
        let home_default = home.join(".local/rustauto");
        fs::create_dir_all(home_current.join("share/rustauto/bsp")).unwrap();
        fs::create_dir_all(home_default.join("share/rustauto/bsp")).unwrap();
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();

        let ctx = ToolchainDiscoveryContext {
            explicit: None,
            current_exe: None,
            current_dir: Some(&outside),
            home_dir: Some(&home),
        };

        // 1. RUSTAUTO_TOOLCHAIN_DIR beats RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
        let a1 = discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_TOOLCHAIN_DIR" => Some(env_dir.display().to_string()),
            "RUSTAUTO_PREFIX" => Some(env_prefix.display().to_string()),
            "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(a1.prefix_dir, fs::canonicalize(&env_dir).unwrap());

        // 2. RUSTAUTO_PREFIX beats RUSTAUTO_TOOLCHAIN.
        let a2 = discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_PREFIX" => Some(env_prefix.display().to_string()),
            "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(a2.prefix_dir, fs::canonicalize(&env_prefix).unwrap());

        // 3. RUSTAUTO_TOOLCHAIN beats ~/.local/rustauto/current.
        let a3 = discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(a3.prefix_dir, fs::canonicalize(&env_tc).unwrap());

        // 4. ~/.local/rustauto/current beats ~/.local/rustauto.
        let a4 = discover_assets_with_env(&ctx, |_| None).unwrap();
        assert_eq!(a4.prefix_dir, fs::canonicalize(&home_current).unwrap());

        // 5. ~/.local/rustauto is used when current is absent.
        fs::remove_dir_all(&home_current).unwrap();
        let a5 = discover_assets_with_env(&ctx, |_| None).unwrap();
        assert_eq!(a5.prefix_dir, fs::canonicalize(&home_default).unwrap());
    }

    fn parse_toml_section(content: &str, header: &str) -> String {
        let wanted = format!("[{header}]");
        let mut in_section = false;
        let mut out = String::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                if in_section {
                    break;
                }
                if trimmed == wanted {
                    in_section = true;
                }
                continue;
            }
            if in_section {
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }

    fn parse_toml_value(section: &str, key: &str) -> Option<String> {
        for line in section.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim() == key
            {
                return Some(v.trim().trim_matches('"').to_string());
            }
        }
        None
    }

    fn parse_target_rustflags(config_toml: &str, target_triple: &str) -> Vec<String> {
        let section = parse_toml_section(config_toml, &format!("target.{target_triple}"));
        let Some(start) = section.find("rustflags") else {
            return Vec::new();
        };
        let rest = &section[start..];
        let Some(open) = rest.find('[') else {
            return Vec::new();
        };
        let mut flags = Vec::new();
        let mut in_str = false;
        let mut escaped = false;
        let mut current = String::new();
        for ch in rest[open + 1..].chars() {
            if in_str {
                if escaped {
                    current.push(ch);
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    flags.push(std::mem::take(&mut current));
                    in_str = false;
                } else {
                    current.push(ch);
                }
            } else if ch == '"' {
                in_str = true;
            } else if ch == ']' {
                break;
            }
        }
        flags
    }

    fn effective_rustc_args(
        cargo_toml: &str,
        config_toml: &str,
        target_triple: &str,
        release: bool,
    ) -> Vec<String> {
        let mut args = vec!["--target".to_string(), target_triple.to_string()];
        if release {
            let profile = parse_toml_section(cargo_toml, "profile.release");
            if let Some(opt) = parse_toml_value(&profile, "opt-level") {
                args.push("-C".to_string());
                args.push(format!("opt-level={opt}"));
            }
            if let Some(panic) = parse_toml_value(&profile, "panic") {
                args.push("-C".to_string());
                args.push(format!("panic={panic}"));
            }
            match parse_toml_value(&profile, "overflow-checks").as_deref() {
                Some("true") => {
                    args.push("-C".to_string());
                    args.push("overflow-checks=yes".to_string());
                }
                Some("false") => {
                    args.push("-C".to_string());
                    args.push("overflow-checks=no".to_string());
                }
                _ => {}
            }
        } else {
            let profile = parse_toml_section(cargo_toml, "profile.dev");
            let opt = parse_toml_value(&profile, "opt-level").unwrap_or_else(|| "0".to_string());
            args.push("-C".to_string());
            args.push(format!("opt-level={opt}"));
            if let Some(panic) = parse_toml_value(&profile, "panic") {
                args.push("-C".to_string());
                args.push(format!("panic={panic}"));
            }
            args.push("-C".to_string());
            args.push("debug-assertions=on".to_string());
            args.push("-C".to_string());
            args.push("debuginfo=2".to_string());
        }
        args.extend(parse_target_rustflags(config_toml, target_triple));
        args
    }

    #[test]
    fn scaffolded_nostd_and_c_ffi_projects_pass_safety_check_release_and_debug() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "safety_validation")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        for target in TARGET_CATALOG.iter().filter(|t| t.os != "rustauto") {
            let boards: &[BoardMode] = if target.arch == Architecture::TriCore {
                &[BoardMode::Qemu, BoardMode::Silicon, BoardMode::RamHil]
            } else {
                &[BoardMode::Silicon, BoardMode::RamHil]
            };

            for &tmpl in &[TemplateKind::NoStd, TemplateKind::CFfi] {
                for &board in boards {
                    let dest = root.join(format!(
                        "p-{}-{}-{}",
                        tmpl.as_str(),
                        board.as_str(),
                        target.triple.replace('-', "_")
                    ));
                    let cfg = CliConfig {
                        project_dir: dest.clone(),
                        package_name: Some("ecu-safe".to_string()),
                        target: Some(target.triple.to_string()),
                        template: tmpl,
                        board: Some(board),
                        cpu: None,
                        prefix: Some(prefix.clone()),
                        rustup_toolchain: Some("rustauto".to_string()),
                        allow_missing_prefix: false,
                        debuggers: DebuggerSelection::default(),
                        vendor_crates: false,
                        force: false,
                    };
                    scaffold_project(&cfg).unwrap();

                    let cargo_toml = fs::read_to_string(dest.join("Cargo.toml")).unwrap();
                    let config_toml = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();

                    let release_section = parse_toml_section(&cargo_toml, "profile.release");
                    assert_eq!(
                        parse_toml_value(&release_section, "overflow-checks").as_deref(),
                        Some("true"),
                        "missing overflow-checks = true for {} {:?}",
                        target.triple,
                        tmpl
                    );
                    assert!(
                        config_toml.contains("\"-Z\", \"emit-stack-sizes\""),
                        "missing -Z emit-stack-sizes for {} {:?} {:?}",
                        target.triple,
                        tmpl,
                        board
                    );
                    assert!(
                        config_toml.contains("\"--remap-path-prefix=.=/src\""),
                        "missing --remap-path-prefix for {} {:?} {:?}",
                        target.triple,
                        tmpl,
                        board
                    );

                    let release_args =
                        effective_rustc_args(&cargo_toml, &config_toml, target.triple, true);
                    let auto_report = rustauto_targets::validate_rustc_args_detailed(
                        &release_args,
                        &rustauto_targets::SafetyCheckConfig::default(),
                    );
                    assert!(
                        auto_report.errors.is_empty(),
                        "Auto release validation failed for {} {:?} {:?}: {:?}",
                        target.triple,
                        tmpl,
                        board,
                        auto_report.errors
                    );
                    assert_eq!(auto_report.effective_profile, "release");

                    let release_cfg = rustauto_targets::SafetyCheckConfig {
                        profile: rustauto_targets::SafetyProfile::Release,
                        ack_host_only_target: rustauto_targets::is_host_only_target(target.triple),
                        ..rustauto_targets::SafetyCheckConfig::default()
                    };
                    let release_report =
                        rustauto_targets::validate_rustc_args_detailed(&release_args, &release_cfg);
                    assert!(
                        release_report.errors.is_empty(),
                        "Release validation failed for {} {:?} {:?}: {:?}",
                        target.triple,
                        tmpl,
                        board,
                        release_report.errors
                    );

                    let debug_args =
                        effective_rustc_args(&cargo_toml, &config_toml, target.triple, false);
                    let debug_report = rustauto_targets::validate_rustc_args_detailed(
                        &debug_args,
                        &rustauto_targets::SafetyCheckConfig::default(),
                    );
                    assert!(
                        debug_report.errors.is_empty(),
                        "Auto debug validation failed for {} {:?} {:?}: {:?}",
                        target.triple,
                        tmpl,
                        board,
                        debug_report.errors
                    );
                    assert_eq!(debug_report.effective_profile, "debug");
                }
            }
        }
    }

    #[test]
    fn std_templates_do_not_add_nostd_safety_release_flags() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "std_unchanged").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        for target in TARGET_CATALOG.iter().filter(|t| t.os == "rustauto") {
            for &tmpl in &[TemplateKind::Std, TemplateKind::CFfi] {
                let dest = root.join(format!(
                    "std-{}-{}",
                    tmpl.as_str(),
                    target.triple.replace('-', "_")
                ));
                let cfg = CliConfig {
                    project_dir: dest.clone(),
                    package_name: Some("std-app".to_string()),
                    target: Some(target.triple.to_string()),
                    template: tmpl,
                    board: None,
                    cpu: None,
                    prefix: Some(prefix.clone()),
                    rustup_toolchain: Some("rustauto".to_string()),
                    allow_missing_prefix: false,
                    debuggers: DebuggerSelection::default(),
                    vendor_crates: false,
                    force: false,
                };
                scaffold_project(&cfg).unwrap();

                let cargo_toml = fs::read_to_string(dest.join("Cargo.toml")).unwrap();
                let config_toml = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
                assert!(!cargo_toml.contains("overflow-checks"));
                assert!(!config_toml.contains("emit-stack-sizes"));
                assert!(!config_toml.contains("--remap-path-prefix"));
            }
        }
    }

    #[test]
    fn bundled_nostd_demos_and_cli_reference_clang_example_pass_safety_check() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

        for demo in ["examples/cargo-nostd-demo", "examples/cargo-c-ffi-demo"] {
            let demo_dir = repo_root.join(demo);
            let cargo_toml = fs::read_to_string(demo_dir.join("Cargo.toml")).unwrap();
            let config_toml = fs::read_to_string(demo_dir.join(".cargo/config.toml")).unwrap();

            for target in TARGET_CATALOG.iter().filter(|t| t.os != "rustauto") {
                let release_args =
                    effective_rustc_args(&cargo_toml, &config_toml, target.triple, true);
                let auto_report = rustauto_targets::validate_rustc_args_detailed(
                    &release_args,
                    &rustauto_targets::SafetyCheckConfig::default(),
                );
                assert!(
                    auto_report.errors.is_empty(),
                    "{demo} Auto release validation failed for {}: {:?}",
                    target.triple,
                    auto_report.errors
                );

                let release_cfg = rustauto_targets::SafetyCheckConfig {
                    profile: rustauto_targets::SafetyProfile::Release,
                    ack_host_only_target: rustauto_targets::is_host_only_target(target.triple),
                    ..rustauto_targets::SafetyCheckConfig::default()
                };
                let release_report =
                    rustauto_targets::validate_rustc_args_detailed(&release_args, &release_cfg);
                assert!(
                    release_report.errors.is_empty(),
                    "{demo} Release validation failed for {}: {:?}",
                    target.triple,
                    release_report.errors
                );
            }
        }

        let cli_doc = fs::read_to_string(repo_root.join("docs/CLI_REFERENCE.md")).unwrap();
        let clang_lines: Vec<&str> = cli_doc
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("rustauto-safety-check clang "))
            .collect();
        assert!(
            !clang_lines.is_empty(),
            "expected standalone Clang example in docs/CLI_REFERENCE.md"
        );
        for line in clang_lines {
            let clang_args: Vec<&str> = line.split_whitespace().skip(2).collect();
            let report = rustauto_targets::validate_clang_args_detailed(
                rustauto_targets::CompilerKind::ClangC,
                &clang_args,
                &rustauto_targets::SafetyCheckConfig::default(),
            );
            assert!(
                report.errors.is_empty(),
                "CLI_REFERENCE.md Clang example failed validation ({line}): {:?}",
                report.errors
            );
            assert_eq!(report.outcome, rustauto_targets::ValidationOutcome::Passed);
            assert_eq!(report.effective_profile, "release");
        }
    }

    #[test]
    fn render_clangd_and_vscode_settings_use_compilation_databases_and_link_rust_dsp() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "ide_templates").unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);
        let assets = discover_assets(Some(&prefix)).unwrap();

        for (triple, cpu) in [
            ("tricore-tc162-unknown-none-eabi", "tc37x"),
            ("tricore-tc18-unknown-none-eabi", "tc49x"),
            ("rh850-g3m-unknown-none-eabi", "rh850g3m"),
            ("rh850-g4mh-unknown-none-ccrh", "rh850g4mh"),
        ] {
            let target = lookup_target(triple).unwrap();

            let cmake_clangd = templates::render_clangd(target, cpu, TemplateKind::CmakeCpp);
            assert_eq!(
                cmake_clangd,
                "CompileFlags:\n  CompilationDatabase: build\n"
            );
            assert!(!cmake_clangd.contains("--target="));
            assert!(!cmake_clangd.contains("-mcpu="));
            assert!(!cmake_clangd.contains("-mabi="));
            assert!(!cmake_clangd.contains("-ffreestanding"));

            let cffi_clangd = templates::render_clangd(target, cpu, TemplateKind::CFfi);
            assert_eq!(
                cffi_clangd,
                "CompileFlags:\n  CompilationDatabase: target/rustauto\n"
            );
            assert!(!cffi_clangd.contains("--target="));
            assert!(!cffi_clangd.contains("-mcpu="));

            let cmake_settings = templates::render_vscode_settings(
                target,
                TemplateKind::CmakeCpp,
                "rustauto-0.4.0",
                &assets,
            );
            assert!(cmake_settings.contains("\"rust-analyzer.linkedProjects\""));
            assert!(cmake_settings.contains("\"rust_dsp/Cargo.toml\""));
            assert!(cmake_settings.contains("\"rust-analyzer.server.extraEnv\""));
            assert!(cmake_settings.contains("\"RUSTUP_TOOLCHAIN\": \"rustauto-0.4.0\""));
            assert!(cmake_settings.contains("--compile-commands-dir=${workspaceFolder}/build"));

            let cffi_settings = templates::render_vscode_settings(
                target,
                TemplateKind::CFfi,
                "rustauto-0.4.0",
                &assets,
            );
            assert!(
                cffi_settings.contains("--compile-commands-dir=${workspaceFolder}/target/rustauto")
            );
        }
    }

    #[test]
    fn generated_bsp_build_rs_uses_result_and_passes_clippy_lints() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_build_rs_clippy")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        let cases = [
            (
                "rh850-silicon",
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "rh850-ccrh-silicon",
                "rh850-g4mh-unknown-none-ccrh",
                BoardMode::Silicon,
            ),
            (
                "tc4-ram-hil",
                "tricore-tc18-unknown-none-eabi",
                BoardMode::RamHil,
            ),
            (
                "tc3-silicon",
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Silicon,
            ),
        ];

        let clippy_available = std::process::Command::new("cargo")
            .args(["clippy", "--version"])
            .output()
            .is_ok_and(|o| o.status.success());

        for (name, triple, board) in cases {
            let dest = root.join(name);
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(triple.to_string()),
                template: TemplateKind::NoStd,
                board: Some(board),
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            };
            scaffold_project(&cfg).unwrap();

            let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
            assert!(
                build_rs.contains("fn main() -> Result<(), Box<dyn Error>>"),
                "expected Result-returning main in {name}/build.rs:\n{build_rs}"
            );
            assert!(
                !build_rs.contains(".expect("),
                "unexpected .expect( in {name}/build.rs"
            );
            assert!(
                !build_rs.contains(".unwrap("),
                "unexpected .unwrap( in {name}/build.rs"
            );
            assert!(
                !build_rs.contains("panic!("),
                "unexpected panic!( in {name}/build.rs"
            );
            assert!(
                !build_rs.contains("assert!("),
                "unexpected assert!( in {name}/build.rs"
            );

            // Compile/Clippy-check the generated build.rs as a host binary crate
            // with the exact [lints.clippy] table emitted by render_cargo_toml.
            let check_dir = root.join(format!("check_{name}"));
            fs::create_dir_all(check_dir.join("src")).unwrap();
            fs::write(
                check_dir.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"check_{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lints.clippy]\npanic = \"deny\"\nunwrap_used = \"deny\"\nexpect_used = \"deny\"\nindexing_slicing = \"deny\"\nundocumented_unsafe_blocks = \"deny\"\n",
                    name.replace('-', "_")
                ),
            )
            .unwrap();
            fs::write(check_dir.join("src/main.rs"), &build_rs).unwrap();

            if clippy_available {
                let out = std::process::Command::new("cargo")
                    .current_dir(&check_dir)
                    .args(["clippy", "--offline", "--", "-D", "warnings"])
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "cargo clippy failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            } else {
                let out = std::process::Command::new("cargo")
                    .current_dir(&check_dir)
                    .args(["check", "--offline"])
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "cargo check failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    #[test]
    fn fails_closed_on_missing_prefix_and_supports_allow_missing_prefix() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "fail_closed_prefix")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let missing_prefix = root.join("does_not_exist");
        let empty_home = root.join("empty_home");
        let outside = root.join("outside");
        fs::create_dir_all(&empty_home).unwrap();
        fs::create_dir_all(&outside).unwrap();

        // 1. CLI flag --allow-missing-prefix parses and rejects inline values
        let CliAction::Run(parsed) =
            parse_cli_args(&svec(&["my-ecu", "--allow-missing-prefix"])).unwrap()
        else {
            panic!("expected Run action");
        };
        assert!(parsed.allow_missing_prefix);
        assert!(parse_cli_args(&svec(&["my-ecu", "--allow-missing-prefix=true"])).is_err());

        // 2. Nonexistent --prefix fails closed and creates no directory
        let dest_cli = root.join("proj_missing_cli");
        let cfg_cli = CliConfig {
            project_dir: dest_cli.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(missing_prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        };
        let err_cli =
            scaffold_project_with_context(&cfg_cli, None, Some(&outside), |_| None).unwrap_err();
        assert!(
            err_cli.contains(&missing_prefix.display().to_string()),
            "err={err_cli}"
        );
        assert!(err_cli.contains("--prefix"), "err={err_cli}");
        assert!(err_cli.contains("--allow-missing-prefix"), "err={err_cli}");
        assert!(
            !dest_cli.exists(),
            "project dir must not be created when --prefix does not exist"
        );

        // 3. Nonexistent RUSTAUTO_PREFIX env var fails closed even when inside a repo
        let dest_env = root.join("proj_missing_env");
        let cfg_env = CliConfig {
            project_dir: dest_env.clone(),
            prefix: None,
            ..cfg_cli.clone()
        };
        let missing_os = OsString::from(missing_prefix.as_os_str());
        let err_env = scaffold_project_with_env(&cfg_env, |k| {
            if k == "RUSTAUTO_PREFIX" {
                Some(missing_os.clone())
            } else {
                None
            }
        })
        .unwrap_err();
        assert!(err_env.contains("RUSTAUTO_PREFIX"), "err={err_env}");
        assert!(
            err_env.contains(&missing_prefix.display().to_string()),
            "err={err_env}"
        );
        assert!(err_env.contains("--allow-missing-prefix"), "err={err_env}");
        assert!(
            !dest_env.exists(),
            "project dir must not be created when RUSTAUTO_PREFIX does not exist"
        );

        // 4. No discoverable toolchain outside repo fails closed and creates no directory
        let dest_none = root.join("proj_no_toolchain");
        let cfg_none = CliConfig {
            project_dir: dest_none.clone(),
            prefix: None,
            ..cfg_cli.clone()
        };
        let empty_home_os = OsString::from(empty_home.as_os_str());
        let err_none = scaffold_project_with_context(&cfg_none, None, Some(&outside), |k| {
            if k == "HOME" {
                Some(empty_home_os.clone())
            } else {
                None
            }
        })
        .unwrap_err();
        assert!(
            err_none.contains("could not locate a RustAuto toolchain root"),
            "err={err_none}"
        );
        assert!(err_none.contains("checked:"), "err={err_none}");
        assert!(
            err_none.contains("--allow-missing-prefix"),
            "err={err_none}"
        );
        assert!(
            !dest_none.exists(),
            "project dir must not be created when no toolchain is discovered"
        );

        // 5. Explicit --allow-missing-prefix succeeds without an installed toolchain
        let dest_allowed = root.join("proj_allow_missing");
        let cfg_allowed = CliConfig {
            project_dir: dest_allowed.clone(),
            prefix: None,
            allow_missing_prefix: true,
            ..cfg_cli
        };
        let summary = scaffold_project_with_context(&cfg_allowed, None, Some(&outside), |k| {
            if k == "HOME" {
                Some(empty_home_os.clone())
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(
            summary.prefix_dir,
            empty_home.join(".local/rustauto/current")
        );
        assert!(dest_allowed.join("Cargo.toml").is_file());
        assert!(dest_allowed.join("build.rs").is_file());
    }

    #[test]
    fn silicon_scaffolds_wire_bmhd_and_rh850_opbt_while_qemu_and_ram_hil_omit_them() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "silicon_boot_headers")
                .unwrap();
        let root = root_guard.path().to_path_buf();
        let prefix = make_mock_prefix(&root);

        // 1. TC3xx silicon -> .bmhd_0 & .bmhd_0_copy using Tc3xxBmhd
        let tc3_dir = root.join("tc3-silicon");
        scaffold_project(&CliConfig {
            project_dir: tc3_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let tc3_toml = fs::read_to_string(tc3_dir.join("Cargo.toml")).unwrap();
        assert!(tc3_toml.contains("rustauto-bmhd = { path ="), "{tc3_toml}");
        let tc3_main = fs::read_to_string(tc3_dir.join("src/main.rs")).unwrap();
        assert!(
            tc3_main.contains("link_section = \".bmhd_0\""),
            "{tc3_main}"
        );
        assert!(
            tc3_main.contains("link_section = \".bmhd_0_copy\""),
            "{tc3_main}"
        );
        assert!(tc3_main.contains("Tc3xxBmhd::new"), "{tc3_main}");

        // 2. TC4xx silicon -> .bmhd_0 & .bmhd_0_copy using Tc4xxBmhd::new_orig / new_copy
        let tc4_dir = root.join("tc4-silicon");
        scaffold_project(&CliConfig {
            project_dir: tc4_dir.clone(),
            package_name: None,
            target: Some("tricore-tc18-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: true,
            force: false,
        })
        .unwrap();
        let tc4_toml = fs::read_to_string(tc4_dir.join("Cargo.toml")).unwrap();
        assert!(
            tc4_toml.contains("rustauto-bmhd = { path = \"vendor/rustauto-bmhd\" }"),
            "{tc4_toml}"
        );
        assert!(tc4_dir.join("vendor/rustauto-bmhd/Cargo.toml").is_file());
        let tc4_main = fs::read_to_string(tc4_dir.join("src/main.rs")).unwrap();
        assert!(tc4_main.contains("Tc4xxBmhd::new_orig"), "{tc4_main}");
        assert!(tc4_main.contains("Tc4xxBmhd::new_copy"), "{tc4_main}");

        // 3. RH850 silicon -> .opbt using Rh850OptionBytes::default_u2x
        let rh_dir = root.join("rh850-silicon");
        scaffold_project(&CliConfig {
            project_dir: rh_dir.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let rh_toml = fs::read_to_string(rh_dir.join("Cargo.toml")).unwrap();
        assert!(rh_toml.contains("rustauto-bmhd = { path ="), "{rh_toml}");
        let rh_main = fs::read_to_string(rh_dir.join("src/main.rs")).unwrap();
        assert!(rh_main.contains("link_section = \".opbt\""), "{rh_main}");
        assert!(
            rh_main.contains("Rh850OptionBytes::default_u2x()"),
            "{rh_main}"
        );

        // 4. QEMU & RamHil boards must NOT emit BMHD/OPBT or depend on rustauto-bmhd
        let qemu_dir = root.join("tc3-qemu");
        scaffold_project(&CliConfig {
            project_dir: qemu_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert!(
            !fs::read_to_string(qemu_dir.join("Cargo.toml"))
                .unwrap()
                .contains("rustauto-bmhd")
        );
        assert!(
            !fs::read_to_string(qemu_dir.join("src/main.rs"))
                .unwrap()
                .contains(".bmhd_0")
        );

        let ram_hil_dir = root.join("rh850-ram-hil");
        scaffold_project(&CliConfig {
            project_dir: ram_hil_dir.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::RamHil),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert!(
            !fs::read_to_string(ram_hil_dir.join("Cargo.toml"))
                .unwrap()
                .contains("rustauto-bmhd")
        );
        assert!(
            !fs::read_to_string(ram_hil_dir.join("src/main.rs"))
                .unwrap()
                .contains(".opbt")
        );
    }

    #[test]
    fn bsp_and_c_ffi_build_rs_pass_parent_and_common_include_paths_and_share_llvm_mc_discovery() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_include_paths")
                .unwrap();
        let root = root_guard.path();
        let prefix = make_mock_prefix(root);
        let expected_bsp_root = prefix.join("share").join("rustauto");
        let expected_bsp_common = expected_bsp_root.join("bsp").join("common");
        let expected_prefix_bin = prefix.join("bin");

        let cases = [
            (
                "rh850-default-silicon",
                "rh850-g4mh-unknown-none-eabi",
                None,
                "bsp/rh850-u2x/start.s",
                false,
            ),
            (
                "rh850-ccrh-silicon",
                "rh850-g4mh-unknown-none-ccrh",
                Some(BoardMode::Silicon),
                "bsp/rh850-u2x/start.s",
                true,
            ),
            (
                "rh850-ram-hil",
                "rh850-g4mh-unknown-none-eabi",
                Some(BoardMode::RamHil),
                "bsp/rh850-u2x/start_ram.s",
                false,
            ),
            (
                "tc3-silicon",
                "tricore-tc162-unknown-none-eabi",
                Some(BoardMode::Silicon),
                "bsp/tricore-tc3xx/start.s",
                false,
            ),
            (
                "tc4-silicon",
                "tricore-tc18-unknown-none-eabi",
                Some(BoardMode::Silicon),
                "bsp/tricore-tc4xx/start.s",
                false,
            ),
            (
                "tc4-ram-hil",
                "tricore-tc18-unknown-none-eabi",
                Some(BoardMode::RamHil),
                "bsp/tricore-tc4xx/start_ram.s",
                false,
            ),
        ];

        for &template in &[TemplateKind::NoStd, TemplateKind::CFfi] {
            for (name, triple, board, expected_start_rel, expect_ccrh) in cases {
                let dest = root.join(format!("{}-{name}", template.as_str()));
                let cfg = CliConfig {
                    project_dir: dest.clone(),
                    package_name: None,
                    target: Some(triple.to_string()),
                    template,
                    board,
                    cpu: None,
                    prefix: Some(prefix.clone()),
                    allow_missing_prefix: false,
                    rustup_toolchain: Some("rustauto".to_string()),
                    debuggers: DebuggerSelection::none(),
                    vendor_crates: false,
                    force: false,
                };
                scaffold_project(&cfg).unwrap();

                let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
                assert!(
                    build_rs.contains(expected_start_rel),
                    "missing {expected_start_rel} in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
                assert!(
                    build_rs.contains(&format!(
                        "let bsp_root = \"{}\";",
                        templates::escape_rust_string(&expected_bsp_root.to_string_lossy())
                    )),
                    "missing bsp_root binding in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
                assert!(
                    build_rs.contains(&format!(
                        "let bsp_common = \"{}\";",
                        templates::escape_rust_string(&expected_bsp_common.to_string_lossy())
                    )),
                    "missing bsp_common binding in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
                assert!(
                    build_rs.contains(
                        ".arg(\"-I\")\n        .arg(bsp_root)\n        .arg(\"-I\")\n        .arg(bsp_common);"
                    ),
                    "missing both -I flags in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
                assert!(
                    build_rs.contains("println!(\"cargo:rerun-if-changed={start_src}\");"),
                    "missing start_src rerun-if-changed in {} {name} build.rs",
                    template.as_str()
                );
                assert!(
                    build_rs.contains("println!(\"cargo:rerun-if-changed={bsp_common}\");"),
                    "missing bsp_common rerun-if-changed in {} {name} build.rs",
                    template.as_str()
                );
                assert!(
                    build_rs.contains("println!(\"cargo:rerun-if-env-changed=LLVM_MC\");"),
                    "missing LLVM_MC rerun-if-env-changed in {} {name} build.rs",
                    template.as_str()
                );
                assert!(
                    build_rs.contains(
                        "println!(\"cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR\");"
                    ),
                    "missing RUSTAUTO_TOOLCHAIN_DIR rerun-if-env-changed in {} {name} build.rs",
                    template.as_str()
                );
                assert!(
                    build_rs.contains("fn locate_llvm_mc() -> PathBuf"),
                    "missing shared locate_llvm_mc helper in {} {name} build.rs",
                    template.as_str()
                );
                assert!(
                    build_rs.contains("env::var(\"LLVM_MC\")")
                        && build_rs.contains("env::var(\"RUSTAUTO_TOOLCHAIN_DIR\")")
                        && build_rs.contains("env::var(\"RUSTC\")")
                        && build_rs.contains(&templates::escape_rust_string(
                            &expected_prefix_bin.to_string_lossy()
                        ))
                        && build_rs.contains("PathBuf::from(\"llvm-mc\")"),
                    "incomplete llvm-mc discovery chain in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
                assert_eq!(
                    build_rs.contains("-defsym=RH850_CCRH=1"),
                    expect_ccrh,
                    "unexpected RH850_CCRH flag state in {} {name} build.rs",
                    template.as_str()
                );
            }
        }

        // c-ffi for QEMU and std targets should omit BSP assembly helper & Command import
        for (name, triple, board) in [
            (
                "cffi-tc3-qemu",
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Qemu,
            ),
            (
                "cffi-tc3-std",
                "tricore-tc162-unknown-rustauto-eabi",
                BoardMode::Silicon,
            ),
        ] {
            let dest = root.join(name);
            scaffold_project(&CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(triple.to_string()),
                template: TemplateKind::CFfi,
                board: Some(board),
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::none(),
                vendor_crates: false,
                force: false,
            })
            .unwrap();
            let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
            assert!(
                !build_rs.contains("fn locate_llvm_mc"),
                "unexpected locate_llvm_mc in {name}/build.rs"
            );
            assert!(
                !build_rs.contains("use std::process::Command;"),
                "unexpected unused Command import in {name}/build.rs"
            );
        }
    }

    #[test]
    fn validate_resolved_assets_handles_bsp_root_edge_cases() {
        let base = ResolvedAssets {
            prefix_dir: PathBuf::from("/opt/rustauto"),
            bsp_dir: PathBuf::from("bsp"),
            cmake_dir: PathBuf::from("/opt/rustauto/share/rustauto/cmake"),
            crates_dir: PathBuf::from("/opt/rustauto/share/rustauto/crates"),
        };

        // Single-component relative bsp_dir ("bsp") has empty parent "" -> falls back cleanly to "."
        validate_resolved_assets(&base).unwrap();
        let target = lookup_target("rh850-g4mh-unknown-none-eabi").unwrap();
        let build_rs =
            templates::render_bsp_build_rs(target, target.default_cpu, BoardMode::Silicon, &base);
        assert!(build_rs.contains("let bsp_root = \".\";"), "{build_rs}");
        assert!(
            build_rs.contains("let bsp_common = \"bsp/common\";"),
            "{build_rs}"
        );

        // Empty bsp_dir fails with a clear error
        let empty_bsp = ResolvedAssets {
            bsp_dir: PathBuf::new(),
            ..base.clone()
        };
        let err_empty = validate_resolved_assets(&empty_bsp).unwrap_err();
        assert!(
            err_empty.contains("bsp_dir") && err_empty.contains("empty"),
            "err={err_empty}"
        );

        // Root path "/" has no parent directory -> fails with a clear error
        let root_bsp = ResolvedAssets {
            bsp_dir: PathBuf::from("/"),
            ..base.clone()
        };
        let err_root = validate_resolved_assets(&root_bsp).unwrap_err();
        assert!(
            err_root.contains("bsp_dir") && err_root.contains("parent"),
            "err={err_root}"
        );

        // Control character in bsp_root is rejected
        let ctrl_bsp = ResolvedAssets {
            bsp_dir: PathBuf::from("/tmp/bad\nroot/bsp"),
            ..base
        };
        let err_ctrl = validate_resolved_assets(&ctrl_bsp).unwrap_err();
        assert!(err_ctrl.contains("control character"), "err={err_ctrl}");
    }

    #[test]
    fn generated_c_ffi_build_rs_passes_clippy_lints() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "c_ffi_build_rs_clippy")
                .unwrap();
        let root = root_guard.path();
        let prefix = make_mock_prefix(root);
        let repo_root =
            fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
        let rustauto_cc_path = repo_root.join("crates/rustauto-cc");

        let clippy_available = std::process::Command::new("cargo")
            .args(["clippy", "--version"])
            .output()
            .is_ok_and(|o| o.status.success());

        for (name, triple, board) in [
            (
                "cffi-rh850-silicon",
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "cffi-tc3-qemu",
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Qemu,
            ),
        ] {
            let dest = root.join(name);
            scaffold_project(&CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(triple.to_string()),
                template: TemplateKind::CFfi,
                board: Some(board),
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::none(),
                vendor_crates: false,
                force: false,
            })
            .unwrap();

            let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
            let check_dir = root.join(format!("check_{name}"));
            fs::create_dir_all(check_dir.join("src")).unwrap();
            fs::write(
                check_dir.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"check_{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nrustauto-cc = {{ path = \"{}\" }}\n\n[lints.clippy]\npanic = \"deny\"\nunwrap_used = \"deny\"\nexpect_used = \"deny\"\nindexing_slicing = \"deny\"\nundocumented_unsafe_blocks = \"deny\"\n",
                    name.replace('-', "_"),
                    templates::escape_quoted(&rustauto_cc_path.to_string_lossy())
                ),
            )
            .unwrap();
            fs::write(check_dir.join("src/main.rs"), &build_rs).unwrap();

            let args: &[&str] = if clippy_available {
                &["clippy", "--offline", "--", "-D", "warnings"]
            } else {
                &["check", "--offline"]
            };
            let out = std::process::Command::new("cargo")
                .current_dir(&check_dir)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "cargo {} failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
                args[0],
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn generated_bsp_build_rs_resolves_real_bsp_includes_and_discovers_llvm_mc() {
        use std::os::unix::fs::PermissionsExt;

        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_build_rs_exec")
                .unwrap();
        let root = root_guard.path();
        let repo_root =
            fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
        let assets = ResolvedAssets {
            prefix_dir: root.join("unused_prefix"),
            bsp_dir: repo_root.join("bsp"),
            cmake_dir: repo_root.join("cmake"),
            crates_dir: repo_root.join("crates"),
        };

        // Create a mock llvm-mc that verifies every `.include "..."` in the startup
        // assembly file resolves under one of the `-I` directories passed on its CLI.
        let mock_tc = root.join("mock_tc");
        let mock_tc_bin = mock_tc.join("bin");
        fs::create_dir_all(&mock_tc_bin).unwrap();
        let mock_script = r#"#!/usr/bin/env bash
set -euo pipefail
includes=()
out_file=""
src_file=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -I)
      includes+=("$2")
      shift 2
      ;;
    -o)
      out_file="$2"
      shift 2
      ;;
    -*)
      shift
      ;;
    *)
      src_file="$1"
      shift
      ;;
  esac
done
if [[ -z "${src_file}" || -z "${out_file}" ]]; then
  echo "missing src or out" >&2
  exit 2
fi
while IFS= read -r line; do
  if [[ "$line" =~ \.include[[:space:]]+\"([^\"]+)\" ]]; then
    inc="${BASH_REMATCH[1]}"
    found=0
    for dir in "${includes[@]}"; do
      if [[ -f "${dir}/${inc}" ]]; then
        found=1
        break
      fi
    done
    if [[ "$found" -ne 1 ]]; then
      echo "unresolved .include \"${inc}\" from ${src_file} (search paths: ${includes[*]})" >&2
      exit 3
    fi
  fi
done < "${src_file}"
printf 'MOCK_OBJ:%s\n' "${includes[*]}" > "${out_file}"
"#;
        let mock_tc_llvm_mc = mock_tc_bin.join("llvm-mc");
        fs::write(&mock_tc_llvm_mc, mock_script).unwrap();
        fs::set_permissions(&mock_tc_llvm_mc, fs::Permissions::from_mode(0o755)).unwrap();

        // Also place a mock llvm-mc next to a fake rustc to verify RUSTC-parent discovery.
        let mock_rustc_bin = root.join("mock_rustc_bin");
        fs::create_dir_all(&mock_rustc_bin).unwrap();
        let mock_rustc = mock_rustc_bin.join("rustc");
        fs::write(&mock_rustc, "#!/usr/bin/env bash\nexit 0\n").unwrap();
        fs::set_permissions(&mock_rustc, fs::Permissions::from_mode(0o755)).unwrap();
        let mock_rustc_llvm_mc = mock_rustc_bin.join("llvm-mc");
        fs::write(&mock_rustc_llvm_mc, mock_script).unwrap();
        fs::set_permissions(&mock_rustc_llvm_mc, fs::Permissions::from_mode(0o755)).unwrap();

        let real_llvm_mc = [
            repo_root.join("build/toolchain/bin/llvm-mc"),
            repo_root.join("build/llvm-rustc/bin/llvm-mc"),
        ]
        .into_iter()
        .find(|p| p.is_file());

        let cases = [
            (
                "rh850_silicon",
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "rh850_ram_hil",
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::RamHil,
            ),
            (
                "tc3_silicon",
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "tc4_silicon",
                "tricore-tc18-unknown-none-eabi",
                BoardMode::Silicon,
            ),
            (
                "tc4_ram_hil",
                "tricore-tc18-unknown-none-eabi",
                BoardMode::RamHil,
            ),
        ];

        for (name, triple, board) in cases {
            let target = lookup_target(triple).unwrap();
            let build_rs =
                templates::render_bsp_build_rs(target, target.default_cpu, board, &assets);
            let src_path = root.join(format!("{name}_build.rs"));
            let bin_path = root.join(format!("{name}_build"));
            fs::write(&src_path, &build_rs).unwrap();

            let compile = std::process::Command::new("rustc")
                .args(["--edition=2024", "-o"])
                .arg(&bin_path)
                .arg(&src_path)
                .output()
                .unwrap();
            assert!(
                compile.status.success(),
                "rustc failed for {name}:\n{}",
                String::from_utf8_lossy(&compile.stderr)
            );

            // 1. Run via RUSTAUTO_TOOLCHAIN_DIR discovery
            let out_dir_tc = root.join(format!("out_tc_{name}"));
            fs::create_dir_all(&out_dir_tc).unwrap();
            let run_tc = std::process::Command::new(&bin_path)
                .env_remove("LLVM_MC")
                .env_remove("RUSTC")
                .env("RUSTAUTO_TOOLCHAIN_DIR", &mock_tc)
                .env("OUT_DIR", &out_dir_tc)
                .output()
                .unwrap();
            assert!(
                run_tc.status.success(),
                "build.rs failed via RUSTAUTO_TOOLCHAIN_DIR for {name}:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&run_tc.stdout),
                String::from_utf8_lossy(&run_tc.stderr)
            );
            let obj_tc = fs::read_to_string(out_dir_tc.join("start_bsp.o")).unwrap();
            assert!(
                obj_tc.contains(&repo_root.to_string_lossy().into_owned()),
                "expected bsp_root in mock llvm-mc args for {name}: {obj_tc}"
            );
            assert!(
                obj_tc.contains(&repo_root.join("bsp/common").to_string_lossy().into_owned()),
                "expected bsp_common in mock llvm-mc args for {name}: {obj_tc}"
            );

            // 2. Run via RUSTC-parent discovery
            let out_dir_rustc = root.join(format!("out_rustc_{name}"));
            fs::create_dir_all(&out_dir_rustc).unwrap();
            let run_rustc = std::process::Command::new(&bin_path)
                .env_remove("LLVM_MC")
                .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
                .env("RUSTC", &mock_rustc)
                .env("OUT_DIR", &out_dir_rustc)
                .output()
                .unwrap();
            assert!(
                run_rustc.status.success(),
                "build.rs failed via RUSTC-parent for {name}:\nstderr:\n{}",
                String::from_utf8_lossy(&run_rustc.stderr)
            );

            // 3. When a staged RustAuto llvm-mc is present, verify real startup assembly
            if let Some(ref llvm_mc) = real_llvm_mc {
                let out_dir_real = root.join(format!("out_real_{name}"));
                fs::create_dir_all(&out_dir_real).unwrap();
                let run_real = std::process::Command::new(&bin_path)
                    .env("LLVM_MC", llvm_mc)
                    .env("OUT_DIR", &out_dir_real)
                    .output()
                    .unwrap();
                assert!(
                    run_real.status.success(),
                    "real llvm-mc assembly failed for {name}:\nstderr:\n{}",
                    String::from_utf8_lossy(&run_real.stderr)
                );
                assert!(
                    fs::metadata(out_dir_real.join("start_bsp.o"))
                        .unwrap()
                        .len()
                        > 0
                );
            }
        }
    }

    #[test]
    fn silicon_tricore_scaffolds_align_bmhd_stad_with_pflash_start_origin() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "silicon_stad_origin")
                .unwrap();
        let root = root_guard.path();
        let prefix = make_mock_prefix(root);
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // Populate fake prefix with the real generated TC3xx and TC4xx Flash linker scripts.
        let bsp_share = prefix.join("share/rustauto/bsp");
        fs::copy(
            repo_root.join("bsp/tricore-tc3xx/memory.x"),
            bsp_share.join("tricore-tc3xx/memory.x"),
        )
        .unwrap();
        fs::copy(
            repo_root.join("bsp/tricore-tc4xx/memory.x"),
            bsp_share.join("tricore-tc4xx/memory.x"),
        )
        .unwrap();

        for (name, target, bsp_subdir, flash_region) in [
            (
                "tc3-silicon",
                "tricore-tc162-unknown-none-eabi",
                "tricore-tc3xx",
                "PFLASH0",
            ),
            (
                "tc4-silicon",
                "tricore-tc18-unknown-none-eabi",
                "tricore-tc4xx",
                "PFLASH00",
            ),
        ] {
            let proj_dir = root.join(name);
            scaffold_project(&CliConfig {
                project_dir: proj_dir.clone(),
                package_name: None,
                target: Some(target.to_string()),
                template: TemplateKind::NoStd,
                board: Some(BoardMode::Silicon),
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::none(),
                vendor_crates: false,
                force: false,
            })
            .unwrap();

            let main_rs = fs::read_to_string(proj_dir.join("src/main.rs")).unwrap();
            assert!(
                main_rs.contains("0x8000_0000"),
                "{name}: expected STAD = 0x8000_0000 in main.rs"
            );

            let cargo_cfg = fs::read_to_string(proj_dir.join(".cargo/config.toml")).unwrap();
            let expected_ld_suffix = format!("bsp/{bsp_subdir}/memory.x");
            assert!(
                cargo_cfg.contains(&expected_ld_suffix),
                "{name}: .cargo/config.toml missing {expected_ld_suffix}:\n{cargo_cfg}"
            );

            let memory_x = fs::read_to_string(bsp_share.join(bsp_subdir).join("memory.x")).unwrap();
            let start_marker = format!(".text._start ORIGIN({flash_region}) : ALIGN(4)");
            let start_pos = memory_x
                .find(&start_marker)
                .unwrap_or_else(|| panic!("{name}: missing `{start_marker}` in memory.x"));
            let trap_pos = memory_x
                .find(".traptab_tc0 : ALIGN(256)")
                .unwrap_or_else(|| panic!("{name}: missing `.traptab_tc0` in memory.x"));
            assert!(
                start_pos < trap_pos,
                "{name}: .text._start must precede .traptab_tc0 in memory.x"
            );
        }
    }
    #[test]
    fn debugger_profile_and_all_renderers_cover_full_target_cpu_board_abi_matrix() {
        let _tmp = PrivateTempDir::new("dbg_profile_matrix").unwrap();
        let prefix = make_mock_prefix(_tmp.path());
        let assets = discover_assets(Some(&prefix)).unwrap();
        for target in TARGET_CATALOG {
            let valid_boards: &[BoardMode] = match target.arch {
                Architecture::TriCore => &[BoardMode::Qemu, BoardMode::Silicon, BoardMode::RamHil],
                Architecture::Rh850 => &[BoardMode::Silicon, BoardMode::RamHil],
            };
            let valid_templates: &[TemplateKind] = if target.os == "rustauto" {
                &[
                    TemplateKind::Std,
                    TemplateKind::CFfi,
                    TemplateKind::CmakeCpp,
                ]
            } else {
                &[
                    TemplateKind::NoStd,
                    TemplateKind::CFfi,
                    TemplateKind::CmakeCpp,
                ]
            };

            for &cpu in target.allowed_cpus {
                let (expected_device, expected_ude_core, expected_winidea_core) = match cpu {
                    "tc27x" => ("TC277TP", "Core0", "CPU0"),
                    "tc37x" => ("TC377TP", "Core0", "CPU0"),
                    "tc39x" => ("TC397XP", "Core0", "CPU0"),
                    "tc49x" => ("TC499XE", "Core0", "CPU0"),
                    "tc4dx" => ("TC4D9XP", "Core0", "CPU0"),
                    "rh850g3m" | "rh850g3kh" => ("R7F701587", "PE1", "PE1"),
                    "rh850g4mh" | "rh850g4mh-fxu" => ("R7F702544", "PE0", "PE0"),
                    other => panic!("unexpected catalog CPU '{other}' for {}", target.triple),
                };

                for &board in valid_boards {
                    let expected_mode = match board {
                        BoardMode::Silicon => "flash",
                        BoardMode::Qemu | BoardMode::Iss | BoardMode::RamHil => "ram",
                    };
                    let expected_port = if board == BoardMode::Qemu { 1234 } else { 2331 };

                    let bsp = templates::select_bsp(target, cpu, board);
                    assert_eq!(
                        bsp.t32_cpu, expected_device,
                        "select_bsp t32_cpu mismatch for {} / {} / {:?}",
                        target.triple, cpu, board
                    );
                    assert_eq!(bsp.gdb_port, expected_port);

                    for &template in valid_templates {
                        let expected_entry =
                            if target.os == "rustauto" || template == TemplateKind::CmakeCpp {
                                "main"
                            } else if target.abi == "ccrh" {
                                "_rust_main"
                            } else {
                                "rust_main"
                            };

                        let profile =
                            templates::DebuggerProfile::resolve(target, cpu, template, board);
                        assert_eq!(profile.device_name, expected_device);
                        assert_eq!(profile.ude_core, expected_ude_core);
                        assert_eq!(profile.winidea_core, expected_winidea_core);
                        assert_eq!(profile.t32_default_mode, expected_mode);
                        assert_eq!(profile.entry_symbol, expected_entry);
                        assert_eq!(profile.gdb_port, expected_port);

                        let cmm = templates::render_debug_cmm("app", target, cpu, template, board);
                        assert!(
                            cmm.contains("ENTRY &elf &cpu &mode"),
                            "missing ENTRY override in debug.cmm for {} / {}",
                            target.triple,
                            cpu
                        );
                        assert!(
                            cmm.contains(&format!("&cpu=\"{expected_device}\"")),
                            "wrong &cpu in debug.cmm for {} / {}: {cmm}",
                            target.triple,
                            cpu
                        );
                        assert!(
                            cmm.contains(&format!("&mode=\"{expected_mode}\"")),
                            "wrong &mode in debug.cmm for {} / {:?}: {cmm}",
                            target.triple,
                            board
                        );
                        assert!(
                            cmm.contains(&format!("IF sYmbol.EXIST({expected_entry})"))
                                && cmm.contains(&format!("Break.Set {expected_entry} /Program")),
                            "wrong entry breakpoint in debug.cmm for {} / {:?}: {cmm}",
                            target.triple,
                            template
                        );

                        let wsx = templates::render_pls_ude_wsx(
                            "app", target, cpu, template, board, &assets,
                        );
                        assert!(wsx.contains(&format!("<Device>{expected_device}</Device>")));
                        assert!(wsx.contains(&format!("<Core>{expected_ude_core}</Core>")));
                        assert!(wsx.contains(&format!(
                            "<Breakpoint Symbol=\"{expected_entry}\" Enabled=\"true\" />"
                        )));

                        let xjrf = templates::render_winidea_xjrf(
                            "app", target, cpu, template, board, &assets,
                        );
                        assert!(xjrf.contains(&format!("<Device>{expected_device}</Device>")));
                        assert!(xjrf.contains(&format!("<SubCPU>{expected_device}</SubCPU>")));
                        assert!(xjrf.contains(&format!("<Core>{expected_winidea_core}</Core>")));
                        assert!(xjrf.contains(&format!(
                            "<Breakpoint Symbol=\"{expected_entry}\" Enabled=\"true\" />"
                        )));

                        let launch = templates::render_vscode_launch(
                            "app", target, cpu, template, board, &assets,
                        );
                        assert!(launch.contains(&format!("\"text\": \"break {expected_entry}\"")));
                        assert!(launch.contains(&format!(
                            "\"miDebuggerServerAddress\": \"localhost:{expected_port}\""
                        )));

                        let gdb =
                            templates::render_gdbinit("app", target, template, board, &assets);
                        assert!(gdb.contains(&format!("break {expected_entry}\n")));
                        assert!(gdb.contains(&format!("target remote localhost:{expected_port}")));
                    }
                }
            }
        }
    }

    #[test]
    fn scaffolds_tc39x_silicon_and_rh850_ccrh_end_to_end_debugger_configs() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "debugger_metadata_e2e")
                .unwrap();
        let root = root_guard.path();
        let prefix = make_mock_prefix(root);

        // Scenario 1: TriCore TC39x silicon Flash project
        let tc39x_dir = root.join("tc39x-ecu");
        scaffold_project(&CliConfig {
            project_dir: tc39x_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: Some("tc39x".to_string()),
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();

        let tc_cmm = fs::read_to_string(tc39x_dir.join("debug.cmm")).unwrap();
        assert!(tc_cmm.contains("&cpu=\"TC397XP\""));
        assert!(tc_cmm.contains("&mode=\"flash\""));
        assert!(tc_cmm.contains("FLASH.ReProgram ALL /Erase"));
        assert!(tc_cmm.contains("Break.Set rust_main /Program"));

        let tc_wsx = fs::read_to_string(tc39x_dir.join("debug.wsx")).unwrap();
        assert!(tc_wsx.contains("<Device>TC397XP</Device>"));
        assert!(tc_wsx.contains("Symbol=\"rust_main\""));

        let tc_xjrf = fs::read_to_string(tc39x_dir.join("debug.xjrf")).unwrap();
        assert!(tc_xjrf.contains("<Device>TC397XP</Device>"));
        assert!(tc_xjrf.contains("Symbol=\"rust_main\""));

        // Scenario 2: RH850 G3M and G4MH CC-RH projects across all five debuggers
        for (dir_name, triple, expected_device) in [
            ("rh850-g3m-ccrh", "rh850-g3m-unknown-none-ccrh", "R7F701587"),
            (
                "rh850-g4mh-ccrh",
                "rh850-g4mh-unknown-none-ccrh",
                "R7F702544",
            ),
        ] {
            let dest = root.join(dir_name);
            scaffold_project(&CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(triple.to_string()),
                template: TemplateKind::NoStd,
                board: None,
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            })
            .unwrap();

            let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
            assert!(launch.contains("\"text\": \"break _rust_main\""));
            assert!(!launch.contains("\"text\": \"break rust_main\""));

            let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
            assert!(cmm.contains(&format!("&cpu=\"{expected_device}\"")));
            assert!(cmm.contains("&mode=\"flash\""));
            assert!(cmm.contains("IF sYmbol.EXIST(_rust_main)"));
            assert!(cmm.contains("Break.Set _rust_main /Program"));
            assert!(!cmm.contains("Break.Set rust_main /Program"));

            let gdb = fs::read_to_string(dest.join(".gdbinit")).unwrap();
            assert!(gdb.contains("break _rust_main\n"));
            assert!(!gdb.contains("break rust_main\n"));

            let wsx = fs::read_to_string(dest.join("debug.wsx")).unwrap();
            assert!(wsx.contains(&format!("<Device>{expected_device}</Device>")));
            assert!(wsx.contains("Symbol=\"_rust_main\""));
            assert!(!wsx.contains("Symbol=\"rust_main\""));

            let xjrf = fs::read_to_string(dest.join("debug.xjrf")).unwrap();
            assert!(xjrf.contains(&format!("<Device>{expected_device}</Device>")));
            assert!(xjrf.contains("Symbol=\"_rust_main\""));
            assert!(!xjrf.contains("Symbol=\"rust_main\""));
        }
    }
    #[test]
    fn scaffold_templates_wire_rustauto_image_in_cmake_and_vscode_tasks() {
        let root_guard =
            PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rustauto-new-flash-image")
                .unwrap();
        let root = root_guard.path();
        let prefix = make_mock_prefix(root);

        let cmake_dir = root.join("ecu-cmake");
        scaffold_project(&CliConfig {
            project_dir: cmake_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::CmakeCpp,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let cmake_lists = fs::read_to_string(cmake_dir.join("CMakeLists.txt")).unwrap();
        assert!(
            cmake_lists.contains("option(RUSTAUTO_ENABLE_FLASH_IMAGES"),
            "{cmake_lists}"
        );
        assert!(
            cmake_lists.contains("rustauto_add_flash_images(ecu-cmake"),
            "{cmake_lists}"
        );
        let cmake_tasks = fs::read_to_string(cmake_dir.join(".vscode/tasks.json")).unwrap();
        assert!(
            cmake_tasks.contains("RustAuto: Export Flash Images (Debug)"),
            "{cmake_tasks}"
        );
        assert!(
            cmake_tasks.contains("RustAuto: Export Flash Images (Release)"),
            "{cmake_tasks}"
        );
        assert!(cmake_tasks.contains("rustauto-image"), "{cmake_tasks}");

        let rust_dir = root.join("ecu-nostd");
        scaffold_project(&CliConfig {
            project_dir: rust_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let rust_tasks = fs::read_to_string(rust_dir.join(".vscode/tasks.json")).unwrap();
        assert!(
            rust_tasks.contains("RustAuto: Export Flash Images (Debug)"),
            "{rust_tasks}"
        );
        assert!(
            rust_tasks.contains("RustAuto: Export Flash Images (Release)"),
            "{rust_tasks}"
        );
        assert!(rust_tasks.contains("rustauto-image"), "{rust_tasks}");
    }

    #[test]
    fn test_scaffold_autosar_swc_tricore_and_rh850() {
        let _tmp = PrivateTempDir::new("autosar_swc").unwrap();
        let root = _tmp.path();
        let prefix = make_mock_prefix(root);

        assert_eq!(
            TemplateKind::parse("autosar-swc").unwrap(),
            TemplateKind::AutosarSwc
        );
        assert_eq!(TemplateKind::AutosarSwc.as_str(), "autosar-swc");
        assert!(TemplateKind::AutosarSwc.is_cmake());

        // 1. TriCore AUTOSAR SW-C scaffold
        let tc_dir = root.join("ecu-tc37");
        let tc_summary = scaffold_project(&CliConfig {
            project_dir: tc_dir.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::AutosarSwc,
            board: None,
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert_eq!(tc_summary.template, TemplateKind::AutosarSwc);
        assert_eq!(tc_summary.board, BoardMode::Qemu);

        for rel in [
            "CMakeLists.txt",
            "CMakePresets.json",
            "include/Compiler_Cfg.h",
            "include/MemMap.h",
            "include/bsw_stub.h",
            "src/bsw_stub.c",
            "src/main.c",
            "rust_swc/Cargo.toml",
            "rust_swc/rust-toolchain.toml",
            "rust_swc/cbindgen.toml",
            "rust_swc/src/lib.rs",
            ".clangd",
            ".clang-tidy",
            ".vscode/settings.json",
            ".vscode/tasks.json",
            ".vscode/launch.json",
            ".gitignore",
        ] {
            assert!(
                tc_dir.join(rel).is_file(),
                "missing expected autosar-swc file '{rel}'"
            );
        }

        let presets = fs::read_to_string(tc_dir.join("CMakePresets.json")).unwrap();
        assert!(
            presets.contains("\"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\""),
            "{presets}"
        );
        assert!(presets.contains("tricore-rustauto.cmake"), "{presets}");

        let memmap = fs::read_to_string(tc_dir.join("include/MemMap.h")).unwrap();
        assert!(
            memmap.contains("#pragma section code \".text.bsw_code\""),
            "{memmap}"
        );
        assert!(
            memmap.contains("#pragma section text .text.bsw_code"),
            "{memmap}"
        );

        let bsw_c = fs::read_to_string(tc_dir.join("src/bsw_stub.c")).unwrap();
        assert!(bsw_c.contains("#define BSW_START_SEC_CODE"), "{bsw_c}");
        assert!(bsw_c.contains("#include \"MemMap.h\""), "{bsw_c}");

        let vscode = fs::read_to_string(tc_dir.join(".vscode/settings.json")).unwrap();
        assert!(vscode.contains("rust_swc/Cargo.toml"), "{vscode}");

        let gitignore = fs::read_to_string(tc_dir.join(".gitignore")).unwrap();
        assert!(gitignore.contains("/rust_swc/target"), "{gitignore}");

        // 2. RH850 CC-RH AUTOSAR SW-C scaffold
        let rh_dir = root.join("ecu-rh850");
        let rh_summary = scaffold_project(&CliConfig {
            project_dir: rh_dir.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-none-ccrh".to_string()),
            template: TemplateKind::AutosarSwc,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert_eq!(rh_summary.template, TemplateKind::AutosarSwc);
        assert_eq!(rh_summary.board, BoardMode::Silicon);

        let rh_presets = fs::read_to_string(rh_dir.join("CMakePresets.json")).unwrap();
        assert!(rh_presets.contains("rh850-rustauto.cmake"), "{rh_presets}");
        assert!(
            rh_presets.contains("\"RUSTAUTO_ABI\": \"ccrh\""),
            "{rh_presets}"
        );
        assert!(
            rh_presets.contains("\"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\""),
            "{rh_presets}"
        );
        // Must not generate top-level Cargo.toml or rustauto-bmhd for CMake template
        assert!(!rh_dir.join("Cargo.toml").exists());
    }

    #[test]
    fn scaffolds_rh850_iss_with_csplus_and_e2studio_templates_and_runner() {
        let _tmp = PrivateTempDir::new("rh850_iss_csplus_e2studio").unwrap();
        let root = _tmp.path();
        let prefix = make_mock_prefix(root);

        // 1. CLI parsing + scaffolding for RH850 --board iss --debuggers csplus,e2studio
        let dest = root.join("rh850-iss-app");
        let CliAction::Run(mut cfg) = parse_cli_args(&svec(&[
            "rustauto-new",
            dest.to_str().unwrap(),
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--board",
            "iss",
            "--debuggers",
            "csplus,e2studio",
        ]))
        .unwrap() else {
            panic!("expected Run action");
        };
        cfg.prefix = Some(prefix.clone());
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.board, BoardMode::Iss);
        assert!(summary.debuggers.csplus);
        assert!(summary.debuggers.e2studio);
        assert!(!summary.debuggers.trace32);
        assert!(!summary.debuggers.gdb);

        // Cargo runner wired for Renesas ISS
        let cargo_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
        assert!(
            cargo_cfg
                .contains("runner = \"rustauto-runner --backend renesas-iss --cpu rh850g4mh\""),
            "{cargo_cfg}"
        );

        // CS+ project + Python debug script
        assert!(!dest.join("debug.cmm").exists());
        assert!(!dest.join(".gdbinit").exists());
        let mtpj = fs::read_to_string(dest.join("debug_csplus.mtpj")).unwrap();
        assert!(mtpj.contains("<Device>R7F702544</Device>"), "{mtpj}");
        assert!(
            mtpj.contains("<DebugTool>RH850 Simulator (ISS)</DebugTool>"),
            "{mtpj}"
        );
        assert!(mtpj.contains("Symbol=\"rust_main\""), "{mtpj}");
        assert!(mtpj.contains("Symbol=\"_halt\""), "{mtpj}");

        let csplus_py = fs::read_to_string(dest.join("debug_csplus.py")).unwrap();
        assert!(
            csplus_py.contains("DEVICE_ID = \"R7F702544\""),
            "{csplus_py}"
        );
        assert!(
            csplus_py.contains("DEBUG_TOOL = \"Simulator\""),
            "{csplus_py}"
        );
        assert!(
            csplus_py.contains("ENTRY_SYMBOL = \"rust_main\""),
            "{csplus_py}"
        );
        assert!(csplus_py.contains("HALT_SYMBOL = \"_halt\""), "{csplus_py}");

        // e2 studio launch configuration
        let launch = fs::read_to_string(dest.join("debug-e2studio.launch")).unwrap();
        assert!(launch.contains("value=\"R7F702544\""), "{launch}");
        assert!(launch.contains("value=\"SIMULATOR\""), "{launch}");
        assert!(launch.contains("value=\"rust_main\""), "{launch}");
        assert!(launch.contains("break _halt"), "{launch}");

        // Next steps include `cargo run` and CS+/e2 studio descriptions
        let next = render_next_steps(&summary);
        assert!(next.contains("cargo run"), "{next}");
        assert!(next.contains("debug_csplus.mtpj"), "{next}");
        assert!(next.contains("debug-e2studio.launch"), "{next}");

        // 2. RH850 std template uses `main` entry symbol and G3M uses R7F701587
        let std_dest = root.join("rh850-std-iss");
        scaffold_project(&CliConfig {
            project_dir: std_dest.clone(),
            package_name: None,
            target: Some("rh850-g4mh-unknown-rustauto-eabi".to_string()),
            template: TemplateKind::Std,
            board: Some(BoardMode::Iss),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::parse("cs+,e2").unwrap(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let std_launch = fs::read_to_string(std_dest.join("debug-e2studio.launch")).unwrap();
        assert!(std_launch.contains("value=\"main\""), "{std_launch}");
        assert!(std_launch.contains("break _halt"), "{std_launch}");

        let g3m_dest = root.join("rh850-g3m-silicon");
        scaffold_project(&CliConfig {
            project_dir: g3m_dest.clone(),
            package_name: None,
            target: Some("rh850-g3m-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::parse("csplus,e2studio").unwrap(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let g3m_mtpj = fs::read_to_string(g3m_dest.join("debug_csplus.mtpj")).unwrap();
        assert!(
            g3m_mtpj.contains("<Device>R7F701587</Device>"),
            "{g3m_mtpj}"
        );
        assert!(
            g3m_mtpj.contains("<DebugTool>RH850 E2 Emulator</DebugTool>"),
            "{g3m_mtpj}"
        );

        // 3. TriCore rejects --board iss and does not emit Renesas CS+/e2 studio files
        let tc_iss_err = scaffold_project(&CliConfig {
            project_dir: root.join("tc-iss-fail"),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Iss),
            cpu: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap_err();
        assert!(
            tc_iss_err.contains("only supported for RH850"),
            "{tc_iss_err}"
        );

        let tc_ok = root.join("tc-all-dbg");
        scaffold_project(&CliConfig {
            project_dir: tc_ok.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            prefix: Some(prefix),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        assert!(!tc_ok.join("debug_csplus.mtpj").exists());
        assert!(!tc_ok.join("debug_csplus.py").exists());
        assert!(!tc_ok.join("debug-e2studio.launch").exists());
    }

    #[test]
    fn scaffolds_svd_views_gdb_trap_decoders_and_vendor_sfr_views_across_all_cpu_profiles() {
        let _tmp = PrivateTempDir::new("svd_gdb_vendor").unwrap();
        let root = _tmp.path();
        let prefix = make_mock_prefix(root);

        let cases = [
            (
                "tc162",
                "tricore-tc162-unknown-none-eabi",
                BoardMode::Qemu,
                "bsp/tricore-tc3xx/tricore-tc3xx.svd",
                &["_default_trap_handler"][..],
                &["SCU", "WDT", "SRC", "STM0", "P00"][..],
                "MCDS",
                Some("set $rustauto_tc18 = 0"),
            ),
            (
                "tc18",
                "tricore-tc18-unknown-none-eabi",
                BoardMode::RamHil,
                "bsp/tricore-tc4xx/tricore-tc4xx.svd",
                &["_default_trap_handler", "_default_hv_trap_handler"][..],
                &["SCU", "WDT", "SRC", "CPU0_PROT", "P00"][..],
                "MCDS",
                Some("set $rustauto_tc18 = 1"),
            ),
            (
                "g3m",
                "rh850-g3m-unknown-none-eabi",
                BoardMode::Silicon,
                "bsp/rh850-u2x/rh850-u2x.svd",
                &["_default_exception_handler"][..],
                &["CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"][..],
                "Nexus",
                None,
            ),
            (
                "g4mh",
                "rh850-g4mh-unknown-none-eabi",
                BoardMode::Silicon,
                "bsp/rh850-u2x/rh850-u2x.svd",
                &["_default_exception_handler"][..],
                &["CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"][..],
                "Nexus",
                None,
            ),
        ];

        for (tag, triple, board, svd_suffix, trap_syms, sfrs, trace_iface, tc18_line) in cases {
            let dest = root.join(tag);
            scaffold_project(&CliConfig {
                project_dir: dest.clone(),
                package_name: Some(format!("ecu-{tag}")),
                target: Some(triple.to_string()),
                template: TemplateKind::NoStd,
                board: Some(board),
                cpu: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
            })
            .unwrap();

            // 1. .vscode/settings.json & launch.json SVD binding, trap breakpoints, and crash attach
            let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
            assert!(
                settings.contains(svd_suffix),
                "{tag}: settings.json missing SVD suffix {svd_suffix}:\n{settings}"
            );
            let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
            assert!(launch.contains("\"svdFile\": \"${config:rustauto.svdFile}\""));
            assert!(launch.contains("Crash Attach (No Reset)"));
            assert!(launch.contains("bsp/common/rustauto_gdb.py"));
            for sym in trap_syms {
                assert!(
                    launch.contains(&format!("break {sym}")),
                    "{tag}: launch.json missing trap breakpoint {sym}"
                );
            }

            // 2. .gdbinit defines rustauto-regs BEFORE python helper load (graceful fallback)
            let gdbinit = fs::read_to_string(dest.join(".gdbinit")).unwrap();
            let regs_pos = gdbinit
                .find("define rustauto-regs")
                .expect("missing rustauto-regs");
            let py_pos = gdbinit
                .find("bsp/common/rustauto_gdb.py")
                .expect("missing rustauto_gdb.py");
            assert!(
                regs_pos < py_pos,
                "{tag}: rustauto-regs must be defined before Python helper loading"
            );
            assert!(
                gdbinit.contains("exec(compile("),
                "{tag}: .gdbinit must load rustauto_gdb.py safely for paths with spaces"
            );
            for sym in trap_syms {
                assert!(
                    gdbinit.contains(&format!("break {sym}")),
                    "{tag}: .gdbinit missing trap breakpoint {sym}"
                );
            }
            if let Some(expected_tc18) = tc18_line {
                assert!(
                    gdbinit.contains(expected_tc18),
                    "{tag}: .gdbinit missing {expected_tc18}"
                );
            }

            // 3. PLS UDE (debug.wsx) and winIDEA (debug.xjrf) SFR, SVD, trap, and trace views
            let wsx = fs::read_to_string(dest.join("debug.wsx")).unwrap();
            let xjrf = fs::read_to_string(dest.join("debug.xjrf")).unwrap();
            assert!(
                wsx.contains("<UDEWorkspace"),
                "{tag}: invalid debug.wsx root"
            );
            assert!(
                wsx.contains("<SVDFile>"),
                "{tag}: debug.wsx missing SVDFile"
            );
            assert!(xjrf.contains("<Root"), "{tag}: invalid debug.xjrf root");
            assert!(
                xjrf.contains("<SVDFile>"),
                "{tag}: debug.xjrf missing SVDFile"
            );
            for (name, xml) in [("debug.wsx", &wsx), ("debug.xjrf", &xjrf)] {
                assert!(
                    xml.contains(svd_suffix),
                    "{tag}: {name} missing SVD reference {svd_suffix}"
                );
                assert!(
                    xml.contains(&format!("<Interface>{trace_iface}</Interface>")),
                    "{tag}: {name} missing trace interface {trace_iface}"
                );
                for sym in trap_syms {
                    assert!(
                        xml.contains(&format!("Symbol=\"{sym}\"")),
                        "{tag}: {name} missing trap breakpoint {sym}"
                    );
                }
                for periph in sfrs {
                    assert!(
                        xml.contains(&format!("Peripheral=\"{periph}\"")),
                        "{tag}: {name} missing SFR peripheral view {periph}"
                    );
                }
            }

            // 4. Lauterbach TRACE32 (debug.cmm) trap breakpoints, PER.view, and Trace.List
            let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
            assert!(
                cmm.contains("PER.view"),
                "{tag}: debug.cmm missing PER.view"
            );
            assert!(
                cmm.contains("Trace.List"),
                "{tag}: debug.cmm missing Trace.List"
            );
            for sym in trap_syms {
                assert!(
                    cmm.contains(&format!("Break.Set {sym} /Program")),
                    "{tag}: debug.cmm missing trap breakpoint {sym}"
                );
            }
        }
    }
}
