use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SectionSpec, SymbolSpec};
use rustauto_elf::{
    DWARF_TOMBSTONE_ADDR, EM_TRICORE, EM_V800, ET_EXEC, PF_R, PF_W, PF_X, SHF_ALLOC, SHF_EXECINSTR,
    SHF_WRITE,
};
use rustauto_targets::json::parse_json;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-a2l")
}

fn push_uleb(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut b = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            b |= 0x80;
        }
        buf.push(b);
        if val == 0 {
            break;
        }
    }
}

fn push_abbrev(buf: &mut Vec<u8>, code: u64, tag: u64, has_children: bool, attrs: &[(u64, u64)]) {
    push_uleb(buf, code);
    push_uleb(buf, tag);
    buf.push(u8::from(has_children));
    for &(name, form) in attrs {
        push_uleb(buf, name);
        push_uleb(buf, form);
    }
    buf.push(0);
    buf.push(0);
}

fn push_str(strtab: &mut Vec<u8>, s: &str) -> u32 {
    let off = strtab.len() as u32;
    strtab.extend_from_slice(s.as_bytes());
    strtab.push(0);
    off
}

fn push_expr_addr(buf: &mut Vec<u8>, addr: u32) {
    buf.push(5);
    buf.push(0x03);
    buf.extend_from_slice(&addr.to_le_bytes());
}

fn build_fixture_elf(machine: u16) -> Vec<u8> {
    let mut abbrev = Vec::new();
    push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
    push_abbrev(
        &mut abbrev,
        2,
        0x24,
        false,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
    );
    push_abbrev(
        &mut abbrev,
        3,
        0x34,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
    );
    abbrev.push(0);

    let mut strtab = vec![0u8];
    let mut cu = Vec::new();
    let hdr = 11u32;

    let s = push_str(&mut strtab, "fixture.c");
    push_uleb(&mut cu, 1);
    cu.extend_from_slice(&s.to_le_bytes());

    let u16_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "uint16_t");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(2);
    cu.push(0x07);

    let s = push_str(&mut strtab, "g_speed");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u16_off.to_le_bytes());
    push_expr_addr(&mut cu, 0x7000_0420);

    let s = push_str(&mut strtab, "g_stripped");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u16_off.to_le_bytes());
    push_expr_addr(&mut cu, DWARF_TOMBSTONE_ADDR);

    cu.push(0);

    let mut debug_info = Vec::new();
    let unit_len = (2 + 4 + 1 + cu.len()) as u32;
    debug_info.extend_from_slice(&unit_len.to_le_bytes());
    debug_info.extend_from_slice(&4u16.to_le_bytes());
    debug_info.extend_from_slice(&0u32.to_le_bytes());
    debug_info.push(4);
    debug_info.extend_from_slice(&cu);

    let mut builder = Elf32Builder::new(ET_EXEC, machine);
    let data_idx = builder.add_text_section(".data", 0x7000_0400, SHF_ALLOC, &[0u8; 64]);
    builder
        .add_symbol(SymbolSpec::typed(
            "g_flat_cal",
            0x7000_0430,
            4,
            0x11,
            data_idx,
        ))
        .add_section(SectionSpec::progbits(".debug_info", &debug_info))
        .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
        .add_section(SectionSpec::progbits(".debug_str", &strtab));
    builder.build()
}

