use std::collections::hash_map::RandomState;
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Write};
use std::num::NonZeroUsize;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::Error;
use crate::depfile;
use crate::toolchain::Toolchain;

/// Environment variable set by `cargo-rustauto-cov` to propagate coverage mode
/// into Cargo build scripts without requiring per-crate `build.rs` edits.
pub const ENV_COV_MODE: &str = "RUSTAUTO_COV_MODE";

/// Environment variable to enable or configure Clang JSON Compilation Database
/// (`compile_commands.json`) export from `rustauto-cc`.
///
/// Accepts boolean values (`1`/`true`/`on`/`yes` to enable at the default target
/// path, `0`/`false`/`off`/`no` to disable) or a file/directory path.
pub const ENV_EXPORT_COMPILE_COMMANDS: &str = "RUSTAUTO_EXPORT_COMPILE_COMMANDS";

static COMPILE_DB_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
const MAX_COMPILE_DB_TMP_ATTEMPTS: usize = 64;

/// Source-based LLVM coverage instrumentation mode for freestanding C/C++ builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverageMode {
    /// Disable C/C++ coverage instrumentation (overrides `RUSTAUTO_COV_MODE`).
    Off,
    /// Enable LLVM MC/DC instrumentation (`-fprofile-instr-generate -fcoverage-mapping -fcoverage-mcdc -O0 -g`).
    Mcdc,
}

