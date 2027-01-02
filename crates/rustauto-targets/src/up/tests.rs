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
        parse_rust_toolchain_manifest("[toolchain]\nchannel = \"rustauto-0.4.0\"\n", rt).unwrap(),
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
        if self.fail_unlink.as_deref() == Some(name) || self.fail_unlink.as_deref() == Some("*") {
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

#[cfg(unix)]
#[test]
fn cmd_archive_ignores_preexisting_predictable_temp_symlinks() {
    use std::os::unix::fs::symlink;

    let base = PrivateTempDir::new("rustauto-up-archive-tmp-sym").unwrap();
    let home = RustAutoHome::from_root(base.path().join("home"));
    let src_dir = home.toolchain_dir("0.4.0");
    fs::create_dir_all(src_dir.join("bin")).unwrap();
    fs::write(src_dir.join("bin").join("tool"), b"#!/bin/sh\nexit 0\n").unwrap();
    fs::write(
        src_dir.join("BUILD_METADATA.txt"),
        b"Product: RustAuto Compiler Distribution\nVersion: 0.4.0\n",
    )
    .unwrap();
    generate_manifest_file(&src_dir, &src_dir.join("MANIFEST.sha256")).unwrap();

    let out_dir = base.path().join("shared_out");
    fs::create_dir_all(&out_dir).unwrap();
    let out_tar = out_dir.join("bundle.tar.gz");
    let victim = base.path().join("victim.txt");
    fs::write(&victim, b"CANARY-UNTOUCHED\n").unwrap();

    let pid = std::process::id();
    for seq in 0..=8 {
        let predictable = out_dir.join(format!(".bundle.tar.gz.tmp.{pid}.{seq}"));
        symlink(&victim, &predictable).unwrap();
    }

    let msg = cmd_archive(&home, Some("0.4.0"), &out_tar).expect("cmd_archive should succeed");
    assert!(
        msg.contains("Exported offline archive"),
        "unexpected message: {msg}"
    );

    let out_meta = fs::symlink_metadata(&out_tar).expect("stat output archive");
    assert!(
        out_meta.file_type().is_file() && !out_meta.file_type().is_symlink(),
        "expected regular archive file at {}",
        out_tar.display()
    );
    let archive_bytes = fs::read(&out_tar).expect("read archive");
    assert!(
        archive_bytes.starts_with(&[0x1f, 0x8b]),
        "expected gzip header in output archive"
    );
    assert_eq!(
        fs::read(&victim).expect("read victim"),
        b"CANARY-UNTOUCHED\n",
        "victim canary file must remain untouched"
    );
}

#[cfg(unix)]
#[test]
fn resolve_compressor_selects_pigz_only_when_enabled_and_available() {
    let base = PrivateTempDir::new("rustauto-up-compressor-sel").unwrap();
    let bin_dir = base.path().join("bin");
    let fake_pigz = bin_dir.join("pigz");
    write_exec(&fake_pigz, "#!/bin/sh\nexec gzip \"$@\"\n");

    let empty_dir = base.path().join("empty");
    fs::create_dir_all(&empty_dir).unwrap();

    // Enabled + pigz in PATH -> Pigz
    assert_eq!(
        resolve_compressor(Some(OsStr::new("1")), Some(bin_dir.as_os_str()), 4),
        ArchiveCompressor::Pigz {
            bin: fake_pigz.clone(),
            threads: 4,
        }
    );

    // Zero threads clamps to 1
    assert_eq!(
        resolve_compressor(Some(OsStr::new("1")), Some(bin_dir.as_os_str()), 0),
        ArchiveCompressor::Pigz {
            bin: fake_pigz,
            threads: 1,
        }
    );

    // Unset or "0" -> Gzip even when pigz is in PATH
    assert_eq!(
        resolve_compressor(None, Some(bin_dir.as_os_str()), 4),
        ArchiveCompressor::Gzip
    );
    assert_eq!(
        resolve_compressor(Some(OsStr::new("0")), Some(bin_dir.as_os_str()), 4),
        ArchiveCompressor::Gzip
    );

    // Enabled but pigz absent from PATH -> Gzip
    assert_eq!(
        resolve_compressor(Some(OsStr::new("1")), Some(empty_dir.as_os_str()), 4),
        ArchiveCompressor::Gzip
    );
    assert_eq!(
        resolve_compressor(Some(OsStr::new("1")), None, 4),
        ArchiveCompressor::Gzip
    );
}

#[cfg(unix)]
#[test]
fn resolve_decompressor_uses_pigz_for_gzip_archives_and_falls_back() {
    let base = PrivateTempDir::new("rustauto-up-decomp-sel").unwrap();
    let bin_dir = base.path().join("bin");
    let fake_pigz = bin_dir.join("pigz");
    write_exec(&fake_pigz, "#!/bin/sh\nexec gzip \"$@\"\n");

    let empty_dir = base.path().join("empty");
    fs::create_dir_all(&empty_dir).unwrap();

    let gz_file = base.path().join("bundle.tar.gz");
    fs::write(&gz_file, [0x1f, 0x8b, 0x08, 0x00]).unwrap();

    let plain_tar = base.path().join("bundle.tar");
    fs::write(&plain_tar, b"not-gzip-header").unwrap();

    // Default (unset) and "1" use pigz for gzip archives when in PATH
    assert_eq!(
        resolve_decompressor(&gz_file, None, Some(bin_dir.as_os_str())),
        Some(fake_pigz.clone())
    );
    assert_eq!(
        resolve_decompressor(&gz_file, Some(OsStr::new("1")), Some(bin_dir.as_os_str())),
        Some(fake_pigz)
    );

    // Explicit RUSTAUTO_USE_PIGZ=0 falls back to tar -xf
    assert_eq!(
        resolve_decompressor(&gz_file, Some(OsStr::new("0")), Some(bin_dir.as_os_str())),
        None
    );

    // Missing pigz in PATH falls back to tar -xf
    assert_eq!(
        resolve_decompressor(&gz_file, Some(OsStr::new("1")), Some(empty_dir.as_os_str())),
        None
    );

    // Non-gzip file falls back to tar -xf
    assert_eq!(
        resolve_decompressor(&plain_tar, None, Some(bin_dir.as_os_str())),
        None
    );
}

#[cfg(unix)]
#[test]
fn pack_and_extract_invoke_pigz_when_selected_and_fallback_to_gzip_tar() {
    let base = PrivateTempDir::new("rustauto-up-pigz-roundtrip").unwrap();
    let stage_root = base.path().join("stage");
    let pkg_dir = stage_root.join("pkg");
    create_minimal_pkg_dir(&pkg_dir, "0.4.0");
    write_manifest_for_regular_files(&pkg_dir);

    let bin_dir = base.path().join("bin");
    let log_file = base.path().join("pigz.log");
    let fake_pigz = bin_dir.join("pigz");
    write_exec(
        &fake_pigz,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\nif [ \"$1\" = \"-d\" ]; then\n  exec gzip -d\nfi\nexec gzip -n\n",
            log_file.display()
        ),
    );

    let empty_dir = base.path().join("empty");
    fs::create_dir_all(&empty_dir).unwrap();

    // 1. Pack with RUSTAUTO_USE_PIGZ=1 + fake pigz on PATH
    let pigz_archive = base.path().join("with-pigz.tar.gz");
    let out_file = File::create(&pigz_archive).unwrap();
    pack_deterministic_tar_gz_with(
        &stage_root,
        "pkg",
        "1700000000",
        out_file,
        Some(OsStr::new("1")),
        Some(bin_dir.as_os_str()),
        3,
    )
    .expect("pack with pigz should succeed");

    // 2. Pack with RUSTAUTO_USE_PIGZ unset -> must use gzip -n and be deterministic
    let gzip_archive_a = base.path().join("with-gzip-a.tar.gz");
    pack_deterministic_tar_gz_with(
        &stage_root,
        "pkg",
        "1700000000",
        File::create(&gzip_archive_a).unwrap(),
        None,
        Some(bin_dir.as_os_str()),
        3,
    )
    .expect("pack with default gzip should succeed");

    let gzip_archive_b = base.path().join("with-gzip-b.tar.gz");
    pack_deterministic_tar_gz_with(
        &stage_root,
        "pkg",
        "1700000000",
        File::create(&gzip_archive_b).unwrap(),
        Some(OsStr::new("1")),
        Some(empty_dir.as_os_str()),
        3,
    )
    .expect("pack with gzip fallback should succeed");

    assert_eq!(
        fs::read(&gzip_archive_a).unwrap(),
        fs::read(&gzip_archive_b).unwrap(),
        "default pack and pigz-missing fallback must match gzip -n byte-for-byte"
    );

    // 3. Extract with fake pigz on PATH (via tar -I <pigz>)
    let extract_pigz = base.path().join("extract-pigz");
    fs::create_dir_all(&extract_pigz).unwrap();
    extract_archive_with(
        &pigz_archive,
        &extract_pigz,
        None,
        Some(bin_dir.as_os_str()),
    )
    .expect("extract with pigz should succeed");
    assert!(
        extract_pigz
            .join("pkg")
            .join("BUILD_METADATA.txt")
            .is_file()
    );

    // 4. Extract with empty PATH (fallback to tar -xf)
    let extract_tar = base.path().join("extract-tar");
    fs::create_dir_all(&extract_tar).unwrap();
    extract_archive_with(
        &gzip_archive_a,
        &extract_tar,
        None,
        Some(empty_dir.as_os_str()),
    )
    .expect("extract with tar fallback should succeed");
    assert!(extract_tar.join("pkg").join("BUILD_METADATA.txt").is_file());

    let log = fs::read_to_string(&log_file).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines.len(),
        2,
        "expected exactly 2 pigz invocations (pack + extract), got: {lines:?}"
    );
    assert_eq!(lines[0], "-n -p 3");
    assert_eq!(lines[1], "-d");
}

