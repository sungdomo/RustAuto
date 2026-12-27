use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use crate::bindgen::Bindgen;
use crate::build::Build;
use crate::target::TargetConfig;

const REQUIRED_TOOLS: &[&str] = &["clang", "clang++", "llvm-ar"];
const TOOLCHAIN_ENV_VARS: &[&str] = &[
    "RUSTAUTO_TOOLCHAIN_DIR",
    "RUSTAUTO_PREFIX",
    "RUSTAUTO_TOOLCHAIN",
];

/// Discovered RustAuto toolchain installation and active target configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolchain {
    root_dir: PathBuf,
    bin_dir: PathBuf,
    target: TargetConfig,
}

impl Toolchain {
    /// Discover the RustAuto toolchain and active Cargo `TARGET` from standard build-script
    /// environment variables (`TARGET`, `RUSTAUTO_TOOLCHAIN_DIR`, `RUSTAUTO_PREFIX`,
    /// `RUSTAUTO_TOOLCHAIN`, `RUSTC`).
    ///
    /// Emits `cargo:rerun-if-env-changed` for `RUSTAUTO_TOOLCHAIN_DIR`, `RUSTAUTO_PREFIX`,
    /// `RUSTAUTO_TOOLCHAIN`, and `RUSTC`.
    pub fn from_env() -> Result<Self, Error> {
        for var in TOOLCHAIN_ENV_VARS {
            println!("cargo:rerun-if-env-changed={var}");
        }
        println!("cargo:rerun-if-env-changed=RUSTC");
        let target = env::var("TARGET").map_err(|_| Error::MissingEnvVar("TARGET"))?;
        Self::discover(&target)
    }

    /// Discover the RustAuto toolchain for an explicit Rust target triple or target JSON path.
    ///
    /// Search order (never silently falls back to host system compilers):
    /// 1. `RUSTAUTO_TOOLCHAIN_DIR` -> `<dir>/bin`
    /// 2. `RUSTAUTO_PREFIX` -> `<dir>/bin`
    /// 3. `RUSTAUTO_TOOLCHAIN` -> `<dir>/bin`
    /// 4. `RUSTC` parent directory (when `clang` sits beside `rustc`)
    /// 5. `<RUSTC> --print sysroot` -> `<sysroot>/bin`
    /// 6. `~/.local/rustauto/current` (then `~/.local/rustauto`) -> `<dir>/bin`
    pub fn discover(target: &str) -> Result<Self, Error> {
        Self::discover_with_env(target, |key| env::var(key).ok())
    }

    /// Construct a `Toolchain` from an explicit root directory and target without consulting env vars.
    pub fn from_root(root_dir: impl Into<PathBuf>, target: &str) -> Result<Self, Error> {
        let target_cfg = TargetConfig::from_target(target)?;
        let root = root_dir.into();
        let bin_dir = root.join("bin");
        validate_bin_dir(&bin_dir)?;
        Ok(Self {
            root_dir: root,
            bin_dir,
            target: target_cfg,
        })
    }

    pub(crate) fn discover_with_env<F>(target: &str, get_env: F) -> Result<Self, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        let target_cfg = TargetConfig::from_target(target)?;

        for &env_var in TOOLCHAIN_ENV_VARS {
            if let Some(tc_dir) = get_env(env_var) {
                let trimmed = tc_dir.trim();
                if !trimmed.is_empty() {
                    let root = PathBuf::from(trimmed);
                    let bin_dir = root.join("bin");
                    validate_bin_dir(&bin_dir).map_err(|err| Error::ToolchainNotFound {
                        details: format!("{env_var}='{}' is invalid: {err}", root.display()),
                    })?;
                    return Ok(Self {
                        root_dir: root,
                        bin_dir,
                        target: target_cfg,
                    });
                }
            }
        }

        if let Some(rustc) = get_env("RUSTC") {
            let trimmed = rustc.trim();
            if !trimmed.is_empty() {
                let rustc_path = PathBuf::from(trimmed);
                if let Some(parent) = rustc_path.parent()
                    && parent.join("clang").is_file()
                {
                    validate_bin_dir(parent)?;
                    let root = parent.parent().unwrap_or(parent).to_path_buf();
                    return Ok(Self {
                        root_dir: root,
                        bin_dir: parent.to_path_buf(),
                        target: target_cfg,
                    });
                }

                if let Ok(output) = Command::new(&rustc_path)
                    .args(["--print", "sysroot"])
                    .output()
                    && output.status.success()
                {
                    let sysroot_str = String::from_utf8_lossy(&output.stdout);
                    let sysroot = PathBuf::from(sysroot_str.trim());
                    let bin_dir = sysroot.join("bin");
                    if bin_dir.join("clang").is_file() {
                        validate_bin_dir(&bin_dir)?;
                        return Ok(Self {
                            root_dir: sysroot,
                            bin_dir,
                            target: target_cfg,
                        });
                    }
                }
            }
        }

