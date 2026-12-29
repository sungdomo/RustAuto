use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use rustauto_targets::mirror::ENV_MIRROR_URL;
use rustauto_targets::up::{
    AuthAction, InstallOptions, RustAutoHome, VerifyOptions, cmd_activate,
    cmd_archive_with_signing, cmd_auth, cmd_install, cmd_list, cmd_rollback, cmd_run, cmd_sign,
    cmd_uninstall, cmd_verify_with_options, find_project_rustauto_manifest, resolve_tool_path,
};
use std::env;
use std::io::{self, Read};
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
        public_keys: Vec<String>,
        allow_unsigned: bool,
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
        source: Option<String>,
        version: Option<String>,
        prefix: Option<PathBuf>,
        link_name: Option<String>,
        mirror: Option<String>,
        ca_cert: Option<PathBuf>,
        target: Option<String>,
        public_keys: Vec<String>,
        allow_unsigned: bool,
    },
    Archive {
        home: Option<PathBuf>,
        version: Option<String>,
        output: PathBuf,
        signing_key: Option<PathBuf>,
    },
    Auth {
        home: Option<PathBuf>,
        action: AuthCliAction,
    },
    Sign {
        key: PathBuf,
        input: PathBuf,
        output: PathBuf,
        key_id: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AuthCliAction {
    Login {
        mirror_url: Option<String>,
        token: Option<String>,
        token_stdin: bool,
    },
    Status {
        mirror_url: Option<String>,
    },
    Logout {
        mirror_url: Option<String>,
    },
}

fn help_text() -> String {
    format!(
        "\
Usage:
  {USAGE_LINE}

RustAuto toolchain lifecycle manager, Ed25519 release verifier, HTTPS mirror
installer, project manifest dispatcher, and air-gapped bundle archiver operating
on ${{RUSTAUTO_HOME:-~/.local/rustauto}} (or %LOCALAPPDATA%\\rustauto on Windows).

Global Options:
  --home <dir>            Override RUSTAUTO_HOME (default: $RUSTAUTO_HOME, ~/.local/rustauto,
                          %LOCALAPPDATA%\\rustauto, or %USERPROFILE%\\.local\\rustauto)
  -h, --help              Print this help message and exit 0
  -V, --version           Print version information and exit 0

Commands:
  list
      List installed RustAuto versions and mark the active release.

  activate <version> [--link [name]]
      Atomically switch the active 'current' pointer to <version>, record the
      previous version, and update rustup links.

  rollback
      Atomically restore the previously active RustAuto version.

  verify [version] [--prefix <dir> | --toolchain-dir <dir>]
         [--public-key <path-or-hex>] [--allow-unsigned]
      Verify the detached Ed25519 signature (MANIFEST.sha256.sig) and SHA-256
      file checksums in pure Rust.

  uninstall <version>
      Remove <version> and unlink its rustup entry while keeping rustauto-up
      available at ${{RUSTAUTO_HOME}}/bin/rustauto-up.

  which [--toolchain <ver>] <tool>
      Resolve the path to <tool> using --toolchain, ancestor rustauto.toml,
      ancestor rust-toolchain.toml (channel = \"rustauto-<ver>\"), or 'current'.

  run [--toolchain <ver>] <tool> [args...]
      Execute <tool> from the resolved toolchain with <toolchain>/bin prepended
      to PATH and RUSTAUTO_TOOLCHAIN_DIR set.

  install [archive-or-dir-or-url] [--version <ver>] [--prefix <dir>]
          [--link [name]] [--mirror <https-url>] [--ca-cert <pem>]
          [--target <host>] [--public-key <path-or-hex>] [--allow-unsigned]
      Verify Ed25519 signature and MANIFEST.sha256 before modifying any target
      directory, extract in-process, and atomically install from a local archive,
      directory, or HTTPS mirror configured in rustauto.toml.

  archive [version] --output <path> [--signing-key <path>]
      Verify an installed toolchain and export a deterministic offline .tar.gz
      bundle preserving BUILD_METADATA.txt and SBOM.spdx.json.

  auth <login|status|logout> [--mirror <https-url>] [--token <tok> | --token-stdin]
      Manage HTTPS mirror authentication tokens in ${{RUSTAUTO_HOME}}/credentials.toml
      (never written to rustauto.toml or printed to stdout/stderr).

  sign --key <path> [--key-id <id>] <input> --output <sig>
      Create a deterministic detached Ed25519 signature for <input>.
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
        "auth" => parse_auth(home, rest),
        "sign" => parse_sign(rest),
        "help" => Ok(CliAction::Help),
        other => Err(format!("unknown subcommand '{other}'")),
    }
}

fn take_home_flag<'a>(
    parser: &mut ArgParser<'a>,
    inline_value: Option<&'a str>,
) -> Result<PathBuf, String> {
    let val = parser.take_value("--home", inline_value, Some("<dir>"))?;
    if val.trim().is_empty() {
        return Err("empty value for --home (expected <dir>)".to_string());
    }
    Ok(PathBuf::from(val))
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
    let mut version: Option<String> = None;
    let mut link_name: Option<String> = None;
    let mut idx = 0usize;

    while idx < rest.len() {
        let arg = rest[idx].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(CliAction::Help);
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
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --home (expected <dir>)".to_string());
            };
            home = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--link=") {
            if val.trim().is_empty() {
                return Err("empty value for --link (expected <name>)".to_string());
            }
            link_name = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--link" {
            if let Some(next) = rest.get(idx + 1)
                && !next.starts_with('-')
                && version.is_some()
            {
                link_name = Some(next.clone());
                idx += 2;
            } else {
                link_name = Some("rustauto".to_string());
                idx += 1;
            }
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown option '{arg}' for 'activate'"));
        }
        if version.is_some() {
            return Err(format!("unexpected extra argument '{arg}' for 'activate'"));
        }
        version = Some(arg.to_string());
        idx += 1;
    }

    let version = version.ok_or_else(|| "missing required <version> for 'activate'".to_string())?;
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
    let mut public_keys: Vec<String> = Vec::new();
    let mut allow_unsigned = false;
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
            ArgToken::Flag {
                name: "--public-key",
                inline_value,
            } => {
                let val = parser.take_value("--public-key", inline_value, Some("<path-or-hex>"))?;
                if val.trim().is_empty() {
                    return Err("empty value for --public-key (expected <path-or-hex>)".to_string());
                }
                public_keys.push(val.to_string());
            }
            ArgToken::Flag {
                name: "--allow-unsigned",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-unsigned", inline_value)?;
                allow_unsigned = true;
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

    Ok(CliAction::Verify {
        home,
        version,
        prefix,
        public_keys,
        allow_unsigned,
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
                let val = parser.take_value("--toolchain", inline_value, Some("<ver>"))?;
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
    let mut idx = 0usize;

    while idx < rest.len() {
        let arg = rest[idx].as_str();
        if arg == "--" {
            idx += 1;
            break;
        }
        if arg == "-h" || arg == "--help" {
            return Ok(CliAction::Help);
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
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --home (expected <dir>)".to_string());
            };
            home = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--toolchain=") {
            if val.trim().is_empty() {
                return Err("empty value for --toolchain (expected <ver>)".to_string());
            }
            toolchain = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--toolchain" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --toolchain (expected <ver>)".to_string());
            };
            toolchain = Some(val.clone());
            idx += 2;
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown option '{arg}' for 'run'"));
        }
        break;
    }

    let Some(tool) = rest.get(idx) else {
        return Err("missing required <tool> for 'run'".to_string());
    };
    let tool_args = rest[idx + 1..].to_vec();
    Ok(CliAction::Run {
        home,
        toolchain,
        tool: tool.clone(),
        args: tool_args,
    })
}

