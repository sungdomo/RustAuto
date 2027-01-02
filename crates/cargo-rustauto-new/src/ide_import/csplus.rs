//! Renesas CS+ `.mtpj` XML project parser for RH850 CC-RH projects.

use crate::ide_import::{
    ImportWarning, ImportedProject, LinkerScriptInfo, LinkerScriptKind, ResourceOverride,
    ScopedOptions, ToolScope, VendorIde, is_source_file_ext, normalize_rel_path,
};
use crate::xml::{XmlElement, XmlNode, parse_xml};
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

    let mut state = CsPlusParseState::new(&src_dir, &selected_config);

    // Extract target device / MCU from active scope or root (supporting numbered tags like DeviceName-0)
    state.detect_mcu_in_tree(active_scope);
    if state.detected_mcu.is_none() {
        state.detect_mcu_in_tree(&root);
    }

    // Extract source files, libraries, user objects, linker scripts, and inline file/folder overrides
    collect_csplus_files(&root, &mut state);

    // Walk active build mode / configuration for language-scoped options, linker settings, and overrides
    state.walk_build_scope(active_scope);

    let CsPlusParseState {
        source_files,
        excluded_patterns,
        common_includes,
        common_macros,
        common_flags,
        c_includes,
        c_macros,
        c_flags,
        cxx_includes,
        cxx_macros,
        cxx_flags,
        asm_includes,
        asm_macros,
        asm_flags,
        resource_overrides,
        raw_libraries,
        library_search_paths,
        raw_user_objs,
        detected_mcu,
        linker_script_raw,
        warnings,
        ..
    } = state;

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
        include_paths: common_includes.into_iter().collect(),
        external_includes: Vec::new(),
        approved_external_roots: Vec::new(),
        macros: common_macros.into_iter().collect(),
        raw_flags: common_flags,
        boolean_options: Vec::new(),
        c_options: ScopedOptions {
            include_paths: c_includes.into_iter().collect(),
            macros: c_macros.into_iter().collect(),
            raw_flags: c_flags,
            boolean_options: Vec::new(),
        },
        cxx_options: ScopedOptions {
            include_paths: cxx_includes.into_iter().collect(),
            macros: cxx_macros.into_iter().collect(),
            raw_flags: cxx_flags,
            boolean_options: Vec::new(),
        },
        asm_options: ScopedOptions {
            include_paths: asm_includes.into_iter().collect(),
            macros: asm_macros.into_iter().collect(),
            raw_flags: asm_flags,
            boolean_options: Vec::new(),
        },
        linker_boolean_options: Vec::new(),
        workspace_sibling_includes: Vec::new(),
        resource_overrides,
        raw_libraries,
        library_search_paths,
        raw_user_objs,
        vendored_binaries: Vec::new(),
        link_libraries: Vec::new(),
        linker_script,
        linked_resources: Vec::new(),
        linked_files_to_copy: Vec::new(),
        warnings,
    })
}

struct CsPlusParseState<'a> {
    src_dir: &'a Path,
    selected_config: &'a str,
    source_files: BTreeSet<String>,
    excluded_patterns: BTreeSet<String>,
    common_includes: BTreeSet<String>,
    common_macros: BTreeSet<String>,
    common_flags: Vec<String>,
    c_includes: BTreeSet<String>,
    c_macros: BTreeSet<String>,
    c_flags: Vec<String>,
    cxx_includes: BTreeSet<String>,
    cxx_macros: BTreeSet<String>,
    cxx_flags: Vec<String>,
    asm_includes: BTreeSet<String>,
    asm_macros: BTreeSet<String>,
    asm_flags: Vec<String>,
    resource_overrides: Vec<ResourceOverride>,
    raw_libraries: Vec<String>,
    library_search_paths: Vec<String>,
    raw_user_objs: Vec<String>,
    detected_mcu: Option<String>,
    linker_script_raw: Option<String>,
    warnings: Vec<ImportWarning>,
}

impl<'a> CsPlusParseState<'a> {
    fn new(src_dir: &'a Path, selected_config: &'a str) -> Self {
        Self {
            src_dir,
            selected_config,
            source_files: BTreeSet::new(),
            excluded_patterns: BTreeSet::new(),
            common_includes: BTreeSet::new(),
            common_macros: BTreeSet::new(),
            common_flags: Vec::new(),
            c_includes: BTreeSet::new(),
            c_macros: BTreeSet::new(),
            c_flags: Vec::new(),
            cxx_includes: BTreeSet::new(),
            cxx_macros: BTreeSet::new(),
            cxx_flags: Vec::new(),
            asm_includes: BTreeSet::new(),
            asm_macros: BTreeSet::new(),
            asm_flags: Vec::new(),
            resource_overrides: Vec::new(),
            raw_libraries: Vec::new(),
            library_search_paths: Vec::new(),
            raw_user_objs: Vec::new(),
            detected_mcu: None,
            linker_script_raw: None,
            warnings: Vec::new(),
        }
    }

