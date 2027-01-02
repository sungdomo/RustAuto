use crate::json::{JsonValue, parse_json};
use crate::safety_check::{ValidationReport, audit_cache_enabled_from_env};
use crate::sha256;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn resolve_executable_path(program: &str) -> Option<PathBuf> {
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

pub(super) fn query_compiler_version(compiler: &str) -> String {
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
const AUDIT_MANIFEST_HASH_PREFIX_LEN: usize = 16;

/// Derive the metadata-keyed sidecar cache path adjacent to an audit manifest file.
pub fn audit_cache_path(manifest_path: &Path) -> PathBuf {
    let file_name = manifest_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audit.json");
    manifest_path.with_file_name(format!(".{file_name}.cache.json"))
}

/// Derive the shared metadata-keyed sidecar cache path inside an audit manifest directory.
pub fn audit_dir_cache_path(manifest_dir: &Path) -> PathBuf {
    manifest_dir.join(".audit.cache.json")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileFingerprint {
    canonical_path: String,
    len: u64,
    mtime_secs: i64,
    mtime_nanos: u32,
    dev: Option<u64>,
    ino: Option<u64>,
}

pub(super) fn system_time_to_unix_parts(t: SystemTime) -> (i64, u32) {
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

pub(super) fn file_fingerprint(path: &Path) -> Option<FileFingerprint> {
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

pub(super) fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn parse_u64_field(obj: &BTreeMap<String, JsonValue>, key: &str) -> Option<u64> {
    match obj.get(key)? {
        JsonValue::String(s) => s.parse::<u64>().ok(),
        JsonValue::Number(n) => u64::try_from(*n).ok(),
        _ => None,
    }
}

pub(super) fn parse_opt_u64_field(
    obj: &BTreeMap<String, JsonValue>,
    key: &str,
) -> Option<Option<u64>> {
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
pub(super) struct AuditSidecarCache {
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
        let _ = crate::temp_fs::write_atomic_file(cache_path, json_text.as_bytes());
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

pub(super) fn lock_backoff_duration(attempt: u32, jitter_seed: u64) -> std::time::Duration {
    let base_ms = 1u64 << attempt.min(4);
    let base_us = base_ms * 1_000;
    let max_jitter_us = (base_us / 4).clamp(250, 2_000);
    let mix = jitter_seed
        .wrapping_add(u64::from(attempt).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let jitter_us = (mix ^ (mix >> 31)) % max_jitter_us;
    std::time::Duration::from_micros(base_us + jitter_us)
}

pub(super) struct AuditFileLock {
    path: PathBuf,
}

impl AuditFileLock {
    pub(super) fn acquire(target_path: &Path) -> Option<Self> {
        Self::acquire_with_timeout(target_path, AUDIT_LOCK_MAX_WAIT)
    }

    pub(super) fn acquire_with_timeout(
        target_path: &Path,
        max_wait: std::time::Duration,
    ) -> Option<Self> {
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

pub(super) fn resolve_audit_metadata(
    compiler: &str,
    cache_path: Option<&Path>,
) -> (String, String, String) {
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

pub(super) fn build_audit_manifest_json_with_metadata(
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

    crate::temp_fs::write_atomic_file(path, json_text.as_bytes())
        .map_err(|err| format!("failed to write audit manifest '{}': {err}", path.display()))
}

/// Write a deterministic ISO 26262-8 build audit manifest JSON file atomically.
pub fn write_audit_manifest(
    path: &Path,
    compiler: &str,
    report: &ValidationReport,
) -> Result<(), String> {
    write_audit_manifest_with_cache(path, compiler, report, audit_cache_enabled_from_env())
}

/// Write a deterministic content-addressed ISO 26262-8 build audit manifest JSON file
/// (`<compiler_kind>-<sha256_prefix>.json`) inside `dir` atomically, optionally reusing
/// cached binary digests and compiler version metadata in `.audit.cache.json`.
pub fn write_audit_manifest_to_dir_with_cache(
    dir: &Path,
    compiler: &str,
    report: &ValidationReport,
    use_cache: bool,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|err| {
        format!(
            "failed to create audit manifest directory '{}': {err}",
            dir.display()
        )
    })?;

    let cache_path = use_cache.then(|| audit_dir_cache_path(dir));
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

    let digest = sha256::sha256_bytes(json_text.as_bytes());
    let hash_prefix = &digest[..AUDIT_MANIFEST_HASH_PREFIX_LEN];
    let manifest_path = dir.join(format!(
        "{}-{hash_prefix}.json",
        report.compiler_kind.as_str()
    ));

    if let Ok(meta) = fs::symlink_metadata(&manifest_path)
        && !meta.file_type().is_symlink()
        && meta.file_type().is_file()
        && let Ok(existing) = fs::read(&manifest_path)
        && existing == json_text.as_bytes()
    {
        return Ok(manifest_path);
    }

    crate::temp_fs::write_atomic_file(&manifest_path, json_text.as_bytes()).map_err(|err| {
        format!(
            "failed to write audit manifest '{}': {err}",
            manifest_path.display()
        )
    })?;
    Ok(manifest_path)
}

/// Write a deterministic content-addressed ISO 26262-8 build audit manifest JSON file inside `dir`.
pub fn write_audit_manifest_to_dir(
    dir: &Path,
    compiler: &str,
    report: &ValidationReport,
) -> Result<PathBuf, String> {
    write_audit_manifest_to_dir_with_cache(dir, compiler, report, audit_cache_enabled_from_env())
}
