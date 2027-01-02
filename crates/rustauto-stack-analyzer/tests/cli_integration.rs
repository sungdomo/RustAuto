mod common;

use common::ElfBuilder;
use rustauto_elf::{EM_TRICORE, EM_V800};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-stack-analyzer")
}

fn temp_file_path(stem: &str, ext: &str) -> PathBuf {
    use std::sync::OnceLock;
    static ROOT: OnceLock<rustauto_targets::temp_fs::PrivateTempDir> = OnceLock::new();
    let root = ROOT.get_or_init(|| {
        rustauto_targets::temp_fs::PrivateTempDir::new("rustauto_stack_analyzer_test")
            .expect("create private stack-analyzer test temp dir")
    });
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    root.path().join(format!("{id}_{stem}.{ext}"))
}

fn build_tricore_elf(funcs: &[(&str, &[u8])]) -> Vec<u8> {
    let mut elf = ElfBuilder::new(EM_TRICORE);
    for &(name, code) in funcs {
        elf.add_func(name, code);
    }
    elf.build()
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
        assert!(stdout.contains("--csv"), "stdout={stdout}");
        assert!(stdout.contains("--sarif"), "stdout={stdout}");
        assert!(stdout.contains("Config schema"), "stdout={stdout}");
        for key in [
            "entries",
            "isrs",
            "indirect_calls",
            "stack_overrides",
            "max_stack",
            "max_csa",
            "strict",
        ] {
            assert!(
                stdout.contains(key),
                "expected config key '{key}' in --help output:\n{stdout}"
            );
        }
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
        (&["dummy.elf", "--csv"], "missing value for --csv"),
        (&["dummy.elf", "--sarif"], "missing value for --sarif"),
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
        stdout.contains("Recursive call cycles (1):"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("rec_a -> rec_b -> rec_a"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("Unresolved indirect callers (1): dispatch_fn"),
        "stdout={stdout}"
    );
    assert!(
        !stdout.contains("recursive_scc="),
        "expected plain-language label instead of raw recursive_scc=, stdout={stdout}"
    );
    assert!(
        stderr.contains("rec_a -> rec_b -> rec_a"),
        "stderr={stderr}"
    );
    assert!(stderr.contains("dispatch_fn"), "stderr={stderr}");
    assert!(
        stderr.contains(r#"{"indirect_calls": {"dispatch_fn": ["<callee>"]}}"#),
        "expected JSON indirect_calls hint in stderr, got: {stderr}"
    );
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

#[test]
fn cli_strict_rejects_unknown_and_prints_symbol() {
    let mut elf = ElfBuilder::new(EM_TRICORE);
    elf.add_func("rust_main", &[0x00, 0x90]); // Unknown frame
    let elf_path = temp_file_path("unknown", "elf");
    fs::write(&elf_path, elf.build()).unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);

    assert!(!out.status.success(), "expected non-zero exit code");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("rust_main"),
        "expected offending symbol name in stderr, got: {stderr}"
    );
    assert!(
        stderr.contains(r#"{"stack_overrides": {"rust_main": 64}}"#),
        "expected JSON stack_overrides hint in stderr, got: {stderr}"
    );
}

#[test]
fn cli_strict_rejects_dynamic_rh850_unless_overridden() {
    let mut elf = ElfBuilder::new(EM_V800);
    // sub r6, r3; jmp [lp]
    let sub_r6_r3: u16 = (3 << 11) | (0b001101 << 5) | 6;
    let mut code = Vec::new();
    code.extend_from_slice(&sub_r6_r3.to_le_bytes());
    code.extend_from_slice(&0x007Fu16.to_le_bytes());
    elf.add_func("dyn_worker", &code);
    let elf_path = temp_file_path("rh850_dyn", "elf");
    let cfg_path = temp_file_path("rh850_dyn", "json");
    fs::write(&elf_path, elf.build()).unwrap();

    let out_fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("dyn_worker")
        .arg("--strict")
        .output()
        .unwrap();
    assert!(!out_fail.status.success());
    let stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        stderr.contains("dyn_worker"),
        "expected dyn_worker in stderr, got: {stderr}"
    );
    assert!(
        stderr.contains(r#"{"stack_overrides": {"dyn_worker": 64}}"#),
        "expected JSON stack_overrides hint in stderr, got: {stderr}"
    );

    fs::write(
        &cfg_path,
        r#"{"entries":["dyn_worker"],"stack_overrides":{"dyn_worker":128},"strict":true}"#,
    )
    .unwrap();
    let out_ok = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&cfg_path);
    assert!(
        out_ok.status.success(),
        "expected success with stack_overrides, stderr: {}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
}

#[test]
fn cli_enforces_elf_budgets_and_writes_csv_and_sarif() {
    let mut elf = ElfBuilder::new(EM_TRICORE);
    elf.add_func("rust_main", &[0x20, 128, 0x00, 0x90]); // 128 B
    elf.add_func("isr_fast", &[0x20, 32, 0x00, 0x90]); // 32 B + 1 upper CSA
    elf.stack_sec_size = Some(64); // 128 > 64 -> fails automatically without --max-stack
    elf.csa_sec_size = Some(128); // 2 frames
    let elf_path = temp_file_path("budget", "elf");
    let csv_path = temp_file_path("budget", "csv");
    let sarif_path = temp_file_path("budget", "sarif");
    fs::write(&elf_path, elf.build()).unwrap();

    let out_fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_fast:4")
        .arg("--strict")
        .arg("--csv")
        .arg(&csv_path)
        .arg("--sarif")
        .arg(&sarif_path)
        .output()
        .unwrap();
    assert!(!out_fail.status.success());
    let stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(stderr.contains("stack budget exceeded"), "stderr: {stderr}");

    let csv = fs::read_to_string(&csv_path).unwrap();
    let sarif = fs::read_to_string(&sarif_path).unwrap();
    assert!(csv.contains("entry,rust_main,"));
    assert!(csv.contains("isr_level,isr_fast,4,"));
    assert!(csv.contains(",fail,"));
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("RUSTAUTO-STACK-005"));

    // Explicit --max-stack overrides ELF .stack budget
    let out_ok = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_fast:4")
        .arg("--max-stack")
        .arg("256")
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&csv_path);
    let _ = fs::remove_file(&sarif_path);
    assert!(
        out_ok.status.success(),
        "expected success with --max-stack override, stderr: {}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
}

#[test]
fn cli_version_writes_to_stdout_and_exits_zero() {
    for flag in ["-V", "--version"] {
        let out = Command::new(bin_path()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!(
                "rustauto-stack-analyzer {}",
                env!("CARGO_PKG_VERSION")
            )),
            "stdout={stdout}"
        );
    }
}

