use super::cli::*;
use super::report::*;
use super::rsp::*;
use super::waivers::*;
use rustauto_targets::json::{JsonValue, parse_json};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn parse_args_strips_cargo_subcommand_and_parses_flags() {
    let args = svec(&[
        "rustauto-cov",
        "--manifest-path",
        "tests/mcdc/Cargo.toml",
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--no-default-features",
        "--features",
        "streaming",
        "--runner",
        "none",
        "--min-mcdc",
        "95.5",
        "--min-branch",
        "90.0",
        "--json",
        "--json-out",
        "/tmp/cov.json",
    ]);
    let cfg = parse_args(&args).unwrap().unwrap();
    assert_eq!(
        cfg.manifest_path,
        Some(PathBuf::from("tests/mcdc/Cargo.toml"))
    );
    assert_eq!(cfg.target, "rh850-g4mh-unknown-none-eabi");
    assert!(cfg.no_default_features);
    assert_eq!(cfg.features, vec!["streaming"]);
    assert_eq!(cfg.runner, RunnerKind::None);
    assert_eq!(cfg.thresholds.min_mcdc, 95.5);
    assert_eq!(cfg.thresholds.min_branch, Some(90.0));
    assert!(cfg.json_stdout);
    assert_eq!(cfg.json_out, Some(PathBuf::from("/tmp/cov.json")));
}

#[test]
fn parse_cli_args_supports_equals_syntax_help_and_version() {
    assert_eq!(parse_cli_args(&svec(&["-h"])), Ok(CliAction::Help));
    assert_eq!(parse_cli_args(&svec(&["--help"])), Ok(CliAction::Help));
    assert_eq!(
        parse_cli_args(&svec(&["rustauto-cov", "--version"])),
        Ok(CliAction::Version)
    );
    assert_eq!(parse_cli_args(&svec(&["-V"])), Ok(CliAction::Version));

    let args = svec(&[
        "--manifest-path=tests/mcdc/Cargo.toml",
        "--bin=mcdc-runner",
        "--target=tricore-tc162-unknown-none-eabi",
        "--features=streaming",
        "--elf=/tmp/app.elf",
        "--profraw=/tmp/app.profraw",
        "--reassemble-chunks=/tmp/chunks",
        "--runner=winidea",
        "--qemu-bin=/usr/bin/qemu",
        "--qemu-cpu=tc39x",
        "--halt-symbol=my_halt",
        "--buf-symbol=my_buf",
        "--toolchain-dir=/opt/rustauto",
        "--out-dir=/tmp/out",
        "--min-mcdc=98.5",
        "--min-branch=91.0",
        "--min-line=92.0",
        "--json-out=/tmp/report.json",
        "--ignore-filename-regex=tests/.*",
        "--workspace=/tmp/ws.xjrf",
        "--winidea=/opt/winidea",
        "--host=10.0.0.1",
        "--port=6000",
        "--mailbox-addr=0x70031000",
        "--timeout-ms=2500",
        "--no-launch",
        "--reboot-flash",
    ]);
    let CliAction::Run(cfg) = parse_cli_args(&args).unwrap() else {
        panic!("expected Run action");
    };
    assert_eq!(
        cfg.manifest_path,
        Some(PathBuf::from("tests/mcdc/Cargo.toml"))
    );
    assert_eq!(cfg.bin.as_deref(), Some("mcdc-runner"));
    assert_eq!(cfg.target, "tricore-tc162-unknown-none-eabi");
    assert_eq!(cfg.features, vec!["streaming"]);
    assert_eq!(cfg.elf, Some(PathBuf::from("/tmp/app.elf")));
    assert_eq!(cfg.profraw, vec![PathBuf::from("/tmp/app.profraw")]);
    assert_eq!(cfg.reassemble_chunks, vec![PathBuf::from("/tmp/chunks")]);
    assert_eq!(cfg.runner, RunnerKind::WinIdea);
    assert_eq!(cfg.qemu_bin, "/usr/bin/qemu");
    assert_eq!(cfg.qemu_cpu, "tc39x");
    assert_eq!(cfg.halt_symbol, "my_halt");
    assert_eq!(cfg.buf_symbol, "my_buf");
    assert_eq!(cfg.toolchain_dir, Some(PathBuf::from("/opt/rustauto")));
    assert_eq!(cfg.out_dir, PathBuf::from("/tmp/out"));
    assert_eq!(cfg.thresholds.min_mcdc, 98.5);
    assert_eq!(cfg.thresholds.min_branch, Some(91.0));
    assert_eq!(cfg.thresholds.min_line, Some(92.0));
    assert_eq!(cfg.json_out, Some(PathBuf::from("/tmp/report.json")));
    assert_eq!(cfg.ignore_filename_regex, vec!["tests/.*"]);
    assert_eq!(cfg.winidea.workspace, "/tmp/ws.xjrf");
    assert_eq!(cfg.winidea.winidea_bin, "/opt/winidea");
    assert_eq!(cfg.winidea.host, "10.0.0.1");
    assert_eq!(cfg.winidea.port, 6000);
    assert_eq!(cfg.winidea.mailbox_addr, 0x7003_1000);
    assert_eq!(cfg.winidea.timeout_ms, 2500);
    assert!(!cfg.winidea.launch);
    assert!(cfg.winidea.reboot_flash);

    assert!(
        parse_cli_args(&svec(&["--json=true"]))
            .unwrap_err()
            .contains("does not take a value")
    );
    assert!(
        parse_cli_args(&svec(&["--", "unexpected"]))
            .unwrap_err()
            .contains("unrecognized argument: unexpected")
    );
}

#[test]
fn parse_llvm_cov_report_extracts_full_and_partial_mcdc() {
    let full_report = "\
Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover    MC/DC Conditions   Missed Conditions     Cover
-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
mcdc_safety.rs                      7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 0   100.00%                   3                   0   100.00%
-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                               7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 0   100.00%                   3                   0   100.00%
";
    let sum = parse_llvm_cov_report(full_report).unwrap();
    assert_eq!(sum.region_pct, Some(100.0));
    assert_eq!(sum.function_pct, Some(100.0));
    assert_eq!(sum.line_pct, Some(100.0));
    assert_eq!(sum.branch_pct, Some(100.0));
    assert_eq!(sum.mcdc_pct, Some(100.0));
    assert!(evaluate_thresholds(&sum, &ThresholdConfig::default()).passed);

    let partial_report = "\
TOTAL                               7                 0   100.00%           1                 0   100.00%           7                 0   100.00%           6                 1    83.33%                   3                   1    66.67%
";
    let psum = parse_llvm_cov_report(partial_report).unwrap();
    assert_eq!(psum.branch_pct, Some(83.33));
    assert_eq!(psum.mcdc_pct, Some(66.67));

    let verdict = evaluate_thresholds(&psum, &ThresholdConfig::default());
    assert!(!verdict.passed);
    assert_eq!(verdict.failures.len(), 1);
    assert!(verdict.failures[0].contains("66.67%"));
}

#[test]
fn parse_llvm_cov_report_ignores_total_prefixed_filenames_and_uses_final_summary_row() {
    for filename in ["TOTAL_stub.rs", "TOTAL/mod.rs", "TOTAL"] {
        let report = format!(
            concat!(
                "Filename       Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Conditions Missed Cover\n",
                "------------------------------------------------------------------------------------------------------------------------------------\n",
                "{filename}  1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%\n",
                "safety_core.rs 10 5   50.00%  2  0  100.00% 10  5   50.00%  4  2   50.00%  4  2   50.00%\n",
                "------------------------------------------------------------------------------------------------------------------------------------\n",
                "TOTAL          11 5   54.55%  3  0  100.00% 11  5   54.55%  6  2   66.67%  6  2   66.67%\n",
                "\n",
                "   \n",
            ),
            filename = filename
        );
        let sum = parse_llvm_cov_report(&report).unwrap();
        assert_eq!(sum.region_pct, Some(54.55), "filename={filename}");
        assert_eq!(sum.function_pct, Some(100.0), "filename={filename}");
        assert_eq!(sum.line_pct, Some(54.55), "filename={filename}");
        assert_eq!(sum.branch_pct, Some(66.67), "filename={filename}");
        assert_eq!(sum.mcdc_pct, Some(66.67), "filename={filename}");

        let thresholds = ThresholdConfig {
            min_mcdc: 100.0,
            min_branch: Some(100.0),
            min_line: Some(100.0),
        };
        let verdict = evaluate_thresholds(&sum, &thresholds);
        assert!(!verdict.passed, "filename={filename} must not bypass gates");
        assert_eq!(verdict.failures.len(), 3, "filename={filename}");
    }
}

#[test]
fn parse_llvm_cov_report_fails_closed_without_valid_final_total_row() {
    // Bare `TOTAL` file row above the last separator with no final summary row.
    let missing_after_separator = "\
Filename       Regions Missed Cover
-----------------------------------
TOTAL          1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%
-----------------------------------

";
    assert!(parse_llvm_cov_report(missing_after_separator).is_err());

    // No separator and `TOTAL` is not the last non-empty line.
    let total_not_last = "\
TOTAL          1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%
safety_core.rs 10 5   50.00%  2  0  100.00% 10  5   50.00%  4  2   50.00%  4  2   50.00%
";
    assert!(parse_llvm_cov_report(total_not_last).is_err());

    // Single-line file starting with TOTAL prefix (not exact token).
    let prefixed_only = "TOTAL_stub.rs  1  0  100.00%  1  0  100.00%  1  0  100.00%  2  0  100.00%  2  0  100.00%\n";
    assert!(parse_llvm_cov_report(prefixed_only).is_err());
}

#[test]
fn extract_mapped_c_cpp_files_keeps_total_prefixed_c_sources() {
    let report = "\
Filename         Regions Missed Cover
-------------------------------------
TOTAL_driver.c        10      0 100.00%
safety_core.rs         5      0 100.00%
-------------------------------------
TOTAL                 15      0 100.00%
";
    assert_eq!(
        extract_mapped_c_cpp_files_from_report(report),
        vec!["TOTAL_driver.c".to_string()]
    );
}

#[test]
fn gdb_rsp_encoding_and_tricore_d2_decoding() {
    let pkt = encode_rsp_packet("g");
    assert_eq!(pkt, b"$g#67");

    // d0=0, d1=0, d2=0x00000240 (576 LE -> "40020000")
    let regs = "00000000000000004002000011223344";
    assert_eq!(decode_tricore_d2(regs).unwrap(), 576);
}

#[test]
fn cargo_json_executable_extraction() {
    let sample = "\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///app/mcdc#0.1.0\",\"executable\":null}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///app/mcdc#0.1.0\",\"executable\":\"/app/target/tricore-tc162-unknown-none-eabi/debug/mcdc-runner\"}\n\
{\"reason\":\"build-finished\",\"success\":true}\n";
    let path = extract_cargo_executable_from_json(sample).unwrap();
    assert_eq!(
        path,
        PathBuf::from("/app/target/tricore-tc162-unknown-none-eabi/debug/mcdc-runner")
    );
}

#[test]
fn elf32_symtab_symbol_and_section_lookup() {
    use rustauto_elf::test_support::{Elf32Builder, SymbolSpec};
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .add_symbol(SymbolSpec::typed("_halt", 0x8000_0120, 4, 0x12, 1))
        .add_symbol(SymbolSpec::typed("g_prof_buf", 0xD000_0400, 2048, 0x11, 1));
    let elf = builder.build();

    assert_eq!(find_elf32_symbol(&elf, "_halt").unwrap(), 0x8000_0120);
    assert_eq!(find_elf32_symbol(&elf, "g_prof_buf").unwrap(), 0xD000_0400);
    assert!(find_elf32_symbol(&elf, "missing").is_err());

    let secs = list_elf32_sections(&elf).unwrap();
    assert!(secs.iter().any(|s| s == ".symtab"));
}

fn build_minimal_elf32_with_sections() -> (Vec<u8>, usize) {
    use rustauto_elf::test_support::{Elf32Builder, SectionSpec};
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    let mut prf_names = SectionSpec::progbits("__llvm_prf_names", &[]);
    prf_names.sh_offset_override = Some(0);
    builder.add_section(prf_names);
    builder.build_with_shoff()
}

#[test]
fn list_elf32_sections_rejects_invalid_shstrndx_and_oob_shstrtab() {
    let (base_elf, shoff) = build_minimal_elf32_with_sections();
    let secs = list_elf32_sections(&base_elf).unwrap();
    assert_eq!(secs, vec!["", ".shstrtab", "__llvm_prf_names"]);

    // e_shstrndx == 0 (SHN_UNDEF)
    let mut zero_shstrndx = base_elf.clone();
    zero_shstrndx[50..52].copy_from_slice(&0u16.to_le_bytes());
    let err = list_elf32_sections(&zero_shstrndx).unwrap_err();
    assert!(err.contains("string table"), "{err}");

    // e_shstrndx >= e_shnum
    let mut oob_shstrndx = base_elf.clone();
    oob_shstrndx[50..52].copy_from_slice(&99u16.to_le_bytes());
    let err = list_elf32_sections(&oob_shstrndx).unwrap_err();
    assert!(err.contains("string table"), "{err}");

    // .shstrtab extends past EOF
    let mut oob_shstrtab = base_elf.clone();
    let shstr_hdr = shoff + 40;
    oob_shstrtab[shstr_hdr + 20..shstr_hdr + 24].copy_from_slice(&4096u32.to_le_bytes());
    let err = list_elf32_sections(&oob_shstrtab).unwrap_err();
    assert!(err.contains("shstrtab out of bounds"), "{err}");

    // .shstrtab offset + size overflows u32 / exceeds EOF
    let mut overflow_shstrtab = base_elf.clone();
    overflow_shstrtab[shstr_hdr + 16..shstr_hdr + 20].copy_from_slice(&u32::MAX.to_le_bytes());
    overflow_shstrtab[shstr_hdr + 20..shstr_hdr + 24].copy_from_slice(&16u32.to_le_bytes());
    let err = list_elf32_sections(&overflow_shstrtab).unwrap_err();
    assert!(err.contains("shstrtab out of bounds"), "{err}");
}

#[test]
fn elf32_parsers_reject_invalid_shentsize_and_truncated_or_overflowing_shdrs() {
    let (base_elf, _) = build_minimal_elf32_with_sections();

    // e_shentsize < 40
    let mut small_shentsize = base_elf.clone();
    small_shentsize[46..48].copy_from_slice(&36u16.to_le_bytes());
    assert!(list_elf32_sections(&small_shentsize).is_err());
    assert!(find_elf32_symbol(&small_shentsize, "_halt").is_err());

    // Truncated section header table
    let mut truncated = base_elf.clone();
    truncated.truncate(truncated.len() - 10);
    let err = list_elf32_sections(&truncated).unwrap_err();
    assert!(err.contains("out of bounds"), "{err}");
    let err = find_elf32_symbol(&truncated, "_halt").unwrap_err();
    assert!(err.contains("out of bounds"), "{err}");

    // Overflowing / out-of-bounds e_shoff
    let mut overflowing = base_elf;
    overflowing[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(list_elf32_sections(&overflowing).is_err());
    assert!(find_elf32_symbol(&overflowing, "_halt").is_err());
}

#[test]
fn chunk_reassembly_validates_raw_profile_v10_header() {
    let mut payload = vec![0u8; 192];
    payload[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
    payload[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
    payload[24..32].copy_from_slice(&1u64.to_le_bytes()); // NumData
    payload[40..48].copy_from_slice(&4u64.to_le_bytes()); // NumCounters
    payload[56..64].copy_from_slice(&2u64.to_le_bytes()); // NumBitmapBytes
    payload[72..80].copy_from_slice(&16u64.to_le_bytes()); // NamesSize

    let _tmp_guard = PrivateTempDir::new("rustauto_cov_chunk_test").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();
    fs::write(tmp.join("chunk_00.bin"), &payload[..64]).unwrap();
    fs::write(tmp.join("chunk_01.bin"), &payload[64..128]).unwrap();
    fs::write(tmp.join("chunk_02.bin"), &payload[128..]).unwrap();

    let out_file = tmp.join("reassembled.profraw");
    let n = reassemble_chunks(std::slice::from_ref(&tmp), &out_file).unwrap();
    assert_eq!(n, 192);
    assert_eq!(fs::read(&out_file).unwrap(), payload);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn json_report_contains_expected_fields() {
    let rep = CoverageReport {
        target: DEFAULT_TARGET.to_string(),
        runner: RunnerKind::Qemu,
        elf: PathBuf::from("build/mcdc/app.elf"),
        objects: Vec::new(),
        profraw: Some(PathBuf::from("build/mcdc/app.profraw")),
        profdata: Some(PathBuf::from("build/mcdc/app.profdata")),
        summary: Some(CoverageSummary {
            region_pct: Some(100.0),
            function_pct: Some(100.0),
            line_pct: Some(100.0),
            branch_pct: Some(100.0),
            mcdc_pct: Some(100.0),
        }),
        adjusted_summary: None,
        waivers: WaiverReport::default(),
        thresholds: ThresholdConfig::default(),
        verdict: ThresholdVerdict {
            passed: true,
            failures: Vec::new(),
        },
        raw_report: Some("TOTAL 100.00%".to_string()),
    };
    let json = render_json_report(&rep);
    assert!(json.contains("\"tool\": \"cargo-rustauto-cov\""));
    assert!(json.contains("\"mcdc_percent\": 100.00"));
    assert!(json.contains("\"passed\": true"));
}

#[test]
fn parses_target_rustflags_from_cargo_config() {
    let cfg_toml = r#"
[target.tricore-tc162-unknown-none-eabi]
rustflags = [
  "-C", "link-arg=-T../../bsp/tricore-tc3xx/qemu-testboard.x",
  "-C", "link-arg=../../build/mcdc/start_tc37x.o",
]

[target.rh850-g4mh-unknown-none-eabi]
rustflags = ["-C", "link-arg=-T../../bsp/rh850-u2x/memory.x"]
"#;
    let tc = parse_target_rustflags_from_config(cfg_toml, "tricore-tc162-unknown-none-eabi");
    assert_eq!(
        tc,
        vec![
            "-C",
            "link-arg=-T../../bsp/tricore-tc3xx/qemu-testboard.x",
            "-C",
            "link-arg=../../build/mcdc/start_tc37x.o",
        ]
    );
    let rh = parse_target_rustflags_from_config(cfg_toml, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(rh, vec!["-C", "link-arg=-T../../bsp/rh850-u2x/memory.x"]);
}

fn run_rsp_server_test(server_bytes: Vec<u8>) -> (Result<String, String>, Vec<u8>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let _ = conn.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = conn.write_all(&server_bytes);
        let _ = conn.shutdown(std::net::Shutdown::Write);
        let mut ack_buf = Vec::new();
        let _ = conn.read_to_end(&mut ack_buf);
        ack_buf
    });

    let client = TcpStream::connect(addr).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client.set_nodelay(true).unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let res = recv_rsp_packet(&mut reader);
    drop(reader);

    let ack_buf = server.join().unwrap();
    (res, ack_buf)
}

#[test]
fn recv_rsp_packet_accepts_valid_packets_and_leading_acks() {
    // Lowercase hex checksum with leading '+' ACK bytes
    let (res, ack) = run_rsp_server_test(b"+++$OK#9a".to_vec());
    assert_eq!(res.unwrap(), "OK");
    assert_eq!(ack, b"+");

    // Uppercase hex checksum
    let (res, ack) = run_rsp_server_test(b"$OK#9A".to_vec());
    assert_eq!(res.unwrap(), "OK");
    assert_eq!(ack, b"+");

    // Empty payload
    let (res, ack) = run_rsp_server_test(b"$#00".to_vec());
    assert_eq!(res.unwrap(), "");
    assert_eq!(ack, b"+");

    // Exact boundary: MAX_RSP_SKIP_BYTES leading bytes before '$'
    let mut boundary_skip = vec![b'+'; MAX_RSP_SKIP_BYTES];
    boundary_skip.extend_from_slice(b"$OK#9a");
    let (res, ack) = run_rsp_server_test(boundary_skip);
    assert_eq!(res.unwrap(), "OK");
    assert_eq!(ack, b"+");

    // Exact boundary: MAX_RSP_PACKET_BYTES payload bytes
    let max_payload = "a".repeat(MAX_RSP_PACKET_BYTES);
    let (res, ack) = run_rsp_server_test(encode_rsp_packet(&max_payload));
    assert_eq!(res.unwrap().len(), MAX_RSP_PACKET_BYTES);
    assert_eq!(ack, b"+");
}

#[test]
fn recv_rsp_packet_rejects_invalid_checksum() {
    // Mismatched checksum ($OK#9b instead of #9a)
    let (res, ack) = run_rsp_server_test(b"$OK#9b".to_vec());
    let err = res.unwrap_err();
    assert!(err.contains("checksum mismatch"), "unexpected error: {err}");
    assert_eq!(ack, b"-");

    // Non-hex checksum digits
    let (res, ack) = run_rsp_server_test(b"$OK#zz".to_vec());
    let err = res.unwrap_err();
    assert!(
        err.contains("invalid checksum hex"),
        "unexpected error: {err}"
    );
    assert_eq!(ack, b"-");
}

#[test]
fn recv_rsp_packet_rejects_oversized_payload() {
    let mut oversized = Vec::with_capacity(MAX_RSP_PACKET_BYTES + 5);
    oversized.push(b'$');
    oversized.resize(1 + MAX_RSP_PACKET_BYTES + 1, b'a');
    oversized.extend_from_slice(b"#00");

    let (res, ack) = run_rsp_server_test(oversized);
    let err = res.unwrap_err();
    assert!(
        err.contains("exceeded maximum size"),
        "unexpected error: {err}"
    );
    assert!(
        !ack.contains(&b'+'),
        "must not send '+' ACK on oversized packet"
    );
}

#[test]
fn recv_rsp_packet_rejects_excessive_pre_packet_noise() {
    let mut noisy = vec![b'+'; MAX_RSP_SKIP_BYTES + 1];
    noisy.extend_from_slice(b"$OK#9a");

    let (res, ack) = run_rsp_server_test(noisy);
    let err = res.unwrap_err();
    assert!(
        err.contains("exceeded maximum") && err.contains("skipped bytes"),
        "unexpected error: {err}"
    );
    assert!(
        !ack.contains(&b'+'),
        "must not send '+' ACK on excessive noise"
    );
}

fn parse_rsp_mem_request(pkt: &str) -> (u32, usize) {
    let rest = pkt
        .strip_prefix('m')
        .expect("expected GDB-RSP memory read command");
    let (addr_hex, len_hex) = rest.split_once(',').expect("expected addr,len");
    let addr = u32::from_str_radix(addr_hex, 16).unwrap();
    let len = usize::from_str_radix(len_hex, 16).unwrap();
    (addr, len)
}

#[test]
fn recv_rsp_packet_handles_back_to_back_packets_in_single_segment() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let mut combined = Vec::new();
    combined.push(b'+');
    combined.extend_from_slice(&encode_rsp_packet("OK"));
    combined.extend_from_slice(&encode_rsp_packet("T05"));
    combined.extend_from_slice(&encode_rsp_packet("01020304"));

    let server = thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let _ = conn.set_nodelay(true);
        let _ = conn.set_read_timeout(Some(Duration::from_millis(500)));
        conn.write_all(&combined).unwrap();
        conn.shutdown(std::net::Shutdown::Write).unwrap();
        let mut ack_buf = Vec::new();
        let _ = conn.read_to_end(&mut ack_buf);
        ack_buf
    });

    let client = TcpStream::connect(addr).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    client.set_nodelay(true).unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);

    assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "OK");
    assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "T05");
    assert_eq!(recv_rsp_packet(&mut reader).unwrap(), "01020304");
    drop(reader);

    let ack_buf = server.join().unwrap();
    assert_eq!(ack_buf, b"+++");
}

#[test]
fn read_rsp_memory_handles_short_replies_and_rejects_empty_reply() {
    let base_addr: u32 = 0x7001_0000;
    let expected: Vec<u8> = (0..1024usize)
        .map(|i| (i.wrapping_mul(37) & 0xff) as u8)
        .collect();

    // Part 1: Server caps each reply to 300 bytes regardless of requested chunk size.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_data = expected.clone();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        let mut offsets = Vec::new();
        while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
            let (req_addr, req_len) = parse_rsp_mem_request(&req);
            let off = (req_addr - base_addr) as usize;
            offsets.push(off);
            let send_len = req_len.min(300).min(server_data.len() - off);
            let reply = encode_hex_lower(&server_data[off..off + send_len]);
            srv_reader
                .get_mut()
                .write_all(&encode_rsp_packet(&reply))
                .unwrap();
            if off + send_len >= server_data.len() {
                break;
            }
        }
        offsets
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
    drop(reader);

    let offsets = server.join().unwrap();
    assert_eq!(got, expected);
    assert_eq!(offsets, vec![0, 300, 600, 900]);

    // Part 2: Server returns empty non-error response "$#00".
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        let _ = recv_rsp_packet(&mut srv_reader).unwrap();
        srv_reader
            .get_mut()
            .write_all(&encode_rsp_packet(""))
            .unwrap();
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let err = read_rsp_memory(&mut reader, base_addr, 256).unwrap_err();
    drop(reader);
    server.join().unwrap();
    assert!(
        err.contains("empty response"),
        "expected empty response error, got: {err}"
    );
}

