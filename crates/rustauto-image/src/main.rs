use rustauto_image::{
    AddressRange, BinOptions, CrcBlockConfig, CrcBlockResult, CrcEndianness, CrcProfile, CrcTarget,
    DEFAULT_IHEX_WIDTH, ElfSource, FlashImage, IhexOptions, NamedImage, SrecOptions, SrecVariant,
    parse_u8_byte, parse_u32_addr,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-image";
const USAGE_LINE: &str = "rustauto-image [ELF_PATH] [--input <SPEC> ...] [OPTIONS]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputFormat {
    Elf32,
    Ihex,
    Srec,
    Bin { base_addr: u32 },
}

impl InputFormat {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Elf32 => "elf32",
            Self::Ihex => "ihex",
            Self::Srec => "srec",
            Self::Bin { .. } => "bin",
        }
    }

    const fn base_addr(self) -> Option<u32> {
        match self {
            Self::Bin { base_addr } => Some(base_addr),
            Self::Elf32 | Self::Ihex | Self::Srec => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InputSpec {
    path: PathBuf,
    format: InputFormat,
    raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CrcSpec {
    profile: CrcProfile,
    range: AddressRange,
    target: CrcTarget,
    endianness: CrcEndianness,
    fill_byte: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    inputs: Vec<InputSpec>,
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
    crc_profile: CrcProfile,
    crc_endianness: CrcEndianness,
    crc_specs: Vec<CrcSpec>,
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
from one or more ELF32, Intel HEX, Motorola S-Record, and addressed raw binary inputs
with optional Flash gap fill and post-link CRC-32 / CRC-16 patching.

Inputs:
  [ELF_PATH]                Optional positional ELF32 binary input.
  --input <SPEC>            Add an input image (repeatable). Supported formats:
                              ELF32 (.elf), Intel HEX (.hex, .ihex),
                              Motorola S-Record (.srec, .mot, .s19, .s28, .s37),
                              addressed raw binary (<PATH>@<ADDR>).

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
  --crc <SPEC>              Compute and patch a CRC block (repeatable). Comma-separated key=value:
                              range=<START..END>, addr=<ADDR>|symbol=<NAME>,
                              [profile=<PROFILE>], [endian=<little|big>], [fill=<BYTE>].
  --crc-range <START..END>  Legacy single-CRC: compute CRC over this address window.
  --crc-addr <ADDR>         Legacy single-CRC: write checksum at explicit address (hex or decimal).
  --crc-symbol <SYMBOL>     Legacy single-CRC: write checksum at ELF32 symbol address.
  --crc-algo <PROFILE>      CRC profile: ieee (default), autosar-p4, castagnoli, mpeg2, bzip2,
                            crc16-ccitt, crc16-xmodem, crc16-modbus.
  --crc-endian <ORDER>      CRC byte order: little (default) or big.
  --no-start-address        Omit Intel HEX type-05 Start Linear Address record.
  --json                    Emit machine-readable JSON summary to stdout.
  -h, --help                Show this help message and exit.
  -V, --version             Show version information and exit."
    );
}

fn parse_input_spec(raw: &str) -> Result<InputSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--input specification must not be empty".to_string());
    }

    let file_part = trimmed
        .rsplit_once(['/', '\\'])
        .map_or(trimmed, |(_, name)| name);
    if file_part.contains('@') {
        let Some((path_str, addr_str)) = trimmed.rsplit_once('@') else {
            return Err(format!("invalid --input specification '{trimmed}'"));
        };
        if path_str.trim().is_empty() {
            return Err(format!(
                "missing file path before '@' in --input '{trimmed}'"
            ));
        }
        let base_addr = parse_u32_addr(addr_str)
            .map_err(|e| format!("invalid base address in --input '{trimmed}': {e}"))?;
        return Ok(InputSpec {
            path: PathBuf::from(path_str),
            format: InputFormat::Bin { base_addr },
            raw: trimmed.to_string(),
        });
    }

    let path = PathBuf::from(trimmed);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let format = match ext.as_deref() {
        Some("elf") | None => InputFormat::Elf32,
        Some("hex" | "ihex") => InputFormat::Ihex,
        Some("srec" | "mot" | "s19" | "s28" | "s37") => InputFormat::Srec,
        Some("bin") => {
            return Err(format!(
                "raw binary input '{trimmed}' requires an explicit base address: <PATH>@<ADDR>"
            ));
        }
        Some(other) => {
            return Err(format!(
                "unsupported input format '.{other}' in --input '{trimmed}' (expected .elf, .hex, .ihex, .srec, .mot, .s19, .s28, .s37, or <PATH>@<ADDR>)"
            ));
        }
    };

    Ok(InputSpec {
        path,
        format,
        raw: trimmed.to_string(),
    })
}