#[test]
fn cli_equals_flags_no_strict_and_double_dash_hyphen_elf() {
    // Build an ELF with an unknown frame so strict mode would fail.
    let mut elf = ElfBuilder::new(EM_TRICORE);
    elf.add_func("rust_main", &[0x00, 0x90]); // Unknown frame
    let _elf_dir_guard =
        rustauto_targets::temp_fs::PrivateTempDir::new("rustauto_stack_hyphen_test").unwrap();
    let elf_dir = _elf_dir_guard.path().to_path_buf();
    let elf_path = elf_dir.join("-weird.elf");
    let cfg_path = elf_dir.join("strict_cfg.json");
    fs::write(&elf_path, elf.build()).unwrap();
    fs::write(&cfg_path, r#"{"entries":["rust_main"],"strict":true}"#).unwrap();

    // Without --no-strict, config's strict: true causes failure.
    let out_strict = Command::new(bin_path())
        .current_dir(&elf_dir)
        .arg(format!("--config={}", cfg_path.display()))
        .arg("--max-stack=1024")
        .arg("--")
        .arg("-weird.elf")
        .output()
        .unwrap();
    assert_eq!(out_strict.status.code(), Some(1));

    // With --no-strict, config's strict: true is overridden and analysis succeeds.
    let out_no_strict = Command::new(bin_path())
        .current_dir(&elf_dir)
        .arg(format!("--config={}", cfg_path.display()))
        .arg("--max-stack=1024")
        .arg("--no-strict")
        .arg("--")
        .arg("-weird.elf")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&elf_dir);

    assert_eq!(
        out_no_strict.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_no_strict.stderr)
    );
    let stdout = String::from_utf8_lossy(&out_no_strict.stdout);
    assert!(
        stdout.contains("rustauto-stack-analyzer:"),
        "stdout={stdout}"
    );
}

