//! Zero-dependency JSON manifest parser for `scripts/rlink-to-ld.py --manifest` handoff.
//!
//! Consumes the structured JSON manifest produced by `rlink-to-ld.py` (using
//! [`rustauto_targets::json`]) to configure output format, S-Record variant,
//! Flash gap fill, and post-link application CRC-32 settings without duplicating CLI flags.

use crate::{
    AddressRange, Crc32Profile, CrcEndianness, CrcProfile, HashAlgo, RemapSpec, SignHandoff,
    SignInputMode, SrecVariant, parse_hex_bytes, parse_i64_offset, parse_u8_byte, parse_u32_addr,
};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Target flash image output format declared in a manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Hex,
    Srec,
    Bin,
}

impl ImageFormat {
    /// Parse a manifest format name (`hex`, `srec`, `bin`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hex" | "ihex" | "hexadecimal" => Ok(Self::Hex),
            "srec" | "stype" | "srecord" | "mot" => Ok(Self::Srec),
            "bin" | "binary" => Ok(Self::Bin),
            other => Err(format!(
                "unsupported manifest image format '{other}' (expected: hex, srec, or bin)"
            )),
        }
    }

    /// Default file extension for this output format.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Srec => "srec",
            Self::Bin => "bin",
        }
    }
}

/// Post-link CRC-32 settings decoded from a legacy manifest `image.crc` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestCrc {
    pub range: AddressRange,
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub profile: Crc32Profile,
    pub endianness: CrcEndianness,
}

/// Post-link CRC-32 or CRC-16 block decoded from a manifest `image.crcs` array entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestCrcBlock {
    pub range: AddressRange,
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub profile: CrcProfile,
    pub endianness: CrcEndianness,
    pub fill_byte: Option<u8>,
}

/// Constant/header patch payload declared in a manifest `image.patches` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestPatchData {
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// Explicit constant/header patch decoded from a manifest `image.patches` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestPatch {
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub data: ManifestPatchData,
}

/// Cryptographic hash block decoded from a manifest `image.hashes` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestHash {
    pub algo: HashAlgo,
    pub range: AddressRange,
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub out_path: Option<PathBuf>,
    pub fill_byte: Option<u8>,
}

/// External signer block decoded from a manifest `image.signatures` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestSignature {
    pub range: AddressRange,
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub cmd: String,
    pub args: Vec<String>,
    pub verify_cmd: Option<String>,
    pub verify_args: Vec<String>,
    pub sig_len: usize,
    pub input_mode: SignInputMode,
    pub handoff: SignHandoff,
    pub fill_byte: Option<u8>,
}

/// Optional ASAP2 (`.a2l`) calibration sync settings decoded from a manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestA2l {
    pub input: PathBuf,
    pub output: PathBuf,
    pub sync_types: bool,
    pub strict: bool,
}

/// Post-link flash image settings decoded from an `rlink-to-ld.py` or custom JSON manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageManifest {
    pub format: Option<ImageFormat>,
    pub srec_variant: Option<SrecVariant>,
    pub fill_byte: Option<u8>,
    pub gap_fills: Vec<AddressRange>,
    pub crc: Option<ManifestCrc>,
    pub crcs: Vec<ManifestCrcBlock>,
    pub remaps: Vec<RemapSpec>,
    pub align: Option<u32>,
    pub patches: Vec<ManifestPatch>,
    pub hashes: Vec<ManifestHash>,
    pub signatures: Vec<ManifestSignature>,
    pub a2l: Option<ManifestA2l>,
}

impl ImageManifest {
    /// Load and validate a JSON manifest from disk.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("failed to read manifest {}: {e}", path.display()))?;
        Self::parse_json_str(&text).map_err(|e| format!("invalid manifest {}: {e}", path.display()))
    }

    /// Parse and validate a JSON manifest string.
    pub fn parse_json_str(input: &str) -> Result<Self, String> {
        let root = parse_json(input).map_err(|e| format!("JSON parse error: {e}"))?;
        let obj = root
            .as_object()
            .ok_or_else(|| format!("expected JSON object at root, found {}", root.type_name()))?;

        if let Some(ver) = obj.get("schema_version") {
            let v = ver.as_i64().ok_or_else(|| {
                format!(
                    "manifest 'schema_version' must be an integer, found {}",
                    ver.type_name()
                )
            })?;
            if v != 1 {
                return Err(format!(
                    "unsupported manifest schema_version {v} (expected 1)"
                ));
            }
        }

        let image_obj = match obj.get("image") {
            Some(val) => val.as_object().ok_or_else(|| {
                format!(
                    "manifest 'image' must be an object, found {}",
                    val.type_name()
                )
            })?,
            None => return Err("manifest missing required 'image' object".to_string()),
        };

        parse_image_section(image_obj)
    }
}

