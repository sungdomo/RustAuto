use super::*;
use crate::xml::parse_xml;
use crate::{
    BoardMode, CliAction, CliConfig, DebuggerSelection, TemplateKind, parse_cli_args,
    scaffold_project,
};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn xml_parser_handles_bom_comments_cdata_entities_and_errors() {
    let doc = "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <!-- header comment -->\n\
        <root attr=\"a &amp; b &lt; c &quot;d&quot; &#65; &#x42;\">\n\
          <child empty=\"true\"/>\n\
          <text><![CDATA[x < y & z]]></text>\n\
        </root>";
    let root = parse_xml(doc).expect("valid XML should parse");
    assert_eq!(root.name, "root");
    assert_eq!(root.attr("attr"), Some("a & b < c \"d\" A B"));
    assert_eq!(
        root.first_child("child").and_then(|c| c.attr("empty")),
        Some("true")
    );
    assert_eq!(
        root.first_child("text")
            .map(crate::xml::XmlElement::text_content),
        Some("x < y & z".to_string())
    );

    assert!(parse_xml("<root><child></root>").is_err());
    assert!(parse_xml("<root><!-- unterminated").is_err());
    assert!(parse_xml("<root>unclosed").is_err());
}

#[test]
fn mcu_mapper_resolves_tricore_and_rh850_and_rejects_ambiguous_or_unknown() {
    let tc37 = mcu::map_mcu_to_target("TC377TP-96F300S").unwrap();
    assert_eq!(tc37.target.triple, "tricore-tc162-unknown-none-eabi");
    assert_eq!(tc37.cpu, "tc37x");

    let tc39 = mcu::map_mcu_to_target("AURIX TC397XP").unwrap();
    assert_eq!(tc39.target.triple, "tricore-tc162-unknown-none-eabi");
    assert_eq!(tc39.cpu, "tc39x");

    let tc4d = mcu::map_mcu_to_target("TC4D9XP").unwrap();
    assert_eq!(tc4d.target.triple, "tricore-tc18-unknown-none-eabi");
    assert_eq!(tc4d.cpu, "tc4dx");

    let g3m = mcu::map_mcu_to_target("R7F701587").unwrap();
    assert_eq!(g3m.target.triple, "rh850-g3m-unknown-none-eabi");
    assert_eq!(g3m.cpu, "rh850g3m");

    let g4mh = mcu::map_mcu_to_target("R7F702544").unwrap();
    assert_eq!(g4mh.target.triple, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(g4mh.cpu, "rh850g4mh");

    let g4fxu = mcu::map_mcu_to_target("RH850G4MH-FXU").unwrap();
    assert_eq!(g4fxu.target.triple, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(g4fxu.cpu, "rh850g4mh-fxu");

    let ambig_err = mcu::map_mcu_to_target("TC3xx").unwrap_err();
    assert!(ambig_err.contains("--target") && ambig_err.contains("--cpu"));

    let unknown_err = mcu::map_mcu_to_target("MYSTERY_MCU_9000").unwrap_err();
    assert!(unknown_err.contains("--target") && unknown_err.contains("--cpu"));

    // Explicit CLI override works even if detected MCU is unknown
    let overridden = mcu::resolve_imported_target_and_cpu(
        Some("MYSTERY_MCU_9000"),
        Some("rh850-g4mh-unknown-none-ccrh"),
        Some("rh850g4mh"),
    )
    .unwrap();
    assert_eq!(overridden.target.triple, "rh850-g4mh-unknown-none-ccrh");
    assert_eq!(overridden.cpu, "rh850g4mh");
}

#[test]
fn flag_translator_maps_tasking_hightec_ccrh_and_records_unmapped() {
    let ads_res = flags::translate_vendor_flags(
        VendorIde::Ads,
        &svec(&["-Ot", "--iso=99", "--uchar", "--debug-info", "--tradeoff=4"]),
    );
    assert!(ads_res.compile_flags.contains(&"-O2".to_string()));
    assert!(ads_res.compile_flags.contains(&"-std=c99".to_string()));
    assert!(
        ads_res
            .compile_flags
            .contains(&"-funsigned-char".to_string())
    );
    assert!(ads_res.compile_flags.contains(&"-g".to_string()));
    assert_eq!(ads_res.unmapped.len(), 1);
    assert_eq!(ads_res.unmapped[0].vendor_flag, "--tradeoff=4");

    let ht_res = flags::translate_vendor_flags(
        VendorIde::HighTec,
        &svec(&[
            "-O2",
            "-g3",
            "-ffunction-sections",
            "-Wl,--gc-sections",
            "-maligned-data-sections",
        ]),
    );
    assert!(ht_res.compile_flags.contains(&"-O2".to_string()));
    assert!(
        ht_res
            .compile_flags
            .contains(&"-ffunction-sections".to_string())
    );
    assert!(ht_res.link_flags.contains(&"-Wl,--gc-sections".to_string()));
    assert_eq!(ht_res.unmapped.len(), 1);
    assert_eq!(ht_res.unmapped[0].vendor_flag, "-maligned-data-sections");

    let ccrh_res = flags::translate_vendor_flags(
        VendorIde::CsPlus,
        &svec(&["-Ospeed", "-goptimize", "-Xchar=unsigned", "-Xpack=4"]),
    );
    assert!(ccrh_res.compile_flags.contains(&"-O2".to_string()));
    assert!(ccrh_res.compile_flags.contains(&"-g".to_string()));
    assert!(
        ccrh_res
            .compile_flags
            .contains(&"-funsigned-char".to_string())
    );
    assert_eq!(ccrh_res.unmapped.len(), 1);
    assert_eq!(ccrh_res.unmapped[0].vendor_flag, "-Xpack=4");
}

#[test]
fn cli_parses_import_flags_and_rejects_misuse() {
    let parsed = parse_cli_args(&svec(&[
        "my-imported",
        "--from-ide",
        "/tmp/ads_proj",
        "--ide",
        "ads",
        "--config",
        "Release",
        "--dry-run",
    ]))
    .unwrap();
    let CliAction::Run(cfg) = parsed else {
        panic!("expected CliAction::Run");
    };
    assert_eq!(cfg.from_ide, Some(PathBuf::from("/tmp/ads_proj")));
    assert_eq!(cfg.ide, VendorIde::Ads);
    assert_eq!(cfg.config.as_deref(), Some("Release"));
    assert!(cfg.dry_run);

    assert!(parse_cli_args(&svec(&["my-app", "--ide", "ads"])).is_err());
    assert!(parse_cli_args(&svec(&["my-app", "--config", "Debug"])).is_err());
    assert!(parse_cli_args(&svec(&["my-app", "--dry-run"])).is_err());
    assert!(parse_cli_args(&svec(&["my-app", "--from-ide", "/tmp/x", "--ide", "iar"])).is_err());
}

fn create_ads_fixture(root: &Path) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("inc")).unwrap();
    fs::create_dir_all(root.join("tests")).unwrap();
    fs::create_dir_all(root.join("ld")).unwrap();

    fs::write(
        root.join("inc/app.h"),
        "#ifndef APP_H\n#define APP_H\nint app_step(int x);\n#endif\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.c"),
        "#include \"app.h\"\n#pragma section code \"my_fast_code\"\nint main(void) { return app_step(1); }\n",
    )
    .unwrap();
    fs::write(
        root.join("src/ctrl.c"),
        "#include \"app.h\"\nint app_step(int x) { return x + 1; }\n",
    )
    .unwrap();
    fs::write(
        root.join("tests/excluded_test.c"),
        "int excluded_fn(void) { return 0; }\n",
    )
    .unwrap();
    fs::write(
        root.join("ld/tc37x.lsl"),
        r#"
memory pflash0 {
    mau = 8;
    size = 2M;
    type = rom;
    map (dest=bus:spe:fpi_bus, dest_offset=0x80000000, size=2M);
}
memory dspr0 {
    mau = 8;
    size = 240K;
    type = ram;
    map (dest=bus:spe:fpi_bus, dest_offset=0x70000000, size=240K);
}
section_layout :vtc:linear {
    group code (ordered, run_addr=mem:pflash0) {
        select ".text*";
    }
    group data (ordered, run_addr=mem:dspr0) {
        select ".bss*";
    }
}
"#,
    )
    .unwrap();

    fs::write(
        root.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>AdsMotorCtrl</name>
  <natures>
    <nature>com.infineon.aurix.buildsystem.aurixnature</nature>
  </natures>
  <linkedResources>
    <link>
      <name>ext/missing_driver.c</name>
      <type>1</type>
      <locationURI>PROJECT_LOC/ext/missing_driver.c</locationURI>
    </link>
  </linkedResources>
</projectDescription>
"#,
    )
    .unwrap();

    fs::write(
        root.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <sourceEntries>
            <entry kind="sourcePath" name="" excluding="tests/"/>
          </sourceEntries>
          <toolChain id="com.infineon.aurix.toolchain" superClass="com.infineon.aurix.toolchain">
            <option id="com.tasking.tricore.cpu" superClass="com.tasking.tricore.cpu" value="com.tasking.tricore.cpu.TC377TP"/>
            <tool id="com.tasking.tricore.compiler" superClass="com.tasking.tricore.compiler">
              <option id="inc" valueType="includePath">
                <listOptionValue value="&quot;${workspace_loc:/${ProjName}/inc}&quot;"/>
              </option>
              <option id="defs" valueType="definedSymbols">
                <listOptionValue value="AURIX_TC37X=1"/>
                <listOptionValue value="USE_CAN"/>
              </option>
              <option id="opt" superClass="com.tasking.tricore.optimization.level" value="com.tasking.tricore.optimization.level.more"/>
              <option id="misc" superClass="com.tasking.tricore.otherFlags" value="--iso=99 --uchar --tradeoff=4"/>
            </tool>
            <tool id="com.tasking.tricore.linker" superClass="com.tasking.tricore.linker">
              <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="${workspace_loc:/${ProjName}/ld/tc37x.lsl}"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();
}

#[test]
fn imports_ads_project_with_lsl_translation_exclusions_and_report() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ads").unwrap();
    let src = tmp.path().join("ads_src");
    let dest = tmp.path().join("ads-migrated");
    create_ads_fixture(&src);

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };

    let summary = scaffold_project(&cfg).expect("ADS import should succeed");
    assert_eq!(summary.target_triple, "tricore-tc162-unknown-none-eabi");
    assert_eq!(summary.cpu, "tc37x");
    assert!(!summary.warnings.is_empty());

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("imported/src/main.c"));
    assert!(cmake.contains("imported/src/ctrl.c"));
    assert!(!cmake.contains("excluded_test.c"));
    assert!(cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/inc"));
    assert!(cmake.contains("AURIX_TC37X=1"));
    assert!(cmake.contains("USE_CAN"));
    assert!(cmake.contains("-O2"));
    assert!(cmake.contains("-std=c99"));
    assert!(cmake.contains("-funsigned-char"));
    // lsl-to-ld.py ran and wired linker/tc37x.ld
    if repo_root().join("scripts/lsl-to-ld.py").is_file() {
        assert!(dest.join("linker/tc37x.ld").is_file());
        assert!(cmake.contains("-T${CMAKE_CURRENT_SOURCE_DIR}/linker/tc37x.ld"));
    }

    assert!(dest.join("CMakePresets.json").is_file());
    assert!(dest.join("Cargo.toml").is_file());
    assert!(dest.join(".cargo/config.toml").is_file());
    assert!(dest.join(".vscode/settings.json").is_file());
    assert!(dest.join(".clangd").is_file());
    assert!(dest.join(".clang-tidy").is_file());
    assert!(dest.join("debug.cmm").is_file());

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(report.contains("Infineon AURIX Development Studio (ADS)"));
    assert!(report.contains("--tradeoff=4"));
    assert!(report.contains("ext/missing_driver.c"));
    assert!(report.contains("#pragma section"));
    // Source directory must remain untouched (no generated files written into src)
    assert!(!src.join("CMakeLists.txt").exists());
    assert!(!src.join("IMPORT_REPORT.md").exists());
}

#[test]
fn imports_hightec_multiconfig_with_config_selection_and_gnu_ld() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "hightec").unwrap();
    let src = tmp.path().join("ht_src");
    let dest = tmp.path().join("ht-migrated");
    fs::create_dir_all(src.join("app")).unwrap();
    fs::create_dir_all(src.join("ld")).unwrap();

    fs::write(src.join("app/main.cpp"), "int main() { return 0; }\n").unwrap();
    fs::write(
        src.join("ld/tc39x.ld"),
        "SECTIONS { .text : { *(.text) } }\n",
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>HighTecApp</name><natures><nature>com.rt.hightec.nature</nature></natures></projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ht.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ht.debug">
          <sourceEntries><entry kind="sourcePath" name="app"/></sourceEntries>
          <toolChain id="com.rt.hightec.toolchain">
            <option id="cpu" superClass="com.rt.hightec.cpu" value="TC397XP"/>
            <tool id="cc">
              <option id="defs" valueType="definedSymbols"><listOptionValue value="BUILD_DEBUG=1"/></option>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
    <cconfiguration id="ht.release">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Release" id="ht.release">
          <sourceEntries><entry kind="sourcePath" name="app"/></sourceEntries>
          <toolChain id="com.rt.hightec.toolchain">
            <option id="cpu" superClass="com.rt.hightec.cpu" value="TC397XP"/>
            <tool id="cc">
              <option id="defs" valueType="definedSymbols"><listOptionValue value="BUILD_RELEASE=1"/></option>
              <option id="flags" superClass="com.rt.hightec.otherFlags" value="-O2 -ffunction-sections -Wl,--gc-sections -T ld/tc39x.ld"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Auto,
        config: Some("Release".to_string()),
        allow_external_roots: Vec::new(),
        dry_run: false,
    };

    let summary = scaffold_project(&cfg).expect("HighTec import should succeed");
    assert_eq!(summary.target_triple, "tricore-tc162-unknown-none-eabi");
    assert_eq!(summary.cpu, "tc39x");

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("LANGUAGES C CXX"));
    assert!(cmake.contains("imported/app/main.cpp"));
    assert!(cmake.contains("BUILD_RELEASE=1"));
    assert!(!cmake.contains("BUILD_DEBUG=1"));
    assert!(cmake.contains("-T${CMAKE_CURRENT_SOURCE_DIR}/linker/tc39x.ld"));
    assert!(dest.join("linker/tc39x.ld").is_file());
}

