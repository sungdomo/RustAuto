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
    assert!(dest_opt_in.join("src/main.rs").is_file());
    assert!(!dest_opt_in.join("build.rs").exists());
    let cargo_cfg = fs::read_to_string(dest_opt_in.join(".cargo/config.toml")).unwrap();
    assert!(
        cargo_cfg.contains("runner = \"rustauto-runner --cpu rh850g4mh\""),
        "cargo_cfg={cargo_cfg}"
    );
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

#[test]
fn cli_imports_vendor_ide_projects_and_emits_warnings_and_report() {
    let base_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_cli_test", "ide_import_cli").unwrap();
    let base = base_guard.path();

    // Create a minimal Renesas CS+ .mtpj fixture with an unmapped CC-RH flag
    let cs_src = base.join("cs_fixture");
    fs::create_dir_all(cs_src.join("src")).unwrap();
    fs::create_dir_all(cs_src.join("inc")).unwrap();
    fs::write(cs_src.join("inc/cfg.h"), "#define VERSION 1\n").unwrap();
    fs::write(
        cs_src.join("src/main.c"),
        "#include \"cfg.h\"\n#pragma section text \"fast\"\nint main(void) { return VERSION; }\n",
    )
    .unwrap();
    let mtpj = cs_src.join("Demo.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="Demo">
    <Device>R7F702544</Device>
    <Files><File Path="src\main.c" /></Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <IncludePath>inc</IncludePath>
      <MacroDefinition>DEMO_MODE=1</MacroDefinition>
      <CompilerOptions>-Ospeed -Xpack=4</CompilerOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    // 1. --dry-run previews import and prints warnings without creating <DEST>
    let dry_dest = base.join("dry-dest");
    let dry_out = Command::new(new_bin())
        .args([
            dry_dest.to_str().unwrap(),
            "--from-ide",
            mtpj.to_str().unwrap(),
            "--dry-run",
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert_eq!(
        dry_out.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&dry_out.stdout),
        String::from_utf8_lossy(&dry_out.stderr)
    );
    assert!(!dry_dest.exists());
    let dry_stdout = String::from_utf8_lossy(&dry_out.stdout);
    assert!(dry_stdout.contains("Dry-run"), "stdout={dry_stdout}");
    assert!(dry_stdout.contains("-Xpack=4"), "stdout={dry_stdout}");

    // 2. Full import generates workspace, IMPORT_REPORT.md, and prints warnings
    let dest = base.join("imported-demo");
    let out = Command::new(new_bin())
        .args([
            dest.to_str().unwrap(),
            "--from-ide",
            mtpj.to_str().unwrap(),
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
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("warning:"), "stdout={stdout}");
    assert!(dest.join("CMakeLists.txt").is_file());
    assert!(dest.join("CMakePresets.json").is_file());
    assert!(dest.join("Cargo.toml").is_file());
    assert!(dest.join(".cargo/config.toml").is_file());
    assert!(dest.join("debug_csplus.mtpj").is_file());
    assert!(dest.join("IMPORT_REPORT.md").is_file());
}

#[test]
fn cli_rejects_incompatible_flags_with_from_ide_and_supports_allow_external_root() {
    let base_guard =
        PrivateTempDir::new_with_suffix("cargo_rustauto_new_cli_test", "ide_ext_cli").unwrap();
    let base = base_guard.path();

    let ws = base.join("ws");
    let src = ws.join("ads_app");
    let shared_inc = ws.join("shared/inc");
    let hal = ws.join("hal");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&shared_inc).unwrap();
    fs::create_dir_all(&hal).unwrap();
    fs::write(shared_inc.join("sdk.h"), "#define SDK_VAL 7\n").unwrap();
    fs::write(hal.join("hal.c"), "int hal_fn(void) { return 3; }\n").unwrap();
    fs::write(
        src.join("src/main.c"),
        "#include \"sdk.h\"\nint main(void) { return SDK_VAL; }\n",
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>CliExtAds</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
  <linkedResources>
    <link><name>hal</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/hal</locationURI></link>
  </linkedResources>
</projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath"><listOptionValue value="../shared/inc"/></option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    // 1. --from-ide + --template nostd exits non-zero before writing files
    let bad_tpl_dest = base.join("bad-tpl");
    let bad_tpl_out = Command::new(new_bin())
        .args([
            bad_tpl_dest.to_str().unwrap(),
            "--from-ide",
            src.to_str().unwrap(),
            "--template",
            "nostd",
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert!(!bad_tpl_out.status.success());
    assert!(!bad_tpl_dest.exists());
    let bad_tpl_err = String::from_utf8_lossy(&bad_tpl_out.stderr);
    assert!(bad_tpl_err.contains("--template"), "stderr={bad_tpl_err}");

    // 2. --from-ide + --vendor-crates exits non-zero before writing files
    let bad_vc_dest = base.join("bad-vc");
    let bad_vc_out = Command::new(new_bin())
        .args([
            bad_vc_dest.to_str().unwrap(),
            "--from-ide",
            src.to_str().unwrap(),
            "--vendor-crates",
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert!(!bad_vc_out.status.success());
    assert!(!bad_vc_dest.exists());
    let bad_vc_err = String::from_utf8_lossy(&bad_vc_out.stderr);
    assert!(
        bad_vc_err.contains("--vendor-crates"),
        "stderr={bad_vc_err}"
    );

    // 3. --from-ide with --allow-external-root succeeds and vendors external + linked files
    let ok_dest = base.join("ok-ext");
    let ok_out = Command::new(new_bin())
        .args([
            ok_dest.to_str().unwrap(),
            "--from-ide",
            src.to_str().unwrap(),
            "--allow-external-root",
            ws.to_str().unwrap(),
            "--allow-missing-prefix",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_out.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&ok_out.stdout),
        String::from_utf8_lossy(&ok_out.stderr)
    );
    assert!(
        ok_dest
            .join("imported/external/ws/shared/inc/sdk.h")
            .is_file()
    );
    assert!(ok_dest.join("imported/linked/hal/hal.c").is_file());
    let report = fs::read_to_string(ok_dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("Copied (`imported/linked/hal`)"),
        "{report}"
    );
}
