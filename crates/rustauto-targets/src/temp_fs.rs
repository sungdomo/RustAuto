use std::collections::hash_map::RandomState;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);
pub const MAX_TEMP_DIR_ATTEMPTS: usize = 64;

#[derive(Debug)]
pub struct PrivateTempDir {
    path: Option<PathBuf>,
}

impl PrivateTempDir {
    pub fn new(prefix: &str) -> Result<Self, String> {
        Self::new_in(&std::env::temp_dir(), prefix)
    }

    pub fn new_in(base_dir: &Path, prefix: &str) -> Result<Self, String> {
        let pid = std::process::id();
        Self::new_in_with(base_dir, || {
            let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let rand_hex = random_hex_128(pid, seq);
            format!("{prefix}-{pid}-{seq}-{rand_hex}")
        })
    }

    pub fn new_with_suffix(prefix: &str, suffix: &str) -> Result<Self, String> {
        Self::new_in_with_suffix(&std::env::temp_dir(), prefix, suffix)
    }

    pub fn new_in_with_suffix(base_dir: &Path, prefix: &str, suffix: &str) -> Result<Self, String> {
        let pid = std::process::id();
        Self::new_in_with(base_dir, || {
            let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let rand_hex = random_hex_128(pid, seq);
            format!("{prefix}_{pid}_{seq}_{rand_hex}_{suffix}")
        })
    }

    pub fn new_in_with<F>(base_dir: &Path, mut next_name: F) -> Result<Self, String>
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
                Ok(()) => {
                    return Ok(Self {
                        path: Some(candidate),
                    });
                }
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

    pub fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("PrivateTempDir path already taken")
    }

    pub fn into_path(mut self) -> PathBuf {
        self.path.take().expect("PrivateTempDir path already taken")
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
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

pub fn write_private_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    opts.mode(0o600);
    let mut file = opts.open(path)?;
    file.write_all(contents)
}

/// Create an exclusively opened (`O_CREAT | O_EXCL`) private sibling temporary file for `dest`.
/// Creates missing parent directories if needed and uses a 128-bit random suffix with mode `0o600`
/// on Unix to prevent symlink-following overwrites.
pub fn create_atomic_temp_file(dest: &Path) -> Result<(File, PathBuf), String> {
    let parent = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create directory '{}': {err}", parent.display()))?;
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tmpfile");
    let pid = std::process::id();

    for _ in 0..MAX_TEMP_DIR_ATTEMPTS {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let rand_hex = random_hex_128(pid, seq);
        let candidate = parent.join(format!(".{file_name}.tmp.{pid}.{seq}.{rand_hex}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.open(&candidate) {
            Ok(file) => return Ok((file, candidate)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "failed to create temporary file '{}': {err}",
                    candidate.display()
                ));
            }
        }
    }

    Err(format!(
        "failed to create unique temporary file under '{}' after {MAX_TEMP_DIR_ATTEMPTS} attempts",
        parent.display()
    ))
}

/// Write `contents` atomically to `dest` via a unique private sibling temp file and rename.
/// Creates missing parent directories if needed and removes the temp file on failure.
pub fn write_atomic_file(dest: &Path, contents: &[u8]) -> Result<(), String> {
    let (mut file, tmp_path) = create_atomic_temp_file(dest)?;
    if let Err(err) = file.write_all(contents).and_then(|()| file.flush()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to write temporary file '{}': {err}",
            tmp_path.display()
        ));
    }
    drop(file);

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to finalize '{}' via atomic rename: {err}",
            dest.display()
        ));
    }
    Ok(())
}

