//! Eclipse CDT `.project` and `.cproject` parser for Infineon ADS, HighTec,
//! and Renesas e2 studio projects.

use crate::ide_import::flags::EclipseBooleanOption;
use crate::ide_import::{
    ImportWarning, ImportedProject, LinkedResource, LinkedResourceStatus, LinkerScriptInfo,
    LinkerScriptKind, ResourceOverride, ScopedOptions, ToolScope, VendorIde,
    WorkspaceSiblingInclude, is_source_file_ext, normalize_rel_path, validate_safe_relative_path,
};
use crate::xml::{XmlElement, parse_xml};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub fn parse_eclipse_project(
    src_dir: &Path,
    requested_ide: VendorIde,
    requested_config: Option<&str>,
) -> Result<ImportedProject, String> {
    let project_path = src_dir.join(".project");
    let cproject_path = src_dir.join(".cproject");

    if !cproject_path.is_file() {
        return Err(format!(
            "Eclipse CDT project file '{}' not found",
            cproject_path.display()
        ));
    }

    let cproject_raw = fs::read_to_string(&cproject_path)
        .map_err(|e| format!("failed to read '{}': {e}", cproject_path.display()))?;
    let cproject_xml = parse_xml(&cproject_raw)
        .map_err(|e| format!("failed to parse '{}': {e}", cproject_path.display()))?;

    let mut project_name = src_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("imported_app")
        .to_string();
    let mut natures: Vec<String> = Vec::new();
    let mut linked_resources: Vec<LinkedResource> = Vec::new();
    let mut warnings: Vec<ImportWarning> = Vec::new();

    if project_path.is_file() {
        let project_raw = fs::read_to_string(&project_path)
            .map_err(|e| format!("failed to read '{}': {e}", project_path.display()))?;
        let project_xml = parse_xml(&project_raw)
            .map_err(|e| format!("failed to parse '{}': {e}", project_path.display()))?;

        if let Some(name_el) = project_xml.first_child("name") {
            let text = name_el.text_content().trim().to_string();
            if !text.is_empty() {
                project_name = text;
            }
        }
        for nature_el in project_xml.descendants_named("nature") {
            let text = nature_el.text_content().trim().to_string();
            if !text.is_empty() {
                natures.push(text);
            }
        }
        for link_el in project_xml.descendants_named("link") {
            let link_name = link_el
                .first_child("name")
                .map(|e| e.text_content().trim().to_string())
                .unwrap_or_default();
            let link_type = link_el
                .first_child("type")
                .map(|e| e.text_content().trim().to_string())
                .unwrap_or_else(|| "1".to_string());
            let location = link_el
                .first_child("location")
                .map(|e| e.text_content().trim().to_string())
                .filter(|s| !s.is_empty());
            let location_uri = link_el
                .first_child("locationURI")
                .map(|e| e.text_content().trim().to_string())
                .filter(|s| !s.is_empty());

            if link_name.is_empty() {
                continue;
            }

            let raw_loc = location
                .as_deref()
                .or(location_uri.as_deref())
                .unwrap_or("");
            let is_dir = link_type == "2";
            let (status, resolved_path) = resolve_eclipse_link(src_dir, raw_loc);
            match &status {
                LinkedResourceStatus::Copied(_)
                | LinkedResourceStatus::SkippedApprovalRequired(_)
                | LinkedResourceStatus::Skipped(_) => {}
                LinkedResourceStatus::Missing(detail) => {
                    warnings.push(ImportWarning {
                        category: "linked-resource".to_string(),
                        message: format!(
                            "Eclipse linked resource '{link_name}' points to missing path '{detail}'"
                        ),
                        remediation: "Copy or mount the external resource into the project or adjust CMakeLists.txt.".to_string(),
                    });
                }
                LinkedResourceStatus::Unresolved(detail) => {
                    warnings.push(ImportWarning {
                        category: "linked-resource".to_string(),
                        message: format!(
                            "Eclipse linked resource '{link_name}' uses unresolved URI '{detail}'"
                        ),
                        remediation: "Resolve the Eclipse workspace variable manually and add the source/include path to CMakeLists.txt.".to_string(),
                    });
                }
            }
            linked_resources.push(LinkedResource {
                name: link_name,
                raw_location: raw_loc.to_string(),
                resolved_path,
                is_dir,
                status,
            });
        }
    }

    let detected_ide = if requested_ide == VendorIde::Auto {
        detect_eclipse_ide(&cproject_raw, &natures)
    } else {
        requested_ide
    };

    // Collect all <configuration> elements from .cproject
    let configs: Vec<&XmlElement> = cproject_xml.descendants_named("configuration");
    if configs.is_empty() {
        return Err(format!(
            "no <configuration> elements found in '{}'",
            cproject_path.display()
        ));
    }

    let available_configs: Vec<String> = configs
        .iter()
        .filter_map(|c| c.attr("name").map(str::to_string))
        .collect();

    let selected_cfg = select_configuration(&configs, requested_config)?;
    let selected_config_name = selected_cfg.attr("name").unwrap_or("Default").to_string();

    // Extract source entries and exclusion patterns
    let mut source_roots: Vec<(String, Vec<String>)> = Vec::new();
    let mut all_exclusions: BTreeSet<String> = BTreeSet::new();
    for entry in selected_cfg.descendants_named("entry") {
        let kind = entry.attr("kind").unwrap_or("");
        if kind != "sourcePath" {
            continue;
        }
        let name = entry.attr("name").unwrap_or("").trim().to_string();
        let excluding_raw = entry.attr("excluding").unwrap_or("");
        let patterns: Vec<String> = excluding_raw
            .split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(normalize_rel_path)
            .collect();
        for p in &patterns {
            all_exclusions.insert(p.clone());
        }
        source_roots.push((normalize_rel_path(&name), patterns));
    }

    if source_roots.is_empty() {
        source_roots.push((String::new(), Vec::new()));
    }

    let mut source_files: BTreeSet<String> = BTreeSet::new();
    for (root_rel, exclusions) in &source_roots {
        let walk_root = if root_rel.is_empty() {
            src_dir.to_path_buf()
        } else {
            validate_safe_relative_path(root_rel)?;
            src_dir.join(root_rel)
        };
        if walk_root.is_dir() {
            collect_eclipse_sources(src_dir, &walk_root, exclusions, &mut source_files)?;
        } else if walk_root.is_file() && is_source_file_ext(&walk_root) {
            source_files.insert(root_rel.clone());
        }
    }

    // Extract include paths, macros, optimization, MCU, linker script, libraries,
    // user objects, boolean toggles, and per-folder/per-file overrides hierarchically.
    let mut state = EclipseParseState::new(&project_name, &selected_config_name, src_dir);

    // Check configuration attributes for MCU hints
    for attr_key in ["description", "name", "id", "artifactName"] {
        if state.detected_mcu.is_none()
            && let Some(val) = selected_cfg.attr(attr_key)
        {
            state.detected_mcu = extract_mcu_hint(val);
        }
    }

    state.walk_configuration(selected_cfg);

    // Fallback: check toolChain attributes for MCU hints
    if state.detected_mcu.is_none() {
        for tc in selected_cfg.descendants_named("toolChain") {
            for key in ["name", "superClass", "id"] {
                if let Some(v) = tc.attr(key)
                    && let Some(hint) = extract_mcu_hint(v)
                {
                    state.detected_mcu = Some(hint);
                    break;
                }
            }
            if state.detected_mcu.is_some() {
                break;
            }
        }
    }

    let EclipseParseState {
        common_includes,
        common_macros,
        common_flags,
        common_booleans,
        c_includes,
        c_macros,
        c_flags,
        c_booleans,
        cxx_includes,
        cxx_macros,
        cxx_flags,
        cxx_booleans,
        asm_includes,
        asm_macros,
        asm_flags,
        asm_booleans,
        linker_booleans,
        workspace_sibling_includes,
        resource_overrides,
        raw_libraries,
        library_search_paths,
        raw_user_objs,
        detected_mcu,
        linker_script_raw,
        ..
    } = state;

    let linker_script = linker_script_raw.map(|raw_path| {
        let kind = LinkerScriptKind::from_path(Path::new(&raw_path));
        let source_path = resolve_optional_rel(src_dir, &raw_path);
        LinkerScriptInfo {
            raw_reference: raw_path,
            source_path,
            kind,
            copied_rel_path: None,
            translated_ld_rel_path: None,
            translation_command: None,
        }
    });

    Ok(ImportedProject {
        ide: detected_ide,
        project_name,
        source_root: src_dir.to_path_buf(),
        selected_config: selected_config_name,
        available_configs,
        detected_mcu,
        source_files: source_files.into_iter().collect(),
        excluded_patterns: all_exclusions.into_iter().collect(),
        include_paths: common_includes.into_iter().collect(),
        external_includes: Vec::new(),
        approved_external_roots: Vec::new(),
        macros: common_macros.into_iter().collect(),
        raw_flags: common_flags,
        boolean_options: common_booleans,
        c_options: ScopedOptions {
            include_paths: c_includes.into_iter().collect(),
            macros: c_macros.into_iter().collect(),
            raw_flags: c_flags,
            boolean_options: c_booleans,
        },
        cxx_options: ScopedOptions {
            include_paths: cxx_includes.into_iter().collect(),
            macros: cxx_macros.into_iter().collect(),
            raw_flags: cxx_flags,
            boolean_options: cxx_booleans,
        },
        asm_options: ScopedOptions {
            include_paths: asm_includes.into_iter().collect(),
            macros: asm_macros.into_iter().collect(),
            raw_flags: asm_flags,
            boolean_options: asm_booleans,
        },
        linker_boolean_options: linker_booleans,
        workspace_sibling_includes,
        resource_overrides,
        raw_libraries,
        library_search_paths,
        raw_user_objs,
        vendored_binaries: Vec::new(),
        link_libraries: Vec::new(),
        linker_script,
        linked_resources,
        linked_files_to_copy: Vec::new(),
        warnings,
    })
}

