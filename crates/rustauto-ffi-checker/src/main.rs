use rustauto_ffi_checker::policy::FfiPolicy;
use rustauto_ffi_checker::{
    analyze_elf_ffi, parse_policy_json, render_csv_with_options, render_json_with_options,
    render_sarif_with_options, render_text_with_options,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help,
    print_version,
};
use std::env;
use std::fs;
use std::process;

const TOOL_NAME: &str = "rustauto-ffi-checker";
const USAGE_LINE: &str = "rustauto-ffi-checker <elf32> [OPTIONS]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    elf_path: String,
    policy_path: Option<String>,
    strict: Option<bool>,
    as_json: bool,
    csv_path: Option<String>,
    sarif_path: Option<String>,
    demangle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliOutcome {
    Help,
    Version,
    Run(Box<CliArgs>),
}

fn help_text() -> &'static str {
    "\
Usage: rustauto-ffi-checker <elf32> [OPTIONS]

Static Freedom from Interference (FFI) call and data access checker
for TriCore (EM_TRICORE) and RH850 (EM_V800) ELF32 binaries (ET_EXEC and ET_REL).

Arguments:
  <elf32>                   Path to ELF32 object or executable (use '--' before paths starting with '-')

Options:
  --policy <file.json>      Load JSON FFI partition policy manifest
  --strict                  Fail on unresolved indirect calls, unresolvable dynamic stores, or unclassified symbols
  --no-strict               Disable strict mode (overrides 'strict: true' from --policy)
  --json                    Emit machine-readable JSON report to stdout
  --csv <path>              Write deterministic CSV audit report to <path>
  --sarif <path>            Write deterministic SARIF 2.1.0 audit report to <path>
  --demangle                Demangle Rust (v0/legacy) and C++ Itanium symbols in output
  -h, --help                Print this help message and exit 0
  -V, --version             Print version information and exit 0

Exit codes:
  0  FFI verification passed (or --help / --version displayed)
  1  FFI policy violation, strict-mode failure, or file/ELF/policy error
  2  Invalid command-line arguments

Policy schema (--policy <file.json>):
  default_iso26262_rules    bool                                  Enable default ISO 26262-6 FFI rules (default: true)
  strict                    bool                                  Enable strict mode (overridden by --strict/--no-strict)
  partitions                {\"NAME\": {\"level\"?, \"sections\"?,    Custom partition definitions and section/symbol mappings
                             \"symbols\"?}}
  access_matrix             [{\"from\", \"to\", \"read\"?, \"write\"?,  Explicit read/write/execute overrides per partition pair
                             \"execute\"?}]
  gateways                  [str | {\"symbol\", \"allowed_callers\"?}] Trusted cross-partition gateway entry functions
  indirect_calls            {\"caller[@offset]\": string[]}         Indirect-call target bounds checked against the matrix
"
}

fn parse_cli_args(args: &[String]) -> Result<CliOutcome, String> {
    if args.is_empty() {
        return Err("missing required <elf32> input file".to_string());
    }

    let mut elf_path: Option<String> = None;
    let mut policy_path: Option<String> = None;
    let mut strict: Option<bool> = None;
    let mut as_json = false;
    let mut csv_path: Option<String> = None;
    let mut sarif_path: Option<String> = None;
    let mut demangle = false;

    let mut parser = ArgParser::new(args);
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
                name: "--policy",
                inline_value,
            } => {
                policy_path = Some(
                    parser
                        .take_value("--policy", inline_value, Some("<file.json>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--strict",
                inline_value,
            } => {
                ArgParser::reject_value("--strict", inline_value)?;
                strict = Some(true);
            }
            ArgToken::Flag {
                name: "--no-strict",
                inline_value,
            } => {
                ArgParser::reject_value("--no-strict", inline_value)?;
                strict = Some(false);
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                as_json = true;
            }
            ArgToken::Flag {
                name: "--csv",
                inline_value,
            } => {
                csv_path = Some(
                    parser
                        .take_value("--csv", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--sarif",
                inline_value,
            } => {
                sarif_path = Some(
                    parser
                        .take_value("--sarif", inline_value, Some("<path>"))?
                        .to_string(),
                );
            }
            ArgToken::Flag {
                name: "--demangle",
                inline_value,
            } => {
                ArgParser::reject_value("--demangle", inline_value)?;
                demangle = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown flag '{name}'"));
            }
            ArgToken::Positional(other) => {
                if let Some(existing) = &elf_path {
                    return Err(format!(
                        "unexpected positional argument '{other}' (ELF path already set to '{existing}')"
                    ));
                }
                elf_path = Some(other.to_string());
            }
        }
    }

    let Some(elf_path) = elf_path else {
        return Err("missing required <elf32> input file".to_string());
    };

    Ok(CliOutcome::Run(Box::new(CliArgs {
        elf_path,
        policy_path,
        strict,
        as_json,
        csv_path,
        sarif_path,
        demangle,
    })))
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let cli = match parse_cli_args(&raw_args) {
        Ok(CliOutcome::Help) => {
            print_help(help_text());
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(CliOutcome::Run(cli)) => cli,
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    };

    let bytes = fs::read(&cli.elf_path).unwrap_or_else(|e| {
        eprintln!("error reading {}: {e}", cli.elf_path);
        process::exit(EXIT_ERROR);
    });

    let mut policy = if let Some(pp) = &cli.policy_path {
        let raw = fs::read_to_string(pp).unwrap_or_else(|e| {
            eprintln!("error reading policy {pp}: {e}");
            process::exit(EXIT_ERROR);
        });
        parse_policy_json(&raw).unwrap_or_else(|e| {
            eprintln!("policy parse error in {pp}: {e}");
            process::exit(EXIT_ERROR);
        })
    } else {
        FfiPolicy::default()
    };

    if let Some(strict) = cli.strict {
        policy.strict = strict;
    }

    let report = analyze_elf_ffi(&bytes, &policy).unwrap_or_else(|e| {
        eprintln!("analysis error: {e}");
        process::exit(EXIT_ERROR);
    });

    if let Some(cp) = &cli.csv_path {
        fs::write(cp, render_csv_with_options(&report, cli.demangle)).unwrap_or_else(|e| {
            eprintln!("error writing CSV {cp}: {e}");
            process::exit(EXIT_ERROR);
        });
    }
    if let Some(sp) = &cli.sarif_path {
        fs::write(
            sp,
            render_sarif_with_options(&report, Some(&cli.elf_path), cli.demangle),
        )
        .unwrap_or_else(|e| {
            eprintln!("error writing SARIF {sp}: {e}");
            process::exit(EXIT_ERROR);
        });
    }

    if cli.as_json {
        print!("{}", render_json_with_options(&report, cli.demangle));
    } else {
        print!("{}", render_text_with_options(&report, cli.demangle));
    }

    if !report.passed() {
        if !report.policy_passed() {
            eprintln!(
                "FFI check failed: {} cross-partition policy violation(s) detected",
                report.violations.len()
            );
        }
        if report.strict && !report.strict_passed() {
            eprintln!(
                "strict FFI check failed: {} unresolved indirect call(s), {} unresolved dynamic store(s), {} unclassified symbol(s)",
                report.unresolved_indirects.len(),
                report.unresolved_stores.len(),
                report.unclassified_symbols.len()
            );
        }
        process::exit(EXIT_ERROR);
    }
}