#[test]
fn cli_update_check_determinism_and_json_report() {
    let tmp = PrivateTempDir::new("rustauto-a2l-cli").unwrap();
    let elf_path = tmp.path().join("ecu.elf");
    let tpl_path = tmp.path().join("template.a2l");
    let out1_path = tmp.path().join("out1.a2l");
    let out2_path = tmp.path().join("out2.a2l");
    let json_path = tmp.path().join("report.json");

    fs::write(&elf_path, build_fixture_elf(EM_TRICORE)).unwrap();
    let template = r#"/* preserve me */
/begin PROJECT ECU ""
  /begin MODULE M ""
    /begin MEASUREMENT Speed "Vehicle speed"
      UWORD NO_COMPU_METHOD 1 0 0 300
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_speed" 0
    /end MEASUREMENT
    /begin CHARACTERISTIC FlatCal "Flat symtab cal"
      VALUE 0x00000000 RL_U32 0 NO_COMPU_METHOD 0 100
      SYMBOL_LINK "g_flat_cal" 0
    /end CHARACTERISTIC
  /end MODULE
/end PROJECT
"#;
    fs::write(&tpl_path, template).unwrap();

    // Update mode run 1
    let st1 = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            tpl_path.to_str().unwrap(),
            "--output",
            out1_path.to_str().unwrap(),
            "--strict",
            "--json",
            "--json-out",
            json_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        st1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&st1.stderr)
    );

    // Update mode run 2
    let st2 = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            tpl_path.to_str().unwrap(),
            "-o",
            out2_path.to_str().unwrap(),
            "--strict",
        ])
        .output()
        .unwrap();
    assert!(st2.status.success());

    // Bit-for-bit identical output
    let bytes1 = fs::read(&out1_path).unwrap();
    let bytes2 = fs::read(&out2_path).unwrap();
    assert_eq!(bytes1, bytes2);
    let text1 = String::from_utf8(bytes1).unwrap();
    assert!(text1.contains("ECU_ADDRESS 0x70000420"));
    assert!(text1.contains("VALUE 0x70000430 RL_U32"));
    assert!(text1.contains("/* preserve me */"));

    // Valid deterministic JSON output
    let stdout_json = String::from_utf8(st1.stdout).unwrap();
    let file_json = fs::read_to_string(&json_path).unwrap();
    assert_eq!(stdout_json, file_json);
    let parsed = parse_json(&stdout_json).unwrap();
    let obj = parsed.as_object().unwrap();
    assert_eq!(obj.get("ok").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        obj.get("updated_addresses").and_then(|v| v.as_i64()),
        Some(2)
    );

    // --check on synchronized file exits 0
    let chk_ok = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            out1_path.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(chk_ok.status.code(), Some(0));

    // --check on stale template exits 1
    let chk_fail = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            tpl_path.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(chk_fail.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&chk_fail.stderr).contains("0x70000420"));
}

#[test]
fn cli_check_fails_on_tombstone_and_rh850_target() {
    let tmp = PrivateTempDir::new("rustauto-a2l-rh850").unwrap();
    let elf_path = tmp.path().join("rh850.elf");
    let a2l_path = tmp.path().join("dead.a2l");

    fs::write(&elf_path, build_fixture_elf(EM_V800)).unwrap();
    fs::write(
        &a2l_path,
        r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT Stripped ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_stripped" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            a2l_path.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("0xffffffff"), "stderr: {stderr}");
}

fn build_secondary_elf(machine: u16) -> Vec<u8> {
    let mut abbrev = Vec::new();
    push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
    push_abbrev(
        &mut abbrev,
        2,
        0x24,
        false,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
    );
    push_abbrev(
        &mut abbrev,
        3,
        0x34,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
    );
    abbrev.push(0);

    let mut strtab = vec![0u8];
    let mut cu = Vec::new();
    let hdr = 11u32;

    let s = push_str(&mut strtab, "core1.c");
    push_uleb(&mut cu, 1);
    cu.extend_from_slice(&s.to_le_bytes());

    let f32_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "float");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(4);
    cu.push(0x04); // float

    let s = push_str(&mut strtab, "g_core1_torque");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&f32_off.to_le_bytes());
    push_expr_addr(&mut cu, 0x6000_0800);

    cu.push(0);

    let mut debug_info = Vec::new();
    let unit_len = (2 + 4 + 1 + cu.len()) as u32;
    debug_info.extend_from_slice(&unit_len.to_le_bytes());
    debug_info.extend_from_slice(&4u16.to_le_bytes());
    debug_info.extend_from_slice(&0u32.to_le_bytes());
    debug_info.push(4);
    debug_info.extend_from_slice(&cu);

    let mut builder = Elf32Builder::new(ET_EXEC, machine);
    builder
        .add_section(SectionSpec::progbits(".debug_info", &debug_info))
        .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
        .add_section(SectionSpec::progbits(".debug_str", &strtab));
    builder.build()
}

