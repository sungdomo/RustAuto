use crate::cli::{
    PROF_RAW_MAGIC_32, PROF_RAW_VERSION, ReportFormat, RunnerKind, ThresholdConfig, ToolchainPaths,
    parse_percentage,
};
use crate::waivers::{WaiverReport, render_waiver_report_json_object};
use rustauto_targets::json::{JsonValue, escape_json_string, parse_json};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfRawHeaderInfo {
    pub magic: u64,
    pub version: u64,
    pub num_data: u64,
    pub num_counters: u64,
    pub num_bitmap_bytes: u64,
    pub names_size: u64,
}

/// Validate an LLVM Raw Profile v10 32-bit header.
pub fn validate_profraw_v10_header(bytes: &[u8]) -> Result<ProfRawHeaderInfo, String> {
    if bytes.len() < 128 {
        return Err(format!(
            "profraw payload too small ({} bytes, need >= 128-byte v10 header)",
            bytes.len()
        ));
    }
    let u64_at = |idx: usize| -> u64 {
        let off = idx * 8;
        u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap())
    };
    let magic = u64_at(0);
    let version = u64_at(1);
    if magic != PROF_RAW_MAGIC_32 {
        return Err(format!(
            "invalid LLVM Raw Profile magic: 0x{magic:016x} (expected 0x{PROF_RAW_MAGIC_32:016x})"
        ));
    }
    if version != PROF_RAW_VERSION {
        return Err(format!(
            "unsupported LLVM Raw Profile version: {version} (expected {PROF_RAW_VERSION})"
        ));
    }
    Ok(ProfRawHeaderInfo {
        magic,
        version,
        num_data: u64_at(3),
        num_counters: u64_at(5),
        num_bitmap_bytes: u64_at(7),
        names_size: u64_at(9),
    })
}

/// Reassemble streamed `.profraw` chunks (either explicit chunk file list or a directory
/// of lexically ordered chunk files) into a single validated `.profraw` file.
pub fn reassemble_chunks(inputs: &[PathBuf], out_profraw: &Path) -> Result<usize, String> {
    let combined =
        rustauto_capture::reassemble_chunks_with_validator(inputs, Some(out_profraw), |bytes| {
            validate_profraw_v10_header(bytes).map(|_| ())
        })?;
    Ok(combined.len())
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverageSummary {
    pub region_pct: Option<f64>,
    pub function_pct: Option<f64>,
    pub line_pct: Option<f64>,
    pub branch_pct: Option<f64>,
    pub mcdc_pct: Option<f64>,
}

pub(super) fn is_report_separator_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3 && trimmed.bytes().all(|b| b == b'-')
}

/// Parse the `TOTAL` summary row from `llvm-cov report --show-mcdc-summary`.
///
/// Standard LLVM 22 `llvm-cov report --show-mcdc-summary` columns are:
/// `Regions | Missed | Cover | Functions | Missed | Executed | Lines | Missed | Cover | Branches | Missed | Cover | MC/DC Conditions | Missed | Cover`
pub fn parse_llvm_cov_report(report: &str) -> Result<CoverageSummary, String> {
    let has_separator = report.lines().any(is_report_separator_line);
    let total_line = if has_separator {
        let mut found = None;
        for line in report.lines().rev() {
            if line.trim().is_empty() {
                continue;
            }
            if is_report_separator_line(line) {
                break;
            }
            if line.split_whitespace().next() == Some("TOTAL") {
                found = Some(line);
                break;
            }
        }
        found
    } else {
        report
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .filter(|line| line.split_whitespace().next() == Some("TOTAL"))
    };

    let Some(line) = total_line else {
        return Err(format!(
            "could not find TOTAL summary row in llvm-cov report:\n{report}"
        ));
    };

    let tokens: Vec<&str> = line.split_whitespace().collect();
    // Standard LLVM 22 `llvm-cov report --show-mcdc-summary` TOTAL row has 16 tokens:
    // TOTAL + 5 triples of (Total, Missed, Cover). Cover slots are indices 3, 6, 9, 12, 15.
    if tokens.len() == 16 {
        let parse_slot = |idx: usize, label: &str| -> Result<Option<f64>, String> {
            let tok = tokens[idx];
            if tok == "-" {
                return Ok(None);
            }
            let num_s = tok.strip_suffix('%').ok_or_else(|| {
                format!("unexpected {label} value '{tok}' in TOTAL row:\n{report}")
            })?;
            parse_percentage(num_s, "llvm-cov TOTAL percentage").map(Some)
        };
        let region_pct = parse_slot(3, "region")?;
        let function_pct = parse_slot(6, "function")?;
        let line_pct = parse_slot(9, "line")?;
        let branch_pct = parse_slot(12, "branch")?;
        let mcdc_pct = parse_slot(15, "MC/DC")?;
        return Ok(CoverageSummary {
            region_pct,
            function_pct,
            line_pct,
            branch_pct,
            mcdc_pct,
        });
    }

    let mut pcts: Vec<f64> = Vec::new();
    for tok in &tokens[1..] {
        if tok == &"-" {
            continue;
        }
        if let Some(num_s) = tok.strip_suffix('%') {
            let v = parse_percentage(num_s, "llvm-cov TOTAL percentage")?;
            pcts.push(v);
        }
    }
    if pcts.is_empty() {
        return Err(format!("TOTAL row has no percentages:\n{report}"));
    }
    let mcdc_pct = if tokens.last().copied() == Some("-") {
        None
    } else {
        Some(*pcts.last().unwrap())
    };
    let (region_pct, function_pct, line_pct, branch_pct) = if mcdc_pct.is_none() {
        (
            pcts.first().copied(),
            pcts.get(1).copied(),
            pcts.get(2).copied(),
            pcts.get(3).copied(),
        )
    } else if pcts.len() >= 5 {
        (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), Some(pcts[3]))
    } else if pcts.len() == 4 {
        (Some(pcts[0]), Some(pcts[1]), Some(pcts[2]), None)
    } else {
        (None, None, None, None)
    };
    Ok(CoverageSummary {
        region_pct,
        function_pct,
        line_pct,
        branch_pct,
        mcdc_pct,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThresholdVerdict {
    pub passed: bool,
    pub failures: Vec<String>,
}

pub(super) fn check_threshold(
    metric: &str,
    actual: Option<f64>,
    threshold: f64,
    failures: &mut Vec<String>,
) {
    match actual {
        Some(val) if !(val.is_finite() && threshold.is_finite() && val + 1e-9 >= threshold) => {
            if !val.is_finite() || !threshold.is_finite() {
                failures.push(format!(
                    "{metric} coverage evaluation failed due to non-finite value (actual={val}, threshold={threshold})"
                ));
            } else {
                failures.push(format!(
                    "{metric} coverage {val:.2}% is below required threshold {threshold:.2}%"
                ));
            }
        }
        None if !threshold.is_finite() => {
            failures.push(format!(
                "{metric} coverage unavailable and threshold is non-finite ({threshold})"
            ));
        }
        None => {
            failures.push(format!(
                "{metric} coverage unavailable (required >= {threshold:.2}%)"
            ));
        }
        Some(_) => {}
    }
}

pub fn evaluate_thresholds(
    summary: &CoverageSummary,
    thresholds: &ThresholdConfig,
) -> ThresholdVerdict {
    let mut failures = Vec::new();
    if !thresholds.min_mcdc.is_finite()
        || thresholds.min_mcdc > 0.0
        || summary.mcdc_pct.is_some_and(|v| !v.is_finite())
    {
        check_threshold(
            "MC/DC",
            summary.mcdc_pct,
            thresholds.min_mcdc,
            &mut failures,
        );
    }
    if let Some(min_br) = thresholds.min_branch {
        check_threshold("Branch", summary.branch_pct, min_br, &mut failures);
    }
    if let Some(min_ln) = thresholds.min_line {
        check_threshold("Line", summary.line_pct, min_ln, &mut failures);
    }
    ThresholdVerdict {
        passed: failures.is_empty(),
        failures,
    }
}

/// Collect `.profraw` inputs from explicit `--profraw` files and `--profraw-dir`
/// directories in deterministic lexical order, failing if any `--profraw-dir`
/// cannot be read or contains zero `.profraw` files.
pub fn collect_profraw_inputs(
    explicit_files: &[PathBuf],
    dirs: &[PathBuf],
) -> Result<Vec<PathBuf>, String> {
    let mut collected = Vec::new();
    for dir in dirs {
        let entries = fs::read_dir(dir)
            .map_err(|e| format!("failed to read --profraw-dir '{}': {e}", dir.display()))?;
        let mut dir_files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| {
                format!(
                    "failed to iterate entry in --profraw-dir '{}': {e}",
                    dir.display()
                )
            })?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("profraw") {
                dir_files.push(path);
            }
        }
        if dir_files.is_empty() {
            return Err(format!(
                "no .profraw files found in --profraw-dir '{}'",
                dir.display()
            ));
        }
        dir_files.sort();
        collected.extend(dir_files);
    }

    collected.extend(explicit_files.iter().cloned());
    collected.sort();
    collected.dedup();
    Ok(collected)
}

