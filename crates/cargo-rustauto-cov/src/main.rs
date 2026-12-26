use cargo_rustauto_cov::{
    CliAction, CliConfig, CoverageReport, RunnerKind, ThresholdVerdict, build_cargo_mcdc,
    discover_toolchain, evaluate_thresholds, extract_profile_qemu, extract_profile_winidea,
    list_elf32_sections, parse_cli_args, reassemble_chunks, render_json_report,
    run_llvm_coverage_pipeline, usage_text,
};
use rustauto_targets::cli::{EXIT_OK, EXIT_USAGE, print_arg_error, print_help, print_version};
use std::env;
use std::fs;
use std::process;

const TOOL_NAME: &str = "cargo-rustauto-cov";
const USAGE_LINE: &str = "cargo-rustauto-cov [OPTIONS]";

fn run(cfg: &CliConfig) -> Result<i32, String> {
    let tc = discover_toolchain(cfg.toolchain_dir.as_deref());
    fs::create_dir_all(&cfg.out_dir)
        .map_err(|e| format!("failed to create {}: {e}", cfg.out_dir.display()))?;

    // 1. Obtain ELF (either build with Cargo + stabilized `-C instrument-coverage=mcdc`, or reuse `--elf`).
    let elf = match &cfg.elf {
        Some(path) => path.clone(),
        None => build_cargo_mcdc(cfg, &tc)?,
    };

    // 2. Build-only mode: verify ELF32 structure and LLVM profile sections cleanly.
    if cfg.runner == RunnerKind::None && cfg.profraw.is_none() && cfg.reassemble_chunks.is_empty() {
        let bytes = fs::read(&elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
        let sections = list_elf32_sections(&bytes)?;
        let required = [
            "__llvm_prf_names",
            "__llvm_prf_data",
            "__llvm_prf_cnts",
            "__llvm_prf_bits",
        ];
        let missing: Vec<String> = required
            .iter()
            .filter(|&&sec| !sections.iter().any(|s| s == sec))
            .map(|s| format!("missing LLVM profile section '{s}' in {}", elf.display()))
            .collect();
        let verdict = ThresholdVerdict {
            passed: missing.is_empty(),
            failures: missing,
        };
        let report = CoverageReport {
            target: cfg.target.clone(),
            runner: cfg.runner,
            elf: elf.clone(),
            profraw: None,
            profdata: None,
            summary: None,
            thresholds: cfg.thresholds.clone(),
            verdict: verdict.clone(),
            raw_report: None,
        };
        let json = render_json_report(&report);
        if let Some(out) = &cfg.json_out {
            fs::write(out, &json).map_err(|e| format!("failed to write {}: {e}", out.display()))?;
        }
        if cfg.json_stdout {
            print!("{json}");
        } else if verdict.passed {
            println!(
                "[cargo-rustauto-cov] BUILD PASS ({}): {} (all __llvm_prf_* sections present)",
                cfg.target,
                elf.display()
            );
        } else {
            for f in &verdict.failures {
                eprintln!("[cargo-rustauto-cov] FAIL: {f}");
            }
        }
        return Ok(if verdict.passed { 0 } else { 1 });
    }

    // 3. Obtain `.profraw` via existing file, chunk reassembly, QEMU GDB-RSP, or winIDEA HIL.
    let profraw = if let Some(p) = &cfg.profraw {
        p.clone()
    } else if !cfg.reassemble_chunks.is_empty() {
        let out_p = cfg.out_dir.join("reassembled.profraw");
        reassemble_chunks(&cfg.reassemble_chunks, &out_p)?;
        out_p
    } else {
        let out_p = cfg.out_dir.join("coverage.profraw");
        match cfg.runner {
            RunnerKind::Qemu => {
                extract_profile_qemu(&elf, &out_p, cfg, &tc)?;
            }
            RunnerKind::WinIdea => {
                extract_profile_winidea(&elf, &out_p, cfg, &tc)?;
            }
            RunnerKind::None => unreachable!(),
        }
        out_p
    };

    // 4. Merge via `llvm-profdata` and evaluate MC/DC via `llvm-cov report --show-mcdc-summary`.
    let profdata = cfg.out_dir.join("coverage.profdata");
    let (summary, raw_report) =
        run_llvm_coverage_pipeline(&elf, &profraw, &profdata, &cfg.ignore_filename_regex, &tc)?;
    let verdict = evaluate_thresholds(&summary, &cfg.thresholds);

    let report = CoverageReport {
        target: cfg.target.clone(),
        runner: cfg.runner,
        elf: elf.clone(),
        profraw: Some(profraw),
        profdata: Some(profdata),
        summary: Some(summary.clone()),
        thresholds: cfg.thresholds.clone(),
        verdict: verdict.clone(),
        raw_report: Some(raw_report.clone()),
    };

    let json = render_json_report(&report);
    if let Some(out) = &cfg.json_out {
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(out, &json).map_err(|e| format!("failed to write {}: {e}", out.display()))?;
    }

    if cfg.json_stdout {
        print!("{json}");
    } else {
        print!("{raw_report}");
        if verdict.passed {
            println!(
                "[cargo-rustauto-cov] PASS ({}): MC/DC = {:.2}% (threshold >= {:.2}%)",
                cfg.target, summary.mcdc_pct, cfg.thresholds.min_mcdc
            );
        } else {
            for f in &verdict.failures {
                eprintln!("[cargo-rustauto-cov] FAIL ({}): {f}", cfg.target);
            }
        }
    }

    Ok(if verdict.passed { 0 } else { 1 })
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let cfg = match parse_cli_args(&raw_args) {
        Ok(CliAction::Help) => {
            print_help(usage_text());
            process::exit(EXIT_OK);
        }
        Ok(CliAction::Version) => {
            print_version(TOOL_NAME, env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(CliAction::Run(cfg)) => cfg,
        Err(err) => {
            print_arg_error(TOOL_NAME, &err, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    };

    match run(&cfg) {
        Ok(code) => process::exit(code),
        Err(err) => {
            eprintln!("cargo-rustauto-cov error: {err}");
            process::exit(EXIT_USAGE);
        }
    }
}