fn parse_crc_spec(raw: &str) -> Result<CrcSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--crc specification must not be empty".to_string());
    }

    let mut profile: Option<CrcProfile> = None;
    let mut range: Option<AddressRange> = None;
    let mut addr: Option<u32> = None;
    let mut symbol: Option<String> = None;
    let mut endianness: Option<CrcEndianness> = None;
    let mut fill_byte: Option<u8> = None;

    for part in trimmed.split(',') {
        let entry = part.trim();
        if entry.is_empty() {
            return Err(format!("empty field in --crc specification '{trimmed}'"));
        }
        let Some((key_raw, val_raw)) = entry.split_once('=') else {
            return Err(format!(
                "invalid --crc entry '{entry}' (expected key=value, e.g. profile=ieee,range=0x80000000..0x8000FFFC,addr=0x8000FFFC)"
            ));
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        if val.is_empty() {
            return Err(format!("empty value for '{key}' in --crc '{trimmed}'"));
        }

        match key.as_str() {
            "profile" | "algo" => {
                if profile.is_some() {
                    return Err(format!("duplicate 'profile' key in --crc '{trimmed}'"));
                }
                profile = Some(CrcProfile::parse(val)?);
            }
            "range" => {
                if range.is_some() {
                    return Err(format!("duplicate 'range' key in --crc '{trimmed}'"));
                }
                range = Some(AddressRange::parse(val)?);
            }
            "addr" | "target" => {
                if addr.is_some() {
                    return Err(format!("duplicate 'addr' key in --crc '{trimmed}'"));
                }
                addr = Some(parse_u32_addr(val)?);
            }
            "symbol" | "sym" => {
                if symbol.is_some() {
                    return Err(format!("duplicate 'symbol' key in --crc '{trimmed}'"));
                }
                symbol = Some(val.to_string());
            }
            "endian" | "endianness" => {
                if endianness.is_some() {
                    return Err(format!("duplicate 'endian' key in --crc '{trimmed}'"));
                }
                endianness = Some(CrcEndianness::parse(val)?);
            }
            "fill" | "fill-byte" => {
                if fill_byte.is_some() {
                    return Err(format!("duplicate 'fill' key in --crc '{trimmed}'"));
                }
                fill_byte = Some(parse_u8_byte(val)?);
            }
            other => {
                return Err(format!(
                    "unknown key '{other}' in --crc '{trimmed}' (expected: profile, range, addr, symbol, endian, fill)"
                ));
            }
        }
    }

    let Some(range) = range else {
        return Err(format!(
            "--crc specification '{trimmed}' is missing required 'range=<START..END>'"
        ));
    };
    let target = match (addr, symbol) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "--crc specification '{trimmed}' cannot specify both 'addr' and 'symbol'"
            ));
        }
        (Some(a), None) => CrcTarget::Address(a),
        (None, Some(s)) => CrcTarget::Symbol(s),
        (None, None) => {
            return Err(format!(
                "--crc specification '{trimmed}' requires either 'addr=<ADDR>' or 'symbol=<NAME>'"
            ));
        }
    };

    Ok(CrcSpec {
        profile: profile.unwrap_or_default(),
        range,
        target,
        endianness: endianness.unwrap_or_default(),
        fill_byte,
    })
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut positional_elf: Option<PathBuf> = None;
    let mut inputs: Vec<InputSpec> = Vec::new();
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
    let mut crc_profile = CrcProfile::default();
    let mut crc_endianness = CrcEndianness::Little;
    let mut crc_specs: Vec<CrcSpec> = Vec::new();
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
                name: "--input",
                inline_value,
            } => {
                let val = parser.take_value("--input", inline_value, Some("<SPEC>"))?;
                inputs.push(parse_input_spec(val)?);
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
                name: "--crc",
                inline_value,
            } => {
                let val = parser.take_value("--crc", inline_value, Some("<SPEC>"))?;
                crc_specs.push(parse_crc_spec(val)?);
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
                crc_profile = CrcProfile::parse(val)?;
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
                if positional_elf.is_some() {
                    return Err(format!("unexpected extra positional argument '{pos}'"));
                }
                positional_elf = Some(PathBuf::from(pos));
            }
        }
    }

    let mut all_inputs = Vec::with_capacity(inputs.len() + usize::from(positional_elf.is_some()));
    if let Some(elf_path) = positional_elf {
        let raw = elf_path.display().to_string();
        all_inputs.push(InputSpec {
            path: elf_path,
            format: InputFormat::Elf32,
            raw,
        });
    }
    all_inputs.extend(inputs);

    if all_inputs.is_empty() {
        return Err(
            "missing required input: provide <ELF_PATH> and/or at least one --input <SPEC> (use --help for usage)"
                .to_string(),
        );
    }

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
        inputs: all_inputs,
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
        crc_specs,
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
    cfg.fill_byte.unwrap_or(
        if cfg.gap_fills.is_empty() && cfg.crc_range.is_none() && cfg.crc_specs.is_empty() {
            0x00
        } else {
            0xFF
        },
    )
}

