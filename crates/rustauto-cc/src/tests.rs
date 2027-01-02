use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rustauto-cc-test-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_executable(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    let seq = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("exec");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, content).expect("write script");
    let mut perms = fs::metadata(&tmp).expect("stat script").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&tmp, perms).expect("chmod +x");
    fs::rename(&tmp, path).expect("rename script into place");
}

fn make_mock_toolchain(root: &Path, log_file: &Path) {
    let logger = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$0 $*\" >> '{}'\n",
        log_file.display()
    );
    for tool in ["clang", "clang++", "llvm-ar"] {
        write_executable(&root.join("bin").join(tool), &logger);
    }
    // Create realistic sysroot include directories and bundled libclang.so for bindgen tests
    fs::create_dir_all(root.join("lib/clang/22/include")).expect("clang resource include");
    fs::write(root.join("lib/libclang.so"), b"mock-libclang").expect("mock libclang.so");
    fs::create_dir_all(root.join("lib/clang-runtimes/tricore/tc162/include"))
        .expect("tc162 include");
    fs::create_dir_all(root.join("lib/clang-runtimes/rh850/g4mh/include")).expect("g4mh include");
}

#[test]
fn maps_all_six_shipped_target_jsons() {
    let targets_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../targets");
    let expected = [
        (
            "tricore-tc162-unknown-none-eabi",
            "tricore-unknown-none-eabi",
            "tc37x",
            Vec::<String>::new(),
        ),
        (
            "tricore-tc18-unknown-none-eabi",
            "tricore-unknown-none-eabi",
            "tc49x",
            Vec::<String>::new(),
        ),
        (
            "rh850-g3m-unknown-none-eabi",
            "rh850-unknown-none-eabi",
            "rh850g3m",
            Vec::<String>::new(),
        ),
        (
            "rh850-g4mh-unknown-none-eabi",
            "rh850-unknown-none-eabi",
            "rh850g4mh",
            Vec::<String>::new(),
        ),
        (
            "rh850-g3m-unknown-none-ccrh",
            "rh850-unknown-none-eabi",
            "rh850g3m",
            vec!["-mabi=ccrh".to_string()],
        ),
        (
            "rh850-g4mh-unknown-none-ccrh",
            "rh850-unknown-none-eabi",
            "rh850g4mh",
            vec!["-mabi=ccrh".to_string()],
        ),
    ];

    let mut json_count = 0usize;
    for entry in fs::read_dir(&targets_dir).expect("read targets/") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        json_count += 1;
        let stem = path.file_stem().and_then(|s| s.to_str()).expect("stem");
        let from_triple = TargetConfig::from_target(stem).expect("resolve by triple");
        let from_path =
            TargetConfig::from_target(path.to_str().expect("utf8 path")).expect("resolve path");
        let from_json = TargetConfig::from_json_file(&path).expect("parse target JSON");
        assert_eq!(from_triple, from_path);
        assert_eq!(from_triple, from_json);

        let &(_, exp_triple, exp_cpu, ref exp_flags) = expected
            .iter()
            .find(|(name, _, _, _)| *name == stem)
            .unwrap_or_else(|| panic!("unexpected target JSON in targets/: {stem}"));
        assert_eq!(from_triple.clang_triple, exp_triple);
        assert_eq!(from_triple.cpu, exp_cpu);
        assert_eq!(from_triple.extra_flags, *exp_flags);
    }
    assert_eq!(json_count, 6, "expected exactly 6 target JSONs in targets/");
}

#[test]
fn maps_std_targets_and_rejects_unknown_target() {
    let tc18_std =
        TargetConfig::from_target("tricore-tc18-unknown-rustauto-eabi").expect("tc18 std");
    assert_eq!(tc18_std.clang_triple, "tricore-unknown-none-eabi");
    assert_eq!(tc18_std.cpu, "tc49x");
    assert!(tc18_std.extra_flags.is_empty());

    let err = TargetConfig::from_target("x86_64-unknown-linux-gnu").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("unsupported RustAuto target"));
    assert!(msg.contains("rh850-g4mh-unknown-none-ccrh"));
}

#[test]
fn discovers_toolchain_via_env_and_rustc_and_refuses_host_fallback() {
    let tmp = TempDir::new("discover");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    // 1. RUSTAUTO_TOOLCHAIN_DIR
    let tc = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root.display().to_string()),
        _ => None,
    })
    .expect("discover via RUSTAUTO_TOOLCHAIN_DIR");
    assert_eq!(tc.bin_dir(), tc_root.join("bin"));

    // 2. RUSTC parent dir containing clang
    let rustc_direct = tc_root.join("bin/rustc");
    write_executable(&rustc_direct, "#!/bin/sh\nexit 0\n");
    let tc_from_rustc = Toolchain::discover_with_env("rh850-g4mh-unknown-none-ccrh", |k| match k {
        "RUSTC" => Some(rustc_direct.display().to_string()),
        _ => None,
    })
    .expect("discover via RUSTC parent dir");
    assert_eq!(tc_from_rustc.bin_dir(), tc_root.join("bin"));
    assert_eq!(tc_from_rustc.target().extra_flags, vec!["-mabi=ccrh"]);

    // 3. RUSTC --print sysroot
    let rustc_wrapper = tmp.path().join("wrapper/rustc");
    write_executable(
        &rustc_wrapper,
        &format!("#!/bin/sh\necho '{}'\n", tc_root.display()),
    );
    let mut attempt = 0;
    let tc_from_sysroot = loop {
        match Toolchain::discover_with_env("rh850-g3m-unknown-none-eabi", |k| match k {
            "RUSTC" => Some(rustc_wrapper.display().to_string()),
            _ => None,
        }) {
            Ok(tc) => break tc,
            Err(Error::ToolchainNotFound { .. }) if attempt < 20 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => panic!("discover via RUSTC --print sysroot: {err}"),
        }
    };
    assert_eq!(tc_from_sysroot.bin_dir(), tc_root.join("bin"));

    // 4. Missing env vars must fail rather than falling back to host clang
    let err =
        Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |_| None).unwrap_err();
    assert!(err.to_string().contains("refusing to fall back"));

    // 5. Partial toolchain missing llvm-ar must fail cleanly
    let partial = tmp.path().join("partial");
    write_executable(&partial.join("bin/clang"), "#!/bin/sh\nexit 0\n");
    write_executable(&partial.join("bin/clang++"), "#!/bin/sh\nexit 0\n");
    let err = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(partial.display().to_string()),
        _ => None,
    })
    .unwrap_err();
    assert!(err.to_string().contains("llvm-ar"));
}

#[test]
fn discovers_toolchain_env_precedence_and_home_current() {
    let tmp = TempDir::new("discover-precedence");
    let tc_dir = tmp.path().join("tc_dir");
    let tc_prefix = tmp.path().join("tc_prefix");
    let tc_env = tmp.path().join("tc_env");
    let home = tmp.path().join("home");
    let home_current = home.join(".local/rustauto/current");
    let home_default = home.join(".local/rustauto");
    let log_file = tmp.path().join("calls.log");

    for dir in [&tc_dir, &tc_prefix, &tc_env, &home_current, &home_default] {
        make_mock_toolchain(dir, &log_file);
    }

    // 1. RUSTAUTO_TOOLCHAIN_DIR wins over RUSTAUTO_PREFIX and RUSTAUTO_TOOLCHAIN.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_dir.display().to_string()),
        "RUSTAUTO_PREFIX" => Some(tc_prefix.display().to_string()),
        "RUSTAUTO_TOOLCHAIN" => Some(tc_env.display().to_string()),
        "HOME" => Some(home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_TOOLCHAIN_DIR");
    assert_eq!(resolved.root_dir(), tc_dir);

    // 2. RUSTAUTO_PREFIX wins over RUSTAUTO_TOOLCHAIN.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_PREFIX" => Some(tc_prefix.display().to_string()),
        "RUSTAUTO_TOOLCHAIN" => Some(tc_env.display().to_string()),
        "HOME" => Some(home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_PREFIX");
    assert_eq!(resolved.root_dir(), tc_prefix);

    // 3. RUSTAUTO_TOOLCHAIN wins over ~/.local/rustauto/current.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN" => Some(tc_env.display().to_string()),
        "HOME" => Some(home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_TOOLCHAIN");
    assert_eq!(resolved.root_dir(), tc_env);

    // 4. ~/.local/rustauto/current wins over ~/.local/rustauto.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "HOME" => Some(home.display().to_string()),
        _ => None,
    })
    .expect("~/.local/rustauto/current");
    assert_eq!(resolved.root_dir(), home_current);

    // 5. ~/.local/rustauto is used when current is absent.
    fs::remove_dir_all(&home_current).unwrap();
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "HOME" => Some(home.display().to_string()),
        _ => None,
    })
    .expect("~/.local/rustauto");
    assert_eq!(resolved.root_dir(), home_default);
}

#[test]
fn discovers_toolchain_via_rustauto_home_without_home_fallback() {
    let tmp = TempDir::new("discover-rustauto-home");
    let log_file = tmp.path().join("calls.log");

    let conflicting_home = tmp.path().join("home");
    let home_current = conflicting_home.join(".local/rustauto/current");
    make_mock_toolchain(&home_current, &log_file);

    let custom_home = tmp.path().join("custom_rustauto_home");
    let custom_current = custom_home.join("current");
    make_mock_toolchain(&custom_current, &log_file);
    make_mock_toolchain(&custom_home, &log_file);

    // 1. RUSTAUTO_HOME/current wins over RUSTAUTO_HOME root and conflicting HOME.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_HOME" => Some(format!("  {}  ", custom_home.display())),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_HOME/current");
    assert_eq!(resolved.root_dir(), custom_current);

    // 2. Explicit toolchain env vars still take precedence over RUSTAUTO_HOME.
    let explicit_tc = tmp.path().join("explicit_tc");
    make_mock_toolchain(&explicit_tc, &log_file);
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN" => Some(explicit_tc.display().to_string()),
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_TOOLCHAIN over RUSTAUTO_HOME");
    assert_eq!(resolved.root_dir(), explicit_tc);

    // 3. Removing RUSTAUTO_HOME/current falls back to RUSTAUTO_HOME root (not HOME).
    fs::remove_dir_all(&custom_current).unwrap();
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .expect("RUSTAUTO_HOME root");
    assert_eq!(resolved.root_dir(), custom_home);

    // 4. Empty/missing RUSTAUTO_HOME does NOT fall back to ~/.local/rustauto and mentions RUSTAUTO_HOME.
    let empty_custom = tmp.path().join("empty_custom_home");
    fs::create_dir_all(&empty_custom).unwrap();
    let err = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_HOME" => Some(empty_custom.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("RUSTAUTO_HOME"),
        "error missing RUSTAUTO_HOME: {msg}"
    );
    assert!(msg.contains("refusing to fall back"), "error={msg}");

    // 5. Blank/whitespace RUSTAUTO_HOME is ignored and falls back to HOME/.local/rustauto/current.
    let resolved = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
        "RUSTAUTO_HOME" => Some("   ".to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .expect("blank RUSTAUTO_HOME falls back to HOME");
    assert_eq!(resolved.root_dir(), home_current);
}

#[test]
fn build_invokes_clang_clangxx_and_llvm_ar_with_expected_flags() {
    let tmp = TempDir::new("build");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "rh850-g4mh-unknown-none-ccrh").expect("tc");
    let out_dir = tmp.path().join("out");
    let archive = tc
        .build()
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .define("AUTOSAR_MODE", Some("1"))
        .thin_lto(true)
        .out_dir(&out_dir)
        .emit_cargo_directives(false)
        .compile("mixed_native")
        .expect("mock build");

    assert_eq!(archive, out_dir.join("libmixed_native.a"));
    let calls = fs::read_to_string(&log_file).expect("read log");
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3);

    let clang_line = lines[..2]
        .iter()
        .copied()
        .find(|line| line.contains("/bin/clang "))
        .expect("clang invocation in log");
    assert!(clang_line.contains("--target=rh850-unknown-none-eabi"));
    assert!(clang_line.contains("-mcpu=rh850g4mh"));
    assert!(clang_line.contains("-mabi=ccrh"));
    assert!(clang_line.contains("-ffreestanding"));
    assert!(clang_line.contains("-flto=thin"));
    assert!(clang_line.contains("-DAUTOSAR_MODE=1"));

    let clangxx_line = lines[..2]
        .iter()
        .copied()
        .find(|line| line.contains("/bin/clang++ "))
        .expect("clang++ invocation in log");
    assert!(clangxx_line.contains("-std=c++17"));
    assert!(clangxx_line.contains("-fno-exceptions"));
    assert!(clangxx_line.contains("-fno-rtti"));

    assert!(lines[2].contains("/bin/llvm-ar rcsD "));
    assert!(lines[2].contains("libmixed_native.a"));
    let idx_c = lines[2]
        .find("00_sensor_c.o")
        .expect("00_sensor_c.o in llvm-ar args");
    let idx_cpp = lines[2]
        .find("01_ctrl_cpp.o")
        .expect("01_ctrl_cpp.o in llvm-ar args");
    assert!(idx_c < idx_cpp);
}

