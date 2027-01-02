use crate::{BudgetConfig, BudgetEvaluation, BudgetViolation, RenderOptions, csv_escape};
use rustauto_elf::{
    DEFAULT_MAX_RETENTION_DEPTH, GcDiscardedSection, LldMapReport, LldOverflowMessage,
    MapPaddingGap, MemoryRegion, PlacementKind, RetentionChain, build_retention_chain,
    demangle_or_raw, demangle_symbol, extract_crate_name,
};
use rustauto_targets::json::JsonValue;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Options controlling LLD map and overflow analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapAnalysisOptions {
    pub demangle: bool,
    pub why_symbols: Vec<String>,
    pub max_retention_depth: usize,
    pub overflow_messages: Vec<LldOverflowMessage>,
}

impl Default for MapAnalysisOptions {
    fn default() -> Self {
        Self {
            demangle: false,
            why_symbols: Vec::new(),
            max_retention_depth: DEFAULT_MAX_RETENTION_DEPTH,
            overflow_messages: Vec::new(),
        }
    }
}

/// Output section attributed to a memory region (or unmapped) from an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSectionAttribution {
    pub name: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub align: u64,
    pub placement: PlacementKind,
    pub padding_bytes: u64,
    pub input_count: usize,
}

/// Aggregated archive/object member contribution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveMemberUsage {
    pub archive: Option<String>,
    pub object: String,
    pub member_key: String,
    pub bytes: u64,
    pub padding_bytes: u64,
    pub section_count: usize,
    pub region: Option<String>,
}

/// Symbol contribution extracted from an LLD `-Map` file, enriched with optional `--cref` retention chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSymbolUsage {
    pub name: String,
    pub demangled_name: Option<String>,
    pub crate_name: Option<String>,
    pub region: Option<String>,
    pub output_section: String,
    pub member_key: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub placement: PlacementKind,
    pub retention_chain: Option<RetentionChain>,
}

/// Per-region utilization and attribution derived from an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq)]
pub struct MapRegionUsage {
    pub region: MemoryRegion,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub overflow_bytes: u64,
    pub used_percent: f64,
    pub padding_bytes: u64,
    pub sections: Vec<MapSectionAttribution>,
    pub archive_members: Vec<ArchiveMemberUsage>,
    pub symbols: Vec<MapSymbolUsage>,
    pub padding_gaps: Vec<MapPaddingGap>,
}

/// Aggregated `--print-gc-sections` discarded section summary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GcSummary {
    pub total_discarded: usize,
    pub by_member: Vec<(String, usize)>,
    pub sections: Vec<GcDiscardedSection>,
}

/// Complete map and overflow analysis report.
#[derive(Debug, Clone, PartialEq)]
pub struct MapAnalysisReport {
    pub regions: Vec<MapRegionUsage>,
    pub unmapped_sections: Vec<MapSectionAttribution>,
    pub top_archives: Vec<ArchiveMemberUsage>,
    pub top_symbols: Vec<MapSymbolUsage>,
    pub padding_gaps: Vec<MapPaddingGap>,
    pub total_padding_bytes: u64,
    pub total_flash_used: u64,
    pub total_ram_used: u64,
    pub has_cref: bool,
    pub why_chains: Vec<RetentionChain>,
    pub missing_why_symbols: Vec<String>,
    pub gc_summary: GcSummary,
    pub overflow_messages: Vec<LldOverflowMessage>,
    pub overflowing_region_count: usize,
}

fn is_non_alloc_metadata_section(name: &str, vma: u64, lma: u64) -> bool {
    if vma != 0 || lma != 0 {
        return false;
    }
    name.starts_with(".debug")
        || name == ".comment"
        || name == ".symtab"
        || name == ".strtab"
        || name == ".shstrtab"
        || name == ".stack_sizes"
        || name.starts_with(".rela.")
        || name.starts_with(".rel.")
        || name.starts_with(".llvm.")
        || name == ".ARM.attributes"
        || name == ".riscv.attributes"
}

fn find_owning_region(
    regions: &[MemoryRegion],
    region_max_end: &[u64],
    addr: u64,
    size: u64,
    align: u64,
) -> Option<usize> {
    if let Some(idx) = regions.iter().position(|r| r.contains_range(addr, size)) {
        return Some(idx);
    }
    if let Some(idx) = regions.iter().position(|r| r.contains_addr(addr)) {
        return Some(idx);
    }
    // When a region has filled or overflowed (e.g. via --no-check-sections),
    // subsequent sections placed immediately after its high-water mark start
    // at or beyond region.end(). Attribute them to the overflowing region as
    // long as no other region starts between region.origin and addr.
    let slack = align.max(64);
    let mut best: Option<(usize, u64)> = None;
    for (idx, region) in regions.iter().enumerate() {
        let high_water = region_max_end[idx];
        let end = region.end();
        if high_water >= end
            && addr >= end
            && addr <= high_water.saturating_add(slack)
            && !regions
                .iter()
                .any(|other| other.origin > region.origin && other.origin <= addr)
        {
            let dist = addr.saturating_sub(high_water);
            if best.is_none_or(|(_, best_dist)| dist < best_dist) {
                best = Some((idx, dist));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn is_nobits_like_section(name: &str) -> bool {
    name == ".bss"
        || name.starts_with(".bss.")
        || name == ".sbss"
        || name.starts_with(".sbss.")
        || name == ".noinit"
        || name.starts_with(".noinit.")
        || name == ".stack"
        || name == ".heap"
        || name == ".csa"
}

fn sort_archives(items: &mut [ArchiveMemberUsage]) {
    items.sort_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.member_key.cmp(&b.member_key))
            .then_with(|| a.region.cmp(&b.region))
    });
}

fn sort_symbols(items: &mut [MapSymbolUsage]) {
    items.sort_by(|a, b| {
        b.size
            .cmp(&a.size)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.vma.cmp(&b.vma))
            .then_with(|| a.member_key.cmp(&b.member_key))
    });
}

