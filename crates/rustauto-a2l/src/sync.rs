//! ASAP2 synchronization, DWARF type verification, and deterministic span rewriting.

use crate::parser::{A2lBlock, A2lBlockKind, ParsedA2l, Span, parse_a2l};
use rustauto_elf::{
    DWARF_TOMBSTONE_ADDR, DwarfDebugInfo, DwarfResolveError, ResolvedSymbol, ResolvedType,
    ScalarEncoding, parse_elf32, parse_elf32_sections, parse_elf32_symbols,
};
use rustauto_targets::json::JsonValue;
use std::collections::BTreeMap;

/// Standard ASAP2 scalar data types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        }
    }
}

/// Actionable diagnostic tied to a specific A2L block and line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lDiagnostic {
    pub severity: DiagnosticSeverity,
    pub kind: DiagnosticKind,
    pub block_kind: A2lBlockKind,
    pub block_name: String,
    pub symbol: String,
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

#[derive(Debug, Clone)]
struct SpanEdit {
    span: Span,
    replacement: String,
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
    run_sync(&elves, &parsed, a2l_source, options)
}

enum LookupOutcome {
    Resolved {
        symbol: ResolvedSymbol,
        origin: SymbolOrigin,
    },
    Tombstone(String),
    NotFound(String),
    InvalidExpr(String),
}

fn resolve_across_elves(elves: &[LoadedElf], expr: &str) -> LookupOutcome {
    let mut saw_tombstone = false;
    let mut first_invalid: Option<String> = None;

    // 1. Try DWARF across all ELF inputs first (preserves type info & supports struct/array paths).
    for elf in elves {
        if !elf.dwarf.has_debug_info() {
            continue;
        }
        match elf.dwarf.resolve_symbol(expr) {
            Ok(sym) => {
                return LookupOutcome::Resolved {
                    symbol: sym,
                    origin: SymbolOrigin::Dwarf,
                };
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
    }

    // 2. Fall back to `.symtab` for flat symbol names (no `.` or `[` path traversal).
    let is_flat = !expr.contains('.') && !expr.contains('[');
    if is_flat {
        for elf in elves {
            if let Some(&addr) = elf.symtab.get(expr) {
                return LookupOutcome::Resolved {
                    symbol: ResolvedSymbol {
                        address: addr,
                        resolved_type: ResolvedType::Unknown,
                        bitfield: None,
                    },
                    origin: SymbolOrigin::Symtab,
                };
            }
        }
    }

    if saw_tombstone {
        return LookupOutcome::Tombstone(format!(
            "symbol '{expr}' was dead-stripped (DWARF tombstone 0x{DWARF_TOMBSTONE_ADDR:08x})"
        ));
    }
    if let Some(msg) = first_invalid {
        return LookupOutcome::InvalidExpr(msg);
    }
    if !is_flat {
        return LookupOutcome::NotFound(format!(
            "symbol path '{expr}' could not be resolved (DWARF debug info required for member/array paths)"
        ));
    }
    LookupOutcome::NotFound(format!(
        "symbol '{expr}' not found in DWARF debug info or ELF .symtab"
    ))
}

fn run_sync(
    elves: &[LoadedElf],
    parsed: &ParsedA2l,
    source: &str,
    options: &A2lSyncOptions,
) -> Result<A2lSyncOutput, String> {
    let mut edits: Vec<SpanEdit> = Vec::new();
    let mut report = A2lSyncReport {
        total_blocks: parsed.blocks.len(),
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
    };

    let strict = options.strict || options.check_only;

    for block in &parsed.blocks {
        let (sym_expr, sym_offset) = match &block.symbol_link {
            Some(link) => (link.symbol.as_str(), link.offset),
            None => (block.name.as_str(), 0i64),
        };

        let (resolved, origin) = match resolve_across_elves(elves, sym_expr) {
            LookupOutcome::Resolved { symbol, origin } => (symbol, origin),
            LookupOutcome::Tombstone(msg) => {
                report.dead_stripped_symbols += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    kind: DiagnosticKind::DeadStrippedTombstone,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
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
                    line: block.line,
                    message: msg,
                });
                continue;
            }
        };

        // Apply SYMBOL_LINK byte offset safely.
        let adjusted_addr_i64 = i64::from(resolved.address).checked_add(sym_offset);
        let Some(final_addr) = adjusted_addr_i64.and_then(|v| u32::try_from(v).ok()) else {
            report.diagnostics.push(A2lDiagnostic {
                severity: DiagnosticSeverity::Error,
                kind: DiagnosticKind::InvalidExpression,
                block_kind: block.kind,
                block_name: block.name.clone(),
                symbol: sym_expr.to_string(),
                line: block.line,
                message: format!(
                    "SYMBOL_LINK offset {sym_offset} on base address 0x{:08X} overflows 32-bit ECU address",
                    resolved.address
                ),
            });
            continue;
        };

        report.resolved_blocks += 1;
        match origin {
            SymbolOrigin::Dwarf => report.resolved_via_dwarf += 1,
            SymbolOrigin::Symtab => report.resolved_via_symtab += 1,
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
            check_and_sync_type_metadata(
                block,
                parsed,
                sym_expr,
                &resolved,
                options,
                &mut edits,
                &mut report,
            );
        }
    }

    let content = if options.check_only || edits.is_empty() {
        source.to_string()
    } else {
        apply_span_edits(source, edits)?
    };

    Ok(A2lSyncOutput { content, report })
}

