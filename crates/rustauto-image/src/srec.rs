//! Deterministic Motorola S-Record (S19, S28, S37) encoder and decoder.

use crate::{FlashImage, Region};

/// Default data bytes per Motorola S-Record line.
pub const DEFAULT_SREC_WIDTH: usize = 16;

const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
const MAX_SREC_BYTES: usize = 260;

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

/// Motorola S-Record address width variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SrecVariant {
    /// 16-bit addresses (`S1` data, `S9` termination).
    S19,
    /// 24-bit addresses (`S2` data, `S8` termination).
    S28,
    /// 32-bit addresses (`S3` data, `S7` termination) — default for TriCore and RH850.
    #[default]
    S37,
}

impl SrecVariant {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "s19" | "16" => Ok(Self::S19),
            "s28" | "24" => Ok(Self::S28),
            "s37" | "32" | "srec" => Ok(Self::S37),
            other => Err(format!(
                "unsupported S-Record format '{other}' (expected: s19, s28, or s37)"
            )),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::S19 => "s19",
            Self::S28 => "s28",
            Self::S37 => "s37",
        }
    }

    #[must_use]
    pub const fn addr_bytes(self) -> usize {
        match self {
            Self::S19 => 2,
            Self::S28 => 3,
            Self::S37 => 4,
        }
    }

    /// Maximum data payload bytes per S-Record line for this address width.
    #[must_use]
    pub const fn max_record_width(self) -> usize {
        255 - self.addr_bytes() - 1
    }

    #[must_use]
    pub const fn max_addr(self) -> u64 {
        match self {
            Self::S19 => 0x0000_FFFF,
            Self::S28 => 0x00FF_FFFF,
            Self::S37 => 0xFFFF_FFFF,
        }
    }

    #[must_use]
    const fn data_type(self) -> u8 {
        match self {
            Self::S19 => 1,
            Self::S28 => 2,
            Self::S37 => 3,
        }
    }

    #[must_use]
    const fn term_type(self) -> u8 {
        match self {
            Self::S19 => 9,
            Self::S28 => 8,
            Self::S37 => 7,
        }
    }
}

/// Options controlling Motorola S-Record generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SrecOptions {
    /// S-Record address width (`S19`, `S28`, or `S37`, default `S37`).
    pub variant: SrecVariant,
    /// Maximum data bytes per `S1`/`S2`/`S3` record (default `16`).
    pub record_width: usize,
}

impl Default for SrecOptions {
    fn default() -> Self {
        Self {
            variant: SrecVariant::S37,
            record_width: DEFAULT_SREC_WIDTH,
        }
    }
}

#[inline]
fn push_hex_byte(out: &mut Vec<u8>, b: u8) {
    out.push(HEX_UPPER[usize::from(b >> 4)]);
    out.push(HEX_UPPER[usize::from(b & 0x0F)]);
}

fn push_srec_line(out: &mut Vec<u8>, rec_type: u8, addr_bytes: &[u8], payload: &[u8]) {
    let count = (addr_bytes.len() + payload.len() + 1) as u8;
    let mut sum = count;
    out.push(b'S');
    out.push(b'0' + rec_type);
    push_hex_byte(out, count);
    for &b in addr_bytes {
        sum = sum.wrapping_add(b);
        push_hex_byte(out, b);
    }
    for &b in payload {
        sum = sum.wrapping_add(b);
        push_hex_byte(out, b);
    }
    let checksum = !sum;
    push_hex_byte(out, checksum);
    out.push(b'\n');
}

fn estimate_srec_capacity(image: &FlashImage, addr_len: usize, record_width: usize) -> usize {
    // S0030000FC\n (11 bytes) + termination line (7 + 2 * addr_len bytes).
    let line_overhead = 7usize.saturating_add(addr_len.saturating_mul(2));
    let mut cap = 11usize.saturating_add(line_overhead);
    for region in image.regions() {
        let data_len = region.data.len();
        if data_len == 0 {
            continue;
        }
        let records = data_len.div_ceil(record_width);
        cap = cap
            .saturating_add(records.saturating_mul(line_overhead))
            .saturating_add(data_len.saturating_mul(2));
    }
    cap
}

