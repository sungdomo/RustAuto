use super::audit::*;
use super::safety_check::*;
use super::*;
use crate::temp_fs::PrivateTempDir;
use catalog::{TARGET_CATALOG, check_repo_parity, check_rustc_patch_str, check_safety_manual_str};
use std::path::PathBuf;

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
    let dir = PrivateTempDir::new("rustauto-targets-test-rsp-basic").expect("create test temp dir");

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
    let dir =
        PrivateTempDir::new("rustauto-targets-test-audit-manifest").expect("create test temp dir");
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

    let dir =
        PrivateTempDir::new("rustauto-targets-test-audit-cache-hit").expect("create test temp dir");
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
    let dir =
        PrivateTempDir::new("rustauto-targets-test-clang-rsp-gnu").expect("create test temp dir");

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
        let report = validate_clang_args_detailed(CompilerKind::ClangC, &[bad_arg.as_str()], &cfg);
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
    let report = validate_clang_args_detailed(CompilerKind::ClangC, &[cycle_arg.as_str()], &cfg);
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
    let _tmp_guard = PrivateTempDir::new("rustauto-targets-custom-json").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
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
        let report = validate_clang_args_detailed(CompilerKind::ClangC, &missing_val_args, &cfg);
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
    let rsp_report = validate_clang_args_detailed(CompilerKind::ClangC, &[rsp_arg.as_str()], &cfg);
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
        AuditFileLock::acquire_with_timeout(&manifest_path, std::time::Duration::from_millis(30))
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
                .any(|e| e.contains("unqualified unstable flag") && e.contains("stack-protector")),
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
    let disabled_report = validate_clang_args_detailed(CompilerKind::ClangC, &disabled_args, &cfg);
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

#[test]
fn audit_dir_cache_path_uses_hidden_shared_sidecar() {
    assert_eq!(
        audit_dir_cache_path(Path::new("/tmp/build/safety-audit")),
        PathBuf::from("/tmp/build/safety-audit/.audit.cache.json")
    );
}

#[test]
fn write_audit_manifest_to_dir_with_cache_handles_concurrent_writers() {
    let td = PrivateTempDir::new("rustauto-targets-test-audit-dir-concurrent")
        .expect("create test temp dir");
    let manifest_dir = td.path().join("safety-audit");
    let cache_path = audit_dir_cache_path(&manifest_dir);
    let cache_lock_path = manifest_dir.join(".audit.cache.json.lock");
    let fake_cc = write_temp_str(&td, "fake-cc.sh", "#!/bin/sh\necho fake-cc 1.0\n");

    let handles: Vec<_> = (0..6)
        .map(|i| {
            let dir = manifest_dir.clone();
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
                write_audit_manifest_to_dir_with_cache(&dir, &cc, &report, true)
            })
        })
        .collect();

    let mut written_paths = BTreeSet::new();
    for h in handles {
        let p = h.join().expect("thread join").expect("manifest write");
        written_paths.insert(p);
    }
    assert_eq!(
        written_paths.len(),
        6,
        "expected 6 distinct content-addressed manifest files, got: {written_paths:?}"
    );

    let mut seen_workers = BTreeSet::new();
    let mut json_files = Vec::new();
    for entry in fs::read_dir(&manifest_dir).expect("read manifest dir") {
        let path = entry.expect("dir entry").path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        assert!(
            !name.ends_with(".lock"),
            "unexpected leftover lock file: {name}"
        );
        if name.starts_with('.') {
            assert_eq!(name, ".audit.cache.json", "unexpected dotfile: {name}");
            continue;
        }
        assert!(
            name.starts_with("clang-") && name.ends_with(".json"),
            "unexpected manifest filename: {name}"
        );
        let raw = fs::read_to_string(&path).expect("read manifest");
        let parsed = parse_json(&raw).expect("valid manifest json");
        let obj = parsed.as_object().expect("json object");
        assert_eq!(
            obj.get("schema_version").and_then(JsonValue::as_str),
            Some("1")
        );
        let flags = obj
            .get("validated_flags")
            .and_then(JsonValue::as_array)
            .expect("validated_flags array");
        for f in flags {
            if let Some(s) = f.as_str() {
                seen_workers.insert(s.to_string());
            }
        }
        json_files.push(path);
    }

    assert_eq!(json_files.len(), 6);
    for i in 0..6 {
        let flag = format!("-DWORKER={i}");
        assert!(
            seen_workers.contains(&flag),
            "missing worker record {flag} in {seen_workers:?}"
        );
    }

    // Re-writing an identical invocation hashes to the same filename and does not add a 7th file.
    let duplicate_report = ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind: CompilerKind::ClangC,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        safety_profile: SafetyProfile::Release,
        effective_profile: "release",
        validated_flags: vec!["-DWORKER=0".to_string()],
        active_opt_outs: Vec::new(),
        warnings: Vec::new(),
        errors: Vec::new(),
    };
    let dup_path = write_audit_manifest_to_dir_with_cache(
        &manifest_dir,
        &fake_cc.to_string_lossy(),
        &duplicate_report,
        true,
    )
    .expect("duplicate manifest write");
    assert!(written_paths.contains(&dup_path));

    let cache_text = fs::read_to_string(&cache_path).expect("read shared cache");
    let parsed_cache = parse_json(&cache_text).expect("valid cache json");
    assert!(parsed_cache.as_object().is_some());
    assert!(!cache_lock_path.exists());
}

