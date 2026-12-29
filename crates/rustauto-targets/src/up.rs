use crate::self_test::{generate_manifest_file, is_executable_file, verify_manifest_file};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Default `RUSTAUTO_HOME` environment variable name.
pub const ENV_RUSTAUTO_HOME: &str = "RUSTAUTO_HOME";

/// Resolved RustAuto home layout (`${RUSTAUTO_HOME:-~/.local/rustauto}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustAutoHome {
    pub root: PathBuf,
}

impl RustAutoHome {
    /// Resolve the RustAuto home directory from an explicit override, `RUSTAUTO_HOME`,
    /// or `$HOME/.local/rustauto`.
    pub fn resolve(explicit: Option<&Path>) -> Result<Self, String> {
        let raw = if let Some(dir) = explicit {
            dir.to_path_buf()
        } else if let Some(val) = env::var_os(ENV_RUSTAUTO_HOME).filter(|v| !v.is_empty()) {
            PathBuf::from(val)
        } else if let Some(home) = env::var_os("HOME").filter(|v| !v.is_empty()) {
            PathBuf::from(home).join(".local").join("rustauto")
        } else {
            return Err(format!(
                "cannot determine RustAuto home directory: set {ENV_RUSTAUTO_HOME}, HOME, or pass --home <dir>"
            ));
        };
        Ok(Self {
            root: make_absolute(&raw)?,
        })
    }

    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    pub fn manager_bin(&self) -> PathBuf {
        self.bin_dir().join("rustauto-up")
    }

    pub fn toolchains_dir(&self) -> PathBuf {
        self.root.join("toolchains")
    }

    pub fn toolchain_dir(&self, version: &str) -> PathBuf {
        self.toolchains_dir().join(version)
    }

    pub fn current_link(&self) -> PathBuf {
        self.root.join("current")
    }

    pub fn previous_file(&self) -> PathBuf {
        self.root.join("previous")
    }

    /// Return the currently active version from `${RUSTAUTO_HOME}/current` if set.
    pub fn active_version(&self) -> Option<String> {
        let link = self.current_link();
        let meta = fs::symlink_metadata(&link).ok()?;
        if !meta.file_type().is_symlink() {
            return None;
        }
        let target = fs::read_link(&link).ok()?;
        let name = target.file_name()?.to_str()?;
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
    }

    /// List installed toolchain versions sorted lexicographically.
    pub fn installed_versions(&self) -> Result<Vec<String>, String> {
        let dir = self.toolchains_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut versions = Vec::new();
        let entries =
            fs::read_dir(&dir).map_err(|e| format!("failed to read '{}': {e}", dir.display()))?;
        for entry in entries {
            let entry =
                entry.map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
            let path = entry.path();
            if path.is_dir()
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && !name.starts_with('.')
            {
                versions.push(name.to_string());
            }
        }
        versions.sort();
        Ok(versions)
    }
}

/// Validate a RustAuto version string (matching `scripts/install-toolchain.sh`).
pub fn validate_version(ver: &str) -> Result<(), String> {
    let bytes = ver.as_bytes();
    let valid_start = bytes.first().is_some_and(u8::is_ascii_alphanumeric);
    let valid_chars = bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'));
    if ver.is_empty() || !valid_start || !valid_chars || ver.contains("..") {
        return Err(format!("invalid RustAuto version '{ver}'"));
    }
    Ok(())
}

/// Normalize a toolchain selector (`"0.4.0"` or `"rustauto-0.4.0"`) into a validated version.
pub fn normalize_toolchain_version(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let ver = trimmed.strip_prefix("rustauto-").unwrap_or(trimmed);
    validate_version(ver)?;
    Ok(ver.to_string())
}

/// Parse the `Version:` field from a `BUILD_METADATA.txt` file.
pub fn read_metadata_version(meta_path: &Path) -> Result<String, String> {
    let content = fs::read_to_string(meta_path)
        .map_err(|e| format!("failed to read '{}': {e}", meta_path.display()))?;
    for line in content.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(rest) = trimmed.strip_prefix("Version:") {
            let ver = rest.trim();
            if !ver.is_empty() {
                validate_version(ver)?;
                return Ok(ver.to_string());
            }
        }
    }
    Err(format!(
        "could not parse 'Version:' field from '{}'",
        meta_path.display()
    ))
}

fn read_metadata_epoch(meta_path: &Path) -> Option<String> {
    let content = fs::read_to_string(meta_path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(rest) = trimmed.strip_prefix("Source_Date_Epoch:") {
            let epoch = rest.trim();
            if !epoch.is_empty() && epoch.bytes().all(|b| b.is_ascii_digit()) {
                return Some(epoch.to_string());
            }
        }
    }
    None
}

fn make_absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd = env::current_dir()
            .map_err(|e| format!("failed to determine current directory: {e}"))?;
        Ok(cwd.join(path))
    }
}

fn next_temp_suffix() -> String {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}.{}", std::process::id(), seq)
}

struct TempDirGuard {
    path: Option<PathBuf>,
}

impl TempDirGuard {
    fn create_in(parent: &Path, prefix: &str) -> Result<Self, String> {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
        for _ in 0..64 {
            let candidate = parent.join(format!("{prefix}.{}", next_temp_suffix()));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    return Ok(Self {
                        path: Some(candidate),
                    });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(format!(
                        "failed to create temporary directory '{}': {err}",
                        candidate.display()
                    ));
                }
            }
        }
        Err(format!(
            "failed to allocate unique temporary directory in '{}'",
            parent.display()
        ))
    }

    fn path(&self) -> &Path {
        self.path.as_deref().expect("TempDirGuard already disarmed")
    }

    fn disarm(&mut self) -> PathBuf {
        self.path.take().expect("TempDirGuard already disarmed")
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn atomic_write_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmpfile");
    let tmp = parent.join(format!(".{file_name}.tmp.{}", next_temp_suffix()));
    fs::write(&tmp, data)
        .map_err(|e| format!("failed to write temporary file '{}': {e}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to move '{}' to '{}': {err}",
            tmp.display(),
            path.display()
        ));
    }
    Ok(())
}

