use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Error;
use crate::toolchain::Toolchain;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceLang {
    C,
    Cpp,
}

#[derive(Debug, Clone)]
struct SourceInput {
    path: PathBuf,
    lang: SourceLang,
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
    opt_level: String,
    debug: bool,
    warnings_into_errors: bool,
    thin_lto: bool,
    out_dir: Option<PathBuf>,
    emit_cargo_directives: bool,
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
            opt_level: "2".to_string(),
            debug: true,
            warnings_into_errors: true,
            thin_lto: false,
            out_dir: None,
            emit_cargo_directives: true,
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

    /// Override optimization level (default: `"2"` -> `-O2`).
    pub fn opt_level(&mut self, level: impl Into<String>) -> &mut Self {
        self.opt_level = level.into();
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

    /// Return the resolved compiler flags for a C or C++ source file (excluding `-c <src> -o <obj>`).
    pub fn compile_args_for(&self, is_cpp: bool) -> Vec<String> {
        let mut args = self.toolchain.target().base_clang_args();
        args.push("-ffreestanding".to_string());
        args.push(format!("-O{}", self.opt_level));
        if self.debug {
            args.push("-g".to_string());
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
        args
    }

    /// Compile all registered C/C++ sources, archive them into `lib<lib_name>.a` with
    /// `llvm-ar rcsD`, and emit Cargo rerun and link directives.
    pub fn compile(&self, lib_name: &str) -> Result<PathBuf, Error> {
        if self.sources.is_empty() {
            return Err(Error::InvalidConfig(
                "rustauto_cc::Build::compile called with no C or C++ source files".to_string(),
            ));
        }
        if lib_name.trim().is_empty() {
            return Err(Error::InvalidConfig(
                "library name passed to compile() must not be empty".to_string(),
            ));
        }

        let out_dir = match &self.out_dir {
            Some(dir) => dir.clone(),
            None => {
                PathBuf::from(env::var("OUT_DIR").map_err(|_| Error::MissingEnvVar("OUT_DIR"))?)
            }
        };
        fs::create_dir_all(&out_dir).map_err(|source| Error::Io {
            context: format!("creating output directory '{}'", out_dir.display()),
            source,
        })?;

        if self.emit_cargo_directives {
            println!("cargo:rerun-if-env-changed=RUSTAUTO_TOOLCHAIN_DIR");
            println!("cargo:rerun-if-env-changed=RUSTC");
            for src in &self.sources {
                println!("cargo:rerun-if-changed={}", src.path.display());
            }
            for hdr in &self.headers {
                println!("cargo:rerun-if-changed={}", hdr.display());
            }
        }

        let mut objects = Vec::with_capacity(self.sources.len());
        for (idx, src) in self.sources.iter().enumerate() {
            let stem = src
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("obj");
            let obj_path = out_dir.join(format!("{idx:02}_{stem}.o"));
            let (compiler, is_cpp) = match src.lang {
                SourceLang::C => ("clang", false),
                SourceLang::Cpp => ("clang++", true),
            };
            let args = self.compile_args_for(is_cpp);
            run_tool(
                &self.toolchain.tool(compiler),
                &args,
                &[
                    "-c".to_string(),
                    src.path.display().to_string(),
                    "-o".to_string(),
                    obj_path.display().to_string(),
                ],
            )?;
            objects.push(obj_path);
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
            println!("cargo:rustc-link-search=native={}", out_dir.display());
            println!("cargo:rustc-link-lib=static={lib_name}");
        }

        Ok(archive_path)
    }
}

fn run_tool(program: &Path, args: &[String], tail: &[String]) -> Result<(), Error> {
    let status = Command::new(program)
        .args(args)
        .args(tail)
        .status()
        .map_err(|source| Error::CommandSpawn {
            program: program.to_path_buf(),
            source,
        })?;

    if !status.success() {
        return Err(Error::CommandFailed {
            program: program.to_path_buf(),
            status_code: status.code(),
        });
    }

    Ok(())
}
