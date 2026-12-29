use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use rustauto_targets::up::{
    InstallOptions, RustAutoHome, cmd_activate, cmd_archive, cmd_install, cmd_list, cmd_rollback,
    cmd_run, cmd_uninstall, cmd_verify, resolve_tool_path,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const TOOL_NAME: &str = "rustauto-up";
const USAGE_LINE: &str = "rustauto-up [--home <dir>] <command> [options]";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    List {
        home: Option<PathBuf>,
    },
    Activate {
        home: Option<PathBuf>,
        version: String,
        link_name: Option<String>,
    },
    Rollback {
        home: Option<PathBuf>,
    },
    Verify {
        home: Option<PathBuf>,
        version: Option<String>,
        prefix: Option<PathBuf>,
    },
    Uninstall {
        home: Option<PathBuf>,
        version: String,
    },
    Which {
        home: Option<PathBuf>,
        toolchain: Option<String>,
        tool: String,
    },
    Run {
        home: Option<PathBuf>,
        toolchain: Option<String>,
        tool: String,
        args: Vec<String>,
    },
    Install {
        home: Option<PathBuf>,
        source: PathBuf,
        version: Option<String>,
        prefix: Option<PathBuf>,
        link_name: Option<String>,
    },
    Archive {
        home: Option<PathBuf>,
        version: Option<String>,
        output: PathBuf,
    },
}

fn help_text() -> String {
    format!(
        "\
Usage:
  {USAGE_LINE}

Offline RustAuto toolchain lifecycle manager, project manifest dispatcher, and
air-gapped bundle archiver operating on ${{RUSTAUTO_HOME:-~/.local/rustauto}}.

Global Options:
  --home <dir>            Override RUSTAUTO_HOME (default: $RUSTAUTO_HOME or ~/.local/rustauto)
  -h, --help              Print this help message and exit 0
  -V, --version           Print version information and exit 0

Commands:
  list
      List installed RustAuto versions and mark the active release.

  activate <version> [--link [name]]
      Atomically switch the active 'current' symlink to <version>, record the
      previous version, and update rustup links.

  rollback
      Atomically restore the previously active RustAuto version.

  verify [version | --prefix <dir> | --toolchain-dir <dir>]
      Verify installed files against MANIFEST.sha256 using pure-Rust SHA-256.

  uninstall <version>
      Remove <version> and unlink its rustup entry while keeping rustauto-up
      available at ${{RUSTAUTO_HOME}}/bin/rustauto-up.

  which [--toolchain <ver>] <tool>
      Resolve the path to <tool> using --toolchain, ancestor rustauto.toml,
      ancestor rust-toolchain.toml (channel = \"rustauto-<ver>\"), or 'current'.

  run [--toolchain <ver>] <tool> [args...]
      Execute <tool> from the resolved toolchain with <toolchain>/bin prepended
      to PATH and RUSTAUTO_TOOLCHAIN_DIR set.

  install <archive-or-dir> [--version <ver>] [--prefix <dir>] [--link [name]]
      Verify MANIFEST.sha256 and atomically install an offline release tarball
      or extracted directory.

  archive [version] --output <path>
      Verify an installed toolchain and export a deterministic offline .tar.gz
      bundle preserving BUILD_METADATA.txt and SBOM.spdx.json.
"
    )
}

fn parse_cli_args(args: &[String]) -> Result<CliAction, String> {
    if args.is_empty() {
        return Ok(CliAction::Help);
    }

    let mut home: Option<PathBuf> = None;
    let mut idx = 0usize;

    // Parse global flags before the subcommand.
    while idx < args.len() {
        let arg = args[idx].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(CliAction::Help);
        }
        if arg == "-V" || arg == "--version" {
            return Ok(CliAction::Version);
        }
        if let Some(val) = arg.strip_prefix("--home=") {
            if val.trim().is_empty() {
                return Err("empty value for --home (expected <dir>)".to_string());
            }
            home = Some(PathBuf::from(val));
            idx += 1;
            continue;
        }
        if arg == "--home" {
            let Some(val) = args.get(idx + 1) else {
                return Err("missing value for --home (expected <dir>)".to_string());
            };
            if val.trim().is_empty() {
                return Err("empty value for --home (expected <dir>)".to_string());
            }
            home = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown global option '{arg}'"));
        }
        break;
    }

    let Some(subcmd) = args.get(idx).map(String::as_str) else {
        return Ok(CliAction::Help);
    };
    let rest = &args[idx + 1..];

    match subcmd {
        "list" => parse_list(home, rest),
        "activate" => parse_activate(home, rest),
        "rollback" => parse_rollback(home, rest),
        "verify" => parse_verify(home, rest),
        "uninstall" => parse_uninstall(home, rest),
        "which" => parse_which(home, rest),
        "run" => parse_run(home, rest),
        "install" => parse_install(home, rest),
        "archive" => parse_archive(home, rest),
        "help" => Ok(CliAction::Help),
        other => Err(format!("unknown subcommand '{other}'")),
    }
}

