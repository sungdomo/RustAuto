use rustauto_image::{
    AddressRange, BinOptions, Crc32Profile, CrcConfig, CrcEndianness, CrcResult, CrcTarget,
    DEFAULT_IHEX_WIDTH, FlashImage, IhexOptions, SrecOptions, SrecVariant, parse_u8_byte,
    parse_u32_addr,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-image";
const USAGE_LINE: &str = "rustauto-image <ELF_PATH> [OPTIONS]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    elf_path: PathBuf,
    hex_out: Option<PathBuf>,
    srec_out: Option<PathBuf>,
    bin_out: Option<PathBuf>,
    srec_variant: SrecVariant,
    record_width: usize,
    window: Option<AddressRange>,
    gap_fills: Vec<AddressRange>,
    fill_byte: Option<u8>,
    crc_range: Option<AddressRange>,
    crc_addr: Option<u32>,
    crc_symbol: Option<String>,
    crc_profile: Crc32Profile,
    crc_endianness: CrcEndianness,
    emit_start_address: bool,
    json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(Box<CliConfig>),
    Help,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: {USAGE_LINE}

Generate deterministic, flash-ready ECU images (Intel HEX, Motorola S-Record, raw BIN)
from TriCore and RH850 ELF32 binaries with optional Flash gap fill and application CRC-32.

Options:
  --hex <PATH>              Write Intel HEX (I32HEX) image to <PATH>.
  --srec <PATH>             Write Motorola S-Record image to <PATH>.
  --bin <PATH>              Write raw binary (.bin) image to <PATH>.
  --srec-format <VARIANT>   S-Record address format: s19, s28, or s37 (default: s37).
  --width <BYTES>           Data bytes per HEX/SREC record (default: {DEFAULT_IHEX_WIDTH}).
  --range <START..END>      Restrict output to address window (<START>..<END> or <START>..=<END>).
  --gap-fill <START..END>   Fill unused Flash bytes in range with --fill-byte (repeatable).
  --fill-byte <BYTE>        Fill byte for --gap-fill, CRC gaps, and .bin gaps
                            (hex or decimal; default: 0xFF for --gap-fill, CRC gaps, and
                            CRC-enabled .bin outputs; 0x00 only for bare .bin outputs).
  --crc-range <START..END>  Compute post-link application CRC-32 over this address window.
  --crc-addr <ADDR>         Write 4-byte CRC-32 checksum at explicit address (hex or decimal).
  --crc-symbol <SYMBOL>     Write 4-byte CRC-32 checksum at ELF32 symbol address.
  --crc-algo <PROFILE>      CRC-32 profile: ieee (default), autosar-p4, castagnoli, mpeg2, bzip2.
  --crc-endian <ORDER>      CRC-32 byte order: little (default) or big.
  --no-start-address        Omit Intel HEX type-05 Start Linear Address record.
  --json                    Emit machine-readable JSON summary to stdout.
  -h, --help                Show this help message and exit.
  -V, --version             Show version information and exit."
    );
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut elf_path: Option<PathBuf> = None;
    let mut hex_out: Option<PathBuf> = None;
    let mut srec_out: Option<PathBuf> = None;
    let mut bin_out: Option<PathBuf> = None;
    let mut srec_variant = SrecVariant::S37;
    let mut record_width = DEFAULT_IHEX_WIDTH;
    let mut window: Option<AddressRange> = None;
    let mut gap_fills: Vec<AddressRange> = Vec::new();
    let mut fill_byte: Option<u8> = None;
    let mut crc_range: Option<AddressRange> = None;
    let mut crc_addr: Option<u32> = None;
    let mut crc_symbol: Option<String> = None;
    let mut crc_profile = Crc32Profile::Ieee;
    let mut crc_endianness = CrcEndianness::Little;
    let mut emit_start_address = true;
    let mut json = false;

    let mut parser = ArgParser::new(args);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Help);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Version);
            }
            ArgToken::Flag {
                name: "--hex",
                inline_value,
            } => {
                let val = parser.take_value("--hex", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--hex path must not be empty".to_string());
                }
                hex_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--srec",
                inline_value,
            } => {
                let val = parser.take_value("--srec", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--srec path must not be empty".to_string());
                }
                srec_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--bin",
                inline_value,
            } => {
                let val = parser.take_value("--bin", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--bin path must not be empty".to_string());
                }
                bin_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--srec-format",
                inline_value,
            } => {
                let val =
                    parser.take_value("--srec-format", inline_value, Some("<s19|s28|s37>"))?;
                srec_variant = SrecVariant::parse(val)?;
            }
            ArgToken::Flag {
                name: "--width",
                inline_value,
            } => {
                let val = parser.take_value("--width", inline_value, Some("<BYTES>"))?;
                record_width = val
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --width '{val}' (expected integer 1..=255)"))?;
                if record_width == 0 || record_width > 255 {
                    return Err(format!("invalid --width {record_width} (expected 1..=255)"));
                }
            }
            ArgToken::Flag {
                name: "--range",
                inline_value,
            } => {
                let val = parser.take_value("--range", inline_value, Some("<START..END>"))?;
                window = Some(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--gap-fill",
                inline_value,
            } => {
                let val = parser.take_value("--gap-fill", inline_value, Some("<START..END>"))?;
                gap_fills.push(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--fill-byte",
                inline_value,
            } => {
                let val = parser.take_value("--fill-byte", inline_value, Some("<BYTE>"))?;
                fill_byte = Some(parse_u8_byte(val)?);
            }
            ArgToken::Flag {
                name: "--crc-range",
                inline_value,
            } => {
                let val = parser.take_value("--crc-range", inline_value, Some("<START..END>"))?;
                crc_range = Some(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--crc-addr",
                inline_value,
            } => {
                let val = parser.take_value("--crc-addr", inline_value, Some("<ADDR>"))?;
                crc_addr = Some(parse_u32_addr(val)?);
            }
            ArgToken::Flag {
                name: "--crc-symbol",
                inline_value,
            } => {
                let val = parser.take_value("--crc-symbol", inline_value, Some("<SYMBOL>"))?;
                if val.trim().is_empty() {
                    return Err("--crc-symbol must not be empty".to_string());
                }
                crc_symbol = Some(val.to_string());
            }
            ArgToken::Flag {
                name: "--crc-algo",
                inline_value,
            } => {
                let val = parser.take_value("--crc-algo", inline_value, Some("<PROFILE>"))?;
                crc_profile = Crc32Profile::parse(val)?;
            }
            ArgToken::Flag {
                name: "--crc-endian",
                inline_value,
            } => {
                let val = parser.take_value("--crc-endian", inline_value, Some("<little|big>"))?;
                crc_endianness = CrcEndianness::parse(val)?;
            }
            ArgToken::Flag {
                name: "--no-start-address",
                inline_value,
            } => {
                ArgParser::reject_value("--no-start-address", inline_value)?;
                emit_start_address = false;
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                json = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!("unknown option '{name}' (use --help for usage)"));
            }
            ArgToken::Positional(pos) => {
                if elf_path.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                elf_path = Some(PathBuf::from(pos));
            }
        }
    }

    let Some(elf_path) = elf_path else {
        return Err("missing required <ELF_PATH> argument (use --help for usage)".to_string());
    };

    if hex_out.is_none() && srec_out.is_none() && bin_out.is_none() {
        return Err(
            "at least one output format is required: --hex <PATH>, --srec <PATH>, or --bin <PATH>"
                .to_string(),
        );
    }

    if srec_out.is_some() {
        let max_width = srec_variant.max_record_width();
        if record_width > max_width {
            return Err(format!(
                "invalid --width {record_width} for S-Record format {} (expected 1..={max_width})",
                srec_variant.as_str()
            ));
        }
    }

    if crc_addr.is_some() && crc_symbol.is_some() {
        return Err("cannot specify both --crc-addr and --crc-symbol".to_string());
    }
    if crc_range.is_some() && crc_addr.is_none() && crc_symbol.is_none() {
        return Err(
            "--crc-range requires either --crc-addr <ADDR> or --crc-symbol <SYMBOL>".to_string(),
        );
    }
    if crc_range.is_none() && (crc_addr.is_some() || crc_symbol.is_some()) {
        return Err("--crc-addr / --crc-symbol requires --crc-range <START..END>".to_string());
    }

    Ok(ParseOutcome::Run(Box::new(CliConfig {
        elf_path,
        hex_out,
        srec_out,
        bin_out,
        srec_variant,
        record_width,
        window,
        gap_fills,
        fill_byte,
        crc_range,
        crc_addr,
        crc_symbol,
        crc_profile,
        crc_endianness,
        emit_start_address,
        json,
    })))
}