    fn detect_mcu_in_tree(&mut self, node: &XmlElement) {
        if self.detected_mcu.is_some() {
            return;
        }
        for child in node.children_elements() {
            let base = base_csplus_tag(&child.name);
            if matches!(
                base,
                "Device" | "DeviceName" | "TargetDevice" | "CpuProfile"
            ) {
                let text = child.text_content().trim().to_string();
                if !text.is_empty() {
                    self.detected_mcu = Some(text);
                    return;
                }
            }
            self.detect_mcu_in_tree(child);
            if self.detected_mcu.is_some() {
                return;
            }
        }
    }

    fn push_scoped_include(&mut self, scope: ToolScope, path: String) {
        if path.is_empty() {
            return;
        }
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
        if mac.is_empty() {
            return;
        }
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

    fn push_scoped_flag(&mut self, scope: ToolScope, flag: String) {
        if flag.is_empty() {
            return;
        }
        let target = match scope {
            ToolScope::Common | ToolScope::Linker => &mut self.common_flags,
            ToolScope::C => &mut self.c_flags,
            ToolScope::Cxx => &mut self.cxx_flags,
            ToolScope::Asm => &mut self.asm_flags,
        };
        target.push(flag);
    }

    fn push_library(&mut self, raw: &str) {
        let cleaned = raw.trim().trim_matches('"');
        if cleaned.is_empty() {
            return;
        }
        let value = if cleaned.contains('/')
            || cleaned.contains('\\')
            || cleaned.to_ascii_lowercase().ends_with(".lib")
            || cleaned.to_ascii_lowercase().ends_with(".a")
        {
            normalize_rel_path(cleaned)
        } else {
            cleaned.to_string()
        };
        if !value.is_empty() && !self.raw_libraries.contains(&value) {
            self.raw_libraries.push(value);
        }
    }

    fn push_library_search_path(&mut self, raw: &str) {
        let norm = normalize_rel_path(raw.trim().trim_matches('"'));
        if !norm.is_empty() && !self.library_search_paths.contains(&norm) {
            self.library_search_paths.push(norm);
        }
    }

    fn push_user_obj(&mut self, raw: &str) {
        let norm = normalize_rel_path(raw.trim().trim_matches('"'));
        if !norm.is_empty() && !self.raw_user_objs.contains(&norm) {
            self.raw_user_objs.push(norm);
        }
    }

    fn warn_unrecognized_option(&mut self, context: &str, tag: &str) {
        self.warnings.push(ImportWarning {
            category: "csplus-unrecognized-option".to_string(),
            message: format!(
                "Unrecognized Renesas CS+ option block '<{tag}>' in {context}; settings inside it were not imported automatically"
            ),
            remediation: "Inspect the source .mtpj file and mirror any required build or linker settings manually in CMakeLists.txt.".to_string(),
        });
    }

    fn walk_build_scope(&mut self, scope_node: &XmlElement) {
        for child in scope_node.children_elements() {
            let base = base_csplus_tag(&child.name);
            match base {
                // Skip file trees (handled by collect_csplus_files) and non-active build modes
                "Files" | "SourceFiles" => continue,
                "BuildMode" | "Configuration" => {
                    if config_matches(child, self.selected_config) {
                        self.walk_build_scope(child);
                    }
                    continue;
                }
                // Transparent structural wrappers
                "Project" | "Instance" | "GeneralOptions" | "CommonOptions" | "BuildOptions"
                | "ProjectOptions" => {
                    self.walk_build_scope(child);
                    continue;
                }
                _ => {}
            }

            if is_override_container_tag(base) {
                self.parse_individual_override_node(child, None);
                continue;
            }

            if let Some(tool_scope) = classify_tool_section(child) {
                if extract_override_target(child, false).is_some() {
                    self.parse_individual_override_node(child, Some(tool_scope));
                } else {
                    self.walk_tool_section(child, tool_scope);
                }
                continue;
            }

            // Direct option element under BuildMode / Configuration
            if self.try_process_property_element(child, ToolScope::Common) {
                continue;
            }

            // Warn if an unrecognized block looks like a linker or per-file/per-folder build option
            let lower = base.to_ascii_lowercase();
            if (lower.contains("link")
                || lower.contains("individual")
                || lower.contains("fileoption")
                || lower.contains("folderoption")
                || lower.contains("resourceoption"))
                && element_has_meaningful_content(child)
            {
                let ctx = format!("build mode '{}'", self.selected_config);
                self.warn_unrecognized_option(&ctx, &child.name);
            }
        }
    }

    fn walk_tool_section(&mut self, section: &XmlElement, scope: ToolScope) {
        // Handle inline flag text or Value attribute directly on the section tag
        // (e.g., <CompilerOptions>-Osize -Xchar=unsigned</CompilerOptions>
        // or <AssemblerOptions>-Xdebug</AssemblerOptions>)
        let direct_text = direct_text_content(section);
        if !direct_text.trim().is_empty() {
            self.parse_option_string(&direct_text, scope);
        }
        if let Some(attr_val) = section.attr("Value").filter(|v| !v.trim().is_empty()) {
            self.parse_option_string(attr_val, scope);
        }

        for child in section.children_elements() {
            let base = base_csplus_tag(&child.name);
            if is_override_container_tag(base) {
                self.parse_individual_override_node(child, Some(scope));
                continue;
            }
            if let Some(nested_scope) = classify_tool_section(child) {
                if extract_override_target(child, false).is_some() {
                    self.parse_individual_override_node(child, Some(nested_scope));
                } else {
                    self.walk_tool_section(child, nested_scope);
                }
                continue;
            }
            if self.try_process_property_element(child, scope) {
                continue;
            }
            if scope == ToolScope::Linker
                && !is_known_metadata_tag(base)
                && element_has_meaningful_content(child)
            {
                let ctx = format!("linker section '<{}>'", section.name);
                self.warn_unrecognized_option(&ctx, &child.name);
            }
        }
    }

    fn try_process_property_element(&mut self, el: &XmlElement, scope: ToolScope) -> bool {
        let base = base_csplus_tag(&el.name);
        match base {
            "IncludePath"
            | "AdditionalIncludePaths"
            | "IncludePaths"
            | "IncludeDirectory"
            | "IncludeDirectories" => {
                for item in collect_list_items(el, &["Path", "Value"]) {
                    let norm = normalize_rel_path(&item);
                    if !norm.is_empty() {
                        self.push_scoped_include(scope, norm);
                    }
                }
                true
            }
            "MacroDefinition"
            | "MacroDefinitions"
            | "PreprocessorDefines"
            | "Define"
            | "Defines"
            | "SymbolDefinition"
            | "SymbolDefinitions" => {
                for item in collect_list_items(el, &["Value", "Name"]) {
                    let cleaned = item.trim().trim_matches('"').to_string();
                    if !cleaned.is_empty() {
                        self.push_scoped_macro(scope, cleaned);
                    }
                }
                true
            }
            "LibraryPath"
            | "LibraryPaths"
            | "AdditionalLibraryPaths"
            | "AdditionalLibraryPath"
            | "LibPath"
            | "LibPaths"
            | "LibraryDirectory"
            | "LibraryDirectories" => {
                for item in collect_list_items(el, &["Path", "Value"]) {
                    self.push_library_search_path(&item);
                }
                true
            }
            "LibraryFile"
            | "LibraryFiles"
            | "LinkLibrary"
            | "LinkLibraries"
            | "AdditionalLibraries"
            | "Library"
            | "Libraries"
            | "ArchiveFile"
            | "ArchiveFiles" => {
                for item in collect_list_items(el, &["Path", "Value", "Name"]) {
                    self.push_library(&item);
                }
                true
            }
            "ObjectFile"
            | "ObjectFiles"
            | "AdditionalObjectFiles"
            | "UserObject"
            | "UserObjects"
            | "InputObject"
            | "InputObjects"
            | "RelocatableFile"
            | "RelocatableFiles" => {
                for item in collect_list_items(el, &["Path", "Value"]) {
                    self.push_user_obj(&item);
                }
                true
            }
            "LinkerScript" | "SubCommandFile" | "LinkSubCommand" | "RlinkSubFile"
            | "SubCommand" => {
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
                    self.linker_script_raw = Some(normalize_rel_path(chosen));
                }
                true
            }
            "CompilerOption"
            | "CompilerOptions"
            | "CompileOption"
            | "CompileOptions"
            | "AssemblerOption"
            | "AssemblerOptions"
            | "AssembleOption"
            | "AssembleOptions"
            | "LinkerOption"
            | "LinkerOptions"
            | "LinkOption"
            | "LinkOptions"
            | "Option"
            | "Options"
            | "OtherAdditionalOptions"
            | "AdditionalOptions"
            | "CommandLine"
            | "Flags"
            | "ExtraOptions" => {
                let effective_scope = match base {
                    "CompilerOption" | "CompilerOptions" | "CompileOption" | "CompileOptions"
                        if scope == ToolScope::Common =>
                    {
                        ToolScope::C
                    }
                    "AssemblerOption" | "AssemblerOptions" | "AssembleOption"
                    | "AssembleOptions"
                        if scope == ToolScope::Common =>
                    {
                        ToolScope::Asm
                    }
                    "LinkerOption" | "LinkerOptions" | "LinkOption" | "LinkOptions"
                        if scope == ToolScope::Common =>
                    {
                        ToolScope::Linker
                    }
                    _ => scope,
                };
                let text = el.text_content();
                if !text.trim().is_empty() {
                    self.parse_option_string(&text, effective_scope);
                }
                if let Some(attr_val) = el.attr("Value").filter(|v| !v.trim().is_empty()) {
                    self.parse_option_string(attr_val, effective_scope);
                }
                true
            }
            "OptimizationLevel" | "Optimization" => {
                let raw_val = el
                    .attr("Value")
                    .map(str::to_string)
                    .unwrap_or_else(|| el.text_content());
                if let Some(flag) = map_csplus_opt_value(raw_val.trim()) {
                    self.push_scoped_flag(scope, flag);
                } else if !raw_val.trim().is_empty() {
                    self.parse_option_string(&raw_val, scope);
                }
                true
            }
            _ => false,
        }
    }

