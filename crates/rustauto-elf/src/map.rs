use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Maximum BFS depth when building `--cref` symbol retention chains.
pub const DEFAULT_MAX_RETENTION_DEPTH: usize = 16;

/// Kind of padding waste discovered in an LLD `-Map` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PaddingKind {
    /// Explicit linker-script padding directive (e.g. `. = ALIGN(...)`, `*fill*`, `BYTE`).
    Explicit,
    /// Implicit gap between consecutive input sections or section boundaries caused by alignment.
    AlignmentGap,
}

impl PaddingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PaddingKind::Explicit => "explicit",
            PaddingKind::AlignmentGap => "alignment_gap",
        }
    }
}

/// A symbol line nested under an input section in an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapSymbol {
    pub name: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub align: u64,
}

/// An input section (or explicit padding directive) under an output section in an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapInputSection {
    pub archive: Option<String>,
    pub object: String,
    pub section: String,
    pub raw_source: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub align: u64,
    pub is_padding: bool,
    pub symbols: Vec<MapSymbol>,
}

impl MapInputSection {
    /// Canonical archive/object attribution key (e.g. `libhal.a(can.o)` or `main.o`).
    pub fn member_key(&self) -> String {
        match &self.archive {
            Some(arch) => format!("{arch}({})", self.object),
            None => self.object.clone(),
        }
    }
}

/// An output section parsed from an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapOutputSection {
    pub name: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub align: u64,
    pub inputs: Vec<MapInputSection>,
}

/// A padding gap attributed to an output section in an LLD `-Map` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapPaddingGap {
    pub output_section: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub kind: PaddingKind,
    pub after_source: Option<String>,
    pub before_source: Option<String>,
    pub required_align: Option<u64>,
}

/// One symbol entry from an LLD/GNU `--cref` Cross Reference Table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrefEntry {
    pub symbol: String,
    pub defined_in: String,
    pub referenced_by: Vec<String>,
}

/// Parsed LLD/GNU `--cref` Cross Reference Table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrefTable {
    pub entries: BTreeMap<String, CrefEntry>,
}

/// One hop in a symbol retention chain (from root toward target symbol).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionStep {
    pub file: String,
    pub symbol: Option<String>,
}

/// Deterministic retention chain explaining why a symbol remained in the linked image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionChain {
    pub symbol: String,
    pub defined_in: String,
    /// Ordered from root/entry object toward the target symbol's defining object.
    pub chain: Vec<RetentionStep>,
    pub reached_root: bool,
    pub truncated: bool,
}

impl RetentionChain {
    /// Human-readable one-line chain description.
    pub fn format_arrow(&self) -> String {
        self.chain
            .iter()
            .map(|step| match &step.symbol {
                Some(sym) => format!("{} ({sym})", step.file),
                None => step.file.clone(),
            })
            .collect::<Vec<_>>()
            .join(" -> ")
    }
}

/// A discarded input section parsed from LLD/GNU `--print-gc-sections` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcDiscardedSection {
    pub archive: Option<String>,
    pub object: String,
    pub section: String,
}

impl GcDiscardedSection {
    pub fn member_key(&self) -> String {
        match &self.archive {
            Some(arch) => format!("{arch}({})", self.object),
            None => self.object.clone(),
        }
    }
}

/// Overflow diagnostic message extracted from LLD stderr output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LldOverflowMessage {
    pub region: String,
    pub overflow_bytes: Option<u64>,
    pub section: Option<String>,
    pub raw_line: String,
}

/// Complete parsed LLD `-Map` report (with optional embedded `--cref` and GC logs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LldMapReport {
    pub output_sections: Vec<MapOutputSection>,
    pub padding_gaps: Vec<MapPaddingGap>,
    pub cref: Option<CrefTable>,
    pub gc_sections: Vec<GcDiscardedSection>,
}

/// Parse an archive/object/section specifier such as:
/// - `libfoo.a(bar.o):(.text.bar)`
/// - `path/to/app.o:(.text.main)`
/// - `<internal>:(.got)`
pub fn parse_input_source_spec(raw: &str) -> (Option<String>, String, String) {
    let trimmed = raw.trim();
    let (file_part, sec_part) = if let Some(idx) = trimmed.rfind(":(") {
        let sec = trimmed[idx + 2..]
            .strip_suffix(')')
            .unwrap_or(&trimmed[idx + 2..]);
        (&trimmed[..idx], sec.to_string())
    } else if let Some(idx) = trimmed.rfind(':') {
        (&trimmed[..idx], trimmed[idx + 1..].to_string())
    } else {
        (trimmed, String::new())
    };

    let (archive, object) = split_archive_member(file_part);
    (archive, object, sec_part)
}

