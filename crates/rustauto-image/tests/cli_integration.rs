use rustauto_bmhd::ieee802_3_crc32;
use rustauto_elf::test_support::{
    Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
};
use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC, SHF_EXECINSTR};
use rustauto_image::{decode_ihex, decode_srec};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_rustauto-image");

#[test]
fn cli_help_version_and_usage_errors() {
    let help = Command::new(BIN).arg("--help").output().unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("Usage: rustauto-image"));
    assert!(stdout.contains("--hex"));
    assert!(stdout.contains("--srec"));
    assert!(stdout.contains("--bin"));
    assert!(stdout.contains("--gap-fill"));
    assert!(stdout.contains("--crc-range"));
    assert!(stdout.contains("/include"));
    assert!(stdout.contains("separate output directory"));

    let ver = Command::new(BIN).arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-image "));

    let bad = Command::new(BIN).arg("--bogus").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn cli_generates_deterministic_hex_srec_bin_with_gap_fill_and_crc() {
    let code: Vec<u8> = (0u8..32).collect();
    let crc_slot = [0xFFu8; 4];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_00FC, &crc_slot));
    b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    let crc_idx = b.add_text_section(".crc", 0x8000_00FC, SHF_ALLOC, &crc_slot);
    b.add_symbol(SymbolSpec {
        name: "__app_crc32".to_string(),
        st_value: 0x8000_00FC,
        st_size: 4,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: crc_idx,
    });
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-cli").unwrap();
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, &elf).unwrap();

    let hex1 = td.path().join("run1.hex");
    let srec1 = td.path().join("run1.srec");
    let bin1 = td.path().join("run1.bin");
    let hex2 = td.path().join("run2.hex");
    let srec2 = td.path().join("run2.srec");
    let bin2 = td.path().join("run2.bin");

    for (hex, srec, bin) in [(&hex1, &srec1, &bin1), (&hex2, &srec2, &bin2)] {
        let out = Command::new(BIN)
            .arg(&elf_path)
            .args([
                "--hex",
                &hex.display().to_string(),
                "--srec",
                &srec.display().to_string(),
                "--bin",
                &bin.display().to_string(),
                "--gap-fill",
                "0x80000000..0x800000FC",
                "--fill-byte",
                "0xFF",
                "--crc-range",
                "0x80000000..0x800000FC",
                "--crc-symbol",
                "__app_crc32",
                "--crc-algo",
                "ieee",
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("\"tool\":\"rustauto-image\""), "{stdout}");
        assert!(stdout.contains("\"arch\":\"tricore\""), "{stdout}");
        assert!(stdout.contains("\"target\":\"0x800000fc\""), "{stdout}");
    }

    // Bit-for-bit reproducible across runs.
    let hex_bytes = fs::read_to_string(&hex1).unwrap();
    let srec_bytes = fs::read_to_string(&srec1).unwrap();
    let bin_bytes = fs::read(&bin1).unwrap();
    assert_eq!(hex_bytes, fs::read_to_string(&hex2).unwrap());
    assert_eq!(srec_bytes, fs::read_to_string(&srec2).unwrap());
    assert_eq!(bin_bytes, fs::read(&bin2).unwrap());

    // No build paths leaked into HEX or SREC.
    assert!(!hex_bytes.contains("rustauto-image-cli"));
    assert!(!srec_bytes.contains("rustauto-image-cli"));

    // Verify filled payload and embedded IEEE 802.3 CRC-32.
    assert_eq!(bin_bytes.len(), 0x100);
    assert_eq!(&bin_bytes[0..32], &code[..]);
    assert!(bin_bytes[32..0xFC].iter().all(|&byte| byte == 0xFF));
    let expected_crc = ieee802_3_crc32(&bin_bytes[0..0xFC]);
    assert_eq!(&bin_bytes[0xFC..0x100], &expected_crc.to_le_bytes());

    let dec_hex = decode_ihex(&hex_bytes).unwrap();
    assert_eq!(dec_hex.regions.len(), 1);
    assert_eq!(dec_hex.regions[0].start, 0x8000_0000);
    assert_eq!(dec_hex.regions[0].data, bin_bytes);

    let dec_srec = decode_srec(&srec_bytes).unwrap();
    assert_eq!(dec_srec.regions.len(), 1);
    assert_eq!(dec_srec.regions[0].start, 0x8000_0000);
    assert_eq!(dec_srec.regions[0].data, bin_bytes);
}

#[test]
fn cli_supports_rh850_elf32_images() {
    let code = [0x00, 0x00, 0x7F, 0x00, 0x01, 0x02, 0x03, 0x04];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &code));
    b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-rh850").unwrap();
    let elf_path = td.path().join("rh850.elf");
    let hex_path = td.path().join("rh850.hex");
    let srec_path = td.path().join("rh850.srec");
    let bin_path = td.path().join("rh850.bin");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &hex_path.display().to_string(),
            "--srec",
            &srec_path.display().to_string(),
            "--bin",
            &bin_path.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"arch\":\"rh850\""));
    assert_eq!(fs::read(&bin_path).unwrap(), code);
    assert_eq!(
        decode_ihex(&fs::read_to_string(&hex_path).unwrap())
            .unwrap()
            .regions[0]
            .data,
        code
    );
    assert_eq!(
        decode_srec(&fs::read_to_string(&srec_path).unwrap())
            .unwrap()
            .regions[0]
            .data,
        code
    );
}

#[test]
fn cli_bin_with_crc_range_defaults_gap_fill_to_0xff_and_matches_crc() {
    let code: Vec<u8> = (0u8..32).collect();
    let rodata = [0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &rodata));
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-crc-bin").unwrap();
    let elf_path = td.path().join("ecu.elf");
    let bin_path = td.path().join("ecu.bin");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--bin",
            &bin_path.display().to_string(),
            "--crc-range",
            "0x80000000..0x800000FC",
            "--crc-addr",
            "0x800000FC",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let bin_bytes = fs::read(&bin_path).unwrap();
    assert_eq!(bin_bytes.len(), 0x100);
    assert_eq!(&bin_bytes[0..32], &code[..]);
    assert!(bin_bytes[32..0x40].iter().all(|&byte| byte == 0xFF));
    assert_eq!(&bin_bytes[0x40..0x48], &rodata[..]);
    assert!(bin_bytes[0x48..0xFC].iter().all(|&byte| byte == 0xFF));

    let expected_crc = ieee802_3_crc32(&bin_bytes[0..0xFC]);
    assert_eq!(&bin_bytes[0xFC..0x100], &expected_crc.to_le_bytes());
}

#[test]
fn cli_bare_bin_defaults_gap_fill_to_0x00() {
    let seg1 = [0x11u8; 16];
    let seg2 = [0x22u8; 8];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &seg1))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0020, &seg2));
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-bare-bin").unwrap();
    let elf_path = td.path().join("bare.elf");
    let bin_path = td.path().join("bare.bin");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args(["--bin", &bin_path.display().to_string()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let bin_bytes = fs::read(&bin_path).unwrap();
    assert_eq!(bin_bytes.len(), 0x28);
    assert_eq!(&bin_bytes[0..0x10], &seg1[..]);
    assert!(bin_bytes[0x10..0x20].iter().all(|&byte| byte == 0x00));
    assert_eq!(&bin_bytes[0x20..0x28], &seg2[..]);
}

#[test]
fn cli_rejects_invalid_srec_width_during_arg_parsing() {
    let td = PrivateTempDir::new("rustauto-image-bad-srec-width").unwrap();
    let nonexistent_elf = td.path().join("does-not-exist.elf");
    let srec_path = td.path().join("out.srec");

    let out = Command::new(BIN)
        .arg(&nonexistent_elf)
        .args(["--srec", &srec_path.display().to_string(), "--width", "251"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("s37") && stderr.contains("250"), "{stderr}");
    assert!(!srec_path.exists());
}

#[test]
fn cli_rejects_empty_range_without_writing_bin_file() {
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0xAA; 16]));
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-empty-range").unwrap();
    let elf_path = td.path().join("ecu.elf");
    let bin_path = td.path().join("empty.bin");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--bin",
            &bin_path.display().to_string(),
            "--range",
            "0x90000000..0x90001000",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--range 0x90000000..0x90001000"),
        "{stderr}"
    );
    assert!(!bin_path.exists());
}