#[test]
fn cli_include_graph_shared_layouts_multi_elf_and_output_guard() {
    let tmp = PrivateTempDir::new("rustauto-a2l-include").unwrap();
    let elf0 = tmp.path().join("core0.elf");
    let elf1 = tmp.path().join("core1.elf");
    let sub_dir = tmp.path().join("sub");
    fs::create_dir_all(&sub_dir).unwrap();
    let root_a2l = tmp.path().join("root.a2l");
    let child_a2l = sub_dir.join("child.a2l");
    let single_out = tmp.path().join("single_out.a2l");

    fs::write(&elf0, build_fixture_elf(EM_TRICORE)).unwrap();
    fs::write(&elf1, build_secondary_elf(EM_TRICORE)).unwrap();

    fs::write(
        &root_a2l,
        r#"/begin PROJECT ECU ""
  /begin MODULE M ""
    /begin RECORD_LAYOUT RL_U16
      FNC_VALUES 1 UWORD COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_F32
      FNC_VALUES 1 FLOAT32_IEEE COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin MEASUREMENT Speed ""
      UWORD NO_COMPU_METHOD 1 0 0 300
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_speed" 0
    /end MEASUREMENT

    /include "sub/child.a2l"
  /end MODULE
/end PROJECT
"#,
    )
    .unwrap();

    fs::write(
        &child_a2l,
        r#"/begin CHARACTERISTIC Core1Torque ""
  VALUE 0x00000000 RL_U16 0 NO_COMPU_METHOD -100 100
  SYMBOL_LINK "g_core1_torque" 0
/end CHARACTERISTIC
"#,
    )
    .unwrap();

    // 1. --check fails on drift inside included file and reports included file path
    let chk = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--a2l",
            root_a2l.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(chk.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&chk.stderr);
    assert!(stderr.contains("child.a2l"), "stderr: {stderr}");
    assert!(stderr.contains("FLOAT32_IEEE"), "stderr: {stderr}");

    // 2. --output <SINGLE_PATH> is rejected when include graph modifies multiple files
    let bad_out = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--a2l",
            root_a2l.to_str().unwrap(),
            "--output",
            single_out.to_str().unwrap(),
            "--sync-types",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_out.status.code(), Some(1));
    let bad_err = String::from_utf8_lossy(&bad_out.stderr);
    assert!(bad_err.contains("--in-place"), "stderr: {bad_err}");
    assert!(!single_out.exists());

    // 3. --in-place --sync-types updates both files atomically and records all ELFs in JSON
    let sync = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--a2l",
            root_a2l.to_str().unwrap(),
            "--in-place",
            "--sync-types",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        sync.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&sync.stderr)
    );
    let json = parse_json(&String::from_utf8(sync.stdout).unwrap()).unwrap();
    let obj = json.as_object().unwrap();
    let elves = obj.get("elves").and_then(|v| v.as_array()).unwrap();
    assert_eq!(elves.len(), 2);
    assert_eq!(
        obj.get("updated_addresses").and_then(|v| v.as_i64()),
        Some(2)
    );
    assert_eq!(obj.get("updated_types").and_then(|v| v.as_i64()), Some(1));

    let root_after = fs::read_to_string(&root_a2l).unwrap();
    let child_after = fs::read_to_string(&child_a2l).unwrap();
    assert!(root_after.contains("ECU_ADDRESS 0x70000420"));
    assert!(child_after.contains("VALUE 0x60000800 RL_F32"));

    // 4. Subsequent --check exits 0
    let recheck = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--a2l",
            root_a2l.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(
        recheck.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&recheck.stderr)
    );
}

#[test]
fn cli_rejects_missing_and_cyclic_includes() {
    let tmp = PrivateTempDir::new("rustauto-a2l-inc-err").unwrap();
    let elf = tmp.path().join("ecu.elf");
    fs::write(&elf, build_fixture_elf(EM_TRICORE)).unwrap();

    // Missing include
    let missing_root = tmp.path().join("missing_root.a2l");
    fs::write(
        &missing_root,
        "/begin PROJECT P \"\"\n  /include \"does_not_exist.a2l\"\n/end PROJECT\n",
    )
    .unwrap();
    let out = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--a2l",
            missing_root.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("missing_root.a2l:2:"), "stderr: {stderr}");

    // Cyclic include: a.a2l -> b.a2l -> a.a2l
    let a = tmp.path().join("a.a2l");
    let b = tmp.path().join("b.a2l");
    fs::write(&a, "/include \"b.a2l\"\n").unwrap();
    fs::write(&b, "/include \"a.a2l\"\n").unwrap();
    let cyc = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--a2l",
            a.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(cyc.status.code(), Some(1));
    let cyc_err = String::from_utf8_lossy(&cyc.stderr);
    assert!(cyc_err.contains("b.a2l:1:"), "stderr: {cyc_err}");
    assert!(cyc_err.contains("cyclic /include"), "stderr: {cyc_err}");
}