#[test]
fn cli_multicore_split_ustack_istack_and_bounded_recursion() {
    // 1) Split USTACK0 (16 KB) / ISTACK0 (4 KB) with main=14 KB, ISR=3 KB -> exit 0
    //    and with ISR=5 KB -> exit 1 with ISTACK budget exceeded.
    let build_split_elf = |isr_bytes: u64| -> Vec<u8> {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x8000_4000;
        let m0 = eb.add_func("rust_main", &[0x00, 0x90]);
        let isr0 = eb.add_func("isr_tick", &[0x00, 0x90]);
        eb.add_stack_size(m0, 14 * 1024);
        eb.add_stack_size(isr0, isr_bytes);
        eb.add_abs_sym("__USTACK0_END", 0x7000_8000);
        eb.add_abs_sym("__USTACK0", 0x7000_8000 + 16 * 1024);
        eb.add_abs_sym("__ISTACK0_END", 0x7000_4000);
        eb.add_abs_sym("__ISTACK0", 0x7000_4000 + 4 * 1024);
        eb.add_abs_sym("__CSA0_BEGIN", 0x7000_0000);
        eb.add_abs_sym("__CSA0_END", 0x7000_2000);

        // .inttab_tc0 slot 2 -> J32 isr_tick
        let inttab_addr = 0x8000_2000u32;
        let slot_pc = inttab_addr + 2 * 32;
        let disp = ((isr0 as i64 - slot_pc as i64) >> 1) as u32 & 0xFF_FFFF;
        let mut inttab = vec![0u8; 3 * 32];
        inttab[2 * 32] = 0x1D;
        inttab[2 * 32 + 1] = ((disp >> 16) & 0xFF) as u8;
        inttab[2 * 32 + 2] = (disp & 0xFF) as u8;
        inttab[2 * 32 + 3] = ((disp >> 8) & 0xFF) as u8;
        eb.add_raw_section(common::RawSection {
            name: ".inttab_tc0".to_string(),
            sh_type: rustauto_elf::SHT_PROGBITS,
            sh_flags: 0x2 | rustauto_elf::SHF_EXECINSTR,
            sh_addr: inttab_addr,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: inttab,
        });
        eb.build()
    };

    let pass_elf = temp_file_path("split_pass", "elf");
    let fail_elf = temp_file_path("split_fail", "elf");
    fs::write(&pass_elf, build_split_elf(3 * 1024)).unwrap();
    fs::write(&fail_elf, build_split_elf(5 * 1024)).unwrap();

    // No --entry or --isr flags needed!
    let out_pass = Command::new(bin_path())
        .arg(&pass_elf)
        .arg("--strict")
        .output()
        .unwrap();
    let out_fail = Command::new(bin_path())
        .arg(&fail_elf)
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&pass_elf);
    let _ = fs::remove_file(&fail_elf);

    assert_eq!(
        out_pass.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_pass.stderr)
    );
    let pass_stdout = String::from_utf8_lossy(&out_pass.stdout);
    assert!(
        pass_stdout.contains("core=cpu0 ustack=14336/16384 B (pass) istack=3072/4096 B (pass)"),
        "stdout={pass_stdout}"
    );

    assert_eq!(out_fail.status.code(), Some(1));
    let fail_stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        fail_stderr.contains("ISTACK budget exceeded for cpu0: 5120 B > 4096 B"),
        "stderr={fail_stderr}"
    );

    // 2) Bounded recursion passes --strict via --config.
    let mut rec_eb = ElfBuilder::new(EM_TRICORE);
    rec_eb.text_base = 0x1000;
    let rec_addr = rec_eb.add_func("fact", &[0x6D, 0x00, 0x00, 0x00, 0x00, 0x90]); // self call
    rec_eb.add_stack_size(rec_addr, 32);
    let rec_elf = temp_file_path("bounded_rec", "elf");
    let rec_cfg = temp_file_path("bounded_rec", "json");
    fs::write(&rec_elf, rec_eb.build()).unwrap();
    fs::write(
        &rec_cfg,
        r#"{"entries":["fact"],"recursion_bounds":{"fact":4},"strict":true}"#,
    )
    .unwrap();

    let out_rec = Command::new(bin_path())
        .arg(&rec_elf)
        .arg("--config")
        .arg(&rec_cfg)
        .arg("--json")
        .output()
        .unwrap();
    let _ = fs::remove_file(&rec_elf);
    let _ = fs::remove_file(&rec_cfg);

    assert_eq!(
        out_rec.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_rec.stderr)
    );
    let rec_stdout = String::from_utf8_lossy(&out_rec.stdout);
    assert!(
        rec_stdout.contains("\"strict_passed\": true"),
        "stdout={rec_stdout}"
    );
    assert!(
        rec_stdout.contains("\"worst_stack_bytes\": 128"),
        "stdout={rec_stdout}"
    );
}

#[test]
fn test_cli_config_unknown_key_and_type_mismatch_diagnostics() {
    let elf = build_tricore_elf(&[("rust_main", &[0x20, 16, 0x00, 0x90])]);
    let elf_path = temp_file_path("cfg_diag", "elf");
    let bad_key_path = temp_file_path("cfg_bad_key", "json");
    let bad_type_path = temp_file_path("cfg_bad_type", "json");
    fs::write(&elf_path, &elf).unwrap();
    fs::write(&bad_key_path, r#"{"unknown_field": true}"#).unwrap();
    fs::write(&bad_type_path, r#"{"max_stack": "2048"}"#).unwrap();

    let out_key = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&bad_key_path)
        .output()
        .unwrap();
    let out_type = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&bad_type_path)
        .output()
        .unwrap();

    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&bad_key_path);
    let _ = fs::remove_file(&bad_type_path);

    assert_eq!(out_key.status.code(), Some(1));
    let key_stderr = String::from_utf8_lossy(&out_key.stderr);
    assert!(
        key_stderr.contains("unknown config key 'unknown_field'"),
        "stderr={key_stderr}"
    );
    for key in [
        "entries",
        "isrs",
        "indirect_calls",
        "stack_overrides",
        "max_stack",
        "max_csa",
        "strict",
    ] {
        assert!(
            key_stderr.contains(key),
            "expected valid key '{key}' in stderr={key_stderr}"
        );
    }

    assert_eq!(out_type.status.code(), Some(1));
    let type_stderr = String::from_utf8_lossy(&out_type.stderr);
    assert!(
        !type_stderr.contains("unknown config key"),
        "stderr={type_stderr}"
    );
    assert!(
        type_stderr
            .contains("config 'max_stack' must be a non-negative integer or null (got string)"),
        "stderr={type_stderr}"
    );
}