/// Split `path/to/libfoo.a(bar.o)` into `(Some("path/to/libfoo.a"), "bar.o")`,
/// or `path/to/app.o` into `(None, "path/to/app.o")`.
pub fn split_archive_member(file_spec: &str) -> (Option<String>, String) {
    let trimmed = file_spec.trim();
    if let Some(without_close) = trimmed.strip_suffix(')')
        && let Some(open_idx) = without_close.rfind('(')
    {
        let archive = without_close[..open_idx].trim();
        let member = without_close[open_idx + 1..].trim();
        if !archive.is_empty() && !member.is_empty() {
            return (Some(archive.to_string()), member.to_string());
        }
    }
    (None, trimmed.to_string())
}

fn is_explicit_padding_entry(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let upper = trimmed.to_ascii_uppercase();
    upper.starts_with(". = ALIGN")
        || upper.starts_with(".=ALIGN")
        || upper.starts_with("ALIGN(")
        || upper.starts_with("ALIGN (")
        || upper.starts_with("*FILL*")
        || upper.starts_with("FILL(")
        || upper.starts_with("FILL (")
        || upper.starts_with("BYTE(")
        || upper.starts_with("BYTE (")
        || upper.starts_with("SHORT(")
        || upper.starts_with("SHORT (")
        || upper.starts_with("LONG(")
        || upper.starts_with("LONG (")
        || upper.starts_with("QUAD(")
        || upper.starts_with("QUAD (")
        || trimmed.starts_with(". += ")
}