fn encode_addr(addr: u32, variant: SrecVariant) -> [u8; 4] {
    let be = addr.to_be_bytes();
    match variant {
        SrecVariant::S19 => [be[2], be[3], 0, 0],
        SrecVariant::S28 => [be[1], be[2], be[3], 0],
        SrecVariant::S37 => be,
    }
}

/// Encode `image` into deterministic uppercase Motorola S-Record text with LF line endings.
///
/// Emits a fixed constant header (`S0030000FC`) with no embedded build paths or timestamps.
pub fn encode_srec(image: &FlashImage, opts: &SrecOptions) -> Result<String, String> {
    let addr_len = opts.variant.addr_bytes();
    let max_width = opts.variant.max_record_width();
    if opts.record_width == 0 || opts.record_width > max_width {
        return Err(format!(
            "invalid S-Record width {} for {} (expected 1..={max_width})",
            opts.record_width,
            opts.variant.as_str()
        ));
    }

    let max_addr = opts.variant.max_addr();
    for region in image.regions() {
        if !region.data.is_empty() {
            let last = u64::from(region.start) + region.data.len() as u64 - 1;
            if last > max_addr {
                return Err(format!(
                    "region 0x{:08x}..0x{:08x} exceeds {} maximum address 0x{max_addr:x}",
                    region.start,
                    last + 1,
                    opts.variant.as_str()
                ));
            }
        }
    }

    let mut out = Vec::with_capacity(estimate_srec_capacity(image, addr_len, opts.record_width));
    // Deterministic empty S0 header (no build paths or timestamps).
    push_srec_line(&mut out, 0, &[0x00, 0x00], &[]);

    let data_type = opts.variant.data_type();
    for region in image.regions() {
        let mut cursor = 0usize;
        while cursor < region.data.len() {
            let chunk_len = (region.data.len() - cursor).min(opts.record_width);
            let addr = region.start.wrapping_add(cursor as u32);
            let addr_buf = encode_addr(addr, opts.variant);
            push_srec_line(
                &mut out,
                data_type,
                &addr_buf[..addr_len],
                &region.data[cursor..cursor + chunk_len],
            );
            cursor += chunk_len;
        }
    }

    let term_addr = match image.entry() {
        Some(entry) if u64::from(entry) <= max_addr => entry,
        _ => 0,
    };
    let term_buf = encode_addr(term_addr, opts.variant);
    push_srec_line(
        &mut out,
        opts.variant.term_type(),
        &term_buf[..addr_len],
        &[],
    );

    String::from_utf8(out).map_err(|e| format!("internal S-Record UTF-8 error: {e}"))
}

/// Decoded Motorola S-Record content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedSrec {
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
            "invalid hex byte '{pair_str}' on S-Record line {line_no}"
        ));
    }
    Ok((hi << 4) | lo)
}

#[inline]
fn push_data_record(raw_regions: &mut Vec<Region>, addr: u32, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    if let Some(last) = raw_regions.last_mut()
        && last.end() == u64::from(addr)
    {
        last.data.extend_from_slice(data);
    } else {
        raw_regions.push(Region {
            start: addr,
            data: data.to_vec(),
        });
    }
}

