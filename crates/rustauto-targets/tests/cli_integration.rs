use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn targets_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-targets")
}

fn safety_check_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-safety-check")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

fn unique_temp_dir(stem: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "rustauto_targets_cli_test_{}_{}_{}",
        std::process::id(),
        id,
        stem
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn rustauto_targets_help_and_version_stdout_exit_zero() {
    for flag in ["-h", "--help"] {
        let out = Command::new(targets_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("Usage: rustauto-targets"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("--root"), "stdout={stdout}");
        assert!(stdout.contains("--version"), "stdout={stdout}");
    }

    for flag in ["-V", "--version"] {
        let out = Command::new(targets_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!("rustauto-targets {}", env!("CARGO_PKG_VERSION"))),
            "stdout={stdout}"
        );
    }
}

#[test]
fn rustauto_targets_equals_root_and_invalid_args() {
    let root = repo_root();
    let root_arg = format!("--root={}", root.display());
    let outside = unique_temp_dir("targets_equals_root");

    // Passing --root=<path> works even when cwd is outside the repository.
    let out = Command::new(targets_bin())
        .current_dir(&outside)
        .args(["check", &root_arg])
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&outside);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Parity check passed"),
        "stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );

    // Invalid invocations exit 2 with error and usage hint on stderr.
    for args in [
        &[][..],
        &["bogus"][..],
        &["check", "--unknown"][..],
        &["check", "--root"][..],
    ] {
        let out = Command::new(targets_bin()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Usage:"), "args={args:?}, stderr={stderr}");
    }
}

fn run_command_retry_etxtbsy(cmd: &mut Command) -> Output {
    for attempt in 0..20 {
        match cmd.output() {
            Ok(out) => return out,
            Err(err) if err.kind() == ErrorKind::ExecutableFileBusy && attempt < 19 => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("failed to run command {cmd:?}: {err}"),
        }
    }
    unreachable!("loop returns or panics on final attempt")
}

#[test]
fn relocated_rustauto_targets_discovers_repo_root_at_runtime() {
    let bin_dir = unique_temp_dir("relocated_bin");
    let relocated_bin = bin_dir.join(
        Path::new(targets_bin())
            .file_name()
            .expect("binary filename"),
    );
    if fs::hard_link(targets_bin(), &relocated_bin).is_err() {
        fs::copy(targets_bin(), &relocated_bin).unwrap();
    }

    // Run relocated binary from a nested directory inside the repo checkout.
    let nested_cwd = repo_root().join("crates").join("rustauto-targets");
    let out_inside = run_command_retry_etxtbsy(
        Command::new(&relocated_bin)
            .current_dir(&nested_cwd)
            .arg("check"),
    );
    assert_eq!(
        out_inside.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_inside.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_inside.stdout).contains("Parity check passed"),
        "stdout={}",
        String::from_utf8_lossy(&out_inside.stdout)
    );

    // Run relocated binary from outside any repo checkout -> clear error, exit 1.
    let out_outside = run_command_retry_etxtbsy(
        Command::new(&relocated_bin)
            .current_dir(&bin_dir)
            .arg("check"),
    );
    let _ = fs::remove_dir_all(&bin_dir);
    assert_eq!(out_outside.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out_outside.stderr);
    assert!(
        stderr.contains("could not locate RustAuto repository root"),
        "stderr={stderr}"
    );
}

#[test]
fn rustauto_safety_check_help_version_and_trailing_arg_rejection() {
    for flag in ["-h", "--help"] {
        let out = Command::new(safety_check_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("rustauto-safety-check"), "stdout={stdout}");
        assert!(stdout.contains("--check-specs"), "stdout={stdout}");
    }

    for flag in ["-V", "--version"] {
        let out = Command::new(safety_check_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!(
                "rustauto-safety-check {}",
                env!("CARGO_PKG_VERSION")
            )),
            "stdout={stdout}"
        );
    }

    // Trailing argument after --help must exit 2 and NOT try to execute `--help` as rustc.
    let out_extra = Command::new(safety_check_bin())
        .args(["--help", "extra"])
        .output()
        .unwrap();
    assert_eq!(out_extra.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out_extra.stderr);
    assert!(
        stderr.contains("unexpected argument 'extra'"),
        "stderr={stderr}"
    );
    assert!(
        !stderr.contains("failed to invoke"),
        "must not fall through to run_wrapper: stderr={stderr}"
    );

    // No args must exit 2 with usage hint on stderr.
    let out_empty = Command::new(safety_check_bin()).output().unwrap();
    assert_eq!(out_empty.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out_empty.stderr).contains("Usage:"),
        "stderr={}",
        String::from_utf8_lossy(&out_empty.stderr)
    );
}

#[test]
fn rustauto_safety_check_check_specs_help_and_equals_flags() {
    let out_help = Command::new(safety_check_bin())
        .args(["--check-specs", "--help"])
        .output()
        .unwrap();
    assert_eq!(out_help.status.code(), Some(0));
    assert!(
        out_help.stderr.is_empty(),
        "stderr={}",
        String::from_utf8_lossy(&out_help.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_help.stdout).contains("--check-specs"),
        "stdout={}",
        String::from_utf8_lossy(&out_help.stdout)
    );

    let root = repo_root();
    let targets_arg = format!("--targets-dir={}", root.join("targets").display());
    let patch_arg = format!(
        "--patch={}",
        root.join("patches")
            .join("rust-1.100-rustauto.patch")
            .display()
    );
    let out_ok = Command::new(safety_check_bin())
        .args(["--check-specs", &targets_arg, &patch_arg])
        .output()
        .unwrap();
    assert_eq!(
        out_ok.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_ok.stdout).contains("verified"),
        "stdout={}",
        String::from_utf8_lossy(&out_ok.stdout)
    );

    let out_bad = Command::new(safety_check_bin())
        .args(["--check-specs", "--bogus"])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(2));
}

#[test]
fn rustauto_safety_check_wrapper_forwards_rustc_flags_untouched() {
    // Invoke rustauto-safety-check in RUSTC_WRAPPER mode with `rustc --version`.
    // It must forward `--version` to `rustc` rather than printing rustauto-safety-check's version.
    let out = Command::new(safety_check_bin())
        .args(["rustc", "--version"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.starts_with("rustc "),
        "expected rustc version output, got: {stdout}"
    );
}