#[test]
fn resolves_worker_count_priority_and_clamping() {
    use crate::build::resolve_worker_count;

    // Explicit Build::jobs takes highest priority over NUM_JOBS and available_parallelism.
    assert_eq!(resolve_worker_count(Some(2), Some("8"), Some(16), 10), 2);
    // NUM_JOBS takes priority over available_parallelism when explicit jobs is unset.
    assert_eq!(resolve_worker_count(None, Some("4"), Some(16), 10), 4);
    // Whitespace around NUM_JOBS is trimmed.
    assert_eq!(resolve_worker_count(None, Some(" 3 "), Some(16), 10), 3);
    // Invalid or zero NUM_JOBS falls back to available_parallelism.
    assert_eq!(resolve_worker_count(None, Some("0"), Some(6), 10), 6);
    assert_eq!(
        resolve_worker_count(None, Some("not-a-num"), Some(6), 10),
        6
    );
    assert_eq!(resolve_worker_count(None, Some(""), Some(6), 10), 6);
    // Fallback to 1 when everything is unset.
    assert_eq!(resolve_worker_count(None, None, None, 10), 1);
    // Clamping to 1..=source_count (single-file build clamps to 1, explicit 0 clamps to 1).
    assert_eq!(resolve_worker_count(Some(8), Some("8"), Some(8), 1), 1);
    assert_eq!(resolve_worker_count(Some(8), Some("8"), Some(8), 3), 3);
    assert_eq!(resolve_worker_count(Some(0), Some("8"), Some(8), 4), 1);
}

#[test]
fn build_parallel_concurrency_overlap_and_job_limit() {
    let tmp = TempDir::new("parallel-concurrency");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let active_dir = tmp.path().join("active");
    let lock_dir = tmp.path().join("lock");
    let max_file = tmp.path().join("max_active.txt");
    fs::create_dir_all(&active_dir).expect("create active dir");

    let mock_clang = format!(
        "#!/bin/sh\n\
             set -eu\n\
             active_dir='{}'\n\
             lock_dir='{}'\n\
             max_file='{}'\n\
             marker=\"$active_dir/$$\"\n\
             : > \"$marker\"\n\
             while ! mkdir \"$lock_dir\" 2>/dev/null; do :; done\n\
             cur=$(ls -1 \"$active_dir\" | wc -l | tr -d ' ')\n\
             prev=0\n\
             if [ -f \"$max_file\" ]; then prev=$(cat \"$max_file\"); fi\n\
             if [ \"$cur\" -gt \"$prev\" ]; then printf '%s\\n' \"$cur\" > \"$max_file\"; fi\n\
             rmdir \"$lock_dir\"\n\
             sleep 0.12\n\
             rm -f \"$marker\"\n",
        active_dir.display(),
        lock_dir.display(),
        max_file.display(),
    );
    write_executable(&tc_root.join("bin/clang"), &mock_clang);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let sources: Vec<String> = (0..8).map(|i| format!("csrc/file_{i}.c")).collect();

    // 1. NUM_JOBS=1 enforces serial execution (max 1 concurrent compiler).
    let _ = fs::remove_file(&max_file);
    let mut build = tc.build();
    build
        .files(&sources)
        .out_dir(tmp.path().join("out_env1"))
        .emit_cargo_directives(false);
    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_stderr(
            "env1",
            |k| (k == "NUM_JOBS").then(|| "1".to_string()),
            &mut stderr_buf,
        )
        .expect("compile with NUM_JOBS=1");
    let max_env1: usize = fs::read_to_string(&max_file)
        .expect("read max_file")
        .trim()
        .parse()
        .expect("parse max_env1");
    assert_eq!(
        max_env1, 1,
        "NUM_JOBS=1 must run at most 1 compiler at a time"
    );

    // 2. Explicit .jobs(1) overrides NUM_JOBS=4.
    let _ = fs::remove_file(&max_file);
    let mut build = tc.build();
    build
        .files(&sources)
        .jobs(1)
        .out_dir(tmp.path().join("out_jobs1"))
        .emit_cargo_directives(false);
    stderr_buf.clear();
    build
        .compile_with_env_and_stderr(
            "jobs1",
            |k| (k == "NUM_JOBS").then(|| "4".to_string()),
            &mut stderr_buf,
        )
        .expect("compile with .jobs(1)");
    let max_jobs1: usize = fs::read_to_string(&max_file)
        .expect("read max_file")
        .trim()
        .parse()
        .expect("parse max_jobs1");
    assert_eq!(max_jobs1, 1, ".jobs(1) must override NUM_JOBS=4");

    // 3. NUM_JOBS=4 runs multiple compilers concurrently, bounded to <= 4.
    let _ = fs::remove_file(&max_file);
    let mut build = tc.build();
    build
        .files(&sources)
        .out_dir(tmp.path().join("out_env4"))
        .emit_cargo_directives(false);
    stderr_buf.clear();
    build
        .compile_with_env_and_stderr(
            "env4",
            |k| (k == "NUM_JOBS").then(|| "4".to_string()),
            &mut stderr_buf,
        )
        .expect("compile with NUM_JOBS=4");
    let max_env4: usize = fs::read_to_string(&max_file)
        .expect("read max_file")
        .trim()
        .parse()
        .expect("parse max_env4");
    assert!(
        (2..=4).contains(&max_env4),
        "expected concurrent overlap in 2..=4 with NUM_JOBS=4, got {max_env4}"
    );
}

#[test]
fn build_parallel_failure_deterministic_stderr_and_fail_fast() {
    let tmp = TempDir::new("parallel-failure");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let started_log = tmp.path().join("started.log");
    let mock_clang = format!(
        "#!/bin/sh\n\
             set -eu\n\
             src=''\n\
             while [ $# -gt 0 ]; do\n\
               if [ \"$1\" = \"-c\" ]; then src=\"$2\"; shift 2; continue; fi\n\
               shift\n\
             done\n\
             printf '%s\\n' \"$src\" >> '{}'\n\
             case \"$src\" in\n\
               *src_0.c)\n\
                 sleep 0.08\n\
                 printf 'diag-0-stdout\\n'\n\
                 printf 'diag-0-stderr\\n' >&2\n\
                 exit 0\n\
                 ;;\n\
               *src_1.c)\n\
                 sleep 0.18\n\
                 printf 'diag-1-stderr\\n' >&2\n\
                 exit 11\n\
                 ;;\n\
               *src_2.c)\n\
                 sleep 0.02\n\
                 printf 'diag-2-stderr\\n' >&2\n\
                 exit 22\n\
                 ;;\n\
               *src_3.c)\n\
                 sleep 0.12\n\
                 printf 'diag-3-stderr\\n' >&2\n\
                 exit 0\n\
                 ;;\n\
               *)\n\
                 sleep 0.05\n\
                 exit 0\n\
                 ;;\n\
             esac\n",
        started_log.display()
    );
    write_executable(&tc_root.join("bin/clang"), &mock_clang);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let sources: Vec<String> = (0..8).map(|i| format!("csrc/src_{i}.c")).collect();
    let mut build = tc.build();
    build
        .files(&sources)
        .jobs(4)
        .out_dir(tmp.path().join("out"))
        .emit_cargo_directives(false);

    let mut stderr_buf = Vec::new();
    let err = build
        .compile_with_env_and_stderr("fail_test", |_| None, &mut stderr_buf)
        .expect_err("expected compilation failure");

    match err {
        Error::CommandFailed { status_code, .. } => {
            assert_eq!(
                status_code,
                Some(11),
                "expected lowest-index failure (src_1 exit 11), not earlier-finishing src_2 (exit 22)"
            );
        }
        other => panic!("expected Error::CommandFailed, got {other:?}"),
    }

    let stderr_text = String::from_utf8(stderr_buf).expect("utf8 stderr");
    let pos0_out = stderr_text
        .find("diag-0-stdout")
        .expect("stdout captured to stderr");
    let pos0_err = stderr_text
        .find("diag-0-stderr")
        .expect("src_0 stderr present");
    let pos1 = stderr_text
        .find("diag-1-stderr")
        .expect("src_1 stderr present");
    let pos2 = stderr_text
        .find("diag-2-stderr")
        .expect("src_2 stderr present");
    let pos3 = stderr_text
        .find("diag-3-stderr")
        .expect("src_3 stderr present");
    assert!(
        pos0_out < pos0_err && pos0_err < pos1 && pos1 < pos2 && pos2 < pos3,
        "diagnostics must be flushed in ascending source-index order, got:\n{stderr_text}"
    );

    // Fail-fast: remaining queued jobs (src_4..src_7) must not start after src_2 fails at 20ms.
    let started = fs::read_to_string(&started_log).expect("read started log");
    let started_count = started.lines().count();
    assert_eq!(
        started_count, 4,
        "expected only the 4 in-flight jobs to start before fail-fast stop, got:\n{started}"
    );

    // llvm-ar must not have been invoked.
    assert!(
        !log_file.exists(),
        "llvm-ar should not be invoked when compilation fails"
    );
}

#[test]
fn build_parallel_preserves_archive_object_order_regardless_of_completion_order() {
    let tmp = TempDir::new("parallel-determinism");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    // Sleep longer for lower indices so higher-index files finish first.
    let mock_clang = "#!/bin/sh\n\
            set -eu\n\
            src=''\n\
            while [ $# -gt 0 ]; do\n\
              if [ \"$1\" = \"-c\" ]; then src=\"$2\"; shift 2; continue; fi\n\
              shift\n\
            done\n\
            case \"$src\" in\n\
              *f0.c) sleep 0.15 ;;\n\
              *f1.c) sleep 0.12 ;;\n\
              *f2.c) sleep 0.09 ;;\n\
              *f3.c) sleep 0.06 ;;\n\
              *f4.c) sleep 0.03 ;;\n\
              *f5.c) sleep 0.01 ;;\n\
            esac\n";
    write_executable(&tc_root.join("bin/clang"), mock_clang);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let out_dir = tmp.path().join("out");
    let sources: Vec<String> = (0..6).map(|i| format!("csrc/f{i}.c")).collect();
    tc.build()
        .files(&sources)
        .jobs(4)
        .out_dir(&out_dir)
        .emit_cargo_directives(false)
        .compile("ordered_lib")
        .expect("parallel compile");

    let calls = fs::read_to_string(&log_file).expect("read calls.log");
    let ar_line = calls
        .lines()
        .find(|l| l.contains("/bin/llvm-ar rcsD "))
        .expect("llvm-ar line");
    let expected_objects: Vec<String> = (0..6)
        .map(|i| out_dir.join(format!("{i:02}_f{i}.o")).display().to_string())
        .collect();
    let expected_tail = expected_objects.join(" ");
    assert!(
        ar_line.ends_with(&expected_tail),
        "expected llvm-ar to receive objects in exact registration order:\nexpected tail: {expected_tail}\nactual line:   {ar_line}"
    );
}

