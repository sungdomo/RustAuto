use crate::ValidationProfile;
use crate::catalog::{allowed_arch_cpu_summary, lookup_arch_cpu, lookup_target};
use crate::feature_enabled;
use crate::json::{JsonValue, parse_json};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SafetyProfile {
    #[default]
    Auto,
    Debug,
    Integration,
    Release,
}

impl SafetyProfile {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "debug" | "dev" => Ok(Self::Debug),
            "integration" => Ok(Self::Integration),
            "release" => Ok(Self::Release),
            other => Err(format!(
                "invalid RUSTAUTO_SAFETY_PROFILE='{other}' (expected auto, debug, integration, or release)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Debug => "debug",
            Self::Integration => "integration",
            Self::Release => "release",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyCheckConfig {
    pub profile: SafetyProfile,
    pub allow_no_overflow_checks: bool,
    pub ack_host_only_target: bool,
    pub audit_manifest: Option<PathBuf>,
    pub audit_manifest_dir: Option<PathBuf>,
    pub audit_cache: bool,
}

impl Default for SafetyCheckConfig {
    fn default() -> Self {
        Self {
            profile: SafetyProfile::Auto,
            allow_no_overflow_checks: false,
            ack_host_only_target: false,
            audit_manifest: None,
            audit_manifest_dir: None,
            audit_cache: true,
        }
    }
}

pub(super) fn parse_env_bool(var_name: &str) -> Result<bool, String> {
    match env::var(var_name) {
        Ok(val) => Ok(matches!(
            val.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )),
        Err(env::VarError::NotPresent) => Ok(false),
        Err(env::VarError::NotUnicode(_)) => Err(format!("{var_name} contains invalid UTF-8")),
    }
}

pub(super) fn parse_env_bool_default_true(var_name: &str) -> Result<bool, String> {
    match env::var(var_name) {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "" | "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            other => Err(format!(
                "invalid {var_name}='{other}' (expected 0, 1, false, true, no, yes, off, or on)"
            )),
        },
        Err(env::VarError::NotPresent) => Ok(true),
        Err(env::VarError::NotUnicode(_)) => Err(format!("{var_name} contains invalid UTF-8")),
    }
}

pub(super) fn audit_cache_enabled_from_env() -> bool {
    parse_env_bool_default_true("RUSTAUTO_AUDIT_CACHE").unwrap_or(true)
}

impl SafetyCheckConfig {
    pub fn from_env() -> Result<Self, String> {
        let profile = match env::var("RUSTAUTO_SAFETY_PROFILE") {
            Ok(val) => SafetyProfile::parse(&val)?,
            Err(env::VarError::NotPresent) => SafetyProfile::Auto,
            Err(env::VarError::NotUnicode(_)) => {
                return Err("RUSTAUTO_SAFETY_PROFILE contains invalid UTF-8".to_string());
            }
        };

        let allow_no_overflow_checks = parse_env_bool("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS")?;
        let ack_host_only_target = parse_env_bool("RUSTAUTO_ACK_HOST_ONLY_TARGET")?;
        let audit_cache = parse_env_bool_default_true("RUSTAUTO_AUDIT_CACHE")?;

        let audit_manifest = match env::var("RUSTAUTO_AUDIT_MANIFEST") {
            Ok(val) => {
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                }
            }
            Err(env::VarError::NotPresent) => None,
            Err(env::VarError::NotUnicode(_)) => {
                return Err("RUSTAUTO_AUDIT_MANIFEST contains invalid UTF-8".to_string());
            }
        };

