use rustauto_a2l::{A2lFileSyncOutput, A2lSyncOptions, sync_a2l_file_multi_elf};
use rustauto_image::{
    AddressRange, AlignResult, BinOptions, CrcBlockConfig, CrcBlockResult, CrcEndianness,
    CrcProfile, CrcTarget, CrcVerifyResult, DEFAULT_IHEX_WIDTH, DiffKind, DiffOptions, DiffReport,
    DiffSpan, ElfSource, FlashImage, HashAlgo, HashBlockConfig, HashBlockResult, HashVerifyResult,
    IhexOptions, ImageFormat, ImageManifest, ManifestPatchData, NamedImage, PatchBlockConfig,
    PatchBlockResult, RemapResult, RemapSpec, SignBlockConfig, SignBlockResult, SignHandoff,
    SignInputMode, SignVerifyResult, SrecOptions, SrecVariant, VerifySignBlockConfig,
    format_digest_hex, parse_hex_bytes, parse_u8_byte, parse_u32_addr,
};
use rustauto_targets::cli::{
    ArgParser, ArgToken, EXIT_ERROR, EXIT_OK, EXIT_USAGE, print_arg_error,
};
use std::collections::BTreeSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process;

const TOOL_NAME: &str = "rustauto-image";
const USAGE_LINE: &str = "rustauto-image [ELF_PATH] [--input <SPEC> ...] [OPTIONS]";
const DIFF_USAGE_LINE: &str = "rustauto-image diff <LEFT> <RIGHT> [OPTIONS]";
const VERIFY_USAGE_LINE: &str = "rustauto-image verify <IMAGE> [OPTIONS]";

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
enum PatchSourceSpec {
    Bytes(Vec<u8>),
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PatchSpec {
    target: CrcTarget,
    source: PatchSourceSpec,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HashSpec {
    algo: HashAlgo,
    range: AddressRange,
    target: Option<CrcTarget>,
    out_path: Option<PathBuf>,
    fill_byte: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SignSpec {
    range: AddressRange,
    target: CrcTarget,
    cmd: String,
    args: Vec<String>,
    sig_len: usize,
    input_mode: SignInputMode,
    handoff: SignHandoff,
    fill_byte: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    inputs: Vec<InputSpec>,
    manifest_path: Option<PathBuf>,
    allow_manifest_signers: bool,
    hex_out: Option<PathBuf>,
    srec_out: Option<PathBuf>,
    bin_out: Option<PathBuf>,
    srec_variant: SrecVariant,
    srec_variant_set: bool,
    record_width: usize,
    window: Option<AddressRange>,
    remaps: Vec<RemapSpec>,
    gap_fills: Vec<AddressRange>,
    align: Option<u32>,
    patches: Vec<PatchSpec>,
    fill_byte: Option<u8>,
    crc_range: Option<AddressRange>,
    crc_addr: Option<u32>,
    crc_symbol: Option<String>,
    crc_profile: CrcProfile,
    crc_profile_set: bool,
    crc_endianness: CrcEndianness,
    crc_endianness_set: bool,
    crc_specs: Vec<CrcSpec>,
    hash_specs: Vec<HashSpec>,
    sign_specs: Vec<SignSpec>,
    emit_start_address: bool,
    a2l_in: Option<PathBuf>,
    a2l_out: Option<PathBuf>,
    a2l_sync_types: bool,
    a2l_strict: bool,
    json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DiffCliConfig {
    left: InputSpec,
    right: InputSpec,
    window: Option<AddressRange>,
    ignore_ranges: Vec<AddressRange>,
    fill_byte: Option<u8>,
    compare_entry: bool,
    json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct VerifyCliConfig {
    inputs: Vec<InputSpec>,
    elf_paths: Vec<PathBuf>,
    manifest_path: Option<PathBuf>,
    allow_manifest_verifiers: bool,
    remaps: Vec<RemapSpec>,
    fill_byte: Option<u8>,
    crc_range: Option<AddressRange>,
    crc_addr: Option<u32>,
    crc_symbol: Option<String>,
    crc_profile: CrcProfile,
    crc_profile_set: bool,
    crc_endianness: CrcEndianness,
    crc_endianness_set: bool,
    crc_specs: Vec<CrcSpec>,
    hash_specs: Vec<HashSpec>,
    sign_specs: Vec<SignSpec>,
    json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(Box<CliConfig>),
    Diff(Box<DiffCliConfig>),
    Verify(Box<VerifyCliConfig>),
    Help,
    DiffHelp,
    VerifyHelp,
    Version,
}

fn print_help() {
    println!(
        "\
Usage: {USAGE_LINE}
       {DIFF_USAGE_LINE}
       {VERIFY_USAGE_LINE}

Generate, compare, and verify deterministic, flash-ready ECU images (Intel HEX,
Motorola S-Record, raw BIN) from one or more ELF32, Intel HEX, Motorola S-Record,
and addressed raw binary inputs with optional address remapping, gap fill, page
alignment, constant patching, post-link CRC-32 / CRC-16, SHA-256 hashing, and
external signing.

Subcommands:
  diff <LEFT> <RIGHT>       Compare two flash images by physical address (ignoring record layout).
  verify <IMAGE>            Verify CRC-32/CRC-16, SHA-256, and external signatures read-only.
                            Run 'rustauto-image <subcommand> --help' for subcommand options.

Pipeline order:
  1. merge inputs  2. --remap  3. --gap-fill  4. --align  5. --patch
  6. --crc & --hash  7. --sign  8. --range clip  9. emit outputs & --json

Inputs:
  [ELF_PATH]                Optional positional ELF32 binary input.
  --input <SPEC>            Add an input image (repeatable). Supported formats:
                              ELF32 (.elf), Intel HEX (.hex, .ihex),
                              Motorola S-Record (.srec, .mot, .s19, .s28, .s37),
                              addressed raw binary (<PATH>@<ADDR>).

Options:
  --manifest <PATH>         Load image settings (format, remaps, gap_fills, align, patches,
                            crc/crcs, hashes, signatures) from a JSON manifest.
  --allow-manifest-signers  Allow external signer commands declared in manifest image.signatures
                            (disabled by default for security).
  --hex <PATH>              Write Intel HEX (I32HEX) image to <PATH>.
  --srec <PATH>             Write Motorola S-Record image to <PATH>.
  --bin <PATH>              Write raw binary (.bin) image to <PATH>.
  --srec-format <VARIANT>   S-Record address format: s19, s28, or s37 (default: s37).
  --width <BYTES>           Data bytes per HEX/SREC record (default: {DEFAULT_IHEX_WIDTH}).
  --range <START..END>      Restrict output to address window (<START>..<END> or <START>..=<END>).
  --remap <SPEC>            Remap loaded regions (repeatable): signed delta (+0x20000000, -0x1000)
                            or range mapping (<START..END>-><TARGET_BASE>, or key=value).
  --gap-fill <START..END>   Fill unused Flash bytes in range with --fill-byte (repeatable).
  --align <BYTES>           Align each region start down and end up to a power-of-two boundary
                            using --fill-byte (hex or decimal, e.g. 256 or 0x100).
  --patch <SPEC>            Patch constant bytes or a binary file (repeatable). Comma-separated:
                              addr=<ADDR>|symbol=<NAME>, bytes=<HEX>|file=<PATH>.
  --fill-byte <BYTE>        Fill byte for --gap-fill, --align, CRC/hash/sign gaps, and .bin gaps
                            (hex or decimal; default: 0xFF when transforms/CRCs/hashes/signers
                            are enabled; 0x00 only for bare .bin outputs).
  --crc <SPEC>              Compute and patch a CRC block (repeatable). Comma-separated key=value:
                              range=<START..END>, addr=<ADDR>|symbol=<NAME>,
                              [profile=<PROFILE>], [endian=<little|big>], [fill=<BYTE>].
  --hash <SPEC>             Compute FIPS 180-4 SHA-256 digest (repeatable). Comma-separated:
                              [algo=sha256], range=<START..END>,
                              [addr=<ADDR>|symbol=<NAME>], [out=<PATH>], [fill=<BYTE>].
  --sign <SPEC>             Invoke an external signer directly without a shell (repeatable):
                              range=<START..END>, addr=<ADDR>|symbol=<NAME>, cmd=<PROG>,
                              sig-len=<BYTES>, [arg=<VAL>...], [input=<digest|raw>],
                              [handoff=<stdin|file>], [fill=<BYTE>].
  --crc-range <START..END>  Legacy single-CRC: compute CRC over this address window.
  --crc-addr <ADDR>         Legacy single-CRC: write checksum at explicit address (hex or decimal).
  --crc-symbol <SYMBOL>     Legacy single-CRC: write checksum at ELF32 symbol address.
  --crc-algo <PROFILE>      CRC profile: ieee (default), autosar-p4, castagnoli, mpeg2, bzip2,
                            crc16-ccitt, crc16-xmodem, crc16-modbus.
  --crc-endian <ORDER>      CRC byte order: little (default) or big.
  --no-start-address        Omit Intel HEX type-05 Start Linear Address record.
  --a2l-in <PATH>           Input/template ASAP2 (.a2l) file to synchronize from ELF32 input(s).
                            Resolves recursive /include graphs and shares RECORD_LAYOUT definitions.
  --a2l-out <PATH>          Write synchronized ASAP2 (.a2l) output to <PATH>. For /include graphs,
                            mirrors included files at their relative paths under the parent
                            directory of <PATH> (use a separate output directory to avoid
                            overwriting source includes).
  --a2l-sync-types          Also update mismatched DATATYPE, MATRIX_DIM, and BIT_MASK from DWARF.
  --a2l-strict              Fail if any A2L symbol is missing, dead-stripped, or type-mismatched.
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

fn parse_patch_spec(raw: &str) -> Result<PatchSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--patch specification must not be empty".to_string());
    }

    let mut addr: Option<u32> = None;
    let mut symbol: Option<String> = None;
    let mut bytes: Option<Vec<u8>> = None;
    let mut file: Option<PathBuf> = None;

    for part in trimmed.split(',') {
        let entry = part.trim();
        if entry.is_empty() {
            return Err(format!("empty field in --patch specification '{trimmed}'"));
        }
        let Some((key_raw, val_raw)) = entry.split_once('=') else {
            return Err(format!(
                "invalid --patch entry '{entry}' (expected key=value, e.g. addr=0x80000010,bytes=01020304)"
            ));
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        if val.is_empty() {
            return Err(format!("empty value for '{key}' in --patch '{trimmed}'"));
        }

        match key.as_str() {
            "addr" | "target" => {
                if addr.is_some() {
                    return Err(format!("duplicate 'addr' key in --patch '{trimmed}'"));
                }
                addr = Some(parse_u32_addr(val)?);
            }
            "symbol" | "sym" => {
                if symbol.is_some() {
                    return Err(format!("duplicate 'symbol' key in --patch '{trimmed}'"));
                }
                symbol = Some(val.to_string());
            }
            "bytes" | "hex" | "data" => {
                if bytes.is_some() {
                    return Err(format!("duplicate 'bytes' key in --patch '{trimmed}'"));
                }
                bytes = Some(parse_hex_bytes(val)?);
            }
            "file" => {
                if file.is_some() {
                    return Err(format!("duplicate 'file' key in --patch '{trimmed}'"));
                }
                file = Some(PathBuf::from(val));
            }
            other => {
                return Err(format!(
                    "unknown key '{other}' in --patch '{trimmed}' (expected: addr, symbol, bytes, file)"
                ));
            }
        }
    }

    let target = match (addr, symbol) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "--patch specification '{trimmed}' cannot specify both 'addr' and 'symbol'"
            ));
        }
        (Some(a), None) => CrcTarget::Address(a),
        (None, Some(s)) => CrcTarget::Symbol(s),
        (None, None) => {
            return Err(format!(
                "--patch specification '{trimmed}' requires either 'addr=<ADDR>' or 'symbol=<NAME>'"
            ));
        }
    };

    let source = match (bytes, file) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "--patch specification '{trimmed}' cannot specify both 'bytes' and 'file'"
            ));
        }
        (Some(b), None) => PatchSourceSpec::Bytes(b),
        (None, Some(p)) => PatchSourceSpec::File(p),
        (None, None) => {
            return Err(format!(
                "--patch specification '{trimmed}' requires either 'bytes=<HEX>' or 'file=<PATH>'"
            ));
        }
    };

    Ok(PatchSpec { target, source })
}

fn parse_hash_spec(raw: &str) -> Result<HashSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--hash specification must not be empty".to_string());
    }

    let mut algo: Option<HashAlgo> = None;
    let mut range: Option<AddressRange> = None;
    let mut addr: Option<u32> = None;
    let mut symbol: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut fill_byte: Option<u8> = None;

    for part in trimmed.split(',') {
        let entry = part.trim();
        if entry.is_empty() {
            return Err(format!("empty field in --hash specification '{trimmed}'"));
        }
        let Some((key_raw, val_raw)) = entry.split_once('=') else {
            return Err(format!(
                "invalid --hash entry '{entry}' (expected key=value, e.g. algo=sha256,range=0x80000000..0x8000FF00,addr=0x8000FF00)"
            ));
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        if val.is_empty() {
            return Err(format!("empty value for '{key}' in --hash '{trimmed}'"));
        }

        match key.as_str() {
            "algo" | "profile" => {
                if algo.is_some() {
                    return Err(format!("duplicate 'algo' key in --hash '{trimmed}'"));
                }
                algo = Some(HashAlgo::parse(val)?);
            }
            "range" => {
                if range.is_some() {
                    return Err(format!("duplicate 'range' key in --hash '{trimmed}'"));
                }
                range = Some(AddressRange::parse(val)?);
            }
            "addr" | "target" => {
                if addr.is_some() {
                    return Err(format!("duplicate 'addr' key in --hash '{trimmed}'"));
                }
                addr = Some(parse_u32_addr(val)?);
            }
            "symbol" | "sym" => {
                if symbol.is_some() {
                    return Err(format!("duplicate 'symbol' key in --hash '{trimmed}'"));
                }
                symbol = Some(val.to_string());
            }
            "out" | "file" => {
                if out_path.is_some() {
                    return Err(format!("duplicate 'out' key in --hash '{trimmed}'"));
                }
                out_path = Some(PathBuf::from(val));
            }
            "fill" | "fill-byte" => {
                if fill_byte.is_some() {
                    return Err(format!("duplicate 'fill' key in --hash '{trimmed}'"));
                }
                fill_byte = Some(parse_u8_byte(val)?);
            }
            other => {
                return Err(format!(
                    "unknown key '{other}' in --hash '{trimmed}' (expected: algo, range, addr, symbol, out, fill)"
                ));
            }
        }
    }

    let Some(range) = range else {
        return Err(format!(
            "--hash specification '{trimmed}' is missing required 'range=<START..END>'"
        ));
    };
    let target = match (addr, symbol) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "--hash specification '{trimmed}' cannot specify both 'addr' and 'symbol'"
            ));
        }
        (Some(a), None) => Some(CrcTarget::Address(a)),
        (None, Some(s)) => Some(CrcTarget::Symbol(s)),
        (None, None) => None,
    };
    if target.is_none() && out_path.is_none() {
        return Err(format!(
            "--hash specification '{trimmed}' requires at least one of 'addr=<ADDR>', 'symbol=<NAME>', or 'out=<PATH>'"
        ));
    }

    Ok(HashSpec {
        algo: algo.unwrap_or_default(),
        range,
        target,
        out_path,
        fill_byte,
    })
}