fn parse_image_section(image: &BTreeMap<String, JsonValue>) -> Result<ImageManifest, String> {
    let format = match image.get("format") {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest 'image.format' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            Some(ImageFormat::parse(s)?)
        }
    };

    let srec_variant = match image.get("srec_variant") {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest 'image.srec_variant' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            Some(SrecVariant::parse(s)?)
        }
    };

    let fill_byte = match image.get("fill_byte") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(s)) => Some(parse_u8_byte(s)?),
        Some(JsonValue::Number(n)) => {
            let b = u8::try_from(*n).map_err(|_| {
                format!("manifest 'image.fill_byte' integer {n} out of range (expected 0..=255)")
            })?;
            Some(b)
        }
        Some(other) => {
            return Err(format!(
                "manifest 'image.fill_byte' must be a hex string, integer, or null, found {}",
                other.type_name()
            ));
        }
    };

    let mut gap_fills = Vec::new();
    match image.get("gap_fills") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.gap_fills' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                let range_str = item.as_str().ok_or_else(|| {
                    format!(
                        "manifest 'image.gap_fills[{idx}]' must be a string, found {}",
                        item.type_name()
                    )
                })?;
                gap_fills.push(AddressRange::parse(range_str)?);
            }
        }
    }

    let crc = match image.get("crc") {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let crc_obj = val.as_object().ok_or_else(|| {
                format!(
                    "manifest 'image.crc' must be an object or null, found {}",
                    val.type_name()
                )
            })?;
            Some(parse_crc_section(crc_obj)?)
        }
    };

    let mut crcs = Vec::new();
    match image.get("crcs") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.crcs' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                let obj = item.as_object().ok_or_else(|| {
                    format!(
                        "manifest 'image.crcs[{idx}]' must be an object, found {}",
                        item.type_name()
                    )
                })?;
                crcs.push(parse_crc_block_section(obj, idx)?);
            }
        }
    }

    let mut remaps = Vec::new();
    match image.get("remaps") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.remaps' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                remaps.push(parse_remap_entry(item, idx)?);
            }
        }
    }

    let align = match image.get("align") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(s)) => {
            let v = parse_u32_addr(s)?;
            if v == 0 || !v.is_power_of_two() {
                return Err(format!(
                    "manifest 'image.align' value {v} must be a non-zero power of two"
                ));
            }
            Some(v)
        }
        Some(JsonValue::Number(n)) => {
            let v = u32::try_from(*n)
                .map_err(|_| format!("manifest 'image.align' integer {n} out of 32-bit range"))?;
            if v == 0 || !v.is_power_of_two() {
                return Err(format!(
                    "manifest 'image.align' value {v} must be a non-zero power of two"
                ));
            }
            Some(v)
        }
        Some(other) => {
            return Err(format!(
                "manifest 'image.align' must be an integer, hex string, or null, found {}",
                other.type_name()
            ));
        }
    };

    let mut patches = Vec::new();
    match image.get("patches") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.patches' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                let obj = item.as_object().ok_or_else(|| {
                    format!(
                        "manifest 'image.patches[{idx}]' must be an object, found {}",
                        item.type_name()
                    )
                })?;
                patches.push(parse_patch_entry(obj, idx)?);
            }
        }
    }

    let mut hashes = Vec::new();
    match image.get("hashes") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.hashes' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                let obj = item.as_object().ok_or_else(|| {
                    format!(
                        "manifest 'image.hashes[{idx}]' must be an object, found {}",
                        item.type_name()
                    )
                })?;
                hashes.push(parse_hash_entry(obj, idx)?);
            }
        }
    }

    let mut signatures = Vec::new();
    match image.get("signatures") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest 'image.signatures' must be an array, found {}",
                    val.type_name()
                )
            })?;
            for (idx, item) in arr.iter().enumerate() {
                let obj = item.as_object().ok_or_else(|| {
                    format!(
                        "manifest 'image.signatures[{idx}]' must be an object, found {}",
                        item.type_name()
                    )
                })?;
                signatures.push(parse_signature_entry(obj, idx)?);
            }
        }
    }

    let a2l = match image.get("a2l") {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let a2l_obj = val.as_object().ok_or_else(|| {
                format!(
                    "manifest 'image.a2l' must be an object or null, found {}",
                    val.type_name()
                )
            })?;
            Some(parse_a2l_section(a2l_obj)?)
        }
    };

    Ok(ImageManifest {
        format,
        srec_variant,
        fill_byte,
        gap_fills,
        crc,
        crcs,
        remaps,
        align,
        patches,
        hashes,
        signatures,
        a2l,
    })
}

fn parse_manifest_relative_path(raw: &str, field_path: &str) -> Result<PathBuf, String> {
    if raw.trim().is_empty() {
        return Err(format!("manifest '{field_path}' must not be empty"));
    }
    if raw.contains('\0') {
        return Err(format!(
            "manifest '{field_path}' must not contain NUL bytes"
        ));
    }
    let bytes = raw.as_bytes();
    let has_windows_drive_prefix =
        bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let path = Path::new(raw);
    if path.is_absolute()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || has_windows_drive_prefix
    {
        return Err(format!(
            "manifest '{field_path}' must be a relative path within the manifest directory"
        ));
    }
    if raw.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(format!(
            "manifest '{field_path}' must not contain parent directory traversal ('..')"
        ));
    }

    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "manifest '{field_path}' must be a relative path within the manifest directory"
                ));
            }
            Component::ParentDir => {
                return Err(format!(
                    "manifest '{field_path}' must not contain parent directory traversal ('..')"
                ));
            }
            Component::CurDir => {}
            Component::Normal(_) => {
                has_normal = true;
            }
        }
    }

    if !has_normal {
        return Err(format!(
            "manifest '{field_path}' must name a file within the manifest directory"
        ));
    }

    Ok(PathBuf::from(raw))
}