        let audit_manifest_dir = match env::var("RUSTAUTO_AUDIT_MANIFEST_DIR") {
            Ok(val) => {
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(PathBuf::from(trimmed))
                }
            }
            Err(env::VarError::NotPresent) => None,
            Err(env::VarError::NotUnicode(_)) => {
                return Err("RUSTAUTO_AUDIT_MANIFEST_DIR contains invalid UTF-8".to_string());
            }
        };

        if audit_manifest.is_some() && audit_manifest_dir.is_some() {
            return Err(
                "RUSTAUTO_AUDIT_MANIFEST and RUSTAUTO_AUDIT_MANIFEST_DIR cannot both be set"
                    .to_string(),
            );
        }

        Ok(Self {
            profile,
            allow_no_overflow_checks,
            ack_host_only_target,
            audit_manifest,
            audit_manifest_dir,
            audit_cache,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompilerKind {
    Rustc,
    ClangC,
    ClangCxx,
}

impl CompilerKind {
    pub fn detect(compiler: &str) -> Self {
        let name = Path::new(compiler)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(compiler)
            .to_ascii_lowercase();
        if name.starts_with("clang++")
            || name.ends_with("-clang++")
            || name.contains("clang++")
            || name.starts_with("g++")
            || name.ends_with("-g++")
            || name == "c++"
        {
            Self::ClangCxx
        } else if name.starts_with("clang")
            || name.ends_with("-clang")
            || name.contains("clang")
            || name.starts_with("gcc")
            || name.ends_with("-gcc")
            || name == "cc"
        {
            Self::ClangC
        } else {
            Self::Rustc
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rustc => "rustc",
            Self::ClangC => "clang",
            Self::ClangCxx => "clang++",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationOutcome {
    Bypassed,
    Passed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    pub outcome: ValidationOutcome,
    pub compiler_kind: CompilerKind,
    pub target: Option<String>,
    pub safety_profile: SafetyProfile,
    pub effective_profile: &'static str,
    pub validated_flags: Vec<String>,
    pub active_opt_outs: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl ValidationReport {
    pub fn bypassed(compiler_kind: CompilerKind, safety_profile: SafetyProfile) -> Self {
        Self {
            outcome: ValidationOutcome::Bypassed,
            compiler_kind,
            target: None,
            safety_profile,
            effective_profile: "bypassed",
            validated_flags: Vec::new(),
            active_opt_outs: Vec::new(),
            warnings: Vec::new(),
            errors: Vec::new(),
        }
    }

    pub fn is_passed(&self) -> bool {
        self.errors.is_empty()
    }
}

pub(super) const MAX_RESPONSE_FILE_DEPTH: usize = 8;
const MAX_RESPONSE_FILE_BYTES: u64 = 1024 * 1024;
pub(super) const MAX_EXPANDED_ARGS: usize = 16_384;

pub(super) fn normalize_target_name(target: &str) -> &str {
    if target.ends_with(".json") {
        Path::new(target)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(target)
    } else {
        target
    }
}

pub fn is_safety_target(target: &str) -> bool {
    let normalized = normalize_target_name(target);
    if let Some(entry) = lookup_target(normalized) {
        return entry.validation_profile == ValidationProfile::SafetyNoStd;
    }
    if target.ends_with(".json")
        && let Ok(spec_text) = fs::read_to_string(target)
        && let Ok(JsonValue::Object(obj)) = parse_json(&spec_text)
    {
        let arch = obj.get("arch").and_then(JsonValue::as_str);
        let os = obj.get("os").and_then(JsonValue::as_str);
        if matches!(arch, Some("tricore" | "rh850")) && matches!(os, None | Some("none")) {
            return true;
        }
    }
    normalized.ends_with("-unknown-none-eabi") || normalized.ends_with("-unknown-none-ccrh")
}

pub fn is_host_only_target(target: &str) -> bool {
    normalize_target_name(target).starts_with("rh850-")
}

pub fn is_clang_safety_target(target: &str) -> bool {
    let normalized = normalize_target_name(target);
    normalized == "tricore"
        || normalized == "rh850"
        || normalized.starts_with("tricore-")
        || normalized.starts_with("rh850-")
}

pub(super) fn read_response_file_checked(
    path_str: &str,
    depth: usize,
    active_files: &[PathBuf],
) -> Result<(PathBuf, String), String> {
    if path_str.is_empty() {
        return Err("empty response file path '@' is not allowed".to_string());
    }
    if depth > MAX_RESPONSE_FILE_DEPTH {
        return Err(format!(
            "response file '{path_str}' exceeds maximum nesting depth of {MAX_RESPONSE_FILE_DEPTH}"
        ));
    }

    let path = Path::new(path_str);
    let identity = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if active_files.contains(&identity) {
        return Err(format!(
            "cyclic response file reference detected for '{path_str}'"
        ));
    }

    let file = fs::File::open(path)
        .map_err(|err| format!("failed to read response file '{path_str}': {err}"))?;
    let mut raw = Vec::new();
    file.take(MAX_RESPONSE_FILE_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|err| format!("failed to read response file '{path_str}': {err}"))?;
    if raw.len() as u64 > MAX_RESPONSE_FILE_BYTES {
        return Err(format!(
            "response file '{path_str}' exceeds maximum size of {MAX_RESPONSE_FILE_BYTES} bytes"
        ));
    }

    let content = String::from_utf8(raw)
        .map_err(|_| format!("response file '{path_str}' contains invalid UTF-8"))?;
    Ok((identity, content))
}

pub(super) fn expand_response_file(
    path_str: &str,
    depth: usize,
    active_files: &mut Vec<PathBuf>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    let (identity, content) = read_response_file_checked(path_str, depth, active_files)?;

    active_files.push(identity);
    let result = (|| {
        for line in content.lines() {
            if let Some(nested_path) = line.strip_prefix('@') {
                expand_response_file(nested_path, depth + 1, active_files, out)?;
            } else {
                if out.len() >= MAX_EXPANDED_ARGS {
                    return Err(format!(
                        "expanded rustc arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
                    ));
                }
                out.push(line.to_string());
            }
        }
        Ok(())
    })();
    active_files.pop();
    result
}

pub(super) fn expand_rustc_args<S: AsRef<str>>(args: &[S]) -> Result<Vec<String>, String> {
    let mut expanded = Vec::with_capacity(args.len());
    let mut active_files = Vec::new();
    for arg in args {
        let arg_str = arg.as_ref();
        if let Some(path_str) = arg_str.strip_prefix('@') {
            expand_response_file(path_str, 1, &mut active_files, &mut expanded)?;
        } else {
            if expanded.len() >= MAX_EXPANDED_ARGS {
                return Err(format!(
                    "expanded rustc arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
                ));
            }
            expanded.push(arg_str.to_string());
        }
    }
    Ok(expanded)
}

pub(super) fn tokenize_clang_response_file(
    path_str: &str,
    content: &str,
) -> Result<Vec<String>, String> {
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum QuoteState {
        None,
        Single,
        Double,
    }

    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote = QuoteState::None;
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            QuoteState::None => {
                if ch.is_ascii_whitespace() {
                    if in_token {
                        if tokens.len() >= MAX_EXPANDED_ARGS {
                            return Err(format!(
                                "expanded clang arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
                            ));
                        }
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                } else if ch == '\'' {
                    quote = QuoteState::Single;
                    in_token = true;
                } else if ch == '"' {
                    quote = QuoteState::Double;
                    in_token = true;
                } else if ch == '\\' {
                    match chars.next() {
                        Some('\n') => {}
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            } else {
                                current.push('\r');
                                in_token = true;
                            }
                        }
                        Some(escaped) => {
                            current.push(escaped);
                            in_token = true;
                        }
                        None => {
                            return Err(format!(
                                "response file '{path_str}' ends with a trailing backslash escape"
                            ));
                        }
                    }
                } else {
                    current.push(ch);
                    in_token = true;
                }
            }
            QuoteState::Single => {
                if ch == '\'' {
                    quote = QuoteState::None;
                } else if ch == '\\' {
                    match chars.next() {
                        Some('\n') => {}
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            } else {
                                current.push('\r');
                            }
                        }
                        Some(escaped) => current.push(escaped),
                        None => {
                            return Err(format!(
                                "response file '{path_str}' contains an unclosed single quote"
                            ));
                        }
                    }
                } else {
                    current.push(ch);
                }
            }
            QuoteState::Double => {
                if ch == '"' {
                    quote = QuoteState::None;
                } else if ch == '\\' {
                    match chars.next() {
                        Some('\n') => {}
                        Some('\r') => {
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            } else {
                                current.push('\r');
                            }
                        }
                        Some(escaped) => current.push(escaped),
                        None => {
                            return Err(format!(
                                "response file '{path_str}' contains an unclosed double quote"
                            ));
                        }
                    }
                } else {
                    current.push(ch);
                }
            }
        }
    }

    match quote {
        QuoteState::Single => {
            return Err(format!(
                "response file '{path_str}' contains an unclosed single quote"
            ));
        }
        QuoteState::Double => {
            return Err(format!(
                "response file '{path_str}' contains an unclosed double quote"
            ));
        }
        QuoteState::None => {}
    }

    if in_token {
        if tokens.len() >= MAX_EXPANDED_ARGS {
            return Err(format!(
                "expanded clang arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
            ));
        }
        tokens.push(current);
    }

    Ok(tokens)
}

