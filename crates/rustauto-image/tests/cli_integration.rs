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

    let ver = Command::new(BIN).arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-image "));

    let bad = Command::new(BIN).arg("--bogus").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn cli_generates_deterministic_hex_srec_bin_with_gap_fill_and_crc() {
    let code: Vec<u8> = (0u8..32).collect();
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
    let text_idx = b.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &code);
    b.add_symbol(SymbolSpec {
        name: "__app_crc32".to_string(),
        st_value: 0x8000_00FC,
        st_size: 4,
        st_info: (STB_GLOBAL << 4) | 1,
        st_other: 0,
        st_shndx: text_idx,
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
