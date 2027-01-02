//! Address-space comparison for [`FlashImage`] values.
//!
//! Performs a deterministic two-pointer sweep over sorted, non-overlapping
//! [`Region`] slices so record layout differences (Intel HEX vs Motorola S-Record
//! vs ELF32 vs addressed BIN, line width, record ordering) never cause false
//! positives.

use crate::{AddressRange, DEFAULT_MAX_BIN_BYTES, FlashImage, Region};

/// Maximum number of preview bytes captured per diff span to bound memory usage.
pub const DIFF_PREVIEW_BYTES: usize = 16;

/// Configuration options for [`FlashImage::diff`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiffOptions {
    /// Optional address window `[start, end)` to restrict the comparison to.
    pub window: Option<AddressRange>,
    /// Address ranges excluded from the comparison.
    pub ignore_ranges: Vec<AddressRange>,
    /// Optional fill byte used to normalize unpopulated gaps in either image.
    ///
    /// When set to `Some(fill)`, bytes that exist in only one image and equal
    /// `fill` are treated as matching the unpopulated gap in the other image.
    pub fill_byte: Option<u8>,
    /// When `true`, also compare image entry-point / start linear addresses.
    pub compare_entry: bool,
}

/// Classification of a single contiguous difference span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    /// Address span populated only in the right (new) image.
    Added,
    /// Address span populated only in the left (baseline) image.
    Removed,
    /// Address span populated in both images with differing byte values.
    Modified,
}

impl DiffKind {
    /// Canonical lowercase label for reports and JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Modified => "modified",
        }
    }
}

/// A single contiguous address span where two flash images differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffSpan {
    /// Whether bytes were added, removed, or modified.
    pub kind: DiffKind,
    /// Exact half-open address span `[start, end)` of the difference.
    pub range: AddressRange,
    /// Leading bytes (up to [`DIFF_PREVIEW_BYTES`]) from the left image.
    pub left_preview: Vec<u8>,
    /// Leading bytes (up to [`DIFF_PREVIEW_BYTES`]) from the right image.
    pub right_preview: Vec<u8>,
}

/// Entry-point address mismatch recorded when [`DiffOptions::compare_entry`] is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryDiff {
    pub left: Option<u32>,
    pub right: Option<u32>,
}

/// Complete deterministic result of comparing two [`FlashImage`] values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffReport {
    /// Address-ordered list of added, removed, and modified spans.
    pub spans: Vec<DiffSpan>,
    /// Total number of bytes present only in the right image.
    pub added_bytes: u64,
    /// Total number of bytes present only in the left image.
    pub removed_bytes: u64,
    /// Total number of bytes present in both images with differing values.
    pub modified_bytes: u64,
    /// Total number of bytes that matched across both images.
    pub equal_bytes: u64,
    /// Total effective bytes evaluated from the left image (after window & ignore filters).
    pub left_bytes: u64,
    /// Total effective bytes evaluated from the right image (after window & ignore filters).
    pub right_bytes: u64,
    /// Optional entry-point mismatch when [`DiffOptions::compare_entry`] is enabled.
    pub entry_diff: Option<EntryDiff>,
}

impl DiffReport {
    /// Returns `true` if no byte differences and no entry-point differences were found.
    #[must_use]
    pub fn is_equal(&self) -> bool {
        self.spans.is_empty() && self.entry_diff.is_none()
    }

    /// Total number of differing bytes across all spans.
    #[must_use]
    pub const fn total_diff_bytes(&self) -> u64 {
        self.added_bytes + self.removed_bytes + self.modified_bytes
    }
}

#[derive(Debug, Clone, Copy)]
struct RegionView<'a> {
    start: u32,
    data: &'a [u8],
}

impl<'a> RegionView<'a> {
    fn end(self) -> u64 {
        u64::from(self.start) + self.data.len() as u64
    }
}