fn parse_a2l_section(a2l: &BTreeMap<String, JsonValue>) -> Result<ManifestA2l, String> {
    let input_val = a2l
        .get("input")
        .ok_or_else(|| "manifest 'image.a2l' missing required 'input' field".to_string())?;
    let input_str = input_val.as_str().ok_or_else(|| {
        format!(
            "manifest 'image.a2l.input' must be a string, found {}",
            input_val.type_name()
        )
    })?;
    let input = parse_manifest_relative_path(input_str, "image.a2l.input")?;

    let output_val = a2l
        .get("output")
        .ok_or_else(|| "manifest 'image.a2l' missing required 'output' field".to_string())?;
    let output_str = output_val.as_str().ok_or_else(|| {
        format!(
            "manifest 'image.a2l.output' must be a string, found {}",
            output_val.type_name()
        )
    })?;
    let output = parse_manifest_relative_path(output_str, "image.a2l.output")?;

    let sync_types = match a2l.get("sync_types") {
        None | Some(JsonValue::Null) => false,
        Some(val) => val.as_bool().ok_or_else(|| {
            format!(
                "manifest 'image.a2l.sync_types' must be a boolean or null, found {}",
                val.type_name()
            )
        })?,
    };

    let strict = match a2l.get("strict") {
        None | Some(JsonValue::Null) => false,
        Some(val) => val.as_bool().ok_or_else(|| {
            format!(
                "manifest 'image.a2l.strict' must be a boolean or null, found {}",
                val.type_name()
            )
        })?,
    };

    Ok(ManifestA2l {
        input,
        output,
        sync_types,
        strict,
    })
}

fn parse_crc_section(crc: &BTreeMap<String, JsonValue>) -> Result<ManifestCrc, String> {
    let range_val = crc
        .get("range")
        .ok_or_else(|| "manifest 'image.crc' missing required 'range' field".to_string())?;
    let range_str = range_val.as_str().ok_or_else(|| {
        format!(
            "manifest 'image.crc.range' must be a string, found {}",
            range_val.type_name()
        )
    })?;
    let range = AddressRange::parse(range_str)?;

    let addr = match crc.get("addr") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(s)) => Some(parse_u32_addr(s)?),
        Some(JsonValue::Number(n)) => {
            let a = u32::try_from(*n).map_err(|_| {
                format!("manifest 'image.crc.addr' integer {n} out of 32-bit range")
            })?;
            Some(a)
        }
        Some(other) => {
            return Err(format!(
                "manifest 'image.crc.addr' must be a string, integer, or null, found {}",
                other.type_name()
            ));
        }
    };

    let symbol = match crc.get("symbol") {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest 'image.crc.symbol' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            if s.trim().is_empty() {
                return Err("manifest 'image.crc.symbol' must not be empty".to_string());
            }
            Some(s.to_string())
        }
    };

    if addr.is_some() && symbol.is_some() {
        return Err("manifest 'image.crc' cannot specify both 'addr' and 'symbol'".to_string());
    }
    if addr.is_none() && symbol.is_none() {
        return Err("manifest 'image.crc' requires either 'addr' or 'symbol'".to_string());
    }

    let profile = match crc.get("algo") {
        None | Some(JsonValue::Null) => Crc32Profile::Ieee,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest 'image.crc.algo' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            Crc32Profile::parse(s)?
        }
    };

    let endianness = match crc.get("endian") {
        None | Some(JsonValue::Null) => CrcEndianness::Little,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest 'image.crc.endian' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            CrcEndianness::parse(s)?
        }
    };

    Ok(ManifestCrc {
        range,
        addr,
        symbol,
        profile,
        endianness,
    })
}

fn parse_optional_addr(
    obj: &BTreeMap<String, JsonValue>,
    key: &str,
    field_path: &str,
) -> Result<Option<u32>, String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(s)) => Ok(Some(parse_u32_addr(s)?)),
        Some(JsonValue::Number(n)) => {
            let a = u32::try_from(*n)
                .map_err(|_| format!("manifest '{field_path}' integer {n} out of 32-bit range"))?;
            Ok(Some(a))
        }
        Some(other) => Err(format!(
            "manifest '{field_path}' must be a string, integer, or null, found {}",
            other.type_name()
        )),
    }
}

fn parse_optional_symbol(
    obj: &BTreeMap<String, JsonValue>,
    field_path: &str,
) -> Result<Option<String>, String> {
    match obj.get("symbol") {
        None | Some(JsonValue::Null) => Ok(None),
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{field_path}' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            if s.trim().is_empty() {
                return Err(format!("manifest '{field_path}' must not be empty"));
            }
            Ok(Some(s.to_string()))
        }
    }
}