fn sort_padding_gaps(gaps: &mut [MapPaddingGap]) {
    gaps.sort_by(|a, b| {
        b.size
            .cmp(&a.size)
            .then_with(|| a.output_section.cmp(&b.output_section))
            .then_with(|| a.vma.cmp(&b.vma))
    });
}

/// Analyze a parsed [`LldMapReport`] against declared [`MemoryRegion`]s.
pub fn analyze_lld_map(
    map: &LldMapReport,
    regions: &[MemoryRegion],
    opts: &MapAnalysisOptions,
) -> MapAnalysisReport {
    let mut region_sections: Vec<Vec<MapSectionAttribution>> = vec![Vec::new(); regions.len()];
    let mut region_archives: Vec<BTreeMap<String, ArchiveMemberUsage>> =
        vec![BTreeMap::new(); regions.len()];
    let mut region_symbols: Vec<Vec<MapSymbolUsage>> = vec![Vec::new(); regions.len()];
    let mut region_gaps: Vec<Vec<MapPaddingGap>> = vec![Vec::new(); regions.len()];
    let mut region_max_end: Vec<u64> = regions.iter().map(|r| r.origin).collect();

    let mut unmapped_sections: Vec<MapSectionAttribution> = Vec::new();
    let mut overall_archives: BTreeMap<String, ArchiveMemberUsage> = BTreeMap::new();
    let mut overall_symbols: Vec<MapSymbolUsage> = Vec::new();
    let mut overall_gaps: Vec<MapPaddingGap> = Vec::new();

    // Index padding gaps by output section name for fast per-section aggregation.
    let mut gaps_by_section: BTreeMap<&str, Vec<&MapPaddingGap>> = BTreeMap::new();
    for gap in &map.padding_gaps {
        gaps_by_section
            .entry(gap.output_section.as_str())
            .or_default()
            .push(gap);
    }

    let cref = map.cref.as_ref();

    for out in &map.output_sections {
        if out.size == 0 || is_non_alloc_metadata_section(&out.name, out.vma, out.lma) {
            continue;
        }

        let sec_gaps = gaps_by_section
            .get(out.name.as_str())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let sec_padding_bytes: u64 = sec_gaps
            .iter()
            .fold(0u64, |acc, g| acc.saturating_add(g.size));

        let vma_region = find_owning_region(regions, &region_max_end, out.vma, out.size, out.align);
        let raw_lma_region = if !is_nobits_like_section(&out.name) && out.lma != out.vma {
            find_owning_region(regions, &region_max_end, out.lma, out.size, out.align)
        } else {
            None
        };
        let distinct_lma_region = if raw_lma_region != vma_region {
            raw_lma_region
        } else {
            None
        };

        let mut placements: Vec<(PlacementKind, Option<usize>, u64)> =
            vec![(PlacementKind::Vma, vma_region, out.vma)];
        if !is_nobits_like_section(&out.name)
            && out.lma != out.vma
            && (distinct_lma_region.is_some() || raw_lma_region.is_none())
        {
            placements.push((PlacementKind::Lma, distinct_lma_region, out.lma));
        }

        // Record overall padding gaps once per allocatable output section.
        for g in sec_gaps {
            overall_gaps.push((*g).clone());
        }

        // Record overall archive & symbol contributions once per allocatable output section.
        let primary_region_name = vma_region.map(|i| regions[i].name.clone());
        for inp in &out.inputs {
            if inp.is_padding {
                continue;
            }
            let key = inp.member_key();
            let entry = overall_archives
                .entry(key.clone())
                .or_insert_with(|| ArchiveMemberUsage {
                    archive: inp.archive.clone(),
                    object: inp.object.clone(),
                    member_key: key.clone(),
                    bytes: 0,
                    padding_bytes: 0,
                    section_count: 0,
                    region: primary_region_name.clone(),
                });
            entry.bytes = entry.bytes.saturating_add(inp.size);
            entry.section_count += 1;

            for sym in &inp.symbols {
                if sym.size == 0 || sym.name.contains(" = ") {
                    continue;
                }
                let demangled_name = demangle_symbol(&sym.name);
                let crate_name = extract_crate_name(&sym.name);
                let retention_chain = cref
                    .and_then(|c| build_retention_chain(c, &sym.name, opts.max_retention_depth));
                overall_symbols.push(MapSymbolUsage {
                    name: sym.name.clone(),
                    demangled_name,
                    crate_name,
                    region: primary_region_name.clone(),
                    output_section: out.name.clone(),
                    member_key: key.clone(),
                    vma: sym.vma,
                    lma: sym.lma,
                    size: sym.size,
                    placement: PlacementKind::Vma,
                    retention_chain,
                });
            }
        }

        // Attribute to each matching region (VMA and optional distinct LMA).
        for (placement, reg_idx_opt, eff_addr) in placements {
            let attr = MapSectionAttribution {
                name: out.name.clone(),
                vma: out.vma,
                lma: out.lma,
                size: out.size,
                align: out.align,
                placement,
                padding_bytes: sec_padding_bytes,
                input_count: out.inputs.iter().filter(|i| !i.is_padding).count(),
            };

            let Some(reg_idx) = reg_idx_opt else {
                unmapped_sections.push(attr);
                continue;
            };

            let end_addr = eff_addr.saturating_add(out.size);
            if end_addr > region_max_end[reg_idx] {
                region_max_end[reg_idx] = end_addr;
            }
            region_sections[reg_idx].push(attr);
            for g in sec_gaps {
                region_gaps[reg_idx].push((*g).clone());
            }

            let reg_name = regions[reg_idx].name.clone();
            for inp in &out.inputs {
                if inp.is_padding {
                    continue;
                }
                let key = inp.member_key();
                let entry = region_archives[reg_idx]
                    .entry(key.clone())
                    .or_insert_with(|| ArchiveMemberUsage {
                        archive: inp.archive.clone(),
                        object: inp.object.clone(),
                        member_key: key.clone(),
                        bytes: 0,
                        padding_bytes: 0,
                        section_count: 0,
                        region: Some(reg_name.clone()),
                    });
                entry.bytes = entry.bytes.saturating_add(inp.size);
                entry.section_count += 1;

                for sym in &inp.symbols {
                    if sym.size == 0 || sym.name.contains(" = ") {
                        continue;
                    }
                    let demangled_name = demangle_symbol(&sym.name);
                    let crate_name = extract_crate_name(&sym.name);
                    let retention_chain = cref.and_then(|c| {
                        build_retention_chain(c, &sym.name, opts.max_retention_depth)
                    });
                    region_symbols[reg_idx].push(MapSymbolUsage {
                        name: sym.name.clone(),
                        demangled_name,
                        crate_name,
                        region: Some(reg_name.clone()),
                        output_section: out.name.clone(),
                        member_key: key.clone(),
                        vma: sym.vma,
                        lma: sym.lma,
                        size: sym.size,
                        placement,
                        retention_chain,
                    });
                }
            }
        }
    }

    let mut region_usages = Vec::with_capacity(regions.len());
    let mut total_flash_used = 0u64;
    let mut total_ram_used = 0u64;
    let mut overflowing_region_count = 0usize;

    for (idx, region) in regions.iter().enumerate() {
        let mut secs = std::mem::take(&mut region_sections[idx]);
        secs.sort_by(|a, b| {
            let a_addr = match a.placement {
                PlacementKind::Vma => a.vma,
                PlacementKind::Lma => a.lma,
            };
            let b_addr = match b.placement {
                PlacementKind::Vma => b.vma,
                PlacementKind::Lma => b.lma,
            };
            a_addr
                .cmp(&b_addr)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.placement.cmp(&b.placement))
        });

        let used_bytes: u64 = secs.iter().fold(0u64, |acc, s| acc.saturating_add(s.size));
        let padding_bytes: u64 = secs
            .iter()
            .fold(0u64, |acc, s| acc.saturating_add(s.padding_bytes));
        let free_bytes = region.length.saturating_sub(used_bytes);
        let size_overflow = used_bytes.saturating_sub(region.length);
        let addr_overflow = region_max_end[idx].saturating_sub(region.end());
        let overflow_bytes = size_overflow.max(addr_overflow);
        if overflow_bytes > 0 {
            overflowing_region_count += 1;
        }
        let used_percent = if region.length == 0 {
            0.0
        } else {
            (used_bytes as f64) * 100.0 / (region.length as f64)
        };

        if region.is_flash_like() {
            total_flash_used = total_flash_used.saturating_add(used_bytes);
        } else if region.is_ram_like() {
            total_ram_used = total_ram_used.saturating_add(used_bytes);
        }

        let mut archives: Vec<ArchiveMemberUsage> = std::mem::take(&mut region_archives[idx])
            .into_values()
            .collect();
        sort_archives(&mut archives);

        let mut syms = std::mem::take(&mut region_symbols[idx]);
        sort_symbols(&mut syms);

        let mut gaps = std::mem::take(&mut region_gaps[idx]);
        sort_padding_gaps(&mut gaps);

        region_usages.push(MapRegionUsage {
            region: region.clone(),
            used_bytes,
            free_bytes,
            overflow_bytes,
            used_percent,
            padding_bytes,
            sections: secs,
            archive_members: archives,
            symbols: syms,
            padding_gaps: gaps,
        });
    }

    let mut top_archives: Vec<ArchiveMemberUsage> = overall_archives.into_values().collect();
    sort_archives(&mut top_archives);
    sort_symbols(&mut overall_symbols);
    sort_padding_gaps(&mut overall_gaps);

    let total_padding_bytes: u64 = overall_gaps
        .iter()
        .fold(0u64, |acc, g| acc.saturating_add(g.size));

    // Resolve `--why <symbol>` retention chains.
    let mut why_chains = Vec::new();
    let mut missing_why_symbols = Vec::new();
    for sym in &opts.why_symbols {
        if let Some(c) = cref
            && let Some(chain) = build_retention_chain(c, sym, opts.max_retention_depth)
        {
            why_chains.push(chain);
        } else {
            missing_why_symbols.push(sym.clone());
        }
    }

    // Aggregate `--print-gc-sections` discarded sections.
    let mut gc_by_member: BTreeMap<String, usize> = BTreeMap::new();
    let mut gc_sections = map.gc_sections.clone();
    gc_sections.sort_by(|a, b| {
        a.member_key()
            .cmp(&b.member_key())
            .then_with(|| a.section.cmp(&b.section))
    });
    for g in &gc_sections {
        *gc_by_member.entry(g.member_key()).or_insert(0) += 1;
    }
    let mut by_member: Vec<(String, usize)> = gc_by_member.into_iter().collect();
    by_member.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let gc_summary = GcSummary {
        total_discarded: gc_sections.len(),
        by_member,
        sections: gc_sections,
    };

    MapAnalysisReport {
        regions: region_usages,
        unmapped_sections,
        top_archives,
        top_symbols: overall_symbols,
        padding_gaps: overall_gaps,
        total_padding_bytes,
        total_flash_used,
        total_ram_used,
        has_cref: cref.is_some(),
        why_chains,
        missing_why_symbols,
        gc_summary,
        overflow_messages: opts.overflow_messages.clone(),
        overflowing_region_count,
    }
}