    fn parse_option_string(&mut self, raw: &str, scope: ToolScope) {
        let tokens = split_option_tokens(raw);
        let mut idx = 0;
        while idx < tokens.len() {
            let tok = tokens[idx].as_str();
            // Handle two-token forms: -I <dir>, -D <def>, -L <dir>, -l <lib>, -T <script>
            if matches!(tok, "-I" | "-D" | "-L" | "-l" | "-T") && idx + 1 < tokens.len() {
                let next = tokens[idx + 1].trim().trim_matches('"');
                match tok {
                    "-I" => self.push_scoped_include(scope, normalize_rel_path(next)),
                    "-D" => self.push_scoped_macro(scope, next.to_string()),
                    "-L" => self.push_library_search_path(next),
                    "-l" => self.push_library(next),
                    "-T" if !next.is_empty() => {
                        self.linker_script_raw = Some(normalize_rel_path(next));
                    }
                    _ => {}
                }
                idx += 2;
                continue;
            }
            self.parse_single_option_token(tok, scope);
            idx += 1;
        }
    }

    fn parse_single_option_token(&mut self, tok: &str, scope: ToolScope) {
        if let Some(inc) = tok
            .strip_prefix("-I=")
            .or_else(|| tok.strip_prefix("-include="))
            .or_else(|| tok.strip_prefix("-I"))
            && !inc.is_empty()
        {
            self.push_scoped_include(scope, normalize_rel_path(inc.trim_matches('"')));
            return;
        }
        if let Some(def) = tok
            .strip_prefix("-D=")
            .or_else(|| tok.strip_prefix("-define="))
            .or_else(|| tok.strip_prefix("-D"))
            && !def.is_empty()
        {
            self.push_scoped_macro(scope, def.trim_matches('"').to_string());
            return;
        }
        if let Some(sub) = tok
            .strip_prefix("-subcommand=")
            .or_else(|| tok.strip_prefix("-T="))
            .or_else(|| tok.strip_prefix("-T"))
            && !sub.is_empty()
        {
            self.linker_script_raw = Some(normalize_rel_path(sub.trim_matches('"')));
            return;
        }
        if let Some(libpaths) = tok
            .strip_prefix("-libpath=")
            .or_else(|| tok.strip_prefix("-L="))
            .or_else(|| tok.strip_prefix("-L"))
            && !libpaths.is_empty()
        {
            for dir in split_comma_list(libpaths) {
                self.push_library_search_path(&dir);
            }
            return;
        }
        if let Some(libs) = tok.strip_prefix("-library=") {
            for lib in split_comma_list(libs) {
                self.push_library(&lib);
            }
            return;
        }
        if let Some(lib) = tok.strip_prefix("-l")
            && !lib.is_empty()
            && !lib.starts_with("ang=")
            && !lib.starts_with("ist")
        {
            self.push_library(lib);
            return;
        }
        if let Some(inputs) = tok.strip_prefix("-input=") {
            for item in split_comma_list(inputs) {
                let norm = normalize_rel_path(&item);
                if norm.is_empty() {
                    continue;
                }
                let ext = Path::new(&norm)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match ext.as_str() {
                    "lib" | "a" => self.push_library(&norm),
                    "sub" | "ld" => {
                        if self.linker_script_raw.is_none() {
                            self.linker_script_raw = Some(norm);
                        }
                    }
                    _ => self.push_user_obj(&norm),
                }
            }
            return;
        }
        if let Some(cpu) = tok
            .strip_prefix("-Xcpu=")
            .or_else(|| tok.strip_prefix("-Xcommon="))
            && self.detected_mcu.is_none()
        {
            self.detected_mcu = Some(cpu.trim_matches('"').to_string());
        }
        self.push_scoped_flag(scope, tok.to_string());
    }

