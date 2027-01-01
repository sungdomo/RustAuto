use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use crate::depfile;
use crate::toolchain::Toolchain;

/// Configuration and invocation helper for generating `#![no_std]` Rust FFI bindings via `bindgen`
/// with the exact RustAuto target triple, CPU, ABI flags, `-ffreestanding`, and sysroot include paths.
#[derive(Debug, Clone)]
pub struct Bindgen<'a> {
    toolchain: &'a Toolchain,
    header: Option<PathBuf>,
    includes: Vec<PathBuf>,
    defines: Vec<(String, Option<String>)>,
    clang_args: Vec<String>,
    allowlist_functions: Vec<String>,
    allowlist_types: Vec<String>,
    allowlist_vars: Vec<String>,
    extra_bindgen_args: Vec<String>,
    ctypes_prefix: String,
    no_layout_tests: bool,
    rust_target: Option<String>,
    rust_edition: Option<String>,
    bindgen_bin: Option<PathBuf>,
    emit_cargo_directives: bool,
}

impl<'a> Bindgen<'a> {
    /// Create a new `bindgen` configuration helper for `toolchain`.
    pub fn new(toolchain: &'a Toolchain) -> Self {
        Self {
            toolchain,
            header: None,
            includes: Vec::new(),
            defines: Vec::new(),
            clang_args: Vec::new(),
            allowlist_functions: Vec::new(),
            allowlist_types: Vec::new(),
            allowlist_vars: Vec::new(),
            extra_bindgen_args: Vec::new(),
            ctypes_prefix: "core::ffi".to_string(),
            no_layout_tests: true,
            rust_target: Some("1.85".to_string()),
            rust_edition: Some("2024".to_string()),
            bindgen_bin: None,
            emit_cargo_directives: true,
        }
    }

    /// Set the C header file to generate bindings from.
    pub fn header(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.header = Some(path.into());
        self
    }

    /// Add a C header include search path (`-I<dir>`).
    pub fn include(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        self.includes.push(dir.into());
        self
    }

    /// Add a preprocessor macro definition (`-D<key>` or `-D<key>=<val>`).
    pub fn define(&mut self, key: impl Into<String>, value: Option<&str>) -> &mut Self {
        self.defines
            .push((key.into(), value.map(ToString::to_string)));
        self
    }

    /// Append an extra Clang argument passed after `--`.
    pub fn clang_arg(&mut self, arg: impl Into<String>) -> &mut Self {
        self.clang_args.push(arg.into());
        self
    }

    /// Restrict generated functions with `--allowlist-function <pattern>`.
    pub fn allowlist_function(&mut self, pattern: impl Into<String>) -> &mut Self {
        self.allowlist_functions.push(pattern.into());
        self
    }

    /// Restrict generated types with `--allowlist-type <pattern>`.
    pub fn allowlist_type(&mut self, pattern: impl Into<String>) -> &mut Self {
        self.allowlist_types.push(pattern.into());
        self
    }

    /// Restrict generated variables with `--allowlist-var <pattern>`.
    pub fn allowlist_var(&mut self, pattern: impl Into<String>) -> &mut Self {
        self.allowlist_vars.push(pattern.into());
        self
    }

    /// Append a raw `bindgen` CLI option before `--`.
    pub fn extra_arg(&mut self, arg: impl Into<String>) -> &mut Self {
        self.extra_bindgen_args.push(arg.into());
        self
    }

    /// Override the `--ctypes-prefix` value (default: `"core::ffi"`).
    pub fn ctypes_prefix(&mut self, prefix: impl Into<String>) -> &mut Self {
        self.ctypes_prefix = prefix.into();
        self
    }

    /// Toggle `--no-layout-tests` (default: `true` for `#![no_std]` bare-metal targets).
    pub fn no_layout_tests(&mut self, disable: bool) -> &mut Self {
        self.no_layout_tests = disable;
        self
    }

    /// Set `--rust-target` (default: `Some("1.85")`, required for edition 2024 with bindgen 0.72+).
    /// Pass `None` to omit the flag.
    pub fn rust_target(&mut self, target: Option<&str>) -> &mut Self {
        self.rust_target = target.map(ToString::to_string);
        self
    }

    /// Set `--rust-edition` (default: `Some("2024")`). Pass `None` to omit the flag.
    pub fn rust_edition(&mut self, edition: Option<&str>) -> &mut Self {
        self.rust_edition = edition.map(ToString::to_string);
        self
    }

    /// Explicitly set the `bindgen` executable path instead of discovering it.
    pub fn bindgen_bin(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.bindgen_bin = Some(path.into());
        self
    }