struct EclipseParseState<'a> {
    project_name: &'a str,
    config_name: &'a str,
    src_dir: &'a Path,
    common_includes: BTreeSet<String>,
    common_macros: BTreeSet<String>,
    common_flags: Vec<String>,
    common_booleans: Vec<EclipseBooleanOption>,
    c_includes: BTreeSet<String>,
    c_macros: BTreeSet<String>,
    c_flags: Vec<String>,
    c_booleans: Vec<EclipseBooleanOption>,
    cxx_includes: BTreeSet<String>,
    cxx_macros: BTreeSet<String>,
    cxx_flags: Vec<String>,
    cxx_booleans: Vec<EclipseBooleanOption>,
    asm_includes: BTreeSet<String>,
    asm_macros: BTreeSet<String>,
    asm_flags: Vec<String>,
    asm_booleans: Vec<EclipseBooleanOption>,
    linker_booleans: Vec<EclipseBooleanOption>,
    workspace_sibling_includes: Vec<WorkspaceSiblingInclude>,
    resource_overrides: Vec<ResourceOverride>,
    raw_libraries: Vec<String>,
    library_search_paths: Vec<String>,
    raw_user_objs: Vec<String>,
    detected_mcu: Option<String>,
    linker_script_raw: Option<String>,
}

impl<'a> EclipseParseState<'a> {
    fn new(project_name: &'a str, config_name: &'a str, src_dir: &'a Path) -> Self {
        Self {
            project_name,
            config_name,
            src_dir,
            common_includes: BTreeSet::new(),
            common_macros: BTreeSet::new(),
            common_flags: Vec::new(),
            common_booleans: Vec::new(),
            c_includes: BTreeSet::new(),
            c_macros: BTreeSet::new(),
            c_flags: Vec::new(),
            c_booleans: Vec::new(),
            cxx_includes: BTreeSet::new(),
            cxx_macros: BTreeSet::new(),
            cxx_flags: Vec::new(),
            cxx_booleans: Vec::new(),
            asm_includes: BTreeSet::new(),
            asm_macros: BTreeSet::new(),
            asm_flags: Vec::new(),
            asm_booleans: Vec::new(),
            linker_booleans: Vec::new(),
            workspace_sibling_includes: Vec::new(),
            resource_overrides: Vec::new(),
            raw_libraries: Vec::new(),
            library_search_paths: Vec::new(),
            raw_user_objs: Vec::new(),
            detected_mcu: None,
            linker_script_raw: None,
        }
    }

