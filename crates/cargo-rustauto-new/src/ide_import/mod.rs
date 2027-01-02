//! Native vendor IDE project importer for Infineon AURIX Development Studio (ADS),
//! HighTec, Renesas e2 studio, and Renesas CS+.

pub mod csplus;
pub mod eclipse;
pub mod flags;
pub mod mcu;
#[cfg(test)]
mod tests;

use crate::scaffold::{
    ResolvedAssets, validate_no_control_chars_path, validate_no_control_chars_str,
};
use flags::{EclipseBooleanOption, FlagTranslationResult, translate_vendor_flags_and_booleans};
use rustauto_targets::Architecture;
use rustauto_targets::catalog::CatalogTarget;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorIde {
    Auto,
    Ads,
    HighTec,
    E2Studio,
    CsPlus,
}

impl VendorIde {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "ads" => Ok(Self::Ads),
            "hightec" => Ok(Self::HighTec),
            "e2studio" | "e2-studio" => Ok(Self::E2Studio),
            "csplus" | "cs+" => Ok(Self::CsPlus),
            other => Err(format!(
                "unsupported vendor IDE '{other}' (expected one of: auto, ads, hightec, e2studio, csplus)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Ads => "ads",
            Self::HighTec => "hightec",
            Self::E2Studio => "e2studio",
            Self::CsPlus => "csplus",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Auto => "Auto-detected",
            Self::Ads => "Infineon AURIX Development Studio (ADS)",
            Self::HighTec => "HighTec Development Platform",
            Self::E2Studio => "Renesas e2 studio",
            Self::CsPlus => "Renesas CS+ for CC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkerScriptKind {
    TaskingLsl,
    RenesasSub,
    GnuLd,
    Unknown,
}

impl LinkerScriptKind {
    pub fn from_path(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "lsl" => Self::TaskingLsl,
            "sub" => Self::RenesasSub,
            "ld" | "x" => Self::GnuLd,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkerScriptInfo {
    pub raw_reference: String,
    pub source_path: Option<PathBuf>,
    pub kind: LinkerScriptKind,
    pub copied_rel_path: Option<String>,
    pub translated_ld_rel_path: Option<String>,
    pub translation_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkedResourceStatus {
    Copied(String),
    SkippedApprovalRequired(String),
    Skipped(String),
    Missing(String),
    Unresolved(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedResource {
    pub name: String,
    pub raw_location: String,
    pub resolved_path: Option<PathBuf>,
    pub is_dir: bool,
    pub status: LinkedResourceStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalInclude {
    pub raw_reference: String,
    pub source_dir: PathBuf,
    pub dest_rel_under_imported: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedCopyFile {
    pub source_path: PathBuf,
    pub dest_rel_under_imported: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportWarning {
    pub category: String,
    pub message: String,
    pub remediation: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PragmaFinding {
    pub file: String,
    pub line: usize,
    pub directive: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolScope {
    Common,
    C,
    Cxx,
    Asm,
    Linker,
}

impl ToolScope {
    pub fn matches_source_file(self, rel_path: &str) -> bool {
        let ext = Path::new(rel_path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match self {
            Self::Common => true,
            Self::C => ext == "c",
            Self::Cxx => matches!(ext.as_str(), "cpp" | "cc" | "cxx"),
            Self::Asm => matches!(ext.as_str(), "s" | "asm"),
            Self::Linker => false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopedOptions {
    pub include_paths: Vec<String>,
    pub macros: Vec<String>,
    pub raw_flags: Vec<String>,
    pub boolean_options: Vec<EclipseBooleanOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSiblingInclude {
    pub raw_reference: String,
    pub expanded_path: String,
    pub scope: ToolScope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceOverride {
    pub resource_path: String,
    pub is_folder: bool,
    pub scope: ToolScope,
    pub include_paths: Vec<String>,
    pub workspace_sibling_includes: Vec<WorkspaceSiblingInclude>,
    pub macros: Vec<String>,
    pub raw_flags: Vec<String>,
    pub boolean_options: Vec<EclipseBooleanOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCompileOverride {
    pub file_rel_path: String,
    pub include_paths: Vec<String>,
    pub macros: Vec<String>,
    pub compile_flags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendoredBinaryKind {
    StaticLibrary,
    ObjectFile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendoredBinary {
    pub raw_reference: String,
    pub source_path: PathBuf,
    pub dest_rel_under_imported: String,
    pub kind: VendoredBinaryKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopedCompileFlags {
    pub c: Vec<String>,
    pub cxx: Vec<String>,
    pub asm: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedProject {
    pub ide: VendorIde,
    pub project_name: String,
    pub source_root: PathBuf,
    pub selected_config: String,
    pub available_configs: Vec<String>,
    pub detected_mcu: Option<String>,
    pub source_files: Vec<String>,
    pub excluded_patterns: Vec<String>,
    pub include_paths: Vec<String>,
    pub external_includes: Vec<ExternalInclude>,
    pub approved_external_roots: Vec<PathBuf>,
    pub macros: Vec<String>,
    pub raw_flags: Vec<String>,
    pub boolean_options: Vec<EclipseBooleanOption>,
    pub c_options: ScopedOptions,
    pub cxx_options: ScopedOptions,
    pub asm_options: ScopedOptions,
    pub linker_boolean_options: Vec<EclipseBooleanOption>,
    pub workspace_sibling_includes: Vec<WorkspaceSiblingInclude>,
    pub resource_overrides: Vec<ResourceOverride>,
    pub raw_libraries: Vec<String>,
    pub library_search_paths: Vec<String>,
    pub raw_user_objs: Vec<String>,
    pub vendored_binaries: Vec<VendoredBinary>,
    pub link_libraries: Vec<String>,
    pub linker_script: Option<LinkerScriptInfo>,
    pub linked_resources: Vec<LinkedResource>,
    pub linked_files_to_copy: Vec<LinkedCopyFile>,
    pub warnings: Vec<ImportWarning>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedImport {
    pub project: ImportedProject,
    pub flags: FlagTranslationResult,
    pub scoped_flags: ScopedCompileFlags,
    pub file_overrides: Vec<FileCompileOverride>,
    pub pragma_findings: Vec<PragmaFinding>,
    pub target: &'static CatalogTarget,
    pub cpu: &'static str,
}

pub fn is_source_file_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "c" | "cpp" | "cc" | "cxx" | "s" | "asm"
    )
}

pub fn is_header_file_ext(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "h" | "hpp" | "hh" | "hxx" | "inc"
    )
}

pub fn normalize_rel_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let bytes = replaced.as_bytes();
    let (prefix, rest) = if replaced.starts_with('/') {
        ("/".to_string(), replaced.trim_start_matches('/'))
    } else if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        (
            replaced[..2].to_string(),
            replaced[2..].trim_start_matches('/'),
        )
    } else {
        (String::new(), replaced.as_str())
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in rest.split('/') {
        match seg {
            "" | "." => {}
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    if prefix.is_empty() {
        joined
    } else if prefix == "/" {
        format!("/{joined}")
    } else if joined.is_empty() {
        prefix
    } else {
        format!("{prefix}/{joined}")
    }
}

fn validate_boolean_option_no_control_chars(opt: &EclipseBooleanOption) -> Result<(), String> {
    validate_no_control_chars_str("boolean option id", &opt.id)?;
    validate_no_control_chars_str("boolean option superClass", &opt.super_class)?;
    validate_no_control_chars_str("boolean option name", &opt.name)?;
    Ok(())
}

pub fn validate_safe_relative_path(rel: &str) -> Result<(), String> {
    validate_no_control_chars_str("imported path", rel)?;
    let trimmed = rel.trim();
    let bytes = trimmed.as_bytes();
    if trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
    {
        return Err(format!(
            "unsafe path '{rel}' escapes project root (path traversal rejected)"
        ));
    }
    let path = Path::new(trimmed);
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "unsafe path '{rel}' escapes project root (path traversal rejected)"
                ));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(())
}

/// Parses a vendor IDE project from `--from-ide <PATH>` without modifying any
/// files on disk.
pub fn parse_vendor_project(
    from_ide: &Path,
    requested_ide: VendorIde,
    requested_config: Option<&str>,
) -> Result<ImportedProject, String> {
    parse_vendor_project_with_roots(from_ide, requested_ide, requested_config, &[])
}

/// Parses a vendor IDE project from `--from-ide <PATH>` with optional approved
/// external host roots (`--allow-external-root`) without modifying any files.
pub fn parse_vendor_project_with_roots(
    from_ide: &Path,
    requested_ide: VendorIde,
    requested_config: Option<&str>,
    allow_external_roots: &[PathBuf],
) -> Result<ImportedProject, String> {
    validate_no_control_chars_path("--from-ide", from_ide)?;
    if let Some(cfg) = requested_config {
        validate_no_control_chars_str("--config", cfg)?;
    }

    if !from_ide.exists() {
        return Err(format!(
            "vendor IDE project path '{}' does not exist",
            from_ide.display()
        ));
    }

    let approved_roots = resolve_approved_external_roots(allow_external_roots)?;

    let resolved_ide = resolve_input_kind(from_ide, requested_ide)?;
    let mut project = match resolved_ide {
        InputKind::CsPlusFile(mtpj) => csplus::parse_csplus_project(&mtpj, requested_config)?,
        InputKind::EclipseDir(dir, ide) => {
            eclipse::parse_eclipse_project(&dir, ide, requested_config)?
        }
    };

    let canon_source_root = fs::canonicalize(&project.source_root).map_err(|e| {
        format!(
            "failed to canonicalize source root '{}': {e}",
            project.source_root.display()
        )
    })?;
    project.approved_external_roots = approved_roots
        .iter()
        .map(|r| r.canon_path.clone())
        .collect();

    // Validate all extracted source paths for control chars / traversal safety
    for src in &project.source_files {
        validate_safe_relative_path(src)?;
    }

    // Validate include paths, resolving parent/absolute paths against source_root
    // and approved external roots.
    let mut external_includes_seen: BTreeSet<String> = BTreeSet::new();
    let mut external_includes: Vec<ExternalInclude> = Vec::new();
    let mut resolved_include_paths = resolve_include_list(
        &project.include_paths,
        &canon_source_root,
        &approved_roots,
        &mut external_includes_seen,
        &mut external_includes,
    )?;
    let mut resolved_c_includes = resolve_include_list(
        &project.c_options.include_paths,
        &canon_source_root,
        &approved_roots,
        &mut external_includes_seen,
        &mut external_includes,
    )?;
    let mut resolved_cxx_includes = resolve_include_list(
        &project.cxx_options.include_paths,
        &canon_source_root,
        &approved_roots,
        &mut external_includes_seen,
        &mut external_includes,
    )?;
    let mut resolved_asm_includes = resolve_include_list(
        &project.asm_options.include_paths,
        &canon_source_root,
        &approved_roots,
        &mut external_includes_seen,
        &mut external_includes,
    )?;

    // Resolve Eclipse ${workspace_loc:/OtherProject/...} sibling includes through
    // resolve_path_within_approved_roots, warning without fabricating local paths
    // when unapproved.
    for sib in &project.workspace_sibling_includes {
        if let Some(dest_rel) = resolve_workspace_sibling_include(
            sib,
            &canon_source_root,
            &approved_roots,
            &mut external_includes_seen,
            &mut external_includes,
            &mut project.warnings,
        )? {
            match sib.scope {
                ToolScope::Common | ToolScope::Linker => {
                    resolved_include_paths.insert(dest_rel);
                }
                ToolScope::C => {
                    resolved_c_includes.insert(dest_rel);
                }
                ToolScope::Cxx => {
                    resolved_cxx_includes.insert(dest_rel);
                }
                ToolScope::Asm => {
                    resolved_asm_includes.insert(dest_rel);
                }
            }
        }
    }

    // Validate and resolve per-folder / per-file resource overrides
    for ov in &mut project.resource_overrides {
        validate_safe_relative_path(&ov.resource_path)?;
        let mut ov_includes = resolve_include_list(
            &ov.include_paths,
            &canon_source_root,
            &approved_roots,
            &mut external_includes_seen,
            &mut external_includes,
        )?;
        for sib in &ov.workspace_sibling_includes {
            if let Some(dest_rel) = resolve_workspace_sibling_include(
                sib,
                &canon_source_root,
                &approved_roots,
                &mut external_includes_seen,
                &mut external_includes,
                &mut project.warnings,
            )? {
                ov_includes.insert(dest_rel);
            }
        }
        ov.include_paths = ov_includes.into_iter().collect();
        for m in &ov.macros {
            validate_no_control_chars_str("preprocessor macro", m)?;
        }
        for f in &ov.raw_flags {
            validate_no_control_chars_str("compiler/linker flag", f)?;
        }
        for b in &ov.boolean_options {
            validate_boolean_option_no_control_chars(b)?;
        }
    }

    for m in project
        .macros
        .iter()
        .chain(project.c_options.macros.iter())
        .chain(project.cxx_options.macros.iter())
        .chain(project.asm_options.macros.iter())
    {
        validate_no_control_chars_str("preprocessor macro", m)?;
    }
    for f in project
        .raw_flags
        .iter()
        .chain(project.c_options.raw_flags.iter())
        .chain(project.cxx_options.raw_flags.iter())
        .chain(project.asm_options.raw_flags.iter())
    {
        validate_no_control_chars_str("compiler/linker flag", f)?;
    }
    for b in project
        .boolean_options
        .iter()
        .chain(project.c_options.boolean_options.iter())
        .chain(project.cxx_options.boolean_options.iter())
        .chain(project.asm_options.boolean_options.iter())
        .chain(project.linker_boolean_options.iter())
    {
        validate_boolean_option_no_control_chars(b)?;
    }

    // Resolve and stage static libraries and user object files into imported/libs/ and imported/objs/
    resolve_libraries_and_objects(&mut project, &canon_source_root, &approved_roots)?;

    // Validate linker script, allowing parent/absolute paths only when they resolve
    // inside source_root or an approved external root.
    if let Some(ref mut ld) = project.linker_script {
        validate_no_control_chars_str("linker script", &ld.raw_reference)?;
        if validate_safe_relative_path(&ld.raw_reference).is_ok() {
            ensure_no_symlinks_relative_if_exists(
                &canon_source_root,
                Path::new(&ld.raw_reference),
                &ld.raw_reference,
            )?;
        } else {
            match resolve_path_within_approved_roots(
                &ld.raw_reference,
                &canon_source_root,
                &approved_roots,
            )? {
                ApprovedTarget::InsideSourceRoot { canon_path, .. }
                | ApprovedTarget::InsideExternalRoot { canon_path, .. } => {
                    if !canon_path.is_file() {
                        return Err(format!(
                            "approved external linker script '{}' ('{}') is not a regular file",
                            ld.raw_reference,
                            canon_path.display()
                        ));
                    }
                    ld.source_path = Some(canon_path);
                }
            }
        }
    }

    // Process Eclipse linked resources: vendor those inside source_root or an approved
    // external root into imported/linked/<name>/, and skip unapproved external links
    // with a warning rather than aborting or falsely marking them as Resolved.
    let mut source_files_set: BTreeSet<String> = project.source_files.iter().cloned().collect();
    let mut linked_files_to_copy: Vec<LinkedCopyFile> = Vec::new();
    let mut seen_link_names: BTreeSet<String> = BTreeSet::new();
    let excluded_patterns = project.excluded_patterns.clone();

    for lr in &mut project.linked_resources {
        validate_no_control_chars_str("linked resource name", &lr.name)?;
        let norm_name = normalize_rel_path(&lr.name);
        if norm_name.is_empty() {
            return Err(format!(
                "unsafe linked resource name '{}' (path traversal rejected)",
                lr.name
            ));
        }
        validate_safe_relative_path(&norm_name)?;
        if !seen_link_names.insert(norm_name.clone()) {
            return Err(format!(
                "duplicate Eclipse linked resource name '{}' (collides under imported/linked/{norm_name})",
                lr.name
            ));
        }

        match &lr.status {
            LinkedResourceStatus::Missing(_) | LinkedResourceStatus::Unresolved(_) => continue,
            LinkedResourceStatus::Copied(_)
            | LinkedResourceStatus::SkippedApprovalRequired(_)
            | LinkedResourceStatus::Skipped(_) => {}
        }

        let Some(raw_target) = lr.resolved_path.clone() else {
            continue;
        };
        validate_no_control_chars_path("linked resource path", &raw_target)?;

        let meta = match fs::symlink_metadata(&raw_target) {
            Ok(m) => m,
            Err(_) => {
                lr.status = LinkedResourceStatus::Missing(lr.raw_location.clone());
                continue;
            }
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing symlinked linked resource '{}' -> '{}' (symlinks are rejected for safety)",
                lr.name,
                raw_target.display()
            ));
        }

        let canon_target = fs::canonicalize(&raw_target).map_err(|e| {
            format!(
                "failed to canonicalize linked resource '{}' ('{}'): {e}",
                lr.name,
                raw_target.display()
            )
        })?;

        let matched_root_canon = if canon_target.starts_with(&canon_source_root) {
            Some(canon_source_root.as_path())
        } else {
            approved_roots
                .iter()
                .find(|r| canon_target.starts_with(&r.canon_path))
                .map(|r| r.canon_path.as_path())
        };

        let Some(matched_root_canon) = matched_root_canon else {
            lr.status = LinkedResourceStatus::SkippedApprovalRequired(lr.raw_location.clone());
            project.warnings.push(ImportWarning {
                category: "linked-resource".to_string(),
                message: format!(
                    "Skipped Eclipse linked resource '{}' pointing outside project root ('{}')",
                    lr.name, lr.raw_location
                ),
                remediation: "Re-run with --allow-external-root <DIR> pointing to the external directory to vendor this linked resource.".to_string(),
            });
            continue;
        };

        if let Ok(rel_from_source) = raw_target.strip_prefix(&canon_source_root) {
            ensure_no_symlinks_relative(
                &canon_source_root,
                rel_from_source,
                &lr.raw_location,
                false,
            )?;
        }
        ensure_no_symlinks_within_root(&raw_target, matched_root_canon, &lr.raw_location)?;

        let before_count = linked_files_to_copy.len();
        let mut skip_reason: Option<&'static str> = None;

        if canon_target.is_dir() {
            collect_linked_dir_entries(
                &norm_name,
                &canon_target,
                &canon_target,
                &excluded_patterns,
                &mut source_files_set,
                &mut resolved_include_paths,
                &mut linked_files_to_copy,
            )?;
            if linked_files_to_copy.len() == before_count {
                skip_reason = Some("no importable source or header files");
            }
        } else if canon_target.is_file() {
            if eclipse::is_excluded(&norm_name, &excluded_patterns) {
                skip_reason = Some("excluded by project filter");
            } else {
                let dest_rel = format!("linked/{norm_name}");
                validate_safe_relative_path(&dest_rel)?;
                if is_source_file_ext(&canon_target) {
                    source_files_set.insert(dest_rel.clone());
                    linked_files_to_copy.push(LinkedCopyFile {
                        source_path: canon_target.clone(),
                        dest_rel_under_imported: dest_rel,
                    });
                } else if is_header_file_ext(&canon_target) {
                    if let Some(parent) = Path::new(&dest_rel).parent() {
                        let parent_rel = normalize_rel_path(&parent.to_string_lossy());
                        if !parent_rel.is_empty() {
                            resolved_include_paths.insert(parent_rel);
                        }
                    }
                    linked_files_to_copy.push(LinkedCopyFile {
                        source_path: canon_target.clone(),
                        dest_rel_under_imported: dest_rel,
                    });
                } else {
                    skip_reason = Some("not a C/C++/asm source or header file");
                }
            }
        } else {
            skip_reason = Some("not a regular file or directory");
        }

        lr.resolved_path = Some(canon_target);
        if linked_files_to_copy.len() > before_count {
            lr.status = LinkedResourceStatus::Copied(format!("imported/linked/{norm_name}"));
        } else {
            lr.status = LinkedResourceStatus::Skipped(
                skip_reason
                    .unwrap_or("no importable source or header files")
                    .to_string(),
            );
        }
    }

    project.source_files = source_files_set.into_iter().collect();
    project.include_paths = resolved_include_paths.into_iter().collect();
    project.c_options.include_paths = resolved_c_includes.into_iter().collect();
    project.cxx_options.include_paths = resolved_cxx_includes.into_iter().collect();
    project.asm_options.include_paths = resolved_asm_includes.into_iter().collect();
    project.external_includes = external_includes;
    project.linked_files_to_copy = linked_files_to_copy;

    Ok(project)
}

fn resolve_include_list(
    raw_includes: &[String],
    canon_source_root: &Path,
    approved_roots: &[ApprovedExternalRoot],
    external_includes_seen: &mut BTreeSet<String>,
    external_includes: &mut Vec<ExternalInclude>,
) -> Result<BTreeSet<String>, String> {
    let mut resolved: BTreeSet<String> = BTreeSet::new();
    for inc in raw_includes {
        validate_no_control_chars_str("include path", inc)?;
        if validate_safe_relative_path(inc).is_ok() {
            resolved.insert(inc.clone());
            continue;
        }
        match resolve_path_within_approved_roots(inc, canon_source_root, approved_roots)? {
            ApprovedTarget::InsideSourceRoot { rel_path, .. } => {
                if !rel_path.is_empty() {
                    resolved.insert(rel_path);
                }
            }
            ApprovedTarget::InsideExternalRoot {
                canon_path,
                root_slug,
                rel_in_root,
            } => {
                if !canon_path.is_dir() {
                    return Err(format!(
                        "approved external include path '{}' ('{}') is not a directory",
                        inc,
                        canon_path.display()
                    ));
                }
                let dest_rel = if rel_in_root.is_empty() {
                    format!("external/{root_slug}")
                } else {
                    format!("external/{root_slug}/{rel_in_root}")
                };
                validate_safe_relative_path(&dest_rel)?;
                resolved.insert(dest_rel.clone());
                if external_includes_seen.insert(dest_rel.clone()) {
                    external_includes.push(ExternalInclude {
                        raw_reference: inc.clone(),
                        source_dir: canon_path,
                        dest_rel_under_imported: dest_rel,
                    });
                }
            }
        }
    }
    Ok(resolved)
}

fn resolve_workspace_sibling_include(
    sib: &WorkspaceSiblingInclude,
    canon_source_root: &Path,
    approved_roots: &[ApprovedExternalRoot],
    external_includes_seen: &mut BTreeSet<String>,
    external_includes: &mut Vec<ExternalInclude>,
    warnings: &mut Vec<ImportWarning>,
) -> Result<Option<String>, String> {
    validate_no_control_chars_str("workspace include path", &sib.expanded_path)?;
    match resolve_path_within_approved_roots(&sib.expanded_path, canon_source_root, approved_roots)
    {
        Ok(ApprovedTarget::InsideSourceRoot { rel_path, .. }) => {
            if rel_path.is_empty() {
                Ok(None)
            } else {
                Ok(Some(rel_path))
            }
        }
        Ok(ApprovedTarget::InsideExternalRoot {
            canon_path,
            root_slug,
            rel_in_root,
        }) => {
            if !canon_path.is_dir() {
                warnings.push(ImportWarning {
                    category: "workspace-include".to_string(),
                    message: format!(
                        "Workspace sibling include '{}' ('{}') is not a directory",
                        sib.raw_reference, sib.expanded_path
                    ),
                    remediation:
                        "Verify the sibling project path exists and points to a header directory."
                            .to_string(),
                });
                return Ok(None);
            }
            let dest_rel = if rel_in_root.is_empty() {
                format!("external/{root_slug}")
            } else {
                format!("external/{root_slug}/{rel_in_root}")
            };
            validate_safe_relative_path(&dest_rel)?;
            if external_includes_seen.insert(dest_rel.clone()) {
                external_includes.push(ExternalInclude {
                    raw_reference: sib.raw_reference.clone(),
                    source_dir: canon_path,
                    dest_rel_under_imported: dest_rel.clone(),
                });
            }
            Ok(Some(dest_rel))
        }
        Err(err) => {
            if err.contains("symlink") {
                return Err(err);
            }
            warnings.push(ImportWarning {
                category: "workspace-include".to_string(),
                message: format!(
                    "Skipped unapproved Eclipse workspace sibling include '{}' (resolved to '{}')",
                    sib.raw_reference, sib.expanded_path
                ),
                remediation: "Re-run with --allow-external-root <WORKSPACE_DIR> to vendor headers from the sibling Eclipse project.".to_string(),
            });
            Ok(None)
        }
    }
}

struct BinaryStageCtx<'a> {
    canon_source_root: &'a Path,
    approved_roots: &'a [ApprovedExternalRoot],
    seen_dests: BTreeSet<String>,
    vendored_binaries: &'a mut Vec<VendoredBinary>,
    link_libraries: &'a mut Vec<String>,
    warnings: &'a mut Vec<ImportWarning>,
}

impl<'a> BinaryStageCtx<'a> {
    fn stage_file_ref(&mut self, raw_ref: &str, kind: VendoredBinaryKind) -> Result<bool, String> {
        validate_no_control_chars_str("binary artifact path", raw_ref)?;
        let (subdir, kind_label, ext_cat) = match kind {
            VendoredBinaryKind::StaticLibrary => ("libs", "static library", "external-library"),
            VendoredBinaryKind::ObjectFile => ("objs", "object file", "external-object"),
        };

        if validate_safe_relative_path(raw_ref).is_ok() {
            let local_candidate = self.canon_source_root.join(raw_ref);
            if fs::symlink_metadata(&local_candidate).is_err() {
                return Ok(false);
            }
            ensure_no_symlinks_relative(
                self.canon_source_root,
                Path::new(raw_ref),
                raw_ref,
                false,
            )?;
            let canon_path = fs::canonicalize(&local_candidate).map_err(|e| {
                format!(
                    "failed to canonicalize {kind_label} '{}': {e}",
                    local_candidate.display()
                )
            })?;
            if !canon_path.starts_with(self.canon_source_root) {
                return Err(format!(
                    "unsafe {kind_label} path '{raw_ref}' escapes project root (path traversal rejected)"
                ));
            }
            if !canon_path.is_file() {
                return Ok(false);
            }
            let norm_rel = normalize_rel_path(raw_ref);
            let dest_rel = format!("{subdir}/{norm_rel}");
            validate_safe_relative_path(&dest_rel)?;
            self.record_vendored(raw_ref, canon_path, dest_rel, kind, kind_label);
            return Ok(true);
        }

        match resolve_path_within_approved_roots(
            raw_ref,
            self.canon_source_root,
            self.approved_roots,
        ) {
            Ok(ApprovedTarget::InsideSourceRoot {
                canon_path,
                rel_path,
            }) => {
                if !canon_path.is_file() || rel_path.is_empty() {
                    return Ok(false);
                }
                let dest_rel = format!("{subdir}/{rel_path}");
                validate_safe_relative_path(&dest_rel)?;
                self.record_vendored(raw_ref, canon_path, dest_rel, kind, kind_label);
                Ok(true)
            }
            Ok(ApprovedTarget::InsideExternalRoot {
                canon_path,
                root_slug,
                rel_in_root,
            }) => {
                if !canon_path.is_file() || rel_in_root.is_empty() {
                    return Ok(false);
                }
                let dest_rel = format!("{subdir}/external/{root_slug}/{rel_in_root}");
                validate_safe_relative_path(&dest_rel)?;
                self.record_vendored(raw_ref, canon_path, dest_rel, kind, kind_label);
                Ok(true)
            }
            Err(err) => {
                if err.contains("symlink") {
                    return Err(err);
                }
                self.warnings.push(ImportWarning {
                    category: ext_cat.to_string(),
                    message: format!(
                        "Skipped unapproved or missing external {kind_label} '{raw_ref}'"
                    ),
                    remediation: "Re-run with --allow-external-root <DIR> pointing to the external directory containing the binary, or copy it into the project.".to_string(),
                });
                Ok(true)
            }
        }
    }

    fn record_vendored(
        &mut self,
        raw_ref: &str,
        canon_path: PathBuf,
        dest_rel: String,
        kind: VendoredBinaryKind,
        kind_label: &str,
    ) {
        if self.seen_dests.insert(dest_rel.clone()) {
            self.vendored_binaries.push(VendoredBinary {
                raw_reference: raw_ref.to_string(),
                source_path: canon_path,
                dest_rel_under_imported: dest_rel.clone(),
                kind,
            });
            self.link_libraries.push(format!("imported/{dest_rel}"));
            self.warnings.push(ImportWarning {
                category: "vendor-binary".to_string(),
                message: format!(
                    "Vendored prebuilt {kind_label} '{raw_ref}' to 'imported/{dest_rel}'; binary ABI compatibility with Clang/LLD is not guaranteed"
                ),
                remediation: "Rebuild this archive/object from source with RustAuto Clang if link errors or vendor ABI mismatches (TASKING/HighTec/CC-RH) occur.".to_string(),
            });
        }
    }
}

struct ResolvedLibSearchDir {
    canon_dir: PathBuf,
    dest_prefix: String,
}

fn resolve_libraries_and_objects(
    project: &mut ImportedProject,
    canon_source_root: &Path,
    approved_roots: &[ApprovedExternalRoot],
) -> Result<(), String> {
    let lib_search_paths = project.library_search_paths.clone();
    let raw_libraries = project.raw_libraries.clone();
    let raw_user_objs = project.raw_user_objs.clone();
    let vendored_binaries = &mut project.vendored_binaries;
    let link_libraries = &mut project.link_libraries;
    let warnings = &mut project.warnings;
    let mut search_dirs: Vec<ResolvedLibSearchDir> = vec![ResolvedLibSearchDir {
        canon_dir: canon_source_root.to_path_buf(),
        dest_prefix: "libs".to_string(),
    }];

    for raw_dir in &lib_search_paths {
        validate_no_control_chars_str("library search path", raw_dir)?;
        if validate_safe_relative_path(raw_dir).is_ok() {
            let local_dir = canon_source_root.join(raw_dir);
            if fs::symlink_metadata(&local_dir).is_ok() {
                ensure_no_symlinks_relative(canon_source_root, Path::new(raw_dir), raw_dir, false)?;
                let canon_dir = fs::canonicalize(&local_dir).map_err(|e| {
                    format!(
                        "failed to canonicalize library search path '{}': {e}",
                        local_dir.display()
                    )
                })?;
                if canon_dir.is_dir() && canon_dir.starts_with(canon_source_root) {
                    let norm = normalize_rel_path(raw_dir);
                    let dest_prefix = if norm.is_empty() {
                        "libs".to_string()
                    } else {
                        format!("libs/{norm}")
                    };
                    search_dirs.push(ResolvedLibSearchDir {
                        canon_dir,
                        dest_prefix,
                    });
                }
            }
            continue;
        }
        match resolve_path_within_approved_roots(raw_dir, canon_source_root, approved_roots) {
            Ok(ApprovedTarget::InsideSourceRoot {
                canon_path,
                rel_path,
            }) => {
                if canon_path.is_dir() {
                    let dest_prefix = if rel_path.is_empty() {
                        "libs".to_string()
                    } else {
                        format!("libs/{rel_path}")
                    };
                    search_dirs.push(ResolvedLibSearchDir {
                        canon_dir: canon_path,
                        dest_prefix,
                    });
                }
            }
            Ok(ApprovedTarget::InsideExternalRoot {
                canon_path,
                root_slug,
                rel_in_root,
            }) => {
                if canon_path.is_dir() {
                    let dest_prefix = if rel_in_root.is_empty() {
                        format!("libs/external/{root_slug}")
                    } else {
                        format!("libs/external/{root_slug}/{rel_in_root}")
                    };
                    search_dirs.push(ResolvedLibSearchDir {
                        canon_dir: canon_path,
                        dest_prefix,
                    });
                }
            }
            Err(err) => {
                if err.contains("symlink") {
                    return Err(err);
                }
                warnings.push(ImportWarning {
                    category: "library-search-path".to_string(),
                    message: format!("Skipped unapproved external library search path '{raw_dir}'"),
                    remediation: "Re-run with --allow-external-root <DIR> to allow resolving static libraries from this directory.".to_string(),
                });
            }
        }
    }

    let mut stage = BinaryStageCtx {
        canon_source_root,
        approved_roots,
        seen_dests: BTreeSet::new(),
        vendored_binaries,
        link_libraries,
        warnings,
    };

    for raw_lib in &raw_libraries {
        let trimmed = raw_lib.trim().trim_matches('"');
        if trimmed.is_empty() {
            continue;
        }
        validate_no_control_chars_str("library reference", trimmed)?;
        let looks_like_path = trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.ends_with(".a")
            || trimmed.ends_with(".lib");
        if looks_like_path {
            if stage.stage_file_ref(trimmed, VendoredBinaryKind::StaticLibrary)? {
                continue;
            }
            if trimmed.contains('/') || trimmed.contains('\\') {
                stage.warnings.push(ImportWarning {
                    category: "missing-library".to_string(),
                    message: format!("Referenced static library '{trimmed}' was not found"),
                    remediation: "Copy the archive into imported/libs/ and add it to target_link_libraries in CMakeLists.txt.".to_string(),
                });
                continue;
            }
        }

        let short_name = trimmed.strip_prefix("-l").unwrap_or(trimmed).trim();
        if short_name.is_empty() {
            continue;
        }
        let candidates = [
            format!("lib{short_name}.a"),
            format!("{short_name}.a"),
            format!("{short_name}.lib"),
            format!("lib{short_name}.lib"),
            short_name.to_string(),
        ];
        let mut found = false;
        'search: for sdir in &search_dirs {
            for cand in &candidates {
                let p = sdir.canon_dir.join(cand);
                if let Ok(meta) = fs::symlink_metadata(&p) {
                    if meta.file_type().is_symlink() {
                        return Err(format!(
                            "refusing symlinked static library '{}' (symlinks are rejected for safety)",
                            p.display()
                        ));
                    }
                    if meta.file_type().is_file() {
                        let canon_file = fs::canonicalize(&p).map_err(|e| {
                            format!(
                                "failed to canonicalize static library '{}': {e}",
                                p.display()
                            )
                        })?;
                        let dest_rel = format!("{}/{cand}", sdir.dest_prefix);
                        validate_safe_relative_path(&dest_rel)?;
                        stage.record_vendored(
                            trimmed,
                            canon_file,
                            dest_rel,
                            VendoredBinaryKind::StaticLibrary,
                            "static library",
                        );
                        found = true;
                        break 'search;
                    }
                }
            }
        }
        if !found {
            stage.warnings.push(ImportWarning {
                category: "missing-library".to_string(),
                message: format!(
                    "Library '{trimmed}' was not found in project or approved library search paths"
                ),
                remediation: "Copy the static archive into imported/libs/ (or pass --allow-external-root <DIR>) and wire it in target_link_libraries if needed.".to_string(),
            });
        }
    }

    for raw_obj in &raw_user_objs {
        let trimmed = raw_obj.trim().trim_matches('"');
        if trimmed.is_empty() {
            continue;
        }
        if !stage.stage_file_ref(trimmed, VendoredBinaryKind::ObjectFile)? {
            stage.warnings.push(ImportWarning {
                category: "missing-object".to_string(),
                message: format!("Referenced user object file '{trimmed}' was not found"),
                remediation: "Copy the object file into imported/objs/ and add it to target_link_libraries in CMakeLists.txt.".to_string(),
            });
        }
    }

    Ok(())
}

struct ApprovedExternalRoot {
    canon_path: PathBuf,
    slug: String,
}

enum ApprovedTarget {
    InsideSourceRoot {
        canon_path: PathBuf,
        rel_path: String,
    },
    InsideExternalRoot {
        canon_path: PathBuf,
        root_slug: String,
        rel_in_root: String,
    },
}

fn sanitize_external_root_slug(path: &Path) -> String {
    let raw = path.file_name().and_then(|s| s.to_str()).unwrap_or("root");
    let mut slug = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            slug.push(ch);
        } else {
            slug.push('_');
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "root".to_string()
    } else {
        trimmed.to_string()
    }
}

fn resolve_approved_external_roots(
    raw_roots: &[PathBuf],
) -> Result<Vec<ApprovedExternalRoot>, String> {
    let mut resolved: Vec<ApprovedExternalRoot> = Vec::new();
    let mut seen_paths: BTreeSet<PathBuf> = BTreeSet::new();
    let mut seen_slugs: BTreeSet<String> = BTreeSet::new();

    for raw in raw_roots {
        validate_no_control_chars_path("--allow-external-root", raw)?;
        let meta = fs::symlink_metadata(raw).map_err(|e| {
            format!(
                "approved external root '{}' is not accessible: {e}",
                raw.display()
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing symlinked --allow-external-root '{}' (symlinks are rejected for safety)",
                raw.display()
            ));
        }
        if !meta.file_type().is_dir() {
            return Err(format!(
                "approved external root '{}' is not a directory",
                raw.display()
            ));
        }
        let canon = fs::canonicalize(raw).map_err(|e| {
            format!(
                "failed to canonicalize --allow-external-root '{}': {e}",
                raw.display()
            )
        })?;
        if !seen_paths.insert(canon.clone()) {
            continue;
        }
        let base_slug = sanitize_external_root_slug(&canon);
        let mut slug = base_slug.clone();
        let mut suffix = 2usize;
        while !seen_slugs.insert(slug.clone()) {
            slug = format!("{base_slug}_{suffix}");
            suffix += 1;
        }
        resolved.push(ApprovedExternalRoot {
            canon_path: canon,
            slug,
        });
    }

    Ok(resolved)
}

fn ensure_no_symlinks_relative(
    base_canon: &Path,
    rel: &Path,
    raw_display: &str,
    missing_as_traversal: bool,
) -> Result<PathBuf, String> {
    let mut cur = base_canon.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() {
                    return Err(format!(
                        "unsafe path '{raw_display}' escapes project root (path traversal rejected); pass --allow-external-root <DIR> to approve an external directory"
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(format!(
                                "refusing symlinked path component '{}' in '{raw_display}' (symlinks are rejected for safety)",
                                cur.display()
                            ));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound && missing_as_traversal => {
                        return Err(format!(
                            "unsafe path '{raw_display}' escapes project root (path traversal rejected); pass --allow-external-root <DIR> to approve an external directory"
                        ));
                    }
                    Err(e) => {
                        return Err(format!(
                            "failed to inspect path component '{}': {e}",
                            cur.display()
                        ));
                    }
                }
            }
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "unsafe path '{raw_display}' (expected relative path)"
                ));
            }
        }
    }
    Ok(cur)
}

fn ensure_no_symlinks_relative_if_exists(
    base_canon: &Path,
    rel: &Path,
    raw_display: &str,
) -> Result<(), String> {
    let mut cur = base_canon.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() {
                    return Err(format!(
                        "unsafe path '{raw_display}' escapes project root (path traversal rejected)"
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(format!(
                                "refusing symlinked path component '{}' in '{raw_display}' (symlinks are rejected for safety)",
                                cur.display()
                            ));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                    Err(e) => {
                        return Err(format!(
                            "failed to inspect path component '{}': {e}",
                            cur.display()
                        ));
                    }
                }
            }
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "unsafe path '{raw_display}' (expected relative path)"
                ));
            }
        }
    }
    Ok(())
}

fn ensure_no_symlinks_within_root(
    candidate: &Path,
    matched_root_canon: &Path,
    raw_display: &str,
) -> Result<(), String> {
    let components: Vec<Component<'_>> = candidate.components().collect();
    let mut prefix = PathBuf::new();
    let mut matched_idx: Option<usize> = None;

    for (idx, comp) in components.iter().enumerate() {
        prefix.push(comp.as_os_str());
        if matches!(comp, Component::Prefix(_))
            && matches!(components.get(idx + 1), Some(Component::RootDir))
        {
            continue;
        }
        if let Ok(canon_prefix) = fs::canonicalize(&prefix)
            && canon_prefix.starts_with(matched_root_canon)
        {
            if canon_prefix != matched_root_canon {
                return Err(format!(
                    "refusing symlinked path '{raw_display}' (enters approved root via symlink)"
                ));
            }
            let meta = fs::symlink_metadata(&prefix).map_err(|e| {
                format!(
                    "failed to inspect path component '{}': {e}",
                    prefix.display()
                )
            })?;
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing symlinked path component '{}' in '{raw_display}' (symlinks are rejected for safety)",
                    prefix.display()
                ));
            }
            matched_idx = Some(idx);
            break;
        }
    }

    let Some(root_idx) = matched_idx else {
        return Err(format!(
            "refusing symlinked path '{raw_display}' (symlinks are rejected for safety)"
        ));
    };

    let mut cur = matched_root_canon.to_path_buf();
    for comp in &components[root_idx + 1..] {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() || !cur.starts_with(matched_root_canon) {
                    return Err(format!(
                        "unsafe path '{raw_display}' traverses outside approved root (path traversal rejected)"
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                let meta = fs::symlink_metadata(&cur).map_err(|e| {
                    format!("failed to inspect path component '{}': {e}", cur.display())
                })?;
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing symlinked path component '{}' in '{raw_display}' (symlinks are rejected for safety)",
                        cur.display()
                    ));
                }
            }
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!("unsafe path '{raw_display}'"));
            }
        }
    }
    Ok(())
}

