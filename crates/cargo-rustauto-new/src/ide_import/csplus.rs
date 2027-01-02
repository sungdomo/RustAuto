//! Renesas CS+ `.mtpj` XML project parser for RH850 CC-RH projects.

use crate::ide_import::{
    ImportWarning, ImportedProject, LinkerScriptInfo, LinkerScriptKind, ScopedOptions, VendorIde,
    is_source_file_ext, normalize_rel_path,
};
use crate::xml::{XmlElement, parse_xml};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub fn parse_csplus_project(
    mtpj_path: &Path,
    requested_config: Option<&str>,
) -> Result<ImportedProject, String> {
    let src_dir = mtpj_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let raw = fs::read_to_string(mtpj_path)
        .map_err(|e| format!("failed to read '{}': {e}", mtpj_path.display()))?;
    let root =
        parse_xml(&raw).map_err(|e| format!("failed to parse '{}': {e}", mtpj_path.display()))?;

    let mut project_name = mtpj_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported_rh850")
        .to_string();
    let mut detected_mcu: Option<String> = None;
    let mut source_files: BTreeSet<String> = BTreeSet::new();
    let mut excluded_patterns: BTreeSet<String> = BTreeSet::new();
    let mut include_paths: BTreeSet<String> = BTreeSet::new();
    let mut macros: BTreeSet<String> = BTreeSet::new();
    let mut raw_flags: Vec<String> = Vec::new();
    let mut linker_script_raw: Option<String> = None;
    let mut warnings: Vec<ImportWarning> = Vec::new();

    // Project name from <Project Name="..."> or <ProjectName>
    if let Some(proj) = root.first_child("Project")
        && let Some(name) = proj.attr("Name")
        && !name.trim().is_empty()
    {
        project_name = name.trim().to_string();
    }
    if let Some(name_el) = root.descendants_named("ProjectName").first() {
        let t = name_el.text_content().trim().to_string();
        if !t.is_empty() {
            project_name = t;
        }
    }

    // Discover build modes / configurations
    let mut config_elements: Vec<&XmlElement> = root.descendants_named("BuildMode");
    if config_elements.is_empty() {
        config_elements = root.descendants_named("Configuration");
    }

    let available_configs: Vec<String> = if config_elements.is_empty() {
        vec!["DefaultBuild".to_string()]
    } else {
        config_elements
            .iter()
            .filter_map(|el| {
                el.attr("Name")
                    .or_else(|| el.attr("name"))
                    .map(str::to_string)
            })
            .collect()
    };

    let (selected_config, active_scope): (String, &XmlElement) = if config_elements.is_empty() {
        if let Some(req) = requested_config
            && !req.eq_ignore_ascii_case("DefaultBuild")
        {
            return Err(format!(
                "build configuration '{req}' not found in '{}' (available configurations: DefaultBuild)",
                mtpj_path.display()
            ));
        }
        ("DefaultBuild".to_string(), &root)
    } else {
        let chosen = select_csplus_config(&config_elements, requested_config)?;
        let name = chosen
            .attr("Name")
            .or_else(|| chosen.attr("name"))
            .unwrap_or("DefaultBuild")
            .to_string();
        (name, chosen)
    };

    // Extract target device / MCU from root or selected build mode
    for tag in [
        "Device",
        "DeviceName",
        "TargetDevice",
        "CpuProfile",
        "DeviceName-0",
    ] {
        if detected_mcu.is_none() {
            for el in root.descendants_named(tag) {
                let text = el.text_content().trim().to_string();
                if !text.is_empty() {
                    detected_mcu = Some(text);
                    break;
                }
            }
        }
    }

    // Extract source files (check both active_scope and root-level <Files>/<SourceFiles>)
    collect_csplus_files(
        &root,
        &src_dir,
        &mut source_files,
        &mut excluded_patterns,
        &mut linker_script_raw,
        &mut warnings,
    );

    // Extract include paths from active scope (falling back to root)
    for tag in ["IncludePath", "AdditionalIncludePaths", "IncludePaths"] {
        for el in active_scope.descendants_named(tag) {
            for item in split_semicolon_or_lines(&el.text_content()) {
                let norm = normalize_rel_path(&item);
                if !norm.is_empty() {
                    include_paths.insert(norm);
                }
            }
            if let Some(p) = el.attr("Path").or_else(|| el.attr("Value")) {
                let norm = normalize_rel_path(p);
                if !norm.is_empty() {
                    include_paths.insert(norm);
                }
            }
        }
    }

    // Extract preprocessor defines
    for tag in [
        "MacroDefinition",
        "PreprocessorDefines",
        "MacroDefinitions",
        "Define",
    ] {
        for el in active_scope.descendants_named(tag) {
            for item in split_semicolon_or_lines(&el.text_content()) {
                let cleaned = item.trim().trim_matches('"').to_string();
                if !cleaned.is_empty() {
                    macros.insert(cleaned);
                }
            }
            if let Some(v) = el.attr("Value").or_else(|| el.attr("Name")) {
                let cleaned = v.trim().trim_matches('"').to_string();
                if !cleaned.is_empty() {
                    macros.insert(cleaned);
                }
            }
        }
    }

    // Extract compiler options
    for tag in [
        "CompilerOption",
        "CompilerOptions",
        "Option",
        "CompileOptions",
    ] {
        for el in active_scope.descendants_named(tag) {
            let text = el.text_content();
            let attr_val = el.attr("Value").unwrap_or("");
            for combined in [text.as_str(), attr_val] {
                for tok in combined.split_whitespace() {
                    parse_ccrh_option_token(
                        tok,
                        &mut include_paths,
                        &mut macros,
                        &mut detected_mcu,
                        &mut linker_script_raw,
                        &mut raw_flags,
                    );
                }
            }
        }
    }

    // Extract explicit linker script / rlink .sub references
    for tag in [
        "LinkerScript",
        "SubCommandFile",
        "LinkSubCommand",
        "RlinkSubFile",
    ] {
        for el in active_scope.descendants_named(tag) {
            let text = el.text_content().trim().to_string();
            let attr_path = el
                .attr("Path")
                .or_else(|| el.attr("Value"))
                .unwrap_or("")
                .trim();
            let chosen = if !attr_path.is_empty() {
                attr_path
            } else {
                text.as_str()
            };
            if !chosen.is_empty() {
                linker_script_raw = Some(normalize_rel_path(chosen));
            }
        }
    }

    let linker_script = linker_script_raw.map(|raw_ref| {
        let kind = LinkerScriptKind::from_path(Path::new(&raw_ref));
        let candidate = src_dir.join(&raw_ref);
        let source_path = candidate.exists().then_some(candidate);
        LinkerScriptInfo {
            raw_reference: raw_ref,
            source_path,
            kind,
            copied_rel_path: None,
            translated_ld_rel_path: None,
            translation_command: None,
        }
    });

    Ok(ImportedProject {
        ide: VendorIde::CsPlus,
        project_name,
        source_root: src_dir,
        selected_config,
        available_configs,
        detected_mcu,
        source_files: source_files.into_iter().collect(),
        excluded_patterns: excluded_patterns.into_iter().collect(),
        include_paths: include_paths.into_iter().collect(),
        external_includes: Vec::new(),
        approved_external_roots: Vec::new(),
        macros: macros.into_iter().collect(),
        raw_flags,
        boolean_options: Vec::new(),
        c_options: ScopedOptions::default(),
        cxx_options: ScopedOptions::default(),
        asm_options: ScopedOptions::default(),
        linker_boolean_options: Vec::new(),
        workspace_sibling_includes: Vec::new(),
        resource_overrides: Vec::new(),
        raw_libraries: Vec::new(),
        library_search_paths: Vec::new(),
        raw_user_objs: Vec::new(),
        vendored_binaries: Vec::new(),
        link_libraries: Vec::new(),
        linker_script,
        linked_resources: Vec::new(),
        linked_files_to_copy: Vec::new(),
        warnings,
    })
}

