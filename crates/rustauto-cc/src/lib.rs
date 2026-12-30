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
pub mod depfile;
pub mod target;
pub mod toolchain;

use std::fmt;
use std::io;
use std::path::PathBuf;

pub use bindgen::Bindgen;
pub use build::{Build, CoverageMode, ENV_COV_MODE, ENV_EXPORT_COMPILE_COMMANDS};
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
mod tests;