fn resolve_path_within_approved_roots(
    raw: &str,
    canon_source_root: &Path,
    approved_roots: &[ApprovedExternalRoot],
) -> Result<ApprovedTarget, String> {
    let trimmed = raw.trim();
    let raw_path = Path::new(trimmed);
    let is_abs = raw_path.is_absolute();

    let candidate = if is_abs {
        let abs_path = raw_path.to_path_buf();
        if let Ok(meta) = fs::symlink_metadata(&abs_path)
            && meta.file_type().is_symlink()
        {
            return Err(format!(
                "refusing symlinked path '{raw}' (symlinks are rejected for safety)"
            ));
        }
        abs_path
    } else {
        ensure_no_symlinks_relative(canon_source_root, raw_path, raw, true)?
    };

    let canon_target = fs::canonicalize(&candidate).map_err(|_| {
        format!(
            "unsafe path '{raw}' escapes project root (path traversal rejected); pass --allow-external-root <DIR> to approve an external directory"
        )
    })?;

    if canon_target.starts_with(canon_source_root) {
        if is_abs {
            ensure_no_symlinks_within_root(&candidate, canon_source_root, raw)?;
        }
        let rel_path = {
            let rel = canon_target
                .strip_prefix(canon_source_root)
                .map_err(|_| format!("failed to compute relative path for '{raw}'"))?;
            normalize_rel_path(&rel.to_string_lossy())
        };
        return Ok(ApprovedTarget::InsideSourceRoot {
            canon_path: canon_target,
            rel_path,
        });
    }

    for root in approved_roots {
        if canon_target.starts_with(&root.canon_path) {
            if is_abs {
                ensure_no_symlinks_within_root(&candidate, &root.canon_path, raw)?;
            }
            let rel_in_root = {
                let rel = canon_target
                    .strip_prefix(&root.canon_path)
                    .map_err(|_| format!("failed to compute relative path for '{raw}'"))?;
                normalize_rel_path(&rel.to_string_lossy())
            };
            return Ok(ApprovedTarget::InsideExternalRoot {
                canon_path: canon_target,
                root_slug: root.slug.clone(),
                rel_in_root,
            });
        }
    }

    Err(format!(
        "unsafe path '{raw}' escapes project root (path traversal rejected); pass --allow-external-root <DIR> to approve an external directory"
    ))
}