/// Evaluate static `--budget` / `--max-usage` rules against a [`MapAnalysisReport`].
pub fn evaluate_map_budgets(report: &MapAnalysisReport, budget: &BudgetConfig) -> BudgetEvaluation {
    let mut eval = BudgetEvaluation {
        passed: true,
        violations: Vec::new(),
    };

    for (region_name, limit) in &budget.regions {
        if limit.max_delta_bytes.is_some() || limit.max_delta_percent.is_some() {
            eval.passed = false;
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: "delta budget rules require --baseline or diff mode".to_string(),
            });
            continue;
        }
        let Some(usage) = report
            .regions
            .iter()
            .find(|r| r.region.name == *region_name)
        else {
            eval.passed = false;
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!("budget references unknown region '{region_name}'"),
            });
            continue;
        };
        if let Some(max_b) = limit.max_bytes
            && usage.used_bytes > max_b
        {
            eval.passed = false;
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "used {} bytes exceeds max_bytes limit {} bytes",
                    usage.used_bytes, max_b
                ),
            });
        }
        if let Some(max_p) = limit.max_percent
            && usage.used_percent > max_p
        {
            eval.passed = false;
            eval.violations.push(BudgetViolation {
                region: region_name.clone(),
                message: format!(
                    "used {:.2}% exceeds max_percent limit {:.2}%",
                    usage.used_percent, max_p
                ),
            });
        }
    }

    if budget.fail_on_unmapped && !report.unmapped_sections.is_empty() {
        eval.passed = false;
        eval.violations.push(BudgetViolation {
            region: "<unmapped>".to_string(),
            message: format!(
                "{} allocatable map section(s) did not match any declared region",
                report.unmapped_sections.len()
            ),
        });
    }

    eval
}