fn parse_install(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut source: Option<String> = None;
    let mut version: Option<String> = None;
    let mut prefix: Option<PathBuf> = None;
    let mut link_name: Option<String> = None;
    let mut mirror: Option<String> = None;
    let mut ca_cert: Option<PathBuf> = None;
    let mut target: Option<String> = None;
    let mut public_keys: Vec<String> = Vec::new();
    let mut allow_unsigned = false;
    let mut idx = 0usize;

    while idx < rest.len() {
        let arg = rest[idx].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(CliAction::Help);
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
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --home (expected <dir>)".to_string());
            };
            home = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--version=") {
            version = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--version" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --version (expected <ver>)".to_string());
            };
            version = Some(val.clone());
            idx += 2;
            continue;
        }
        if let Some(val) = arg
            .strip_prefix("--prefix=")
            .or_else(|| arg.strip_prefix("--toolchain-dir="))
        {
            if val.trim().is_empty() {
                return Err("empty value for --prefix (expected <dir>)".to_string());
            }
            prefix = Some(PathBuf::from(val));
            idx += 1;
            continue;
        }
        if arg == "--prefix" || arg == "--toolchain-dir" {
            let Some(val) = rest.get(idx + 1) else {
                return Err(format!("missing value for {arg} (expected <dir>)"));
            };
            prefix = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--mirror=") {
            if val.trim().is_empty() {
                return Err("empty value for --mirror (expected <https-url>)".to_string());
            }
            mirror = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--mirror" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --mirror (expected <https-url>)".to_string());
            };
            mirror = Some(val.clone());
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--ca-cert=") {
            if val.trim().is_empty() {
                return Err("empty value for --ca-cert (expected <pem>)".to_string());
            }
            ca_cert = Some(PathBuf::from(val));
            idx += 1;
            continue;
        }
        if arg == "--ca-cert" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --ca-cert (expected <pem>)".to_string());
            };
            ca_cert = Some(PathBuf::from(val));
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--target=") {
            if val.trim().is_empty() {
                return Err("empty value for --target (expected <host>)".to_string());
            }
            target = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--target" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --target (expected <host>)".to_string());
            };
            target = Some(val.clone());
            idx += 2;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--public-key=") {
            if val.trim().is_empty() {
                return Err("empty value for --public-key (expected <path-or-hex>)".to_string());
            }
            public_keys.push(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--public-key" {
            let Some(val) = rest.get(idx + 1) else {
                return Err("missing value for --public-key (expected <path-or-hex>)".to_string());
            };
            public_keys.push(val.clone());
            idx += 2;
            continue;
        }
        if arg == "--allow-unsigned" {
            allow_unsigned = true;
            idx += 1;
            continue;
        }
        if let Some(val) = arg.strip_prefix("--link=") {
            if val.trim().is_empty() {
                return Err("empty value for --link (expected <name>)".to_string());
            }
            link_name = Some(val.to_string());
            idx += 1;
            continue;
        }
        if arg == "--link" {
            if let Some(next) = rest.get(idx + 1)
                && !next.starts_with('-')
                && source.is_some()
            {
                link_name = Some(next.clone());
                idx += 2;
            } else {
                link_name = Some("rustauto".to_string());
                idx += 1;
            }
            continue;
        }
        if arg.starts_with('-') {
            return Err(format!("unknown option '{arg}' for 'install'"));
        }
        if source.is_some() {
            return Err(format!("unexpected extra argument '{arg}' for 'install'"));
        }
        source = Some(arg.to_string());
        idx += 1;
    }

    Ok(CliAction::Install {
        home,
        source,
        version,
        prefix,
        link_name,
        mirror,
        ca_cert,
        target,
        public_keys,
        allow_unsigned,
    })
}

