use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const EM_TRICORE: u16 = 44;
const SHT_PROGBITS: u32 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHF_EXECINSTR: u32 = 0x4;
const STT_FUNC: u8 = 2;

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-stack-analyzer")
}

fn temp_file_path(stem: &str, ext: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!(
        "rustauto_stack_analyzer_test_{pid}_{id}_{stem}.{ext}"
    ))
}

fn build_tricore_elf(funcs: &[(&str, &[u8])]) -> Vec<u8> {
    let shstr = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    let sh_text_name = 1u32;
    let sh_sym_name = 7u32;
    let sh_str_name = 15u32;
    let sh_shstr_name = 23u32;

    let mut text = Vec::new();
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 16]; // STN_UNDEF
    let base_addr = 0x1000u32;

    for &(name, code) in funcs {
        let addr = base_addr + text.len() as u32;
        text.extend_from_slice(code);

        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);

        let mut sym = [0u8; 16];
        sym[0..4].copy_from_slice(&name_off.to_le_bytes());
        sym[4..8].copy_from_slice(&addr.to_le_bytes());
        sym[8..12].copy_from_slice(&(code.len() as u32).to_le_bytes());
        sym[12] = (1 << 4) | STT_FUNC;
        sym[14..16].copy_from_slice(&1u16.to_le_bytes());
        symtab.extend_from_slice(&sym);
    }

    let mut buf = vec![0u8; 52];
    let text_off = buf.len() as u32;
    buf.extend_from_slice(&text);
    let sym_off = buf.len() as u32;
    buf.extend_from_slice(&symtab);
    let str_off = buf.len() as u32;
    buf.extend_from_slice(&strtab);
    let shstr_off = buf.len() as u32;
    buf.extend_from_slice(shstr);
    let shoff = buf.len() as u32;

    let push_sh = |b: &mut Vec<u8>,
                   name: u32,
                   ty: u32,
                   flags: u32,
                   addr: u32,
                   off: u32,
                   sz: u32,
                   link: u32,
                   info: u32,
                   entsize: u32| {
        let mut sh = [0u8; 40];
        sh[0..4].copy_from_slice(&name.to_le_bytes());
        sh[4..8].copy_from_slice(&ty.to_le_bytes());
        sh[8..12].copy_from_slice(&flags.to_le_bytes());
        sh[12..16].copy_from_slice(&addr.to_le_bytes());
        sh[16..20].copy_from_slice(&off.to_le_bytes());
        sh[20..24].copy_from_slice(&sz.to_le_bytes());
        sh[24..28].copy_from_slice(&link.to_le_bytes());
        sh[28..32].copy_from_slice(&info.to_le_bytes());
        sh[36..40].copy_from_slice(&entsize.to_le_bytes());
        b.extend_from_slice(&sh);
    };

    push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    push_sh(
        &mut buf,
        sh_text_name,
        SHT_PROGBITS,
        SHF_EXECINSTR | 2,
        base_addr,
        text_off,
        text.len() as u32,
        0,
        0,
        0,
    );
    push_sh(
        &mut buf,
        sh_sym_name,
        SHT_SYMTAB,
        0,
        0,
        sym_off,
        symtab.len() as u32,
        3,
        1,
        16,
    );
    push_sh(
        &mut buf,
        sh_str_name,
        SHT_STRTAB,
        0,
        0,
        str_off,
        strtab.len() as u32,
        0,
        0,
        0,
    );
    push_sh(
        &mut buf,
        sh_shstr_name,
        SHT_STRTAB,
        0,
        0,
        shstr_off,
        shstr.len() as u32,
        0,
        0,
        0,
    );

    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 1;
    buf[5] = 1;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&2u16.to_le_bytes());
    buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[32..36].copy_from_slice(&shoff.to_le_bytes());
    buf[40..42].copy_from_slice(&52u16.to_le_bytes());
    buf[46..48].copy_from_slice(&40u16.to_le_bytes());
    buf[48..50].copy_from_slice(&5u16.to_le_bytes());
    buf[50..52].copy_from_slice(&4u16.to_le_bytes());
    buf
}