fn parse_sign_spec(raw: &str) -> Result<SignSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--sign specification must not be empty".to_string());
    }

    let mut range: Option<AddressRange> = None;
    let mut addr: Option<u32> = None;
    let mut symbol: Option<String> = None;
    let mut cmd: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    let mut sig_len: Option<usize> = None;
    let mut input_mode: Option<SignInputMode> = None;
    let mut handoff: Option<SignHandoff> = None;
    let mut fill_byte: Option<u8> = None;

    for part in trimmed.split(',') {
        let entry = part.trim();
        if entry.is_empty() {
            return Err(format!("empty field in --sign specification '{trimmed}'"));
        }
        let Some((key_raw, val_raw)) = entry.split_once('=') else {
            return Err(format!(
                "invalid --sign entry '{entry}' (expected key=value, e.g. range=0x80000000..0x8000FF00,addr=0x8000FF00,cmd=signer,sig-len=64)"
            ));
        };
        let key = key_raw.trim().to_ascii_lowercase();
        let val = val_raw.trim();
        if val.is_empty() {
            return Err(format!("empty value for '{key}' in --sign '{trimmed}'"));
        }

        match key.as_str() {
            "range" => {
                if range.is_some() {
                    return Err(format!("duplicate 'range' key in --sign '{trimmed}'"));
                }
                range = Some(AddressRange::parse(val)?);
            }
            "addr" | "target" => {
                if addr.is_some() {
                    return Err(format!("duplicate 'addr' key in --sign '{trimmed}'"));
                }
                addr = Some(parse_u32_addr(val)?);
            }
            "symbol" | "sym" => {
                if symbol.is_some() {
                    return Err(format!("duplicate 'symbol' key in --sign '{trimmed}'"));
                }
                symbol = Some(val.to_string());
            }
            "cmd" | "command" => {
                if cmd.is_some() {
                    return Err(format!("duplicate 'cmd' key in --sign '{trimmed}'"));
                }
                cmd = Some(val.to_string());
            }
            "arg" => {
                args.push(val.to_string());
            }
            "sig-len" | "sig_len" | "len" => {
                if sig_len.is_some() {
                    return Err(format!("duplicate 'sig-len' key in --sign '{trimmed}'"));
                }
                let parsed = parse_u32_addr(val)
                    .map_err(|e| format!("invalid 'sig-len' in --sign '{trimmed}': {e}"))?;
                if parsed == 0 {
                    return Err(format!("'sig-len' must be > 0 in --sign '{trimmed}'"));
                }
                sig_len =
                    Some(usize::try_from(parsed).map_err(|_| {
                        format!("'sig-len' exceeds host usize in --sign '{trimmed}'")
                    })?);
            }
            "input" | "mode" => {
                if input_mode.is_some() {
                    return Err(format!("duplicate 'input' key in --sign '{trimmed}'"));
                }
                input_mode = Some(SignInputMode::parse(val)?);
            }
            "handoff" => {
                if handoff.is_some() {
                    return Err(format!("duplicate 'handoff' key in --sign '{trimmed}'"));
                }
                handoff = Some(SignHandoff::parse(val)?);
            }
            "fill" | "fill-byte" => {
                if fill_byte.is_some() {
                    return Err(format!("duplicate 'fill' key in --sign '{trimmed}'"));
                }
                fill_byte = Some(parse_u8_byte(val)?);
            }
            other => {
                return Err(format!(
                    "unknown key '{other}' in --sign '{trimmed}' (expected: range, addr, symbol, cmd, arg, sig-len, input, handoff, fill)"
                ));
            }
        }
    }

    let Some(range) = range else {
        return Err(format!(
            "--sign specification '{trimmed}' is missing required 'range=<START..END>'"
        ));
    };
    let target = match (addr, symbol) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "--sign specification '{trimmed}' cannot specify both 'addr' and 'symbol'"
            ));
        }
        (Some(a), None) => CrcTarget::Address(a),
        (None, Some(s)) => CrcTarget::Symbol(s),
        (None, None) => {
            return Err(format!(
                "--sign specification '{trimmed}' requires either 'addr=<ADDR>' or 'symbol=<NAME>'"
            ));
        }
    };
    let Some(cmd) = cmd else {
        return Err(format!(
            "--sign specification '{trimmed}' is missing required 'cmd=<PROG>'"
        ));
    };
    let Some(sig_len) = sig_len else {
        return Err(format!(
            "--sign specification '{trimmed}' is missing required 'sig-len=<BYTES>'"
        ));
    };

    Ok(SignSpec {
        range,
        target,
        cmd,
        args,
        sig_len,
        input_mode: input_mode.unwrap_or_default(),
        handoff: handoff.unwrap_or_default(),
        fill_byte,
    })
}

fn print_diff_help() {
    println!(
        "\
Usage: {DIFF_USAGE_LINE}

Compare two flash images by physical address without record-layout false positives.
Supported inputs: ELF32 (.elf), Intel HEX (.hex, .ihex), Motorola S-Record
(.srec, .mot, .s19, .s28, .s37), and addressed raw binary (<PATH>@<ADDR>).

Options:
  --range <START..END>         Restrict comparison to address window (<START>..<END> or <START>..=<END>).
  --ignore-range <START..END>  Exclude address range from comparison (repeatable).
  --fill-byte <BYTE>           Normalize unpopulated gaps against <BYTE> (e.g. 0xFF).
  --compare-entry              Also compare entry-point / start linear addresses.
  --json                       Emit machine-readable JSON diff report to stdout.
  -h, --help                   Show this help message and exit.
  -V, --version                Show version information and exit.

Exit codes:
  0  Images match (zero differences).
  1  Images differ, or an input/I/O error occurred.
  2  Invalid command-line arguments."
    );
}

fn print_verify_help() {
    println!(
        "\
Usage: {VERIFY_USAGE_LINE}

Verify CRC-32 / CRC-16 checksums, FIPS 180-4 SHA-256 hashes, and external
signatures on an existing flash image without mutating any files.

Inputs:
  <IMAGE>                      Primary flash image to verify (.elf, .hex, .ihex, .srec, .mot,
                               .s19, .s28, .s37, or addressed raw binary <PATH>@<ADDR>).
  --input <SPEC>               Add an additional image input (repeatable).
  --elf <PATH>                 Optional ELF32 symbol source for symbol-addressed targets (repeatable).

Options:
  --manifest <PATH>            Load CRC, hash, signature (verify_cmd), fill_byte, and remap
                               settings from a JSON build manifest.
  --allow-manifest-verifiers   Allow external verifier commands declared in manifest
                               image.signatures[*].verify_cmd (disabled by default for security).
  --remap <SPEC>               Record address remap for ELF symbol translation (repeatable).
  --fill-byte <BYTE>           Default fill byte for unpopulated gaps (default: 0xFF).
  --crc <SPEC>                 Verify a CRC block (repeatable):
                                 range=<START..END>, addr=<ADDR>|symbol=<NAME>,
                                 [profile=<PROFILE>], [endian=<little|big>], [fill=<BYTE>].
  --crc-range <START..END>     Legacy single-CRC: address window to verify.
  --crc-addr <ADDR>            Legacy single-CRC: stored checksum address.
  --crc-symbol <SYMBOL>        Legacy single-CRC: stored checksum ELF32 symbol.
  --crc-algo <PROFILE>         CRC profile: ieee (default), autosar-p4, castagnoli, mpeg2, bzip2,
                               crc16-ccitt, crc16-xmodem, crc16-modbus.
  --crc-endian <ORDER>         CRC byte order: little (default) or big.
  --hash <SPEC>                Verify a SHA-256 digest (repeatable):
                                 [algo=sha256], range=<START..END>,
                                 [addr=<ADDR>|symbol=<NAME>], [out=<PATH>], [fill=<BYTE>].
  --verify-sign <SPEC>         Verify an external signature directly without a shell (repeatable):
                                 range=<START..END>, addr=<ADDR>|symbol=<NAME>, cmd=<PROG>,
                                 sig-len=<BYTES>, [arg=<VAL>...], [input=<digest|raw>],
                                 [handoff=<stdin|file>], [fill=<BYTE>].
  --json                       Emit machine-readable JSON verification report to stdout.
  -h, --help                   Show this help message and exit.
  -V, --version                Show version information and exit.

Exit codes:
  0  All configured checks passed.
  1  One or more checks failed, or an input/symbol/verifier/I/O error occurred.
  2  Invalid command-line arguments."
    );
}

fn parse_diff_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut positionals: Vec<InputSpec> = Vec::new();
    let mut window: Option<AddressRange> = None;
    let mut ignore_ranges: Vec<AddressRange> = Vec::new();
    let mut fill_byte: Option<u8> = None;
    let mut compare_entry = false;
    let mut json = false;

    let mut parser = ArgParser::new(args);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::DiffHelp);
            }
            ArgToken::Flag { name, inline_value } if ArgParser::is_version_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::Version);
            }
            ArgToken::Flag {
                name: "--range",
                inline_value,
            } => {
                let val = parser.take_value("--range", inline_value, Some("<START..END>"))?;
                window = Some(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--ignore-range",
                inline_value,
            } => {
                let val =
                    parser.take_value("--ignore-range", inline_value, Some("<START..END>"))?;
                ignore_ranges.push(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--fill-byte",
                inline_value,
            } => {
                let val = parser.take_value("--fill-byte", inline_value, Some("<BYTE>"))?;
                fill_byte = Some(parse_u8_byte(val)?);
            }
            ArgToken::Flag {
                name: "--compare-entry",
                inline_value,
            } => {
                ArgParser::reject_value("--compare-entry", inline_value)?;
                compare_entry = true;
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                json = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!(
                    "unknown option '{name}' for 'diff' (use 'rustauto-image diff --help' for usage)"
                ));
            }
            ArgToken::Positional(pos) => {
                if positionals.len() >= 2 {
                    return Err(format!(
                        "unexpected extra positional argument '{pos}' (diff expects exactly <LEFT> and <RIGHT>)"
                    ));
                }
                positionals.push(parse_input_spec(pos)?);
            }
        }
    }

    let [left, right]: [InputSpec; 2] = positionals.try_into().map_err(|_| {
        "diff requires exactly two input images: <LEFT> <RIGHT> (use 'rustauto-image diff --help')"
            .to_string()
    })?;

    Ok(ParseOutcome::Diff(Box::new(DiffCliConfig {
        left,
        right,
        window,
        ignore_ranges,
        fill_byte,
        compare_entry,
        json,
    })))
}

fn parse_verify_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut inputs: Vec<InputSpec> = Vec::new();
    let mut elf_paths: Vec<PathBuf> = Vec::new();
    let mut manifest_path: Option<PathBuf> = None;
    let mut allow_manifest_verifiers = false;
    let mut remaps: Vec<RemapSpec> = Vec::new();
    let mut fill_byte: Option<u8> = None;
    let mut crc_range: Option<AddressRange> = None;
    let mut crc_addr: Option<u32> = None;
    let mut crc_symbol: Option<String> = None;
    let mut crc_profile = CrcProfile::default();
    let mut crc_profile_set = false;
    let mut crc_endianness = CrcEndianness::Little;
    let mut crc_endianness_set = false;
    let mut crc_specs: Vec<CrcSpec> = Vec::new();
    let mut hash_specs: Vec<HashSpec> = Vec::new();
    let mut sign_specs: Vec<SignSpec> = Vec::new();
    let mut json = false;

    let mut parser = ArgParser::new(args);
    while let Some(tok) = parser.next_token() {
        match tok {
            ArgToken::Flag { name, inline_value } if ArgParser::is_help_flag(name) => {
                ArgParser::reject_value(name, inline_value)?;
                return Ok(ParseOutcome::VerifyHelp);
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
                name: "--elf",
                inline_value,
            } => {
                let val = parser.take_value("--elf", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--elf path must not be empty".to_string());
                }
                elf_paths.push(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--manifest",
                inline_value,
            } => {
                let val = parser.take_value("--manifest", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--manifest path must not be empty".to_string());
                }
                manifest_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--allow-manifest-verifiers",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-manifest-verifiers", inline_value)?;
                allow_manifest_verifiers = true;
            }
            ArgToken::Flag {
                name: "--remap",
                inline_value,
            } => {
                let val = parser.take_value("--remap", inline_value, Some("<SPEC>"))?;
                remaps.push(RemapSpec::parse(val)?);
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
                crc_profile_set = true;
            }
            ArgToken::Flag {
                name: "--crc-endian",
                inline_value,
            } => {
                let val = parser.take_value("--crc-endian", inline_value, Some("<little|big>"))?;
                crc_endianness = CrcEndianness::parse(val)?;
                crc_endianness_set = true;
            }
            ArgToken::Flag {
                name: "--hash",
                inline_value,
            } => {
                let val = parser.take_value("--hash", inline_value, Some("<SPEC>"))?;
                hash_specs.push(parse_hash_spec(val)?);
            }
            ArgToken::Flag {
                name: "--verify-sign",
                inline_value,
            } => {
                let val = parser.take_value("--verify-sign", inline_value, Some("<SPEC>"))?;
                sign_specs.push(parse_sign_spec(val)?);
            }
            ArgToken::Flag {
                name: "--json",
                inline_value,
            } => {
                ArgParser::reject_value("--json", inline_value)?;
                json = true;
            }
            ArgToken::Flag { name, .. } => {
                return Err(format!(
                    "unknown option '{name}' for 'verify' (use 'rustauto-image verify --help' for usage)"
                ));
            }
            ArgToken::Positional(pos) => {
                inputs.push(parse_input_spec(pos)?);
            }
        }
    }

    if inputs.is_empty() {
        return Err(
            "verify requires an input image: <IMAGE> or --input <SPEC> (use 'rustauto-image verify --help')"
                .to_string(),
        );
    }
    if crc_addr.is_some() && crc_symbol.is_some() {
        return Err("cannot specify both --crc-addr and --crc-symbol".to_string());
    }
    if manifest_path.is_none() {
        if crc_range.is_some() && crc_addr.is_none() && crc_symbol.is_none() {
            return Err(
                "--crc-range requires either --crc-addr <ADDR> or --crc-symbol <SYMBOL>"
                    .to_string(),
            );
        }
        if crc_range.is_none() && (crc_addr.is_some() || crc_symbol.is_some()) {
            return Err("--crc-addr / --crc-symbol requires --crc-range <START..END>".to_string());
        }
        if crc_range.is_none()
            && crc_specs.is_empty()
            && hash_specs.is_empty()
            && sign_specs.is_empty()
        {
            return Err(
                "verify requires --manifest <PATH> or at least one --crc, --crc-range, --hash, or --verify-sign check"
                    .to_string(),
            );
        }
    }

    Ok(ParseOutcome::Verify(Box::new(VerifyCliConfig {
        inputs,
        elf_paths,
        manifest_path,
        allow_manifest_verifiers,
        remaps,
        fill_byte,
        crc_range,
        crc_addr,
        crc_symbol,
        crc_profile,
        crc_profile_set,
        crc_endianness,
        crc_endianness_set,
        crc_specs,
        hash_specs,
        sign_specs,
        json,
    })))
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    if let Some(first) = args.first().map(String::as_str) {
        if first == "diff" {
            return parse_diff_args(&args[1..]);
        }
        if first == "verify" {
            return parse_verify_args(&args[1..]);
        }
    }

    let mut positional_elf: Option<PathBuf> = None;
    let mut inputs: Vec<InputSpec> = Vec::new();
    let mut manifest_path: Option<PathBuf> = None;
    let mut allow_manifest_signers = false;
    let mut hex_out: Option<PathBuf> = None;
    let mut srec_out: Option<PathBuf> = None;
    let mut bin_out: Option<PathBuf> = None;
    let mut srec_variant = SrecVariant::S37;
    let mut srec_variant_set = false;
    let mut record_width = DEFAULT_IHEX_WIDTH;
    let mut window: Option<AddressRange> = None;
    let mut remaps: Vec<RemapSpec> = Vec::new();
    let mut gap_fills: Vec<AddressRange> = Vec::new();
    let mut align: Option<u32> = None;
    let mut patches: Vec<PatchSpec> = Vec::new();
    let mut fill_byte: Option<u8> = None;
    let mut crc_range: Option<AddressRange> = None;
    let mut crc_addr: Option<u32> = None;
    let mut crc_symbol: Option<String> = None;
    let mut crc_profile = CrcProfile::default();
    let mut crc_profile_set = false;
    let mut crc_endianness = CrcEndianness::Little;
    let mut crc_endianness_set = false;
    let mut crc_specs: Vec<CrcSpec> = Vec::new();
    let mut hash_specs: Vec<HashSpec> = Vec::new();
    let mut sign_specs: Vec<SignSpec> = Vec::new();
    let mut emit_start_address = true;
    let mut a2l_in: Option<PathBuf> = None;
    let mut a2l_out: Option<PathBuf> = None;
    let mut a2l_sync_types = false;
    let mut a2l_strict = false;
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
                name: "--manifest",
                inline_value,
            } => {
                let val = parser.take_value("--manifest", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--manifest path must not be empty".to_string());
                }
                manifest_path = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--allow-manifest-signers",
                inline_value,
            } => {
                ArgParser::reject_value("--allow-manifest-signers", inline_value)?;
                allow_manifest_signers = true;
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
                srec_variant_set = true;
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
                name: "--remap",
                inline_value,
            } => {
                let val = parser.take_value("--remap", inline_value, Some("<SPEC>"))?;
                remaps.push(RemapSpec::parse(val)?);
            }
            ArgToken::Flag {
                name: "--gap-fill",
                inline_value,
            } => {
                let val = parser.take_value("--gap-fill", inline_value, Some("<START..END>"))?;
                gap_fills.push(AddressRange::parse(val)?);
            }
            ArgToken::Flag {
                name: "--align",
                inline_value,
            } => {
                let val = parser.take_value("--align", inline_value, Some("<BYTES>"))?;
                let parsed =
                    parse_u32_addr(val).map_err(|e| format!("invalid --align '{val}': {e}"))?;
                if parsed == 0 || !parsed.is_power_of_two() {
                    return Err(format!(
                        "invalid --align {parsed} (must be a non-zero power of two)"
                    ));
                }
                align = Some(parsed);
            }
            ArgToken::Flag {
                name: "--patch",
                inline_value,
            } => {
                let val = parser.take_value("--patch", inline_value, Some("<SPEC>"))?;
                patches.push(parse_patch_spec(val)?);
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
                name: "--hash",
                inline_value,
            } => {
                let val = parser.take_value("--hash", inline_value, Some("<SPEC>"))?;
                hash_specs.push(parse_hash_spec(val)?);
            }
            ArgToken::Flag {
                name: "--sign",
                inline_value,
            } => {
                let val = parser.take_value("--sign", inline_value, Some("<SPEC>"))?;
                sign_specs.push(parse_sign_spec(val)?);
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
                crc_profile_set = true;
            }
            ArgToken::Flag {
                name: "--crc-endian",
                inline_value,
            } => {
                let val = parser.take_value("--crc-endian", inline_value, Some("<little|big>"))?;
                crc_endianness = CrcEndianness::parse(val)?;
                crc_endianness_set = true;
            }
            ArgToken::Flag {
                name: "--no-start-address",
                inline_value,
            } => {
                ArgParser::reject_value("--no-start-address", inline_value)?;
                emit_start_address = false;
            }
            ArgToken::Flag {
                name: "--a2l-in",
                inline_value,
            } => {
                let val = parser.take_value("--a2l-in", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--a2l-in path must not be empty".to_string());
                }
                a2l_in = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--a2l-out",
                inline_value,
            } => {
                let val = parser.take_value("--a2l-out", inline_value, Some("<PATH>"))?;
                if val.trim().is_empty() {
                    return Err("--a2l-out path must not be empty".to_string());
                }
                a2l_out = Some(PathBuf::from(val));
            }
            ArgToken::Flag {
                name: "--a2l-sync-types",
                inline_value,
            } => {
                ArgParser::reject_value("--a2l-sync-types", inline_value)?;
                a2l_sync_types = true;
            }
            ArgToken::Flag {
                name: "--a2l-strict",
                inline_value,
            } => {
                ArgParser::reject_value("--a2l-strict", inline_value)?;
                a2l_strict = true;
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

    if crc_addr.is_some() && crc_symbol.is_some() {
        return Err("cannot specify both --crc-addr and --crc-symbol".to_string());
    }
    if manifest_path.is_none() {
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
        if crc_range.is_some() && crc_addr.is_none() && crc_symbol.is_none() {
            return Err(
                "--crc-range requires either --crc-addr <ADDR> or --crc-symbol <SYMBOL>"
                    .to_string(),
            );
        }
        if crc_range.is_none() && (crc_addr.is_some() || crc_symbol.is_some()) {
            return Err("--crc-addr / --crc-symbol requires --crc-range <START..END>".to_string());
        }
        if a2l_in.is_some() != a2l_out.is_some() {
            return Err("--a2l-in and --a2l-out must both be specified together".to_string());
        }
    }

    Ok(ParseOutcome::Run(Box::new(CliConfig {
        inputs: all_inputs,
        manifest_path,
        allow_manifest_signers,
        hex_out,
        srec_out,
        bin_out,
        srec_variant,
        srec_variant_set,
        record_width,
        window,
        remaps,
        gap_fills,
        align,
        patches,
        fill_byte,
        crc_range,
        crc_addr,
        crc_symbol,
        crc_profile,
        crc_profile_set,
        crc_endianness,
        crc_endianness_set,
        crc_specs,
        hash_specs,
        sign_specs,
        emit_start_address,
        a2l_in,
        a2l_out,
        a2l_sync_types,
        a2l_strict,
        json,
    })))
}

