use crate::self_test::{
    generate_manifest_file_with_precomputed, is_executable_file, verify_manifest_file,
};
use crate::temp_fs::PrivateTempDir;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

/// Default `RUSTAUTO_HOME` environment variable name.
pub const ENV_RUSTAUTO_HOME: &str = "RUSTAUTO_HOME";
/// Environment variable opting into parallel `pigz` compression (`=1`) or opting out of `pigz` decompression (`=0`).
pub const ENV_RUSTAUTO_USE_PIGZ: &str = "RUSTAUTO_USE_PIGZ";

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

fn atomic_write_bytes(path: &Path, data: &[u8]) -> Result<(), String> {
    crate::temp_fs::write_atomic_file(path, data)
}

fn atomic_copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    crate::temp_fs::copy_atomic_file(src, dst)
}

fn atomic_symlink(target: &Path, link_path: &Path) -> Result<(), String> {
    crate::temp_fs::symlink_atomic(target, link_path)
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
        extract_archive(&source_abs, &extract_root)?;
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

    let (tmp_file, tmp_archive) = crate::temp_fs::create_atomic_temp_file(&output_abs)?;

    let pack_res = pack_deterministic_tar_gz(stage_guard.path(), &pkg_name, &epoch, tmp_file);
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

fn generate_archive_manifest_file(
    pkg_dir: &Path,
    out_manifest: &Path,
    verified_toolchain_digests: &HashMap<String, String>,
) -> Result<usize, String> {
    generate_manifest_file_with_precomputed(
        pkg_dir,
        out_manifest,
        Some(("toolchain/", verified_toolchain_digests)),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ArchiveCompressor {
    Pigz { bin: PathBuf, threads: usize },
    Gzip,
}

fn find_executable_in_path(program: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    for dir in env::split_paths(path_var) {
        let candidate = dir.join(program);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_gzip_file(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic).is_ok() && magic == [0x1f, 0x8b]
}

fn resolve_compressor(
    use_pigz_env: Option<&OsStr>,
    path_var: Option<&OsStr>,
    threads: usize,
) -> ArchiveCompressor {
    if use_pigz_env == Some(OsStr::new("1"))
        && let Some(bin) = find_executable_in_path("pigz", path_var)
    {
        return ArchiveCompressor::Pigz {
            bin,
            threads: threads.max(1),
        };
    }
    ArchiveCompressor::Gzip
}

fn resolve_decompressor(
    source: &Path,
    use_pigz_env: Option<&OsStr>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    if use_pigz_env == Some(OsStr::new("0")) || !is_gzip_file(source) {
        return None;
    }
    find_executable_in_path("pigz", path_var)
}

fn extract_archive(source_abs: &Path, extract_root: &Path) -> Result<(), String> {
    let use_pigz = env::var_os(ENV_RUSTAUTO_USE_PIGZ);
    let path_var = env::var_os("PATH");
    extract_archive_with(
        source_abs,
        extract_root,
        use_pigz.as_deref(),
        path_var.as_deref(),
    )
}

fn extract_archive_with(
    source_abs: &Path,
    extract_root: &Path,
    use_pigz_env: Option<&OsStr>,
    path_var: Option<&OsStr>,
) -> Result<(), String> {
    if let Some(pigz_bin) = resolve_decompressor(source_abs, use_pigz_env, path_var) {
        let mut pigz_child = Command::new(&pigz_bin)
            .arg("-dc")
            .arg(source_abs)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("failed to spawn 'pigz' to decompress archive: {e}"))?;

        let pigz_stdout = pigz_child
            .stdout
            .take()
            .ok_or_else(|| "failed to capture pigz stdout pipe".to_string())?;

        let tar_res = Command::new("tar")
            .arg("-xf")
            .arg("-")
            .arg("-C")
            .arg(extract_root)
            .stdin(Stdio::from(pigz_stdout))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();

        let tar_out = match tar_res {
            Ok(out) => out,
            Err(e) => {
                let _ = pigz_child.kill();
                let _ = pigz_child.wait();
                return Err(format!("failed to invoke 'tar' to extract archive: {e}"));
            }
        };

        let pigz_out = pigz_child
            .wait_with_output()
            .map_err(|e| format!("failed waiting for 'pigz': {e}"))?;

        if !pigz_out.status.success() || !tar_out.status.success() {
            let pigz_err = String::from_utf8_lossy(&pigz_out.stderr).trim().to_string();
            let tar_err = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
            let detail = match (pigz_err.is_empty(), tar_err.is_empty()) {
                (false, false) => format!("pigz: {pigz_err}; tar: {tar_err}"),
                (false, true) => pigz_err,
                (true, false) => tar_err,
                (true, true) => "non-zero exit status".to_string(),
            };
            return Err(format!(
                "failed to extract archive '{}': {detail}",
                source_abs.display()
            ));
        }
        return Ok(());
    }

    let tar_out = Command::new("tar")
        .arg("-xf")
        .arg(source_abs)
        .arg("-C")
        .arg(extract_root)
        .output()
        .map_err(|e| format!("failed to invoke 'tar' to extract archive: {e}"))?;
    if !tar_out.status.success() {
        let stderr = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
        return Err(format!(
            "failed to extract archive '{}': {stderr}",
            source_abs.display()
        ));
    }
    Ok(())
}

fn pack_deterministic_tar_gz(
    stage_root: &Path,
    pkg_name: &str,
    epoch: &str,
    out_file: File,
) -> Result<(), String> {
    let use_pigz = env::var_os(ENV_RUSTAUTO_USE_PIGZ);
    let path_var = env::var_os("PATH");
    let threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    pack_deterministic_tar_gz_with(
        stage_root,
        pkg_name,
        epoch,
        out_file,
        use_pigz.as_deref(),
        path_var.as_deref(),
        threads,
    )
}

fn pack_deterministic_tar_gz_with(
    stage_root: &Path,
    pkg_name: &str,
    epoch: &str,
    out_file: File,
    use_pigz_env: Option<&OsStr>,
    path_var: Option<&OsStr>,
    threads: usize,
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

    let (compressor_name, mut compress_cmd) =
        match resolve_compressor(use_pigz_env, path_var, threads) {
            ArchiveCompressor::Pigz { bin, threads } => {
                let mut cmd = Command::new(bin);
                cmd.arg("-n").arg("-p").arg(threads.to_string());
                ("pigz", cmd)
            }
            ArchiveCompressor::Gzip => {
                let mut cmd = Command::new("gzip");
                cmd.arg("-n");
                ("gzip", cmd)
            }
        };

    let compress_res = compress_cmd
        .stdin(Stdio::from(tar_stdout))
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::piped())
        .output();

    let compress_out = match compress_res {
        Ok(out) => out,
        Err(e) => {
            let _ = tar_child.kill();
            let _ = tar_child.wait();
            return Err(format!("failed to invoke '{compressor_name}': {e}"));
        }
    };

    let tar_out = tar_child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for 'tar': {e}"))?;

    if !tar_out.status.success() {
        let stderr = String::from_utf8_lossy(&tar_out.stderr).trim().to_string();
        return Err(format!("tar failed while creating archive: {stderr}"));
    }
    if !compress_out.status.success() {
        let stderr = String::from_utf8_lossy(&compress_out.stderr)
            .trim()
            .to_string();
        return Err(format!(
            "{compressor_name} failed while compressing archive: {stderr}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