    fn parse_individual_override_node(
        &mut self,
        node: &XmlElement,
        inherited_scope: Option<ToolScope>,
    ) {
        let base = base_csplus_tag(&node.name);
        let default_is_folder = base.to_ascii_lowercase().contains("folder");
        let Some((res_path, is_folder)) = extract_override_target(node, default_is_folder) else {
            if element_has_meaningful_content(node) {
                let ctx = format!("build mode '{}'", self.selected_config);
                self.warn_unrecognized_option(&ctx, &node.name);
            }
            return;
        };

        let default_scope = inherited_scope
            .or_else(|| classify_override_tag_scope(base))
            .unwrap_or(ToolScope::Common);

        self.collect_override_children(node, &res_path, is_folder, default_scope);
    }

    fn collect_override_children(
        &mut self,
        node: &XmlElement,
        res_path: &str,
        is_folder: bool,
        default_scope: ToolScope,
    ) {
        let mut direct = OverrideAccumulator::default();

        // Direct text / Value attribute on the override element itself (e.g., <CompileOptions Path="src/a.c">-O0</CompileOptions>)
        let direct_text = direct_text_content(node);
        if !direct_text.trim().is_empty() {
            parse_override_option_string(&direct_text, &mut direct);
        }
        if let Some(attr_val) = node.attr("Value").filter(|v| !v.trim().is_empty()) {
            parse_override_option_string(attr_val, &mut direct);
        }

        for child in node.children_elements() {
            let base = base_csplus_tag(&child.name);
            match base {
                // Target path metadata or nested file-tree elements handled elsewhere
                "File" | "SourceFile" | "Folder" | "RelativePath" | "Path" | "Name" => continue,
                "BuildMode" | "Configuration" => {
                    if config_matches(child, self.selected_config) {
                        self.collect_override_children(child, res_path, is_folder, default_scope);
                    }
                    continue;
                }
                _ => {}
            }

            if let Some(tool_scope) = classify_tool_section(child) {
                let mut scoped_acc = OverrideAccumulator::default();
                self.collect_override_tool_block(child, res_path, &mut scoped_acc);
                if let Some(ov) = scoped_acc.into_override(res_path, is_folder, tool_scope) {
                    self.resource_overrides.push(ov);
                }
                continue;
            }

            if process_override_property(child, &mut direct) {
                continue;
            }

            if !is_known_metadata_tag(base) && element_has_meaningful_content(child) {
                let kind = if is_folder { "folder" } else { "file" };
                let ctx = format!("{kind} override '{res_path}'");
                self.warn_unrecognized_option(&ctx, &child.name);
            }
        }

        if let Some(ov) = direct.into_override(res_path, is_folder, default_scope) {
            self.resource_overrides.push(ov);
        }
    }