fn atomic_copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    let file_name = dst
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmpfile");
    let tmp = parent.join(format!(".{file_name}.tmp.{}", next_temp_suffix()));
    let meta = fs::metadata(src).map_err(|e| format!("failed to stat '{}': {e}", src.display()))?;
    if let Err(err) = fs::copy(src, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to copy '{}' to '{}': {err}",
            src.display(),
            tmp.display()
        ));
    }
    if let Err(err) = fs::set_permissions(&tmp, meta.permissions()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to set permissions on '{}': {err}",
            tmp.display()
        ));
    }
    if let Err(err) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to move '{}' to '{}': {err}",
            tmp.display(),
            dst.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn atomic_symlink(target: &Path, link_path: &Path) -> Result<(), String> {
    use std::os::unix::fs::symlink;

    let parent = link_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    let link_base = link_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("current");
    let tmp_link = parent.join(format!(".{link_base}.tmp.{}", next_temp_suffix()));
    let _ = fs::remove_file(&tmp_link);
    symlink(target, &tmp_link).map_err(|e| {
        format!(
            "failed to create symlink '{}' -> '{}': {e}",
            tmp_link.display(),
            target.display()
        )
    })?;
    if let Err(err) = fs::rename(&tmp_link, link_path) {
        let _ = fs::remove_file(&tmp_link);
        return Err(format!(
            "failed to atomically swap symlink '{}': {err}",
            link_path.display()
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn atomic_symlink(_target: &Path, _link_path: &Path) -> Result<(), String> {
    Err("atomic symlink swaps are only supported on Unix platforms".to_string())
}

fn copy_tree_preserving(
    src: &Path,
    dst: &Path,
    skip_root_manifest: bool,
    is_root: bool,
) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create directory '{}': {e}", dst.display()))?;
    let entries =
        fs::read_dir(src).map_err(|e| format!("failed to read '{}': {e}", src.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", src.display()))?;
        let name = entry.file_name();
        if is_root && skip_root_manifest && name == "MANIFEST.sha256" {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        let meta = fs::symlink_metadata(&src_path)
            .map_err(|e| format!("failed to stat '{}': {e}", src_path.display()))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            #[cfg(unix)]
            {
                let link_target = fs::read_link(&src_path)
                    .map_err(|e| format!("failed to read symlink '{}': {e}", src_path.display()))?;
                std::os::unix::fs::symlink(&link_target, &dst_path).map_err(|e| {
                    format!(
                        "failed to create symlink '{}' -> '{}': {e}",
                        dst_path.display(),
                        link_target.display()
                    )
                })?;
            }
            #[cfg(not(unix))]
            {
                return Err(format!(
                    "symlinks are unsupported on this platform: '{}'",
                    src_path.display()
                ));
            }
        } else if ft.is_dir() {
            copy_tree_preserving(&src_path, &dst_path, skip_root_manifest, false)?;
            let _ = fs::set_permissions(&dst_path, meta.permissions());
        } else if ft.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "failed to copy '{}' to '{}': {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
            fs::set_permissions(&dst_path, meta.permissions()).map_err(|e| {
                format!("failed to set permissions on '{}': {e}", dst_path.display())
            })?;
        }
    }
    Ok(())
}

fn rustup_available() -> bool {
    Command::new("rustup")
        .args(["--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn rustup_has_toolchain(name: &str) -> bool {
    let Ok(out) = Command::new("rustup").args(["toolchain", "list"]).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .any(|tc| tc == name)
}

fn rustup_link_toolchain(name: &str, target_dir: &Path) -> Result<(), String> {
    let out = Command::new("rustup")
        .args(["toolchain", "link", name])
        .arg(target_dir)
        .output()
        .map_err(|e| format!("failed to invoke rustup: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!(
            "rustup toolchain link '{name}' -> '{}' failed: {stderr}",
            target_dir.display()
        ));
    }
    Ok(())
}

fn rustup_unlink_toolchain(name: &str) -> Result<(), String> {
    let out = Command::new("rustup")
        .args(["toolchain", "uninstall", name])
        .output()
        .map_err(|e| format!("failed to invoke rustup: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!(
            "rustup toolchain uninstall '{name}' failed: {stderr}"
        ));
    }
    Ok(())
}

fn update_rustup_links(
    ver: &str,
    target_dir: &Path,
    explicit_link: Option<&str>,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    if let Some(link_name) = explicit_link {
        if !rustup_available() {
            return Err(format!(
                "rustup not found on PATH; cannot link '{link_name}'"
            ));
        }
        if !ver.is_empty() && link_name == "rustauto" {
            let versioned = format!("rustauto-{ver}");
            rustup_link_toolchain(&versioned, target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain '{versioned}' -> {}",
                target_dir.display()
            ));
            rustup_link_toolchain("rustauto", target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain 'rustauto' -> {}",
                target_dir.display()
            ));
        } else {
            rustup_link_toolchain(link_name, target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain '{link_name}' -> {}",
                target_dir.display()
            ));
        }
    } else if rustup_has_toolchain("rustauto") {
        rustup_link_toolchain("rustauto", target_dir)?;
        notes.push(format!(
            "[rustauto-up] Updated rustup toolchain 'rustauto' -> {}",
            target_dir.display()
        ));
    }
    Ok(notes)
}