#[test]
fn test_cli_help_prints_to_stdout_and_exits_zero() {
    for flag in ["--help", "-h"] {
        let out = Command::new(bin_path()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.is_empty(), "expected empty stderr, got: {stderr}");
        assert!(
            stdout.contains("Usage: rustauto-stack-analyzer"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("--config"), "stdout={stdout}");
        assert!(stdout.contains("--strict"), "stdout={stdout}");
        assert!(stdout.lines().count() > 5, "expected multi-line help");
    }
}

#[test]
fn test_cli_invalid_arguments_exit_two_with_specific_errors() {
    let cases: &[(&[&str], &str)] = &[
        (&[], "missing required <elf32>"),
        (
            &["dummy.elf", "--unknown-flag"],
            "unknown flag '--unknown-flag'",
        ),
        (&["dummy.elf", "--entry"], "missing value for --entry"),
        (&["dummy.elf", "--isr", "foo"], "invalid --isr value 'foo'"),
        (
            &["dummy.elf", "--max-stack", "abc"],
            "invalid --max-stack value 'abc'",
        ),
        (
            &["dummy.elf", "extra.elf"],
            "unexpected positional argument 'extra.elf'",
        ),
    ];

    for (args, expected_substr) in cases {
        let out = Command::new(bin_path()).args(*args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "args={args:?}, stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_substr),
            "args={args:?}: expected '{expected_substr}' in stderr:\n{stderr}"
        );
    }
}

#[test]
fn test_cli_missing_symbols_fail_fast_with_exit_one() {
    let elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 16, 0x00, 0x90]),
        ("isr_low", &[0x20, 32, 0x00, 0x90]),
        ("cb_target", &[0x00, 0x90]),
    ]);
    let elf_path = temp_file_path("missing_syms", "elf");
    let cfg_path = temp_file_path("missing_syms", "json");
    fs::write(&elf_path, &elf).unwrap();
    fs::write(
        &cfg_path,
        r#"{
            "entries": ["rust_mian"],
            "isrs": [{"symbol": "isr_lo", "priority": 2}],
            "indirect_calls": {"missing_caller": ["cb_targt"]},
            "stack_overrides": {"missing_override": 64}
        }"#,
    )
    .unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&cfg_path);

    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("rust_mian"), "stderr={stderr}");
    assert!(stderr.contains("rust_main"), "stderr={stderr}");
    assert!(stderr.contains("isr_lo"), "stderr={stderr}");
    assert!(stderr.contains("isr_low"), "stderr={stderr}");
    assert!(stderr.contains("missing_caller"), "stderr={stderr}");
    assert!(stderr.contains("cb_targt"), "stderr={stderr}");
    assert!(stderr.contains("cb_target"), "stderr={stderr}");
    assert!(stderr.contains("missing_override"), "stderr={stderr}");
}

#[test]
fn test_cli_malformed_indirect_calls_file_reports_line_number_and_exits_one() {
    let elf = build_tricore_elf(&[("rust_main", &[0x20, 16, 0x00, 0x90])]);
    let elf_path = temp_file_path("malformed_ind", "elf");
    let ind_path = temp_file_path("malformed_ind", "txt");
    fs::write(&elf_path, &elf).unwrap();
    fs::write(&ind_path, "# valid comment\n\nnot_a_valid_line\n").unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--indirect-calls")
        .arg(&ind_path)
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&ind_path);

    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("line 3"), "stderr={stderr}");
    assert!(stderr.contains("missing ':'"), "stderr={stderr}");
}

#[test]
fn test_cli_strict_failure_names_recursive_sccs_and_unresolved_indirect_callers() {
    // rec_a calls rec_b (+4), rec_b calls rec_a (-4), dispatch_fn has `calli a3`.
    let elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 16, 0x00, 0x90]),
        ("rec_a", &[0x6D, 0x00, 0x02, 0x00]),
        ("rec_b", &[0x6D, 0xFF, 0xFE, 0xFF]),
        ("dispatch_fn", &[0x2D, 0x03, 0x00, 0x00]),
    ]);
    let elf_path = temp_file_path("strict_fail", "elf");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);

    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert!(
        stdout.contains("recursive_scc=rec_a -> rec_b -> rec_a"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("unresolved_indirect_caller=dispatch_fn"),
        "stdout={stdout}"
    );
    assert!(
        stderr.contains("rec_a -> rec_b -> rec_a"),
        "stderr={stderr}"
    );
    assert!(stderr.contains("dispatch_fn"), "stderr={stderr}");
}

#[test]
fn test_cli_valid_json_report_schema_preserved() {
    let elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 16, 0x00, 0x90]),
        ("isr_low", &[0x20, 32, 0x00, 0x90]),
    ]);
    let elf_path = temp_file_path("json_ok", "elf");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_low:2")
        .arg("--json")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);

    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"arch\": \"tricore\""), "stdout={stdout}");
    assert!(
        stdout.contains("\"system_worst_stack_bytes\": 48"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("\"system_worst_csa_frames\": 1"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("\"isr_preemption_levels\""),
        "stdout={stdout}"
    );
}
