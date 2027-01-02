use crate::demangle::{demangle_symbol, extract_crate_name};
use crate::dwarf::DwarfDebugInfo;
use crate::{
    Architecture, EM_TRICORE, EM_V800, ET_EXEC, ET_REL, Elf32Phdr, Elf32Shdr, SHF_ALLOC,
    SHN_LORESERVE, SHN_UNDEF, SHT_NOBITS, SHT_STRTAB, SHT_SYMTAB, STB_GLOBAL, STB_LOCAL, STB_WEAK,
    STT_FILE, STT_FUNC, STT_OBJECT, parse_elf32, parse_elf32_sections, validate_parsed_elf32,
    visit_elf32_symbols,
};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::ops::ControlFlow;
use std::path::{Component, Path, PathBuf};

const ADDR_SPACE_LIMIT_32: u64 = 1u64 << 32;

/// Default maximum nesting depth for GNU linker script `INCLUDE` directives.
pub const DEFAULT_MAX_INCLUDE_DEPTH: usize = 32;
/// Default maximum total number of files expanded via GNU linker script `INCLUDE`.
pub const DEFAULT_MAX_INCLUDE_FILES: usize = 256;

/// Options controlling recursive GNU linker script `INCLUDE` resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkerScriptIncludeOptions {
    /// Additional search directories (equivalent to linker `-L <dir>` flags)
    /// searched after the including script's own directory.
    pub search_paths: Vec<PathBuf>,
    /// Maximum allowed `INCLUDE` nesting depth.
    pub max_depth: usize,
    /// Maximum total number of files allowed during recursive expansion.
    pub max_files: usize,
}

impl Default for LinkerScriptIncludeOptions {
    fn default() -> Self {
        Self {
            search_paths: Vec::new(),
            max_depth: DEFAULT_MAX_INCLUDE_DEPTH,
            max_files: DEFAULT_MAX_INCLUDE_FILES,
        }
    }
}

/// A memory region declared in a GNU linker script `MEMORY { ... }` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRegion {
    pub name: String,
    pub origin: u64,
    pub length: u64,
    pub attributes: String,
}

impl MemoryRegion {
    /// Exclusive end address (`origin + length`).
    pub fn end(&self) -> u64 {
        self.origin.saturating_add(self.length)
    }

    /// Returns `true` if `[start, start + size)` lies completely inside this region.
    pub fn contains_range(&self, start: u64, size: u64) -> bool {
        let Some(end) = start.checked_add(size) else {
            return false;
        };
        start >= self.origin && end <= self.end()
    }

    /// Returns `true` if `addr` lies within `[origin, origin + length)`.
    pub fn contains_addr(&self, addr: u64) -> bool {
        addr >= self.origin && addr < self.end()
    }

    /// Returns `true` if this region's address interval overlaps `other`.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.origin < other.end() && other.origin < self.end()
    }

    /// Returns `true` if the region attributes indicate read-only/flash-like storage
    /// (readable, non-writable).
    pub fn is_flash_like(&self) -> bool {
        let pos = self
            .attributes
            .split('!')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        pos.contains('r') && !pos.contains('w')
    }

    /// Returns `true` if the region attributes indicate writable RAM storage.
    pub fn is_ram_like(&self) -> bool {
        let pos = self
            .attributes
            .split('!')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        pos.contains('w')
    }
}

/// Distinguishes whether a section's bytes are attributed to a region via its
/// runtime virtual address (VMA) or its load address (LMA).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlacementKind {
    Vma,
    Lma,
}

impl PlacementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PlacementKind::Vma => "VMA",
            PlacementKind::Lma => "LMA",
        }
    }
}

/// A single `SHF_ALLOC` section contribution attributed to a memory region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionPlacement {
    pub name: String,
    pub sh_type: u32,
    pub sh_flags: u32,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub placement: PlacementKind,
}

impl SectionPlacement {
    /// Effective address of this placement within its assigned memory region.
    pub fn effective_addr(&self) -> u64 {
        match self.placement {
            PlacementKind::Vma => self.vma,
            PlacementKind::Lma => self.lma,
        }
    }
}

/// Kind of ELF32 symbol attributed to a section and memory region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SymbolKind {
    Func,
    Object,
}

impl SymbolKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SymbolKind::Func => "FUNC",
            SymbolKind::Object => "OBJECT",
        }
    }
}

/// A single deduplicated ELF32 `.symtab` symbol (`STT_FUNC` or `STT_OBJECT`)
/// attributed to an enclosing `SHF_ALLOC` section and memory region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolPlacement {
    pub name: String,
    pub demangled_name: Option<String>,
    pub crate_name: Option<String>,
    pub kind: SymbolKind,
    pub section: String,
    pub placement: PlacementKind,
    pub addr: u64,
    pub size: u64,
    pub file: Option<String>,
    pub aliases: Vec<String>,
}

/// Computed utilization for a single declared [`MemoryRegion`].
#[derive(Debug, Clone, PartialEq)]
pub struct RegionUsage {
    pub region: MemoryRegion,
    pub used_bytes: u64,
    pub free_bytes: u64,
    pub overflow_bytes: u64,
    pub used_percent: f64,
    pub sections: Vec<SectionPlacement>,
    pub symbols: Vec<SymbolPlacement>,
}

/// An `SHF_ALLOC` section placement whose VMA or LMA did not match any declared region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmappedSection {
    pub name: String,
    pub vma: u64,
    pub lma: u64,
    pub size: u64,
    pub placement: PlacementKind,
}

/// Full per-region memory utilization report for an ELF32 binary.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryUsageReport {
    pub arch: Architecture,
    pub entry: u32,
    pub has_symtab: bool,
    pub has_debug_info: bool,
    pub regions: Vec<RegionUsage>,
    pub unmapped_sections: Vec<UnmappedSection>,
    pub unmapped_symbols: Vec<SymbolPlacement>,
    pub total_flash_used: u64,
    pub total_ram_used: u64,
}

/// Strip C-style (`/* ... */`) and line (`// ...`) comments from a GNU linker script.
fn strip_linker_comments(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < bytes.len() {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            if !closed {
                return Err("unterminated block comment '/*' in linker script".to_string());
            }
            out.push(' ');
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Ok(out)
}

/// Parse a numeric size/address literal supporting hex (`0x...`), decimal,
/// octal (`0...`), and GNU ld size suffixes (`K`, `M`, `G`, case-insensitive).
pub fn parse_ld_size_literal(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty numeric literal".to_string());
    }

    let (num_part, mult): (&str, u64) = match trimmed.as_bytes().last().copied() {
        Some(b'k' | b'K') => (&trimmed[..trimmed.len() - 1], 1024),
        Some(b'm' | b'M') => (&trimmed[..trimmed.len() - 1], 1024 * 1024),
        Some(b'g' | b'G') => (&trimmed[..trimmed.len() - 1], 1024 * 1024 * 1024),
        _ => (trimmed, 1),
    };

    let num_part = num_part.trim();
    if num_part.is_empty() {
        return Err(format!("invalid numeric literal '{trimmed}'"));
    }

    let base_val = if let Some(hex) = num_part
        .strip_prefix("0x")
        .or_else(|| num_part.strip_prefix("0X"))
    {
        if hex.is_empty() {
            return Err(format!("invalid hex literal '{trimmed}'"));
        }
        u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex literal '{trimmed}'"))?
    } else if num_part.len() > 1 && num_part.starts_with('0') {
        u64::from_str_radix(num_part, 8)
            .map_err(|_| format!("invalid octal literal '{trimmed}'"))?
    } else {
        num_part
            .parse::<u64>()
            .map_err(|_| format!("invalid integer literal '{trimmed}'"))?
    };

    base_val
        .checked_mul(mult)
        .ok_or_else(|| format!("numeric literal overflow in '{trimmed}'"))
}

