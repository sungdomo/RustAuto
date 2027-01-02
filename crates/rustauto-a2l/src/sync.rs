//! ASAP2 synchronization, DWARF type verification, and deterministic span rewriting.

use crate::parser::{A2lBlock, A2lBlockKind, ParsedA2l, RecordLayoutInfo, Span, parse_a2l};
use rustauto_elf::{
    DWARF_TOMBSTONE_ADDR, DwarfDebugInfo, DwarfResolveError, OffsetResolveOutcome, ResolvedSymbol,
    ResolvedType, ScalarEncoding, parse_elf32, parse_elf32_sections, parse_elf32_symbols,
};
use rustauto_targets::json::JsonValue;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Maximum `/include` nesting depth to prevent stack/recursion exhaustion.
const MAX_INCLUDE_DEPTH: usize = 32;
/// Maximum number of unique `.a2l` files loaded in a single `/include` graph.
const MAX_INCLUDE_FILES: usize = 512;

/// Standard ASAP2 scalar data types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum A2lDataType {
    Ubyte,
    Sbyte,
    Uword,
    Sword,
    Ulong,
    Slong,
    AUint64,
    AInt64,
    Float32Ieee,
    Float64Ieee,
}

impl A2lDataType {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "UBYTE" => Some(Self::Ubyte),
            "SBYTE" => Some(Self::Sbyte),
            "UWORD" => Some(Self::Uword),
            "SWORD" => Some(Self::Sword),
            "ULONG" => Some(Self::Ulong),
            "SLONG" => Some(Self::Slong),
            "A_UINT64" => Some(Self::AUint64),
            "A_INT64" => Some(Self::AInt64),
            "FLOAT32_IEEE" => Some(Self::Float32Ieee),
            "FLOAT64_IEEE" => Some(Self::Float64Ieee),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ubyte => "UBYTE",
            Self::Sbyte => "SBYTE",
            Self::Uword => "UWORD",
            Self::Sword => "SWORD",
            Self::Ulong => "ULONG",
            Self::Slong => "SLONG",
            Self::AUint64 => "A_UINT64",
            Self::AInt64 => "A_INT64",
            Self::Float32Ieee => "FLOAT32_IEEE",
            Self::Float64Ieee => "FLOAT64_IEEE",
        }
    }

    /// Map a resolved DWARF scalar or pointer type to its corresponding ASAP2 `DATATYPE`.
    #[must_use]
    pub fn from_dwarf_type(ty: &ResolvedType) -> Option<Self> {
        match ty {
            ResolvedType::Scalar {
                byte_size,
                encoding,
                ..
            } => match (encoding, byte_size) {
                (ScalarEncoding::Boolean | ScalarEncoding::Unsigned, 1) => Some(Self::Ubyte),
                (ScalarEncoding::Signed, 1) => Some(Self::Sbyte),
                (ScalarEncoding::Unsigned, 2) => Some(Self::Uword),
                (ScalarEncoding::Signed, 2) => Some(Self::Sword),
                (ScalarEncoding::Unsigned | ScalarEncoding::Address, 4) => Some(Self::Ulong),
                (ScalarEncoding::Signed, 4) => Some(Self::Slong),
                (ScalarEncoding::Unsigned, 8) => Some(Self::AUint64),
                (ScalarEncoding::Signed, 8) => Some(Self::AInt64),
                (ScalarEncoding::Float, 4) => Some(Self::Float32Ieee),
                (ScalarEncoding::Float, 8) => Some(Self::Float64Ieee),
                _ => None,
            },
            ResolvedType::Pointer { byte_size: 4 } => Some(Self::Ulong),
            ResolvedType::Pointer { byte_size: 8 } => Some(Self::AUint64),
            ResolvedType::Array { element, .. } => Self::from_dwarf_type(element),
            _ => None,
        }
    }
}

/// Source used to resolve a calibration symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolOrigin {
    Dwarf,
    Symtab,
}

impl SymbolOrigin {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dwarf => "dwarf",
            Self::Symtab => "symtab",
        }
    }
}

/// Severity of a diagnostic emitted during A2L synchronization or checking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Warning,
    Error,
}

impl DiagnosticSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// Machine-readable classification of an A2L diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticKind {
    MissingSymbol,
    DeadStrippedTombstone,
    AddressDrift,
    TypeMismatch,
    MatrixDimMismatch,
    BitMaskMismatch,
    InvalidExpression,
    AmbiguousOffset,
    DuplicateRecordLayout,
    SymbolConflict,
}

impl DiagnosticKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingSymbol => "missing_symbol",
            Self::DeadStrippedTombstone => "dead_stripped_tombstone",
            Self::AddressDrift => "address_drift",
            Self::TypeMismatch => "type_mismatch",
            Self::MatrixDimMismatch => "matrix_dim_mismatch",
            Self::BitMaskMismatch => "bit_mask_mismatch",
            Self::InvalidExpression => "invalid_expression",
            Self::AmbiguousOffset => "ambiguous_offset",
            Self::DuplicateRecordLayout => "duplicate_record_layout",
            Self::SymbolConflict => "symbol_conflict",
        }
    }
}

/// Actionable diagnostic tied to a specific A2L block, file, and line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lDiagnostic {
    pub severity: DiagnosticSeverity,
    pub kind: DiagnosticKind,
    pub block_kind: A2lBlockKind,
    pub block_name: String,
    pub symbol: String,
    pub file: Option<PathBuf>,
    pub line: usize,
    pub message: String,
}

/// Configuration controlling A2L synchronization and verification behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct A2lSyncOptions {
    /// If true, validate addresses/types without rewriting; any drift or mismatch is an error.
    pub check_only: bool,
    /// If true, missing or unresolved symbols are treated as errors (always true when `check_only`).
    pub strict: bool,
    /// If true, validate `DATATYPE`, `MATRIX_DIM`, and `BIT_MASK` against DWARF metadata.
    pub validate_types: bool,
    /// If true (and not `check_only`), update mismatched `DATATYPE`, `MATRIX_DIM`, and `BIT_MASK` in place.
    pub sync_types: bool,
}

impl Default for A2lSyncOptions {
    fn default() -> Self {
        Self {
            check_only: false,
            strict: false,
            validate_types: true,
            sync_types: false,
        }
    }
}

/// Deterministic summary report for an A2L synchronization or verification run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lSyncReport {
    pub total_blocks: usize,
    pub resolved_blocks: usize,
    pub resolved_via_dwarf: usize,
    pub resolved_via_symtab: usize,
    pub updated_addresses: usize,
    pub updated_types: usize,
    pub missing_symbols: usize,
    pub dead_stripped_symbols: usize,
    pub type_mismatches: usize,
    pub address_drifts: usize,
    pub diagnostics: Vec<A2lDiagnostic>,
}

impl A2lSyncReport {
    /// Returns `true` if any diagnostic has `DiagnosticSeverity::Error`.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error)
    }

    /// Convert this report into a deterministic [`JsonValue`] object (no timestamps).
    #[must_use]
    pub fn to_json_value(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert(
            "total_blocks".to_string(),
            JsonValue::Number(self.total_blocks as i64),
        );
        root.insert(
            "resolved_blocks".to_string(),
            JsonValue::Number(self.resolved_blocks as i64),
        );
        root.insert(
            "resolved_via_dwarf".to_string(),
            JsonValue::Number(self.resolved_via_dwarf as i64),
        );
        root.insert(
            "resolved_via_symtab".to_string(),
            JsonValue::Number(self.resolved_via_symtab as i64),
        );
        root.insert(
            "updated_addresses".to_string(),
            JsonValue::Number(self.updated_addresses as i64),
        );
        root.insert(
            "updated_types".to_string(),
            JsonValue::Number(self.updated_types as i64),
        );
        root.insert(
            "missing_symbols".to_string(),
            JsonValue::Number(self.missing_symbols as i64),
        );
        root.insert(
            "dead_stripped_symbols".to_string(),
            JsonValue::Number(self.dead_stripped_symbols as i64),
        );
        root.insert(
            "type_mismatches".to_string(),
            JsonValue::Number(self.type_mismatches as i64),
        );
        root.insert(
            "address_drifts".to_string(),
            JsonValue::Number(self.address_drifts as i64),
        );
        root.insert("ok".to_string(), JsonValue::Bool(!self.has_errors()));

        let diags = self
            .diagnostics
            .iter()
            .map(|d| {
                let mut m = BTreeMap::new();
                m.insert(
                    "severity".to_string(),
                    JsonValue::String(d.severity.as_str().to_string()),
                );
                m.insert(
                    "kind".to_string(),
                    JsonValue::String(d.kind.as_str().to_string()),
                );
                m.insert(
                    "block_kind".to_string(),
                    JsonValue::String(d.block_kind.as_str().to_string()),
                );
                m.insert(
                    "block_name".to_string(),
                    JsonValue::String(d.block_name.clone()),
                );
                m.insert("symbol".to_string(), JsonValue::String(d.symbol.clone()));
                if let Some(ref file) = d.file {
                    m.insert(
                        "file".to_string(),
                        JsonValue::String(file.display().to_string()),
                    );
                }
                m.insert("line".to_string(), JsonValue::Number(d.line as i64));
                m.insert("message".to_string(), JsonValue::String(d.message.clone()));
                JsonValue::Object(m)
            })
            .collect();
        root.insert("diagnostics".to_string(), JsonValue::Array(diags));
        JsonValue::Object(root)
    }
}

/// Output produced by [`sync_a2l_str`] and [`sync_a2l_multi_elf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lSyncOutput {
    pub content: String,
    pub report: A2lSyncReport,
}

/// Per-file synchronized content produced by [`sync_a2l_file_multi_elf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lFileSyncOutput {
    pub path: PathBuf,
    pub content: String,
    pub modified: bool,
}

/// Multi-file include-graph output produced by [`sync_a2l_file_multi_elf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lGraphSyncOutput {
    pub files: Vec<A2lFileSyncOutput>,
    pub report: A2lSyncReport,
}

#[derive(Debug, Clone)]
struct SpanEdit {
    span: Span,
    replacement: String,
}

struct LoadedA2lFile {
    path: PathBuf,
    source: String,
    parsed: ParsedA2l,
}

