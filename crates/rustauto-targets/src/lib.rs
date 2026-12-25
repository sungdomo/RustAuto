pub mod json;

use json::{JsonValue, parse_json};
use std::collections::BTreeMap;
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
            ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo_targets_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("targets")
    }

    #[test]
    fn validate_all_repository_target_specs() {
        let dir = repo_targets_dir();
        let expected = [
            (
                "tricore-tc162-unknown-none-eabi.json",
                Architecture::TriCore,
                CpuProfile::Tc162,
            ),
            (
                "tricore-tc18-unknown-none-eabi.json",
                Architecture::TriCore,
                CpuProfile::Tc18,
            ),
            (
                "rh850-g3m-unknown-none-eabi.json",
                Architecture::Rh850,
                CpuProfile::G3m,
            ),
            (
                "rh850-g3m-unknown-none-ccrh.json",
                Architecture::Rh850,
                CpuProfile::G3m,
            ),
            (
                "rh850-g4mh-unknown-none-eabi.json",
                Architecture::Rh850,
                CpuProfile::G4mh,
            ),
            (
                "rh850-g4mh-unknown-none-ccrh.json",
                Architecture::Rh850,
                CpuProfile::G4mh,
            ),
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
    fn rejects_deeply_nested_spec_without_stack_overflow() {
        let deep = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
        let err = validate_spec_str(&deep).unwrap_err();
        assert!(
            err.contains(&json::MAX_JSON_DEPTH.to_string()),
            "unexpected error: {err}"
        );
    }
}
