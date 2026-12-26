use rustauto_targets::catalog::{check_repo_parity, generate_target_jsons};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, discover_repo_root, print_arg_error,
    print_help, print_version,
};
use std::env;
use std::path::PathBuf;
use std::process;

const TOOL_NAME: &str = "rustauto-targets";
const USAGE_LINE: &str = "rustauto-targets <generate|check> [--root <repo_root>]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subcommand {
    Generate,
    Check,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliOutcome {
    Help,
    Version,
    Run {
        command: Subcommand,
        root: Option<PathBuf>,
    },
}

fn help_text() -> &'static str {
    "\
Usage: rustauto-targets <generate|check> [--root <repo_root>]

Generate and verify RustAuto target specification JSON files against the
canonical catalog, rustc patch, and Safety Manual.

Subcommands:
  generate                  Regenerate targets/*.json from the canonical catalog
  check                     Verify parity across targets/*.json, rustc patch, and Safety Manual

Options:
  --root <repo_root>        Path to the RustAuto repository root (default: auto-discover from cwd)
  -h, --help                Print this help message and exit 0
  -V, --version             Print version information and exit 0

Exit codes:
  0  Command succeeded (or --help / --version displayed)
  1  Repository discovery, generation, or parity check error
  2  Invalid command-line arguments
"
}

fn parse_cli_args(args: &[String]) -> Result<CliOutcome, String> {
    let mut parser = ArgParser::new(args);
    let mut command: Option<Subcommand> = None;
    let mut root: Option<PathBuf> = None;

    while let Some(token) = parser.next_token() {
        match token {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliOutcome::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliOutcome::Version);
            }
            ArgToken::Flag {
                name: "--root",
                inline_value,
            } => {
                let val = parser.take_value("--root", inline_value, Some("<repo_root>"))?;
                root = Some(PathBuf::from(val));
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown argument '{name}'"));
            }
            ArgToken::Positional(pos) => {
                if command.is_some() {
                    return Err(format!("unexpected positional argument '{pos}'"));
                }
                command = Some(match pos {
                    "generate" => Subcommand::Generate,
                    "check" => Subcommand::Check,
                    other => {
                        return Err(format!(
                            "unknown subcommand '{other}' (expected 'generate' or 'check')"
                        ));
                    }
                });
            }
        }
    }

    let Some(command) = command else {
        return Err("missing subcommand (expected 'generate' or 'check')".to_string());
    };

    Ok(CliOutcome::Run { command, root })
}

fn resolve_repo_root(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(root) = explicit {
        return Ok(root);
    }
    let cwd =
        env::current_dir().map_err(|e| format!("failed to determine current directory: {e}"))?;
    discover_repo_root(&cwd)
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let (command, explicit_root) = match parse_cli_args(&raw_args) {
        Ok(CliOutcome::Help) => {
            print_help(help_text());
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Run { command, root }) => (command, root),
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    };

    let root = match resolve_repo_root(explicit_root) {
        Ok(path) => path,
        Err(msg) => {
            eprintln!("ERROR: {msg}");
            process::exit(EXIT_ERROR);
        }
    };

    match command {
        Subcommand::Generate => match generate_target_jsons(&root) {
            Ok(paths) => {
                for p in paths {
                    println!("[rustauto-targets] Generated {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("ERROR: {e}");
                process::exit(EXIT_ERROR);
            }
        },
        Subcommand::Check => match check_repo_parity(&root) {
            Ok(()) => {
                println!(
                    "[rustauto-targets] Parity check passed (targets/*.json, patches/rust-1.100-rustauto.patch, qualification/SAFETY_MANUAL.md)."
                );
            }
            Err(errors) => {
                eprintln!(
                    "ERROR: target catalog parity check failed with {} error(s):",
                    errors.len()
                );
                for err in errors {
                    eprintln!("  - {err}");
                }
                process::exit(EXIT_ERROR);
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn help_and_version_work_before_subcommand() {
        assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliOutcome::Help));
        assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliOutcome::Help));
        assert_eq!(
            parse_cli_args(&svec(&["check", "--help"])),
            Ok(CliOutcome::Help)
        );
        assert_eq!(parse_cli_args(&svec(&["-V"])), Ok(CliOutcome::Version));
        assert_eq!(
            parse_cli_args(&svec(&["--version"])),
            Ok(CliOutcome::Version)
        );
    }

    #[test]
    fn parses_root_space_and_equals_syntax() {
        assert_eq!(
            parse_cli_args(&svec(&["check", "--root", "/tmp/repo"])),
            Ok(CliOutcome::Run {
                command: Subcommand::Check,
                root: Some(PathBuf::from("/tmp/repo")),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["generate", "--root=/tmp/repo"])),
            Ok(CliOutcome::Run {
                command: Subcommand::Generate,
                root: Some(PathBuf::from("/tmp/repo")),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["--root=/tmp/repo", "check"])),
            Ok(CliOutcome::Run {
                command: Subcommand::Check,
                root: Some(PathBuf::from("/tmp/repo")),
            })
        );
    }

    #[test]
    fn rejects_invalid_invocations() {
        assert!(
            parse_cli_args(&svec(&[]))
                .unwrap_err()
                .contains("missing subcommand")
        );
        assert!(
            parse_cli_args(&svec(&["bogus"]))
                .unwrap_err()
                .contains("unknown subcommand 'bogus'")
        );
        assert!(
            parse_cli_args(&svec(&["check", "--root"]))
                .unwrap_err()
                .contains("missing value for --root")
        );
        assert!(
            parse_cli_args(&svec(&["check", "--bogus"]))
                .unwrap_err()
                .contains("unknown argument '--bogus'")
        );
        assert!(
            parse_cli_args(&svec(&["--help=1"]))
                .unwrap_err()
                .contains("does not take a value")
        );
    }
}