/// Format the output of `rustauto-up list`.
pub fn cmd_list(home: &RustAutoHome) -> Result<String, String> {
    let active = home.active_version();
    let versions = home.installed_versions()?;
    if versions.is_empty() {
        return Ok(format!(
            "No RustAuto toolchains installed under {}.\n",
            home.toolchains_dir().display()
        ));
    }
    let mut out = String::new();
    for ver in versions {
        if active.as_deref() == Some(ver.as_str()) {
            out.push_str(&format!("* {ver} (active)\n"));
        } else {
            out.push_str(&format!("  {ver}\n"));
        }
    }
    Ok(out)
}

/// Atomically activate an installed version, recording `previous` and updating `rustup` links.
pub fn cmd_activate(
    home: &RustAutoHome,
    version: &str,
    explicit_link: Option<&str>,
) -> Result<String, String> {
    validate_version(version)?;
    let target_dir = home.toolchain_dir(version);
    if !target_dir.is_dir() {
        return Err(format!(
            "RustAuto version '{version}' is not installed at {}",
            target_dir.display()
        ));
    }

    if let Some(old_ver) = home.active_version()
        && old_ver != version
    {
        atomic_write_bytes(&home.previous_file(), format!("{old_ver}\n").as_bytes())?;
    }

    let rel_target = Path::new("toolchains").join(version);
    atomic_symlink(&rel_target, &home.current_link())?;

    let mut lines = vec![format!(
        "[rustauto-up] Active RustAuto toolchain: {version} ({} -> {})",
        home.current_link().display(),
        rel_target.display()
    )];
    lines.extend(update_rustup_links(version, &target_dir, explicit_link)?);
    Ok(format!("{}\n", lines.join("\n")))
}

/// Roll back to the version recorded in `${RUSTAUTO_HOME}/previous`.
pub fn cmd_rollback(home: &RustAutoHome) -> Result<String, String> {
    let prev_path = home.previous_file();
    if !prev_path.is_file() {
        return Err(format!(
            "no previous RustAuto version recorded at {}",
            prev_path.display()
        ));
    }
    let raw = fs::read_to_string(&prev_path)
        .map_err(|e| format!("failed to read '{}': {e}", prev_path.display()))?;
    let prev_ver = raw.trim_matches(&['\r', '\n', ' ', '\t'][..]);
    if prev_ver.is_empty() {
        return Err(format!(
            "previous version record '{}' is empty",
            prev_path.display()
        ));
    }
    validate_version(prev_ver)?;
    let prev_dir = home.toolchain_dir(prev_ver);
    if !prev_dir.is_dir() {
        return Err(format!(
            "previous RustAuto version '{prev_ver}' is no longer installed at {}",
            prev_dir.display()
        ));
    }
    let activated = cmd_activate(home, prev_ver, None)?;
    Ok(format!(
        "[rustauto-up] Rolling back to RustAuto {prev_ver}...\n{activated}"
    ))
}

/// Verify `MANIFEST.sha256` for a specific version, explicit prefix, or the active toolchain.
pub fn cmd_verify(
    home: &RustAutoHome,
    version: Option<&str>,
    prefix: Option<&Path>,
) -> Result<String, String> {
    let target_dir = if let Some(ver) = version {
        validate_version(ver)?;
        home.toolchain_dir(ver)
    } else if let Some(p) = prefix {
        make_absolute(p)?
    } else {
        let current = home.current_link();
        if current.exists() || fs::symlink_metadata(&current).is_ok() {
            fs::canonicalize(&current).map_err(|e| {
                format!(
                    "failed to resolve active RustAuto toolchain '{}': {e}",
                    current.display()
                )
            })?
        } else {
            return Err(format!(
                "no active RustAuto toolchain found at {}; specify a version or --prefix <dir>",
                current.display()
            ));
        }
    };

    if !target_dir.is_dir() {
        return Err(format!(
            "toolchain directory not found: {}",
            target_dir.display()
        ));
    }
    let manifest_path = target_dir.join("MANIFEST.sha256");
    if !manifest_path.is_file() {
        return Err(format!(
            "MANIFEST.sha256 not found in {}",
            target_dir.display()
        ));
    }

    match verify_manifest_file(&target_dir, &manifest_path) {
        Ok(checked) => Ok(format!(
            "[rustauto-up] Verification PASSED for {} ({checked} file(s) verified)\n",
            target_dir.display()
        )),
        Err(errors) => {
            let mut msg = format!(
                "Integrity verification FAILED for {}:\n",
                target_dir.display()
            );
            for err in errors.iter().take(20) {
                msg.push_str(&format!("  - {err}\n"));
            }
            if errors.len() > 20 {
                msg.push_str(&format!("  ... and {} more error(s)\n", errors.len() - 20));
            }
            Err(msg.trim_end().to_string())
        }
    }
}

/// Safely uninstall a version without removing `${RUSTAUTO_HOME}/bin/rustauto-up`.
pub fn cmd_uninstall(home: &RustAutoHome, version: &str) -> Result<String, String> {
    validate_version(version)?;
    let target_dir = home.toolchain_dir(version);
    if !target_dir.is_dir() {
        return Err(format!(
            "RustAuto version '{version}' is not installed at {}",
            target_dir.display()
        ));
    }

    let mut lines = Vec::new();
    if home.active_version().as_deref() == Some(version) {
        let _ = fs::remove_file(home.current_link());
        if rustup_has_toolchain("rustauto") {
            rustup_unlink_toolchain("rustauto")?;
            lines.push("[rustauto-up] Unlinked rustup toolchain 'rustauto'".to_string());
        }
    }

    let prev_file = home.previous_file();
    if prev_file.is_file()
        && let Ok(raw) = fs::read_to_string(&prev_file)
        && raw.trim() == version
    {
        let _ = fs::remove_file(&prev_file);
    }

    fs::remove_dir_all(&target_dir)
        .map_err(|e| format!("failed to remove '{}': {e}", target_dir.display()))?;
    lines.push(format!("[rustauto-up] Removed {}", target_dir.display()));

    let versioned_name = format!("rustauto-{version}");
    if rustup_has_toolchain(&versioned_name) {
        rustup_unlink_toolchain(&versioned_name)?;
        lines.push(format!(
            "[rustauto-up] Unlinked rustup toolchain '{versioned_name}'"
        ));
    }

    Ok(format!("{}\n", lines.join("\n")))
}