#[test]
fn cli_merges_hex_elf_srec_and_bin_deterministically_with_crc32_and_crc16() {
    use rustauto_image::{
        Crc16Profile, Crc32Profile, FlashImage, IhexOptions, Region, SrecOptions,
    };

    let td = PrivateTempDir::new("rustauto-image-multi").unwrap();

    // 1. Bootloader Intel HEX at 0x8000_0000 (entry 0x8000_0000)
    let boot_payload = [0xB0, 0x07, 0x10, 0xAD, 0x01, 0x02, 0x03, 0x04];
    let boot_hex = FlashImage::from_regions(
        0,
        Some(0x8000_0000),
        vec![Region {
            start: 0x8000_0000,
            data: boot_payload.to_vec(),
        }],
    )
    .unwrap()
    .to_ihex(&IhexOptions::default())
    .unwrap();
    let boot_path = td.path().join("boot.hex");
    fs::write(&boot_path, boot_hex).unwrap();

    // 2. Application ELF32 at 0x8000_0100 with symbol __app_crc32 at 0x8000_01FC
    let app_payload: Vec<u8> = (0x10u8..0x30u8).collect();
    let crc_slot = [0xFFu8; 4];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0100)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0100, &app_payload))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_01FC, &crc_slot));
    b.add_text_section(
        ".text",
        0x8000_0100,
        SHF_ALLOC | SHF_EXECINSTR,
        &app_payload,
    );
    let crc_idx = b.add_text_section(".crc", 0x8000_01FC, SHF_ALLOC, &crc_slot);
    b.add_symbol(SymbolSpec {
        name: "__app_crc32".to_string(),
        st_value: 0x8000_01FC,
        st_size: 4,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: crc_idx,
    });
    let app_path = td.path().join("app.elf");
    fs::write(&app_path, b.build()).unwrap();

    // 3. Calibration raw binary loaded at 0x8000_0200
    let cal_payload = b"123456789";
    let cal_path = td.path().join("cal.bin");
    fs::write(&cal_path, cal_payload).unwrap();
    let cal_spec = format!("{}@0x80000200", cal_path.display());

    // 4. Patch Motorola S-Record at 0x8000_0300
    let patch_payload = [0xDE, 0xAD, 0xC0, 0xDE];
    let patch_srec = FlashImage::from_regions(
        0,
        Some(0x8000_0300),
        vec![Region {
            start: 0x8000_0300,
            data: patch_payload.to_vec(),
        }],
    )
    .unwrap()
    .to_srec(&SrecOptions::default())
    .unwrap();
    let patch_path = td.path().join("patch.srec");
    fs::write(&patch_path, patch_srec).unwrap();

    let hex1 = td.path().join("merged1.hex");
    let srec1 = td.path().join("merged1.srec");
    let bin1 = td.path().join("merged1.bin");
    let hex2 = td.path().join("merged2.hex");
    let srec2 = td.path().join("merged2.srec");
    let bin2 = td.path().join("merged2.bin");

    let run_order_1 = Command::new(BIN)
        .args([
            "--input",
            &boot_path.display().to_string(),
            "--input",
            &app_path.display().to_string(),
            "--input",
            &cal_spec,
            "--input",
            &patch_path.display().to_string(),
            "--crc",
            "profile=ieee,range=0x80000100..0x800001FC,symbol=__app_crc32,endian=little,fill=0xFF",
            "--crc",
            "profile=crc16-ccitt,range=0x80000200..0x80000209,addr=0x80000220,endian=big",
            "--hex",
            &hex1.display().to_string(),
            "--srec",
            &srec1.display().to_string(),
            "--bin",
            &bin1.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        run_order_1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_order_1.stderr)
    );

    // Reverse --input order to verify bit-for-bit order-independent determinism.
    let run_order_2 = Command::new(BIN)
        .args([
            "--input",
            &patch_path.display().to_string(),
            "--input",
            &cal_spec,
            "--input",
            &app_path.display().to_string(),
            "--input",
            &boot_path.display().to_string(),
            "--crc",
            "profile=ieee,range=0x80000100..0x800001FC,symbol=__app_crc32,endian=little,fill=0xFF",
            "--crc",
            "profile=crc16-ccitt,range=0x80000200..0x80000209,addr=0x80000220,endian=big",
            "--hex",
            &hex2.display().to_string(),
            "--srec",
            &srec2.display().to_string(),
            "--bin",
            &bin2.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        run_order_2.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_order_2.stderr)
    );

    let hex_text = fs::read_to_string(&hex1).unwrap();
    let srec_text = fs::read_to_string(&srec1).unwrap();
    let bin_bytes = fs::read(&bin1).unwrap();
    assert_eq!(hex_text, fs::read_to_string(&hex2).unwrap());
    assert_eq!(srec_text, fs::read_to_string(&srec2).unwrap());
    assert_eq!(bin_bytes, fs::read(&bin2).unwrap());

    // Verify expected CRC-32 and CRC-16 values.
    let mut app_window = vec![0xFFu8; 0xFC];
    app_window[..app_payload.len()].copy_from_slice(&app_payload);
    let expected_crc32 = Crc32Profile::Ieee.compute(&app_window);
    let expected_crc16 = Crc16Profile::Ccitt.compute(cal_payload);
    assert_eq!(expected_crc16, 0x29B1);

    // Round-trip decode HEX and SREC and check both checksums and all payloads.
    for decoded_regions in [
        decode_ihex(&hex_text).unwrap().regions,
        decode_srec(&srec_text).unwrap().regions,
    ] {
        let img = FlashImage::from_regions(0, Some(0x8000_0000), decoded_regions).unwrap();
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x80000000..0x80000008").unwrap(),
                0
            )
            .unwrap(),
            boot_payload
        );
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x80000100..0x80000120").unwrap(),
                0
            )
            .unwrap(),
            app_payload
        );
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x800001FC..0x80000200").unwrap(),
                0
            )
            .unwrap(),
            expected_crc32.to_le_bytes()
        );
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x80000200..0x80000209").unwrap(),
                0
            )
            .unwrap(),
            cal_payload
        );
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x80000220..0x80000222").unwrap(),
                0
            )
            .unwrap(),
            expected_crc16.to_be_bytes()
        );
        assert_eq!(
            img.read_range(
                rustauto_image::AddressRange::parse("0x80000300..0x80000304").unwrap(),
                0
            )
            .unwrap(),
            patch_payload
        );
    }

    // Verify extended --json summary keeps backward-compatible top-level keys.
    let stdout = String::from_utf8_lossy(&run_order_1.stdout);
    assert!(stdout.contains("\"tool\":\"rustauto-image\""), "{stdout}");
    assert!(stdout.contains("\"arch\":\"tricore\""), "{stdout}");
    assert!(stdout.contains("\"entry\":\"0x80000000\""), "{stdout}");
    assert!(stdout.contains("\"inputs\":["), "{stdout}");
    assert!(stdout.contains("\"format\":\"ihex\""), "{stdout}");
    assert!(stdout.contains("\"format\":\"elf32\""), "{stdout}");
    assert!(stdout.contains("\"format\":\"bin\""), "{stdout}");
    assert!(stdout.contains("\"format\":\"srec\""), "{stdout}");
    assert!(stdout.contains("\"crc\":{"), "{stdout}");
    assert!(stdout.contains("\"crcs\":["), "{stdout}");
    assert!(stdout.contains("\"profile\":\"ieee\""), "{stdout}");
    assert!(stdout.contains("\"profile\":\"crc16-ccitt\""), "{stdout}");
    assert!(
        stdout.contains(&format!("\"checksum\":\"0x{expected_crc32:08x}\"")),
        "{stdout}"
    );
    assert!(stdout.contains("\"checksum\":\"0x29b1\""), "{stdout}");
}

#[test]
fn cli_rejects_overlapping_inputs_with_clear_diagnostic() {
    let td = PrivateTempDir::new("rustauto-image-overlap").unwrap();

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0x11; 32]));
    b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &[0x11; 32]);
    let app_path = td.path().join("app.elf");
    fs::write(&app_path, b.build()).unwrap();

    let cal_path = td.path().join("cal.bin");
    fs::write(&cal_path, [0x22; 32]).unwrap();
    let cal_spec = format!("{}@0x80000010", cal_path.display());

    let out_hex = td.path().join("out.hex");
    let out = Command::new(BIN)
        .args([
            "--input",
            &app_path.display().to_string(),
            "--input",
            &cal_spec,
            "--hex",
            &out_hex.display().to_string(),
        ])
        .output()
        .unwrap();

    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("0x80000010..0x80000020"), "{stderr}");
    assert!(stderr.contains("app.elf"), "{stderr}");
    assert!(stderr.contains("cal.bin@0x80000010"), "{stderr}");
    assert!(!out_hex.exists());
}

