use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_cargo-rustauto-cov")
}

#[test]
fn help_and_version_write_to_stdout_and_exit_zero() {
    for args in [
        &["-h"][..],
        &["--help"][..],
        &["rustauto-cov", "--help"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "args={args:?}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {args:?}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("Usage: cargo-rustauto-cov"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("--version"), "stdout={stdout}");
    }

    for args in [
        &["-V"][..],
        &["--version"][..],
        &["rustauto-cov", "--version"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "args={args:?}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {args:?}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!("cargo-rustauto-cov {}", env!("CARGO_PKG_VERSION"))),
            "stdout={stdout}"
        );
    }
}

#[test]
fn equals_syntax_accepted_and_invalid_args_exit_two_with_usage() {
    // Valid equals-style option followed by --help verifies parsing without running QEMU/Cargo.
    let out_ok = Command::new(bin_path())
        .args([
            "--target=tricore-tc162-unknown-none-eabi",
            "--min-mcdc=95.0",
            "--help",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_ok.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
    assert!(out_ok.stderr.is_empty());

    // Invalid option exits 2 with actionable error and usage hint on stderr.
    for args in [
        &["--bogus"][..],
        &["--target"][..],
        &["--json=true"][..],
        &["--runner=invalid"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Usage:"), "args={args:?}, stderr={stderr}");
    }
}