fn take_non_empty_value<'a>(
    parser: &mut ArgParser<'a>,
    flag: &str,
    inline_value: Option<&'a str>,
    expected: &str,
) -> Result<&'a str, String> {
    let val = parser.take_value(flag, inline_value, Some(expected))?;
    if val.trim().is_empty() {
        return Err(format!("empty value for {flag} (expected {expected})"));
    }
    Ok(val)
}

fn take_home_flag<'a>(
    parser: &mut ArgParser<'a>,
    inline_value: Option<&'a str>,
) -> Result<PathBuf, String> {
    Ok(PathBuf::from(take_non_empty_value(
        parser,
        "--home",
        inline_value,
        "<dir>",
    )?))
}

#[derive(Default)]
struct LinkArgState {
    requested: bool,
    explicit: Option<String>,
    bare_candidate_idx: Option<usize>,
    expecting_candidate: bool,
}

impl LinkArgState {
    fn on_other_flag(&mut self) {
        self.expecting_candidate = false;
    }

    fn on_link_flag(&mut self, inline_value: Option<&str>) -> Result<(), String> {
        self.requested = true;
        if let Some(val) = inline_value {
            if val.trim().is_empty() {
                return Err("empty value for --link (expected <name>)".to_string());
            }
            self.explicit = Some(val.to_string());
            self.bare_candidate_idx = None;
            self.expecting_candidate = false;
        } else {
            self.explicit = None;
            self.bare_candidate_idx = None;
            self.expecting_candidate = true;
        }
        Ok(())
    }

    fn on_positional(&mut self, pos_idx: usize, after_double_dash: bool) {
        if self.expecting_candidate && !after_double_dash {
            self.bare_candidate_idx = Some(pos_idx);
        }
        self.expecting_candidate = false;
    }

    fn resolve(self, positionals: &mut Vec<String>) -> Result<Option<String>, String> {
        if let Some(explicit) = self.explicit {
            return Ok(Some(explicit));
        }
        if !self.requested {
            return Ok(None);
        }
        if let Some(cand_idx) = self.bare_candidate_idx
            && positionals.len() >= 2
        {
            let name = positionals.remove(cand_idx);
            if name.trim().is_empty() {
                return Err("empty value for --link (expected <name>)".to_string());
            }
            return Ok(Some(name));
        }
        Ok(Some("rustauto".to_string()))
    }
}

fn parse_list(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut parser = ArgParser::new(rest);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'list'"));
            }
            ArgToken::Positional(pos) => {
                return Err(format!("unexpected positional argument '{pos}' for 'list'"));
            }
        }
    }
    Ok(CliAction::List { home })
}