struct LoadedElf {
    dwarf: DwarfDebugInfo,
    symtab: BTreeMap<String, u32>,
}

impl LoadedElf {
    fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let (hdr, _) = parse_elf32(bytes)?;
        let sections = parse_elf32_sections(bytes, &hdr)?;
        let dwarf = DwarfDebugInfo::parse_from_sections(bytes, &hdr, &sections)?;
        let syms = parse_elf32_symbols(bytes, &sections)?;
        let mut symtab = BTreeMap::new();
        for sym in syms {
            if !sym.name.is_empty() && sym.st_shndx != 0 {
                symtab.entry(sym.name).or_insert(sym.st_value);
            }
        }
        Ok(Self { dwarf, symtab })
    }
}

/// Synchronize or verify an `.a2l` document against a single ELF32 binary.
pub fn sync_a2l_str(
    elf_bytes: &[u8],
    a2l_source: &str,
    options: &A2lSyncOptions,
) -> Result<A2lSyncOutput, String> {
    sync_a2l_multi_elf(&[elf_bytes], a2l_source, options)
}

/// Synchronize or verify an `.a2l` document against one or more ELF32 binaries (searched in order).
pub fn sync_a2l_multi_elf(
    elf_inputs: &[&[u8]],
    a2l_source: &str,
    options: &A2lSyncOptions,
) -> Result<A2lSyncOutput, String> {
    if elf_inputs.is_empty() {
        return Err("at least one ELF32 input is required for A2L synchronization".to_string());
    }
    let mut elves = Vec::with_capacity(elf_inputs.len());
    for bytes in elf_inputs {
        elves.push(LoadedElf::from_bytes(bytes)?);
    }

    let parsed = parse_a2l(a2l_source)?;
    if let Some(first_inc) = parsed.includes.first() {
        return Err(format!(
            "line {}: /include '{}' is not supported by in-memory A2L sync; use sync_a2l_file_multi_elf",
            first_inc.line, first_inc.path
        ));
    }
    let mut report = empty_report();
    for dup in &parsed.duplicate_record_layouts {
        if let Some(existing) = parsed.record_layouts.get(&dup.name)
            && existing.body_tokens != dup.body_tokens
        {
            report.diagnostics.push(A2lDiagnostic {
                severity: DiagnosticSeverity::Warning,
                kind: DiagnosticKind::DuplicateRecordLayout,
                block_kind: A2lBlockKind::RecordLayout,
                block_name: dup.name.clone(),
                symbol: dup.name.clone(),
                file: None,
                line: dup.line,
                message: format!(
                    "conflicting duplicate RECORD_LAYOUT '{}' (previous definition at line {}); keeping first definition",
                    dup.name, existing.line
                ),
            });
        }
    }
    let (content, _modified) = sync_single_file(
        &elves,
        &parsed,
        a2l_source,
        None,
        &parsed.record_layouts,
        options,
        &mut report,
    )?;
    Ok(A2lSyncOutput { content, report })
}

/// Synchronize or verify a root `.a2l` file and its recursive `/include` graph against one or more
/// ELF32 binaries (searched in order).
///
/// Included files are resolved relative to their parent file in deterministic DFS order, must
/// remain within the root `.a2l` directory without traversing symbolic links, are bounded in depth
/// and total file count, reject cycles and missing targets with explicit file and line
/// diagnostics, and share `RECORD_LAYOUT` definitions across the entire include graph.
pub fn sync_a2l_file_multi_elf(
    elf_inputs: &[&[u8]],
    root_a2l_path: &Path,
    options: &A2lSyncOptions,
) -> Result<A2lGraphSyncOutput, String> {
    if elf_inputs.is_empty() {
        return Err("at least one ELF32 input is required for A2L synchronization".to_string());
    }
    let mut elves = Vec::with_capacity(elf_inputs.len());
    for bytes in elf_inputs {
        elves.push(LoadedElf::from_bytes(bytes)?);
    }

    let loaded_files = load_include_graph(root_a2l_path)?;

    let mut report = empty_report();
    let mut shared_layouts: BTreeMap<String, RecordLayoutInfo> = BTreeMap::new();
    let mut layout_origins: BTreeMap<String, (PathBuf, usize)> = BTreeMap::new();
    for file in &loaded_files {
        for layout in file
            .parsed
            .record_layouts
            .values()
            .chain(file.parsed.duplicate_record_layouts.iter())
        {
            if let Some(existing) = shared_layouts.get(&layout.name) {
                if existing.body_tokens != layout.body_tokens {
                    let origin_desc = layout_origins.get(&layout.name).map_or_else(
                        || format!("line {}", existing.line),
                        |(p, l)| format!("{}:{l}", p.display()),
                    );
                    report.diagnostics.push(A2lDiagnostic {
                        severity: DiagnosticSeverity::Warning,
                        kind: DiagnosticKind::DuplicateRecordLayout,
                        block_kind: A2lBlockKind::RecordLayout,
                        block_name: layout.name.clone(),
                        symbol: layout.name.clone(),
                        file: Some(file.path.clone()),
                        line: layout.line,
                        message: format!(
                            "conflicting duplicate RECORD_LAYOUT '{}' (previous definition at {origin_desc}); keeping first definition",
                            layout.name
                        ),
                    });
                }
            } else {
                shared_layouts.insert(layout.name.clone(), layout.clone());
                layout_origins.insert(layout.name.clone(), (file.path.clone(), layout.line));
            }
        }
    }

    let mut files = Vec::with_capacity(loaded_files.len());
    for loaded in loaded_files {
        let (content, modified) = sync_single_file(
            &elves,
            &loaded.parsed,
            &loaded.source,
            Some(&loaded.path),
            &shared_layouts,
            options,
            &mut report,
        )?;
        files.push(A2lFileSyncOutput {
            path: loaded.path,
            content,
            modified,
        });
    }

    Ok(A2lGraphSyncOutput { files, report })
}

fn empty_report() -> A2lSyncReport {
    A2lSyncReport {
        total_blocks: 0,
        resolved_blocks: 0,
        resolved_via_dwarf: 0,
        resolved_via_symtab: 0,
        updated_addresses: 0,
        updated_types: 0,
        missing_symbols: 0,
        dead_stripped_symbols: 0,
        type_mismatches: 0,
        address_drifts: 0,
        diagnostics: Vec::new(),
    }
}

fn load_include_graph(root_path: &Path) -> Result<Vec<LoadedA2lFile>, String> {
    let root_canonical = fs::canonicalize(root_path)
        .map_err(|e| format!("failed to read A2L {}: {e}", root_path.display()))?;
    let root_dir_canonical = root_canonical
        .parent()
        .ok_or_else(|| {
            format!(
                "failed to determine parent directory for A2L {}",
                root_path.display()
            )
        })?
        .to_path_buf();
    let mut active_stack = Vec::new();
    let mut visited = BTreeSet::new();
    let mut loaded = Vec::new();
    load_include_recursive(
        root_path,
        root_canonical,
        &root_dir_canonical,
        &mut active_stack,
        &mut visited,
        &mut loaded,
    )?;
    Ok(loaded)
}

fn resolve_safe_include_path(
    display_path: &Path,
    parent_canonical: &Path,
    root_dir_canonical: &Path,
    inc_path: &str,
    inc_line: usize,
) -> Result<PathBuf, String> {
    let raw = Path::new(inc_path);
    if raw.is_absolute() {
        return Err(format!(
            "{}:{inc_line}: /include '{inc_path}' must be a relative path within the root A2L directory",
            display_path.display()
        ));
    }

    let mut cur = parent_canonical.to_path_buf();
    for comp in raw.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                return Err(format!(
                    "{}:{inc_line}: /include '{inc_path}' must be a relative path within the root A2L directory",
                    display_path.display()
                ));
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !cur.pop() || !cur.starts_with(root_dir_canonical) {
                    return Err(format!(
                        "{}:{inc_line}: /include '{inc_path}' escapes the root A2L directory '{}'",
                        display_path.display(),
                        root_dir_canonical.display()
                    ));
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                let meta = fs::symlink_metadata(&cur).map_err(|e| {
                    format!(
                        "{}:{inc_line}: failed to resolve /include '{inc_path}': {e}",
                        display_path.display()
                    )
                })?;
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "{}:{inc_line}: /include '{inc_path}' must not traverse or target a symbolic link",
                        display_path.display()
                    ));
                }
            }
        }
    }

    let target_canonical = fs::canonicalize(&cur).map_err(|e| {
        format!(
            "{}:{inc_line}: failed to resolve /include '{inc_path}': {e}",
            display_path.display()
        )
    })?;
    if !target_canonical.starts_with(root_dir_canonical) {
        return Err(format!(
            "{}:{inc_line}: /include '{inc_path}' escapes the root A2L directory '{}'",
            display_path.display(),
            root_dir_canonical.display()
        ));
    }
    Ok(target_canonical)
}

fn load_include_recursive(
    display_path: &Path,
    canonical_path: PathBuf,
    root_dir_canonical: &Path,
    active_stack: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
    loaded: &mut Vec<LoadedA2lFile>,
) -> Result<(), String> {
    let source = fs::read_to_string(&canonical_path)
        .map_err(|e| format!("failed to read A2L {}: {e}", display_path.display()))?;
    let parsed = parse_a2l(&source).map_err(|e| format!("{}: {e}", display_path.display()))?;
    let includes = parsed.includes.clone();

    let parent_canonical = canonical_path
        .parent()
        .unwrap_or(root_dir_canonical)
        .to_path_buf();

    visited.insert(canonical_path.clone());
    active_stack.push(canonical_path);
    loaded.push(LoadedA2lFile {
        path: display_path.to_path_buf(),
        source,
        parsed,
    });

    for inc in includes {
        let target_canonical = resolve_safe_include_path(
            display_path,
            &parent_canonical,
            root_dir_canonical,
            &inc.path,
            inc.line,
        )?;
        if active_stack.contains(&target_canonical) {
            return Err(format!(
                "{}:{}: cyclic /include detected for '{}'",
                display_path.display(),
                inc.line,
                inc.path
            ));
        }
        if visited.contains(&target_canonical) {
            continue;
        }
        if active_stack.len() >= MAX_INCLUDE_DEPTH {
            return Err(format!(
                "{}:{}: maximum /include depth ({MAX_INCLUDE_DEPTH}) exceeded for '{}'",
                display_path.display(),
                inc.line,
                inc.path
            ));
        }
        if loaded.len() >= MAX_INCLUDE_FILES {
            return Err(format!(
                "{}:{}: maximum /include file count ({MAX_INCLUDE_FILES}) exceeded for '{}'",
                display_path.display(),
                inc.line,
                inc.path
            ));
        }
        load_include_recursive(
            &target_canonical,
            target_canonical.clone(),
            root_dir_canonical,
            active_stack,
            visited,
            loaded,
        )?;
    }

    active_stack.pop();
    Ok(())
}

