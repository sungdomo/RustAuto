use super::mi::*;
use super::script::*;
use super::*;
use crate::DEFAULT_RTT_POLL_INTERVAL_MS;
use rustauto_elf::PT_LOAD;
use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SegmentPayload};

#[test]
fn builds_batch_script_with_segments_and_mailbox() {
    let seg0 = Path::new("/tmp/seg_0.bin");
    let seg1 = Path::new("/tmp/seg_1.bin");
    let zero = Path::new("/tmp/zero.bin");
    let out = Path::new("/tmp/out.bin");

    let script = build_gdb_batch_script(
        "localhost:2331",
        0xFE00_0000,
        "_halt",
        Some(0xFE00_0100),
        "r10",
        &[(0xFE00_0000, seg0), (0xFDE0_0040, seg1)],
        Some((0xFDE0_0000, zero, out)),
    )
    .unwrap();

    let lines: Vec<&str> = script.lines().collect();
    assert_eq!(lines[0], "set pagination off");
    assert_eq!(lines[1], "set confirm off");
    assert_eq!(lines[2], "target remote localhost:2331");
    assert_eq!(lines[3], "restore /tmp/zero.bin binary 0xfde00000");
    assert_eq!(lines[4], "restore /tmp/seg_0.bin binary 0xfe000000");
    assert_eq!(lines[5], "restore /tmp/seg_1.bin binary 0xfde00040");
    assert_eq!(lines[6], "set $pc = 0xfe000000");
    assert_eq!(lines[7], "break *0xfe000100");
    assert_eq!(lines[8], "continue");
    assert_eq!(
        lines[9],
        "printf \"RUSTAUTO_RET=0x%08x\\n\", (unsigned int)$r10"
    );
    assert_eq!(
        lines[10],
        "dump binary memory /tmp/out.bin 0xfde00000 0xfde00040"
    );
    assert_eq!(lines[11], "detach");
    assert_eq!(lines[12], "quit");
}

#[test]
fn builds_interactive_script_without_continue_or_quit() {
    let seg0 = Path::new("/tmp/seg_0.bin");
    let script = build_gdb_interactive_script(
        "127.0.0.1:3333",
        0x8000_0000,
        "_halt",
        None,
        &[(0x8000_0000, seg0)],
    )
    .unwrap();
    assert!(script.contains("target remote 127.0.0.1:3333"));
    assert!(script.contains("restore /tmp/seg_0.bin binary 0x80000000"));
    assert!(script.contains("set $pc = 0x80000000"));
    assert!(script.contains("break _halt"));
    assert!(!script.contains("\ncontinue\n"));
    assert!(!script.contains("\nquit\n"));
}

#[test]
fn parses_gdb_return_marker_hex_and_decimal() {
    let out = "Breakpoint 1, 0xfe000100 in _halt ()\nRUSTAUTO_RET=0x0000002a\nDetaching...\n";
    assert_eq!(parse_gdb_return_value(out), Some(42));

    let dec = "RUSTAUTO_RET=123\n";
    assert_eq!(parse_gdb_return_value(dec), Some(123));

    assert_eq!(parse_gdb_return_value("no marker here"), None);
}

#[test]
fn decodes_hil_mailbox_pass_and_fail() {
    let mut raw = [0u8; HIL_MAILBOX_SIZE];
    raw[0..4].copy_from_slice(&MAILBOX_MAGIC_BASE.to_le_bytes());
    raw[4..8].copy_from_slice(&1u32.to_le_bytes());
    raw[12..16].copy_from_slice(&55u32.to_le_bytes());
    raw[40..44].copy_from_slice(&1u32.to_le_bytes());
    let ok = decode_hil_mailbox(&raw).unwrap();
    assert_eq!(ok.mode, "base");
    assert!(ok.passed);
    assert!(ok.summary.contains("fib10=55"));

    raw[40..44].copy_from_slice(&0u32.to_le_bytes());
    let fail = decode_hil_mailbox(&raw).unwrap();
    assert!(!fail.passed);
}

#[test]
fn gdb_mode_parsing_accepts_valid_and_rejects_invalid() {
    assert_eq!(GdbMode::parse("batch").unwrap(), GdbMode::Batch);
    assert_eq!(GdbMode::parse("INTERACTIVE").unwrap(), GdbMode::Interactive);
    assert!(GdbMode::parse("invalid").is_err());
}

#[test]
fn extract_load_segments_rejects_single_segment_above_limit() {
    let oversized = (MAX_LOAD_SEGMENT_BYTES as u32) + 1;
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec::raw(
        PT_LOAD,
        0,
        0x8000_0000,
        0,
        oversized,
    ));
    let elf = builder.build();

    let err = extract_load_segments(&elf).unwrap_err();
    assert!(
        err.contains(&oversized.to_string()),
        "error should include offending size: {err}"
    );
    assert!(
        err.contains(&MAX_LOAD_SEGMENT_BYTES.to_string()),
        "error should include per-segment limit: {err}"
    );
}

#[test]
fn extract_load_segments_rejects_cumulative_size_above_limit() {
    let half_plus_one = (MAX_TOTAL_LOAD_BYTES / 2 + 4096) as u32;
    assert!((half_plus_one as usize) <= MAX_LOAD_SEGMENT_BYTES);
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec::raw(
            PT_LOAD,
            0,
            0x1000_0000,
            0,
            half_plus_one,
        ))
        .add_phdr(ProgramHeaderSpec {
            p_flags: 6,
            ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x2000_0000, 0, half_plus_one)
        });
    let elf = builder.build();

    let err = extract_load_segments(&elf).unwrap_err();
    assert!(
        err.contains("cumulative"),
        "error should mention cumulative limit: {err}"
    );
    assert!(
        err.contains(&MAX_TOTAL_LOAD_BYTES.to_string()),
        "error should include total limit: {err}"
    );
}

#[test]
fn extract_load_segments_rejects_zero_memsz_with_nonzero_filesz() {
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec {
        payload: SegmentPayload::Bytes(vec![1, 2, 3, 4]),
        ..ProgramHeaderSpec::raw(PT_LOAD, 84, 0x8000_0000, 4, 0)
    });
    let elf = builder.build();

    let err = extract_load_segments(&elf).unwrap_err();
    assert!(
        err.contains("p_memsz < p_filesz"),
        "unexpected error: {err}"
    );
}

#[test]
fn extract_load_segments_rejects_32bit_address_wraparound() {
    let mut paddr_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    paddr_builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec {
            p_vaddr: 0x8000_0000,
            ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x2000)
        });
    let paddr_wrap = paddr_builder.build();
    let err = extract_load_segments(&paddr_wrap).unwrap_err();
    assert!(
        err.contains("wraps 32-bit space"),
        "expected physical wraparound error: {err}"
    );

    let mut vaddr_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    vaddr_builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec {
            p_vaddr: 0xFFFF_F000,
            ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x0000_0000, 0, 0x2000)
        });
    let vaddr_wrap = vaddr_builder.build();
    let err = extract_load_segments(&vaddr_wrap).unwrap_err();
    assert!(
        err.contains("wraps 32-bit space"),
        "expected virtual wraparound error: {err}"
    );

    // Segment ending exactly at 0xFFFF_FFFF does not wrap and is accepted.
    let mut exact_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    exact_builder
        .entry(0xFFFF_F000)
        .add_phdr(ProgramHeaderSpec::raw(PT_LOAD, 0, 0xFFFF_F000, 0, 0x1000));
    let exact_end = exact_builder.build();
    let segs = extract_load_segments(&exact_end).unwrap();
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].0, 0xFFFF_F000);
    assert_eq!(segs[0].1.len(), 0x1000);
}