fn parse_archive(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let mut version: Option<String> = None;
    let mut output: Option<PathBuf> = None;
    let mut signing_key: Option<PathBuf> = None;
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
            ArgToken::Flag {
                name: "--signing-key",
                inline_value,
            } => {
                let val = parser.take_value("--signing-key", inline_value, Some("<path>"))?;
                if val.trim().is_empty() {
                    return Err("empty value for --signing-key (expected <path>)".to_string());
                }
                signing_key = Some(PathBuf::from(val));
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
        signing_key,
    })
}

fn parse_auth(mut home: Option<PathBuf>, rest: &[String]) -> Result<CliAction, String> {
    let Some(first) = rest.first().map(String::as_str) else {
        return Err(
            "missing subcommand for 'auth' (expected login, status, or logout)".to_string(),
        );
    };
    if first == "-h" || first == "--help" {
        return Ok(CliAction::Help);
    }

    let mut mirror_url: Option<String> = None;
    let mut token: Option<String> = None;
    let mut token_stdin = false;
    let mut parser = ArgParser::new(&rest[1..]);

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
                name: "--mirror",
                inline_value,
            } => {
                let val = parser.take_value("--mirror", inline_value, Some("<https-url>"))?;
                mirror_url = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--token",
                inline_value,
            } => {
                let val = parser.take_value("--token", inline_value, Some("<token>"))?;
                token = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--token-stdin",
                inline_value,
            } => {
                ArgParser::reject_value("--token-stdin", inline_value)?;
                token_stdin = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'auth {first}'"));
            }
            ArgToken::Positional(pos) => {
                if mirror_url.is_none() {
                    mirror_url = Some(pos.to_string());
                } else {
                    return Err(format!(
                        "unexpected extra argument '{pos}' for 'auth {first}'"
                    ));
                }
            }
        }
    }

    let action = match first {
        "login" => AuthCliAction::Login {
            mirror_url,
            token,
            token_stdin,
        },
        "status" => {
            if token.is_some() || token_stdin {
                return Err(
                    "'--token' / '--token-stdin' are only valid for 'auth login'".to_string(),
                );
            }
            AuthCliAction::Status { mirror_url }
        }
        "logout" => {
            if token.is_some() || token_stdin {
                return Err(
                    "'--token' / '--token-stdin' are only valid for 'auth login'".to_string(),
                );
            }
            AuthCliAction::Logout { mirror_url }
        }
        other => {
            return Err(format!(
                "unknown 'auth' subcommand '{other}' (expected login, status, or logout)"
            ));
        }
    };

    Ok(CliAction::Auth { home, action })
}