#[test]
fn read_rsp_memory_falls_back_from_4k_to_256_on_error() {
    let base_addr: u32 = 0x7002_0000;
    let expected: Vec<u8> = (0..4096usize).map(|i| (i & 0xff) as u8).collect();

    // Part 1: Server rejects chunks > 256 with "E01" and succeeds at 256.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_data = expected.clone();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        let mut requested_lens = Vec::new();
        while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
            let (req_addr, req_len) = parse_rsp_mem_request(&req);
            requested_lens.push(req_len);
            if req_len > 256 {
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet("E01"))
                    .unwrap();
                continue;
            }
            let off = (req_addr - base_addr) as usize;
            let reply = encode_hex_lower(&server_data[off..off + req_len]);
            srv_reader
                .get_mut()
                .write_all(&encode_rsp_packet(&reply))
                .unwrap();
            if off + req_len >= server_data.len() {
                break;
            }
        }
        requested_lens
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
    drop(reader);

    let requested_lens = server.join().unwrap();
    assert_eq!(got, expected);
    assert_eq!(&requested_lens[..5], &[4096, 2048, 1024, 512, 256]);
    // Subsequent chunks stay at 256 without retrying larger sizes.
    assert!(requested_lens[5..].iter().all(|&len| len == 256));

    // Part 2: Server returns E01 even at 256 bytes -> propagates error.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        while recv_rsp_packet(&mut srv_reader).is_ok() {
            if srv_reader
                .get_mut()
                .write_all(&encode_rsp_packet("E01"))
                .is_err()
            {
                break;
            }
        }
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let err = read_rsp_memory(&mut reader, base_addr, 512).unwrap_err();
    drop(reader);
    server.join().unwrap();
    assert!(
        err.contains("GDB-RSP memory read error") && err.contains("E01"),
        "unexpected error: {err}"
    );
}

#[test]
fn read_rsp_memory_64k_loopback_completes_under_50ms() {
    let base_addr: u32 = 0x7001_0000;
    let expected: Vec<u8> = (0..65_536usize)
        .map(|i| ((i.wrapping_mul(131) ^ (i >> 8)) & 0xff) as u8)
        .collect();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_data = expected.clone();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        let mut request_count = 0usize;
        while let Ok(req) = recv_rsp_packet(&mut srv_reader) {
            request_count += 1;
            let (req_addr, req_len) = parse_rsp_mem_request(&req);
            let off = (req_addr - base_addr) as usize;
            let reply = encode_hex_lower(&server_data[off..off + req_len]);
            srv_reader
                .get_mut()
                .write_all(&encode_rsp_packet(&reply))
                .unwrap();
            if off + req_len >= server_data.len() {
                break;
            }
        }
        request_count
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);

    let start = std::time::Instant::now();
    let got = read_rsp_memory(&mut reader, base_addr, expected.len()).unwrap();
    let elapsed = start.elapsed();
    drop(reader);

    let request_count = server.join().unwrap();
    assert_eq!(got, expected);
    assert_eq!(request_count, 16);
    assert!(
        elapsed < Duration::from_millis(50),
        "64 KiB loopback read took {elapsed:?} (expected < 50ms)"
    );
}

fn build_winidea_test_elf32(
    entry: u32,
    phdrs: &[(u32, u32, u32, u32, u32)],
    extra_payload_len: usize,
) -> Vec<u8> {
    build_profile_test_elf32(rustauto_elf::EM_TRICORE, entry, phdrs, extra_payload_len)
}

#[test]
fn winidea_validator_accepts_ram_only_elf32() {
    let data_off = (52 + 4 * 32) as u32;
    let elf = build_winidea_test_elf32(
        0x7010_0000,
        &[
            // PSPR0 code segment
            (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
            // DSPR0 data + BSS segment
            (rustauto_elf::PT_LOAD, data_off + 16, 0x7001_0000, 8, 0x1000),
            // Empty PT_LOAD (p_filesz == 0, p_memsz == 0) is ignored
            (rustauto_elf::PT_LOAD, 0, 0x8000_0000, 0, 0),
            // Non-PT_LOAD segment (PT_NOTE = 4) is ignored
            (4, 0, 0x8000_0000, 0, 16),
        ],
        64,
    );
    validate_winidea_elf32(&elf, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR).unwrap();
}

#[test]
fn winidea_validator_rejects_pflash_segment() {
    let data_off = (52 + 32) as u32;
    let elf = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x8000_0000, 4, 4)],
        16,
    );
    let err = validate_winidea_elf32(&elf, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
        .unwrap_err();
    assert!(err.contains("refusing non-RAM"), "{err}");
    assert!(err.contains("0x80000000"), "{err}");
}

#[test]
fn winidea_validator_rejects_filesz_gt_memsz_and_truncated_offsets() {
    let data_off = (52 + 32) as u32;

    // p_filesz > p_memsz (non-zero memsz)
    let bad_sz = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 8)],
        32,
    );
    let err = validate_winidea_elf32(&bad_sz, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
        .unwrap_err();
    assert!(err.contains("p_filesz"), "{err}");

    // p_memsz == 0 with p_filesz > 0 must be rejected, not skipped
    let bad_zero_memsz = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 0)],
        16,
    );
    let err_zero = validate_winidea_elf32(
        &bad_zero_memsz,
        0x7010_0020,
        0x7002_0000,
        DEFAULT_HIL_MAILBOX_ADDR,
    )
    .unwrap_err();
    assert!(err_zero.contains("p_filesz"), "{err_zero}");

    // Truncated file offset (p_offset + p_filesz > elf.len())
    let truncated = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 64, 64)],
        8,
    );
    let err_trunc = validate_winidea_elf32(
        &truncated,
        0x7010_0020,
        0x7002_0000,
        DEFAULT_HIL_MAILBOX_ADDR,
    )
    .unwrap_err();
    assert!(err_trunc.contains("exceeds ELF file size"), "{err_trunc}");

    // u32 overflow in p_offset + p_filesz
    let overflow_off = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, u32::MAX - 4, 0x7010_0000, 16, 16)],
        16,
    );
    let err_ovf = validate_winidea_elf32(
        &overflow_off,
        0x7010_0020,
        0x7002_0000,
        DEFAULT_HIL_MAILBOX_ADDR,
    )
    .unwrap_err();
    assert!(err_ovf.contains("overflow"), "{err_ovf}");
}

#[test]
fn winidea_validator_rejects_oversized_bss_and_non_ram_addresses() {
    let data_off = (52 + 32) as u32;

    // Oversized BSS segment (p_filesz = 0, p_memsz = 0xFFFF_0000) overflows u32 and leaves RAM
    let oom_bss = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7003_0000, 0, 0xFFFF_0000)],
        0,
    );
    let err = validate_winidea_elf32(&oom_bss, 0x7010_0020, 0x7002_0000, DEFAULT_HIL_MAILBOX_ADDR)
        .unwrap_err();
    assert!(err.contains("refusing non-RAM"), "{err}");

    // Valid segment, invalid e_entry / halt_addr / buf_addr / mailbox_addr
    let valid_seg = build_winidea_test_elf32(
        0x8000_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 4)],
        16,
    );
    assert!(
        validate_winidea_elf32(
            &valid_seg,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err()
        .contains("ELF entry")
    );

    let valid_elf = build_winidea_test_elf32(
        0x7010_0000,
        &[(rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 4, 4)],
        16,
    );
    assert!(
        validate_winidea_elf32(
            &valid_elf,
            0x8000_0000,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err()
        .contains("halt symbol")
    );
    assert!(
        validate_winidea_elf32(
            &valid_elf,
            0x7010_0020,
            0xF000_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
        )
        .unwrap_err()
        .contains("profile buffer")
    );
    // Mailbox straddling end of DSPR0 (0x7003_8000)
    assert!(
        validate_winidea_elf32(&valid_elf, 0x7010_0020, 0x7002_0000, 0x7003_7FF4)
            .unwrap_err()
            .contains("mailbox")
    );
}

#[test]
fn parse_args_rejects_non_finite_and_out_of_range_thresholds() {
    for flag in ["--min-mcdc", "--min-branch", "--min-line"] {
        for bad in ["NaN", "inf", "-inf", "-1.0", "101.0"] {
            let args = svec(&[flag, bad]);
            assert!(
                parse_args(&args).is_err(),
                "expected {flag} {bad} to be rejected"
            );
        }
    }

    // Valid boundary values including -0.0 (normalized to 0.0) and 100.0.
    let args = svec(&[
        "--min-mcdc",
        "100.0",
        "--min-branch",
        "-0.0",
        "--min-line",
        "0.0",
    ]);
    let cfg = parse_args(&args).unwrap().unwrap();
    assert_eq!(cfg.thresholds.min_mcdc, 100.0);
    assert_eq!(cfg.thresholds.min_branch, Some(0.0));
    assert!(!cfg.thresholds.min_branch.unwrap().is_sign_negative());
    assert_eq!(cfg.thresholds.min_line, Some(0.0));
}

#[test]
fn parse_llvm_cov_report_rejects_dash_mcdc_instead_of_aliasing_branch() {
    let dash_report = "\
Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover    MC/DC Conditions   Missed Conditions     Cover
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
foo.c                               4                 0   100.00%           1                 0   100.00%           4                 0   100.00%           2                 0   100.00%                   0                   0         -
--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                               4                 0   100.00%           1                 0   100.00%           4                 0   100.00%           2                 0   100.00%                   0                   0         -
";
    let sum = parse_llvm_cov_report(dash_report).unwrap();
    assert_eq!(sum.branch_pct, Some(100.0));
    assert_eq!(sum.mcdc_pct, None);

    let strict_verdict = evaluate_thresholds(&sum, &ThresholdConfig::default());
    assert!(!strict_verdict.passed);
    assert!(
        strict_verdict
            .failures
            .iter()
            .any(|f| f.contains("MC/DC coverage unavailable")),
        "failures={:?}",
        strict_verdict.failures
    );

    let branch_only = ThresholdConfig {
        min_mcdc: 0.0,
        min_branch: Some(100.0),
        min_line: None,
    };
    assert!(evaluate_thresholds(&sum, &branch_only).passed);
}

#[test]
fn parse_llvm_cov_report_rejects_non_finite_and_out_of_range_percentages() {
    for bad in ["NaN%", "inf%", "-inf%", "-1.00%", "101.00%"] {
        let report = format!("TOTAL 7 0 100.00% 1 0 100.00% 7 0 100.00% 6 0 100.00% 3 0 {bad}\n");
        assert!(
            parse_llvm_cov_report(&report).is_err(),
            "expected TOTAL row with {bad} to be rejected"
        );
    }

    let neg_zero = "TOTAL 7 0 100.00% 1 0 100.00% 7 0 100.00% 6 0 100.00% 3 0 -0.00%\n";
    let sum = parse_llvm_cov_report(neg_zero).unwrap();
    assert_eq!(sum.mcdc_pct, Some(0.0));
    assert!(!sum.mcdc_pct.unwrap().is_sign_negative());
}

#[test]
fn evaluate_thresholds_fails_closed_on_non_finite_values() {
    let non_finite = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

    // Non-finite measured values against valid thresholds must fail closed.
    let strict_thresholds = ThresholdConfig {
        min_mcdc: 100.0,
        min_branch: Some(100.0),
        min_line: Some(100.0),
    };
    for bad in non_finite {
        let sum = CoverageSummary {
            region_pct: Some(100.0),
            function_pct: Some(100.0),
            line_pct: Some(bad),
            branch_pct: Some(bad),
            mcdc_pct: Some(bad),
        };
        let verdict = evaluate_thresholds(&sum, &strict_thresholds);
        assert!(
            !verdict.passed,
            "expected non-finite measured value {bad} to fail"
        );
        assert_eq!(verdict.failures.len(), 3);
    }

    // Non-finite configured thresholds against 0% or 100% measurements must fail closed.
    let zero_summary = CoverageSummary {
        region_pct: Some(0.0),
        function_pct: Some(0.0),
        line_pct: Some(0.0),
        branch_pct: Some(0.0),
        mcdc_pct: Some(0.0),
    };
    for bad in non_finite {
        let thresholds = ThresholdConfig {
            min_mcdc: bad,
            min_branch: Some(bad),
            min_line: Some(bad),
        };
        let verdict = evaluate_thresholds(&zero_summary, &thresholds);
        assert!(
            !verdict.passed,
            "expected non-finite threshold {bad} to fail"
        );
        assert_eq!(verdict.failures.len(), 3);
    }

    // Preserve 1e-9 tolerance for floating-point rounding near 100.0.
    let near_100 = CoverageSummary {
        region_pct: Some(100.0),
        function_pct: Some(100.0),
        line_pct: Some(99.9999999995),
        branch_pct: Some(99.9999999995),
        mcdc_pct: Some(99.9999999995),
    };
    let verdict = evaluate_thresholds(&near_100, &strict_thresholds);
    assert!(verdict.passed);
    assert!(verdict.failures.is_empty());
}

#[test]
fn render_json_report_handles_non_finite_as_null_and_normalizes_neg_zero() {
    let rep = CoverageReport {
        target: DEFAULT_TARGET.to_string(),
        runner: RunnerKind::Qemu,
        elf: PathBuf::from("app.elf"),
        objects: Vec::new(),
        profraw: None,
        profdata: None,
        summary: Some(CoverageSummary {
            region_pct: Some(f64::NAN),
            function_pct: Some(f64::INFINITY),
            line_pct: Some(f64::NEG_INFINITY),
            branch_pct: Some(-0.0),
            mcdc_pct: Some(f64::NAN),
        }),
        adjusted_summary: None,
        waivers: WaiverReport::default(),
        thresholds: ThresholdConfig {
            min_mcdc: f64::NAN,
            min_branch: Some(f64::INFINITY),
            min_line: Some(-0.0),
        },
        verdict: ThresholdVerdict {
            passed: false,
            failures: vec!["non-finite".to_string()],
        },
        raw_report: None,
    };
    let json = render_json_report(&rep);
    assert!(!json.contains("NaN"));
    assert!(!json.contains("inf"));
    assert!(!json.contains("-0.00"));
    assert!(json.contains("\"region_percent\": null"));
    assert!(json.contains("\"function_percent\": null"));
    assert!(json.contains("\"line_percent\": null"));
    assert!(json.contains("\"branch_percent\": 0.00"));
    assert!(json.contains("\"mcdc_percent\": null"));
    assert!(json.contains("\"min_mcdc\": null"));
    assert!(json.contains("\"min_branch\": null"));
    assert!(json.contains("\"min_line\": 0.00"));
    assert!(json.contains("\"passed\": false"));
}

#[test]
fn cargo_json_executable_extraction_decodes_utf8_unicode_escapes_and_skips_invalid() {
    let sample = "\
{\"reason\":\"compiler-message\",\"message\":{\"rendered\":\"note: \\\"compiler-artifact\\\" mentioned\"}}\n\
not valid json mentioning \"compiler-artifact\" and \"executable\":\"/bad/path\"\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"target\":{\"kind\":[\"lib\"],\"name\":\"helper\"},\"profile\":{\"opt_level\":\"0\",\"debuginfo\":2,\"debug_assertions\":true,\"overflow_checks\":true,\"test\":false},\"features\":[],\"filenames\":[],\"executable\":\"\",\"fresh\":false}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"target\":{\"kind\":[\"bin\"],\"name\":\"mcdc-runner\"},\"profile\":{\"opt_level\":\"0\",\"debuginfo\":2,\"debug_assertions\":true,\"overflow_checks\":true,\"test\":false},\"features\":[],\"filenames\":[\"/work/réseau/日本語/\\u006dcdc-\\u65e5\\u672c\"],\"executable\":\"/work/réseau/日本語/\\u006dcdc-\\u65e5\\u672c\",\"fresh\":false}\n\
{\"reason\":\"compiler-artifact\",\"package_id\":\"path+file:///work/日本語#0.1.0\",\"executable\":null}\n\
{\"reason\":\"build-finished\",\"success\":true}\n";
    let path = extract_cargo_executable_from_json(sample).unwrap();
    assert_eq!(path, PathBuf::from("/work/réseau/日本語/mcdc-日本"));

    let empty_only = "{\"reason\":\"compiler-artifact\",\"executable\":\"\"}\n\
                          {\"reason\":\"compiler-artifact\",\"executable\":null}\n";
    assert_eq!(extract_cargo_executable_from_json(empty_only), None);
}

#[test]
fn json_report_escapes_control_chars_with_shared_helper() {
    let rep = CoverageReport {
        target: "target\"\\\x08\x0c\n\r\t\x01".to_string(),
        runner: RunnerKind::None,
        elf: PathBuf::from("dir/app\"\x08.elf"),
        objects: Vec::new(),
        profraw: None,
        profdata: None,
        summary: None,
        adjusted_summary: None,
        waivers: WaiverReport::default(),
        thresholds: ThresholdConfig::default(),
        verdict: ThresholdVerdict {
            passed: false,
            failures: vec!["fail:\x08\x0c\n\r\t\x02\"\\".to_string()],
        },
        raw_report: Some("line1\x08\x0c\nline2\t\"\\".to_string()),
    };
    let json = render_json_report(&rep);
    assert!(json.contains("\"target\": \"target\\\"\\\\\\b\\f\\n\\r\\t\\u0001\""));
    assert!(json.contains("\"elf\": \"dir/app\\\"\\b.elf\""));
    assert!(json.contains("\"failures\": [\"fail:\\b\\f\\n\\r\\t\\u0002\\\"\\\\\"]"));
    assert!(json.contains("\"llvm_cov_report\": \"line1\\b\\f\\nline2\\t\\\"\\\\\""));
}

fn make_valid_profraw_v10_bytes() -> Vec<u8> {
    let mut payload = vec![0u8; 192];
    payload[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
    payload[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
    payload[24..32].copy_from_slice(&1u64.to_le_bytes());
    payload[40..48].copy_from_slice(&4u64.to_le_bytes());
    payload[56..64].copy_from_slice(&2u64.to_le_bytes());
    payload[72..80].copy_from_slice(&16u64.to_le_bytes());
    payload
}

#[test]
fn parse_args_supports_multi_profraw_dirs_formats_and_audit_bundle() {
    let args = svec(&[
        "--profraw",
        "/tmp/b.profraw",
        "--profraw=/tmp/a.profraw",
        "--profraw-dir",
        "/tmp/dir1",
        "--profraw-dir=/tmp/dir2",
        "--format",
        "html",
        "--format=lcov,cobertura",
        "--format",
        "llvm-json",
        "--format",
        "html",
        "--audit-bundle",
        "/tmp/audit-out",
    ]);
    let cfg = parse_args(&args).unwrap().unwrap();
    assert_eq!(
        cfg.profraw,
        vec![
            PathBuf::from("/tmp/b.profraw"),
            PathBuf::from("/tmp/a.profraw")
        ]
    );
    assert_eq!(
        cfg.profraw_dirs,
        vec![PathBuf::from("/tmp/dir1"), PathBuf::from("/tmp/dir2")]
    );
    assert_eq!(
        cfg.formats,
        vec![
            ReportFormat::Html,
            ReportFormat::Lcov,
            ReportFormat::Cobertura,
            ReportFormat::LlvmJson,
        ]
    );
    assert_eq!(cfg.audit_bundle, Some(PathBuf::from("/tmp/audit-out")));

    assert!(
        parse_args(&svec(&["--format", "xml"]))
            .unwrap_err()
            .contains("unknown report format")
    );
    assert!(
        parse_args(&svec(&["--format", "html,"]))
            .unwrap_err()
            .contains("unknown report format")
    );
}

#[test]
fn collect_and_validate_profraw_inputs_lexical_order_and_errors() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_multi_profraw_test").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    let dir_a = tmp.join("suite_a");
    let dir_empty = tmp.join("empty_dir");
    fs::create_dir_all(&dir_a).unwrap();
    fs::create_dir_all(&dir_empty).unwrap();

    let valid_bytes = make_valid_profraw_v10_bytes();
    let p_z = dir_a.join("z_run.profraw");
    let p_a = dir_a.join("a_run.profraw");
    let p_explicit = tmp.join("m_explicit.profraw");
    let p_ignored = dir_a.join("notes.txt");
    fs::write(&p_z, &valid_bytes).unwrap();
    fs::write(&p_a, &valid_bytes).unwrap();
    fs::write(&p_explicit, &valid_bytes).unwrap();
    fs::write(&p_ignored, b"not a profraw").unwrap();

    let collected = collect_profraw_inputs(
        &[p_explicit.clone(), p_a.clone()],
        std::slice::from_ref(&dir_a),
    )
    .unwrap();
    assert_eq!(
        collected,
        vec![p_explicit.clone(), p_a.clone(), p_z.clone()]
    );
    assert_eq!(validate_profraw_files(&collected).unwrap().len(), 3);

    // Empty --profraw-dir fails with a clear error before llvm-profdata
    let err_empty = collect_profraw_inputs(&[], std::slice::from_ref(&dir_empty)).unwrap_err();
    assert!(err_empty.contains("no .profraw files found"), "{err_empty}");

    // Corrupted .profraw header fails validation
    let p_bad = tmp.join("corrupt.profraw");
    fs::write(&p_bad, vec![0xDEu8; 192]).unwrap();
    let err_bad = validate_profraw_files(&[p_a.clone(), p_bad]).unwrap_err();
    assert!(
        err_bad.contains("invalid LLVM Raw Profile magic"),
        "{err_bad}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn llvm_json_to_cobertura_xml_translates_rates_lines_branches_and_escapes() {
    let sample_llvm_json = r#"{
  "type": "llvm.coverage.json.export",
  "version": "2.0.1",
  "data": [
    {
      "files": [
        {
          "filename": "tests/mcdc/mcdc_safety.rs",
          "segments": [
            [9, 1, 4, true, true, false],
            [10, 5, 4, true, true, false],
            [11, 9, 2, true, true, false],
            [13, 9, 2, true, true, false],
            [14, 5, 0, false, false, false]
          ],
          "branches": [
            [10, 8, 10, 21, 3, 1, 0, 0, 4],
            [10, 26, 10, 39, 1, 2, 0, 0, 4],
            [10, 43, 10, 63, 1, 1, 0, 0, 4]
          ],
          "summary": {
            "lines": { "count": 4, "covered": 4, "percent": 100.0 },
            "branches": { "count": 6, "covered": 6, "notcovered": 0, "percent": 100.0 }
          }
        },
        {
          "filename": "src/aux&<check>.rs",
          "segments": [
            [5, 1, 1, true, true, false],
            [6, 5, 0, true, true, false]
          ],
          "branches": [
            [5, 4, 5, 12, 1, 0, 0, 0, 4]
          ],
          "summary": {
            "lines": { "count": 2, "covered": 1, "percent": 50.0 },
            "branches": { "count": 2, "covered": 1, "notcovered": 1, "percent": 50.0 }
          }
        }
      ],
      "totals": {
        "lines": { "count": 6, "covered": 5, "percent": 83.33333333333334 },
        "branches": { "count": 8, "covered": 7, "notcovered": 1, "percent": 87.5 }
      }
    }
  ]
}"#;
    let xml = llvm_json_to_cobertura_xml(sample_llvm_json).unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xml.contains("line-rate=\"0.833333\""), "{xml}");
    assert!(xml.contains("branch-rate=\"0.875000\""), "{xml}");
    assert!(
        xml.contains("lines-covered=\"5\" lines-valid=\"6\""),
        "{xml}"
    );
    assert!(
        xml.contains("branches-covered=\"7\" branches-valid=\"8\""),
        "{xml}"
    );
    assert!(
        xml.contains(
            "<line number=\"10\" hits=\"4\" branch=\"true\" condition-coverage=\"100% (6/6)\"/>"
        ),
        "{xml}"
    );
    assert!(
        xml.contains(
            "<line number=\"5\" hits=\"1\" branch=\"true\" condition-coverage=\"50% (1/2)\"/>"
        ),
        "{xml}"
    );
    assert!(
        xml.contains("filename=\"src/aux&amp;&lt;check&gt;.rs\""),
        "{xml}"
    );

    assert!(llvm_json_to_cobertura_xml("not json").is_err());
    assert!(llvm_json_to_cobertura_xml("{}").is_err());
}

#[test]
fn render_audit_manifest_json_emits_valid_parseable_manifest() {
    let manifest = AuditManifest {
        target: DEFAULT_TARGET.to_string(),
        target_profile: TC3XX_PROFILE.name.to_string(),
        runner: RunnerKind::None,
        elf: PathBuf::from("build/mcdc/app.elf"),
        objects: Vec::new(),
        profraw_inputs: vec![
            PathBuf::from("build/mcdc/a.profraw"),
            PathBuf::from("build/mcdc/b.profraw"),
        ],
        profdata: PathBuf::from("build/bundle/coverage.profdata"),
        artifacts: GeneratedArtifacts {
            html: Some(PathBuf::from("build/bundle/html/index.html")),
            lcov: Some(PathBuf::from("build/bundle/coverage.info")),
            llvm_json: Some(PathBuf::from("build/bundle/coverage.llvm.json")),
            cobertura: Some(PathBuf::from("build/bundle/cobertura.xml")),
            waiver_register: Some(PathBuf::from("build/bundle/waiver-register.json")),
        },
        c_cpp_instrumentation: CCppInstrumentationStatus {
            mode: "mcdc".to_string(),
            c_cpp_units_detected: vec!["sensor_c.c".to_string(), "ctrl_cpp.cpp".to_string()],
            c_cpp_mapped_files: vec!["sensor_c.c".to_string(), "ctrl_cpp.cpp".to_string()],
            missing_c_cpp_coverage: false,
            warning: None,
        },
        summary: CoverageSummary {
            region_pct: Some(100.0),
            function_pct: Some(100.0),
            line_pct: Some(100.0),
            branch_pct: Some(100.0),
            mcdc_pct: Some(100.0),
        },
        adjusted_summary: CoverageSummary {
            region_pct: Some(100.0),
            function_pct: Some(100.0),
            line_pct: Some(100.0),
            branch_pct: Some(100.0),
            mcdc_pct: Some(100.0),
        },
        waivers: WaiverReport::default(),
        thresholds: ThresholdConfig::default(),
        verdict: ThresholdVerdict {
            passed: true,
            failures: Vec::new(),
        },
    };
    let rendered = render_audit_manifest_json(&manifest);
    let parsed = parse_json(&rendered).expect("manifest JSON must parse cleanly");
    let obj = parsed.as_object().unwrap();
    assert_eq!(
        obj.get("target").and_then(JsonValue::as_str),
        Some(DEFAULT_TARGET)
    );
    assert_eq!(
        obj.get("target_profile").and_then(JsonValue::as_str),
        Some("tc3xx")
    );
    let c_cpp = obj
        .get("c_cpp_instrumentation")
        .and_then(JsonValue::as_object)
        .unwrap();
    assert_eq!(c_cpp.get("mode").and_then(JsonValue::as_str), Some("mcdc"));
    assert_eq!(
        c_cpp
            .get("missing_c_cpp_coverage")
            .and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        obj.get("profraw_inputs")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        2
    );
    let artifacts = obj.get("artifacts").and_then(JsonValue::as_object).unwrap();
    assert_eq!(
        artifacts.get("html").and_then(JsonValue::as_str),
        Some("build/bundle/html/index.html")
    );
    assert_eq!(
        artifacts.get("cobertura").and_then(JsonValue::as_str),
        Some("build/bundle/cobertura.xml")
    );
    let verdict = obj.get("verdict").and_then(JsonValue::as_object).unwrap();
    assert_eq!(
        verdict.get("passed").and_then(JsonValue::as_bool),
        Some(true)
    );
}

#[test]
fn build_cargo_mcdc_command_exports_cov_mode_and_zero_z_flags() {
    let cfg = CliConfig {
        target: "tricore-tc162-unknown-none-eabi".to_string(),
        ..CliConfig::default()
    };
    let tc = ToolchainPaths {
        rustc: PathBuf::from("/nonexistent/rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let cmd = build_cargo_mcdc_command(&cfg, &tc);
    let envs: BTreeMap<String, String> = cmd
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
        .collect();

    assert_eq!(
        envs.get(ENV_RUSTAUTO_COV_MODE).map(String::as_str),
        Some("mcdc")
    );
    let rustflags = envs
        .get("CARGO_ENCODED_RUSTFLAGS")
        .expect("CARGO_ENCODED_RUSTFLAGS set");
    assert!(
        cmd.get_envs().any(|(k, v)| k == "RUSTFLAGS" && v.is_none()),
        "RUSTFLAGS must be cleared when CARGO_ENCODED_RUSTFLAGS is set"
    );
    let parts: Vec<&str> = rustflags.split('\x1f').collect();
    assert!(
        parts
            .windows(2)
            .any(|w| w == ["-C", "instrument-coverage=mcdc"])
    );
    assert!(parts.windows(2).any(|w| w == ["-C", "opt-level=0"]));
    assert!(parts.contains(&"-g"));
    assert!(
        !parts.iter().any(|p| p.starts_with("-Z")),
        "CARGO_ENCODED_RUSTFLAGS must not contain unstable -Z flags: {parts:?}"
    );
}

#[test]
fn parse_config_includes_build_and_target_rustflags() {
    let cfg = "\
[build]
rustflags = [\"-C\", \"link-arg=-Map=out.map\"]
[target.tricore-tc162-unknown-none-eabi]
rustflags = [\"-C\", \"link-arg=-Tmem.x\"]
";
    assert_eq!(
        parse_target_rustflags_from_config(cfg, "tricore-tc162-unknown-none-eabi"),
        vec!["-C", "link-arg=-Map=out.map", "-C", "link-arg=-Tmem.x"]
    );
}

#[test]
fn run_qemu_rsp_session_rejects_z0_error_and_premature_exit() {
    let run_mock = |z0_reply: &'static str, c_reply: &'static str| -> Result<Vec<u8>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut r = BufReader::new(stream);
            while let Ok(pkt) = recv_rsp_packet(&mut r) {
                if pkt.starts_with("Z0,") {
                    r.get_mut().write_all(&encode_rsp_packet(z0_reply)).unwrap();
                    if z0_reply != "OK" {
                        break;
                    }
                } else if pkt == "c" {
                    r.get_mut().write_all(&encode_rsp_packet(c_reply)).unwrap();
                    break;
                }
            }
        });
        let client = TcpStream::connect(addr).unwrap();
        let mut reader = BufReader::new(client);
        let res = run_qemu_rsp_session(&mut reader, 0x1000, 0x2000, QemuLenSource::TriCoreRegD2, 2);
        drop(reader);
        srv.join().unwrap();
        res
    };

    let z0_err = run_mock("E01", "T05").unwrap_err();
    assert!(z0_err.contains("Z0"), "z0_err={z0_err}");
    let exit_err = run_mock("OK", "W00").unwrap_err();
    assert!(exit_err.contains("prematurely"), "exit_err={exit_err}");
}

#[test]
fn resolves_target_profiles_from_target_triple_and_explicit_override() {
    assert_eq!(
        resolve_target_profile("tricore-tc162-unknown-none-eabi", None).unwrap(),
        &TC3XX_PROFILE
    );
    assert_eq!(
        resolve_target_profile("tricore-tc18-unknown-none-eabi", None).unwrap(),
        &TC4D9XP_PROFILE
    );
    assert_eq!(
        resolve_target_profile("rh850-g4mh-unknown-none-eabi", None).unwrap(),
        &RH850_U2B24E_PROFILE
    );
    assert_eq!(
        resolve_target_profile("rh850-g3m-unknown-none-ccrh", None).unwrap(),
        &RH850_U2B24E_PROFILE
    );
    assert_eq!(
        resolve_target_profile("tricore-tc162-unknown-none-eabi", Some("tc4d9xp")).unwrap(),
        &TC4D9XP_PROFILE
    );
    assert!(resolve_target_profile("x86_64-unknown-linux-gnu", None).is_err());
    assert!(lookup_target_profile("unknown-chip").is_err());

    // CLI parsing auto-selects RH850 mailbox and QEMU defaults unless overridden.
    let rh_cfg = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "winidea",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(rh_cfg.winidea.mailbox_addr, RH850_U2B24E_MAILBOX_ADDR);
    assert_eq!(rh_cfg.qemu_bin, "qemu-system-rh850");
    assert_eq!(rh_cfg.qemu_cpu, "rh850g4mh");
}

fn build_profile_test_elf32(
    e_machine: u16,
    entry: u32,
    phdrs: &[(u32, u32, u32, u32, u32)],
    extra_payload_len: usize,
) -> Vec<u8> {
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, e_machine);
    builder.entry(entry).extra_zero_payload(extra_payload_len);
    for &(p_type, p_offset, p_paddr, p_filesz, p_memsz) in phdrs {
        builder.add_phdr(ProgramHeaderSpec::raw(
            p_type, p_offset, p_paddr, p_filesz, p_memsz,
        ));
    }
    builder.build()
}

#[test]
fn elf32_ram_window_validation_covers_tc4d9xp_tc3xx_and_rh850_u2b24e() {
    let data_off = (52 + 2 * 32) as u32;

    // 1. TC4D9XP accepts PSPR0 + DSPR0 (0x7001_0000..0x7003_8000) and rejects lower DSPR0 (0x7000_0000).
    let tc4_ok = build_profile_test_elf32(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[
            (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
            (rustauto_elf::PT_LOAD, data_off + 16, 0x7001_0000, 8, 0x1000),
        ],
        64,
    );
    validate_winidea_elf32_for_profile(
        &tc4_ok,
        0x7010_0020,
        0x7002_0000,
        DEFAULT_HIL_MAILBOX_ADDR,
        &TC4D9XP_PROFILE,
    )
    .unwrap();

    let tc4_oob = build_profile_test_elf32(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[
            (rustauto_elf::PT_LOAD, data_off, 0x7010_0000, 16, 16),
            (rustauto_elf::PT_LOAD, data_off + 16, 0x7000_0000, 8, 0x1000),
        ],
        64,
    );
    assert!(
        validate_winidea_elf32_for_profile(
            &tc4_oob,
            0x7010_0020,
            0x7002_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
            &TC4D9XP_PROFILE,
        )
        .unwrap_err()
        .contains("refusing non-RAM")
    );

    // 2. TC3xx accepts DSPR0 starting at 0x7000_0000..0x7003_C000 and rejects PFLASH (0x8000_0000).
    validate_winidea_elf32_for_profile(
        &tc4_oob,
        0x7010_0020,
        0x7003_9000,
        DEFAULT_HIL_MAILBOX_ADDR,
        &TC3XX_PROFILE,
    )
    .unwrap();
    let tc3_pflash = build_profile_test_elf32(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[
            (rustauto_elf::PT_LOAD, data_off, 0x8000_0000, 16, 16),
            (rustauto_elf::PT_LOAD, data_off + 16, 0x7000_0000, 8, 8),
        ],
        64,
    );
    assert!(
        validate_winidea_elf32_for_profile(
            &tc3_pflash,
            0x7010_0020,
            0x7001_0000,
            DEFAULT_HIL_MAILBOX_ADDR,
            &TC3XX_PROFILE,
        )
        .unwrap_err()
        .contains("refusing non-RAM")
    );

    // 3. RH850/U2B24E accepts Cluster RAM (0xFE00_0000..0xFE06_0000) + Local RAM (0xFDE0_0000..0xFDE1_0000)
    //    and rejects Code Flash (0x0000_0000) or TC4D9XP RAM (0x7010_0000).
    let rh_ok = build_profile_test_elf32(
        rustauto_elf::EM_V800,
        0xFE00_0000,
        &[
            (rustauto_elf::PT_LOAD, data_off, 0xFE00_0000, 16, 16),
            (rustauto_elf::PT_LOAD, data_off + 16, 0xFDE0_0100, 8, 0x1000),
        ],
        64,
    );
    validate_winidea_elf32_for_profile(
        &rh_ok,
        0xFE00_0040,
        0xFDE0_2000,
        RH850_U2B24E_MAILBOX_ADDR,
        &RH850_U2B24E_PROFILE,
    )
    .unwrap();

    let rh_flash = build_profile_test_elf32(
        rustauto_elf::EM_V800,
        0xFE00_0000,
        &[
            (rustauto_elf::PT_LOAD, data_off, 0x0000_0000, 16, 16),
            (rustauto_elf::PT_LOAD, data_off + 16, 0xFDE0_0100, 8, 8),
        ],
        64,
    );
    assert!(
        validate_winidea_elf32_for_profile(
            &rh_flash,
            0xFE00_0040,
            0xFDE0_2000,
            RH850_U2B24E_MAILBOX_ADDR,
            &RH850_U2B24E_PROFILE,
        )
        .unwrap_err()
        .contains("refusing non-RAM")
    );
}

fn build_elf32_with_load_and_symbols(
    e_machine: u16,
    entry: u32,
    phdrs: &[(u32, u32, u32)],   // (p_paddr, p_filesz, p_memsz)
    symbols: &[(&str, u32, u8)], // (name, st_value, st_info)
    extra_sections: &[(&str, &[u8])],
) -> Vec<u8> {
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SectionSpec, SymbolSpec};
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, e_machine);
    builder.entry(entry).with_symtab();
    for &(p_paddr, p_filesz, p_memsz) in phdrs {
        builder.add_phdr(ProgramHeaderSpec::load_fill(
            p_paddr, p_filesz, p_memsz, 0xAA,
        ));
    }
    for &(name, val, info) in symbols {
        builder.add_symbol(SymbolSpec::typed(name, val, 4, info, 1));
    }
    for &(name, data) in extra_sections {
        builder.add_section(SectionSpec::progbits(name, data));
    }
    builder.build()
}