#[test]
fn write_audit_manifest_to_dir_preserves_compilers_opt_outs_failures_and_cache_opt_out() {
    let td =
        PrivateTempDir::new("rustauto-targets-test-audit-dir-mixed").expect("create test temp dir");
    let manifest_dir = td.path().join("mixed-audit");
    let fake_rustc = write_temp_str(&td, "rustc", "#!/bin/sh\necho rustc 1.101.0\n");
    let fake_clang = write_temp_str(&td, "clang", "#!/bin/sh\necho clang 22.1.8\n");

    let rust_report = ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind: CompilerKind::Rustc,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        safety_profile: SafetyProfile::Release,
        effective_profile: "release",
        validated_flags: vec!["-C panic=abort".to_string()],
        active_opt_outs: vec!["RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1".to_string()],
        warnings: Vec::new(),
        errors: Vec::new(),
    };
    let clang_fail_report = ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind: CompilerKind::ClangC,
        target: Some("tricore-unknown-none-eabi".to_string()),
        safety_profile: SafetyProfile::Release,
        effective_profile: "release",
        validated_flags: vec!["-O3".to_string()],
        active_opt_outs: Vec::new(),
        warnings: Vec::new(),
        errors: vec!["disallowed optimization level -O3".to_string()],
    };

    let rust_path = write_audit_manifest_to_dir_with_cache(
        &manifest_dir,
        &fake_rustc.to_string_lossy(),
        &rust_report,
        false,
    )
    .expect("write rustc manifest");
    let clang_path = write_audit_manifest_to_dir_with_cache(
        &manifest_dir,
        &fake_clang.to_string_lossy(),
        &clang_fail_report,
        false,
    )
    .expect("write clang manifest");

    assert!(
        rust_path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with("rustc-") && n.ends_with(".json"))
    );
    assert!(
        clang_path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.starts_with("clang-") && n.ends_with(".json"))
    );
    assert!(
        !audit_dir_cache_path(&manifest_dir).exists(),
        "use_cache=false must not create .audit.cache.json"
    );

    let rust_doc = parse_json(&fs::read_to_string(&rust_path).unwrap()).unwrap();
    assert_eq!(
        rust_doc
            .as_object()
            .unwrap()
            .get("verdict")
            .and_then(JsonValue::as_str),
        Some("pass")
    );
    let clang_doc = parse_json(&fs::read_to_string(&clang_path).unwrap()).unwrap();
    assert_eq!(
        clang_doc
            .as_object()
            .unwrap()
            .get("verdict")
            .and_then(JsonValue::as_str),
        Some("fail")
    );
}