#[test]
fn imports_e2studio_and_csplus_rh850_projects_with_sub_translation() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "rh850").unwrap();

    // 1. Renesas e2 studio fixture
    let e2_src = tmp.path().join("e2_src");
    let e2_dest = tmp.path().join("e2-migrated");
    fs::create_dir_all(e2_src.join("src")).unwrap();
    fs::create_dir_all(e2_src.join("inc")).unwrap();
    fs::write(e2_src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        e2_src.join("link.sub"),
        "-start=.text,.rodata/00000000,.data,.bss/FDE00000\n-entry=_start\n",
    )
    .unwrap();
    fs::write(
        e2_src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>E2Rh850</name><natures><nature>com.renesas.cdt.managedbuild.nature</nature></natures></projectDescription>"#,
    )
    .unwrap();
    fs::write(
        e2_src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="e2.dbg">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="HardwareDebug" id="e2.dbg">
          <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
          <toolChain id="com.renesas.cdt.ccrh">
            <option id="dev" superClass="com.renesas.cdt.device" value="R7F702544"/>
            <tool id="cc">
              <option id="inc" valueType="includePath"><listOptionValue value="inc"/></option>
              <option id="defs" valueType="definedSymbols"><listOptionValue value="RH850_U2B=1"/></option>
              <option id="misc" superClass="com.renesas.cdt.otherFlags" value="-Ospeed -subcommand=link.sub"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>"#,
    )
    .unwrap();

    let e2_cfg = CliConfig {
        project_dir: e2_dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(e2_src),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let e2_summary = scaffold_project(&e2_cfg).expect("e2 studio import should succeed");
    assert_eq!(e2_summary.target_triple, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(e2_summary.cpu, "rh850g4mh");
    assert!(e2_dest.join("debug-e2studio.launch").is_file());
    assert!(e2_dest.join("debug_csplus.mtpj").is_file());
    if repo_root().join("scripts/rlink-to-ld.py").is_file() {
        assert!(e2_dest.join("linker/link.ld").is_file());
    }

    // 2. Renesas CS+ .mtpj fixture
    let cs_src = tmp.path().join("cs_src");
    let cs_dest = tmp.path().join("cs-migrated");
    fs::create_dir_all(cs_src.join("src")).unwrap();
    fs::create_dir_all(cs_src.join("inc")).unwrap();
    fs::write(cs_src.join("src/app.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        cs_src.join("src/unused.c"),
        "int unused(void) { return 1; }\n",
    )
    .unwrap();
    fs::write(
        cs_src.join("rlink.sub"),
        "-start=.text,.rodata/00000000,.data,.bss/FEDD8000\n-entry=_start\n",
    )
    .unwrap();
    let mtpj = cs_src.join("BodyCtrl.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="BodyCtrl">
    <Device>R7F701587</Device>
    <Files>
      <File Path="src\app.c" />
      <File Path="src\unused.c" Exclude="true" />
      <File Path="rlink.sub" />
    </Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <IncludePath>inc</IncludePath>
      <MacroDefinition>CSPLUS_BUILD=1;USE_LIN</MacroDefinition>
      <CompilerOptions>-Osize -Xchar=unsigned -Xpack=4</CompilerOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let cs_cfg = CliConfig {
        project_dir: cs_dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let cs_summary = scaffold_project(&cs_cfg).expect("CS+ import should succeed");
    assert_eq!(cs_summary.target_triple, "rh850-g3m-unknown-none-eabi");
    assert_eq!(cs_summary.cpu, "rh850g3m");
    let cs_cmake = fs::read_to_string(cs_dest.join("CMakeLists.txt")).unwrap();
    assert!(cs_cmake.contains("imported/src/app.c"));
    assert!(!cs_cmake.contains("unused.c"));
    assert!(cs_cmake.contains("CSPLUS_BUILD=1"));
    assert!(cs_cmake.contains("USE_LIN"));
    assert!(cs_cmake.contains("-Os"));
    assert!(cs_cmake.contains("-funsigned-char"));
    assert!(cs_dest.join("debug_csplus.mtpj").is_file());
    assert!(cs_dest.join("debug_csplus.py").is_file());
    if repo_root().join("scripts/rlink-to-ld.py").is_file() {
        let cs_ld_path = cs_dest.join("linker/rlink.ld");
        assert!(cs_ld_path.is_file());
        let cs_ld = fs::read_to_string(&cs_ld_path).unwrap();
        assert!(cs_ld.contains("ORIGIN = 0xFEDD8000"));
        assert!(cs_ld.contains("ORIGIN = 0xFEE00000"));
        assert!(!cs_ld.contains("0xFF320080"));
    }
    assert!(cs_summary.warnings.iter().any(|w| w.contains("-Xpack=4")));
}

#[test]
fn dry_run_writes_no_files_and_path_traversal_is_rejected() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "dry_and_sec").unwrap();
    let src = tmp.path().join("ads_dry");
    let dest = tmp.path().join("should_not_exist");
    create_ads_fixture(&src);

    let dry_cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::NoStd,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: true,
    };
    let summary = scaffold_project(&dry_cfg).expect("dry-run should succeed");
    assert!(summary.dry_run);
    assert!(summary.written_files.is_empty());
    assert!(!dest.exists());

    // Path traversal in include path must be rejected
    let evil_src = tmp.path().join("evil_proj");
    fs::create_dir_all(&evil_src).unwrap();
    fs::write(
        evil_src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <toolChain><option id="cpu" superClass="cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath"><listOptionValue value="../../etc/passwd"/></option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let err = parse_vendor_project(&evil_src, VendorIde::Ads, None).unwrap_err();
    assert!(err.contains("path traversal"));
}

#[test]
fn rejects_linker_script_traversal_and_absolute_paths_after_normalization() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sec_paths").unwrap();

    // Fix 2: normalize_rel_path must preserve root/drive prefixes so validation rejects them.
    for abs in ["/etc/passwd", "\\Windows\\System32\\a.c", "C:\\foo\\bar.c"] {
        let norm = normalize_rel_path(abs);
        assert!(
            validate_safe_relative_path(&norm).is_err(),
            "expected rejection for raw={abs:?} norm={norm:?}"
        );
        assert!(
            validate_safe_relative_path(abs).is_err(),
            "expected rejection for raw={abs:?}"
        );
    }

    // Fix 1: Linker script path traversal is rejected by parse_vendor_project().
    let ld_src = tmp.path().join("evil_ld");
    fs::create_dir_all(&ld_src).unwrap();
    fs::write(
        ld_src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <toolChain><option id="cpu" superClass="cpu" value="TC377TP"/>
      <tool id="ld"><option id="script" superClass="linker.script" value="../../etc/passwd"/></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let err = parse_vendor_project(&ld_src, VendorIde::Ads, None).unwrap_err();
    assert!(err.contains("path traversal"), "unexpected err: {err}");
}

#[cfg(unix)]
#[test]
fn rejects_symlink_sources_and_linker_scripts() {
    use std::os::unix::fs::symlink;

    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sec_symlink").unwrap();
    let outside = tmp.path().join("secret.c");
    let outside_ld = tmp.path().join("secret.ld");
    fs::write(&outside, "int secret(void) { return 42; }\n").unwrap();
    fs::write(&outside_ld, "SECTIONS {}\n").unwrap();

    let src = tmp.path().join("sym_proj");
    let dest = tmp.path().join("sym_dest");
    fs::create_dir_all(src.join("src")).unwrap();
    symlink(&outside, src.join("src/leak.c")).unwrap();
    symlink(&outside_ld, src.join("leak.ld")).unwrap();

    let project = ImportedProject {
        ide: VendorIde::Ads,
        project_name: "sym".to_string(),
        source_root: src.clone(),
        selected_config: "Debug".to_string(),
        available_configs: vec!["Debug".to_string()],
        detected_mcu: Some("TC377TP".to_string()),
        source_files: vec!["src/leak.c".to_string()],
        excluded_patterns: Vec::new(),
        include_paths: Vec::new(),
        external_includes: Vec::new(),
        approved_external_roots: Vec::new(),
        macros: Vec::new(),
        raw_flags: Vec::new(),
        boolean_options: Vec::new(),
        c_options: ScopedOptions::default(),
        cxx_options: ScopedOptions::default(),
        asm_options: ScopedOptions::default(),
        linker_boolean_options: Vec::new(),
        workspace_sibling_includes: Vec::new(),
        resource_overrides: Vec::new(),
        raw_libraries: Vec::new(),
        library_search_paths: Vec::new(),
        raw_user_objs: Vec::new(),
        vendored_binaries: Vec::new(),
        link_libraries: Vec::new(),
        linker_script: Some(LinkerScriptInfo {
            kind: LinkerScriptKind::GnuLd,
            raw_reference: "leak.ld".to_string(),
            source_path: Some(src.join("leak.ld")),
            copied_rel_path: None,
            translated_ld_rel_path: None,
            translation_command: None,
        }),
        linked_resources: Vec::new(),
        linked_files_to_copy: Vec::new(),
        warnings: Vec::new(),
    };

    let mut written = Vec::new();
    let err = copy_imported_sources(&project, &dest, &mut written).unwrap_err();
    assert!(err.contains("symlink"), "unexpected err: {err}");

    let assets = ResolvedAssets {
        prefix_dir: tmp.path().to_path_buf(),
        bsp_dir: tmp.path().join("bsp"),
        cmake_dir: tmp.path().join("cmake"),
        crates_dir: tmp.path().join("crates"),
    };
    let mut prepared = PreparedImport {
        project,
        flags: FlagTranslationResult::default(),
        scoped_flags: ScopedCompileFlags::default(),
        file_overrides: Vec::new(),
        pragma_findings: Vec::new(),
        target: rustauto_targets::catalog::lookup_target("tricore-tc162-unknown-none-eabi")
            .unwrap(),
        cpu: "tc37x",
    };
    let ld_err =
        process_linker_script(&mut prepared, &dest, &assets, true, &mut written).unwrap_err();
    assert!(ld_err.contains("symlink"), "unexpected ld_err: {ld_err}");
}

#[test]
fn validates_control_chars_escapes_cmake_and_selects_cpp17_preset() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sec_cmake").unwrap();

    // Control characters in compiler flags must be rejected.
    let ctrl_src = tmp.path().join("ctrl_proj");
    fs::create_dir_all(&ctrl_src).unwrap();
    fs::write(
        ctrl_src.join(".cproject"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<cproject><storageModule><cconfiguration><storageModule>\n\
  <configuration name=\"Debug\">\n\
    <toolChain><option id=\"cpu\" superClass=\"cpu\" value=\"TC377TP\"/>\n\
      <tool id=\"cc\"><option id=\"other\" superClass=\"otherflags\" value=\"-O2&#27;evil\"/></tool>\n\
    </toolChain>\n\
  </configuration>\n\
</storageModule></cconfiguration></storageModule></cproject>",
    )
    .unwrap();
    let err = parse_vendor_project(&ctrl_src, VendorIde::Ads, None).unwrap_err();
    assert!(
        err.contains("control") || err.contains("flag"),
        "unexpected err: {err}"
    );

    // `$` and `;` must be escaped and `.cpp` selects `PRESET cpp17`.
    let assets = ResolvedAssets {
        prefix_dir: tmp.path().to_path_buf(),
        bsp_dir: tmp.path().join("bsp"),
        cmake_dir: tmp.path().join("cmake"),
        crates_dir: tmp.path().join("crates"),
    };
    let target =
        rustauto_targets::catalog::lookup_target("tricore-tc162-unknown-none-eabi").unwrap();
    let rendered =
        crate::templates::render_imported_cmake_lists(&crate::templates::ImportedCmakeParams {
            project_name: "cpp_imp",
            target,
            cpu: "tc37x",
            board: BoardMode::Qemu,
            assets: &assets,
            source_files: &["src/app.cpp".to_string()],
            include_paths: &["inc$dir;x".to_string()],
            c_include_paths: &[],
            cxx_include_paths: &[],
            asm_include_paths: &[],
            macros: &["FOO=1;BAR=$ENV{PATH}".to_string()],
            c_macros: &[],
            cxx_macros: &[],
            asm_macros: &[],
            compile_flags: &["-DTEST=$x;y".to_string()],
            c_compile_flags: &[],
            cxx_compile_flags: &[],
            asm_compile_flags: &[],
            file_overrides: &[],
            link_flags: &["-Wl,--defsym=A=1;B=$z".to_string()],
            link_libraries: &[],
            linker_script_rel: Some("linker/a$b;c.ld"),
            source_ide_label: "ADS",
        });
    assert!(rendered.contains("inc\\$dir\\;x"), "{rendered}");
    assert!(rendered.contains("FOO=1\\;BAR=\\$ENV{PATH}"), "{rendered}");
    assert!(rendered.contains("-DTEST=\\$x\\;y"), "{rendered}");
    assert!(rendered.contains("-Wl,--defsym=A=1\\;B=\\$z"), "{rendered}");
    assert!(rendered.contains("linker/a\\$b\\;c.ld"), "{rendered}");
    assert!(rendered.contains("PRESET cpp17"), "{rendered}");
}

#[test]
fn eclipse_boolean_option_does_not_overwrite_detected_mcu() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "eclipse_bool").unwrap();
    let src = tmp.path().join("bool_proj");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <toolChain>
      <option id="cpu" superClass="cpu" value="TC377TP"/>
      <option id="enable_cpu_workaround" superClass="cpu.workaround" valueType="boolean" value="true"/>
      <option id="other_cpu_label" superClass="cpu.label" value="not-a-real-mcu"/>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let proj = parse_vendor_project(&src, VendorIde::Ads, None).expect("parse should succeed");
    assert_eq!(proj.detected_mcu.as_deref(), Some("TC377TP"));
}

#[test]
fn cli_validates_external_roots_and_rejects_incompatible_flags_with_from_ide() {
    let parsed = parse_cli_args(&svec(&[
        "my-imported",
        "--from-ide",
        "/tmp/ads_proj",
        "--template",
        "cmake-cpp",
        "--allow-external-root",
        "/tmp/sdk_a",
        "--allow-external-root",
        "/tmp/sdk_b",
    ]))
    .expect("--template cmake-cpp and repeatable --allow-external-root should succeed");
    let CliAction::Run(cfg) = parsed else {
        panic!("expected CliAction::Run");
    };
    assert_eq!(cfg.template, TemplateKind::CmakeCpp);
    assert_eq!(
        cfg.allow_external_roots,
        vec![PathBuf::from("/tmp/sdk_a"), PathBuf::from("/tmp/sdk_b")]
    );

    // --allow-external-root without --from-ide must fail
    let err_no_ide =
        parse_cli_args(&svec(&["my-app", "--allow-external-root", "/tmp/sdk"])).unwrap_err();
    assert!(
        err_no_ide.contains("--allow-external-root") && err_no_ide.contains("--from-ide"),
        "unexpected err: {err_no_ide}"
    );

    // --template nostd with --from-ide must fail
    let err_tpl = parse_cli_args(&svec(&[
        "my-app",
        "--from-ide",
        "/tmp/ads_proj",
        "--template",
        "nostd",
    ]))
    .unwrap_err();
    assert!(
        err_tpl.contains("--template") && err_tpl.contains("--from-ide"),
        "unexpected err: {err_tpl}"
    );

    // --vendor-crates with --from-ide must fail
    let err_vendor = parse_cli_args(&svec(&[
        "my-app",
        "--from-ide",
        "/tmp/ads_proj",
        "--vendor-crates",
    ]))
    .unwrap_err();
    assert!(
        err_vendor.contains("--vendor-crates") && err_vendor.contains("--from-ide"),
        "unexpected err: {err_vendor}"
    );
}