/// Validate every `.profraw` file's LLVM Raw Profile v10 header before invoking `llvm-profdata`.
pub fn validate_profraw_files(files: &[PathBuf]) -> Result<Vec<ProfRawHeaderInfo>, String> {
    if files.is_empty() {
        return Err("no .profraw input files provided".to_string());
    }
    let mut infos = Vec::with_capacity(files.len());
    for path in files {
        let mut file = fs::File::open(path)
            .map_err(|e| format!("failed to read .profraw '{}': {e}", path.display()))?;
        let mut header = [0u8; 128];
        let mut read_len = 0usize;
        while read_len < header.len() {
            match file.read(&mut header[read_len..]) {
                Ok(0) => break,
                Ok(n) => read_len += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    return Err(format!("failed to read .profraw '{}': {e}", path.display()));
                }
            }
        }
        let info = validate_profraw_v10_header(&header[..read_len])
            .map_err(|e| format!("invalid .profraw '{}': {e}", path.display()))?;
        infos.push(info);
    }
    Ok(infos)
}

/// Pre-extracted C/C++ instrumentation audit metadata for a validated ELF32 binary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Elf32CCppAuditMetadata {
    pub c_cpp_units: Vec<String>,
    pub has_covmap_section: bool,
}

/// Validate every `--object` path once in a streaming loop, reading one file at a time,
/// validating its ELF32 header and section table, optionally extracting C/C++ audit metadata,
/// and dropping each raw byte buffer before reading the next object.
pub fn validate_object_elf32_files_streaming(
    objects: &[PathBuf],
    collect_audit_metadata: bool,
) -> Result<Vec<Elf32CCppAuditMetadata>, String> {
    let mut metadata = if collect_audit_metadata {
        Vec::with_capacity(objects.len())
    } else {
        Vec::new()
    };
    for path in objects {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read --object '{}': {e}", path.display()))?;
        let (hdr, _) = rustauto_elf::parse_elf32(&bytes)
            .map_err(|e| format!("invalid ELF32 --object '{}': {e}", path.display()))?;
        let obj_meta = if hdr.e_shnum > 0 {
            let sections = rustauto_elf::parse_elf32_sections(&bytes, &hdr).map_err(|e| {
                format!(
                    "invalid ELF32 sections in --object '{}': {e}",
                    path.display()
                )
            })?;
            if collect_audit_metadata {
                extract_elf32_c_cpp_audit_metadata_from_sections(&bytes, &sections)
            } else {
                Elf32CCppAuditMetadata::default()
            }
        } else {
            Elf32CCppAuditMetadata::default()
        };
        if collect_audit_metadata {
            metadata.push(obj_meta);
        }
    }
    Ok(metadata)
}

/// Validate that every `--object` path exists and is a structurally valid ELF32 binary
/// before invoking `llvm-cov`. Returns the loaded ELF byte buffers for reuse.
pub fn validate_object_elf32_files(objects: &[PathBuf]) -> Result<Vec<Vec<u8>>, String> {
    let mut loaded = Vec::with_capacity(objects.len());
    for path in objects {
        let bytes = fs::read(path)
            .map_err(|e| format!("failed to read --object '{}': {e}", path.display()))?;
        let (hdr, _) = rustauto_elf::parse_elf32(&bytes)
            .map_err(|e| format!("invalid ELF32 --object '{}': {e}", path.display()))?;
        if hdr.e_shnum > 0 {
            rustauto_elf::parse_elf32_sections(&bytes, &hdr).map_err(|e| {
                format!(
                    "invalid ELF32 sections in --object '{}': {e}",
                    path.display()
                )
            })?;
        }
        loaded.push(bytes);
    }
    Ok(loaded)
}

