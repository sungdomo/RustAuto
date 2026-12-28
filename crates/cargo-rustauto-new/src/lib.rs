pub mod templates;

use rustauto_targets::Architecture;
use rustauto_targets::catalog::{CatalogTarget, TARGET_CATALOG, lookup_target};
use rustauto_targets::cli::{ArgParser, ArgToken, discover_repo_root};
use rustauto_targets::toolchain::{
    ToolchainDiscoveryContext, ToolchainSource, discover_toolchain_root_with_env, is_toolchain_root,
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
}

impl TemplateKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "nostd" => Ok(Self::NoStd),
            "std" => Ok(Self::Std),
            "c-ffi" => Ok(Self::CFfi),
            "cmake-cpp" => Ok(Self::CmakeCpp),
            other => Err(format!(
                "unsupported template '{other}' (expected one of: nostd, std, c-ffi, cmake-cpp)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoStd => "nostd",
            Self::Std => "std",
            Self::CFfi => "c-ffi",
            Self::CmakeCpp => "cmake-cpp",
        }
    }

    pub fn default_target(self) -> &'static str {
        match self {
            Self::Std => "tricore-tc162-unknown-rustauto-eabi",
            Self::NoStd | Self::CFfi | Self::CmakeCpp => "tricore-tc162-unknown-none-eabi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardMode {
    Qemu,
    Silicon,
    RamHil,
}