/// Evaluate a simple GNU ld additive expression (e.g. `0x80000000 + 64K - 512`).
fn parse_ld_expr(raw: &str) -> Result<u64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("empty linker-script expression".to_string());
    }

    // Split on top-level '+' and '-' while preserving operators.
    let mut acc: Option<u64> = None;
    let mut pending_op: char = '+';
    let mut token_start = 0usize;
    let bytes = trimmed.as_bytes();

    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'+' || b == b'-' {
            let part = trimmed[token_start..idx].trim();
            if part.is_empty() {
                return Err(format!("malformed expression '{trimmed}'"));
            }
            let val = parse_ld_size_literal(part)?;
            acc = Some(match (acc, pending_op) {
                (None, _) => val,
                (Some(cur), '+') => cur
                    .checked_add(val)
                    .ok_or_else(|| format!("expression overflow in '{trimmed}'"))?,
                (Some(cur), '-') => cur
                    .checked_sub(val)
                    .ok_or_else(|| format!("expression underflow in '{trimmed}'"))?,
                _ => unreachable!(),
            });
            pending_op = b as char;
            token_start = idx + 1;
        }
    }

    let last = trimmed[token_start..].trim();
    if last.is_empty() {
        return Err(format!("malformed expression '{trimmed}'"));
    }
    let val = parse_ld_size_literal(last)?;
    let total = match (acc, pending_op) {
        (None, _) => val,
        (Some(cur), '+') => cur
            .checked_add(val)
            .ok_or_else(|| format!("expression overflow in '{trimmed}'"))?,
        (Some(cur), '-') => cur
            .checked_sub(val)
            .ok_or_else(|| format!("expression underflow in '{trimmed}'"))?,
        _ => unreachable!(),
    };
    Ok(total)
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-'
}

fn parse_memory_block(
    body: &str,
    regions: &mut Vec<MemoryRegion>,
    seen: &mut HashSet<String>,
) -> Result<(), String> {
    let bytes = body.as_bytes();
    let mut i = 0usize;

    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len() && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b';') {
            *idx += 1;
        }
    };

    loop {
        skip_ws(&mut i);
        if i >= bytes.len() {
            break;
        }

        // Parse region name
        let name_start = i;
        while i < bytes.len() && is_ident_char(bytes[i]) {
            i += 1;
        }
        if i == name_start {
            return Err(format!(
                "unexpected character '{}' in MEMORY block",
                body[i..].chars().next().unwrap_or('?')
            ));
        }
        let name = body[name_start..i].to_string();

        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }

        // Optional attributes: (rwx)
        let mut attributes = String::new();
        if i < bytes.len() && bytes[i] == b'(' {
            i += 1;
            let attr_start = i;
            while i < bytes.len() && bytes[i] != b')' {
                i += 1;
            }
            if i >= bytes.len() {
                return Err(format!("unterminated attribute list for region '{name}'"));
            }
            attributes = body[attr_start..i].trim().to_string();
            i += 1; // skip ')'
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
        }

        // Expect ':'
        if i >= bytes.len() || bytes[i] != b':' {
            return Err(format!(
                "expected ':' after region '{name}' in MEMORY block"
            ));
        }
        i += 1;

        // Parse ORIGIN/org/o = <expr>, LENGTH/len/l = <expr>
        let mut origin: Option<u64> = None;
        let mut length: Option<u64> = None;

        for field_idx in 0..2 {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let kw_start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let kw = body[kw_start..i].to_ascii_lowercase();
            if kw.is_empty() {
                return Err(format!(
                    "expected ORIGIN or LENGTH keyword for region '{name}'"
                ));
            }

            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
            } else {
                return Err(format!("expected '=' after '{kw}' for region '{name}'"));
            }

            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }

            // Read expression up to ',', ';', or newline (for the second field).
            let expr_start = i;
            while i < bytes.len() {
                let b = bytes[i];
                if b == b',' || b == b';' || b == b'\n' || b == b'\r' {
                    break;
                }
                i += 1;
            }
            let expr_str = body[expr_start..i].trim();
            let val = parse_ld_expr(expr_str).map_err(|e| {
                format!("invalid {kw} expression '{expr_str}' for region '{name}': {e}")
            })?;

            match kw.as_str() {
                "origin" | "org" | "o" => {
                    if origin.is_some() {
                        return Err(format!("duplicate ORIGIN for region '{name}'"));
                    }
                    origin = Some(val);
                }
                "length" | "len" | "l" => {
                    if length.is_some() {
                        return Err(format!("duplicate LENGTH for region '{name}'"));
                    }
                    length = Some(val);
                }
                _ => {
                    return Err(format!(
                        "unexpected keyword '{kw}' in MEMORY entry for region '{name}'"
                    ));
                }
            }

            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            if field_idx == 0 {
                if i < bytes.len() && bytes[i] == b',' {
                    i += 1;
                } else {
                    return Err(format!(
                        "expected ',' between ORIGIN and LENGTH for region '{name}'"
                    ));
                }
            } else if i < bytes.len() && (bytes[i] == b';' || bytes[i] == b',') {
                i += 1;
            }
        }

        let origin = origin.ok_or_else(|| format!("missing ORIGIN for region '{name}'"))?;
        let length = length.ok_or_else(|| format!("missing LENGTH for region '{name}'"))?;

        let end = origin
            .checked_add(length)
            .ok_or_else(|| format!("address overflow in region '{name}'"))?;
        if end > ADDR_SPACE_LIMIT_32 {
            return Err(format!(
                "region '{name}' (0x{origin:08x} + 0x{length:x}) exceeds 32-bit address space"
            ));
        }

        if !seen.insert(name.clone()) {
            return Err(format!("duplicate MEMORY region '{name}'"));
        }

        regions.push(MemoryRegion {
            name,
            origin,
            length,
            attributes,
        });
    }

    Ok(())
}

/// Parse all `MEMORY { ... }` blocks from a GNU linker script.
pub fn parse_linker_script_memory(script: &str) -> Result<Vec<MemoryRegion>, String> {
    let cleaned = strip_linker_comments(script)?;
    let bytes = cleaned.as_bytes();
    let mut regions = Vec::new();
    let mut seen = HashSet::new();
    let mut found_block = false;
    let mut outer_depth = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'{' {
            outer_depth += 1;
            i += 1;
            continue;
        }
        if bytes[i] == b'}' {
            outer_depth = outer_depth.saturating_sub(1);
            i += 1;
            continue;
        }
        // Look for standalone top-level identifier `MEMORY` (case-insensitive) followed by `{`.
        if outer_depth == 0
            && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            && (i == 0 || (bytes[i - 1] != b'.' && !is_ident_char(bytes[i - 1])))
        {
            let start = i;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            if cleaned[start..i].eq_ignore_ascii_case("MEMORY") {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'{' {
                    found_block = true;
                    let body_start = j + 1;
                    let mut depth = 1usize;
                    let mut k = body_start;
                    while k < bytes.len() && depth > 0 {
                        match bytes[k] {
                            b'{' => depth += 1,
                            b'}' => depth -= 1,
                            _ => {}
                        }
                        k += 1;
                    }
                    if depth != 0 {
                        return Err(
                            "unterminated MEMORY { ... } block in linker script".to_string()
                        );
                    }
                    let body = &cleaned[body_start..k - 1];
                    parse_memory_block(body, &mut regions, &mut seen)?;
                    i = k;
                    continue;
                }
            }
        } else {
            i += 1;
        }
    }

    if !found_block {
        return Err("no MEMORY { ... } block found in linker script".to_string());
    }
    if regions.is_empty() {
        return Err("MEMORY block defines zero regions".to_string());
    }

    Ok(regions)
}

fn is_include_path_delim(b: u8) -> bool {
    b.is_ascii_whitespace() || b == b';' || b == b'{' || b == b'}'
}

fn parse_include_directive_at(
    cleaned: &str,
    kw_end: usize,
) -> Result<Option<(String, usize)>, String> {
    let bytes = cleaned.as_bytes();
    let mut j = kw_end;
    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
        j += 1;
    }
    if j >= bytes.len() || bytes[j] == b'\n' || bytes[j] == b'\r' || bytes[j] == b';' {
        return Err("INCLUDE directive is missing a file path".to_string());
    }
    // Ignore `INCLUDE = ...` or `INCLUDE : ...` if used as a symbol/region identifier.
    if bytes[j] == b'=' || bytes[j] == b':' || bytes[j] == b'(' || bytes[j] == b'{' {
        return Ok(None);
    }

    let (raw_path, next_idx) = if bytes[j] == b'"' || bytes[j] == b'\'' {
        let quote = bytes[j];
        j += 1;
        let path_start = j;
        while j < bytes.len() && bytes[j] != quote && bytes[j] != b'\n' && bytes[j] != b'\r' {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != quote {
            return Err("unterminated quoted path in INCLUDE directive".to_string());
        }
        let p = cleaned[path_start..j].trim().to_string();
        j += 1;
        (p, j)
    } else {
        let path_start = j;
        while j < bytes.len() && !is_include_path_delim(bytes[j]) {
            j += 1;
        }
        let p = cleaned[path_start..j].trim().to_string();
        (p, j)
    };

    if raw_path.is_empty() {
        return Err("INCLUDE directive has an empty file path".to_string());
    }

    let mut end = next_idx;
    while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b';' {
        end += 1;
    }
    Ok(Some((raw_path, end)))
}

