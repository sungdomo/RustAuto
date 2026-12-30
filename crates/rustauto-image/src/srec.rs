//! Deterministic Motorola S-Record (S19, S28, S37) encoder and decoder.

use crate::{FlashImage, Region};
use std::fmt::Write as _;

/// Default data bytes per Motorola S-Record line.
pub const DEFAULT_SREC_WIDTH: usize = 16;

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

fn push_srec_line(out: &mut String, rec_type: u8, addr_bytes: &[u8], payload: &[u8]) {
    let count = (addr_bytes.len() + payload.len() + 1) as u8;
    let mut sum = count;
    let _ = write!(out, "S{rec_type}{count:02X}");
    for &b in addr_bytes {
        sum = sum.wrapping_add(b);
        let _ = write!(out, "{b:02X}");
    }
    for &b in payload {
        sum = sum.wrapping_add(b);
        let _ = write!(out, "{b:02X}");
    }
    let checksum = !sum;
    let _ = writeln!(out, "{checksum:02X}");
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
    let max_width = 255 - addr_len - 1;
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

    let mut out = String::new();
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

    let term_addr = if u64::from(image.entry()) <= max_addr {
        image.entry()
    } else {
        0
    };
    let term_buf = encode_addr(term_addr, opts.variant);
    push_srec_line(
        &mut out,
        opts.variant.term_type(),
        &term_buf[..addr_len],
        &[],
    );

    Ok(out)
}

/// Decoded Motorola S-Record content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedSrec {
    pub regions: Vec<Region>,
    pub start_address: Option<u32>,
}

fn parse_hex_byte(s: &str, line_no: usize) -> Result<u8, String> {
    u8::from_str_radix(s, 16)
        .map_err(|_| format!("invalid hex byte '{s}' on S-Record line {line_no}"))
}

/// Decode and validate Motorola S-Record text (`S0`..`S9`) into merged sorted regions.
pub fn decode_srec(text: &str) -> Result<DecodedSrec, String> {
    let mut raw_regions: Vec<Region> = Vec::new();
    let mut start_address: Option<u32> = None;
    let mut saw_term = false;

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
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        for pair in (0..hex.len()).step_by(2) {
            bytes.push(parse_hex_byte(&hex[pair..pair + 2], line_no)?);
        }
        let count = usize::from(bytes[0]);
        if bytes.len() != count + 1 {
            return Err(format!(
                "S-Record byte count mismatch on line {line_no}: header says {count}, got {}",
                bytes.len() - 1
            ));
        }
        let sum = bytes[..bytes.len() - 1]
            .iter()
            .fold(0u8, |acc, &b| acc.wrapping_add(b));
        let expected_cksum = !sum;
        let actual_cksum = *bytes.last().unwrap_or(&0);
        if actual_cksum != expected_cksum {
            return Err(format!(
                "S-Record checksum mismatch on line {line_no}: got 0x{actual_cksum:02X}, expected 0x{expected_cksum:02X}"
            ));
        }

        let body = &bytes[1..bytes.len() - 1];
        match rec_type {
            0 | 5 | 6 => {
                // Header or record count record.
            }
            1 => {
                if body.len() < 2 {
                    return Err(format!("truncated S1 record on line {line_no}"));
                }
                let addr = u32::from(u16::from_be_bytes([body[0], body[1]]));
                let data = &body[2..];
                if !data.is_empty() {
                    raw_regions.push(Region {
                        start: addr,
                        data: data.to_vec(),
                    });
                }
            }
            2 => {
                if body.len() < 3 {
                    return Err(format!("truncated S2 record on line {line_no}"));
                }
                let addr = u32::from_be_bytes([0, body[0], body[1], body[2]]);
                let data = &body[3..];
                if !data.is_empty() {
                    raw_regions.push(Region {
                        start: addr,
                        data: data.to_vec(),
                    });
                }
            }
            3 => {
                if body.len() < 4 {
                    return Err(format!("truncated S3 record on line {line_no}"));
                }
                let addr = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let data = &body[4..];
                if !data.is_empty() {
                    raw_regions.push(Region {
                        start: addr,
                        data: data.to_vec(),
                    });
                }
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

    #[test]
    fn decode_srec_rejects_even_length_non_ascii_without_panic() {
        let err = decode_srec("S1éééé\n").expect_err("non-ASCII S-Record line must fail cleanly");
        assert!(err.contains("non-ASCII"), "unexpected error: {err}");
    }
}
