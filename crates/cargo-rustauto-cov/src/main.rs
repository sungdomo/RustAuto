use cargo_rustauto_cov::{
    AuditManifest, CliAction, CliConfig, CoverageExportRequest, CoverageReport, ReconcileOptions,
    ReportFormat, RunnerKind, ThresholdVerdict, WaiverReport, build_cargo_mcdc,
    collect_profraw_inputs, discover_toolchain, evaluate_thresholds, export_llvm_cov_json,
    extract_profile_gdb_with_bytes, extract_profile_qemu_with_bytes,
    extract_profile_winidea_with_bytes, generate_coverage_exports_with_request,
    inspect_c_cpp_instrumentation_with_object_metadata, list_elf32_sections, load_waiver_manifests,
    parse_cli_args, reassemble_chunks, reconcile_waivers_against_llvm_json_with_options,
    render_audit_manifest_json, render_json_report, render_waiver_register_json,
    run_llvm_coverage_pipeline_multi_with_validated_objects, usage_text,
    validate_object_elf32_files_streaming, validate_runner_preflight,
};
use rustauto_targets::cli::{
    EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error, print_help, print_version,
};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

const TOOL_NAME: &str = "cargo-rustauto-cov";
const USAGE_LINE: &str = "cargo-rustauto-cov [OPTIONS]";

