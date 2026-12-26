use crate::ValidationProfile;
use crate::catalog::TARGET_CATALOG;
use crate::json::JsonValue;
use crate::sha256::sha256_file;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Documented exit codes per failure category (matching `ferrocene-self-test` style).
pub const EXIT_SELF_TEST_OK: i32 = 0;
pub const EXIT_BINARY_FAILURE: i32 = 10;
pub const EXIT_SYSROOT_FAILURE: i32 = 11;
pub const EXIT_CLANG_RUNTIME_FAILURE: i32 = 12;
pub const EXIT_MANIFEST_FAILURE: i32 = 13;
pub const EXIT_RUSTUP_FAILURE: i32 = 14;

pub const REQUIRED_BINARIES: &[&str] = &[
    "rustc",
    "cargo",
    "clang",
    "clang++",
    "lld",
    "llvm-profdata",
    "llvm-cov",
    "rustauto-safety-check",
    "rustauto-stack-analyzer",
    "cargo-rustauto-cov",
];

pub const REQUIRED_NOSTD_RLIBS: &[&str] = &[
    "libcore.rlib",
    "libcompiler_builtins.rlib",
    "liballoc.rlib",
    "libprofiler_builtins.rlib",
];

pub const REQUIRED_CLANG_MULTILIBS: &[&str] = &[
    "tricore/tc162",
    "tricore/tc18",
    "rh850/g3m",
    "rh850/g4mh",
    "rh850/g4mh-fxu",
];

pub const REQUIRED_CLANG_MULTILIB_FILES: &[&str] = &["lib/crt0.o", "lib/libc.a", "lib/libm.a"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestOptions {
    pub prefix: PathBuf,
    pub manifest_override: Option<PathBuf>,
    pub rustup_toolchain: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Pass,
    Fail,
    Skipped,
}

impl CheckStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCategoryReport {
    pub category: String,
    pub exit_code: i32,
    pub status: CheckStatus,
    pub checked_count: usize,
    pub details: Vec<String>,
    pub errors: Vec<String>,
    pub remediation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestReport {
    pub prefix: PathBuf,
    pub exit_code: i32,
    pub checks: Vec<CheckCategoryReport>,
    pub warnings: Vec<String>,
}

impl SelfTestReport {
    pub fn passed(&self) -> bool {
        self.exit_code == EXIT_SELF_TEST_OK
    }

    pub fn to_json_value(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert(
            "schema_version".to_string(),
            JsonValue::String("1".to_string()),
        );
        root.insert(
            "tool".to_string(),
            JsonValue::String("rustauto-self-test".to_string()),
        );
        root.insert(
            "tool_version".to_string(),
            JsonValue::String(env!("CARGO_PKG_VERSION").to_string()),
        );
        root.insert(
            "prefix".to_string(),
            JsonValue::String(self.prefix.display().to_string()),
        );
        root.insert("passed".to_string(), JsonValue::Bool(self.passed()));
        root.insert(
            "exit_code".to_string(),
            JsonValue::Number(i64::from(self.exit_code)),
        );

        let checks = self
            .checks
            .iter()
            .map(|c| {
                let mut m = BTreeMap::new();
                m.insert(
                    "category".to_string(),
                    JsonValue::String(c.category.clone()),
                );
                m.insert(
                    "exit_code".to_string(),
                    JsonValue::Number(i64::from(c.exit_code)),
                );
                m.insert(
                    "status".to_string(),
                    JsonValue::String(c.status.as_str().to_string()),
                );
                m.insert(
                    "checked_count".to_string(),
                    JsonValue::Number(c.checked_count as i64),
                );
                m.insert(
                    "details".to_string(),
                    JsonValue::Array(
                        c.details
                            .iter()
                            .map(|s| JsonValue::String(s.clone()))
                            .collect(),
                    ),
                );
                m.insert(
                    "errors".to_string(),
                    JsonValue::Array(
                        c.errors
                            .iter()
                            .map(|s| JsonValue::String(s.clone()))
                            .collect(),
                    ),
                );
                m.insert(
                    "remediation".to_string(),
                    match &c.remediation {
                        Some(r) => JsonValue::String(r.clone()),
                        None => JsonValue::Null,
                    },
                );
                JsonValue::Object(m)
            })
            .collect();
        root.insert("checks".to_string(), JsonValue::Array(checks));

        root.insert(
            "warnings".to_string(),
            JsonValue::Array(
                self.warnings
                    .iter()
                    .map(|w| JsonValue::String(w.clone()))
                    .collect(),
            ),
        );

        JsonValue::Object(root)
    }

    pub fn format_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "RustAuto Self-Test (prefix: {})\n",
            self.prefix.display()
        ));
        for check in &self.checks {
            let tag = match check.status {
                CheckStatus::Pass => "PASS",
                CheckStatus::Fail => "FAIL",
                CheckStatus::Skipped => "SKIP",
            };
            out.push_str(&format!(
                "  [{tag}] {:<18} (checked: {}",
                check.category, check.checked_count
            ));
            if check.status == CheckStatus::Fail {
                out.push_str(&format!(", exit code: {}", check.exit_code));
            }
            out.push_str(")\n");
            for detail in &check.details {
                out.push_str(&format!("         info: {detail}\n"));
            }
            for err in &check.errors {
                out.push_str(&format!("         error: {err}\n"));
            }
            if let Some(rem) = &check.remediation {
                out.push_str(&format!("         remediation: {rem}\n"));
            }
        }
        if !self.warnings.is_empty() {
            out.push_str("\nWarnings:\n");
            for w in &self.warnings {
                out.push_str(&format!("  [WARN] {w}\n"));
            }
        }
        if self.passed() {
            out.push_str("\nResult: PASS (exit code 0)\n");
        } else {
            out.push_str(&format!("\nResult: FAIL (exit code {})\n", self.exit_code));
        }
        out
    }
}