    fn collect_override_tool_block(
        &mut self,
        tool_node: &XmlElement,
        res_path: &str,
        acc: &mut OverrideAccumulator,
    ) {
        let direct_text = direct_text_content(tool_node);
        if !direct_text.trim().is_empty() {
            parse_override_option_string(&direct_text, acc);
        }
        if let Some(attr_val) = tool_node.attr("Value").filter(|v| !v.trim().is_empty()) {
            parse_override_option_string(attr_val, acc);
        }

        for child in tool_node.children_elements() {
            let base = base_csplus_tag(&child.name);
            if process_override_property(child, acc) {
                continue;
            }
            if !is_known_metadata_tag(base) && element_has_meaningful_content(child) {
                let ctx = format!("override '{res_path}' (<{}>)", tool_node.name);
                self.warn_unrecognized_option(&ctx, &child.name);
            }
        }
    }
}

#[derive(Default)]
struct OverrideAccumulator {
    include_paths: BTreeSet<String>,
    macros: BTreeSet<String>,
    raw_flags: Vec<String>,
}

impl OverrideAccumulator {
    fn into_override(
        self,
        res_path: &str,
        is_folder: bool,
        scope: ToolScope,
    ) -> Option<ResourceOverride> {
        if self.include_paths.is_empty() && self.macros.is_empty() && self.raw_flags.is_empty() {
            return None;
        }
        Some(ResourceOverride {
            resource_path: res_path.to_string(),
            is_folder,
            scope,
            include_paths: self.include_paths.into_iter().collect(),
            workspace_sibling_includes: Vec::new(),
            macros: self.macros.into_iter().collect(),
            raw_flags: self.raw_flags,
            boolean_options: Vec::new(),
        })
    }
}