/// Source that determined the selected toolchain version for `which` / `run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinSource {
    CliFlag(String),
    RustAutoManifest {
        path: PathBuf,
        version: String,
    },
    RustToolchainManifest {
        path: PathBuf,
        version: Option<String>,
    },
    ActiveCurrent,
}

/// Strip an inline `#` comment outside of single/double quotes and trim whitespace.
fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return line[..idx].trim(),
                _ => {}
            }
        }
    }
    line.trim()
}

fn parse_toml_string_value(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => return None,
                }
            } else {
                out.push(c);
            }
        }
        Some(out)
    } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        Some(s[1..s.len() - 1].to_string())
    } else {
        None
    }
}

/// Parse a `rustauto.toml` manifest file and return the pinned version string.
///
/// Supported forms:
/// - `[toolchain]` table with `version = "0.4.0"` or `channel = "rustauto-0.4.0"`
/// - Top-level `version = "0.4.0"` or `toolchain = "0.4.0"`
pub fn parse_rustauto_manifest(content: &str, path: &Path) -> Result<String, String> {
    let mut section = String::new();
    let mut found_version: Option<String> = None;
    let mut found_channel: Option<String> = None;

    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        let Some(val) = parse_toml_string_value(val_raw) else {
            continue;
        };
        match (section.as_str(), key) {
            ("toolchain", "version") | ("", "version") | ("", "toolchain") => {
                found_version = Some(val);
            }
            ("toolchain", "channel") | ("", "channel") => {
                found_channel = Some(val);
            }
            _ => {}
        }
    }

    if let Some(ver) = found_version {
        return normalize_toolchain_version(&ver)
            .map_err(|e| format!("invalid toolchain version in '{}': {e}", path.display()));
    }
    if let Some(chan) = found_channel {
        return normalize_toolchain_version(&chan)
            .map_err(|e| format!("invalid toolchain channel in '{}': {e}", path.display()));
    }
    Err(format!(
        "manifest '{}' does not specify a toolchain version (expected [toolchain] version = \"<ver>\" or channel = \"rustauto-<ver>\")",
        path.display()
    ))
}

/// Parse a `rust-toolchain.toml` manifest file for a `channel = "rustauto-<ver>"` (or `"rustauto"`)
/// entry under `[toolchain]`. Returns `Ok(None)` if the channel is not a RustAuto channel.
pub fn parse_rust_toolchain_manifest(
    content: &str,
    path: &Path,
) -> Result<Option<Option<String>>, String> {
    let mut section = String::new();
    for raw_line in content.lines() {
        let line = strip_toml_comment(raw_line);
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if section != "toolchain" {
            continue;
        }
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        if key_raw.trim() != "channel" {
            continue;
        }
        let Some(val) = parse_toml_string_value(val_raw) else {
            continue;
        };
        let trimmed = val.trim();
        if trimmed == "rustauto" {
            return Ok(Some(None));
        }
        if let Some(ver) = trimmed.strip_prefix("rustauto-") {
            validate_version(ver).map_err(|e| {
                format!(
                    "invalid RustAuto channel '{trimmed}' in '{}': {e}",
                    path.display()
                )
            })?;
            return Ok(Some(Some(ver.to_string())));
        }
        return Ok(None);
    }
    Ok(None)
}

/// Search ancestor directories from `start_dir` for `rustauto.toml` (preferred) or
/// `rust-toolchain.toml` (`channel = "rustauto-<ver>"`), falling back to `ActiveCurrent`.
pub fn resolve_project_pin(
    start_dir: &Path,
    explicit_toolchain: Option<&str>,
) -> Result<PinSource, String> {
    if let Some(raw) = explicit_toolchain {
        let ver = normalize_toolchain_version(raw)?;
        return Ok(PinSource::CliFlag(ver));
    }

    for dir in start_dir.ancestors() {
        let rustauto_toml = dir.join("rustauto.toml");
        if rustauto_toml.is_file() {
            let content = fs::read_to_string(&rustauto_toml)
                .map_err(|e| format!("failed to read '{}': {e}", rustauto_toml.display()))?;
            let version = parse_rustauto_manifest(&content, &rustauto_toml)?;
            return Ok(PinSource::RustAutoManifest {
                path: rustauto_toml,
                version,
            });
        }

        let rust_tc_toml = dir.join("rust-toolchain.toml");
        if rust_tc_toml.is_file() {
            let content = fs::read_to_string(&rust_tc_toml)
                .map_err(|e| format!("failed to read '{}': {e}", rust_tc_toml.display()))?;
            if let Some(version_opt) = parse_rust_toolchain_manifest(&content, &rust_tc_toml)? {
                return Ok(PinSource::RustToolchainManifest {
                    path: rust_tc_toml,
                    version: version_opt,
                });
            }
        }
    }

    Ok(PinSource::ActiveCurrent)
}

