use rustauto_a2l::{A2lSyncOptions, DiagnosticSeverity, sync_a2l_file_multi_elf};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error,
};
use rustauto_targets::json::JsonValue;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-a2l";
const USAGE_LINE: &str = "rustauto-a2l --elf <ELF_PATH> [--elf <ELF_PATH> ...] --a2l <INPUT.a2l> [--output <OUT.a2l> | --in-place | --check] [OPTIONS]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    elf_paths: Vec<PathBuf>,
    a2l_path: PathBuf,
    output_path: Option<PathBuf>,
    in_place: bool,
    check: bool,
    strict: bool,
    sync_types: bool,
    validate_types: bool,
    json: bool,
    json_out: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(CliConfig),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: {USAGE_LINE}

Synchronize and verify ASAP2 (.a2l) ECU calibration files (including /include
graphs) against one or more linked TriCore and RH850 ELF32 binaries using
native DWARF v4/v5 debug info and .symtab fallback.

Required:
  --elf <PATH>          Linked ELF32 binary (TriCore or RH850). May be repeated
                        to search multiple ELF32 binaries in order.
  --a2l <PATH>          Root input/template ASAP2 (.a2l) file (/include files
                        are resolved recursively relative to their parent).

Mode (choose one):
  -o, --output <PATH>   Write synchronized .a2l output to <PATH> (single-file
                        edits only; use --in-place for multi-file /include edits).
  --in-place            Overwrite --a2l and any modified /include files in place.
  --check               CI verification mode: do not write files; exit 1 on any
                        address drift, missing symbol, 0xffffffff tombstone,
                        missing/cyclic /include, or DWARF type/dimension/bitmask
                        mismatch.

Options:
  --strict              Exit 1 if any referenced symbol is missing or invalid
                        (always enabled in --check mode).
  --sync-types          Update mismatched DATATYPE, insert/update/remove
                        MATRIX_DIM and BIT_MASK fields, and rebind mismatched
                        CHARACTERISTIC/AXIS_PTS deposit tokens to compatible
                        RECORD_LAYOUT entries (update mode only).
  --no-type-check       Skip DWARF DATATYPE, MATRIX_DIM, and BIT_MASK validation.
  --json                Emit deterministic JSON summary report to stdout.
  --json-out <PATH>     Write deterministic JSON summary report to <PATH>.
  -h, --help            Show this help message and exit.
  -V, --version         Show version information and exit."
    );
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut elf_paths: Vec<PathBuf> = Vec::new();
    let mut a2l_path: Option<PathBuf> = None;
    let mut output_path: Option<PathBuf> = None;
    let mut in_place = false;
    let mut check = false;
    let mut strict = false;
    let mut sync_types = false;
    let mut validate_types = true;
    let mut json = false;
    let mut json_out: Option<PathBuf> = None;

    let mut parser = ArgParser::new(args);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Version);
            }
            ArgToken::Flag {
                name: "--elf",
                inline_value,
            } => {
                let val = parser.take_value("--elf", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--elf path must not be empty".to_string());
                }
                elf_paths.push(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--a2l",
                inline_value,
            } => {
                let val = parser.take_value("--a2l", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--a2l path must not be empty".to_string());
                }
                a2l_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "-o" | "--output",
                inline_value,
            } => {
                let val = parser.take_value("--output", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--output path must not be empty".to_string());
                }
                output_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--in-place",
                inline_value,
            } => {
                ArgParser::reject_value("--in-place", inline_value)?;
                in_place = true;
            }
            ArgToken::Flag {
                name: "--check",
                inline_value,
            } => {
                ArgParser::reject_value("--check", inline_value)?;
                check = true;
            }
            ArgToken::Flag {
                name: "--strict",
                inline_value,
            } => {
                ArgParser::reject_value("--strict", inline_value)?;
                strict = true;
            }
            ArgToken::Flag {
                name: "--sync-types",
                inline_value,
            } => {
                ArgParser::reject_value("--sync-types", inline_value)?;
                sync_types = true;
            }
            ArgToken::Flag {
                name: "--no-type-check",
                inline_value,
            } => {
                ArgParser::reject_value("--no-type-check", inline_value)?;
                validate_types = false;
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                json = true;
            }
            ArgToken::Flag {
                name: "--json-out",
                inline_value,
            } => {
                let val = parser.take_value("--json-out", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--json-out path must not be empty".to_string());
                }
                json_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' (use --help for usage)"));
            }
            ArgToken::Positional(pos) => {
                return Err(format!(
                    "unexpected positional argument '{pos}' (use --elf <PATH> and --a2l <PATH>)"
                ));
            }
        }
    }

    if elf_paths.is_empty() {
        return Err("missing required --elf <PATH>".to_string());
    }
    let Some(a2l_path) = a2l_path else {
        return Err("missing required --a2l <PATH>".to_string());
    };

    if check && (output_path.is_some() || in_place) {
        return Err("--check cannot be combined with --output or --in-place".to_string());
    }
    if in_place && output_path.is_some() {
        return Err("--in-place cannot be combined with --output".to_string());
    }
    if !check && output_path.is_none() && !in_place {
        return Err("specify one of --output <PATH>, --in-place, or --check".to_string());
    }
    if check && sync_types {
        return Err("--sync-types cannot be combined with --check".to_string());
    }
    if sync_types && !validate_types {
        return Err("--sync-types cannot be combined with --no-type-check".to_string());
    }

    Ok(ParseOutcome::Run(CliConfig {
        elf_paths,
        a2l_path,
        output_path,
        in_place,
        check,
        strict,
        sync_types,
        validate_types,
        json,
        json_out,
    }))
}

fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    rustauto_targets::temp_fs::write_atomic_file(path, content)
}

fn build_cli_json(cfg: &CliConfig, report_val: JsonValue) -> String {
    let mut root = match report_val {
        JsonValue::Object(map) => map,
        _ => BTreeMap::new(),
    };
    root.insert("tool".to_string(), JsonValue::String(TOOL_NAME.to_string()));
    root.insert(
        "mode".to_string(),
        JsonValue::String(if cfg.check { "check" } else { "update" }.to_string()),
    );
    if let Some(first_elf) = cfg.elf_paths.first() {
        root.insert(
            "elf".to_string(),
            JsonValue::String(first_elf.display().to_string()),
        );
    }
    root.insert(
        "elves".to_string(),
        JsonValue::Array(
            cfg.elf_paths
                .iter()
                .map(|p| JsonValue::String(p.display().to_string()))
                .collect(),
        ),
    );
    root.insert(
        "a2l".to_string(),
        JsonValue::String(cfg.a2l_path.display().to_string()),
    );
    let out_target = if cfg.in_place {
        Some(cfg.a2l_path.as_path())
    } else {
        cfg.output_path.as_deref()
    };
    if let Some(out) = out_target {
        root.insert(
            "output".to_string(),
            JsonValue::String(out.display().to_string()),
        );
    }
    JsonValue::Object(root).to_json_pretty()
}