#[test]
fn cli_rejects_ambiguous_crc_symbol_and_overlapping_crc_targets() {
    let td = PrivateTempDir::new("rustauto-image-crc-errors").unwrap();

    let make_elf = |base: u32, sym_addr: u32| -> Vec<u8> {
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(base)
            .add_phdr(ProgramHeaderSpec::load_bytes(base, &[0xAA; 16]))
            .add_phdr(ProgramHeaderSpec::load_bytes(sym_addr, &[0xFF; 4]));
        b.add_text_section(".text", base, SHF_ALLOC | SHF_EXECINSTR, &[0xAA; 16]);
        let crc_idx = b.add_text_section(".crc", sym_addr, SHF_ALLOC, &[0xFF; 4]);
        b.add_symbol(SymbolSpec {
            name: "__dup_crc".to_string(),
            st_value: sym_addr,
            st_size: 4,
            st_info: (STB_GLOBAL << 4) | 1,
            st_other: 0,
            st_shndx: crc_idx,
        });
        b.build()
    };

    let elf1 = td.path().join("boot.elf");
    let elf2 = td.path().join("app.elf");
    fs::write(&elf1, make_elf(0x8000_0000, 0x8000_0020)).unwrap();
    fs::write(&elf2, make_elf(0x8001_0000, 0x8001_0020)).unwrap();
    let out_hex = td.path().join("out.hex");

    // Ambiguous symbol across multiple ELF32 inputs.
    let ambig = Command::new(BIN)
        .args([
            "--input",
            &elf1.display().to_string(),
            "--input",
            &elf2.display().to_string(),
            "--crc",
            "profile=ieee,range=0x80000000..0x80000010,symbol=__dup_crc",
            "--hex",
            &out_hex.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(ambig.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&ambig.stderr);
    assert!(stderr.contains("ambiguous"), "{stderr}");
    assert!(stderr.contains("boot.elf"), "{stderr}");
    assert!(stderr.contains("app.elf"), "{stderr}");

    // Overlapping CRC target ranges.
    let collide = Command::new(BIN)
        .args([
            "--input",
            &elf1.display().to_string(),
            "--crc",
            "profile=ieee,range=0x80000000..0x80000010,addr=0x80000020",
            "--crc",
            "profile=crc16-modbus,range=0x80000000..0x80000010,addr=0x80000022",
            "--hex",
            &out_hex.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(collide.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&collide.stderr);
    assert!(stderr.contains("overlaps another CRC target"), "{stderr}");
}
#[test]
fn cli_bin_with_crc_spec_defaults_gap_fill_to_0xff_and_matches_crc() {
    let code: Vec<u8> = (0u8..32).collect();
    let rodata = [0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE, 0xBA, 0xBE];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0040, &rodata));
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-crc-spec-bin").unwrap();
    let elf_path = td.path().join("ecu.elf");
    let bin_path = td.path().join("ecu.bin");
    fs::write(&elf_path, &elf).unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--bin",
            &bin_path.display().to_string(),
            "--crc",
            "range=0x80000000..0x800000FC,addr=0x800000FC",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let bin_bytes = fs::read(&bin_path).unwrap();
    assert_eq!(bin_bytes.len(), 0x100);
    assert_eq!(&bin_bytes[0..32], &code[..]);
    assert!(bin_bytes[32..0x40].iter().all(|&byte| byte == 0xFF));
    assert_eq!(&bin_bytes[0x40..0x48], &rodata[..]);
    assert!(bin_bytes[0x48..0xFC].iter().all(|&byte| byte == 0xFF));

    let expected_crc = ieee802_3_crc32(&bin_bytes[0..0xFC]);
    assert_eq!(&bin_bytes[0xFC..0x100], &expected_crc.to_le_bytes());
}

#[test]
fn cli_manifest_produces_byte_identical_output_to_equivalent_cli_flags() {
    let code = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &code));
    b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-manifest").unwrap();
    let elf_path = td.path().join("rh850_prod.elf");
    fs::write(&elf_path, &elf).unwrap();

    // Manifest mirroring CC-RH: -form=stype -s9 -space=FF=00000000-000000FB -crc=000000FC=00000000-000000FB/32-MPEG-2:big
    let manifest_path = td.path().join("prod.manifest.json");
    fs::write(
        &manifest_path,
        r#"{
  "schema_version": 1,
  "source": "prod.sub",
  "output": "prod.mot",
  "image": {
    "format": "srec",
    "form_raw": "stype",
    "srec_variant": "s19",
    "fill_byte": "0xFF",
    "gap_fills": ["0x00000000..0x000000FC"],
    "crc": {
      "range": "0x00000000..0x000000FC",
      "addr": "0x000000FC",
      "algo": "mpeg2",
      "endian": "big"
    }
  }
}
"#,
    )
    .unwrap();

    // 1. Run with --manifest only (output format & path derived from manifest + elf_path).
    let out_manifest_auto = Command::new(BIN)
        .arg(&elf_path)
        .args(["--manifest", &manifest_path.display().to_string(), "--json"])
        .output()
        .unwrap();
    assert!(
        out_manifest_auto.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_manifest_auto.stderr)
    );
    let auto_srec_path = elf_path.with_extension("srec");
    let auto_srec = fs::read_to_string(&auto_srec_path).unwrap();
    assert!(auto_srec.contains("\nS1"), "{auto_srec}");
    assert!(auto_srec.ends_with("S9030000FC\n"), "{auto_srec}");

    // 2. Run with equivalent explicit CLI flags and compare byte-for-byte.
    let cli_srec_path = td.path().join("cli_equiv.srec");
    let out_cli = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--srec",
            &cli_srec_path.display().to_string(),
            "--srec-format",
            "s19",
            "--gap-fill",
            "0x00000000..0x000000FC",
            "--fill-byte",
            "0xFF",
            "--crc-range",
            "0x00000000..0x000000FC",
            "--crc-addr",
            "0x000000FC",
            "--crc-algo",
            "mpeg2",
            "--crc-endian",
            "big",
        ])
        .output()
        .unwrap();
    assert!(
        out_cli.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_cli.stderr)
    );
    let cli_srec = fs::read_to_string(&cli_srec_path).unwrap();
    assert_eq!(auto_srec, cli_srec);

    // 3. Verify Intel HEX and raw BIN manifests also produce byte-identical output vs CLI.
    let hex_manifest = td.path().join("hex.manifest.json");
    fs::write(
        &hex_manifest,
        r#"{"schema_version":1,"image":{"format":"hex","fill_byte":"0xAA","gap_fills":["0x00000000..0x00000020"],"crc":null}}"#,
    )
    .unwrap();
    let hex_from_manifest = td.path().join("m.hex");
    let hex_from_cli = td.path().join("c.hex");
    let out_m_hex = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--manifest",
            &hex_manifest.display().to_string(),
            "--hex",
            &hex_from_manifest.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(out_m_hex.status.success());
    let out_c_hex = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &hex_from_cli.display().to_string(),
            "--gap-fill",
            "0x00000000..0x00000020",
            "--fill-byte",
            "0xAA",
        ])
        .output()
        .unwrap();
    assert!(out_c_hex.status.success());
    assert_eq!(
        fs::read_to_string(&hex_from_manifest).unwrap(),
        fs::read_to_string(&hex_from_cli).unwrap()
    );

    // 4. Verify CLI override takes precedence over manifest srec_variant.
    let override_srec = td.path().join("override_s37.srec");
    let out_override = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--manifest",
            &manifest_path.display().to_string(),
            "--srec",
            &override_srec.display().to_string(),
            "--srec-format",
            "s37",
        ])
        .output()
        .unwrap();
    assert!(out_override.status.success());
    let override_text = fs::read_to_string(&override_srec).unwrap();
    assert!(override_text.contains("\nS3"), "{override_text}");
    assert!(
        override_text.ends_with("S70500000000FA\n"),
        "{override_text}"
    );

    // 5. Verify invalid manifest returns error exit code 1.
    let bad_manifest = td.path().join("bad.manifest.json");
    fs::write(&bad_manifest, r#"{"schema_version": 99, "image": {}}"#).unwrap();
    let out_bad = Command::new(BIN)
        .arg(&elf_path)
        .args(["--manifest", &bad_manifest.display().to_string()])
        .output()
        .unwrap();
    assert_eq!(out_bad.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out_bad.stderr).contains("schema_version"),
        "{}",
        String::from_utf8_lossy(&out_bad.stderr)
    );
}