fn collect_linked_dir_entries(
    link_name: &str,
    base_dir: &Path,
    dir: &Path,
    exclusions: &[String],
    source_files: &mut BTreeSet<String>,
    include_paths: &mut BTreeSet<String>,
    copy_files: &mut Vec<LinkedCopyFile>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read linked directory '{}': {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || matches!(
                name_str.as_ref(),
                "Debug" | "Release" | "Default" | "build" | "target" | "__pycache__"
            )
        {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("failed to inspect linked path '{}': {e}", path.display()))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Err(format!(
                "refusing symlinked path '{}' inside linked resource '{}' (symlinks are rejected for safety)",
                path.display(),
                link_name
            ));
        }

        let sub_rel = path
            .strip_prefix(base_dir)
            .map_err(|e| format!("failed to compute relative path: {e}"))?;
        let sub_rel_str = normalize_rel_path(&sub_rel.to_string_lossy());
        let eclipse_rel = format!("{link_name}/{sub_rel_str}");
        if eclipse::is_excluded(&eclipse_rel, exclusions) {
            continue;
        }

        if ft.is_dir() {
            collect_linked_dir_entries(
                link_name,
                base_dir,
                &path,
                exclusions,
                source_files,
                include_paths,
                copy_files,
            )?;
        } else if ft.is_file() {
            let dest_rel = format!("linked/{link_name}/{sub_rel_str}");
            validate_safe_relative_path(&dest_rel)?;
            if is_source_file_ext(&path) {
                source_files.insert(dest_rel.clone());
                copy_files.push(LinkedCopyFile {
                    source_path: path,
                    dest_rel_under_imported: dest_rel,
                });
            } else if is_header_file_ext(&path) {
                if let Some(parent) = Path::new(&dest_rel).parent() {
                    let parent_rel = normalize_rel_path(&parent.to_string_lossy());
                    if !parent_rel.is_empty() {
                        include_paths.insert(parent_rel);
                    }
                }
                copy_files.push(LinkedCopyFile {
                    source_path: path,
                    dest_rel_under_imported: dest_rel,
                });
            }
        }
    }

    Ok(())
}