#[cfg(all(
    target_os = "linux",
    any(
        target_arch = "x86",
        target_arch = "x86_64",
        target_arch = "riscv32",
        target_arch = "riscv64",
        target_arch = "s390x",
        target_arch = "loongarch64",
    )
))]
const UNIX_O_NOFOLLOW: i32 = 0x20000;

#[cfg(all(target_os = "linux", any(target_arch = "arm", target_arch = "aarch64")))]
const UNIX_O_NOFOLLOW: i32 = 0x8000;

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly",
))]
const UNIX_O_NOFOLLOW: i32 = 0x0100;

#[cfg(all(
    unix,
    not(any(
        all(
            target_os = "linux",
            any(
                target_arch = "x86",
                target_arch = "x86_64",
                target_arch = "riscv32",
                target_arch = "riscv64",
                target_arch = "s390x",
                target_arch = "loongarch64",
                target_arch = "arm",
                target_arch = "aarch64",
            )
        ),
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly",
    ))
))]
const UNIX_O_NOFOLLOW: i32 = 0;

#[cfg(target_os = "macos")]
fn default_allowed_system_prefix_symlinks() -> &'static [&'static Path] {
    // On macOS, /var -> private/var, /tmp -> private/tmp, and /etc -> private/etc
    // are root-owned system symlinks on the signed system volume.
    &[Path::new("/var"), Path::new("/tmp"), Path::new("/etc")]
}

#[cfg(not(target_os = "macos"))]
fn default_allowed_system_prefix_symlinks() -> &'static [&'static Path] {
    &[]
}

fn validate_and_normalize_output_path_with_allowed_prefixes(
    path: &Path,
    allowed_system_prefixes: &[&Path],
) -> Result<PathBuf, String> {
    let mut cur = PathBuf::new();
    let mut missing_depth: usize = 0;
    let mut cur_is_non_dir_file = false;

    for comp in path.components() {
        match comp {
            Component::Prefix(prefix) => {
                cur.push(prefix.as_os_str());
                cur_is_non_dir_file = false;
            }
            Component::RootDir => {
                cur.push(Component::RootDir.as_os_str());
                cur_is_non_dir_file = false;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if missing_depth > 0 {
                    cur.pop();
                    missing_depth -= 1;
                    cur_is_non_dir_file = false;
                } else {
                    if cur_is_non_dir_file {
                        return Err(format!(
                            "output path {} has non-directory parent {}",
                            path.display(),
                            cur.display()
                        ));
                    }
                    match cur.components().next_back() {
                        Some(Component::Normal(_)) => {
                            cur.pop();
                        }
                        Some(Component::RootDir | Component::Prefix(_)) => {}
                        Some(Component::ParentDir | Component::CurDir) | None => {
                            cur.push("..");
                        }
                    }
                    cur_is_non_dir_file = false;
                }
            }
            Component::Normal(seg) => {
                if missing_depth == 0 && cur_is_non_dir_file {
                    return Err(format!(
                        "output path {} has non-directory parent {}",
                        path.display(),
                        cur.display()
                    ));
                }
                cur.push(seg);
                if missing_depth > 0 {
                    missing_depth += 1;
                } else {
                    match fs::symlink_metadata(&cur) {
                        Ok(meta) => {
                            if meta.file_type().is_symlink() {
                                if allowed_system_prefixes.contains(&cur.as_path()) {
                                    cur_is_non_dir_file = false;
                                } else {
                                    return Err(format!(
                                        "refusing to write output through or to symbolic link {}",
                                        cur.display()
                                    ));
                                }
                            } else {
                                cur_is_non_dir_file = !meta.file_type().is_dir();
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {
                            missing_depth = 1;
                            cur_is_non_dir_file = false;
                        }
                        Err(e) => {
                            return Err(format!(
                                "failed to inspect output path {}: {e}",
                                cur.display()
                            ));
                        }
                    }
                }
            }
        }
    }

    if cur.as_os_str().is_empty() || cur.file_name().is_none() {
        return Err(format!(
            "refusing to write output to non-regular file {}",
            path.display()
        ));
    }

    if missing_depth == 0 {
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing to write output through or to symbolic link {}",
                        cur.display()
                    ));
                }
                if !meta.file_type().is_file() {
                    return Err(format!(
                        "refusing to write output to non-regular file {}",
                        cur.display()
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "failed to inspect output path {}: {e}",
                    cur.display()
                ));
            }
        }
    }

    Ok(cur)
}

fn validate_and_normalize_output_path(path: &Path) -> Result<PathBuf, String> {
    validate_and_normalize_output_path_with_allowed_prefixes(
        path,
        default_allowed_system_prefix_symlinks(),
    )
}

fn write_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let safe_path = validate_and_normalize_output_path(path)?;
    if let Some(parent) = safe_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }

    let mut opts = OpenOptions::new();
    opts.write(true).create(true);
    #[cfg(unix)]
    if UNIX_O_NOFOLLOW != 0 {
        opts.custom_flags(UNIX_O_NOFOLLOW);
    }

    let mut file = opts
        .open(&safe_path)
        .map_err(|e| format!("failed to open output {}: {e}", safe_path.display()))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to inspect output {}: {e}", safe_path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "refusing to write output to non-regular file {}",
            safe_path.display()
        ));
    }
    file.set_len(0)
        .map_err(|e| format!("failed to truncate {}: {e}", safe_path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .map_err(|e| format!("failed to write {}: {e}", safe_path.display()))
}

fn canonical_manifest_root(manifest_path: &Path) -> Result<PathBuf, String> {
    let manifest_canonical = fs::canonicalize(manifest_path).map_err(|e| {
        format!(
            "failed to resolve manifest {}: {e}",
            manifest_path.display()
        )
    })?;
    manifest_canonical
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            format!(
                "failed to determine parent directory for manifest {}",
                manifest_path.display()
            )
        })
}

fn validate_manifest_relative_components<'a>(
    rel_path: &'a Path,
    field: &str,
) -> Result<Vec<&'a OsStr>, String> {
    if rel_path.is_absolute() {
        return Err(format!(
            "manifest '{field}' '{}' must be a relative path within the manifest directory",
            rel_path.display()
        ));
    }
    let mut segs = Vec::new();
    for comp in rel_path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "manifest '{field}' '{}' must be a relative path within the manifest directory",
                    rel_path.display()
                ));
            }
            Component::ParentDir => {
                return Err(format!(
                    "manifest '{field}' '{}' must not contain parent directory traversal ('..')",
                    rel_path.display()
                ));
            }
            Component::CurDir => {}
            Component::Normal(seg) => segs.push(seg),
        }
    }
    if segs.is_empty() {
        return Err(format!(
            "manifest '{field}' '{}' must name a file within the manifest directory",
            rel_path.display()
        ));
    }
    Ok(segs)
}

fn resolve_confined_manifest_input(
    manifest_root: &Path,
    rel_path: &Path,
    field: &str,
) -> Result<PathBuf, String> {
    let segs = validate_manifest_relative_components(rel_path, field)?;
    let mut cur = manifest_root.to_path_buf();
    for (idx, seg) in segs.iter().enumerate() {
        cur.push(seg);
        let meta = fs::symlink_metadata(&cur).map_err(|e| {
            format!(
                "failed to resolve manifest '{field}' '{}': {e}",
                rel_path.display()
            )
        })?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "manifest '{field}' '{}' must not traverse or target a symbolic link",
                rel_path.display()
            ));
        }
        if idx + 1 == segs.len() && !meta.file_type().is_file() {
            return Err(format!(
                "manifest '{field}' '{}' must be a regular file",
                rel_path.display()
            ));
        }
    }

    let target_canonical = fs::canonicalize(&cur).map_err(|e| {
        format!(
            "failed to resolve manifest '{field}' '{}': {e}",
            rel_path.display()
        )
    })?;
    if !target_canonical.starts_with(manifest_root) {
        return Err(format!(
            "manifest '{field}' '{}' escapes the manifest directory '{}'",
            rel_path.display(),
            manifest_root.display()
        ));
    }
    Ok(target_canonical)
}

fn resolve_confined_manifest_output(
    manifest_root: &Path,
    rel_path: &Path,
    field: &str,
) -> Result<PathBuf, String> {
    let segs = validate_manifest_relative_components(rel_path, field)?;
    let mut cur = manifest_root.to_path_buf();
    let mut deepest_existing = manifest_root.to_path_buf();
    let mut missing_seen = false;

    for (idx, seg) in segs.iter().enumerate() {
        let is_last = idx + 1 == segs.len();
        cur.push(seg);
        if !missing_seen {
            match fs::symlink_metadata(&cur) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err(format!(
                            "manifest '{field}' '{}' must not traverse or target a symbolic link",
                            rel_path.display()
                        ));
                    }
                    if !is_last && !meta.file_type().is_dir() {
                        return Err(format!(
                            "manifest '{field}' '{}' has non-directory parent '{}'",
                            rel_path.display(),
                            cur.display()
                        ));
                    }
                    if is_last && !meta.file_type().is_file() {
                        return Err(format!(
                            "manifest '{field}' '{}' must be a regular file",
                            rel_path.display()
                        ));
                    }
                    deepest_existing = cur.clone();
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    missing_seen = true;
                }
                Err(e) => {
                    return Err(format!(
                        "failed to inspect manifest '{field}' '{}': {e}",
                        rel_path.display()
                    ));
                }
            }
        }
    }

    let canonical_ancestor = fs::canonicalize(&deepest_existing).map_err(|e| {
        format!(
            "failed to resolve manifest '{field}' '{}': {e}",
            rel_path.display()
        )
    })?;
    if !canonical_ancestor.starts_with(manifest_root) {
        return Err(format!(
            "manifest '{field}' '{}' escapes the manifest directory '{}'",
            rel_path.display(),
            manifest_root.display()
        ));
    }
    Ok(cur)
}

struct PendingA2lWrite {
    dest: PathBuf,
    content: String,
}

struct PendingA2lBundle {
    files: Vec<PendingA2lWrite>,
    json_field: String,
}

fn resolve_planned_output_path(path: &Path) -> Result<PathBuf, String> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .map_err(|e| format!("failed to determine current directory: {e}"))?
            .join(path)
    };

    let mut resolved = PathBuf::new();
    let mut unresolved_tail: Vec<OsString> = Vec::new();
    for comp in abs.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                resolved.push(comp);
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if unresolved_tail.pop().is_none() {
                    resolved.pop();
                }
            }
            Component::Normal(seg) => {
                if unresolved_tail.is_empty() {
                    let candidate = resolved.join(seg);
                    match fs::canonicalize(&candidate) {
                        Ok(canon) => resolved = canon,
                        Err(e) if e.kind() == ErrorKind::NotFound => {
                            if let Ok(meta) = fs::symlink_metadata(&candidate)
                                && meta.file_type().is_symlink()
                            {
                                return Err(format!(
                                    "failed to resolve A2L output path {}: dangling symbolic link at {}",
                                    path.display(),
                                    candidate.display()
                                ));
                            }
                            unresolved_tail.push(seg.to_os_string());
                        }
                        Err(e) => {
                            return Err(format!(
                                "failed to resolve A2L output path {}: {e}",
                                path.display()
                            ));
                        }
                    }
                } else {
                    unresolved_tail.push(seg.to_os_string());
                }
            }
        }
    }

    for seg in unresolved_tail {
        resolved.push(seg);
    }
    Ok(resolved)
}

fn reject_symlink_or_dir_target(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "refusing to overwrite symbolic link while writing A2L output: {}",
                    path.display()
                ));
            }
            if meta.file_type().is_dir() {
                return Err(format!(
                    "A2L output path is an existing directory: {}",
                    path.display()
                ));
            }
            Ok(())
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!(
            "failed to inspect A2L output path {}: {e}",
            path.display()
        )),
    }
}