#[test]
fn cli_rejects_include_traversal_and_symlinks_without_modifying_outside_files() {
    let tmp = PrivateTempDir::new("rustauto-a2l-sec-cli").unwrap();
    let elf = tmp.path().join("ecu.elf");
    fs::write(&elf, build_fixture_elf(EM_TRICORE)).unwrap();

    let outside_content = r#"/begin MEASUREMENT OutsideSpeed ""
  UWORD NO_COMPU_METHOD 1 0 0 300
  ECU_ADDRESS 0x00000000
  SYMBOL_LINK "g_speed" 0
/end MEASUREMENT
"#;
    let outside = tmp.path().join("outside.a2l");
    fs::write(&outside, outside_content).unwrap();

    let project_dir = tmp.path().join("project");
    fs::create_dir_all(&project_dir).unwrap();

    // 1. Path traversal via ../ must be rejected and leave outside.a2l untouched
    let trav_root = project_dir.join("trav.a2l");
    fs::write(&trav_root, "/include \"../outside.a2l\"\n").unwrap();
    let trav = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--a2l",
            trav_root.to_str().unwrap(),
            "--in-place",
        ])
        .output()
        .unwrap();
    assert_eq!(trav.status.code(), Some(1));
    assert_eq!(fs::read_to_string(&outside).unwrap(), outside_content);

    // 2. Symlink include must be rejected and leave outside.a2l untouched
    #[cfg(unix)]
    {
        let link = project_dir.join("link.a2l");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        let sym_root = project_dir.join("sym.a2l");
        fs::write(&sym_root, "/include \"link.a2l\"\n").unwrap();
        let sym = Command::new(bin_path())
            .args([
                "--elf",
                elf.to_str().unwrap(),
                "--a2l",
                sym_root.to_str().unwrap(),
                "--in-place",
            ])
            .output()
            .unwrap();
        assert_eq!(sym.status.code(), Some(1));
        assert_eq!(fs::read_to_string(&outside).unwrap(), outside_content);
    }
}

