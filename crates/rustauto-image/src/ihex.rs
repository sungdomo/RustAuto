//! Deterministic Intel HEX (I32HEX) encoder and decoder.

use crate::{FlashImage, Region};

/// Default data bytes per Intel HEX record.
pub const DEFAULT_IHEX_WIDTH: usize = 16;

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
const MAX_IHEX_BYTES: usize = 260;

const HEX_DECODE: [u8; 256] = {
    let mut table = [0xFFu8; 256];
    let mut i = 0u8;
    while i < 10 {
        table[(b'0' + i) as usize] = i;
        i += 1;
    }
    let mut i = 0u8;
    while i < 6 {
        table[(b'A' + i) as usize] = 10 + i;
        table[(b'a' + i) as usize] = 10 + i;
        i += 1;
    }
    table
};

/// Options controlling Intel HEX (I32HEX) generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IhexOptions {
    /// Maximum data payload bytes per `00` record (`1..=255`, default `16`).
    pub record_width: usize,
    /// Emit a `05` (Start Linear Address) record when `image.entry()` is `Some(_)`.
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

#[inline]
fn push_hex_byte(out: &mut Vec<u8>, b: u8) {
    out.push(HEX_UPPER[usize::from(b >> 4)]);
    out.push(HEX_UPPER[usize::from(b & 0x0F)]);
}

fn push_record(out: &mut Vec<u8>, addr16: u16, rec_type: u8, payload: &[u8]) {
    let len = payload.len() as u8;
    let hi = (addr16 >> 8) as u8;
    let lo = (addr16 & 0xFF) as u8;
    let mut sum: u8 = len.wrapping_add(hi).wrapping_add(lo).wrapping_add(rec_type);
    out.push(b':');
    push_hex_byte(out, len);
    push_hex_byte(out, hi);
    push_hex_byte(out, lo);
    push_hex_byte(out, rec_type);
    for &b in payload {
        sum = sum.wrapping_add(b);
        push_hex_byte(out, b);
    }
    let checksum = (!sum).wrapping_add(1);
    push_hex_byte(out, checksum);
    out.push(b'\n');
}

fn estimate_ihex_capacity(image: &FlashImage, opts: &IhexOptions) -> usize {
    // EOF record `:00000001FF\n` (12 bytes) plus optional `05` record (20 bytes).
    let mut cap: usize = 12;
    if opts.emit_start_address && image.entry().is_some() {
        cap = cap.saturating_add(20);
    }
    for region in image.regions() {
        let data_len = region.data.len();
        if data_len == 0 {
            continue;
        }
        let start_upper = u64::from(region.start) >> 16;
        let end_upper = (u64::from(region.start) + data_len as u64 - 1) >> 16;
        let segments = usize::try_from(end_upper - start_upper + 1).unwrap_or(usize::MAX);
        // Each 64 KiB boundary crossing can split one data record and emit one 16-byte `04` record.
        let records = data_len
            .div_ceil(opts.record_width)
            .saturating_add(segments.saturating_sub(1));
        cap = cap
            .saturating_add(data_len.saturating_mul(2))
            .saturating_add(records.saturating_mul(12))
            .saturating_add(segments.saturating_mul(16));
    }
    cap
}

/// Encode `image` into deterministic uppercase Intel HEX (I32HEX) text with LF line endings.
pub fn encode_ihex(image: &FlashImage, opts: &IhexOptions) -> Result<String, String> {
    if opts.record_width == 0 || opts.record_width > 255 {
        return Err(format!(
            "invalid Intel HEX record width {} (expected 1..=255)",
            opts.record_width
        ));
    }

    let mut out = Vec::with_capacity(estimate_ihex_capacity(image, opts));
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

    if opts.emit_start_address
        && let Some(entry) = image.entry()
    {
        push_record(&mut out, 0x0000, 0x05, &entry.to_be_bytes());
    }

    // EOF record
    push_record(&mut out, 0x0000, 0x01, &[]);
    String::from_utf8(out).map_err(|e| format!("internal Intel HEX UTF-8 error: {e}"))
}

/// Decoded Intel HEX content (address-ordered regions and optional start linear address).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedIhex {
    pub regions: Vec<Region>,
    pub start_address: Option<u32>,
}

