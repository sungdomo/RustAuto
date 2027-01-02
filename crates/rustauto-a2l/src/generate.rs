//! Direct DWARF-to-A2L (ASAP2 1.7) generator for linked TriCore and RH850 ELF32 binaries.
//!
//! Traverses DWARF v4/v5 global/static variables, flattens structs, unions, nested arrays,
//! and bitfields with bounded recursion depth, cumulative block limits, and cycle detection,
//! classifies symbols into `MEASUREMENT`, `CHARACTERISTIC`, and `AXIS_PTS` blocks using
//! ELF32 section flags, and emits deterministic ASAP2 1.7 documents with `MOD_COMMON`,
//! `MOD_PAR` (`MEMORY_SEGMENT`), deduplicated `RECORD_LAYOUT`, `COMPU_VTAB`, and `TAB_VERB`
//! `COMPU_METHOD` blocks for DWARF enums (falling back to built-in `NO_COMPU_METHOD` for
//! non-enums, empty enums, or when `--no-enum-vtabs` is set).

use crate::sync::A2lDataType;
use rustauto_elf::{
    BitfieldInfo, DWARF_TOMBSTONE_ADDR, DwarfDebugInfo, DwarfEnumInfo, DwarfVariable, Elf32Phdr,
    Elf32Shdr, MemoryRegion, PF_W, PF_X, PT_LOAD, ResolvedType, SHF_ALLOC, SHF_EXECINSTR,
    SHF_WRITE, parse_elf32, parse_elf32_sections,
};
use rustauto_targets::json::JsonValue;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const DEFAULT_MAX_DEPTH: usize = 16;
const HARD_MAX_DEPTH: usize = 64;
const DEFAULT_MAX_ARRAY_EXPAND: usize = 256;
const DEFAULT_MAX_TOTAL_BLOCKS: usize = 65_536;
const HARD_MAX_TOTAL_BLOCKS: usize = 1_000_000;

/// Configuration controlling direct DWARF-to-A2L generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lGenerateOptions {
    /// ASAP2 `PROJECT` identifier (default: `RUSTAUTO_PROJECT`).
    pub project_name: String,
    /// ASAP2 `MODULE` identifier (default: `RUSTAUTO_ECU`).
    pub module_name: String,
    /// Section names explicitly classified as `CHARACTERISTIC` (even if `SHF_WRITE`).
    pub cal_sections: Vec<String>,
    /// Section names explicitly classified as `AXIS_PTS` (for 1D arrays) or `CHARACTERISTIC`.
    pub axis_sections: Vec<String>,
    /// Optional allowlist of ELF32 section names to include. When empty, all data sections are considered.
    pub include_sections: Vec<String>,
    /// Optional allowlist of symbol expression prefixes to include. When empty, all symbols are considered.
    pub symbol_prefixes: Vec<String>,
    /// Optional memory regions parsed from a GNU linker script. When empty, `MEMORY_SEGMENT`
    /// blocks are derived from ELF32 `PT_LOAD` segments (with `SHF_ALLOC` fallback).
    pub memory_regions: Vec<MemoryRegion>,
    /// Maximum struct/array traversal depth (clamped to `64` to guard against cyclic DWARF graphs).
    pub max_depth: usize,
    /// Maximum element count when expanding arrays of structs or >3D/nested arrays.
    pub max_array_expand: usize,
    /// Maximum cumulative number of generated A2L blocks across all symbols and ELF inputs
    /// (default: `65_536`, clamped to `1_000_000` to guard against exponential DAG / nested-array expansion).
    pub max_total_blocks: usize,
    /// Emit `COMPU_VTAB` and `TAB_VERB` `COMPU_METHOD` blocks for DWARF enum types
    /// (default: `true`). Set to `false` (via `--no-enum-vtabs`) to omit verbal conversion
    /// tables and emit `NO_COMPU_METHOD` on every block.
    pub emit_enum_vtabs: bool,
}

impl Default for A2lGenerateOptions {
    fn default() -> Self {
        Self {
            project_name: "RUSTAUTO_PROJECT".to_string(),
            module_name: "RUSTAUTO_ECU".to_string(),
            cal_sections: Vec::new(),
            axis_sections: Vec::new(),
            include_sections: Vec::new(),
            symbol_prefixes: Vec::new(),
            memory_regions: Vec::new(),
            max_depth: DEFAULT_MAX_DEPTH,
            max_array_expand: DEFAULT_MAX_ARRAY_EXPAND,
            max_total_blocks: DEFAULT_MAX_TOTAL_BLOCKS,
            emit_enum_vtabs: true,
        }
    }
}

/// A normalized `MEMORY_SEGMENT` emitted inside `MOD_PAR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lMemorySegment {
    pub name: String,
    pub prg_type: String,
    pub mem_type: String,
    pub address: u64,
    pub size: u64,
}

/// Deterministic summary report for an A2L generation run (no timestamps).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lGenerateReport {
    pub measurements: usize,
    pub characteristics: usize,
    pub axis_pts: usize,
    pub total_blocks: usize,
    pub record_layouts: usize,
    pub compu_vtabs: usize,
    pub compu_methods: usize,
    pub memory_segments: usize,
    pub dead_stripped_symbols: usize,
    pub skipped_symbols: usize,
}

impl A2lGenerateReport {
    /// Convert this report into a deterministic [`JsonValue`] object (no timestamps).
    #[must_use]
    pub fn to_json_value(&self) -> JsonValue {
        let mut root = BTreeMap::new();
        root.insert("ok".to_string(), JsonValue::Bool(true));
        root.insert(
            "measurements".to_string(),
            JsonValue::Number(self.measurements as i64),
        );
        root.insert(
            "characteristics".to_string(),
            JsonValue::Number(self.characteristics as i64),
        );
        root.insert(
            "axis_pts".to_string(),
            JsonValue::Number(self.axis_pts as i64),
        );
        root.insert(
            "total_blocks".to_string(),
            JsonValue::Number(self.total_blocks as i64),
        );
        root.insert(
            "record_layouts".to_string(),
            JsonValue::Number(self.record_layouts as i64),
        );
        root.insert(
            "compu_vtabs".to_string(),
            JsonValue::Number(self.compu_vtabs as i64),
        );
        root.insert(
            "compu_methods".to_string(),
            JsonValue::Number(self.compu_methods as i64),
        );
        root.insert(
            "memory_segments".to_string(),
            JsonValue::Number(self.memory_segments as i64),
        );
        root.insert(
            "dead_stripped_symbols".to_string(),
            JsonValue::Number(self.dead_stripped_symbols as i64),
        );
        root.insert(
            "skipped_symbols".to_string(),
            JsonValue::Number(self.skipped_symbols as i64),
        );
        JsonValue::Object(root)
    }
}

