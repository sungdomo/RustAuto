use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

fn new_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cargo-rustauto-new")
}

#[test]
fn cli_fails_closed_on_missing_prefix_and_allows_explicit_opt_in() {
    let base_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_cli_test", "fail_closed_cli").unwrap();
    let base = base_guard.path();
    let empty_home = base.join("empty_home");
    let outside = base.join("outside");
    fs::create_dir_all(&empty_home).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // 1. Explicit nonexistent --prefix exits with code 1 and creates no output directory.
    let missing_prefix = base.join("nonexistent_prefix");
    let dest_bad_flag = base.join("app_bad_flag");
    let out_flag = Command::new(new_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env_remove("RUSTAUTO_HOME")
        .env("HOME", &empty_home)
        .args([
            dest_bad_flag.to_str().unwrap(),
            "--prefix",
            missing_prefix.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_flag.status.code(),
        Some(1),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_flag.stdout),
        String::from_utf8_lossy(&out_flag.stderr)
    );
    assert!(!dest_bad_flag.exists());
    let stderr_flag = String::from_utf8_lossy(&out_flag.stderr);
    assert!(
        stderr_flag.contains(&missing_prefix.display().to_string()),
        "stderr={stderr_flag}"
    );
    assert!(stderr_flag.contains("checked:"), "stderr={stderr_flag}");
    assert!(
        stderr_flag.contains("--allow-missing-prefix"),
        "stderr={stderr_flag}"
    );

    // 2. No discoverable toolchain outside source tree exits with code 1 and creates no files.
    let dest_none = base.join("app_no_toolchain");
    let out_none = Command::new(new_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env_remove("RUSTAUTO_HOME")
        .env("HOME", &empty_home)
        .arg(dest_none.to_str().unwrap())
        .output()
        .unwrap();
    assert_eq!(
        out_none.status.code(),
        Some(1),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_none.stdout),
        String::from_utf8_lossy(&out_none.stderr)
    );
    assert!(!dest_none.exists());
    let stderr_none = String::from_utf8_lossy(&out_none.stderr);
    assert!(
        stderr_none.contains("could not locate a RustAuto toolchain root"),
        "stderr={stderr_none}"
    );
    assert!(stderr_none.contains("checked:"), "stderr={stderr_none}");
    assert!(
        stderr_none.contains("--allow-missing-prefix"),
        "stderr={stderr_none}"
    );

    // 3. Passing --allow-missing-prefix succeeds offline without an installed toolchain.
    let dest_opt_in = base.join("app_opt_in");
    let out_opt_in = Command::new(new_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env_remove("RUSTAUTO_HOME")
        .env("HOME", &empty_home)
        .args([
            dest_opt_in.to_str().unwrap(),
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_opt_in.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_opt_in.stdout),
        String::from_utf8_lossy(&out_opt_in.stderr)
    );
    assert!(dest_opt_in.join("Cargo.toml").is_file());
    assert!(dest_opt_in.join("build.rs").is_file());
}

#[test]
fn cli_scaffolds_workspace_template_with_multiple_cores() {
    let base_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_cli_test", "workspace_cli").unwrap();
    let base = base_guard.path();
    let empty_home = base.join("empty_home");
    let outside = base.join("outside");
    fs::create_dir_all(&empty_home).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let dest = base.join("ecu-workspace");
    let out = Command::new(new_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env_remove("RUSTAUTO_HOME")
        .env("HOME", &empty_home)
        .args([
            dest.to_str().unwrap(),
            "--template",
            "workspace",
            "--cores",
            "2",
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dest.join("Cargo.toml").is_file());
    assert!(dest.join(".cargo/config.toml").is_file());
    assert!(dest.join("rust-toolchain.toml").is_file());
    assert!(dest.join("crates/core/Cargo.toml").is_file());
    assert!(dest.join("crates/core/src/lib.rs").is_file());
    assert!(dest.join("crates/core0/Cargo.toml").is_file());
    assert!(dest.join("crates/core1/Cargo.toml").is_file());
    assert!(dest.join(".vscode/settings.json").is_file());

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Created workspace project"), "{stdout}");
    assert!(stdout.contains("cargo test"), "{stdout}");
    assert!(stdout.contains("cargo build-fw"), "{stdout}");
}
