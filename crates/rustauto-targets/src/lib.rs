pub mod catalog;
pub mod cli;
pub mod json;
pub mod self_test;
pub mod sha256;
pub mod temp_fs;
pub mod toolchain;
pub mod up;

use catalog::{allowed_arch_cpu_summary, lookup_arch_cpu};
use json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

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
    pub post_link_args: Vec<String>,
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

    let mut post_link_args = Vec::new();
    if let Some(pla_val) = obj.get("post-link-args") {
        match pla_val.as_object() {
            Some(flavor_map) => {
                if let Some(gnu_lld_val) = flavor_map.get("gnu-lld") {
                    match gnu_lld_val {
                        JsonValue::Array(items) => {
                            for item in items {
                                match item.as_str() {
                                    Some(s) => post_link_args.push(s.to_string()),
                                    None => violations.push(FieldViolation {
                                        field: "post-link-args.gnu-lld".to_string(),
                                        expected: "array of strings".to_string(),
                                        actual: item.type_name().to_string(),
                                        message: "post-link-args.gnu-lld entries must be strings"
                                            .to_string(),
                                    }),
                                }
                            }
                        }
                        other => violations.push(FieldViolation {
                            field: "post-link-args.gnu-lld".to_string(),
                            expected: "array".to_string(),
                            actual: other.type_name().to_string(),
                            message: "post-link-args.gnu-lld must be an array".to_string(),
                        }),
                    }
                }
            }
            None => violations.push(FieldViolation {
                field: "post-link-args".to_string(),
                expected: "object".to_string(),
                actual: pla_val.type_name().to_string(),
                message: "post-link-args must be an object".to_string(),
            }),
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
        post_link_args,
    })
}

pub(crate) fn feature_enabled(features: &str, name: &str) -> bool {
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
    pub post_link_args: Vec<String>,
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
    let mut post_link_args: Vec<String> = Vec::new();
    let mut in_post_link_args = false;

    let flush = |current_triple: &mut Option<String>,
                 llvm_target: &mut Option<String>,
                 data_layout: &mut Option<String>,
                 cpu: &mut Option<String>,
                 features: &mut Option<String>,
                 max_atomic_width: &mut Option<i64>,
                 panic_strategy: &mut Option<String>,
                 relocation_model: &mut Option<String>,
                 post_link_args: &mut Vec<String>,
                 in_post_link_args: &mut bool,
                 specs: &mut BTreeMap<String, PatchTargetSpec>|
     -> Result<(), String> {
        *in_post_link_args = false;
        let Some(triple) = current_triple.take() else {
            post_link_args.clear();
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
            post_link_args: std::mem::take(post_link_args),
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
                &mut post_link_args,
                &mut in_post_link_args,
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
        if in_post_link_args {
            if let Some(arg) = extract_quoted_str(trimmed) {
                post_link_args.push(arg);
            }
            if trimmed == ")," {
                in_post_link_args = false;
            }
            continue;
        }
        if trimmed.starts_with("post_link_args:") {
            in_post_link_args = true;
        } else if trimmed.starts_with("llvm_target:") {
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
        &mut post_link_args,
        &mut in_post_link_args,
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

    if json_spec.post_link_args != patch_spec.post_link_args {
        errors.push(format!(
            "{target_name}: post-link-args mismatch (json={:?}, patch={:?})",
            json_spec.post_link_args, patch_spec.post_link_args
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

mod audit;
mod safety_check;
#[cfg(test)]
mod tests;

pub use audit::*;
pub use safety_check::*;