#[test]
fn winidea_bridge_sets_psw_for_tricore_and_skips_psw_with_rh850_mailbox() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_winidea_mock_bridge").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    let py_pkg = tmp.join("mock_py/isystem");
    fs::create_dir_all(&py_pkg).unwrap();
    fs::write(py_pkg.join("__init__.py"), "").unwrap();

    let mock_connect_py = r#"
import json, os, struct
from pathlib import Path

LOG_PATH = Path(os.environ["MOCK_IC_LOG"])
PROFRAW_SIZE = 192
MAILBOX_MAGIC = 0xC0DE0010

class IConnectDebug:
    fMonitor = 0

class CValueType:
    def __init__(self, bits, val):
        self.bits = bits
        self.val = val

def VectorBYTE(b):
    return bytes(b)

class ConnectionMgr:
    def connect(self, host, port):
        pass
    def disconnect(self):
        pass

class CSessionCtrl:
    def __init__(self, cmgr):
        pass
    def begin_attach(self):
        pass

class CExecutionController:
    def __init__(self, cmgr):
        pass
    def reset(self):
        pass
    def waitUntilStopped(self, timeout_ms):
        return True
    def runUntilAddress(self, area, addr):
        pass
    def run(self):
        pass
    def stop(self):
        pass

class CDataController:
    def __init__(self, cmgr):
        self.events = []
    def _record(self, ev):
        with LOG_PATH.open("a", encoding="utf-8") as f:
            f.write(json.dumps(ev) + "\n")
    def writeMemory(self, flags, area, addr, size, bpa, payload):
        self._record({"op": "writeMemory", "addr": addr, "size": size})
    def writeRegister(self, flags, name, val):
        self._record({"op": "writeRegister", "name": name, "val": val.val})
    def readMemory(self, flags, area, addr, size, bpa):
        self._record({"op": "readMemory", "addr": addr, "size": size})
        if size == 16:
            return struct.pack("<IIII", MAILBOX_MAGIC, PROFRAW_SIZE, 0, 1)
        return b"\xab" * size
"#;
    fs::write(py_pkg.join("connect.py"), mock_connect_py).unwrap();

    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let py_path = tmp.join("mock_py");

    // 1. TriCore TC4D9XP profile: must write PSW=0x00000B80 and read mailbox 0x70030000.
    let tc4_elf = tmp.join("tc4d9.elf");
    let tc4_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
        &[
            ("_halt", 0x7010_0010, 0x12),
            ("g_prof_buf", 0x7002_0000, 0x11),
        ],
        &[],
    );
    fs::write(&tc4_elf, &tc4_bytes).unwrap();
    let tc4_log = tmp.join("tc4.log");
    let tc4_out = tmp.join("tc4.profraw");
    let tc4_cfg = parse_args(&svec(&[
        "--target",
        "tricore-tc18-unknown-none-eabi",
        "--runner",
        "winidea",
    ]))
    .unwrap()
    .unwrap();
    let n = extract_profile_winidea_with_python(
        &tc4_elf,
        &tc4_out,
        &tc4_cfg,
        &tc,
        "python3",
        &[
            ("PYTHONPATH", py_path.to_str().unwrap()),
            ("MOCK_IC_LOG", tc4_log.to_str().unwrap()),
        ],
    )
    .expect("TriCore mock winIDEA extraction");
    assert_eq!(n, 192);
    let tc4_events = fs::read_to_string(&tc4_log).unwrap();
    assert!(
        tc4_events.contains("\"name\": \"PSW\", \"val\": 2944"),
        "expected PSW=0x00000B80 (2944) write for TriCore, got:\n{tc4_events}"
    );
    assert!(
        tc4_events.contains("\"op\": \"readMemory\", \"addr\": 1879244800, \"size\": 16"),
        "expected mailbox read at 0x70030000 (1879244800), got:\n{tc4_events}"
    );

    // 2. RH850/U2B24E profile: must NOT write PSW and must use mailbox 0xFDE00000.
    let rh_elf = tmp.join("rh850.elf");
    let rh_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_V800,
        0xFE00_0000,
        &[(0xFE00_0000, 16, 16), (0xFDE0_0100, 8, 0x1000)],
        &[
            ("_halt", 0xFE00_0020, 0x12),
            ("g_prof_buf", 0xFDE0_2000, 0x11),
        ],
        &[],
    );
    fs::write(&rh_elf, &rh_bytes).unwrap();
    let rh_log = tmp.join("rh850.log");
    let rh_out = tmp.join("rh850.profraw");
    let rh_cfg = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "winidea",
    ]))
    .unwrap()
    .unwrap();
    let n_rh = extract_profile_winidea_with_python(
        &rh_elf,
        &rh_out,
        &rh_cfg,
        &tc,
        "python3",
        &[
            ("PYTHONPATH", py_path.to_str().unwrap()),
            ("MOCK_IC_LOG", rh_log.to_str().unwrap()),
        ],
    )
    .expect("RH850 mock winIDEA extraction");
    assert_eq!(n_rh, 192);
    let rh_events = fs::read_to_string(&rh_log).unwrap();
    assert!(
        !rh_events.contains("\"PSW\""),
        "RH850 profile must skip TriCore PSW register write, got:\n{rh_events}"
    );
    assert!(
        rh_events.contains("\"name\": \"PC\", \"val\": 4261412864"),
        "expected PC=0xFE000000 (4261412864) write for RH850, got:\n{rh_events}"
    );
    assert!(
        rh_events.contains("\"op\": \"readMemory\", \"addr\": 4259315712, \"size\": 16"),
        "expected RH850 mailbox read at 0xFDE00000 (4259315712), got:\n{rh_events}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn qemu_profile_dispatch_and_non_tricore_rsp_length_retrieval() {
    // 1. Verify QEMU command construction dispatches by profile (no hardcoded tricore_testboard).
    let rh_cfg = parse_args(&svec(&["--target", "rh850-g4mh-unknown-none-eabi"]))
        .unwrap()
        .unwrap();
    let rh_profile = rh_cfg.resolve_profile().unwrap();
    let (rh_bin, rh_args) =
        build_qemu_command_args(&rh_cfg, rh_profile, Path::new("/tmp/rh850.elf"), 12345);
    assert_eq!(rh_bin, "qemu-system-rh850");
    assert_eq!(rh_args[0], "-M");
    assert_eq!(rh_args[1], "rh850-u2b24e");
    assert!(!rh_args.iter().any(|a| a == "tricore_testboard"));
    assert_eq!(rh_args[2], "-cpu");
    assert_eq!(rh_args[3], "rh850g4mh");

    // 2. Verify GDB-RSP session for RH850 reads length from symbol/mailbox and never sends 'g'.
    let buf_addr: u32 = 0xFDE0_2000;
    let mbox_addr: u32 = RH850_U2B24E_MAILBOX_ADDR;
    let payload = make_valid_profraw_v10_bytes();
    let payload_len = payload.len() as u32;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server_payload = payload.clone();
    let server = thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        conn.set_nodelay(true).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut srv_reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, conn);
        let mut seen_cmds = Vec::new();
        while let Ok(pkt) = recv_rsp_packet(&mut srv_reader) {
            seen_cmds.push(pkt.clone());
            if pkt.starts_with("Z0,") {
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet("OK"))
                    .unwrap();
            } else if pkt == "c" {
                srv_reader
                    .get_mut()
                    .write_all(&encode_rsp_packet("T05"))
                    .unwrap();
            } else if pkt.starts_with('m') {
                let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                if req_addr == mbox_addr && req_len == 16 {
                    let mut mb = Vec::with_capacity(16);
                    mb.extend_from_slice(&WINIDEA_MAILBOX_MAGIC.to_le_bytes());
                    mb.extend_from_slice(&payload_len.to_le_bytes());
                    mb.extend_from_slice(&0u32.to_le_bytes());
                    mb.extend_from_slice(&1u32.to_le_bytes());
                    let reply = encode_hex_lower(&mb);
                    srv_reader
                        .get_mut()
                        .write_all(&encode_rsp_packet(&reply))
                        .unwrap();
                } else {
                    let off = (req_addr - buf_addr) as usize;
                    let reply = encode_hex_lower(&server_payload[off..off + req_len]);
                    srv_reader
                        .get_mut()
                        .write_all(&encode_rsp_packet(&reply))
                        .unwrap();
                }
            } else if pkt == "k" {
                break;
            }
        }
        seen_cmds
    });

    let client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, client);
    let got = run_qemu_rsp_session(
        &mut reader,
        0xFE00_0020,
        buf_addr,
        QemuLenSource::Mailbox(mbox_addr),
        rh_profile.qemu_breakpoint_kind,
    )
    .unwrap();
    drop(reader);

    let seen_cmds = server.join().unwrap();
    assert_eq!(got, payload);
    assert!(
        !seen_cmds.iter().any(|c| c == "g"),
        "RH850 QEMU extraction must not request TriCore 'g' register dump: {seen_cmds:?}"
    );
    assert!(
        seen_cmds
            .iter()
            .any(|c| c == &format!("m{:x},10", RH850_U2B24E_MAILBOX_ADDR)),
        "expected mailbox memory read in RSP commands: {seen_cmds:?}"
    );
}

#[test]
fn inspect_c_cpp_instrumentation_warns_when_native_units_have_zero_covmap() {
    // ELF with C/C++ STT_FILE units but NO __llvm_covmap section -> warns.
    let uninstrumented = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[
            ("sensor_c.c", 0, STT_FILE),
            ("ctrl_cpp.cpp", 0, STT_FILE),
            ("main.rs", 0, STT_FILE),
        ],
        &[],
    );
    let rust_only_report =
        "Filename Regions Missed Cover\nmain.rs 7 0 100.00%\nTOTAL 7 0 100.00%\n";
    let status_missing =
        inspect_c_cpp_instrumentation(&uninstrumented, Some(rust_only_report), "mcdc");
    assert_eq!(
        status_missing.c_cpp_units_detected,
        vec!["ctrl_cpp.cpp", "sensor_c.c"]
    );
    assert!(status_missing.c_cpp_mapped_files.is_empty());
    assert!(status_missing.missing_c_cpp_coverage);
    assert!(
        status_missing
            .warning
            .as_deref()
            .unwrap()
            .contains("zero LLVM coverage mapping records")
    );

    // ELF with C/C++ STT_FILE units AND __llvm_covmap + C/C++ report rows -> clean.
    let instrumented = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[
            ("sensor_c.c", 0, STT_FILE),
            ("ctrl_cpp.cpp", 0, STT_FILE),
            ("main.rs", 0, STT_FILE),
        ],
        &[("__llvm_covmap", &[1, 2, 3, 4])],
    );
    let mixed_report = "\
Filename Regions Missed Cover
csrc/sensor_c.c 4 0 100.00%
csrc/ctrl_cpp.cpp 6 0 100.00%
src/main.rs 7 0 100.00%
TOTAL 17 0 100.00%
";
    let status_ok = inspect_c_cpp_instrumentation(&instrumented, Some(mixed_report), "mcdc");
    assert!(!status_ok.missing_c_cpp_coverage);
    assert!(status_ok.warning.is_none());
    assert_eq!(
        status_ok.c_cpp_mapped_files,
        vec!["csrc/ctrl_cpp.cpp", "csrc/sensor_c.c"]
    );
}

