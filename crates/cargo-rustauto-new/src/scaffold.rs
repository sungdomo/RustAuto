use crate::cli::{
    BoardMode, CliConfig, DebuggerSelection, TemplateKind, resolve_board, resolve_cores,
    resolve_target_and_cpu, validate_package_name,
};
use crate::ide_import;
use crate::templates;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::{CatalogTarget, lookup_target};
use rustauto_targets::cli::discover_repo_root;
use rustauto_targets::toolchain::{
    TOOLCHAIN_ENV_VARS, ToolchainDiscoveryContext, ToolchainDiscoveryError, ToolchainSource,
    discover_toolchain_root_with_env, is_toolchain_root,
};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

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
    pub cores: usize,
    pub template: TemplateKind,
    pub board: BoardMode,
    pub prefix_dir: PathBuf,
    pub cmake_dir: PathBuf,
    pub rustup_toolchain: String,
    pub debuggers: DebuggerSelection,
    pub written_files: Vec<PathBuf>,
    pub warnings: Vec<String>,
    pub dry_run: bool,
    pub import_report_path: Option<PathBuf>,
    pub import_next_steps: Vec<String>,
}

pub(super) fn validate_no_control_chars_str(label: &str, value: &str) -> Result<(), String> {
    if let Some(ch) = value.chars().find(|c| c.is_ascii_control()) {
        return Err(format!(
            "invalid {label}: contains ASCII control character (0x{:02X})",
            ch as u32
        ));
    }
    Ok(())
}