#[test]
fn eclipse_external_includes_linker_and_linked_resources_require_and_honor_approval() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ext_eclipse").unwrap();
    let workspace = tmp.path().join("vendor_ws");
    let src = workspace.join("app_proj");
    let shared_inc = workspace.join("shared/inc");
    let illd_dir = workspace.join("iLLD");
    let hal_dir = workspace.join("hal");

    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&shared_inc).unwrap();
    fs::create_dir_all(&illd_dir).unwrap();
    fs::create_dir_all(hal_dir.join("inc")).unwrap();
    fs::create_dir_all(hal_dir.join("tests")).unwrap();

    fs::write(shared_inc.join("shared_cfg.h"), "#define SHARED_OK 1\n").unwrap();
    fs::write(
        illd_dir.join("tc37x_ext.lsl"),
        r#"
memory pflash0 {
    mau = 8;
    size = 2M;
    type = rom;
    map (dest=bus:spe:fpi_bus, dest_offset=0x80000000, size=2M);
}
memory dspr0 {
    mau = 8;
    size = 240K;
    type = ram;
    map (dest=bus:spe:fpi_bus, dest_offset=0x70000000, size=240K);
}
section_layout :vtc:linear {
    group code (ordered, run_addr=mem:pflash0) { select ".text*"; }
    group data (ordered, run_addr=mem:dspr0) { select ".bss*"; }
}
"#,
    )
    .unwrap();
    fs::write(hal_dir.join("inc/hal_gpio.h"), "int hal_init(void);\n").unwrap();
    fs::write(
        hal_dir.join("hal_gpio.c"),
        "#include \"hal_gpio.h\"\nint hal_init(void) { return 0; }\n",
    )
    .unwrap();
    fs::write(
        hal_dir.join("tests/hal_test.c"),
        "int hal_test(void) { return 1; }\n",
    )
    .unwrap();
    fs::write(
        src.join("src/main.c"),
        "#include \"shared_cfg.h\"\n#include \"hal_gpio.h\"\nint main(void) { return SHARED_OK + hal_init(); }\n",
    )
    .unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>ExtAdsApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
  <linkedResources>
    <link>
      <name>hal</name>
      <type>2</type>
      <locationURI>PARENT-1-PROJECT_LOC/hal</locationURI>
    </link>
  </linkedResources>
</projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <sourceEntries>
            <entry kind="sourcePath" name="" excluding="hal/tests/"/>
          </sourceEntries>
          <toolChain id="com.infineon.aurix.toolchain">
            <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
            <tool id="cc">
              <option id="inc" valueType="includePath">
                <listOptionValue value="../shared/inc"/>
              </option>
            </tool>
            <tool id="ld">
              <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="../iLLD/tc37x_ext.lsl"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    // 1. Default import without --allow-external-root must fail with actionable hint
    let default_err = parse_vendor_project(&src, VendorIde::Ads, None).unwrap_err();
    assert!(
        default_err.contains("../shared/inc")
            && default_err.contains("path traversal")
            && default_err.contains("--allow-external-root"),
        "unexpected default_err: {default_err}"
    );

    // 2. With --allow-external-root pointing to vendor_ws, full import succeeds
    let dest = tmp.path().join("migrated-ext");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: vec![workspace.clone()],
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).expect("approved external root import should succeed");
    assert!(!summary.dry_run);

    // External header, external linker script, and linked HAL sources/headers are vendored
    assert!(
        dest.join("imported/external/vendor_ws/shared/inc/shared_cfg.h")
            .is_file()
    );
    assert!(dest.join("linker/tc37x_ext.lsl").is_file());
    assert!(dest.join("imported/linked/hal/hal_gpio.c").is_file());
    assert!(dest.join("imported/linked/hal/inc/hal_gpio.h").is_file());
    // Excluded linked file must not be copied or compiled
    assert!(!dest.join("imported/linked/hal/tests/hal_test.c").exists());

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("imported/src/main.c"), "{cmake}");
    assert!(cmake.contains("imported/linked/hal/hal_gpio.c"), "{cmake}");
    assert!(!cmake.contains("hal_test.c"), "{cmake}");
    assert!(
        cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/external/vendor_ws/shared/inc"),
        "{cmake}"
    );
    assert!(
        cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/linked/hal/inc"),
        "{cmake}"
    );
    // No host absolute path to vendor_ws in CMakeLists.txt
    assert!(
        !cmake.contains(&workspace.display().to_string()),
        "CMakeLists.txt must not leak host absolute paths: {cmake}"
    );

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("Copied (`imported/linked/hal`)"),
        "{report}"
    );
    assert!(!report.contains("| Resolved |"), "{report}");
    // Source and external directories remain untouched
    assert!(!src.join("CMakeLists.txt").exists());
    assert!(!workspace.join("CMakeLists.txt").exists());
}

#[test]
fn unapproved_eclipse_linked_resource_is_skipped_with_warning_and_accurate_report() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "unapproved_link").unwrap();
    let workspace = tmp.path().join("ws");
    let src = workspace.join("proj");
    let hal = workspace.join("hal");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&hal).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(hal.join("driver.c"), "int drv(void) { return 1; }\n").unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>UnapprovedLinkApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
  <linkedResources>
    <link>
      <name>hal</name>
      <type>2</type>
      <locationURI>PARENT-1-PROJECT_LOC/hal</locationURI>
    </link>
  </linkedResources>
</projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let dest = tmp.path().join("dest-unapproved");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).expect("import should succeed while skipping link");
    assert!(
        summary
            .warnings
            .iter()
            .any(|w| w.contains("hal") && w.contains("--allow-external-root")),
        "expected warning for unapproved link: {:?}",
        summary.warnings
    );
    assert!(!dest.join("imported/linked/hal").exists());

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(!cmake.contains("driver.c"), "{cmake}");

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("Skipped (approval required)"),
        "expected Skipped (approval required) in report: {report}"
    );
    assert!(!report.contains("| Resolved |"), "{report}");
    assert!(
        !report.contains(&workspace.display().to_string()),
        "IMPORT_REPORT.md should not disclose host canonical path: {report}"
    );
    assert!(
        summary
            .warnings
            .iter()
            .all(|w| !w.contains(&workspace.display().to_string())),
        "warnings should not disclose host canonical path: {:?}",
        summary.warnings
    );
}

#[test]
fn csplus_external_include_and_linker_script_fail_by_default_and_succeed_with_approval() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_ext").unwrap();
    let ws = tmp.path().join("rh850_ws");
    let src = ws.join("app");
    let shared_inc = ws.join("shared/inc");
    let sdk_ld = ws.join("sdk");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&shared_inc).unwrap();
    fs::create_dir_all(&sdk_ld).unwrap();

    fs::write(shared_inc.join("board.h"), "#define BOARD_REV 2\n").unwrap();
    fs::write(
        src.join("src/app.c"),
        "#include \"board.h\"\nint main(void) { return BOARD_REV; }\n",
    )
    .unwrap();
    fs::write(
        sdk_ld.join("ext_rlink.sub"),
        "-start=.text,.rodata/00000000,.data,.bss/FDE00000\n-entry=_start\n",
    )
    .unwrap();
    let mtpj = src.join("App.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="App">
    <Device>R7F702544</Device>
    <Files><File Path="src\app.c" /></Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <IncludePath>..\shared\inc</IncludePath>
      <SubCommandFile>..\sdk\ext_rlink.sub</SubCommandFile>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let err = parse_vendor_project(&mtpj, VendorIde::CsPlus, None).unwrap_err();
    assert!(
        err.contains("../shared/inc")
            && err.contains("path traversal")
            && err.contains("--allow-external-root"),
        "unexpected err: {err}"
    );

    let dest = tmp.path().join("csplus-migrated");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: vec![ws.clone()],
        dry_run: false,
    };
    scaffold_project(&cfg).expect("CS+ import with approved root should succeed");
    assert!(
        dest.join("imported/external/rh850_ws/shared/inc/board.h")
            .is_file()
    );
    assert!(dest.join("linker/ext_rlink.sub").is_file());
    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/external/rh850_ws/shared/inc"),
        "{cmake}"
    );
    assert!(!cmake.contains(&ws.display().to_string()), "{cmake}");
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_inside_approved_external_roots_and_linked_resources() {
    use std::os::unix::fs::symlink;

    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ext_symlink").unwrap();
    let secret = tmp.path().join("secret.h");
    fs::write(&secret, "#define SECRET 1\n").unwrap();

    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let shared_inc = ws.join("shared/inc");
    let hal = ws.join("hal");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&shared_inc).unwrap();
    fs::create_dir_all(&hal).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    symlink(&secret, shared_inc.join("leak.h")).unwrap();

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

    let dest = tmp.path().join("dest_sym");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![ws.clone()],
        dry_run: false,
    };
    let err = scaffold_project(&cfg).unwrap_err();
    assert!(err.contains("symlink"), "unexpected err: {err}");

    // Symlink inside linked resource directory must also be rejected
    fs::remove_file(shared_inc.join("leak.h")).unwrap();
    symlink(&secret, hal.join("leak_hal.h")).unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>SymLinkHal</name>
  <linkedResources>
    <link><name>hal</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/hal</locationURI></link>
  </linkedResources>
</projectDescription>"#,
    )
    .unwrap();
    let link_err = parse_vendor_project_with_roots(&src, VendorIde::Ads, None, &[ws]).unwrap_err();
    assert!(
        link_err.contains("symlink"),
        "unexpected link_err: {link_err}"
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlink_traversal_outside_root_and_collapsed_dotdot_symlinks() {
    use std::os::unix::fs::symlink;

    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sym_bypass").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let approved_ext = tmp.path().join("approved_ext");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(approved_ext.join("inc")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(approved_ext.join("inc/ext.h"), "#define EXT 1\n").unwrap();

    // Case 1: ../sym_to_ext/inc where sym_to_ext (outside approved_ext) -> approved_ext
    symlink(&approved_ext, ws.join("sym_to_ext")).unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath"><listOptionValue value="../sym_to_ext/inc"/></option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let err1 = parse_vendor_project_with_roots(
        &src,
        VendorIde::Ads,
        None,
        std::slice::from_ref(&approved_ext),
    )
    .unwrap_err();
    assert!(
        err1.contains("symlink"),
        "expected symlink rejection for ../sym_to_ext/inc, got: {err1}"
    );

    // Case 2: sym_in_proj/../inc where lexical normalization would collapse sym_in_proj/..
    fs::create_dir_all(src.join("inc")).unwrap();
    symlink(&approved_ext, src.join("sym_in_proj")).unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath"><listOptionValue value="sym_in_proj/../approved_ext/inc"/></option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let err2 = parse_vendor_project_with_roots(
        &src,
        VendorIde::Ads,
        None,
        std::slice::from_ref(&approved_ext),
    )
    .unwrap_err();
    assert!(
        err2.contains("symlink"),
        "expected symlink rejection for sym_in_proj/../approved_ext/inc, got: {err2}"
    );

    // Case 3: linked resource traversing a symlink outside approved root
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>SymLinkTraverse</name>
  <linkedResources>
    <link><name>ext_inc</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/sym_to_ext/inc</locationURI></link>
  </linkedResources>
</projectDescription>"#,
    )
    .unwrap();
    let err3 =
        parse_vendor_project_with_roots(&src, VendorIde::Ads, None, &[approved_ext]).unwrap_err();
    assert!(
        err3.contains("symlink"),
        "expected symlink rejection for linked resource via sym_to_ext, got: {err3}"
    );
}

#[test]
fn linked_resource_status_is_skipped_when_excluded_non_code_or_empty_dir() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "linked_skipped").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let ext = ws.join("ext");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(ext.join("empty_dir")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(ext.join("excluded.c"), "int ex(void) { return 0; }\n").unwrap();
    fs::write(ext.join("notes.txt"), "plain text\n").unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>SkippedLinksApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
  <linkedResources>
    <link><name>excluded.c</name><type>1</type><locationURI>PARENT-1-PROJECT_LOC/ext/excluded.c</locationURI></link>
    <link><name>notes.txt</name><type>1</type><locationURI>PARENT-1-PROJECT_LOC/ext/notes.txt</locationURI></link>
    <link><name>empty_dir</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/ext/empty_dir</locationURI></link>
  </linkedResources>
</projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="" excluding="excluded.c"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let dest = tmp.path().join("dest_skipped");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![ws],
        dry_run: false,
    };
    scaffold_project(&cfg).expect("import should succeed");
    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("Skipped (excluded by project filter)"),
        "{report}"
    );
    assert!(
        report.contains("Skipped (not a C/C++/asm source or header file)"),
        "{report}"
    );
    assert!(
        report.contains("Skipped (no importable source or header files)"),
        "{report}"
    );
    assert!(!report.contains("Copied ("), "{report}");
}

#[test]
fn rejects_duplicate_linked_resource_names_and_copy_collisions() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "collisions").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let ext = ws.join("ext");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(ext.join("a")).unwrap();
    fs::create_dir_all(ext.join("b")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(ext.join("a/foo.c"), "int a(void) { return 1; }\n").unwrap();
    fs::write(ext.join("b/foo.c"), "int b(void) { return 2; }\n").unwrap();

    // Case 1: duplicate <link> name
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>DupLinkApp</name>
  <linkedResources>
    <link><name>hal</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/ext/a</locationURI></link>
    <link><name>hal</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/ext/b</locationURI></link>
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
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();
    let dup_err =
        parse_vendor_project_with_roots(&src, VendorIde::Ads, None, std::slice::from_ref(&ws))
            .unwrap_err();
    assert!(
        dup_err.contains("duplicate Eclipse linked resource"),
        "unexpected dup_err: {dup_err}"
    );

    // Case 2: source_root/external/ws/ext/a/hdr.h collides with external include ../ext/a
    fs::create_dir_all(src.join("external/ws/ext/a")).unwrap();
    fs::write(src.join("external/ws/ext/a/hdr.h"), "#define LOCAL 1\n").unwrap();
    fs::write(ext.join("a/hdr.h"), "#define EXTERNAL 2\n").unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>CollideApp</name></projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath"><listOptionValue value="../ext/a"/></option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let dest = tmp.path().join("dest_collide");
    let cfg = CliConfig {
        project_dir: dest,
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![ws],
        dry_run: false,
    };
    let collide_err = scaffold_project(&cfg).unwrap_err();
    assert!(
        collide_err.contains("destination collision"),
        "unexpected collide_err: {collide_err}"
    );
}

