pub mod catalog;
pub mod cli;
pub mod json;
pub mod self_test;
pub mod sha256;
pub mod temp_fs;
pub mod toolchain;
pub mod up;

use catalog::{allowed_arch_cpu_summary, lookup_arch_cpu, lookup_target};
use json::{JsonValue, parse_json};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
    pub audit_cache: bool,
}

impl Default for SafetyCheckConfig {
    fn default() -> Self {
        Self {
            profile: SafetyProfile::Auto,
            allow_no_overflow_checks: false,
            ack_host_only_target: false,
            audit_manifest: None,
            audit_cache: true,
        }
    }
}

fn parse_env_bool(var_name: &str) -> Result<bool, String> {
    match env::var(var_name) {
        Ok(val) => Ok(matches!(
            val.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )),
        Err(env::VarError::NotPresent) => Ok(false),
        Err(env::VarError::NotUnicode(_)) => Err(format!("{var_name} contains invalid UTF-8")),
    }
}

fn parse_env_bool_default_true(var_name: &str) -> Result<bool, String> {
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

fn audit_cache_enabled_from_env() -> bool {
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

        Ok(Self {
            profile,
            allow_no_overflow_checks,
            ack_host_only_target,
            audit_manifest,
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

const MAX_RESPONSE_FILE_DEPTH: usize = 8;
const MAX_RESPONSE_FILE_BYTES: u64 = 1024 * 1024;
const MAX_EXPANDED_ARGS: usize = 16_384;

fn normalize_target_name(target: &str) -> &str {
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

fn read_response_file_checked(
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

fn expand_response_file(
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

fn tokenize_clang_response_file(path_str: &str, content: &str) -> Result<Vec<String>, String> {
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

fn expand_clang_response_file(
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

fn expand_clang_args<S: AsRef<str>>(args: &[S]) -> Result<Vec<String>, String> {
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

fn rustc_flag_takes_separate_value(arg: &str) -> bool {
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

fn is_query_only_rustc_print(spec: &str) -> bool {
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

fn is_cmake_probe_path(arg: &str) -> bool {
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

fn clang_flag_takes_separate_value(arg: &str) -> bool {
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

fn classify_source_ext(arg: &str) -> Option<&'static str> {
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

fn parse_explicit_lang(val: &str) -> Option<String> {
    let lower = val.to_ascii_lowercase();
    if lower == "none" { None } else { Some(lower) }
}

fn classify_explicit_lang(lang: &str) -> Option<&'static str> {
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

fn resolve_executable_path(program: &str) -> Option<PathBuf> {
    let direct = Path::new(program);
    if program.contains(std::path::MAIN_SEPARATOR) || program.contains('/') {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn query_compiler_version(compiler: &str) -> String {
    match std::process::Command::new(compiler)
        .arg("--version")
        .output()
    {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            stdout
                .lines()
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("unknown")
                .to_string()
        }
        _ => "unknown".to_string(),
    }
}

const AUDIT_CACHE_SCHEMA_VERSION: &str = "1";

/// Derive the metadata-keyed sidecar cache path adjacent to an audit manifest file.
pub fn audit_cache_path(manifest_path: &Path) -> PathBuf {
    let file_name = manifest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audit.json");
    manifest_path.with_file_name(format!(".{file_name}.cache.json"))
}

fn unique_temp_path(target: &Path, fallback_name: &str) -> PathBuf {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback_name);
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    target.with_file_name(format!(".{file_name}.tmp.{}.{seq}", std::process::id()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    canonical_path: String,
    len: u64,
    mtime_secs: i64,
    mtime_nanos: u32,
    dev: Option<u64>,
    ino: Option<u64>,
}

fn system_time_to_unix_parts(t: SystemTime) -> (i64, u32) {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            d.subsec_nanos(),
        ),
        Err(err) => {
            let d = err.duration();
            let secs = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            let nanos = d.subsec_nanos();
            if nanos == 0 {
                (-secs, 0)
            } else {
                (-secs - 1, 1_000_000_000 - nanos)
            }
        }
    }
}

fn file_fingerprint(path: &Path) -> Option<FileFingerprint> {
    let canonical = fs::canonicalize(path).ok()?;
    let canonical_path = canonical.to_str()?.to_string();
    let metadata = fs::metadata(&canonical).ok()?;
    let modified = metadata.modified().ok()?;
    let (mtime_secs, mtime_nanos) = system_time_to_unix_parts(modified);

    #[cfg(unix)]
    let (dev, ino) = {
        use std::os::unix::fs::MetadataExt;
        (Some(metadata.dev()), Some(metadata.ino()))
    };
    #[cfg(not(unix))]
    let (dev, ino) = (None, None);

    Some(FileFingerprint {
        canonical_path,
        len: metadata.len(),
        mtime_secs,
        mtime_nanos,
        dev,
        ino,
    })
}

fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn parse_u64_field(obj: &BTreeMap<String, JsonValue>, key: &str) -> Option<u64> {
    match obj.get(key)? {
        JsonValue::String(s) => s.parse::<u64>().ok(),
        JsonValue::Number(n) => u64::try_from(*n).ok(),
        _ => None,
    }
}

fn parse_opt_u64_field(obj: &BTreeMap<String, JsonValue>, key: &str) -> Option<Option<u64>> {
    match obj.get(key)? {
        JsonValue::Null => Some(None),
        JsonValue::String(s) => s.parse::<u64>().ok().map(Some),
        JsonValue::Number(n) => u64::try_from(*n).ok().map(Some),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CachedBinaryEntry {
    fingerprint: FileFingerprint,
    sha256: String,
    versions: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
struct AuditSidecarCache {
    entries: BTreeMap<String, CachedBinaryEntry>,
}

impl AuditSidecarCache {
    fn load(cache_path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(cache_path) else {
            return Self::default();
        };
        let Ok(parsed) = parse_json(&raw) else {
            return Self::default();
        };
        let Some(root) = parsed.as_object() else {
            return Self::default();
        };
        if root.get("schema_version").and_then(JsonValue::as_str)
            != Some(AUDIT_CACHE_SCHEMA_VERSION)
        {
            return Self::default();
        }
        let Some(entries_obj) = root.get("entries").and_then(JsonValue::as_object) else {
            return Self::default();
        };

        let mut entries = BTreeMap::new();
        for (canonical_path, entry_val) in entries_obj {
            let Some(obj) = entry_val.as_object() else {
                continue;
            };
            let Some(len) = parse_u64_field(obj, "len") else {
                continue;
            };
            let Some(mtime_secs) = obj.get("mtime_secs").and_then(JsonValue::as_i64) else {
                continue;
            };
            let Some(mtime_nanos_u64) = obj.get("mtime_nanos").and_then(JsonValue::as_u64) else {
                continue;
            };
            let Ok(mtime_nanos) = u32::try_from(mtime_nanos_u64) else {
                continue;
            };
            let Some(dev) = parse_opt_u64_field(obj, "dev") else {
                continue;
            };
            let Some(ino) = parse_opt_u64_field(obj, "ino") else {
                continue;
            };
            let Some(sha256) = obj.get("sha256").and_then(JsonValue::as_str) else {
                continue;
            };
            if !is_valid_sha256_hex(sha256) {
                continue;
            }

            let mut versions = BTreeMap::new();
            if let Some(ver_obj) = obj.get("versions").and_then(JsonValue::as_object) {
                for (compiler_key, ver_val) in ver_obj {
                    if let Some(ver_str) = ver_val.as_str() {
                        versions.insert(compiler_key.clone(), ver_str.to_string());
                    }
                }
            }

            entries.insert(
                canonical_path.clone(),
                CachedBinaryEntry {
                    fingerprint: FileFingerprint {
                        canonical_path: canonical_path.clone(),
                        len,
                        mtime_secs,
                        mtime_nanos,
                        dev,
                        ino,
                    },
                    sha256: sha256.to_string(),
                    versions,
                },
            );
        }

        Self { entries }
    }

    fn to_json_value(&self) -> JsonValue {
        let mut entries_map = BTreeMap::new();
        for (canonical_path, entry) in &self.entries {
            let mut obj = BTreeMap::new();
            obj.insert(
                "len".to_string(),
                JsonValue::String(entry.fingerprint.len.to_string()),
            );
            obj.insert(
                "mtime_secs".to_string(),
                JsonValue::Number(entry.fingerprint.mtime_secs),
            );
            obj.insert(
                "mtime_nanos".to_string(),
                JsonValue::Number(i64::from(entry.fingerprint.mtime_nanos)),
            );
            obj.insert(
                "dev".to_string(),
                match entry.fingerprint.dev {
                    Some(v) => JsonValue::String(v.to_string()),
                    None => JsonValue::Null,
                },
            );
            obj.insert(
                "ino".to_string(),
                match entry.fingerprint.ino {
                    Some(v) => JsonValue::String(v.to_string()),
                    None => JsonValue::Null,
                },
            );
            obj.insert(
                "sha256".to_string(),
                JsonValue::String(entry.sha256.clone()),
            );
            let mut versions_map = BTreeMap::new();
            for (k, v) in &entry.versions {
                versions_map.insert(k.clone(), JsonValue::String(v.clone()));
            }
            obj.insert("versions".to_string(), JsonValue::Object(versions_map));
            entries_map.insert(canonical_path.clone(), JsonValue::Object(obj));
        }

        let mut root = BTreeMap::new();
        root.insert(
            "schema_version".to_string(),
            JsonValue::String(AUDIT_CACHE_SCHEMA_VERSION.to_string()),
        );
        root.insert("entries".to_string(), JsonValue::Object(entries_map));
        JsonValue::Object(root)
    }

    fn save_best_effort(&self, cache_path: &Path) {
        let json_text = self.to_json_value().to_json_pretty();
        let tmp_path = unique_temp_path(cache_path, "audit.json.cache.json");
        if fs::write(&tmp_path, json_text.as_bytes()).is_err() {
            let _ = fs::remove_file(&tmp_path);
            return;
        }
        if fs::rename(&tmp_path, cache_path).is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
    }

    fn lookup_compiler(&self, fp: &FileFingerprint, compiler: &str) -> Option<(String, String)> {
        let entry = self.entries.get(&fp.canonical_path)?;
        if entry.fingerprint != *fp {
            return None;
        }
        let version = entry.versions.get(compiler)?;
        Some((entry.sha256.clone(), version.clone()))
    }

    fn lookup_binary_sha256(&self, fp: &FileFingerprint) -> Option<String> {
        let entry = self.entries.get(&fp.canonical_path)?;
        if entry.fingerprint != *fp {
            return None;
        }
        Some(entry.sha256.clone())
    }
}

const AUDIT_LOCK_STALE_AFTER: std::time::Duration = std::time::Duration::from_secs(30);
const AUDIT_LOCK_MAX_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

fn lock_backoff_duration(attempt: u32, jitter_seed: u64) -> std::time::Duration {
    let base_ms = 1u64 << attempt.min(4);
    let base_us = base_ms * 1_000;
    let max_jitter_us = (base_us / 4).clamp(250, 2_000);
    let mix = jitter_seed
        .wrapping_add(u64::from(attempt).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let jitter_us = (mix ^ (mix >> 31)) % max_jitter_us;
    std::time::Duration::from_micros(base_us + jitter_us)
}

struct AuditFileLock {
    path: PathBuf,
}

impl AuditFileLock {
    fn acquire(target_path: &Path) -> Option<Self> {
        Self::acquire_with_timeout(target_path, AUDIT_LOCK_MAX_WAIT)
    }

    fn acquire_with_timeout(target_path: &Path, max_wait: std::time::Duration) -> Option<Self> {
        static JITTER_COUNTER: AtomicU64 = AtomicU64::new(0);

        let mut lock_os = target_path.as_os_str().to_os_string();
        lock_os.push(".lock");
        let lock_path = PathBuf::from(lock_os);
        let start = std::time::Instant::now();
        let jitter_seed =
            (u64::from(std::process::id()) << 32) ^ JITTER_COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut attempt = 0u32;

        loop {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(_) => return Some(Self { path: lock_path }),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Ok(meta) = fs::metadata(&lock_path)
                        && let Ok(modified) = meta.modified()
                        && let Ok(age) = std::time::SystemTime::now().duration_since(modified)
                        && age > AUDIT_LOCK_STALE_AFTER
                    {
                        let seq = JITTER_COUNTER.fetch_add(1, Ordering::Relaxed);
                        let mut stale_os = lock_path.as_os_str().to_os_string();
                        stale_os.push(format!(".stale.{}.{seq}", std::process::id()));
                        let stale_path = PathBuf::from(stale_os);
                        let moved = match fs::rename(&lock_path, &stale_path) {
                            Ok(()) => {
                                let _ = fs::remove_file(&stale_path);
                                true
                            }
                            Err(rn_err) => rn_err.kind() == std::io::ErrorKind::NotFound,
                        };
                        if moved && start.elapsed() < max_wait {
                            continue;
                        }
                    }
                    let elapsed = start.elapsed();
                    if elapsed >= max_wait {
                        return None;
                    }
                    let sleep_dur = lock_backoff_duration(attempt, jitter_seed)
                        .min(max_wait.saturating_sub(elapsed));
                    std::thread::sleep(sleep_dur);
                    attempt = attempt.saturating_add(1);
                }
                Err(_) => return None,
            }
        }
    }
}

impl Drop for AuditFileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn resolve_audit_metadata(compiler: &str, cache_path: Option<&Path>) -> (String, String, String) {
    let Some(cache_path) = cache_path else {
        let compiler_sha256 = resolve_executable_path(compiler)
            .and_then(|p| sha256::sha256_file(&p).ok())
            .unwrap_or_else(|| "unavailable".to_string());
        let tool_sha256 = env::current_exe()
            .ok()
            .and_then(|p| sha256::sha256_file(&p).ok())
            .unwrap_or_else(|| "unavailable".to_string());
        let compiler_version = query_compiler_version(compiler);
        return (compiler_sha256, tool_sha256, compiler_version);
    };

    let compiler_path = resolve_executable_path(compiler);
    let compiler_fp = compiler_path.as_deref().and_then(file_fingerprint);
    let tool_path = env::current_exe().ok();
    let tool_fp = tool_path.as_deref().and_then(file_fingerprint);

    let fast_cache = AuditSidecarCache::load(cache_path);
    if let (Some(c_fp), Some(t_fp)) = (compiler_fp.as_ref(), tool_fp.as_ref())
        && let (Some((compiler_sha256, compiler_version)), Some(tool_sha256)) = (
            fast_cache.lookup_compiler(c_fp, compiler),
            fast_cache.lookup_binary_sha256(t_fp),
        )
    {
        return (compiler_sha256, tool_sha256, compiler_version);
    }

    let _cache_lock = AuditFileLock::acquire(cache_path);
    let mut cache = AuditSidecarCache::load(cache_path);
    let mut dirty = false;

    let (compiler_sha256, compiler_version) = match (compiler_path.as_deref(), compiler_fp) {
        (Some(path), Some(fp)) => {
            if let Some(entry) = cache.entries.get_mut(&fp.canonical_path)
                && entry.fingerprint == fp
            {
                let sha = entry.sha256.clone();
                let version = if let Some(cached_ver) = entry.versions.get(compiler) {
                    cached_ver.clone()
                } else {
                    let live_ver = query_compiler_version(compiler);
                    entry
                        .versions
                        .insert(compiler.to_string(), live_ver.clone());
                    dirty = true;
                    live_ver
                };
                (sha, version)
            } else {
                let live_sha = sha256::sha256_file(path).ok();
                let live_ver = query_compiler_version(compiler);
                if let Some(sha) = live_sha {
                    let mut versions = BTreeMap::new();
                    versions.insert(compiler.to_string(), live_ver.clone());
                    cache.entries.insert(
                        fp.canonical_path.clone(),
                        CachedBinaryEntry {
                            fingerprint: fp,
                            sha256: sha.clone(),
                            versions,
                        },
                    );
                    dirty = true;
                    (sha, live_ver)
                } else {
                    ("unavailable".to_string(), live_ver)
                }
            }
        }
        (Some(path), None) => {
            let live_sha = sha256::sha256_file(path)
                .ok()
                .unwrap_or_else(|| "unavailable".to_string());
            let live_ver = query_compiler_version(compiler);
            (live_sha, live_ver)
        }
        (None, _) => ("unavailable".to_string(), query_compiler_version(compiler)),
    };

    let tool_sha256 = match (tool_path.as_deref(), tool_fp) {
        (Some(path), Some(fp)) => {
            if let Some(sha) = cache.lookup_binary_sha256(&fp) {
                sha
            } else if let Ok(sha) = sha256::sha256_file(path) {
                cache.entries.insert(
                    fp.canonical_path.clone(),
                    CachedBinaryEntry {
                        fingerprint: fp,
                        sha256: sha.clone(),
                        versions: BTreeMap::new(),
                    },
                );
                dirty = true;
                sha
            } else {
                "unavailable".to_string()
            }
        }
        (Some(path), None) => sha256::sha256_file(path)
            .ok()
            .unwrap_or_else(|| "unavailable".to_string()),
        (None, _) => "unavailable".to_string(),
    };

    if dirty && _cache_lock.is_some() {
        cache.save_best_effort(cache_path);
    }

    (compiler_sha256, tool_sha256, compiler_version)
}

fn build_audit_manifest_json_with_metadata(
    compiler: &str,
    report: &ValidationReport,
    compiler_sha256: String,
    tool_sha256: String,
    compiler_version: String,
) -> JsonValue {
    let mut root = BTreeMap::new();
    root.insert(
        "schema_version".to_string(),
        JsonValue::String("1".to_string()),
    );
    root.insert(
        "tool".to_string(),
        JsonValue::String("rustauto-safety-check".to_string()),
    );
    root.insert(
        "tool_version".to_string(),
        JsonValue::String(env!("CARGO_PKG_VERSION").to_string()),
    );
    root.insert("tool_sha256".to_string(), JsonValue::String(tool_sha256));
    root.insert(
        "compiler".to_string(),
        JsonValue::String(compiler.to_string()),
    );
    root.insert(
        "compiler_kind".to_string(),
        JsonValue::String(report.compiler_kind.as_str().to_string()),
    );
    root.insert(
        "compiler_version".to_string(),
        JsonValue::String(compiler_version),
    );
    root.insert(
        "compiler_sha256".to_string(),
        JsonValue::String(compiler_sha256),
    );
    root.insert(
        "target".to_string(),
        match &report.target {
            Some(t) => JsonValue::String(t.clone()),
            None => JsonValue::Null,
        },
    );
    root.insert(
        "safety_profile".to_string(),
        JsonValue::String(report.safety_profile.as_str().to_string()),
    );
    root.insert(
        "effective_profile".to_string(),
        JsonValue::String(report.effective_profile.to_string()),
    );
    root.insert(
        "validated_flags".to_string(),
        JsonValue::Array(
            report
                .validated_flags
                .iter()
                .map(|s| JsonValue::String(s.clone()))
                .collect(),
        ),
    );
    root.insert(
        "active_opt_outs".to_string(),
        JsonValue::Array(
            report
                .active_opt_outs
                .iter()
                .map(|s| JsonValue::String(s.clone()))
                .collect(),
        ),
    );
    root.insert(
        "warnings".to_string(),
        JsonValue::Array(
            report
                .warnings
                .iter()
                .map(|s| JsonValue::String(s.clone()))
                .collect(),
        ),
    );
    root.insert(
        "errors".to_string(),
        JsonValue::Array(
            report
                .errors
                .iter()
                .map(|s| JsonValue::String(s.clone()))
                .collect(),
        ),
    );
    root.insert(
        "verdict".to_string(),
        JsonValue::String(if report.is_passed() { "pass" } else { "fail" }.to_string()),
    );

    JsonValue::Object(root)
}

/// Build a deterministic ISO 26262-8 JSON build audit manifest for a non-bypassed safety check.
pub fn build_audit_manifest_json(compiler: &str, report: &ValidationReport) -> JsonValue {
    let (compiler_sha256, tool_sha256, compiler_version) = resolve_audit_metadata(compiler, None);
    build_audit_manifest_json_with_metadata(
        compiler,
        report,
        compiler_sha256,
        tool_sha256,
        compiler_version,
    )
}

/// Write a deterministic ISO 26262-8 build audit manifest JSON file atomically,
/// optionally reusing cached binary digests and compiler version metadata in a sidecar file.
pub fn write_audit_manifest_with_cache(
    path: &Path,
    compiler: &str,
    report: &ValidationReport,
    use_cache: bool,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create audit manifest directory '{}': {err}",
                parent.display()
            )
        })?;
    }

    let cache_path = use_cache.then(|| audit_cache_path(path));
    let (compiler_sha256, tool_sha256, compiler_version) =
        resolve_audit_metadata(compiler, cache_path.as_deref());
    let json_text = build_audit_manifest_json_with_metadata(
        compiler,
        report,
        compiler_sha256,
        tool_sha256,
        compiler_version,
    )
    .to_json_pretty();

    if let Ok(existing) = fs::read(path)
        && existing == json_text.as_bytes()
    {
        return Ok(());
    }

    let _manifest_lock = AuditFileLock::acquire(path).ok_or_else(|| {
        format!(
            "timed out waiting for audit manifest lock on '{}'",
            path.display()
        )
    })?;
    if let Ok(existing) = fs::read(path)
        && existing == json_text.as_bytes()
    {
        return Ok(());
    }

    let tmp_path = unique_temp_path(path, "audit.json");
    fs::write(&tmp_path, json_text.as_bytes()).map_err(|err| {
        format!(
            "failed to write temporary audit manifest '{}': {err}",
            tmp_path.display()
        )
    })?;
    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        format!(
            "failed to finalize audit manifest '{}': {err}",
            path.display()
        )
    })
}

/// Write a deterministic ISO 26262-8 build audit manifest JSON file atomically.
pub fn write_audit_manifest(
    path: &Path,
    compiler: &str,
    report: &ValidationReport,
) -> Result<(), String> {
    write_audit_manifest_with_cache(path, compiler, report, audit_cache_enabled_from_env())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temp_fs::PrivateTempDir;
    use catalog::{
        TARGET_CATALOG, check_repo_parity, check_rustc_patch_str, check_safety_manual_str,
    };

    fn write_temp_bytes(dir: &PrivateTempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let file_path = dir.path().join(name);
        fs::write(&file_path, bytes).expect("write temp file");
        file_path
    }

    fn write_temp_str(dir: &PrivateTempDir, name: &str, content: &str) -> PathBuf {
        write_temp_bytes(dir, name, content.as_bytes())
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
            .join("rust-1.101-rustauto.patch")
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S64",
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S64",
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S32",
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S32",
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S64",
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
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S64",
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
    fn verifies_nostd_tombstone_post_link_args_parity() {
        let expected_args = vec![
            "-z".to_string(),
            "dead-reloc-in-nonalloc=.debug_info=0xffffffff".to_string(),
        ];
        let patch_raw = fs::read_to_string(repo_patch_path()).expect("read rustc patch");
        let patch_specs = parse_patch_target_specs(&patch_raw).expect("parse patch specs");
        for (triple, spec) in &patch_specs {
            assert_eq!(
                spec.post_link_args, expected_args,
                "patch target {triple} missing DWARF tombstone post_link_args"
            );
        }

        let tc162_patch = patch_specs
            .get("tricore-tc162-unknown-none-eabi")
            .expect("tc162 in patch");
        let missing_pla_json = r#"{
            "llvm-target": "tricore-unknown-none-eabi",
            "data-layout": "e-m:e-p:32:32-i64:32-f64:32-n32-S64",
            "arch": "tricore",
            "cpu": "tc37x",
            "features": "+tc162,+fpu",
            "target-endian": "little",
            "target-pointer-width": "32",
            "os": "none",
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let parsed = validate_spec_str(missing_pla_json).expect("valid json");
        let errs =
            check_spec_parity("tricore-tc162-unknown-none-eabi", &parsed, tc162_patch).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("post-link-args")),
            "expected post-link-args drift error, got: {errs:?}"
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
            ..SafetyCheckConfig::default()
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
            ..SafetyCheckConfig::default()
        };
        assert_eq!(
            validate_rustc_args(&release_missing, &debug_profile),
            Ok(ValidationOutcome::Passed)
        );

        let integration_profile = SafetyCheckConfig {
            profile: SafetyProfile::Integration,
            allow_no_overflow_checks: false,
            ..SafetyCheckConfig::default()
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
        let dir =
            PrivateTempDir::new("rustauto-targets-test-rsp-basic").expect("create test temp dir");

        // Disallowed flags inside @file override earlier valid CLI flags (last-flag-wins).
        let bad_rsp = write_temp_str(
            &dir,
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
        let target_rsp = write_temp_str(
            &dir,
            "target.rsp",
            "--target\nrh850-g3m-unknown-none-ccrh\n-C\nopt_level=3\n",
        );
        let target_rsp_arg = format!("@{}", target_rsp.display());
        let errs = validate_rustc_args(&[target_rsp_arg.as_str(), "src/lib.rs"], &cfg).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("panic=abort")));
        assert!(errs.iter().any(|e| e.contains("opt-level=3")));

        // Nested response files with valid flags pass and preserve last-flag-wins.
        let inner_rsp = write_temp_str(
            &dir,
            "inner.rsp",
            "-C\npanic=abort\n-C\nopt_level=2\n-C\noverflow_checks=yes\n",
        );
        let outer_rsp = write_temp_str(
            &dir,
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
        let dir =
            PrivateTempDir::new("rustauto-targets-test-rsp-errors").expect("create test temp dir");

        // Missing response file.
        let missing = dir.path().join("does-not-exist.rsp");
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
        let bad_utf8 = write_temp_bytes(&dir, "bad-utf8.rsp", &[0xff, 0xfe, 0x00]);
        let bad_utf8_arg = format!("@{}", bad_utf8.display());
        let errs = validate_rustc_args(&[bad_utf8_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("invalid UTF-8")),
            "expected invalid UTF-8 error, got: {errs:?}"
        );

        // Cyclic response file (a.rsp -> b.rsp -> a.rsp).
        let a_path = dir.path().join("a.rsp");
        let b_path = dir.path().join("b.rsp");
        fs::write(&a_path, format!("@{}\n", b_path.display())).expect("write a.rsp");
        fs::write(&b_path, format!("@{}\n", a_path.display())).expect("write b.rsp");
        let a_arg = format!("@{}", a_path.display());
        let errs = validate_rustc_args(&[a_arg.as_str()], &cfg).unwrap_err();
        assert!(
            errs.iter().any(|e| e.contains("cyclic response file")),
            "expected cyclic response file error, got: {errs:?}"
        );

        // Deeply nested response files exceeding MAX_RESPONSE_FILE_DEPTH.
        let mut prev = write_temp_str(&dir, "depth_leaf.rsp", "-C\npanic=abort\n");
        for idx in 0..=MAX_RESPONSE_FILE_DEPTH {
            prev = write_temp_str(
                &dir,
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
        let huge_rsp = write_temp_str(&dir, "huge.rsp", &many_lines);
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

    #[test]
    fn wrapper_rejects_unapproved_z_flags_and_allows_emit_stack_sizes() {
        let cfg = SafetyCheckConfig::default();

        for bad_z in [
            vec!["-Z", "unstable-options"],
            vec!["-Z", "macro-backtrace"],
            vec!["-Z", "force-unstable-if-unmarked"],
            vec!["-Zsanitizer=address"],
            vec!["-Z"],
        ] {
            let mut args = vec![
                "--target",
                "tricore-tc18-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=0",
            ];
            args.extend(bad_z.iter().copied());
            let errs = validate_rustc_args(&args, &cfg).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.contains("unqualified unstable flag '-Z")),
                "expected -Z allowlist error for {bad_z:?}, got: {errs:?}"
            );
        }

        // Allowed -Z emit-stack-sizes passes in release build.
        let allowed = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit-stack-sizes",
            "src/lib.rs",
        ];
        assert_eq!(
            validate_rustc_args(&allowed, &cfg),
            Ok(ValidationOutcome::Passed)
        );

        // Host build script / std target still bypasses arbitrary -Z flags.
        let host_z = ["-Z", "unstable-options", "build.rs"];
        assert_eq!(
            validate_rustc_args(&host_z, &cfg),
            Ok(ValidationOutcome::Bypassed)
        );
    }

    #[test]
    fn wrapper_enforces_rh850_kb001_warning_and_release_ack() {
        for target in [
            "rh850-g3m-unknown-none-eabi",
            "rh850-g4mh-unknown-none-eabi",
            "rh850-g3m-unknown-none-ccrh",
            "rh850-g4mh-unknown-none-ccrh",
        ] {
            let args = [
                "--target",
                target,
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "-C",
                "overflow-checks=yes",
                "--remap-path-prefix=/work=/src",
                "-Z",
                "emit-stack-sizes",
                "src/lib.rs",
            ];

            // Auto profile passes with KB-001 / KL-01 warning.
            let auto_report = validate_rustc_args_detailed(&args, &SafetyCheckConfig::default());
            assert!(auto_report.is_passed(), "errors={:?}", auto_report.errors);
            assert!(
                auto_report
                    .warnings
                    .iter()
                    .any(|w| w.contains("KB-001") && w.contains("KL-01")),
                "expected KB-001/KL-01 warning for {target}, got: {:?}",
                auto_report.warnings
            );

            // Explicit release profile requires RUSTAUTO_ACK_HOST_ONLY_TARGET=1.
            let rel_no_ack = SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ..SafetyCheckConfig::default()
            };
            let rel_err = validate_rustc_args(&args, &rel_no_ack).unwrap_err();
            assert!(
                rel_err
                    .iter()
                    .any(|e| e.contains("RUSTAUTO_ACK_HOST_ONLY_TARGET=1")),
                "expected RH850 release ack error for {target}, got: {rel_err:?}"
            );

            let rel_with_ack = SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ack_host_only_target: true,
                ..SafetyCheckConfig::default()
            };
            let rel_report = validate_rustc_args_detailed(&args, &rel_with_ack);
            assert!(rel_report.is_passed(), "errors={:?}", rel_report.errors);
            assert!(
                rel_report
                    .active_opt_outs
                    .iter()
                    .any(|o| o == "RUSTAUTO_ACK_HOST_ONLY_TARGET=1"),
                "expected active opt-out in report: {:?}",
                rel_report.active_opt_outs
            );
        }
    }

    #[test]
    fn wrapper_validates_clang_c_and_cxx_safety_flags() {
        let cfg = SafetyCheckConfig::default();

        // Valid C11 release build.
        let c_ok = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc37x",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "src/dsp.c",
            "-o",
            "dsp.o",
        ];
        let report = validate_clang_args_detailed(CompilerKind::ClangC, &c_ok, &cfg);
        assert!(report.is_passed(), "errors={:?}", report.errors);
        assert_eq!(report.outcome, ValidationOutcome::Passed);

        // Valid C++17 release build.
        let cxx_ok = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-Oz",
            "-fno-exceptions",
            "-fno-rtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "src/main.cpp",
            "-o",
            "main.o",
        ];
        let report = validate_clang_args_detailed(CompilerKind::ClangCxx, &cxx_ok, &cfg);
        assert!(report.is_passed(), "errors={:?}", report.errors);

        // Unqualified -O3 and missing C++ / release safety flags fail.
        let cxx_bad = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-O3",
            "-fexceptions",
            "-c",
            "src/main.cpp",
            "-o",
            "main.o",
        ];
        let report = validate_clang_args_detailed(
            CompilerKind::ClangCxx,
            &cxx_bad,
            &SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ..SafetyCheckConfig::default()
            },
        );
        assert!(!report.is_passed());
        assert!(report.errors.iter().any(|e| e.contains("-O3")));
        assert!(report.errors.iter().any(|e| e.contains("-fno-exceptions")));
        assert!(report.errors.iter().any(|e| e.contains("-fno-rtti")));
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("-fstack-size-section"))
        );
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("-ffile-prefix-map"))
        );

        // RH850 Clang release requires KB-001 acknowledgment.
        let rh_c = [
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g4mh",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "src/dsp.c",
        ];
        let rh_report = validate_clang_args_detailed(
            CompilerKind::ClangC,
            &rh_c,
            &SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ..SafetyCheckConfig::default()
            },
        );
        assert!(!rh_report.is_passed());
        assert!(rh_report.warnings.iter().any(|w| w.contains("KB-001")));
        assert!(
            rh_report
                .errors
                .iter()
                .any(|e| e.contains("RUSTAUTO_ACK_HOST_ONLY_TARGET=1"))
        );

        // CMake compiler-ID probe, host builds, version probes, and link-only invocations bypass.
        for bypass_args in [
            vec!["--version"],
            vec!["-O3", "-c", "host.c"],
            vec![
                "--target=tricore-unknown-none-eabi",
                "-O3",
                "-c",
                "CMakeFiles/3.28/CompilerIdC/CMakeCCompilerId.c",
            ],
            vec![
                "--target=tricore-unknown-none-eabi",
                "a.o",
                "b.o",
                "-o",
                "app.elf",
            ],
        ] {
            let r = validate_clang_args_detailed(CompilerKind::ClangC, &bypass_args, &cfg);
            assert_eq!(
                r.outcome,
                ValidationOutcome::Bypassed,
                "expected bypass for {bypass_args:?}"
            );
        }
    }

    #[test]
    fn audit_manifest_writes_deterministic_iso26262_json() {
        let dir = PrivateTempDir::new("rustauto-targets-test-audit-manifest")
            .expect("create test temp dir");
        let manifest_path = dir.path().join("nested").join("audit.json");
        let args = [
            "--target",
            "rh850-g4mh-unknown-none-ccrh",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit-stack-sizes",
            "src/lib.rs",
        ];
        let cfg = SafetyCheckConfig {
            profile: SafetyProfile::Release,
            ack_host_only_target: true,
            ..SafetyCheckConfig::default()
        };
        let report = validate_rustc_args_detailed(&args, &cfg);
        assert!(report.is_passed());

        write_audit_manifest(&manifest_path, "rustc", &report).expect("write first manifest");
        let first = fs::read_to_string(&manifest_path).expect("read first manifest");
        write_audit_manifest(&manifest_path, "rustc", &report).expect("write second manifest");
        let second = fs::read_to_string(&manifest_path).expect("read second manifest");
        assert_eq!(
            first, second,
            "audit manifest must be byte-for-byte deterministic"
        );

        let parsed = parse_json(&first).expect("audit manifest must be valid JSON");
        let obj = parsed.as_object().expect("root JSON object");
        assert_eq!(
            obj.get("schema_version").and_then(JsonValue::as_str),
            Some("1")
        );
        assert_eq!(
            obj.get("target").and_then(JsonValue::as_str),
            Some("rh850-g4mh-unknown-none-ccrh")
        );
        assert_eq!(obj.get("verdict").and_then(JsonValue::as_str), Some("pass"));
        assert_eq!(
            obj.get("safety_profile").and_then(JsonValue::as_str),
            Some("release")
        );
        let compiler_sha = obj
            .get("compiler_sha256")
            .and_then(JsonValue::as_str)
            .expect("compiler_sha256");
        assert_eq!(
            compiler_sha.len(),
            64,
            "expected 64-hex SHA-256: {compiler_sha}"
        );
        let tool_sha = obj
            .get("tool_sha256")
            .and_then(JsonValue::as_str)
            .expect("tool_sha256");
        assert_eq!(tool_sha.len(), 64, "expected 64-hex SHA-256: {tool_sha}");
    }

    #[test]
    fn audit_cache_path_derives_sidecar_next_to_manifest() {
        assert_eq!(
            audit_cache_path(Path::new("/tmp/build/audit.json")),
            PathBuf::from("/tmp/build/.audit.json.cache.json")
        );
        assert_eq!(
            audit_cache_path(Path::new("audit-manifest.json")),
            PathBuf::from(".audit-manifest.json.cache.json")
        );
    }

    #[cfg(unix)]
    fn write_test_script(path: &Path, content: &str) {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    #[test]
    #[cfg(unix)]
    fn audit_sidecar_cache_reuses_digests_skips_version_probes_and_matches_uncached_bytes() {
        use std::os::unix::fs::MetadataExt;

        let dir = PrivateTempDir::new("rustauto-targets-test-audit-cache-hit")
            .expect("create test temp dir");
        let probe_log = dir.path().join("version_probes.log");
        let stub_clang = dir.path().join("clang");
        write_test_script(
            &stub_clang,
            &format!(
                "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo hit >> '{}'\n  echo 'clang version 22.1.8'\n  exit 0\nfi\nexit 0\n",
                probe_log.display()
            ),
        );
        let compiler = stub_clang.to_str().unwrap();

        let pass_args = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "main.c",
        ];
        let fail_args = ["--target=tricore-unknown-none-eabi", "-O3", "-c", "main.c"];
        let cfg = SafetyCheckConfig {
            profile: SafetyProfile::Release,
            ..SafetyCheckConfig::default()
        };
        let pass_report = validate_clang_args_detailed(CompilerKind::ClangC, &pass_args, &cfg);
        let fail_report = validate_clang_args_detailed(CompilerKind::ClangC, &fail_args, &cfg);
        assert!(pass_report.is_passed());
        assert!(!fail_report.is_passed());

        let cached_manifest = dir.path().join("cached_audit.json");
        let uncached_manifest = dir.path().join("uncached_audit.json");
        let cache_file = audit_cache_path(&cached_manifest);

        // First cached write populates the sidecar cache and probes --version once.
        write_audit_manifest_with_cache(&cached_manifest, compiler, &pass_report, true)
            .expect("first cached pass write");
        assert!(cache_file.is_file(), "sidecar cache file must be created");
        let first_inode = fs::metadata(&cached_manifest).unwrap().ino();
        assert_eq!(
            fs::read_to_string(&probe_log).unwrap().lines().count(),
            1,
            "first write must probe --version once"
        );

        // Second cached write with identical report hits the cache and skips manifest rewrite.
        write_audit_manifest_with_cache(&cached_manifest, compiler, &pass_report, true)
            .expect("second cached pass write");
        let second_inode = fs::metadata(&cached_manifest).unwrap().ino();
        assert_eq!(
            first_inode, second_inode,
            "unchanged manifest bytes must skip atomic temp-file rename"
        );
        assert_eq!(
            fs::read_to_string(&probe_log).unwrap().lines().count(),
            1,
            "cache hit must not spawn --version again"
        );

        // Uncached write produces byte-identical manifest for pass verdict and does not create a sidecar.
        write_audit_manifest_with_cache(&uncached_manifest, compiler, &pass_report, false)
            .expect("uncached pass write");
        assert!(
            !audit_cache_path(&uncached_manifest).exists(),
            "uncached mode must not create sidecar cache"
        );
        assert_eq!(
            fs::read(&cached_manifest).unwrap(),
            fs::read(&uncached_manifest).unwrap(),
            "cached and uncached pass manifests must be byte-for-byte identical"
        );
        assert_eq!(
            fs::read_to_string(&probe_log).unwrap().lines().count(),
            2,
            "uncached write must probe --version live"
        );

        // Cached fail verdict reuses sidecar without probing --version and matches uncached fail manifest.
        write_audit_manifest_with_cache(&cached_manifest, compiler, &fail_report, true)
            .expect("cached fail write");
        assert_eq!(
            fs::read_to_string(&probe_log).unwrap().lines().count(),
            2,
            "cached fail verdict must reuse cached compiler version"
        );
        write_audit_manifest_with_cache(&uncached_manifest, compiler, &fail_report, false)
            .expect("uncached fail write");
        assert_eq!(
            fs::read(&cached_manifest).unwrap(),
            fs::read(&uncached_manifest).unwrap(),
            "cached and uncached fail manifests must be byte-for-byte identical"
        );
    }

    #[test]
    #[cfg(unix)]
    fn audit_sidecar_cache_recovers_from_corrupt_json_and_unwritable_cache_path() {
        let dir = PrivateTempDir::new("rustauto-targets-test-audit-cache-fallback")
            .expect("create test temp dir");
        let stub_clang = dir.path().join("clang");
        write_test_script(
            &stub_clang,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.1.8'; exit 0; fi\nexit 0\n",
        );
        let compiler = stub_clang.to_str().unwrap();
        let args = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "main.c",
        ];
        let report = validate_clang_args_detailed(
            CompilerKind::ClangC,
            &args,
            &SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ..SafetyCheckConfig::default()
            },
        );

        // 1. Corrupt/partial sidecar JSON is ignored and replaced cleanly.
        let manifest_a = dir.path().join("corrupt_test.json");
        let cache_a = audit_cache_path(&manifest_a);
        fs::write(&cache_a, "{ truncated json").unwrap();
        write_audit_manifest_with_cache(&manifest_a, compiler, &report, true)
            .expect("must recover from corrupt sidecar cache");
        let expected_sha = sha256::sha256_file(&stub_clang).unwrap();
        let parsed = parse_json(&fs::read_to_string(&manifest_a).unwrap()).unwrap();
        assert_eq!(
            parsed
                .as_object()
                .unwrap()
                .get("compiler_sha256")
                .and_then(JsonValue::as_str),
            Some(expected_sha.as_str())
        );
        assert!(
            parse_json(&fs::read_to_string(&cache_a).unwrap()).is_ok(),
            "corrupt sidecar cache must be repaired with valid JSON"
        );

        // 2. Unwritable sidecar destination (e.g. blocked by a directory) falls back without failing.
        let manifest_b = dir.path().join("unwritable_cache.json");
        let cache_b = audit_cache_path(&manifest_b);
        fs::create_dir_all(&cache_b).unwrap();
        write_audit_manifest_with_cache(&manifest_b, compiler, &report, true)
            .expect("cache persistence failure must never fail manifest write");
        assert_eq!(
            fs::read(&manifest_a).unwrap(),
            fs::read(&manifest_b).unwrap()
        );
    }

    #[test]
    #[cfg(unix)]
    fn audit_sidecar_cache_invalidates_when_compiler_binary_is_modified() {
        let dir = PrivateTempDir::new("rustauto-targets-test-audit-cache-invalidation")
            .expect("create test temp dir");
        let stub_clang = dir.path().join("clang");
        write_test_script(
            &stub_clang,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.1.8'; exit 0; fi\nexit 0\n",
        );
        let compiler = stub_clang.to_str().unwrap();
        let args = [
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "main.c",
        ];
        let report = validate_clang_args_detailed(
            CompilerKind::ClangC,
            &args,
            &SafetyCheckConfig {
                profile: SafetyProfile::Release,
                ..SafetyCheckConfig::default()
            },
        );
        let manifest = dir.path().join("audit.json");

        write_audit_manifest_with_cache(&manifest, compiler, &report, true).unwrap();
        let sha_v1 = sha256::sha256_file(&stub_clang).unwrap();
        let m1 = parse_json(&fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(
            m1.as_object()
                .unwrap()
                .get("compiler_sha256")
                .and_then(JsonValue::as_str),
            Some(sha_v1.as_str())
        );
        assert_eq!(
            m1.as_object()
                .unwrap()
                .get("compiler_version")
                .and_then(JsonValue::as_str),
            Some("clang version 22.1.8")
        );

        // Replace the stub compiler binary with a new version and different length/content.
        let stub_v2_tmp = dir.path().join("clang.v2");
        write_test_script(
            &stub_v2_tmp,
            "#!/bin/sh\n# upgraded toolchain binary\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.2.0'; exit 0; fi\nexit 0\n",
        );
        fs::rename(&stub_v2_tmp, &stub_clang).unwrap();
        let sha_v2 = sha256::sha256_file(&stub_clang).unwrap();
        assert_ne!(sha_v1, sha_v2);

        write_audit_manifest_with_cache(&manifest, compiler, &report, true).unwrap();
        let m2 = parse_json(&fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(
            m2.as_object()
                .unwrap()
                .get("compiler_sha256")
                .and_then(JsonValue::as_str),
            Some(sha_v2.as_str())
        );
        assert_eq!(
            m2.as_object()
                .unwrap()
                .get("compiler_version")
                .and_then(JsonValue::as_str),
            Some("clang version 22.2.0")
        );
    }

    #[test]
    fn wrapper_tokenizes_clang_response_files_with_gnu_rules() {
        let cfg = SafetyCheckConfig::default();
        let dir = PrivateTempDir::new("rustauto-targets-test-clang-rsp-gnu")
            .expect("create test temp dir");

        // Single-line whitespace-separated flags must be tokenized and fail closed on -O3 / -fexceptions.
        let single_line = write_temp_str(
            &dir,
            "flags.rsp",
            "-c --target=tricore-tc162-unknown-none-eabi -O3 -fexceptions\n",
        );
        let single_line_arg = format!("@{}", single_line.display());
        let report = validate_clang_args_detailed(
            CompilerKind::ClangCxx,
            &[single_line_arg.as_str(), "main.c"],
            &cfg,
        );
        assert_eq!(report.outcome, ValidationOutcome::Passed);
        assert!(!report.is_passed(), "expected validation failure");
        assert!(
            report.errors.iter().any(|e| e.contains("-O3")),
            "expected -O3 error, got: {:?}",
            report.errors
        );
        assert!(
            report.errors.iter().any(|e| e.contains("-fno-exceptions")),
            "expected -fno-exceptions error, got: {:?}",
            report.errors
        );
        assert!(
            report.errors.iter().any(|e| e.contains("-fno-rtti")),
            "expected -fno-rtti error, got: {:?}",
            report.errors
        );

        // Quoted paths with spaces, single quotes, and backslash escapes pass cleanly when flags are valid.
        let valid_quoted = write_temp_str(
            &dir,
            "valid.rsp",
            "-c --target=tricore-tc162-unknown-none-eabi -O2 -fno-exceptions -fno-rtti \\\n\
             -fstack-size-section \"-ffile-prefix-map=/my work/dir=/src\" '-DMSG=hello world' -I/opt/my\\ sdk/inc\n",
        );
        let valid_quoted_arg = format!("@{}", valid_quoted.display());
        let report = validate_clang_args_detailed(
            CompilerKind::ClangCxx,
            &[valid_quoted_arg.as_str(), "src/main.cpp"],
            &cfg,
        );
        assert!(
            report.is_passed(),
            "expected quoted valid @rsp to pass, errors={:?}",
            report.errors
        );

        // Mid-line nested @file token must expand and reject disallowed flags.
        let _nested = write_temp_str(&dir, "nested.rsp", "-O3 -fexceptions\n");
        let outer = write_temp_str(
            &dir,
            "outer.rsp",
            "-c --target=tricore-tc162-unknown-none-eabi @nested.rsp\n",
        );
        let outer_arg = format!("@{}", outer.display());
        let report = validate_clang_args_detailed(
            CompilerKind::ClangCxx,
            &[outer_arg.as_str(), "main.cpp"],
            &cfg,
        );
        assert!(!report.is_passed());
        assert!(report.errors.iter().any(|e| e.contains("-O3")));

        // Malformed / unclosed quotes and trailing backslash escapes must fail closed.
        for (name, content, expected_substr) in [
            (
                "unclosed_double.rsp",
                "-c \"--target=tricore-tc162-unknown-none-eabi",
                "unclosed double quote",
            ),
            (
                "unclosed_single.rsp",
                "-c '--target=tricore-tc162-unknown-none-eabi",
                "unclosed single quote",
            ),
            (
                "trailing_backslash.rsp",
                "-c --target=tricore-tc162-unknown-none-eabi\\",
                "trailing backslash",
            ),
        ] {
            let bad = write_temp_str(&dir, name, content);
            let bad_arg = format!("@{}", bad.display());
            let report =
                validate_clang_args_detailed(CompilerKind::ClangC, &[bad_arg.as_str()], &cfg);
            assert!(!report.is_passed(), "expected failure for {name}");
            assert!(
                report.errors.iter().any(|e| e.contains(expected_substr)),
                "expected '{expected_substr}' for {name}, got: {:?}",
                report.errors
            );
        }

        // Cyclic and overly deep/large Clang @rsp files must fail closed.
        let a_path = dir.path().join("cycle_a.rsp");
        let b_path = dir.path().join("cycle_b.rsp");
        fs::write(&a_path, format!("-c @{}\n", b_path.display())).unwrap();
        fs::write(&b_path, format!("@{}\n", a_path.display())).unwrap();
        let cycle_arg = format!("@{}", a_path.display());
        let report =
            validate_clang_args_detailed(CompilerKind::ClangC, &[cycle_arg.as_str()], &cfg);
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("cyclic response file")),
            "expected cyclic error, got: {:?}",
            report.errors
        );

        let many_tokens = "-g ".repeat(MAX_EXPANDED_ARGS + 1);
        let huge = write_temp_str(&dir, "huge_clang.rsp", &many_tokens);
        let huge_arg = format!("@{}", huge.display());
        let report = validate_clang_args_detailed(CompilerKind::ClangC, &[huge_arg.as_str()], &cfg);
        assert!(
            report.errors.iter().any(|e| e.contains("maximum limit")),
            "expected max expanded args error, got: {:?}",
            report.errors
        );
    }

    #[test]
    fn wrapper_restricts_clang_v_and_cmake_probe_bypasses() {
        let cfg = SafetyCheckConfig::default();

        // Compiling invocations with -v or CMakeTmp in flags/non-probe combos must fail closed.
        for bad_args in [
            vec![
                "-v",
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "main.c",
            ],
            vec![
                "-v",
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "main.c",
            ],
            vec![
                "-DMARKER=CMakeTmp",
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "main.c",
            ],
            vec![
                "-D",
                "MARKER=CMakeTmp/probe.c",
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "main.c",
            ],
            vec![
                "-I",
                "/tmp/CMakeTmp/probe.c",
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "main.c",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "build/CMakeFiles/CMakeTmp/probe.c",
                "main.c",
            ],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &bad_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {bad_args:?}"
            );
            assert!(
                report.errors.iter().any(|e| e.contains("-O3")),
                "expected -O3 failure for {bad_args:?}, got: {:?}",
                report.errors
            );
        }

        // Bare -v probes and real CMake probe files must still bypass cleanly.
        for bypass_args in [
            vec!["-v"],
            vec!["--target=tricore-tc162-unknown-none-eabi", "-v"],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "CMakeFiles/3.28/CompilerIdC/CMakeCCompilerId.c",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "CMakeFiles/3.28/CompilerIdCXX/CMakeCXXCompilerId.cpp",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "build/CMakeFiles/CMakeTmp/src.c",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "build/CMakeFiles/CMakeScratch/TryCompile-abc123/test.cpp",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "testCCompiler.c",
            ],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &bypass_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Bypassed,
                "expected bypass for {bypass_args:?}"
            );
        }
    }

    #[test]
    fn wrapper_restricts_rustc_print_bypasses_to_query_only_modes() {
        let cfg = SafetyCheckConfig::default();

        // Compiling --print modes and --print combined with emit flags must fail closed.
        for bad_args in [
            vec![
                "--print=native-static-libs",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "--crate-type=lib",
                "main.rs",
            ],
            vec![
                "--print",
                "native-static-libs",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "--crate-type=lib",
                "main.rs",
            ],
            vec![
                "--print=link-args",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "--crate-type=lib",
                "main.rs",
            ],
            vec![
                "--print=cfg",
                "--print=native-static-libs",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "main.rs",
            ],
            vec![
                "--print=cfg",
                "--emit=obj",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "main.rs",
            ],
            vec![
                "--print",
                "cfg",
                "-o",
                "out.o",
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=3",
                "main.rs",
            ],
        ] {
            let errs = validate_rustc_args(&bad_args, &cfg).unwrap_err();
            assert!(
                errs.iter().any(|e| e.contains("opt-level=3")),
                "expected opt-level=3 error for {bad_args:?}, got: {errs:?}"
            );
        }

        // Legitimate query-only --print probes must still bypass cleanly.
        for bypass_args in [
            vec!["--print=cfg", "--target=tricore-tc162-unknown-none-eabi"],
            vec!["--print", "cfg", "--target=tricore-tc162-unknown-none-eabi"],
            vec![
                "-",
                "--crate-name",
                "___",
                "--print=file-names",
                "--target=tricore-tc162-unknown-none-eabi",
                "--crate-type=rlib",
            ],
            vec!["--print=sysroot"],
            vec![
                "--print=target-libdir",
                "--target=tricore-tc162-unknown-none-eabi",
            ],
            vec!["--print=host-tuple"],
            vec!["-vV"],
        ] {
            assert_eq!(
                validate_rustc_args(&bypass_args, &cfg),
                Ok(ValidationOutcome::Bypassed),
                "expected bypass for {bypass_args:?}"
            );
        }
    }

    #[test]
    fn safety_check_blocks_bypass_gaps() {
        // Prefixed compiler names.
        assert_eq!(CompilerKind::detect("tricore-clang"), CompilerKind::ClangC);
        assert_eq!(
            CompilerKind::detect("rh850-clang++"),
            CompilerKind::ClangCxx
        );
        // Bare clang safety targets.
        assert!(is_clang_safety_target("tricore"));
        assert!(is_clang_safety_target("rh850"));

        // Custom .json filename with tricore arch must still be treated as safety target.
        let tmp = std::env::temp_dir().join(format!(
            "rustauto-targets-custom-json-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let spec_path = tmp.join("my_ecu.json");
        fs::write(&spec_path, r#"{"arch":"tricore","os":"none"}"#).unwrap();
        assert!(is_safety_target(spec_path.to_str().unwrap()));
        let _ = fs::remove_dir_all(&tmp);

        let cfg = SafetyCheckConfig {
            profile: SafetyProfile::Debug,
            ..SafetyCheckConfig::default()
        };
        // Mixed --crate-type=proc-macro,bin must NOT bypass validation.
        let err = validate_rustc_args(
            &[
                "--target=tricore-tc162-unknown-none-eabi",
                "--crate-type=proc-macro,bin",
            ],
            &cfg,
        )
        .unwrap_err();
        assert!(err.iter().any(|e| e.contains("panic=abort")), "err={err:?}");

        // Disallowed +simd override via -C target-feature.
        let simd_err = validate_rustc_args(
            &[
                "--target=rh850-g4mh-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "target-feature=+simd",
            ],
            &cfg,
        )
        .unwrap_err();
        assert!(
            simd_err.iter().any(|e| e.contains("+simd")),
            "simd_err={simd_err:?}"
        );

        // Unsupported -C target-cpu override.
        let cpu_err = validate_rustc_args(
            &[
                "--target=tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "target-cpu=invalid_cpu",
            ],
            &cfg,
        )
        .unwrap_err();
        assert!(
            cpu_err.iter().any(|e| e.contains("invalid_cpu")),
            "cpu_err={cpu_err:?}"
        );
    }

    #[test]
    fn write_audit_manifest_with_cache_handles_concurrent_writers() {
        let td = PrivateTempDir::new("rustauto-targets-test-audit-concurrent")
            .expect("create test temp dir");
        let manifest_path = td.path().join("audit.json");
        let cache_path = audit_cache_path(&manifest_path);
        let lock_path = td.path().join("audit.json.lock");
        let cache_lock_path = td.path().join("audit.json.cache.json.lock");
        let fake_cc = write_temp_str(&td, "fake-cc.sh", "#!/bin/sh\necho fake-cc 1.0\n");

        let handles: Vec<_> = (0..6)
            .map(|i| {
                let mpath = manifest_path.clone();
                let cc = fake_cc.to_string_lossy().into_owned();
                std::thread::spawn(move || {
                    let report = ValidationReport {
                        outcome: ValidationOutcome::Passed,
                        compiler_kind: CompilerKind::ClangC,
                        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
                        safety_profile: SafetyProfile::Release,
                        effective_profile: "release",
                        validated_flags: vec![format!("-DWORKER={i}")],
                        active_opt_outs: Vec::new(),
                        warnings: Vec::new(),
                        errors: Vec::new(),
                    };
                    write_audit_manifest_with_cache(&mpath, &cc, &report, true)
                })
            })
            .collect();

        for h in handles {
            h.join().expect("thread join").expect("manifest write");
        }

        let manifest_text = fs::read_to_string(&manifest_path).expect("read manifest");
        let parsed = parse_json(&manifest_text).expect("valid manifest json");
        assert!(parsed.as_object().is_some());
        let cache_text = fs::read_to_string(&cache_path).expect("read cache");
        let parsed_cache = parse_json(&cache_text).expect("valid cache json");
        assert!(parsed_cache.as_object().is_some());
        assert!(!lock_path.exists());
        assert!(!cache_lock_path.exists());
    }

    #[test]
    fn wrapper_consumes_rustc_option_values_before_query_bypass_checks() {
        let cfg = SafetyCheckConfig::default();

        // Option values matching query flags must be consumed by their preceding option,
        // never triggering ValidationOutcome::Bypassed.
        for (flag, val) in [
            ("-L", "-V"),
            ("--cfg", "-h"),
            ("-l", "--version"),
            ("--extern", "-vV"),
            ("--crate-name", "--help"),
            ("--sysroot", "-V"),
            ("-A", "-h"),
            ("-W", "-V"),
            ("-D", "--version"),
            ("-F", "-h"),
            ("--cap-lints", "-V"),
            ("--edition", "-h"),
            ("--error-format", "-V"),
            ("--color", "--help"),
            ("--json", "-V"),
            ("--diagnostic-width", "-h"),
            ("--check-cfg", "-V"),
            ("--remap-path-scope", "-h"),
        ] {
            let args = [
                flag,
                val,
                "--target",
                "tricore-tc162-unknown-none-eabi",
                "-C",
                "panic=unwind",
                "-C",
                "opt-level=3",
                "--crate-type",
                "lib",
                "lib.rs",
            ];
            let report = validate_rustc_args_detailed(&args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {flag} {val}"
            );
            assert!(
                report.errors.iter().any(|e| e.contains("panic=abort")),
                "expected panic=abort error for {flag} {val}, got: {:?}",
                report.errors
            );
            assert!(
                report.errors.iter().any(|e| e.contains("opt-level=3")),
                "expected opt-level=3 error for {flag} {val}, got: {:?}",
                report.errors
            );
        }

        // Query flags combined with a safety target and compilation inputs or emit flags
        // must NOT bypass validation.
        for bad_args in [
            vec![
                "--target",
                "tricore-tc162-unknown-none-eabi",
                "-V",
                "-C",
                "panic=unwind",
                "-C",
                "opt-level=3",
                "lib.rs",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "--help",
                "--emit=obj",
                "-C",
                "opt-level=3",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "--explain",
                "E0382",
                "-C",
                "panic=unwind",
                "-o",
                "out.o",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-vV",
                "-oout.o",
                "-C",
                "opt-level=3",
            ],
        ] {
            let report = validate_rustc_args_detailed(&bad_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {bad_args:?}"
            );
            assert!(
                !report.errors.is_empty(),
                "expected validation errors for {bad_args:?}"
            );
        }

        // Missing value on value-taking options must fail closed.
        for missing_val_args in [
            vec!["-L"],
            vec!["--cfg"],
            vec!["--explain"],
            vec!["--target"],
            vec!["-C"],
            vec!["--target=tricore-tc162-unknown-none-eabi", "-L"],
        ] {
            let report = validate_rustc_args_detailed(&missing_val_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "missing value must fail closed for {missing_val_args:?}"
            );
            assert!(
                report
                    .errors
                    .iter()
                    .any(|e| e.contains("missing its required value")),
                "expected missing value error for {missing_val_args:?}, got: {:?}",
                report.errors
            );
        }

        // Response-file expansion must feed into the same option-value skipping logic.
        let td = PrivateTempDir::new("rustauto-targets-test-rustc-rsp-option-bypass")
            .expect("create test temp dir");
        let rsp_path = write_temp_str(
            &td,
            "args.rsp",
            "-L\n-V\n--target\ntricore-tc162-unknown-none-eabi\n-C\npanic=unwind\n-C\nopt-level=3\nlib.rs\n",
        );
        let rsp_arg = format!("@{}", rsp_path.display());
        let rsp_report = validate_rustc_args_detailed(&[rsp_arg.as_str()], &cfg);
        assert_eq!(rsp_report.outcome, ValidationOutcome::Passed);
        assert!(
            rsp_report.errors.iter().any(|e| e.contains("opt-level=3")),
            "expected opt-level=3 error from response file, got: {:?}",
            rsp_report.errors
        );

        // Legitimate standalone queries and attached option forms must still bypass cleanly.
        for bypass_args in [
            vec!["-vV"],
            vec!["-V"],
            vec!["--version"],
            vec!["-h"],
            vec!["--help"],
            vec!["--explain", "E0382"],
            vec!["--explain=E0382"],
            vec!["--print", "cfg"],
            vec!["-L/tmp/libs", "-V"],
        ] {
            assert_eq!(
                validate_rustc_args(&bypass_args, &cfg),
                Ok(ValidationOutcome::Bypassed),
                "expected bypass for {bypass_args:?}"
            );
        }
    }

    #[test]
    fn wrapper_consumes_clang_option_values_before_query_bypass_checks() {
        let cfg = SafetyCheckConfig::default();

        // Option values matching query flags must be consumed by their preceding option,
        // never triggering ValidationOutcome::Bypassed.
        for (flag, val) in [
            ("-F", "-E"),
            ("--param", "-V"),
            ("-iprefix", "--version"),
            ("-iwithprefix", "-h"),
            ("-iwithprefixbefore", "--help"),
            ("-iframework", "-E"),
            ("--include", "-V"),
            ("-include-pch", "-E"),
            ("-dependency-file", "-V"),
            ("-serialize-diagnostics", "-E"),
            ("-idirafter", "--version"),
            ("-ivfsoverlay", "-E"),
            ("-target-cpu", "-V"),
            ("-working-directory", "-E"),
            ("-resource-dir", "-V"),
        ] {
            let args = [
                "--target=tricore-unknown-none-eabi",
                flag,
                val,
                "-O3",
                "-c",
                "test.c",
                "-o",
                "test.o",
            ];
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {flag} {val}"
            );
            assert!(
                report.errors.iter().any(|e| e.contains("-O3")),
                "expected -O3 error for {flag} {val}, got: {:?}",
                report.errors
            );
        }

        // Bare -dM without -E still compiles in Clang and must not bypass validation.
        let bare_dm = [
            "--target=tricore-unknown-none-eabi",
            "-dM",
            "-O3",
            "-c",
            "test.c",
            "-o",
            "test.o",
        ];
        let dm_report = validate_clang_args_detailed(CompilerKind::ClangC, &bare_dm, &cfg);
        assert_eq!(dm_report.outcome, ValidationOutcome::Passed);
        assert!(
            dm_report.errors.iter().any(|e| e.contains("-O3")),
            "expected -O3 error for bare -dM, got: {:?}",
            dm_report.errors
        );

        // Missing value on value-taking options must fail closed.
        for missing_val_args in [
            vec!["-F"],
            vec!["--param"],
            vec!["--target"],
            vec!["-x"],
            vec!["--target=tricore-unknown-none-eabi", "-include-pch"],
            vec!["--version", "-F"],
        ] {
            let report =
                validate_clang_args_detailed(CompilerKind::ClangC, &missing_val_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "missing value must fail closed for {missing_val_args:?}"
            );
            assert!(
                report
                    .errors
                    .iter()
                    .any(|e| e.contains("missing its required value")),
                "expected missing value error for {missing_val_args:?}, got: {:?}",
                report.errors
            );
        }

        // Response-file expansion must feed into the same option-value skipping logic.
        let td = PrivateTempDir::new("rustauto-targets-test-clang-rsp-option-bypass")
            .expect("create test temp dir");
        let rsp_path = write_temp_str(
            &td,
            "clang.rsp",
            "--target=tricore-unknown-none-eabi -F -E -O3 -c test.c -o test.o\n",
        );
        let rsp_arg = format!("@{}", rsp_path.display());
        let rsp_report =
            validate_clang_args_detailed(CompilerKind::ClangC, &[rsp_arg.as_str()], &cfg);
        assert_eq!(rsp_report.outcome, ValidationOutcome::Passed);
        assert!(
            rsp_report.errors.iter().any(|e| e.contains("-O3")),
            "expected -O3 error from response file, got: {:?}",
            rsp_report.errors
        );

        // Legitimate queries and attached option forms must continue to bypass cleanly.
        for bypass_args in [
            vec!["--version"],
            vec!["-E", "-dM", "-x", "c", "/dev/null"],
            vec![
                "--target=tricore-unknown-none-eabi",
                "-E",
                "-dM",
                "-x",
                "c",
                "/dev/null",
            ],
            vec!["-F/tmp/frameworks", "-E", "test.c"],
            vec!["--param=foo=1", "--version"],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &bypass_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Bypassed,
                "expected bypass for {bypass_args:?}"
            );
        }
    }

    #[test]
    fn lock_backoff_duration_grows_exponentially_and_caps_with_jitter() {
        let d0 = lock_backoff_duration(0, 42);
        let d1 = lock_backoff_duration(1, 42);
        let d2 = lock_backoff_duration(2, 42);
        let d3 = lock_backoff_duration(3, 42);
        let d4 = lock_backoff_duration(4, 42);
        let d10 = lock_backoff_duration(10, 42);

        assert!(d0 >= std::time::Duration::from_micros(1_000));
        assert!(d0 < std::time::Duration::from_micros(1_250));
        assert!(d1 >= std::time::Duration::from_micros(2_000));
        assert!(d1 < std::time::Duration::from_micros(2_500));
        assert!(d2 >= std::time::Duration::from_micros(4_000));
        assert!(d2 < std::time::Duration::from_micros(5_000));
        assert!(d3 >= std::time::Duration::from_micros(8_000));
        assert!(d3 < std::time::Duration::from_micros(10_000));
        assert!(d4 >= std::time::Duration::from_micros(16_000));
        assert!(d4 < std::time::Duration::from_micros(18_000));
        assert!(d10 >= std::time::Duration::from_micros(16_000));
        assert!(d10 < std::time::Duration::from_micros(18_000));
    }

    #[test]
    fn warm_manifest_write_skips_lockfile_when_bytes_match() {
        let td = PrivateTempDir::new("rustauto-targets-test-audit-warm-lockfree")
            .expect("create test temp dir");
        let manifest_path = td.path().join("audit.json");
        let cache_path = audit_cache_path(&manifest_path);
        let fake_cc = write_temp_str(&td, "fake-cc.sh", "#!/bin/sh\necho fake-cc 1.0\n");
        let cc = fake_cc.to_string_lossy().into_owned();
        let report = ValidationReport {
            outcome: ValidationOutcome::Passed,
            compiler_kind: CompilerKind::ClangC,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            safety_profile: SafetyProfile::Release,
            effective_profile: "release",
            validated_flags: vec!["-O2".to_string()],
            active_opt_outs: Vec::new(),
            warnings: Vec::new(),
            errors: Vec::new(),
        };

        write_audit_manifest_with_cache(&manifest_path, &cc, &report, true)
            .expect("cold manifest write");

        // Hold both lockfiles to prove the warm path returns immediately without locking.
        let manifest_lock = AuditFileLock::acquire(&manifest_path).expect("acquire manifest lock");
        let cache_lock = AuditFileLock::acquire(&cache_path).expect("acquire cache lock");

        let start = std::time::Instant::now();
        write_audit_manifest_with_cache(&manifest_path, &cc, &report, true)
            .expect("warm manifest write");
        assert!(
            start.elapsed() < std::time::Duration::from_millis(500),
            "warm path should not wait on held lockfiles (elapsed={:?})",
            start.elapsed()
        );

        drop(cache_lock);
        drop(manifest_lock);

        // Lock acquisition timeout returns None cleanly instead of clobbering.
        let held = AuditFileLock::acquire(&manifest_path).expect("hold manifest lock");
        assert!(
            AuditFileLock::acquire_with_timeout(
                &manifest_path,
                std::time::Duration::from_millis(30)
            )
            .is_none(),
            "expected lock timeout when held by another owner"
        );
        drop(held);
    }

    #[test]
    fn wrapper_tracks_clang_x_language_positionally_per_input() {
        let cfg = SafetyCheckConfig::default();

        // Trailing -x assembler (or -x assembler-with-cpp) after a C file must NOT bypass validation.
        for bad_c_args in [
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "safety.c",
                "-x",
                "assembler",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "safety.c",
                "-xassembler",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "safety.c",
                "-x",
                "assembler-with-cpp",
                "startup.S",
            ],
            // Mixed assembly followed by -x none resets to extension detection for safety.c.
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "-x",
                "assembler",
                "startup.s",
                "-x",
                "none",
                "safety.c",
            ],
            // Standard input '-' following -x c must be validated.
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-x",
                "c",
                "-",
            ],
            // '--' ends option parsing while preserving active_lang for trailing filenames.
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "-x",
                "c",
                "--",
                "-unusual-input.txt",
            ],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &bad_c_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {bad_c_args:?}"
            );
            assert!(
                report.errors.iter().any(|e| e.contains("-O3")),
                "expected -O3 error for {bad_c_args:?}, got: {:?}",
                report.errors
            );
        }

        // Trailing -x c after safety.cpp must NOT disable C++ -fno-exceptions / -fno-rtti checks.
        for bad_cxx_args in [
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O2",
                "-fstack-size-section",
                "-ffile-prefix-map=/work=/src",
                "-c",
                "safety.cpp",
                "-x",
                "c",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O2",
                "-fstack-size-section",
                "-ffile-prefix-map=/work=/src",
                "-c",
                "-x",
                "c++",
                "-",
            ],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &bad_cxx_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Passed,
                "must not bypass for {bad_cxx_args:?}"
            );
            assert!(
                report.errors.iter().any(|e| e.contains("-fno-exceptions")),
                "expected -fno-exceptions error for {bad_cxx_args:?}, got: {:?}",
                report.errors
            );
            assert!(
                report.errors.iter().any(|e| e.contains("-fno-rtti")),
                "expected -fno-rtti error for {bad_cxx_args:?}, got: {:?}",
                report.errors
            );
        }

        // Explicit -x c with clang++ on a C file does not require C++ flags.
        let clangxx_as_c = [
            "--target=tricore-tc162-unknown-none-eabi",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "-x",
            "c",
            "safety.c",
        ];
        let report = validate_clang_args_detailed(CompilerKind::ClangCxx, &clangxx_as_c, &cfg);
        assert!(
            report.is_passed(),
            "clang++ -x c safety.c should pass without C++ flags, errors={:?}",
            report.errors
        );

        // Pure assembly invocations must continue to bypass cleanly.
        for pure_asm_args in [
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "-x",
                "assembler",
                "startup.s",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "-x",
                "assembler-with-cpp",
                "startup.S",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "startup.s",
            ],
            vec![
                "--target=tricore-tc162-unknown-none-eabi",
                "-O3",
                "-c",
                "-x",
                "assembler",
                "--",
                "startup.s",
            ],
        ] {
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &pure_asm_args, &cfg);
            assert_eq!(
                report.outcome,
                ValidationOutcome::Bypassed,
                "expected pure assembly bypass for {pure_asm_args:?}"
            );
        }
    }

    #[test]
    fn rustc_safety_check_allowlists_valid_stack_protector_and_rejects_invalid() {
        let cfg = SafetyCheckConfig::default();
        for mode in ["basic", "strong", "all"] {
            let z_val = format!("stack-protector={mode}");
            let args = [
                "--target",
                "tricore-tc18-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=2",
                "-C",
                "overflow-checks=yes",
                "--remap-path-prefix=/work=/src",
                "-Z",
                "emit-stack-sizes",
                "-Z",
                z_val.as_str(),
                "src/lib.rs",
            ];
            let report = validate_rustc_args_detailed(&args, &cfg);
            assert!(
                report.errors.is_empty(),
                "expected -Z {z_val} to pass, got: {:?}",
                report.errors
            );
            assert!(
                report
                    .validated_flags
                    .contains(&format!("-Z stack-protector={mode}")),
                "expected active -Z stack-protector={mode} in validated_flags: {:?}",
                report.validated_flags
            );
        }

        // -Z stack-protector=none is accepted and clears any earlier active mode.
        let none_args = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=0",
            "-Zstack-protector=strong",
            "-Zstack_protector=none",
            "src/lib.rs",
        ];
        let none_report = validate_rustc_args_detailed(&none_args, &cfg);
        assert!(
            none_report.errors.is_empty(),
            "expected -Z stack-protector=none to pass, got: {:?}",
            none_report.errors
        );
        assert!(
            !none_report
                .validated_flags
                .iter()
                .any(|f| f.starts_with("-Z stack-protector=")),
            "expected inactive stack-protector not to be recorded: {:?}",
            none_report.validated_flags
        );

        // Invalid or bare -Z stack-protector values are rejected.
        for bad in [
            "stack-protector",
            "stack-protector=invalid",
            "stack-protector=",
        ] {
            let bad_args = [
                "--target",
                "tricore-tc18-unknown-none-eabi",
                "-C",
                "panic=abort",
                "-C",
                "opt-level=0",
                "-Z",
                bad,
                "src/lib.rs",
            ];
            let bad_report = validate_rustc_args_detailed(&bad_args, &cfg);
            assert!(
                bad_report
                    .errors
                    .iter()
                    .any(|e| e.contains("unqualified unstable flag")
                        && e.contains("stack-protector")),
                "expected invalid -Z {bad} to be rejected, got: {:?}",
                bad_report.errors
            );
        }

        // Audit manifest records active -Z stack-protector=strong.
        let td = PrivateTempDir::new("audit-ssp-rustc").expect("create test temp dir");
        let manifest_path = td.path().join("audit.json");
        let fake_rustc = write_temp_str(&td, "fake-rustc.sh", "#!/bin/sh\necho fake-rustc 1.0\n");
        let rustc = fake_rustc.to_string_lossy().into_owned();
        let strong_args = [
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "-C",
            "overflow-checks=yes",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit-stack-sizes",
            "-Z",
            "stack-protector=strong",
            "src/lib.rs",
        ];
        let strong_report = validate_rustc_args_detailed(&strong_args, &cfg);
        write_audit_manifest_with_cache(&manifest_path, &rustc, &strong_report, false)
            .expect("write audit manifest");
        let json = fs::read_to_string(&manifest_path).expect("read audit manifest");
        assert!(
            json.contains("\"-Z stack-protector=strong\""),
            "expected -Z stack-protector=strong in audit manifest JSON:\n{json}"
        );
    }

    #[test]
    fn clang_safety_check_tracks_stack_protector_modes() {
        let cfg = SafetyCheckConfig::default();
        for flag in [
            "-fstack-protector",
            "-fstack-protector-strong",
            "-fstack-protector-all",
        ] {
            let args = [
                "--target=tricore-unknown-none-eabi",
                "-O2",
                "-fstack-size-section",
                "-ffile-prefix-map=/work=/src",
                flag,
                "-c",
                "main.c",
            ];
            let report = validate_clang_args_detailed(CompilerKind::ClangC, &args, &cfg);
            assert!(
                report.errors.is_empty(),
                "expected {flag} to pass, got: {:?}",
                report.errors
            );
            assert!(
                report.validated_flags.contains(&flag.to_string()),
                "expected {flag} in validated_flags: {:?}",
                report.validated_flags
            );
        }

        // Last flag wins: -fno-stack-protector clears an earlier -fstack-protector-strong.
        let disabled_args = [
            "--target=rh850-unknown-none-eabi",
            "-O0",
            "-fstack-protector-strong",
            "-fno-stack-protector",
            "-c",
            "startup.c",
        ];
        let disabled_report =
            validate_clang_args_detailed(CompilerKind::ClangC, &disabled_args, &cfg);
        assert!(
            disabled_report.errors.is_empty(),
            "expected -fno-stack-protector to pass, got: {:?}",
            disabled_report.errors
        );
        assert!(
            !disabled_report
                .validated_flags
                .iter()
                .any(|f| f.contains("stack-protector")),
            "expected -fno-stack-protector to omit active flag: {:?}",
            disabled_report.validated_flags
        );

        // Re-enabling after -fno-stack-protector records the active mode.
        let reenabled_args = [
            "--target=tricore-unknown-none-eabi",
            "-O0",
            "-fno-stack-protector",
            "-fstack-protector-strong",
            "-c",
            "app.c",
        ];
        let reenabled_report =
            validate_clang_args_detailed(CompilerKind::ClangC, &reenabled_args, &cfg);
        assert!(reenabled_report.errors.is_empty());
        assert!(
            reenabled_report
                .validated_flags
                .contains(&"-fstack-protector-strong".to_string())
        );
    }
}