/// Infer default toolchain prefix from `current_exe` (`<prefix>/bin/rustauto-self-test`)
/// or `RUSTAUTO_TOOLCHAIN_DIR`.
pub fn detect_default_prefix(current_exe: Option<&Path>) -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("RUSTAUTO_TOOLCHAIN_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Some(exe) = current_exe {
        let canonical = fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
        if let Some(bin_dir) = canonical.parent()
            && bin_dir.file_name().and_then(|n| n.to_str()) == Some("bin")
            && let Some(prefix) = bin_dir.parent()
        {
            return Some(prefix.to_path_buf());
        }
    }
    None
}

pub fn run_self_test(options: &SelfTestOptions) -> SelfTestReport {
    let mut warnings = Vec::new();
    let binaries = check_binaries(&options.prefix);
    let sysroots = check_sysroots(&options.prefix, &mut warnings);
    let clang_runtimes = check_clang_runtimes(&options.prefix);
    let manifest = check_manifest(
        &options.prefix,
        options.manifest_override.as_deref(),
        &mut warnings,
    );
    let rustup = check_rustup_link(&options.prefix, options.rustup_toolchain.as_deref());

    let checks = vec![binaries, sysroots, clang_runtimes, manifest, rustup];
    let exit_code = checks
        .iter()
        .filter(|c| c.status == CheckStatus::Fail)
        .map(|c| c.exit_code)
        .min()
        .unwrap_or(EXIT_SELF_TEST_OK);

    SelfTestReport {
        prefix: options.prefix.clone(),
        exit_code,
        checks,
        warnings,
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn check_binaries(prefix: &Path) -> CheckCategoryReport {
    let bin_dir = prefix.join("bin");
    let mut errors = Vec::new();
    let mut checked = 0usize;

    for bin in REQUIRED_BINARIES {
        checked += 1;
        let path = bin_dir.join(bin);
        if !path.exists() {
            errors.push(format!("missing required binary '{}'", path.display()));
        } else if !is_executable_file(&path) {
            errors.push(format!("binary '{}' is not executable", path.display()));
        }
    }

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "Re-extract the full RustAuto release archive (*-full.tar.gz) and run scripts/install-toolchain.sh, or rebuild host tools with 'cargo build --release --workspace' before staging.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "binaries".to_string(),
        exit_code: EXIT_BINARY_FAILURE,
        status,
        checked_count: checked,
        details: Vec::new(),
        errors,
        remediation,
    }
}

fn check_sysroots(prefix: &Path, warnings: &mut Vec<String>) -> CheckCategoryReport {
    let rustlib = prefix.join("lib").join("rustlib");
    let mut errors = Vec::new();
    let mut checked = 0usize;

    for entry in TARGET_CATALOG {
        let lib_dir = rustlib.join(entry.triple).join("lib");
        match entry.validation_profile {
            ValidationProfile::SafetyNoStd => {
                for rlib in REQUIRED_NOSTD_RLIBS {
                    checked += 1;
                    let p = lib_dir.join(rlib);
                    if !p.is_file() {
                        errors.push(format!(
                            "missing sysroot library '{}' for target '{}'",
                            p.display(),
                            entry.triple
                        ));
                    }
                }
                let hal_rlib = if entry.triple.starts_with("tricore-") {
                    Some("librustauto_tricore.rlib")
                } else if entry.triple.starts_with("rh850-") {
                    Some("librustauto_rh850.rlib")
                } else {
                    None
                };
                if let Some(hal) = hal_rlib {
                    checked += 1;
                    let p = lib_dir.join(hal);
                    if !p.is_file() {
                        errors.push(format!(
                            "missing HAL sysroot library '{}' for target '{}'",
                            p.display(),
                            entry.triple
                        ));
                    }
                }
            }
            ValidationProfile::StdUnwind => {
                checked += 1;
                let has_std = fs::read_dir(&lib_dir)
                    .ok()
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|de| {
                        let name = de.file_name();
                        let s = name.to_string_lossy();
                        s.starts_with("libstd") && s.ends_with(".rlib") && de.path().is_file()
                    });
                if !has_std {
                    errors.push(format!(
                        "missing std sysroot (libstd*.rlib) for target '{}' in '{}'",
                        entry.triple,
                        lib_dir.display()
                    ));
                }
            }
        }
    }

    // Check for QEMU-only defaults staged for tricore-tc162-unknown-none-eabi
    // (see bsp/tricore-tc3xx/README.md:L35).
    let tc162_lib = rustlib.join("tricore-tc162-unknown-none-eabi").join("lib");
    let ld_candidates = [
        tc162_lib.join("default.ld"),
        tc162_lib.join("self-contained").join("default.ld"),
    ];
    for ld_path in ld_candidates {
        if let Ok(content) = fs::read_to_string(&ld_path) {
            let lower = content.to_ascii_lowercase();
            if lower.contains("tricore_testboard")
                || lower.contains("qemu")
                || lower.contains("0xd0000000")
            {
                warnings.push(
                    "tricore-tc162-unknown-none-eabi default startup/linker (start_qemu.s / qemu-testboard.x) targets QEMU -M tricore_testboard (DSPR0=0xD0000000) only; do NOT flash physical AURIX TC3xx silicon with these defaults — link with bsp/tricore-tc3xx/start.s and bsp/tricore-tc3xx/memory.x (see bsp/tricore-tc3xx/README.md).".to_string(),
                );
                break;
            }
        }
    }

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "Re-install the toolchain from a complete release archive or run 'make build-sysroot build-tricore-hal build-rh850-hal install-toolchain'.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "sysroots".to_string(),
        exit_code: EXIT_SYSROOT_FAILURE,
        status,
        checked_count: checked,
        details: Vec::new(),
        errors,
        remediation,
    }
}