#[cfg(unix)]
#[test]
fn allows_symlinked_mount_ancestor_for_external_root_absolute_paths_and_linked_resources() {
    use std::os::unix::fs::symlink;

    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sym_mount").unwrap();
    let real_mount = tmp.path().join("real_mount");
    let sym_mount = tmp.path().join("sym_mount");
    let real_ws = real_mount.join("workspace");
    let real_proj = real_ws.join("proj");
    let real_sdk = real_ws.join("sdk");
    fs::create_dir_all(real_proj.join("src")).unwrap();
    fs::create_dir_all(real_sdk.join("inc")).unwrap();
    fs::create_dir_all(real_sdk.join("linked_src")).unwrap();
    fs::write(
        real_proj.join("src/main.c"),
        "int main(void) { return 0; }\n",
    )
    .unwrap();
    fs::write(real_sdk.join("inc/sdk.h"), "#define SDK_OK 1\n").unwrap();
    fs::write(
        real_sdk.join("linked_src/drv.c"),
        "int drv(void) { return 1; }\n",
    )
    .unwrap();
    fs::write(
        real_sdk.join("app.ld"),
        "SECTIONS { .text : { *(.text) } }\n",
    )
    .unwrap();

    // Simulate macOS /tmp -> /private/tmp or Linux /work -> /mnt/data/work
    symlink(&real_mount, &sym_mount).unwrap();

    let sym_ws = sym_mount.join("workspace");
    let sym_proj = sym_ws.join("proj");
    let sym_sdk = sym_ws.join("sdk");
    let abs_inc = sym_sdk.join("inc");
    let abs_ld = sym_sdk.join("app.ld");
    let abs_linked = sym_sdk.join("linked_src");

    fs::write(
        real_proj.join(".project"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>MountSymlinkApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
  <linkedResources>
    <link><name>sdk_drv</name><type>2</type><location>{}</location></link>
  </linkedResources>
</projectDescription>"#,
            abs_linked.display()
        ),
    )
    .unwrap();
    fs::write(
        real_proj.join(".cproject"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath">
        <listOptionValue value="../sdk/inc"/>
        <listOptionValue value="{}"/>
      </option></tool>
      <tool id="com.tasking.tricore.linker" superClass="com.tasking.tricore.linker">
        <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="{}"/>
      </tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
            abs_inc.display(),
            abs_ld.display()
        ),
    )
    .unwrap();

    let dest = tmp.path().join("dest_mount");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(sym_proj.clone()),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![sym_sdk.clone()],
        dry_run: false,
    };
    scaffold_project(&cfg).expect("import via symlinked mount ancestor should succeed");
    assert!(dest.join("imported/external/sdk/inc/sdk.h").is_file());
    assert!(dest.join("imported/linked/sdk_drv/drv.c").is_file());
    assert!(dest.join("linker/app.ld").is_file());

    // Symlink strictly *inside* the approved root must still be rejected even with symlinked mount
    symlink(real_sdk.join("inc"), real_sdk.join("sym_sub")).unwrap();
    let bad_abs_inc = sym_sdk.join("sym_sub").join("..").join("inc");
    fs::write(
        real_proj.join(".cproject"),
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      <tool id="cc"><option id="inc" valueType="includePath">
        <listOptionValue value="{}"/>
      </option></tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
            bad_abs_inc.display()
        ),
    )
    .unwrap();
    let err = parse_vendor_project_with_roots(
        &sym_proj,
        VendorIde::Ads,
        None,
        std::slice::from_ref(&sym_sdk),
    )
    .unwrap_err();
    assert!(
        err.contains("symlink"),
        "expected symlink rejection inside approved root, got: {err}"
    );
}

#[cfg(unix)]
#[test]
fn rejects_relative_linker_script_traversing_intermediate_symlink() {
    use std::os::unix::fs::symlink;

    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ld_sym_dir").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let ext = ws.join("approved_ext");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&ext).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(ext.join("app.ld"), "SECTIONS { .text : { *(.text) } }\n").unwrap();

    // proj/sym_dir -> ../approved_ext (intermediate symlink passing validate_safe_relative_path)
    symlink(&ext, src.join("sym_dir")).unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>LdSymDirApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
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
      <tool id="com.tasking.tricore.linker" superClass="com.tasking.tricore.linker">
        <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="sym_dir/app.ld"/>
      </tool>
    </toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let err =
        parse_vendor_project_with_roots(&src, VendorIde::Ads, None, std::slice::from_ref(&ext))
            .unwrap_err();
    assert!(
        err.contains("symlink"),
        "expected parse_vendor_project_with_roots to reject sym_dir/app.ld, got: {err}"
    );

    // Defense in depth: direct process_linker_script call must also reject sym_dir/app.ld
    let canon_ext = fs::canonicalize(&ext).unwrap();
    let assets = ResolvedAssets {
        prefix_dir: tmp.path().to_path_buf(),
        bsp_dir: tmp.path().join("bsp"),
        cmake_dir: tmp.path().join("cmake"),
        crates_dir: tmp.path().join("crates"),
    };
    let mut prepared = PreparedImport {
        project: ImportedProject {
            ide: VendorIde::Ads,
            project_name: "LdSymDirApp".to_string(),
            source_root: src.clone(),
            selected_config: "Debug".to_string(),
            available_configs: vec!["Debug".to_string()],
            detected_mcu: Some("TC377TP".to_string()),
            source_files: vec!["src/main.c".to_string()],
            include_paths: Vec::new(),
            macros: Vec::new(),
            raw_flags: Vec::new(),
            boolean_options: Vec::new(),
            c_options: ScopedOptions::default(),
            cxx_options: ScopedOptions::default(),
            asm_options: ScopedOptions::default(),
            linker_boolean_options: Vec::new(),
            workspace_sibling_includes: Vec::new(),
            resource_overrides: Vec::new(),
            raw_libraries: Vec::new(),
            library_search_paths: Vec::new(),
            raw_user_objs: Vec::new(),
            vendored_binaries: Vec::new(),
            link_libraries: Vec::new(),
            excluded_patterns: Vec::new(),
            linker_script: Some(LinkerScriptInfo {
                raw_reference: "sym_dir/app.ld".to_string(),
                source_path: Some(src.join("sym_dir/app.ld")),
                kind: LinkerScriptKind::GnuLd,
                copied_rel_path: None,
                translated_ld_rel_path: None,
                translation_command: None,
            }),
            linked_resources: Vec::new(),
            approved_external_roots: vec![canon_ext],
            external_includes: Vec::new(),
            linked_files_to_copy: Vec::new(),
            warnings: Vec::new(),
        },
        flags: FlagTranslationResult::default(),
        scoped_flags: ScopedCompileFlags::default(),
        file_overrides: Vec::new(),
        pragma_findings: Vec::new(),
        target: rustauto_targets::catalog::lookup_target("tricore-tc162-unknown-none-eabi")
            .unwrap(),
        cpu: "tc37x",
    };
    let mut written = Vec::new();
    let err2 =
        process_linker_script(&mut prepared, tmp.path(), &assets, true, &mut written).unwrap_err();
    assert!(
        err2.contains("symlink"),
        "expected process_linker_script to reject sym_dir/app.ld, got: {err2}"
    );
}

#[test]
fn rejects_linked_resource_shadowing_local_source_file() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "linked_shadow").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    let ext = ws.join("ext");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("linked/hal")).unwrap();
    fs::create_dir_all(ext.join("hal")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join("linked/hal/foo.c"),
        "int local_foo(void) { return 1; }\n",
    )
    .unwrap();
    fs::write(ext.join("hal/foo.c"), "int ext_foo(void) { return 2; }\n").unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>ShadowApp</name>
  <linkedResources>
    <link><name>hal</name><type>2</type><locationURI>PARENT-1-PROJECT_LOC/ext/hal</locationURI></link>
  </linkedResources>
</projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug">
    <sourceEntries><entry kind="sourcePath" name=""/></sourceEntries>
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let dest = tmp.path().join("dest_shadow");
    let cfg = CliConfig {
        project_dir: dest,
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![ext],
        dry_run: false,
    };
    let err = scaffold_project(&cfg).unwrap_err();
    assert!(
        err.contains("destination collision"),
        "expected destination collision when linked resource shadows local source file, got: {err}"
    );
}

#[test]
fn missing_linked_resource_does_not_disclose_canonical_host_path() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "missing_link").unwrap();
    let ws = tmp.path().join("ws");
    let src = ws.join("proj");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>MissingLinkApp</name>
  <linkedResources>
    <link><name>missing_drv</name><type>1</type><locationURI>PARENT-1-PROJECT_LOC/missing_sdk/drv.c</locationURI></link>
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
    <toolChain><option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/></toolChain>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let canon_ws = fs::canonicalize(&ws).unwrap();
    let canon_ws_str = canon_ws.display().to_string();
    let project = parse_vendor_project(&src, VendorIde::Ads, None).unwrap();
    assert_eq!(project.linked_resources.len(), 1);
    assert_eq!(
        project.linked_resources[0].status,
        LinkedResourceStatus::Missing("PARENT-1-PROJECT_LOC/missing_sdk/drv.c".to_string())
    );
    for w in &project.warnings {
        assert!(
            !w.message.contains(&canon_ws_str),
            "warning must not disclose canonical host path: {}",
            w.message
        );
    }

    let dest = tmp.path().join("dest_missing");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg).unwrap();
    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("Missing (`PARENT-1-PROJECT_LOC/missing_sdk/drv.c`)"),
        "{report}"
    );
    assert!(
        !report.contains(&canon_ws_str),
        "IMPORT_REPORT.md must not disclose canonical host path: {report}"
    );
}

#[test]
fn eclipse_imports_libs_user_objs_and_boolean_options_with_zero_silent_drops() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "libs_objs_bools").unwrap();
    let ws = tmp.path().join("vendor_ws");
    let src = ws.join("MotorApp");
    let ext_sdk = ws.join("VendorSdk");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("libs")).unwrap();
    fs::create_dir_all(src.join("objs")).unwrap();
    fs::create_dir_all(ext_sdk.join("libs")).unwrap();
    fs::create_dir_all(ext_sdk.join("objs")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(src.join("libs/libdsp_math.a"), b"!<arch>\n").unwrap();
    fs::write(src.join("objs/boot.o"), b"\x7fELF").unwrap();
    fs::write(ext_sdk.join("libs/libvendor_hal.a"), b"!<arch>\n").unwrap();
    fs::write(ext_sdk.join("objs/startup_ext.o"), b"\x7fELF").unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>MotorApp</name>
  <natures><nature>com.rt.hightec.nature</nature></natures>
</projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ht.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ht.debug">
          <folderInfo id="root" resourcePath="">
            <toolChain id="com.rt.hightec.toolchain">
              <option id="cpu" superClass="com.rt.hightec.cpu" value="TC377TP"/>
              <tool id="cc" superClass="cdt.managedbuild.tool.gnu.c.compiler" name="C Compiler">
                <option id="b1" superClass="cdt.managedbuild.option.gnu.c.compiler.option.warnings.allwarn" valueType="boolean" value="true"/>
                <option id="b2" superClass="cdt.managedbuild.option.gnu.c.compiler.option.optimization.functionsections" valueType="boolean" value="true"/>
                <option id="b3" superClass="com.tasking.tricore.no.double" valueType="boolean" value="true"/>
                <option id="b4" superClass="cdt.managedbuild.option.gnu.c.compiler.option.strict.aliasing" valueType="boolean" value="false"/>
                <option id="b5" superClass="com.vendor.custom.magic_toggle" valueType="boolean" value="true"/>
              </tool>
              <tool id="ld" superClass="cdt.managedbuild.tool.gnu.c.linker" name="Linker">
                <option id="lp" valueType="libPaths">
                  <listOptionValue value="${workspace_loc:/${ProjName}/libs}"/>
                  <listOptionValue value="${workspace_loc:/VendorSdk/libs}"/>
                </option>
                <option id="libs" valueType="libs">
                  <listOptionValue value="dsp_math"/>
                  <listOptionValue value="vendor_hal"/>
                  <listOptionValue value="ghost_lib"/>
                </option>
                <option id="objs" valueType="userObjs">
                  <listOptionValue value="${workspace_loc:/${ProjName}/objs/boot.o}"/>
                  <listOptionValue value="${workspace_loc:/VendorSdk/objs/startup_ext.o}"/>
                </option>
                <option id="gc" superClass="cdt.managedbuild.option.gnu.c.linker.option.gcsections" valueType="boolean" value="true"/>
                <option id="nostd" superClass="cdt.managedbuild.option.gnu.c.linker.option.nostdlibs" valueType="boolean" value="true"/>
              </tool>
            </toolChain>
          </folderInfo>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    let dest = tmp.path().join("migrated_libs");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: vec![ws.clone()],
        dry_run: false,
    };
    scaffold_project(&cfg).expect("import with libs, userObjs, and booleans should succeed");

    // Vendored libraries and object files exist under imported/libs/ and imported/objs/
    assert!(dest.join("imported/libs/libs/libdsp_math.a").is_file());
    assert!(
        dest.join("imported/libs/external/vendor_ws/VendorSdk/libs/libvendor_hal.a")
            .is_file()
    );
    assert!(dest.join("imported/objs/objs/boot.o").is_file());
    assert!(
        dest.join("imported/objs/external/vendor_ws/VendorSdk/objs/startup_ext.o")
            .is_file()
    );

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("target_link_libraries("), "{cmake}");
    assert!(
        cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/libs/libs/libdsp_math.a"),
        "{cmake}"
    );
    assert!(
        cmake.contains(
            "${CMAKE_CURRENT_SOURCE_DIR}/imported/libs/external/vendor_ws/VendorSdk/libs/libvendor_hal.a"
        ),
        "{cmake}"
    );
    assert!(
        cmake.contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/objs/objs/boot.o"),
        "{cmake}"
    );
    assert!(
        cmake.contains(
            "${CMAKE_CURRENT_SOURCE_DIR}/imported/objs/external/vendor_ws/VendorSdk/objs/startup_ext.o"
        ),
        "{cmake}"
    );
    assert!(cmake.contains("$<$<COMPILE_LANGUAGE:C>:-Wall>"), "{cmake}");
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:-ffunction-sections>"),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:-fsingle-precision-constant>"),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:-fno-strict-aliasing>"),
        "{cmake}"
    );
    assert!(cmake.contains("-Wl,--gc-sections"), "{cmake}");
    assert!(cmake.contains("-nostdlib"), "{cmake}");

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(
        report.contains("## Vendored Libraries & Object Files"),
        "{report}"
    );
    assert!(report.contains("libdsp_math.a"), "{report}");
    assert!(report.contains("libvendor_hal.a"), "{report}");
    assert!(report.contains("boot.o"), "{report}");
    assert!(report.contains("startup_ext.o"), "{report}");
    assert!(report.contains("[vendor-binary]"), "{report}");
    assert!(report.contains("ghost_lib"), "{report}");
    assert!(
        report.contains("com.vendor.custom.magic_toggle=true"),
        "{report}"
    );
    assert!(!src.join("CMakeLists.txt").exists());
}

