pub mod catalog;
pub mod json;

use catalog::{allowed_arch_cpu_summary, lookup_arch_cpu};
use json::{parse_json, JsonValue};
use std::collections::BTreeMap;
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
    Io {
        path: String,
        message: String,
    },
    JsonParse {
        message: String,
    },
    InvalidRoot {
        expected: String,
        actual: String,
    },
    Validation {
        violations: Vec<FieldViolation>,
    },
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

    if let Some(endian) = require_str(obj, "target-endian", &mut violations) {
        if endian != "little" {
            violations.push(FieldViolation {
                field: "target-endian".to_string(),
                expected: "little".to_string(),
                actual: endian.to_string(),
                message: "target-endian must be 'little'".to_string(),
            });
        }
    }

    if let Some(ptr_width) = require_str(obj, "target-pointer-width", &mut violations) {
        if ptr_width != "32" {
            violations.push(FieldViolation {
                field: "target-pointer-width".to_string(),
                expected: "32".to_string(),
                actual: ptr_width.to_string(),
                message: "target-pointer-width must be '32'".to_string(),
            });
        }
    }

    let os = require_str(obj, "os", &mut violations);
    match options.profile {
        ValidationProfile::SafetyNoStd => {
            if let Some(os_val) = os {
                if os_val != "none" {
                    violations.push(FieldViolation {
                        field: "os".to_string(),
                        expected: "none".to_string(),
                        actual: os_val.to_string(),
                        message: "SafetyNoStd profile requires os == 'none'".to_string(),
                    });
                }
            }
        }
        ValidationProfile::StdUnwind => {
            if let Some(os_val) = os {
                if os_val != "rustauto" {
                    violations.push(FieldViolation {
                        field: "os".to_string(),
                        expected: "rustauto".to_string(),
                        actual: os_val.to_string(),
                        message: "StdUnwind profile requires os == 'rustauto'".to_string(),
                    });
                }
            }
        }
    }

    let panic_strategy = require_str(obj, "panic-strategy", &mut violations);
    match options.profile {
        ValidationProfile::SafetyNoStd => {
            if let Some(ps) = panic_strategy {
                if ps != "abort" {
                    violations.push(FieldViolation {
                        field: "panic-strategy".to_string(),
                        expected: "abort".to_string(),
                        actual: ps.to_string(),
                        message: "SafetyNoStd profile requires panic-strategy == 'abort'"
                            .to_string(),
                    });
                }
            }
        }
        ValidationProfile::StdUnwind => {
            if let Some(ps) = panic_strategy {
                if ps != "unwind" && ps != "abort" {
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
    }

    if let Some(reloc_model) = require_str(obj, "relocation-model", &mut violations) {
        if reloc_model != "static" {
            violations.push(FieldViolation {
                field: "relocation-model".to_string(),
                expected: "static".to_string(),
                actual: reloc_model.to_string(),
                message: "relocation-model must be 'static'".to_string(),
            });
        }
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

    if let Some(feat_str) = features {
        if options.profile == ValidationProfile::SafetyNoStd && feature_enabled(feat_str, "simd") {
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

#[cfg(test)]
mod tests {
    use super::*;
    use catalog::{check_repo_parity, check_rustc_patch_str, check_safety_manual_str, TARGET_CATALOG};
    use std::path::PathBuf;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
    }

    fn repo_targets_dir() -> PathBuf {
        repo_root().join("targets")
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
        assert!(err.to_string().contains("little"), "unexpected error: {err}");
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
}