#[test]
fn test_cli_formatted_summary_output_with_and_without_budgets() {
    let elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 64, 0x00, 0x90]),
        ("isr_low", &[0x20, 32, 0x00, 0x90]),
    ]);
    let elf_path = temp_file_path("summary_fmt", "elf");
    fs::write(&elf_path, &elf).unwrap();

    // No budgets configured: prints (budget: none) and omits [PASS]/[FAIL].
    let out_none = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_low:2")
        .output()
        .unwrap();
    assert_eq!(out_none.status.code(), Some(0));
    let stdout_none = String::from_utf8_lossy(&out_none.stdout);
    assert!(
        stdout_none.contains("rustauto-stack-analyzer: tricore"),
        "stdout={stdout_none}"
    );
    assert!(stdout_none.contains("Summary:"), "stdout={stdout_none}");
    assert!(
        stdout_none.contains("System worst stack: 96 B (budget: none)"),
        "stdout={stdout_none}"
    );
    assert!(
        stdout_none.contains("System worst CSA:   1 frame (budget: none)"),
        "stdout={stdout_none}"
    );
    assert!(stdout_none.contains("Entries:"), "stdout={stdout_none}");
    assert!(stdout_none.contains("ISRs:"), "stdout={stdout_none}");
    assert!(
        stdout_none.contains("Issues:\n  none"),
        "stdout={stdout_none}"
    );
    assert!(!stdout_none.contains("[PASS]"), "stdout={stdout_none}");
    assert!(!stdout_none.contains("[FAIL]"), "stdout={stdout_none}");

    // Budgets passing: prints [PASS].
    let out_pass = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_low:2")
        .arg("--max-stack")
        .arg("256")
        .arg("--max-csa")
        .arg("4")
        .output()
        .unwrap();
    assert_eq!(out_pass.status.code(), Some(0));
    let stdout_pass = String::from_utf8_lossy(&out_pass.stdout);
    assert!(
        stdout_pass.contains("System worst stack: 96 B / 256 B [PASS]"),
        "stdout={stdout_pass}"
    );
    assert!(
        stdout_pass.contains("System worst CSA:   1 frame / 4 frames [PASS]"),
        "stdout={stdout_pass}"
    );

    // Budget failing: prints [FAIL] and exits 1.
    let out_fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_low:2")
        .arg("--max-stack")
        .arg("64")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    assert_eq!(out_fail.status.code(), Some(1));
    let stdout_fail = String::from_utf8_lossy(&out_fail.stdout);
    assert!(
        stdout_fail.contains("System worst stack: 96 B / 64 B [FAIL]"),
        "stdout={stdout_fail}"
    );
}

fn encode_tricore_rel24(op: u8, pc: u32, target: u32) -> [u8; 4] {
    let disp = (target.wrapping_sub(pc) as i32) >> 1;
    let disp_u = (disp as u32) & 0x00FF_FFFF;
    let word = ((disp_u & 0xFFFF) << 16) | (((disp_u >> 16) & 0xFF) << 8) | (op as u32);
    word.to_le_bytes()
}

fn encode_tricore_abs24(opcode: u8, target: u32) -> [u8; 4] {
    let seg = (target >> 28) & 0xF;
    let off = (target >> 1) & 0xF_FFFF;
    let d24 = (seg << 20) | off;
    let b1 = ((d24 >> 16) & 0xFF) as u8;
    let b2 = (d24 & 0xFF) as u8;
    let b3 = ((d24 >> 8) & 0xFF) as u8;
    [opcode, b1, b2, b3]
}

