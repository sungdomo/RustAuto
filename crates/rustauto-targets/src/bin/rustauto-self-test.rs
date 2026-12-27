use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use rustauto_targets::self_test::{
    EXIT_BINARY_FAILURE, EXIT_CLANG_RUNTIME_FAILURE, EXIT_COMPILE_LINK_FAILURE,
    EXIT_MANIFEST_FAILURE, EXIT_RUSTUP_FAILURE, EXIT_SYSROOT_FAILURE, SelfTestOptions,
    resolve_default_prefix, run_self_test,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const TOOL_NAME: &str = "rustauto-self-test";
const USAGE_LINE: &str = "rustauto-self-test [--toolchain-dir <dir> | --prefix <dir>] [--manifest <path>] [--rustup-toolchain <name>] [--skip-compile-check] [--json]";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    Run {
        prefix: Option<PathBuf>,
        manifest_override: Option<PathBuf>,
        rustup_toolchain: Option<String>,
        skip_compile_check: bool,
        json: bool,
    },
}

fn help_text() -> String {
    format!(
        "\
Usage:
  {USAGE_LINE}

Verify an installed RustAuto toolchain prefix (binaries, IDE assets, target
sysroot .rlib libraries, rust-src, Clang multilib runtimes, MANIFEST.sha256
checksums, SPDX 2.3 SBOM.spdx.json, optional rustup links, and embedded
compile-link smoke checks) with zero source-tree dependencies.

Options:
  --toolchain-dir <dir>       Toolchain prefix to verify (alias: --prefix; default: env/exe/home/repo discovery)
  --prefix <dir>              Alias for --toolchain-dir
  --manifest <path>           Override MANIFEST.sha256 path to verify
  --rustup-toolchain <name>   Require a specific rustup toolchain link pointing to <prefix>
  --skip-compile-check        Skip host compile-link smoke checks (marks compile-link as skipped)
  --json                      Emit deterministic JSON report to stdout
  -h, --help                  Print this help message and exit 0
  -V, --version               Print version information and exit 0

Exit codes:
  0   All checks passed (warnings may still be emitted)
  1   Toolchain prefix could not be discovered
  2   Invalid command-line arguments
  {EXIT_BINARY_FAILURE}  Missing or non-executable required toolchain binary
  {EXIT_SYSROOT_FAILURE}  Missing target sysroot .rlib library or rust-src file
  {EXIT_CLANG_RUNTIME_FAILURE}  Missing Clang multilib runtime, linker script, or multilib.yaml
  {EXIT_MANIFEST_FAILURE}  MANIFEST.sha256 checksum or SBOM.spdx.json verification failure
  {EXIT_RUSTUP_FAILURE}  Requested --rustup-toolchain link verification failure
  {EXIT_COMPILE_LINK_FAILURE}  Host compile-link smoke check failure (rustc, clang, clang++, or lld)
"
    )
}

fn parse_cli_args(args: &[String]) -> Result<CliAction, String> {
    let mut prefix = None;
    let mut manifest_override = None;
    let mut rustup_toolchain = None;
    let mut skip_compile_check = false;
    let mut json = false;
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
            ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                prefix = Some(parser.take_toolchain_dir(name, inline_value)?);
            }
            ArgToken::Flag {
                name: "--manifest",
                inline_value,
            } => {
                let val = parser.take_value("--manifest", inline_value, Some("<path>"))?;
                manifest_override = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--rustup-toolchain",
                inline_value,
            } => {
                let val = parser.take_value("--rustup-toolchain", inline_value, Some("<name>"))?;
                rustup_toolchain = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--skip-compile-check",
                inline_value,
            } => {
                ArgParser::reject_value("--skip-compile-check", inline_value)?;
                skip_compile_check = true;
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                json = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}'"));
            }
            ArgToken::Positional(pos) => {
                return Err(format!("unexpected positional argument '{pos}'"));
            }
        }
    }

    Ok(CliAction::Run {
        prefix,
        manifest_override,
        rustup_toolchain,
        skip_compile_check,
        json,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(CliAction::Help) => {
            print_help(&help_text());
            ExitCode::from(EXIT_OK as u8)
        }
        Ok(CliAction::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            ExitCode::from(EXIT_OK as u8)
        }
        Ok(CliAction::Run {
            prefix,
            manifest_override,
            rustup_toolchain,
            skip_compile_check,
            json,
        }) => {
            let current_exe = env::current_exe().ok();
            let resolved_prefix =
                match resolve_default_prefix(prefix.as_deref(), current_exe.as_deref()) {
                    Ok(p) => p,
                    Err(err) => {
                        eprintln!("{TOOL_NAME}: error: {err}");
                        return ExitCode::from(EXIT_ERROR as u8);
                    }
                };

            let report = run_self_test(&SelfTestOptions {
                prefix: resolved_prefix,
                manifest_override,
                rustup_toolchain,
                skip_compile_check,
            });

            if json {
                print!("{}", report.to_json_value().to_json_pretty());
            } else {
                print!("{}", report.format_human());
            }

            ExitCode::from(report.exit_code.clamp(0, 255) as u8)
        }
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
    fn parses_cli_flags_and_equals_forms() {
        assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliAction::Help));
        assert_eq!(
            parse_cli_args(&svec(&["--version"])),
            Ok(CliAction::Version)
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "--prefix=/opt/rustauto",
                "--manifest",
                "/opt/rustauto/MANIFEST.sha256",
                "--rustup-toolchain=rustauto",
                "--skip-compile-check",
                "--json",
            ])),
            Ok(CliAction::Run {
                prefix: Some(PathBuf::from("/opt/rustauto")),
                manifest_override: Some(PathBuf::from("/opt/rustauto/MANIFEST.sha256")),
                rustup_toolchain: Some("rustauto".to_string()),
                skip_compile_check: true,
                json: true,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["--prefix", "/opt/rustauto"])),
            Ok(CliAction::Run {
                prefix: Some(PathBuf::from("/opt/rustauto")),
                manifest_override: None,
                rustup_toolchain: None,
                skip_compile_check: false,
                json: false,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["--toolchain-dir", "/opt/rustauto"])),
            Ok(CliAction::Run {
                prefix: Some(PathBuf::from("/opt/rustauto")),
                manifest_override: None,
                rustup_toolchain: None,
                skip_compile_check: false,
                json: false,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["--toolchain-dir=/opt/rustauto"])),
            Ok(CliAction::Run {
                prefix: Some(PathBuf::from("/opt/rustauto")),
                manifest_override: None,
                rustup_toolchain: None,
                skip_compile_check: false,
                json: false,
            })
        );
        assert!(parse_cli_args(&svec(&["--skip-compile-check=true"])).is_err());
        assert!(parse_cli_args(&svec(&["--unknown"])).is_err());
        assert!(parse_cli_args(&svec(&["extra"])).is_err());
    }

    #[test]
    fn help_text_documents_skip_compile_check_and_exit_code_15() {
        let help = help_text();
        assert!(help.contains("--skip-compile-check"));
        assert!(help.contains(&format!("{EXIT_COMPILE_LINK_FAILURE}")));
        assert!(help.contains("SBOM.spdx.json"));
    }
}