#[test]
fn preflight_rejects_rh850_default_qemu_and_allows_overrides_and_offline_modes() {
    // TargetProfile marks upstream QEMU support accurately.
    const {
        assert!(TC4D9XP_PROFILE.upstream_qemu_supported);
        assert!(TC3XX_PROFILE.upstream_qemu_supported);
        assert!(!RH850_U2B24E_PROFILE.upstream_qemu_supported);
    }

    // 1. Default RH850 with QEMU runner fails preflight and lists all alternatives.
    let rh_default = parse_args(&svec(&["--target", "rh850-g4mh-unknown-none-elf"]))
        .unwrap()
        .unwrap();
    let err = validate_runner_preflight(&rh_default).unwrap_err();
    assert!(
        err.contains("upstream QEMU does not ship an RH850 CPU emulator"),
        "err={err}"
    );
    for flag in [
        "--runner winidea",
        "--profraw",
        "--profraw-dir",
        "--reassemble-chunks",
        "--build-only",
        "--qemu-bin <path>",
    ] {
        assert!(
            err.contains(flag),
            "expected '{flag}' in preflight error:\n{err}"
        );
    }

    // 2. Explicit --qemu-bin bypasses RH850 upstream QEMU preflight rejection.
    let rh_custom_qemu = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-elf",
        "--qemu-bin",
        "/opt/custom/qemu-system-rh850",
    ]))
    .unwrap()
    .unwrap();
    assert!(validate_runner_preflight(&rh_custom_qemu).is_ok());

    // 3. Offline inputs, --build-only, and --runner winidea pass preflight on RH850.
    for args in [
        &["--target", "rh850-g4mh-unknown-none-elf", "--build-only"][..],
        &[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--runner",
            "winidea",
        ][..],
        &[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--profraw",
            "a.profraw",
        ][..],
        &[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--profraw-dir",
            "captures",
        ][..],
        &[
            "--target",
            "rh850-g4mh-unknown-none-elf",
            "--reassemble-chunks",
            "chunks",
        ][..],
        &["--target", "tricore-tc162-unknown-none-eabi"][..],
    ] {
        let cfg = parse_args(&svec(args)).unwrap().unwrap();
        assert!(
            validate_runner_preflight(&cfg).is_ok(),
            "expected preflight Ok for args={args:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn extract_profile_qemu_reports_missing_binary_early_exit_timeout_and_rsp_stderr() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    let _tmp_guard = PrivateTempDir::new("rustauto_cov_qemu_diag_test").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();

    let elf_path = tmp.join("test_app.elf");
    let elf_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
        &[
            ("_halt", 0x7010_0010, 0x12),
            ("g_prof_buf", 0x7002_0000, 0x11),
        ],
        &[],
    );
    fs::write(&elf_path, &elf_bytes).unwrap();
    let out_profraw = tmp.join("out.profraw");
    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };

    let write_script = |name: &str, body: &str| -> PathBuf {
        let p = tmp.join(name);
        fs::write(&p, body).unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).unwrap();
        p
    };

    // 1. Nonexistent --qemu-bin prints binary path, command, and recovery hints.
    let missing_bin = tmp.join("definitely-missing-qemu-bin");
    let cfg_missing = parse_args(&svec(&[
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--qemu-bin",
        missing_bin.to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let err_missing = extract_profile_qemu(&elf_path, &out_profraw, &cfg_missing, &tc).unwrap_err();
    assert!(
        err_missing.contains(missing_bin.to_str().unwrap()),
        "err_missing={err_missing}"
    );
    assert!(
        err_missing.contains("command:"),
        "err_missing={err_missing}"
    );
    assert!(
        err_missing.contains("--qemu-bin"),
        "err_missing={err_missing}"
    );

    // 2. Failing mock script exits quickly (< 250ms) with exit status, command, and stderr.
    let fail_script = write_script(
        "mock_qemu_fail.sh",
        "#!/bin/sh\necho 'qemu-mock: unsupported machine model foo' >&2\nexit 42\n",
    );
    let cfg_fail = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-elf",
        "--qemu-bin",
        fail_script.to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let start = Instant::now();
    let err_fail = extract_profile_qemu(&elf_path, &out_profraw, &cfg_fail, &tc).unwrap_err();
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_millis(250),
        "expected early QEMU exit to abort in <250ms, took {elapsed:?}"
    );
    assert!(
        err_fail.contains("42"),
        "expected exit code 42 in error:\n{err_fail}"
    );
    assert!(
        err_fail.contains("command:"),
        "expected command line in error:\n{err_fail}"
    );
    assert!(
        err_fail.contains("qemu-mock: unsupported machine model foo"),
        "expected captured stderr in error:\n{err_fail}"
    );

    // 3. Verbose stderr (> MAX_QEMU_STDERR_BYTES) drains without blocking and reports truncation.
    let verbose_script = write_script(
        "mock_qemu_verbose.sh",
        "#!/bin/sh\npython3 -c 'import sys; sys.stderr.write(\"E\" * 32768 + \"\\n\")'\nexit 7\n",
    );
    let cfg_verbose = parse_args(&svec(&[
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--qemu-bin",
        verbose_script.to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let err_verbose = extract_profile_qemu(&elf_path, &out_profraw, &cfg_verbose, &tc).unwrap_err();
    assert!(
        err_verbose.contains("truncated"),
        "expected truncation notice:\n{err_verbose}"
    );
    assert!(err_verbose.contains("EEEE"), "err_verbose={err_verbose}");

    // 4. Timeout diagnostics include invoked command and captured stderr.
    let hang_script = write_script(
        "mock_qemu_hang.sh",
        "#!/bin/sh\necho 'qemu-mock: waiting forever without opening gdb port' >&2\nexec sleep 10\n",
    );
    let cfg_hang = parse_args(&svec(&[
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--qemu-bin",
        hang_script.to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let err_timeout = extract_profile_qemu_with_timeout(
        &elf_path,
        &out_profraw,
        &cfg_hang,
        &tc,
        4,
        Duration::from_millis(25),
    )
    .unwrap_err();
    assert!(
        err_timeout.contains("could not connect to QEMU GDB-RSP server"),
        "err_timeout={err_timeout}"
    );
    assert!(
        err_timeout.contains("command:"),
        "err_timeout={err_timeout}"
    );
    assert!(
        err_timeout.contains("qemu-mock: waiting forever without opening gdb port"),
        "err_timeout={err_timeout}"
    );

    // 5. RSP session failure includes captured stderr and command.
    let rsp_drop_script = write_script(
        "mock_qemu_rsp_drop.sh",
        r#"#!/usr/bin/env python3
import socket, sys
port = None
for i, arg in enumerate(sys.argv):
    if arg == "-gdb" and i + 1 < len(sys.argv):
        port = int(sys.argv[i + 1].rsplit(":", 1)[1])
sys.stderr.write("qemu-mock: fatal guest crash during rsp\n")
sys.stderr.flush()
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", port))
s.listen(1)
conn, _ = s.accept()
conn.close()
s.close()
sys.exit(1)
"#,
    );
    let cfg_rsp_drop = parse_args(&svec(&[
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--qemu-bin",
        rsp_drop_script.to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let err_rsp = extract_profile_qemu(&elf_path, &out_profraw, &cfg_rsp_drop, &tc).unwrap_err();
    assert!(
        err_rsp.contains("QEMU GDB-RSP"),
        "expected RSP failure message:\n{err_rsp}"
    );
    assert!(err_rsp.contains("command:"), "err_rsp={err_rsp}");
    assert!(
        err_rsp.contains("qemu-mock: fatal guest crash during rsp"),
        "expected captured stderr in RSP failure:\n{err_rsp}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn lookup_symbols_with_fallback_spawns_llvm_nm_at_most_once() {
    use std::os::unix::fs::PermissionsExt;

    let _tmp_guard = PrivateTempDir::new("rustauto_cov_batch_nm").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();
    let elf_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[
            ("_halt", 0x7010_0000, rustauto_elf::STT_FUNC),
            ("g_prof_buf", 0x7010_0100, 1),
        ],
        &[],
    );
    let elf_path = tmp.join("test.elf");
    fs::write(&elf_path, &elf_bytes).unwrap();

    let counter_path = tmp.join("nm_calls.txt");
    let fake_nm = tmp.join("fake-llvm-nm.sh");
    let nm_script = format!(
        "#!/bin/sh\necho x >> '{}'\nprintf '70100200 D g_prof_len\\n70100300 D HIL_MAILBOX\\n70100400 T extra_sym\\n'\n",
        counter_path.display()
    );
    fs::write(&fake_nm, nm_script).unwrap();
    let mut perms = fs::metadata(&fake_nm).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&fake_nm, perms).unwrap();

    // 1. All needed symbols present in .symtab -> 0 llvm-nm invocations.
    let hit = lookup_symbols_with_fallback_bytes(
        &elf_path,
        &elf_bytes,
        &["_halt", "g_prof_buf"],
        2,
        2,
        &fake_nm,
    )
    .unwrap();
    assert_eq!(hit, vec![Some(0x7010_0000), Some(0x7010_0100)]);
    assert!(
        !counter_path.exists(),
        "llvm-nm must not be spawned when all symbols are in .symtab"
    );

    // 2. Multiple missing symbols -> llvm-nm spawned exactly ONCE.
    let mixed = lookup_symbols_with_fallback_bytes(
        &elf_path,
        &elf_bytes,
        &["_halt", "extra_sym", "g_prof_len", "HIL_MAILBOX"],
        2,
        3,
        &fake_nm,
    )
    .unwrap();
    assert_eq!(
        mixed,
        vec![
            Some(0x7010_0000),
            Some(0x7010_0400),
            Some(0x7010_0200),
            Some(0x7010_0300),
        ]
    );
    let calls = fs::read_to_string(&counter_path).unwrap().lines().count();
    assert_eq!(calls, 1, "expected exactly 1 llvm-nm invocation");

    // 3. Optional symbol missing + failing llvm-nm -> required symbols still succeed.
    let failing_nm = tmp.join("failing-llvm-nm.sh");
    fs::write(&failing_nm, "#!/bin/sh\nexit 1\n").unwrap();
    let mut perms2 = fs::metadata(&failing_nm).unwrap().permissions();
    perms2.set_mode(0o755);
    fs::set_permissions(&failing_nm, perms2).unwrap();

    let opt_miss = lookup_symbols_with_fallback_bytes(
        &elf_path,
        &elf_bytes,
        &["_halt", "g_prof_buf", "g_prof_len", "HIL_MAILBOX"],
        2,
        3,
        &failing_nm,
    )
    .unwrap();
    assert_eq!(
        opt_miss,
        vec![Some(0x7010_0000), Some(0x7010_0100), None, None]
    );

    // 4. Required symbol missing + failing llvm-nm -> returns Err.
    let req_miss = lookup_symbols_with_fallback_bytes(
        &elf_path,
        &elf_bytes,
        &["_halt", "missing_req"],
        2,
        2,
        &failing_nm,
    );
    assert!(req_miss.is_err());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn detect_elf32_c_cpp_units_scans_stt_file_and_debug_str_fallback() {
    let elf_with_stt_file = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[
            ("not_a_file.c", 0x7010_0000, rustauto_elf::STT_FUNC),
            ("driver.c", 0, STT_FILE),
            ("driver.c", 0, STT_FILE),
            ("controller.cpp", 0, STT_FILE),
            ("lib.rs", 0, STT_FILE),
        ],
        &[],
    );
    assert_eq!(
        detect_elf32_c_cpp_units(&elf_with_stt_file),
        vec!["controller.cpp", "driver.c"]
    );

    // When no STT_FILE C/C++ symbols exist, falls back to .debug_str.
    let elf_debug_str = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("main.rs", 0, STT_FILE)],
        &[(".debug_str", b"main.rs\0hal/can_bus.cxx\0-O2\0")],
    );
    assert_eq!(
        detect_elf32_c_cpp_units(&elf_debug_str),
        vec!["hal/can_bus.cxx"]
    );
}

#[test]
fn parse_build_target_and_rustflags_handle_quotes_comments_and_target_dir() {
    let cfg = r#"
[build]
target-dir = "target/custom" # must not match `target`
target = "tricore-tc18-unknown-none-eabi" # inline comment
rustflags = "-C link-arg=-Map=global.map"

[target.'tricore-tc18-unknown-none-eabi']
rustflags = [
  "-C", "link-arg=-Ttc4dx#ram.ld", # comment after string containing '#'
  '-C', 'link-arg=-l:start.o',
]

[target."rh850-g4mh-unknown-none-eabi"]
rustflags = ["-C", "link-arg=-Trh850.ld"]
"#;
    assert_eq!(
        parse_build_target_from_config(cfg).as_deref(),
        Some("tricore-tc18-unknown-none-eabi")
    );
    assert_eq!(
        parse_target_rustflags_from_config(cfg, "tricore-tc18-unknown-none-eabi"),
        vec![
            "-C",
            "link-arg=-Map=global.map",
            "-C",
            "link-arg=-Ttc4dx#ram.ld",
            "-C",
            "link-arg=-l:start.o",
        ]
    );
    assert_eq!(
        parse_target_rustflags_from_config(cfg, "rh850-g4mh-unknown-none-eabi"),
        vec![
            "-C",
            "link-arg=-Map=global.map",
            "-C",
            "link-arg=-Trh850.ld",
        ]
    );
    assert_eq!(
        target_rustflags_env_var("tricore-tc18-unknown-none-eabi"),
        "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS"
    );
}

#[test]
fn parse_target_rustflags_evaluates_cfg_predicates_and_rejects_subtables_and_malformed() {
    let cfg = r#"
[target.'cfg(target_os = "none")']
rustflags = ["-C", "link-arg=-Tbaremetal.ld"]

[target.'cfg(all(target_arch = "tricore", target_abi = "eabi", target_pointer_width = "32", target_endian = "little"))']
rustflags = ["-C", "link-arg=-Ttricore-eabi.ld"]

[target.'cfg(any(target_arch = "rh850", target_arch = "tricore",))']
rustflags = ["-C", "link-arg=-l:auto_crt0.o"]

[target.'cfg(not(target_os = "linux"))']
rustflags = ["-C", "link-arg=--no-linux"]

[target.'cfg(all())']
rustflags = ["-C", "link-arg=--always-on"]

[target.'cfg(any())']
rustflags = ["-C", "link-arg=--never-on"]

[target."cfg(target_os = \"none\")"]
rustflags = ["-C", "link-arg=--escaped-double-quoted"]

[target.'cfg(target_arch = "rh850")']
rustflags = ["-C", "link-arg=--rh850-only"]

[target.'cfg(unix)']
rustflags = ["-C", "link-arg=--unix-only"]

[target.'cfg(target_os = "none")'.env]
rustflags = ["-C", "link-arg=--must-ignore-single-subtable"]

[target."cfg(target_os = \"none\")".env]
rustflags = ["-C", "link-arg=--must-ignore-double-subtable"]

[target.'cfg(not(target_os = "none", target_arch = "tricore"))']
rustflags = ["-C", "link-arg=--must-ignore-malformed"]

[target.'cfg(target_vendor = "unknown")']
rustflags = ["-C", "link-arg=--after-malformed"]
"#;

    assert_eq!(
        parse_target_rustflags_from_config(cfg, "tricore-tc18-unknown-none-eabi"),
        vec![
            "-C",
            "link-arg=-Tbaremetal.ld",
            "-C",
            "link-arg=-Ttricore-eabi.ld",
            "-C",
            "link-arg=-l:auto_crt0.o",
            "-C",
            "link-arg=--no-linux",
            "-C",
            "link-arg=--always-on",
            "-C",
            "link-arg=--escaped-double-quoted",
            "-C",
            "link-arg=--after-malformed",
        ]
    );

    assert_eq!(
        parse_target_rustflags_from_config(cfg, "rh850-g4mh-unknown-none-ccrh"),
        vec![
            "-C",
            "link-arg=-Tbaremetal.ld",
            "-C",
            "link-arg=-l:auto_crt0.o",
            "-C",
            "link-arg=--no-linux",
            "-C",
            "link-arg=--always-on",
            "-C",
            "link-arg=--escaped-double-quoted",
            "-C",
            "link-arg=--rh850-only",
            "-C",
            "link-arg=--after-malformed",
        ]
    );

    // Direct validation of malformed cfg syntax and subtable rejection.
    let facts = TargetCfgFacts::from_target_triple("tricore-tc18-unknown-none-eabi");
    assert_eq!(
        section_matches_target_with_cfg(
            r#"target.'cfg(target_os = "none")'.env"#,
            "tricore-tc18-unknown-none-eabi",
            &facts,
        ),
        Ok(false)
    );
    assert_eq!(
        section_matches_target_with_cfg(
            r#"target."cfg(target_os = \"none\")".env"#,
            "tricore-tc18-unknown-none-eabi",
            &facts,
        ),
        Ok(false)
    );
    for malformed in [
        r#"target.'cfg()'"#,
        r#"target.'cfg(not(target_os = "none", target_arch = "tricore"))'"#,
        r#"target.'cfg(target_os = "none"'"#,
        r#"target.'cfg(target_os = 123)'"#,
        r#"target.'cfg(all(target_os = "none")) trailing'"#,
    ] {
        assert!(
            section_matches_target_with_cfg(malformed, "tricore-tc18-unknown-none-eabi", &facts,)
                .is_err(),
            "expected malformed cfg header to return Err: {malformed}"
        );
    }

    // Verify rustc --print cfg output parsing (bare flags + multi-valued keys).
    let rustc_facts = TargetCfgFacts::from_rustc_output(
        r#"
debug_assertions
target_arch="tricore"
target_abi="eabi"
target_endian="little"
target_env=""
target_feature="tc18"
target_feature="fpu"
target_os="none"
target_pointer_width="32"
target_vendor="unknown"
"#,
    );
    assert!(rustc_facts.has_flag("debug_assertions"));
    assert!(!rustc_facts.has_flag("unix"));
    assert!(rustc_facts.matches_kv("target_feature", "tc18"));
    assert!(rustc_facts.matches_kv("target_feature", "fpu"));
    assert!(rustc_facts.matches_kv("target_env", ""));
    assert_eq!(
        parse_target_rustflags_from_config_with_cfg(
            r#"
[target.'cfg(all(debug_assertions, target_feature = "tc18", target_env = ""))']
rustflags = ["-C", "link-arg=-Ttc18-debug.ld"]
"#,
            "tricore-tc18-unknown-none-eabi",
            &rustc_facts,
        ),
        vec!["-C", "link-arg=-Ttc18-debug.ld"]
    );
}

#[test]
fn eval_cfg_predicate_enforces_max_cfg_depth() {
    let facts = TargetCfgFacts::from_target_triple("tricore-tc18-unknown-none-eabi");

    // Nesting at exactly MAX_CFG_DEPTH (64) succeeds.
    let at_limit = format!(
        "cfg({}target_os = \"none\"{})",
        "not(".repeat(64),
        ")".repeat(64)
    );
    assert_eq!(eval_cfg_predicate(&at_limit, &facts), Ok(true));

    // Nesting above MAX_CFG_DEPTH (65 > 64) returns an explicit depth error.
    let over_limit = format!(
        "cfg({}target_os = \"none\"{})",
        "not(".repeat(65),
        ")".repeat(65)
    );
    let err = eval_cfg_predicate(&over_limit, &facts)
        .expect_err("expected cfg nesting > 64 to fail with depth error");
    assert!(
        err.contains("maximum depth"),
        "unexpected error for depth > 64: {err}"
    );

    let header_over_limit = format!("target.'{over_limit}'");
    assert!(
        section_matches_target_with_cfg(
            &header_over_limit,
            "tricore-tc18-unknown-none-eabi",
            &facts,
        )
        .is_err()
    );
}

#[test]
fn cargo_config_target_precedence_and_manifest_path_ancestor_chain() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_target_precedence").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let cargo_home = tmp.join("cargo_home");
    let standalone = tmp.join("standalone");
    let legacy_dir = tmp.join("legacy_proj");
    let ws_root = tmp.join("workspace");
    let ws_member = ws_root.join("crates").join("ecu-app");
    let local_override = ws_root.join("crates").join("local-app");
    let unrelated_cwd = tmp.join("unrelated_cwd");

    for dir in [
        &cargo_home,
        &standalone,
        &legacy_dir,
        &ws_member,
        &local_override,
        &unrelated_cwd,
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::create_dir_all(legacy_dir.join(".cargo")).unwrap();
    fs::create_dir_all(ws_root.join(".cargo")).unwrap();
    fs::create_dir_all(local_override.join(".cargo")).unwrap();
    fs::create_dir_all(unrelated_cwd.join(".cargo")).unwrap();

    fs::write(
        cargo_home.join("config.toml"),
        "[build]\ntarget = \"rh850-g3m-unknown-none-eabi\"\n",
    )
    .unwrap();
    fs::write(
        legacy_dir.join(".cargo/config"),
        "[build]\ntarget = \"tricore-tc18-unknown-none-eabi\"\n",
    )
    .unwrap();
    fs::write(
        ws_root.join(".cargo/config.toml"),
        "[build]\ntarget = \"tricore-tc18-unknown-none-eabi\"\n",
    )
    .unwrap();
    fs::write(
        local_override.join(".cargo/config.toml"),
        "[build]\ntarget = \"rh850-g4mh-unknown-none-eabi\"\n",
    )
    .unwrap();
    fs::write(
        unrelated_cwd.join(".cargo/config.toml"),
        "[build]\ntarget = \"rh850-g3m-unknown-none-ccrh\"\n",
    )
    .unwrap();
    fs::write(ws_member.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

    let no_env = |_: &str| -> Option<String> { None };
    let with_cargo_home = |k: &str| -> Option<String> {
        (k == "CARGO_HOME").then(|| cargo_home.display().to_string())
    };
    let with_build_target_env = |k: &str| -> Option<String> {
        match k {
            "CARGO_BUILD_TARGET" => Some("rh850-g4mh-unknown-none-ccrh".to_string()),
            "CARGO_HOME" => Some(cargo_home.display().to_string()),
            _ => None,
        }
    };

    // 1. DEFAULT_TARGET fallback when no config or env exists.
    let mut cfg_default = parse_args(&[]).unwrap().unwrap();
    cfg_default.resolve_cargo_config_with_env(&standalone, no_env);
    assert_eq!(cfg_default.target, DEFAULT_TARGET);
    assert_eq!(cfg_default.resolve_profile().unwrap(), &TC3XX_PROFILE);

    // 2. $CARGO_HOME/config.toml fallback when no local/ancestor config exists.
    let mut cfg_home = parse_args(&[]).unwrap().unwrap();
    cfg_home.resolve_cargo_config_with_env(&standalone, with_cargo_home);
    assert_eq!(cfg_home.target, "rh850-g3m-unknown-none-eabi");
    assert_eq!(cfg_home.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);

    // 3. Legacy `.cargo/config` works and beats $CARGO_HOME.
    let mut cfg_legacy = parse_args(&[]).unwrap().unwrap();
    cfg_legacy.resolve_cargo_config_with_env(&legacy_dir, with_cargo_home);
    assert_eq!(cfg_legacy.target, "tricore-tc18-unknown-none-eabi");
    assert_eq!(cfg_legacy.resolve_profile().unwrap(), &TC4D9XP_PROFILE);
    assert_eq!(cfg_legacy.qemu_cpu, "tc49x");

    // 4. Ancestor workspace `.cargo/config.toml` inherited by nested member crate.
    let mut cfg_ws = parse_args(&[]).unwrap().unwrap();
    cfg_ws.resolve_cargo_config_with_env(&ws_member, with_cargo_home);
    assert_eq!(cfg_ws.target, "tricore-tc18-unknown-none-eabi");
    assert_eq!(cfg_ws.resolve_profile().unwrap(), &TC4D9XP_PROFILE);

    // 5. Local `.cargo/config.toml` beats ancestor workspace `.cargo/config.toml`.
    let mut cfg_local = parse_args(&[]).unwrap().unwrap();
    cfg_local.resolve_cargo_config_with_env(&local_override, with_cargo_home);
    assert_eq!(cfg_local.target, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(cfg_local.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);
    assert_eq!(cfg_local.winidea.mailbox_addr, RH850_U2B24E_MAILBOX_ADDR);

    // 6. CARGO_BUILD_TARGET beats local `.cargo/config.toml`.
    let mut cfg_env = parse_args(&[]).unwrap().unwrap();
    cfg_env.resolve_cargo_config_with_env(&local_override, with_build_target_env);
    assert_eq!(cfg_env.target, "rh850-g4mh-unknown-none-ccrh");

    // 7. Explicit `--target` (even when equal to DEFAULT_TARGET) beats CARGO_BUILD_TARGET and config.
    let mut cfg_explicit = parse_args(&svec(&["--target", DEFAULT_TARGET]))
        .unwrap()
        .unwrap();
    assert!(cfg_explicit.has_explicit_target());
    cfg_explicit.resolve_cargo_config_with_env(&local_override, with_build_target_env);
    assert_eq!(cfg_explicit.target, DEFAULT_TARGET);
    assert_eq!(cfg_explicit.resolve_profile().unwrap(), &TC3XX_PROFILE);

    // 8. `--manifest-path` resolves relative to manifest's ancestor chain, ignoring unrelated CWD.
    let rel_manifest = "../workspace/crates/ecu-app/Cargo.toml";
    let mut cfg_manifest = parse_args(&svec(&["--manifest-path", rel_manifest]))
        .unwrap()
        .unwrap();
    cfg_manifest.resolve_cargo_config_with_env(&unrelated_cwd, with_cargo_home);
    assert_eq!(cfg_manifest.target, "tricore-tc18-unknown-none-eabi");
    assert_eq!(cfg_manifest.resolve_profile().unwrap(), &TC4D9XP_PROFILE);

    // 9. Explicit `--target-profile` override is preserved after config target resolution.
    let mut cfg_profile_override = parse_args(&svec(&["--target-profile", "tc3xx"]))
        .unwrap()
        .unwrap();
    cfg_profile_override.resolve_cargo_config_with_env(&ws_member, with_cargo_home);
    assert_eq!(
        cfg_profile_override.target,
        "tricore-tc18-unknown-none-eabi"
    );
    assert_eq!(
        cfg_profile_override.resolve_profile().unwrap(),
        &TC3XX_PROFILE
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn build_cargo_mcdc_command_merges_ancestor_and_local_rustflags_and_env() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_mcdc_cmd_hierarchy").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let ws_root = tmp.join("ws");
    let member_dir = ws_root.join("crates").join("tc18-ecu");
    fs::create_dir_all(ws_root.join(".cargo")).unwrap();
    fs::create_dir_all(member_dir.join(".cargo")).unwrap();
    fs::write(member_dir.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

    fs::write(
        ws_root.join(".cargo/config.toml"),
        r#"
[build]
target = "tricore-tc18-unknown-none-eabi"
rustflags = ["-C", "link-arg=-Map=ws.map"]

[target.tricore-tc18-unknown-none-eabi]
rustflags = ["-C", "link-arg=-Tws-tc4dx.ld"]
"#,
    )
    .unwrap();
    fs::write(
        member_dir.join(".cargo/config.toml"),
        r#"
[target."tricore-tc18-unknown-none-eabi"]
rustflags = ["-C", "link-arg=-l:member_start.o"]
"#,
    )
    .unwrap();

    let mut cfg = parse_args(&svec(&[
        "--manifest-path",
        member_dir.join("Cargo.toml").to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let tc = ToolchainPaths {
        rustc: PathBuf::from("/nonexistent/rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let env_lookup = |k: &str| -> Option<String> {
        match k {
            "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS" => {
                Some("-C link-arg=--gc-sections".to_string())
            }
            "RUSTFLAGS" => Some("-C target-cpu=tc49x".to_string()),
            _ => None,
        }
    };

    cfg.resolve_cargo_config_with_env(&tmp, env_lookup);
    assert_eq!(cfg.target, "tricore-tc18-unknown-none-eabi");

    let cmd = build_cargo_mcdc_command_with_env(&cfg, &tc, &tmp, env_lookup);
    let args: Vec<String> = cmd
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(
        args.windows(2)
            .any(|w| w == ["--target", "tricore-tc18-unknown-none-eabi"]),
        "expected resolved TC1.8 --target in args: {args:?}"
    );

    let envs: BTreeMap<String, String> = cmd
        .get_envs()
        .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v?.to_str()?.to_string())))
        .collect();
    let encoded = envs
        .get("CARGO_ENCODED_RUSTFLAGS")
        .expect("CARGO_ENCODED_RUSTFLAGS set");
    let parts: Vec<&str> = encoded.split('\x1f').collect();
    assert_eq!(
        parts,
        vec![
            "-C",
            "link-arg=-Map=ws.map",
            "-C",
            "link-arg=-Tws-tc4dx.ld",
            "-C",
            "link-arg=-l:member_start.o",
            "-C",
            "link-arg=--gc-sections",
            "-C",
            "target-cpu=tc49x",
            "-C",
            "instrument-coverage=mcdc",
            "-C",
            "opt-level=0",
            "-g",
        ]
    );
    assert!(
        cmd.get_envs().any(
            |(k, v)| k == "CARGO_TARGET_TRICORE_TC18_UNKNOWN_NONE_EABI_RUSTFLAGS" && v.is_none()
        ),
        "target-specific rustflags env var must be cleared on child command"
    );
    assert!(
        !parts.iter().any(|p| p.starts_with("-Z")),
        "must not contain -Z flags: {parts:?}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn build_cargo_mcdc_command_evaluates_cfg_predicates_from_triple_and_rustc() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_mcdc_cmd_cfg").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let ws_root = tmp.join("ws");
    let member_dir = ws_root.join("crates").join("ecu");
    fs::create_dir_all(ws_root.join(".cargo")).unwrap();
    fs::create_dir_all(member_dir.join(".cargo")).unwrap();
    fs::write(member_dir.join("Cargo.toml"), "[package]\nname = \"ecu\"\n").unwrap();

    fs::write(
        ws_root.join(".cargo/config.toml"),
        r#"
[build]
target = "tricore-tc18-unknown-none-eabi"

[target.'cfg(target_os = "none")']
rustflags = ["-C", "link-arg=-Tws-baremetal.ld"]

[target.'cfg(target_arch = "rh850")']
rustflags = ["-C", "link-arg=-Trh850-skip.ld"]
"#,
    )
    .unwrap();
    fs::write(
        member_dir.join(".cargo/config.toml"),
        r#"
[target."cfg(all(target_arch = \"tricore\", not(target_os = \"linux\")))"]
rustflags = ["-C", "link-arg=-l:tc18_startup.o"]

[target.'cfg(all(target_feature = "tc18", custom_rustc_flag))']
rustflags = ["-C", "link-arg=--from-rustc-cfg"]
"#,
    )
    .unwrap();

    let mut cfg = parse_args(&svec(&[
        "--manifest-path",
        member_dir.join("Cargo.toml").to_str().unwrap(),
    ]))
    .unwrap()
    .unwrap();
    let no_env = |_: &str| -> Option<String> { None };
    cfg.resolve_cargo_config_with_env(&tmp, no_env);
    assert_eq!(cfg.target, "tricore-tc18-unknown-none-eabi");

    // 1. Without rustc on disk, triple-derived cfg facts evaluate os/arch predicates.
    let tc_missing = ToolchainPaths {
        rustc: PathBuf::from("/nonexistent/rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let cmd_fallback = build_cargo_mcdc_command_with_env(&cfg, &tc_missing, &tmp, no_env);
    let encoded_fallback = cmd_fallback
        .get_envs()
        .find_map(|(k, v)| {
            if k == "CARGO_ENCODED_RUSTFLAGS" {
                Some(v?.to_str()?.to_string())
            } else {
                None
            }
        })
        .expect("CARGO_ENCODED_RUSTFLAGS set");
    let parts_fallback: Vec<&str> = encoded_fallback.split('\x1f').collect();
    assert_eq!(
        parts_fallback,
        vec![
            "-C",
            "link-arg=-Tws-baremetal.ld",
            "-C",
            "link-arg=-l:tc18_startup.o",
            "-C",
            "instrument-coverage=mcdc",
            "-C",
            "opt-level=0",
            "-g",
        ]
    );

    // 2. With a mock rustc on disk, `rustc --print cfg --target <target>` supplies full cfg facts.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mock_rustc = tmp.join("mock-rustc");
        fs::write(tmp.join("cwd-marker"), "ok").unwrap();
        fs::write(
            &mock_rustc,
            r#"#!/bin/sh
if [ -f ./cwd-marker ] && [ "$1" = "--print" ] && [ "$2" = "cfg" ] && [ "$3" = "--target" ] && [ "$4" = "tricore-tc18-unknown-none-eabi" ]; then
  printf 'custom_rustc_flag\ntarget_arch="tricore"\ntarget_os="none"\ntarget_abi="eabi"\ntarget_feature="tc18"\n'
  exit 0
fi
exit 1
"#,
        )
        .unwrap();
        let mut perms = fs::metadata(&mock_rustc).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&mock_rustc, perms).unwrap();

        let tc_mock = ToolchainPaths {
            rustc: mock_rustc,
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: PathBuf::from("llvm-cov"),
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };
        let cmd_rustc = build_cargo_mcdc_command_with_env(&cfg, &tc_mock, &tmp, no_env);
        let encoded_rustc = cmd_rustc
            .get_envs()
            .find_map(|(k, v)| {
                if k == "CARGO_ENCODED_RUSTFLAGS" {
                    Some(v?.to_str()?.to_string())
                } else {
                    None
                }
            })
            .expect("CARGO_ENCODED_RUSTFLAGS set");
        let parts_rustc: Vec<&str> = encoded_rustc.split('\x1f').collect();
        assert_eq!(
            parts_rustc,
            vec![
                "-C",
                "link-arg=-Tws-baremetal.ld",
                "-C",
                "link-arg=-l:tc18_startup.o",
                "-C",
                "link-arg=--from-rustc-cfg",
                "-C",
                "instrument-coverage=mcdc",
                "-C",
                "opt-level=0",
                "-g",
            ]
        );
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn zero_flag_rh850_config_triggers_preflight_diagnostic_and_usage_mentions_config() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_rh850_zero_flag").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(tmp.join(".cargo")).unwrap();
    fs::write(
            tmp.join(".cargo/config.toml"),
            "[build]\ntarget = \"rh850-g4mh-unknown-none-eabi\"\n\n[target.rh850-g4mh-unknown-none-eabi]\nrustflags = [\"-C\", \"link-arg=-Tu2b24e.ld\"]\n",
        )
        .unwrap();

    let mut cfg = parse_args(&[]).unwrap().unwrap();
    cfg.resolve_cargo_config_with_env(&tmp, |_| None);
    assert_eq!(cfg.target, "rh850-g4mh-unknown-none-eabi");
    assert_eq!(cfg.resolve_profile().unwrap(), &RH850_U2B24E_PROFILE);

    let err = validate_runner_preflight(&cfg).unwrap_err();
    assert_eq!(
        err,
        format_unsupported_qemu_diagnostic("rh850-g4mh-unknown-none-eabi", &RH850_U2B24E_PROFILE)
    );

    let usage = usage_text();
    assert!(
        usage.contains("CARGO_BUILD_TARGET") && usage.contains(".cargo/config.toml"),
        "usage_text should document config-first target resolution:\n{usage}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

fn make_mock_cov_toolchain(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(dir.join("lib/rustlib")).unwrap();
    fs::write(bin.join("rustc"), "").unwrap();
    fs::write(bin.join("llvm-profdata"), "").unwrap();
    fs::write(bin.join("llvm-cov"), "").unwrap();
    dir.to_path_buf()
}

#[test]
fn discover_toolchain_uses_rustauto_home_without_home_fallback() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_rustauto_home").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let conflicting_home = tmp.join("home");
    make_mock_cov_toolchain(&conflicting_home.join(".local/rustauto/current"));

    let custom_home = tmp.join("custom_rustauto_home");
    let custom_current = make_mock_cov_toolchain(&custom_home.join("current"));
    make_mock_cov_toolchain(&custom_home);

    let outside = tmp.join("outside");
    fs::create_dir_all(&outside).unwrap();

    let ctx = rustauto_targets::toolchain::ToolchainDiscoveryContext {
        explicit: None,
        current_exe: None,
        current_dir: Some(&outside),
        home_dir: Some(&conflicting_home),
    };

    // 1. Resolves ${RUSTAUTO_HOME}/current over conflicting HOME.
    let paths = discover_toolchain_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(
        paths.toolchain_dir.as_deref(),
        Some(custom_current.as_path())
    );
    assert_eq!(paths.rustc, custom_current.join("bin/rustc"));

    // 2. Falls back to ${RUSTAUTO_HOME} root when current is absent.
    fs::remove_dir_all(&custom_current).unwrap();
    let paths = discover_toolchain_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(paths.toolchain_dir.as_deref(), Some(custom_home.as_path()));

    // 3. Empty RUSTAUTO_HOME fails rather than falling back to conflicting HOME.
    let empty_custom = tmp.join("empty_custom_home");
    fs::create_dir_all(&empty_custom).unwrap();
    let err = discover_toolchain_with_env(&ctx, |k| match k {
        "RUSTAUTO_HOME" => Some(empty_custom.display().to_string()),
        "HOME" => Some(conflicting_home.display().to_string()),
        _ => None,
    })
    .unwrap_err();
    assert!(
        !err.contains(".local/rustauto/current"),
        "must not fall back to ~/.local/rustauto when RUSTAUTO_HOME is set: {err}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn discover_toolchain_skips_standalone_cargo_bin_and_prefers_staged_prefix() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_standalone").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    // Mock ~/.cargo/bin containing standalone cargo-rustauto-cov and rustup shims.
    let cargo_prefix = tmp.join("cargo");
    fs::create_dir_all(cargo_prefix.join("bin")).unwrap();
    fs::write(cargo_prefix.join("bin/rustc"), "").unwrap();
    fs::write(cargo_prefix.join("bin/cargo"), "").unwrap();
    let cargo_exe = cargo_prefix.join("bin/cargo-rustauto-cov");
    fs::write(&cargo_exe, "").unwrap();

    let home = tmp.join("home");
    let home_current = make_mock_cov_toolchain(&home.join(".local/rustauto/current"));

    let custom_home = tmp.join("custom_rustauto_home");
    let custom_current = make_mock_cov_toolchain(&custom_home.join("current"));

    let staged_prefix = make_mock_cov_toolchain(&tmp.join("staged_rc"));
    let staged_exe = staged_prefix.join("bin/cargo-rustauto-cov");
    fs::write(&staged_exe, "").unwrap();

    let outside = tmp.join("outside");
    fs::create_dir_all(&outside).unwrap();

    // 1. Standalone binary in ~/.cargo/bin skips ~/.cargo and resolves ${RUSTAUTO_HOME}/current.
    let ctx_cargo = rustauto_targets::toolchain::ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&cargo_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let paths = discover_toolchain_with_env(&ctx_cargo, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(
        paths.toolchain_dir.as_deref(),
        Some(custom_current.as_path())
    );

    // 2. Without RUSTAUTO_HOME, standalone binary resolves ~/.local/rustauto/current.
    let paths = discover_toolchain_with_env(&ctx_cargo, |_| None).unwrap();
    assert_eq!(paths.toolchain_dir.as_deref(), Some(home_current.as_path()));

    // 3. Staged binary inside a valid RustAuto prefix beats ${RUSTAUTO_HOME}/current.
    let ctx_staged = rustauto_targets::toolchain::ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&staged_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let paths = discover_toolchain_with_env(&ctx_staged, |k| match k {
        "RUSTAUTO_HOME" => Some(custom_home.display().to_string()),
        _ => None,
    })
    .unwrap();
    assert_eq!(
        paths.toolchain_dir.as_deref(),
        Some(fs::canonicalize(&staged_prefix).unwrap().as_path())
    );

    // 4. Invalid explicit --toolchain-dir or RUSTAUTO_TOOLCHAIN_DIR fails closed.
    let ctx_bad_explicit = rustauto_targets::toolchain::ToolchainDiscoveryContext {
        explicit: Some(&cargo_prefix),
        current_exe: Some(&staged_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let err_explicit = discover_toolchain_with_env(&ctx_bad_explicit, |_| None).unwrap_err();
    assert!(
        err_explicit.contains(&cargo_prefix.display().to_string()),
        "expected invalid explicit path in error: {err_explicit}"
    );

    let err_env = discover_toolchain_with_env(&ctx_staged, |k| match k {
        "RUSTAUTO_TOOLCHAIN_DIR" => Some(cargo_prefix.display().to_string()),
        _ => None,
    })
    .unwrap_err();
    assert!(
        err_env.contains("RUSTAUTO_TOOLCHAIN_DIR"),
        "expected RUSTAUTO_TOOLCHAIN_DIR in error: {err_env}"
    );

    // 5. Missing llvm-profdata/llvm-cov in a toolchain prefix causes implicit candidate to be skipped.
    let no_cov_prefix = tmp.join("no_cov_prefix");
    fs::create_dir_all(no_cov_prefix.join("bin")).unwrap();
    fs::create_dir_all(no_cov_prefix.join("lib/rustlib")).unwrap();
    fs::write(no_cov_prefix.join("bin/rustc"), "").unwrap();
    fs::write(no_cov_prefix.join("bin/clang"), "").unwrap();
    let no_cov_exe = no_cov_prefix.join("bin/cargo-rustauto-cov");
    fs::write(&no_cov_exe, "").unwrap();
    let ctx_no_cov = rustauto_targets::toolchain::ToolchainDiscoveryContext {
        explicit: None,
        current_exe: Some(&no_cov_exe),
        current_dir: Some(&outside),
        home_dir: Some(&home),
    };
    let paths = discover_toolchain_with_env(&ctx_no_cov, |_| None).unwrap();
    assert_eq!(paths.toolchain_dir.as_deref(), Some(home_current.as_path()));
}

#[test]
fn validate_profraw_files_reads_bounded_header_for_large_short_and_corrupt_files() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_profraw_header_read").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();

    // 1. Multi-megabyte valid .profraw validates via 128-byte header read.
    let mut large_payload = vec![0xA5u8; 2 * 1024 * 1024];
    let valid_header = make_valid_profraw_v10_bytes();
    large_payload[..128].copy_from_slice(&valid_header[..128]);
    let p_large = tmp.join("large_valid.profraw");
    fs::write(&p_large, &large_payload).unwrap();
    let infos = validate_profraw_files(std::slice::from_ref(&p_large)).unwrap();
    assert_eq!(
        infos,
        vec![ProfRawHeaderInfo {
            magic: PROF_RAW_MAGIC_32,
            version: PROF_RAW_VERSION,
            num_data: 1,
            num_counters: 4,
            num_bitmap_bytes: 2,
            names_size: 16,
        }]
    );

    // 2. Files shorter than 128 bytes (empty and partial) still reach header validation.
    let p_empty = tmp.join("empty.profraw");
    fs::write(&p_empty, b"").unwrap();
    let err_empty = validate_profraw_files(&[p_empty]).unwrap_err();
    assert!(
        err_empty.contains("profraw payload too small (0 bytes"),
        "unexpected error for empty profraw: {err_empty}"
    );

    let p_short = tmp.join("short.profraw");
    fs::write(&p_short, &valid_header[..64]).unwrap();
    let err_short = validate_profraw_files(&[p_short]).unwrap_err();
    assert!(
        err_short.contains("profraw payload too small (64 bytes"),
        "unexpected error for short profraw: {err_short}"
    );

    // 3. Corrupt headers (bad magic and bad version) are rejected.
    let p_bad_magic = tmp.join("bad_magic.profraw");
    fs::write(&p_bad_magic, vec![0xFFu8; 256]).unwrap();
    let err_magic = validate_profraw_files(&[p_bad_magic]).unwrap_err();
    assert!(
        err_magic.contains("invalid LLVM Raw Profile magic"),
        "unexpected error for bad magic: {err_magic}"
    );

    let mut bad_ver = valid_header.clone();
    bad_ver[8..16].copy_from_slice(&99u64.to_le_bytes());
    let p_bad_ver = tmp.join("bad_version.profraw");
    fs::write(&p_bad_ver, &bad_ver).unwrap();
    let err_ver = validate_profraw_files(&[p_bad_ver]).unwrap_err();
    assert!(
        err_ver.contains("unsupported LLVM Raw Profile version"),
        "unexpected error for bad version: {err_ver}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn generate_coverage_exports_runs_concurrently_with_single_text_export_and_deterministic_errors() {
    use std::os::unix::fs::PermissionsExt;

    let _tmp_guard = PrivateTempDir::new("rustauto_cov_concurrent_exports").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();

    let write_script = |name: &str, body: &str| -> PathBuf {
        let p = tmp.join(name);
        fs::write(&p, body).unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).unwrap();
        p
    };

    let elf = tmp.join("app.elf");
    let profdata = tmp.join("coverage.profdata");
    fs::write(&elf, b"ELF").unwrap();
    fs::write(&profdata, b"PROFDATA").unwrap();

    // 1. Barrier-synchronized mock proves html, lcov, and text execute concurrently
    //    and that ReportFormat::ALL (and duplicates) invoke `export --format=text` once.
    for (case_name, formats) in [
        ("all", ReportFormat::ALL.to_vec()),
        (
            "dedup",
            vec![
                ReportFormat::Cobertura,
                ReportFormat::Html,
                ReportFormat::Lcov,
                ReportFormat::LlvmJson,
                ReportFormat::Html,
                ReportFormat::Cobertura,
            ],
        ),
    ] {
        let case_dir = tmp.join(case_name);
        let barrier_dir = case_dir.join("barrier");
        let log_dir = case_dir.join("invocations");
        let out_dir = case_dir.join("artifacts");
        fs::create_dir_all(&barrier_dir).unwrap();
        fs::create_dir_all(&log_dir).unwrap();

        let script_body = format!(
            r#"#!/bin/sh
set -eu
BARRIER="{barrier}"
LOGDIR="{logdir}"
subcmd="$1"
shift
tag=""
outdir=""
case "$subcmd" in
  show)
    tag="html"
    for a in "$@"; do
      case "$a" in
        --output-dir=*) outdir="${{a#--output-dir=}}" ;;
      esac
    done
    ;;
  export)
    for a in "$@"; do
      case "$a" in
        --format=*) tag="${{a#--format=}}" ;;
      esac
    done
    ;;
  *)
    echo "unexpected subcmd: $subcmd" >&2
    exit 1
    ;;
esac

: > "$LOGDIR/${{tag}}_$$"
: > "$BARRIER/started_${{tag}}"

# Wait until all 3 independent exports have started concurrently.
i=0
while [ $i -lt 250 ]; do
  if [ -f "$BARRIER/started_html" ] && [ -f "$BARRIER/started_lcov" ] && [ -f "$BARRIER/started_text" ]; then
    break
  fi
  sleep 0.02
  i=$((i + 1))
done
if [ ! -f "$BARRIER/started_html" ] || [ ! -f "$BARRIER/started_lcov" ] || [ ! -f "$BARRIER/started_text" ]; then
  echo "exports did not run concurrently (tag=$tag)" >&2
  exit 1
fi

case "$tag" in
  html)
    mkdir -p "$outdir"
    printf '<html><body>MC/DC</body></html>\n' > "$outdir/index.html"
    ;;
  lcov)
    printf 'SF:src/lib.rs\nDA:1,1\nend_of_record\n'
    ;;
  text)
    printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[{{"files":[{{"filename":"src/lib.rs","segments":[[1,1,1,true,true,false]],"branches":[],"summary":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}],"totals":{{"lines":{{"count":1,"covered":1,"percent":100.0}},"branches":{{"count":0,"covered":0,"notcovered":0,"percent":0.0}}}}}}]}}\n'
    ;;
esac
"#,
            barrier = barrier_dir.display(),
            logdir = log_dir.display(),
        );
        let mock_cov = write_script(&format!("mock_cov_{case_name}.sh"), &script_body);
        let tc = ToolchainPaths {
            rustc: PathBuf::from("rustc"),
            llvm_profdata: PathBuf::from("llvm-profdata"),
            llvm_cov: mock_cov,
            llvm_nm: PathBuf::from("llvm-nm"),
            toolchain_dir: None,
        };

        let artifacts =
            generate_coverage_exports(&elf, &profdata, &out_dir, &formats, &[], &tc).unwrap();
        assert_eq!(artifacts.html, Some(out_dir.join("html/index.html")));
        assert_eq!(artifacts.lcov, Some(out_dir.join("coverage.info")));
        assert_eq!(
            artifacts.llvm_json,
            Some(out_dir.join("coverage.llvm.json"))
        );
        assert_eq!(artifacts.cobertura, Some(out_dir.join("cobertura.xml")));
        assert!(
            fs::read_to_string(artifacts.html.as_ref().unwrap())
                .unwrap()
                .contains("MC/DC")
        );
        assert!(
            fs::read_to_string(artifacts.lcov.as_ref().unwrap())
                .unwrap()
                .contains("end_of_record")
        );
        assert!(
            fs::read_to_string(artifacts.llvm_json.as_ref().unwrap())
                .unwrap()
                .contains("llvm.coverage.json.export")
        );
        assert!(
            fs::read_to_string(artifacts.cobertura.as_ref().unwrap())
                .unwrap()
                .contains("<coverage")
        );

        let mut html_calls = 0usize;
        let mut lcov_calls = 0usize;
        let mut text_calls = 0usize;
        for entry in fs::read_dir(&log_dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if name.starts_with("html_") {
                html_calls += 1;
            } else if name.starts_with("lcov_") {
                lcov_calls += 1;
            } else if name.starts_with("text_") {
                text_calls += 1;
            }
        }
        assert_eq!(html_calls, 1, "case={case_name}");
        assert_eq!(lcov_calls, 1, "case={case_name}");
        assert_eq!(text_calls, 1, "case={case_name}");
    }

    // 2. Deterministic error order (Html before Lcov) and all threads joined before return.
    let err_dir = tmp.join("err_case");
    fs::create_dir_all(&err_dir).unwrap();
    let text_done = err_dir.join("text_done");
    let err_script = write_script(
        "mock_cov_err.sh",
        &format!(
            r#"#!/bin/sh
set -eu
subcmd="$1"
shift
if [ "$subcmd" = "show" ]; then
  sleep 0.05
  echo "html boom" >&2
  exit 1
fi
fmt=""
for a in "$@"; do
  case "$a" in
    --format=*) fmt="${{a#--format=}}" ;;
  esac
done
if [ "$fmt" = "lcov" ]; then
  echo "lcov boom" >&2
  exit 1
fi
sleep 0.08
: > "{text_done}"
printf '{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[]}}\n'
"#,
            text_done = text_done.display(),
        ),
    );
    let tc_err = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: err_script,
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let err = generate_coverage_exports(
        &elf,
        &profdata,
        &err_dir.join("out"),
        &[
            ReportFormat::Lcov,
            ReportFormat::LlvmJson,
            ReportFormat::Html,
        ],
        &[],
        &tc_err,
    )
    .unwrap_err();
    assert!(
        err.starts_with("llvm-cov show --format=html failed:\n"),
        "expected deterministic Html error first, got: {err}"
    );
    assert!(
        text_done.exists(),
        "expected text worker thread to be joined before returning error"
    );
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn gdb_runner_cli_parsing_env_fallback_and_preflight_validation() {
    // 1. CLI parsing supports --runner gdb, --gdb-target, --gdb-no-load, and '=' syntax.
    let cfg = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner=gdb",
        "--gdb-target=127.0.0.1:2331",
        "--gdb-no-load",
        "--timeout-ms",
        "1500",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(cfg.runner, RunnerKind::Gdb);
    assert_eq!(cfg.runner.as_str(), "gdb");
    assert_eq!(cfg.gdb_target.as_deref(), Some("127.0.0.1:2331"));
    assert!(cfg.gdb_no_load);
    assert_eq!(cfg.winidea.timeout_ms, 1500);
    assert!(validate_runner_preflight(&cfg).is_ok());

    // --gdb-no-load rejects inline values.
    assert!(parse_args(&svec(&["--gdb-no-load=1"])).is_err());

    // Usage text documents --runner gdb, --gdb-target, and --gdb-no-load.
    let usage = usage_text();
    assert!(usage.contains("<qemu|gdb|winidea|none>"), "usage={usage}");
    assert!(usage.contains("--gdb-target"), "usage={usage}");
    assert!(usage.contains("--gdb-no-load"), "usage={usage}");
    assert!(usage.contains("RUSTAUTO_GDB_TARGET"), "usage={usage}");

    // format_unsupported_qemu_diagnostic lists --runner gdb.
    let diag =
        format_unsupported_qemu_diagnostic("rh850-g4mh-unknown-none-eabi", &RH850_U2B24E_PROFILE);
    assert!(
        diag.contains("--runner gdb --gdb-target <host:port>"),
        "diag={diag}"
    );

    // 2. RUSTAUTO_GDB_TARGET fallback via resolve_cargo_config_with_env.
    let mut cfg_env = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "gdb",
    ]))
    .unwrap()
    .unwrap();
    assert!(cfg_env.gdb_target.is_none());
    let missing_err = validate_runner_preflight(&cfg_env).unwrap_err();
    assert!(
        missing_err.contains("--gdb-target") && missing_err.contains("RUSTAUTO_GDB_TARGET"),
        "missing_err={missing_err}"
    );

    cfg_env.resolve_cargo_config_with_env(Path::new("."), |k| match k {
        ENV_RUSTAUTO_GDB_TARGET => Some("  localhost:3333  ".to_string()),
        _ => None,
    });
    assert_eq!(cfg_env.gdb_target.as_deref(), Some("localhost:3333"));
    assert!(validate_runner_preflight(&cfg_env).is_ok());

    // Explicit --gdb-target beats RUSTAUTO_GDB_TARGET.
    let mut cfg_override = parse_args(&svec(&[
        "--runner",
        "gdb",
        "--gdb-target",
        "127.0.0.1:4444",
    ]))
    .unwrap()
    .unwrap();
    cfg_override.resolve_cargo_config_with_env(Path::new("."), |k| match k {
        ENV_RUSTAUTO_GDB_TARGET => Some("localhost:3333".to_string()),
        _ => None,
    });
    assert_eq!(cfg_override.gdb_target.as_deref(), Some("127.0.0.1:4444"));

    // 3. Valid and invalid TCP target validation.
    assert_eq!(
        parse_gdb_tcp_target("127.0.0.1:2331").unwrap(),
        "127.0.0.1:2331"
    );
    assert_eq!(parse_gdb_tcp_target(":2331").unwrap(), "127.0.0.1:2331");
    assert_eq!(parse_gdb_tcp_target("[::1]:2331").unwrap(), "[::1]:2331");
    for bad in [
        "",
        "|openocd",
        "127.0.0.1",
        "127.0.0.1:0",
        "127.0.0.1:99999",
        "127.0.0.1:abc",
        "127.0.0.1:2331\nquit",
        "127.0.0.1 :2331",
        "-badhost:2331",
        "[::1:2331",
        "a:b:2331",
    ] {
        let mut bad_cfg = parse_args(&svec(&["--runner", "gdb", "--gdb-target", bad]))
            .unwrap()
            .unwrap();
        bad_cfg.gdb_target = Some(bad.to_string());
        assert!(
            validate_runner_preflight(&bad_cfg).is_err(),
            "expected invalid target '{bad}' to fail preflight"
        );
    }

    // Offline --profraw skips live GDB target requirement.
    let offline_gdb = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "gdb",
        "--profraw",
        "capture.profraw",
    ]))
    .unwrap()
    .unwrap();
    assert!(validate_runner_preflight(&offline_gdb).is_ok());
}

#[test]
fn extract_profile_gdb_tricore_loads_segments_reads_d2_and_detaches() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_gdb_tricore").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();

    let halt_addr = 0x7010_0008u32;
    let buf_addr = 0x7001_0000u32;
    let elf_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 32)],
        &[
            ("_halt", halt_addr, rustauto_elf::STT_FUNC),
            ("g_prof_buf", buf_addr, 1),
        ],
        &[],
    );
    let elf_path = tmp.join("tc3xx_app.elf");
    fs::write(&elf_path, &elf_bytes).unwrap();
    let out_profraw = tmp.join("out/tc3xx.profraw");

    let payload: Vec<u8> = (0..192u32).map(|i| (i * 7 + 3) as u8).collect();
    let server_payload = payload.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut r = BufReader::new(stream);
        let mut seen_cmds = Vec::new();
        let mut writes: Vec<(u32, Vec<u8>)> = Vec::new();
        while let Ok(pkt) = recv_rsp_packet(&mut r) {
            seen_cmds.push(pkt.clone());
            if let Some(rest) = pkt.strip_prefix('M') {
                let (meta, hex_data) = rest.split_once(':').unwrap();
                let (addr_hex, len_hex) = meta.split_once(',').unwrap();
                let w_addr = u32::from_str_radix(addr_hex, 16).unwrap();
                let w_len = usize::from_str_radix(len_hex, 16).unwrap();
                let bytes = decode_hex(hex_data).unwrap();
                assert_eq!(bytes.len(), w_len);
                writes.push((w_addr, bytes));
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == format!("Z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == format!("c{:x}", 0x7010_0000u32) {
                r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
            } else if pkt == format!("z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == "g" {
                // TriCore d0 (4B), d1 (4B), d2 (4B = payload.len()), d3 (4B)
                let mut regs = [0u8; 16];
                regs[8..12].copy_from_slice(&(server_payload.len() as u32).to_le_bytes());
                r.get_mut()
                    .write_all(&encode_rsp_packet(&encode_hex_lower(&regs)))
                    .unwrap();
            } else if pkt.starts_with('m') {
                let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                let off = (req_addr - buf_addr) as usize;
                let reply = encode_hex_lower(&server_payload[off..off + req_len]);
                r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
            } else if pkt == "D" {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                break;
            } else {
                panic!("unexpected RSP packet: {pkt}");
            }
        }
        (seen_cmds, writes)
    });

    let cfg = parse_args(&svec(&[
        "--target",
        "tricore-tc162-unknown-none-eabi",
        "--runner",
        "gdb",
        "--gdb-target",
        &addr.to_string(),
        "--timeout-ms",
        "2000",
    ]))
    .unwrap()
    .unwrap();
    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };

    let n = extract_profile_gdb_with_bytes(&elf_path, &elf_bytes, &out_profraw, &cfg, &tc).unwrap();
    let (seen_cmds, writes) = server.join().unwrap();

    assert_eq!(n, payload.len());
    assert_eq!(fs::read(&out_profraw).unwrap(), payload);
    assert_eq!(writes.len(), 2, "expected 2 PT_LOAD segment writes");
    assert_eq!(writes[0].0, 0x7010_0000);
    assert_eq!(writes[0].1.len(), 16);
    assert_eq!(writes[1].0, 0x7001_0000);
    assert_eq!(writes[1].1.len(), 32);
    assert!(
        writes[1].1[8..32].iter().all(|&b| b == 0),
        "expected .bss tail zero-padded in M write"
    );
    assert!(
        seen_cmds
            .iter()
            .any(|c| c == &format!("c{:x}", 0x7010_0000u32)),
        "expected c<e_entry> packet when loading segments: {seen_cmds:?}"
    );
    assert!(seen_cmds.len() >= 2, "expected z0 before D: {seen_cmds:?}");
    assert_eq!(
        seen_cmds[seen_cmds.len() - 2],
        format!("z0,{halt_addr:x},2"),
        "expected z0 breakpoint removal immediately before D: {seen_cmds:?}"
    );
    assert!(
        seen_cmds.last().map(String::as_str) == Some("D"),
        "expected 'D' detach packet at end of remote GDB session: {seen_cmds:?}"
    );
    assert!(
        !seen_cmds.iter().any(|c| c == "k"),
        "remote GDB session must not kill external GDB server with 'k': {seen_cmds:?}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn extract_profile_gdb_rh850_g_prof_len_no_load_z1_fallback_and_mailbox() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_gdb_rh850").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    fs::create_dir_all(&tmp).unwrap();

    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };

    // Case A: RH850 with g_prof_len, --gdb-no-load, Z0 rejected -> Z1 fallback, D detach.
    let halt_addr = 0xFE00_0020u32;
    let buf_addr = 0xFDE0_0400u32;
    let len_addr = 0xFDE0_0100u32;
    let elf_len = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_V800,
        0xFE00_0000,
        &[(0xFE00_0000, 16, 16)],
        &[
            ("_halt", halt_addr, rustauto_elf::STT_FUNC),
            ("g_prof_buf", buf_addr, 1),
            ("g_prof_len", len_addr, 1),
        ],
        &[],
    );
    let elf_len_path = tmp.join("rh850_len.elf");
    fs::write(&elf_len_path, &elf_len).unwrap();
    let out_a = tmp.join("rh850_len.profraw");

    let payload_a: Vec<u8> = (0..256u32).map(|i| (i ^ 0x5A) as u8).collect();
    let srv_payload_a = payload_a.clone();
    let listener_a = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_a = listener_a.local_addr().unwrap();

    let srv_a = thread::spawn(move || {
        let (stream, _) = listener_a.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut r = BufReader::new(stream);
        let mut seen = Vec::new();
        while let Ok(pkt) = recv_rsp_packet(&mut r) {
            seen.push(pkt.clone());
            if pkt == format!("Z0,{halt_addr:x},2") {
                // Simulate probe rejecting software breakpoint on flash.
                r.get_mut().write_all(&encode_rsp_packet("E01")).unwrap();
            } else if pkt == format!("Z1,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == "c" {
                r.get_mut().write_all(&encode_rsp_packet("T05")).unwrap();
            } else if pkt == format!("z1,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt.starts_with('m') {
                let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                if req_addr == len_addr && req_len == 4 {
                    let reply = encode_hex_lower(&(srv_payload_a.len() as u32).to_le_bytes());
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                } else {
                    let off = (req_addr - buf_addr) as usize;
                    let reply = encode_hex_lower(&srv_payload_a[off..off + req_len]);
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                }
            } else if pkt == "D" {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                break;
            } else {
                panic!("unexpected RSP packet in case A: {pkt}");
            }
        }
        seen
    });

    let cfg_a = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "gdb",
        "--gdb-target",
        &addr_a.to_string(),
        "--gdb-no-load",
        "--timeout-ms",
        "2000",
    ]))
    .unwrap()
    .unwrap();

    let n_a = extract_profile_gdb_with_bytes(&elf_len_path, &elf_len, &out_a, &cfg_a, &tc).unwrap();
    let seen_a = srv_a.join().unwrap();

    assert_eq!(n_a, payload_a.len());
    assert_eq!(fs::read(&out_a).unwrap(), payload_a);
    assert!(
        !seen_a.iter().any(|c| c.starts_with('M')),
        "--gdb-no-load must skip M segment writes: {seen_a:?}"
    );
    assert!(
        seen_a.iter().any(|c| c == &format!("Z1,{halt_addr:x},2")),
        "expected Z1 hardware breakpoint fallback: {seen_a:?}"
    );
    assert!(
        seen_a.iter().any(|c| c == "c"),
        "expected bare 'c' packet with --gdb-no-load: {seen_a:?}"
    );
    assert_eq!(
        seen_a[seen_a.len() - 2],
        format!("z1,{halt_addr:x},2"),
        "expected z1 breakpoint removal immediately before D: {seen_a:?}"
    );
    assert_eq!(seen_a.last().map(String::as_str), Some("D"));

    // Case B: RH850 without g_prof_len falls back to HIL_MAILBOX.
    let mbox_addr = RH850_U2B24E_MAILBOX_ADDR;
    let elf_mb = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_V800,
        0xFE00_0000,
        &[(0xFE00_0000, 16, 16)],
        &[
            ("_halt", halt_addr, rustauto_elf::STT_FUNC),
            ("g_prof_buf", buf_addr, 1),
        ],
        &[],
    );
    let elf_mb_path = tmp.join("rh850_mb.elf");
    fs::write(&elf_mb_path, &elf_mb).unwrap();
    let out_b = tmp.join("rh850_mb.profraw");

    let payload_b: Vec<u8> = (0..160u32).map(|i| (i * 11 + 5) as u8).collect();
    let srv_payload_b = payload_b.clone();
    let listener_b = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_b = listener_b.local_addr().unwrap();

    let srv_b = thread::spawn(move || {
        let (stream, _) = listener_b.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut r = BufReader::new(stream);
        let mut seen = Vec::new();
        while let Ok(pkt) = recv_rsp_packet(&mut r) {
            seen.push(pkt.clone());
            if pkt == format!("Z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt == "c" {
                r.get_mut().write_all(&encode_rsp_packet("S05")).unwrap();
            } else if pkt == format!("z0,{halt_addr:x},2") {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
            } else if pkt.starts_with('m') {
                let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                if req_addr == mbox_addr && req_len == 16 {
                    let mut mb = Vec::with_capacity(16);
                    mb.extend_from_slice(&WINIDEA_MAILBOX_MAGIC.to_le_bytes());
                    mb.extend_from_slice(&(srv_payload_b.len() as u32).to_le_bytes());
                    mb.extend_from_slice(&0u32.to_le_bytes());
                    mb.extend_from_slice(&1u32.to_le_bytes());
                    r.get_mut()
                        .write_all(&encode_rsp_packet(&encode_hex_lower(&mb)))
                        .unwrap();
                } else {
                    let off = (req_addr - buf_addr) as usize;
                    let reply = encode_hex_lower(&srv_payload_b[off..off + req_len]);
                    r.get_mut().write_all(&encode_rsp_packet(&reply)).unwrap();
                }
            } else if pkt == "D" {
                r.get_mut().write_all(&encode_rsp_packet("OK")).unwrap();
                break;
            } else {
                panic!("unexpected RSP packet in case B: {pkt}");
            }
        }
        seen
    });

    let cfg_b = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "gdb",
        "--gdb-target",
        &addr_b.to_string(),
        "--gdb-no-load",
        "--timeout-ms",
        "2000",
    ]))
    .unwrap()
    .unwrap();

    let n_b = extract_profile_gdb_with_bytes(&elf_mb_path, &elf_mb, &out_b, &cfg_b, &tc).unwrap();
    let seen_b = srv_b.join().unwrap();

    assert_eq!(n_b, payload_b.len());
    assert_eq!(fs::read(&out_b).unwrap(), payload_b);
    assert!(
        seen_b
            .iter()
            .any(|c| c == &format!("m{:x},10", RH850_U2B24E_MAILBOX_ADDR)),
        "expected RH850 mailbox read: {seen_b:?}"
    );
    assert_eq!(
        seen_b[seen_b.len() - 2],
        format!("z0,{halt_addr:x},2"),
        "expected z0 breakpoint removal immediately before D: {seen_b:?}"
    );
    assert_eq!(seen_b.last().map(String::as_str), Some("D"));

    // Case C: Enforces configured --timeout-ms on stalled TCP read.
    let listener_c = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr_c = listener_c.local_addr().unwrap();
    let srv_c = thread::spawn(move || {
        let (_stream, _) = listener_c.accept().unwrap();
        // Hold connection open without replying so client read times out.
        thread::sleep(Duration::from_millis(400));
    });
    let cfg_c = parse_args(&svec(&[
        "--target",
        "rh850-g4mh-unknown-none-eabi",
        "--runner",
        "gdb",
        "--gdb-target",
        &addr_c.to_string(),
        "--gdb-no-load",
        "--timeout-ms",
        "100",
    ]))
    .unwrap()
    .unwrap();
    let start = std::time::Instant::now();
    let err_c =
        extract_profile_gdb_with_bytes(&elf_len_path, &elf_len, &out_a, &cfg_c, &tc).unwrap_err();
    let elapsed = start.elapsed();
    srv_c.join().unwrap();
    assert!(
        elapsed < Duration::from_millis(350),
        "expected timeout in ~100ms, took {elapsed:?}"
    );
    assert!(
        err_c.contains(&addr_c.to_string()),
        "expected remote target in timeout error: {err_c}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn parse_toml_string_literal_preserves_utf8() {
    let (val, rest) = parse_toml_string_literal("\"café-🦀\" # comment").expect("utf8 literal");
    assert_eq!(val, "café-🦀");
    assert_eq!(rest, " # comment");
}