#[test]
fn bindgen_builds_sysroot_args_and_fails_cleanly_when_missing() {
    let tmp = TempDir::new("bindgen");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let mut bg = tc.bindgen();
    bg.header("csrc/mixed_native.h")
        .include("csrc")
        .allowlist_function("c_sensor_scale")
        .emit_cargo_directives(false);

    let clang_args = bg.clang_args();
    assert!(clang_args.contains(&"--target=tricore-unknown-none-eabi".to_string()));
    assert!(clang_args.contains(&"-mcpu=tc37x".to_string()));
    assert!(clang_args.contains(&"-ffreestanding".to_string()));
    assert!(
        clang_args
            .iter()
            .any(|a| a.ends_with("lib/clang/22/include"))
    );
    assert!(
        clang_args
            .iter()
            .any(|a| a.ends_with("lib/clang-runtimes/tricore/tc162/include"))
    );

    // Missing bindgen must fail with clear diagnostic (without suggesting online cargo install)
    let missing_err = bg.resolve_bindgen_bin_with_env(|_| None).unwrap_err();
    let missing_msg = missing_err.to_string();
    assert!(missing_msg.contains("bindgen CLI not found"));
    assert!(
        !missing_msg.contains("cargo install"),
        "missing bindgen diagnostic must not suggest online cargo install: {missing_msg}"
    );

    // Bundled <prefix>/bin/bindgen takes precedence over PATH, while RUSTAUTO_BINDGEN overrides both
    let bundled_bg = tc_root.join("bin/bindgen");
    write_executable(&bundled_bg, "#!/bin/sh\nexit 0\n");
    let path_dir = tmp.path().join("path-bin");
    let path_bg = path_dir.join("bindgen");
    write_executable(&path_bg, "#!/bin/sh\nexit 1\n");
    let resolved_bundled = bg
        .resolve_bindgen_bin_with_env(|k| match k {
            "PATH" => Some(path_dir.display().to_string()),
            _ => None,
        })
        .expect("bundled bindgen");
    assert_eq!(resolved_bundled, bundled_bg);

    let override_bg = tmp.path().join("override-bindgen");
    write_executable(&override_bg, "#!/bin/sh\nexit 0\n");
    let resolved_override = bg
        .resolve_bindgen_bin_with_env(|k| match k {
            "RUSTAUTO_BINDGEN" => Some(override_bg.display().to_string()),
            "PATH" => Some(path_dir.display().to_string()),
            _ => None,
        })
        .expect("RUSTAUTO_BINDGEN override");
    assert_eq!(resolved_override, override_bg);

    // Bundled lib/libclang.so is resolved by default; LIBCLANG_PATH overrides it; missing libclang.so fails closed
    let resolved_libclang = bg
        .resolve_libclang_path_with_env(|_| None)
        .expect("bundled libclang");
    assert_eq!(resolved_libclang, tc_root.join("lib"));

    let custom_libclang_dir = tmp.path().join("custom-libclang");
    fs::create_dir_all(&custom_libclang_dir).expect("custom libclang dir");
    let resolved_custom_libclang = bg
        .resolve_libclang_path_with_env(|k| match k {
            "LIBCLANG_PATH" => Some(custom_libclang_dir.display().to_string()),
            _ => None,
        })
        .expect("LIBCLANG_PATH override");
    assert_eq!(resolved_custom_libclang, custom_libclang_dir);

    let bad_libclang = bg
        .resolve_libclang_path_with_env(|k| match k {
            "LIBCLANG_PATH" => Some("/nonexistent/libclang".to_string()),
            _ => None,
        })
        .unwrap_err();
    assert!(bad_libclang.to_string().contains("LIBCLANG_PATH"));

    fs::remove_file(tc_root.join("lib/libclang.so")).expect("remove mock libclang.so");
    let missing_libclang = bg.resolve_libclang_path_with_env(|_| None).unwrap_err();
    assert!(
        missing_libclang
            .to_string()
            .contains("refusing to fall back silently to host system libclang.so"),
        "unexpected missing libclang error: {missing_libclang}"
    );
    fs::write(tc_root.join("lib/libclang.so"), b"mock-libclang").expect("restore mock libclang.so");

    // Mock bindgen execution
    let mock_bg = tmp.path().join("bin/mock-bindgen");
    write_executable(
        &mock_bg,
        "#!/bin/sh\nout=''\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--output\" ]; then out=\"$2\"; shift 2; continue; fi\n  shift\ndone\nprintf 'pub const MOCK_OK: i32 = 1;\\n' > \"$out\"\n",
    );
    let out_rs = tmp.path().join("gen/bindings.rs");
    let default_args = bg.cli_args(&out_rs).expect("default cli_args");
    assert!(
        default_args
            .windows(2)
            .any(|w| w == ["--rust-target", "1.85"]),
        "expected default --rust-target 1.85 in bindgen args: {default_args:?}"
    );
    assert!(
        default_args
            .windows(2)
            .any(|w| w == ["--rust-edition", "2024"]),
        "expected default --rust-edition 2024 in bindgen args: {default_args:?}"
    );
    let mut bg_custom = bg.clone();
    bg_custom.rust_target(Some("1.88"));
    let custom_args = bg_custom.cli_args(&out_rs).expect("custom cli_args");
    assert!(
        custom_args
            .windows(2)
            .any(|w| w == ["--rust-target", "1.88"]),
        "expected overridden --rust-target 1.88 in bindgen args: {custom_args:?}"
    );
    let mut bg_none = bg.clone();
    bg_none.rust_target(None);
    let none_args = bg_none.cli_args(&out_rs).expect("none cli_args");
    assert!(
        !none_args.iter().any(|a| a == "--rust-target"),
        "expected --rust-target to be omitted when set to None: {none_args:?}"
    );

    let mut attempt = 0;
    loop {
        match bg.bindgen_bin(&mock_bg).generate(&out_rs) {
            Ok(()) => break,
            Err(Error::CommandSpawn { ref source, .. })
                if source.kind() == std::io::ErrorKind::ExecutableFileBusy && attempt < 20 =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => panic!("generate with mock bindgen: {e}"),
        }
    }
    let generated = fs::read_to_string(&out_rs).expect("read generated bindings");
    assert!(generated.contains("MOCK_OK"));
}

#[test]
fn inherits_opt_level_and_emits_safety_flags_with_overrides() {
    let tmp = TempDir::new("safety-flags");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");

    // 1. Default inherits OPT_LEVEL and CARGO_MANIFEST_DIR, emits -fstack-size-section and -ffile-prefix-map.
    let build = tc.build();
    let args_oz = build
        .compile_args_for_with_env(false, &|k| match k {
            "OPT_LEVEL" => Some("z".to_string()),
            "CARGO_MANIFEST_DIR" => Some("/workspace/my-ecu".to_string()),
            _ => None,
        })
        .expect("compile_args_for oz");
    assert!(args_oz.contains(&"-Oz".to_string()));
    assert!(args_oz.contains(&"-fstack-size-section".to_string()));
    assert!(args_oz.contains(&"-ffile-prefix-map=/workspace/my-ecu=/src".to_string()));

    // 2. Falls back to -O2 when OPT_LEVEL is unset and omits -ffile-prefix-map when CARGO_MANIFEST_DIR is unset.
    let args_fallback = build
        .compile_args_for_with_env(false, &|_| None)
        .expect("compile_args_for fallback");
    assert!(args_fallback.contains(&"-O2".to_string()));
    assert!(args_fallback.contains(&"-fstack-size-section".to_string()));
    assert!(
        !args_fallback
            .iter()
            .any(|a| a.starts_with("-ffile-prefix-map="))
    );

    // 3. Explicit .opt_level(...) overrides OPT_LEVEL; opt-out methods suppress safety flags.
    let mut custom_build = tc.build();
    custom_build
        .opt_level("0")
        .stack_size_section(false)
        .file_prefix_map(None);
    let args_custom = custom_build
        .compile_args_for_with_env(true, &|k| match k {
            "OPT_LEVEL" => Some("z".to_string()),
            "CARGO_MANIFEST_DIR" => Some("/workspace/my-ecu".to_string()),
            _ => None,
        })
        .expect("compile_args_for custom");
    assert!(args_custom.contains(&"-O0".to_string()));
    assert!(!args_custom.contains(&"-Oz".to_string()));
    assert!(!args_custom.contains(&"-fstack-size-section".to_string()));
    assert!(
        !args_custom
            .iter()
            .any(|a| a.starts_with("-ffile-prefix-map="))
    );

    // 4. Explicit .file_prefix_map(Some(...)) emits custom mapping even when CARGO_MANIFEST_DIR is unset.
    let mut explicit_map_build = tc.build();
    explicit_map_build.file_prefix_map(Some("/custom/root=/ecu"));
    let args_explicit_map = explicit_map_build
        .compile_args_for_with_env(false, &|_| None)
        .expect("compile_args_for explicit_map");
    assert!(args_explicit_map.contains(&"-ffile-prefix-map=/custom/root=/ecu".to_string()));

    // 5. Explicit -ffile-prefix-map=... via .flag() suppresses automatic CARGO_MANIFEST_DIR mapping.
    let mut manual_flag_build = tc.build();
    manual_flag_build.flag("-ffile-prefix-map=/manual=/src");
    let args_manual_flag = manual_flag_build
        .compile_args_for_with_env(false, &|k| match k {
            "CARGO_MANIFEST_DIR" => Some("/workspace/my-ecu".to_string()),
            _ => None,
        })
        .expect("compile_args_for manual_flag");
    let prefix_maps: Vec<&String> = args_manual_flag
        .iter()
        .filter(|a| a.starts_with("-ffile-prefix-map="))
        .collect();
    assert_eq!(
        prefix_maps,
        vec![&"-ffile-prefix-map=/manual=/src".to_string()]
    );
}

#[test]
fn wraps_compiler_with_safety_check_and_supports_opt_out_and_fallback() {
    let tmp = TempDir::new("safety-launcher");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");

    // 1. Without bin/rustauto-safety-check, default falls back to direct clang, while .safety_check(true) errors.
    let mut required_build = tc.build();
    required_build
        .file("csrc/sensor.c")
        .safety_check(true)
        .out_dir(tmp.path().join("out_req"))
        .emit_cargo_directives(false);
    let mut stderr_buf = Vec::new();
    let err = required_build
        .compile_with_env_and_stderr("req", |_| None, &mut stderr_buf)
        .unwrap_err();
    assert!(err.to_string().contains("rustauto-safety-check"));

    // 2. When RUSTC_WRAPPER points to rustauto-safety-check (and toolchain bin/ lacks it), wrapper is used.
    let wrapper_log = tmp.path().join("wrapper.log");
    let ext_wrapper = tmp.path().join("ext/rustauto-safety-check");
    write_executable(
        &ext_wrapper,
        &format!(
            "#!/bin/sh\nprintf 'WRAP %s\\n' \"$*\" >> '{}'\nexec \"$@\"\n",
            wrapper_log.display()
        ),
    );
    let mut wrapper_env_build = tc.build();
    wrapper_env_build
        .file("csrc/sensor.c")
        .out_dir(tmp.path().join("out_env_wrap"))
        .emit_cargo_directives(false);
    stderr_buf.clear();
    wrapper_env_build
        .compile_with_env_and_stderr(
            "env_wrap",
            |k| match k {
                "RUSTC_WRAPPER" => Some(ext_wrapper.display().to_string()),
                "OPT_LEVEL" => Some("0".to_string()),
                "CARGO_MANIFEST_DIR" => Some("/repo/crate".to_string()),
                _ => None,
            },
            &mut stderr_buf,
        )
        .expect("compile via RUSTC_WRAPPER");
    let wrap_entries = fs::read_to_string(&wrapper_log).expect("read wrapper log");
    assert!(wrap_entries.contains("/bin/clang "));
    assert!(wrap_entries.contains("-O0"));
    assert!(wrap_entries.contains("-fstack-size-section"));
    assert!(wrap_entries.contains("-ffile-prefix-map=/repo/crate=/src"));

    // Non-rustauto-safety-check RUSTC_WRAPPER (e.g., sccache) must be ignored.
    let fake_sccache = tmp.path().join("ext/sccache");
    write_executable(&fake_sccache, "#!/bin/sh\nexit 99\n");
    let resolved_sccache = tc
        .build()
        .resolve_safety_check_bin_with_env(&|k| match k {
            "RUSTC_WRAPPER" => Some(fake_sccache.display().to_string()),
            _ => None,
        })
        .expect("resolve sccache");
    assert_eq!(resolved_sccache, None);

    // 3. Install bin/rustauto-safety-check in toolchain; verify both clang and clang++ are wrapped.
    let tc_wrapper_log = tmp.path().join("tc_wrapper.log");
    let tc_wrapper = tc_root.join("bin/rustauto-safety-check");
    write_executable(
        &tc_wrapper,
        &format!(
            "#!/bin/sh\nprintf 'TC_WRAP %s\\n' \"$*\" >> '{}'\nexec \"$@\"\n",
            tc_wrapper_log.display()
        ),
    );

    let _ = fs::remove_file(&log_file);
    let mut wrapped_build = tc.build();
    wrapped_build
        .file("csrc/a.c")
        .cpp_file("csrc/b.cpp")
        .out_dir(tmp.path().join("out_tc_wrap"))
        .emit_cargo_directives(false);
    stderr_buf.clear();
    wrapped_build
        .compile_with_env_and_stderr(
            "tc_wrap",
            |k| match k {
                "CARGO_MANIFEST_DIR" => Some("/repo/app".to_string()),
                _ => None,
            },
            &mut stderr_buf,
        )
        .expect("compile via toolchain rustauto-safety-check");

    let tc_wrap_calls = fs::read_to_string(&tc_wrapper_log).expect("read tc wrapper log");
    let tc_wrap_lines: Vec<&str> = tc_wrap_calls.lines().collect();
    assert_eq!(tc_wrap_lines.len(), 2);
    assert!(tc_wrap_lines.iter().any(|l| l.contains("/bin/clang ")));
    assert!(tc_wrap_lines.iter().any(|l| l.contains("/bin/clang++ ")));
    assert!(
        tc_wrap_lines
            .iter()
            .all(|l| l.contains("-fstack-size-section")
                && l.contains("-ffile-prefix-map=/repo/app=/src"))
    );

    // 4. RUSTAUTO_SAFETY_CHECK=0 and RUSTAUTO_SAFETY_CHECK=false opt out of wrapper invocation.
    for opt_out_val in ["0", "false"] {
        let _ = fs::remove_file(&tc_wrapper_log);
        let mut opt_out_build = tc.build();
        opt_out_build
            .file("csrc/a.c")
            .out_dir(tmp.path().join(format!("out_optout_{opt_out_val}")))
            .emit_cargo_directives(false);
        stderr_buf.clear();
        opt_out_build
            .compile_with_env_and_stderr(
                "optout",
                |k| (k == "RUSTAUTO_SAFETY_CHECK").then(|| opt_out_val.to_string()),
                &mut stderr_buf,
            )
            .expect("compile with RUSTAUTO_SAFETY_CHECK opt-out");
        assert!(
            !tc_wrapper_log.exists(),
            "rustauto-safety-check must not run when RUSTAUTO_SAFETY_CHECK={opt_out_val}"
        );
    }

    // 5. .safety_check(false) opts out even when bin/rustauto-safety-check exists.
    let _ = fs::remove_file(&tc_wrapper_log);
    let mut builder_opt_out = tc.build();
    builder_opt_out
        .file("csrc/a.c")
        .safety_check(false)
        .out_dir(tmp.path().join("out_builder_optout"))
        .emit_cargo_directives(false);
    stderr_buf.clear();
    builder_opt_out
        .compile_with_env_and_stderr("builder_optout", |_| None, &mut stderr_buf)
        .expect("compile with .safety_check(false)");
    assert!(
        !tc_wrapper_log.exists(),
        "rustauto-safety-check must not run when .safety_check(false) is set"
    );
}