pub(super) fn expand_clang_response_file(
    path_str: &str,
    depth: usize,
    active_files: &mut Vec<PathBuf>,
    out: &mut Vec<String>,
) -> Result<(), String> {
    let (identity, content) = read_response_file_checked(path_str, depth, active_files)?;
    let tokens = tokenize_clang_response_file(path_str, &content)?;
    let parent_dir = Path::new(path_str).parent();

    active_files.push(identity);
    let result = (|| {
        for token in tokens {
            if let Some(nested_raw) = token.strip_prefix('@') {
                if nested_raw.is_empty() {
                    return Err("empty response file path '@' is not allowed".to_string());
                }
                let nested_path = if Path::new(nested_raw).is_relative() {
                    if let Some(dir) = parent_dir {
                        let candidate = dir.join(nested_raw);
                        if candidate.exists() {
                            candidate.to_string_lossy().into_owned()
                        } else {
                            nested_raw.to_string()
                        }
                    } else {
                        nested_raw.to_string()
                    }
                } else {
                    nested_raw.to_string()
                };
                expand_clang_response_file(&nested_path, depth + 1, active_files, out)?;
            } else {
                if out.len() >= MAX_EXPANDED_ARGS {
                    return Err(format!(
                        "expanded clang arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
                    ));
                }
                out.push(token);
            }
        }
        Ok(())
    })();
    active_files.pop();
    result
}

pub(super) fn expand_clang_args<S: AsRef<str>>(args: &[S]) -> Result<Vec<String>, String> {
    let mut expanded = Vec::with_capacity(args.len());
    let mut active_files = Vec::new();
    for arg in args {
        let arg_str = arg.as_ref();
        if let Some(path_str) = arg_str.strip_prefix('@') {
            expand_clang_response_file(path_str, 1, &mut active_files, &mut expanded)?;
        } else {
            if expanded.len() >= MAX_EXPANDED_ARGS {
                return Err(format!(
                    "expanded clang arguments exceed maximum limit of {MAX_EXPANDED_ARGS}"
                ));
            }
            expanded.push(arg_str.to_string());
        }
    }
    Ok(expanded)
}

pub(super) fn rustc_flag_takes_separate_value(arg: &str) -> bool {
    matches!(
        arg,
        "-L" | "-l"
            | "--extern"
            | "--cfg"
            | "--check-cfg"
            | "--crate-name"
            | "--sysroot"
            | "-A"
            | "--allow"
            | "-W"
            | "--warn"
            | "--force-warn"
            | "-D"
            | "--deny"
            | "-F"
            | "--forbid"
            | "--cap-lints"
            | "--edition"
            | "--error-format"
            | "--color"
            | "--json"
            | "--diagnostic-width"
            | "--remap-path-scope"
            | "--env-set"
    )
}

pub(super) fn is_query_only_rustc_print(spec: &str) -> bool {
    let kind = spec.split('=').next().unwrap_or(spec);
    matches!(
        kind,
        "cfg"
            | "crate-name"
            | "file-names"
            | "sysroot"
            | "target-libdir"
            | "target-list"
            | "target-cpus"
            | "target-features"
            | "target-spec-json"
            | "all-target-specs-json"
            | "relocation-models"
            | "code-models"
            | "tls-models"
            | "calling-conventions"
            | "split-debuginfo"
            | "stack-protector-strategies"
            | "deployment-target"
            | "check-cfg"
            | "host-tuple"
    )
}

pub(super) fn parse_rustc_bool(val: &str) -> Option<bool> {
    match val.to_ascii_lowercase().as_str() {
        "" | "yes" | "y" | "on" | "true" => Some(true),
        "no" | "n" | "off" | "false" => Some(false),
        _ => None,
    }
}

pub(super) fn is_debuginfo_enabled(val: &str) -> bool {
    !matches!(val.to_ascii_lowercase().as_str(), "0" | "none")
}

pub fn validate_rustc_args<S: AsRef<str>>(
    args: &[S],
    config: &SafetyCheckConfig,
) -> Result<ValidationOutcome, Vec<String>> {
    let report = validate_rustc_args_detailed(args, config);
    if report.errors.is_empty() {
        Ok(report.outcome)
    } else {
        Err(report.errors)
    }
}