/// Run the `llvm-profdata` merge and `llvm-cov report` pipeline assuming `objects`
/// have already been validated by the caller.
pub fn run_llvm_coverage_pipeline_multi_with_validated_objects(
    elf: &Path,
    objects: &[PathBuf],
    profraws: &[PathBuf],
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    validate_profraw_files(profraws)?;
    if let Some(parent) = profdata.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
    }

    let mut merge_cmd = Command::new(&tc.llvm_profdata);
    merge_cmd.args(["merge", "-sparse"]);
    for p in profraws {
        merge_cmd.arg(p);
    }
    merge_cmd.arg("-o").arg(profdata);
    let merge = merge_cmd
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_profdata.display()))?;
    if !merge.status.success() {
        return Err(format!(
            "llvm-profdata merge failed:\n{}",
            String::from_utf8_lossy(&merge.stderr)
        ));
    }

    let mut rep_cmd = Command::new(&tc.llvm_cov);
    rep_cmd.arg("report").arg(elf);
    for obj in objects {
        rep_cmd.arg("-object").arg(obj);
    }
    rep_cmd
        .arg(format!("-instr-profile={}", profdata.display()))
        .arg("--show-mcdc-summary");
    for re in ignore_filename_regex {
        rep_cmd.arg(format!("--ignore-filename-regex={re}"));
    }
    let rep = rep_cmd
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
    if !rep.status.success() {
        return Err(format!(
            "llvm-cov report failed:\n{}",
            String::from_utf8_lossy(&rep.stderr)
        ));
    }
    let report_text = String::from_utf8_lossy(&rep.stdout).into_owned();
    let summary = parse_llvm_cov_report(&report_text)?;
    Ok((summary, report_text))
}

pub fn run_llvm_coverage_pipeline_multi_with_objects(
    elf: &Path,
    objects: &[PathBuf],
    profraws: &[PathBuf],
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    validate_object_elf32_files_streaming(objects, false)?;
    run_llvm_coverage_pipeline_multi_with_validated_objects(
        elf,
        objects,
        profraws,
        profdata,
        ignore_filename_regex,
        tc,
    )
}

pub fn run_llvm_coverage_pipeline_multi(
    elf: &Path,
    profraws: &[PathBuf],
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    run_llvm_coverage_pipeline_multi_with_objects(
        elf,
        &[],
        profraws,
        profdata,
        ignore_filename_regex,
        tc,
    )
}