#[test]
fn winidea_bridge_passes_workspace_bin_and_launch_args() {
    assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[12]"));
    assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[13]"));
    assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[14]"));
    assert!(WINIDEA_BRIDGE_PY.contains("sys.argv[15]"));
    assert!(WINIDEA_BRIDGE_PY.contains("subprocess.Popen(cmd"));
}

#[test]
fn parse_args_max_profraw_bytes_and_repeatable_objects() {
    let default_cfg = parse_args(&[]).unwrap().unwrap();
    assert_eq!(default_cfg.max_profraw_bytes, DEFAULT_MAX_PROFRAW_BYTES);
    assert!(default_cfg.max_profraw_bytes > 65536);
    assert!(default_cfg.objects.is_empty());

    let cfg = parse_args(&svec(&[
        "--elf",
        "primary.elf",
        "--object",
        "core1.elf",
        "--object=boot.elf",
        "--max-profraw-bytes=131072",
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(cfg.elf, Some(PathBuf::from("primary.elf")));
    assert_eq!(
        cfg.objects,
        vec![PathBuf::from("core1.elf"), PathBuf::from("boot.elf")]
    );
    assert_eq!(cfg.max_profraw_bytes, 131072);

    // Boundary values accepted
    let min_cfg = parse_args(&svec(&[
        "--max-profraw-bytes",
        &MIN_PROFRAW_BYTES.to_string(),
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(min_cfg.max_profraw_bytes, MIN_PROFRAW_BYTES);

    let max_cfg = parse_args(&svec(&[
        "--max-profraw-bytes",
        &MAX_PROFRAW_BYTES_CEILING.to_string(),
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(max_cfg.max_profraw_bytes, MAX_PROFRAW_BYTES_CEILING);

    // Invalid values rejected with clear usage errors
    for bad in [
        "0",
        "127",
        &(MAX_PROFRAW_BYTES_CEILING + 1).to_string(),
        "-1",
        "abc",
    ] {
        let err = parse_args(&svec(&["--max-profraw-bytes", bad])).unwrap_err();
        assert!(
            err.contains("--max-profraw-bytes"),
            "expected flag name in error for '{bad}', got: {err}"
        );
    }

    assert!(usage_text().contains("--max-profraw-bytes"));
    assert!(usage_text().contains("--object"));
}

#[test]
fn rsp_session_extracts_payload_above_64k_and_enforces_limit_across_all_len_sources() {
    use std::io::BufRead;

    let payload_len = 70_000usize;
    let expected: Vec<u8> = (0..payload_len)
        .map(|i| ((i.wrapping_mul(37) ^ (i >> 8)) & 0xff) as u8)
        .collect();

    let buf_addr = 0x7001_2000u32;
    let len_addr = 0x7001_0000u32;
    let mbox_addr = 0x7003_0000u32;

    let run_mock = |len_source: QemuLenSource,
                    max_profraw_bytes: usize,
                    reported_len: usize,
                    payload: Vec<u8>|
     -> Result<Vec<u8>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_nodelay(true);
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut prefix = Vec::new();
                if reader.read_until(b'$', &mut prefix).unwrap_or(0) == 0 {
                    break;
                }
                let mut body = Vec::new();
                if reader.read_until(b'#', &mut body).unwrap_or(0) == 0 {
                    break;
                }
                body.pop();
                let mut csum = [0u8; 2];
                if reader.read_exact(&mut csum).is_err() {
                    break;
                }
                let _ = stream.write_all(b"+");
                let pkt = String::from_utf8_lossy(&body).into_owned();
                if pkt.starts_with("Z0,") {
                    let _ = stream.write_all(&encode_rsp_packet("OK"));
                } else if pkt == "c" {
                    let _ = stream.write_all(&encode_rsp_packet("S05"));
                } else if pkt == "g" {
                    let mut regs = vec![0u8; 16];
                    regs[8..12].copy_from_slice(&(reported_len as u32).to_le_bytes());
                    let _ = stream.write_all(&encode_rsp_packet(&encode_hex_lower(&regs)));
                } else if pkt.starts_with('m') {
                    let (req_addr, req_len) = parse_rsp_mem_request(&pkt);
                    if req_addr == len_addr && req_len == 4 {
                        let raw = (reported_len as u32).to_le_bytes();
                        let _ = stream.write_all(&encode_rsp_packet(&encode_hex_lower(&raw)));
                    } else if req_addr == mbox_addr && req_len == WINIDEA_MAILBOX_SIZE as usize {
                        let mut mb = [0u8; 16];
                        mb[0..4].copy_from_slice(&WINIDEA_MAILBOX_MAGIC.to_le_bytes());
                        mb[4..8].copy_from_slice(&(reported_len as u32).to_le_bytes());
                        mb[12..16].copy_from_slice(&1u32.to_le_bytes());
                        let _ = stream.write_all(&encode_rsp_packet(&encode_hex_lower(&mb)));
                    } else {
                        let off = (req_addr - buf_addr) as usize;
                        let end = (off + req_len).min(payload.len());
                        let _ = stream
                            .write_all(&encode_rsp_packet(&encode_hex_lower(&payload[off..end])));
                    }
                } else if pkt == "k" {
                    break;
                }
            }
        });

        let stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::with_capacity(RSP_READ_BUF_CAPACITY, stream);
        let res = run_qemu_rsp_session_with_max_bytes(
            &mut reader,
            0x7010_0010,
            buf_addr,
            len_source,
            2,
            max_profraw_bytes,
        );
        drop(reader);
        srv.join().unwrap();
        res
    };

    for len_source in [
        QemuLenSource::TriCoreRegD2,
        QemuLenSource::SymbolU32(len_addr),
        QemuLenSource::Mailbox(mbox_addr),
    ] {
        let got = run_mock(len_source, 80_000, payload_len, expected.clone()).unwrap_or_else(|e| {
            panic!("expected >64KiB extraction to pass for {len_source:?}: {e}")
        });
        assert_eq!(got.len(), payload_len, "len_source={len_source:?}");
        assert_eq!(got, expected, "payload mismatch for {len_source:?}");

        let err = run_mock(len_source, 65_536, payload_len, expected.clone())
            .expect_err("payload above configured max_profraw_bytes must be rejected");
        assert!(
            err.contains("65536") && err.contains(&payload_len.to_string()),
            "expected limit and length in error for {len_source:?}, got: {err}"
        );
    }
}

#[test]
fn winidea_bridge_extracts_payload_above_64k_in_chunks_and_enforces_ram_and_cap() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_winidea_large_chunked").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();
    let py_pkg = tmp.join("mock_py/isystem");
    fs::create_dir_all(&py_pkg).unwrap();
    fs::write(py_pkg.join("__init__.py"), "").unwrap();

    let mock_connect_py = r#"
import json, os, struct
from pathlib import Path

LOG_PATH = Path(os.environ["MOCK_IC_LOG"])
PROFRAW_SIZE = int(os.environ["MOCK_PROFRAW_SIZE"])
MAILBOX_ADDR = int(os.environ["MOCK_MAILBOX_ADDR"], 0)
BUF_ADDR = int(os.environ["MOCK_BUF_ADDR"], 0)
MAILBOX_MAGIC = 0xC0DE0010

class IConnectDebug:
    fMonitor = 0

class CValueType:
    def __init__(self, bits, val):
        self.bits = bits
        self.val = val

def VectorBYTE(b):
    return bytes(b)

class ConnectionMgr:
    def connect(self, host, port):
        pass
    def disconnect(self):
        pass

class CSessionCtrl:
    def __init__(self, cmgr):
        pass
    def begin_attach(self):
        pass

class CExecutionController:
    def __init__(self, cmgr):
        pass
    def reset(self):
        pass
    def waitUntilStopped(self, timeout_ms):
        return True
    def runUntilAddress(self, area, addr):
        pass
    def run(self):
        pass
    def stop(self):
        pass

class CDataController:
    def __init__(self, cmgr):
        pass
    def _record(self, ev):
        with LOG_PATH.open("a", encoding="utf-8") as f:
            f.write(json.dumps(ev) + "\n")
    def writeMemory(self, flags, area, addr, size, bpa, payload):
        pass
    def writeRegister(self, flags, name, val):
        pass
    def readMemory(self, flags, area, addr, size, bpa):
        self._record({"op": "readMemory", "addr": addr, "size": size})
        if addr == MAILBOX_ADDR and size == 16:
            return struct.pack("<IIII", MAILBOX_MAGIC, PROFRAW_SIZE, 0, 1)
        off = addr - BUF_ADDR
        return bytes(((off + i) * 31) & 0xff for i in range(size))
"#;
    fs::write(py_pkg.join("connect.py"), mock_connect_py).unwrap();

    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: PathBuf::from("llvm-profdata"),
        llvm_cov: PathBuf::from("llvm-cov"),
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };
    let py_path = tmp.join("mock_py");

    // 1. 70,000-byte payload fits in TC4D9XP DSPR0 (0x7001_0000..0x7003_8000 = 160 KiB)
    //    and must be read in multiple bounded chunks.
    let buf_addr = 0x7001_2000u32;
    let payload_size = 70_000usize;
    let tc4_elf = tmp.join("tc4d9_large.elf");
    let tc4_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
        &[("_halt", 0x7010_0010, 0x12), ("g_prof_buf", buf_addr, 0x11)],
        &[],
    );
    fs::write(&tc4_elf, &tc4_bytes).unwrap();

    let log_ok = tmp.join("ok.log");
    let out_ok = tmp.join("ok.profraw");
    let cfg_ok = parse_args(&svec(&[
        "--target",
        "tricore-tc18-unknown-none-eabi",
        "--runner",
        "winidea",
        "--max-profraw-bytes",
        "131072",
    ]))
    .unwrap()
    .unwrap();
    let n = extract_profile_winidea_with_python(
        &tc4_elf,
        &out_ok,
        &cfg_ok,
        &tc,
        "python3",
        &[
            ("PYTHONPATH", py_path.to_str().unwrap()),
            ("MOCK_IC_LOG", log_ok.to_str().unwrap()),
            ("MOCK_PROFRAW_SIZE", &payload_size.to_string()),
            ("MOCK_MAILBOX_ADDR", "0x70030000"),
            ("MOCK_BUF_ADDR", "0x70012000"),
        ],
    )
    .expect("winIDEA >64KiB chunked extraction must succeed");
    assert_eq!(n, payload_size);

    let extracted = fs::read(&out_ok).unwrap();
    let expected: Vec<u8> = (0..payload_size)
        .map(|i| (i.wrapping_mul(31) & 0xff) as u8)
        .collect();
    assert_eq!(extracted, expected);

    let log_txt = fs::read_to_string(&log_ok).unwrap();
    let chunk_reads: Vec<usize> = log_txt
        .lines()
        .filter_map(|line| {
            let val = parse_json(line).ok()?;
            let obj = val.as_object()?;
            let addr = obj.get("addr")?.as_u64()? as u32;
            let size = obj.get("size")?.as_u64()? as usize;
            (addr >= buf_addr && addr < buf_addr + payload_size as u32).then_some(size)
        })
        .collect();
    assert!(
        chunk_reads.len() > 1,
        "expected multiple readMemory chunks for 70000-byte payload, got {chunk_reads:?}"
    );
    assert!(
        chunk_reads.iter().all(|&sz| sz <= 4096),
        "expected all chunks <= 4096 bytes, got {chunk_reads:?}"
    );
    assert_eq!(chunk_reads.iter().sum::<usize>(), payload_size);

    // 2. Payload exceeding --max-profraw-bytes is rejected.
    let log_cap = tmp.join("cap.log");
    let out_cap = tmp.join("cap.profraw");
    let cfg_cap = parse_args(&svec(&[
        "--target",
        "tricore-tc18-unknown-none-eabi",
        "--runner",
        "winidea",
        "--max-profraw-bytes",
        "65536",
    ]))
    .unwrap()
    .unwrap();
    let err_cap = extract_profile_winidea_with_python(
        &tc4_elf,
        &out_cap,
        &cfg_cap,
        &tc,
        "python3",
        &[
            ("PYTHONPATH", py_path.to_str().unwrap()),
            ("MOCK_IC_LOG", log_cap.to_str().unwrap()),
            ("MOCK_PROFRAW_SIZE", &payload_size.to_string()),
            ("MOCK_MAILBOX_ADDR", "0x70030000"),
            ("MOCK_BUF_ADDR", "0x70012000"),
        ],
    )
    .expect_err("payload above --max-profraw-bytes must fail");
    assert!(
        err_cap.contains("65536") && err_cap.contains("70000"),
        "unexpected cap error: {err_cap}"
    );

    // 3. Out-of-RAM buffer range (0x7002_8000 + 70,000 > 0x7003_8000) is still rejected
    //    before any profile chunk readMemory call occurs.
    let oob_elf = tmp.join("tc4d9_oob.elf");
    let oob_buf_addr = 0x7002_8000u32;
    let oob_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16), (0x7001_0000, 8, 0x1000)],
        &[
            ("_halt", 0x7010_0010, 0x12),
            ("g_prof_buf", oob_buf_addr, 0x11),
        ],
        &[],
    );
    fs::write(&oob_elf, &oob_bytes).unwrap();
    let log_oob = tmp.join("oob.log");
    let out_oob = tmp.join("oob.profraw");
    let err_oob = extract_profile_winidea_with_python(
        &oob_elf,
        &out_oob,
        &cfg_ok,
        &tc,
        "python3",
        &[
            ("PYTHONPATH", py_path.to_str().unwrap()),
            ("MOCK_IC_LOG", log_oob.to_str().unwrap()),
            ("MOCK_PROFRAW_SIZE", &payload_size.to_string()),
            ("MOCK_MAILBOX_ADDR", "0x70030000"),
            ("MOCK_BUF_ADDR", "0x70028000"),
        ],
    )
    .expect_err("out-of-RAM profile buffer range must be rejected");
    assert!(
        err_oob.contains("Refusing non-RAM profile buffer read"),
        "unexpected OOB error: {err_oob}"
    );
    let oob_log_txt = fs::read_to_string(&log_oob).unwrap();
    assert_eq!(
        oob_log_txt.lines().count(),
        1,
        "expected only mailbox read before check_ram rejected OOB buffer, got:\n{oob_log_txt}"
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn inspect_c_cpp_instrumentation_multi_aggregates_units_across_all_elfs() {
    // Primary ELF: Rust binary with __llvm_covmap and primary_c.c
    let primary_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("primary_c.c", 0, STT_FILE)],
        &[("__llvm_covmap", &[1, 2, 3, 4])],
    );

    // Secondary ELF (--object): has extra_cpp.cpp WITHOUT __llvm_covmap
    let secondary_no_covmap_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("extra_cpp.cpp", 0, STT_FILE)],
        &[],
    );

    let status_missing = inspect_c_cpp_instrumentation_multi(
        &[&primary_bytes, &secondary_no_covmap_bytes],
        Some("Filename Regions\nprimary_c.c 10 0 100.00%\nTOTAL 10 0 100.00%\n"),
        "external",
    );
    assert_eq!(
        status_missing.c_cpp_units_detected,
        vec!["extra_cpp.cpp".to_string(), "primary_c.c".to_string()]
    );
    assert!(status_missing.missing_c_cpp_coverage);
    assert!(status_missing.warning.is_some());

    // Secondary ELF WITH __llvm_covmap and both files mapped in report -> no warning
    let secondary_with_covmap_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("extra_cpp.cpp", 0, STT_FILE)],
        &[("__llvm_covmap", &[1, 2, 3, 4])],
    );

    let status_ok = inspect_c_cpp_instrumentation_multi(
        &[&primary_bytes, &secondary_with_covmap_bytes],
        Some(
            "Filename Regions\nprimary_c.c 10 0 100.00%\nextra_cpp.cpp 5 0 100.00%\nTOTAL 15 0 100.00%\n",
        ),
        "external",
    );
    assert!(!status_ok.missing_c_cpp_coverage);
    assert!(status_ok.warning.is_none());
    assert_eq!(
        status_ok.c_cpp_mapped_files,
        vec!["extra_cpp.cpp".to_string(), "primary_c.c".to_string()]
    );
}