fn parse_optional_fill_byte(
    obj: &BTreeMap<String, JsonValue>,
    field_path: &str,
) -> Result<Option<u8>, String> {
    let val = obj.get("fill_byte").or_else(|| obj.get("fill"));
    match val {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(s)) => Ok(Some(parse_u8_byte(s)?)),
        Some(JsonValue::Number(n)) => {
            let b = u8::try_from(*n).map_err(|_| {
                format!("manifest '{field_path}' integer {n} out of range (expected 0..=255)")
            })?;
            Ok(Some(b))
        }
        Some(other) => Err(format!(
            "manifest '{field_path}' must be a hex string, integer, or null, found {}",
            other.type_name()
        )),
    }
}

fn parse_crc_block_section(
    crc: &BTreeMap<String, JsonValue>,
    idx: usize,
) -> Result<ManifestCrcBlock, String> {
    let prefix = format!("image.crcs[{idx}]");
    let range_val = crc
        .get("range")
        .ok_or_else(|| format!("manifest '{prefix}' missing required 'range' field"))?;
    let range_str = range_val.as_str().ok_or_else(|| {
        format!(
            "manifest '{prefix}.range' must be a string, found {}",
            range_val.type_name()
        )
    })?;
    let range = AddressRange::parse(range_str)?;

    let addr = parse_optional_addr(crc, "addr", &format!("{prefix}.addr"))?;
    let symbol = parse_optional_symbol(crc, &format!("{prefix}.symbol"))?;
    if addr.is_some() && symbol.is_some() {
        return Err(format!(
            "manifest '{prefix}' cannot specify both 'addr' and 'symbol'"
        ));
    }
    if addr.is_none() && symbol.is_none() {
        return Err(format!(
            "manifest '{prefix}' requires either 'addr' or 'symbol'"
        ));
    }

    let profile_val = crc.get("profile").or_else(|| crc.get("algo"));
    let profile = match profile_val {
        None | Some(JsonValue::Null) => CrcProfile::default(),
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.profile' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            CrcProfile::parse(s)?
        }
    };

    let endianness = match crc.get("endian").or_else(|| crc.get("endianness")) {
        None | Some(JsonValue::Null) => CrcEndianness::Little,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.endian' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            CrcEndianness::parse(s)?
        }
    };

    let fill_byte = parse_optional_fill_byte(crc, &format!("{prefix}.fill_byte"))?;

    Ok(ManifestCrcBlock {
        range,
        addr,
        symbol,
        profile,
        endianness,
        fill_byte,
    })
}

fn parse_remap_entry(val: &JsonValue, idx: usize) -> Result<RemapSpec, String> {
    let prefix = format!("image.remaps[{idx}]");
    match val {
        JsonValue::String(s) => RemapSpec::parse(s),
        JsonValue::Object(obj) => {
            let offset = match obj.get("offset").or_else(|| obj.get("delta")) {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::String(s)) => Some(parse_i64_offset(s)?),
                Some(JsonValue::Number(n)) => Some(*n),
                Some(other) => {
                    return Err(format!(
                        "manifest '{prefix}.offset' must be an integer or string, found {}",
                        other.type_name()
                    ));
                }
            };
            let range = match obj.get("range").or_else(|| obj.get("source")) {
                None | Some(JsonValue::Null) => None,
                Some(v) => {
                    let s = v.as_str().ok_or_else(|| {
                        format!(
                            "manifest '{prefix}.range' must be a string, found {}",
                            v.type_name()
                        )
                    })?;
                    Some(AddressRange::parse(s)?)
                }
            };
            let target = match obj.get("target").or_else(|| obj.get("target_base")) {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::String(s)) => Some(parse_u32_addr(s)?),
                Some(JsonValue::Number(n)) => {
                    let a = u32::try_from(*n).map_err(|_| {
                        format!("manifest '{prefix}.target' integer {n} out of 32-bit range")
                    })?;
                    Some(a)
                }
                Some(other) => {
                    return Err(format!(
                        "manifest '{prefix}.target' must be a string or integer, found {}",
                        other.type_name()
                    ));
                }
            };

            if offset.is_some() && (range.is_some() || target.is_some()) {
                return Err(format!(
                    "manifest '{prefix}' cannot combine 'offset' with 'range'/'target'"
                ));
            }
            if let Some(delta) = offset {
                return Ok(RemapSpec::Offset { delta });
            }
            match (range, target) {
                (Some(source), Some(target_base)) => Ok(RemapSpec::Range {
                    source,
                    target_base,
                }),
                _ => Err(format!(
                    "manifest '{prefix}' requires either 'offset' or both 'range' and 'target'"
                )),
            }
        }
        other => Err(format!(
            "manifest '{prefix}' must be a string or object, found {}",
            other.type_name()
        )),
    }
}

