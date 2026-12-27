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
    assert_eq!(out_empty.status.code(), Some(2));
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
    assert_eq!(out_corrupt.status.code(), Some(2));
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