/// Compare two [`FlashImage`] instances by physical address using a two-pointer sweep.
pub fn diff_images(
    left: &FlashImage,
    right: &FlashImage,
    opts: &DiffOptions,
) -> Result<DiffReport, String> {
    if let Some(window) = opts.window
        && window.len() > DEFAULT_MAX_BIN_BYTES
    {
        return Err(format!(
            "diff --range 0x{:08x}..0x{:08x} spans {} bytes (limit: {DEFAULT_MAX_BIN_BYTES} bytes)",
            window.start,
            window.end,
            window.len()
        ));
    }
    if left.total_bytes() > DEFAULT_MAX_BIN_BYTES {
        return Err(format!(
            "left image size ({} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes",
            left.total_bytes()
        ));
    }
    if right.total_bytes() > DEFAULT_MAX_BIN_BYTES {
        return Err(format!(
            "right image size ({} bytes) exceeds limit: {DEFAULT_MAX_BIN_BYTES} bytes",
            right.total_bytes()
        ));
    }

    let ignores = coalesce_ranges(&opts.ignore_ranges);
    let left_views = build_views(left.regions(), opts.window, &ignores);
    let right_views = build_views(right.regions(), opts.window, &ignores);

    let left_bytes: u64 = left_views.iter().map(|v| v.data.len() as u64).sum();
    let right_bytes: u64 = right_views.iter().map(|v| v.data.len() as u64).sum();

    let mut spans: Vec<DiffSpan> = Vec::new();
    let mut added_bytes: u64 = 0;
    let mut removed_bytes: u64 = 0;
    let mut modified_bytes: u64 = 0;
    let mut equal_bytes: u64 = 0;

    let mut i = 0usize;
    let mut j = 0usize;
    let mut l_off = 0usize;
    let mut r_off = 0usize;

    while i < left_views.len() || j < right_views.len() {
        let l_opt = left_views.get(i).copied();
        let r_opt = right_views.get(j).copied();

        match (l_opt, r_opt) {
            (Some(lv), None) => {
                let addr = u64::from(lv.start) + l_off as u64;
                let slice = &lv.data[l_off..];
                emit_single_sided(
                    &mut spans,
                    DiffKind::Removed,
                    addr,
                    slice,
                    opts.fill_byte,
                    &mut removed_bytes,
                    &mut equal_bytes,
                );
                i += 1;
                l_off = 0;
            }
            (None, Some(rv)) => {
                let addr = u64::from(rv.start) + r_off as u64;
                let slice = &rv.data[r_off..];
                emit_single_sided(
                    &mut spans,
                    DiffKind::Added,
                    addr,
                    slice,
                    opts.fill_byte,
                    &mut added_bytes,
                    &mut equal_bytes,
                );
                j += 1;
                r_off = 0;
            }
            (Some(lv), Some(rv)) => {
                let l_addr = u64::from(lv.start) + l_off as u64;
                let l_end = lv.end();
                let r_addr = u64::from(rv.start) + r_off as u64;
                let r_end = rv.end();

                if l_addr < r_addr {
                    let seg_end = l_end.min(r_addr);
                    let len = (seg_end - l_addr) as usize;
                    let slice = &lv.data[l_off..l_off + len];
                    emit_single_sided(
                        &mut spans,
                        DiffKind::Removed,
                        l_addr,
                        slice,
                        opts.fill_byte,
                        &mut removed_bytes,
                        &mut equal_bytes,
                    );
                    l_off += len;
                    if l_off == lv.data.len() {
                        i += 1;
                        l_off = 0;
                    }
                } else if r_addr < l_addr {
                    let seg_end = r_end.min(l_addr);
                    let len = (seg_end - r_addr) as usize;
                    let slice = &rv.data[r_off..r_off + len];
                    emit_single_sided(
                        &mut spans,
                        DiffKind::Added,
                        r_addr,
                        slice,
                        opts.fill_byte,
                        &mut added_bytes,
                        &mut equal_bytes,
                    );
                    r_off += len;
                    if r_off == rv.data.len() {
                        j += 1;
                        r_off = 0;
                    }
                } else {
                    let seg_end = l_end.min(r_end);
                    let len = (seg_end - l_addr) as usize;
                    let l_slice = &lv.data[l_off..l_off + len];
                    let r_slice = &rv.data[r_off..r_off + len];
                    emit_overlapping(
                        &mut spans,
                        l_addr,
                        l_slice,
                        r_slice,
                        &mut modified_bytes,
                        &mut equal_bytes,
                    );
                    l_off += len;
                    r_off += len;
                    if l_off == lv.data.len() {
                        i += 1;
                        l_off = 0;
                    }
                    if r_off == rv.data.len() {
                        j += 1;
                        r_off = 0;
                    }
                }
            }
            (None, None) => break,
        }
    }

    let entry_diff = if opts.compare_entry && left.entry() != right.entry() {
        Some(EntryDiff {
            left: left.entry(),
            right: right.entry(),
        })
    } else {
        None
    };

    Ok(DiffReport {
        spans,
        added_bytes,
        removed_bytes,
        modified_bytes,
        equal_bytes,
        left_bytes,
        right_bytes,
        entry_diff,
    })
}

