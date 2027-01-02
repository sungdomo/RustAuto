use crate::ide_import::VendorIde;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::{CatalogTarget, TARGET_CATALOG, lookup_target};
use rustauto_targets::cli::{ArgParser, ArgToken};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    NoStd,
    Std,
    CFfi,
    CmakeCpp,
    AutosarSwc,
    MultiCore,
    Workspace,
}

impl TemplateKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "nostd" => Ok(Self::NoStd),
            "std" => Ok(Self::Std),
            "c-ffi" => Ok(Self::CFfi),
            "cmake-cpp" => Ok(Self::CmakeCpp),
            "autosar-swc" => Ok(Self::AutosarSwc),
            "multicore" => Ok(Self::MultiCore),
            "workspace" => Ok(Self::Workspace),
            other => Err(format!(
                "unsupported template '{other}' (expected one of: nostd, std, c-ffi, cmake-cpp, autosar-swc, multicore, workspace)"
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
            Self::MultiCore => "multicore",
            Self::Workspace => "workspace",
        }
    }

    pub fn default_target(self) -> &'static str {
        match self {
            Self::Std => "tricore-tc162-unknown-rustauto-eabi",
            Self::NoStd
            | Self::CFfi
            | Self::CmakeCpp
            | Self::AutosarSwc
            | Self::MultiCore
            | Self::Workspace => "tricore-tc162-unknown-none-eabi",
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
    pub cores: Option<usize>,
    pub prefix: Option<PathBuf>,
    pub allow_missing_prefix: bool,
    pub rustup_toolchain: Option<String>,
    pub debuggers: DebuggerSelection,
    pub vendor_crates: bool,
    pub force: bool,
    pub from_ide: Option<PathBuf>,
    pub ide: VendorIde,
    pub config: Option<String>,
    pub allow_external_roots: Vec<PathBuf>,
    pub dry_run: bool,
    pub no_linker_map: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Help,
    Version,
    Run(Box<CliConfig>),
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
      --template <KIND>           Starter template: nostd, std, c-ffi, cmake-cpp, autosar-swc, multicore, workspace
                                  (default: nostd)
      --board <MODE>              Target board profile: qemu, iss, silicon, ram-hil
                                  (default: qemu for TriCore, silicon for RH850 and --template multicore; iss is RH850-only)
      --cpu <CPU>                 Override CPU derivative (validated against target catalog)
      --cores <N>                 Number of SMP cores to configure in debugger, VS Code, and multicore files
                                  (default: 1, or target CPU max cores for --template multicore; validated against target CPU core limit)
      --name <NAME>               Override Cargo package / project name (default: <PATH> basename)
      --prefix <DIR>              RustAuto toolchain prefix containing share/rustauto/
      --toolchain-dir <DIR>       Alias for --prefix
      --allow-missing-prefix      Allow scaffolding even when no installed RustAuto toolchain prefix is found
      --rustup-toolchain <NAME>   Rustup toolchain name for rust-toolchain.toml and VS Code settings
                                  (default: rustauto-<version> from BUILD_METADATA.txt, or rustauto)
      --debuggers <LIST>          Comma-separated debugger configs to generate: trace32, gdb, ude,
                                  winidea, csplus, e2studio, all, or none (default: all)
      --vendor-crates             Copy companion crates (e.g. rustauto-cc, rustauto-bmhd, rustauto-tricore, rustauto-rh850) into project/vendor/
      --from-ide <PATH>           Import an existing vendor IDE project directory (.project/.cproject) or CS+ .mtpj file
      --ide <KIND>                Vendor IDE format for --from-ide: auto, ads, hightec, e2studio, csplus (default: auto)
      --config <NAME>             Build configuration name to import from a multi-configuration vendor project
      --allow-external-root <DIR> Approve an external host directory outside the source project root for --from-ide (repeatable)
      --dry-run                   Preview vendor IDE import results and warnings without writing files to <PATH>
      --no-linker-map             Disable default LLD -Map=<target>.map and --cref flags in .cargo/config.toml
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
    let mut template_explicit = false;
    let mut board: Option<BoardMode> = None;
    let mut cpu: Option<String> = None;
    let mut cores: Option<usize> = None;
    let mut prefix: Option<PathBuf> = None;
    let mut allow_missing_prefix = false;
    let mut rustup_toolchain: Option<String> = None;
    let mut debuggers = DebuggerSelection::all();
    let mut vendor_crates = false;
    let mut force = false;
    let mut from_ide: Option<PathBuf> = None;
    let mut ide = VendorIde::Auto;
    let mut ide_explicit = false;
    let mut config: Option<String> = None;
    let mut allow_external_roots: Vec<PathBuf> = Vec::new();
    let mut dry_run = false;
    let mut no_linker_map = false;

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
                template_explicit = true;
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
                name: "--cores",
                inline_value,
            } => {
                let val = parser.take_value("--cores", inline_value, Some("<N>"))?;
                let parsed = val
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --cores '{val}' (expected integer >= 1)"))?;
                if parsed == 0 {
                    return Err("invalid --cores '0' (expected integer >= 1)".to_string());
                }
                cores = Some(parsed);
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
                name: "--from-ide",
                inline_value,
            } => {
                let val = parser.take_value("--from-ide", inline_value, Some("<path>"))?;
                from_ide = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--ide",
                inline_value,
            } => {
                let val = parser.take_value("--ide", inline_value, Some("<kind>"))?;
                ide = VendorIde::parse(val)?;
                ide_explicit = true;
            }
            ArgToken::Flag {
                name: "--config",
                inline_value,
            } => {
                let val = parser.take_value("--config", inline_value, Some("<name>"))?;
                config = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--allow-external-root",
                inline_value,
            } => {
                let val =
                    parser.take_value("--allow-external-root", inline_value, Some("<dir>"))?;
                allow_external_roots.push(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--dry-run",
                inline_value,
            } => {
                ArgParser::reject_value("--dry-run", inline_value)?;
                dry_run = true;
            }
            ArgToken::Flag {
                name: "--no-linker-map",
                inline_value,
            } => {
                ArgParser::reject_value("--no-linker-map", inline_value)?;
                no_linker_map = true;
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

    if from_ide.is_none() {
        if ide_explicit {
            return Err("--ide requires --from-ide <PATH>".to_string());
        }
        if config.is_some() {
            return Err("--config requires --from-ide <PATH>".to_string());
        }
        if !allow_external_roots.is_empty() {
            return Err("--allow-external-root requires --from-ide <PATH>".to_string());
        }
        if dry_run {
            return Err("--dry-run requires --from-ide <PATH>".to_string());
        }
    } else {
        if vendor_crates {
            return Err(
                "--vendor-crates is not supported with --from-ide (IDE imports generate a standalone CMake + Cargo workspace; omit --vendor-crates)"
                    .to_string(),
            );
        }
        if template_explicit && template != TemplateKind::CmakeCpp {
            return Err(format!(
                "--template {} is not supported with --from-ide (IDE imports only support --template cmake-cpp or omitting --template)",
                template.as_str()
            ));
        }
        template = TemplateKind::CmakeCpp;
    }

    Ok(CliAction::Run(Box::new(CliConfig {
        project_dir,
        package_name,
        target,
        template,
        board,
        cpu,
        cores,
        prefix,
        allow_missing_prefix,
        rustup_toolchain,
        debuggers,
        vendor_crates,
        force,
        from_ide,
        ide,
        config,
        allow_external_roots,
        dry_run,
        no_linker_map,
    })))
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

    let nostd_targets = || -> String {
        TARGET_CATALOG
            .iter()
            .filter(|t| t.os == "none")
            .map(|t| t.triple)
            .collect::<Vec<_>>()
            .join(", ")
    };

    match cfg.template {
        TemplateKind::NoStd if target.os != "none" => {
            return Err(format!(
                "template 'nostd' requires a no_std target (*-unknown-none-*), got '{}'",
                target.triple
            ));
        }
        TemplateKind::MultiCore if target.os != "none" => {
            return Err(format!(
                "template 'multicore' requires a no_std target (*-unknown-none-*), got '{}' (multi-core std runtime is not yet supported)",
                target.triple
            ));
        }
        TemplateKind::Workspace if target.os != "none" => {
            return Err(format!(
                "template 'workspace' requires a no_std target (*-unknown-none-*), got '{}'",
                target.triple
            ));
        }
        TemplateKind::CmakeCpp if target.os != "none" => {
            return Err(format!(
                "template 'cmake-cpp' requires a no_std target (*-unknown-none-*), got '{}' (valid targets: {})",
                target.triple,
                nostd_targets()
            ));
        }
        TemplateKind::AutosarSwc if target.os != "none" => {
            return Err(format!(
                "template 'autosar-swc' requires a no_std target (*-unknown-none-*), got '{}' (valid targets: {})",
                target.triple,
                nostd_targets()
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

pub fn resolve_board(
    target: &CatalogTarget,
    template: TemplateKind,
    requested: Option<BoardMode>,
) -> Result<BoardMode, String> {
    match (target.arch, template, requested) {
        (Architecture::TriCore, TemplateKind::MultiCore, None) => Ok(BoardMode::Silicon),
        (Architecture::TriCore, _, None) => Ok(BoardMode::Qemu),
        (Architecture::Rh850, _, None) => Ok(BoardMode::Silicon),
        (Architecture::TriCore, TemplateKind::MultiCore, Some(BoardMode::Qemu)) => Err(format!(
            "board mode 'qemu' is not supported for template 'multicore' on TriCore target '{}' (TriCore QEMU supports single-core startup only; use '--board silicon', '--board ram-hil', or '--template nostd')",
            target.triple
        )),
        (Architecture::Rh850, _, Some(BoardMode::Qemu)) => Err(format!(
            "board mode 'qemu' is not supported for RH850 target '{}' (QEMU does not support RH850; use '--board iss', '--board silicon', or '--board ram-hil')",
            target.triple
        )),
        (Architecture::TriCore, _, Some(BoardMode::Iss)) => Err(format!(
            "board mode 'iss' is only supported for RH850 targets, not TriCore target '{}' (use '--board qemu', '--board silicon', or '--board ram-hil')",
            target.triple
        )),
        (_, _, Some(mode)) => Ok(mode),
    }
}

pub fn resolve_cores(
    target: &CatalogTarget,
    cpu: &str,
    template: TemplateKind,
    requested: Option<usize>,
) -> Result<usize, String> {
    let device = crate::templates::resolve_cpu_debugger_device(target.cpu_profile, cpu);
    let default_cores = if template == TemplateKind::MultiCore {
        device.max_cores()
    } else {
        device.default_cores
    };
    let cores = requested.unwrap_or(default_cores);
    let max_cores = device.max_cores();
    if cores == 0 || cores > max_cores {
        return Err(format!(
            "invalid --cores {cores} for target '{}' / cpu '{}' ({}): expected 1..={max_cores}",
            target.triple, cpu, device.device_name
        ));
    }
    Ok(cores)
}