#[test]
fn validate_object_elf32_files_rejects_missing_and_non_elf_files() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_validate_objects").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let missing = tmp.join("does_not_exist.elf");
    let err_missing = validate_object_elf32_files(&[missing]).unwrap_err();
    assert!(
        err_missing.contains("failed to read --object"),
        "err={err_missing}"
    );

    let bad_elf = tmp.join("not_an_elf.bin");
    fs::write(&bad_elf, b"not an elf file").unwrap();
    let err_bad = validate_object_elf32_files(&[bad_elf]).unwrap_err();
    assert!(err_bad.contains("invalid ELF32 --object"), "err={err_bad}");

    let valid_elf = tmp.join("valid.elf");
    let valid_bytes = build_profile_test_elf32(rustauto_elf::EM_TRICORE, 0x7010_0000, &[], 0);
    fs::write(&valid_elf, &valid_bytes).unwrap();
    let loaded = validate_object_elf32_files(&[valid_elf]).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0], valid_bytes);
}

#[test]
fn validate_object_elf32_files_streaming_extracts_metadata_and_matches_multi_audit() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_validate_objects_streaming").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    // Missing file error matches validate_object_elf32_files.
    let missing = tmp.join("missing.elf");
    let err_missing = validate_object_elf32_files_streaming(&[missing], true).unwrap_err();
    assert!(
        err_missing.contains("failed to read --object"),
        "err={err_missing}"
    );

    // Invalid ELF32 header error matches validate_object_elf32_files.
    let bad_elf = tmp.join("bad.elf");
    fs::write(&bad_elf, b"not an elf").unwrap();
    let err_bad = validate_object_elf32_files_streaming(&[bad_elf], false).unwrap_err();
    assert!(err_bad.contains("invalid ELF32 --object"), "err={err_bad}");

    // Valid primary and secondary ELFs with/without __llvm_covmap.
    let primary_bytes = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("primary_c.c", 0, STT_FILE)],
        &[("__llvm_covmap", &[1, 2, 3, 4])],
    );
    let secondary_no_covmap = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("extra_cpp.cpp", 0, STT_FILE)],
        &[],
    );
    let secondary_with_covmap = build_elf32_with_load_and_symbols(
        rustauto_elf::EM_TRICORE,
        0x7010_0000,
        &[(0x7010_0000, 16, 16)],
        &[("extra_cpp.cpp", 0, STT_FILE)],
        &[("__llvm_covmap", &[1, 2, 3, 4])],
    );

    let obj_no_covmap = tmp.join("secondary_no_covmap.elf");
    let obj_with_covmap = tmp.join("secondary_with_covmap.elf");
    fs::write(&obj_no_covmap, &secondary_no_covmap).unwrap();
    fs::write(&obj_with_covmap, &secondary_with_covmap).unwrap();

    // When collect_audit_metadata = false, returns empty metadata Vec while still validating.
    let empty_meta =
        validate_object_elf32_files_streaming(std::slice::from_ref(&obj_no_covmap), false)
            .expect("streaming validation without metadata should succeed");
    assert!(empty_meta.is_empty());

    // When collect_audit_metadata = true, matches inspect_c_cpp_instrumentation_multi exactly.
    let meta_missing = validate_object_elf32_files_streaming(&[obj_no_covmap], true).unwrap();
    assert_eq!(meta_missing.len(), 1);
    assert_eq!(
        meta_missing[0].c_cpp_units,
        vec!["extra_cpp.cpp".to_string()]
    );
    assert!(!meta_missing[0].has_covmap_section);

    let report_missing = "Filename Regions\nprimary_c.c 10 0 100.00%\nTOTAL 10 0 100.00%\n";
    let expected_missing = inspect_c_cpp_instrumentation_multi(
        &[&primary_bytes, &secondary_no_covmap],
        Some(report_missing),
        "external",
    );
    let actual_missing = inspect_c_cpp_instrumentation_with_object_metadata(
        &primary_bytes,
        &meta_missing,
        Some(report_missing),
        "external",
    );
    assert_eq!(actual_missing, expected_missing);

    let meta_ok = validate_object_elf32_files_streaming(&[obj_with_covmap], true).unwrap();
    assert_eq!(meta_ok.len(), 1);
    assert!(meta_ok[0].has_covmap_section);

    let report_ok = "Filename Regions\nprimary_c.c 10 0 100.00%\nextra_cpp.cpp 5 0 100.00%\nTOTAL 15 0 100.00%\n";
    let expected_ok = inspect_c_cpp_instrumentation_multi(
        &[&primary_bytes, &secondary_with_covmap],
        Some(report_ok),
        "external",
    );
    let actual_ok = inspect_c_cpp_instrumentation_with_object_metadata(
        &primary_bytes,
        &meta_ok,
        Some(report_ok),
        "external",
    );
    assert_eq!(actual_ok, expected_ok);
}

