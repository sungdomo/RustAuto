use super::*;
use crate::sha256::sha256_bytes;
use std::sync::atomic::{AtomicUsize, Ordering};

static TEST_DIR_ID: AtomicUsize = AtomicUsize::new(0);

fn unique_test_dir(stem: &str) -> PathBuf {
    use std::sync::OnceLock;
    static ROOT: OnceLock<crate::temp_fs::PrivateTempDir> = OnceLock::new();
    let root = ROOT.get_or_init(|| {
        crate::temp_fs::PrivateTempDir::new("rustauto_self_test")
            .expect("create private self_test temp dir")
    });
    let id = TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
    let dir = root.path().join(format!("{id}_{stem}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn check_manifest_passes_multiple_files_with_uneven_sizes() {
    let dir = unique_test_dir("manifest_multi_pass");
    let mut manifest = String::new();

    for i in 0..16usize {
        let rel = format!("file_{i:02}.bin");
        let payload = vec![(i as u8).wrapping_mul(37); (i + 1) * 4096];
        fs::write(dir.join(&rel), &payload).unwrap();
        let digest = sha256_bytes(&payload);
        let digest_str = if i % 2 == 0 {
            digest.to_uppercase()
        } else {
            digest
        };
        let prefix = if i % 3 == 0 { "./" } else { "" };
        manifest.push_str(&format!("{digest_str}  {prefix}{rel}\n"));
    }

    let manifest_path = dir.join("MANIFEST.sha256");
    fs::write(&manifest_path, manifest).unwrap();

    let mut warnings = Vec::new();
    let report = check_manifest(&dir, Some(&manifest_path), &mut warnings);
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(report.status, CheckStatus::Pass);
    assert_eq!(report.checked_count, 16);
    assert!(report.errors.is_empty(), "errors={:?}", report.errors);
    assert!(report.remediation.is_none());
    assert!(warnings.is_empty());
}

#[test]
fn check_manifest_preserves_deterministic_line_order_across_error_types() {
    let dir = unique_test_dir("manifest_error_order");

    let ok_payload = b"valid-file-content";
    let ok_digest = sha256_bytes(ok_payload);
    fs::write(dir.join("ok.bin"), ok_payload).unwrap();

    let bad1_payload = vec![0xAA; 128 * 1024];
    fs::write(dir.join("bad1.bin"), &bad1_payload).unwrap();
    let bad2_payload = b"small-mismatch";
    fs::write(dir.join("bad2.bin"), bad2_payload).unwrap();

    let wrong_digest_1 = "0".repeat(64);
    let wrong_digest_2 = "f".repeat(64);

    let manifest_content = format!(
        "not-a-valid-line\n\
             {wrong_digest_1}  ./bad1.bin\n\
             \n\
             {ok_digest}  ./missing_a.bin\n\
             {ok_digest}  ./ok.bin\n\
             another bad line\n\
             {wrong_digest_2}  ./bad2.bin\n\
             {ok_digest}  ./missing_b.bin\n"
    );
    let manifest_path = dir.join("MANIFEST.sha256");
    fs::write(&manifest_path, &manifest_content).unwrap();

    let mut warnings = Vec::new();
    let report = check_manifest(&dir, Some(&manifest_path), &mut warnings);

    assert_eq!(report.status, CheckStatus::Fail);
    assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
    assert_eq!(report.checked_count, 5);
    assert!(report.remediation.is_some());
    assert_eq!(report.errors.len(), 6, "errors={:?}", report.errors);

    assert!(
        report.errors[0].contains("malformed checksum line 1"),
        "err0={}",
        report.errors[0]
    );
    assert!(
        report.errors[1].contains("SHA-256 mismatch") && report.errors[1].contains("bad1.bin"),
        "err1={}",
        report.errors[1]
    );
    assert!(
        report.errors[2].contains("unreadable or missing")
            && report.errors[2].contains("missing_a.bin"),
        "err2={}",
        report.errors[2]
    );
    assert!(
        report.errors[3].contains("malformed checksum line 6"),
        "err3={}",
        report.errors[3]
    );
    assert!(
        report.errors[4].contains("SHA-256 mismatch") && report.errors[4].contains("bad2.bin"),
        "err4={}",
        report.errors[4]
    );
    assert!(
        report.errors[5].contains("unreadable or missing")
            && report.errors[5].contains("missing_b.bin"),
        "err5={}",
        report.errors[5]
    );

    // Verify exact parity between 1-worker and multi-worker hashing paths.
    let entries = vec![
        (1, wrong_digest_1.as_str(), dir.join("bad1.bin")),
        (3, ok_digest.as_str(), dir.join("missing_a.bin")),
        (4, ok_digest.as_str(), dir.join("ok.bin")),
        (6, wrong_digest_2.as_str(), dir.join("bad2.bin")),
        (7, ok_digest.as_str(), dir.join("missing_b.bin")),
    ];
    let canonical_dir = fs::canonicalize(&dir).unwrap();
    let mut serial_errors = verify_manifest_entries(&entries, &canonical_dir, 1);
    serial_errors.sort_by_key(|(idx, _)| *idx);
    for _ in 0..8 {
        let mut parallel_errors = verify_manifest_entries(&entries, &canonical_dir, 4);
        parallel_errors.sort_by_key(|(idx, _)| *idx);
        assert_eq!(parallel_errors, serial_errors);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_manifest_handles_single_entry_and_empty_manifests() {
    let dir = unique_test_dir("manifest_single_and_empty");
    let payload = b"single-entry-data";
    fs::write(dir.join("only.bin"), payload).unwrap();
    let digest = sha256_bytes(payload);

    // Single valid entry passes via the single-thread fast path.
    let single_ok = dir.join("single_ok.sha256");
    fs::write(&single_ok, format!("{digest}  ./only.bin\n")).unwrap();
    let mut warnings = Vec::new();
    let ok_report = check_manifest(&dir, Some(&single_ok), &mut warnings);
    assert_eq!(ok_report.status, CheckStatus::Pass);
    assert_eq!(ok_report.checked_count, 1);
    assert!(ok_report.errors.is_empty());

    // Single mismatched entry fails with exact mismatch diagnostic.
    let single_bad = dir.join("single_bad.sha256");
    fs::write(&single_bad, format!("{}  ./only.bin\n", "a".repeat(64))).unwrap();
    let bad_report = check_manifest(&dir, Some(&single_bad), &mut warnings);
    assert_eq!(bad_report.status, CheckStatus::Fail);
    assert_eq!(bad_report.checked_count, 1);
    assert_eq!(bad_report.errors.len(), 1);
    assert!(bad_report.errors[0].contains("SHA-256 mismatch"));

    // Empty and whitespace-only manifests fail with the empty-manifest error.
    for (name, content) in [("empty.sha256", ""), ("blank.sha256", "  \n\t\n")] {
        let empty_manifest = dir.join(name);
        fs::write(&empty_manifest, content).unwrap();
        let empty_report = check_manifest(&dir, Some(&empty_manifest), &mut warnings);
        assert_eq!(empty_report.status, CheckStatus::Fail, "manifest={name}");
        assert_eq!(empty_report.exit_code, EXIT_MANIFEST_FAILURE);
        assert_eq!(empty_report.checked_count, 0);
        assert_eq!(empty_report.errors.len(), 1);
        assert!(
            empty_report.errors[0].contains("contains no checksum entries"),
            "err={}",
            empty_report.errors[0]
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_manifest_rejects_traversal_absolute_and_special_paths_without_hashing_canary() {
    let root = unique_test_dir("manifest_path_confinement");
    let base_dir = root.join("prefix");
    let outside_dir = root.join("outside");
    fs::create_dir_all(base_dir.join("bin")).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();

    let canary_path = outside_dir.join("canary.txt");
    let canary_payload = b"rustauto-inert-boundary-canary-2026\n";
    fs::write(&canary_path, canary_payload).unwrap();
    let canary_sha = sha256_bytes(canary_payload);

    let valid_only_payload = b"valid-only-bin";
    fs::write(base_dir.join("only.bin"), valid_only_payload).unwrap();
    let valid_only_sha = sha256_bytes(valid_only_payload);

    let valid_rustc_payload = b"valid-rustc-bin";
    fs::write(base_dir.join("bin/rustc"), valid_rustc_payload).unwrap();
    let valid_rustc_sha = sha256_bytes(valid_rustc_payload);

    let zero_sha = "0".repeat(64);
    let manifest_content = format!(
        "{zero_sha}  ../outside/canary.txt\n\
             {zero_sha}  {canary_abs}\n\
             {zero_sha}  bin/../../outside/canary.txt\n\
             {zero_sha}  ..\\outside\\canary.txt\n\
             {zero_sha}  .\n\
             {zero_sha}  ./\n\
             {valid_only_sha}  ./only.bin\n\
             {valid_rustc_sha}  bin/rustc\n",
        canary_abs = canary_path.display(),
    );
    let manifest_path = base_dir.join("MANIFEST.sha256");
    fs::write(&manifest_path, manifest_content).unwrap();

    let mut warnings = Vec::new();
    let report = check_manifest(&base_dir, Some(&manifest_path), &mut warnings);

    assert_eq!(report.status, CheckStatus::Fail);
    assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
    assert_eq!(report.checked_count, 2);
    assert_eq!(report.errors.len(), 6, "errors={:?}", report.errors);

    for err in &report.errors {
        assert!(
            !err.contains(&canary_sha),
            "canary SHA-256 leaked in error: {err}"
        );
        assert!(
            err.contains("invalid manifest path"),
            "expected invalid manifest path error, got: {err}"
        );
    }
    assert!(report.errors[0].contains("line 1"));
    assert!(report.errors[1].contains("line 2"));
    assert!(report.errors[2].contains("line 3"));
    assert!(report.errors[3].contains("line 4"));
    assert!(report.errors[4].contains("line 5"));
    assert!(report.errors[5].contains("line 6"));

    // Verify valid relative paths (including redundant './') pass when listed alone.
    let valid_manifest = base_dir.join("VALID.sha256");
    fs::write(
        &valid_manifest,
        format!(
            "{valid_only_sha}  ./only.bin\n\
                 {valid_rustc_sha}  bin/rustc\n\
                 {valid_rustc_sha}  ././bin/./rustc\n"
        ),
    )
    .unwrap();
    let valid_report = check_manifest(&base_dir, Some(&valid_manifest), &mut warnings);
    assert_eq!(
        valid_report.status,
        CheckStatus::Pass,
        "errors={:?}",
        valid_report.errors
    );
    assert_eq!(valid_report.checked_count, 3);
    assert!(valid_report.errors.is_empty());

    // Verify NUL bytes are rejected by validate_manifest_rel_path.
    assert!(validate_manifest_rel_path("bin/\0rustc").is_err());

    let _ = fs::remove_dir_all(&root);
}

#[test]
#[cfg(unix)]
fn check_manifest_rejects_symlinks_escaped_dirs_and_fifos_without_blocking() {
    use std::os::unix::fs::symlink;

    let root = unique_test_dir("manifest_symlink_fifo");
    let base_dir = root.join("prefix");
    let outside_dir = root.join("outside");
    fs::create_dir_all(&base_dir).unwrap();
    fs::create_dir_all(&outside_dir).unwrap();

    let canary_path = outside_dir.join("canary.txt");
    let canary_payload = b"rustauto-symlink-boundary-canary-2026\n";
    fs::write(&canary_path, canary_payload).unwrap();
    let canary_sha = sha256_bytes(canary_payload);

    // 1. Direct file symlink pointing outside base_dir.
    symlink(&canary_path, base_dir.join("escaped_link.txt")).unwrap();
    // 2. Intermediate directory symlink pointing outside base_dir.
    symlink(&outside_dir, base_dir.join("escaped_dir")).unwrap();
    // 3. Unix FIFO inside base_dir.
    let fifo_path = base_dir.join("inert_pipe");
    let status = Command::new("mkfifo").arg(&fifo_path).status().unwrap();
    assert!(status.success(), "mkfifo failed");
    // 4. Directory entry inside base_dir.
    fs::create_dir_all(base_dir.join("subdir")).unwrap();

    let zero_sha = "0".repeat(64);
    let manifest_path = base_dir.join("MANIFEST.sha256");
    fs::write(
        &manifest_path,
        format!(
            "{zero_sha}  ./escaped_link.txt\n\
                 {zero_sha}  ./escaped_dir/canary.txt\n\
                 {zero_sha}  ./inert_pipe\n\
                 {zero_sha}  ./subdir\n"
        ),
    )
    .unwrap();

    let mut warnings = Vec::new();
    let report = check_manifest(&base_dir, Some(&manifest_path), &mut warnings);

    assert_eq!(report.status, CheckStatus::Fail);
    assert_eq!(report.exit_code, EXIT_MANIFEST_FAILURE);
    assert_eq!(report.checked_count, 4);
    assert_eq!(report.errors.len(), 4, "errors={:?}", report.errors);

    for err in &report.errors {
        assert!(
            !err.contains(&canary_sha),
            "canary SHA-256 leaked in error: {err}"
        );
    }
    assert!(
        report.errors[0].contains("symlink"),
        "err0={}",
        report.errors[0]
    );
    assert!(
        report.errors[1].contains("resolves outside manifest base directory"),
        "err1={}",
        report.errors[1]
    );
    assert!(
        report.errors[2].contains("not a regular file"),
        "err2={}",
        report.errors[2]
    );
    assert!(
        report.errors[3].contains("not a regular file"),
        "err3={}",
        report.errors[3]
    );

    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
fn write_exec_script(path: &Path, content: &str) {
    use std::os::unix::fs::PermissionsExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

const MOCK_ELF_COMPILER_SCRIPT: &str = r#"#!/bin/sh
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

const MOCK_BINDGEN_SCRIPT: &str = r#"#!/bin/sh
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

const MOCK_CBINDGEN_SCRIPT: &str = r#"#!/bin/sh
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

const SAMPLE_VALID_SBOM: &str = r#"{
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

#[test]
fn required_constants_match_release_layout() {
    assert_eq!(REQUIRED_BINARIES.len(), 28);
    for expected in [
        "rustc",
        "cargo",
        "clang",
        "clang++",
        "clangd",
        "clang-tidy",
        "lld",
        "llvm-profdata",
        "llvm-cov",
        "rustauto-self-test",
        "rustauto-up",
        "rustauto-stack-analyzer",
        "rustauto-safety-check",
        "cargo-rustauto-cov",
        "cargo-rustauto-new",
        "rustauto-runner",
        "rustauto-image",
        "rustauto-size",
        "rustauto-prof",
        "rustauto-a2l",
        "clippy-driver",
        "cargo-clippy",
        "rustfmt",
        "cargo-fmt",
        "bindgen",
        "cbindgen",
        "rust-analyzer-proc-macro-srv",
        "rust-gdb",
    ] {
        assert!(
            REQUIRED_BINARIES.contains(&expected),
            "missing binary {expected}"
        );
    }
    assert_eq!(REQUIRED_LIBEXEC_BINARIES, &["rust-analyzer-proc-macro-srv"]);
    assert_eq!(REQUIRED_LIBS, &["libclang.so"]);
    assert_eq!(REQUIRED_RUST_SRC_FILES.len(), 4);
    assert_eq!(REQUIRED_CLANG_MULTILIBS.len(), 8);
    for expected in [
        "tricore/tc162",
        "tricore/tc18",
        "rh850/g3m",
        "rh850/g4mh",
        "rh850/g4mh-fxu",
        "rh850/g3m-ccrh",
        "rh850/g4mh-ccrh",
        "rh850/g4mh-fxu-ccrh",
    ] {
        assert!(
            REQUIRED_CLANG_MULTILIBS.contains(&expected),
            "missing multilib profile {expected}"
        );
    }
    for expected in [
        "lib/crt0.o",
        "lib/libc.a",
        "lib/libm.a",
        "lib/default.ld",
        "lib/libclang_rt.builtins.a",
        "lib/libc++.a",
    ] {
        assert!(
            REQUIRED_CLANG_MULTILIB_FILES.contains(&expected),
            "missing multilib file {expected}"
        );
    }
}

#[test]
fn check_clang_runtimes_validates_all_multilib_profiles_including_ccrh() {
    let dir = unique_test_dir("clang_runtimes_ccrh");
    let rt_root = dir.join("lib").join("clang-runtimes");
    fs::create_dir_all(&rt_root).unwrap();
    fs::write(rt_root.join("multilib.yaml"), "MultilibVersion: 1.0\n").unwrap();

    for profile in REQUIRED_CLANG_MULTILIBS {
        for rel in REQUIRED_CLANG_MULTILIB_FILES {
            let file_path = rt_root.join(profile).join(rel);
            fs::create_dir_all(file_path.parent().unwrap()).unwrap();
            fs::write(&file_path, b"clang-rt-stub").unwrap();
        }
    }

    let ok = check_clang_runtimes(&dir);
    assert_eq!(ok.status, CheckStatus::Pass, "errors={:?}", ok.errors);
    assert_eq!(ok.exit_code, EXIT_CLANG_RUNTIME_FAILURE);
    assert_eq!(ok.checked_count, 49);
    assert!(ok.errors.is_empty());
    assert!(ok.remediation.is_none());

    let missing_ccrh = rt_root.join("rh850/g3m-ccrh/lib/libc.a");
    fs::remove_file(&missing_ccrh).unwrap();
    let fail = check_clang_runtimes(&dir);
    assert_eq!(fail.status, CheckStatus::Fail);
    assert_eq!(fail.exit_code, EXIT_CLANG_RUNTIME_FAILURE);
    assert_eq!(fail.checked_count, 49);
    assert_eq!(fail.errors.len(), 1, "errors={:?}", fail.errors);
    assert!(
        fail.errors[0].contains("rh850/g3m-ccrh") && fail.errors[0].contains("lib/libc.a"),
        "err={}",
        fail.errors[0]
    );
    assert!(fail.remediation.is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn check_sbom_validates_presence_json_and_spdx_fields() {
    let dir = unique_test_dir("sbom_validation");

    let missing = check_sbom(&dir);
    assert_eq!(missing.status, CheckStatus::Fail);
    assert_eq!(missing.exit_code, EXIT_MANIFEST_FAILURE);
    assert!(missing.errors[0].contains("missing SPDX SBOM"));

    let sbom_path = dir.join("SBOM.spdx.json");
    fs::write(&sbom_path, "{not-valid-json").unwrap();
    let bad_json = check_sbom(&dir);
    assert_eq!(bad_json.status, CheckStatus::Fail);
    assert_eq!(bad_json.exit_code, EXIT_MANIFEST_FAILURE);
    assert!(bad_json.errors[0].contains("invalid JSON"));

    fs::write(&sbom_path, r#"{"spdxVersion": "SPDX-2.2"}"#).unwrap();
    let bad_schema = check_sbom(&dir);
    assert_eq!(bad_schema.status, CheckStatus::Fail);
    assert!(bad_schema.errors.iter().any(|e| e.contains("spdxVersion")));
    assert!(bad_schema.errors.iter().any(|e| e.contains("packages")));

    fs::write(&sbom_path, SAMPLE_VALID_SBOM).unwrap();
    let ok = check_sbom(&dir);
    assert_eq!(ok.status, CheckStatus::Pass, "errors={:?}", ok.errors);
    assert_eq!(ok.checked_count, 1);
    assert!(ok.errors.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn check_binaries_validates_required_bins_and_libclang() {
    let dir = unique_test_dir("check_binaries_libclang");
    for bin in REQUIRED_BINARIES {
        write_exec_script(&dir.join("bin").join(bin), "#!/bin/sh\nexit 0\n");
    }
    for bin in REQUIRED_LIBEXEC_BINARIES {
        write_exec_script(&dir.join("libexec").join(bin), "#!/bin/sh\nexit 0\n");
    }
    fs::create_dir_all(dir.join("lib")).unwrap();
    for lib in REQUIRED_LIBS {
        fs::write(dir.join("lib").join(lib), b"ELF-stub").unwrap();
    }

    let ok = check_binaries(&dir);
    assert_eq!(ok.status, CheckStatus::Pass, "errors={:?}", ok.errors);
    assert_eq!(
        ok.checked_count,
        REQUIRED_BINARIES.len() + REQUIRED_LIBS.len() + REQUIRED_LIBEXEC_BINARIES.len()
    );

    fs::remove_file(dir.join("lib").join("libclang.so")).unwrap();
    let fail = check_binaries(&dir);
    assert_eq!(fail.status, CheckStatus::Fail);
    assert_eq!(fail.exit_code, EXIT_BINARY_FAILURE);
    assert!(
        fail.errors.iter().any(|e| e.contains("libclang.so")),
        "errors={:?}",
        fail.errors
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn check_compile_link_passes_skips_and_reports_exit_15_on_broken_tools() {
    let dir = unique_test_dir("compile_link_unit");
    let bin_dir = dir.join("bin");
    for tool in ["rustc", "clang", "clang++", "lld"] {
        write_exec_script(&bin_dir.join(tool), MOCK_ELF_COMPILER_SCRIPT);
    }
    write_exec_script(&bin_dir.join("bindgen"), MOCK_BINDGEN_SCRIPT);
    write_exec_script(&bin_dir.join("cbindgen"), MOCK_CBINDGEN_SCRIPT);

    let skipped = check_compile_link(&dir, true);
    assert_eq!(skipped.status, CheckStatus::Skipped);
    assert_eq!(skipped.exit_code, EXIT_COMPILE_LINK_FAILURE);
    assert_eq!(skipped.checked_count, 0);

    let passed = check_compile_link(&dir, false);
    assert_eq!(
        passed.status,
        CheckStatus::Pass,
        "errors={:?}",
        passed.errors
    );
    assert_eq!(passed.exit_code, EXIT_COMPILE_LINK_FAILURE);
    assert_eq!(passed.checked_count, 21);
    assert!(passed.errors.is_empty());

    // Broken lld fails with exit code 15 and remediation message.
    write_exec_script(
        &bin_dir.join("lld"),
        "#!/bin/sh\necho 'lld: broken linker' >&2\nexit 1\n",
    );
    let lld_fail = check_compile_link(&dir, false);
    assert_eq!(lld_fail.status, CheckStatus::Fail);
    assert_eq!(lld_fail.exit_code, EXIT_COMPILE_LINK_FAILURE);
    assert!(lld_fail.remediation.is_some());
    assert!(
        lld_fail
            .errors
            .iter()
            .any(|e| e.contains("lld link") && e.contains("broken linker")),
        "errors={:?}",
        lld_fail.errors
    );

    // Broken rustc producing non-ELF garbage fails with exit code 15.
    write_exec_script(&bin_dir.join("lld"), MOCK_ELF_COMPILER_SCRIPT);
    write_exec_script(
        &bin_dir.join("rustc"),
        "#!/bin/sh\nout=\"\"\nprev=\"\"\nfor a in \"$@\"; do\n  if [ \"$prev\" = \"-o\" ]; then out=\"$a\"; prev=\"\"; continue; fi\n  if [ \"$a\" = \"-o\" ]; then prev=\"-o\"; fi\ndone\n[ -n \"$out\" ] && printf 'not-an-elf' > \"$out\"\nexit 0\n",
    );
    let non_elf_fail = check_compile_link(&dir, false);
    assert_eq!(non_elf_fail.status, CheckStatus::Fail);
    assert_eq!(non_elf_fail.exit_code, EXIT_COMPILE_LINK_FAILURE);
    assert!(
        non_elf_fail
            .errors
            .iter()
            .any(|e| e.contains("rustc") && e.contains("too small")),
        "errors={:?}",
        non_elf_fail.errors
    );

    // Broken bindgen failing to emit expected symbols fails with exit code 15.
    write_exec_script(&bin_dir.join("rustc"), MOCK_ELF_COMPILER_SCRIPT);
    write_exec_script(
        &bin_dir.join("bindgen"),
        "#!/bin/sh\nout=\"\"\nprev=\"\"\nfor a in \"$@\"; do\n  if [ \"$prev\" = \"--output\" ]; then out=\"$a\"; prev=\"\"; continue; fi\n  if [ \"$a\" = \"--output\" ]; then prev=\"--output\"; fi\ndone\n[ -n \"$out\" ] && printf '// empty\\n' > \"$out\"\nexit 0\n",
    );
    let bindgen_fail = check_compile_link(&dir, false);
    assert_eq!(bindgen_fail.status, CheckStatus::Fail);
    assert_eq!(bindgen_fail.exit_code, EXIT_COMPILE_LINK_FAILURE);
    assert!(
        bindgen_fail
            .errors
            .iter()
            .any(|e| e.contains("bindgen (tc162)") && e.contains("missing expected symbol")),
        "errors={:?}",
        bindgen_fail.errors
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn check_compile_link_parallel_matches_serial_error_order() {
    let dir = unique_test_dir("compile_link_parity");
    let bin_dir = dir.join("bin");
    let lld_log = dir.join("lld_invocations.log");

    // Fail deterministically on a mix of rustc no_std, rustc std, clang C11,
    // clang++ C++17, clang -c object (which must skip lld), and lld link.
    write_exec_script(
        &bin_dir.join("rustc"),
        r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  */nostd_tc18.elf) echo "rustc: broken tc18 nostd" >&2; exit 1 ;;
  */std_g4mh.elf) echo "rustc: broken g4mh std" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\064\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
    );
    write_exec_script(
        &bin_dir.join("clang"),
        r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  *c11_g3m.elf) echo "clang: broken g3m c11" >&2; exit 1 ;;
  *lld_tc162.o) echo "clang: broken tc162 obj" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\064\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
    );
    write_exec_script(
        &bin_dir.join("clang++"),
        r#"#!/bin/sh
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
case "$out" in
  *cpp17_tc162.elf) echo "clang++: broken tc162 cpp17" >&2; exit 1 ;;
esac
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${machine}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\064\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
    );
    write_exec_script(
        &bin_dir.join("lld"),
        &format!(
            r#"#!/bin/sh
out=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
printf '%s\n' "$out" >> '{}'
case "$out" in
  *lld_g4mh.elf) echo "lld: broken g4mh link" >&2; exit 1 ;;
esac
exit 0
"#,
            lld_log.display()
        ),
    );

    write_exec_script(&bin_dir.join("bindgen"), MOCK_BINDGEN_SCRIPT);
    write_exec_script(&bin_dir.join("cbindgen"), MOCK_CBINDGEN_SCRIPT);

    let serial = check_compile_link_with_workers(&dir, false, 1);
    assert_eq!(serial.status, CheckStatus::Fail);
    assert_eq!(serial.checked_count, 21);
    assert_eq!(serial.errors.len(), 6, "errors={:?}", serial.errors);
    assert!(serial.errors[0].contains("rustc no_std (tricore-tc18-unknown-none-eabi)"));
    assert!(serial.errors[1].contains("rustc std (rh850-g4mh-unknown-rustauto-eabi)"));
    assert!(serial.errors[2].contains("clang++ C++17 (tc162)"));
    assert!(serial.errors[3].contains("clang C11 (g3m)"));
    assert!(serial.errors[4].contains("clang object (tc162)"));
    assert!(serial.errors[5].contains("lld link (g4mh)"));

    // Verify lld was skipped when clang -c failed for tc162.
    let logged = fs::read_to_string(&lld_log).unwrap();
    assert!(!logged.contains("lld_tc162.elf"), "lld log={logged}");
    assert!(logged.contains("lld_g4mh.elf"), "lld log={logged}");

    // Verify 0-worker fallback matches 1-worker output.
    let zero_workers = check_compile_link_with_workers(&dir, false, 0);
    assert_eq!(zero_workers.status, serial.status);
    assert_eq!(zero_workers.checked_count, 21);
    assert_eq!(zero_workers.errors, serial.errors);

    // Verify multi-worker execution preserves exact deterministic error order.
    for _ in 0..8 {
        let parallel = check_compile_link_with_workers(&dir, false, 4);
        assert_eq!(parallel.status, serial.status);
        assert_eq!(parallel.checked_count, 21);
        assert_eq!(parallel.errors, serial.errors);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[cfg(unix)]
fn check_compile_link_executes_jobs_in_parallel_with_scoped_workers() {
    let dir = unique_test_dir("compile_link_parallel_barrier");
    let bin_dir = dir.join("bin");
    let barrier_dir = dir.join("barrier");
    fs::create_dir_all(&barrier_dir).unwrap();

    let barrier_script = format!(
        r#"#!/bin/sh
barrier_dir='{}'
: > "$barrier_dir/worker_$$"
i=0
while [ "$i" -lt 200 ]; do
  count=$(ls -1 "$barrier_dir" | wc -l)
  if [ "$count" -ge 2 ]; then
    break
  fi
  sleep 0.01
  i=$((i + 1))
done
count=$(ls -1 "$barrier_dir" | wc -l)
if [ "$count" -lt 2 ]; then
  echo "barrier timeout: expected at least 2 concurrent workers" >&2
  exit 1
fi
out=""
machine='\054\000'
prev=""
for arg in "$@"; do
  case "$arg" in
    *rh850*|*g3m*|*g4mh*) machine='\044\000' ;;
  esac
  if [ "$prev" = "-o" ]; then out="$arg"; prev=""; continue; fi
  if [ "$arg" = "-o" ]; then prev="-o"; fi
done
if [ -n "$out" ]; then
  printf "\177ELF\001\001\001\000\000\000\000\000\000\000\000\000\002\000${{machine}}\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\064\000\000\000\000\000\000\000\000\000\000\000" > "$out"
fi
exit 0
"#,
        barrier_dir.display()
    );

    for tool in ["rustc", "clang", "clang++", "lld"] {
        write_exec_script(&bin_dir.join(tool), &barrier_script);
    }
    write_exec_script(&bin_dir.join("bindgen"), MOCK_BINDGEN_SCRIPT);
    write_exec_script(&bin_dir.join("cbindgen"), MOCK_CBINDGEN_SCRIPT);

    let report = check_compile_link_with_workers(&dir, false, 4);
    assert_eq!(
        report.status,
        CheckStatus::Pass,
        "errors={:?}",
        report.errors
    );
    assert_eq!(report.checked_count, 21);
    assert!(report.errors.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn check_compile_link_does_not_overwrite_symlink_in_predicted_dir() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    const CHILD_ENV: &str = "RUSTAUTO_SELF_TEST_SYMLINK_CHILD";
    const CANARY_ENV: &str = "RUSTAUTO_SELF_TEST_CANARY_PATH";
    const PREFIX_ENV: &str = "RUSTAUTO_SELF_TEST_PREFIX_PATH";
    const SENTINEL: &[u8] = b"CANARY-MUST-NOT-BE-OVERWRITTEN\n";

    if std::env::var_os(CHILD_ENV).is_some() {
        let scratch_tmp = std::env::temp_dir();
        let canary_path =
            PathBuf::from(std::env::var_os(CANARY_ENV).expect("missing canary path env var"));
        let prefix_path =
            PathBuf::from(std::env::var_os(PREFIX_ENV).expect("missing prefix path env var"));
        let pid = std::process::id();
        let predicted_dir = scratch_tmp.join(format!("rustauto_self_test_{pid}_0_compile_link"));
        fs::create_dir(&predicted_dir).expect("failed to pre-create predicted dir");
        symlink(&canary_path, predicted_dir.join("nostd_smoke.rs"))
            .expect("failed to pre-plant nostd_smoke.rs symlink");
        let mut ro_perms = fs::metadata(&predicted_dir).unwrap().permissions();
        ro_perms.set_mode(0o555);
        fs::set_permissions(&predicted_dir, ro_perms).unwrap();

        let _report = check_compile_link(&prefix_path, false);

        let canary_after = fs::read(&canary_path).expect("failed to read canary file");
        assert_eq!(
            canary_after, SENTINEL,
            "canary file was overwritten through pre-planted symlink"
        );

        // Restore write permission so parent PrivateTempDir can clean up scratch_tmp.
        let mut rw_perms = fs::metadata(&predicted_dir).unwrap().permissions();
        rw_perms.set_mode(0o700);
        fs::set_permissions(&predicted_dir, rw_perms).unwrap();
        return;
    }

    let scratch_tmp = PrivateTempDir::new_with_suffix("rustauto_self_test", "symlink_scratch_tmp")
        .expect("failed to create scratch TMPDIR");
    let canary_dir = PrivateTempDir::new_with_suffix("rustauto_self_test", "symlink_canary_dir")
        .expect("failed to create canary dir");
    let empty_prefix =
        PrivateTempDir::new_with_suffix("rustauto_self_test", "symlink_empty_prefix")
            .expect("failed to create empty prefix");
    let canary_path = canary_dir.path().join("canary.txt");
    write_private_file(&canary_path, SENTINEL).expect("failed to write canary file");

    let exe = std::env::current_exe().expect("failed to locate test binary");
    let output = Command::new(exe)
        .arg("--exact")
        .arg("self_test::tests::check_compile_link_does_not_overwrite_symlink_in_predicted_dir")
        .arg("--nocapture")
        .env(CHILD_ENV, "1")
        .env(CANARY_ENV, &canary_path)
        .env(PREFIX_ENV, empty_prefix.path())
        .env("TMPDIR", scratch_tmp.path())
        .output()
        .expect("failed to spawn child test process");

    assert!(
        output.status.success(),
        "child regression test failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(&canary_path).expect("failed to read canary after child exit"),
        SENTINEL
    );
}

#[test]
fn resolve_default_prefix_fails_closed_for_nonexistent_explicit_and_exe_paths() {
    let base = crate::temp_fs::PrivateTempDir::new("resolve_prefix_nonexistent").unwrap();
    let missing = base.path().join("does_not_exist");
    let regular_file = base.path().join("not_a_dir");
    fs::write(&regular_file, b"file").unwrap();

    let err_missing = resolve_default_prefix(Some(&missing), None).unwrap_err();
    assert!(
        err_missing.reason.contains(&missing.display().to_string()),
        "err={err_missing}"
    );
    assert!(
        err_missing
            .checked
            .iter()
            .any(|c| c.contains(&missing.display().to_string())),
        "err={err_missing}"
    );

    let err_file = resolve_default_prefix(Some(&regular_file), None).unwrap_err();
    assert!(
        err_file
            .reason
            .contains(&regular_file.display().to_string()),
        "err={err_file}"
    );

    // Valid existing directory is accepted
    let valid_dir = base.path().join("existing_prefix");
    fs::create_dir_all(&valid_dir).unwrap();
    assert_eq!(
        resolve_default_prefix(Some(&valid_dir), None).unwrap(),
        valid_dir
    );
}

fn make_mock_toolchain_prefix(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(dir.join("lib/rustlib")).unwrap();
    fs::write(bin.join("rustc"), "").unwrap();
    fs::write(bin.join("clang"), "").unwrap();
    dir.to_path_buf()
}

#[test]
fn resolve_default_prefix_uses_rustauto_home_without_falling_back_to_home() {
    let base = crate::temp_fs::PrivateTempDir::new("resolve_prefix_rustauto_home").unwrap();
    let conflicting_home = base.path().join("home");
    make_mock_toolchain_prefix(&conflicting_home.join(".local/rustauto/current"));

    let custom_home = base.path().join("custom_rustauto_home");
    let custom_current = make_mock_toolchain_prefix(&custom_home.join("current"));
    make_mock_toolchain_prefix(&custom_home);

    let outside = base.path().join("outside");
    fs::create_dir_all(&outside).unwrap();

    let ctx = ToolchainDiscoveryContext {
        explicit: None,
        current_exe: None,
        current_dir: Some(&outside),
        home_dir: Some(&conflicting_home),
    };

    // 1. Resolves ${RUSTAUTO_HOME}/current over conflicting HOME.
    let resolved = resolve_default_prefix_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(resolved, custom_current);

    // 2. Falls back to ${RUSTAUTO_HOME} root when current is absent.
    fs::remove_dir_all(&custom_current).unwrap();
    let resolved = resolve_default_prefix_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(resolved, custom_home);

    // 3. Nonexistent RUSTAUTO_HOME fails closed rather than falling back to HOME/.local/rustauto.
    let missing_home = base.path().join("missing_rustauto_home");
    let err = resolve_default_prefix_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(missing_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap_err();
    assert!(
        !err.checked.iter().any(|c| c.contains(".local/rustauto")),
        "must not fall back to ~/.local/rustauto when RUSTAUTO_HOME is set: {:?}",
        err.checked
    );
}

#[test]
fn generate_manifest_with_precomputed_reuses_indexed_and_hashes_unindexed() {
    let dir = unique_test_dir("manifest_precomputed_reuse");
    fs::create_dir_all(dir.join("toolchain/bin")).unwrap();
    fs::write(dir.join("README.txt"), b"top-level-note\n").unwrap();
    fs::write(dir.join("toolchain/bin/rustc"), b"fake-rustc-binary").unwrap();
    fs::write(dir.join("toolchain/EXTRA_NOTE.txt"), b"unindexed-file\n").unwrap();
    // Existing MANIFEST.sha256 files (top-level and nested) must be excluded.
    fs::write(dir.join("MANIFEST.sha256"), b"stale\n").unwrap();
    fs::write(dir.join("toolchain/MANIFEST.sha256"), b"stale-nested\n").unwrap();

    // Provide a sentinel precomputed digest for toolchain/bin/rustc to prove reuse
    // without re-hashing, while leaving toolchain/EXTRA_NOTE.txt and README.txt unindexed.
    let sentinel_digest = "a".repeat(64);
    let mut precomputed = HashMap::new();
    precomputed.insert("bin/rustc".to_string(), sentinel_digest.clone());
    // Keys not matching the prefix must not be applied to top-level files.
    precomputed.insert("README.txt".to_string(), "b".repeat(64));

    let out_manifest = dir.join("out/MANIFEST.sha256");
    let count = generate_manifest_file_with_precomputed(
        &dir,
        &out_manifest,
        Some(("toolchain/", &precomputed)),
    )
    .expect("generate manifest with precomputed digests");
    assert_eq!(count, 3);

    let readme_digest = sha256_bytes(b"top-level-note\n");
    let extra_digest = sha256_bytes(b"unindexed-file\n");
    let expected = format!(
        "{readme_digest}  ./README.txt\n\
         {extra_digest}  ./toolchain/EXTRA_NOTE.txt\n\
         {sentinel_digest}  ./toolchain/bin/rustc\n"
    );
    let actual = fs::read_to_string(&out_manifest).unwrap();
    assert_eq!(actual, expected);

    // Also verify the all-precomputed path (no fallback hashing needed).
    let mut all_precomputed = HashMap::new();
    all_precomputed.insert("README.txt".to_string(), readme_digest.clone());
    all_precomputed.insert("toolchain/EXTRA_NOTE.txt".to_string(), extra_digest.clone());
    all_precomputed.insert("toolchain/bin/rustc".to_string(), sentinel_digest.clone());
    let all_out = dir.join("out/ALL_PRECOMPUTED.sha256");
    let all_count =
        generate_manifest_file_with_precomputed(&dir, &all_out, Some(("", &all_precomputed)))
            .expect("generate manifest with all digests precomputed");
    assert_eq!(all_count, 3);
    assert_eq!(fs::read_to_string(&all_out).unwrap(), expected);

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn generate_manifest_skips_symlinks_and_rejects_empty_regular_file_set() {
    use std::os::unix::fs::symlink;

    let dir = unique_test_dir("manifest_symlinks_and_empty");
    let outside = unique_test_dir("manifest_symlink_target");
    let target_file = outside.join("secret.txt");
    fs::write(&target_file, b"outside-content").unwrap();

    symlink(&target_file, dir.join("link_file.txt")).unwrap();
    symlink(&outside, dir.join("link_dir")).unwrap();
    fs::write(dir.join("MANIFEST.sha256"), b"existing-manifest\n").unwrap();

    // Only symlinks and MANIFEST.sha256 exist -> must fail with empty-directory error.
    let out_manifest = dir.join("MANIFEST.sha256");
    let err = generate_manifest_file(&dir, &out_manifest)
        .expect_err("directory with only symlinks and MANIFEST.sha256 must fail");
    assert!(
        err.contains("no regular files found to hash in"),
        "unexpected error: {err}"
    );

    // Add a regular file; symlinks must still be skipped while the regular file is hashed.
    fs::write(dir.join("real.txt"), b"real-payload").unwrap();
    let count = generate_manifest_file(&dir, &out_manifest)
        .expect("manifest should succeed once a regular file exists");
    assert_eq!(count, 1);
    let expected = format!("{}  ./real.txt\n", sha256_bytes(b"real-payload"));
    assert_eq!(fs::read_to_string(&out_manifest).unwrap(), expected);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn generate_manifest_supports_relative_output_path_without_parent_dir() {
    struct RemoveOnDrop(PathBuf);
    impl Drop for RemoveOnDrop {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    let dir = unique_test_dir("manifest_relative_out");
    fs::write(dir.join("alpha.txt"), b"alpha").unwrap();

    let rel_name = format!(
        ".rustauto_test_rel_manifest_{}_{}.sha256",
        std::process::id(),
        TEST_DIR_ID.fetch_add(1, Ordering::Relaxed)
    );
    let rel_path = Path::new(&rel_name);
    assert_eq!(rel_path.parent(), Some(Path::new("")));
    let _cleanup = RemoveOnDrop(rel_path.to_path_buf());

    let count = generate_manifest_file(&dir, rel_path)
        .expect("generate_manifest_file should handle relative path with empty parent");
    assert_eq!(count, 1);
    let expected = format!("{}  ./alpha.txt\n", sha256_bytes(b"alpha"));
    assert_eq!(fs::read_to_string(rel_path).unwrap(), expected);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn resolve_default_prefix_skips_standalone_exe_prefix_and_keeps_explicit_diagnostic_mode() {
    let base = crate::temp_fs::PrivateTempDir::new("resolve_prefix_standalone").unwrap();

    // Mock ~/.cargo/bin containing standalone rustauto-self-test plus rustup shims.
    let cargo_prefix = base.path().join("cargo");
    fs::create_dir_all(cargo_prefix.join("bin")).unwrap();
    fs::write(cargo_prefix.join("bin/rustc"), "").unwrap();
    fs::write(cargo_prefix.join("bin/cargo"), "").unwrap();
    let cargo_exe = cargo_prefix.join("bin/rustauto-self-test");
    fs::write(&cargo_exe, "").unwrap();

    let home = base.path().join("home");
    let home_current = make_mock_toolchain_prefix(&home.join(".local/rustauto/current"));

    let custom_home = base.path().join("custom_rustauto_home");
    let custom_current = make_mock_toolchain_prefix(&custom_home.join("current"));

    let staged_prefix = make_mock_toolchain_prefix(&base.path().join("staged_rc"));
    let staged_exe = staged_prefix.join("bin/rustauto-self-test");
    fs::write(&staged_exe, "").unwrap();

    let outside = base.path().join("outside");
    fs::create_dir_all(&outside).unwrap();

    // 1. Standalone install in ~/.cargo/bin skips ~/.cargo and resolves ${RUSTAUTO_HOME}/current.
    let ctx_cargo = ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&cargo_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let resolved = resolve_default_prefix_with_env(&ctx_cargo, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(resolved, custom_current);

    // 2. Without RUSTAUTO_HOME, standalone install resolves ~/.local/rustauto/current.
    let resolved = resolve_default_prefix_with_env(&ctx_cargo, |_| None).unwrap();
    assert_eq!(resolved, home_current);

    // 3. Staged rustauto-self-test inside a valid RustAuto prefix beats ${RUSTAUTO_HOME}/current.
    let ctx_staged = ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&staged_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let resolved = resolve_default_prefix_with_env(&ctx_staged, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(resolved, fs::canonicalize(&staged_prefix).unwrap());

    // 4. Explicit --prefix or RUSTAUTO_TOOLCHAIN_DIR pointing at an empty existing dir is accepted
    //    so run_self_test can report missing binaries.
    let empty_dir = base.path().join("broken_toolchain");
    fs::create_dir_all(&empty_dir).unwrap();
    let ctx_explicit = ToolchainDiscoveryContext {
        explicit: Some(&empty_dir),
        current_exe: Some(&cargo_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let explicit_resolved = resolve_default_prefix_with_env(&ctx_explicit, |_| None).unwrap();
    assert_eq!(explicit_resolved, empty_dir);
    let report = run_self_test(&SelfTestOptions {
        prefix: explicit_resolved,
        manifest_override: None,
        rustup_toolchain: None,
        skip_compile_check: true,
    });
    assert_eq!(report.exit_code, EXIT_BINARY_FAILURE);

    let env_resolved = resolve_default_prefix_with_env(&ctx_cargo, |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(empty_dir.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(env_resolved, empty_dir);

    // 5. Standalone install with no managed toolchain records skipped CurrentExe in error.checked.
    let empty_home = base.path().join("empty_home");
    fs::create_dir_all(&empty_home).unwrap();
    let ctx_missing = ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&cargo_exe),
        current_dir: Some(&outside),
        home_dir: Some(&empty_home),
    };
    let err = resolve_default_prefix_with_env(&ctx_missing, |_| None).unwrap_err();
    let canonical_cargo = fs::canonicalize(&cargo_prefix).unwrap();
    assert!(
        err.checked.iter().any(|entry| {
            entry.contains(&canonical_cargo.display().to_string())
                && entry.contains("skipped: missing RustAuto toolchain markers")
        }),
        "expected skipped CurrentExe context in checked: {:?}",
        err.checked
    );
}
