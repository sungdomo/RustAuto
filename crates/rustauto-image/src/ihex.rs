//! Deterministic Intel HEX (I32HEX) encoder and decoder.

use crate::{FlashImage, Region};
use std::fmt::Write as _;

/// Default data bytes per Intel HEX record.
pub const DEFAULT_IHEX_WIDTH: usize = 16;

/// Options controlling Intel HEX (I32HEX) generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IhexOptions {
    /// Maximum data payload bytes per `00` record (`1..=255`, default `16`).
    pub record_width: usize,
    /// Emit a `05` (Start Linear Address) record when `image.entry != 0`.
    pub emit_start_address: bool,
}

impl Default for IhexOptions {
    fn default() -> Self {
        Self {
            record_width: DEFAULT_IHEX_WIDTH,
            emit_start_address: true,
        }
    }
}

fn push_record(out: &mut String, addr16: u16, rec_type: u8, payload: &[u8]) {
    let len = payload.len() as u8;
    let hi = (addr16 >> 8) as u8;
    let lo = (addr16 & 0xFF) as u8;
    let mut sum: u8 = len.wrapping_add(hi).wrapping_add(lo).wrapping_add(rec_type);
    let _ = write!(out, ":{len:02X}{addr16:04X}{rec_type:02X}");
    for &b in payload {
        sum = sum.wrapping_add(b);
        let _ = write!(out, "{b:02X}");
    }
    let checksum = (!sum).wrapping_add(1);
    let _ = writeln!(out, "{checksum:02X}");
}

/// Encode `image` into deterministic uppercase Intel HEX (I32HEX) text with LF line endings.
pub fn encode_ihex(image: &FlashImage, opts: &IhexOptions) -> Result<String, String> {
    if opts.record_width == 0 || opts.record_width > 255 {
        return Err(format!(
            "invalid Intel HEX record width {} (expected 1..=255)",
            opts.record_width
        ));
    }

    let mut out = String::new();
    let mut current_upper: Option<u16> = None;

    for region in image.regions() {
        let mut cursor: usize = 0;
        while cursor < region.data.len() {
            let addr = u64::from(region.start) + cursor as u64;
            let upper = (addr >> 16) as u16;
            let offset = (addr & 0xFFFF) as u16;

            if current_upper != Some(upper) && (upper != 0 || current_upper.is_some()) {
                push_record(&mut out, 0x0000, 0x04, &upper.to_be_bytes());
                current_upper = Some(upper);
            } else if current_upper.is_none() {
                current_upper = Some(0);
            }

            // Never wrap past the current 64 KiB extended linear segment boundary.
            let max_in_segment = 0x1_0000usize - usize::from(offset);
            let remaining = region.data.len() - cursor;
            let chunk_len = remaining.min(opts.record_width).min(max_in_segment);
            push_record(
                &mut out,
                offset,
                0x00,
                &region.data[cursor..cursor + chunk_len],
            );
            cursor += chunk_len;
        }
    }

    if opts.emit_start_address && image.entry() != 0 {
        push_record(&mut out, 0x0000, 0x05, &image.entry().to_be_bytes());
    }

    // EOF record
    push_record(&mut out, 0x0000, 0x01, &[]);
    Ok(out)
}

/// Decoded Intel HEX content (address-ordered regions and optional start linear address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedIhex {
    pub regions: Vec<Region>,
    pub start_address: Option<u32>,
}

fn parse_hex_byte(s: &str, line_no: usize) -> Result<u8, String> {
    u8::from_str_radix(s, 16)
        .map_err(|_| format!("invalid hex byte '{s}' on Intel HEX line {line_no}"))
}

/// Decode and validate Intel HEX (I32HEX / I16HEX / I8HEX) text into merged sorted regions.
pub fn decode_ihex(text: &str) -> Result<DecodedIhex, String> {
    let mut upper_linear: u32 = 0;
    let mut segment_base: u32 = 0;
    let mut start_address: Option<u32> = None;
    let mut saw_eof = false;
    let mut raw_regions: Vec<Region> = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(hex) = line.strip_prefix(':') else {
            return Err(format!("missing ':' prefix on Intel HEX line {line_no}"));
        };
        if !hex.is_ascii() {
            return Err(format!(
                "non-ASCII character in Intel HEX record on line {line_no}"
            ));
        }
        if hex.len() < 10 || !hex.len().is_multiple_of(2) {
            return Err(format!("malformed Intel HEX record on line {line_no}"));
        }
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        for pair in (0..hex.len()).step_by(2) {
            bytes.push(parse_hex_byte(&hex[pair..pair + 2], line_no)?);
        }
        let byte_count = usize::from(bytes[0]);
        if bytes.len() != byte_count + 5 {
            return Err(format!(
                "Intel HEX length mismatch on line {line_no}: header says {byte_count}, got {}",
                bytes.len() - 5
            ));
        }
        let sum = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0 {
            return Err(format!(
                "Intel HEX checksum mismatch on line {line_no} (sum=0x{sum:02x})"
            ));
        }

        let addr16 = u16::from_be_bytes([bytes[1], bytes[2]]);
        let rec_type = bytes[3];
        let payload = &bytes[4..4 + byte_count];

        match rec_type {
            0x00 => {
                if !payload.is_empty() {
                    let base = upper_linear
                        .checked_add(segment_base)
                        .and_then(|v| v.checked_add(u32::from(addr16)))
                        .ok_or_else(|| format!("Intel HEX address overflow on line {line_no}"))?;
                    raw_regions.push(Region {
                        start: base,
                        data: payload.to_vec(),
                    });
                }
            }
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 => {
                if payload.len() != 2 {
                    return Err(format!(
                        "invalid Extended Segment Address record on line {line_no}"
                    ));
                }
                segment_base = u32::from(u16::from_be_bytes([payload[0], payload[1]])) << 4;
                upper_linear = 0;
            }
            0x04 => {
                if payload.len() != 2 {
                    return Err(format!(
                        "invalid Extended Linear Address record on line {line_no}"
                    ));
                }
                upper_linear = u32::from(u16::from_be_bytes([payload[0], payload[1]])) << 16;
                segment_base = 0;
            }
            0x05 => {
                if payload.len() != 4 {
                    return Err(format!(
                        "invalid Start Linear Address record on line {line_no}"
                    ));
                }
                start_address = Some(u32::from_be_bytes([
                    payload[0], payload[1], payload[2], payload[3],
                ]));
            }
            0x03 => {
                // Start Segment Address (CS:IP) — ignored for 32-bit flat images.
            }
            other => {
                return Err(format!(
                    "unsupported Intel HEX record type 0x{other:02X} on line {line_no}"
                ));
            }
        }
    }

    if !saw_eof {
        return Err("Intel HEX stream missing EOF (:00000001FF) record".to_string());
    }

    let merged = crate::merge_regions(raw_regions)?;
    Ok(DecodedIhex {
        regions: merged,
        start_address,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_ihex_rejects_even_length_non_ascii_without_panic() {
        let err = decode_ihex(":ééééé\n").expect_err("non-ASCII hex line must fail cleanly");
        assert!(err.contains("non-ASCII"), "unexpected error: {err}");
    }
}