#[test]
fn empty_formats_fast_path_skips_object_reads_and_validated_helpers_do_not_reread_objects() {
    use std::os::unix::fs::PermissionsExt;

    let _tmp_guard = PrivateTempDir::new("rustauto_cov_no_reread_regression").unwrap();
    let tmp = _tmp_guard.path().to_path_buf();

    let write_script = |name: &str, body: &str| -> PathBuf {
        let p = tmp.join(name);
        fs::write(&p, body).unwrap();
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&p, perms).unwrap();
        p
    };

    let mock_profdata = write_script(
        "llvm-profdata",
        r#"#!/bin/sh
set -eu
out=""
prev=""
for a in "$@"; do
  if [ "$prev" = "-o" ]; then out="$a"; fi
  prev="$a"
done
printf 'MOCK_PROFDATA' > "$out"
"#,
    );
    let mock_cov = write_script(
        "llvm-cov",
        r#"#!/bin/sh
set -eu
subcmd="$1"
shift
case "$subcmd" in
  report)
    printf 'Filename Regions Missed Cover Functions Missed Executed Lines Missed Cover Branches Missed Cover MC/DC Missed Cover\n'
    printf 'TOTAL 4 0 100.00%% 1 0 100.00%% 4 0 100.00%% 2 0 100.00%% 2 0 100.00%%\n'
    ;;
  export)
    printf 'SF:src/lib.rs\nDA:1,1\nend_of_record\n'
    ;;
  *)
    echo "unexpected subcmd: $subcmd" >&2
    exit 1
    ;;
esac
"#,
    );

    let tc = ToolchainPaths {
        rustc: PathBuf::from("rustc"),
        llvm_profdata: mock_profdata,
        llvm_cov: mock_cov,
        llvm_nm: PathBuf::from("llvm-nm"),
        toolchain_dir: None,
    };

    let elf = tmp.join("primary.elf");
    fs::write(&elf, b"\x7fELFmock").unwrap();
    let profdata = tmp.join("coverage.profdata");
    fs::write(&profdata, b"MOCK_PROFDATA").unwrap();
    let out_dir = tmp.join("exports");

    // 1. Empty formats fast path in generate_coverage_exports_with_objects must perform zero
    //    object disk I/O (succeeds even when --object does not exist on disk).
    let missing_obj = tmp.join("never_touched.elf");
    let empty_artifacts = generate_coverage_exports_with_objects(
        &elf,
        std::slice::from_ref(&missing_obj),
        &profdata,
        &out_dir,
        &[],
        &[],
        &tc,
    )
    .expect("empty formats should return immediately without reading --object files");
    assert_eq!(empty_artifacts, GeneratedArtifacts::default());
    assert!(!out_dir.exists());

    // 2. Non-empty formats in public generate_coverage_exports_with_objects still validate objects.
    let err = generate_coverage_exports_with_objects(
        &elf,
        std::slice::from_ref(&missing_obj),
        &profdata,
        &out_dir,
        &[ReportFormat::Lcov],
        &[],
        &tc,
    )
    .unwrap_err();
    assert!(err.contains("failed to read --object"), "err={err}");

    // 3. Validate an object once, then corrupt it on disk; pre-validated pipeline and export
    //    helpers must succeed without re-reading the object file.
    let obj_path = tmp.join("core1.elf");
    let valid_bytes = build_profile_test_elf32(rustauto_elf::EM_TRICORE, 0x7010_0000, &[], 0);
    fs::write(&obj_path, &valid_bytes).unwrap();
    validate_object_elf32_files_streaming(std::slice::from_ref(&obj_path), true).unwrap();

    // Overwrite object with invalid bytes to catch any accidental re-read/re-validation.
    fs::write(&obj_path, b"CORRUPTED_AFTER_VALIDATION").unwrap();

    let profraw = tmp.join("run.profraw");
    let mut profraw_bytes = vec![0u8; 192];
    profraw_bytes[0..8].copy_from_slice(&PROF_RAW_MAGIC_32.to_le_bytes());
    profraw_bytes[8..16].copy_from_slice(&PROF_RAW_VERSION.to_le_bytes());
    profraw_bytes[24..32].copy_from_slice(&1u64.to_le_bytes());
    profraw_bytes[40..48].copy_from_slice(&4u64.to_le_bytes());
    profraw_bytes[56..64].copy_from_slice(&2u64.to_le_bytes());
    profraw_bytes[72..80].copy_from_slice(&16u64.to_le_bytes());
    fs::write(&profraw, &profraw_bytes).unwrap();

    let (summary, _report) = run_llvm_coverage_pipeline_multi_with_validated_objects(
        &elf,
        std::slice::from_ref(&obj_path),
        &[profraw],
        &profdata,
        &[],
        &tc,
    )
    .expect("pre-validated pipeline helper must not re-read --object files");
    assert_eq!(summary.mcdc_pct, Some(100.0));

    let artifacts = generate_coverage_exports_with_validated_objects(
        &elf,
        std::slice::from_ref(&obj_path),
        &profdata,
        &out_dir,
        &[ReportFormat::Lcov],
        &[],
        &tc,
    )
    .expect("pre-validated export helper must not re-read --object files");
    assert_eq!(artifacts.lcov, Some(out_dir.join("coverage.info")));
}

#[test]
fn parse_args_supports_repeatable_justifications_and_usage_documents_it() {
    let usage = usage_text();
    assert!(
        usage.contains("--justifications <path>"),
        "usage_text must document --justifications"
    );
    assert!(
        usage.contains("--allow-unverified-offline-anchors"),
        "usage_text must document --allow-unverified-offline-anchors"
    );

    let args = svec(&[
        "--justifications",
        "waivers/faults.json",
        "--justifications=waivers/hal.json",
        "--allow-unverified-offline-anchors",
    ]);
    let cfg = parse_args(&args).unwrap().unwrap();
    assert_eq!(
        cfg.justifications,
        vec![
            PathBuf::from("waivers/faults.json"),
            PathBuf::from("waivers/hal.json"),
        ]
    );
    assert!(cfg.allow_unverified_offline_anchors);
}

#[test]
fn normalize_waiver_path_rejects_absolute_drive_nul_and_traversal() {
    assert_eq!(
        normalize_waiver_path("./src\\fault_handler.rs").unwrap(),
        "src/fault_handler.rs"
    );
    for bad in [
        "",
        "   ",
        "/etc/passwd",
        "/workspace/src/main.rs",
        "\\\\server\\share\\file.rs",
        "C:\\src\\main.rs",
        "d:/src/main.rs",
        "src/foo\0bar.rs",
        "../outside.rs",
        "src/../outside.rs",
    ] {
        assert!(
            normalize_waiver_path(bad).is_err(),
            "expected normalize_waiver_path({bad:?}) to fail"
        );
    }
}

#[test]
fn parse_iso_date_and_civil_from_days_validate_calendar_dates() {
    assert_eq!(parse_iso_date("2027-01-01").unwrap(), (2027, 1, 1));
    assert_eq!(parse_iso_date("2024-02-29").unwrap(), (2024, 2, 29));
    assert_eq!(parse_iso_date("2000-02-29").unwrap(), (2000, 2, 29));
    for bad in [
        "2027-02-29",
        "2027-13-01",
        "2027-00-10",
        "2027-04-31",
        "2027-1-1",
        "yesterday",
        "2027-01-01T00:00:00Z",
    ] {
        assert!(parse_iso_date(bad).is_err(), "expected {bad:?} to fail");
    }
    assert_eq!(crate::waivers::civil_from_days(0), (1970, 1, 1));
    assert_eq!(crate::waivers::civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(crate::waivers::civil_from_days(19_782), (2024, 2, 29));
    assert_eq!(crate::waivers::civil_from_days(20_819), (2027, 1, 1));
}

#[test]
fn parse_waiver_manifest_validates_fields_approval_dates_expiration_and_unknown_keys() {
    let valid_json = r#"{
      "schema_version": 1,
      "waivers": [
        {
          "id": "WAIVER-001",
          "file": "./src\\fault_handler.rs",
          "line_start": 42,
          "line_end": 44,
          "kind": "mcdc_condition",
          "condition_index": 2,
          "source_anchor": "if hw_fault && !safe_state",
          "category": "defensive_code",
          "rationale": "Double-bit ECC fault is unreachable in QEMU/HIL without silicon fault injection.",
          "author": "alice@safety.example",
          "reviewer": "bob@assessor.example",
          "approval_date": "2027-01-01",
          "expires_on": "2027-12-31",
          "approved": true,
          "status": "approved"
        },
        {
          "id": "WAIVER-002",
          "file": "src/startup.rs",
          "line": 18,
          "kind": "line",
          "category": "unreachable_error",
          "rationale": "Unreachable trap loop after hardware reset.",
          "author": "alice@safety.example",
          "reviewer": "bob@assessor.example",
          "approval_date": "2027-01-01",
          "approved": true,
          "status": "approved"
        }
      ]
    }"#;
    let parsed = parse_waiver_manifest_json_as_of(valid_json, "valid.json", (2027, 6, 1)).unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].id, "WAIVER-001");
    assert_eq!(parsed[0].file, "src/fault_handler.rs");
    assert_eq!(parsed[0].line_start, 42);
    assert_eq!(parsed[0].line_end, 44);
    assert_eq!(parsed[0].kind, WaiverKind::McdcCondition);
    assert_eq!(parsed[0].condition_index, Some(2));
    assert_eq!(parsed[0].expires_on.as_deref(), Some("2027-12-31"));
    assert_eq!(parsed[1].line_start, 18);
    assert_eq!(parsed[1].line_end, 18);
    assert_eq!(parsed[1].kind, WaiverKind::Line);
    assert_eq!(parsed[1].expires_on, None);

    // Unknown root key must fail closed
    let unknown_root = valid_json.replacen(
        "\"schema_version\": 1,",
        "\"schema_version\": 1, \"extra_root\": true,",
        1,
    );
    let err =
        parse_waiver_manifest_json_as_of(&unknown_root, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("unknown root field") && err.contains("extra_root"),
        "err={err}"
    );

    // Unknown entry key must fail closed
    let unknown_entry = valid_json.replacen(
        "\"status\": \"approved\"",
        "\"status\": \"approved\", \"typo_field\": 123",
        1,
    );
    let err =
        parse_waiver_manifest_json_as_of(&unknown_entry, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("unknown field") && err.contains("typo_field"),
        "err={err}"
    );

    // Missing schema_version must fail closed
    let no_schema = valid_json.replace("\"schema_version\": 1,", "");
    let err = parse_waiver_manifest_json_as_of(&no_schema, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(err.contains("schema_version"), "err={err}");

    // Missing approved must fail closed
    let no_approved = valid_json.replacen("\"approved\": true,", "", 1);
    let err = parse_waiver_manifest_json_as_of(&no_approved, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("approved"),
        "err={err}"
    );

    // Missing status must fail closed
    let no_status = valid_json.replacen(",\n          \"status\": \"approved\"", "", 1);
    let err = parse_waiver_manifest_json_as_of(&no_status, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("status"),
        "err={err}"
    );

    // Unapproved (approved: false)
    let unapproved = valid_json.replacen("\"approved\": true", "\"approved\": false", 1);
    let err =
        parse_waiver_manifest_json_as_of(&unapproved, "unapproved.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("unapproved"),
        "err={err}"
    );

    // Unapproved (status: "pending")
    let pending = valid_json.replacen("\"status\": \"approved\"", "\"status\": \"pending\"", 1);
    let err = parse_waiver_manifest_json_as_of(&pending, "pending.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("unapproved"),
        "err={err}"
    );

    // Invalid approval_date must fail closed
    let bad_date = valid_json.replacen(
        "\"approval_date\": \"2027-01-01\"",
        "\"approval_date\": \"2027-02-29\"",
        1,
    );
    let err =
        parse_waiver_manifest_json_as_of(&bad_date, "bad_date.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("approval_date"),
        "err={err}"
    );

    // Expired waiver must fail closed
    let err =
        parse_waiver_manifest_json_as_of(valid_json, "expired.json", (2028, 1, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("expired"),
        "err={err}"
    );

    // expires_on preceding approval_date must fail closed
    let bad_expiry = valid_json.replace(
        "\"expires_on\": \"2027-12-31\"",
        "\"expires_on\": \"2026-12-31\"",
    );
    let err =
        parse_waiver_manifest_json_as_of(&bad_expiry, "bad_exp.json", (2026, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("expires_on"),
        "err={err}"
    );

    // Blanket 1..=999999 line span must fail closed at parse time
    let blanket_span = valid_json
        .replacen("\"line_start\": 42,", "\"line_start\": 1,", 1)
        .replacen("\"line_end\": 44,", "\"line_end\": 999999,", 1);
    let err =
        parse_waiver_manifest_json_as_of(&blanket_span, "blanket.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("exceeding maximum allowed span"),
        "err={err}"
    );

    // Empty rationale
    let empty_rat = valid_json.replace(
        "Double-bit ECC fault is unreachable in QEMU/HIL without silicon fault injection.",
        "   ",
    );
    let err =
        parse_waiver_manifest_json_as_of(&empty_rat, "empty_rat.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("rationale"),
        "err={err}"
    );

    // Empty reviewer
    let empty_rev = valid_json.replace("bob@assessor.example", "");
    let err =
        parse_waiver_manifest_json_as_of(&empty_rev, "empty_rev.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-001") && err.contains("reviewer"),
        "err={err}"
    );

    // Duplicate ID within one manifest
    let dup = valid_json.replace("WAIVER-002", "WAIVER-001");
    let err = parse_waiver_manifest_json_as_of(&dup, "dup.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("duplicate waiver id") && err.contains("WAIVER-001"),
        "err={err}"
    );

    // Duplicate ID across two manifest files (omit expires_on so live wall clock cannot expire fixture)
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_dup_waiver_test").unwrap();
    let tmp = _tmp_guard.path();
    let f1 = tmp.join("a.json");
    let f2 = tmp.join("b.json");
    let non_expiring_json = valid_json.replace("          \"expires_on\": \"2027-12-31\",\n", "");
    fs::write(&f1, &non_expiring_json).unwrap();
    fs::write(&f2, &non_expiring_json).unwrap();
    let err = load_waiver_manifests(&[f1, f2]).unwrap_err();
    assert!(
        err.contains("duplicate waiver id") && err.contains("WAIVER-001"),
        "err={err}"
    );

    // condition_index on kind=line must fail closed
    let bad_cond_line = r#"{
      "schema_version": 1,
      "waivers": [{
        "id": "WAIVER-BAD-LINE",
        "file": "src/a.rs",
        "line": 10,
        "kind": "line",
        "condition_index": 0,
        "category": "defensive_code",
        "rationale": "x",
        "author": "a",
        "reviewer": "b",
        "approval_date": "2027-01-01",
        "approved": true,
        "status": "approved"
      }]
    }"#;
    let err =
        parse_waiver_manifest_json_as_of(bad_cond_line, "bad.json", (2027, 6, 1)).unwrap_err();
    assert!(
        err.contains("WAIVER-BAD-LINE") && err.contains("condition_index"),
        "err={err}"
    );
}