/// Output produced by [`generate_a2l_str`] and [`generate_a2l_multi_elf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2lGenerateOutput {
    pub content: String,
    pub report: A2lGenerateReport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionRole {
    Measurement,
    Characteristic,
    Axis,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LayoutKind {
    Scalar,
    Array,
    Axis,
}

impl LayoutKind {
    fn layout_name(self, dt: A2lDataType) -> String {
        match self {
            Self::Scalar => format!("RL_SCALAR_{}", dt.as_str()),
            Self::Array => format!("RL_ARRAY_{}", dt.as_str()),
            Self::Axis => format!("RL_AXIS_{}", dt.as_str()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum GeneratedBlockKind {
    Measurement,
    Characteristic,
    AxisPts,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct EnumTableKey {
    base_name: String,
    display_name: String,
    entries: Vec<(i128, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedCompuVtab {
    name: String,
    description: String,
    entries: Vec<(i128, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedCompuMethod {
    name: String,
    description: String,
    vtab_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GeneratedBlock {
    kind: GeneratedBlockKind,
    name: String,
    symbol_link: String,
    address: u32,
    datatype: A2lDataType,
    dimensions: Vec<u32>,
    bit_mask: Option<u64>,
    record_layout: Option<String>,
    enum_key: Option<EnumTableKey>,
    compu_method: Option<String>,
}

struct ParsedElfInput {
    phdrs: Vec<Elf32Phdr>,
    sections: Vec<Elf32Shdr>,
    dwarf: DwarfDebugInfo,
}

/// Generate a deterministic ASAP2 1.7 `.a2l` document from a single linked ELF32 binary.
pub fn generate_a2l_str(
    elf_bytes: &[u8],
    options: &A2lGenerateOptions,
) -> Result<A2lGenerateOutput, String> {
    generate_a2l_multi_elf(&[elf_bytes], options)
}

/// Generate a deterministic ASAP2 1.7 `.a2l` document from one or more linked ELF32 binaries.
///
/// ELF inputs are processed in order; if multiple ELF inputs define the same `SYMBOL_LINK`
/// expression, the first ELF wins (matching [`crate::sync_a2l_multi_elf`] resolution order).
pub fn generate_a2l_multi_elf(
    elf_inputs: &[&[u8]],
    options: &A2lGenerateOptions,
) -> Result<A2lGenerateOutput, String> {
    if elf_inputs.is_empty() {
        return Err("at least one ELF32 input is required for A2L generation".to_string());
    }

    let mut parsed_elves = Vec::with_capacity(elf_inputs.len());
    let mut any_debug_info = false;
    let mut dead_stripped_symbols = 0usize;

    for bytes in elf_inputs {
        let (hdr, phdrs) = parse_elf32(bytes)?;
        let sections = parse_elf32_sections(bytes, &hdr)?;
        let dwarf = DwarfDebugInfo::parse_from_sections(bytes, &hdr, &sections)?;
        if dwarf.has_debug_info() {
            any_debug_info = true;
        }
        dead_stripped_symbols += dwarf.tombstone_count();
        parsed_elves.push(ParsedElfInput {
            phdrs,
            sections,
            dwarf,
        });
    }

    if !any_debug_info {
        return Err(
            "no DWARF .debug_info section found in ELF32 input(s); compile with -g to generate A2L"
                .to_string(),
        );
    }

    let memory_segments = build_memory_segments(&parsed_elves, &options.memory_regions);
    let max_depth = options.max_depth.min(HARD_MAX_DEPTH);
    let max_total_blocks = options.max_total_blocks.min(HARD_MAX_TOTAL_BLOCKS);
    let max_traversal_steps = max_total_blocks.saturating_mul(16).max(4_096);

    let mut collector = BlockCollector {
        options,
        max_depth,
        max_total_blocks,
        max_traversal_steps,
        traversal_steps: 0,
        seen_symbol_links: BTreeSet::new(),
        raw_blocks: Vec::new(),
        skipped_symbols: 0,
    };

    for elf in &parsed_elves {
        if !elf.dwarf.has_debug_info() {
            continue;
        }
        // Sort variables deterministically by canonical expression then address before traversal.
        let mut vars: Vec<(String, &DwarfVariable)> = Vec::new();
        for var in elf.dwarf.variables() {
            if var.address == DWARF_TOMBSTONE_ADDR {
                continue;
            }
            let Some(base_expr) = select_resolvable_base_expr(&elf.dwarf, var) else {
                collector.skipped_symbols += 1;
                continue;
            };
            if elf.dwarf.is_tombstone(&base_expr) {
                continue;
            }
            vars.push((base_expr, var));
        }
        vars.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.address.cmp(&b.1.address)));

        for (base_expr, var) in vars {
            let role = classify_address(var.address, &elf.sections, options);
            if role == SectionRole::Skip {
                collector.skipped_symbols += 1;
                continue;
            }
            let mut ctx = TraversalCtx {
                dwarf: &elf.dwarf,
                role,
                active_types: BTreeSet::new(),
            };
            collector.flatten_type(&mut ctx, &base_expr, var.address, var.type_offset, None, 0)?;
        }
    }

    // Assign deterministic, sanitized, collision-free block names and collect needed RECORD_LAYOUTs.
    let mut raw_blocks = collector.raw_blocks;
    raw_blocks.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then_with(|| a.symbol_link.cmp(&b.symbol_link))
            .then_with(|| a.address.cmp(&b.address))
    });

    // Deduplicate enum definitions deterministically across CUs and ELF inputs,
    // assigning collision-free VTAB_* and CM_* identifiers in canonical key order.
    let mut unique_enum_keys: BTreeSet<EnumTableKey> = BTreeSet::new();
    for blk in &raw_blocks {
        if let Some(ref key) = blk.enum_key {
            unique_enum_keys.insert(key.clone());
        }
    }

    let mut used_compu_names = BTreeSet::new();
    let mut key_to_cm: BTreeMap<EnumTableKey, String> = BTreeMap::new();
    let mut compu_vtabs: Vec<GeneratedCompuVtab> = Vec::with_capacity(unique_enum_keys.len());
    let mut compu_methods: Vec<GeneratedCompuMethod> = Vec::with_capacity(unique_enum_keys.len());

    for key in unique_enum_keys {
        let vtab_base = sanitize_ident(&format!("VTAB_{}", key.base_name));
        let cm_base = sanitize_ident(&format!("CM_{}", key.base_name));
        let vtab_name = allocate_unique_ident(&vtab_base, &mut used_compu_names);
        let cm_name = allocate_unique_ident(&cm_base, &mut used_compu_names);
        key_to_cm.insert(key.clone(), cm_name.clone());
        compu_vtabs.push(GeneratedCompuVtab {
            name: vtab_name.clone(),
            description: key.display_name.clone(),
            entries: key.entries,
        });
        compu_methods.push(GeneratedCompuMethod {
            name: cm_name,
            description: key.display_name,
            vtab_name,
        });
    }

    compu_vtabs.sort_by(|a, b| a.name.cmp(&b.name));
    compu_methods.sort_by(|a, b| a.name.cmp(&b.name));

    let mut used_names = BTreeSet::new();
    let mut required_layouts: BTreeSet<(LayoutKind, A2lDataType)> = BTreeSet::new();
    let mut measurements = Vec::new();
    let mut characteristics = Vec::new();
    let mut axis_pts = Vec::new();

    for mut blk in raw_blocks {
        let base_ident = sanitize_ident(&blk.symbol_link);
        blk.name = allocate_unique_ident(&base_ident, &mut used_names);
        blk.compu_method = blk
            .enum_key
            .as_ref()
            .and_then(|key| key_to_cm.get(key).cloned());
        match blk.kind {
            GeneratedBlockKind::Measurement => {
                measurements.push(blk);
            }
            GeneratedBlockKind::Characteristic => {
                let layout_kind = if blk.dimensions.is_empty() {
                    LayoutKind::Scalar
                } else {
                    LayoutKind::Array
                };
                required_layouts.insert((layout_kind, blk.datatype));
                blk.record_layout = Some(layout_kind.layout_name(blk.datatype));
                characteristics.push(blk);
            }
            GeneratedBlockKind::AxisPts => {
                required_layouts.insert((LayoutKind::Axis, blk.datatype));
                blk.record_layout = Some(LayoutKind::Axis.layout_name(blk.datatype));
                axis_pts.push(blk);
            }
        }
    }

    measurements.sort_by(|a, b| a.name.cmp(&b.name));
    characteristics.sort_by(|a, b| a.name.cmp(&b.name));
    axis_pts.sort_by(|a, b| a.name.cmp(&b.name));

    let content = render_a2l(&RenderInput {
        options,
        memory_segments: &memory_segments,
        layouts: &required_layouts,
        compu_vtabs: &compu_vtabs,
        compu_methods: &compu_methods,
        measurements: &measurements,
        characteristics: &characteristics,
        axis_pts: &axis_pts,
    });

    let report = A2lGenerateReport {
        measurements: measurements.len(),
        characteristics: characteristics.len(),
        axis_pts: axis_pts.len(),
        total_blocks: measurements.len() + characteristics.len() + axis_pts.len(),
        record_layouts: required_layouts.len(),
        compu_vtabs: compu_vtabs.len(),
        compu_methods: compu_methods.len(),
        memory_segments: memory_segments.len(),
        dead_stripped_symbols,
        skipped_symbols: collector.skipped_symbols,
    };

    Ok(A2lGenerateOutput { content, report })
}

struct TraversalCtx<'a> {
    dwarf: &'a DwarfDebugInfo,
    role: SectionRole,
    active_types: BTreeSet<usize>,
}

struct BlockCollector<'a> {
    options: &'a A2lGenerateOptions,
    max_depth: usize,
    max_total_blocks: usize,
    max_traversal_steps: usize,
    traversal_steps: usize,
    seen_symbol_links: BTreeSet<String>,
    raw_blocks: Vec<GeneratedBlock>,
    skipped_symbols: usize,
}

impl BlockCollector<'_> {
    fn check_traversal_budget(&mut self) -> Result<(), String> {
        self.traversal_steps += 1;
        if self.traversal_steps > self.max_traversal_steps {
            return Err(format!(
                "A2L generation exceeded maximum DWARF traversal budget ({} steps for max_total_blocks={}); use --section or --symbol-prefix to narrow scope",
                self.max_traversal_steps, self.max_total_blocks
            ));
        }
        Ok(())
    }

    fn flatten_type(
        &mut self,
        ctx: &mut TraversalCtx<'_>,
        expr: &str,
        address: u32,
        type_offset: Option<usize>,
        bitfield: Option<BitfieldInfo>,
        depth: usize,
    ) -> Result<(), String> {
        self.check_traversal_budget()?;

        if depth > self.max_depth {
            self.skipped_symbols += 1;
            return Ok(());
        }

        let Some(concrete_off) = ctx.dwarf.peel_type_qualifiers(type_offset) else {
            self.skipped_symbols += 1;
            return Ok(());
        };

        // Bitfields are always emitted as scalar leaves at their storage-unit address.
        if let Some(bf) = bitfield {
            let resolved = ctx.dwarf.resolve_type_at(Some(concrete_off));
            if let Some(dt) = A2lDataType::from_dwarf_type(&resolved) {
                let enum_key = self.resolve_enum_key(ctx.dwarf, type_offset, expr);
                self.emit_leaf(LeafSpec {
                    role: ctx.role,
                    expr,
                    address,
                    datatype: dt,
                    dimensions: Vec::new(),
                    bit_mask: Some(bf.bit_mask),
                    enum_key,
                })?;
            } else {
                self.skipped_symbols += 1;
            }
            return Ok(());
        }

        // Composite (struct / union / class): recursively flatten members with cycle guard.
        if let Some(members) = ctx.dwarf.composite_members(Some(concrete_off)) {
            if members.is_empty() || !ctx.active_types.insert(concrete_off) {
                self.skipped_symbols += 1;
                return Ok(());
            }
            let members_owned = members.to_vec();
            let mut result = Ok(());
            for member in &members_owned {
                let Some(member_addr) = address.checked_add(member.byte_offset) else {
                    self.skipped_symbols += 1;
                    continue;
                };
                if member.name.is_empty() {
                    // Only recurse into anonymous nested structs/unions; skip unnamed bitfield
                    // padding (e.g. `uint32_t :31;`) and unnamed non-composite members so we
                    // never emit a bogus leaf with the parent struct's SYMBOL_LINK.
                    if member.bitfield.is_none()
                        && ctx.dwarf.composite_members(member.type_offset).is_some()
                    {
                        if let Err(err) = self.flatten_type(
                            ctx,
                            expr,
                            member_addr,
                            member.type_offset,
                            None,
                            depth + 1,
                        ) {
                            result = Err(err);
                            break;
                        }
                    } else {
                        self.skipped_symbols += 1;
                    }
                } else {
                    let member_expr = format!("{expr}.{}", member.name);
                    if let Err(err) = self.flatten_type(
                        ctx,
                        &member_expr,
                        member_addr,
                        member.type_offset,
                        member.bitfield,
                        depth + 1,
                    ) {
                        result = Err(err);
                        break;
                    }
                }
            }
            ctx.active_types.remove(&concrete_off);
            return result;
        }

        // Array: emit single block with MATRIX_DIM for 1D..3D scalar/pointer arrays;
        // expand arrays of structs, nested array DIEs, or >3D arrays element-by-element.
        if let Some((elem_off, dims_slice)) = ctx.dwarf.array_info(Some(concrete_off)) {
            let dims = dims_slice.to_vec();
            if dims.is_empty() || dims.contains(&0) {
                self.skipped_symbols += 1;
                return Ok(());
            }
            if !ctx.active_types.insert(concrete_off) {
                self.skipped_symbols += 1;
                return Ok(());
            }
            let mut result = Ok(());
            let elem_resolved = ctx.dwarf.resolve_type_at(elem_off);
            let is_direct_matrix = dims.len() <= 3
                && matches!(
                    elem_resolved,
                    ResolvedType::Scalar { .. } | ResolvedType::Pointer { .. }
                );
            if is_direct_matrix {
                if let Some(dt) = A2lDataType::from_dwarf_type(&elem_resolved) {
                    let enum_key = self.resolve_enum_key(ctx.dwarf, elem_off, expr);
                    result = self.emit_leaf(LeafSpec {
                        role: ctx.role,
                        expr,
                        address,
                        datatype: dt,
                        dimensions: dims,
                        bit_mask: None,
                        enum_key,
                    });
                } else {
                    self.skipped_symbols += 1;
                }
            } else if let Some(elem_size) = ctx.dwarf.type_byte_size_at(elem_off)
                && elem_size > 0
            {
                let mut stride = u64::from(elem_size);
                let mut overflow = false;
                for &d in &dims[1..] {
                    match stride.checked_mul(u64::from(d)) {
                        Some(v) => stride = v,
                        None => {
                            overflow = true;
                            break;
                        }
                    }
                }
                if overflow || stride == 0 {
                    self.skipped_symbols += 1;
                } else {
                    let count = (dims[0] as usize).min(self.options.max_array_expand);
                    if (dims[0] as usize) > self.options.max_array_expand {
                        self.skipped_symbols += (dims[0] as usize) - self.options.max_array_expand;
                    }
                    for idx in 0..count {
                        let Some(elem_addr) = stride
                            .checked_mul(idx as u64)
                            .and_then(|delta| u64::from(address).checked_add(delta))
                            .and_then(|v| u32::try_from(v).ok())
                        else {
                            self.skipped_symbols += 1;
                            continue;
                        };
                        let elem_expr = format!("{expr}[{idx}]");
                        let step_res = if dims.len() == 1 {
                            self.flatten_type(ctx, &elem_expr, elem_addr, elem_off, None, depth + 1)
                        } else {
                            self.expand_remaining_dims(
                                ctx,
                                &elem_expr,
                                elem_addr,
                                (elem_off, elem_size),
                                &dims[1..],
                                depth + 1,
                            )
                        };
                        if let Err(err) = step_res {
                            result = Err(err);
                            break;
                        }
                    }
                }
            } else {
                self.skipped_symbols += 1;
            }
            ctx.active_types.remove(&concrete_off);
            return result;
        }

        // Scalar or pointer leaf.
        let resolved = ctx.dwarf.resolve_type_at(Some(concrete_off));
        if let Some(dt) = A2lDataType::from_dwarf_type(&resolved) {
            let enum_key = self.resolve_enum_key(ctx.dwarf, type_offset, expr);
            self.emit_leaf(LeafSpec {
                role: ctx.role,
                expr,
                address,
                datatype: dt,
                dimensions: Vec::new(),
                bit_mask: None,
                enum_key,
            })?;
        } else {
            self.skipped_symbols += 1;
        }
        Ok(())
    }

    fn expand_remaining_dims(
        &mut self,
        ctx: &mut TraversalCtx<'_>,
        expr: &str,
        address: u32,
        elem: (Option<usize>, u32),
        dims: &[u32],
        depth: usize,
    ) -> Result<(), String> {
        self.check_traversal_budget()?;

        let (elem_off, elem_size) = elem;
        if depth > self.max_depth || dims.is_empty() {
            self.skipped_symbols += 1;
            return Ok(());
        }
        let elem_resolved = ctx.dwarf.resolve_type_at(elem_off);
        let is_direct_matrix = dims.len() <= 3
            && matches!(
                elem_resolved,
                ResolvedType::Scalar { .. } | ResolvedType::Pointer { .. }
            );
        if is_direct_matrix {
            if let Some(dt) = A2lDataType::from_dwarf_type(&elem_resolved) {
                let enum_key = self.resolve_enum_key(ctx.dwarf, elem_off, expr);
                self.emit_leaf(LeafSpec {
                    role: ctx.role,
                    expr,
                    address,
                    datatype: dt,
                    dimensions: dims.to_vec(),
                    bit_mask: None,
                    enum_key,
                })?;
            } else {
                self.skipped_symbols += 1;
            }
            return Ok(());
        }
        let mut stride = u64::from(elem_size);
        for &d in &dims[1..] {
            let Some(next) = stride.checked_mul(u64::from(d)) else {
                self.skipped_symbols += 1;
                return Ok(());
            };
            stride = next;
        }
        let count = (dims[0] as usize).min(self.options.max_array_expand);
        if (dims[0] as usize) > self.options.max_array_expand {
            self.skipped_symbols += (dims[0] as usize) - self.options.max_array_expand;
        }
        for idx in 0..count {
            let Some(elem_addr) = stride
                .checked_mul(idx as u64)
                .and_then(|delta| u64::from(address).checked_add(delta))
                .and_then(|v| u32::try_from(v).ok())
            else {
                self.skipped_symbols += 1;
                continue;
            };
            let next_expr = format!("{expr}[{idx}]");
            if dims.len() == 1 {
                self.flatten_type(ctx, &next_expr, elem_addr, elem_off, None, depth + 1)?;
            } else {
                self.expand_remaining_dims(
                    ctx,
                    &next_expr,
                    elem_addr,
                    elem,
                    &dims[1..],
                    depth + 1,
                )?;
            }
        }
        Ok(())
    }

    fn resolve_enum_key(
        &self,
        dwarf: &DwarfDebugInfo,
        type_offset: Option<usize>,
        expr: &str,
    ) -> Option<EnumTableKey> {
        if !self.options.emit_enum_vtabs {
            return None;
        }
        let info = dwarf.enum_info(type_offset)?;
        build_enum_table_key(&info, expr)
    }

    fn emit_leaf(&mut self, leaf: LeafSpec<'_>) -> Result<(), String> {
        let LeafSpec {
            role,
            expr,
            address,
            datatype,
            dimensions,
            bit_mask,
            enum_key,
        } = leaf;
        if !self.options.symbol_prefixes.is_empty()
            && !self
                .options
                .symbol_prefixes
                .iter()
                .any(|prefix| expr.starts_with(prefix.as_str()))
        {
            self.skipped_symbols += 1;
            return Ok(());
        }

        // First ELF wins for duplicate SYMBOL_LINK expressions.
        if !self.seen_symbol_links.insert(expr.to_string()) {
            return Ok(());
        }

        let kind = match role {
            SectionRole::Measurement => GeneratedBlockKind::Measurement,
            SectionRole::Characteristic => GeneratedBlockKind::Characteristic,
            SectionRole::Axis => {
                if dimensions.len() == 1 && bit_mask.is_none() {
                    GeneratedBlockKind::AxisPts
                } else {
                    GeneratedBlockKind::Characteristic
                }
            }
            SectionRole::Skip => return Ok(()),
        };

        if self.raw_blocks.len() >= self.max_total_blocks {
            return Err(format!(
                "A2L generation exceeded maximum block limit ({}); use --section or --symbol-prefix to narrow scope",
                self.max_total_blocks
            ));
        }

        self.raw_blocks.push(GeneratedBlock {
            kind,
            name: String::new(),
            symbol_link: expr.to_string(),
            address,
            datatype,
            dimensions,
            bit_mask,
            record_layout: None,
            enum_key,
            compu_method: None,
        });
        Ok(())
    }
}

struct LeafSpec<'a> {
    role: SectionRole,
    expr: &'a str,
    address: u32,
    datatype: A2lDataType,
    dimensions: Vec<u32>,
    bit_mask: Option<u64>,
    enum_key: Option<EnumTableKey>,
}

fn build_enum_table_key(info: &DwarfEnumInfo, expr: &str) -> Option<EnumTableKey> {
    if info.enumerators.is_empty() {
        return None;
    }
    let mut entries: Vec<(i128, String)> = info
        .enumerators
        .iter()
        .map(|e| (e.value, e.name.clone()))
        .collect();
    entries.sort();
    entries.dedup();
    let (base_name, display_name) = if !info.name.is_empty() {
        (info.name.clone(), info.name.clone())
    } else {
        (format!("ANON_{}", sanitize_ident(expr)), expr.to_string())
    };
    Some(EnumTableKey {
        base_name,
        display_name,
        entries,
    })
}

fn select_resolvable_base_expr(dwarf: &DwarfDebugInfo, var: &DwarfVariable) -> Option<String> {
    if !var.qualified_name.is_empty()
        && let Ok(sym) = dwarf.resolve_symbol(&var.qualified_name)
        && sym.address == var.address
    {
        return Some(var.qualified_name.clone());
    }
    if let Some(ref link) = var.linkage_name
        && !link.is_empty()
        && let Ok(sym) = dwarf.resolve_symbol(link)
        && sym.address == var.address
    {
        return Some(link.clone());
    }
    if !var.name.is_empty()
        && let Ok(sym) = dwarf.resolve_symbol(&var.name)
        && sym.address == var.address
    {
        return Some(var.name.clone());
    }
    None
}

fn find_containing_section(addr: u32, sections: &[Elf32Shdr]) -> Option<&Elf32Shdr> {
    let addr64 = u64::from(addr);
    sections.iter().find(|sh| {
        (sh.sh_flags & SHF_ALLOC) != 0
            && sh.sh_size > 0
            && addr64 >= u64::from(sh.sh_addr)
            && addr64 < u64::from(sh.sh_addr).saturating_add(u64::from(sh.sh_size))
    })
}

fn classify_address(
    addr: u32,
    sections: &[Elf32Shdr],
    options: &A2lGenerateOptions,
) -> SectionRole {
    let section = find_containing_section(addr, sections);

    if !options.include_sections.is_empty() {
        let Some(sh) = section else {
            return SectionRole::Skip;
        };
        if !options.include_sections.iter().any(|s| s == &sh.name) {
            return SectionRole::Skip;
        }
    }

    let Some(sh) = section else {
        return SectionRole::Measurement;
    };

    if options.axis_sections.iter().any(|s| s == &sh.name) {
        return SectionRole::Axis;
    }
    if options.cal_sections.iter().any(|s| s == &sh.name) {
        return SectionRole::Characteristic;
    }
    if (sh.sh_flags & SHF_EXECINSTR) != 0 {
        return SectionRole::Skip;
    }
    if (sh.sh_flags & SHF_WRITE) != 0 {
        SectionRole::Measurement
    } else {
        SectionRole::Characteristic
    }
}

fn build_memory_segments(
    elves: &[ParsedElfInput],
    linker_regions: &[MemoryRegion],
) -> Vec<A2lMemorySegment> {
    let mut used_names = BTreeSet::new();

    if !linker_regions.is_empty() {
        let mut sorted: Vec<&MemoryRegion> =
            linker_regions.iter().filter(|r| r.length > 0).collect();
        sorted.sort_by(|a, b| a.origin.cmp(&b.origin).then_with(|| a.name.cmp(&b.name)));
        return sorted
            .into_iter()
            .map(|r| {
                let is_ram = r.is_ram_like();
                let pos_attrs = r
                    .attributes
                    .split('!')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_exec = pos_attrs.contains('x');
                let prg_type = if is_ram {
                    "VARIABLES"
                } else if is_exec {
                    "CODE"
                } else {
                    "DATA"
                };
                let mem_type = if is_ram { "RAM" } else { "FLASH" };
                let base_name = sanitize_ident(&r.name);
                let name = allocate_unique_ident(&base_name, &mut used_names);
                A2lMemorySegment {
                    name,
                    prg_type: prg_type.to_string(),
                    mem_type: mem_type.to_string(),
                    address: r.origin,
                    size: r.length,
                }
            })
            .collect();
    }

    // Derive MEMORY_SEGMENTs from ELF32 PT_LOAD program headers.
    let mut phdr_entries: BTreeSet<(u64, u64, &'static str, &'static str)> = BTreeSet::new();
    for elf in elves {
        for ph in &elf.phdrs {
            if ph.p_type != PT_LOAD || ph.p_memsz == 0 {
                continue;
            }
            let is_write = (ph.p_flags & PF_W) != 0;
            let is_exec = (ph.p_flags & PF_X) != 0;
            let prg_type = if is_write {
                "VARIABLES"
            } else if is_exec {
                "CODE"
            } else {
                "DATA"
            };
            let mem_type = if is_write { "RAM" } else { "FLASH" };
            phdr_entries.insert((
                u64::from(ph.p_vaddr),
                u64::from(ph.p_memsz),
                prg_type,
                mem_type,
            ));
        }
    }

    if !phdr_entries.is_empty() {
        return phdr_entries
            .into_iter()
            .enumerate()
            .map(|(idx, (address, size, prg_type, mem_type))| {
                let name = allocate_unique_ident(&format!("SEG_{idx}"), &mut used_names);
                A2lMemorySegment {
                    name,
                    prg_type: prg_type.to_string(),
                    mem_type: mem_type.to_string(),
                    address,
                    size,
                }
            })
            .collect();
    }

    // Fallback: derive MEMORY_SEGMENTs from SHF_ALLOC sections when no PT_LOAD phdrs exist.
    let mut sec_entries: BTreeSet<(u64, u64, &'static str, &'static str, String)> = BTreeSet::new();
    for elf in elves {
        for sh in &elf.sections {
            if (sh.sh_flags & SHF_ALLOC) == 0 || sh.sh_size == 0 {
                continue;
            }
            let is_write = (sh.sh_flags & SHF_WRITE) != 0;
            let is_exec = (sh.sh_flags & SHF_EXECINSTR) != 0;
            let prg_type = if is_write {
                "VARIABLES"
            } else if is_exec {
                "CODE"
            } else {
                "DATA"
            };
            let mem_type = if is_write { "RAM" } else { "FLASH" };
            let raw_name = if sh.name.is_empty() {
                "SEC".to_string()
            } else {
                sh.name.trim_start_matches('.').to_ascii_uppercase()
            };
            sec_entries.insert((
                u64::from(sh.sh_addr),
                u64::from(sh.sh_size),
                prg_type,
                mem_type,
                raw_name,
            ));
        }
    }

    sec_entries
        .into_iter()
        .map(|(address, size, prg_type, mem_type, raw_name)| {
            let base = sanitize_ident(&raw_name);
            let name = allocate_unique_ident(&base, &mut used_names);
            A2lMemorySegment {
                name,
                prg_type: prg_type.to_string(),
                mem_type: mem_type.to_string(),
                address,
                size,
            }
        })
        .collect()
}

fn is_asap2_reserved_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "A2ML"
            | "A2ML_VERSION"
            | "ABSOLUTE"
            | "ALIGNMENT_BYTE"
            | "ALIGNMENT_FLOAT16_IEEE"
            | "ALIGNMENT_FLOAT32_IEEE"
            | "ALIGNMENT_FLOAT64_IEEE"
            | "ALIGNMENT_INT64"
            | "ALIGNMENT_LONG"
            | "ALIGNMENT_WORD"
            | "ANNOTATION"
            | "ARRAY_SIZE"
            | "ASAP2_VERSION"
            | "ASCII"
            | "AXIS_DESCR"
            | "AXIS_PTS"
            | "AXIS_PTS_X"
            | "AXIS_PTS_Y"
            | "AXIS_PTS_Z"
            | "A_INT64"
            | "A_UINT64"
            | "BIT_MASK"
            | "BLOB"
            | "BYTE_ORDER"
            | "CALIBRATION"
            | "CALIBRATION_ACCESS"
            | "CALIBRATION_VARIABLES"
            | "CHARACTERISTIC"
            | "CODE"
            | "COLUMN_DIR"
            | "COMPU_METHOD"
            | "COMPU_TAB"
            | "COMPU_TAB_REF"
            | "COMPU_VTAB"
            | "COMPU_VTAB_RANGE"
            | "CUBE_4"
            | "CUBE_5"
            | "CUBOID"
            | "CURVE"
            | "DATA"
            | "DEPENDENT_CHARACTERISTIC"
            | "DEPOSIT"
            | "DIFFERENCE"
            | "DIRECT"
            | "DISCRETE"
            | "DISPLAY_IDENTIFIER"
            | "ECU"
            | "ECU_ADDRESS"
            | "ECU_ADDRESS_EXTENSION"
            | "EEPROM"
            | "EXCLUDED_FROM_FLASH"
            | "EXTENDED_LIMITS"
            | "EXTERN"
            | "FIX_AXIS_PAR"
            | "FIX_AXIS_PAR_DIST"
            | "FIX_AXIS_PAR_LIST"
            | "FLASH"
            | "FLOAT16_IEEE"
            | "FLOAT32_IEEE"
            | "FLOAT64_IEEE"
            | "FNC_VALUES"
            | "FORM"
            | "FORMAT"
            | "FRAME"
            | "FUNCTION"
            | "GROUP"
            | "GUARD_RAILS"
            | "HEADER"
            | "IDENTICAL"
            | "IF_DATA"
            | "INDEX_DECR"
            | "INDEX_INCR"
            | "INSTANCE"
            | "INTERN"
            | "LINEAR"
            | "MAP"
            | "MATRIX_DIM"
            | "MAX_GRAD"
            | "MEASUREMENT"
            | "MEMORY_LAYOUT"
            | "MEMORY_SEGMENT"
            | "MOD_COMMON"
            | "MOD_PAR"
            | "MODULE"
            | "MONOTONOUS"
            | "MONOTONY"
            | "MON_DECREASE"
            | "MON_INCREASE"
            | "MSB_FIRST"
            | "MSB_FIRST_MSW_LAST"
            | "MSB_LAST"
            | "MSB_LAST_MSW_FIRST"
            | "NOT_IN_MCD_SYSTEM"
            | "NOT_MON"
            | "NO_CALIBRATION"
            | "NO_COMPU_METHOD"
            | "NO_INPUT_QUANTITY"
            | "NUMBER"
            | "OFFLINE_CALIBRATION"
            | "OFFLINE_DATA"
            | "PHYS_UNIT"
            | "PROJECT"
            | "RAM"
            | "RAT_FUNC"
            | "READ_ONLY"
            | "READ_WRITE"
            | "RECORD_LAYOUT"
            | "REF_MEMORY_SEGMENT"
            | "REGISTER"
            | "RESERVED"
            | "ROM"
            | "ROW_DIR"
            | "SBYTE"
            | "SERAM"
            | "SLONG"
            | "STEP_SIZE"
            | "STRICT_DECREASE"
            | "STRICT_INCREASE"
            | "STRICT_MON"
            | "STRUCTURE_COMPONENT"
            | "SWORD"
            | "SYMBOL_LINK"
            | "TAB_INTP"
            | "TAB_NOINTP"
            | "TAB_VERB"
            | "TRANSFORMER"
            | "TYPEDEF_AXIS"
            | "TYPEDEF_BLOB"
            | "TYPEDEF_CHARACTERISTIC"
            | "TYPEDEF_MEASUREMENT"
            | "TYPEDEF_STRUCTURE"
            | "UBYTE"
            | "ULONG"
            | "UNIT"
            | "USER_RIGHTS"
            | "UWORD"
            | "VALUE"
            | "VAL_BLK"
            | "VARIABLES"
            | "VARIANT_CODING"
            | "VERSION"
            | "VIRTUAL"
            | "VIRTUAL_CHARACTERISTIC"
    )
}

fn sanitize_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        return "SYM".to_string();
    }
    if out.as_bytes()[0].is_ascii_digit() || is_asap2_reserved_keyword(&out) {
        out.insert(0, '_');
    }
    out
}