fn parse_hex_u64(tok: &str) -> Option<u64> {
    let s = tok
        .strip_prefix("0x")
        .or_else(|| tok.strip_prefix("0X"))
        .unwrap_or(tok);
    if s.is_empty() {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

/// Split the 4 leading numeric columns (`VMA`, `LMA`, `Size`, `Align`) from an LLD map row
/// and return `(vma, lma, size, align, text_start_col, text_trimmed)`.
fn parse_map_row(line: &str) -> Option<(u64, u64, u64, u64, usize, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut cols: [&str; 4] = [""; 4];
    for slot in &mut cols {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            return None;
        }
        *slot = &line[start..i];
    }

    let vma = parse_hex_u64(cols[0])?;
    let lma = parse_hex_u64(cols[1])?;
    let size = parse_hex_u64(cols[2])?;
    let align = cols[3].parse::<u64>().ok()?;

    // Advance past whitespace after Align to find exact column index of the text.
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    let text_col = i;
    let text = line[i..].trim_end();
    if text.is_empty() {
        return None;
    }
    Some((vma, lma, size, align, text_col, text))
}

fn is_map_header(line: &str) -> bool {
    let Some(vma_pos) = line.find("VMA") else {
        return false;
    };
    let Some(lma_pos) = line.find("LMA") else {
        return false;
    };
    let Some(size_pos) = line.find("Size") else {
        return false;
    };
    let Some(align_pos) = line.find("Align") else {
        return false;
    };
    let Some(out_col) = line.find("Out") else {
        return false;
    };
    let Some(in_col) = line.find("In") else {
        return false;
    };
    let Some(sym_col) = line.find("Symbol") else {
        return false;
    };
    vma_pos < lma_pos
        && lma_pos < size_pos
        && size_pos < align_pos
        && align_pos < out_col
        && out_col < in_col
        && in_col < sym_col
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowKind {
    Out,
    In,
    Symbol,
}

fn classify_row(text_col: usize, align_end_col: usize) -> RowKind {
    let rel = text_col.saturating_sub(align_end_col);
    if rel <= 4 {
        RowKind::Out
    } else if rel <= 12 {
        RowKind::In
    } else {
        RowKind::Symbol
    }
}

fn align_column_end(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    for _ in 0..4 {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    i
}

/// Parse an LLD `-Map` file into structured output sections, input object/archive
/// members, symbols, alignment padding gaps, and any embedded `--cref` or
/// `--print-gc-sections` data.
pub fn parse_lld_map(input: &str) -> Result<LldMapReport, String> {
    let mut saw_header = false;
    let mut output_sections: Vec<MapOutputSection> = Vec::new();
    let mut cref_start_line: Option<usize> = None;
    let mut gc_lines = String::new();
    let mut saw_any_map_row = false;

    let lines: Vec<&str> = input.lines().collect();
    for (idx, &line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("Cross Reference Table") {
            cref_start_line = Some(idx);
            break;
        }
        if trimmed.starts_with("removing unused section")
            || trimmed.contains(": removing unused section ")
        {
            gc_lines.push_str(line);
            gc_lines.push('\n');
            continue;
        }
        if !saw_header && is_map_header(line) {
            saw_header = true;
            continue;
        }

        let Some((vma, lma, size, align, text_col, text)) = parse_map_row(line) else {
            continue;
        };
        saw_any_map_row = true;
        let kind = classify_row(text_col, align_column_end(line));

        match kind {
            RowKind::Out => {
                output_sections.push(MapOutputSection {
                    name: text.to_string(),
                    vma,
                    lma,
                    size,
                    align,
                    inputs: Vec::new(),
                });
            }
            RowKind::In => {
                let is_padding = is_explicit_padding_entry(text);
                let (archive, object, section) = if is_padding {
                    (None, "<padding>".to_string(), text.to_string())
                } else {
                    parse_input_source_spec(text)
                };
                if let Some(cur_out) = output_sections.last_mut() {
                    cur_out.inputs.push(MapInputSection {
                        archive,
                        object,
                        section,
                        raw_source: text.to_string(),
                        vma,
                        lma,
                        size,
                        align,
                        is_padding,
                        symbols: Vec::new(),
                    });
                }
            }
            RowKind::Symbol => {
                if let Some(cur_out) = output_sections.last_mut()
                    && let Some(cur_in) = cur_out.inputs.last_mut()
                {
                    cur_in.symbols.push(MapSymbol {
                        name: text.to_string(),
                        vma,
                        lma,
                        size,
                        align,
                    });
                }
            }
        }
    }

    if !saw_any_map_row && !saw_header {
        return Err("no LLD map header or section entries found in input".to_string());
    }

    // Extract explicit and implicit alignment padding gaps within each output section.
    let mut padding_gaps = Vec::new();
    for out in &output_sections {
        let mut cursor_vma = out.vma;
        let mut cursor_lma = out.lma;
        let mut prev_source: Option<String> = None;

        for inp in &out.inputs {
            if inp.is_padding {
                if inp.size > 0 {
                    padding_gaps.push(MapPaddingGap {
                        output_section: out.name.clone(),
                        vma: inp.vma,
                        lma: inp.lma,
                        size: inp.size,
                        kind: PaddingKind::Explicit,
                        after_source: prev_source.clone(),
                        before_source: Some(inp.raw_source.clone()),
                        required_align: (inp.align > 1).then_some(inp.align),
                    });
                }
                if let Some(end_vma) = inp.vma.checked_add(inp.size)
                    && end_vma > cursor_vma
                {
                    cursor_vma = end_vma;
                }
                if let Some(end_lma) = inp.lma.checked_add(inp.size)
                    && end_lma > cursor_lma
                {
                    cursor_lma = end_lma;
                }
                prev_source = Some(inp.raw_source.clone());
                continue;
            }

            if inp.vma > cursor_vma {
                let gap = inp.vma - cursor_vma;
                padding_gaps.push(MapPaddingGap {
                    output_section: out.name.clone(),
                    vma: cursor_vma,
                    lma: cursor_lma,
                    size: gap,
                    kind: PaddingKind::AlignmentGap,
                    after_source: prev_source.clone(),
                    before_source: Some(inp.raw_source.clone()),
                    required_align: (inp.align > 1).then_some(inp.align),
                });
            }

            if let Some(end_vma) = inp.vma.checked_add(inp.size)
                && end_vma > cursor_vma
            {
                cursor_vma = end_vma;
            }
            if let Some(end_lma) = inp.lma.checked_add(inp.size)
                && end_lma > cursor_lma
            {
                cursor_lma = end_lma;
            }
            prev_source = Some(inp.raw_source.clone());
        }

        // Trailing padding inside the output section (e.g. end alignment).
        if let Some(out_end) = out.vma.checked_add(out.size)
            && !out.inputs.is_empty()
            && out_end > cursor_vma
        {
            padding_gaps.push(MapPaddingGap {
                output_section: out.name.clone(),
                vma: cursor_vma,
                lma: cursor_lma,
                size: out_end - cursor_vma,
                kind: PaddingKind::AlignmentGap,
                after_source: prev_source,
                before_source: None,
                required_align: (out.align > 1).then_some(out.align),
            });
        }
    }

    let cref = if let Some(start) = cref_start_line {
        let tail = lines[start..].join("\n");
        Some(parse_lld_cref(&tail)?)
    } else {
        None
    };

    let gc_sections = if gc_lines.is_empty() {
        Vec::new()
    } else {
        parse_gc_sections_log(&gc_lines)
    };

    Ok(LldMapReport {
        output_sections,
        padding_gaps,
        cref,
        gc_sections,
    })
}

/// Parse an LLD or GNU ld `--cref` Cross Reference Table.
pub fn parse_lld_cref(input: &str) -> Result<CrefTable, String> {
    let mut table = CrefTable::default();
    let mut in_table = false;
    let mut current_symbol: Option<String> = None;

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("Cross Reference Table") {
            in_table = true;
            continue;
        }
        // Skip column header line: `Symbol   File`
        let mut hdr_parts = trimmed.split_whitespace();
        if let (Some(c1), Some(c2), None) = (hdr_parts.next(), hdr_parts.next(), hdr_parts.next())
            && c1.eq_ignore_ascii_case("Symbol")
            && c2.eq_ignore_ascii_case("File")
        {
            in_table = true;
            continue;
        }

        // Ignore unrelated log lines before the table starts (e.g. compiler/linker notices).
        if !in_table {
            continue;
        }

        let leading_ws = raw_line
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();

        if leading_ws > 0 {
            // Continuation line: referencing file for `current_symbol`.
            if let Some(sym) = &current_symbol
                && let Some(entry) = table.entries.get_mut(sym)
            {
                let file = trimmed.to_string();
                if file != entry.defined_in && !entry.referenced_by.contains(&file) {
                    entry.referenced_by.push(file);
                }
            }
        } else {
            // New symbol line: `<symbol>   <defining_file>`
            let mut split_idx = None;
            let bytes = raw_line.as_bytes();
            for (idx, &b) in bytes.iter().enumerate() {
                if b == b' ' || b == b'\t' {
                    split_idx = Some(idx);
                    break;
                }
            }
            if let Some(idx) = split_idx {
                let sym = raw_line[..idx].trim();
                let def_file = raw_line[idx..].trim();
                if !sym.is_empty() && !def_file.is_empty() {
                    let sym_string = sym.to_string();
                    table
                        .entries
                        .entry(sym_string.clone())
                        .or_insert_with(|| CrefEntry {
                            symbol: sym_string.clone(),
                            defined_in: def_file.to_string(),
                            referenced_by: Vec::new(),
                        });
                    current_symbol = Some(sym_string);
                }
            } else {
                // Rare wrapped line where symbol name fills the entire line and defining file is on next line.
                let sym_string = trimmed.to_string();
                current_symbol = Some(sym_string);
            }
        }
    }

    if !in_table && table.entries.is_empty() {
        return Err("no 'Cross Reference Table' header found in --cref input".to_string());
    }

    for entry in table.entries.values_mut() {
        entry.referenced_by.sort();
        entry.referenced_by.dedup();
    }

    Ok(table)
}

/// Parse LLD or GNU ld `--print-gc-sections` output lines.
pub fn parse_gc_sections_log(input: &str) -> Vec<GcDiscardedSection> {
    let mut out = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        // LLD format: `removing unused section foo.o:(.text.dead)`
        // or `ld.lld: removing unused section libfoo.a(bar.o):(.text.dead)`
        if let Some(pos) = trimmed.find("removing unused section ") {
            let rest = trimmed[pos + "removing unused section ".len()..].trim();
            if let Some(stripped) = rest.strip_prefix('\'') {
                // GNU ld format: `removing unused section '.text.dead' in file 'foo.o'`
                if let Some((sec_part, after)) = stripped.split_once('\'')
                    && let Some(file_pos) = after.find("in file '")
                {
                    let file_rest = &after[file_pos + "in file '".len()..];
                    let file_spec = file_rest.strip_suffix('\'').unwrap_or(file_rest);
                    let (archive, object) = split_archive_member(file_spec);
                    out.push(GcDiscardedSection {
                        archive,
                        object,
                        section: sec_part.to_string(),
                    });
                }
            } else {
                let (archive, object, section) = parse_input_source_spec(rest);
                if !object.is_empty() && !section.is_empty() {
                    out.push(GcDiscardedSection {
                        archive,
                        object,
                        section,
                    });
                }
            }
        }
    }
    out
}

fn is_likely_root_symbol(name: &str) -> bool {
    matches!(
        name,
        "_start" | "Reset_Handler" | "_reset" | "reset_handler" | "main" | "_c_int00" | "__start"
    )
}

/// Build a deterministic symbol retention chain from `--cref` data using BFS
/// from `symbol`'s defining file backwards through referencing files toward a root.
pub fn build_retention_chain(
    cref: &CrefTable,
    symbol: &str,
    max_depth: usize,
) -> Option<RetentionChain> {
    let target = cref.entries.get(symbol)?;
    let max_hops = max_depth.max(1);

    // Map each file -> sorted list of (symbol_defined_in_file, referencing_files).
    let mut file_to_incoming: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    let mut file_has_root_sym: BTreeSet<&str> = BTreeSet::new();

    for entry in cref.entries.values() {
        if is_likely_root_symbol(&entry.symbol) {
            file_has_root_sym.insert(entry.defined_in.as_str());
        }
        for ref_file in &entry.referenced_by {
            if ref_file != &entry.defined_in {
                file_to_incoming
                    .entry(entry.defined_in.as_str())
                    .or_default()
                    .push((entry.symbol.as_str(), ref_file.as_str()));
            }
        }
    }
    for edges in file_to_incoming.values_mut() {
        edges.sort_unstable();
        edges.dedup();
    }

    // If the target symbol itself has no external referencers, it is directly a root/unreferenced definition.
    if target.referenced_by.is_empty() {
        return Some(RetentionChain {
            symbol: target.symbol.clone(),
            defined_in: target.defined_in.clone(),
            chain: vec![RetentionStep {
                file: target.defined_in.clone(),
                symbol: Some(target.symbol.clone()),
            }],
            reached_root: true,
            truncated: false,
        });
    }

    // BFS backward: state is (current_file, path_from_target_to_current).
    // Path stores steps from target backwards; we reverse at the end so output is root -> target.
    let mut queue: VecDeque<(&str, Vec<RetentionStep>)> = VecDeque::new();
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    visited.insert(target.defined_in.as_str());

    let mut initial_refs: Vec<&str> = target
        .referenced_by
        .iter()
        .map(String::as_str)
        .filter(|r| *r != target.defined_in.as_str())
        .collect();
    initial_refs.sort_unstable();
    initial_refs.dedup();

    for ref_file in initial_refs {
        visited.insert(ref_file);
        queue.push_back((
            ref_file,
            vec![
                RetentionStep {
                    file: target.defined_in.clone(),
                    symbol: Some(target.symbol.clone()),
                },
                RetentionStep {
                    file: ref_file.to_string(),
                    symbol: None,
                },
            ],
        ));
    }

    let mut best_fallback: Option<Vec<RetentionStep>> = None;
    let mut hit_depth_limit = false;

    while let Some((cur_file, path)) = queue.pop_front() {
        let incoming = file_to_incoming.get(cur_file);
        let is_root = incoming.is_none_or(|edges| edges.is_empty());

        if is_root {
            let mut forward = path;
            // Annotate root step with a root symbol if one is defined in `cur_file`.
            if let Some(last) = forward.last_mut()
                && last.symbol.is_none()
            {
                last.symbol = cref
                    .entries
                    .values()
                    .find(|e| e.defined_in == cur_file && is_likely_root_symbol(&e.symbol))
                    .or_else(|| cref.entries.values().find(|e| e.defined_in == cur_file))
                    .map(|e| e.symbol.clone());
            }
            forward.reverse();
            return Some(RetentionChain {
                symbol: target.symbol.clone(),
                defined_in: target.defined_in.clone(),
                chain: forward,
                reached_root: true,
                truncated: false,
            });
        }

        // Remember a fallback chain if we pass through a likely root file (e.g., if there's a cycle).
        if file_has_root_sym.contains(cur_file) && best_fallback.is_none() {
            best_fallback = Some(path.clone());
        }

        if path.len() >= max_hops {
            hit_depth_limit = true;
            if best_fallback.is_none() {
                best_fallback = Some(path);
            }
            continue;
        }

        if let Some(edges) = incoming {
            let mut expanded_any = false;
            for &(via_sym, parent_file) in edges {
                if visited.insert(parent_file) {
                    expanded_any = true;
                    let mut next_path = path.clone();
                    if let Some(last) = next_path.last_mut() {
                        last.symbol = Some(via_sym.to_string());
                    }
                    next_path.push(RetentionStep {
                        file: parent_file.to_string(),
                        symbol: None,
                    });
                    queue.push_back((parent_file, next_path));
                }
            }
            if !expanded_any && best_fallback.is_none() {
                best_fallback = Some(path);
            }
        }
    }

    let mut fallback = best_fallback.unwrap_or_else(|| {
        vec![RetentionStep {
            file: target.defined_in.clone(),
            symbol: Some(target.symbol.clone()),
        }]
    });
    fallback.reverse();
    Some(RetentionChain {
        symbol: target.symbol.clone(),
        defined_in: target.defined_in.clone(),
        chain: fallback,
        reached_root: false,
        truncated: hit_depth_limit,
    })
}

/// Extract LLD region overflow diagnostic messages from linker stderr output.
///
/// Recognizes standard LLD diagnostics such as:
/// - `ld.lld: error: section '.text' will not fit in region 'PFLASH0': overflowed by 4096 bytes`
/// - `ld.lld: error: region 'DSPR0' overflowed by 128 bytes`
pub fn parse_lld_overflow_diagnostics(stderr: &str) -> Vec<LldOverflowMessage> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        let Some(reg_marker) = trimmed.find("region '") else {
            continue;
        };
        let after_reg = &trimmed[reg_marker + "region '".len()..];
        let Some(reg_end) = after_reg.find('\'') else {
            continue;
        };
        let region = after_reg[..reg_end].to_string();

        let section = trimmed.find("section '").and_then(|pos| {
            let after = &trimmed[pos + "section '".len()..];
            after.find('\'').map(|end| after[..end].to_string())
        });

        let overflow_bytes = trimmed.find("overflowed by ").and_then(|pos| {
            let after = &trimmed[pos + "overflowed by ".len()..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().ok()
        });

        if overflow_bytes.is_some() || trimmed.contains("will not fit in region") {
            out.push(LldOverflowMessage {
                region,
                overflow_bytes,
                section,
                raw_line: trimmed.to_string(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_LLD_MAP: &str = "\
             VMA              LMA     Size Align Out     In      Symbol
        80000000         80000000      240     4 .text
        80000000         80000000      100     4         crt0.o:(.text.reset)
        80000000         80000000       40     1                 _start
        80000040         80000040       c0     1                 reset_handler
        80000100         80000100        4     1         . = ALIGN ( 8 )
        80000108         80000108       80     8         libecu.a(control.o):(.text.pid_step)
        80000108         80000108       80     1                 pid_step
        800001a0         800001a0       a0    32         app.o:(.text.main)
        800001a0         800001a0       a0     1                 main
        70000000         80000240       40     4 .data
        70000000         80000240       40     4         libecu.a(cal.o):(.data.g_cal)
        70000000         80000240       40     1                 g_cal
               0                0       20     1 .comment
               0                0       20     1         <internal>:(.comment)
";

    const SAMPLE_CREF: &str = "\
Cross Reference Table

Symbol                                            File
_start                                            crt0.o
main                                              app.o
                                                  crt0.o
pid_step                                          libecu.a(control.o)
                                                  app.o
g_cal                                             libecu.a(cal.o)
                                                  libecu.a(control.o)
";

    #[test]
    fn parses_lld_map_sections_archives_symbols_and_padding_gaps() {
        let report = parse_lld_map(SAMPLE_LLD_MAP).unwrap();
        assert_eq!(report.output_sections.len(), 3);
        let text = &report.output_sections[0];
        assert_eq!(text.name, ".text");
        assert_eq!(text.vma, 0x8000_0000);
        assert_eq!(text.lma, 0x8000_0000);
        assert_eq!(text.size, 0x240);
        assert_eq!(text.inputs.len(), 4);

        let pid_in = &text.inputs[2];
        assert_eq!(pid_in.archive.as_deref(), Some("libecu.a"));
        assert_eq!(pid_in.object, "control.o");
        assert_eq!(pid_in.section, ".text.pid_step");
        assert_eq!(pid_in.size, 0x80);
        assert_eq!(pid_in.symbols.len(), 1);
        assert_eq!(pid_in.symbols[0].name, "pid_step");

        // Explicit `. = ALIGN ( 8 )` of 4 bytes + alignment gap 0x80000104..0x80000108 (4 bytes)
        // + alignment gap 0x80000188..0x800001a0 (24 bytes).
        assert_eq!(report.padding_gaps.len(), 3);
        assert_eq!(report.padding_gaps[0].kind, PaddingKind::Explicit);
        assert_eq!(report.padding_gaps[0].size, 4);
        assert_eq!(report.padding_gaps[1].kind, PaddingKind::AlignmentGap);
        assert_eq!(report.padding_gaps[1].size, 4);
        assert_eq!(report.padding_gaps[2].kind, PaddingKind::AlignmentGap);
        assert_eq!(report.padding_gaps[2].size, 0x18);
        assert_eq!(report.padding_gaps[2].required_align, Some(32));

        // `.data` has distinct VMA (RAM) and LMA (Flash).
        let data = &report.output_sections[1];
        assert_eq!(data.vma, 0x7000_0000);
        assert_eq!(data.lma, 0x8000_0240);
        assert_eq!(data.size, 0x40);
    }

    #[test]
    fn parses_embedded_and_standalone_cref_and_builds_retention_chains() {
        let combined = format!("{SAMPLE_LLD_MAP}\n{SAMPLE_CREF}");
        let report = parse_lld_map(&combined).unwrap();
        let cref = report.cref.as_ref().expect("embedded cref parsed");
        assert_eq!(cref.entries.len(), 4);

        let chain = build_retention_chain(cref, "g_cal", DEFAULT_MAX_RETENTION_DEPTH)
            .expect("retention chain");
        assert!(chain.reached_root);
        assert!(!chain.truncated);
        assert_eq!(
            chain.format_arrow(),
            "crt0.o (_start) -> app.o (main) -> libecu.a(control.o) (pid_step) -> libecu.a(cal.o) (g_cal)"
        );
    }

    #[test]
    fn parses_gc_sections_in_lld_and_gnu_formats() {
        let log = "\
removing unused section app.o:(.text.dead_fn)
ld.lld: removing unused section libhal.a(uart.o):(.rodata.unused_str)
ld: removing unused section '.text.old_isr' in file 'isr.o'
";
        let gc = parse_gc_sections_log(log);
        assert_eq!(gc.len(), 3);
        assert_eq!(gc[0].archive, None);
        assert_eq!(gc[0].object, "app.o");
        assert_eq!(gc[0].section, ".text.dead_fn");
        assert_eq!(gc[1].archive.as_deref(), Some("libhal.a"));
        assert_eq!(gc[1].object, "uart.o");
        assert_eq!(gc[1].section, ".rodata.unused_str");
        assert_eq!(gc[2].object, "isr.o");
        assert_eq!(gc[2].section, ".text.old_isr");
    }

    #[test]
    fn parses_lld_overflow_stderr_diagnostics() {
        let stderr = "\
ld.lld: error: section '.text' will not fit in region 'PFLASH0': overflowed by 4096 bytes
ld.lld: error: region 'DSPR0' overflowed by 128 bytes
";
        let msgs = parse_lld_overflow_diagnostics(stderr);
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].region, "PFLASH0");
        assert_eq!(msgs[0].section.as_deref(), Some(".text"));
        assert_eq!(msgs[0].overflow_bytes, Some(4096));
        assert_eq!(msgs[1].region, "DSPR0");
        assert_eq!(msgs[1].section, None);
        assert_eq!(msgs[1].overflow_bytes, Some(128));
    }
}