    fn walk_configuration(&mut self, cfg: &XmlElement) {
        for child in cfg.children_elements() {
            match child.name.as_str() {
                "folderInfo" => {
                    let res_path = normalize_resource_path(
                        child.attr("resourcePath").unwrap_or(""),
                        self.project_name,
                        self.src_dir,
                    );
                    if res_path.is_empty() {
                        self.walk_root_container(child);
                    } else {
                        self.walk_resource_override(child, &res_path, true);
                    }
                }
                "fileInfo" => {
                    let res_path = normalize_resource_path(
                        child.attr("resourcePath").unwrap_or(""),
                        self.project_name,
                        self.src_dir,
                    );
                    if !res_path.is_empty() {
                        self.walk_resource_override(child, &res_path, false);
                    }
                }
                "toolChain" => self.walk_root_toolchain(child),
                "tool" => {
                    let scope = classify_tool(child);
                    self.walk_root_tool(child, scope);
                }
                "option" => self.process_root_option(child, ToolScope::Common),
                _ => {}
            }
        }
    }

    fn walk_root_container(&mut self, container: &XmlElement) {
        for child in container.children_elements() {
            match child.name.as_str() {
                "toolChain" => self.walk_root_toolchain(child),
                "tool" => {
                    let scope = classify_tool(child);
                    self.walk_root_tool(child, scope);
                }
                "option" => self.process_root_option(child, ToolScope::Common),
                _ => {}
            }
        }
    }

    fn walk_root_toolchain(&mut self, tc: &XmlElement) {
        for child in tc.children_elements() {
            match child.name.as_str() {
                "tool" => {
                    let scope = classify_tool(child);
                    self.walk_root_tool(child, scope);
                }
                "option" => self.process_root_option(child, ToolScope::Common),
                _ => {}
            }
        }
    }

    fn walk_root_tool(&mut self, tool: &XmlElement, scope: ToolScope) {
        for child in tool.children_elements() {
            if child.name == "option" {
                self.process_root_option(child, scope);
            }
        }
    }

    fn collect_override_tool(
        &mut self,
        tool: &XmlElement,
        res_path: &str,
        is_folder: bool,
        scope: ToolScope,
    ) {
        let mut acc = OverrideAccumulator::default();
        for opt in tool.children_named("option") {
            self.process_override_option(opt, scope, &mut acc);
        }
        if let Some(ov) = acc.into_override(res_path, is_folder, scope) {
            self.resource_overrides.push(ov);
        }
    }