enum InputKind {
    CsPlusFile(PathBuf),
    EclipseDir(PathBuf, VendorIde),
}

fn resolve_input_kind(path: &Path, requested: VendorIde) -> Result<InputKind, String> {
    if path.is_file() {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if ext == "mtpj" {
            if matches!(
                requested,
                VendorIde::Ads | VendorIde::HighTec | VendorIde::E2Studio
            ) {
                return Err(format!(
                    "input '{}' is a Renesas CS+ .mtpj file, which conflicts with --ide {}",
                    path.display(),
                    requested.as_str()
                ));
            }
            return Ok(InputKind::CsPlusFile(path.to_path_buf()));
        }
        if file_name == ".cproject" || file_name == ".project" {
            let parent = path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf();
            return Ok(InputKind::EclipseDir(parent, requested));
        }
        return Err(format!(
            "unsupported vendor project file '{}' (expected a .mtpj file or a directory containing .project/.cproject or .mtpj)",
            path.display()
        ));
    }

    // Directory input
    let has_cproject = path.join(".cproject").is_file();
    let mtpj_file = find_mtpj_in_dir(path)?;

    match requested {
        VendorIde::CsPlus => {
            let Some(mtpj) = mtpj_file else {
                return Err(format!(
                    "no .mtpj file found in '{}' for --ide csplus",
                    path.display()
                ));
            };
            Ok(InputKind::CsPlusFile(mtpj))
        }
        VendorIde::Ads | VendorIde::HighTec | VendorIde::E2Studio => {
            if !has_cproject {
                return Err(format!(
                    "no .cproject file found in '{}' for --ide {}",
                    path.display(),
                    requested.as_str()
                ));
            }
            Ok(InputKind::EclipseDir(path.to_path_buf(), requested))
        }
        VendorIde::Auto => {
            if has_cproject {
                Ok(InputKind::EclipseDir(path.to_path_buf(), VendorIde::Auto))
            } else if let Some(mtpj) = mtpj_file {
                Ok(InputKind::CsPlusFile(mtpj))
            } else {
                Err(format!(
                    "could not detect a supported vendor IDE project in '{}' (expected .cproject/.project or *.mtpj)",
                    path.display()
                ))
            }
        }
    }
}