fn parse_activate(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut link_state = LinkArgState::default();
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                link_state.on_other_flag();
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag {
                name: "--link",
                inline_value,
            } => {
                link_state.on_link_flag(inline_value)?;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'activate'"));
            }
            ArgToken::Positional(pos) => {
                link_state.on_positional(positionals.len(), parser.is_positional_only());
                positionals.push(pos.to_string());
            }
        }
    }

    let link_name = link_state.resolve(&mut positionals)?;
    if positionals.is_empty() {
        return Err("missing required <version> for 'activate'".to_string());
    }
    if positionals.len() > 1 {
        return Err(format!(
            "unexpected extra argument '{}' for 'activate'",
            positionals[1]
        ));
    }
    let version = positionals.remove(0);
    Ok(CliAction::Activate {
        home,
        version,
        link_name,
    })
}

fn parse_rollback(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut parser = ArgParser::new(rest);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'rollback'"));
            }
            ArgToken::Positional(pos) => {
                return Err(format!(
                    "unexpected positional argument '{pos}' for 'rollback'"
                ));
            }
        }
    }
    Ok(CliAction::Rollback { home })
}

fn parse_verify(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut version: Option<String> = None;
    let mut prefix: Option<PathBuf> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                prefix = Some(parser.take_toolchain_dir(name, inline_value)?);
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'verify'"));
            }
            ArgToken::Positional(pos) => {
                if version.is_some() {
                    return Err(format!("unexpected extra argument '{pos}' for 'verify'"));
                }
                version = Some(pos.to_string());
            }
        }
    }

    if version.is_some() && prefix.is_some() {
        return Err(
            "cannot specify both <version> and --prefix/--toolchain-dir for 'verify'".to_string(),
        );
    }

    Ok(CliAction::Verify {
        home,
        version,
        prefix,
    })
}

fn parse_uninstall(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut version: Option<String> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'uninstall'"));
            }
            ArgToken::Positional(pos) => {
                if version.is_some() {
                    return Err(format!("unexpected extra argument '{pos}' for 'uninstall'"));
                }
                version = Some(pos.to_string());
            }
        }
    }

    let version =
        version.ok_or_else(|| "missing required <version> for 'uninstall'".to_string())?;
    Ok(CliAction::Uninstall { home, version })
}

fn parse_which(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut toolchain: Option<String> = None;
    let mut tool: Option<String> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag {
                name: "--toolchain",
                inline_value,
            } => {
                let val = take_non_empty_value(&mut parser, "--toolchain", inline_value, "<ver>")?;
                toolchain = Some(val.to_string());
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'which'"));
            }
            ArgToken::Positional(pos) => {
                if tool.is_some() {
                    return Err(format!("unexpected extra argument '{pos}' for 'which'"));
                }
                tool = Some(pos.to_string());
            }
        }
    }

    let tool = tool.ok_or_else(|| "missing required <tool> for 'which'".to_string())?;
    Ok(CliAction::Which {
        home,
        toolchain,
        tool,
    })
}

fn parse_run(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut toolchain: Option<String> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag {
                name: "--toolchain",
                inline_value,
            } => {
                let val = take_non_empty_value(&mut parser, "--toolchain", inline_value, "<ver>")?;
                toolchain = Some(val.to_string());
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'run'"));
            }
            ArgToken::Positional(pos) => {
                return Ok(CliAction::Run {
                    home,
                    toolchain,
                    tool: pos.to_string(),
                    args: parser.remaining().to_vec(),
                });
            }
        }
    }

    Err("missing required <tool> for 'run'".to_string())
}

fn parse_install(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut positionals: Vec<String> = Vec::new();
    let mut version: Option<String> = None;
    let mut prefix: Option<PathBuf> = None;
    let mut link_state = LinkArgState::default();
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                link_state.on_other_flag();
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag {
                name: "--version",
                inline_value,
            } => {
                link_state.on_other_flag();
                let val = take_non_empty_value(&mut parser, "--version", inline_value, "<ver>")?;
                version = Some(val.to_string());
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_toolchain_dir_flag(name) => {
                link_state.on_other_flag();
                prefix = Some(parser.take_toolchain_dir(name, inline_value)?);
            }
            ArgToken::Flag {
                name: "--link",
                inline_value,
            } => {
                link_state.on_link_flag(inline_value)?;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'install'"));
            }
            ArgToken::Positional(pos) => {
                link_state.on_positional(positionals.len(), parser.is_positional_only());
                positionals.push(pos.to_string());
            }
        }
    }

    let link_name = link_state.resolve(&mut positionals)?;
    if positionals.is_empty() {
        return Err("missing required <archive-or-dir> for 'install'".to_string());
    }
    if positionals.len() > 1 {
        return Err(format!(
            "unexpected extra argument '{}' for 'install'",
            positionals[1]
        ));
    }
    let source = PathBuf::from(positionals.remove(0));
    Ok(CliAction::Install {
        home,
        source,
        version,
        prefix,
        link_name,
    })
}

