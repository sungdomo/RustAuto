use cargo_rustauto_cov::{PROF_RAW_MAGIC_32, PROF_RAW_VERSION};
use rustauto_targets::json::{JsonValue, parse_json};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_cargo-rustauto-cov")
}

fn make_valid_profraw() -> Vec<u8> {
    let mut payload = vec![0u8; 192];
    payload[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
    payload[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
    payload[24..32].copy_from_slice(&1u64.to_le_bytes());
    payload[40..48].copy_from_slice(&4u64.to_le_bytes());
    payload[56..64].copy_from_slice(&2u64.to_le_bytes());
    payload[72..80].copy_from_slice(&16u64.to_le_bytes());
    payload
}

fn write_executable(path: &Path, content: &str) {
    fs::write(path, content).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn create_mock_toolchain(root: &Path, mcdc_pct: &str) -> PathBuf {
    let bin_dir = root.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::create_dir_all(root.join("lib/rustlib")).unwrap();
    write_executable(&bin_dir.join("rustc"), "#!/bin/sh\nexit 0\n");

    // Mock llvm-profdata: record args to <out>.args and create <out> file.
    write_executable(
        &bin_dir.join("llvm-profdata"),
        r#"#!/bin/sh
set -eu
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then
    out="$a"
  fi
  prev="$a"
done
printf '%s\n' "$@" > "${out}.args"
printf 'MOCK_PROFDATA' > "$out"
"#,
    );

    // Mock llvm-cov: handles report, show --format=html, export --format=lcov, export --format=text.
    let llvm_cov_script = format!(
        r#"#!/bin/sh
set -eu
subcmd="$1"
shift
case "$subcmd" in
  report)
    printf 'Filename Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Missed Cover\n'
    printf 'TOTAL 7 0 100.00%% 1 0 100.00%% 7 0 100.00%% 6 0 100.00%% 3 0 {mcdc_pct}%%\n'
    ;;
  show)
    outdir=""
    for a in "$@"; do
      case "$a" in
        --output-dir=*) outdir="${{a#--output-dir=}}" ;;
      esac
    done
    mkdir -p "$outdir"
    printf '<html><body><h1>MC/DC Truth Table</h1><table><tr><th>Condition</th></tr></table></body></html>\n' > "$outdir/index.html"
    printf '%s\n' "$@" > "$outdir/show.args"
    ;;
  export)
    fmt=""
    for a in "$@"; do
      case "$a" in
        --format=*) fmt="${{a#--format=}}" ;;
      esac
    done
    if [ "$fmt" = "lcov" ]; then
      printf 'SF:tests/mcdc/mcdc_safety.rs\nDA:10,4\nBRDA:10,0,0,3\nBRDA:10,0,1,1\nend_of_record\n'
    else
      printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[{{"files":[{{"filename":"tests/mcdc/mcdc_safety.rs","segments":[[10,1,4,true,true,false]],"branches":[[10,8,10,21,3,1,0,0,4]],"summary":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":2,"covered":2,"notcovered":0,"percent":100.0}}}}}}],"totals":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":2,"covered":2,"notcovered":0,"percent":100.0}}}}}}]}}\n'
    fi
    ;;
  *)
    echo "unexpected llvm-cov subcmd: $subcmd" >&2
    exit 1
    ;;
esac
"#
    );
    write_executable(&bin_dir.join("llvm-cov"), &llvm_cov_script);
    root.to_path_buf()
}

