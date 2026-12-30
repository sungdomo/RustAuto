use std::fmt;
use std::fs;
use std::path::Path;

use crate::Error;

/// Resolved Clang/LLVM compilation settings for a RustAuto Rust target triple or target JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetConfig {
    pub rust_target: String,
    pub clang_triple: String,
    pub cpu: String,
    pub extra_flags: Vec<String>,
    pub multilib_subdir: Option<String>,
}

struct BuiltinTargetEntry {
    rust_target: &'static str,
    clang_triple: &'static str,
    cpu: &'static str,
    extra_flags: &'static [&'static str],
    multilib_subdir: &'static str,
}

const BUILTIN_TARGETS: &[BuiltinTargetEntry] = &[
    // 6 shipped #![no_std] target JSONs in targets/
    BuiltinTargetEntry {
        rust_target: "tricore-tc162-unknown-none-eabi",
        clang_triple: "tricore-unknown-none-eabi",
        cpu: "tc37x",
        extra_flags: &[],
        multilib_subdir: "tricore/tc162",
    },
    BuiltinTargetEntry {
        rust_target: "tricore-tc18-unknown-none-eabi",
        clang_triple: "tricore-unknown-none-eabi",
        cpu: "tc49x",
        extra_flags: &[],
        multilib_subdir: "tricore/tc18",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g3m-unknown-none-eabi",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g3m",
        extra_flags: &[],
        multilib_subdir: "rh850/g3m",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g4mh-unknown-none-eabi",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g4mh",
        extra_flags: &[],
        multilib_subdir: "rh850/g4mh",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g3m-unknown-none-ccrh",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g3m",
        extra_flags: &["-mabi=ccrh"],
        multilib_subdir: "rh850/g3m",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g4mh-unknown-none-ccrh",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g4mh",
        extra_flags: &["-mabi=ccrh"],
        multilib_subdir: "rh850/g4mh",
    },
    // 4 companion std + panic=unwind targets
    BuiltinTargetEntry {
        rust_target: "tricore-tc162-unknown-rustauto-eabi",
        clang_triple: "tricore-unknown-none-eabi",
        cpu: "tc37x",
        extra_flags: &[],
        multilib_subdir: "tricore/tc162",
    },
    BuiltinTargetEntry {
        rust_target: "tricore-tc18-unknown-rustauto-eabi",
        clang_triple: "tricore-unknown-none-eabi",
        cpu: "tc49x",
        extra_flags: &[],
        multilib_subdir: "tricore/tc18",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g3m-unknown-rustauto-eabi",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g3m",
        extra_flags: &[],
        multilib_subdir: "rh850/g3m",
    },
    BuiltinTargetEntry {
        rust_target: "rh850-g4mh-unknown-rustauto-eabi",
        clang_triple: "rh850-unknown-none-eabi",
        cpu: "rh850g4mh",
        extra_flags: &[],
        multilib_subdir: "rh850/g4mh",
    },
];

const ALLOWED_TRICORE_CPUS: &[&str] = &["tc27x", "tc37x", "tc39x", "tc49x", "tc4dx"];
const ALLOWED_RH850_CPUS: &[&str] = &["rh850g3m", "rh850g3kh", "rh850g4mh", "rh850g4mh-fxu"];

impl TargetConfig {
    /// Override the target CPU (e.g. `"tc4dx"` or `"rh850g4mh-fxu"`), validating it
    /// against the architecture's allowed CPU list and recomputing `multilib_subdir`.
    pub fn with_cpu(mut self, cpu: &str) -> Result<Self, Error> {
        let trimmed = cpu.trim();
        let allowed = allowed_cpus_for_triple(&self.clang_triple).ok_or_else(|| {
            Error::InvalidConfig(format!(
                "cannot override CPU to '{cpu}' for target '{}' (clang triple '{}' has no known CPU list)",
                self.rust_target, self.clang_triple
            ))
        })?;
        if !allowed.contains(&trimmed) {
            return Err(Error::InvalidConfig(format!(
                "unsupported CPU '{cpu}' for target '{}' (clang triple '{}'). Supported CPUs: {}",
                self.rust_target,
                self.clang_triple,
                allowed.join(", ")
            )));
        }
        self.cpu = trimmed.to_string();
        self.multilib_subdir = infer_multilib_subdir(&self.clang_triple, &self.cpu);
        Ok(self)
    }