#[test]
fn cli_end_to_end_rlink_to_ld_manifest_handoff() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/rlink-to-ld.py");
    let td = PrivateTempDir::new("rustauto-image-e2e").unwrap();
    let sub_path = td.path().join("e2e.sub");
    let ld_path = td.path().join("e2e.ld");
    let manifest_path = td.path().join("e2e.manifest.json");

    fs::write(
        &sub_path,
        "-cpu=u2b6\n-entry=_start\n-start=RESET/00000000,.text/00004000\n-space=FF=00000000-000000FB\n-crc=000000FC=00000000-000000FB/32-MPEG-2:little\n-form=stype\n-s9\n",
    )
    .unwrap();

    let py = Command::new("python3")
        .args([
            script.to_str().unwrap(),
            sub_path.to_str().unwrap(),
            "--output",
            ld_path.to_str().unwrap(),
            "--manifest",
            manifest_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        py.status.success(),
        "rlink-to-ld.py failed: {}",
        String::from_utf8_lossy(&py.stderr)
    );

    let code = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &code));
    let elf_path = td.path().join("e2e.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let img_out = Command::new(BIN)
        .arg(&elf_path)
        .args(["--manifest", manifest_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        img_out.status.success(),
        "rustauto-image failed: {}",
        String::from_utf8_lossy(&img_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&img_out.stdout);
    assert!(stdout.contains("\"profile\":\"mpeg2\""), "{stdout}");
    assert!(stdout.contains("\"endianness\":\"little\""), "{stdout}");
    assert!(stdout.contains("\"target\":\"0x000000fc\""), "{stdout}");
    let srec = fs::read_to_string(elf_path.with_extension("srec")).unwrap();
    assert!(srec.ends_with("S9030000FC\n"), "{srec}");
}

#[test]
fn cli_end_to_end_rlink_to_ld_multi_crc_manifest_handoff() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/rlink-to-ld.py");
    let td = PrivateTempDir::new("rustauto-image-e2e-multi-crc").unwrap();
    let sub_path = td.path().join("multi_crc.sub");
    let ld_path = td.path().join("multi_crc.ld");
    let manifest_path = td.path().join("multi_crc.manifest.json");

    fs::write(
        &sub_path,
        concat!(
            "-cpu=u2b6\n",
            "-entry=_start\n",
            "-start=RESET/00000000,.text/00004000\n",
            "-space=FF=00000000-000001FF\n",
            "-crc=000000FC=00000000-000000FB/32-MPEG-2:little\n",
            "-crc=000001FC=00000100-000001FB/ieee:big\n",
            "-form=binary\n",
        ),
    )
    .unwrap();

    let py = Command::new("python3")
        .args([
            script.to_str().unwrap(),
            sub_path.to_str().unwrap(),
            "--output",
            ld_path.to_str().unwrap(),
            "--manifest",
            manifest_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        py.status.success(),
        "rlink-to-ld.py failed: {}",
        String::from_utf8_lossy(&py.stderr)
    );

    let manifest_json = fs::read_to_string(&manifest_path).unwrap();
    assert!(
        manifest_json.contains("\"schema_version\": 1"),
        "{manifest_json}"
    );
    assert!(manifest_json.contains("\"crc\": null"), "{manifest_json}");
    assert!(manifest_json.contains("\"crcs\": ["), "{manifest_json}");

    let bank0 = [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
    let bank1 = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &bank0))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0100, &bank1));
    let elf_path = td.path().join("multi_crc.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let img_out = Command::new(BIN)
        .arg(&elf_path)
        .args(["--manifest", manifest_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        img_out.status.success(),
        "rustauto-image failed: {}",
        String::from_utf8_lossy(&img_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&img_out.stdout);
    assert!(stdout.contains("\"target\":\"0x000000fc\""), "{stdout}");
    assert!(stdout.contains("\"target\":\"0x000001fc\""), "{stdout}");
    assert!(stdout.contains("\"profile\":\"mpeg2\""), "{stdout}");
    assert!(stdout.contains("\"profile\":\"ieee\""), "{stdout}");
}

#[test]
fn cli_end_to_end_transforms_hash_and_external_signer_stdin_and_file() {
    use rustauto_image::{format_digest_hex, sha256};

    let td = PrivateTempDir::new("rustauto-image-secure-boot").unwrap();

    // Build an ELF with unaligned code at 0x8000_0010 and loadable slots for patch/hash/sign.
    let code: Vec<u8> = (0x10u8..0x30).collect();
    let hdr_slot = [0xFFu8; 4];
    let trailer_slot = [0xFFu8; 96];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0010)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &hdr_slot))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0010, &code))
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_00A0, &trailer_slot));
    let hdr_idx = b.add_text_section(".fw_hdr", 0x8000_0000, SHF_ALLOC, &hdr_slot);
    b.add_text_section(".text", 0x8000_0010, SHF_ALLOC | SHF_EXECINSTR, &code);
    let trailer_idx = b.add_text_section(".fw_trailer", 0x8000_00A0, SHF_ALLOC, &trailer_slot);
    b.add_symbol(SymbolSpec {
        name: "__fw_version".to_string(),
        st_value: 0x8000_0000,
        st_size: 4,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: hdr_idx,
    });
    b.add_symbol(SymbolSpec {
        name: "__fw_sha256".to_string(),
        st_value: 0x8000_00A0,
        st_size: 32,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: trailer_idx,
    });
    b.add_symbol(SymbolSpec {
        name: "__fw_sig".to_string(),
        st_value: 0x8000_00C0,
        st_size: 64,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: trailer_idx,
    });
    let elf_path = td.path().join("app.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let hdr_file = td.path().join("hdr.bin");
    fs::write(&hdr_file, [0xCA, 0xFE, 0xBA, 0xBE]).unwrap();

    // Deterministic mock signer in Python supporting both stdin and file handoff.
    let signer_script = td.path().join("mock_signer.py");
    fs::write(
        &signer_script,
        r#"import hashlib, os, sys
mode = sys.argv[1]
if mode == "stdin":
    data = sys.stdin.buffer.read()
    sig = hashlib.sha256(b"KEY:" + data).digest() + hashlib.sha256(b"KEY2:" + data).digest()
    sys.stdout.buffer.write(sig)
elif mode == "file":
    in_path = os.environ["RUSTAUTO_SIGN_INPUT"]
    out_path = os.environ["RUSTAUTO_SIGN_OUTPUT"]
    data = open(in_path, "rb").read()
    sig = hashlib.sha256(b"KEY:" + data).digest() + hashlib.sha256(b"KEY2:" + data).digest()
    open(out_path, "wb").write(sig)
elif mode == "badlen":
    sys.stdout.buffer.write(b"\x00" * 16)
elif mode == "fail":
    sys.stderr.write("HSM slot locked\n")
    sys.exit(7)
"#,
    )
    .unwrap();

    let bin_stdin = td.path().join("out_stdin.bin");
    let hash_sidecar = td.path().join("fw.sha256");

    let out_stdin = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--align",
            "0x100",
            "--fill-byte",
            "0xFF",
            "--patch",
            "symbol=__fw_version,bytes=01020304",
            "--patch",
            &format!("addr=0xA0000004,file={}", hdr_file.display()),
            "--crc",
            "profile=ieee,range=0xA0000000..0xA000009C,addr=0xA000009C,endian=little",
            "--hash",
            &format!(
                "algo=sha256,range=0xA0000000..0xA00000A0,symbol=__fw_sha256,out={}",
                hash_sidecar.display()
            ),
            "--sign",
            &format!(
                "range=0xA0000000..0xA00000C0,symbol=__fw_sig,cmd=python3,arg={},arg=stdin,sig-len=64,input=digest,handoff=stdin",
                signer_script.display()
            ),
            "--bin",
            &bin_stdin.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out_stdin.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_stdin.stderr)
    );

    let stdout = String::from_utf8_lossy(&out_stdin.stdout);
    assert!(
        stdout.contains("\"remaps\":[{\"kind\":\"offset\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"align\":{\"alignment\":256"), "{stdout}");
    assert!(stdout.contains("\"patches\":[{"), "{stdout}");
    assert!(
        stdout.contains("\"hashes\":[{\"algo\":\"sha256\""),
        "{stdout}"
    );
    assert!(
        stdout.contains("\"signatures\":[{\"cmd\":\"python3\""),
        "{stdout}"
    );

    let bin_bytes = fs::read(&bin_stdin).unwrap();
    assert_eq!(bin_bytes.len(), 256);
    // Patched header bytes
    assert_eq!(&bin_bytes[0x00..0x04], &[0x01, 0x02, 0x03, 0x04]);
    assert_eq!(&bin_bytes[0x04..0x08], &[0xCA, 0xFE, 0xBA, 0xBE]);
    // Aligned gap filled with 0xFF before code at 0x10
    assert!(bin_bytes[0x08..0x10].iter().all(|&b| b == 0xFF));
    assert_eq!(&bin_bytes[0x10..0x30], &code[..]);

    // Verify CRC-32 at 0x9C covers patched bytes
    let expected_crc = ieee802_3_crc32(&bin_bytes[0x00..0x9C]);
    assert_eq!(&bin_bytes[0x9C..0xA0], &expected_crc.to_le_bytes());

    // Verify SHA-256 at 0xA0..0xC0 and sidecar file cover 0x00..0xA0 (including CRC)
    let expected_hash = sha256(&bin_bytes[0x00..0xA0]);
    assert_eq!(&bin_bytes[0xA0..0xC0], &expected_hash);
    assert_eq!(fs::read(&hash_sidecar).unwrap(), expected_hash);
    assert!(
        stdout.contains(&format_digest_hex(&expected_hash)),
        "{stdout}"
    );

    // Verify signature at 0xC0..0x100 matches mock signer over SHA-256(0x00..0xC0)
    let sign_digest = sha256(&bin_bytes[0x00..0xC0]);
    let mut k1 = b"KEY:".to_vec();
    k1.extend_from_slice(&sign_digest);
    let mut k2 = b"KEY2:".to_vec();
    k2.extend_from_slice(&sign_digest);
    let mut expected_sig = sha256(&k1).to_vec();
    expected_sig.extend_from_slice(&sha256(&k2));
    assert_eq!(&bin_bytes[0xC0..0x100], &expected_sig[..]);

    // Run equivalent pipeline via JSON manifest with file handoff and verify byte-identical output!
    let bin_manifest = td.path().join("out_manifest.bin");
    let manifest_path = td.path().join("secure.json");
    let manifest_json = format!(
        r#"{{
  "schema_version": 1,
  "image": {{
    "format": "bin",
    "fill_byte": "0xFF",
    "remaps": ["+0x20000000"],
    "align": 256,
    "patches": [
      {{"symbol": "__fw_version", "bytes": "01020304"}},
      {{"addr": "0xA0000004", "file": "hdr.bin"}}
    ],
    "crcs": [
      {{"profile": "ieee", "range": "0xA0000000..0xA000009C", "addr": "0xA000009C", "endian": "little"}}
    ],
    "hashes": [
      {{"algo": "sha256", "range": "0xA0000000..0xA00000A0", "symbol": "__fw_sha256"}}
    ],
    "signatures": [
      {{
        "range": "0xA0000000..0xA00000C0",
        "symbol": "__fw_sig",
        "cmd": "python3",
        "args": ["{signer}", "file"],
        "sig_len": 64,
        "input": "digest",
        "handoff": "file"
      }}
    ]
  }}
}}"#,
        signer = signer_script.display().to_string().replace('\\', "\\\\")
    );
    fs::write(&manifest_path, manifest_json).unwrap();

    // Without --allow-manifest-signers, manifest image.signatures must be refused.
    let out_manifest_denied = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--manifest",
            &manifest_path.display().to_string(),
            "--bin",
            &bin_manifest.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(out_manifest_denied.status.code(), Some(1));
    let denied_err = String::from_utf8_lossy(&out_manifest_denied.stderr);
    assert!(
        denied_err.contains("--allow-manifest-signers"),
        "{denied_err}"
    );
    assert!(!bin_manifest.exists());

    // With explicit --allow-manifest-signers opt-in, manifest signer runs and matches CLI output.
    let out_manifest = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--manifest",
            &manifest_path.display().to_string(),
            "--allow-manifest-signers",
            "--bin",
            &bin_manifest.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        out_manifest.status.success(),
        "manifest stderr: {}",
        String::from_utf8_lossy(&out_manifest.stderr)
    );
    assert_eq!(fs::read(&bin_manifest).unwrap(), bin_bytes);

    // Verify signer error diagnostics: bad signature length and non-zero exit code.
    let badlen = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--sign",
            &format!(
                "range=0xA0000000..0xA00000C0,symbol=__fw_sig,cmd=python3,arg={},arg=badlen,sig-len=64",
                signer_script.display()
            ),
            "--bin",
            &td.path().join("badlen.bin").display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(badlen.status.code(), Some(1));
    let badlen_err = String::from_utf8_lossy(&badlen.stderr);
    assert!(
        badlen_err.contains("returned 16 signature bytes, expected 64 bytes"),
        "{badlen_err}"
    );

    let failed = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--sign",
            &format!(
                "range=0xA0000000..0xA00000C0,symbol=__fw_sig,cmd=python3,arg={},arg=fail,sig-len=64",
                signer_script.display()
            ),
            "--bin",
            &td.path().join("fail.bin").display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(failed.status.code(), Some(1));
    let failed_err = String::from_utf8_lossy(&failed.stderr);
    assert!(
        failed_err.contains("exit status 7") && failed_err.contains("HSM slot locked"),
        "{failed_err}"
    );

    // Verify --help advertises all new flags.
    let help = Command::new(BIN).arg("--help").output().unwrap();
    let help_text = String::from_utf8_lossy(&help.stdout);
    for flag in [
        "--remap",
        "--align",
        "--patch",
        "--hash",
        "--sign",
        "--allow-manifest-signers",
    ] {
        assert!(help_text.contains(flag), "missing {flag} in --help");
    }
}

