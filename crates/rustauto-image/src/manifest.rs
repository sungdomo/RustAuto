//! Zero-dependency JSON manifest parser for `scripts/rlink-to-ld.py --manifest` handoff.
//!
//! Consumes the structured JSON manifest produced by `rlink-to-ld.py` (using
//! [`rustauto_targets::json`]) to configure output format, S-Record variant,
//! Flash gap fill, and post-link application CRC-32 settings without duplicating CLI flags.

use crate::{
    AddressRange, Crc32Profile, CrcEndianness, SrecVariant, parse_u8_byte, parse_u32_addr,
};
use rustauto_targets::json::{JsonValue, parse_json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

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

/// Post-link CRC-32 settings decoded from a manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestCrc {
    pub range: AddressRange,
    pub addr: Option<u32>,
    pub symbol: Option<String>,
    pub profile: Crc32Profile,
    pub endianness: CrcEndianness,
}

/// Post-link flash image settings decoded from an `rlink-to-ld.py` JSON manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageManifest {
    pub format: Option<ImageFormat>,
    pub srec_variant: Option<SrecVariant>,
    pub fill_byte: Option<u8>,
    pub gap_fills: Vec<AddressRange>,
    pub crc: Option<ManifestCrc>,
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

    Ok(ImageManifest {
        format,
        srec_variant,
        fill_byte,
        gap_fills,
        crc,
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
}