fn process_override_property(el: &XmlElement, acc: &mut OverrideAccumulator) -> bool {
    let base = base_csplus_tag(&el.name);
    match base {
        "IncludePath"
        | "AdditionalIncludePaths"
        | "IncludePaths"
        | "IncludeDirectory"
        | "IncludeDirectories" => {
            for item in collect_list_items(el, &["Path", "Value"]) {
                let norm = normalize_rel_path(&item);
                if !norm.is_empty() {
                    acc.include_paths.insert(norm);
                }
            }
            true
        }
        "MacroDefinition"
        | "MacroDefinitions"
        | "PreprocessorDefines"
        | "Define"
        | "Defines"
        | "SymbolDefinition"
        | "SymbolDefinitions" => {
            for item in collect_list_items(el, &["Value", "Name"]) {
                let cleaned = item.trim().trim_matches('"').to_string();
                if !cleaned.is_empty() {
                    acc.macros.insert(cleaned);
                }
            }
            true
        }
        "CompilerOption"
        | "CompilerOptions"
        | "CompileOption"
        | "CompileOptions"
        | "AssemblerOption"
        | "AssemblerOptions"
        | "AssembleOption"
        | "AssembleOptions"
        | "Option"
        | "Options"
        | "OtherAdditionalOptions"
        | "AdditionalOptions"
        | "CommandLine"
        | "Flags"
        | "ExtraOptions" => {
            let text = el.text_content();
            if !text.trim().is_empty() {
                parse_override_option_string(&text, acc);
            }
            if let Some(attr_val) = el.attr("Value").filter(|v| !v.trim().is_empty()) {
                parse_override_option_string(attr_val, acc);
            }
            true
        }
        "OptimizationLevel" | "Optimization" => {
            let raw_val = el
                .attr("Value")
                .map(str::to_string)
                .unwrap_or_else(|| el.text_content());
            if let Some(flag) = map_csplus_opt_value(raw_val.trim()) {
                acc.raw_flags.push(flag);
            } else if !raw_val.trim().is_empty() {
                parse_override_option_string(&raw_val, acc);
            }
            true
        }
        _ => false,
    }
}

fn parse_override_option_string(raw: &str, acc: &mut OverrideAccumulator) {
    let tokens = split_option_tokens(raw);
    let mut idx = 0;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if matches!(tok, "-I" | "-D") && idx + 1 < tokens.len() {
            let next = tokens[idx + 1].trim().trim_matches('"');
            if tok == "-I" {
                let norm = normalize_rel_path(next);
                if !norm.is_empty() {
                    acc.include_paths.insert(norm);
                }
            } else if !next.is_empty() {
                acc.macros.insert(next.to_string());
            }
            idx += 2;
            continue;
        }
        if let Some(inc) = tok
            .strip_prefix("-I=")
            .or_else(|| tok.strip_prefix("-include="))
            .or_else(|| tok.strip_prefix("-I"))
            && !inc.is_empty()
        {
            let norm = normalize_rel_path(inc.trim_matches('"'));
            if !norm.is_empty() {
                acc.include_paths.insert(norm);
            }
        } else if let Some(def) = tok
            .strip_prefix("-D=")
            .or_else(|| tok.strip_prefix("-define="))
            .or_else(|| tok.strip_prefix("-D"))
            && !def.is_empty()
        {
            acc.macros.insert(def.trim_matches('"').to_string());
        } else {
            acc.raw_flags.push(tok.to_string());
        }
        idx += 1;
    }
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

fn collect_csplus_files(node: &XmlElement, state: &mut CsPlusParseState<'_>) {
    collect_csplus_files_in_node(node, "", false, state);
}

fn collect_csplus_files_in_node(
    node: &XmlElement,
    folder_prefix: &str,
    in_files_tree: bool,
    state: &mut CsPlusParseState<'_>,
) {
    for child in node.children_elements() {
        let base = base_csplus_tag(&child.name);
        match base {
            "BuildMode" | "Configuration" => {
                if config_matches(child, state.selected_config) {
                    collect_csplus_files_in_node(child, folder_prefix, in_files_tree, state);
                }
            }
            "Files" | "SourceFiles" => {
                collect_csplus_files_in_node(child, folder_prefix, true, state);
            }
            "Folder" => {
                if is_excluded_element(child) {
                    if let Some(raw_folder) = child
                        .attr("Path")
                        .or_else(|| child.attr("RelativePath"))
                        .or_else(|| child.attr("Name"))
                    {
                        let resolved =
                            resolve_folder_child_path(folder_prefix, raw_folder, state.src_dir);
                        if !resolved.is_empty() {
                            state.excluded_patterns.insert(resolved);
                        }
                    }
                    continue;
                }
                let raw_folder = child
                    .attr("Path")
                    .or_else(|| child.attr("RelativePath"))
                    .or_else(|| child.attr("Name"))
                    .unwrap_or("");
                let next_prefix =
                    resolve_folder_child_path(folder_prefix, raw_folder, state.src_dir);
                if !next_prefix.is_empty() {
                    state.collect_override_children(child, &next_prefix, true, ToolScope::Common);
                }
                collect_csplus_files_in_node(child, &next_prefix, true, state);
            }
            "File" | "SourceFile" | "RelativePath" => {
                let raw_path = extract_file_element_path(child);
                let norm = resolve_folder_child_path(folder_prefix, &raw_path, state.src_dir);
                if norm.is_empty() {
                    continue;
                }
                if is_excluded_element(child) {
                    state.excluded_patterns.insert(norm);
                    continue;
                }
                let p = Path::new(&norm);
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match ext.as_str() {
                    "sub" | "ld" => {
                        if state.linker_script_raw.is_none() {
                            state.linker_script_raw = Some(norm);
                        }
                    }
                    "lib" | "a" => {
                        state.push_library(&norm);
                    }
                    "obj" | "o" => {
                        state.push_user_obj(&norm);
                    }
                    _ => {
                        if is_source_file_ext(p) {
                            let full = state.src_dir.join(&norm);
                            if !full.is_file() {
                                state.warnings.push(ImportWarning {
                                    category: "missing-source".to_string(),
                                    message: format!(
                                        "CS+ project references source file '{norm}' which was not found at '{}'",
                                        full.display()
                                    ),
                                    remediation: "Verify the file path in the source CS+ project or update CMakeLists.txt.".to_string(),
                                });
                            }
                            state.source_files.insert(norm.clone());
                        }
                        if base != "RelativePath" {
                            state.collect_override_children(child, &norm, false, ToolScope::Common);
                        }
                    }
                }
            }
            _ if is_override_container_tag(base) => {
                // Do not treat <File> tags inside <IndividualCompileOptions> as project file entries.
            }
            _ => {
                if !in_files_tree {
                    collect_csplus_files_in_node(child, folder_prefix, false, state);
                }
            }
        }
    }
}