#[test]
fn cli_single_core_tricore_traps_enforce_budgets_and_render_sarif_csv() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_1000;

    let main_addr = eb.add_func("rust_main", &[0x00, 0x90]);
    let isr_addr = eb.add_func("isr_low", &[0x00, 0x90]);
    let trap_bus_addr = 0x8000_1004u32;
    let trap_helper_addr = trap_bus_addr + 6;
    let mut trap_bus_code = encode_tricore_rel24(0x6D, trap_bus_addr, trap_helper_addr).to_vec();
    trap_bus_code.extend_from_slice(&[0x00, 0x90]);
    assert_eq!(
        eb.add_func("trap_bus_handler", &trap_bus_code),
        trap_bus_addr
    );
    assert_eq!(eb.add_func("trap_helper", &[0x00, 0x90]), trap_helper_addr);

    eb.add_stack_size(main_addr, 64);
    eb.add_stack_size(isr_addr, 32);
    eb.add_stack_size(trap_bus_addr, 80);
    eb.add_stack_size(trap_helper_addr, 48);

    let traptab_addr = 0x8000_0100u32;
    let mut traptab = vec![0u8; 8 * 32];
    traptab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, trap_bus_addr));
    eb.add_raw_section(common::RawSection {
        name: ".traptab".to_string(),
        sh_type: rustauto_elf::SHT_PROGBITS,
        sh_flags: rustauto_elf::test_support::SHF_ALLOC | rustauto_elf::SHF_EXECINSTR,
        sh_addr: traptab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: traptab,
    });

    let elf = eb.build();
    let elf_path = temp_file_path("single_core_traps_cli", "elf");
    let sarif_path = temp_file_path("single_core_traps_cli", "sarif");
    let csv_path = temp_file_path("single_core_traps_cli", "csv");
    fs::write(&elf_path, &elf).unwrap();

    // 1. No ISRs, traps push system totals (192 B, 2 CSA) over budget (160 B, 1 CSA).
    let out_trap_only = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--max-stack")
        .arg("160")
        .arg("--max-csa")
        .arg("1")
        .arg("--sarif")
        .arg(&sarif_path)
        .arg("--csv")
        .arg(&csv_path)
        .output()
        .unwrap();
    assert_eq!(out_trap_only.status.code(), Some(1));
    let stderr_trap = String::from_utf8_lossy(&out_trap_only.stderr);
    assert!(
        stderr_trap
            .contains("system stack budget exceeded (entries + trap handlers): 192 B > 160 B"),
        "stderr={stderr_trap}"
    );
    assert!(
        stderr_trap.contains("system CSA budget exceeded (entries + trap handlers): 2 > 1"),
        "stderr={stderr_trap}"
    );

    let sarif = fs::read_to_string(&sarif_path).unwrap();
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-005\""),
        "sarif={sarif}"
    );
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-006\""),
        "sarif={sarif}"
    );
    assert!(sarif.contains("entries + trap handlers"), "sarif={sarif}");

    let csv = fs::read_to_string(&csv_path).unwrap();
    let trap_row = csv
        .lines()
        .find(|l| l.starts_with("trap,trap_bus_handler,"))
        .expect("missing trap CSV row");
    assert!(
        trap_row.ends_with(",fail,trap_bus_handler -> trap_helper"),
        "trap_row={trap_row}"
    );

    // 2. With ISR + trap: system totals (224 B, 3 CSA) exceed budget (200 B, 2 CSA).
    let out_isr_trap = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--isr")
        .arg("isr_low:2")
        .arg("--max-stack")
        .arg("200")
        .arg("--max-csa")
        .arg("2")
        .output()
        .unwrap();
    assert_eq!(out_isr_trap.status.code(), Some(1));
    let stderr_isr_trap = String::from_utf8_lossy(&out_isr_trap.stderr);
    assert!(
        stderr_isr_trap.contains(
            "system stack budget exceeded (entries + ISR preemption + trap handlers): 224 B > 200 B"
        ),
        "stderr={stderr_isr_trap}"
    );
    assert!(
        stderr_isr_trap.contains(
            "system CSA budget exceeded (entries + ISR preemption + trap handlers): 3 > 2"
        ),
        "stderr={stderr_isr_trap}"
    );

    // 3. Sufficient budgets pass cleanly with exit code 0.
    let out_pass = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--isr")
        .arg("isr_low:2")
        .arg("--max-stack")
        .arg("224")
        .arg("--max-csa")
        .arg("3")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&sarif_path);
    let _ = fs::remove_file(&csv_path);
    assert_eq!(
        out_pass.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_pass.stderr)
    );
}

