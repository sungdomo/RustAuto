pub mod catalog;
pub mod cli;
pub mod json;

use catalog::{allowed_arch_cpu_summary, lookup_arch_cpu, lookup_target};
use json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Architecture {
    TriCore,
    Rh850,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuProfile {
    Tc162,
    Tc18,
    G3m,
    G4mh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorToolchain {
    InfineonTaskingAds,
    RenesasCcRh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationProfile {
    SafetyNoStd,
    StdUnwind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidationOptions {
    pub profile: ValidationProfile,
    pub allow_fxu_simd: bool,
}

impl ValidationOptions {
    pub const fn safety_nostd() -> Self {
        Self {
            profile: ValidationProfile::SafetyNoStd,
            allow_fxu_simd: false,
        }
    }

    pub const fn std_unwind() -> Self {
        Self {
            profile: ValidationProfile::StdUnwind,
            allow_fxu_simd: false,
        }
    }

    pub const fn for_profile(profile: ValidationProfile) -> Self {
        Self {
            profile,
            allow_fxu_simd: false,
        }
    }

    pub const fn with_fxu_simd(mut self, allow: bool) -> Self {
        self.allow_fxu_simd = allow;
        self
    }
}

impl Default for ValidationOptions {
    fn default() -> Self {
        Self::safety_nostd()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldViolation {
    pub field: String,
    pub expected: String,
    pub actual: String,
    pub message: String,
}

impl fmt::Display for FieldViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "field '{}': {} (expected: {}, actual: {})",
            self.field, self.message, self.expected, self.actual
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSpecError {
    Io { path: String, message: String },
    JsonParse { message: String },
    InvalidRoot { expected: String, actual: String },
    Validation { violations: Vec<FieldViolation> },
}

impl TargetSpecError {
    pub fn violations(&self) -> &[FieldViolation] {
        match self {
            TargetSpecError::Validation { violations } => violations.as_slice(),
            _ => &[],
        }
    }
}

impl fmt::Display for TargetSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TargetSpecError::Io { path, message } => {
                write!(f, "failed to read target spec {path}: {message}")
            }
            TargetSpecError::JsonParse { message } => {
                write!(f, "failed to parse target spec JSON: {message}")
            }
            TargetSpecError::InvalidRoot { expected, actual } => {
                write!(
                    f,
                    "invalid target spec root: expected {expected}, got {actual}"
                )
            }
            TargetSpecError::Validation { violations } => {
                writeln!(
                    f,
                    "target spec validation failed with {} violation(s):",
                    violations.len()
                )?;
                for v in violations {
                    writeln!(f, "  - {v}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for TargetSpecError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSpec {
    pub llvm_target: String,
    pub arch: Architecture,
    pub cpu: String,
    pub cpu_profile: CpuProfile,
    pub vendor_toolchain: VendorToolchain,
    pub data_layout: String,
    pub features: String,
    pub os: String,
    pub panic_strategy: String,
    pub max_atomic_width: i64,
}

pub fn load_and_validate_spec(path: &Path) -> Result<TargetSpec, TargetSpecError> {
    load_and_validate_spec_with_options(path, ValidationOptions::safety_nostd())
}

pub fn load_and_validate_spec_with_options(
    path: &Path,
    options: ValidationOptions,
) -> Result<TargetSpec, TargetSpecError> {
    let raw = fs::read_to_string(path).map_err(|e| TargetSpecError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    validate_spec_str_with_options(&raw, options)
}

pub fn validate_spec_str(raw: &str) -> Result<TargetSpec, TargetSpecError> {
    validate_spec_str_with_options(raw, ValidationOptions::safety_nostd())
}

pub fn validate_spec_str_with_options(
    raw: &str,
    options: ValidationOptions,
) -> Result<TargetSpec, TargetSpecError> {
    let parsed = parse_json(raw).map_err(|message| TargetSpecError::JsonParse { message })?;
    let Some(obj) = parsed.as_object() else {
        return Err(TargetSpecError::InvalidRoot {
            expected: "JSON object".to_string(),
            actual: parsed.type_name().to_string(),
        });
    };

    let mut violations = Vec::new();

    let llvm_target = require_non_empty_str(obj, "llvm-target", &mut violations);
    let arch_str = require_non_empty_str(obj, "arch", &mut violations);
    let cpu = require_non_empty_str(obj, "cpu", &mut violations);
    let data_layout = require_non_empty_str(obj, "data-layout", &mut violations);
    let features = require_str(obj, "features", &mut violations);

    if let Some(endian) = require_str(obj, "target-endian", &mut violations)
        && endian != "little"
    {
        violations.push(FieldViolation {
            field: "target-endian".to_string(),
            expected: "little".to_string(),
            actual: endian.to_string(),
            message: "target-endian must be 'little'".to_string(),
        });
    }

    if let Some(ptr_width) = require_str(obj, "target-pointer-width", &mut violations)
        && ptr_width != "32"
    {
        violations.push(FieldViolation {
            field: "target-pointer-width".to_string(),
            expected: "32".to_string(),
            actual: ptr_width.to_string(),
            message: "target-pointer-width must be '32'".to_string(),
        });
    }

    let os = require_str(obj, "os", &mut violations);
    match options.profile {
        ValidationProfile::SafetyNoStd => {
            if let Some(os_val) = os
                && os_val != "none"
            {
                violations.push(FieldViolation {
                    field: "os".to_string(),
                    expected: "none".to_string(),
                    actual: os_val.to_string(),
                    message: "SafetyNoStd profile requires os == 'none'".to_string(),
                });
            }
        }
        ValidationProfile::StdUnwind => {
            if let Some(os_val) = os
                && os_val != "rustauto"
            {
                violations.push(FieldViolation {
                    field: "os".to_string(),
                    expected: "rustauto".to_string(),
                    actual: os_val.to_string(),
                    message: "StdUnwind profile requires os == 'rustauto'".to_string(),
                });
            }
        }
    }

    let panic_strategy = require_str(obj, "panic-strategy", &mut violations);
    match options.profile {
        ValidationProfile::SafetyNoStd => {
            if let Some(ps) = panic_strategy
                && ps != "abort"
            {
                violations.push(FieldViolation {
                    field: "panic-strategy".to_string(),
                    expected: "abort".to_string(),
                    actual: ps.to_string(),
                    message: "SafetyNoStd profile requires panic-strategy == 'abort'".to_string(),
                });
            }
        }
        ValidationProfile::StdUnwind => {
            if let Some(ps) = panic_strategy
                && ps != "unwind"
                && ps != "abort"
            {
                violations.push(FieldViolation {
                    field: "panic-strategy".to_string(),
                    expected: "unwind | abort".to_string(),
                    actual: ps.to_string(),
                    message: "StdUnwind profile permits panic-strategy 'unwind' or 'abort'"
                        .to_string(),
                });
            }
        }
    }

    if let Some(reloc_model) = require_str(obj, "relocation-model", &mut violations)
        && reloc_model != "static"
    {
        violations.push(FieldViolation {
            field: "relocation-model".to_string(),
            expected: "static".to_string(),
            actual: reloc_model.to_string(),
            message: "relocation-model must be 'static'".to_string(),
        });
    }

    let max_atomic_width = match obj.get("max-atomic-width") {
        Some(JsonValue::Number(n)) => {
            if *n != 32 {
                violations.push(FieldViolation {
                    field: "max-atomic-width".to_string(),
                    expected: "32".to_string(),
                    actual: n.to_string(),
                    message: "max-atomic-width must be 32".to_string(),
                });
            }
            Some(*n)
        }
        Some(other) => {
            violations.push(FieldViolation {
                field: "max-atomic-width".to_string(),
                expected: "integer 32".to_string(),
                actual: other.type_name().to_string(),
                message: "max-atomic-width must be an integer".to_string(),
            });
            None
        }
        None => {
            violations.push(FieldViolation {
                field: "max-atomic-width".to_string(),
                expected: "32".to_string(),
                actual: "<missing>".to_string(),
                message: "missing required integer field 'max-atomic-width'".to_string(),
            });
            None
        }
    };

    let resolved_arch_cpu = match (arch_str, cpu) {
        (Some(a), Some(c)) => match lookup_arch_cpu(a, c) {
            Some(found) => Some(found),
            None => {
                violations.push(FieldViolation {
                    field: "arch/cpu".to_string(),
                    expected: allowed_arch_cpu_summary(),
                    actual: format!("{a}/{c}"),
                    message: "unsupported arch/cpu combination".to_string(),
                });
                None
            }
        },
        _ => None,
    };

    if let Some(feat_str) = features
        && options.profile == ValidationProfile::SafetyNoStd
        && feature_enabled(feat_str, "simd")
    {
        let fxu_allowed = match (arch_str, cpu) {
            (Some("rh850"), Some("rh850g4mh-fxu")) => true,
            (Some("rh850"), Some("rh850g4mh")) => options.allow_fxu_simd,
            _ => false,
        };
        if !fxu_allowed {
            violations.push(FieldViolation {
                    field: "features".to_string(),
                    expected: "omit '+simd' under SafetyNoStd unless cpu == 'rh850g4mh-fxu' or allow_fxu_simd is enabled".to_string(),
                    actual: feat_str.to_string(),
                    message: "'+simd' is opt-in under SafetyNoStd because only FXU-equipped RH850/U2x cores (PE0/PE2) implement FXU".to_string(),
                });
        }
    }

    if !violations.is_empty() {
        return Err(TargetSpecError::Validation { violations });
    }

    let (arch, cpu_profile, vendor_toolchain) = resolved_arch_cpu.unwrap();
    Ok(TargetSpec {
        llvm_target: llvm_target.unwrap().to_string(),
        arch,
        cpu: cpu.unwrap().to_string(),
        cpu_profile,
        vendor_toolchain,
        data_layout: data_layout.unwrap().to_string(),
        features: features.unwrap().to_string(),
        os: os.unwrap().to_string(),
        panic_strategy: panic_strategy.unwrap().to_string(),
        max_atomic_width: max_atomic_width.unwrap(),
    })
}

fn feature_enabled(features: &str, name: &str) -> bool {
    let mut enabled = false;
    let plus = format!("+{name}");
    let minus = format!("-{name}");
    for token in features.split(',').map(str::trim) {
        if token == plus {
            enabled = true;
        } else if token == minus {
            enabled = false;
        }
    }
    enabled
}

fn require_str<'a>(
    obj: &'a BTreeMap<String, JsonValue>,
    key: &str,
    violations: &mut Vec<FieldViolation>,
) -> Option<&'a str> {
    match obj.get(key) {
        Some(JsonValue::String(s)) => Some(s.as_str()),
        Some(other) => {
            violations.push(FieldViolation {
                field: key.to_string(),
                expected: "string".to_string(),
                actual: other.type_name().to_string(),
                message: format!("field '{key}' must be a string"),
            });
            None
        }
        None => {
            violations.push(FieldViolation {
                field: key.to_string(),
                expected: "string".to_string(),
                actual: "<missing>".to_string(),
                message: format!("missing required string field '{key}'"),
            });
            None
        }
    }
}

fn require_non_empty_str<'a>(
    obj: &'a BTreeMap<String, JsonValue>,
    key: &str,
    violations: &mut Vec<FieldViolation>,
) -> Option<&'a str> {
    let val = require_str(obj, key, violations)?;
    if val.is_empty() {
        violations.push(FieldViolation {
            field: key.to_string(),
            expected: "non-empty string".to_string(),
            actual: "\"\"".to_string(),
            message: format!("field '{key}' must not be empty"),
        });
        None
    } else {
        Some(val)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchTargetSpec {
    pub target_triple: String,
    pub llvm_target: String,
    pub data_layout: String,
    pub cpu: String,
    pub features: String,
    pub max_atomic_width: i64,
    pub panic_strategy: String,
    pub relocation_model: String,
}

pub fn normalize_features(features: &str) -> BTreeSet<String> {
    features
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn extract_quoted_str(line: &str) -> Option<String> {
    let start = line.find('"')? + 1;
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_some_i64(line: &str) -> Option<i64> {
    let start = line.find("Some(")? + "Some(".len();
    let rest = &line[start..];
    let end = rest.find(')')?;
    rest[..end].trim().parse::<i64>().ok()
}

pub fn parse_patch_target_specs(patch: &str) -> Result<BTreeMap<String, PatchTargetSpec>, String> {
    const PREFIX: &str = "diff --git a/compiler/rustc_target/src/spec/targets/";
    const SUFFIX: &str = ".rs";

    let mut specs = BTreeMap::new();
    let mut current_triple: Option<String> = None;
    let mut llvm_target: Option<String> = None;
    let mut data_layout: Option<String> = None;
    let mut cpu: Option<String> = None;
    let mut features: Option<String> = None;
    let mut max_atomic_width: Option<i64> = None;
    let mut panic_strategy: Option<String> = None;
    let mut relocation_model: Option<String> = None;

    let flush = |current_triple: &mut Option<String>,
                 llvm_target: &mut Option<String>,
                 data_layout: &mut Option<String>,
                 cpu: &mut Option<String>,
                 features: &mut Option<String>,
                 max_atomic_width: &mut Option<i64>,
                 panic_strategy: &mut Option<String>,
                 relocation_model: &mut Option<String>,
                 specs: &mut BTreeMap<String, PatchTargetSpec>|
     -> Result<(), String> {
        let Some(triple) = current_triple.take() else {
            return Ok(());
        };
        let spec = PatchTargetSpec {
            target_triple: triple.clone(),
            llvm_target: llvm_target
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing llvm_target"))?,
            data_layout: data_layout
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing data_layout"))?,
            cpu: cpu
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing cpu"))?,
            features: features
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing features"))?,
            max_atomic_width: max_atomic_width
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing max_atomic_width"))?,
            panic_strategy: panic_strategy
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing panic_strategy"))?,
            relocation_model: relocation_model
                .take()
                .ok_or_else(|| format!("patch target '{triple}' missing relocation_model"))?,
        };
        specs.insert(triple, spec);
        Ok(())
    };

    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            flush(
                &mut current_triple,
                &mut llvm_target,
                &mut data_layout,
                &mut cpu,
                &mut features,
                &mut max_atomic_width,
                &mut panic_strategy,
                &mut relocation_model,
                &mut specs,
            )?;

            if let Some(rest) = line.strip_prefix(PREFIX)
                && let Some(file_part) = rest.split_whitespace().next()
                && let Some(stem) = file_part.strip_suffix(SUFFIX)
                && (stem.ends_with("_unknown_none_eabi") || stem.ends_with("_unknown_none_ccrh"))
            {
                current_triple = Some(stem.replace('_', "-"));
            }
            continue;
        }

        if current_triple.is_none() {
            continue;
        }

        let Some(added) = line.strip_prefix('+') else {
            continue;
        };
        if added.starts_with("++") {
            continue;
        }
        let trimmed = added.trim();
        if trimmed.starts_with("llvm_target:") {
            llvm_target = extract_quoted_str(trimmed);
        } else if trimmed.starts_with("data_layout:") {
            data_layout = extract_quoted_str(trimmed);
        } else if trimmed.starts_with("cpu:") {
            cpu = extract_quoted_str(trimmed);
        } else if trimmed.starts_with("features:") {
            features = extract_quoted_str(trimmed);
        } else if trimmed.starts_with("max_atomic_width:") {
            max_atomic_width = extract_some_i64(trimmed);
        } else if let Some(rest) = trimmed.strip_prefix("panic_strategy:") {
            let val = rest.trim().trim_end_matches(',');
            if let Some(variant) = val.strip_prefix("PanicStrategy::") {
                panic_strategy = Some(variant.to_ascii_lowercase());
            }
        } else if let Some(rest) = trimmed.strip_prefix("relocation_model:") {
            let val = rest.trim().trim_end_matches(',');
            if let Some(variant) = val.strip_prefix("RelocModel::") {
                relocation_model = Some(variant.to_ascii_lowercase());
            }
        }
    }

    flush(
        &mut current_triple,
        &mut llvm_target,
        &mut data_layout,
        &mut cpu,
        &mut features,
        &mut max_atomic_width,
        &mut panic_strategy,
        &mut relocation_model,
        &mut specs,
    )?;

    if specs.is_empty() {
        return Err("no *-unknown-none-{eabi,ccrh} target specs found in patch".to_string());
    }

    Ok(specs)
}

pub fn check_spec_parity(
    target_name: &str,
    json_spec: &TargetSpec,
    patch_spec: &PatchTargetSpec,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();

    let json_feats = normalize_features(&json_spec.features);
    let patch_feats = normalize_features(&patch_spec.features);
    if json_feats != patch_feats {
        let missing: Vec<&str> = patch_feats
            .difference(&json_feats)
            .map(String::as_str)
            .collect();
        let extra: Vec<&str> = json_feats
            .difference(&patch_feats)
            .map(String::as_str)
            .collect();
        errors.push(format!(
            "{target_name}: features mismatch (json='{}', patch='{}', missing={:?}, extra={:?})",
            json_spec.features, patch_spec.features, missing, extra
        ));
    }

    if json_spec.cpu != patch_spec.cpu {
        errors.push(format!(
            "{target_name}: cpu mismatch (json='{}', patch='{}')",
            json_spec.cpu, patch_spec.cpu
        ));
    }

    if json_spec.data_layout != patch_spec.data_layout {
        errors.push(format!(
            "{target_name}: data-layout mismatch (json='{}', patch='{}')",
            json_spec.data_layout, patch_spec.data_layout
        ));
    }

    if json_spec.llvm_target != patch_spec.llvm_target {
        errors.push(format!(
            "{target_name}: llvm-target mismatch (json='{}', patch='{}')",
            json_spec.llvm_target, patch_spec.llvm_target
        ));
    }

    if json_spec.max_atomic_width != patch_spec.max_atomic_width {
        errors.push(format!(
            "{target_name}: max-atomic-width mismatch (json={}, patch={})",
            json_spec.max_atomic_width, patch_spec.max_atomic_width
        ));
    }

    if patch_spec.panic_strategy != "abort" {
        errors.push(format!(
            "{target_name}: patch panic_strategy must be 'abort', got '{}'",
            patch_spec.panic_strategy
        ));
    }

    if patch_spec.relocation_model != "static" {
        errors.push(format!(
            "{target_name}: patch relocation_model must be 'static', got '{}'",
            patch_spec.relocation_model
        ));
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn check_specs_against_patch(
    targets_dir: &Path,
    patch_path: &Path,
) -> Result<Vec<String>, Vec<String>> {
    let patch_raw = fs::read_to_string(patch_path).map_err(|e| {
        vec![format!(
            "failed to read rustc patch {}: {e}",
            patch_path.display()
        )]
    })?;
    let patch_specs = parse_patch_target_specs(&patch_raw).map_err(|e| vec![e])?;

    let entries = fs::read_dir(targets_dir).map_err(|e| {
        vec![format!(
            "failed to read targets directory {}: {e}",
            targets_dir.display()
        )]
    })?;

    let mut json_files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| vec![format!("failed to read directory entry: {e}")])?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            json_files.push(path);
        }
    }
    json_files.sort();

    if json_files.is_empty() {
        return Err(vec![format!(
            "no target *.json files found in {}",
            targets_dir.display()
        )]);
    }

    let mut errors = Vec::new();
    let mut checked = Vec::new();
    let mut seen_targets = BTreeSet::new();

    for path in &json_files {
        let Some(target_name) = path.file_stem().and_then(|s| s.to_str()) else {
            errors.push(format!("invalid target spec filename: {}", path.display()));
            continue;
        };
        seen_targets.insert(target_name.to_string());

        let json_spec = match load_and_validate_spec(path) {
            Ok(spec) => spec,
            Err(err) => {
                errors.push(format!("{target_name}: {err}"));
                continue;
            }
        };

        let Some(patch_spec) = patch_specs.get(target_name) else {
            errors.push(format!(
                "{target_name}: no matching built-in target definition found in {}",
                patch_path.display()
            ));
            continue;
        };

        if let Err(mut parity_errs) = check_spec_parity(target_name, &json_spec, patch_spec) {
            errors.append(&mut parity_errs);
        } else {
            checked.push(target_name.to_string());
        }
    }

    for patch_target in patch_specs.keys() {
        if !seen_targets.contains(patch_target) {
            errors.push(format!(
                "{patch_target}: present in {} but missing {}/{patch_target}.json",
                patch_path.display(),
                targets_dir.display()
            ));
        }
    }

    if errors.is_empty() {
        Ok(checked)
    } else {
        Err(errors)
    }
}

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
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SafetyCheckConfig {
    pub profile: SafetyProfile,
    pub allow_no_overflow_checks: bool,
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

        let allow_no_overflow_checks = match env::var("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS") {
            Ok(val) => matches!(
                val.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            ),
            Err(env::VarError::NotPresent) => false,
            Err(env::VarError::NotUnicode(_)) => {
                return Err("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS contains invalid UTF-8".to_string());
            }
        };

        Ok(Self {
            profile,
            allow_no_overflow_checks,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationOutcome {
    Bypassed,
    Passed,
}

const MAX_RESPONSE_FILE_DEPTH: usize = 8;
const MAX_RESPONSE_FILE_BYTES: u64 = 1024 * 1024;
const MAX_EXPANDED_ARGS: usize = 16_384;

pub fn is_safety_target(target: &str) -> bool {
    let normalized = if target.ends_with(".json") {
        Path::new(target)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(target)
    } else {
        target
    };
    if let Some(entry) = lookup_target(normalized) {
        return entry.validation_profile == ValidationProfile::SafetyNoStd;
    }
    normalized.ends_with("-unknown-none-eabi") || normalized.ends_with("-unknown-none-ccrh")
}

fn expand_response_file(
    path_str: &str,
    depth: usize,
    active_files: &mut Vec<PathBuf>,
    out: &mut Vec<String>,
) -> Result<(), String> {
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

fn expand_rustc_args<S: AsRef<str>>(args: &[S]) -> Result<Vec<String>, String> {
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

fn parse_rustc_bool(val: &str) -> Option<bool> {
    match val.to_ascii_lowercase().as_str() {
        "" | "yes" | "y" | "on" | "true" => Some(true),
        "no" | "n" | "off" | "false" => Some(false),
        _ => None,
    }
}

fn is_debuginfo_enabled(val: &str) -> bool {
    !matches!(val.to_ascii_lowercase().as_str(), "0" | "none")
}

pub fn validate_rustc_args<S: AsRef<str>>(
    args: &[S],
    config: &SafetyCheckConfig,
) -> Result<ValidationOutcome, Vec<String>> {
    let expanded_args = expand_rustc_args(args).map_err(|err| vec![err])?;

    let mut target: Option<String> = None;
    let mut is_proc_macro = false;
    let mut panic_strategy: Option<String> = None;
    let mut opt_level: Option<String> = None;
    let mut overflow_checks: Option<bool> = None;
    let mut debug_assertions: Option<bool> = None;
    let mut debuginfo_enabled = false;
    let mut has_remap_path_prefix = false;
    let mut emit_stack_sizes = false;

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
        }
    };

    let mut i = 0;
    while i < expanded_args.len() {
        let arg = expanded_args[i].as_str();

        if arg == "--" {
            break;
        }

        if matches!(
            arg,
            "-vV" | "-V" | "--version" | "-h" | "--help" | "--print" | "--explain"
        ) || arg.starts_with("--print=")
            || arg.starts_with("--explain=")
        {
            return Ok(ValidationOutcome::Bypassed);
        }

        if arg == "--target" {
            if let Some(next) = expanded_args.get(i + 1) {
                target = Some(next.clone());
                i += 2;
                continue;
            }
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(val.to_string());
        } else if arg == "--crate-type" {
            if let Some(next) = expanded_args.get(i + 1) {
                if next.split(',').any(|t| t == "proc-macro") {
                    is_proc_macro = true;
                }
                i += 2;
                continue;
            }
        } else if let Some(val) = arg.strip_prefix("--crate-type=") {
            if val.split(',').any(|t| t == "proc-macro") {
                is_proc_macro = true;
            }
        } else if arg == "-C" || arg == "--codegen" {
            if let Some(next) = expanded_args.get(i + 1) {
                apply_codegen(next.as_str());
                i += 2;
                continue;
            }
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
        } else if let Some(opt) = arg.strip_prefix("-Z") {
            apply_z(opt);
        } else if arg == "-O" {
            apply_codegen("opt-level=2");
        } else if arg == "-g" {
            apply_codegen("debuginfo=2");
        } else if arg == "--remap-path-prefix" {
            if expanded_args.get(i + 1).is_some() {
                has_remap_path_prefix = true;
                i += 2;
                continue;
            }
        } else if arg.starts_with("--remap-path-prefix=") {
            has_remap_path_prefix = true;
        }

        i += 1;
    }

    if is_proc_macro {
        return Ok(ValidationOutcome::Bypassed);
    }

    let Some(target_val) = target.as_deref() else {
        return Ok(ValidationOutcome::Bypassed);
    };

    if !is_safety_target(target_val) {
        return Ok(ValidationOutcome::Bypassed);
    }

    let mut errors = Vec::new();

    match panic_strategy.as_deref() {
        Some("abort") => {}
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
    }

    let is_release = match config.profile {
        SafetyProfile::Release => true,
        SafetyProfile::Debug | SafetyProfile::Integration => false,
        SafetyProfile::Auto => matches!(effective_opt, "2" | "z"),
    };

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
    }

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

    if config.profile == SafetyProfile::Integration && !debuginfo_enabled {
        errors.push(format!(
            "integration build for safety target '{target_val}' requires DWARF debug info ('-g' or '-C debuginfo=2') for llvm-dwarfdump verification"
        ));
    }

    if errors.is_empty() {
        Ok(ValidationOutcome::Passed)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{
        TARGET_CATALOG, check_repo_parity, check_rustc_patch_str, check_safety_manual_str,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestTempDir {
        path: PathBuf,
    }

    impl TestTempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "rustauto-targets-test-{}-{}-{id}",
                std::process::id(),
                label
            ));
            fs::create_dir_all(&path).expect("create test temp dir");
            Self { path }
        }

        fn write_bytes(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let file_path = self.path.join(name);
            fs::write(&file_path, bytes).expect("write temp file");
            file_path
        }

        fn write_str(&self, name: &str, content: &str) -> PathBuf {
            self.write_bytes(name, content.as_bytes())
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
    }

    fn repo_targets_dir() -> PathBuf {
        repo_root().join("targets")
    }

    fn repo_patch_path() -> PathBuf {
        repo_root()
            .join("patches")
            .join("rust-1.100-rustauto.patch")
    }

    #[test]
    fn validate_all_repository_target_specs() {
        let dir = repo_targets_dir();
        let expected = [
            (
                "tricore-tc162-unknown-none-eabi.json",
                Architecture::TriCore,
                CpuProfile::Tc162,
                "+tc162,+fpu",
            ),
            (
                "tricore-tc18-unknown-none-eabi.json",
                Architecture::TriCore,
                CpuProfile::Tc18,
                "+tc18,+fpu,+dfpu,+hv",
            ),
            (
                "rh850-g3m-unknown-none-eabi.json",
                Architecture::Rh850,
                CpuProfile::G3m,
                "+g3m,+fpu",
            ),
            (
                "rh850-g3m-unknown-none-ccrh.json",
                Architecture::Rh850,
                CpuProfile::G3m,
                "+g3m,+fpu",
            ),
            (
                "rh850-g4mh-unknown-none-eabi.json",
                Architecture::Rh850,
                CpuProfile::G4mh,
                "+g4mh,+fpu,+hv",
            ),
            (
                "rh850-g4mh-unknown-none-ccrh.json",
                Architecture::Rh850,
                CpuProfile::G4mh,
                "+g4mh,+fpu,+hv",
            ),
        ];

        for (file, exp_arch, exp_profile, exp_features) in expected {
            let spec = load_and_validate_spec(&dir.join(file))
                .unwrap_or_else(|e| panic!("failed to validate {file}: {e}"));
            assert_eq!(spec.arch, exp_arch);
            assert_eq!(spec.cpu_profile, exp_profile);
            assert_eq!(spec.features, exp_features);
            assert_eq!(spec.os, "none");
            assert_eq!(spec.panic_strategy, "abort");
            assert_eq!(spec.max_atomic_width, 32);
        }
    }

    #[test]
    fn validates_documented_cpus_and_fxu_opt_in() {
        let tc39x = r#"{
            "llvm-target": "tricore-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S64",
            "arch": "tricore",
            "cpu": "tc39x",
            "features": "+tc162,+fpu",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32,
            "note": "AURIX™ TC39x — 日本語テスト \u2713"
        }"#;
        let spec = validate_spec_str(tc39x).expect("tc39x must validate");
        assert_eq!(spec.cpu_profile, CpuProfile::Tc162);

        let tc4dx = r#"{
            "llvm-target": "tricore-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S64",
            "arch": "tricore",
            "cpu": "tc4dx",
            "features": "+tc18,+fpu,+dfpu,+hv",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let spec = validate_spec_str(tc4dx).expect("tc4dx must validate");
        assert_eq!(spec.cpu_profile, CpuProfile::Tc18);

        let fxu_cpu = r#"{
            "llvm-target": "rh850-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S32",
            "arch": "rh850",
            "cpu": "rh850g4mh-fxu",
            "features": "+g4mh,+fpu,+simd,+hv",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let spec = validate_spec_str(fxu_cpu).expect("rh850g4mh-fxu with +simd must validate");
        assert_eq!(spec.cpu_profile, CpuProfile::G4mh);

        let g4mh_simd = r#"{
            "llvm-target": "rh850-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S32",
            "arch": "rh850",
            "cpu": "rh850g4mh",
            "features": "+g4mh,+fpu,+simd,+hv",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let err = validate_spec_str(g4mh_simd).unwrap_err();
        assert_eq!(err.violations().len(), 1);
        assert_eq!(err.violations()[0].field, "features");

        let spec = validate_spec_str_with_options(
            g4mh_simd,
            ValidationOptions::safety_nostd().with_fxu_simd(true),
        )
        .expect("rh850g4mh with allow_fxu_simd opt-in must validate");
        assert_eq!(spec.cpu_profile, CpuProfile::G4mh);
    }

    #[test]
    fn validates_std_unwind_and_rejects_unwind_under_safety_nostd() {
        for target in TARGET_CATALOG.iter().filter(|t| t.os == "rustauto") {
            let rendered = target.render_json();
            let spec = validate_spec_str_with_options(&rendered, ValidationOptions::std_unwind())
                .unwrap_or_else(|e| panic!("{} should pass StdUnwind: {e}", target.triple));
            assert_eq!(spec.os, "rustauto");
            assert_eq!(spec.panic_strategy, "unwind");

            let err = validate_spec_str_with_options(&rendered, ValidationOptions::safety_nostd())
                .unwrap_err();
            let fields: Vec<&str> = err.violations().iter().map(|v| v.field.as_str()).collect();
            assert!(fields.contains(&"os"), "missing os violation: {err}");
            assert!(
                fields.contains(&"panic-strategy"),
                "missing panic-strategy violation: {err}"
            );
        }
    }

    #[test]
    fn rejects_unwind_panic_strategy() {
        let bad = r#"{
            "llvm-target": "tricore-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S64",
            "arch": "tricore",
            "cpu": "tc37x",
            "features": "+tc162",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "unwind",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let err = validate_spec_str(bad).unwrap_err();
        assert!(err.to_string().contains("abort"), "unexpected error: {err}");
    }

    #[test]
    fn rejects_big_endian_target() {
        let bad = r#"{
            "llvm-target": "rh850-unknown-none-eabi",
            "data-layout": "E-m:e-p:32:32-i64:32-n32-S32",
            "arch": "rh850",
            "cpu": "rh850g4mh",
            "features": "+g4mh",
            "target-endian": "big",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let err = validate_spec_str(bad).unwrap_err();
        assert!(
            err.to_string().contains("little"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn collects_all_violations_in_one_structured_report() {
        let bad = r#"{
            "llvm-target": "rh850-unknown-none-eabi",
            "data-layout": "E-m:e-p:32:32-i64:32-n32-S32",
            "arch": "rh850",
            "cpu": "rh850g4mh",
            "features": "+g4mh,+fpu,+simd,+hv",
            "target-endian": "big",
            "target-pointer-width": "64",
            "os": "linux",
            "panic-strategy": "unwind",
            "relocation-model": "pic",
            "max-atomic-width": 64
        }"#;
        let err = validate_spec_str(bad).unwrap_err();
        let fields: Vec<&str> = err.violations().iter().map(|v| v.field.as_str()).collect();
        for expected_field in [
            "target-endian",
            "target-pointer-width",
            "os",
            "panic-strategy",
            "relocation-model",
            "max-atomic-width",
            "features",
        ] {
            assert!(
                fields.contains(&expected_field),
                "expected violation for '{expected_field}', got: {fields:?}"
            );
        }
        assert_eq!(fields.len(), 7);
    }

    #[test]
    fn repo_parity_passes_and_detects_drift() {
        check_repo_parity(&repo_root()).unwrap_or_else(|errs| {
            panic!("repository target parity check failed:\n{errs:#?}");
        });

        let drifted_manual = "- `rh850-g4mh-unknown-none-eabi` (Renesas RH850/U2x / E2x, `-mcpu=rh850g4mh`, `+g4mh,+fpu,+simd,+hv`)\n";
        let mut manual_errors = Vec::new();
        check_safety_manual_str(drifted_manual, &mut manual_errors);
        assert!(
            manual_errors
                .iter()
                .any(|e| e.target == "rh850-g4mh-unknown-none-eabi"),
            "expected drift error for rh850-g4mh-unknown-none-eabi"
        );

        let mut patch_errors = Vec::new();
        check_rustc_patch_str("", &mut patch_errors);
        assert_eq!(patch_errors.len(), TARGET_CATALOG.len());
    }

    #[test]
    fn rejects_deeply_nested_spec_without_stack_overflow() {
        let deep = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
        let err = validate_spec_str(&deep).unwrap_err();
        assert!(
            err.to_string().contains(&json::MAX_JSON_DEPTH.to_string()),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn repository_specs_match_rustc_patch() {
        let checked = check_specs_against_patch(&repo_targets_dir(), &repo_patch_path())
            .unwrap_or_else(|errs| panic!("spec parity check failed:\n{}", errs.join("\n")));
        assert_eq!(checked.len(), 6);
        assert!(checked.contains(&"tricore-tc18-unknown-none-eabi".to_string()));
        assert!(checked.contains(&"rh850-g4mh-unknown-none-eabi".to_string()));
        assert!(checked.contains(&"rh850-g3m-unknown-none-ccrh".to_string()));
        assert!(checked.contains(&"rh850-g4mh-unknown-none-ccrh".to_string()));
    }

    #[test]
    fn detects_tc18_feature_drift_against_rustc_patch() {
        let patch_raw = fs::read_to_string(repo_patch_path()).expect("read rustc patch");
        let patch_specs = parse_patch_target_specs(&patch_raw).expect("parse patch specs");
        let tc18_patch = patch_specs
            .get("tricore-tc18-unknown-none-eabi")
            .expect("tc18 in patch");

        let drifted_json = r#"{
            "llvm-target": "tricore-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-n32-S64",
            "arch": "tricore",
            "cpu": "tc49x",
            "features": "+tc18,+fpu",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let drifted = validate_spec_str(drifted_json).expect("valid standalone json");
        let errs =
            check_spec_parity("tricore-tc18-unknown-none-eabi", &drifted, tc18_patch).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("+dfpu") && e.contains("+hv")),
            "expected missing +dfpu/+hv diagnostic, got: {errs:?}"
        );
    }

    #[test]
    fn wrapper_accepts_valid_debug_and_release_flag_sets() {
        let cfg = SafetyCheckConfig::default();

        let debug_args = [
            "--crate-name",
            "ecu_app",
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=0",
            "src/lib.rs",
        ];
        assert_eq!(
            validate_rustc_args(&debug_args, &cfg),
            Ok(ValidationOutcome::Passed)
        );

        let release_args = [
            "--crate-name",
            "ecu_app",
            "--target=rh850-g4mh-unknown-none-eabi",
            "-Cpanic=abort",
            "-Copt-level=z",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/workspace=/src",
            "-Z",
            "emit-stack-sizes",
            "src/lib.rs",
        ];
        assert_eq!(
            validate_rustc_args(&release_args, &cfg),
            Ok(ValidationOutcome::Passed)
        );

        let release_dash_o = [
            "--target",
            "targets/tricore-tc162-unknown-none-eabi.json",
            "-O",
            "-C",
            "panic=abort",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix",
            "/workspace=/src",
            "-Zemit-stack-sizes",
        ];
        assert_eq!(
            validate_rustc_args(&release_dash_o, &cfg),
            Ok(ValidationOutcome::Passed)
        );
    }

    #[test]
    fn wrapper_rejects_missing_panic_abort_and_unverified_opt_level() {
        let cfg = SafetyCheckConfig::default();
        let bad_args = [
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "-C",
            "opt-level=3",
            "src/lib.rs",
        ];
        let errs = validate_rustc_args(&bad_args, &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("panic=abort")),
            "expected panic=abort error, got: {errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("opt-level=3")),
            "expected opt-level=3 error, got: {errs:?}"
        );
    }

    #[test]
    fn wrapper_enforces_overflow_checks_and_opt_out() {
        let strict_cfg = SafetyCheckConfig::default();
        let disabled_args = [
            "--target",
            "tricore-tc162-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=0",
            "-C",
            "overflow-checks=no",
        ];
        let errs = validate_rustc_args(&disabled_args, &strict_cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("overflow-checks=no")),
            "expected overflow-checks error, got: {errs:?}"
        );

        let opt_out_cfg = SafetyCheckConfig {
            profile: SafetyProfile::Auto,
            allow_no_overflow_checks: true,
        };
        assert_eq!(
            validate_rustc_args(&disabled_args, &opt_out_cfg),
            Ok(ValidationOutcome::Passed)
        );
    }

    #[test]
    fn wrapper_enforces_release_flags_and_profile_overrides() {
        let auto_cfg = SafetyCheckConfig::default();
        let release_missing = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
        ];
        let errs = validate_rustc_args(&release_missing, &auto_cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("--remap-path-prefix")),
            "expected remap-path-prefix error, got: {errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("emit-stack-sizes")),
            "expected emit-stack-sizes error, got: {errs:?}"
        );

        let debug_profile = SafetyCheckConfig {
            profile: SafetyProfile::Debug,
            allow_no_overflow_checks: false,
        };
        assert_eq!(
            validate_rustc_args(&release_missing, &debug_profile),
            Ok(ValidationOutcome::Passed)
        );

        let integration_profile = SafetyCheckConfig {
            profile: SafetyProfile::Integration,
            allow_no_overflow_checks: false,
        };
        let int_errs = validate_rustc_args(&release_missing, &integration_profile).unwrap_err();
        assert!(
            int_errs.iter().any(|e| e.contains("DWARF")),
            "expected DWARF error in integration profile, got: {int_errs:?}"
        );

        let integration_with_dwarf = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "-g",
        ];
        assert_eq!(
            validate_rustc_args(&integration_with_dwarf, &integration_profile),
            Ok(ValidationOutcome::Passed)
        );
    }

    #[test]
    fn wrapper_bypasses_host_build_scripts_proc_macros_queries_and_std_targets() {
        let cfg = SafetyCheckConfig::default();

        // Host build script (no --target)
        let build_script = [
            "--crate-name",
            "build_script_build",
            "--crate-type",
            "bin",
            "-C",
            "opt-level=3",
            "build.rs",
        ];
        assert_eq!(
            validate_rustc_args(&build_script, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );

        // Cargo --print probe
        let print_probe = [
            "--crate-name",
            "___",
            "--print=cfg",
            "--target",
            "tricore-tc18-unknown-none-eabi",
        ];
        assert_eq!(
            validate_rustc_args(&print_probe, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );

        // Version probe
        let version_probe = ["-vV"];
        assert_eq!(
            validate_rustc_args(&version_probe, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );

        // Proc-macro crate
        let proc_macro = [
            "--crate-name",
            "my_macro",
            "--crate-type",
            "proc-macro",
            "--target",
            "tricore-tc18-unknown-none-eabi",
        ];
        assert_eq!(
            validate_rustc_args(&proc_macro, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );

        // std + unwind target (*-unknown-rustauto-eabi)
        let std_target = [
            "--crate-name",
            "std_demo",
            "--target",
            "tricore-tc18-unknown-rustauto-eabi",
            "-C",
            "opt-level=3",
            "src/main.rs",
        ];
        assert_eq!(
            validate_rustc_args(&std_target, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );
    }

    #[test]
    fn wrapper_validates_all_safety_nostd_ccrh_targets() {
        let cfg = SafetyCheckConfig::default();

        for target in [
            "rh850-g3m-unknown-none-ccrh",
            "rh850-g4mh-unknown-none-ccrh",
            "targets/rh850-g3m-unknown-none-ccrh.json",
            "targets/rh850-g4mh-unknown-none-ccrh.json",
            "custom/my-board-unknown-none-ccrh.json",
        ] {
            assert!(is_safety_target(target), "expected safety target: {target}");

            let bad_args = [
                "--target",
                target,
                "-C",
                "panic=unwind",
                "-C",
                "opt-level=3",
                "-C",
                "overflow-checks=no",
                "src/lib.rs",
            ];
            let errs = validate_rustc_args(&bad_args, &cfg).unwrap_err();
            assert!(
                errs.iter().any(|e| e.contains("panic=abort")),
                "expected panic=abort error for {target}, got: {errs:?}"
            );
            assert!(
                errs.iter().any(|e| e.contains("opt-level=3")),
                "expected opt-level=3 error for {target}, got: {errs:?}"
            );
            assert!(
                errs.iter().any(|e| e.contains("overflow-checks=no")),
                "expected overflow-checks error for {target}, got: {errs:?}"
            );

            let valid_args = [
                "--target",
                target,
                "-C",
                "panic=abort",
                "-C",
                "opt-level=0",
                "src/lib.rs",
            ];
            assert_eq!(
                validate_rustc_args(&valid_args, &cfg),
                Ok(ValidationOutcome::Passed)
            );
        }

        // Every SafetyNoStd target in TARGET_CATALOG must be matched, and every StdUnwind bypassed.
        for entry in TARGET_CATALOG {
            let expected = entry.validation_profile == ValidationProfile::SafetyNoStd;
            assert_eq!(
                is_safety_target(entry.triple),
                expected,
                "catalog target {} mismatch",
                entry.triple
            );
        }
    }

    #[test]
    fn wrapper_normalizes_underscore_codegen_and_z_option_keys() {
        let cfg = SafetyCheckConfig::default();

        let bad_underscores = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt_level=3",
            "-C",
            "overflow_checks=no",
            "src/lib.rs",
        ];
        let errs = validate_rustc_args(&bad_underscores, &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("opt-level=3")),
            "expected opt-level=3 error, got: {errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("overflow-checks=no")),
            "expected overflow-checks error, got: {errs:?}"
        );

        let release_debug_assertions_disabled = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt_level=2",
            "-C",
            "debug_assertions=no",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit_stack_sizes",
            "src/lib.rs",
        ];
        let errs = validate_rustc_args(&release_debug_assertions_disabled, &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("overflow checks")),
            "expected release overflow-checks error, got: {errs:?}"
        );

        let valid_underscores = [
            "--target",
            "rh850-g4mh-unknown-none-ccrh",
            "-C",
            "panic=abort",
            "--codegen=opt_level=z",
            "-Coverflow_checks=yes",
            "-Cdebug_assertions=yes",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit_stack_sizes",
            "src/lib.rs",
        ];
        assert_eq!(
            validate_rustc_args(&valid_underscores, &cfg),
            Ok(ValidationOutcome::Passed)
        );
    }

    #[test]
    fn wrapper_expands_response_files_and_preserves_order() {
        let cfg = SafetyCheckConfig::default();
        let dir = TestTempDir::new("rsp-basic");

        // Disallowed flags inside @file override earlier valid CLI flags (last-flag-wins).
        let bad_rsp = dir.write_str(
            "bad.rsp",
            "-C\npanic=unwind\n-C\nopt-level=3\n-C\noverflow-checks=no\n",
        );
        let bad_rsp_arg = format!("@{}", bad_rsp.display());
        let args = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=0",
            &bad_rsp_arg,
            "src/lib.rs",
        ];
        let errs = validate_rustc_args(&args, &cfg).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("panic=unwind")));
        assert!(errs.iter().any(|e| e.contains("opt-level=3")));
        assert!(errs.iter().any(|e| e.contains("overflow-checks=no")));

        // --target provided inside a response file must still trigger validation.
        let target_rsp = dir.write_str(
            "target.rsp",
            "--target\nrh850-g3m-unknown-none-ccrh\n-C\nopt_level=3\n",
        );
        let target_rsp_arg = format!("@{}", target_rsp.display());
        let errs = validate_rustc_args(&[target_rsp_arg.as_str(), "src/lib.rs"], &cfg).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("panic=abort")));
        assert!(errs.iter().any(|e| e.contains("opt-level=3")));

        // Nested response files with valid flags pass and preserve last-flag-wins.
        let inner_rsp = dir.write_str(
            "inner.rsp",
            "-C\npanic=abort\n-C\nopt_level=2\n-C\noverflow_checks=yes\n",
        );
        let outer_rsp = dir.write_str(
            "outer.rsp",
            &format!(
                "--target=rh850-g4mh-unknown-none-ccrh\n-C\npanic=unwind\n@{}\n--remap-path-prefix=/a=/src\n-Z\nemit_stack_sizes\n",
                inner_rsp.display()
            ),
        );
        let outer_rsp_arg = format!("@{}", outer_rsp.display());
        assert_eq!(
            validate_rustc_args(&[outer_rsp_arg.as_str(), "src/lib.rs"], &cfg),
            Ok(ValidationOutcome::Passed)
        );
    }

    #[test]
    fn wrapper_fails_closed_on_invalid_cyclic_or_deep_response_files() {
        let cfg = SafetyCheckConfig::default();
        let dir = TestTempDir::new("rsp-errors");

        // Missing response file.
        let missing = dir.path.join("does-not-exist.rsp");
        let missing_arg = format!("@{}", missing.display());
        let errs = validate_rustc_args(&[missing_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("failed to read response file")),
            "expected missing file error, got: {errs:?}"
        );

        // Empty '@' response file path.
        let errs = validate_rustc_args(&["@"], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("empty response file")),
            "expected empty response file error, got: {errs:?}"
        );

        // Invalid UTF-8 response file.
        let bad_utf8 = dir.write_bytes("bad-utf8.rsp", &[0xff, 0xfe, 0x00]);
        let bad_utf8_arg = format!("@{}", bad_utf8.display());
        let errs = validate_rustc_args(&[bad_utf8_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("invalid UTF-8")),
            "expected invalid UTF-8 error, got: {errs:?}"
        );

        // Cyclic response file (a.rsp -> b.rsp -> a.rsp).
        let a_path = dir.path.join("a.rsp");
        let b_path = dir.path.join("b.rsp");
        fs::write(&a_path, format!("@{}\n", b_path.display())).expect("write a.rsp");
        fs::write(&b_path, format!("@{}\n", a_path.display())).expect("write b.rsp");
        let a_arg = format!("@{}", a_path.display());
        let errs = validate_rustc_args(&[a_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("cyclic response file")),
            "expected cyclic response file error, got: {errs:?}"
        );

        // Deeply nested response files exceeding MAX_RESPONSE_FILE_DEPTH.
        let mut prev = dir.write_str("depth_leaf.rsp", "-C\npanic=abort\n");
        for idx in 0..=MAX_RESPONSE_FILE_DEPTH {
            prev = dir.write_str(
                &format!("depth_{idx}.rsp"),
                &format!("@{}\n", prev.display()),
            );
        }
        let deep_arg = format!("@{}", prev.display());
        let errs = validate_rustc_args(&[deep_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("maximum nesting depth")),
            "expected max nesting depth error, got: {errs:?}"
        );

        // Exceeding MAX_EXPANDED_ARGS.
        let many_lines = "-g\n".repeat(MAX_EXPANDED_ARGS + 1);
        let huge_rsp = dir.write_str("huge.rsp", &many_lines);
        let huge_arg = format!("@{}", huge_rsp.display());
        let errs = validate_rustc_args(&[huge_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("maximum limit")),
            "expected max expanded args error, got: {errs:?}"
        );
    }

    #[test]
    fn wrapper_respects_double_dash_argument_terminator() {
        let cfg = SafetyCheckConfig::default();

        // Flags after '--' must not satisfy mandatory safety requirements or bypass checks.
        let spoofed_after_sep = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "--",
            "-C",
            "panic=abort",
            "--print=cfg",
        ];
        let errs = validate_rustc_args(&spoofed_after_sep, &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("panic=abort")),
            "expected missing panic=abort error, got: {errs:?}"
        );

        // Positional args after '--' that look like disallowed flags must not be misparsed.
        let valid_with_sep = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=0",
            "--",
            "-C",
            "opt-level=3",
        ];
        assert_eq!(
            validate_rustc_args(&valid_with_sep, &cfg),
            Ok(ValidationOutcome::Passed)
        );
    }
}