#[test]
fn help_and_version_write_to_stdout_and_exit_zero() {
    for args in [
        &["-h"][..],
        &["--help"][..],
        &["rustauto-cov", "--help"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "args={args:?}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {args:?}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("Usage: cargo-rustauto-cov"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("--version"), "stdout={stdout}");
    }

    for args in [
        &["-V"][..],
        &["--version"][..],
        &["rustauto-cov", "--version"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "args={args:?}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {args:?}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!("cargo-rustauto-cov {}", env!("CARGO_PKG_VERSION"))),
            "stdout={stdout}"
        );
    }
}

#[test]
fn equals_syntax_accepted_and_invalid_args_exit_two_with_usage() {
    // Valid equals-style option followed by --help verifies parsing without running QEMU/Cargo.
    let out_ok = Command::new(bin_path())
        .args([
            "--target=tricore-tc162-unknown-none-eabi",
            "--min-mcdc=95.0",
            "--help",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_ok.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
    assert!(out_ok.stderr.is_empty());

    // Invalid option exits 2 with actionable error and usage hint on stderr.
    for args in [
        &["--bogus"][..],
        &["--target"][..],
        &["--json=true"][..],
        &["--runner=invalid"][..],
        &["--format=bogus"][..],
        &["--target-profile=bogus"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Usage:"), "args={args:?}, stderr={stderr}");
    }
}

#[test]
fn multi_profraw_and_audit_bundle_end_to_end() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_audit_bundle_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let tc_dir = create_mock_toolchain(&tmp.join("tc"), "100.00");
    let elf = tmp.join("app.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();

    let p_b = tmp.join("b_suite.profraw");
    let p_a = tmp.join("a_suite.profraw");
    fs::write(&p_b, make_valid_profraw()).unwrap();
    fs::write(&p_a, make_valid_profraw()).unwrap();

    let bundle_dir = tmp.join("bundle");
    let json_out = tmp.join("summary.json");
    let out = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            p_b.to_str().unwrap(),
            "--profraw",
            p_a.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out").to_str().unwrap(),
            "--audit-bundle",
            bundle_dir.to_str().unwrap(),
            "--ignore-filename-regex",
            "tests/ignored.*",
            "--min-mcdc",
            "100.0",
            "--json-out",
            json_out.to_str().unwrap(),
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

    // Verify deterministic lexical order passed to llvm-profdata merge -sparse
    let merge_args = fs::read_to_string(bundle_dir.join("coverage.profdata.args")).unwrap();
    let lines: Vec<&str> = merge_args.lines().collect();
    assert_eq!(lines[0], "merge");
    assert_eq!(lines[1], "-sparse");
    assert_eq!(lines[2], p_a.to_str().unwrap());
    assert_eq!(lines[3], p_b.to_str().unwrap());

    // Verify HTML, LCOV, LLVM JSON, Cobertura XML, and audit-manifest.json
    let html = fs::read_to_string(bundle_dir.join("html/index.html")).unwrap();
    assert!(html.contains("MC/DC Truth Table"));
    let show_args = fs::read_to_string(bundle_dir.join("html/show.args")).unwrap();
    assert!(show_args.contains("--show-mcdc"));
    assert!(show_args.contains("--show-branches=count"));
    assert!(show_args.contains("--ignore-filename-regex=tests/ignored.*"));

    let lcov = fs::read_to_string(bundle_dir.join("coverage.info")).unwrap();
    assert!(
        lcov.contains("SF:")
            && lcov.contains("DA:")
            && lcov.contains("BRDA:")
            && lcov.contains("end_of_record")
    );

    let llvm_json = fs::read_to_string(bundle_dir.join("coverage.llvm.json")).unwrap();
    assert!(parse_json(&llvm_json).is_ok());

    let cobertura = fs::read_to_string(bundle_dir.join("cobertura.xml")).unwrap();
    assert!(cobertura.contains("line-rate=\"1.000000\""));
    assert!(cobertura.contains("branch-rate=\"1.000000\""));

    let manifest_txt = fs::read_to_string(bundle_dir.join("audit-manifest.json")).unwrap();
    let manifest_val = parse_json(&manifest_txt).unwrap();
    let mobj = manifest_val.as_object().unwrap();
    assert_eq!(
        mobj.get("target_profile").and_then(JsonValue::as_str),
        Some("tc3xx")
    );
    assert_eq!(
        mobj.get("c_cpp_instrumentation")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mode"))
            .and_then(JsonValue::as_str),
        Some("external")
    );
    assert_eq!(
        mobj.get("profraw_inputs")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        mobj.get("verdict")
            .and_then(JsonValue::as_object)
            .and_then(|v| v.get("passed"))
            .and_then(JsonValue::as_bool),
        Some(true)
    );

    // Backward-compatible flat JSON report
    let flat_txt = fs::read_to_string(&json_out).unwrap();
    let flat_val = parse_json(&flat_txt).unwrap();
    let fobj = flat_val.as_object().unwrap();
    assert_eq!(fobj.get("passed").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(
        fobj.get("coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn profraw_dir_empty_and_corrupt_fail_before_llvm_profdata_and_threshold_failure_exits_one() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_errors_test");
    let _ = fs::remove_dir_all(&tmp);
    let empty_dir = tmp.join("empty");
    let corrupt_dir = tmp.join("corrupt");
    let valid_dir = tmp.join("valid");
    fs::create_dir_all(&empty_dir).unwrap();
    fs::create_dir_all(&corrupt_dir).unwrap();
    fs::create_dir_all(&valid_dir).unwrap();

    let elf = tmp.join("app.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();
    let tc_dir = create_mock_toolchain(&tmp.join("tc"), "66.67");

    // 1. Empty --profraw-dir fails with exit 2 before llvm-profdata
    let out_empty = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw-dir",
            empty_dir.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_empty").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_empty.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_empty.stderr).contains("no .profraw files found"),
        "stderr={}",
        String::from_utf8_lossy(&out_empty.stderr)
    );

    // 2. Corrupted .profraw header fails with exit 2 before llvm-profdata
    fs::write(corrupt_dir.join("bad.profraw"), vec![0xAAu8; 192]).unwrap();
    let out_corrupt = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw-dir",
            corrupt_dir.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_corrupt").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_corrupt.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_corrupt.stderr).contains("invalid LLVM Raw Profile magic"),
        "stderr={}",
        String::from_utf8_lossy(&out_corrupt.stderr)
    );
    assert!(!tmp.join("out_corrupt/coverage.profdata").exists());

    // 3. Valid --profraw-dir with --format lcov --format cobertura and 66.67% MC/DC exits 1
    fs::write(valid_dir.join("run1.profraw"), make_valid_profraw()).unwrap();
    let out_fail = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw-dir",
            valid_dir.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_fail").to_str().unwrap(),
            "--format",
            "lcov",
            "--format",
            "cobertura",
            "--min-mcdc",
            "100.0",
        ])
        .output()
        .unwrap();
    assert_eq!(out_fail.status.code(), Some(1));
    assert!(tmp.join("out_fail/coverage.info").is_file());
    assert!(tmp.join("out_fail/cobertura.xml").is_file());

    let _ = fs::remove_dir_all(&tmp);
}

fn make_minimal_elf32_with_sections_and_symbols(
    e_machine: u16,
    sections: &[&str],
    symbols: &[(&str, u32)],
) -> Vec<u8> {
    use rustauto_elf::test_support::{Elf32Builder, SectionSpec};

    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, e_machine);
    builder.with_symtab();
    for &name in sections {
        builder.add_section(SectionSpec::progbits(name, &[]));
    }
    for &(name, value) in symbols {
        builder.add_func_symbol(name, value, 4, 1);
    }
    builder.build()
}

#[test]
fn rh850_preflight_fails_before_cargo_and_allows_build_only_and_profraw() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_rh850_preflight_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Default RH850 invocation fails fast BEFORE Cargo runs (even with nonexistent manifest).
    let out_preflight = Command::new(bin_path())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--manifest-path",
            tmp.join("nonexistent/Cargo.toml").to_str().unwrap(),
            "--out-dir",
            tmp.join("never_created").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_preflight.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out_preflight.stderr);
    assert!(
        stderr.contains("upstream QEMU does not ship an RH850 CPU emulator"),
        "stderr={stderr}"
    );
    for flag in [
        "--runner winidea",
        "--profraw",
        "--profraw-dir",
        "--reassemble-chunks",
        "--build-only",
        "--qemu-bin <path>",
    ] {
        assert!(
            stderr.contains(flag),
            "expected '{flag}' in stderr:\n{stderr}"
        );
    }
    assert!(
        !tmp.join("never_created").exists(),
        "preflight should fail before creating out-dir or invoking Cargo"
    );

    // 2. RH850 with --build-only succeeds without triggering the QEMU preflight error.
    let rh_elf = tmp.join("rh850_app.elf");
    let rh_elf_bytes = make_minimal_elf32_with_sections_and_symbols(
        rustauto_elf::EM_V800,
        &[
            "__llvm_prf_names",
            "__llvm_prf_data",
            "__llvm_prf_cnts",
            "__llvm_prf_bits",
        ],
        &[("_halt", 0xFE00_0020), ("g_prof_buf", 0xFDE0_2000)],
    );
    fs::write(&rh_elf, &rh_elf_bytes).unwrap();
    let empty_home = tmp.join("empty_home");
    fs::create_dir_all(&empty_home).unwrap();
    let out_build_only = Command::new(bin_path())
        .current_dir(&tmp)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .args([
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--build-only",
            "--elf",
            rh_elf.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_build_only").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_build_only.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_build_only.stdout),
        String::from_utf8_lossy(&out_build_only.stderr)
    );

    // 3. RH850 with --profraw succeeds without triggering the QEMU preflight error.
    let tc_dir = create_mock_toolchain(&tmp.join("tc"), "100.00");
    let profraw = tmp.join("rh850.profraw");
    fs::write(&profraw, make_valid_profraw()).unwrap();
    let out_profraw = Command::new(bin_path())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--elf",
            rh_elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_profraw").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_profraw.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_profraw.stdout),
        String::from_utf8_lossy(&out_profraw.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn qemu_bin_failing_mock_exits_fast_with_stderr_and_missing_bin_prints_guidance() {
    use std::time::{Duration, Instant};

    let tmp = env::temp_dir().join("rustauto_cov_cli_qemu_diag_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let elf = tmp.join("app.elf");
    let elf_bytes = make_minimal_elf32_with_sections_and_symbols(
        rustauto_elf::EM_V800,
        &[
            "__llvm_prf_names",
            "__llvm_prf_data",
            "__llvm_prf_cnts",
            "__llvm_prf_bits",
        ],
        &[("_halt", 0xFE00_0020), ("g_prof_buf", 0xFDE0_2000)],
    );
    fs::write(&elf, &elf_bytes).unwrap();

    // 1. Failing mock script exits in < 250ms with non-zero exit status and stderr text.
    let mock_qemu = tmp.join("mock-qemu-fail.sh");
    write_executable(
        &mock_qemu,
        "#!/bin/sh\necho 'custom-qemu: invalid -M flag for rh850' >&2\nexit 19\n",
    );
    let tc_dir = create_mock_toolchain(&tmp.join("tc"), "100.00");
    let start = Instant::now();
    let out_fail = Command::new(bin_path())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--elf",
            elf.to_str().unwrap(),
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--qemu-bin",
            mock_qemu.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_fail").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let elapsed = start.elapsed();
    assert_eq!(out_fail.status.code(), Some(1));
    assert!(
        elapsed < Duration::from_millis(250),
        "expected failing mock QEMU to exit in <250ms, took {elapsed:?}"
    );
    let stderr_fail = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        stderr_fail.contains("19"),
        "expected exit code 19 in stderr:\n{stderr_fail}"
    );
    assert!(
        stderr_fail.contains("custom-qemu: invalid -M flag for rh850"),
        "expected mock stderr in output:\n{stderr_fail}"
    );

    // 2. Nonexistent --qemu-bin prints binary path and recovery guidance.
    let missing_bin = tmp.join("no-such-qemu-binary");
    let out_missing = Command::new(bin_path())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--elf",
            elf.to_str().unwrap(),
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--qemu-bin",
            missing_bin.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_missing").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(1));
    let stderr_missing = String::from_utf8_lossy(&out_missing.stderr);
    assert!(
        stderr_missing.contains(missing_bin.to_str().unwrap()),
        "expected missing binary path in stderr:\n{stderr_missing}"
    );
    assert!(
        stderr_missing.contains("--qemu-bin"),
        "expected recovery guidance in stderr:\n{stderr_missing}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn prefix_alias_env_precedence_and_fail_closed_outside_repo() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_discovery_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let empty_home = tmp.join("empty_home");
    let outside_dir = tmp.join("outside");
    fs::create_dir_all(&empty_home).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();

    let elf = tmp.join("app.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();
    let profraw = tmp.join("run.profraw");
    fs::write(&profraw, make_valid_profraw()).unwrap();

    // 1. Running outside the source tree with no configured toolchain fails closed with exit code 1.
    let out_missing = Command::new(bin_path())
        .current_dir(&outside_dir)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--out-dir",
            tmp.join("out_missing").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_missing.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&out_missing.stderr)
    );
    let stderr_missing = String::from_utf8_lossy(&out_missing.stderr);
    assert!(
        stderr_missing.contains("could not locate a RustAuto toolchain root"),
        "stderr={stderr_missing}"
    );
    assert!(
        stderr_missing.contains("RUSTAUTO_TOOLCHAIN_DIR"),
        "stderr={stderr_missing}"
    );

    // 2. --prefix alias resolves identically to --toolchain-dir.
    let tc_prefix = create_mock_toolchain(&tmp.join("tc_prefix"), "100.00");
    let out_prefix = Command::new(bin_path())
        .current_dir(&outside_dir)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--prefix",
            tc_prefix.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_prefix").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_prefix.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_prefix.stdout),
        String::from_utf8_lossy(&out_prefix.stderr)
    );

    // 3. RUSTAUTO_TOOLCHAIN_DIR beats RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
    let tc_pass = create_mock_toolchain(&tmp.join("tc_pass"), "100.00");
    let tc_fail = create_mock_toolchain(&tmp.join("tc_fail"), "50.00");
    let out_env_order = Command::new(bin_path())
        .current_dir(&outside_dir)
        .env("RUSTAUTO_TOOLCHAIN_DIR", &tc_pass)
        .env("RUSTAUTO_PREFIX", &tc_fail)
        .env("RUSTAUTO_TOOLCHAIN", &tc_fail)
        .env("HOME", &empty_home)
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--out-dir",
            tmp.join("out_env_order").to_str().unwrap(),
            "--min-mcdc",
            "100.0",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_env_order.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_env_order.stdout),
        String::from_utf8_lossy(&out_env_order.stderr)
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn zero_flag_rh850_config_triggers_preflight_in_project_and_workspace_member() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_zero_flag_rh850_test");
    let _ = fs::remove_dir_all(&tmp);
    let ws_root = tmp.join("ws");
    let member_dir = ws_root.join("crates").join("rh850-ecu");
    let outside_dir = tmp.join("outside");
    let empty_home = tmp.join("empty_home");
    fs::create_dir_all(ws_root.join(".cargo")).unwrap();
    fs::create_dir_all(&member_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();
    fs::create_dir_all(&empty_home).unwrap();

    fs::write(
        ws_root.join(".cargo/config.toml"),
        "[build]\ntarget = \"rh850-g4mh-unknown-none-eabi\"\n\n[target.rh850-g4mh-unknown-none-eabi]\nrustflags = [\"-C\", \"link-arg=-Tmemory.x\"]\n",
    )
    .unwrap();
    fs::write(member_dir.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

    // 1. Zero-flag invocation inside the project triggers RH850 preflight before Cargo runs.
    let out_dir_1 = tmp.join("never_created_1");
    let out_cwd = Command::new(bin_path())
        .current_dir(&ws_root)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_HOME")
        .env("HOME", &empty_home)
        .args(["--out-dir", out_dir_1.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out_cwd.status.code(), Some(1));
    let stderr_cwd = String::from_utf8_lossy(&out_cwd.stderr);
    assert!(
        stderr_cwd.contains("rh850-g4mh-unknown-none-eabi")
            && stderr_cwd.contains("upstream QEMU does not ship an RH850 CPU emulator"),
        "stderr={stderr_cwd}"
    );
    assert!(!out_dir_1.exists());

    // 2. Invocation from outside directory with --manifest-path inherits ancestor workspace config.
    let out_dir_2 = tmp.join("never_created_2");
    let out_manifest = Command::new(bin_path())
        .current_dir(&outside_dir)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CARGO_HOME")
        .env("HOME", &empty_home)
        .args([
            "--manifest-path",
            member_dir.join("Cargo.toml").to_str().unwrap(),
            "--out-dir",
            out_dir_2.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_manifest.status.code(), Some(1));
    let stderr_manifest = String::from_utf8_lossy(&out_manifest.stderr);
    assert!(
        stderr_manifest.contains("rh850-g4mh-unknown-none-eabi")
            && stderr_manifest.contains("upstream QEMU does not ship an RH850 CPU emulator"),
        "stderr={stderr_manifest}"
    );
    assert!(!out_dir_2.exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn gdb_runner_end_to_end_with_mock_tcp_server_and_env_target() {
    use cargo_rustauto_cov::encode_rsp_packet;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    fn read_pkt(r: &mut BufReader<std::net::TcpStream>) -> Option<String> {
        loop {
            let buf = r.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'$') {
                r.consume(pos + 1);
                break;
            }
            let len = buf.len();
            r.consume(len);
        }
        let mut payload = Vec::new();
        loop {
            let buf = r.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'#') {
                payload.extend_from_slice(&buf[..pos]);
                r.consume(pos + 1);
                break;
            }
            payload.extend_from_slice(buf);
            let len = buf.len();
            r.consume(len);
        }
        let mut csum = [0u8; 2];
        r.read_exact(&mut csum).ok()?;
        let _ = r.get_mut().write_all(b"+");
        Some(String::from_utf8_lossy(&payload).into_owned())
    }

    fn hex_lower(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }

    let tmp = env::temp_dir().join(format!("rustauto_cov_cli_gdb_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // 1. Missing --gdb-target and RUSTAUTO_GDB_TARGET fails preflight before creating out-dir.
    let never_dir = tmp.join("never_created");
    let out_missing = Command::new(bin_path())
        .env_remove("RUSTAUTO_GDB_TARGET")
        .args([
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--runner",
            "gdb",
            "--out-dir",
            never_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(1));
    let stderr_missing = String::from_utf8_lossy(&out_missing.stderr);
    assert!(
        stderr_missing.contains("--gdb-target") && stderr_missing.contains("RUSTAUTO_GDB_TARGET"),
        "stderr={stderr_missing}"
    );
    assert!(!never_dir.exists());

    // 2. End-to-end RH850 capture using RUSTAUTO_GDB_TARGET + mock TCP GDB server.
    let tc_dir = create_mock_toolchain(&tmp.join("toolchain"), "100.00");
    let halt_addr = 0xFE00_0020u32;
    let buf_addr = 0xFDE0_0400u32;
    let len_addr = 0xFDE0_0100u32;
    let elf_bytes = make_minimal_elf32_with_sections_and_symbols(
        rustauto_elf::EM_V800,
        &[
            "__llvm_prf_names",
            "__llvm_prf_data",
            "__llvm_prf_cnts",
            "__llvm_prf_bits",
        ],
        &[
            ("_halt", halt_addr),
            ("g_prof_buf", buf_addr),
            ("g_prof_len", len_addr),
        ],
    );
    let elf_path = tmp.join("rh850_app.elf");
    fs::write(&elf_path, &elf_bytes).unwrap();

    let profraw = make_valid_profraw();
    let srv_profraw = profraw.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let srv = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut r = BufReader::new(stream);
        let mut saw_z1 = false;
        let mut saw_z1_remove = false;
        let mut saw_detach = false;
        while let Some(pkt) = read_pkt(&mut r) {
            if pkt == format!("Z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("E01")).unwrap();
            } else if pkt == format!("Z1,{halt_addr:x},2") {
                saw_z1 = true;
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == "c" {
                r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
            } else if pkt == format!("z1,{halt_addr:x},2") {
                saw_z1_remove = true;
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if let Some(rest) = pkt.strip_prefix('m') {
                let (addr_hex, len_hex) = rest.split_once(',').unwrap();
                let req_addr = u32::from_str_radix(addr_hex, 16).unwrap();
                let req_len = usize::from_str_radix(len_hex, 16).unwrap();
                if req_addr == len_addr && req_len == 4 {
                    let reply = hex_lower(&(srv_profraw.len() as u32).to_le_bytes());
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                } else {
                    let off = (req_addr - buf_addr) as usize;
                    let reply = hex_lower(&srv_profraw[off..off + req_len]);
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                }
            } else if pkt == "D" {
                saw_detach = true;
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                break;
            }
        }
        (saw_z1, saw_z1_remove, saw_detach)
    });

    let out_dir = tmp.join("cov_out");
    let out = Command::new(bin_path())
        .env("RUSTAUTO_GDB_TARGET", addr.to_string())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--elf",
            elf_path.to_str().unwrap(),
            "--runner",
            "gdb",
            "--gdb-no-load",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    let (saw_z1, saw_z1_remove, saw_detach) = srv.join().unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(saw_z1, "expected Z1 hardware breakpoint fallback");
    assert!(saw_z1_remove, "expected z1 breakpoint removal before D");
    assert!(saw_detach, "expected D detach packet");

    let json = parse_json(&String::from_utf8_lossy(&out.stdout)).unwrap();
    let obj = json.as_object().unwrap();
    assert_eq!(obj.get("runner").and_then(JsonValue::as_str), Some("gdb"));
    assert_eq!(obj.get("passed"), Some(&JsonValue::Bool(true)));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn multi_elf_objects_forwarded_to_llvm_cov_and_recorded_in_reports_and_manifest() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_multi_elf_objects_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Custom mock toolchain that logs arguments passed to every llvm-cov subcommand.
    let tc_dir = tmp.join("tc");
    let bin_dir = tc_dir.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let log_dir = tmp.join("cov_logs");
    fs::create_dir_all(&log_dir).unwrap();

    write_executable(
        &bin_dir.join("llvm-profdata"),
        r#"#!/bin/sh
set -eu
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out="$a"; fi
  prev="$a"
done
printf 'MOCK_PROFDATA' > "$out"
"#,
    );

    let llvm_cov_script = format!(
        r#"#!/bin/sh
set -eu
subcmd="$1"
shift
log_dir="{log_dir}"
case "$subcmd" in
  report)
    printf '%s\n' "$@" > "$log_dir/report.args"
    printf 'Filename Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Missed Cover\n'
    printf 'core0.rs 4 0 100.00%% 1 0 100.00%% 4 0 100.00%% 4 0 100.00%% 2 0 100.00%%\n'
    printf 'core1.rs 3 0 100.00%% 1 0 100.00%% 3 0 100.00%% 2 0 100.00%% 1 0 100.00%%\n'
    printf 'TOTAL 7 0 100.00%% 2 0 100.00%% 7 0 100.00%% 6 0 100.00%% 3 0 100.00%%\n'
    ;;
  show)
    printf '%s\n' "$@" > "$log_dir/show.args"
    outdir=""
    for a in "$@"; do
      case "$a" in
        --output-dir=*) outdir="${{a#--output-dir=}}" ;;
      esac
    done
    mkdir -p "$outdir"
    printf '<html><body><h1>Multi-ELF MC/DC</h1></body></html>\n' > "$outdir/index.html"
    ;;
  export)
    fmt=""
    for a in "$@"; do
      case "$a" in
        --format=*) fmt="${{a#--format=}}" ;;
      esac
    done
    printf '%s\n' "$@" > "$log_dir/export_${{fmt}}.args"
    if [ "$fmt" = "lcov" ]; then
      printf 'SF:core0.rs\nDA:10,1\nend_of_record\nSF:core1.rs\nDA:20,1\nend_of_record\n'
    else
      printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[{{"files":[{{"filename":"core0.rs","segments":[[10,1,1,true,true,false]],"branches":[],"summary":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}},{{"filename":"core1.rs","segments":[[20,1,1,true,true,false]],"branches":[],"summary":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}],"totals":{{"lines":{{"count":2,"covered":2,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}]}}\n'
    fi
    ;;
  *)
    echo "unexpected llvm-cov subcmd: $subcmd" >&2
    exit 1
    ;;
esac
"#,
        log_dir = log_dir.display()
    );
    write_executable(&bin_dir.join("llvm-cov"), &llvm_cov_script);

    let primary_elf = tmp.join("core0.elf");
    let extra_elf_1 = tmp.join("core1.elf");
    let extra_elf_2 = tmp.join("bootloader.elf");
    let valid_elf_bytes = make_minimal_elf32_with_sections_and_symbols(
        rustauto_elf::EM_TRICORE,
        &["__llvm_covmap", "__llvm_prf_data"],
        &[("_halt", 0x7010_0010)],
    );
    fs::write(&primary_elf, &valid_elf_bytes).unwrap();
    fs::write(&extra_elf_1, &valid_elf_bytes).unwrap();
    fs::write(&extra_elf_2, &valid_elf_bytes).unwrap();

    let profraw = tmp.join("merged.profraw");
    fs::write(&profraw, make_valid_profraw()).unwrap();

    let bundle_dir = tmp.join("bundle");
    let json_out = tmp.join("report.json");
    let out = Command::new(bin_path())
        .args([
            "--elf",
            primary_elf.to_str().unwrap(),
            "--object",
            extra_elf_1.to_str().unwrap(),
            &format!("--object={}", extra_elf_2.display()),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out").to_str().unwrap(),
            "--audit-bundle",
            bundle_dir.to_str().unwrap(),
            "--json-out",
            json_out.to_str().unwrap(),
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

    // Every llvm-cov invocation must receive primary ELF plus `-object <extra1>` and `-object <extra2>`.
    for log_name in [
        "report.args",
        "show.args",
        "export_lcov.args",
        "export_text.args",
    ] {
        let content = fs::read_to_string(log_dir.join(log_name)).unwrap();
        let args: Vec<&str> = content.lines().collect();
        assert_eq!(
            args[0],
            primary_elf.to_str().unwrap(),
            "{log_name}: expected primary ELF first"
        );
        let obj_pairs: Vec<&str> = args
            .windows(2)
            .filter_map(|w| (w[0] == "-object").then_some(w[1]))
            .collect();
        assert_eq!(
            obj_pairs,
            vec![extra_elf_1.to_str().unwrap(), extra_elf_2.to_str().unwrap()],
            "{log_name}: expected both --object paths forwarded via -object, got args={args:?}"
        );
    }

    // Verify both audit-manifest.json and flat JSON report record `elf` and `objects`.
    let manifest_val =
        parse_json(&fs::read_to_string(bundle_dir.join("audit-manifest.json")).unwrap()).unwrap();
    let mobj = manifest_val.as_object().unwrap();
    assert_eq!(
        mobj.get("elf").and_then(JsonValue::as_str),
        Some(primary_elf.to_str().unwrap())
    );
    let m_objects: Vec<&str> = mobj
        .get("objects")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        m_objects,
        vec![extra_elf_1.to_str().unwrap(), extra_elf_2.to_str().unwrap()]
    );

    let report_val = parse_json(&fs::read_to_string(&json_out).unwrap()).unwrap();
    let robj = report_val.as_object().unwrap();
    assert_eq!(
        robj.get("elf").and_then(JsonValue::as_str),
        Some(primary_elf.to_str().unwrap())
    );
    let r_objects: Vec<&str> = robj
        .get("objects")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        r_objects,
        vec![extra_elf_1.to_str().unwrap(), extra_elf_2.to_str().unwrap()]
    );

    // Nonexistent --object and invalid (non-ELF32) --object must fail BEFORE invoking llvm-cov.
    let _ = fs::remove_file(log_dir.join("report.args"));
    let missing_obj = tmp.join("missing.elf");
    let out_missing = Command::new(bin_path())
        .args([
            "--elf",
            primary_elf.to_str().unwrap(),
            "--object",
            missing_obj.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_missing").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_missing.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_missing.stderr).contains("failed to read --object"),
        "stderr={}",
        String::from_utf8_lossy(&out_missing.stderr)
    );
    assert!(
        !log_dir.join("report.args").exists(),
        "llvm-cov must not be invoked when --object is missing"
    );

    let bad_obj = tmp.join("bad.elf");
    fs::write(&bad_obj, b"NOT_ELF").unwrap();
    let out_bad = Command::new(bin_path())
        .args([
            "--elf",
            primary_elf.to_str().unwrap(),
            "--object",
            bad_obj.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_bad").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_bad.stderr).contains("invalid ELF32 --object"),
        "stderr={}",
        String::from_utf8_lossy(&out_bad.stderr)
    );
    assert!(
        !log_dir.join("report.args").exists(),
        "llvm-cov must not be invoked when --object fails ELF32 validation"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_validates_object_elfs_once_and_does_not_reread_during_pipeline_export_or_audit() {
    use cargo_rustauto_cov::encode_rsp_packet;
    use rustauto_elf::test_support::{Elf32Builder, SectionSpec};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::Duration;

    fn read_pkt(r: &mut BufReader<std::net::TcpStream>) -> Option<String> {
        loop {
            let buf = r.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'$') {
                r.consume(pos + 1);
                break;
            }
            let len = buf.len();
            r.consume(len);
        }
        let mut payload = Vec::new();
        loop {
            let buf = r.fill_buf().ok()?;
            if buf.is_empty() {
                return None;
            }
            if let Some(pos) = buf.iter().position(|&b| b == b'#') {
                payload.extend_from_slice(&buf[..pos]);
                r.consume(pos + 1);
                break;
            }
            payload.extend_from_slice(buf);
            let len = buf.len();
            r.consume(len);
        }
        let mut csum = [0u8; 2];
        r.read_exact(&mut csum).ok()?;
        let _ = r.get_mut().write_all(b"+");
        Some(String::from_utf8_lossy(&payload).into_owned())
    }

    fn hex_lower(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }

    let tmp = env::temp_dir().join(format!(
        "rustauto_cov_cli_object_once_regression_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let tc_dir = create_mock_toolchain(&tmp.join("toolchain"), "100.00");
    let halt_addr = 0xFE00_0020u32;
    let buf_addr = 0xFDE0_0400u32;
    let len_addr = 0xFDE0_0100u32;
    let primary_bytes = make_minimal_elf32_with_sections_and_symbols(
        rustauto_elf::EM_V800,
        &[
            "__llvm_prf_names",
            "__llvm_prf_data",
            "__llvm_prf_cnts",
            "__llvm_prf_bits",
        ],
        &[
            ("_halt", halt_addr),
            ("g_prof_buf", buf_addr),
            ("g_prof_len", len_addr),
        ],
    );
    let primary_elf = tmp.join("primary.elf");
    fs::write(&primary_elf, &primary_bytes).unwrap();

    // Secondary --object ELF32 with a C translation unit in .debug_str and non-empty __llvm_covmap.
    let mut obj_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    obj_builder.add_section(SectionSpec::progbits("__llvm_covmap", &[1, 2, 3, 4]));
    obj_builder.add_section(SectionSpec::progbits(".debug_str", b"sensor_driver.c\0"));
    let obj_elf = tmp.join("core1_object.elf");
    fs::write(&obj_elf, obj_builder.build()).unwrap();

    let profraw = make_valid_profraw();
    let srv_profraw = profraw.clone();
    let obj_to_corrupt = obj_elf.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let srv = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut r = BufReader::new(stream);
        while let Some(pkt) = read_pkt(&mut r) {
            if pkt == format!("Z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == "c" {
                r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
            } else if pkt == format!("z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if let Some(rest) = pkt.strip_prefix('m') {
                let (addr_hex, len_hex) = rest.split_once(',').unwrap();
                let req_addr = u32::from_str_radix(addr_hex, 16).unwrap();
                let req_len = usize::from_str_radix(len_hex, 16).unwrap();
                if req_addr == len_addr && req_len == 4 {
                    let reply = hex_lower(&(srv_profraw.len() as u32).to_le_bytes());
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                } else {
                    let off = (req_addr - buf_addr) as usize;
                    let reply = hex_lower(&srv_profraw[off..off + req_len]);
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                }
            } else if pkt == "D" {
                // Initial --object validation has already completed before GDB capture started.
                // Overwrite the --object file with invalid non-ELF bytes so any subsequent
                // re-read during pipeline, export, or C/C++ audit fails immediately.
                fs::write(&obj_to_corrupt, b"CORRUPTED_AFTER_INITIAL_VALIDATION").unwrap();
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                break;
            }
        }
    });

    let bundle_dir = tmp.join("bundle");
    let out = Command::new(bin_path())
        .env("RUSTAUTO_GDB_TARGET", addr.to_string())
        .args([
            "--target",
            "rh850-g4mh-unknown-none-eabi",
            "--elf",
            primary_elf.to_str().unwrap(),
            "--object",
            obj_elf.to_str().unwrap(),
            "--runner",
            "gdb",
            "--gdb-no-load",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out").to_str().unwrap(),
            "--audit-bundle",
            bundle_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    srv.join().unwrap();

    assert_eq!(
        out.status.code(),
        Some(0),
        "CLI must not re-read --object after initial validation.\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // Verify audit-manifest.json preserved the C/C++ unit extracted during the single initial read.
    let manifest_txt = fs::read_to_string(bundle_dir.join("audit-manifest.json")).unwrap();
    let manifest_val = parse_json(&manifest_txt).unwrap();
    let detected: Vec<&str> = manifest_val
        .as_object()
        .unwrap()
        .get("c_cpp_instrumentation")
        .and_then(JsonValue::as_object)
        .and_then(|c| c.get("c_cpp_units_detected"))
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(detected, vec!["sensor_driver.c"]);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn max_profraw_bytes_cli_validation_rejects_out_of_range_with_exit_two() {
    for args in [
        &["--max-profraw-bytes", "127"][..],
        &["--max-profraw-bytes=0"][..],
        &["--max-profraw-bytes", "67108865"][..],
        &["--max-profraw-bytes=notanumber"][..],
    ] {
        let out = Command::new(bin_path()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("--max-profraw-bytes") && stderr.contains("Usage:"),
            "args={args:?}, stderr={stderr}"
        );
    }
}

fn create_mock_toolchain_with_partial_mcdc(root: &Path, source_filename: &str) -> PathBuf {
    let bin_dir = root.join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::create_dir_all(root.join("lib/rustlib")).unwrap();
    write_executable(&bin_dir.join("rustc"), "#!/bin/sh\nexit 0\n");
    write_executable(
        &bin_dir.join("llvm-profdata"),
        r#"#!/bin/sh
set -eu
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then
    out="$a"
  fi
  prev="$a"
done
printf 'MOCK_PROFDATA' > "$out"
"#,
    );

    let escaped_filename = rustauto_targets::json::escape_json_string(source_filename);
    let llvm_json = format!(
        r#"{{"type":"llvm.coverage.json.export","version":"3.1.0","data":[{{"files":[{{"filename":{escaped_filename},"segments":[[10,1,4,true,true,false],[11,1,2,true,true,false]],"branches":[[10,8,10,21,3,1,0,0,4]],"mcdc_records":[[10,8,10,63,0,0,0,0,5,[true,true,false]]],"summary":{{"lines":{{"count":2,"covered":2,"percent":100.0}},"branches":{{"count":2,"covered":2,"notcovered":0,"percent":100.0}},"mcdc":{{"count":3,"covered":2,"notcovered":1,"percent":66.67}}}}}}],"totals":{{"lines":{{"count":2,"covered":2,"percent":100.0}},"branches":{{"count":2,"covered":2,"notcovered":0,"percent":100.0}},"mcdc":{{"count":3,"covered":2,"notcovered":1,"percent":66.67}}}}}}]}}"#
    );
    let llvm_cov_script = format!(
        r#"#!/bin/sh
set -eu
subcmd="$1"
shift
case "$subcmd" in
  report)
    printf 'Filename Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Missed Cover\n'
    printf 'TOTAL 7 0 100.00%% 1 0 100.00%% 2 0 100.00%% 2 0 100.00%% 3 1 66.67%%\n'
    ;;
  show)
    outdir=""
    for a in "$@"; do
      case "$a" in
        --output-dir=*) outdir="${{a#--output-dir=}}" ;;
      esac
    done
    mkdir -p "$outdir"
    printf '<html><body>MC/DC</body></html>\n' > "$outdir/index.html"
    ;;
  export)
    fmt=""
    for a in "$@"; do
      case "$a" in
        --format=*) fmt="${{a#--format=}}" ;;
      esac
    done
    if [ "$fmt" = "lcov" ]; then
      printf 'SF:src/fault_handler.rs\nDA:10,4\nend_of_record\n'
    else
      printf '%s\n' '{llvm_json}'
    fi
    ;;
  *)
    echo "unexpected llvm-cov subcmd: $subcmd" >&2
    exit 1
    ;;
esac
"#
    );
    write_executable(&bin_dir.join("llvm-cov"), &llvm_cov_script);
    root.to_path_buf()
}

#[test]
fn justifications_waiver_passes_default_mcdc_gate_and_writes_audit_bundle_and_waiver_register() {
    let tmp = env::temp_dir().join("rustauto_cov_cli_waiver_pass_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    // Offline path: source file does not exist on host filesystem.
    let tc_dir = create_mock_toolchain_with_partial_mcdc(
        &tmp.join("tc"),
        "/offline/build/src/fault_handler.rs",
    );
    let elf = tmp.join("app.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();
    let profraw = tmp.join("run.profraw");
    fs::write(&profraw, make_valid_profraw()).unwrap();

    // 1. Without --justifications, default --min-mcdc 100.0 fails (raw 66.67%).
    let out_no_waiver = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_no_waiver").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_no_waiver.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_no_waiver.stderr).contains("66.67%"),
        "stderr={}",
        String::from_utf8_lossy(&out_no_waiver.stderr)
    );

    // 2. With valid approved --justifications waiver and offline source_anchor:
    //    - Without --allow-unverified-offline-anchors, must fail closed.
    //    - With --allow-unverified-offline-anchors, default --min-mcdc 100.0 passes!
    let waiver_path = tmp.join("waivers.json");
    fs::write(
        &waiver_path,
        r#"{
          "schema_version": 1,
          "waivers": [
            {
              "id": "WAIVER-FAULT-001",
              "file": "src/fault_handler.rs",
              "line_start": 10,
              "line_end": 10,
              "kind": "mcdc_condition",
              "condition_index": 2,
              "source_anchor": "if hw_fault && !safe_state",
              "category": "hardware_fault",
              "rationale": "Hardware ECC double-bit fault cannot trigger under QEMU.",
              "author": "alice@safety.example",
              "reviewer": "bob@assessor.example",
              "approval_date": "2027-01-01",
              "approved": true,
              "status": "approved"
            }
          ]
        }"#,
    )
    .unwrap();

    let out_offline_blocked = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_offline_blocked").to_str().unwrap(),
            "--justifications",
            waiver_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_offline_blocked.status.code(), Some(1));
    let blocked_stderr = String::from_utf8_lossy(&out_offline_blocked.stderr);
    assert!(
        blocked_stderr.contains("WAIVER-FAULT-001")
            && blocked_stderr.contains("--allow-unverified-offline-anchors"),
        "expected fail-closed offline anchor diagnostic, got:\n{blocked_stderr}"
    );

    let bundle_dir = tmp.join("bundle");
    let json_out = tmp.join("report.json");
    let out_pass = Command::new(bin_path())
        .args([
            "--elf",
            elf.to_str().unwrap(),
            "--profraw",
            profraw.to_str().unwrap(),
            "--runner",
            "none",
            "--toolchain-dir",
            tc_dir.to_str().unwrap(),
            "--out-dir",
            tmp.join("out_pass").to_str().unwrap(),
            "--justifications",
            waiver_path.to_str().unwrap(),
            "--allow-unverified-offline-anchors",
            "--audit-bundle",
            bundle_dir.to_str().unwrap(),
            "--json-out",
            json_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out_pass.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_pass.stdout),
        String::from_utf8_lossy(&out_pass.stderr)
    );

    let stdout = String::from_utf8_lossy(&out_pass.stdout);
    assert!(
        stdout.contains("100.00% adjusted") && stdout.contains("raw 66.67%"),
        "expected both raw and adjusted MC/DC in stdout:\n{stdout}"
    );

    // Verify CoverageReport JSON preserves raw coverage and reports adjusted coverage + waivers.
    let rep_val = parse_json(&fs::read_to_string(&json_out).unwrap()).unwrap();
    let robj = rep_val.as_object().unwrap();
    assert_eq!(robj.get("passed").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(
        robj.get("coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(66.67)
    );
    assert_eq!(
        robj.get("adjusted_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );

    // Verify audit-manifest.json contains raw coverage, adjusted coverage, and waiver register.
    let manifest_val =
        parse_json(&fs::read_to_string(bundle_dir.join("audit-manifest.json")).unwrap()).unwrap();
    let mobj = manifest_val.as_object().unwrap();
    assert_eq!(
        mobj.get("coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(66.67)
    );
    assert_eq!(
        mobj.get("adjusted_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );
    let m_entries = mobj
        .get("waivers")
        .and_then(JsonValue::as_object)
        .and_then(|w| w.get("entries"))
        .and_then(JsonValue::as_array)
        .unwrap();
    assert_eq!(m_entries.len(), 1);
    let first_entry = m_entries[0].as_object().unwrap();
    assert_eq!(
        first_entry.get("id").and_then(JsonValue::as_str),
        Some("WAIVER-FAULT-001")
    );
    assert_eq!(
        first_entry.get("reviewer").and_then(JsonValue::as_str),
        Some("bob@assessor.example")
    );
    assert_eq!(
        first_entry
            .get("source_anchor_status")
            .and_then(JsonValue::as_str),
        Some("unverified_offline")
    );

    // Verify standalone waiver-register.json in audit bundle.
    let reg_path = bundle_dir.join("waiver-register.json");
    assert!(reg_path.is_file(), "waiver-register.json must be written");
    let reg_val = parse_json(&fs::read_to_string(&reg_path).unwrap()).unwrap();
    let reg_obj = reg_val.as_object().unwrap();
    assert_eq!(
        reg_obj
            .get("raw_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(66.67)
    );
    assert_eq!(
        reg_obj
            .get("adjusted_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );
    assert_eq!(
        reg_obj
            .get("waivers")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        1
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn justifications_fail_closed_on_unapproved_empty_rationale_duplicate_already_covered_and_drifted_anchor()
 {
    let tmp = env::temp_dir().join("rustauto_cov_cli_waiver_fail_test");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let src_file = tmp.join("fault_handler.rs");
    let mut src_lines = vec!["// padding"; 9];
    src_lines.push("if sensor_ok && !hw_fault && mode_active {");
    src_lines.push("    return true;");
    fs::write(&src_file, src_lines.join("\n")).unwrap();

    let tc_dir =
        create_mock_toolchain_with_partial_mcdc(&tmp.join("tc"), src_file.to_str().unwrap());
    let elf = tmp.join("app.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();
    let profraw = tmp.join("run.profraw");
    fs::write(&profraw, make_valid_profraw()).unwrap();

    let cases: &[(&str, &str, &str)] = &[
        (
            "unapproved",
            "W-UNAPPROVED",
            r#"{"schema_version":1,"waivers":[{"id":"W-UNAPPROVED","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"category":"defensive_code","rationale":"Needs review","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":false,"status":"approved"}]}"#,
        ),
        (
            "empty_rationale",
            "W-EMPTY-RAT",
            r#"{"schema_version":1,"waivers":[{"id":"W-EMPTY-RAT","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"category":"defensive_code","rationale":"   ","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":true,"status":"approved"}]}"#,
        ),
        (
            "duplicate_id",
            "W-DUP-ID",
            r#"{"schema_version":1,"waivers":[{"id":"W-DUP-ID","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"category":"defensive_code","rationale":"A","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":true,"status":"approved"},{"id":"W-DUP-ID","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"category":"defensive_code","rationale":"B","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":true,"status":"approved"}]}"#,
        ),
        (
            "already_covered",
            "W-COVERED",
            r#"{"schema_version":1,"waivers":[{"id":"W-COVERED","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":0,"category":"defensive_code","rationale":"Already covered condition","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":true,"status":"approved"}]}"#,
        ),
        (
            "drifted_anchor",
            "W-STALE-ANCHOR",
            r#"{"schema_version":1,"waivers":[{"id":"W-STALE-ANCHOR","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"source_anchor":"if refactored_expression","category":"defensive_code","rationale":"Drifted after refactor","author":"alice","reviewer":"bob","approval_date":"2027-01-01","approved":true,"status":"approved"}]}"#,
        ),
        (
            "expired_waiver",
            "W-EXPIRED",
            r#"{"schema_version":1,"waivers":[{"id":"W-EXPIRED","file":"fault_handler.rs","line_start":10,"line_end":10,"kind":"mcdc_condition","condition_index":2,"category":"defensive_code","rationale":"Temporary waiver","author":"alice","reviewer":"bob","approval_date":"2020-01-01","expires_on":"2020-06-01","approved":true,"status":"approved"}]}"#,
        ),
    ];

    for (name, expected_id, json_body) in cases {
        let wpath = tmp.join(format!("{name}.json"));
        fs::write(&wpath, json_body).unwrap();
        let out = Command::new(bin_path())
            .args([
                "--elf",
                elf.to_str().unwrap(),
                "--profraw",
                profraw.to_str().unwrap(),
                "--runner",
                "none",
                "--toolchain-dir",
                tc_dir.to_str().unwrap(),
                "--out-dir",
                tmp.join(format!("out_{name}")).to_str().unwrap(),
                "--justifications",
                wpath.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "case={name} expected exit 1, stdout={}\nstderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(expected_id),
            "case={name} stderr must name waiver ID '{expected_id}', got:\n{stderr}"
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}