enum LookupOutcome {
    Resolved {
        final_addr: u32,
        symbol: ResolvedSymbol,
        origin: SymbolOrigin,
    },
    AmbiguousOffset {
        final_addr: u32,
        reason: String,
    },
    AddressOverflow {
        base_addr: u32,
    },
    Tombstone(String),
    NotFound(String),
    InvalidExpr(String),
}

fn lookup_in_single_elf(
    elf: &LoadedElf,
    expr: &str,
    sym_offset: i64,
    is_flat: bool,
) -> Option<(u32, Option<ResolvedSymbol>, SymbolOrigin)> {
    if elf.dwarf.has_debug_info() {
        if sym_offset == 0 {
            if let Ok(sym) = elf.dwarf.resolve_symbol(expr) {
                return Some((sym.address, Some(sym), SymbolOrigin::Dwarf));
            }
        } else if let Ok((final_addr, outcome)) =
            elf.dwarf.resolve_symbol_at_offset(expr, sym_offset)
        {
            let sym = match outcome {
                OffsetResolveOutcome::Resolved {
                    resolved_type,
                    bitfield,
                } => Some(ResolvedSymbol {
                    address: final_addr,
                    resolved_type,
                    bitfield,
                }),
                OffsetResolveOutcome::Ambiguous(_) => None,
            };
            return Some((final_addr, sym, SymbolOrigin::Dwarf));
        }
    }
    if is_flat
        && let Some(&addr) = elf.symtab.get(expr)
        && let Some(final_addr) = i64::from(addr)
            .checked_add(sym_offset)
            .and_then(|v| u32::try_from(v).ok())
    {
        return Some((final_addr, None, SymbolOrigin::Symtab));
    }
    None
}

fn find_multi_elf_conflict(
    elves: &[LoadedElf],
    first_idx: usize,
    expr: &str,
    sym_offset: i64,
    first_addr: u32,
    first_sym: Option<&ResolvedSymbol>,
) -> Option<String> {
    if elves.len() <= 1 {
        return None;
    }
    let is_flat = !expr.contains('.') && !expr.contains('[');
    for (idx, elf) in elves.iter().enumerate() {
        if idx == first_idx {
            continue;
        }
        let Some((other_addr, other_sym, _origin)) =
            lookup_in_single_elf(elf, expr, sym_offset, is_flat)
        else {
            continue;
        };
        let addr_differs = other_addr != first_addr;
        let type_differs = match (first_sym, other_sym.as_ref()) {
            (Some(a), Some(b)) => a.resolved_type != b.resolved_type || a.bitfield != b.bitfield,
            _ => false,
        };
        if addr_differs || type_differs {
            return Some(format!(
                "symbol '{expr}' has conflicting definitions across ELF inputs (ELF #{} at 0x{first_addr:08X} vs ELF #{} at 0x{other_addr:08X}); using first match",
                first_idx + 1,
                idx + 1
            ));
        }
    }
    None
}

fn resolve_across_elves(
    elves: &[LoadedElf],
    expr: &str,
    sym_offset: i64,
) -> (LookupOutcome, Option<String>) {
    let mut saw_tombstone = false;
    let mut first_invalid: Option<String> = None;

    // 1. Try DWARF across all ELF inputs first (preserves type info & supports struct/array paths).
    for (idx, elf) in elves.iter().enumerate() {
        if !elf.dwarf.has_debug_info() {
            continue;
        }
        if sym_offset == 0 {
            match elf.dwarf.resolve_symbol(expr) {
                Ok(sym) => {
                    let conflict = find_multi_elf_conflict(
                        elves,
                        idx,
                        expr,
                        sym_offset,
                        sym.address,
                        Some(&sym),
                    );
                    return (
                        LookupOutcome::Resolved {
                            final_addr: sym.address,
                            symbol: sym,
                            origin: SymbolOrigin::Dwarf,
                        },
                        conflict,
                    );
                }
                Err(DwarfResolveError::Tombstone { .. }) => {
                    saw_tombstone = true;
                }
                Err(DwarfResolveError::NotFound(_)) => {}
                Err(err) => {
                    if first_invalid.is_none() {
                        first_invalid = Some(err.to_string());
                    }
                }
            }
        } else {
            match elf.dwarf.resolve_symbol_at_offset(expr, sym_offset) {
                Ok((
                    final_addr,
                    OffsetResolveOutcome::Resolved {
                        resolved_type,
                        bitfield,
                    },
                )) => {
                    let sym = ResolvedSymbol {
                        address: final_addr,
                        resolved_type,
                        bitfield,
                    };
                    let conflict = find_multi_elf_conflict(
                        elves,
                        idx,
                        expr,
                        sym_offset,
                        final_addr,
                        Some(&sym),
                    );
                    return (
                        LookupOutcome::Resolved {
                            final_addr,
                            symbol: sym,
                            origin: SymbolOrigin::Dwarf,
                        },
                        conflict,
                    );
                }
                Ok((final_addr, OffsetResolveOutcome::Ambiguous(reason))) => {
                    let conflict =
                        find_multi_elf_conflict(elves, idx, expr, sym_offset, final_addr, None);
                    return (
                        LookupOutcome::AmbiguousOffset { final_addr, reason },
                        conflict,
                    );
                }
                Err(DwarfResolveError::Tombstone { .. }) => {
                    saw_tombstone = true;
                }
                Err(DwarfResolveError::NotFound(_)) => {}
                Err(DwarfResolveError::AddressOverflow { .. }) => {
                    // Preserve explicit 32-bit overflow diagnostic
                    if let Ok(base_sym) = elf.dwarf.resolve_symbol(expr) {
                        return (
                            LookupOutcome::AddressOverflow {
                                base_addr: base_sym.address,
                            },
                            None,
                        );
                    }
                    if first_invalid.is_none() {
                        first_invalid = Some(format!(
                            "SYMBOL_LINK offset {sym_offset} on '{expr}' overflows 32-bit ECU address"
                        ));
                    }
                }
                Err(err) => {
                    if first_invalid.is_none() {
                        first_invalid = Some(err.to_string());
                    }
                }
            }
        }
    }

    // 2. Fall back to `.symtab` for flat symbol names (no `.` or `[` path traversal).
    let is_flat = !expr.contains('.') && !expr.contains('[');
    if is_flat {
        for (idx, elf) in elves.iter().enumerate() {
            if let Some(&addr) = elf.symtab.get(expr) {
                let Some(final_addr) = i64::from(addr)
                    .checked_add(sym_offset)
                    .and_then(|v| u32::try_from(v).ok())
                else {
                    return (LookupOutcome::AddressOverflow { base_addr: addr }, None);
                };
                let conflict =
                    find_multi_elf_conflict(elves, idx, expr, sym_offset, final_addr, None);
                return (
                    LookupOutcome::Resolved {
                        final_addr,
                        symbol: ResolvedSymbol {
                            address: final_addr,
                            resolved_type: ResolvedType::Unknown,
                            bitfield: None,
                        },
                        origin: SymbolOrigin::Symtab,
                    },
                    conflict,
                );
            }
        }
    }

    if saw_tombstone {
        return (
            LookupOutcome::Tombstone(format!(
                "symbol '{expr}' was dead-stripped (DWARF tombstone 0x{DWARF_TOMBSTONE_ADDR:08x})"
            )),
            None,
        );
    }
    if let Some(msg) = first_invalid {
        return (LookupOutcome::InvalidExpr(msg), None);
    }
    if !is_flat {
        return (
            LookupOutcome::NotFound(format!(
                "symbol path '{expr}' could not be resolved (DWARF debug info required for member/array paths)"
            )),
            None,
        );
    }
    (
        LookupOutcome::NotFound(format!(
            "symbol '{expr}' not found in DWARF debug info or ELF .symtab"
        )),
        None,
    )
}