fn check_no_symlink_components(base: &Path, rel: &Path) -> Result<(), String> {
    let mut cur = base.to_path_buf();
    let comps: Vec<_> = rel.components().collect();
    for (idx, comp) in comps.iter().enumerate() {
        cur.push(comp);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing to write mirrored A2L output through or over symbolic link: {}",
                        cur.display()
                    ));
                }
                let is_last = idx + 1 == comps.len();
                if is_last && meta.file_type().is_dir() {
                    return Err(format!(
                        "mirrored A2L output path is an existing directory: {}",
                        cur.display()
                    ));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => break,
            Err(e) => {
                return Err(format!(
                    "failed to inspect mirrored A2L output path {}: {e}",
                    cur.display()
                ));
            }
        }
    }
    Ok(())
}

fn plan_a2l_writes(
    a2l_in_path: &Path,
    a2l_out_path: &Path,
    files: Vec<A2lFileSyncOutput>,
) -> Result<Vec<PendingA2lWrite>, String> {
    if files.is_empty() {
        return Err(format!(
            "A2L synchronization produced no output files for {}",
            a2l_in_path.display()
        ));
    }

    let root_canonical = fs::canonicalize(a2l_in_path).map_err(|e| {
        format!(
            "failed to canonicalize A2L input {}: {e}",
            a2l_in_path.display()
        )
    })?;
    let root_dir_canonical = root_canonical
        .parent()
        .ok_or_else(|| {
            format!(
                "failed to determine parent directory for A2L input {}",
                a2l_in_path.display()
            )
        })?
        .to_path_buf();

    let is_multi_file = files.len() > 1;
    let mut input_canonical_paths = BTreeSet::new();
    input_canonical_paths.insert(root_canonical);
    for file in files.iter().skip(1) {
        let canon = fs::canonicalize(&file.path).map_err(|e| {
            format!(
                "failed to canonicalize included A2L {}: {e}",
                file.path.display()
            )
        })?;
        input_canonical_paths.insert(canon);
    }

    let out_parent_dir = a2l_out_path.parent().filter(|p| !p.as_os_str().is_empty());
    let out_parent_for_checks = out_parent_dir.unwrap_or_else(|| Path::new("."));

    reject_symlink_or_dir_target(a2l_out_path)?;
    let root_dest_canonical = resolve_planned_output_path(a2l_out_path)?;
    if is_multi_file && input_canonical_paths.contains(&root_dest_canonical) {
        return Err(format!(
            "refusing to overwrite A2L input file '{}' while mirroring /include graph under '{}'; choose a separate output directory for --a2l-out",
            a2l_out_path.display(),
            out_parent_for_checks.display()
        ));
    }

    let mut planned_canonical_dests = BTreeSet::new();
    planned_canonical_dests.insert(root_dest_canonical);

    let mut iter = files.into_iter();
    let root_file = iter
        .next()
        .ok_or_else(|| "internal error: missing root A2L output".to_string())?;
    let mut planned = Vec::with_capacity(1 + iter.len());
    planned.push(PendingA2lWrite {
        dest: a2l_out_path.to_path_buf(),
        content: root_file.content,
    });

    for inc_file in iter {
        let inc_canonical = fs::canonicalize(&inc_file.path).map_err(|e| {
            format!(
                "failed to canonicalize included A2L {}: {e}",
                inc_file.path.display()
            )
        })?;
        let rel_path = inc_canonical
            .strip_prefix(&root_dir_canonical)
            .map_err(|_| {
                format!(
                    "included A2L '{}' is outside root A2L directory '{}'",
                    inc_file.path.display(),
                    root_dir_canonical.display()
                )
            })?;

        check_no_symlink_components(out_parent_for_checks, rel_path)?;
        let dest = match out_parent_dir {
            Some(parent) => parent.join(rel_path),
            None => rel_path.to_path_buf(),
        };
        let dest_canonical = resolve_planned_output_path(&dest)?;
        if input_canonical_paths.contains(&dest_canonical) {
            return Err(format!(
                "refusing to overwrite A2L input file '{}' while mirroring /include graph under '{}'; choose a separate output directory for --a2l-out",
                dest.display(),
                out_parent_for_checks.display()
            ));
        }
        if !planned_canonical_dests.insert(dest_canonical) {
            return Err(format!(
                "A2L output path collision at '{}' while mirroring /include graph; choose a distinct --a2l-out filename or directory",
                dest.display()
            ));
        }
        planned.push(PendingA2lWrite {
            dest,
            content: inc_file.content,
        });
    }

    Ok(planned)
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
        if cfg.gap_fills.is_empty()
            && cfg.align.is_none()
            && cfg.crc_range.is_none()
            && cfg.crc_specs.is_empty()
            && cfg.hash_specs.is_empty()
            && cfg.sign_specs.is_empty()
        {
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

fn format_remap_json(r: &RemapResult) -> String {
    match r.spec {
        RemapSpec::Offset { delta } => format!(
            "{{\"kind\":\"offset\",\"delta\":{delta},\"moved_regions\":{},\"moved_bytes\":{}}}",
            r.moved_regions, r.moved_bytes
        ),
        RemapSpec::Range {
            source,
            target_base,
        } => format!(
            "{{\"kind\":\"range\",\"source\":\"0x{:08x}..0x{:08x}\",\"target_base\":\"0x{target_base:08x}\",\"moved_regions\":{},\"moved_bytes\":{}}}",
            source.start, source.end, r.moved_regions, r.moved_bytes
        ),
    }
}

fn format_align_json(a: Option<&AlignResult>) -> String {
    match a {
        Some(res) => format!(
            "{{\"alignment\":{},\"fill_byte\":\"0x{:02x}\",\"regions_before\":{},\"regions_after\":{},\"padded_bytes\":{}}}",
            res.alignment, res.fill_byte, res.regions_before, res.regions_after, res.padded_bytes
        ),
        None => "null".to_string(),
    }
}

fn format_patch_json(p: &PatchBlockResult) -> String {
    format!(
        "{{\"target\":\"0x{:08x}\",\"bytes\":{},\"sha256\":\"{}\"}}",
        p.target_addr,
        p.bytes_len,
        format_digest_hex(&p.sha256)
    )
}

fn format_hash_json(h: &HashBlockResult) -> String {
    let target_json = match h.target_addr {
        Some(addr) => format!("\"0x{addr:08x}\""),
        None => "null".to_string(),
    };
    let out_json = match &h.out_path {
        Some(p) => format!("\"{}\"", json_escape(&p.display().to_string())),
        None => "null".to_string(),
    };
    format!(
        "{{\"algo\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":{target_json},\"out\":{out_json},\"digest\":\"{}\"}}",
        h.algo.as_str(),
        h.range.start,
        h.range.end,
        format_digest_hex(&h.digest)
    )
}

fn format_sign_json(s: &SignBlockResult) -> String {
    format!(
        "{{\"cmd\":\"{}\",\"input\":\"{}\",\"handoff\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"sig_len\":{},\"digest\":\"{}\",\"signature_sha256\":\"{}\"}}",
        json_escape(&s.cmd),
        s.input_mode.as_str(),
        s.handoff.as_str(),
        s.range.start,
        s.range.end,
        s.target_addr,
        s.sig_len,
        format_digest_hex(&s.digest),
        format_digest_hex(&s.signature_sha256)
    )
}

fn apply_manifest(
    cfg: &mut CliConfig,
    manifest: &ImageManifest,
    manifest_root: &Path,
) -> Result<(), String> {
    if !cfg.srec_variant_set
        && let Some(variant) = manifest.srec_variant
    {
        cfg.srec_variant = variant;
    }

    if cfg.fill_byte.is_none() {
        cfg.fill_byte = manifest.fill_byte;
    }

    if !manifest.remaps.is_empty() {
        let mut combined = manifest.remaps.clone();
        combined.extend(cfg.remaps.iter().copied());
        cfg.remaps = combined;
    }

    if !manifest.gap_fills.is_empty() {
        let mut combined = manifest.gap_fills.clone();
        combined.extend(cfg.gap_fills.iter().copied());
        cfg.gap_fills = combined;
    }

    if cfg.align.is_none() {
        cfg.align = manifest.align;
    }

    if !manifest.patches.is_empty() {
        let mut combined = Vec::with_capacity(manifest.patches.len() + cfg.patches.len());
        for (idx, mp) in manifest.patches.iter().enumerate() {
            let target = if let Some(addr) = mp.addr {
                CrcTarget::Address(addr)
            } else if let Some(ref sym) = mp.symbol {
                CrcTarget::Symbol(sym.clone())
            } else {
                return Err("manifest patch missing target".to_string());
            };
            let source = match &mp.data {
                ManifestPatchData::Bytes(b) => PatchSourceSpec::Bytes(b.clone()),
                ManifestPatchData::File(p) => {
                    let confined = resolve_confined_manifest_input(
                        manifest_root,
                        p,
                        &format!("image.patches[{idx}].file"),
                    )?;
                    PatchSourceSpec::File(confined)
                }
            };
            combined.push(PatchSpec { target, source });
        }
        combined.extend(cfg.patches.iter().cloned());
        cfg.patches = combined;
    }

    if let Some(ref mcrc) = manifest.crc {
        if cfg.crc_range.is_none() {
            cfg.crc_range = Some(mcrc.range);
        }
        if cfg.crc_addr.is_none() && cfg.crc_symbol.is_none() {
            cfg.crc_addr = mcrc.addr;
            cfg.crc_symbol = mcrc.symbol.clone();
        }
        if !cfg.crc_profile_set {
            cfg.crc_profile = CrcProfile::from(mcrc.profile);
        }
        if !cfg.crc_endianness_set {
            cfg.crc_endianness = mcrc.endianness;
        }
    }

    if !manifest.crcs.is_empty() {
        let mut combined = Vec::with_capacity(manifest.crcs.len() + cfg.crc_specs.len());
        for mc in &manifest.crcs {
            let target = if let Some(addr) = mc.addr {
                CrcTarget::Address(addr)
            } else if let Some(ref sym) = mc.symbol {
                CrcTarget::Symbol(sym.clone())
            } else {
                return Err("manifest crcs entry missing target".to_string());
            };
            combined.push(CrcSpec {
                profile: mc.profile,
                range: mc.range,
                target,
                endianness: mc.endianness,
                fill_byte: mc.fill_byte,
            });
        }
        combined.extend(cfg.crc_specs.iter().cloned());
        cfg.crc_specs = combined;
    }

    if !manifest.hashes.is_empty() {
        let mut combined = Vec::with_capacity(manifest.hashes.len() + cfg.hash_specs.len());
        for (idx, mh) in manifest.hashes.iter().enumerate() {
            let target = if let Some(addr) = mh.addr {
                Some(CrcTarget::Address(addr))
            } else {
                mh.symbol.clone().map(CrcTarget::Symbol)
            };
            let out_path = match &mh.out_path {
                Some(p) => Some(resolve_confined_manifest_output(
                    manifest_root,
                    p,
                    &format!("image.hashes[{idx}].out"),
                )?),
                None => None,
            };
            combined.push(HashSpec {
                algo: mh.algo,
                range: mh.range,
                target,
                out_path,
                fill_byte: mh.fill_byte,
            });
        }
        combined.extend(cfg.hash_specs.iter().cloned());
        cfg.hash_specs = combined;
    }

    if !manifest.signatures.is_empty() {
        if !cfg.allow_manifest_signers {
            return Err(
                "manifest 'image.signatures' defines external signer command(s), which are disabled by default for security; pass --allow-manifest-signers to opt in"
                    .to_string(),
            );
        }
        let mut combined = Vec::with_capacity(manifest.signatures.len() + cfg.sign_specs.len());
        for ms in &manifest.signatures {
            let target = if let Some(addr) = ms.addr {
                CrcTarget::Address(addr)
            } else if let Some(ref sym) = ms.symbol {
                CrcTarget::Symbol(sym.clone())
            } else {
                return Err("manifest signatures entry missing target".to_string());
            };
            combined.push(SignSpec {
                range: ms.range,
                target,
                cmd: ms.cmd.clone(),
                args: ms.args.clone(),
                sig_len: ms.sig_len,
                input_mode: ms.input_mode,
                handoff: ms.handoff,
                fill_byte: ms.fill_byte,
            });
        }
        combined.extend(cfg.sign_specs.iter().cloned());
        cfg.sign_specs = combined;
    }

    if cfg.hex_out.is_none()
        && cfg.srec_out.is_none()
        && cfg.bin_out.is_none()
        && let Some(fmt) = manifest.format
    {
        let derived = cfg.inputs[0].path.with_extension(fmt.extension());
        match fmt {
            ImageFormat::Hex => cfg.hex_out = Some(derived),
            ImageFormat::Srec => cfg.srec_out = Some(derived),
            ImageFormat::Bin => cfg.bin_out = Some(derived),
        }
    }

    if let Some(ref ma2l) = manifest.a2l {
        if cfg.a2l_in.is_none() {
            cfg.a2l_in = Some(resolve_confined_manifest_input(
                manifest_root,
                &ma2l.input,
                "image.a2l.input",
            )?);
        }
        if cfg.a2l_out.is_none() {
            cfg.a2l_out = Some(resolve_confined_manifest_output(
                manifest_root,
                &ma2l.output,
                "image.a2l.output",
            )?);
        }
        if !cfg.a2l_sync_types {
            cfg.a2l_sync_types = ma2l.sync_types;
        }
        if !cfg.a2l_strict {
            cfg.a2l_strict = ma2l.strict;
        }
    }

    if cfg.hex_out.is_none() && cfg.srec_out.is_none() && cfg.bin_out.is_none() {
        return Err(
            "at least one output format is required (via --hex/--srec/--bin or manifest image.format)"
                .to_string(),
        );
    }
    if cfg.a2l_in.is_some() != cfg.a2l_out.is_some() {
        return Err("--a2l-in and --a2l-out must both be specified together".to_string());
    }
    if cfg.srec_out.is_some() {
        let max_width = cfg.srec_variant.max_record_width();
        if cfg.record_width > max_width {
            return Err(format!(
                "invalid --width {} for S-Record format {} (expected 1..={max_width})",
                cfg.record_width,
                cfg.srec_variant.as_str()
            ));
        }
    }
    if cfg.crc_range.is_some() && cfg.crc_addr.is_none() && cfg.crc_symbol.is_none() {
        return Err(
            "--crc-range requires either --crc-addr <ADDR> or --crc-symbol <SYMBOL>".to_string(),
        );
    }
    if cfg.crc_range.is_none() && (cfg.crc_addr.is_some() || cfg.crc_symbol.is_some()) {
        return Err("--crc-addr / --crc-symbol requires --crc-range <START..END>".to_string());
    }
    Ok(())
}

fn load_input_spec(
    input: &InputSpec,
    elf_buffers: &mut Vec<(String, Vec<u8>)>,
) -> Result<FlashImage, String> {
    match input.format {
        InputFormat::Elf32 => {
            let bytes = fs::read(&input.path)
                .map_err(|e| format!("failed to read ELF {}: {e}", input.path.display()))?;
            let img = FlashImage::from_elf32(&bytes)
                .map_err(|e| format!("failed to decode ELF {}: {e}", input.path.display()))?;
            elf_buffers.push((input.raw.clone(), bytes));
            Ok(img)
        }
        InputFormat::Ihex => {
            let text = fs::read_to_string(&input.path)
                .map_err(|e| format!("failed to read Intel HEX {}: {e}", input.path.display()))?;
            FlashImage::from_ihex(&text)
                .map_err(|e| format!("failed to decode Intel HEX {}: {e}", input.path.display()))
        }
        InputFormat::Srec => {
            let text = fs::read_to_string(&input.path)
                .map_err(|e| format!("failed to read S-Record {}: {e}", input.path.display()))?;
            FlashImage::from_srec(&text)
                .map_err(|e| format!("failed to decode S-Record {}: {e}", input.path.display()))
        }
        InputFormat::Bin { base_addr } => {
            let bytes = fs::read(&input.path)
                .map_err(|e| format!("failed to read raw binary {}: {e}", input.path.display()))?;
            FlashImage::from_bin(base_addr, &bytes)
                .map_err(|e| format!("failed to load raw binary {}: {e}", input.path.display()))
        }
    }
}

fn format_hex_preview(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn format_diff_span_json(span: &DiffSpan) -> String {
    format!(
        "{{\"kind\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"bytes\":{},\"left_preview\":\"{}\",\"right_preview\":\"{}\"}}",
        span.kind.as_str(),
        span.range.start,
        span.range.end,
        span.range.len(),
        format_hex_preview(&span.left_preview),
        format_hex_preview(&span.right_preview),
    )
}

fn format_optional_entry_json(entry: Option<u32>) -> String {
    match entry {
        Some(addr) => format!("\"0x{addr:08x}\""),
        None => "null".to_string(),
    }
}

fn format_optional_entry_text(entry: Option<u32>) -> String {
    match entry {
        Some(addr) => format!("0x{addr:08x}"),
        None => "none".to_string(),
    }
}

fn format_diff_side_json(spec: &InputSpec, img: &FlashImage) -> String {
    let base_field = match spec.format.base_addr() {
        Some(addr) => format!(",\"base_addr\":\"0x{addr:08x}\""),
        None => String::new(),
    };
    format!(
        "{{\"path\":\"{}\",\"format\":\"{}\"{base_field},\"entry\":{},\"regions\":{},\"bytes\":{}}}",
        json_escape(&spec.path.display().to_string()),
        spec.format.as_str(),
        format_optional_entry_json(img.entry()),
        img.regions().len(),
        img.total_bytes(),
    )
}

fn emit_diff_report(
    cfg: &DiffCliConfig,
    left: &FlashImage,
    right: &FlashImage,
    report: &DiffReport,
) {
    if cfg.json {
        let entry_diff_json = match report.entry_diff {
            Some(ed) => format!(
                "{{\"left\":{},\"right\":{}}}",
                format_optional_entry_json(ed.left),
                format_optional_entry_json(ed.right),
            ),
            None => "null".to_string(),
        };
        let spans_json: Vec<String> = report.spans.iter().map(format_diff_span_json).collect();
        println!(
            "{{\"tool\":\"{TOOL_NAME}\",\"subcommand\":\"diff\",\"equal\":{},\"left\":{},\"right\":{},\"entry_diff\":{entry_diff_json},\"summary\":{{\"equal_bytes\":{},\"added_bytes\":{},\"removed_bytes\":{},\"modified_bytes\":{},\"left_bytes\":{},\"right_bytes\":{},\"diff_spans\":{}}},\"spans\":[{}]}}",
            report.is_equal(),
            format_diff_side_json(&cfg.left, left),
            format_diff_side_json(&cfg.right, right),
            report.equal_bytes,
            report.added_bytes,
            report.removed_bytes,
            report.modified_bytes,
            report.left_bytes,
            report.right_bytes,
            report.spans.len(),
            spans_json.join(","),
        );
        return;
    }

    if report.is_equal() {
        println!(
            "diff: MATCH (equal_bytes={}, left={}, right={})",
            report.equal_bytes, cfg.left.raw, cfg.right.raw
        );
        return;
    }

    println!(
        "diff: MISMATCH (spans={}, added={}, removed={}, modified={}, equal={})",
        report.spans.len(),
        report.added_bytes,
        report.removed_bytes,
        report.modified_bytes,
        report.equal_bytes
    );
    if let Some(ed) = report.entry_diff {
        println!(
            "  entry: left={} right={}",
            format_optional_entry_text(ed.left),
            format_optional_entry_text(ed.right),
        );
    }
    for span in &report.spans {
        let len = span.range.len();
        match span.kind {
            DiffKind::Added => {
                println!(
                    "  + 0x{:08x}..0x{:08x} ({len} bytes) right={}",
                    span.range.start,
                    span.range.end,
                    format_hex_preview(&span.right_preview)
                );
            }
            DiffKind::Removed => {
                println!(
                    "  - 0x{:08x}..0x{:08x} ({len} bytes) left={}",
                    span.range.start,
                    span.range.end,
                    format_hex_preview(&span.left_preview)
                );
            }
            DiffKind::Modified => {
                println!(
                    "  ~ 0x{:08x}..0x{:08x} ({len} bytes) left={} right={}",
                    span.range.start,
                    span.range.end,
                    format_hex_preview(&span.left_preview),
                    format_hex_preview(&span.right_preview)
                );
            }
        }
    }
}

fn run_diff(cfg: &DiffCliConfig) -> Result<bool, String> {
    let mut elf_buffers = Vec::new();
    let left = load_input_spec(&cfg.left, &mut elf_buffers)?;
    let right = load_input_spec(&cfg.right, &mut elf_buffers)?;
    let opts = DiffOptions {
        window: cfg.window,
        ignore_ranges: cfg.ignore_ranges.clone(),
        fill_byte: cfg.fill_byte,
        compare_entry: cfg.compare_entry,
    };
    let report = left.diff(&right, &opts)?;
    emit_diff_report(cfg, &left, &right, &report);
    Ok(report.is_equal())
}

fn apply_verify_manifest(
    cfg: &mut VerifyCliConfig,
    manifest: &ImageManifest,
    manifest_root: &Path,
) -> Result<(), String> {
    if cfg.fill_byte.is_none() {
        cfg.fill_byte = manifest.fill_byte;
    }

    if !manifest.remaps.is_empty() {
        let mut combined = manifest.remaps.clone();
        combined.extend(cfg.remaps.iter().copied());
        cfg.remaps = combined;
    }

    if let Some(ref mcrc) = manifest.crc {
        if cfg.crc_range.is_none() {
            cfg.crc_range = Some(mcrc.range);
        }
        if cfg.crc_addr.is_none() && cfg.crc_symbol.is_none() {
            cfg.crc_addr = mcrc.addr;
            cfg.crc_symbol = mcrc.symbol.clone();
        }
        if !cfg.crc_profile_set {
            cfg.crc_profile = CrcProfile::from(mcrc.profile);
        }
        if !cfg.crc_endianness_set {
            cfg.crc_endianness = mcrc.endianness;
        }
    }

    if !manifest.crcs.is_empty() {
        let mut combined = Vec::with_capacity(manifest.crcs.len() + cfg.crc_specs.len());
        for mc in &manifest.crcs {
            let target = if let Some(addr) = mc.addr {
                CrcTarget::Address(addr)
            } else if let Some(ref sym) = mc.symbol {
                CrcTarget::Symbol(sym.clone())
            } else {
                return Err("manifest crcs entry missing target".to_string());
            };
            combined.push(CrcSpec {
                profile: mc.profile,
                range: mc.range,
                target,
                endianness: mc.endianness,
                fill_byte: mc.fill_byte,
            });
        }
        combined.extend(cfg.crc_specs.iter().cloned());
        cfg.crc_specs = combined;
    }

    if !manifest.hashes.is_empty() {
        let mut combined = Vec::with_capacity(manifest.hashes.len() + cfg.hash_specs.len());
        for (idx, mh) in manifest.hashes.iter().enumerate() {
            let target = if let Some(addr) = mh.addr {
                Some(CrcTarget::Address(addr))
            } else {
                mh.symbol.clone().map(CrcTarget::Symbol)
            };
            let out_path = match &mh.out_path {
                Some(p) => Some(resolve_confined_manifest_input(
                    manifest_root,
                    p,
                    &format!("image.hashes[{idx}].out"),
                )?),
                None => None,
            };
            combined.push(HashSpec {
                algo: mh.algo,
                range: mh.range,
                target,
                out_path,
                fill_byte: mh.fill_byte,
            });
        }
        combined.extend(cfg.hash_specs.iter().cloned());
        cfg.hash_specs = combined;
    }

    if !manifest.signatures.is_empty() {
        let mut combined = Vec::with_capacity(manifest.signatures.len() + cfg.sign_specs.len());
        for (idx, ms) in manifest.signatures.iter().enumerate() {
            let Some(ref verify_cmd) = ms.verify_cmd else {
                return Err(format!(
                    "manifest 'image.signatures[{idx}]' is missing 'verify_cmd'; cannot verify declared signature without a verifier command"
                ));
            };
            if !cfg.allow_manifest_verifiers {
                return Err(
                    "manifest 'image.signatures' defines external verifier command(s), which are disabled by default for security; pass --allow-manifest-verifiers to opt in"
                        .to_string(),
                );
            }
            let target = if let Some(addr) = ms.addr {
                CrcTarget::Address(addr)
            } else if let Some(ref sym) = ms.symbol {
                CrcTarget::Symbol(sym.clone())
            } else {
                return Err("manifest signatures entry missing target".to_string());
            };
            combined.push(SignSpec {
                range: ms.range,
                target,
                cmd: verify_cmd.clone(),
                args: ms.verify_args.clone(),
                sig_len: ms.sig_len,
                input_mode: ms.input_mode,
                handoff: ms.handoff,
                fill_byte: ms.fill_byte,
            });
        }
        combined.extend(cfg.sign_specs.iter().cloned());
        cfg.sign_specs = combined;
    }

    if cfg.crc_range.is_some() && cfg.crc_addr.is_none() && cfg.crc_symbol.is_none() {
        return Err(
            "--crc-range requires either --crc-addr <ADDR> or --crc-symbol <SYMBOL>".to_string(),
        );
    }
    if cfg.crc_range.is_none() && (cfg.crc_addr.is_some() || cfg.crc_symbol.is_some()) {
        return Err("--crc-addr / --crc-symbol requires --crc-range <START..END>".to_string());
    }
    if cfg.crc_range.is_none()
        && cfg.crc_specs.is_empty()
        && cfg.hash_specs.is_empty()
        && cfg.sign_specs.is_empty()
    {
        return Err(
            "no verification checks found in manifest or CLI flags (expected crc/crcs, hashes, or signatures with verify_cmd)"
                .to_string(),
        );
    }
    Ok(())
}

fn format_crc_verify_json(r: &CrcVerifyResult) -> String {
    let detail_json = match &r.detail {
        Some(d) => format!("\"{}\"", json_escape(d)),
        None => "null".to_string(),
    };
    format!(
        "{{\"profile\":\"{}\",\"width_bits\":{},\"endianness\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"expected\":\"{}\",\"actual\":\"{}\",\"passed\":{},\"detail\":{detail_json}}}",
        r.profile.as_str(),
        r.profile.bit_width(),
        r.endianness.as_str(),
        r.range.start,
        r.range.end,
        r.target_addr,
        r.profile.format_checksum(r.expected),
        r.profile.format_checksum(r.actual),
        r.passed,
    )
}

fn format_hash_verify_json(r: &HashVerifyResult) -> String {
    let target_json = match r.target_addr {
        Some(addr) => format!("\"0x{addr:08x}\""),
        None => "null".to_string(),
    };
    let out_json = match &r.out_path {
        Some(p) => format!("\"{}\"", json_escape(&p.display().to_string())),
        None => "null".to_string(),
    };
    let actual_emb_json = match &r.actual_embedded {
        Some(d) => format!("\"{}\"", format_digest_hex(d)),
        None => "null".to_string(),
    };
    let actual_side_json = match &r.actual_sidecar {
        Some(d) => format!("\"{}\"", format_digest_hex(d)),
        None => "null".to_string(),
    };
    let detail_json = match &r.detail {
        Some(d) => format!("\"{}\"", json_escape(d)),
        None => "null".to_string(),
    };
    format!(
        "{{\"algo\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":{target_json},\"out\":{out_json},\"expected\":\"{}\",\"actual_embedded\":{actual_emb_json},\"actual_sidecar\":{actual_side_json},\"passed\":{},\"detail\":{detail_json}}}",
        r.algo.as_str(),
        r.range.start,
        r.range.end,
        format_digest_hex(&r.expected),
        r.passed,
    )
}

fn format_sign_verify_json(r: &SignVerifyResult) -> String {
    let exit_json = match r.exit_code {
        Some(c) => c.to_string(),
        None => "null".to_string(),
    };
    let detail_json = match &r.detail {
        Some(d) => format!("\"{}\"", json_escape(d)),
        None => "null".to_string(),
    };
    format!(
        "{{\"cmd\":\"{}\",\"input\":\"{}\",\"handoff\":\"{}\",\"range\":\"0x{:08x}..0x{:08x}\",\"target\":\"0x{:08x}\",\"sig_len\":{},\"digest\":\"{}\",\"signature_sha256\":\"{}\",\"exit_code\":{exit_json},\"passed\":{},\"detail\":{detail_json}}}",
        json_escape(&r.cmd),
        r.input_mode.as_str(),
        r.handoff.as_str(),
        r.range.start,
        r.range.end,
        r.target_addr,
        r.sig_len,
        format_digest_hex(&r.digest),
        format_digest_hex(&r.signature_sha256),
        r.passed,
    )
}

fn run_verify(cfg: &VerifyCliConfig) -> Result<bool, String> {
    let mut effective = cfg.clone();
    if let Some(ref manifest_path) = cfg.manifest_path {
        let manifest = ImageManifest::from_file(manifest_path)?;
        let manifest_root = canonical_manifest_root(manifest_path)?;
        apply_verify_manifest(&mut effective, &manifest, &manifest_root)?;
    }
    let cfg = &effective;

    let mut named_images: Vec<NamedImage> = Vec::with_capacity(cfg.inputs.len());
    let mut elf_buffers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut input_summaries: Vec<InputSummary> = Vec::with_capacity(cfg.inputs.len());

    for input in &cfg.inputs {
        let img = load_input_spec(input, &mut elf_buffers)?;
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

    for elf_path in &cfg.elf_paths {
        let bytes = fs::read(elf_path)
            .map_err(|e| format!("failed to read ELF {}: {e}", elf_path.display()))?;
        elf_buffers.push((elf_path.display().to_string(), bytes));
    }

    let mut image = FlashImage::merge_named(named_images)?;
    if !cfg.remaps.is_empty() {
        image.record_remaps(&cfg.remaps);
    }

    let elf_sources: Vec<ElfSource<'_>> = elf_buffers
        .iter()
        .map(|(src, bytes)| ElfSource {
            source: src.as_str(),
            bytes: bytes.as_slice(),
        })
        .collect();

    let default_fill = cfg.fill_byte.unwrap_or(0xFF);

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
            fill_byte: default_fill,
        });
    }
    for spec in &cfg.crc_specs {
        crc_blocks.push(CrcBlockConfig {
            range: spec.range,
            target: spec.target.clone(),
            profile: spec.profile,
            endianness: spec.endianness,
            fill_byte: spec.fill_byte.unwrap_or(default_fill),
        });
    }
    let crc_results = image.verify_crc_blocks(&elf_sources, &crc_blocks)?;

    let hash_blocks: Vec<HashBlockConfig> = cfg
        .hash_specs
        .iter()
        .map(|spec| HashBlockConfig {
            algo: spec.algo,
            range: spec.range,
            target: spec.target.clone(),
            out_path: spec.out_path.clone(),
            fill_byte: spec.fill_byte.unwrap_or(default_fill),
        })
        .collect();
    let hash_results = image.verify_hash_blocks(&elf_sources, &hash_blocks)?;

    let sign_blocks: Vec<VerifySignBlockConfig> = cfg
        .sign_specs
        .iter()
        .map(|spec| VerifySignBlockConfig {
            range: spec.range,
            target: spec.target.clone(),
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            sig_len: spec.sig_len,
            input_mode: spec.input_mode,
            handoff: spec.handoff,
            fill_byte: spec.fill_byte.unwrap_or(default_fill),
        })
        .collect();
    let sign_results = image.verify_sign_blocks(&elf_sources, &sign_blocks)?;

    let total_checks = crc_results.len() + hash_results.len() + sign_results.len();
    let passed_checks = crc_results.iter().filter(|r| r.passed).count()
        + hash_results.iter().filter(|r| r.passed).count()
        + sign_results.iter().filter(|r| r.passed).count();
    let failed_checks = total_checks - passed_checks;
    let all_passed = failed_checks == 0;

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
        let crcs_json: Vec<String> = crc_results.iter().map(format_crc_verify_json).collect();
        let hashes_json: Vec<String> = hash_results.iter().map(format_hash_verify_json).collect();
        let signs_json: Vec<String> = sign_results.iter().map(format_sign_verify_json).collect();
        println!(
            "{{\"tool\":\"{TOOL_NAME}\",\"subcommand\":\"verify\",\"passed\":{all_passed},\"total_checks\":{total_checks},\"passed_checks\":{passed_checks},\"failed_checks\":{failed_checks},\"inputs\":[{}],\"crcs\":[{}],\"hashes\":[{}],\"signatures\":[{}]}}",
            inputs_json.join(","),
            crcs_json.join(","),
            hashes_json.join(","),
            signs_json.join(","),
        );
    } else {
        for r in &crc_results {
            let status = if r.passed { "PASS" } else { "FAIL" };
            if r.passed {
                println!(
                    "  [{status}] crc {} 0x{:08x}..0x{:08x} @ 0x{:08x}: {}",
                    r.profile.as_str(),
                    r.range.start,
                    r.range.end,
                    r.target_addr,
                    r.profile.format_checksum(r.expected),
                );
            } else {
                println!(
                    "  [{status}] crc {} 0x{:08x}..0x{:08x} @ 0x{:08x}: expected {} actual {}{}",
                    r.profile.as_str(),
                    r.range.start,
                    r.range.end,
                    r.target_addr,
                    r.profile.format_checksum(r.expected),
                    r.profile.format_checksum(r.actual),
                    r.detail
                        .as_deref()
                        .map_or(String::new(), |d| format!(" ({d})")),
                );
            }
        }
        for r in &hash_results {
            let status = if r.passed { "PASS" } else { "FAIL" };
            let loc = match (r.target_addr, &r.out_path) {
                (Some(a), Some(p)) => format!("0x{a:08x} + {}", p.display()),
                (Some(a), None) => format!("0x{a:08x}"),
                (None, Some(p)) => p.display().to_string(),
                (None, None) => "<none>".to_string(),
            };
            if r.passed {
                println!(
                    "  [{status}] hash {} 0x{:08x}..0x{:08x} @ {loc}: {}",
                    r.algo.as_str(),
                    r.range.start,
                    r.range.end,
                    format_digest_hex(&r.expected),
                );
            } else {
                println!(
                    "  [{status}] hash {} 0x{:08x}..0x{:08x} @ {loc}: {}",
                    r.algo.as_str(),
                    r.range.start,
                    r.range.end,
                    r.detail.as_deref().unwrap_or("digest mismatch"),
                );
            }
        }
        for r in &sign_results {
            let status = if r.passed { "PASS" } else { "FAIL" };
            if r.passed {
                println!(
                    "  [{status}] sign 0x{:08x}..0x{:08x} @ 0x{:08x} ({} bytes) via '{}'",
                    r.range.start, r.range.end, r.target_addr, r.sig_len, r.cmd,
                );
            } else {
                println!(
                    "  [{status}] sign 0x{:08x}..0x{:08x} @ 0x{:08x} ({} bytes) via '{}': {}",
                    r.range.start,
                    r.range.end,
                    r.target_addr,
                    r.sig_len,
                    r.cmd,
                    r.detail
                        .as_deref()
                        .unwrap_or("signature verification failed"),
                );
            }
        }
        if all_passed {
            println!("verify: PASS ({passed_checks}/{total_checks} checks passed)");
        } else {
            println!("verify: FAIL ({failed_checks}/{total_checks} checks failed)");
        }
    }

    Ok(all_passed)
}