fn find_mtpj_in_dir(dir: &Path) -> Result<Option<PathBuf>, String> {
    let mut found = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory '{}': {e}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
        let p = entry.path();
        if p.is_file()
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("mtpj"))
        {
            found.push(p);
        }
    }
    found.sort();
    Ok(found.into_iter().next())
}

/// Prepares the full import plan (target/CPU resolution, flag translation,
/// read-only pragma scan, warnings) without writing any files.
pub fn prepare_import(
    from_ide: &Path,
    requested_ide: VendorIde,
    requested_config: Option<&str>,
    cli_target: Option<&str>,
    cli_cpu: Option<&str>,
) -> Result<PreparedImport, String> {
    prepare_import_with_roots(
        from_ide,
        requested_ide,
        requested_config,
        cli_target,
        cli_cpu,
        &[],
    )
}

/// Prepares the full import plan with optional approved external roots
/// (`--allow-external-root`) without writing any files.
pub fn prepare_import_with_roots(
    from_ide: &Path,
    requested_ide: VendorIde,
    requested_config: Option<&str>,
    cli_target: Option<&str>,
    cli_cpu: Option<&str>,
    allow_external_roots: &[PathBuf],
) -> Result<PreparedImport, String> {
    let mut project = parse_vendor_project_with_roots(
        from_ide,
        requested_ide,
        requested_config,
        allow_external_roots,
    )?;
    let resolved =
        mcu::resolve_imported_target_and_cpu(project.detected_mcu.as_deref(), cli_target, cli_cpu)?;
    if let Some(note) = &resolved.fallback_note {
        project.warnings.push(ImportWarning {
            category: "mcu-fallback".to_string(),
            message: note.clone(),
            remediation: format!(
                "Verify memory layout and peripheral definitions for '{}'; pass --cpu <CPU> if a different profile is needed.",
                project.detected_mcu.as_deref().unwrap_or(resolved.cpu)
            ),
        });
    }

    let mut flags = translate_vendor_flags_and_booleans(
        project.ide,
        &project.raw_flags,
        &project.boolean_options,
    );
    let linker_bool_res =
        translate_vendor_flags_and_booleans(project.ide, &[], &project.linker_boolean_options);
    flags.extend_from(&linker_bool_res);

    let c_res = translate_vendor_flags_and_booleans(
        project.ide,
        &project.c_options.raw_flags,
        &project.c_options.boolean_options,
    );
    let cxx_res = translate_vendor_flags_and_booleans(
        project.ide,
        &project.cxx_options.raw_flags,
        &project.cxx_options.boolean_options,
    );
    let asm_res = translate_vendor_flags_and_booleans(
        project.ide,
        &project.asm_options.raw_flags,
        &project.asm_options.boolean_options,
    );

    // Merge link flags, translations, and unmapped flags from language-scoped tools into the
    // master FlagTranslationResult, while keeping language-specific compile flags scoped.
    for scoped_res in [&c_res, &cxx_res, &asm_res] {
        for f in &scoped_res.link_flags {
            if !flags.link_flags.contains(f) {
                flags.link_flags.push(f.clone());
            }
        }
        for tr in &scoped_res.translations {
            if !flags.translations.contains(tr) {
                flags.translations.push(tr.clone());
            }
        }
        for u in &scoped_res.unmapped {
            if !flags
                .unmapped
                .iter()
                .any(|x| x.vendor_flag == u.vendor_flag)
            {
                flags.unmapped.push(u.clone());
            }
        }
    }

    let scoped_flags = ScopedCompileFlags {
        c: c_res.compile_flags,
        cxx: cxx_res.compile_flags,
        asm: asm_res.compile_flags,
    };

    // Expand per-folder (<folderInfo>) and per-file (<fileInfo>) overrides onto matched sources.
    let mut file_override_map: BTreeMap<String, FileCompileOverride> = BTreeMap::new();
    let mut folder_overrides: Vec<&ResourceOverride> = Vec::new();
    let mut file_only_overrides: Vec<&ResourceOverride> = Vec::new();
    for ov in &project.resource_overrides {
        if ov.is_folder {
            folder_overrides.push(ov);
        } else {
            file_only_overrides.push(ov);
        }
    }

    let mut override_warnings: Vec<ImportWarning> = Vec::new();
    for ov in folder_overrides.into_iter().chain(file_only_overrides) {
        let ov_res =
            translate_vendor_flags_and_booleans(project.ide, &ov.raw_flags, &ov.boolean_options);
        for tr in &ov_res.translations {
            if !flags.translations.contains(tr) {
                flags.translations.push(tr.clone());
            }
        }
        for u in &ov_res.unmapped {
            if !flags
                .unmapped
                .iter()
                .any(|x| x.vendor_flag == u.vendor_flag)
            {
                flags.unmapped.push(u.clone());
            }
        }
        for f in &ov_res.link_flags {
            if !flags.link_flags.contains(f) {
                flags.link_flags.push(f.clone());
            }
        }

        let matched_files: Vec<String> = project
            .source_files
            .iter()
            .filter(|src| {
                let path_match = if ov.is_folder {
                    let folder = ov.resource_path.trim_end_matches('/');
                    *src == folder || src.starts_with(&format!("{folder}/"))
                } else {
                    *src == &ov.resource_path
                };
                path_match && ov.scope.matches_source_file(src)
            })
            .cloned()
            .collect();

        if matched_files.is_empty() {
            override_warnings.push(ImportWarning {
                category: "resource-override".to_string(),
                message: format!(
                    "{} {} override for '{}' did not match any imported source file",
                    project.ide.display_name(),
                    if ov.is_folder { "folder" } else { "file" },
                    ov.resource_path
                ),
                remediation: "Verify the file or folder is not excluded and apply any required per-file properties manually in CMakeLists.txt.".to_string(),
            });
            continue;
        }

        for src_rel in matched_files {
            let entry =
                file_override_map
                    .entry(src_rel.clone())
                    .or_insert_with(|| FileCompileOverride {
                        file_rel_path: src_rel,
                        include_paths: Vec::new(),
                        macros: Vec::new(),
                        compile_flags: Vec::new(),
                    });
            for inc in &ov.include_paths {
                if !entry.include_paths.contains(inc) {
                    entry.include_paths.push(inc.clone());
                }
            }
            for mac in &ov.macros {
                if !entry.macros.contains(mac) {
                    entry.macros.push(mac.clone());
                }
            }
            for fl in &ov_res.compile_flags {
                if !entry.compile_flags.contains(fl) {
                    entry.compile_flags.push(fl.clone());
                }
            }
        }
    }
    project.warnings.extend(override_warnings);
    let file_overrides: Vec<FileCompileOverride> = file_override_map
        .into_values()
        .filter(|ov| {
            !ov.include_paths.is_empty() || !ov.macros.is_empty() || !ov.compile_flags.is_empty()
        })
        .collect();

    for unmapped in &flags.unmapped {
        project.warnings.push(ImportWarning {
            category: "unmapped-flag".to_string(),
            message: format!(
                "Unmapped vendor compiler/linker flag '{}'",
                unmapped.vendor_flag
            ),
            remediation: unmapped.remediation.clone(),
        });
    }

    let mut pragma_findings = scan_vendor_pragmas(&project.source_root, &project.source_files);
    for linked in &project.linked_files_to_copy {
        if is_source_file_ext(&linked.source_path) {
            scan_file_for_pragmas(
                &linked.source_path,
                &linked.dest_rel_under_imported,
                &mut pragma_findings,
            );
        }
    }
    if !pragma_findings.is_empty() {
        project.warnings.push(ImportWarning {
            category: "vendor-pragma".to_string(),
            message: format!(
                "Detected {} proprietary vendor #pragma / keyword usage(s) requiring manual review",
                pragma_findings.len()
            ),
            remediation: "Review the Vendor Pragmas & Intrinsics section in IMPORT_REPORT.md; RustAuto does not rewrite C sources automatically.".to_string(),
        });
    }

    Ok(PreparedImport {
        project,
        flags,
        scoped_flags,
        file_overrides,
        pragma_findings,
        target: resolved.target,
        cpu: resolved.cpu,
    })
}