fn sync_single_file(
    elves: &[LoadedElf],
    parsed: &ParsedA2l,
    source: &str,
    file: Option<&Path>,
    record_layouts: &BTreeMap<String, RecordLayoutInfo>,
    options: &A2lSyncOptions,
    report: &mut A2lSyncReport,
) -> Result<(String, bool), String> {
    let mut edits: Vec<SpanEdit> = Vec::new();
    report.total_blocks += parsed.blocks.len();

    let strict = options.strict || options.check_only;
    let file_owned = file.map(Path::to_path_buf);

    for block in &parsed.blocks {
        let (sym_expr, sym_offset) = match &block.symbol_link {
            Some(link) => (link.symbol.as_str(), link.offset),
            None => (block.name.as_str(), 0i64),
        };

        let (outcome, conflict_warning) = resolve_across_elves(elves, sym_expr, sym_offset);
        let (final_addr, resolved_opt, origin, ambiguous_reason) = match outcome {
            LookupOutcome::Resolved {
                final_addr,
                symbol,
                origin,
            } => (final_addr, Some(symbol), origin, None),
            LookupOutcome::AmbiguousOffset { final_addr, reason } => {
                (final_addr, None, SymbolOrigin::Dwarf, Some(reason))
            }
            LookupOutcome::AddressOverflow { base_addr } => {
                report.diagnostics.push(A2lDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        kind: DiagnosticKind::InvalidExpression,
                        block_kind: block.kind,
                        block_name: block.name.clone(),
                        symbol: sym_expr.to_string(),
                        file: file_owned.clone(),
                        line: block.line,
                        message: format!(
                            "SYMBOL_LINK offset {sym_offset} on base address 0x{base_addr:08X} overflows 32-bit ECU address"
                        ),
                    });
                continue;
            }
            LookupOutcome::Tombstone(msg) => {
                report.dead_stripped_symbols += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    kind: DiagnosticKind::DeadStrippedTombstone,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
                    file: file_owned.clone(),
                    line: block.line,
                    message: msg,
                });
                continue;
            }
            LookupOutcome::InvalidExpr(msg) => {
                report.missing_symbols += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: if strict {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    },
                    kind: DiagnosticKind::InvalidExpression,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
                    file: file_owned.clone(),
                    line: block.line,
                    message: msg,
                });
                continue;
            }
            LookupOutcome::NotFound(msg) => {
                report.missing_symbols += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: if strict {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    },
                    kind: DiagnosticKind::MissingSymbol,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
                    file: file_owned.clone(),
                    line: block.line,
                    message: msg,
                });
                continue;
            }
        };

        report.resolved_blocks += 1;
        match origin {
            SymbolOrigin::Dwarf => report.resolved_via_dwarf += 1,
            SymbolOrigin::Symtab => report.resolved_via_symtab += 1,
        }
        if let Some(conflict_msg) = conflict_warning {
            report.diagnostics.push(A2lDiagnostic {
                severity: DiagnosticSeverity::Warning,
                kind: DiagnosticKind::SymbolConflict,
                block_kind: block.kind,
                block_name: block.name.clone(),
                symbol: sym_expr.to_string(),
                file: file_owned.clone(),
                line: block.line,
                message: conflict_msg,
            });
        }

        // 1. Address check / update
        let formatted_addr = format!("0x{final_addr:08X}");
        match block.address {
            Some(addr_field) => {
                if addr_field.value != final_addr {
                    if options.check_only {
                        report.address_drifts += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            kind: DiagnosticKind::AddressDrift,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file_owned.clone(),
                            line: block.line,
                            message: format!(
                                "{} '{}' has ECU address 0x{:08X}, expected {formatted_addr} for '{sym_expr}'",
                                block.kind.as_str(),
                                block.name,
                                addr_field.value
                            ),
                        });
                    } else {
                        edits.push(SpanEdit {
                            span: addr_field.span,
                            replacement: formatted_addr,
                        });
                        report.updated_addresses += 1;
                    }
                }
            }
            None => {
                // MEASUREMENT without an ECU_ADDRESS line: flag drift in check mode, or insert before /end MEASUREMENT.
                if options.check_only {
                    report.address_drifts += 1;
                    report.diagnostics.push(A2lDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        kind: DiagnosticKind::AddressDrift,
                        block_kind: block.kind,
                        block_name: block.name.clone(),
                        symbol: sym_expr.to_string(),
                        file: file_owned.clone(),
                        line: block.line,
                        message: format!(
                            "{} '{}' is missing ECU_ADDRESS (expected {formatted_addr} for '{sym_expr}')",
                            block.kind.as_str(),
                            block.name
                        ),
                    });
                } else {
                    let indent = detect_block_indent(source, block.block_end_offset);
                    edits.push(SpanEdit {
                        span: Span::new(block.block_end_offset, block.block_end_offset),
                        replacement: format!("  ECU_ADDRESS {formatted_addr}\n{indent}"),
                    });
                    report.updated_addresses += 1;
                }
            }
        }

        // 2. Type, MATRIX_DIM, and BIT_MASK validation / synchronization (when DWARF metadata exists)
        if options.validate_types && origin == SymbolOrigin::Dwarf {
            if let Some(reason) = ambiguous_reason {
                report.diagnostics.push(A2lDiagnostic {
                    severity: DiagnosticSeverity::Warning,
                    kind: DiagnosticKind::AmbiguousOffset,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
                    file: file_owned.clone(),
                    line: block.line,
                    message: format!(
                        "{} '{}' uses SYMBOL_LINK '{sym_expr}' with offset {sym_offset} ({reason}); skipping DWARF type validation",
                        block.kind.as_str(),
                        block.name
                    ),
                });
            } else if let Some(ref resolved) = resolved_opt {
                let ctx = FileSyncContext {
                    source,
                    file: file_owned.as_ref(),
                    record_layouts,
                    options,
                };
                check_and_sync_type_metadata(&ctx, block, sym_expr, resolved, &mut edits, report);
            }
        }
    }

    if options.check_only || edits.is_empty() {
        Ok((source.to_string(), false))
    } else {
        let content = apply_span_edits(source, edits)?;
        Ok((content, true))
    }
}

struct FileSyncContext<'a> {
    source: &'a str,
    file: Option<&'a PathBuf>,
    record_layouts: &'a BTreeMap<String, RecordLayoutInfo>,
    options: &'a A2lSyncOptions,
}

