/// 4-byte magic prefix for RustAuto binary timing trace streams (`"RAPR"`).
pub const RAPR_MAGIC: [u8; 4] = *b"RAPR";

/// Supported binary timing trace format version (`1`).
pub const RAPR_VERSION: u16 = 1;

/// Fixed byte size of the `RAPR` v1 header (`32` bytes).
pub const RAPR_HEADER_SIZE: usize = 32;

/// Fixed byte size of each `RAPR` v1 span record (`40` bytes).
pub const RAPR_SPAN_RECORD_SIZE: usize = 40;

/// Compute the total serialized byte length (`32 + record_count * record_size`) from
/// a 32-byte `RAPR` v1 header slice.
pub fn parse_rapr_header_total_len(header: &[u8]) -> Result<usize, String> {
    if header.len() < RAPR_HEADER_SIZE {
        return Err(format!(
            "RAPR header too small: {} bytes (minimum {RAPR_HEADER_SIZE})",
            header.len()
        ));
    }
    if header[0..4] != RAPR_MAGIC {
        return Err("invalid RAPR trace magic bytes (expected 'RAPR')".to_string());
    }
    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != RAPR_VERSION {
        return Err(format!(
            "unsupported RAPR trace format version {version} (expected {RAPR_VERSION})"
        ));
    }
    let record_count = u32::from_le_bytes([header[16], header[17], header[18], header[19]]);
    let record_size = u32::from_le_bytes([header[24], header[25], header[26], header[27]]);
    if (record_size as usize) != RAPR_SPAN_RECORD_SIZE {
        return Err(format!(
            "unsupported RAPR span record size {record_size} (expected {RAPR_SPAN_RECORD_SIZE})"
        ));
    }
    (record_count as usize)
        .checked_mul(record_size as usize)
        .and_then(|n| n.checked_add(RAPR_HEADER_SIZE))
        .ok_or_else(|| "RAPR trace record_count overflow".to_string())
}
