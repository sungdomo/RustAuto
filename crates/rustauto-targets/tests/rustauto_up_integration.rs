use std::fs;
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use rustauto_targets::ed25519::{
    encode_hex, public_key_from_seed as ed25519_public_key, sign as ed25519_sign,
};
use rustauto_targets::self_test::generate_manifest_file;

const TEST_SIGNING_SEED: [u8; 32] = [0x42; 32];
const UNTRUSTED_SIGNING_SEED: [u8; 32] = [0x99; 32];

fn rustauto_up_bin() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-up")
}

fn make_temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rustauto-up-integ-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_test_keypair(dir: &Path) -> (PathBuf, PathBuf, String) {
    let priv_path = dir.join("release.key");
    let pub_path = dir.join("release.pub");
    let pub_bytes = ed25519_public_key(&TEST_SIGNING_SEED);
    let pub_hex = encode_hex(&pub_bytes);
    fs::write(&priv_path, format!("{}\n", encode_hex(&TEST_SIGNING_SEED)))
        .expect("write test private key");
    fs::write(&pub_path, format!("{pub_hex}\n")).expect("write test public key");
    (priv_path, pub_path, pub_hex)
}

#[cfg(unix)]
fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write executable");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod 0755");
}

#[cfg(not(unix))]
fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write executable");
}