/// Resolve the installed toolchain root directory for `which` / `run`.
pub fn resolve_toolchain_root_for_exec(
    home: &RustAutoHome,
    start_dir: &Path,
    explicit_toolchain: Option<&str>,
) -> Result<PathBuf, String> {
    let pin = resolve_project_pin(start_dir, explicit_toolchain)?;
    match pin {
        PinSource::CliFlag(ver) => {
            let dir = home.toolchain_dir(&ver);
            if !dir.is_dir() {
                return Err(format!(
                    "requested RustAuto toolchain '{ver}' is not installed at {}",
                    dir.display()
                ));
            }
            Ok(dir)
        }
        PinSource::RustAutoManifest { path, version } => {
            let dir = home.toolchain_dir(&version);
            if !dir.is_dir() {
                return Err(format!(
                    "RustAuto toolchain '{version}' pinned in '{}' is not installed at {}",
                    path.display(),
                    dir.display()
                ));
            }
            Ok(dir)
        }
        PinSource::RustToolchainManifest {
            path,
            version: Some(version),
        } => {
            let dir = home.toolchain_dir(&version);
            if !dir.is_dir() {
                return Err(format!(
                    "RustAuto toolchain '{version}' pinned in '{}' is not installed at {}",
                    path.display(),
                    dir.display()
                ));
            }
            Ok(dir)
        }
        PinSource::RustToolchainManifest { version: None, .. } | PinSource::ActiveCurrent => {
            let current = home.current_link();
            if current.exists() || fs::symlink_metadata(&current).is_ok() {
                fs::canonicalize(&current).map_err(|e| {
                    format!(
                        "failed to resolve active RustAuto toolchain '{}': {e}",
                        current.display()
                    )
                })
            } else {
                Err(format!(
                    "no active RustAuto toolchain found at {} and no project manifest pins a version; run 'rustauto-up activate <version>' or add rustauto.toml",
                    current.display()
                ))
            }
        }
    }
}

fn validate_tool_name(tool: &str) -> Result<(), String> {
    if tool.is_empty()
        || tool == "."
        || tool == ".."
        || tool.contains('/')
        || tool.contains('\\')
        || tool.contains('\0')
    {
        return Err(format!("invalid tool name '{tool}'"));
    }
    Ok(())
}

/// Resolve the full path to `<tool>` inside the selected RustAuto toolchain.
pub fn resolve_tool_path(
    home: &RustAutoHome,
    start_dir: &Path,
    explicit_toolchain: Option<&str>,
    tool: &str,
) -> Result<(PathBuf, PathBuf), String> {
    validate_tool_name(tool)?;
    let tc_root = resolve_toolchain_root_for_exec(home, start_dir, explicit_toolchain)?;
    let candidate = tc_root.join("bin").join(tool);
    if is_executable_file(&candidate) {
        return Ok((tc_root, candidate));
    }
    Err(format!(
        "tool '{tool}' not found or not executable in '{}'",
        tc_root.join("bin").display()
    ))
}

/// Execute `<tool>` with `[args...]` using the resolved RustAuto toolchain environment.
pub fn cmd_run(
    home: &RustAutoHome,
    start_dir: &Path,
    explicit_toolchain: Option<&str>,
    tool: &str,
    tool_args: &[String],
) -> Result<i32, String> {
    let (tc_root, tool_path) = resolve_tool_path(home, start_dir, explicit_toolchain, tool)?;
    let tc_bin = tc_root.join("bin");

    let mut path_entries = Vec::new();
    path_entries.push(tc_bin);
    if let Some(existing) = env::var_os("PATH") {
        path_entries.extend(env::split_paths(&existing));
    }
    let joined_path: OsString = env::join_paths(path_entries)
        .map_err(|e| format!("failed to construct PATH for child process: {e}"))?;

    let status = Command::new(&tool_path)
        .args(tool_args)
        .env("PATH", joined_path)
        .env("RUSTAUTO_TOOLCHAIN_DIR", &tc_root)
        .status()
        .map_err(|e| format!("failed to execute '{}': {e}", tool_path.display()))?;

    if let Some(code) = status.code() {
        return Ok(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return Ok(128 + sig);
        }
    }
    Ok(1)
}

/// Filter `./toolchain/` entries from an archive `MANIFEST.sha256` into a toolchain-root manifest.
fn extract_toolchain_manifest_entries(archive_manifest: &Path) -> Result<String, String> {
    let content = fs::read_to_string(archive_manifest)
        .map_err(|e| format!("failed to read '{}': {e}", archive_manifest.display()))?;
    let mut out = String::new();
    for line in content.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.len() < 67 {
            continue;
        }
        let (digest, rest) = trimmed.split_at(64);
        if !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Some((sep, path_part)) = rest
            .strip_prefix("  ")
            .map(|p| ("  ", p))
            .or_else(|| rest.strip_prefix(" *").map(|p| (" *", p)))
        else {
            continue;
        };
        if let Some(stripped) = path_part.strip_prefix("./toolchain/") {
            out.push_str(digest);
            out.push_str(sep);
            out.push_str("./");
            out.push_str(stripped);
            out.push('\n');
        }
    }
    if out.is_empty() {
        return Err(format!(
            "'{}' contains no ./toolchain/ checksum entries",
            archive_manifest.display()
        ));
    }
    Ok(out)
}

fn locate_extracted_package_root(extract_dir: &Path) -> Result<PathBuf, String> {
    if extract_dir.join("MANIFEST.sha256").is_file() || extract_dir.join("toolchain").is_dir() {
        return Ok(extract_dir.to_path_buf());
    }
    let mut subdirs = Vec::new();
    let entries = fs::read_dir(extract_dir)
        .map_err(|e| format!("failed to read '{}': {e}", extract_dir.display()))?;
    for entry in entries {
        let entry = entry
            .map_err(|e| format!("failed to read entry in '{}': {e}", extract_dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            subdirs.push(path);
        }
    }
    if subdirs.len() == 1 {
        return Ok(subdirs.remove(0));
    }
    Err(format!(
        "expected a single RustAuto package directory inside extracted archive '{}'",
        extract_dir.display()
    ))
}

/// Options for `rustauto-up install`.
#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub source: PathBuf,
    pub version_override: Option<String>,
    pub prefix_override: Option<PathBuf>,
    pub link_name: Option<String>,
}