#[cfg(unix)]
#[test]
fn write_audit_manifest_to_dir_replaces_symlink_with_regular_file() {
    use std::os::unix::fs::symlink;

    let td =
        PrivateTempDir::new("rustauto-targets-test-audit-dir-symlink").expect("create test dir");
    let manifest_dir = td.path().join("audit-dir");
    let fake_cc = write_temp_str(&td, "clang", "#!/bin/sh\necho clang 22.1.8\n");
    let report = ValidationReport {
        outcome: ValidationOutcome::Passed,
        compiler_kind: CompilerKind::ClangC,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        safety_profile: SafetyProfile::Release,
        effective_profile: "release",
        validated_flags: vec!["-O2".to_string()],
        active_opt_outs: Vec::new(),
        warnings: Vec::new(),
        errors: Vec::new(),
    };

    let manifest_path = write_audit_manifest_to_dir_with_cache(
        &manifest_dir,
        &fake_cc.to_string_lossy(),
        &report,
        false,
    )
    .expect("initial manifest write");
    let expected_bytes = fs::read(&manifest_path).expect("read initial manifest");

    // Replace the content-addressed manifest with a symlink to an external file
    // holding identical bytes; the fast-path guard must still replace the symlink
    // with a regular file rather than leaving a symlink in place.
    let external_target = td.path().join("external-manifest.json");
    fs::write(&external_target, &expected_bytes).expect("write external target");
    fs::remove_file(&manifest_path).expect("remove initial manifest");
    symlink(&external_target, &manifest_path).expect("create symlink at manifest path");
    assert!(
        fs::symlink_metadata(&manifest_path)
            .expect("stat symlink")
            .file_type()
            .is_symlink()
    );

    let rewritten_path = write_audit_manifest_to_dir_with_cache(
        &manifest_dir,
        &fake_cc.to_string_lossy(),
        &report,
        false,
    )
    .expect("rewrite manifest over symlink");
    assert_eq!(rewritten_path, manifest_path);

    let meta = fs::symlink_metadata(&manifest_path).expect("stat rewritten manifest");
    assert!(
        !meta.file_type().is_symlink() && meta.file_type().is_file(),
        "manifest path must be replaced with a regular file"
    );
    assert_eq!(fs::read(&manifest_path).unwrap(), expected_bytes);
    assert_eq!(fs::read(&external_target).unwrap(), expected_bytes);
}

#[test]
fn rustc_safety_check_rejects_lto_and_linker_plugin_lto_with_last_flag_wins() {
    let cfg = SafetyCheckConfig::default();

    // Disqualified LTO and linker-plugin-lto forms must fail with TOOL_CLASSIFICATION / UP-LLVM-003 citations.
    for (extra_args, expected_fragment) in [
        (vec!["-C", "lto"], "-C lto"),
        (vec!["-Clto"], "-C lto"),
        (vec!["--codegen=lto"], "-C lto"),
        (vec!["-C", "lto=thin"], "-C lto=thin"),
        (vec!["-C", "lto=fat"], "-C lto=fat"),
        (vec!["-C", "lto=yes"], "-C lto=yes"),
        (vec!["-C", "linker-plugin-lto"], "-C linker-plugin-lto"),
        (vec!["-C", "linker_plugin_lto"], "-C linker-plugin-lto"),
        (
            vec!["-C", "linker-plugin-lto=yes"],
            "-C linker-plugin-lto=yes",
        ),
        (vec!["-C", "lto=no", "-C", "lto=thin"], "-C lto=thin"),
        (
            vec!["-C", "linker-plugin-lto=no", "-C", "linker-plugin-lto"],
            "-C linker-plugin-lto",
        ),
    ] {
        let mut args = vec![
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
        ];
        args.extend(extra_args.iter().copied());
        args.push("src/lib.rs");

        let report = validate_rustc_args_detailed(&args, &cfg);
        assert!(
            !report.is_passed(),
            "expected failure for {extra_args:?}, got pass"
        );
        assert!(
            report.errors.iter().any(|e| {
                e.contains(expected_fragment)
                    && e.contains("qualification/TOOL_CLASSIFICATION.md")
                    && e.contains("UP-LLVM-003")
            }),
            "expected LTO error citing TOOL_CLASSIFICATION.md and UP-LLVM-003 for {extra_args:?}, got: {:?}",
            report.errors
        );
    }

    // Explicit negation overrides (last-flag-wins) must pass validation.
    for extra_args in [
        vec!["-C", "lto=thin", "-C", "lto=no"],
        vec!["-C", "lto=fat", "-C", "lto=off"],
        vec!["-C", "lto", "-C", "lto=false"],
        vec!["-C", "linker-plugin-lto", "-C", "linker-plugin-lto=no"],
        vec!["-C", "linker_plugin_lto=yes", "-C", "linker-plugin-lto=off"],
    ] {
        let mut args = vec![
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
        ];
        args.extend(extra_args.iter().copied());
        args.push("src/lib.rs");

        let report = validate_rustc_args_detailed(&args, &cfg);
        assert!(
            report.is_passed(),
            "expected pass for explicit disable {extra_args:?}, got errors: {:?}",
            report.errors
        );
    }

    // Response-file (@file) expansion must still reject LTO flags.
    let td =
        PrivateTempDir::new("rustauto-targets-test-rustc-lto-rsp").expect("create test temp dir");
    let rsp_path = write_temp_str(
        &td,
        "lto.rsp",
        "--target\ntricore-tc18-unknown-none-eabi\n-C\npanic=abort\n-C\nopt-level=2\n-C\noverflow-checks=yes\n--remap-path-prefix=/work=/src\n-Z\nemit-stack-sizes\n-C\nlto=thin\nsrc/lib.rs\n",
    );
    let rsp_arg = format!("@{}", rsp_path.display());
    let rsp_report = validate_rustc_args_detailed(&[rsp_arg.as_str()], &cfg);
    assert!(
        rsp_report
            .errors
            .iter()
            .any(|e| e.contains("-C lto=thin") && e.contains("UP-LLVM-003")),
        "expected response-file LTO rejection, got: {:?}",
        rsp_report.errors
    );

    // Non-safety targets must remain bypassed.
    let host_report = validate_rustc_args_detailed(
        &[
            "--target",
            "x86_64-unknown-linux-gnu",
            "-C",
            "lto=fat",
            "-C",
            "linker-plugin-lto",
            "src/lib.rs",
        ],
        &cfg,
    );
    assert_eq!(host_report.outcome, ValidationOutcome::Bypassed);

    // Audit manifest for rejected rustc LTO build must record verdict "fail".
    let manifest_json = build_audit_manifest_json_with_metadata(
        "/opt/rustauto/bin/rustc",
        &rsp_report,
        "deadbeef".to_string(),
        "cafebabe".to_string(),
        "rustc 1.101.0".to_string(),
    );
    assert_eq!(
        manifest_json
            .as_object()
            .and_then(|o| o.get("verdict"))
            .and_then(JsonValue::as_str),
        Some("fail")
    );
}