#[test]
fn build_detects_rustauto_cov_mode_mcdc_and_emits_rerun_directive() {
    let tmp = TempDir::new("cov-mcdc");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let out_dir = tmp.path().join("out");

    // Mirrors examples/cargo-c-ffi-demo/build.rs without any edits to build.rs.
    let mut build = tc.build();
    build
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .include("csrc")
        .header("csrc/mixed_native.h")
        .out_dir(&out_dir);

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_io(
            "mixed_native",
            |k| match k {
                "RUSTAUTO_COV_MODE" => Some("mcdc".to_string()),
                "NUM_JOBS" => Some("1".to_string()),
                _ => None,
            },
            &mut stdout_buf,
            &mut stderr_buf,
        )
        .expect("compile with RUSTAUTO_COV_MODE=mcdc");

    let directives = String::from_utf8(stdout_buf).expect("utf8 cargo directives");
    assert!(
        directives.contains("cargo:rerun-if-env-changed=RUSTAUTO_HOME\n"),
        "missing rerun-if-env-changed=RUSTAUTO_HOME in:\n{directives}"
    );
    assert!(
        directives.contains("cargo:rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST\n"),
        "missing rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST in:\n{directives}"
    );
    assert!(
        directives.contains("cargo:rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST_DIR\n"),
        "missing rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST_DIR in:\n{directives}"
    );
    assert!(
        directives.contains("cargo:rerun-if-env-changed=RUSTAUTO_COV_MODE\n"),
        "missing rerun-if-env-changed=RUSTAUTO_COV_MODE in:\n{directives}"
    );

    let calls = fs::read_to_string(&log_file).expect("read calls.log");
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3);

    let clang_line = lines
        .iter()
        .copied()
        .find(|l| l.contains("/bin/clang "))
        .expect("clang invocation");
    let clangxx_line = lines
        .iter()
        .copied()
        .find(|l| l.contains("/bin/clang++ "))
        .expect("clang++ invocation");

    for line in [clang_line, clangxx_line] {
        assert!(
            line.contains("-fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc -O0 -g"),
            "expected MC/DC flags in invocation: {line}"
        );
        assert!(
            !line.contains("-O2"),
            "MC/DC build must override -O2 with -O0: {line}"
        );
    }
}

#[test]
fn build_coverage_mode_off_overrides_env_and_unset_env_is_bit_identical() {
    let tmp = TempDir::new("cov-override");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi").expect("tc");

    // 1. Default build when RUSTAUTO_COV_MODE is unset produces no coverage flags.
    let default_build = tc.build();
    let default_c = default_build
        .compile_args_for_with_env(false, &|_| None)
        .expect("default c args");
    let default_cpp = default_build
        .compile_args_for_with_env(true, &|_| None)
        .expect("default cpp args");
    for args in [&default_c, &default_cpp] {
        assert!(args.contains(&"-O2".to_string()));
        assert!(args.contains(&"-g".to_string()));
        assert!(!args.contains(&"-fprofile-instr-generate".to_string()));
        assert!(!args.contains(&"-fcoverage-mapping".to_string()));
        assert!(!args.contains(&"-fcoverage-mcdc".to_string()));
    }

    // 2. Explicit CoverageMode::Off overrides RUSTAUTO_COV_MODE=mcdc and stays bit-identical.
    let mut opt_out = tc.build();
    opt_out.coverage_mode(CoverageMode::Off);
    let opt_out_c = opt_out
        .compile_args_for_with_env(false, &|k| (k == ENV_COV_MODE).then(|| "mcdc".to_string()))
        .expect("opt_out c args");
    let opt_out_cpp = opt_out
        .compile_args_for_with_env(true, &|k| (k == ENV_COV_MODE).then(|| "mcdc".to_string()))
        .expect("opt_out cpp args");
    assert_eq!(opt_out_c, default_c);
    assert_eq!(opt_out_cpp, default_cpp);

    // 3. Explicit CoverageMode::Mcdc enables flags even when env is unset and debug(false).
    let mut forced_mcdc = tc.build();
    forced_mcdc.debug(false).coverage_mode(CoverageMode::Mcdc);
    let forced_c = forced_mcdc
        .compile_args_for_with_env(false, &|_| None)
        .expect("forced mcdc args");
    assert!(forced_c.contains(&"-fprofile-instr-generate".to_string()));
    assert!(forced_c.contains(&"-fcoverage-mapping".to_string()));
    assert!(forced_c.contains(&"-fcoverage-mcdc".to_string()));
    assert!(forced_c.contains(&"-O0".to_string()));
    assert!(forced_c.contains(&"-g".to_string()));
}

#[test]
fn depfile_parser_handles_continuations_escapes_and_deduplication() {
    let sample = "\
out/my\\ obj.o: csrc/driver.c include/z_reg.h \\\n\
  include/a_base.h \\\r\n\
  include/dir\\ with\\ spaces/regs\\#1.h include/a_base.h include/$$var.h\n\
include/a_base.h:\n";
    let deps = depfile::parse_depfile(sample);
    assert_eq!(
        deps,
        vec![
            "csrc/driver.c".to_string(),
            "include/$var.h".to_string(),
            "include/a_base.h".to_string(),
            "include/dir with spaces/regs#1.h".to_string(),
            "include/z_reg.h".to_string(),
        ]
    );
}

#[test]
fn build_passes_md_mf_and_emits_rerun_directives_for_transitive_headers() {
    let tmp = TempDir::new("build-depfile");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let mock_clang = format!(
        "#!/bin/sh\n\
             set -eu\n\
             printf '%s\\n' \"$0 $*\" >> '{}'\n\
             mf=''; obj=''; src=''\n\
             while [ $# -gt 0 ]; do\n\
               case \"$1\" in\n\
                 -MF) mf=\"$2\"; shift 2 ;;\n\
                 -o) obj=\"$2\"; shift 2 ;;\n\
                 -c) src=\"$2\"; shift 2 ;;\n\
                 *) shift ;;\n\
               esac\n\
             done\n\
             if [ -n \"$mf\" ]; then\n\
               printf '%s: %s include/top.h \\\\\\n  include/nested/reg_defs.h \\\\\\n  include/shared\\ dir/common.h\\n' \"$obj\" \"$src\" > \"$mf\"\n\
             fi\n",
        log_file.display()
    );
    write_executable(&tc_root.join("bin/clang"), &mock_clang);
    write_executable(&tc_root.join("bin/clang++"), &mock_clang);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let out_dir = tmp.path().join("out");
    let mut build = tc.build();
    build
        .file("csrc/driver.c")
        .cpp_file("csrc/ctrl.cpp")
        .header("include/explicit_hint.h")
        .out_dir(&out_dir);

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_io(
            "dep_demo",
            |k| (k == "NUM_JOBS").then(|| "1".to_string()),
            &mut stdout_buf,
            &mut stderr_buf,
        )
        .expect("compile with depfiles");

    let calls = fs::read_to_string(&log_file).expect("read calls.log");
    assert!(
        calls.contains("-MD -MF "),
        "expected -MD -MF in compiler invocations:\n{calls}"
    );
    assert!(
        calls.contains("00_driver.d") && calls.contains("01_ctrl.d"),
        "expected per-object .d paths in compiler invocations:\n{calls}"
    );

    let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
    let rerun_lines: Vec<&str> = directives
        .lines()
        .filter(|l| l.starts_with("cargo:rerun-if-changed="))
        .collect();
    // Sources and explicit header emitted first, followed by sorted, deduplicated depfile headers.
    assert_eq!(
        rerun_lines,
        vec![
            "cargo:rerun-if-changed=csrc/driver.c",
            "cargo:rerun-if-changed=csrc/ctrl.cpp",
            "cargo:rerun-if-changed=include/explicit_hint.h",
            "cargo:rerun-if-changed=include/nested/reg_defs.h",
            "cargo:rerun-if-changed=include/shared dir/common.h",
            "cargo:rerun-if-changed=include/top.h",
        ]
    );
}

#[test]
fn bindgen_passes_depfile_and_emits_rerun_directives_for_transitive_headers() {
    let tmp = TempDir::new("bindgen-depfile");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let mock_bg = tmp.path().join("bin/mock-bindgen");
    let bg_log = tmp.path().join("bindgen.log");
    write_executable(
        &mock_bg,
        &format!(
            "#!/bin/sh\n\
                 set -eu\n\
                 printf '%s\\n' \"$*\" >> '{}'\n\
                 out=''; dep=''\n\
                 while [ $# -gt 0 ]; do\n\
                   case \"$1\" in\n\
                     --output) out=\"$2\"; shift 2 ;;\n\
                     --depfile) dep=\"$2\"; shift 2 ;;\n\
                     *) shift ;;\n\
                   esac\n\
                 done\n\
                 printf 'pub const OK: i32 = 1;\\n' > \"$out\"\n\
                 printf '%s: csrc/top.h \\\\\\n  csrc/sub/z_hw.h \\\\\\n  csrc/sub/a_types.h\\n' \"$out\" > \"$dep\"\n",
            bg_log.display()
        ),
    );

    let out_rs = tmp.path().join("gen/bindings.rs");
    let mut bg = tc.bindgen();
    bg.header("csrc/top.h").bindgen_bin(&mock_bg);

    let cli_args = bg.cli_args(&out_rs).expect("cli_args");
    assert!(cli_args.contains(&"--depfile".to_string()));
    let dep_idx = cli_args
        .iter()
        .position(|a| a == "--depfile")
        .expect("--depfile position");
    assert_eq!(cli_args[dep_idx + 1], format!("{}.d", out_rs.display()));

    let mut stdout_buf = Vec::new();
    bg.generate_with_io(&out_rs, &mut stdout_buf)
        .expect("bindgen generate with depfile");

    let logged = fs::read_to_string(&bg_log).expect("read bindgen.log");
    assert!(
        logged.contains("--depfile "),
        "expected --depfile in bindgen invocation:\n{logged}"
    );

    let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
    assert!(
        directives.contains("cargo:rerun-if-env-changed=RUSTAUTO_HOME\n"),
        "missing rerun-if-env-changed=RUSTAUTO_HOME in:\n{directives}"
    );
    let rerun_lines: Vec<&str> = directives
        .lines()
        .filter(|l| l.starts_with("cargo:rerun-if-changed="))
        .collect();
    assert_eq!(
        rerun_lines,
        vec![
            "cargo:rerun-if-changed=csrc/top.h",
            "cargo:rerun-if-changed=csrc/sub/a_types.h",
            "cargo:rerun-if-changed=csrc/sub/z_hw.h",
        ]
    );
}

#[test]
fn env_parsing_rejects_invalid_cov_mode_and_safety_check_and_accepts_all_valid_booleans() {
    // CoverageMode::from_env_value valid values
    assert_eq!(
        CoverageMode::from_env_value("mcdc").expect("mcdc"),
        CoverageMode::Mcdc
    );
    assert_eq!(
        CoverageMode::from_env_value(" MCDC ").expect("MCDC"),
        CoverageMode::Mcdc
    );
    for off_val in [
        "", "  ", "off", "OFF", "0", "false", "FALSE", "none", "None",
    ] {
        assert_eq!(
            CoverageMode::from_env_value(off_val).expect(off_val),
            CoverageMode::Off,
            "expected CoverageMode::Off for '{off_val}'"
        );
    }

    // Invalid RUSTAUTO_COV_MODE=mc-dc fails fast with Error::InvalidConfig
    let cov_err = CoverageMode::from_env_value("mc-dc").unwrap_err();
    assert!(
        matches!(cov_err, Error::InvalidConfig(_)),
        "expected Error::InvalidConfig, got {cov_err:?}"
    );
    assert!(cov_err.to_string().contains("RUSTAUTO_COV_MODE"));
    assert!(cov_err.to_string().contains("mc-dc"));

    let tmp = TempDir::new("env-validation");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);
    let tc_wrapper = tc_root.join("bin/rustauto-safety-check");
    write_executable(&tc_wrapper, "#!/bin/sh\nexec \"$@\"\n");

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");

    // Build::compile fails fast on RUSTAUTO_COV_MODE=mc-dc
    let mut bad_cov_build = tc.build();
    bad_cov_build
        .file("csrc/a.c")
        .out_dir(tmp.path().join("out_bad_cov"))
        .emit_cargo_directives(false);
    let mut stderr_buf = Vec::new();
    let err = bad_cov_build
        .compile_with_env_and_stderr(
            "bad_cov",
            |k| (k == ENV_COV_MODE).then(|| "mc-dc".to_string()),
            &mut stderr_buf,
        )
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig(_)),
        "expected Error::InvalidConfig for RUSTAUTO_COV_MODE=mc-dc, got {err:?}"
    );

    // RUSTAUTO_SAFETY_CHECK=maybe fails fast with Error::InvalidConfig
    let err = tc
        .build()
        .resolve_safety_check_bin_with_env(&|k| {
            (k == "RUSTAUTO_SAFETY_CHECK").then(|| "maybe".to_string())
        })
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig(_)),
        "expected Error::InvalidConfig for RUSTAUTO_SAFETY_CHECK=maybe, got {err:?}"
    );
    assert!(err.to_string().contains("RUSTAUTO_SAFETY_CHECK"));
    assert!(err.to_string().contains("maybe"));

    // Falsy values (0, false, off, no — case-insensitive) disable the wrapper
    for falsy in ["0", "false", "FALSE", "off", "OFF", "no", "NO"] {
        let resolved = tc
            .build()
            .resolve_safety_check_bin_with_env(&|k| {
                (k == "RUSTAUTO_SAFETY_CHECK").then(|| falsy.to_string())
            })
            .expect("resolve falsy RUSTAUTO_SAFETY_CHECK");
        assert_eq!(
            resolved, None,
            "expected safety wrapper disabled for RUSTAUTO_SAFETY_CHECK={falsy}"
        );
    }

    // Truthy values (1, true, on, yes — case-insensitive) keep the wrapper enabled
    for truthy in ["1", "true", "TRUE", "on", "ON", "yes", "YES"] {
        let resolved = tc
            .build()
            .resolve_safety_check_bin_with_env(&|k| {
                (k == "RUSTAUTO_SAFETY_CHECK").then(|| truthy.to_string())
            })
            .expect("resolve truthy RUSTAUTO_SAFETY_CHECK");
        assert_eq!(
            resolved,
            Some(tc_wrapper.clone()),
            "expected safety wrapper enabled for RUSTAUTO_SAFETY_CHECK={truthy}"
        );
    }
}