fn filter_map_regions<'a>(
    report: &'a MapAnalysisReport,
    opts: &RenderOptions,
    overflow_only: bool,
) -> Vec<&'a MapRegionUsage> {
    let filter: BTreeSet<&str> = opts.regions.iter().map(String::as_str).collect();
    report
        .regions
        .iter()
        .filter(|r| {
            let region_ok = filter.is_empty() || filter.contains(r.region.name.as_str());
            let ov_ok = !overflow_only || r.overflow_bytes > 0;
            region_ok && ov_ok
        })
        .collect()
}

fn display_map_sym_name(sym: &MapSymbolUsage, demangle: bool) -> &str {
    if demangle {
        sym.demangled_name.as_deref().unwrap_or(&sym.name)
    } else {
        &sym.name
    }
}

fn top_limit(opts: &RenderOptions, default_limit: usize) -> usize {
    opts.top.unwrap_or(default_limit)
}

/// Render a deterministic human-readable table for `rustauto-size map`.
pub fn render_map_table(
    report: &MapAnalysisReport,
    map_label: &str,
    source_label: &str,
    opts: &RenderOptions,
    eval: Option<&BudgetEvaluation>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "LLD Linker Map Report: {map_label}");
    let _ = writeln!(out, "Regions source: {source_label}");
    if report.has_cref {
        let _ = writeln!(out, "Cross-reference (--cref): available");
    }
    if report.gc_summary.total_discarded > 0 {
        let _ = writeln!(
            out,
            "GC discarded sections: {}",
            report.gc_summary.total_discarded
        );
    }

    let regions = filter_map_regions(report, opts, false);
    if !regions.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "{:<18} {:>10} {:>10} {:>10} {:>10} {:>9} {:>8}",
            "Region", "Origin", "Length", "Used", "Padding", "Overflow", "Used %"
        );
        let _ = writeln!(out, "{}", "-".repeat(81));
        for r in &regions {
            let _ = writeln!(
                out,
                "{:<18} 0x{:08x} {:>10} {:>10} {:>10} {:>9} {:>7.2}%",
                r.region.name,
                r.region.origin,
                r.region.length,
                r.used_bytes,
                r.padding_bytes,
                r.overflow_bytes,
                r.used_percent
            );
        }
        let _ = writeln!(out, "{}", "-".repeat(81));
        let _ = writeln!(
            out,
            "Total Flash used: {} bytes | Total RAM used: {} bytes | Total padding waste: {} bytes",
            report.total_flash_used, report.total_ram_used, report.total_padding_bytes
        );
    }

    let limit = top_limit(opts, 15);
    let active_region_names: BTreeSet<&str> =
        regions.iter().map(|r| r.region.name.as_str()).collect();
    let filter_active = !opts.regions.is_empty();

    let filtered_archives: Vec<&ArchiveMemberUsage> = report
        .top_archives
        .iter()
        .filter(|a| {
            !filter_active
                || a.region
                    .as_deref()
                    .is_some_and(|rn| active_region_names.contains(rn))
        })
        .take(limit)
        .collect();
    if !filtered_archives.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Top Archive / Object Members (top {limit}):");
        let _ = writeln!(
            out,
            "  {:<44} {:<14} {:>10} {:>8}",
            "Member", "Region", "Bytes", "Inputs"
        );
        for a in filtered_archives {
            let _ = writeln!(
                out,
                "  {:<44} {:<14} {:>10} {:>8}",
                a.member_key,
                a.region.as_deref().unwrap_or("<unmapped>"),
                a.bytes,
                a.section_count
            );
        }
    }

    let filtered_symbols: Vec<&MapSymbolUsage> = report
        .top_symbols
        .iter()
        .filter(|s| {
            !filter_active
                || s.region
                    .as_deref()
                    .is_some_and(|rn| active_region_names.contains(rn))
        })
        .take(limit)
        .collect();
    if !filtered_symbols.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Top Symbols (top {limit}):");
        let _ = writeln!(
            out,
            "  {:<36} {:<12} {:>10}  Member",
            "Symbol", "Region", "Size"
        );
        for s in filtered_symbols {
            let _ = writeln!(
                out,
                "  {:<36} {:<12} {:>10}  {}",
                display_map_sym_name(s, opts.demangle),
                s.region.as_deref().unwrap_or("<unmapped>"),
                s.size,
                s.member_key
            );
            if let Some(chain) = &s.retention_chain {
                let _ = writeln!(out, "    retained via: {}", chain.format_arrow());
            }
        }
    }

    if !report.padding_gaps.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Alignment Padding Waste ({} bytes across {} gap(s), top {limit}):",
            report.total_padding_bytes,
            report.padding_gaps.len()
        );
        for g in report.padding_gaps.iter().take(limit) {
            let _ = writeln!(
                out,
                "  0x{:08x}  {:>6} B  {:<14} [{}] before={}",
                g.vma,
                g.size,
                g.output_section,
                g.kind.as_str(),
                g.before_source.as_deref().unwrap_or("<section-end>")
            );
        }
    }

    if !report.why_chains.is_empty() || !report.missing_why_symbols.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Symbol Retention Chains (--why):");
        for c in &report.why_chains {
            let sym_disp = if opts.demangle {
                demangle_or_raw(&c.symbol).into_owned()
            } else {
                c.symbol.clone()
            };
            let _ = writeln!(out, "  {sym_disp}: {}", c.format_arrow());
        }
        for missing in &report.missing_why_symbols {
            let _ = writeln!(out, "  {missing}: <not found in --cref table>");
        }
    }

    if report.gc_summary.total_discarded > 0 {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Discarded Sections (--print-gc-sections, {} total):",
            report.gc_summary.total_discarded
        );
        for (member, count) in report.gc_summary.by_member.iter().take(limit) {
            let _ = writeln!(out, "  {:<48} {:>6} section(s)", member, count);
        }
    }

    if let Some(ev) = eval {
        let _ = writeln!(out);
        if ev.passed {
            let _ = writeln!(out, "Budget status: PASS");
        } else {
            let _ = writeln!(
                out,
                "Budget status: FAIL ({} violation(s))",
                ev.violations.len()
            );
            for v in &ev.violations {
                let _ = writeln!(out, "  [{}] {}", v.region, v.message);
            }
        }
    }

    out
}

