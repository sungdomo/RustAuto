//! Deterministic raw binary (`.bin`) image encoder.

use crate::FlashImage;

/// Default maximum contiguous `.bin` image span (256 MiB) to prevent accidental
/// multi-gigabyte allocations on sparse ECU memory maps (e.g. PFLASH + UCB/OPBT).
pub const DEFAULT_MAX_BIN_BYTES: u64 = 256 * 1024 * 1024;

/// Options controlling raw binary (`.bin`) output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinOptions {
    /// Fill byte used for gaps between non-adjacent segments.
    /// Defaults to `0x00` (matching `llvm-objcopy -O binary`).
    pub gap_fill_byte: u8,
    /// Maximum allowed output span in bytes before returning an error.
    pub max_bytes: u64,
}

impl Default for BinOptions {
    fn default() -> Self {
        Self {
            gap_fill_byte: 0x00,
            max_bytes: DEFAULT_MAX_BIN_BYTES,
        }
    }
}

/// Encode `image` into a contiguous raw binary buffer spanning `[lowest_addr, highest_addr)`.
pub fn encode_bin(image: &FlashImage, opts: &BinOptions) -> Result<Vec<u8>, String> {
    let regions = image.regions();
    if regions.is_empty() {
        return Ok(Vec::new());
    }

    let base = u64::from(regions[0].start);
    let last_region = &regions[regions.len() - 1];
    let end = u64::from(last_region.start) + last_region.data.len() as u64;
    let span = end.saturating_sub(base);

    if span > opts.max_bytes {
        return Err(format!(
            "raw binary image span 0x{base:08x}..0x{end:08x} ({span} bytes) exceeds limit of {} bytes; \
             use --range <START>..<END> to select a contiguous Flash window (or emit --hex / --srec for sparse ECU maps)",
            opts.max_bytes
        ));
    }

    let total_len = usize::try_from(span)
        .map_err(|_| format!("raw binary span {span} exceeds host address space"))?;
    let mut out = vec![opts.gap_fill_byte; total_len];

    for region in regions {
        let offset = (u64::from(region.start) - base) as usize;
        out[offset..offset + region.data.len()].copy_from_slice(&region.data);
    }

    Ok(out)
}
