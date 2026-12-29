use crate::self_test::{is_executable_file, verify_manifest_file};
use crate::sha256::sha256_file_nofollow;
use crate::temp_fs::PrivateTempDir;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;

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

const MAX_SYMLINK_HOPS: usize = 40;

#[derive(Clone)]
enum RelComponent {
    Parent,
    Normal(OsString),
}

fn push_link_target_components(
    queue: &mut VecDeque<RelComponent>,
    link_path: &Path,
    link_target: &Path,
    root: &Path,
) -> Result<(), String> {
    if link_target.as_os_str().is_empty() {
        return Err(format!(
            "refusing empty symlink target at '{}'",
            link_path.display()
        ));
    }
    let mut parsed = Vec::new();
    for comp in link_target.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "refusing absolute symlink '{}' -> '{}' (must stay within '{}')",
                    link_path.display(),
                    link_target.display(),
                    root.display()
                ));
            }
            Component::CurDir => {}
            Component::ParentDir => parsed.push(RelComponent::Parent),
            Component::Normal(seg) => parsed.push(RelComponent::Normal(seg.to_os_string())),
        }
    }
    for comp in parsed.into_iter().rev() {
        queue.push_front(comp);
    }
    Ok(())
}

/// Verify that a symlink at `link_path` pointing to `link_target` stays lexically
/// and transitively within `root` without requiring the final target to exist.
fn validate_symlink_target_within_root(
    root: &Path,
    link_path: &Path,
    link_target: &Path,
) -> Result<(), String> {
    let rel_link = link_path.strip_prefix(root).map_err(|_| {
        format!(
            "symlink '{}' is outside expected root '{}'",
            link_path.display(),
            root.display()
        )
    })?;
    let mut stack: Vec<OsString> = Vec::new();
    if let Some(parent) = rel_link.parent() {
        for comp in parent.components() {
            if let Component::Normal(seg) = comp {
                stack.push(seg.to_os_string());
            }
        }
    }

    let mut queue = VecDeque::new();
    push_link_target_components(&mut queue, link_path, link_target, root)?;

    let mut hops = 0usize;
    while let Some(comp) = queue.pop_front() {
        match comp {
            RelComponent::Parent => {
                if stack.pop().is_none() {
                    return Err(format!(
                        "refusing symlink '{}' -> '{}' that escapes root '{}'",
                        link_path.display(),
                        link_target.display(),
                        root.display()
                    ));
                }
            }
            RelComponent::Normal(seg) => {
                stack.push(seg);
                let mut candidate = root.to_path_buf();
                for part in &stack {
                    candidate.push(part);
                }
                if let Ok(meta) = fs::symlink_metadata(&candidate)
                    && meta.file_type().is_symlink()
                {
                    hops += 1;
                    if hops > MAX_SYMLINK_HOPS {
                        return Err(format!(
                            "refusing symlink '{}' -> '{}': too many symlink levels (possible loop)",
                            link_path.display(),
                            link_target.display()
                        ));
                    }
                    let next_target = fs::read_link(&candidate).map_err(|e| {
                        format!("failed to read symlink '{}': {e}", candidate.display())
                    })?;
                    stack.pop();
                    push_link_target_components(&mut queue, &candidate, &next_target, root)?;
                }
            }
        }
    }
    Ok(())
}

/// Recursively walk `root` without following directory symlinks and verify that every
/// symlink stays contained within `root`.
fn validate_tree_symlinks(root: &Path) -> Result<(), String> {
    validate_tree_symlinks_inner(root, root)
}

fn validate_tree_symlinks_inner(root: &Path, dir: &Path) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read '{}': {e}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", dir.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("failed to stat '{}': {e}", path.display()))?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            let link_target = fs::read_link(&path)
                .map_err(|e| format!("failed to read symlink '{}': {e}", path.display()))?;
            validate_symlink_target_within_root(root, &path, &link_target)?;
        } else if ft.is_dir() {
            validate_tree_symlinks_inner(root, &path)?;
        }
    }
    Ok(())
}

fn copy_tree_preserving(
    src: &Path,
    dst: &Path,
    skip_root_manifest: bool,
    is_root: bool,
) -> Result<(), String> {
    copy_or_link_tree_inner(src, src, dst, dst, is_root && skip_root_manifest, false)
}

fn stage_tree_for_archive(src: &Path, dst: &Path) -> Result<(), String> {
    copy_or_link_tree_inner(src, src, dst, dst, true, true)
}