    /// Resolve Clang target triple, CPU, and ABI flags from a Rust target triple
    /// or a path to a RustAuto target JSON file.
    pub fn from_target(target: &str) -> Result<Self, Error> {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            return Err(Error::UnsupportedTarget {
                target: target.to_string(),
                supported: supported_targets_summary(),
            });
        }

        let normalized = normalize_target_name(trimmed);
        if let Some(entry) = BUILTIN_TARGETS
            .iter()
            .find(|entry| entry.rust_target == normalized)
        {
            return Ok(Self {
                rust_target: entry.rust_target.to_string(),
                clang_triple: entry.clang_triple.to_string(),
                cpu: entry.cpu.to_string(),
                extra_flags: entry.extra_flags.iter().map(|s| (*s).to_string()).collect(),
                multilib_subdir: Some(entry.multilib_subdir.to_string()),
            });
        }

        let as_path = Path::new(trimmed);
        if as_path.extension().and_then(|s| s.to_str()) == Some("json") && as_path.is_file() {
            return Self::from_json_file(as_path);
        }

        Err(Error::UnsupportedTarget {
            target: target.to_string(),
            supported: supported_targets_summary(),
        })
    }

    /// Resolve a `TargetConfig` directly from a target specification JSON file on disk.
    pub fn from_json_file(path: &Path) -> Result<Self, Error> {
        let raw = fs::read_to_string(path).map_err(|source| Error::Io {
            context: format!("reading target spec JSON '{}'", path.display()),
            source,
        })?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom-target");
        Self::from_json_str(name, &raw)
    }

    /// Parse a target specification JSON string into a `TargetConfig`.
    pub fn from_json_str(rust_target: &str, json: &str) -> Result<Self, Error> {
        let llvm_target =
            extract_json_string(json, "llvm-target").ok_or_else(|| Error::InvalidTargetSpec {
                target: rust_target.to_string(),
                message: "missing required string field 'llvm-target'".to_string(),
            })?;
        let cpu = extract_json_string(json, "cpu").ok_or_else(|| Error::InvalidTargetSpec {
            target: rust_target.to_string(),
            message: "missing required string field 'cpu'".to_string(),
        })?;
        let abi =
            extract_json_string(json, "llvm-abiname").or_else(|| extract_json_string(json, "abi"));

        let is_ccrh = abi.as_deref() == Some("ccrh") || llvm_target.ends_with("-ccrh");
        let clang_triple = if is_ccrh && llvm_target.starts_with("rh850-") {
            "rh850-unknown-none-eabi".to_string()
        } else {
            llvm_target
        };

        let mut extra_flags = Vec::new();
        if is_ccrh {
            extra_flags.push("-mabi=ccrh".to_string());
        }

        let multilib_subdir = infer_multilib_subdir(&clang_triple, &cpu);

        Ok(Self {
            rust_target: rust_target.to_string(),
            clang_triple,
            cpu,
            extra_flags,
            multilib_subdir,
        })
    }

    /// Return the base Clang flags (`--target=...`, `-mcpu=...`, and any ABI flags such as `-mabi=ccrh`).
    pub fn base_clang_args(&self) -> Vec<String> {
        let mut args = Vec::with_capacity(2 + self.extra_flags.len());
        args.push(format!("--target={}", self.clang_triple));
        args.push(format!("-mcpu={}", self.cpu));
        args.extend(self.extra_flags.iter().cloned());
        args
    }

    /// Return all canonical built-in RustAuto target triples supported by `rustauto-cc`.
    pub fn supported_targets() -> Vec<&'static str> {
        BUILTIN_TARGETS.iter().map(|t| t.rust_target).collect()
    }
}

