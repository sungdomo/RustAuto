use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn unique_temp_dir(tag: &str) -> PathBuf {
    let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "cargo_rustauto_new_cli_test_{}_{}_{}",
        std::process::id(),
        id,
        tag
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn new_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cargo-rustauto-new")
}

#[test]
fn cli_fails_closed_on_missing_prefix_and_allows_explicit_opt_in() {
    let base = unique_temp_dir("fail_closed_cli");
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

    let _ = fs::remove_dir_all(&base);
}
