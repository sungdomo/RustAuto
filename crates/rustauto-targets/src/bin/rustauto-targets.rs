use rustauto_targets::catalog::{check_repo_parity, generate_target_jsons};
use std::env;
use std::path::PathBuf;
use std::process;

fn default_repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn print_usage() {
    eprintln!("Usage: rustauto-targets <generate|check> [--root <repo_root>]");
}

fn main() {
    let mut args = env::args().skip(1);
    let Some(cmd) = args.next() else {
        print_usage();
        process::exit(2);
    };

    let mut root = default_repo_root();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                let Some(val) = args.next() else {
                    eprintln!("ERROR: --root requires a path argument");
                    process::exit(2);
                };
                root = PathBuf::from(val);
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other => {
                eprintln!("ERROR: unknown argument '{other}'");
                print_usage();
                process::exit(2);
            }
        }
    }

    match cmd.as_str() {
        "generate" => match generate_target_jsons(&root) {
            Ok(paths) => {
                for p in paths {
                    println!("[rustauto-targets] Generated {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("ERROR: {e}");
                process::exit(1);
            }
        },
        "check" => match check_repo_parity(&root) {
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
                process::exit(1);
            }
        },
        other => {
            eprintln!("ERROR: unknown subcommand '{other}'");
            print_usage();
            process::exit(2);
        }
    }
}