enum CandidateOutcome {
    Found(PathBuf),
    NotFound,
}

fn resolve_include_under_root(
    display_parent: &Path,
    base_dir: &Path,
    allowed_root: &Path,
    inc_path: &str,
) -> Result<CandidateOutcome, String> {
    let raw = Path::new(inc_path);
    if raw.is_absolute() {
        return Err(format!(
            "{}: INCLUDE '{inc_path}' must be a relative path within allowed search roots",
            display_parent.display()
        ));
    }

    let mut cur = base_dir.to_path_buf();
    for comp in raw.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "{}: INCLUDE '{inc_path}' must be a relative path within allowed search roots",
                    display_parent.display()
                ));
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() || !cur.starts_with(allowed_root) {
                    return Err(format!(
                        "{}: INCLUDE '{inc_path}' escapes allowed search root '{}'",
                        display_parent.display(),
                        allowed_root.display()
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return Err(format!(
                                "{}: INCLUDE '{inc_path}' must not traverse or target a symbolic link",
                                display_parent.display()
                            ));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(CandidateOutcome::NotFound);
                    }
                    Err(e) => {
                        return Err(format!(
                            "{}: failed to inspect INCLUDE '{inc_path}': {e}",
                            display_parent.display()
                        ));
                    }
                }
            }
        }
    }

    let canonical = fs::canonicalize(&cur).map_err(|e| {
        format!(
            "{}: failed to resolve INCLUDE '{inc_path}': {e}",
            display_parent.display()
        )
    })?;
    if !canonical.starts_with(allowed_root) {
        return Err(format!(
            "{}: INCLUDE '{inc_path}' escapes allowed search root '{}'",
            display_parent.display(),
            allowed_root.display()
        ));
    }
    if !canonical.is_file() {
        return Err(format!(
            "{}: INCLUDE '{inc_path}' does not resolve to a regular file",
            display_parent.display()
        ));
    }
    Ok(CandidateOutcome::Found(canonical))
}

fn resolve_include_target(
    display_parent: &Path,
    parent_dir_canonical: &Path,
    parent_root_canonical: &Path,
    search_roots: &[PathBuf],
    inc_path: &str,
) -> Result<(PathBuf, PathBuf), String> {
    // 1. Try relative to the including script's directory (contained within its root).
    if let CandidateOutcome::Found(found) = resolve_include_under_root(
        display_parent,
        parent_dir_canonical,
        parent_root_canonical,
        inc_path,
    )? {
        return Ok((found, parent_root_canonical.to_path_buf()));
    }

    // 2. Try each configured `-L` search directory in order.
    for root in search_roots {
        if let CandidateOutcome::Found(found) =
            resolve_include_under_root(display_parent, root, root, inc_path)?
        {
            return Ok((found, root.clone()));
        }
    }

    let mut searched = vec![parent_dir_canonical.display().to_string()];
    for root in search_roots {
        let s = root.display().to_string();
        if !searched.contains(&s) {
            searched.push(s);
        }
    }
    Err(format!(
        "{}: INCLUDE file '{inc_path}' not found (searched: {})",
        display_parent.display(),
        searched.join(", ")
    ))
}

fn expand_linker_script_recursive(
    display_path: &Path,
    canonical_path: PathBuf,
    owning_root: &Path,
    search_roots: &[PathBuf],
    options: &LinkerScriptIncludeOptions,
    active_stack: &mut Vec<PathBuf>,
    files_loaded: &mut usize,
) -> Result<String, String> {
    *files_loaded += 1;
    if *files_loaded > options.max_files {
        return Err(format!(
            "{}: maximum INCLUDE file count ({}) exceeded",
            display_path.display(),
            options.max_files
        ));
    }

    let raw = fs::read_to_string(&canonical_path).map_err(|e| {
        format!(
            "failed to read linker script '{}': {e}",
            display_path.display()
        )
    })?;
    let cleaned =
        strip_linker_comments(&raw).map_err(|e| format!("{}: {e}", display_path.display()))?;

    let parent_dir = canonical_path.parent().unwrap_or(owning_root).to_path_buf();

    active_stack.push(canonical_path);

    let bytes = cleaned.as_bytes();
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0usize;
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            let ch = cleaned[i..].chars().next().unwrap();
            out.push(ch);
            if b == q {
                in_quote = None;
            }
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }

        if (b.is_ascii_alphabetic() || b == b'_')
            && (i == 0 || (bytes[i - 1] != b'.' && !is_ident_char(bytes[i - 1])))
        {
            let start = i;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            let ident = &cleaned[start..i];
            if ident.eq_ignore_ascii_case("INCLUDE")
                && let Some((inc_path, next_i)) = parse_include_directive_at(&cleaned, i)?
            {
                let (target_canonical, target_root) = resolve_include_target(
                    display_path,
                    &parent_dir,
                    owning_root,
                    search_roots,
                    &inc_path,
                )?;
                if active_stack.contains(&target_canonical) {
                    let mut chain: Vec<String> = active_stack
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    chain.push(target_canonical.display().to_string());
                    active_stack.pop();
                    return Err(format!(
                        "{}: cyclic INCLUDE detected for '{}': {}",
                        display_path.display(),
                        inc_path,
                        chain.join(" -> ")
                    ));
                }
                if active_stack.len() >= options.max_depth {
                    active_stack.pop();
                    return Err(format!(
                        "{}: maximum INCLUDE depth ({}) exceeded for '{}'",
                        display_path.display(),
                        options.max_depth,
                        inc_path
                    ));
                }
                let expanded = expand_linker_script_recursive(
                    &target_canonical,
                    target_canonical.clone(),
                    &target_root,
                    search_roots,
                    options,
                    active_stack,
                    files_loaded,
                )?;
                out.push('\n');
                out.push_str(&expanded);
                out.push('\n');
                i = next_i;
                continue;
            }
            out.push_str(ident);
            continue;
        }

        let ch = cleaned[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    active_stack.pop();
    Ok(out)
}

/// Read a GNU linker script from `path` and recursively expand `INCLUDE`
/// directives using script-relative resolution and `options.search_paths`.
pub fn resolve_linker_script_includes_from_file(
    path: &Path,
    options: &LinkerScriptIncludeOptions,
) -> Result<String, String> {
    if options.max_depth == 0 {
        return Err("linker script INCLUDE max_depth must be >= 1".to_string());
    }
    if options.max_files == 0 {
        return Err("linker script INCLUDE max_files must be >= 1".to_string());
    }

    let root_canonical = fs::canonicalize(path)
        .map_err(|e| format!("failed to read linker script '{}': {e}", path.display()))?;
    let root_dir = root_canonical
        .parent()
        .ok_or_else(|| {
            format!(
                "failed to determine parent directory for linker script '{}'",
                path.display()
            )
        })?
        .to_path_buf();

    let mut search_roots = Vec::with_capacity(options.search_paths.len());
    for sp in &options.search_paths {
        let canon = fs::canonicalize(sp).map_err(|e| {
            format!(
                "failed to resolve linker script search path '{}': {e}",
                sp.display()
            )
        })?;
        if !canon.is_dir() {
            return Err(format!(
                "linker script search path '{}' is not a directory",
                sp.display()
            ));
        }
        search_roots.push(canon);
    }

    let mut active_stack = Vec::new();
    let mut files_loaded = 0usize;
    expand_linker_script_recursive(
        path,
        root_canonical,
        &root_dir,
        &search_roots,
        options,
        &mut active_stack,
        &mut files_loaded,
    )
}

/// Parse all `MEMORY { ... }` blocks from a GNU linker script file on disk,
/// resolving nested `INCLUDE` directives relative to the script directory.
pub fn parse_linker_script_memory_from_file(path: &Path) -> Result<Vec<MemoryRegion>, String> {
    parse_linker_script_memory_from_file_with_options(path, &LinkerScriptIncludeOptions::default())
}

