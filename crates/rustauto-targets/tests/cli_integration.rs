use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

fn targets_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-targets")
}

fn safety_check_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-safety-check")
}

fn self_test_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-self-test")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .unwrap()
}

#[test]
fn rustauto_targets_help_and_version_stdout_exit_zero() {
    for flag in ["-h", "--help"] {
        let out = Command::new(targets_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("Usage: rustauto-targets"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("--root"), "stdout={stdout}");
        assert!(stdout.contains("--version"), "stdout={stdout}");
    }

    for flag in ["-V", "--version"] {
        let out = Command::new(targets_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!("rustauto-targets {}", env!("CARGO_PKG_VERSION"))),
            "stdout={stdout}"
        );
    }
}

#[test]
fn rustauto_targets_equals_root_and_invalid_args() {
    let root = repo_root();
    let root_arg = format!("--root={}", root.display());
    let outside_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "targets_equals_root")
            .unwrap();
    let outside = outside_guard.path();

    // Passing --root=<path> works even when cwd is outside the repository.
    let out = Command::new(targets_bin())
        .current_dir(outside)
        .args(["check", &root_arg])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Parity check passed"),
        "stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );

    // Invalid invocations exit 2 with error and usage hint on stderr.
    for args in [
        &[][..],
        &["bogus"][..],
        &["check", "--unknown"][..],
        &["check", "--root"][..],
    ] {
        let out = Command::new(targets_bin()).args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Usage:"), "args={args:?}, stderr={stderr}");
    }
}

fn run_command_retry_etxtbsy(cmd: &mut Command) -> Output {
    for attempt in 0..20 {
        match cmd.output() {
            Ok(out) => return out,
            Err(err) if err.kind() == ErrorKind::ExecutableFileBusy && attempt < 19 => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("failed to run command {cmd:?}: {err}"),
        }
    }
    unreachable!("loop returns or panics on final attempt")
}

#[test]
fn relocated_rustauto_targets_discovers_repo_root_at_runtime() {
    let bin_dir_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "relocated_bin").unwrap();
    let bin_dir = bin_dir_guard.path();
    let relocated_bin = bin_dir.join(
        Path::new(targets_bin())
            .file_name()
            .expect("binary filename"),
    );
    if fs::hard_link(targets_bin(), &relocated_bin).is_err() {
        fs::copy(targets_bin(), &relocated_bin).unwrap();
    }

    // Run relocated binary from a nested directory inside the repo checkout.
    let nested_cwd = repo_root().join("crates").join("rustauto-targets");
    let out_inside = run_command_retry_etxtbsy(
        Command::new(&relocated_bin)
            .current_dir(&nested_cwd)
            .arg("check"),
    );
    assert_eq!(
        out_inside.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_inside.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_inside.stdout).contains("Parity check passed"),
        "stdout={}",
        String::from_utf8_lossy(&out_inside.stdout)
    );

    // Run relocated binary from outside any repo checkout -> clear error, exit 1.
    let out_outside = run_command_retry_etxtbsy(
        Command::new(&relocated_bin)
            .current_dir(bin_dir)
            .arg("check"),
    );
    assert_eq!(out_outside.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out_outside.stderr);
    assert!(
        stderr.contains("could not locate RustAuto repository root"),
        "stderr={stderr}"
    );
}

#[test]
fn rustauto_safety_check_help_version_and_trailing_arg_rejection() {
    for flag in ["-h", "--help"] {
        let out = Command::new(safety_check_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("rustauto-safety-check"), "stdout={stdout}");
        assert!(stdout.contains("--check-specs"), "stdout={stdout}");
    }

    for flag in ["-V", "--version"] {
        let out = Command::new(safety_check_bin()).arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "flag={flag}");
        assert!(
            out.stderr.is_empty(),
            "expected empty stderr for {flag}, got: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains(&format!(
                "rustauto-safety-check {}",
                env!("CARGO_PKG_VERSION")
            )),
            "stdout={stdout}"
        );
    }

    // Trailing argument after --help must exit 2 and NOT try to execute `--help` as rustc.
    let out_extra = Command::new(safety_check_bin())
        .args(["--help", "extra"])
        .output()
        .unwrap();
    assert_eq!(out_extra.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out_extra.stderr);
    assert!(
        stderr.contains("unexpected argument 'extra'"),
        "stderr={stderr}"
    );
    assert!(
        !stderr.contains("failed to invoke"),
        "must not fall through to run_wrapper: stderr={stderr}"
    );

    // No args must exit 2 with usage hint on stderr.
    let out_empty = Command::new(safety_check_bin()).output().unwrap();
    assert_eq!(out_empty.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out_empty.stderr).contains("Usage:"),
        "stderr={}",
        String::from_utf8_lossy(&out_empty.stderr)
    );
}

#[test]
fn rustauto_safety_check_check_specs_help_and_equals_flags() {
    let out_help = Command::new(safety_check_bin())
        .args(["--check-specs", "--help"])
        .output()
        .unwrap();
    assert_eq!(out_help.status.code(), Some(0));
    assert!(
        out_help.stderr.is_empty(),
        "stderr={}",
        String::from_utf8_lossy(&out_help.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_help.stdout).contains("--check-specs"),
        "stdout={}",
        String::from_utf8_lossy(&out_help.stdout)
    );

    let root = repo_root();
    let targets_arg = format!("--targets-dir={}", root.join("targets").display());
    let patch_arg = format!(
        "--patch={}",
        root.join("patches")
            .join("rust-1.101-rustauto.patch")
            .display()
    );
    let out_ok = Command::new(safety_check_bin())
        .args(["--check-specs", &targets_arg, &patch_arg])
        .output()
        .unwrap();
    assert_eq!(
        out_ok.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out_ok.stdout).contains("verified"),
        "stdout={}",
        String::from_utf8_lossy(&out_ok.stdout)
    );

    let out_bad = Command::new(safety_check_bin())
        .args(["--check-specs", "--bogus"])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(2));
}

#[test]
fn rustauto_safety_check_wrapper_forwards_rustc_flags_untouched() {
    // Invoke rustauto-safety-check in RUSTC_WRAPPER mode with `rustc --version`.
    // It must forward `--version` to `rustc` rather than printing rustauto-safety-check's version.
    let out = Command::new(safety_check_bin())
        .args(["rustc", "--version"])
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
        stdout.starts_with("rustc "),
        "expected rustc version output, got: {stdout}"
    );
}

#[cfg(unix)]
fn write_executable(path: &Path, content: &str) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

#[cfg(unix)]
const MOCK_ELF_COMPILER_SH: &str = r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then
    out="$arg"
    prev=""
    continue
  fi
  if [ "$arg" = "-o" ]; then
    prev="-o"
  fi