fn parse_sign(rest: &[String]) -> Result<CliAction, String> {
    let mut key: Option<PathBuf> = None;
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut key_id: Option<String> = None;
    let mut parser = ArgParser::new(rest);

    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(CliAction::Help);
            }
            ArgToken::Flag {
                name: flag @ ("--key" | "--signing-key"),
                inline_value,
            } => {
                let val = parser.take_value(flag, inline_value, Some("<path>"))?;
                key = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--output" | "-o",
                inline_value,
            } => {
                let val = parser.take_value("--output", inline_value, Some("<path>"))?;
                output = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--key-id",
                inline_value,
            } => {
                let val = parser.take_value("--key-id", inline_value, Some("<id>"))?;
                key_id = Some(val.to_string());
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' for 'sign'"));
            }
            ArgToken::Positional(pos) => {
                if input.is_some() {
                    return Err(format!("unexpected extra argument '{pos}' for 'sign'"));
                }
                input = Some(PathBuf::from(pos));
            }
        }
    }

    let key = key.ok_or_else(|| "missing required --key <path> for 'sign'".to_string())?;
    let input = input.ok_or_else(|| "missing required <input> file for 'sign'".to_string())?;
    let output = output.ok_or_else(|| "missing required --output <sig> for 'sign'".to_string())?;
    Ok(CliAction::Sign {
        key,
        input,
        output,
        key_id,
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
            public_keys,
            allow_unsigned,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_verify_with_options(
                &h,
                &VerifyOptions {
                    version,
                    prefix,
                    public_keys,
                    allow_unsigned,
                    start_dir: env::current_dir().ok(),
                },
            )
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
            mirror,
            ca_cert,
            target,
            public_keys,
            allow_unsigned,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_install(
                &h,
                &InstallOptions {
                    source,
                    version_override: version,
                    prefix_override: prefix,
                    link_name,
                    mirror_override: mirror,
                    ca_cert_override: ca_cert,
                    target_override: target,
                    public_keys,
                    allow_unsigned,
                    start_dir: env::current_dir().ok(),
                },
            )
        }),
        CliAction::Archive {
            home,
            version,
            output,
            signing_key,
        } => run_home_cmd(home.as_deref(), |h| {
            cmd_archive_with_signing(&h, version.as_deref(), &output, signing_key.as_deref())
        }),
        CliAction::Auth { home, action } => run_home_cmd(home.as_deref(), |h| {
            let resolved = match action {
                AuthCliAction::Login {
                    mirror_url,
                    token,
                    token_stdin,
                } => {
                    let resolved_mirror = resolve_auth_mirror_url(mirror_url)?;
                    let resolved_token = if let Some(t) = token {
                        t
                    } else if token_stdin {
                        let mut buf = String::new();
                        io::stdin()
                            .read_to_string(&mut buf)
                            .map_err(|e| format!("failed to read token from stdin: {e}"))?;
                        buf
                    } else {
                        return Err(
                            "missing authentication token for 'auth login'; pass --token-stdin or --token <token>"
                                .to_string(),
                        );
                    };
                    AuthAction::Login {
                        mirror_url: resolved_mirror,
                        token: resolved_token,
                    }
                }
                AuthCliAction::Status { mirror_url } => AuthAction::Status { mirror_url },
                AuthCliAction::Logout { mirror_url } => AuthAction::Logout { mirror_url },
            };
            cmd_auth(&h, &resolved)
        }),
        CliAction::Sign {
            key,
            input,
            output,
            key_id,
        } => match cmd_sign(&key, &input, &output, key_id.as_deref()) {
            Ok(out) => {
                print!("{out}");
                ExitCode::from(EXIT_OK as u8)
            }
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                ExitCode::from(EXIT_ERROR as u8)
            }
        },
    }
}