fn write_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn resolve_bin_fill_byte(cfg: &CliConfig) -> u8 {
    cfg.fill_byte
        .unwrap_or(if cfg.gap_fills.is_empty() && cfg.crc_range.is_none() {
            0x00
        } else {
            0xFF
        })
}

fn run(cfg: &CliConfig) -> Result<(), String> {
    let elf_bytes = fs::read(&cfg.elf_path)
        .map_err(|e| format!("failed to read ELF {}: {e}", cfg.elf_path.display()))?;
    let mut image = FlashImage::from_elf32(&elf_bytes)?;

    let gap_fill_byte = cfg.fill_byte.unwrap_or(0xFF);
    for &range in &cfg.gap_fills {
        image.apply_gap_fill(range, gap_fill_byte)?;
    }

    let crc_result: Option<CrcResult> = if let Some(range) = cfg.crc_range {
        let target = if let Some(addr) = cfg.crc_addr {
            CrcTarget::Address(addr)
        } else if let Some(ref sym) = cfg.crc_symbol {
            CrcTarget::Symbol(sym.clone())
        } else {
            return Err("internal error: missing CRC target".to_string());
        };
        let res = image.apply_crc32(
            &elf_bytes,
            &CrcConfig {
                range,
                target,
                profile: cfg.crc_profile,
                endianness: cfg.crc_endianness,
                fill_byte: gap_fill_byte,
            },
        )?;
        if let Some(window) = cfg.window {
            let crc_end = u64::from(res.target_addr) + 4;
            if u64::from(res.target_addr) < u64::from(window.start) || crc_end > window.end {
                return Err(format!(
                    "CRC target 0x{:08x}..0x{crc_end:08x} falls outside output --range 0x{:08x}..0x{:08x}",
                    res.target_addr, window.start, window.end
                ));
            }
        }
        Some(res)
    } else {
        None
    };

    if let Some(window) = cfg.window {
        image.apply_window(window);
        if image.regions().is_empty() {
            return Err(format!(
                "output --range 0x{:08x}..0x{:08x} matches no loaded image segments",
                window.start, window.end
            ));
        }
    }

    let mut written: Vec<(&str, &Path, usize)> = Vec::new();

    if let Some(ref hex_path) = cfg.hex_out {
        let hex = image.to_ihex(&IhexOptions {
            record_width: cfg.record_width,
            emit_start_address: cfg.emit_start_address,
        })?;
        write_output(hex_path, hex.as_bytes())?;
        written.push(("hex", hex_path.as_path(), hex.len()));
    }

    if let Some(ref srec_path) = cfg.srec_out {
        let srec = image.to_srec(&SrecOptions {
            variant: cfg.srec_variant,
            record_width: cfg.record_width,
        })?;
        write_output(srec_path, srec.as_bytes())?;
        written.push(("srec", srec_path.as_path(), srec.len()));
    }

    if let Some(ref bin_path) = cfg.bin_out {
        let bin_fill = resolve_bin_fill_byte(cfg);
        let bin = image.to_bin(&BinOptions {
            gap_fill_byte: bin_fill,
            ..BinOptions::default()
        })?;
        write_output(bin_path, &bin)?;
        written.push(("bin", bin_path.as_path(), bin.len()));
    }

    if cfg.json {
        let outputs_json: Vec<String> = written
            .iter()
            .map(|(fmt, path, size)| {
                format!(
                    "{{\"format\":\"{fmt}\",\"path\":\"{}\",\"bytes\":{size}}}",
                    json_escape(&path.display().to_string())
                )
            })
            .collect();
        let crc_json = match &crc_result {
            Some(c) => format!(
                "{{\"profile\":\"{}\",\"endianness\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"checksum\":\"0x{:08x}\"}}",
                c.profile.as_str(),
                c.endianness.as_str(),
                c.range.start,
                c.range.end,
                c.target_addr,
                c.checksum
            ),
            None => "null".to_string(),
        };
        println!(
            "{{\"tool\":\"{TOOL_NAME}\",\"arch\":\"{}\",\"entry\":\"0x{:08x}\",\"regions\":{},\"total_bytes\":{},\"crc\":{},\"outputs\":[{}]}}",
            image.arch_label(),
            image.entry(),
            image.regions().len(),
            image.total_bytes(),
            crc_json,
            outputs_json.join(",")
        );
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Version) => {
            println!("{TOOL_NAME} {}", env!("CARGO_PKG_VERSION"));
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::Run(cfg)) => {
            if let Err(err) = run(&cfg) {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
            process::exit(EXIT_OK);
        }
        Err(err) => {
            print_arg_error(TOOL_NAME, &err, USAGE_LINE);
            process::exit(EXIT_USAGE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_vec(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_help_version_and_valid_cli_options() {
        assert_eq!(
            parse_args(&to_vec(&["--help"])).unwrap(),
            ParseOutcome::Help
        );
        assert_eq!(parse_args(&to_vec(&["-V"])).unwrap(), ParseOutcome::Version);

        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            "app.elf",
            "--hex",
            "out/app.hex",
            "--srec",
            "out/app.srec",
            "--bin",
            "out/app.bin",
            "--srec-format",
            "s28",
            "--width",
            "32",
            "--gap-fill",
            "0x80000000..0x80010000",
            "--fill-byte",
            "0xFF",
            "--crc-range",
            "0x80000000..0x8000FFFC",
            "--crc-addr",
            "0x8000FFFC",
            "--crc-algo",
            "autosar-p4",
            "--crc-endian",
            "big",
            "--json",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };

        assert_eq!(cfg.elf_path, PathBuf::from("app.elf"));
        assert_eq!(cfg.hex_out, Some(PathBuf::from("out/app.hex")));
        assert_eq!(cfg.srec_out, Some(PathBuf::from("out/app.srec")));
        assert_eq!(cfg.bin_out, Some(PathBuf::from("out/app.bin")));
        assert_eq!(cfg.srec_variant, SrecVariant::S28);
        assert_eq!(cfg.record_width, 32);
        assert_eq!(cfg.fill_byte, Some(0xFF));
        assert_eq!(cfg.crc_profile, Crc32Profile::AutosarP4);
        assert_eq!(cfg.crc_endianness, CrcEndianness::Big);
        assert!(cfg.json);
    }

    #[test]
    fn rejects_invalid_flag_combinations() {
        assert!(parse_args(&to_vec(&["app.elf"])).is_err());
        assert!(parse_args(&to_vec(&["--hex", "out.hex"])).is_err());
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--hex",
                "out.hex",
                "--crc-range",
                "0x80000000..0x80000100"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--hex",
                "out.hex",
                "--crc-range",
                "0x80000000..0x80000100",
                "--crc-addr",
                "0x80000100",
                "--crc-symbol",
                "__crc"
            ]))
            .is_err()
        );
    }

    #[test]
    fn rejects_crc_target_outside_output_range() {
        use rustauto_elf::EM_TRICORE;
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};

        let tmp = std::env::temp_dir().join(format!(
            "rustauto-image-crc-range-{}.elf",
            std::process::id()
        ));
        let hex_out = tmp.with_extension("hex");
        let mut b = Elf32Builder::new(rustauto_elf::ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0xAA; 16]));
        std::fs::write(&tmp, b.build()).unwrap();

        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            tmp.to_str().unwrap(),
            "--hex",
            hex_out.to_str().unwrap(),
            "--range",
            "0x80000000..0x80000010",
            "--crc-range",
            "0x80000000..0x80000010",
            "--crc-addr",
            "0x80000010",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let err = run(&cfg).unwrap_err();
        assert!(err.contains("falls outside output --range"), "{err}");

        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&hex_out);
    }

    #[test]
    fn resolves_bin_fill_byte_for_bare_gap_fill_crc_and_explicit_override() {
        let ParseOutcome::Run(bare) =
            parse_args(&to_vec(&["app.elf", "--bin", "out.bin"])).unwrap()
        else {
            panic!("expected Run outcome");
        };
        assert_eq!(resolve_bin_fill_byte(&bare), 0x00);

        let ParseOutcome::Run(with_gap_fill) = parse_args(&to_vec(&[
            "app.elf",
            "--bin",
            "out.bin",
            "--gap-fill",
            "0x80000000..0x80000100",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        assert_eq!(resolve_bin_fill_byte(&with_gap_fill), 0xFF);

        let ParseOutcome::Run(with_crc) = parse_args(&to_vec(&[
            "app.elf",
            "--bin",
            "out.bin",
            "--crc-range",
            "0x80000000..0x800000FC",
            "--crc-addr",
            "0x800000FC",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        assert_eq!(resolve_bin_fill_byte(&with_crc), 0xFF);

        let ParseOutcome::Run(with_explicit_zero) = parse_args(&to_vec(&[
            "app.elf",
            "--bin",
            "out.bin",
            "--crc-range",
            "0x80000000..0x800000FC",
            "--crc-addr",
            "0x800000FC",
            "--fill-byte",
            "0x00",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        assert_eq!(resolve_bin_fill_byte(&with_explicit_zero), 0x00);

        let ParseOutcome::Run(with_explicit_custom) = parse_args(&to_vec(&[
            "app.elf",
            "--bin",
            "out.bin",
            "--fill-byte",
            "0xAA",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        assert_eq!(resolve_bin_fill_byte(&with_explicit_custom), 0xAA);
    }

    #[test]
    fn rejects_srec_width_exceeding_variant_limit_in_parse_args() {
        let err_s37 = parse_args(&to_vec(&[
            "app.elf", "--srec", "out.srec", "--width", "251",
        ]))
        .unwrap_err();
        assert!(
            err_s37.contains("s37") && err_s37.contains("250"),
            "{err_s37}"
        );

        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--srec",
                "out.srec",
                "--srec-format",
                "s37",
                "--width",
                "250",
            ]))
            .is_ok()
        );

        let err_s28 = parse_args(&to_vec(&[
            "app.elf",
            "--srec",
            "out.srec",
            "--srec-format",
            "s28",
            "--width",
            "252",
        ]))
        .unwrap_err();
        assert!(
            err_s28.contains("s28") && err_s28.contains("251"),
            "{err_s28}"
        );

        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--width",
                "251",
                "--srec-format",
                "s28",
                "--srec",
                "out.srec",
            ]))
            .is_ok()
        );

        let err_s19 = parse_args(&to_vec(&[
            "app.elf",
            "--srec",
            "out.srec",
            "--srec-format",
            "s19",
            "--width",
            "253",
        ]))
        .unwrap_err();
        assert!(
            err_s19.contains("s19") && err_s19.contains("252"),
            "{err_s19}"
        );

        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--srec",
                "out.srec",
                "--srec-format",
                "s19",
                "--width",
                "252",
            ]))
            .is_ok()
        );

        // Intel HEX still accepts widths up to 255 when --srec is not requested.
        assert!(parse_args(&to_vec(&["app.elf", "--hex", "out.hex", "--width", "255"])).is_ok());
    }

    #[test]
    fn rejects_empty_output_range_without_writing_files() {
        use rustauto_elf::EM_TRICORE;
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};

        let tmp = std::env::temp_dir().join(format!(
            "rustauto-image-empty-range-{}.elf",
            std::process::id()
        ));
        let bin_out = tmp.with_extension("bin");
        let _ = std::fs::remove_file(&bin_out);

        let mut b = Elf32Builder::new(rustauto_elf::ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0xAA; 16]));
        std::fs::write(&tmp, b.build()).unwrap();

        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            tmp.to_str().unwrap(),
            "--bin",
            bin_out.to_str().unwrap(),
            "--range",
            "0x80010000..0x80020000",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let err = run(&cfg).unwrap_err();
        assert!(
            err.contains("--range 0x80010000..0x80020000"),
            "unexpected error: {err}"
        );
        assert!(
            !bin_out.exists(),
            "empty --range must not create an output file"
        );

        let _ = std::fs::remove_file(&tmp);
    }
}