/// Install a verified offline RustAuto archive (`.tar.gz` / `.tgz` / `.tar`) or extracted directory.
///
/// Verifies `MANIFEST.sha256` completely BEFORE modifying the destination directory,
/// stages into a sibling temp directory, atomically swaps into place, installs persistent
/// `${RUSTAUTO_HOME}/bin/rustauto-up`, and activates/links the toolchain.
pub fn cmd_install(home: &RustAutoHome, opts: &InstallOptions) -> Result<String, String> {
    let source_abs = make_absolute(&opts.source)?;
    if !source_abs.exists() {
        return Err(format!(
            "install source '{}' does not exist",
            source_abs.display()
        ));
    }

    let _extract_guard: Option<TempDirGuard>;
    let pkg_dir = if source_abs.is_file() {
        let extract_parent = env::temp_dir();
        let guard = TempDirGuard::create_in(&extract_parent, "rustauto-up-extract")?;
        let extract_root = guard.path().to_path_buf();
        let tar_out = Command::new("tar")
            .arg("-xf")
            .arg(&source_abs)
            .arg("-C")
            .arg(&extract_root)
            .output()
            .map_err(|e| format!("failed to invoke 'tar' to extract archive: {e}"))?;
        if !tar_out.status.success() {
            let stderr = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
            return Err(format!(
                "failed to extract archive '{}': {stderr}",
                source_abs.display()
            ));
        }
        let root = locate_extracted_package_root(&extract_root)?;
        _extract_guard = Some(guard);
        root
    } else if source_abs.is_dir() {
        _extract_guard = None;
        source_abs
    } else {
        return Err(format!(
            "install source '{}' is neither a file nor a directory",
            source_abs.display()
        ));
    };

    // 1. Verify full archive MANIFEST.sha256 before modifying any destination state.
    let archive_manifest = pkg_dir.join("MANIFEST.sha256");
    if !archive_manifest.is_file() {
        return Err(format!(
            "MANIFEST.sha256 not found in '{}'; refusing unverified install",
            pkg_dir.display()
        ));
    }
    verify_manifest_file(&pkg_dir, &archive_manifest).map_err(|errors| {
        let mut msg = format!(
            "Checksum verification failed against '{}'; target toolchain was not modified:\n",
            archive_manifest.display()
        );
        for err in errors.iter().take(20) {
            msg.push_str(&format!("  - {err}\n"));
        }
        msg.trim_end().to_string()
    })?;

    let prebuilt_dir = pkg_dir.join("toolchain");
    if !prebuilt_dir.is_dir() {
        return Err(format!(
            "archive '{}' does not contain a 'toolchain/' directory",
            pkg_dir.display()
        ));
    }
    if !is_executable_file(&prebuilt_dir.join("bin").join("rustc")) {
        return Err(format!(
            "prebuilt rustc not found or not executable at '{}'",
            prebuilt_dir.join("bin").join("rustc").display()
        ));
    }

    // 2. Determine toolchain version.
    let version = if let Some(ver) = &opts.version_override {
        validate_version(ver)?;
        ver.clone()
    } else if pkg_dir.join("BUILD_METADATA.txt").is_file() {
        read_metadata_version(&pkg_dir.join("BUILD_METADATA.txt"))?
    } else if prebuilt_dir.join("BUILD_METADATA.txt").is_file() {
        read_metadata_version(&prebuilt_dir.join("BUILD_METADATA.txt"))?
    } else {
        return Err(format!(
            "could not determine toolchain version from '{}'; pass --version <ver>",
            pkg_dir.display()
        ));
    };

    let managed = opts.prefix_override.is_none();
    let target_dir = match &opts.prefix_override {
        Some(p) => make_absolute(p)?,
        None => home.toolchain_dir(&version),
    };

    // 3. Stage into a sibling directory on the same filesystem for atomic swap.
    let parent_dir = target_dir
        .parent()
        .ok_or_else(|| format!("invalid target directory '{}'", target_dir.display()))?;
    let mut stage_guard = TempDirGuard::create_in(parent_dir, ".rustauto-stage")?;
    let stage_dir = stage_guard.path().to_path_buf();

    copy_tree_preserving(&prebuilt_dir, &stage_dir, false, true)?;

    // Ensure BUILD_METADATA.txt and SBOM.spdx.json are preserved in the installed toolchain.
    for meta_file in ["BUILD_METADATA.txt", "SBOM.spdx.json"] {
        let src_meta = pkg_dir.join(meta_file);
        let dst_meta = stage_dir.join(meta_file);
        if src_meta.is_file() && !dst_meta.is_file() {
            fs::copy(&src_meta, &dst_meta).map_err(|e| {
                format!(
                    "failed to copy '{}' to '{}': {e}",
                    src_meta.display(),
                    dst_meta.display()
                )
            })?;
        }
    }

    let stage_manifest_content = extract_toolchain_manifest_entries(&archive_manifest)?;
    let stage_manifest = stage_dir.join("MANIFEST.sha256");
    atomic_write_bytes(&stage_manifest, stage_manifest_content.as_bytes())?;

    // Verify staged toolchain integrity before swapping into target_dir.
    verify_manifest_file(&stage_dir, &stage_manifest).map_err(|errors| {
        let mut msg = format!(
            "Staged toolchain verification failed in '{}'; target '{}' was not modified:\n",
            stage_dir.display(),
            target_dir.display()
        );
        for err in errors.iter().take(20) {
            msg.push_str(&format!("  - {err}\n"));
        }
        msg.trim_end().to_string()
    })?;

    // 4. Atomic directory swap.
    if target_dir.exists() || fs::symlink_metadata(&target_dir).is_ok() {
        let backup_guard = TempDirGuard::create_in(parent_dir, ".rustauto-old")?;
        let backup_dir = backup_guard.path().join("prev");
        fs::rename(&target_dir, &backup_dir)
            .map_err(|e| format!("failed to back up existing '{}': {e}", target_dir.display()))?;
        if let Err(err) = fs::rename(&stage_dir, &target_dir) {
            let _ = fs::rename(&backup_dir, &target_dir);
            return Err(format!(
                "failed to move staged toolchain into '{}': {err} (restored previous installation)",
                target_dir.display()
            ));
        }
        stage_guard.disarm();
        drop(backup_guard);
    } else {
        fs::rename(&stage_dir, &target_dir).map_err(|e| {
            format!(
                "failed to move staged toolchain into '{}': {e}",
                target_dir.display()
            )
        })?;
        stage_guard.disarm();
    }

    let mut out = format!(
        "[rustauto-up] Installed RustAuto {version} to {}\n",
        target_dir.display()
    );

    // 5. Persist rustauto-up into ${RUSTAUTO_HOME}/bin/rustauto-up for managed installs.
    if managed {
        let staged_up = target_dir.join("bin").join("rustauto-up");
        if is_executable_file(&staged_up) {
            atomic_copy_file(&staged_up, &home.manager_bin())?;
            out.push_str(&format!(
                "[rustauto-up] Installed persistent manager binary to {}\n",
                home.manager_bin().display()
            ));
        }
        let act_out = cmd_activate(home, &version, opts.link_name.as_deref())?;
        out.push_str(&act_out);
    } else if let Some(link_name) = &opts.link_name {
        if !rustup_available() {
            return Err(format!(
                "rustup not found on PATH; cannot link '{link_name}'"
            ));
        }
        rustup_link_toolchain(link_name, &target_dir)?;
        out.push_str(&format!(
            "[rustauto-up] Linked rustup toolchain '{link_name}' -> {}\n",
            target_dir.display()
        ));
    }

    Ok(out)
}