pub fn run_llvm_coverage_pipeline(
    elf: &Path,
    profraw: &Path,
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<(CoverageSummary, String), String> {
    run_llvm_coverage_pipeline_multi(
        elf,
        &[profraw.to_path_buf()],
        profdata,
        ignore_filename_regex,
        tc,
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeneratedArtifacts {
    pub html: Option<PathBuf>,
    pub lcov: Option<PathBuf>,
    pub llvm_json: Option<PathBuf>,
    pub cobertura: Option<PathBuf>,
    pub waiver_register: Option<PathBuf>,
}

/// Export machine-readable LLVM JSON coverage data (`llvm-cov export --format=text`).
pub fn export_llvm_cov_json(
    elf: &Path,
    objects: &[PathBuf],
    profdata: &Path,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<String, String> {
    run_llvm_cov_export(elf, objects, profdata, "text", ignore_filename_regex, tc)
}

pub(super) fn run_llvm_cov_export(
    elf: &Path,
    objects: &[PathBuf],
    profdata: &Path,
    format: &str,
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<String, String> {
    let mut cmd = Command::new(&tc.llvm_cov);
    cmd.arg("export").arg(elf);
    for obj in objects {
        cmd.arg("-object").arg(obj);
    }
    cmd.arg(format!("-instr-profile={}", profdata.display()))
        .arg(format!("--format={format}"));
    for re in ignore_filename_regex {
        cmd.arg(format!("--ignore-filename-regex={re}"));
    }
    let out = cmd
        .output()
        .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
    if !out.status.success() {
        return Err(format!(
            "llvm-cov export --format={format} failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parameters for generating coverage report exports from a merged `.profdata` file.
pub struct CoverageExportRequest<'a> {
    pub elf: &'a Path,
    pub objects: &'a [PathBuf],
    pub profdata: &'a Path,
    pub artifact_dir: &'a Path,
    pub formats: &'a [ReportFormat],
    pub ignore_filename_regex: &'a [String],
    pub tc: &'a ToolchainPaths,
    pub prefetched_llvm_json: Option<&'a str>,
}

/// Generate requested coverage report exports (`html`, `lcov`, `llvm-json`, `cobertura`)
/// into `artifact_dir`, aggregating across `elf` and pre-validated `objects`.
pub fn generate_coverage_exports_with_validated_objects(
    elf: &Path,
    objects: &[PathBuf],
    profdata: &Path,
    artifact_dir: &Path,
    formats: &[ReportFormat],
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<GeneratedArtifacts, String> {
    generate_coverage_exports_with_request(&CoverageExportRequest {
        elf,
        objects,
        profdata,
        artifact_dir,
        formats,
        ignore_filename_regex,
        tc,
        prefetched_llvm_json: None,
    })
}

/// Generate requested coverage report exports (`html`, `lcov`, `llvm-json`, `cobertura`)
/// using a [`CoverageExportRequest`], optionally reusing a pre-fetched
/// `llvm-cov export --format=text` payload.
pub fn generate_coverage_exports_with_request(
    req: &CoverageExportRequest<'_>,
) -> Result<GeneratedArtifacts, String> {
    let elf = req.elf;
    let objects = req.objects;
    let profdata = req.profdata;
    let artifact_dir = req.artifact_dir;
    let formats = req.formats;
    let ignore_filename_regex = req.ignore_filename_regex;
    let tc = req.tc;
    let prefetched_llvm_json = req.prefetched_llvm_json;
    if formats.is_empty() {
        return Ok(GeneratedArtifacts::default());
    }
    fs::create_dir_all(artifact_dir)
        .map_err(|e| format!("failed to create {}: {e}", artifact_dir.display()))?;

    let mut want_html = false;
    let mut want_lcov = false;
    let mut want_llvm_json = false;
    let mut want_cobertura = false;
    for &fmt in formats {
        match fmt {
            ReportFormat::Html => want_html = true,
            ReportFormat::Lcov => want_lcov = true,
            ReportFormat::LlvmJson => want_llvm_json = true,
            ReportFormat::Cobertura => want_cobertura = true,
        }
    }
    let want_text = want_llvm_json || want_cobertura;

    let (html_res, lcov_res, text_res) = thread::scope(|scope| {
        let html_handle = want_html.then(|| {
            scope.spawn(move || -> Result<PathBuf, String> {
                let html_dir = artifact_dir.join("html");
                fs::create_dir_all(&html_dir)
                    .map_err(|e| format!("failed to create {}: {e}", html_dir.display()))?;
                let mut cmd = Command::new(&tc.llvm_cov);
                cmd.arg("show").arg(elf);
                for obj in objects {
                    cmd.arg("-object").arg(obj);
                }
                cmd.arg(format!("-instr-profile={}", profdata.display()))
                    .arg("--format=html")
                    .arg("--show-mcdc")
                    .arg("--show-branches=count")
                    .arg(format!("--output-dir={}", html_dir.display()));
                for re in ignore_filename_regex {
                    cmd.arg(format!("--ignore-filename-regex={re}"));
                }
                let out = cmd
                    .output()
                    .map_err(|e| format!("failed to spawn {}: {e}", tc.llvm_cov.display()))?;
                if !out.status.success() {
                    return Err(format!(
                        "llvm-cov show --format=html failed:\n{}",
                        String::from_utf8_lossy(&out.stderr)
                    ));
                }
                Ok(html_dir.join("index.html"))
            })
        });

        let lcov_handle = want_lcov.then(|| {
            scope.spawn(move || -> Result<PathBuf, String> {
                let lcov_text =
                    run_llvm_cov_export(elf, objects, profdata, "lcov", ignore_filename_regex, tc)?;
                let lcov_path = artifact_dir.join("coverage.info");
                fs::write(&lcov_path, lcov_text)
                    .map_err(|e| format!("failed to write {}: {e}", lcov_path.display()))?;
                Ok(lcov_path)
            })
        });

        let text_handle = want_text.then(|| {
            scope.spawn(
                move || -> Result<(Option<PathBuf>, Option<PathBuf>), String> {
                    let owned_json;
                    let llvm_json: &str = match prefetched_llvm_json {
                        Some(existing) => existing,
                        None => {
                            owned_json = run_llvm_cov_export(
                                elf,
                                objects,
                                profdata,
                                "text",
                                ignore_filename_regex,
                                tc,
                            )?;
                            owned_json.as_str()
                        }
                    };
                    let llvm_json_path = if want_llvm_json {
                        let json_path = artifact_dir.join("coverage.llvm.json");
                        fs::write(&json_path, llvm_json)
                            .map_err(|e| format!("failed to write {}: {e}", json_path.display()))?;
                        Some(json_path)
                    } else {
                        None
                    };
                    let cobertura_path = if want_cobertura {
                        let xml = llvm_json_to_cobertura_xml(llvm_json)?;
                        let xml_path = artifact_dir.join("cobertura.xml");
                        fs::write(&xml_path, xml)
                            .map_err(|e| format!("failed to write {}: {e}", xml_path.display()))?;
                        Some(xml_path)
                    } else {
                        None
                    };
                    Ok((llvm_json_path, cobertura_path))
                },
            )
        });

        let html_res = html_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov html export thread panicked".to_string()))
        });
        let lcov_res = lcov_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov lcov export thread panicked".to_string()))
        });
        let text_res = text_handle.map(|h| {
            h.join()
                .unwrap_or_else(|_| Err("llvm-cov text export thread panicked".to_string()))
        });

        (html_res, lcov_res, text_res)
    });

    let mut artifacts = GeneratedArtifacts::default();
    if let Some(res) = html_res {
        artifacts.html = Some(res?);
    }
    if let Some(res) = lcov_res {
        artifacts.lcov = Some(res?);
    }
    if let Some(res) = text_res {
        let (llvm_json, cobertura) = res?;
        artifacts.llvm_json = llvm_json;
        artifacts.cobertura = cobertura;
    }

    Ok(artifacts)
}

/// Generate requested coverage report exports (`html`, `lcov`, `llvm-json`, `cobertura`)
/// into `artifact_dir`, aggregating across `elf` and any additional `objects`.
pub fn generate_coverage_exports_with_objects(
    elf: &Path,
    objects: &[PathBuf],
    profdata: &Path,
    artifact_dir: &Path,
    formats: &[ReportFormat],
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<GeneratedArtifacts, String> {
    if formats.is_empty() {
        return Ok(GeneratedArtifacts::default());
    }
    validate_object_elf32_files_streaming(objects, false)?;
    generate_coverage_exports_with_validated_objects(
        elf,
        objects,
        profdata,
        artifact_dir,
        formats,
        ignore_filename_regex,
        tc,
    )
}

/// Generate requested coverage report exports (`html`, `lcov`, `llvm-json`, `cobertura`)
/// into `artifact_dir`.
pub fn generate_coverage_exports(
    elf: &Path,
    profdata: &Path,
    artifact_dir: &Path,
    formats: &[ReportFormat],
    ignore_filename_regex: &[String],
    tc: &ToolchainPaths,
) -> Result<GeneratedArtifacts, String> {
    generate_coverage_exports_with_objects(
        elf,
        &[],
        profdata,
        artifact_dir,
        formats,
        ignore_filename_regex,
        tc,
    )
}

pub(super) fn escape_xml_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub(super) fn fmt_rate(covered: u64, valid: u64) -> String {
    if valid == 0 {
        return "0.000000".to_string();
    }
    let rate = (covered as f64) / (valid as f64);
    let normalized = if !rate.is_finite() || rate <= 0.0 {
        0.0
    } else if rate >= 1.0 {
        1.0
    } else {
        rate
    };
    format!("{normalized:.6}")
}

pub(super) fn json_flag_truthy(val: &JsonValue) -> bool {
    val.as_bool()
        .or_else(|| val.as_u64().map(|n| n != 0))
        .unwrap_or(false)
}

pub(super) fn extract_metric_counts(
    summary: &BTreeMap<String, JsonValue>,
    key: &str,
) -> (u64, u64) {
    let Some(obj) = summary.get(key).and_then(JsonValue::as_object) else {
        return (0, 0);
    };
    let count = obj.get("count").and_then(JsonValue::as_u64).unwrap_or(0);
    let covered = obj.get("covered").and_then(JsonValue::as_u64).unwrap_or(0);
    (covered, count)
}

struct CoberturaFileData {
    filename: String,
    class_name: String,
    lines_covered: u64,
    lines_valid: u64,
    branches_covered: u64,
    branches_valid: u64,
    line_hits: BTreeMap<u64, u64>,
    line_branches: BTreeMap<u64, (u64, u64)>,
}

/// Translate an LLVM 22 `llvm-cov export --format=text` JSON payload into
/// well-formed Cobertura XML using pure Rust and zero external dependencies.
pub fn llvm_json_to_cobertura_xml(llvm_json: &str) -> Result<String, String> {
    let root =
        parse_json(llvm_json).map_err(|e| format!("failed to parse LLVM JSON export: {e}"))?;
    let root_obj = root
        .as_object()
        .ok_or_else(|| "LLVM JSON export root must be a JSON object".to_string())?;
    let data_arr = root_obj
        .get("data")
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "LLVM JSON export missing 'data' array".to_string())?;

    let mut total_lines_covered = 0u64;
    let mut total_lines_valid = 0u64;
    let mut total_branches_covered = 0u64;
    let mut total_branches_valid = 0u64;
    let mut has_totals = false;

    let mut packages: BTreeMap<String, Vec<CoberturaFileData>> = BTreeMap::new();

    for entry in data_arr {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        if let Some(totals) = entry_obj.get("totals").and_then(JsonValue::as_object) {
            has_totals = true;
            let (lc, lv) = extract_metric_counts(totals, "lines");
            let (bc, bv) = extract_metric_counts(totals, "branches");
            total_lines_covered = total_lines_covered.saturating_add(lc);
            total_lines_valid = total_lines_valid.saturating_add(lv);
            total_branches_covered = total_branches_covered.saturating_add(bc);
            total_branches_valid = total_branches_valid.saturating_add(bv);
        }

        let Some(files) = entry_obj.get("files").and_then(JsonValue::as_array) else {
            continue;
        };
        for file_val in files {
            let Some(file_obj) = file_val.as_object() else {
                continue;
            };
            let Some(filename) = file_obj.get("filename").and_then(JsonValue::as_str) else {
                continue;
            };

            let mut line_hits: BTreeMap<u64, u64> = BTreeMap::new();
            if let Some(segments) = file_obj.get("segments").and_then(JsonValue::as_array) {
                for seg in segments {
                    let Some(arr) = seg.as_array() else {
                        continue;
                    };
                    if arr.len() < 6 {
                        continue;
                    }
                    let Some(line) = arr[0].as_u64() else {
                        continue;
                    };
                    let count = arr[2].as_u64().unwrap_or(0);
                    let has_count = json_flag_truthy(&arr[3]);
                    let is_gap = json_flag_truthy(&arr[5]);
                    if has_count && !is_gap && line > 0 {
                        line_hits
                            .entry(line)
                            .and_modify(|h| *h = (*h).max(count))
                            .or_insert(count);
                    }
                }
            }

            let mut line_branches: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
            if let Some(branches) = file_obj.get("branches").and_then(JsonValue::as_array) {
                for br in branches {
                    let Some(arr) = br.as_array() else {
                        continue;
                    };
                    if arr.len() < 6 {
                        continue;
                    }
                    let Some(line) = arr[0].as_u64() else {
                        continue;
                    };
                    let true_cnt = arr[4].as_u64().unwrap_or(0);
                    let false_cnt = arr[5].as_u64().unwrap_or(0);
                    let covered = u64::from(true_cnt > 0) + u64::from(false_cnt > 0);
                    if line > 0 {
                        line_branches
                            .entry(line)
                            .and_modify(|(c, v)| {
                                *c = c.saturating_add(covered);
                                *v = v.saturating_add(2);
                            })
                            .or_insert((covered, 2));
                        line_hits
                            .entry(line)
                            .or_insert_with(|| true_cnt.saturating_add(false_cnt));
                    }
                }
            }

            let (lines_covered, lines_valid, branches_covered, branches_valid) =
                if let Some(summary) = file_obj.get("summary").and_then(JsonValue::as_object) {
                    let (lc, lv) = extract_metric_counts(summary, "lines");
                    let (bc, bv) = extract_metric_counts(summary, "branches");
                    (lc, lv, bc, bv)
                } else {
                    let lv = line_hits.len() as u64;
                    let lc = line_hits.values().filter(|&&h| h > 0).count() as u64;
                    let (bc, bv) = line_branches
                        .values()
                        .fold((0u64, 0u64), |(ac, av), &(c, v)| {
                            (ac.saturating_add(c), av.saturating_add(v))
                        });
                    (lc, lv, bc, bv)
                };

            let path = Path::new(filename);
            let pkg_name = path
                .parent()
                .and_then(|p| p.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(".")
                .to_string();
            let class_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(filename)
                .to_string();

            packages
                .entry(pkg_name)
                .or_default()
                .push(CoberturaFileData {
                    filename: filename.to_string(),
                    class_name,
                    lines_covered,
                    lines_valid,
                    branches_covered,
                    branches_valid,
                    line_hits,
                    line_branches,
                });
        }
    }

    if !has_totals {
        for files in packages.values() {
            for f in files {
                total_lines_covered = total_lines_covered.saturating_add(f.lines_covered);
                total_lines_valid = total_lines_valid.saturating_add(f.lines_valid);
                total_branches_covered = total_branches_covered.saturating_add(f.branches_covered);
                total_branches_valid = total_branches_valid.saturating_add(f.branches_valid);
            }
        }
    }

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<!DOCTYPE coverage SYSTEM \"http://cobertura.sourceforge.net/xml/coverage-04.dtd\">\n",
    );
    xml.push_str(&format!(
        "<coverage line-rate=\"{}\" branch-rate=\"{}\" lines-covered=\"{}\" lines-valid=\"{}\" branches-covered=\"{}\" branches-valid=\"{}\" complexity=\"0\" version=\"1.9\" timestamp=\"0\">\n",
        fmt_rate(total_lines_covered, total_lines_valid),
        fmt_rate(total_branches_covered, total_branches_valid),
        total_lines_covered,
        total_lines_valid,
        total_branches_covered,
        total_branches_valid,
    ));
    xml.push_str("  <sources>\n    <source>.</source>\n  </sources>\n");
    xml.push_str("  <packages>\n");

    for (pkg_name, mut files) in packages {
        files.sort_by(|a, b| a.filename.cmp(&b.filename));
        let (pkg_lc, pkg_lv, pkg_bc, pkg_bv) =
            files.iter().fold((0u64, 0u64, 0u64, 0u64), |acc, f| {
                (
                    acc.0.saturating_add(f.lines_covered),
                    acc.1.saturating_add(f.lines_valid),
                    acc.2.saturating_add(f.branches_covered),
                    acc.3.saturating_add(f.branches_valid),
                )
            });
        xml.push_str(&format!(
            "    <package name=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" complexity=\"0\">\n",
            escape_xml_attr(&pkg_name),
            fmt_rate(pkg_lc, pkg_lv),
            fmt_rate(pkg_bc, pkg_bv),
        ));
        xml.push_str("      <classes>\n");
        for f in &files {
            xml.push_str(&format!(
                "        <class name=\"{}\" filename=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" complexity=\"0\">\n",
                escape_xml_attr(&f.class_name),
                escape_xml_attr(&f.filename),
                fmt_rate(f.lines_covered, f.lines_valid),
                fmt_rate(f.branches_covered, f.branches_valid),
            ));
            xml.push_str("          <methods/>\n");
            xml.push_str("          <lines>\n");
            for (&line_no, &hits) in &f.line_hits {
                if let Some(&(bc, bv)) = f.line_branches.get(&line_no) {
                    let pct = if bv == 0 {
                        0u64
                    } else {
                        ((bc as f64 / bv as f64) * 100.0).round() as u64
                    };
                    xml.push_str(&format!(
                        "            <line number=\"{line_no}\" hits=\"{hits}\" branch=\"true\" condition-coverage=\"{pct}% ({bc}/{bv})\"/>\n"
                    ));
                } else {
                    xml.push_str(&format!(
                        "            <line number=\"{line_no}\" hits=\"{hits}\" branch=\"false\"/>\n"
                    ));
                }
            }
            xml.push_str("          </lines>\n");
            xml.push_str("        </class>\n");
        }
        xml.push_str("      </classes>\n");
        xml.push_str("    </package>\n");
    }

    xml.push_str("  </packages>\n");
    xml.push_str("</coverage>\n");
    Ok(xml)
}

pub(super) const STT_FILE: u8 = 4;

pub(super) fn is_c_cpp_source_path(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "c" | "cc" | "cpp" | "cxx"
            )
        })
}

pub(super) fn detect_elf32_c_cpp_units_from_sections(
    bytes: &[u8],
    sections: &[rustauto_elf::Elf32Shdr],
) -> Vec<String> {
    let mut units = Vec::new();
    let _ = rustauto_elf::visit_elf32_symbols(bytes, sections, |sym| {
        if sym.st_type() == STT_FILE {
            let name = String::from_utf8_lossy(sym.name);
            if is_c_cpp_source_path(&name) {
                units.push(name.into_owned());
            }
        }
        std::ops::ControlFlow::Continue(())
    });

    if units.is_empty() {
        for sh in sections {
            if sh.name != ".debug_str" || sh.sh_size == 0 {
                continue;
            }
            let off = sh.sh_offset as usize;
            let sz = sh.sh_size as usize;
            let Some(slice) = off.checked_add(sz).and_then(|end| bytes.get(off..end)) else {
                continue;
            };
            for raw in slice.split(|&b| b == 0) {
                if let Ok(s) = std::str::from_utf8(raw)
                    && is_c_cpp_source_path(s)
                {
                    units.push(s.to_string());
                }
            }
        }
    }

    units.sort();
    units.dedup();
    units
}

/// Inspect an ELF32 binary for C/C++ translation units via `.symtab` `STT_FILE`
/// symbols and (when absent) `.debug_str` filename strings.
pub fn detect_elf32_c_cpp_units(bytes: &[u8]) -> Vec<String> {
    let Ok((hdr, _)) = rustauto_elf::parse_elf32(bytes) else {
        return Vec::new();
    };
    let Ok(sections) = rustauto_elf::parse_elf32_sections(bytes, &hdr) else {
        return Vec::new();
    };
    detect_elf32_c_cpp_units_from_sections(bytes, &sections)
}

/// Extract C/C++ source filenames that have coverage rows in an `llvm-cov report` table.
pub fn extract_mapped_c_cpp_files_from_report(raw_report: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in raw_report.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("---") {
            continue;
        }
        if let Some(first_tok) = trimmed.split_whitespace().next()
            && first_tok != "Filename"
            && first_tok != "TOTAL"
            && is_c_cpp_source_path(first_tok)
        {
            files.push(first_tok.to_string());
        }
    }
    files.sort();
    files.dedup();
    files
}

/// C/C++ instrumentation audit status recorded in `audit-manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CCppInstrumentationStatus {
    pub mode: String,
    pub c_cpp_units_detected: Vec<String>,
    pub c_cpp_mapped_files: Vec<String>,
    pub missing_c_cpp_coverage: bool,
    pub warning: Option<String>,
}