fn check_clang_runtimes(prefix: &Path) -> CheckCategoryReport {
    let rt_root = prefix.join("lib").join("clang-runtimes");
    let mut errors = Vec::new();
    let mut checked = 0usize;

    checked += 1;
    let multilib_yaml = rt_root.join("multilib.yaml");
    if !multilib_yaml.is_file() {
        errors.push(format!(
            "missing Clang multilib descriptor '{}'",
            multilib_yaml.display()
        ));
    }

    for profile in REQUIRED_CLANG_MULTILIBS {
        let profile_dir = rt_root.join(profile);
        for rel in REQUIRED_CLANG_MULTILIB_FILES {
            checked += 1;
            let file_path = profile_dir.join(rel);
            if !file_path.is_file() {
                errors.push(format!(
                    "missing Clang multilib runtime file '{}' for profile '{}'",
                    file_path.display(),
                    profile
                ));
            }
        }
    }

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "Re-install the toolchain from a complete release archive or run 'make build-c-runtime install-toolchain'.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "clang-runtimes".to_string(),
        exit_code: EXIT_CLANG_RUNTIME_FAILURE,
        status,
        checked_count: checked,
        details: Vec::new(),
        errors,
        remediation,
    }
}

fn resolve_manifest_path(
    prefix: &Path,
    override_path: Option<&Path>,
) -> Option<(PathBuf, PathBuf)> {
    if let Some(p) = override_path {
        let base = p.parent().unwrap_or(prefix).to_path_buf();
        return Some((p.to_path_buf(), base));
    }
    let in_prefix = prefix.join("MANIFEST.sha256");
    if in_prefix.is_file() {
        return Some((in_prefix, prefix.to_path_buf()));
    }
    if prefix.file_name().and_then(|n| n.to_str()) == Some("toolchain")
        && let Some(parent) = prefix.parent()
    {
        let in_archive = parent.join("MANIFEST.sha256");
        if in_archive.is_file() {
            return Some((in_archive, parent.to_path_buf()));
        }
    }
    None
}