/// Export an installed RustAuto toolchain into a verifiable offline `.tar.gz` bundle.
pub fn cmd_archive(
    home: &RustAutoHome,
    version: Option<&str>,
    output_path: &Path,
) -> Result<String, String> {
    let (resolved_ver, source_dir) = if let Some(ver) = version {
        validate_version(ver)?;
        let dir = home.toolchain_dir(ver);
        (ver.to_string(), dir)
    } else {
        let active = home.active_version().ok_or_else(|| {
            format!(
                "no active RustAuto toolchain found at {}; specify a version to archive",
                home.current_link().display()
            )
        })?;
        validate_version(&active)?;
        let dir = home.toolchain_dir(&active);
        (active, dir)
    };

    if !source_dir.is_dir() {
        return Err(format!(
            "RustAuto version '{resolved_ver}' is not installed at {}",
            source_dir.display()
        ));
    }

    // Verify source toolchain integrity before archiving.
    let source_manifest = source_dir.join("MANIFEST.sha256");
    if !source_manifest.is_file() {
        return Err(format!(
            "MANIFEST.sha256 not found in '{}'; refusing to archive unverified toolchain",
            source_dir.display()
        ));
    }
    verify_manifest_file(&source_dir, &source_manifest).map_err(|errors| {
        let mut msg = format!(
            "Source toolchain integrity check failed for '{}'; archive aborted:\n",
            source_dir.display()
        );
        for err in errors.iter().take(20) {
            msg.push_str(&format!("  - {err}\n"));
        }
        msg.trim_end().to_string()
    })?;

    let output_abs = make_absolute(output_path)?;
    let output_parent = output_abs
        .parent()
        .ok_or_else(|| format!("invalid output path '{}'", output_abs.display()))?;
    fs::create_dir_all(output_parent).map_err(|e| {
        format!(
            "failed to create output directory '{}': {e}",
            output_parent.display()
        )
    })?;

    let stage_guard = TempDirGuard::create_in(&env::temp_dir(), "rustauto-up-archive")?;
    let pkg_name = format!("rustauto-{resolved_ver}-offline");
    let pkg_dir = stage_guard.path().join(&pkg_name);
    let tc_dst = pkg_dir.join("toolchain");

    copy_tree_preserving(&source_dir, &tc_dst, true, true)?;

    // Preserve BUILD_METADATA.txt and SBOM.spdx.json at archive root (as well as in toolchain/).
    let src_meta = source_dir.join("BUILD_METADATA.txt");
    if src_meta.is_file() {
        fs::copy(&src_meta, pkg_dir.join("BUILD_METADATA.txt"))
            .map_err(|e| format!("failed to copy BUILD_METADATA.txt into archive stage: {e}"))?;
    } else {
        let generated_meta =
            format!("Product: RustAuto Compiler Distribution\nVersion: {resolved_ver}\n");
        fs::write(pkg_dir.join("BUILD_METADATA.txt"), &generated_meta)
            .map_err(|e| format!("failed to write BUILD_METADATA.txt into archive stage: {e}"))?;
        fs::write(tc_dst.join("BUILD_METADATA.txt"), &generated_meta).map_err(|e| {
            format!("failed to write toolchain/BUILD_METADATA.txt into archive stage: {e}")
        })?;
    }

    let src_sbom = source_dir.join("SBOM.spdx.json");
    if src_sbom.is_file() {
        fs::copy(&src_sbom, pkg_dir.join("SBOM.spdx.json"))
            .map_err(|e| format!("failed to copy SBOM.spdx.json into archive stage: {e}"))?;
    }

    let manifest_entries = generate_manifest_file(&pkg_dir, &pkg_dir.join("MANIFEST.sha256"))?;

    let epoch = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .or_else(|| read_metadata_epoch(&pkg_dir.join("BUILD_METADATA.txt")))
        .unwrap_or_else(|| "1700000000".to_string());

    let out_file_name = output_abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive.tar.gz");
    let tmp_archive = output_parent.join(format!(".{out_file_name}.tmp.{}", next_temp_suffix()));

    let pack_res = pack_deterministic_tar_gz(stage_guard.path(), &pkg_name, &epoch, &tmp_archive);
    if let Err(err) = pack_res {
        let _ = fs::remove_file(&tmp_archive);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_archive, &output_abs) {
        let _ = fs::remove_file(&tmp_archive);
        return Err(format!(
            "failed to finalize archive '{}': {err}",
            output_abs.display()
        ));
    }

    Ok(format!(
        "[rustauto-up] Exported offline archive for RustAuto {resolved_ver} -> {} ({manifest_entries} file(s) hashed)\n",
        output_abs.display()
    ))
}