/// Read-only scan of imported C/C++ source files for proprietary TASKING,
/// HighTec, and Renesas CC-RH `#pragma` directives and keywords.
pub fn scan_vendor_pragmas(source_root: &Path, source_files: &[String]) -> Vec<PragmaFinding> {
    let mut findings = Vec::new();
    for rel in source_files {
        let full = source_root.join(rel);
        scan_file_for_pragmas(&full, rel, &mut findings);
    }
    findings
}

fn scan_file_for_pragmas(full: &Path, display_rel: &str, findings: &mut Vec<PragmaFinding>) {
    let Ok(content) = fs::read_to_string(full) else {
        return;
    };
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        let line_no = idx + 1;
        if trimmed.starts_with("#pragma") {
            let rest = trimmed.trim_start_matches("#pragma").trim();
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("section")
                || lower.starts_with("align")
                || lower.starts_with("interrupt")
                || lower.starts_with("inline_asm")
                || lower.starts_with("rambss")
                || lower.starts_with("far")
                || lower.starts_with("near")
                || lower.starts_with("protect")
                || lower.starts_with("optimize")
                || lower.starts_with("noinline")
            {
                findings.push(PragmaFinding {
                    file: display_rel.to_string(),
                    line: line_no,
                    directive: trimmed.to_string(),
                    note: "Replace vendor #pragma with Clang __attribute__((section(...))), __attribute__((aligned(...))), or standard C11/C++17 constructs.".to_string(),
                });
            }
        } else if !trimmed.starts_with("//") && !trimmed.starts_with("/*") {
            for kw in ["__interrupt", "__far", "__near", "__at(", "__sfr", "__asm("] {
                if trimmed.contains(kw) {
                    findings.push(PragmaFinding {
                        file: display_rel.to_string(),
                        line: line_no,
                        directive: kw.to_string(),
                        note: format!(
                            "Vendor extension '{kw}' requires manual porting to Clang attributes or inline assembly."
                        ),
                    });
                }
            }
        }
    }
}

/// Copies imported source files and headers into `<DEST>/imported/` without
/// ever modifying `<SRC_DIR>`.
pub fn copy_imported_sources(
    project: &ImportedProject,
    dest_root: &Path,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let imported_dir = dest_root.join("imported");
    fs::create_dir_all(&imported_dir).map_err(|e| {
        format!(
            "failed to create imported sources directory '{}': {e}",
            imported_dir.display()
        )
    })?;

    let linked_dest_rels: BTreeSet<&str> = project
        .linked_files_to_copy
        .iter()
        .map(|f| f.dest_rel_under_imported.as_str())
        .collect();

    let mut files_to_copy: BTreeSet<String> = BTreeSet::new();
    for src in &project.source_files {
        if !linked_dest_rels.contains(src.as_str())
            || fs::symlink_metadata(project.source_root.join(src)).is_ok()
        {
            files_to_copy.insert(src.clone());
        }
    }

    // Also copy header files under source_root (and declared include paths) so
    // the generated workspace builds standalone without referencing SRC_DIR.
    collect_headers_recursive(
        &project.source_root,
        &project.source_root,
        &mut files_to_copy,
    )?;

    let canon_root = fs::canonicalize(&project.source_root).map_err(|e| {
        format!(
            "failed to canonicalize source root '{}': {e}",
            project.source_root.display()
        )
    })?;

    let mut written_dests: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();

    for rel in files_to_copy {
        validate_safe_relative_path(&rel)?;
        let src_path = project.source_root.join(&rel);
        let meta = match fs::symlink_metadata(&src_path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(format!(
                    "failed to inspect imported source '{}': {e}",
                    src_path.display()
                ));
            }
        };
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to copy symlink '{}' (symlinks are rejected for safety)",
                src_path.display()
            ));
        }
        if !meta.file_type().is_file() {
            continue;
        }
        let canon_src = fs::canonicalize(&src_path).map_err(|e| {
            format!(
                "failed to canonicalize imported source '{}': {e}",
                src_path.display()
            )
        })?;
        if !canon_src.starts_with(&canon_root) {
            return Err(format!(
                "unsafe path '{rel}' resolves outside source root (path traversal rejected)"
            ));
        }
        let dst_path = imported_dir.join(&rel);
        if let Some(prev_src) = written_dests.get(&dst_path) {
            if prev_src != &canon_src {
                return Err(format!(
                    "destination collision at 'imported/{rel}': multiple source files map to the same imported path"
                ));
            }
            continue;
        }
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        fs::copy(&canon_src, &dst_path).map_err(|e| {
            format!(
                "failed to copy '{}' -> '{}': {e}",
                src_path.display(),
                dst_path.display()
            )
        })?;
        written_dests.insert(dst_path.clone(), canon_src);
        written.push(dst_path);
    }

    // Copy approved external include headers into imported/external/...
    for ext_inc in &project.external_includes {
        validate_safe_relative_path(&ext_inc.dest_rel_under_imported)?;
        let canon_dir = fs::canonicalize(&ext_inc.source_dir).map_err(|e| {
            format!(
                "failed to canonicalize external include directory '{}': {e}",
                ext_inc.source_dir.display()
            )
        })?;
        if !is_within_allowed_roots(&canon_dir, &canon_root, &project.approved_external_roots) {
            return Err(format!(
                "unsafe external include directory '{}' resolves outside approved roots (path traversal rejected)",
                ext_inc.raw_reference
            ));
        }
        let dst_inc_dir = imported_dir.join(&ext_inc.dest_rel_under_imported);
        fs::create_dir_all(&dst_inc_dir).map_err(|e| {
            format!(
                "failed to create external include directory '{}': {e}",
                dst_inc_dir.display()
            )
        })?;
        let mut ext_headers: Vec<(PathBuf, String)> = Vec::new();
        collect_external_headers_strict(&canon_dir, &canon_dir, &mut ext_headers)?;
        for (src_hdr, sub_rel) in ext_headers {
            validate_safe_relative_path(&sub_rel)?;
            let canon_hdr = fs::canonicalize(&src_hdr).map_err(|e| {
                format!(
                    "failed to canonicalize external header '{}': {e}",
                    src_hdr.display()
                )
            })?;
            if !is_within_allowed_roots(&canon_hdr, &canon_root, &project.approved_external_roots) {
                return Err(format!(
                    "unsafe external header '{}' resolves outside approved roots (path traversal rejected)",
                    src_hdr.display()
                ));
            }
            let dst_hdr = dst_inc_dir.join(&sub_rel);
            if let Some(prev_src) = written_dests.get(&dst_hdr) {
                if prev_src != &canon_hdr {
                    return Err(format!(
                        "destination collision at 'imported/{}/{sub_rel}': external include header collides with an existing imported file",
                        ext_inc.dest_rel_under_imported
                    ));
                }
                continue;
            }
            if let Some(parent) = dst_hdr.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("failed to create directory '{}': {e}", parent.display())
                })?;
            }
            fs::copy(&canon_hdr, &dst_hdr).map_err(|e| {
                format!(
                    "failed to copy external header '{}' -> '{}': {e}",
                    src_hdr.display(),
                    dst_hdr.display()
                )
            })?;
            written_dests.insert(dst_hdr.clone(), canon_hdr);
            written.push(dst_hdr);
        }
    }

    // Copy approved Eclipse linked resource sources and headers into imported/linked/<name>/
    for linked in &project.linked_files_to_copy {
        validate_safe_relative_path(&linked.dest_rel_under_imported)?;
        let meta = fs::symlink_metadata(&linked.source_path).map_err(|e| {
            format!(
                "failed to inspect linked resource file '{}': {e}",
                linked.source_path.display()
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to copy symlink '{}' (symlinks are rejected for safety)",
                linked.source_path.display()
            ));
        }
        if !meta.file_type().is_file() {
            continue;
        }
        let canon_src = fs::canonicalize(&linked.source_path).map_err(|e| {
            format!(
                "failed to canonicalize linked resource file '{}': {e}",
                linked.source_path.display()
            )
        })?;
        if !is_within_allowed_roots(&canon_src, &canon_root, &project.approved_external_roots) {
            return Err(format!(
                "unsafe linked resource file '{}' resolves outside approved roots (path traversal rejected)",
                linked.source_path.display()
            ));
        }
        let dst_path = imported_dir.join(&linked.dest_rel_under_imported);
        if let Some(prev_src) = written_dests.get(&dst_path) {
            if prev_src != &canon_src {
                return Err(format!(
                    "destination collision at 'imported/{}': linked resource file collides with an existing imported file",
                    linked.dest_rel_under_imported
                ));
            }
            continue;
        }
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        fs::copy(&canon_src, &dst_path).map_err(|e| {
            format!(
                "failed to copy linked file '{}' -> '{}': {e}",
                linked.source_path.display(),
                dst_path.display()
            )
        })?;
        written_dests.insert(dst_path.clone(), canon_src);
        written.push(dst_path);
    }

    // Copy local and approved external static libraries and object files into
    // imported/libs/ and imported/objs/.
    for bin in &project.vendored_binaries {
        validate_safe_relative_path(&bin.dest_rel_under_imported)?;
        let meta = fs::symlink_metadata(&bin.source_path).map_err(|e| {
            format!(
                "failed to inspect vendored binary '{}': {e}",
                bin.source_path.display()
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to copy symlink '{}' (symlinks are rejected for safety)",
                bin.source_path.display()
            ));
        }
        if !meta.file_type().is_file() {
            continue;
        }
        let canon_src = fs::canonicalize(&bin.source_path).map_err(|e| {
            format!(
                "failed to canonicalize vendored binary '{}': {e}",
                bin.source_path.display()
            )
        })?;
        if !is_within_allowed_roots(&canon_src, &canon_root, &project.approved_external_roots) {
            return Err(format!(
                "unsafe vendored binary '{}' resolves outside approved roots (path traversal rejected)",
                bin.raw_reference
            ));
        }
        let dst_path = imported_dir.join(&bin.dest_rel_under_imported);
        if let Some(prev_src) = written_dests.get(&dst_path) {
            if prev_src != &canon_src {
                return Err(format!(
                    "destination collision at 'imported/{}': vendored binary collides with an existing imported file",
                    bin.dest_rel_under_imported
                ));
            }
            continue;
        }
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        fs::copy(&canon_src, &dst_path).map_err(|e| {
            format!(
                "failed to copy vendored binary '{}' -> '{}': {e}",
                bin.source_path.display(),
                dst_path.display()
            )
        })?;
        written_dests.insert(dst_path.clone(), canon_src);
        written.push(dst_path);
    }

    Ok(())
}