fn build_generate_fixture_elf(
    machine: u16,
    core_tag: &str,
    base_ram: u32,
    base_flash: u32,
) -> Vec<u8> {
    let mut abbrev = Vec::new();
    // 1: compile_unit
    push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
    // 2: base_type
    push_abbrev(
        &mut abbrev,
        2,
        0x24,
        false,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
    );
    // 3: structure_type
    push_abbrev(&mut abbrev, 3, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
    // 4: member
    push_abbrev(
        &mut abbrev,
        4,
        0x0d,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
    );
    // 5: bitfield member
    push_abbrev(
        &mut abbrev,
        5,
        0x0d,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
    );
    // 6: array_type
    push_abbrev(&mut abbrev, 6, 0x01, true, &[(0x49, 0x13)]);
    // 7: subrange_type
    push_abbrev(&mut abbrev, 7, 0x21, false, &[(0x37, 0x0b)]);
    // 8: variable
    push_abbrev(
        &mut abbrev,
        8,
        0x34,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
    );
    abbrev.push(0);

    let mut strtab = vec![0u8];
    let mut cu = Vec::new();
    let hdr = 11u32;

    let s = push_str(&mut strtab, "gen_fixture.c");
    push_uleb(&mut cu, 1);
    cu.extend_from_slice(&s.to_le_bytes());

    let u16_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "uint16_t");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(2);
    cu.push(0x07);

    let f32_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "float");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(4);
    cu.push(0x04);

    let u32_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "uint32_t");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(4);
    cu.push(0x07);

    // struct Ctrl { uint16_t rpm; uint32_t active:1; uint32_t state:2; }
    let ctrl_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "Ctrl");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(8);
    let s = push_str(&mut strtab, "rpm");
    push_uleb(&mut cu, 4);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u16_off.to_le_bytes());
    cu.push(0);
    let s = push_str(&mut strtab, "active");
    push_uleb(&mut cu, 5);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u32_off.to_le_bytes());
    cu.push(1);
    cu.push(32);
    let s = push_str(&mut strtab, "state");
    push_uleb(&mut cu, 5);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u32_off.to_le_bytes());
    cu.push(2);
    cu.push(33);
    cu.push(0);

    // float[2][2]
    let mat_off = hdr + cu.len() as u32;
    push_uleb(&mut cu, 6);
    cu.extend_from_slice(&f32_off.to_le_bytes());
    push_uleb(&mut cu, 7);
    cu.push(2);
    push_uleb(&mut cu, 7);
    cu.push(2);
    cu.push(0);

    // uint16_t[4]
    let axis_off = hdr + cu.len() as u32;
    push_uleb(&mut cu, 6);
    cu.extend_from_slice(&u16_off.to_le_bytes());
    push_uleb(&mut cu, 7);
    cu.push(4);
    cu.push(0);

    // RAM struct variable
    let s = push_str(&mut strtab, &format!("g_{core_tag}_ctrl"));
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&ctrl_off.to_le_bytes());
    push_expr_addr(&mut cu, base_ram);

    // Shared variable name across cores (to test multi-ELF deduplication)
    let s = push_str(&mut strtab, "g_shared_tick");
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u32_off.to_le_bytes());
    push_expr_addr(&mut cu, base_ram + 0x10);

    // Calibration RAM override section variable
    let s = push_str(&mut strtab, &format!("k_{core_tag}_ram_cal"));
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&f32_off.to_le_bytes());
    push_expr_addr(&mut cu, base_ram + 0x40);

    // Flash calibration 2D array
    let s = push_str(&mut strtab, &format!("k_{core_tag}_map"));
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&mat_off.to_le_bytes());
    push_expr_addr(&mut cu, base_flash);

    // Flash axis 1D array
    let s = push_str(&mut strtab, &format!("k_{core_tag}_axis"));
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&axis_off.to_le_bytes());
    push_expr_addr(&mut cu, base_flash + 0x40);

    // Dead-stripped tombstone
    let s = push_str(&mut strtab, &format!("g_{core_tag}_dead"));
    push_uleb(&mut cu, 8);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u16_off.to_le_bytes());
    push_expr_addr(&mut cu, DWARF_TOMBSTONE_ADDR);

    cu.push(0);

    let mut debug_info = Vec::new();
    let unit_len = (2 + 4 + 1 + cu.len()) as u32;
    debug_info.extend_from_slice(&unit_len.to_le_bytes());
    debug_info.extend_from_slice(&4u16.to_le_bytes());
    debug_info.extend_from_slice(&0u32.to_le_bytes());
    debug_info.push(4);
    debug_info.extend_from_slice(&cu);

    let mut builder = Elf32Builder::new(ET_EXEC, machine);
    builder.add_phdr(ProgramHeaderSpec {
        p_flags: PF_R | PF_X,
        ..ProgramHeaderSpec::load_fill(base_flash - 0x1000, 0x1000, 0x1000, 0)
    });
    builder.add_phdr(ProgramHeaderSpec {
        p_flags: PF_R,
        ..ProgramHeaderSpec::load_fill(base_flash, 0x100, 0x100, 0)
    });
    builder.add_phdr(ProgramHeaderSpec {
        p_flags: PF_R | PF_W,
        ..ProgramHeaderSpec::load_fill(base_ram, 0x100, 0x100, 0)
    });
    builder.add_text_section(
        ".text",
        base_flash - 0x1000,
        SHF_ALLOC | SHF_EXECINSTR,
        &[0u8; 32],
    );
    builder.add_text_section(".rodata", base_flash, SHF_ALLOC, &[0u8; 0x40]);
    builder.add_text_section(".axis", base_flash + 0x40, SHF_ALLOC, &[0u8; 0x40]);
    builder.add_text_section(".data", base_ram, SHF_ALLOC | SHF_WRITE, &[0u8; 0x40]);
    builder.add_text_section(
        ".cal_ram",
        base_ram + 0x40,
        SHF_ALLOC | SHF_WRITE,
        &[0u8; 0x40],
    );
    builder
        .add_section(SectionSpec::progbits(".debug_info", &debug_info))
        .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
        .add_section(SectionSpec::progbits(".debug_str", &strtab));
    builder.build()
}