impl CoverageMode {
    /// Parse a coverage mode environment value (e.g. `RUSTAUTO_COV_MODE=mcdc`).
    ///
    /// Accepts `mcdc`, `off`, `0`, `false`, `none`, or an empty string (ASCII case-insensitive).
    /// Returns [`Error::InvalidConfig`] for any unrecognized value.
    pub fn from_env_value(val: &str) -> Result<Self, Error> {
        let trimmed = val.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("off")
            || trimmed.eq_ignore_ascii_case("0")
            || trimmed.eq_ignore_ascii_case("false")
            || trimmed.eq_ignore_ascii_case("none")
        {
            Ok(Self::Off)
        } else if trimmed.eq_ignore_ascii_case("mcdc") {
            Ok(Self::Mcdc)
        } else {
            Err(Error::InvalidConfig(format!(
                "invalid {ENV_COV_MODE} value '{val}': expected one of 'mcdc', 'off', '0', 'false', 'none', or empty"
            )))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceLang {
    C,
    Cpp,
    Asm,
}

#[derive(Debug, Clone)]
struct SourceInput {
    path: PathBuf,
    lang: SourceLang,
}

#[derive(Debug)]
struct CompileJob {
    index: usize,
    program: PathBuf,
    args: Vec<String>,
    compiler: PathBuf,
    compile_args: Vec<String>,
    input: PathBuf,
    output: PathBuf,
    depfile: Option<PathBuf>,
}

#[derive(Debug)]
struct JobOutcome {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    error: Option<Error>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FilePrefixMap {
    Auto,
    Custom(String),
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SafetyCheckResolution {
    Enabled(PathBuf),
    Disabled,
    FallbackMissing { expected_path: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CompileCommandsExport {
    Auto,
    Disabled,
    DefaultPath,
    CustomPath(PathBuf),
}

/// Builder for compiling freestanding C and C++ sources and archiving them with `llvm-ar rcsD`.
#[derive(Debug, Clone)]
pub struct Build<'a> {
    toolchain: &'a Toolchain,
    sources: Vec<SourceInput>,
    headers: Vec<PathBuf>,
    includes: Vec<PathBuf>,
    defines: Vec<(String, Option<String>)>,
    common_flags: Vec<String>,
    c_flags: Vec<String>,
    cpp_flags: Vec<String>,
    asm_flags: Vec<String>,
    opt_level: Option<String>,
    debug: bool,
    warnings_into_errors: bool,
    thin_lto: bool,
    stack_size_section: bool,
    function_sections: bool,
    data_sections: bool,
    file_prefix_map: FilePrefixMap,
    safety_check: Option<bool>,
    out_dir: Option<PathBuf>,
    emit_cargo_directives: bool,
    jobs: Option<usize>,
    coverage_mode: Option<CoverageMode>,
    compile_commands: CompileCommandsExport,
}

impl<'a> Build<'a> {
    /// Create a new C/C++ static-library builder backed by `toolchain`.
    pub fn new(toolchain: &'a Toolchain) -> Self {
        Self {
            toolchain,
            sources: Vec::new(),
            headers: Vec::new(),
            includes: Vec::new(),
            defines: Vec::new(),
            common_flags: Vec::new(),
            c_flags: Vec::new(),
            cpp_flags: Vec::new(),
            asm_flags: Vec::new(),
            opt_level: None,
            debug: true,
            warnings_into_errors: true,
            thin_lto: false,
            stack_size_section: true,
            function_sections: true,
            data_sections: true,
            file_prefix_map: FilePrefixMap::Auto,
            safety_check: None,
            out_dir: None,
            emit_cargo_directives: true,
            jobs: None,
            coverage_mode: None,
            compile_commands: CompileCommandsExport::Auto,
        }
    }

    /// Add a C source file (compiled with `clang`).
    pub fn file(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.sources.push(SourceInput {
            path: path.into(),
            lang: SourceLang::C,
        });
        self
    }

    /// Add multiple C source files.
    pub fn files<I, P>(&mut self, paths: I) -> &mut Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        for path in paths {
            self.file(path);
        }
        self
    }

    /// Add a C++ source file (compiled with `clang++ -std=c++17 -fno-exceptions -fno-rtti`).
    pub fn cpp_file(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.sources.push(SourceInput {
            path: path.into(),
            lang: SourceLang::Cpp,
        });
        self
    }

    /// Add multiple C++ source files.
    pub fn cpp_files<I, P>(&mut self, paths: I) -> &mut Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        for path in paths {
            self.cpp_file(path);
        }
        self
    }

    /// Add an assembly source file (`.s` or `.S`, assembled with `clang`).
    pub fn asm_file(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.sources.push(SourceInput {
            path: path.into(),
            lang: SourceLang::Asm,
        });
        self
    }

    /// Add multiple assembly source files (`.s` or `.S`).
    pub fn asm_files<I, P>(&mut self, paths: I) -> &mut Self
    where
        I: IntoIterator<Item = P>,
        P: Into<PathBuf>,
    {
        for path in paths {
            self.asm_file(path);
        }
        self
    }

    /// Register a header file for `cargo:rerun-if-changed` tracking.
    pub fn header(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.headers.push(path.into());
        self
    }

    /// Add an include directory (`-I<dir>`).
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

    /// Append a compiler flag passed to both C and C++ compilations.
    pub fn flag(&mut self, flag: impl Into<String>) -> &mut Self {
        self.common_flags.push(flag.into());
        self
    }

    /// Append a C-only compiler flag.
    pub fn c_flag(&mut self, flag: impl Into<String>) -> &mut Self {
        self.c_flags.push(flag.into());
        self
    }

    /// Append a C++-only compiler flag.
    pub fn cpp_flag(&mut self, flag: impl Into<String>) -> &mut Self {
        self.cpp_flags.push(flag.into());
        self
    }

    /// Append an assembly-only compiler flag.
    pub fn asm_flag(&mut self, flag: impl Into<String>) -> &mut Self {
        self.asm_flags.push(flag.into());
        self
    }

    /// Override optimization level (default: Cargo's `OPT_LEVEL`, falling back to `"2"` -> `-O2`).
    pub fn opt_level(&mut self, level: impl Into<String>) -> &mut Self {
        self.opt_level = Some(level.into());
        self
    }

    /// Enable or disable DWARF debug info (`-g`, default: `true`).
    pub fn debug(&mut self, enable: bool) -> &mut Self {
        self.debug = enable;
        self
    }

    /// Enable or disable `-Wall -Werror` (default: `true`).
    pub fn warnings_into_errors(&mut self, enable: bool) -> &mut Self {
        self.warnings_into_errors = enable;
        self
    }

    /// Enable or disable `-flto=thin` for cross-language ThinLTO (default: `false`).
    pub fn thin_lto(&mut self, enable: bool) -> &mut Self {
        self.thin_lto = enable;
        self
    }

    /// Enable or disable `-fstack-size-section` for static worst-case stack budgeting (default: `true`).
    pub fn stack_size_section(&mut self, enable: bool) -> &mut Self {
        self.stack_size_section = enable;
        self
    }

    /// Enable or disable `-ffunction-sections` for dead-function garbage collection (default: `true`).
    pub fn function_sections(&mut self, enable: bool) -> &mut Self {
        self.function_sections = enable;
        self
    }

    /// Enable or disable `-fdata-sections` for dead-data garbage collection (default: `true`).
    pub fn data_sections(&mut self, enable: bool) -> &mut Self {
        self.data_sections = enable;
        self
    }

    /// Override or disable `-ffile-prefix-map` path remapping for reproducible builds.
    ///
    /// By default, `rustauto-cc` emits `-ffile-prefix-map=<CARGO_MANIFEST_DIR>=/src` when
    /// `CARGO_MANIFEST_DIR` is set and no explicit `-ffile-prefix-map=` flag was added.
    /// Pass `Some("<from>=<to>")` to set an explicit mapping or `None` to opt out.
    pub fn file_prefix_map(&mut self, mapping: Option<&str>) -> &mut Self {
        self.file_prefix_map = match mapping.map(str::trim).filter(|s| !s.is_empty()) {
            Some(val) => FilePrefixMap::Custom(val.to_string()),
            None => FilePrefixMap::Disabled,
        };
        self
    }

    /// Explicitly enable or disable wrapping `clang`/`clang++` with `rustauto-safety-check`.
    ///
    /// By default (when unset and `RUSTAUTO_SAFETY_CHECK` is unset or empty/whitespace),
    /// `rustauto-cc` wraps compiler invocations with `rustauto-safety-check` when the binary is
    /// found in the toolchain `bin/` directory or `RUSTC_WRAPPER`. If the wrapper binary is
    /// absent in implicit default mode, `rustauto-cc` falls back to direct `clang`/`clang++`
    /// invocation and emits a `cargo:warning=` diagnostic (when `emit_cargo_directives` is
    /// enabled).
    ///
    /// Calling `.safety_check(true)` or setting `RUSTAUTO_SAFETY_CHECK` to a truthy boolean
    /// (`"1"`, `"true"`, `"on"`, `"yes"`) fails closed with [`Error::ToolchainNotFound`] if
    /// `rustauto-safety-check` cannot be located. Calling `.safety_check(false)` (which takes
    /// precedence over `RUSTAUTO_SAFETY_CHECK`) or setting `RUSTAUTO_SAFETY_CHECK` to a falsy
    /// boolean (`"0"`, `"false"`, `"off"`, `"no"`) silently invokes `clang`/`clang++` directly.
    pub fn safety_check(&mut self, enable: bool) -> &mut Self {
        self.safety_check = Some(enable);
        self
    }

    /// Override output directory (defaults to Cargo's `OUT_DIR`).
    pub fn out_dir(&mut self, dir: impl Into<PathBuf>) -> &mut Self {
        self.out_dir = Some(dir.into());
        self
    }

    /// Enable or disable printing `cargo:*` directives to stdout (default: `true`).
    pub fn emit_cargo_directives(&mut self, enable: bool) -> &mut Self {
        self.emit_cargo_directives = enable;
        self
    }

    /// Override the maximum number of concurrent compiler invocations.
    ///
    /// When unset, `Build::compile` reads Cargo's `NUM_JOBS` environment variable,
    /// then falls back to `std::thread::available_parallelism()`, and finally `1`.
    pub fn jobs(&mut self, jobs: usize) -> &mut Self {
        self.jobs = Some(jobs);
        self
    }

    /// Explicitly override the coverage instrumentation mode for this archive.
    ///
    /// When unset, `Build` automatically inspects `RUSTAUTO_COV_MODE` (enabling
    /// LLVM MC/DC instrumentation when `RUSTAUTO_COV_MODE=mcdc`). Pass
    /// `CoverageMode::Off` to opt out for third-party or ROM-constrained C/C++
    /// translation units that cannot compile with `-O0` or `-fcoverage-mcdc`.
    pub fn coverage_mode(&mut self, mode: CoverageMode) -> &mut Self {
        self.coverage_mode = Some(mode);
        self
    }

    /// Enable or disable exporting a Clang JSON Compilation Database (`compile_commands.json`).
    ///
    /// By default (when unset), compilation database export is disabled unless
    /// `RUSTAUTO_EXPORT_COMPILE_COMMANDS` is set in the environment, so `cargo package`,
    /// `cargo publish`, and hermetic CI builds never write outside `OUT_DIR`.
    /// Passing `true` writes `compile_commands.json` atomically to
    /// `<CARGO_TARGET_DIR>/rustauto/compile_commands.json` (or
    /// `<CARGO_MANIFEST_DIR>/target/rustauto/compile_commands.json`).
    /// Passing `false` disables export even if `RUSTAUTO_EXPORT_COMPILE_COMMANDS` is set.
    pub fn export_compile_commands(&mut self, enable: bool) -> &mut Self {
        self.compile_commands = if enable {
            CompileCommandsExport::DefaultPath
        } else {
            CompileCommandsExport::Disabled
        };
        self
    }

    /// Export a Clang JSON Compilation Database (`compile_commands.json`) to an explicit
    /// file path or directory (if `path` does not end in `.json`, `compile_commands.json`
    /// is appended).
    pub fn compile_commands_path(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.compile_commands = CompileCommandsExport::CustomPath(path.into());
        self
    }

    pub(crate) fn resolve_compile_commands_path_with_env<F>(
        &self,
        out_dir: &Path,
        get_env: &F,
    ) -> Result<Option<PathBuf>, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        let manifest_dir = get_env("CARGO_MANIFEST_DIR")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let default_path = || -> PathBuf {
            if let Some(target_dir) = get_env("CARGO_TARGET_DIR")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                PathBuf::from(target_dir)
                    .join("rustauto")
                    .join("compile_commands.json")
            } else if let Some(ref manifest) = manifest_dir {
                manifest
                    .join("target")
                    .join("rustauto")
                    .join("compile_commands.json")
            } else {
                out_dir.join("compile_commands.json")
            }
        };

        let normalize_custom = |raw: PathBuf| -> Result<PathBuf, Error> {
            if raw.as_os_str().is_empty() {
                return Err(Error::InvalidConfig(
                    "compile_commands_path must not be empty".to_string(),
                ));
            }
            let resolved = if raw.is_relative() {
                match &manifest_dir {
                    Some(manifest) => manifest.join(&raw),
                    None => raw,
                }
            } else {
                raw
            };
            let is_json_file = resolved
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if is_json_file {
                Ok(resolved)
            } else {
                Ok(resolved.join("compile_commands.json"))
            }
        };

        match &self.compile_commands {
            CompileCommandsExport::Disabled => Ok(None),
            CompileCommandsExport::DefaultPath => Ok(Some(default_path())),
            CompileCommandsExport::CustomPath(path) => Ok(Some(normalize_custom(path.clone())?)),
            CompileCommandsExport::Auto => {
                let Some(raw) = get_env(ENV_EXPORT_COMPILE_COMMANDS) else {
                    return Ok(None);
                };
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Ok(None);
                }
                if trimmed.eq_ignore_ascii_case("1")
                    || trimmed.eq_ignore_ascii_case("true")
                    || trimmed.eq_ignore_ascii_case("on")
                    || trimmed.eq_ignore_ascii_case("yes")
                {
                    Ok(Some(default_path()))
                } else if trimmed.eq_ignore_ascii_case("0")
                    || trimmed.eq_ignore_ascii_case("false")
                    || trimmed.eq_ignore_ascii_case("off")
                    || trimmed.eq_ignore_ascii_case("no")
                {
                    Ok(None)
                } else {
                    Ok(Some(normalize_custom(PathBuf::from(trimmed))?))
                }
            }
        }
    }

    /// Resolve the active [`CoverageMode`] using an injected environment lookup.
    pub(crate) fn resolve_coverage_mode_with_env<F>(
        &self,
        get_env: &F,
    ) -> Result<CoverageMode, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        if let Some(explicit) = self.coverage_mode {
            return Ok(explicit);
        }
        match get_env(ENV_COV_MODE) {
            Some(val) => CoverageMode::from_env_value(&val),
            None => Ok(CoverageMode::Off),
        }
    }