fn parse_archive(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut version: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: "--home",
                inline_value,
            } => {
                home = Some(take_home_flag(&mut parser, inline_value)?);
            }
            ArgToken::Flag {
                name: "--output" | "-o",
                inline_value,
            } => {
                let val = parser.take_value("--output", inline_value, Some("<path>"))?;
                if val.trim().is_empty() {
                    return Err("empty value for --output (expected <path>)".to_string());
                }
                output = Some(PathBuf::from(val));
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'archive'"));
            }
            ArgToken::Positional(pos) => {
                if version.is_some() {
                    return Err(format!("unexpected extra argument '{pos}' for 'archive'"));
                }
                version = Some(pos.to_string());
            }
        }
    }

    let output =
        output.ok_or_else(|| "missing required --output <path> for 'archive'".to_string())?;
    Ok(CliAction::Archive {
        home,
        version,
        output,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let action = match parse_cli_args(&args) {
        Ok(a) => a,
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            return ExitCode::from(EXIT_USAGE as u8);
        }
    };

    match action {
        CliAction::Help => {
            print_help(&help_text());
            ExitCode::from(EXIT_OK as u8)
        }
        CliAction::Version => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            ExitCode::from(EXIT_OK as u8)
        }
        CliAction::List { home } => run_home_cmd(home.as_deref(), |h| cmd_list(&h)),
        CliAction::Activate {
            home,
            version,
            link_name,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_activate(&h, &version, link_name.as_deref())
        }),
        CliAction::Rollback { home } => run_home_cmd(home.as_deref(), |h| cmd_rollback(&h)),
        CliAction::Verify {
            home,
            version,
            prefix,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_verify(&h, version.as_deref(), prefix.as_deref())
        }),
        CliAction::Uninstall { home, version } => {
            run_home_cmd(home.as_deref(), |h| cmd_uninstall(&h, &version))
        }
        CliAction::Which {
            home,
            toolchain,
            tool,
        } => run_home_cmd(home.as_deref(), |h| {
            let cwd = env::current_dir()
                .map_err(|e| format!("failed to determine current directory: {e}"))?;
            let (_, tool_path) = resolve_tool_path(&h, &cwd, toolchain.as_deref(), &tool)?;
            Ok(format!("{}\n", tool_path.display()))
        }),
        CliAction::Run {
            home,
            toolchain,
            tool,
            args,
        } => {
            let resolved_home = match RustAutoHome::resolve(home.as_deref()) {
                Ok(h) => h,
                Err(err) => {
                    eprintln!("{TOOL_NAME}: error: {err}");
                    return ExitCode::from(EXIT_ERROR as u8);
                }
            };
            let cwd = match env::current_dir() {
                Ok(d) => d,
                Err(err) => {
                    eprintln!("{TOOL_NAME}: error: failed to determine current directory: {err}");
                    return ExitCode::from(EXIT_ERROR as u8);
                }
            };
            match cmd_run(&resolved_home, &cwd, toolchain.as_deref(), &tool, &args) {
                Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
                Err(err) => {
                    eprintln!("{TOOL_NAME}: error: {err}");
                    ExitCode::from(EXIT_ERROR as u8)
                }
            }
        }
        CliAction::Install {
            home,
            source,
            version,
            prefix,
            link_name,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_install(
                &h,
                &InstallOptions {
                    source,
                    version_override: version,
                    prefix_override: prefix,
                    link_name,
                },
            )
        }),
        CliAction::Archive {
            home,
            version,
            output,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_archive(&h, version.as_deref(), &output)
        }),
    }
}