#[test]
fn clang_safety_check_rejects_lto_and_fast_math_with_last_flag_wins() {
    let cfg = SafetyCheckConfig::default();

    // Disqualified Clang LTO flags must fail with TOOL_CLASSIFICATION / UP-LLVM-003 citations.
    for (extra_args, expected_flag) in [
        (vec!["-flto"], "-flto"),
        (vec!["-flto=thin"], "-flto=thin"),
        (vec!["-flto=full"], "-flto=full"),
        (vec!["-fno-lto", "-flto=thin"], "-flto=thin"),
    ] {
        let mut args = vec![
            "--target=tricore-unknown-none-eabi",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
        ];
        args.extend(extra_args.iter().copied());
        args.extend(["-c", "main.c"]);

        let report = validate_clang_args_detailed(CompilerKind::ClangC, &args, &cfg);
        assert!(
            !report.is_passed(),
            "expected failure for {extra_args:?}, got pass"
        );
        assert!(
            report.errors.iter().any(|e| {
                e.contains(expected_flag)
                    && e.contains("qualification/TOOL_CLASSIFICATION.md")
                    && e.contains("UP-LLVM-003")
            }),
            "expected Clang LTO error for {extra_args:?}, got: {:?}",
            report.errors
        );
    }

    // Disqualified Clang fast-math flags must fail with SAFETY_MANUAL citations.
    for (extra_args, expected_flag) in [
        (vec!["-ffast-math"], "-ffast-math"),
        (
            vec!["-funsafe-math-optimizations"],
            "-funsafe-math-optimizations",
        ),
        (vec!["-ffinite-math-only"], "-ffinite-math-only"),
        (vec!["-freciprocal-math"], "-freciprocal-math"),
        (vec!["-ffp-contract=fast"], "-ffp-contract=fast"),
        (
            vec!["-ffp-contract=fast-honor-pragmas"],
            "-ffp-contract=fast-honor-pragmas",
        ),
        (vec!["-fno-fast-math", "-ffast-math"], "-ffast-math"),
        (
            vec!["-ffast-math", "-fno-unsafe-math-optimizations"],
            "-ffast-math",
        ),
    ] {
        let mut args = vec![
            "--target=tricore-unknown-none-eabi",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
        ];
        args.extend(extra_args.iter().copied());
        args.extend(["-c", "math.c"]);

        let report = validate_clang_args_detailed(CompilerKind::ClangC, &args, &cfg);
        assert!(
            !report.is_passed(),
            "expected failure for {extra_args:?}, got pass"
        );
        assert!(
            report.errors.iter().any(|e| {
                e.contains(expected_flag) && e.contains("qualification/SAFETY_MANUAL.md")
            }),
            "expected Clang fast-math error for {extra_args:?}, got: {:?}",
            report.errors
        );
    }

    // Explicit negation overrides (last-flag-wins) must pass validation.
    for extra_args in [
        vec!["-flto=thin", "-fno-lto"],
        vec!["-ffast-math", "-fno-fast-math"],
        vec![
            "-funsafe-math-optimizations",
            "-fno-unsafe-math-optimizations",
        ],
        vec!["-ffinite-math-only", "-fno-finite-math-only"],
        vec!["-freciprocal-math", "-fno-reciprocal-math"],
        vec!["-ffp-contract=fast", "-ffp-contract=off"],
        vec!["-ffp-contract=fast", "-ffp-contract=on"],
    ] {
        let mut args = vec![
            "--target=tricore-unknown-none-eabi",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
        ];
        args.extend(extra_args.iter().copied());
        args.extend(["-c", "math.c"]);

        let report = validate_clang_args_detailed(CompilerKind::ClangC, &args, &cfg);
        assert!(
            report.is_passed(),
            "expected pass for explicit disable {extra_args:?}, got errors: {:?}",
            report.errors
        );
    }

    // Response-file (@file) expansion must reject both LTO and fast-math flags.
    let td = PrivateTempDir::new("rustauto-targets-test-clang-lto-fastmath-rsp")
        .expect("create test temp dir");
    let rsp_path = write_temp_str(
        &td,
        "clang.rsp",
        "--target=tricore-unknown-none-eabi -O2 -fstack-size-section -ffile-prefix-map=/work=/src -flto=thin -ffast-math -c math.c\n",
    );
    let rsp_arg = format!("@{}", rsp_path.display());
    let rsp_report = validate_clang_args_detailed(CompilerKind::ClangC, &[rsp_arg.as_str()], &cfg);
    assert!(
        rsp_report.errors.iter().any(|e| e.contains("-flto=thin")),
        "expected -flto=thin rejection from response file, got: {:?}",
        rsp_report.errors
    );
    assert!(
        rsp_report.errors.iter().any(|e| e.contains("-ffast-math")),
        "expected -ffast-math rejection from response file, got: {:?}",
        rsp_report.errors
    );

    // Non-safety targets, pure assembly, and link-only invocations must remain bypassed.
    for bypass_args in [
        vec![
            "--target=x86_64-unknown-linux-gnu",
            "-O2",
            "-flto",
            "-ffast-math",
            "-c",
            "main.c",
        ],
        vec![
            "--target=tricore-unknown-none-eabi",
            "-flto=thin",
            "-ffast-math",
            "-c",
            "startup.s",
        ],
        vec![
            "--target=tricore-unknown-none-eabi",
            "-flto",
            "-o",
            "out.elf",
            "a.o",
            "b.o",
        ],
    ] {
        let report = validate_clang_args_detailed(CompilerKind::ClangC, &bypass_args, &cfg);
        assert_eq!(
            report.outcome,
            ValidationOutcome::Bypassed,
            "expected bypass for {bypass_args:?}"
        );
    }

    // Audit manifest for rejected Clang LTO / fast-math build must record verdict "fail".
    let manifest_json = build_audit_manifest_json_with_metadata(
        "/opt/rustauto/bin/clang",
        &rsp_report,
        "deadbeef".to_string(),
        "cafebabe".to_string(),
        "clang version 22.1.8".to_string(),
    );
    assert_eq!(
        manifest_json
            .as_object()
            .and_then(|o| o.get("verdict"))
            .and_then(JsonValue::as_str),
        Some("fail")
    );
}