/// Copy `src` atomically to `dst` via an exclusively created sibling temp file, descriptor-based
/// permission update (`File::set_permissions`), and atomic rename.
pub fn copy_atomic_file(src: &Path, dst: &Path) -> Result<(), String> {
    let mut src_file =
        File::open(src).map_err(|err| format!("failed to open '{}': {err}", src.display()))?;
    let meta = src_file
        .metadata()
        .map_err(|err| format!("failed to stat '{}': {err}", src.display()))?;

    let (mut tmp_file, tmp_path) = create_atomic_temp_file(dst)?;
    if let Err(err) = io::copy(&mut src_file, &mut tmp_file).and_then(|_| tmp_file.flush()) {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to copy '{}' to '{}': {err}",
            src.display(),
            tmp_path.display()
        ));
    }
    if let Err(err) = tmp_file.set_permissions(meta.permissions()) {
        drop(tmp_file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to set permissions on '{}': {err}",
            tmp_path.display()
        ));
    }
    drop(tmp_file);

    if let Err(err) = fs::rename(&tmp_path, dst) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "failed to move '{}' to '{}': {err}",
            tmp_path.display(),
            dst.display()
        ));
    }
    Ok(())
}

/// Atomically create or replace a symlink at `link_path` pointing to `target` using a unique
/// random sibling temp symlink and atomic rename without unlinking any predictable path first.
#[cfg(unix)]
pub fn symlink_atomic(target: &Path, link_path: &Path) -> Result<(), String> {
    use std::os::unix::fs::symlink;

    let parent = match link_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)
        .map_err(|err| format!("failed to create directory '{}': {err}", parent.display()))?;
    let link_base = link_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("current");
    let pid = std::process::id();

    let mut tmp_link = None;
    for _ in 0..MAX_TEMP_DIR_ATTEMPTS {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let rand_hex = random_hex_128(pid, seq);
        let candidate = parent.join(format!(".{link_base}.tmp.{pid}.{seq}.{rand_hex}"));
        match symlink(target, &candidate) {
            Ok(()) => {
                tmp_link = Some(candidate);
                break;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "failed to create symlink '{}' -> '{}': {err}",
                    candidate.display(),
                    target.display()
                ));
            }
        }
    }

    let tmp_link = tmp_link.ok_or_else(|| {
        format!(
            "failed to create unique temporary symlink under '{}' after {MAX_TEMP_DIR_ATTEMPTS} attempts",
            parent.display()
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
pub fn symlink_atomic(_target: &Path, _link_path: &Path) -> Result<(), String> {
    Err("atomic symlink swaps are only supported on Unix platforms".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_temp_dir_creates_private_0700_unique_dirs_and_cleans_up_on_drop() {
        use std::os::unix::fs::PermissionsExt;

        let (path_a, path_b, path_prefixed) = {
            let guard_a = PrivateTempDir::new_with_suffix("rustauto_self_test", "unit_private_a")
                .expect("failed to create first isolated temp dir");
            let guard_b = PrivateTempDir::new_with_suffix("rustauto_self_test", "unit_private_b")
                .expect("failed to create second isolated temp dir");
            let guard_prefixed =
                PrivateTempDir::new("rustauto-qemu").expect("failed to create prefixed temp dir");

            let path_a = guard_a.path().to_path_buf();
            let path_b = guard_b.path().to_path_buf();
            let path_prefixed = guard_prefixed.path().to_path_buf();
            assert_ne!(path_a, path_b, "consecutive temp dirs must be distinct");
            assert_ne!(path_a, path_prefixed);
            assert_ne!(path_b, path_prefixed);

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

            assert!(
                path_prefixed.is_dir(),
                "expected dir to exist: {}",
                path_prefixed.display()
            );
            let prefixed_name = path_prefixed
                .file_name()
                .and_then(|n| n.to_str())
                .expect("temp dir name must be valid UTF-8");
            assert!(
                prefixed_name.starts_with("rustauto-qemu-"),
                "unexpected prefixed temp dir name: {prefixed_name}"
            );
            let prefixed_mode = fs::metadata(&path_prefixed)
                .expect("failed to stat prefixed temp dir")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                prefixed_mode, 0o700,
                "expected mode 0o700, got {prefixed_mode:o}"
            );

            (path_a, path_b, path_prefixed)
        };

        assert!(
            !path_a.exists(),
            "expected PrivateTempDir to remove {} on drop",
            path_a.display()
        );
        assert!(
            !path_b.exists(),
            "expected PrivateTempDir to remove {} on drop",
            path_b.display()
        );
        assert!(
            !path_prefixed.exists(),
            "expected PrivateTempDir to remove {} on drop",
            path_prefixed.display()
        );
    }

    #[test]
    fn private_temp_dir_retries_on_collision_without_modifying_existing_dir() {
        let base = PrivateTempDir::new_with_suffix("rustauto_self_test", "collision_base")
            .expect("failed to create base dir");
        let existing_dir = base.path().join("colliding_dir");
        fs::create_dir(&existing_dir).expect("failed to pre-create colliding dir");
        let sentinel_file = existing_dir.join("sentinel.txt");
        fs::write(&sentinel_file, b"keep-me").expect("failed to write sentinel");

        let mut attempt = 0usize;
        let guard = PrivateTempDir::new_in_with(base.path(), || {
            attempt += 1;
            if attempt == 1 {
                "colliding_dir".to_string()
            } else {
                "fresh_dir".to_string()
            }
        })
        .expect("PrivateTempDir should retry past AlreadyExists");

        assert_eq!(attempt, 2);
        assert_eq!(guard.path(), base.path().join("fresh_dir"));
        assert!(guard.path().is_dir());
        assert_eq!(
            fs::read(&sentinel_file).expect("pre-existing sentinel must remain intact"),
            b"keep-me"
        );
        drop(guard);

        let mut exhausted_attempts = 0usize;
        let err = PrivateTempDir::new_in_with(base.path(), || {
            exhausted_attempts += 1;
            "colliding_dir".to_string()
        })
        .expect_err("exhausting all collision attempts must fail");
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

        let dir = PrivateTempDir::new_with_suffix("rustauto_self_test", "private_file_test")
            .expect("failed to create temp dir");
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

    #[test]
    fn private_temp_dir_into_path_preserves_directory_after_drop() {
        let preserved = {
            let guard = PrivateTempDir::new_with_suffix("rustauto_self_test", "into_path")
                .expect("failed to create temp dir");
            let sentinel = guard.path().join("sentinel.txt");
            fs::write(&sentinel, b"persisted").expect("failed to write sentinel");
            guard.into_path()
        };

        assert!(
            preserved.is_dir(),
            "expected directory to persist after into_path: {}",
            preserved.display()
        );
        assert_eq!(
            fs::read(preserved.join("sentinel.txt")).expect("sentinel should still exist"),
            b"persisted"
        );

        fs::remove_dir_all(&preserved).expect("cleanup preserved directory");
    }

    #[test]
    fn write_atomic_file_creates_parent_and_overwrites_cleanly() {
        let dir = PrivateTempDir::new("rustauto_atomic_write_test").expect("create temp dir");
        let dest = dir.path().join("nested/sub/output.json");

        write_atomic_file(&dest, b"first-payload").expect("initial atomic write");
        assert_eq!(fs::read(&dest).unwrap(), b"first-payload");

        write_atomic_file(&dest, b"second").expect("overwrite atomic write");
        assert_eq!(fs::read(&dest).unwrap(), b"second");

        // No leftover sibling temp files remain.
        let siblings: Vec<_> = fs::read_dir(dest.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(siblings, vec!["output.json".to_string()]);
    }

    #[cfg(unix)]
    #[test]
    fn create_atomic_temp_file_enforces_0600_and_avoids_predictable_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = PrivateTempDir::new("rustauto_create_atomic_tmp_test").expect("create temp dir");
        let dest = dir.path().join("bundle.tar.gz");
        let canary = dir.path().join("canary.txt");
        fs::write(&canary, b"CANARY-UNTOUCHED\n").expect("write canary");

        let pid = std::process::id();
        for seq in 0..=4 {
            let predictable = dir.path().join(format!(".bundle.tar.gz.tmp.{pid}.{seq}"));
            symlink(&canary, &predictable).expect("create predictable symlink");
        }

        let (mut file, tmp_path) =
            create_atomic_temp_file(&dest).expect("create_atomic_temp_file should succeed");
        file.write_all(b"archive-bytes").expect("write temp file");
        drop(file);

        let mode = fs::symlink_metadata(&tmp_path)
            .expect("stat temp file")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "expected mode 0o600, got {mode:o}");
        assert!(
            !fs::symlink_metadata(&tmp_path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read(&canary).unwrap(), b"CANARY-UNTOUCHED\n");
        let _ = fs::remove_file(&tmp_path);
    }

    #[cfg(unix)]
    #[test]
    fn copy_atomic_file_preserves_permissions_and_ignores_predictable_symlinks() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = PrivateTempDir::new("rustauto_copy_atomic_test").expect("create temp dir");
        let src = dir.path().join("tool.sh");
        fs::write(&src, b"#!/bin/sh\necho ok\n").expect("write src");
        fs::set_permissions(&src, fs::Permissions::from_mode(0o755)).expect("chmod src");

        let canary = dir.path().join("canary.txt");
        fs::write(&canary, b"CANARY-UNTOUCHED\n").expect("write canary");
        fs::set_permissions(&canary, fs::Permissions::from_mode(0o600)).expect("chmod canary");

        let dst = dir.path().join("rustauto-up");
        let pid = std::process::id();
        for seq in 0..=4 {
            let predictable = dir.path().join(format!(".rustauto-up.tmp.{pid}.{seq}"));
            symlink(&canary, &predictable).expect("create predictable symlink");
        }

        copy_atomic_file(&src, &dst).expect("copy_atomic_file should succeed");

        assert_eq!(fs::read(&dst).unwrap(), b"#!/bin/sh\necho ok\n");
        let dst_mode = fs::symlink_metadata(&dst).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            dst_mode, 0o755,
            "expected copied mode 0o755, got {dst_mode:o}"
        );
        assert_eq!(fs::read(&canary).unwrap(), b"CANARY-UNTOUCHED\n");
        let canary_mode = fs::metadata(&canary).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            canary_mode, 0o600,
            "canary permissions must remain untouched, got {canary_mode:o}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlink_atomic_swaps_target_and_leaves_predictable_symlinks_untouched() {
        use std::os::unix::fs::symlink;

        let dir = PrivateTempDir::new("rustauto_symlink_atomic_test").expect("create temp dir");
        let canary = dir.path().join("canary.txt");
        fs::write(&canary, b"CANARY-UNTOUCHED\n").expect("write canary");

        let link_path = dir.path().join("current");
        let pid = std::process::id();
        let predictable = dir.path().join(format!(".current.tmp.{pid}.1"));
        symlink(&canary, &predictable).expect("create predictable symlink");

        symlink_atomic(Path::new("toolchains/0.4.0"), &link_path)
            .expect("initial symlink_atomic should succeed");
        assert_eq!(
            fs::read_link(&link_path).unwrap(),
            PathBuf::from("toolchains/0.4.0")
        );

        symlink_atomic(Path::new("toolchains/0.5.0"), &link_path)
            .expect("swap symlink_atomic should succeed");
        assert_eq!(
            fs::read_link(&link_path).unwrap(),
            PathBuf::from("toolchains/0.5.0")
        );
        assert_eq!(
            fs::read_link(&predictable).unwrap(),
            canary,
            "pre-existing predictable symlink must not be unlinked or modified"
        );
        assert_eq!(fs::read(&canary).unwrap(), b"CANARY-UNTOUCHED\n");
    }
}