    /// Return the resolved compiler flags for a C or C++ source file (excluding `-c <src> -o <obj>`).
    pub fn compile_args_for(&self, is_cpp: bool) -> Result<Vec<String>, Error> {
        self.compile_args_for_with_env(is_cpp, &|key| env::var(key).ok())
    }

    /// Return the resolved compiler flags for a C or C++ source file (excluding `-c <src> -o <obj>`),
    /// using an injected environment lookup for `OPT_LEVEL`, `CARGO_MANIFEST_DIR`, and `RUSTAUTO_COV_MODE`.
    pub(crate) fn compile_args_for_with_env<F>(
        &self,
        is_cpp: bool,
        get_env: &F,
    ) -> Result<Vec<String>, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        let cov_mode = self.resolve_coverage_mode_with_env(get_env)?;
        let mut args = self.toolchain.target().base_clang_args();
        args.push("-ffreestanding".to_string());
        match cov_mode {
            CoverageMode::Mcdc => {
                args.push("-fprofile-instr-generate".to_string());
                args.push("-fcoverage-mapping".to_string());
                args.push("-fcoverage-mcdc".to_string());
                args.push("-O0".to_string());
                args.push("-g".to_string());
            }
            CoverageMode::Off => {
                let opt_level = self
                    .opt_level
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .or_else(|| {
                        get_env("OPT_LEVEL")
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| "2".to_string());
                args.push(format!("-O{opt_level}"));
                if self.debug {
                    args.push("-g".to_string());
                }
            }
        }
        if self.stack_size_section {
            args.push("-fstack-size-section".to_string());
        }
        if self.function_sections {
            args.push("-ffunction-sections".to_string());
        }
        if self.data_sections {
            args.push("-fdata-sections".to_string());
        }
        match &self.file_prefix_map {
            FilePrefixMap::Custom(val) => {
                if val.starts_with("-ffile-prefix-map=") {
                    args.push(val.clone());
                } else {
                    args.push(format!("-ffile-prefix-map={val}"));
                }
            }
            FilePrefixMap::Auto => {
                let lang_flags = if is_cpp {
                    &self.cpp_flags
                } else {
                    &self.c_flags
                };
                let has_explicit_prefix_map = self
                    .common_flags
                    .iter()
                    .chain(lang_flags.iter())
                    .any(|f| f.starts_with("-ffile-prefix-map="));
                if !has_explicit_prefix_map
                    && let Some(manifest_dir) = get_env("CARGO_MANIFEST_DIR")
                {
                    let trimmed = manifest_dir.trim();
                    if !trimmed.is_empty() {
                        args.push(format!("-ffile-prefix-map={trimmed}=/src"));
                    }
                }
            }
            FilePrefixMap::Disabled => {}
        }
        if self.warnings_into_errors {
            args.push("-Wall".to_string());
            args.push("-Werror".to_string());
        }
        if self.thin_lto {
            args.push("-flto=thin".to_string());
        }
        if is_cpp {
            args.push("-std=c++17".to_string());
            args.push("-fno-exceptions".to_string());
            args.push("-fno-rtti".to_string());
            args.extend(self.cpp_flags.iter().cloned());
        } else {
            args.extend(self.c_flags.iter().cloned());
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
        args.extend(self.common_flags.iter().cloned());
        Ok(args)
    }

    /// Return the resolved compiler flags for an assembly source file (`.s` or `.S`,
    /// excluding `-c <src> -o <obj>`), omitting C/C++-only flags.
    pub(crate) fn compile_args_for_asm(&self) -> Vec<String> {
        let mut args = self.toolchain.target().base_clang_args();
        if self.debug {
            args.push("-g".to_string());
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
        args.extend(self.asm_flags.iter().cloned());
        args.extend(self.common_flags.iter().cloned());
        args
    }

    pub(crate) fn resolve_safety_check_with_env<F>(
        &self,
        get_env: &F,
    ) -> Result<SafetyCheckResolution, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        if self.safety_check == Some(false) {
            return Ok(SafetyCheckResolution::Disabled);
        }

        let env_opt_in = if self.safety_check.is_none() {
            match get_env("RUSTAUTO_SAFETY_CHECK") {
                Some(val) => match parse_bool_env("RUSTAUTO_SAFETY_CHECK", &val)? {
                    Some(false) => return Ok(SafetyCheckResolution::Disabled),
                    Some(true) => true,
                    None => false,
                },
                None => false,
            }
        } else {
            false
        };

        let tc_wrapper = self.toolchain.tool("rustauto-safety-check");
        if tc_wrapper.is_file() {
            return Ok(SafetyCheckResolution::Enabled(tc_wrapper));
        }

        if let Some(wrapper_env) = get_env("RUSTC_WRAPPER") {
            let trimmed = wrapper_env.trim();
            if !trimmed.is_empty() {
                let candidate = PathBuf::from(trimmed);
                if is_rustauto_safety_check_path(&candidate) {
                    if candidate.is_file() {
                        return Ok(SafetyCheckResolution::Enabled(candidate));
                    }
                    if candidate.components().count() == 1
                        && let Some(path_var) = get_env("PATH")
                    {
                        for dir in env::split_paths(&path_var) {
                            let resolved = dir.join(&candidate);
                            if resolved.is_file() {
                                return Ok(SafetyCheckResolution::Enabled(resolved));
                            }
                        }
                    }
                }
            }
        }

        if self.safety_check == Some(true) {
            return Err(Error::ToolchainNotFound {
                details: format!(
                    "safety_check(true) requested, but 'rustauto-safety-check' was not found at '{}' or via RUSTC_WRAPPER; install 'rustauto-safety-check' or opt out with .safety_check(false) or RUSTAUTO_SAFETY_CHECK=0",
                    tc_wrapper.display()
                ),
            });
        }

        if env_opt_in {
            return Err(Error::ToolchainNotFound {
                details: format!(
                    "RUSTAUTO_SAFETY_CHECK enabled, but 'rustauto-safety-check' was not found at '{}' or via RUSTC_WRAPPER; install 'rustauto-safety-check' or opt out with RUSTAUTO_SAFETY_CHECK=0 or .safety_check(false)",
                    tc_wrapper.display()
                ),
            });
        }

        Ok(SafetyCheckResolution::FallbackMissing {
            expected_path: tc_wrapper,
        })
    }

    #[cfg(test)]
    pub(crate) fn resolve_safety_check_bin_with_env<F>(
        &self,
        get_env: &F,
    ) -> Result<Option<PathBuf>, Error>
    where
        F: Fn(&str) -> Option<String>,
    {
        match self.resolve_safety_check_with_env(get_env)? {
            SafetyCheckResolution::Enabled(path) => Ok(Some(path)),
            SafetyCheckResolution::Disabled | SafetyCheckResolution::FallbackMissing { .. } => {
                Ok(None)
            }
        }
    }

    /// Compile all registered C/C++ sources, archive them into `lib<lib_name>.a` with
    /// `llvm-ar rcsD`, and emit Cargo rerun and link directives.
    pub fn compile(&self, lib_name: &str) -> Result<PathBuf, Error> {
        let mut stdout = io::stdout().lock();
        let mut stderr = io::stderr().lock();
        self.compile_with_env_and_io(lib_name, |key| env::var(key).ok(), &mut stdout, &mut stderr)
    }

    #[cfg(test)]
    pub(crate) fn compile_with_env_and_stderr<F, W>(
        &self,
        lib_name: &str,
        get_env: F,
        stderr_out: &mut W,
    ) -> Result<PathBuf, Error>
    where
        F: Fn(&str) -> Option<String>,
        W: Write,
    {
        let mut sink = io::sink();
        self.compile_with_env_and_io(lib_name, get_env, &mut sink, stderr_out)
    }

    pub(crate) fn compile_with_env_and_io<F, O, W>(
        &self,
        lib_name: &str,
        get_env: F,
        stdout_out: &mut O,
        stderr_out: &mut W,
    ) -> Result<PathBuf, Error>
    where
        F: Fn(&str) -> Option<String>,
        O: Write,
        W: Write,
    {
        if self.sources.is_empty() {
            return Err(Error::InvalidConfig(
                "rustauto_cc::Build::compile called with no C, C++, or assembly source files"
                    .to_string(),
            ));
        }
        if lib_name.trim().is_empty() {
            return Err(Error::InvalidConfig(
                "library name passed to compile() must not be empty".to_string(),
            ));
        }

        let out_dir = match &self.out_dir {
            Some(dir) => dir.clone(),
            None => PathBuf::from(get_env("OUT_DIR").ok_or(Error::MissingEnvVar("OUT_DIR"))?),
        };
        fs::create_dir_all(&out_dir).map_err(|source| Error::Io {
            context: format!("creating output directory '{}'", out_dir.display()),
            source,
        })?;

        let mut emitted_paths = BTreeSet::new();
        if self.emit_cargo_directives {
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR"
            );
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=RUSTAUTO_HOME");
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=RUSTC");
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=OPT_LEVEL");
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed=RUSTC_WRAPPER");
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_SAFETY_CHECK"
            );
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_SAFETY_PROFILE"
            );
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST"
            );
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed=RUSTAUTO_AUDIT_MANIFEST_DIR"
            );
            let _ = writeln!(stdout_out, "cargo:rerun-if-env-changed={ENV_COV_MODE}");
            let _ = writeln!(
                stdout_out,
                "cargo:rerun-if-env-changed={ENV_EXPORT_COMPILE_COMMANDS}"
            );
            for src in &self.sources {
                let p = src.path.display().to_string();
                emitted_paths.insert(p.clone());
                let _ = writeln!(stdout_out, "cargo:rerun-if-changed={p}");
            }
            for hdr in &self.headers {
                let p = hdr.display().to_string();
                if emitted_paths.insert(p.clone()) {
                    let _ = writeln!(stdout_out, "cargo:rerun-if-changed={p}");
                }
            }
        }

        let safety_check_bin = match self.resolve_safety_check_with_env(&get_env)? {
            SafetyCheckResolution::Enabled(path) => Some(path),
            SafetyCheckResolution::Disabled => None,
            SafetyCheckResolution::FallbackMissing { expected_path } => {
                if self.emit_cargo_directives {
                    let _ = writeln!(
                        stdout_out,
                        "cargo:warning=rustauto-cc: '{}' not found (and RUSTC_WRAPPER is not rustauto-safety-check); invoking clang/clang++ directly without safety-check validation. Set RUSTAUTO_SAFETY_CHECK=0 or .safety_check(false) to opt out.",
                        expected_path.display()
                    );
                }
                None
            }
        };

        let mut compile_jobs = Vec::with_capacity(self.sources.len());
        let mut objects = Vec::with_capacity(self.sources.len());
        for (idx, src) in self.sources.iter().enumerate() {
            let stem = src
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("obj");
            let obj_path = out_dir.join(format!("{idx:02}_{stem}.o"));
            let is_unpreprocessed_asm = src.lang == SourceLang::Asm
                && src.path.extension().and_then(|e| e.to_str()) == Some("s");
            let dep_path = if is_unpreprocessed_asm {
                None
            } else {
                let p = out_dir.join(format!("{idx:02}_{stem}.d"));
                if p.exists() {
                    let _ = fs::remove_file(&p);
                }
                Some(p)
            };
            let (compiler, compile_args) = match src.lang {
                SourceLang::C => ("clang", self.compile_args_for_with_env(false, &get_env)?),
                SourceLang::Cpp => ("clang++", self.compile_args_for_with_env(true, &get_env)?),
                SourceLang::Asm => ("clang", self.compile_args_for_asm()),
            };
            let compiler_path = self.toolchain.tool(compiler);
            let (program, args) = match &safety_check_bin {
                Some(wrapper) => {
                    let mut wrapped_args = Vec::with_capacity(compile_args.len() + 1);
                    wrapped_args.push(compiler_path.display().to_string());
                    wrapped_args.extend(compile_args.iter().cloned());
                    (wrapper.clone(), wrapped_args)
                }
                None => (compiler_path.clone(), compile_args.clone()),
            };
            compile_jobs.push(CompileJob {
                index: idx,
                program,
                args,
                compiler: compiler_path,
                compile_args,
                input: src.path.clone(),
                output: obj_path.clone(),
                depfile: dep_path,
            });
            objects.push(obj_path);
        }

        if let Some(compile_db_path) =
            self.resolve_compile_commands_path_with_env(&out_dir, &get_env)?
        {
            let working_dir = get_env("CARGO_MANIFEST_DIR")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            write_compile_commands_atomic(&compile_db_path, &working_dir, &compile_jobs)?;
        }

        let num_jobs_env = get_env("NUM_JOBS");
        let available = thread::available_parallelism().ok().map(NonZeroUsize::get);
        let worker_count = resolve_worker_count(
            self.jobs,
            num_jobs_env.as_deref(),
            available,
            compile_jobs.len(),
        );

        let outcomes = execute_compile_jobs(&compile_jobs, worker_count);
        flush_outcomes(outcomes, stderr_out)?;

        if self.emit_cargo_directives {
            let mut discovered_deps = BTreeSet::new();
            for job in &compile_jobs {
                let Some(ref depfile_path) = job.depfile else {
                    continue;
                };
                for dep in depfile::read_depfile(depfile_path)? {
                    if !emitted_paths.contains(&dep) {
                        discovered_deps.insert(dep);
                    }
                }
            }
            for dep in discovered_deps {
                let _ = writeln!(stdout_out, "cargo:rerun-if-changed={dep}");
            }
        }

        let archive_path = out_dir.join(format!("lib{lib_name}.a"));
        if archive_path.exists() {
            let _ = fs::remove_file(&archive_path);
        }

        let mut ar_args = Vec::with_capacity(2 + objects.len());
        ar_args.push("rcsD".to_string());
        ar_args.push(archive_path.display().to_string());
        for obj in &objects {
            ar_args.push(obj.display().to_string());
        }
        run_tool(&self.toolchain.tool("llvm-ar"), &ar_args, &[])?;

        if self.emit_cargo_directives {
            let _ = writeln!(
                stdout_out,
                "cargo:rustc-link-search=native={}",
                out_dir.display()
            );
            let _ = writeln!(stdout_out, "cargo:rustc-link-lib=static={lib_name}");
        }

        Ok(archive_path)
    }
}