impl Default for CCppInstrumentationStatus {
    fn default() -> Self {
        Self {
            mode: "mcdc".to_string(),
            c_cpp_units_detected: Vec::new(),
            c_cpp_mapped_files: Vec::new(),
            missing_c_cpp_coverage: false,
            warning: None,
        }
    }
}

fn extract_elf32_c_cpp_audit_metadata_from_sections(
    bytes: &[u8],
    sections: &[rustauto_elf::Elf32Shdr],
) -> Elf32CCppAuditMetadata {
    let c_cpp_units = detect_elf32_c_cpp_units_from_sections(bytes, sections);
    let has_covmap_section = sections
        .iter()
        .any(|sh| sh.name == "__llvm_covmap" && sh.sh_size > 0);
    Elf32CCppAuditMetadata {
        c_cpp_units,
        has_covmap_section,
    }
}

fn extract_elf32_c_cpp_audit_metadata(elf_bytes: &[u8]) -> Elf32CCppAuditMetadata {
    rustauto_elf::parse_elf32(elf_bytes)
        .ok()
        .and_then(|(hdr, _)| rustauto_elf::parse_elf32_sections(elf_bytes, &hdr).ok())
        .map(|secs| extract_elf32_c_cpp_audit_metadata_from_sections(elf_bytes, &secs))
        .unwrap_or_default()
}