fn parse_manifest_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
    if trimmed.is_empty() {
        return None;
    }
    // Standard sha256sum format: "<64 hex chars>  <path>" or "<64 hex chars> *<path>"
    if trimmed.len() < 67 {
        return None;
    }
    let (digest, rest) = trimmed.split_at(64);
    if !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let path_part = rest
        .strip_prefix("  ")
        .or_else(|| rest.strip_prefix(" *"))?;
    if path_part.is_empty() {
        return None;
    }
    Some((digest, path_part))
}

fn check_manifest(
    prefix: &Path,
    manifest_override: Option<&Path>,
    warnings: &mut Vec<String>,
) -> CheckCategoryReport {
    let Some((manifest_path, base_dir)) = resolve_manifest_path(prefix, manifest_override) else {
        warnings.push(format!(
            "MANIFEST.sha256 not found under '{}'; skipping checksum verification (archive installs copy MANIFEST.sha256 automatically).",
            prefix.display()
        ));
        return CheckCategoryReport {
            category: "manifest".to_string(),
            exit_code: EXIT_MANIFEST_FAILURE,
            status: CheckStatus::Skipped,
            checked_count: 0,
            details: vec!["no MANIFEST.sha256 found".to_string()],
            errors: Vec::new(),
            remediation: None,
        };
    };

    let content = match fs::read_to_string(&manifest_path) {
        Ok(c) => c,
        Err(err) => {
            return CheckCategoryReport {
                category: "manifest".to_string(),
                exit_code: EXIT_MANIFEST_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 0,
                details: Vec::new(),
                errors: vec![format!(
                    "failed to read manifest '{}': {err}",
                    manifest_path.display()
                )],
                remediation: Some(
                    "Verify the --manifest path or re-run scripts/install-toolchain.sh from an intact release archive.".to_string(),
                ),
            };
        }
    };

    let mut errors = Vec::new();
    let mut checked = 0usize;

    for (line_idx, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((expected, rel_path)) = parse_manifest_line(line) else {
            errors.push(format!(
                "malformed checksum line {} in '{}'",
                line_idx + 1,
                manifest_path.display()
            ));
            continue;
        };
        checked += 1;
        let normalized_rel = rel_path.strip_prefix("./").unwrap_or(rel_path);
        let full_path = base_dir.join(normalized_rel);
        match sha256_file(&full_path) {
            Ok(actual) => {
                if !actual.eq_ignore_ascii_case(expected) {
                    errors.push(format!(
                        "SHA-256 mismatch for '{}' (expected {}, got {})",
                        full_path.display(),
                        expected,
                        actual
                    ));
                }
            }
            Err(err) => {
                errors.push(format!(
                    "manifest file '{}' unreadable or missing: {err}",
                    full_path.display()
                ));
            }
        }
    }

    if checked == 0 && errors.is_empty() {
        errors.push(format!(
            "manifest '{}' contains no checksum entries",
            manifest_path.display()
        ));
    }

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "Toolchain files do not match MANIFEST.sha256; re-download or re-extract the release archive and re-run scripts/install-toolchain.sh.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "manifest".to_string(),
        exit_code: EXIT_MANIFEST_FAILURE,
        status,
        checked_count: checked,
        details: vec![format!("verified against {}", manifest_path.display())],
        errors,
        remediation,
    }
}