fn run(cfg: &CliConfig) -> Result<bool, String> {
    let mut elf_buffers = Vec::with_capacity(cfg.elf_paths.len());
    for elf_path in &cfg.elf_paths {
        let bytes = fs::read(elf_path)
            .map_err(|e| format!("failed to read ELF {}: {e}", elf_path.display()))?;
        elf_buffers.push(bytes);
    }
    let elf_slices: Vec<&[u8]> = elf_buffers.iter().map(Vec::as_slice).collect();

    let opts = A2lSyncOptions {
        check_only: cfg.check,
        strict: cfg.strict,
        validate_types: cfg.validate_types,
        sync_types: cfg.sync_types,
    };

    let output = sync_a2l_file_multi_elf(&elf_slices, &cfg.a2l_path, &opts)?;

    if !cfg.check && !output.report.has_errors() {
        if cfg.in_place {
            for file_out in &output.files {
                if file_out.modified {
                    let meta = fs::symlink_metadata(&file_out.path).map_err(|e| {
                        format!(
                            "failed to inspect {} before in-place write: {e}",
                            file_out.path.display()
                        )
                    })?;
                    if meta.file_type().is_symlink() {
                        return Err(format!(
                            "refusing to overwrite symbolic link in place: {}",
                            file_out.path.display()
                        ));
                    }
                    write_file(&file_out.path, file_out.content.as_bytes())?;
                }
            }
        } else if let Some(ref dest) = cfg.output_path {
            let modified_count = output.files.iter().filter(|f| f.modified).count();
            let modified_included = output.files.iter().skip(1).any(|f| f.modified);
            if modified_count > 1 || modified_included {
                return Err(
                    "--output <PATH> cannot write updates across multiple files in an /include graph; use --in-place or --check"
                        .to_string(),
                );
            }
            if let Some(root_out) = output.files.first() {
                write_file(dest, root_out.content.as_bytes())?;
            }
        } else {
            return Err("internal error: missing output path in update mode".to_string());
        }
    }

    let json_text = if cfg.json || cfg.json_out.is_some() {
        Some(build_cli_json(cfg, output.report.to_json_value()))
    } else {
        None
    };

    if let Some(ref json_path) = cfg.json_out
        && let Some(ref text) = json_text
    {
        write_file(json_path, text.as_bytes())?;
    }

    if cfg.json {
        if let Some(ref text) = json_text {
            print!("{text}");
        }
    } else {
        for diag in &output.report.diagnostics {
            let level = match diag.severity {
                DiagnosticSeverity::Error => "error",
                DiagnosticSeverity::Warning => "warning",
            };
            let diag_file = diag.file.as_deref().unwrap_or(&cfg.a2l_path);
            eprintln!(
                "{TOOL_NAME}: {level}: {}:{}: {}",
                diag_file.display(),
                diag.line,
                diag.message
            );
        }
    }

    Ok(!output.report.has_errors())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Version) => {
            println!("{TOOL_NAME} {}", env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Run(cfg)) => match run(&cfg) {
            Ok(true) => process::exit(EXIT_OK),
            Ok(false) => process::exit(EXIT_ERROR),
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
        },
        Err(err) => {
            print_arg_error(TOOL_NAME, &err, USAGE_LINE);
            process::exit(EXIT_USAGE);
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
    fn parses_update_and_check_cli_flags() {
        assert_eq!(parse_args(&svec(&["--help"])).unwrap(), ParseOutcome::Help);
        assert_eq!(parse_args(&svec(&["-V"])).unwrap(), ParseOutcome::Version);

        let ParseOutcome::Run(cfg) = parse_args(&svec(&[
            "--elf",
            "app.elf",
            "--a2l",
            "template.a2l",
            "-o",
            "out.a2l",
            "--strict",
            "--sync-types",
            "--json",
        ]))
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(cfg.elf_paths, vec![PathBuf::from("app.elf")]);
        assert_eq!(cfg.a2l_path, PathBuf::from("template.a2l"));
        assert_eq!(cfg.output_path, Some(PathBuf::from("out.a2l")));
        assert!(cfg.strict);
        assert!(cfg.sync_types);
        assert!(cfg.json);

        let ParseOutcome::Run(multi_cfg) = parse_args(&svec(&[
            "--elf",
            "core0.elf",
            "--elf=core1.elf",
            "--a2l",
            "root.a2l",
            "--in-place",
        ]))
        .unwrap() else {
            panic!("expected Run");
        };
        assert_eq!(
            multi_cfg.elf_paths,
            vec![PathBuf::from("core0.elf"), PathBuf::from("core1.elf")]
        );
        assert!(multi_cfg.in_place);

        let ParseOutcome::Run(check_cfg) =
            parse_args(&svec(&["--elf=app.elf", "--a2l=cal.a2l", "--check"])).unwrap()
        else {
            panic!("expected Run");
        };
        assert!(check_cfg.check);
    }

    #[test]
    fn rejects_conflicting_cli_combinations() {
        assert!(parse_args(&svec(&["--elf", "a.elf", "--a2l", "b.a2l"])).is_err());
        assert!(
            parse_args(&svec(&[
                "--elf", "a.elf", "--a2l", "b.a2l", "--check", "-o", "c.a2l"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&svec(&[
                "--elf",
                "a.elf",
                "--a2l",
                "b.a2l",
                "--check",
                "--sync-types"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&svec(&[
                "--elf",
                "a.elf",
                "--a2l",
                "b.a2l",
                "--in-place",
                "-o",
                "c.a2l"
            ]))
            .is_err()
        );
    }
}