#[test]
fn eclipse_scoped_c_cxx_asm_tools_and_folder_file_overrides_emit_cmake_rules() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "scoped_langs").unwrap();
    let src = tmp.path().join("MixedLangApp");
    fs::create_dir_all(src.join("src/drivers")).unwrap();
    fs::create_dir_all(src.join("inc/c_only")).unwrap();
    fs::create_dir_all(src.join("inc/cxx_only")).unwrap();
    fs::create_dir_all(src.join("inc/asm_only")).unwrap();
    fs::create_dir_all(src.join("inc/boot")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(src.join("src/startup.c"), "void _start(void) {}\n").unwrap();
    fs::write(src.join("src/drivers/can.c"), "void can_init(void) {}\n").unwrap();
    fs::write(
        src.join("src/dsp.cpp"),
        "extern \"C\" int dsp_run() { return 1; }\n",
    )
    .unwrap();
    fs::write(
        src.join("src/trap.S"),
        ".global trap_vec\ntrap_vec:\n  nop\n",
    )
    .unwrap();

    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>MixedLangApp</name>
  <natures><nature>com.infineon.aurix.buildsystem.aurixnature</nature></natures>
</projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <folderInfo id="root" resourcePath="">
            <toolChain id="com.infineon.aurix.toolchain">
              <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
              <tool id="c.tool" superClass="com.tasking.tricore.c.compiler" name="C Compiler">
                <option id="c_inc" valueType="includePath"><listOptionValue value="inc/c_only"/></option>
                <option id="c_def" valueType="definedSymbols"><listOptionValue value="C_MODE=1"/></option>
                <option id="c_flags" superClass="com.tasking.tricore.otherFlags" value="--iso=99"/>
              </tool>
              <tool id="cxx.tool" superClass="com.tasking.tricore.cpp.compiler" name="C++ Compiler">
                <option id="cxx_inc" valueType="includePath"><listOptionValue value="inc/cxx_only"/></option>
                <option id="cxx_def" valueType="definedSymbols"><listOptionValue value="CXX_MODE=1"/></option>
                <option id="cxx_noexc" superClass="cpp.compiler.no.exceptions" valueType="boolean" value="true"/>
                <option id="cxx_nortti" superClass="cpp.compiler.no.rtti" valueType="boolean" value="true"/>
              </tool>
              <tool id="asm.tool" superClass="com.tasking.tricore.assembler" name="Assembler">
                <option id="asm_inc" valueType="includePath"><listOptionValue value="inc/asm_only"/></option>
                <option id="asm_def" valueType="definedSymbols"><listOptionValue value="ASM_MODE=1"/></option>
                <option id="asm_flags" superClass="com.tasking.tricore.otherFlags" value="-Wa,-g"/>
              </tool>
            </toolChain>
          </folderInfo>
          <folderInfo id="drv_folder" resourcePath="src/drivers">
            <toolChain id="drv_tc">
              <tool id="drv_c" superClass="com.tasking.tricore.c.compiler" name="C Compiler">
                <option id="drv_def" valueType="definedSymbols"><listOptionValue value="DRIVER_LAYER=1"/></option>
                <option id="drv_opt" superClass="com.tasking.tricore.optimization.level" value="com.tasking.tricore.optimization.level.size"/>
              </tool>
            </toolChain>
          </folderInfo>
          <fileInfo id="startup_file" resourcePath="src/startup.c">
            <tool id="startup_c" superClass="com.tasking.tricore.c.compiler" name="C Compiler">
              <option id="st_inc" valueType="includePath"><listOptionValue value="inc/boot"/></option>
              <option id="st_def" valueType="definedSymbols"><listOptionValue value="STARTUP_INIT=1"/></option>
              <option id="st_opt" superClass="com.tasking.tricore.optimization.level" value="com.tasking.tricore.optimization.level.none"/>
            </tool>
          </fileInfo>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    let dest1 = tmp.path().join("migrated_scoped_1");
    let dest2 = tmp.path().join("migrated_scoped_2");
    for dest in [&dest1, &dest2] {
        let cfg = CliConfig {
            project_dir: dest.clone(),
            package_name: Some("mixed_app".to_string()),
            target: None,
            template: TemplateKind::CmakeCpp,
            board: None,
            cpu: None,
            cores: None,
            prefix: None,
            allow_missing_prefix: true,
            rustup_toolchain: Some("rustauto-test".to_string()),
            debuggers: DebuggerSelection::all(),
            vendor_crates: false,
            force: false,
            from_ide: Some(src.clone()),
            ide: VendorIde::Ads,
            config: None,
            allow_external_roots: Vec::new(),
            dry_run: false,
        };
        scaffold_project(&cfg).expect("scoped import should succeed");
    }

    let cmake1 = fs::read_to_string(dest1.join("CMakeLists.txt")).unwrap();
    let cmake2 = fs::read_to_string(dest2.join("CMakeLists.txt")).unwrap();
    assert_eq!(cmake1, cmake2, "CMakeLists.txt must be deterministic");

    assert!(cmake1.contains("LANGUAGES C CXX ASM"), "{cmake1}");
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:C>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/c_only>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains(
            "$<$<COMPILE_LANGUAGE:CXX>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/cxx_only>"
        ),
        "{cmake1}"
    );
    assert!(
        cmake1.contains(
            "$<$<COMPILE_LANGUAGE:ASM>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/asm_only>"
        ),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:C>:C_MODE=1>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:CXX>:CXX_MODE=1>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:ASM>:ASM_MODE=1>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:C>:-std=c99>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:CXX>:-fno-exceptions>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:CXX>:-fno-rtti>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("$<$<COMPILE_LANGUAGE:ASM>:-Wa,-g>"),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("set_source_files_properties(\"imported/src/startup.c\" PROPERTIES"),
        "{cmake1}"
    );
    assert!(cmake1.contains("COMPILE_OPTIONS \"-O0\""), "{cmake1}");
    assert!(
        cmake1.contains("COMPILE_DEFINITIONS \"STARTUP_INIT=1\""),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("INCLUDE_DIRECTORIES \"${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/boot\""),
        "{cmake1}"
    );
    assert!(
        cmake1.contains("set_source_files_properties(\"imported/src/drivers/can.c\" PROPERTIES"),
        "{cmake1}"
    );
    assert!(cmake1.contains("COMPILE_OPTIONS \"-Os\""), "{cmake1}");
    assert!(
        cmake1.contains("COMPILE_DEFINITIONS \"DRIVER_LAYER=1\""),
        "{cmake1}"
    );

    let report1 = fs::read_to_string(dest1.join("IMPORT_REPORT.md")).unwrap();
    let report2 = fs::read_to_string(dest2.join("IMPORT_REPORT.md")).unwrap();
    assert_eq!(report1, report2, "IMPORT_REPORT.md must be deterministic");
    assert!(
        report1.contains("## Per-File Scoped Overrides"),
        "{report1}"
    );
    assert!(report1.contains("imported/src/startup.c"), "{report1}");
    assert!(report1.contains("imported/src/drivers/can.c"), "{report1}");
}

#[test]
fn eclipse_workspace_loc_sibling_include_vendors_when_approved_and_warns_when_unapproved() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ws_sibling").unwrap();
    let ws = tmp.path().join("eclipse_ws");
    let src = ws.join("MyApp");
    let shared_inc = ws.join("SharedDrivers/inc");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&shared_inc).unwrap();

    fs::write(shared_inc.join("shared_drv.h"), "#define SHARED_DRV 42\n").unwrap();
    fs::write(
        src.join("src/main.c"),
        "#include \"shared_drv.h\"\nint main(void) { return SHARED_DRV; }\n",
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>MyApp</name></projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <toolChain id="com.infineon.aurix.toolchain">
            <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
            <tool id="cc">
              <option id="inc" valueType="includePath">
                <listOptionValue value="&quot;${workspace_loc:/SharedDrivers/inc}&quot;"/>
              </option>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    // 1. Unapproved: warns and does NOT fabricate imported/SharedDrivers/inc
    let dest_unapproved = tmp.path().join("dest_unapproved");
    let cfg_unapproved = CliConfig {
        project_dir: dest_unapproved.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary_unapproved = scaffold_project(&cfg_unapproved).unwrap();
    assert!(
        summary_unapproved
            .warnings
            .iter()
            .any(|w| w.contains("workspace-include") && w.contains("--allow-external-root")),
        "expected workspace-include warning, got: {:?}",
        summary_unapproved.warnings
    );
    let cmake_unapproved = fs::read_to_string(dest_unapproved.join("CMakeLists.txt")).unwrap();
    assert!(
        !cmake_unapproved.contains("imported/SharedDrivers/inc"),
        "must not fabricate local path: {cmake_unapproved}"
    );
    assert!(!dest_unapproved.join("imported/SharedDrivers").exists());

    // 2. Approved: vendors SharedDrivers/inc headers into imported/external/...
    let dest_approved = tmp.path().join("dest_approved");
    let cfg_approved = CliConfig {
        project_dir: dest_approved.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: vec![ws],
        dry_run: false,
    };
    scaffold_project(&cfg_approved).unwrap();
    assert!(
        dest_approved
            .join("imported/external/eclipse_ws/SharedDrivers/inc/shared_drv.h")
            .is_file()
    );
    let cmake_approved = fs::read_to_string(dest_approved.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake_approved
            .contains("${CMAKE_CURRENT_SOURCE_DIR}/imported/external/eclipse_ws/SharedDrivers/inc"),
        "{cmake_approved}"
    );
}

#[test]
fn mcu_mapper_and_eclipse_detect_production_tc2xx_tc3xx_tc4xx_and_reject_ambiguous() {
    // Exact catalog entries: no fallback note
    for (raw, expected_triple, expected_cpu) in [
        ("TC275TP", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC377TP", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC397XP", "tricore-tc162-unknown-none-eabi", "tc39x"),
        ("TC499XE", "tricore-tc18-unknown-none-eabi", "tc49x"),
        ("TC4D9XP", "tricore-tc18-unknown-none-eabi", "tc4dx"),
    ] {
        let res = mcu::map_mcu_to_target(raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert_eq!(res.target.triple, expected_triple, "raw={raw}");
        assert_eq!(res.cpu, expected_cpu, "raw={raw}");
        assert!(res.fallback_note.is_none(), "raw={raw} should not fallback");
    }

    // Production TC2xx / TC3xx / TC4xx derivatives: map to core profile with fallback note
    for (raw, expected_triple, expected_cpu) in [
        ("TC234LP", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC23x", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC265D", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC26x", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC297TP", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC29x", "tricore-tc162-unknown-none-eabi", "tc27x"),
        ("TC334LP", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC33x", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC367DP", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC36x", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC387QP", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC38x", "tricore-tc162-unknown-none-eabi", "tc37x"),
        ("TC46x", "tricore-tc18-unknown-none-eabi", "tc49x"),
    ] {
        let res = mcu::map_mcu_to_target(raw).unwrap_or_else(|e| panic!("{raw}: {e}"));
        assert_eq!(res.target.triple, expected_triple, "raw={raw}");
        assert_eq!(res.cpu, expected_cpu, "raw={raw}");
        assert!(
            res.fallback_note.is_some(),
            "raw={raw} should record fallback"
        );
    }

    // Ambiguous family strings must remain errors
    for ambig in ["TC2XX", "TC3XX", "TC4XX", "tc2xx", "tc3xx", "tc4xx"] {
        let err = mcu::map_mcu_to_target(ambig).unwrap_err();
        assert!(err.contains("ambiguous"), "ambig={ambig}: {err}");
    }

    // End-to-end Eclipse import for TC387QP logs mcu-fallback in IMPORT_REPORT.md
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "tc38x").unwrap();
    let src = tmp.path().join("tc38x_proj");
    let dest = tmp.path().join("tc38x_migrated");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug_TC387QP" id="ads.tc387">
    <toolChain id="com.infineon.aurix.toolchain"/>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).expect("TC387QP project should auto-detect");
    assert_eq!(summary.target_triple, "tricore-tc162-unknown-none-eabi");
    assert_eq!(summary.cpu, "tc37x");
    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(report.contains("[mcu-fallback]"), "{report}");
    assert!(report.contains("TC387QP"), "{report}");
}

#[cfg(unix)]
#[test]
fn eclipse_rejects_symlinks_in_libs_user_objs_and_workspace_sibling_includes() {
    use std::os::unix::fs::symlink;

    // 1. Symlinked static library
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sym_lib").unwrap();
        let src = tmp.path().join("SymLibApp");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::create_dir_all(src.join("libs")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(outside.join("real.a"), b"!<arch>\n").unwrap();
        symlink(outside.join("real.a"), src.join("libs/libevil.a")).unwrap();

        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
        <tool id="ld" superClass="com.tasking.tricore.linker">
          <option id="lp" valueType="libPaths"><listOptionValue value="libs"/></option>
          <option id="l" valueType="libs"><listOptionValue value="evil"/></option>
        </tool>
      </toolChain>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let err = parse_vendor_project_with_roots(
            &src,
            VendorIde::Ads,
            None,
            std::slice::from_ref(&outside),
        )
        .unwrap_err();
        assert!(
            err.contains("symlink"),
            "expected symlink rejection, got: {err}"
        );
    }

    // 2. Symlinked user object file
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sym_obj").unwrap();
        let src = tmp.path().join("SymObjApp");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::create_dir_all(src.join("objs")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(outside.join("real.o"), b"\x7fELF").unwrap();
        symlink(outside.join("real.o"), src.join("objs/evil.o")).unwrap();

        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
        <tool id="ld" superClass="com.tasking.tricore.linker">
          <option id="uo" valueType="userObjs"><listOptionValue value="objs/evil.o"/></option>
        </tool>
      </toolChain>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let err = parse_vendor_project_with_roots(
            &src,
            VendorIde::Ads,
            None,
            std::slice::from_ref(&outside),
        )
        .unwrap_err();
        assert!(
            err.contains("symlink"),
            "expected symlink rejection, got: {err}"
        );
    }

    // 3. Symlinked ${workspace_loc:/OtherProject/inc} sibling include
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "sym_ws").unwrap();
        let ws = tmp.path().join("ws");
        let src = ws.join("AppProj");
        let sibling = ws.join("OtherProj");
        let outside = tmp.path().join("outside_inc");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(outside.join("secret.h"), "#define SECRET 1\n").unwrap();
        symlink(&outside, sibling.join("inc")).unwrap();

        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
        <tool id="cc" superClass="com.tasking.tricore.c.compiler">
          <option id="inc" valueType="includePath">
            <listOptionValue value="${workspace_loc:/OtherProj/inc}"/>
          </option>
        </tool>
      </toolChain>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let err = parse_vendor_project_with_roots(
            &src,
            VendorIde::Ads,
            None,
            std::slice::from_ref(&sibling),
        )
        .unwrap_err();
        assert!(
            err.contains("symlink"),
            "expected symlink rejection, got: {err}"
        );
    }
}

#[test]
fn rejects_unsafe_wa_assembler_passthrough_flags_and_allows_safe_subset() {
    let raw = vec![
        "-Wa,-g".to_string(),
        "-Wa,-gdwarf-4,--noexecstack".to_string(),
        "-Wa,--fatal-warnings".to_string(),
        "-Wa,-o,/tmp/pwn.o".to_string(),
        "-Wa,-g,-o,evil.o".to_string(),
        "-Wa,-a=/tmp/listing.lst".to_string(),
        "-Wa,-alh=/tmp/listing.lst".to_string(),
        "-Wa,@/etc/passwd".to_string(),
        "-Wa,-g,@rsp.txt".to_string(),
        "-Wa,".to_string(),
        "-Wa,-g,".to_string(),
    ];
    let res = flags::translate_vendor_flags(VendorIde::HighTec, &raw);

    assert!(res.compile_flags.contains(&"-Wa,-g".to_string()));
    assert!(
        res.compile_flags
            .contains(&"-Wa,-gdwarf-4,--noexecstack".to_string())
    );
    assert!(
        res.compile_flags
            .contains(&"-Wa,--fatal-warnings".to_string())
    );

    for bad in [
        "-Wa,-o,/tmp/pwn.o",
        "-Wa,-g,-o,evil.o",
        "-Wa,-a=/tmp/listing.lst",
        "-Wa,-alh=/tmp/listing.lst",
        "-Wa,@/etc/passwd",
        "-Wa,-g,@rsp.txt",
        "-Wa,",
        "-Wa,-g,",
    ] {
        assert!(
            !res.compile_flags.iter().any(|f| f == bad),
            "unsafe -Wa, flag must not be forwarded: {bad}"
        );
        assert!(
            res.unmapped.iter().any(|u| u.vendor_flag == bad),
            "unsafe -Wa, flag must be recorded as unmapped: {bad}"
        );
    }
}