done
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\064\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#;

#[cfg(unix)]
const MOCK_SBOM_SPDX_JSON: &str = r#"{
  "SPDXID": "SPDXRef-DOCUMENT",
  "creationInfo": {
    "created": "2026-01-01T00:00:00Z",
    "creators": [
      "Tool: rustauto-package-release-0.4.0",
      "Organization: RustAuto"
    ],
    "licenseListVersion": "3.24"
  },
  "dataLicense": "CC0-1.0",
  "documentDescribes": ["SPDXRef-Package-RustAuto"],
  "documentNamespace": "https://github.com/sungdomo/RustAuto/spdx/rustauto-0.4.0-linux-x86_64-1767225600",
  "files": [],
  "name": "rustauto-0.4.0-linux-x86_64",
  "packages": [
    {
      "SPDXID": "SPDXRef-Package-RustAuto",
      "copyrightText": "NOASSERTION",
      "downloadLocation": "https://github.com/sungdomo/RustAuto",
      "filesAnalyzed": false,
      "licenseConcluded": "Apache-2.0 OR MIT",
      "licenseDeclared": "Apache-2.0 OR MIT",
      "name": "RustAuto",
      "versionInfo": "0.4.0"
    }
  ],
  "relationships": [],
  "spdxVersion": "SPDX-2.3"
}
"#;

#[cfg(unix)]
const MOCK_BINDGEN_SH: &str = r#"#!/bin/sh
if [ -z "${LIBCLANG_PATH:-}" ]; then
  echo "bindgen: missing LIBCLANG_PATH" >&2
  exit 1
fi
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then
    out="$arg"
    prev=""
    continue
  fi
  if [ "$arg" = "--output" ]; then
    prev="--output"
  fi
done
if [ -n "$out" ]; then
  printf 'pub struct FfiSmoke { pub value: u32 }\nunsafe extern "C" { pub fn ffi_smoke_add(); }\n' > "$out"
fi
exit 0
"#;

#[cfg(unix)]
const MOCK_CBINDGEN_SH: &str = r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--output" ]; then
    out="$arg"
    prev=""
    continue
  fi
  if [ "$arg" = "--output" ]; then
    prev="--output"
  fi
done
if [ -n "$out" ]; then
  printf 'typedef struct SwcSample { uint32_t value; } SwcSample;\nuint32_t swc_eval(const SwcSample *sample);\n' > "$out"
fi
exit 0
"#;

#[cfg(unix)]
fn create_mock_toolchain_prefix(root: &Path) {
    use rustauto_targets::ValidationProfile;
    use rustauto_targets::catalog::TARGET_CATALOG;
    use rustauto_targets::self_test::{
        REQUIRED_BINARIES, REQUIRED_CLANG_MULTILIB_FILES, REQUIRED_CLANG_MULTILIBS,
        REQUIRED_LIBEXEC_BINARIES, REQUIRED_LIBS, REQUIRED_NOSTD_RLIBS, REQUIRED_RUST_SRC_FILES,
    };
    use rustauto_targets::sha256::sha256_file;

    let mut manifest_files: Vec<String> = Vec::new();

    for bin in REQUIRED_BINARIES {
        let rel = format!("bin/{bin}");
        let p = root.join(&rel);
        let script = match *bin {
            "rustc" | "clang" | "clang++" | "lld" => MOCK_ELF_COMPILER_SH,
            "bindgen" => MOCK_BINDGEN_SH,
            "cbindgen" => MOCK_CBINDGEN_SH,
            _ => "#!/bin/sh\nexit 0\n",
        };
        write_executable(&p, script);
        manifest_files.push(rel);
    }

    for lib in REQUIRED_LIBS {
        let rel = format!("lib/{lib}");
        let p = root.join(&rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"ELF-libclang-stub").unwrap();
        manifest_files.push(rel);
    }

    for libexec_bin in REQUIRED_LIBEXEC_BINARIES {
        let rel = format!("libexec/{libexec_bin}");
        let p = root.join(&rel);
        write_executable(&p, "#!/bin/sh\nexit 0\n");
        manifest_files.push(rel);
    }

    for entry in TARGET_CATALOG {
        let lib_rel_dir = format!("lib/rustlib/{}/lib", entry.triple);
        let lib_dir = root.join(&lib_rel_dir);
        fs::create_dir_all(&lib_dir).unwrap();
        match entry.validation_profile {
            ValidationProfile::SafetyNoStd => {
                for rlib in REQUIRED_NOSTD_RLIBS {
                    let rel = format!("{lib_rel_dir}/{rlib}");
                    fs::write(root.join(&rel), b"rlib-stub").unwrap();
                    manifest_files.push(rel);
                }
                let hal = if entry.triple.starts_with("tricore-") {
                    "librustauto_tricore.rlib"
                } else {
                    "librustauto_rh850.rlib"
                };
                let hal_rel = format!("{lib_rel_dir}/{hal}");
                fs::write(root.join(&hal_rel), b"hal-stub").unwrap();
                manifest_files.push(hal_rel);
            }
            ValidationProfile::StdUnwind => {
                let rel = format!("{lib_rel_dir}/libstd-0000000000000000.rlib");
                fs::write(root.join(&rel), b"std-rlib-stub").unwrap();
                manifest_files.push(rel);
            }
        }
    }

    for rel_src in REQUIRED_RUST_SRC_FILES {
        let rel = format!("lib/rustlib/src/rust/library/{rel_src}");
        let p = root.join(&rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"// rust-src stub\n").unwrap();
        manifest_files.push(rel);
    }

    // Stage QEMU-only default.ld for tc162 to verify the diagnostic warning.
    let tc162_ld_rel = "lib/rustlib/tricore-tc162-unknown-none-eabi/lib/default.ld";
    fs::write(
        root.join(tc162_ld_rel),
        "/* QEMU tricore_testboard */\nMEMORY { DSPR0 : ORIGIN = 0xD0000000, LENGTH = 240K }\n",
    )
    .unwrap();
    manifest_files.push(tc162_ld_rel.to_string());

    let rt_root = root.join("lib/clang-runtimes");
    fs::create_dir_all(&rt_root).unwrap();
    let yaml_rel = "lib/clang-runtimes/multilib.yaml";
    fs::write(root.join(yaml_rel), "MultilibVersion: 1.0\n").unwrap();
    manifest_files.push(yaml_rel.to_string());

    for profile in REQUIRED_CLANG_MULTILIBS {
        for f in REQUIRED_CLANG_MULTILIB_FILES {
            let rel = format!("lib/clang-runtimes/{profile}/{f}");
            let p = root.join(&rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"clang-rt-stub").unwrap();
            manifest_files.push(rel);
        }
    }

    let sbom_rel = "SBOM.spdx.json";
    fs::write(root.join(sbom_rel), MOCK_SBOM_SPDX_JSON).unwrap();
    manifest_files.push(sbom_rel.to_string());

    manifest_files.sort();
    let mut manifest_content = String::new();
    for rel in &manifest_files {
        let digest = sha256_file(&root.join(rel)).unwrap();
        manifest_content.push_str(&format!("{digest}  ./{rel}\n"));
    }
    fs::write(root.join("MANIFEST.sha256"), manifest_content).unwrap();
}