fn check_and_sync_type_metadata(
    block: &A2lBlock,
    parsed: &ParsedA2l,
    sym_expr: &str,
    resolved: &ResolvedSymbol,
    options: &A2lSyncOptions,
    edits: &mut Vec<SpanEdit>,
    report: &mut A2lSyncReport,
) {
    let dwarf_type = &resolved.resolved_type;
    let bitfield = resolved.bitfield;
    // 2a. DATATYPE check (MEASUREMENT positional datatype, or CHARACTERISTIC/AXIS_PTS RECORD_LAYOUT)
    if let Some(expected_dt) = A2lDataType::from_dwarf_type(dwarf_type) {
        if let Some(ref dt_field) = block.datatype {
            let declared = A2lDataType::parse(&dt_field.raw);
            if declared != Some(expected_dt) {
                if options.sync_types && !options.check_only {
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
            && let Some(layout) = parsed.record_layouts.get(layout_name)
        {
            let layout_dt_raw = match block.kind {
                A2lBlockKind::Characteristic => layout.fnc_values_datatype.as_deref(),
                A2lBlockKind::AxisPts => layout.axis_pts_x_datatype.as_deref(),
                A2lBlockKind::Measurement => None,
            };
            if let Some(raw_dt) = layout_dt_raw
                && A2lDataType::parse(raw_dt) != Some(expected_dt)
            {
                report.type_mismatches += 1;
                report.diagnostics.push(A2lDiagnostic {
                    severity: DiagnosticSeverity::Error,
                    kind: DiagnosticKind::TypeMismatch,
                    block_kind: block.kind,
                    block_name: block.name.clone(),
                    symbol: sym_expr.to_string(),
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

    // 2b. MATRIX_DIM check / sync for arrays
    if let ResolvedType::Array { dimensions, .. } = dwarf_type
        && let Some(ref md_field) = block.matrix_dim
        && !dimensions.is_empty()
        && md_field.dims != *dimensions
    {
        let expected_str = dimensions
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        let actual_str = md_field
            .dims
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(" ");
        if options.sync_types && !options.check_only {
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
                line: block.line,
                message: format!(
                    "{} '{}' declares MATRIX_DIM {actual_str}, but DWARF array dimensions for '{sym_expr}' are {expected_str}",
                    block.kind.as_str(),
                    block.name
                ),
            });
        }
    }

    // 2c. BIT_MASK check / sync for bitfields
    if let Some(bf) = bitfield
        && let Some(bm_field) = block.bit_mask
        && bm_field.value != bf.bit_mask
    {
        let expected_hex = format!("0x{:X}", bf.bit_mask);
        if options.sync_types && !options.check_only {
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
}