#[test]
fn toolchain_with_cpu_updates_mcpu_and_multilib_and_rejects_incompatible_cpus() {
    let tmp = TempDir::new("cpu-override");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);
    fs::create_dir_all(tc_root.join("lib/clang-runtimes/tricore/tc18/include"))
        .expect("tc18 include");
    fs::create_dir_all(tc_root.join("lib/clang-runtimes/rh850/g4mh-fxu/include"))
        .expect("g4mh-fxu include");

    // 1. TriCore TC18 target overridden to tc4dx
    let tc_tricore = Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi")
        .expect("tricore tc")
        .with_cpu("tc4dx")
        .expect("with_cpu tc4dx");
    assert_eq!(tc_tricore.target().cpu, "tc4dx");
    assert_eq!(
        tc_tricore.target().multilib_subdir.as_deref(),
        Some("tricore/tc18")
    );

    let build_args = tc_tricore
        .build()
        .compile_args_for_with_env(false, &|_| None)
        .expect("tricore build args");
    let mcpu_flags: Vec<&String> = build_args
        .iter()
        .filter(|a| a.starts_with("-mcpu="))
        .collect();
    assert_eq!(mcpu_flags, vec!["-mcpu=tc4dx"]);

    let bindgen_args = tc_tricore.bindgen().clang_args();
    let bg_mcpu_flags: Vec<&String> = bindgen_args
        .iter()
        .filter(|a| a.starts_with("-mcpu="))
        .collect();
    assert_eq!(bg_mcpu_flags, vec!["-mcpu=tc4dx"]);
    assert!(
        tc_tricore
            .sysroot_include_dirs()
            .iter()
            .any(|p| p.ends_with("lib/clang-runtimes/tricore/tc18/include"))
    );

    // 2. RH850 G4MH target overridden to rh850g4mh-fxu
    let tc_rh850 = Toolchain::from_root(&tc_root, "rh850-g4mh-unknown-none-eabi")
        .expect("rh850 tc")
        .with_cpu("rh850g4mh-fxu")
        .expect("with_cpu rh850g4mh-fxu");
    assert_eq!(tc_rh850.target().cpu, "rh850g4mh-fxu");
    assert_eq!(
        tc_rh850.target().multilib_subdir.as_deref(),
        Some("rh850/g4mh-fxu")
    );

    let rh_build_args = tc_rh850
        .build()
        .compile_args_for_with_env(false, &|_| None)
        .expect("rh850 build args");
    let rh_mcpu: Vec<&String> = rh_build_args
        .iter()
        .filter(|a| a.starts_with("-mcpu="))
        .collect();
    assert_eq!(rh_mcpu, vec!["-mcpu=rh850g4mh-fxu"]);

    let rh_bg_args = tc_rh850.bindgen().clang_args();
    let rh_bg_mcpu: Vec<&String> = rh_bg_args
        .iter()
        .filter(|a| a.starts_with("-mcpu="))
        .collect();
    assert_eq!(rh_bg_mcpu, vec!["-mcpu=rh850g4mh-fxu"]);
    assert!(
        tc_rh850
            .sysroot_include_dirs()
            .iter()
            .any(|p| p.ends_with("lib/clang-runtimes/rh850/g4mh-fxu/include"))
    );
    assert!(
        !tc_rh850
            .sysroot_include_dirs()
            .iter()
            .any(|p| p.ends_with("lib/clang-runtimes/rh850/g4mh/include"))
    );

    // 3. Incompatible CPUs must be rejected with Error::InvalidConfig
    let err = Toolchain::from_root(&tc_root, "rh850-g4mh-unknown-none-eabi")
        .expect("rh850 tc")
        .with_cpu("tc4dx")
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig(_)),
        "expected Error::InvalidConfig for tc4dx on RH850, got {err:?}"
    );
    assert!(err.to_string().contains("tc4dx"));

    let err = Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi")
        .expect("tricore tc")
        .with_cpu("rh850g4mh-fxu")
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig(_)),
        "expected Error::InvalidConfig for rh850g4mh-fxu on TriCore, got {err:?}"
    );
    assert!(err.to_string().contains("rh850g4mh-fxu"));
}

#[test]
fn discover_resolves_cpu_from_env_and_rustflags_and_propagates_multilib() {
    let tmp = TempDir::new("discover-cpu");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);
    fs::create_dir_all(tc_root.join("lib/clang-runtimes/tricore/tc18/include"))
        .expect("tc18 include");
    fs::create_dir_all(tc_root.join("lib/clang-runtimes/rh850/g4mh/include"))
        .expect("g4mh include");
    fs::create_dir_all(tc_root.join("lib/clang-runtimes/rh850/g4mh-fxu/include"))
        .expect("g4mh-fxu include");
    let tc_root_str = tc_root.display().to_string();

    // 1. RUSTAUTO_CPU takes precedence over CARGO_ENCODED_RUSTFLAGS and RUSTFLAGS.
    let tc = Toolchain::discover_with_env("tricore-tc18-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
        "RUSTAUTO_CPU" => Some(" tc4dx ".to_string()),
        "CARGO_ENCODED_RUSTFLAGS" => Some("-C\x1ftarget-cpu=tc49x".to_string()),
        "RUSTFLAGS" => Some("-C target-cpu=tc39x".to_string()),
        _ => None,
    })
    .expect("discover with RUSTAUTO_CPU");
    assert_eq!(tc.target().cpu, "tc4dx");
    assert_eq!(tc.target().multilib_subdir.as_deref(), Some("tricore/tc18"));

    // Explicit Toolchain::with_cpu still overrides the discovered CPU.
    let overridden = tc.with_cpu("tc49x").expect("explicit with_cpu");
    assert_eq!(overridden.target().cpu, "tc49x");

    // 2. Empty/whitespace RUSTAUTO_CPU falls through to CARGO_ENCODED_RUSTFLAGS (0x1f-delimited),
    //    supporting spaces inside other tokens and last-flag-wins across all rustc forms.
    let encoded = [
        "-Clink-arg=/path/with spaces/link.x",
        "-C",
        "target-cpu=rh850g3m",
        "-Ctarget-cpu=rh850g3kh",
        "--codegen",
        "target-cpu=rh850g4mh",
        "--codegen=target-cpu=rh850g4mh-fxu",
    ]
    .join("\x1f");
    let tc_fxu = Toolchain::discover_with_env("rh850-g4mh-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
        "RUSTAUTO_CPU" => Some("   ".to_string()),
        "CARGO_ENCODED_RUSTFLAGS" => Some(encoded.clone()),
        "RUSTFLAGS" => Some("-C target-cpu=rh850g3m".to_string()),
        _ => None,
    })
    .expect("discover with CARGO_ENCODED_RUSTFLAGS");
    assert_eq!(tc_fxu.target().cpu, "rh850g4mh-fxu");
    assert_eq!(
        tc_fxu.target().multilib_subdir.as_deref(),
        Some("rh850/g4mh-fxu")
    );

    // Verify rh850g4mh-fxu propagates to Build, Bindgen, and sysroot_include_dirs.
    let build_args = tc_fxu
        .build()
        .compile_args_for_with_env(false, &|_| None)
        .expect("build args");
    assert!(build_args.iter().any(|a| a == "-mcpu=rh850g4mh-fxu"));
    let bindgen_args = tc_fxu.bindgen().clang_args();
    assert!(bindgen_args.iter().any(|a| a == "-mcpu=rh850g4mh-fxu"));
    assert!(
        bindgen_args
            .iter()
            .any(|a| a.ends_with("lib/clang-runtimes/rh850/g4mh-fxu/include"))
    );
    assert!(
        !bindgen_args
            .iter()
            .any(|a| a.ends_with("lib/clang-runtimes/rh850/g4mh/include"))
    );

    // 3. Non-empty CARGO_ENCODED_RUSTFLAGS without target-cpu= supersedes RUSTFLAGS
    //    and keeps the triple default (matching Cargo semantics).
    let tc_encoded_no_cpu =
        Toolchain::discover_with_env("tricore-tc18-unknown-none-eabi", |k| match k {
            "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
            "CARGO_ENCODED_RUSTFLAGS" => Some("-C\x1fopt-level=2".to_string()),
            "RUSTFLAGS" => Some("-C target-cpu=tc4dx".to_string()),
            _ => None,
        })
        .expect("discover with non-empty CARGO_ENCODED_RUSTFLAGS");
    assert_eq!(tc_encoded_no_cpu.target().cpu, "tc49x");

    // 4. Unset/empty/whitespace CARGO_ENCODED_RUSTFLAGS falls back to RUSTFLAGS,
    //    with last-flag-wins across -C, -Ctarget-cpu=, --codegen, and --codegen=.
    for empty_encoded in [None, Some(""), Some("   "), Some("\x1f\x1f")] {
        let tc_rf = Toolchain::discover_with_env("tricore-tc162-unknown-none-eabi", |k| match k {
            "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
            "CARGO_ENCODED_RUSTFLAGS" => empty_encoded.map(ToString::to_string),
            "RUSTFLAGS" => Some(
                "-C opt-level=s -C target-cpu=tc27x --codegen target-cpu=tc37x -Ctarget-cpu=tc39x"
                    .to_string(),
            ),
            _ => None,
        })
        .expect("discover with RUSTFLAGS fallback");
        assert_eq!(tc_rf.target().cpu, "tc39x");
    }

    // 5. Whitespace-only RUSTFLAGS falls through to triple default.
    let tc_default = Toolchain::discover_with_env("tricore-tc18-unknown-none-eabi", |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
        "RUSTAUTO_CPU" => Some("".to_string()),
        "CARGO_ENCODED_RUSTFLAGS" => Some("".to_string()),
        "RUSTFLAGS" => Some("   \t  ".to_string()),
        _ => None,
    })
    .expect("discover default cpu");
    assert_eq!(tc_default.target().cpu, "tc49x");

    // 6. Unsupported or cross-architecture CPUs fail fast with Error::InvalidConfig.
    for (target, flags) in [
        ("tricore-tc18-unknown-none-eabi", "-C target-cpu=native"),
        (
            "tricore-tc18-unknown-none-eabi",
            "-C target-cpu=rh850g4mh-fxu",
        ),
        ("rh850-g4mh-unknown-none-eabi", "--codegen=target-cpu=tc4dx"),
        ("tricore-tc18-unknown-none-eabi", "-C target-cpu="),
    ] {
        let err = Toolchain::discover_with_env(target, |k| match k {
            "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
            "RUSTFLAGS" => Some(flags.to_string()),
            _ => None,
        })
        .unwrap_err();
        assert!(
            matches!(err, Error::InvalidConfig(_)),
            "expected Error::InvalidConfig for {target} with {flags}, got {err:?}"
        );
    }

    // 7. Toolchain::from_root stays isolated from env vars and uses the triple default.
    let tc_root_only =
        Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi").expect("from_root");
    assert_eq!(tc_root_only.target().cpu, "tc49x");

    // 8. Toolchain::from_env emits cargo:rerun-if-env-changed for CPU and rustflags env vars.
    let mut stdout_buf = Vec::new();
    let tc_from_env = Toolchain::from_env_with_env_and_io(
        |k| match k {
            "TARGET" => Some("tricore-tc18-unknown-none-eabi".to_string()),
            "RUSTAUTO_TOOLCHAIN_DIR" => Some(tc_root_str.clone()),
            "RUSTFLAGS" => Some("--codegen target-cpu=tc4dx".to_string()),
            _ => None,
        },
        &mut stdout_buf,
    )
    .expect("from_env_with_env_and_io");
    assert_eq!(tc_from_env.target().cpu, "tc4dx");
    let directives = String::from_utf8(stdout_buf).expect("utf8 directives");
    for var in [
        "RUSTAUTO_TOOLCHAIN_DIR",
        "RUSTAUTO_PREFIX",
        "RUSTAUTO_TOOLCHAIN",
        "RUSTAUTO_HOME",
        "RUSTC",
        "RUSTAUTO_CPU",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTFLAGS",
    ] {
        assert!(
            directives
                .lines()
                .any(|line| line == format!("cargo:rerun-if-env-changed={var}")),
            "missing rerun directive for {var} in:\n{directives}"
        );
    }
}