#[test]
#[cfg(unix)]
fn rustauto_self_test_clean_prefix_json_and_failure_codes() {
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::self_test::{
        EXIT_BINARY_FAILURE, EXIT_CLANG_RUNTIME_FAILURE, EXIT_MANIFEST_FAILURE,
        EXIT_RUSTUP_FAILURE, EXIT_SYSROOT_FAILURE,
    };

    let prefix_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "self_test_clean").unwrap();
    let prefix = prefix_guard.path().to_path_buf();
    create_mock_toolchain_prefix(&prefix);

    // 1. Clean prefix passes with exit 0 and emits QEMU-only tc162 warning.
    let out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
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
    assert!(
        stdout.contains("Result: PASS (exit code 0)"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("tricore-tc162-unknown-none-eabi")
            && stdout.contains("bsp/tricore-tc3xx/README.md"),
        "expected QEMU-only tc162 warning, got: {stdout}"
    );

    // 2. --json emits valid deterministic JSON.
    let json_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(json_out.status.code(), Some(0));
    let json_str = String::from_utf8_lossy(&json_out.stdout);
    let parsed = parse_json(&json_str).expect("valid self-test JSON");
    let obj = parsed.as_object().unwrap();
    assert_eq!(obj.get("passed").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(obj.get("exit_code").and_then(JsonValue::as_i64), Some(0));

    // 3. Requested nonexistent --rustup-toolchain exits 14.
    let rustup_fail = Command::new(self_test_bin())
        .args([
            "--prefix",
            prefix.to_str().unwrap(),
            "--rustup-toolchain",
            "definitely-nonexistent-rustauto-link-99999",
        ])
        .output()
        .unwrap();
    assert_eq!(rustup_fail.status.code(), Some(EXIT_RUSTUP_FAILURE));

    // 4. Corrupting a staged binary exits 13 (MANIFEST.sha256 mismatch).
    let rustc_path = prefix.join("bin/rustc");
    fs::write(&rustc_path, "#!/bin/sh\n# corrupted\nexit 0\n").unwrap();
    let corrupt_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        corrupt_out.status.code(),
        Some(EXIT_MANIFEST_FAILURE),
        "stdout={}",
        String::from_utf8_lossy(&corrupt_out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&corrupt_out.stdout).contains("SHA-256 mismatch"),
        "stdout={}",
        String::from_utf8_lossy(&corrupt_out.stdout)
    );

    // 5. Deleting a Clang multilib runtime (RH850 CC-RH or TriCore EABI) exits 12.
    let ccrh_libc = prefix.join("lib/clang-runtimes/rh850/g3m-ccrh/lib/libc.a");
    let ccrh_libc_bytes = fs::read(&ccrh_libc).unwrap();
    fs::remove_file(&ccrh_libc).unwrap();
    let ccrh_rt_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        ccrh_rt_out.status.code(),
        Some(EXIT_CLANG_RUNTIME_FAILURE),
        "stdout={}",
        String::from_utf8_lossy(&ccrh_rt_out.stdout)
    );
    assert!(
        String::from_utf8_lossy(&ccrh_rt_out.stdout).contains("rh850/g3m-ccrh"),
        "stdout={}",
        String::from_utf8_lossy(&ccrh_rt_out.stdout)
    );
    fs::write(&ccrh_libc, ccrh_libc_bytes).unwrap();

    fs::remove_file(prefix.join("lib/clang-runtimes/tricore/tc162/lib/libc.a")).unwrap();
    let rt_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(rt_out.status.code(), Some(EXIT_CLANG_RUNTIME_FAILURE));

    // 6. Deleting a sysroot .rlib exits 11.
    fs::remove_file(prefix.join("lib/rustlib/tricore-tc18-unknown-none-eabi/lib/libcore.rlib"))
        .unwrap();
    let sysroot_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(sysroot_out.status.code(), Some(EXIT_SYSROOT_FAILURE));

    // 7. Deleting a required binary exits 10.
    fs::remove_file(prefix.join("bin/cargo-rustauto-cov")).unwrap();
    let bin_out = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(bin_out.status.code(), Some(EXIT_BINARY_FAILURE));
}