fn check_and_sync_type_metadata(
    ctx: &FileSyncContext<'_>,
    block: &A2lBlock,
    sym_expr: &str,
    resolved: &ResolvedSymbol,
    edits: &mut Vec<SpanEdit>,
    report: &mut A2lSyncReport,
) {
    let source = ctx.source;
    let file = ctx.file;
    let record_layouts = ctx.record_layouts;
    let options = ctx.options;
    let dwarf_type = &resolved.resolved_type;
    let bitfield = resolved.bitfield;
    let sync_types = options.sync_types && !options.check_only;

    // 2a. DATATYPE check (MEASUREMENT positional datatype, or CHARACTERISTIC/AXIS_PTS RECORD_LAYOUT)
    if let Some(expected_dt) = A2lDataType::from_dwarf_type(dwarf_type) {
        if let Some(ref dt_field) = block.datatype {
            let declared = A2lDataType::parse(&dt_field.raw);
            if declared != Some(expected_dt) {
                if sync_types {
                    edits.push(SpanEdit {
                        span: dt_field.span,
                        replacement: expected_dt.as_str().to_string(),
                    });
                    report.updated_types += 1;
                } else {
                    report.type_mismatches += 1;
                    report.diagnostics.push(A2lDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        kind: DiagnosticKind::TypeMismatch,
                        block_kind: block.kind,
                        block_name: block.name.clone(),
                        symbol: sym_expr.to_string(),
                        file: file.cloned(),
                        line: block.line,
                        message: format!(
                            "{} '{}' declares DATATYPE {}, but DWARF type for '{sym_expr}' requires {}",
                            block.kind.as_str(),
                            block.name,
                            dt_field.raw,
                            expected_dt.as_str()
                        ),
                    });
                }
            }
        } else if let Some(ref layout_name) = block.deposit_layout
            && let Some(layout) = record_layouts.get(layout_name)
        {
            let layout_dt_raw = match block.kind {
                A2lBlockKind::Characteristic => layout.fnc_values_datatype.as_deref(),
                A2lBlockKind::AxisPts => layout.axis_pts_x_datatype.as_deref(),
                A2lBlockKind::Measurement | A2lBlockKind::RecordLayout => None,
            };
            if let Some(raw_dt) = layout_dt_raw
                && A2lDataType::parse(raw_dt) != Some(expected_dt)
            {
                if sync_types {
                    if let Some(compat_name) = find_compatible_record_layout(
                        record_layouts,
                        block.kind,
                        layout,
                        expected_dt,
                    ) && let Some(dep_span) = block.deposit_layout_span
                    {
                        edits.push(SpanEdit {
                            span: dep_span,
                            replacement: compat_name.to_string(),
                        });
                        report.updated_types += 1;
                    } else {
                        report.type_mismatches += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Warning,
                            kind: DiagnosticKind::TypeMismatch,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file.cloned(),
                            line: block.line,
                            message: format!(
                                "{} '{}' uses RECORD_LAYOUT '{}' with datatype {raw_dt}, but DWARF type for '{sym_expr}' requires {}; no compatible RECORD_LAYOUT exists in the graph (manual layout update required)",
                                block.kind.as_str(),
                                block.name,
                                layout_name,
                                expected_dt.as_str()
                            ),
                        });
                    }
                } else {
                    report.type_mismatches += 1;
                    report.diagnostics.push(A2lDiagnostic {
                        severity: DiagnosticSeverity::Error,
                        kind: DiagnosticKind::TypeMismatch,
                        block_kind: block.kind,
                        block_name: block.name.clone(),
                        symbol: sym_expr.to_string(),
                        file: file.cloned(),
                        line: block.line,
                        message: format!(
                            "{} '{}' uses RECORD_LAYOUT '{}' with datatype {raw_dt}, but DWARF type for '{sym_expr}' requires {}",
                            block.kind.as_str(),
                            block.name,
                            layout_name,
                            expected_dt.as_str()
                        ),
                    });
                }
            }
        }
    }

    // 2b. MATRIX_DIM / MaxAxisPoints check & sync
    // In ASAP2 1.71, AXIS_PTS encodes its 1D point count via the positional MaxAxisPoints
    // parameter rather than MATRIX_DIM; MEASUREMENT and CHARACTERISTIC use MATRIX_DIM.
    if block.kind == A2lBlockKind::AxisPts {
        match dwarf_type {
            ResolvedType::Array { dimensions, .. } if dimensions.len() == 1 => {
                let expected_pts = dimensions[0];
                if let Some(mp_field) = block.max_axis_points
                    && mp_field.value != expected_pts
                {
                    if sync_types {
                        edits.push(SpanEdit {
                            span: mp_field.span,
                            replacement: expected_pts.to_string(),
                        });
                        report.updated_types += 1;
                    } else {
                        report.type_mismatches += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            kind: DiagnosticKind::MatrixDimMismatch,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file.cloned(),
                            line: block.line,
                            message: format!(
                                "AXIS_PTS '{}' declares MaxAxisPoints {}, but DWARF 1D array '{sym_expr}' has {expected_pts} elements",
                                block.name, mp_field.value
                            ),
                        });
                    }
                }
                // If a legacy AXIS_PTS block also specifies MATRIX_DIM, still validate its values.
                if let Some(ref md_field) = block.matrix_dim
                    && md_field.dims != *dimensions
                {
                    let actual_str = md_field
                        .dims
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(" ");
                    let expected_str = expected_pts.to_string();
                    if sync_types {
                        edits.push(SpanEdit {
                            span: md_field.span,
                            replacement: expected_str,
                        });
                        report.updated_types += 1;
                    } else {
                        report.type_mismatches += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            kind: DiagnosticKind::MatrixDimMismatch,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file.cloned(),
                            line: block.line,
                            message: format!(
                                "AXIS_PTS '{}' declares MATRIX_DIM {actual_str}, but DWARF array dimensions for '{sym_expr}' are {expected_str}",
                                block.name
                            ),
                        });
                    }
                }
            }
            ResolvedType::Array { dimensions, .. } if dimensions.len() > 1 => {
                let expected_str = dimensions
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                report.type_mismatches += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    kind: DiagnosticKind::MatrixDimMismatch,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
                    file: file.cloned(),
                    line: block.line,
                    message: format!(
                        "AXIS_PTS '{}' references multi-dimensional DWARF array '{sym_expr}' ({expected_str}); AXIS_PTS requires a 1D array",
                        block.name
                    ),
                });
            }
            _ => {}
        }
    } else {
        match dwarf_type {
            ResolvedType::Array { dimensions, .. } if !dimensions.is_empty() => {
                let expected_str = dimensions
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ");
                match block.matrix_dim {
                    Some(ref md_field) => {
                        if md_field.dims != *dimensions {
                            let actual_str = md_field
                                .dims
                                .iter()
                                .map(u32::to_string)
                                .collect::<Vec<_>>()
                                .join(" ");
                            if sync_types {
                                edits.push(SpanEdit {
                                    span: md_field.span,
                                    replacement: expected_str,
                                });
                                report.updated_types += 1;
                            } else {
                                report.type_mismatches += 1;
                                report.diagnostics.push(A2lDiagnostic {
                                    severity: DiagnosticSeverity::Error,
                                    kind: DiagnosticKind::MatrixDimMismatch,
                                    block_kind: block.kind,
                                    block_name: block.name.clone(),
                                    symbol: sym_expr.to_string(),
                                    file: file.cloned(),
                                    line: block.line,
                                    message: format!(
                                        "{} '{}' declares MATRIX_DIM {actual_str}, but DWARF array dimensions for '{sym_expr}' are {expected_str}",
                                        block.kind.as_str(),
                                        block.name
                                    ),
                                });
                            }
                        }
                    }
                    None => {
                        if sync_types {
                            let indent = detect_block_indent(source, block.block_end_offset);
                            edits.push(SpanEdit {
                                span: Span::new(block.block_end_offset, block.block_end_offset),
                                replacement: format!("  MATRIX_DIM {expected_str}\n{indent}"),
                            });
                            report.updated_types += 1;
                        } else {
                            report.type_mismatches += 1;
                            report.diagnostics.push(A2lDiagnostic {
                                severity: DiagnosticSeverity::Error,
                                kind: DiagnosticKind::MatrixDimMismatch,
                                block_kind: block.kind,
                                block_name: block.name.clone(),
                                symbol: sym_expr.to_string(),
                                file: file.cloned(),
                                line: block.line,
                                message: format!(
                                    "{} '{}' is missing MATRIX_DIM {expected_str} for DWARF array '{sym_expr}'",
                                    block.kind.as_str(),
                                    block.name
                                ),
                            });
                        }
                    }
                }
            }
            ResolvedType::Array { .. } | ResolvedType::Unknown => {
                // Incomplete/flexible DWARF array (unknown bounds) or unknown type:
                // preserve any user-declared MATRIX_DIM.
            }
            _ => {
                if let Some(ref md_field) = block.matrix_dim {
                    let actual_str = md_field
                        .dims
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(" ");
                    if sync_types {
                        edits.push(SpanEdit {
                            span: directive_removal_span(source, md_field.directive_span),
                            replacement: String::new(),
                        });
                        report.updated_types += 1;
                    } else {
                        report.type_mismatches += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            kind: DiagnosticKind::MatrixDimMismatch,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file.cloned(),
                            line: block.line,
                            message: format!(
                                "{} '{}' declares extra MATRIX_DIM {actual_str}, but DWARF type for '{sym_expr}' is not an array",
                                block.kind.as_str(),
                                block.name
                            ),
                        });
                    }
                }
            }
        }
    }

    // 2c. BIT_MASK check / sync (full symmetry for bitfields vs non-bitfields)
    match bitfield {
        Some(bf) => {
            let expected_hex = format!("0x{:X}", bf.bit_mask);
            match block.bit_mask {
                Some(bm_field) => {
                    if bm_field.value != bf.bit_mask {
                        if sync_types {
                            edits.push(SpanEdit {
                                span: bm_field.span,
                                replacement: expected_hex,
                            });
                            report.updated_types += 1;
                        } else {
                            report.type_mismatches += 1;
                            report.diagnostics.push(A2lDiagnostic {
                                severity: DiagnosticSeverity::Error,
                                kind: DiagnosticKind::BitMaskMismatch,
                                block_kind: block.kind,
                                block_name: block.name.clone(),
                                symbol: sym_expr.to_string(),
                                file: file.cloned(),
                                line: block.line,
                                message: format!(
                                    "{} '{}' declares BIT_MASK 0x{:X}, but DWARF bitfield mask for '{sym_expr}' is {expected_hex}",
                                    block.kind.as_str(),
                                    block.name,
                                    bm_field.value
                                ),
                            });
                        }
                    }
                }
                None => {
                    if sync_types {
                        let indent = detect_block_indent(source, block.block_end_offset);
                        edits.push(SpanEdit {
                            span: Span::new(block.block_end_offset, block.block_end_offset),
                            replacement: format!("  BIT_MASK {expected_hex}\n{indent}"),
                        });
                        report.updated_types += 1;
                    } else {
                        report.type_mismatches += 1;
                        report.diagnostics.push(A2lDiagnostic {
                            severity: DiagnosticSeverity::Error,
                            kind: DiagnosticKind::BitMaskMismatch,
                            block_kind: block.kind,
                            block_name: block.name.clone(),
                            symbol: sym_expr.to_string(),
                            file: file.cloned(),
                            line: block.line,
                            message: format!(
                                "{} '{}' is missing BIT_MASK {expected_hex} for DWARF bitfield '{sym_expr}'",
                                block.kind.as_str(),
                                block.name
                            ),
                        });
                    }
                }
            }
        }
        None => {
            if let Some(bm_field) = block.bit_mask {
                match dwarf_type {
                    ResolvedType::Scalar {
                        byte_size,
                        encoding:
                            ScalarEncoding::Unsigned | ScalarEncoding::Signed | ScalarEncoding::Boolean,
                        ..
                    } => {
                        let max_mask = if *byte_size >= 8 {
                            u64::MAX
                        } else if *byte_size == 0 {
                            0
                        } else {
                            (1u64 << (*byte_size * 8)) - 1
                        };
                        if bm_field.value > max_mask {
                            report.type_mismatches += 1;
                            report.diagnostics.push(A2lDiagnostic {
                                severity: DiagnosticSeverity::Error,
                                kind: DiagnosticKind::BitMaskMismatch,
                                block_kind: block.kind,
                                block_name: block.name.clone(),
                                symbol: sym_expr.to_string(),
                                file: file.cloned(),
                                line: block.line,
                                message: format!(
                                    "{} '{}' declares BIT_MASK 0x{:X}, which exceeds {}-bit integer width for '{sym_expr}'",
                                    block.kind.as_str(),
                                    block.name,
                                    bm_field.value,
                                    byte_size * 8
                                ),
                            });
                        }
                        // Intentional ASAP2 BIT_MASK on a plain integer (e.g. flag/status register)
                        // within the integer's bit width is valid and must be preserved.
                    }
                    ResolvedType::Unknown => {}
                    _ => {
                        if sync_types {
                            edits.push(SpanEdit {
                                span: directive_removal_span(source, bm_field.directive_span),
                                replacement: String::new(),
                            });
                            report.updated_types += 1;
                        } else {
                            report.type_mismatches += 1;
                            report.diagnostics.push(A2lDiagnostic {
                                severity: DiagnosticSeverity::Error,
                                kind: DiagnosticKind::BitMaskMismatch,
                                block_kind: block.kind,
                                block_name: block.name.clone(),
                                symbol: sym_expr.to_string(),
                                file: file.cloned(),
                                line: block.line,
                                message: format!(
                                    "{} '{}' declares BIT_MASK 0x{:X}, which is invalid for non-integer DWARF type of '{sym_expr}'",
                                    block.kind.as_str(),
                                    block.name,
                                    bm_field.value
                                ),
                            });
                        }
                    }
                }
            }
        }
    }
}

fn find_compatible_record_layout<'a>(
    record_layouts: &'a BTreeMap<String, RecordLayoutInfo>,
    block_kind: A2lBlockKind,
    current: &RecordLayoutInfo,
    expected_dt: A2lDataType,
) -> Option<&'a str> {
    let target_idx = match block_kind {
        A2lBlockKind::Characteristic => current.fnc_values_dt_token_idx?,
        A2lBlockKind::AxisPts => current.axis_pts_x_dt_token_idx?,
        A2lBlockKind::Measurement | A2lBlockKind::RecordLayout => return None,
    };

    for (name, cand) in record_layouts {
        let (cand_dt, cand_idx) = match block_kind {
            A2lBlockKind::Characteristic => (
                cand.fnc_values_datatype
                    .as_deref()
                    .and_then(A2lDataType::parse),
                cand.fnc_values_dt_token_idx,
            ),
            A2lBlockKind::AxisPts => (
                cand.axis_pts_x_datatype
                    .as_deref()
                    .and_then(A2lDataType::parse),
                cand.axis_pts_x_dt_token_idx,
            ),
            A2lBlockKind::Measurement | A2lBlockKind::RecordLayout => (None, None),
        };
        if cand_dt != Some(expected_dt) || cand_idx != Some(target_idx) {
            continue;
        }
        if cand.body_tokens.len() != current.body_tokens.len() {
            continue;
        }
        let structurally_identical = current
            .body_tokens
            .iter()
            .zip(cand.body_tokens.iter())
            .enumerate()
            .all(|(idx, (a, b))| idx == target_idx || a == b);
        if structurally_identical {
            return Some(name.as_str());
        }
    }
    None
}