#[cfg(unix)]
#[test]
fn extract_archive_handles_multiblock_trailing_zero_padding_without_sigpipe() {
    let base = PrivateTempDir::new("rustauto-up-multiblock-tar").unwrap();
    let stage_root = base.path().join("stage");
    let pkg_dir = stage_root.join("pkg");
    create_minimal_pkg_dir(&pkg_dir, "0.4.0");

    // Create a tar stream with substantial trailing zero padding after EOF blocks,
    // which causes GNU tar to close stdin early and triggers SIGPIPE in `pigz -dc | tar -xf -`.
    let raw_tar = base.path().join("padded.tar");
    let status = Command::new("tar")
        .arg("-cf")
        .arg(&raw_tar)
        .arg("-C")
        .arg(&stage_root)
        .arg("pkg")
        .status()
        .expect("tar -cf should run");
    assert!(status.success(), "tar -cf failed");

    let mut tar_bytes = fs::read(&raw_tar).unwrap();
    tar_bytes.extend(vec![0u8; 512 * 1024]);
    fs::write(&raw_tar, &tar_bytes).unwrap();

    let gz_archive = base.path().join("padded.tar.gz");
    let gz_out = Command::new("gzip")
        .arg("-c")
        .arg(&raw_tar)
        .output()
        .expect("gzip -c should run");
    assert!(gz_out.status.success(), "gzip -c failed");
    fs::write(&gz_archive, &gz_out.stdout).unwrap();

    let bin_dir = base.path().join("bin");
    let fake_pigz = bin_dir.join("pigz");
    write_exec(&fake_pigz, "#!/bin/sh\nexec gzip \"$@\"\n");

    let extract_dir = base.path().join("out");
    fs::create_dir_all(&extract_dir).unwrap();
    extract_archive_with(
        &gz_archive,
        &extract_dir,
        Some(OsStr::new("1")),
        Some(bin_dir.as_os_str()),
    )
    .expect("tar -I <pigz> must not fail with SIGPIPE on trailing zero blocks");
    assert!(extract_dir.join("pkg").join("BUILD_METADATA.txt").is_file());
}