#[test]
fn cli_rh850_multicore_pe_vectors_and_unified_stack_budget() {
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    eb.stack_sec_size = Some(400);

    let m0 = eb.add_func("rust_main", &[0x7F, 0x00]);
    let m1 = eb.add_func("rust_main_pe1", &[0x7F, 0x00]);
    let trap1 = eb.add_func("syserr_handler", &[0x7F, 0x00]);
    let isr0 = eb.add_func("can_isr", &[0x7F, 0x00]);
    let isr1 = eb.add_func("timer_isr", &[0x7F, 0x00]);
    eb.add_stack_size(m0, 160);
    eb.add_stack_size(m1, 128);
    eb.add_stack_size(trap1, 64);
    eb.add_stack_size(isr0, 120);
    eb.add_stack_size(isr1, 120);

    // .vectortable slot 1 -> jr disp22 syserr_handler
    let vtab_addr = 0x0000_0000u32;
    let mut vtab = vec![0u8; 32 * 16];
    let disp = (trap1 as i64 - (vtab_addr + 16) as i64) as u32 & 0x3F_FFFE;
    let hw0: u16 = 0x0780 | ((disp >> 16) as u16 & 0x3F);
    let hw1: u16 = (disp & 0xFFFF) as u16;
    vtab[16..18].copy_from_slice(&hw0.to_le_bytes());
    vtab[18..20].copy_from_slice(&hw1.to_le_bytes());
    eb.add_raw_section(common::RawSection {
        name: ".vectortable".to_string(),
        sh_type: rustauto_elf::SHT_PROGBITS,
        sh_flags: 0x2 | rustauto_elf::SHF_EXECINSTR,
        sh_addr: vtab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vtab,
    });

    // .eiint_table: ch 2 -> can_isr, ch 7 -> timer_isr
    let mut eiint = vec![0u8; 16 * 4];
    eiint[2 * 4..2 * 4 + 4].copy_from_slice(&isr0.to_le_bytes());
    eiint[7 * 4..7 * 4 + 4].copy_from_slice(&isr1.to_le_bytes());
    eb.add_raw_section(common::RawSection {
        name: ".eiint_table".to_string(),
        sh_type: rustauto_elf::SHT_PROGBITS,
        sh_flags: 0x2,
        sh_addr: 0x0000_0400,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: eiint,
    });

    let elf_path = temp_file_path("rh850_multipe", "elf");
    let cfg_path = temp_file_path("rh850_multipe", "json");
    fs::write(&elf_path, eb.build()).unwrap();
    fs::write(
        &cfg_path,
        r#"{
            "isr_cores": {
                "can_isr": "pe0",
                "timer_isr": "pe1"
            }
        }"#,
    )
    .unwrap();

    // Without config: pe0 = 160 + 240 + 64 = 464 > 400 -> exit 1
    let out_fail = Command::new(bin_path()).arg(&elf_path).output().unwrap();
    assert_eq!(out_fail.status.code(), Some(1));
    let stdout_fail = String::from_utf8_lossy(&out_fail.stdout);
    let stderr_fail = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        stdout_fail.contains("core=pe0 stack=464/400 B (fail)"),
        "stdout={stdout_fail}"
    );
    assert!(
        stderr_fail.contains("stack budget exceeded for pe0: 464 B > 400 B"),
        "stderr={stderr_fail}"
    );

    // With config binding ISRs per PE: pe0 = 344 <= 400, pe1 = 312 <= 400 -> exit 0
    let out_pass = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&cfg_path);

    assert_eq!(
        out_pass.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_pass.stderr)
    );
    let stdout_pass = String::from_utf8_lossy(&out_pass.stdout);
    assert!(
        stdout_pass.contains("core=pe0 stack=344/400 B (pass)"),
        "stdout={stdout_pass}"
    );
    assert!(
        stdout_pass.contains("core=pe1 stack=312/400 B (pass)"),
        "stdout={stdout_pass}"
    );
}

