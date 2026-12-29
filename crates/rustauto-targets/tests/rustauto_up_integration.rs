use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rustauto_targets::self_test::generate_manifest_file;
use rustauto_targets::temp_fs::PrivateTempDir;

fn rustauto_up_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-up")
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod 0755");
}

fn create_mock_rustup(bin_dir: &Path, state_dir: &Path) {
    fs::create_dir_all(bin_dir).expect("create mock bin dir");
    fs::create_dir_all(state_dir).expect("create mock state dir");
    let script = r#"#!/bin/sh
set -eu
state="${MOCK_RUSTUP_STATE:?}"
if [ "${1:-}" = "--version" ]; then
  echo "rustup 1.27.0 (mock)"
  exit 0
fi
if [ "$1" = "toolchain" ] && [ "$2" = "link" ]; then
  printf '%s' "$4" > "${state}/$3"
elif [ "$1" = "toolchain" ] && [ "$2" = "uninstall" ]; then
  rm -f "${state}/$3"
elif [ "$1" = "toolchain" ] && [ "$2" = "list" ]; then
  for f in "${state}"/*; do
    [ -e "$f" ] || continue
    basename "$f"
  done | sort
else
  echo "unexpected rustup args: $*" >&2
  exit 2
fi
"#;
    write_executable(&bin_dir.join("rustup"), script);
}

fn create_synthetic_archive_dir(archive_dir: &Path, version: &str) {
    let tc_dir = archive_dir.join("toolchain");
    let bin_dir = tc_dir.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin dir");
    fs::create_dir_all(tc_dir.join("lib")).expect("create lib dir");

    write_executable(
        &bin_dir.join("rustc"),
        &format!("#!/bin/sh\necho \"rustc {version} $*\"\n"),
    );
    write_executable(
        &bin_dir.join("cargo"),
        &format!("#!/bin/sh\necho \"cargo {version} $*\"\n"),
    );
    // Copy the real rustauto-up binary so persistent installation & post-delete execution work.
    let dst_up = bin_dir.join("rustauto-up");
    fs::copy(rustauto_up_bin(), &dst_up).expect("copy rustauto-up binary");
    fs::set_permissions(&dst_up, fs::Permissions::from_mode(0o755)).expect("chmod rustauto-up");

    fs::write(
        tc_dir
            .join("lib")
            .join(format!("librustc_driver-{version}.so")),
        format!("driver-{version}\n"),
    )
    .expect("write dummy driver");

    let metadata = format!(
        "Product: RustAuto Compiler Distribution\nVersion: {version}\nRust_Baseline: 1.101.0\n"
    );
    fs::write(archive_dir.join("BUILD_METADATA.txt"), &metadata).expect("write top metadata");
    fs::write(tc_dir.join("BUILD_METADATA.txt"), &metadata).expect("write tc metadata");

    let sbom = format!("{{\"spdxVersion\":\"SPDX-2.3\",\"name\":\"rustauto-{version}\"}}\n");
    fs::write(archive_dir.join("SBOM.spdx.json"), &sbom).expect("write top sbom");
    fs::write(tc_dir.join("SBOM.spdx.json"), &sbom).expect("write tc sbom");

    generate_manifest_file(archive_dir, &archive_dir.join("MANIFEST.sha256"))
        .expect("generate archive MANIFEST.sha256");
}

fn run_up(
    bin: &Path,
    args: &[&str],
    home: &Path,
    cwd: &Path,
    extra_path: Option<&Path>,
    rustup_state: Option<&Path>,
) -> Output {
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(cwd).env("RUSTAUTO_HOME", home);
    if let Some(p) = extra_path {
        let cur_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
        cmd.env("PATH", format!("{}:{cur_path}", p.display()));
    }
    if let Some(state) = rustup_state {
        cmd.env("MOCK_RUSTUP_STATE", state);
    }
    cmd.output().expect("spawn rustauto-up")
}

#[test]
fn cli_help_version_and_invalid_usage() {
    let out = Command::new(rustauto_up_bin())
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("rustauto-up [--home <dir>] <command>"));
    for sub in [
        "list",
        "activate",
        "rollback",
        "verify",
        "uninstall",
        "which",
        "run",
        "install",
        "archive",
    ] {
        assert!(stdout.contains(sub), "help missing subcommand {sub}");
    }

    let ver = Command::new(rustauto_up_bin())
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).starts_with("rustauto-up "));

    let bad = Command::new(rustauto_up_bin())
        .arg("--unknown-flag")
        .output()
        .expect("run --unknown-flag");
    assert!(!bad.status.success());
}

#[test]
fn post_delete_lifecycle_manifests_and_offline_roundtrip() {
    let _root_guard = PrivateTempDir::new("rustauto-up-integ-lifecycle").expect("create temp dir");
    let root = _root_guard.path().to_path_buf();
    let home = root.join("rustauto-home");
    let mock_bin = root.join("mock-bin");
    let rustup_state = root.join("rustup-state");
    create_mock_rustup(&mock_bin, &rustup_state);

    let archive_030 = root.join("rustauto-0.3.0-linux-x86_64");
    let archive_040 = root.join("rustauto-0.4.0-linux-x86_64");
    create_synthetic_archive_dir(&archive_030, "0.3.0");
    create_synthetic_archive_dir(&archive_040, "0.4.0");

    // 1. Install 0.3.0 and 0.4.0 with --link, then delete both source archives.
    let bin = Path::new(rustauto_up_bin());
    let p1 = run_up(
        bin,
        &["install", archive_030.to_str().unwrap(), "--link"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        p1.status.success(),
        "install 0.3.0 failed: {}",
        String::from_utf8_lossy(&p1.stderr)
    );

    let p2 = run_up(
        bin,
        &["install", archive_040.to_str().unwrap(), "--link"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        p2.status.success(),
        "install 0.4.0 failed: {}",
        String::from_utf8_lossy(&p2.stderr)
    );

    // Delete the extracted archives to simulate post-delete usage.
    fs::remove_dir_all(&archive_030).expect("delete archive 0.3.0");
    fs::remove_dir_all(&archive_040).expect("delete archive 0.4.0");

    // Persistent binary must exist at ${RUSTAUTO_HOME}/bin/rustauto-up.
    let persistent_up = home.join("bin").join("rustauto-up");
    assert!(persistent_up.is_file());

    // 2. Lifecycle via persistent binary: list, verify, rollback, activate.
    let lst = run_up(
        &persistent_up,
        &["list"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(lst.status.success());
    let lst_out = String::from_utf8_lossy(&lst.stdout);
    assert!(lst_out.contains("* 0.4.0 (active)"));
    assert!(lst_out.contains("  0.3.0"));

    let ver_ok = run_up(
        &persistent_up,
        &["verify"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        ver_ok.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&ver_ok.stderr)
    );

    // 3. Project manifest resolution: rustauto.toml and rust-toolchain.toml fallback.
    let proj_toml = root.join("proj-toml");
    let proj_toml_sub = proj_toml.join("crates").join("ecu");
    fs::create_dir_all(&proj_toml_sub).expect("create proj-toml subdir");
    fs::write(proj_toml.join("rustauto.toml"), "version = \"0.3.0\"\n")
        .expect("write rustauto.toml");

    let which_toml = run_up(
        &persistent_up,
        &["which", "rustc"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(which_toml.status.success());
    assert_eq!(
        String::from_utf8_lossy(&which_toml.stdout).trim(),
        home.join("toolchains/0.3.0/bin/rustc").to_string_lossy()
    );

    let run_toml = run_up(
        &persistent_up,
        &["run", "rustc", "--version", "-C", "opt-level=2"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(run_toml.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_toml.stdout).trim(),
        "rustc 0.3.0 --version -C opt-level=2"
    );

    // Explicit --toolchain overrides rustauto.toml.
    let run_override = run_up(
        &persistent_up,
        &["run", "--toolchain", "0.4.0", "rustc", "--version"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(run_override.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_override.stdout).trim(),
        "rustc 0.4.0 --version"
    );

    // rust-toolchain.toml fallback.
    let proj_rt = root.join("proj-rt");
    let proj_rt_sub = proj_rt.join("src");
    fs::create_dir_all(&proj_rt_sub).expect("create proj-rt subdir");
    fs::write(
        proj_rt.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"rustauto-0.3.0\"\n",
    )
    .expect("write rust-toolchain.toml");

    let which_rt = run_up(
        &persistent_up,
        &["which", "cargo"],
        &home,
        &proj_rt_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(which_rt.status.success());
    assert_eq!(
        String::from_utf8_lossy(&which_rt.stdout).trim(),
        home.join("toolchains/0.3.0/bin/cargo").to_string_lossy()
    );

    // 4. Offline archive export + reinstall round-trip in isolated RUSTAUTO_HOME.
    let bundle_path = root.join("exported-0.4.0.tar.gz");
    let arch = run_up(
        &persistent_up,
        &[
            "archive",
            "0.4.0",
            "--output",
            bundle_path.to_str().unwrap(),
        ],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        arch.status.success(),
        "archive failed: {}",
        String::from_utf8_lossy(&arch.stderr)
    );
    assert!(bundle_path.is_file());

    let airgapped_home = root.join("airgapped-home");
    let reinst = run_up(
        &persistent_up,
        &["install", bundle_path.to_str().unwrap()],
        &airgapped_home,
        &root,
        None,
        None,
    );
    assert!(
        reinst.status.success(),
        "offline reinstall failed: {}",
        String::from_utf8_lossy(&reinst.stderr)
    );
    let ag_tc = airgapped_home.join("toolchains").join("0.4.0");
    assert!(ag_tc.join("BUILD_METADATA.txt").is_file());
    assert!(ag_tc.join("SBOM.spdx.json").is_file());
    assert!(ag_tc.join("MANIFEST.sha256").is_file());
    assert!(airgapped_home.join("bin").join("rustauto-up").is_file());

    let ag_verify = run_up(
        &airgapped_home.join("bin").join("rustauto-up"),
        &["verify"],
        &airgapped_home,
        &root,
        None,
        None,
    );
    assert!(
        ag_verify.status.success(),
        "airgapped verify failed: {}",
        String::from_utf8_lossy(&ag_verify.stderr)
    );

    // 5. Rollback, activate, and uninstall (persistent binary survives uninstalling active).
    let rb = run_up(
        &persistent_up,
        &["rollback"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(rb.status.success());
    assert_eq!(
        fs::read_link(home.join("current")).unwrap(),
        PathBuf::from("toolchains/0.3.0")
    );
    assert_eq!(
        fs::read_to_string(rustup_state.join("rustauto")).unwrap(),
        home.join("toolchains/0.3.0").to_string_lossy()
    );

    let act = run_up(
        &persistent_up,
        &["activate", "0.4.0"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(act.status.success());
    assert_eq!(
        fs::read_link(home.join("current")).unwrap(),
        PathBuf::from("toolchains/0.4.0")
    );

    let un_active = run_up(
        &persistent_up,
        &["uninstall", "0.4.0"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(un_active.status.success());
    assert!(!home.join("toolchains/0.4.0").exists());
    assert!(!rustup_state.join("rustauto-0.4.0").exists());
    assert!(persistent_up.is_file());
}

#[test]
fn install_rejects_corrupted_archive_without_modifying_target() {
    let _root_guard = PrivateTempDir::new("rustauto-up-integ-corrupt").expect("create temp dir");
    let root = _root_guard.path().to_path_buf();
    let home = root.join("rustauto-home");
    let archive_ok = root.join("rustauto-0.4.0-ok");
    create_synthetic_archive_dir(&archive_ok, "0.4.0");

    let bin = Path::new(rustauto_up_bin());
    let ok = run_up(
        bin,
        &["install", archive_ok.to_str().unwrap()],
        &home,
        &root,
        None,
        None,
    );
    assert!(ok.status.success());

    let sentinel = home.join("toolchains/0.4.0/SENTINEL");
    fs::write(&sentinel, "intact").expect("write sentinel");

    // Tamper with a file inside a copy of the archive without updating MANIFEST.sha256.
    let archive_bad = root.join("rustauto-0.4.0-bad");
    create_synthetic_archive_dir(&archive_bad, "0.4.0");
    fs::write(archive_bad.join("toolchain/bin/rustc"), "corrupted\n").expect("tamper rustc");

    let bad = run_up(
        bin,
        &["install", archive_bad.to_str().unwrap()],
        &home,
        &root,
        None,
        None,
    );
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "intact");
}

#[test]
fn link_order_verify_exclusion_channel_alias_and_missing_rustup_preflight() {
    let root_guard = PrivateTempDir::new("rustauto-up-contracts").unwrap();
    let root = root_guard.path();
    let home = root.join("rustauto-home");
    let mock_bin = root.join("mock-bin");
    let rustup_state = root.join("rustup-state");
    create_mock_rustup(&mock_bin, &rustup_state);

    let archive_040 = root.join("rustauto-0.4.0-linux-x86_64");
    create_synthetic_archive_dir(&archive_040, "0.4.0");
    let bin = Path::new(rustauto_up_bin());

    // 1. verify rejects simultaneous <version> and --prefix with exit code 2.
    let bad_verify = Command::new(bin)
        .args(["verify", "0.4.0", "--prefix", "/tmp/nonexistent"])
        .env("RUSTAUTO_HOME", &home)
        .output()
        .expect("run verify");
    assert_eq!(bad_verify.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&bad_verify.stderr).contains("cannot specify both"),
        "stderr={}",
        String::from_utf8_lossy(&bad_verify.stderr)
    );

    // 2. install --link without rustup on PATH fails fast (exit code 1) and leaves home untouched.
    let no_rustup_path = root.join("empty-path");
    fs::create_dir_all(&no_rustup_path).expect("create empty-path");
    let missing_rustup = Command::new(bin)
        .args(["install", "--link", archive_040.to_str().unwrap()])
        .env("RUSTAUTO_HOME", &home)
        .env("PATH", &no_rustup_path)
        .output()
        .expect("run install without rustup");
    assert_eq!(missing_rustup.status.code(), Some(1));
    assert!(!home.exists());

    // 3. install --link custom <archive> (flag before positional) succeeds and links 'custom'.
    let inst = run_up(
        bin,
        &["install", "--link", "custom", archive_040.to_str().unwrap()],
        &home,
        root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        inst.status.success(),
        "install --link custom failed: {}",
        String::from_utf8_lossy(&inst.stderr)
    );
    assert_eq!(
        fs::read_to_string(rustup_state.join("custom")).unwrap(),
        home.join("toolchains/0.4.0").to_string_lossy()
    );

    // 4. activate --link custom2 0.4.0 (flag before positional) succeeds and links 'custom2'.
    let act = run_up(
        bin,
        &["activate", "--link", "custom2", "0.4.0"],
        &home,
        root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        act.status.success(),
        "activate --link custom2 failed: {}",
        String::from_utf8_lossy(&act.stderr)
    );
    assert_eq!(
        fs::read_to_string(rustup_state.join("custom2")).unwrap(),
        home.join("toolchains/0.4.0").to_string_lossy()
    );

    // 5. rustauto.toml with channel = "rustauto" resolves via `which` to active current symlink.
    let proj_alias = root.join("proj-alias");
    fs::create_dir_all(&proj_alias).expect("create proj-alias");
    fs::write(
        proj_alias.join("rustauto.toml"),
        "[toolchain]\nchannel = \"rustauto\"\n",
    )
    .expect("write rustauto.toml");
    let which_alias = run_up(
        bin,
        &["which", "rustc"],
        &home,
        &proj_alias,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        which_alias.status.success(),
        "which with channel=rustauto failed: {}",
        String::from_utf8_lossy(&which_alias.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&which_alias.stdout).trim(),
        fs::canonicalize(home.join("toolchains/0.4.0"))
            .unwrap()
            .join("bin/rustc")
            .to_string_lossy()
    );
}

fn pack_tar_gz(src_parent: &Path, dir_name: &str, out_archive: &Path) {
    let status = Command::new("tar")
        .args(["-czf"])
        .arg(out_archive)
        .arg("-C")
        .arg(src_parent)
        .arg(dir_name)
        .status()
        .expect("run tar -czf");
    assert!(status.success(), "tar -czf failed");
}

fn has_dot_temp_entries(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    fs::read_dir(dir)
        .expect("read dir")
        .filter_map(|e| e.ok())
        .any(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(".rustauto-"))
        })
}

#[test]
fn tarball_and_directory_install_preserve_metadata_and_clean_staging() {
    let root_guard = PrivateTempDir::new("rustauto-up-tar-dir-install").unwrap();
    let root = root_guard.path();
    let home = root.join("rustauto-home");
    let bin = Path::new(rustauto_up_bin());

    // Build an archive where BUILD_METADATA.txt and SBOM.spdx.json only exist at archive root
    // (not pre-copied inside toolchain/) to verify they are preserved during both tarball and dir installs.
    let pkg_name = "rustauto-0.4.0-linux-x86_64";
    let pkg_dir = root.join(pkg_name);
    create_synthetic_archive_dir(&pkg_dir, "0.4.0");
    fs::remove_file(pkg_dir.join("toolchain/BUILD_METADATA.txt")).expect("remove tc metadata");
    fs::remove_file(pkg_dir.join("toolchain/SBOM.spdx.json")).expect("remove tc sbom");
    generate_manifest_file(&pkg_dir, &pkg_dir.join("MANIFEST.sha256"))
        .expect("regenerate archive manifest");

    let tarball = root.join("rustauto-0.4.0.tar.gz");
    pack_tar_gz(root, pkg_name, &tarball);

    // 1. Managed tarball install.
    let inst_tar = run_up(
        bin,
        &["install", tarball.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(
        inst_tar.status.success(),
        "managed tarball install failed: {}",
        String::from_utf8_lossy(&inst_tar.stderr)
    );
    let managed_tc = home.join("toolchains/0.4.0");
    assert!(managed_tc.join("BUILD_METADATA.txt").is_file());
    assert!(managed_tc.join("SBOM.spdx.json").is_file());
    assert!(managed_tc.join("MANIFEST.sha256").is_file());
    assert!(
        !has_dot_temp_entries(&home.join("toolchains")),
        "leftover temporary directories in toolchains/"
    );
    let ver_managed = run_up(bin, &["verify", "0.4.0"], &home, root, None, None);
    assert!(
        ver_managed.status.success(),
        "verify managed tarball install failed: {}",
        String::from_utf8_lossy(&ver_managed.stderr)
    );

    // 2. --prefix tarball install.
    let custom_prefix = root.join("custom-prefix-parent").join("tc-0.4.0");
    let inst_prefix = run_up(
        bin,
        &[
            "install",
            tarball.to_str().unwrap(),
            "--prefix",
            custom_prefix.to_str().unwrap(),
        ],
        &home,
        root,
        None,
        None,
    );
    assert!(
        inst_prefix.status.success(),
        "--prefix tarball install failed: {}",
        String::from_utf8_lossy(&inst_prefix.stderr)
    );
    assert!(custom_prefix.join("BUILD_METADATA.txt").is_file());
    assert!(custom_prefix.join("SBOM.spdx.json").is_file());
    assert!(
        !has_dot_temp_entries(custom_prefix.parent().unwrap()),
        "leftover temporary directories in prefix parent"
    );
    let ver_prefix = run_up(
        bin,
        &["verify", "--prefix", custom_prefix.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(
        ver_prefix.status.success(),
        "verify --prefix tarball install failed: {}",
        String::from_utf8_lossy(&ver_prefix.stderr)
    );

    // 3. Directory install leaves source directory untouched and passes verify.
    let dir_home = root.join("dir-home");
    let orig_manifest = fs::read(pkg_dir.join("MANIFEST.sha256")).expect("read orig manifest");
    let inst_dir = run_up(
        bin,
        &["install", pkg_dir.to_str().unwrap()],
        &dir_home,
        root,
        None,
        None,
    );
    assert!(
        inst_dir.status.success(),
        "directory install failed: {}",
        String::from_utf8_lossy(&inst_dir.stderr)
    );
    assert!(
        !pkg_dir.join("toolchain/BUILD_METADATA.txt").exists(),
        "directory install mutated source_abs"
    );
    assert!(
        !pkg_dir.join("toolchain/MANIFEST.sha256").exists(),
        "directory install wrote MANIFEST.sha256 into source_abs"
    );
    assert_eq!(
        fs::read(pkg_dir.join("MANIFEST.sha256")).expect("re-read orig manifest"),
        orig_manifest
    );
    assert!(
        dir_home
            .join("toolchains/0.4.0/BUILD_METADATA.txt")
            .is_file()
    );
    assert!(dir_home.join("toolchains/0.4.0/SBOM.spdx.json").is_file());
    let ver_dir = run_up(bin, &["verify", "0.4.0"], &dir_home, root, None, None);
    assert!(
        ver_dir.status.success(),
        "verify directory install failed: {}",
        String::from_utf8_lossy(&ver_dir.stderr)
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn install_rejects_corrupted_tarball_without_modifying_target() {
    let root_guard = PrivateTempDir::new("rustauto-up-corrupt-tar").unwrap();
    let root = root_guard.path();
    let home = root.join("rustauto-home");
    let bin = Path::new(rustauto_up_bin());

    let ok_name = "rustauto-0.4.0-ok";
    let ok_dir = root.join(ok_name);
    create_synthetic_archive_dir(&ok_dir, "0.4.0");
    let ok_tar = root.join("ok.tar.gz");
    pack_tar_gz(root, ok_name, &ok_tar);

    let ok = run_up(
        bin,
        &["install", ok_tar.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(ok.status.success());

    let sentinel = home.join("toolchains/0.4.0/SENTINEL");
    fs::write(&sentinel, "intact-tar").expect("write sentinel");

    let bad_name = "rustauto-0.4.0-bad";
    let bad_dir = root.join(bad_name);
    create_synthetic_archive_dir(&bad_dir, "0.4.0");
    fs::write(bad_dir.join("toolchain/bin/rustc"), "corrupted-tar\n").expect("tamper rustc");
    let bad_tar = root.join("bad.tar.gz");
    pack_tar_gz(root, bad_name, &bad_tar);

    let bad = run_up(
        bin,
        &["install", bad_tar.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "intact-tar");
    assert!(
        !has_dot_temp_entries(&home.join("toolchains")),
        "failed tarball install left temporary directory behind"
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn archive_readonly_parent_fallback_and_byte_identical_manifest_roundtrip() {
    let root_guard = PrivateTempDir::new("rustauto-up-archive-roundtrip").unwrap();
    let root = root_guard.path();
    let home = root.join("rustauto-home");
    let bin = Path::new(rustauto_up_bin());

    let pkg_dir = root.join("rustauto-0.4.0-src");
    create_synthetic_archive_dir(&pkg_dir, "0.4.0");
    let inst = run_up(
        bin,
        &["install", pkg_dir.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(
        inst.status.success(),
        "initial install failed: {}",
        String::from_utf8_lossy(&inst.stderr)
    );

    // Add an extra unindexed regular file inside the installed toolchain to verify
    // archive manifest generation hashes files absent from source_dir/MANIFEST.sha256.
    let installed_tc = home.join("toolchains/0.4.0");
    fs::write(
        installed_tc.join("EXTRA_NOTE.txt"),
        "unindexed extra file\n",
    )
    .expect("write extra file");

    // 1. Archive with writable toolchains/ parent (hardlink staging path).
    let bundle1 = root.join("bundle-writable.tar.gz");
    let arch1 = run_up(
        bin,
        &["archive", "0.4.0", "--output", bundle1.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );
    assert!(
        arch1.status.success(),
        "archive (writable parent) failed: {}",
        String::from_utf8_lossy(&arch1.stderr)
    );
    assert!(!has_dot_temp_entries(&home.join("toolchains")));

    // Verify tar archive does not emit hardlink records between root and toolchain/ metadata.
    let tar_list = Command::new("tar")
        .args(["-tvzf"])
        .arg(&bundle1)
        .output()
        .expect("run tar -tvzf");
    assert!(tar_list.status.success());
    let tar_listing = String::from_utf8_lossy(&tar_list.stdout);
    assert!(
        !tar_listing.contains(" link to "),
        "archive unexpectedly contains tar hardlink records:\n{tar_listing}"
    );

    // Extract bundle1 and verify its MANIFEST.sha256 is byte-identical to generate_manifest_file.
    let extract1 = root.join("extract1");
    fs::create_dir_all(&extract1).expect("create extract1");
    let untar1 = Command::new("tar")
        .args(["-xzf"])
        .arg(&bundle1)
        .arg("-C")
        .arg(&extract1)
        .status()
        .expect("extract bundle1");
    assert!(untar1.success());
    let extracted_pkg1 = extract1.join("rustauto-0.4.0-offline");
    let archive_manifest_bytes =
        fs::read(extracted_pkg1.join("MANIFEST.sha256")).expect("read archive manifest");
    let expected_manifest_path = root.join("expected.MANIFEST.sha256");
    generate_manifest_file(&extracted_pkg1, &expected_manifest_path)
        .expect("generate reference manifest");
    let expected_manifest_bytes =
        fs::read(&expected_manifest_path).expect("read reference manifest");
    assert_eq!(
        archive_manifest_bytes, expected_manifest_bytes,
        "archive MANIFEST.sha256 is not byte-identical to generate_manifest_file"
    );
    assert!(
        String::from_utf8_lossy(&archive_manifest_bytes).contains("./toolchain/EXTRA_NOTE.txt"),
        "archive MANIFEST.sha256 missing unindexed file EXTRA_NOTE.txt"
    );

    // Reinstall bundle1 into a second home, re-archive, and confirm byte-identical MANIFEST.sha256.
    let home2 = root.join("rustauto-home-2");
    let reinst = run_up(
        bin,
        &["install", bundle1.to_str().unwrap()],
        &home2,
        root,
        None,
        None,
    );
    assert!(
        reinst.status.success(),
        "reinstall failed: {}",
        String::from_utf8_lossy(&reinst.stderr)
    );
    let ver2 = run_up(bin, &["verify", "0.4.0"], &home2, root, None, None);
    assert!(
        ver2.status.success(),
        "verify after reinstall failed: {}",
        String::from_utf8_lossy(&ver2.stderr)
    );
    let bundle2 = root.join("bundle-roundtrip.tar.gz");
    let arch2 = run_up(
        bin,
        &["archive", "0.4.0", "--output", bundle2.to_str().unwrap()],
        &home2,
        root,
        None,
        None,
    );
    assert!(
        arch2.status.success(),
        "roundtrip archive failed: {}",
        String::from_utf8_lossy(&arch2.stderr)
    );
    let extract2 = root.join("extract2");
    fs::create_dir_all(&extract2).expect("create extract2");
    assert!(
        Command::new("tar")
            .args(["-xzf"])
            .arg(&bundle2)
            .arg("-C")
            .arg(&extract2)
            .status()
            .expect("extract bundle2")
            .success()
    );
    assert_eq!(
        fs::read(extract2.join("rustauto-0.4.0-offline/MANIFEST.sha256"))
            .expect("read roundtrip manifest"),
        archive_manifest_bytes,
        "roundtrip MANIFEST.sha256 drifted"
    );

    // 2. Read-only toolchains/ parent directory fallback in cmd_archive.
    let toolchains_dir = home.join("toolchains");
    let orig_tc_perms = fs::metadata(&toolchains_dir)
        .expect("stat toolchains")
        .permissions();
    let mut ro_perms = orig_tc_perms.clone();
    ro_perms.set_mode(0o555);
    fs::set_permissions(&toolchains_dir, ro_perms).expect("chmod 0555 toolchains");

    let bundle_ro = root.join("bundle-readonly-parent.tar.gz");
    let arch_ro = run_up(
        bin,
        &["archive", "0.4.0", "--output", bundle_ro.to_str().unwrap()],
        &home,
        root,
        None,
        None,
    );

    // Always restore permissions before asserting so cleanup succeeds.
    fs::set_permissions(&toolchains_dir, orig_tc_perms).expect("restore toolchains perms");

    assert!(
        arch_ro.status.success(),
        "archive with read-only parent fallback failed: {}",
        String::from_utf8_lossy(&arch_ro.stderr)
    );
    let extract_ro = root.join("extract-ro");
    fs::create_dir_all(&extract_ro).expect("create extract-ro");
    assert!(
        Command::new("tar")
            .args(["-xzf"])
            .arg(&bundle_ro)
            .arg("-C")
            .arg(&extract_ro)
            .status()
            .expect("extract bundle_ro")
            .success()
    );
    assert_eq!(
        fs::read(extract_ro.join("rustauto-0.4.0-offline/MANIFEST.sha256"))
            .expect("read ro manifest"),
        archive_manifest_bytes
    );

    let _ = fs::remove_dir_all(root);
}