fn coalesce_ranges(ranges: &[AddressRange]) -> Vec<(u64, u64)> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let mut intervals: Vec<(u64, u64)> =
        ranges.iter().map(|r| (u64::from(r.start), r.end)).collect();
    intervals.sort_by_key(|&(s, e)| (s, e));
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(intervals.len());
    for (s, e) in intervals {
        if let Some(last) = merged.last_mut()
            && s <= last.1
        {
            last.1 = last.1.max(e);
            continue;
        }
        merged.push((s, e));
    }
    merged
}

fn build_views<'a>(
    regions: &'a [Region],
    window: Option<AddressRange>,
    ignores: &[(u64, u64)],
) -> Vec<RegionView<'a>> {
    let mut views = Vec::with_capacity(regions.len());
    let mut ig_idx = 0usize;

    for region in regions {
        let r_start = u64::from(region.start);
        let r_end = region.end();
        let (mut cur_start, cur_end) = match window {
            Some(win) => {
                let lo = r_start.max(u64::from(win.start));
                let hi = r_end.min(win.end);
                if lo >= hi {
                    continue;
                }
                (lo, hi)
            }
            None => (r_start, r_end),
        };

        while ig_idx < ignores.len() && ignores[ig_idx].1 <= cur_start {
            ig_idx += 1;
        }

        let mut k = ig_idx;
        while k < ignores.len() && cur_start < cur_end {
            let (ig_s, ig_e) = ignores[k];
            if ig_s >= cur_end {
                break;
            }
            if ig_s > cur_start {
                let off_s = (cur_start - r_start) as usize;
                let off_e = (ig_s - r_start) as usize;
                views.push(RegionView {
                    start: cur_start as u32,
                    data: &region.data[off_s..off_e],
                });
            }
            cur_start = cur_start.max(ig_e);
            if ig_e <= cur_end {
                k += 1;
            } else {
                break;
            }
        }

        if cur_start < cur_end {
            let off_s = (cur_start - r_start) as usize;
            let off_e = (cur_end - r_start) as usize;
            views.push(RegionView {
                start: cur_start as u32,
                data: &region.data[off_s..off_e],
            });
        }
    }

    views
}

fn push_span(
    spans: &mut Vec<DiffSpan>,
    kind: DiffKind,
    start: u64,
    end: u64,
    left_bytes: &[u8],
    right_bytes: &[u8],
) {
    debug_assert!(end > start);
    if let Some(last) = spans.last_mut()
        && last.kind == kind
        && last.range.end == start
    {
        last.range.end = end;
        if last.left_preview.len() < DIFF_PREVIEW_BYTES && !left_bytes.is_empty() {
            let take = (DIFF_PREVIEW_BYTES - last.left_preview.len()).min(left_bytes.len());
            last.left_preview.extend_from_slice(&left_bytes[..take]);
        }
        if last.right_preview.len() < DIFF_PREVIEW_BYTES && !right_bytes.is_empty() {
            let take = (DIFF_PREVIEW_BYTES - last.right_preview.len()).min(right_bytes.len());
            last.right_preview.extend_from_slice(&right_bytes[..take]);
        }
        return;
    }

    let left_preview = left_bytes[..left_bytes.len().min(DIFF_PREVIEW_BYTES)].to_vec();
    let right_preview = right_bytes[..right_bytes.len().min(DIFF_PREVIEW_BYTES)].to_vec();
    spans.push(DiffSpan {
        kind,
        range: AddressRange {
            start: start as u32,
            end,
        },
        left_preview,
        right_preview,
    });
}