fn parse_bool_env(var_name: &str, val: &str) -> Result<Option<bool>, Error> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.eq_ignore_ascii_case("1")
        || trimmed.eq_ignore_ascii_case("true")
        || trimmed.eq_ignore_ascii_case("on")
        || trimmed.eq_ignore_ascii_case("yes")
    {
        Ok(Some(true))
    } else if trimmed.eq_ignore_ascii_case("0")
        || trimmed.eq_ignore_ascii_case("false")
        || trimmed.eq_ignore_ascii_case("off")
        || trimmed.eq_ignore_ascii_case("no")
    {
        Ok(Some(false))
    } else {
        Err(Error::InvalidConfig(format!(
            "invalid {var_name} value '{val}': expected one of '1', 'true', 'on', 'yes', '0', 'false', 'off', 'no'"
        )))
    }
}

fn is_rustauto_safety_check_path(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem == "rustauto-safety-check")
}

pub(crate) fn resolve_worker_count(
    explicit_jobs: Option<usize>,
    num_jobs_env: Option<&str>,
    available_parallelism: Option<usize>,
    source_count: usize,
) -> usize {
    let parsed_env_jobs = num_jobs_env
        .and_then(|val| val.trim().parse::<usize>().ok())
        .filter(|&n| n > 0);
    let requested = explicit_jobs
        .or(parsed_env_jobs)
        .or(available_parallelism)
        .unwrap_or(1);
    requested.clamp(1, source_count.max(1))
}

