use crate::ValidationProfile;
use crate::catalog::TARGET_CATALOG;
use crate::json::{JsonValue, parse_json};
use crate::sha256::sha256_file_nofollow;
use crate::temp_fs::{PrivateTempDir, write_atomic_file, write_private_file};
use crate::toolchain::{
    ToolchainDiscoveryContext, ToolchainDiscoveryError, ToolchainSource,
    discover_toolchain_root_with_env, is_toolchain_root,
};
use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// Documented exit codes per failure category (matching `ferrocene-self-test` style).
pub const EXIT_SELF_TEST_OK: i32 = 0;
pub const EXIT_BINARY_FAILURE: i32 = 10;
pub const EXIT_SYSROOT_FAILURE: i32 = 11;
pub const EXIT_CLANG_RUNTIME_FAILURE: i32 = 12;
pub const EXIT_MANIFEST_FAILURE: i32 = 13;
pub const EXIT_RUSTUP_FAILURE: i32 = 14;
pub const EXIT_COMPILE_LINK_FAILURE: i32 = 15;

pub const REQUIRED_BINARIES: &[&str] = &[
    "rustc",
    "cargo",
    "clang",
    "clang++",
    "clangd",
    "clang-tidy",
    "lld",
    "llvm-profdata",
    "llvm-cov",
    "rustauto-self-test",
    "rustauto-up",
    "rustauto-stack-analyzer",
    "rustauto-safety-check",
    "cargo-rustauto-cov",
    "cargo-rustauto-new",
    "rustauto-runner",
    "rustauto-image",
    "rustauto-size",
    "rustauto-prof",
    "rustauto-a2l",
    "clippy-driver",
    "cargo-clippy",
    "rustfmt",
    "cargo-fmt",
    "bindgen",
    "cbindgen",
    "rust-analyzer-proc-macro-srv",
    "rust-gdb",
];

pub const REQUIRED_LIBEXEC_BINARIES: &[&str] = &["rust-analyzer-proc-macro-srv"];

pub const REQUIRED_LIBS: &[&str] = &["libclang.so"];

pub const REQUIRED_RUST_SRC_FILES: &[&str] = &[
    "core/src/lib.rs",
    "alloc/src/lib.rs",
    "std/src/lib.rs",
    "proc_macro/src/lib.rs",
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
    "rh850/g3m-ccrh",
    "rh850/g4mh-ccrh",
    "rh850/g4mh-fxu-ccrh",
];

pub const REQUIRED_CLANG_MULTILIB_FILES: &[&str] = &[
    "lib/crt0.o",
    "lib/libc.a",
    "lib/libm.a",
    "lib/default.ld",
    "lib/libclang_rt.builtins.a",
    "lib/libc++.a",
];