struct InputSummary {
    path: PathBuf,
    format: InputFormat,
    regions: usize,
    bytes: u64,
}

fn format_crc_json(c: &CrcBlockResult, include_width: bool) -> String {
    let checksum = c.profile.format_checksum(c.checksum);
    if include_width {
        format!(
            "{{\"profile\":\"{}\",\"width_bits\":{},\"endianness\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"checksum\":\"{checksum}\"}}",
            c.profile.as_str(),
            c.profile.bit_width(),
            c.endianness.as_str(),
            c.range.start,
            c.range.end,
            c.target_addr,
        )
    } else {
        format!(
            "{{\"profile\":\"{}\",\"endianness\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"checksum\":\"{checksum}\"}}",
            c.profile.as_str(),
            c.endianness.as_str(),
            c.range.start,
            c.range.end,
            c.target_addr,
        )
    }
}

fn run(cfg: &CliConfig) -> Result<(), String> {
    let mut named_images: Vec<NamedImage> = Vec::with_capacity(cfg.inputs.len());
    let mut elf_buffers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut input_summaries: Vec<InputSummary> = Vec::with_capacity(cfg.inputs.len());

    for input in &cfg.inputs {
        let img = match input.format {
            InputFormat::Elf32 => {
                let bytes = fs::read(&input.path)
                    .map_err(|e| format!("failed to read ELF {}: {e}", input.path.display()))?;
                let img = FlashImage::from_elf32(&bytes)
                    .map_err(|e| format!("failed to decode ELF {}: {e}", input.path.display()))?;
                elf_buffers.push((input.raw.clone(), bytes));
                img
            }
            InputFormat::Ihex => {
                let text = fs::read_to_string(&input.path).map_err(|e| {
                    format!("failed to read Intel HEX {}: {e}", input.path.display())
                })?;
                FlashImage::from_ihex(&text).map_err(|e| {
                    format!("failed to decode Intel HEX {}: {e}", input.path.display())
                })?
            }
            InputFormat::Srec => {
                let text = fs::read_to_string(&input.path).map_err(|e| {
                    format!("failed to read S-Record {}: {e}", input.path.display())
                })?;
                FlashImage::from_srec(&text).map_err(|e| {
                    format!("failed to decode S-Record {}: {e}", input.path.display())
                })?
            }
            InputFormat::Bin { base_addr } => {
                let bytes = fs::read(&input.path).map_err(|e| {
                    format!("failed to read raw binary {}: {e}", input.path.display())
                })?;
                FlashImage::from_bin(base_addr, &bytes).map_err(|e| {
                    format!("failed to load raw binary {}: {e}", input.path.display())
                })?
            }
        };

        input_summaries.push(InputSummary {
            path: input.path.clone(),
            format: input.format,
            regions: img.regions().len(),
            bytes: img.total_bytes(),
        });
        named_images.push(NamedImage {
            source: input.raw.clone(),
            image: img,
        });
    }

    let mut image = FlashImage::merge_named(named_images)?;

    let gap_fill_byte = cfg.fill_byte.unwrap_or(0xFF);
    for &range in &cfg.gap_fills {
        image.apply_gap_fill(range, gap_fill_byte)?;
    }

    let mut crc_blocks: Vec<CrcBlockConfig> =
        Vec::with_capacity(cfg.crc_specs.len() + usize::from(cfg.crc_range.is_some()));
    if let Some(range) = cfg.crc_range {
        let target = if let Some(addr) = cfg.crc_addr {
            CrcTarget::Address(addr)
        } else if let Some(ref sym) = cfg.crc_symbol {
            CrcTarget::Symbol(sym.clone())
        } else {
            return Err("internal error: missing CRC target".to_string());
        };
        crc_blocks.push(CrcBlockConfig {
            range,
            target,
            profile: cfg.crc_profile,
            endianness: cfg.crc_endianness,
            fill_byte: gap_fill_byte,
        });
    }
    for spec in &cfg.crc_specs {
        crc_blocks.push(CrcBlockConfig {
            range: spec.range,
            target: spec.target.clone(),
            profile: spec.profile,
            endianness: spec.endianness,
            fill_byte: spec.fill_byte.unwrap_or(gap_fill_byte),
        });
    }

    let elf_sources: Vec<ElfSource<'_>> = elf_buffers
        .iter()
        .map(|(src, bytes)| ElfSource {
            source: src.as_str(),
            bytes: bytes.as_slice(),
        })
        .collect();
    let crc_results = image.apply_crc_blocks(&elf_sources, &crc_blocks, cfg.window)?;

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
        let inputs_json: Vec<String> = input_summaries
            .iter()
            .map(|inp| {
                let base_field = match inp.format.base_addr() {
                    Some(addr) => format!(",\"base_addr\":\"0x{addr:08x}\""),
                    None => String::new(),
                };
                format!(
                    "{{\"path\":\"{}\",\"format\":\"{}\"{base_field},\"regions\":{},\"bytes\":{}}}",
                    json_escape(&inp.path.display().to_string()),
                    inp.format.as_str(),
                    inp.regions,
                    inp.bytes
                )
            })
            .collect();
        let outputs_json: Vec<String> = written
            .iter()
            .map(|(fmt, path, size)| {
                format!(
                    "{{\"format\":\"{fmt}\",\"path\":\"{}\",\"bytes\":{size}}}",
                    json_escape(&path.display().to_string())
                )
            })
            .collect();
        let crc_json = match crc_results.first() {
            Some(c) => format_crc_json(c, false),
            None => "null".to_string(),
        };
        let crcs_json: Vec<String> = crc_results
            .iter()
            .map(|c| format_crc_json(c, true))
            .collect();
        println!(
            "{{\"tool\":\"{TOOL_NAME}\",\"arch\":\"{}\",\"entry\":\"0x{:08x}\",\"inputs\":[{}],\"regions\":{},\"total_bytes\":{},\"crc\":{},\"crcs\":[{}],\"outputs\":[{}]}}",
            image.arch_label(),
            image.entry(),
            inputs_json.join(","),
            image.regions().len(),
            image.total_bytes(),
            crc_json,
            crcs_json.join(","),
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
    use rustauto_image::{Crc16Profile, Crc32Profile};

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

        assert_eq!(cfg.inputs.len(), 1);
        assert_eq!(cfg.inputs[0].path, PathBuf::from("app.elf"));
        assert_eq!(cfg.inputs[0].format, InputFormat::Elf32);
        assert_eq!(cfg.hex_out, Some(PathBuf::from("out/app.hex")));
        assert_eq!(cfg.srec_out, Some(PathBuf::from("out/app.srec")));
        assert_eq!(cfg.bin_out, Some(PathBuf::from("out/app.bin")));
        assert_eq!(cfg.srec_variant, SrecVariant::S28);
        assert_eq!(cfg.record_width, 32);
        assert_eq!(cfg.fill_byte, Some(0xFF));
        assert_eq!(cfg.crc_profile, CrcProfile::Crc32(Crc32Profile::AutosarP4));
        assert_eq!(cfg.crc_endianness, CrcEndianness::Big);
        assert!(cfg.json);
    }

    #[test]
    fn parses_repeatable_inputs_and_crc_specs() {
        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            "--input",
            "boot.hex",
            "--input",
            "app.elf",
            "--input",
            "cal.bin@0x80020000",
            "--input",
            "patch.s37",
            "--crc",
            "profile=ieee,range=0x80000000..0x8000FFFC,symbol=__app_crc32,endian=little,fill=0xFF",
            "--crc",
            "profile=crc16-ccitt,range=0x80020000..0x800200FE,addr=0x800200FE,endian=big",
            "--srec",
            "out/ecu.srec",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };

        assert_eq!(cfg.inputs.len(), 4);
        assert_eq!(cfg.inputs[0].format, InputFormat::Ihex);
        assert_eq!(cfg.inputs[1].format, InputFormat::Elf32);
        assert_eq!(
            cfg.inputs[2].format,
            InputFormat::Bin {
                base_addr: 0x8002_0000
            }
        );
        assert_eq!(cfg.inputs[2].path, PathBuf::from("cal.bin"));
        assert_eq!(cfg.inputs[3].format, InputFormat::Srec);

        assert_eq!(cfg.crc_specs.len(), 2);
        assert_eq!(
            cfg.crc_specs[0].profile,
            CrcProfile::Crc32(Crc32Profile::Ieee)
        );
        assert_eq!(
            cfg.crc_specs[0].target,
            CrcTarget::Symbol("__app_crc32".to_string())
        );
        assert_eq!(cfg.crc_specs[0].fill_byte, Some(0xFF));
        assert_eq!(
            cfg.crc_specs[1].profile,
            CrcProfile::Crc16(Crc16Profile::Ccitt)
        );
        assert_eq!(cfg.crc_specs[1].target, CrcTarget::Address(0x8002_00FE));
        assert_eq!(cfg.crc_specs[1].endianness, CrcEndianness::Big);
        assert_eq!(cfg.crc_specs[1].fill_byte, None);
    }

    #[test]
    fn rejects_invalid_flag_combinations() {
        assert!(parse_args(&to_vec(&["app.elf"])).is_err());
        assert!(parse_args(&to_vec(&["--hex", "out.hex"])).is_err());
        assert!(parse_args(&to_vec(&["--input", "cal.bin", "--hex", "out.hex"])).is_err());
        assert!(parse_args(&to_vec(&["--input", "cal.bin@badaddr", "--hex", "out.hex"])).is_err());
        assert!(parse_args(&to_vec(&["--input", "notes.txt", "--hex", "out.hex"])).is_err());
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--hex",
                "out.hex",
                "--crc",
                "profile=ieee,range=0x80000000..0x80000100"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--hex",
                "out.hex",
                "--crc",
                "range=0x80000000..0x80000100,addr=0x80000100,symbol=__crc"
            ]))
            .is_err()
        );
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