#[test]
fn extract_load_segments_accepts_valid_tricore_and_rh850_images() {
    let tricore_code = [0x00u8, 0x90, 0x00, 0x00];
    let mut tricore_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    tricore_builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec {
            p_memsz: 16,
            p_align: 4,
            ..ProgramHeaderSpec::load_bytes(0x8000_0000, &tricore_code)
        })
        .add_phdr(ProgramHeaderSpec {
            p_flags: 6,
            ..ProgramHeaderSpec::raw(PT_LOAD, 0, 0x7000_0000, 0, 0)
        });
    let tricore_elf = tricore_builder.build();
    let segs = extract_load_segments(&tricore_elf).unwrap();
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].0, 0x8000_0000);
    assert_eq!(segs[0].1.len(), 16);
    assert_eq!(&segs[0].1[..4], &tricore_code);
    assert!(segs[0].1[4..].iter().all(|&b| b == 0));

    let rh850_code = [0x7F, 0x00, 0x00, 0x00];
    let mut rh850_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    rh850_builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec {
            p_paddr: 0,
            p_memsz: 8,
            p_align: 4,
            ..ProgramHeaderSpec::load_bytes(0xFE00_0000, &rh850_code)
        });
    let rh850_elf = rh850_builder.build();
    let segs = extract_load_segments(&rh850_elf).unwrap();
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].0, 0xFE00_0000);
    assert_eq!(segs[0].1, vec![0x7F, 0x00, 0x00, 0x00, 0, 0, 0, 0]);
}

#[test]
fn run_elf_gdb_rejects_oversized_segment_before_gdb_or_tempdir() {
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder.entry(0x8000_0000).add_phdr(ProgramHeaderSpec::raw(
        PT_LOAD,
        0,
        0x8000_0000,
        0,
        0x0800_0000, // 128 MiB
    ));
    let elf = builder.build();
    let cfg = GdbConfig {
        target: "127.0.0.1:2331".to_string(),
        gdb_bin: Some("/nonexistent/gdb".to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 1000,
        capture_rtt: true,
        stream_rtt: false,
        stdin_data: Vec::new(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
    };
    let err = run_elf_gdb(
        Path::new("oversized.elf"),
        &elf,
        Architecture::TriCore,
        &cfg,
    )
    .unwrap_err();
    assert!(
        err.contains("exceeds per-segment limit"),
        "expected segment limit error before GDB/tempdir: {err}"
    );
}

#[test]
fn validate_gdb_target_accepts_safe_specs_and_rejects_injections() {
    for valid in [
        "localhost:2331",
        "127.0.0.1:3333",
        ":2331",
        "[::1]:2331",
        "[2001:db8::1]:3333",
        "[fe80::1%eth0]:2331",
        "probe-01.local:2331",
        "/dev/ttyUSB0",
        "/dev/serial/by-id/usb-SEGGER_J-Link-if00",
        "COM3",
    ] {
        assert!(
            validate_gdb_target(valid).is_ok(),
            "expected valid GDB target: {valid:?}"
        );
    }

    for invalid in [
        "",
        "   ",
        "|sh -c id",
        "|/bin/sh",
        "127.0.0.1:2331\nprintf \"RUSTAUTO_RET=0x13370001\\n\"\nquit",
        "127.0.0.1:2331\rquit",
        "127.0.0.1:2331\0",
        "127.0.0.1:2331 extra",
        " 127.0.0.1:2331",
        "127.0.0.1:2331 ",
        "127.0.0.1:0",
        "127.0.0.1:70000",
        "127.0.0.1:abc",
        "localhost",
        "::1:2331",
        "[::1]",
        "[]:2331",
        "[notipv6]:2331",
        "-badhost:2331",
        "/",
        "/dev/ttyUSB0;quit",
        "COM",
        "COMabc",
    ] {
        assert!(
            validate_gdb_target(invalid).is_err(),
            "expected invalid GDB target to be rejected: {invalid:?}"
        );
    }
}

#[test]
fn validate_halt_symbol_accepts_valid_identifiers_and_rejects_injections() {
    for valid in [
        "_halt",
        "halt",
        "app::halt",
        "_ZN3app4halt17h1234567890abcdefE",
        ".Lhalt",
        "foo$bar",
        "mod.sub::sym_1",
    ] {
        assert!(
            validate_halt_symbol(valid).is_ok(),
            "expected valid halt symbol: {valid:?}"
        );
    }

    for invalid in [
        "",
        "   ",
        "_halt\nprintf \"RUSTAUTO_RET=0x13370002\\n\"\nquit",
        "_halt\rquit",
        "_halt\0",
        "_halt extra",
        "*0xfe000000",
        "*0xfe000000\nquit",
        "_halt;quit",
        "\"_halt\"",
    ] {
        assert!(
            validate_halt_symbol(invalid).is_err(),
            "expected invalid halt symbol to be rejected: {invalid:?}"
        );
    }
}

#[test]
fn script_builders_reject_malformed_target_and_symbol() {
    let seg0 = Path::new("/tmp/seg_0.bin");
    assert!(
        build_gdb_batch_script(
            "127.0.0.1:2331\nquit",
            0xFE00_0000,
            "_halt",
            None,
            "r10",
            &[(0xFE00_0000, seg0)],
            None,
        )
        .is_err()
    );
    assert!(
        build_gdb_batch_script(
            "|/bin/sh",
            0xFE00_0000,
            "_halt",
            None,
            "r10",
            &[(0xFE00_0000, seg0)],
            None,
        )
        .is_err()
    );
    assert!(
        build_gdb_batch_script(
            "127.0.0.1:2331",
            0xFE00_0000,
            "_halt\nquit",
            None,
            "r10",
            &[(0xFE00_0000, seg0)],
            None,
        )
        .is_err()
    );
    assert!(
        build_gdb_interactive_script(
            "127.0.0.1:2331\rquit",
            0x8000_0000,
            "_halt",
            None,
            &[(0x8000_0000, seg0)],
        )
        .is_err()
    );
    assert!(
        build_gdb_interactive_script(
            "127.0.0.1:2331",
            0x8000_0000,
            "*0x80000004\nquit",
            None,
            &[(0x8000_0000, seg0)],
        )
        .is_err()
    );
}

#[test]
fn builds_batch_script_with_rtt_down_injection_and_up_dump() {
    let seg0 = Path::new("/tmp/seg_0.bin");
    let cb_out = Path::new("/tmp/rtt_cb.bin");
    let up_out = Path::new("/tmp/rtt_up.bin");
    let down_in = Path::new("/tmp/rtt_down.bin");

    let script = build_gdb_batch_script_with_rtt(
        "localhost:2331",
        0xFE00_0000,
        "_halt",
        Some(0xFE00_0100),
        "r10",
        &[(0xFE00_0000, seg0)],
        None,
        Some(GdbRttScriptConfig {
            cb_addr: 0xFDE0_0100,
            cb_out: Some(cb_out),
            up_out: Some(up_out),
            down_in: Some((down_in, 5)),
            down_inject_addr: Some(0xFE00_0040),
            dropped_addr: Some(0xFDE0_0150),
        }),
    )
    .unwrap();

    let tbreak_pos = script.find("tbreak *0xfe000040\ncontinue\n").unwrap();
    let num_up_pos = script.find("set $rtt_num_up = *(int *)0xfde00110").unwrap();
    let down0_pos = script
        .find("set $rtt_down0 = 0xfde00100 + 24 + ($rtt_num_up * 24)")
        .unwrap();
    let down_pos = script
        .find("restore /tmp/rtt_down.bin binary $rtt_down_buf 0 $rtt_down_n")
        .unwrap();
    let wr_pos = script
        .find("set *(unsigned int *)($rtt_down0 + 12) = $rtt_down_n")
        .unwrap();
    let final_cont_pos = script.rfind("\ncontinue\n").unwrap();
    let cb_dump_pos = script
        .find("dump binary memory /tmp/rtt_cb.bin 0xfde00100 0xfde00148")
        .unwrap();
    let up_dump_pos = script
        .find("dump binary memory /tmp/rtt_up.bin $rtt_up_buf ($rtt_up_buf + $rtt_up_sz)")
        .unwrap();
    let dropped_pos = script
        .find("printf \"RUSTAUTO_RTT_DROPPED=%u\\n\", *(unsigned int *)0xfde00150")
        .unwrap();

    assert!(
        tbreak_pos < num_up_pos,
        "temporary entry breakpoint + continue must precede stdin injection"
    );
    assert!(
        num_up_pos < down0_pos && down0_pos < down_pos && down_pos < wr_pos,
        "aDown[0] must be computed from MaxNumUpBuffers before restore and WrOff update"
    );
    assert!(
        wr_pos < final_cont_pos,
        "aDown[0].WrOff must be updated before resuming to halt_symbol"
    );
    assert!(cb_dump_pos > final_cont_pos, "CB must be dumped at halt");
    assert!(
        up_dump_pos > cb_dump_pos,
        "up buffer must be dumped after CB"
    );
    assert!(
        dropped_pos > up_dump_pos,
        "_rustauto_rtt_dropped must be printed after up buffer dump"
    );

    // Interactive script also defers stdin injection past tbreak *entry_addr.
    let interactive = build_gdb_interactive_script_with_rtt(
        "localhost:2331",
        0xFE00_0000,
        "_halt",
        Some(0xFE00_0100),
        &[(0xFE00_0000, seg0)],
        Some(GdbRttScriptConfig {
            cb_addr: 0xFDE0_0100,
            cb_out: None,
            up_out: None,
            down_in: Some((down_in, 5)),
            down_inject_addr: Some(0xFE00_0040),
            dropped_addr: None,
        }),
    )
    .unwrap();
    let int_tbreak = interactive.find("tbreak *0xfe000040\ncontinue\n").unwrap();
    let int_down0 = interactive
        .find("set $rtt_down0 = 0xfde00100 + 24 + ($rtt_num_up * 24)")
        .unwrap();
    assert!(int_tbreak < int_down0);
    assert_eq!(interactive.matches("\ncontinue\n").count(), 1);
}

#[test]
fn resolves_rtt_entry_symbol_preference_and_override() {
    use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};

    let code = [0x00u8; 16];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "rust_main",
            0x8000_0004,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            "main",
            0x8000_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            "custom_entry",
            0x8000_000C,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ));
    let elf = builder.build();

    assert_eq!(
        resolve_rtt_entry_symbol(&elf, None),
        Some(("rust_main".to_string(), 0x8000_0004))
    );
    assert_eq!(
        resolve_rtt_entry_symbol(&elf, Some("custom_entry")),
        Some(("custom_entry".to_string(), 0x8000_000C))
    );
    assert_eq!(resolve_rtt_entry_symbol(&elf, Some("missing_sym")), None);

    // ELF with only `main` falls back to `main`.
    let mut c_builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    c_builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
    let c_text = c_builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    c_builder.add_symbol(SymbolSpec::typed(
        "main",
        0xFE00_0008,
        4,
        (STB_GLOBAL << 4) | 2,
        c_text,
    ));
    let c_elf = c_builder.build();
    assert_eq!(
        resolve_rtt_entry_symbol(&c_elf, None),
        Some(("main".to_string(), 0xFE00_0008))
    );
}