const ET_REL: u16 = 1;
const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_V800: u16 = 36;
const EM_TRICORE: u16 = 44;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestOptions {
    pub prefix: PathBuf,
    pub manifest_override: Option<PathBuf>,
    pub rustup_toolchain: Option<String>,
    pub skip_compile_check: bool,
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

/// Infer default toolchain prefix using the shared RustAuto toolchain discovery order:
/// `RUSTAUTO_TOOLCHAIN_DIR`, `RUSTAUTO_PREFIX`, `RUSTAUTO_TOOLCHAIN`, `current_exe` parent
/// (`<prefix>/bin/rustauto-self-test`), `${RUSTAUTO_HOME:-~/.local/rustauto}/current`,
/// `${RUSTAUTO_HOME:-~/.local/rustauto}`, and `<repo_root>/build/toolchain`.
pub fn detect_default_prefix(current_exe: Option<&Path>) -> Option<PathBuf> {
    resolve_default_prefix(None, current_exe).ok()
}

/// Resolve the toolchain prefix for `rustauto-self-test`, returning an actionable
/// [`ToolchainDiscoveryError`] listing checked locations when no prefix can be found.
pub fn resolve_default_prefix(
    explicit: Option<&Path>,
    current_exe: Option<&Path>,
) -> Result<PathBuf, ToolchainDiscoveryError> {
    let current_dir = std::env::current_dir().ok();
    let home_dir = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let ctx = ToolchainDiscoveryContext {
        explicit,
        current_exe,
        current_dir: current_dir.as_deref(),
        home_dir: home_dir.as_deref(),
    };
    resolve_default_prefix_with_env(&ctx, |key| std::env::var(key).ok())
}

/// Deterministic helper backing [`resolve_default_prefix`] that delegates directly to
/// [`discover_toolchain_root_with_env`].
///
/// Explicit overrides (`--prefix`/`--toolchain-dir` and toolchain environment variables) accept
/// any existing directory so `rustauto-self-test` can diagnose incomplete prefixes, whereas
/// implicit discovery candidates must satisfy [`is_toolchain_root`].
pub fn resolve_default_prefix_with_env<F>(
    ctx: &ToolchainDiscoveryContext<'_>,
    get_env: F,
) -> Result<PathBuf, ToolchainDiscoveryError>
where
    F: Fn(&str) -> Option<String>,
{
    discover_toolchain_root_with_env(ctx, get_env, |path, source| match source {
        ToolchainSource::CliFlag | ToolchainSource::EnvVar(_) => path.is_dir(),
        ToolchainSource::CurrentExe
        | ToolchainSource::HomeCurrent
        | ToolchainSource::HomeDefault
        | ToolchainSource::RepoBuildToolchain => is_toolchain_root(path),
    })
    .map(|resolved| resolved.root)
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
    let sbom = check_sbom(&options.prefix);
    let rustup = check_rustup_link(&options.prefix, options.rustup_toolchain.as_deref());
    let compile_link = check_compile_link(&options.prefix, options.skip_compile_check);

    let checks = vec![
        binaries,
        sysroots,
        clang_runtimes,
        manifest,
        sbom,
        rustup,
        compile_link,
    ];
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

pub fn is_executable_file(path: &Path) -> bool {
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
    let lib_dir = prefix.join("lib");
    let libexec_dir = prefix.join("libexec");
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

    for lib in REQUIRED_LIBS {
        checked += 1;
        let path = lib_dir.join(lib);
        if !path.exists() {
            errors.push(format!(
                "missing required shared library '{}'",
                path.display()
            ));
        } else if !path.is_file() {
            errors.push(format!(
                "shared library '{}' is not a regular file",
                path.display()
            ));
        }
    }

    for libexec_bin in REQUIRED_LIBEXEC_BINARIES {
        checked += 1;
        let path = libexec_dir.join(libexec_bin);
        if !path.exists() {
            errors.push(format!(
                "missing required libexec binary '{}'",
                path.display()
            ));
        } else if !is_executable_file(&path) {
            errors.push(format!(
                "libexec binary '{}' is not executable",
                path.display()
            ));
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

    let rust_src_root = rustlib.join("src").join("rust").join("library");
    for rel_src in REQUIRED_RUST_SRC_FILES {
        checked += 1;
        let p = rust_src_root.join(rel_src);
        if !p.is_file() {
            errors.push(format!("missing required rust-src file '{}'", p.display()));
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

fn validate_manifest_rel_path(rel_path: &str) -> Result<PathBuf, &'static str> {
    if rel_path.is_empty() {
        return Err("empty path");
    }
    if rel_path.contains('\0') {
        return Err("path contains NUL byte");
    }
    if rel_path.contains('\\') {
        return Err("path contains backslash");
    }
    let path = Path::new(rel_path);
    if path.is_absolute() {
        return Err("absolute path is not allowed");
    }

    let mut normalized = PathBuf::new();
    let mut has_normal = false;
    for component in path.components() {
        match component {
            Component::Normal(seg) => {
                normalized.push(seg);
                has_normal = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                return Err("parent directory traversal ('..') is not allowed");
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err("absolute or prefixed path is not allowed");
            }
        }
    }

    if !has_normal {
        return Err("path does not refer to a file inside manifest base directory");
    }

    Ok(normalized)
}

/// Verify all regular-file SHA-256 entries in `manifest_path` relative to `base_dir`,
/// returning `(checked_count, errors)`.
pub fn verify_manifest_file_detailed(
    base_dir: &Path,
    manifest_path: &Path,
) -> (usize, Vec<String>) {
    let content = match fs::read_to_string(manifest_path) {
        Ok(c) => c,
        Err(err) => {
            return (
                0,
                vec![format!(
                    "failed to read manifest '{}': {err}",
                    manifest_path.display()
                )],
            );
        }
    };

    let canonical_base_target = if base_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base_dir
    };
    let canonical_base_dir = match fs::canonicalize(canonical_base_target) {
        Ok(dir) => dir,
        Err(err) => {
            return (
                0,
                vec![format!(
                    "failed to canonicalize manifest base directory '{}': {err}",
                    base_dir.display()
                )],
            );
        }
    };

    let mut indexed_errors: Vec<(usize, String)> = Vec::new();
    let mut entries: Vec<(usize, &str, PathBuf)> = Vec::new();

    for (line_idx, line) in content.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((expected, rel_path)) = parse_manifest_line(line) else {
            indexed_errors.push((
                line_idx,
                format!(
                    "malformed checksum line {} in '{}'",
                    line_idx + 1,
                    manifest_path.display()
                ),
            ));
            continue;
        };
        let normalized_rel = match validate_manifest_rel_path(rel_path) {
            Ok(rel) => rel,
            Err(reason) => {
                indexed_errors.push((
                    line_idx,
                    format!(
                        "invalid manifest path on line {} in '{}': {reason} ('{rel_path}')",
                        line_idx + 1,
                        manifest_path.display()
                    ),
                ));
                continue;
            }
        };
        let full_path = base_dir.join(normalized_rel);
        entries.push((line_idx, expected, full_path));
    }

    let checked = entries.len();
    let max_workers = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    indexed_errors.extend(verify_manifest_entries(
        &entries,
        &canonical_base_dir,
        max_workers,
    ));
    indexed_errors.sort_by_key(|(line_idx, _)| *line_idx);
    let mut errors: Vec<String> = indexed_errors.into_iter().map(|(_, err)| err).collect();

    if checked == 0 && errors.is_empty() {
        errors.push(format!(
            "manifest '{}' contains no checksum entries",
            manifest_path.display()
        ));
    }

    (checked, errors)
}

/// Verify all regular-file SHA-256 entries in `manifest_path` relative to `base_dir`.
///
/// Rejects malformed lines, path traversal, symlinks, missing files, digest mismatches,
/// and empty manifests. Returns the number of verified file entries on success.
pub fn verify_manifest_file(base_dir: &Path, manifest_path: &Path) -> Result<usize, Vec<String>> {
    let (checked, errors) = verify_manifest_file_detailed(base_dir, manifest_path);
    if errors.is_empty() {
        Ok(checked)
    } else {
        Err(errors)
    }
}

/// Generate a deterministic `MANIFEST.sha256` file for all regular files under `base_dir`
/// (excluding any top-level or nested `MANIFEST.sha256` file and skipping symlinks), sorted
/// in byte (`LC_ALL=C`) order with `<sha256>  ./<rel_path>\n` lines.
pub fn generate_manifest_file(base_dir: &Path, out_manifest: &Path) -> Result<usize, String> {
    generate_manifest_file_with_precomputed(base_dir, out_manifest, None)
}

/// Shared `MANIFEST.sha256` builder that optionally reuses precomputed lowercase hex digests
/// for files whose relative path starts with `prefix` (for example, `"toolchain/"`).
/// Files not present in the precomputed map are hashed in parallel via `sha256_file_nofollow`,
/// and the final manifest is written atomically via `write_atomic_file`.
pub(crate) fn generate_manifest_file_with_precomputed(
    base_dir: &Path,
    out_manifest: &Path,
    precomputed: Option<(&str, &HashMap<String, String>)>,
) -> Result<usize, String> {
    let mut rel_files: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_for_manifest(base_dir, base_dir, &mut rel_files)?;
    if rel_files.is_empty() {
        return Err(format!(
            "no regular files found to hash in '{}'",
            base_dir.display()
        ));
    }
    rel_files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let mut digests: Vec<Option<String>> = Vec::with_capacity(rel_files.len());
    let mut to_hash: Vec<(usize, &Path)> = Vec::new();

    for (idx, (rel, full)) in rel_files.iter().enumerate() {
        if let Some((prefix, precomputed_map)) = precomputed
            && let Some(stripped) = rel.strip_prefix(prefix)
            && let Some(digest) = precomputed_map.get(stripped)
        {
            digests.push(Some(digest.clone()));
            continue;
        }
        digests.push(None);
        to_hash.push((idx, full.as_path()));
    }

    if !to_hash.is_empty() {
        let max_workers = thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .min(to_hash.len());

        if max_workers <= 1 {
            for (idx, full) in to_hash {
                let digest = sha256_file_nofollow(full)
                    .map_err(|err| format!("failed to hash '{}': {err}", full.display()))?;
                digests[idx] = Some(digest);
            }
        } else {
            let next_idx = AtomicUsize::new(0);
            let worker_results: Vec<Result<Vec<(usize, String)>, String>> =
                thread::scope(|scope| {
                    let mut handles = Vec::with_capacity(max_workers);
                    for _ in 0..max_workers {
                        handles.push(scope.spawn(|| {
                            let mut local = Vec::new();
                            loop {
                                let job_idx = next_idx.fetch_add(1, Ordering::Relaxed);
                                let Some(&(idx, full)) = to_hash.get(job_idx) else {
                                    break;
                                };
                                let digest = sha256_file_nofollow(full).map_err(|err| {
                                    format!("failed to hash '{}': {err}", full.display())
                                })?;
                                local.push((idx, digest));
                            }
                            Ok(local)
                        }));
                    }
                    handles
                        .into_iter()
                        .map(|h| h.join().expect("manifest generation worker panicked"))
                        .collect()
                });
            for res in worker_results {
                for (idx, digest) in res? {
                    digests[idx] = Some(digest);
                }
            }
        }
    }

    let mut output = String::with_capacity(rel_files.len() * 96);
    for ((rel, _), digest) in rel_files.iter().zip(digests.iter()) {
        output.push_str(digest.as_deref().expect("all manifest entries hashed"));
        output.push_str("  ./");
        output.push_str(rel);
        output.push('\n');
    }

    write_atomic_file(out_manifest, output.as_bytes())?;
    Ok(rel_files.len())
}

fn collect_regular_files_for_manifest(
    root: &Path,
    current: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let entries = fs::read_dir(current)
        .map_err(|err| format!("failed to read directory '{}': {err}", current.display()))?;
    for entry in entries {
        let entry = entry
            .map_err(|err| format!("failed to read entry in '{}': {err}", current.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|err| format!("failed to stat '{}': {err}", path.display()))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            collect_regular_files_for_manifest(root, &path, out)?;
        } else if ft.is_file() {
            if path.file_name().and_then(|n| n.to_str()) == Some("MANIFEST.sha256") {
                continue;
            }
            let rel = path.strip_prefix(root).map_err(|err| {
                format!(
                    "failed to compute relative path for '{}': {err}",
                    path.display()
                )
            })?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel_str, path));
        }
    }
    Ok(())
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

    let (checked, errors) = verify_manifest_file_detailed(&base_dir, &manifest_path);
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

fn verify_manifest_entry(
    expected: &str,
    full_path: &Path,
    canonical_base_dir: &Path,
) -> Option<String> {
    let meta = match fs::symlink_metadata(full_path) {
        Ok(meta) => meta,
        Err(err) => {
            return Some(format!(
                "manifest file '{}' unreadable or missing: {err}",
                full_path.display()
            ));
        }
    };
    let file_type = meta.file_type();
    if file_type.is_symlink() {
        return Some(format!(
            "manifest file '{}' is a symlink (only regular files inside '{}' are allowed)",
            full_path.display(),
            canonical_base_dir.display()
        ));
    }
    if !file_type.is_file() {
        return Some(format!(
            "manifest file '{}' is not a regular file",
            full_path.display()
        ));
    }

    let Some(parent) = full_path.parent() else {
        return Some(format!(
            "manifest file '{}' has no parent directory inside '{}'",
            full_path.display(),
            canonical_base_dir.display()
        ));
    };
    let parent_target = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let canonical_parent = match fs::canonicalize(parent_target) {
        Ok(dir) => dir,
        Err(err) => {
            return Some(format!(
                "manifest file '{}' parent directory unreadable: {err}",
                full_path.display()
            ));
        }
    };
    if !canonical_parent.starts_with(canonical_base_dir) {
        return Some(format!(
            "manifest file '{}' resolves outside manifest base directory '{}'",
            full_path.display(),
            canonical_base_dir.display()
        ));
    }

    match sha256_file_nofollow(full_path) {
        Ok(actual) => {
            if !actual.eq_ignore_ascii_case(expected) {
                Some(format!(
                    "SHA-256 mismatch for '{}' (expected {}, got {})",
                    full_path.display(),
                    expected,
                    actual
                ))
            } else {
                None
            }
        }
        Err(err) => Some(format!(
            "manifest file '{}' unreadable or missing: {err}",
            full_path.display()
        )),
    }
}

fn verify_manifest_entries(
    entries: &[(usize, &str, PathBuf)],
    canonical_base_dir: &Path,
    max_workers: usize,
) -> Vec<(usize, String)> {
    let worker_count = max_workers.min(entries.len());
    if worker_count <= 1 {
        let mut errors = Vec::new();
        for (line_idx, expected, full_path) in entries {
            if let Some(err) = verify_manifest_entry(expected, full_path, canonical_base_dir) {
                errors.push((*line_idx, err));
            }
        }
        return errors;
    }

    let next_idx = AtomicUsize::new(0);
    let worker_errors: Vec<Vec<(usize, String)>> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            handles.push(scope.spawn(|| {
                let mut local_errors = Vec::new();
                loop {
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some((line_idx, expected, full_path)) = entries.get(idx) else {
                        break;
                    };
                    if let Some(err) =
                        verify_manifest_entry(expected, full_path, canonical_base_dir)
                    {
                        local_errors.push((*line_idx, err));
                    }
                }
                local_errors
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().expect("manifest hashing worker panicked"))
            .collect()
    });

    let mut errors = Vec::new();
    for local_errors in worker_errors {
        errors.extend(local_errors);
    }
    errors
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

fn resolve_sbom_path(prefix: &Path) -> Option<PathBuf> {
    let in_prefix = prefix.join("SBOM.spdx.json");
    if in_prefix.is_file() {
        return Some(in_prefix);
    }
    if prefix.file_name().and_then(|n| n.to_str()) == Some("toolchain")
        && let Some(parent) = prefix.parent()
    {
        let in_archive = parent.join("SBOM.spdx.json");
        if in_archive.is_file() {
            return Some(in_archive);
        }
    }
    None
}

fn validate_spdx_sbom(value: &JsonValue, path: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(obj) = value.as_object() else {
        errors.push(format!(
            "SBOM '{}' root must be a JSON object",
            path.display()
        ));
        return errors;
    };

    if obj.get("spdxVersion").and_then(JsonValue::as_str) != Some("SPDX-2.3") {
        errors.push(format!(
            "SBOM '{}' missing or invalid 'spdxVersion' (expected 'SPDX-2.3')",
            path.display()
        ));
    }
    if obj.get("dataLicense").and_then(JsonValue::as_str) != Some("CC0-1.0") {
        errors.push(format!(
            "SBOM '{}' missing or invalid 'dataLicense' (expected 'CC0-1.0')",
            path.display()
        ));
    }
    if obj.get("SPDXID").and_then(JsonValue::as_str) != Some("SPDXRef-DOCUMENT") {
        errors.push(format!(
            "SBOM '{}' missing or invalid 'SPDXID' (expected 'SPDXRef-DOCUMENT')",
            path.display()
        ));
    }
    if obj
        .get("name")
        .and_then(JsonValue::as_str)
        .is_none_or(|s| s.trim().is_empty())
    {
        errors.push(format!(
            "SBOM '{}' missing non-empty 'name'",
            path.display()
        ));
    }
    if obj
        .get("documentNamespace")
        .and_then(JsonValue::as_str)
        .is_none_or(|s| s.trim().is_empty())
    {
        errors.push(format!(
            "SBOM '{}' missing non-empty 'documentNamespace'",
            path.display()
        ));
    }
    match obj.get("creationInfo").and_then(JsonValue::as_object) {
        Some(ci) => {
            if ci
                .get("created")
                .and_then(JsonValue::as_str)
                .is_none_or(|s| s.trim().is_empty())
            {
                errors.push(format!(
                    "SBOM '{}' missing 'creationInfo.created'",
                    path.display()
                ));
            }
            if ci
                .get("creators")
                .and_then(JsonValue::as_array)
                .is_none_or(|arr| arr.is_empty())
            {
                errors.push(format!(
                    "SBOM '{}' missing non-empty 'creationInfo.creators'",
                    path.display()
                ));
            }
        }
        None => errors.push(format!(
            "SBOM '{}' missing 'creationInfo' object",
            path.display()
        )),
    }
    if obj
        .get("packages")
        .and_then(JsonValue::as_array)
        .is_none_or(|arr| arr.is_empty())
    {
        errors.push(format!(
            "SBOM '{}' missing non-empty 'packages' array",
            path.display()
        ));
    }

    errors
}

fn check_sbom(prefix: &Path) -> CheckCategoryReport {
    let Some(sbom_path) = resolve_sbom_path(prefix) else {
        return CheckCategoryReport {
            category: "sbom".to_string(),
            exit_code: EXIT_MANIFEST_FAILURE,
            status: CheckStatus::Fail,
            checked_count: 1,
            details: Vec::new(),
            errors: vec![format!(
                "missing SPDX SBOM file '{}'",
                prefix.join("SBOM.spdx.json").display()
            )],
            remediation: Some(
                "Re-extract a release archive containing SBOM.spdx.json and re-run scripts/install-toolchain.sh.".to_string(),
            ),
        };
    };

    let raw = match fs::read_to_string(&sbom_path) {
        Ok(content) => content,
        Err(err) => {
            return CheckCategoryReport {
                category: "sbom".to_string(),
                exit_code: EXIT_MANIFEST_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 1,
                details: Vec::new(),
                errors: vec![format!(
                    "failed to read SBOM '{}': {err}",
                    sbom_path.display()
                )],
                remediation: Some(
                    "Verify file permissions or re-install the toolchain from an intact release archive.".to_string(),
                ),
            };
        }
    };

    let errors = match parse_json(&raw) {
        Ok(parsed) => validate_spdx_sbom(&parsed, &sbom_path),
        Err(err) => vec![format!(
            "invalid JSON in SBOM '{}': {err}",
            sbom_path.display()
        )],
    };

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "SBOM.spdx.json is corrupted or does not conform to SPDX 2.3; re-download the release archive or regenerate it via scripts/package-release.sh.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "sbom".to_string(),
        exit_code: EXIT_MANIFEST_FAILURE,
        status,
        checked_count: 1,
        details: vec![format!("verified SPDX 2.3 SBOM at {}", sbom_path.display())],
        errors,
        remediation,
    }
}

fn validate_elf32(path: &Path, expected_machine: u16) -> Result<(), String> {
    use std::io::Read as _;

    let mut file = fs::File::open(path)
        .map_err(|err| format!("failed to read ELF output '{}': {err}", path.display()))?;
    let mut bytes = [0u8; 52];
    let mut read_total = 0usize;
    while read_total < bytes.len() {
        match file.read(&mut bytes[read_total..]) {
            Ok(0) => break,
            Ok(n) => read_total += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(format!(
                    "failed to read ELF output '{}': {err}",
                    path.display()
                ));
            }
        }
    }
    if read_total < 52 {
        return Err(format!(
            "output '{}' is too small ({read_total} bytes) to be a valid ELF32 file",
            path.display()
        ));
    }
    let hdr = rustauto_elf::parse_elf32_header(&bytes)
        .map_err(|err| format!("output '{}': {err}", path.display()))?;
    if hdr.e_type != ET_REL && hdr.e_type != ET_EXEC && hdr.e_type != ET_DYN {
        return Err(format!(
            "output '{}' has unexpected ELF e_type {} (expected ET_REL/ET_EXEC/ET_DYN)",
            path.display(),
            hdr.e_type
        ));
    }
    if hdr.e_machine != expected_machine {
        return Err(format!(
            "output '{}' has unexpected ELF e_machine {} (expected {expected_machine})",
            path.display(),
            hdr.e_machine
        ));
    }
    Ok(())
}

fn build_tool_path_env(prefix: &Path) -> OsString {
    let bin_dir = prefix.join("bin");
    match std::env::var_os("PATH") {
        Some(existing) if !existing.is_empty() => {
            let mut combined = OsString::from(bin_dir.as_os_str());
            combined.push(":");
            combined.push(existing);
            combined
        }
        _ => bin_dir.into_os_string(),
    }
}

fn run_smoke_command(
    label: &str,
    tool_path: &Path,
    args: &[String],
    work_dir: &Path,
    path_env: &OsStr,
    out_file: &Path,
    expected_machine: u16,
) -> Result<(), String> {
    let mut attempts = 0u8;
    let output = loop {
        match Command::new(tool_path)
            .args(args)
            .current_dir(work_dir)
            .env("PATH", path_env)
            .env_remove("RUSTC")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .output()
        {
            Ok(out) => break out,
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 5 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => {
                return Err(format!(
                    "{label}: failed to execute '{}': {err}",
                    tool_path.display()
                ));
            }
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first_line = stderr.lines().next().unwrap_or("").trim();
        let status_desc = output
            .status
            .code()
            .map(|c| format!("exit code {c}"))
            .unwrap_or_else(|| "terminated by signal".to_string());
        return if first_line.is_empty() {
            Err(format!(
                "{label}: '{}' failed ({status_desc})",
                tool_path.display()
            ))
        } else {
            Err(format!(
                "{label}: '{}' failed ({status_desc}): {first_line}",
                tool_path.display()
            ))
        };
    }

    validate_elf32(out_file, expected_machine).map_err(|err| format!("{label}: {err}"))
}

struct SmokeStep {
    label: String,
    tool_path: PathBuf,
    args: Vec<String>,
    out_file: PathBuf,
    expected_machine: u16,
}

struct TextSmokeStep {
    label: String,
    tool_path: PathBuf,
    args: Vec<String>,
    extra_env: Vec<(String, OsString)>,
    out_file: PathBuf,
    expected_substrings: Vec<&'static str>,
}

enum SmokeJob {
    Single(SmokeStep),
    CompileAndLink { compile: SmokeStep, link: SmokeStep },
    TextOutput(TextSmokeStep),
}

fn run_smoke_step(step: &SmokeStep, work_dir: &Path, path_env: &OsStr) -> Result<(), String> {
    run_smoke_command(
        &step.label,
        &step.tool_path,
        &step.args,
        work_dir,
        path_env,
        &step.out_file,
        step.expected_machine,
    )
}

fn run_text_smoke_step(
    step: &TextSmokeStep,
    work_dir: &Path,
    path_env: &OsStr,
) -> Result<(), String> {
    let mut attempts = 0u8;
    let output = loop {
        let mut cmd = Command::new(&step.tool_path);
        cmd.args(&step.args)
            .current_dir(work_dir)
            .env("PATH", path_env)
            .env_remove("RUSTC")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("LIBCLANG_PATH");
        for (k, v) in &step.extra_env {
            cmd.env(k, v);
        }
        match cmd.output() {
            Ok(out) => break out,
            Err(err) if err.kind() == std::io::ErrorKind::ExecutableFileBusy && attempts < 5 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => {
                return Err(format!(
                    "{}: failed to execute '{}': {err}",
                    step.label,
                    step.tool_path.display()
                ));
            }
        }
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first_line = stderr.lines().next().unwrap_or("").trim();
        let status_desc = output
            .status
            .code()
            .map(|c| format!("exit code {c}"))
            .unwrap_or_else(|| "terminated by signal".to_string());
        return if first_line.is_empty() {
            Err(format!(
                "{}: '{}' failed ({status_desc})",
                step.label,
                step.tool_path.display()
            ))
        } else {
            Err(format!(
                "{}: '{}' failed ({status_desc}): {first_line}",
                step.label,
                step.tool_path.display()
            ))
        };
    }

    let content = fs::read_to_string(&step.out_file).map_err(|err| {
        format!(
            "{}: failed to read generated output '{}': {err}",
            step.label,
            step.out_file.display()
        )
    })?;
    if content.trim().is_empty() {
        return Err(format!(
            "{}: generated output '{}' is empty",
            step.label,
            step.out_file.display()
        ));
    }
    for expected in &step.expected_substrings {
        if !content.contains(expected) {
            return Err(format!(
                "{}: generated output '{}' missing expected symbol '{expected}'",
                step.label,
                step.out_file.display()
            ));
        }
    }
    Ok(())
}

fn run_smoke_job(job: &SmokeJob, work_dir: &Path, path_env: &OsStr) -> Option<String> {
    match job {
        SmokeJob::Single(step) => run_smoke_step(step, work_dir, path_env).err(),
        SmokeJob::CompileAndLink { compile, link } => {
            if let Err(err) = run_smoke_step(compile, work_dir, path_env) {
                return Some(err);
            }
            run_smoke_step(link, work_dir, path_env).err()
        }
        SmokeJob::TextOutput(step) => run_text_smoke_step(step, work_dir, path_env).err(),
    }
}

fn run_compile_link_jobs(
    jobs: &[SmokeJob],
    work_dir: &Path,
    path_env: &OsStr,
    max_workers: usize,
) -> Vec<String> {
    let worker_count = max_workers.min(jobs.len());
    if worker_count <= 1 {
        let mut errors = Vec::new();
        for job in jobs {
            if let Some(err) = run_smoke_job(job, work_dir, path_env) {
                errors.push(err);
            }
        }
        return errors;
    }

    let next_idx = AtomicUsize::new(0);
    let worker_errors: Vec<Vec<(usize, String)>> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            handles.push(scope.spawn(|| {
                let mut local_errors = Vec::new();
                loop {
                    let job_idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(job_idx) else {
                        break;
                    };
                    if let Some(err) = run_smoke_job(job, work_dir, path_env) {
                        local_errors.push((job_idx, err));
                    }
                }
                local_errors
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().expect("compile-link smoke worker panicked"))
            .collect()
    });

    let mut indexed_errors = Vec::new();
    for local_errors in worker_errors {
        indexed_errors.extend(local_errors);
    }
    indexed_errors.sort_by_key(|(job_idx, _)| *job_idx);
    indexed_errors.into_iter().map(|(_, err)| err).collect()
}

struct SmokeSources<'a> {
    nostd: &'a Path,
    std: &'a Path,
    c11: &'a Path,
    cpp17: &'a Path,
    lld: &'a Path,
    ffi_h: &'a Path,
    ffi_rs: &'a Path,
}

fn build_compile_link_jobs(
    prefix: &Path,
    work_dir: &Path,
    sources: &SmokeSources<'_>,
) -> Vec<SmokeJob> {
    let bin_dir = prefix.join("bin");
    let lib_dir = prefix.join("lib");
    let rustc_bin = bin_dir.join("rustc");
    let clang_bin = bin_dir.join("clang");
    let clangxx_bin = bin_dir.join("clang++");
    let lld_bin = bin_dir.join("lld");
    let bindgen_bin = bin_dir.join("bindgen");
    let cbindgen_bin = bin_dir.join("cbindgen");

    let prefix_str = prefix.to_string_lossy().into_owned();
    let nostd_src_str = sources.nostd.to_string_lossy().into_owned();
    let std_src_str = sources.std.to_string_lossy().into_owned();
    let c11_src_str = sources.c11.to_string_lossy().into_owned();
    let cpp17_src_str = sources.cpp17.to_string_lossy().into_owned();
    let lld_src_str = sources.lld.to_string_lossy().into_owned();
    let ffi_h_src_str = sources.ffi_h.to_string_lossy().into_owned();
    let ffi_rs_src_str = sources.ffi_rs.to_string_lossy().into_owned();

    let mut jobs = Vec::with_capacity(21);

    let nostd_targets: &[(&str, &str, u16)] = &[
        ("tc162", "tricore-tc162-unknown-none-eabi", EM_TRICORE),
        ("tc18", "tricore-tc18-unknown-none-eabi", EM_TRICORE),
        ("g3m", "rh850-g3m-unknown-none-eabi", EM_V800),
        ("g4mh", "rh850-g4mh-unknown-none-eabi", EM_V800),
    ];
    for (tag, triple, machine) in nostd_targets {
        let out_file = work_dir.join(format!("nostd_{tag}.elf"));
        let out_str = out_file.to_string_lossy().into_owned();
        jobs.push(SmokeJob::Single(SmokeStep {
            label: format!("rustc no_std ({triple})"),
            tool_path: rustc_bin.clone(),
            args: vec![
                "--sysroot".to_string(),
                prefix_str.clone(),
                "--target".to_string(),
                (*triple).to_string(),
                "--crate-type".to_string(),
                "bin".to_string(),
                "--edition".to_string(),
                "2024".to_string(),
                "-C".to_string(),
                "opt-level=2".to_string(),
                "-C".to_string(),
                "link-arg=-Tdefault.ld".to_string(),
                "-C".to_string(),
                "link-arg=-l:start.o".to_string(),
                nostd_src_str.clone(),
                "-o".to_string(),
                out_str,
            ],
            out_file,
            expected_machine: *machine,
        }));
    }

    let std_targets: &[(&str, &str, u16)] = &[
        ("tc162", "tricore-tc162-unknown-rustauto-eabi", EM_TRICORE),
        ("tc18", "tricore-tc18-unknown-rustauto-eabi", EM_TRICORE),
        ("g3m", "rh850-g3m-unknown-rustauto-eabi", EM_V800),
        ("g4mh", "rh850-g4mh-unknown-rustauto-eabi", EM_V800),
    ];
    for (tag, triple, machine) in std_targets {
        let out_file = work_dir.join(format!("std_{tag}.elf"));
        let out_str = out_file.to_string_lossy().into_owned();
        jobs.push(SmokeJob::Single(SmokeStep {
            label: format!("rustc std ({triple})"),
            tool_path: rustc_bin.clone(),
            args: vec![
                "--sysroot".to_string(),
                prefix_str.clone(),
                "--target".to_string(),
                (*triple).to_string(),
                "--crate-type".to_string(),
                "bin".to_string(),
                "--edition".to_string(),
                "2024".to_string(),
                "-C".to_string(),
                "opt-level=2".to_string(),
                std_src_str.clone(),
                "-o".to_string(),
                out_str,
            ],
            out_file,
            expected_machine: *machine,
        }));
    }

    let clang_targets: &[(&str, &str, &str, u16)] = &[
        (
            "tc162",
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc37x",
            EM_TRICORE,
        ),
        (
            "tc18",
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            EM_TRICORE,
        ),
        (
            "g3m",
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g3m",
            EM_V800,
        ),
        (
            "g4mh",
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g4mh",
            EM_V800,
        ),
    ];
    for (tag, target_flag, cpu_flag, machine) in clang_targets {
        let c_out = work_dir.join(format!("c11_{tag}.elf"));
        let c_out_str = c_out.to_string_lossy().into_owned();
        jobs.push(SmokeJob::Single(SmokeStep {
            label: format!("clang C11 ({tag})"),
            tool_path: clang_bin.clone(),
            args: vec![
                (*target_flag).to_string(),
                (*cpu_flag).to_string(),
                "-std=c11".to_string(),
                "-O2".to_string(),
                c11_src_str.clone(),
                "-o".to_string(),
                c_out_str,
            ],
            out_file: c_out,
            expected_machine: *machine,
        }));

        let cpp_out = work_dir.join(format!("cpp17_{tag}.elf"));
        let cpp_out_str = cpp_out.to_string_lossy().into_owned();
        jobs.push(SmokeJob::Single(SmokeStep {
            label: format!("clang++ C++17 ({tag})"),
            tool_path: clangxx_bin.clone(),
            args: vec![
                (*target_flag).to_string(),
                (*cpu_flag).to_string(),
                "-std=c++17".to_string(),
                "-O2".to_string(),
                cpp17_src_str.clone(),
                "-o".to_string(),
                cpp_out_str,
            ],
            out_file: cpp_out,
            expected_machine: *machine,
        }));
    }

    let lld_targets: &[(&str, &str, &str, u16)] = &[
        (
            "tc162",
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc37x",
            EM_TRICORE,
        ),
        (
            "g4mh",
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g4mh",
            EM_V800,
        ),
    ];
    for (tag, target_flag, cpu_flag, machine) in lld_targets {
        let obj_file = work_dir.join(format!("lld_{tag}.o"));
        let obj_str = obj_file.to_string_lossy().into_owned();
        let elf_file = work_dir.join(format!("lld_{tag}.elf"));
        let elf_str = elf_file.to_string_lossy().into_owned();
        jobs.push(SmokeJob::CompileAndLink {
            compile: SmokeStep {
                label: format!("clang object ({tag})"),
                tool_path: clang_bin.clone(),
                args: vec![
                    (*target_flag).to_string(),
                    (*cpu_flag).to_string(),
                    "-ffreestanding".to_string(),
                    "-fno-builtin".to_string(),
                    "-c".to_string(),
                    lld_src_str.clone(),
                    "-o".to_string(),
                    obj_str.clone(),
                ],
                out_file: obj_file,
                expected_machine: *machine,
            },
            link: SmokeStep {
                label: format!("lld link ({tag})"),
                tool_path: lld_bin.clone(),
                args: vec![
                    "-flavor".to_string(),
                    "gnu".to_string(),
                    "-e".to_string(),
                    "_start".to_string(),
                    obj_str,
                    "-o".to_string(),
                    elf_str,
                ],
                out_file: elf_file,
                expected_machine: *machine,
            },
        });
    }

    let bindgen_targets: &[(&str, &str, &str)] = &[
        ("tc162", "--target=tricore-unknown-none-eabi", "-mcpu=tc37x"),
        (
            "g4mh",
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g4mh",
        ),
    ];
    for (tag, target_flag, cpu_flag) in bindgen_targets {
        let out_file = work_dir.join(format!("bindgen_{tag}.rs"));
        let out_str = out_file.to_string_lossy().into_owned();
        jobs.push(SmokeJob::TextOutput(TextSmokeStep {
            label: format!("bindgen ({tag})"),
            tool_path: bindgen_bin.clone(),
            args: vec![
                ffi_h_src_str.clone(),
                "--use-core".to_string(),
                "--no-layout-tests".to_string(),
                "--output".to_string(),
                out_str,
                "--".to_string(),
                (*target_flag).to_string(),
                (*cpu_flag).to_string(),
                "-ffreestanding".to_string(),
            ],
            extra_env: vec![(
                "LIBCLANG_PATH".to_string(),
                lib_dir.as_os_str().to_os_string(),
            )],
            out_file,
            expected_substrings: vec!["FfiSmoke", "ffi_smoke_add"],
        }));
    }

    let cbindgen_out = work_dir.join("cbindgen_smoke.h");
    let cbindgen_out_str = cbindgen_out.to_string_lossy().into_owned();
    jobs.push(SmokeJob::TextOutput(TextSmokeStep {
        label: "cbindgen (c)".to_string(),
        tool_path: cbindgen_bin,
        args: vec![
            "--lang".to_string(),
            "c".to_string(),
            "--output".to_string(),
            cbindgen_out_str,
            ffi_rs_src_str,
        ],
        extra_env: Vec::new(),
        out_file: cbindgen_out,
        expected_substrings: vec!["SwcSample", "swc_eval"],
    }));

    jobs
}

fn check_compile_link(prefix: &Path, skip: bool) -> CheckCategoryReport {
    let max_workers = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    check_compile_link_with_workers(prefix, skip, max_workers)
}

fn check_compile_link_with_workers(
    prefix: &Path,
    skip: bool,
    max_workers: usize,
) -> CheckCategoryReport {
    if skip {
        return CheckCategoryReport {
            category: "compile-link".to_string(),
            exit_code: EXIT_COMPILE_LINK_FAILURE,
            status: CheckStatus::Skipped,
            checked_count: 0,
            details: vec!["skipped via --skip-compile-check".to_string()],
            errors: Vec::new(),
            remediation: None,
        };
    }

    let temp_guard = match PrivateTempDir::new_with_suffix("rustauto_self_test", "compile_link") {
        Ok(guard) => guard,
        Err(err) => {
            return CheckCategoryReport {
                category: "compile-link".to_string(),
                exit_code: EXIT_COMPILE_LINK_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 0,
                details: Vec::new(),
                errors: vec![err],
                remediation: Some(
                    "Ensure TMPDIR is writable and has sufficient free space, then re-run rustauto-self-test.".to_string(),
                ),
            };
        }
    };

    let work_dir = temp_guard.path();
    let nostd_src = work_dir.join("nostd_smoke.rs");
    let std_src = work_dir.join("std_smoke.rs");
    let c11_src = work_dir.join("c11_smoke.c");
    let cpp17_src = work_dir.join("cpp17_smoke.cpp");
    let lld_src = work_dir.join("lld_smoke.c");
    let ffi_h_src = work_dir.join("ffi_smoke.h");
    let ffi_rs_src = work_dir.join("ffi_smoke.rs");

    let sources: &[(&Path, &str)] = &[
        (
            &nostd_src,
            "#![no_std]\n#![no_main]\n#[panic_handler]\nfn panic(_: &core::panic::PanicInfo) -> ! { loop { core::hint::spin_loop(); } }\n#[unsafe(no_mangle)]\npub extern \"C\" fn rust_main() -> u32 { 42 }\n",
        ),
        (
            &std_src,
            "fn main() {\n    let v = vec![1u32, 2, 3];\n    let sum: u32 = v.iter().sum();\n    assert_eq!(sum, 6);\n}\n",
        ),
        (
            &c11_src,
            "#include <stdint.h>\nint main(void) {\n    volatile uint32_t x = 40;\n    return (int)(x + 2);\n}\n",
        ),
        (
            &cpp17_src,
            "#include <cstdint>\nstruct Adder { uint32_t base; constexpr uint32_t add(uint32_t v) const { return base + v; } };\nint main() {\n    constexpr Adder a{40};\n    volatile uint32_t x = a.add(2);\n    return static_cast<int>(x);\n}\n",
        ),
        (&lld_src, "void _start(void) { for (;;) {} }\n"),
        (
            &ffi_h_src,
            "#include <stdint.h>\ntypedef struct FfiSmoke {\n    uint32_t value;\n} FfiSmoke;\nuint32_t ffi_smoke_add(const FfiSmoke *s, uint32_t delta);\n",
        ),
        (
            &ffi_rs_src,
            "#[repr(C)]\npub struct SwcSample {\n    pub value: u32,\n}\n#[unsafe(no_mangle)]\npub extern \"C\" fn swc_eval(sample: *const SwcSample) -> u32 {\n    let _ = sample;\n    0\n}\n",
        ),
    ];

    for (path, content) in sources {
        if let Err(err) = write_private_file(path, content.as_bytes()) {
            return CheckCategoryReport {
                category: "compile-link".to_string(),
                exit_code: EXIT_COMPILE_LINK_FAILURE,
                status: CheckStatus::Fail,
                checked_count: 0,
                details: Vec::new(),
                errors: vec![format!(
                    "failed to write smoke test source '{}': {err}",
                    path.display()
                )],
                remediation: Some(
                    "Ensure TMPDIR is writable and has sufficient free space, then re-run rustauto-self-test.".to_string(),
                ),
            };
        }
    }

    let path_env = build_tool_path_env(prefix);
    let smoke_sources = SmokeSources {
        nostd: &nostd_src,
        std: &std_src,
        c11: &c11_src,
        cpp17: &cpp17_src,
        lld: &lld_src,
        ffi_h: &ffi_h_src,
        ffi_rs: &ffi_rs_src,
    };
    let jobs = build_compile_link_jobs(prefix, work_dir, &smoke_sources);
    let checked = jobs.len();
    let errors = run_compile_link_jobs(&jobs, work_dir, &path_env, max_workers);

    let status = if errors.is_empty() {
        CheckStatus::Pass
    } else {
        CheckStatus::Fail
    };
    let remediation = if errors.is_empty() {
        None
    } else {
        Some(
            "Verify host shared libraries (ldd <prefix>/bin/rustc <prefix>/bin/clang <prefix>/bin/lld <prefix>/bin/bindgen <prefix>/bin/cbindgen <prefix>/lib/libclang.so), ensure the installed toolchain prefix matches this host architecture, or re-install from a verified release archive.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "compile-link".to_string(),
        exit_code: EXIT_COMPILE_LINK_FAILURE,
        status,
        checked_count: checked,
        details: vec![
            "verified rustc (no_std + std), clang (C11), clang++ (C++17), lld, bindgen (with bundled libclang), and cbindgen across TriCore (tc162, tc18) and RH850 (g3m, g4mh)".to_string(),
        ],
        errors,
        remediation,
    }
}

#[cfg(test)]
mod tests;