/// Parse all `MEMORY { ... }` blocks from a GNU linker script file on disk,
/// resolving nested `INCLUDE` directives using script-relative and `-L` search paths.
pub fn parse_linker_script_memory_from_file_with_options(
    path: &Path,
    options: &LinkerScriptIncludeOptions,
) -> Result<Vec<MemoryRegion>, String> {
    let expanded = resolve_linker_script_includes_from_file(path, options)?;
    parse_linker_script_memory(&expanded)
}

/// Find the index of the first region that owns `[addr, addr + size)`.
///
/// Prefers full containment first; falls back to the first region containing
/// `addr` (so overflowing sections are still attributed to their target bank
/// rather than silently disappearing). Returning at most one region index
/// prevents double-counting when linker scripts declare overlapping aliases.
fn find_owning_region(regions: &[MemoryRegion], addr: u64, size: u64) -> Option<usize> {
    if let Some(idx) = regions.iter().position(|r| r.contains_range(addr, size)) {
        return Some(idx);
    }
    regions.iter().position(|r| r.contains_addr(addr))
}

/// Resolve the Load Memory Address (LMA) of a non-`SHT_NOBITS` `SHF_ALLOC` section
/// from the containing `PT_LOAD` program header's `p_paddr`.
fn resolve_section_lma(sh: &Elf32Shdr, phdrs: &[Elf32Phdr]) -> u64 {
    let vma = u64::from(sh.sh_addr);
    if sh.sh_type == SHT_NOBITS || sh.sh_size == 0 {
        return vma;
    }

    if let Some(ph) = crate::find_section_pt_load(sh, phdrs) {
        return u64::from(ph.p_paddr).saturating_add(vma - u64::from(ph.p_vaddr));
    }

    vma
}

/// Options controlling ELF32 memory usage analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryAnalysisOptions {
    /// Whether to scan `.symtab` and populate per-region and unmapped symbol lists.
    pub include_symbols: bool,
}

impl Default for MemoryAnalysisOptions {
    fn default() -> Self {
        Self {
            include_symbols: true,
        }
    }
}

/// Analyze an ELF32 binary (`EM_TRICORE` or `EM_V800`) against `regions` and
/// return deterministic per-region VMA and LMA utilization.
pub fn analyze_elf32_memory(
    bytes: &[u8],
    regions: &[MemoryRegion],
) -> Result<MemoryUsageReport, String> {
    analyze_elf32_memory_with_options(bytes, regions, MemoryAnalysisOptions::default())
}