#[test]
fn neutralizes_cmake_genex_injection_and_angle_bracket_breakout() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "cmake_genex_sec").unwrap();
    let assets = ResolvedAssets {
        prefix_dir: tmp.path().to_path_buf(),
        bsp_dir: tmp.path().join("bsp"),
        cmake_dir: tmp.path().join("cmake"),
        crates_dir: tmp.path().join("crates"),
    };
    let target =
        rustauto_targets::catalog::lookup_target("tricore-tc162-unknown-none-eabi").unwrap();
    let overrides = vec![FileCompileOverride {
        file_rel_path: "src/main.c".to_string(),
        include_paths: vec!["inc/$<1:evil>".to_string()],
        macros: vec!["OV=$<1:INJECTED>>".to_string()],
        compile_flags: vec!["-DFLAG=$<1:BAD>".to_string()],
    }];

    let rendered =
        crate::templates::render_imported_cmake_lists(&crate::templates::ImportedCmakeParams {
            project_name: "genex_sec",
            target,
            cpu: "tc37x",
            board: BoardMode::Qemu,
            assets: &assets,
            source_files: &["src/main.c".to_string(), "src/app.cpp".to_string()],
            include_paths: &["inc/$<1:COMMON_INC>".to_string()],
            c_include_paths: &["inc/c>break/$<1:C_INC>".to_string()],
            cxx_include_paths: &[],
            asm_include_paths: &[],
            macros: &["COMMON=$<1:EVALUATED>".to_string()],
            c_macros: &["C_BREAK=1> $<1:LEAKED>".to_string()],
            cxx_macros: &["CXX_ONLY=1> $<1:LEAKED>".to_string()],
            asm_macros: &[],
            compile_flags: &["-DOPT=$<1:OPT_EVIL>".to_string()],
            c_compile_flags: &["-DCFLAG=a>b$<1:C_EVIL>".to_string()],
            cxx_compile_flags: &[],
            asm_compile_flags: &[],
            file_overrides: &overrides,
            link_flags: &["-Wl,--defsym=X=$<1:LINK_EVIL>".to_string()],
            link_libraries: &["imported/libs/$<1:lib>.a".to_string()],
            linker_script_rel: Some("linker/$<1:bad>.ld"),
            source_ide_label: "ADS",
        });

    // `\$<` evaluates live in CMake; it must never appear in rendered output.
    assert!(
        !rendered.contains("\\$<"),
        "rendered CMakeLists.txt must not emit live \\$< genex:\n{rendered}"
    );
    // `$<` must be neutralized with `$<1:\$><` and `>` with `$<ANGLE-R>`.
    assert!(
        rendered.contains("COMMON=$<1:\\$><1:EVALUATED$<ANGLE-R>"),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\"$<$<COMPILE_LANGUAGE:C>:C_BREAK=1$<ANGLE-R> $<1:\\$><1:LEAKED$<ANGLE-R>>\""
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\"$<$<COMPILE_LANGUAGE:CXX>:CXX_ONLY=1$<ANGLE-R> $<1:\\$><1:LEAKED$<ANGLE-R>>\""
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\"$<$<COMPILE_LANGUAGE:C>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/c$<ANGLE-R>break/$<1:\\$><1:C_INC$<ANGLE-R>>\""
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "\"$<$<COMPILE_LANGUAGE:C>:-DCFLAG=a$<ANGLE-R>b$<1:\\$><1:C_EVIL$<ANGLE-R>>\""
        ),
        "{rendered}"
    );
    assert!(
        rendered.contains("COMPILE_DEFINITIONS \"OV=$<1:\\$><1:INJECTED$<ANGLE-R>$<ANGLE-R>\""),
        "{rendered}"
    );
    assert!(
        rendered.contains("COMPILE_OPTIONS \"-DFLAG=$<1:\\$><1:BAD$<ANGLE-R>\""),
        "{rendered}"
    );
    assert!(
        rendered.contains(
            "INCLUDE_DIRECTORIES \"${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/$<1:\\$><1:evil$<ANGLE-R>\""
        ),
        "{rendered}"
    );
}

#[test]
fn eclipse_normalizes_exact_project_name_folder_info_and_validates_boolean_control_chars() {
    // 1. `<folderInfo resourcePath="/MyExactProj">` maps to root when no MyExactProj/ subdir exists.
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "exact_proj_root").unwrap();
        let src = tmp.path().join("MyExactProj");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(
            src.join(".project"),
            "<projectDescription><name>MyExactProj</name></projectDescription>",
        )
        .unwrap();
        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="/MyExactProj">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
        <tool id="cc" superClass="com.tasking.tricore.c.compiler">
          <option id="defs" valueType="definedSymbols">
            <listOptionValue value="ROOT_FROM_EXACT_NAME=1"/>
          </option>
        </tool>
      </toolChain>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let project = parse_vendor_project(&src, VendorIde::Ads, None).unwrap();
        assert!(
            project.resource_overrides.is_empty(),
            "exact project_name folderInfo must be treated as root, not override: {:?}",
            project.resource_overrides
        );
        assert!(
            project
                .c_options
                .macros
                .contains(&"ROOT_FROM_EXACT_NAME=1".to_string()),
            "root macro missing: {:?}",
            project.c_options.macros
        );
    }

    // 2. Unsafe traversal in resourcePath is rejected cleanly.
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "bad_res_path").unwrap();
        let src = tmp.path().join("TravProj");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      </toolChain>
    </folderInfo>
    <folderInfo id="evil" resourcePath="../../outside">
      <tool id="cc" superClass="com.tasking.tricore.c.compiler">
        <option id="defs" valueType="definedSymbols">
          <listOptionValue value="EVIL=1"/>
        </option>
      </tool>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let err = parse_vendor_project(&src, VendorIde::Ads, None).unwrap_err();
        assert!(
            err.contains("unsafe path") || err.contains("traversal"),
            "expected traversal error, got: {err}"
        );
    }

    // 3. Control characters in boolean_options (project-level and override-level) are rejected.
    for (xml_snippet, label) in [
        (
            r#"<option id="bool_ctrl" superClass="com.tasking.&#27;evil" valueType="boolean" value="true"/>"#,
            "project-level boolean superClass",
        ),
        (
            r#"<option id="bool&#27;id" superClass="com.tasking.opt" valueType="boolean" value="true"/>"#,
            "project-level boolean id",
        ),
        (
            r#"<option id="bool_name" superClass="com.tasking.opt" name="Bad&#10;Name" valueType="boolean" value="true"/>"#,
            "project-level boolean name",
        ),
    ] {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "bool_ctrl").unwrap();
        let src = tmp.path().join("BoolCtrlProj");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(
            src.join(".cproject"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
        <tool id="cc" superClass="com.tasking.tricore.c.compiler">
          {xml_snippet}
        </tool>
      </toolChain>
    </folderInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#
            ),
        )
        .unwrap();

        let err = parse_vendor_project(&src, VendorIde::Ads, None).unwrap_err();
        assert!(
            err.contains("control character"),
            "{label}: expected control-character rejection, got: {err}"
        );
    }

    // Override-level boolean option control char rejection
    {
        let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ov_bool_ctrl").unwrap();
        let src = tmp.path().join("OvBoolCtrlProj");
        fs::create_dir_all(src.join("src")).unwrap();
        fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
        fs::write(
            src.join(".cproject"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject><storageModule><cconfiguration><storageModule>
  <configuration name="Debug" id="ads.debug">
    <folderInfo id="root" resourcePath="">
      <toolChain id="com.infineon.aurix.toolchain">
        <option id="cpu" superClass="com.tasking.tricore.cpu" value="TC377TP"/>
      </toolChain>
    </folderInfo>
    <fileInfo id="fi" resourcePath="src/main.c">
      <tool id="cc" superClass="com.tasking.tricore.c.compiler">
        <option id="b" superClass="com.tasking.&#27;ov" valueType="boolean" value="true"/>
      </tool>
    </fileInfo>
  </configuration>
</storageModule></cconfiguration></storageModule></cproject>"#,
        )
        .unwrap();

        let err = parse_vendor_project(&src, VendorIde::Ads, None).unwrap_err();
        assert!(
            err.contains("control character"),
            "override boolean option: expected control-character rejection, got: {err}"
        );
    }
}

#[test]
fn flag_translator_validates_linker_map_and_prefix_flags() {
    let valid = flags::translate_vendor_flags(
        VendorIde::HighTec,
        &svec(&[
            "-O2",
            "-std=c11",
            "-std=gnu++17",
            "-Wno-unused-parameter",
            "-Wno-c++11-extensions",
            "-Wl,-Map=app.map",
            "-Wl,--Map=firmware.map",
            "-Map=output/app.map",
            "-Wl,-Map=./nested/app.map",
        ]),
    );
    assert!(
        valid.unmapped.is_empty(),
        "unexpected unmapped: {:?}",
        valid.unmapped
    );
    assert!(valid.compile_flags.contains(&"-O2".to_string()));
    assert!(valid.compile_flags.contains(&"-std=c11".to_string()));
    assert!(valid.compile_flags.contains(&"-std=gnu++17".to_string()));
    assert!(
        valid
            .compile_flags
            .contains(&"-Wno-unused-parameter".to_string())
    );
    assert!(
        valid
            .compile_flags
            .contains(&"-Wno-c++11-extensions".to_string())
    );
    assert!(valid.link_flags.contains(&"-Wl,-Map=app.map".to_string()));
    assert!(
        valid
            .link_flags
            .contains(&"-Wl,--Map=firmware.map".to_string())
    );
    assert!(
        valid
            .link_flags
            .contains(&"-Wl,-Map=output/app.map".to_string())
    );
    assert!(
        valid
            .link_flags
            .contains(&"-Wl,-Map=nested/app.map".to_string())
    );

    let rejected_flags = [
        "-Wl,-Map=out.map,--version",
        "-Wl,-Map=out.map,",
        "-Wl,-Map=out.map,,--gc-sections",
        "-Map=../../canary.map,--version",
        "-Map=../escape.map",
        "-Wl,--Map=/tmp/out.map",
        "-Map=@resp.txt",
        "-Map=",
        "-Wl,-Map=",
        "-Wl,--Map=",
        "-Map=C:\\out.map",
        "-Map=C:/out.map",
        "-Wl,-Map=-evil.map",
        "-Wl,-Map=./-evil.map",
        "-Wl,-Map=out//app.map",
        "-Wl,-Map=out/",
        "-Wl,-Map=.",
        "-Wl,-Map=out/.",
        "-Wl,-Map=out\x00.map",
        "\"-Wl,-Map=out map.map\"",
        "-std=",
        "-Wno-",
        "-std=c99,--version",
        "-std=c99;id",
        "-Wno-unused=bad",
        "-Wno-unused$(id)",
    ];
    let invalid = flags::translate_vendor_flags(VendorIde::HighTec, &svec(&rejected_flags));
    assert!(
        invalid.compile_flags.is_empty(),
        "unexpected compile flags: {:?}",
        invalid.compile_flags
    );
    assert!(
        invalid.link_flags.is_empty(),
        "unexpected link flags: {:?}",
        invalid.link_flags
    );
    assert_eq!(invalid.unmapped.len(), rejected_flags.len());
    for entry in &invalid.unmapped {
        assert!(
            entry.remediation.contains("Rejected"),
            "expected rejection remediation for '{}', got: {}",
            entry.vendor_flag,
            entry.remediation
        );
    }
}

#[test]
fn hightec_import_omits_unsafe_map_and_prefix_flags_from_cmake() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "map_guard").unwrap();
    let src = tmp.path().join("vendor_proj");
    let dest = tmp.path().join("out_proj");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>MapGuardApp</name><natures><nature>com.rt.hightec.nature</nature></natures></projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ht.release">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Release" id="ht.release">
          <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
          <toolChain id="com.rt.hightec.toolchain">
            <option id="cpu" superClass="com.rt.hightec.cpu" value="TC397XP"/>
            <tool id="cc">
              <option id="flags" superClass="com.rt.hightec.otherFlags" value="-O2 -std=c11 -std=c11,--bad -Wno-unused-parameter -Wno-bad;flag -Wl,-Map=app.map -Wl,-Map=out.map,--version -Map=../../canary.map,--version -Wl,--Map=/tmp/out.map -Map=@resp.txt"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: None,
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::HighTec,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg).expect("HighTec import should succeed while skipping unsafe flags");

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("\"-O2\""), "{cmake}");
    assert!(cmake.contains("\"-std=c11\""), "{cmake}");
    assert!(cmake.contains("\"-Wno-unused-parameter\""), "{cmake}");
    assert!(cmake.contains("\"-Wl,-Map=app.map\""), "{cmake}");
    assert!(!cmake.contains("out.map,--version"), "{cmake}");
    assert!(!cmake.contains("canary.map"), "{cmake}");
    assert!(!cmake.contains("/tmp/out.map"), "{cmake}");
    assert!(!cmake.contains("@resp.txt"), "{cmake}");
    assert!(!cmake.contains("-std=c11,--bad"), "{cmake}");
    assert!(!cmake.contains("-Wno-bad"), "{cmake}");

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(report.contains("-Wl,-Map=out.map,--version"), "{report}");
    assert!(
        report.contains("-Map=../../canary.map,--version"),
        "{report}"
    );
    assert!(report.contains("-Wl,--Map=/tmp/out.map"), "{report}");
    assert!(report.contains("-Map=@resp.txt"), "{report}");
    assert!(report.contains("-std=c11,--bad"), "{report}");
    assert!(report.contains("-Wno-bad;flag"), "{report}");
}

#[test]
fn from_ide_rejects_std_targets_before_writing_files() {
    let tmp = PrivateTempDir::new_with_suffix("ide_import_test", "std_guard").unwrap();
    let prefix = repo_root();
    let src_dir = tmp.path().join("vendor_src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src_dir.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>VendorApp</name>
</projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        src_dir.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="cfg.debug">
      <storageModule moduleId="cdtBuildSystem" version="4.0.0">
        <configuration name="Debug">
          <folderInfo>
            <toolChain name="AURIX GCC Toolchain">
              <option id="mcu" name="Target CPU" value="TC377TP" valueType="string"/>
            </toolChain>
          </folderInfo>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    // Direct unit check on resolve_imported_target_and_cpu (with and without explicit --cpu)
    let err_no_cpu = mcu::resolve_imported_target_and_cpu(
        Some("TC377TP"),
        Some("tricore-tc162-unknown-rustauto-eabi"),
        None,
    )
    .unwrap_err();
    assert!(
        err_no_cpu.contains("requires a no_std target (*-unknown-none-*)"),
        "{err_no_cpu}"
    );
    assert!(
        err_no_cpu.contains("tricore-tc162-unknown-none-eabi"),
        "{err_no_cpu}"
    );

    let err_with_cpu = mcu::resolve_imported_target_and_cpu(
        Some("TC377TP"),
        Some("tricore-tc162-unknown-rustauto-eabi"),
        Some("tc37x"),
    )
    .unwrap_err();
    assert!(
        err_with_cpu.contains("requires a no_std target (*-unknown-none-*)"),
        "{err_with_cpu}"
    );

    // End-to-end scaffold_project must reject before creating destination directory
    let dest = tmp.path().join("imported-std-bad");
    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: Some("imported-std-bad".to_string()),
        target: Some("tricore-tc162-unknown-rustauto-eabi".to_string()),
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src_dir),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let err = scaffold_project(&cfg).unwrap_err();
    assert!(
        err.contains("requires a no_std target (*-unknown-none-*)"),
        "{err}"
    );
    assert!(
        !dest.exists(),
        "must not write files when --from-ide rejects a std target"
    );
}