fn run_home_cmd<F>(home_override: Option<&std::path::Path>, f: F) -> ExitCode
where
    F: FnOnce(RustAutoHome) -> Result<String, String>,
{
    let home = match RustAutoHome::resolve(home_override) {
        Ok(h) => h,
        Err(err) => {
            eprintln!("{TOOL_NAME}: error: {err}");
            return ExitCode::from(EXIT_ERROR as u8);
        }
    };
    match f(home) {
        Ok(output) => {
            print!("{output}");
            ExitCode::from(EXIT_OK as u8)
        }
        Err(err) => {
            eprintln!("{TOOL_NAME}: error: {err}");
            ExitCode::from(EXIT_ERROR as u8)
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
    fn parses_lifecycle_manifest_and_archive_subcommands() {
        assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliAction::Help));
        assert_eq!(
            parse_cli_args(&svec(&["--version"])),
            Ok(CliAction::Version)
        );
        assert_eq!(
            parse_cli_args(&svec(&["list"])),
            Ok(CliAction::List { home: None })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "0.3.0", "--link"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.3.0".to_string(),
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["rollback"])),
            Ok(CliAction::Rollback { home: None })
        );
        assert_eq!(
            parse_cli_args(&svec(&["verify", "0.4.0"])),
            Ok(CliAction::Verify {
                home: None,
                version: Some("0.4.0".to_string()),
                prefix: None,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["uninstall", "0.3.0"])),
            Ok(CliAction::Uninstall {
                home: None,
                version: "0.3.0".to_string(),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["which", "rustc"])),
            Ok(CliAction::Which {
                home: None,
                toolchain: None,
                tool: "rustc".to_string(),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "run",
                "--toolchain",
                "0.3.0",
                "cargo",
                "build",
                "--offline",
                "--version",
            ])),
            Ok(CliAction::Run {
                home: None,
                toolchain: Some("0.3.0".to_string()),
                tool: "cargo".to_string(),
                args: svec(&["build", "--offline", "--version"]),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["install", "bundle.tar.gz", "--link"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "archive",
                "0.4.0",
                "--output",
                "rustauto-0.4.0-offline.tar.gz",
            ])),
            Ok(CliAction::Archive {
                home: None,
                version: Some("0.4.0".to_string()),
                output: PathBuf::from("rustauto-0.4.0-offline.tar.gz"),
            })
        );
    }

    #[test]
    fn rejects_unknown_subcommand_and_missing_args() {
        assert!(parse_cli_args(&svec(&["bogus"])).is_err());
        assert!(parse_cli_args(&svec(&["activate"])).is_err());
        assert!(parse_cli_args(&svec(&["uninstall"])).is_err());
        assert!(parse_cli_args(&svec(&["which"])).is_err());
        assert!(parse_cli_args(&svec(&["run"])).is_err());
        assert!(parse_cli_args(&svec(&["install"])).is_err());
        assert!(parse_cli_args(&svec(&["archive", "0.4.0"])).is_err());
    }

    #[test]
    fn link_flag_is_order_independent_for_activate_and_install() {
        // activate permutations
        assert_eq!(
            parse_cli_args(&svec(&["activate", "--link", "custom", "0.4.0"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.4.0".to_string(),
                link_name: Some("custom".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "0.4.0", "--link", "custom"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.4.0".to_string(),
                link_name: Some("custom".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "--link", "0.4.0"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.4.0".to_string(),
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "--link=custom", "0.4.0"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.4.0".to_string(),
                link_name: Some("custom".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "0.4.0", "--link=custom"])),
            Ok(CliAction::Activate {
                home: None,
                version: "0.4.0".to_string(),
                link_name: Some("custom".to_string()),
            })
        );

        // install permutations
        assert_eq!(
            parse_cli_args(&svec(&["install", "--link", "custom", "bundle.tar.gz"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("custom".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["install", "bundle.tar.gz", "--link", "custom"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("custom".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["install", "--link", "bundle.tar.gz"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["install", "--link=custom", "bundle.tar.gz"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("custom".to_string()),
            })
        );
        // Extra positional after --link <name> <target> is still rejected.
        assert!(
            parse_cli_args(&svec(&["activate", "--link", "custom", "0.4.0", "extra"])).is_err()
        );
        assert!(
            parse_cli_args(&svec(&[
                "install",
                "--link",
                "custom",
                "bundle.tar.gz",
                "extra"
            ]))
            .is_err()
        );
    }

    #[test]
    fn rejects_empty_flag_values_and_handles_double_dash() {
        // Empty flag values rejected across subcommands
        assert!(parse_cli_args(&svec(&["activate", "--home", "", "0.4.0"])).is_err());
        assert!(parse_cli_args(&svec(&["activate", "--link=", "0.4.0"])).is_err());
        assert!(parse_cli_args(&svec(&["activate", "--link", "", "0.4.0"])).is_err());
        assert!(parse_cli_args(&svec(&["activate", "0.4.0", "--link", ""])).is_err());
        assert!(parse_cli_args(&svec(&["run", "--home", "", "rustc"])).is_err());
        assert!(parse_cli_args(&svec(&["run", "--toolchain", "", "rustc"])).is_err());
        assert!(parse_cli_args(&svec(&["run", "--toolchain=", "rustc"])).is_err());
        assert!(parse_cli_args(&svec(&["run", "--help=1", "rustc"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--home", "", "bundle.tar.gz"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--version", "", "bundle.tar.gz"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--version=", "bundle.tar.gz"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--prefix", "", "bundle.tar.gz"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--link=", "bundle.tar.gz"])).is_err());
        assert!(parse_cli_args(&svec(&["install", "--link", "", "bundle.tar.gz"])).is_err());

        // -- separator handling
        assert_eq!(
            parse_cli_args(&svec(&["activate", "--link", "--", "-0.4.0"])),
            Ok(CliAction::Activate {
                home: None,
                version: "-0.4.0".to_string(),
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["activate", "--link", "custom", "--", "-0.4.0"])),
            Ok(CliAction::Activate {
                home: None,
                version: "-0.4.0".to_string(),
                link_name: Some("custom".to_string()),
            })
        );
        assert!(parse_cli_args(&svec(&["activate", "0.4.0", "--link", "--", "custom"])).is_err());
        assert_eq!(
            parse_cli_args(&svec(&["install", "--link", "--", "-bundle.tar.gz"])),
            Ok(CliAction::Install {
                home: None,
                source: PathBuf::from("-bundle.tar.gz"),
                version: None,
                prefix: None,
                link_name: Some("rustauto".to_string()),
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "run",
                "--toolchain",
                "0.4.0",
                "--",
                "-custom-tool",
                "--help",
            ])),
            Ok(CliAction::Run {
                home: None,
                toolchain: Some("0.4.0".to_string()),
                tool: "-custom-tool".to_string(),
                args: svec(&["--help"]),
            })
        );
        assert!(parse_cli_args(&svec(&["run", "--"])).is_err());
    }

    #[test]
    fn verify_rejects_simultaneous_version_and_prefix() {
        assert!(parse_cli_args(&svec(&["verify", "0.4.0", "--prefix", "/opt/tc"])).is_err());
        assert!(parse_cli_args(&svec(&["verify", "--prefix=/opt/tc", "0.4.0"])).is_err());
        assert!(parse_cli_args(&svec(&["verify", "0.4.0", "--toolchain-dir", "/opt/tc"])).is_err());
        assert_eq!(
            parse_cli_args(&svec(&["verify", "--prefix", "/opt/tc"])),
            Ok(CliAction::Verify {
                home: None,
                version: None,
                prefix: Some(PathBuf::from("/opt/tc")),
            })
        );
    }
}