#[test]
fn parses_mi_memory_bytes_and_values() {
    let mem_line = r#"^done,memory=[{begin="0xd0000100",offset="0x00000000",end="0xd0000104",contents="48656c6c"}]"#;
    assert_eq!(parse_mi_memory_bytes(mem_line), Some(b"Hell".to_vec()));
    assert_eq!(parse_mi_memory_bytes("^done,memory=[]"), None);

    assert_eq!(parse_mi_value_u32(r#"^done,value="42""#), Some(42));
    assert_eq!(parse_mi_value_u32(r#"^done,value="0x0000002a""#), Some(42));
    assert_eq!(parse_mi_value_u32("^done"), None);
}

#[cfg(unix)]
#[test]
fn mock_gdb_mi_streams_rtt_console_and_echoes_down_buffer() {
    use rustauto_elf::test_support::{
        Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
    };
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-test").unwrap();
    let elf_path = temp_dir.path().join("echo_rh850.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-mi.py");

    let code = [0x00u8, 0x00, 0x00, 0x00, 0x80, 0x07];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
    let text_idx = builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "_halt",
            0xFE00_0004,
            2,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_SYMBOL,
            0xFDE0_0100,
            72,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    let mock_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
UP_ADDR = 0xFDE00200
DOWN_ADDR = 0xFDE00600
UP_SZ = 1024
DOWN_SZ = 256

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, 0, 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, DOWN_ADDR, DOWN_SZ, 0, 0, 0)
up_ram = bytearray(UP_SZ)
down_ram = bytearray(DOWN_SZ)

def read_mem(addr, length):
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    if DOWN_ADDR <= addr and addr + length <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        return bytes(down_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data
    elif UP_ADDR <= addr and addr + len(data) <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        up_ram[off:off + len(data)] = data
    elif DOWN_ADDR <= addr and addr + len(data) <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        down_ram[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        # Simulate target firmware reading down buffer and echoing into up buffer.
        down_wr, down_rd = struct.unpack_from("<II", cb, 60)
        echoed = b"echo:" + bytes(down_ram[down_rd:down_wr])
        struct.pack_into("<I", cb, 64, down_wr)
        up_ram[0:len(echoed)] = echoed
        struct.pack_into("<I", cb, 36, len(echoed))
        sys.stdout.write("^running\n(gdb)\n*stopped,reason=\"breakpoint-hit\"\n(gdb)\n")
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000009"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:2331".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 5000,
        capture_rtt: true,
        stream_rtt: true,
        stdin_data: b"ping\n".to_vec(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
    };

    let mut streamed = Vec::new();
    let report = run_elf_gdb_with_stream(
        &elf_path,
        &elf_bytes,
        Architecture::Rh850,
        &cfg,
        Some(&mut streamed),
    )
    .expect("GDB-MI run failed");
    assert_eq!(report.return_value, Some(9));
    assert_eq!(report.console_output, "echo:ping\n");
    assert_eq!(streamed, b"echo:ping\n");
}

#[test]
fn builds_flash_batch_and_interactive_scripts_for_all_probe_profiles() {
    // OpenOCD profile (default)
    let openocd_batch = build_gdb_flash_batch_script("localhost:2331", GdbProbe::OpenOcd).unwrap();
    let lines: Vec<&str> = openocd_batch.lines().collect();
    assert_eq!(lines[0], "set pagination off");
    assert_eq!(lines[1], "set confirm off");
    assert_eq!(lines[2], "target remote localhost:2331");
    assert_eq!(lines[3], "monitor reset halt");
    assert_eq!(lines[4], "load");
    assert_eq!(lines[5], "compare-sections");
    assert_eq!(lines[6], "monitor reset");
    assert_eq!(lines[7], "detach");
    assert_eq!(lines[8], "quit");
    assert!(!openocd_batch.contains("restore "));

    let openocd_interactive = build_gdb_flash_interactive_script(
        "127.0.0.1:2331",
        "rust_main",
        Some(0x8000_0100),
        GdbProbe::OpenOcd,
    )
    .unwrap();
    let ilines: Vec<&str> = openocd_interactive.lines().collect();
    assert_eq!(ilines[2], "target remote 127.0.0.1:2331");
    assert_eq!(ilines[3], "monitor reset halt");
    assert_eq!(ilines[4], "load");
    assert_eq!(ilines[5], "compare-sections");
    assert_eq!(ilines[6], "monitor reset halt");
    assert_eq!(ilines[7], "break *0x80000100");
    assert!(!openocd_interactive.contains("restore "));
    assert!(!openocd_interactive.contains("\nquit\n"));

    // SEGGER J-Link profile
    let jlink_batch = build_gdb_flash_batch_script("localhost:2331", GdbProbe::JLink).unwrap();
    let jlines: Vec<&str> = jlink_batch.lines().collect();
    assert_eq!(jlines[2], "target remote localhost:2331");
    assert_eq!(jlines[3], "monitor reset");
    assert_eq!(jlines[4], "load");
    assert_eq!(jlines[5], "compare-sections");
    assert_eq!(jlines[6], "monitor reset");
    assert_eq!(jlines[7], "detach");
    assert_eq!(jlines[8], "quit");
    assert!(!jlink_batch.contains("monitor reset halt"));

    let jlink_interactive =
        build_gdb_flash_interactive_script("localhost:2331", "_halt", None, GdbProbe::JLink)
            .unwrap();
    let jilines: Vec<&str> = jlink_interactive.lines().collect();
    assert_eq!(jilines[3], "monitor reset");
    assert_eq!(jilines[4], "load");
    assert_eq!(jilines[5], "compare-sections");
    assert_eq!(jilines[6], "monitor reset");
    assert_eq!(jilines[7], "break _halt");
    assert!(!jlink_interactive.contains("monitor reset halt"));

    // Generic GDB-RSP profile (no vendor-specific monitor reset commands)
    let generic_batch = build_gdb_flash_batch_script("localhost:3333", GdbProbe::Generic).unwrap();
    let glines: Vec<&str> = generic_batch.lines().collect();
    assert_eq!(glines[2], "target remote localhost:3333");
    assert_eq!(glines[3], "load");
    assert_eq!(glines[4], "compare-sections");
    assert_eq!(glines[5], "detach");
    assert_eq!(glines[6], "quit");
    assert!(!generic_batch.contains("monitor reset"));

    let generic_interactive = build_gdb_flash_interactive_script(
        "localhost:3333",
        "rust_main",
        Some(0x8000_0000),
        GdbProbe::Generic,
    )
    .unwrap();
    let gilines: Vec<&str> = generic_interactive.lines().collect();
    assert_eq!(gilines[2], "target remote localhost:3333");
    assert_eq!(gilines[3], "load");
    assert_eq!(gilines[4], "compare-sections");
    assert_eq!(gilines[5], "break *0x80000000");
    assert!(!generic_interactive.contains("monitor reset"));

    // Injection rejection
    assert!(build_gdb_flash_batch_script("|/bin/sh", GdbProbe::OpenOcd).is_err());
    assert!(
        build_gdb_flash_interactive_script(
            "localhost:2331",
            "_halt\nquit",
            None,
            GdbProbe::OpenOcd
        )
        .is_err()
    );

    // Probe parser
    assert_eq!(
        GdbProbe::parse("openocd", "--gdb-probe").unwrap(),
        GdbProbe::OpenOcd
    );
    assert_eq!(
        GdbProbe::parse("JLink", "--gdb-probe").unwrap(),
        GdbProbe::JLink
    );
    assert_eq!(
        GdbProbe::parse("generic", "--gdb-probe").unwrap(),
        GdbProbe::Generic
    );
    assert!(GdbProbe::parse("unknown-probe", "--gdb-probe").is_err());
}

#[test]
fn verify_gdb_flash_output_detects_mismatches_load_errors_and_empty_sections() {
    // Clean output succeeds with exact section count
    let clean_stdout = "\
Loading section .text, size 0x1234 lma 0x80000000\n\
Loading section .rodata, size 0x200 lma 0x80001234\n\
Start address 0x80000000, load size 5172\n\
Transfer rate: 40 KB/sec, 2586 bytes/write.\n\
Section .text, range 0x80000000 -- 0x80001234: matched.\n\
Section .rodata, range 0x80001234 -- 0x80001434: matched.\n";
    assert_eq!(verify_gdb_flash_output(clean_stdout, "").unwrap(), 2);

    // MIS-MATCHED! fails and includes failing section line
    let mismatch_stdout = "\
Section .text, range 0x80000000 -- 0x80001234: matched.\n\
Section .rodata, range 0x80001234 -- 0x80001434: MIS-MATCHED!\n\
warning: One or more sections of the target image does not match\n";
    let err = verify_gdb_flash_output(mismatch_stdout, "").unwrap_err();
    assert!(err.contains("MIS-MATCHED!"), "{err}");
    assert!(err.contains(".rodata"), "{err}");

    // Partial load error on stdout fails even if another section matched
    let load_err_stdout = "\
Loading section .text, size 0x100 lma 0x80000000\n\
Error erasing flash with vFlashErase packet\n\
Load failed\n\
Section .text, range 0x80000000 -- 0x80000100: matched.\n";
    let err = verify_gdb_flash_output(load_err_stdout, "").unwrap_err();
    assert!(err.contains("Error erasing flash"), "{err}");
    assert!(err.contains("Load failed"), "{err}");

    // Error on stderr fails
    let err = verify_gdb_flash_output(
        "Section .text, range 0x80000000 -- 0x80000100: matched.\n",
        "Memory access error while loading section .rodata.\n",
    )
    .unwrap_err();
    assert!(err.contains("Memory access error"), "{err}");

    // Empty compare-sections output fails
    let empty_compare = "\
Loading section .text, size 0x100 lma 0x80000000\n\
Start address 0x80000000, load size 256\n";
    let err = verify_gdb_flash_output(empty_compare, "").unwrap_err();
    assert!(err.contains("0 matched sections"), "{err}");
    assert!(verify_gdb_flash_output("", "").is_err());

    // Benign ELF/section names containing "Error" must not trigger false positives
    let benign_error_names = "\
Reading symbols from ErrorTest.elf...\n\
Loading section .text.ErrorHandler, size 0x100 lma 0x80000000\n\
Start address 0x80000000, load size 256\n\
Transfer rate: 40 KB/sec, 256 bytes/write.\n\
warning: ErrorTest.elf debug info stripped\n\
Section .text.ErrorHandler, range 0x80000000 -- 0x80000100: matched.\n";
    assert_eq!(verify_gdb_flash_output(benign_error_names, "").unwrap(), 1);

    // Specific real failure patterns are still rejected
    for line in [
        "Error writing flash at 0x80000000",
        "Error flashing device",
        "Failed to erase sector 0",
        "Cannot access memory at address 0x80000000",
        "Error: target not halted",
    ] {
        let stdout = format!("{line}\nSection .text, range 0x80000000 -- 0x80000100: matched.\n");
        let err = verify_gdb_flash_output(&stdout, "").unwrap_err();
        assert!(err.contains(line), "expected '{line}' in '{err}'");
    }
}

#[cfg(unix)]
#[test]
fn mock_gdb_mi_defers_stdin_past_startup_and_handles_multiple_up_buffers() {
    use rustauto_elf::test_support::{
        Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
    };
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-defer").unwrap();
    let elf_path = temp_dir.path().join("flash_startup_tricore.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-mi-defer.py");

    let code = [0x00u8; 16];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "rust_main",
            0x8000_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            "_halt",
            0x8000_000C,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_SYMBOL,
            0x7000_0100,
            120,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_DROPPED_SYMBOL,
            0x7000_0080,
            4,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    // Mock GDB-MI server with MaxNumUpBuffers = 3 (aDown[0] at cb + 24 + 3*24 = cb + 96).
    // Before startup runs (before hitting tbreak *0x80000008), RAM is zeroed (Flash .data
    // has not been copied yet). On first -exec-continue, startup copies _SEGGER_RTT from
    // Flash and zeroes g_rtt_down_buf (.bss), then stops at rust_main (0x80000008).
    let mock_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0x70000100
DROPPED_ADDR = 0x70000080
UP_ADDR = 0x70000200
DOWN_ADDR = 0x70000600
UP_SZ = 1024
DOWN_SZ = 256
NUM_UP = 3
DOWN0_OFF = 24 + NUM_UP * 24  # 96

# Initially RAM is zeroed (simulating Flash target before startup .data copy & .bss zeroing).
cb = bytearray(DOWN0_OFF + 24)
up_ram = bytearray(UP_SZ)
down_ram = bytearray(DOWN_SZ)
dropped = bytearray(4)
tbreak_set = False
started = False

def read_mem(addr, length):
    if addr == DROPPED_ADDR and length == 4:
        return bytes(dropped)
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    if DOWN_ADDR <= addr and addr + length <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        return bytes(down_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data
    elif UP_ADDR <= addr and addr + len(data) <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        up_ram[off:off + len(data)] = data
    elif DOWN_ADDR <= addr and addr + len(data) <= DOWN_ADDR + len(down_ram):
        off = addr - DOWN_ADDR
        down_ram[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd == "-break-insert -t *0x80000008":
        tbreak_set = True
        sys.stdout.write('^done,bkpt={number="2",disp="del",addr="0x80000008"}\n(gdb)\n')
    elif cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        if not started and tbreak_set:
            # Startup runs: zeroes .bss (down_ram) and initializes _SEGGER_RTT (.data) with 3 up buffers.
            started = True
            down_ram[:] = b"\x00" * DOWN_SZ
            cb[:] = b"\x00" * len(cb)
            cb[0:10] = b"SEGGER RTT"
            struct.pack_into("<ii", cb, 16, NUM_UP, 1)
            struct.pack_into("<IIIIII", cb, 24, 0x80001000, UP_ADDR, UP_SZ, 0, 0, 0)
            struct.pack_into("<IIIIII", cb, DOWN0_OFF, 0x80001000, DOWN_ADDR, DOWN_SZ, 0, 0, 0)
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",disp="del",frame={addr="0x80000008"}\n(gdb)\n')
        else:
            # rust_main reads aDown[0] and echoes into aUp[0].
            down_wr, down_rd = struct.unpack_from("<II", cb, DOWN0_OFF + 12)
            echoed = b"flash-ok:" + bytes(down_ram[down_rd:down_wr])
            struct.pack_into("<I", cb, DOWN0_OFF + 16, down_wr)
            up_ram[0:len(echoed)] = echoed
            struct.pack_into("<I", cb, 36, len(echoed))
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",disp="keep",frame={addr="0x8000000c"}\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000000"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:2331".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 5000,
        capture_rtt: true,
        stream_rtt: true,
        stdin_data: b"hello-flash\n".to_vec(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: 20,
    };

    let mut streamed = Vec::new();
    let report = run_elf_gdb_with_stream(
        &elf_path,
        &elf_bytes,
        Architecture::TriCore,
        &cfg,
        Some(&mut streamed),
    )
    .expect("deferred GDB-MI run failed");
    assert_eq!(report.console_output, "flash-ok:hello-flash\n");
    assert_eq!(streamed, b"flash-ok:hello-flash\n");
    assert_eq!(report.rtt_dropped, Some(0));
}

#[cfg(unix)]
#[test]
fn mock_gdb_mi_streams_over_4kib_with_zero_drops_and_drains_on_timeout() {
    use rustauto_elf::test_support::{
        Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
    };
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-stream-4k").unwrap();
    let elf_path = temp_dir.path().join("stream_4k_rh850.elf");
    let mock_stream_gdb = temp_dir.path().join("mock-gdb-mi-4k.py");
    let mock_timeout_gdb = temp_dir.path().join("mock-gdb-mi-timeout.py");

    let code = [0x00u8; 16];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
    let text_idx = builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "rust_main",
            0xFE00_0004,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            "_halt",
            0xFE00_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_SYMBOL,
            0xFDE0_0100,
            72,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_DROPPED_SYMBOL,
            0xFDE0_0080,
            4,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    // 1. Mock GDB-MI target emitting 8 chunks of 640 bytes (5120 bytes > 4 KiB)
    // through a 1024-byte SEGGER_RTT_MODE_NO_BLOCK_SKIP ring buffer.
    // Without periodic polling + RdOff advancement, bytes after 1023 would be dropped.
    let stream_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
DROPPED_ADDR = 0xFDE00080
UP_ADDR = 0xFDE00200
UP_SZ = 1024
CHUNKS = [f"chunk-{i:02d}:".encode() + (bytes([ord("A") + i]) * 630) + b"\n" for i in range(8)]

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, 0, 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, 0xFDE00600, 256, 0, 0, 0)
up_ram = bytearray(UP_SZ)
dropped = 0
chunk_idx = 0

def rtt_write_no_block_skip(payload):
    global dropped
    wr, rd = struct.unpack_from("<II", cb, 36)
    cap = UP_SZ - 1
    used = (wr - rd) if wr >= rd else (UP_SZ - rd + wr)
    free_space = cap - used
    n = min(len(payload), free_space)
    if len(payload) > n:
        dropped += len(payload) - n
    for b in payload[:n]:
        up_ram[wr] = b
        wr = (wr + 1) % UP_SZ
    struct.pack_into("<I", cb, 36, wr)

def read_mem(addr, length):
    if addr == DROPPED_ADDR and length == 4:
        return struct.pack("<I", dropped)
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        if chunk_idx < len(CHUNKS):
            rtt_write_no_block_skip(CHUNKS[chunk_idx])
            chunk_idx += 1
            # Keep running until host polls via -exec-interrupt
            sys.stdout.write("^running\n(gdb)\n")
        else:
            # All chunks written; hit _halt breakpoint
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",frame={addr="0xfe000008"}\n(gdb)\n')
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000000"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
    write_private_file(&mock_stream_gdb, stream_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_stream_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_stream_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:2331".to_string(),
        gdb_bin: Some(mock_stream_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 5000,
        capture_rtt: true,
        stream_rtt: true,
        stdin_data: Vec::new(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: 5,
    };

    let mut streamed = Vec::new();
    let report = run_elf_gdb_with_stream(
        &elf_path,
        &elf_bytes,
        Architecture::Rh850,
        &cfg,
        Some(&mut streamed),
    )
    .expect("4 KiB GDB-MI streaming failed");

    let mut expected = String::new();
    for i in 0..8usize {
        let ch = (b'A' + i as u8) as char;
        expected.push_str(&format!("chunk-{i:02}:"));
        for _ in 0..630 {
            expected.push(ch);
        }
        expected.push('\n');
    }
    assert!(expected.len() > 4096);
    assert_eq!(report.console_output.len(), expected.len());
    assert_eq!(report.console_output, expected);
    assert_eq!(streamed, expected.as_bytes());
    assert_eq!(report.rtt_dropped, Some(0));

    // 2. Timeout test: target buffers output and never hits _halt; timeout must interrupt
    // and drain buffered RTT output before returning Err.
    let timeout_script = r#"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0xFDE00100
UP_ADDR = 0xFDE00200
UP_SZ = 1024
MSG = b"partial-before-timeout\n"

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0xFE001000, UP_ADDR, UP_SZ, len(MSG), 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0xFE001000, 0xFDE00600, 256, 0, 0, 0)
up_ram = bytearray(UP_SZ)
up_ram[0:len(MSG)] = MSG

def read_mem(addr, length):
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        # Never stops on its own.
        sys.stdout.write("^running\n(gdb)\n")
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#;
    write_private_file(&mock_timeout_gdb, timeout_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_timeout_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_timeout_gdb, perms).unwrap();

    let timeout_cfg = GdbConfig {
        target: "localhost:2331".to_string(),
        gdb_bin: Some(mock_timeout_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 300,
        capture_rtt: true,
        stream_rtt: true,
        stdin_data: Vec::new(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        // Poll interval > timeout_ms so ONLY the timeout final drain can capture the bytes!
        rtt_poll_interval_ms: 1000,
    };

    let mut timeout_streamed = Vec::new();
    let err = run_elf_gdb_with_stream(
        &elf_path,
        &elf_bytes,
        Architecture::Rh850,
        &timeout_cfg,
        Some(&mut timeout_streamed),
    )
    .unwrap_err();
    assert!(err.contains("timed out"), "expected timeout error: {err}");
    assert!(
        err.contains("partial-before-timeout"),
        "timeout error should contain drained RTT output: {err}"
    );
    assert_eq!(timeout_streamed, b"partial-before-timeout\n");
}

#[test]
fn rtt_batch_bounds_num_up_buffers() {
    let mut lines = Vec::new();
    append_rtt_down_inject_lines(&mut lines, 0xFDE0_0100, Path::new("/tmp/in.bin"), 4).unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("$rtt_num_up <= 64") && l.contains("$rtt_num_up >= 1")),
        "expected upper bound on $rtt_num_up: {lines:?}"
    );
}

#[test]
fn resolve_rtt_entry_symbol_supports_ccrh_underscore_prefixes() {
    use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};
    use rustauto_elf::{EM_V800, ET_EXEC, SHF_EXECINSTR};
    let code = [0x00u8; 8];
    for sym in ["_rust_main", "_main"] {
        let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
        b.entry(0xFE00_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
        let text_idx = b.add_text(0xFE00_0000, SHF_EXECINSTR | SHF_ALLOC, &code);
        b.add_symbol(SymbolSpec::typed(
            sym,
            0xFE00_0004,
            2,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
        let resolved = resolve_rtt_entry_symbol(&b.build(), None);
        assert_eq!(resolved, Some((sym.to_string(), 0xFE00_0004)));
    }
}

#[test]
fn classify_mi_stopped_halts_on_fatal_signals_and_resumes_on_sigint() {
    for sig in ["SIGSEGV", "SIGBUS", "SIGILL", "SIGABRT", "SIGFPE"] {
        let line = format!("*stopped,reason=\"signal-received\",signal-name=\"{sig}\"");
        assert_eq!(classify_mi_stopped(&line), MiStopKind::HaltOrExit, "{sig}");
    }
    assert_eq!(
        classify_mi_stopped("*stopped,reason=\"signal-received\",signal-name=\"SIGINT\""),
        MiStopKind::Interrupted
    );
}

#[test]
fn format_gdb_path_preserves_plain_and_quotes_spaces() {
    assert_eq!(
        format_gdb_path(Path::new("/tmp/seg_0.bin")).unwrap(),
        "/tmp/seg_0.bin"
    );
    assert_eq!(
        format_gdb_path(Path::new("/tmp/dir with spaces/seg 0.bin")).unwrap(),
        "\"/tmp/dir with spaces/seg 0.bin\""
    );
    assert_eq!(
        format_gdb_path(Path::new("/tmp/it's/a\"b\\c.bin")).unwrap(),
        "\"/tmp/it's/a\\\"b\\\\c.bin\""
    );
    assert_eq!(
        format_mi_console_cmd("restore \"/tmp/a b.bin\" binary 0x80000000").unwrap(),
        "-interpreter-exec console \"restore \\\"/tmp/a b.bin\\\" binary 0x80000000\""
    );
}

#[test]
fn formatters_and_mi_reject_control_characters() {
    for bad in [
        "/tmp/app\nshell touch canary\n.elf",
        "/tmp/app\rshell touch canary.elf",
        "/tmp/app\0.elf",
        "/tmp/app\t.elf",
        "/tmp/app\x1b.elf",
        "/tmp/app\x7f.elf",
    ] {
        assert!(
            format_gdb_path(Path::new(bad)).is_err(),
            "format_gdb_path should reject {bad:?}"
        );
        assert!(
            format_mi_console_cmd(bad).is_err(),
            "format_mi_console_cmd should reject {bad:?}"
        );
        assert!(
            validate_mi_command(bad).is_err(),
            "validate_mi_command should reject {bad:?}"
        );
    }

    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let non_utf8 = Path::new(OsStr::from_bytes(b"/tmp/\xff/app.elf"));
        assert!(
            format_gdb_path(non_utf8).is_err(),
            "format_gdb_path should reject non-UTF-8 Unix paths"
        );
    }
}

#[test]
fn script_builders_reject_paths_with_control_characters() {
    let ok_path = Path::new("/tmp/ok.bin");
    for bad_raw in [
        "/tmp/bad\nshell id\n.bin",
        "/tmp/bad\rshell id.bin",
        "/tmp/bad\0.bin",
    ] {
        let bad_path = Path::new(bad_raw);

        // Segment path in batch script
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, bad_path)],
                None,
                None,
            )
            .is_err()
        );

        // Mailbox zero_bin and out_bin in batch script
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, ok_path)],
                Some((0xFDE0_0000, bad_path, ok_path)),
                None,
            )
            .is_err()
        );
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, ok_path)],
                Some((0xFDE0_0000, ok_path, bad_path)),
                None,
            )
            .is_err()
        );

        // RTT down_in, cb_out, up_out in batch script
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, ok_path)],
                None,
                Some(GdbRttScriptConfig {
                    cb_addr: 0xFDE0_0100,
                    cb_out: None,
                    up_out: None,
                    down_in: Some((bad_path, 4)),
                    down_inject_addr: Some(0xFE00_0040),
                    dropped_addr: None,
                }),
            )
            .is_err()
        );
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, ok_path)],
                None,
                Some(GdbRttScriptConfig {
                    cb_addr: 0xFDE0_0100,
                    cb_out: Some(bad_path),
                    up_out: Some(ok_path),
                    down_in: None,
                    down_inject_addr: None,
                    dropped_addr: None,
                }),
            )
            .is_err()
        );
        assert!(
            build_gdb_batch_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                "r10",
                &[(0xFE00_0000, ok_path)],
                None,
                Some(GdbRttScriptConfig {
                    cb_addr: 0xFDE0_0100,
                    cb_out: Some(ok_path),
                    up_out: Some(bad_path),
                    down_in: None,
                    down_inject_addr: None,
                    dropped_addr: None,
                }),
            )
            .is_err()
        );

        // Interactive script RTT down_in path
        assert!(
            build_gdb_interactive_script_with_rtt(
                "localhost:2331",
                0xFE00_0000,
                "_halt",
                Some(0xFE00_0100),
                &[(0xFE00_0000, ok_path)],
                Some(GdbRttScriptConfig {
                    cb_addr: 0xFDE0_0100,
                    cb_out: None,
                    up_out: None,
                    down_in: Some((bad_path, 4)),
                    down_inject_addr: None,
                    dropped_addr: None,
                }),
            )
            .is_err()
        );

        // Attach batch script mailbox and RTT output paths
        assert!(
            build_gdb_attach_batch_script_with_rtt(
                "localhost:2331",
                "_halt",
                Some(0xFE00_0100),
                "r10",
                Some((0xFDE0_0000, bad_path)),
                None,
            )
            .is_err()
        );
        assert!(
            build_gdb_attach_batch_script_with_rtt(
                "localhost:2331",
                "_halt",
                Some(0xFE00_0100),
                "r10",
                None,
                Some(GdbRttScriptConfig {
                    cb_addr: 0xFDE0_0100,
                    cb_out: Some(bad_path),
                    up_out: Some(ok_path),
                    down_in: None,
                    down_inject_addr: None,
                    dropped_addr: None,
                }),
            )
            .is_err()
        );
    }
}

