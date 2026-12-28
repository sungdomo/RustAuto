use crate::ValidationProfile;
use crate::catalog::TARGET_CATALOG;
use crate::json::{JsonValue, parse_json};
use crate::sha256::sha256_file_nofollow;
use crate::toolchain::{
    ToolchainDiscoveryContext, ToolchainDiscoveryError, ToolchainSource,
    discover_toolchain_root_with_env,
};
use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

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
    "clippy-driver",
    "cargo-clippy",
    "rustfmt",
    "cargo-fmt",
    "rust-analyzer-proc-macro-srv",
];

pub const REQUIRED_LIBEXEC_BINARIES: &[&str] = &["rust-analyzer-proc-macro-srv"];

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
];

pub const REQUIRED_CLANG_MULTILIB_FILES: &[&str] = &[
    "lib/crt0.o",
    "lib/libc.a",
    "lib/libm.a",
    "lib/default.ld",
    "lib/libclang_rt.builtins.a",
    "lib/libc++.a",
];

const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
const ELFCLASS32: u8 = 1;
const ELFDATA2LSB: u8 = 1;
const EV_CURRENT: u8 = 1;
const ET_REL: u16 = 1;
const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_V800: u16 = 36;
const EM_TRICORE: u16 = 44;

static COMPILE_TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_TEMP_DIR_ATTEMPTS: usize = 64;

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
/// (`<prefix>/bin/rustauto-self-test`), `~/.local/rustauto/current`, `~/.local/rustauto`,
/// and `<repo_root>/build/toolchain`.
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
    discover_toolchain_root_with_env(
        &ctx,
        |key| std::env::var(key).ok(),
        |path, source| {
            matches!(
                source,
                ToolchainSource::CliFlag | ToolchainSource::EnvVar(_) | ToolchainSource::CurrentExe
            ) || path.is_dir()
        },
    )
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
    let mut rel_files: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_for_manifest(base_dir, base_dir, &mut rel_files)?;
    if rel_files.is_empty() {
        return Err(format!(
            "no regular files found to hash in '{}'",
            base_dir.display()
        ));
    }
    rel_files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let max_workers = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(rel_files.len());

    struct HashedManifestEntry {
        idx: usize,
        digest: String,
        rel: String,
    }

    let mut hashed: Vec<HashedManifestEntry> = if max_workers <= 1 {
        let mut out = Vec::with_capacity(rel_files.len());
        for (idx, (rel, full)) in rel_files.iter().enumerate() {
            let digest = sha256_file_nofollow(full)
                .map_err(|err| format!("failed to hash '{}': {err}", full.display()))?;
            out.push(HashedManifestEntry {
                idx,
                digest,
                rel: rel.clone(),
            });
        }
        out
    } else {
        let next_idx = AtomicUsize::new(0);
        let worker_results: Vec<Result<Vec<HashedManifestEntry>, String>> =
            thread::scope(|scope| {
                let mut handles = Vec::with_capacity(max_workers);
                for _ in 0..max_workers {
                    handles.push(scope.spawn(|| {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                            let Some((rel, full)) = rel_files.get(idx) else {
                                break;
                            };
                            let digest = sha256_file_nofollow(full).map_err(|err| {
                                format!("failed to hash '{}': {err}", full.display())
                            })?;
                            local.push(HashedManifestEntry {
                                idx,
                                digest,
                                rel: rel.clone(),
                            });
                        }
                        Ok(local)
                    }));
                }
                handles
                    .into_iter()
                    .map(|h| h.join().expect("manifest generation worker panicked"))
                    .collect()
            });
        let mut combined = Vec::with_capacity(rel_files.len());
        for res in worker_results {
            combined.extend(res?);
        }
        combined
    };

    hashed.sort_by_key(|entry| entry.idx);
    let mut output = String::with_capacity(hashed.len() * 96);
    for entry in &hashed {
        output.push_str(&entry.digest);
        output.push_str("  ./");
        output.push_str(&entry.rel);
        output.push('\n');
    }

    if let Some(parent) = out_manifest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create parent directory for '{}': {err}",
                out_manifest.display()
            )
        })?;
    }
    let tmp_name = format!(
        ".{}.tmp.{}",
        out_manifest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("MANIFEST.sha256"),
        std::process::id()
    );
    let tmp_path = out_manifest
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(tmp_name);
    fs::write(&tmp_path, output.as_bytes()).map_err(|err| {
        format!(
            "failed to write temporary manifest '{}': {err}",
            tmp_path.display()
        )
    })?;
    if let Err(err) = fs::rename(&tmp_path, out_manifest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to finalize manifest '{}': {err}",
            out_manifest.display()
        ));
    }

    Ok(hashed.len())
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

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(stem: &str) -> Result<Self, String> {
        Self::new_in(&std::env::temp_dir(), stem)
    }

    fn new_in(base_dir: &Path, stem: &str) -> Result<Self, String> {
        let pid = std::process::id();
        Self::new_in_with(base_dir, || {
            let seq = COMPILE_TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let rand_hex = random_hex_128(pid, seq);
            format!("rustauto_self_test_{pid}_{seq}_{rand_hex}_{stem}")
        })
    }

    fn new_in_with<F>(base_dir: &Path, mut next_name: F) -> Result<Self, String>
    where
        F: FnMut() -> String,
    {
        let mut builder = DirBuilder::new();
        builder.recursive(false);
        #[cfg(unix)]
        builder.mode(0o700);

        for _ in 0..MAX_TEMP_DIR_ATTEMPTS {
            let candidate = base_dir.join(next_name());
            match builder.create(&candidate) {
                Ok(()) => return Ok(Self { path: candidate }),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(format!(
                        "failed to create isolated temporary directory '{}': {err}",
                        candidate.display()
                    ));
                }
            }
        }

        Err(format!(
            "failed to create isolated temporary directory under '{}' after {MAX_TEMP_DIR_ATTEMPTS} attempts: path collisions",
            base_dir.display()
        ))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn random_hex_128(pid: u32, seq: u64) -> String {
    let mut bytes = [0u8; 16];
    let filled_from_os = fill_os_random(&mut bytes);
    if !filled_from_os {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u32(pid);
        h1.write_u64(seq);
        h1.write_u128(nanos);
        let a = h1.finish();

        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(a);
        h2.write_u64(seq.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let b = h2.finish();

        bytes[..8].copy_from_slice(&a.to_le_bytes());
        bytes[8..].copy_from_slice(&b.to_le_bytes());
    }

    let mut hex = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(unix)]
fn fill_os_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(buf))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_buf: &mut [u8]) -> bool {
    false
}

fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(path)?;
    file.write_all(contents)
}

fn validate_elf32(path: &Path, expected_machine: u16) -> Result<(), String> {
    let bytes = fs::read(path)
        .map_err(|err| format!("failed to read ELF output '{}': {err}", path.display()))?;
    if bytes.len() < 52 {
        return Err(format!(
            "output '{}' is too small ({} bytes) to be a valid ELF32 file",
            path.display(),
            bytes.len()
        ));
    }
    if &bytes[0..4] != ELF_MAGIC {
        return Err(format!(
            "output '{}' does not start with ELF magic bytes",
            path.display()
        ));
    }
    if bytes[4] != ELFCLASS32 {
        return Err(format!(
            "output '{}' has unexpected ELF class {} (expected ELFCLASS32={})",
            path.display(),
            bytes[4],
            ELFCLASS32
        ));
    }
    if bytes[5] != ELFDATA2LSB {
        return Err(format!(
            "output '{}' has unexpected ELF endianness {} (expected ELFDATA2LSB={})",
            path.display(),
            bytes[5],
            ELFDATA2LSB
        ));
    }
    if bytes[6] != EV_CURRENT {
        return Err(format!(
            "output '{}' has unexpected ELF version {} (expected EV_CURRENT={})",
            path.display(),
            bytes[6],
            EV_CURRENT
        ));
    }
    let e_type = u16::from_le_bytes([bytes[16], bytes[17]]);
    if e_type != ET_REL && e_type != ET_EXEC && e_type != ET_DYN {
        return Err(format!(
            "output '{}' has unexpected ELF e_type {e_type} (expected ET_REL/ET_EXEC/ET_DYN)",
            path.display()
        ));
    }
    let e_machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if e_machine != expected_machine {
        return Err(format!(
            "output '{}' has unexpected ELF e_machine {e_machine} (expected {expected_machine})",
            path.display()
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
    let output = Command::new(tool_path)
        .args(args)
        .current_dir(work_dir)
        .env("PATH", path_env)
        .env_remove("RUSTC")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .output()
        .map_err(|err| {
            format!(
                "{label}: failed to execute '{}': {err}",
                tool_path.display()
            )
        })?;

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

enum SmokeJob {
    Single(SmokeStep),
    CompileAndLink { compile: SmokeStep, link: SmokeStep },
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

fn run_smoke_job(job: &SmokeJob, work_dir: &Path, path_env: &OsStr) -> Option<String> {
    match job {
        SmokeJob::Single(step) => run_smoke_step(step, work_dir, path_env).err(),
        SmokeJob::CompileAndLink { compile, link } => {
            if let Err(err) = run_smoke_step(compile, work_dir, path_env) {
                return Some(err);
            }
            run_smoke_step(link, work_dir, path_env).err()
        }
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

fn build_compile_link_jobs(
    prefix: &Path,
    work_dir: &Path,
    nostd_src: &Path,
    std_src: &Path,
    c11_src: &Path,
    cpp17_src: &Path,
    lld_src: &Path,
) -> Vec<SmokeJob> {
    let bin_dir = prefix.join("bin");
    let rustc_bin = bin_dir.join("rustc");
    let clang_bin = bin_dir.join("clang");
    let clangxx_bin = bin_dir.join("clang++");
    let lld_bin = bin_dir.join("lld");

    let prefix_str = prefix.to_string_lossy().into_owned();
    let nostd_src_str = nostd_src.to_string_lossy().into_owned();
    let std_src_str = std_src.to_string_lossy().into_owned();
    let c11_src_str = c11_src.to_string_lossy().into_owned();
    let cpp17_src_str = cpp17_src.to_string_lossy().into_owned();
    let lld_src_str = lld_src.to_string_lossy().into_owned();

    let mut jobs = Vec::with_capacity(18);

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

    let temp_guard = match TempDirGuard::new("compile_link") {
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
    let jobs = build_compile_link_jobs(
        prefix, work_dir, &nostd_src, &std_src, &c11_src, &cpp17_src, &lld_src,
    );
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
            "Verify host shared libraries (ldd <prefix>/bin/rustc <prefix>/bin/clang <prefix>/bin/lld), ensure the installed toolchain prefix matches this host architecture, or re-install from a verified release archive.".to_string(),
        )
    };

    CheckCategoryReport {
        category: "compile-link".to_string(),
        exit_code: EXIT_COMPILE_LINK_FAILURE,
        status,
        checked_count: checked,
        details: vec![
            "verified rustc (no_std + std), clang (C11), clang++ (C++17), and lld across TriCore (tc162, tc18) and RH850 (g3m, g4mh)".to_string(),
        ],
        errors,
        remediation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256::sha256_bytes;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_DIR_ID: AtomicUsize = AtomicUsize::new(0);

    fn unique_test_dir(stem: &str) -> PathBuf {
        let id = TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rustauto_self_test_{}_{}_{}",
            std::process::id(),
            id,
            stem
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn check_manifest_passes_multiple_files_with_uneven_sizes() {
        let dir = unique_test_dir("manifest_multi_pass");
        let mut manifest = String::new();

        for i in 0..16usize {
            let rel = format!("file_{i:02}.bin");
            let payload = vec![(i as u8).wrapping_mul(37); (i + 1) * 4096];
            fs::write(dir.join(&rel), &payload).unwrap();
            let digest = sha256_bytes(&payload);
            let digest_str = if i % 2 == 0 {
                digest.to_uppercase()
            } else {
                digest
            };
            let prefix = if i % 3 == 0 { "./" } else { "" };
            manifest.push_str(&format!("{digest_str}  {prefix}{rel}\n"));
        }

        let manifest_path = dir.join("MANIFEST.sha256");
        fs::write(&manifest_path, manifest).unwrap();

        let mut warnings = Vec::new();
        let report = check_manifest(&dir, Some(&manifest_path), &mut warnings);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(report.status, CheckStatus::Pass);
        assert_eq!(report.checked_count, 16);
        assert!(report.errors.is_empty(), "errors={:?}", report.errors);
        assert!(report.remediation.is_none());
        assert!(warnings.is_empty());
    }

    #[test]
    fn check_manifest_preserves_deterministic_line_order_across_error_types() {
        let dir = unique_test_dir("manifest_error_order");

        let ok_payload = b"valid-file-content";
        let ok_digest = sha256_bytes(ok_payload);
        fs::write(dir.join("ok.bin"), ok_payload).unwrap();

        let bad1_payload = vec![0xAA; 128 * 1024];
        fs::write(dir.join("bad1.bin"), &bad1_payload).unwrap();
        let bad2_payload = b"small-mismatch";
        fs::write(dir.join("bad2.bin"), bad2_payload).unwrap();

        let wrong_digest_1 = "0".repeat(64);
        let wrong_digest_2 = "f".repeat(64);

        let manifest_content = format!(
            "not-a-valid-line\n\
             {wrong_digest_1}  ./bad1.bin\n\
             \n\
             {ok_digest}  ./missing_a.bin\n\
             {ok_digest}  ./ok.bin\n\
             another bad line\n\
             {wrong_digest_2}  ./bad2.bin\n\
             {ok_digest}  ./missing_b.bin\n"
        );
        let manifest_path = dir.join("MANIFEST.sha256");
        fs::write(&manifest_path, &manifest_content).unwrap();

        let mut warnings = Vec::new();
        let report = check_manifest(&dir, Some(&manifest_path), &mut warnings);

        assert_eq!(report.status, CheckStatus::Fail);
        assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
        assert_eq!(report.checked_count, 5);
        assert!(report.remediation.is_some());
        assert_eq!(report.errors.len(), 6, "errors={:?}", report.errors);

        assert!(
            report.errors[0].contains("malformed checksum line 1"),
            "err0={}",
            report.errors[0]
        );
        assert!(
            report.errors[1].contains("SHA-256 mismatch") && report.errors[1].contains("bad1.bin"),
            "err1={}",
            report.errors[1]
        );
        assert!(
            report.errors[2].contains("unreadable or missing")
                && report.errors[2].contains("missing_a.bin"),
            "err2={}",
            report.errors[2]
        );
        assert!(
            report.errors[3].contains("malformed checksum line 6"),
            "err3={}",
            report.errors[3]
        );
        assert!(
            report.errors[4].contains("SHA-256 mismatch") && report.errors[4].contains("bad2.bin"),
            "err4={}",
            report.errors[4]
        );
        assert!(
            report.errors[5].contains("unreadable or missing")
                && report.errors[5].contains("missing_b.bin"),
            "err5={}",
            report.errors[5]
        );

        // Verify exact parity between 1-worker and multi-worker hashing paths.
        let entries = vec![
            (1, wrong_digest_1.as_str(), dir.join("bad1.bin")),
            (3, ok_digest.as_str(), dir.join("missing_a.bin")),
            (4, ok_digest.as_str(), dir.join("ok.bin")),
            (6, wrong_digest_2.as_str(), dir.join("bad2.bin")),
            (7, ok_digest.as_str(), dir.join("missing_b.bin")),
        ];
        let canonical_dir = fs::canonicalize(&dir).unwrap();
        let mut serial_errors = verify_manifest_entries(&entries, &canonical_dir, 1);
        serial_errors.sort_by_key(|(idx, _)| *idx);
        for _ in 0..8 {
            let mut parallel_errors = verify_manifest_entries(&entries, &canonical_dir, 4);
            parallel_errors.sort_by_key(|(idx, _)| *idx);
            assert_eq!(parallel_errors, serial_errors);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_manifest_handles_single_entry_and_empty_manifests() {
        let dir = unique_test_dir("manifest_single_and_empty");
        let payload = b"single-entry-data";
        fs::write(dir.join("only.bin"), payload).unwrap();
        let digest = sha256_bytes(payload);

        // Single valid entry passes via the single-thread fast path.
        let single_ok = dir.join("single_ok.sha256");
        fs::write(&single_ok, format!("{digest}  ./only.bin\n")).unwrap();
        let mut warnings = Vec::new();
        let ok_report = check_manifest(&dir, Some(&single_ok), &mut warnings);
        assert_eq!(ok_report.status, CheckStatus::Pass);
        assert_eq!(ok_report.checked_count, 1);
        assert!(ok_report.errors.is_empty());

        // Single mismatched entry fails with exact mismatch diagnostic.
        let single_bad = dir.join("single_bad.sha256");
        fs::write(&single_bad, format!("{}  ./only.bin\n", "a".repeat(64))).unwrap();
        let bad_report = check_manifest(&dir, Some(&single_bad), &mut warnings);
        assert_eq!(bad_report.status, CheckStatus::Fail);
        assert_eq!(bad_report.checked_count, 1);
        assert_eq!(bad_report.errors.len(), 1);
        assert!(bad_report.errors[0].contains("SHA-256 mismatch"));

        // Empty and whitespace-only manifests fail with the empty-manifest error.
        for (name, content) in [("empty.sha256", ""), ("blank.sha256", "  \n\t\n")] {
            let empty_manifest = dir.join(name);
            fs::write(&empty_manifest, content).unwrap();
            let empty_report = check_manifest(&dir, Some(&empty_manifest), &mut warnings);
            assert_eq!(empty_report.status, CheckStatus::Fail, "manifest={name}");
            assert_eq!(empty_report.exit_code, EXIT_MANIFEST_FAILURE);
            assert_eq!(empty_report.checked_count, 0);
            assert_eq!(empty_report.errors.len(), 1);
            assert!(
                empty_report.errors[0].contains("contains no checksum entries"),
                "err={}",
                empty_report.errors[0]
            );
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_manifest_rejects_traversal_absolute_and_special_paths_without_hashing_canary() {
        let root = unique_test_dir("manifest_path_confinement");
        let base_dir = root.join("prefix");
        let outside_dir = root.join("outside");
        fs::create_dir_all(base_dir.join("bin")).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let canary_path = outside_dir.join("canary.txt");
        let canary_payload = b"rustauto-inert-boundary-canary-2026\n";
        fs::write(&canary_path, canary_payload).unwrap();
        let canary_sha = sha256_bytes(canary_payload);

        let valid_only_payload = b"valid-only-bin";
        fs::write(base_dir.join("only.bin"), valid_only_payload).unwrap();
        let valid_only_sha = sha256_bytes(valid_only_payload);

        let valid_rustc_payload = b"valid-rustc-bin";
        fs::write(base_dir.join("bin/rustc"), valid_rustc_payload).unwrap();
        let valid_rustc_sha = sha256_bytes(valid_rustc_payload);

        let zero_sha = "0".repeat(64);
        let manifest_content = format!(
            "{zero_sha}  ../outside/canary.txt\n\
             {zero_sha}  {canary_abs}\n\
             {zero_sha}  bin/../../outside/canary.txt\n\
             {zero_sha}  ..\\outside\\canary.txt\n\
             {zero_sha}  .\n\
             {zero_sha}  ./\n\
             {valid_only_sha}  ./only.bin\n\
             {valid_rustc_sha}  bin/rustc\n",
            canary_abs = canary_path.display(),
        );
        let manifest_path = base_dir.join("MANIFEST.sha256");
        fs::write(&manifest_path, manifest_content).unwrap();

        let mut warnings = Vec::new();
        let report = check_manifest(&base_dir, Some(&manifest_path), &mut warnings);

        assert_eq!(report.status, CheckStatus::Fail);
        assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
        assert_eq!(report.checked_count, 2);
        assert_eq!(report.errors.len(), 6, "errors={:?}", report.errors);

        for err in &report.errors {
            assert!(
                !err.contains(&canary_sha),
                "canary SHA-256 leaked in error: {err}"
            );
            assert!(
                err.contains("invalid manifest path"),
                "expected invalid manifest path error, got: {err}"
            );
        }
        assert!(report.errors[0].contains("line 1"));
        assert!(report.errors[1].contains("line 2"));
        assert!(report.errors[2].contains("line 3"));
        assert!(report.errors[3].contains("line 4"));
        assert!(report.errors[4].contains("line 5"));
        assert!(report.errors[5].contains("line 6"));

        // Verify valid relative paths (including redundant './') pass when listed alone.
        let valid_manifest = base_dir.join("VALID.sha256");
        fs::write(
            &valid_manifest,
            format!(
                "{valid_only_sha}  ./only.bin\n\
                 {valid_rustc_sha}  bin/rustc\n\
                 {valid_rustc_sha}  ././bin/./rustc\n"
            ),
        )
        .unwrap();
        let valid_report = check_manifest(&base_dir, Some(&valid_manifest), &mut warnings);
        assert_eq!(
            valid_report.status,
            CheckStatus::Pass,
            "errors={:?}",
            valid_report.errors
        );
        assert_eq!(valid_report.checked_count, 3);
        assert!(valid_report.errors.is_empty());

        // Verify NUL bytes are rejected by validate_manifest_rel_path.
        assert!(validate_manifest_rel_path("bin/\0rustc").is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    #[cfg(unix)]
    fn check_manifest_rejects_symlinks_escaped_dirs_and_fifos_without_blocking() {
        use std::os::unix::fs::symlink;

        let root = unique_test_dir("manifest_symlink_fifo");
        let base_dir = root.join("prefix");
        let outside_dir = root.join("outside");
        fs::create_dir_all(&base_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let canary_path = outside_dir.join("canary.txt");
        let canary_payload = b"rustauto-symlink-boundary-canary-2026\n";
        fs::write(&canary_path, canary_payload).unwrap();
        let canary_sha = sha256_bytes(canary_payload);

        // 1. Direct file symlink pointing outside base_dir.
        symlink(&canary_path, base_dir.join("escaped_link.txt")).unwrap();
        // 2. Intermediate directory symlink pointing outside base_dir.
        symlink(&outside_dir, base_dir.join("escaped_dir")).unwrap();
        // 3. Unix FIFO inside base_dir.
        let fifo_path = base_dir.join("inert_pipe");
        let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
        assert!(status.success(), "mkfifo failed");
        // 4. Directory entry inside base_dir.
        fs::create_dir_all(base_dir.join("subdir")).unwrap();

        let zero_sha = "0".repeat(64);
        let manifest_path = base_dir.join("MANIFEST.sha256");
        fs::write(
            &manifest_path,
            format!(
                "{zero_sha}  ./escaped_link.txt\n\
                 {zero_sha}  ./escaped_dir/canary.txt\n\
                 {zero_sha}  ./inert_pipe\n\
                 {zero_sha}  ./subdir\n"
            ),
        )
        .unwrap();

        let mut warnings = Vec::new();
        let report = check_manifest(&base_dir, Some(&manifest_path), &mut warnings);

        assert_eq!(report.status, CheckStatus::Fail);
        assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
        assert_eq!(report.checked_count, 4);
        assert_eq!(report.errors.len(), 4, "errors={:?}", report.errors);

        for err in &report.errors {
            assert!(
                !err.contains(&canary_sha),
                "canary SHA-256 leaked in error: {err}"
            );
        }
        assert!(
            report.errors[0].contains("symlink"),
            "err0={}",
            report.errors[0]
        );
        assert!(
            report.errors[1].contains("resolves outside manifest base directory"),
            "err1={}",
            report.errors[1]
        );
        assert!(
            report.errors[2].contains("not a regular file"),
            "err2={}",
            report.errors[2]
        );
        assert!(
            report.errors[3].contains("not a regular file"),
            "err3={}",
            report.errors[3]
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    fn write_exec_script(path: &Path, content: &str) {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    const MOCK_ELF_COMPILER_SCRIPT: &str = r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then
    out="$arg"
    prev=""
    continue
  fi
  if [ "$arg" = "-o" ]; then
    prev="-o"
  fi
done
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#;

    const SAMPLE_VALID_SBOM: &str = r#"{
  "SPDXID": "SPDXRef-DOCUMENT",
  "creationInfo": {
    "created": "2026-01-01T00:00:00Z",
    "creators": [
      "Tool: rustauto-package-release-0.4.0",
      "Organization: RustAuto"
    ],
    "licenseListVersion": "3.24"
  },
  "dataLicense": "CC0-1.0",
  "documentDescribes": ["SPDXRef-Package-RustAuto"],
  "documentNamespace": "https://github.com/sungdomo/RustAuto/spdx/rustauto-0.4.0-linux-x86_64-1767225600",
  "files": [],
  "name": "rustauto-0.4.0-linux-x86_64",
  "packages": [
    {
      "SPDXID": "SPDXRef-Package-RustAuto",
      "copyrightText": "NOASSERTION",
      "downloadLocation": "https://github.com/sungdomo/RustAuto",
      "filesAnalyzed": false,
      "licenseConcluded": "Apache-2.0 OR MIT",
      "licenseDeclared": "Apache-2.0 OR MIT",
      "name": "RustAuto",
      "versionInfo": "0.4.0"
    }
  ],
  "relationships": [],
  "spdxVersion": "SPDX-2.3"
}
"#;

    #[test]
    fn required_constants_match_release_layout() {
        assert_eq!(REQUIRED_BINARIES.len(), 21);
        for expected in [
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
            "clippy-driver",
            "cargo-clippy",
            "rustfmt",
            "cargo-fmt",
            "rust-analyzer-proc-macro-srv",
        ] {
            assert!(
                REQUIRED_BINARIES.contains(&expected),
                "missing binary {expected}"
            );
        }
        assert_eq!(REQUIRED_LIBEXEC_BINARIES, &["rust-analyzer-proc-macro-srv"]);
        assert_eq!(REQUIRED_RUST_SRC_FILES.len(), 4);
        for expected in [
            "lib/crt0.o",
            "lib/libc.a",
            "lib/libm.a",
            "lib/default.ld",
            "lib/libclang_rt.builtins.a",
            "lib/libc++.a",
        ] {
            assert!(
                REQUIRED_CLANG_MULTILIB_FILES.contains(&expected),
                "missing multilib file {expected}"
            );
        }
    }

    #[test]
    fn check_sbom_validates_presence_json_and_spdx_fields() {
        let dir = unique_test_dir("sbom_validation");

        let missing = check_sbom(&dir);
        assert_eq!(missing.status, CheckStatus::Fail);
        assert_eq!(missing.exit_code, EXIT_MANIFEST_FAILURE);
        assert!(missing.errors[0].contains("missing SPDX SBOM"));

        let sbom_path = dir.join("SBOM.spdx.json");
        fs::write(&sbom_path, "{not-valid-json").unwrap();
        let bad_json = check_sbom(&dir);
        assert_eq!(bad_json.status, CheckStatus::Fail);
        assert_eq!(bad_json.exit_code, EXIT_MANIFEST_FAILURE);
        assert!(bad_json.errors[0].contains("invalid JSON"));

        fs::write(&sbom_path, r#"{"spdxVersion": "SPDX-2.2"}"#).unwrap();
        let bad_schema = check_sbom(&dir);
        assert_eq!(bad_schema.status, CheckStatus::Fail);
        assert!(bad_schema.errors.iter().any(|e| e.contains("spdxVersion")));
        assert!(bad_schema.errors.iter().any(|e| e.contains("packages")));

        fs::write(&sbom_path, SAMPLE_VALID_SBOM).unwrap();
        let ok = check_sbom(&dir);
        assert_eq!(ok.status, CheckStatus::Pass, "errors={:?}", ok.errors);
        assert_eq!(ok.checked_count, 1);
        assert!(ok.errors.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn check_compile_link_passes_skips_and_reports_exit_15_on_broken_tools() {
        let dir = unique_test_dir("compile_link_unit");
        let bin_dir = dir.join("bin");
        for tool in ["rustc", "clang", "clang++", "lld"] {
            write_exec_script(&bin_dir.join(tool), MOCK_ELF_COMPILER_SCRIPT);
        }

        let skipped = check_compile_link(&dir, true);
        assert_eq!(skipped.status, CheckStatus::Skipped);
        assert_eq!(skipped.exit_code, EXIT_COMPILE_LINK_FAILURE);
        assert_eq!(skipped.checked_count, 0);

        let passed = check_compile_link(&dir, false);
        assert_eq!(
            passed.status,
            CheckStatus::Pass,
            "errors={:?}",
            passed.errors
        );
        assert_eq!(passed.exit_code, EXIT_COMPILE_LINK_FAILURE);
        assert_eq!(passed.checked_count, 18);
        assert!(passed.errors.is_empty());

        // Broken lld fails with exit code 15 and remediation message.
        write_exec_script(
            &bin_dir.join("lld"),
            "#!/bin/sh\necho 'lld: broken linker' >&2\nexit 1\n",
        );
        let lld_fail = check_compile_link(&dir, false);
        assert_eq!(lld_fail.status, CheckStatus::Fail);
        assert_eq!(lld_fail.exit_code, EXIT_COMPILE_LINK_FAILURE);
        assert!(lld_fail.remediation.is_some());
        assert!(
            lld_fail
                .errors
                .iter()
                .any(|e| e.contains("lld link") && e.contains("broken linker")),
            "errors={:?}",
            lld_fail.errors
        );

        // Broken rustc producing non-ELF garbage fails with exit code 15.
        write_exec_script(&bin_dir.join("lld"), MOCK_ELF_COMPILER_SCRIPT);
        write_exec_script(
            &bin_dir.join("rustc"),
            "#!/bin/sh\nout=\"\"\nprev=\"\"\nfor a in \"$@\"; do\n  if [ \"$prev\" = \"-o\" ]; then out=\"$a\"; prev=\"\"; continue; fi\n  if [ \"$a\" = \"-o\" ]; then prev=\"-o\"; fi\ndone\n[ -n \"$out\" ] && printf 'not-an-elf' > \"$out\"\nexit 0\n",
        );
        let non_elf_fail = check_compile_link(&dir, false);
        assert_eq!(non_elf_fail.status, CheckStatus::Fail);
        assert_eq!(non_elf_fail.exit_code, EXIT_COMPILE_LINK_FAILURE);
        assert!(
            non_elf_fail
                .errors
                .iter()
                .any(|e| e.contains("rustc") && e.contains("too small")),
            "errors={:?}",
            non_elf_fail.errors
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn check_compile_link_parallel_matches_serial_error_order() {
        let dir = unique_test_dir("compile_link_parity");
        let bin_dir = dir.join("bin");
        let lld_log = dir.join("lld_invocations.log");

        // Fail deterministically on a mix of rustc no_std, rustc std, clang C11,
        // clang++ C++17, clang -c object (which must skip lld), and lld link.
        write_exec_script(
            &bin_dir.join("rustc"),
            r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  */nostd_tc18.elf) echo "rustc: broken tc18 nostd" >&2; exit 1 ;;
  */std_g4mh.elf) echo "rustc: broken g4mh std" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
        );
        write_exec_script(
            &bin_dir.join("clang"),
            r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  *c11_g3m.elf) echo "clang: broken g3m c11" >&2; exit 1 ;;
  *lld_tc162.o) echo "clang: broken tc162 obj" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
        );
        write_exec_script(
            &bin_dir.join("clang++"),
            r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  *cpp17_tc162.elf) echo "clang++: broken tc162 cpp17" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
        );
        write_exec_script(
            &bin_dir.join("lld"),
            &format!(
                r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
printf '%s\n' "$out" >> '{}'
case "$out" in
  *lld_g4mh.elf) echo "lld: broken g4mh link" >&2; exit 1 ;;
esac
exit 0
"#,
                lld_log.display()
            ),
        );

        let serial = check_compile_link_with_workers(&dir, false, 1);
        assert_eq!(serial.status, CheckStatus::Fail);
        assert_eq!(serial.checked_count, 18);
        assert_eq!(serial.errors.len(), 6, "errors={:?}", serial.errors);
        assert!(serial.errors[0].contains("rustc no_std (tricore-tc18-unknown-none-eabi)"));
        assert!(serial.errors[1].contains("rustc std (rh850-g4mh-unknown-rustauto-eabi)"));
        assert!(serial.errors[2].contains("clang++ C++17 (tc162)"));
        assert!(serial.errors[3].contains("clang C11 (g3m)"));
        assert!(serial.errors[4].contains("clang object (tc162)"));
        assert!(serial.errors[5].contains("lld link (g4mh)"));

        // Verify lld was skipped when clang -c failed for tc162.
        let logged = fs::read_to_string(&lld_log).unwrap();
        assert!(!logged.contains("lld_tc162.elf"), "lld log={logged}");
        assert!(logged.contains("lld_g4mh.elf"), "lld log={logged}");

        // Verify 0-worker fallback matches 1-worker output.
        let zero_workers = check_compile_link_with_workers(&dir, false, 0);
        assert_eq!(zero_workers.status, serial.status);
        assert_eq!(zero_workers.checked_count, 18);
        assert_eq!(zero_workers.errors, serial.errors);

        // Verify multi-worker execution preserves exact deterministic error order.
        for _ in 0..8 {
            let parallel = check_compile_link_with_workers(&dir, false, 4);
            assert_eq!(parallel.status, serial.status);
            assert_eq!(parallel.checked_count, 18);
            assert_eq!(parallel.errors, serial.errors);
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(unix)]
    fn check_compile_link_executes_jobs_in_parallel_with_scoped_workers() {
        let dir = unique_test_dir("compile_link_parallel_barrier");
        let bin_dir = dir.join("bin");
        let barrier_dir = dir.join("barrier");
        fs::create_dir_all(&barrier_dir).unwrap();

        let barrier_script = format!(
            r#"#!/bin/sh
barrier_dir='{}'
: > "$barrier_dir/worker_$$"
i=0
while [ "$i" -lt 200 ]; do
  count=$(ls -1 "$barrier_dir" | wc -l)
  if [ "$count" -ge 2 ]; then
    break
  fi
  sleep 0.01
  i=$((i + 1))
done
count=$(ls -1 "$barrier_dir" | wc -l)
if [ "$count" -lt 2 ]; then
  echo "barrier timeout: expected at least 2 concurrent workers" >&2
  exit 1
fi
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${{machine}}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
            barrier_dir.display()
        );

        for tool in ["rustc", "clang", "clang++", "lld"] {
            write_exec_script(&bin_dir.join(tool), &barrier_script);
        }

        let report = check_compile_link_with_workers(&dir, false, 4);
        assert_eq!(
            report.status,
            CheckStatus::Pass,
            "errors={:?}",
            report.errors
        );
        assert_eq!(report.checked_count, 18);
        assert!(report.errors.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn temp_dir_guard_creates_private_0700_unique_dirs_and_cleans_up_on_drop() {
        use std::os::unix::fs::PermissionsExt;

        let (path_a, path_b) = {
            let guard_a = TempDirGuard::new("unit_private_a")
                .expect("failed to create first isolated temp dir");
            let guard_b = TempDirGuard::new("unit_private_b")
                .expect("failed to create second isolated temp dir");

            let path_a = guard_a.path().to_path_buf();
            let path_b = guard_b.path().to_path_buf();
            assert_ne!(path_a, path_b, "consecutive temp dirs must be distinct");

            for (path, expected_stem) in [(&path_a, "unit_private_a"), (&path_b, "unit_private_b")]
            {
                assert!(path.is_dir(), "expected dir to exist: {}", path.display());
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .expect("temp dir name must be valid UTF-8");
                assert!(
                    name.starts_with("rustauto_self_test_") && name.ends_with(expected_stem),
                    "unexpected temp dir name: {name}"
                );
                let mode = fs::metadata(path)
                    .expect("failed to stat temp dir")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700, "expected mode 0o700, got {mode:o}");
            }

            (path_a, path_b)
        };

        assert!(
            !path_a.exists(),
            "expected TempDirGuard to remove {} on drop",
            path_a.display()
        );
        assert!(
            !path_b.exists(),
            "expected TempDirGuard to remove {} on drop",
            path_b.display()
        );
    }

    #[test]
    fn temp_dir_guard_retries_on_collision_without_modifying_existing_dir() {
        let base = TempDirGuard::new("collision_base").expect("failed to create base dir");
        let existing_dir = base.path().join("colliding_dir");
        fs::create_dir(&existing_dir).expect("failed to pre-create colliding dir");
        let sentinel_file = existing_dir.join("sentinel.txt");
        fs::write(&sentinel_file, b"keep-me").expect("failed to write sentinel");

        let mut attempt = 0usize;
        let guard = TempDirGuard::new_in_with(base.path(), || {
            attempt += 1;
            if attempt == 1 {
                "colliding_dir".to_string()
            } else {
                "fresh_dir".to_string()
            }
        })
        .expect("TempDirGuard should retry past AlreadyExists");

        assert_eq!(attempt, 2);
        assert_eq!(guard.path(), base.path().join("fresh_dir"));
        assert!(guard.path().is_dir());
        assert_eq!(
            fs::read(&sentinel_file).expect("pre-existing sentinel must remain intact"),
            b"keep-me"
        );
        drop(guard);

        let mut exhausted_attempts = 0usize;
        let err = TempDirGuard::new_in_with(base.path(), || {
            exhausted_attempts += 1;
            "colliding_dir".to_string()
        })
        .err()
        .expect("exhausting all collision attempts must fail");
        assert_eq!(exhausted_attempts, MAX_TEMP_DIR_ATTEMPTS);
        assert!(
            err.contains("path collisions"),
            "expected collision error, got: {err}"
        );
        assert_eq!(
            fs::read(&sentinel_file).expect("sentinel must remain intact after collision failure"),
            b"keep-me"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_private_file_enforces_0600_and_rejects_existing_files_and_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = TempDirGuard::new("private_file_test").expect("failed to create temp dir");
        let file_path = dir.path().join("smoke.rs");
        write_private_file(&file_path, b"fn main() {}\n")
            .expect("write_private_file should create new file");

        let mode = fs::metadata(&file_path)
            .expect("failed to stat private file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "expected mode 0o600, got {mode:o}");

        let dup_err = write_private_file(&file_path, b"overwrite")
            .expect_err("write_private_file must reject existing file");
        assert_eq!(dup_err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&file_path).unwrap(), b"fn main() {}\n");

        let canary_path = dir.path().join("canary.txt");
        write_private_file(&canary_path, b"CANARY-UNTOUCHED\n")
            .expect("failed to write canary file");
        let symlink_path = dir.path().join("nostd_smoke.rs");
        symlink(&canary_path, &symlink_path).expect("failed to create symlink");

        let sym_err = write_private_file(&symlink_path, b"malicious-overwrite")
            .expect_err("write_private_file must refuse to follow symlink");
        assert_eq!(sym_err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read(&canary_path).unwrap(),
            b"CANARY-UNTOUCHED\n",
            "symlink target must not be overwritten"
        );
    }

    #[cfg(unix)]
    #[test]
    fn check_compile_link_does_not_overwrite_symlink_in_predicted_dir() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        const CHILD_ENV: &str = "RUSTAUTO_SELF_TEST_SYMLINK_CHILD";
        const CANARY_ENV: &str = "RUSTAUTO_SELF_TEST_CANARY_PATH";
        const PREFIX_ENV: &str = "RUSTAUTO_SELF_TEST_PREFIX_PATH";
        const SENTINEL: &[u8] = b"CANARY-MUST-NOT-BE-OVERWRITTEN\n";

        if std::env::var_os(CHILD_ENV).is_some() {
            let scratch_tmp = std::env::temp_dir();
            let canary_path =
                PathBuf::from(std::env::var_os(CANARY_ENV).expect("missing canary path env var"));
            let prefix_path =
                PathBuf::from(std::env::var_os(PREFIX_ENV).expect("missing prefix path env var"));
            let pid = std::process::id();
            let predicted_dir =
                scratch_tmp.join(format!("rustauto_self_test_{pid}_0_compile_link"));
            fs::create_dir(&predicted_dir).expect("failed to pre-create predicted dir");
            symlink(&canary_path, predicted_dir.join("nostd_smoke.rs"))
                .expect("failed to pre-plant nostd_smoke.rs symlink");
            let mut ro_perms = fs::metadata(&predicted_dir).unwrap().permissions();
            ro_perms.set_mode(0o555);
            fs::set_permissions(&predicted_dir, ro_perms).unwrap();

            let _report = check_compile_link(&prefix_path, false);

            let canary_after = fs::read(&canary_path).expect("failed to read canary file");
            assert_eq!(
                canary_after, SENTINEL,
                "canary file was overwritten through pre-planted symlink"
            );

            // Restore write permission so parent TempDirGuard can clean up scratch_tmp.
            let mut rw_perms = fs::metadata(&predicted_dir).unwrap().permissions();
            rw_perms.set_mode(0o700);
            fs::set_permissions(&predicted_dir, rw_perms).unwrap();
            return;
        }

        let scratch_tmp =
            TempDirGuard::new("symlink_scratch_tmp").expect("failed to create scratch TMPDIR");
        let canary_dir =
            TempDirGuard::new("symlink_canary_dir").expect("failed to create canary dir");
        let empty_prefix =
            TempDirGuard::new("symlink_empty_prefix").expect("failed to create empty prefix");
        let canary_path = canary_dir.path().join("canary.txt");
        write_private_file(&canary_path, SENTINEL).expect("failed to write canary file");

        let exe = std::env::current_exe().expect("failed to locate test binary");
        let output = Command::new(exe)
            .arg("--exact")
            .arg("self_test::tests::check_compile_link_does_not_overwrite_symlink_in_predicted_dir")
            .arg("--nocapture")
            .env(CHILD_ENV, "1")
            .env(CANARY_ENV, &canary_path)
            .env(PREFIX_ENV, empty_prefix.path())
            .env("TMPDIR", scratch_tmp.path())
            .output()
            .expect("failed to spawn child test process");

        assert!(
            output.status.success(),
            "child regression test failed ({}):\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read(&canary_path).expect("failed to read canary after child exit"),
            SENTINEL
        );
    }
}