fn select_csplus_config<'a>(
    configs: &[&'a XmlElement],
    requested: Option<&str>,
) -> Result<&'a XmlElement, String> {
    if let Some(req) = requested {
        if let Some(exact) = configs
            .iter()
            .find(|c| c.attr("Name") == Some(req) || c.attr("name") == Some(req))
        {
            return Ok(*exact);
        }
        if let Some(ci) = configs.iter().find(|c| {
            c.attr("Name")
                .or_else(|| c.attr("name"))
                .is_some_and(|n| n.eq_ignore_ascii_case(req))
        }) {
            return Ok(*ci);
        }
        let avail: Vec<&str> = configs
            .iter()
            .filter_map(|c| c.attr("Name").or_else(|| c.attr("name")))
            .collect();
        return Err(format!(
            "build configuration '{req}' not found (available configurations: {})",
            avail.join(", ")
        ));
    }

    if let Some(active) = configs.iter().find(|c| {
        c.attr("Active")
            .is_some_and(|a| a.eq_ignore_ascii_case("true"))
    }) {
        return Ok(*active);
    }
    Ok(configs[0])
}

fn collect_csplus_files(
    root: &XmlElement,
    src_dir: &Path,
    source_files: &mut BTreeSet<String>,
    excluded_patterns: &mut BTreeSet<String>,
    linker_script_raw: &mut Option<String>,
    warnings: &mut Vec<ImportWarning>,
) {
    for tag in ["File", "SourceFile", "RelativePath"] {
        for el in root.descendants_named(tag) {
            let raw_path = el
                .attr("Path")
                .or_else(|| el.attr("RelativePath"))
                .map(str::to_string)
                .unwrap_or_else(|| el.text_content());
            let norm = normalize_rel_path(raw_path.trim());
            if norm.is_empty() {
                continue;
            }
            let excluded = el
                .attr("Exclude")
                .or_else(|| el.attr("Excluded"))
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                || el
                    .attr("Build")
                    .is_some_and(|v| v.eq_ignore_ascii_case("false"));
            if excluded {
                excluded_patterns.insert(norm);
                continue;
            }
            let p = Path::new(&norm);
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "sub" || ext == "ld" {
                if linker_script_raw.is_none() {
                    *linker_script_raw = Some(norm);
                }
                continue;
            }
            if is_source_file_ext(p) {
                let full = src_dir.join(&norm);
                if !full.is_file() {
                    warnings.push(ImportWarning {
                        category: "missing-source".to_string(),
                        message: format!(
                            "CS+ project references source file '{norm}' which was not found at '{}'",
                            full.display()
                        ),
                        remediation: "Verify the file path in the source CS+ project or update CMakeLists.txt.".to_string(),
                    });
                }
                source_files.insert(norm);
            }
        }
    }
}