fn emit_single_sided(
    spans: &mut Vec<DiffSpan>,
    kind: DiffKind,
    start_addr: u64,
    slice: &[u8],
    fill_byte: Option<u8>,
    diff_counter: &mut u64,
    equal_counter: &mut u64,
) {
    match fill_byte {
        None => {
            let end_addr = start_addr + slice.len() as u64;
            match kind {
                DiffKind::Removed => push_span(spans, kind, start_addr, end_addr, slice, &[]),
                DiffKind::Added => push_span(spans, kind, start_addr, end_addr, &[], slice),
                DiffKind::Modified => unreachable!(),
            }
            *diff_counter += slice.len() as u64;
        }
        Some(fill) => {
            let mut idx = 0usize;
            while idx < slice.len() {
                if slice[idx] == fill {
                    let run_start = idx;
                    while idx < slice.len() && slice[idx] == fill {
                        idx += 1;
                    }
                    *equal_counter += (idx - run_start) as u64;
                } else {
                    let run_start = idx;
                    while idx < slice.len() && slice[idx] != fill {
                        idx += 1;
                    }
                    let sub = &slice[run_start..idx];
                    let s_addr = start_addr + run_start as u64;
                    let e_addr = start_addr + idx as u64;
                    match kind {
                        DiffKind::Removed => push_span(spans, kind, s_addr, e_addr, sub, &[]),
                        DiffKind::Added => push_span(spans, kind, s_addr, e_addr, &[], sub),
                        DiffKind::Modified => unreachable!(),
                    }
                    *diff_counter += sub.len() as u64;
                }
            }
        }
    }
}