#[cfg(unix)]
fn create_mock_rustup(bin_dir: &Path, state_dir: &Path) {
    fs::create_dir_all(bin_dir).expect("create mock bin dir");
    fs::create_dir_all(state_dir).expect("create mock state dir");
    let script = r#"#!/bin/sh
set -eu
state="${MOCK_RUSTUP_STATE:?}"
if [ "${1:-}" = "--version" ]; then
  echo "rustup 1.27.0 (mock)"
  exit 0
fi
if [ "$1" = "toolchain" ] && [ "$2" = "link" ]; then
  printf '%s' "$4" > "${state}/$3"
elif [ "$1" = "toolchain" ] && [ "$2" = "uninstall" ]; then
  rm -f "${state}/$3"
elif [ "$1" = "toolchain" ] && [ "$2" = "list" ]; then
  for f in "${state}"/*; do
    [ -e "$f" ] || continue
    basename "$f"
  done | sort
else
  echo "unexpected rustup args: $*" >&2
  exit 2
fi
"#;
    write_executable(&bin_dir.join("rustup"), script);
}

fn create_synthetic_archive_dir(
    archive_dir: &Path,
    version: &str,
    signing_seed: Option<&[u8; 32]>,
) {
    let tc_dir = archive_dir.join("toolchain");
    let bin_dir = tc_dir.join("bin");
    fs::create_dir_all(&bin_dir).expect("create bin dir");
    fs::create_dir_all(tc_dir.join("lib")).expect("create lib dir");

    write_executable(
        &bin_dir.join("rustc"),
        &format!("#!/bin/sh\necho \"rustc {version} $*\"\n"),
    );
    write_executable(
        &bin_dir.join("cargo"),
        &format!("#!/bin/sh\necho \"cargo {version} $*\"\n"),
    );
    // Copy the real rustauto-up binary so persistent installation & post-delete execution work.
    let bin_name = if cfg!(windows) {
        "rustauto-up.exe"
    } else {
        "rustauto-up"
    };
    let dst_up = bin_dir.join(bin_name);
    fs::copy(rustauto_up_bin(), &dst_up).expect("copy rustauto-up binary");
    #[cfg(unix)]
    fs::set_permissions(&dst_up, fs::Permissions::from_mode(0o755)).expect("chmod rustauto-up");

    fs::write(
        tc_dir
            .join("lib")
            .join(format!("librustc_driver-{version}.so")),
        format!("driver-{version}\n"),
    )
    .expect("write dummy driver");

    let metadata = format!(
        "Product: RustAuto Compiler Distribution\nVersion: {version}\nRust_Baseline: 1.101.0\n"
    );
    fs::write(archive_dir.join("BUILD_METADATA.txt"), &metadata).expect("write top metadata");
    fs::write(tc_dir.join("BUILD_METADATA.txt"), &metadata).expect("write tc metadata");

    let sbom = format!("{{\"spdxVersion\":\"SPDX-2.3\",\"name\":\"rustauto-{version}\"}}\n");
    fs::write(archive_dir.join("SBOM.spdx.json"), &sbom).expect("write top sbom");
    fs::write(tc_dir.join("SBOM.spdx.json"), &sbom).expect("write tc sbom");

    let manifest_path = archive_dir.join("MANIFEST.sha256");
    generate_manifest_file(archive_dir, &manifest_path).expect("generate archive MANIFEST.sha256");

    if let Some(seed) = signing_seed {
        let manifest_bytes = fs::read(&manifest_path).expect("read MANIFEST.sha256");
        let sig = ed25519_sign(seed, &manifest_bytes);
        fs::write(
            archive_dir.join("MANIFEST.sha256.sig"),
            format!("ed25519:test-key:{}\n", encode_hex(&sig)),
        )
        .expect("write MANIFEST.sha256.sig");
    }
}

fn run_up(
    bin: &Path,
    args: &[&str],
    home: &Path,
    cwd: &Path,
    extra_path: Option<&Path>,
    rustup_state: Option<&Path>,
) -> Output {
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(cwd).env("RUSTAUTO_HOME", home);
    if let Some(p) = extra_path {
        let cur_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
        let sep = if cfg!(windows) { ";" } else { ":" };
        cmd.env("PATH", format!("{}{sep}{cur_path}", p.display()));
    }
    if let Some(state) = rustup_state {
        cmd.env("MOCK_RUSTUP_STATE", state);
    }
    cmd.output().expect("spawn rustauto-up")
}

#[test]
fn cli_help_version_and_invalid_usage() {
    let out = Command::new(rustauto_up_bin())
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("rustauto-up [--home <dir>] <command>"));
    for sub in [
        "list",
        "activate",
        "rollback",
        "verify",
        "uninstall",
        "which",
        "run",
        "install",
        "archive",
        "auth",
        "sign",
    ] {
        assert!(stdout.contains(sub), "help missing subcommand {sub}");
    }

    let ver = Command::new(rustauto_up_bin())
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).starts_with("rustauto-up "));

    let bad = Command::new(rustauto_up_bin())
        .arg("--unknown-flag")
        .output()
        .expect("run --unknown-flag");
    assert!(!bad.status.success());
}

#[cfg(unix)]
#[test]
fn post_delete_lifecycle_manifests_and_offline_roundtrip() {
    let root = make_temp_dir("lifecycle");
    let home = root.join("rustauto-home");
    let mock_bin = root.join("mock-bin");
    let rustup_state = root.join("rustup-state");
    create_mock_rustup(&mock_bin, &rustup_state);

    let (priv_key, pub_key, _) = write_test_keypair(&root);
    // Trust the test key under ${RUSTAUTO_HOME}/trusted-keys/ as well as via --public-key.
    fs::create_dir_all(home.join("trusted-keys")).expect("create trusted-keys");
    fs::copy(&pub_key, home.join("trusted-keys").join("test-release.pub"))
        .expect("install trusted public key");

    let archive_030 = root.join("rustauto-0.3.0-linux-x86_64");
    let archive_040 = root.join("rustauto-0.4.0-linux-x86_64");
    create_synthetic_archive_dir(&archive_030, "0.3.0", Some(&TEST_SIGNING_SEED));
    create_synthetic_archive_dir(&archive_040, "0.4.0", Some(&TEST_SIGNING_SEED));

    // 1. Install 0.3.0 (via --public-key) and 0.4.0 (via trusted-keys/) with --link, then delete archives.
    let bin = Path::new(rustauto_up_bin());
    let p1 = run_up(
        bin,
        &[
            "install",
            archive_030.to_str().unwrap(),
            "--link",
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        p1.status.success(),
        "install 0.3.0 failed: {}",
        String::from_utf8_lossy(&p1.stderr)
    );
    assert!(
        String::from_utf8_lossy(&p1.stdout).contains("Ed25519 signature verified"),
        "expected Ed25519 verification banner"
    );

    let p2 = run_up(
        bin,
        &["install", archive_040.to_str().unwrap(), "--link"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        p2.status.success(),
        "install 0.4.0 failed: {}",
        String::from_utf8_lossy(&p2.stderr)
    );

    // Delete the extracted archives to simulate post-delete usage.
    fs::remove_dir_all(&archive_030).expect("delete archive 0.3.0");
    fs::remove_dir_all(&archive_040).expect("delete archive 0.4.0");

    // Persistent binary must exist at ${RUSTAUTO_HOME}/bin/rustauto-up.
    let persistent_up = home.join("bin").join("rustauto-up");
    assert!(persistent_up.is_file());

    // 2. Lifecycle via persistent binary: list, verify (cryptographic + SHA-256), rollback, activate.
    let lst = run_up(
        &persistent_up,
        &["list"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(lst.status.success());
    let lst_out = String::from_utf8_lossy(&lst.stdout);
    assert!(lst_out.contains("* 0.4.0 (active)"));
    assert!(lst_out.contains("  0.3.0"));

    let ver_ok = run_up(
        &persistent_up,
        &["verify"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        ver_ok.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&ver_ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ver_ok.stdout).contains("signature OK via"));

    // 3. Project manifest resolution: rustauto.toml and rust-toolchain.toml fallback.
    let proj_toml = root.join("proj-toml");
    let proj_toml_sub = proj_toml.join("crates").join("ecu");
    fs::create_dir_all(&proj_toml_sub).expect("create proj-toml subdir");
    fs::write(proj_toml.join("rustauto.toml"), "version = \"0.3.0\"\n")
        .expect("write rustauto.toml");

    let which_toml = run_up(
        &persistent_up,
        &["which", "rustc"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(which_toml.status.success());
    assert_eq!(
        String::from_utf8_lossy(&which_toml.stdout).trim(),
        home.join("toolchains/0.3.0/bin/rustc").to_string_lossy()
    );

    let run_toml = run_up(
        &persistent_up,
        &["run", "rustc", "--version", "-C", "opt-level=2"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(run_toml.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_toml.stdout).trim(),
        "rustc 0.3.0 --version -C opt-level=2"
    );

    // Explicit --toolchain overrides rustauto.toml.
    let run_override = run_up(
        &persistent_up,
        &["run", "--toolchain", "0.4.0", "rustc", "--version"],
        &home,
        &proj_toml_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(run_override.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run_override.stdout).trim(),
        "rustc 0.4.0 --version"
    );

    // rust-toolchain.toml fallback.
    let proj_rt = root.join("proj-rt");
    let proj_rt_sub = proj_rt.join("src");
    fs::create_dir_all(&proj_rt_sub).expect("create proj-rt subdir");
    fs::write(
        proj_rt.join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"rustauto-0.3.0\"\n",
    )
    .expect("write rust-toolchain.toml");

    let which_rt = run_up(
        &persistent_up,
        &["which", "cargo"],
        &home,
        &proj_rt_sub,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(which_rt.status.success());
    assert_eq!(
        String::from_utf8_lossy(&which_rt.stdout).trim(),
        home.join("toolchains/0.3.0/bin/cargo").to_string_lossy()
    );

    // 4. Signed offline archive export + in-process .tar.gz reinstall round-trip in isolated RUSTAUTO_HOME.
    let bundle_path = root.join("exported-0.4.0.tar.gz");
    let arch = run_up(
        &persistent_up,
        &[
            "archive",
            "0.4.0",
            "--output",
            bundle_path.to_str().unwrap(),
            "--signing-key",
            priv_key.to_str().unwrap(),
        ],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(
        arch.status.success(),
        "archive failed: {}",
        String::from_utf8_lossy(&arch.stderr)
    );
    assert!(bundle_path.is_file());

    let airgapped_home = root.join("airgapped-home");
    let reinst = run_up(
        &persistent_up,
        &[
            "install",
            bundle_path.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &airgapped_home,
        &root,
        None,
        None,
    );
    assert!(
        reinst.status.success(),
        "offline reinstall failed: {}",
        String::from_utf8_lossy(&reinst.stderr)
    );
    let ag_tc = airgapped_home.join("toolchains").join("0.4.0");
    assert!(ag_tc.join("BUILD_METADATA.txt").is_file());
    assert!(ag_tc.join("SBOM.spdx.json").is_file());
    assert!(ag_tc.join("MANIFEST.sha256").is_file());
    assert!(ag_tc.join("MANIFEST.archive.sha256.sig").is_file());
    assert!(airgapped_home.join("bin").join("rustauto-up").is_file());

    let ag_verify = run_up(
        &airgapped_home.join("bin").join("rustauto-up"),
        &["verify", "--public-key", pub_key.to_str().unwrap()],
        &airgapped_home,
        &root,
        None,
        None,
    );
    assert!(
        ag_verify.status.success(),
        "airgapped verify failed: {}",
        String::from_utf8_lossy(&ag_verify.stderr)
    );

    // 5. Rollback, activate, and uninstall (persistent binary survives uninstalling active).
    let rb = run_up(
        &persistent_up,
        &["rollback"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(rb.status.success());
    assert_eq!(
        fs::read_link(home.join("current")).unwrap(),
        PathBuf::from("toolchains/0.3.0")
    );
    assert_eq!(
        fs::read_to_string(rustup_state.join("rustauto")).unwrap(),
        home.join("toolchains/0.3.0").to_string_lossy()
    );

    let act = run_up(
        &persistent_up,
        &["activate", "0.4.0"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(act.status.success());
    assert_eq!(
        fs::read_link(home.join("current")).unwrap(),
        PathBuf::from("toolchains/0.4.0")
    );

    let un_active = run_up(
        &persistent_up,
        &["uninstall", "0.4.0"],
        &home,
        &root,
        Some(&mock_bin),
        Some(&rustup_state),
    );
    assert!(un_active.status.success());
    assert!(!home.join("toolchains/0.4.0").exists());
    assert!(!rustup_state.join("rustauto-0.4.0").exists());
    assert!(persistent_up.is_file());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn install_rejects_corrupted_archive_without_modifying_target() {
    let root = make_temp_dir("corrupt");
    let home = root.join("rustauto-home");
    let (_, pub_key, _) = write_test_keypair(&root);

    let archive_ok = root.join("rustauto-0.4.0-ok");
    create_synthetic_archive_dir(&archive_ok, "0.4.0", Some(&TEST_SIGNING_SEED));

    let bin = Path::new(rustauto_up_bin());
    let ok = run_up(
        bin,
        &[
            "install",
            archive_ok.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        None,
        None,
    );
    assert!(
        ok.status.success(),
        "initial install failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );

    let sentinel = home.join("toolchains/0.4.0/SENTINEL");
    fs::write(&sentinel, "intact").expect("write sentinel");

    // Tamper with a file inside a copy of the archive without updating MANIFEST.sha256.
    let archive_bad = root.join("rustauto-0.4.0-bad");
    create_synthetic_archive_dir(&archive_bad, "0.4.0", Some(&TEST_SIGNING_SEED));
    fs::write(archive_bad.join("toolchain/bin/rustc"), "corrupted\n").expect("tamper rustc");

    let bad = run_up(
        bin,
        &[
            "install",
            archive_bad.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        None,
        None,
    );
    assert!(!bad.status.success());
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "intact");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn install_and_verify_reject_missing_tampered_and_untrusted_signatures() {
    let root = make_temp_dir("sig-reject");
    let home = root.join("rustauto-home");
    let (_, pub_key, _) = write_test_keypair(&root);
    let bin = Path::new(rustauto_up_bin());

    // 1. Missing MANIFEST.sha256.sig -> exit code 1, target untouched.
    let unsigned_dir = root.join("rustauto-0.4.0-unsigned");
    create_synthetic_archive_dir(&unsigned_dir, "0.4.0", None);
    let target_dir = home.join("toolchains/0.4.0");
    let res_missing = run_up(
        bin,
        &[
            "install",
            unsigned_dir.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        None,
        None,
    );
    assert_eq!(res_missing.status.code(), Some(1));
    assert!(
        !target_dir.exists(),
        "target dir must not be created when signature is missing"
    );

    // 2. Tampered MANIFEST.sha256.sig -> exit code 1, target untouched.
    let tampered_dir = root.join("rustauto-0.4.0-tampered");
    create_synthetic_archive_dir(&tampered_dir, "0.4.0", Some(&TEST_SIGNING_SEED));
    let mut bad_sig = fs::read_to_string(tampered_dir.join("MANIFEST.sha256.sig")).unwrap();
    let last = bad_sig.trim_end().chars().last().unwrap();
    let flipped = if last == '0' { '1' } else { '0' };
    bad_sig = format!(
        "{}{flipped}\n",
        &bad_sig.trim_end()[..bad_sig.trim_end().len() - 1]
    );
    fs::write(tampered_dir.join("MANIFEST.sha256.sig"), bad_sig).unwrap();

    let res_tampered = run_up(
        bin,
        &[
            "install",
            tampered_dir.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        None,
        None,
    );
    assert_eq!(res_tampered.status.code(), Some(1));
    assert!(
        !target_dir.exists(),
        "target dir must not be created when signature is tampered"
    );

    // 3. Signed by untrusted key -> exit code 1, target untouched.
    let untrusted_dir = root.join("rustauto-0.4.0-untrusted");
    create_synthetic_archive_dir(&untrusted_dir, "0.4.0", Some(&UNTRUSTED_SIGNING_SEED));
    let res_untrusted = run_up(
        bin,
        &[
            "install",
            untrusted_dir.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &home,
        &root,
        None,
        None,
    );
    assert_eq!(res_untrusted.status.code(), Some(1));
    assert!(
        !target_dir.exists(),
        "target dir must not be created when signed by untrusted key"
    );

    // 4. Explicit --allow-unsigned works ONLY for local dev builds and emits a clear warning.
    let res_allow = run_up(
        bin,
        &[
            "install",
            unsigned_dir.to_str().unwrap(),
            "--allow-unsigned",
        ],
        &home,
        &root,
        None,
        None,
    );
    assert!(
        res_allow.status.success(),
        "--allow-unsigned failed for local build: {}",
        String::from_utf8_lossy(&res_allow.stderr)
    );
    let allow_stderr = String::from_utf8_lossy(&res_allow.stderr);
    assert!(
        allow_stderr.contains("WARNING") && allow_stderr.contains("--allow-unsigned"),
        "expected explicit warning on stderr, got: {allow_stderr}"
    );

    // Verify without --allow-unsigned must fail on an unsigned installed toolchain.
    let res_verify_unsigned = run_up(bin, &["verify"], &home, &root, None, None);
    assert_eq!(res_verify_unsigned.status.code(), Some(1));

    // Verify with --allow-unsigned succeeds with warning.
    let res_verify_allow = run_up(
        bin,
        &["verify", "--allow-unsigned"],
        &home,
        &root,
        None,
        None,
    );
    assert!(res_verify_allow.status.success());

    // 5. --allow-unsigned must be rejected for remote HTTPS mirrors.
    let res_remote_unsigned = run_up(
        bin,
        &[
            "install",
            "0.4.0",
            "--mirror",
            "https://mirror.example.invalid/rustauto",
            "--allow-unsigned",
        ],
        &home,
        &root,
        None,
        None,
    );
    assert_eq!(res_remote_unsigned.status.code(), Some(1));
    let remote_err = String::from_utf8_lossy(&res_remote_unsigned.stderr);
    assert!(
        remote_err.contains("remote HTTPS mirror"),
        "expected remote --allow-unsigned rejection, got: {remote_err}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn https_mirror_install_via_proxy_custom_ca_and_auth() {
    // Requires python3, openssl, and curl in the test environment.
    for tool in ["python3", "openssl", "curl"] {
        if Command::new(tool).arg("--version").output().is_err() {
            return;
        }
    }

    let root = make_temp_dir("https-mirror");
    let home = root.join("rustauto-home");
    let mirror_root = root.join("mirror-www");
    let release_dir = mirror_root.join("releases").join("0.4.0");
    fs::create_dir_all(&release_dir).expect("create mirror release dir");

    let (priv_key, pub_key, pub_hex) = write_test_keypair(&root);

    // 1. Build a signed archive using `rustauto-up archive --signing-key`.
    let seed_home = root.join("seed-home");
    let seed_archive = root.join("seed-0.4.0");
    create_synthetic_archive_dir(&seed_archive, "0.4.0", Some(&TEST_SIGNING_SEED));
    let bin = Path::new(rustauto_up_bin());
    let seed_install = run_up(
        bin,
        &[
            "install",
            seed_archive.to_str().unwrap(),
            "--public-key",
            pub_key.to_str().unwrap(),
        ],
        &seed_home,
        &root,
        None,
        None,
    );
    assert!(seed_install.status.success());

    let host_target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let tarball_name = format!("rustauto-0.4.0-{host_target}.tar.gz");
    let tarball_path = release_dir.join(&tarball_name);
    let arch_out = run_up(
        bin,
        &[
            "archive",
            "0.4.0",
            "--output",
            tarball_path.to_str().unwrap(),
            "--signing-key",
            priv_key.to_str().unwrap(),
        ],
        &seed_home,
        &root,
        None,
        None,
    );
    assert!(
        arch_out.status.success(),
        "archive failed: {}",
        String::from_utf8_lossy(&arch_out.stderr)
    );

    // Also host the signed MANIFEST.sha256 + MANIFEST.sha256.sig and index.json on the mirror.
    let manifest_bytes = fs::read(seed_archive.join("MANIFEST.sha256")).unwrap();
    let manifest_sig = fs::read(seed_archive.join("MANIFEST.sha256.sig")).unwrap();
    fs::write(release_dir.join("MANIFEST.sha256"), &manifest_bytes).unwrap();
    fs::write(release_dir.join("MANIFEST.sha256.sig"), &manifest_sig).unwrap();

    let tarball_sha = rustauto_targets::sha256::sha256_file(&tarball_path).unwrap();
    let index_json = format!(
        r#"{{
  "schema_version": 1,
  "releases": [
    {{
      "version": "0.4.0",
      "target": "{host_target}",
      "archive": "releases/0.4.0/{tarball_name}",
      "archive_sha256": "{tarball_sha}",
      "manifest": "releases/0.4.0/MANIFEST.sha256",
      "signature": "releases/0.4.0/MANIFEST.sha256.sig"
    }}
  ]
}}
"#
    );
    fs::write(mirror_root.join("index.json"), index_json).unwrap();

    // 2. Generate a self-signed corporate CA + localhost TLS cert using openssl.
    let ca_key = root.join("ca.key");
    let ca_crt = root.join("ca.crt");
    let srv_key = root.join("srv.key");
    let srv_csr = root.join("srv.csr");
    let srv_crt = root.join("srv.crt");
    let ext_cfg = root.join("srv.ext");
    fs::write(
        &ext_cfg,
        "subjectAltName=IP:127.0.0.1,DNS:localhost\nbasicConstraints=CA:FALSE\n",
    )
    .unwrap();

    assert!(
        Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                ca_key.to_str().unwrap(),
                "-out",
                ca_crt.to_str().unwrap(),
                "-days",
                "1",
                "-subj",
                "/CN=RustAutoTestCorpCA",
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        Command::new("openssl")
            .args([
                "req",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                srv_key.to_str().unwrap(),
                "-out",
                srv_csr.to_str().unwrap(),
                "-subj",
                "/CN=127.0.0.1",
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        Command::new("openssl")
            .args([
                "x509",
                "-req",
                "-in",
                srv_csr.to_str().unwrap(),
                "-CA",
                ca_crt.to_str().unwrap(),
                "-CAkey",
                ca_key.to_str().unwrap(),
                "-CAcreateserial",
                "-out",
                srv_crt.to_str().unwrap(),
                "-days",
                "1",
                "-extfile",
                ext_cfg.to_str().unwrap(),
            ])
            .output()
            .unwrap()
            .status
            .success()
    );

    // 3. Start a local Python HTTPS server (requiring Bearer auth) + HTTP CONNECT proxy.
    let secret_token = "s3cr3t-corp-mirror-tok-987654";
    let server_script = root.join("mirror_and_proxy.py");
    let ports_file = root.join("ports.txt");
    let proxy_hits_file = root.join("proxy_hits.txt");
    fs::write(
        &server_script,
        r#"import http.server, os, select, socket, ssl, sys, threading

mirror_root, cert_file, key_file, expected_token, ports_file, hits_file = sys.argv[1:7]

class AuthHandler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=mirror_root, **kwargs)
    def do_GET(self):
        if self.headers.get("Authorization") != f"Bearer {expected_token}":
            self.send_response(401)
            self.end_headers()
            self.wfile.write(b"unauthorized\n")
            return
        super().do_GET()
    def log_message(self, fmt, *args):
        pass

https_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), AuthHandler)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(certfile=cert_file, keyfile=key_file)
https_srv.socket = ctx.wrap_socket(https_srv.socket, server_side=True)
https_port = https_srv.server_address[1]

class ConnectProxyHandler(http.server.BaseHTTPRequestHandler):
    def do_CONNECT(self):
        host, port_s = self.path.split(":", 1)
        port = int(port_s)
        with open(hits_file, "a") as hf:
            hf.write(f"CONNECT {host}:{port}\n")
        upstream = socket.create_connection((host, port), timeout=10)
        self.send_response(200, "Connection Established")
        self.end_headers()
        conns = [self.connection, upstream]
        try:
            while True:
                r, _, _ = select.select(conns, [], [], 5.0)
                if not r:
                    break
                for s in r:
                    data = s.recv(65536)
                    if not data:
                        return
                    target = upstream if s is self.connection else self.connection
                    target.sendall(data)
        finally:
            upstream.close()
    def log_message(self, fmt, *args):
        pass

proxy_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), ConnectProxyHandler)
proxy_port = proxy_srv.server_address[1]

t1 = threading.Thread(target=https_srv.serve_forever, daemon=True)
t2 = threading.Thread(target=proxy_srv.serve_forever, daemon=True)
t1.start()
t2.start()

with open(ports_file, "w") as pf:
    pf.write(f"{https_port} {proxy_port}\n")

t1.join()
"#,
    )
    .unwrap();

    let mut server_child = Command::new("python3")
        .args([
            server_script.to_str().unwrap(),
            mirror_root.to_str().unwrap(),
            srv_crt.to_str().unwrap(),
            srv_key.to_str().unwrap(),
            secret_token,
            ports_file.to_str().unwrap(),
            proxy_hits_file.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn python mirror+proxy server");

    // Wait for ports_file to appear.
    let mut ports_line = String::new();
    for _ in 0..100 {
        if let Ok(content) = fs::read_to_string(&ports_file)
            && !content.trim().is_empty()
        {
            ports_line = content;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let parts: Vec<&str> = ports_line.split_whitespace().collect();
    assert_eq!(parts.len(), 2, "mirror server failed to start");
    let mirror_url = format!("https://127.0.0.1:{}", parts[0]);
    let proxy_url = format!("http://127.0.0.1:{}", parts[1]);

    // 4. Configure project rustauto.toml (no auth token in rustauto.toml!).
    let proj_dir = root.join("ecu-project");
    fs::create_dir_all(&proj_dir).unwrap();
    let rustauto_toml_path = proj_dir.join("rustauto.toml");
    let rustauto_toml_content = format!(
        "[toolchain]\nversion = \"0.4.0\"\n\n[mirror]\nurl = \"{mirror_url}\"\nca_cert = \"{}\"\n\n[trust]\npublic_key = \"{pub_hex}\"\n",
        ca_crt.display()
    );
    fs::write(&rustauto_toml_path, &rustauto_toml_content).unwrap();

    // 5. Authenticate via `rustauto-up auth login --token-stdin`.
    let mut login_child = Command::new(bin)
        .args(["auth", "login", "--mirror", &mirror_url, "--token-stdin"])
        .current_dir(&proj_dir)
        .env("RUSTAUTO_HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn auth login");
    login_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{secret_token}\n").as_bytes())
        .unwrap();
    let login_out = login_child.wait_with_output().unwrap();
    assert!(
        login_out.status.success(),
        "auth login failed: {}",
        String::from_utf8_lossy(&login_out.stderr)
    );
    assert!(!String::from_utf8_lossy(&login_out.stdout).contains(secret_token));
    assert!(!String::from_utf8_lossy(&login_out.stderr).contains(secret_token));

    // Check credentials.toml permissions (0600 on Unix).
    let creds_mode = fs::metadata(home.join("credentials.toml"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(creds_mode, 0o600);

    // Check `auth status` does not expose token.
    let status_out = run_up(
        bin,
        &["auth", "status", "--mirror", &mirror_url],
        &home,
        &proj_dir,
        None,
        None,
    );
    assert!(status_out.status.success());
    let status_stdout = String::from_utf8_lossy(&status_out.stdout);
    assert!(status_stdout.contains("authenticated"));
    assert!(!status_stdout.contains(secret_token));

    // 6. Run `rustauto-up install` with no positional args (reads version, mirror, ca_cert, public_key from rustauto.toml)
    //    routed through HTTPS_PROXY!
    let install_out = Command::new(bin)
        .arg("install")
        .current_dir(&proj_dir)
        .env("RUSTAUTO_HOME", &home)
        .env("HTTPS_PROXY", &proxy_url)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .expect("run mirror install");
    let inst_stdout = String::from_utf8_lossy(&install_out.stdout);
    let inst_stderr = String::from_utf8_lossy(&install_out.stderr);
    assert!(
        install_out.status.success(),
        "mirror install failed:\nstdout: {inst_stdout}\nstderr: {inst_stderr}"
    );
    assert!(inst_stdout.contains("Ed25519 signature verified"));
    assert!(!inst_stdout.contains(secret_token));
    assert!(!inst_stderr.contains(secret_token));

    // Verify traffic actually traversed the HTTP CONNECT proxy.
    let proxy_hits = fs::read_to_string(&proxy_hits_file).unwrap_or_default();
    assert!(
        proxy_hits.contains("CONNECT 127.0.0.1:"),
        "expected HTTPS_PROXY CONNECT hits, got: {proxy_hits}"
    );

    // Verify rustauto.toml was never modified and contains no token.
    assert_eq!(
        fs::read_to_string(&rustauto_toml_path).unwrap(),
        rustauto_toml_content
    );
    assert!(
        !fs::read_to_string(&rustauto_toml_path)
            .unwrap()
            .contains(secret_token)
    );

    // 7. Logout, verify credentials are removed, and test RUSTAUTO_MIRROR_TOKEN env var fallback.
    let logout_out = run_up(
        bin,
        &["auth", "logout", "--mirror", &mirror_url],
        &home,
        &proj_dir,
        None,
        None,
    );
    assert!(logout_out.status.success());

    let home2 = root.join("rustauto-home-env-token");
    let env_install = Command::new(bin)
        .arg("install")
        .current_dir(&proj_dir)
        .env("RUSTAUTO_HOME", &home2)
        .env("HTTPS_PROXY", &proxy_url)
        .env("RUSTAUTO_MIRROR_TOKEN", secret_token)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .output()
        .expect("run env-token mirror install");
    assert!(
        env_install.status.success(),
        "env-token mirror install failed: {}",
        String::from_utf8_lossy(&env_install.stderr)
    );
    assert!(!String::from_utf8_lossy(&env_install.stdout).contains(secret_token));
    assert!(!String::from_utf8_lossy(&env_install.stderr).contains(secret_token));

    let _ = server_child.kill();
    let _ = server_child.wait();
    let _ = fs::remove_dir_all(&root);
}