fn resolve_auth_mirror_url(explicit: Option<String>) -> Result<String, String> {
    if let Some(url) = explicit {
        return Ok(url);
    }
    if let Ok(cwd) = env::current_dir()
        && let Some((_, manifest)) = find_project_rustauto_manifest(&cwd)?
        && let Some(url) = manifest.mirror_url
    {
        return Ok(url);
    }
    if let Ok(url) = env::var(ENV_MIRROR_URL)
        && !url.trim().is_empty()
    {
        return Ok(url);
    }
    Err("missing mirror URL for 'auth login'; pass --mirror <https-url> or configure [mirror] url in rustauto.toml".to_string())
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
                public_keys: Vec::new(),
                allow_unsigned: false,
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
                source: Some("bundle.tar.gz".to_string()),
                version: None,
                prefix: None,
                link_name: Some("rustauto".to_string()),
                mirror: None,
                ca_cert: None,
                target: None,
                public_keys: Vec::new(),
                allow_unsigned: false,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&["install"])),
            Ok(CliAction::Install {
                home: None,
                source: None,
                version: None,
                prefix: None,
                link_name: None,
                mirror: None,
                ca_cert: None,
                target: None,
                public_keys: Vec::new(),
                allow_unsigned: false,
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
                signing_key: None,
            })
        );
        assert_eq!(
            parse_cli_args(&svec(&[
                "auth",
                "login",
                "--mirror",
                "https://mirror.example.com",
                "--token-stdin",
            ])),
            Ok(CliAction::Auth {
                home: None,
                action: AuthCliAction::Login {
                    mirror_url: Some("https://mirror.example.com".to_string()),
                    token: None,
                    token_stdin: true,
                },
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
        assert!(parse_cli_args(&svec(&["archive", "0.4.0"])).is_err());
        assert!(parse_cli_args(&svec(&["auth"])).is_err());
        assert!(parse_cli_args(&svec(&["auth", "bogus"])).is_err());
    }
}