#[test]
fn missing_safety_check_fails_closed_on_explicit_opt_in_warns_on_default_and_silent_on_opt_out() {
    let tmp = TempDir::new("safety-check-fail-closed");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let expected_bin = tc_root.join("bin/rustauto-safety-check");
    let expected_bin_str = expected_bin.display().to_string();

    // 1. Explicit env opt-in (1, true, on, yes) fails closed with ToolchainNotFound.
    for truthy in ["1", "true", "TRUE", "on", "yes"] {
        let mut build = tc.build();
        build
            .file("csrc/sensor.c")
            .out_dir(tmp.path().join(format!("out_env_{truthy}")));
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        let err = build
            .compile_with_env_and_io(
                "env_req",
                |k| (k == "RUSTAUTO_SAFETY_CHECK").then(|| truthy.to_string()),
                &mut stdout_buf,
                &mut stderr_buf,
            )
            .expect_err("truthy RUSTAUTO_SAFETY_CHECK must fail closed when binary is missing");
        assert!(
            matches!(err, Error::ToolchainNotFound { .. }),
            "expected Error::ToolchainNotFound for RUSTAUTO_SAFETY_CHECK={truthy}, got {err:?}"
        );
        let msg = err.to_string();
        assert!(
            msg.contains(&expected_bin_str),
            "error must include expected path '{expected_bin_str}': {msg}"
        );
        assert!(
            msg.contains("RUSTAUTO_SAFETY_CHECK=0"),
            "error must include opt-out hint: {msg}"
        );
    }

    // 2. Explicit .safety_check(true) fails closed with ToolchainNotFound and actionable message.
    {
        let mut build = tc.build();
        build
            .file("csrc/sensor.c")
            .safety_check(true)
            .out_dir(tmp.path().join("out_builder_req"));
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        let err = build
            .compile_with_env_and_io("builder_req", |_| None, &mut stdout_buf, &mut stderr_buf)
            .expect_err(".safety_check(true) must fail closed when binary is missing");
        assert!(matches!(err, Error::ToolchainNotFound { .. }));
        let msg = err.to_string();
        assert!(msg.contains(&expected_bin_str), "missing path in: {msg}");
        assert!(
            msg.contains(".safety_check(false)"),
            "missing opt-out hint in: {msg}"
        );
    }

    // 3. Implicit default mode (unset and whitespace-only RUSTAUTO_SAFETY_CHECK) warns via cargo:warning=.
    for (tag, env_val) in [("unset", None), ("blank", Some("   "))] {
        let mut build = tc.build();
        build
            .file("csrc/sensor.c")
            .out_dir(tmp.path().join(format!("out_default_{tag}")));
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        build
            .compile_with_env_and_io(
                "default_fallback",
                |k| {
                    if k == "RUSTAUTO_SAFETY_CHECK" {
                        env_val.map(str::to_string)
                    } else {
                        None
                    }
                },
                &mut stdout_buf,
                &mut stderr_buf,
            )
            .expect("implicit default mode must fall back to direct clang");
        let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
        let warning_line = directives
            .lines()
            .find(|l| l.starts_with("cargo:warning="))
            .unwrap_or_else(|| {
                panic!("expected cargo:warning= for default mode ({tag}), got:\n{directives}")
            });
        assert!(
            warning_line.contains(&expected_bin_str),
            "warning must include expected path '{expected_bin_str}': {warning_line}"
        );
        assert!(
            warning_line.contains("RUSTAUTO_SAFETY_CHECK=0"),
            "warning must include opt-out hint: {warning_line}"
        );
    }

    // 4. Explicit opt-out via RUSTAUTO_SAFETY_CHECK=0/false/off/no emits no cargo:warning=.
    for falsy in ["0", "false", "off", "no"] {
        let mut build = tc.build();
        build
            .file("csrc/sensor.c")
            .out_dir(tmp.path().join(format!("out_optout_{falsy}")));
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        build
            .compile_with_env_and_io(
                "optout_env",
                |k| (k == "RUSTAUTO_SAFETY_CHECK").then(|| falsy.to_string()),
                &mut stdout_buf,
                &mut stderr_buf,
            )
            .expect("explicit env opt-out must succeed");
        let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
        assert!(
            !directives.contains("cargo:warning="),
            "explicit opt-out ({falsy}) must not emit cargo:warning=:\n{directives}"
        );
    }

    // 5. Explicit .safety_check(false) takes precedence over truthy RUSTAUTO_SAFETY_CHECK=1 and is silent.
    {
        let mut build = tc.build();
        build
            .file("csrc/sensor.c")
            .safety_check(false)
            .out_dir(tmp.path().join("out_builder_optout_precedence"));
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();
        build
            .compile_with_env_and_io(
                "optout_builder",
                |k| (k == "RUSTAUTO_SAFETY_CHECK").then(|| "1".to_string()),
                &mut stdout_buf,
                &mut stderr_buf,
            )
            .expect(".safety_check(false) must override RUSTAUTO_SAFETY_CHECK=1");
        let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
        assert!(
            !directives.contains("cargo:warning="),
            ".safety_check(false) must not emit cargo:warning=:\n{directives}"
        );
    }
}

#[test]
fn compile_commands_export_is_disabled_by_default() {
    let tmp = TempDir::new("compile-db-disabled");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let manifest_dir = tmp.path().join("crate_root");
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&manifest_dir).expect("create manifest dir");

    let mut build = tc.build();
    build
        .file("csrc/sensor_c.c")
        .cpp_file("csrc/ctrl_cpp.cpp")
        .out_dir(&out_dir);

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_io(
            "disabled_db",
            |k| match k {
                "CARGO_MANIFEST_DIR" => Some(manifest_dir.display().to_string()),
                "NUM_JOBS" => Some("1".to_string()),
                _ => None,
            },
            &mut stdout_buf,
            &mut stderr_buf,
        )
        .expect("compile without compile_commands");

    assert!(
        !manifest_dir
            .join("target/rustauto/compile_commands.json")
            .exists(),
        "must not write compile_commands.json outside OUT_DIR by default"
    );
    assert!(
        !out_dir.join("compile_commands.json").exists(),
        "must not write compile_commands.json in OUT_DIR when disabled"
    );

    let directives = String::from_utf8(stdout_buf).expect("utf8 directives");
    assert!(
        directives.contains(&format!(
            "cargo:rerun-if-env-changed={ENV_EXPORT_COMPILE_COMMANDS}\n"
        )),
        "must emit cargo:rerun-if-env-changed={ENV_EXPORT_COMPILE_COMMANDS}, got:\n{directives}"
    );
}

/// Minimal JSON parser for verifying `compile_commands.json` schema without external crates.
fn parse_compile_db_entries(json: &str) -> Vec<(String, Vec<String>, String, String)> {
    fn skip_ws(bytes: &[u8], i: &mut usize) {
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\n' | b'\r' | b'\t') {
            *i += 1;
        }
    }
    fn parse_str(bytes: &[u8], i: &mut usize) -> String {
        skip_ws(bytes, i);
        assert_eq!(bytes[*i], b'"', "expected '\"' at offset {}", *i);
        *i += 1;
        let mut s = String::new();
        while *i < bytes.len() {
            let b = bytes[*i];
            *i += 1;
            if b == b'"' {
                return s;
            }
            if b == b'\\' {
                let esc = bytes[*i];
                *i += 1;
                match esc {
                    b'"' => s.push('"'),
                    b'\\' => s.push('\\'),
                    b'n' => s.push('\n'),
                    b'r' => s.push('\r'),
                    b't' => s.push('\t'),
                    b'b' => s.push('\x08'),
                    b'f' => s.push('\x0c'),
                    b'u' => {
                        let hex = std::str::from_utf8(&bytes[*i..*i + 4]).unwrap();
                        let code = u32::from_str_radix(hex, 16).unwrap();
                        s.push(char::from_u32(code).unwrap());
                        *i += 4;
                    }
                    other => panic!("unexpected escape \\{}", other as char),
                }
            } else {
                s.push(b as char);
            }
        }
        panic!("unterminated JSON string");
    }
    fn expect(bytes: &[u8], i: &mut usize, ch: u8) {
        skip_ws(bytes, i);
        assert_eq!(bytes[*i], ch, "expected '{}' at offset {}", ch as char, *i);
        *i += 1;
    }

    let bytes = json.as_bytes();
    let mut i = 0;
    let mut entries = Vec::new();
    expect(bytes, &mut i, b'[');
    loop {
        skip_ws(bytes, &mut i);
        if bytes[i] == b']' {
            i += 1;
            break;
        }
        expect(bytes, &mut i, b'{');
        let mut directory = None;
        let mut arguments = None;
        let mut file = None;
        let mut output = None;
        loop {
            let key = parse_str(bytes, &mut i);
            expect(bytes, &mut i, b':');
            match key.as_str() {
                "directory" => directory = Some(parse_str(bytes, &mut i)),
                "file" => file = Some(parse_str(bytes, &mut i)),
                "output" => output = Some(parse_str(bytes, &mut i)),
                "arguments" => {
                    expect(bytes, &mut i, b'[');
                    let mut args = Vec::new();
                    loop {
                        skip_ws(bytes, &mut i);
                        if bytes[i] == b']' {
                            i += 1;
                            break;
                        }
                        args.push(parse_str(bytes, &mut i));
                        skip_ws(bytes, &mut i);
                        if bytes[i] == b',' {
                            i += 1;
                        }
                    }
                    arguments = Some(args);
                }
                other => panic!("unexpected key '{other}' in compile_commands.json"),
            }
            skip_ws(bytes, &mut i);
            if bytes[i] == b',' {
                i += 1;
            } else {
                expect(bytes, &mut i, b'}');
                break;
            }
        }
        entries.push((
            directory.expect("directory"),
            arguments.expect("arguments"),
            file.expect("file"),
            output.expect("output"),
        ));
        skip_ws(bytes, &mut i);
        if bytes[i] == b',' {
            i += 1;
        }
    }
    skip_ws(bytes, &mut i);
    assert_eq!(i, bytes.len(), "trailing bytes after JSON array");
    entries
}

#[test]
fn compile_commands_export_matches_compile_args_across_tricore_and_rh850_ccrh() {
    let tmp = TempDir::new("compile-db-targets");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    // Install a safety-check wrapper to verify compile_commands.json omits the wrapper prefix.
    let tc_wrapper = tc_root.join("bin/rustauto-safety-check");
    write_executable(&tc_wrapper, "#!/bin/sh\nexec \"$@\"\n");

    for (target_triple, label) in [
        ("tricore-tc162-unknown-none-eabi", "tc37x"),
        ("rh850-g4mh-unknown-none-ccrh", "g4mh_ccrh"),
    ] {
        let tc = Toolchain::from_root(&tc_root, target_triple).expect("tc");
        let manifest_dir = tmp.path().join(format!("manifest_{label}"));
        let out_dir = tmp.path().join(format!("out_{label}"));
        fs::create_dir_all(&manifest_dir).expect("create manifest dir");

        let mut build = tc.build();
        build
            .file("csrc/sensor_c.c")
            .cpp_file("csrc/ctrl_cpp.cpp")
            .include("csrc")
            .define("ECU_REV", Some("2"))
            .out_dir(&out_dir)
            .export_compile_commands(true)
            .emit_cargo_directives(false);

        let env_fn = |k: &str| match k {
            "CARGO_MANIFEST_DIR" => Some(manifest_dir.display().to_string()),
            "OPT_LEVEL" => Some("2".to_string()),
            "NUM_JOBS" => Some("1".to_string()),
            _ => None,
        };

        let expected_c_args = build
            .compile_args_for_with_env(false, &env_fn)
            .expect("expected c args");
        let expected_cpp_args = build
            .compile_args_for_with_env(true, &env_fn)
            .expect("expected cpp args");

        let mut stderr_buf = Vec::new();
        build
            .compile_with_env_and_stderr("mixed_native", env_fn, &mut stderr_buf)
            .expect("compile with compile_commands");

        let db_dir = manifest_dir.join("target/rustauto");
        let db_path = db_dir.join("compile_commands.json");
        assert!(
            db_path.is_file(),
            "expected compile_commands.json at {}",
            db_path.display()
        );

        // Atomic rename must leave no temporary files behind.
        let leftover_tmps: Vec<_> = fs::read_dir(&db_dir)
            .expect("read db_dir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftover_tmps.is_empty(),
            "unexpected temp files in db_dir: {leftover_tmps:?}"
        );

        let raw_json = fs::read_to_string(&db_path).expect("read compile_commands.json");
        let entries = parse_compile_db_entries(&raw_json);
        assert_eq!(entries.len(), 2, "expected 2 entries (C and C++)");

        // Entry 0: C file
        let (dir0, args0, file0, out0) = &entries[0];
        assert_eq!(dir0, &manifest_dir.display().to_string());
        assert_eq!(
            file0,
            &manifest_dir.join("csrc/sensor_c.c").display().to_string()
        );
        assert_eq!(out0, &out_dir.join("00_sensor_c.o").display().to_string());
        assert_eq!(args0[0], tc_root.join("bin/clang").display().to_string());
        assert!(
            !args0[0].contains("rustauto-safety-check"),
            "compile_commands.json must omit rustauto-safety-check wrapper"
        );
        let mut full_expected_c = vec![tc_root.join("bin/clang").display().to_string()];
        full_expected_c.extend(expected_c_args);
        full_expected_c.extend([
            "-c".to_string(),
            file0.clone(),
            "-o".to_string(),
            out0.clone(),
        ]);
        assert_eq!(args0, &full_expected_c);

        // Entry 1: C++ file
        let (dir1, args1, file1, out1) = &entries[1];
        assert_eq!(dir1, &manifest_dir.display().to_string());
        assert_eq!(
            file1,
            &manifest_dir.join("csrc/ctrl_cpp.cpp").display().to_string()
        );
        assert_eq!(out1, &out_dir.join("01_ctrl_cpp.o").display().to_string());
        assert_eq!(args1[0], tc_root.join("bin/clang++").display().to_string());
        let mut full_expected_cpp = vec![tc_root.join("bin/clang++").display().to_string()];
        full_expected_cpp.extend(expected_cpp_args);
        full_expected_cpp.extend([
            "-c".to_string(),
            file1.clone(),
            "-o".to_string(),
            out1.clone(),
        ]);
        assert_eq!(args1, &full_expected_cpp);
    }
}