    /// Enable or disable printing `cargo:*` directives to stdout (default: `true`).
    pub fn emit_cargo_directives(&mut self, enable: bool) -> &mut Self {
        self.emit_cargo_directives = enable;
        self
    }

    /// Return the full Clang argument vector (`--target`, `-mcpu`, ABI flags, `-ffreestanding`,
    /// sysroot `-isystem` paths, user `-I`/`-D`, and extra clang args).
    ///
    /// Useful both internally for the `bindgen` CLI and for callers configuring the `bindgen` crate directly.
    pub fn clang_args(&self) -> Vec<String> {
        let mut args = self.toolchain.target().base_clang_args();
        args.push("-ffreestanding".to_string());
        for sys_inc in self.toolchain.sysroot_include_dirs() {
            args.push("-isystem".to_string());
            args.push(sys_inc.display().to_string());
        }
        for inc in &self.includes {
            args.push(format!("-I{}", inc.display()));
        }
        for (key, val) in &self.defines {
            match val {
                Some(v) => args.push(format!("-D{key}={v}")),
                None => args.push(format!("-D{key}")),
            }
        }
        args.extend(self.clang_args.iter().cloned());
        args
    }

    /// Build the complete `bindgen` CLI argument list for generating `out_path`.
    pub fn cli_args(&self, out_path: &Path) -> Result<Vec<String>, Error> {
        let header = self.header.as_ref().ok_or_else(|| {
            Error::InvalidConfig("rustauto_cc::Bindgen requires header(...) to be set".to_string())
        })?;

        let mut args = vec![
            "--use-core".to_string(),
            "--ctypes-prefix".to_string(),
            self.ctypes_prefix.clone(),
        ];
        if self.no_layout_tests {
            args.push("--no-layout-tests".to_string());
        }
        if let Some(target) = &self.rust_target {
            args.push("--rust-target".to_string());
            args.push(target.clone());
        }
        if let Some(edition) = &self.rust_edition {
            args.push("--rust-edition".to_string());
            args.push(edition.clone());
        }
        for pat in &self.allowlist_functions {
            args.push("--allowlist-function".to_string());
            args.push(pat.clone());
        }
        for pat in &self.allowlist_types {
            args.push("--allowlist-type".to_string());
            args.push(pat.clone());
        }
        for pat in &self.allowlist_vars {
            args.push("--allowlist-var".to_string());
            args.push(pat.clone());
        }
        args.extend(self.extra_bindgen_args.iter().cloned());
        args.push("--depfile".to_string());
        args.push(depfile_path_for(out_path).display().to_string());
        args.push("--output".to_string());
        args.push(out_path.display().to_string());
        args.push(header.display().to_string());
        args.push("--".to_string());
        args.extend(self.clang_args());
        Ok(args)
    }

    /// Generate bindings into `OUT_DIR/<filename>`.
    pub fn generate_to_out_dir(&self, filename: &str) -> Result<PathBuf, Error> {
        let out_dir =
            PathBuf::from(env::var("OUT_DIR").map_err(|_| Error::MissingEnvVar("OUT_DIR"))?);
        let out_path = out_dir.join(filename);
        self.generate(&out_path)?;
        Ok(out_path)
    }

    /// Generate `#![no_std]` Rust FFI bindings to `out_path` using the discovered `bindgen` CLI.
    pub fn generate(&self, out_path: impl AsRef<Path>) -> Result<(), Error> {
        let mut stdout = io::stdout().lock();
        self.generate_with_io(out_path, &mut stdout)
    }

    pub(crate) fn generate_with_io<O: Write>(
        &self,
        out_path: impl AsRef<Path>,
        stdout_out: &mut O,
    ) -> Result<(), Error> {
        let out_path = out_path.as_ref();
        let header = self.header.as_ref().ok_or_else(|| {
            Error::InvalidConfig("rustauto_cc::Bindgen requires header(...) to be set".to_string())
        })?;

        let header_display = header.display().to_string();
        if self.emit_cargo_directives {
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR"
            );
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=RUSTAUTO_HOME");
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=RUSTAUTO_BINDGEN");
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=LIBCLANG_PATH");
            let _ = writeln!(stdout_out, "cargo:rerun-if-changed={header_display}");
        }