fn run(cfg: &CliConfig) -> Result<(), String> {
    let mut effective = cfg.clone();
    if let Some(ref manifest_path) = cfg.manifest_path {
        let manifest = ImageManifest::from_file(manifest_path)?;
        let manifest_root = canonical_manifest_root(manifest_path)?;
        apply_manifest(&mut effective, &manifest, &manifest_root)?;
    }
    let cfg = &effective;

    let mut named_images: Vec<NamedImage> = Vec::with_capacity(cfg.inputs.len());
    let mut elf_buffers: Vec<(String, Vec<u8>)> = Vec::new();
    let mut input_summaries: Vec<InputSummary> = Vec::with_capacity(cfg.inputs.len());

    for input in &cfg.inputs {
        let img = load_input_spec(input, &mut elf_buffers)?;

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

    // Stage 1: Merge inputs
    let mut image = FlashImage::merge_named(named_images)?;

    // Stage 2: Remap address ranges/offsets
    let mut remap_results: Vec<RemapResult> = Vec::with_capacity(cfg.remaps.len());
    for remap in &cfg.remaps {
        remap_results.push(image.apply_remap(remap)?);
    }

    // Stage 3: Gap-fill
    let gap_fill_byte = cfg.fill_byte.unwrap_or(0xFF);
    for &range in &cfg.gap_fills {
        image.apply_gap_fill(range, gap_fill_byte)?;
    }

    // Stage 4: Flash-page alignment
    let align_result: Option<AlignResult> = match cfg.align {
        Some(alignment) => Some(image.apply_align(alignment, gap_fill_byte)?),
        None => None,
    };

    let elf_sources: Vec<ElfSource<'_>> = elf_buffers
        .iter()
        .map(|(src, bytes)| ElfSource {
            source: src.as_str(),
            bytes: bytes.as_slice(),
        })
        .collect();

    // Stage 5: Patch constants / binary headers
    let mut patch_blocks: Vec<PatchBlockConfig> = Vec::with_capacity(cfg.patches.len());
    for spec in &cfg.patches {
        let bytes = match &spec.source {
            PatchSourceSpec::Bytes(b) => b.clone(),
            PatchSourceSpec::File(path) => {
                let b = fs::read(path)
                    .map_err(|e| format!("failed to read patch file {}: {e}", path.display()))?;
                if b.is_empty() {
                    return Err(format!("patch file {} is empty", path.display()));
                }
                b
            }
        };
        patch_blocks.push(PatchBlockConfig {
            target: spec.target.clone(),
            bytes,
        });
    }
    let patch_results = image.apply_patches(&elf_sources, &patch_blocks, cfg.window)?;

    // Stage 6a: Compute and patch CRCs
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
    let crc_results = image.apply_crc_blocks(&elf_sources, &crc_blocks, cfg.window)?;

    let mut reserved_targets: Vec<AddressRange> = Vec::with_capacity(crc_results.len());
    for res in &crc_results {
        let end = u64::from(res.target_addr) + res.profile.width_bytes() as u64;
        reserved_targets.push(AddressRange::new(res.target_addr, end)?);
    }

    // Stage 6b: Compute and patch/emit cryptographic hashes
    let hash_blocks: Vec<HashBlockConfig> = cfg
        .hash_specs
        .iter()
        .map(|spec| HashBlockConfig {
            algo: spec.algo,
            range: spec.range,
            target: spec.target.clone(),
            out_path: spec.out_path.clone(),
            fill_byte: spec.fill_byte.unwrap_or(gap_fill_byte),
        })
        .collect();
    let hash_results =
        image.apply_hash_blocks(&elf_sources, &hash_blocks, &reserved_targets, cfg.window)?;
    for res in &hash_results {
        if let Some(addr) = res.target_addr {
            let end = u64::from(addr) + res.algo.digest_len() as u64;
            reserved_targets.push(AddressRange::new(addr, end)?);
        }
    }

    // Stage 7: Invoke external signers and patch signatures
    let sign_blocks: Vec<SignBlockConfig> = cfg
        .sign_specs
        .iter()
        .map(|spec| SignBlockConfig {
            range: spec.range,
            target: spec.target.clone(),
            cmd: spec.cmd.clone(),
            args: spec.args.clone(),
            sig_len: spec.sig_len,
            input_mode: spec.input_mode,
            handoff: spec.handoff,
            fill_byte: spec.fill_byte.unwrap_or(gap_fill_byte),
        })
        .collect();
    let sign_results =
        image.apply_sign_blocks(&elf_sources, &sign_blocks, &reserved_targets, cfg.window)?;

    // Stage 8: Clip output window
    if let Some(window) = cfg.window {
        image.apply_window(window);
        if image.regions().is_empty() {
            return Err(format!(
                "output --range 0x{:08x}..0x{:08x} matches no loaded image segments",
                window.start, window.end
            ));
        }
    }

    // Stage 9: Validate A2L sync (before writing any files), then emit outputs and --json metadata

    let a2l_pending: Option<PendingA2lBundle> = if let (Some(a2l_in_path), Some(a2l_out_path)) =
        (&cfg.a2l_in, &cfg.a2l_out)
    {
        if elf_buffers.is_empty() {
            return Err("A2L synchronization requires at least one ELF32 input binary".to_string());
        }
        let elf_slices: Vec<&[u8]> = elf_buffers.iter().map(|(_, b)| b.as_slice()).collect();
        let a2l_opts = A2lSyncOptions {
            check_only: false,
            strict: cfg.a2l_strict,
            validate_types: true,
            sync_types: cfg.a2l_sync_types,
        };
        let a2l_res = sync_a2l_file_multi_elf(&elf_slices, a2l_in_path, &a2l_opts)?;
        if a2l_res.report.has_errors() {
            let msgs: Vec<String> = a2l_res
                .report
                .diagnostics
                .iter()
                .map(|d| {
                    let diag_file = d.file.as_deref().unwrap_or(a2l_in_path.as_path());
                    format!("{}:{}: {}", diag_file.display(), d.line, d.message)
                })
                .collect();
            return Err(format!("A2L synchronization failed: {}", msgs.join("; ")));
        }
        let files_processed = a2l_res.files.len();
        let planned_files = plan_a2l_writes(a2l_in_path, a2l_out_path, a2l_res.files)?;
        let files_written = planned_files.len();
        let json_field = format!(
            ",\"a2l\":{{\"input\":\"{}\",\"output\":\"{}\",\"files_processed\":{},\"files_written\":{},\"total_blocks\":{},\"resolved_blocks\":{},\"updated_addresses\":{},\"updated_types\":{}}}",
            json_escape(&a2l_in_path.display().to_string()),
            json_escape(&a2l_out_path.display().to_string()),
            files_processed,
            files_written,
            a2l_res.report.total_blocks,
            a2l_res.report.resolved_blocks,
            a2l_res.report.updated_addresses,
            a2l_res.report.updated_types,
        );
        Some(PendingA2lBundle {
            files: planned_files,
            json_field,
        })
    } else {
        None
    };

    for res in &hash_results {
        if let Some(ref out_path) = res.out_path {
            write_output(out_path, &res.digest)?;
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

    let mut a2l_json_field = String::new();
    if let Some(ref bundle) = a2l_pending {
        for out_file in &bundle.files {
            write_output(&out_file.dest, out_file.content.as_bytes())?;
            written.push(("a2l", out_file.dest.as_path(), out_file.content.len()));
        }
        a2l_json_field.push_str(&bundle.json_field);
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
        let remaps_json: Vec<String> = remap_results.iter().map(format_remap_json).collect();
        let align_json = format_align_json(align_result.as_ref());
        let patches_json: Vec<String> = patch_results.iter().map(format_patch_json).collect();
        let hashes_json: Vec<String> = hash_results.iter().map(format_hash_json).collect();
        let signatures_json: Vec<String> = sign_results.iter().map(format_sign_json).collect();
        let entry_json = match image.entry() {
            Some(addr) => format!("\"0x{addr:08x}\""),
            None => "null".to_string(),
        };
        println!(
            "{{\"tool\":\"{TOOL_NAME}\",\"arch\":\"{}\",\"entry\":{},\"inputs\":[{}],\"regions\":{},\"total_bytes\":{},\"remaps\":[{}],\"align\":{},\"patches\":[{}],\"crc\":{},\"crcs\":[{}],\"hashes\":[{}],\"signatures\":[{}],\"outputs\":[{}]{a2l_json_field}}}",
            image.arch_label(),
            entry_json,
            inputs_json.join(","),
            image.regions().len(),
            image.total_bytes(),
            remaps_json.join(","),
            align_json,
            patches_json.join(","),
            crc_json,
            crcs_json.join(","),
            hashes_json.join(","),
            signatures_json.join(","),
            outputs_json.join(",")
        );
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let usage = match args.first().map(String::as_str) {
        Some("diff") => DIFF_USAGE_LINE,
        Some("verify") => VERIFY_USAGE_LINE,
        _ => USAGE_LINE,
    };
    match parse_args(&args) {
        Ok(ParseOutcome::Help) => {
            print_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::DiffHelp) => {
            print_diff_help();
            process::exit(EXIT_OK);
        }
        Ok(ParseOutcome::VerifyHelp) => {
            print_verify_help();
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
        Ok(ParseOutcome::Diff(cfg)) => match run_diff(&cfg) {
            Ok(true) => process::exit(EXIT_OK),
            Ok(false) => process::exit(EXIT_ERROR),
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
        },
        Ok(ParseOutcome::Verify(cfg)) => match run_verify(&cfg) {
            Ok(true) => process::exit(EXIT_OK),
            Ok(false) => process::exit(EXIT_ERROR),
            Err(err) => {
                eprintln!("{TOOL_NAME}: error: {err}");
                process::exit(EXIT_ERROR);
            }
        },
        Err(err) => {
            print_arg_error(TOOL_NAME, &err, usage);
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

    #[test]
    fn rejects_oversized_manifest_and_cumulative_cli_crc_ranges() {
        let pid = std::process::id();
        let bin_in = std::env::temp_dir().join(format!("rustauto-image-crc-budget-{pid}.bin"));
        let manifest_path =
            std::env::temp_dir().join(format!("rustauto-image-crc-budget-{pid}.json"));
        let hex_out = std::env::temp_dir().join(format!("rustauto-image-crc-budget-{pid}.hex"));
        let _ = std::fs::remove_file(&hex_out);

        std::fs::write(&bin_in, [0x01u8, 0x02, 0x03, 0x04]).unwrap();
        std::fs::write(
            &manifest_path,
            r#"{"schema_version":1,"image":{"format":"hex","crc":{"range":"0x00000000..0xFFFFFFF0","addr":"0xFFFFFFF8","algo":"ieee"}}}"#,
        )
        .unwrap();

        let input_arg = format!("{}@0x00000000", bin_in.to_str().unwrap());

        // 1. Oversized single CRC range from --manifest is rejected immediately.
        let ParseOutcome::Run(manifest_cfg) = parse_args(&to_vec(&[
            "--input",
            &input_arg,
            "--manifest",
            manifest_path.to_str().unwrap(),
            "--hex",
            hex_out.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let manifest_err = run(&manifest_cfg).unwrap_err();
        assert!(
            manifest_err.contains(&rustauto_image::DEFAULT_MAX_BIN_BYTES.to_string()),
            "unexpected error: {manifest_err}"
        );
        assert!(
            !hex_out.exists(),
            "oversized manifest CRC must not create an output file"
        );

        // 2. Multiple smaller --crc blocks whose sum exceeds 256 MiB are rejected immediately.
        let ParseOutcome::Run(multi_cfg) = parse_args(&to_vec(&[
            "--input",
            &input_arg,
            "--hex",
            hex_out.to_str().unwrap(),
            "--crc",
            "range=0x00000000..0x09000000,addr=0x20000000,profile=ieee",
            "--crc",
            "range=0x00000000..0x09000000,addr=0x20000004,profile=ieee",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let multi_err = run(&multi_cfg).unwrap_err();
        assert!(
            multi_err.contains("cumulative CRC range size")
                && multi_err.contains(&rustauto_image::DEFAULT_MAX_BIN_BYTES.to_string()),
            "unexpected error: {multi_err}"
        );
        assert!(
            !hex_out.exists(),
            "oversized cumulative --crc must not create an output file"
        );

        let _ = std::fs::remove_file(&bin_in);
        let _ = std::fs::remove_file(&manifest_path);
        let _ = std::fs::remove_file(&hex_out);
    }

    #[test]
    fn parses_remap_align_patch_hash_and_sign_cli_flags() {
        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            "app.elf",
            "--remap",
            "+0x20000000",
            "--remap",
            "0xA0010000..0xA0020000->0xA0030000",
            "--align",
            "0x100",
            "--patch",
            "symbol=__fw_version,bytes=01020304",
            "--patch",
            "addr=0xA0000020,file=hdr.bin",
            "--hash",
            "algo=sha256,range=0xA0000000..0xA0000F00,symbol=__fw_sha256,out=fw.sha256",
            "--sign",
            "range=0xA0000000..0xA0000F00,addr=0xA0000F40,cmd=python3,arg=sign.py,arg=--slot,arg=0,sig-len=64,input=digest,handoff=file",
            "--hex",
            "out.hex",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };

        assert_eq!(cfg.remaps.len(), 2);
        assert_eq!(cfg.remaps[0], RemapSpec::Offset { delta: 0x2000_0000 });
        assert_eq!(cfg.align, Some(256));
        assert_eq!(cfg.patches.len(), 2);
        assert_eq!(cfg.hash_specs.len(), 1);
        assert_eq!(cfg.hash_specs[0].algo, HashAlgo::Sha256);
        assert_eq!(cfg.sign_specs.len(), 1);
        assert_eq!(cfg.sign_specs[0].cmd, "python3");
        assert_eq!(cfg.sign_specs[0].args, vec!["sign.py", "--slot", "0"]);
        assert_eq!(cfg.sign_specs[0].sig_len, 64);
        assert_eq!(cfg.sign_specs[0].input_mode, SignInputMode::Digest);
        assert_eq!(cfg.sign_specs[0].handoff, SignHandoff::File);

        // Reject invalid values.
        assert!(parse_args(&to_vec(&["app.elf", "--align", "24", "--hex", "o.hex"])).is_err());
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--patch",
                "addr=0x10",
                "--hex",
                "o.hex"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--hash",
                "algo=md5,range=0x0..0x10,addr=0x10",
                "--hex",
                "o.hex"
            ]))
            .is_err()
        );
        assert!(
            parse_args(&to_vec(&[
                "app.elf",
                "--sign",
                "range=0x0..0x10,addr=0x10,cmd=signer",
                "--hex",
                "o.hex"
            ]))
            .is_err()
        );
    }

    #[test]
    fn failed_signer_does_not_write_hash_sidecar() {
        let dir = rustauto_targets::temp_fs::PrivateTempDir::new("rustauto-img-sidecar").unwrap();
        let bin_path = dir.path().join("fw.bin");
        let sha_path = dir.path().join("fw.sha256");
        let hex_out = dir.path().join("out.hex");
        std::fs::write(&bin_path, vec![0x5Au8; 64]).unwrap();

        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            &format!("{}@0x80000000", bin_path.display()),
            "--hash",
            &format!(
                "algo=sha256,range=0x80000000..0x80000040,out={}",
                sha_path.display()
            ),
            "--sign",
            "range=0x80000000..0x80000040,addr=0x80000080,cmd=false,sig-len=64",
            "--hex",
            hex_out.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };

        assert!(run(&cfg).is_err());
        assert!(
            !sha_path.exists(),
            "hash sidecar must not be written when signing fails"
        );
        assert!(!hex_out.exists());
    }

    #[test]
    fn generates_flash_image_and_synchronizes_a2l_together() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SymbolSpec};
        use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_ALLOC};
        use rustauto_targets::temp_fs::PrivateTempDir;

        let tmp = PrivateTempDir::new("rustauto-image-a2l").unwrap();
        let elf_path = tmp.path().join("app.elf");
        let hex_path = tmp.path().join("app.hex");
        let a2l_in = tmp.path().join("template.a2l");
        let a2l_out = tmp.path().join("synced.a2l");

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let data_idx = b.add_text_section(".data", 0x7000_0500, SHF_ALLOC, &[0u8; 16]);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x11, 0x22, 0x33, 0x44],
            ))
            .add_symbol(SymbolSpec::typed(
                "g_cal_param",
                0x7000_0504,
                4,
                0x11,
                data_idx,
            ));
        fs::write(&elf_path, b.build()).unwrap();

        fs::write(
            &a2l_in,
            r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT CalParam ""
      ULONG NO_COMPU_METHOD 1 0 0 1000
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_cal_param" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#,
        )
        .unwrap();

        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--hex",
            hex_path.to_str().unwrap(),
            "--a2l-in",
            a2l_in.to_str().unwrap(),
            "--a2l-out",
            a2l_out.to_str().unwrap(),
            "--a2l-strict",
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        run(&cfg).unwrap();

        assert!(hex_path.is_file());
        let synced = fs::read_to_string(&a2l_out).unwrap();
        assert!(synced.contains("ECU_ADDRESS 0x70000504"), "{synced}");
    }

    #[test]
    fn remaps_symbol_targets_across_patch_crc_hash_sign_and_validates_window_and_overlaps() {
        use rustauto_elf::test_support::{
            Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SymbolSpec,
        };
        use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_EXECINSTR};
        use rustauto_image::{decode_ihex, sha256};
        use rustauto_targets::temp_fs::PrivateTempDir;

        let tmp = PrivateTempDir::new("rustauto-image-remap-syms").unwrap();
        let elf_path = tmp.path().join("app.elf");
        let hex_path = tmp.path().join("out.hex");
        let signer_script = tmp.path().join("sign.py");

        fs::write(
            &signer_script,
            "import sys\n_ = sys.stdin.buffer.read()\nsys.stdout.buffer.write(bytes([0x5A]) * 64)\n",
        )
        .unwrap();

        let code = vec![0x22u8; 0x100];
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
        fs::write(&elf_path, b.build()).unwrap();

        // 1. Offset remap +0x20000000 with --range 0xA0000000..0xA0000100 succeeds and creates no stray 0x8000xxxx regions.
        let sign_arg = format!(
            "range=0xA0000000..0xA00000A0,symbol=__app_sig,cmd=python3,arg={},sig-len=64,input=digest,handoff=stdin",
            signer_script.display()
        );
        let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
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
            &sign_arg,
            "--hex",
            hex_path.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        run(&cfg).unwrap();

        let decoded = decode_ihex(&fs::read_to_string(&hex_path).unwrap()).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.regions[0].start, 0xA000_0000);
        assert_eq!(decoded.regions[0].data.len(), 0x100);
        assert_eq!(
            &decoded.regions[0].data[0x10..0x14],
            &[0x01, 0x02, 0x03, 0x04]
        );
        let expected_hash = sha256(&decoded.regions[0].data[0x00..0x80]);
        assert_eq!(&decoded.regions[0].data[0x80..0xA0], &expected_hash);
        assert_eq!(&decoded.regions[0].data[0xA0..0xE0], &[0x5Au8; 64]);

        // 2. Self-overlapping CRC range over remapped __app_crc32 fails without writing output.
        let bad_hex = tmp.path().join("bad_overlap.hex");
        let ParseOutcome::Run(overlap_cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--remap",
            "+0x20000000",
            "--crc",
            "profile=ieee,range=0xA0000000..0xA0000080,symbol=__app_crc32,endian=little",
            "--hex",
            bad_hex.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let overlap_err = run(&overlap_cfg).unwrap_err();
        assert!(
            overlap_err.contains("__app_crc32")
                && overlap_err.contains("0xa000007c..0xa0000080")
                && overlap_err.contains("overlaps CRC input range"),
            "{overlap_err}"
        );
        assert!(!bad_hex.exists());

        // 3. Chained Offset + Range remap relocates wholly-inside symbols and rejects straddling ones.
        let chained_hex = tmp.path().join("chained.hex");
        let ParseOutcome::Run(chained_cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--remap",
            "+0x20000000",
            "--remap",
            "0xA0000080..0xA0000100->0xA0020080",
            "--patch",
            "symbol=__fw_version,bytes=AABBCCDD",
            "--hash",
            "algo=sha256,range=0xA0000000..0xA0000080,symbol=__app_sha256",
            "--hex",
            chained_hex.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        run(&chained_cfg).unwrap();
        let chained_dec = decode_ihex(&fs::read_to_string(&chained_hex).unwrap()).unwrap();
        assert_eq!(chained_dec.regions.len(), 2);
        assert_eq!(chained_dec.regions[0].start, 0xA000_0000);
        assert_eq!(
            &chained_dec.regions[0].data[0x10..0x14],
            &[0xAA, 0xBB, 0xCC, 0xDD]
        );
        assert_eq!(chained_dec.regions[1].start, 0xA002_0080);
        let chained_hash = sha256(&chained_dec.regions[0].data[0x00..0x80]);
        assert_eq!(&chained_dec.regions[1].data[0x00..0x20], &chained_hash);

        let straddle_hex = tmp.path().join("straddle.hex");
        let ParseOutcome::Run(straddle_cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--remap",
            "+0x20000000",
            "--remap",
            "0xA0000080..0xA0000100->0xA0020080",
            "--patch",
            "symbol=__straddle,bytes=01020304",
            "--hex",
            straddle_hex.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let straddle_err = run(&straddle_cfg).unwrap_err();
        assert!(
            straddle_err.contains("__straddle") && straddle_err.contains("straddles remap range"),
            "{straddle_err}"
        );
        assert!(!straddle_hex.exists());
    }

    #[test]
    fn parses_diff_and_verify_subcommand_cli_options() {
        assert_eq!(
            parse_args(&to_vec(&["diff", "--help"])).unwrap(),
            ParseOutcome::DiffHelp
        );
        assert_eq!(
            parse_args(&to_vec(&["verify", "--help"])).unwrap(),
            ParseOutcome::VerifyHelp
        );

        let ParseOutcome::Diff(dcfg) = parse_args(&to_vec(&[
            "diff",
            "a.hex",
            "b.srec",
            "--range",
            "0x80000000..0x80010000",
            "--ignore-range",
            "0x80000100..0x80000200",
            "--ignore-range",
            "0x80000300..=0x80000303",
            "--fill-byte",
            "0xFF",
            "--compare-entry",
            "--json",
        ]))
        .unwrap() else {
            panic!("expected Diff outcome");
        };
        assert_eq!(dcfg.left.format, InputFormat::Ihex);
        assert_eq!(dcfg.right.format, InputFormat::Srec);
        assert_eq!(
            dcfg.window,
            Some(AddressRange::new(0x8000_0000, 0x8001_0000).unwrap())
        );
        assert_eq!(dcfg.ignore_ranges.len(), 2);
        assert_eq!(dcfg.fill_byte, Some(0xFF));
        assert!(dcfg.compare_entry);
        assert!(dcfg.json);

        // diff rejects missing or extra positionals
        assert!(parse_args(&to_vec(&["diff", "only_one.hex"])).is_err());
        assert!(parse_args(&to_vec(&["diff", "a.hex", "b.hex", "c.hex"])).is_err());

        let ParseOutcome::Verify(vcfg) = parse_args(&to_vec(&[
            "verify",
            "release.hex",
            "--manifest",
            "build.json",
            "--elf",
            "app.elf",
            "--remap",
            "+0x20000000",
            "--fill-byte",
            "0xFF",
            "--crc",
            "profile=ieee,range=0x80000000..0x8000FFFC,symbol=__app_crc32",
            "--hash",
            "algo=sha256,range=0x80000000..0x80010000,addr=0x80010000",
            "--verify-sign",
            "range=0x80000000..0x80010000,addr=0x80010020,cmd=verifier,sig-len=64,input=digest,handoff=file",
            "--json",
        ]))
        .unwrap() else {
            panic!("expected Verify outcome");
        };
        assert_eq!(vcfg.inputs.len(), 1);
        assert_eq!(vcfg.elf_paths, vec![PathBuf::from("app.elf")]);
        assert_eq!(vcfg.manifest_path, Some(PathBuf::from("build.json")));
        assert_eq!(vcfg.remaps.len(), 1);
        assert_eq!(vcfg.crc_specs.len(), 1);
        assert_eq!(vcfg.hash_specs.len(), 1);
        assert_eq!(vcfg.sign_specs.len(), 1);
        assert!(vcfg.json);

        // verify without manifest or checks fails
        assert!(parse_args(&to_vec(&["verify", "release.hex"])).is_err());
        assert!(parse_args(&to_vec(&["verify"])).is_err());
    }

    #[test]
    fn apply_verify_manifest_confines_hash_out_and_gates_verify_cmd() {
        use rustauto_targets::temp_fs::PrivateTempDir;

        let tmp = PrivateTempDir::new("rustauto-image-verify-manifest").unwrap();
        let mdir = tmp.path().join("build");
        let digests = mdir.join("digests");
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&digests).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let digest_file = digests.join("fw.sha256");
        fs::write(&digest_file, [0u8; 32]).unwrap();
        let outside_file = outside.join("secret.sha256");
        fs::write(&outside_file, [0u8; 32]).unwrap();

        let manifest_file = mdir.join("manifest.json");
        fs::write(&manifest_file, "{}").unwrap();
        let manifest_root = canonical_manifest_root(&manifest_file).unwrap();

        let ParseOutcome::Verify(mut cfg) = parse_args(&to_vec(&[
            "verify",
            "release.hex",
            "--manifest",
            manifest_file.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Verify outcome");
        };

        // Relative hash sidecar path confined inside manifest_root resolves cleanly.
        let manifest_with_hashes = ImageManifest::parse_json_str(
            r#"{
  "schema_version": 1,
  "image": {
    "hashes": [
      { "algo": "sha256", "range": "0x80000000..0x80000040", "out": "digests/fw.sha256" }
    ]
  }
}"#,
        )
        .unwrap();
        apply_verify_manifest(&mut cfg, &manifest_with_hashes, &manifest_root).unwrap();
        assert_eq!(cfg.hash_specs.len(), 1);
        assert_eq!(
            cfg.hash_specs[0].out_path,
            Some(fs::canonicalize(&digest_file).unwrap())
        );

        // Absolute and parent-traversal hash sidecar paths must be rejected at parse time.
        for (bad_out, expected_err) in [
            (outside_file.display().to_string(), "relative path"),
            (
                "../outside/secret.sha256".to_string(),
                "parent directory traversal",
            ),
        ] {
            let err = ImageManifest::parse_json_str(&format!(
                r#"{{"schema_version":1,"image":{{"hashes":[{{"algo":"sha256","range":"0x80000000..0x80000040","out":"{}"}}]}}}}"#,
                bad_out.replace('\\', "\\\\")
            ))
            .unwrap_err();
            assert!(
                err.contains(expected_err),
                "bad_out={bad_out}: expected '{expected_err}', got '{err}'"
            );
        }

        // Symlinked hash sidecar path escaping manifest_root must be rejected by apply_verify_manifest.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside_file, digests.join("sym.sha256")).unwrap();
            let ParseOutcome::Verify(mut sym_cfg) = parse_args(&to_vec(&[
                "verify",
                "release.hex",
                "--manifest",
                manifest_file.to_str().unwrap(),
            ]))
            .unwrap() else {
                panic!("expected Verify outcome");
            };
            let sym_manifest = ImageManifest::parse_json_str(
                r#"{"schema_version":1,"image":{"hashes":[{"algo":"sha256","range":"0x80000000..0x80000040","out":"digests/sym.sha256"}]}}"#,
            )
            .unwrap();
            let err =
                apply_verify_manifest(&mut sym_cfg, &sym_manifest, &manifest_root).unwrap_err();
            assert!(err.contains("symbolic link"), "{err}");
        }

        // Manifest with a signature lacking verify_cmd must fail closed even when CRCs exist.
        let ParseOutcome::Verify(mut sig_cfg) = parse_args(&to_vec(&[
            "verify",
            "release.hex",
            "--manifest",
            manifest_file.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Verify outcome");
        };
        let manifest_missing_verify_cmd = ImageManifest::parse_json_str(
            r#"{
  "schema_version": 1,
  "image": {
    "crcs": [
      { "profile": "ieee", "range": "0x80000000..0x80000040", "addr": "0x80000040" }
    ],
    "signatures": [
      {
        "range": "0x80000000..0x80000040",
        "addr": "0x80000060",
        "cmd": "signer",
        "sig_len": 64
      }
    ]
  }
}"#,
        )
        .unwrap();
        let err = apply_verify_manifest(&mut sig_cfg, &manifest_missing_verify_cmd, &manifest_root)
            .unwrap_err();
        assert!(err.contains("image.signatures[0]"), "{err}");
        assert!(err.contains("verify_cmd"), "{err}");

        // Manifest with verify_cmd requires explicit --allow-manifest-verifiers opt-in.
        let manifest_with_verify_cmd = ImageManifest::parse_json_str(
            r#"{
  "schema_version": 1,
  "image": {
    "signatures": [
      {
        "range": "0x80000000..0x80000040",
        "addr": "0x80000060",
        "cmd": "signer",
        "verify_cmd": "verifier",
        "verify_args": ["--check"],
        "sig_len": 64
      }
    ]
  }
}"#,
        )
        .unwrap();
        let ParseOutcome::Verify(mut denied_cfg) = parse_args(&to_vec(&[
            "verify",
            "release.hex",
            "--manifest",
            manifest_file.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Verify outcome");
        };
        let err = apply_verify_manifest(&mut denied_cfg, &manifest_with_verify_cmd, &manifest_root)
            .unwrap_err();
        assert!(err.contains("--allow-manifest-verifiers"), "{err}");

        let ParseOutcome::Verify(mut allowed_cfg) = parse_args(&to_vec(&[
            "verify",
            "release.hex",
            "--manifest",
            manifest_file.to_str().unwrap(),
            "--allow-manifest-verifiers",
        ]))
        .unwrap() else {
            panic!("expected Verify outcome");
        };
        apply_verify_manifest(&mut allowed_cfg, &manifest_with_verify_cmd, &manifest_root).unwrap();
        assert_eq!(allowed_cfg.sign_specs.len(), 1);
        assert_eq!(allowed_cfg.sign_specs[0].cmd, "verifier");
    }

    #[cfg(unix)]
    #[test]
    fn write_output_rejects_symlink_targets_and_symlink_parents() {
        use rustauto_targets::temp_fs::PrivateTempDir;
        use std::os::unix::fs::symlink;

        let tmp = PrivateTempDir::new("rustauto-image-write-symlink").unwrap();
        let outside_dir = tmp.path().join("outside");
        let work_dir = tmp.path().join("work");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::create_dir_all(&work_dir).unwrap();

        let canary = outside_dir.join("canary.txt");
        fs::write(&canary, b"ORIGINAL").unwrap();

        // 1. Existing symlink target.
        let link_file = work_dir.join("target.bin");
        symlink(&canary, &link_file).unwrap();
        let err = write_output(&link_file, b"OVERWRITTEN").unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert_eq!(fs::read(&canary).unwrap(), b"ORIGINAL");

        // 2. Dangling symlink target.
        let dangling_target = outside_dir.join("dangling_new.txt");
        let dangling_link = work_dir.join("dangling.bin");
        symlink(&dangling_target, &dangling_link).unwrap();
        let err = write_output(&dangling_link, b"CREATED").unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(!dangling_target.exists());

        // 3. Symlink parent directory (with nested non-existent subdir).
        let link_dir = work_dir.join("linked_dir");
        symlink(&outside_dir, &link_dir).unwrap();
        let nested_out = link_dir.join("sub").join("out.bin");
        let err = write_output(&nested_out, b"ESCAPED").unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(!outside_dir.join("sub").exists());

        // 4. Deterministic bypass attempt via nonexistent/../symlink_file and nonexistent/deep/../../linked_dir/out.bin.
        let bypass_file = work_dir.join("nonexistent").join("..").join("target.bin");
        let err = write_output(&bypass_file, b"BYPASSED").unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert_eq!(fs::read(&canary).unwrap(), b"ORIGINAL");
        assert!(!work_dir.join("nonexistent").exists());

        let bypass_dir = work_dir
            .join("nonexistent")
            .join("deep")
            .join("..")
            .join("..")
            .join("linked_dir")
            .join("sub")
            .join("out.bin");
        let err = write_output(&bypass_dir, b"BYPASSED").unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
        assert!(!outside_dir.join("sub").exists());
        assert!(!work_dir.join("nonexistent").exists());

        // 5. Non-regular files (existing directory and FIFO) must be rejected without blocking or writing.
        let existing_dir = work_dir.join("existing_dir");
        fs::create_dir_all(&existing_dir).unwrap();
        let err = write_output(&existing_dir, b"DIR").unwrap_err();
        assert!(err.contains("non-regular file"), "{err}");

        let fifo_path = work_dir.join("output.fifo");
        let mkfifo_status = process::Command::new("mkfifo")
            .arg(&fifo_path)
            .status()
            .expect("mkfifo should be available on unix");
        assert!(mkfifo_status.success());
        let err = write_output(&fifo_path, b"FIFO").unwrap_err();
        assert!(err.contains("non-regular file"), "{err}");

        // 6. Allowed system prefix symlinks (simulating macOS /var -> /private/var and /tmp -> /private/tmp)
        // permit writing beneath the prefix while still rejecting nested symlinks and the prefix itself.
        let private_var = tmp.path().join("private_var");
        fs::create_dir_all(private_var.join("sub")).unwrap();
        let sys_var_link = tmp.path().join("var_prefix");
        symlink(&private_var, &sys_var_link).unwrap();

        let allowed_out = sys_var_link.join("sub").join("ok.bin");
        let normalized = validate_and_normalize_output_path_with_allowed_prefixes(
            &allowed_out,
            &[sys_var_link.as_path()],
        )
        .unwrap();
        assert_eq!(normalized, allowed_out);

        // The allowed prefix itself must still be rejected as a final output target.
        let err = validate_and_normalize_output_path_with_allowed_prefixes(
            &sys_var_link,
            &[sys_var_link.as_path()],
        )
        .unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");

        // A symlink nested beneath the allowed prefix must still be rejected.
        let nested_link = private_var.join("sub").join("escape.bin");
        symlink(&canary, &nested_link).unwrap();
        let nested_via_prefix = sys_var_link.join("sub").join("escape.bin");
        let err = validate_and_normalize_output_path_with_allowed_prefixes(
            &nested_via_prefix,
            &[sys_var_link.as_path()],
        )
        .unwrap_err();
        assert!(err.contains("symbolic link"), "{err}");
    }

    #[test]
    fn manifest_signatures_require_explicit_opt_in_flag() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
        use rustauto_elf::{EM_TRICORE, ET_EXEC};
        use rustauto_targets::temp_fs::PrivateTempDir;

        let tmp = PrivateTempDir::new("rustauto-image-manifest-sig-optin").unwrap();
        let elf_path = tmp.path().join("app.elf");
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0x11; 64]));
        fs::write(&elf_path, b.build()).unwrap();

        let marker = tmp.path().join("signer_ran.marker");
        let signer_script = tmp.path().join("sign.py");
        fs::write(
            &signer_script,
            format!(
                "import pathlib, sys\npathlib.Path({:?}).write_text('ran')\n_ = sys.stdin.buffer.read()\nsys.stdout.buffer.write(bytes([0x5A]) * 16)\n",
                marker.display().to_string()
            ),
        )
        .unwrap();

        let manifest_path = tmp.path().join("sig.json");
        fs::write(
            &manifest_path,
            format!(
                r#"{{
  "schema_version": 1,
  "image": {{
    "format": "bin",
    "signatures": [
      {{
        "range": "0x80000000..0x80000010",
        "addr": "0x80000010",
        "cmd": "python3",
        "args": ["{}"],
        "sig_len": 16
      }}
    ]
  }}
}}"#,
                signer_script.display().to_string().replace('\\', "\\\\")
            ),
        )
        .unwrap();

        let out_bin = tmp.path().join("out.bin");
        let ParseOutcome::Run(cfg_denied) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--manifest",
            manifest_path.to_str().unwrap(),
            "--bin",
            out_bin.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        let err = run(&cfg_denied).unwrap_err();
        assert!(err.contains("--allow-manifest-signers"), "{err}");
        assert!(
            !marker.exists(),
            "manifest signer must not execute without opt-in"
        );
        assert!(!out_bin.exists());

        let ParseOutcome::Run(cfg_allowed) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--manifest",
            manifest_path.to_str().unwrap(),
            "--allow-manifest-signers",
            "--bin",
            out_bin.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        run(&cfg_allowed).unwrap();
        assert!(marker.exists(), "manifest signer should run with opt-in");
        let written = fs::read(&out_bin).unwrap();
        assert_eq!(&written[0x10..0x20], &[0x5Au8; 16]);
    }

    #[cfg(unix)]
    #[test]
    fn manifest_confinement_rejects_traversal_absolute_and_symlink_paths() {
        use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SymbolSpec};
        use rustauto_elf::{EM_TRICORE, ET_EXEC, SHF_ALLOC};
        use rustauto_targets::temp_fs::PrivateTempDir;
        use std::os::unix::fs::symlink;

        let tmp = PrivateTempDir::new("rustauto-image-manifest-confine").unwrap();
        let outside = tmp.path().join("outside");
        let mdir = tmp.path().join("manifest_dir");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&mdir).unwrap();

        let outside_secret = outside.join("canary_secret.txt");
        fs::write(&outside_secret, b"TOP_SECRET_CANARY_PAYLOAD").unwrap();
        let outside_target = outside.join("canary_target.txt");
        fs::write(&outside_target, b"DO_NOT_MODIFY").unwrap();
        let outside_a2l = outside.join("outside.a2l");
        fs::write(
            &outside_a2l,
            "/begin PROJECT P \"\"\n/begin MODULE M \"\"\n/end MODULE\n/end PROJECT\n",
        )
        .unwrap();

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let data_idx = b.add_text_section(".data", 0x7000_0500, SHF_ALLOC, &[0u8; 16]);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0x11; 64]))
            .add_symbol(SymbolSpec::typed(
                "g_cal_param",
                0x7000_0504,
                4,
                0x11,
                data_idx,
            ));
        let elf_path = tmp.path().join("app.elf");
        fs::write(&elf_path, b.build()).unwrap();

        // Create symlinks inside manifest_dir pointing outside.
        symlink(&outside_secret, mdir.join("link_patch.bin")).unwrap();
        symlink(&outside_target, mdir.join("link_hash.out")).unwrap();
        symlink(&outside, mdir.join("link_out_dir")).unwrap();
        symlink(&outside_a2l, mdir.join("link_in.a2l")).unwrap();
        symlink(&outside_target, mdir.join("link_out.a2l")).unwrap();

        let valid_a2l = mdir.join("cal").join("ecu.a2l");
        fs::create_dir_all(valid_a2l.parent().unwrap()).unwrap();
        fs::write(
            &valid_a2l,
            r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT CalParam ""
      ULONG NO_COMPU_METHOD 1 0 0 1000
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_cal_param" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#,
        )
        .unwrap();

        let cases = [
            (
                "traversal_patch",
                r#"{"image":{"format":"bin","patches":[{"addr":"0x80000020","file":"../outside/canary_secret.txt"}]}}"#.to_string(),
                "parent directory traversal",
            ),
            (
                "absolute_hash_out",
                format!(
                    r#"{{"image":{{"format":"bin","hashes":[{{"algo":"sha256","range":"0x80000000..0x80000010","out":"{}"}}]}}}}"#,
                    outside_target.display()
                ),
                "relative path",
            ),
            (
                "symlink_patch",
                r#"{"image":{"format":"bin","patches":[{"addr":"0x80000020","file":"link_patch.bin"}]}}"#.to_string(),
                "symbolic link",
            ),
            (
                "symlink_hash_target",
                r#"{"image":{"format":"bin","hashes":[{"algo":"sha256","range":"0x80000000..0x80000010","out":"link_hash.out"}]}}"#.to_string(),
                "symbolic link",
            ),
            (
                "symlink_hash_parent",
                r#"{"image":{"format":"bin","hashes":[{"algo":"sha256","range":"0x80000000..0x80000010","out":"link_out_dir/new.sha256"}]}}"#.to_string(),
                "symbolic link",
            ),
            (
                "symlink_a2l_in",
                r#"{"image":{"format":"bin","a2l":{"input":"link_in.a2l","output":"build/out.a2l"}}}"#.to_string(),
                "symbolic link",
            ),
            (
                "symlink_a2l_out",
                r#"{"image":{"format":"bin","a2l":{"input":"cal/ecu.a2l","output":"link_out.a2l"}}}"#.to_string(),
                "symbolic link",
            ),
            (
                "symlink_a2l_out_parent",
                r#"{"image":{"format":"bin","a2l":{"input":"cal/ecu.a2l","output":"link_out_dir/synced.a2l"}}}"#.to_string(),
                "symbolic link",
            ),
        ];

        for (name, manifest_json, expected_err) in cases {
            let mpath = mdir.join(format!("{name}.json"));
            fs::write(&mpath, manifest_json).unwrap();
            let bin_out = tmp.path().join(format!("{name}.bin"));
            let ParseOutcome::Run(cfg) = parse_args(&to_vec(&[
                elf_path.to_str().unwrap(),
                "--manifest",
                mpath.to_str().unwrap(),
                "--bin",
                bin_out.to_str().unwrap(),
            ]))
            .unwrap() else {
                panic!("expected Run outcome");
            };
            let err = run(&cfg).unwrap_err();
            assert!(
                err.contains(expected_err),
                "case={name}: expected '{expected_err}', got '{err}'"
            );
            assert!(!bin_out.exists(), "case={name} must not write output bin");
        }

        // Outside files must remain untouched.
        assert_eq!(fs::read(&outside_target).unwrap(), b"DO_NOT_MODIFY");
        assert!(!outside.join("new.sha256").exists());
        assert!(!outside.join("synced.a2l").exists());

        // Valid relative paths inside manifest_dir (including nested new dirs) succeed.
        fs::write(mdir.join("hdr.bin"), [0xDE, 0xAD, 0xBE, 0xEF]).unwrap();
        let ok_manifest = mdir.join("ok.json");
        fs::write(
            &ok_manifest,
            r#"{
  "schema_version": 1,
  "image": {
    "format": "bin",
    "patches": [{"addr": "0x80000004", "file": "hdr.bin"}],
    "hashes": [{"algo": "sha256", "range": "0x80000000..0x80000010", "out": "nested/out/fw.sha256"}],
    "a2l": {"input": "cal/ecu.a2l", "output": "nested/a2l/ecu_synced.a2l"}
  }
}"#,
        )
        .unwrap();
        let ok_bin = tmp.path().join("ok.bin");
        let ParseOutcome::Run(ok_cfg) = parse_args(&to_vec(&[
            elf_path.to_str().unwrap(),
            "--manifest",
            ok_manifest.to_str().unwrap(),
            "--bin",
            ok_bin.to_str().unwrap(),
        ]))
        .unwrap() else {
            panic!("expected Run outcome");
        };
        run(&ok_cfg).unwrap();
        let bin_bytes = fs::read(&ok_bin).unwrap();
        assert_eq!(&bin_bytes[4..8], &[0xDE, 0xAD, 0xBE, 0xEF]);
        assert!(mdir.join("nested/out/fw.sha256").is_file());
        let synced_a2l = fs::read_to_string(mdir.join("nested/a2l/ecu_synced.a2l")).unwrap();
        assert!(
            synced_a2l.contains("ECU_ADDRESS 0x70000504"),
            "{synced_a2l}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_planned_output_path_canonicalizes_symlinks_before_parent_dir() {
        use rustauto_targets::temp_fs::PrivateTempDir;
        use std::os::unix::fs::symlink;

        let tmp = PrivateTempDir::new("rustauto-image-resolve-path").unwrap();
        let real_parent = tmp.path().join("real").join("nested");
        let real_src = real_parent.join("src");
        fs::create_dir_all(&real_src).unwrap();

        let root_a2l = real_src.join("root.a2l");
        let child_a2l = real_src.join("child.a2l");
        fs::write(&root_a2l, "root").unwrap();
        fs::write(&child_a2l, "child").unwrap();

        let work_dir = tmp.path().join("work");
        fs::create_dir_all(&work_dir).unwrap();
        let link_to_src = work_dir.join("link_to_src");
        symlink(&real_src, &link_to_src).unwrap();

        // Resolving `work/link_to_src/../src/root.a2l` must resolve `link_to_src`
        // to `real/nested/src` before applying `..`, yielding `real/nested/src/root.a2l`
        // rather than lexically collapsing to `work/src/root.a2l`.
        let via_symlink_existing = link_to_src.join("..").join("src").join("root.a2l");
        let resolved_existing = resolve_planned_output_path(&via_symlink_existing).unwrap();
        assert_eq!(resolved_existing, fs::canonicalize(&root_a2l).unwrap());

        // Non-existent leaf under the same symlink + `..` prefix must also resolve
        // under `real/nested/out/new.a2l`.
        let via_symlink_new = link_to_src.join("..").join("out").join("new.a2l");
        let resolved_new = resolve_planned_output_path(&via_symlink_new).unwrap();
        assert_eq!(
            resolved_new,
            fs::canonicalize(&real_parent)
                .unwrap()
                .join("out")
                .join("new.a2l")
        );

        // A dangling symlink followed by `..` must be rejected rather than lexically collapsed.
        let dangling = work_dir.join("dangling_link");
        symlink(tmp.path().join("does_not_exist"), &dangling).unwrap();
        let dangling_err = resolve_planned_output_path(&dangling.join("..").join("out.a2l"))
            .expect_err("expected dangling symlink error");
        assert!(
            dangling_err.contains("dangling symbolic link"),
            "unexpected error: {dangling_err}"
        );

        // `plan_a2l_writes` must reject writing through `work/link_to_src/../src/root.a2l`
        // when mirroring a multi-file include graph because it resolves to the input file.
        let err = plan_a2l_writes(
            &root_a2l,
            &via_symlink_existing,
            vec![
                rustauto_a2l::A2lFileSyncOutput {
                    path: root_a2l.clone(),
                    content: "root-out".to_string(),
                    modified: true,
                },
                rustauto_a2l::A2lFileSyncOutput {
                    path: child_a2l.clone(),
                    content: "child-out".to_string(),
                    modified: true,
                },
            ],
        )
        .err()
        .expect("expected input collision error through symlink + '..'");
        assert!(
            err.contains("refusing to overwrite A2L input file"),
            "unexpected error: {err}"
        );
    }
}