#[test]
fn cli_remapped_symbol_targets_validate_window_overlaps_and_chained_boundaries() {
    use rustauto_image::sha256;

    let td = PrivateTempDir::new("rustauto-image-remap-cli").unwrap();
    let code = vec![0x33u8; 0x100];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    for (name, addr, size) in [
        ("__fw_version", 0x8000_0010u32, 4u32),
        ("__app_crc32", 0x8000_007C, 4),
        ("__app_sha256", 0x8000_0080, 32),
        ("__app_sig", 0x8000_00A0, 64),
        ("__straddle", 0x8000_007E, 4),
    ] {
        b.add_symbol(SymbolSpec {
            name: name.to_string(),
            st_value: addr,
            st_size: size,
            st_info: (STB_GLOBAL << 4) | 1,
            st_other: 0,
            st_shndx: idx,
        });
    }
    let elf_path = td.path().join("app.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let signer_script = td.path().join("sign.py");
    fs::write(
        &signer_script,
        "import sys\n_ = sys.stdin.buffer.read()\nsys.stdout.buffer.write(bytes([0xA5]) * 64)\n",
    )
    .unwrap();

    // 1. Flagship workflow with --remap +0x20000000 and --range 0xA0000000..0xA0000100 exits 0.
    let hex_out = td.path().join("release.hex");
    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--range",
            "0xA0000000..0xA0000100",
            "--patch",
            "symbol=__fw_version,bytes=01020304",
            "--crc",
            "profile=ieee,range=0xA0000000..0xA000007C,symbol=__app_crc32,endian=little",
            "--hash",
            "algo=sha256,range=0xA0000000..0xA0000080,symbol=__app_sha256",
            "--sign",
            &format!(
                "range=0xA0000000..0xA00000A0,symbol=__app_sig,cmd=python3,arg={},sig-len=64,input=digest,handoff=stdin",
                signer_script.display()
            ),
            "--hex",
            &hex_out.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"regions\":1"), "{stdout}");
    assert!(stdout.contains("\"target\":\"0xa0000010\""), "{stdout}");
    assert!(stdout.contains("\"target\":\"0xa000007c\""), "{stdout}");
    assert!(stdout.contains("\"target\":\"0xa0000080\""), "{stdout}");
    assert!(stdout.contains("\"target\":\"0xa00000a0\""), "{stdout}");

    let dec = decode_ihex(&fs::read_to_string(&hex_out).unwrap()).unwrap();
    assert_eq!(dec.regions.len(), 1);
    assert_eq!(dec.regions[0].start, 0xA000_0000);
    assert_eq!(&dec.regions[0].data[0x10..0x14], &[0x01, 0x02, 0x03, 0x04]);
    let expected_crc = ieee802_3_crc32(&dec.regions[0].data[0x00..0x7C]);
    assert_eq!(
        &dec.regions[0].data[0x7C..0x80],
        &expected_crc.to_le_bytes()
    );
    let expected_hash = sha256(&dec.regions[0].data[0x00..0x80]);
    assert_eq!(&dec.regions[0].data[0x80..0xA0], &expected_hash);
    assert_eq!(&dec.regions[0].data[0xA0..0xE0], &[0xA5u8; 64]);

    // 2. Self-overlapping CRC over remapped __app_crc32 exits 1 with symbol + remapped address.
    let overlap_out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--crc",
            "profile=ieee,range=0xA0000000..0xA0000100,symbol=__app_crc32,endian=little",
            "--hex",
            &td.path().join("overlap.hex").display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(overlap_out.status.code(), Some(1));
    let overlap_err = String::from_utf8_lossy(&overlap_out.stderr);
    assert!(
        overlap_err.contains("__app_crc32")
            && overlap_err.contains("0xa000007c..0xa0000080")
            && overlap_err.contains("overlaps CRC input range"),
        "{overlap_err}"
    );

    // 3. Chained Offset + Range boundary straddling exits 1.
    let straddle_out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--remap",
            "+0x20000000",
            "--remap",
            "0xA0000080..0xA0000100->0xA0020080",
            "--patch",
            "symbol=__straddle,bytes=01020304",
            "--hex",
            &td.path().join("straddle.hex").display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(straddle_out.status.code(), Some(1));
    let straddle_err = String::from_utf8_lossy(&straddle_out.stderr);
    assert!(
        straddle_err.contains("__straddle") && straddle_err.contains("straddles remap range"),
        "{straddle_err}"
    );
}