fn build_c_cpp_instrumentation_status<'a>(
    metadata: impl IntoIterator<Item = &'a Elf32CCppAuditMetadata>,
    raw_report: Option<&str>,
    mode: &str,
) -> CCppInstrumentationStatus {
    let mut c_cpp_units_detected = Vec::new();
    let mut any_elf_missing_covmap = false;

    for meta in metadata {
        if !meta.c_cpp_units.is_empty() && !meta.has_covmap_section {
            any_elf_missing_covmap = true;
        }
        c_cpp_units_detected.extend(meta.c_cpp_units.iter().cloned());
    }

    c_cpp_units_detected.sort();
    c_cpp_units_detected.dedup();

    let c_cpp_mapped_files = raw_report
        .map(extract_mapped_c_cpp_files_from_report)
        .unwrap_or_default();

    let missing_c_cpp_coverage = !c_cpp_units_detected.is_empty()
        && (any_elf_missing_covmap || (raw_report.is_some() && c_cpp_mapped_files.is_empty()));

    let warning = if missing_c_cpp_coverage {
        Some(format!(
            "ELF contains {} C/C++ debug unit(s) ({}) with zero LLVM coverage mapping records",
            c_cpp_units_detected.len(),
            c_cpp_units_detected.join(", ")
        ))
    } else {
        None
    };

    CCppInstrumentationStatus {
        mode: mode.to_string(),
        c_cpp_units_detected,
        c_cpp_mapped_files,
        missing_c_cpp_coverage,
        warning,
    }
}

