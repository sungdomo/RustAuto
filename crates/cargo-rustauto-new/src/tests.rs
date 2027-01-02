use super::scaffold::*;
use super::*;
use rustauto_targets::Architecture;
use rustauto_targets::catalog::{TARGET_CATALOG, lookup_target};
use rustauto_targets::temp_fs::PrivateTempDir;
use rustauto_targets::toolchain::{ToolchainDiscoveryContext, ToolchainDiscoveryError};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

fn make_mock_prefix(root: &Path) -> PathBuf {
    let prefix = root.join("prefix");
    let share = prefix.join("share").join("rustauto");
    fs::create_dir_all(prefix.join("bin")).unwrap();
    fs::create_dir_all(share.join("bsp").join("common")).unwrap();
    fs::create_dir_all(share.join("bsp").join("tricore-tc3xx")).unwrap();
    fs::create_dir_all(share.join("bsp").join("tricore-tc4xx")).unwrap();
    fs::create_dir_all(share.join("bsp").join("rh850-u2x")).unwrap();
    fs::create_dir_all(share.join("cmake")).unwrap();
    fs::create_dir_all(share.join("qualification")).unwrap();
    fs::create_dir_all(share.join("crates").join("rustauto-cc").join("src")).unwrap();
    fs::write(
        share.join("crates").join("rustauto-cc").join("Cargo.toml"),
        "[package]\nname = \"rustauto-cc\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        share
            .join("crates")
            .join("rustauto-cc")
            .join("src")
            .join("lib.rs"),
        "// mock\n",
    )
    .unwrap();
    fs::create_dir_all(share.join("crates").join("rustauto-bmhd").join("src")).unwrap();
    fs::write(
        share
            .join("crates")
            .join("rustauto-bmhd")
            .join("Cargo.toml"),
        "[package]\nname = \"rustauto-bmhd\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        share
            .join("crates")
            .join("rustauto-bmhd")
            .join("src")
            .join("lib.rs"),
        "// mock\n",
    )
    .unwrap();
    for hal_crate in ["rustauto-tricore", "rustauto-rh850"] {
        fs::create_dir_all(share.join("crates").join(hal_crate).join("src")).unwrap();
        fs::write(
            share.join("crates").join(hal_crate).join("Cargo.toml"),
            format!("[package]\nname = \"{hal_crate}\"\nversion = \"0.4.0\"\nedition = \"2024\"\n\n[features]\nbringup-flash = []\nbringup-flash-smp = []\n"),
        )
        .unwrap();
        fs::write(
            share
                .join("crates")
                .join(hal_crate)
                .join("src")
                .join("lib.rs"),
            "// mock\n",
        )
        .unwrap();
    }
    fs::write(
        share.join("bsp").join("tricore-tc3xx").join("start.s"),
        ".globl _start\n",
    )
    .unwrap();
    fs::write(
        share.join("bsp").join("tricore-tc3xx").join("memory.x"),
        "MEMORY {}\n",
    )
    .unwrap();
    prefix
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn parses_cargo_subcommand_and_direct_invocations() {
    let args = svec(&[
        "rustauto-new",
        "my-ecu",
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--template",
        "nostd",
        "--board",
        "silicon",
    ]);
    let CliAction::Run(cfg) = parse_cli_args(&args).unwrap() else {
        panic!("expected Run action");
    };
    assert_eq!(cfg.project_dir, PathBuf::from("my-ecu"));
    assert_eq!(
        cfg.target.as_deref(),
        Some("tricore-tc162-unknown-none-eabi")
    );
    assert_eq!(cfg.template, TemplateKind::NoStd);
    assert_eq!(cfg.board, Some(BoardMode::Silicon));

    let CliAction::Run(default_cfg) = parse_cli_args(&svec(&["my-ecu"])).unwrap() else {
        panic!("expected Run action");
    };
    assert_eq!(default_cfg.board, None);

    assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliAction::Help));
    assert_eq!(
        parse_cli_args(&svec(&["rustauto-new", "--version"])),
        Ok(CliAction::Version)
    );
}

#[test]
fn scaffolds_tc3xx_silicon_nostd_project_without_qemu_defaults() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "tc3xx_silicon").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let dest = root.join("my-ecu");

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).unwrap();
    assert_eq!(summary.package_name, "my-ecu");
    assert_eq!(summary.cpu, "tc37x");

    let cargo_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
    assert!(cargo_cfg.contains("bsp/tricore-tc3xx/memory.x"));
    assert!(!cargo_cfg.contains("qemu-testboard.x"));
    assert!(!cargo_cfg.contains("default.ld"));
    assert!(!cargo_cfg.contains("../../"));

    let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
    assert!(build_rs.contains("bsp/tricore-tc3xx/start.s"));
    assert!(!build_rs.contains("start_qemu.s"));

    let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
    assert!(settings.contains("tricore-tc162-unknown-none-eabi"));
    let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
    assert!(launch.contains("target/tricore-tc162-unknown-none-eabi/debug/my-ecu"));
    assert!(launch.contains("localhost:2331"));

    let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
    assert!(cmm.contains("my-ecu"));
    assert!(cmm.contains("TC377TP"));

    let gdb = fs::read_to_string(dest.join(".gdbinit")).unwrap();
    assert!(gdb.contains("localhost:2331"));
}

#[test]
fn scaffolds_rh850_c_ffi_with_prefix_and_vendor_crates() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rh850_c_ffi").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. Prefix-resolved rustauto-cc
    let dest_prefix = root.join("motor-ctrl");
    let cfg = CliConfig {
        project_dir: dest_prefix.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::CFfi,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).unwrap();
    assert_eq!(summary.board, BoardMode::Silicon);

    let cargo_toml = fs::read_to_string(dest_prefix.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("share/rustauto/crates/rustauto-cc"));
    assert!(!cargo_toml.contains("../../"));

    let clangd = fs::read_to_string(dest_prefix.join(".clangd")).unwrap();
    assert!(clangd.contains("CompilationDatabase: target/rustauto"));
    assert!(!clangd.contains("--target="));
    assert!(!clangd.contains("-mcpu="));
    assert!(!clangd.contains("-ffreestanding"));

    let build_rs = fs::read_to_string(dest_prefix.join("build.rs")).unwrap();
    assert!(build_rs.contains(".export_compile_commands(true)"));
    assert!(!build_rs.contains("FALLBACK_BINDINGS"));
    assert!(!build_rs.contains("BindgenNotFound"));

    // 2. Vendored rustauto-cc
    let dest_vendor = root.join("motor-ctrl-vendored");
    let cfg_vendor = CliConfig {
        project_dir: dest_vendor.clone(),
        allow_missing_prefix: false,
        vendor_crates: true,
        ..cfg
    };
    scaffold_project(&cfg_vendor).unwrap();
    let vendor_toml = fs::read_to_string(dest_vendor.join("Cargo.toml")).unwrap();
    assert!(vendor_toml.contains("path = \"vendor/rustauto-cc\""));
    assert!(!vendor_toml.contains("../../"));
    assert!(dest_vendor.join("vendor/rustauto-cc/Cargo.toml").is_file());
}

#[test]
fn scaffolds_all_ten_targets_and_four_templates_with_zero_parent_relative_paths() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "matrix_all").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    for target in TARGET_CATALOG {
        let templates_for_target: &[TemplateKind] = if target.os == "rustauto" {
            &[TemplateKind::Std, TemplateKind::CFfi]
        } else {
            &[
                TemplateKind::NoStd,
                TemplateKind::CFfi,
                TemplateKind::CmakeCpp,
            ]
        };

        for &tmpl in templates_for_target {
            let dir_name = format!("proj-{}-{}", tmpl.as_str(), target.triple.replace('-', "_"));
            let dest = root.join(&dir_name);
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: Some("ecu-demo".to_string()),
                target: Some(target.triple.to_string()),
                template: tmpl,
                board: None,
                cpu: None,
                cores: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
                from_ide: None,
                ide: VendorIde::Auto,
                config: None,
                allow_external_roots: Vec::new(),
                dry_run: false,
            };
            let summary = scaffold_project(&cfg).unwrap();
            for path in &summary.written_files {
                let content = fs::read_to_string(path).unwrap();
                assert!(
                    !content.contains("../../"),
                    "parent-relative path found in {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn refuses_non_empty_directory_without_force_and_allows_with_force() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "force_guard").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let dest = root.join("existing-ecu");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("sentinel.txt"), "keep\n").unwrap();

    let mut cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let err = scaffold_project(&cfg).unwrap_err();
    assert!(err.contains("--force"), "err={err}");
    assert!(!dest.join("Cargo.toml").exists());

    cfg.force = true;
    scaffold_project(&cfg).unwrap();
    assert!(dest.join("Cargo.toml").is_file());
}

#[test]
fn rejects_mismatched_template_and_target_or_invalid_cpu() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "validation").unwrap();
    let root = root_guard.path().to_path_buf();
    let cfg = CliConfig {
        project_dir: root.join("bad-std"),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::Std,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    assert!(resolve_target_and_cpu(&cfg).is_err());

    let cfg_bad_cpu = CliConfig {
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        cpu: Some("tc49x".to_string()),
        ..cfg
    };
    assert!(resolve_target_and_cpu(&cfg_bad_cpu).is_err());
}

#[test]
fn scaffolds_cmake_cpp_and_ram_hil_and_ccrh_configs() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "cmake_ram_ccrh").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. cmake-cpp for RH850 G4MH CC-RH with explicit --cpu rh850g4mh-fxu
    let dest_cmake = root.join("dsp-app");
    let cfg_cmake = CliConfig {
        project_dir: dest_cmake.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-ccrh".to_string()),
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: Some("rh850g4mh-fxu".to_string()),
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg_cmake).unwrap();

    let cmake = fs::read_to_string(dest_cmake.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("project(dsp_app LANGUAGES C CXX)"));
    assert!(cmake.contains("rh850-rustauto.cmake"));
    assert!(cmake.contains("-DRUSTAUTO_TOOLCHAIN_DIR="));
    assert!(cmake.contains("dsp-app.elf"));

    let clangd = fs::read_to_string(dest_cmake.join(".clangd")).unwrap();
    assert!(clangd.contains("CompilationDatabase: build"));
    assert!(!clangd.contains("--target="));
    assert!(!clangd.contains("-mcpu="));
    assert!(!clangd.contains("-mabi="));
    assert!(!clangd.contains("-ffreestanding"));

    let settings = fs::read_to_string(dest_cmake.join(".vscode/settings.json")).unwrap();
    assert!(settings.contains("\"rust-analyzer.linkedProjects\""));
    assert!(settings.contains("\"rust_dsp/Cargo.toml\""));
    assert!(settings.contains("\"rust-analyzer.server.extraEnv\""));

    let launch = fs::read_to_string(dest_cmake.join(".vscode/launch.json")).unwrap();
    assert!(launch.contains("build/dsp-app.elf"));

    // 2. ram-hil on TC4xx nostd
    let dest_hil = root.join("tc4-hil");
    let cfg_hil = CliConfig {
        project_dir: dest_hil.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::RamHil),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg_hil).unwrap();
    let hil_cfg = fs::read_to_string(dest_hil.join(".cargo/config.toml")).unwrap();
    assert!(hil_cfg.contains("bsp/tricore-tc4xx/ram-hil.x"));
    let hil_build = fs::read_to_string(dest_hil.join("build.rs")).unwrap();
    assert!(hil_build.contains("bsp/tricore-tc4xx/start_ram.s"));

    // 3. std on QEMU does not repeat manual LLD defaults
    let dest_std = root.join("eval-std");
    let cfg_std = CliConfig {
        project_dir: dest_std.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-rustauto-eabi".to_string()),
        template: TemplateKind::Std,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg_std).unwrap();
    let std_cfg = fs::read_to_string(dest_std.join(".cargo/config.toml")).unwrap();
    assert!(std_cfg.contains("runner = \"rustauto-runner --cpu tc37x\""));
    assert!(!std_cfg.contains("-Tdefault.ld"));
    assert!(!std_cfg.contains("dead-reloc-in-nonalloc"));
}