fn pack_deterministic_tar_gz(
    stage_root: &Path,
    pkg_name: &str,
    epoch: &str,
    tmp_archive: &Path,
) -> Result<(), String> {
    let mut tar_child = Command::new("tar")
        .arg("--sort=name")
        .arg(format!("--mtime=@{epoch}"))
        .arg("--owner=0")
        .arg("--group=0")
        .arg("--numeric-owner")
        .arg("-cf")
        .arg("-")
        .arg("-C")
        .arg(stage_root)
        .arg(pkg_name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn 'tar': {e}"))?;

    let tar_stdout = tar_child
        .stdout
        .take()
        .ok_or_else(|| "failed to capture tar stdout pipe".to_string())?;

    let out_file = File::create(tmp_archive)
        .map_err(|e| format!("failed to create '{}': {e}", tmp_archive.display()))?;

    let gzip_out = Command::new("gzip")
        .arg("-n")
        .stdin(Stdio::from(tar_stdout))
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to invoke 'gzip': {e}"))?;

    let tar_out = tar_child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for 'tar': {e}"))?;

    if !tar_out.status.success() {
        let stderr = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
        return Err(format!("tar failed while creating archive: {stderr}"));
    }
    if !gzip_out.status.success() {
        let stderr = String::from_utf8_lossy(&gzip_out.stderr).trim().to_string();
        return Err(format!("gzip failed while compressing archive: {stderr}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_version_strings() {
        assert!(validate_version("0.4.0").is_ok());
        assert!(validate_version("0.4.0-rc1+build.2").is_ok());
        assert!(validate_version("1.0_alpha").is_ok());

        assert!(validate_version("").is_err());
        assert!(validate_version("../evil").is_err());
        assert!(validate_version("0.4..0").is_err());
        assert!(validate_version("-0.4.0").is_err());
        assert!(validate_version("0.4.0/sub").is_err());
    }

    #[test]
    fn parses_rustauto_toml_and_rust_toolchain_toml() {
        let p = Path::new("rustauto.toml");
        assert_eq!(
            parse_rustauto_manifest("[toolchain]\nversion = \"0.4.0\" # pinned\n", p).unwrap(),
            "0.4.0"
        );
        assert_eq!(
            parse_rustauto_manifest("[toolchain]\nchannel = 'rustauto-0.3.0'\n", p).unwrap(),
            "0.3.0"
        );
        assert_eq!(
            parse_rustauto_manifest("version = \"0.5.0-beta1\"\n", p).unwrap(),
            "0.5.0-beta1"
        );
        assert!(parse_rustauto_manifest("[other]\nfoo = \"bar\"\n", p).is_err());

        let rt = Path::new("rust-toolchain.toml");
        assert_eq!(
            parse_rust_toolchain_manifest("[toolchain]\nchannel = \"rustauto-0.4.0\"\n", rt)
                .unwrap(),
            Some(Some("0.4.0".to_string()))
        );
        assert_eq!(
            parse_rust_toolchain_manifest("[toolchain]\nchannel = \"rustauto\"\n", rt).unwrap(),
            Some(None)
        );
        assert_eq!(
            parse_rust_toolchain_manifest("[toolchain]\nchannel = \"1.85.0\"\n", rt).unwrap(),
            None
        );
    }

    #[test]
    fn resolves_project_pin_walking_ancestors() {
        let base = TempDirGuard::create_in(&env::temp_dir(), "rustauto-up-pin-test").unwrap();
        let nested = base.path().join("ecu").join("app").join("src");
        fs::create_dir_all(&nested).unwrap();

        // No manifest -> ActiveCurrent
        assert_eq!(
            resolve_project_pin(&nested, None).unwrap(),
            PinSource::ActiveCurrent
        );

        // Ancestor rust-toolchain.toml
        let rt_path = base.path().join("rust-toolchain.toml");
        fs::write(&rt_path, "[toolchain]\nchannel = \"rustauto-0.3.0\"\n").unwrap();
        assert_eq!(
            resolve_project_pin(&nested, None).unwrap(),
            PinSource::RustToolchainManifest {
                path: rt_path.clone(),
                version: Some("0.3.0".to_string()),
            }
        );

        // rustauto.toml in same dir beats rust-toolchain.toml
        let ra_path = base.path().join("rustauto.toml");
        fs::write(&ra_path, "[toolchain]\nversion = \"0.4.0\"\n").unwrap();
        assert_eq!(
            resolve_project_pin(&nested, None).unwrap(),
            PinSource::RustAutoManifest {
                path: ra_path,
                version: "0.4.0".to_string(),
            }
        );

        // CLI flag beats manifests
        assert_eq!(
            resolve_project_pin(&nested, Some("rustauto-0.5.0")).unwrap(),
            PinSource::CliFlag("0.5.0".to_string())
        );
    }
}