fn allocate_unique_ident(base: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}_{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn escape_a2l_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

const fn datatype_limits(dt: A2lDataType) -> (&'static str, &'static str) {
    match dt {
        A2lDataType::Ubyte => ("0", "255"),
        A2lDataType::Sbyte => ("-128", "127"),
        A2lDataType::Uword => ("0", "65535"),
        A2lDataType::Sword => ("-32768", "32767"),
        A2lDataType::Ulong => ("0", "4294967295"),
        A2lDataType::Slong => ("-2147483648", "2147483647"),
        A2lDataType::AUint64 => ("0", "18446744073709551615"),
        A2lDataType::AInt64 => ("-9223372036854775808", "9223372036854775807"),
        A2lDataType::Float32Ieee => ("-3.40282347e+38", "3.40282347e+38"),
        A2lDataType::Float64Ieee => ("-1.7976931348623157e+308", "1.7976931348623157e+308"),
    }
}

struct RenderInput<'a> {
    options: &'a A2lGenerateOptions,
    memory_segments: &'a [A2lMemorySegment],
    layouts: &'a BTreeSet<(LayoutKind, A2lDataType)>,
    compu_vtabs: &'a [GeneratedCompuVtab],
    compu_methods: &'a [GeneratedCompuMethod],
    measurements: &'a [GeneratedBlock],
    characteristics: &'a [GeneratedBlock],
    axis_pts: &'a [GeneratedBlock],
}