impl BoardMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "qemu" => Ok(Self::Qemu),
            "silicon" => Ok(Self::Silicon),
            "ram-hil" => Ok(Self::RamHil),
            other => Err(format!(
                "unsupported board mode '{other}' (expected one of: qemu, silicon, ram-hil)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qemu => "qemu",
            Self::Silicon => "silicon",
            Self::RamHil => "ram-hil",
        }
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
    pub rustup_toolchain: String,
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
      --template <KIND>           Starter template: nostd, std, c-ffi, cmake-cpp (default: nostd)
      --board <MODE>              Target board profile: qemu, silicon, ram-hil (default: qemu for TriCore, silicon for RH850)
      --cpu <CPU>                 Override CPU derivative (validated against target catalog)
      --name <NAME>               Override Cargo package / project name (default: <PATH> basename)
      --prefix <DIR>              RustAuto toolchain prefix containing share/rustauto/
      --toolchain-dir <DIR>       Alias for --prefix
      --rustup-toolchain <NAME>   Rustup toolchain name for rust-toolchain.toml and VS Code settings (default: rustauto)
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
    let mut rustup_toolchain = String::from("rustauto");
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
                name: "--rustup-toolchain",
                inline_value,
            } => {
                let val = parser.take_value("--rustup-toolchain", inline_value, Some("<name>"))?;
                rustup_toolchain = val.to_string();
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
        rustup_toolchain,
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
            "board mode 'qemu' is not supported for RH850 target '{}' (QEMU does not support RH850; use '--board silicon' or '--board ram-hil')",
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

pub fn discover_assets(explicit_prefix: Option<&Path>) -> ResolvedAssets {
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
) -> ResolvedAssets
where
    F: Fn(&str) -> Option<String>,
{
    let rustauto_home = get_env("RUSTAUTO_HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let tc_ctx = if rustauto_home.is_some() {
        ToolchainDiscoveryContext {
            home_dir: None,
            ..*ctx
        }
    } else {
        *ctx
    };
    if let Ok(resolved) = discover_toolchain_root_with_env(&tc_ctx, &get_env, |path, source| {
        matches!(
            source,
            ToolchainSource::CliFlag | ToolchainSource::EnvVar(_)
        ) || has_prefix_assets(path)
            || (source == ToolchainSource::RepoBuildToolchain && is_toolchain_root(path))
    }) {
        let abs = fs::canonicalize(&resolved.root).unwrap_or(resolved.root);
        if let Some(found) = assets_from_prefix(&abs) {
            return found;
        }
        if resolved.source == ToolchainSource::RepoBuildToolchain
            && let Some(cwd) = ctx.current_dir
            && let Ok(repo_root) = discover_repo_root(cwd)
            && let Some(found) =
                assets_from_repo_root(&repo_root, rustauto_home.as_deref(), ctx.home_dir)
        {
            return found;
        }
        let share = abs.join("share").join("rustauto");
        return ResolvedAssets {
            prefix_dir: abs,
            bsp_dir: share.join("bsp"),
            cmake_dir: share.join("cmake"),
            crates_dir: share.join("crates"),
        };
    }

    let env_home = get_env("HOME")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let effective_home = ctx.home_dir.or(env_home.as_deref());

    if let Some(ref rh) = rustauto_home {
        let rh_cur = rh.join("current");
        if let Some(found) = assets_from_prefix(&rh_cur) {
            return found;
        }
        if let Some(found) = assets_from_prefix(rh) {
            return found;
        }
    }

    if let Some(cwd) = ctx.current_dir
        && let Ok(repo_root) = discover_repo_root(cwd)
        && let Some(found) =
            assets_from_repo_root(&repo_root, rustauto_home.as_deref(), effective_home)
    {
        return found;
    }

    let home_prefix = default_home_prefix_from(rustauto_home.as_deref(), effective_home);
    let share = home_prefix.join("share").join("rustauto");
    ResolvedAssets {
        prefix_dir: home_prefix,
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

pub fn scaffold_project(cfg: &CliConfig) -> Result<ScaffoldSummary, String> {
    scaffold_project_with_env(cfg, |k| env::var_os(k))
}

fn scaffold_project_with_env<F>(cfg: &CliConfig, get_env: F) -> Result<ScaffoldSummary, String>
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
    validate_no_control_chars_str("--rustup-toolchain", &cfg.rustup_toolchain)?;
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
    let current_exe = env::current_exe().ok();
    let current_dir = env::current_dir().ok();
    let home_dir = get_env("HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let ctx = ToolchainDiscoveryContext {
        explicit: cfg.prefix.as_deref(),
        current_exe: current_exe.as_deref(),
        current_dir: current_dir.as_deref(),
        home_dir: home_dir.as_deref(),
    };
    let assets = discover_assets_with_env(&ctx, |k| get_env(k).and_then(|v| v.into_string().ok()));
    validate_resolved_assets(&assets)?;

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

    fs::create_dir_all(&cfg.project_dir).map_err(|e| {
        format!(
            "failed to create project directory '{}': {e}",
            cfg.project_dir.display()
        )
    })?;

    let mut written = Vec::new();
    let bsp = templates::select_bsp(target, board);
    let rust_toolchain_toml = templates::render_rust_toolchain_toml(&cfg.rustup_toolchain);

    match cfg.template {
        TemplateKind::NoStd => {
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_cargo_toml(&package_name, cfg.template, target, None),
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
                templates::render_nostd_main_rs(),
                &mut written,
            )?;
        }
        TemplateKind::Std => {
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_cargo_toml(&package_name, cfg.template, target, None),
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
                templates::render_std_main_rs(),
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
                templates::render_c_ffi_main_rs(target),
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
        }
    }

    write_project_file(
        &cfg.project_dir,
        ".vscode/settings.json",
        &templates::render_vscode_settings(target, cfg.template, &cfg.rustup_toolchain, &assets),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/launch.json",
        &templates::render_vscode_launch(&package_name, target, cpu, cfg.template, board),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        "debug.cmm",
        &templates::render_debug_cmm(&package_name, target, cfg.template, board),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".gdbinit",
        &templates::render_gdbinit(&package_name, target, cfg.template, board),
        &mut written,
    )?;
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

    match summary.template {
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi => {
            lines.push("  cargo build".to_string());
            if summary.board == BoardMode::Qemu {
                lines.push("  cargo run".to_string());
            } else {
                lines.push(format!(
                    "  # Flash or debug target/{}/debug/{} with debug.cmm (TRACE32) or .gdbinit (gdb-multiarch)",
                    summary.target_triple, summary.package_name
                ));
            }
        }
        TemplateKind::CmakeCpp => {
            let toolchain_file_name = match lookup_target(&summary.target_triple).map(|t| t.arch) {
                Some(Architecture::Rh850) => "rh850-rustauto.cmake",
                _ => "tricore-rustauto.cmake",
            };
            let toolchain_file = summary.cmake_dir.join(toolchain_file_name);
            lines.push(format!(
                "  cmake -S . -B build -DCMAKE_TOOLCHAIN_FILE=\"{}\" -DRUSTAUTO_TOOLCHAIN_DIR=\"{}\" -DRUSTAUTO_CPU={} -DCMAKE_BUILD_TYPE=Release",
                toolchain_file.display(),
                summary.prefix_dir.display(),
                summary.cpu,
            ));
            lines.push("  cmake --build build".to_string());
            if summary.board == BoardMode::Qemu {
                lines.push(format!(
                    "  rustauto-runner --cpu {} build/{}.elf",
                    summary.cpu, summary.package_name
                ));
            } else {
                lines.push(format!(
                    "  # Flash or debug build/{}.elf with debug.cmm (TRACE32) or .gdbinit (gdb-multiarch)",
                    summary.package_name
                ));
            }
        }
    }

    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "cargo_rustauto_new_test_{}_{}_{}",
            std::process::id(),
            id,
            tag
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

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
        let root = temp_dir("tc3xx_silicon");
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
            rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scaffolds_rh850_c_ffi_with_prefix_and_vendor_crates() {
        let root = temp_dir("rh850_c_ffi");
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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.board, BoardMode::Silicon);

        let cargo_toml = fs::read_to_string(dest_prefix.join("Cargo.toml")).unwrap();
        assert!(cargo_toml.contains("share/rustauto/crates/rustauto-cc"));
        assert!(!cargo_toml.contains("../../"));

        let clangd = fs::read_to_string(dest_prefix.join(".clangd")).unwrap();
        assert!(clangd.contains("--target=rh850-unknown-none-eabi"));
        assert!(clangd.contains("-mcpu=rh850g4mh"));

        // 2. Vendored rustauto-cc
        let dest_vendor = root.join("motor-ctrl-vendored");
        let cfg_vendor = CliConfig {
            project_dir: dest_vendor.clone(),
            vendor_crates: true,
            ..cfg
        };
        scaffold_project(&cfg_vendor).unwrap();
        let vendor_toml = fs::read_to_string(dest_vendor.join("Cargo.toml")).unwrap();
        assert!(vendor_toml.contains("path = \"vendor/rustauto-cc\""));
        assert!(!vendor_toml.contains("../../"));
        assert!(dest_vendor.join("vendor/rustauto-cc/Cargo.toml").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scaffolds_all_ten_targets_and_four_templates_with_zero_parent_relative_paths() {
        let root = temp_dir("matrix_all");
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
                    rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_non_empty_directory_without_force_and_allows_with_force() {
        let root = temp_dir("force_guard");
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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        let err = scaffold_project(&cfg).unwrap_err();
        assert!(err.contains("--force"), "err={err}");
        assert!(!dest.join("Cargo.toml").exists());

        cfg.force = true;
        scaffold_project(&cfg).unwrap();
        assert!(dest.join("Cargo.toml").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_mismatched_template_and_target_or_invalid_cpu() {
        let root = temp_dir("validation");
        let cfg = CliConfig {
            project_dir: root.join("bad-std"),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::Std,
            board: Some(BoardMode::Qemu),
            cpu: None,
            prefix: None,
            rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scaffolds_cmake_cpp_and_ram_hil_and_ccrh_configs() {
        let root = temp_dir("cmake_ram_ccrh");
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
            rustup_toolchain: "rustauto".to_string(),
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
        assert!(clangd.contains("--target=rh850-unknown-none-ccrh"));
        assert!(clangd.contains("-mcpu=rh850g4mh-fxu"));
        assert!(clangd.contains("-mabi=ccrh"));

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
            rustup_toolchain: "rustauto".to_string(),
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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg_std).unwrap();
        let std_cfg = fs::read_to_string(dest_std.join(".cargo/config.toml")).unwrap();
        assert!(std_cfg.contains("runner = \"rustauto-runner --cpu tc37x\""));
        assert!(!std_cfg.contains("-Tdefault.ld"));
        assert!(!std_cfg.contains("dead-reloc-in-nonalloc"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_control_characters_in_prefix_env_and_rustup_toolchain() {
        let root = temp_dir("control_char_rejection");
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
                rustup_toolchain: "rustauto".to_string(),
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
                rustup_toolchain: format!("rustauto{bad_suffix}"),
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
                rustup_toolchain: "rustauto".to_string(),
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
            rustup_toolchain: "rustauto".to_string(),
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
    ) -> ResolvedAssets {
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
        let root = temp_dir("discover_current");
        let fake_home = root.join("home");
        let legacy_root = fake_home.join(".local").join("rustauto");
        let current_root = legacy_root.join("current");

        // Populate both legacy ~/.local/rustauto and ~/.local/rustauto/current
        fs::create_dir_all(legacy_root.join("share/rustauto/cmake")).unwrap();
        fs::create_dir_all(current_root.join("share/rustauto/cmake")).unwrap();

        let found_home = discover_assets_with(None, &[], None, None, Some(&fake_home), None);
        assert_eq!(found_home.prefix_dir, current_root);

        // RUSTAUTO_HOME/current also takes precedence over legacy RUSTAUTO_HOME
        let custom_home = root.join("custom_rustauto_home");
        let custom_current = custom_home.join("current");
        fs::create_dir_all(custom_home.join("share/rustauto/cmake")).unwrap();
        fs::create_dir_all(custom_current.join("share/rustauto/cmake")).unwrap();

        let found_custom =
            discover_assets_with(None, &[], None, Some(&custom_home), Some(&fake_home), None);
        assert_eq!(found_custom.prefix_dir, custom_current);

        // Removing current falls back to legacy ~/.local/rustauto
        fs::remove_dir_all(&current_root).unwrap();
        let found_legacy = discover_assets_with(None, &[], None, None, Some(&fake_home), None);
        assert_eq!(found_legacy.prefix_dir, legacy_root);

        // When neither exists, fallback points to canonical .../current
        let empty_home = root.join("empty_home");
        let found_empty = discover_assets_with(None, &[], None, None, Some(&empty_home), None);
        assert_eq!(
            found_empty.prefix_dir,
            empty_home.join(".local/rustauto/current")
        );

        let _ = fs::remove_dir_all(&root);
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
        let root = temp_dir("spaces_and_quotes");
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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg).unwrap();

        let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains(r#"my prefix \"quoted\""#));
    }

    #[test]
    fn scaffolds_rust_toolchain_toml_for_all_templates() {
        let root = temp_dir("rust_toolchain_toml");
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
                rustup_toolchain: channel.to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_cpu_flag_in_tricore_qemu_runner_and_respects_cpu_override() {
        let root = temp_dir("tricore_qemu_cpu");
        let prefix = make_mock_prefix(&root);
        let assets = discover_assets(Some(&prefix));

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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        let summary = scaffold_project(&cfg).unwrap();
        assert_eq!(summary.board, BoardMode::Qemu);
        assert_eq!(summary.cpu, "tc4dx");
        let written_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
        assert!(written_cfg.contains("runner = \"rustauto-runner --cpu tc4dx\""));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rh850_defaults_to_silicon_omits_runner_and_rejects_qemu() {
        let root = temp_dir("rh850_board");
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
            rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_template_appropriate_next_steps() {
        let root = temp_dir("next_steps");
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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let tc_steps = render_next_steps(&tc_summary);
        assert!(tc_steps.contains(&format!("cd {}", tc_dest.display())));
        assert!(tc_steps.contains("cargo build"));
        assert!(tc_steps.contains("cargo run"));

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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let rh_steps = render_next_steps(&rh_summary);
        assert!(rh_steps.contains("cargo build"));
        assert!(!rh_steps.contains("cargo run"));
        assert!(rh_steps.contains("debug.cmm"));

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
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        })
        .unwrap();
        let cm_steps = render_next_steps(&cm_summary);
        assert!(cm_steps.contains("cmake -S . -B build"));
        assert!(cm_steps.contains("tricore-rustauto.cmake"));
        assert!(cm_steps.contains("-DRUSTAUTO_TOOLCHAIN_DIR="));
        assert!(cm_steps.contains("-DRUSTAUTO_CPU=tc49x"));
        assert!(cm_steps.contains("cmake --build build"));
        assert!(cm_steps.contains("rustauto-runner --cpu tc49x build/cpp_ecu.elf"));
    }

    #[test]
    fn discover_assets_follows_shared_toolchain_precedence() {
        let root = temp_dir("asset_precedence");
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
        });
        assert_eq!(a1.prefix_dir, fs::canonicalize(&env_dir).unwrap());

        // 2. RUSTAUTO_PREFIX beats RUSTAUTO_TOOLCHAIN.
        let a2 = discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_PREFIX" => Some(env_prefix.display().to_string()),
            "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
            _ => None,
        });
        assert_eq!(a2.prefix_dir, fs::canonicalize(&env_prefix).unwrap());

        // 3. RUSTAUTO_TOOLCHAIN beats ~/.local/rustauto/current.
        let a3 = discover_assets_with_env(&ctx, |k| match k {
            "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
            _ => None,
        });
        assert_eq!(a3.prefix_dir, fs::canonicalize(&env_tc).unwrap());

        // 4. ~/.local/rustauto/current beats ~/.local/rustauto.
        let a4 = discover_assets_with_env(&ctx, |_| None);
        assert_eq!(a4.prefix_dir, fs::canonicalize(&home_current).unwrap());

        // 5. ~/.local/rustauto is used when current is absent.
        fs::remove_dir_all(&home_current).unwrap();
        let a5 = discover_assets_with_env(&ctx, |_| None);
        assert_eq!(a5.prefix_dir, fs::canonicalize(&home_default).unwrap());

        let _ = fs::remove_dir_all(&root);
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
        let root = temp_dir("safety_validation");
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
                        rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn std_templates_do_not_add_nostd_safety_release_flags() {
        let root = temp_dir("std_unchanged");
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
                    rustup_toolchain: "rustauto".to_string(),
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

        let _ = fs::remove_dir_all(&root);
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
}