fn execute_compile_jobs(jobs: &[CompileJob], worker_count: usize) -> Vec<Option<JobOutcome>> {
    if worker_count <= 1 {
        let mut outcomes: Vec<Option<JobOutcome>> = (0..jobs.len()).map(|_| None).collect();
        for job in jobs {
            let outcome = run_compile_job(job);
            let failed = outcome.error.is_some();
            outcomes[job.index] = Some(outcome);
            if failed {
                break;
            }
        }
        return outcomes;
    }

    let next_idx = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let outcomes: Mutex<Vec<Option<JobOutcome>>> =
        Mutex::new((0..jobs.len()).map(|_| None).collect());

    thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                loop {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    if idx >= jobs.len() {
                        break;
                    }
                    let job = &jobs[idx];
                    let outcome = run_compile_job(job);
                    if outcome.error.is_some() {
                        stop.store(true, Ordering::Release);
                    }
                    outcomes.lock().unwrap_or_else(|e| e.into_inner())[job.index] = Some(outcome);
                }
            });
        }
    });

    outcomes.into_inner().unwrap_or_else(|e| e.into_inner())
}

fn retry_etxtbsy<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    const MAX_ATTEMPTS: usize = 5;
    let mut attempt = 0usize;
    loop {
        match f() {
            Err(err)
                if err.kind() == io::ErrorKind::ExecutableFileBusy
                    && attempt + 1 < MAX_ATTEMPTS =>
            {
                attempt += 1;
                thread::sleep(std::time::Duration::from_millis(5));
            }
            other => return other,
        }
    }
}