fn render_a2l(input: &RenderInput<'_>) -> String {
    let RenderInput {
        options,
        memory_segments,
        layouts,
        compu_vtabs,
        compu_methods,
        measurements,
        characteristics,
        axis_pts,
    } = *input;
    let project = sanitize_ident(&options.project_name);
    let module = sanitize_ident(&options.module_name);

    let mut out = String::new();
    let _ = writeln!(out, "ASAP2_VERSION 1 71");
    let _ = writeln!(
        out,
        "/begin PROJECT {project} \"Generated by rustauto-a2l\""
    );
    let _ = writeln!(out, "  /begin HEADER \"\"");
    let _ = writeln!(out, "    VERSION \"1.0\"");
    let _ = writeln!(out, "  /end HEADER");
    let _ = writeln!(out);
    let _ = writeln!(out, "  /begin MODULE {module} \"\"");
    let _ = writeln!(out, "    /begin MOD_COMMON \"\"");
    let _ = writeln!(out, "      BYTE_ORDER MSB_LAST");
    let _ = writeln!(out, "      ALIGNMENT_BYTE 1");
    let _ = writeln!(out, "      ALIGNMENT_WORD 2");
    let _ = writeln!(out, "      ALIGNMENT_LONG 4");
    let _ = writeln!(out, "      ALIGNMENT_INT64 8");
    let _ = writeln!(out, "      ALIGNMENT_FLOAT32_IEEE 4");
    let _ = writeln!(out, "      ALIGNMENT_FLOAT64_IEEE 8");
    let _ = writeln!(out, "    /end MOD_COMMON");
    let _ = writeln!(out);

    let _ = writeln!(out, "    /begin MOD_PAR \"\"");
    for seg in memory_segments {
        let _ = writeln!(out, "      /begin MEMORY_SEGMENT");
        let _ = writeln!(out, "        {} \"\"", seg.name);
        let _ = writeln!(
            out,
            "        {} {} INTERN 0x{:08X} 0x{:08X} -1 -1 -1 -1 -1",
            seg.prg_type, seg.mem_type, seg.address, seg.size
        );
        let _ = writeln!(out, "      /end MEMORY_SEGMENT");
    }
    let _ = writeln!(out, "    /end MOD_PAR");

    for &(layout_kind, dt) in layouts {
        let layout_name = layout_kind.layout_name(dt);
        let _ = writeln!(out);
        let _ = writeln!(out, "    /begin RECORD_LAYOUT {layout_name}");
        match layout_kind {
            LayoutKind::Scalar => {
                let _ = writeln!(out, "      FNC_VALUES 1 {} COLUMN_DIR DIRECT", dt.as_str());
            }
            LayoutKind::Array => {
                let _ = writeln!(out, "      FNC_VALUES 1 {} ROW_DIR DIRECT", dt.as_str());
            }
            LayoutKind::Axis => {
                let _ = writeln!(out, "      AXIS_PTS_X 1 {} INDEX_INCR DIRECT", dt.as_str());
            }
        }
        let _ = writeln!(out, "    /end RECORD_LAYOUT");
    }

    for vtab in compu_vtabs {
        let escaped_desc = escape_a2l_string(&vtab.description);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "    /begin COMPU_VTAB {} \"{escaped_desc}\"",
            vtab.name
        );
        let _ = writeln!(out, "      TAB_VERB {}", vtab.entries.len());
        for (val, label) in &vtab.entries {
            let escaped_label = escape_a2l_string(label);
            let _ = writeln!(out, "      {val} \"{escaped_label}\"");
        }
        let _ = writeln!(out, "    /end COMPU_VTAB");
    }

    for cm in compu_methods {
        let escaped_desc = escape_a2l_string(&cm.description);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "    /begin COMPU_METHOD {} \"{escaped_desc}\"",
            cm.name
        );
        let _ = writeln!(out, "      TAB_VERB \"%6.0\" \"\"");
        let _ = writeln!(out, "      COMPU_TAB_REF {}", cm.vtab_name);
        let _ = writeln!(out, "    /end COMPU_METHOD");
    }

    for blk in measurements {
        let (lower, upper) = datatype_limits(blk.datatype);
        let escaped_sym = escape_a2l_string(&blk.symbol_link);
        let compu = blk.compu_method.as_deref().unwrap_or("NO_COMPU_METHOD");
        let _ = writeln!(out);
        let _ = writeln!(out, "    /begin MEASUREMENT {} \"{escaped_sym}\"", blk.name);
        let _ = writeln!(
            out,
            "      {} {compu} 0 0 {lower} {upper}",
            blk.datatype.as_str()
        );
        let _ = writeln!(out, "      ECU_ADDRESS 0x{:08X}", blk.address);
        if !blk.dimensions.is_empty() {
            let dims = blk
                .dimensions
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "      MATRIX_DIM {dims}");
        }
        if let Some(mask) = blk.bit_mask {
            let _ = writeln!(out, "      BIT_MASK 0x{mask:X}");
        }
        let _ = writeln!(out, "      SYMBOL_LINK \"{escaped_sym}\" 0");
        let _ = writeln!(out, "    /end MEASUREMENT");
    }

    for blk in characteristics {
        let (lower, upper) = datatype_limits(blk.datatype);
        let escaped_sym = escape_a2l_string(&blk.symbol_link);
        let char_type = if blk.dimensions.is_empty() {
            "VALUE"
        } else {
            "VAL_BLK"
        };
        let deposit = blk.record_layout.as_deref().unwrap_or("RL_SCALAR_ULONG");
        let compu = blk.compu_method.as_deref().unwrap_or("NO_COMPU_METHOD");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "    /begin CHARACTERISTIC {} \"{escaped_sym}\"",
            blk.name
        );
        let _ = writeln!(
            out,
            "      {char_type} 0x{:08X} {deposit} 0 {compu} {lower} {upper}",
            blk.address
        );
        if !blk.dimensions.is_empty() {
            let dims = blk
                .dimensions
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            let _ = writeln!(out, "      MATRIX_DIM {dims}");
        }
        if let Some(mask) = blk.bit_mask {
            let _ = writeln!(out, "      BIT_MASK 0x{mask:X}");
        }
        let _ = writeln!(out, "      SYMBOL_LINK \"{escaped_sym}\" 0");
        let _ = writeln!(out, "    /end CHARACTERISTIC");
    }

    for blk in axis_pts {
        let (lower, upper) = datatype_limits(blk.datatype);
        let escaped_sym = escape_a2l_string(&blk.symbol_link);
        let deposit = blk.record_layout.as_deref().unwrap_or("RL_AXIS_ULONG");
        let compu = blk.compu_method.as_deref().unwrap_or("NO_COMPU_METHOD");
        let max_pts = blk.dimensions.first().copied().unwrap_or(1);
        let _ = writeln!(out);
        let _ = writeln!(out, "    /begin AXIS_PTS {} \"{escaped_sym}\"", blk.name);
        let _ = writeln!(
            out,
            "      0x{:08X} NO_INPUT_QUANTITY {deposit} 0 {compu} {max_pts} {lower} {upper}",
            blk.address
        );
        let _ = writeln!(out, "      SYMBOL_LINK \"{escaped_sym}\" 0");
        let _ = writeln!(out, "    /end AXIS_PTS");
    }

    let _ = writeln!(out, "  /end MODULE");
    let _ = writeln!(out, "/end PROJECT");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::{A2lSyncOptions, sync_a2l_multi_elf};
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec, SectionSpec};
    use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC, PF_R, parse_linker_script_memory};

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
        buf.push(0x03);
        buf.extend_from_slice(&addr.to_le_bytes());
    }

    fn build_rich_elf(machine: u16) -> Vec<u8> {
        let mut abbrev = Vec::new();
        // 1: compile_unit
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        // 2: base_type (name, byte_size, encoding)
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        );
        // 3: structure_type (name, byte_size)
        push_abbrev(&mut abbrev, 3, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
        // 4: member (name, type, data_member_location)
        push_abbrev(
            &mut abbrev,
            4,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
        );
        // 5: bitfield member (name, type, bit_size, data_bit_offset)
        push_abbrev(
            &mut abbrev,
            5,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
        );
        // 6: array_type (type)
        push_abbrev(&mut abbrev, 6, 0x01, true, &[(0x49, 0x13)]);
        // 7: subrange_type (count)
        push_abbrev(&mut abbrev, 7, 0x21, false, &[(0x37, 0x0b)]);
        // 8: variable (name, type, location)
        push_abbrev(
            &mut abbrev,
            8,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "ecu.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        // uint16_t
        let u16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(0x07);

        // float
        let f32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "float");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x04);

        // uint32_t
        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x07);

        // struct Motor { uint16_t rpm; float torque; uint32_t fault:1; uint32_t mode:3; }
        let motor_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Motor");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(12);
        let s = push_str(&mut strtab, "rpm");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0);
        let s = push_str(&mut strtab, "torque");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&f32_off.to_le_bytes());
        cu.push(4);
        // bitfield fault: 1 bit at bit offset 64 (byte 8, bit 0)
        let s = push_str(&mut strtab, "fault");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(1);
        cu.push(64);
        // bitfield mode: 3 bits at bit offset 65 (byte 8, bit 1 -> mask 0xE)
        let s = push_str(&mut strtab, "mode");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(3);
        cu.push(65);
        cu.push(0);

        // uint16_t[2][3]
        let map_arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(2);
        push_uleb(&mut cu, 7);
        cu.push(3);
        cu.push(0);

        // float[4] (for axis)
        let axis_arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&f32_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(4);
        cu.push(0);

        // Motor[2] (array of structs)
        let motors_arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&motor_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(2);
        cu.push(0);

        // RAM variable: g_motor (struct) at 0x7000_0000
        let s = push_str(&mut strtab, "g_motor");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&motor_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0000);

        // RAM variable: g_motors[2] at 0x7000_0020
        let s = push_str(&mut strtab, "g_motors");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&motors_arr_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0020);

        // Flash calibration scalar: k_gain (f32) at 0x8000_1000 (.rodata)
        let s = push_str(&mut strtab, "k_gain");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&f32_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x8000_1000);

        // Flash calibration 2D array: k_map (u16[2][3]) at 0x8000_1010 (.rodata)
        let s = push_str(&mut strtab, "k_map");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&map_arr_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x8000_1010);

        // Axis 1D array in .axis at 0x8000_2000
        let s = push_str(&mut strtab, "k_rpm_axis");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&axis_arr_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x8000_2000);

        // Dead-stripped tombstone variable
        let s = push_str(&mut strtab, "g_dead_stripped");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_expr_addr(&mut cu, DWARF_TOMBSTONE_ADDR);

        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, machine);
        builder.add_phdr(ProgramHeaderSpec {
            p_flags: PF_R | PF_X,
            ..ProgramHeaderSpec::load_fill(0x8000_0000, 0x1000, 0x1000, 0)
        });
        builder.add_phdr(ProgramHeaderSpec {
            p_flags: PF_R,
            ..ProgramHeaderSpec::load_fill(0x8000_1000, 0x2000, 0x2000, 0)
        });
        builder.add_phdr(ProgramHeaderSpec {
            p_flags: PF_R | PF_W,
            ..ProgramHeaderSpec::load_fill(0x7000_0000, 0x100, 0x100, 0)
        });
        builder.add_text_section(".text", 0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &[0u8; 64]);
        builder.add_text_section(".rodata", 0x8000_1000, SHF_ALLOC, &[0u8; 64]);
        builder.add_text_section(".axis", 0x8000_2000, SHF_ALLOC, &[0u8; 64]);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 128]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        builder.build()
    }

    #[test]
    fn generates_valid_asap2_for_tricore_and_rh850_and_passes_roundtrip_check() {
        for machine in [EM_TRICORE, EM_V800] {
            let elf = build_rich_elf(machine);
            let opts = A2lGenerateOptions {
                axis_sections: vec![".axis".to_string()],
                ..A2lGenerateOptions::default()
            };

            let out1 = generate_a2l_str(&elf, &opts).unwrap();
            let out2 = generate_a2l_str(&elf, &opts).unwrap();
            assert_eq!(out1.content, out2.content);
            assert_eq!(out1.report, out2.report);

            // Structure assertions
            assert!(out1.content.starts_with("ASAP2_VERSION 1 71\n"));
            assert!(out1.content.contains("/begin MOD_COMMON"));
            assert!(out1.content.contains("/begin MOD_PAR"));
            assert!(out1.content.contains("/begin MEMORY_SEGMENT"));
            assert!(!out1.content.contains("/begin COMPU_METHOD NO_COMPU_METHOD"));
            assert!(out1.content.contains("NO_COMPU_METHOD"));
            assert!(
                !out1
                    .content
                    .contains("MATRIX_DIM 4\n      SYMBOL_LINK \"k_rpm_axis\"")
            );
            assert!(
                out1.content
                    .contains("/begin RECORD_LAYOUT RL_SCALAR_FLOAT32_IEEE")
            );
            assert!(out1.content.contains("/begin RECORD_LAYOUT RL_ARRAY_UWORD"));
            assert!(
                out1.content
                    .contains("/begin RECORD_LAYOUT RL_AXIS_FLOAT32_IEEE")
            );
            assert!(out1.content.contains("MATRIX_DIM 2 3"));
            assert!(out1.content.contains("BIT_MASK 0x1"));
            assert!(out1.content.contains("BIT_MASK 0xE"));
            assert!(out1.content.contains("SYMBOL_LINK \"g_motor.rpm\" 0"));
            assert!(
                out1.content
                    .contains("SYMBOL_LINK \"g_motors[1].torque\" 0")
            );
            assert!(out1.content.contains("SYMBOL_LINK \"k_gain\" 0"));
            assert!(out1.content.contains("SYMBOL_LINK \"k_map\" 0"));
            assert!(out1.content.contains("SYMBOL_LINK \"k_rpm_axis\" 0"));
            assert!(!out1.content.contains("g_dead_stripped"));

            // Counts: g_motor (4) + g_motors[2] (8) = 12 measurements;
            // k_gain + k_map = 2 characteristics; k_rpm_axis = 1 axis_pts.
            assert_eq!(out1.report.measurements, 12);
            assert_eq!(out1.report.characteristics, 2);
            assert_eq!(out1.report.axis_pts, 1);
            assert_eq!(out1.report.total_blocks, 15);
            assert_eq!(out1.report.record_layouts, 3);
            assert_eq!(out1.report.memory_segments, 3);
            assert_eq!(out1.report.dead_stripped_symbols, 1);

            // Round-trip verification through sync_a2l_multi_elf(--check) must pass with zero diagnostics!
            let check_opts = A2lSyncOptions {
                check_only: true,
                strict: true,
                validate_types: true,
                sync_types: false,
            };
            let checked = sync_a2l_multi_elf(&[&elf], &out1.content, &check_opts).unwrap();
            assert!(
                checked.report.diagnostics.is_empty(),
                "expected zero diagnostics on round-trip check, got: {:?}",
                checked.report.diagnostics
            );
            assert!(!checked.report.has_errors());
            assert_eq!(checked.report.total_blocks, 15);
            assert_eq!(checked.report.resolved_via_dwarf, 15);
        }
    }

    #[test]
    fn supports_linker_script_memory_segments_and_symbol_section_filters() {
        let elf = build_rich_elf(EM_TRICORE);
        let ld = r#"
            MEMORY {
                PFLASH (rx)  : ORIGIN = 0x80000000, LENGTH = 2M
                DSPR0  (rwx) : ORIGIN = 0x70000000, LENGTH = 240K
            }
        "#;
        let regions = parse_linker_script_memory(ld).unwrap();
        let opts = A2lGenerateOptions {
            include_sections: vec![".rodata".to_string()],
            symbol_prefixes: vec!["k_".to_string()],
            memory_regions: regions,
            ..A2lGenerateOptions::default()
        };

        let out = generate_a2l_str(&elf, &opts).unwrap();
        assert_eq!(out.report.memory_segments, 2);
        assert!(out.content.contains("PFLASH \"\""));
        assert!(out.content.contains("DSPR0 \"\""));
        assert_eq!(out.report.measurements, 0);
        assert_eq!(out.report.characteristics, 2);
        assert!(out.content.contains("SYMBOL_LINK \"k_gain\" 0"));
        assert!(out.content.contains("SYMBOL_LINK \"k_map\" 0"));
        assert!(!out.content.contains("g_motor"));
    }

    #[test]
    fn handles_cyclic_dwarf_type_graph_without_stack_overflow() {
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        push_abbrev(&mut abbrev, 2, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
        push_abbrev(
            &mut abbrev,
            3,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
        );
        push_abbrev(
            &mut abbrev,
            4,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "cycle.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        // Self-referential struct Cycle { struct Cycle self_ref; }
        let struct_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Cycle");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        let s = push_str(&mut strtab, "self_ref");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&struct_off.to_le_bytes());
        cu.push(0);
        cu.push(0);

        let s = push_str(&mut strtab, "g_cycle");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&struct_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0000);
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 16]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();

        let out = generate_a2l_str(&elf, &A2lGenerateOptions::default()).unwrap();
        assert_eq!(out.report.total_blocks, 0);
        assert!(out.report.skipped_symbols >= 1);
    }

    #[test]
    fn skips_unnamed_bitfield_padding_while_flattening_anonymous_nested_structs_and_passes_check() {
        let mut abbrev = Vec::new();
        // 1: compile_unit
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        // 2: base_type (name, byte_size, encoding)
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        );
        // 3: named structure_type (name, byte_size)
        push_abbrev(&mut abbrev, 3, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
        // 4: anonymous structure_type (byte_size only)
        push_abbrev(&mut abbrev, 4, 0x13, true, &[(0x0b, 0x0b)]);
        // 5: named member (name, type, data_member_location)
        push_abbrev(
            &mut abbrev,
            5,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
        );
        // 6: unnamed member (type, data_member_location) — for anonymous nested struct
        push_abbrev(&mut abbrev, 6, 0x0d, false, &[(0x49, 0x13), (0x38, 0x0b)]);
        // 7: named bitfield member (name, type, bit_size, data_bit_offset)
        push_abbrev(
            &mut abbrev,
            7,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
        );
        // 8: unnamed bitfield padding member (type, bit_size, data_bit_offset) — `uint32_t :31;`
        push_abbrev(
            &mut abbrev,
            8,
            0x0d,
            false,
            &[(0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
        );
        // 9: variable (name, type, location)
        push_abbrev(
            &mut abbrev,
            9,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "padded.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        let u16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(0x07);

        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x07);

        // Anonymous inner struct { uint16_t inner; }
        let anon_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 4);
        cu.push(4);
        let s = push_str(&mut strtab, "inner");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0);
        cu.push(0);

        // struct Padded { uint32_t flag: 1; uint32_t : 31; struct { uint16_t inner; }; }
        let padded_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Padded");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(8);
        // named bitfield flag: 1 bit at bit 0
        let s = push_str(&mut strtab, "flag");
        push_uleb(&mut cu, 7);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(1);
        cu.push(0);
        // unnamed bitfield padding: 31 bits at bit 1
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(31);
        cu.push(1);
        // unnamed anonymous struct member at byte offset 4
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&anon_off.to_le_bytes());
        cu.push(4);
        cu.push(0);

        let s = push_str(&mut strtab, "g_padded");
        push_uleb(&mut cu, 9);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&padded_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0000);
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 32]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();

        let out = generate_a2l_str(&elf, &A2lGenerateOptions::default()).unwrap();
        assert_eq!(out.report.total_blocks, 2);
        assert!(out.content.contains("SYMBOL_LINK \"g_padded.flag\" 0"));
        assert!(out.content.contains("SYMBOL_LINK \"g_padded.inner\" 0"));
        assert!(
            !out.content.contains("SYMBOL_LINK \"g_padded\" 0"),
            "unnamed bitfield padding must not emit parent struct SYMBOL_LINK:\n{}",
            out.content
        );

        let check_opts = A2lSyncOptions {
            check_only: true,
            strict: true,
            validate_types: true,
            sync_types: false,
        };
        let checked = sync_a2l_multi_elf(&[&elf], &out.content, &check_opts).unwrap();
        assert!(
            checked.report.diagnostics.is_empty(),
            "round-trip check failed: {:?}",
            checked.report.diagnostics
        );
    }

    #[test]
    fn enforces_max_total_blocks_on_exponential_dag_and_nested_arrays() {
        // Build a 20-level binary struct DAG (2^20 = 1,048,576 leaves) without cycles.
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        );
        push_abbrev(&mut abbrev, 3, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
        push_abbrev(
            &mut abbrev,
            4,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x38, 0x0b)],
        );
        push_abbrev(
            &mut abbrev,
            5,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        push_abbrev(&mut abbrev, 6, 0x01, true, &[(0x49, 0x13)]);
        push_abbrev(&mut abbrev, 7, 0x21, false, &[(0x37, 0x0b)]);
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "dag.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x07);

        let mut child_off = u32_off;
        for level in 0..20u32 {
            let off = hdr + cu.len() as u32;
            let s = push_str(&mut strtab, &format!("Dag{level}"));
            push_uleb(&mut cu, 3);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(8);
            for (field, byte_off) in [("a", 0u8), ("b", 4u8)] {
                let s = push_str(&mut strtab, field);
                push_uleb(&mut cu, 4);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.extend_from_slice(&child_off.to_le_bytes());
                cu.push(byte_off);
            }
            cu.push(0);
            child_off = off;
        }

        let s = push_str(&mut strtab, "g_dag");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&child_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0000);
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 64]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let dag_elf = builder.build();

        // 1. Emitted blocks exceed max_total_blocks -> fails fast instead of OOM/hang
        let opts = A2lGenerateOptions {
            max_depth: 32,
            max_total_blocks: 64,
            ..A2lGenerateOptions::default()
        };
        let err = generate_a2l_str(&dag_elf, &opts).unwrap_err();
        assert!(
            err.contains("maximum block limit (64)"),
            "unexpected error: {err}"
        );

        // 2. Filtered-out DAG (0 emitted blocks) hits traversal budget -> fails fast instead of hanging
        let filtered_opts = A2lGenerateOptions {
            max_depth: 32,
            max_total_blocks: 64,
            symbol_prefixes: vec!["no_match_".to_string()],
            ..A2lGenerateOptions::default()
        };
        let err_budget = generate_a2l_str(&dag_elf, &filtered_opts).unwrap_err();
        assert!(
            err_budget.contains("maximum DWARF traversal budget"),
            "unexpected error: {err_budget}"
        );

        // 3. Nested 4D array of structs/scalars (16*16*16 = 4096 blocks, each dim <= max_array_expand)
        let mut cu_arr = Vec::new();
        let s = push_str(&mut strtab, "nested_arr.c");
        push_uleb(&mut cu_arr, 1);
        cu_arr.extend_from_slice(&s.to_le_bytes());
        let u32_off2 = hdr + cu_arr.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu_arr, 2);
        cu_arr.extend_from_slice(&s.to_le_bytes());
        cu_arr.push(4);
        cu_arr.push(0x07);
        // 5D array [16][16][16][2][2] -> expands first two dims (16*16 = 256 3D leaves) > 64
        let arr_off = hdr + cu_arr.len() as u32;
        push_uleb(&mut cu_arr, 6);
        cu_arr.extend_from_slice(&u32_off2.to_le_bytes());
        for dim in [16u8, 16, 2, 2, 2] {
            push_uleb(&mut cu_arr, 7);
            cu_arr.push(dim);
        }
        cu_arr.push(0);
        let s = push_str(&mut strtab, "g_big_arr");
        push_uleb(&mut cu_arr, 5);
        cu_arr.extend_from_slice(&s.to_le_bytes());
        cu_arr.extend_from_slice(&arr_off.to_le_bytes());
        push_expr_addr(&mut cu_arr, 0x7000_0000);
        cu_arr.push(0);

        let mut debug_info_arr = Vec::new();
        let unit_len_arr = (2 + 4 + 1 + cu_arr.len()) as u32;
        debug_info_arr.extend_from_slice(&unit_len_arr.to_le_bytes());
        debug_info_arr.extend_from_slice(&4u16.to_le_bytes());
        debug_info_arr.extend_from_slice(&0u32.to_le_bytes());
        debug_info_arr.push(4);
        debug_info_arr.extend_from_slice(&cu_arr);

        let mut builder_arr = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder_arr.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 64]);
        builder_arr
            .add_section(SectionSpec::progbits(".debug_info", &debug_info_arr))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let arr_elf = builder_arr.build();

        let err_arr = generate_a2l_str(&arr_elf, &opts).unwrap_err();
        assert!(
            err_arr.contains("maximum block limit (64)"),
            "unexpected error: {err_arr}"
        );
    }

    #[test]
    fn sanitizes_asap2_reserved_keywords_and_passes_roundtrip_check() {
        assert_eq!(sanitize_ident("VALUE"), "_VALUE");
        assert_eq!(sanitize_ident("DATA"), "_DATA");
        assert_eq!(sanitize_ident("MEASUREMENT"), "_MEASUREMENT");
        assert_eq!(sanitize_ident("NO_COMPU_METHOD"), "_NO_COMPU_METHOD");
        assert_eq!(sanitize_ident("UBYTE"), "_UBYTE");
        assert_eq!(sanitize_ident("ECU"), "_ECU");
        assert_eq!(sanitize_ident("g_motor_rpm"), "g_motor_rpm");

        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        );
        push_abbrev(
            &mut abbrev,
            3,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "kw.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(0x07);

        for (idx, name) in ["VALUE", "DATA", "MEASUREMENT", "NO_COMPU_METHOD"]
            .iter()
            .enumerate()
        {
            let s = push_str(&mut strtab, name);
            push_uleb(&mut cu, 3);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&u32_off.to_le_bytes());
            push_expr_addr(&mut cu, 0x7000_0000 + (idx as u32) * 4);
        }
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 32]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();

        let out = generate_a2l_str(&elf, &A2lGenerateOptions::default()).unwrap();
        assert!(out.content.contains("/begin MEASUREMENT _VALUE \"VALUE\""));
        assert!(out.content.contains("/begin MEASUREMENT _DATA \"DATA\""));
        assert!(
            out.content
                .contains("/begin MEASUREMENT _MEASUREMENT \"MEASUREMENT\"")
        );
        assert!(
            out.content
                .contains("/begin MEASUREMENT _NO_COMPU_METHOD \"NO_COMPU_METHOD\"")
        );
        assert!(out.content.contains("SYMBOL_LINK \"VALUE\" 0"));

        let check_opts = A2lSyncOptions {
            check_only: true,
            strict: true,
            validate_types: true,
            sync_types: false,
        };
        let checked = sync_a2l_multi_elf(&[&elf], &out.content, &check_opts).unwrap();
        assert!(
            checked.report.diagnostics.is_empty(),
            "round-trip check failed: {:?}",
            checked.report.diagnostics
        );
    }

    fn push_sleb(buf: &mut Vec<u8>, mut val: i64) {
        loop {
            let byte = (val & 0x7f) as u8;
            val >>= 7;
            let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
            if done {
                buf.push(byte);
                break;
            }
            buf.push(byte | 0x80);
        }
    }

    #[test]
    fn generates_enum_compu_vtabs_for_scalars_bitfields_arrays_and_opt_out() {
        let mut abbrev = Vec::new();
        // 1: CU
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
        // 2: base type
        push_abbrev(
            &mut abbrev,
            2,
            0x24,
            false,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
        );
        // 3: named enum (name, byte_size, type) with children
        push_abbrev(
            &mut abbrev,
            3,
            0x04,
            true,
            &[(0x03, 0x0e), (0x0b, 0x0b), (0x49, 0x13)],
        );
        // 4: anonymous enum (byte_size, type) with children
        push_abbrev(&mut abbrev, 4, 0x04, true, &[(0x0b, 0x0b), (0x49, 0x13)]);
        // 5: enumerator (name, const_value: sdata)
        push_abbrev(&mut abbrev, 5, 0x28, false, &[(0x03, 0x0e), (0x1c, 0x0d)]);
        // 6: struct (name, byte_size) with children
        push_abbrev(&mut abbrev, 6, 0x13, true, &[(0x03, 0x0e), (0x0b, 0x0b)]);
        // 7: bitfield member (name, type, bit_size, data_bit_offset)
        push_abbrev(
            &mut abbrev,
            7,
            0x0d,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x0d, 0x0b), (0x6b, 0x0b)],
        );
        // 8: array (type) with children
        push_abbrev(&mut abbrev, 8, 0x01, true, &[(0x49, 0x13)]);
        // 9: subrange (count: data1)
        push_abbrev(&mut abbrev, 9, 0x21, false, &[(0x37, 0x0b)]);
        // 10: variable (name, type, location)
        push_abbrev(
            &mut abbrev,
            10,
            0x34,
            false,
            &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "ecu_enums.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        // Base types: uint8_t, int16_t
        let u8_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint8_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(1);
        cu.push(0x07);

        let i16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "int16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(0x05);

        // Named signed enum: EcuState with negative discriminant and escaped label
        let state_enum_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "EcuState");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.extend_from_slice(&i16_off.to_le_bytes());
        for (vname, val) in [("FAULT_\"CRIT\"\\0", -1i64), ("IDLE", 0), ("RUN", 1)] {
            let s = push_str(&mut strtab, vname);
            push_uleb(&mut cu, 5);
            cu.extend_from_slice(&s.to_le_bytes());
            push_sleb(&mut cu, val);
        }
        cu.push(0);

        // Anonymous C enum
        let anon_enum_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 4);
        cu.push(1);
        cu.extend_from_slice(&u8_off.to_le_bytes());
        for (vname, val) in [("OFF", 0i64), ("ON", 1)] {
            let s = push_str(&mut strtab, vname);
            push_uleb(&mut cu, 5);
            cu.extend_from_slice(&s.to_le_bytes());
            push_sleb(&mut cu, val);
        }
        cu.push(0);

        // Empty enum (0 enumerators -> must fall back to NO_COMPU_METHOD)
        let empty_enum_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "EmptyEnum");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(1);
        cu.extend_from_slice(&u8_off.to_le_bytes());
        cu.push(0);

        // Struct with enum bitfield
        let flags_struct_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Flags");
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        let s = push_str(&mut strtab, "state");
        push_uleb(&mut cu, 7);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&state_enum_off.to_le_bytes());
        cu.push(3); // bit_size
        cu.push(1); // data_bit_offset -> BIT_MASK 0xE
        cu.push(0);

        // 1D array of EcuState (for AXIS_PTS)
        let arr1d_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&state_enum_off.to_le_bytes());
        push_uleb(&mut cu, 9);
        cu.push(4);
        cu.push(0);

        // 2D array of EcuState (for MEASUREMENT matrix)
        let arr2d_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&state_enum_off.to_le_bytes());
        push_uleb(&mut cu, 9);
        cu.push(2);
        push_uleb(&mut cu, 9);
        cu.push(3);
        cu.push(0);

        // Variables:
        // - g_state (.data -> MEASUREMENT scalar enum)
        // - g_flags (.data -> MEASUREMENT bitfield enum)
        // - g_matrix (.data -> MEASUREMENT 2D array enum)
        // - g_anon (.data -> MEASUREMENT anonymous enum)
        // - g_empty (.data -> MEASUREMENT empty enum -> NO_COMPU_METHOD)
        // - k_default_state (.rodata -> CHARACTERISTIC scalar enum)
        // - k_state_axis (.axis -> AXIS_PTS 1D array enum)
        for (vname, ty_off, addr) in [
            ("g_state", state_enum_off, 0x7000_0000u32),
            ("g_flags", flags_struct_off, 0x7000_0004),
            ("g_matrix", arr2d_off, 0x7000_0010),
            ("g_anon", anon_enum_off, 0x7000_0020),
            ("g_empty", empty_enum_off, 0x7000_0024),
            ("k_default_state", state_enum_off, 0x8000_1000),
            ("k_state_axis", arr1d_off, 0x8000_2000),
        ] {
            let s = push_str(&mut strtab, vname);
            push_uleb(&mut cu, 10);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&ty_off.to_le_bytes());
            push_expr_addr(&mut cu, addr);
        }
        cu.push(0);

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text_section(".rodata", 0x8000_1000, SHF_ALLOC, &[0u8; 64]);
        builder.add_text_section(".axis", 0x8000_2000, SHF_ALLOC, &[0u8; 64]);
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 64]);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();

        let opts = A2lGenerateOptions {
            axis_sections: vec![".axis".to_string()],
            ..A2lGenerateOptions::default()
        };
        let out = generate_a2l_str(&elf, &opts).unwrap();

        // 2 unique non-empty enums: EcuState + ANON_g_anon
        assert_eq!(out.report.compu_vtabs, 2);
        assert_eq!(out.report.compu_methods, 2);
        let json = out.report.to_json_value();
        let json_obj = json.as_object().unwrap();
        assert_eq!(
            json_obj.get("compu_vtabs").and_then(|v| v.as_i64()),
            Some(2)
        );
        assert_eq!(
            json_obj.get("compu_methods").and_then(|v| v.as_i64()),
            Some(2)
        );

        // Verify COMPU_VTAB and COMPU_METHOD blocks
        assert!(
            out.content
                .contains("/begin COMPU_VTAB VTAB_EcuState \"EcuState\"")
        );
        assert!(out.content.contains("TAB_VERB 3"));
        assert!(out.content.contains("-1 \"FAULT_\\\"CRIT\\\"\\\\0\""));
        assert!(out.content.contains("0 \"IDLE\""));
        assert!(out.content.contains("1 \"RUN\""));
        assert!(
            out.content
                .contains("/begin COMPU_METHOD CM_EcuState \"EcuState\"")
        );
        assert!(out.content.contains("COMPU_TAB_REF VTAB_EcuState"));

        assert!(
            out.content
                .contains("/begin COMPU_VTAB VTAB_ANON_g_anon \"g_anon\"")
        );
        assert!(
            out.content
                .contains("/begin COMPU_METHOD CM_ANON_g_anon \"g_anon\"")
        );
        assert!(out.content.contains("COMPU_TAB_REF VTAB_ANON_g_anon"));

        // Verify references on MEASUREMENT (scalar, bitfield, 2D array), CHARACTERISTIC, AXIS_PTS
        assert!(out.content.contains("SWORD CM_EcuState 0 0 -32768 32767"));
        assert!(out.content.contains("UBYTE CM_ANON_g_anon 0 0 0 255"));
        assert!(out.content.contains("UBYTE NO_COMPU_METHOD 0 0 0 255")); // g_empty fallback
        assert!(
            out.content
                .contains("VALUE 0x80001000 RL_SCALAR_SWORD 0 CM_EcuState -32768 32767")
        );
        assert!(
            out.content.contains(
                "0x80002000 NO_INPUT_QUANTITY RL_AXIS_SWORD 0 CM_EcuState 4 -32768 32767"
            )
        );
        assert!(!out.content.contains("EmptyEnum"));

        // Round-trip --check passes with zero diagnostics
        let check_opts = A2lSyncOptions {
            check_only: true,
            strict: true,
            validate_types: true,
            sync_types: false,
        };
        let checked = sync_a2l_multi_elf(&[&elf], &out.content, &check_opts).unwrap();
        assert!(
            checked.report.diagnostics.is_empty(),
            "round-trip check failed: {:?}",
            checked.report.diagnostics
        );

        // Opt-out (--no-enum-vtabs): omits all COMPU_VTAB/COMPU_METHOD and uses NO_COMPU_METHOD
        let no_vtab_opts = A2lGenerateOptions {
            axis_sections: vec![".axis".to_string()],
            emit_enum_vtabs: false,
            ..A2lGenerateOptions::default()
        };
        let out_no_vtabs = generate_a2l_str(&elf, &no_vtab_opts).unwrap();
        assert_eq!(out_no_vtabs.report.compu_vtabs, 0);
        assert_eq!(out_no_vtabs.report.compu_methods, 0);
        assert!(!out_no_vtabs.content.contains("/begin COMPU_VTAB"));
        assert!(!out_no_vtabs.content.contains("/begin COMPU_METHOD"));
        assert!(!out_no_vtabs.content.contains("CM_EcuState"));
        assert!(out_no_vtabs.content.contains("NO_COMPU_METHOD"));
    }

    #[test]
    fn deduplicates_identical_enums_and_disambiguates_conflicting_names_deterministically() {
        let build_two_cu_elf = |reverse_cus: bool| -> Vec<u8> {
            let mut abbrev = Vec::new();
            push_abbrev(&mut abbrev, 1, 0x11, true, &[(0x03, 0x0e)]);
            push_abbrev(
                &mut abbrev,
                2,
                0x24,
                false,
                &[(0x03, 0x0e), (0x0b, 0x0b), (0x3e, 0x0b)],
            );
            push_abbrev(
                &mut abbrev,
                3,
                0x04,
                true,
                &[(0x03, 0x0e), (0x0b, 0x0b), (0x49, 0x13)],
            );
            push_abbrev(&mut abbrev, 4, 0x28, false, &[(0x03, 0x0e), (0x1c, 0x0f)]);
            push_abbrev(
                &mut abbrev,
                5,
                0x34,
                false,
                &[(0x03, 0x0e), (0x49, 0x13), (0x02, 0x18)],
            );
            abbrev.push(0);

            let mut strtab = vec![0u8];
            let make_cu = |strtab: &mut Vec<u8>,
                           cu_name: &str,
                           shared_var: &str,
                           shared_addr: u32,
                           status_var: &str,
                           status_addr: u32,
                           status_variants: &[(&str, u64)]|
             -> Vec<u8> {
                let mut cu = Vec::new();
                let hdr = 11u32;
                let s = push_str(strtab, cu_name);
                push_uleb(&mut cu, 1);
                cu.extend_from_slice(&s.to_le_bytes());

                let u8_off = hdr + cu.len() as u32;
                let s = push_str(strtab, "uint8_t");
                push_uleb(&mut cu, 2);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.push(1);
                cu.push(0x07);

                // Identical EcuState in both CUs
                let shared_off = hdr + cu.len() as u32;
                let s = push_str(strtab, "EcuState");
                push_uleb(&mut cu, 3);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.push(1);
                cu.extend_from_slice(&u8_off.to_le_bytes());
                for (vn, vv) in [("INIT", 0u64), ("ACTIVE", 1)] {
                    let s = push_str(strtab, vn);
                    push_uleb(&mut cu, 4);
                    cu.extend_from_slice(&s.to_le_bytes());
                    push_uleb(&mut cu, vv);
                }
                cu.push(0);

                // Conflicting Status enum (same name, different variants per CU)
                let status_off = hdr + cu.len() as u32;
                let s = push_str(strtab, "Status");
                push_uleb(&mut cu, 3);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.push(1);
                cu.extend_from_slice(&u8_off.to_le_bytes());
                for &(vn, vv) in status_variants {
                    let s = push_str(strtab, vn);
                    push_uleb(&mut cu, 4);
                    cu.extend_from_slice(&s.to_le_bytes());
                    push_uleb(&mut cu, vv);
                }
                cu.push(0);

                let s = push_str(strtab, shared_var);
                push_uleb(&mut cu, 5);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.extend_from_slice(&shared_off.to_le_bytes());
                push_expr_addr(&mut cu, shared_addr);

                let s = push_str(strtab, status_var);
                push_uleb(&mut cu, 5);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.extend_from_slice(&status_off.to_le_bytes());
                push_expr_addr(&mut cu, status_addr);

                cu.push(0);

                let mut unit = Vec::new();
                let unit_len = (2 + 4 + 1 + cu.len()) as u32;
                unit.extend_from_slice(&unit_len.to_le_bytes());
                unit.extend_from_slice(&4u16.to_le_bytes());
                unit.extend_from_slice(&0u32.to_le_bytes());
                unit.push(4);
                unit.extend_from_slice(&cu);
                unit
            };

            let cu1 = make_cu(
                &mut strtab,
                "cu1.c",
                "g_state_a",
                0x7000_0000,
                "g_status_a",
                0x7000_0004,
                &[("OK", 0), ("ERR", 1)],
            );
            let cu2 = make_cu(
                &mut strtab,
                "cu2.c",
                "g_state_b",
                0x7000_0008,
                "g_status_b",
                0x7000_000c,
                &[("IDLE", 0), ("BUSY", 1)],
            );

            let mut debug_info = Vec::new();
            if reverse_cus {
                debug_info.extend_from_slice(&cu2);
                debug_info.extend_from_slice(&cu1);
            } else {
                debug_info.extend_from_slice(&cu1);
                debug_info.extend_from_slice(&cu2);
            }

            let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 32]);
            builder
                .add_section(SectionSpec::progbits(".debug_info", &debug_info))
                .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
                .add_section(SectionSpec::progbits(".debug_str", &strtab));
            builder.build()
        };

        let elf_fwd = build_two_cu_elf(false);
        let elf_rev = build_two_cu_elf(true);

        let out_fwd = generate_a2l_str(&elf_fwd, &A2lGenerateOptions::default()).unwrap();
        let out_rev = generate_a2l_str(&elf_rev, &A2lGenerateOptions::default()).unwrap();

        // Bit-for-bit identical output regardless of CU ordering!
        assert_eq!(out_fwd.content, out_rev.content);
        assert_eq!(out_fwd.report, out_rev.report);

        // 1 deduplicated EcuState + 2 disambiguated Status tables = 3
        assert_eq!(out_fwd.report.compu_vtabs, 3);
        assert_eq!(out_fwd.report.compu_methods, 3);
        assert_eq!(
            out_fwd
                .content
                .matches("/begin COMPU_VTAB VTAB_EcuState ")
                .count(),
            1
        );
        assert_eq!(
            out_fwd
                .content
                .matches("/begin COMPU_METHOD CM_EcuState ")
                .count(),
            1
        );
        assert!(
            out_fwd
                .content
                .contains("/begin COMPU_VTAB VTAB_Status \"Status\"")
        );
        assert!(
            out_fwd
                .content
                .contains("/begin COMPU_VTAB VTAB_Status_2 \"Status\"")
        );
        assert!(
            out_fwd
                .content
                .contains("/begin COMPU_METHOD CM_Status \"Status\"")
        );
        assert!(
            out_fwd
                .content
                .contains("/begin COMPU_METHOD CM_Status_2 \"Status\"")
        );
    }
}