fn run(cfg: &CliConfig) -> Result<i32, String> {
    let mut resolved_cfg = cfg.clone();
    resolved_cfg.resolve_cargo_config();
    let cfg = &resolved_cfg;
    validate_runner_preflight(cfg)?;
    let loaded_waivers = load_waiver_manifests(&cfg.justifications)?;
    let is_build_only = cfg.runner == RunnerKind::None
        && cfg.profraw.is_empty()
        && cfg.profraw_dirs.is_empty()
        && cfg.reassemble_chunks.is_empty();
    let object_audit_metadata =
        validate_object_elf32_files_streaming(&cfg.objects, !is_build_only)?;
    let is_elf_build_only = cfg.elf.is_some() && is_build_only;
    let tc = if is_elf_build_only {
        None
    } else {
        Some(discover_toolchain(cfg.toolchain_dir.as_deref())?)
    };
    fs::create_dir_all(&cfg.out_dir)
        .map_err(|e| format!("failed to create {}: {e}", cfg.out_dir.display()))?;
    if let Some(bundle_dir) = &cfg.audit_bundle {
        fs::create_dir_all(bundle_dir)
            .map_err(|e| format!("failed to create {}: {e}", bundle_dir.display()))?;
    }

    // 1. Obtain ELF (either build with Cargo + stabilized `-C instrument-coverage=mcdc`, or reuse `--elf`).
    let elf = match &cfg.elf {
        Some(path) => path.clone(),
        None => {
            let tc = tc
                .as_ref()
                .ok_or_else(|| "internal error: toolchain not initialized".to_string())?;
            build_cargo_mcdc(cfg, tc)?
        }
    };

    // 2. Build-only mode: verify ELF32 structure and LLVM profile sections cleanly.
    if is_build_only {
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
            objects: cfg.objects.clone(),
            profraw: None,
            profdata: None,
            summary: None,
            adjusted_summary: None,
            waivers: WaiverReport {
                manifest_files: cfg.justifications.clone(),
                ..WaiverReport::default()
            },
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

    let tc = tc
        .as_ref()
        .ok_or_else(|| "internal error: toolchain not initialized".to_string())?;

    // 3. Obtain `.profraw` input(s) via explicit `--profraw`/`--profraw-dir`,
    //    chunk reassembly, QEMU GDB-RSP, remote GDB server, or winIDEA HIL.
    let mut profraw_inputs: Vec<PathBuf> = Vec::new();
    if !cfg.profraw.is_empty() || !cfg.profraw_dirs.is_empty() {
        profraw_inputs = collect_profraw_inputs(&cfg.profraw, &cfg.profraw_dirs)?;
    }
    if !cfg.reassemble_chunks.is_empty() {
        let out_p = cfg.out_dir.join("reassembled.profraw");
        reassemble_chunks(&cfg.reassemble_chunks, &out_p)?;
        profraw_inputs.push(out_p);
        profraw_inputs.sort();
        profraw_inputs.dedup();
    }
    let mut elf_bytes: Option<Vec<u8>> = None;
    if profraw_inputs.is_empty() {
        let out_p = cfg.out_dir.join("coverage.profraw");
        let bytes = fs::read(&elf).map_err(|e| format!("failed to read {}: {e}", elf.display()))?;
        match cfg.runner {
            RunnerKind::Qemu => {
                extract_profile_qemu_with_bytes(&elf, &bytes, &out_p, cfg, tc)?;
            }
            RunnerKind::Gdb => {
                extract_profile_gdb_with_bytes(&elf, &bytes, &out_p, cfg, tc)?;
            }
            RunnerKind::WinIdea => {
                extract_profile_winidea_with_bytes(&elf, &bytes, &out_p, cfg, tc)?;
            }
            RunnerKind::None => unreachable!(),
        }
        elf_bytes = Some(bytes);
        profraw_inputs.push(out_p);
    }

    // 4. Validate all `.profraw` v10 headers, merge via `llvm-profdata`, and evaluate MC/DC.
    let artifact_dir = cfg.audit_bundle.as_deref().unwrap_or(&cfg.out_dir);
    let profdata = artifact_dir.join("coverage.profdata");
    let (summary, raw_report) = run_llvm_coverage_pipeline_multi_with_validated_objects(
        &elf,
        &cfg.objects,
        &profraw_inputs,
        &profdata,
        &cfg.ignore_filename_regex,
        tc,
    )?;

    let (adjusted_summary, waiver_report, prefetched_llvm_json) = if loaded_waivers.is_empty() {
        (
            summary.clone(),
            WaiverReport {
                manifest_files: cfg.justifications.clone(),
                ..WaiverReport::default()
            },
            None,
        )
    } else {
        let llvm_json = export_llvm_cov_json(
            &elf,
            &cfg.objects,
            &profdata,
            &cfg.ignore_filename_regex,
            tc,
        )?;
        let (adj, wrep) = reconcile_waivers_against_llvm_json_with_options(
            &loaded_waivers,
            &llvm_json,
            &summary,
            &cfg.justifications,
            &ReconcileOptions {
                allow_unverified_offline_anchors: cfg.allow_unverified_offline_anchors,
            },
        )?;
        (adj, wrep, Some(llvm_json))
    };

    let verdict = evaluate_thresholds(&adjusted_summary, &cfg.thresholds);

    // 5. Generate requested export formats (HTML truth tables, LCOV, LLVM JSON, Cobertura XML).
    let effective_formats: Vec<ReportFormat> =
        if cfg.formats.is_empty() && cfg.audit_bundle.is_some() {
            ReportFormat::ALL.to_vec()
        } else {
            cfg.formats.clone()
        };
    let mut artifacts = generate_coverage_exports_with_request(&CoverageExportRequest {
        elf: &elf,
        objects: &cfg.objects,
        profdata: &profdata,
        artifact_dir,
        formats: &effective_formats,
        ignore_filename_regex: &cfg.ignore_filename_regex,
        tc,
        prefetched_llvm_json: prefetched_llvm_json.as_deref(),
    })?;

    // 6. Inspect C/C++ instrumentation status and write ISO 26262-6 audit bundle manifest
    //    when `--audit-bundle <dir>` is set.
    let c_cpp_mode = if cfg.elf.is_some() {
        "external"
    } else {
        "mcdc"
    };
    let elf_slice: &[u8] = match &elf_bytes {
        Some(bytes) => bytes.as_slice(),
        None => {
            elf_bytes = fs::read(&elf).ok();
            elf_bytes.as_deref().unwrap_or(&[])
        }
    };
    let c_cpp_instrumentation = inspect_c_cpp_instrumentation_with_object_metadata(
        elf_slice,
        &object_audit_metadata,
        Some(&raw_report),
        c_cpp_mode,
    );
    if let Some(warning) = &c_cpp_instrumentation.warning {
        eprintln!("[cargo-rustauto-cov] WARNING: {warning}");
    }

    if let Some(bundle_dir) = &cfg.audit_bundle {
        let target_profile = cfg
            .resolve_profile()
            .map(|p| p.name.to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let waiver_register_path = bundle_dir.join("waiver-register.json");
        let waiver_register_json =
            render_waiver_register_json(&cfg.target, &summary, &adjusted_summary, &waiver_report);
        fs::write(&waiver_register_path, waiver_register_json)
            .map_err(|e| format!("failed to write {}: {e}", waiver_register_path.display()))?;
        artifacts.waiver_register = Some(waiver_register_path);

        let manifest = AuditManifest {
            target: cfg.target.clone(),
            target_profile,
            runner: cfg.runner,
            elf: elf.clone(),
            objects: cfg.objects.clone(),
            profraw_inputs: profraw_inputs.clone(),
            profdata: profdata.clone(),
            artifacts,
            c_cpp_instrumentation,
            summary: summary.clone(),
            adjusted_summary: adjusted_summary.clone(),
            waivers: waiver_report.clone(),
            thresholds: cfg.thresholds.clone(),
            verdict: verdict.clone(),
        };
        let manifest_path = bundle_dir.join("audit-manifest.json");
        let manifest_json = render_audit_manifest_json(&manifest);
        fs::write(&manifest_path, manifest_json)
            .map_err(|e| format!("failed to write {}: {e}", manifest_path.display()))?;
    }

    let report = CoverageReport {
        target: cfg.target.clone(),
        runner: cfg.runner,
        elf: elf.clone(),
        objects: cfg.objects.clone(),
        profraw: profraw_inputs.first().cloned(),
        profdata: Some(profdata),
        summary: Some(summary.clone()),
        adjusted_summary: Some(adjusted_summary.clone()),
        waivers: waiver_report.clone(),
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
        let waived_total = waiver_report.waived_counts.total();
        if verdict.passed {
            if waived_total > 0 {
                match (summary.mcdc_pct, adjusted_summary.mcdc_pct) {
                    (Some(raw_v), Some(adj_v)) => println!(
                        "[cargo-rustauto-cov] PASS ({}): MC/DC = {:.2}% adjusted (raw {:.2}%, {} waived, threshold >= {:.2}%)",
                        cfg.target, adj_v, raw_v, waived_total, cfg.thresholds.min_mcdc
                    ),
                    (_, Some(adj_v)) => println!(
                        "[cargo-rustauto-cov] PASS ({}): MC/DC = {:.2}% adjusted (raw N/A, {} waived, threshold >= {:.2}%)",
                        cfg.target, adj_v, waived_total, cfg.thresholds.min_mcdc
                    ),
                    _ => println!(
                        "[cargo-rustauto-cov] PASS ({}): MC/DC = N/A ({} waived, threshold >= {:.2}%)",
                        cfg.target, waived_total, cfg.thresholds.min_mcdc
                    ),
                }
            } else {
                match summary.mcdc_pct {
                    Some(v) => println!(
                        "[cargo-rustauto-cov] PASS ({}): MC/DC = {:.2}% (threshold >= {:.2}%)",
                        cfg.target, v, cfg.thresholds.min_mcdc
                    ),
                    None => println!(
                        "[cargo-rustauto-cov] PASS ({}): MC/DC = N/A (threshold >= {:.2}%)",
                        cfg.target, cfg.thresholds.min_mcdc
                    ),
                }
            }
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
            process::exit(EXIT_ERROR);
        }
    }
}