fn copy_or_link_tree_inner(
    src_root: &Path,
    src: &Path,
    dst_root: &Path,
    dst: &Path,
    skip_manifest: bool,
    prefer_hardlink: bool,
) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("failed to create directory '{}': {e}", dst.display()))?;
    let entries =
        fs::read_dir(src).map_err(|e| format!("failed to read '{}': {e}", src.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| format!("failed to read entry in '{}': {e}", src.display()))?;
        let name = entry.file_name();
        if skip_manifest && name == "MANIFEST.sha256" {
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
                validate_symlink_target_within_root(src_root, &src_path, &link_target)?;
                validate_symlink_target_within_root(dst_root, &dst_path, &link_target)?;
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
            copy_or_link_tree_inner(
                src_root,
                &src_path,
                dst_root,
                &dst_path,
                false,
                prefer_hardlink,
            )?;
            let _ = fs::set_permissions(&dst_path, meta.permissions());
        } else if ft.is_file() {
            if prefer_hardlink && fs::hard_link(&src_path, &dst_path).is_ok() {
                continue;
            }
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

trait RustupClient {
    fn is_available(&self) -> bool;
    fn has_toolchain(&self, name: &str) -> bool;
    fn link_toolchain(&self, name: &str, target_dir: &Path) -> Result<(), String>;
    fn unlink_toolchain(&self, name: &str) -> Result<(), String>;
}

struct SystemRustup;

impl RustupClient for SystemRustup {
    fn is_available(&self) -> bool {
        rustup_available()
    }

    fn has_toolchain(&self, name: &str) -> bool {
        rustup_has_toolchain(name)
    }

    fn link_toolchain(&self, name: &str, target_dir: &Path) -> Result<(), String> {
        rustup_link_toolchain(name, target_dir)
    }

    fn unlink_toolchain(&self, name: &str) -> Result<(), String> {
        rustup_unlink_toolchain(name)
    }
}

fn update_rustup_links(
    ver: &str,
    target_dir: &Path,
    explicit_link: Option<&str>,
    rustup: &impl RustupClient,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    if let Some(link_name) = explicit_link {
        if !rustup.is_available() {
            return Err(format!(
                "rustup not found on PATH; cannot link '{link_name}'"
            ));
        }
        if !ver.is_empty() && link_name == "rustauto" {
            let versioned = format!("rustauto-{ver}");
            rustup.link_toolchain(&versioned, target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain '{versioned}' -> {}",
                target_dir.display()
            ));
            rustup.link_toolchain("rustauto", target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain 'rustauto' -> {}",
                target_dir.display()
            ));
        } else {
            rustup.link_toolchain(link_name, target_dir)?;
            notes.push(format!(
                "[rustauto-up] Linked rustup toolchain '{link_name}' -> {}",
                target_dir.display()
            ));
        }
    } else if rustup.has_toolchain("rustauto") {
        rustup.link_toolchain("rustauto", target_dir)?;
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
    cmd_activate_with(home, version, explicit_link, &SystemRustup)
}

fn restore_activation_state(
    home: &RustAutoHome,
    prev_current_target: Option<&Path>,
    prev_file_bytes: Option<&[u8]>,
) {
    let current_link = home.current_link();
    if let Some(old_target) = prev_current_target {
        let _ = atomic_symlink(old_target, &current_link);
    } else {
        let _ = fs::remove_file(&current_link);
    }

    let prev_file = home.previous_file();
    if let Some(bytes) = prev_file_bytes {
        let _ = atomic_write_bytes(&prev_file, bytes);
    } else {
        let _ = fs::remove_file(&prev_file);
    }
}

fn cmd_activate_with(
    home: &RustAutoHome,
    version: &str,
    explicit_link: Option<&str>,
    rustup: &impl RustupClient,
) -> Result<String, String> {
    validate_version(version)?;
    let target_dir = home.toolchain_dir(version);
    if !target_dir.is_dir() {
        return Err(format!(
            "RustAuto version '{version}' is not installed at {}",
            target_dir.display()
        ));
    }

    if let Some(link_name) = explicit_link
        && !rustup.is_available()
    {
        return Err(format!(
            "rustup not found on PATH; cannot link '{link_name}'"
        ));
    }

    let prev_current_target = fs::read_link(home.current_link()).ok();
    let prev_file_bytes = fs::read(home.previous_file()).ok();

    if let Some(old_ver) = home.active_version()
        && old_ver != version
    {
        atomic_write_bytes(&home.previous_file(), format!("{old_ver}\n").as_bytes())?;
    }

    let rel_target = Path::new("toolchains").join(version);
    if let Err(err) = atomic_symlink(&rel_target, &home.current_link()) {
        restore_activation_state(
            home,
            prev_current_target.as_deref(),
            prev_file_bytes.as_deref(),
        );
        return Err(err);
    }

    let rustup_notes = match update_rustup_links(version, &target_dir, explicit_link, rustup) {
        Ok(notes) => notes,
        Err(err) => {
            restore_activation_state(
                home,
                prev_current_target.as_deref(),
                prev_file_bytes.as_deref(),
            );
            return Err(err);
        }
    };

    let mut lines = vec![format!(
        "[rustauto-up] Active RustAuto toolchain: {version} ({} -> {})",
        home.current_link().display(),
        rel_target.display()
    )];
    lines.extend(rustup_notes);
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
    if version.is_some() && prefix.is_some() {
        return Err(
            "cannot specify both <version> and --prefix/--toolchain-dir for 'verify'".to_string(),
        );
    }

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
    cmd_uninstall_with(home, version, &SystemRustup)
}

fn cmd_uninstall_with(
    home: &RustAutoHome,
    version: &str,
    rustup: &impl RustupClient,
) -> Result<String, String> {
    validate_version(version)?;
    let target_dir = home.toolchain_dir(version);
    if !target_dir.is_dir() {
        return Err(format!(
            "RustAuto version '{version}' is not installed at {}",
            target_dir.display()
        ));
    }

    let is_active = home.active_version().as_deref() == Some(version);
    let mut lines = Vec::new();
    let mut unlinked_rustauto = false;

    if is_active && rustup.has_toolchain("rustauto") {
        rustup.unlink_toolchain("rustauto")?;
        unlinked_rustauto = true;
        lines.push("[rustauto-up] Unlinked rustup toolchain 'rustauto'".to_string());
    }

    let versioned_name = format!("rustauto-{version}");
    if rustup.has_toolchain(&versioned_name) {
        if let Err(err) = rustup.unlink_toolchain(&versioned_name) {
            if unlinked_rustauto {
                let _ = rustup.link_toolchain("rustauto", &target_dir);
            }
            return Err(err);
        }
        lines.push(format!(
            "[rustauto-up] Unlinked rustup toolchain '{versioned_name}'"
        ));
    }

    if is_active {
        let _ = fs::remove_file(home.current_link());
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

    Ok(format!("{}\n", lines.join("\n")))
}

/// Source that determined the selected toolchain version for `which` / `run`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinSource {
    CliFlag(String),
    RustAutoManifest {
        path: PathBuf,
        version: Option<String>,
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

/// Parse a `rustauto.toml` manifest file and return the pinned version string,
/// or `Ok(None)` when `channel = "rustauto"` selects the active `current` symlink.
///
/// Supported forms:
/// - `[toolchain]` table with `version = "0.4.0"`, `channel = "rustauto-0.4.0"`, or `channel = "rustauto"`
/// - Top-level `version = "0.4.0"`, `toolchain = "0.4.0"`, or `channel = "rustauto"`
pub fn parse_rustauto_manifest(content: &str, path: &Path) -> Result<Option<String>, String> {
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
        let normalized = normalize_toolchain_version(&ver)
            .map_err(|e| format!("invalid toolchain version in '{}': {e}", path.display()))?;
        return Ok(Some(normalized));
    }
    if let Some(chan) = found_channel {
        if chan.trim() == "rustauto" {
            return Ok(None);
        }
        let normalized = normalize_toolchain_version(&chan)
            .map_err(|e| format!("invalid toolchain channel in '{}': {e}", path.display()))?;
        return Ok(Some(normalized));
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
        PinSource::RustAutoManifest {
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
        PinSource::RustAutoManifest { version: None, .. }
        | PinSource::RustToolchainManifest { version: None, .. }
        | PinSource::ActiveCurrent => {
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
    cmd_install_with(home, opts, &SystemRustup)
}

fn rollback_installed_target(target_dir: &Path, backup_dir: Option<&Path>) {
    let _ = fs::remove_dir_all(target_dir);
    if let Some(backup) = backup_dir {
        let _ = fs::rename(backup, target_dir);
    }
}

fn is_cross_device_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::CrossesDevices
}

fn set_prefix_dir_mode(dir: &Path, make_world_readable: bool) -> Result<(), String> {
    #[cfg(unix)]
    if make_world_readable {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).map_err(|e| {
            format!(
                "failed to set permissions on staged directory '{}': {e}",
                dir.display()
            )
        })?;
    }
    #[cfg(not(unix))]
    let _ = (dir, make_world_readable);
    Ok(())
}

fn move_staged_into_target(
    staged_dir: &Path,
    target_dir: &Path,
    parent_dir: &Path,
    stage_guard: &mut Option<PrivateTempDir>,
    make_world_readable: bool,
) -> Result<(), String> {
    set_prefix_dir_mode(staged_dir, make_world_readable)?;
    match fs::rename(staged_dir, target_dir) {
        Ok(()) => {
            if let Some(guard) = stage_guard.take() {
                let _ = guard.into_path();
            }
            Ok(())
        }
        Err(err) if is_cross_device_error(&err) => {
            fs::create_dir_all(parent_dir).map_err(|e| {
                format!("failed to create directory '{}': {e}", parent_dir.display())
            })?;
            let fallback_guard = PrivateTempDir::new_in(parent_dir, ".rustauto-stage")?;
            copy_tree_preserving(staged_dir, fallback_guard.path(), false, true)?;
            set_prefix_dir_mode(fallback_guard.path(), make_world_readable)?;
            fs::rename(fallback_guard.path(), target_dir).map_err(|rename_err| {
                format!(
                    "failed to move staged toolchain into '{}': {rename_err}",
                    target_dir.display()
                )
            })?;
            let _ = fallback_guard.into_path();
            Ok(())
        }
        Err(err) => Err(format!(
            "failed to move staged toolchain into '{}': {err}",
            target_dir.display()
        )),
    }
}

fn cmd_install_with(
    home: &RustAutoHome,
    opts: &InstallOptions,
    rustup: &impl RustupClient,
) -> Result<String, String> {
    if let Some(link_name) = &opts.link_name
        && !rustup.is_available()
    {
        return Err(format!(
            "rustup not found on PATH; cannot link '{link_name}'"
        ));
    }

    let source_abs = make_absolute(&opts.source)?;
    if !source_abs.exists() {
        return Err(format!(
            "install source '{}' does not exist",
            source_abs.display()
        ));
    }

    let managed = opts.prefix_override.is_none();
    let prefix_target_dir = match &opts.prefix_override {
        Some(p) => Some(make_absolute(p)?),
        None => None,
    };
    let parent_dir = match &prefix_target_dir {
        Some(target) => target
            .parent()
            .ok_or_else(|| format!("invalid target directory '{}'", target.display()))?
            .to_path_buf(),
        None => home.toolchains_dir(),
    };

    let _extract_guard: Option<PrivateTempDir>;
    let from_tarball: bool;
    let pkg_dir = if source_abs.is_file() {
        fs::create_dir_all(&parent_dir)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent_dir.display()))?;
        let guard = PrivateTempDir::new_in(&parent_dir, ".rustauto-extract")?;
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
        validate_tree_symlinks(&extract_root)?;
        let root = locate_extracted_package_root(&extract_root)?;
        _extract_guard = Some(guard);
        from_tarball = true;
        root
    } else if source_abs.is_dir() {
        _extract_guard = None;
        from_tarball = false;
        source_abs
    } else {
        return Err(format!(
            "install source '{}' is neither a file nor a directory",
            source_abs.display()
        ));
    };

    // Audit all symlinks in the package root before manifest verification or staging.
    validate_tree_symlinks(&pkg_dir)?;

    // 1. Check archive MANIFEST.sha256 exists (reject symlinks).
    // For tarballs (already extracted into a private 0o700 dir on the target FS),
    // verify once in place; for local directories, copy into private 0o700 stage_dir
    // first and verify once there to eliminate TOCTOU while keeping single-pass hashing.
    let archive_manifest = pkg_dir.join("MANIFEST.sha256");
    match fs::symlink_metadata(&archive_manifest) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "refusing symlinked manifest '{}'",
                archive_manifest.display()
            ));
        }
        Ok(meta) if meta.file_type().is_file() => {}
        _ => {
            return Err(format!(
                "MANIFEST.sha256 not found in '{}'; refusing unverified install",
                pkg_dir.display()
            ));
        }
    }
    if from_tarball {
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
    }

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

    let target_dir = match prefix_target_dir {
        Some(p) => p,
        None => home.toolchain_dir(&version),
    };

    // 3. Stage on the same filesystem for atomic swap (reusing extracted tarball dir in place).
    // Always validate symlinks relative to prebuilt_dir itself so renaming prebuilt_dir
    // directly into target_dir cannot let e.g. toolchain/escape -> ../BUILD_METADATA.txt escape.
    validate_tree_symlinks(&prebuilt_dir)?;
    let (mut stage_guard, stage_dir) = if from_tarball {
        (None, prebuilt_dir)
    } else {
        fs::create_dir_all(&parent_dir)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent_dir.display()))?;
        let guard = PrivateTempDir::new_in(&parent_dir, ".rustauto-stage")?;
        let dir = guard.path().to_path_buf();
        copy_tree_preserving(&prebuilt_dir, &dir, false, true)?;
        (Some(guard), dir)
    };

    // Ensure BUILD_METADATA.txt and SBOM.spdx.json are preserved in the installed toolchain.
    for meta_file in ["BUILD_METADATA.txt", "SBOM.spdx.json"] {
        let src_meta = pkg_dir.join(meta_file);
        let dst_meta = stage_dir.join(meta_file);
        let dst_present = match fs::symlink_metadata(&dst_meta) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "refusing symlink at '{}' for metadata file '{meta_file}'",
                    dst_meta.display()
                ));
            }
            Ok(meta) if meta.file_type().is_file() => true,
            Ok(_) => {
                return Err(format!(
                    "expected regular file at '{}' for metadata file '{meta_file}'",
                    dst_meta.display()
                ));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => false,
            Err(err) => {
                return Err(format!("failed to stat '{}': {err}", dst_meta.display()));
            }
        };
        if dst_present {
            continue;
        }
        match fs::symlink_metadata(&src_meta) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "refusing symlink at '{}' for metadata file '{meta_file}'",
                    src_meta.display()
                ));
            }
            Ok(meta) if meta.file_type().is_file() => {
                atomic_copy_file(&src_meta, &dst_meta)?;
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!("failed to stat '{}': {err}", src_meta.display()));
            }
        }
    }

    let stage_manifest_content = extract_toolchain_manifest_entries(&archive_manifest)?;
    let stage_manifest = stage_dir.join("MANIFEST.sha256");
    atomic_write_bytes(&stage_manifest, stage_manifest_content.as_bytes())?;

    if !from_tarball {
        // Verify root-level metadata entries against the staged copies if listed in MANIFEST.sha256.
        let raw_manifest = fs::read_to_string(&archive_manifest)
            .map_err(|e| format!("failed to read '{}': {e}", archive_manifest.display()))?;
        let mut root_meta_lines = String::new();
        for line in raw_manifest.lines() {
            let trimmed = line.trim_end();
            if let Some((_digest, rest)) = trimmed.split_once("  ")
                && (rest == "./BUILD_METADATA.txt" || rest == "./SBOM.spdx.json")
            {
                root_meta_lines.push_str(trimmed);
                root_meta_lines.push('\n');
            }
        }
        let verify_result = verify_manifest_file(&stage_dir, &stage_manifest);
        if let Err(errors) = verify_result {
            let mut msg = format!(
                "Checksum verification failed against '{}'; target toolchain was not modified:\n",
                archive_manifest.display()
            );
            for err in errors.iter().take(20) {
                msg.push_str(&format!("  - {err}\n"));
            }
            return Err(msg.trim_end().to_string());
        }
        if !root_meta_lines.is_empty() {
            let meta_tmp_guard = PrivateTempDir::new_in(&parent_dir, ".rustauto-meta-chk")?;
            let meta_tmp = meta_tmp_guard.path().join("MANIFEST.sha256");
            fs::write(&meta_tmp, root_meta_lines.as_bytes())
                .map_err(|e| format!("failed to write metadata manifest check: {e}"))?;
            verify_manifest_file(&stage_dir, &meta_tmp).map_err(|errors| {
                let mut msg = format!(
                    "Metadata checksum verification failed against '{}'; target toolchain was not modified:\n",
                    archive_manifest.display()
                );
                for err in errors.iter().take(20) {
                    msg.push_str(&format!("  - {err}\n"));
                }
                msg.trim_end().to_string()
            })?;
        }
    }

    // 4. Atomic directory swap (keep prior backup alive until activation/linking succeeds).
    let mut backup_guard: Option<PrivateTempDir> = None;
    let mut backup_dir: Option<PathBuf> = None;
    if target_dir.exists() || fs::symlink_metadata(&target_dir).is_ok() {
        fs::create_dir_all(&parent_dir)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent_dir.display()))?;
        let guard = PrivateTempDir::new_in(&parent_dir, ".rustauto-old")?;
        let prev_backup = guard.path().join("prev");
        fs::rename(&target_dir, &prev_backup)
            .map_err(|e| format!("failed to back up existing '{}': {e}", target_dir.display()))?;
        if let Err(err) = move_staged_into_target(
            &stage_dir,
            &target_dir,
            &parent_dir,
            &mut stage_guard,
            !managed,
        ) {
            let _ = fs::rename(&prev_backup, &target_dir);
            return Err(format!("{err} (restored previous installation)"));
        }
        backup_dir = Some(prev_backup);
        backup_guard = Some(guard);
    } else {
        move_staged_into_target(
            &stage_dir,
            &target_dir,
            &parent_dir,
            &mut stage_guard,
            !managed,
        )?;
    }

    let mut out = format!(
        "[rustauto-up] Installed RustAuto {version} to {}\n",
        target_dir.display()
    );

    // 5. Activate/link first (rolling back target_dir on failure), then persist rustauto-up.
    if managed {
        let act_out = match cmd_activate_with(home, &version, opts.link_name.as_deref(), rustup) {
            Ok(o) => o,
            Err(err) => {
                rollback_installed_target(&target_dir, backup_dir.as_deref());
                return Err(err);
            }
        };
        let staged_up = target_dir.join("bin").join("rustauto-up");
        if is_executable_file(&staged_up) {
            atomic_copy_file(&staged_up, &home.manager_bin())?;
            out.push_str(&format!(
                "[rustauto-up] Installed persistent manager binary to {}\n",
                home.manager_bin().display()
            ));
        }
        out.push_str(&act_out);
    } else if let Some(link_name) = &opts.link_name {
        if let Err(err) = rustup.link_toolchain(link_name, &target_dir) {
            rollback_installed_target(&target_dir, backup_dir.as_deref());
            return Err(err);
        }
        out.push_str(&format!(
            "[rustauto-up] Linked rustup toolchain '{link_name}' -> {}\n",
            target_dir.display()
        ));
    }

    drop(backup_guard);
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

    let verified_digests = load_verified_manifest_digests(&source_manifest)?;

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

    let archive_parent = env::temp_dir();
    let stage_guard = source_dir
        .parent()
        .and_then(|parent| PrivateTempDir::new_in(parent, ".rustauto-archive").ok())
        .map(Ok)
        .unwrap_or_else(|| {
            fs::create_dir_all(&archive_parent).map_err(|e| {
                format!(
                    "failed to create directory '{}': {e}",
                    archive_parent.display()
                )
            })?;
            PrivateTempDir::new_in(&archive_parent, "rustauto-up-archive")
        })?;
    let pkg_name = format!("rustauto-{resolved_ver}-offline");
    let pkg_dir = stage_guard.path().join(&pkg_name);
    let tc_dst = pkg_dir.join("toolchain");

    validate_tree_symlinks(&source_dir)?;
    stage_tree_for_archive(&source_dir, &tc_dst)?;

    // Preserve BUILD_METADATA.txt and SBOM.spdx.json at archive root (as well as in toolchain/).
    // Use fs::copy (not hard_link) so tar does not emit hardlink records between root and toolchain/.
    let src_meta = source_dir.join("BUILD_METADATA.txt");
    match fs::symlink_metadata(&src_meta) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "refusing to archive symlinked metadata file '{}'",
                src_meta.display()
            ));
        }
        Ok(meta) if meta.is_file() => {
            atomic_copy_file(&src_meta, &pkg_dir.join("BUILD_METADATA.txt")).map_err(|e| {
                format!("failed to copy BUILD_METADATA.txt into archive stage: {e}")
            })?;
        }
        Err(err) if err.kind() != io::ErrorKind::NotFound => {
            return Err(format!("failed to stat '{}': {err}", src_meta.display()));
        }
        Ok(_) | Err(_) => {
            let generated_meta =
                format!("Product: RustAuto Compiler Distribution\nVersion: {resolved_ver}\n");
            fs::write(pkg_dir.join("BUILD_METADATA.txt"), &generated_meta).map_err(|e| {
                format!("failed to write BUILD_METADATA.txt into archive stage: {e}")
            })?;
            fs::write(tc_dst.join("BUILD_METADATA.txt"), &generated_meta).map_err(|e| {
                format!("failed to write toolchain/BUILD_METADATA.txt into archive stage: {e}")
            })?;
        }
    }

    let src_sbom = source_dir.join("SBOM.spdx.json");
    match fs::symlink_metadata(&src_sbom) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(format!(
                "refusing to archive symlinked metadata file '{}'",
                src_sbom.display()
            ));
        }
        Ok(meta) if meta.is_file() => {
            atomic_copy_file(&src_sbom, &pkg_dir.join("SBOM.spdx.json"))
                .map_err(|e| format!("failed to copy SBOM.spdx.json into archive stage: {e}"))?;
        }
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!("failed to stat '{}': {err}", src_sbom.display()));
        }
    }

    let manifest_entries = generate_archive_manifest_file(
        &pkg_dir,
        &pkg_dir.join("MANIFEST.sha256"),
        &verified_digests,
    )?;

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