pub(super) fn validate_no_control_chars_path(label: &str, path: &Path) -> Result<(), String> {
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

pub(super) fn has_prefix_assets(prefix: &Path) -> bool {
    let share = prefix.join("share").join("rustauto");
    share.join("bsp").is_dir() || share.join("crates").is_dir() || share.join("cmake").is_dir()
}

pub(super) fn assets_from_prefix(prefix: &Path) -> Option<ResolvedAssets> {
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

pub(super) fn assets_from_repo_root(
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

pub(super) fn rustauto_home_dir_from(rustauto_home: Option<&Path>, home: Option<&Path>) -> PathBuf {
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

pub(super) fn default_home_prefix_from(
    rustauto_home: Option<&Path>,
    home: Option<&Path>,
) -> PathBuf {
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

pub(super) fn fallback_assets_with_env<F>(
    ctx: &ToolchainDiscoveryContext<'_>,
    get_env: F,
) -> ResolvedAssets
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

pub(super) fn check_destination_dir(dest: &Path, force: bool) -> Result<(), String> {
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

pub(super) fn write_project_file(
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

fn write_cargo_project_files(
    project_dir: &Path,
    cargo_toml: &str,
    rust_toolchain_toml: &str,
    cargo_config: &str,
    build_rs: Option<&str>,
    main_rs: &str,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    write_project_file(project_dir, "Cargo.toml", cargo_toml, written)?;
    write_project_file(
        project_dir,
        "rust-toolchain.toml",
        rust_toolchain_toml,
        written,
    )?;
    write_project_file(project_dir, ".cargo/config.toml", cargo_config, written)?;
    if let Some(build_rs) = build_rs {
        write_project_file(project_dir, "build.rs", build_rs, written)?;
    }
    write_project_file(project_dir, "src/main.rs", main_rs, written)
}

fn write_clang_config_files(
    project_dir: &Path,
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    write_project_file(
        project_dir,
        ".clangd",
        &templates::render_clangd(target, cpu, template),
        written,
    )?;
    write_project_file(
        project_dir,
        ".clang-tidy",
        templates::render_clang_tidy(),
        written,
    )
}

pub(super) fn copy_dir_excluding_target(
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

pub(super) fn parse_metadata_version(content: &str) -> Option<String> {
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

pub(super) fn scaffold_project_with_env<F>(
    cfg: &CliConfig,
    get_env: F,
) -> Result<ScaffoldSummary, String>
where
    F: Fn(&str) -> Option<OsString>,
{
    let current_exe = env::current_exe().ok();
    let current_dir = env::current_dir().ok();
    scaffold_project_with_context(cfg, current_exe.as_deref(), current_dir.as_deref(), get_env)
}

pub(super) fn scaffold_project_with_context<F>(
    cfg: &CliConfig,
    current_exe: Option<&Path>,
    current_dir: Option<&Path>,
    get_env: F,
) -> Result<ScaffoldSummary, String>
where
    F: Fn(&str) -> Option<OsString>,
{
    if let Some(from_ide) = cfg.from_ide.as_deref() {
        return scaffold_imported_project_with_context(
            cfg,
            from_ide,
            current_exe,
            current_dir,
            get_env,
        );
    }

    let (target, cpu) = resolve_target_and_cpu(cfg)?;
    let board = resolve_board(target, cfg.template, cfg.board)?;
    let cores = resolve_cores(target, cpu, cfg.template, cfg.cores)?;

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

    let rustauto_hal_dep: Option<(&'static str, PathBuf)> = if cfg.template
        == TemplateKind::MultiCore
    {
        let hal_crate = match target.arch {
            Architecture::TriCore => "rustauto-tricore",
            Architecture::Rh850 => "rustauto-rh850",
        };
        if cfg.vendor_crates {
            let src_hal = assets.crates_dir.join(hal_crate);
            if !src_hal.join("Cargo.toml").is_file() {
                return Err(format!(
                    "cannot vendor {hal_crate}: '{}' not found (pass --prefix <dir> pointing to an installed RustAuto prefix or source checkout)",
                    src_hal.display()
                ));
            }
            Some((hal_crate, PathBuf::from(format!("vendor/{hal_crate}"))))
        } else {
            Some((hal_crate, assets.crates_dir.join(hal_crate)))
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

    if cfg.vendor_crates
        && let Some((hal_crate, _)) = rustauto_hal_dep.as_ref()
    {
        let src_hal = assets.crates_dir.join(hal_crate);
        let dst_hal = cfg.project_dir.join("vendor").join(hal_crate);
        copy_dir_excluding_target(&src_hal, &dst_hal, &mut written)?;
    }

    match cfg.template {
        TemplateKind::NoStd => {
            let cargo_toml = templates::render_cargo_toml(
                &package_name,
                cfg.template,
                target,
                None,
                rustauto_bmhd_dep.as_deref(),
                None,
            );
            let cargo_config = templates::render_cargo_config_with_options(
                target,
                cpu,
                board,
                &assets,
                Some(&package_name),
                !cfg.no_linker_map,
            );
            let build_rs = bsp
                .needs_custom_link
                .then(|| templates::render_bsp_build_rs(target, cpu, board, &assets));
            let main_rs = templates::render_nostd_main_rs_for(target, board);
            write_cargo_project_files(
                &cfg.project_dir,
                &cargo_toml,
                &rust_toolchain_toml,
                &cargo_config,
                build_rs.as_deref(),
                &main_rs,
                &mut written,
            )?;
        }
        TemplateKind::MultiCore => {
            let hal_feature = templates::multicore_hal_bringup_feature(target, cores);
            let hal_dep_ref = rustauto_hal_dep
                .as_ref()
                .map(|(name, path)| (*name, path.as_path(), hal_feature));
            let cargo_toml = templates::render_cargo_toml(
                &package_name,
                cfg.template,
                target,
                None,
                rustauto_bmhd_dep.as_deref(),
                hal_dep_ref,
            );
            let cargo_config = templates::render_cargo_config_with_options(
                target,
                cpu,
                board,
                &assets,
                Some(&package_name),
                !cfg.no_linker_map,
            );
            let build_rs = bsp
                .needs_custom_link
                .then(|| templates::render_bsp_build_rs(target, cpu, board, &assets));
            let main_rs = templates::render_multicore_main_rs_for(target, board, cores);
            write_cargo_project_files(
                &cfg.project_dir,
                &cargo_toml,
                &rust_toolchain_toml,
                &cargo_config,
                build_rs.as_deref(),
                &main_rs,
                &mut written,
            )?;
        }
        TemplateKind::Std => {
            let cargo_toml = templates::render_cargo_toml(
                &package_name,
                cfg.template,
                target,
                None,
                rustauto_bmhd_dep.as_deref(),
                None,
            );
            let cargo_config = templates::render_cargo_config_with_options(
                target,
                cpu,
                board,
                &assets,
                Some(&package_name),
                !cfg.no_linker_map,
            );
            let main_rs = templates::render_std_main_rs_for(target, board);
            write_cargo_project_files(
                &cfg.project_dir,
                &cargo_toml,
                &rust_toolchain_toml,
                &cargo_config,
                None,
                &main_rs,
                &mut written,
            )?;
        }
        TemplateKind::CFfi => {
            if cfg.vendor_crates {
                let src_cc = assets.crates_dir.join("rustauto-cc");
                let dst_cc = cfg.project_dir.join("vendor").join("rustauto-cc");
                copy_dir_excluding_target(&src_cc, &dst_cc, &mut written)?;
            }
            let cargo_toml = templates::render_cargo_toml(
                &package_name,
                cfg.template,
                target,
                rustauto_cc_dep.as_deref(),
                rustauto_bmhd_dep.as_deref(),
                None,
            );
            let cargo_config = templates::render_cargo_config_with_options(
                target,
                cpu,
                board,
                &assets,
                Some(&package_name),
                !cfg.no_linker_map,
            );
            let build_rs = templates::render_c_ffi_build_rs(target, cpu, board, &assets);
            let main_rs = templates::render_c_ffi_main_rs_for(target, board);
            write_cargo_project_files(
                &cfg.project_dir,
                &cargo_toml,
                &rust_toolchain_toml,
                &cargo_config,
                Some(&build_rs),
                &main_rs,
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
            write_clang_config_files(&cfg.project_dir, target, cpu, cfg.template, &mut written)?;
        }
        TemplateKind::CmakeCpp => {
            write_project_file(
                &cfg.project_dir,
                "CMakeLists.txt",
                &templates::render_cmake_lists(&package_name, target, cpu, board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "CMakePresets.json",
                &templates::render_cmake_presets(&package_name, target, cpu, board, &assets),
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
            write_clang_config_files(&cfg.project_dir, target, cpu, cfg.template, &mut written)?;
        }
        TemplateKind::Workspace => {
            write_project_file(
                &cfg.project_dir,
                "Cargo.toml",
                &templates::render_workspace_root_cargo_toml(rustauto_bmhd_dep.as_deref(), cores),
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
                &templates::render_workspace_cargo_config_with_options(
                    &package_name,
                    target,
                    cpu,
                    board,
                    &assets,
                    cores,
                    !cfg.no_linker_map,
                ),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "crates/core/Cargo.toml",
                &templates::render_workspace_core_cargo_toml(&package_name),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "crates/core/src/lib.rs",
                templates::render_workspace_core_lib_rs(),
                &mut written,
            )?;

            if cores > 1 {
                for core_idx in 0..cores {
                    let member_dir = format!("crates/core{core_idx}");
                    let include_bmhd = rustauto_bmhd_dep.is_some() && core_idx == 0;
                    write_project_file(
                        &cfg.project_dir,
                        &format!("{member_dir}/Cargo.toml"),
                        &templates::render_workspace_firmware_cargo_toml(
                            &package_name,
                            Some(core_idx),
                            include_bmhd,
                        ),
                        &mut written,
                    )?;
                    if bsp.needs_custom_link {
                        write_project_file(
                            &cfg.project_dir,
                            &format!("{member_dir}/build.rs"),
                            &templates::render_bsp_build_rs(target, cpu, board, &assets),
                            &mut written,
                        )?;
                    }
                    write_project_file(
                        &cfg.project_dir,
                        &format!("{member_dir}/src/main.rs"),
                        &templates::render_workspace_firmware_main_rs_for(
                            &package_name,
                            target,
                            board,
                            Some(core_idx),
                        ),
                        &mut written,
                    )?;
                }
            } else {
                write_project_file(
                    &cfg.project_dir,
                    "crates/firmware/Cargo.toml",
                    &templates::render_workspace_firmware_cargo_toml(
                        &package_name,
                        None,
                        rustauto_bmhd_dep.is_some(),
                    ),
                    &mut written,
                )?;
                if bsp.needs_custom_link {
                    write_project_file(
                        &cfg.project_dir,
                        "crates/firmware/build.rs",
                        &templates::render_bsp_build_rs(target, cpu, board, &assets),
                        &mut written,
                    )?;
                }
                write_project_file(
                    &cfg.project_dir,
                    "crates/firmware/src/main.rs",
                    &templates::render_workspace_firmware_main_rs_for(
                        &package_name,
                        target,
                        board,
                        None,
                    ),
                    &mut written,
                )?;
            }
        }
        TemplateKind::AutosarSwc => {
            write_project_file(
                &cfg.project_dir,
                "CMakeLists.txt",
                &templates::render_autosar_cmake_lists(&package_name, target, cpu, board, &assets),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "CMakePresets.json",
                &templates::render_autosar_cmake_presets(
                    &package_name,
                    target,
                    cpu,
                    board,
                    &assets,
                ),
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
                "include/Swc_MemMap.h",
                templates::render_autosar_swc_memmap_h(),
                &mut written,
            )?;
            write_project_file(
                &cfg.project_dir,
                "include/Rte_Swc.h",
                templates::render_autosar_rte_swc_h(),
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
                "include/rust_swc.h",
                templates::render_rust_swc_fallback_h(),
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
            write_clang_config_files(&cfg.project_dir, target, cpu, cfg.template, &mut written)?;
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
        &templates::render_vscode_tasks_with_cores(
            &package_name,
            target,
            cpu,
            cfg.template,
            board,
            &assets,
            cores,
        ),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/launch.json",
        &templates::render_vscode_launch_with_cores(
            &package_name,
            target,
            cpu,
            cfg.template,
            board,
            &assets,
            cores,
        ),
        &mut written,
    )?;
    if cfg.debuggers.trace32 {
        write_project_file(
            &cfg.project_dir,
            "debug.cmm",
            &templates::render_debug_cmm_with_cores(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                cores,
            ),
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
            &templates::render_pls_ude_wsx_with_cores(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                &assets,
                cores,
            ),
            &mut written,
        )?;
    }
    if cfg.debuggers.winidea {
        write_project_file(
            &cfg.project_dir,
            "debug.xjrf",
            &templates::render_winidea_xjrf_with_cores(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                &assets,
                cores,
            ),
            &mut written,
        )?;
    }
    if target.arch == Architecture::Rh850 && cfg.debuggers.csplus {
        write_project_file(
            &cfg.project_dir,
            "debug_csplus.mtpj",
            &templates::render_csplus_mtpj_with_cores(
                &package_name,
                target,
                cpu,
                cfg.template,
                board,
                cores,
            ),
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
        cores,
        template: cfg.template,
        board,
        prefix_dir: assets.prefix_dir,
        cmake_dir: assets.cmake_dir,
        rustup_toolchain,
        debuggers: cfg.debuggers,
        written_files: written,
        warnings: Vec::new(),
        dry_run: false,
        import_report_path: None,
        import_next_steps: Vec::new(),
    })
}

fn scaffold_imported_project_with_context<F>(
    cfg: &CliConfig,
    from_ide: &Path,
    current_exe: Option<&Path>,
    current_dir: Option<&Path>,
    get_env: F,
) -> Result<ScaffoldSummary, String>
where
    F: Fn(&str) -> Option<OsString>,
{
    if cfg.vendor_crates {
        return Err(
            "--vendor-crates is not supported with --from-ide (IDE imports generate a standalone CMake + Cargo workspace; omit --vendor-crates)"
                .to_string(),
        );
    }

    let mut prepared = ide_import::prepare_import_with_roots(
        from_ide,
        cfg.ide,
        cfg.config.as_deref(),
        cfg.target.as_deref(),
        cfg.cpu.as_deref(),
        &cfg.allow_external_roots,
    )?;
    let target = prepared.target;
    let cpu = prepared.cpu;
    let template = TemplateKind::CmakeCpp;
    let board = resolve_board(target, template, cfg.board)?;
    let cores = resolve_cores(target, cpu, template, cfg.cores)?;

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
    validate_no_control_chars_path("destination path", &cfg.project_dir)?;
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

    if !cfg.dry_run {
        check_destination_dir(&cfg.project_dir, cfg.force)?;
    }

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

    let mut written = Vec::new();
    let linker_script_rel = ide_import::process_linker_script(
        &mut prepared,
        &cfg.project_dir,
        &assets,
        cfg.dry_run,
        &mut written,
    )?;

    let warnings: Vec<String> = prepared
        .project
        .warnings
        .iter()
        .map(|w| format!("[{}] {}: {}", w.category, w.message, w.remediation))
        .collect();

    let mut import_next_steps = Vec::new();
    if let Some(ls) = &prepared.project.linker_script
        && ls.translated_ld_rel_path.is_none()
        && let Some(cmd) = &ls.translation_command
    {
        import_next_steps.push(format!("  # Translate linker script: {cmd}"));
    }

    if cfg.dry_run {
        return Ok(ScaffoldSummary {
            project_dir: cfg.project_dir.clone(),
            package_name,
            target_triple: target.triple.to_string(),
            cpu: cpu.to_string(),
            cores,
            template,
            board,
            prefix_dir: assets.prefix_dir,
            cmake_dir: assets.cmake_dir,
            rustup_toolchain,
            debuggers: cfg.debuggers,
            written_files: Vec::new(),
            warnings,
            dry_run: true,
            import_report_path: None,
            import_next_steps,
        });
    }

    fs::create_dir_all(&cfg.project_dir).map_err(|e| {
        format!(
            "failed to create project directory '{}': {e}",
            cfg.project_dir.display()
        )
    })?;

    // Copy imported sources and headers into <DEST>/imported/ without mutating source dir
    ide_import::copy_imported_sources(&prepared.project, &cfg.project_dir, &mut written)?;

    let rust_toolchain_toml = templates::render_rust_toolchain_toml(&rustup_toolchain);
    let cmake_lists = templates::render_imported_cmake_lists(&templates::ImportedCmakeParams {
        project_name: &package_name,
        target,
        cpu,
        board,
        assets: &assets,
        source_files: &prepared.project.source_files,
        include_paths: &prepared.project.include_paths,
        c_include_paths: &prepared.project.c_options.include_paths,
        cxx_include_paths: &prepared.project.cxx_options.include_paths,
        asm_include_paths: &prepared.project.asm_options.include_paths,
        macros: &prepared.project.macros,
        c_macros: &prepared.project.c_options.macros,
        cxx_macros: &prepared.project.cxx_options.macros,
        asm_macros: &prepared.project.asm_options.macros,
        compile_flags: &prepared.flags.compile_flags,
        c_compile_flags: &prepared.scoped_flags.c,
        cxx_compile_flags: &prepared.scoped_flags.cxx,
        asm_compile_flags: &prepared.scoped_flags.asm,
        file_overrides: &prepared.file_overrides,
        link_flags: &prepared.flags.link_flags,
        link_libraries: &prepared.project.link_libraries,
        linker_script_rel: linker_script_rel.as_deref(),
        source_ide_label: prepared.project.ide.display_name(),
    });

    write_project_file(
        &cfg.project_dir,
        "CMakeLists.txt",
        &cmake_lists,
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        "CMakePresets.json",
        &templates::render_cmake_presets(&package_name, target, cpu, board, &assets),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        "Cargo.toml",
        templates::render_imported_workspace_cargo_toml(),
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
        &templates::render_cargo_config_with_options(
            target,
            cpu,
            board,
            &assets,
            Some(&package_name),
            !cfg.no_linker_map,
        ),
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
        &templates::render_clangd(target, cpu, template),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".clang-tidy",
        templates::render_clang_tidy(),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/settings.json",
        &templates::render_vscode_settings(target, template, &rustup_toolchain, &assets),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/extensions.json",
        &templates::render_vscode_extensions(template),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/tasks.json",
        &templates::render_vscode_tasks_with_cores(
            &package_name,
            target,
            cpu,
            template,
            board,
            &assets,
            cores,
        ),
        &mut written,
    )?;
    write_project_file(
        &cfg.project_dir,
        ".vscode/launch.json",
        &templates::render_vscode_launch_with_cores(
            &package_name,
            target,
            cpu,
            template,
            board,
            &assets,
            cores,
        ),
        &mut written,
    )?;
    if cfg.debuggers.trace32 {
        write_project_file(
            &cfg.project_dir,
            "debug.cmm",
            &templates::render_debug_cmm_with_cores(
                &package_name,
                target,
                cpu,
                template,
                board,
                cores,
            ),
            &mut written,
        )?;
    }
    if cfg.debuggers.gdb {
        write_project_file(
            &cfg.project_dir,
            ".gdbinit",
            &templates::render_gdbinit(&package_name, target, template, board, &assets),
            &mut written,
        )?;
    }
    if cfg.debuggers.ude {
        write_project_file(
            &cfg.project_dir,
            "debug.wsx",
            &templates::render_pls_ude_wsx_with_cores(
                &package_name,
                target,
                cpu,
                template,
                board,
                &assets,
                cores,
            ),
            &mut written,
        )?;
    }
    if cfg.debuggers.winidea {
        write_project_file(
            &cfg.project_dir,
            "debug.xjrf",
            &templates::render_winidea_xjrf_with_cores(
                &package_name,
                target,
                cpu,
                template,
                board,
                &assets,
                cores,
            ),
            &mut written,
        )?;
    }
    if target.arch == Architecture::Rh850 && cfg.debuggers.csplus {
        write_project_file(
            &cfg.project_dir,
            "debug_csplus.mtpj",
            &templates::render_csplus_mtpj_with_cores(
                &package_name,
                target,
                cpu,
                template,
                board,
                cores,
            ),
            &mut written,
        )?;
        write_project_file(
            &cfg.project_dir,
            "debug_csplus.py",
            &templates::render_csplus_debug_py(&package_name, target, cpu, template, board),
            &mut written,
        )?;
    }
    if target.arch == Architecture::Rh850 && cfg.debuggers.e2studio {
        write_project_file(
            &cfg.project_dir,
            "debug-e2studio.launch",
            &templates::render_e2studio_launch(&package_name, target, cpu, template, board),
            &mut written,
        )?;
    }
    write_project_file(
        &cfg.project_dir,
        ".gitignore",
        templates::render_gitignore(template),
        &mut written,
    )?;

    let report_content = ide_import::render_import_report(&prepared, &package_name);
    write_project_file(
        &cfg.project_dir,
        "IMPORT_REPORT.md",
        &report_content,
        &mut written,
    )?;
    let report_path = cfg.project_dir.join("IMPORT_REPORT.md");

    Ok(ScaffoldSummary {
        project_dir: cfg.project_dir.clone(),
        package_name,
        target_triple: target.triple.to_string(),
        cpu: cpu.to_string(),
        cores,
        template,
        board,
        prefix_dir: assets.prefix_dir,
        cmake_dir: assets.cmake_dir,
        rustup_toolchain,
        debuggers: cfg.debuggers,
        written_files: written,
        warnings,
        dry_run: false,
        import_report_path: Some(report_path),
        import_next_steps,
    })
}

pub(super) fn format_shell_path(path: &Path) -> String {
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
        TemplateKind::NoStd | TemplateKind::Std | TemplateKind::CFfi | TemplateKind::MultiCore => {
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
        TemplateKind::Workspace => {
            let primary_fw = templates::workspace_primary_firmware_package_name(
                &summary.package_name,
                summary.cores,
            );
            lines.push("  cargo test".to_string());
            lines.push("  cargo build-fw".to_string());
            if summary.cores > 1 {
                for idx in 1..summary.cores {
                    lines.push(format!("  cargo build-core{idx}"));
                }
            }
            if matches!(summary.board, BoardMode::Qemu | BoardMode::Iss) {
                lines.push("  cargo run-fw".to_string());
            } else if !debugger_list.is_empty() {
                lines.push(format!(
                    "  # Flash or debug target/{}/debug/{} with {}",
                    summary.target_triple,
                    primary_fw,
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

    for step in &summary.import_next_steps {
        lines.push(step.clone());
    }
    if let Some(report) = &summary.import_report_path {
        lines.push(format!("  # Review migration report: {}", report.display()));
    }

    lines.join("\n")
}
