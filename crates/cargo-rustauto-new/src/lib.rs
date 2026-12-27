pub mod templates;

use rustauto_targets::catalog::{CatalogTarget, TARGET_CATALOG, lookup_target};
use rustauto_targets::cli::{ArgParser, ArgToken};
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
    pub board: BoardMode,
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
      --board <MODE>              Target board profile: qemu, silicon, ram-hil (default: qemu)
      --cpu <CPU>                 Override CPU derivative (validated against target catalog)
      --name <NAME>               Override Cargo package / project name (default: <PATH> basename)
      --prefix <DIR>              RustAuto toolchain prefix containing share/rustauto/
      --toolchain-dir <DIR>       Alias for --prefix
      --rustup-toolchain <NAME>   Rustup toolchain name for VS Code settings (default: rustauto)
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
    let mut board = BoardMode::Qemu;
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
                board = BoardMode::parse(val)?;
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
            ArgToken::Flag {
                name: flag @ ("--prefix" | "--toolchain-dir"),
                inline_value,
            } => {
                let val = parser.take_value(flag, inline_value, Some("<dir>"))?;
                prefix = Some(PathBuf::from(val));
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

fn assets_from_prefix(prefix: &Path) -> Option<ResolvedAssets> {
    let share = prefix.join("share").join("rustauto");
    if share.join("bsp").is_dir() || share.join("crates").is_dir() || share.join("cmake").is_dir() {
        return Some(ResolvedAssets {
            prefix_dir: prefix.to_path_buf(),
            bsp_dir: share.join("bsp"),
            cmake_dir: share.join("cmake"),
            crates_dir: share.join("crates"),
        });
    }
    None
}

fn assets_from_repo_root<F>(root: &Path, get_env: &F) -> Option<ResolvedAssets>
where
    F: Fn(&str) -> Option<OsString>,
{
    if root.join("bsp").is_dir() && root.join("crates").join("rustauto-cc").is_dir() {
        let prefix_dir = if root.join("build").join("toolchain").is_dir() {
            root.join("build").join("toolchain")
        } else {
            default_home_prefix_with_env(get_env)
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

fn default_home_prefix_with_env<F>(get_env: &F) -> PathBuf
where
    F: Fn(&str) -> Option<OsString>,
{
    get_env("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/local"))
        .join(".local")
        .join("rustauto")
}

pub fn discover_assets(explicit_prefix: Option<&Path>) -> ResolvedAssets {
    discover_assets_with_env(explicit_prefix, |k| env::var_os(k))
}

fn discover_assets_with_env<F>(explicit_prefix: Option<&Path>, get_env: F) -> ResolvedAssets
where
    F: Fn(&str) -> Option<OsString>,
{
    if let Some(p) = explicit_prefix {
        let abs = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if let Some(found) = assets_from_prefix(&abs) {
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

    for env_key in ["RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR"] {
        if let Some(val) = get_env(env_key)
            && !val.is_empty()
        {
            let p = PathBuf::from(val);
            let abs = fs::canonicalize(&p).unwrap_or(p);
            if let Some(found) = assets_from_prefix(&abs) {
                return found;
            }
        }
    }

    if let Ok(exe) = env::current_exe()
        && let Some(bin_dir) = exe.parent()
        && let Some(prefix_candidate) = bin_dir.parent()
        && let Some(found) = assets_from_prefix(prefix_candidate)
    {
        return found;
    }

    let home_prefix = default_home_prefix_with_env(&get_env);
    if let Some(found) = assets_from_prefix(&home_prefix) {
        return found;
    }

    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            if let Some(found) = assets_from_repo_root(ancestor, &get_env) {
                return found;
            }
        }
    }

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
        for env_key in ["RUSTAUTO_PREFIX", "RUSTAUTO_TOOLCHAIN_DIR"] {
            if let Some(val) = get_env(env_key)
                && !val.is_empty()
            {
                validate_no_control_chars_path(env_key, Path::new(&val))?;
            }
        }
    }

    check_destination_dir(&cfg.project_dir, cfg.force)?;
    let assets = discover_assets_with_env(cfg.prefix.as_deref(), get_env);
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
    let bsp = templates::select_bsp(target, cfg.board);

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
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cfg.board, &assets),
                &mut written,
            )?;
            if bsp.needs_custom_link {
                write_project_file(
                    &cfg.project_dir,
                    "build.rs",
                    &templates::render_bsp_build_rs(target, cpu, cfg.board, &assets),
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
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cfg.board, &assets),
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
                ".cargo/config.toml",
                &templates::render_cargo_config(target, cfg.board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "build.rs",
                &templates::render_c_ffi_build_rs(target, cpu, cfg.board, &assets),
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
        &templates::render_vscode_launch(&package_name, target, cpu, cfg.template, cfg.board),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        "debug.cmm",
        &templates::render_debug_cmm(&package_name, target, cfg.template, cfg.board),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".gdbinit",
        &templates::render_gdbinit(&package_name, target, cfg.template, cfg.board),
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
        board: cfg.board,
        written_files: written,
    })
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
        assert_eq!(cfg.board, BoardMode::Silicon);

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
            board: BoardMode::Silicon,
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
            board: BoardMode::Qemu,
            cpu: None,
            prefix: Some(prefix.clone()),
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg).unwrap();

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
                    board: BoardMode::Qemu,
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
            board: BoardMode::Qemu,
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
            board: BoardMode::Qemu,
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
            board: BoardMode::Silicon,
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
            board: BoardMode::RamHil,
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
            board: BoardMode::Qemu,
            cpu: None,
            prefix: Some(prefix),
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg_std).unwrap();
        let std_cfg = fs::read_to_string(dest_std.join(".cargo/config.toml")).unwrap();
        assert!(std_cfg.contains("runner = \"rustauto-runner\""));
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
                board: BoardMode::Silicon,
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
                board: BoardMode::Qemu,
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
                board: BoardMode::Qemu,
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
            board: BoardMode::Qemu,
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

        let cargo_cfg = templates::render_cargo_config(target, BoardMode::Silicon, &assets);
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
            board: BoardMode::Silicon,
            cpu: None,
            prefix: Some(prefix),
            rustup_toolchain: "rustauto".to_string(),
            vendor_crates: false,
            force: false,
        };
        scaffold_project(&cfg).unwrap();

        let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert!(settings.contains(r#"my prefix \"quoted\""#));

        let _ = fs::remove_dir_all(&root);
    }
}