fn check_rustup_link(prefix: &Path, requested_name: Option<&str>) -> CheckCategoryReport {
    let output = Command::new("rustup")
        .args(["toolchain", "list", "-v"])
        .output();

    let Ok(out) = output else {
        if let Some(name) = requested_name {
            return CheckCategoryReport {
                category: "rustup".to_string(),
                exit_code: EXIT_RUSTUP_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 1,
                details: Vec::new(),
                errors: vec![format!(
                    "rustup not found on PATH while verifying requested toolchain link '{name}'"
                )],
                remediation: Some(format!(
                    "Install rustup or omit --rustup-toolchain; once installed run: rustup toolchain link {name} {}",
                    prefix.display()
                )),
            };
        }
        return CheckCategoryReport {
            category: "rustup".to_string(),
            exit_code: EXIT_RUSTUP_FAILURE,
            status: CheckStatus::Skipped,
            checked_count: 0,
            details: vec!["rustup not found on PATH (optional)".to_string()],
            errors: Vec::new(),
            remediation: None,
        };
    };

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if let Some(name) = requested_name {
            return CheckCategoryReport {
                category: "rustup".to_string(),
                exit_code: EXIT_RUSTUP_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 1,
                details: Vec::new(),
                errors: vec![format!(
                    "failed to query rustup toolchains for '{name}': {stderr}"
                )],
                remediation: Some(format!(
                    "Run: rustup toolchain link {name} {}",
                    prefix.display()
                )),
            };
        }
        return CheckCategoryReport {
            category: "rustup".to_string(),
            exit_code: EXIT_RUSTUP_FAILURE,
            status: CheckStatus::Skipped,
            checked_count: 0,
            details: vec![format!("rustup query unavailable (optional): {stderr}")],
            errors: Vec::new(),
            remediation: None,
        };
    }

    let stdout = String::from_utf8_lossy(&out.stdout);
    let canonical_prefix = fs::canonicalize(prefix).unwrap_or_else(|_| prefix.to_path_buf());
    let mut matched_names = Vec::new();
    let mut requested_target: Option<String> = None;

    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Format: "<name> [active|default|override] <path>" or "<name>\t<path>"
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let tc_name = parts[0];
        let tc_path_str = parts[parts.len() - 1];
        let tc_path = Path::new(tc_path_str);
        let canonical_tc = fs::canonicalize(tc_path).unwrap_or_else(|_| tc_path.to_path_buf());

        if Some(tc_name) == requested_name {
            requested_target = Some(tc_path_str.to_string());
        }
        if canonical_tc == canonical_prefix {
            matched_names.push(tc_name.to_string());
        }
    }

    if let Some(name) = requested_name {
        if matched_names.iter().any(|m| m == name) {
            return CheckCategoryReport {
                category: "rustup".to_string(),
                exit_code: EXIT_RUSTUP_FAILURE,
                status: CheckStatus::Pass,
                checked_count: 1,
                details: vec![format!("rustup toolchain '{name}' -> {}", prefix.display())],
                errors: Vec::new(),
                remediation: None,
            };
        }
        let err = match requested_target {
            Some(other) => format!(
                "rustup toolchain '{name}' points to '{other}', expected '{}'",
                prefix.display()
            ),
            None => format!("rustup toolchain '{name}' is not linked"),
        };
        return CheckCategoryReport {
            category: "rustup".to_string(),
            exit_code: EXIT_RUSTUP_FAILURE,
            status: CheckStatus::Fail,
            checked_count: 1,
            details: Vec::new(),
            errors: vec![err],
            remediation: Some(format!(
                "Run: rustup toolchain link {name} {}",
                prefix.display()
            )),
        };
    }

    if !matched_names.is_empty() {
        CheckCategoryReport {
            category: "rustup".to_string(),
            exit_code: EXIT_RUSTUP_FAILURE,
            status: CheckStatus::Pass,
            checked_count: matched_names.len(),
            details: vec![format!("linked as: {}", matched_names.join(", "))],
            errors: Vec::new(),
            remediation: None,
        }
    } else {
        CheckCategoryReport {
            category: "rustup".to_string(),
            exit_code: EXIT_RUSTUP_FAILURE,
            status: CheckStatus::Skipped,
            checked_count: 0,
            details: vec![format!(
                "no rustup link points to '{}' (optional; run 'rustup toolchain link rustauto {}' to link)",
                prefix.display(),
                prefix.display()
            )],
            errors: Vec::new(),
            remediation: None,
        }
    }
}