fn parse_patch_entry(
    obj: &BTreeMap<String, JsonValue>,
    idx: usize,
) -> Result<ManifestPatch, String> {
    let prefix = format!("image.patches[{idx}]");
    let addr = parse_optional_addr(obj, "addr", &format!("{prefix}.addr"))?;
    let symbol = parse_optional_symbol(obj, &format!("{prefix}.symbol"))?;
    if addr.is_some() && symbol.is_some() {
        return Err(format!(
            "manifest '{prefix}' cannot specify both 'addr' and 'symbol'"
        ));
    }
    if addr.is_none() && symbol.is_none() {
        return Err(format!(
            "manifest '{prefix}' requires either 'addr' or 'symbol'"
        ));
    }

    let bytes_val = obj.get("bytes").or_else(|| obj.get("hex"));
    let file_val = obj.get("file");
    let data = match (bytes_val, file_val) {
        (Some(JsonValue::Null) | None, Some(JsonValue::Null) | None) => {
            return Err(format!(
                "manifest '{prefix}' requires either 'bytes' or 'file'"
            ));
        }
        (Some(b), Some(f)) if !matches!(b, JsonValue::Null) && !matches!(f, JsonValue::Null) => {
            return Err(format!(
                "manifest '{prefix}' cannot specify both 'bytes' and 'file'"
            ));
        }
        (Some(b), _) if !matches!(b, JsonValue::Null) => {
            let s = b.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.bytes' must be a hex string, found {}",
                    b.type_name()
                )
            })?;
            ManifestPatchData::Bytes(parse_hex_bytes(s)?)
        }
        (_, Some(f)) => {
            let s = f.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.file' must be a string path, found {}",
                    f.type_name()
                )
            })?;
            let path = parse_manifest_relative_path(s, &format!("{prefix}.file"))?;
            ManifestPatchData::File(path)
        }
        _ => unreachable!(),
    };

    Ok(ManifestPatch { addr, symbol, data })
}

fn parse_hash_entry(obj: &BTreeMap<String, JsonValue>, idx: usize) -> Result<ManifestHash, String> {
    let prefix = format!("image.hashes[{idx}]");
    let algo = match obj.get("algo") {
        None | Some(JsonValue::Null) => HashAlgo::Sha256,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.algo' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            HashAlgo::parse(s)?
        }
    };

    let range_val = obj
        .get("range")
        .ok_or_else(|| format!("manifest '{prefix}' missing required 'range' field"))?;
    let range_str = range_val.as_str().ok_or_else(|| {
        format!(
            "manifest '{prefix}.range' must be a string, found {}",
            range_val.type_name()
        )
    })?;
    let range = AddressRange::parse(range_str)?;

    let addr = parse_optional_addr(obj, "addr", &format!("{prefix}.addr"))?;
    let symbol = parse_optional_symbol(obj, &format!("{prefix}.symbol"))?;
    if addr.is_some() && symbol.is_some() {
        return Err(format!(
            "manifest '{prefix}' cannot specify both 'addr' and 'symbol'"
        ));
    }

    let out_path = match obj.get("out").or_else(|| obj.get("file")) {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.out' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            Some(parse_manifest_relative_path(s, &format!("{prefix}.out"))?)
        }
    };

    if addr.is_none() && symbol.is_none() && out_path.is_none() {
        return Err(format!(
            "manifest '{prefix}' requires at least one of 'addr', 'symbol', or 'out'"
        ));
    }

    let fill_byte = parse_optional_fill_byte(obj, &format!("{prefix}.fill_byte"))?;

    Ok(ManifestHash {
        algo,
        range,
        addr,
        symbol,
        out_path,
        fill_byte,
    })
}