fn emit_overlapping(
    spans: &mut Vec<DiffSpan>,
    start_addr: u64,
    l_slice: &[u8],
    r_slice: &[u8],
    modified_counter: &mut u64,
    equal_counter: &mut u64,
) {
    debug_assert_eq!(l_slice.len(), r_slice.len());
    if l_slice == r_slice {
        *equal_counter += l_slice.len() as u64;
        return;
    }

    let mut idx = 0usize;
    while idx < l_slice.len() {
        if l_slice[idx] == r_slice[idx] {
            let run_start = idx;
            while idx < l_slice.len() && l_slice[idx] == r_slice[idx] {
                idx += 1;
            }
            *equal_counter += (idx - run_start) as u64;
        } else {
            let run_start = idx;
            while idx < l_slice.len() && l_slice[idx] != r_slice[idx] {
                idx += 1;
            }
            let s_addr = start_addr + run_start as u64;
            let e_addr = start_addr + idx as u64;
            push_span(
                spans,
                DiffKind::Modified,
                s_addr,
                e_addr,
                &l_slice[run_start..idx],
                &r_slice[run_start..idx],
            );
            *modified_counter += (idx - run_start) as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IhexOptions, SrecOptions, SrecVariant};

    fn make_img(entry: Option<u32>, regions: Vec<(u32, Vec<u8>)>) -> FlashImage {
        let regs = regions
            .into_iter()
            .map(|(start, data)| Region { start, data })
            .collect();
        FlashImage::from_regions(0, entry, regs).unwrap()
    }

    #[test]
    fn equal_images_across_hex_and_srec_formats_report_zero_diffs() {
        let base = make_img(
            Some(0x8000_0000),
            vec![
                (0x8000_0000, (0u8..48).collect()),
                (0x8000_0100, vec![0xDE, 0xAD, 0xBE, 0xEF]),
            ],
        );
        let hex = base
            .to_ihex(&IhexOptions {
                record_width: 16,
                emit_start_address: true,
            })
            .unwrap();
        let srec = base
            .to_srec(&SrecOptions {
                variant: SrecVariant::S37,
                record_width: 32,
            })
            .unwrap();

        let from_hex = FlashImage::from_ihex(&hex).unwrap();
        let from_srec = FlashImage::from_srec(&srec).unwrap();

        let report = from_hex
            .diff(
                &from_srec,
                &DiffOptions {
                    compare_entry: true,
                    ..DiffOptions::default()
                },
            )
            .unwrap();
        assert!(report.is_equal());
        assert_eq!(report.equal_bytes, 52);
        assert_eq!(report.total_diff_bytes(), 0);
        assert_eq!(report.entry_diff, None);
    }

    #[test]
    fn reports_added_removed_and_modified_spans_with_exact_addresses() {
        let left = make_img(
            Some(0x8000_0000),
            vec![
                (0x8000_0000, vec![0x01, 0x02, 0x03, 0x04]),
                (0x8000_0010, vec![0xAA, 0xBB, 0xCC, 0xDD]),
            ],
        );
        let right = make_img(
            Some(0x8000_0000),
            vec![
                (0x8000_0002, vec![0x03, 0xFF, 0x05, 0x06]),
                (0x8000_0020, vec![0x11, 0x22]),
            ],
        );

        let report = left.diff(&right, &DiffOptions::default()).unwrap();
        assert!(!report.is_equal());
        assert_eq!(report.spans.len(), 5);

        assert_eq!(report.spans[0].kind, DiffKind::Removed);
        assert_eq!(
            report.spans[0].range,
            AddressRange::new(0x8000_0000, 0x8000_0002).unwrap()
        );
        assert_eq!(report.spans[0].left_preview, vec![0x01, 0x02]);

        assert_eq!(report.spans[1].kind, DiffKind::Modified);
        assert_eq!(
            report.spans[1].range,
            AddressRange::new(0x8000_0003, 0x8000_0004).unwrap()
        );
        assert_eq!(report.spans[1].left_preview, vec![0x04]);
        assert_eq!(report.spans[1].right_preview, vec![0xFF]);

        assert_eq!(report.spans[2].kind, DiffKind::Added);
        assert_eq!(
            report.spans[2].range,
            AddressRange::new(0x8000_0004, 0x8000_0006).unwrap()
        );
        assert_eq!(report.spans[2].right_preview, vec![0x05, 0x06]);

        assert_eq!(report.spans[3].kind, DiffKind::Removed);
        assert_eq!(
            report.spans[3].range,
            AddressRange::new(0x8000_0010, 0x8000_0014).unwrap()
        );

        assert_eq!(report.spans[4].kind, DiffKind::Added);
        assert_eq!(
            report.spans[4].range,
            AddressRange::new(0x8000_0020, 0x8000_0022).unwrap()
        );

        assert_eq!(report.equal_bytes, 1);
        assert_eq!(report.removed_bytes, 6);
        assert_eq!(report.modified_bytes, 1);
        assert_eq!(report.added_bytes, 4);
    }

    #[test]
    fn supports_window_ignore_range_fill_byte_and_entry_comparison() {
        let left = make_img(
            Some(0x8000_0000),
            vec![(
                0x8000_0000,
                vec![0x10, 0x20, 0xAA, 0xBB, 0x30, 0x40, 0xFF, 0xFF],
            )],
        );
        let right = make_img(
            Some(0x8000_0004),
            vec![
                (0x8000_0000, vec![0x10, 0x20, 0xCC, 0xDD, 0x30, 0x40]),
                (0x8000_0100, vec![0x99, 0x88]),
            ],
        );

        // With window, ignore-range for calibration bytes [0x80000002..0x80000004], and fill_byte 0xFF:
        let opts = DiffOptions {
            window: Some(AddressRange::new(0x8000_0000, 0x8000_0010).unwrap()),
            ignore_ranges: vec![AddressRange::new(0x8000_0002, 0x8000_0004).unwrap()],
            fill_byte: Some(0xFF),
            compare_entry: false,
        };
        let report = left.diff(&right, &opts).unwrap();
        assert!(report.is_equal(), "expected equal, got {report:?}");
        assert_eq!(report.equal_bytes, 6);

        // Enabling compare_entry surfaces the entry point mismatch.
        let report_entry = left
            .diff(
                &right,
                &DiffOptions {
                    compare_entry: true,
                    ..opts
                },
            )
            .unwrap();
        assert!(!report_entry.is_equal());
        assert_eq!(
            report_entry.entry_diff,
            Some(EntryDiff {
                left: Some(0x8000_0000),
                right: Some(0x8000_0004),
            })
        );

        // Comparing an explicit 0x0000_0000 entry against an absent (None) entry reports a mismatch.
        let zero_entry = make_img(Some(0x0000_0000), vec![(0x0000_0000, vec![0x10, 0x20])]);
        let absent_entry = make_img(None, vec![(0x0000_0000, vec![0x10, 0x20])]);
        let zero_vs_none = zero_entry
            .diff(
                &absent_entry,
                &DiffOptions {
                    compare_entry: true,
                    ..DiffOptions::default()
                },
            )
            .unwrap();
        assert!(!zero_vs_none.is_equal());
        assert_eq!(
            zero_vs_none.entry_diff,
            Some(EntryDiff {
                left: Some(0x0000_0000),
                right: None,
            })
        );
    }

    #[test]
    fn rejects_oversized_diff_window() {
        let img = make_img(None, vec![(0x8000_0000, vec![0x01, 0x02])]);
        let err = img
            .diff(
                &img,
                &DiffOptions {
                    window: Some(AddressRange::new(0x8000_0000, 0xFFFF_0000).unwrap()),
                    ..DiffOptions::default()
                },
            )
            .unwrap_err();
        assert!(err.contains("limit:"), "{err}");
    }
}