#[test]
fn rejects_control_characters_in_prefix_env_and_rustup_toolchain() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "control_char_rejection")
            .unwrap();
    let root = root_guard.path().to_path_buf();
    let valid_prefix = make_mock_prefix(&root);

    for (label, bad_suffix) in [
        ("lf", "\ninert_injected_line = \"INERT_MARKER\""),
        ("cr", "\rinert_injected_line = \"INERT_MARKER\""),
        ("nul", "\0injected"),
        ("esc", "\x1binjected"),
        ("del", "\x7finjected"),
    ] {
        // 1. --prefix with control char fails closed and creates no project_dir
        let dest_prefix = root.join(format!("proj_prefix_{label}"));
        let cfg_prefix = CliConfig {
            project_dir: dest_prefix.clone(),
            package_name: Some("ecu_test".to_string()),
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::CFfi,
            board: Some(BoardMode::Silicon),
            cpu: None,
            cores: None,
            prefix: Some(PathBuf::from(format!("/tmp/rustauto-prefix{bad_suffix}"))),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        let err = scaffold_project(&cfg_prefix).unwrap_err();
        assert!(err.contains("--prefix"), "label={label}, err={err}");
        assert!(
            !dest_prefix.exists(),
            "project_dir should not be created on rejected --prefix ({label})"
        );

        // 2. --rustup-toolchain with control char fails closed and creates no project_dir
        let dest_tc = root.join(format!("proj_tc_{label}"));
        let cfg_tc = CliConfig {
            project_dir: dest_tc.clone(),
            package_name: Some("ecu_test".to_string()),
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Qemu),
            cpu: None,
            cores: None,
            prefix: Some(valid_prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some(format!("rustauto{bad_suffix}")),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        let err = scaffold_project(&cfg_tc).unwrap_err();
        assert!(
            err.contains("--rustup-toolchain"),
            "label={label}, err={err}"
        );
        assert!(
            !dest_tc.exists(),
            "project_dir should not be created on rejected --rustup-toolchain ({label})"
        );

        // 3. RUSTAUTO_PREFIX env var with control char fails closed
        let dest_env = root.join(format!("proj_env_{label}"));
        let cfg_env = CliConfig {
            project_dir: dest_env.clone(),
            package_name: Some("ecu_test".to_string()),
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::CmakeCpp,
            board: Some(BoardMode::Qemu),
            cpu: None,
            cores: None,
            prefix: None,
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        let bad_env_val = OsString::from(format!("/tmp/rustauto-prefix{bad_suffix}"));
        let err = scaffold_project_with_env(&cfg_env, |k| {
            if k == "RUSTAUTO_PREFIX" {
                Some(bad_env_val.clone())
            } else {
                None
            }
        })
        .unwrap_err();
        assert!(err.contains("RUSTAUTO_PREFIX"), "label={label}, err={err}");
        assert!(
            !dest_env.exists(),
            "project_dir should not be created on rejected RUSTAUTO_PREFIX ({label})"
        );
    }

    // 4. HOME env var with control char fails closed when resolved into assets
    let dest_home = root.join("proj_home_lf");
    let cfg_home = CliConfig {
        project_dir: dest_home.clone(),
        package_name: Some("ecu_test".to_string()),
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let err = scaffold_project_with_env(&cfg_home, |k| {
        if k == "HOME" {
            Some(OsString::from("/tmp/bad\nhome"))
        } else {
            None
        }
    })
    .unwrap_err();
    assert!(err.contains("prefix_dir"), "err={err}");
    assert!(!dest_home.exists());
}

fn discover_assets_with(
    explicit_prefix: Option<&Path>,
    env_prefixes: &[Option<PathBuf>],
    exe_path: Option<&Path>,
    rustauto_home: Option<&Path>,
    home: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<ResolvedAssets, ToolchainDiscoveryError> {
    let ctx = ToolchainDiscoveryContext {
        explicit: explicit_prefix,
        current_exe: exe_path,
        current_dir: cwd,
        home_dir: home,
    };
    let p0 = env_prefixes
        .first()
        .and_then(|o| o.as_deref())
        .and_then(|p| p.to_str());
    let p1 = env_prefixes
        .get(1)
        .and_then(|o| o.as_deref())
        .and_then(|p| p.to_str());
    let rh = rustauto_home.and_then(|p| p.to_str());
    discover_assets_with_env(&ctx, |k| match k {
        "RUSTAUTO_PREFIX" => p0.map(str::to_string),
        "RUSTAUTO_TOOLCHAIN_DIR" => p1.map(str::to_string),
        "RUSTAUTO_HOME" => rh.map(str::to_string),
        _ => None,
    })
}

#[test]
fn discover_assets_prefers_current_prefix_over_legacy_home() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "discover_current").unwrap();
    let root = root_guard.path().to_path_buf();
    let fake_home = root.join("home");
    let legacy_root = fake_home.join(".local").join("rustauto");
    let current_root = legacy_root.join("current");

    // Populate both legacy ~/.local/rustauto and ~/.local/rustauto/current
    fs::create_dir_all(legacy_root.join("share/rustauto/cmake")).unwrap();
    fs::create_dir_all(current_root.join("share/rustauto/cmake")).unwrap();

    let found_home = discover_assets_with(None, &[], None, None, Some(&fake_home), None).unwrap();
    assert_eq!(found_home.prefix_dir, current_root);

    // RUSTAUTO_HOME/current also takes precedence over legacy RUSTAUTO_HOME
    let custom_home = root.join("custom_rustauto_home");
    let custom_current = custom_home.join("current");
    fs::create_dir_all(custom_home.join("share/rustauto/cmake")).unwrap();
    fs::create_dir_all(custom_current.join("share/rustauto/cmake")).unwrap();

    let found_custom =
        discover_assets_with(None, &[], None, Some(&custom_home), Some(&fake_home), None).unwrap();
    assert_eq!(found_custom.prefix_dir, custom_current);

    // Removing RUSTAUTO_HOME/current falls back to RUSTAUTO_HOME root (not conflicting HOME)
    fs::remove_dir_all(&custom_current).unwrap();
    let found_custom_root =
        discover_assets_with(None, &[], None, Some(&custom_home), Some(&fake_home), None).unwrap();
    assert_eq!(found_custom_root.prefix_dir, custom_home);

    // When RUSTAUTO_HOME has no assets, discovery must NOT fall back to conflicting HOME/.local/rustauto
    let empty_custom_home = root.join("empty_custom_home");
    fs::create_dir_all(&empty_custom_home).unwrap();
    let err_custom = discover_assets_with(
        None,
        &[],
        None,
        Some(&empty_custom_home),
        Some(&fake_home),
        None,
    )
    .unwrap_err();
    assert!(
        !err_custom
            .checked
            .iter()
            .any(|c| c.contains(".local/rustauto")),
        "must not fall back to ~/.local/rustauto when RUSTAUTO_HOME is set: {:?}",
        err_custom.checked
    );

    // Removing current falls back to legacy ~/.local/rustauto
    fs::remove_dir_all(&current_root).unwrap();
    let found_legacy = discover_assets_with(None, &[], None, None, Some(&fake_home), None).unwrap();
    assert_eq!(found_legacy.prefix_dir, legacy_root);

    // When neither exists, discovery fails closed instead of fabricating a prefix
    let empty_home = root.join("empty_home");
    let err = discover_assets_with(None, &[], None, None, Some(&empty_home), None).unwrap_err();
    assert!(
        err.checked.iter().any(|c| c.contains(
            &empty_home
                .join(".local/rustauto/current")
                .display()
                .to_string()
        )),
        "err={err}"
    );
}

#[test]
fn escape_helpers_and_comment_renderers_never_emit_raw_control_chars() {
    let payload = "a\\b\"c\nd\re\tf\0g\x1bh\x7fi";

    let escaped = templates::escape_quoted(payload);
    assert_eq!(escaped, r#"a\\b\"c\nd\re\tf\u0000g\u001bh\u007fi"#);
    assert!(!escaped.chars().any(|c| c.is_ascii_control()));

    let rust_escaped = templates::escape_rust_string(payload);
    assert_eq!(
        rust_escaped,
        r#"a\\b\"c\nd\re\tf\u{0000}g\u{001b}h\u{007f}i"#
    );
    assert!(!rust_escaped.chars().any(|c| c.is_ascii_control()));

    let comment = templates::sanitize_comment("line1\nline2\rline3\0end");
    assert_eq!(comment, "line1 line2 line3 end");
    assert!(!comment.contains('\n'));
    assert!(!comment.contains('\r'));
    assert!(!comment.chars().any(|c| c.is_control()));

    // Verify direct template renderers neutralize injected newlines in comments and strings
    let target = lookup_target("tricore-tc162-unknown-none-eabi").unwrap();
    let injected_prefix = PathBuf::from("/tmp/prefix\ninjected_key = \"MARKER\"\rcr_line");
    let assets = ResolvedAssets {
        prefix_dir: injected_prefix.clone(),
        bsp_dir: injected_prefix.join("share/rustauto/bsp"),
        cmake_dir: injected_prefix.join("share/rustauto/cmake"),
        crates_dir: injected_prefix.join("share/rustauto/crates"),
    };

    let cargo_cfg =
        templates::render_cargo_config(target, target.default_cpu, BoardMode::Silicon, &assets);
    assert!(!cargo_cfg.contains('\r'));
    assert!(
        !cargo_cfg
            .lines()
            .any(|line| line.trim_start().starts_with("injected_key"))
    );

    let c_ffi_build =
        templates::render_c_ffi_build_rs(target, "tc37x", BoardMode::Silicon, &assets);
    assert!(!c_ffi_build.contains('\r'));
    assert!(
        !c_ffi_build
            .lines()
            .any(|line| line.trim_start().starts_with("injected_key"))
    );

    let bsp_build = templates::render_bsp_build_rs(target, "tc37x", BoardMode::Silicon, &assets);
    assert!(!bsp_build.contains('\r'));
    assert!(
        !bsp_build
            .lines()
            .any(|line| line.trim_start().starts_with("injected_key"))
    );

    let cmake =
        templates::render_cmake_lists("ecu-demo", target, "tc37x", BoardMode::Qemu, &assets);
    assert!(!cmake.contains('\r'));
    assert!(
        !cmake
            .lines()
            .any(|line| line.trim_start().starts_with("injected_key"))
    );

    let settings = templates::render_vscode_settings(
        target,
        TemplateKind::CFfi,
        "rustauto\nINERT_TC_MARKER\rCR",
        &assets,
    );
    assert!(!settings.contains('\r'));
    assert!(
        !settings
            .lines()
            .any(|line| line.trim_start().starts_with("INERT_TC_MARKER"))
    );
    assert!(settings.contains(r#"rustauto\nINERT_TC_MARKER\rCR"#));
}

#[test]
fn scaffolds_valid_paths_with_spaces_and_quotes() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "spaces_and_quotes").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = root.join("my prefix \"quoted\"");
    let share = prefix.join("share").join("rustauto");
    fs::create_dir_all(prefix.join("bin")).unwrap();
    fs::create_dir_all(share.join("bsp").join("tricore-tc3xx")).unwrap();
    fs::create_dir_all(share.join("cmake")).unwrap();
    fs::create_dir_all(share.join("crates").join("rustauto-cc")).unwrap();

    let dest = root.join("ecu_app");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::CFfi,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg).unwrap();

    let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
    assert!(settings.contains(r#"my prefix \"quoted\""#));
    assert!(!settings.contains("rustauto.svdFile"));
    rustauto_targets::json::parse_json(&settings).expect("settings.json must be valid JSON");

    let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
    assert!(launch.contains(r#"my prefix \"quoted\""#));
    assert!(!launch.contains("${config:rustauto.svdFile}"));
    rustauto_targets::json::parse_json(&launch).expect("launch.json must be valid JSON");

    let tasks = fs::read_to_string(dest.join(".vscode/tasks.json")).unwrap();
    assert!(tasks.contains(r#"my prefix \"quoted\""#));
    rustauto_targets::json::parse_json(&tasks).expect("tasks.json must be valid JSON");
}

#[test]
fn scaffolds_rust_toolchain_toml_for_all_templates() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rust_toolchain_toml").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    let cases = [
        (
            "proj-nostd",
            TemplateKind::NoStd,
            "tricore-tc162-unknown-none-eabi",
            "rustauto",
            "rust-toolchain.toml",
        ),
        (
            "proj-std",
            TemplateKind::Std,
            "tricore-tc162-unknown-rustauto-eabi",
            "rustauto-0.4.0",
            "rust-toolchain.toml",
        ),
        (
            "proj-cffi",
            TemplateKind::CFfi,
            "tricore-tc18-unknown-none-eabi",
            "rustauto-custom",
            "rust-toolchain.toml",
        ),
        (
            "proj-cmake",
            TemplateKind::CmakeCpp,
            "tricore-tc18-unknown-none-eabi",
            "rustauto-0.4.0",
            "rust_dsp/rust-toolchain.toml",
        ),
    ];

    for (dir_name, template, target, channel, expected_rel) in cases {
        let dest = root.join(dir_name);
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some(target.to_string()),
            template,
            board: None,
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some(channel.to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        scaffold_project(&cfg).unwrap();
        let tc_content = fs::read_to_string(dest.join(expected_rel)).unwrap();
        assert_eq!(
            tc_content,
            format!("[toolchain]\nchannel = \"{channel}\"\n")
        );
    }
}

#[test]
fn renders_cpu_flag_in_tricore_qemu_runner_and_respects_cpu_override() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "tricore_qemu_cpu").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let assets = discover_assets(Some(&prefix)).unwrap();

    let tc18 = lookup_target("tricore-tc18-unknown-none-eabi").unwrap();
    let default_cfg = templates::render_cargo_config(tc18, "tc49x", BoardMode::Qemu, &assets);
    assert!(default_cfg.contains("runner = \"rustauto-runner --cpu tc49x\""));

    let custom_cfg = templates::render_cargo_config(tc18, "tc4dx", BoardMode::Qemu, &assets);
    assert!(custom_cfg.contains("runner = \"rustauto-runner --cpu tc4dx\""));

    let dest = root.join("tc18-override");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: Some("tc4dx".to_string()),
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).unwrap();
    assert_eq!(summary.board, BoardMode::Qemu);
    assert_eq!(summary.cpu, "tc4dx");
    let written_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
    assert!(written_cfg.contains("runner = \"rustauto-runner --cpu tc4dx\""));
}

#[test]
fn rh850_defaults_to_silicon_omits_runner_and_rejects_qemu() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rh850_board").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    let dest_ok = root.join("rh850-default");
    let cfg_default = CliConfig {
        project_dir: dest_ok.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg_default).unwrap();
    assert_eq!(summary.board, BoardMode::Silicon);

    let cargo_cfg = fs::read_to_string(dest_ok.join(".cargo/config.toml")).unwrap();
    assert!(!cargo_cfg.contains("runner ="));
    assert!(cargo_cfg.contains("bsp/rh850-u2x/memory.x"));

    let cfg_qemu = CliConfig {
        project_dir: root.join("rh850-qemu"),
        board: Some(BoardMode::Qemu),
        ..cfg_default
    };
    let err = scaffold_project(&cfg_qemu).unwrap_err();
    assert!(err.contains("RH850"), "err={err}");
    assert!(err.contains("silicon"), "err={err}");
    assert!(err.contains("ram-hil"), "err={err}");
}

#[test]
fn renders_template_appropriate_next_steps() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "next_steps").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. TriCore QEMU Cargo project
    let tc_dest = root.join("my_ecu");
    let tc_summary = scaffold_project(&CliConfig {
        project_dir: tc_dest.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let tc_steps = render_next_steps(&tc_summary);
    assert!(tc_steps.contains(&format!("cd {}", tc_dest.display())));
    assert!(tc_steps.contains("cargo build"));
    assert!(tc_steps.contains("cargo run"));
    assert!(tc_steps.contains("debug.cmm"));
    assert!(tc_steps.contains(".gdbinit"));
    assert!(tc_steps.contains("debug.wsx"));
    assert!(tc_steps.contains("debug.xjrf"));

    // 2. RH850 Silicon Cargo project (no cargo run)
    let rh_dest = root.join("rh_ecu");
    let rh_summary = scaffold_project(&CliConfig {
        project_dir: rh_dest.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let rh_steps = render_next_steps(&rh_summary);
    assert!(rh_steps.contains("cargo build"));
    assert!(!rh_steps.contains("cargo run"));
    assert!(rh_steps.contains("debug.cmm"));
    assert!(rh_steps.contains("debug.wsx"));
    assert!(rh_steps.contains("debug.xjrf"));

    // 3. CMake C++ project
    let cm_dest = root.join("cpp_ecu");
    let cm_summary = scaffold_project(&CliConfig {
        project_dir: cm_dest.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let cm_steps = render_next_steps(&cm_summary);
    assert!(cm_steps.contains("cmake --preset debug"));
    assert!(cm_steps.contains("cmake --build --preset debug"));
    assert!(cm_steps.contains("cmake --preset release"));
    assert!(cm_steps.contains("cmake --preset analyze"));
    assert!(cm_steps.contains("rustauto-runner --cpu tc49x build/cpp_ecu.elf"));
    assert!(cm_steps.contains("debug.wsx"));
    assert!(cm_steps.contains("debug.xjrf"));
}

#[test]
fn validates_json_and_prelaunch_task_wiring_across_all_templates_and_architectures() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "json_and_tasks").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    let cases = [
        (
            "tc-nostd",
            TemplateKind::NoStd,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
        ),
        (
            "tc-std",
            TemplateKind::Std,
            "tricore-tc162-unknown-rustauto-eabi",
            BoardMode::Qemu,
        ),
        (
            "tc-cffi",
            TemplateKind::CFfi,
            "tricore-tc18-unknown-none-eabi",
            BoardMode::Qemu,
        ),
        (
            "tc-cmake",
            TemplateKind::CmakeCpp,
            "tricore-tc18-unknown-none-eabi",
            BoardMode::Qemu,
        ),
        (
            "rh-nostd",
            TemplateKind::NoStd,
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "rh-std",
            TemplateKind::Std,
            "rh850-g4mh-unknown-rustauto-eabi",
            BoardMode::RamHil,
        ),
        (
            "rh-cffi",
            TemplateKind::CFfi,
            "rh850-g3m-unknown-none-ccrh",
            BoardMode::Silicon,
        ),
        (
            "rh-cmake",
            TemplateKind::CmakeCpp,
            "rh850-g4mh-unknown-none-ccrh",
            BoardMode::Silicon,
        ),
    ];

    for (dir_name, template, target, board) in cases {
        let dest = root.join(dir_name);
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: Some("ecu-app".to_string()),
            target: Some(target.to_string()),
            template,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        scaffold_project(&cfg).unwrap();

        // 1. Validate .vscode/settings.json and .vscode/extensions.json
        let settings_raw = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        let settings_json = rustauto_targets::json::parse_json(&settings_raw)
            .unwrap_or_else(|e| panic!("invalid settings.json for {dir_name}: {e}"));
        let settings_obj = settings_json.as_object().unwrap();
        assert!(
            !settings_obj.contains_key("rustauto.svdFile"),
            "{dir_name}: settings.json must not contain unregistered rustauto.svdFile"
        );
        if template != TemplateKind::Workspace {
            assert_eq!(
                settings_obj
                    .get("rust-analyzer.check.command")
                    .and_then(|v| v.as_str()),
                Some("clippy"),
                "{dir_name}: missing rust-analyzer.check.command"
            );
            assert_eq!(
                settings_obj
                    .get("rust-analyzer.check.allTargets")
                    .and_then(|v| v.as_bool()),
                Some(false),
                "{dir_name}: missing rust-analyzer.check.allTargets=false"
            );
            let extra_args: Vec<&str> = settings_obj
                .get("rust-analyzer.check.extraArgs")
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("{dir_name}: missing rust-analyzer.check.extraArgs"))
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert_eq!(
                extra_args,
                vec!["--offline"],
                "{dir_name}: unexpected rust-analyzer.check.extraArgs"
            );
            assert_eq!(
                settings_obj
                    .get("rust-analyzer.procMacro.enable")
                    .and_then(|v| v.as_bool()),
                Some(true),
                "{dir_name}: missing rust-analyzer.procMacro.enable=true"
            );
        }

        let ext_raw = fs::read_to_string(dest.join(".vscode/extensions.json")).unwrap();
        let ext_json = rustauto_targets::json::parse_json(&ext_raw)
            .unwrap_or_else(|e| panic!("invalid extensions.json for {dir_name}: {e}"));
        let recs: Vec<&str> = ext_json
            .as_object()
            .and_then(|m| m.get("recommendations"))
            .and_then(|v| v.as_array())
            .unwrap_or_else(|| panic!("extensions.json missing recommendations for {dir_name}"))
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(
            recs.contains(&"mcu-debug.peripheral-viewer"),
            "{dir_name}: missing mcu-debug.peripheral-viewer in extensions.json"
        );
        assert!(
            recs.contains(&"ms-vscode.cpptools"),
            "{dir_name}: missing ms-vscode.cpptools in extensions.json"
        );

        // 2. Validate .vscode/tasks.json
        let tasks_raw = fs::read_to_string(dest.join(".vscode/tasks.json")).unwrap();
        let tasks_json = rustauto_targets::json::parse_json(&tasks_raw)
            .unwrap_or_else(|e| panic!("invalid tasks.json for {dir_name}: {e}"));
        let tasks_arr = tasks_json
            .as_object()
            .and_then(|m| m.get("tasks"))
            .and_then(|v| v.as_array())
            .unwrap_or_else(|| panic!("tasks.json missing tasks array for {dir_name}"));
        let labels: Vec<&str> = tasks_arr
            .iter()
            .filter_map(|t| t.as_object()?.get("label")?.as_str())
            .collect();
        assert!(
            labels.contains(&"RustAuto: Build Debug"),
            "{dir_name}: missing build debug task"
        );
        if template == TemplateKind::CFfi {
            let tidy_task = tasks_arr
                .iter()
                .find(|t| {
                    t.as_object()
                        .and_then(|m| m.get("label"))
                        .and_then(|v| v.as_str())
                        == Some("RustAuto: Analyze (clang-tidy)")
                })
                .unwrap_or_else(|| panic!("{dir_name}: missing C FFI clang-tidy task"))
                .as_object()
                .unwrap();
            let depends_on: Vec<&str> = tidy_task
                .get("dependsOn")
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("{dir_name}: clang-tidy task missing dependsOn"))
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert_eq!(
                depends_on,
                vec!["RustAuto: Build Debug"],
                "{dir_name}: clang-tidy task must depend on RustAuto: Build Debug"
            );
            let matchers: Vec<&str> = tidy_task
                .get("problemMatcher")
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("{dir_name}: clang-tidy task missing problemMatcher"))
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert_eq!(
                matchers,
                vec!["$gcc"],
                "{dir_name}: clang-tidy task must use $gcc problemMatcher"
            );
            let args: Vec<&str> = tidy_task
                .get("args")
                .and_then(|v| v.as_array())
                .unwrap_or_else(|| panic!("{dir_name}: clang-tidy task missing args"))
                .iter()
                .filter_map(|v| v.as_str())
                .collect();
            assert!(
                args.iter()
                    .any(|a| a.contains("target/rustauto/compile_commands.json")
                        && a.contains("'-p', 'target/rustauto'")),
                "{dir_name}: clang-tidy task must drive clang-tidy -p target/rustauto from compile_commands.json: {args:?}"
            );
            assert!(
                !args
                    .iter()
                    .any(|a| a.contains("csrc/native_c.c") || a.contains("csrc/native_cpp.cpp")),
                "{dir_name}: clang-tidy task must not hardcode starter C/C++ files: {args:?}"
            );
        }
        if board == BoardMode::Qemu {
            assert!(
                labels.contains(&"RustAuto: QEMU GDB Server (Debug)"),
                "{dir_name}: missing QEMU GDB server task"
            );
            let qemu_task = tasks_arr
                .iter()
                .find(|t| {
                    t.as_object()
                        .and_then(|m| m.get("label"))
                        .and_then(|v| v.as_str())
                        == Some("RustAuto: QEMU GDB Server (Debug)")
                })
                .unwrap()
                .as_object()
                .unwrap();
            assert_eq!(
                qemu_task.get("isBackground").and_then(|v| v.as_bool()),
                Some(true)
            );
            assert_eq!(
                qemu_task.get("command").and_then(|v| v.as_str()),
                Some("rustauto-runner")
            );
        } else {
            assert!(
                !labels.contains(&"RustAuto: QEMU GDB Server (Debug)"),
                "{dir_name}: unexpected QEMU GDB server task for non-QEMU board"
            );
        }

        // 3. Validate .vscode/launch.json and preLaunchTask wiring
        let launch_raw = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
        let launch_json = rustauto_targets::json::parse_json(&launch_raw)
            .unwrap_or_else(|e| panic!("invalid launch.json for {dir_name}: {e}"));
        let configs = launch_json
            .as_object()
            .and_then(|m| m.get("configurations"))
            .and_then(|v| v.as_array())
            .unwrap_or_else(|| panic!("launch.json missing configurations for {dir_name}"));
        assert_eq!(
            configs.len(),
            3,
            "{dir_name}: expected debug + release + crash-attach configs"
        );
        let mut saw_crash_attach = false;
        for config in configs {
            let obj = config.as_object().unwrap();
            let svd_file = obj
                .get("svdFile")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| panic!("{dir_name}: launch config missing svdFile"));
            assert!(
                svd_file.ends_with(".svd") && !svd_file.contains("${config:rustauto.svdFile}"),
                "{dir_name}: expected resolved svdFile path, got '{svd_file}'"
            );
            let name = obj.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.starts_with("Crash Attach (No Reset)") {
                saw_crash_attach = true;
                assert!(
                    !obj.contains_key("preLaunchTask"),
                    "{dir_name}: crash-attach profile must not run a preLaunchTask"
                );
            } else {
                let pre_launch = obj
                    .get("preLaunchTask")
                    .and_then(|v| v.as_str())
                    .unwrap_or_else(|| panic!("{dir_name}: launch config missing preLaunchTask"));
                assert!(
                    labels.contains(&pre_launch),
                    "{dir_name}: preLaunchTask '{pre_launch}' not found in tasks.json labels {labels:?}"
                );
            }
        }
        assert!(
            saw_crash_attach,
            "{dir_name}: missing Crash Attach (No Reset) launch profile"
        );

        // 4. Validate CMakePresets.json for cmake-cpp
        if template == TemplateKind::CmakeCpp {
            let presets_raw = fs::read_to_string(dest.join("CMakePresets.json")).unwrap();
            let presets_json = rustauto_targets::json::parse_json(&presets_raw)
                .unwrap_or_else(|e| panic!("invalid CMakePresets.json for {dir_name}: {e}"));
            let obj = presets_json.as_object().unwrap();
            let version = obj.get("version").and_then(|v| v.as_i64()).unwrap();
            assert!(
                version <= 6,
                "{dir_name}: CMakePresets.json version must be <= 6, got {version}"
            );
            let cfg_presets = obj
                .get("configurePresets")
                .and_then(|v| v.as_array())
                .unwrap();
            let cfg_names: Vec<&str> = cfg_presets
                .iter()
                .filter_map(|p| p.as_object()?.get("name")?.as_str())
                .collect();
            for expected in ["debug", "release", "analyze"] {
                assert!(
                    cfg_names.contains(&expected),
                    "{dir_name}: missing configurePreset '{expected}'"
                );
            }
            let build_presets = obj.get("buildPresets").and_then(|v| v.as_array()).unwrap();
            let build_names: Vec<&str> = build_presets
                .iter()
                .filter_map(|p| p.as_object()?.get("name")?.as_str())
                .collect();
            for expected in ["debug", "release", "analyze"] {
                assert!(
                    build_names.contains(&expected),
                    "{dir_name}: missing buildPreset '{expected}'"
                );
            }
            if target.ends_with("-ccrh") {
                assert!(presets_raw.contains("\"RUSTAUTO_ABI\": \"ccrh\""));
            }
        } else {
            assert!(!dest.join("CMakePresets.json").exists());
        }
    }
}

#[test]
fn scaffolds_clang_tidy_for_c_and_cpp_templates_and_cmake_integration() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "clang_tidy").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    for (dir_name, template, target, expect_clang_tidy) in [
        (
            "nostd",
            TemplateKind::NoStd,
            "tricore-tc162-unknown-none-eabi",
            false,
        ),
        (
            "std",
            TemplateKind::Std,
            "tricore-tc162-unknown-rustauto-eabi",
            false,
        ),
        (
            "cffi",
            TemplateKind::CFfi,
            "tricore-tc162-unknown-none-eabi",
            true,
        ),
        (
            "cmake",
            TemplateKind::CmakeCpp,
            "tricore-tc162-unknown-none-eabi",
            true,
        ),
    ] {
        let dest = root.join(dir_name);
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: Some("ecu-tidy".to_string()),
            target: Some(target.to_string()),
            template,
            board: None,
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            rustup_toolchain: None,
            debuggers: DebuggerSelection::all(),
            allow_missing_prefix: false,
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        scaffold_project(&cfg).unwrap();
        assert_eq!(dest.join(".clang-tidy").is_file(), expect_clang_tidy);
        if expect_clang_tidy {
            let tidy = fs::read_to_string(dest.join(".clang-tidy")).unwrap();
            assert!(tidy.contains("WarningsAsErrors: '*'"));
            assert!(tidy.contains("cert-*"));
            assert!(tidy.contains("cppcoreguidelines-*"));
            assert!(tidy.contains("hicpp-*"));
        }
        if template == TemplateKind::CmakeCpp {
            let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
            assert!(cmake.contains("option(RUSTAUTO_ENABLE_CLANG_TIDY"));
            assert!(cmake.contains("rustauto_add_clang_tidy(dsp_c"));
            assert!(cmake.contains("rustauto_add_clang_tidy(ecu-tidy.elf"));
        }
    }
}

