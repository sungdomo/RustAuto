use rustauto_elf::test_support::{Elf32Builder, SectionSpec, SymbolSpec};
use rustauto_elf::{DWARF_TOMBSTONE_ADDR, EM_TRICORE, EM_V800, ET_EXEC, SHF_ALLOC};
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