#[test]
fn cli_generate_tricore_and_rh850_roundtrip_check_and_determinism() {
    let tmp = PrivateTempDir::new("rustauto-a2l-gen-cli").unwrap();

    for (tag, machine) in [("tricore", EM_TRICORE), ("rh850", EM_V800)] {
        let elf_path = tmp.path().join(format!("{tag}.elf"));
        let out1 = tmp.path().join(format!("{tag}_1.a2l"));
        let out2 = tmp.path().join(format!("{tag}_2.a2l"));
        let json1 = tmp.path().join(format!("{tag}_1.json"));
        let json2 = tmp.path().join(format!("{tag}_2.json"));

        fs::write(
            &elf_path,
            build_generate_fixture_elf(machine, "c0", 0x7000_0000, 0x8000_1000),
        )
        .unwrap();

        let run1 = Command::new(bin_path())
            .args([
                "--elf",
                elf_path.to_str().unwrap(),
                "--generate",
                "--output",
                out1.to_str().unwrap(),
                "--cal-section",
                ".cal_ram",
                "--axis-section",
                ".axis",
                "--json",
                "--json-out",
                json1.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(
            run1.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&run1.stderr)
        );

        let run2 = Command::new(bin_path())
            .args([
                "--elf",
                elf_path.to_str().unwrap(),
                "--generate",
                "--output",
                out2.to_str().unwrap(),
                "--cal-section",
                ".cal_ram",
                "--axis-section",
                ".axis",
                "--json-out",
                json2.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(run2.status.success());

        // Byte-for-byte identical .a2l output
        let a2l_1 = fs::read_to_string(&out1).unwrap();
        let a2l_2 = fs::read_to_string(&out2).unwrap();
        assert_eq!(a2l_1, a2l_2);

        // Byte-for-byte identical JSON report (with output paths normalized via JSON fields)
        let stdout_json = String::from_utf8(run1.stdout).unwrap();
        let file_json1 = fs::read_to_string(&json1).unwrap();
        assert_eq!(stdout_json, file_json1);
        let parsed_json = parse_json(&file_json1).unwrap();
        let obj = parsed_json.as_object().unwrap();
        assert_eq!(obj.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(obj.get("mode").and_then(|v| v.as_str()), Some("generate"));
        assert_eq!(
            obj.get("dead_stripped_symbols").and_then(|v| v.as_i64()),
            Some(1)
        );
        // 3 struct members + g_shared_tick = 4 measurements; k_c0_ram_cal + k_c0_map = 2 chars; k_c0_axis = 1 axis
        assert_eq!(obj.get("measurements").and_then(|v| v.as_i64()), Some(4));
        assert_eq!(obj.get("characteristics").and_then(|v| v.as_i64()), Some(2));
        assert_eq!(obj.get("axis_pts").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(obj.get("total_blocks").and_then(|v| v.as_i64()), Some(7));

        assert!(a2l_1.contains("/begin MOD_COMMON"));
        assert!(a2l_1.contains("/begin MOD_PAR"));
        assert!(a2l_1.contains("/begin MEMORY_SEGMENT"));
        assert!(a2l_1.contains("BIT_MASK 0x1"));
        assert!(a2l_1.contains("BIT_MASK 0x6"));
        assert!(a2l_1.contains("MATRIX_DIM 2 2"));
        assert!(!a2l_1.contains("g_c0_dead"));

        // Round-trip verification: rustauto-a2l --elf <ELF> --a2l <OUT> --check must exit 0 with 0 diagnostics
        let chk = Command::new(bin_path())
            .args([
                "--elf",
                elf_path.to_str().unwrap(),
                "--a2l",
                out1.to_str().unwrap(),
                "--check",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(
            chk.status.code(),
            Some(0),
            "round-trip check failed for {tag}: stdout={} stderr={}",
            String::from_utf8_lossy(&chk.stdout),
            String::from_utf8_lossy(&chk.stderr)
        );
        let chk_json = parse_json(&String::from_utf8(chk.stdout).unwrap()).unwrap();
        let chk_obj = chk_json.as_object().unwrap();
        assert_eq!(chk_obj.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(
            chk_obj
                .get("diagnostics")
                .and_then(|v| v.as_array())
                .map(<[_]>::len),
            Some(0)
        );
    }
}

#[test]
fn cli_generate_multi_elf_with_linker_script_and_filters_passes_roundtrip_check() {
    let tmp = PrivateTempDir::new("rustauto-a2l-multi-gen").unwrap();
    let elf0 = tmp.path().join("core0.elf");
    let elf1 = tmp.path().join("core1.elf");
    let ld_path = tmp.path().join("memory.x");
    let out_path = tmp.path().join("multicore.a2l");

    fs::write(
        &elf0,
        build_generate_fixture_elf(EM_TRICORE, "c0", 0x7000_0000, 0x8000_1000),
    )
    .unwrap();
    fs::write(
        &elf1,
        build_generate_fixture_elf(EM_TRICORE, "c1", 0x6000_0000, 0x8001_1000),
    )
    .unwrap();
    fs::write(
        &ld_path,
        r#"
        MEMORY {
            PFLASH0 (rx)  : ORIGIN = 0x80000000, LENGTH = 2M
            DSPR0   (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
            DSPR1   (rwx) : ORIGIN = 0x60000000, LENGTH = 240K
        }
        "#,
    )
    .unwrap();

    let gen_out = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--generate",
            "--output",
            out_path.to_str().unwrap(),
            "--linker-script",
            ld_path.to_str().unwrap(),
            "--cal-section",
            ".cal_ram",
            "--axis-section",
            ".axis",
            "--project",
            "TC4X_ECU",
            "--module",
            "DUAL_CORE",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        gen_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&gen_out.stderr)
    );
    let gen_json = parse_json(&String::from_utf8(gen_out.stdout).unwrap()).unwrap();
    let obj = gen_json.as_object().unwrap();
    assert_eq!(obj.get("memory_segments").and_then(|v| v.as_i64()), Some(3));
    assert_eq!(
        obj.get("dead_stripped_symbols").and_then(|v| v.as_i64()),
        Some(2)
    );
    // 7 blocks from core0 + 6 unique blocks from core1 (g_shared_tick deduplicated) = 13
    assert_eq!(obj.get("total_blocks").and_then(|v| v.as_i64()), Some(13));

    let a2l = fs::read_to_string(&out_path).unwrap();
    assert!(a2l.contains("/begin PROJECT TC4X_ECU"));
    assert!(a2l.contains("/begin MODULE DUAL_CORE"));
    assert!(a2l.contains("PFLASH0 \"\""));
    assert!(a2l.contains("DSPR0 \"\""));
    assert!(a2l.contains("DSPR1 \"\""));
    assert_eq!(a2l.matches("SYMBOL_LINK \"g_shared_tick\" 0").count(), 1);

    // Round-trip --check against both ELFs must exit 0 with zero errors
    let chk = Command::new(bin_path())
        .args([
            "--elf",
            elf0.to_str().unwrap(),
            "--elf",
            elf1.to_str().unwrap(),
            "--a2l",
            out_path.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(
        chk.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&chk.stderr)
    );
}

#[test]
fn cli_generate_enum_vtabs_and_no_enum_vtabs_roundtrip() {
    let tmp = PrivateTempDir::new("rustauto-a2l-enum-cli").unwrap();
    let elf_path = tmp.path().join("enums.elf");
    let out_with_vtabs = tmp.path().join("with_vtabs.a2l");
    let out_no_vtabs = tmp.path().join("no_vtabs.a2l");

    let mut abbrev = Vec::new();
    push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
    push_abbrev(
        &mut abbrev,
        2,
        0x24,
        false,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
    );
    push_abbrev(
        &mut abbrev,
        3,
        0x04,
        true,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x49, 0x13)],
    );
    push_abbrev(&mut abbrev, 4, 0x28, false, &[(0x03, 0x0e), (0x1c, 0x0f)]);
    push_abbrev(
        &mut abbrev,
        5,
        0x34,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
    );
    abbrev.push(0);

    let mut strtab = vec![0u8];
    let mut cu = Vec::new();
    let hdr = 11u32;

    let s = push_str(&mut strtab, "fsm.c");
    push_uleb(&mut cu, 1);
    cu.extend_from_slice(&s.to_le_bytes());

    let u8_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "uint8_t");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(1);
    cu.push(0x07);

    let enum_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "FsmState");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(1);
    cu.extend_from_slice(&u8_off.to_le_bytes());
    for (vn, vv) in [("OFF", 0u64), ("READY", 1), ("FAULT", 2)] {
        let s = push_str(&mut strtab, vn);
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        push_uleb(&mut cu, vv);
    }
    cu.push(0);

    let s = push_str(&mut strtab, "g_fsm");
    push_uleb(&mut cu, 5);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&enum_off.to_le_bytes());
    push_expr_addr(&mut cu, 0x7000_0000);
    cu.push(0);

    let mut debug_info = Vec::new();
    let unit_len = (2 + 4 + 1 + cu.len()) as u32;
    debug_info.extend_from_slice(&unit_len.to_le_bytes());
    debug_info.extend_from_slice(&4u16.to_le_bytes());
    debug_info.extend_from_slice(&0u32.to_le_bytes());
    debug_info.push(4);
    debug_info.extend_from_slice(&cu);

    let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 16]);
    builder
        .add_section(SectionSpec::progbits(".debug_info", &debug_info))
        .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
        .add_section(SectionSpec::progbits(".debug_str", &strtab));
    fs::write(&elf_path, builder.build()).unwrap();

    // 1. Default --generate emits COMPU_VTAB and COMPU_METHOD and reports counts in JSON
    let gen_cmd = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--generate",
            "--output",
            out_with_vtabs.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        gen_cmd.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&gen_cmd.stderr)
    );
    let gen_json = parse_json(&String::from_utf8(gen_cmd.stdout).unwrap()).unwrap();
    let obj = gen_json.as_object().unwrap();
    assert_eq!(obj.get("compu_vtabs").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(obj.get("compu_methods").and_then(|v| v.as_i64()), Some(1));

    let a2l = fs::read_to_string(&out_with_vtabs).unwrap();
    assert!(a2l.contains("/begin COMPU_VTAB VTAB_FsmState \"FsmState\""));
    assert!(a2l.contains("/begin COMPU_METHOD CM_FsmState \"FsmState\""));
    assert!(a2l.contains("COMPU_TAB_REF VTAB_FsmState"));
    assert!(a2l.contains("UBYTE CM_FsmState 0 0 0 255"));

    // Round-trip --check passes cleanly
    let chk = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--a2l",
            out_with_vtabs.to_str().unwrap(),
            "--check",
        ])
        .output()
        .unwrap();
    assert_eq!(
        chk.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    // 2. --generate --no-enum-vtabs omits verbal tables and emits NO_COMPU_METHOD
    let gen_off = Command::new(bin_path())
        .args([
            "--elf",
            elf_path.to_str().unwrap(),
            "--generate",
            "--no-enum-vtabs",
            "--output",
            out_no_vtabs.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        gen_off.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&gen_off.stderr)
    );
    let off_json = parse_json(&String::from_utf8(gen_off.stdout).unwrap()).unwrap();
    let off_obj = off_json.as_object().unwrap();
    assert_eq!(off_obj.get("compu_vtabs").and_then(|v| v.as_i64()), Some(0));
    assert_eq!(
        off_obj.get("compu_methods").and_then(|v| v.as_i64()),
        Some(0)
    );

    let a2l_off = fs::read_to_string(&out_no_vtabs).unwrap();
    assert!(!a2l_off.contains("/begin COMPU_VTAB"));
    assert!(!a2l_off.contains("/begin COMPU_METHOD"));
    assert!(a2l_off.contains("UBYTE NO_COMPU_METHOD 0 0 0 255"));
}