/// Compute a clean removal span for a directive while preserving surrounding comments and formatting.
fn directive_removal_span(source: &str, directive_span: Span) -> Span {
    let bytes = source.as_bytes();
    let line_start = source[..directive_span.start]
        .rfind('\n')
        .map_or(0, |pos| pos + 1);
    let line_end = source[directive_span.end..]
        .find('\n')
        .map_or(source.len(), |rel| directive_span.end + rel);

    let before = &source[line_start..directive_span.start];
    let after = &source[directive_span.end..line_end];

    let before_only_ws = before.bytes().all(|b| b == b' ' || b == b'\t');
    let after_only_ws = after.bytes().all(|b| b == b' ' || b == b'\t' || b == b'\r');

    if before_only_ws && after_only_ws {
        let remove_end = if line_end < source.len() && bytes[line_end] == b'\n' {
            line_end + 1
        } else {
            line_end
        };
        return Span::new(line_start, remove_end);
    }

    if before_only_ws {
        // Keep leading indentation and trailing inline comment/tokens on the line.
        let mut end = directive_span.end;
        while end < line_end && (bytes[end] == b' ' || bytes[end] == b'\t') {
            end += 1;
        }
        return Span::new(directive_span.start, end);
    }

    // Tokens precede the directive on the same line: strip preceding horizontal whitespace too.
    let mut start = directive_span.start;
    while start > line_start && (bytes[start - 1] == b' ' || bytes[start - 1] == b'\t') {
        start -= 1;
    }
    Span::new(start, directive_span.end)
}

fn detect_block_indent(source: &str, offset: usize) -> String {
    let prefix = &source[..offset.min(source.len())];
    let line_start = prefix.rfind('\n').map_or(0, |pos| pos + 1);
    let line_prefix = &prefix[line_start..];
    line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn apply_span_edits(source: &str, mut edits: Vec<SpanEdit>) -> Result<String, String> {
    edits.sort_by_key(|e| (e.span.start, e.span.end));
    let mut out = String::with_capacity(source.len() + 64);
    let mut cursor = 0usize;
    for edit in edits {
        if edit.span.start < cursor || edit.span.end > source.len() {
            return Err("internal error: overlapping or out-of-bounds A2L edit span".to_string());
        }
        out.push_str(&source[cursor..edit.span.start]);
        out.push_str(&edit.replacement);
        cursor = edit.span.end;
    }
    out.push_str(&source[cursor..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::test_support::{Elf32Builder, SectionSpec, SymbolSpec};
    use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC, SHF_ALLOC};

    fn push_uleb(buf: &mut Vec<u8>, mut val: u64) {
        loop {
            let mut b = (val & 0x7f) as u8;
            val >>= 7;
            if val != 0 {
                b |= 0x80;
            }
            buf.push(b);
            if val == 0 {
                break;
            }
        }
    }

    fn push_abbrev(
        buf: &mut Vec<u8>,
        code: u64,
        tag: u64,
        has_children: bool,
        attrs: &[(u64, u64)],
    ) {
        push_uleb(buf, code);
        push_uleb(buf, tag);
        buf.push(u8::from(has_children));
        for &(name, form) in attrs {
            push_uleb(buf, name);
            push_uleb(buf, form);
        }
        buf.push(0);
        buf.push(0);
    }

    fn push_str(strtab: &mut Vec<u8>, s: &str) -> u32 {
        let off = strtab.len() as u32;
        strtab.extend_from_slice(s.as_bytes());
        strtab.push(0);
        off
    }

    fn push_expr_addr(buf: &mut Vec<u8>, addr: u32) {
        buf.push(5);
        buf.push(0x03); // DW_OP_addr
        buf.extend_from_slice(&addr.to_le_bytes());
    }

    /// Build a TriCore or RH850 ELF32 fixture with DWARF v4 + `.symtab` symbols.
    fn build_calibration_elf(machine: u16) -> Vec<u8> {
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]); // CU
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        ); // base_type
        push_abbrev(&mut abbrev, 3, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]); // struct
        push_abbrev(
            &mut abbrev,
            4,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
        ); // member
        push_abbrev(
            &mut abbrev,
            5,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
        ); // bitfield member (DW_AT_data_bit_offset)
        push_abbrev(&mut abbrev, 6, 0x01, true, &[(0x49, 0x13)]); // array
        push_abbrev(&mut abbrev, 7, 0x21, false, &[(0x37, 0x0b)]); // subrange
        push_abbrev(
            &mut abbrev,
            8,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        ); // variable
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let cu_name = push_str(&mut strtab, "cal.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&cu_name.to_le_bytes());

        // uint16_t
        let u16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(0x07); // unsigned

        // float
        let f32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "float");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x04); // float

        // uint32_t
        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x07);

        // struct Ecu { uint16_t rpm; float gain; uint32_t fault:1 (bit 0), mode:3 (bit 1); }
        let ecu_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Ecu");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(12);

        let s = push_str(&mut strtab, "rpm");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0);

        let s = push_str(&mut strtab, "gain");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&f32_off.to_le_bytes());
        cu.push(4);

        let s = push_str(&mut strtab, "mode");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(3); // bit_size=3
        cu.push(65); // byte 8 (bit 64) + shift 1 => mask 0xE
        cu.push(0); // end struct

        // uint16_t[4]
        let arr4_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(4);
        cu.push(0);

        // Variables
        for (name, ty, addr) in [
            ("g_ecu", ecu_off, 0x7000_1000u32),
            ("g_axis_rpm", arr4_off, 0x8002_0000),
            ("g_dead_cal", u16_off, DWARF_TOMBSTONE_ADDR),
        ] {
            let s = push_str(&mut strtab, name);
            push_uleb(&mut cu, 8);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&ty.to_le_bytes());
            push_expr_addr(&mut cu, addr);
        }
        cu.push(0); // end CU

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, machine);
        let data_idx = builder.add_text_section(".data", 0x7000_1000, SHF_ALLOC, &[0u8; 32]);
        builder
            .add_symbol(SymbolSpec::typed(
                "g_asm_flat_sym",
                0x7000_2040,
                4,
                0x11,
                data_idx,
            ))
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        builder.build()
    }

    const SAMPLE_A2L: &str = r#"/* Header comment must be preserved verbatim */
ASAP2_VERSION 1 71
/begin PROJECT ECU_APP "Demo"
  /begin MODULE MAIN ""
    // XCP transport block must remain untouched
    /begin IF_DATA XCP
      /begin PROTOCOL_LAYER
        0x0100 1000 2000 0 0 0 0 0 8 8 BYTE_ORDER_MSB_LAST ADDRESS_GRANULARITY_BYTE
      /end PROTOCOL_LAYER
    /end IF_DATA

    /begin RECORD_LAYOUT RL_F32
      FNC_VALUES 1 FLOAT32_IEEE COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_AXIS_U16
      AXIS_PTS_X 1 UWORD INDEX_INCR DIRECT
    /end RECORD_LAYOUT

    /begin COMPU_METHOD CM_IDENT "Identity" IDENTICAL "%6.3" "rpm"
    /end COMPU_METHOD

    /begin MEASUREMENT EngineRpm "Engine speed"
      UWORD CM_IDENT 1 0 0 10000
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_ecu.rpm" 0
      /* inline comment */
      /begin IF_DATA XCP
        /begin DAQ_EVENT FIXED_EVENT_LIST EVENT 0x00 /end DAQ_EVENT
      /end IF_DATA
    /end MEASUREMENT

    /begin MEASUREMENT EcuMode "Operating mode bitfield"
      ULONG CM_IDENT 1 0 0 7
      BIT_MASK 0xE
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_ecu.mode" 0
    /end MEASUREMENT

    /begin MEASUREMENT FlatAsmCounter "Assembly counter via symtab fallback"
      ULONG CM_IDENT 1 0 0 65535
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_asm_flat_sym" 0
    /end MEASUREMENT

    /begin CHARACTERISTIC CalGain "Torque gain"
      VALUE 0x00000000 RL_F32 0 CM_IDENT -10.0 10.0
      SYMBOL_LINK "g_ecu.gain" 0
    /end CHARACTERISTIC

    /begin AXIS_PTS RpmAxis "RPM breakpoints"
      0x00000000 EngineRpm RL_AXIS_U16 0 CM_IDENT 4 0 8000
      MATRIX_DIM 4
      SYMBOL_LINK "g_axis_rpm" 0
    /end AXIS_PTS
  /end MODULE