fn parse_signature_entry(
    obj: &BTreeMap<String, JsonValue>,
    idx: usize,
) -> Result<ManifestSignature, String> {
    let prefix = format!("image.signatures[{idx}]");
    let range_val = obj
        .get("range")
        .ok_or_else(|| format!("manifest '{prefix}' missing required 'range' field"))?;
    let range_str = range_val.as_str().ok_or_else(|| {
        format!(
            "manifest '{prefix}.range' must be a string, found {}",
            range_val.type_name()
        )
    })?;
    let range = AddressRange::parse(range_str)?;

    let addr = parse_optional_addr(obj, "addr", &format!("{prefix}.addr"))?;
    let symbol = parse_optional_symbol(obj, &format!("{prefix}.symbol"))?;
    if addr.is_some() && symbol.is_some() {
        return Err(format!(
            "manifest '{prefix}' cannot specify both 'addr' and 'symbol'"
        ));
    }
    if addr.is_none() && symbol.is_none() {
        return Err(format!(
            "manifest '{prefix}' requires either 'addr' or 'symbol'"
        ));
    }

    let cmd_val = obj
        .get("cmd")
        .ok_or_else(|| format!("manifest '{prefix}' missing required 'cmd' field"))?;
    let cmd_str = cmd_val.as_str().ok_or_else(|| {
        format!(
            "manifest '{prefix}.cmd' must be a string, found {}",
            cmd_val.type_name()
        )
    })?;
    if cmd_str.trim().is_empty() {
        return Err(format!("manifest '{prefix}.cmd' must not be empty"));
    }
    if cmd_str.contains('\0') {
        return Err(format!(
            "manifest '{prefix}.cmd' must not contain NUL bytes"
        ));
    }

    let mut args = Vec::new();
    match obj.get("args") {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.args' must be an array of strings, found {}",
                    val.type_name()
                )
            })?;
            for (arg_idx, item) in arr.iter().enumerate() {
                let s = item.as_str().ok_or_else(|| {
                    format!(
                        "manifest '{prefix}.args[{arg_idx}]' must be a string, found {}",
                        item.type_name()
                    )
                })?;
                if s.contains('\0') {
                    return Err(format!(
                        "manifest '{prefix}.args[{arg_idx}]' must not contain NUL bytes"
                    ));
                }
                args.push(s.to_string());
            }
        }
    }

    let sig_len_val = obj
        .get("sig_len")
        .or_else(|| obj.get("sig-len"))
        .or_else(|| obj.get("len"))
        .ok_or_else(|| format!("manifest '{prefix}' missing required 'sig_len' field"))?;
    let sig_len_u32 = match sig_len_val {
        JsonValue::Number(n) => u32::try_from(*n)
            .map_err(|_| format!("manifest '{prefix}.sig_len' integer {n} out of range"))?,
        JsonValue::String(s) => parse_u32_addr(s)?,
        other => {
            return Err(format!(
                "manifest '{prefix}.sig_len' must be an integer or hex string, found {}",
                other.type_name()
            ));
        }
    };
    if sig_len_u32 == 0 {
        return Err(format!("manifest '{prefix}.sig_len' must be > 0"));
    }
    let sig_len = usize::try_from(sig_len_u32)
        .map_err(|_| format!("manifest '{prefix}.sig_len' exceeds host usize"))?;

    let input_mode = match obj.get("input").or_else(|| obj.get("mode")) {
        None | Some(JsonValue::Null) => SignInputMode::Digest,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.input' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            SignInputMode::parse(s)?
        }
    };

    let handoff = match obj.get("handoff") {
        None | Some(JsonValue::Null) => SignHandoff::Stdin,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.handoff' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            SignHandoff::parse(s)?
        }
    };

    let verify_cmd = match obj.get("verify_cmd").or_else(|| obj.get("verify-cmd")) {
        None | Some(JsonValue::Null) => None,
        Some(val) => {
            let s = val.as_str().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.verify_cmd' must be a string or null, found {}",
                    val.type_name()
                )
            })?;
            if s.trim().is_empty() {
                return Err(format!("manifest '{prefix}.verify_cmd' must not be empty"));
            }
            if s.contains('\0') {
                return Err(format!(
                    "manifest '{prefix}.verify_cmd' must not contain NUL bytes"
                ));
            }
            Some(s.to_string())
        }
    };

    let mut verify_args = Vec::new();
    match obj.get("verify_args").or_else(|| obj.get("verify-args")) {
        None | Some(JsonValue::Null) => {}
        Some(val) => {
            let arr = val.as_array().ok_or_else(|| {
                format!(
                    "manifest '{prefix}.verify_args' must be an array of strings, found {}",
                    val.type_name()
                )
            })?;
            for (arg_idx, item) in arr.iter().enumerate() {
                let s = item.as_str().ok_or_else(|| {
                    format!(
                        "manifest '{prefix}.verify_args[{arg_idx}]' must be a string, found {}",
                        item.type_name()
                    )
                })?;
                if s.contains('\0') {
                    return Err(format!(
                        "manifest '{prefix}.verify_args[{arg_idx}]' must not contain NUL bytes"
                    ));
                }
                verify_args.push(s.to_string());
            }
        }
    }

    let fill_byte = parse_optional_fill_byte(obj, &format!("{prefix}.fill_byte"))?;

    Ok(ManifestSignature {
        range,
        addr,
        symbol,
        cmd: cmd_str.to_string(),
        args,
        verify_cmd,
        verify_args,
        sig_len,
        input_mode,
        handoff,
        fill_byte,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_rlink_manifest() {
        let json = r#"{
  "schema_version": 1,
  "source": "prod.sub",
  "output": "prod.mot",
  "image": {
    "format": "srec",
    "form_raw": "stype",
    "srec_variant": "s19",
    "fill_byte": "0xFF",
    "gap_fills": ["0x00000000..0x00001000"],
    "crc": {
      "range": "0x00000000..0x00000FFC",
      "addr": "0x00000FFC",
      "algo": "mpeg2",
      "endian": "big"
    }
  },
  "lld": {
    "flags": ["-lfoo", "-Map=prod.map", "--cref"]
  }
}"#;
        let m = ImageManifest::parse_json_str(json).unwrap();
        assert_eq!(m.format, Some(ImageFormat::Srec));
        assert_eq!(m.srec_variant, Some(SrecVariant::S19));
        assert_eq!(m.fill_byte, Some(0xFF));
        assert_eq!(m.gap_fills, vec![AddressRange::new(0x0, 0x1000).unwrap()]);
        let crc = m.crc.unwrap();
        assert_eq!(crc.range, AddressRange::new(0x0, 0x0FFC).unwrap());
        assert_eq!(crc.addr, Some(0x0FFC));
        assert_eq!(crc.symbol, None);
        assert_eq!(crc.profile, Crc32Profile::Mpeg2);
        assert_eq!(crc.endianness, CrcEndianness::Big);
    }

    #[test]
    fn rejects_invalid_manifest_fields() {
        assert!(ImageManifest::parse_json_str("not json").is_err());
        assert!(ImageManifest::parse_json_str("{}").is_err());
        assert!(
            ImageManifest::parse_json_str(r#"{"schema_version": 2, "image": {}}"#)
                .unwrap_err()
                .contains("schema_version")
        );
        assert!(
            ImageManifest::parse_json_str(r#"{"image": {"format": "elf"}}"#)
                .unwrap_err()
                .contains("unsupported manifest image format")
        );
        assert!(
            ImageManifest::parse_json_str(
                r#"{"image": {"crc": {"range": "0x0..0x10", "addr": "0x10", "algo": "crc16"}}}"#
            )
            .unwrap_err()
            .contains("unsupported CRC-32 profile")
        );
        assert!(
            ImageManifest::parse_json_str(r#"{"image": {"crc": {"range": "0x0..0x10"}}}"#)
                .unwrap_err()
                .contains("requires either 'addr' or 'symbol'")
        );
    }

    #[test]
    fn parses_extended_manifest_with_crcs_crc16_transforms_hashes_and_signatures() {
        use crate::Crc16Profile;

        let json = r#"{
  "schema_version": 1,
  "image": {
    "format": "hex",
    "fill_byte": "0xFF",
    "remaps": [
      "+0x20000000",
      {"range": "0xA0010000..0xA0020000", "target": "0xA0030000"}
    ],
    "align": 256,
    "patches": [
      {"symbol": "__fw_version", "bytes": "01020304"},
      {"addr": "0xA0000020", "file": "hdr.bin"}
    ],
    "crcs": [
      {"range": "0xA0000000..0xA0000FFC", "addr": "0xA0000FFC", "profile": "autosar-p4", "endian": "little"},
      {"range": "0xA0001000..0xA00010FE", "addr": "0xA00010FE", "profile": "crc16-ccitt", "endian": "big"},
      {"range": "0xA0002000..0xA00020FE", "addr": "0xA00020FE", "algo": "crc16-xmodem"},
      {"range": "0xA0003000..0xA00030FE", "symbol": "__cal_crc16", "profile": "crc16-modbus", "fill_byte": "0x00"}
    ],
    "hashes": [
      {"algo": "sha256", "range": "0xA0000000..0xA0001000", "symbol": "__fw_sha256", "out": "fw.sha256"}
    ],
    "signatures": [
      {
        "range": "0xA0000000..0xA0001000",
        "symbol": "__fw_sig",
        "cmd": "python3",
        "args": ["signer.py", "--slot", "0"],
        "sig_len": 64,
        "input": "digest",
        "handoff": "file"
      }
    ]
  }
}"#;
        let m = ImageManifest::parse_json_str(json).unwrap();
        assert_eq!(m.remaps.len(), 2);
        assert_eq!(m.remaps[0], RemapSpec::Offset { delta: 0x2000_0000 });
        assert_eq!(
            m.remaps[1],
            RemapSpec::Range {
                source: AddressRange::new(0xA001_0000, 0xA002_0000).unwrap(),
                target_base: 0xA003_0000,
            }
        );
        assert_eq!(m.align, Some(256));
        assert_eq!(m.patches.len(), 2);
        assert_eq!(
            m.patches[0].data,
            ManifestPatchData::Bytes(vec![0x01, 0x02, 0x03, 0x04])
        );
        assert_eq!(
            m.patches[1].data,
            ManifestPatchData::File(PathBuf::from("hdr.bin"))
        );
        assert_eq!(m.crcs.len(), 4);
        assert_eq!(
            m.crcs[0].profile,
            CrcProfile::Crc32(Crc32Profile::AutosarP4)
        );
        assert_eq!(m.crcs[1].profile, CrcProfile::Crc16(Crc16Profile::Ccitt));
        assert_eq!(m.crcs[2].profile, CrcProfile::Crc16(Crc16Profile::Xmodem));
        assert_eq!(m.crcs[3].profile, CrcProfile::Crc16(Crc16Profile::Modbus));
        assert_eq!(m.crcs[3].fill_byte, Some(0x00));
        assert_eq!(m.hashes.len(), 1);
        assert_eq!(m.hashes[0].algo, HashAlgo::Sha256);
        assert_eq!(m.hashes[0].out_path, Some(PathBuf::from("fw.sha256")));
        assert_eq!(m.signatures.len(), 1);
        assert_eq!(m.signatures[0].cmd, "python3");
        assert_eq!(m.signatures[0].args, vec!["signer.py", "--slot", "0"]);
        assert_eq!(m.signatures[0].sig_len, 64);
        assert_eq!(m.signatures[0].input_mode, SignInputMode::Digest);
        assert_eq!(m.signatures[0].handoff, SignHandoff::File);
    }

    #[test]
    fn rejects_invalid_extended_manifest_fields() {
        assert!(
            ImageManifest::parse_json_str(r#"{"image": {"align": 24}}"#)
                .unwrap_err()
                .contains("power of two")
        );
        assert!(
            ImageManifest::parse_json_str(
                r#"{"image": {"patches": [{"addr": "0x10", "bytes": "01", "file": "a.bin"}]}}"#
            )
            .unwrap_err()
            .contains("cannot specify both")
        );
        assert!(
            ImageManifest::parse_json_str(r#"{"image": {"hashes": [{"range": "0x0..0x10"}]}}"#)
                .unwrap_err()
                .contains("at least one of")
        );
        assert!(
            ImageManifest::parse_json_str(
                r#"{"image": {"signatures": [{"range": "0x0..0x10", "addr": "0x10", "cmd": "sign", "sig_len": 0}]}}"#
            )
            .unwrap_err()
            .contains("sig_len")
        );
    }

    #[test]
    fn parses_manifest_with_optional_a2l_section() {
        let json = r#"{
  "schema_version": 1,
  "image": {
    "format": "hex",
    "a2l": {
      "input": "cal/ecu.a2l",
      "output": "build/ecu_synced.a2l",
      "sync_types": true,
      "strict": true
    }
  }
}"#;
        let m = ImageManifest::parse_json_str(json).unwrap();
        let a2l = m.a2l.unwrap();
        assert_eq!(a2l.input, PathBuf::from("cal/ecu.a2l"));
        assert_eq!(a2l.output, PathBuf::from("build/ecu_synced.a2l"));
        assert!(a2l.sync_types);
        assert!(a2l.strict);
    }

    #[test]
    fn rejects_nul_bytes_in_verify_cmd_and_verify_args() {
        let err_cmd = ImageManifest::parse_json_str(
            r#"{"image": {"signatures": [{"range": "0x0..0x10", "addr": "0x10", "cmd": "sign", "verify_cmd": "ver\u0000ify", "sig_len": 32}]}}"#,
        )
        .unwrap_err();
        assert!(
            err_cmd.contains("verify_cmd") && err_cmd.contains("NUL"),
            "{err_cmd}"
        );

        let err_arg = ImageManifest::parse_json_str(
            r#"{"image": {"signatures": [{"range": "0x0..0x10", "addr": "0x10", "cmd": "sign", "verify_cmd": "verify", "verify_args": ["ok", "bad\u0000arg"], "sig_len": 32}]}}"#,
        )
        .unwrap_err();
        assert!(
            err_arg.contains("verify_args[1]") && err_arg.contains("NUL"),
            "{err_arg}"
        );
    }

    #[test]
    fn rejects_unsafe_manifest_paths() {
        // Patch file paths
        for (bad_path, expected) in [
            ("", "must not be empty"),
            ("   ", "must not be empty"),
            ("/etc/passwd", "relative path"),
            ("C:\\\\secret.bin", "relative path"),
            ("\\\\\\\\server\\\\share\\\\hdr.bin", "relative path"),
            ("../outside/canary_secret.txt", "parent directory traversal"),
            ("sub/../../outside.bin", "parent directory traversal"),
            (
                "..\\\\outside\\\\canary_secret.txt",
                "parent directory traversal",
            ),
            (".", "must name a file"),
            ("./.", "must name a file"),
        ] {
            let json = format!(
                r#"{{"image": {{"patches": [{{"addr": "0x80000020", "file": "{bad_path}"}}]}}}}"#
            );
            let err = ImageManifest::parse_json_str(&json).unwrap_err();
            assert!(
                err.contains("image.patches[0].file") && err.contains(expected),
                "bad_path={bad_path:?}, err={err}"
            );
        }

        // Hash output paths (both `out` and `file` alias)
        for key in ["out", "file"] {
            for (bad_path, expected) in [
                ("", "must not be empty"),
                ("/tmp/outside.sha256", "relative path"),
                ("D:/outside.sha256", "relative path"),
                ("../outside.sha256", "parent directory traversal"),
                ("out/../../escape.sha256", "parent directory traversal"),
                (".", "must name a file"),
            ] {
                let json = format!(
                    r#"{{"image": {{"hashes": [{{"algo": "sha256", "range": "0x0..0x10", "{key}": "{bad_path}"}}]}}}}"#
                );
                let err = ImageManifest::parse_json_str(&json).unwrap_err();
                assert!(
                    err.contains("image.hashes[0].out") && err.contains(expected),
                    "key={key}, bad_path={bad_path:?}, err={err}"
                );
            }
        }

        // A2L input and output paths
        for (bad_input, bad_output, expected_field, expected_msg) in [
            (
                "/etc/ecu.a2l",
                "build/out.a2l",
                "image.a2l.input",
                "relative path",
            ),
            (
                "../outside.a2l",
                "build/out.a2l",
                "image.a2l.input",
                "parent directory traversal",
            ),
            (
                "cal/ecu.a2l",
                "/tmp/out.a2l",
                "image.a2l.output",
                "relative path",
            ),
            (
                "cal/ecu.a2l",
                "../out.a2l",
                "image.a2l.output",
                "parent directory traversal",
            ),
            (
                "cal/ecu.a2l",
                "C:\\\\out.a2l",
                "image.a2l.output",
                "relative path",
            ),
            (".", "build/out.a2l", "image.a2l.input", "must name a file"),
            ("cal/ecu.a2l", "./", "image.a2l.output", "must name a file"),
        ] {
            let json = format!(
                r#"{{"image": {{"a2l": {{"input": "{bad_input}", "output": "{bad_output}"}}}}}}"#
            );
            let err = ImageManifest::parse_json_str(&json).unwrap_err();
            assert!(
                err.contains(expected_field) && err.contains(expected_msg),
                "in={bad_input:?}, out={bad_output:?}, err={err}"
            );
        }
    }
}