        let bindgen_exe = self.resolve_bindgen_bin()?;
        let libclang_path = self.resolve_libclang_path()?;
        let cli_args = self.cli_args(out_path)?;
        let depfile_path = depfile_path_for(out_path);

        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| Error::Io {
                context: format!("creating bindgen output directory '{}'", parent.display()),
                source,
            })?;
        }
        if depfile_path.exists() {
            let _ = fs::remove_file(&depfile_path);
        }

        let mut cmd = Command::new(&bindgen_exe);
        cmd.args(&cli_args);
        cmd.env("LIBCLANG_PATH", &libclang_path);

        let status = cmd.status().map_err(|source| Error::CommandSpawn {
            program: bindgen_exe.clone(),
            source,
        })?;

        if !status.success() {
            return Err(Error::CommandFailed {
                program: bindgen_exe,
                status_code: status.code(),
            });
        }

        if self.emit_cargo_directives {
            let mut emitted = BTreeSet::new();
            emitted.insert(header_display);
            for dep in depfile::read_depfile(&depfile_path)? {
                if emitted.insert(dep.clone()) {
                    let _ = writeln!(stdout_out, "cargo:rerun-if-changed={dep}");
                }
            }
        }

        Ok(())
    }

    pub(crate) fn resolve_libclang_path(&self) -> Result<PathBuf, Error> {
        self.resolve_libclang_path_with_env(|key| env::var(key).ok())
    }

    pub(crate) fn resolve_libclang_path_with_env<F>(&self, get_env: F) -> Result<PathBuf, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        if let Some(env_val) = get_env("LIBCLANG_PATH") {
            let trimmed = env_val.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed);
                if candidate.exists() {
                    return Ok(candidate);
                }
                return Err(Error::BindgenNotFound {
                    details: format!(
                        "LIBCLANG_PATH='{}' does not exist; set LIBCLANG_PATH to a directory containing target-aware libclang.so or unset it to use the bundled RustAuto libclang.so.",
                        candidate.display()
                    ),
                });
            }
        }

        if let Some(lib_dir) = self.toolchain.lib_dir()
            && has_bundled_libclang(&lib_dir)
        {
            return Ok(lib_dir);
        }

        let expected = self.toolchain.root_dir().join("lib").join("libclang.so");
        Err(Error::BindgenNotFound {
            details: format!(
                "bundled target-aware libclang.so not found at '{}'; refusing to fall back silently to host system libclang.so (which lacks TriCore/RH850 backends). \
                 Re-install a complete RustAuto toolchain bundle or set LIBCLANG_PATH to a target-aware libclang directory.",
                expected.display()
            ),
        })
    }

    pub(crate) fn resolve_bindgen_bin(&self) -> Result<PathBuf, Error> {
        self.resolve_bindgen_bin_with_env(|key| env::var(key).ok())
    }

    pub(crate) fn resolve_bindgen_bin_with_env<F>(&self, get_env: F) -> Result<PathBuf, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        if let Some(explicit) = &self.bindgen_bin {
            if explicit.is_file() {
                return Ok(explicit.clone());
            }
            return Err(Error::BindgenNotFound {
                details: format!(
                    "configured bindgen binary '{}' does not exist",
                    explicit.display()
                ),
            });
        }

        if let Some(env_val) = get_env("RUSTAUTO_BINDGEN") {
            let trimmed = env_val.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed);
                if candidate.is_file() {
                    return Ok(candidate);
                }
                return Err(Error::BindgenNotFound {
                    details: format!(
                        "RUSTAUTO_BINDGEN='{}' does not exist or is not a file",
                        candidate.display()
                    ),
                });
            }
        }

        let tc_bindgen = self.toolchain.tool("bindgen");
        if tc_bindgen.is_file() {
            return Ok(tc_bindgen);
        }

        if let Some(path_var) = get_env("PATH") {
            for dir in env::split_paths(&path_var) {
                let candidate = dir.join("bindgen");
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }

        Err(Error::BindgenNotFound {
            details: format!(
                "bindgen CLI not found in RUSTAUTO_BINDGEN, RustAuto toolchain bin/ ('{}'), or PATH. \
                 Re-install a complete RustAuto toolchain bundle containing bundled bin/bindgen and lib/libclang.so, or set RUSTAUTO_BINDGEN=/path/to/bindgen.",
                tc_bindgen.display()
            ),
        })
    }
}

fn has_bundled_libclang(lib_dir: &Path) -> bool {
    if lib_dir.join("libclang.so").is_file() {
        return true;
    }
    let Ok(entries) = fs::read_dir(lib_dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let s = name.to_string_lossy();
        s.starts_with("libclang.so.") && entry.path().is_file()
    })
}

fn depfile_path_for(out_path: &Path) -> PathBuf {
    let mut os = out_path.as_os_str().to_os_string();
    os.push(".d");
    PathBuf::from(os)
}