#[test]
fn cli_diff_elf_vs_elf_and_critical_chain_regression() {
    // old.elf: rust_main (sub.a a10, 16; call path_a [+4]) -> path_a (sub.a a10, 32; ret)
    // new.elf: rust_main (sub.a a10, 16; call path_b [+4]) -> path_b (sub.a a10, 96; svlcx; ret)
    // TriCore: sub.a a10, 16 = [0x20, 0x10], call +6 (offset 2 -> addr+8) = [0x6D, 0x00, 0x03, 0x00], ret = [0x00, 0x90]
    let old_elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 16, 0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]),
        ("path_a", &[0x20, 32, 0x00, 0x90]),
    ]);
    let new_elf = build_tricore_elf(&[
        ("rust_main", &[0x20, 16, 0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]),
        ("path_b", &[0x0D, 0x00, 0x00, 0x02, 0x20, 96, 0x00, 0x90]),
    ]);

    let old_path = temp_file_path("diff_old", "elf");
    let new_path = temp_file_path("diff_new", "elf");
    let json_path = temp_file_path("diff_out", "json");
    let csv_path = temp_file_path("diff_out", "csv");
    let sarif_path = temp_file_path("diff_out", "sarif");
    fs::write(&old_path, &old_elf).unwrap();
    fs::write(&new_path, &new_elf).unwrap();

    let out = Command::new(bin_path())
        .arg("diff")
        .arg(&old_path)
        .arg(&new_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--json-out")
        .arg(&json_path)
        .arg("--csv")
        .arg(&csv_path)
        .arg("--sarif")
        .arg(&sarif_path)
        .output()
        .unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("System worst stack: 48 B -> 112 B (+64 B)"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("old chain: rust_main -> path_a"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("new chain: rust_main -> path_b"),
        "stdout={stdout}"
    );
    assert!(stdout.contains("[added] path_b"), "stdout={stdout}");
    assert!(stdout.contains("[removed] path_a"), "stdout={stdout}");

    let json = fs::read_to_string(&json_path).unwrap();
    assert!(json.contains("\"mode\": \"diff\""), "json={json}");
    assert!(json.contains("\"delta_stack_bytes\": 64"), "json={json}");
    assert!(json.contains("\"chain_changed\": true"), "json={json}");

    let csv = fs::read_to_string(&csv_path).unwrap();
    assert!(csv.contains("rust_main -> path_a"), "csv={csv}");
    assert!(csv.contains("rust_main -> path_b"), "csv={csv}");

    let sarif = fs::read_to_string(&sarif_path).unwrap();
    assert!(sarif.contains("\"version\": \"2.1.0\""), "sarif={sarif}");
    assert!(sarif.contains("RUSTAUTO-STACK-017"), "sarif={sarif}");

    let _ = fs::remove_file(&old_path);
    let _ = fs::remove_file(&new_path);
    let _ = fs::remove_file(&json_path);
    let _ = fs::remove_file(&csv_path);
    let _ = fs::remove_file(&sarif_path);
}

#[test]
fn cli_json_out_snapshot_and_baseline_diff_with_delta_gates() {
    let old_elf = build_tricore_elf(&[("rust_main", &[0x20, 32, 0x00, 0x90])]);
    let new_elf =
        build_tricore_elf(&[("rust_main", &[0x0D, 0x00, 0x00, 0x02, 0x20, 64, 0x00, 0x90])]);

    let old_path = temp_file_path("snap_old", "elf");
    let new_path = temp_file_path("snap_new", "elf");
    let snap_path = temp_file_path("snap_old", "json");
    let sarif_path = temp_file_path("snap_breach", "sarif");
    fs::write(&old_path, &old_elf).unwrap();
    fs::write(&new_path, &new_elf).unwrap();

    // 1. Save JSON snapshot while preserving human-readable stdout.
    let snap_out = Command::new(bin_path())
        .arg(&old_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--json-out")
        .arg(&snap_path)
        .output()
        .unwrap();
    assert_eq!(snap_out.status.code(), Some(0));
    let snap_stdout = String::from_utf8_lossy(&snap_out.stdout);
    assert!(snap_stdout.contains("Summary:"), "stdout={snap_stdout}");
    assert!(snap_path.is_file());

    // 2. Compare new ELF against JSON snapshot within delta limits -> exit 0.
    let pass_out = Command::new(bin_path())
        .arg(&new_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--baseline")
        .arg(&snap_path)
        .arg("--max-delta-stack")
        .arg("32")
        .arg("--max-delta-csa")
        .arg("1")
        .output()
        .unwrap();
    assert_eq!(
        pass_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&pass_out.stderr)
    );
    let pass_stdout = String::from_utf8_lossy(&pass_out.stdout);
    assert!(
        pass_stdout.contains("System worst stack: 32 B -> 64 B (+32 B) (max delta: +32 B) [PASS]"),
        "stdout={pass_stdout}"
    );

    // 3. Compare new ELF against JSON snapshot exceeding delta limits -> exit 1 + SARIF findings.
    let fail_out = Command::new(bin_path())
        .arg(&new_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--baseline")
        .arg(&snap_path)
        .arg("--max-delta-stack")
        .arg("16")
        .arg("--max-delta-csa")
        .arg("0")
        .arg("--sarif")
        .arg(&sarif_path)
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_stderr = String::from_utf8_lossy(&fail_out.stderr);
    assert!(
        fail_stderr.contains("system worst-case stack delta exceeded: +32 B > +16 B"),
        "stderr={fail_stderr}"
    );
    assert!(
        fail_stderr.contains("system worst-case CSA delta exceeded: +1 frames > +0 frames"),
        "stderr={fail_stderr}"
    );
    let sarif = fs::read_to_string(&sarif_path).unwrap();
    assert!(sarif.contains("RUSTAUTO-STACK-012"), "sarif={sarif}");
    assert!(sarif.contains("RUSTAUTO-STACK-013"), "sarif={sarif}");

    let _ = fs::remove_file(&old_path);
    let _ = fs::remove_file(&new_path);
    let _ = fs::remove_file(&snap_path);
    let _ = fs::remove_file(&sarif_path);
}

#[test]
fn cli_delta_gates_fail_closed_without_baseline_and_reject_ambiguous_diff_baseline() {
    let elf = build_tricore_elf(&[("rust_main", &[0x20, 16, 0x00, 0x90])]);
    let elf_path = temp_file_path("fail_closed", "elf");
    let cfg_path = temp_file_path("fail_closed_cfg", "json");
    fs::write(&elf_path, &elf).unwrap();
    fs::write(
        &cfg_path,
        r#"{"entries": ["rust_main"], "max_delta_stack": 16}"#,
    )
    .unwrap();

    // CLI --max-delta-stack without baseline -> exit 1.
    let out1 = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--max-delta-stack")
        .arg("16")
        .output()
        .unwrap();
    assert_eq!(out1.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out1.stderr).contains("without --baseline or 'diff <old> <new>'"),
        "stderr={}",
        String::from_utf8_lossy(&out1.stderr)
    );

    // Config max_delta_stack without baseline -> exit 1.
    let out2 = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out2.stderr).contains("without --baseline or 'diff <old> <new>'"),
        "stderr={}",
        String::from_utf8_lossy(&out2.stderr)
    );

    // Combining `diff` with `--baseline` -> exit 2.
    let out3 = Command::new(bin_path())
        .arg("diff")
        .arg(&elf_path)
        .arg(&elf_path)
        .arg("--baseline")
        .arg(&elf_path)
        .output()
        .unwrap();
    assert_eq!(out3.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out3.stderr)
            .contains("cannot combine 'diff <old> <new>' with --baseline"),
        "stderr={}",
        String::from_utf8_lossy(&out3.stderr)
    );

    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&cfg_path);
}