#[test]
fn run_elf_gdb_with_stream_rejects_control_chars_in_elf_path() {
    let temp_dir = PrivateTempDir::new("rustauto-gdb-cmdi-reject").unwrap();
    let canary = temp_dir.path().join("gdb_cmdi_canary.marker");
    let cfg = GdbConfig {
        target: "127.0.0.1:1".to_string(),
        gdb_bin: Some("nonexistent-gdb-must-not-run".to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 5000,
        capture_rtt: false,
        stream_rtt: true,
        stdin_data: Vec::new(),
        flash: false,
        no_load: true,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
    };

    for bad_name in [
        format!("app\nshell touch {}\n.elf", canary.display()),
        "app\rshell touch canary.elf".to_string(),
        "app\0.elf".to_string(),
    ] {
        let bad_path = temp_dir.path().join(bad_name);
        let err =
            run_elf_gdb_with_stream(&bad_path, &[], Architecture::Rh850, &cfg, None).unwrap_err();
        assert!(
            err.contains("control characters"),
            "expected control-character validation error, got: {err}"
        );
        assert!(
            !canary.exists(),
            "canary file must never be created when ELF path contains control characters"
        );
    }
}

#[test]
fn builds_attach_scripts_without_restore_or_pc_reset() {
    let out = Path::new("/tmp/out.bin");
    let cb_out = Path::new("/tmp/rtt_cb.bin");
    let up_out = Path::new("/tmp/rtt_up.bin");
    let down_in = Path::new("/tmp/rtt_down.bin");

    let batch = build_gdb_attach_batch_script_with_rtt(
        "localhost:2331",
        "_halt",
        Some(0xFE00_0100),
        "r10",
        Some((0xFDE0_0000, out)),
        Some(GdbRttScriptConfig {
            cb_addr: 0xFDE0_0100,
            cb_out: Some(cb_out),
            up_out: Some(up_out),
            down_in: Some((down_in, 5)),
            down_inject_addr: Some(0xFE00_0040),
            dropped_addr: Some(0xFDE0_0150),
        }),
    )
    .unwrap();

    assert!(batch.contains("target remote localhost:2331"));
    assert!(batch.contains("break *0xfe000100"));
    assert!(batch.contains("continue"));
    assert!(batch.contains("RUSTAUTO_RET=0x%08x"));
    assert!(batch.contains("dump binary memory /tmp/out.bin 0xfde00000 0xfde00040"));
    assert!(batch.contains("dump binary memory /tmp/rtt_cb.bin 0xfde00100 0xfde00148"));
    assert!(batch.contains("detach"));
    assert!(batch.contains("quit"));
    assert!(
        !batch.contains("restore "),
        "attach must not restore: {batch}"
    );
    assert!(
        !batch.contains("set $pc"),
        "attach must not set $pc: {batch}"
    );
    assert!(
        !batch.contains("rtt_down.bin"),
        "attach must not inject RTT down buffer: {batch}"
    );

    let interactive = build_gdb_attach_interactive_script("127.0.0.1:3333", "_halt", None).unwrap();
    let ilines: Vec<&str> = interactive.lines().collect();
    assert_eq!(
        ilines,
        vec![
            "set pagination off",
            "set confirm off",
            "target remote 127.0.0.1:3333",
            "break _halt",
        ]
    );
    assert!(!interactive.contains("restore "));
    assert!(!interactive.contains("set $pc"));
}

#[test]
fn builds_timeout_diag_scripts_for_tricore_and_rh850() {
    let tc = build_gdb_timeout_diag_script("localhost:3333", Architecture::TriCore).unwrap();
    for expected in [
        "target remote localhost:3333",
        "output/x $pc",
        "output/x $psw",
        "output/x $fcx",
        "output/x $pcxi",
        "info registers",
        "bt 16",
        "detach",
        "quit",
    ] {
        assert!(tc.contains(expected), "missing '{expected}' in:\n{tc}");
    }
    assert!(!tc.contains("restore "));
    assert!(!tc.contains("set $pc"));

    let rh = build_gdb_timeout_diag_script("localhost:2331", Architecture::Rh850).unwrap();
    for expected in [
        "target remote localhost:2331",
        "output/x $pc",
        "output/x $psw",
        "output/x $feic",
        "output/x $eiic",
        "output/x $fepc",
        "output/x $eipc",
        "info registers",
        "bt 16",
        "detach",
        "quit",
    ] {
        assert!(rh.contains(expected), "missing '{expected}' in:\n{rh}");
    }
    assert!(!rh.contains("restore "));
    assert!(!rh.contains("set $pc"));
}

#[cfg(unix)]
#[test]
fn mock_batch_gdb_attach_passes_elf_and_skips_restore_and_pc_reset() {
    use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-batch-attach").unwrap();
    let elf_path = temp_dir.path().join("attach_tc.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-attach.py");
    let log_path = temp_dir.path().join("invoked.log");

    let code = [0x00u8, 0x90, 0x00, 0x00, 0x00, 0x90, 0x00, 0x00];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder.add_symbol(SymbolSpec::typed(
        "_halt",
        0x8000_0004,
        4,
        (STB_GLOBAL << 4) | 2,
        text_idx,
    ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    let mock_script = format!(
        r#"#!/usr/bin/env python3
import pathlib, sys

args = sys.argv[1:]
script_path = args[args.index("-x") + 1]
script_text = pathlib.Path(script_path).read_text()
pathlib.Path({log_path:?}).write_text("ARGS:" + " ".join(args) + "\n" + script_text)
assert "restore " not in script_text, f"unexpected restore in attach script:\n{{script_text}}"
assert "set $pc" not in script_text, f"unexpected set $pc in attach script:\n{{script_text}}"
assert any(a.endswith("attach_tc.elf") for a in args), f"missing elf arg: {{args}}"
print("RUSTAUTO_RET=0x0000002a")
"#,
        log_path = log_path.display().to_string()
    );
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:3333".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 5000,
        capture_rtt: false,
        stream_rtt: false,
        stdin_data: b"must-not-inject".to_vec(),
        flash: false,
        no_load: true,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
    };

    let report = run_elf_gdb(&elf_path, &elf_bytes, Architecture::TriCore, &cfg)
        .expect("batch attach run failed");
    assert_eq!(report.return_value, Some(42));
}

#[cfg(unix)]
#[test]
fn mock_batch_gdb_timeout_captures_registers_trap_state_and_backtrace() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-batch-timeout").unwrap();
    let elf_path = temp_dir.path().join("hang_tc.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-timeout.py");
    let mock_fail_gdb = temp_dir.path().join("mock-gdb-timeout-fail.py");

    let code = [0x00u8, 0x90, 0x00, 0x00];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    // 1. Mock GDB that hangs on run.gdb, then dumps TriCore trap registers, info registers, and bt 16 on timeout_diag.gdb.
    let mock_script = r##"#!/usr/bin/env python3
import pathlib, sys, time

args = sys.argv[1:]
script_path = args[args.index("-x") + 1]
script_text = pathlib.Path(script_path).read_text()
if "info registers" in script_text and "bt 16" in script_text:
    assert "output/x $pc" in script_text
    assert "output/x $psw" in script_text
    assert "output/x $fcx" in script_text
    assert "output/x $pcxi" in script_text
    assert any(a.endswith("hang_tc.elf") for a in args)
    print("TRAP_REGISTERS:")
    print("  $pc = 0x80000044")
    print("  $psw = 0x00000b80")
    print("  $fcx = 0x00070010")
    print("  $pcxi = 0x0047000f")
    print("REGISTERS:")
    print("d2             0xdeadbeef")
    print("BACKTRACE:")
    print("#0  0x80000044 in trap_class_4 ()")
    print("#1  0x80000010 in rust_main ()")
    sys.exit(0)
time.sleep(10)
"##;
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:3333".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 400,
        capture_rtt: false,
        stream_rtt: false,
        stdin_data: Vec::new(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: DEFAULT_RTT_POLL_INTERVAL_MS,
    };

    let err = run_elf_gdb(&elf_path, &elf_bytes, Architecture::TriCore, &cfg).unwrap_err();
    assert!(err.contains("timed out after 400ms"), "{err}");
    assert!(err.contains("TIMEOUT_DIAGNOSTICS:"), "{err}");
    assert!(err.contains("$pc = 0x80000044"), "{err}");
    assert!(err.contains("$psw = 0x00000b80"), "{err}");
    assert!(err.contains("$fcx = 0x00070010"), "{err}");
    assert!(err.contains("$pcxi = 0x0047000f"), "{err}");
    assert!(err.contains("d2             0xdeadbeef"), "{err}");
    assert!(err.contains("trap_class_4"), "{err}");

    // 2. Mock GDB where follow-up diagnostic probe fails (connection refused).
    let mock_fail_script = r#"#!/usr/bin/env python3
import pathlib, sys, time

args = sys.argv[1:]
script_path = args[args.index("-x") + 1]
script_text = pathlib.Path(script_path).read_text()
if "info registers" in script_text:
    sys.stderr.write("localhost:3333: Connection refused.\n")
    sys.exit(1)
time.sleep(10)
"#;
    write_private_file(&mock_fail_gdb, mock_fail_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_fail_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_fail_gdb, perms).unwrap();

    let fail_cfg = GdbConfig {
        gdb_bin: Some(mock_fail_gdb.display().to_string()),
        ..cfg
    };
    let err = run_elf_gdb(&elf_path, &elf_bytes, Architecture::TriCore, &fail_cfg).unwrap_err();
    assert!(err.contains("timed out after 400ms"), "{err}");
    assert!(
        err.contains("timeout diagnostic register/backtrace capture failed"),
        "{err}"
    );
    assert!(err.contains("Connection refused"), "{err}");
}

#[cfg(unix)]
#[test]
fn mock_gdb_mi_attach_loads_symbols_without_restore_and_captures_rh850_timeout_diagnostics() {
    use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-attach-diag").unwrap();
    let elf_path = temp_dir.path().join("attach_rh850.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-mi-attach-diag.py");

    let code = [0x00u8; 16];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_V800);
    builder
        .entry(0xFE00_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0xFE00_0000, &code));
    let text_idx = builder.add_text(0xFE00_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "_halt",
            0xFE00_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_SYMBOL,
            0xFDE0_0100,
            72,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    let mock_script = r##"#!/usr/bin/env python3
import sys

REGS = {
    "$pc": "0xfe000120",
    "$psw": "0x00000020",
    "$feic": "0x00000010",
    "$eiic": "0x00000000",
    "$fepc": "0xfe00011c",
    "$eipc": "0xfe000080",
}

saw_symbol_file = False
sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-file-symbol-file "):
        assert "attach_rh850.elf" in cmd, f"unexpected symbol file cmd: {cmd}"
        saw_symbol_file = True
        sys.stdout.write("^done\n(gdb)\n")
    elif "restore " in cmd or cmd.startswith("-gdb-set $pc"):
        sys.stdout.write(f'^error,msg="destructive command forbidden in attach mode: {cmd}"\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        sys.stdout.write('^error,msg="memory write forbidden in attach mode"\n(gdb)\n')
    elif cmd == "-exec-continue":
        assert saw_symbol_file, "expected -file-symbol-file before -exec-continue"
        sys.stdout.write("^running\n(gdb)\n")
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression "):
        val = None
        for reg, reg_val in REGS.items():
            if reg in cmd:
                val = reg_val
                break
        if val is not None:
            sys.stdout.write(f'^done,value="{val}"\n(gdb)\n')
        else:
            sys.stdout.write("^done\n(gdb)\n")
    elif cmd == '-interpreter-exec console "info registers"':
        sys.stdout.write('~"r10            0x12345678\\t305419896\\n"\n^done\n(gdb)\n')
    elif cmd == '-interpreter-exec console "bt 16"':
        sys.stdout.write('~"#0  0xfe000120 in fe_exception_handler ()\\n"\n~"#1  0xfe00011c in rust_main ()\\n"\n^done\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"##;
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:2331".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 500,
        capture_rtt: false,
        stream_rtt: true,
        stdin_data: b"must-not-write".to_vec(),
        flash: false,
        no_load: true,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: 1000,
    };

    let err = run_elf_gdb(&elf_path, &elf_bytes, Architecture::Rh850, &cfg).unwrap_err();
    assert!(err.contains("timed out after 500ms"), "{err}");
    assert!(err.contains("TIMEOUT_DIAGNOSTICS:"), "{err}");
    for expected in [
        "$pc = 0xfe000120",
        "$psw = 0x00000020",
        "$feic = 0x00000010",
        "$eiic = 0x00000000",
        "$fepc = 0xfe00011c",
        "$eipc = 0xfe000080",
        "r10            0x12345678",
        "fe_exception_handler",
    ] {
        assert!(err.contains(expected), "missing '{expected}' in:\n{err}");
    }
}

#[cfg(unix)]
#[test]
fn mock_gdb_mi_pre_injection_timeout_drains_rtt_and_captures_diagnostics() {
    use rustauto_elf::test_support::{SHF_ALLOC, STB_GLOBAL, SymbolSpec};
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = PrivateTempDir::new("rustauto-gdb-mi-pre-inject-timeout").unwrap();
    let elf_path = temp_dir.path().join("pre_inject_hang_tc.elf");
    let mock_gdb = temp_dir.path().join("mock-gdb-mi-pre-inject-timeout.py");

    let code = [0x00u8; 16];
    let mut builder = Elf32Builder::new(rustauto_elf::ET_EXEC, rustauto_elf::EM_TRICORE);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = builder.add_text(0x8000_0000, rustauto_elf::SHF_EXECINSTR | SHF_ALLOC, &code);
    builder
        .add_symbol(SymbolSpec::typed(
            "rust_main",
            0x8000_0008,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            "_halt",
            0x8000_000C,
            4,
            (STB_GLOBAL << 4) | 2,
            text_idx,
        ))
        .add_symbol(SymbolSpec::typed(
            SEGGER_RTT_SYMBOL,
            0x7000_0100,
            72,
            (STB_GLOBAL << 4) | 1,
            text_idx,
        ));
    let elf_bytes = builder.build();
    write_private_file(&elf_path, &elf_bytes).unwrap();

    let mock_script = r##"#!/usr/bin/env python3
import struct, sys

CB_ADDR = 0x70000100
UP_ADDR = 0x70000200
UP_SZ = 256
BOOT_MSG = b"boot-hang-before-main\n"

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0x80001000, UP_ADDR, UP_SZ, len(BOOT_MSG), 0, 0)
up_ram = bytearray(UP_SZ)
up_ram[0:len(BOOT_MSG)] = BOOT_MSG

REGS = {
    "$pc": "0x80000004",
    "$psw": "0x00000b80",
    "$fcx": "0x00070010",
    "$pcxi": "0x0047000f",
}

def read_mem(addr, length):
    if CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        return bytes(cb[off:off + length])
    if UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
        off = addr - UP_ADDR
        return bytes(up_ram[off:off + length])
    return b"\x00" * length

def write_mem(addr, data):
    if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
        off = addr - CB_ADDR
        cb[off:off + len(data)] = data

saw_tbreak = False
sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd == "-break-insert -t *0x80000008":
        saw_tbreak = True
        sys.stdout.write('^done,bkpt={number="2",disp="del",addr="0x80000008"}\n(gdb)\n')
    elif cmd == "-exec-continue":
        assert saw_tbreak, "expected deferred entry tbreak before -exec-continue"
        # Hang before hitting rust_main so wait_for_stop times out.
        sys.stdout.write("^running\n(gdb)\n")
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        data = read_mem(addr, length)
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        write_mem(addr, data)
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd.startswith("-data-evaluate-expression "):
        val = None
        for reg, reg_val in sorted(REGS.items(), key=lambda kv: -len(kv[0])):
            if reg in cmd:
                val = reg_val
                break
        if val is not None:
            sys.stdout.write(f'^done,value="{val}"\n(gdb)\n')
        else:
            sys.stdout.write("^done\n(gdb)\n")
    elif cmd == '-interpreter-exec console "info registers"':
        sys.stdout.write('~"d2             0xdeadbeef\\t-559038737\\n"\n^done\n(gdb)\n')
    elif cmd == '-interpreter-exec console "bt 16"':
        sys.stdout.write('~"#0  0x80000004 in _start ()\\n"\n^done\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"##;
    write_private_file(&mock_gdb, mock_script.as_bytes()).unwrap();
    let mut perms = fs::metadata(&mock_gdb).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&mock_gdb, perms).unwrap();

    let cfg = GdbConfig {
        target: "localhost:3333".to_string(),
        gdb_bin: Some(mock_gdb.display().to_string()),
        mode: GdbMode::Batch,
        probe: GdbProbe::OpenOcd,
        halt_symbol: "_halt".to_string(),
        timeout_ms: 400,
        capture_rtt: true,
        stream_rtt: true,
        stdin_data: b"hello\n".to_vec(),
        flash: false,
        no_load: false,
        rtt_entry_symbol: None,
        rtt_poll_interval_ms: 1000,
    };

    let mut streamed = Vec::new();
    let err = run_elf_gdb_with_stream(
        &elf_path,
        &elf_bytes,
        Architecture::TriCore,
        &cfg,
        Some(&mut streamed),
    )
    .unwrap_err();
    assert!(
        err.contains("timed out or disconnected before RTT stdin injection while running"),
        "{err}"
    );
    assert!(
        err.contains("RTT_CONSOLE:\nboot-hang-before-main\n"),
        "{err}"
    );
    assert_eq!(streamed, b"boot-hang-before-main\n");
    assert!(err.contains("TIMEOUT_DIAGNOSTICS:"), "{err}");
    for expected in [
        "$pc = 0x80000004",
        "$psw = 0x00000b80",
        "$fcx = 0x00070010",
        "$pcxi = 0x0047000f",
        "d2             0xdeadbeef",
        "in _start ()",
    ] {
        assert!(err.contains(expected), "missing '{expected}' in:\n{err}");
    }
}
