use rustauto_elf::test_support::Elf32Builder;
use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_ALLOC, SHF_EXECINSTR};
use rustauto_targets::json::parse_json;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-ffi-checker")
}

fn tc_call32(pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
    let b1 = ((disp >> 16) & 0xFF) as u8;
    let b2 = (disp & 0xFF) as u8;
    let b3 = ((disp >> 8) & 0xFF) as u8;
    [0x6D, b1, b2, b3]
}

fn tc_ret16() -> [u8; 2] {
    0x9000u16.to_le_bytes()
}

#[test]
fn cli_help_and_version_exit_zero() {
    let help = Command::new(bin_path()).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("Usage: rustauto-ffi-checker <elf32> [OPTIONS]"));
    assert!(stdout.contains("--policy"));
    assert!(stdout.contains("--sarif"));

    let ver = Command::new(bin_path()).arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-ffi-checker"));
}

#[test]
fn cli_invalid_args_exit_two() {
    let out = Command::new(bin_path())
        .arg("--bogus-flag")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn cli_detects_violation_exits_one_and_writes_sarif_csv_json() {
    let tmp = PrivateTempDir::new("ffi-checker-cli").unwrap();
    let elf_path = tmp.path().join("firmware.elf");
    let policy_path = tmp.path().join("ffi-policy.json");
    let sarif_path = tmp.path().join("ffi.sarif");
    let csv_path = tmp.path().join("ffi.csv");

    let qm_addr = 0x8000_1000u32;
    let asil_d_addr = 0x8000_2000u32;
    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_call32(qm_addr, asil_d_addr));
    qm_code.extend_from_slice(&tc_ret16());
    let asil_d_code = tc_ret16().to_vec();

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        asil_d_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    b.add_func_symbol("qm_task", qm_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol(
        "asil_d_actuate",
        asil_d_addr,
        asil_d_code.len() as u32,
        asil_d_sec,
    );
    fs::write(&elf_path, b.build()).unwrap();

    // 1. Without gateway -> exit 1 with SARIF + CSV + JSON
    let fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--json")
        .arg("--sarif")
        .arg(&sarif_path)
        .arg("--csv")
        .arg(&csv_path)
        .output()
        .unwrap();
    assert_eq!(fail.status.code(), Some(1));
    let json_val = parse_json(&String::from_utf8_lossy(&fail.stdout)).expect("valid JSON stdout");
    assert_eq!(
        json_val.as_object().unwrap()["passed"].as_bool(),
        Some(false)
    );

    let sarif_raw = fs::read_to_string(&sarif_path).unwrap();
    let sarif_val = parse_json(&sarif_raw).expect("valid SARIF 2.1.0");
    assert_eq!(
        sarif_val.as_object().unwrap()["version"].as_str(),
        Some("2.1.0")
    );

    let csv_raw = fs::read_to_string(&csv_path).unwrap();
    assert!(csv_raw.contains("violation,qm_task,QM,asil_d_actuate,ASIL_D,execute,direct_call"));

    // 2. With gateway policy -> exit 0
    fs::write(
        &policy_path,
        r#"{"gateways": [{"symbol": "asil_d_actuate", "allowed_callers": ["QM"]}]}"#,
    )
    .unwrap();
    let pass = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--policy")
        .arg(&policy_path)
        .arg("--strict")
        .output()
        .unwrap();
    assert_eq!(pass.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&pass.stdout).contains("[PASS]"));
}