fn is_within_allowed_roots(
    canon_path: &Path,
    canon_source_root: &Path,
    approved_external_roots: &[PathBuf],
) -> bool {
    canon_path.starts_with(canon_source_root)
        || approved_external_roots
            .iter()
            .any(|root| canon_path.starts_with(root))
}

fn collect_external_headers_strict(
    base_dir: &Path,
    dir: &Path,
    out: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| {
            format!(
                "failed to read external include directory '{}': {e}",
                dir.display()
            )
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || matches!(
                name_str.as_ref(),
                "Debug" | "Release" | "Default" | "build" | "target" | "__pycache__"
            )
        {
            continue;
        }
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| {
            format!(
                "failed to inspect external include entry '{}': {e}",
                path.display()
            )
        })?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Err(format!(
                "refusing symlinked path '{}' inside approved external root (symlinks are rejected for safety)",
                path.display()
            ));
        }
        if ft.is_dir() {
            collect_external_headers_strict(base_dir, &path, out)?;
        } else if ft.is_file() && is_header_file_ext(&path) {
            let rel = path
                .strip_prefix(base_dir)
                .map_err(|e| format!("failed to compute relative path: {e}"))?;
            out.push((path.clone(), normalize_rel_path(&rel.to_string_lossy())));
        }
    }
    Ok(())
}

fn collect_headers_recursive(
    root: &Path,
    dir: &Path,
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return Ok(());
    };
    let mut entries: Vec<_> = read_dir.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || matches!(
                name_str.as_ref(),
                "Debug" | "Release" | "Default" | "build" | "target" | "__pycache__"
            )
        {
            continue;
        }
        let path = entry.path();
        if let Ok(meta) = fs::symlink_metadata(&path) {
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                collect_headers_recursive(root, &path, out)?;
            } else if ft.is_file()
                && is_header_file_ext(&path)
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.insert(normalize_rel_path(&rel.to_string_lossy()));
            }
        }
    }
    Ok(())
}

fn format_shell_arg(arg: &str) -> String {
    if !arg.is_empty()
        && arg.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b'+' | b':' | b'=')
        })
    {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

fn push_safe_lsl_include_dir(out: &mut Vec<PathBuf>, candidate: &Path) -> Result<(), String> {
    let Ok(meta) = fs::symlink_metadata(candidate) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(());
    }
    let canon = fs::canonicalize(candidate).map_err(|e| {
        format!(
            "failed to canonicalize LSL include directory '{}': {e}",
            candidate.display()
        )
    })?;
    validate_no_control_chars_path("LSL include directory", &canon)?;
    if !out.contains(&canon) {
        out.push(canon);
    }
    Ok(())
}

fn collect_lsl_include_dirs(
    src_script_dir: Option<&Path>,
    canon_source_root: &Path,
    approved_external_roots: &[PathBuf],
    assets: &ResolvedAssets,
) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    if let Some(dir) = src_script_dir {
        push_safe_lsl_include_dir(&mut dirs, dir)?;
    }
    push_safe_lsl_include_dir(&mut dirs, canon_source_root)?;
    for ext_root in approved_external_roots {
        push_safe_lsl_include_dir(&mut dirs, ext_root)?;
    }
    let bundled_lsl_dir = assets.bsp_dir.join("common").join("lsl");
    push_safe_lsl_include_dir(&mut dirs, &bundled_lsl_dir)?;
    Ok(dirs)
}