/// Decode and validate Motorola S-Record text (`S0`..`S9`) into merged sorted regions.
pub fn decode_srec(text: &str) -> Result<DecodedSrec, String> {
    let mut raw_regions: Vec<Region> = Vec::new();
    let mut start_address: Option<u32> = None;
    let mut saw_term = false;
    let mut bytes = [0u8; MAX_SREC_BYTES];

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some(rest) = line.strip_prefix('S') else {
            return Err(format!("missing 'S' prefix on S-Record line {line_no}"));
        };
        if !rest.is_ascii() {
            return Err(format!("non-ASCII character in S-Record line {line_no}"));
        }
        if rest.len() < 7 || !(rest.len() - 1).is_multiple_of(2) {
            return Err(format!("malformed S-Record line {line_no}"));
        }
        let rec_type = rest
            .as_bytes()
            .first()
            .copied()
            .and_then(|b| b.checked_sub(b'0'))
            .filter(|&d| d <= 9)
            .ok_or_else(|| format!("invalid S-Record type on line {line_no}"))?;

        let hex = &rest[1..];
        let (hex_pairs, _) = hex.as_bytes().as_chunks::<2>();
        let byte_len = hex_pairs.len();
        if byte_len > bytes.len() {
            let count = usize::from(decode_hex_pair(hex_pairs[0], hex, 0, line_no)?);
            for (i, &pair) in hex_pairs.iter().enumerate().skip(1) {
                let _ = decode_hex_pair(pair, hex, i, line_no)?;
            }
            return Err(format!(
                "S-Record byte count mismatch on line {line_no}: header says {count}, got {}",
                byte_len - 1
            ));
        }

        let mut sum = 0u8;
        for (i, &pair) in hex_pairs.iter().enumerate() {
            let b = decode_hex_pair(pair, hex, i, line_no)?;
            bytes[i] = b;
            sum = sum.wrapping_add(b);
        }
        let count = usize::from(bytes[0]);
        if byte_len != count + 1 {
            return Err(format!(
                "S-Record byte count mismatch on line {line_no}: header says {count}, got {}",
                byte_len - 1
            ));
        }
        let actual_cksum = bytes[byte_len - 1];
        let expected_cksum = !sum.wrapping_sub(actual_cksum);
        if actual_cksum != expected_cksum {
            return Err(format!(
                "S-Record checksum mismatch on line {line_no}: got 0x{actual_cksum:02X}, expected 0x{expected_cksum:02X}"
            ));
        }

        let body = &bytes[1..byte_len - 1];
        match rec_type {
            0 | 5 | 6 => {
                // Header or record count record.
            }
            1 => {
                if body.len() < 2 {
                    return Err(format!("truncated S1 record on line {line_no}"));
                }
                let addr = u32::from(u16::from_be_bytes([body[0], body[1]]));
                push_data_record(&mut raw_regions, addr, &body[2..]);
            }
            2 => {
                if body.len() < 3 {
                    return Err(format!("truncated S2 record on line {line_no}"));
                }
                let addr = u32::from_be_bytes([0, body[0], body[1], body[2]]);
                push_data_record(&mut raw_regions, addr, &body[3..]);
            }
            3 => {
                if body.len() < 4 {
                    return Err(format!("truncated S3 record on line {line_no}"));
                }
                let addr = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                push_data_record(&mut raw_regions, addr, &body[4..]);
            }
            7 => {
                if body.len() != 4 {
                    return Err(format!("invalid S7 termination record on line {line_no}"));
                }
                start_address = Some(u32::from_be_bytes([body[0], body[1], body[2], body[3]]));
                saw_term = true;
                break;
            }
            8 => {
                if body.len() != 3 {
                    return Err(format!("invalid S8 termination record on line {line_no}"));
                }
                start_address = Some(u32::from_be_bytes([0, body[0], body[1], body[2]]));
                saw_term = true;
                break;
            }
            9 => {
                if body.len() != 2 {
                    return Err(format!("invalid S9 termination record on line {line_no}"));
                }
                start_address = Some(u32::from(u16::from_be_bytes([body[0], body[1]])));
                saw_term = true;
                break;
            }
            other => {
                return Err(format!(
                    "unsupported S-Record type S{other} on line {line_no}"
                ));
            }
        }
    }

    if !saw_term {
        return Err("S-Record stream missing termination record (S7/S8/S9)".to_string());
    }

    let merged = crate::merge_regions(raw_regions)?;
    Ok(DecodedSrec {
        regions: merged,
        start_address,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_line(rec_type: u8, addr: &[u8], payload: &[u8]) -> String {
        let mut out = Vec::new();
        push_srec_line(&mut out, rec_type, addr, payload);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn decode_srec_rejects_even_length_non_ascii_without_panic() {
        let err = decode_srec("S1éééé\n").expect_err("non-ASCII S-Record line must fail cleanly");
        assert!(err.contains("non-ASCII"), "unexpected error: {err}");
    }

    #[test]
    fn encode_and_decode_srec_handles_variant_and_max_width_boundaries() {
        let data: Vec<u8> = (0..250).map(|i| (i & 0xFF) as u8).collect();
        let img = FlashImage::from_regions(
            44,
            Some(0xFFFF_FF06),
            vec![Region {
                start: 0xFFFF_FF06,
                data: data.clone(),
            }],
        )
        .unwrap();

        let opts = SrecOptions {
            variant: SrecVariant::S37,
            record_width: 250,
        };
        let encoded = encode_srec(&img, &opts).unwrap();
        assert!(encoded.starts_with("S0030000FC\n"));
        let decoded = decode_srec(&encoded).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.regions[0].start, 0xFFFF_FF06);
        assert_eq!(decoded.regions[0].data, data);
        assert_eq!(decoded.start_address, Some(0xFFFF_FF06));
    }

    #[test]
    fn decode_srec_coalesces_out_of_order_and_lowercase_records() {
        let mut text = String::from("S0030000FC\n");
        let s3_b = make_line(3, &0x8000_0004u32.to_be_bytes(), &[0x05, 0x06, 0x07, 0x08]);
        text.push('S');
        text.push_str(&s3_b[1..].to_ascii_lowercase());
        text.push_str(&make_line(
            3,
            &0x8000_0000u32.to_be_bytes(),
            &[0x01, 0x02, 0x03, 0x04],
        ));
        text.push_str(&make_line(3, &0x8000_0008u32.to_be_bytes(), &[0x09, 0x0A]));
        text.push_str(&make_line(7, &0x8000_0000u32.to_be_bytes(), &[]));

        let decoded = decode_srec(&text).unwrap();
        assert_eq!(decoded.regions.len(), 1);
        assert_eq!(decoded.regions[0].start, 0x8000_0000);
        assert_eq!(
            decoded.regions[0].data,
            vec![0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A]
        );
        assert_eq!(decoded.start_address, Some(0x8000_0000));
    }

    #[test]
    fn decode_srec_rejects_overlapping_and_overflowing_records() {
        let mut overlap = String::from("S0030000FC\n");
        overlap.push_str(&make_line(
            1,
            &0x1000u16.to_be_bytes(),
            &[0xAA, 0xBB, 0xCC, 0xDD],
        ));
        overlap.push_str(&make_line(1, &0x1002u16.to_be_bytes(), &[0xEE, 0xFF]));
        overlap.push_str("S9030000FC\n");
        let err = decode_srec(&overlap).unwrap_err();
        assert!(err.contains("overlapping"), "unexpected error: {err}");

        let mut overflow = String::from("S0030000FC\n");
        overflow.push_str(&make_line(
            3,
            &0xFFFF_FFFEu32.to_be_bytes(),
            &[0x01, 0x02, 0x03, 0x04],
        ));
        overflow.push_str(&make_line(7, &0x0000_0000u32.to_be_bytes(), &[]));
        let err = decode_srec(&overflow).unwrap_err();
        assert!(err.contains("overflows 32-bit"), "unexpected error: {err}");
    }

    #[test]
    fn decode_srec_rejects_oversized_invalid_hex_and_bad_checksum() {
        // 261 decoded bytes (> 260 stack buffer) with valid hex -> byte count mismatch.
        let mut oversized_valid = String::from("S3FF");
        oversized_valid.push_str(&"AA".repeat(260));
        oversized_valid.push_str("\nS70500000000FA\n");
        let err = decode_srec(&oversized_valid).unwrap_err();
        assert!(
            err.contains("byte count mismatch"),
            "unexpected error: {err}"
        );
        assert!(
            err.contains("header says 255, got 260"),
            "unexpected error: {err}"
        );

        // 261 decoded bytes with invalid hex -> invalid hex byte error.
        let mut oversized_bad_hex = String::from("S3FF");
        oversized_bad_hex.push_str(&"AA".repeat(259));
        oversized_bad_hex.push_str("ZZ\nS70500000000FA\n");
        let err = decode_srec(&oversized_bad_hex).unwrap_err();
        assert!(
            err.contains("invalid hex byte 'ZZ'"),
            "unexpected error: {err}"
        );

        // Normal-length invalid hex.
        let err = decode_srec("S1050000G123FF\nS9030000FC\n").unwrap_err();
        assert!(
            err.contains("invalid hex byte 'G1'"),
            "unexpected error: {err}"
        );

        // Bad checksum.
        let err = decode_srec("S1040000AA00\nS9030000FC\n").unwrap_err();
        assert!(err.contains("checksum mismatch"), "unexpected error: {err}");
    }

    #[test]
    fn srec_variant_max_record_width_matches_address_length() {
        assert_eq!(SrecVariant::S19.max_record_width(), 252);
        assert_eq!(SrecVariant::S28.max_record_width(), 251);
        assert_eq!(SrecVariant::S37.max_record_width(), 250);
    }
}