fn run_compile_job(job: &CompileJob) -> JobOutcome {
    let output = retry_etxtbsy(|| {
        let mut cmd = Command::new(&job.program);
        cmd.args(&job.args);
        if let Some(ref depfile) = job.depfile {
            cmd.arg("-MD").arg("-MF").arg(depfile);
        }
        cmd.arg("-c")
            .arg(&job.input)
            .arg("-o")
            .arg(&job.output)
            .output()
    });

    match output {
        Ok(out) => {
            let error = if out.status.success() {
                None
            } else {
                Some(Error::CommandFailed {
                    program: job.program.clone(),
                    status_code: out.status.code(),
                })
            };
            JobOutcome {
                stdout: out.stdout,
                stderr: out.stderr,
                error,
            }
        }
        Err(source) => JobOutcome {
            stdout: Vec::new(),
            stderr: Vec::new(),
            error: Some(Error::CommandSpawn {
                program: job.program.clone(),
                source,
            }),
        },
    }
}

fn flush_outcomes<W: Write>(
    outcomes: Vec<Option<JobOutcome>>,
    stderr_out: &mut W,
) -> Result<(), Error> {
    let mut first_error = None;
    for outcome in outcomes.into_iter().flatten() {
        if !outcome.stdout.is_empty() {
            let _ = stderr_out.write_all(&outcome.stdout);
        }
        if !outcome.stderr.is_empty() {
            let _ = stderr_out.write_all(&outcome.stderr);
        }
        if first_error.is_none()
            && let Some(err) = outcome.error
        {
            first_error = Some(err);
        }
    }
    let _ = stderr_out.flush();

    if let Some(err) = first_error {
        return Err(err);
    }
    Ok(())
}