/// Render a deterministic human-readable diagnostic table for `rustauto-size overflow`.
pub fn render_overflow_table(
    report: &MapAnalysisReport,
    map_label: &str,
    source_label: &str,
    opts: &RenderOptions,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "LLD Linker Overflow Diagnostics: {map_label}");
    let _ = writeln!(out, "Regions source: {source_label}");

    if !report.overflow_messages.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Captured Linker Overflow Diagnostics:");
        for m in &report.overflow_messages {
            let _ = writeln!(out, "  {}", m.raw_line);
        }
    }

    let overflowing = filter_map_regions(report, opts, true);
    let limit = top_limit(opts, 10);

    if overflowing.is_empty() {
        let _ = writeln!(out);
        if report.regions.is_empty() {
            let _ = writeln!(
                out,
                "No memory regions configured. Pass --script <path> or --profile <name> to compute per-region overflow bytes."
            );
        } else {
            let _ = writeln!(out, "No overflowing memory regions detected.");
        }
        return out;
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Overflowing Regions ({}):", overflowing.len());
    let _ = writeln!(
        out,
        "{:<18} {:>10} {:>10} {:>10} {:>10} {:>8}",
        "Region", "Length", "Used", "Overflow", "Padding", "Used %"
    );
    let _ = writeln!(out, "{}", "-".repeat(71));
    for r in &overflowing {
        let _ = writeln!(
            out,
            "{:<18} {:>10} {:>10} {:>10} {:>10} {:>7.2}%",
            r.region.name,
            r.region.length,
            r.used_bytes,
            r.overflow_bytes,
            r.padding_bytes,
            r.used_percent
        );
    }

    for r in &overflowing {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "=== Region {} (overflowed by {} bytes; {} bytes padding waste) ===",
            r.region.name, r.overflow_bytes, r.padding_bytes
        );

        if !r.archive_members.is_empty() {
            let _ = writeln!(out, "  Top contributing archive/object members:");
            for a in r.archive_members.iter().take(limit) {
                let _ = writeln!(
                    out,
                    "    {:<44} {:>10} B ({} input(s))",
                    a.member_key, a.bytes, a.section_count
                );
            }
        }

        if !r.symbols.is_empty() {
            let _ = writeln!(out, "  Top contributing symbols:");
            for s in r.symbols.iter().take(limit) {
                let _ = writeln!(
                    out,
                    "    {:<36} {:>10} B  {}",
                    display_map_sym_name(s, opts.demangle),
                    s.size,
                    s.member_key
                );
                if let Some(chain) = &s.retention_chain {
                    let _ = writeln!(out, "      retained via: {}", chain.format_arrow());
                }
            }
        }

        if !r.padding_gaps.is_empty() {
            let _ = writeln!(out, "  Largest alignment padding gaps:");
            for g in r.padding_gaps.iter().take(limit) {
                let _ = writeln!(
                    out,
                    "    0x{:08x}  {:>6} B  {:<14} [{}] before={}",
                    g.vma,
                    g.size,
                    g.output_section,
                    g.kind.as_str(),
                    g.before_source.as_deref().unwrap_or("<section-end>")
                );
            }
        }
    }

    out
}