/// Audit whether any C/C++ debug units across the primary ELF32 binary and pre-extracted
/// `--object` audit metadata are missing LLVM coverage mapping records.
pub fn inspect_c_cpp_instrumentation_with_object_metadata(
    primary_elf_bytes: &[u8],
    object_metadata: &[Elf32CCppAuditMetadata],
    raw_report: Option<&str>,
    mode: &str,
) -> CCppInstrumentationStatus {
    let primary_meta = extract_elf32_c_cpp_audit_metadata(primary_elf_bytes);
    build_c_cpp_instrumentation_status(
        std::iter::once(&primary_meta).chain(object_metadata.iter()),
        raw_report,
        mode,
    )
}

/// Audit whether any C/C++ debug units across all supplied ELF32 binaries are
/// missing LLVM coverage mapping records.
pub fn inspect_c_cpp_instrumentation_multi(
    elf_slices: &[&[u8]],
    raw_report: Option<&str>,
    mode: &str,
) -> CCppInstrumentationStatus {
    let all_meta: Vec<Elf32CCppAuditMetadata> = elf_slices
        .iter()
        .map(|&elf_bytes| extract_elf32_c_cpp_audit_metadata(elf_bytes))
        .collect();
    build_c_cpp_instrumentation_status(&all_meta, raw_report, mode)
}

/// Audit whether any C/C++ debug units in `elf_bytes` are missing LLVM coverage
/// mapping records.
pub fn inspect_c_cpp_instrumentation(
    elf_bytes: &[u8],
    raw_report: Option<&str>,
    mode: &str,
) -> CCppInstrumentationStatus {
    inspect_c_cpp_instrumentation_multi(&[elf_bytes], raw_report, mode)
}

#[derive(Debug, Clone)]
pub struct AuditManifest {
    pub target: String,
    pub target_profile: String,
    pub runner: RunnerKind,
    pub elf: PathBuf,
    pub objects: Vec<PathBuf>,
    pub profraw_inputs: Vec<PathBuf>,
    pub profdata: PathBuf,
    pub artifacts: GeneratedArtifacts,
    pub c_cpp_instrumentation: CCppInstrumentationStatus,
    pub summary: CoverageSummary,
    pub adjusted_summary: CoverageSummary,
    pub waivers: WaiverReport,
    pub thresholds: ThresholdConfig,
    pub verdict: ThresholdVerdict,
}

pub fn render_audit_manifest_json(manifest: &AuditManifest) -> String {
    let objects_json: Vec<String> = manifest
        .objects
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();
    let profraws_json: Vec<String> = manifest
        .profraw_inputs
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();
    let failures_json: Vec<String> = manifest
        .verdict
        .failures
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let detected_units_json: Vec<String> = manifest
        .c_cpp_instrumentation
        .c_cpp_units_detected
        .iter()
        .map(|u| escape_json_string(u))
        .collect();
    let mapped_files_json: Vec<String> = manifest
        .c_cpp_instrumentation
        .c_cpp_mapped_files
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let c_cpp_warning_json = match &manifest.c_cpp_instrumentation.warning {
        Some(w) => escape_json_string(w),
        None => "null".to_string(),
    };
    let waivers_json = render_waiver_report_json_object(&manifest.waivers, 2);

    format!(
        "{{\n\
  \"schema_version\": 1,\n\
  \"tool\": \"cargo-rustauto-cov\",\n\
  \"target\": {},\n\
  \"target_profile\": {},\n\
  \"runner\": {},\n\
  \"elf\": {},\n\
  \"objects\": [{}],\n\
  \"profraw_inputs\": [{}],\n\
  \"profdata\": {},\n\
  \"artifacts\": {{\n\
    \"html\": {},\n\
    \"lcov\": {},\n\
    \"llvm_json\": {},\n\
    \"cobertura\": {},\n\
    \"waiver_register\": {}\n\
  }},\n\
  \"c_cpp_instrumentation\": {{\n\
    \"mode\": {},\n\
    \"c_cpp_units_detected\": [{}],\n\
    \"c_cpp_mapped_files\": [{}],\n\
    \"missing_c_cpp_coverage\": {},\n\
    \"warning\": {}\n\
  }},\n\
  \"coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"adjusted_coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"waivers\": {},\n\
  \"thresholds\": {{\n\
    \"min_mcdc\": {},\n\
    \"min_branch\": {},\n\
    \"min_line\": {}\n\
  }},\n\
  \"verdict\": {{\n\
    \"passed\": {},\n\
    \"failures\": [{}]\n\
  }}\n\
}}\n",
        escape_json_string(&manifest.target),
        escape_json_string(&manifest.target_profile),
        escape_json_string(manifest.runner.as_str()),
        escape_json_string(&manifest.elf.display().to_string()),
        objects_json.join(", "),
        profraws_json.join(", "),
        escape_json_string(&manifest.profdata.display().to_string()),
        fmt_opt_path(manifest.artifacts.html.as_deref()),
        fmt_opt_path(manifest.artifacts.lcov.as_deref()),
        fmt_opt_path(manifest.artifacts.llvm_json.as_deref()),
        fmt_opt_path(manifest.artifacts.cobertura.as_deref()),
        fmt_opt_path(manifest.artifacts.waiver_register.as_deref()),
        escape_json_string(&manifest.c_cpp_instrumentation.mode),
        detected_units_json.join(", "),
        mapped_files_json.join(", "),
        manifest.c_cpp_instrumentation.missing_c_cpp_coverage,
        c_cpp_warning_json,
        fmt_opt_f64(manifest.summary.region_pct),
        fmt_opt_f64(manifest.summary.function_pct),
        fmt_opt_f64(manifest.summary.line_pct),
        fmt_opt_f64(manifest.summary.branch_pct),
        fmt_opt_f64(manifest.summary.mcdc_pct),
        fmt_opt_f64(manifest.adjusted_summary.region_pct),
        fmt_opt_f64(manifest.adjusted_summary.function_pct),
        fmt_opt_f64(manifest.adjusted_summary.line_pct),
        fmt_opt_f64(manifest.adjusted_summary.branch_pct),
        fmt_opt_f64(manifest.adjusted_summary.mcdc_pct),
        waivers_json,
        fmt_f64(manifest.thresholds.min_mcdc),
        fmt_opt_f64(manifest.thresholds.min_branch),
        fmt_opt_f64(manifest.thresholds.min_line),
        manifest.verdict.passed,
        failures_json.join(", "),
    )
}

