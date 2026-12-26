//! Build-script helper for compiling freestanding C and C++ drivers and generating
//! `#![no_std]` Rust FFI bindings with the RustAuto TriCore and RH850 toolchain.
//!
//! # Example (`build.rs`)
//!
//! ```no_run
//! let tc = rustauto_cc::Toolchain::from_env().expect("discover RustAuto toolchain");
//! tc.build()
//!     .file("csrc/sensor_c.c")
//!     .cpp_file("csrc/ctrl_cpp.cpp")
//!     .include("csrc")
//!     .header("csrc/mixed_native.h")
//!     .compile("mixed_native")
//!     .expect("compile mixed_native");
//! tc.bindgen()
//!     .header("csrc/mixed_native.h")
//!     .generate_to_out_dir("bindings.rs")
//!     .expect("generate bindings");
//! ```

pub mod bindgen;
pub mod build;
pub mod target;
pub mod toolchain;

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use bindgen::Bindgen;
pub use build::Build;
pub use target::TargetConfig;
pub use toolchain::Toolchain;

/// Errors returned by `rustauto-cc` during target resolution, toolchain discovery,
/// C/C++ compilation, archiving, or `bindgen` invocation.
#[derive(Debug)]
pub enum Error {
    MissingEnvVar(&'static str),
    UnsupportedTarget {
        target: String,
        supported: String,
    },
    InvalidTargetSpec {
        target: String,
        message: String,
    },
    ToolchainNotFound {
        details: String,
    },
    BindgenNotFound {
        details: String,
    },
    InvalidConfig(String),
    Io {
        context: String,
        source: io::Error,
    },
    CommandSpawn {
        program: PathBuf,
        source: io::Error,
    },
    CommandFailed {
        program: PathBuf,
        status_code: Option<i32>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::MissingEnvVar(var) => {
                write!(f, "required Cargo environment variable '{var}' is not set")
            }
            Error::UnsupportedTarget { target, supported } => write!(
                f,
                "unsupported RustAuto target '{target}'. Supported targets: {supported}"
            ),
            Error::InvalidTargetSpec { target, message } => {
                write!(f, "invalid target specification '{target}': {message}")
            }
            Error::ToolchainNotFound { details } => {
                write!(f, "RustAuto toolchain discovery failed: {details}")
            }
            Error::BindgenNotFound { details } => {
                write!(f, "bindgen discovery failed: {details}")
            }
            Error::InvalidConfig(msg) => write!(f, "invalid rustauto-cc configuration: {msg}"),
            Error::Io { context, source } => write!(f, "I/O error while {context}: {source}"),
            Error::CommandSpawn { program, source } => {
                write!(f, "failed to invoke '{}': {source}", program.display())
            }
            Error::CommandFailed {
                program,
                status_code,
            } => match status_code {
                Some(code) => write!(f, "'{}' exited with status {code}", program.display()),
                None => write!(f, "'{}' terminated by signal", program.display()),
            },
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } | Error::CommandSpawn { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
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
        fs::write(path, content).expect("write script");
        let mut perms = fs::metadata(path).expect("stat script").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).expect("chmod +x");
    }

    fn make_mock_toolchain(root: &Path, log_file: &Path) {
        let logger = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$0 $*\" >> '{}'\n",
            log_file.display()
        );
        for tool in ["clang", "clang++", "llvm-ar"] {
            write_executable(&root.join("bin").join(tool), &logger);
        }
        // Create realistic sysroot include directories for bindgen tests
        fs::create_dir_all(root.join("lib/clang/22/include")).expect("clang resource include");
        fs::create_dir_all(root.join("lib/clang-runtimes/tricore/tc162/include"))
            .expect("tc162 include");
        fs::create_dir_all(root.join("lib/clang-runtimes/rh850/g4mh/include"))
            .expect("g4mh include");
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
        let tc_from_rustc =
            Toolchain::discover_with_env("rh850-g4mh-unknown-none-ccrh", |k| match k {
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
        assert!(lines[0].contains("/bin/clang "));
        assert!(lines[0].contains("--target=rh850-unknown-none-eabi"));
        assert!(lines[0].contains("-mcpu=rh850g4mh"));
        assert!(lines[0].contains("-mabi=ccrh"));
        assert!(lines[0].contains("-ffreestanding"));
        assert!(lines[0].contains("-flto=thin"));
        assert!(lines[0].contains("-DAUTOSAR_MODE=1"));

        assert!(lines[1].contains("/bin/clang++ "));
        assert!(lines[1].contains("-std=c++17"));
        assert!(lines[1].contains("-fno-exceptions"));
        assert!(lines[1].contains("-fno-rtti"));

        assert!(lines[2].contains("/bin/llvm-ar rcsD "));
        assert!(lines[2].contains("libmixed_native.a"));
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

        // Missing bindgen must fail with clear diagnostic
        let missing_err = bg.resolve_bindgen_bin_with_env(|_| None).unwrap_err();
        assert!(missing_err.to_string().contains("bindgen CLI not found"));

        // Mock bindgen execution
        let mock_bg = tmp.path().join("bin/mock-bindgen");
        write_executable(
            &mock_bg,
            "#!/bin/sh\nout=''\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--output\" ]; then out=\"$2\"; shift 2; continue; fi\n  shift\ndone\nprintf 'pub const MOCK_OK: i32 = 1;\\n' > \"$out\"\n",
        );
        let out_rs = tmp.path().join("gen/bindings.rs");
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
}