fn retention_chain_to_json(chain: &RetentionChain, demangle: bool) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert(
        "symbol".to_string(),
        JsonValue::String(chain.symbol.clone()),
    );
    if demangle {
        obj.insert(
            "demangled_symbol".to_string(),
            JsonValue::String(demangle_or_raw(&chain.symbol).into_owned()),
        );
    }
    obj.insert(
        "defined_in".to_string(),
        JsonValue::String(chain.defined_in.clone()),
    );
    obj.insert(
        "reached_root".to_string(),
        JsonValue::Bool(chain.reached_root),
    );
    obj.insert("truncated".to_string(), JsonValue::Bool(chain.truncated));
    obj.insert(
        "formatted".to_string(),
        JsonValue::String(chain.format_arrow()),
    );
    let steps = chain
        .chain
        .iter()
        .map(|s| {
            let mut m = BTreeMap::new();
            m.insert("file".to_string(), JsonValue::String(s.file.clone()));
            m.insert(
                "symbol".to_string(),
                s.symbol
                    .as_ref()
                    .map(|v| JsonValue::String(v.clone()))
                    .unwrap_or(JsonValue::Null),
            );
            JsonValue::Object(m)
        })
        .collect();
    obj.insert("steps".to_string(), JsonValue::Array(steps));
    JsonValue::Object(obj)
}

fn padding_gap_to_json(g: &MapPaddingGap) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert(
        "output_section".to_string(),
        JsonValue::String(g.output_section.clone()),
    );
    m.insert(
        "vma".to_string(),
        JsonValue::String(format!("0x{:08x}", g.vma)),
    );
    m.insert(
        "lma".to_string(),
        JsonValue::String(format!("0x{:08x}", g.lma)),
    );
    m.insert("size".to_string(), JsonValue::Number(g.size as i64));
    m.insert(
        "kind".to_string(),
        JsonValue::String(g.kind.as_str().to_string()),
    );
    m.insert(
        "after_source".to_string(),
        g.after_source
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "before_source".to_string(),
        g.before_source
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "required_align".to_string(),
        g.required_align
            .map(|v| JsonValue::Number(v as i64))
            .unwrap_or(JsonValue::Null),
    );
    JsonValue::Object(m)
}