fn run_tool(program: &Path, args: &[String], tail: &[String]) -> Result<(), Error> {
    let status = retry_etxtbsy(|| Command::new(program).args(args).args(tail).status()).map_err(
        |source| Error::CommandSpawn {
            program: program.to_path_buf(),
            source,
        },
    )?;

    if !status.success() {
        return Err(Error::CommandFailed {
            program: program.to_path_buf(),
            status_code: status.code(),
        });
    }

    Ok(())
}

struct CompileDbLock {
    path: PathBuf,
}

impl CompileDbLock {
    fn acquire(target_path: &Path) -> Option<Self> {
        let mut lock_os = target_path.as_os_str().to_os_string();
        lock_os.push(".lock");
        let lock_path = PathBuf::from(lock_os);
        let start = std::time::Instant::now();
        let max_wait = std::time::Duration::from_secs(10);
        let stale_after = std::time::Duration::from_secs(30);
        let mut attempt = 0u32;

        loop {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(_) => return Some(Self { path: lock_path }),
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    if let Ok(meta) = fs::metadata(&lock_path)
                        && let Ok(modified) = meta.modified()
                        && let Ok(age) = std::time::SystemTime::now().duration_since(modified)
                        && age > stale_after
                    {
                        let seq = COMPILE_DB_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
                        let mut stale_os = lock_path.as_os_str().to_os_string();
                        stale_os.push(format!(".stale.{}.{seq}", std::process::id()));
                        let stale_path = PathBuf::from(stale_os);
                        if fs::rename(&lock_path, &stale_path).is_ok() {
                            let _ = fs::remove_file(&stale_path);
                            continue;
                        }
                    }
                    if start.elapsed() >= max_wait {
                        return None;
                    }
                    let wait_ms = (1u64 << attempt.min(4)).min(16);
                    thread::sleep(std::time::Duration::from_millis(wait_ms));
                    attempt = attempt.saturating_add(1);
                }
                Err(_) => return None,
            }
        }
    }
}

impl Drop for CompileDbLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn split_json_array_objects(text: &str) -> Option<Vec<String>> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?;
    let mut objects = Vec::new();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escape = false;
    let mut obj_start: Option<usize> = None;

    for (idx, ch) in inner.char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => {
                if depth == 0 {
                    obj_start = Some(idx);
                }
                depth += 1;
            }
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    let start = obj_start.take()?;
                    objects.push(inner[start..=idx].trim().to_string());
                }
            }
            _ => {}
        }
    }
    if depth != 0 || in_str {
        return None;
    }
    Some(objects)
}

struct RenderedCompileEntry {
    key: Option<(String, String)>,
    json: String,
}

impl AsRef<str> for RenderedCompileEntry {
    fn as_ref(&self) -> &str {
        &self.json
    }
}

