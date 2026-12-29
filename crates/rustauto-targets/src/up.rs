use crate::archive::{create_deterministic_tar_gz, extract_tar_archive};
use crate::ed25519::{
    TrustedPublicKey, builtin_trusted_keys, encode_hex, load_public_keys_from_file,
    parse_detached_signature, parse_private_key_seed, parse_public_key_bytes, sign as ed25519_sign,
    verify_with_keyring,
};
use crate::mirror::{
    ENV_AUTH_TOKEN, ENV_MIRROR_TOKEN, ENV_MIRROR_URL, download_release_from_mirror,
    https_download_to_file, list_configured_mirror_origins, normalize_mirror_origin,
    remove_mirror_token, resolve_ca_cert, resolve_mirror_token, save_mirror_token,
};
use crate::self_test::{generate_manifest_file, is_executable_file, verify_manifest_file};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Default `RUSTAUTO_HOME` environment variable name.
pub const ENV_RUSTAUTO_HOME: &str = "RUSTAUTO_HOME";

/// Optional environment variable specifying an additional trusted Ed25519 public key (path or hex/base64).
pub const ENV_PUBLIC_KEY: &str = "RUSTAUTO_PUBLIC_KEY";

/// Resolved RustAuto home layout (`${RUSTAUTO_HOME:-~/.local/rustauto}` or `%LOCALAPPDATA%\rustauto` on Windows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustAutoHome {
    pub root: PathBuf,
}

impl RustAutoHome {
    /// Resolve the RustAuto home directory from an explicit override, `RUSTAUTO_HOME`,
    /// or platform home variables (`HOME`, `LOCALAPPDATA`, `USERPROFILE`).
    pub fn resolve(explicit: Option<&Path>) -> Result<Self, String> {
        Self::resolve_with_env(explicit, |name| env::var_os(name))
    }