        if let Some(home) = get_env("HOME") {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                let home_dir = PathBuf::from(trimmed);
                for candidate in [
                    home_dir.join(".local").join("rustauto").join("current"),
                    home_dir.join(".local").join("rustauto"),
                ] {
                    let bin_dir = candidate.join("bin");
                    if bin_dir.join("clang").is_file() {
                        validate_bin_dir(&bin_dir)?;
                        return Ok(Self {
                            root_dir: candidate,
                            bin_dir,
                            target: target_cfg,
                        });
                    }
                }
            }
        }

        Err(Error::ToolchainNotFound {
            details: "could not locate RustAuto toolchain bin/ directory via RUSTAUTO_TOOLCHAIN_DIR, RUSTAUTO_PREFIX, RUSTAUTO_TOOLCHAIN, RUSTC sysroot, or ~/.local/rustauto/current; \
                      refusing to fall back to host system compilers. \
                      Set RUSTAUTO_TOOLCHAIN_DIR=/path/to/toolchain (or RUSTAUTO_PREFIX / RUSTAUTO_TOOLCHAIN) or invoke Cargo with the RustAuto toolchain (e.g. 'cargo +rustauto')."
                .to_string(),
        })
    }

    /// Root directory of the discovered RustAuto toolchain (parent of `bin/`).
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Binary directory containing `clang`, `clang++`, `llvm-ar`, etc.
    pub fn bin_dir(&self) -> &Path {
        &self.bin_dir
    }

    /// Resolved target configuration (Clang triple, CPU, ABI flags, multilib subdir).
    pub fn target(&self) -> &TargetConfig {
        &self.target
    }

    /// Override the target CPU (e.g. `"tc4dx"` or `"rh850g4mh-fxu"`), validating it
    /// against the target architecture's allowed CPU list and updating `multilib_subdir`.
    pub fn with_cpu(mut self, cpu: &str) -> Result<Self, Error> {
        self.target = self.target.with_cpu(cpu)?;
        Ok(self)
    }

    /// Return the path to a tool inside the RustAuto toolchain `bin/` directory.
    pub fn tool(&self, name: &str) -> PathBuf {
        self.bin_dir.join(name)
    }

    /// Return sysroot include directories (`lib/clang/<ver>/include` and
    /// `lib/clang-runtimes/<multilib>/include`) that exist inside the toolchain.
    pub fn sysroot_include_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();

        // Clang resource headers (stdint.h, stddef.h, stdbool.h, etc.)
        let clang_lib_dir = self.root_dir.join("lib").join("clang");
        if let Ok(entries) = fs::read_dir(&clang_lib_dir) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path().join("include"))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            if let Some(latest) = versions.pop() {
                dirs.push(latest);
            }
        }

        // Multilib C/C++ runtime headers
        if let Some(multilib) = &self.target.multilib_subdir {
            let ml_inc = self
                .root_dir
                .join("lib")
                .join("clang-runtimes")
                .join(multilib)
                .join("include");
            if ml_inc.is_dir() {
                dirs.push(ml_inc);
            }
        }

        dirs
    }

    /// Return `<toolchain>/lib` if it exists (useful for `LIBCLANG_PATH` when invoking `bindgen`).
    pub fn lib_dir(&self) -> Option<PathBuf> {
        let lib = self.root_dir.join("lib");
        lib.is_dir().then_some(lib)
    }

    /// Start a C/C++ compilation and static archive builder using this toolchain.
    pub fn build(&self) -> Build<'_> {
        Build::new(self)
    }

    /// Start a `bindgen` configuration builder using this toolchain.
    pub fn bindgen(&self) -> Bindgen<'_> {
        Bindgen::new(self)
    }
}

fn validate_bin_dir(bin_dir: &Path) -> Result<(), Error> {
    if !bin_dir.is_dir() {
        return Err(Error::ToolchainNotFound {
            details: format!(
                "toolchain binary directory '{}' does not exist or is not a directory",
                bin_dir.display()
            ),
        });
    }

    let missing: Vec<&str> = REQUIRED_TOOLS
        .iter()
        .copied()
        .filter(|tool| !bin_dir.join(tool).is_file())
        .collect();

    if !missing.is_empty() {
        return Err(Error::ToolchainNotFound {
            details: format!(
                "toolchain binary directory '{}' is missing required tool(s): {}",
                bin_dir.display(),
                missing.join(", ")
            ),
        });
    }

    Ok(())
}