#[derive(Debug, Clone)]
pub struct CoverageReport {
    pub target: String,
    pub runner: RunnerKind,
    pub elf: PathBuf,
    pub objects: Vec<PathBuf>,
    pub profraw: Option<PathBuf>,
    pub profdata: Option<PathBuf>,
    pub summary: Option<CoverageSummary>,
    pub adjusted_summary: Option<CoverageSummary>,
    pub waivers: WaiverReport,
    pub thresholds: ThresholdConfig,
    pub verdict: ThresholdVerdict,
    pub raw_report: Option<String>,
}

pub(super) fn fmt_f64(x: f64) -> String {
    if x.is_finite() {
        let normalized = if x == 0.0 { 0.0 } else { x };
        format!("{normalized:.2}")
    } else {
        "null".to_string()
    }
}

pub(super) fn fmt_opt_f64(v: Option<f64>) -> String {
    match v {
        Some(x) => fmt_f64(x),
        None => "null".to_string(),
    }
}

pub(super) fn fmt_opt_path(p: Option<&Path>) -> String {
    match p {
        Some(path) => escape_json_string(&path.display().to_string()),
        None => "null".to_string(),
    }
}

pub fn render_json_report(rep: &CoverageReport) -> String {
    let objects_json: Vec<String> = rep
        .objects
        .iter()
        .map(|p| escape_json_string(&p.display().to_string()))
        .collect();
    let failures_json: Vec<String> = rep
        .verdict
        .failures
        .iter()
        .map(|f| escape_json_string(f))
        .collect();
    let (mcdc_str, region_str, fn_str, line_str, branch_str) = match &rep.summary {
        Some(s) => (
            fmt_opt_f64(s.mcdc_pct),
            fmt_opt_f64(s.region_pct),
            fmt_opt_f64(s.function_pct),
            fmt_opt_f64(s.line_pct),
            fmt_opt_f64(s.branch_pct),
        ),
        None => (
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
            "null".to_string(),
        ),
    };
    let (adj_mcdc_str, adj_region_str, adj_fn_str, adj_line_str, adj_branch_str) =
        match rep.adjusted_summary.as_ref().or(rep.summary.as_ref()) {
            Some(s) => (
                fmt_opt_f64(s.mcdc_pct),
                fmt_opt_f64(s.region_pct),
                fmt_opt_f64(s.function_pct),
                fmt_opt_f64(s.line_pct),
                fmt_opt_f64(s.branch_pct),
            ),
            None => (
                "null".to_string(),
                "null".to_string(),
                "null".to_string(),
                "null".to_string(),
                "null".to_string(),
            ),
        };
    let waivers_json = render_waiver_report_json_object(&rep.waivers, 2);
    let raw_str = match &rep.raw_report {
        Some(r) => escape_json_string(r),
        None => "null".to_string(),
    };

    format!(
        "{{\n\
  \"tool\": \"cargo-rustauto-cov\",\n\
  \"target\": {},\n\
  \"runner\": {},\n\
  \"elf\": {},\n\
  \"objects\": [{}],\n\
  \"profraw\": {},\n\
  \"profdata\": {},\n\
  \"coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"adjusted_coverage\": {{\n\
    \"region_percent\": {},\n\
    \"function_percent\": {},\n\
    \"line_percent\": {},\n\
    \"branch_percent\": {},\n\
    \"mcdc_percent\": {}\n\
  }},\n\
  \"waivers\": {},\n\
  \"thresholds\": {{\n\
    \"min_mcdc\": {},\n\
    \"min_branch\": {},\n\
    \"min_line\": {}\n\
  }},\n\
  \"passed\": {},\n\
  \"failures\": [{}],\n\
  \"llvm_cov_report\": {}\n\
}}\n",
        escape_json_string(&rep.target),
        escape_json_string(rep.runner.as_str()),
        escape_json_string(&rep.elf.display().to_string()),
        objects_json.join(", "),
        fmt_opt_path(rep.profraw.as_deref()),
        fmt_opt_path(rep.profdata.as_deref()),
        region_str,
        fn_str,
        line_str,
        branch_str,
        mcdc_str,
        adj_region_str,
        adj_fn_str,
        adj_line_str,
        adj_branch_str,
        adj_mcdc_str,
        waivers_json,
        fmt_f64(rep.thresholds.min_mcdc),
        fmt_opt_f64(rep.thresholds.min_branch),
        fmt_opt_f64(rep.thresholds.min_line),
        rep.verdict.passed,
        failures_json.join(", "),
        raw_str,
    )
}