fn normalize_manifest_rel_path(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn load_verified_manifest_digests(manifest_path: &Path) -> Result<HashMap<String, String>, String> {
    let content = fs::read_to_string(manifest_path)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_path.display()))?;
    let mut digests = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.len() < 67 {
            continue;
        }
        let (digest, rest) = trimmed.split_at(64);
        if !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let Some(path_part) = rest.strip_prefix("  ").or_else(|| rest.strip_prefix(" *")) else {
            continue;
        };
        if let Some(norm) = normalize_manifest_rel_path(path_part) {
            digests.insert(norm, digest.to_ascii_lowercase());
        }
    }
    Ok(digests)
}

fn collect_regular_files_for_archive_manifest(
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
            collect_regular_files_for_archive_manifest(root, &path, out)?;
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

fn generate_archive_manifest_file(
    pkg_dir: &Path,
    out_manifest: &Path,
    verified_toolchain_digests: &HashMap<String, String>,
) -> Result<usize, String> {
    let mut rel_files: Vec<(String, PathBuf)> = Vec::new();
    collect_regular_files_for_archive_manifest(pkg_dir, pkg_dir, &mut rel_files)?;
    if rel_files.is_empty() {
        return Err(format!(
            "no regular files found to hash in '{}'",
            pkg_dir.display()
        ));
    }
    rel_files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let mut digests: Vec<Option<String>> = Vec::with_capacity(rel_files.len());
    let mut to_hash: Vec<(usize, &Path)> = Vec::new();

    for (idx, (rel, full)) in rel_files.iter().enumerate() {
        if let Some(tc_rel) = rel.strip_prefix("toolchain/")
            && let Some(digest) = verified_toolchain_digests.get(tc_rel)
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
                        .map(|h| h.join().expect("archive manifest worker panicked"))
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
        output.push_str(
            digest
                .as_deref()
                .expect("all archive manifest entries hashed"),
        );
        output.push_str("  ./");
        output.push_str(rel);
        output.push('\n');
    }

    atomic_write_bytes(out_manifest, output.as_bytes())?;
    Ok(rel_files.len())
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
    use crate::self_test::generate_manifest_file;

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
            Some("0.4.0".to_string())
        );
        assert_eq!(
            parse_rustauto_manifest("[toolchain]\nchannel = 'rustauto-0.3.0'\n", p).unwrap(),
            Some("0.3.0".to_string())
        );
        assert_eq!(
            parse_rustauto_manifest("[toolchain]\nchannel = \"rustauto\"\n", p).unwrap(),
            None
        );
        assert_eq!(
            parse_rustauto_manifest("channel = \"rustauto\"\n", p).unwrap(),
            None
        );
        assert_eq!(
            parse_rustauto_manifest("version = \"0.5.0-beta1\"\n", p).unwrap(),
            Some("0.5.0-beta1".to_string())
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
        let temp_parent = env::temp_dir();
        fs::create_dir_all(&temp_parent).unwrap();
        let base = PrivateTempDir::new_in(&temp_parent, "rustauto-up-pin-test").unwrap();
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
                path: ra_path.clone(),
                version: Some("0.4.0".to_string()),
            }
        );

        // channel = "rustauto" in rustauto.toml resolves to active symlink sentinel (None)
        fs::write(&ra_path, "[toolchain]\nchannel = \"rustauto\"\n").unwrap();
        assert_eq!(
            resolve_project_pin(&nested, None).unwrap(),
            PinSource::RustAutoManifest {
                path: ra_path,
                version: None,
            }
        );

        // CLI flag beats manifests
        assert_eq!(
            resolve_project_pin(&nested, Some("rustauto-0.5.0")).unwrap(),
            PinSource::CliFlag("0.5.0".to_string())
        );
    }

    #[test]
    fn channel_rustauto_resolves_identically_in_both_manifests() {
        let base = PrivateTempDir::new("rustauto-up-channel-alias").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let tc_040 = home.toolchain_dir("0.4.0");
        fs::create_dir_all(tc_040.join("bin")).unwrap();
        atomic_symlink(Path::new("toolchains/0.4.0"), &home.current_link()).unwrap();

        let proj_ra = base.path().join("proj-rustauto");
        fs::create_dir_all(&proj_ra).unwrap();
        fs::write(
            proj_ra.join("rustauto.toml"),
            "[toolchain]\nchannel = \"rustauto\"\n",
        )
        .unwrap();

        let proj_rt = base.path().join("proj-rust-toolchain");
        fs::create_dir_all(&proj_rt).unwrap();
        fs::write(
            proj_rt.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"rustauto\"\n",
        )
        .unwrap();

        let resolved_ra = resolve_toolchain_root_for_exec(&home, &proj_ra, None).unwrap();
        let resolved_rt = resolve_toolchain_root_for_exec(&home, &proj_rt, None).unwrap();
        let expected = fs::canonicalize(&tc_040).unwrap();
        assert_eq!(resolved_ra, expected);
        assert_eq!(resolved_rt, expected);
    }

    #[test]
    fn cmd_verify_rejects_simultaneous_version_and_prefix() {
        let base = PrivateTempDir::new("rustauto-up-verify-excl").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let err = cmd_verify(&home, Some("0.4.0"), Some(base.path())).unwrap_err();
        assert!(
            err.contains("cannot specify both"),
            "unexpected error: {err}"
        );
    }

    struct MockRustup {
        available: bool,
        existing: Vec<String>,
        fail_link: Option<String>,
        fail_unlink: Option<String>,
    }

    impl RustupClient for MockRustup {
        fn is_available(&self) -> bool {
            self.available
        }

        fn has_toolchain(&self, name: &str) -> bool {
            self.existing.iter().any(|item| item == name)
        }

        fn link_toolchain(&self, name: &str, _target_dir: &Path) -> Result<(), String> {
            if self.fail_link.as_deref() == Some(name) || self.fail_link.as_deref() == Some("*") {
                return Err(format!("mock rustup link failed for '{name}'"));
            }
            Ok(())
        }

        fn unlink_toolchain(&self, name: &str) -> Result<(), String> {
            if self.fail_unlink.as_deref() == Some(name) || self.fail_unlink.as_deref() == Some("*")
            {
                return Err(format!("mock rustup unlink failed for '{name}'"));
            }
            Ok(())
        }
    }

    #[cfg(unix)]
    fn write_exec(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, body).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    fn make_synthetic_pkg(pkg_dir: &Path, version: &str, marker: &str) {
        let tc = pkg_dir.join("toolchain");
        write_exec(
            &tc.join("bin").join("rustc"),
            &format!("#!/bin/sh\necho rustc-{version}-{marker}\n"),
        );
        write_exec(
            &tc.join("bin").join("rustauto-up"),
            &format!("#!/bin/sh\necho up-{version}-{marker}\n"),
        );
        let meta = format!("Product: RustAuto\nVersion: {version}\n");
        fs::write(pkg_dir.join("BUILD_METADATA.txt"), &meta).unwrap();
        fs::write(tc.join("BUILD_METADATA.txt"), &meta).unwrap();
        generate_manifest_file(pkg_dir, &pkg_dir.join("MANIFEST.sha256")).unwrap();
    }

    #[test]
    fn cmd_activate_preserves_state_when_rustup_missing_or_fails() {
        let base = PrivateTempDir::new("rustauto-up-act-fail").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        fs::create_dir_all(home.toolchain_dir("0.3.0")).unwrap();
        fs::create_dir_all(home.toolchain_dir("0.4.0")).unwrap();
        atomic_symlink(Path::new("toolchains/0.3.0"), &home.current_link()).unwrap();
        atomic_write_bytes(&home.previous_file(), b"0.2.0\n").unwrap();

        // 1. Missing rustup fails before any mutation.
        let missing = MockRustup {
            available: false,
            existing: vec![],
            fail_link: None,
            fail_unlink: None,
        };
        let err = cmd_activate_with(&home, "0.4.0", Some("rustauto"), &missing).unwrap_err();
        assert!(err.contains("rustup not found"));
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.3.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.2.0\n");

        // 2. Failing rustup link restores current and previous.
        let failing = MockRustup {
            available: true,
            existing: vec![],
            fail_link: Some("rustauto".to_string()),
            fail_unlink: None,
        };
        let err = cmd_activate_with(&home, "0.4.0", Some("rustauto"), &failing).unwrap_err();
        assert!(err.contains("mock rustup link failed"));
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.3.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.2.0\n");
    }

    #[cfg(unix)]
    fn create_minimal_pkg_dir(pkg_dir: &Path, version: &str) {
        use std::os::unix::fs::PermissionsExt;

        let tc_dir = pkg_dir.join("toolchain");
        let bin_dir = tc_dir.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(tc_dir.join("lib")).unwrap();

        let rustc = bin_dir.join("rustc");
        fs::write(&rustc, "#!/bin/sh\necho rustc\n").unwrap();
        fs::set_permissions(&rustc, fs::Permissions::from_mode(0o755)).unwrap();

        fs::write(
            pkg_dir.join("BUILD_METADATA.txt"),
            format!("Product: RustAuto Compiler Distribution\nVersion: {version}\n"),
        )
        .unwrap();
        fs::write(
            pkg_dir.join("SBOM.spdx.json"),
            format!("{{\"spdxVersion\":\"SPDX-2.3\",\"name\":\"rustauto-{version}\"}}\n"),
        )
        .unwrap();
    }

    #[cfg(unix)]
    fn write_manifest_for_regular_files(pkg_dir: &Path) {
        generate_manifest_file(pkg_dir, &pkg_dir.join("MANIFEST.sha256")).unwrap();
    }

    #[cfg(unix)]
    fn pack_test_tar_gz(parent_dir: &Path, pkg_name: &str, archive_path: &Path) {
        let out = Command::new("tar")
            .arg("-czf")
            .arg(archive_path)
            .arg("-C")
            .arg(parent_dir)
            .arg(pkg_name)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "tar failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_link_preserves_host_state_when_rustup_missing_or_fails() {
        let base = PrivateTempDir::new("rustauto-up-inst-fail").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));

        // Seed an existing 0.3.0 installation, persistent bin/rustauto-up, current, and previous.
        fs::create_dir_all(home.toolchain_dir("0.3.0")).unwrap();
        fs::write(home.toolchain_dir("0.3.0").join("MARKER"), "old-0.3.0").unwrap();
        write_exec(&home.manager_bin(), "#!/bin/sh\necho old-manager\n");
        atomic_symlink(Path::new("toolchains/0.3.0"), &home.current_link()).unwrap();
        atomic_write_bytes(&home.previous_file(), b"0.2.0\n").unwrap();

        let pkg_040 = base.path().join("pkg-0.4.0");
        make_synthetic_pkg(&pkg_040, "0.4.0", "new");
        let opts = InstallOptions {
            source: pkg_040.clone(),
            version_override: None,
            prefix_override: None,
            link_name: Some("rustauto".to_string()),
        };

        // 1. Missing rustup: nothing in home is touched.
        let missing = MockRustup {
            available: false,
            existing: vec![],
            fail_link: None,
            fail_unlink: None,
        };
        let err = cmd_install_with(&home, &opts, &missing).unwrap_err();
        assert!(err.contains("rustup not found"));
        assert!(!home.toolchain_dir("0.4.0").exists());
        assert_eq!(
            fs::read_to_string(home.manager_bin()).unwrap(),
            "#!/bin/sh\necho old-manager\n"
        );
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.3.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.2.0\n");

        // 2. Failing rustup link on fresh version: rolls back toolchains/0.4.0, bin/rustauto-up, current, previous.
        let failing = MockRustup {
            available: true,
            existing: vec![],
            fail_link: Some("rustauto".to_string()),
            fail_unlink: None,
        };
        let err = cmd_install_with(&home, &opts, &failing).unwrap_err();
        assert!(err.contains("mock rustup link failed"));
        assert!(!home.toolchain_dir("0.4.0").exists());
        assert_eq!(
            fs::read_to_string(home.manager_bin()).unwrap(),
            "#!/bin/sh\necho old-manager\n"
        );
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.3.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.2.0\n");

        // 3. Failing rustup link on reinstall over existing 0.3.0: restores previous 0.3.0 directory too.
        let pkg_030_new = base.path().join("pkg-0.3.0-new");
        make_synthetic_pkg(&pkg_030_new, "0.3.0", "replacement");
        let reinstall_opts = InstallOptions {
            source: pkg_030_new,
            version_override: None,
            prefix_override: None,
            link_name: Some("custom".to_string()),
        };
        let failing_custom = MockRustup {
            available: true,
            existing: vec![],
            fail_link: Some("custom".to_string()),
            fail_unlink: None,
        };
        let err = cmd_install_with(&home, &reinstall_opts, &failing_custom).unwrap_err();
        assert!(err.contains("mock rustup link failed"));
        assert_eq!(
            fs::read_to_string(home.toolchain_dir("0.3.0").join("MARKER")).unwrap(),
            "old-0.3.0"
        );
        assert_eq!(
            fs::read_to_string(home.manager_bin()).unwrap(),
            "#!/bin/sh\necho old-manager\n"
        );
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.3.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.2.0\n");
    }

    #[test]
    fn cmd_uninstall_preserves_current_and_target_when_rustup_unlink_fails() {
        let base = PrivateTempDir::new("rustauto-up-uninst-fail").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let tc_040 = home.toolchain_dir("0.4.0");
        fs::create_dir_all(&tc_040).unwrap();
        fs::write(tc_040.join("SENTINEL"), "keep-me").unwrap();
        atomic_symlink(Path::new("toolchains/0.4.0"), &home.current_link()).unwrap();
        atomic_write_bytes(&home.previous_file(), b"0.4.0\n").unwrap();

        // 1. Failing to unlink 'rustauto' leaves current, previous, and target_dir intact.
        let fail_active = MockRustup {
            available: true,
            existing: vec!["rustauto".to_string(), "rustauto-0.4.0".to_string()],
            fail_link: None,
            fail_unlink: Some("rustauto".to_string()),
        };
        let err = cmd_uninstall_with(&home, "0.4.0", &fail_active).unwrap_err();
        assert!(err.contains("mock rustup unlink failed"));
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.4.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.4.0\n");
        assert_eq!(
            fs::read_to_string(tc_040.join("SENTINEL")).unwrap(),
            "keep-me"
        );

        // 2. Failing to unlink 'rustauto-0.4.0' also leaves current, previous, and target_dir intact.
        let fail_versioned = MockRustup {
            available: true,
            existing: vec!["rustauto".to_string(), "rustauto-0.4.0".to_string()],
            fail_link: None,
            fail_unlink: Some("rustauto-0.4.0".to_string()),
        };
        let err = cmd_uninstall_with(&home, "0.4.0", &fail_versioned).unwrap_err();
        assert!(err.contains("mock rustup unlink failed"));
        assert_eq!(
            fs::read_link(home.current_link()).unwrap(),
            PathBuf::from("toolchains/0.4.0")
        );
        assert_eq!(fs::read_to_string(home.previous_file()).unwrap(), "0.4.0\n");
        assert_eq!(
            fs::read_to_string(tc_040.join("SENTINEL")).unwrap(),
            "keep-me"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_rejects_dangling_metadata_symlinks() {
        use std::os::unix::fs::symlink;

        for (meta_name, relative_inside) in [
            ("BUILD_METADATA.txt", false),
            ("SBOM.spdx.json", false),
            ("BUILD_METADATA.txt", true),
            ("SBOM.spdx.json", true),
        ] {
            let base = PrivateTempDir::new("rustauto-up-symlink-meta").unwrap();
            let home = RustAutoHome::from_root(base.path().join("home"));
            let canary = base.path().join(format!("canary-{meta_name}"));
            let pkg_dir = base.path().join("pkg");
            create_minimal_pkg_dir(&pkg_dir, "0.4.0");
            write_manifest_for_regular_files(&pkg_dir);

            let target = if relative_inside {
                PathBuf::from(format!("dangling-{meta_name}"))
            } else {
                canary.clone()
            };
            symlink(&target, pkg_dir.join("toolchain").join(meta_name)).unwrap();

            let archive_path = base.path().join("crafted.tar.gz");
            pack_test_tar_gz(base.path(), "pkg", &archive_path);

            let res = cmd_install(
                &home,
                &InstallOptions {
                    source: archive_path,
                    version_override: None,
                    prefix_override: None,
                    link_name: None,
                },
            );
            assert!(
                res.is_err(),
                "expected cmd_install to reject dangling {meta_name} symlink (relative_inside={relative_inside})"
            );
            assert!(
                !canary.exists() && fs::symlink_metadata(&canary).is_err(),
                "canary '{}' must not be created",
                canary.display()
            );
            let installed_tc = home.toolchain_dir("0.4.0");
            assert!(
                !installed_tc.exists(),
                "toolchain dir '{}' must not be installed on failure",
                installed_tc.display()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_rejects_escaping_symlinks_in_toolchain_lib() {
        use std::os::unix::fs::symlink;

        // 1. Relative traversal escaping toolchain/lib/
        {
            let base = PrivateTempDir::new("rustauto-up-symlink-rel-esc").unwrap();
            let home = RustAutoHome::from_root(base.path().join("home"));
            let canary = base.path().join("outside-canary");
            let pkg_dir = base.path().join("pkg");
            create_minimal_pkg_dir(&pkg_dir, "0.4.0");
            write_manifest_for_regular_files(&pkg_dir);

            symlink(
                "../../../outside-canary",
                pkg_dir.join("toolchain").join("lib").join("libescape.so"),
            )
            .unwrap();
            let archive_path = base.path().join("rel-escape.tar.gz");
            pack_test_tar_gz(base.path(), "pkg", &archive_path);

            let err = cmd_install(
                &home,
                &InstallOptions {
                    source: archive_path,
                    version_override: None,
                    prefix_override: None,
                    link_name: None,
                },
            )
            .unwrap_err();
            assert!(
                err.contains("escapes root"),
                "unexpected error for relative escape: {err}"
            );
            assert!(!canary.exists());
        }

        // 2. Absolute symlink inside toolchain/lib/
        {
            let base = PrivateTempDir::new("rustauto-up-symlink-abs").unwrap();
            let home = RustAutoHome::from_root(base.path().join("home"));
            let pkg_dir = base.path().join("pkg");
            create_minimal_pkg_dir(&pkg_dir, "0.4.0");
            write_manifest_for_regular_files(&pkg_dir);

            symlink(
                "/etc/passwd",
                pkg_dir.join("toolchain").join("lib").join("libabs.so"),
            )
            .unwrap();
            let archive_path = base.path().join("abs-escape.tar.gz");
            pack_test_tar_gz(base.path(), "pkg", &archive_path);

            let err = cmd_install(
                &home,
                &InstallOptions {
                    source: archive_path,
                    version_override: None,
                    prefix_override: None,
                    link_name: None,
                },
            )
            .unwrap_err();
            assert!(
                err.contains("absolute symlink"),
                "unexpected error for absolute symlink: {err}"
            );
        }

        // 3. Chained relative symlinks escaping root
        {
            let base = PrivateTempDir::new("rustauto-up-symlink-chain").unwrap();
            let home = RustAutoHome::from_root(base.path().join("home"));
            let pkg_dir = base.path().join("pkg");
            create_minimal_pkg_dir(&pkg_dir, "0.4.0");
            write_manifest_for_regular_files(&pkg_dir);

            let lib_dir = pkg_dir.join("toolchain").join("lib");
            symlink("..", lib_dir.join("hop")).unwrap();
            symlink("hop/../../outside", lib_dir.join("chain_escape")).unwrap();
            let archive_path = base.path().join("chain-escape.tar.gz");
            pack_test_tar_gz(base.path(), "pkg", &archive_path);

            let err = cmd_install(
                &home,
                &InstallOptions {
                    source: archive_path,
                    version_override: None,
                    prefix_override: None,
                    link_name: None,
                },
            )
            .unwrap_err();
            assert!(
                err.contains("escapes root"),
                "unexpected error for chained symlink escape: {err}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_preserves_contained_relative_symlinks() {
        use std::os::unix::fs::symlink;

        let base = PrivateTempDir::new("rustauto-up-symlink-valid").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let pkg_dir = base.path().join("pkg");
        create_minimal_pkg_dir(&pkg_dir, "0.4.0");

        let lib_dir = pkg_dir.join("toolchain").join("lib");
        let sub_dir = lib_dir.join("sub");
        fs::create_dir_all(&sub_dir).unwrap();
        fs::write(lib_dir.join("libfoo.so.1"), b"elf-stub\n").unwrap();
        write_manifest_for_regular_files(&pkg_dir);

        symlink("libfoo.so.1", lib_dir.join("libfoo.so")).unwrap();
        symlink("../libfoo.so.1", sub_dir.join("libbar.so")).unwrap();

        let archive_path = base.path().join("valid-symlinks.tar.gz");
        pack_test_tar_gz(base.path(), "pkg", &archive_path);

        let res = cmd_install(
            &home,
            &InstallOptions {
                source: archive_path,
                version_override: None,
                prefix_override: None,
                link_name: None,
            },
        );
        assert!(res.is_ok(), "expected valid install to succeed: {res:?}");

        let installed = home.toolchain_dir("0.4.0");
        assert_eq!(
            fs::read_link(installed.join("lib").join("libfoo.so")).unwrap(),
            PathBuf::from("libfoo.so.1")
        );
        assert_eq!(
            fs::read_link(installed.join("lib").join("sub").join("libbar.so")).unwrap(),
            PathBuf::from("../libfoo.so.1")
        );
        assert!(installed.join("BUILD_METADATA.txt").is_file());
        assert!(installed.join("SBOM.spdx.json").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn cmd_archive_rejects_symlinked_metadata() {
        use std::os::unix::fs::symlink;

        let base = PrivateTempDir::new("rustauto-up-archive-sym").unwrap();
        let outside = base.path().join("secret.txt");
        fs::write(
            &outside,
            b"top-secret
",
        )
        .unwrap();

        let home = RustAutoHome::from_root(base.path().join("home"));
        let src_dir = home.toolchain_dir("0.4.0");
        fs::create_dir_all(src_dir.join("bin")).unwrap();
        fs::write(src_dir.join("bin").join("tool"), b"#!/bin/sh\nexit 0\n").unwrap();
        generate_manifest_file(&src_dir, &src_dir.join("MANIFEST.sha256")).unwrap();
        symlink(&outside, src_dir.join("BUILD_METADATA.txt")).unwrap();

        let out_tar = base.path().join("out.tar.gz");
        let err = cmd_archive(&home, Some("0.4.0"), &out_tar).unwrap_err();
        assert!(
            err.contains("symlink") && !out_tar.exists(),
            "expected symlink rejection without creating archive, got: {err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_prefix_sets_0755_directory_mode() {
        use std::os::unix::fs::PermissionsExt;

        let base = PrivateTempDir::new("rustauto-up-prefix-mode").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let pkg_dir = base.path().join("pkg");
        create_minimal_pkg_dir(&pkg_dir, "0.4.0");
        write_manifest_for_regular_files(&pkg_dir);

        let prefix = base.path().join("opt_rustauto");
        let res = cmd_install(
            &home,
            &InstallOptions {
                source: pkg_dir,
                version_override: None,
                prefix_override: Some(prefix.clone()),
                link_name: None,
            },
        );
        assert!(res.is_ok(), "prefix install failed: {res:?}");
        let mode = fs::metadata(&prefix).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o755,
            "expected 0o755 on --prefix dir, got 0o{mode:o}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cmd_install_tarball_rejects_toolchain_symlink_escaping_to_parent_metadata() {
        use std::os::unix::fs::symlink;

        let base = PrivateTempDir::new("rustauto-up-tb-escape").unwrap();
        let home = RustAutoHome::from_root(base.path().join("home"));
        let pkg_dir = base.path().join("pkg");
        create_minimal_pkg_dir(&pkg_dir, "0.4.0");
        write_manifest_for_regular_files(&pkg_dir);

        // Inside pkg_dir, ../BUILD_METADATA.txt resolves inside pkg_dir,
        // but after renaming pkg_dir/toolchain -> target_dir it would escape target_dir!
        symlink(
            "../BUILD_METADATA.txt",
            pkg_dir.join("toolchain").join("escape_meta"),
        )
        .unwrap();

        let archive_path = base.path().join("escape-meta.tar.gz");
        pack_test_tar_gz(base.path(), "pkg", &archive_path);

        let err = cmd_install(
            &home,
            &InstallOptions {
                source: archive_path,
                version_override: None,
                prefix_override: None,
                link_name: None,
            },
        )
        .unwrap_err();
        assert!(
            err.contains("escapes root"),
            "expected toolchain symlink escape rejection, got: {err}"
        );
    }
}