#[test]
fn reconcile_waivers_adjusts_mcdc_branch_and_line_coverage_and_passes_gate() {
    let sample_llvm_json = r#"{
      "type": "llvm.coverage.json.export",
      "version": "3.1.0",
      "data": [
        {
          "files": [
            {
              "filename": "/workspace/ecu/src/safety.rs",
              "segments": [
                [10, 1, 4, true, true, false],
                [11, 1, 4, true, true, false],
                [11, 20, 0, true, true, false],
                [12, 20, 0, false, false, false]
              ],
              "branches": [
                [10, 8, 10, 21, 3, 1, 0, 0, 4],
                [11, 8, 11, 25, 4, 0, 0, 0, 6]
              ],
              "mcdc_records": [
                [10, 8, 10, 63, 0, 0, 0, 0, 5, [true, true, false]]
              ],
              "summary": {
                "lines": { "count": 3, "covered": 2, "percent": 66.67 },
                "branches": { "count": 4, "covered": 3, "notcovered": 1, "percent": 75.0 },
                "mcdc": { "count": 3, "covered": 2, "notcovered": 1, "percent": 66.67 }
              }
            }
          ],
          "totals": {
            "lines": { "count": 3, "covered": 2, "percent": 66.67 },
            "branches": { "count": 4, "covered": 3, "notcovered": 1, "percent": 75.0 },
            "mcdc": { "count": 3, "covered": 2, "notcovered": 1, "percent": 66.67 }
          }
        }
      ]
    }"#;

    let raw_summary = CoverageSummary {
        region_pct: Some(90.0),
        function_pct: Some(100.0),
        line_pct: Some(66.67),
        branch_pct: Some(75.0),
        mcdc_pct: Some(66.67),
    };

    let manifest_json = r#"{
      "schema_version": 1,
      "waivers": [
        {
          "id": "WAIVER-MCDC-1",
          "file": "src/safety.rs",
          "line_start": 10,
          "line_end": 10,
          "kind": "mcdc_condition",
          "condition_index": 2,
          "category": "hardware_fault",
          "rationale": "Hardware watchdog fault pin is tied low on QEMU.",
          "author": "alice",
          "reviewer": "bob",
          "approval_date": "2027-01-01",
          "approved": true,
          "status": "approved"
        },
        {
          "id": "WAIVER-BR-1",
          "file": "src/safety.rs",
          "line_start": 11,
          "line_end": 11,
          "kind": "branch",
          "condition_index": 1,
          "category": "defensive_code",
          "rationale": "False branch requires corrupted RAM bus.",
          "author": "alice",
          "reviewer": "bob",
          "approval_date": "2027-01-01",
          "approved": true,
          "status": "approved"
        },
        {
          "id": "WAIVER-LINE-1",
          "file": "src/safety.rs",
          "line_start": 12,
          "line_end": 12,
          "kind": "line",
          "category": "defensive_code",
          "rationale": "Safe-state halt trap line.",
          "author": "alice",
          "reviewer": "bob",
          "approval_date": "2027-01-01",
          "approved": true,
          "status": "approved"
        }
      ]
    }"#;

    let waivers =
        parse_waiver_manifest_json_as_of(manifest_json, "waivers.json", (2027, 1, 1)).unwrap();
    let manifest_files = vec![PathBuf::from("waivers.json")];
    let (adjusted, report) = reconcile_waivers_against_llvm_json(
        &waivers,
        sample_llvm_json,
        &raw_summary,
        &manifest_files,
    )
    .unwrap();

    // Raw summary remains unchanged; adjusted reaches 100.0% across all three metrics.
    assert_eq!(raw_summary.mcdc_pct, Some(66.67));
    assert_eq!(adjusted.mcdc_pct, Some(100.0));
    assert_eq!(adjusted.branch_pct, Some(100.0));
    assert_eq!(adjusted.line_pct, Some(100.0));
    assert_eq!(adjusted.region_pct, Some(90.0));
    assert_eq!(adjusted.function_pct, Some(100.0));
    assert_eq!(report.waived_counts.mcdc_conditions, 1);
    assert_eq!(report.waived_counts.branches, 1);
    assert_eq!(report.waived_counts.lines, 1);
    assert_eq!(report.entries.len(), 3);

    let thresholds = ThresholdConfig {
        min_mcdc: 100.0,
        min_branch: Some(100.0),
        min_line: Some(100.0),
    };
    assert!(!evaluate_thresholds(&raw_summary, &thresholds).passed);
    assert!(evaluate_thresholds(&adjusted, &thresholds).passed);

    // Verify standalone waiver-register.json parses cleanly and preserves raw + adjusted + sign-off.
    let register_json =
        render_waiver_register_json(DEFAULT_TARGET, &raw_summary, &adjusted, &report);
    let parsed_reg = parse_json(&register_json).expect("waiver-register.json must parse cleanly");
    let reg_obj = parsed_reg.as_object().unwrap();
    assert_eq!(
        reg_obj
            .get("raw_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(66.67)
    );
    assert_eq!(
        reg_obj
            .get("adjusted_coverage")
            .and_then(JsonValue::as_object)
            .and_then(|c| c.get("mcdc_percent"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );
    assert_eq!(
        reg_obj
            .get("waivers")
            .and_then(JsonValue::as_array)
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn reconcile_waivers_fails_closed_on_already_covered_missing_ambiguous_and_duplicate_target() {
    let llvm_json = r#"{
      "type": "llvm.coverage.json.export",
      "version": "3.1.0",
      "data": [{
        "files": [{
          "filename": "src/safety.rs",
          "segments": [[10, 1, 4, true, true, false]],
          "branches": [[10, 8, 10, 20, 3, 1, 0, 0, 4]],
          "mcdc_records": [
            [10, 8, 10, 40, 0, 0, 0, 0, 5, [true, false, false]],
            [20, 8, 20, 20, 0, 0, 0, 0, 5, [true, true]],
            [21, 8, 21, 20, 0, 0, 0, 0, 5, [true, false]]
          ],
          "summary": {
            "lines": { "count": 1, "covered": 1, "percent": 100.0 },
            "branches": { "count": 2, "covered": 2, "notcovered": 0, "percent": 100.0 },
            "mcdc": { "count": 7, "covered": 4, "notcovered": 3, "percent": 57.14 }
          }
        }],
        "totals": {
          "lines": { "count": 1, "covered": 1, "percent": 100.0 },
          "branches": { "count": 2, "covered": 2, "notcovered": 0, "percent": 100.0 },
          "mcdc": { "count": 7, "covered": 4, "notcovered": 3, "percent": 57.14 }
        }
      }]
    }"#;
    let raw_summary = CoverageSummary {
        region_pct: Some(100.0),
        function_pct: Some(100.0),
        line_pct: Some(100.0),
        branch_pct: Some(100.0),
        mcdc_pct: Some(57.14),
    };

    let make_waiver = |id: &str,
                       file: &str,
                       line_start: u64,
                       line_end: u64,
                       kind: WaiverKind,
                       cidx: Option<usize>| WaiverEntry {
        id: id.to_string(),
        file: file.to_string(),
        line_start,
        line_end,
        kind,
        condition_index: cidx,
        source_anchor: None,
        category: "defensive_code".to_string(),
        rationale: "Defensive guard".to_string(),
        author: "alice".to_string(),
        reviewer: "bob".to_string(),
        approval_date: "2027-01-01".to_string(),
        expires_on: None,
    };

    // 1. Already-covered MC/DC condition (index 0 is true)
    let err = reconcile_waivers_against_llvm_json(
        &[make_waiver(
            "W-COVERED",
            "src/safety.rs",
            10,
            10,
            WaiverKind::McdcCondition,
            Some(0),
        )],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-COVERED") && err.contains("already covered"),
        "err={err}"
    );

    // 2. Missing line / record
    let err = reconcile_waivers_against_llvm_json(
        &[make_waiver(
            "W-MISSING",
            "src/safety.rs",
            99,
            99,
            WaiverKind::McdcCondition,
            Some(0),
        )],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-MISSING") && err.contains("not found"),
        "err={err}"
    );

    // 3. Ambiguous MC/DC condition (indices 1 and 2 are both uncovered, no condition_index)
    let err = reconcile_waivers_against_llvm_json(
        &[make_waiver(
            "W-AMBIG",
            "src/safety.rs",
            10,
            10,
            WaiverKind::McdcCondition,
            None,
        )],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-AMBIG") && err.contains("ambiguous"),
        "err={err}"
    );

    // 4. Multi-record MC/DC ambiguity: lines 20..=21 overlap TWO decision records
    //    even though only record 21 has an uncovered condition at index 1.
    let err = reconcile_waivers_against_llvm_json(
        &[make_waiver(
            "W-MULTI-REC",
            "src/safety.rs",
            20,
            21,
            WaiverKind::McdcCondition,
            Some(1),
        )],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-MULTI-REC")
            && err.contains("ambiguous")
            && err.contains("2 MC/DC decision"),
        "err={err}"
    );

    // 5. Two distinct waivers targeting the same uncovered MC/DC condition
    let err = reconcile_waivers_against_llvm_json(
        &[
            make_waiver(
                "W-FIRST",
                "src/safety.rs",
                10,
                10,
                WaiverKind::McdcCondition,
                Some(1),
            ),
            make_waiver(
                "W-SECOND",
                "src/safety.rs",
                10,
                10,
                WaiverKind::McdcCondition,
                Some(1),
            ),
        ],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-SECOND") && err.contains("W-FIRST"),
        "err={err}"
    );
}

#[test]
fn reconcile_line_waivers_handles_multiline_segments_prevents_double_count_and_no_clamping() {
    // Follows LLVM 22 `LineCoverageStats` (`CoverageMapping.cpp`):
    // - Line 10: [10, 1, 5, true, true, false]  -> COVERED (5)
    // - Line 11: wrapped(5) + [11, 20, 0, true, true, false] -> COVERED (max(5, 0) = 5)
    // - Lines 12, 13, 14: interior of wrapped(0) -> UNCOVERED (0)
    // - Line 15: dead `if`-block closing brace [15, 5, 5, true, false, false]
    //            (IsRegionEntry=false, so only wrapped(0) counts) -> UNCOVERED (0)
    // - Line 16: covered line closing at col 1 [16, 1, 0, false, false, false]
    //            (wrapped(5), IsRegionEntry=false) -> COVERED (5)
    // - Line 20: [20, 1, 0, true, true, false] -> UNCOVERED (0)
    // - Line 21: uncovered closing line at col 1 [21, 1, 0, false, false, false]
    //            (wrapped(0), IsRegionEntry=false) -> UNCOVERED (0)
    // - Line 30: [30, 1, 5, true, true, false] -> COVERED (5)
    // - Line 31: StartOfSkippedRegion [31, 1, 0, false, true, false] -> UNMAPPED
    // - Line 32: [32, 1, 5, true, false, false] (wrapped has_count=false, IsRegionEntry=false) -> UNMAPPED
    // - Line 33: [33, 1, 0, true, false, false] (covered line closing at col 1 with wrapped(5)) -> COVERED (5)
    // - Line 34: [34, 1, 0, false, false, false] (wrapped(0)) -> UNCOVERED (0)
    // - Line 35: StartOfSkippedRegion [35, 1, 0, false, true, false] followed by counted region
    //            [35, 12, 0, true, true, false] -> MAPPED & UNCOVERED (0)
    // - Line 36: StartOfSkippedRegion [36, 1, 0, false, true, false] followed by counted region
    //            [36, 12, 3, true, true, false] -> MAPPED & COVERED (3)
    //
    // Total mapped lines = 14 (covered: 10, 11, 16, 30, 33, 36 = 6; uncovered: 12, 13, 14, 15, 20, 21, 34, 35 = 8).
    let llvm_json = r#"{
      "type": "llvm.coverage.json.export",
      "version": "3.1.0",
      "data": [{
        "files": [{
          "filename": "src/multiline.rs",
          "segments": [
            [10, 1, 5, true, true, false],
            [11, 20, 0, true, true, false],
            [15, 5, 5, true, false, false],
            [16, 1, 0, false, false, false],
            [20, 1, 0, true, true, false],
            [21, 1, 0, false, false, false],
            [30, 1, 5, true, true, false],
            [31, 1, 0, false, true, false],
            [32, 1, 5, true, false, false],
            [33, 1, 0, true, false, false],
            [34, 1, 0, false, false, false],
            [35, 1, 0, false, true, false],
            [35, 12, 0, true, true, false],
            [36, 1, 0, false, true, false],
            [36, 12, 3, true, true, false]
          ],
          "branches": [
            [11, 4, 11, 18, 5, 0, 0, 0, 2]
          ],
          "mcdc_records": [
            [11, 4, 11, 18, 0, 0, 0, 0, 4, [true, false]]
          ],
          "summary": {
            "lines": { "count": 14, "covered": 6, "percent": 42.86 },
            "branches": { "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 },
            "mcdc": { "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 }
          }
        }],
        "totals": {
          "lines": { "count": 14, "covered": 6, "percent": 42.86 },
          "branches": { "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 },
          "mcdc": { "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 }
        }
      }]
    }"#;

    let raw_summary = CoverageSummary {
        region_pct: Some(50.0),
        function_pct: Some(100.0),
        line_pct: Some(42.86),
        branch_pct: None,
        mcdc_pct: None,
    };

    let make_line = |id: &str, start: u64, end: u64| WaiverEntry {
        id: id.to_string(),
        file: "src/multiline.rs".to_string(),
        line_start: start,
        line_end: end,
        kind: WaiverKind::Line,
        condition_index: None,
        source_anchor: None,
        category: "defensive_code".to_string(),
        rationale: "Unreachable handler".to_string(),
        author: "alice".to_string(),
        reviewer: "bob".to_string(),
        approval_date: "2027-01-01".to_string(),
        expires_on: None,
    };

    // 1. Line 11 is COVERED (wrapped count 5 > 0) despite starting an uncovered sub-segment at col 20.
    //    Must fail closed as already covered (never double-counted!).
    let err = reconcile_waivers_against_llvm_json(
        &[make_line("W-COVERED-11", 11, 11)],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-COVERED-11") && err.contains("already covered"),
        "err={err}"
    );

    // 2. Covered lines closing at col 1 (line 16 with has_count=false, line 33 with
    //    has_count=true, count=0, is_region_entry=false) and line 36 (StartOfSkippedRegion
    //    followed by a covered counted region) are COVERED.
    for (id, line) in [
        ("W-COVERED-16", 16),
        ("W-COVERED-33", 33),
        ("W-COVERED-36", 36),
    ] {
        let err = reconcile_waivers_against_llvm_json(
            &[make_line(id, line, line)],
            llvm_json,
            &raw_summary,
            &[],
        )
        .unwrap_err();
        assert!(
            err.contains(id) && err.contains("already covered"),
            "err={err}"
        );
    }

    // 3. StartOfSkippedRegion (line 31) is unmapped (neither covered nor uncovered).
    let err = reconcile_waivers_against_llvm_json(
        &[make_line("W-SKIPPED-31", 31, 31)],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-SKIPPED-31") && err.contains("not found"),
        "err={err}"
    );

    // 4. Dead `if`-block interior + closing brace (12..=15), uncovered closing line at col 1
    //    (20..=21), line 34, and line 35 (StartOfSkippedRegion followed by uncovered counted
    //    region) are all uncovered (8 lines -> 100%).
    let (adj, rep) = reconcile_waivers_against_llvm_json(
        &[
            make_line("W-DEAD-IF", 12, 15),
            make_line("W-UNCOV-CLOSE", 20, 21),
            make_line("W-UNCOV-34-35", 34, 35),
        ],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap();
    assert_eq!(rep.waived_counts.lines, 8);
    assert_eq!(adj.line_pct, Some(100.0));

    // 5. Span mixing covered and uncovered lines (11..=15) must fail closed.
    let err = reconcile_waivers_against_llvm_json(
        &[make_line("W-MIXED", 11, 15)],
        llvm_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-MIXED") && err.contains("already-covered"),
        "err={err}"
    );

    // 6. Non-branch/non-mcdc RegionKind entries in branches (kind=2) and mcdc_records (kind=4)
    //    must be ignored.
    let bad_kind_mcdc = WaiverEntry {
        id: "W-WRONG-KIND".to_string(),
        file: "src/multiline.rs".to_string(),
        line_start: 11,
        line_end: 11,
        kind: WaiverKind::McdcCondition,
        condition_index: Some(1),
        source_anchor: None,
        category: "defensive_code".to_string(),
        rationale: "Should not match RegionKind=4".to_string(),
        author: "alice".to_string(),
        reviewer: "bob".to_string(),
        approval_date: "2027-01-01".to_string(),
        expires_on: None,
    };
    let err = reconcile_waivers_against_llvm_json(&[bad_kind_mcdc], llvm_json, &raw_summary, &[])
        .unwrap_err();
    assert!(
        err.contains("W-WRONG-KIND") && err.contains("not found"),
        "err={err}"
    );

    // 7. Accounting overflow (totals says 12 covered of 14, but 4 uncovered lines waived -> 16 > 14)
    //    must fail closed instead of silently clamping via .min(raw_total).
    let inconsistent_json = llvm_json.replace(
        "\"lines\": { \"count\": 14, \"covered\": 6, \"percent\": 42.86 }",
        "\"lines\": { \"count\": 14, \"covered\": 12, \"percent\": 85.71 }",
    );
    let err = reconcile_waivers_against_llvm_json(
        &[make_line("W-OVERFLOW", 12, 15)],
        &inconsistent_json,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("coverage accounting error") && err.contains("exceeds total"),
        "err={err}"
    );
}

#[test]
fn reconcile_waivers_verifies_source_anchor_and_requires_opt_in_for_offline_bypass() {
    let _tmp_guard = PrivateTempDir::new("rustauto_cov_anchor_test").unwrap();
    let tmp = _tmp_guard.path();
    let src_file = tmp.join("fault.rs");
    fs::write(
        &src_file,
        "fn check(a: bool, b: bool) -> bool {\n    if a && b {\n        true\n    } else {\n        false\n    }\n}\n",
    )
    .unwrap();

    let llvm_json_with_real_file = format!(
        r#"{{
          "type": "llvm.coverage.json.export",
          "version": "3.1.0",
          "data": [{{
            "files": [{{
              "filename": {},
              "segments": [[2, 1, 2, true, true, false]],
              "branches": [],
              "mcdc_records": [[2, 8, 2, 14, 0, 0, 0, 0, 5, [true, false]]],
              "summary": {{
                "lines": {{ "count": 1, "covered": 1, "percent": 100.0 }},
                "branches": {{ "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 }},
                "mcdc": {{ "count": 2, "covered": 1, "notcovered": 1, "percent": 50.0 }}
              }}
            }}],
            "totals": {{
              "lines": {{ "count": 1, "covered": 1, "percent": 100.0 }},
              "branches": {{ "count": 0, "covered": 0, "notcovered": 0, "percent": 0.0 }},
              "mcdc": {{ "count": 2, "covered": 1, "notcovered": 1, "percent": 50.0 }}
            }}
          }}]
        }}"#,
        rustauto_targets::json::escape_json_string(&src_file.display().to_string())
    );
    let raw_summary = CoverageSummary {
        region_pct: Some(100.0),
        function_pct: Some(100.0),
        line_pct: Some(100.0),
        branch_pct: None,
        mcdc_pct: Some(50.0),
    };

    // 1. Matching anchor verifies cleanly
    let ok_waiver = WaiverEntry {
        id: "W-ANCHOR-OK".to_string(),
        file: "fault.rs".to_string(),
        line_start: 2,
        line_end: 2,
        kind: WaiverKind::McdcCondition,
        condition_index: Some(1),
        source_anchor: Some("if a && b".to_string()),
        category: "defensive_code".to_string(),
        rationale: "b is hardware fault".to_string(),
        author: "alice".to_string(),
        reviewer: "bob".to_string(),
        approval_date: "2027-01-01".to_string(),
        expires_on: None,
    };
    let (adj, rep) = reconcile_waivers_against_llvm_json(
        std::slice::from_ref(&ok_waiver),
        &llvm_json_with_real_file,
        &raw_summary,
        &[],
    )
    .unwrap();
    assert_eq!(adj.mcdc_pct, Some(100.0));
    assert_eq!(
        rep.entries[0].source_anchor_status,
        SourceAnchorStatus::Verified
    );

    // 2. Drifted anchor fails closed naming the waiver ID
    let mut drifted = ok_waiver.clone();
    drifted.id = "W-ANCHOR-DRIFT".to_string();
    drifted.source_anchor = Some("if hw_fault && !safe_state".to_string());
    let err = reconcile_waivers_against_llvm_json(
        &[drifted],
        &llvm_json_with_real_file,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-ANCHOR-DRIFT") && err.contains("source anchor check failed"),
        "err={err}"
    );

    // 3. Offline mode (source file absent on disk) MUST fail closed by default
    fs::remove_file(&src_file).unwrap();
    let err = reconcile_waivers_against_llvm_json(
        std::slice::from_ref(&ok_waiver),
        &llvm_json_with_real_file,
        &raw_summary,
        &[],
    )
    .unwrap_err();
    assert!(
        err.contains("W-ANCHOR-OK") && err.contains("--allow-unverified-offline-anchors"),
        "err={err}"
    );

    // 4. With explicit opt-in, offline mode succeeds and records UnverifiedOffline
    let (adj_off, rep_off) = reconcile_waivers_against_llvm_json_with_options(
        &[ok_waiver],
        &llvm_json_with_real_file,
        &raw_summary,
        &[],
        &ReconcileOptions {
            allow_unverified_offline_anchors: true,
        },
    )
    .unwrap();
    assert_eq!(adj_off.mcdc_pct, Some(100.0));
    assert_eq!(
        rep_off.entries[0].source_anchor_status,
        SourceAnchorStatus::UnverifiedOffline
    );
}