#[test]
#[cfg(unix)]
fn rustauto_self_test_manifest_error_order_single_and_empty() {
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::self_test::EXIT_MANIFEST_FAILURE;
    use rustauto_targets::sha256::sha256_file;

    let prefix_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "self_test_manifest_cases")
            .unwrap();
    let prefix = prefix_guard.path().to_path_buf();
    create_mock_toolchain_prefix(&prefix);

    // 1. Interleaved malformed, missing, and mismatched entries preserve manifest line order in JSON.
    let rustc_digest = sha256_file(&prefix.join("bin/rustc")).unwrap();
    let bad_digest_1 = "0".repeat(64);
    let bad_digest_2 = "f".repeat(64);
    let mixed_manifest = prefix.join("MANIFEST.mixed.sha256");
    fs::write(
        &mixed_manifest,
        format!(
            "bad-line-one\n\
             {bad_digest_1}  ./bin/rustc\n\
             {rustc_digest}  ./bin/does-not-exist-a\n\
             {rustc_digest}  ./bin/rustc\n\
             bad-line-five\n\
             {bad_digest_2}  ./bin/cargo\n\
             {rustc_digest}  ./bin/does-not-exist-b\n"
        ),
    )
    .unwrap();

    let mixed_out = Command::new(self_test_bin())
        .args([
            "--prefix",
            prefix.to_str().unwrap(),
            "--manifest",
            mixed_manifest.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(mixed_out.status.code(), Some(EXIT_MANIFEST_FAILURE));
    let parsed = parse_json(&String::from_utf8_lossy(&mixed_out.stdout)).unwrap();
    let checks = parsed
        .as_object()
        .unwrap()
        .get("checks")
        .and_then(JsonValue::as_array)
        .unwrap();
    let manifest_check = checks
        .iter()
        .find(|c| {
            c.as_object()
                .and_then(|o| o.get("category"))
                .and_then(JsonValue::as_str)
                == Some("manifest")
        })
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(
        manifest_check.get("status").and_then(JsonValue::as_str),
        Some("fail")
    );
    assert_eq!(
        manifest_check
            .get("checked_count")
            .and_then(JsonValue::as_i64),
        Some(5)
    );
    let errors: Vec<&str> = manifest_check
        .get("errors")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(errors.len(), 6, "errors={errors:?}");
    assert!(errors[0].contains("malformed checksum line 1"));
    assert!(errors[1].contains("SHA-256 mismatch") && errors[1].contains("bin/rustc"));
    assert!(errors[2].contains("unreadable or missing") && errors[2].contains("does-not-exist-a"));
    assert!(errors[3].contains("malformed checksum line 5"));
    assert!(errors[4].contains("SHA-256 mismatch") && errors[4].contains("bin/cargo"));
    assert!(errors[5].contains("unreadable or missing") && errors[5].contains("does-not-exist-b"));

    // 2. Single-entry manifest passes with exit 0.
    let single_manifest = prefix.join("MANIFEST.single.sha256");
    fs::write(&single_manifest, format!("{rustc_digest}  ./bin/rustc\n")).unwrap();
    let single_out = Command::new(self_test_bin())
        .args([
            "--prefix",
            prefix.to_str().unwrap(),
            "--manifest",
            single_manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        single_out.status.code(),
        Some(0),
        "stdout={}",
        String::from_utf8_lossy(&single_out.stdout)
    );

    // 3. Empty manifest fails with EXIT_MANIFEST_FAILURE.
    let empty_manifest = prefix.join("MANIFEST.empty.sha256");
    fs::write(&empty_manifest, "\n").unwrap();
    let empty_out = Command::new(self_test_bin())
        .args([
            "--prefix",
            prefix.to_str().unwrap(),
            "--manifest",
            empty_manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(empty_out.status.code(), Some(EXIT_MANIFEST_FAILURE));
    assert!(
        String::from_utf8_lossy(&empty_out.stdout).contains("contains no checksum entries"),
        "stdout={}",
        String::from_utf8_lossy(&empty_out.stdout)
    );
}

#[test]
#[cfg(unix)]
fn rustauto_self_test_compile_link_skip_sbom_and_ide_assets() {
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::self_test::{
        EXIT_BINARY_FAILURE, EXIT_CLANG_RUNTIME_FAILURE, EXIT_COMPILE_LINK_FAILURE,
        EXIT_MANIFEST_FAILURE, EXIT_SYSROOT_FAILURE,
    };

    let prefix_guard = PrivateTempDir::new_with_suffix(
        "rustauto_targets_cli_test",
        "self_test_compile_link_and_sbom",
    )
    .unwrap();
    let prefix = prefix_guard.path().to_path_buf();
    create_mock_toolchain_prefix(&prefix);
    // Remove MANIFEST.sha256 so replacing binaries isolates exit code 15 (compile-link)
    // from exit code 13 (manifest hash mismatch).
    fs::remove_file(prefix.join("MANIFEST.sha256")).unwrap();

    // 1. Replacing rustc with a broken executable exits 15 with remediation.
    write_executable(
        &prefix.join("bin/rustc"),
        "#!/bin/sh\necho 'error: broken host libstdc++' >&2\nexit 1\n",
    );
    let broken_rustc = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(
        broken_rustc.status.code(),
        Some(EXIT_COMPILE_LINK_FAILURE),
        "stdout={}",
        String::from_utf8_lossy(&broken_rustc.stdout)
    );
    let parsed = parse_json(&String::from_utf8_lossy(&broken_rustc.stdout)).unwrap();
    let checks = parsed
        .as_object()
        .unwrap()
        .get("checks")
        .and_then(JsonValue::as_array)
        .unwrap();
    let cl_check = checks
        .iter()
        .find(|c| {
            c.as_object()
                .and_then(|o| o.get("category"))
                .and_then(JsonValue::as_str)
                == Some("compile-link")
        })
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(
        cl_check.get("status").and_then(JsonValue::as_str),
        Some("fail")
    );
    assert_eq!(
        cl_check.get("exit_code").and_then(JsonValue::as_i64),
        Some(i64::from(EXIT_COMPILE_LINK_FAILURE))
    );
    assert!(
        cl_check
            .get("remediation")
            .and_then(JsonValue::as_str)
            .is_some()
    );

    // 2. --skip-compile-check skips compile-link and exits 0 even with broken rustc.
    let skip_json = Command::new(self_test_bin())
        .args([
            "--prefix",
            prefix.to_str().unwrap(),
            "--skip-compile-check",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        skip_json.status.code(),
        Some(0),
        "stdout={}",
        String::from_utf8_lossy(&skip_json.stdout)
    );
    let skip_parsed = parse_json(&String::from_utf8_lossy(&skip_json.stdout)).unwrap();
    let skip_cl = skip_parsed
        .as_object()
        .unwrap()
        .get("checks")
        .and_then(JsonValue::as_array)
        .unwrap()
        .iter()
        .find(|c| {
            c.as_object()
                .and_then(|o| o.get("category"))
                .and_then(JsonValue::as_str)
                == Some("compile-link")
        })
        .unwrap()
        .as_object()
        .unwrap();
    assert_eq!(
        skip_cl.get("status").and_then(JsonValue::as_str),
        Some("skipped")
    );

    // 3. Restore rustc, break lld -> exits 15.
    write_executable(&prefix.join("bin/rustc"), MOCK_ELF_COMPILER_SH);
    write_executable(
        &prefix.join("bin/lld"),
        "#!/bin/sh\necho 'lld: host failure' >&2\nexit 1\n",
    );
    let broken_lld = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(broken_lld.status.code(), Some(EXIT_COMPILE_LINK_FAILURE));
    assert!(
        String::from_utf8_lossy(&broken_lld.stdout).contains("lld: host failure"),
        "stdout={}",
        String::from_utf8_lossy(&broken_lld.stdout)
    );

    // 4. Corrupt SBOM.spdx.json -> exits 13.
    fs::write(prefix.join("SBOM.spdx.json"), "{invalid json").unwrap();
    let bad_sbom = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--skip-compile-check"])
        .output()
        .unwrap();
    assert_eq!(bad_sbom.status.code(), Some(EXIT_MANIFEST_FAILURE));

    // 5. Missing default.ld in Clang multilib -> exits 12.
    fs::remove_file(prefix.join("lib/clang-runtimes/tricore/tc162/lib/default.ld")).unwrap();
    let missing_ld = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--skip-compile-check"])
        .output()
        .unwrap();
    assert_eq!(missing_ld.status.code(), Some(EXIT_CLANG_RUNTIME_FAILURE));

    // 6. Missing rust-src file -> exits 11.
    fs::remove_file(prefix.join("lib/rustlib/src/rust/library/core/src/lib.rs")).unwrap();
    let missing_src = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--skip-compile-check"])
        .output()
        .unwrap();
    assert_eq!(missing_src.status.code(), Some(EXIT_SYSROOT_FAILURE));

    // 7. Missing libexec/rust-analyzer-proc-macro-srv -> exits 10.
    fs::remove_file(prefix.join("libexec/rust-analyzer-proc-macro-srv")).unwrap();
    let missing_libexec = Command::new(self_test_bin())
        .args(["--prefix", prefix.to_str().unwrap(), "--skip-compile-check"])
        .output()
        .unwrap();
    assert_eq!(missing_libexec.status.code(), Some(EXIT_BINARY_FAILURE));
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_cli_emits_audit_manifest_and_enforces_clang_and_rh850() {
    use rustauto_targets::json::{JsonValue, parse_json};

    let dir_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "safety_check_audit").unwrap();
    let dir = dir_guard.path().to_path_buf();
    let fake_clangxx = dir.join("clang++");
    write_executable(
        &fake_clangxx,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"clang version 22.1.8\"; exit 0; fi\nexit 0\n",
    );
    let manifest_pass = dir.join("pass_audit.json");
    let manifest_fail = dir.join("fail_audit.json");

    // Passing C++17 RH850 release build with RUSTAUTO_ACK_HOST_ONLY_TARGET=1.
    let pass_out = Command::new(safety_check_bin())
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .env("RUSTAUTO_ACK_HOST_ONLY_TARGET", "1")
        .env("RUSTAUTO_AUDIT_MANIFEST", &manifest_pass)
        .args([
            fake_clangxx.to_str().unwrap(),
            "--target=rh850-unknown-none-eabi",
            "-mcpu=rh850g4mh",
            "-O2",
            "-fno-exceptions",
            "-fno-rtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "main.cpp",
        ])
        .output()
        .unwrap();
    assert_eq!(
        pass_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&pass_out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&pass_out.stderr).contains("KB-001"),
        "expected KB-001 warning on stderr"
    );
    let pass_json = parse_json(&fs::read_to_string(&manifest_pass).unwrap()).unwrap();
    let pass_obj = pass_json.as_object().unwrap();
    assert_eq!(
        pass_obj.get("verdict").and_then(JsonValue::as_str),
        Some("pass")
    );
    assert_eq!(
        pass_obj.get("compiler_kind").and_then(JsonValue::as_str),
        Some("clang++")
    );
    assert_eq!(
        pass_obj.get("compiler_version").and_then(JsonValue::as_str),
        Some("clang version 22.1.8")
    );

    // Failing C++17 build (missing -fno-exceptions and -O3) still writes fail audit manifest.
    let fail_out = Command::new(safety_check_bin())
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .env("RUSTAUTO_AUDIT_MANIFEST", &manifest_fail)
        .args([
            fake_clangxx.to_str().unwrap(),
            "--target=tricore-unknown-none-eabi",
            "-O3",
            "-c",
            "main.cpp",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_json = parse_json(&fs::read_to_string(&manifest_fail).unwrap()).unwrap();
    assert_eq!(
        fail_json
            .as_object()
            .unwrap()
            .get("verdict")
            .and_then(JsonValue::as_str),
        Some("fail")
    );
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_sidecar_cache_skips_version_probes_and_honors_opt_out() {
    use rustauto_targets::audit_cache_path;

    let dir_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "safety_check_cache_hit")
            .unwrap();
    let dir = dir_guard.path().to_path_buf();
    let probe_log = dir.join("probes.log");
    let fake_clang = dir.join("clang");
    write_executable(
        &fake_clang,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo probe >> '{}'\n  echo 'clang version 22.1.8'\n  exit 0\nfi\nexit 0\n",
            probe_log.display()
        ),
    );

    let cached_manifest = dir.join("cached.json");
    let uncached_manifest = dir.join("uncached.json");
    let clang_args = [
        fake_clang.to_str().unwrap(),
        "--target=tricore-unknown-none-eabi",
        "-mcpu=tc49x",
        "-O2",
        "-fstack-size-section",
        "-ffile-prefix-map=/work=/src",
        "-c",
        "unit.c",
    ];

    // Two cached invocations should probe --version only once.
    for _ in 0..2 {
        let out = Command::new(safety_check_bin())
            .env("RUSTAUTO_SAFETY_PROFILE", "release")
            .env("RUSTAUTO_AUDIT_MANIFEST", &cached_manifest)
            .env_remove("RUSTAUTO_AUDIT_CACHE")
            .args(clang_args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(audit_cache_path(&cached_manifest).is_file());
    assert_eq!(
        fs::read_to_string(&probe_log).unwrap().lines().count(),
        1,
        "second cached invocation must skip --version probe"
    );

    // Two uncached invocations (RUSTAUTO_AUDIT_CACHE=0) must probe --version every time
    // without creating a sidecar cache, while emitting byte-identical manifest JSON.
    for _ in 0..2 {
        let out = Command::new(safety_check_bin())
            .env("RUSTAUTO_SAFETY_PROFILE", "release")
            .env("RUSTAUTO_AUDIT_MANIFEST", &uncached_manifest)
            .env("RUSTAUTO_AUDIT_CACHE", "0")
            .args(clang_args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        !audit_cache_path(&uncached_manifest).exists(),
        "RUSTAUTO_AUDIT_CACHE=0 must not create sidecar cache"
    );
    assert_eq!(
        fs::read_to_string(&probe_log).unwrap().lines().count(),
        3,
        "each uncached invocation must probe --version live"
    );
    assert_eq!(
        fs::read(&cached_manifest).unwrap(),
        fs::read(&uncached_manifest).unwrap(),
        "cached and uncached manifests must be byte-for-byte identical"
    );
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_invalidates_sidecar_cache_on_compiler_replacement() {
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::sha256::sha256_file;

    let dir_guard = PrivateTempDir::new_with_suffix(
        "rustauto_targets_cli_test",
        "safety_check_cache_invalidate",
    )
    .unwrap();
    let dir = dir_guard.path().to_path_buf();
    let fake_clang = dir.join("clang");
    write_executable(
        &fake_clang,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.1.8'; exit 0; fi\nexit 0\n",
    );
    let manifest = dir.join("audit.json");
    let clang_args = [
        fake_clang.to_str().unwrap(),
        "--target=tricore-unknown-none-eabi",
        "-mcpu=tc49x",
        "-O2",
        "-fstack-size-section",
        "-ffile-prefix-map=/work=/src",
        "-c",
        "unit.c",
    ];

    let out1 = Command::new(safety_check_bin())
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .env("RUSTAUTO_AUDIT_MANIFEST", &manifest)
        .env_remove("RUSTAUTO_AUDIT_CACHE")
        .args(clang_args)
        .output()
        .unwrap();
    assert_eq!(out1.status.code(), Some(0));
    let sha1 = sha256_file(&fake_clang).unwrap();
    let json1 = parse_json(&fs::read_to_string(&manifest).unwrap()).unwrap();
    assert_eq!(
        json1
            .as_object()
            .unwrap()
            .get("compiler_sha256")
            .and_then(JsonValue::as_str),
        Some(sha1.as_str())
    );
    assert_eq!(
        json1
            .as_object()
            .unwrap()
            .get("compiler_version")
            .and_then(JsonValue::as_str),
        Some("clang version 22.1.8")
    );

    // Atomically replace the compiler binary on disk.
    let replacement = dir.join("clang.new");
    write_executable(
        &replacement,
        "#!/bin/sh\n# replaced compiler binary\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.9.0'; exit 0; fi\nexit 0\n",
    );
    fs::rename(&replacement, &fake_clang).unwrap();
    let sha2 = sha256_file(&fake_clang).unwrap();
    assert_ne!(sha1, sha2);

    let out2 = Command::new(safety_check_bin())
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .env("RUSTAUTO_AUDIT_MANIFEST", &manifest)
        .env_remove("RUSTAUTO_AUDIT_CACHE")
        .args(clang_args)
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(0));
    let json2 = parse_json(&fs::read_to_string(&manifest).unwrap()).unwrap();
    assert_eq!(
        json2
            .as_object()
            .unwrap()
            .get("compiler_sha256")
            .and_then(JsonValue::as_str),
        Some(sha2.as_str())
    );
    assert_eq!(
        json2
            .as_object()
            .unwrap()
            .get("compiler_version")
            .and_then(JsonValue::as_str),
        Some("clang version 22.9.0")
    );
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_concurrent_invocations_preserve_valid_json() {
    use rustauto_targets::audit_cache_path;
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::sha256::sha256_file;

    let dir_guard = PrivateTempDir::new_with_suffix(
        "rustauto_targets_cli_test",
        "safety_check_cache_concurrency",
    )
    .unwrap();
    let dir = dir_guard.path().to_path_buf();
    let fake_clang = dir.join("clang");
    write_executable(
        &fake_clang,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'clang version 22.1.8'; exit 0; fi\nexit 0\n",
    );
    let expected_sha = sha256_file(&fake_clang).unwrap();
    let manifest = dir.join("shared_audit.json");

    let mut handles = Vec::new();
    for idx in 0..16 {
        let compiler = fake_clang.to_str().unwrap().to_string();
        let manifest_path = manifest.clone();
        handles.push(thread::spawn(move || {
            let src = format!("unit_{idx}.c");
            let out = Command::new(safety_check_bin())
                .env("RUSTAUTO_SAFETY_PROFILE", "release")
                .env("RUSTAUTO_AUDIT_MANIFEST", &manifest_path)
                .env_remove("RUSTAUTO_AUDIT_CACHE")
                .args([
                    compiler.as_str(),
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O2",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/work=/src",
                    "-c",
                    src.as_str(),
                ])
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(0),
                "worker {idx} failed: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                out.stderr.is_empty(),
                "worker {idx} unexpected stderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }));
    }

    for handle in handles {
        handle.join().expect("worker thread panicked");
    }

    let manifest_json = parse_json(&fs::read_to_string(&manifest).unwrap())
        .expect("shared manifest must be valid JSON after concurrent writes");
    let manifest_obj = manifest_json.as_object().unwrap();
    assert_eq!(
        manifest_obj.get("verdict").and_then(JsonValue::as_str),
        Some("pass")
    );
    assert_eq!(
        manifest_obj
            .get("compiler_sha256")
            .and_then(JsonValue::as_str),
        Some(expected_sha.as_str())
    );

    let cache_path = audit_cache_path(&manifest);
    let cache_json = parse_json(&fs::read_to_string(&cache_path).unwrap())
        .expect("shared sidecar cache must be valid JSON after concurrent writes");
    assert_eq!(
        cache_json
            .as_object()
            .unwrap()
            .get("schema_version")
            .and_then(JsonValue::as_str),
        Some("1")
    );
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_cold_cache_concurrency_probes_version_once() {
    use rustauto_targets::audit_cache_path;
    use rustauto_targets::json::{JsonValue, parse_json};
    use rustauto_targets::sha256::sha256_file;
    use std::sync::{Arc, Barrier};

    let dir_guard = PrivateTempDir::new_with_suffix(
        "rustauto_targets_cli_test",
        "safety_check_cold_cache_single_probe",
    )
    .unwrap();
    let dir = dir_guard.path().to_path_buf();
    let fake_clang = dir.join("clang");
    let version_log = dir.join("version_probes.log");
    write_executable(
        &fake_clang,
        &format!(
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  sleep 0.05\n  printf 'probe\\n' >> '{}'\n  echo 'clang version 22.1.8'\n  exit 0\nfi\nexit 0\n",
            version_log.display()
        ),
    );
    let expected_sha = sha256_file(&fake_clang).unwrap();
    let manifest = dir.join("shared_audit.json");
    let cache_path = audit_cache_path(&manifest);

    let workers = 16usize;
    let barrier = Arc::new(Barrier::new(workers));
    let mut handles = Vec::with_capacity(workers);
    for idx in 0..workers {
        let compiler = fake_clang.to_str().unwrap().to_string();
        let manifest_path = manifest.clone();
        let start_barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            start_barrier.wait();
            let src = format!("unit_{idx}.c");
            let out = Command::new(safety_check_bin())
                .env("RUSTAUTO_SAFETY_PROFILE", "release")
                .env("RUSTAUTO_AUDIT_MANIFEST", &manifest_path)
                .env_remove("RUSTAUTO_AUDIT_CACHE")
                .args([
                    compiler.as_str(),
                    "--target=tricore-unknown-none-eabi",
                    "-mcpu=tc49x",
                    "-O2",
                    "-fstack-size-section",
                    "-ffile-prefix-map=/work=/src",
                    "-c",
                    src.as_str(),
                ])
                .output()
                .unwrap();
            assert_eq!(
                out.status.code(),
                Some(0),
                "worker {idx} failed: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(
                out.stderr.is_empty(),
                "worker {idx} unexpected stderr: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }));
    }

    for handle in handles {
        handle.join().expect("worker thread panicked");
    }

    let probe_lines: Vec<String> = fs::read_to_string(&version_log)
        .expect("version probe log must exist")
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        probe_lines.len(),
        1,
        "expected --version to run once across {workers} concurrent cold-cache workers, got {}",
        probe_lines.len()
    );

    let manifest_json = parse_json(&fs::read_to_string(&manifest).unwrap())
        .expect("shared manifest must be valid JSON");
    let manifest_obj = manifest_json.as_object().unwrap();
    assert_eq!(
        manifest_obj.get("verdict").and_then(JsonValue::as_str),
        Some("pass")
    );
    assert_eq!(
        manifest_obj
            .get("compiler_sha256")
            .and_then(JsonValue::as_str),
        Some(expected_sha.as_str())
    );
    assert_eq!(
        manifest_obj
            .get("compiler_version")
            .and_then(JsonValue::as_str),
        Some("clang version 22.1.8")
    );

    let cache_json = parse_json(&fs::read_to_string(&cache_path).unwrap())
        .expect("shared sidecar cache must be valid JSON");
    assert_eq!(
        cache_json
            .as_object()
            .unwrap()
            .get("schema_version")
            .and_then(JsonValue::as_str),
        Some("1")
    );
    assert!(!dir.join("shared_audit.json.lock").exists());
    assert!(!dir.join("shared_audit.json.cache.json.lock").exists());
}

#[test]
#[cfg(unix)]
fn rustauto_self_test_accepts_toolchain_dir_env_precedence_and_fails_closed() {
    let base_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "self_test_discovery")
            .unwrap();
    let base = base_guard.path().to_path_buf();
    let valid_prefix = base.join("valid_tc");
    create_mock_toolchain_prefix(&valid_prefix);
    let broken_prefix = base.join("broken_tc");
    fs::create_dir_all(&broken_prefix).unwrap();
    let empty_home = base.join("empty_home");
    let outside = base.join("outside");
    fs::create_dir_all(&empty_home).unwrap();
    fs::create_dir_all(&outside).unwrap();

    // 1. --toolchain-dir works as an alias for --prefix.
    let out = Command::new(self_test_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .args(["--toolchain-dir", valid_prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. RUSTAUTO_TOOLCHAIN_DIR takes precedence over RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
    let out_env = Command::new(self_test_bin())
        .current_dir(&outside)
        .env("RUSTAUTO_TOOLCHAIN_DIR", &valid_prefix)
        .env("RUSTAUTO_PREFIX", &broken_prefix)
        .env("RUSTAUTO_TOOLCHAIN", &broken_prefix)
        .env("HOME", &empty_home)
        .output()
        .unwrap();
    assert_eq!(
        out_env.status.code(),
        Some(0),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_env.stdout),
        String::from_utf8_lossy(&out_env.stderr)
    );

    // 3. RUSTAUTO_TOOLCHAIN works when higher-precedence vars are unset.
    let out_tc_env = Command::new(self_test_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env("RUSTAUTO_TOOLCHAIN", &valid_prefix)
        .env("HOME", &empty_home)
        .output()
        .unwrap();
    assert_eq!(out_tc_env.status.code(), Some(0));

    // 4. Outside source tree with no configured toolchain fails with exit code 1 and actionable error.
    let out_none = Command::new(self_test_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .output()
        .unwrap();
    assert_eq!(
        out_none.status.code(),
        Some(1),
        "stderr={}",
        String::from_utf8_lossy(&out_none.stderr)
    );
    let stderr = String::from_utf8_lossy(&out_none.stderr);
    assert!(
        stderr.contains("could not locate a RustAuto toolchain root"),
        "stderr={stderr}"
    );
    assert!(stderr.contains("RUSTAUTO_TOOLCHAIN_DIR"), "stderr={stderr}");

    // 5. Nonexistent --prefix exits with code 1 and does not run the 7 check suites.
    let missing_prefix = base.join("nonexistent_prefix");
    let out_missing_flag = Command::new(self_test_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env_remove("RUSTAUTO_PREFIX")
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .args(["--prefix", missing_prefix.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        out_missing_flag.status.code(),
        Some(1),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_missing_flag.stdout),
        String::from_utf8_lossy(&out_missing_flag.stderr)
    );
    assert!(
        out_missing_flag.stdout.is_empty(),
        "must not run check suites when --prefix does not exist; stdout={}",
        String::from_utf8_lossy(&out_missing_flag.stdout)
    );
    let stderr_flag = String::from_utf8_lossy(&out_missing_flag.stderr);
    assert!(
        stderr_flag.contains(&missing_prefix.display().to_string()),
        "stderr={stderr_flag}"
    );
    assert!(stderr_flag.contains("--prefix"), "stderr={stderr_flag}");

    // 6. Nonexistent RUSTAUTO_PREFIX exits with code 1 and does not run the 7 check suites.
    let out_missing_env = Command::new(self_test_bin())
        .current_dir(&outside)
        .env_remove("RUSTAUTO_TOOLCHAIN_DIR")
        .env("RUSTAUTO_PREFIX", &missing_prefix)
        .env_remove("RUSTAUTO_TOOLCHAIN")
        .env("HOME", &empty_home)
        .output()
        .unwrap();
    assert_eq!(
        out_missing_env.status.code(),
        Some(1),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&out_missing_env.stdout),
        String::from_utf8_lossy(&out_missing_env.stderr)
    );
    assert!(
        out_missing_env.stdout.is_empty(),
        "must not run check suites when RUSTAUTO_PREFIX does not exist; stdout={}",
        String::from_utf8_lossy(&out_missing_env.stdout)
    );
    let stderr_env = String::from_utf8_lossy(&out_missing_env.stderr);
    assert!(
        stderr_env.contains("RUSTAUTO_PREFIX"),
        "stderr={stderr_env}"
    );
    assert!(
        stderr_env.contains(&missing_prefix.display().to_string()),
        "stderr={stderr_env}"
    );
}

#[test]
#[cfg(unix)]
fn rustauto_safety_check_cli_audit_manifest_dir_mode_and_mutual_exclusion() {
    use rustauto_targets::audit_dir_cache_path;
    use rustauto_targets::json::{JsonValue, parse_json};

    // 1. --help documents RUSTAUTO_AUDIT_MANIFEST_DIR.
    let help_out = Command::new(safety_check_bin())
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(help_out.status.code(), Some(0));
    let help_stdout = String::from_utf8_lossy(&help_out.stdout);
    assert!(
        help_stdout.contains("RUSTAUTO_AUDIT_MANIFEST_DIR"),
        "expected RUSTAUTO_AUDIT_MANIFEST_DIR in --help:\n{help_stdout}"
    );

    let dir_guard =
        PrivateTempDir::new_with_suffix("rustauto_targets_cli_test", "safety_check_audit_dir")
            .unwrap();
    let base = dir_guard.path().to_path_buf();
    let manifest_dir = base.join("safety-audit");
    let single_manifest = base.join("single-audit.json");

    let fake_rustc = base.join("rustc");
    let fake_clang = base.join("clang");
    let fake_clangxx = base.join("clang++");
    write_executable(
        &fake_rustc,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"rustc 1.101.0\"; exit 0; fi\nexit 0\n",
    );
    write_executable(
        &fake_clang,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"clang version 22.1.8\"; exit 0; fi\nexit 0\n",
    );
    write_executable(
        &fake_clangxx,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo \"clang version 22.1.8\"; exit 0; fi\nexit 0\n",
    );

    // 2. Setting both RUSTAUTO_AUDIT_MANIFEST and RUSTAUTO_AUDIT_MANIFEST_DIR fails closed.
    let conflict_out = Command::new(safety_check_bin())
        .env("RUSTAUTO_AUDIT_MANIFEST", &single_manifest)
        .env("RUSTAUTO_AUDIT_MANIFEST_DIR", &manifest_dir)
        .args([
            fake_clang.to_str().unwrap(),
            "--target=tricore-unknown-none-eabi",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "a.c",
        ])
        .output()
        .unwrap();
    assert_eq!(conflict_out.status.code(), Some(1));
    let conflict_stderr = String::from_utf8_lossy(&conflict_out.stderr);
    assert!(
        conflict_stderr.contains("RUSTAUTO_AUDIT_MANIFEST")
            && conflict_stderr.contains("RUSTAUTO_AUDIT_MANIFEST_DIR"),
        "expected mutual exclusion error on stderr, got:\n{conflict_stderr}"
    );
    assert!(!manifest_dir.exists());
    assert!(!single_manifest.exists());

    // 3. Mixed rustc (with opt-out), clang (pass), clang++ (pass), and clang (fail) all preserve
    // their own content-addressed JSON files in RUSTAUTO_AUDIT_MANIFEST_DIR.
    let rust_out = Command::new(safety_check_bin())
        .env_remove("RUSTAUTO_AUDIT_MANIFEST")
        .env("RUSTAUTO_AUDIT_MANIFEST_DIR", &manifest_dir)
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .env("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS", "1")
        .args([
            fake_rustc.to_str().unwrap(),
            "--crate-name",
            "ecu_app",
            "--crate-type",
            "lib",
            "--target",
            "tricore-tc18-unknown-none-eabi",
            "-C",
            "panic=abort",
            "-C",
            "opt-level=2",
            "--remap-path-prefix=/work=/src",
            "-Z",
            "emit-stack-sizes",
            "src/lib.rs",
        ])
        .output()
        .unwrap();
    assert_eq!(
        rust_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&rust_out.stderr)
    );

    let c_pass_out = Command::new(safety_check_bin())
        .env_remove("RUSTAUTO_AUDIT_MANIFEST")
        .env("RUSTAUTO_AUDIT_MANIFEST_DIR", &manifest_dir)
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .args([
            fake_clang.to_str().unwrap(),
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-O2",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "sensor.c",
        ])
        .output()
        .unwrap();
    assert_eq!(
        c_pass_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&c_pass_out.stderr)
    );

    let cxx_pass_out = Command::new(safety_check_bin())
        .env_remove("RUSTAUTO_AUDIT_MANIFEST")
        .env("RUSTAUTO_AUDIT_MANIFEST_DIR", &manifest_dir)
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .args([
            fake_clangxx.to_str().unwrap(),
            "--target=tricore-unknown-none-eabi",
            "-mcpu=tc49x",
            "-Oz",
            "-fno-exceptions",
            "-fno-rtti",
            "-fstack-size-section",
            "-ffile-prefix-map=/work=/src",
            "-c",
            "ctrl.cpp",
        ])
        .output()
        .unwrap();
    assert_eq!(
        cxx_pass_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&cxx_pass_out.stderr)
    );

    let c_fail_out = Command::new(safety_check_bin())
        .env_remove("RUSTAUTO_AUDIT_MANIFEST")
        .env("RUSTAUTO_AUDIT_MANIFEST_DIR", &manifest_dir)
        .env("RUSTAUTO_SAFETY_PROFILE", "release")
        .args([
            fake_clang.to_str().unwrap(),
            "--target=tricore-unknown-none-eabi",
            "-O3",
            "-c",
            "bad.c",
        ])
        .output()
        .unwrap();
    assert_eq!(c_fail_out.status.code(), Some(1));

    // Shared sidecar cache exists as .audit.cache.json.
    assert!(audit_dir_cache_path(&manifest_dir).is_file());

    let mut manifest_names = Vec::new();
    let mut saw_rustc_opt_out = false;
    let mut saw_clang_pass = false;
    let mut saw_clang_fail = false;
    let mut saw_clangxx_pass = false;

    for entry in fs::read_dir(&manifest_dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.starts_with('.') {
            assert_eq!(name, ".audit.cache.json");
            continue;
        }
        manifest_names.push(name.clone());
        let doc = parse_json(&fs::read_to_string(&path).unwrap()).unwrap();
        let obj = doc.as_object().unwrap();
        assert_eq!(
            obj.get("schema_version").and_then(JsonValue::as_str),
            Some("1")
        );
        let kind = obj
            .get("compiler_kind")
            .and_then(JsonValue::as_str)
            .unwrap();
        let verdict = obj.get("verdict").and_then(JsonValue::as_str).unwrap();
        let opt_outs = obj
            .get("active_opt_outs")
            .and_then(JsonValue::as_array)
            .unwrap();
        match (kind, verdict) {
            ("rustc", "pass") => {
                assert!(name.starts_with("rustc-") && name.ends_with(".json"));
                if opt_outs
                    .iter()
                    .any(|v| v.as_str() == Some("RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1"))
                {
                    saw_rustc_opt_out = true;
                }
            }
            ("clang", "pass") => {
                assert!(name.starts_with("clang-") && name.ends_with(".json"));
                saw_clang_pass = true;
            }
            ("clang", "fail") => {
                assert!(name.starts_with("clang-") && name.ends_with(".json"));
                saw_clang_fail = true;
            }
            ("clang++", "pass") => {
                assert!(name.starts_with("clang++-") && name.ends_with(".json"));
                saw_clangxx_pass = true;
            }
            other => panic!("unexpected (compiler_kind, verdict): {other:?}"),
        }
    }

    assert_eq!(manifest_names.len(), 4, "files={manifest_names:?}");
    assert!(saw_rustc_opt_out);
    assert!(saw_clang_pass);
    assert!(saw_clang_fail);
    assert!(saw_clangxx_pass);
}