fn archive_member_to_json(a: &ArchiveMemberUsage) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert(
        "archive".to_string(),
        a.archive
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert("object".to_string(), JsonValue::String(a.object.clone()));
    m.insert(
        "member".to_string(),
        JsonValue::String(a.member_key.clone()),
    );
    m.insert("bytes".to_string(), JsonValue::Number(a.bytes as i64));
    m.insert(
        "section_count".to_string(),
        JsonValue::Number(a.section_count as i64),
    );
    m.insert(
        "region".to_string(),
        a.region
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    JsonValue::Object(m)
}

fn map_symbol_to_json(s: &MapSymbolUsage, demangle: bool) -> JsonValue {
    let mut m = BTreeMap::new();
    m.insert("name".to_string(), JsonValue::String(s.name.clone()));
    m.insert(
        "demangled_name".to_string(),
        s.demangled_name
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "crate_name".to_string(),
        s.crate_name
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "region".to_string(),
        s.region
            .as_ref()
            .map(|v| JsonValue::String(v.clone()))
            .unwrap_or(JsonValue::Null),
    );
    m.insert(
        "output_section".to_string(),
        JsonValue::String(s.output_section.clone()),
    );
    m.insert(
        "member".to_string(),
        JsonValue::String(s.member_key.clone()),
    );
    m.insert(
        "vma".to_string(),
        JsonValue::String(format!("0x{:08x}", s.vma)),
    );
    m.insert(
        "lma".to_string(),
        JsonValue::String(format!("0x{:08x}", s.lma)),
    );
    m.insert("size".to_string(), JsonValue::Number(s.size as i64));
    m.insert(
        "retention_chain".to_string(),
        s.retention_chain
            .as_ref()
            .map(|c| retention_chain_to_json(c, demangle))
            .unwrap_or(JsonValue::Null),
    );
    JsonValue::Object(m)
}

fn render_map_or_overflow_json(
    report: &MapAnalysisReport,
    map_label: &str,
    source_label: &str,
    opts: &RenderOptions,
    eval: Option<&BudgetEvaluation>,
    overflow_only: bool,
) -> String {
    let mut root = BTreeMap::new();
    root.insert(
        "mode".to_string(),
        JsonValue::String(if overflow_only { "overflow" } else { "map" }.to_string()),
    );
    root.insert(
        "map_file".to_string(),
        JsonValue::String(map_label.to_string()),
    );
    root.insert(
        "regions_source".to_string(),
        JsonValue::String(source_label.to_string()),
    );
    root.insert("has_cref".to_string(), JsonValue::Bool(report.has_cref));
    root.insert(
        "total_flash_used".to_string(),
        JsonValue::Number(report.total_flash_used as i64),
    );
    root.insert(
        "total_ram_used".to_string(),
        JsonValue::Number(report.total_ram_used as i64),
    );
    root.insert(
        "total_padding_bytes".to_string(),
        JsonValue::Number(report.total_padding_bytes as i64),
    );
    root.insert(
        "overflowing_region_count".to_string(),
        JsonValue::Number(report.overflowing_region_count as i64),
    );

    let limit = opts.top.unwrap_or(usize::MAX);
    let regions = filter_map_regions(report, opts, overflow_only);
    let regions_json: Vec<JsonValue> = regions
        .iter()
        .map(|r| {
            let mut rm = BTreeMap::new();
            rm.insert("name".to_string(), JsonValue::String(r.region.name.clone()));
            rm.insert(
                "origin".to_string(),
                JsonValue::String(format!("0x{:08x}", r.region.origin)),
            );
            rm.insert(
                "length".to_string(),
                JsonValue::Number(r.region.length as i64),
            );
            rm.insert(
                "used_bytes".to_string(),
                JsonValue::Number(r.used_bytes as i64),
            );
            rm.insert(
                "free_bytes".to_string(),
                JsonValue::Number(r.free_bytes as i64),
            );
            rm.insert(
                "overflow_bytes".to_string(),
                JsonValue::Number(r.overflow_bytes as i64),
            );
            rm.insert(
                "padding_bytes".to_string(),
                JsonValue::Number(r.padding_bytes as i64),
            );
            rm.insert(
                "used_percent".to_string(),
                JsonValue::Float((r.used_percent * 100.0).round() / 100.0),
            );
            rm.insert(
                "archive_members".to_string(),
                JsonValue::Array(
                    r.archive_members
                        .iter()
                        .take(limit)
                        .map(archive_member_to_json)
                        .collect(),
                ),
            );
            rm.insert(
                "symbols".to_string(),
                JsonValue::Array(
                    r.symbols
                        .iter()
                        .take(limit)
                        .map(|s| map_symbol_to_json(s, opts.demangle))
                        .collect(),
                ),
            );
            rm.insert(
                "padding_gaps".to_string(),
                JsonValue::Array(
                    r.padding_gaps
                        .iter()
                        .take(limit)
                        .map(padding_gap_to_json)
                        .collect(),
                ),
            );
            JsonValue::Object(rm)
        })
        .collect();
    root.insert("regions".to_string(), JsonValue::Array(regions_json));

    if !overflow_only {
        root.insert(
            "top_archives".to_string(),
            JsonValue::Array(
                report
                    .top_archives
                    .iter()
                    .take(limit)
                    .map(archive_member_to_json)
                    .collect(),
            ),
        );
        root.insert(
            "top_symbols".to_string(),
            JsonValue::Array(
                report
                    .top_symbols
                    .iter()
                    .take(limit)
                    .map(|s| map_symbol_to_json(s, opts.demangle))
                    .collect(),
            ),
        );
        root.insert(
            "padding_gaps".to_string(),
            JsonValue::Array(
                report
                    .padding_gaps
                    .iter()
                    .take(limit)
                    .map(padding_gap_to_json)
                    .collect(),
            ),
        );
        root.insert(
            "why_chains".to_string(),
            JsonValue::Array(
                report
                    .why_chains
                    .iter()
                    .map(|c| retention_chain_to_json(c, opts.demangle))
                    .collect(),
            ),
        );
        let mut gc_obj = BTreeMap::new();
        gc_obj.insert(
            "total_discarded".to_string(),
            JsonValue::Number(report.gc_summary.total_discarded as i64),
        );
        gc_obj.insert(
            "by_member".to_string(),
            JsonValue::Array(
                report
                    .gc_summary
                    .by_member
                    .iter()
                    .take(limit)
                    .map(|(m, c)| {
                        let mut mo = BTreeMap::new();
                        mo.insert("member".to_string(), JsonValue::String(m.clone()));
                        mo.insert("discarded_count".to_string(), JsonValue::Number(*c as i64));
                        JsonValue::Object(mo)
                    })
                    .collect(),
            ),
        );
        root.insert("gc_sections".to_string(), JsonValue::Object(gc_obj));
    }

    if !report.overflow_messages.is_empty() {
        root.insert(
            "linker_overflow_diagnostics".to_string(),
            JsonValue::Array(
                report
                    .overflow_messages
                    .iter()
                    .map(|m| {
                        let mut mo = BTreeMap::new();
                        mo.insert("region".to_string(), JsonValue::String(m.region.clone()));
                        mo.insert(
                            "section".to_string(),
                            m.section
                                .as_ref()
                                .map(|s| JsonValue::String(s.clone()))
                                .unwrap_or(JsonValue::Null),
                        );
                        mo.insert(
                            "overflow_bytes".to_string(),
                            m.overflow_bytes
                                .map(|b| JsonValue::Number(b as i64))
                                .unwrap_or(JsonValue::Null),
                        );
                        mo.insert(
                            "raw_line".to_string(),
                            JsonValue::String(m.raw_line.clone()),
                        );
                        JsonValue::Object(mo)
                    })
                    .collect(),
            ),
        );
    }

    if let Some(ev) = eval {
        let mut bo = BTreeMap::new();
        bo.insert("passed".to_string(), JsonValue::Bool(ev.passed));
        bo.insert(
            "violations".to_string(),
            JsonValue::Array(
                ev.violations
                    .iter()
                    .map(|v| {
                        let mut vo = BTreeMap::new();
                        vo.insert("region".to_string(), JsonValue::String(v.region.clone()));
                        vo.insert("message".to_string(), JsonValue::String(v.message.clone()));
                        JsonValue::Object(vo)
                    })
                    .collect(),
            ),
        );
        root.insert("budget".to_string(), JsonValue::Object(bo));
    }

    format!("{}\n", JsonValue::Object(root).to_json_pretty())
}

/// Render a deterministic JSON report for `rustauto-size map`.
pub fn render_map_json(
    report: &MapAnalysisReport,
    map_label: &str,
    source_label: &str,
    opts: &RenderOptions,
    eval: &BudgetEvaluation,
) -> String {
    render_map_or_overflow_json(report, map_label, source_label, opts, Some(eval), false)
}

/// Render a deterministic JSON report for `rustauto-size overflow`.
pub fn render_overflow_json(
    report: &MapAnalysisReport,
    map_label: &str,
    source_label: &str,
    opts: &RenderOptions,
) -> String {
    render_map_or_overflow_json(report, map_label, source_label, opts, None, true)
}

/// Render a deterministic CSV report for `rustauto-size map`.
pub fn render_map_csv(report: &MapAnalysisReport, opts: &RenderOptions) -> String {
    let mut out = String::new();
    let regions = filter_map_regions(report, opts, false);
    let limit = opts.top.unwrap_or(usize::MAX);

    if opts.show_symbols {
        let _ = writeln!(
            out,
            "region,output_section,member,symbol,vma,lma,size,retention_chain"
        );
        let active: BTreeSet<&str> = regions.iter().map(|r| r.region.name.as_str()).collect();
        let filter_active = !opts.regions.is_empty();
        for s in report
            .top_symbols
            .iter()
            .filter(|s| !filter_active || s.region.as_deref().is_some_and(|rn| active.contains(rn)))
            .take(limit)
        {
            let _ = writeln!(
                out,
                "{},{},{},{},0x{:08x},0x{:08x},{},{}",
                csv_escape(s.region.as_deref().unwrap_or("<unmapped>")),
                csv_escape(&s.output_section),
                csv_escape(&s.member_key),
                csv_escape(display_map_sym_name(s, opts.demangle)),
                s.vma,
                s.lma,
                s.size,
                csv_escape(
                    &s.retention_chain
                        .as_ref()
                        .map(RetentionChain::format_arrow)
                        .unwrap_or_default()
                )
            );
        }
    } else if opts.show_sections {
        let _ = writeln!(
            out,
            "region,section,placement,vma,lma,size,padding_bytes,input_count"
        );
        for r in &regions {
            for s in &r.sections {
                let _ = writeln!(
                    out,
                    "{},{},{},0x{:08x},0x{:08x},{},{},{}",
                    csv_escape(&r.region.name),
                    csv_escape(&s.name),
                    s.placement.as_str(),
                    s.vma,
                    s.lma,
                    s.size,
                    s.padding_bytes,
                    s.input_count
                );
            }
        }
    } else {
        let _ = writeln!(
            out,
            "region,origin,length,used_bytes,free_bytes,overflow_bytes,padding_bytes,used_percent"
        );
        for r in &regions {
            let _ = writeln!(
                out,
                "{},0x{:08x},{},{},{},{},{},{:.2}",
                csv_escape(&r.region.name),
                r.region.origin,
                r.region.length,
                r.used_bytes,
                r.free_bytes,
                r.overflow_bytes,
                r.padding_bytes,
                r.used_percent
            );
        }
    }
    out
}

/// Render a deterministic CSV report for `rustauto-size overflow`.
pub fn render_overflow_csv(report: &MapAnalysisReport, opts: &RenderOptions) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "region,length,used_bytes,overflow_bytes,padding_bytes,member,symbol,symbol_size,retention_chain"
    );
    let overflowing = filter_map_regions(report, opts, true);
    let limit = opts.top.unwrap_or(10);
    for r in &overflowing {
        if r.symbols.is_empty() {
            let _ = writeln!(
                out,
                "{},{},{},{},{},,,,",
                csv_escape(&r.region.name),
                r.region.length,
                r.used_bytes,
                r.overflow_bytes,
                r.padding_bytes
            );
            continue;
        }
        for s in r.symbols.iter().take(limit) {
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{},{},{}",
                csv_escape(&r.region.name),
                r.region.length,
                r.used_bytes,
                r.overflow_bytes,
                r.padding_bytes,
                csv_escape(&s.member_key),
                csv_escape(display_map_sym_name(s, opts.demangle)),
                s.size,
                csv_escape(
                    &s.retention_chain
                        .as_ref()
                        .map(RetentionChain::format_arrow)
                        .unwrap_or_default()
                )
            );
        }
    }
    out
}