#[test]
fn from_ide_propagates_board_preserves_vendor_ld_and_aligns_cmake_3_21() {
    let tmp = PrivateTempDir::new_with_suffix("ide_import_test", "board_and_ld").unwrap();
    let prefix = repo_root();

    // Case A: Vendor project WITHOUT a linker script -> rustauto_configure_board(<app>.elf)
    let no_ld_src = tmp.path().join("vendor_no_ld");
    fs::create_dir_all(&no_ld_src).unwrap();
    fs::write(no_ld_src.join("main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        no_ld_src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>NoLdApp</name></projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        no_ld_src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="cfg.debug">
      <storageModule moduleId="cdtBuildSystem" version="4.0.0">
        <configuration name="Debug">
          <folderInfo>
            <toolChain name="HighTec TriCore GCC">
              <option id="mcu" name="Target CPU" value="TC377TP" valueType="string"/>
            </toolChain>
          </folderInfo>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    let no_ld_dest = tmp.path().join("out_no_ld");
    let no_ld_cfg = CliConfig {
        project_dir: no_ld_dest.clone(),
        package_name: Some("no-ld-app".to_string()),
        target: None,
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix.clone()),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(no_ld_src),
        ide: VendorIde::HighTec,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&no_ld_cfg).unwrap();

    let no_ld_cmake = fs::read_to_string(no_ld_dest.join("CMakeLists.txt")).unwrap();
    let no_ld_presets = fs::read_to_string(no_ld_dest.join("CMakePresets.json")).unwrap();
    assert!(no_ld_cmake.contains("cmake_minimum_required(VERSION 3.21)"));
    assert!(no_ld_cmake.contains("-DRUSTAUTO_BOARD=silicon"));
    assert!(no_ld_cmake.contains("rustauto_configure_board(no-ld-app.elf)"));
    assert!(!no_ld_cmake.contains("SKIP_LINKER_SCRIPT"));
    assert!(!no_ld_cmake.contains("SKIP_STARTUP"));
    assert!(!no_ld_cmake.contains("SKIP_BOOT_HEADER"));
    assert!(no_ld_presets.contains("\"version\": 3,"));
    assert!(no_ld_presets.contains("\"minor\": 21,"));
    assert!(no_ld_presets.contains("\"RUSTAUTO_BOARD\": \"silicon\","));

    // Case B: Vendor project WITH a GNU .ld linker script -> skip BSP linker/startup/boot header
    let with_ld_src = tmp.path().join("vendor_with_ld");
    fs::create_dir_all(&with_ld_src).unwrap();
    fs::write(with_ld_src.join("main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        with_ld_src.join("vendor.ld"),
        "MEMORY { PFLASH (rx) : ORIGIN = 0x80000000, LENGTH = 1M }\n",
    )
    .unwrap();
    fs::write(
        with_ld_src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription><name>WithLdApp</name></projectDescription>
"#,
    )
    .unwrap();
    fs::write(
        with_ld_src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="cfg.debug">
      <storageModule moduleId="cdtBuildSystem" version="4.0.0">
        <configuration name="Debug">
          <folderInfo>
            <toolChain name="HighTec TriCore GCC">
              <option id="mcu" name="Target CPU" value="TC377TP" valueType="string"/>
              <tool id="cc">
                <option id="flags" superClass="com.rt.hightec.otherFlags" value="-T vendor.ld"/>
              </tool>
            </toolChain>
          </folderInfo>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>
"#,
    )
    .unwrap();

    let with_ld_dest = tmp.path().join("out_with_ld");
    let with_ld_cfg = CliConfig {
        project_dir: with_ld_dest.clone(),
        package_name: Some("with-ld-app".to_string()),
        target: None,
        template: TemplateKind::CmakeCpp,
        board: Some(BoardMode::Silicon),
        cpu: None,
        cores: None,
        prefix: Some(prefix),
        allow_missing_prefix: false,
        rustup_toolchain: Some("rustauto".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(with_ld_src),
        ide: VendorIde::HighTec,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&with_ld_cfg).unwrap();

    let with_ld_cmake = fs::read_to_string(with_ld_dest.join("CMakeLists.txt")).unwrap();
    let with_ld_presets = fs::read_to_string(with_ld_dest.join("CMakePresets.json")).unwrap();
    assert!(with_ld_cmake.contains("cmake_minimum_required(VERSION 3.21)"));
    assert!(with_ld_cmake.contains("-DRUSTAUTO_BOARD=silicon"));
    assert!(with_ld_cmake.contains("-T${CMAKE_CURRENT_SOURCE_DIR}/linker/vendor.ld"));
    assert!(with_ld_cmake.contains(
        "rustauto_configure_board(with-ld-app.elf SKIP_LINKER_SCRIPT SKIP_STARTUP SKIP_BOOT_HEADER)"
    ));
    assert!(with_ld_presets.contains("\"version\": 3,"));
    assert!(with_ld_presets.contains("\"minor\": 21,"));
    assert!(with_ld_presets.contains("\"RUSTAUTO_BOARD\": \"silicon\","));
}

#[test]
fn imports_ads_project_with_bundled_derivative_lsl_include_and_records_search_flags() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ads_bundled_lsl").unwrap();
    let src = tmp.path().join("ads_bundled_src");
    let dest = tmp.path().join("ads-bundled-migrated");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("ld")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join("ld/app.lsl"),
        r#"include "tc3xx.lsl";
entry "_start";
section_layout :vtc:linear {
    group .text (ordered, run_addr=mem:pflash0, align=4) {
        select ".text*";
    }
    group .bss (ordered, run_addr=mem:dspr0, align=4) {
        select ".bss*";
    }
}
"#,
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>AdsBundledLsl</name>
  <natures>
    <nature>com.infineon.aurix.buildsystem.aurixnature</nature>
  </natures>
</projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
          <toolChain id="com.infineon.aurix.toolchain">
            <option id="cpu" superClass="com.tasking.tricore.cpu" value="com.tasking.tricore.cpu.TC397XP"/>
            <tool id="com.tasking.tricore.linker">
              <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="${workspace_loc:/${ProjName}/ld/app.lsl}"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src.clone()),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };

    let summary = scaffold_project(&cfg).expect("ADS bundled LSL import should succeed");
    assert!(
        !summary.warnings.iter().any(|w| w.contains("linker-script")),
        "expected zero linker-script warnings, got: {:?}",
        summary.warnings
    );

    let ld_path = dest.join("linker/app.ld");
    assert!(ld_path.is_file(), "expected translated linker/app.ld");
    let ld_text = fs::read_to_string(&ld_path).unwrap();
    assert!(
        ld_text.contains("PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x300000"),
        "{ld_text}"
    );
    assert!(
        ld_text.contains("DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x3C000"),
        "{ld_text}"
    );

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    let canon_ld_dir = fs::canonicalize(src.join("ld")).unwrap();
    let canon_src_root = fs::canonicalize(&src).unwrap();
    let canon_bundled = fs::canonicalize(repo_root().join("bsp/common/lsl")).unwrap();
    assert!(
        report.contains(&format!("-I {}", canon_ld_dir.display())),
        "IMPORT_REPORT.md missing source script dir -I flag:\n{report}"
    );
    assert!(
        report.contains(&format!("-I {}", canon_src_root.display())),
        "IMPORT_REPORT.md missing source root -I flag:\n{report}"
    );
    assert!(
        report.contains(&format!("-I {}", canon_bundled.display())),
        "IMPORT_REPORT.md missing bundled LSL dir -I flag:\n{report}"
    );
}

#[test]
fn imports_ads_project_prefers_local_derivative_lsl_override_over_bundled() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "ads_override_lsl").unwrap();
    let src = tmp.path().join("ads_override_src");
    let dest = tmp.path().join("ads-override-migrated");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("ld")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join("ld/tc3xx.lsl"),
        r#"memory PFLASH0 { mau = 8; size = 1M; type = rom; map (dest=bus:tc0:fpi_bus, dest_offset=0x80000000, size=1M); }
memory DSPR0 { mau = 8; size = 64K; type = ram; map (dest=bus:tc0:fpi_bus, dest_offset=0x70000000, size=64K); }
"#,
    )
    .unwrap();
    fs::write(
        src.join("ld/app.lsl"),
        r#"include "tc3xx.lsl";
entry "_start";
section_layout :vtc:linear {
    group .text (ordered, run_addr=mem:PFLASH0, align=4) { select ".text*"; }
    group .bss (ordered, run_addr=mem:DSPR0, align=4) { select ".bss*"; }
}
"#,
    )
    .unwrap();
    fs::write(
        src.join(".project"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<projectDescription>
  <name>AdsOverrideLsl</name>
  <natures>
    <nature>com.infineon.aurix.buildsystem.aurixnature</nature>
  </natures>
</projectDescription>"#,
    )
    .unwrap();
    fs::write(
        src.join(".cproject"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<cproject>
  <storageModule moduleId="org.eclipse.cdt.core.settings">
    <cconfiguration id="ads.debug">
      <storageModule moduleId="cdtBuildSystem">
        <configuration name="Debug" id="ads.debug">
          <sourceEntries><entry kind="sourcePath" name="src"/></sourceEntries>
          <toolChain id="com.infineon.aurix.toolchain">
            <option id="cpu" superClass="com.tasking.tricore.cpu" value="com.tasking.tricore.cpu.TC377TP"/>
            <tool id="com.tasking.tricore.linker">
              <option id="lsl" superClass="com.tasking.tricore.linker.lsl" value="${workspace_loc:/${ProjName}/ld/app.lsl}"/>
            </tool>
          </toolChain>
        </configuration>
      </storageModule>
    </cconfiguration>
  </storageModule>
</cproject>"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(src),
        ide: VendorIde::Ads,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };

    let summary = scaffold_project(&cfg).expect("ADS local override LSL import should succeed");
    assert!(
        !summary.warnings.iter().any(|w| w.contains("linker-script")),
        "expected zero linker-script warnings, got: {:?}",
        summary.warnings
    );
    let ld_text = fs::read_to_string(dest.join("linker/app.ld")).unwrap();
    assert!(
        ld_text.contains("PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 0x100000"),
        "expected local 1M override to take precedence over bundled 3M:\n{ld_text}"
    );
    assert!(
        ld_text.contains("DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 0x10000"),
        "expected local 64K override to take precedence over bundled 240K:\n{ld_text}"
    );
}

#[test]
fn csplus_libs_objects_rlink_flags_and_numbered_tags_vendor_binaries_into_cmake() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_libs_objs").unwrap();
    let src = tmp.path().join("cs_mcal");
    let dest = tmp.path().join("cs_mcal_migrated");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("vendor")).unwrap();
    fs::create_dir_all(src.join("libs/mcal")).unwrap();
    fs::create_dir_all(src.join("libs/dsp")).unwrap();
    fs::create_dir_all(src.join("libs/extra")).unwrap();
    fs::create_dir_all(src.join("objs")).unwrap();

    fs::write(src.join("src/app.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(src.join("vendor/mcal_core.lib"), b"!<arch>\n").unwrap();
    fs::write(src.join("vendor/excluded.lib"), b"!<arch>\n").unwrap();
    fs::write(src.join("libs/mcal/mcal_can.lib"), b"!<arch>\n").unwrap();
    fs::write(src.join("libs/dsp/dsp_math.a"), b"!<arch>\n").unwrap();
    fs::write(src.join("libs/extra/libcrypto.a"), b"!<arch>\n").unwrap();
    fs::write(src.join("objs/startup.obj"), b"\x7fELF").unwrap();
    fs::write(src.join("objs/skipped.o"), b"\x7fELF").unwrap();
    fs::write(src.join("objs/vector.o"), b"\x7fELF").unwrap();
    fs::write(src.join("objs/isr.obj"), b"\x7fELF").unwrap();
    fs::write(
        src.join("rlink.sub"),
        "-start=.text,.rodata/00000000,.data,.bss/FEDD8000\n-entry=_start\n",
    )
    .unwrap();

    let mtpj = src.join("McalApp.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="McalApp">
    <DeviceName-0>R7F701587</DeviceName-0>
    <Files>
      <File Path="src\app.c" />
      <File Path="vendor\mcal_core.lib" />
      <File Path="vendor\excluded.lib" Exclude="true" />
      <File Path="objs\startup.obj" />
      <File Path="objs\skipped.o" Build="false" />
      <File Path="rlink.sub" />
    </Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <LinkOptions>
        <LibraryPath-0>libs\mcal</LibraryPath-0>
        <LibraryFile-0>mcal_can.lib</LibraryFile-0>
        <ObjectFile-0>objs\vector.o</ObjectFile-0>
        <OtherAdditionalOptions>-libpath=libs\dsp -library=dsp_math.a -input=objs\isr.obj -L libs\extra -l crypto -optimize=symbol_delete -entry=_start -list=app.map -nologo</OtherAdditionalOptions>
      </LinkOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let parsed = parse_vendor_project(&mtpj, VendorIde::CsPlus, None)
        .expect("CS+ project with libs and objects should parse");
    assert_eq!(parsed.detected_mcu.as_deref(), Some("R7F701587"));
    assert!(
        parsed
            .raw_libraries
            .iter()
            .any(|l| l == "vendor/mcal_core.lib"),
        "{:?}",
        parsed.raw_libraries
    );
    assert!(
        parsed.raw_libraries.iter().any(|l| l == "mcal_can.lib"),
        "{:?}",
        parsed.raw_libraries
    );
    assert!(
        parsed.raw_libraries.iter().any(|l| l == "dsp_math.a"),
        "{:?}",
        parsed.raw_libraries
    );
    assert!(
        parsed.raw_libraries.iter().any(|l| l == "crypto"),
        "{:?}",
        parsed.raw_libraries
    );
    assert!(
        !parsed.raw_libraries.iter().any(|l| l.contains("excluded")),
        "excluded.lib must not be collected: {:?}",
        parsed.raw_libraries
    );
    assert!(
        parsed.library_search_paths.iter().any(|p| p == "libs/mcal"),
        "{:?}",
        parsed.library_search_paths
    );
    assert!(
        parsed.library_search_paths.iter().any(|p| p == "libs/dsp"),
        "{:?}",
        parsed.library_search_paths
    );
    assert!(
        parsed
            .library_search_paths
            .iter()
            .any(|p| p == "libs/extra"),
        "{:?}",
        parsed.library_search_paths
    );
    assert!(
        parsed.raw_user_objs.iter().any(|o| o == "objs/startup.obj"),
        "{:?}",
        parsed.raw_user_objs
    );
    assert!(
        parsed.raw_user_objs.iter().any(|o| o == "objs/vector.o"),
        "{:?}",
        parsed.raw_user_objs
    );
    assert!(
        parsed.raw_user_objs.iter().any(|o| o == "objs/isr.obj"),
        "{:?}",
        parsed.raw_user_objs
    );
    assert!(
        !parsed.raw_user_objs.iter().any(|o| o.contains("skipped")),
        "skipped.o must not be collected: {:?}",
        parsed.raw_user_objs
    );

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    scaffold_project(&cfg).expect("CS+ libs/objs scaffold should succeed");

    assert!(dest.join("imported/libs/vendor/mcal_core.lib").is_file());
    assert!(dest.join("imported/libs/libs/mcal/mcal_can.lib").is_file());
    assert!(dest.join("imported/libs/libs/dsp/dsp_math.a").is_file());
    assert!(dest.join("imported/libs/libs/extra/libcrypto.a").is_file());
    assert!(dest.join("imported/objs/objs/startup.obj").is_file());
    assert!(dest.join("imported/objs/objs/vector.o").is_file());
    assert!(dest.join("imported/objs/objs/isr.obj").is_file());
    assert!(!dest.join("imported/libs/vendor/excluded.lib").exists());
    assert!(!dest.join("imported/objs/objs/skipped.o").exists());

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake.contains("imported/libs/vendor/mcal_core.lib"),
        "{cmake}"
    );
    assert!(
        cmake.contains("imported/libs/libs/mcal/mcal_can.lib"),
        "{cmake}"
    );
    assert!(
        cmake.contains("imported/libs/libs/dsp/dsp_math.a"),
        "{cmake}"
    );
    assert!(
        cmake.contains("imported/libs/libs/extra/libcrypto.a"),
        "{cmake}"
    );
    assert!(cmake.contains("imported/objs/objs/startup.obj"), "{cmake}");
    assert!(cmake.contains("imported/objs/objs/vector.o"), "{cmake}");
    assert!(cmake.contains("imported/objs/objs/isr.obj"), "{cmake}");
    assert!(cmake.contains("-Wl,--gc-sections"), "{cmake}");
    assert!(cmake.contains("-Wl,-e,_start"), "{cmake}");
    assert!(cmake.contains("-Wl,-Map=app.map"), "{cmake}");

    let report = fs::read_to_string(dest.join("IMPORT_REPORT.md")).unwrap();
    assert!(report.contains("vendor-binary"), "{report}");
    assert!(report.contains("mcal_core.lib"), "{report}");
}

#[test]
fn csplus_scoped_c_cxx_asm_sections_isolate_language_flags_and_includes() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_scoped").unwrap();
    let src = tmp.path().join("cs_scoped");
    let dest = tmp.path().join("cs_scoped_migrated");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(src.join("inc/common")).unwrap();
    fs::create_dir_all(src.join("inc/c_only")).unwrap();
    fs::create_dir_all(src.join("inc/cxx_only")).unwrap();
    fs::create_dir_all(src.join("inc/asm_only")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(
        src.join("src/filter.cpp"),
        "extern \"C\" int filter_run() { return 1; }\n",
    )
    .unwrap();
    fs::write(src.join("src/boot.S"), ".global _start\n_start:\n  nop\n").unwrap();

    let mtpj = src.join("ScopedApp.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="ScopedApp">
    <Device>R7F702544</Device>
    <Files>
      <File Path="src\main.c" />
      <File Path="src\filter.cpp" />
      <File Path="src\boot.S" />
    </Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <IncludePath-0>inc\common</IncludePath-0>
      <MacroDefinition-0>COMMON_DEF=1</MacroDefinition-0>
      <CompileOptions>
        <IncludePath-0>inc\c_only</IncludePath-0>
        <MacroDefinition-0>C_ONLY=1</MacroDefinition-0>
        <OtherAdditionalOptions>-Ospeed -Xchar=unsigned</OtherAdditionalOptions>
      </CompileOptions>
      <CppCompileOptions>
        <IncludePath-0>inc\cxx_only</IncludePath-0>
        <MacroDefinition-0>CXX_ONLY=1</MacroDefinition-0>
        <OtherAdditionalOptions>-fno-exceptions -fno-rtti</OtherAdditionalOptions>
      </CppCompileOptions>
      <AssembleOptions>
        <IncludePath-0>inc\asm_only</IncludePath-0>
        <MacroDefinition-0>ASM_ONLY=1</MacroDefinition-0>
        <OtherAdditionalOptions>-Xdebug_info -Xpreprocess=comment -Xasm_path=asm_inc</OtherAdditionalOptions>
      </AssembleOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).expect("CS+ scoped import should succeed");

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(cmake.contains("LANGUAGES C CXX ASM"), "{cmake}");
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/c_only>"),
        "{cmake}"
    );
    assert!(
        cmake.contains(
            "$<$<COMPILE_LANGUAGE:CXX>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/cxx_only>"
        ),
        "{cmake}"
    );
    assert!(
        cmake.contains(
            "$<$<COMPILE_LANGUAGE:ASM>:${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/asm_only>"
        ),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:C_ONLY=1>"),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:CXX>:CXX_ONLY=1>"),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:ASM>:ASM_ONLY=1>"),
        "{cmake}"
    );
    assert!(cmake.contains("$<$<COMPILE_LANGUAGE:C>:-O2>"), "{cmake}");
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:C>:-funsigned-char>"),
        "{cmake}"
    );
    assert!(
        cmake.contains("$<$<COMPILE_LANGUAGE:CXX>:-fno-exceptions>"),
        "{cmake}"
    );
    assert!(cmake.contains("$<$<COMPILE_LANGUAGE:ASM>:-g>"), "{cmake}");
    assert!(
        !cmake.contains("$<$<COMPILE_LANGUAGE:ASM>:-O2>"),
        "C optimization flags must not leak onto ASM: {cmake}"
    );
    assert!(
        !cmake.contains("$<$<COMPILE_LANGUAGE:ASM>:-funsigned-char>"),
        "C char flags must not leak onto ASM: {cmake}"
    );
    assert!(
        summary
            .warnings
            .iter()
            .any(|w| w.contains("-Xasm_path=asm_inc")),
        "expected actionable warning for -Xasm_path: {:?}",
        summary.warnings
    );
}