pub fn validate_rustc_args_detailed<S: AsRef<str>>(
    args: &[S],
    config: &SafetyCheckConfig,
) -> ValidationReport {
    let expanded_args = match expand_rustc_args(args) {
        Ok(v) => v,
        Err(err) => {
            return ValidationReport {
                outcome: ValidationOutcome::Passed,
                compiler_kind: CompilerKind::Rustc,
                target: None,
                safety_profile: config.profile,
                effective_profile: config.profile.as_str(),
                validated_flags: Vec::new(),
                active_opt_outs: Vec::new(),
                warnings: Vec::new(),
                errors: vec![err],
            };
        }
    };

    let mut target: Option<String> = None;
    let mut crate_types: Vec<String> = Vec::new();
    let mut panic_strategy: Option<String> = None;
    let mut opt_level: Option<String> = None;
    let mut overflow_checks: Option<bool> = None;
    let mut debug_assertions: Option<bool> = None;
    let mut debuginfo_enabled = false;
    let mut target_features: Vec<String> = Vec::new();
    let mut target_cpu: Option<String> = None;
    let mut lto_flag: Option<String> = None;
    let mut linker_plugin_lto_flag: Option<String> = None;
    let mut remap_path_prefixes: Vec<String> = Vec::new();
    let mut emit_stack_sizes = false;
    let mut stack_protector: Option<&'static str> = None;
    let mut disallowed_z_flags: Vec<String> = Vec::new();

    let mut apply_codegen = |opt: &str| {
        let (key, val) = match opt.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (opt, None),
        };
        let normalized_key = key.replace('_', "-");
        match normalized_key.as_str() {
            "panic" => {
                if let Some(v) = val {
                    panic_strategy = Some(v.to_string());
                }
            }
            "opt-level" => {
                if let Some(v) = val {
                    opt_level = Some(v.to_string());
                }
            }
            "overflow-checks" => {
                overflow_checks = match val {
                    Some(v) => parse_rustc_bool(v),
                    None => Some(true),
                };
            }
            "debug-assertions" => {
                debug_assertions = match val {
                    Some(v) => parse_rustc_bool(v),
                    None => Some(true),
                };
            }
            "debuginfo" => {
                debuginfo_enabled = match val {
                    Some(v) => is_debuginfo_enabled(v),
                    None => true,
                };
            }
            "target-feature" => {
                if let Some(v) = val {
                    target_features.push(v.to_string());
                }
            }
            "target-cpu" => {
                if let Some(v) = val {
                    target_cpu = Some(v.to_string());
                }
            }
            "lto" => {
                lto_flag = match val {
                    Some(v) if parse_rustc_bool(v) == Some(false) => None,
                    Some(v) => Some(format!("-C lto={v}")),
                    None => Some("-C lto".to_string()),
                };
            }
            "linker-plugin-lto" => {
                linker_plugin_lto_flag = match val {
                    Some(v) if parse_rustc_bool(v) == Some(false) => None,
                    Some(v) => Some(format!("-C linker-plugin-lto={v}")),
                    None => Some("-C linker-plugin-lto".to_string()),
                };
            }
            _ => {}
        }
    };

    let mut apply_z = |opt: &str| {
        let (key, val) = match opt.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (opt, None),
        };
        let normalized_key = key.replace('_', "-");
        if normalized_key == "emit-stack-sizes" {
            emit_stack_sizes = match val {
                Some(v) => parse_rustc_bool(v).unwrap_or(false),
                None => true,
            };
        } else if normalized_key == "stack-protector" {
            match val {
                Some("basic") => stack_protector = Some("basic"),
                Some("strong") => stack_protector = Some("strong"),
                Some("all") => stack_protector = Some("all"),
                Some("none") => stack_protector = None,
                _ => disallowed_z_flags.push(opt.to_string()),
            }
        } else {
            disallowed_z_flags.push(opt.to_string());
        }
    };

    let mut saw_query_flag = false;
    let mut saw_query_print = false;
    let mut saw_non_query_print = false;
    let mut saw_emit_flag = false;
    let mut saw_source_input = false;
    let mut parse_errors: Vec<String> = Vec::new();

    let mut i = 0;
    while i < expanded_args.len() {
        let arg = expanded_args[i].as_str();

        if arg == "--" {
            if i + 1 < expanded_args.len() {
                saw_source_input = true;
            }
            break;
        }

        if matches!(arg, "-vV" | "-V" | "--version" | "-h" | "--help")
            || arg.starts_with("--explain=")
        {
            saw_query_flag = true;
        } else if arg == "--explain" {
            if i + 1 < expanded_args.len() {
                saw_query_flag = true;
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if arg == "--print" {
            if let Some(next) = expanded_args.get(i + 1) {
                if is_query_only_rustc_print(next.as_str()) {
                    saw_query_print = true;
                } else {
                    saw_non_query_print = true;
                }
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("--print=") {
            if is_query_only_rustc_print(val) {
                saw_query_print = true;
            } else {
                saw_non_query_print = true;
            }
        } else if arg == "--emit" || arg == "-o" || arg == "--out-dir" {
            saw_emit_flag = true;
            if i + 1 < expanded_args.len() {
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if arg.starts_with("--emit=")
            || arg.starts_with("--out-dir=")
            || (arg.starts_with("-o") && arg.len() > 2)
        {
            saw_emit_flag = true;
        } else if arg == "--target" {
            if let Some(next) = expanded_args.get(i + 1) {
                target = Some(next.clone());
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(val.to_string());
        } else if arg == "--crate-type" {
            if let Some(next) = expanded_args.get(i + 1) {
                for t in next.split(',') {
                    if !t.is_empty() {
                        crate_types.push(t.to_string());
                    }
                }
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("--crate-type=") {
            for t in val.split(',') {
                if !t.is_empty() {
                    crate_types.push(t.to_string());
                }
            }
        } else if arg == "-C" || arg == "--codegen" {
            if let Some(next) = expanded_args.get(i + 1) {
                apply_codegen(next.as_str());
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(opt) = arg.strip_prefix("-C") {
            apply_codegen(opt);
        } else if let Some(opt) = arg.strip_prefix("--codegen=") {
            apply_codegen(opt);
        } else if arg == "-Z" {
            if let Some(next) = expanded_args.get(i + 1) {
                apply_z(next.as_str());
                i += 2;
                continue;
            }
            apply_z("");
        } else if let Some(opt) = arg.strip_prefix("-Z") {
            apply_z(opt);
        } else if arg == "-O" {
            apply_codegen("opt-level=2");
        } else if arg == "-g" {
            apply_codegen("debuginfo=2");
        } else if arg == "--remap-path-prefix" {
            if let Some(next) = expanded_args.get(i + 1) {
                remap_path_prefixes.push(next.clone());
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("--remap-path-prefix=") {
            remap_path_prefixes.push(val.to_string());
        } else if rustc_flag_takes_separate_value(arg) {
            if i + 1 < expanded_args.len() {
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if !arg.starts_with('-') {
            saw_source_input = true;
        }

        i += 1;
    }

    if !parse_errors.is_empty() {
        return ValidationReport {
            outcome: ValidationOutcome::Passed,
            compiler_kind: CompilerKind::Rustc,
            target,
            safety_profile: config.profile,
            effective_profile: config.profile.as_str(),
            validated_flags: Vec::new(),
            active_opt_outs: Vec::new(),
            warnings: Vec::new(),
            errors: parse_errors,
        };
    }

    let is_standalone_query = (saw_query_flag || saw_query_print)
        && !saw_non_query_print
        && !saw_emit_flag
        && !saw_source_input;
    let is_proc_macro = !crate_types.is_empty() && crate_types.iter().all(|t| t == "proc-macro");
    if is_standalone_query || is_proc_macro {
        return ValidationReport::bypassed(CompilerKind::Rustc, config.profile);
    }

    let Some(target_val) = target.as_deref() else {
        return ValidationReport::bypassed(CompilerKind::Rustc, config.profile);
    };

    if !is_safety_target(target_val) {
        return ValidationReport::bypassed(CompilerKind::Rustc, config.profile);
    }

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut validated_flags = Vec::new();
    let mut active_opt_outs = Vec::new();

    for z_flag in &disallowed_z_flags {
        errors.push(format!(
            "unqualified unstable flag '-Z {z_flag}' is disallowed for safety target '{target_val}'; only '-Z emit-stack-sizes' and '-Z stack-protector=basic|strong|all|none' are permitted (see qualification/SAFETY_MANUAL.md Section 2)"
        ));
    }

    if let Some(flag) = lto_flag.as_deref() {
        errors.push(format!(
            "LTO flag '{flag}' is disallowed for safety target '{target_val}'; Full LTO and ThinLTO are excluded from the v1 ASIL D qualified subset (see qualification/TOOL_CLASSIFICATION.md and UP-LLVM-003)"
        ));
    }
    if let Some(flag) = linker_plugin_lto_flag.as_deref() {
        errors.push(format!(
            "LTO flag '{flag}' is disallowed for safety target '{target_val}'; cross-language linker-plugin LTO is excluded from the v1 ASIL D qualified subset (see qualification/TOOL_CLASSIFICATION.md and UP-LLVM-003)"
        ));
    }

    let target_arch = {
        let norm = normalize_target_name(target_val);
        if norm.starts_with("tricore") {
            Some("tricore")
        } else if norm.starts_with("rh850") {
            Some("rh850")
        } else {
            None
        }
    };
    if let (Some(arch), Some(cpu)) = (target_arch, target_cpu.as_deref())
        && lookup_arch_cpu(arch, cpu).is_none()
    {
        errors.push(format!(
            "unsupported '-C target-cpu={cpu}' for safety target '{target_val}' (allowed: {})",
            allowed_arch_cpu_summary()
        ));
    }
    for feat_str in &target_features {
        if feature_enabled(feat_str, "simd") {
            let fxu_ok = matches!(target_arch, Some("rh850"))
                && target_cpu.as_deref() == Some("rh850g4mh-fxu");
            if !fxu_ok {
                errors.push(format!(
                    "'-C target-feature={feat_str}' enables '+simd' which is disallowed on safety target '{target_val}' without '-C target-cpu=rh850g4mh-fxu'"
                ));
            }
        }
    }

    match panic_strategy.as_deref() {
        Some("abort") => validated_flags.push("-C panic=abort".to_string()),
        Some(other) => errors.push(format!(
            "target '{target_val}' requires '-C panic=abort', got '-C panic={other}' (see qualification/SAFETY_MANUAL.md Section 2)"
        )),
        None => errors.push(format!(
            "target '{target_val}' requires explicit '-C panic=abort' (see qualification/SAFETY_MANUAL.md Section 2)"
        )),
    }

    let effective_opt = opt_level.as_deref().unwrap_or("0");
    if !matches!(effective_opt, "0" | "2" | "z") {
        errors.push(format!(
            "unverified '-C opt-level={effective_opt}' for target '{target_val}'; qualified levels are 0, 2, or z (see qualification/SAFETY_MANUAL.md Section 2)"
        ));
    } else {
        validated_flags.push(format!("-C opt-level={effective_opt}"));
    }

    let is_release = match config.profile {
        SafetyProfile::Release => true,
        SafetyProfile::Debug | SafetyProfile::Integration => false,
        SafetyProfile::Auto => matches!(effective_opt, "2" | "z"),
    };
    let effective_profile = match config.profile {
        SafetyProfile::Release => "release",
        SafetyProfile::Debug => "debug",
        SafetyProfile::Integration => "integration",
        SafetyProfile::Auto => {
            if is_release {
                "release"
            } else {
                "debug"
            }
        }
    };

    if config.allow_no_overflow_checks {
        active_opt_outs.push("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1".to_string());
    }

    if overflow_checks == Some(false) && !config.allow_no_overflow_checks {
        errors.push(format!(
            "'-C overflow-checks=no' is disallowed for safety target '{target_val}' without explicit opt-out (set RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1 for documented wrapping semantics)"
        ));
    } else if is_release
        && overflow_checks != Some(true)
        && debug_assertions != Some(true)
        && !config.allow_no_overflow_checks
    {
        errors.push(format!(
            "release build for safety target '{target_val}' disables overflow checks by default; pass '-C overflow-checks=yes' or set RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1 for documented wrapping semantics"
        ));
    } else if overflow_checks == Some(true) || debug_assertions == Some(true) {
        validated_flags.push("-C overflow-checks=yes".to_string());
    }

    let has_remap_path_prefix = !remap_path_prefixes.is_empty();
    if is_release {
        if !has_remap_path_prefix {
            errors.push(format!(
                "release build for safety target '{target_val}' requires '--remap-path-prefix=<src>=/src' for bit-identical reproducibility (set RUSTAUTO_SAFETY_PROFILE=debug for local dev builds)"
            ));
        }
        if !emit_stack_sizes {
            errors.push(format!(
                "release build for safety target '{target_val}' requires '-Z emit-stack-sizes' for static worst-case stack budgeting (set RUSTAUTO_SAFETY_PROFILE=debug for local dev builds)"
            ));
        }
    }
    for prefix in &remap_path_prefixes {
        validated_flags.push(format!("--remap-path-prefix={prefix}"));
    }
    if emit_stack_sizes {
        validated_flags.push("-Z emit-stack-sizes".to_string());
    }
    if let Some(mode) = stack_protector {
        validated_flags.push(format!("-Z stack-protector={mode}"));
    }

    if config.profile == SafetyProfile::Integration && !debuginfo_enabled {
        errors.push(format!(
            "integration build for safety target '{target_val}' requires DWARF debug info ('-g' or '-C debuginfo=2') for llvm-dwarfdump verification"
        ));
    } else if debuginfo_enabled {
        validated_flags.push("-C debuginfo=enabled".to_string());
    }

    if is_host_only_target(target_val) {
        warnings.push(format!(
            "KB-001 / KL-01: target '{target_val}' is host-verified only (no physical RH850 silicon qualification claimed; see qualification/QUALIFICATION_REPORT.md and qualification/SAFETY_MANUAL.md Section 8)"
        ));
        if config.ack_host_only_target {
            active_opt_outs.push("RUSTAUTO_ACK_HOST_ONLY_TARGET=1".to_string());
        } else if config.profile == SafetyProfile::Release {
            errors.push(format!(
                "KB-001 / KL-01: release profile build for host-only target '{target_val}' requires explicit acknowledgment (set RUSTAUTO_ACK_HOST_ONLY_TARGET=1; no physical RH850 silicon qualification is claimed)"
            ));
        }
    }

    active_opt_outs.sort();

    ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind: CompilerKind::Rustc,
        target: Some(target_val.to_string()),
        safety_profile: config.profile,
        effective_profile,
        validated_flags,
        active_opt_outs,
        warnings,
        errors,
    }
}

pub(super) fn is_cmake_probe_path(arg: &str) -> bool {
    if arg.starts_with('-') {
        return false;
    }
    if !matches!(classify_source_ext(arg), Some("c" | "cxx")) {
        return false;
    }
    let segments: Vec<&str> = arg
        .split(['/', '\\'])
        .filter(|seg| !seg.is_empty())
        .collect();
    let Some(&file_name) = segments.last() else {
        return false;
    };
    let dir_segments = &segments[..segments.len().saturating_sub(1)];

    if matches!(
        file_name,
        "CMakeCCompilerId.c"
            | "CMakeCXXCompilerId.cpp"
            | "CMakeCXXCompilerId.cxx"
            | "testCCompiler.c"
            | "testCXXCompiler.cxx"
    ) {
        return true;
    }

    dir_segments
        .iter()
        .any(|seg| matches!(*seg, "CMakeTmp" | "CMakeScratch"))
}

pub(super) fn clang_flag_takes_separate_value(arg: &str) -> bool {
    matches!(
        arg,
        "-o" | "-I"
            | "-F"
            | "-isystem"
            | "-isystem-after"
            | "-iquote"
            | "-idirafter"
            | "-iprefix"
            | "-iwithprefix"
            | "-iwithprefixbefore"
            | "-iwithsysroot"
            | "-iframework"
            | "-iframeworkwithsysroot"
            | "-ivfsoverlay"
            | "-include"
            | "--include"
            | "-include-pch"
            | "-include-pth"
            | "-imacros"
            | "-D"
            | "-U"
            | "-L"
            | "-l"
            | "-MF"
            | "-MT"
            | "-MQ"
            | "-MJ"
            | "-dependency-file"
            | "-serialize-diagnostics"
            | "--param"
            | "-target-cpu"
            | "-working-directory"
            | "-resource-dir"
            | "-T"
            | "-B"
            | "-u"
            | "-z"
            | "-isysroot"
            | "--sysroot"
            | "-Xclang"
            | "-Xlinker"
            | "-Xpreprocessor"
            | "-Xassembler"
            | "-mllvm"
            | "-arch"
    )
}

pub(super) fn classify_source_ext(arg: &str) -> Option<&'static str> {
    let lower = arg.to_ascii_lowercase();
    if lower.ends_with(".cpp")
        || lower.ends_with(".cxx")
        || lower.ends_with(".cc")
        || lower.ends_with(".c++")
    {
        Some("cxx")
    } else if lower.ends_with(".c") {
        Some("c")
    } else if lower.ends_with(".s") {
        Some("asm")
    } else {
        None
    }
}

pub(super) fn parse_explicit_lang(val: &str) -> Option<String> {
    let lower = val.to_ascii_lowercase();
    if lower == "none" { None } else { Some(lower) }
}

pub(super) fn classify_explicit_lang(lang: &str) -> Option<&'static str> {
    match lang {
        "c++" | "c++-header" | "c++-cpp-output" => Some("cxx"),
        "c" | "c-header" | "cpp-output" => Some("c"),
        "assembler" | "assembler-with-cpp" => Some("asm"),
        _ => None,
    }
}

pub fn validate_clang_args_detailed<S: AsRef<str>>(
    compiler_kind: CompilerKind,
    args: &[S],
    config: &SafetyCheckConfig,
) -> ValidationReport {
    let expanded_args = match expand_clang_args(args) {
        Ok(v) => v,
        Err(err) => {
            return ValidationReport {
                outcome: ValidationOutcome::Passed,
                compiler_kind,
                target: None,
                safety_profile: config.profile,
                effective_profile: config.profile.as_str(),
                validated_flags: Vec::new(),
                active_opt_outs: Vec::new(),
                warnings: Vec::new(),
                errors: vec![err],
            };
        }
    };

    let mut target: Option<String> = None;
    let mut opt_level: Option<String> = None;
    let mut no_exceptions: Option<bool> = None;
    let mut no_rtti: Option<bool> = None;
    let mut stack_size_section = false;
    let mut stack_protector: Option<&'static str> = None;
    let mut lto_flag: Option<String> = None;
    let mut fast_math = false;
    let mut unsafe_math_optimizations = false;
    let mut finite_math_only = false;
    let mut reciprocal_math = false;
    let mut fp_contract_fast: Option<String> = None;
    let mut file_prefix_maps: Vec<String> = Vec::new();
    let mut debuginfo_enabled = false;
    let mut has_compile_flag = false;
    let mut has_c_source = false;
    let mut has_cxx_source = false;
    let mut has_asm_source = false;
    let mut saw_cmake_probe_source = false;
    let mut saw_non_probe_source = false;
    let mut active_lang: Option<String> = None;

    let mut record_positional_source = |arg: &str, current_lang: Option<&str>| {
        let effective_lang = match current_lang {
            Some(lang) => classify_explicit_lang(lang),
            None => match classify_source_ext(arg) {
                Some("c") if compiler_kind == CompilerKind::ClangCxx => Some("cxx"),
                other => other,
            },
        };
        match effective_lang {
            Some("cxx") => {
                has_cxx_source = true;
                if is_cmake_probe_path(arg) {
                    saw_cmake_probe_source = true;
                } else {
                    saw_non_probe_source = true;
                }
            }
            Some("c") => {
                has_c_source = true;
                if is_cmake_probe_path(arg) {
                    saw_cmake_probe_source = true;
                } else {
                    saw_non_probe_source = true;
                }
            }
            Some("asm") => has_asm_source = true,
            _ => {}
        }
    };

    let mut saw_query_flag = false;
    let mut parse_errors: Vec<String> = Vec::new();

    let mut i = 0;
    while i < expanded_args.len() {
        let arg = expanded_args[i].as_str();

        if arg == "--" {
            for positional in &expanded_args[i + 1..] {
                record_positional_source(positional.as_str(), active_lang.as_deref());
            }
            break;
        }

        if matches!(
            arg,
            "--version" | "-V" | "-###" | "-h" | "--help" | "-dumpmachine" | "-dumpversion" | "-E"
        ) || arg.starts_with("-print-")
            || arg.starts_with("--print-")
        {
            saw_query_flag = true;
        } else if arg == "--target" || arg == "-target" {
            if let Some(next) = expanded_args.get(i + 1) {
                target = Some(next.clone());
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(val.to_string());
        } else if arg == "-x" {
            if let Some(next) = expanded_args.get(i + 1) {
                active_lang = parse_explicit_lang(next);
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if let Some(val) = arg.strip_prefix("-x") {
            active_lang = parse_explicit_lang(val);
        } else if arg == "-c" || arg == "-S" {
            has_compile_flag = true;
        } else if arg == "-O" || (arg.starts_with("-O") && arg.len() >= 3 && !arg.starts_with("-o"))
        {
            opt_level = Some(arg.to_string());
        } else if arg == "-fno-exceptions" {
            no_exceptions = Some(true);
        } else if arg == "-fexceptions" {
            no_exceptions = Some(false);
        } else if arg == "-fno-rtti" {
            no_rtti = Some(true);
        } else if arg == "-frtti" {
            no_rtti = Some(false);
        } else if arg == "-fstack-size-section" {
            stack_size_section = true;
        } else if arg == "-fno-stack-size-section" {
            stack_size_section = false;
        } else if arg == "-fstack-protector" {
            stack_protector = Some("-fstack-protector");
        } else if arg == "-fstack-protector-strong" {
            stack_protector = Some("-fstack-protector-strong");
        } else if arg == "-fstack-protector-all" {
            stack_protector = Some("-fstack-protector-all");
        } else if arg == "-fno-stack-protector" {
            stack_protector = None;
        } else if arg == "-flto" || arg.starts_with("-flto=") {
            lto_flag = Some(arg.to_string());
        } else if arg == "-fno-lto" {
            lto_flag = None;
        } else if arg == "-ffast-math" {
            fast_math = true;
        } else if arg == "-fno-fast-math" {
            fast_math = false;
            unsafe_math_optimizations = false;
            finite_math_only = false;
            reciprocal_math = false;
            fp_contract_fast = None;
        } else if arg == "-funsafe-math-optimizations" {
            unsafe_math_optimizations = true;
        } else if arg == "-fno-unsafe-math-optimizations" {
            unsafe_math_optimizations = false;
        } else if arg == "-ffinite-math-only" {
            finite_math_only = true;
        } else if arg == "-fno-finite-math-only" {
            finite_math_only = false;
        } else if arg == "-freciprocal-math" {
            reciprocal_math = true;
        } else if arg == "-fno-reciprocal-math" {
            reciprocal_math = false;
        } else if arg == "-ffp-contract=fast" || arg == "-ffp-contract=fast-honor-pragmas" {
            fp_contract_fast = Some(arg.to_string());
        } else if arg == "-ffp-contract=off" || arg == "-ffp-contract=on" {
            fp_contract_fast = None;
        } else if let Some(val) = arg.strip_prefix("-ffile-prefix-map=") {
            if !val.is_empty() {
                file_prefix_maps.push(arg.to_string());
            }
        } else if arg == "-g0" {
            debuginfo_enabled = false;
        } else if arg == "-g"
            || arg.starts_with("-gdwarf")
            || matches!(arg, "-g1" | "-g2" | "-g3" | "-ggdb")
        {
            debuginfo_enabled = true;
        } else if clang_flag_takes_separate_value(arg) {
            if i + 1 < expanded_args.len() {
                i += 2;
                continue;
            }
            parse_errors.push(format!("option '{arg}' is missing its required value"));
        } else if arg == "-" || !arg.starts_with('-') {
            record_positional_source(arg, active_lang.as_deref());
        }

        i += 1;
    }

    if !parse_errors.is_empty() {
        return ValidationReport {
            outcome: ValidationOutcome::Passed,
            compiler_kind,
            target,
            safety_profile: config.profile,
            effective_profile: config.profile.as_str(),
            validated_flags: Vec::new(),
            active_opt_outs: Vec::new(),
            warnings: Vec::new(),
            errors: parse_errors,
        };
    }

    if saw_query_flag || (saw_cmake_probe_source && !saw_non_probe_source) {
        return ValidationReport::bypassed(compiler_kind, config.profile);
    }

    let Some(target_val) = target.as_deref() else {
        return ValidationReport::bypassed(compiler_kind, config.profile);
    };

    if !is_clang_safety_target(target_val) {
        return ValidationReport::bypassed(compiler_kind, config.profile);
    }

    // Bypass pure link-only invocations and pure assembly compilations.
    if has_asm_source && !has_c_source && !has_cxx_source {
        return ValidationReport::bypassed(compiler_kind, config.profile);
    }
    if !has_compile_flag && !has_c_source && !has_cxx_source {
        return ValidationReport::bypassed(compiler_kind, config.profile);
    }

    let is_cxx = has_cxx_source || (compiler_kind == CompilerKind::ClangCxx && !has_c_source);

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut validated_flags = Vec::new();
    let mut active_opt_outs = Vec::new();

    let effective_opt = opt_level.as_deref().unwrap_or("-O0");
    if !matches!(effective_opt, "-O0" | "-O2" | "-Oz") {
        errors.push(format!(
            "unqualified optimization level '{effective_opt}' for target '{target_val}'; qualified levels are -O0, -O2, or -Oz (see qualification/SAFETY_MANUAL.md Section 2)"
        ));
    } else {
        validated_flags.push(effective_opt.to_string());
    }

    if let Some(flag) = lto_flag.as_deref() {
        errors.push(format!(
            "LTO flag '{flag}' is disallowed for safety target '{target_val}'; Full LTO and ThinLTO are excluded from the v1 ASIL D qualified subset (see qualification/TOOL_CLASSIFICATION.md and UP-LLVM-003)"
        ));
    }

    let mut active_fast_math_flags: Vec<&str> = Vec::new();
    if fast_math {
        active_fast_math_flags.push("-ffast-math");
    }
    if unsafe_math_optimizations {
        active_fast_math_flags.push("-funsafe-math-optimizations");
    }
    if finite_math_only {
        active_fast_math_flags.push("-ffinite-math-only");
    }
    if reciprocal_math {
        active_fast_math_flags.push("-freciprocal-math");
    }
    if let Some(flag) = fp_contract_fast.as_deref() {
        active_fast_math_flags.push(flag);
    }
    for flag in active_fast_math_flags {
        errors.push(format!(
            "fast-math flag '{flag}' is disallowed for safety target '{target_val}'; strict IEEE-754 floating-point semantics are required (see qualification/SAFETY_MANUAL.md Section 3)"
        ));
    }

    let is_release = match config.profile {
        SafetyProfile::Release => true,
        SafetyProfile::Debug | SafetyProfile::Integration => false,
        SafetyProfile::Auto => matches!(effective_opt, "-O2" | "-Oz"),
    };
    let effective_profile = match config.profile {
        SafetyProfile::Release => "release",
        SafetyProfile::Debug => "debug",
        SafetyProfile::Integration => "integration",
        SafetyProfile::Auto => {
            if is_release {
                "release"
            } else {
                "debug"
            }
        }
    };

    if is_cxx {
        if no_exceptions != Some(true) {
            errors.push(format!(
                "C++ safety build for target '{target_val}' requires '-fno-exceptions' for deterministic worst-case latency (see qualification/SAFETY_MANUAL.md Section 7)"
            ));
        } else {
            validated_flags.push("-fno-exceptions".to_string());
        }
        if no_rtti != Some(true) {
            errors.push(format!(
                "C++ safety build for target '{target_val}' requires '-fno-rtti' (see qualification/SAFETY_MANUAL.md Section 7)"
            ));
        } else {
            validated_flags.push("-fno-rtti".to_string());
        }
    }

    if is_release {
        if !stack_size_section {
            errors.push(format!(
                "release C/C++ build for target '{target_val}' requires '-fstack-size-section' for static worst-case stack budgeting (set RUSTAUTO_SAFETY_PROFILE=debug for local dev builds)"
            ));
        }
        if file_prefix_maps.is_empty() {
            errors.push(format!(
                "release C/C++ build for target '{target_val}' requires '-ffile-prefix-map=<src>=/src' for bit-identical reproducibility (set RUSTAUTO_SAFETY_PROFILE=debug for local dev builds)"
            ));
        }
    }
    if stack_size_section {
        validated_flags.push("-fstack-size-section".to_string());
    }
    if let Some(ssp_flag) = stack_protector {
        validated_flags.push(ssp_flag.to_string());
    }
    for fpm in &file_prefix_maps {
        validated_flags.push(fpm.clone());
    }

    if config.profile == SafetyProfile::Integration && !debuginfo_enabled {
        errors.push(format!(
            "integration C/C++ build for target '{target_val}' requires DWARF debug info ('-g') for llvm-dwarfdump verification"
        ));
    } else if debuginfo_enabled {
        validated_flags.push("-g".to_string());
    }

    if is_host_only_target(target_val) {
        warnings.push(format!(
            "KB-001 / KL-01: target '{target_val}' is host-verified only (no physical RH850 silicon qualification claimed; see qualification/QUALIFICATION_REPORT.md and qualification/SAFETY_MANUAL.md Section 8)"
        ));
        if config.ack_host_only_target {
            active_opt_outs.push("RUSTAUTO_ACK_HOST_ONLY_TARGET=1".to_string());
        } else if config.profile == SafetyProfile::Release {
            errors.push(format!(
                "KB-001 / KL-01: release profile build for host-only target '{target_val}' requires explicit acknowledgment (set RUSTAUTO_ACK_HOST_ONLY_TARGET=1; no physical RH850 silicon qualification is claimed)"
            ));
        }
    }

    active_opt_outs.sort();

    ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind,
        target: Some(target_val.to_string()),
        safety_profile: config.profile,
        effective_profile,
        validated_flags,
        active_opt_outs,
        warnings,
        errors,
    }
}
