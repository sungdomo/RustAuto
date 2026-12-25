use rustauto_targets::{
    check_specs_against_patch, validate_rustc_args, SafetyCheckConfig, ValidationOutcome,
};
use std::env;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

fn print_usage() {
    eprintln!(
        "Usage:\n  \
         rustauto-safety-check --check-specs [--targets-dir <dir>] [--patch <path>]\n  \
         RUSTC_WRAPPER=rustauto-safety-check cargo build --target <target> ...\n  \
         rustauto-safety-check <rustc> <rustc-args...>\n\n\
         Environment variables (RUSTC_WRAPPER mode):\n  \
         RUSTAUTO_SAFETY_PROFILE=auto|debug|integration|release\n  \
         RUSTAUTO_ALLOW_NO_OVERFLOW_CHECKS=1"
    );
}

fn run_check_specs(args: &[String]) -> ExitCode {
    let mut targets_dir = PathBuf::from("targets");
    let mut patch_path = PathBuf::from("patches/rust-1.100-rustauto.patch");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--targets-dir" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("rustauto-safety-check: missing value for --targets-dir");
                    return ExitCode::FAILURE;
                };
                targets_dir = PathBuf::from(val);
                i += 2;
            }
            "--patch" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("rustauto-safety-check: missing value for --patch");
                    return ExitCode::FAILURE;
                };
                patch_path = PathBuf::from(val);
                i += 2;
            }
            other => {
                eprintln!("rustauto-safety-check: unknown option for --check-specs: {other}");
                print_usage();
                return ExitCode::FAILURE;
            }
        }
    }

    match check_specs_against_patch(&targets_dir, &patch_path) {
        Ok(checked) => {
            println!(
                "rustauto-safety-check: verified {} target spec(s) against {}: {}",
                checked.len(),
                patch_path.display(),
                checked.join(", ")
            );
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for err in errors {
                eprintln!("rustauto-safety-check: error: {err}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run_wrapper(rustc: &str, rustc_args: &[String]) -> ExitCode {
    let config = match SafetyCheckConfig::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("rustauto-safety-check: configuration error: {err}");
            return ExitCode::FAILURE;
        }
    };

    match validate_rustc_args(rustc_args, &config) {
        Ok(ValidationOutcome::Bypassed | ValidationOutcome::Passed) => {}
        Err(errors) => {
            eprintln!("rustauto-safety-check: ISO 26262-8 safety flag validation failed:");
            for err in errors {
                eprintln!("  - {err}");
            }
            return ExitCode::FAILURE;
        }
    }

    match Command::new(rustc).args(rustc_args).status() {
        Ok(status) => match status.code() {
            Some(code) => ExitCode::from(code.clamp(0, 255) as u8),
            None => ExitCode::FAILURE,
        },
        Err(err) => {
            eprintln!("rustauto-safety-check: failed to invoke '{rustc}': {err}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        print_usage();
        return ExitCode::FAILURE;
    }

    match args[0].as_str() {
        "--check-specs" => run_check_specs(&args[1..]),
        "-h" | "--help" if args.len() == 1 => {
            print_usage();
            ExitCode::SUCCESS
        }
        rustc => run_wrapper(rustc, &args[1..]),
    }
}
