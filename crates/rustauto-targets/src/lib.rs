pub mod json;

use json::{parse_json, JsonValue};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSpec {
    pub llvm_target: String,
    pub arch: Architecture,
    pub cpu: String,
    pub cpu_profile: CpuProfile,
    pub vendor_toolchain: VendorToolchain,
    pub data_layout: String,
    pub features: String,
    pub max_atomic_width: i64,
}

pub fn load_and_validate_spec(path: &Path) -> Result<TargetSpec, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed to read target spec {}: {e}", path.display()))?;
    validate_spec_str(&raw)
}

pub fn validate_spec_str(raw: &str) -> Result<TargetSpec, String> {
    let parsed = parse_json(raw)?;
    let obj = parsed
        .as_object()
        .ok_or_else(|| "target spec root must be a JSON object".to_string())?;

    let llvm_target = require_str(obj, "llvm-target")?.to_string();
    let arch_str = require_str(obj, "arch")?;
    let cpu = require_str(obj, "cpu")?.to_string();
    let data_layout = require_str(obj, "data-layout")?.to_string();
    let features = require_str(obj, "features")?.to_string();

    let endian = require_str(obj, "target-endian")?;
    if endian != "little" {
        return Err(format!("target-endian must be 'little', got '{endian}'"));
    }

    let ptr_width = require_str(obj, "target-pointer-width")?;
    if ptr_width != "32" {
        return Err(format!(
            "target-pointer-width must be '32', got '{ptr_width}'"
        ));
    }

    let panic_strategy = require_str(obj, "panic-strategy")?;
    if panic_strategy != "abort" {
        return Err(format!(
            "commercial safety policy requires panic-strategy == 'abort', got '{panic_strategy}'"
        ));
    }

    let reloc_model = require_str(obj, "relocation-model")?;
    if reloc_model != "static" {
        return Err(format!(
            "relocation-model must be 'static', got '{reloc_model}'"
        ));
    }

    let max_atomic_width = obj
        .get("max-atomic-width")
        .and_then(JsonValue::as_i64)
        .ok_or_else(|| "missing or non-integer 'max-atomic-width'".to_string())?;
    if max_atomic_width != 32 {
        return Err(format!(
            "max-atomic-width must be 32, got {max_atomic_width}"
        ));
    }

    let (arch, cpu_profile, vendor_toolchain) = match (arch_str, cpu.as_str()) {
        ("tricore", "tc27x" | "tc37x") => (
            Architecture::TriCore,
            CpuProfile::Tc162,
            VendorToolchain::InfineonTaskingAds,
        ),
        ("tricore", "tc49x") => (
            Architecture::TriCore,
            CpuProfile::Tc18,
            VendorToolchain::InfineonTaskingAds,
        ),
        ("rh850", "rh850g3m" | "rh850g3kh") => (
            Architecture::Rh850,
            CpuProfile::G3m,
            VendorToolchain::RenesasCcRh,
        ),
        ("rh850", "rh850g4mh") => (
            Architecture::Rh850,
            CpuProfile::G4mh,
            VendorToolchain::RenesasCcRh,
        ),
        _ => {
            return Err(format!(
                "unsupported arch/cpu combination: arch='{arch_str}', cpu='{cpu}'"
            ))
        }
    };

    Ok(TargetSpec {
        llvm_target,
        arch,
        cpu,
        cpu_profile,
        vendor_toolchain,
        data_layout,
        features,
        max_atomic_width,
    })
}