/// Locates `scripts/lsl-to-ld.py` or `scripts/rlink-to-ld.py` across the
/// toolchain prefix, repository root, or cmake sibling directory.
pub fn locate_linker_translator_script(
    script_name: &str,
    assets: &ResolvedAssets,
) -> Option<PathBuf> {
    let mut candidates = vec![assets.prefix_dir.join("scripts").join(script_name)];
    if let Some(parent) = assets.cmake_dir.parent() {
        candidates.push(parent.join("scripts").join(script_name));
        if let Some(grandparent) = parent.parent() {
            candidates.push(grandparent.join("scripts").join(script_name));
        }
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(repo_root) = rustauto_targets::cli::discover_repo_root(&cwd)
    {
        candidates.push(repo_root.join("scripts").join(script_name));
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Handles copying and optional translation of `.lsl`, `.sub`, or `.ld` linker
/// scripts into `<DEST>/linker/`.
pub fn process_linker_script(
    prepared: &mut PreparedImport,
    dest_root: &Path,
    assets: &ResolvedAssets,
    dry_run: bool,
    written: &mut Vec<PathBuf>,
) -> Result<Option<String>, String> {
    let Some(mut info) = prepared.project.linker_script.clone() else {
        return Ok(None);
    };

    validate_no_control_chars_str("linker script", &info.raw_reference)?;
    if info.source_path.is_none() {
        validate_safe_relative_path(&info.raw_reference)?;
    }

    let file_name = Path::new(&info.raw_reference)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("linker_script")
        .to_string();
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name.contains('/')
        || file_name.contains('\\')
    {
        return Err(format!(
            "unsafe linker script filename '{}' (path traversal rejected)",
            info.raw_reference
        ));
    }
    let stem = Path::new(&file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("linker")
        .to_string();

    let copied_rel = format!("linker/{file_name}");
    info.copied_rel_path = Some(copied_rel.clone());

    let Some(src_path) = info.source_path.clone() else {
        prepared.project.warnings.push(ImportWarning {
            category: "linker-script".to_string(),
            message: format!(
                "Referenced linker script '{}' was not found in source project",
                info.raw_reference
            ),
            remediation: "Copy the linker script manually into linker/ and translate or wire it via target_link_options(-T ...).".to_string(),
        });
        prepared.project.linker_script = Some(info);
        return Ok(None);
    };

    let meta = fs::symlink_metadata(&src_path).map_err(|e| {
        format!(
            "failed to inspect linker script '{}': {e}",
            src_path.display()
        )
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing to copy symlinked linker script '{}' (symlinks are rejected for safety)",
            src_path.display()
        ));
    }
    let canon_root = fs::canonicalize(&prepared.project.source_root).map_err(|e| {
        format!(
            "failed to canonicalize source root '{}': {e}",
            prepared.project.source_root.display()
        )
    })?;
    let canon_src = fs::canonicalize(&src_path).map_err(|e| {
        format!(
            "failed to canonicalize linker script '{}': {e}",
            src_path.display()
        )
    })?;
    let matched_root = if canon_src.starts_with(&canon_root) {
        Some(canon_root.as_path())
    } else {
        prepared
            .project
            .approved_external_roots
            .iter()
            .find(|root| canon_src.starts_with(root))
            .map(PathBuf::as_path)
    };
    let Some(matched_root) = matched_root else {
        return Err(format!(
            "unsafe linker script '{}' resolves outside source root (path traversal rejected); pass --allow-external-root <DIR> to approve an external directory",
            info.raw_reference
        ));
    };
    if validate_safe_relative_path(&info.raw_reference).is_ok() {
        ensure_no_symlinks_relative(
            &canon_root,
            Path::new(&info.raw_reference),
            &info.raw_reference,
            false,
        )?;
    } else {
        ensure_no_symlinks_within_root(&src_path, matched_root, &info.raw_reference)?;
    }

    if !dry_run {
        let dst_path = dest_root.join(&copied_rel);
        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        }
        fs::copy(&canon_src, &dst_path).map_err(|e| {
            format!(
                "failed to copy linker script '{}' -> '{}': {e}",
                src_path.display(),
                dst_path.display()
            )
        })?;
        written.push(dst_path);
    }

    match info.kind {
        LinkerScriptKind::GnuLd => {
            info.translated_ld_rel_path = Some(copied_rel.clone());
            prepared.project.linker_script = Some(info);
            Ok(Some(copied_rel))
        }
        LinkerScriptKind::TaskingLsl | LinkerScriptKind::RenesasSub => {
            let script_name = match info.kind {
                LinkerScriptKind::TaskingLsl => "lsl-to-ld.py",
                LinkerScriptKind::RenesasSub => "rlink-to-ld.py",
                _ => unreachable!(),
            };
            let out_ld_rel = format!("linker/{stem}.ld");
            let script_path = locate_linker_translator_script(script_name, assets);
            let display_script = script_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| format!("scripts/{script_name}"));
            let lsl_include_dirs = if info.kind == LinkerScriptKind::TaskingLsl {
                collect_lsl_include_dirs(
                    canon_src.parent(),
                    &canon_root,
                    &prepared.project.approved_external_roots,
                    assets,
                )?
            } else {
                Vec::new()
            };
            let include_flags = lsl_include_dirs
                .iter()
                .map(|dir| format!("-I {}", format_shell_arg(&dir.display().to_string())))
                .collect::<Vec<_>>()
                .join(" ");
            let exact_cmd = if include_flags.is_empty() {
                format!("python3 {display_script} {copied_rel} -o {out_ld_rel}")
            } else {
                format!("python3 {display_script} {copied_rel} -o {out_ld_rel} {include_flags}")
            };
            info.translation_command = Some(exact_cmd.clone());

            if dry_run {
                prepared.project.linker_script = Some(info);
                return Ok(None);
            }

            let python_ok = Command::new("python3").arg("--version").output().is_ok();
            if let (true, Some(script)) = (python_ok, script_path) {
                let in_abs = dest_root.join(&copied_rel);
                let out_abs = dest_root.join(&out_ld_rel);
                let mut cmd = Command::new("python3");
                cmd.arg(&script).arg(&in_abs).arg("-o").arg(&out_abs);
                for inc_dir in &lsl_include_dirs {
                    cmd.arg("-I").arg(inc_dir);
                }
                if info.kind == LinkerScriptKind::RenesasSub
                    && prepared.target.arch == Architecture::Rh850
                {
                    let preset = if prepared.cpu.contains("g3") {
                        "g3m"
                    } else {
                        "g4mh"
                    };
                    cmd.arg("-cpu").arg(preset);
                }
                match cmd.output() {
                    Ok(output) if output.status.success() && out_abs.is_file() => {
                        written.push(out_abs);
                        info.translated_ld_rel_path = Some(out_ld_rel.clone());
                        prepared.project.linker_script = Some(info);
                        return Ok(Some(out_ld_rel));
                    }
                    Ok(output) => {
                        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                        prepared.project.warnings.push(ImportWarning {
                            category: "linker-script".to_string(),
                            message: format!(
                                "Automatic linker script translation via {script_name} did not complete: {}",
                                if stderr.is_empty() {
                                    "non-zero exit status".to_string()
                                } else {
                                    stderr
                                }
                            ),
                            remediation: format!(
                                "Run `{exact_cmd} --allow-unsupported` and wire `-T ${{CMAKE_CURRENT_SOURCE_DIR}}/{out_ld_rel}` in CMakeLists.txt."
                            ),
                        });
                    }
                    Err(e) => {
                        prepared.project.warnings.push(ImportWarning {
                            category: "linker-script".to_string(),
                            message: format!("Failed to invoke python3 for {script_name}: {e}"),
                            remediation: format!("Run `{exact_cmd}` manually."),
                        });
                    }
                }
            } else {
                prepared.project.warnings.push(ImportWarning {
                    category: "linker-script".to_string(),
                    message: format!(
                        "Linker script '{}' was not translated automatically (python3 or {script_name} unavailable)",
                        info.raw_reference
                    ),
                    remediation: format!("Run `{exact_cmd}` to generate `{out_ld_rel}`."),
                });
            }

            prepared.project.linker_script = Some(info);
            Ok(None)
        }
        LinkerScriptKind::Unknown => {
            prepared.project.warnings.push(ImportWarning {
                category: "linker-script".to_string(),
                message: format!(
                    "Unrecognized linker script extension for '{}'",
                    info.raw_reference
                ),
                remediation:
                    "Inspect the linker file in linker/ and convert to GNU .ld format for LLD."
                        .to_string(),
            });
            prepared.project.linker_script = Some(info);
            Ok(None)
        }
    }
}

/// Renders a deterministic `IMPORT_REPORT.md` migration report.
pub fn render_import_report(prepared: &PreparedImport, package_name: &str) -> String {
    let p = &prepared.project;
    let mut out = String::new();
    out.push_str(&format!(
        "# RustAuto Vendor IDE Import Report — `{package_name}`\n\n"
    ));
    out.push_str("## Summary\n\n");
    out.push_str(&format!(
        "- **Source IDE**: {} (`{}`)\n",
        p.ide.display_name(),
        p.ide.as_str()
    ));
    out.push_str(&format!("- **Source project**: `{}`\n", p.project_name));
    out.push_str(&format!(
        "- **Selected configuration**: `{}`\n",
        p.selected_config
    ));
    out.push_str(&format!(
        "- **Discovered configurations**: {}\n",
        p.available_configs
            .iter()
            .map(|c| format!("`{c}`"))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.push_str(&format!(
        "- **Detected MCU**: {}\n",
        p.detected_mcu
            .as_deref()
            .map(|m| format!("`{m}`"))
            .unwrap_or_else(|| "_none (overridden via CLI)_".to_string())
    ));
    out.push_str(&format!(
        "- **Resolved RustAuto target**: `{}`\n",
        prepared.target.triple
    ));
    out.push_str(&format!("- **Resolved CPU**: `{}`\n", prepared.cpu));
    out.push_str(&format!(
        "- **Imported source files**: {}\n",
        p.source_files.len()
    ));
    out.push_str(&format!(
        "- **Include directories**: {}\n",
        p.include_paths.len()
    ));
    out.push_str(&format!("- **Preprocessor macros**: {}\n", p.macros.len()));
    out.push_str(&format!("- **Warnings**: {}\n\n", p.warnings.len()));

    out.push_str("## Source Files & Exclusions\n\n");
    if p.source_files.is_empty() {
        out.push_str("_No source files discovered._\n\n");
    } else {
        for src in &p.source_files {
            out.push_str(&format!("- `imported/{src}`\n"));
        }
        out.push('\n');
    }
    if !p.excluded_patterns.is_empty() {
        out.push_str("### Excluded Patterns\n\n");
        for pat in &p.excluded_patterns {
            out.push_str(&format!("- `{pat}`\n"));
        }
        out.push('\n');
    }

    out.push_str("## Include Paths & Preprocessor Macros\n\n");
    out.push_str("### Include Paths\n\n");
    if p.include_paths.is_empty()
        && p.c_options.include_paths.is_empty()
        && p.cxx_options.include_paths.is_empty()
        && p.asm_options.include_paths.is_empty()
    {
        out.push_str("_None_\n\n");
    } else {
        for inc in &p.include_paths {
            out.push_str(&format!("- `imported/{inc}`\n"));
        }
        for inc in &p.c_options.include_paths {
            out.push_str(&format!("- `[C]` `imported/{inc}`\n"));
        }
        for inc in &p.cxx_options.include_paths {
            out.push_str(&format!("- `[CXX]` `imported/{inc}`\n"));
        }
        for inc in &p.asm_options.include_paths {
            out.push_str(&format!("- `[ASM]` `imported/{inc}`\n"));
        }
        out.push('\n');
    }
    out.push_str("### Preprocessor Macros\n\n");
    if p.macros.is_empty()
        && p.c_options.macros.is_empty()
        && p.cxx_options.macros.is_empty()
        && p.asm_options.macros.is_empty()
    {
        out.push_str("_None_\n\n");
    } else {
        for mac in &p.macros {
            out.push_str(&format!("- `{mac}`\n"));
        }
        for mac in &p.c_options.macros {
            out.push_str(&format!("- `[C]` `{mac}`\n"));
        }
        for mac in &p.cxx_options.macros {
            out.push_str(&format!("- `[CXX]` `{mac}`\n"));
        }
        for mac in &p.asm_options.macros {
            out.push_str(&format!("- `[ASM]` `{mac}`\n"));
        }
        out.push('\n');
    }

    if !prepared.file_overrides.is_empty() {
        out.push_str("## Per-File Scoped Overrides\n\n");
        out.push_str("| Source File | Compile Options | Macros | Include Paths |\n");
        out.push_str("| :--- | :--- | :--- | :--- |\n");
        for ov in &prepared.file_overrides {
            let flags_str = if ov.compile_flags.is_empty() {
                "—".to_string()
            } else {
                ov.compile_flags
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let macros_str = if ov.macros.is_empty() {
                "—".to_string()
            } else {
                ov.macros
                    .iter()
                    .map(|m| format!("`{m}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let incs_str = if ov.include_paths.is_empty() {
                "—".to_string()
            } else {
                ov.include_paths
                    .iter()
                    .map(|i| format!("`imported/{i}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            out.push_str(&format!(
                "| `imported/{}` | {} | {} | {} |\n",
                ov.file_rel_path, flags_str, macros_str, incs_str
            ));
        }
        out.push('\n');
    }

    if !p.vendored_binaries.is_empty() {
        out.push_str("## Vendored Libraries & Object Files\n\n");
        out.push_str("| Type | Source Reference | Vendored Path | Notes |\n");
        out.push_str("| :--- | :--- | :--- | :--- |\n");
        for bin in &p.vendored_binaries {
            let kind_str = match bin.kind {
                VendoredBinaryKind::StaticLibrary => "Static library",
                VendoredBinaryKind::ObjectFile => "Object file",
            };
            out.push_str(&format!(
                "| {kind_str} | `{}` | `imported/{}` | Prebuilt vendor binary — verify ABI compatibility with Clang/LLD |\n",
                bin.raw_reference, bin.dest_rel_under_imported
            ));
        }
        out.push('\n');
    }

    out.push_str("## Compiler & Linker Flag Translation\n\n");
    if prepared.flags.translations.is_empty() {
        out.push_str("_No vendor compiler flags required translation._\n\n");
    } else {
        out.push_str("| Vendor Flag | RustAuto Clang/LLD Equivalent | Notes |\n");
        out.push_str("| :--- | :--- | :--- |\n");
        for tr in &prepared.flags.translations {
            let mapped = if tr.rustauto_flags.is_empty() {
                "_handled by toolchain_".to_string()
            } else {
                tr.rustauto_flags
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let note = tr.note.as_deref().unwrap_or("—");
            out.push_str(&format!(
                "| `{}` | {} | {} |\n",
                tr.vendor_flag, mapped, note
            ));
        }
        out.push('\n');
    }

    if !prepared.flags.unmapped.is_empty() {
        out.push_str("### Unmapped Vendor Flags (Action Required)\n\n");
        out.push_str("| Vendor Flag | Remediation |\n");
        out.push_str("| :--- | :--- |\n");
        for u in &prepared.flags.unmapped {
            out.push_str(&format!("| `{}` | {} |\n", u.vendor_flag, u.remediation));
        }
        out.push('\n');
    }

    out.push_str("## Linker Script\n\n");
    match &p.linker_script {
        Some(ls) => {
            out.push_str(&format!("- **Referenced file**: `{}`\n", ls.raw_reference));
            if let Some(copied) = &ls.copied_rel_path {
                out.push_str(&format!("- **Copied to**: `{copied}`\n"));
            }
            if let Some(ld) = &ls.translated_ld_rel_path {
                out.push_str(&format!(
                    "- **Status**: Ready and wired into `CMakeLists.txt` (`{ld}`)\n"
                ));
            } else {
                out.push_str("- **Status**: Manual translation required\n");
            }
            if let Some(cmd) = &ls.translation_command {
                out.push_str(&format!("- **Translation command**: `{cmd}`\n"));
            }
            out.push('\n');
        }
        None => {
            out.push_str("_No custom linker script referenced; using RustAuto default BSP linker script._\n\n");
        }
    }

    if !p.linked_resources.is_empty() {
        out.push_str("## Linked Eclipse Resources\n\n");
        out.push_str("| Name | Location | Status |\n");
        out.push_str("| :--- | :--- | :--- |\n");
        for lr in &p.linked_resources {
            let status_str = match &lr.status {
                LinkedResourceStatus::Copied(dest) => format!("Copied (`{dest}`)"),
                LinkedResourceStatus::SkippedApprovalRequired(_) => {
                    "Skipped (approval required)".to_string()
                }
                LinkedResourceStatus::Skipped(reason) => format!("Skipped ({reason})"),
                LinkedResourceStatus::Missing(d) => format!("Missing (`{d}`)"),
                LinkedResourceStatus::Unresolved(d) => format!("Unresolved (`{d}`)"),
            };
            out.push_str(&format!(
                "| `{}` | `{}` | {} |\n",
                lr.name, lr.raw_location, status_str
            ));
        }
        out.push('\n');
    }

    out.push_str("## Vendor Pragmas & Proprietary Intrinsics\n\n");
    if prepared.pragma_findings.is_empty() {
        out.push_str("_No proprietary vendor `#pragma` directives or intrinsics detected._\n\n");
    } else {
        out.push_str(
            "RustAuto does not rewrite C/C++ sources automatically. Review the following locations manually:\n\n",
        );
        out.push_str("| File | Line | Directive / Keyword | Remediation |\n");
        out.push_str("| :--- | :---: | :--- | :--- |\n");
        for f in &prepared.pragma_findings {
            out.push_str(&format!(
                "| `imported/{}` | {} | `{}` | {} |\n",
                f.file, f.line, f.directive, f.note
            ));
        }
        out.push('\n');
    }

    out.push_str("## Warnings Summary\n\n");
    if p.warnings.is_empty() {
        out.push_str("_No warnings._\n");
    } else {
        for w in &p.warnings {
            out.push_str(&format!(
                "- **[{}]** {}: {}\n",
                w.category, w.message, w.remediation
            ));
        }
    }

    out
}