#[test]
fn cli_diff_compares_across_formats_with_ignore_range_fill_byte_and_json() {
    let code: Vec<u8> = (0u8..64).collect();
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-cli-diff").unwrap();
    let elf_path = td.path().join("app.elf");
    fs::write(&elf_path, &elf).unwrap();

    let hex16 = td.path().join("img_w16.hex");
    let srec32 = td.path().join("img_w32.srec");

    // Generate HEX (width 16) and SREC (width 32) from the same ELF.
    let gen_hex = Command::new(BIN)
        .arg(&elf_path)
        .args(["--hex", &hex16.display().to_string(), "--width", "16"])
        .output()
        .unwrap();
    assert!(gen_hex.status.success());

    let gen_srec = Command::new(BIN)
        .arg(&elf_path)
        .args(["--srec", &srec32.display().to_string(), "--width", "32"])
        .output()
        .unwrap();
    assert!(gen_srec.status.success());

    // 1. Equivalent images in different formats report zero differences and exit 0.
    let eq_out = Command::new(BIN)
        .args([
            "diff",
            &hex16.display().to_string(),
            &srec32.display().to_string(),
            "--compare-entry",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(eq_out.status.code(), Some(0));
    let eq_stdout = String::from_utf8_lossy(&eq_out.stdout);
    assert!(eq_stdout.contains("\"subcommand\":\"diff\""), "{eq_stdout}");
    assert!(eq_stdout.contains("\"equal\":true"), "{eq_stdout}");
    assert!(eq_stdout.contains("\"equal_bytes\":64"), "{eq_stdout}");
    assert!(eq_stdout.contains("\"spans\":[]"), "{eq_stdout}");

    // 2. Patch a calibration span in a second HEX image -> diff reports exact hex spans and exits 1.
    let hex_mod = td.path().join("img_mod.hex");
    let gen_mod = Command::new(BIN)
        .args([
            "--input",
            &hex16.display().to_string(),
            "--patch",
            "addr=0x80000010,bytes=AABBCCDD",
            "--hex",
            &hex_mod.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(gen_mod.status.success());

    let diff_out = Command::new(BIN)
        .args([
            "diff",
            &hex16.display().to_string(),
            &hex_mod.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(diff_out.status.code(), Some(1));
    let diff_stdout = String::from_utf8_lossy(&diff_out.stdout);
    assert!(diff_stdout.contains("\"equal\":false"), "{diff_stdout}");
    assert!(
        diff_stdout.contains("\"range\":\"0x80000010..0x80000014\""),
        "{diff_stdout}"
    );
    assert!(
        diff_stdout.contains("\"modified_bytes\":4"),
        "{diff_stdout}"
    );

    // 3. Ignoring the calibration range makes diff pass with exit 0.
    let ign_out = Command::new(BIN)
        .args([
            "diff",
            &hex16.display().to_string(),
            &hex_mod.display().to_string(),
            "--ignore-range",
            "0x80000010..0x80000014",
        ])
        .output()
        .unwrap();
    assert_eq!(ign_out.status.code(), Some(0));
    let ign_stdout = String::from_utf8_lossy(&ign_out.stdout);
    assert!(ign_stdout.contains("diff: MATCH"), "{ign_stdout}");

    // 4. Gap-filled image vs unfilled image matches with --fill-byte 0xFF.
    let hex_filled = td.path().join("img_filled.hex");
    let gen_filled = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--gap-fill",
            "0x80000000..0x80000080",
            "--fill-byte",
            "0xFF",
            "--hex",
            &hex_filled.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(gen_filled.status.success());

    let fill_diff = Command::new(BIN)
        .args([
            "diff",
            &hex16.display().to_string(),
            &hex_filled.display().to_string(),
            "--fill-byte",
            "0xFF",
        ])
        .output()
        .unwrap();
    assert_eq!(fill_diff.status.code(), Some(0));
}

#[test]
fn cli_verify_validates_manifest_crc_sha256_and_external_signatures() {
    let mut code: Vec<u8> = (0u8..64).collect();
    code.resize(0xC0, 0xFF);
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    b.add_symbol(SymbolSpec {
        name: "__app_crc32".to_string(),
        st_value: 0x8000_007C,
        st_size: 4,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: text_idx,
    });
    b.add_symbol(SymbolSpec {
        name: "__app_sha256".to_string(),
        st_value: 0x8000_0080,
        st_size: 32,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: text_idx,
    });
    b.add_symbol(SymbolSpec {
        name: "__app_sig".to_string(),
        st_value: 0x8000_00A0,
        st_size: 32,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: text_idx,
    });
    let elf = b.build();

    let td = PrivateTempDir::new("rustauto-image-cli-verify").unwrap();
    let elf_path = td.path().join("app.elf");
    let hex_out = td.path().join("release.hex");
    let signer_script = td.path().join("sign_echo.py");
    let verifier_script = td.path().join("verify_echo.py");
    let manifest_path = td.path().join("build.json");

    fs::write(&elf_path, &elf).unwrap();
    // Synthetic signer: echoes the 32-byte SHA-256 digest as the 32-byte signature.
    fs::write(
        &signer_script,
        r#"import sys
sys.stdout.buffer.write(sys.stdin.buffer.read())
"#,
    )
    .unwrap();
    // Synthetic verifier: compares payload from stdin against RUSTAUTO_VERIFY_SIG file.
    fs::write(
        &verifier_script,
        r#"import os, sys
payload = sys.stdin.buffer.read()
sig = open(os.environ['RUSTAUTO_VERIFY_SIG'], 'rb').read()
if payload != sig:
    sys.stderr.write('signature invalid\n')
    sys.exit(1)
sys.exit(0)
"#,
    )
    .unwrap();

    let manifest_json = format!(
        r#"{{
  "schema_version": 1,
  "image": {{
    "format": "hex",
    "fill_byte": "0xFF",
    "gap_fills": ["0x80000000..0x8000007C"],
    "crcs": [
      {{
        "profile": "ieee",
        "range": "0x80000000..0x8000007C",
        "symbol": "__app_crc32",
        "endian": "little"
      }},
      {{
        "profile": "crc16-ccitt",
        "range": "0x80000000..0x8000007C",
        "addr": "0x800000C0",
        "endian": "big"
      }}
    ],
    "hashes": [
      {{
        "algo": "sha256",
        "range": "0x80000000..0x80000080",
        "symbol": "__app_sha256",
        "out": "release.sha256"
      }}
    ],
    "signatures": [
      {{
        "range": "0x80000000..0x800000A0",
        "symbol": "__app_sig",
        "cmd": "python3",
        "args": ["{}"],
        "verify_cmd": "python3",
        "verify_args": ["{}"],
        "sig_len": 32,
        "input": "digest",
        "handoff": "stdin"
      }}
    ]
  }}
}}"#,
        signer_script.display(),
        verifier_script.display(),
    );
    fs::write(&manifest_path, &manifest_json).unwrap();

    // Build the signed image using the manifest (cwd = td.path() so relative hashes[0].out lands beside build.json).
    let build_out = Command::new(BIN)
        .current_dir(td.path())
        .arg(&elf_path)
        .args([
            "--manifest",
            &manifest_path.display().to_string(),
            "--allow-manifest-signers",
            "--hex",
            &hex_out.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "build stderr: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );

    // 0. Without --allow-manifest-verifiers, manifest verify_cmd must fail closed.
    let denied_out = Command::new(BIN)
        .args([
            "verify",
            &hex_out.display().to_string(),
            "--manifest",
            &manifest_path.display().to_string(),
            "--elf",
            &elf_path.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(denied_out.status.code(), Some(1));
    let denied_stderr = String::from_utf8_lossy(&denied_out.stderr);
    assert!(
        denied_stderr.contains("--allow-manifest-verifiers"),
        "{denied_stderr}"
    );

    // 1. Verify unmodified image with the same manifest + ELF symbols + --allow-manifest-verifiers -> exit 0.
    let ok_out = Command::new(BIN)
        .args([
            "verify",
            &hex_out.display().to_string(),
            "--manifest",
            &manifest_path.display().to_string(),
            "--allow-manifest-verifiers",
            "--elf",
            &elf_path.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_out.status.code(),
        Some(0),
        "verify stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&ok_out.stderr),
        String::from_utf8_lossy(&ok_out.stdout)
    );
    let ok_stdout = String::from_utf8_lossy(&ok_out.stdout);
    assert!(
        ok_stdout.contains("\"subcommand\":\"verify\""),
        "{ok_stdout}"
    );
    assert!(ok_stdout.contains("\"passed\":true"), "{ok_stdout}");
    assert!(ok_stdout.contains("\"total_checks\":4"), "{ok_stdout}");
    assert!(ok_stdout.contains("\"failed_checks\":0"), "{ok_stdout}");

    // 2. Flip a single byte in the covered range -> CRC, SHA-256, and signature fail with exit 1.
    let corrupted_hex = td.path().join("corrupted.hex");
    let corrupt_out = Command::new(BIN)
        .args([
            "--input",
            &hex_out.display().to_string(),
            "--patch",
            "addr=0x80000004,bytes=FF",
            "--hex",
            &corrupted_hex.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(corrupt_out.status.success());

    let fail_out = Command::new(BIN)
        .args([
            "verify",
            &corrupted_hex.display().to_string(),
            "--manifest",
            &manifest_path.display().to_string(),
            "--allow-manifest-verifiers",
            "--elf",
            &elf_path.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    let fail_stdout = String::from_utf8_lossy(&fail_out.stdout);
    assert!(fail_stdout.contains("[FAIL] crc ieee"), "{fail_stdout}");
    assert!(fail_stdout.contains("expected "), "{fail_stdout}");
    assert!(fail_stdout.contains("actual "), "{fail_stdout}");
    assert!(fail_stdout.contains("[FAIL] hash sha256"), "{fail_stdout}");
    assert!(fail_stdout.contains("[FAIL] sign"), "{fail_stdout}");
    assert!(
        fail_stdout.contains("verify: FAIL (4/4 checks failed)"),
        "{fail_stdout}"
    );

    // 3. Explicit --verify-sign CLI flag works standalone without --manifest.
    let sign_spec = format!(
        "range=0x80000000..0x800000A0,symbol=__app_sig,cmd=python3,arg={},sig-len=32,input=digest,handoff=stdin",
        verifier_script.display()
    );
    let standalone_ok = Command::new(BIN)
        .args([
            "verify",
            &hex_out.display().to_string(),
            "--elf",
            &elf_path.display().to_string(),
            "--verify-sign",
            &sign_spec,
        ])
        .output()
        .unwrap();
    assert_eq!(standalone_ok.status.code(), Some(0));

    let standalone_fail = Command::new(BIN)
        .args([
            "verify",
            &corrupted_hex.display().to_string(),
            "--elf",
            &elf_path.display().to_string(),
            "--verify-sign",
            &sign_spec,
        ])
        .output()
        .unwrap();
    assert_eq!(standalone_fail.status.code(), Some(1));
}

#[test]
fn cli_verify_manifest_relative_hash_out_and_fail_closed_signature() {
    let td = PrivateTempDir::new("rustauto-image-cli-verify-manifest-edge").unwrap();
    let manifest_dir = td.path().join("manifest_dir");
    let digests_dir = manifest_dir.join("digests");
    let other_cwd = td.path().join("other_cwd");
    fs::create_dir_all(&digests_dir).unwrap();
    fs::create_dir_all(&other_cwd).unwrap();

    let payload: Vec<u8> = (0u8..64).collect();
    let bin_path = td.path().join("fw.bin");
    fs::write(&bin_path, &payload).unwrap();
    let hex_out = td.path().join("fw.hex");
    let sidecar_path = digests_dir.join("fw.sha256");

    // Build image + sidecar digest.
    let build_out = Command::new(BIN)
        .args([
            "--input",
            &format!("{}@0x80000000", bin_path.display()),
            "--crc",
            "profile=ieee,range=0x80000000..0x80000040,addr=0x80000040,endian=little",
            "--hash",
            &format!(
                "algo=sha256,range=0x80000000..0x80000040,out={}",
                sidecar_path.display()
            ),
            "--hex",
            &hex_out.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        build_out.status.success(),
        "build stderr: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );

    // 1. Relative hashes[*].out resolves against the manifest directory even from a different CWD.
    let rel_manifest = manifest_dir.join("verify_rel.json");
    fs::write(
        &rel_manifest,
        r#"{
  "schema_version": 1,
  "image": {
    "hashes": [
      {
        "algo": "sha256",
        "range": "0x80000000..0x80000040",
        "out": "digests/fw.sha256"
      }
    ]
  }
}"#,
    )
    .unwrap();
    let rel_out = Command::new(BIN)
        .current_dir(&other_cwd)
        .args([
            "verify",
            &hex_out.display().to_string(),
            "--manifest",
            &rel_manifest.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        rel_out.status.code(),
        Some(0),
        "stderr: {}\nstdout: {}",
        String::from_utf8_lossy(&rel_out.stderr),
        String::from_utf8_lossy(&rel_out.stdout)
    );

    // 2. Manifest declaring a signature without verify_cmd fails closed even if CRCs pass.
    let missing_vcmd_manifest = manifest_dir.join("missing_verify_cmd.json");
    fs::write(
        &missing_vcmd_manifest,
        r#"{
  "schema_version": 1,
  "image": {
    "crcs": [
      {
        "profile": "ieee",
        "range": "0x80000000..0x80000040",
        "addr": "0x80000040",
        "endian": "little"
      }
    ],
    "signatures": [
      {
        "range": "0x80000000..0x80000040",
        "addr": "0x80000060",
        "cmd": "signer",
        "sig_len": 32
      }
    ]
  }
}"#,
    )
    .unwrap();
    let fail_closed = Command::new(BIN)
        .args([
            "verify",
            &hex_out.display().to_string(),
            "--manifest",
            &missing_vcmd_manifest.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(fail_closed.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&fail_closed.stderr);
    assert!(stderr.contains("verify_cmd"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn cli_manifest_confines_paths_to_manifest_root_and_rejects_escapes() {
    use std::os::unix::fs::symlink;

    let td = PrivateTempDir::new("rustauto-image-manifest-escape").unwrap();
    let outside = td.path().join("outside");
    let mdir = td.path().join("manifest_dir");
    let other_cwd = td.path().join("other_cwd");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&mdir).unwrap();
    fs::create_dir_all(&other_cwd).unwrap();

    let firmware_bin = td.path().join("firmware.bin");
    fs::write(&firmware_bin, [0xAAu8; 64]).unwrap();

    let canary_secret = outside.join("canary_secret.txt");
    fs::write(&canary_secret, b"CANARY_SECRET_MUST_NOT_BE_READ!").unwrap();
    let canary_target = outside.join("canary_target.txt");
    fs::write(&canary_target, b"ORIGINAL_CANARY_TARGET").unwrap();

    // 1. Local proof check: traversal patch + absolute hash output must fail and leave files untouched.
    let malicious_manifest = mdir.join("malicious_manifest.json");
    let malicious_json = format!(
        r#"{{
  "schema_version": 1,
  "image": {{
    "format": "bin",
    "patches": [{{ "addr": "0x80000020", "file": "../outside/canary_secret.txt" }}],
    "hashes": [{{ "algo": "sha256", "range": "0x80000000..0x80000010", "out": "{}" }}]
  }}
}}"#,
        canary_target.display()
    );
    fs::write(&malicious_manifest, malicious_json).unwrap();

    let out_bin = td.path().join("out").join("firmware.bin");
    let out = Command::new(BIN)
        .current_dir(&other_cwd)
        .args([
            "--input",
            &format!("{}@0x80000000", firmware_bin.display()),
            "--manifest",
            &malicious_manifest.display().to_string(),
            "--bin",
            &out_bin.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "malicious manifest unexpectedly succeeded: stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        !out_bin.exists(),
        "malicious manifest must not write output"
    );
    assert_eq!(
        fs::read(&canary_target).unwrap(),
        b"ORIGINAL_CANARY_TARGET",
        "outside target file must not be modified"
    );

    // 2. Symlink escape in patch file and hash output must be rejected.
    symlink(&canary_secret, mdir.join("sym_patch.bin")).unwrap();
    symlink(&canary_target, mdir.join("sym_hash.out")).unwrap();

    let sym_patch_manifest = mdir.join("sym_patch.json");
    fs::write(
        &sym_patch_manifest,
        r#"{"schema_version":1,"image":{"format":"bin","patches":[{"addr":"0x80000020","file":"sym_patch.bin"}]}}"#,
    )
    .unwrap();
    let sym_patch_out = Command::new(BIN)
        .current_dir(&other_cwd)
        .args([
            "--input",
            &format!("{}@0x80000000", firmware_bin.display()),
            "--manifest",
            &sym_patch_manifest.display().to_string(),
            "--bin",
            &out_bin.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(!sym_patch_out.status.success());
    assert!(
        String::from_utf8_lossy(&sym_patch_out.stderr).contains("symbolic link"),
        "{}",
        String::from_utf8_lossy(&sym_patch_out.stderr)
    );
    assert!(!out_bin.exists());

    let sym_hash_manifest = mdir.join("sym_hash.json");
    fs::write(
        &sym_hash_manifest,
        r#"{"schema_version":1,"image":{"format":"bin","hashes":[{"algo":"sha256","range":"0x80000000..0x80000010","out":"sym_hash.out"}]}}"#,
    )
    .unwrap();
    let sym_hash_out = Command::new(BIN)
        .current_dir(&other_cwd)
        .args([
            "--input",
            &format!("{}@0x80000000", firmware_bin.display()),
            "--manifest",
            &sym_hash_manifest.display().to_string(),
            "--bin",
            &out_bin.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(!sym_hash_out.status.success());
    assert!(
        String::from_utf8_lossy(&sym_hash_out.stderr).contains("symbolic link"),
        "{}",
        String::from_utf8_lossy(&sym_hash_out.stderr)
    );
    assert_eq!(fs::read(&canary_target).unwrap(), b"ORIGINAL_CANARY_TARGET");

    // 3. Valid manifest-relative paths succeed even when invoked from a different CWD.
    fs::write(mdir.join("hdr.bin"), [0x12, 0x34, 0x56, 0x78]).unwrap();
    let good_manifest = mdir.join("good.json");
    fs::write(
        &good_manifest,
        r#"{
  "schema_version": 1,
  "image": {
    "format": "bin",
    "patches": [{ "addr": "0x80000020", "file": "hdr.bin" }],
    "hashes": [{ "algo": "sha256", "range": "0x80000000..0x80000010", "out": "sub/fw.sha256" }]
  }
}"#,
    )
    .unwrap();
    let good_out = Command::new(BIN)
        .current_dir(&other_cwd)
        .args([
            "--input",
            &format!("{}@0x80000000", firmware_bin.display()),
            "--manifest",
            &good_manifest.display().to_string(),
            "--bin",
            &out_bin.display().to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        good_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&good_out.stderr)
    );
    let written_bin = fs::read(&out_bin).unwrap();
    assert_eq!(&written_bin[0x20..0x24], &[0x12, 0x34, 0x56, 0x78]);
    assert!(mdir.join("sub/fw.sha256").is_file());
    assert!(!other_cwd.join("sub/fw.sha256").exists());
}

fn build_a2l_dwarf_elf() -> Vec<u8> {
    use rustauto_elf::test_support::SectionSpec;

    fn push_uleb(buf: &mut Vec<u8>, mut val: u64) {
        loop {
            let mut b = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                b |= 0x80;
            }
            buf.push(b);
            if val == 0 {
                break;
            }
        }
    }

    fn push_abbrev(
        buf: &mut Vec<u8>,
        code: u64,
        tag: u64,
        has_children: bool,
        attrs: &[(u64, u64)],
    ) {
        push_uleb(buf, code);
        push_uleb(buf, tag);
        buf.push(u8::from(has_children));
        for &(name, form) in attrs {
            push_uleb(buf, name);
            push_uleb(buf, form);
        }
        buf.push(0);
        buf.push(0);
    }

    fn push_str(strtab: &mut Vec<u8>, s: &str) -> u32 {
        let off = strtab.len() as u32;
        strtab.extend_from_slice(s.as_bytes());
        strtab.push(0);
        off
    }

    fn push_expr_addr(buf: &mut Vec<u8>, addr: u32) {
        buf.push(5);
        buf.push(0x03);
        buf.extend_from_slice(&addr.to_le_bytes());
    }

    let mut abbrev = Vec::new();
    push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
    push_abbrev(
        &mut abbrev,
        2,
        0x24,
        false,
        &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
    );
    push_abbrev(
        &mut abbrev,
        3,
        0x34,
        false,
        &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
    );
    abbrev.push(0);

    let mut strtab = vec![0u8];
    let mut cu = Vec::new();
    let hdr = 11u32;

    let s = push_str(&mut strtab, "ecu_cal.c");
    push_uleb(&mut cu, 1);
    cu.extend_from_slice(&s.to_le_bytes());

    let u16_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "uint16_t");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(2);
    cu.push(0x07); // DW_ATE_unsigned

    let f32_off = hdr + cu.len() as u32;
    let s = push_str(&mut strtab, "float");
    push_uleb(&mut cu, 2);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.push(4);
    cu.push(0x04); // DW_ATE_float

    let s = push_str(&mut strtab, "g_speed");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&u16_off.to_le_bytes());
    push_expr_addr(&mut cu, 0x7000_0420);

    let s = push_str(&mut strtab, "g_gain");
    push_uleb(&mut cu, 3);
    cu.extend_from_slice(&s.to_le_bytes());
    cu.extend_from_slice(&f32_off.to_le_bytes());
    push_expr_addr(&mut cu, 0x7000_0424);

    cu.push(0);

    let mut debug_info = Vec::new();
    let unit_len = (2 + 4 + 1 + cu.len()) as u32;
    debug_info.extend_from_slice(&unit_len.to_le_bytes());
    debug_info.extend_from_slice(&4u16.to_le_bytes());
    debug_info.extend_from_slice(&0u32.to_le_bytes());
    debug_info.push(4);
    debug_info.extend_from_slice(&cu);

    let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let data_idx = builder.add_text_section(".data", 0x7000_0400, SHF_ALLOC, &[0u8; 64]);
    builder
        .entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(
            0x8000_0000,
            &[0x11, 0x22, 0x33, 0x44],
        ))
        .add_symbol(SymbolSpec::typed(
            "g_flat_cal",
            0x7000_0430,
            4,
            0x11,
            data_idx,
        ))
        .add_section(SectionSpec::progbits(".debug_info", &debug_info))
        .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
        .add_section(SectionSpec::progbits(".debug_str", &strtab));
    builder.build()
}

#[test]
fn cli_mirrors_a2l_include_graph_shares_record_layouts_and_reports_json() {
    use rustauto_a2l::{A2lSyncOptions, sync_a2l_file_multi_elf};
    use rustauto_targets::json::{JsonValue, parse_json};

    let td = PrivateTempDir::new("rustauto-image-a2l-graph").unwrap();
    let elf_bytes = build_a2l_dwarf_elf();
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, &elf_bytes).unwrap();

    let cal_dir = td.path().join("cal");
    fs::create_dir_all(cal_dir.join("common")).unwrap();
    fs::create_dir_all(cal_dir.join("sub")).unwrap();
    fs::create_dir_all(cal_dir.join("leaf")).unwrap();

    let root_src = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /include "common/layouts.a2l"
    /include "sub/meas.a2l"
  /end MODULE
/end PROJECT
"#;
    let layouts_src = r#"/begin RECORD_LAYOUT RL_F32
  FNC_VALUES 1 FLOAT32_IEEE COLUMN_DIR DIRECT
/end RECORD_LAYOUT
"#;
    let meas_src = r#"/begin MEASUREMENT Speed ""
  ULONG NO_COMPU_METHOD 1 0 0 65535
  ECU_ADDRESS 0x00000000
  SYMBOL_LINK "g_speed" 0
/end MEASUREMENT

/begin CHARACTERISTIC Gain ""
  VALUE 0x00000000 RL_F32 0 NO_COMPU_METHOD -10 10
  SYMBOL_LINK "g_gain" 0
/end CHARACTERISTIC

/include "../leaf/flat.a2l"
"#;
    let leaf_src = r#"/begin MEASUREMENT FlatCal ""
  ULONG NO_COMPU_METHOD 1 0 0 1000
  ECU_ADDRESS 0x00000000
  SYMBOL_LINK "g_flat_cal" 0
/end MEASUREMENT
"#;

    let a2l_in = cal_dir.join("app.a2l");
    fs::write(&a2l_in, root_src).unwrap();
    fs::write(cal_dir.join("common/layouts.a2l"), layouts_src).unwrap();
    fs::write(cal_dir.join("sub/meas.a2l"), meas_src).unwrap();
    fs::write(cal_dir.join("leaf/flat.a2l"), leaf_src).unwrap();

    let dist_dir = td.path().join("dist");
    let hex_out = dist_dir.join("app.hex");
    let a2l_out = dist_dir.join("app.a2l");

    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &hex_out.display().to_string(),
            "--a2l-in",
            &a2l_in.display().to_string(),
            "--a2l-out",
            &a2l_out.display().to_string(),
            "--a2l-sync-types",
            "--a2l-strict",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Source tree must remain completely untouched.
    assert_eq!(fs::read_to_string(&a2l_in).unwrap(), root_src);
    assert_eq!(
        fs::read_to_string(cal_dir.join("common/layouts.a2l")).unwrap(),
        layouts_src
    );
    assert_eq!(
        fs::read_to_string(cal_dir.join("sub/meas.a2l")).unwrap(),
        meas_src
    );
    assert_eq!(
        fs::read_to_string(cal_dir.join("leaf/flat.a2l")).unwrap(),
        leaf_src
    );

    // Mirrored outputs must exist and have synchronized addresses and types.
    assert!(hex_out.is_file());
    assert!(a2l_out.is_file());
    let mirrored_layouts = dist_dir.join("common/layouts.a2l");
    let mirrored_meas = dist_dir.join("sub/meas.a2l");
    let mirrored_leaf = dist_dir.join("leaf/flat.a2l");
    assert_eq!(fs::read_to_string(&mirrored_layouts).unwrap(), layouts_src);
    let synced_meas = fs::read_to_string(&mirrored_meas).unwrap();
    assert!(
        synced_meas.contains("UWORD NO_COMPU_METHOD"),
        "{synced_meas}"
    );
    assert!(
        synced_meas.contains("ECU_ADDRESS 0x70000420"),
        "{synced_meas}"
    );
    assert!(
        synced_meas.contains("VALUE 0x70000424 RL_F32"),
        "{synced_meas}"
    );
    let synced_leaf = fs::read_to_string(&mirrored_leaf).unwrap();
    assert!(
        synced_leaf.contains("ECU_ADDRESS 0x70000430"),
        "{synced_leaf}"
    );

    // The mirrored output tree must itself pass rustauto-a2l check-only verification cleanly.
    let recheck = sync_a2l_file_multi_elf(
        &[elf_bytes.as_slice()],
        &a2l_out,
        &A2lSyncOptions {
            check_only: true,
            strict: true,
            validate_types: true,
            sync_types: false,
        },
    )
    .unwrap();
    assert!(
        !recheck.report.has_errors(),
        "{:?}",
        recheck.report.diagnostics
    );
    assert_eq!(recheck.files.len(), 4);
    assert_eq!(recheck.report.address_drifts, 0);
    assert_eq!(recheck.report.type_mismatches, 0);

    // JSON summary must report files_processed, files_written, and every written A2L output.
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = parse_json(&stdout).expect("valid JSON stdout");
    let JsonValue::Object(root_obj) = parsed else {
        panic!("expected JSON object: {stdout}");
    };
    let JsonValue::Object(a2l_obj) = root_obj.get("a2l").expect("a2l field") else {
        panic!("expected a2l object: {stdout}");
    };
    assert_eq!(a2l_obj.get("files_processed"), Some(&JsonValue::Number(4)));
    assert_eq!(a2l_obj.get("files_written"), Some(&JsonValue::Number(4)));
    assert_eq!(a2l_obj.get("total_blocks"), Some(&JsonValue::Number(3)));
    assert_eq!(a2l_obj.get("resolved_blocks"), Some(&JsonValue::Number(3)));
    assert_eq!(
        a2l_obj.get("updated_addresses"),
        Some(&JsonValue::Number(3))
    );
    assert_eq!(a2l_obj.get("updated_types"), Some(&JsonValue::Number(1)));

    let JsonValue::Array(outputs) = root_obj.get("outputs").expect("outputs array") else {
        panic!("expected outputs array: {stdout}");
    };
    let a2l_output_paths: Vec<String> = outputs
        .iter()
        .filter_map(|item| {
            let JsonValue::Object(o) = item else {
                return None;
            };
            if o.get("format") == Some(&JsonValue::String("a2l".to_string()))
                && let Some(JsonValue::String(p)) = o.get("path")
            {
                return Some(p.clone());
            }
            None
        })
        .collect();
    assert_eq!(a2l_output_paths.len(), 4, "{a2l_output_paths:?}");
    for expected in [&a2l_out, &mirrored_layouts, &mirrored_meas, &mirrored_leaf] {
        let s = expected.display().to_string();
        assert!(
            a2l_output_paths.contains(&s),
            "missing {s} in {a2l_output_paths:?}"
        );
    }
}

#[test]
fn cli_a2l_include_graph_errors_and_collision_guards_write_no_outputs() {
    let td = PrivateTempDir::new("rustauto-image-a2l-errs").unwrap();
    let elf_path = td.path().join("ecu.elf");
    fs::write(&elf_path, build_a2l_dwarf_elf()).unwrap();

    // 1. Missing /include target inside an included file fails with file & line and writes no outputs.
    let miss_dir = td.path().join("missing_case");
    fs::create_dir_all(miss_dir.join("sub")).unwrap();
    let miss_root = miss_dir.join("app.a2l");
    let miss_sub = miss_dir.join("sub/meas.a2l");
    fs::write(&miss_root, "/include \"sub/meas.a2l\"\n").unwrap();
    fs::write(&miss_sub, "/* line 1 */\n/include \"does_not_exist.a2l\"\n").unwrap();
    let miss_out_dir = td.path().join("miss_out");
    let miss_hex = miss_out_dir.join("app.hex");
    let miss_sha = miss_out_dir.join("app.sha256");
    let miss_a2l = miss_out_dir.join("app.a2l");
    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hash",
            &format!(
                "algo=sha256,range=0x80000000..0x80000004,out={}",
                miss_sha.display()
            ),
            "--hex",
            &miss_hex.display().to_string(),
            "--a2l-in",
            &miss_root.display().to_string(),
            "--a2l-out",
            &miss_a2l.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("meas.a2l:2") && stderr.contains("does_not_exist.a2l"),
        "stderr: {stderr}"
    );
    assert!(!miss_hex.exists());
    assert!(!miss_sha.exists());
    assert!(!miss_a2l.exists());

    // 2. Cyclic /include fails with file & line and writes no outputs.
    let cyc_dir = td.path().join("cycle_case");
    fs::create_dir_all(&cyc_dir).unwrap();
    let cyc_a = cyc_dir.join("a.a2l");
    let cyc_b = cyc_dir.join("b.a2l");
    fs::write(&cyc_a, "/include \"b.a2l\"\n").unwrap();
    fs::write(&cyc_b, "/* line 1 */\n/include \"a.a2l\"\n").unwrap();
    let cyc_hex = td.path().join("cyc_out/app.hex");
    let cyc_a2l = td.path().join("cyc_out/app.a2l");
    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &cyc_hex.display().to_string(),
            "--a2l-in",
            &cyc_a.display().to_string(),
            "--a2l-out",
            &cyc_a2l.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("b.a2l:2") && stderr.contains("cyclic /include"),
        "stderr: {stderr}"
    );
    assert!(!cyc_hex.exists());
    assert!(!cyc_a2l.exists());

    // 3. Strict missing symbol inside an included file reports included file path & line and writes no outputs.
    let strict_dir = td.path().join("strict_case");
    fs::create_dir_all(strict_dir.join("sub")).unwrap();
    let strict_root = strict_dir.join("app.a2l");
    let strict_sub = strict_dir.join("sub/bad.a2l");
    fs::write(
        &strict_root,
        "/begin PROJECT P \"\"\n  /begin MODULE M \"\"\n    /include \"sub/bad.a2l\"\n  /end MODULE\n/end PROJECT\n",
    )
    .unwrap();
    fs::write(
        &strict_sub,
        r#"/* line 1 */
/begin MEASUREMENT MissingSym ""
  ULONG NO_COMPU_METHOD 1 0 0 100
  ECU_ADDRESS 0x00000000
  SYMBOL_LINK "g_does_not_exist" 0
/end MEASUREMENT
"#,
    )
    .unwrap();
    let strict_hex = td.path().join("strict_out/app.hex");
    let strict_a2l = td.path().join("strict_out/app.a2l");
    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &strict_hex.display().to_string(),
            "--a2l-in",
            &strict_root.display().to_string(),
            "--a2l-out",
            &strict_a2l.display().to_string(),
            "--a2l-strict",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("bad.a2l:2") && stderr.contains("g_does_not_exist"),
        "stderr: {stderr}"
    );
    assert!(!strict_hex.exists());
    assert!(!strict_a2l.exists());

    // 4. --a2l-out sharing parent directory with --a2l-in on a multi-file graph fails with actionable error.
    let col_dir = td.path().join("collision_case");
    fs::create_dir_all(col_dir.join("sub")).unwrap();
    let col_root = col_dir.join("app.a2l");
    let col_sub = col_dir.join("sub/meas.a2l");
    let col_sub_orig = r#"/begin MEASUREMENT Speed ""
  UWORD NO_COMPU_METHOD 1 0 0 65535
  ECU_ADDRESS 0x00000000
  SYMBOL_LINK "g_speed" 0
/end MEASUREMENT
"#;
    fs::write(
        &col_root,
        "/begin PROJECT P \"\"\n  /begin MODULE M \"\"\n    /include \"sub/meas.a2l\"\n  /end MODULE\n/end PROJECT\n",
    )
    .unwrap();
    fs::write(&col_sub, col_sub_orig).unwrap();
    let col_hex = col_dir.join("app.hex");
    let col_out = col_dir.join("app_synced.a2l");
    let out = Command::new(BIN)
        .arg(&elf_path)
        .args([
            "--hex",
            &col_hex.display().to_string(),
            "--a2l-in",
            &col_root.display().to_string(),
            "--a2l-out",
            &col_out.display().to_string(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("separate output directory") && stderr.contains("meas.a2l"),
        "stderr: {stderr}"
    );
    assert!(!col_hex.exists());
    assert!(!col_out.exists());
    assert_eq!(fs::read_to_string(&col_sub).unwrap(), col_sub_orig);

    // 5. Refuses to overwrite symbolic links under --a2l-out directory (Unix).
    #[cfg(unix)]
    {
        let sym_out_dir = td.path().join("sym_out");
        fs::create_dir_all(sym_out_dir.join("sub")).unwrap();
        let outside_victim = td.path().join("victim.txt");
        fs::write(&outside_victim, "DO_NOT_TOUCH").unwrap();
        std::os::unix::fs::symlink(&outside_victim, sym_out_dir.join("sub/meas.a2l")).unwrap();

        let sym_hex = sym_out_dir.join("app.hex");
        let sym_a2l = sym_out_dir.join("app.a2l");
        let out = Command::new(BIN)
            .arg(&elf_path)
            .args([
                "--hex",
                &sym_hex.display().to_string(),
                "--a2l-in",
                &col_root.display().to_string(),
                "--a2l-out",
                &sym_a2l.display().to_string(),
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("symbolic link"), "stderr: {stderr}");
        assert!(!sym_hex.exists());
        assert!(!sym_a2l.exists());
        assert_eq!(fs::read_to_string(&outside_victim).unwrap(), "DO_NOT_TOUCH");
    }
}

#[test]
fn cli_json_reports_zero_entry_for_rh850_elf_and_null_for_raw_bin() {
    let td = PrivateTempDir::new("rustauto-image-optional-entry").unwrap();

    // 1. RH850 ELF32 with entry 0x0000_0000 reports "entry":"0x00000000" and emits type 05 record.
    let rh850_code = [0x00, 0x00, 0x60, 0x00, 0x7F, 0x00, 0x01, 0x02];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &rh850_code));
    b.add_text_section(".text", 0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &rh850_code);
    let elf_path = td.path().join("rh850.elf");
    fs::write(&elf_path, b.build()).unwrap();

    let rh850_hex = td.path().join("rh850.hex");
    let rh850_out = Command::new(BIN)
        .args([
            &elf_path.display().to_string(),
            "--hex",
            &rh850_hex.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        rh850_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&rh850_out.stderr)
    );
    let rh850_stdout = String::from_utf8_lossy(&rh850_out.stdout);
    assert!(
        rh850_stdout.contains("\"entry\":\"0x00000000\""),
        "{rh850_stdout}"
    );
    let decoded_rh850 = decode_ihex(&fs::read_to_string(&rh850_hex).unwrap()).unwrap();
    assert_eq!(decoded_rh850.start_address, Some(0x0000_0000));

    // --no-start-address still suppresses the type 05 record for RH850.
    let rh850_no_start_hex = td.path().join("rh850_no_start.hex");
    let no_start_out = Command::new(BIN)
        .args([
            &elf_path.display().to_string(),
            "--no-start-address",
            "--hex",
            &rh850_no_start_hex.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        no_start_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&no_start_out.stderr)
    );
    let decoded_no_start = decode_ihex(&fs::read_to_string(&rh850_no_start_hex).unwrap()).unwrap();
    assert_eq!(decoded_no_start.start_address, None);

    // 2. Raw binary input reports "entry":null and omits the Intel HEX type 05 record.
    let bin_path = td.path().join("cal.bin");
    fs::write(&bin_path, [0xCA, 0xFE, 0xBA, 0xBE]).unwrap();
    let bin_spec = format!("{}@0x00010000", bin_path.display());
    let bin_hex = td.path().join("cal.hex");
    let bin_out = Command::new(BIN)
        .args([
            "--input",
            &bin_spec,
            "--hex",
            &bin_hex.display().to_string(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        bin_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&bin_out.stderr)
    );
    let bin_stdout = String::from_utf8_lossy(&bin_out.stdout);
    assert!(bin_stdout.contains("\"entry\":null"), "{bin_stdout}");
    let decoded_bin = decode_ihex(&fs::read_to_string(&bin_hex).unwrap()).unwrap();
    assert_eq!(decoded_bin.start_address, None);
}
