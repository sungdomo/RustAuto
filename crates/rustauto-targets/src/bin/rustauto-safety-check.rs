use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use rustauto_targets::{
    CompilerKind, SafetyCheckConfig, ValidationOutcome, check_specs_against_patch,
    validate_clang_args_detailed, validate_rustc_args_detailed,
    write_audit_manifest_to_dir_with_cache, write_audit_manifest_with_cache,
};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const TOOL_NAME: &str = "rustauto-safety-check";
const USAGE_LINE: &str = "rustauto-safety-check --check-specs [--targets-dir <dir>] [--patch <path>] | rustauto-safety-check <rustc|clang|clang++> <compiler-args...>";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    CheckSpecs {
        targets_dir: PathBuf,
        patch_path: PathBuf,
    },
    Wrapper {
        rustc: String,
        rustc_args: Vec<String>,
    },
}

fn help_text() -> &'static str {
    "\
Usage:
  rustauto-safety-check --check-specs [--targets-dir <dir>] [--patch <path>]
  RUSTC_WRAPPER=rustauto-safety-check cargo build --target <target> ...
  rustauto-safety-check <rustc|clang|clang++> <compiler-args...>

Options:
  --check-specs             Verify targets/*.json specs against the rustc patch
  --targets-dir <dir>       Target spec directory for --check-specs (default: targets)
  --patch <path>            rustc patch file for --check-specs (default: patches/rust-1.101-rustauto.patch)
  -h, --help                Print this help message and exit 0
  -V, --version             Print version information and exit 0

Environment variables (RUSTC_WRAPPER / CMAKE_*_COMPILER_LAUNCHER mode):
  RUSTAUTO_SAFETY_PROFILE=auto|debug|integration|release
  RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1
  RUSTAUTO_ACK_HOST_ONLY_TARGET=1
  RUSTAUTO_AUDIT_MANIFEST=/path/to/audit-manifest.json
  RUSTAUTO_AUDIT_MANIFEST_DIR=/path/to/audit-manifest-dir
  RUSTAUTO_AUDIT_CACHE=0|1 (default: 1)
"
}

fn parse_check_specs_args(args: &[String]) -> Result<CliAction, String> {
    let mut targets_dir = PathBuf::from("targets");
    let mut patch_path = PathBuf::from("patches/rust-1.101-rustauto.patch");
    let mut parser = ArgParser::new(args);

    while let Some(token) = parser.next_token() {
        match token {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Version);
            }
            ArgToken::Flag {
                name: "--targets-dir",
                inline_value,
            } => {
                let val = parser.take_value("--targets-dir", inline_value, Some("<dir>"))?;
                targets_dir = PathBuf::from(val);
            }
            ArgToken::Flag {
                name: "--patch",
                inline_value,
            } => {
                let val = parser.take_value("--patch", inline_value, Some("<path>"))?;
                patch_path = PathBuf::from(val);
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option for --check-specs: '{name}'"));
            }
            ArgToken::Positional(pos) => {
                return Err(format!(
                    "unexpected positional argument for --check-specs: '{pos}'"
                ));
            }
        }
    }

    Ok(CliAction::CheckSpecs {
        targets_dir,
        patch_path,
    })
}

fn parse_cli_args(args: &[String]) -> Result<CliAction, String> {
    let Some(first) = args.first() else {
        return Err("missing mode (--check-specs) or <rustc> command".to_string());
    };

    // Preserve RUSTC_WRAPPER pass-through: any non-option first argument is a rustc
    // executable path, and all following arguments are forwarded untouched.
    if !first.starts_with('-') {
        return Ok(CliAction::Wrapper {
            rustc: first.clone(),
            rustc_args: args[1..].to_vec(),
        });
    }

    let (name, inline_value) = if first.starts_with("--") {
        match first.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (first.as_str(), None),
        }
    } else {
        (first.as_str(), None)
    };

    if ArgParser::is_help_flag(name) {
        ArgParser::reject_value(name, inline_value)?;
        if let Some(extra) = args.get(1) {
            return Err(format!("unexpected argument '{extra}' after '{name}'"));
        }
        return Ok(CliAction::Help);
    }

    if ArgParser::is_version_flag(name) {
        ArgParser::reject_value(name, inline_value)?;
        if let Some(extra) = args.get(1) {
            return Err(format!("unexpected argument '{extra}' after '{name}'"));
        }
        return Ok(CliAction::Version);
    }

    if name == "--check-specs" {
        ArgParser::reject_value(name, inline_value)?;
        return parse_check_specs_args(&args[1..]);
    }

    Err(format!("unknown option '{name}'"))
}

fn run_check_specs(targets_dir: &Path, patch_path: &Path) -> ExitCode {
    match check_specs_against_patch(targets_dir, patch_path) {
        Ok(checked) => {
            println!(
                "rustauto-safety-check: verified {} target spec(s) against {}: {}",
                checked.len(),
                patch_path.display(),
                checked.join(", ")
            );
            ExitCode::from(EXIT_OK as u8)
        }
        Err(errors) => {
            for err in errors {
                eprintln!("rustauto-safety-check: error: {err}");
            }
            ExitCode::from(EXIT_ERROR as u8)
        }
    }
}

fn run_wrapper(rustc: &str, rustc_args: &[String]) -> ExitCode {
    let config = match SafetyCheckConfig::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("rustauto-safety-check: configuration error: {err}");
            return ExitCode::from(EXIT_ERROR as u8);
        }
    };

    let compiler_kind = CompilerKind::detect(rustc);
    let report = match compiler_kind {
        CompilerKind::Rustc => validate_rustc_args_detailed(rustc_args, &config),
        CompilerKind::ClangC | CompilerKind::ClangCxx => {
            validate_clang_args_detailed(compiler_kind, rustc_args, &config)
        }
    };

    for warning in &report.warnings {
        eprintln!("rustauto-safety-check: warning: {warning}");
    }

    if report.outcome != ValidationOutcome::Bypassed {
        let audit_res = if let Some(manifest_dir) = &config.audit_manifest_dir {
            write_audit_manifest_to_dir_with_cache(manifest_dir, rustc, &report, config.audit_cache)
                .map(|_| ())
        } else if let Some(manifest_path) = &config.audit_manifest {
            write_audit_manifest_with_cache(manifest_path, rustc, &report, config.audit_cache)
        } else {
            Ok(())
        };
        if let Err(err) = audit_res {
            eprintln!("rustauto-safety-check: audit manifest error: {err}");
            return ExitCode::from(EXIT_ERROR as u8);
        }
    }

    if !report.errors.is_empty() {
        eprintln!("rustauto-safety-check: ISO 26262-8 safety flag validation failed:");
        for err in &report.errors {
            eprintln!("  - {err}");
        }
        return ExitCode::from(EXIT_ERROR as u8);
    }

    match Command::new(rustc).args(rustc_args).status() {
        Ok(status) => match status.code() {
            Some(code) => ExitCode::from(code.clamp(0, 255) as u8),
            None => ExitCode::from(EXIT_ERROR as u8),
        },
        Err(err) => {
            eprintln!("rustauto-safety-check: failed to invoke '{rustc}': {err}");
            ExitCode::from(EXIT_ERROR as u8)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(CliAction::Help) => {
            print_help(help_text());
            ExitCode::from(EXIT_OK as u8)
        }
        Ok(CliAction::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            ExitCode::from(EXIT_OK as u8)
        }
        Ok(CliAction::CheckSpecs {
            targets_dir,
            patch_path,
        }) => run_check_specs(&targets_dir, &patch_path),
        Ok(CliAction::Wrapper { rustc, rustc_args }) => run_wrapper(&rustc, &rustc_args),
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            ExitCode::from(EXIT_USAGE as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn top_level_help_and_version_reject_trailing_args() {
        assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliAction::Help));
        assert_eq!(parse_cli_args(&svec(&["-V"])), Ok(CliAction::Version));
        assert_eq!(
            parse_cli_args(&svec(&["--version"])),
            Ok(CliAction::Version)
        );
        assert!(
            parse_cli_args(&svec(&["--help", "extra"]))
                .unwrap_err()
                .contains("unexpected argument 'extra'")
        );
        assert!(
            parse_cli_args(&svec(&["--version", "extra"]))
                .unwrap_err()
                .contains("unexpected argument 'extra'")
        );
    }

    #[test]
    fn check_specs_supports_help_and_equals_flags() {
        assert_eq!(
            parse_cli_args(&svec(&["--check-specs", "--help"])),
            Ok(CliAction::Help)
        );
        assert_eq!(
            parse_cli_args(&svec(&["--check-specs", "-h"])),
            Ok(CliAction::Help)
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "--check-specs",
                "--targets-dir=custom/targets",
                "--patch=custom.patch",
            ])),
            Ok(CliAction::CheckSpecs {
                targets_dir: PathBuf::from("custom/targets"),
                patch_path: PathBuf::from("custom.patch"),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "--check-specs",
                "--targets-dir",
                "t",
                "--patch",
                "p",
            ])),
            Ok(CliAction::CheckSpecs {
                targets_dir: PathBuf::from("t"),
                patch_path: PathBuf::from("p"),
            })
        );
    }

    #[test]
    fn wrapper_mode_preserves_rustc_flags_untouched() {
        assert_eq!(
            parse_cli_args(&svec(&["/usr/bin/rustc", "--version"])),
            Ok(CliAction::Wrapper {
                rustc: "/usr/bin/rustc".to_string(),
                rustc_args: svec(&["--version"]),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["rustc", "--help", "--print=cfg"])),
            Ok(CliAction::Wrapper {
                rustc: "rustc".to_string(),
                rustc_args: svec(&["--help", "--print=cfg"]),
            })
        );
    }
}