    /// Resolve the RustAuto home directory using a custom environment lookup (for deterministic testing).
    pub fn resolve_with_env<F>(explicit: Option<&Path>, get_env: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<OsString>,
    {
        let non_empty = |name: &str| get_env(name).filter(|v| !v.is_empty());

        let raw = if let Some(dir) = explicit {
            dir.to_path_buf()
        } else if let Some(val) = non_empty(ENV_RUSTAUTO_HOME) {
            PathBuf::from(val)
        } else {
            #[cfg(windows)]
            let platform_home = non_empty("LOCALAPPDATA")
                .map(|v| PathBuf::from(v).join("rustauto"))
                .or_else(|| {
                    non_empty("USERPROFILE")
                        .map(|v| PathBuf::from(v).join(".local").join("rustauto"))
                })
                .or_else(|| {
                    non_empty("HOME").map(|v| PathBuf::from(v).join(".local").join("rustauto"))
                });

            #[cfg(not(windows))]
            let platform_home = non_empty("HOME")
                .map(|v| PathBuf::from(v).join(".local").join("rustauto"))
                .or_else(|| non_empty("LOCALAPPDATA").map(|v| PathBuf::from(v).join("rustauto")))
                .or_else(|| {
                    non_empty("USERPROFILE")
                        .map(|v| PathBuf::from(v).join(".local").join("rustauto"))
                });

            platform_home.ok_or_else(|| {
                format!(
                    "cannot determine RustAuto home directory: set {ENV_RUSTAUTO_HOME}, HOME, LOCALAPPDATA, USERPROFILE, or pass --home <dir>"
                )
            })?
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
        self.bin_dir()
            .join(format!("rustauto-up{}", env::consts::EXE_SUFFIX))
    }

    pub fn trusted_keys_dir(&self) -> PathBuf {
        self.root.join("trusted-keys")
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

    /// Return the currently active version from `${RUSTAUTO_HOME}/current` (symlink, junction, or pointer file).
    pub fn active_version(&self) -> Option<String> {
        let link = self.current_link();
        let meta = fs::symlink_metadata(&link).ok()?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            let target = fs::read_link(&link).ok()?;
            let name = target.file_name()?.to_str()?;
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        } else if ft.is_file() {
            let raw = fs::read_to_string(&link).ok()?;
            parse_pointer_version(&raw)
        } else {
            // Windows directory junctions may appear as directories depending on std version;
            // attempt read_link before giving up.
            let target = fs::read_link(&link).ok()?;
            let name = target.file_name()?.to_str()?;
            if name.is_empty() {
                None
            } else {
                Some(name.to_string())
            }
        }
    }

    /// Resolve the directory of the active toolchain from symlink, directory junction, or pointer file.
    pub fn resolve_active_toolchain_dir(&self) -> Result<PathBuf, String> {
        let current = self.current_link();
        let Ok(meta) = fs::symlink_metadata(&current) else {
            return Err(format!(
                "no active RustAuto toolchain found at {}; run 'rustauto-up activate <version>' or pass --prefix <dir>",
                current.display()
            ));
        };
        if meta.file_type().is_file() {
            let raw = fs::read_to_string(&current).map_err(|e| {
                format!("failed to read active pointer '{}': {e}", current.display())
            })?;
            let ver = parse_pointer_version(&raw).ok_or_else(|| {
                format!(
                    "invalid active toolchain pointer file '{}'",
                    current.display()
                )
            })?;
            let dir = self.toolchain_dir(&ver);
            if !dir.is_dir() {
                return Err(format!(
                    "active RustAuto toolchain '{ver}' is missing at {}",
                    dir.display()
                ));
            }
            return Ok(dir);
        }
        fs::canonicalize(&current).map_err(|e| {
            format!(
                "failed to resolve active RustAuto toolchain '{}': {e}",
                current.display()
            )
        })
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

fn parse_pointer_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let ver = trimmed
        .strip_prefix("toolchains/")
        .or_else(|| trimmed.strip_prefix("toolchains\\"))
        .unwrap_or(trimmed);
    if validate_version(ver).is_ok() {
        Some(ver.to_string())
    } else {
        None
    }
}

fn replace_file_atomic(tmp: &Path, dst: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        if dst.exists() {
            let _ = fs::remove_file(dst);
        }
    }
    if let Err(err) = fs::rename(tmp, dst) {
        let _ = fs::remove_file(tmp);
        return Err(format!(
            "failed to move '{}' to '{}': {err}",
            tmp.display(),
            dst.display()
        ));
    }
    Ok(())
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
    replace_file_atomic(&tmp, path)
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
    replace_file_atomic(&tmp, dst)
}

fn remove_current_pointer(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() || meta.file_type().is_file() {
        let _ = fs::remove_file(path);
    } else if meta.file_type().is_dir() {
        // Directory junction on Windows is removed with remove_dir (does not delete target contents).
        let _ = fs::remove_dir(path);
    }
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
fn atomic_symlink(target: &Path, link_path: &Path) -> Result<(), String> {
    let parent = link_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    remove_current_pointer(link_path);

    let abs_target = if target.is_absolute() {
        target.to_path_buf()
    } else {
        parent.join(target)
    };

    // Prefer a Windows NTFS directory junction (requires no elevated privileges);
    // if mklink /J is unavailable, fall back to an atomic active-version pointer file.
    #[cfg(windows)]
    {
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link_path)
            .arg(&abs_target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if status.is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }

    let _ = abs_target;
    let pointer_text = format!("{}\n", target.to_string_lossy().replace('\\', "/"));
    atomic_write_bytes(link_path, pointer_text.as_bytes())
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
        if is_root
            && skip_root_manifest
            && matches!(
                name.to_str(),
                Some(
                    "MANIFEST.sha256"
                        | "MANIFEST.sha256.sig"
                        | "MANIFEST.archive.sha256"
                        | "MANIFEST.archive.sha256.sig"
                )
            )
        {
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
                let target_meta = fs::metadata(&src_path).map_err(|e| {
                    format!(
                        "failed to resolve symlink target '{}': {e}",
                        src_path.display()
                    )
                })?;
                if target_meta.is_dir() {
                    copy_tree_preserving(&src_path, &dst_path, skip_root_manifest, false)?;
                } else if target_meta.is_file() {
                    fs::copy(&src_path, &dst_path).map_err(|e| {
                        format!(
                            "failed to copy symlink target '{}' to '{}': {e}",
                            src_path.display(),
                            dst_path.display()
                        )
                    })?;
                }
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

/// Options for `rustauto-up verify`.
#[derive(Debug, Clone, Default)]
pub struct VerifyOptions {
    pub version: Option<String>,
    pub prefix: Option<PathBuf>,
    pub public_keys: Vec<String>,
    pub allow_unsigned: bool,
    pub start_dir: Option<PathBuf>,
}

/// Load all trusted Ed25519 public keys from built-in release keys, `${RUSTAUTO_HOME}/trusted-keys/`,
/// `RUSTAUTO_PUBLIC_KEY`, `rustauto.toml`, and `--public-key`.
pub fn load_trusted_public_keys(
    home: &RustAutoHome,
    cli_keys: &[String],
    manifest_keys: &[String],
) -> Result<Vec<TrustedPublicKey>, String> {
    let mut keys = builtin_trusted_keys();

    let trusted_dir = home.trusted_keys_dir();
    if trusted_dir.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(&trusted_dir)
            .map_err(|e| format!("failed to read '{}': {e}", trusted_dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .collect();
        entries.sort();
        for key_file in entries {
            keys.extend(load_public_keys_from_file(&key_file)?);
        }
    }

    if let Ok(env_key) = env::var(ENV_PUBLIC_KEY) {
        let trimmed = env_key.trim();
        if !trimmed.is_empty() {
            keys.extend(parse_public_key_spec(trimmed, "env-public-key")?);
        }
    }

    for (idx, spec) in manifest_keys.iter().enumerate() {
        keys.extend(parse_public_key_spec(
            spec,
            &format!("manifest-key-{}", idx + 1),
        )?);
    }

    for (idx, spec) in cli_keys.iter().enumerate() {
        keys.extend(parse_public_key_spec(
            spec,
            &format!("cli-key-{}", idx + 1),
        )?);
    }

    Ok(keys)
}

fn parse_public_key_spec(spec: &str, default_id: &str) -> Result<Vec<TrustedPublicKey>, String> {
    let path = Path::new(spec);
    if path.is_file() {
        load_public_keys_from_file(path)
    } else {
        Ok(vec![parse_public_key_bytes(spec.as_bytes(), default_id)?])
    }
}

/// Verify the Ed25519 signature of `MANIFEST.sha256` inside `dir` BEFORE checking file hashes.
///
/// Supports either:
/// - Direct `MANIFEST.sha256.sig` over `MANIFEST.sha256` (release archive or directly signed dir)
/// - Preserved `MANIFEST.archive.sha256` + `MANIFEST.archive.sha256.sig` bound to installed `MANIFEST.sha256`
fn verify_manifest_signature_in_dir(
    dir: &Path,
    trusted_keys: &[TrustedPublicKey],
    allow_unsigned: bool,
) -> Result<Option<String>, String> {
    let manifest_path = dir.join("MANIFEST.sha256");
    let direct_sig_path = dir.join("MANIFEST.sha256.sig");
    let archive_manifest_path = dir.join("MANIFEST.archive.sha256");
    let archive_sig_path = dir.join("MANIFEST.archive.sha256.sig");

    if direct_sig_path.is_file() {
        let manifest_bytes = fs::read(&manifest_path)
            .map_err(|e| format!("failed to read '{}': {e}", manifest_path.display()))?;
        let sig_bytes = fs::read(&direct_sig_path)
            .map_err(|e| format!("failed to read '{}': {e}", direct_sig_path.display()))?;
        let sig = parse_detached_signature(&sig_bytes).map_err(|e| {
            format!(
                "invalid detached signature '{}': {e}",
                direct_sig_path.display()
            )
        })?;
        let key_id = verify_with_keyring(trusted_keys, &manifest_bytes, &sig).map_err(|e| {
            format!(
                "Ed25519 signature verification failed for '{}': {e}",
                manifest_path.display()
            )
        })?;
        return Ok(Some(key_id));
    }

    if archive_manifest_path.is_file() && archive_sig_path.is_file() {
        let archive_bytes = fs::read(&archive_manifest_path)
            .map_err(|e| format!("failed to read '{}': {e}", archive_manifest_path.display()))?;
        let sig_bytes = fs::read(&archive_sig_path)
            .map_err(|e| format!("failed to read '{}': {e}", archive_sig_path.display()))?;
        let sig = parse_detached_signature(&sig_bytes).map_err(|e| {
            format!(
                "invalid detached signature '{}': {e}",
                archive_sig_path.display()
            )
        })?;
        let key_id = verify_with_keyring(trusted_keys, &archive_bytes, &sig).map_err(|e| {
            format!(
                "Ed25519 signature verification failed for '{}': {e}",
                archive_manifest_path.display()
            )
        })?;
        // Ensure installed MANIFEST.sha256 matches the signed archive's ./toolchain/ entries verbatim.
        let expected_tc_manifest = extract_toolchain_manifest_entries(&archive_manifest_path)?;
        let actual_tc_manifest = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read '{}': {e}", manifest_path.display()))?;
        if actual_tc_manifest != expected_tc_manifest {
            return Err(format!(
                "installed '{}' does not match signed archive manifest '{}'",
                manifest_path.display(),
                archive_manifest_path.display()
            ));
        }
        return Ok(Some(key_id));
    }

    if allow_unsigned {
        eprintln!(
            "[rustauto-up] WARNING: skipping Ed25519 signature verification (--allow-unsigned) for '{}'; use only for local development builds.",
            dir.display()
        );
        return Ok(None);
    }

    Err(format!(
        "detached Ed25519 signature '{}' is missing; refusing unverified toolchain (provide a signed release or pass --allow-unsigned for local dev builds)",
        direct_sig_path.display()
    ))
}

/// Verify Ed25519 signature and `MANIFEST.sha256` for a specific version, explicit prefix, or active toolchain.
pub fn cmd_verify(
    home: &RustAutoHome,
    version: Option<&str>,
    prefix: Option<&Path>,
) -> Result<String, String> {
    cmd_verify_with_options(
        home,
        &VerifyOptions {
            version: version.map(str::to_string),
            prefix: prefix.map(Path::to_path_buf),
            public_keys: Vec::new(),
            allow_unsigned: false,
            start_dir: None,
        },
    )
}

/// Verify Ed25519 signature and `MANIFEST.sha256` with explicit trust and unsigned options.
pub fn cmd_verify_with_options(
    home: &RustAutoHome,
    opts: &VerifyOptions,
) -> Result<String, String> {
    let target_dir = if let Some(ver) = opts.version.as_deref() {
        validate_version(ver)?;
        home.toolchain_dir(ver)
    } else if let Some(p) = opts.prefix.as_deref() {
        make_absolute(p)?
    } else {
        home.resolve_active_toolchain_dir()?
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

    let manifest_keys = resolve_project_manifest_keys(opts.start_dir.as_deref())?;
    let trusted_keys = load_trusted_public_keys(home, &opts.public_keys, &manifest_keys)?;

    // 1. Verify Ed25519 signature BEFORE checking file hashes.
    let verified_key =
        verify_manifest_signature_in_dir(&target_dir, &trusted_keys, opts.allow_unsigned)?;

    // 2. Verify SHA-256 checksums for all files listed in MANIFEST.sha256.
    match verify_manifest_file(&target_dir, &manifest_path) {
        Ok(checked) => {
            let sig_note = match verified_key {
                Some(kid) => format!("signature OK via '{kid}', "),
                None => "unsigned (--allow-unsigned), ".to_string(),
            };
            Ok(format!(
                "[rustauto-up] Verification PASSED for {} ({sig_note}{checked} file(s) verified)\n",
                target_dir.display()
            ))
        }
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

fn resolve_project_manifest_keys(start_dir: Option<&Path>) -> Result<Vec<String>, String> {
    let dir = match start_dir {
        Some(d) => d.to_path_buf(),
        None => match env::current_dir() {
            Ok(d) => d,
            Err(_) => return Ok(Vec::new()),
        },
    };
    if let Some((_, manifest)) = find_project_rustauto_manifest(&dir)? {
        Ok(manifest.public_keys)
    } else {
        Ok(Vec::new())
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
        remove_current_pointer(&home.current_link());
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

/// Parsed `rustauto.toml` project manifest including toolchain version, mirror, CA cert, and trust roots.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RustAutoManifest {
    pub version: Option<String>,
    pub mirror_url: Option<String>,
    pub ca_cert: Option<PathBuf>,
    pub public_keys: Vec<String>,
}

fn parse_toml_string_array(raw: &str) -> Option<Vec<String>> {
    let s = raw.trim();
    if !(s.starts_with('[') && s.ends_with(']')) {
        return None;
    }
    let inner = s[1..s.len() - 1].trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in inner.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(parse_toml_string_value(trimmed)?);
    }
    Some(out)
}

fn resolve_manifest_rel_path(manifest_path: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(parent) = manifest_path.parent() {
        parent.join(p)
    } else {
        p.to_path_buf()
    }
}

fn resolve_manifest_key_spec(manifest_path: &Path, raw: &str) -> String {
    let candidate = resolve_manifest_rel_path(manifest_path, raw);
    if candidate.is_file() {
        candidate.to_string_lossy().into_owned()
    } else {
        raw.to_string()
    }
}

/// Parse a `rustauto.toml` manifest file including optional `[mirror]` and `[trust]` tables.
pub fn parse_rustauto_manifest_full(
    content: &str,
    path: &Path,
) -> Result<RustAutoManifest, String> {
    let mut section = String::new();
    let mut found_version: Option<String> = None;
    let mut found_channel: Option<String> = None;
    let mut mirror_url: Option<String> = None;
    let mut ca_cert: Option<PathBuf> = None;
    let mut public_keys: Vec<String> = Vec::new();

    let mut lines = content.lines();
    while let Some(raw_line) = lines.next() {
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

        if matches!(
            (section.as_str(), key),
            ("trust", "public_keys") | ("mirror", "public_keys")
        ) {
            let mut combined = val_raw.trim().to_string();
            if combined.starts_with('[') && !combined.contains(']') {
                for next_raw in lines.by_ref() {
                    let next_clean = strip_toml_comment(next_raw);
                    if !next_clean.is_empty() {
                        combined.push(' ');
                        combined.push_str(next_clean);
                    }
                    if next_clean.contains(']') {
                        break;
                    }
                }
            }
            if let Some(items) = parse_toml_string_array(&combined) {
                for item in items {
                    public_keys.push(resolve_manifest_key_spec(path, &item));
                }
                continue;
            }
        }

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
            ("mirror", "url") | ("toolchain", "mirror") | ("", "mirror") => {
                mirror_url = Some(val);
            }
            ("mirror", "ca_cert") | ("mirror", "ca-cert") => {
                ca_cert = Some(resolve_manifest_rel_path(path, &val));
            }
            ("mirror", "public_key")
            | ("mirror", "public-key")
            | ("trust", "public_key")
            | ("trust", "public-key") => {
                public_keys.push(resolve_manifest_key_spec(path, &val));
            }
            _ => {}
        }
    }

    let version = if let Some(ver) = found_version {
        Some(
            normalize_toolchain_version(&ver)
                .map_err(|e| format!("invalid toolchain version in '{}': {e}", path.display()))?,
        )
    } else if let Some(chan) = found_channel {
        Some(
            normalize_toolchain_version(&chan)
                .map_err(|e| format!("invalid toolchain channel in '{}': {e}", path.display()))?,
        )
    } else {
        None
    };

    Ok(RustAutoManifest {
        version,
        mirror_url,
        ca_cert,
        public_keys,
    })
}

/// Find and parse the nearest ancestor `rustauto.toml` starting from `start_dir`.
pub fn find_project_rustauto_manifest(
    start_dir: &Path,
) -> Result<Option<(PathBuf, RustAutoManifest)>, String> {
    for dir in start_dir.ancestors() {
        let rustauto_toml = dir.join("rustauto.toml");
        if rustauto_toml.is_file() {
            let content = fs::read_to_string(&rustauto_toml)
                .map_err(|e| format!("failed to read '{}': {e}", rustauto_toml.display()))?;
            let manifest = parse_rustauto_manifest_full(&content, &rustauto_toml)?;
            return Ok(Some((rustauto_toml, manifest)));
        }
    }
    Ok(None)
}

/// Parse a `rustauto.toml` manifest file and return the pinned version string.
///
/// Supported forms:
/// - `[toolchain]` table with `version = "0.4.0"` or `channel = "rustauto-0.4.0"`
/// - Top-level `version = "0.4.0"` or `toolchain = "0.4.0"`
pub fn parse_rustauto_manifest(content: &str, path: &Path) -> Result<String, String> {
    let parsed = parse_rustauto_manifest_full(content, path)?;
    parsed.version.ok_or_else(|| {
        format!(
            "manifest '{}' does not specify a toolchain version (expected [toolchain] version = \"<ver>\" or channel = \"rustauto-<ver>\")",
            path.display()
        )
    })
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
            home.resolve_active_toolchain_dir().map_err(|_| {
                format!(
                    "no active RustAuto toolchain found at {} and no project manifest pins a version; run 'rustauto-up activate <version>' or add rustauto.toml",
                    home.current_link().display()
                )
            })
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

fn find_executable_in_bin(bin_dir: &Path, tool: &str) -> Option<PathBuf> {
    let suffix = env::consts::EXE_SUFFIX;
    if !suffix.is_empty() && !tool.ends_with(suffix) {
        let with_ext = bin_dir.join(format!("{tool}{suffix}"));
        if is_executable_file(&with_ext) {
            return Some(with_ext);
        }
    }
    let direct = bin_dir.join(tool);
    if is_executable_file(&direct) {
        return Some(direct);
    }
    None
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
    let bin_dir = tc_root.join("bin");
    if let Some(candidate) = find_executable_in_bin(&bin_dir, tool) {
        return Ok((tc_root, candidate));
    }
    Err(format!(
        "tool '{tool}' not found or not executable in '{}'",
        bin_dir.display()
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
#[derive(Debug, Clone, Default)]
pub struct InstallOptions {
    /// Local archive/directory path, direct `https://...` archive URL, or `None` to resolve from `rustauto.toml`.
    pub source: Option<String>,
    pub version_override: Option<String>,
    pub prefix_override: Option<PathBuf>,
    pub link_name: Option<String>,
    pub mirror_override: Option<String>,
    pub ca_cert_override: Option<PathBuf>,
    pub target_override: Option<String>,
    pub public_keys: Vec<String>,
    pub allow_unsigned: bool,
    pub start_dir: Option<PathBuf>,
}

/// Install a verified RustAuto archive (local `.tar.gz`/`.tgz`/`.tar`/directory, or remote HTTPS mirror).
///
/// Verifies the detached Ed25519 signature (`MANIFEST.sha256.sig`) and all SHA-256 checksums
/// in `MANIFEST.sha256` completely BEFORE modifying the destination directory, stages into a
/// sibling temp directory, atomically swaps into place, installs persistent
/// `${RUSTAUTO_HOME}/bin/rustauto-up`, and activates/links the toolchain.
pub fn cmd_install(home: &RustAutoHome, opts: &InstallOptions) -> Result<String, String> {
    let start_dir = match &opts.start_dir {
        Some(d) => d.clone(),
        None => {
            env::current_dir().map_err(|e| format!("failed to determine current directory: {e}"))?
        }
    };
    let project_manifest = find_project_rustauto_manifest(&start_dir)?;
    let manifest_keys = project_manifest
        .as_ref()
        .map(|(_, m)| m.public_keys.clone())
        .unwrap_or_default();
    let trusted_keys = load_trusted_public_keys(home, &opts.public_keys, &manifest_keys)?;

    let is_remote_url = opts
        .source
        .as_deref()
        .is_some_and(|s| s.starts_with("https://") || s.starts_with("http://"));
    let configured_mirror_url = opts
        .mirror_override
        .clone()
        .or_else(|| {
            project_manifest
                .as_ref()
                .and_then(|(_, m)| m.mirror_url.clone())
        })
        .or_else(|| {
            env::var(ENV_MIRROR_URL)
                .ok()
                .filter(|v| !v.trim().is_empty())
        });
    let source_is_remote_version = opts.source.as_deref().is_some_and(|s| {
        !is_remote_url
            && (opts.mirror_override.is_some()
                || (configured_mirror_url.is_some() && !Path::new(s).exists()))
            && validate_version(s).is_ok()
    });
    let is_remote = opts.source.is_none() || is_remote_url || source_is_remote_version;

    if is_remote && opts.allow_unsigned {
        return Err(
            "--allow-unsigned is only permitted for local development builds, never for remote HTTPS mirror installs"
                .to_string(),
        );
    }

    let _download_guard: Option<TempDirGuard>;
    let remote_manifest_bytes: Option<Vec<u8>>;
    let resolved_local_source: PathBuf;

    if is_remote {
        let dl_guard = TempDirGuard::create_in(&env::temp_dir(), "rustauto-up-download")?;
        let manifest_ca = project_manifest
            .as_ref()
            .and_then(|(_, m)| m.ca_cert.as_deref());
        let ca_cert = resolve_ca_cert(opts.ca_cert_override.as_deref(), manifest_ca);

        if is_remote_url {
            let direct_url = opts.source.as_deref().unwrap_or_default();
            let token = resolve_mirror_token(home, direct_url)?;
            let dl_path = dl_guard.path().join("release.tar.gz");
            https_download_to_file(direct_url, &dl_path, ca_cert.as_deref(), token.as_deref())?;
            resolved_local_source = dl_path;
            remote_manifest_bytes = None;
        } else {
            let mirror_url = configured_mirror_url.ok_or_else(|| {
                "no install source specified and no mirror URL found in rustauto.toml ([mirror] url = \"https://...\"), --mirror, or RUSTAUTO_MIRROR_URL".to_string()
            })?;

            let version = opts
                .version_override
                .clone()
                .or_else(|| {
                    if source_is_remote_version {
                        opts.source.clone()
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    project_manifest
                        .as_ref()
                        .and_then(|(_, m)| m.version.clone())
                })
                .ok_or_else(|| {
                    "no toolchain version specified in rustauto.toml ([toolchain] version = \"<ver>\") or --version <ver>".to_string()
                })?;
            validate_version(&version)?;

            let downloaded = download_release_from_mirror(
                home,
                &mirror_url,
                &version,
                opts.target_override.as_deref(),
                ca_cert.as_deref(),
                &trusted_keys,
                dl_guard.path(),
            )?;
            resolved_local_source = downloaded.archive_path;
            remote_manifest_bytes = downloaded.remote_manifest_bytes;
        }
        _download_guard = Some(dl_guard);
    } else {
        _download_guard = None;
        remote_manifest_bytes = None;
        let src_str = opts
            .source
            .as_deref()
            .expect("local install must have source");
        resolved_local_source = make_absolute(Path::new(src_str))?;
    }

    if !resolved_local_source.exists() {
        return Err(format!(
            "install source '{}' does not exist",
            resolved_local_source.display()
        ));
    }

    let _extract_guard: Option<TempDirGuard>;
    let pkg_dir = if resolved_local_source.is_file() {
        let extract_parent = env::temp_dir();
        let guard = TempDirGuard::create_in(&extract_parent, "rustauto-up-extract")?;
        let extract_root = guard.path().to_path_buf();
        extract_tar_archive(&resolved_local_source, &extract_root)?;
        let root = locate_extracted_package_root(&extract_root)?;
        _extract_guard = Some(guard);
        root
    } else if resolved_local_source.is_dir() {
        _extract_guard = None;
        resolved_local_source
    } else {
        return Err(format!(
            "install source '{}' is neither a file nor a directory",
            resolved_local_source.display()
        ));
    };

    // 1. Verify Ed25519 signature of MANIFEST.sha256 BEFORE checking file hashes or modifying destination.
    let archive_manifest = pkg_dir.join("MANIFEST.sha256");
    if !archive_manifest.is_file() {
        return Err(format!(
            "MANIFEST.sha256 not found in '{}'; refusing unverified install",
            pkg_dir.display()
        ));
    }
    let verified_key_id =
        verify_manifest_signature_in_dir(&pkg_dir, &trusted_keys, opts.allow_unsigned)?;

    if let Some(expected_remote_manifest) = remote_manifest_bytes {
        let actual_archive_manifest = fs::read(&archive_manifest)
            .map_err(|e| format!("failed to read '{}': {e}", archive_manifest.display()))?;
        if actual_archive_manifest != expected_remote_manifest {
            return Err(
                "archive MANIFEST.sha256 does not match the signed remote MANIFEST.sha256 downloaded from mirror; refusing install".to_string()
            );
        }
    }

    // 2. Verify full archive MANIFEST.sha256 checksums before modifying any destination state.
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
    if find_executable_in_bin(&prebuilt_dir.join("bin"), "rustc").is_none() {
        return Err(format!(
            "prebuilt rustc not found or not executable in '{}'",
            prebuilt_dir.join("bin").display()
        ));
    }

    // 3. Determine toolchain version.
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

    // 4. Stage into a sibling directory on the same filesystem for atomic swap.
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

    // Preserve the signed archive manifest and detached signature so `rustauto-up verify`
    // cryptographically verifies the installed toolchain without re-signing.
    let archive_sig = pkg_dir.join("MANIFEST.sha256.sig");
    if archive_sig.is_file() {
        fs::copy(&archive_manifest, stage_dir.join("MANIFEST.archive.sha256")).map_err(|e| {
            format!("failed to preserve signed archive manifest in staging dir: {e}")
        })?;
        fs::copy(&archive_sig, stage_dir.join("MANIFEST.archive.sha256.sig"))
            .map_err(|e| format!("failed to preserve detached signature in staging dir: {e}"))?;
    }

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

    // 5. Atomic directory swap.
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

    let sig_banner = match verified_key_id {
        Some(kid) => format!(" (Ed25519 signature verified via '{kid}')"),
        None => " (unsigned local dev build)".to_string(),
    };
    let mut out = format!(
        "[rustauto-up] Installed RustAuto {version} to {}{sig_banner}\n",
        target_dir.display()
    );

    // 6. Persist rustauto-up into ${RUSTAUTO_HOME}/bin/rustauto-up for managed installs.
    if managed {
        if let Some(staged_up) = find_executable_in_bin(&target_dir.join("bin"), "rustauto-up") {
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
    cmd_archive_with_signing(home, version, output_path, None)
}

/// Export an installed RustAuto toolchain into a verifiable offline `.tar.gz` bundle,
/// optionally signing `MANIFEST.sha256` with an Ed25519 private key.
pub fn cmd_archive_with_signing(
    home: &RustAutoHome,
    version: Option<&str>,
    output_path: &Path,
    signing_key: Option<&Path>,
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

    let manifest_path = pkg_dir.join("MANIFEST.sha256");
    let manifest_entries = generate_manifest_file(&pkg_dir, &manifest_path)?;

    if let Some(key_path) = signing_key {
        let sig_path = pkg_dir.join("MANIFEST.sha256.sig");
        cmd_sign(key_path, &manifest_path, &sig_path, None)?;
    }

    let epoch: u64 = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .or_else(|| read_metadata_epoch(&pkg_dir.join("BUILD_METADATA.txt")))
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1_700_000_000);

    let out_file_name = output_abs
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive.tar.gz");
    let tmp_archive = output_parent.join(format!(".{out_file_name}.tmp.{}", next_temp_suffix()));

    let pack_res = create_deterministic_tar_gz(stage_guard.path(), &pkg_name, epoch, &tmp_archive);
    if let Err(err) = pack_res {
        let _ = fs::remove_file(&tmp_archive);
        return Err(err);
    }

    replace_file_atomic(&tmp_archive, &output_abs)?;

    let signed_note = if signing_key.is_some() {
        ", Ed25519 signed"
    } else {
        ""
    };
    Ok(format!(
        "[rustauto-up] Exported offline archive for RustAuto {resolved_ver} -> {} ({manifest_entries} file(s) hashed{signed_note})\n",
        output_abs.display()
    ))
}

/// Authentication subcommand actions for `rustauto-up auth`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthAction {
    Login { mirror_url: String, token: String },
    Status { mirror_url: Option<String> },
    Logout { mirror_url: Option<String> },
}

/// Manage authenticated HTTPS mirror credentials under `${RUSTAUTO_HOME}/credentials.toml`.
///
/// Never writes credentials into `rustauto.toml` and never prints tokens to stdout/stderr.
pub fn cmd_auth(home: &RustAutoHome, action: &AuthAction) -> Result<String, String> {
    match action {
        AuthAction::Login { mirror_url, token } => {
            let origin = save_mirror_token(home, mirror_url, token)?;
            Ok(format!(
                "[rustauto-up] Stored credentials for mirror '{origin}' in {}\n",
                home.root.join("credentials.toml").display()
            ))
        }
        AuthAction::Status { mirror_url } => {
            let env_active = env::var(ENV_MIRROR_TOKEN)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .is_some()
                || env::var(ENV_AUTH_TOKEN)
                    .ok()
                    .filter(|v| !v.trim().is_empty())
                    .is_some();
            let origins = list_configured_mirror_origins(home)?;
            let mut out = String::new();
            if env_active {
                out.push_str(
                    "[rustauto-up] Environment mirror token is active (RUSTAUTO_MIRROR_TOKEN / RUSTAUTO_AUTH_TOKEN)\n",
                );
            }
            if let Some(url) = mirror_url {
                let origin = normalize_mirror_origin(url)?;
                let has_stored = origins.iter().any(|o| o == &origin);
                if has_stored {
                    out.push_str(&format!(
                        "[rustauto-up] Mirror '{origin}': authenticated (credentials stored)\n"
                    ));
                } else if env_active {
                    out.push_str(&format!(
                        "[rustauto-up] Mirror '{origin}': authenticated via environment token\n"
                    ));
                } else {
                    out.push_str(&format!(
                        "[rustauto-up] Mirror '{origin}': not authenticated\n"
                    ));
                }
            } else if origins.is_empty() {
                out.push_str("[rustauto-up] No mirror credentials stored.\n");
            } else {
                out.push_str("[rustauto-up] Stored mirror credentials:\n");
                for origin in origins {
                    out.push_str(&format!("  - {origin} (authenticated)\n"));
                }
            }
            Ok(out)
        }
        AuthAction::Logout { mirror_url } => {
            let removed = remove_mirror_token(home, mirror_url.as_deref())?;
            if let Some(url) = mirror_url {
                let origin = normalize_mirror_origin(url)?;
                if removed > 0 {
                    Ok(format!(
                        "[rustauto-up] Removed stored credentials for '{origin}'\n"
                    ))
                } else {
                    Ok(format!(
                        "[rustauto-up] No stored credentials found for '{origin}'\n"
                    ))
                }
            } else {
                Ok(format!(
                    "[rustauto-up] Removed stored credentials for {removed} mirror(s)\n"
                ))
            }
        }
    }
}

/// Deterministically sign `input_path` with an Ed25519 private key and write the detached
/// signature to `output_path` (raw 64 bytes by default, or `ed25519:<key_id>:<hex>` if `key_id` is set).
pub fn cmd_sign(
    key_path: &Path,
    input_path: &Path,
    output_path: &Path,
    key_id: Option<&str>,
) -> Result<String, String> {
    let key_raw = fs::read(key_path)
        .map_err(|e| format!("failed to read signing key '{}': {e}", key_path.display()))?;
    let seed = parse_private_key_seed(&key_raw)?;
    let message = fs::read(input_path)
        .map_err(|e| format!("failed to read input file '{}': {e}", input_path.display()))?;
    let sig = ed25519_sign(&seed, &message);

    if let Some(kid) = key_id {
        let formatted = format!("ed25519:{kid}:{}\n", encode_hex(&sig));
        atomic_write_bytes(output_path, formatted.as_bytes())?;
    } else {
        atomic_write_bytes(output_path, &sig)?;
    }

    Ok(format!(
        "[rustauto-up] Signed '{}' -> '{}'\n",
        input_path.display(),
        output_path.display()
    ))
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

    #[test]
    fn resolves_home_across_unix_and_windows_env_vars() {
        let h_explicit = RustAutoHome::resolve_with_env(None, |k| match k {
            "RUSTAUTO_HOME" => Some(OsString::from("/custom/rustauto")),
            "HOME" => Some(OsString::from("/home/user")),
            "LOCALAPPDATA" => Some(OsString::from("C:\\Users\\user\\AppData\\Local")),
            "USERPROFILE" => Some(OsString::from("C:\\Users\\user")),
            _ => None,
        })
        .unwrap();
        assert_eq!(h_explicit.root, PathBuf::from("/custom/rustauto"));

        let h_home = RustAutoHome::resolve_with_env(None, |k| match k {
            "HOME" => Some(OsString::from("/home/user")),
            "LOCALAPPDATA" => Some(OsString::from("C:\\Users\\user\\AppData\\Local")),
            "USERPROFILE" => Some(OsString::from("C:\\Users\\user")),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            h_home.root,
            PathBuf::from("/home/user").join(".local").join("rustauto")
        );

        let h_localappdata = RustAutoHome::resolve_with_env(None, |k| match k {
            "LOCALAPPDATA" => Some(OsString::from("/win/localappdata")),
            "USERPROFILE" => Some(OsString::from("/win/userprofile")),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            h_localappdata.root,
            PathBuf::from("/win/localappdata").join("rustauto")
        );

        let h_userprofile = RustAutoHome::resolve_with_env(None, |k| match k {
            "USERPROFILE" => Some(OsString::from("/win/userprofile")),
            _ => None,
        })
        .unwrap();
        assert_eq!(
            h_userprofile.root,
            PathBuf::from("/win/userprofile")
                .join(".local")
                .join("rustauto")
        );

        assert!(RustAutoHome::resolve_with_env(None, |_| None).is_err());
    }

    #[test]
    fn parses_extended_rustauto_toml_mirror_and_trust_fields() {
        let p = Path::new("rustauto.toml");
        let content = r#"
[toolchain]
version = "0.4.0"

[mirror]
url = "https://mirror.corp.example/rustauto"
ca_cert = "/etc/ssl/certs/corp-ca.pem"
public_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"

[trust]
public_keys = [
  "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "/etc/rustauto/release.pub",
]
"#;
        let parsed = parse_rustauto_manifest_full(content, p).unwrap();
        assert_eq!(parsed.version.as_deref(), Some("0.4.0"));
        assert_eq!(
            parsed.mirror_url.as_deref(),
            Some("https://mirror.corp.example/rustauto")
        );
        assert_eq!(
            parsed.ca_cert.as_deref(),
            Some(Path::new("/etc/ssl/certs/corp-ca.pem"))
        );
        assert_eq!(parsed.public_keys.len(), 3);
        assert_eq!(
            parsed.public_keys[0],
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        );
        assert_eq!(parsed.public_keys[2], "/etc/rustauto/release.pub");
    }

    #[test]
    fn supports_windows_style_pointer_file_for_active_toolchain() {
        let base = TempDirGuard::create_in(&env::temp_dir(), "rustauto-up-ptr-test").unwrap();
        let home = RustAutoHome {
            root: base.path().to_path_buf(),
        };
        let tc = home.toolchain_dir("0.4.0");
        fs::create_dir_all(tc.join("bin")).unwrap();
        let fake_rustc = tc.join("bin").join("rustc");
        fs::write(&fake_rustc, "stub").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&fake_rustc, fs::Permissions::from_mode(0o755)).unwrap();
        }

        // Simulate the Windows fallback pointer file at `${RUSTAUTO_HOME}/current`.
        fs::write(home.current_link(), "toolchains/0.4.0\n").unwrap();

        assert_eq!(home.active_version().as_deref(), Some("0.4.0"));
        assert_eq!(home.resolve_active_toolchain_dir().unwrap(), tc);
        let listed = cmd_list(&home).unwrap();
        assert!(listed.contains("* 0.4.0 (active)"));

        let (tc_root, resolved_tool) =
            resolve_tool_path(&home, base.path(), None, "rustc").unwrap();
        assert_eq!(tc_root, tc);
        assert_eq!(resolved_tool, fake_rustc);

        remove_current_pointer(&home.current_link());
        assert_eq!(home.active_version(), None);
    }
}