fn base_csplus_tag(tag: &str) -> &str {
    if let Some((prefix, suffix)) = tag.rsplit_once('-')
        && !prefix.is_empty()
        && !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        return prefix;
    }
    tag
}

fn config_matches(el: &XmlElement, selected_config: &str) -> bool {
    match el.attr("Name").or_else(|| el.attr("name")) {
        Some(name) => name.eq_ignore_ascii_case(selected_config),
        None => true,
    }
}

fn is_excluded_element(el: &XmlElement) -> bool {
    el.attr("Exclude")
        .or_else(|| el.attr("Excluded"))
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || el
            .attr("Build")
            .is_some_and(|v| v.eq_ignore_ascii_case("false"))
}

fn classify_tool_section(el: &XmlElement) -> Option<ToolScope> {
    let base = base_csplus_tag(&el.name);
    match base {
        "CCompiler" | "CCompilerOptions" | "COptions" | "CompileOptions" | "Compiler"
        | "CompilerOptions" => Some(ToolScope::C),
        "CppCompiler" | "CxxCompiler" | "CppCompilerOptions" | "CxxCompilerOptions"
        | "CppCompileOptions" | "CxxCompileOptions" | "CppOptions" | "CxxOptions" => {
            Some(ToolScope::Cxx)
        }
        "Assembler" | "AssemblerOptions" | "AssembleOptions" | "AssembleOption" | "AsmOptions"
        | "AsmCompiler" | "AsmCompilerOptions" => Some(ToolScope::Asm),
        "Linker" | "LinkerOptions" | "LinkOptions" | "LinkOption" | "RlinkOptions" | "Rlink" => {
            Some(ToolScope::Linker)
        }
        "Tool" | "BuildTool" => {
            let hint = [
                el.attr("Name"),
                el.attr("Type"),
                el.attr("Id"),
                el.attr("Category"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
            if hint.contains("c++") || hint.contains("cpp") || hint.contains("cxx") {
                Some(ToolScope::Cxx)
            } else if hint.contains("asm") || hint.contains("assembl") {
                Some(ToolScope::Asm)
            } else if hint.contains("link") || hint.contains("rlink") {
                Some(ToolScope::Linker)
            } else if hint.contains("compil")
                || hint.contains("cc-rh")
                || hint.contains("ccrh")
                || hint == "c"
            {
                Some(ToolScope::C)
            } else {
                Some(ToolScope::Common)
            }
        }
        _ => None,
    }
}

fn is_override_container_tag(base: &str) -> bool {
    matches!(
        base,
        "IndividualCompileOptions"
            | "IndividualCppCompileOptions"
            | "IndividualCxxCompileOptions"
            | "IndividualAssembleOptions"
            | "IndividualBuildOptions"
            | "IndividualOptions"
            | "FileOptions"
            | "FileOption"
            | "FolderOptions"
            | "FolderOption"
            | "ResourceOptions"
            | "ResourceOption"
            | "BuildOption"
    )
}

fn classify_override_tag_scope(base: &str) -> Option<ToolScope> {
    match base {
        "IndividualCompileOptions" => Some(ToolScope::C),
        "IndividualCppCompileOptions" | "IndividualCxxCompileOptions" => Some(ToolScope::Cxx),
        "IndividualAssembleOptions" => Some(ToolScope::Asm),
        _ => None,
    }
}

fn extract_override_target(el: &XmlElement, default_is_folder: bool) -> Option<(String, bool)> {
    if let Some(folder) = el.attr("Folder").filter(|s| !s.trim().is_empty()) {
        return Some((normalize_rel_path(folder), true));
    }
    for key in ["Path", "File", "FilePath", "RelativePath", "ResourcePath"] {
        if let Some(val) = el.attr(key).filter(|s| !s.trim().is_empty()) {
            return Some((normalize_rel_path(val), default_is_folder));
        }
    }
    if default_is_folder && let Some(name) = el.attr("Name").filter(|s| !s.trim().is_empty()) {
        return Some((normalize_rel_path(name), true));
    }
    for child in el.children_elements() {
        let base = base_csplus_tag(&child.name);
        if matches!(base, "Folder") {
            let v = child
                .attr("Path")
                .or_else(|| child.attr("Name"))
                .map(str::to_string)
                .unwrap_or_else(|| child.text_content());
            let norm = normalize_rel_path(v.trim());
            if !norm.is_empty() {
                return Some((norm, true));
            }
        }
        if matches!(base, "File" | "RelativePath" | "Path") {
            let v = child
                .attr("Path")
                .or_else(|| child.attr("RelativePath"))
                .map(str::to_string)
                .unwrap_or_else(|| child.text_content());
            let norm = normalize_rel_path(v.trim());
            if !norm.is_empty() {
                return Some((norm, default_is_folder));
            }
        }
    }
    None
}

fn extract_file_element_path(el: &XmlElement) -> String {
    if let Some(p) = el
        .attr("Path")
        .or_else(|| el.attr("RelativePath"))
        .or_else(|| el.attr("Name"))
        .filter(|s| !s.trim().is_empty())
    {
        return p.trim().to_string();
    }
    for child in el.children_elements() {
        if matches!(base_csplus_tag(&child.name), "RelativePath" | "Path") {
            let t = child.text_content().trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
    }
    direct_text_content(el).trim().to_string()
}

fn resolve_folder_child_path(folder_prefix: &str, raw_child: &str, src_dir: &Path) -> String {
    let norm = normalize_rel_path(raw_child.trim());
    if folder_prefix.is_empty() || norm.is_empty() {
        return norm;
    }
    let bytes = norm.as_bytes();
    let is_abs_or_parent = norm.starts_with('/')
        || norm.starts_with("../")
        || norm == ".."
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':');
    if is_abs_or_parent
        || norm == folder_prefix
        || norm.starts_with(&format!("{folder_prefix}/"))
        || src_dir.join(&norm).exists()
    {
        return norm;
    }
    format!("{folder_prefix}/{norm}")
}

fn direct_text_content(el: &XmlElement) -> String {
    let mut out = String::new();
    for node in &el.children {
        if let XmlNode::Text(t) = node {
            out.push_str(t);
        }
    }
    out
}

fn collect_list_items(el: &XmlElement, attr_keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for item in split_semicolon_or_lines(&el.text_content()) {
        out.push(item);
    }
    for key in attr_keys {
        if let Some(val) = el.attr(key) {
            for item in split_semicolon_or_lines(val) {
                out.push(item);
            }
        }
    }
    out
}

fn map_csplus_opt_value(val: &str) -> Option<String> {
    match val.to_ascii_lowercase().as_str() {
        "nothing" | "none" | "o0" => Some("-Onothing".to_string()),
        "default" | "o1" => Some("-Odefault".to_string()),
        "speed" | "o2" => Some("-Ospeed".to_string()),
        "size" | "os" => Some("-Osize".to_string()),
        "max" | "o3" => Some("-Omax".to_string()),
        _ => None,
    }
}

fn is_known_metadata_tag(base: &str) -> bool {
    matches!(
        base,
        "Device"
            | "DeviceName"
            | "TargetDevice"
            | "CpuProfile"
            | "ProjectName"
            | "Guid"
            | "Version"
            | "Description"
            | "OutputDirectory"
            | "IntermediateDirectory"
            | "OutputFile"
            | "OutputFileName"
            | "BuildOrder"
            | "Active"
            | "Exclude"
            | "Excluded"
            | "Build"
            | "Category"
            | "Type"
            | "Name"
            | "Path"
            | "RelativePath"
    )
}

fn element_has_meaningful_content(el: &XmlElement) -> bool {
    !el.text_content().trim().is_empty() || !el.attrs.is_empty() || !el.children.is_empty()
}

fn split_semicolon_or_lines(raw: &str) -> Vec<String> {
    raw.split([';', '\n', '\r'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_comma_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_option_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quote: Option<char> = None;

    for ch in raw.chars() {
        if let Some(q) = in_quote {
            if ch == q {
                in_quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            c if c.is_ascii_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}