/// Analyze an ELF32 binary (`EM_TRICORE` or `EM_V800`) against `regions` with
/// configurable analysis options (e.g., skipping `.symtab` materialization when
/// symbol-level reporting is not requested).
pub fn analyze_elf32_memory_with_options(
    bytes: &[u8],
    regions: &[MemoryRegion],
    options: MemoryAnalysisOptions,
) -> Result<MemoryUsageReport, String> {
    let (hdr, phdrs) = parse_elf32(bytes)?;
    let arch = match hdr.e_machine {
        EM_TRICORE => Architecture::TriCore,
        EM_V800 => Architecture::Rh850,
        other => {
            return Err(format!(
                "unsupported ELF32 e_machine {other} (expected EM_TRICORE={EM_TRICORE} or EM_V800={EM_V800})"
            ));
        }
    };

    if hdr.e_type != ET_EXEC && hdr.e_type != ET_REL {
        return Err(format!(
            "unsupported ELF32 e_type {} (expected ET_EXEC={ET_EXEC} or ET_REL={ET_REL})",
            hdr.e_type
        ));
    }

    // Validate PT_LOAD bounds and alignment for the detected architecture without re-parsing.
    let validation = validate_parsed_elf32(bytes, &hdr, &phdrs, arch)?;
    let sections = parse_elf32_sections(bytes, &hdr)?;

    let mut region_sections: Vec<Vec<SectionPlacement>> = vec![Vec::new(); regions.len()];
    let mut region_symbols: Vec<Vec<SymbolPlacement>> = vec![Vec::new(); regions.len()];
    let mut unmapped_sections: Vec<UnmappedSection> = Vec::new();
    let mut unmapped_symbols: Vec<SymbolPlacement> = Vec::new();

    #[derive(Clone, Copy)]
    struct SectionMapping {
        vma: u64,
        lma: u64,
        vma_region: Option<usize>,
        lma_region: Option<usize>,
        has_distinct_lma: bool,
    }
    let mut section_mappings: Vec<Option<SectionMapping>> = if options.include_symbols {
        vec![None; sections.len()]
    } else {
        Vec::new()
    };

    for (sec_idx, sh) in sections.iter().enumerate() {
        if (sh.sh_flags & SHF_ALLOC) == 0 || sh.sh_size == 0 {
            continue;
        }
        let vma = u64::from(sh.sh_addr);
        let size = u64::from(sh.sh_size);
        let lma = resolve_section_lma(sh, &phdrs);

        // 1. Attribute VMA placement (runtime RAM or Flash).
        let vma_region = find_owning_region(regions, vma, size);
        if let Some(idx) = vma_region {
            region_sections[idx].push(SectionPlacement {
                name: sh.name.clone(),
                sh_type: sh.sh_type,
                sh_flags: sh.sh_flags,
                vma,
                lma,
                size,
                placement: PlacementKind::Vma,
            });
        } else {
            unmapped_sections.push(UnmappedSection {
                name: sh.name.clone(),
                vma,
                lma,
                size,
                placement: PlacementKind::Vma,
            });
        }

        // 2. Attribute LMA placement for initialized (non-NOBITS) sections whose
        //    load address differs from their runtime VMA (e.g., `.data` stored in Flash
        //    and copied to RAM at startup). Avoid double-counting if LMA maps to the
        //    same region as VMA.
        let mut distinct_lma_region = None;
        let mut has_distinct_lma = false;
        if sh.sh_type != SHT_NOBITS && lma != vma {
            let lma_region = find_owning_region(regions, lma, size);
            match lma_region {
                Some(idx) if Some(idx) != vma_region => {
                    distinct_lma_region = Some(idx);
                    has_distinct_lma = true;
                    region_sections[idx].push(SectionPlacement {
                        name: sh.name.clone(),
                        sh_type: sh.sh_type,
                        sh_flags: sh.sh_flags,
                        vma,
                        lma,
                        size,
                        placement: PlacementKind::Lma,
                    });
                }
                Some(_) => {
                    // LMA and VMA landed in the same region; do not double-count.
                }
                None => {
                    has_distinct_lma = true;
                    unmapped_sections.push(UnmappedSection {
                        name: sh.name.clone(),
                        vma,
                        lma,
                        size,
                        placement: PlacementKind::Lma,
                    });
                }
            }
        }

        if options.include_symbols {
            section_mappings[sec_idx] = Some(SectionMapping {
                vma,
                lma,
                vma_region,
                lma_region: distinct_lma_region,
                has_distinct_lma,
            });
        }
    }

    // 3. Attribute `.symtab` symbols (`STT_FUNC` and `STT_OBJECT` with non-zero size)
    //    using zero-allocation `visit_elf32_symbols`, deduplicating aliased symbols
    //    that share `(st_shndx, st_value, st_size)`.
    let has_symtab = sections.iter().any(|sh| {
        sh.sh_type == SHT_SYMTAB
            && sh.sh_entsize >= 16
            && (sh.sh_link as usize) < sections.len()
            && sections[sh.sh_link as usize].sh_type == SHT_STRTAB
    });

    // Best-effort DWARF compile-unit index; stripped or malformed DWARF sections
    // degrade gracefully without failing memory analysis. Skip DWARF parsing
    // entirely when symbol attribution is disabled.
    let dwarf_info = if options.include_symbols {
        DwarfDebugInfo::parse_from_sections(bytes, &hdr, &sections)
            .ok()
            .filter(DwarfDebugInfo::has_debug_info)
    } else {
        None
    };
    let has_debug_info = dwarf_info.is_some();

    if options.include_symbols && has_symtab {
        struct SymCandidate {
            bind_rank: u8,
            name: String,
            kind: SymbolKind,
            file: Option<String>,
        }

        let mut grouped: BTreeMap<(usize, u64, u64), Vec<SymCandidate>> = BTreeMap::new();
        let mut current_file: Option<String> = None;

        visit_elf32_symbols(bytes, &sections, |sym| {
            let st_type = sym.st_type();
            if st_type == STT_FILE {
                let fname = String::from_utf8_lossy(sym.name);
                current_file = if fname.is_empty() {
                    None
                } else {
                    Some(fname.into_owned())
                };
                return ControlFlow::Continue(());
            }

            let kind = match st_type {
                STT_FUNC => SymbolKind::Func,
                STT_OBJECT => SymbolKind::Object,
                _ => return ControlFlow::Continue(()),
            };
            if sym.st_size == 0 || sym.name.is_empty() {
                return ControlFlow::Continue(());
            }
            if sym.st_shndx == SHN_UNDEF || sym.st_shndx >= SHN_LORESERVE {
                return ControlFlow::Continue(());
            }
            let sec_idx = sym.st_shndx as usize;
            let Some(mapping) = section_mappings.get(sec_idx).and_then(|m| *m) else {
                return ControlFlow::Continue(());
            };

            let sym_vma = if hdr.e_type == ET_REL {
                mapping.vma.saturating_add(u64::from(sym.st_value))
            } else {
                u64::from(sym.st_value)
            };
            let sym_size = u64::from(sym.st_size);
            let bind = sym.st_bind();
            let bind_rank = match bind {
                STB_GLOBAL => 0,
                STB_WEAK => 1,
                STB_LOCAL => 2,
                _ => 3,
            };
            let name = String::from_utf8_lossy(sym.name).into_owned();
            let dwarf_file = || {
                dwarf_info.as_ref().and_then(|db| {
                    u32::try_from(sym_vma)
                        .ok()
                        .and_then(|addr| db.lookup_compile_unit(&name, addr))
                        .map(str::to_string)
                })
            };
            let file = if bind == STB_LOCAL {
                current_file.clone().or_else(dwarf_file)
            } else {
                dwarf_file()
            };

            grouped
                .entry((sec_idx, sym_vma, sym_size))
                .or_default()
                .push(SymCandidate {
                    bind_rank,
                    name,
                    kind,
                    file,
                });

            ControlFlow::Continue(())
        })?;

        for ((sec_idx, sym_vma, sym_size), mut candidates) in grouped {
            candidates.sort_by(|a, b| {
                a.bind_rank
                    .cmp(&b.bind_rank)
                    .then_with(|| a.name.cmp(&b.name))
            });
            let primary = candidates.remove(0);
            let mut file = primary.file;
            let mut aliases = Vec::new();
            for cand in candidates {
                if file.is_none() && cand.file.is_some() {
                    file = cand.file;
                }
                if cand.name != primary.name && !aliases.contains(&cand.name) {
                    aliases.push(cand.name);
                }
            }
            aliases.sort();

            let demangled_name = demangle_symbol(&primary.name);
            let crate_name = extract_crate_name(&primary.name);

            let sh = &sections[sec_idx];
            let mapping = section_mappings[sec_idx].expect("validated above");

            let vma_sym = SymbolPlacement {
                name: primary.name.clone(),
                demangled_name: demangled_name.clone(),
                crate_name: crate_name.clone(),
                kind: primary.kind,
                section: sh.name.clone(),
                placement: PlacementKind::Vma,
                addr: sym_vma,
                size: sym_size,
                file: file.clone(),
                aliases: aliases.clone(),
            };
            if let Some(idx) = mapping.vma_region {
                region_symbols[idx].push(vma_sym);
            } else {
                unmapped_symbols.push(vma_sym);
            }

            if mapping.has_distinct_lma {
                let sym_lma = mapping
                    .lma
                    .saturating_add(sym_vma.saturating_sub(mapping.vma));
                let lma_sym = SymbolPlacement {
                    name: primary.name,
                    demangled_name,
                    crate_name,
                    kind: primary.kind,
                    section: sh.name.clone(),
                    placement: PlacementKind::Lma,
                    addr: sym_lma,
                    size: sym_size,
                    file,
                    aliases,
                };
                if let Some(idx) = mapping.lma_region {
                    region_symbols[idx].push(lma_sym);
                } else {
                    unmapped_symbols.push(lma_sym);
                }
            }
        }
    }

    let sort_symbols = |syms: &mut Vec<SymbolPlacement>| {
        syms.sort_by(|a, b| {
            b.size
                .cmp(&a.size)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.section.cmp(&b.section))
                .then_with(|| a.addr.cmp(&b.addr))
        });
    };

    let mut region_usages = Vec::with_capacity(regions.len());
    let mut total_flash_used = 0u64;
    let mut total_ram_used = 0u64;

    for ((region, mut placed), mut syms) in regions.iter().zip(region_sections).zip(region_symbols)
    {
        placed.sort_by(|a, b| {
            a.effective_addr()
                .cmp(&b.effective_addr())
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.placement.cmp(&b.placement))
        });
        if options.include_symbols {
            sort_symbols(&mut syms);
        }

        let used_bytes: u64 = placed
            .iter()
            .fold(0u64, |acc, s| acc.saturating_add(s.size));
        let free_bytes = region.length.saturating_sub(used_bytes);
        let overflow_bytes = used_bytes.saturating_sub(region.length);
        let used_percent = if region.length > 0 {
            (used_bytes as f64 / region.length as f64) * 100.0
        } else {
            0.0
        };

        if region.is_flash_like() {
            total_flash_used = total_flash_used.saturating_add(used_bytes);
        } else if region.is_ram_like() {
            total_ram_used = total_ram_used.saturating_add(used_bytes);
        }

        region_usages.push(RegionUsage {
            region: region.clone(),
            used_bytes,
            free_bytes,
            overflow_bytes,
            used_percent,
            sections: placed,
            symbols: syms,
        });
    }

    unmapped_sections.sort_by(|a, b| {
        a.vma
            .cmp(&b.vma)
            .then_with(|| a.lma.cmp(&b.lma))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.placement.cmp(&b.placement))
    });
    if options.include_symbols {
        sort_symbols(&mut unmapped_symbols);
    }

    Ok(MemoryUsageReport {
        arch: validation.arch,
        entry: validation.entry,
        has_symtab,
        has_debug_info,
        regions: region_usages,
        unmapped_sections,
        unmapped_symbols,
        total_flash_used,
        total_ram_used,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Elf32Builder, ProgramHeaderSpec, SectionSpec, SegmentPayload};
    use crate::{PF_R, PF_W, PF_X, PT_LOAD, SHF_EXECINSTR, SHF_WRITE};

    const TC3XX_SCRIPT: &str = include_str!("../../../bsp/tricore-tc3xx/memory.x");
    const TC4XX_SCRIPT: &str = include_str!("../../../bsp/tricore-tc4xx/memory.x");
    const RH850_SCRIPT: &str = include_str!("../../../bsp/rh850-u2x/memory.x");

    fn make_load_phdr(
        vaddr: u32,
        paddr: u32,
        data: &[u8],
        memsz: u32,
        flags: u32,
    ) -> ProgramHeaderSpec {
        ProgramHeaderSpec {
            p_type: PT_LOAD,
            p_offset: None,
            p_vaddr: vaddr,
            p_paddr: paddr,
            p_filesz: data.len() as u32,
            p_memsz: memsz,
            p_flags: flags,
            p_align: 4,
            payload: SegmentPayload::Bytes(data.to_vec()),
        }
    }

    #[test]
    fn parses_bsp_tricore_tc3xx_memory_x() {
        let regions = parse_linker_script_memory(TC3XX_SCRIPT).unwrap();
        assert_eq!(regions.len(), 21);
        assert_eq!(regions[0].name, "PFLASH0");
        assert_eq!(regions[0].origin, 0x8000_0000);
        assert_eq!(regions[0].length, 3 * 1024 * 1024);
        assert_eq!(regions[0].attributes, "rx");

        let dspr0 = regions.iter().find(|r| r.name == "DSPR0").unwrap();
        assert_eq!(dspr0.origin, 0x7000_0000);
        assert_eq!(dspr0.length, 240 * 1024);
        assert_eq!(dspr0.attributes, "rwx");

        let dlmu0 = regions.iter().find(|r| r.name == "DLMU0").unwrap();
        assert_eq!(dlmu0.origin, 0xB000_0000);
        assert_eq!(dlmu0.length, 64 * 1024);

        let dlmu5 = regions.iter().find(|r| r.name == "DLMU5").unwrap();
        assert_eq!(dlmu5.origin, 0xB011_0000);
        assert_eq!(dlmu5.length, 64 * 1024);
    }

    #[test]
    fn parses_bsp_tricore_tc4xx_memory_x() {
        let regions = parse_linker_script_memory(TC4XX_SCRIPT).unwrap();
        assert_eq!(regions.len(), 21);
        assert_eq!(regions[0].name, "PFLASH00");
        assert_eq!(regions[0].origin, 0x8000_0000);
        assert_eq!(regions[0].length, 2 * 1024 * 1024);

        let dlmu0 = regions.iter().find(|r| r.name == "DLMU0").unwrap();
        assert_eq!(dlmu0.origin, 0xB000_0000);
        assert_eq!(dlmu0.length, 512 * 1024);

        let dlmu5 = regions.iter().find(|r| r.name == "DLMU5").unwrap();
        assert_eq!(dlmu5.origin, 0xB028_0000);
        assert_eq!(dlmu5.length, 512 * 1024);
    }

    #[test]
    fn parses_bsp_rh850_u2x_memory_x() {
        let regions = parse_linker_script_memory(RH850_SCRIPT).unwrap();
        assert_eq!(regions.len(), 9);
        assert_eq!(regions[0].name, "CFLASH");
        assert_eq!(regions[0].origin, 0x0000_0000);
        assert_eq!(regions[0].length, 6 * 1024 * 1024);
        let opbt = regions.iter().find(|r| r.name == "OPBT_AREA").unwrap();
        assert_eq!(opbt.origin, 0xFF32_0080);
        assert_eq!(opbt.length, 32);
        let lram = regions.iter().find(|r| r.name == "LOCAL_RAM").unwrap();
        assert_eq!(lram.origin, 0xFDE0_0000);
        assert_eq!(lram.length, 64 * 1024);
        let cram = regions.iter().find(|r| r.name == "CLUSTER_RAM").unwrap();
        assert_eq!(cram.origin, 0xFE00_0000);
        assert_eq!(cram.length, 384 * 1024);
    }

    #[test]
    fn parses_custom_ld_variants_and_rejects_malformed() {
        let script = r#"
            /* Custom user script */
            // Single-line comment
            MEMORY {
                FLASH (rx) : org = 0x80000000, len = 1M + 64K;
                RAM (rwx)  : o = 0x70000000, l = 128k
                NOATTR     : ORIGIN = 0x90000000, LENGTH = 4096
            }
        "#;
        let regions = parse_linker_script_memory(script).unwrap();
        assert_eq!(regions.len(), 3);
        assert_eq!(regions[0].length, 1024 * 1024 + 64 * 1024);
        assert_eq!(regions[1].length, 128 * 1024);
        assert_eq!(regions[2].attributes, "");
        assert_eq!(regions[2].length, 4096);

        assert!(parse_linker_script_memory("SECTIONS {}").is_err());
        assert!(parse_linker_script_memory("MEMORY {}").is_err());
        assert!(
            parse_linker_script_memory("MEMORY { A (rx) : ORIGIN = 0x0, LENGTH = 4K\n A (rx) : ORIGIN = 0x1000, LENGTH = 4K }")
                .is_err()
        );
        assert!(
            parse_linker_script_memory(
                "/* unterminated comment MEMORY { A : ORIGIN = 0, LENGTH = 4 }"
            )
            .is_err()
        );
    }

    #[test]
    fn computes_tricore_vma_and_lma_usage_accurately() {
        let regions = parse_linker_script_memory(TC3XX_SCRIPT).unwrap();
        let text_bytes = vec![0x90u8; 4096];
        let data_bytes = vec![0xAAu8; 256];
        let pspr_bytes = vec![0x55u8; 128];

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.entry(0x8000_0000);
        // .text in PFLASH0 (VMA == LMA)
        builder.add_phdr(make_load_phdr(
            0x8000_0000,
            0x8000_0000,
            &text_bytes,
            4096,
            PF_R | PF_X,
        ));
        // .pspr_code in PSPR0, LMA in PFLASH0
        builder.add_phdr(make_load_phdr(
            0x7010_0000,
            0x8000_1000,
            &pspr_bytes,
            128,
            PF_R | PF_X,
        ));
        // .data in DSPR0, LMA in PFLASH0
        builder.add_phdr(make_load_phdr(
            0x7000_0000,
            0x8000_1080,
            &data_bytes,
            256,
            PF_R | PF_W,
        ));

        builder.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text_bytes);
        let mut pspr_sec = SectionSpec::progbits(".pspr_code", &pspr_bytes);
        pspr_sec.sh_flags = SHF_ALLOC | SHF_EXECINSTR;
        pspr_sec.sh_addr = 0x7010_0000;
        builder.add_section(pspr_sec);

        let mut data_sec = SectionSpec::progbits(".data", &data_bytes);
        data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
        data_sec.sh_addr = 0x7000_0000;
        builder.add_section(data_sec);

        builder.add_section(SectionSpec::nobits(
            ".bss",
            SHF_ALLOC | SHF_WRITE,
            0x7000_0100,
            1024,
        ));
        builder.add_section(SectionSpec::nobits(
            ".stack",
            SHF_ALLOC | SHF_WRITE,
            0x7000_0500,
            16384,
        ));

        let elf = builder.build();
        let report = analyze_elf32_memory(&elf, &regions).unwrap();
        assert_eq!(report.arch, Architecture::TriCore);
        assert!(report.unmapped_sections.is_empty());

        let pflash0 = report
            .regions
            .iter()
            .find(|r| r.region.name == "PFLASH0")
            .unwrap();
        // 4096 (.text VMA) + 128 (.pspr_code LMA) + 256 (.data LMA) = 4480
        assert_eq!(pflash0.used_bytes, 4480);
        assert_eq!(pflash0.sections.len(), 3);

        let dspr0 = report
            .regions
            .iter()
            .find(|r| r.region.name == "DSPR0")
            .unwrap();
        // 256 (.data VMA) + 1024 (.bss) + 16384 (.stack) = 17664
        assert_eq!(dspr0.used_bytes, 17664);

        let pspr0 = report
            .regions
            .iter()
            .find(|r| r.region.name == "PSPR0")
            .unwrap();
        assert_eq!(pspr0.used_bytes, 128);
    }

    #[test]
    fn computes_rh850_vma_and_lma_and_does_not_double_count_aliases() {
        // Include an explicit overlapping alias region to verify zero double-counting.
        let script = format!(
            "{RH850_SCRIPT}\nMEMORY {{ LOCAL_RAM_ALIAS (rwx) : ORIGIN = 0xFDE00000, LENGTH = 64K }}"
        );
        let regions = parse_linker_script_memory(&script).unwrap();

        let text_bytes = vec![0x00u8; 2048];
        let data_bytes = vec![0x11u8; 512];
        let opbt_bytes = vec![0xFFu8; 32];

        let mut builder = Elf32Builder::new(ET_EXEC, EM_V800);
        builder.entry(0x0000_0000);
        builder.add_phdr(make_load_phdr(
            0x0000_0000,
            0x0000_0000,
            &text_bytes,
            2048,
            PF_R | PF_X,
        ));
        builder.add_phdr(make_load_phdr(
            0xFDE0_0000,
            0x0000_0800,
            &data_bytes,
            512,
            PF_R | PF_W,
        ));
        builder.add_phdr(make_load_phdr(
            0xFF32_0080,
            0xFF32_0080,
            &opbt_bytes,
            32,
            PF_R,
        ));

        builder.add_text(0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &text_bytes);
        let mut data_sec = SectionSpec::progbits(".data", &data_bytes);
        data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
        data_sec.sh_addr = 0xFDE0_0000;
        builder.add_section(data_sec);

        let mut opbt_sec = SectionSpec::progbits(".opbt", &opbt_bytes);
        opbt_sec.sh_flags = SHF_ALLOC;
        opbt_sec.sh_addr = 0xFF32_0080;
        builder.add_section(opbt_sec);

        builder.add_section(SectionSpec::nobits(
            ".shared_bss",
            SHF_ALLOC | SHF_WRITE,
            0xFE00_0000,
            4096,
        ));
        // Unmapped section at 0xBEEF_0000
        builder.add_section(SectionSpec::nobits(
            ".mystery",
            SHF_ALLOC | SHF_WRITE,
            0xBEEF_0000,
            64,
        ));

        let elf = builder.build();
        let report = analyze_elf32_memory(&elf, &regions).unwrap();
        assert_eq!(report.arch, Architecture::Rh850);

        let cflash = report
            .regions
            .iter()
            .find(|r| r.region.name == "CFLASH")
            .unwrap();
        assert_eq!(cflash.used_bytes, 2048 + 512);
        let lram = report
            .regions
            .iter()
            .find(|r| r.region.name == "LOCAL_RAM")
            .unwrap();
        assert_eq!(lram.used_bytes, 512);
        let alias = report
            .regions
            .iter()
            .find(|r| r.region.name == "LOCAL_RAM_ALIAS")
            .unwrap();
        assert_eq!(
            alias.used_bytes, 0,
            "overlapping alias must not double-count"
        );
        let cram = report
            .regions
            .iter()
            .find(|r| r.region.name == "CLUSTER_RAM")
            .unwrap();
        assert_eq!(cram.used_bytes, 4096);
        let opbt = report
            .regions
            .iter()
            .find(|r| r.region.name == "OPBT_AREA")
            .unwrap();
        assert_eq!(opbt.used_bytes, 32);

        assert_eq!(report.unmapped_sections.len(), 1);
        assert_eq!(report.unmapped_sections[0].name, ".mystery");
        assert_eq!(report.unmapped_sections[0].size, 64);
    }

    #[test]
    fn rejects_truncated_or_unknown_machine_elf() {
        let regions = parse_linker_script_memory(TC3XX_SCRIPT).unwrap();
        assert!(analyze_elf32_memory(&[0x7F, b'E', b'L', b'F'], &regions).is_err());

        let mut bad_machine = Elf32Builder::new(ET_EXEC, 40 /* EM_ARM */);
        bad_machine.add_phdr(make_load_phdr(
            0x8000_0000,
            0x8000_0000,
            &[0; 4],
            4,
            PF_R | PF_X,
        ));
        bad_machine.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &[0; 4]);
        let err = analyze_elf32_memory(&bad_machine.build(), &regions).unwrap_err();
        assert!(err.contains("unsupported ELF32 e_machine"), "{err}");
    }

    #[test]
    fn negated_attrs_and_nested_memory_section_name_handled_correctly() {
        let script = r#"
MEMORY {
  FLASH (rx!w) : ORIGIN = 0x80000000, LENGTH = 256K
  RAM   (rwx)  : ORIGIN = 0x70000000, LENGTH = 64K
}
SECTIONS {
  .memory {
    *(.memory .memory.*)
  } > RAM
}
"#;
        let regions = parse_linker_script_memory(script).unwrap();
        assert_eq!(regions.len(), 2);
        assert!(regions[0].is_flash_like());
        assert!(!regions[0].is_ram_like());
        assert!(!regions[1].is_flash_like());
        assert!(regions[1].is_ram_like());
    }

    #[test]
    fn attributes_symbols_captures_stt_file_and_deduplicates_aliases() {
        use crate::test_support::{SHN_ABS, SymbolSpec};

        let regions = parse_linker_script_memory(TC3XX_SCRIPT).unwrap();
        let text_bytes = vec![0x00u8; 2048];
        let data_bytes = vec![0xAAu8; 256];

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.entry(0x8000_0000);
        builder.add_phdr(make_load_phdr(
            0x8000_0000,
            0x8000_0000,
            &text_bytes,
            2048,
            PF_R | PF_X,
        ));
        builder.add_phdr(make_load_phdr(
            0x7000_0000,
            0x8000_0800,
            &data_bytes,
            256,
            PF_R | PF_W,
        ));

        let text_shndx = builder.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text_bytes);
        // With symtab emitted: 0=NULL, 1=.text, 2=.symtab, 3=.strtab, 4=.shstrtab, 5=.data, 6=.bss
        let mut data_sec = SectionSpec::progbits(".data", &data_bytes);
        data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
        data_sec.sh_addr = 0x7000_0000;
        builder.add_section(data_sec);
        builder.add_section(SectionSpec::nobits(
            ".bss",
            SHF_ALLOC | SHF_WRITE,
            0x7000_0100,
            512,
        ));
        let data_shndx: u16 = 5;
        let bss_shndx: u16 = 6;

        // STT_FILE followed by local function & local object
        builder.add_symbol(SymbolSpec::typed(
            "control.c",
            0,
            0,
            (STB_LOCAL << 4) | STT_FILE,
            SHN_ABS,
        ));
        builder.add_symbol(SymbolSpec::typed(
            "pid_step",
            0x8000_0000,
            128,
            (STB_LOCAL << 4) | STT_FUNC,
            text_shndx,
        ));
        builder.add_symbol(SymbolSpec::typed(
            "s_ring_buf",
            0x7000_0100,
            512,
            (STB_LOCAL << 4) | STT_OBJECT,
            bss_shndx,
        ));
        // Global function + weak alias at the exact same address & size
        builder.add_func_symbol("main_loop", 0x8000_0100, 256, text_shndx);
        builder.add_symbol(SymbolSpec::typed(
            "main_loop_alias",
            0x8000_0100,
            256,
            (STB_WEAK << 4) | STT_FUNC,
            text_shndx,
        ));
        // Zero-size symbol (must be ignored)
        builder.add_func_symbol("zero_marker", 0x8000_0200, 0, text_shndx);
        // Global initialized data object in .data (VMA in DSPR0, LMA in PFLASH0)
        builder.add_symbol(SymbolSpec::typed(
            "g_cal_table",
            0x7000_0000,
            256,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_shndx,
        ));

        let elf = builder.build();
        let report = analyze_elf32_memory(&elf, &regions).unwrap();
        assert!(report.has_symtab);

        let pflash0 = report
            .regions
            .iter()
            .find(|r| r.region.name == "PFLASH0")
            .unwrap();
        // Expect 3 symbols in PFLASH0: g_cal_table (LMA 256), main_loop (VMA 256, aliased), pid_step (VMA 128)
        assert_eq!(pflash0.symbols.len(), 3, "{:?}", pflash0.symbols);
        assert_eq!(pflash0.symbols[0].name, "g_cal_table");
        assert_eq!(pflash0.symbols[0].placement, PlacementKind::Lma);
        assert_eq!(pflash0.symbols[0].addr, 0x8000_0800);
        assert_eq!(pflash0.symbols[0].size, 256);

        assert_eq!(pflash0.symbols[1].name, "main_loop");
        assert_eq!(pflash0.symbols[1].size, 256);
        assert_eq!(pflash0.symbols[1].aliases, vec!["main_loop_alias"]);
        assert_eq!(pflash0.symbols[1].file, None);

        assert_eq!(pflash0.symbols[2].name, "pid_step");
        assert_eq!(pflash0.symbols[2].size, 128);
        assert_eq!(pflash0.symbols[2].file.as_deref(), Some("control.c"));

        let dspr0 = report
            .regions
            .iter()
            .find(|r| r.region.name == "DSPR0")
            .unwrap();
        assert_eq!(dspr0.symbols.len(), 2, "{:?}", dspr0.symbols);
        assert_eq!(dspr0.symbols[0].name, "s_ring_buf");
        assert_eq!(dspr0.symbols[0].size, 512);
        assert_eq!(dspr0.symbols[0].file.as_deref(), Some("control.c"));
        assert_eq!(dspr0.symbols[1].name, "g_cal_table");
        assert_eq!(dspr0.symbols[1].placement, PlacementKind::Vma);
        assert_eq!(dspr0.symbols[1].addr, 0x7000_0000);
    }

    #[test]
    fn stripped_elf_reports_has_symtab_false_without_error() {
        let regions = parse_linker_script_memory(RH850_SCRIPT).unwrap();
        let text = vec![0x00u8; 512];
        let mut builder = Elf32Builder::new(ET_EXEC, EM_V800);
        builder.entry(0x0000_0000);
        builder.add_phdr(make_load_phdr(
            0x0000_0000,
            0x0000_0000,
            &text,
            512,
            PF_R | PF_X,
        ));
        builder.add_text(0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
        let elf = builder.build();

        let report = analyze_elf32_memory(&elf, &regions).unwrap();
        assert!(!report.has_symtab);
        let cflash = report
            .regions
            .iter()
            .find(|r| r.region.name == "CFLASH")
            .unwrap();
        assert_eq!(cflash.used_bytes, 512);
        assert!(cflash.symbols.is_empty());
    }

    #[test]
    fn analyze_with_include_symbols_false_preserves_sections_and_has_symtab_without_scanning() {
        use crate::test_support::SymbolSpec;

        let regions = parse_linker_script_memory(TC3XX_SCRIPT).unwrap();
        let text = vec![0x00u8; 1024];
        let data = vec![0x55u8; 256];

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.entry(0x8000_0000);
        builder
            .add_phdr(make_load_phdr(
                0x8000_0000,
                0x8000_0000,
                &text,
                1024,
                PF_R | PF_X,
            ))
            .add_phdr(make_load_phdr(
                0x7000_0000,
                0x8000_0800,
                &data,
                256,
                PF_R | PF_W,
            ));
        let text_idx = builder.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
        let mut data_sec = SectionSpec::progbits(".data", &data);
        data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
        data_sec.sh_addr = 0x7000_0000;
        builder.add_section(data_sec);
        let data_idx: u16 = 5;
        builder.add_func_symbol("main_loop", 0x8000_0000, 256, text_idx);
        builder.add_symbol(SymbolSpec::typed(
            "g_cal_table",
            0x7000_0000,
            256,
            (STB_GLOBAL << 4) | STT_OBJECT,
            data_idx,
        ));
        let elf = builder.build();

        let full = analyze_elf32_memory(&elf, &regions).unwrap();
        let no_syms = analyze_elf32_memory_with_options(
            &elf,
            &regions,
            MemoryAnalysisOptions {
                include_symbols: false,
            },
        )
        .unwrap();

        assert_eq!(no_syms.arch, full.arch);
        assert_eq!(no_syms.entry, full.entry);
        assert!(no_syms.has_symtab);
        assert_eq!(no_syms.has_symtab, full.has_symtab);
        assert_eq!(no_syms.total_flash_used, full.total_flash_used);
        assert_eq!(no_syms.total_ram_used, full.total_ram_used);
        assert_eq!(no_syms.unmapped_sections, full.unmapped_sections);
        assert!(no_syms.unmapped_symbols.is_empty());
        assert_eq!(no_syms.regions.len(), full.regions.len());

        for (r_no, r_full) in no_syms.regions.iter().zip(&full.regions) {
            assert_eq!(r_no.region, r_full.region);
            assert_eq!(r_no.used_bytes, r_full.used_bytes);
            assert_eq!(r_no.free_bytes, r_full.free_bytes);
            assert_eq!(r_no.overflow_bytes, r_full.overflow_bytes);
            assert_eq!(r_no.sections, r_full.sections);
            assert!(r_no.symbols.is_empty());
        }

        // Corrupt `.symtab` sh_size to extend past EOF: `include_symbols: true` must
        // fail while `include_symbols: false` succeeds without scanning `.symtab`.
        let (hdr, _) = parse_elf32(&elf).unwrap();
        let sections = parse_elf32_sections(&elf, &hdr).unwrap();
        let symtab_idx = sections
            .iter()
            .position(|sh| sh.sh_type == SHT_SYMTAB)
            .unwrap();
        let mut corrupted = elf.clone();
        let sh_size_off = (hdr.e_shoff as usize) + symtab_idx * (hdr.e_shentsize as usize) + 20;
        corrupted[sh_size_off..sh_size_off + 4].copy_from_slice(&u32::MAX.to_le_bytes());

        assert!(analyze_elf32_memory(&corrupted, &regions).is_err());
        let skipped = analyze_elf32_memory_with_options(
            &corrupted,
            &regions,
            MemoryAnalysisOptions {
                include_symbols: false,
            },
        )
        .unwrap();
        assert!(skipped.has_symtab);
        assert_eq!(skipped.total_flash_used, full.total_flash_used);
        assert_eq!(skipped.total_ram_used, full.total_ram_used);
    }

    #[test]
    fn resolves_nested_linker_script_includes_and_search_paths() {
        let dir = std::env::temp_dir().join(format!("rustauto_ld_inc_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let board_dir = dir.join("board");
        let shared_dir = dir.join("shared");
        let sub_dir = board_dir.join("sub");
        fs::create_dir_all(&sub_dir).unwrap();
        fs::create_dir_all(&shared_dir).unwrap();

        fs::write(
            shared_dir.join("flash.ld"),
            "MEMORY {\n  PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 2M\n}\n",
        )
        .unwrap();
        fs::write(
            sub_dir.join("ram.ld"),
            "/* nested include from search path */\nINCLUDE \"flash.ld\"\nMEMORY {\n  DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 240K\n}\n",
        )
        .unwrap();
        let top_ld = board_dir.join("link.ld");
        fs::write(
            &top_ld,
            "// commented INCLUDE nonexistent.ld\nINCLUDE sub/ram.ld;\nSECTIONS { .text : { *(.text*) } > PFLASH0 }\n",
        )
        .unwrap();

        let opts = LinkerScriptIncludeOptions {
            search_paths: vec![shared_dir.clone()],
            ..LinkerScriptIncludeOptions::default()
        };
        let regions = parse_linker_script_memory_from_file_with_options(&top_ld, &opts).unwrap();
        assert_eq!(regions.len(), 2);
        assert_eq!(regions[0].name, "PFLASH0");
        assert_eq!(regions[0].length, 2 * 1024 * 1024);
        assert_eq!(regions[1].name, "DSPR0");
        assert_eq!(regions[1].length, 240 * 1024);

        // Missing file error
        let missing_ld = board_dir.join("missing.ld");
        fs::write(&missing_ld, "INCLUDE does_not_exist.ld\n").unwrap();
        let err = parse_linker_script_memory_from_file(&missing_ld).unwrap_err();
        assert!(err.contains("not found"), "unexpected err: {err}");

        // Cycle detection (a -> b -> a)
        let cyc_a = board_dir.join("cyc_a.ld");
        let cyc_b = board_dir.join("cyc_b.ld");
        fs::write(&cyc_a, "INCLUDE cyc_b.ld\n").unwrap();
        fs::write(&cyc_b, "INCLUDE cyc_a.ld\n").unwrap();
        let err = parse_linker_script_memory_from_file(&cyc_a).unwrap_err();
        assert!(err.contains("cyclic INCLUDE"), "unexpected err: {err}");

        // Depth limit
        let d1 = board_dir.join("d1.ld");
        let d2 = board_dir.join("d2.ld");
        let d3 = board_dir.join("d3.ld");
        fs::write(&d1, "INCLUDE d2.ld\n").unwrap();
        fs::write(&d2, "INCLUDE d3.ld\n").unwrap();
        fs::write(&d3, "MEMORY { R (rwx) : ORIGIN = 0, LENGTH = 1K }\n").unwrap();
        let err = parse_linker_script_memory_from_file_with_options(
            &d1,
            &LinkerScriptIncludeOptions {
                search_paths: Vec::new(),
                max_depth: 2,
                max_files: 16,
            },
        )
        .unwrap_err();
        assert!(
            err.contains("maximum INCLUDE depth"),
            "unexpected err: {err}"
        );

        // Path traversal escape outside root rejected
        let escape_ld = board_dir.join("escape.ld");
        fs::write(&escape_ld, "INCLUDE ../shared/flash.ld\n").unwrap();
        let err = parse_linker_script_memory_from_file(&escape_ld).unwrap_err();
        assert!(
            err.contains("escapes allowed search root"),
            "unexpected err: {err}"
        );

        // Absolute path rejected
        let abs_ld = board_dir.join("abs.ld");
        fs::write(
            &abs_ld,
            format!("INCLUDE \"{}\"\n", shared_dir.join("flash.ld").display()),
        )
        .unwrap();
        let err = parse_linker_script_memory_from_file(&abs_ld).unwrap_err();
        assert!(err.contains("relative path"), "unexpected err: {err}");

        // Symlink rejected (Unix)
        #[cfg(unix)]
        {
            let sym_path = board_dir.join("sym_flash.ld");
            std::os::unix::fs::symlink(shared_dir.join("flash.ld"), &sym_path).unwrap();
            let sym_ld = board_dir.join("uses_sym.ld");
            fs::write(&sym_ld, "INCLUDE sym_flash.ld\n").unwrap();
            let err = parse_linker_script_memory_from_file(&sym_ld).unwrap_err();
            assert!(err.contains("symbolic link"), "unexpected err: {err}");
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