#[test]
fn compile_commands_export_supports_env_var_and_custom_paths() {
    let tmp = TempDir::new("compile-db-env");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi").expect("tc");
    let target_dir = tmp.path().join("custom_target");
    let out_dir = tmp.path().join("out");

    // 1. RUSTAUTO_EXPORT_COMPILE_COMMANDS=1 respects CARGO_TARGET_DIR.
    let mut build = tc.build();
    build
        .file("csrc/a.c")
        .out_dir(&out_dir)
        .emit_cargo_directives(false);
    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_stderr(
            "env_enabled",
            |k| match k {
                ENV_EXPORT_COMPILE_COMMANDS => Some("1".to_string()),
                "CARGO_TARGET_DIR" => Some(target_dir.display().to_string()),
                _ => None,
            },
            &mut stderr_buf,
        )
        .expect("compile with env=1");
    assert!(target_dir.join("rustauto/compile_commands.json").is_file());

    // 2. RUSTAUTO_EXPORT_COMPILE_COMMANDS=0 stays disabled.
    let target_dir_off = tmp.path().join("target_off");
    build
        .compile_with_env_and_stderr(
            "env_disabled",
            |k| match k {
                ENV_EXPORT_COMPILE_COMMANDS => Some("0".to_string()),
                "CARGO_TARGET_DIR" => Some(target_dir_off.display().to_string()),
                _ => None,
            },
            &mut stderr_buf,
        )
        .expect("compile with env=0");
    assert!(
        !target_dir_off
            .join("rustauto/compile_commands.json")
            .exists()
    );

    // 3. Explicit .export_compile_commands(false) overrides RUSTAUTO_EXPORT_COMPILE_COMMANDS=1.
    let target_dir_override = tmp.path().join("target_override");
    let mut opt_out = tc.build();
    opt_out
        .file("csrc/a.c")
        .out_dir(&out_dir)
        .export_compile_commands(false)
        .emit_cargo_directives(false);
    opt_out
        .compile_with_env_and_stderr(
            "opt_out",
            |k| match k {
                ENV_EXPORT_COMPILE_COMMANDS => Some("1".to_string()),
                "CARGO_TARGET_DIR" => Some(target_dir_override.display().to_string()),
                _ => None,
            },
            &mut stderr_buf,
        )
        .expect("compile with explicit opt-out");
    assert!(
        !target_dir_override
            .join("rustauto/compile_commands.json")
            .exists()
    );

    // 4. Explicit .compile_commands_path(dir) appends compile_commands.json.
    let custom_dir = tmp.path().join("ide_db");
    let mut custom = tc.build();
    custom
        .file("csrc/a.c")
        .out_dir(&out_dir)
        .compile_commands_path(&custom_dir)
        .emit_cargo_directives(false);
    custom
        .compile_with_env_and_stderr("custom_dir", |_| None, &mut stderr_buf)
        .expect("compile with custom dir");
    assert!(custom_dir.join("compile_commands.json").is_file());
}

fn make_compile_db_entry(dir: &str, flag: &str, file: &str, output: &str) -> String {
    format!(
        "{{\n    \"directory\": \"{dir}\",\n    \"arguments\": [\n      \"/opt/rustauto/bin/clang\",\n      \"--target=tricore-unknown-none-eabi\",\n      \"-mcpu=tc37x\",\n      \"{flag}\",\n      \"-c\",\n      \"{file}\",\n      \"-o\",\n      \"{output}\"\n    ],\n    \"file\": \"{file}\",\n    \"output\": \"{output}\"\n  }}"
    )
}

fn make_compile_db_array(entries: &[String]) -> String {
    let mut out = String::from("[\n");
    for (idx, obj) in entries.iter().enumerate() {
        out.push_str("  ");
        out.push_str(obj);
        if idx + 1 < entries.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

#[test]
fn compile_commands_merge_handles_updates_appends_duplicates_missing_keys_and_malformed_json() {
    let a = make_compile_db_entry("/repo", "-DO=1", "/repo/a.c", "/out/a.o");
    let b = make_compile_db_entry("/repo", "-DO=1", "/repo/b.c", "/out/b.o");
    let c = make_compile_db_entry("/repo", "-DO=1", "/repo/c.c", "/out/c.o");
    let b_v2 = make_compile_db_entry("/repo", "-DO=2", "/repo/b.c", "/out/b.o");
    let d = make_compile_db_entry("/repo", "-DO=1", "/repo/d.c", "/out/d.o");
    let d_v2 = make_compile_db_entry("/repo", "-DO=3", "/repo/d.c", "/out/d.o");
    let e = make_compile_db_entry("/repo", "-DO=1", "/repo/e.c", "/out/e.o");

    // 1. In-place update preserves original order and leaves unrelated entries intact.
    let existing = make_compile_db_array(&[a.clone(), b.clone(), c.clone()]);
    let incoming = make_compile_db_array(std::slice::from_ref(&b_v2));
    let merged = build::merge_compile_commands_json(&existing, &incoming);
    assert_eq!(
        merged,
        make_compile_db_array(&[a.clone(), b_v2.clone(), c.clone()])
    );
    let parsed = parse_compile_db_entries(&merged);
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].2, "/repo/a.c");
    assert_eq!(parsed[1].2, "/repo/b.c");
    assert!(parsed[1].1.contains(&"-DO=2".to_string()));
    assert_eq!(parsed[2].2, "/repo/c.c");

    // 2. Disjoint appends preserve existing entries and append new entries in order.
    let merged_append = build::merge_compile_commands_json(
        &make_compile_db_array(&[a.clone(), b.clone()]),
        &make_compile_db_array(&[c.clone(), d.clone()]),
    );
    assert_eq!(
        merged_append,
        make_compile_db_array(&[a.clone(), b.clone(), c.clone(), d.clone()])
    );

    // 3. Duplicate incoming keys overwrite the newly appended entry in place.
    let merged_dup = build::merge_compile_commands_json(
        &make_compile_db_array(std::slice::from_ref(&a)),
        &make_compile_db_array(&[d.clone(), e.clone(), d_v2.clone()]),
    );
    assert_eq!(
        merged_dup,
        make_compile_db_array(&[a.clone(), d_v2.clone(), e.clone()])
    );

    // 4. Duplicate existing keys preserve first-match replacement semantics.
    let merged_existing_dup = build::merge_compile_commands_json(
        &make_compile_db_array(&[b.clone(), a.clone(), b.clone()]),
        &make_compile_db_array(std::slice::from_ref(&b_v2)),
    );
    assert_eq!(
        merged_existing_dup,
        make_compile_db_array(&[b_v2.clone(), a.clone(), b.clone()])
    );

    // 5. Entries lacking a valid (file, output) key are preserved without dropping.
    let keyless_existing =
        "{\n    \"directory\": \"/repo\",\n    \"file\": \"/repo/no_out.c\"\n  }".to_string();
    let keyless_incoming =
        "{\n    \"directory\": \"/repo\",\n    \"output\": \"/out/no_file.o\"\n  }".to_string();
    let merged_keyless = build::merge_compile_commands_json(
        &make_compile_db_array(&[keyless_existing.clone(), b.clone()]),
        &make_compile_db_array(&[b_v2.clone(), keyless_incoming.clone()]),
    );
    assert_eq!(
        merged_keyless,
        make_compile_db_array(&[keyless_existing, b_v2, keyless_incoming])
    );

    // 6. Malformed or truncated existing JSON falls back cleanly to new_json.
    let valid_new = make_compile_db_array(&[a, c]);
    assert_eq!(
        build::merge_compile_commands_json("[{\"file\": \"/repo/truncated.c\"", &valid_new),
        valid_new
    );
    assert_eq!(
        build::merge_compile_commands_json("not valid json", &valid_new),
        valid_new
    );
}

#[test]
fn compile_commands_atomic_export_merges_incrementally_and_recovers_from_malformed_file() {
    let tmp = TempDir::new("compile-db-merge-e2e");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let manifest_dir = tmp.path().join("workspace");
    let out_a = tmp.path().join("out_a");
    let out_b = tmp.path().join("out_b");
    let db_path = tmp.path().join("shared/compile_commands.json");
    fs::create_dir_all(&manifest_dir).expect("create manifest dir");

    let env_fn = |k: &str| match k {
        "CARGO_MANIFEST_DIR" => Some(manifest_dir.display().to_string()),
        "NUM_JOBS" => Some("1".to_string()),
        _ => None,
    };

    // Crate A exports initial entry.
    let mut stderr_buf = Vec::new();
    let mut build_a = tc.build();
    build_a
        .file("csrc/a.c")
        .define("REV", Some("1"))
        .out_dir(&out_a)
        .compile_commands_path(&db_path)
        .emit_cargo_directives(false);
    build_a
        .compile_with_env_and_stderr("crate_a", env_fn, &mut stderr_buf)
        .expect("compile crate_a");

    // Crate B appends its entry while preserving Crate A.
    let mut build_b = tc.build();
    build_b
        .file("csrc/b.c")
        .define("REV", Some("1"))
        .out_dir(&out_b)
        .compile_commands_path(&db_path)
        .emit_cargo_directives(false);
    build_b
        .compile_with_env_and_stderr("crate_b", env_fn, &mut stderr_buf)
        .expect("compile crate_b");

    // Incremental rebuild of Crate A updates its entry in place at index 0.
    let mut build_a_v2 = tc.build();
    build_a_v2
        .file("csrc/a.c")
        .define("REV", Some("2"))
        .out_dir(&out_a)
        .compile_commands_path(&db_path)
        .emit_cargo_directives(false);
    build_a_v2
        .compile_with_env_and_stderr("crate_a", env_fn, &mut stderr_buf)
        .expect("recompile crate_a");

    let raw = fs::read_to_string(&db_path).expect("read merged compile_commands.json");
    let entries = parse_compile_db_entries(&raw);
    assert_eq!(entries.len(), 2, "expected 2 merged entries");
    assert_eq!(
        entries[0].2,
        manifest_dir.join("csrc/a.c").display().to_string()
    );
    assert!(entries[0].1.contains(&"-DREV=2".to_string()));
    assert_eq!(
        entries[1].2,
        manifest_dir.join("csrc/b.c").display().to_string()
    );
    assert!(entries[1].1.contains(&"-DREV=1".to_string()));

    // Corrupt compile_commands.json and verify clean recovery.
    fs::write(&db_path, "[{\"directory\": \"/broken\"").expect("write malformed db");
    build_b
        .compile_with_env_and_stderr("crate_b", env_fn, &mut stderr_buf)
        .expect("recover from malformed compile_commands.json");

    let recovered_raw = fs::read_to_string(&db_path).expect("read recovered compile_commands.json");
    let recovered = parse_compile_db_entries(&recovered_raw);
    assert_eq!(recovered.len(), 1);
    assert_eq!(
        recovered[0].2,
        manifest_dir.join("csrc/b.c").display().to_string()
    );
    assert!(
        !db_path.with_extension("json.lock").exists(),
        "lock file must be cleaned up"
    );
}