    fn walk_resource_override(&mut self, node: &XmlElement, res_path: &str, is_folder: bool) {
        let mut direct = OverrideAccumulator::default();

        for child in node.children_elements() {
            match child.name.as_str() {
                "toolChain" => {
                    for tc_child in child.children_elements() {
                        match tc_child.name.as_str() {
                            "tool" => {
                                let scope = classify_tool(tc_child);
                                self.collect_override_tool(tc_child, res_path, is_folder, scope);
                            }
                            "option" => {
                                self.process_override_option(
                                    tc_child,
                                    ToolScope::Common,
                                    &mut direct,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                "tool" => {
                    let scope = classify_tool(child);
                    self.collect_override_tool(child, res_path, is_folder, scope);
                }
                "option" => {
                    self.process_override_option(child, ToolScope::Common, &mut direct);
                }
                _ => {}
            }
        }

        if let Some(ov) = direct.into_override(res_path, is_folder, ToolScope::Common) {
            self.resource_overrides.push(ov);
        }
    }

    fn push_scoped_include(&mut self, scope: ToolScope, path: String) {
        match scope {
            ToolScope::Common | ToolScope::Linker => {
                self.common_includes.insert(path);
            }
            ToolScope::C => {
                self.c_includes.insert(path);
            }
            ToolScope::Cxx => {
                self.cxx_includes.insert(path);
            }
            ToolScope::Asm => {
                self.asm_includes.insert(path);
            }
        }
    }

    fn push_scoped_macro(&mut self, scope: ToolScope, mac: String) {
        match scope {
            ToolScope::Common | ToolScope::Linker => {
                self.common_macros.insert(mac);
            }
            ToolScope::C => {
                self.c_macros.insert(mac);
            }
            ToolScope::Cxx => {
                self.cxx_macros.insert(mac);
            }
            ToolScope::Asm => {
                self.asm_macros.insert(mac);
            }
        }
    }

    fn scoped_flags_mut(&mut self, scope: ToolScope) -> &mut Vec<String> {
        match scope {
            ToolScope::Common | ToolScope::Linker => &mut self.common_flags,
            ToolScope::C => &mut self.c_flags,
            ToolScope::Cxx => &mut self.cxx_flags,
            ToolScope::Asm => &mut self.asm_flags,
        }
    }

    fn push_scoped_boolean(&mut self, scope: ToolScope, opt: EclipseBooleanOption) {
        match scope {
            ToolScope::Common => self.common_booleans.push(opt),
            ToolScope::C => self.c_booleans.push(opt),
            ToolScope::Cxx => self.cxx_booleans.push(opt),
            ToolScope::Asm => self.asm_booleans.push(opt),
            ToolScope::Linker => self.linker_booleans.push(opt),
        }
    }

    fn process_root_option(&mut self, option: &XmlElement, scope: ToolScope) {
        let super_class_raw = option.attr("superClass").unwrap_or("");
        let id_raw = option.attr("id").unwrap_or("");
        let name_raw = option.attr("name").unwrap_or("");
        let super_class = super_class_raw.to_ascii_lowercase();
        let id = id_raw.to_ascii_lowercase();
        let name = name_raw.to_ascii_lowercase();
        let value_type = option.attr("valueType").unwrap_or("");
        let value = option.attr("value").unwrap_or("").trim();

        match value_type {
            "includePath" => {
                for raw_inc in collect_option_values(option) {
                    let expanded = expand_eclipse_path(
                        raw_inc,
                        self.project_name,
                        self.config_name,
                        self.src_dir,
                    );
                    if expanded.path.is_empty() {
                        continue;
                    }
                    if expanded.is_workspace_sibling {
                        self.workspace_sibling_includes
                            .push(WorkspaceSiblingInclude {
                                raw_reference: raw_inc.trim().trim_matches('"').to_string(),
                                expanded_path: expanded.path,
                                scope,
                            });
                    } else {
                        self.push_scoped_include(scope, expanded.path);
                    }
                }
            }
            "definedSymbols" => {
                for raw_def in collect_option_values(option) {
                    let cleaned = raw_def.trim().trim_matches('"').to_string();
                    if !cleaned.is_empty() {
                        self.push_scoped_macro(scope, cleaned);
                    }
                }
            }
            "libs" => {
                for raw_lib in collect_option_values(option) {
                    let cleaned = raw_lib.trim().trim_matches('"');
                    if cleaned.is_empty() {
                        continue;
                    }
                    if cleaned.contains("${")
                        || cleaned.contains('/')
                        || cleaned.contains('\\')
                        || cleaned.ends_with(".a")
                        || cleaned.ends_with(".lib")
                    {
                        let expanded = expand_eclipse_path(
                            cleaned,
                            self.project_name,
                            self.config_name,
                            self.src_dir,
                        );
                        if !expanded.path.is_empty() {
                            self.raw_libraries.push(expanded.path);
                        }
                    } else {
                        self.raw_libraries.push(cleaned.to_string());
                    }
                }
            }
            "libPaths" => {
                for raw_dir in collect_option_values(option) {
                    let expanded = expand_eclipse_path(
                        raw_dir,
                        self.project_name,
                        self.config_name,
                        self.src_dir,
                    );
                    if !expanded.path.is_empty() {
                        self.library_search_paths.push(expanded.path);
                    }
                }
            }
            "userObjs" => {
                for raw_obj in collect_option_values(option) {
                    let expanded = expand_eclipse_path(
                        raw_obj,
                        self.project_name,
                        self.config_name,
                        self.src_dir,
                    );
                    if !expanded.path.is_empty() {
                        self.raw_user_objs.push(expanded.path);
                    }
                }
            }
            "boolean" => {
                let bool_val = value.eq_ignore_ascii_case("true") || value == "1";
                self.push_scoped_boolean(
                    scope,
                    EclipseBooleanOption {
                        id: id_raw.to_string(),
                        super_class: super_class_raw.to_string(),
                        name: name_raw.to_string(),
                        value: bool_val,
                    },
                );
            }
            _ => {
                if is_lib_search_path_option(&super_class, &id, &name) {
                    for raw_dir in collect_option_values(option) {
                        let expanded = expand_eclipse_path(
                            raw_dir,
                            self.project_name,
                            self.config_name,
                            self.src_dir,
                        );
                        if !expanded.path.is_empty() {
                            self.library_search_paths.push(expanded.path);
                        }
                    }
                }

                // Check for MCU/CPU/derivative option
                if is_mcu_option(&super_class, &id, &name) && !value.is_empty() {
                    let candidate = strip_option_prefix(value);
                    if !candidate.is_empty()
                        && (self.detected_mcu.is_none()
                            || super::mcu::map_mcu_to_target(&candidate).is_ok())
                    {
                        self.detected_mcu = Some(candidate);
                    }
                }

                // Check for linker script option
                if is_linker_script_option(&super_class, &id, &name) {
                    for raw_ld in collect_option_values(option) {
                        let expanded = expand_eclipse_vars(
                            raw_ld,
                            self.project_name,
                            self.config_name,
                            self.src_dir,
                        );
                        if !expanded.is_empty() {
                            self.linker_script_raw = Some(expanded);
                        }
                    }
                }

                // Check for optimization level enum
                if is_opt_level_option(&super_class, &id, &name)
                    && !value.is_empty()
                    && let Some(opt_flag) = map_eclipse_opt_enum(value)
                {
                    self.scoped_flags_mut(scope).push(opt_flag.to_string());
                }

                // Check for raw / other flags
                if is_other_flags_option(&super_class, &id, &name) {
                    let mut extracted_flags = Vec::new();
                    for raw_f in collect_option_values(option) {
                        extract_linker_and_mcu_from_flags(
                            raw_f,
                            self.project_name,
                            self.config_name,
                            self.src_dir,
                            &mut self.linker_script_raw,
                            &mut self.detected_mcu,
                            &mut extracted_flags,
                        );
                    }
                    self.scoped_flags_mut(scope).extend(extracted_flags);
                }
            }
        }
    }

    fn process_override_option(
        &self,
        option: &XmlElement,
        scope: ToolScope,
        acc: &mut OverrideAccumulator,
    ) {
        let super_class_raw = option.attr("superClass").unwrap_or("");
        let id_raw = option.attr("id").unwrap_or("");
        let name_raw = option.attr("name").unwrap_or("");
        let super_class = super_class_raw.to_ascii_lowercase();
        let id = id_raw.to_ascii_lowercase();
        let name = name_raw.to_ascii_lowercase();
        let value_type = option.attr("valueType").unwrap_or("");
        let value = option.attr("value").unwrap_or("").trim();

        match value_type {
            "includePath" => {
                for raw_inc in collect_option_values(option) {
                    let expanded = expand_eclipse_path(
                        raw_inc,
                        self.project_name,
                        self.config_name,
                        self.src_dir,
                    );
                    if expanded.path.is_empty() {
                        continue;
                    }
                    if expanded.is_workspace_sibling {
                        acc.sib_incs.push(WorkspaceSiblingInclude {
                            raw_reference: raw_inc.trim().trim_matches('"').to_string(),
                            expanded_path: expanded.path,
                            scope,
                        });
                    } else {
                        acc.inc_set.insert(expanded.path);
                    }
                }
            }
            "definedSymbols" => {
                for raw_def in collect_option_values(option) {
                    let cleaned = raw_def.trim().trim_matches('"').to_string();
                    if !cleaned.is_empty() {
                        acc.macro_set.insert(cleaned);
                    }
                }
            }
            "boolean" => {
                let bool_val = value.eq_ignore_ascii_case("true") || value == "1";
                acc.bools.push(EclipseBooleanOption {
                    id: id_raw.to_string(),
                    super_class: super_class_raw.to_string(),
                    name: name_raw.to_string(),
                    value: bool_val,
                });
            }
            _ => {
                if is_opt_level_option(&super_class, &id, &name)
                    && !value.is_empty()
                    && let Some(opt_flag) = map_eclipse_opt_enum(value)
                {
                    acc.raw_flags.push(opt_flag.to_string());
                }
                if is_other_flags_option(&super_class, &id, &name) {
                    let mut dummy_ld = None;
                    let mut dummy_mcu = None;
                    for raw_f in collect_option_values(option) {
                        extract_linker_and_mcu_from_flags(
                            raw_f,
                            self.project_name,
                            self.config_name,
                            self.src_dir,
                            &mut dummy_ld,
                            &mut dummy_mcu,
                            &mut acc.raw_flags,
                        );
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct OverrideAccumulator {
    inc_set: BTreeSet<String>,
    sib_incs: Vec<WorkspaceSiblingInclude>,
    macro_set: BTreeSet<String>,
    raw_flags: Vec<String>,
    bools: Vec<EclipseBooleanOption>,
}

impl OverrideAccumulator {
    fn into_override(
        self,
        res_path: &str,
        is_folder: bool,
        scope: ToolScope,
    ) -> Option<ResourceOverride> {
        if self.inc_set.is_empty()
            && self.sib_incs.is_empty()
            && self.macro_set.is_empty()
            && self.raw_flags.is_empty()
            && self.bools.is_empty()
        {
            return None;
        }
        Some(ResourceOverride {
            resource_path: res_path.to_string(),
            is_folder,
            scope,
            include_paths: self.inc_set.into_iter().collect(),
            workspace_sibling_includes: self.sib_incs,
            macros: self.macro_set.into_iter().collect(),
            raw_flags: self.raw_flags,
            boolean_options: self.bools,
        })
    }
}

fn collect_option_values(option: &XmlElement) -> Vec<&str> {
    let mut vals = Vec::new();
    if let Some(v) = option.attr("value") {
        let trimmed = v.trim();
        if !trimmed.is_empty() {
            vals.push(trimmed);
        }
    }
    for item in option.children_named("listOptionValue") {
        if let Some(v) = item.attr("value") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                vals.push(trimmed);
            }
        }
    }
    vals
}

fn classify_tool(tool: &XmlElement) -> ToolScope {
    let super_class = tool.attr("superClass").unwrap_or("").to_ascii_lowercase();
    let id = tool.attr("id").unwrap_or("").to_ascii_lowercase();
    let name = tool.attr("name").unwrap_or("").to_ascii_lowercase();
    let combined = format!("{super_class} {id} {name}");

    if id == "ld"
        || combined.contains("linker")
        || combined.contains(".link.")
        || combined.contains(".link ")
        || combined.contains("_link")
        || combined.contains("tricore.ltc")
        || combined.contains("rlink")
    {
        return ToolScope::Linker;
    }
    if id == "as"
        || id == "asm"
        || combined.contains("assembler")
        || combined.contains(".asm")
        || combined.contains("asm.")
        || combined.contains("_asm")
        || combined.contains("tricore.astc")
    {
        return ToolScope::Asm;
    }
    if combined.contains("cpp")
        || combined.contains("c++")
        || combined.contains("cxx")
        || combined.contains("g++")
        || combined.contains("cptc")
        || combined.contains("cplusplus")
    {
        return ToolScope::Cxx;
    }
    if id == "c"
        || combined.contains("c.compiler")
        || combined.contains(".c.compile")
        || combined.contains("gnu.c.")
        || combined.contains("tasking.c.")
        || combined.contains("hightec.c.")
        || combined.contains("renesas.c.")
        || combined.contains("c_compiler")
        || combined.contains("c compiler")
        || combined.contains("tricore.ctc")
    {
        return ToolScope::C;
    }
    ToolScope::Common
}

fn normalize_resource_path(raw: &str, project_name: &str, src_dir: &Path) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_start_matches('/');
    let norm = normalize_rel_path(stripped);
    if norm.is_empty() || norm == "." {
        return String::new();
    }
    if validate_safe_relative_path(&norm).is_err() {
        return norm;
    }
    if !project_name.is_empty() && norm == project_name && !src_dir.join(&norm).exists() {
        return String::new();
    }
    if !src_dir.join(&norm).exists()
        && let Some(after_proj) = norm.strip_prefix(&format!("{project_name}/"))
        && validate_safe_relative_path(after_proj).is_ok()
        && src_dir.join(after_proj).exists()
    {
        return after_proj.to_string();
    }
    norm
}

fn is_lib_search_path_option(super_class: &str, id: &str, name: &str) -> bool {
    let combined = format!("{super_class} {id} {name}");
    combined.contains("libpath")
        || combined.contains("lib.path")
        || combined.contains("library.path")
        || combined.contains("library.search")
        || combined.contains("libsearch")
        || combined.contains("linker.paths")
}

fn is_opt_level_option(super_class: &str, id: &str, name: &str) -> bool {
    super_class.contains("optimization")
        || id.contains("optimization")
        || super_class.contains("optlevel")
        || name.contains("optimization")
}

fn is_other_flags_option(super_class: &str, id: &str, name: &str) -> bool {
    super_class.contains("otherflags")
        || id.contains("otherflags")
        || super_class.contains("misc.other")
        || name.contains("other flags")
        || name.contains("additional options")
        || super_class.contains("userflags")
}

fn detect_eclipse_ide(cproject_raw: &str, natures: &[String]) -> VendorIde {
    let lower = cproject_raw.to_ascii_lowercase();
    let natures_lower: Vec<String> = natures.iter().map(|n| n.to_ascii_lowercase()).collect();

    if lower.contains("com.infineon.aurix")
        || lower.contains("com.tasking")
        || lower.contains("tasking.tricore")
        || natures_lower
            .iter()
            .any(|n| n.contains("aurix") || n.contains("tasking"))
    {
        return VendorIde::Ads;
    }
    if lower.contains("com.rt.hightec")
        || lower.contains("hightec")
        || lower.contains("tricore-gcc")
        || natures_lower.iter().any(|n| n.contains("hightec"))
    {
        return VendorIde::HighTec;
    }
    if lower.contains("com.renesas")
        || lower.contains("e2studio")
        || lower.contains("ccrh")
        || natures_lower.iter().any(|n| n.contains("renesas"))
    {
        return VendorIde::E2Studio;
    }
    VendorIde::Ads
}

fn select_configuration<'a>(
    configs: &[&'a XmlElement],
    requested: Option<&str>,
) -> Result<&'a XmlElement, String> {
    if let Some(req) = requested {
        if let Some(exact) = configs.iter().find(|c| c.attr("name") == Some(req)) {
            return Ok(*exact);
        }
        if let Some(ci) = configs
            .iter()
            .find(|c| c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(req)))
        {
            return Ok(*ci);
        }
        let avail: Vec<&str> = configs.iter().filter_map(|c| c.attr("name")).collect();
        return Err(format!(
            "build configuration '{req}' not found (available configurations: {})",
            avail.join(", ")
        ));
    }

    if let Some(debug) = configs.iter().find(|c| {
        c.attr("name")
            .is_some_and(|n| n.eq_ignore_ascii_case("Debug"))
    }) {
        return Ok(*debug);
    }
    Ok(configs[0])
}

fn resolve_eclipse_link(src_dir: &Path, raw: &str) -> (LinkedResourceStatus, Option<PathBuf>) {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return (
            LinkedResourceStatus::Unresolved("(empty)".to_string()),
            None,
        );
    }

    let canon_src_dir = fs::canonicalize(src_dir).unwrap_or_else(|_| src_dir.to_path_buf());
    let candidate = if let Some(rest) = trimmed.strip_prefix("PROJECT_LOC/") {
        canon_src_dir.join(rest)
    } else if let Some(rest) = trimmed.strip_prefix("PARENT-") {
        if let Some((num_str, tail)) = rest.split_once("-PROJECT_LOC/")
            && let Ok(levels) = num_str.parse::<usize>()
        {
            let mut base = canon_src_dir;
            for _ in 0..levels {
                if let Some(parent) = base.parent() {
                    base = parent.to_path_buf();
                }
            }
            base.join(tail)
        } else {
            return (LinkedResourceStatus::Unresolved(trimmed), None);
        }
    } else if trimmed.starts_with('/') || (trimmed.len() > 2 && trimmed.as_bytes()[1] == b':') {
        PathBuf::from(&trimmed)
    } else if trimmed.contains("_LOC") || trimmed.contains("${") {
        return (LinkedResourceStatus::Unresolved(trimmed), None);
    } else {
        canon_src_dir.join(&trimmed)
    };

    if fs::symlink_metadata(&candidate).is_ok() {
        (
            LinkedResourceStatus::SkippedApprovalRequired(trimmed),
            Some(candidate),
        )
    } else {
        (LinkedResourceStatus::Missing(trimmed), Some(candidate))
    }
}

fn collect_eclipse_sources(
    src_root: &Path,
    dir: &Path,
    exclusions: &[String],
    out: &mut BTreeSet<String>,
) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory '{}': {e}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed to read directory entry in '{}': {e}", dir.display()))?;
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
        let rel = path
            .strip_prefix(src_root)
            .map_err(|e| format!("failed to compute relative path: {e}"))?;
        let rel_str = normalize_rel_path(&rel.to_string_lossy());

        if is_excluded(&rel_str, exclusions) {
            continue;
        }

        let ft = entry
            .file_type()
            .map_err(|e| format!("failed to stat '{}': {e}", path.display()))?;
        if ft.is_dir() {
            collect_eclipse_sources(src_root, &path, exclusions, out)?;
        } else if ft.is_file() && is_source_file_ext(&path) {
            out.insert(rel_str);
        }
    }
    Ok(())
}

pub(crate) fn is_excluded(rel_path: &str, exclusions: &[String]) -> bool {
    for pat in exclusions {
        let p = pat.trim_end_matches('/');
        if p.is_empty() {
            continue;
        }
        if rel_path == p || rel_path.starts_with(&format!("{p}/")) {
            return true;
        }
        if glob_match(p, rel_path) {
            return true;
        }
    }
    false
}

fn glob_match(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') && !pattern.contains('?') {
        return pattern == text;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star_idx, mut match_idx) = (None, 0);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(s) = star_idx {
            pi = s + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

struct ExpandedEclipsePath {
    path: String,
    is_workspace_sibling: bool,
}

fn expand_eclipse_path(
    raw: &str,
    proj_name: &str,
    config_name: &str,
    src_dir: &Path,
) -> ExpandedEclipsePath {
    let mut s = raw.trim().trim_matches('"').replace('\\', "/");
    s = s.replace("${ProjName}", proj_name);
    s = s.replace("${ConfigName}", config_name);
    s = s.replace("${ProjDirPath}", ".");

    let mut is_workspace_sibling = false;
    let ws_prefix_with_proj = format!("${{workspace_loc:/{proj_name}/");
    if let Some(rest) = s.strip_prefix(&ws_prefix_with_proj) {
        s = rest.trim_end_matches('}').to_string();
    } else if let Some(rest) = s.strip_prefix("${workspace_loc:/") {
        let trimmed = rest.trim_end_matches('}');
        if let Some(after_proj) = trimmed.strip_prefix(&format!("{proj_name}/")) {
            s = after_proj.to_string();
        } else if trimmed == proj_name {
            s = ".".to_string();
        } else {
            s = format!("../{}", trimmed.trim_start_matches('/'));
            is_workspace_sibling = true;
        }
    }

    // Eclipse CDT stores include paths relative to the build configuration subdirectory (e.g. "../inc").
    // Do not strip "../" when the path came from a sibling ${workspace_loc:/OtherProject/...} reference.
    if !is_workspace_sibling
        && let Some(stripped) = s.strip_prefix("../")
        && src_dir.join(stripped).exists()
    {
        s = stripped.to_string();
    }

    ExpandedEclipsePath {
        path: normalize_rel_path(&s),
        is_workspace_sibling,
    }
}

fn expand_eclipse_vars(raw: &str, proj_name: &str, config_name: &str, src_dir: &Path) -> String {
    expand_eclipse_path(raw, proj_name, config_name, src_dir).path
}

fn is_mcu_option(super_class: &str, id: &str, name: &str) -> bool {
    let combined = format!("{super_class} {id} {name}");
    (combined.contains("cpu")
        || combined.contains("device")
        || combined.contains("derivative")
        || combined.contains("mcu")
        || combined.contains("processor"))
        && !combined.contains("include")
        && !combined.contains("define")
        && !combined.contains("other")
}

fn is_linker_script_option(super_class: &str, id: &str, name: &str) -> bool {
    let combined = format!("{super_class} {id} {name}");
    combined.contains("lsl")
        || combined.contains("linker.script")
        || combined.contains("linkerscript")
        || combined.contains("scriptfile")
        || combined.contains("subcommand")
        || (combined.contains("linker") && combined.contains("script"))
}

fn strip_option_prefix(val: &str) -> String {
    let trimmed = val.trim().trim_matches('"');
    if let Some(last) = trimmed.rsplit('.').next()
        && trimmed.contains('.')
        && !last.is_empty()
    {
        return last.to_string();
    }
    trimmed.to_string()
}

fn map_eclipse_opt_enum(val: &str) -> Option<&'static str> {
    let lower = val.to_ascii_lowercase();
    if lower.ends_with(".none") || lower.ends_with(".o0") || lower == "0" || lower == "-o0" {
        Some("-O0")
    } else if lower.ends_with(".optimize")
        || lower.ends_with(".o1")
        || lower == "1"
        || lower == "-o1"
    {
        Some("-O1")
    } else if lower.ends_with(".more") || lower.ends_with(".o2") || lower == "2" || lower == "-o2" {
        Some("-O2")
    } else if lower.ends_with(".most") || lower.ends_with(".o3") || lower == "3" || lower == "-o3" {
        Some("-O3")
    } else if lower.ends_with(".size") || lower.ends_with(".os") || lower == "-os" {
        Some("-Os")
    } else {
        None
    }
}

fn extract_linker_and_mcu_from_flags(
    raw: &str,
    proj_name: &str,
    config_name: &str,
    src_dir: &Path,
    linker_script_raw: &mut Option<String>,
    detected_mcu: &mut Option<String>,
    raw_flags: &mut Vec<String>,
) {
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if let Some(path) = tok
            .strip_prefix("--lsl-file=")
            .or_else(|| tok.strip_prefix("-Wl,-T,"))
            .or_else(|| tok.strip_prefix("-subcommand="))
        {
            *linker_script_raw = Some(expand_eclipse_vars(path, proj_name, config_name, src_dir));
            i += 1;
            continue;
        }
        if (tok == "-T" || tok == "--lsl-file") && i + 1 < tokens.len() {
            *linker_script_raw = Some(expand_eclipse_vars(
                tokens[i + 1],
                proj_name,
                config_name,
                src_dir,
            ));
            i += 2;
            continue;
        }
        if let Some(cpu) = tok
            .strip_prefix("-mcpu=")
            .or_else(|| tok.strip_prefix("--cpu="))
            .or_else(|| tok.strip_prefix("-Xcpu="))
            && detected_mcu.is_none()
        {
            *detected_mcu = Some(cpu.trim_matches('"').to_string());
        }
        raw_flags.push(tok.to_string());
        i += 1;
    }
}

fn extract_mcu_hint(s: &str) -> Option<String> {
    let upper = s.to_ascii_uppercase();
    for token in upper.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        if [
            "TC21", "TC22", "TC23", "TC24", "TC26", "TC27", "TC29", "TC32", "TC33", "TC35", "TC36",
            "TC37", "TC38", "TC39", "TC3E", "TC44", "TC45", "TC46", "TC47", "TC48", "TC49", "TC4D",
            "TC4A", "TC4S", "R7F70", "RH850G3", "RH850G4",
        ]
        .iter()
        .any(|prefix| token.starts_with(prefix))
        {
            return Some(token.to_string());
        }
    }
    None
}

fn resolve_optional_rel(src_dir: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    if p.is_absolute() {
        return p.exists().then(|| p.to_path_buf());
    }
    let joined = src_dir.join(rel);
    joined.exists().then_some(joined)
}