#[test]
fn csplus_per_file_and_per_folder_overrides_emit_source_properties_and_ide_warning() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_overrides").unwrap();
    let src = tmp.path().join("cs_ov");
    let dest = tmp.path().join("cs_ov_migrated");
    fs::create_dir_all(src.join("src/drivers")).unwrap();
    fs::create_dir_all(src.join("inc/safety")).unwrap();

    fs::write(src.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(src.join("src/safety.c"), "void safety_check(void) {}\n").unwrap();
    fs::write(src.join("src/cal.c"), "int cal_val(void) { return 7; }\n").unwrap();
    fs::write(src.join("src/drivers/can.c"), "void can_init(void) {}\n").unwrap();
    fs::write(src.join("src/drivers/isr.S"), ".global isr\nisr:\n  nop\n").unwrap();

    let mtpj = src.join("OverrideApp.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="OverrideApp">
    <Device>R7F701587</Device>
    <Files>
      <File Path="src\main.c" />
      <File Path="src\safety.c">
        <IncludePath-0>inc\safety</IncludePath-0>
        <MacroDefinition-0>ASIL_D=1</MacroDefinition-0>
        <CompilerOptions>-Onothing</CompilerOptions>
      </File>
      <File Path="src\cal.c" />
      <Folder Path="src\drivers">
        <CompileOptions>
          <MacroDefinition-0>DRIVER_LAYER=1</MacroDefinition-0>
          <OtherAdditionalOptions>-Osize</OtherAdditionalOptions>
        </CompileOptions>
        <File Path="can.c" />
        <File Path="isr.S" />
      </Folder>
    </Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <IndividualCompileOptions Path="src\cal.c">
        <MacroDefinition>CAL_TABLE=1</MacroDefinition>
        <OptimizationLevel>Max</OptimizationLevel>
      </IndividualCompileOptions>
      <IndividualCompileOptions Path="src\missing_override.c">
        <MacroDefinition>ORPHAN=1</MacroDefinition>
      </IndividualCompileOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let cfg = CliConfig {
        project_dir: dest.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::Auto,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let summary = scaffold_project(&cfg).expect("CS+ override import should succeed");

    let cmake = fs::read_to_string(dest.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake.contains("set_source_files_properties(\"imported/src/safety.c\" PROPERTIES"),
        "{cmake}"
    );
    assert!(cmake.contains("COMPILE_OPTIONS \"-O0\""), "{cmake}");
    assert!(
        cmake.contains("COMPILE_DEFINITIONS \"ASIL_D=1\""),
        "{cmake}"
    );
    assert!(
        cmake.contains("INCLUDE_DIRECTORIES \"${CMAKE_CURRENT_SOURCE_DIR}/imported/inc/safety\""),
        "{cmake}"
    );
    assert!(
        cmake.contains("set_source_files_properties(\"imported/src/drivers/can.c\" PROPERTIES"),
        "{cmake}"
    );
    assert!(
        cmake.contains("COMPILE_DEFINITIONS \"DRIVER_LAYER=1\""),
        "{cmake}"
    );
    assert!(cmake.contains("COMPILE_OPTIONS \"-Os\""), "{cmake}");
    assert!(
        cmake.contains("set_source_files_properties(\"imported/src/cal.c\" PROPERTIES"),
        "{cmake}"
    );
    assert!(
        cmake.contains("COMPILE_DEFINITIONS \"CAL_TABLE=1\""),
        "{cmake}"
    );
    assert!(cmake.contains("COMPILE_OPTIONS \"-O3\""), "{cmake}");
    assert!(
        !cmake.contains("set_source_files_properties(\"imported/src/drivers/isr.S\""),
        "C-scoped folder override must not apply to assembly file: {cmake}"
    );
    assert!(
        !cmake.contains("set_source_files_properties(\"imported/src/main.c\""),
        "main.c has no override: {cmake}"
    );

    assert!(
        summary.warnings.iter().any(|w| {
            w.contains("Renesas CS+ for CC")
                && w.contains("src/missing_override.c")
                && !w.contains("Eclipse")
        }),
        "expected CS+ IDE display name in unmatched override warning, got: {:?}",
        summary.warnings
    );
}

#[test]
fn csplus_external_library_search_path_warns_by_default_and_vendors_with_approval() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_ext_lib").unwrap();
    let ws = tmp.path().join("rh850_sdk_ws");
    let src = ws.join("app");
    let ext_libs = ws.join("sdk/libs");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::create_dir_all(&ext_libs).unwrap();

    fs::write(src.join("src/app.c"), "int main(void) { return 0; }\n").unwrap();
    fs::write(ext_libs.join("mcal_ext.lib"), b"!<arch>\n").unwrap();

    let mtpj = src.join("ExtLibApp.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="ExtLibApp">
    <Device>R7F702544</Device>
    <Files><File Path="src\app.c" /></Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <LinkOptions>
        <LibraryPath-0>..\sdk\libs</LibraryPath-0>
        <LibraryFile-0>mcal_ext.lib</LibraryFile-0>
      </LinkOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    // Without --allow-external-root: warns and does not vendor external archive
    let dest_unapproved = tmp.path().join("cs_unapproved");
    let cfg_unapproved = CliConfig {
        project_dir: dest_unapproved.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj.clone()),
        ide: VendorIde::CsPlus,
        config: None,
        allow_external_roots: Vec::new(),
        dry_run: false,
    };
    let unapproved_summary =
        scaffold_project(&cfg_unapproved).expect("unapproved external lib search path warns");
    assert!(
        unapproved_summary
            .warnings
            .iter()
            .any(|w| w.contains("unapproved external library search path")
                && w.contains("../sdk/libs")),
        "expected unapproved library search path warning: {:?}",
        unapproved_summary.warnings
    );
    assert!(
        !dest_unapproved
            .join("imported/libs/external/rh850_sdk_ws/sdk/libs/mcal_ext.lib")
            .exists()
    );

    // With --allow-external-root: resolves and vendors external archive cleanly
    let dest_approved = tmp.path().join("cs_approved");
    let cfg_approved = CliConfig {
        project_dir: dest_approved.clone(),
        package_name: None,
        target: None,
        template: TemplateKind::CmakeCpp,
        board: None,
        cpu: None,
        cores: None,
        prefix: None,
        allow_missing_prefix: true,
        rustup_toolchain: Some("rustauto-test".to_string()),
        debuggers: DebuggerSelection::all(),
        vendor_crates: false,
        force: false,
        from_ide: Some(mtpj),
        ide: VendorIde::CsPlus,
        config: None,
        allow_external_roots: vec![ws],
        dry_run: false,
    };
    scaffold_project(&cfg_approved).expect("approved external lib search path should succeed");
    assert!(
        dest_approved
            .join("imported/libs/external/rh850_sdk_ws/sdk/libs/mcal_ext.lib")
            .is_file()
    );
    let cmake = fs::read_to_string(dest_approved.join("CMakeLists.txt")).unwrap();
    assert!(
        cmake.contains("imported/libs/external/rh850_sdk_ws/sdk/libs/mcal_ext.lib"),
        "{cmake}"
    );
}

#[test]
fn csplus_unrecognized_linker_and_override_blocks_emit_warnings() {
    let tmp = PrivateTempDir::new_with_suffix("rustauto_import", "csplus_unknown_opt").unwrap();
    let src = tmp.path().join("cs_unknown");
    fs::create_dir_all(src.join("src")).unwrap();
    fs::write(src.join("src/app.c"), "int main(void) { return 0; }\n").unwrap();

    let mtpj = src.join("UnknownOpt.mtpj");
    fs::write(
        &mtpj,
        r#"<?xml version="1.0" encoding="utf-8"?>
<MicomToolCommonProjectFile Version="1.00">
  <Project Name="UnknownOpt">
    <Device>R7F701587</Device>
    <Files>
      <File Path="src\app.c">
        <CustomFileBuildStep>post.bat</CustomFileBuildStep>
      </File>
    </Files>
    <BuildMode Name="DefaultBuild" Active="true">
      <LinkOptions>
        <CustomVendorLinkRule>0x1234</CustomVendorLinkRule>
      </LinkOptions>
    </BuildMode>
  </Project>
</MicomToolCommonProjectFile>
"#,
    )
    .unwrap();

    let parsed = parse_vendor_project(&mtpj, VendorIde::CsPlus, None)
        .expect("CS+ project with unrecognized blocks should still parse");
    assert!(
        parsed.warnings.iter().any(|w| {
            w.category == "csplus-unrecognized-option" && w.message.contains("CustomVendorLinkRule")
        }),
        "expected warning for CustomVendorLinkRule, got: {:?}",
        parsed.warnings
    );
    assert!(
        parsed.warnings.iter().any(|w| {
            w.category == "csplus-unrecognized-option" && w.message.contains("CustomFileBuildStep")
        }),
        "expected warning for CustomFileBuildStep, got: {:?}",
        parsed.warnings
    );
}