#[inline]
fn decode_hex_pair(
    pair: [u8; 2],
    hex: &str,
    byte_idx: usize,
    line_no: usize,
) -> Result<u8, String> {
    let hi = HEX_DECODE[usize::from(pair[0])];
    let lo = HEX_DECODE[usize::from(pair[1])];
    if (hi | lo) & 0xF0 != 0 {
        let off = byte_idx * 2;
        let pair_str = &hex[off..off + 2];
        return Err(format!(
            "invalid hex byte '{pair_str}' on Intel HEX line {line_no}"
        ));
    }
    Ok((hi << 4) | lo)
}

/// Decode and validate Intel HEX (I32HEX / I16HEX / I8HEX) text into merged sorted regions.
pub fn decode_ihex(text: &str) -> Result<DecodedIhex, String> {
    let mut upper_linear: u32 = 0;
    let mut segment_base: u32 = 0;
    let mut start_address: Option<u32> = None;
    let mut saw_eof = false;
    let mut raw_regions: Vec<Region> = Vec::new();
    let mut bytes = [0u8; MAX_IHEX_BYTES];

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
        let (hex_pairs, _) = hex.as_bytes().as_chunks::<2>();
        let byte_len = hex_pairs.len();
        if byte_len > bytes.len() {
            let byte_count = usize::from(decode_hex_pair(hex_pairs[0], hex, 0, line_no)?);
            for (i, &pair) in hex_pairs.iter().enumerate().skip(1) {
                let _ = decode_hex_pair(pair, hex, i, line_no)?;
            }
            return Err(format!(
                "Intel HEX length mismatch on line {line_no}: header says {byte_count}, got {}",
                byte_len - 5
            ));
        }

        let mut sum = 0u8;
        for (i, &pair) in hex_pairs.iter().enumerate() {
            let b = decode_hex_pair(pair, hex, i, line_no)?;
            bytes[i] = b;
            sum = sum.wrapping_add(b);
        }
        let byte_count = usize::from(bytes[0]);
        if byte_len != byte_count + 5 {
            return Err(format!(
                "Intel HEX length mismatch on line {line_no}: header says {byte_count}, got {}",
                byte_len - 5
            ));
        }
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
                    if let Some(last) = raw_regions.last_mut()
                        && last.end() == u64::from(base)
                    {
                        last.data.extend_from_slice(payload);
                    } else {
                        raw_regions.push(Region {
                            start: base,
                            data: payload.to_vec(),
                        });
                    }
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

    fn make_record(addr16: u16, rec_type: u8, payload: &[u8]) -> String {
        let mut out = Vec::new();
        push_record(&mut out, addr16, rec_type, payload);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn decode_ihex_rejects_even_length_non_ascii_without_panic() {
        let err = decode_ihex(":ééééé\n").expect_err("non-ASCII hex line must fail cleanly");
        assert!(err.contains("non-ASCII"), "unexpected error: {err}");
    }

    #[test]
    fn encode_and_decode_ihex_handles_64k_and_max_width_boundaries() {
        let data: Vec<u8> = (0..300).map(|i| (i & 0xFF) as u8).collect();
        let img = FlashImage::from_regions(
            44,
            Some(0x8000_FFF0),
            vec![Region {
                start: 0x8000_FFF0,
                data: data.clone(),
            }],
        )
        .unwrap();

        let opts = IhexOptions {
            record_width: 255,
            emit_start_address: true,
        };
        let encoded = encode_ihex(&img, &opts).unwrap();
        assert!(encoded.contains(":0200000480007A\n"));
        assert!(encoded.contains(":02000004800179\n"));
        assert!(encoded.ends_with(":00000001FF\n"));

        let decoded = decode_ihex(&encoded).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.regions[0].start, 0x8000_FFF0);
        assert_eq!(decoded.regions[0].data, data);
        assert_eq!(decoded.start_address, Some(0x8000_FFF0));
    }

    #[test]
    fn decode_ihex_coalesces_out_of_order_and_lowercase_records() {
        let mut text = String::new();
        text.push_str(&make_record(0x0000, 0x04, &0x8000u16.to_be_bytes()));
        text.push_str(&make_record(0x0004, 0x00, &[0x05, 0x06, 0x07, 0x08]).to_ascii_lowercase());
        text.push_str(&make_record(0x0000, 0x00, &[0x01, 0x02, 0x03, 0x04]));
        text.push_str(&make_record(0x0008, 0x00, &[0x09, 0x0A]));
        text.push_str(":00000001FF\n");

        let decoded = decode_ihex(&text).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.regions[0].start, 0x8000_0000);
        assert_eq!(
            decoded.regions[0].data,
            vec![0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A]
        );
    }

    #[test]
    fn decode_ihex_rejects_overlapping_and_overflowing_records() {
        let mut overlap = String::new();
        overlap.push_str(&make_record(0x1000, 0x00, &[0xAA, 0xBB, 0xCC, 0xDD]));
        overlap.push_str(&make_record(0x1002, 0x00, &[0xEE, 0xFF]));
        overlap.push_str(":00000001FF\n");
        let err = decode_ihex(&overlap).unwrap_err();
        assert!(err.contains("overlapping"), "unexpected error: {err}");

        let mut overflow = String::new();
        overflow.push_str(&make_record(0x0000, 0x04, &0xFFFFu16.to_be_bytes()));
        overflow.push_str(&make_record(0xFFFE, 0x00, &[0x01, 0x02, 0x03, 0x04]));
        overflow.push_str(":00000001FF\n");
        let err = decode_ihex(&overflow).unwrap_err();
        assert!(err.contains("overflows 32-bit"), "unexpected error: {err}");
    }

    #[test]
    fn decode_ihex_rejects_oversized_invalid_hex_and_bad_checksum() {
        // 261 decoded bytes (> 260 stack buffer) with valid hex -> length mismatch.
        let mut oversized_valid = String::from(":FF000000");
        oversized_valid.push_str(&"AA".repeat(256));
        oversized_valid.push_str("00\n:00000001FF\n");
        let err = decode_ihex(&oversized_valid).unwrap_err();
        assert!(err.contains("length mismatch"), "unexpected error: {err}");
        assert!(
            err.contains("header says 255, got 256"),
            "unexpected error: {err}"
        );

        // 261 decoded bytes with invalid hex -> invalid hex byte error.
        let mut oversized_bad_hex = String::from(":FF000000");
        oversized_bad_hex.push_str(&"AA".repeat(255));
        oversized_bad_hex.push_str("ZZ00\n:00000001FF\n");
        let err = decode_ihex(&oversized_bad_hex).unwrap_err();
        assert!(
            err.contains("invalid hex byte 'ZZ'"),
            "unexpected error: {err}"
        );

        // Normal-length invalid hex.
        let err = decode_ihex(":02000000G123FF\n:00000001FF\n").unwrap_err();
        assert!(
            err.contains("invalid hex byte 'G1'"),
            "unexpected error: {err}"
        );

        // Bad checksum.
        let err = decode_ihex(":01000000AA00\n:00000001FF\n").unwrap_err();
        assert!(err.contains("checksum mismatch"), "unexpected error: {err}");
    }

    #[test]
    fn encode_ihex_handles_zero_and_absent_entries() {
        let zero_entry = FlashImage::from_regions(
            36,
            Some(0x0000_0000),
            vec![Region {
                start: 0x0000_0000,
                data: vec![0x01, 0x02, 0x03, 0x04],
            }],
        )
        .unwrap();
        let hex_with_start = encode_ihex(&zero_entry, &IhexOptions::default()).unwrap();
        assert!(
            hex_with_start.contains(":0400000500000000F7\n"),
            "{hex_with_start}"
        );
        assert_eq!(
            decode_ihex(&hex_with_start).unwrap().start_address,
            Some(0x0000_0000)
        );

        let hex_suppressed = encode_ihex(
            &zero_entry,
            &IhexOptions {
                record_width: DEFAULT_IHEX_WIDTH,
                emit_start_address: false,
            },
        )
        .unwrap();
        assert!(!hex_suppressed.contains("0500000000"), "{hex_suppressed}");
        assert_eq!(decode_ihex(&hex_suppressed).unwrap().start_address, None);

        let no_entry = FlashImage::from_bin(0x0000_0000, &[0x01, 0x02, 0x03, 0x04]).unwrap();
        let hex_no_entry = encode_ihex(&no_entry, &IhexOptions::default()).unwrap();
        assert_eq!(decode_ihex(&hex_no_entry).unwrap().start_address, None);
    }
}