fn require_str<'a>(obj: &'a BTreeMap<String, JsonValue>, key: &str) -> Result<&'a str, String> {
    obj.get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("missing or non-string field '{key}'"))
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

            if let Some(rest) = line.strip_prefix(PREFIX) {
                if let Some(file_part) = rest.split_whitespace().next() {
                    if let Some(stem) = file_part.strip_suffix(SUFFIX) {
                        if stem.ends_with("_unknown_none_eabi") {
                            current_triple = Some(stem.replace('_', "-"));
                        }
                    }
                }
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
        return Err("no *-unknown-none-eabi target specs found in patch".to_string());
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

pub fn is_safety_target(target: &str) -> bool {
    let normalized = if target.ends_with(".json") {
        Path::new(target)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(target)
    } else {
        target
    };
    normalized.ends_with("-unknown-none-eabi")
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
        match key {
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
        if key == "emit-stack-sizes" {
            emit_stack_sizes = match val {
                Some(v) => parse_rustc_bool(v).unwrap_or(false),
                None => true,
            };
        }
    };

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_ref();

        if matches!(
            arg,
            "-vV" | "-V" | "--version" | "-h" | "--help" | "--print" | "--explain"
        ) || arg.starts_with("--print=")
            || arg.starts_with("--explain=")
        {
            return Ok(ValidationOutcome::Bypassed);
        }

        if arg == "--target" {
            if let Some(next) = args.get(i + 1) {
                target = Some(next.as_ref().to_string());
                i += 2;
                continue;
            }
        } else if let Some(val) = arg.strip_prefix("--target=") {
            target = Some(val.to_string());
        } else if arg == "--crate-type" {
            if let Some(next) = args.get(i + 1) {
                if next.as_ref().split(',').any(|t| t == "proc-macro") {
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
            if let Some(next) = args.get(i + 1) {
                apply_codegen(next.as_ref());
                i += 2;
                continue;
            }
        } else if let Some(opt) = arg.strip_prefix("-C") {
            apply_codegen(opt);
        } else if let Some(opt) = arg.strip_prefix("--codegen=") {
            apply_codegen(opt);
        } else if arg == "-Z" {
            if let Some(next) = args.get(i + 1) {
                apply_z(next.as_ref());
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
            if args.get(i + 1).is_some() {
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
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
    }

    fn repo_targets_dir() -> PathBuf {
        repo_root().join("targets")
    }

    fn repo_patch_path() -> PathBuf {
        repo_root().join("patches").join("rust-1.100-rustauto.patch")
    }

    #[test]
    fn validate_all_repository_target_specs() {
        let dir = repo_targets_dir();
        let expected = [
            ("tricore-tc162-unknown-none-eabi.json", Architecture::TriCore, CpuProfile::Tc162),
            ("tricore-tc18-unknown-none-eabi.json", Architecture::TriCore, CpuProfile::Tc18),
            ("rh850-g3m-unknown-none-eabi.json", Architecture::Rh850, CpuProfile::G3m),
            ("rh850-g4mh-unknown-none-eabi.json", Architecture::Rh850, CpuProfile::G4mh),
        ];

        for (file, exp_arch, exp_profile) in expected {
            let spec = load_and_validate_spec(&dir.join(file))
                .unwrap_or_else(|e| panic!("failed to validate {file}: {e}"));
            assert_eq!(spec.arch, exp_arch);
            assert_eq!(spec.cpu_profile, exp_profile);
            assert_eq!(spec.max_atomic_width, 32);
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
            "panic-strategy": "unwind",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let err = validate_spec_str(bad).unwrap_err();
        assert!(err.contains("abort"), "unexpected error: {err}");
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
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let err = validate_spec_str(bad).unwrap_err();
        assert!(err.contains("little"), "unexpected error: {err}");
    }

    #[test]
    fn repository_specs_match_rustc_patch() {
        let checked = check_specs_against_patch(&repo_targets_dir(), &repo_patch_path())
            .unwrap_or_else(|errs| panic!("spec parity check failed:\n{}", errs.join("\n")));
        assert_eq!(checked.len(), 4);
        assert!(checked.contains(&"tricore-tc18-unknown-none-eabi".to_string()));
        assert!(checked.contains(&"rh850-g4mh-unknown-none-eabi".to_string()));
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
            "panic-strategy": "abort",
            "relocation-model": "static",
            "max-atomic-width": 32
        }"#;
        let drifted = validate_spec_str(drifted_json).expect("valid standalone json");
        let errs = check_spec_parity("tricore-tc18-unknown-none-eabi", &drifted, tc18_patch)
            .unwrap_err();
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
}