#[test]
fn cli_baseline_arch_mismatch_and_demangle_raw_symbol_matching() {
    let tc_elf = build_tricore_elf(&[("_RNvCs1234_7ecu_app4step", &[0x20, 32, 0x00, 0x90])]);
    let tc_elf2 = build_tricore_elf(&[("_RNvCs1234_7ecu_app4step", &[0x20, 48, 0x00, 0x90])]);
    let mut rh_eb = ElfBuilder::new(EM_V800);
    rh_eb.add_func("rust_main", &[0x7F, 0x00]);
    let rh_elf = rh_eb.build();

    let tc1_path = temp_file_path("arch_tc1", "elf");
    let tc2_path = temp_file_path("arch_tc2", "elf");
    let rh_path = temp_file_path("arch_rh", "elf");
    let snap_path = temp_file_path("arch_tc1", "json");
    fs::write(&tc1_path, &tc_elf).unwrap();
    fs::write(&tc2_path, &tc_elf2).unwrap();
    fs::write(&rh_path, &rh_elf).unwrap();

    // Architecture mismatch rejected with exit 1.
    let mismatch = Command::new(bin_path())
        .arg("diff")
        .arg(&tc1_path)
        .arg(&rh_path)
        .output()
        .unwrap();
    assert_eq!(mismatch.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&mismatch.stderr).contains("architecture mismatch"),
        "stderr={}",
        String::from_utf8_lossy(&mismatch.stderr)
    );

    // Save snapshot with --demangle + --json-out: snapshot stays raw so reload matches by raw symbol,
    // while diff with --demangle displays demangled names.
    let snap = Command::new(bin_path())
        .arg(&tc1_path)
        .arg("--entry")
        .arg("_RNvCs1234_7ecu_app4step")
        .arg("--demangle")
        .arg("--json-out")
        .arg(&snap_path)
        .output()
        .unwrap();
    assert_eq!(snap.status.code(), Some(0));

    let diff_out = Command::new(bin_path())
        .arg(&tc2_path)
        .arg("--entry")
        .arg("_RNvCs1234_7ecu_app4step")
        .arg("--baseline")
        .arg(&snap_path)
        .arg("--demangle")
        .output()
        .unwrap();
    assert_eq!(
        diff_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&diff_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&diff_out.stdout);
    assert!(
        stdout.contains("ecu_app::step [changed]: stack 32 B -> 48 B (+16 B)"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("[grown] ecu_app::step: 32 B -> 48 B (+16 B)"),
        "stdout={stdout}"
    );

    let _ = fs::remove_file(&tc1_path);
    let _ = fs::remove_file(&tc2_path);
    let _ = fs::remove_file(&rh_path);
    let _ = fs::remove_file(&snap_path);
}

#[test]
fn cli_multicore_config_delta_gates_pass_and_fail() {
    let build_mc = |c0_frame: u8, c1_frame: u8| {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.add_func("rust_main", &[0x20, c0_frame, 0x00, 0x90]);
        eb.add_func("rust_main_core1", &[0x20, c1_frame, 0x00, 0x90]);
        eb.build()
    };

    let old_path = temp_file_path("mc_delta_old", "elf");
    let new_path = temp_file_path("mc_delta_new", "elf");
    let cfg_pass = temp_file_path("mc_delta_pass", "json");
    let cfg_fail = temp_file_path("mc_delta_fail", "json");
    fs::write(&old_path, build_mc(32, 32)).unwrap();
    fs::write(&new_path, build_mc(64, 40)).unwrap();
    fs::write(
        &cfg_pass,
        r#"{
            "cores": {
                "0": {"max_delta_ustack_bytes": 32},
                "1": {"max_delta_ustack_bytes": 16}
            }
        }"#,
    )
    .unwrap();
    fs::write(
        &cfg_fail,
        r#"{
            "cores": {
                "0": {"max_delta_ustack_bytes": 16},
                "1": {"max_delta_ustack_bytes": 16}
            }
        }"#,
    )
    .unwrap();

    let out_pass = Command::new(bin_path())
        .arg("diff")
        .arg(&old_path)
        .arg(&new_path)
        .arg("--config")
        .arg(&cfg_pass)
        .output()
        .unwrap();
    assert_eq!(
        out_pass.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_pass.stderr)
    );

    let out_fail = Command::new(bin_path())
        .arg("diff")
        .arg(&old_path)
        .arg(&new_path)
        .arg("--config")
        .arg(&cfg_fail)
        .output()
        .unwrap();
    assert_eq!(out_fail.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        stderr.contains("USTACK delta exceeded for cpu0: +32 B > +16 B"),
        "stderr={stderr}"
    );

    let _ = fs::remove_file(&old_path);
    let _ = fs::remove_file(&new_path);
    let _ = fs::remove_file(&cfg_pass);
    let _ = fs::remove_file(&cfg_fail);
}
