use cargo_rustauto_new::{
    CliAction, parse_cli_args, render_next_steps, scaffold_project, usage_text,
};
use rustauto_targets::cli::{
    EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help, print_version,
};
use std::env;
use std::process;

const TOOL_NAME: &str = "cargo-rustauto-new";
const USAGE_LINE: &str = "cargo rustauto-new <PATH> [OPTIONS]";

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_cli_args(&args) {
        Ok(CliAction::Help) => {
            print_help(&usage_text());
            process::exit(EXIT_OK);
        }
        Ok(CliAction::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(CliAction::Run(cfg)) => match scaffold_project(&cfg) {
            Ok(summary) => {
                if summary.dry_run {
                    println!(
                        "[cargo-rustauto-new] Dry-run import preview for '{}' at {} (target={}, cpu={}, board={}, cores={})",
                        summary.package_name,
                        summary.project_dir.display(),
                        summary.target_triple,
                        summary.cpu,
                        summary.board.as_str(),
                        summary.cores,
                    );
                    println!("[cargo-rustauto-new] Dry-run mode: no files were written.");
                } else {
                    println!(
                        "[cargo-rustauto-new] Created {} project '{}' at {} (target={}, cpu={}, board={}, cores={})",
                        summary.template.as_str(),
                        summary.package_name,
                        summary.project_dir.display(),
                        summary.target_triple,
                        summary.cpu,
                        summary.board.as_str(),
                        summary.cores,
                    );
                    println!(
                        "[cargo-rustauto-new] Generated {} file(s).",
                        summary.written_files.len()
                    );
                }
                for warning in &summary.warnings {
                    println!("[cargo-rustauto-new] warning: {warning}");
                }
                if !summary.dry_run {
                    println!("{}", render_next_steps(&summary));
                }
                process::exit(EXIT_OK);
            }
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
        },
        Err(msg) => {
            print_arg_error(TOOL_NAME, &msg, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    }
}