#[test]
fn scaffolds_pls_ude_and_winidea_and_supports_debuggers_filtering() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "debuggers").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. Default generates all four debugger configs with target-aware values
    let tc_dest = root.join("tc-all");
    scaffold_project(&CliConfig {
        project_dir: tc_dest.clone(),
        package_name: Some("tc-app".to_string()),
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: Some("tc4dx".to_string()),
        cores: None,
        prefix: Some(prefix.clone()),
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        allow_missing_prefix: false,
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert!(tc_dest.join("debug.cmm").is_file());
    assert!(tc_dest.join(".gdbinit").is_file());
    let wsx = fs::read_to_string(tc_dest.join("debug.wsx")).unwrap();
    assert!(wsx.contains("<Architecture>TriCore</Architecture>"));
    assert!(wsx.contains("<Device>TC4D9XP</Device>"));
    assert!(wsx.contains("target/tricore-tc18-unknown-none-eabi/debug/tc-app"));
    assert!(wsx.contains("Symbol=\"rust_main\""));
    let xjrf = fs::read_to_string(tc_dest.join("debug.xjrf")).unwrap();
    assert!(xjrf.contains("<Emulator>iC7mini</Emulator>"));
    assert!(xjrf.contains("<Device>TC4D9XP</Device>"));
    assert!(xjrf.contains("target/tricore-tc18-unknown-none-eabi/debug/tc-app"));

    // 2. CLI --debuggers ude,winidea filters out trace32 and gdb
    let CliAction::Run(mut filtered_cfg) = parse_cli_args(&svec(&[
        "rustauto-new",
        root.join("rh-filtered").to_str().unwrap(),
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--debuggers",
        "ude,winidea",
    ]))
    .unwrap() else {
        panic!("expected Run action");
    };
    filtered_cfg.prefix = Some(prefix.clone());
    scaffold_project(&filtered_cfg).unwrap();
    assert!(!filtered_cfg.project_dir.join("debug.cmm").exists());
    assert!(!filtered_cfg.project_dir.join(".gdbinit").exists());
    let rh_wsx = fs::read_to_string(filtered_cfg.project_dir.join("debug.wsx")).unwrap();
    assert!(rh_wsx.contains("<Architecture>RH850</Architecture>"));
    assert!(rh_wsx.contains("<Device>R7F702544</Device>"));
    let rh_xjrf = fs::read_to_string(filtered_cfg.project_dir.join("debug.xjrf")).unwrap();
    assert!(rh_xjrf.contains("<Architecture>RH850</Architecture>"));
    assert!(rh_xjrf.contains("<Device>R7F702544</Device>"));

    // 3. --debuggers none writes no debugger files
    let CliAction::Run(mut none_cfg) = parse_cli_args(&svec(&[
        root.join("no-dbg").to_str().unwrap(),
        "--debuggers",
        "none",
    ]))
    .unwrap() else {
        panic!("expected Run action");
    };
    none_cfg.prefix = Some(prefix);
    scaffold_project(&none_cfg).unwrap();
    assert!(!none_cfg.project_dir.join("debug.cmm").exists());
    assert!(!none_cfg.project_dir.join(".gdbinit").exists());
    assert!(!none_cfg.project_dir.join("debug.wsx").exists());
    assert!(!none_cfg.project_dir.join("debug.xjrf").exists());

    // 4. Invalid --debuggers values are rejected
    assert!(DebuggerSelection::parse("").is_err());
    assert!(DebuggerSelection::parse("unknown").is_err());
    assert!(DebuggerSelection::parse("none,gdb").is_err());
    assert!(DebuggerSelection::parse("ude,").is_err());
}

#[test]
fn detects_versioned_rustup_toolchain_from_build_metadata_and_respects_override() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "metadata_version").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. Without BUILD_METADATA.txt -> falls back to "rustauto"
    let dest_fallback = root.join("fallback-app");
    let summary_fallback = scaffold_project(&CliConfig {
        project_dir: dest_fallback.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        allow_missing_prefix: false,
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(summary_fallback.rustup_toolchain, "rustauto");
    assert_eq!(
        fs::read_to_string(dest_fallback.join("rust-toolchain.toml")).unwrap(),
        "[toolchain]\nchannel = \"rustauto\"\n"
    );

    // 2. With BUILD_METADATA.txt -> auto-pins to "rustauto-0.4.0"
    fs::write(
        prefix.join("BUILD_METADATA.txt"),
        "Product: RustAuto Compiler Distribution\nVersion: 0.4.0\nLLVM_Baseline: llvmorg-22.1.8\n",
    )
    .unwrap();
    let dest_pinned = root.join("pinned-app");
    let summary_pinned = scaffold_project(&CliConfig {
        project_dir: dest_pinned.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        allow_missing_prefix: false,
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(summary_pinned.rustup_toolchain, "rustauto-0.4.0");
    assert_eq!(
        fs::read_to_string(dest_pinned.join("rust-toolchain.toml")).unwrap(),
        "[toolchain]\nchannel = \"rustauto-0.4.0\"\n"
    );
    let settings = fs::read_to_string(dest_pinned.join(".vscode/settings.json")).unwrap();
    assert!(settings.contains("\"RUSTUP_TOOLCHAIN\": \"rustauto-0.4.0\""));

    // 3. Explicit --rustup-toolchain overrides BUILD_METADATA.txt
    let dest_override = root.join("override-app");
    let summary_override = scaffold_project(&CliConfig {
        project_dir: dest_override.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        rustup_toolchain: Some("rustauto-custom".to_string()),
        debuggers: DebuggerSelection::all(),
        allow_missing_prefix: false,
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(summary_override.rustup_toolchain, "rustauto-custom");
    assert_eq!(
        fs::read_to_string(dest_override.join("rust-toolchain.toml")).unwrap(),
        "[toolchain]\nchannel = \"rustauto-custom\"\n"
    );
}

#[test]
fn discover_assets_follows_shared_toolchain_precedence() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "asset_precedence").unwrap();
    let root = root_guard.path().to_path_buf();
    let env_dir = make_mock_prefix(&root.join("env_dir"));
    let env_prefix = make_mock_prefix(&root.join("env_prefix"));
    let env_tc = make_mock_prefix(&root.join("env_tc"));
    let home = root.join("home");
    let home_current = home.join(".local/rustauto/current");
    let home_default = home.join(".local/rustauto");
    fs::create_dir_all(home_current.join("share/rustauto/bsp")).unwrap();
    fs::create_dir_all(home_default.join("share/rustauto/bsp")).unwrap();
    let outside = root.join("outside");
    fs::create_dir_all(&outside).unwrap();

    let ctx = ToolchainDiscoveryContext {
        explicit: None,
        current_exe: None,
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };

    // 1. RUSTAUTO_TOOLCHAIN_DIR beats RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
    let a1 = discover_assets_with_env(&ctx, |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(env_dir.display().to_string()),
        "RUSTAUTO_PREFIX" => Some(env_prefix.display().to_string()),
        "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(a1.prefix_dir, fs::canonicalize(&env_dir).unwrap());

    // 2. RUSTAUTO_PREFIX beats RUSTAUTO_TOOLCHAIN.
    let a2 = discover_assets_with_env(&ctx, |k| match k {
        "RUSTAUTO_PREFIX" => Some(env_prefix.display().to_string()),
        "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(a2.prefix_dir, fs::canonicalize(&env_prefix).unwrap());

    // 3. RUSTAUTO_TOOLCHAIN beats ~/.local/rustauto/current.
    let a3 = discover_assets_with_env(&ctx, |k| match k {
        "RUSTAUTO_TOOLCHAIN" => Some(env_tc.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(a3.prefix_dir, fs::canonicalize(&env_tc).unwrap());

    // 4. ~/.local/rustauto/current beats ~/.local/rustauto.
    let a4 = discover_assets_with_env(&ctx, |_| None).unwrap();
    assert_eq!(a4.prefix_dir, fs::canonicalize(&home_current).unwrap());

    // 5. ~/.local/rustauto is used when current is absent.
    fs::remove_dir_all(&home_current).unwrap();
    let a5 = discover_assets_with_env(&ctx, |_| None).unwrap();
    assert_eq!(a5.prefix_dir, fs::canonicalize(&home_default).unwrap());
}

fn parse_toml_section(content: &str, header: &str) -> String {
    let wanted = format!("[{header}]");
    let mut in_section = false;
    let mut out = String::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_section {
                break;
            }
            if trimmed == wanted {
                in_section = true;
            }
            continue;
        }
        if in_section {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn parse_toml_value(section: &str, key: &str) -> Option<String> {
    for line in section.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

fn parse_target_rustflags(config_toml: &str, target_triple: &str) -> Vec<String> {
    let section = parse_toml_section(config_toml, &format!("target.{target_triple}"));
    let Some(start) = section.find("rustflags") else {
        return Vec::new();
    };
    let rest = &section[start..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let mut flags = Vec::new();
    let mut in_str = false;
    let mut escaped = false;
    let mut current = String::new();
    for ch in rest[open + 1..].chars() {
        if in_str {
            if escaped {
                current.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                flags.push(std::mem::take(&mut current));
                in_str = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == ']' {
            break;
        }
    }
    flags
}

fn effective_rustc_args(
    cargo_toml: &str,
    config_toml: &str,
    target_triple: &str,
    release: bool,
) -> Vec<String> {
    let mut args = vec!["--target".to_string(), target_triple.to_string()];
    if release {
        let profile = parse_toml_section(cargo_toml, "profile.release");
        if let Some(opt) = parse_toml_value(&profile, "opt-level") {
            args.push("-C".to_string());
            args.push(format!("opt-level={opt}"));
        }
        if let Some(panic) = parse_toml_value(&profile, "panic") {
            args.push("-C".to_string());
            args.push(format!("panic={panic}"));
        }
        match parse_toml_value(&profile, "overflow-checks").as_deref() {
            Some("true") => {
                args.push("-C".to_string());
                args.push("overflow-checks=yes".to_string());
            }
            Some("false") => {
                args.push("-C".to_string());
                args.push("overflow-checks=no".to_string());
            }
            _ => {}
        }
    } else {
        let profile = parse_toml_section(cargo_toml, "profile.dev");
        let opt = parse_toml_value(&profile, "opt-level").unwrap_or_else(|| "0".to_string());
        args.push("-C".to_string());
        args.push(format!("opt-level={opt}"));
        if let Some(panic) = parse_toml_value(&profile, "panic") {
            args.push("-C".to_string());
            args.push(format!("panic={panic}"));
        }
        args.push("-C".to_string());
        args.push("debug-assertions=on".to_string());
        args.push("-C".to_string());
        args.push("debuginfo=2".to_string());
    }
    args.extend(parse_target_rustflags(config_toml, target_triple));
    args
}

#[test]
fn scaffolded_nostd_and_c_ffi_projects_pass_safety_check_release_and_debug() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "safety_validation").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    for target in TARGET_CATALOG.iter().filter(|t| t.os != "rustauto") {
        let boards: &[BoardMode] = if target.arch == Architecture::TriCore {
            &[BoardMode::Qemu, BoardMode::Silicon, BoardMode::RamHil]
        } else {
            &[BoardMode::Silicon, BoardMode::RamHil]
        };

        for &tmpl in &[TemplateKind::NoStd, TemplateKind::CFfi] {
            for &board in boards {
                let dest = root.join(format!(
                    "p-{}-{}-{}",
                    tmpl.as_str(),
                    board.as_str(),
                    target.triple.replace('-', "_")
                ));
                let cfg = CliConfig {
                    project_dir: dest.clone(),
                    package_name: Some("ecu-safe".to_string()),
                    target: Some(target.triple.to_string()),
                    template: tmpl,
                    board: Some(board),
                    cpu: None,
                    cores: None,
                    prefix: Some(prefix.clone()),
                    rustup_toolchain: Some("rustauto".to_string()),
                    allow_missing_prefix: false,
                    debuggers: DebuggerSelection::default(),
                    vendor_crates: false,
                    force: false,
                    from_ide: None,
                    ide: VendorIde::Auto,
                    config: None,
                    allow_external_roots: Vec::new(),
                    dry_run: false,
                };
                scaffold_project(&cfg).unwrap();

                let cargo_toml = fs::read_to_string(dest.join("Cargo.toml")).unwrap();
                let config_toml = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();

                let release_section = parse_toml_section(&cargo_toml, "profile.release");
                assert_eq!(
                    parse_toml_value(&release_section, "overflow-checks").as_deref(),
                    Some("true"),
                    "missing overflow-checks = true for {} {:?}",
                    target.triple,
                    tmpl
                );
                assert!(
                    config_toml.contains("\"-Z\", \"emit-stack-sizes\""),
                    "missing -Z emit-stack-sizes for {} {:?} {:?}",
                    target.triple,
                    tmpl,
                    board
                );
                assert!(
                    config_toml.contains("\"--remap-path-prefix=.=/src\""),
                    "missing --remap-path-prefix for {} {:?} {:?}",
                    target.triple,
                    tmpl,
                    board
                );

                let release_args =
                    effective_rustc_args(&cargo_toml, &config_toml, target.triple, true);
                let auto_report = rustauto_targets::validate_rustc_args_detailed(
                    &release_args,
                    &rustauto_targets::SafetyCheckConfig::default(),
                );
                assert!(
                    auto_report.errors.is_empty(),
                    "Auto release validation failed for {} {:?} {:?}: {:?}",
                    target.triple,
                    tmpl,
                    board,
                    auto_report.errors
                );
                assert_eq!(auto_report.effective_profile, "release");

                let release_cfg = rustauto_targets::SafetyCheckConfig {
                    profile: rustauto_targets::SafetyProfile::Release,
                    ack_host_only_target: rustauto_targets::is_host_only_target(target.triple),
                    ..rustauto_targets::SafetyCheckConfig::default()
                };
                let release_report =
                    rustauto_targets::validate_rustc_args_detailed(&release_args, &release_cfg);
                assert!(
                    release_report.errors.is_empty(),
                    "Release validation failed for {} {:?} {:?}: {:?}",
                    target.triple,
                    tmpl,
                    board,
                    release_report.errors
                );

                let debug_args =
                    effective_rustc_args(&cargo_toml, &config_toml, target.triple, false);
                let debug_report = rustauto_targets::validate_rustc_args_detailed(
                    &debug_args,
                    &rustauto_targets::SafetyCheckConfig::default(),
                );
                assert!(
                    debug_report.errors.is_empty(),
                    "Auto debug validation failed for {} {:?} {:?}: {:?}",
                    target.triple,
                    tmpl,
                    board,
                    debug_report.errors
                );
                assert_eq!(debug_report.effective_profile, "debug");
            }
        }
    }
}

#[test]
fn std_templates_do_not_add_nostd_safety_release_flags() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "std_unchanged").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    for target in TARGET_CATALOG.iter().filter(|t| t.os == "rustauto") {
        for &tmpl in &[TemplateKind::Std, TemplateKind::CFfi] {
            let dest = root.join(format!(
                "std-{}-{}",
                tmpl.as_str(),
                target.triple.replace('-', "_")
            ));
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: Some("std-app".to_string()),
                target: Some(target.triple.to_string()),
                template: tmpl,
                board: None,
                cpu: None,
                cores: None,
                prefix: Some(prefix.clone()),
                rustup_toolchain: Some("rustauto".to_string()),
                allow_missing_prefix: false,
                debuggers: DebuggerSelection::default(),
                vendor_crates: false,
                force: false,
                from_ide: None,
                ide: VendorIde::Auto,
                config: None,
                allow_external_roots: Vec::new(),
                dry_run: false,
            };
            scaffold_project(&cfg).unwrap();

            let cargo_toml = fs::read_to_string(dest.join("Cargo.toml")).unwrap();
            let config_toml = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
            assert!(!cargo_toml.contains("overflow-checks"));
            assert!(!config_toml.contains("emit-stack-sizes"));
            assert!(!config_toml.contains("--remap-path-prefix"));
        }
    }
}

#[test]
fn bundled_nostd_demos_and_cli_reference_clang_example_pass_safety_check() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");

    for demo in [
        "examples/cargo-nostd-demo",
        "examples/cargo-c-ffi-demo",
        "examples/cargo-multicore-demo",
    ] {
        let demo_dir = repo_root.join(demo);
        let cargo_toml = fs::read_to_string(demo_dir.join("Cargo.toml")).unwrap();
        let config_toml = fs::read_to_string(demo_dir.join(".cargo/config.toml")).unwrap();

        for target in TARGET_CATALOG.iter().filter(|t| t.os != "rustauto") {
            let release_args = effective_rustc_args(&cargo_toml, &config_toml, target.triple, true);
            let auto_report = rustauto_targets::validate_rustc_args_detailed(
                &release_args,
                &rustauto_targets::SafetyCheckConfig::default(),
            );
            assert!(
                auto_report.errors.is_empty(),
                "{demo} Auto release validation failed for {}: {:?}",
                target.triple,
                auto_report.errors
            );

            let release_cfg = rustauto_targets::SafetyCheckConfig {
                profile: rustauto_targets::SafetyProfile::Release,
                ack_host_only_target: rustauto_targets::is_host_only_target(target.triple),
                ..rustauto_targets::SafetyCheckConfig::default()
            };
            let release_report =
                rustauto_targets::validate_rustc_args_detailed(&release_args, &release_cfg);
            assert!(
                release_report.errors.is_empty(),
                "{demo} Release validation failed for {}: {:?}",
                target.triple,
                release_report.errors
            );
        }
    }

    let cli_doc = fs::read_to_string(repo_root.join("docs/CLI_REFERENCE.md")).unwrap();
    let clang_lines: Vec<&str> = cli_doc
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("rustauto-safety-check clang "))
        .collect();
    assert!(
        !clang_lines.is_empty(),
        "expected standalone Clang example in docs/CLI_REFERENCE.md"
    );
    for line in clang_lines {
        let clang_args: Vec<&str> = line.split_whitespace().skip(2).collect();
        let report = rustauto_targets::validate_clang_args_detailed(
            rustauto_targets::CompilerKind::ClangC,
            &clang_args,
            &rustauto_targets::SafetyCheckConfig::default(),
        );
        assert!(
            report.errors.is_empty(),
            "CLI_REFERENCE.md Clang example failed validation ({line}): {:?}",
            report.errors
        );
        assert_eq!(report.outcome, rustauto_targets::ValidationOutcome::Passed);
        assert_eq!(report.effective_profile, "release");
    }
}

#[test]
fn render_clangd_and_vscode_settings_use_compilation_databases_and_link_rust_dsp() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "ide_templates").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let assets = discover_assets(Some(&prefix)).unwrap();

    for (triple, cpu) in [
        ("tricore-tc162-unknown-none-eabi", "tc37x"),
        ("tricore-tc18-unknown-none-eabi", "tc49x"),
        ("rh850-g3m-unknown-none-eabi", "rh850g3m"),
        ("rh850-g4mh-unknown-none-ccrh", "rh850g4mh"),
    ] {
        let target = lookup_target(triple).unwrap();

        let cmake_clangd = templates::render_clangd(target, cpu, TemplateKind::CmakeCpp);
        assert_eq!(
            cmake_clangd,
            "CompileFlags:\n  CompilationDatabase: build\n"
        );
        assert!(!cmake_clangd.contains("--target="));
        assert!(!cmake_clangd.contains("-mcpu="));
        assert!(!cmake_clangd.contains("-mabi="));
        assert!(!cmake_clangd.contains("-ffreestanding"));

        let cffi_clangd = templates::render_clangd(target, cpu, TemplateKind::CFfi);
        assert_eq!(
            cffi_clangd,
            "CompileFlags:\n  CompilationDatabase: target/rustauto\n"
        );
        assert!(!cffi_clangd.contains("--target="));
        assert!(!cffi_clangd.contains("-mcpu="));

        let cmake_settings = templates::render_vscode_settings(
            target,
            TemplateKind::CmakeCpp,
            "rustauto-0.4.0",
            &assets,
        );
        assert!(cmake_settings.contains("\"rust-analyzer.linkedProjects\""));
        assert!(cmake_settings.contains("\"rust_dsp/Cargo.toml\""));
        assert!(cmake_settings.contains("\"rust-analyzer.server.extraEnv\""));
        assert!(cmake_settings.contains("\"RUSTUP_TOOLCHAIN\": \"rustauto-0.4.0\""));
        assert!(cmake_settings.contains("\"rust-analyzer.check.command\": \"clippy\""));
        assert!(cmake_settings.contains("\"rust-analyzer.check.allTargets\": false"));
        assert!(cmake_settings.contains("\"--offline\""));
        assert!(cmake_settings.contains("\"rust-analyzer.procMacro.enable\": true"));
        assert!(cmake_settings.contains("--compile-commands-dir=${workspaceFolder}/build"));
        assert!(!cmake_settings.contains("rustauto.svdFile"));

        let autosar_settings = templates::render_vscode_settings(
            target,
            TemplateKind::AutosarSwc,
            "rustauto-0.4.0",
            &assets,
        );
        assert!(autosar_settings.contains("\"rust_swc/Cargo.toml\""));
        assert!(autosar_settings.contains("\"rust-analyzer.check.command\": \"clippy\""));
        assert!(autosar_settings.contains("\"rust-analyzer.check.allTargets\": false"));
        assert!(autosar_settings.contains("\"--offline\""));
        assert!(autosar_settings.contains("\"rust-analyzer.procMacro.enable\": true"));
        assert!(!autosar_settings.contains("rustauto.svdFile"));

        let cffi_settings = templates::render_vscode_settings(
            target,
            TemplateKind::CFfi,
            "rustauto-0.4.0",
            &assets,
        );
        assert!(
            cffi_settings.contains("--compile-commands-dir=${workspaceFolder}/target/rustauto")
        );
        assert!(!cffi_settings.contains("rustauto.svdFile"));
    }
}

#[cfg(unix)]
#[test]
fn c_ffi_clang_tidy_task_reads_compile_commands_and_handles_spaces() {
    use std::os::unix::fs::PermissionsExt;

    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "cffi_clang_tidy_exec").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let args_log = root.join("clang_tidy_args.txt");

    let stub_tidy = prefix.join("bin").join("clang-tidy");
    fs::write(
        &stub_tidy,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\n",
            args_log.display()
        ),
    )
    .unwrap();
    let mut perms = fs::metadata(&stub_tidy).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&stub_tidy, perms).unwrap();

    let dest = root.join("ecu-cffi");
    scaffold_project(&CliConfig {
        project_dir: dest.clone(),
        package_name: Some("ecu-cffi".to_string()),
        target: Some("rh850-g4mh-unknown-none-ccrh".to_string()),
        template: TemplateKind::CFfi,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto-0.4.0".to_string()),
        debuggers: DebuggerSelection::none(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();

    let db_dir = dest.join("target").join("rustauto");
    fs::create_dir_all(&db_dir).unwrap();
    let spaced_file = dest.join("csrc").join("my sensor driver.c");
    let compile_db = format!(
        r#"[
  {{"directory": "{dir}", "file": "csrc/native_c.c", "arguments": ["clang", "-mabi=ccrh", "-c", "csrc/native_c.c"]}},
  {{"directory": "{dir}", "file": "{spaced}", "arguments": ["clang", "-mabi=ccrh", "-c", "{spaced}"]}},
  {{"directory": "{dir}", "file": "csrc/native_c.c", "arguments": ["clang", "-mabi=ccrh", "-c", "csrc/native_c.c"]}}
]
"#,
        dir = templates::escape_quoted(&dest.display().to_string()),
        spaced = templates::escape_quoted(&spaced_file.display().to_string()),
    );
    fs::write(db_dir.join("compile_commands.json"), compile_db).unwrap();

    let tasks_raw = fs::read_to_string(dest.join(".vscode/tasks.json")).unwrap();
    let tasks_json = rustauto_targets::json::parse_json(&tasks_raw).unwrap();
    let tidy_task = tasks_json
        .as_object()
        .unwrap()
        .get("tasks")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|t| {
            t.as_object()
                .and_then(|m| m.get("label"))
                .and_then(|v| v.as_str())
                == Some("RustAuto: Analyze (clang-tidy)")
        })
        .unwrap()
        .as_object()
        .unwrap();

    let cmd = tidy_task.get("command").unwrap().as_str().unwrap();
    let args: Vec<&str> = tidy_task
        .get("args")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();

    let status = std::process::Command::new(cmd)
        .args(&args)
        .current_dir(&dest)
        .status()
        .expect("execute generated clang-tidy task command");
    assert!(status.success(), "generated clang-tidy task failed");

    let recorded: Vec<String> = fs::read_to_string(&args_log)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        recorded,
        vec![
            "-p".to_string(),
            "target/rustauto".to_string(),
            dest.join("csrc/native_c.c").display().to_string(),
            spaced_file.display().to_string(),
        ]
    );
}

#[test]
fn generated_bsp_build_rs_uses_result_and_passes_clippy_lints() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_build_rs_clippy").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    let cases = [
        (
            "rh850-silicon",
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "rh850-ccrh-silicon",
            "rh850-g4mh-unknown-none-ccrh",
            BoardMode::Silicon,
        ),
        (
            "tc4-ram-hil",
            "tricore-tc18-unknown-none-eabi",
            BoardMode::RamHil,
        ),
        (
            "tc3-silicon",
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Silicon,
        ),
    ];

    let clippy_available = std::process::Command::new("cargo")
        .args(["clippy", "--version"])
        .output()
        .is_ok_and(|o| o.status.success());

    for (name, triple, board) in cases {
        let dest = root.join(name);
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some(triple.to_string()),
            template: TemplateKind::NoStd,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        scaffold_project(&cfg).unwrap();

        let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
        assert!(
            build_rs.contains("fn main() -> Result<(), Box<dyn Error>>"),
            "expected Result-returning main in {name}/build.rs:\n{build_rs}"
        );
        assert!(
            !build_rs.contains(".expect("),
            "unexpected .expect( in {name}/build.rs"
        );
        assert!(
            !build_rs.contains(".unwrap("),
            "unexpected .unwrap( in {name}/build.rs"
        );
        assert!(
            !build_rs.contains("panic!("),
            "unexpected panic!( in {name}/build.rs"
        );
        assert!(
            !build_rs.contains("assert!("),
            "unexpected assert!( in {name}/build.rs"
        );

        // Compile/Clippy-check the generated build.rs as a host binary crate
        // with the exact [lints.clippy] table emitted by render_cargo_toml.
        let check_dir = root.join(format!("check_{name}"));
        fs::create_dir_all(check_dir.join("src")).unwrap();
        fs::write(
            check_dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"check_{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n{}",
                name.replace('-', "_"),
                templates::AUTOMOTIVE_NOSTD_CLIPPY_LINTS
            ),
        )
        .unwrap();
        fs::write(check_dir.join("src/main.rs"), &build_rs).unwrap();

        if clippy_available {
            let out = std::process::Command::new("cargo")
                .current_dir(&check_dir)
                .args(["clippy", "--offline", "--", "-D", "warnings"])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "cargo clippy failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        } else {
            let out = std::process::Command::new("cargo")
                .current_dir(&check_dir)
                .args(["check", "--offline"])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "cargo check failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
fn fails_closed_on_missing_prefix_and_supports_allow_missing_prefix() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "fail_closed_prefix").unwrap();
    let root = root_guard.path().to_path_buf();
    let missing_prefix = root.join("does_not_exist");
    let empty_home = root.join("empty_home");
    let outside = root.join("outside");
    fs::create_dir_all(&empty_home).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // 1. CLI flag --allow-missing-prefix parses and rejects inline values
    let CliAction::Run(parsed) =
        parse_cli_args(&svec(&["my-ecu", "--allow-missing-prefix"])).unwrap()
    else {
        panic!("expected Run action");
    };
    assert!(parsed.allow_missing_prefix);
    assert!(parse_cli_args(&svec(&["my-ecu", "--allow-missing-prefix=true"])).is_err());

    // 2. Nonexistent --prefix fails closed and creates no directory
    let dest_cli = root.join("proj_missing_cli");
    let cfg_cli = CliConfig {
        project_dir: dest_cli.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(missing_prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let err_cli =
        scaffold_project_with_context(&cfg_cli, None, Some(&outside), |_| None).unwrap_err();
    assert!(
        err_cli.contains(&missing_prefix.display().to_string()),
        "err={err_cli}"
    );
    assert!(err_cli.contains("--prefix"), "err={err_cli}");
    assert!(err_cli.contains("--allow-missing-prefix"), "err={err_cli}");
    assert!(
        !dest_cli.exists(),
        "project dir must not be created when --prefix does not exist"
    );

    // 3. Nonexistent RUSTAUTO_PREFIX env var fails closed even when inside a repo
    let dest_env = root.join("proj_missing_env");
    let cfg_env = CliConfig {
        project_dir: dest_env.clone(),
        prefix: None,
        ..cfg_cli.clone()
    };
    let missing_os = OsString::from(missing_prefix.as_os_str());
    let err_env = scaffold_project_with_env(&cfg_env, |k| {
        if k == "RUSTAUTO_PREFIX" {
            Some(missing_os.clone())
        } else {
            None
        }
    })
    .unwrap_err();
    assert!(err_env.contains("RUSTAUTO_PREFIX"), "err={err_env}");
    assert!(
        err_env.contains(&missing_prefix.display().to_string()),
        "err={err_env}"
    );
    assert!(err_env.contains("--allow-missing-prefix"), "err={err_env}");
    assert!(
        !dest_env.exists(),
        "project dir must not be created when RUSTAUTO_PREFIX does not exist"
    );

    // 4. No discoverable toolchain outside repo fails closed and creates no directory
    let dest_none = root.join("proj_no_toolchain");
    let cfg_none = CliConfig {
        project_dir: dest_none.clone(),
        prefix: None,
        ..cfg_cli.clone()
    };
    let empty_home_os = OsString::from(empty_home.as_os_str());
    let err_none = scaffold_project_with_context(&cfg_none, None, Some(&outside), |k| {
        if k == "HOME" {
            Some(empty_home_os.clone())
        } else {
            None
        }
    })
    .unwrap_err();
    assert!(
        err_none.contains("could not locate a RustAuto toolchain root"),
        "err={err_none}"
    );
    assert!(err_none.contains("checked:"), "err={err_none}");
    assert!(
        err_none.contains("--allow-missing-prefix"),
        "err={err_none}"
    );
    assert!(
        !dest_none.exists(),
        "project dir must not be created when no toolchain is discovered"
    );

    // 5. Explicit --allow-missing-prefix succeeds without an installed toolchain
    let dest_allowed = root.join("proj_allow_missing");
    let cfg_allowed = CliConfig {
        project_dir: dest_allowed.clone(),
        prefix: None,
        allow_missing_prefix: true,
        ..cfg_cli
    };
    let summary = scaffold_project_with_context(&cfg_allowed, None, Some(&outside), |k| {
        if k == "HOME" {
            Some(empty_home_os.clone())
        } else {
            None
        }
    })
    .unwrap();
    assert_eq!(
        summary.prefix_dir,
        empty_home.join(".local/rustauto/current")
    );
    assert!(dest_allowed.join("Cargo.toml").is_file());
    assert!(dest_allowed.join("build.rs").is_file());
}

#[test]
fn silicon_scaffolds_wire_bmhd_and_rh850_opbt_while_qemu_and_ram_hil_omit_them() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "silicon_boot_headers").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. TC3xx silicon -> .bmhd_0 & .bmhd_0_copy using Tc3xxBmhd
    let tc3_dir = root.join("tc3-silicon");
    scaffold_project(&CliConfig {
        project_dir: tc3_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let tc3_toml = fs::read_to_string(tc3_dir.join("Cargo.toml")).unwrap();
    assert!(tc3_toml.contains("rustauto-bmhd = { path ="), "{tc3_toml}");
    let tc3_main = fs::read_to_string(tc3_dir.join("src/main.rs")).unwrap();
    assert!(
        tc3_main.contains("link_section = \".bmhd_0\""),
        "{tc3_main}"
    );
    assert!(
        tc3_main.contains("link_section = \".bmhd_0_copy\""),
        "{tc3_main}"
    );
    assert!(tc3_main.contains("Tc3xxBmhd::new"), "{tc3_main}");

    // 2. TC4xx silicon -> .bmhd_0 & .bmhd_0_copy using Tc4xxBmhd::new_orig / new_copy
    let tc4_dir = root.join("tc4-silicon");
    scaffold_project(&CliConfig {
        project_dir: tc4_dir.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: true,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let tc4_toml = fs::read_to_string(tc4_dir.join("Cargo.toml")).unwrap();
    assert!(
        tc4_toml.contains("rustauto-bmhd = { path = \"vendor/rustauto-bmhd\" }"),
        "{tc4_toml}"
    );
    assert!(tc4_dir.join("vendor/rustauto-bmhd/Cargo.toml").is_file());
    let tc4_main = fs::read_to_string(tc4_dir.join("src/main.rs")).unwrap();
    assert!(tc4_main.contains("Tc4xxBmhd::new_orig"), "{tc4_main}");
    assert!(tc4_main.contains("Tc4xxBmhd::new_copy"), "{tc4_main}");

    // 3. RH850 silicon -> .opbt using Rh850OptionBytes::default_u2x
    let rh_dir = root.join("rh850-silicon");
    scaffold_project(&CliConfig {
        project_dir: rh_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let rh_toml = fs::read_to_string(rh_dir.join("Cargo.toml")).unwrap();
    assert!(rh_toml.contains("rustauto-bmhd = { path ="), "{rh_toml}");
    let rh_main = fs::read_to_string(rh_dir.join("src/main.rs")).unwrap();
    assert!(rh_main.contains("link_section = \".opbt\""), "{rh_main}");
    assert!(
        rh_main.contains("Rh850OptionBytes::default_u2x()"),
        "{rh_main}"
    );

    // 4. QEMU & RamHil boards must NOT emit BMHD/OPBT or depend on rustauto-bmhd
    let qemu_dir = root.join("tc3-qemu");
    scaffold_project(&CliConfig {
        project_dir: qemu_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert!(
        !fs::read_to_string(qemu_dir.join("Cargo.toml"))
            .unwrap()
            .contains("rustauto-bmhd")
    );
    assert!(
        !fs::read_to_string(qemu_dir.join("src/main.rs"))
            .unwrap()
            .contains(".bmhd_0")
    );

    let ram_hil_dir = root.join("rh850-ram-hil");
    scaffold_project(&CliConfig {
        project_dir: ram_hil_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::RamHil),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert!(
        !fs::read_to_string(ram_hil_dir.join("Cargo.toml"))
            .unwrap()
            .contains("rustauto-bmhd")
    );
    assert!(
        !fs::read_to_string(ram_hil_dir.join("src/main.rs"))
            .unwrap()
            .contains(".opbt")
    );
}

#[test]
fn bsp_and_c_ffi_build_rs_pass_parent_and_common_include_paths_and_share_llvm_mc_discovery() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_include_paths").unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);
    let expected_bsp_root = prefix.join("share").join("rustauto");
    let expected_bsp_common = expected_bsp_root.join("bsp").join("common");
    let expected_prefix_bin = prefix.join("bin");

    let cases = [
        (
            "rh850-default-silicon",
            "rh850-g4mh-unknown-none-eabi",
            None,
            "bsp/rh850-u2x/start.s",
            false,
        ),
        (
            "rh850-ccrh-silicon",
            "rh850-g4mh-unknown-none-ccrh",
            Some(BoardMode::Silicon),
            "bsp/rh850-u2x/start.s",
            true,
        ),
        (
            "rh850-ram-hil",
            "rh850-g4mh-unknown-none-eabi",
            Some(BoardMode::RamHil),
            "bsp/rh850-u2x/start_ram.s",
            false,
        ),
        (
            "tc3-silicon",
            "tricore-tc162-unknown-none-eabi",
            Some(BoardMode::Silicon),
            "bsp/tricore-tc3xx/start.s",
            false,
        ),
        (
            "tc4-silicon",
            "tricore-tc18-unknown-none-eabi",
            Some(BoardMode::Silicon),
            "bsp/tricore-tc4xx/start.s",
            false,
        ),
        (
            "tc4-ram-hil",
            "tricore-tc18-unknown-none-eabi",
            Some(BoardMode::RamHil),
            "bsp/tricore-tc4xx/start_ram.s",
            false,
        ),
    ];

    for &template in &[TemplateKind::NoStd, TemplateKind::CFfi] {
        for (name, triple, board, expected_start_rel, expect_ccrh) in cases {
            let dest = root.join(format!("{}-{name}", template.as_str()));
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: None,
                target: Some(triple.to_string()),
                template,
                board,
                cpu: None,
                cores: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::none(),
                vendor_crates: false,
                force: false,
                from_ide: None,
                ide: VendorIde::Auto,
                config: None,
                allow_external_roots: Vec::new(),
                dry_run: false,
            };
            scaffold_project(&cfg).unwrap();

            let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
            assert!(
                build_rs.contains(expected_start_rel),
                "missing {expected_start_rel} in {} {name} build.rs:\n{build_rs}",
                template.as_str()
            );
            assert!(
                build_rs.contains(&format!(
                    "let bsp_root = \"{}\";",
                    templates::escape_rust_string(&expected_bsp_root.to_string_lossy())
                )),
                "missing bsp_root binding in {} {name} build.rs:\n{build_rs}",
                template.as_str()
            );
            assert!(
                build_rs.contains(&format!(
                    "let bsp_common = \"{}\";",
                    templates::escape_rust_string(&expected_bsp_common.to_string_lossy())
                )),
                "missing bsp_common binding in {} {name} build.rs:\n{build_rs}",
                template.as_str()
            );
            assert!(
                    build_rs.contains(
                        ".arg(\"-I\")\n        .arg(bsp_root)\n        .arg(\"-I\")\n        .arg(bsp_common);"
                    ),
                    "missing both -I flags in {} {name} build.rs:\n{build_rs}",
                    template.as_str()
                );
            assert!(
                build_rs.contains("println!(\"cargo:rerun-if-changed={start_src}\");"),
                "missing start_src rerun-if-changed in {} {name} build.rs",
                template.as_str()
            );
            assert!(
                build_rs.contains("println!(\"cargo:rerun-if-changed={bsp_common}\");"),
                "missing bsp_common rerun-if-changed in {} {name} build.rs",
                template.as_str()
            );
            assert!(
                build_rs.contains("println!(\"cargo:rerun-if-env-changed=LLVM_MC\");"),
                "missing LLVM_MC rerun-if-env-changed in {} {name} build.rs",
                template.as_str()
            );
            assert!(
                build_rs
                    .contains("println!(\"cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR\");"),
                "missing RUSTAUTO_TOOLCHAIN_DIR rerun-if-env-changed in {} {name} build.rs",
                template.as_str()
            );
            assert!(
                build_rs.contains("fn locate_llvm_mc() -> PathBuf"),
                "missing shared locate_llvm_mc helper in {} {name} build.rs",
                template.as_str()
            );
            assert!(
                build_rs.contains("env::var(\"LLVM_MC\")")
                    && build_rs.contains("env::var(\"RUSTAUTO_TOOLCHAIN_DIR\")")
                    && build_rs.contains("env::var(\"RUSTC\")")
                    && build_rs.contains(&templates::escape_rust_string(
                        &expected_prefix_bin.to_string_lossy()
                    ))
                    && build_rs.contains("PathBuf::from(\"llvm-mc\")"),
                "incomplete llvm-mc discovery chain in {} {name} build.rs:\n{build_rs}",
                template.as_str()
            );
            assert_eq!(
                build_rs.contains("-defsym=RH850_CCRH=1"),
                expect_ccrh,
                "unexpected RH850_CCRH flag state in {} {name} build.rs",
                template.as_str()
            );
        }
    }

    // c-ffi for QEMU and std targets should omit BSP assembly helper & Command import
    for (name, triple, board) in [
        (
            "cffi-tc3-qemu",
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
        ),
        (
            "cffi-tc3-std",
            "tricore-tc162-unknown-rustauto-eabi",
            BoardMode::Silicon,
        ),
    ] {
        let dest = root.join(name);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some(triple.to_string()),
            template: TemplateKind::CFfi,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();
        let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
        assert!(
            !build_rs.contains("fn locate_llvm_mc"),
            "unexpected locate_llvm_mc in {name}/build.rs"
        );
        assert!(
            !build_rs.contains("use std::process::Command;"),
            "unexpected unused Command import in {name}/build.rs"
        );
    }
}

#[test]
fn validate_resolved_assets_handles_bsp_root_edge_cases() {
    let base = ResolvedAssets {
        prefix_dir: PathBuf::from("/opt/rustauto"),
        bsp_dir: PathBuf::from("bsp"),
        cmake_dir: PathBuf::from("/opt/rustauto/share/rustauto/cmake"),
        crates_dir: PathBuf::from("/opt/rustauto/share/rustauto/crates"),
    };

    // Single-component relative bsp_dir ("bsp") has empty parent "" -> falls back cleanly to "."
    validate_resolved_assets(&base).unwrap();
    let target = lookup_target("rh850-g4mh-unknown-none-eabi").unwrap();
    let build_rs =
        templates::render_bsp_build_rs(target, target.default_cpu, BoardMode::Silicon, &base);
    assert!(build_rs.contains("let bsp_root = \".\";"), "{build_rs}");
    assert!(
        build_rs.contains("let bsp_common = \"bsp/common\";"),
        "{build_rs}"
    );

    // Empty bsp_dir fails with a clear error
    let empty_bsp = ResolvedAssets {
        bsp_dir: PathBuf::new(),
        ..base.clone()
    };
    let err_empty = validate_resolved_assets(&empty_bsp).unwrap_err();
    assert!(
        err_empty.contains("bsp_dir") && err_empty.contains("empty"),
        "err={err_empty}"
    );

    // Root path "/" has no parent directory -> fails with a clear error
    let root_bsp = ResolvedAssets {
        bsp_dir: PathBuf::from("/"),
        ..base.clone()
    };
    let err_root = validate_resolved_assets(&root_bsp).unwrap_err();
    assert!(
        err_root.contains("bsp_dir") && err_root.contains("parent"),
        "err={err_root}"
    );

    // Control character in bsp_root is rejected
    let ctrl_bsp = ResolvedAssets {
        bsp_dir: PathBuf::from("/tmp/bad\nroot/bsp"),
        ..base
    };
    let err_ctrl = validate_resolved_assets(&ctrl_bsp).unwrap_err();
    assert!(err_ctrl.contains("control character"), "err={err_ctrl}");
}

#[test]
fn generated_c_ffi_build_rs_passes_clippy_lints() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "c_ffi_build_rs_clippy")
            .unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);
    let repo_root = fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let rustauto_cc_path = repo_root.join("crates/rustauto-cc");

    let clippy_available = std::process::Command::new("cargo")
        .args(["clippy", "--version"])
        .output()
        .is_ok_and(|o| o.status.success());

    for (name, triple, board) in [
        (
            "cffi-rh850-silicon",
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "cffi-tc3-qemu",
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
        ),
    ] {
        let dest = root.join(name);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some(triple.to_string()),
            template: TemplateKind::CFfi,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        let build_rs = fs::read_to_string(dest.join("build.rs")).unwrap();
        let check_dir = root.join(format!("check_{name}"));
        fs::create_dir_all(check_dir.join("src")).unwrap();
        fs::write(
                check_dir.join("Cargo.toml"),
                format!(
                    "[package]\nname = \"check_{}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nrustauto-cc = {{ path = \"{}\" }}\n\n{}",
                    name.replace('-', "_"),
                    templates::escape_quoted(&rustauto_cc_path.to_string_lossy()),
                    templates::AUTOMOTIVE_NOSTD_CLIPPY_LINTS
                ),
            )
            .unwrap();
        fs::write(check_dir.join("src/main.rs"), &build_rs).unwrap();

        let args: &[&str] = if clippy_available {
            &["clippy", "--offline", "--", "-D", "warnings"]
        } else {
            &["check", "--offline"]
        };
        let out = std::process::Command::new("cargo")
            .current_dir(&check_dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "cargo {} failed for {name}/build.rs:\nstdout:\n{}\nstderr:\n{}",
            args[0],
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[cfg(unix)]
#[test]
fn generated_bsp_build_rs_resolves_real_bsp_includes_and_discovers_llvm_mc() {
    use std::os::unix::fs::PermissionsExt;

    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "bsp_build_rs_exec").unwrap();
    let root = root_guard.path();
    let repo_root = fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let assets = ResolvedAssets {
        prefix_dir: root.join("unused_prefix"),
        bsp_dir: repo_root.join("bsp"),
        cmake_dir: repo_root.join("cmake"),
        crates_dir: repo_root.join("crates"),
    };

    // Create a mock llvm-mc that verifies every `.include "..."` in the startup
    // assembly file resolves under one of the `-I` directories passed on its CLI.
    let mock_tc = root.join("mock_tc");
    let mock_tc_bin = mock_tc.join("bin");
    fs::create_dir_all(&mock_tc_bin).unwrap();
    let mock_script = r#"#!/usr/bin/env bash
set -euo pipefail
includes=()
out_file=""
src_file=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -I)
      includes+=("$2")
      shift 2
      ;;
    -o)
      out_file="$2"
      shift 2
      ;;
    -*)
      shift
      ;;
    *)
      src_file="$1"
      shift
      ;;
  esac
done
if [[ -z "${src_file}" || -z "${out_file}" ]]; then
  echo "missing src or out" >&2
  exit 2
fi
while IFS= read -r line; do
  if [[ "$line" =~ \.include[[:space:]]+\"([^\"]+)\" ]]; then
    inc="${BASH_REMATCH[1]}"
    found=0
    for dir in "${includes[@]}"; do
      if [[ -f "${dir}/${inc}" ]]; then
        found=1
        break
      fi
    done
    if [[ "$found" -ne 1 ]]; then
      echo "unresolved .include \"${inc}\" from ${src_file} (search paths: ${includes[*]})" >&2
      exit 3
    fi
  fi
done < "${src_file}"
printf 'MOCK_OBJ:%s\n' "${includes[*]}" > "${out_file}"
"#;
    let mock_tc_llvm_mc = mock_tc_bin.join("llvm-mc");
    fs::write(&mock_tc_llvm_mc, mock_script).unwrap();
    fs::set_permissions(&mock_tc_llvm_mc, fs::Permissions::from_mode(0o755)).unwrap();

    // Also place a mock llvm-mc next to a fake rustc to verify RUSTC-parent discovery.
    let mock_rustc_bin = root.join("mock_rustc_bin");
    fs::create_dir_all(&mock_rustc_bin).unwrap();
    let mock_rustc = mock_rustc_bin.join("rustc");
    fs::write(&mock_rustc, "#!/usr/bin/env bash\nexit 0\n").unwrap();
    fs::set_permissions(&mock_rustc, fs::Permissions::from_mode(0o755)).unwrap();
    let mock_rustc_llvm_mc = mock_rustc_bin.join("llvm-mc");
    fs::write(&mock_rustc_llvm_mc, mock_script).unwrap();
    fs::set_permissions(&mock_rustc_llvm_mc, fs::Permissions::from_mode(0o755)).unwrap();

    let real_llvm_mc = [
        repo_root.join("build/toolchain/bin/llvm-mc"),
        repo_root.join("build/llvm-rustc/bin/llvm-mc"),
    ]
    .into_iter()
    .find(|p| p.is_file());

    let cases = [
        (
            "rh850_silicon",
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "rh850_ram_hil",
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::RamHil,
        ),
        (
            "tc3_silicon",
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "tc4_silicon",
            "tricore-tc18-unknown-none-eabi",
            BoardMode::Silicon,
        ),
        (
            "tc4_ram_hil",
            "tricore-tc18-unknown-none-eabi",
            BoardMode::RamHil,
        ),
    ];

    for (name, triple, board) in cases {
        let target = lookup_target(triple).unwrap();
        let build_rs = templates::render_bsp_build_rs(target, target.default_cpu, board, &assets);
        let src_path = root.join(format!("{name}_build.rs"));
        let bin_path = root.join(format!("{name}_build"));
        fs::write(&src_path, &build_rs).unwrap();

        let compile = std::process::Command::new("rustc")
            .args(["--edition=2024", "-o"])
            .arg(&bin_path)
            .arg(&src_path)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "rustc failed for {name}:\n{}",
            String::from_utf8_lossy(&compile.stderr)
        );

        // 1. Run via RUSTAUTO_TOOLCHAIN_DIR discovery
        let out_dir_tc = root.join(format!("out_tc_{name}"));
        fs::create_dir_all(&out_dir_tc).unwrap();
        let run_tc = std::process::Command::new(&bin_path)
            .env_remove("LLVM_MC")
            .env_remove("RUSTC")
            .env("RUSTAUTO_TOOLCHAIN_DIR", &mock_tc)
            .env("OUT_DIR", &out_dir_tc)
            .output()
            .unwrap();
        assert!(
            run_tc.status.success(),
            "build.rs failed via RUSTAUTO_TOOLCHAIN_DIR for {name}:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&run_tc.stdout),
            String::from_utf8_lossy(&run_tc.stderr)
        );
        let obj_tc = fs::read_to_string(out_dir_tc.join("start_bsp.o")).unwrap();
        assert!(
            obj_tc.contains(&repo_root.to_string_lossy().into_owned()),
            "expected bsp_root in mock llvm-mc args for {name}: {obj_tc}"
        );
        assert!(
            obj_tc.contains(&repo_root.join("bsp/common").to_string_lossy().into_owned()),
            "expected bsp_common in mock llvm-mc args for {name}: {obj_tc}"
        );

        // 2. Run via RUSTC-parent discovery
        let out_dir_rustc = root.join(format!("out_rustc_{name}"));
        fs::create_dir_all(&out_dir_rustc).unwrap();
        let run_rustc = std::process::Command::new(&bin_path)
            .env_remove("LLVM_MC")
            .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
            .env("RUSTC", &mock_rustc)
            .env("OUT_DIR", &out_dir_rustc)
            .output()
            .unwrap();
        assert!(
            run_rustc.status.success(),
            "build.rs failed via RUSTC-parent for {name}:\nstderr:\n{}",
            String::from_utf8_lossy(&run_rustc.stderr)
        );

        // 3. When a staged RustAuto llvm-mc is present, verify real startup assembly
        if let Some(ref llvm_mc) = real_llvm_mc {
            let out_dir_real = root.join(format!("out_real_{name}"));
            fs::create_dir_all(&out_dir_real).unwrap();
            let run_real = std::process::Command::new(&bin_path)
                .env("LLVM_MC", llvm_mc)
                .env("OUT_DIR", &out_dir_real)
                .output()
                .unwrap();
            assert!(
                run_real.status.success(),
                "real llvm-mc assembly failed for {name}:\nstderr:\n{}",
                String::from_utf8_lossy(&run_real.stderr)
            );
            assert!(
                fs::metadata(out_dir_real.join("start_bsp.o"))
                    .unwrap()
                    .len()
                    > 0
            );
        }
    }
}

#[test]
fn silicon_tricore_scaffolds_align_bmhd_stad_with_pflash_start_origin() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "silicon_stad_origin").unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();

    // Populate fake prefix with the real generated TC3xx and TC4xx Flash linker scripts.
    let bsp_share = prefix.join("share/rustauto/bsp");
    fs::copy(
        repo_root.join("bsp/tricore-tc3xx/memory.x"),
        bsp_share.join("tricore-tc3xx/memory.x"),
    )
    .unwrap();
    fs::copy(
        repo_root.join("bsp/tricore-tc4xx/memory.x"),
        bsp_share.join("tricore-tc4xx/memory.x"),
    )
    .unwrap();

    for (name, target, bsp_subdir, flash_region) in [
        (
            "tc3-silicon",
            "tricore-tc162-unknown-none-eabi",
            "tricore-tc3xx",
            "PFLASH0",
        ),
        (
            "tc4-silicon",
            "tricore-tc18-unknown-none-eabi",
            "tricore-tc4xx",
            "PFLASH00",
        ),
    ] {
        let proj_dir = root.join(name);
        scaffold_project(&CliConfig {
            project_dir: proj_dir.clone(),
            package_name: None,
            target: Some(target.to_string()),
            template: TemplateKind::NoStd,
            board: Some(BoardMode::Silicon),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        let main_rs = fs::read_to_string(proj_dir.join("src/main.rs")).unwrap();
        assert!(
            main_rs.contains("0x8000_0000"),
            "{name}: expected STAD = 0x8000_0000 in main.rs"
        );

        let cargo_cfg = fs::read_to_string(proj_dir.join(".cargo/config.toml")).unwrap();
        let expected_ld_suffix = format!("bsp/{bsp_subdir}/memory.x");
        assert!(
            cargo_cfg.contains(&expected_ld_suffix),
            "{name}: .cargo/config.toml missing {expected_ld_suffix}:\n{cargo_cfg}"
        );

        let memory_x = fs::read_to_string(bsp_share.join(bsp_subdir).join("memory.x")).unwrap();
        let start_marker = format!(".text._start ORIGIN({flash_region}) : ALIGN(4)");
        let start_pos = memory_x
            .find(&start_marker)
            .unwrap_or_else(|| panic!("{name}: missing `{start_marker}` in memory.x"));
        let trap_pos = memory_x
            .find(".traptab_tc0 : ALIGN(256)")
            .unwrap_or_else(|| panic!("{name}: missing `.traptab_tc0` in memory.x"));
        assert!(
            start_pos < trap_pos,
            "{name}: .text._start must precede .traptab_tc0 in memory.x"
        );
    }
}
#[test]
fn debugger_profile_and_all_renderers_cover_full_target_cpu_board_abi_matrix() {
    let _tmp = PrivateTempDir::new("dbg_profile_matrix").unwrap();
    let prefix = make_mock_prefix(_tmp.path());
    let assets = discover_assets(Some(&prefix)).unwrap();
    for target in TARGET_CATALOG {
        let valid_boards: &[BoardMode] = match target.arch {
            Architecture::TriCore => &[BoardMode::Qemu, BoardMode::Silicon, BoardMode::RamHil],
            Architecture::Rh850 => &[BoardMode::Iss, BoardMode::Silicon, BoardMode::RamHil],
        };
        let valid_templates: &[TemplateKind] = if target.os == "rustauto" {
            &[TemplateKind::Std, TemplateKind::CFfi]
        } else {
            &[
                TemplateKind::NoStd,
                TemplateKind::CFfi,
                TemplateKind::CmakeCpp,
                TemplateKind::AutosarSwc,
            ]
        };

        for &cpu in target.allowed_cpus {
            let (expected_device, expected_ude_core, expected_winidea_core) = match cpu {
                "tc27x" => ("TC277TP", "Core0", "CPU0"),
                "tc37x" => ("TC377TP", "Core0", "CPU0"),
                "tc39x" => ("TC397XP", "Core0", "CPU0"),
                "tc49x" => ("TC499XE", "Core0", "CPU0"),
                "tc4dx" => ("TC4D9XP", "Core0", "CPU0"),
                "rh850g3m" | "rh850g3kh" => ("R7F701587", "PE1", "PE1"),
                "rh850g4mh" | "rh850g4mh-fxu" => ("R7F702544", "PE0", "PE0"),
                other => panic!("unexpected catalog CPU '{other}' for {}", target.triple),
            };

            for &board in valid_boards {
                let expected_mode = match board {
                    BoardMode::Silicon => "flash",
                    BoardMode::Qemu | BoardMode::Iss | BoardMode::RamHil => "ram",
                };
                let expected_port = if board == BoardMode::Qemu { 1234 } else { 2331 };

                let bsp = templates::select_bsp(target, cpu, board);
                assert_eq!(
                    bsp.t32_cpu, expected_device,
                    "select_bsp t32_cpu mismatch for {} / {} / {:?}",
                    target.triple, cpu, board
                );
                assert_eq!(bsp.gdb_port, expected_port);

                for &template in valid_templates {
                    let expected_entry = if target.os == "rustauto" || template.is_cmake() {
                        "main"
                    } else if target.abi == "ccrh" {
                        "_rust_main"
                    } else {
                        "rust_main"
                    };
                    let (
                        expected_debug_elf,
                        expected_release_elf,
                        expected_debug_flash_base,
                        expected_release_flash_base,
                    ) = if template.is_cmake() {
                        (
                            "build/app.elf".to_string(),
                            "build-release/app.elf".to_string(),
                            "build/app".to_string(),
                            "build-release/app".to_string(),
                        )
                    } else {
                        let d = format!("target/{}/debug/app", target.triple);
                        let r = format!("target/{}/release/app", target.triple);
                        (d.clone(), r.clone(), d, r)
                    };

                    let profile = templates::DebuggerProfile::resolve(target, cpu, template, board);
                    assert_eq!(profile.device_name, expected_device);
                    assert_eq!(profile.ude_core, expected_ude_core);
                    assert_eq!(profile.winidea_core, expected_winidea_core);
                    assert_eq!(profile.t32_default_mode, expected_mode);
                    assert_eq!(profile.entry_symbol, expected_entry);
                    assert_eq!(profile.gdb_port, expected_port);

                    let artifacts = templates::DebuggerProfile::artifacts("app", target, template);
                    assert_eq!(artifacts.debug_elf, expected_debug_elf);
                    assert_eq!(artifacts.release_elf, expected_release_elf);
                    assert_eq!(artifacts.debug_flash_base, expected_debug_flash_base);
                    assert_eq!(artifacts.release_flash_base, expected_release_flash_base);

                    let cmm = templates::render_debug_cmm("app", target, cpu, template, board);
                    assert!(
                        cmm.contains("ENTRY &elf &cpu &mode"),
                        "missing ENTRY override in debug.cmm for {} / {}",
                        target.triple,
                        cpu
                    );
                    assert!(
                        cmm.contains(&format!("&elf=\"{expected_debug_elf}\"")),
                        "wrong &elf in debug.cmm for {} / {:?}: {cmm}",
                        target.triple,
                        template
                    );
                    assert!(
                        cmm.contains(&format!("&cpu=\"{expected_device}\"")),
                        "wrong &cpu in debug.cmm for {} / {}: {cmm}",
                        target.triple,
                        cpu
                    );
                    assert!(
                        cmm.contains(&format!("&mode=\"{expected_mode}\"")),
                        "wrong &mode in debug.cmm for {} / {:?}: {cmm}",
                        target.triple,
                        board
                    );
                    assert!(
                        cmm.contains(&format!("IF sYmbol.EXIST({expected_entry})"))
                            && cmm.contains(&format!("Break.Set {expected_entry} /Program")),
                        "wrong entry breakpoint in debug.cmm for {} / {:?}: {cmm}",
                        target.triple,
                        template
                    );

                    let wsx =
                        templates::render_pls_ude_wsx("app", target, cpu, template, board, &assets);
                    assert!(wsx.contains(&format!("<Device>{expected_device}</Device>")));
                    assert!(wsx.contains(&format!("<Core>{expected_ude_core}</Core>")));
                    assert!(
                        wsx.contains(&format!("<BinaryPath>{expected_debug_elf}</BinaryPath>"))
                    );
                    assert!(wsx.contains(&format!(
                        "<Breakpoint Symbol=\"{expected_entry}\" Enabled=\"true\" />"
                    )));

                    let xjrf = templates::render_winidea_xjrf(
                        "app", target, cpu, template, board, &assets,
                    );
                    assert!(xjrf.contains(&format!("<Device>{expected_device}</Device>")));
                    assert!(xjrf.contains(&format!("<SubCPU>{expected_device}</SubCPU>")));
                    assert!(xjrf.contains(&format!("<Core>{expected_winidea_core}</Core>")));
                    assert!(xjrf.contains(&format!("Path=\"{expected_debug_elf}\"")));
                    assert!(xjrf.contains(&format!(
                        "<Breakpoint Symbol=\"{expected_entry}\" Enabled=\"true\" />"
                    )));

                    if target.arch == Architecture::Rh850 {
                        let mtpj =
                            templates::render_csplus_mtpj("app", target, cpu, template, board);
                        assert!(mtpj.contains(&format!("<Device>{expected_device}</Device>")));
                        assert!(mtpj.contains(&format!("<CpuCore>{expected_ude_core}</CpuCore>")));
                        assert!(mtpj.contains(&format!("Path=\"{expected_debug_elf}\"")));
                        assert!(mtpj.contains(&format!(
                            "<Breakpoint Symbol=\"{expected_entry}\" Enabled=\"true\" />"
                        )));

                        let csplus_py =
                            templates::render_csplus_debug_py("app", target, cpu, template, board);
                        assert!(
                            csplus_py.contains(&format!("ELF_PATH = \"{expected_debug_elf}\""))
                        );
                        assert!(csplus_py.contains(&format!("DEVICE_ID = \"{expected_device}\"")));
                        assert!(
                            csplus_py.contains(&format!("ENTRY_SYMBOL = \"{expected_entry}\""))
                        );

                        let e2_launch =
                            templates::render_e2studio_launch("app", target, cpu, template, board);
                        assert!(e2_launch.contains(&format!(
                            "key=\"com.renesas.cdt.core.targetDevice\" value=\"{expected_device}\""
                        )));
                        assert!(e2_launch.contains(&format!(
                            "key=\"org.eclipse.cdt.launch.PROGRAM_NAME\" value=\"{expected_debug_elf}\""
                        )));
                        assert!(e2_launch.contains(&format!(
                            "key=\"org.eclipse.cdt.debug.gdbjtag.core.stopAt\" value=\"{expected_entry}\""
                        )));
                        assert!(e2_launch.contains(&format!(
                            "key=\"org.eclipse.cdt.debug.gdbjtag.core.initCommands\" value=\"break {expected_entry}&#10;break _halt\""
                        )));
                    }

                    let launch = templates::render_vscode_launch(
                        "app", target, cpu, template, board, &assets,
                    );
                    assert!(launch.contains(&format!(
                        "\"program\": \"${{workspaceFolder}}/{expected_debug_elf}\""
                    )));
                    assert!(launch.contains(&format!(
                        "\"program\": \"${{workspaceFolder}}/{expected_release_elf}\""
                    )));
                    assert!(launch.contains(&format!("\"text\": \"break {expected_entry}\"")));
                    assert!(launch.contains(&format!(
                        "\"miDebuggerServerAddress\": \"localhost:{expected_port}\""
                    )));

                    let tasks = templates::render_vscode_tasks(
                        "app", target, cpu, template, board, &assets,
                    );
                    assert!(
                        tasks.contains(&format!("\"${{workspaceFolder}}/{expected_debug_elf}\""))
                    );
                    assert!(tasks.contains(&format!(
                        "\"${{workspaceFolder}}/{expected_debug_flash_base}.hex\""
                    )));
                    assert!(tasks.contains(&format!(
                        "\"${{workspaceFolder}}/{expected_debug_flash_base}.srec\""
                    )));
                    assert!(
                        tasks.contains(&format!("\"${{workspaceFolder}}/{expected_release_elf}\""))
                    );
                    assert!(tasks.contains(&format!(
                        "\"${{workspaceFolder}}/{expected_release_flash_base}.hex\""
                    )));
                    assert!(tasks.contains(&format!(
                        "\"${{workspaceFolder}}/{expected_release_flash_base}.srec\""
                    )));

                    let gdb = templates::render_gdbinit("app", target, template, board, &assets);
                    assert!(gdb.contains(&format!("break {expected_entry}\n")));
                    assert!(gdb.contains(&format!("target remote localhost:{expected_port}")));
                }
            }
        }
    }
}

#[test]
fn scaffolds_tc39x_silicon_and_rh850_ccrh_end_to_end_debugger_configs() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "debugger_metadata_e2e")
            .unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);

    // Scenario 1: TriCore TC39x silicon Flash project
    let tc39x_dir = root.join("tc39x-ecu");
    scaffold_project(&CliConfig {
        project_dir: tc39x_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: Some("tc39x".to_string()),
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();

    let tc_cmm = fs::read_to_string(tc39x_dir.join("debug.cmm")).unwrap();
    assert!(tc_cmm.contains("&cpu=\"TC397XP\""));
    assert!(tc_cmm.contains("&mode=\"flash\""));
    assert!(tc_cmm.contains("FLASH.ReProgram ALL /Erase"));
    assert!(tc_cmm.contains("Break.Set rust_main /Program"));

    let tc_wsx = fs::read_to_string(tc39x_dir.join("debug.wsx")).unwrap();
    assert!(tc_wsx.contains("<Device>TC397XP</Device>"));
    assert!(tc_wsx.contains("Symbol=\"rust_main\""));

    let tc_xjrf = fs::read_to_string(tc39x_dir.join("debug.xjrf")).unwrap();
    assert!(tc_xjrf.contains("<Device>TC397XP</Device>"));
    assert!(tc_xjrf.contains("Symbol=\"rust_main\""));

    // Scenario 2: RH850 G3M and G4MH CC-RH projects across all five debuggers
    for (dir_name, triple, expected_device) in [
        ("rh850-g3m-ccrh", "rh850-g3m-unknown-none-ccrh", "R7F701587"),
        (
            "rh850-g4mh-ccrh",
            "rh850-g4mh-unknown-none-ccrh",
            "R7F702544",
        ),
    ] {
        let dest = root.join(dir_name);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some(triple.to_string()),
            template: TemplateKind::NoStd,
            board: None,
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
        assert!(launch.contains("\"text\": \"break _rust_main\""));
        assert!(!launch.contains("\"text\": \"break rust_main\""));

        let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
        assert!(cmm.contains(&format!("&cpu=\"{expected_device}\"")));
        assert!(cmm.contains("&mode=\"flash\""));
        assert!(cmm.contains("IF sYmbol.EXIST(_rust_main)"));
        assert!(cmm.contains("Break.Set _rust_main /Program"));
        assert!(!cmm.contains("Break.Set rust_main /Program"));

        let gdb = fs::read_to_string(dest.join(".gdbinit")).unwrap();
        assert!(gdb.contains("break _rust_main\n"));
        assert!(!gdb.contains("break rust_main\n"));

        let wsx = fs::read_to_string(dest.join("debug.wsx")).unwrap();
        assert!(wsx.contains(&format!("<Device>{expected_device}</Device>")));
        assert!(wsx.contains("Symbol=\"_rust_main\""));
        assert!(!wsx.contains("Symbol=\"rust_main\""));

        let xjrf = fs::read_to_string(dest.join("debug.xjrf")).unwrap();
        assert!(xjrf.contains(&format!("<Device>{expected_device}</Device>")));
        assert!(xjrf.contains("Symbol=\"_rust_main\""));
        assert!(!xjrf.contains("Symbol=\"rust_main\""));

        let mtpj = fs::read_to_string(dest.join("debug_csplus.mtpj")).unwrap();
        assert!(mtpj.contains(&format!("<Device>{expected_device}</Device>")));
        assert!(mtpj.contains("Symbol=\"_rust_main\""));
        assert!(!mtpj.contains("Symbol=\"rust_main\""));

        let csplus_py = fs::read_to_string(dest.join("debug_csplus.py")).unwrap();
        assert!(csplus_py.contains(&format!("DEVICE_ID = \"{expected_device}\"")));
        assert!(csplus_py.contains("ENTRY_SYMBOL = \"_rust_main\""));
        assert!(!csplus_py.contains("ENTRY_SYMBOL = \"rust_main\""));

        let e2_launch = fs::read_to_string(dest.join("debug-e2studio.launch")).unwrap();
        assert!(e2_launch.contains(&format!("value=\"{expected_device}\"")));
        assert!(
            e2_launch
                .contains("key=\"org.eclipse.cdt.debug.gdbjtag.core.stopAt\" value=\"_rust_main\"")
        );
        assert!(e2_launch.contains("break _rust_main&#10;break _halt"));
        assert!(!e2_launch.contains("value=\"rust_main\""));
    }
}
#[test]
fn scaffold_templates_wire_rustauto_image_in_cmake_and_vscode_tasks() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "rustauto-new-flash-image")
            .unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);

    let cmake_dir = root.join("ecu-cmake");
    scaffold_project(&CliConfig {
        project_dir: cmake_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::none(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let cmake_lists = fs::read_to_string(cmake_dir.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake_lists.contains("option(RUSTAUTO_ENABLE_FLASH_IMAGES"),
        "{cmake_lists}"
    );
    assert!(
        cmake_lists.contains("rustauto_add_flash_images(ecu-cmake"),
        "{cmake_lists}"
    );
    assert!(
        cmake_lists.contains("rustauto_add_memory_report(ecu-cmake"),
        "{cmake_lists}"
    );
    let cmake_tasks = fs::read_to_string(cmake_dir.join(".vscode/tasks.json")).unwrap();
    assert!(
        cmake_tasks.contains("RustAuto: Export Flash Images (Debug)"),
        "{cmake_tasks}"
    );
    assert!(
        cmake_tasks.contains("RustAuto: Export Flash Images (Release)"),
        "{cmake_tasks}"
    );
    assert!(cmake_tasks.contains("rustauto-image"), "{cmake_tasks}");
    assert!(
        cmake_tasks.contains("RustAuto: Memory Report (Release)"),
        "{cmake_tasks}"
    );
    assert!(cmake_tasks.contains("rustauto-size"), "{cmake_tasks}");

    let rust_dir = root.join("ecu-nostd");
    scaffold_project(&CliConfig {
        project_dir: rust_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::none(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let rust_tasks = fs::read_to_string(rust_dir.join(".vscode/tasks.json")).unwrap();
    assert!(
        rust_tasks.contains("RustAuto: Export Flash Images (Debug)"),
        "{rust_tasks}"
    );
    assert!(
        rust_tasks.contains("RustAuto: Export Flash Images (Release)"),
        "{rust_tasks}"
    );
    assert!(rust_tasks.contains("rustauto-image"), "{rust_tasks}");
    assert!(rust_tasks.contains("rustauto-size"), "{rust_tasks}");
}

#[test]
fn test_scaffold_autosar_swc_tricore_and_rh850() {
    let _tmp = PrivateTempDir::new("autosar_swc").unwrap();
    let root = _tmp.path();
    let prefix = make_mock_prefix(root);

    assert_eq!(
        TemplateKind::parse("autosar-swc").unwrap(),
        TemplateKind::AutosarSwc
    );
    assert_eq!(TemplateKind::AutosarSwc.as_str(), "autosar-swc");
    assert!(TemplateKind::AutosarSwc.is_cmake());

    // 1. TriCore AUTOSAR SW-C scaffold
    let tc_dir = root.join("ecu-tc37");
    let tc_summary = scaffold_project(&CliConfig {
        project_dir: tc_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::AutosarSwc,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(tc_summary.template, TemplateKind::AutosarSwc);
    assert_eq!(tc_summary.board, BoardMode::Qemu);

    for rel in [
        "CMakeLists.txt",
        "CMakePresets.json",
        "include/Compiler_Cfg.h",
        "include/MemMap.h",
        "include/Swc_MemMap.h",
        "include/Rte_Swc.h",
        "include/bsw_stub.h",
        "src/bsw_stub.c",
        "src/main.c",
        "rust_swc/Cargo.toml",
        "rust_swc/rust-toolchain.toml",
        "rust_swc/cbindgen.toml",
        "rust_swc/src/lib.rs",
        ".clangd",
        ".clang-tidy",
        ".vscode/settings.json",
        ".vscode/tasks.json",
        ".vscode/launch.json",
        ".gitignore",
    ] {
        assert!(
            tc_dir.join(rel).is_file(),
            "missing expected autosar-swc file '{rel}'"
        );
    }

    let cmake_lists = fs::read_to_string(tc_dir.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake_lists.contains("option(RUSTAUTO_ENABLE_RUST_STATICLIB")
            && cmake_lists.contains("ecu-tc37.elf\" ON)"),
        "{cmake_lists}"
    );

    let presets = fs::read_to_string(tc_dir.join("CMakePresets.json")).unwrap();
    assert!(
        presets.contains("\"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\""),
        "{presets}"
    );
    assert!(
        presets.contains("\"RUSTAUTO_ENABLE_RUST_STATICLIB\": \"ON\""),
        "{presets}"
    );
    assert!(presets.contains("tricore-rustauto.cmake"), "{presets}");

    let memmap = fs::read_to_string(tc_dir.join("include/MemMap.h")).unwrap();
    assert!(
        memmap.contains("#pragma section code \".text.bsw_code\""),
        "{memmap}"
    );
    assert!(
        memmap.contains("#pragma section text .text.bsw_code"),
        "{memmap}"
    );
    assert!(memmap.contains("#pragma noclear"), "{memmap}");
    assert!(memmap.contains("#pragma endnoclear"), "{memmap}");

    let swc_memmap = fs::read_to_string(tc_dir.join("include/Swc_MemMap.h")).unwrap();
    assert!(swc_memmap.contains("SWC_START_SEC_CODE"), "{swc_memmap}");
    assert!(swc_memmap.contains("#include \"MemMap.h\""), "{swc_memmap}");

    let rte_swc = fs::read_to_string(tc_dir.join("include/Rte_Swc.h")).unwrap();
    assert!(rte_swc.contains("#include <Std_Types.h>"), "{rte_swc}");
    assert!(rte_swc.contains("#include <Rte_Type.h>"), "{rte_swc}");
    assert!(rte_swc.contains("#include \"rust_swc.h\""), "{rte_swc}");

    let main_c = fs::read_to_string(tc_dir.join("src/main.c")).unwrap();
    assert!(main_c.contains("#include \"Rte_Swc.h\""), "{main_c}");
    assert!(main_c.contains("#include \"Swc_MemMap.h\""), "{main_c}");
    assert!(
        main_c.contains("rust_swc_step(sensor_val, 3U, out_cmd)"),
        "{main_c}"
    );

    let cbindgen_toml = fs::read_to_string(tc_dir.join("rust_swc/cbindgen.toml")).unwrap();
    assert!(cbindgen_toml.contains("Std_Types.h"), "{cbindgen_toml}");
    assert!(cbindgen_toml.contains("Rte_Type.h"), "{cbindgen_toml}");
    assert!(
        cbindgen_toml.contains("no_includes = true"),
        "{cbindgen_toml}"
    );
    assert!(
        cbindgen_toml.contains("\"StdReturnType\" = \"Std_ReturnType\""),
        "{cbindgen_toml}"
    );
    assert!(
        cbindgen_toml.contains("\"AutosarUint32\" = \"uint32\""),
        "{cbindgen_toml}"
    );

    let lib_rs = fs::read_to_string(tc_dir.join("rust_swc/src/lib.rs")).unwrap();
    assert!(
        lib_rs.contains("#[unsafe(link_section = \".text.swc_code\")]"),
        "{lib_rs}"
    );
    assert!(lib_rs.contains("pub type StdReturnType = u8;"), "{lib_rs}");
    assert!(lib_rs.contains("pub const E_OK: StdReturnType"), "{lib_rs}");
    assert!(
        lib_rs.contains("pub const E_NOT_OK: StdReturnType"),
        "{lib_rs}"
    );

    let bsw_c = fs::read_to_string(tc_dir.join("src/bsw_stub.c")).unwrap();
    assert!(bsw_c.contains("#define BSW_START_SEC_CODE"), "{bsw_c}");
    assert!(bsw_c.contains("#include \"MemMap.h\""), "{bsw_c}");

    let vscode = fs::read_to_string(tc_dir.join(".vscode/settings.json")).unwrap();
    assert!(vscode.contains("rust_swc/Cargo.toml"), "{vscode}");

    let gitignore = fs::read_to_string(tc_dir.join(".gitignore")).unwrap();
    assert!(gitignore.contains("/rust_swc/target"), "{gitignore}");

    let tc_cmake = fs::read_to_string(tc_dir.join("CMakeLists.txt")).unwrap();
    assert!(
        tc_cmake.contains("project(ecu_tc37 LANGUAGES C)"),
        "{tc_cmake}"
    );
    assert!(!tc_cmake.contains("CXX"), "{tc_cmake}");
    assert!(!tc_cmake.contains("dsp_c"), "{tc_cmake}");
    assert!(
        tc_cmake.contains(
            "option(RUSTAUTO_ENABLE_FLASH_IMAGES \"Generate .hex and .srec flash images via rustauto-image after linking\" ON)"
        ),
        "{tc_cmake}"
    );
    assert!(
        tc_cmake.contains("rustauto_add_flash_images(ecu-tc37.elf"),
        "{tc_cmake}"
    );

    let tc_tasks = fs::read_to_string(tc_dir.join(".vscode/tasks.json")).unwrap();
    assert!(
        tc_tasks.contains("${workspaceFolder}/build/ecu-tc37.hex"),
        "{tc_tasks}"
    );
    assert!(
        tc_tasks.contains("${workspaceFolder}/build/ecu-tc37.srec"),
        "{tc_tasks}"
    );
    assert!(
        tc_tasks.contains("${workspaceFolder}/build-release/ecu-tc37.hex"),
        "{tc_tasks}"
    );
    assert!(
        tc_tasks.contains("${workspaceFolder}/build-release/ecu-tc37.srec"),
        "{tc_tasks}"
    );

    let tc_cmm = fs::read_to_string(tc_dir.join("debug.cmm")).unwrap();
    assert!(tc_cmm.contains("&elf=\"build/ecu-tc37.elf\""), "{tc_cmm}");
    assert!(tc_cmm.contains("Break.Set main /Program"), "{tc_cmm}");

    let tc_wsx = fs::read_to_string(tc_dir.join("debug.wsx")).unwrap();
    assert!(
        tc_wsx.contains("<BinaryPath>build/ecu-tc37.elf</BinaryPath>"),
        "{tc_wsx}"
    );
    assert!(
        tc_wsx.contains("<Breakpoint Symbol=\"main\" Enabled=\"true\" />"),
        "{tc_wsx}"
    );

    let tc_xjrf = fs::read_to_string(tc_dir.join("debug.xjrf")).unwrap();
    assert!(tc_xjrf.contains("Path=\"build/ecu-tc37.elf\""), "{tc_xjrf}");
    assert!(
        tc_xjrf.contains("<Breakpoint Symbol=\"main\" Enabled=\"true\" />"),
        "{tc_xjrf}"
    );

    let tc_gdb = fs::read_to_string(tc_dir.join(".gdbinit")).unwrap();
    assert!(tc_gdb.contains("break main\n"), "{tc_gdb}");

    let tc_launch = fs::read_to_string(tc_dir.join(".vscode/launch.json")).unwrap();
    assert!(
        tc_launch.contains("\"program\": \"${workspaceFolder}/build/ecu-tc37.elf\""),
        "{tc_launch}"
    );
    assert!(
        tc_launch.contains("\"text\": \"break main\""),
        "{tc_launch}"
    );

    // 2. RH850 CC-RH AUTOSAR SW-C scaffold
    let rh_dir = root.join("ecu-rh850");
    let rh_summary = scaffold_project(&CliConfig {
        project_dir: rh_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-ccrh".to_string()),
        template: TemplateKind::AutosarSwc,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::none(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(rh_summary.template, TemplateKind::AutosarSwc);
    assert_eq!(rh_summary.board, BoardMode::Silicon);

    let rh_presets = fs::read_to_string(rh_dir.join("CMakePresets.json")).unwrap();
    assert!(rh_presets.contains("rh850-rustauto.cmake"), "{rh_presets}");
    assert!(
        rh_presets.contains("\"RUSTAUTO_ABI\": \"ccrh\""),
        "{rh_presets}"
    );
    assert!(
        rh_presets.contains("\"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\""),
        "{rh_presets}"
    );
    assert!(
        rh_presets.contains("\"RUSTAUTO_ENABLE_RUST_STATICLIB\": \"ON\""),
        "{rh_presets}"
    );
    // Must not generate top-level Cargo.toml or rustauto-bmhd for CMake template
    assert!(!rh_dir.join("Cargo.toml").exists());
}

#[test]
fn scaffolds_rh850_iss_with_csplus_and_e2studio_templates_and_runner() {
    let _tmp = PrivateTempDir::new("rh850_iss_csplus_e2studio").unwrap();
    let root = _tmp.path();
    let prefix = make_mock_prefix(root);

    // 1. CLI parsing + scaffolding for RH850 --board iss --debuggers csplus,e2studio
    let dest = root.join("rh850-iss-app");
    let CliAction::Run(mut cfg) = parse_cli_args(&svec(&[
        "rustauto-new",
        dest.to_str().unwrap(),
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--board",
        "iss",
        "--debuggers",
        "csplus,e2studio",
    ]))
    .unwrap() else {
        panic!("expected Run action");
    };
    cfg.prefix = Some(prefix.clone());
    let summary = scaffold_project(&cfg).unwrap();
    assert_eq!(summary.board, BoardMode::Iss);
    assert!(summary.debuggers.csplus);
    assert!(summary.debuggers.e2studio);
    assert!(!summary.debuggers.trace32);
    assert!(!summary.debuggers.gdb);

    // Cargo runner wired for Renesas ISS
    let cargo_cfg = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
    assert!(
        cargo_cfg.contains("runner = \"rustauto-runner --backend renesas-iss --cpu rh850g4mh\""),
        "{cargo_cfg}"
    );

    // CS+ project + Python debug script
    assert!(!dest.join("debug.cmm").exists());
    assert!(!dest.join(".gdbinit").exists());
    let mtpj = fs::read_to_string(dest.join("debug_csplus.mtpj")).unwrap();
    assert!(mtpj.contains("<Device>R7F702544</Device>"), "{mtpj}");
    assert!(
        mtpj.contains("<DebugTool>RH850 Simulator (ISS)</DebugTool>"),
        "{mtpj}"
    );
    assert!(mtpj.contains("Symbol=\"rust_main\""), "{mtpj}");
    assert!(mtpj.contains("Symbol=\"_halt\""), "{mtpj}");

    let csplus_py = fs::read_to_string(dest.join("debug_csplus.py")).unwrap();
    assert!(
        csplus_py.contains("DEVICE_ID = \"R7F702544\""),
        "{csplus_py}"
    );
    assert!(
        csplus_py.contains("DEBUG_TOOL = \"Simulator\""),
        "{csplus_py}"
    );
    assert!(
        csplus_py.contains("ENTRY_SYMBOL = \"rust_main\""),
        "{csplus_py}"
    );
    assert!(csplus_py.contains("HALT_SYMBOL = \"_halt\""), "{csplus_py}");

    // e2 studio launch configuration
    let launch = fs::read_to_string(dest.join("debug-e2studio.launch")).unwrap();
    assert!(launch.contains("value=\"R7F702544\""), "{launch}");
    assert!(launch.contains("value=\"SIMULATOR\""), "{launch}");
    assert!(launch.contains("value=\"rust_main\""), "{launch}");
    assert!(launch.contains("break _halt"), "{launch}");

    // Next steps include `cargo run` and CS+/e2 studio descriptions
    let next = render_next_steps(&summary);
    assert!(next.contains("cargo run"), "{next}");
    assert!(next.contains("debug_csplus.mtpj"), "{next}");
    assert!(next.contains("debug-e2studio.launch"), "{next}");

    // 2. RH850 std template uses `main` entry symbol and G3M uses R7F701587
    let std_dest = root.join("rh850-std-iss");
    scaffold_project(&CliConfig {
        project_dir: std_dest.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-rustauto-eabi".to_string()),
        template: TemplateKind::Std,
        board: Some(BoardMode::Iss),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::parse("cs+,e2").unwrap(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let std_launch = fs::read_to_string(std_dest.join("debug-e2studio.launch")).unwrap();
    assert!(std_launch.contains("value=\"main\""), "{std_launch}");
    assert!(std_launch.contains("break _halt"), "{std_launch}");

    let g3m_dest = root.join("rh850-g3m-silicon");
    scaffold_project(&CliConfig {
        project_dir: g3m_dest.clone(),
        package_name: None,
        target: Some("rh850-g3m-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::parse("csplus,e2studio").unwrap(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let g3m_mtpj = fs::read_to_string(g3m_dest.join("debug_csplus.mtpj")).unwrap();
    assert!(
        g3m_mtpj.contains("<Device>R7F701587</Device>"),
        "{g3m_mtpj}"
    );
    assert!(
        g3m_mtpj.contains("<DebugTool>RH850 E2 Emulator</DebugTool>"),
        "{g3m_mtpj}"
    );

    // 3. TriCore rejects --board iss and does not emit Renesas CS+/e2 studio files
    let tc_iss_err = scaffold_project(&CliConfig {
        project_dir: root.join("tc-iss-fail"),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Iss),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap_err();
    assert!(
        tc_iss_err.contains("only supported for RH850"),
        "{tc_iss_err}"
    );

    let tc_ok = root.join("tc-all-dbg");
    scaffold_project(&CliConfig {
        project_dir: tc_ok.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert!(!tc_ok.join("debug_csplus.mtpj").exists());
    assert!(!tc_ok.join("debug_csplus.py").exists());
    assert!(!tc_ok.join("debug-e2studio.launch").exists());
}

#[test]
fn scaffolds_svd_views_gdb_trap_decoders_and_vendor_sfr_views_across_all_cpu_profiles() {
    let _tmp = PrivateTempDir::new("svd_gdb_vendor").unwrap();
    let root = _tmp.path();
    let prefix = make_mock_prefix(root);

    let cases = [
        (
            "tc162",
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
            "bsp/tricore-tc3xx/tricore-tc3xx.svd",
            &["_default_trap_handler"][..],
            &["SCU", "WDT", "SRC", "STM0", "P00"][..],
            "MCDS",
            Some("set $rustauto_tc18 = 0"),
        ),
        (
            "tc18",
            "tricore-tc18-unknown-none-eabi",
            BoardMode::RamHil,
            "bsp/tricore-tc4xx/tricore-tc4xx.svd",
            &["_default_trap_handler", "_default_hv_trap_handler"][..],
            &["SCU", "WDT", "SRC", "CPU0_PROT", "P00"][..],
            "MCDS",
            Some("set $rustauto_tc18 = 1"),
        ),
        (
            "g3m",
            "rh850-g3m-unknown-none-eabi",
            BoardMode::Silicon,
            "bsp/rh850-u2x/rh850-u2x.svd",
            &["_default_exception_handler"][..],
            &["CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"][..],
            "Nexus",
            None,
        ),
        (
            "g4mh",
            "rh850-g4mh-unknown-none-eabi",
            BoardMode::Silicon,
            "bsp/rh850-u2x/rh850-u2x.svd",
            &["_default_exception_handler"][..],
            &["CKSC", "WDTA0", "INTC1", "OSTM0", "PORT0"][..],
            "Nexus",
            None,
        ),
    ];

    for (tag, triple, board, svd_suffix, trap_syms, sfrs, trace_iface, tc18_line) in cases {
        let dest = root.join(tag);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: Some(format!("ecu-{tag}")),
            target: Some(triple.to_string()),
            template: TemplateKind::NoStd,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        // 1. .vscode/settings.json & launch.json SVD binding, trap breakpoints, and crash attach
        let settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert!(
            !settings.contains("rustauto.svdFile"),
            "{tag}: settings.json must not contain unregistered rustauto.svdFile:\n{settings}"
        );
        let launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
        assert!(
            launch.contains(svd_suffix),
            "{tag}: launch.json missing direct SVD suffix {svd_suffix}:\n{launch}"
        );
        assert!(!launch.contains("${config:rustauto.svdFile}"));
        assert!(launch.contains("Crash Attach (No Reset)"));
        assert!(launch.contains("bsp/common/rustauto_gdb.py"));
        for sym in trap_syms {
            assert!(
                launch.contains(&format!("break {sym}")),
                "{tag}: launch.json missing trap breakpoint {sym}"
            );
        }

        // 2. .gdbinit defines rustauto-regs and rustauto-connect BEFORE python helper load,
        //    and attempts non-fatal remote connection LAST.
        let gdbinit = fs::read_to_string(dest.join(".gdbinit")).unwrap();
        let regs_pos = gdbinit
            .find("define rustauto-regs")
            .expect("missing rustauto-regs");
        let connect_pos = gdbinit
            .find("define rustauto-connect")
            .expect("missing rustauto-connect");
        let py_pos = gdbinit
            .find("bsp/common/rustauto_gdb.py")
            .expect("missing rustauto_gdb.py");
        let auto_connect_pos = gdbinit
            .find("gdb.execute(\"rustauto-connect\")")
            .expect("missing non-fatal auto-connect");
        assert!(
            regs_pos < connect_pos && connect_pos < py_pos && py_pos < auto_connect_pos,
            "{tag}: .gdbinit ordering must be rustauto-regs -> rustauto-connect -> python helper -> non-fatal auto-connect"
        );
        assert!(
            gdbinit.contains("exec(compile("),
            "{tag}: .gdbinit must load rustauto_gdb.py safely for paths with spaces"
        );
        assert!(
            gdbinit.contains("if $argc > 1"),
            "{tag}: .gdbinit must validate extra arguments in rustauto-connect"
        );
        assert!(
            gdbinit.contains("set tcp connect-timeout 1"),
            "{tag}: .gdbinit must cap initial auto-connect TCP timeout"
        );
        let env_pos = gdbinit
            .find("(\"RUSTAUTO_PREFIX\", \"RUSTAUTO_TOOLCHAIN_DIR\")")
            .expect("missing RUSTAUTO_PREFIX discovery");
        let fd_pos = gdbinit
            .find("\"/proc/self/fd\"")
            .expect("missing /proc/self/fd discovery");
        let which_pos = gdbinit
            .find("shutil.which(_tool)")
            .expect("missing PATH toolchain discovery");
        let cwd_pos = gdbinit
            .find("_add_walk(os.getcwd())")
            .expect("missing CWD fallback discovery");
        assert!(
            env_pos < fd_pos && fd_pos < which_pos && which_pos < cwd_pos,
            "{tag}: .gdbinit must check trusted toolchain/script paths before CWD/ELF walks"
        );
        for sym in trap_syms {
            assert!(
                gdbinit.contains(&format!("break {sym}")),
                "{tag}: .gdbinit missing trap breakpoint {sym}"
            );
        }
        if let Some(expected_tc18) = tc18_line {
            assert!(
                gdbinit.contains(expected_tc18),
                "{tag}: .gdbinit missing {expected_tc18}"
            );
        }

        // 3. PLS UDE (debug.wsx) and winIDEA (debug.xjrf) SFR, SVD, trap, and trace views
        let wsx = fs::read_to_string(dest.join("debug.wsx")).unwrap();
        let xjrf = fs::read_to_string(dest.join("debug.xjrf")).unwrap();
        assert!(
            wsx.contains("<UDEWorkspace"),
            "{tag}: invalid debug.wsx root"
        );
        assert!(
            wsx.contains("<SVDFile>"),
            "{tag}: debug.wsx missing SVDFile"
        );
        assert!(xjrf.contains("<Root"), "{tag}: invalid debug.xjrf root");
        assert!(
            xjrf.contains("<SVDFile>"),
            "{tag}: debug.xjrf missing SVDFile"
        );
        for (name, xml) in [("debug.wsx", &wsx), ("debug.xjrf", &xjrf)] {
            assert!(
                xml.contains(svd_suffix),
                "{tag}: {name} missing SVD reference {svd_suffix}"
            );
            assert!(
                xml.contains(&format!("<Interface>{trace_iface}</Interface>")),
                "{tag}: {name} missing trace interface {trace_iface}"
            );
            for sym in trap_syms {
                assert!(
                    xml.contains(&format!("Symbol=\"{sym}\"")),
                    "{tag}: {name} missing trap breakpoint {sym}"
                );
            }
            for periph in sfrs {
                assert!(
                    xml.contains(&format!("Peripheral=\"{periph}\"")),
                    "{tag}: {name} missing SFR peripheral view {periph}"
                );
            }
        }

        // 4. Lauterbach TRACE32 (debug.cmm) trap breakpoints, PER.view, and Trace.List
        let cmm = fs::read_to_string(dest.join("debug.cmm")).unwrap();
        assert!(
            cmm.contains("PER.view"),
            "{tag}: debug.cmm missing PER.view"
        );
        assert!(
            cmm.contains("Trace.List"),
            "{tag}: debug.cmm missing Trace.List"
        );
        for sym in trap_syms {
            assert!(
                cmm.contains(&format!("Break.Set {sym} /Program")),
                "{tag}: debug.cmm missing trap breakpoint {sym}"
            );
        }
    }
}

#[test]
fn sanitize_xml_comment_prevents_double_dash_and_trailing_dash() {
    let out = templates::sanitize_xml_comment("foo--bar---");
    assert!(!out.contains("--"), "unexpected '--' in {out:?}");
    assert!(!out.ends_with('-'), "unexpected trailing '-' in {out:?}");
}

#[test]
fn render_debug_cmm_enforces_mode_validation_flash_guards_mailbox_and_rtt() {
    use rustauto_targets::catalog::TARGET_CATALOG;
    use rustauto_targets::{Architecture, CpuProfile};

    for target in TARGET_CATALOG {
        let valid_boards: &[BoardMode] = match target.cpu_profile {
            CpuProfile::Tc162 => &[BoardMode::Qemu, BoardMode::Silicon],
            CpuProfile::Tc18 => &[BoardMode::Qemu, BoardMode::Silicon, BoardMode::RamHil],
            CpuProfile::G3m | CpuProfile::G4mh => {
                &[BoardMode::Iss, BoardMode::Silicon, BoardMode::RamHil]
            }
        };

        for &board in valid_boards {
            let template = if target.os == "rustauto" {
                TemplateKind::Std
            } else {
                TemplateKind::NoStd
            };
            let profile =
                templates::DebuggerProfile::resolve(target, target.default_cpu, template, board);
            let cmm =
                templates::render_debug_cmm("app", target, target.default_cpu, template, board);

            // 1. Parameter order and strict mode validation before touching target hardware
            let entry_pos = cmm
                .find("ENTRY &elf &cpu &mode &cores")
                .expect("missing ENTRY &elf &cpu &mode &cores");
            let local_pos = cmm
                .find("LOCAL &mode_lc &confirm &core_idx &core_list")
                .expect("missing LOCAL &mode_lc &confirm &core_idx &core_list");
            let mode_norm_pos = cmm
                .find("&mode_lc=STRing.LoWeR(\"&mode\")")
                .expect("missing mode normalization");
            let mode_check_pos = cmm
                .find("IF \"&mode_lc\"!=\"ram\"&&\"&mode_lc\"!=\"flash\"")
                .expect("missing strict mode validation");
            let reset_pos = cmm.find("\nRESet\n").expect("missing RESet");
            let sys_up_pos = cmm.find("\nSYStem.Up\n").expect("missing SYStem.Up");

            assert!(entry_pos < local_pos);
            assert!(local_pos < mode_norm_pos);
            assert!(mode_norm_pos < mode_check_pos);
            assert!(mode_check_pos < reset_pos);
            assert!(reset_pos < sys_up_pos);
            assert!(cmm.contains(
                "PRINT %ERROR \"Invalid mode '&mode' (expected 'ram' or 'flash')\"\n  ENDDO FALSE()"
            ));

            // 2. DIALOG.YESNO flash erase guard with target-specific warning before FLASH.ReProgram
            let dialog_pos = cmm
                .find("DIALOG.YESNO ")
                .expect("missing DIALOG.YESNO flash guard");
            let confirm_pos = cmm
                .find("ENTRY &confirm\n  IF !&confirm")
                .expect("missing confirm check");
            let flash_pos = cmm
                .find("FLASH.ReProgram ALL /Erase")
                .expect("missing FLASH.ReProgram ALL /Erase");

            assert!(sys_up_pos < dialog_pos);
            assert!(dialog_pos < confirm_pos);
            assert!(confirm_pos < flash_pos);

            match target.arch {
                Architecture::TriCore => {
                    assert!(
                        cmm.contains("CONFIRMATION_CONFIRMED 0x57B5327F")
                            && cmm.contains("UCB/BMHD"),
                        "missing TriCore UCB/BMHD warning for {}",
                        target.triple
                    );
                    assert!(cmm.contains("PRINT %ERROR \"PFLASH programming aborted by user.\""));
                    if target.cpu_profile == CpuProfile::Tc18 {
                        assert!(cmm.contains("Erase and program PFLASH00 for '&elf'?"));
                    } else {
                        assert!(cmm.contains("Erase and program PFLASH for '&elf'?"));
                    }
                }
                Architecture::Rh850 => {
                    assert!(
                        cmm.contains("Code Flash") && cmm.contains("Option Bytes (OPBT)"),
                        "missing RH850 Code Flash / OPBT warning for {}",
                        target.triple
                    );
                    assert!(
                        cmm.contains("PRINT %ERROR \"Code Flash programming aborted by user.\"")
                    );
                }
            }

            // 3. Explicit ELSE IF ram branch and defensive ELSE error branch
            let ram_branch_pos = cmm
                .find("ELSE IF \"&mode_lc\"==\"ram\"")
                .expect("missing ELSE IF ram branch");
            assert!(flash_pos < ram_branch_pos);
            let after_ram = &cmm[ram_branch_pos..];
            assert!(
                after_ram.contains(
                    "ELSE\n(\n  PRINT %ERROR \"Invalid mode '&mode' (expected 'ram' or 'flash')\"\n  ENDDO FALSE()\n)"
                ),
                "missing defensive ELSE error branch for {}",
                target.triple
            );

            // 4. RAM-HIL mailbox clearing and Data.dump windows per CPU profile
            match target.cpu_profile {
                CpuProfile::Tc18 => {
                    assert_eq!(profile.t32_mailbox_range, Some("0x70030000++0x7F"));
                    let clear_pos = after_ram
                        .find("Data.Set D:0x70030000++0x7F %Long 0x0")
                        .expect("missing TC4xx mailbox clear");
                    let load_pos = after_ram
                        .find("Data.LOAD.Elf \"&elf\"")
                        .expect("missing RAM Data.LOAD.Elf");
                    assert!(clear_pos < load_pos);
                    assert_eq!(
                        cmm.matches("Data.dump D:0x70030000++0x7F /Long").count(),
                        2,
                        "expected TC4xx mailbox Data.dump in both RTT and non-RTT layouts"
                    );
                }
                CpuProfile::G3m | CpuProfile::G4mh => {
                    assert_eq!(profile.t32_mailbox_range, Some("0xFDE00000++0x3F"));
                    let clear_pos = after_ram
                        .find("Data.Set D:0xFDE00000++0x3F %Long 0x0")
                        .expect("missing RH850 mailbox clear");
                    let load_pos = after_ram
                        .find("Data.LOAD.Elf \"&elf\"")
                        .expect("missing RAM Data.LOAD.Elf");
                    assert!(clear_pos < load_pos);
                    assert_eq!(
                        cmm.matches("Data.dump D:0xFDE00000++0x3F /Long").count(),
                        2,
                        "expected RH850 mailbox Data.dump in both RTT and non-RTT layouts"
                    );
                }
                CpuProfile::Tc162 => {
                    assert_eq!(profile.t32_mailbox_range, None);
                    assert!(!cmm.contains("Data.Set D:"));
                    assert!(!cmm.contains("Data.dump D:"));
                }
            }

            // 5. Conditional SEGGER RTT console setup on all targets
            assert!(cmm.contains("IF sYmbol.EXIST(_SEGGER_RTT)"));
            assert!(cmm.contains("TERM.RESet"));
            assert!(cmm.contains("TERM.METHOD SEGGER _SEGGER_RTT"));
            assert!(cmm.contains("TERM.MODE STRING"));
            assert!(cmm.contains("TERM.view"));
        }
    }
}
#[test]
fn cmake_lists_renderers_produce_exact_output_for_tricore_and_rh850() {
    let prefix = PathBuf::from("/opt/rustauto");
    let assets = ResolvedAssets {
        prefix_dir: prefix.clone(),
        bsp_dir: prefix.join("share/rustauto/bsp"),
        cmake_dir: prefix.join("share/rustauto/cmake"),
        crates_dir: prefix.join("share/rustauto/crates"),
    };

    let cases = [
        (
            "tricore-tc162-unknown-none-eabi",
            "tc37x",
            BoardMode::Qemu,
            "tricore-rustauto.cmake",
            "tricore-tc3xx",
        ),
        (
            "rh850-g4mh-unknown-none-eabi",
            "g4mh",
            BoardMode::Silicon,
            "rh850-rustauto.cmake",
            "rh850-u2x",
        ),
    ];

    for (target_triple, cpu, board, toolchain_file, memory_profile) in cases {
        let target = lookup_target(target_triple).unwrap();
        let board_str = board.as_str();

        let expected_cmake = format!(
            r#"cmake_minimum_required(VERSION 3.21)
# Configure and build with CMakePresets.json:
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="/opt/rustauto/share/rustauto/cmake/{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="/opt/rustauto" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DRUSTAUTO_BOARD={board_str} \
#     -DCMAKE_BUILD_TYPE=Release
project(ecu_demo LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(dsp_c STATIC src/dsp_c.c)
target_include_directories(dsp_c PUBLIC src)
target_compile_options(dsp_c PRIVATE -Wall -Werror -g)

add_executable(ecu-demo.elf src/main.cpp)
target_link_libraries(ecu-demo.elf PRIVATE dsp_c m)
target_compile_options(ecu-demo.elf PRIVATE -fno-exceptions -fno-rtti -Wall -Werror -g)
if(COMMAND rustauto_configure_board)
  rustauto_configure_board(ecu-demo.elf)
endif()

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust staticlib into ecu-demo.elf" OFF)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C/C++ and Rust staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_dsp_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_dsp_extra_args THIN_LTO)
    target_compile_options(dsp_c PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_dsp
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp"
    HEADER "rust_dsp.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_dsp/cbindgen.toml"
    OFFLINE
    ${{_rust_dsp_extra_args}}
  )
  target_link_libraries(ecu-demo.elf PRIVATE rust_dsp)
  target_compile_definitions(ecu-demo.elf PRIVATE RUSTAUTO_WITH_RUST_STATICLIB=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check(ecu-demo.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images(ecu-demo.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.srec"
  )
endif()

option(RUSTAUTO_ENABLE_MEMORY_REPORT "Report per-region Flash and RAM usage via rustauto-size after linking" ON)
if(RUSTAUTO_ENABLE_MEMORY_REPORT AND COMMAND rustauto_add_memory_report)
  rustauto_add_memory_report(ecu-demo.elf
    PROFILE {memory_profile}
    JSON "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.size.json"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C/C++ sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(dsp_c
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/dsp_c.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy(ecu-demo.elf
    PRESET cpp17
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.clang-tidy.sarif"
  )
endif()
"#
        );
        let actual_cmake = templates::render_cmake_lists("ecu-demo", target, cpu, board, &assets);
        assert_eq!(
            actual_cmake, expected_cmake,
            "render_cmake_lists mismatch for {target_triple}"
        );
        assert!(actual_cmake.contains("RUSTAUTO_ENABLE_FLASH_IMAGES"));

        let expected_autosar_cmake = format!(
            r#"cmake_minimum_required(VERSION 3.21)
# Configure and build with CMakePresets.json (enables opt-in AUTOSAR Classic headers):
#   cmake --preset debug && cmake --build --preset debug
#   cmake --preset release && cmake --build --preset release
#   cmake --preset analyze && cmake --build --preset analyze
#
# Manual configure fallback:
#   cmake -S . -B build \
#     -DCMAKE_TOOLCHAIN_FILE="/opt/rustauto/share/rustauto/cmake/{toolchain_file}" \
#     -DRUSTAUTO_TOOLCHAIN_DIR="/opt/rustauto" \
#     -DRUSTAUTO_CPU={cpu} \
#     -DRUSTAUTO_BOARD={board_str} \
#     -DRUSTAUTO_ENABLE_AUTOSAR_HEADERS=ON \
#     -DCMAKE_BUILD_TYPE=Release
project(ecu_demo LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_library(bsw_stub STATIC src/bsw_stub.c)
target_include_directories(bsw_stub PUBLIC include)
target_compile_options(bsw_stub PRIVATE -Wall -Werror -g)

add_executable(ecu-demo.elf src/main.c)
target_link_libraries(ecu-demo.elf PRIVATE bsw_stub)
target_compile_options(ecu-demo.elf PRIVATE -Wall -Werror -g)
if(COMMAND rustauto_configure_board)
  rustauto_configure_board(ecu-demo.elf)
endif()

option(RUSTAUTO_ENABLE_RUST_STATICLIB "Build and link the #![no_std] Rust SW-C staticlib into ecu-demo.elf" ON)
option(RUSTAUTO_ENABLE_THIN_LTO "Enable cross-language ThinLTO between C BSW and Rust SW-C staticlib" OFF)
if(RUSTAUTO_ENABLE_RUST_STATICLIB AND COMMAND rustauto_add_rust_staticlib)
  set(_rust_swc_extra_args "")
  if(RUSTAUTO_ENABLE_THIN_LTO)
    list(APPEND _rust_swc_extra_args THIN_LTO)
    target_compile_options(bsw_stub PRIVATE -flto=thin)
  endif()
  rustauto_add_rust_staticlib(rust_swc
    CRATE_DIR "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc"
    HEADER "rust_swc.h"
    CBINDGEN_CONFIG "${{CMAKE_CURRENT_SOURCE_DIR}}/rust_swc/cbindgen.toml"
    OFFLINE
    ${{_rust_swc_extra_args}}
  )
  target_link_libraries(ecu-demo.elf PRIVATE rust_swc)
  target_compile_definitions(ecu-demo.elf PRIVATE RUSTAUTO_WITH_RUST_SWC=1)
endif()

option(RUSTAUTO_ENABLE_STACK_CHECK "Run rustauto-stack-analyzer --strict after linking" OFF)
if(RUSTAUTO_ENABLE_STACK_CHECK AND COMMAND rustauto_add_stack_check)
  rustauto_add_stack_check(ecu-demo.elf
    CSV "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.stack.csv"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.stack.sarif"
  )
endif()

option(RUSTAUTO_ENABLE_FLASH_IMAGES "Generate .hex and .srec flash images via rustauto-image after linking" ON)
if(RUSTAUTO_ENABLE_FLASH_IMAGES AND COMMAND rustauto_add_flash_images)
  rustauto_add_flash_images(ecu-demo.elf
    HEX "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.hex"
    SREC "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.srec"
  )
endif()

option(RUSTAUTO_ENABLE_CLANG_TIDY "Run clang-tidy automotive safety checks on C BSW sources" OFF)
if(RUSTAUTO_ENABLE_CLANG_TIDY AND COMMAND rustauto_add_clang_tidy)
  set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
  rustauto_add_clang_tidy(bsw_stub
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/bsw_stub.clang-tidy.sarif"
  )
  rustauto_add_clang_tidy(ecu-demo.elf
    PRESET c11
    TEXT "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.clang-tidy.txt"
    SARIF "${{CMAKE_CURRENT_BINARY_DIR}}/ecu-demo.clang-tidy.sarif"
  )
endif()
"#
        );
        let actual_autosar_cmake =
            templates::render_autosar_cmake_lists("ecu-demo", target, cpu, board, &assets);
        assert_eq!(
            actual_autosar_cmake, expected_autosar_cmake,
            "render_autosar_cmake_lists mismatch for {target_triple}"
        );
        assert!(actual_autosar_cmake.contains("RUSTAUTO_ENABLE_FLASH_IMAGES"));
    }
}

#[test]
fn cmake_presets_renderers_produce_exact_output_for_tricore_and_rh850() {
    let prefix = PathBuf::from("/opt/rustauto");
    let assets = ResolvedAssets {
        prefix_dir: prefix.clone(),
        bsp_dir: prefix.join("share/rustauto/bsp"),
        cmake_dir: prefix.join("share/rustauto/cmake"),
        crates_dir: prefix.join("share/rustauto/crates"),
    };

    let cases = [
        (
            "tricore-tc162-unknown-none-eabi",
            "tc37x",
            BoardMode::Silicon,
            "tricore-rustauto.cmake",
        ),
        (
            "rh850-g4mh-unknown-none-eabi",
            "g4mh",
            BoardMode::RamHil,
            "rh850-rustauto.cmake",
        ),
    ];

    for (target_triple, cpu, board, toolchain_file) in cases {
        let target = lookup_target(target_triple).unwrap();
        let abi = target.abi;
        let board_str = board.as_str();

        let expected_presets = format!(
            r#"{{
  "version": 3,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 21,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "/opt/rustauto/share/rustauto/cmake/{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "/opt/rustauto",
        "RUSTAUTO_CPU": "{cpu}",
        "RUSTAUTO_ABI": "{abi}",
        "RUSTAUTO_BOARD": "{board_str}",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "ecu-demo Debug ({cpu})",
      "description": "Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "ecu-demo Release ({cpu})",
      "description": "Optimized release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "ecu-demo Analyze ({cpu})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
        );
        let actual_presets =
            templates::render_cmake_presets("ecu-demo", target, cpu, board, &assets);
        assert_eq!(
            actual_presets, expected_presets,
            "render_cmake_presets mismatch for {target_triple}"
        );
        assert!(!actual_presets.contains("RUSTAUTO_ENABLE_AUTOSAR_HEADERS"));

        let expected_autosar_presets = format!(
            r#"{{
  "version": 3,
  "cmakeMinimumRequired": {{
    "major": 3,
    "minor": 21,
    "patch": 0
  }},
  "configurePresets": [
    {{
      "name": "rustauto-base",
      "hidden": true,
      "toolchainFile": "/opt/rustauto/share/rustauto/cmake/{toolchain_file}",
      "cacheVariables": {{
        "RUSTAUTO_TOOLCHAIN_DIR": "/opt/rustauto",
        "RUSTAUTO_CPU": "{cpu}",
        "RUSTAUTO_ABI": "{abi}",
        "RUSTAUTO_BOARD": "{board_str}",
        "RUSTAUTO_ENABLE_AUTOSAR_HEADERS": "ON",
        "RUSTAUTO_ENABLE_RUST_STATICLIB": "ON",
        "CMAKE_EXPORT_COMPILE_COMMANDS": "ON"
      }}
    }},
    {{
      "name": "debug",
      "displayName": "ecu-demo Debug ({cpu})",
      "description": "AUTOSAR Classic Debug build with symbols for GDB, TRACE32, PLS UDE, and TASKING winIDEA",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug"
      }}
    }},
    {{
      "name": "release",
      "displayName": "ecu-demo Release ({cpu})",
      "description": "Optimized AUTOSAR Classic release firmware build",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-release",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Release"
      }}
    }},
    {{
      "name": "analyze",
      "displayName": "ecu-demo Analyze ({cpu})",
      "description": "Debug build with automotive clang-tidy static analysis enabled",
      "inherits": "rustauto-base",
      "binaryDir": "${{sourceDir}}/build-analyze",
      "cacheVariables": {{
        "CMAKE_BUILD_TYPE": "Debug",
        "RUSTAUTO_ENABLE_CLANG_TIDY": "ON"
      }}
    }}
  ],
  "buildPresets": [
    {{
      "name": "debug",
      "displayName": "Build Debug ({cpu})",
      "configurePreset": "debug"
    }},
    {{
      "name": "release",
      "displayName": "Build Release ({cpu})",
      "configurePreset": "release"
    }},
    {{
      "name": "analyze",
      "displayName": "Build & Analyze with clang-tidy ({cpu})",
      "configurePreset": "analyze"
    }}
  ]
}}
"#
        );
        let actual_autosar_presets =
            templates::render_autosar_cmake_presets("ecu-demo", target, cpu, board, &assets);
        assert_eq!(
            actual_autosar_presets, expected_autosar_presets,
            "render_autosar_cmake_presets mismatch for {target_triple}"
        );
        assert!(actual_autosar_presets.contains("\"RUSTAUTO_ENABLE_AUTOSAR_HEADERS\": \"ON\","));
    }
}

#[test]
fn cbindgen_toml_renderers_produce_exact_output() {
    let expected_dsp = r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_DSP_H"
pragma_once = false
autogen_warning = "/* Generated by cbindgen from ecu-demo/rust_dsp — do not edit manually. */"
style = "both"
"#;
    assert_eq!(
        templates::render_rust_dsp_cbindgen_toml("ecu-demo"),
        expected_dsp
    );

    let expected_swc = r#"language = "C"
cpp_compat = true
include_guard = "RUSTAUTO_RUST_SWC_H"
pragma_once = false
no_includes = true
sys_includes = ["Std_Types.h", "Rte_Type.h"]
autogen_warning = "/* Generated by cbindgen from ecu-demo/rust_swc — do not edit manually. */"
style = "both"

[export]
exclude = [
  "StdReturnType",
  "Std_ReturnType",
  "AutosarUint32",
  "uint32",
  "E_OK",
  "E_NOT_OK",
]

[export.rename]
"StdReturnType" = "Std_ReturnType"
"AutosarUint32" = "uint32"
"#;
    assert_eq!(
        templates::render_rust_swc_cbindgen_toml("ecu-demo"),
        expected_swc
    );
}

#[test]
fn multicore_template_cli_parsing_and_std_target_rejection() {
    assert_eq!(
        TemplateKind::parse("multicore").unwrap(),
        TemplateKind::MultiCore
    );
    assert_eq!(TemplateKind::MultiCore.as_str(), "multicore");
    assert_eq!(
        TemplateKind::MultiCore.default_target(),
        "tricore-tc162-unknown-none-eabi"
    );
    assert!(!TemplateKind::MultiCore.is_cmake());
    assert!(usage_text().contains("multicore"));

    let CliAction::Run(cfg) = parse_cli_args(&svec(&[
        "rustauto-new",
        "my-ecu",
        "--template",
        "multicore",
        "--target",
        "tricore-tc162-unknown-none-eabi",
    ]))
    .unwrap() else {
        panic!("expected Run action");
    };
    assert_eq!(cfg.template, TemplateKind::MultiCore);

    // Every *-unknown-rustauto-eabi std target must be rejected for --template multicore.
    for std_target in TARGET_CATALOG.iter().filter(|t| t.os == "rustauto") {
        let bad_cfg = CliConfig {
            project_dir: PathBuf::from("bad-std-mc"),
            package_name: None,
            target: Some(std_target.triple.to_string()),
            template: TemplateKind::MultiCore,
            board: None,
            cpu: None,
            cores: None,
            prefix: None,
            allow_missing_prefix: true,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        let err = resolve_target_and_cpu(&bad_cfg).unwrap_err();
        assert!(
            err.contains("multicore") && err.contains("no_std"),
            "expected clear no_std error for {}, got: {err}",
            std_target.triple
        );
    }
}

#[test]
fn scaffolds_tricore_and_rh850_multicore_projects_with_vendor_crates() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "multicore").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. Default TriCore TC3xx multicore (no --board or --cores -> silicon, 3 cores)
    let tc_dir = root.join("aurix-mc");
    let tc_cfg = CliConfig {
        project_dir: tc_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::MultiCore,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let tc_summary = scaffold_project(&tc_cfg).unwrap();
    assert_eq!(tc_summary.template, TemplateKind::MultiCore);
    assert_eq!(tc_summary.board, BoardMode::Silicon);
    assert_eq!(tc_summary.cores, 3);
    assert!(tc_dir.join("build.rs").is_file());

    let tc_cargo = fs::read_to_string(tc_dir.join("Cargo.toml")).unwrap();
    assert_eq!(
        tc_cargo.matches("[dependencies]").count(),
        1,
        "Cargo.toml must have exactly one [dependencies] table:\n{tc_cargo}"
    );
    assert!(tc_cargo.contains("rustauto-tricore = { path = \""));
    assert!(
        tc_cargo.contains("features = [\"bringup-flash\"]"),
        "3-core tc37x must use bringup-flash instead of bringup-flash-smp:\n{tc_cargo}"
    );
    assert!(!tc_cargo.contains("bringup-flash-smp"));
    assert!(tc_cargo.contains("rustauto-bmhd = { path = \""));
    assert!(tc_cargo.contains("panic = \"deny\""));
    assert!(tc_cargo.contains("unwrap_used = \"deny\""));
    assert!(tc_cargo.contains("undocumented_unsafe_blocks = \"deny\""));

    let tc_main = fs::read_to_string(tc_dir.join("src/main.rs")).unwrap();
    assert!(tc_main.contains("SyncBarrier::new()"));
    assert!(tc_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_CPU0 | MASK_CPU1 | MASK_CPU2;"));
    assert!(tc_main.contains("wait_with_timeout(core, EXPECTED_CORE_MASK,"));
    assert!(tc_main.contains("fn _rustauto_release_secondary_cores()"));
    assert!(tc_main.contains(
        "rustauto_tricore::smp::tc3xx::release_secondary_cores(EXPECTED_CORE_MASK, entry_addr)"
    ));
    assert!(tc_main.contains("// SAFETY:"));
    assert!(!tc_main.contains("MASK_ALL_CORES"));
    for sym in [
        "fn rust_main()",
        "fn rust_main_core1()",
        "fn rust_main_core2()",
    ] {
        assert!(
            tc_main.contains(sym),
            "TriCore 3-core main.rs missing {sym}"
        );
    }
    for sym in [
        "fn rust_main_core3()",
        "fn rust_main_core4()",
        "fn rust_main_core5()",
    ] {
        assert!(
            !tc_main.contains(sym),
            "TriCore 3-core main.rs must not emit {sym}"
        );
    }

    let tc_config = fs::read_to_string(tc_dir.join(".cargo/config.toml")).unwrap();
    assert!(tc_config.contains("memory.x"));
    assert!(tc_config.contains("start.s"));
    assert!(!tc_config.contains("-Tdefault.ld"));
    let tc_release_args = effective_rustc_args(
        &tc_cargo,
        &tc_config,
        "tricore-tc162-unknown-none-eabi",
        true,
    );
    let tc_report = rustauto_targets::validate_rustc_args_detailed(
        &tc_release_args,
        &rustauto_targets::SafetyCheckConfig::default(),
    );
    assert!(
        tc_report.errors.is_empty(),
        "TriCore multicore safety check failed: {:?}",
        tc_report.errors
    );

    // 2. RH850/U2x G4MH multicore with --vendor-crates (4 PEs -> bringup-flash-smp)
    let rh_dir = root.join("rh850-mc");
    let rh_cfg = CliConfig {
        project_dir: rh_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::MultiCore,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: true,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let rh_summary = scaffold_project(&rh_cfg).unwrap();
    assert_eq!(rh_summary.template, TemplateKind::MultiCore);
    assert_eq!(rh_summary.board, BoardMode::Silicon);
    assert_eq!(rh_summary.cores, 4);

    let rh_cargo = fs::read_to_string(rh_dir.join("Cargo.toml")).unwrap();
    assert_eq!(
        rh_cargo.matches("[dependencies]").count(),
        1,
        "RH850 Cargo.toml must have exactly one [dependencies] table:\n{rh_cargo}"
    );
    assert!(
        rh_cargo.contains(
            "rustauto-rh850 = { path = \"vendor/rustauto-rh850\", features = [\"bringup-flash-smp\"] }"
        ),
        "unexpected RH850 Cargo.toml:\n{rh_cargo}"
    );
    assert!(rh_cargo.contains("rustauto-bmhd = { path = \"vendor/rustauto-bmhd\" }"));
    assert!(rh_dir.join("vendor/rustauto-rh850/Cargo.toml").is_file());
    assert!(rh_dir.join("vendor/rustauto-bmhd/Cargo.toml").is_file());

    let rh_main = fs::read_to_string(rh_dir.join("src/main.rs")).unwrap();
    assert!(
        rh_main.contains("#[unsafe(link_section = \".shared_bss\")]"),
        "RH850 multicore main.rs must place SyncBarrier in .shared_bss"
    );
    assert!(rh_main.contains("SyncBarrier::new()"));
    assert!(rh_main.contains("const EXPECTED_PE_MASK: u8 = MASK_ALL_PES;"));
    assert!(rh_main.contains("wait_with_timeout(pe, EXPECTED_PE_MASK,"));
    assert!(!rh_main.contains("fn _rustauto_release_secondary_cores()"));
    for sym in [
        "fn rust_main()",
        "fn rust_main_pe1()",
        "fn rust_main_pe2()",
        "fn rust_main_pe3()",
    ] {
        assert!(rh_main.contains(sym), "RH850 main.rs missing {sym}");
    }

    let rh_config = fs::read_to_string(rh_dir.join(".cargo/config.toml")).unwrap();
    let rh_release_args =
        effective_rustc_args(&rh_cargo, &rh_config, "rh850-g4mh-unknown-none-eabi", true);
    let rh_report = rustauto_targets::validate_rustc_args_detailed(
        &rh_release_args,
        &rustauto_targets::SafetyCheckConfig::default(),
    );
    assert!(
        rh_report.errors.is_empty(),
        "RH850 multicore safety check failed: {:?}",
        rh_report.errors
    );

    // 3. TriCore --vendor-crates with --board ram-hil and --cpu tc39x (6 cores)
    let tc_vendor_dir = root.join("aurix-mc-vendor");
    let tc_vendor_cfg = CliConfig {
        project_dir: tc_vendor_dir.clone(),
        vendor_crates: true,
        board: Some(BoardMode::RamHil),
        cpu: Some("tc39x".to_string()),
        ..tc_cfg
    };
    let tc_vendor_summary = scaffold_project(&tc_vendor_cfg).unwrap();
    assert_eq!(tc_vendor_summary.board, BoardMode::RamHil);
    assert_eq!(tc_vendor_summary.cores, 6);
    let tc_vendor_cargo = fs::read_to_string(tc_vendor_dir.join("Cargo.toml")).unwrap();
    assert!(tc_vendor_cargo.contains(
        "rustauto-tricore = { path = \"vendor/rustauto-tricore\", features = [\"bringup-flash-smp\"] }"
    ));
    assert!(
        tc_vendor_dir
            .join("vendor/rustauto-tricore/Cargo.toml")
            .is_file()
    );
    assert!(!tc_vendor_dir.join("vendor/rustauto-bmhd").exists());
    let tc_vendor_main = fs::read_to_string(tc_vendor_dir.join("src/main.rs")).unwrap();
    assert!(tc_vendor_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_ALL_CORES;"));
    assert!(!tc_vendor_main.contains("fn _rustauto_release_secondary_cores()"));
    for sym in [
        "fn rust_main()",
        "fn rust_main_core1()",
        "fn rust_main_core2()",
        "fn rust_main_core3()",
        "fn rust_main_core4()",
        "fn rust_main_core5()",
    ] {
        assert!(
            tc_vendor_main.contains(sym),
            "TC39x 6-core main.rs missing {sym}"
        );
    }

    // 4. Next steps include cargo build
    let next_steps = render_next_steps(&tc_summary);
    assert!(next_steps.contains("cargo build"));
}

#[test]
fn multicore_defaults_qemu_rejection_and_per_mcu_barrier_masks() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "multicore_masks").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    let base_cfg = |dir: PathBuf, target: &str| CliConfig {
        project_dir: dir,
        package_name: None,
        target: Some(target.to_string()),
        template: TemplateKind::MultiCore,
        board: None,
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::none(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };

    // 1. Explicit --board qemu with --template multicore fails fast before writing files
    let qemu_dir = root.join("mc-qemu-rejected");
    let qemu_err = scaffold_project(&CliConfig {
        board: Some(BoardMode::Qemu),
        ..base_cfg(qemu_dir.clone(), "tricore-tc162-unknown-none-eabi")
    })
    .unwrap_err();
    assert!(
        qemu_err.contains("single-core")
            && qemu_err.contains("--board silicon")
            && qemu_err.contains("--board ram-hil")
            && qemu_err.contains("--template nostd"),
        "expected actionable QEMU rejection message, got: {qemu_err}"
    );
    assert!(
        !qemu_dir.exists(),
        "rejected --board qemu invocation must not create project directory"
    );

    // 2. Explicit 3-core TC37x (--cpu tc37x --cores 3)
    let tc37x_dir = root.join("mc-tc37x-3c");
    let tc37x_summary = scaffold_project(&CliConfig {
        cpu: Some("tc37x".to_string()),
        cores: Some(3),
        ..base_cfg(tc37x_dir.clone(), "tricore-tc162-unknown-none-eabi")
    })
    .unwrap();
    assert_eq!(tc37x_summary.board, BoardMode::Silicon);
    assert_eq!(tc37x_summary.cores, 3);
    let tc37x_cargo = fs::read_to_string(tc37x_dir.join("Cargo.toml")).unwrap();
    assert!(tc37x_cargo.contains("features = [\"bringup-flash\"]"));
    assert!(!tc37x_cargo.contains("bringup-flash-smp"));
    let tc37x_main = fs::read_to_string(tc37x_dir.join("src/main.rs")).unwrap();
    assert!(
        tc37x_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_CPU0 | MASK_CPU1 | MASK_CPU2;")
    );
    assert!(tc37x_main.contains(
        "rustauto_tricore::smp::tc3xx::release_secondary_cores(EXPECTED_CORE_MASK, entry_addr)"
    ));
    assert!(tc37x_main.contains("fn rust_main_core2()"));
    assert!(!tc37x_main.contains("fn rust_main_core3()"));

    // 3. 6-core TC39x default (--cpu tc39x, omitted --cores)
    let tc39x_dir = root.join("mc-tc39x-6c");
    let tc39x_summary = scaffold_project(&CliConfig {
        cpu: Some("tc39x".to_string()),
        ..base_cfg(tc39x_dir.clone(), "tricore-tc162-unknown-none-eabi")
    })
    .unwrap();
    assert_eq!(tc39x_summary.board, BoardMode::Silicon);
    assert_eq!(tc39x_summary.cores, 6);
    let tc39x_cargo = fs::read_to_string(tc39x_dir.join("Cargo.toml")).unwrap();
    assert!(tc39x_cargo.contains("features = [\"bringup-flash-smp\"]"));
    let tc39x_main = fs::read_to_string(tc39x_dir.join("src/main.rs")).unwrap();
    assert!(tc39x_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_ALL_CORES;"));
    assert!(tc39x_main.contains("fn rust_main_core5()"));
    assert!(!tc39x_main.contains("fn _rustauto_release_secondary_cores()"));

    // 4. Partial TC1.8 (TC49x with --cores 2) uses tc4xx::release_secondary_cores
    let tc49x_dir = root.join("mc-tc49x-2c");
    let tc49x_summary = scaffold_project(&CliConfig {
        cores: Some(2),
        ..base_cfg(tc49x_dir.clone(), "tricore-tc18-unknown-none-eabi")
    })
    .unwrap();
    assert_eq!(tc49x_summary.board, BoardMode::Silicon);
    assert_eq!(tc49x_summary.cores, 2);
    let tc49x_cargo = fs::read_to_string(tc49x_dir.join("Cargo.toml")).unwrap();
    assert!(tc49x_cargo.contains("features = [\"bringup-flash\"]"));
    let tc49x_main = fs::read_to_string(tc49x_dir.join("src/main.rs")).unwrap();
    assert!(tc49x_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_CPU0 | MASK_CPU1;"));
    assert!(tc49x_main.contains(
        "rustauto_tricore::smp::tc4xx::release_secondary_cores(EXPECTED_CORE_MASK, entry_addr)"
    ));
    assert!(tc49x_main.contains("fn rust_main_core1()"));
    assert!(!tc49x_main.contains("fn rust_main_core2()"));

    // 5. 2-PE RH850/G3M default (omitted --board and --cores -> silicon, 2 PEs)
    let g3m_dir = root.join("mc-rh850-g3m");
    let g3m_summary =
        scaffold_project(&base_cfg(g3m_dir.clone(), "rh850-g3m-unknown-none-eabi")).unwrap();
    assert_eq!(g3m_summary.board, BoardMode::Silicon);
    assert_eq!(g3m_summary.cores, 2);
    let g3m_cargo = fs::read_to_string(g3m_dir.join("Cargo.toml")).unwrap();
    assert!(g3m_cargo.contains("features = [\"bringup-flash\"]"));
    assert!(!g3m_cargo.contains("bringup-flash-smp"));
    let g3m_main = fs::read_to_string(g3m_dir.join("src/main.rs")).unwrap();
    assert!(g3m_main.contains("#[unsafe(link_section = \".shared_bss\")]"));
    assert!(g3m_main.contains("const EXPECTED_PE_MASK: u8 = MASK_PE0 | MASK_PE1;"));
    assert!(g3m_main.contains("wait_with_timeout(pe, EXPECTED_PE_MASK,"));
    assert!(g3m_main.contains("fn _rustauto_release_secondary_cores()"));
    assert!(g3m_main.contains("rustauto_rh850::smp::release_secondary_pes(EXPECTED_PE_MASK)"));
    assert!(g3m_main.contains("fn rust_main()"));
    assert!(g3m_main.contains("fn rust_main_pe1()"));
    assert!(!g3m_main.contains("fn rust_main_pe2()"));
    assert!(!g3m_main.contains("fn rust_main_pe3()"));
    assert!(!g3m_main.contains("MASK_ALL_PES"));

    // 6. 4-PE RH850/G4MH default (omitted --board and --cores -> silicon, 4 PEs)
    let g4mh_dir = root.join("mc-rh850-g4mh");
    let g4mh_summary =
        scaffold_project(&base_cfg(g4mh_dir.clone(), "rh850-g4mh-unknown-none-eabi")).unwrap();
    assert_eq!(g4mh_summary.board, BoardMode::Silicon);
    assert_eq!(g4mh_summary.cores, 4);
    let g4mh_cargo = fs::read_to_string(g4mh_dir.join("Cargo.toml")).unwrap();
    assert!(g4mh_cargo.contains("features = [\"bringup-flash-smp\"]"));
    let g4mh_main = fs::read_to_string(g4mh_dir.join("src/main.rs")).unwrap();
    assert!(g4mh_main.contains("#[unsafe(link_section = \".shared_bss\")]"));
    assert!(g4mh_main.contains("const EXPECTED_PE_MASK: u8 = MASK_ALL_PES;"));
    assert!(g4mh_main.contains("fn rust_main_pe3()"));
    assert!(!g4mh_main.contains("fn _rustauto_release_secondary_cores()"));

    // 7. Single-core override (--cores 1) omits secondary release hook and uses bringup-flash
    let single_dir = root.join("mc-tc37x-1c");
    let single_summary = scaffold_project(&CliConfig {
        cores: Some(1),
        ..base_cfg(single_dir.clone(), "tricore-tc162-unknown-none-eabi")
    })
    .unwrap();
    assert_eq!(single_summary.cores, 1);
    let single_cargo = fs::read_to_string(single_dir.join("Cargo.toml")).unwrap();
    assert!(single_cargo.contains("features = [\"bringup-flash\"]"));
    let single_main = fs::read_to_string(single_dir.join("src/main.rs")).unwrap();
    assert!(single_main.contains("const EXPECTED_CORE_MASK: u8 = MASK_CPU0;"));
    assert!(!single_main.contains("fn _rustauto_release_secondary_cores()"));
    assert!(!single_main.contains("fn rust_main_core1()"));

    // 8. Non-multicore templates preserve TriCore QEMU and 1-core defaults
    let tc162 = lookup_target("tricore-tc162-unknown-none-eabi").unwrap();
    let tc162_std = lookup_target("tricore-tc162-unknown-rustauto-eabi").unwrap();
    for (template, target) in [
        (TemplateKind::NoStd, tc162),
        (TemplateKind::Std, tc162_std),
        (TemplateKind::CFfi, tc162),
        (TemplateKind::Workspace, tc162),
        (TemplateKind::CmakeCpp, tc162),
    ] {
        assert_eq!(
            resolve_board(target, template, None).unwrap(),
            BoardMode::Qemu
        );
        assert_eq!(
            resolve_cores(target, target.default_cpu, template, None).unwrap(),
            1
        );
    }
}

#[test]
fn scaffolds_smp_multicore_tricore_and_rh850_and_validates_cores_limits() {
    // 1. CLI parsing for --cores
    let parsed_ok = parse_cli_args(&[
        "my-smp-ecu".to_string(),
        "--cores".to_string(),
        "3".to_string(),
    ])
    .unwrap();
    let CliAction::Run(parsed_cfg) = parsed_ok else {
        panic!("expected CliAction::Run");
    };
    assert_eq!(parsed_cfg.cores, Some(3));

    assert!(
        parse_cli_args(&[
            "my-smp-ecu".to_string(),
            "--cores".to_string(),
            "0".to_string(),
        ])
        .is_err(),
        "--cores 0 must fail with usage error"
    );
    assert!(
        parse_cli_args(&["my-smp-ecu".to_string(), "--cores=bogus".to_string(),]).is_err(),
        "non-integer --cores must fail with usage error"
    );

    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "smp_multicore").unwrap();
    let root = root_guard.path();
    let prefix = make_mock_prefix(root);

    // 2. TriCore TC1.6.2 (tc37x) with --cores 3 (QEMU keeps single GDB config and omits --smp)
    let tc3_dir = root.join("tc37x-smp");
    let tc3_summary = scaffold_project(&CliConfig {
        project_dir: tc3_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: Some(3),
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(tc3_summary.cores, 3);

    let tc3_cmm = fs::read_to_string(tc3_dir.join("debug.cmm")).unwrap();
    assert!(
        tc3_cmm.contains("ENTRY &elf &cpu &mode &cores"),
        "{tc3_cmm}"
    );
    assert!(tc3_cmm.contains("&cores=\"3\""), "{tc3_cmm}");
    assert!(tc3_cmm.contains("IF &cores<1||&cores>6"), "{tc3_cmm}");
    assert!(!tc3_cmm.contains("SYStem.CONFIG.CORE"), "{tc3_cmm}");
    assert!(tc3_cmm.contains("&core_list=\"1.\""), "{tc3_cmm}");
    let assign_idx = tc3_cmm.find("CORE.ASSIGN").expect("missing CORE.ASSIGN");
    let sys_up_idx = tc3_cmm.find("SYStem.Up").expect("missing SYStem.Up");
    assert!(assign_idx < sys_up_idx);

    let tc3_wsx = fs::read_to_string(tc3_dir.join("debug.wsx")).unwrap();
    for core in ["Core0", "Core1", "Core2"] {
        assert!(
            tc3_wsx.contains(&format!("<Core>{core}</Core>")),
            "debug.wsx missing {core}: {tc3_wsx}"
        );
    }
    assert!(!tc3_wsx.contains("<Core>Core3</Core>"));

    let tc3_xjrf = fs::read_to_string(tc3_dir.join("debug.xjrf")).unwrap();
    for core in ["CPU0", "CPU1", "CPU2"] {
        assert!(
            tc3_xjrf.contains(&format!("<Core>{core}</Core>")),
            "debug.xjrf missing {core}: {tc3_xjrf}"
        );
    }
    assert!(!tc3_xjrf.contains("<Core>CPU3</Core>"));

    let tc3_launch_raw = fs::read_to_string(tc3_dir.join(".vscode/launch.json")).unwrap();
    let tc3_launch = rustauto_targets::json::parse_json(&tc3_launch_raw).unwrap();
    assert!(
        tc3_launch
            .as_object()
            .and_then(|m| m.get("compounds"))
            .is_none(),
        "TriCore QEMU launch.json should not emit duplicate per-core configs"
    );

    let tc3_tasks_raw = fs::read_to_string(tc3_dir.join(".vscode/tasks.json")).unwrap();
    assert!(
        !tc3_tasks_raw.contains("\"--smp\""),
        "TriCore QEMU tasks.json must omit --smp > 1: {tc3_tasks_raw}"
    );

    // 3. RH850 G4MH with --cores 2 (per-core hardware ports, no conflicting thread N)
    let rh2_dir = root.join("rh850-smp");
    let rh2_summary = scaffold_project(&CliConfig {
        project_dir: rh2_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: Some(2),
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(rh2_summary.cores, 2);

    let rh2_cmm = fs::read_to_string(rh2_dir.join("debug.cmm")).unwrap();
    assert!(rh2_cmm.contains("&cores=\"2\""), "{rh2_cmm}");
    assert!(rh2_cmm.contains("IF &cores<1||&cores>4"), "{rh2_cmm}");
    assert!(!rh2_cmm.contains("SYStem.CONFIG.CORE"), "{rh2_cmm}");
    assert!(rh2_cmm.contains("CORE.ASSIGN"), "{rh2_cmm}");

    let rh2_wsx = fs::read_to_string(rh2_dir.join("debug.wsx")).unwrap();
    assert!(rh2_wsx.contains("<Core>PE0</Core>"), "{rh2_wsx}");
    assert!(rh2_wsx.contains("<Core>PE1</Core>"), "{rh2_wsx}");
    assert!(!rh2_wsx.contains("<Core>PE2</Core>"), "{rh2_wsx}");

    let rh2_xjrf = fs::read_to_string(rh2_dir.join("debug.xjrf")).unwrap();
    assert!(rh2_xjrf.contains("<Core>PE0</Core>"), "{rh2_xjrf}");
    assert!(rh2_xjrf.contains("<Core>PE1</Core>"), "{rh2_xjrf}");
    assert!(!rh2_xjrf.contains("<Core>PE2</Core>"), "{rh2_xjrf}");

    let rh2_mtpj = fs::read_to_string(rh2_dir.join("debug_csplus.mtpj")).unwrap();
    assert!(rh2_mtpj.contains("<CpuCore>PE0</CpuCore>"), "{rh2_mtpj}");
    assert!(rh2_mtpj.contains("<CpuCore>PE1</CpuCore>"), "{rh2_mtpj}");
    assert!(!rh2_mtpj.contains("<CpuCore>PE2</CpuCore>"), "{rh2_mtpj}");

    let rh2_launch_raw = fs::read_to_string(rh2_dir.join(".vscode/launch.json")).unwrap();
    let rh2_launch = rustauto_targets::json::parse_json(&rh2_launch_raw).unwrap();
    let rh2_compounds = rh2_launch
        .as_object()
        .and_then(|m| m.get("compounds"))
        .and_then(|v| v.as_array())
        .expect("RH850 launch.json missing compounds array for --cores 2");
    assert_eq!(rh2_compounds.len(), 1);
    assert!(rh2_launch_raw.contains("PE0"));
    assert!(rh2_launch_raw.contains("PE1"));
    assert!(rh2_launch_raw.contains("localhost:2331"));
    assert!(rh2_launch_raw.contains("localhost:2332"));
    assert!(
        !rh2_launch_raw.contains("\"text\": \"thread "),
        "per-core hardware ports should not emit conflicting thread N commands: {rh2_launch_raw}"
    );

    // 4. Explicit --cores 1 preserves clean single-core fallback
    let sc_dir = root.join("tc37x-single");
    scaffold_project(&CliConfig {
        project_dir: sc_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: Some(1),
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let sc_cmm = fs::read_to_string(sc_dir.join("debug.cmm")).unwrap();
    assert!(sc_cmm.contains("&cores=\"1\""), "{sc_cmm}");
    let sc_launch_raw = fs::read_to_string(sc_dir.join(".vscode/launch.json")).unwrap();
    assert!(!sc_launch_raw.contains("\"compounds\""), "{sc_launch_raw}");
    let sc_tasks_raw = fs::read_to_string(sc_dir.join(".vscode/tasks.json")).unwrap();
    assert!(!sc_tasks_raw.contains("\"--smp\""), "{sc_tasks_raw}");

    // 5. Reject counts above target CPU core limit
    let too_many_tc37x = scaffold_project(&CliConfig {
        project_dir: root.join("tc37x-too-many"),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Qemu),
        cpu: Some("tc37x".to_string()),
        cores: Some(4),
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap_err();
    assert!(
        too_many_tc37x.contains("1..=3"),
        "expected core limit error for tc37x, got: {too_many_tc37x}"
    );

    let too_many_g3m = scaffold_project(&CliConfig {
        project_dir: root.join("g3m-too-many"),
        package_name: None,
        target: Some("rh850-g3m-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: Some(3),
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap_err();
    assert!(
        too_many_g3m.contains("1..=2"),
        "expected core limit error for g3m, got: {too_many_g3m}"
    );
}

#[test]
fn vscode_settings_and_written_files_match_exact_snapshots_across_all_templates() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "all_template_snapshots")
            .unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let prefix_str = prefix.display().to_string().replace('\\', "/");
    let svd_tc37x = format!("{prefix_str}/share/rustauto/bsp/tricore-tc3xx/tricore-tc3xx.svd");
    let clangd_path = format!("{prefix_str}/bin/clangd");
    let clang_glob = format!("{prefix_str}/bin/clang*");

    let expected_rust_only_settings = |triple: &str| {
        format!(
            r#"{{
  "rust-analyzer.cargo.target": "{triple}",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true
}}
"#
        )
    };

    let expected_c_ffi_settings = format!(
        r#"{{
  "rust-analyzer.cargo.target": "tricore-tc162-unknown-none-eabi",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true,
  "clangd.path": "{clangd_path}",
  "clangd.arguments": [
    "--background-index",
    "--compile-commands-dir=${{workspaceFolder}}/target/rustauto",
    "--query-driver={clang_glob}"
  ]
}}
"#
    );

    let expected_cmake_settings = |linked_crate: &str| {
        format!(
            r#"{{
  "rust-analyzer.linkedProjects": [
    "{linked_crate}"
  ],
  "rust-analyzer.cargo.target": "tricore-tc162-unknown-none-eabi",
  "rust-analyzer.cargo.allTargets": false,
  "rust-analyzer.cargo.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.server.extraEnv": {{
    "RUSTUP_TOOLCHAIN": "rustauto-0.4.0"
  }},
  "rust-analyzer.check.command": "clippy",
  "rust-analyzer.check.allTargets": false,
  "rust-analyzer.check.extraArgs": [
    "--offline"
  ],
  "rust-analyzer.procMacro.enable": true,
  "clangd.path": "{clangd_path}",
  "clangd.arguments": [
    "--background-index",
    "--compile-commands-dir=${{workspaceFolder}}/build",
    "--query-driver={clang_glob}"
  ]
}}
"#
        )
    };

    let cases = [
        (
            "nostd-qemu",
            TemplateKind::NoStd,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
            false,
            expected_rust_only_settings("tricore-tc162-unknown-none-eabi"),
            vec![
                "Cargo.toml",
                "rust-toolchain.toml",
                ".cargo/config.toml",
                "src/main.rs",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "nostd-silicon",
            TemplateKind::NoStd,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Silicon,
            false,
            expected_rust_only_settings("tricore-tc162-unknown-none-eabi"),
            vec![
                "Cargo.toml",
                "rust-toolchain.toml",
                ".cargo/config.toml",
                "build.rs",
                "src/main.rs",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "multicore-silicon",
            TemplateKind::MultiCore,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Silicon,
            false,
            expected_rust_only_settings("tricore-tc162-unknown-none-eabi"),
            vec![
                "Cargo.toml",
                "rust-toolchain.toml",
                ".cargo/config.toml",
                "build.rs",
                "src/main.rs",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "std-qemu",
            TemplateKind::Std,
            "tricore-tc162-unknown-rustauto-eabi",
            BoardMode::Qemu,
            false,
            expected_rust_only_settings("tricore-tc162-unknown-rustauto-eabi"),
            vec![
                "Cargo.toml",
                "rust-toolchain.toml",
                ".cargo/config.toml",
                "src/main.rs",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "c-ffi-vendored",
            TemplateKind::CFfi,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
            true,
            expected_c_ffi_settings,
            vec![
                "vendor/rustauto-cc/Cargo.toml",
                "vendor/rustauto-cc/src/lib.rs",
                "Cargo.toml",
                "rust-toolchain.toml",
                ".cargo/config.toml",
                "build.rs",
                "src/main.rs",
                "csrc/native.h",
                "csrc/native_c.c",
                "csrc/native_cpp.cpp",
                ".clangd",
                ".clang-tidy",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "cmake-cpp",
            TemplateKind::CmakeCpp,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
            false,
            expected_cmake_settings("rust_dsp/Cargo.toml"),
            vec![
                "CMakeLists.txt",
                "CMakePresets.json",
                "src/dsp_c.h",
                "src/dsp_c.c",
                "src/main.cpp",
                "rust_dsp/Cargo.toml",
                "rust_dsp/rust-toolchain.toml",
                "rust_dsp/cbindgen.toml",
                "rust_dsp/src/lib.rs",
                ".clangd",
                ".clang-tidy",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
        (
            "autosar-swc",
            TemplateKind::AutosarSwc,
            "tricore-tc162-unknown-none-eabi",
            BoardMode::Qemu,
            false,
            expected_cmake_settings("rust_swc/Cargo.toml"),
            vec![
                "CMakeLists.txt",
                "CMakePresets.json",
                "include/Compiler_Cfg.h",
                "include/MemMap.h",
                "include/Swc_MemMap.h",
                "include/Rte_Swc.h",
                "include/bsw_stub.h",
                "src/bsw_stub.c",
                "src/main.c",
                "rust_swc/Cargo.toml",
                "rust_swc/rust-toolchain.toml",
                "include/rust_swc.h",
                "rust_swc/cbindgen.toml",
                "rust_swc/src/lib.rs",
                ".clangd",
                ".clang-tidy",
                ".vscode/settings.json",
                ".vscode/extensions.json",
                ".vscode/tasks.json",
                ".vscode/launch.json",
                ".gitignore",
            ],
        ),
    ];

    for (dir_name, template, target, board, vendor_crates, expected_settings, expected_files) in
        cases
    {
        let dest = root.join(dir_name);
        let summary = scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: Some("ecu-app".to_string()),
            target: Some(target.to_string()),
            template,
            board: Some(board),
            cpu: Some("tc37x".to_string()),
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto-0.4.0".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap_or_else(|e| panic!("{dir_name}: scaffold failed: {e}"));

        let actual_files: Vec<String> = summary
            .written_files
            .iter()
            .map(|p| {
                p.strip_prefix(&dest)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            actual_files, expected_files,
            "{dir_name}: written_files order mismatch"
        );

        let actual_settings = fs::read_to_string(dest.join(".vscode/settings.json")).unwrap();
        assert_eq!(
            actual_settings, expected_settings,
            "{dir_name}: .vscode/settings.json byte-identical mismatch"
        );
        let actual_launch = fs::read_to_string(dest.join(".vscode/launch.json")).unwrap();
        assert!(
            actual_launch.contains(&format!("\"svdFile\": \"{svd_tc37x}\"")),
            "{dir_name}: .vscode/launch.json missing direct svdFile path"
        );
        assert!(
            !actual_launch.contains("${config:rustauto.svdFile}"),
            "{dir_name}: .vscode/launch.json must not reference rustauto.svdFile"
        );
    }
}

#[test]
fn workspace_template_cli_parsing_help_and_std_target_rejection() {
    assert_eq!(
        TemplateKind::parse("workspace").unwrap(),
        TemplateKind::Workspace
    );
    assert_eq!(TemplateKind::Workspace.as_str(), "workspace");
    assert_eq!(
        TemplateKind::Workspace.default_target(),
        "tricore-tc162-unknown-none-eabi"
    );
    assert!(!TemplateKind::Workspace.is_cmake());
    assert!(usage_text().contains("workspace"));

    let CliAction::Run(cfg) = parse_cli_args(&svec(&[
        "rustauto-new",
        "my-ws",
        "--template",
        "workspace",
        "--cores",
        "2",
    ]))
    .unwrap() else {
        panic!("expected Run action");
    };
    assert_eq!(cfg.template, TemplateKind::Workspace);
    assert_eq!(cfg.cores, Some(2));

    let bad_std = resolve_target_and_cpu(&CliConfig {
        target: Some("tricore-tc162-unknown-rustauto-eabi".to_string()),
        ..*cfg
    })
    .unwrap_err();
    assert!(
        bad_std.contains("template 'workspace' requires a no_std target"),
        "unexpected error: {bad_std}"
    );
}

#[test]
fn scaffolds_workspace_single_core_and_multicore_with_board_modes_and_vendor_crates() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "workspace_scaffold").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    // 1. Single-core TriCore QEMU workspace
    let ws1_dir = root.join("my-ecu");
    let ws1_summary = scaffold_project(&CliConfig {
        project_dir: ws1_dir.clone(),
        package_name: None,
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::Workspace,
        board: Some(BoardMode::Qemu),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(ws1_summary.template, TemplateKind::Workspace);
    assert_eq!(ws1_summary.cores, 1);

    for path in &ws1_summary.written_files {
        let content = fs::read_to_string(path).unwrap();
        assert!(
            !content.contains("../../"),
            "unexpected parent-relative path in {}",
            path.display()
        );
    }

    let root_toml = fs::read_to_string(ws1_dir.join("Cargo.toml")).unwrap();
    assert!(root_toml.contains("[workspace]"));
    assert!(root_toml.contains("resolver = \"2\""));
    assert!(root_toml.contains("\"crates/core\""));
    assert!(root_toml.contains("\"crates/firmware\""));
    assert!(root_toml.contains("default-members = ["));
    assert!(root_toml.contains("[workspace.package]"));
    assert!(root_toml.contains("[workspace.lints.clippy]"));
    assert!(root_toml.contains("overflow-checks = true"));
    assert!(!root_toml.contains("[profile.dev]"));

    let cargo_cfg = fs::read_to_string(ws1_dir.join(".cargo/config.toml")).unwrap();
    assert!(
        !cargo_cfg.lines().any(|line| line.trim() == "[build]"),
        "{cargo_cfg}"
    );
    assert!(!cargo_cfg.contains("target = \""), "{cargo_cfg}");
    assert!(
        cargo_cfg.contains(
            "build-fw = \"build -p my-ecu-firmware --target tricore-tc162-unknown-none-eabi\""
        ),
        "{cargo_cfg}"
    );
    assert!(
        cargo_cfg.contains(
            "run-fw = \"run -p my-ecu-firmware --target tricore-tc162-unknown-none-eabi\""
        ),
        "{cargo_cfg}"
    );
    assert!(
        cargo_cfg.contains(
            "clippy-fw = \"clippy -p my-ecu-firmware --target tricore-tc162-unknown-none-eabi\""
        ),
        "{cargo_cfg}"
    );
    assert!(
        cargo_cfg.contains("[target.tricore-tc162-unknown-none-eabi]"),
        "{cargo_cfg}"
    );
    assert!(
        cargo_cfg.contains("runner = \"rustauto-runner --cpu tc37x\""),
        "{cargo_cfg}"
    );

    // Release safety-check validation on generated workspace flags
    let release_args = effective_rustc_args(
        &root_toml,
        &cargo_cfg,
        "tricore-tc162-unknown-none-eabi",
        true,
    );
    let safety_report = rustauto_targets::validate_rustc_args_detailed(
        &release_args,
        &rustauto_targets::SafetyCheckConfig::default(),
    );
    assert!(
        safety_report.errors.is_empty(),
        "workspace release safety validation failed: {:?}",
        safety_report.errors
    );

    let core_lib = fs::read_to_string(ws1_dir.join("crates/core/src/lib.rs")).unwrap();
    assert!(core_lib.contains("#![cfg_attr(not(test), no_std)]"));
    assert!(core_lib.contains("#[cfg(test)]"));

    let fw_toml = fs::read_to_string(ws1_dir.join("crates/firmware/Cargo.toml")).unwrap();
    assert!(fw_toml.contains("name = \"my-ecu-firmware\""));
    assert!(fw_toml.contains("my-ecu-core = { path = \"../core\" }"));
    assert!(fw_toml.contains("test = false"));
    assert!(!ws1_dir.join("crates/firmware/build.rs").exists());

    let fw_main = fs::read_to_string(ws1_dir.join("crates/firmware/src/main.rs")).unwrap();
    assert!(fw_main.contains("#![no_std]"));
    assert!(fw_main.contains("#![no_main]"));
    assert!(fw_main.contains("use my_ecu_core::step_core_workload;"));

    let settings_raw = fs::read_to_string(ws1_dir.join(".vscode/settings.json")).unwrap();
    let settings_json = rustauto_targets::json::parse_json(&settings_raw).unwrap();
    assert!(settings_json.as_object().is_some());
    assert!(!settings_raw.contains("\"rust-analyzer.cargo.target\""));
    assert!(settings_raw.contains("\"rust-analyzer.cargo.allTargets\": true"));
    assert!(settings_raw.contains("\"rust-analyzer.check.allTargets\": true"));
    assert!(settings_raw.contains("\"rust-analyzer.check.workspace\": false"));

    let tasks_raw = fs::read_to_string(ws1_dir.join(".vscode/tasks.json")).unwrap();
    assert!(rustauto_targets::json::parse_json(&tasks_raw).is_ok());
    assert!(tasks_raw.contains("RustAuto: Host Unit Tests"));
    assert!(tasks_raw.contains("RustAuto: Clippy (Firmware)"));
    assert!(tasks_raw.contains("my-ecu-firmware"));

    let launch_raw = fs::read_to_string(ws1_dir.join(".vscode/launch.json")).unwrap();
    assert!(rustauto_targets::json::parse_json(&launch_raw).is_ok());
    assert!(launch_raw.contains("target/tricore-tc162-unknown-none-eabi/debug/my-ecu-firmware"));

    let next_steps = render_next_steps(&ws1_summary);
    assert!(next_steps.contains("cargo test"), "{next_steps}");
    assert!(next_steps.contains("cargo build-fw"), "{next_steps}");
    assert!(next_steps.contains("cargo run-fw"), "{next_steps}");

    // 2. Multi-core (--cores 2) TC1.8 Silicon workspace with vendored rustauto-bmhd
    let ws2_dir = root.join("my-mc");
    let ws2_summary = scaffold_project(&CliConfig {
        project_dir: ws2_dir.clone(),
        package_name: None,
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::Workspace,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: Some(2),
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: true,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    assert_eq!(ws2_summary.cores, 2);

    for path in &ws2_summary.written_files {
        let content = fs::read_to_string(path).unwrap();
        assert!(
            !content.contains("../../"),
            "unexpected parent-relative path in {}",
            path.display()
        );
    }

    let ws2_root_toml = fs::read_to_string(ws2_dir.join("Cargo.toml")).unwrap();
    assert!(ws2_root_toml.contains("\"crates/core\""));
    assert!(ws2_root_toml.contains("\"crates/core0\""));
    assert!(ws2_root_toml.contains("\"crates/core1\""));
    assert!(!ws2_root_toml.contains("\"crates/firmware\""));
    assert!(ws2_root_toml.contains("rustauto-bmhd = { path = \"vendor/rustauto-bmhd\" }"));
    assert!(ws2_dir.join("vendor/rustauto-bmhd/Cargo.toml").is_file());

    let core0_toml = fs::read_to_string(ws2_dir.join("crates/core0/Cargo.toml")).unwrap();
    assert!(core0_toml.contains("name = \"my-mc-core0\""));
    assert!(core0_toml.contains("my-mc-core = { path = \"../core\" }"));
    assert!(core0_toml.contains("rustauto-bmhd = { workspace = true }"));
    assert!(ws2_dir.join("crates/core0/build.rs").is_file());
    let core0_main = fs::read_to_string(ws2_dir.join("crates/core0/src/main.rs")).unwrap();
    assert!(core0_main.contains("Tc4xxBmhd"));
    assert!(core0_main.contains("step_core_workload(0,"));

    let core1_toml = fs::read_to_string(ws2_dir.join("crates/core1/Cargo.toml")).unwrap();
    assert!(core1_toml.contains("name = \"my-mc-core1\""));
    assert!(core1_toml.contains("my-mc-core = { path = \"../core\" }"));
    assert!(!core1_toml.contains("rustauto-bmhd"));
    assert!(ws2_dir.join("crates/core1/build.rs").is_file());
    let core1_main = fs::read_to_string(ws2_dir.join("crates/core1/src/main.rs")).unwrap();
    assert!(!core1_main.contains("Tc4xxBmhd"));
    assert!(core1_main.contains("step_core_workload(1,"));

    let ws2_cfg = fs::read_to_string(ws2_dir.join(".cargo/config.toml")).unwrap();
    assert!(ws2_cfg.contains(
        "build-core0 = \"build -p my-mc-core0 --target tricore-tc18-unknown-none-eabi\""
    ));
    assert!(ws2_cfg.contains(
        "build-core1 = \"build -p my-mc-core1 --target tricore-tc18-unknown-none-eabi\""
    ));
    assert!(ws2_cfg.contains("bsp/tricore-tc4xx/memory.x"));

    let ws2_cmm = fs::read_to_string(ws2_dir.join("debug.cmm")).unwrap();
    assert!(ws2_cmm.contains("target/tricore-tc18-unknown-none-eabi/debug/my-mc-core0"));
    let ws2_launch = fs::read_to_string(ws2_dir.join(".vscode/launch.json")).unwrap();
    assert!(ws2_launch.contains("target/tricore-tc18-unknown-none-eabi/debug/my-mc-core0"));

    let ws2_next = render_next_steps(&ws2_summary);
    assert!(ws2_next.contains("cargo test"), "{ws2_next}");
    assert!(ws2_next.contains("cargo build-fw"), "{ws2_next}");
    assert!(ws2_next.contains("cargo build-core1"), "{ws2_next}");

    // 3. RH850 ISS workspace
    let ws3_dir = root.join("rh850-ws");
    scaffold_project(&CliConfig {
        project_dir: ws3_dir.clone(),
        package_name: None,
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::Workspace,
        board: Some(BoardMode::Iss),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();
    let ws3_cfg = fs::read_to_string(ws3_dir.join(".cargo/config.toml")).unwrap();
    assert!(
        ws3_cfg.contains("runner = \"rustauto-runner --backend renesas-iss --cpu rh850g4mh\""),
        "{ws3_cfg}"
    );
    assert!(ws3_dir.join("crates/firmware/build.rs").is_file());
}

#[test]
fn workspace_scaffold_runs_host_cargo_test_without_target_flag() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "workspace_host_test").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    let cargo_bin = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));

    for (name, cores) in [("ws-single", 1usize), ("ws-dual", 2usize)] {
        let dest = root.join(name);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: None,
            target: Some("tricore-tc162-unknown-none-eabi".to_string()),
            template: TemplateKind::Workspace,
            board: Some(BoardMode::Qemu),
            cpu: None,
            cores: Some(cores),
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::none(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        // Remove rust-toolchain.toml only for the host-sandbox test invocation if the
        // `rustauto` rustup toolchain is not linked on the CI/dev host; the workspace
        // manifest and .cargo/config.toml remain untouched.
        let _ = fs::remove_file(dest.join("rust-toolchain.toml"));

        let out = std::process::Command::new(&cargo_bin)
            .current_dir(&dest)
            .args(["test", "--offline"])
            .output()
            .expect("failed to execute cargo test on scaffolded workspace");
        assert!(
            out.status.success(),
            "host cargo test failed for {name} (cores={cores}):\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("evaluates_within_bounds ... ok"),
            "{stdout}"
        );
        assert!(
            stdout.contains("clamps_low_and_high_outputs ... ok"),
            "{stdout}"
        );
        assert!(
            stdout.contains("distinguishes_per_core_workloads ... ok"),
            "{stdout}"
        );
    }
}

#[test]
fn scaffolded_cargo_configs_enable_print_memory_usage_by_default() {
    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "print_memory_usage").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);

    for (label, target, template, board) in [
        (
            "nostd_qemu",
            "tricore-tc162-unknown-none-eabi",
            TemplateKind::NoStd,
            BoardMode::Qemu,
        ),
        (
            "nostd_silicon",
            "tricore-tc162-unknown-none-eabi",
            TemplateKind::NoStd,
            BoardMode::Silicon,
        ),
        (
            "std_qemu",
            "tricore-tc162-unknown-rustauto-eabi",
            TemplateKind::Std,
            BoardMode::Qemu,
        ),
        (
            "std_ram_hil",
            "tricore-tc18-unknown-rustauto-eabi",
            TemplateKind::Std,
            BoardMode::RamHil,
        ),
        (
            "rh850_silicon",
            "rh850-g4mh-unknown-none-eabi",
            TemplateKind::CFfi,
            BoardMode::Silicon,
        ),
    ] {
        let dest = root.join(label);
        scaffold_project(&CliConfig {
            project_dir: dest.clone(),
            package_name: Some("mem-app".to_string()),
            target: Some(target.to_string()),
            template,
            board: Some(board),
            cpu: None,
            cores: None,
            prefix: Some(prefix.clone()),
            allow_missing_prefix: false,
            rustup_toolchain: Some("rustauto".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: None,
            ide: VendorIde::Auto,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        })
        .unwrap();

        let cfg_toml = fs::read_to_string(dest.join(".cargo/config.toml")).unwrap();
        assert!(
            cfg_toml.contains("\"-C\", \"link-arg=--print-memory-usage\""),
            "missing --print-memory-usage in {label} .cargo/config.toml:\n{cfg_toml}"
        );
    }
}

#[test]
fn generated_gdbinit_loads_helpers_and_printers_offline_from_tmp() {
    let gdb_bin = ["gdb-multiarch", "gdb"].into_iter().find(|bin| {
        std::process::Command::new(bin)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    });
    let Some(gdb_bin) = gdb_bin else {
        return;
    };

    let root_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "gdbinit_offline").unwrap();
    let root = root_guard.path().to_path_buf();
    let prefix = make_mock_prefix(&root);
    // Copy the real rustauto_gdb.py into the mock prefix so GDB executes the full helper.
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    fs::copy(
        repo_root.join("bsp/common/rustauto_gdb.py"),
        prefix.join("share/rustauto/bsp/common/rustauto_gdb.py"),
    )
    .unwrap();

    let dest = root.join("offline-ecu");
    scaffold_project(&CliConfig {
        project_dir: dest.clone(),
        package_name: Some("offline-ecu".to_string()),
        target: Some("tricore-tc18-unknown-none-eabi".to_string()),
        template: TemplateKind::NoStd,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    })
    .unwrap();

    let output = std::process::Command::new(gdb_bin)
        .current_dir("/tmp")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .args([
            "-nx",
            "-batch",
            "-ex",
            "set tcp connect-timeout 1",
            "-x",
            dest.join(".gdbinit").to_str().unwrap(),
            "-ex",
            "help rustauto-regs",
            "-ex",
            "help rustauto-connect",
            "-ex",
            "help rustauto-csa",
            "-ex",
            "info pretty-printer",
        ])
        .output()
        .expect("failed to run gdb");

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.status.success(),
        "offline gdb batch failed:\n{combined}"
    );
    assert!(
        combined.contains("Loaded decoders: rustauto-csa"),
        "missing helper banner:\n{combined}"
    );
    assert!(
        combined.contains("rustauto-cxx"),
        "missing C++17 pretty-printer:\n{combined}"
    );
    assert!(
        combined.contains("rustauto-connect"),
        "missing reconnect guidance:\n{combined}"
    );
    assert!(
        !combined.contains("Undefined command"),
        "command registration failed:\n{combined}"
    );
}

#[test]
fn cmake_templates_propagate_board_and_align_to_cmake_3_21() {
    let tmp = PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "cmake_board").unwrap();
    let prefix = make_mock_prefix(tmp.path());

    // 1. cmake-cpp with --board silicon on TriCore
    let cpp_dest = tmp.path().join("silicon-cpp");
    let cpp_cfg = CliConfig {
        project_dir: cpp_dest.clone(),
        package_name: Some("silicon-cpp".to_string()),
        target: Some("tricore-tc162-unknown-none-eabi".to_string()),
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: Some("tc37x".to_string()),
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: crate::ide_import::VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cpp_cfg).unwrap();

    let cpp_cmake = fs::read_to_string(cpp_dest.join("CMakeLists.txt")).unwrap();
    let cpp_presets = fs::read_to_string(cpp_dest.join("CMakePresets.json")).unwrap();
    assert!(cpp_cmake.contains("cmake_minimum_required(VERSION 3.21)"));
    assert!(cpp_cmake.contains("-DRUSTAUTO_BOARD=silicon"));
    assert!(cpp_cmake.contains("rustauto_configure_board(silicon-cpp.elf)"));
    assert!(cpp_presets.contains("\"version\": 3,"));
    assert!(cpp_presets.contains("\"minor\": 21,"));
    assert!(cpp_presets.contains("\"RUSTAUTO_BOARD\": \"silicon\","));

    // 2. autosar-swc with --board ram-hil on RH850
    let swc_dest = tmp.path().join("hil-swc");
    let swc_cfg = CliConfig {
        project_dir: swc_dest.clone(),
        package_name: Some("hil-swc".to_string()),
        target: Some("rh850-g4mh-unknown-none-eabi".to_string()),
        template: TemplateKind::AutosarSwc,
        board: Some(BoardMode::RamHil),
        cpu: Some("rh850g4mh".to_string()),
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: None,
        ide: crate::ide_import::VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&swc_cfg).unwrap();

    let swc_cmake = fs::read_to_string(swc_dest.join("CMakeLists.txt")).unwrap();
    let swc_presets = fs::read_to_string(swc_dest.join("CMakePresets.json")).unwrap();
    assert!(swc_cmake.contains("cmake_minimum_required(VERSION 3.21)"));
    assert!(swc_cmake.contains("-DRUSTAUTO_BOARD=ram-hil"));
    assert!(swc_cmake.contains("rustauto_configure_board(hil-swc.elf)"));
    assert!(swc_presets.contains("\"version\": 3,"));
    assert!(swc_presets.contains("\"minor\": 21,"));
    assert!(swc_presets.contains("\"RUSTAUTO_BOARD\": \"ram-hil\","));
}

#[test]
fn cmake_templates_reject_std_targets_before_writing_files() {
    let tmp =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_test", "cmake_std_guard").unwrap();
    let prefix = make_mock_prefix(tmp.path());

    for template in [TemplateKind::CmakeCpp, TemplateKind::AutosarSwc] {
        for std_triple in [
            "tricore-tc162-unknown-rustauto-eabi",
            "tricore-tc18-unknown-rustauto-eabi",
            "rh850-g3m-unknown-rustauto-eabi",
            "rh850-g4mh-unknown-rustauto-eabi",
        ] {
            let dest = tmp
                .path()
                .join(format!("bad-{}-{}", template.as_str(), std_triple));
            let cfg = CliConfig {
                project_dir: dest.clone(),
                package_name: Some("bad-std".to_string()),
                target: Some(std_triple.to_string()),
                template,
                board: None,
                cpu: None,
                cores: None,
                prefix: Some(prefix.clone()),
                allow_missing_prefix: false,
                rustup_toolchain: Some("rustauto".to_string()),
                debuggers: DebuggerSelection::all(),
                vendor_crates: false,
                force: false,
                from_ide: None,
                ide: crate::ide_import::VendorIde::Auto,
                config: None,
                allow_external_roots: Vec::new(),
                dry_run: false,
            };
            let err = scaffold_project(&cfg).unwrap_err();
            assert!(
                err.contains(&format!(
                    "template '{}' requires a no_std target (*-unknown-none-*), got '{std_triple}'",
                    template.as_str()
                )),
                "unexpected error for {} + {std_triple}: {err}",
                template.as_str()
            );
            assert!(
                err.contains("tricore-tc162-unknown-none-eabi"),
                "error should list valid no_std targets: {err}"
            );
            assert!(
                !dest.exists(),
                "must not create project directory when rejecting std target: {}",
                dest.display()
            );
        }
    }
}