fn parse_ccrh_option_token(
    tok: &str,
    include_paths: &mut BTreeSet<String>,
    macros: &mut BTreeSet<String>,
    detected_mcu: &mut Option<String>,
    linker_script_raw: &mut Option<String>,
    raw_flags: &mut Vec<String>,
) {
    if let Some(inc) = tok
        .strip_prefix("-I=")
        .or_else(|| tok.strip_prefix("-include="))
        .or_else(|| tok.strip_prefix("-I"))
        && !inc.is_empty()
    {
        include_paths.insert(normalize_rel_path(inc.trim_matches('"')));
        return;
    }
    if let Some(def) = tok
        .strip_prefix("-D=")
        .or_else(|| tok.strip_prefix("-define="))
        .or_else(|| tok.strip_prefix("-D"))
        && !def.is_empty()
    {
        macros.insert(def.trim_matches('"').to_string());
        return;
    }
    if let Some(sub) = tok.strip_prefix("-subcommand=") {
        *linker_script_raw = Some(normalize_rel_path(sub.trim_matches('"')));
        return;
    }
    if let Some(cpu) = tok
        .strip_prefix("-Xcpu=")
        .or_else(|| tok.strip_prefix("-Xcommon="))
        && detected_mcu.is_none()
    {
        *detected_mcu = Some(cpu.trim_matches('"').to_string());
    }
    raw_flags.push(tok.to_string());
}

fn split_semicolon_or_lines(raw: &str) -> Vec<String> {
    raw.split([';', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}