#[test]
fn compile_commands_merge_scales_linearly_at_4000_entries() {
    const N: usize = 4_000;
    let existing_entries: Vec<String> = (0..N)
        .map(|i| {
            make_compile_db_entry(
                "/workspace/ecu",
                "-O2",
                &format!("/workspace/ecu/src/mod_{i:04}.c"),
                &format!("/workspace/ecu/target/out/mod_{i:04}.o"),
            )
        })
        .collect();
    let update_entries: Vec<String> = (0..N)
        .map(|i| {
            make_compile_db_entry(
                "/workspace/ecu",
                "-Os",
                &format!("/workspace/ecu/src/mod_{i:04}.c"),
                &format!("/workspace/ecu/target/out/mod_{i:04}.o"),
            )
        })
        .collect();
    let disjoint_entries: Vec<String> = (N..2 * N)
        .map(|i| {
            make_compile_db_entry(
                "/workspace/ecu",
                "-O2",
                &format!("/workspace/ecu/src/mod_{i:04}.c"),
                &format!("/workspace/ecu/target/out/mod_{i:04}.o"),
            )
        })
        .collect();

    let existing_json = make_compile_db_array(&existing_entries);
    let update_json = make_compile_db_array(&update_entries);
    let disjoint_json = make_compile_db_array(&disjoint_entries);

    let update_start = std::time::Instant::now();
    let merged_update = build::merge_compile_commands_json(&existing_json, &update_json);
    let update_elapsed = update_start.elapsed();
    assert_eq!(merged_update, update_json);
    assert!(
        update_elapsed < std::time::Duration::from_secs(5),
        "4,000-entry full update took too long: {update_elapsed:?}"
    );

    let append_start = std::time::Instant::now();
    let merged_append = build::merge_compile_commands_json(&existing_json, &disjoint_json);
    let append_elapsed = append_start.elapsed();
    let mut expected_append = existing_entries;
    expected_append.extend(disjoint_entries);
    assert_eq!(merged_append, make_compile_db_array(&expected_append));
    assert!(
        append_elapsed < std::time::Duration::from_secs(5),
        "4,000-entry disjoint append took too long: {append_elapsed:?}"
    );
}

#[test]
fn target_json_extractor_ignores_nested_and_quoted_substrings() {
    let dir = TempDir::new("json-extract");
    let spec_path = dir.path.join("tricore-nested.json");
    fs::write(
        &spec_path,
        r#"{
  "notes": "contains \"cpu\": \"fake\" and \"llvm-target\": \"wrong\"",
  "nested": {
    "llvm-target": "wrong-arch-unknown-none",
    "cpu": "wrongcpu"
  },
  "llvm-target": "tricore-unknown-none-eabi",
  "cpu": "tc37x",
  "arch": "tricore"
}"#,
    )
    .unwrap();
    let cfg = TargetConfig::from_json_file(&spec_path).expect("parse nested target spec");
    assert_eq!(cfg.clang_triple, "tricore-unknown-none-eabi");
    assert_eq!(cfg.cpu, "tc37x");
}

#[test]
fn emits_function_and_data_sections_by_default_with_opt_outs() {
    let tmp = TempDir::new("section-gc-flags");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc18-unknown-none-eabi").expect("tc");

    // 1. Default C and C++ compilations emit -ffunction-sections and -fdata-sections.
    let default_build = tc.build();
    for is_cpp in [false, true] {
        let args = default_build
            .compile_args_for_with_env(is_cpp, &|_| None)
            .expect("default compile args");
        assert!(
            args.contains(&"-ffunction-sections".to_string()),
            "missing -ffunction-sections (is_cpp={is_cpp}): {args:?}"
        );
        assert!(
            args.contains(&"-fdata-sections".to_string()),
            "missing -fdata-sections (is_cpp={is_cpp}): {args:?}"
        );
    }

    // 2. TargetConfig::base_clang_args stays focused on target, CPU, and ABI flags.
    let base_args = tc.target().base_clang_args();
    assert!(!base_args.contains(&"-ffunction-sections".to_string()));
    assert!(!base_args.contains(&"-fdata-sections".to_string()));

    // 3. Opting out of function_sections or data_sections independently works.
    let mut no_fn_sec = tc.build();
    no_fn_sec.function_sections(false);
    let no_fn_args = no_fn_sec
        .compile_args_for_with_env(false, &|_| None)
        .expect("no_fn args");
    assert!(!no_fn_args.contains(&"-ffunction-sections".to_string()));
    assert!(no_fn_args.contains(&"-fdata-sections".to_string()));

    let mut no_data_sec = tc.build();
    no_data_sec.data_sections(false);
    let no_data_args = no_data_sec
        .compile_args_for_with_env(true, &|_| None)
        .expect("no_data args");
    assert!(no_data_args.contains(&"-ffunction-sections".to_string()));
    assert!(!no_data_args.contains(&"-fdata-sections".to_string()));

    // 4. Opting out of both suppresses both flags.
    let mut no_both = tc.build();
    no_both.function_sections(false).data_sections(false);
    let no_both_args = no_both
        .compile_args_for_with_env(false, &|_| None)
        .expect("no_both args");
    assert!(!no_both_args.contains(&"-ffunction-sections".to_string()));
    assert!(!no_both_args.contains(&"-fdata-sections".to_string()));
}

#[test]
fn asm_files_route_to_clang_omit_c_flags_and_skip_depfiles_for_raw_dot_s() {
    let tmp = TempDir::new("asm-support");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    // Mock clang logs invocations and writes a depfile whenever -MF is passed.
    let mock_clang = format!(
        "#!/bin/sh\n\
         set -eu\n\
         printf '%s\\n' \"$0 $*\" >> '{}'\n\
         mf=''; obj=''; src=''\n\
         while [ $# -gt 0 ]; do\n\
           case \"$1\" in\n\
             -MF) mf=\"$2\"; shift 2 ;;\n\
             -o) obj=\"$2\"; shift 2 ;;\n\
             -c) src=\"$2\"; shift 2 ;;\n\
             *) shift ;;\n\
           esac\n\
         done\n\
         if [ -n \"$mf\" ]; then\n\
           printf '%s: %s inc/asm_defs.inc\\n' \"$obj\" \"$src\" > \"$mf\"\n\
         fi\n",
        log_file.display()
    );
    write_executable(&tc_root.join("bin/clang"), &mock_clang);

    let tc = Toolchain::from_root(&tc_root, "rh850-g4mh-unknown-none-ccrh").expect("tc");
    let out_dir = tmp.path().join("out");
    let mut build = tc.build();
    build
        .asm_file("asm/crt0_raw.s")
        .asm_files(["asm/vectors_pp.S", "asm/trampoline.s"])
        .include("inc")
        .define("BOOT_CFG", Some("1"))
        .define("USE_PLL", None)
        .c_flag("-fc-only-flag")
        .cpp_flag("-fcpp-only-flag")
        .asm_flag("-Wa,--no-warn")
        .flag("-DCOMMON_FLAG")
        .thin_lto(true)
        .out_dir(&out_dir);

    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    let archive = build
        .compile_with_env_and_io(
            "startup_asm",
            |k| match k {
                "NUM_JOBS" => Some("1".to_string()),
                "CARGO_MANIFEST_DIR" => Some("/repo/ecu".to_string()),
                _ => None,
            },
            &mut stdout_buf,
            &mut stderr_buf,
        )
        .expect("compile asm sources");
    assert_eq!(archive, out_dir.join("libstartup_asm.a"));

    let calls = fs::read_to_string(&log_file).expect("read calls.log");
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(
        lines.len(),
        4,
        "expected 3 clang + 1 llvm-ar calls:\n{calls}"
    );

    let raw_s_line = lines[0];
    let pp_s_line = lines[1];
    let second_raw_s_line = lines[2];
    let ar_line = lines[3];

    for line in [raw_s_line, pp_s_line, second_raw_s_line] {
        assert!(line.contains("/bin/clang "), "must route to clang: {line}");
        assert!(line.contains("--target=rh850-unknown-none-eabi"), "{line}");
        assert!(line.contains("-mcpu=rh850g4mh"), "{line}");
        assert!(line.contains("-mabi=ccrh"), "{line}");
        assert!(line.contains("-g"), "{line}");
        assert!(line.contains("-Iinc"), "{line}");
        assert!(line.contains("-DBOOT_CFG=1"), "{line}");
        assert!(line.contains("-DUSE_PLL"), "{line}");
        assert!(line.contains("-Wa,--no-warn"), "{line}");
        assert!(line.contains("-DCOMMON_FLAG"), "{line}");

        // Must omit C/C++-only flags.
        for forbidden in [
            "-ffreestanding",
            "-O0",
            "-O2",
            "-ffunction-sections",
            "-fdata-sections",
            "-fstack-size-section",
            "-ffile-prefix-map=",
            "-Wall",
            "-Werror",
            "-flto=thin",
            "-std=c++17",
            "-fno-exceptions",
            "-fno-rtti",
            "-fc-only-flag",
            "-fcpp-only-flag",
        ] {
            assert!(
                !line.contains(forbidden),
                "assembly invocation must omit '{forbidden}': {line}"
            );
        }
    }

    // Raw .s files must skip -MD -MF; preprocessed .S files must keep -MD -MF.
    assert!(
        !raw_s_line.contains("-MD") && !raw_s_line.contains("-MF"),
        "raw .s must skip -MD -MF: {raw_s_line}"
    );
    assert!(
        !second_raw_s_line.contains("-MD") && !second_raw_s_line.contains("-MF"),
        "second raw .s must skip -MD -MF: {second_raw_s_line}"
    );
    assert!(
        pp_s_line.contains("-MD -MF ") && pp_s_line.contains("01_vectors_pp.d"),
        "preprocessed .S must keep -MD -MF depfile tracking: {pp_s_line}"
    );

    assert!(ar_line.contains("/bin/llvm-ar rcsD "));
    assert!(ar_line.contains("00_crt0_raw.o"));
    assert!(ar_line.contains("01_vectors_pp.o"));
    assert!(ar_line.contains("02_trampoline.o"));

    let directives = String::from_utf8(stdout_buf).expect("utf8 stdout");
    assert!(
        directives.contains("cargo:rerun-if-changed=asm/crt0_raw.s\n"),
        "missing rerun for crt0_raw.s:\n{directives}"
    );
    assert!(
        directives.contains("cargo:rerun-if-changed=asm/vectors_pp.S\n"),
        "missing rerun for vectors_pp.S:\n{directives}"
    );
    assert!(
        directives.contains("cargo:rerun-if-changed=inc/asm_defs.inc\n"),
        "missing depfile-discovered rerun for .S include:\n{directives}"
    );

    // .debug(false) omits -g from assembly args.
    let mut no_debug = tc.build();
    no_debug.debug(false);
    let asm_args = no_debug.compile_args_for_asm();
    assert!(!asm_args.contains(&"-g".to_string()));
}

#[cfg(unix)]
#[test]
fn compile_commands_export_ignores_preexisting_predictable_temp_symlinks() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("compile-db-symlink-guard");
    let tc_root = tmp.path().join("tc");
    let log_file = tmp.path().join("calls.log");
    make_mock_toolchain(&tc_root, &log_file);

    let tc = Toolchain::from_root(&tc_root, "tricore-tc162-unknown-none-eabi").expect("tc");
    let manifest_dir = tmp.path().join("manifest");
    let out_dir = tmp.path().join("out");
    let db_dir = tmp.path().join("shared_db");
    fs::create_dir_all(&manifest_dir).expect("create manifest dir");
    fs::create_dir_all(&db_dir).expect("create db dir");

    let db_path = db_dir.join("compile_commands.json");
    let victim = tmp.path().join("victim.txt");
    fs::write(&victim, b"CANARY-UNTOUCHED\n").expect("write victim");

    let pid = std::process::id();
    for seq in 0..=16 {
        let predictable = db_dir.join(format!(".compile_commands.json.tmp.{pid}.{seq}"));
        symlink(&victim, &predictable).expect("create predictable symlink");
    }

    let mut build = tc.build();
    build
        .file("csrc/sensor_c.c")
        .out_dir(&out_dir)
        .compile_commands_path(&db_path)
        .emit_cargo_directives(false);

    let env_fn = |k: &str| match k {
        "CARGO_MANIFEST_DIR" => Some(manifest_dir.display().to_string()),
        "OPT_LEVEL" => Some("2".to_string()),
        "NUM_JOBS" => Some("1".to_string()),
        _ => None,
    };

    let mut stderr_buf = Vec::new();
    build
        .compile_with_env_and_stderr("symlink_guard", env_fn, &mut stderr_buf)
        .expect("compile with compile_commands");

    let db_meta = fs::symlink_metadata(&db_path).expect("stat compile_commands.json");
    assert!(
        db_meta.file_type().is_file() && !db_meta.file_type().is_symlink(),
        "expected regular compile_commands.json file"
    );
    let raw_json = fs::read_to_string(&db_path).expect("read compile_commands.json");
    let entries = parse_compile_db_entries(&raw_json);
    assert_eq!(entries.len(), 1, "expected 1 compile_commands entry");

    assert_eq!(
        fs::read(&victim).expect("read victim"),
        b"CANARY-UNTOUCHED\n",
        "victim canary file must remain untouched"
    );
}