/end PROJECT
"#;

    #[test]
    fn updates_measurement_characteristic_axis_pts_and_preserves_formatting_deterministically() {
        for machine in [EM_TRICORE, EM_V800] {
            let elf = build_calibration_elf(machine);
            let opts = A2lSyncOptions::default();

            let run1 = sync_a2l_str(&elf, SAMPLE_A2L, &opts).unwrap();
            let run2 = sync_a2l_str(&elf, SAMPLE_A2L, &opts).unwrap();

            // Bit-for-bit identical across repeated runs
            assert_eq!(run1.content, run2.content);
            assert_eq!(run1.report, run2.report);
            assert!(!run1.report.has_errors(), "{:?}", run1.report.diagnostics);
            assert_eq!(run1.report.total_blocks, 5);
            assert_eq!(run1.report.resolved_blocks, 5);
            assert_eq!(run1.report.resolved_via_dwarf, 4);
            assert_eq!(run1.report.resolved_via_symtab, 1);
            assert_eq!(run1.report.updated_addresses, 5);

            // Verify updated addresses
            assert!(run1.content.contains("ECU_ADDRESS 0x70001000"));
            assert!(run1.content.contains("ECU_ADDRESS 0x70001008"));
            assert!(run1.content.contains("ECU_ADDRESS 0x70002040"));
            assert!(run1.content.contains("VALUE 0x70001004 RL_F32"));
            assert!(run1.content.contains("0x80020000 EngineRpm RL_AXIS_U16"));

            // Verify untouched comments, IF_DATA XCP, COMPU_METHOD, and RECORD_LAYOUT
            assert!(
                run1.content
                    .contains("/* Header comment must be preserved verbatim */")
            );
            assert!(
                run1.content
                    .contains("// XCP transport block must remain untouched")
            );
            assert!(run1.content.contains("/* inline comment */"));
            assert!(run1.content.contains("/begin PROTOCOL_LAYER"));
            assert!(run1.content.contains("/begin COMPU_METHOD CM_IDENT"));
            assert!(run1.content.contains("/begin RECORD_LAYOUT RL_F32"));

            // Running --check on the synchronized output passes with zero errors!
            let check_opts = A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            };
            let check = sync_a2l_str(&elf, &run1.content, &check_opts).unwrap();
            assert!(!check.report.has_errors(), "{:?}", check.report.diagnostics);
            assert_eq!(check.report.address_drifts, 0);
        }
    }

    #[test]
    fn check_mode_flags_tombstones_missing_symbols_and_type_mismatches() {
        let elf = build_calibration_elf(EM_TRICORE);
        let bad_a2l = r#"
/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT BadType ""
      SWORD NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x70001000
      SYMBOL_LINK "g_ecu.rpm" 0
    /end MEASUREMENT

    /begin MEASUREMENT BadMask ""
      ULONG NO_COMPU_METHOD 1 0 0 7
      BIT_MASK 0xFF
      ECU_ADDRESS 0x70001008
      SYMBOL_LINK "g_ecu.mode" 0
    /end MEASUREMENT

    /begin MEASUREMENT DeadSym ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_dead_cal" 0
    /end MEASUREMENT

    /begin MEASUREMENT MissingSym ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_does_not_exist" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;

        let check = sync_a2l_str(
            &elf,
            bad_a2l,
            &A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            },
        )
        .unwrap();

        assert!(check.report.has_errors());
        assert_eq!(check.report.type_mismatches, 2);
        assert_eq!(check.report.dead_stripped_symbols, 1);
        assert_eq!(check.report.missing_symbols, 1);

        // With sync_types=true, BadType and BadMask are fixed in place
        let synced = sync_a2l_str(
            &elf,
            bad_a2l,
            &A2lSyncOptions {
                check_only: false,
                strict: false,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();
        assert!(synced.content.contains("UWORD NO_COMPU_METHOD"));
        assert!(synced.content.contains("BIT_MASK 0xE"));
        assert_eq!(synced.report.updated_types, 2);
    }

    #[test]
    fn enforces_matrix_dim_and_bit_mask_symmetry_and_syncs_cleanly() {
        let elf = build_calibration_elf(EM_TRICORE);
        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin RECORD_LAYOUT RL_ARRAY_U16
      FNC_VALUES 1 UWORD ROW_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_AXIS_U16
      AXIS_PTS_X 1 UWORD INDEX_INCR DIRECT
    /end RECORD_LAYOUT

    /begin MEASUREMENT ScalarWithExtras ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      /* preserve comment before */
      MATRIX_DIM 2 2
      BIT_MASK 0xFF
      ECU_ADDRESS 0x70001000
      SYMBOL_LINK "g_ecu.rpm" 0
    /end MEASUREMENT

    /begin MEASUREMENT FloatWithInvalidBitMask ""
      FLOAT32_IEEE NO_COMPU_METHOD 1 0 0 100
      BIT_MASK 0xFF /* preserve inline comment */
      ECU_ADDRESS 0x70001004
      SYMBOL_LINK "g_ecu.gain" 0
    /end MEASUREMENT

    /begin MEASUREMENT BitfieldMissingMask ""
      ULONG NO_COMPU_METHOD 1 0 0 7
      ECU_ADDRESS 0x70001008
      SYMBOL_LINK "g_ecu.mode" 0
    /end MEASUREMENT

    /begin CHARACTERISTIC ArrayMissingMatrixDim ""
      VAL_BLK 0x80020000 RL_ARRAY_U16 0 NO_COMPU_METHOD 0 8000
      SYMBOL_LINK "g_axis_rpm" 0
    /end CHARACTERISTIC

    /begin AXIS_PTS AxisWrongMaxPts ""
      0x80020000 ScalarWithExtras RL_AXIS_U16 0 NO_COMPU_METHOD 8 0 8000
      SYMBOL_LINK "g_axis_rpm" 0
    /end AXIS_PTS
  /end MODULE
/end PROJECT
"#;

        // --check must fail on 5 violations (extra MATRIX_DIM on scalar, invalid BIT_MASK on float,
        // missing BIT_MASK on bitfield, missing MATRIX_DIM on array CHARACTERISTIC, and mismatched
        // MaxAxisPoints on AXIS_PTS) while preserving valid BIT_MASK 0xFF on plain integer ScalarWithExtras.
        let chk = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            },
        )
        .unwrap();
        assert!(chk.report.has_errors());
        assert_eq!(
            chk.report.type_mismatches, 5,
            "{:?}",
            chk.report.diagnostics
        );

        // --sync-types inserts missing MATRIX_DIM/BIT_MASK, strips invalid ones, updates AXIS_PTS
        // MaxAxisPoints without inserting illegal MATRIX_DIM, and preserves plain-int BIT_MASK
        let synced = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: false,
                strict: true,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();
        assert!(
            !synced.report.has_errors(),
            "{:?}",
            synced.report.diagnostics
        );
        assert_eq!(synced.report.updated_types, 5);
        assert!(synced.content.contains("/* preserve comment before */"));
        assert!(synced.content.contains("/* preserve inline comment */"));
        assert!(!synced.content.contains("MATRIX_DIM 2 2"));
        // Plain integer BIT_MASK 0xFF on ScalarWithExtras is preserved
        assert!(synced.content.contains("      BIT_MASK 0xFF\n"));
        // Float BIT_MASK was removed while keeping its inline comment
        assert!(
            !synced
                .content
                .contains("BIT_MASK 0xFF /* preserve inline comment */")
        );
        assert!(
            synced
                .content
                .contains("  BIT_MASK 0xE\n    /end MEASUREMENT")
        );
        assert!(
            synced
                .content
                .contains("  MATRIX_DIM 4\n    /end CHARACTERISTIC")
        );
        assert!(
            synced
                .content
                .contains("0x80020000 ScalarWithExtras RL_AXIS_U16 0 NO_COMPU_METHOD 4 0 8000")
        );
        assert!(!synced.content.contains("  MATRIX_DIM 4\n    /end AXIS_PTS"));

        // Re-running --check on synced output must pass with zero errors
        let recheck = sync_a2l_str(
            &elf,
            &synced.content,
            &A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            },
        )
        .unwrap();
        assert!(
            !recheck.report.has_errors(),
            "{:?}",
            recheck.report.diagnostics
        );

        // Out-of-width BIT_MASK on a plain 16-bit integer is flagged as an error and never silently deleted
        let bad_width = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT WideMask ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      BIT_MASK 0x10000
      ECU_ADDRESS 0x70001000
      SYMBOL_LINK "g_ecu.rpm" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;
        let wide_res = sync_a2l_str(
            &elf,
            bad_width,
            &A2lSyncOptions {
                check_only: false,
                strict: true,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();
        assert!(wide_res.report.has_errors());
        assert!(wide_res.content.contains("BIT_MASK 0x10000"));
    }

    #[test]
    fn preserves_matrix_dim_on_flexible_dwarf_array() {
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]); // CU
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        ); // base_type
        push_abbrev(&mut abbrev, 3, 0x01, false, &[(0x49, 0x13)]); // flexible array (no subrange count)
        push_abbrev(
            &mut abbrev,
            4,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        ); // variable
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let cu_name = push_str(&mut strtab, "flex.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&cu_name.to_le_bytes());

        let u16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(0x07);

        let flex_arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&u16_off.to_le_bytes());

        let s = push_str(&mut strtab, "g_flex");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&flex_arr_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_3000);
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();

        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT FlexArr ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      MATRIX_DIM 8
      ECU_ADDRESS 0x70003000
      SYMBOL_LINK "g_flex" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;
        let chk = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            },
        )
        .unwrap();
        assert!(!chk.report.has_errors(), "{:?}", chk.report.diagnostics);

        let synced = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: false,
                strict: true,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();
        assert!(!synced.report.has_errors());
        assert!(synced.content.contains("MATRIX_DIM 8"));
    }

    #[test]
    fn rejects_unsafe_record_layout_rebinding_and_warns_on_duplicate_layouts() {
        let elf = build_calibration_elf(EM_TRICORE);
        // Curve layout has AXIS_PTS_X + FNC_VALUES; only incompatible layouts exist (scalar VALUE,
        // mismatched AXIS_PTS_X datatype, mismatched INDEX_ORDER, mismatched ADDRESS_TYPE).
        let unsafe_a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin RECORD_LAYOUT RL_CURVE_U16
      AXIS_PTS_X 1 UWORD INDEX_INCR DIRECT
      FNC_VALUES 2 UWORD COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_SCALAR_F32
      FNC_VALUES 1 FLOAT32_IEEE COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_CURVE_F32_BAD_AXIS
      AXIS_PTS_X 1 FLOAT32_IEEE INDEX_INCR DIRECT
      FNC_VALUES 2 FLOAT32_IEEE COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_CURVE_F32_ROW
      AXIS_PTS_X 1 UWORD INDEX_INCR DIRECT
      FNC_VALUES 2 FLOAT32_IEEE ROW_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_CURVE_F32_PBYTE
      AXIS_PTS_X 1 UWORD INDEX_INCR DIRECT
      FNC_VALUES 2 FLOAT32_IEEE COLUMN_DIR PBYTE
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_SCALAR_F32
      FNC_VALUES 1 FLOAT32_IEEE ROW_DIR DIRECT
    /end RECORD_LAYOUT

    /begin CHARACTERISTIC CurveGain ""
      CURVE 0x00000000 RL_CURVE_U16 0 NO_COMPU_METHOD -10 10
      SYMBOL_LINK "g_ecu.gain" 0
    /end CHARACTERISTIC
  /end MODULE
/end PROJECT
"#;
        let synced = sync_a2l_str(
            &elf,
            unsafe_a2l,
            &A2lSyncOptions {
                check_only: false,
                strict: true,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();
        assert!(!synced.report.has_errors());
        // Must NOT rebind RL_CURVE_U16 to any structurally incompatible layout!
        assert!(synced.content.contains("CURVE 0x70001004 RL_CURVE_U16"));
        assert!(
            synced
                .report
                .diagnostics
                .iter()
                .any(|d| d.kind == DiagnosticKind::TypeMismatch
                    && d.severity == DiagnosticSeverity::Warning),
            "{:?}",
            synced.report.diagnostics
        );
        // Conflicting duplicate RL_SCALAR_F32 must emit DuplicateRecordLayout warning
        assert!(
            synced
                .report
                .diagnostics
                .iter()
                .any(|d| d.kind == DiagnosticKind::DuplicateRecordLayout
                    && d.severity == DiagnosticSeverity::Warning),
            "{:?}",
            synced.report.diagnostics
        );
    }

    #[test]
    fn warns_on_conflicting_symbol_definitions_across_multiple_elves() {
        let elf1 = build_calibration_elf(EM_TRICORE);
        // Build a second ELF defining g_asm_flat_sym at a different address
        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        let data_idx = builder.add_text_section(".data", 0x7000_9000, SHF_ALLOC, &[0u8; 16]);
        builder.add_symbol(SymbolSpec::typed(
            "g_asm_flat_sym",
            0x7000_9004,
            4,
            0x11,
            data_idx,
        ));
        let elf2 = builder.build();

        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT Flat ""
      ULONG NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x00000000
      SYMBOL_LINK "g_asm_flat_sym" 0
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;
        let out = sync_a2l_multi_elf(&[&elf1, &elf2], a2l, &A2lSyncOptions::default()).unwrap();
        assert!(!out.report.has_errors());
        // First-match-wins address preserved
        assert!(out.content.contains("ECU_ADDRESS 0x70002040"));
        assert!(
            out.report
                .diagnostics
                .iter()
                .any(|d| d.kind == DiagnosticKind::SymbolConflict
                    && d.severity == DiagnosticSeverity::Warning),
            "{:?}",
            out.report.diagnostics
        );
    }

    #[test]
    fn enforces_include_containment_symlink_rejection_and_limits() {
        let tmp = rustauto_targets::temp_fs::PrivateTempDir::new("rustauto-a2l-sec").unwrap();
        let elf = build_calibration_elf(EM_TRICORE);
        let outside = tmp.path().join("outside.a2l");
        fs::write(&outside, "/begin PROJECT OUT \"\" /end PROJECT\n").unwrap();

        let proj = tmp.path().join("proj");
        let sub1 = proj.join("sub1");
        let sub2 = proj.join("sub2");
        fs::create_dir_all(&sub1).unwrap();
        fs::create_dir_all(&sub2).unwrap();

        // 1. Absolute path rejected
        let abs_root = proj.join("abs.a2l");
        fs::write(&abs_root, format!("/include \"{}\"\n", outside.display())).unwrap();
        let err =
            sync_a2l_file_multi_elf(&[&elf], &abs_root, &A2lSyncOptions::default()).unwrap_err();
        assert!(err.contains("must be a relative path"), "err: {err}");

        // 2. Parent traversal escaping root directory rejected
        let esc_root = proj.join("esc.a2l");
        fs::write(&esc_root, "/include \"../outside.a2l\"\n").unwrap();
        let err =
            sync_a2l_file_multi_elf(&[&elf], &esc_root, &A2lSyncOptions::default()).unwrap_err();
        assert!(err.contains("escapes the root A2L directory"), "err: {err}");

        // 3. Relative ../sibling staying within root directory is allowed
        let ok_root = proj.join("ok.a2l");
        let a_file = sub1.join("a.a2l");
        let b_file = sub2.join("b.a2l");
        fs::write(&ok_root, "/include \"sub1/a.a2l\"\n").unwrap();
        fs::write(&a_file, "/include \"../sub2/b.a2l\"\n").unwrap();
        fs::write(&b_file, "/* leaf */\n").unwrap();
        let ok = sync_a2l_file_multi_elf(&[&elf], &ok_root, &A2lSyncOptions::default()).unwrap();
        assert_eq!(ok.files.len(), 3);

        // 4. Symlinked file and symlinked directory rejected (Unix)
        #[cfg(unix)]
        {
            let link_file = proj.join("link.a2l");
            std::os::unix::fs::symlink(&outside, &link_file).unwrap();
            let sym_root = proj.join("sym_file.a2l");
            fs::write(&sym_root, "/include \"link.a2l\"\n").unwrap();
            let err = sync_a2l_file_multi_elf(&[&elf], &sym_root, &A2lSyncOptions::default())
                .unwrap_err();
            assert!(err.contains("symbolic link"), "err: {err}");

            let link_dir = proj.join("link_dir");
            std::os::unix::fs::symlink(tmp.path(), &link_dir).unwrap();
            let sym_dir_root = proj.join("sym_dir.a2l");
            fs::write(&sym_dir_root, "/include \"link_dir/outside.a2l\"\n").unwrap();
            let err = sync_a2l_file_multi_elf(&[&elf], &sym_dir_root, &A2lSyncOptions::default())
                .unwrap_err();
            assert!(err.contains("symbolic link"), "err: {err}");
        }

        // 5. Exceeding MAX_INCLUDE_DEPTH is rejected
        let depth_dir = tmp.path().join("depth");
        fs::create_dir_all(&depth_dir).unwrap();
        for d in 0..=MAX_INCLUDE_DEPTH {
            let p = depth_dir.join(format!("f{d}.a2l"));
            if d < MAX_INCLUDE_DEPTH {
                fs::write(&p, format!("/include \"f{}.a2l\"\n", d + 1)).unwrap();
            } else {
                fs::write(&p, "/* deep leaf */\n").unwrap();
            }
        }
        let err = sync_a2l_file_multi_elf(
            &[&elf],
            &depth_dir.join("f0.a2l"),
            &A2lSyncOptions::default(),
        )
        .unwrap_err();
        assert!(err.contains("maximum /include depth"), "err: {err}");
    }

    #[test]
    fn rebinds_compatible_record_layouts_and_warns_when_none_matches() {
        let elf = build_calibration_elf(EM_TRICORE);
        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin RECORD_LAYOUT RL_U16
      FNC_VALUES 1 UWORD COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_F32
      FNC_VALUES 1 FLOAT32_IEEE COLUMN_DIR DIRECT
    /end RECORD_LAYOUT

    /begin RECORD_LAYOUT RL_AXIS_F32
      AXIS_PTS_X 1 FLOAT32_IEEE INDEX_INCR DIRECT
    /end RECORD_LAYOUT

    /begin CHARACTERISTIC GainWrongLayout ""
      VALUE 0x00000000 RL_U16 0 NO_COMPU_METHOD -10 10
      SYMBOL_LINK "g_ecu.gain" 0
    /end CHARACTERISTIC

    /begin AXIS_PTS AxisNoMatchingLayout ""
      0x00000000 GainWrongLayout RL_AXIS_F32 0 NO_COMPU_METHOD 4 0 8000
      MATRIX_DIM 4
      SYMBOL_LINK "g_axis_rpm" 0
    /end AXIS_PTS
  /end MODULE
/end PROJECT
"#;

        let synced = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: false,
                strict: true,
                validate_types: true,
                sync_types: true,
            },
        )
        .unwrap();

        // Must NOT be a fatal error so output is still written
        assert!(
            !synced.report.has_errors(),
            "{:?}",
            synced.report.diagnostics
        );
        assert_eq!(synced.report.updated_addresses, 2);
        assert_eq!(synced.report.updated_types, 1);
        // GainWrongLayout rebound to RL_F32; shared RECORD_LAYOUT RL_U16 untouched
        assert!(synced.content.contains("VALUE 0x70001004 RL_F32"));
        assert!(
            synced
                .content
                .contains("FNC_VALUES 1 UWORD COLUMN_DIR DIRECT")
        );
        // AxisNoMatchingLayout still got its address updated and emitted a warning
        assert!(
            synced
                .content
                .contains("0x80020000 GainWrongLayout RL_AXIS_F32")
        );
        assert_eq!(synced.report.diagnostics.len(), 1);
        assert_eq!(
            synced.report.diagnostics[0].severity,
            DiagnosticSeverity::Warning
        );
        assert_eq!(
            synced.report.diagnostics[0].kind,
            DiagnosticKind::TypeMismatch
        );
    }

    #[test]
    fn validates_non_zero_symbol_link_offsets_against_dwarf_member_or_warns() {
        let elf = build_calibration_elf(EM_TRICORE);
        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /begin MEASUREMENT OffsetGain ""
      FLOAT32_IEEE NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x70001004
      SYMBOL_LINK "g_ecu" 4
    /end MEASUREMENT

    /begin MEASUREMENT OffsetPadding ""
      UWORD NO_COMPU_METHOD 1 0 0 100
      ECU_ADDRESS 0x70001002
      SYMBOL_LINK "g_ecu" 2
    /end MEASUREMENT
  /end MODULE
/end PROJECT
"#;
        let chk = sync_a2l_str(
            &elf,
            a2l,
            &A2lSyncOptions {
                check_only: true,
                ..A2lSyncOptions::default()
            },
        )
        .unwrap();
        assert!(!chk.report.has_errors(), "{:?}", chk.report.diagnostics);
        assert_eq!(chk.report.diagnostics.len(), 1);
        assert_eq!(
            chk.report.diagnostics[0].severity,
            DiagnosticSeverity::Warning
        );
        assert_eq!(
            chk.report.diagnostics[0].kind,
            DiagnosticKind::AmbiguousOffset
        );
        assert_eq!(chk.report.diagnostics[0].block_name, "OffsetPadding");
    }

    #[test]
    fn rejects_include_directives_in_string_sync_apis() {
        let elf = build_calibration_elf(EM_TRICORE);
        let a2l = r#"/begin PROJECT P ""
  /begin MODULE M ""
    /include "sub/meas.a2l"
    /include "sub/other.a2l"
  /end MODULE
/end PROJECT
"#;
        let err_str = sync_a2l_str(&elf, a2l, &A2lSyncOptions::default()).unwrap_err();
        assert!(
            err_str.contains("line 3")
                && err_str.contains("sub/meas.a2l")
                && err_str.contains("sync_a2l_file_multi_elf"),
            "unexpected sync_a2l_str error: {err_str}"
        );

        let err_multi = sync_a2l_multi_elf(&[&elf], a2l, &A2lSyncOptions::default()).unwrap_err();
        assert_eq!(err_str, err_multi);
    }
}