impl fmt::Display for TargetConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} (clang={}, mcpu={})",
            self.rust_target, self.clang_triple, self.cpu
        )
    }
}

fn normalize_target_name(raw: &str) -> &str {
    let file_name = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(raw);
    file_name.strip_suffix(".json").unwrap_or(file_name)
}

fn supported_targets_summary() -> String {
    BUILTIN_TARGETS
        .iter()
        .map(|entry| entry.rust_target)
        .collect::<Vec<_>>()
        .join(", ")
}

fn allowed_cpus_for_triple(clang_triple: &str) -> Option<&'static [&'static str]> {
    if clang_triple.starts_with("tricore-") {
        Some(ALLOWED_TRICORE_CPUS)
    } else if clang_triple.starts_with("rh850-") {
        Some(ALLOWED_RH850_CPUS)
    } else {
        None
    }
}

fn infer_multilib_subdir(clang_triple: &str, cpu: &str) -> Option<String> {
    if clang_triple.starts_with("tricore-") {
        match cpu {
            "tc27x" | "tc37x" | "tc39x" => Some("tricore/tc162".to_string()),
            "tc49x" | "tc4dx" => Some("tricore/tc18".to_string()),
            _ => None,
        }
    } else if clang_triple.starts_with("rh850-") {
        match cpu {
            "rh850g3m" | "rh850g3kh" => Some("rh850/g3m".to_string()),
            "rh850g4mh" => Some("rh850/g4mh".to_string()),
            "rh850g4mh-fxu" => Some("rh850/g4mh-fxu".to_string()),
            _ => None,
        }
    } else {
        None
    }
}

/// Minimal zero-dependency extractor for top-level `"key": "value"` fields in target JSON files.
/// Tracks brace/bracket nesting depth and skips string literals so nested objects and quoted
/// substrings inside values cannot shadow top-level keys.
fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let bytes = json.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut expect_key = false;

    let parse_str = |start: usize| -> Option<(String, usize)> {
        if bytes.get(start).copied() != Some(b'"') {
            return None;
        }
        let mut idx = start + 1;
        let mut out = String::new();
        while idx < bytes.len() {
            let b = bytes[idx];
            if b == b'\\' {
                idx += 1;
                let esc = *bytes.get(idx)?;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'u' => {
                        let hex = json.get(idx + 1..idx + 5)?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                        idx += 4;
                    }
                    other => out.push(other as char),
                }
                idx += 1;
            } else if b == b'"' {
                return Some((out, idx + 1));
            } else {
                let ch = json[idx..].chars().next()?;
                out.push(ch);
                idx += ch.len_utf8();
            }
        }
        None
    };

    let skip_ws = |mut idx: usize| -> usize {
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        idx
    };

    while i < bytes.len() {
        i = skip_ws(i);
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'{' => {
                depth += 1;
                expect_key = depth == 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                expect_key = false;
                i += 1;
            }
            b'[' => {
                depth += 1;
                expect_key = false;
                i += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                expect_key = false;
                i += 1;
            }
            b',' => {
                if depth == 1 {
                    expect_key = true;
                }
                i += 1;
            }
            b'"' => {
                let (s, next) = parse_str(i)?;
                i = next;
                if depth == 1 && expect_key {
                    expect_key = false;
                    let after_ws = skip_ws(i);
                    if bytes.get(after_ws).copied() == Some(b':') {
                        let val_start = skip_ws(after_ws + 1);
                        if s == key && bytes.get(val_start).copied() == Some(b'"') {
                            let (val, _) = parse_str(val_start)?;
                            return Some(val);
                        }
                        i = after_ws + 1;
                    }
                }
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}