fn extract_json_string_field(obj: &str, quoted_field: &str) -> Option<String> {
    let pos = obj.find(quoted_field)?;
    let rest = obj[pos + quoted_field.len()..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let mut chars = rest.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escape = false;
    for ch in chars {
        if escape {
            escape = false;
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' | '\\' | '/' => out.push(ch),
                other => out.push(other),
            }
        } else if ch == '\\' {
            escape = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn entry_key(obj: &str) -> Option<(String, String)> {
    Some((
        extract_json_string_field(obj, "\"file\"")?,
        extract_json_string_field(obj, "\"output\"")?,
    ))
}

fn format_compile_commands_array<T: AsRef<str>>(entries: &[T]) -> String {
    let total_len: usize = 4 + entries.iter().map(|e| e.as_ref().len() + 4).sum::<usize>();
    let mut out = String::with_capacity(total_len);
    out.push_str("[\n");
    for (idx, obj) in entries.iter().enumerate() {
        out.push_str("  ");
        out.push_str(obj.as_ref());
        if idx + 1 < entries.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

fn merge_compile_entries(mut existing: Vec<String>, incoming: Vec<RenderedCompileEntry>) -> String {
    let mut index: HashMap<(String, String), usize> = HashMap::with_capacity(existing.len());
    for (idx, obj) in existing.iter().enumerate() {
        if let Some(key) = entry_key(obj) {
            index.entry(key).or_insert(idx);
        }
    }

    for entry in incoming {
        if let Some(key) = entry.key {
            if let Some(&idx) = index.get(&key) {
                existing[idx] = entry.json;
            } else {
                let idx = existing.len();
                existing.push(entry.json);
                index.insert(key, idx);
            }
        } else {
            existing.push(entry.json);
        }
    }

    format_compile_commands_array(&existing)
}

#[cfg(test)]
pub(crate) fn merge_compile_commands_json(existing_text: &str, new_json: &str) -> String {
    let (Some(existing), Some(incoming_objects)) = (
        split_json_array_objects(existing_text),
        split_json_array_objects(new_json),
    ) else {
        return new_json.to_string();
    };

    let incoming: Vec<RenderedCompileEntry> = incoming_objects
        .into_iter()
        .map(|json| {
            let key = entry_key(&json);
            RenderedCompileEntry { key, json }
        })
        .collect();

    merge_compile_entries(existing, incoming)
}

fn random_hex_128(pid: u32, seq: u64) -> String {
    let mut bytes = [0u8; 16];
    let filled_from_os = fill_os_random(&mut bytes);
    if !filled_from_os {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u32(pid);
        h1.write_u64(seq);
        h1.write_u128(nanos);
        let a = h1.finish();

        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(a);
        h2.write_u64(seq.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let b = h2.finish();

        bytes[..8].copy_from_slice(&a.to_le_bytes());
        bytes[8..].copy_from_slice(&b.to_le_bytes());
    }

    let mut hex = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(unix)]
fn fill_os_random(buf: &mut [u8]) -> bool {
    use std::io::Read;
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(buf))
        .is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_buf: &mut [u8]) -> bool {
    false
}

fn write_compile_commands_atomic(
    dest_path: &Path,
    working_dir: &Path,
    jobs: &[CompileJob],
) -> Result<(), Error> {
    let parent = match dest_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent).map_err(|source| Error::Io {
        context: format!(
            "creating compilation database directory '{}'",
            parent.display()
        ),
        source,
    })?;

    let incoming = render_compile_entries(working_dir, jobs);

    let _lock = CompileDbLock::acquire(dest_path).ok_or_else(|| Error::Io {
        context: format!(
            "acquiring lock for compilation database '{}'",
            dest_path.display()
        ),
        source: io::Error::new(io::ErrorKind::TimedOut, "compile_commands lock timeout"),
    })?;

    let json = match fs::read_to_string(dest_path)
        .ok()
        .and_then(|existing| split_json_array_objects(&existing))
    {
        Some(existing) => merge_compile_entries(existing, incoming),
        None => format_compile_commands_array(&incoming),
    };
    let file_name = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("compile_commands.json");
    let pid = std::process::id();

    let mut tmp_path = None;
    for _ in 0..MAX_COMPILE_DB_TMP_ATTEMPTS {
        let seq = COMPILE_DB_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let rand_hex = random_hex_128(pid, seq);
        let candidate = parent.join(format!(".{file_name}.tmp.{pid}.{seq}.{rand_hex}"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.open(&candidate) {
            Ok(mut file) => {
                if let Err(source) = file.write_all(json.as_bytes()).and_then(|()| file.flush()) {
                    drop(file);
                    let _ = fs::remove_file(&candidate);
                    return Err(Error::Io {
                        context: format!(
                            "writing temporary compilation database '{}'",
                            candidate.display()
                        ),
                        source,
                    });
                }
                drop(file);
                tmp_path = Some(candidate);
                break;
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(Error::Io {
                    context: format!(
                        "creating temporary compilation database '{}'",
                        candidate.display()
                    ),
                    source,
                });
            }
        }
    }

    let tmp_path = tmp_path.ok_or_else(|| Error::Io {
        context: format!(
            "creating unique temporary compilation database under '{}' after {MAX_COMPILE_DB_TMP_ATTEMPTS} attempts",
            parent.display()
        ),
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "temporary compilation database path collision",
        ),
    })?;

    if let Err(source) = fs::rename(&tmp_path, dest_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(Error::Io {
            context: format!(
                "atomically moving compilation database to '{}'",
                dest_path.display()
            ),
            source,
        });
    }

    Ok(())
}

fn render_compile_entries(working_dir: &Path, jobs: &[CompileJob]) -> Vec<RenderedCompileEntry> {
    let dir_str = working_dir.display().to_string();
    let mut entries = Vec::with_capacity(jobs.len());
    for job in jobs {
        let file_path = if job.input.is_relative() {
            working_dir.join(&job.input)
        } else {
            job.input.clone()
        };
        let file_str = file_path.display().to_string();
        let output_str = job.output.display().to_string();

        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("    \"directory\": ");
        push_json_string(&mut out, &dir_str);
        out.push_str(",\n");
        out.push_str("    \"arguments\": [\n");

        let total_args = 1 + job.compile_args.len() + 4;
        let mut arg_idx = 0usize;
        let mut push_arg = |arg: &str| {
            out.push_str("      ");
            push_json_string(&mut out, arg);
            arg_idx += 1;
            if arg_idx < total_args {
                out.push(',');
            }
            out.push('\n');
        };

        let compiler_str = job.compiler.display().to_string();
        push_arg(&compiler_str);
        for flag in &job.compile_args {
            push_arg(flag);
        }
        push_arg("-c");
        push_arg(&file_str);
        push_arg("-o");
        push_arg(&output_str);

        out.push_str("    ],\n");
        out.push_str("    \"file\": ");
        push_json_string(&mut out, &file_str);
        out.push_str(",\n");
        out.push_str("    \"output\": ");
        push_json_string(&mut out, &output_str);
        out.push('\n');
        out.push_str("  }");

        entries.push(RenderedCompileEntry {
            key: Some((file_str, output_str)),
            json: out,
        });
    }
    entries
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
