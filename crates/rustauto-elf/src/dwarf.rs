//! Zero-dependency DWARF v4 and v5 debug information parser for little-endian ELF32 binaries.
//!
//! Parses `.debug_info`, `.debug_abbrev`, `.debug_str`, and `.debug_line_str` sections
//! emitted for TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) targets to resolve global/static
//! variable addresses, scalar types, pointers, struct/union member byte offsets, array
//! dimensions, and bitfield masks while ignoring `0xffffffff` dead-relocation tombstones.

use crate::{
    Elf32Header, Elf32Shdr, parse_elf32, parse_elf32_sections, read_cstr_bytes, read_u16_le,
    read_u32_le,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Dead-relocation tombstone emitted by `-z dead-reloc-in-nonalloc=.debug_info=0xffffffff`.
pub const DWARF_TOMBSTONE_ADDR: u32 = 0xffff_ffff;

// DWARF v5 unit types
const DW_UT_COMPILE: u8 = 0x01;
const DW_UT_TYPE: u8 = 0x02;
const DW_UT_PARTIAL: u8 = 0x03;
const DW_UT_SKELETON: u8 = 0x04;
const DW_UT_SPLIT_COMPILE: u8 = 0x05;
const DW_UT_SPLIT_TYPE: u8 = 0x06;

// DWARF tags
const DW_TAG_ARRAY_TYPE: u64 = 0x01;
const DW_TAG_CLASS_TYPE: u64 = 0x02;
const DW_TAG_ENUMERATION_TYPE: u64 = 0x04;
const DW_TAG_MEMBER: u64 = 0x0d;
const DW_TAG_POINTER_TYPE: u64 = 0x0f;
const DW_TAG_COMPILE_UNIT: u64 = 0x11;
const DW_TAG_STRUCTURE_TYPE: u64 = 0x13;
const DW_TAG_TYPEDEF: u64 = 0x16;
const DW_TAG_UNION_TYPE: u64 = 0x17;
const DW_TAG_SUBRANGE_TYPE: u64 = 0x21;
const DW_TAG_BASE_TYPE: u64 = 0x24;
const DW_TAG_CONST_TYPE: u64 = 0x26;
const DW_TAG_ENUMERATOR: u64 = 0x28;
const DW_TAG_SUBPROGRAM: u64 = 0x2e;
const DW_TAG_VARIABLE: u64 = 0x34;
const DW_TAG_VOLATILE_TYPE: u64 = 0x35;
const DW_TAG_RESTRICT_TYPE: u64 = 0x37;
const DW_TAG_NAMESPACE: u64 = 0x39;
const DW_TAG_PARTIAL_UNIT: u64 = 0x3c;
const DW_TAG_MODULE: u64 = 0x1e;
const DW_TAG_ATOMIC_TYPE: u64 = 0x47;

// DWARF attributes
const DW_AT_LOCATION: u64 = 0x02;
const DW_AT_NAME: u64 = 0x03;
const DW_AT_BYTE_SIZE: u64 = 0x0b;
const DW_AT_BIT_OFFSET: u64 = 0x0c;
const DW_AT_BIT_SIZE: u64 = 0x0d;
const DW_AT_LOW_PC: u64 = 0x11;
const DW_AT_HIGH_PC: u64 = 0x12;
const DW_AT_COMP_DIR: u64 = 0x1b;
const DW_AT_CONST_VALUE: u64 = 0x1c;
const DW_AT_LOWER_BOUND: u64 = 0x22;
const DW_AT_UPPER_BOUND: u64 = 0x2f;
const DW_AT_ABSTRACT_ORIGIN: u64 = 0x31;
const DW_AT_COUNT: u64 = 0x37;
const DW_AT_DATA_MEMBER_LOCATION: u64 = 0x38;
const DW_AT_DECLARATION: u64 = 0x3c;
const DW_AT_ENCODING: u64 = 0x3e;
const DW_AT_SPECIFICATION: u64 = 0x47;
const DW_AT_TYPE: u64 = 0x49;
const DW_AT_RANGES: u64 = 0x55;
const DW_AT_DATA_BIT_OFFSET: u64 = 0x6b;
const DW_AT_LINKAGE_NAME: u64 = 0x6e;
const DW_AT_MIPS_LINKAGE_NAME: u64 = 0x2007;

// DWARF v5 range list entry kinds
const DW_RLE_END_OF_LIST: u8 = 0x00;
const DW_RLE_BASE_ADDRESS: u8 = 0x05;
const DW_RLE_START_END: u8 = 0x06;
const DW_RLE_START_LENGTH: u8 = 0x07;
const DW_RLE_OFFSET_PAIR: u8 = 0x04;

// DWARF forms
const DW_FORM_ADDR: u64 = 0x01;
const DW_FORM_BLOCK2: u64 = 0x03;
const DW_FORM_BLOCK4: u64 = 0x04;
const DW_FORM_DATA2: u64 = 0x05;
const DW_FORM_DATA4: u64 = 0x06;
const DW_FORM_DATA8: u64 = 0x07;
const DW_FORM_STRING: u64 = 0x08;
const DW_FORM_BLOCK: u64 = 0x09;
const DW_FORM_BLOCK1: u64 = 0x0a;
const DW_FORM_DATA1: u64 = 0x0b;
const DW_FORM_FLAG: u64 = 0x0c;
const DW_FORM_SDATA: u64 = 0x0d;
const DW_FORM_STRP: u64 = 0x0e;
const DW_FORM_UDATA: u64 = 0x0f;
const DW_FORM_REF_ADDR: u64 = 0x10;
const DW_FORM_REF1: u64 = 0x11;
const DW_FORM_REF2: u64 = 0x12;
const DW_FORM_REF4: u64 = 0x13;
const DW_FORM_REF8: u64 = 0x14;
const DW_FORM_REF_UDATA: u64 = 0x15;
const DW_FORM_INDIRECT: u64 = 0x16;
const DW_FORM_SEC_OFFSET: u64 = 0x17;
const DW_FORM_EXPRLOC: u64 = 0x18;
const DW_FORM_FLAG_PRESENT: u64 = 0x19;
const DW_FORM_STRX: u64 = 0x1a;
const DW_FORM_ADDRX: u64 = 0x1b;
const DW_FORM_REF_SUP4: u64 = 0x1c;
const DW_FORM_STRP_SUP: u64 = 0x1d;
const DW_FORM_DATA16: u64 = 0x1e;
const DW_FORM_LINE_STRP: u64 = 0x1f;
const DW_FORM_REF_SIG8: u64 = 0x20;
const DW_FORM_IMPLICIT_CONST: u64 = 0x21;
const DW_FORM_LOCLISTX: u64 = 0x22;
const DW_FORM_RNGLISTX: u64 = 0x23;
const DW_FORM_REF_SUP8: u64 = 0x24;
const DW_FORM_STRX1: u64 = 0x25;
const DW_FORM_STRX2: u64 = 0x26;
const DW_FORM_STRX3: u64 = 0x27;
const DW_FORM_STRX4: u64 = 0x28;
const DW_FORM_ADDRX1: u64 = 0x29;
const DW_FORM_ADDRX2: u64 = 0x2a;
const DW_FORM_ADDRX3: u64 = 0x2b;
const DW_FORM_ADDRX4: u64 = 0x2c;

// DWARF base type encodings
const DW_ATE_ADDRESS: u64 = 0x01;
const DW_ATE_BOOLEAN: u64 = 0x02;
const DW_ATE_FLOAT: u64 = 0x04;
const DW_ATE_SIGNED: u64 = 0x05;
const DW_ATE_SIGNED_CHAR: u64 = 0x06;
const DW_ATE_UNSIGNED: u64 = 0x07;
const DW_ATE_UNSIGNED_CHAR: u64 = 0x08;
const DW_ATE_UTF: u64 = 0x10;

// DWARF location expression opcodes
const DW_OP_ADDR: u8 = 0x03;
const DW_OP_PLUS_UCONST: u8 = 0x23;

const MAX_TYPE_DEPTH: usize = 64;
const MAX_DIE_DEPTH: usize = 256;
const MAX_ATTRS_PER_ABBREV: usize = 256;
const MAX_ABBREV_DECLS_PER_TABLE: usize = 65_536;
const MAX_TOTAL_ABBREV_DECLS: usize = 262_144;
const MAX_TOTAL_DIES: usize = 1_000_000;
// Bounds materialized DIE attributes retained in `raw_dies`.
const MAX_TOTAL_DIE_ATTRS: usize = 4_000_000;

#[derive(Debug, Clone, Copy)]
struct DwarfLimits {
    max_die_depth: usize,
    max_attrs_per_abbrev: usize,
    max_abbrev_decls_per_table: usize,
    max_total_abbrev_decls: usize,
    max_total_dies: usize,
    max_total_die_attrs: usize,
}

const DEFAULT_DWARF_LIMITS: DwarfLimits = DwarfLimits {
    max_die_depth: MAX_DIE_DEPTH,
    max_attrs_per_abbrev: MAX_ATTRS_PER_ABBREV,
    max_abbrev_decls_per_table: MAX_ABBREV_DECLS_PER_TABLE,
    max_total_abbrev_decls: MAX_TOTAL_ABBREV_DECLS,
    max_total_dies: MAX_TOTAL_DIES,
    max_total_die_attrs: MAX_TOTAL_DIE_ATTRS,
};

/// Base scalar encoding decoded from `DW_AT_encoding`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarEncoding {
    Boolean,
    Signed,
    Unsigned,
    Float,
    Address,
    Unknown(u64),
}

/// Bitfield placement metadata for a struct/union member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitfieldInfo {
    /// Width of the bitfield in bits (`DW_AT_bit_size`).
    pub bit_size: u32,
    /// Bit shift from the least-significant bit of the storage unit (little-endian).
    pub bit_shift: u32,
    /// Bit mask in the storage unit (`((1 << bit_size) - 1) << bit_shift`).
    pub bit_mask: u64,
}

/// Member of a `DW_TAG_structure_type`, `DW_TAG_union_type`, or `DW_TAG_class_type`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwarfMember {
    pub name: String,
    pub byte_offset: u32,
    pub type_offset: Option<usize>,
    pub bitfield: Option<BitfieldInfo>,
}

/// Single enumerator entry parsed from a `DW_TAG_enumerator` child DIE.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DwarfEnumerator {
    pub name: String,
    pub value: i128,
}

/// Enum type metadata parsed from a `DW_TAG_enumeration_type` DIE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwarfEnumInfo {
    pub name: String,
    pub byte_size: u32,
    pub encoding: ScalarEncoding,
    pub enumerators: Vec<DwarfEnumerator>,
}

/// Resolved DWARF type representation for a variable, member, or array element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedType {
    Scalar {
        name: String,
        byte_size: u32,
        encoding: ScalarEncoding,
    },
    Pointer {
        byte_size: u32,
    },
    Array {
        element: Box<ResolvedType>,
        dimensions: Vec<u32>,
        element_byte_size: u32,
    },
    Struct {
        name: String,
        byte_size: u32,
        is_union: bool,
    },
    Unknown,
}

impl ResolvedType {
    /// Byte size of this type, if known.
    #[must_use]
    pub fn byte_size(&self) -> Option<u32> {
        match self {
            Self::Scalar { byte_size, .. }
            | Self::Pointer { byte_size }
            | Self::Struct { byte_size, .. } => Some(*byte_size),
            Self::Array {
                dimensions,
                element_byte_size,
                ..
            } => {
                let mut total = u64::from(*element_byte_size);
                for &dim in dimensions {
                    total = total.checked_mul(u64::from(dim))?;
                }
                u32::try_from(total).ok()
            }
            Self::Unknown => None,
        }
    }
}

/// Resolved variable or member expression with final ECU address and DWARF type info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSymbol {
    pub address: u32,
    pub resolved_type: ResolvedType,
    pub bitfield: Option<BitfieldInfo>,
}

/// Outcome of resolving a non-zero byte offset relative to a base DWARF symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OffsetResolveOutcome {
    /// Unambiguously resolved to a DWARF member or array element at the requested byte offset.
    Resolved {
        resolved_type: ResolvedType,
        bitfield: Option<BitfieldInfo>,
    },
    /// The byte offset could not be unambiguously mapped to a single DWARF member or element.
    Ambiguous(String),
}

/// Global/static variable entry parsed from DWARF `.debug_info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwarfVariable {
    pub name: String,
    pub qualified_name: String,
    pub linkage_name: Option<String>,
    pub address: u32,
    pub type_offset: Option<usize>,
}

/// Compile unit metadata parsed from a `DW_TAG_compile_unit` or `DW_TAG_partial_unit` DIE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DwarfCompileUnit {
    pub name: String,
    pub comp_dir: Option<String>,
    pub file_path: String,
    pub ranges: Vec<(u32, u32)>,
}

/// Errors produced when resolving a symbol expression against DWARF debug info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DwarfResolveError {
    NotFound(String),
    Tombstone {
        symbol: String,
    },
    InvalidExpression {
        expr: String,
        reason: String,
    },
    MemberNotFound {
        expr: String,
        parent_type: String,
        member: String,
    },
    IndexOutOfBounds {
        expr: String,
        index: u32,
        len: u32,
    },
    AddressOverflow {
        expr: String,
    },
}

impl fmt::Display for DwarfResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(sym) => write!(f, "symbol '{sym}' not found in DWARF debug info"),
            Self::Tombstone { symbol } => write!(
                f,
                "symbol '{symbol}' was dead-stripped (DWARF tombstone 0x{DWARF_TOMBSTONE_ADDR:08x})"
            ),
            Self::InvalidExpression { expr, reason } => {
                write!(f, "invalid symbol expression '{expr}': {reason}")
            }
            Self::MemberNotFound {
                expr,
                parent_type,
                member,
            } => write!(
                f,
                "member '{member}' not found on type '{parent_type}' while resolving '{expr}'"
            ),
            Self::IndexOutOfBounds { expr, index, len } => write!(
                f,
                "array index {index} out of bounds (length {len}) while resolving '{expr}'"
            ),
            Self::AddressOverflow { expr } => {
                write!(f, "32-bit address overflow while resolving '{expr}'")
            }
        }
    }
}

#[derive(Debug, Clone)]
struct AbbrevAttr {
    name: u64,
    form: u64,
    implicit_const: i64,
    is_consumed: bool,
}

#[derive(Debug, Clone)]
struct AbbrevDecl {
    tag: u64,
    has_children: bool,
    is_consumed_tag: bool,
    attrs: Vec<AbbrevAttr>,
}

const fn is_consumed_tag(tag: u64) -> bool {
    matches!(
        tag,
        DW_TAG_ARRAY_TYPE
            | DW_TAG_CLASS_TYPE
            | DW_TAG_COMPILE_UNIT
            | DW_TAG_ENUMERATION_TYPE
            | DW_TAG_ENUMERATOR
            | DW_TAG_MEMBER
            | DW_TAG_POINTER_TYPE
            | DW_TAG_STRUCTURE_TYPE
            | DW_TAG_TYPEDEF
            | DW_TAG_UNION_TYPE
            | DW_TAG_SUBPROGRAM
            | DW_TAG_SUBRANGE_TYPE
            | DW_TAG_BASE_TYPE
            | DW_TAG_CONST_TYPE
            | DW_TAG_VARIABLE
            | DW_TAG_VOLATILE_TYPE
            | DW_TAG_RESTRICT_TYPE
            | DW_TAG_NAMESPACE
            | DW_TAG_MODULE
            | DW_TAG_PARTIAL_UNIT
            | DW_TAG_ATOMIC_TYPE
    )
}

const fn is_consumed_attr(name: u64) -> bool {
    matches!(
        name,
        DW_AT_LOCATION
            | DW_AT_NAME
            | DW_AT_BYTE_SIZE
            | DW_AT_BIT_OFFSET
            | DW_AT_BIT_SIZE
            | DW_AT_LOW_PC
            | DW_AT_HIGH_PC
            | DW_AT_COMP_DIR
            | DW_AT_CONST_VALUE
            | DW_AT_LOWER_BOUND
            | DW_AT_UPPER_BOUND
            | DW_AT_ABSTRACT_ORIGIN
            | DW_AT_COUNT
            | DW_AT_DATA_MEMBER_LOCATION
            | DW_AT_DECLARATION
            | DW_AT_ENCODING
            | DW_AT_SPECIFICATION
            | DW_AT_TYPE
            | DW_AT_RANGES
            | DW_AT_DATA_BIT_OFFSET
            | DW_AT_LINKAGE_NAME
            | DW_AT_MIPS_LINKAGE_NAME
    )
}

#[derive(Debug, Clone, Copy)]
enum AttrValue<'a> {
    Address(u64),
    Unsigned(u64),
    Signed(i64),
    String(&'a [u8]),
    Block(&'a [u8]),
    DieRef(usize),
    Flag(bool),
    Skip,
}

#[derive(Debug, Clone)]
struct RawDie<'a> {
    offset: usize,
    tag: u64,
    address_size: u8,
    version: u16,
    attrs: Box<[(u64, AttrValue<'a>)]>,
    children: Vec<usize>,
}

impl<'a> RawDie<'a> {
    fn get_attr(&self, attr_name: u64) -> Option<&AttrValue<'a>> {
        self.attrs
            .iter()
            .find(|(k, _)| *k == attr_name)
            .map(|(_, v)| v)
    }

    fn attr_str_bytes(&self, attr_name: u64) -> Option<&'a [u8]> {
        match self.get_attr(attr_name) {
            Some(AttrValue::String(s)) => Some(*s),
            _ => None,
        }
    }

    fn attr_string(&self, attr_name: u64) -> Option<String> {
        self.attr_str_bytes(attr_name)
            .map(|s| String::from_utf8_lossy(s).into_owned())
    }

    fn attr_u64(&self, attr_name: u64) -> Option<u64> {
        match self.get_attr(attr_name) {
            Some(AttrValue::Unsigned(v)) | Some(AttrValue::Address(v)) => Some(*v),
            Some(AttrValue::Signed(v)) if *v >= 0 => Some(*v as u64),
            _ => None,
        }
    }

    fn attr_addr(&self, attr_name: u64) -> Option<u32> {
        match self.get_attr(attr_name) {
            Some(AttrValue::Address(v)) | Some(AttrValue::Unsigned(v)) => u32::try_from(*v).ok(),
            _ => None,
        }
    }

    fn attr_high_pc(&self, low_pc: u32) -> Option<u32> {
        match self.get_attr(DW_AT_HIGH_PC)? {
            AttrValue::Address(abs) => u32::try_from(*abs).ok(),
            AttrValue::Unsigned(len) => u32::try_from(u64::from(low_pc).saturating_add(*len)).ok(),
            AttrValue::Signed(len) if *len >= 0 => {
                u32::try_from(u64::from(low_pc).saturating_add(*len as u64)).ok()
            }
            _ => None,
        }
    }

    fn attr_i64(&self, attr_name: u64) -> Option<i64> {
        match self.get_attr(attr_name) {
            Some(AttrValue::Signed(v)) => Some(*v),
            Some(AttrValue::Unsigned(v)) => i64::try_from(*v).ok(),
            _ => None,
        }
    }

    fn attr_ref(&self, attr_name: u64) -> Option<usize> {
        match self.get_attr(attr_name) {
            Some(AttrValue::DieRef(off)) => Some(*off),
            _ => None,
        }
    }

    fn attr_flag(&self, attr_name: u64) -> bool {
        matches!(self.get_attr(attr_name), Some(AttrValue::Flag(true)))
    }
}

#[derive(Debug, Clone)]
enum TypeNode {
    Base {
        name: String,
        byte_size: u32,
        encoding: ScalarEncoding,
    },
    Pointer {
        byte_size: u32,
    },
    Qualifier {
        target: Option<usize>,
        typedef_name: Option<String>,
    },
    Enum {
        name: String,
        byte_size: u32,
        encoding: Option<ScalarEncoding>,
        underlying: Option<usize>,
        enumerators: Vec<DwarfEnumerator>,
    },
    Composite {
        name: String,
        byte_size: u32,
        is_union: bool,
        members: Vec<DwarfMember>,
    },
    Array {
        element: Option<usize>,
        dimensions: Vec<u32>,
    },
}

#[derive(Debug, Clone)]
struct ResolvedLocation {
    trimmed: String,
    address: u64,
    cur_type: Option<usize>,
    pending_array_dims: Option<(Option<usize>, Vec<u32>)>,
    active_bitfield: Option<BitfieldInfo>,
}

/// Parsed DWARF v4/v5 debug database for an ELF32 binary.
#[derive(Debug, Clone, Default)]
pub struct DwarfDebugInfo {
    has_debug_info: bool,
    e_machine: u16,
    units_parsed: usize,
    types: BTreeMap<usize, TypeNode>,
    variables: Vec<DwarfVariable>,
    by_linkage: BTreeMap<String, usize>,
    by_qualified: BTreeMap<String, usize>,
    by_name: BTreeMap<String, usize>,
    tombstones: BTreeSet<String>,
    compile_units: Vec<DwarfCompileUnit>,
    cu_by_linkage: BTreeMap<String, usize>,
    cu_by_name: BTreeMap<String, usize>,
    cu_addr_ranges: Vec<(u32, u32, usize)>,
    tombstone_vars: BTreeSet<String>,
}

impl DwarfDebugInfo {
    /// Parse DWARF v4/v5 sections from a raw little-endian ELF32 buffer.
    ///
    /// If the ELF32 binary contains no `.debug_info` section, returns an empty
    /// `DwarfDebugInfo` with `has_debug_info() == false` so callers can fall back
    /// cleanly to `.symtab`.
    pub fn parse_elf32(bytes: &[u8]) -> Result<Self, String> {
        let (hdr, _) = parse_elf32(bytes)?;
        let sections = parse_elf32_sections(bytes, &hdr)?;
        Self::parse_from_sections(bytes, &hdr, &sections)
    }

    /// Parse DWARF v4/v5 sections from already-parsed ELF32 header and section headers.
    pub fn parse_from_sections(
        bytes: &[u8],
        hdr: &Elf32Header,
        sections: &[Elf32Shdr],
    ) -> Result<Self, String> {
        let Some(debug_info) = find_section_data(bytes, sections, ".debug_info")? else {
            return Ok(Self {
                has_debug_info: false,
                e_machine: hdr.e_machine,
                ..Self::default()
            });
        };
        let debug_abbrev = find_section_data(bytes, sections, ".debug_abbrev")?
            .ok_or_else(|| "ELF32 contains .debug_info but is missing .debug_abbrev".to_string())?;
        let debug_str = find_section_data(bytes, sections, ".debug_str")?.unwrap_or(&[]);
        let debug_line_str = find_section_data(bytes, sections, ".debug_line_str")?.unwrap_or(&[]);
        let debug_ranges = find_section_data(bytes, sections, ".debug_ranges")?.unwrap_or(&[]);
        let debug_rnglists = find_section_data(bytes, sections, ".debug_rnglists")?.unwrap_or(&[]);

        let mut db = Self {
            has_debug_info: true,
            e_machine: hdr.e_machine,
            ..Self::default()
        };
        db.parse_debug_info(
            debug_info,
            debug_abbrev,
            debug_str,
            debug_line_str,
            debug_ranges,
            debug_rnglists,
        )?;
        Ok(db)
    }

    /// Returns `true` if the ELF32 binary had a `.debug_info` section.
    #[must_use]
    pub fn has_debug_info(&self) -> bool {
        self.has_debug_info
    }

    /// ELF32 `e_machine` value (`EM_TRICORE` = 44, `EM_V800` = 36).
    #[must_use]
    pub fn e_machine(&self) -> u16 {
        self.e_machine
    }

    /// Number of DWARF compilation/type units parsed.
    #[must_use]
    pub fn units_parsed(&self) -> usize {
        self.units_parsed
    }

    /// All compile units parsed from `.debug_info` (in deterministic order).
    #[must_use]
    pub fn compile_units(&self) -> &[DwarfCompileUnit] {
        &self.compile_units
    }

    /// Resolve a symbol's defining compile-unit file path using linkage name first,
    /// then address range attribution, and finally plain DWARF name fallback.
    #[must_use]
    pub fn lookup_compile_unit(&self, linkage_name: &str, addr: u32) -> Option<&str> {
        if !linkage_name.is_empty()
            && let Some(&cu_idx) = self.cu_by_linkage.get(linkage_name)
        {
            return self
                .compile_units
                .get(cu_idx)
                .map(|cu| cu.file_path.as_str());
        }

        if addr != DWARF_TOMBSTONE_ADDR {
            let mut best: Option<(u32, usize)> = None;
            let upper = self
                .cu_addr_ranges
                .partition_point(|(start, _, _)| *start <= addr);
            for &(start, end, cu_idx) in &self.cu_addr_ranges[..upper] {
                if addr >= start && addr < end {
                    let span = end - start;
                    if best.is_none_or(|(best_span, best_cu)| {
                        span < best_span || (span == best_span && cu_idx < best_cu)
                    }) {
                        best = Some((span, cu_idx));
                    }
                }
            }
            if let Some((_, cu_idx)) = best {
                return self
                    .compile_units
                    .get(cu_idx)
                    .map(|cu| cu.file_path.as_str());
            }
        }

        if !linkage_name.is_empty()
            && let Some(&cu_idx) = self.cu_by_name.get(linkage_name)
        {
            return self
                .compile_units
                .get(cu_idx)
                .map(|cu| cu.file_path.as_str());
        }

        None
    }

    /// All live global/static variables parsed from DWARF (in deterministic order).
    #[must_use]
    pub fn variables(&self) -> &[DwarfVariable] {
        &self.variables
    }

    /// Returns `true` if `symbol` was seen only with a `0xffffffff` dead-relocation tombstone.
    #[must_use]
    pub fn is_tombstone(&self, symbol: &str) -> bool {
        self.tombstones.contains(symbol) && self.lookup_variable(symbol).is_none()
    }

    /// Number of unique dead-stripped (`0xffffffff` tombstone) variables with no live definition.
    #[must_use]
    pub fn tombstone_count(&self) -> usize {
        self.tombstone_vars
            .iter()
            .filter(|sym| self.lookup_variable(sym).is_none())
            .count()
    }

    /// Peel `typedef`/`const`/`volatile`/`restrict`/`atomic` qualifiers from a DWARF type DIE
    /// offset with bounded recursion depth, returning the underlying concrete type DIE offset.
    #[must_use]
    pub fn peel_type_qualifiers(&self, type_offset: Option<usize>) -> Option<usize> {
        self.peel_qualifiers(type_offset, 0)
    }

    /// Resolve a DWARF type DIE offset into a [`ResolvedType`].
    #[must_use]
    pub fn resolve_type_at(&self, type_offset: Option<usize>) -> ResolvedType {
        self.resolve_type(type_offset, 0)
    }

    /// Return the byte size of a DWARF type DIE offset, if known.
    #[must_use]
    pub fn type_byte_size_at(&self, type_offset: Option<usize>) -> Option<u32> {
        self.type_byte_size(type_offset, 0)
    }

    /// Return the ordered members of a struct, union, or class type DIE (peeling qualifiers).
    #[must_use]
    pub fn composite_members(&self, type_offset: Option<usize>) -> Option<&[DwarfMember]> {
        let off = self.peel_qualifiers(type_offset, 0)?;
        match self.types.get(&off)? {
            TypeNode::Composite { members, .. } => Some(members.as_slice()),
            _ => None,
        }
    }

    /// Return `(element_type_offset, dimensions)` for an array type DIE (peeling qualifiers).
    #[must_use]
    pub fn array_info(&self, type_offset: Option<usize>) -> Option<(Option<usize>, &[u32])> {
        let off = self.peel_qualifiers(type_offset, 0)?;
        match self.types.get(&off)? {
            TypeNode::Array {
                element,
                dimensions,
            } => Some((*element, dimensions.as_slice())),
            _ => None,
        }
    }

    /// Return enum metadata (name, storage size, encoding, and ordered enumerators)
    /// for a `DW_TAG_enumeration_type` DIE (peeling `typedef`/`const`/`volatile`/`restrict`/`atomic`
    /// qualifiers). If the enumeration DIE itself is anonymous, falls back to the nearest
    /// enclosing `DW_TAG_typedef` name when present.
    #[must_use]
    pub fn enum_info(&self, type_offset: Option<usize>) -> Option<DwarfEnumInfo> {
        let mut cur = type_offset;
        let mut depth = 0usize;
        let mut typedef_name: Option<&str> = None;
        let off = loop {
            let candidate = cur?;
            if depth > MAX_TYPE_DEPTH {
                return None;
            }
            match self.types.get(&candidate) {
                Some(TypeNode::Qualifier {
                    target,
                    typedef_name: td_name,
                }) => {
                    if let Some(name) = td_name.as_deref()
                        && !name.is_empty()
                    {
                        typedef_name = Some(name);
                    }
                    cur = *target;
                    depth += 1;
                }
                Some(_) => break candidate,
                None => return None,
            }
        };

        match self.types.get(&off)? {
            TypeNode::Enum {
                name, enumerators, ..
            } => {
                let (byte_size, encoding) = match self.resolve_type(Some(off), 0) {
                    ResolvedType::Scalar {
                        byte_size,
                        encoding,
                        ..
                    } => (byte_size, encoding),
                    _ => (4, ScalarEncoding::Unsigned),
                };
                let effective_name = if !name.is_empty() {
                    name.clone()
                } else {
                    typedef_name.unwrap_or_default().to_string()
                };
                Some(DwarfEnumInfo {
                    name: effective_name,
                    byte_size,
                    encoding,
                    enumerators: enumerators.clone(),
                })
            }
            _ => None,
        }
    }

    /// Resolve a symbol or member/array path expression (e.g. `g_rpm`, `g_ecu.motor.rpm`,
    /// `g_lut[3]`, `g_map[1][2]`, `g_ecu.sensors[1].flags.overtemp`, `ns::var`, or mangled linkage name).
    pub fn resolve_symbol(&self, expr: &str) -> Result<ResolvedSymbol, DwarfResolveError> {
        let loc = self.resolve_symbol_location(expr)?;
        let final_addr =
            u32::try_from(loc.address).map_err(|_| DwarfResolveError::AddressOverflow {
                expr: loc.trimmed.clone(),
            })?;
        let resolved_type = if let Some((elem_ref, remaining_dims)) = loc.pending_array_dims {
            let elem_ty = self.resolve_type(elem_ref, 0);
            let element_byte_size = elem_ty.byte_size().unwrap_or(0);
            ResolvedType::Array {
                element: Box::new(elem_ty),
                dimensions: remaining_dims,
                element_byte_size,
            }
        } else {
            self.resolve_type(loc.cur_type, 0)
        };

        Ok(ResolvedSymbol {
            address: final_addr,
            resolved_type,
            bitfield: loc.active_bitfield,
        })
    }

    /// Resolve a symbol expression plus a signed byte offset (e.g. from ASAP2 `SYMBOL_LINK`).
    ///
    /// When `byte_offset == 0`, returns the base symbol type. When `byte_offset != 0`, attempts
    /// to resolve the unambiguous DWARF member or array element at that byte offset, returning
    /// [`OffsetResolveOutcome::Ambiguous`] if the offset lands in padding, a union overlap,
    /// multiple bitfields sharing a storage unit, mid-scalar, negative, or out of bounds.
    pub fn resolve_symbol_at_offset(
        &self,
        expr: &str,
        byte_offset: i64,
    ) -> Result<(u32, OffsetResolveOutcome), DwarfResolveError> {
        let loc = self.resolve_symbol_location(expr)?;
        let base_addr =
            u32::try_from(loc.address).map_err(|_| DwarfResolveError::AddressOverflow {
                expr: loc.trimmed.clone(),
            })?;
        let final_addr = i64::from(base_addr)
            .checked_add(byte_offset)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| DwarfResolveError::AddressOverflow {
                expr: loc.trimmed.clone(),
            })?;

        if byte_offset == 0 {
            let resolved_type = if let Some((elem_ref, remaining_dims)) = loc.pending_array_dims {
                let elem_ty = self.resolve_type(elem_ref, 0);
                let element_byte_size = elem_ty.byte_size().unwrap_or(0);
                ResolvedType::Array {
                    element: Box::new(elem_ty),
                    dimensions: remaining_dims,
                    element_byte_size,
                }
            } else {
                self.resolve_type(loc.cur_type, 0)
            };
            return Ok((
                final_addr,
                OffsetResolveOutcome::Resolved {
                    resolved_type,
                    bitfield: loc.active_bitfield,
                },
            ));
        }

        if byte_offset < 0 {
            return Ok((
                final_addr,
                OffsetResolveOutcome::Ambiguous(format!(
                    "negative byte offset {byte_offset} on '{}' cannot be mapped to a DWARF member",
                    loc.trimmed
                )),
            ));
        }

        if loc.active_bitfield.is_some() {
            return Ok((
                final_addr,
                OffsetResolveOutcome::Ambiguous(format!(
                    "non-zero byte offset {byte_offset} on bitfield '{}' is ambiguous",
                    loc.trimmed
                )),
            ));
        }

        let Ok(target_off) = u32::try_from(byte_offset) else {
            return Ok((
                final_addr,
                OffsetResolveOutcome::Ambiguous(format!(
                    "byte offset {byte_offset} on '{}' exceeds 32-bit offset range",
                    loc.trimmed
                )),
            ));
        };

        let outcome = self.resolve_type_at_offset(
            loc.cur_type,
            loc.pending_array_dims,
            target_off,
            0,
            &loc.trimmed,
        );
        Ok((final_addr, outcome))
    }

    fn resolve_symbol_location(&self, expr: &str) -> Result<ResolvedLocation, DwarfResolveError> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return Err(DwarfResolveError::InvalidExpression {
                expr: expr.to_string(),
                reason: "empty symbol expression".to_string(),
            });
        }

        let (base_name, steps) = parse_symbol_path(trimmed)?;

        let Some(var) = self.lookup_variable(&base_name) else {
            if self.tombstones.contains(&base_name) {
                return Err(DwarfResolveError::Tombstone { symbol: base_name });
            }
            return Err(DwarfResolveError::NotFound(base_name));
        };

        let mut addr: u64 = u64::from(var.address);
        let mut cur_type = var.type_offset;
        let mut pending_array_dims: Option<(Option<usize>, Vec<u32>)> = None;
        let mut active_bitfield: Option<BitfieldInfo> = None;

        for step in steps {
            if active_bitfield.is_some() {
                return Err(DwarfResolveError::InvalidExpression {
                    expr: trimmed.to_string(),
                    reason: "cannot traverse inside a bitfield member".to_string(),
                });
            }

            match step {
                PathStep::Member(member_name) => {
                    if pending_array_dims.is_some() {
                        return Err(DwarfResolveError::InvalidExpression {
                            expr: trimmed.to_string(),
                            reason: format!(
                                "cannot access member '.{member_name}' on an array without indexing all dimensions"
                            ),
                        });
                    }
                    let Some(type_off) = self.peel_qualifiers(cur_type, 0) else {
                        return Err(DwarfResolveError::InvalidExpression {
                            expr: trimmed.to_string(),
                            reason: format!(
                                "symbol '{base_name}' has no DWARF type info for member '.{member_name}'"
                            ),
                        });
                    };
                    let Some(TypeNode::Composite {
                        name: struct_name,
                        members,
                        ..
                    }) = self.types.get(&type_off)
                    else {
                        return Err(DwarfResolveError::InvalidExpression {
                            expr: trimmed.to_string(),
                            reason: format!(
                                "cannot access member '.{member_name}' on non-struct/union type"
                            ),
                        });
                    };

                    let Some((extra_offset, member)) =
                        self.find_member_recursive(members, &member_name, 0)
                    else {
                        let parent_label = if struct_name.is_empty() {
                            "<anonymous struct/union>".to_string()
                        } else {
                            struct_name.clone()
                        };
                        return Err(DwarfResolveError::MemberNotFound {
                            expr: trimmed.to_string(),
                            parent_type: parent_label,
                            member: member_name,
                        });
                    };

                    addr = addr.checked_add(u64::from(extra_offset)).ok_or_else(|| {
                        DwarfResolveError::AddressOverflow {
                            expr: trimmed.to_string(),
                        }
                    })?;
                    cur_type = member.type_offset;
                    active_bitfield = member.bitfield;
                }
                PathStep::Index(index) => {
                    let (elem_ref, dims) = if let Some((er, ds)) = pending_array_dims.take() {
                        (er, ds)
                    } else {
                        let Some(type_off) = self.peel_qualifiers(cur_type, 0) else {
                            return Err(DwarfResolveError::InvalidExpression {
                                expr: trimmed.to_string(),
                                reason: format!(
                                    "symbol '{base_name}' has no DWARF type info for index '[{index}]'"
                                ),
                            });
                        };
                        let Some(TypeNode::Array {
                            element,
                            dimensions,
                        }) = self.types.get(&type_off)
                        else {
                            return Err(DwarfResolveError::InvalidExpression {
                                expr: trimmed.to_string(),
                                reason: format!("cannot index '[{index}]' into non-array type"),
                            });
                        };
                        (*element, dimensions.clone())
                    };

                    let Some(&first_dim) = dims.first() else {
                        return Err(DwarfResolveError::InvalidExpression {
                            expr: trimmed.to_string(),
                            reason: "array has no known DWARF dimensions".to_string(),
                        });
                    };
                    if index >= first_dim {
                        return Err(DwarfResolveError::IndexOutOfBounds {
                            expr: trimmed.to_string(),
                            index,
                            len: first_dim,
                        });
                    }

                    let elem_size = self.type_byte_size(elem_ref, 0).ok_or_else(|| {
                        DwarfResolveError::InvalidExpression {
                            expr: trimmed.to_string(),
                            reason: "array element has unknown byte size".to_string(),
                        }
                    })?;

                    let mut stride = u64::from(elem_size);
                    for &d in &dims[1..] {
                        stride = stride.checked_mul(u64::from(d)).ok_or_else(|| {
                            DwarfResolveError::AddressOverflow {
                                expr: trimmed.to_string(),
                            }
                        })?;
                    }
                    let byte_delta = stride.checked_mul(u64::from(index)).ok_or_else(|| {
                        DwarfResolveError::AddressOverflow {
                            expr: trimmed.to_string(),
                        }
                    })?;
                    addr = addr.checked_add(byte_delta).ok_or_else(|| {
                        DwarfResolveError::AddressOverflow {
                            expr: trimmed.to_string(),
                        }
                    })?;

                    if dims.len() == 1 {
                        cur_type = elem_ref;
                    } else {
                        pending_array_dims = Some((elem_ref, dims[1..].to_vec()));
                    }
                }
            }
        }

        Ok(ResolvedLocation {
            trimmed: trimmed.to_string(),
            address: addr,
            cur_type,
            pending_array_dims,
            active_bitfield,
        })
    }

    fn resolve_type_at_offset(
        &self,
        type_off: Option<usize>,
        pending_array_dims: Option<(Option<usize>, Vec<u32>)>,
        remaining: u32,
        depth: usize,
        expr: &str,
    ) -> OffsetResolveOutcome {
        if depth > MAX_TYPE_DEPTH {
            return OffsetResolveOutcome::Ambiguous(format!(
                "DWARF type nesting depth exceeded while resolving offset on '{expr}'"
            ));
        }

        if let Some((elem_ref, dims)) = pending_array_dims {
            return self.resolve_array_at_offset(elem_ref, &dims, remaining, depth, expr);
        }

        let Some(off) = self.peel_qualifiers(type_off, depth) else {
            return OffsetResolveOutcome::Ambiguous(format!(
                "symbol '{expr}' has no DWARF type info to resolve byte offset"
            ));
        };

        let Some(node) = self.types.get(&off) else {
            return OffsetResolveOutcome::Ambiguous(format!(
                "symbol '{expr}' references unknown DWARF type node"
            ));
        };

        match node {
            TypeNode::Array {
                element,
                dimensions,
            } => {
                if remaining == 0 {
                    OffsetResolveOutcome::Resolved {
                        resolved_type: self.resolve_type(Some(off), depth),
                        bitfield: None,
                    }
                } else {
                    self.resolve_array_at_offset(*element, dimensions, remaining, depth, expr)
                }
            }
            TypeNode::Composite { name, members, .. } => {
                let label = if name.is_empty() {
                    "<anonymous struct/union>"
                } else {
                    name.as_str()
                };
                let mut matches: Vec<&DwarfMember> = Vec::new();
                for member in members {
                    let start = member.byte_offset;
                    let size = self
                        .type_byte_size(member.type_offset, depth + 1)
                        .unwrap_or(0);
                    let covers = remaining == start
                        || (remaining > start
                            && size > 0
                            && remaining < start.saturating_add(size));
                    if covers {
                        matches.push(member);
                    }
                }
                if matches.is_empty() {
                    return OffsetResolveOutcome::Ambiguous(format!(
                        "no DWARF member at relative byte offset {remaining} in '{label}' for '{expr}'"
                    ));
                }
                if matches.len() > 1 {
                    return OffsetResolveOutcome::Ambiguous(format!(
                        "multiple DWARF members overlap at relative byte offset {remaining} in '{label}' for '{expr}'"
                    ));
                }
                let member = matches[0];
                let inner_rem = remaining - member.byte_offset;
                if member.bitfield.is_some() {
                    if inner_rem == 0 {
                        return OffsetResolveOutcome::Resolved {
                            resolved_type: self.resolve_type(member.type_offset, depth + 1),
                            bitfield: member.bitfield,
                        };
                    }
                    return OffsetResolveOutcome::Ambiguous(format!(
                        "byte offset lands inside bitfield storage unit '{}' in '{label}' for '{expr}'",
                        member.name
                    ));
                }
                self.resolve_type_at_offset(member.type_offset, None, inner_rem, depth + 1, expr)
            }
            TypeNode::Base { .. } | TypeNode::Pointer { .. } | TypeNode::Enum { .. } => {
                if remaining == 0 {
                    OffsetResolveOutcome::Resolved {
                        resolved_type: self.resolve_type(Some(off), depth),
                        bitfield: None,
                    }
                } else {
                    OffsetResolveOutcome::Ambiguous(format!(
                        "byte offset falls inside scalar/pointer type on '{expr}'"
                    ))
                }
            }
            TypeNode::Qualifier { target, .. } => {
                self.resolve_type_at_offset(*target, None, remaining, depth + 1, expr)
            }
        }
    }

    fn resolve_array_at_offset(
        &self,
        elem_ref: Option<usize>,
        dims: &[u32],
        remaining: u32,
        depth: usize,
        expr: &str,
    ) -> OffsetResolveOutcome {
        if remaining == 0 {
            let elem_ty = self.resolve_type(elem_ref, depth + 1);
            let element_byte_size = elem_ty.byte_size().unwrap_or(0);
            return OffsetResolveOutcome::Resolved {
                resolved_type: ResolvedType::Array {
                    element: Box::new(elem_ty),
                    dimensions: dims.to_vec(),
                    element_byte_size,
                },
                bitfield: None,
            };
        }
        let Some(&first_dim) = dims.first() else {
            return OffsetResolveOutcome::Ambiguous(format!(
                "array '{expr}' has no known DWARF dimensions for byte offset resolution"
            ));
        };
        let Some(elem_size) = self.type_byte_size(elem_ref, depth + 1) else {
            return OffsetResolveOutcome::Ambiguous(format!(
                "array element on '{expr}' has unknown byte size"
            ));
        };
        let mut stride = u64::from(elem_size);
        for &d in &dims[1..] {
            let Some(next) = stride.checked_mul(u64::from(d)) else {
                return OffsetResolveOutcome::Ambiguous(format!(
                    "array stride overflow on '{expr}'"
                ));
            };
            stride = next;
        }
        if stride == 0 {
            return OffsetResolveOutcome::Ambiguous(format!(
                "zero-sized array element on '{expr}'"
            ));
        }
        let idx = u64::from(remaining) / stride;
        let inner_rem = (u64::from(remaining) % stride) as u32;
        if idx >= u64::from(first_dim) {
            return OffsetResolveOutcome::Ambiguous(format!(
                "byte offset exceeds array bounds on '{expr}'"
            ));
        }
        if dims.len() == 1 {
            self.resolve_type_at_offset(elem_ref, None, inner_rem, depth + 1, expr)
        } else {
            self.resolve_type_at_offset(
                None,
                Some((elem_ref, dims[1..].to_vec())),
                inner_rem,
                depth + 1,
                expr,
            )
        }
    }

    fn lookup_variable(&self, name: &str) -> Option<&DwarfVariable> {
        if let Some(&idx) = self.by_linkage.get(name) {
            return self.variables.get(idx);
        }
        if let Some(&idx) = self.by_qualified.get(name) {
            return self.variables.get(idx);
        }
        if let Some(&idx) = self.by_name.get(name) {
            return self.variables.get(idx);
        }
        None
    }

    fn find_member_recursive(
        &self,
        members: &[DwarfMember],
        target: &str,
        depth: usize,
    ) -> Option<(u32, DwarfMember)> {
        if depth > MAX_TYPE_DEPTH {
            return None;
        }
        for member in members {
            if member.name == target {
                return Some((member.byte_offset, member.clone()));
            }
        }
        // Check anonymous nested struct/union members (C11 / C++17).
        for member in members {
            if member.name.is_empty()
                && let Some(sub_off) = self.peel_qualifiers(member.type_offset, 0)
                && let Some(TypeNode::Composite {
                    members: sub_members,
                    ..
                }) = self.types.get(&sub_off)
                && let Some((inner_off, found)) =
                    self.find_member_recursive(sub_members, target, depth + 1)
                && let Some(total_off) = member.byte_offset.checked_add(inner_off)
            {
                return Some((total_off, found));
            }
        }
        None
    }

    fn peel_qualifiers(&self, mut type_off: Option<usize>, mut depth: usize) -> Option<usize> {
        while let Some(off) = type_off {
            if depth > MAX_TYPE_DEPTH {
                return None;
            }
            match self.types.get(&off) {
                Some(TypeNode::Qualifier { target, .. }) => {
                    type_off = *target;
                    depth += 1;
                }
                Some(_) => return Some(off),
                None => return None,
            }
        }
        None
    }

    fn type_byte_size(&self, type_off: Option<usize>, depth: usize) -> Option<u32> {
        if depth > MAX_TYPE_DEPTH {
            return None;
        }
        let off = self.peel_qualifiers(type_off, depth)?;
        match self.types.get(&off)? {
            TypeNode::Base { byte_size, .. }
            | TypeNode::Pointer { byte_size }
            | TypeNode::Composite { byte_size, .. } => Some(*byte_size),
            TypeNode::Enum {
                byte_size,
                underlying,
                ..
            } => {
                if *byte_size > 0 {
                    Some(*byte_size)
                } else {
                    self.type_byte_size(*underlying, depth + 1)
                }
            }
            TypeNode::Array {
                element,
                dimensions,
            } => {
                let elem_sz = self.type_byte_size(*element, depth + 1)?;
                let mut total = u64::from(elem_sz);
                for &d in dimensions {
                    total = total.checked_mul(u64::from(d))?;
                }
                u32::try_from(total).ok()
            }
            TypeNode::Qualifier { target, .. } => self.type_byte_size(*target, depth + 1),
        }
    }

    fn resolve_type(&self, type_off: Option<usize>, depth: usize) -> ResolvedType {
        if depth > MAX_TYPE_DEPTH {
            return ResolvedType::Unknown;
        }
        let Some(off) = self.peel_qualifiers(type_off, depth) else {
            return ResolvedType::Unknown;
        };
        let Some(node) = self.types.get(&off) else {
            return ResolvedType::Unknown;
        };
        match node {
            TypeNode::Base {
                name,
                byte_size,
                encoding,
            } => ResolvedType::Scalar {
                name: name.clone(),
                byte_size: *byte_size,
                encoding: *encoding,
            },
            TypeNode::Pointer { byte_size } => ResolvedType::Pointer {
                byte_size: *byte_size,
            },
            TypeNode::Enum {
                name,
                byte_size,
                encoding,
                underlying,
                ..
            } => {
                if let ResolvedType::Scalar {
                    byte_size: u_sz,
                    encoding: u_enc,
                    ..
                } = self.resolve_type(*underlying, depth + 1)
                {
                    ResolvedType::Scalar {
                        name: name.clone(),
                        byte_size: if *byte_size > 0 { *byte_size } else { u_sz },
                        encoding: u_enc,
                    }
                } else {
                    ResolvedType::Scalar {
                        name: name.clone(),
                        byte_size: if *byte_size > 0 { *byte_size } else { 4 },
                        encoding: encoding.unwrap_or(ScalarEncoding::Unsigned),
                    }
                }
            }
            TypeNode::Composite {
                name,
                byte_size,
                is_union,
                ..
            } => ResolvedType::Struct {
                name: name.clone(),
                byte_size: *byte_size,
                is_union: *is_union,
            },
            TypeNode::Array {
                element,
                dimensions,
            } => {
                let elem_ty = self.resolve_type(*element, depth + 1);
                let elem_size = elem_ty.byte_size().unwrap_or(0);
                ResolvedType::Array {
                    element: Box::new(elem_ty),
                    dimensions: dimensions.clone(),
                    element_byte_size: elem_size,
                }
            }
            TypeNode::Qualifier { target, .. } => self.resolve_type(*target, depth + 1),
        }
    }

    fn parse_debug_info(
        &mut self,
        debug_info: &[u8],
        debug_abbrev: &[u8],
        debug_str: &[u8],
        debug_line_str: &[u8],
        debug_ranges: &[u8],
        debug_rnglists: &[u8],
    ) -> Result<(), String> {
        self.parse_debug_info_with_limits(
            debug_info,
            debug_abbrev,
            debug_str,
            debug_line_str,
            debug_ranges,
            debug_rnglists,
            DEFAULT_DWARF_LIMITS,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_debug_info_with_limits(
        &mut self,
        debug_info: &[u8],
        debug_abbrev: &[u8],
        debug_str: &[u8],
        debug_line_str: &[u8],
        debug_ranges: &[u8],
        debug_rnglists: &[u8],
        limits: DwarfLimits,
    ) -> Result<(), String> {
        let mut abbrev_cache: BTreeMap<usize, BTreeMap<u64, AbbrevDecl>> = BTreeMap::new();
        let mut raw_dies: BTreeMap<usize, RawDie<'_>> = BTreeMap::new();
        let mut root_dies: Vec<usize> = Vec::new();
        let mut scratch_attrs: Vec<(u64, AttrValue<'_>)> = Vec::new();
        let mut total_abbrev_decls: usize = 0;
        let mut total_dies: usize = 0;
        let mut total_attrs: usize = 0;

        let mut cursor = 0usize;
        while cursor < debug_info.len() {
            let cu_start = cursor;
            let unit_length = read_u32_le(debug_info, cursor)
                .map_err(|e| format!("DWARF .debug_info CU header at 0x{cu_start:x}: {e}"))?;
            cursor += 4;
            if unit_length == 0xffff_ffff {
                return Err(format!(
                    "unsupported 64-bit DWARF unit at .debug_info offset 0x{cu_start:x}"
                ));
            }
            let cu_end = cursor
                .checked_add(unit_length as usize)
                .ok_or_else(|| "DWARF unit length overflow".to_string())?;
            if cu_end > debug_info.len() {
                return Err(format!(
                    "truncated DWARF unit at 0x{cu_start:x}: extends to 0x{cu_end:x}, section size is 0x{:x}",
                    debug_info.len()
                ));
            }

            if cursor + 2 > cu_end {
                return Err(format!(
                    "truncated DWARF CU header version at .debug_info offset 0x{cu_start:x}"
                ));
            }
            let version = read_u16_le(debug_info, cursor)?;
            cursor += 2;

            let (address_size, abbrev_offset) = match version {
                2..=4 => {
                    if cursor + 5 > cu_end {
                        return Err(format!("truncated DWARF v{version} CU header"));
                    }
                    let abbrev_off = read_u32_le(debug_info, cursor)? as usize;
                    cursor += 4;
                    let addr_sz = debug_info[cursor];
                    cursor += 1;
                    (addr_sz, abbrev_off)
                }
                5 => {
                    if cursor + 6 > cu_end {
                        return Err("truncated DWARF v5 CU header".to_string());
                    }
                    let unit_type = debug_info[cursor];
                    cursor += 1;
                    let addr_sz = debug_info[cursor];
                    cursor += 1;
                    let abbrev_off = read_u32_le(debug_info, cursor)? as usize;
                    cursor += 4;
                    match unit_type {
                        DW_UT_COMPILE | DW_UT_PARTIAL => {}
                        DW_UT_SKELETON | DW_UT_SPLIT_COMPILE => {
                            cursor = cursor
                                .checked_add(8)
                                .filter(|&c| c <= cu_end)
                                .ok_or_else(|| "truncated DWARF v5 skeleton header".to_string())?;
                        }
                        DW_UT_TYPE | DW_UT_SPLIT_TYPE => {
                            cursor = cursor
                                .checked_add(12)
                                .filter(|&c| c <= cu_end)
                                .ok_or_else(|| "truncated DWARF v5 type unit header".to_string())?;
                        }
                        other => {
                            return Err(format!(
                                "unsupported DWARF v5 unit_type 0x{other:02x} at 0x{cu_start:x}"
                            ));
                        }
                    }
                    (addr_sz, abbrev_off)
                }
                other => {
                    return Err(format!(
                        "unsupported DWARF version {other} at .debug_info offset 0x{cu_start:x}"
                    ));
                }
            };

            if address_size != 4 && address_size != 8 {
                return Err(format!(
                    "invalid DWARF address_size {address_size} at .debug_info offset 0x{cu_start:x}"
                ));
            }

            if let std::collections::btree_map::Entry::Vacant(e) = abbrev_cache.entry(abbrev_offset)
            {
                let table = parse_abbrev_table(
                    debug_abbrev,
                    abbrev_offset,
                    limits,
                    &mut total_abbrev_decls,
                )?;
                e.insert(table);
            }
            let abbrev_table = &abbrev_cache[&abbrev_offset];

            let attr_ctx = AttrReadCtx {
                data: debug_info,
                cu_start,
                cu_end,
                address_size,
                debug_str,
                debug_line_str,
            };
            let mut parent_stack: Vec<Option<usize>> = Vec::new();
            while cursor < cu_end {
                let die_offset = cursor;
                let code = read_uleb128(debug_info, &mut cursor, cu_end)?;
                if code == 0 {
                    parent_stack.pop();
                    continue;
                }
                let decl = abbrev_table.get(&code).ok_or_else(|| {
                    format!(
                        "unknown DWARF abbrev code {code} at .debug_info offset 0x{die_offset:x}"
                    )
                })?;

                let next_total_dies = total_dies.checked_add(1).ok_or_else(|| {
                    format!(
                        "DWARF DIE count exceeds limit ({}) at .debug_info offset 0x{die_offset:x}",
                        limits.max_total_dies
                    )
                })?;
                if next_total_dies > limits.max_total_dies {
                    return Err(format!(
                        "DWARF DIE count exceeds limit ({}) at .debug_info offset 0x{die_offset:x}",
                        limits.max_total_dies
                    ));
                }
                total_dies = next_total_dies;

                let nearest_retained = parent_stack.last().copied().flatten();
                let mut retained_offset = None;

                if !decl.is_consumed_tag {
                    for attr in &decl.attrs {
                        skip_attr_value(&attr_ctx, &mut cursor, attr)?;
                    }
                } else {
                    scratch_attrs.clear();
                    for attr in &decl.attrs {
                        if attr.is_consumed {
                            let val = read_attr_value(&attr_ctx, &mut cursor, attr)?;
                            scratch_attrs.push((attr.name, val));
                        } else {
                            skip_attr_value(&attr_ctx, &mut cursor, attr)?;
                        }
                    }

                    let skip_non_static_var = decl.tag == DW_TAG_VARIABLE && {
                        let is_decl = scratch_attrs.iter().any(|(k, v)| {
                            *k == DW_AT_DECLARATION && matches!(v, AttrValue::Flag(true))
                        });
                        if is_decl {
                            false
                        } else {
                            scratch_attrs
                                .iter()
                                .find(|(k, _)| *k == DW_AT_LOCATION)
                                .is_some_and(|(_, loc)| {
                                    parse_static_location(loc, address_size).is_none()
                                })
                        }
                    };

                    if !skip_non_static_var {
                        let next_total_attrs =
                            total_attrs.checked_add(scratch_attrs.len()).ok_or_else(|| {
                                format!(
                                    "DWARF materialized attribute count exceeds limit ({}) at .debug_info offset 0x{die_offset:x}",
                                    limits.max_total_die_attrs
                                )
                            })?;
                        if next_total_attrs > limits.max_total_die_attrs {
                            return Err(format!(
                                "DWARF materialized attribute count exceeds limit ({}) at .debug_info offset 0x{die_offset:x}",
                                limits.max_total_die_attrs
                            ));
                        }
                        total_attrs = next_total_attrs;
                        let needs_tree_link = decl.has_children
                            || matches!(
                                decl.tag,
                                DW_TAG_COMPILE_UNIT
                                    | DW_TAG_PARTIAL_UNIT
                                    | DW_TAG_SUBPROGRAM
                                    | DW_TAG_MEMBER
                                    | DW_TAG_ENUMERATOR
                                    | DW_TAG_SUBRANGE_TYPE
                                    | DW_TAG_VARIABLE
                            );
                        if needs_tree_link {
                            if let Some(parent_off) = nearest_retained {
                                if let Some(parent_die) = raw_dies.get_mut(&parent_off) {
                                    parent_die.children.push(die_offset);
                                }
                            } else {
                                root_dies.push(die_offset);
                            }
                        }

                        raw_dies.insert(
                            die_offset,
                            RawDie {
                                offset: die_offset,
                                tag: decl.tag,
                                address_size,
                                version,
                                attrs: scratch_attrs.as_slice().into(),
                                children: Vec::new(),
                            },
                        );
                        retained_offset = Some(die_offset);
                    }
                }

                if decl.has_children {
                    if parent_stack.len() >= limits.max_die_depth {
                        return Err(format!(
                            "DWARF DIE nesting depth exceeds limit ({}) at .debug_info offset 0x{die_offset:x}",
                            limits.max_die_depth
                        ));
                    }
                    parent_stack.push(retained_offset.or(nearest_retained));
                }
            }

            self.units_parsed += 1;
            cursor = cu_end;
        }

        drop(abbrev_cache);
        drop(scratch_attrs);

        // First pass: materialize all type DIEs.
        for die in raw_dies.values() {
            self.extract_type_node(die, &raw_dies);
        }

        // Second pass: walk DIE trees to collect global/static variables with enclosing scope names
        // and index compile units, subprograms, and address ranges.
        let mut scope_prefix: Vec<String> = Vec::new();
        for root_off in root_dies {
            self.collect_variables(root_off, &raw_dies, &mut scope_prefix);
            self.collect_compile_unit(root_off, &raw_dies, debug_ranges, debug_rnglists);
        }
        self.cu_addr_ranges.sort_unstable();
        self.cu_addr_ranges.dedup();

        Ok(())
    }

    fn collect_compile_unit(
        &mut self,
        root_off: usize,
        raw_dies: &BTreeMap<usize, RawDie<'_>>,
        debug_ranges: &[u8],
        debug_rnglists: &[u8],
    ) {
        let Some(root) = raw_dies.get(&root_off) else {
            return;
        };
        if root.tag != DW_TAG_COMPILE_UNIT && root.tag != DW_TAG_PARTIAL_UNIT {
            return;
        }
        let name = root
            .attr_string(DW_AT_NAME)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let comp_dir = root
            .attr_string(DW_AT_COMP_DIR)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let file_path = format_cu_file_path(&name, comp_dir.as_deref());

        let base_addr = root
            .attr_addr(DW_AT_LOW_PC)
            .filter(|&a| a != DWARF_TOMBSTONE_ADDR)
            .unwrap_or(0);
        let mut ranges = Vec::new();
        if let Some(low_pc) = root.attr_addr(DW_AT_LOW_PC)
            && low_pc != DWARF_TOMBSTONE_ADDR
            && let Some(high_pc) = root.attr_high_pc(low_pc)
            && high_pc > low_pc
        {
            ranges.push((low_pc, high_pc));
        }
        if let Some(ranges_off) = root.attr_u64(DW_AT_RANGES)
            && let Ok(off) = usize::try_from(ranges_off)
        {
            if root.version >= 5 {
                parse_debug_rnglists_entry(debug_rnglists, off, base_addr, &mut ranges);
            } else {
                parse_debug_ranges_entry(debug_ranges, off, base_addr, &mut ranges);
            }
        }
        ranges.sort_unstable();
        ranges.dedup();

        let cu_idx = self.compile_units.len();
        for &(start, end) in &ranges {
            self.cu_addr_ranges.push((start, end, cu_idx));
        }
        self.compile_units.push(DwarfCompileUnit {
            name,
            comp_dir,
            file_path,
            ranges,
        });

        for &child_off in &root.children {
            self.index_cu_children(child_off, cu_idx, raw_dies);
        }
    }

    fn index_cu_children(
        &mut self,
        die_off: usize,
        cu_idx: usize,
        raw_dies: &BTreeMap<usize, RawDie<'_>>,
    ) {
        let Some(die) = raw_dies.get(&die_off) else {
            return;
        };

        let spec_die = die
            .attr_ref(DW_AT_SPECIFICATION)
            .or_else(|| die.attr_ref(DW_AT_ABSTRACT_ORIGIN))
            .and_then(|off| raw_dies.get(&off));

        match die.tag {
            DW_TAG_SUBPROGRAM if !die.attr_flag(DW_AT_DECLARATION) => {
                let low_pc = die.attr_addr(DW_AT_LOW_PC);
                let is_tombstone = low_pc == Some(DWARF_TOMBSTONE_ADDR);
                if !is_tombstone {
                    if let Some(low) = low_pc
                        && let Some(high) = die.attr_high_pc(low)
                        && high > low
                    {
                        self.cu_addr_ranges.push((low, high, cu_idx));
                    }
                    let linkage = die
                        .attr_string(DW_AT_LINKAGE_NAME)
                        .or_else(|| die.attr_string(DW_AT_MIPS_LINKAGE_NAME))
                        .or_else(|| {
                            spec_die.and_then(|s| {
                                s.attr_string(DW_AT_LINKAGE_NAME)
                                    .or_else(|| s.attr_string(DW_AT_MIPS_LINKAGE_NAME))
                            })
                        });
                    if let Some(link) = linkage
                        && !link.is_empty()
                    {
                        self.cu_by_linkage.entry(link).or_insert(cu_idx);
                    }
                    let name = die
                        .attr_string(DW_AT_NAME)
                        .or_else(|| spec_die.and_then(|s| s.attr_string(DW_AT_NAME)));
                    if let Some(n) = name
                        && !n.is_empty()
                    {
                        self.cu_by_name.entry(n).or_insert(cu_idx);
                    }
                }
            }
            DW_TAG_VARIABLE if !die.attr_flag(DW_AT_DECLARATION) => {
                if let Some(loc) = die.get_attr(DW_AT_LOCATION)
                    && let Some(StaticLocation::Address(addr)) =
                        parse_static_location(loc, die.address_size)
                {
                    if let Some(end) = addr.checked_add(1) {
                        self.cu_addr_ranges.push((addr, end, cu_idx));
                    }
                    let linkage = die
                        .attr_string(DW_AT_LINKAGE_NAME)
                        .or_else(|| die.attr_string(DW_AT_MIPS_LINKAGE_NAME))
                        .or_else(|| {
                            spec_die.and_then(|s| {
                                s.attr_string(DW_AT_LINKAGE_NAME)
                                    .or_else(|| s.attr_string(DW_AT_MIPS_LINKAGE_NAME))
                            })
                        });
                    if let Some(link) = linkage
                        && !link.is_empty()
                    {
                        self.cu_by_linkage.entry(link).or_insert(cu_idx);
                    }
                    let name = die
                        .attr_string(DW_AT_NAME)
                        .or_else(|| spec_die.and_then(|s| s.attr_string(DW_AT_NAME)));
                    if let Some(n) = name
                        && !n.is_empty()
                    {
                        self.cu_by_name.entry(n).or_insert(cu_idx);
                    }
                }
            }
            _ => {}
        }

        for &child_off in &die.children {
            self.index_cu_children(child_off, cu_idx, raw_dies);
        }
    }

    fn extract_type_node(&mut self, die: &RawDie<'_>, raw_dies: &BTreeMap<usize, RawDie<'_>>) {
        match die.tag {
            DW_TAG_BASE_TYPE => {
                let name = die.attr_string(DW_AT_NAME).unwrap_or_default();
                let byte_size = die.attr_u64(DW_AT_BYTE_SIZE).unwrap_or(0) as u32;
                let encoding = match die.attr_u64(DW_AT_ENCODING).unwrap_or(0) {
                    DW_ATE_BOOLEAN => ScalarEncoding::Boolean,
                    DW_ATE_SIGNED | DW_ATE_SIGNED_CHAR => ScalarEncoding::Signed,
                    DW_ATE_UNSIGNED | DW_ATE_UNSIGNED_CHAR | DW_ATE_UTF => ScalarEncoding::Unsigned,
                    DW_ATE_FLOAT => ScalarEncoding::Float,
                    DW_ATE_ADDRESS => ScalarEncoding::Address,
                    other => ScalarEncoding::Unknown(other),
                };
                self.types.insert(
                    die.offset,
                    TypeNode::Base {
                        name,
                        byte_size,
                        encoding,
                    },
                );
            }
            DW_TAG_POINTER_TYPE => {
                let byte_size = die
                    .attr_u64(DW_AT_BYTE_SIZE)
                    .unwrap_or(u64::from(die.address_size)) as u32;
                self.types
                    .insert(die.offset, TypeNode::Pointer { byte_size });
            }
            DW_TAG_TYPEDEF => {
                let target = die.attr_ref(DW_AT_TYPE);
                let typedef_name = die.attr_string(DW_AT_NAME).filter(|s| !s.is_empty());
                self.types.insert(
                    die.offset,
                    TypeNode::Qualifier {
                        target,
                        typedef_name,
                    },
                );
            }
            DW_TAG_CONST_TYPE | DW_TAG_VOLATILE_TYPE | DW_TAG_RESTRICT_TYPE
            | DW_TAG_ATOMIC_TYPE => {
                let target = die.attr_ref(DW_AT_TYPE);
                self.types.insert(
                    die.offset,
                    TypeNode::Qualifier {
                        target,
                        typedef_name: None,
                    },
                );
            }
            DW_TAG_ENUMERATION_TYPE => {
                let name = die.attr_string(DW_AT_NAME).unwrap_or_default();
                let byte_size = die.attr_u64(DW_AT_BYTE_SIZE).unwrap_or(0) as u32;
                let underlying = die.attr_ref(DW_AT_TYPE);
                let direct_encoding = die.attr_u64(DW_AT_ENCODING).map(decode_scalar_encoding);
                let effective_encoding = resolve_raw_type_encoding(underlying, raw_dies, 0)
                    .or(direct_encoding)
                    .unwrap_or(ScalarEncoding::Unsigned);
                let effective_byte_size = if byte_size > 0 {
                    byte_size
                } else {
                    resolve_raw_type_byte_size(underlying, raw_dies, 0).unwrap_or(4)
                };
                let is_signed = effective_encoding == ScalarEncoding::Signed;

                let mut enumerators = Vec::new();
                for &child_off in &die.children {
                    if let Some(child) = raw_dies.get(&child_off)
                        && child.tag == DW_TAG_ENUMERATOR
                        && let Some(enum_name) =
                            child.attr_string(DW_AT_NAME).filter(|s| !s.is_empty())
                        && let Some(val) = parse_enumerator_value(
                            child.get_attr(DW_AT_CONST_VALUE),
                            is_signed,
                            effective_byte_size,
                        )
                    {
                        enumerators.push(DwarfEnumerator {
                            name: enum_name,
                            value: val,
                        });
                    }
                }
                self.types.insert(
                    die.offset,
                    TypeNode::Enum {
                        name,
                        byte_size,
                        encoding: direct_encoding,
                        underlying,
                        enumerators,
                    },
                );
            }
            DW_TAG_STRUCTURE_TYPE | DW_TAG_UNION_TYPE | DW_TAG_CLASS_TYPE => {
                let name = die.attr_string(DW_AT_NAME).unwrap_or_default();
                let byte_size = die.attr_u64(DW_AT_BYTE_SIZE).unwrap_or(0) as u32;
                let is_union = die.tag == DW_TAG_UNION_TYPE;
                let mut members = Vec::new();
                for &child_off in &die.children {
                    if let Some(child) = raw_dies.get(&child_off)
                        && child.tag == DW_TAG_MEMBER
                    {
                        members.push(parse_member_die(child, raw_dies));
                    }
                }
                self.types.insert(
                    die.offset,
                    TypeNode::Composite {
                        name,
                        byte_size,
                        is_union,
                        members,
                    },
                );
            }
            DW_TAG_ARRAY_TYPE => {
                let element = die.attr_ref(DW_AT_TYPE);
                let mut dimensions = Vec::new();
                for &child_off in &die.children {
                    if let Some(child) = raw_dies.get(&child_off)
                        && child.tag == DW_TAG_SUBRANGE_TYPE
                    {
                        let count = if let Some(c) = child.attr_u64(DW_AT_COUNT) {
                            Some(c as u32)
                        } else if let Some(upper) = child.attr_i64(DW_AT_UPPER_BOUND) {
                            let lower = child.attr_i64(DW_AT_LOWER_BOUND).unwrap_or(0);
                            if upper >= lower {
                                let len = i128::from(upper) - i128::from(lower) + 1;
                                u32::try_from(len).ok()
                            } else {
                                Some(0)
                            }
                        } else {
                            None
                        };
                        if let Some(dim) = count {
                            dimensions.push(dim);
                        }
                    }
                }
                self.types.insert(
                    die.offset,
                    TypeNode::Array {
                        element,
                        dimensions,
                    },
                );
            }
            _ => {}
        }
    }

    fn collect_variables(
        &mut self,
        die_off: usize,
        raw_dies: &BTreeMap<usize, RawDie<'_>>,
        scope_prefix: &mut Vec<String>,
    ) {
        let Some(die) = raw_dies.get(&die_off) else {
            return;
        };

        let pushed_scope = match die.tag {
            DW_TAG_NAMESPACE | DW_TAG_MODULE | DW_TAG_STRUCTURE_TYPE | DW_TAG_CLASS_TYPE => {
                if let Some(name) = die.attr_str_bytes(DW_AT_NAME)
                    && !name.is_empty()
                {
                    scope_prefix.push(String::from_utf8_lossy(name).into_owned());
                    true
                } else {
                    false
                }
            }
            _ => false,
        };

        if die.tag == DW_TAG_VARIABLE && !die.attr_flag(DW_AT_DECLARATION) {
            self.record_variable_die(die, raw_dies, scope_prefix);
        }

        for &child_off in &die.children {
            self.collect_variables(child_off, raw_dies, scope_prefix);
        }

        if pushed_scope {
            scope_prefix.pop();
        }
    }

    fn record_variable_die(
        &mut self,
        die: &RawDie<'_>,
        raw_dies: &BTreeMap<usize, RawDie<'_>>,
        scope_prefix: &[String],
    ) {
        let Some(loc) = die.get_attr(DW_AT_LOCATION) else {
            return;
        };
        let Some(parsed_loc) = parse_static_location(loc, die.address_size) else {
            return;
        };

        let spec_die = die
            .attr_ref(DW_AT_SPECIFICATION)
            .or_else(|| die.attr_ref(DW_AT_ABSTRACT_ORIGIN))
            .and_then(|off| raw_dies.get(&off));

        let name = die
            .attr_str_bytes(DW_AT_NAME)
            .or_else(|| spec_die.and_then(|s| s.attr_str_bytes(DW_AT_NAME)))
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let linkage_name = die
            .attr_str_bytes(DW_AT_LINKAGE_NAME)
            .or_else(|| die.attr_str_bytes(DW_AT_MIPS_LINKAGE_NAME))
            .or_else(|| {
                spec_die.and_then(|s| {
                    s.attr_str_bytes(DW_AT_LINKAGE_NAME)
                        .or_else(|| s.attr_str_bytes(DW_AT_MIPS_LINKAGE_NAME))
                })
            })
            .map(|b| String::from_utf8_lossy(b).into_owned());
        let type_offset = die
            .attr_ref(DW_AT_TYPE)
            .or_else(|| spec_die.and_then(|s| s.attr_ref(DW_AT_TYPE)));

        if name.is_empty() && linkage_name.is_none() {
            return;
        }

        let qualified_name = if scope_prefix.is_empty() || name.is_empty() {
            name.clone()
        } else {
            format!("{}::{name}", scope_prefix.join("::"))
        };

        match parsed_loc {
            StaticLocation::Tombstone => {
                let canonical = linkage_name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| (!qualified_name.is_empty()).then_some(qualified_name.as_str()))
                    .or_else(|| (!name.is_empty()).then_some(name.as_str()));
                if let Some(canon) = canonical {
                    self.tombstone_vars.insert(canon.to_string());
                }
                if !name.is_empty() {
                    self.tombstones.insert(name);
                }
                if !qualified_name.is_empty() {
                    self.tombstones.insert(qualified_name);
                }
                if let Some(link) = linkage_name {
                    self.tombstones.insert(link);
                }
            }
            StaticLocation::Address(address) => {
                let idx = self.variables.len();
                if let Some(ref link) = linkage_name {
                    self.by_linkage.entry(link.clone()).or_insert(idx);
                }
                if !qualified_name.is_empty() {
                    self.by_qualified
                        .entry(qualified_name.clone())
                        .or_insert(idx);
                }
                if !name.is_empty() {
                    self.by_name.entry(name.clone()).or_insert(idx);
                }
                self.variables.push(DwarfVariable {
                    name,
                    qualified_name,
                    linkage_name,
                    address,
                    type_offset,
                });
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathStep {
    Member(String),
    Index(u32),
}

fn parse_symbol_path(expr: &str) -> Result<(String, Vec<PathStep>), DwarfResolveError> {
    let bytes = expr.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Base symbol name may contain C++/Rust `::`, `$`, `@`, `_`, alphanumerics, etc.
    // Stops at `.` or `[`.
    while i < len && bytes[i] != b'.' && bytes[i] != b'[' {
        i += 1;
    }
    let base = expr[..i].trim();
    if base.is_empty() {
        return Err(DwarfResolveError::InvalidExpression {
            expr: expr.to_string(),
            reason: "missing base symbol name".to_string(),
        });
    }

    let mut steps = Vec::new();
    while i < len {
        match bytes[i] {
            b'.' => {
                i += 1;
                let start = i;
                while i < len && bytes[i] != b'.' && bytes[i] != b'[' {
                    i += 1;
                }
                let field = expr[start..i].trim();
                if field.is_empty() {
                    return Err(DwarfResolveError::InvalidExpression {
                        expr: expr.to_string(),
                        reason: "empty struct member name after '.'".to_string(),
                    });
                }
                steps.push(PathStep::Member(field.to_string()));
            }
            b'[' => {
                i += 1;
                let start = i;
                while i < len && bytes[i] != b']' {
                    i += 1;
                }
                if i >= len || bytes[i] != b']' {
                    return Err(DwarfResolveError::InvalidExpression {
                        expr: expr.to_string(),
                        reason: "unclosed '[' in array index".to_string(),
                    });
                }
                let idx_str = expr[start..i].trim();
                let idx =
                    idx_str
                        .parse::<u32>()
                        .map_err(|_| DwarfResolveError::InvalidExpression {
                            expr: expr.to_string(),
                            reason: format!("invalid array index '{idx_str}'"),
                        })?;
                i += 1; // consume ']'
                steps.push(PathStep::Index(idx));
            }
            other => {
                return Err(DwarfResolveError::InvalidExpression {
                    expr: expr.to_string(),
                    reason: format!("unexpected character '{}'", other as char),
                });
            }
        }
    }

    Ok((base.to_string(), steps))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StaticLocation {
    Address(u32),
    Tombstone,
}

fn parse_static_location(attr: &AttrValue<'_>, address_size: u8) -> Option<StaticLocation> {
    let AttrValue::Block(bytes) = *attr else {
        return None;
    };
    let addr_len = usize::from(address_size);
    if bytes.len() < 1 + addr_len || bytes[0] != DW_OP_ADDR {
        return None;
    }
    let raw_addr = if addr_len == 4 {
        u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]])
    } else {
        let low = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
        let high = u32::from_le_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]);
        if high != 0 && high != 0xffff_ffff {
            return None;
        }
        low
    };
    if raw_addr == DWARF_TOMBSTONE_ADDR {
        return Some(StaticLocation::Tombstone);
    }

    let mut pos = 1 + addr_len;
    let mut final_addr = u64::from(raw_addr);
    while pos < bytes.len() {
        if bytes[pos] == DW_OP_PLUS_UCONST {
            pos += 1;
            let addend = read_uleb128(bytes, &mut pos, bytes.len()).ok()?;
            final_addr = final_addr.checked_add(addend)?;
        } else {
            // Unsupported/dynamic DWARF expression opcode (not a static address).
            return None;
        }
    }

    u32::try_from(final_addr).ok().map(StaticLocation::Address)
}

fn parse_member_die(child: &RawDie<'_>, raw_dies: &BTreeMap<usize, RawDie<'_>>) -> DwarfMember {
    let name = child.attr_string(DW_AT_NAME).unwrap_or_default();
    let type_offset = child.attr_ref(DW_AT_TYPE);

    let explicit_member_loc =
        parse_data_member_location(child.get_attr(DW_AT_DATA_MEMBER_LOCATION));
    let bit_size = child.attr_u64(DW_AT_BIT_SIZE).map(|v| v as u32);
    let data_bit_offset = child.attr_u64(DW_AT_DATA_BIT_OFFSET).map(|v| v as u32);
    let legacy_bit_offset = child.attr_u64(DW_AT_BIT_OFFSET).map(|v| v as u32);

    // Determine storage unit byte size for bitfields (from DW_AT_byte_size or member's type).
    let storage_bytes = child
        .attr_u64(DW_AT_BYTE_SIZE)
        .map(|v| v as u32)
        .or_else(|| resolve_raw_type_byte_size(type_offset, raw_dies, 0))
        .unwrap_or(4);

    if let Some(bs) = bit_size {
        if let Some(dbo) = data_bit_offset {
            // DWARF v4/v5 DW_AT_data_bit_offset: bit offset from start of containing struct.
            let unit_bits = storage_bytes.saturating_mul(8).max(8);
            let unit_index = dbo / unit_bits;
            let byte_offset = explicit_member_loc.unwrap_or(unit_index * storage_bytes);
            let bit_shift = dbo.saturating_sub(byte_offset.saturating_mul(8));
            let bit_mask = compute_bit_mask(bs, bit_shift);
            return DwarfMember {
                name,
                byte_offset,
                type_offset,
                bitfield: Some(BitfieldInfo {
                    bit_size: bs,
                    bit_shift,
                    bit_mask,
                }),
            };
        } else if let Some(bo) = legacy_bit_offset {
            // DWARF v2/v3/v4 DW_AT_bit_offset: offset from MSB of storage unit.
            let unit_bits = storage_bytes.saturating_mul(8).max(8);
            let bit_shift = unit_bits.saturating_sub(bo).saturating_sub(bs);
            let bit_mask = compute_bit_mask(bs, bit_shift);
            return DwarfMember {
                name,
                byte_offset: explicit_member_loc.unwrap_or(0),
                type_offset,
                bitfield: Some(BitfieldInfo {
                    bit_size: bs,
                    bit_shift,
                    bit_mask,
                }),
            };
        }
    }

    DwarfMember {
        name,
        byte_offset: explicit_member_loc.unwrap_or(0),
        type_offset,
        bitfield: None,
    }
}

fn compute_bit_mask(bit_size: u32, bit_shift: u32) -> u64 {
    if bit_size == 0 || bit_shift >= 64 {
        return 0;
    }
    let width_mask = if bit_size >= 64 {
        u64::MAX
    } else {
        (1u64 << bit_size) - 1
    };
    width_mask.wrapping_shl(bit_shift)
}

fn parse_data_member_location(attr: Option<&AttrValue<'_>>) -> Option<u32> {
    match *attr? {
        AttrValue::Unsigned(v) => u32::try_from(v).ok(),
        AttrValue::Signed(v) => u32::try_from(v).ok(),
        AttrValue::Block(bytes) => {
            if bytes.first() == Some(&DW_OP_PLUS_UCONST) {
                let mut pos = 1usize;
                let off = read_uleb128(bytes, &mut pos, bytes.len()).ok()?;
                u32::try_from(off).ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn decode_scalar_encoding(raw: u64) -> ScalarEncoding {
    match raw {
        DW_ATE_BOOLEAN => ScalarEncoding::Boolean,
        DW_ATE_SIGNED | DW_ATE_SIGNED_CHAR => ScalarEncoding::Signed,
        DW_ATE_UNSIGNED | DW_ATE_UNSIGNED_CHAR | DW_ATE_UTF => ScalarEncoding::Unsigned,
        DW_ATE_FLOAT => ScalarEncoding::Float,
        DW_ATE_ADDRESS => ScalarEncoding::Address,
        other => ScalarEncoding::Unknown(other),
    }
}

fn resolve_raw_type_encoding(
    type_off: Option<usize>,
    raw_dies: &BTreeMap<usize, RawDie<'_>>,
    depth: usize,
) -> Option<ScalarEncoding> {
    if depth > MAX_TYPE_DEPTH {
        return None;
    }
    let die = raw_dies.get(&type_off?)?;
    if let Some(enc) = die.attr_u64(DW_AT_ENCODING) {
        return Some(decode_scalar_encoding(enc));
    }
    match die.tag {
        DW_TAG_TYPEDEF
        | DW_TAG_CONST_TYPE
        | DW_TAG_VOLATILE_TYPE
        | DW_TAG_RESTRICT_TYPE
        | DW_TAG_ATOMIC_TYPE
        | DW_TAG_ENUMERATION_TYPE => {
            resolve_raw_type_encoding(die.attr_ref(DW_AT_TYPE), raw_dies, depth + 1)
        }
        _ => None,
    }
}

fn parse_enumerator_value(
    attr: Option<&AttrValue<'_>>,
    is_signed: bool,
    byte_size: u32,
) -> Option<i128> {
    match *attr? {
        AttrValue::Signed(v) => Some(i128::from(v)),
        AttrValue::Unsigned(v) => {
            if is_signed {
                match byte_size {
                    1 if v <= u64::from(u8::MAX) => Some(i128::from((v as u8) as i8)),
                    2 if v <= u64::from(u16::MAX) => Some(i128::from((v as u16) as i16)),
                    4 if v <= u64::from(u32::MAX) => Some(i128::from((v as u32) as i32)),
                    8 => Some(i128::from(v as i64)),
                    _ => Some(i128::from(v)),
                }
            } else {
                Some(i128::from(v))
            }
        }
        _ => None,
    }
}

fn resolve_raw_type_byte_size(
    type_off: Option<usize>,
    raw_dies: &BTreeMap<usize, RawDie<'_>>,
    depth: usize,
) -> Option<u32> {
    if depth > MAX_TYPE_DEPTH {
        return None;
    }
    let die = raw_dies.get(&type_off?)?;
    if let Some(sz) = die.attr_u64(DW_AT_BYTE_SIZE) {
        return u32::try_from(sz).ok();
    }
    match die.tag {
        DW_TAG_TYPEDEF
        | DW_TAG_CONST_TYPE
        | DW_TAG_VOLATILE_TYPE
        | DW_TAG_RESTRICT_TYPE
        | DW_TAG_ATOMIC_TYPE
        | DW_TAG_ENUMERATION_TYPE => {
            resolve_raw_type_byte_size(die.attr_ref(DW_AT_TYPE), raw_dies, depth + 1)
        }
        DW_TAG_POINTER_TYPE => Some(u32::from(die.address_size)),
        _ => None,
    }
}

fn find_section_data<'a>(
    bytes: &'a [u8],
    sections: &[Elf32Shdr],
    name: &str,
) -> Result<Option<&'a [u8]>, String> {
    for sh in sections {
        if sh.name == name {
            let off = sh.sh_offset as usize;
            let sz = sh.sh_size as usize;
            let slice = off
                .checked_add(sz)
                .and_then(|end| bytes.get(off..end))
                .ok_or_else(|| format!("ELF32 section '{name}' out of bounds"))?;
            return Ok(Some(slice));
        }
    }
    Ok(None)
}

fn parse_abbrev_table(
    debug_abbrev: &[u8],
    offset: usize,
    limits: DwarfLimits,
    total_abbrev_decls: &mut usize,
) -> Result<BTreeMap<u64, AbbrevDecl>, String> {
    if offset > debug_abbrev.len() {
        return Err(format!(
            "DWARF .debug_abbrev offset 0x{offset:x} out of bounds (size 0x{:x})",
            debug_abbrev.len()
        ));
    }
    let mut cursor = offset;
    let end = debug_abbrev.len();
    let mut table = BTreeMap::new();
    let mut decl_count = 0usize;

    while cursor < end {
        let decl_offset = cursor;
        let code = read_uleb128(debug_abbrev, &mut cursor, end)?;
        if code == 0 {
            break;
        }
        if decl_count >= limits.max_abbrev_decls_per_table {
            return Err(format!(
                "DWARF abbreviation declaration count exceeds limit ({}) at .debug_abbrev offset 0x{decl_offset:x}",
                limits.max_abbrev_decls_per_table
            ));
        }
        let next_total_abbrev_decls = total_abbrev_decls.checked_add(1).ok_or_else(|| {
            format!(
                "DWARF total abbreviation declaration count exceeds limit ({}) at .debug_abbrev offset 0x{decl_offset:x}",
                limits.max_total_abbrev_decls
            )
        })?;
        if next_total_abbrev_decls > limits.max_total_abbrev_decls {
            return Err(format!(
                "DWARF total abbreviation declaration count exceeds limit ({}) at .debug_abbrev offset 0x{decl_offset:x}",
                limits.max_total_abbrev_decls
            ));
        }
        decl_count += 1;
        *total_abbrev_decls = next_total_abbrev_decls;

        let tag = read_uleb128(debug_abbrev, &mut cursor, end)?;
        if cursor >= end {
            return Err("truncated DWARF .debug_abbrev entry".to_string());
        }
        let has_children = debug_abbrev[cursor] != 0;
        cursor += 1;

        let mut attrs = Vec::new();
        loop {
            let attr_offset = cursor;
            let attr_name = read_uleb128(debug_abbrev, &mut cursor, end)?;
            let attr_form = read_uleb128(debug_abbrev, &mut cursor, end)?;
            if attr_name == 0 && attr_form == 0 {
                break;
            }
            if attrs.len() >= limits.max_attrs_per_abbrev {
                return Err(format!(
                    "DWARF abbreviation attribute count exceeds limit ({}) at .debug_abbrev offset 0x{attr_offset:x}",
                    limits.max_attrs_per_abbrev
                ));
            }
            let implicit_const = if attr_form == DW_FORM_IMPLICIT_CONST {
                read_sleb128(debug_abbrev, &mut cursor, end)?
            } else {
                0
            };
            attrs.push(AbbrevAttr {
                name: attr_name,
                form: attr_form,
                implicit_const,
                is_consumed: is_consumed_attr(attr_name),
            });
        }

        table.insert(
            code,
            AbbrevDecl {
                tag,
                has_children,
                is_consumed_tag: is_consumed_tag(tag),
                attrs,
            },
        );
    }

    Ok(table)
}

struct AttrReadCtx<'a> {
    data: &'a [u8],
    cu_start: usize,
    cu_end: usize,
    address_size: u8,
    debug_str: &'a [u8],
    debug_line_str: &'a [u8],
}

fn skip_attr_value(
    ctx: &AttrReadCtx<'_>,
    cursor: &mut usize,
    attr: &AbbrevAttr,
) -> Result<(), String> {
    let data = ctx.data;
    let cu_start = ctx.cu_start;
    let cu_end = ctx.cu_end;
    let address_size = ctx.address_size;
    let mut form = attr.form;
    if form == DW_FORM_INDIRECT {
        form = read_uleb128(data, cursor, cu_end)?;
    }

    match form {
        DW_FORM_ADDR => {
            let _ = take_bytes(data, cursor, cu_end, usize::from(address_size))?;
            Ok(())
        }
        DW_FORM_DATA1 | DW_FORM_FLAG | DW_FORM_STRX1 | DW_FORM_ADDRX1 => {
            let _ = take_bytes(data, cursor, cu_end, 1)?;
            Ok(())
        }
        DW_FORM_DATA2 | DW_FORM_STRX2 | DW_FORM_ADDRX2 => {
            let _ = take_bytes(data, cursor, cu_end, 2)?;
            Ok(())
        }
        DW_FORM_STRX3 | DW_FORM_ADDRX3 => {
            let _ = take_bytes(data, cursor, cu_end, 3)?;
            Ok(())
        }
        DW_FORM_DATA4 | DW_FORM_SEC_OFFSET | DW_FORM_STRP | DW_FORM_LINE_STRP
        | DW_FORM_STRP_SUP | DW_FORM_REF_ADDR | DW_FORM_REF_SUP4 | DW_FORM_STRX4
        | DW_FORM_ADDRX4 => {
            let _ = take_bytes(data, cursor, cu_end, 4)?;
            Ok(())
        }
        DW_FORM_DATA8 | DW_FORM_REF_SIG8 | DW_FORM_REF_SUP8 => {
            let _ = take_bytes(data, cursor, cu_end, 8)?;
            Ok(())
        }
        DW_FORM_DATA16 => {
            let _ = take_bytes(data, cursor, cu_end, 16)?;
            Ok(())
        }
        DW_FORM_UDATA | DW_FORM_STRX | DW_FORM_ADDRX | DW_FORM_LOCLISTX | DW_FORM_RNGLISTX => {
            let _ = read_uleb128(data, cursor, cu_end)?;
            Ok(())
        }
        DW_FORM_SDATA => {
            let _ = read_sleb128(data, cursor, cu_end)?;
            Ok(())
        }
        DW_FORM_IMPLICIT_CONST | DW_FORM_FLAG_PRESENT => Ok(()),
        DW_FORM_STRING => {
            let start = *cursor;
            let tail = &data[start..cu_end];
            let nul = tail
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| "unterminated DW_FORM_string".to_string())?;
            *cursor = start + nul + 1;
            Ok(())
        }
        DW_FORM_BLOCK1 => {
            let len = usize::from(take_bytes(data, cursor, cu_end, 1)?[0]);
            let _ = take_bytes(data, cursor, cu_end, len)?;
            Ok(())
        }
        DW_FORM_BLOCK2 => {
            let s = take_bytes(data, cursor, cu_end, 2)?;
            let len = usize::from(u16::from_le_bytes([s[0], s[1]]));
            let _ = take_bytes(data, cursor, cu_end, len)?;
            Ok(())
        }
        DW_FORM_BLOCK4 => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let len = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
            let _ = take_bytes(data, cursor, cu_end, len)?;
            Ok(())
        }
        DW_FORM_BLOCK | DW_FORM_EXPRLOC => {
            let len = read_uleb128(data, cursor, cu_end)? as usize;
            let _ = take_bytes(data, cursor, cu_end, len)?;
            Ok(())
        }
        DW_FORM_REF1 => {
            let rel = usize::from(take_bytes(data, cursor, cu_end, 1)?[0]);
            let _ = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref1 offset overflow".to_string())?;
            Ok(())
        }
        DW_FORM_REF2 => {
            let s = take_bytes(data, cursor, cu_end, 2)?;
            let rel = usize::from(u16::from_le_bytes([s[0], s[1]]));
            let _ = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref2 offset overflow".to_string())?;
            Ok(())
        }
        DW_FORM_REF4 => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let rel = usize::try_from(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                .map_err(|_| "DWARF DW_FORM_ref4 offset overflow".to_string())?;
            let _ = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref4 offset overflow".to_string())?;
            Ok(())
        }
        DW_FORM_REF8 => {
            let s = take_bytes(data, cursor, cu_end, 8)?;
            let rel_u64 = u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
            let rel = usize::try_from(rel_u64)
                .map_err(|_| "DWARF DW_FORM_ref8 offset overflow".to_string())?;
            let _ = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref8 offset overflow".to_string())?;
            Ok(())
        }
        DW_FORM_REF_UDATA => {
            let rel_u64 = read_uleb128(data, cursor, cu_end)?;
            let rel = usize::try_from(rel_u64)
                .map_err(|_| "DWARF DW_FORM_ref_udata offset overflow".to_string())?;
            let _ = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref_udata offset overflow".to_string())?;
            Ok(())
        }
        other => Err(format!("unsupported DWARF attribute form 0x{other:02x}")),
    }
}

fn read_attr_value<'a>(
    ctx: &AttrReadCtx<'a>,
    cursor: &mut usize,
    attr: &AbbrevAttr,
) -> Result<AttrValue<'a>, String> {
    let data = ctx.data;
    let cu_start = ctx.cu_start;
    let cu_end = ctx.cu_end;
    let address_size = ctx.address_size;
    let debug_str = ctx.debug_str;
    let debug_line_str = ctx.debug_line_str;
    let mut form = attr.form;
    let implicit_const = attr.implicit_const;
    if form == DW_FORM_INDIRECT {
        form = read_uleb128(data, cursor, cu_end)?;
    }

    match form {
        DW_FORM_ADDR => {
            let sz = usize::from(address_size);
            let slice = take_bytes(data, cursor, cu_end, sz)?;
            let addr = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
            Ok(AttrValue::Address(u64::from(addr)))
        }
        DW_FORM_DATA1 => {
            let b = take_bytes(data, cursor, cu_end, 1)?[0];
            Ok(AttrValue::Unsigned(u64::from(b)))
        }
        DW_FORM_DATA2 => {
            let s = take_bytes(data, cursor, cu_end, 2)?;
            Ok(AttrValue::Unsigned(u64::from(u16::from_le_bytes([
                s[0], s[1],
            ]))))
        }
        DW_FORM_DATA4 | DW_FORM_SEC_OFFSET => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            Ok(AttrValue::Unsigned(u64::from(u32::from_le_bytes([
                s[0], s[1], s[2], s[3],
            ]))))
        }
        DW_FORM_DATA8 => {
            let s = take_bytes(data, cursor, cu_end, 8)?;
            Ok(AttrValue::Unsigned(u64::from_le_bytes([
                s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
            ])))
        }
        DW_FORM_DATA16 => {
            let _ = take_bytes(data, cursor, cu_end, 16)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_UDATA => {
            let v = read_uleb128(data, cursor, cu_end)?;
            Ok(AttrValue::Unsigned(v))
        }
        DW_FORM_SDATA => {
            let v = read_sleb128(data, cursor, cu_end)?;
            Ok(AttrValue::Signed(v))
        }
        DW_FORM_IMPLICIT_CONST => Ok(AttrValue::Signed(implicit_const)),
        DW_FORM_FLAG => {
            let b = take_bytes(data, cursor, cu_end, 1)?[0];
            Ok(AttrValue::Flag(b != 0))
        }
        DW_FORM_FLAG_PRESENT => Ok(AttrValue::Flag(true)),
        DW_FORM_STRING => {
            let start = *cursor;
            let tail = &data[start..cu_end];
            let nul = tail
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| "unterminated DW_FORM_string".to_string())?;
            *cursor = start + nul + 1;
            Ok(AttrValue::String(&tail[..nul]))
        }
        DW_FORM_STRP => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let off = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
            Ok(AttrValue::String(read_cstr_bytes(debug_str, off)))
        }
        DW_FORM_LINE_STRP => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let off = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
            Ok(AttrValue::String(read_cstr_bytes(debug_line_str, off)))
        }
        DW_FORM_STRP_SUP => {
            let _ = take_bytes(data, cursor, cu_end, 4)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_BLOCK1 => {
            let len = usize::from(take_bytes(data, cursor, cu_end, 1)?[0]);
            let bytes = take_bytes(data, cursor, cu_end, len)?;
            Ok(AttrValue::Block(bytes))
        }
        DW_FORM_BLOCK2 => {
            let s = take_bytes(data, cursor, cu_end, 2)?;
            let len = usize::from(u16::from_le_bytes([s[0], s[1]]));
            let bytes = take_bytes(data, cursor, cu_end, len)?;
            Ok(AttrValue::Block(bytes))
        }
        DW_FORM_BLOCK4 => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let len = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
            let bytes = take_bytes(data, cursor, cu_end, len)?;
            Ok(AttrValue::Block(bytes))
        }
        DW_FORM_BLOCK | DW_FORM_EXPRLOC => {
            let len = read_uleb128(data, cursor, cu_end)? as usize;
            let bytes = take_bytes(data, cursor, cu_end, len)?;
            Ok(AttrValue::Block(bytes))
        }
        DW_FORM_REF1 => {
            let rel = usize::from(take_bytes(data, cursor, cu_end, 1)?[0]);
            let target = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref1 offset overflow".to_string())?;
            Ok(AttrValue::DieRef(target))
        }
        DW_FORM_REF2 => {
            let s = take_bytes(data, cursor, cu_end, 2)?;
            let rel = usize::from(u16::from_le_bytes([s[0], s[1]]));
            let target = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref2 offset overflow".to_string())?;
            Ok(AttrValue::DieRef(target))
        }
        DW_FORM_REF4 => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let rel = usize::try_from(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                .map_err(|_| "DWARF DW_FORM_ref4 offset overflow".to_string())?;
            let target = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref4 offset overflow".to_string())?;
            Ok(AttrValue::DieRef(target))
        }
        DW_FORM_REF8 => {
            let s = take_bytes(data, cursor, cu_end, 8)?;
            let rel_u64 = u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
            let rel = usize::try_from(rel_u64)
                .map_err(|_| "DWARF DW_FORM_ref8 offset overflow".to_string())?;
            let target = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref8 offset overflow".to_string())?;
            Ok(AttrValue::DieRef(target))
        }
        DW_FORM_REF_UDATA => {
            let rel_u64 = read_uleb128(data, cursor, cu_end)?;
            let rel = usize::try_from(rel_u64)
                .map_err(|_| "DWARF DW_FORM_ref_udata offset overflow".to_string())?;
            let target = cu_start
                .checked_add(rel)
                .ok_or_else(|| "DWARF DW_FORM_ref_udata offset overflow".to_string())?;
            Ok(AttrValue::DieRef(target))
        }
        DW_FORM_REF_ADDR => {
            let s = take_bytes(data, cursor, cu_end, 4)?;
            let abs = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
            Ok(AttrValue::DieRef(abs))
        }
        DW_FORM_REF_SUP4 => {
            let _ = take_bytes(data, cursor, cu_end, 4)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_REF_SIG8 | DW_FORM_REF_SUP8 => {
            let _ = take_bytes(data, cursor, cu_end, 8)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_STRX | DW_FORM_ADDRX | DW_FORM_LOCLISTX | DW_FORM_RNGLISTX => {
            let _ = read_uleb128(data, cursor, cu_end)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_STRX1 | DW_FORM_ADDRX1 => {
            let _ = take_bytes(data, cursor, cu_end, 1)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_STRX2 | DW_FORM_ADDRX2 => {
            let _ = take_bytes(data, cursor, cu_end, 2)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_STRX3 | DW_FORM_ADDRX3 => {
            let _ = take_bytes(data, cursor, cu_end, 3)?;
            Ok(AttrValue::Skip)
        }
        DW_FORM_STRX4 | DW_FORM_ADDRX4 => {
            let _ = take_bytes(data, cursor, cu_end, 4)?;
            Ok(AttrValue::Skip)
        }
        other => Err(format!("unsupported DWARF attribute form 0x{other:02x}")),
    }
}

fn take_bytes<'a>(
    data: &'a [u8],
    cursor: &mut usize,
    limit: usize,
    len: usize,
) -> Result<&'a [u8], String> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| "DWARF cursor overflow".to_string())?;
    if end > limit || end > data.len() {
        return Err(format!(
            "truncated DWARF section at offset 0x{:x} (needed {len} bytes)",
            *cursor
        ));
    }
    let slice = &data[*cursor..end];
    *cursor = end;
    Ok(slice)
}

fn read_uleb128(data: &[u8], cursor: &mut usize, limit: usize) -> Result<u64, String> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        if *cursor >= limit || *cursor >= data.len() {
            return Err("truncated ULEB128 in DWARF section".to_string());
        }
        let byte = data[*cursor];
        *cursor += 1;
        if shift >= 64 {
            return Err("ULEB128 overflow in DWARF section".to_string());
        }
        result |= u64::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
    }
}

fn format_cu_file_path(name: &str, comp_dir: Option<&str>) -> String {
    if name.starts_with('/') || name.starts_with('\\') {
        return name.to_string();
    }
    match comp_dir {
        Some(dir) if !dir.is_empty() => format!("{}/{name}", dir.trim_end_matches('/')),
        _ => name.to_string(),
    }
}

const MAX_DEBUG_RANGES_PER_CU: usize = 4096;
const MAX_DEBUG_RANGE_STEPS_PER_CU: usize = 8192;

fn parse_debug_ranges_entry(
    debug_ranges: &[u8],
    offset: usize,
    initial_base: u32,
    out: &mut Vec<(u32, u32)>,
) {
    let mut cursor = offset;
    let mut base = initial_base;
    let mut steps = 0usize;
    while steps < MAX_DEBUG_RANGE_STEPS_PER_CU && out.len() < MAX_DEBUG_RANGES_PER_CU {
        let Ok(slice) = take_bytes(debug_ranges, &mut cursor, debug_ranges.len(), 8) else {
            break;
        };
        steps += 1;
        let begin = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        let end = u32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
        if begin == 0 && end == 0 {
            break;
        }
        if begin == DWARF_TOMBSTONE_ADDR {
            base = end;
            continue;
        }
        if let (Some(abs_begin), Some(abs_end)) = (base.checked_add(begin), base.checked_add(end))
            && abs_begin != DWARF_TOMBSTONE_ADDR
            && abs_end > abs_begin
        {
            out.push((abs_begin, abs_end));
        }
    }
}

fn parse_debug_rnglists_entry(
    debug_rnglists: &[u8],
    offset: usize,
    initial_base: u32,
    out: &mut Vec<(u32, u32)>,
) {
    let mut cursor = offset;
    let mut base = initial_base;
    let limit = debug_rnglists.len();
    let mut steps = 0usize;
    while cursor < limit
        && steps < MAX_DEBUG_RANGE_STEPS_PER_CU
        && out.len() < MAX_DEBUG_RANGES_PER_CU
    {
        steps += 1;
        let kind = debug_rnglists[cursor];
        cursor += 1;
        match kind {
            DW_RLE_END_OF_LIST => break,
            DW_RLE_BASE_ADDRESS => {
                let Ok(slice) = take_bytes(debug_rnglists, &mut cursor, limit, 4) else {
                    break;
                };
                base = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
            }
            DW_RLE_OFFSET_PAIR => {
                let Ok(start_off) = read_uleb128(debug_rnglists, &mut cursor, limit) else {
                    break;
                };
                let Ok(end_off) = read_uleb128(debug_rnglists, &mut cursor, limit) else {
                    break;
                };
                if let (Ok(start_u32), Ok(end_u32)) =
                    (u32::try_from(start_off), u32::try_from(end_off))
                    && let (Some(abs_begin), Some(abs_end)) =
                        (base.checked_add(start_u32), base.checked_add(end_u32))
                    && abs_begin != DWARF_TOMBSTONE_ADDR
                    && abs_end > abs_begin
                {
                    out.push((abs_begin, abs_end));
                }
            }
            DW_RLE_START_END => {
                let Ok(slice) = take_bytes(debug_rnglists, &mut cursor, limit, 8) else {
                    break;
                };
                let abs_begin = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
                let abs_end = u32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
                if abs_begin != DWARF_TOMBSTONE_ADDR && abs_end > abs_begin {
                    out.push((abs_begin, abs_end));
                }
            }
            DW_RLE_START_LENGTH => {
                let Ok(slice) = take_bytes(debug_rnglists, &mut cursor, limit, 4) else {
                    break;
                };
                let abs_begin = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
                let Ok(len) = read_uleb128(debug_rnglists, &mut cursor, limit) else {
                    break;
                };
                if let Ok(len_u32) = u32::try_from(len)
                    && let Some(abs_end) = abs_begin.checked_add(len_u32)
                    && abs_begin != DWARF_TOMBSTONE_ADDR
                    && abs_end > abs_begin
                {
                    out.push((abs_begin, abs_end));
                }
            }
            _ => break,
        }
    }
}

fn read_sleb128(data: &[u8], cursor: &mut usize, limit: usize) -> Result<i64, String> {
    let mut result = 0i64;
    let mut shift = 0u32;
    loop {
        if *cursor >= limit || *cursor >= data.len() {
            return Err("truncated SLEB128 in DWARF section".to_string());
        }
        let byte = data[*cursor];
        *cursor += 1;
        if shift >= 64 {
            return Err("SLEB128 overflow in DWARF section".to_string());
        }
        result |= i64::from(byte & 0x7f) << shift;
        shift += 7;
        if (byte & 0x80) == 0 {
            if shift < 64 && (byte & 0x40) != 0 {
                result |= !0i64 << shift;
            }
            return Ok(result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{Elf32Builder, SectionSpec};
    use crate::{EM_TRICORE, EM_V800, ET_EXEC};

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

    fn push_sleb(buf: &mut Vec<u8>, mut val: i64) {
        loop {
            let b = (val & 0x7f) as u8;
            val >>= 7;
            let done = (val == 0 && (b & 0x40) == 0) || (val == -1 && (b & 0x40) != 0);
            buf.push(if done { b } else { b | 0x80 });
            if done {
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

    fn push_expr_addr(buf: &mut Vec<u8>, addr: u32) {
        buf.push(5); // exprloc length
        buf.push(DW_OP_ADDR);
        buf.extend_from_slice(&addr.to_le_bytes());
    }

    fn push_str_table(strtab: &mut Vec<u8>, s: &str) -> u32 {
        let off = strtab.len() as u32;
        strtab.extend_from_slice(s.as_bytes());
        strtab.push(0);
        off
    }

    /// Build a rich DWARF v4 ELF32 fixture for TriCore (`EM_TRICORE`) containing:
    /// - scalar `g_rpm: u16` at `0x7000_0100`
    /// - scalar `g_temp: f32` at `0x7000_0104`
    /// - pointer `g_ptr: *u32` at `0x7000_0108`
    /// - nested struct `g_ecu` at `0x7000_0200` with `motor.rpm` (+0), `motor.torque` (+4),
    ///   legacy DWARF v4 bitfield `flags.overtemp` (bit 0, 1 bit -> mask 0x1) and
    ///   `flags.mode` (bits 1..4, 3 bits -> mask 0xe)
    /// - 2D array `g_map: i16[2][3]` at `0x8001_0000`
    /// - dead-stripped variable `g_dead` with `0xffffffff` tombstone
    fn build_tricore_dwarf4_elf() -> Vec<u8> {
        let mut abbrev = Vec::new();
        // 1: CU
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(DW_AT_NAME, DW_FORM_STRP)]);
        // 2: base_type
        push_abbrev(
            &mut abbrev,
            2,
            DW_TAG_BASE_TYPE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_ENCODING, DW_FORM_DATA1),
            ],
        );
        // 3: pointer_type
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_POINTER_TYPE,
            false,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 4: variable
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        // 5: structure_type
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        // 6: member (plain)
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_DATA1),
            ],
        );
        // 7: member (DWARF v4 legacy bitfield with DW_AT_bit_offset)
        push_abbrev(
            &mut abbrev,
            7,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_BIT_SIZE, DW_FORM_DATA1),
                (DW_AT_BIT_OFFSET, DW_FORM_DATA1),
                (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_DATA1),
            ],
        );
        // 8: array_type
        push_abbrev(
            &mut abbrev,
            8,
            DW_TAG_ARRAY_TYPE,
            true,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 9: subrange_type
        push_abbrev(
            &mut abbrev,
            9,
            DW_TAG_SUBRANGE_TYPE,
            false,
            &[(DW_AT_COUNT, DW_FORM_DATA1)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu_body = Vec::new();
        // Header placeholder: 11 bytes (unit_length:4, version:2, abbrev_off:4, addr_size:1)
        let hdr_len = 11u32;

        // CU DIE
        let cu_name = push_str_table(&mut strtab, "ecu.c");
        push_uleb(&mut cu_body, 1);
        cu_body.extend_from_slice(&cu_name.to_le_bytes());

        // u16 base type
        let u16_off = hdr_len + cu_body.len() as u32;
        let s_u16 = push_str_table(&mut strtab, "uint16_t");
        push_uleb(&mut cu_body, 2);
        cu_body.extend_from_slice(&s_u16.to_le_bytes());
        cu_body.push(2);
        cu_body.push(DW_ATE_UNSIGNED as u8);

        // i16 base type
        let i16_off = hdr_len + cu_body.len() as u32;
        let s_i16 = push_str_table(&mut strtab, "int16_t");
        push_uleb(&mut cu_body, 2);
        cu_body.extend_from_slice(&s_i16.to_le_bytes());
        cu_body.push(2);
        cu_body.push(DW_ATE_SIGNED as u8);

        // f32 base type
        let f32_off = hdr_len + cu_body.len() as u32;
        let s_f32 = push_str_table(&mut strtab, "float");
        push_uleb(&mut cu_body, 2);
        cu_body.extend_from_slice(&s_f32.to_le_bytes());
        cu_body.push(4);
        cu_body.push(DW_ATE_FLOAT as u8);

        // u32 base type
        let u32_off = hdr_len + cu_body.len() as u32;
        let s_u32 = push_str_table(&mut strtab, "uint32_t");
        push_uleb(&mut cu_body, 2);
        cu_body.extend_from_slice(&s_u32.to_le_bytes());
        cu_body.push(4);
        cu_body.push(DW_ATE_UNSIGNED as u8);

        // ptr to u32
        let ptr_off = hdr_len + cu_body.len() as u32;
        push_uleb(&mut cu_body, 3);
        cu_body.extend_from_slice(&u32_off.to_le_bytes());

        // struct Motor { uint16_t rpm; float torque; } (size 8)
        let motor_off = hdr_len + cu_body.len() as u32;
        let s_motor = push_str_table(&mut strtab, "Motor");
        push_uleb(&mut cu_body, 5);
        cu_body.extend_from_slice(&s_motor.to_le_bytes());
        cu_body.push(8);
        let s_rpm = push_str_table(&mut strtab, "rpm");
        push_uleb(&mut cu_body, 6);
        cu_body.extend_from_slice(&s_rpm.to_le_bytes());
        cu_body.extend_from_slice(&u16_off.to_le_bytes());
        cu_body.push(0);
        let s_torque = push_str_table(&mut strtab, "torque");
        push_uleb(&mut cu_body, 6);
        cu_body.extend_from_slice(&s_torque.to_le_bytes());
        cu_body.extend_from_slice(&f32_off.to_le_bytes());
        cu_body.push(4);
        cu_body.push(0); // end Motor children

        // struct Flags { uint32_t overtemp:1; uint32_t mode:3; } (DWARF v4 DW_AT_bit_offset)
        let flags_off = hdr_len + cu_body.len() as u32;
        let s_flags_ty = push_str_table(&mut strtab, "Flags");
        push_uleb(&mut cu_body, 5);
        cu_body.extend_from_slice(&s_flags_ty.to_le_bytes());
        cu_body.push(4);
        // overtemp: bit_size=1, bit_offset=31 (MSB offset in 32-bit storage => LSB shift 0)
        let s_overtemp = push_str_table(&mut strtab, "overtemp");
        push_uleb(&mut cu_body, 7);
        cu_body.extend_from_slice(&s_overtemp.to_le_bytes());
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(4); // byte_size
        cu_body.push(1); // bit_size
        cu_body.push(31); // bit_offset from MSB => lsb shift 0
        cu_body.push(0); // data_member_location
        // mode: bit_size=3, bit_offset=28 (MSB offset in 32-bit storage => LSB shift 1)
        let s_mode = push_str_table(&mut strtab, "mode");
        push_uleb(&mut cu_body, 7);
        cu_body.extend_from_slice(&s_mode.to_le_bytes());
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(4);
        cu_body.push(3);
        cu_body.push(28);
        cu_body.push(0);
        cu_body.push(0); // end Flags children

        // struct Ecu { Motor motor; Flags flags; } (size 12)
        let ecu_off = hdr_len + cu_body.len() as u32;
        let s_ecu = push_str_table(&mut strtab, "Ecu");
        push_uleb(&mut cu_body, 5);
        cu_body.extend_from_slice(&s_ecu.to_le_bytes());
        cu_body.push(12);
        let s_m = push_str_table(&mut strtab, "motor");
        push_uleb(&mut cu_body, 6);
        cu_body.extend_from_slice(&s_m.to_le_bytes());
        cu_body.extend_from_slice(&motor_off.to_le_bytes());
        cu_body.push(0);
        let s_f = push_str_table(&mut strtab, "flags");
        push_uleb(&mut cu_body, 6);
        cu_body.extend_from_slice(&s_f.to_le_bytes());
        cu_body.extend_from_slice(&flags_off.to_le_bytes());
        cu_body.push(8);
        cu_body.push(0); // end Ecu children

        // int16_t[2][3]
        let map_arr_off = hdr_len + cu_body.len() as u32;
        push_uleb(&mut cu_body, 8);
        cu_body.extend_from_slice(&i16_off.to_le_bytes());
        push_uleb(&mut cu_body, 9);
        cu_body.push(2);
        push_uleb(&mut cu_body, 9);
        cu_body.push(3);
        cu_body.push(0); // end array children

        // Variables
        for (vname, ty, addr) in [
            ("g_rpm", u16_off, 0x7000_0100u32),
            ("g_temp", f32_off, 0x7000_0104),
            ("g_ptr", ptr_off, 0x7000_0108),
            ("g_ecu", ecu_off, 0x7000_0200),
            ("g_map", map_arr_off, 0x8001_0000),
            ("g_dead", u32_off, DWARF_TOMBSTONE_ADDR),
        ] {
            let s = push_str_table(&mut strtab, vname);
            push_uleb(&mut cu_body, 4);
            cu_body.extend_from_slice(&s.to_le_bytes());
            cu_body.extend_from_slice(&ty.to_le_bytes());
            push_expr_addr(&mut cu_body, addr);
        }

        cu_body.push(0); // end CU children

        let mut debug_info = Vec::new();
        let unit_length = (2 + 4 + 1 + cu_body.len()) as u32;
        debug_info.extend_from_slice(&unit_length.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes()); // DWARF v4
        debug_info.extend_from_slice(&0u32.to_le_bytes()); // abbrev_offset
        debug_info.push(4); // address_size
        debug_info.extend_from_slice(&cu_body);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        builder.build()
    }

    /// Build a DWARF v5 ELF32 fixture for RH850 (`EM_V800`) using:
    /// - DWARF v5 CU header (`DW_UT_COMPILE`)
    /// - `.debug_line_str` (`DW_FORM_line_strp`)
    /// - `DW_FORM_implicit_const`
    /// - `DW_AT_data_bit_offset` (DWARF v5 bitfields)
    /// - `DW_TAG_namespace` + `DW_AT_linkage_name`
    fn build_rh850_dwarf5_elf() -> Vec<u8> {
        let mut abbrev = Vec::new();
        // 1: CU with line_strp
        push_abbrev(
            &mut abbrev,
            1,
            0x11,
            true,
            &[(DW_AT_NAME, DW_FORM_LINE_STRP)],
        );
        // 2: base_type with implicit_const byte_size=4
        push_uleb(&mut abbrev, 2);
        push_uleb(&mut abbrev, DW_TAG_BASE_TYPE);
        abbrev.push(0);
        push_uleb(&mut abbrev, DW_AT_NAME);
        push_uleb(&mut abbrev, DW_FORM_STRP);
        push_uleb(&mut abbrev, DW_AT_BYTE_SIZE);
        push_uleb(&mut abbrev, DW_FORM_IMPLICIT_CONST);
        push_sleb(&mut abbrev, 4);
        push_uleb(&mut abbrev, DW_AT_ENCODING);
        push_uleb(&mut abbrev, DW_FORM_DATA1);
        abbrev.push(0);
        abbrev.push(0);
        // 3: structure_type
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        // 4: DWARF v5 bitfield member using DW_AT_data_bit_offset
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_BIT_SIZE, DW_FORM_DATA1),
                (DW_AT_DATA_BIT_OFFSET, DW_FORM_DATA1),
            ],
        );
        // 5: namespace
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_NAMESPACE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP)],
        );
        // 6: variable with linkage_name
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_LINKAGE_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut line_str = vec![0u8];
        let mut cu_body = Vec::new();
        // DWARF v5 CU header: unit_length(4) + version(2) + unit_type(1) + addr_size(1) + abbrev_off(4) = 12
        let hdr_len = 12u32;

        let cu_name = push_str_table(&mut line_str, "rh850_cal.cpp");
        push_uleb(&mut cu_body, 1);
        cu_body.extend_from_slice(&cu_name.to_le_bytes());

        // uint32_t (byte_size=4 via implicit_const)
        let u32_off = hdr_len + cu_body.len() as u32;
        let s_u32 = push_str_table(&mut strtab, "uint32_t");
        push_uleb(&mut cu_body, 2);
        cu_body.extend_from_slice(&s_u32.to_le_bytes());
        cu_body.push(DW_ATE_UNSIGNED as u8);

        // struct Status { uint32_t ok:1; uint32_t err_code:4; uint32_t hi_flag:2; (at bit 34 => byte 4, shift 2) }
        let status_off = hdr_len + cu_body.len() as u32;
        let s_status = push_str_table(&mut strtab, "Status");
        push_uleb(&mut cu_body, 3);
        cu_body.extend_from_slice(&s_status.to_le_bytes());
        cu_body.push(8);
        let s_ok = push_str_table(&mut strtab, "ok");
        push_uleb(&mut cu_body, 4);
        cu_body.extend_from_slice(&s_ok.to_le_bytes());
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(1);
        cu_body.push(0);
        let s_err = push_str_table(&mut strtab, "err_code");
        push_uleb(&mut cu_body, 4);
        cu_body.extend_from_slice(&s_err.to_le_bytes());
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(4);
        cu_body.push(4);
        let s_hi = push_str_table(&mut strtab, "hi_flag");
        push_uleb(&mut cu_body, 4);
        cu_body.extend_from_slice(&s_hi.to_le_bytes());
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(2);
        cu_body.push(34); // word 1 (byte 4), bit shift 2 => mask 0b1100 = 0xC
        cu_body.push(0); // end Status

        // namespace cal { Status g_status; }
        let s_ns = push_str_table(&mut strtab, "cal");
        push_uleb(&mut cu_body, 5);
        cu_body.extend_from_slice(&s_ns.to_le_bytes());
        let s_var = push_str_table(&mut strtab, "g_status");
        let s_mangled = push_str_table(&mut strtab, "_ZN3cal8g_statusE");
        push_uleb(&mut cu_body, 6);
        cu_body.extend_from_slice(&s_var.to_le_bytes());
        cu_body.extend_from_slice(&s_mangled.to_le_bytes());
        cu_body.extend_from_slice(&status_off.to_le_bytes());
        push_expr_addr(&mut cu_body, 0xfde0_1000);
        cu_body.push(0); // end namespace

        cu_body.push(0); // end CU

        let mut debug_info = Vec::new();
        let unit_length = (2 + 1 + 1 + 4 + cu_body.len()) as u32;
        debug_info.extend_from_slice(&unit_length.to_le_bytes());
        debug_info.extend_from_slice(&5u16.to_le_bytes()); // DWARF v5
        debug_info.push(DW_UT_COMPILE);
        debug_info.push(4); // address_size
        debug_info.extend_from_slice(&0u32.to_le_bytes()); // abbrev_offset
        debug_info.extend_from_slice(&cu_body);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_V800);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab))
            .add_section(SectionSpec::progbits(".debug_line_str", &line_str));
        builder.build()
    }

    #[test]
    fn parses_tricore_dwarf4_scalars_structs_arrays_bitfields_and_tombstones() {
        let elf = build_tricore_dwarf4_elf();
        let dwarf = DwarfDebugInfo::parse_elf32(&elf).unwrap();
        assert!(dwarf.has_debug_info());
        assert_eq!(dwarf.e_machine(), EM_TRICORE);
        assert_eq!(dwarf.units_parsed(), 1);

        let rpm = dwarf.resolve_symbol("g_rpm").unwrap();
        assert_eq!(rpm.address, 0x7000_0100);
        assert_eq!(
            rpm.resolved_type,
            ResolvedType::Scalar {
                name: "uint16_t".to_string(),
                byte_size: 2,
                encoding: ScalarEncoding::Unsigned,
            }
        );

        let temp = dwarf.resolve_symbol("g_temp").unwrap();
        assert_eq!(temp.address, 0x7000_0104);
        assert_eq!(
            temp.resolved_type,
            ResolvedType::Scalar {
                name: "float".to_string(),
                byte_size: 4,
                encoding: ScalarEncoding::Float,
            }
        );

        let ptr = dwarf.resolve_symbol("g_ptr").unwrap();
        assert_eq!(ptr.address, 0x7000_0108);
        assert_eq!(ptr.resolved_type, ResolvedType::Pointer { byte_size: 4 });

        // Nested struct fields
        let motor_torque = dwarf.resolve_symbol("g_ecu.motor.torque").unwrap();
        assert_eq!(motor_torque.address, 0x7000_0204);
        assert_eq!(
            motor_torque.resolved_type,
            ResolvedType::Scalar {
                name: "float".to_string(),
                byte_size: 4,
                encoding: ScalarEncoding::Float,
            }
        );

        // Legacy DWARF v4 bitfields
        let overtemp = dwarf.resolve_symbol("g_ecu.flags.overtemp").unwrap();
        assert_eq!(overtemp.address, 0x7000_0208);
        assert_eq!(
            overtemp.bitfield,
            Some(BitfieldInfo {
                bit_size: 1,
                bit_shift: 0,
                bit_mask: 0x1,
            })
        );
        let mode = dwarf.resolve_symbol("g_ecu.flags.mode").unwrap();
        assert_eq!(mode.address, 0x7000_0208);
        assert_eq!(
            mode.bitfield,
            Some(BitfieldInfo {
                bit_size: 3,
                bit_shift: 1,
                bit_mask: 0xE,
            })
        );

        // 2D array: int16_t[2][3] at 0x8001_0000
        let map_whole = dwarf.resolve_symbol("g_map").unwrap();
        assert_eq!(map_whole.address, 0x8001_0000);
        assert_eq!(
            map_whole.resolved_type,
            ResolvedType::Array {
                element: Box::new(ResolvedType::Scalar {
                    name: "int16_t".to_string(),
                    byte_size: 2,
                    encoding: ScalarEncoding::Signed,
                }),
                dimensions: vec![2, 3],
                element_byte_size: 2,
            }
        );
        // g_map[1][2] => offset (1*3 + 2) * 2 = 10
        let map_elem = dwarf.resolve_symbol("g_map[1][2]").unwrap();
        assert_eq!(map_elem.address, 0x8001_000a);
        assert_eq!(
            map_elem.resolved_type,
            ResolvedType::Scalar {
                name: "int16_t".to_string(),
                byte_size: 2,
                encoding: ScalarEncoding::Signed,
            }
        );

        // Out-of-bounds array index
        assert!(matches!(
            dwarf.resolve_symbol("g_map[2][0]"),
            Err(DwarfResolveError::IndexOutOfBounds {
                index: 2,
                len: 2,
                ..
            })
        ));

        // 0xffffffff dead-relocation tombstone must never resolve as a live address
        assert!(dwarf.is_tombstone("g_dead"));
        assert_eq!(
            dwarf.resolve_symbol("g_dead"),
            Err(DwarfResolveError::Tombstone {
                symbol: "g_dead".to_string()
            })
        );
    }

    #[test]
    fn parses_rh850_dwarf5_with_line_strp_implicit_const_namespaces_and_bitfields() {
        let elf = build_rh850_dwarf5_elf();
        let dwarf = DwarfDebugInfo::parse_elf32(&elf).unwrap();
        assert!(dwarf.has_debug_info());
        assert_eq!(dwarf.e_machine(), EM_V800);
        assert_eq!(dwarf.units_parsed(), 1);

        // Resolve via qualified C++ name, mangled linkage name, and unqualified name
        let by_qual = dwarf.resolve_symbol("cal::g_status.err_code").unwrap();
        assert_eq!(by_qual.address, 0xfde0_1000);
        assert_eq!(
            by_qual.bitfield,
            Some(BitfieldInfo {
                bit_size: 4,
                bit_shift: 4,
                bit_mask: 0xF0,
            })
        );

        let by_mangled = dwarf.resolve_symbol("_ZN3cal8g_statusE.hi_flag").unwrap();
        assert_eq!(by_mangled.address, 0xfde0_1004);
        assert_eq!(
            by_mangled.bitfield,
            Some(BitfieldInfo {
                bit_size: 2,
                bit_shift: 2,
                bit_mask: 0x0C,
            })
        );
    }

    #[test]
    fn returns_empty_dwarf_when_debug_info_section_absent() {
        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder.add_text(
            0x8000_0000,
            crate::SHF_ALLOC | crate::SHF_EXECINSTR,
            &[0, 0],
        );
        let elf = builder.build();
        let dwarf = DwarfDebugInfo::parse_elf32(&elf).unwrap();
        assert!(!dwarf.has_debug_info());
        assert_eq!(dwarf.units_parsed(), 0);
        assert!(matches!(
            dwarf.resolve_symbol("g_missing"),
            Err(DwarfResolveError::NotFound(_))
        ));
    }

    #[test]
    fn rejects_truncated_cu_headers_and_excessive_die_depth() {
        // 1. Truncated CU header version (unit_length = 1 < 2 bytes)
        let mut short_ver = Vec::new();
        short_ver.extend_from_slice(&1u32.to_le_bytes());
        short_ver.push(4);
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &short_ver))
            .add_section(SectionSpec::progbits(".debug_abbrev", &[0]));
        let err = DwarfDebugInfo::parse_elf32(&b.build()).unwrap_err();
        assert!(err.contains("truncated DWARF CU header version"), "{err}");

        // 2. Truncated DWARF v4 CU header (unit_length = 4 < 2 + 5 bytes)
        let mut short_v4 = Vec::new();
        short_v4.extend_from_slice(&4u32.to_le_bytes());
        short_v4.extend_from_slice(&4u16.to_le_bytes());
        short_v4.extend_from_slice(&0u16.to_le_bytes());
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &short_v4))
            .add_section(SectionSpec::progbits(".debug_abbrev", &[0]));
        let err = DwarfDebugInfo::parse_elf32(&b.build()).unwrap_err();
        assert!(err.contains("truncated DWARF v4 CU header"), "{err}");

        // 3. DIE nesting depth exceeding MAX_DIE_DEPTH (256)
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, DW_TAG_NAMESPACE, true, &[]);
        abbrev.push(0);
        let mut cu_body = vec![1u8; 257];
        cu_body.push(0);
        let mut deep_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu_body.len()) as u32;
        deep_info.extend_from_slice(&unit_len.to_le_bytes());
        deep_info.extend_from_slice(&4u16.to_le_bytes());
        deep_info.extend_from_slice(&0u32.to_le_bytes());
        deep_info.push(4);
        deep_info.extend_from_slice(&cu_body);
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &deep_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev));
        let err = DwarfDebugInfo::parse_elf32(&b.build()).unwrap_err();
        assert!(err.contains("nesting depth exceeds limit"), "{err}");
    }

    #[test]
    fn handles_malformed_subrange_bounds_bitfield_offset_and_ref_overflow() {
        // 1. Subrange with lower=i64::MIN, upper=i64::MAX + bitfield dbo < member_loc * 8
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[]); // DW_TAG_compile_unit
        push_abbrev(
            &mut abbrev,
            2,
            DW_TAG_BASE_TYPE,
            false,
            &[
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_ENCODING, DW_FORM_DATA1),
            ],
        );
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_ARRAY_TYPE,
            true,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_SUBRANGE_TYPE,
            false,
            &[
                (DW_AT_LOWER_BOUND, DW_FORM_SDATA),
                (DW_AT_UPPER_BOUND, DW_FORM_SDATA),
            ],
        );
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_BIT_SIZE, DW_FORM_DATA1),
                (DW_AT_DATA_BIT_OFFSET, DW_FORM_DATA1),
                (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_DATA1),
            ],
        );
        abbrev.push(0);

        let hdr_len = 11u32;
        let mut cu_body = Vec::new();
        push_uleb(&mut cu_body, 1); // CU
        let u32_off = hdr_len + cu_body.len() as u32;
        push_uleb(&mut cu_body, 2); // base type u32
        cu_body.push(4);
        cu_body.push(DW_ATE_UNSIGNED as u8);
        push_uleb(&mut cu_body, 3); // array type
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        push_uleb(&mut cu_body, 4); // subrange with extreme i64 bounds
        push_sleb(&mut cu_body, i64::MIN);
        push_sleb(&mut cu_body, i64::MAX);
        cu_body.push(0); // end array children
        push_uleb(&mut cu_body, 5); // struct
        cu_body.push(8);
        push_uleb(&mut cu_body, 6); // member with dbo=1 < member_loc(4)*8=32
        cu_body.extend_from_slice(&u32_off.to_le_bytes());
        cu_body.push(4);
        cu_body.push(1);
        cu_body.push(1);
        cu_body.push(4);
        cu_body.push(0); // end struct children
        cu_body.push(0); // end CU children

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu_body.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu_body);

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev));
        assert!(DwarfDebugInfo::parse_elf32(&b.build()).is_ok());

        // 2. DW_FORM_ref8 overflow (cu_start > 0 + u64::MAX)
        let mut ref_abbrev = Vec::new();
        push_abbrev(
            &mut ref_abbrev,
            1,
            DW_TAG_VARIABLE,
            false,
            &[(DW_AT_TYPE, DW_FORM_REF8)],
        );
        ref_abbrev.push(0);
        let mut ref_body = Vec::new();
        push_uleb(&mut ref_body, 1);
        ref_body.extend_from_slice(&u64::MAX.to_le_bytes());
        ref_body.push(0);
        let mut ref_info = Vec::new();
        // Leading empty CU so the second CU has cu_start > 0 (triggers checked_add overflow on 64-bit).
        ref_info.extend_from_slice(&8u32.to_le_bytes());
        ref_info.extend_from_slice(&4u16.to_le_bytes());
        ref_info.extend_from_slice(&0u32.to_le_bytes());
        ref_info.push(4);
        ref_info.push(0);
        let ref_unit_len = (2 + 4 + 1 + ref_body.len()) as u32;
        ref_info.extend_from_slice(&ref_unit_len.to_le_bytes());
        ref_info.extend_from_slice(&4u16.to_le_bytes());
        ref_info.extend_from_slice(&0u32.to_le_bytes());
        ref_info.push(4);
        ref_info.extend_from_slice(&ref_body);
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &ref_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &ref_abbrev));
        let err = DwarfDebugInfo::parse_elf32(&b.build()).unwrap_err();
        assert!(err.contains("DW_FORM_ref8 offset overflow"), "{err}");

        // 3. DW_FORM_ref_udata overflow (cu_start > 0 + u64::MAX)
        let mut udata_abbrev = Vec::new();
        push_abbrev(
            &mut udata_abbrev,
            1,
            DW_TAG_VARIABLE,
            false,
            &[(DW_AT_TYPE, DW_FORM_REF_UDATA)],
        );
        udata_abbrev.push(0);
        let mut udata_body = Vec::new();
        push_uleb(&mut udata_body, 1);
        push_uleb(&mut udata_body, u64::MAX);
        udata_body.push(0);
        let mut udata_info = Vec::new();
        udata_info.extend_from_slice(&8u32.to_le_bytes());
        udata_info.extend_from_slice(&4u16.to_le_bytes());
        udata_info.extend_from_slice(&0u32.to_le_bytes());
        udata_info.push(4);
        udata_info.push(0);
        let udata_unit_len = (2 + 4 + 1 + udata_body.len()) as u32;
        udata_info.extend_from_slice(&udata_unit_len.to_le_bytes());
        udata_info.extend_from_slice(&4u16.to_le_bytes());
        udata_info.extend_from_slice(&0u32.to_le_bytes());
        udata_info.push(4);
        udata_info.extend_from_slice(&udata_body);
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &udata_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &udata_abbrev));
        let err = DwarfDebugInfo::parse_elf32(&b.build()).unwrap_err();
        assert!(err.contains("DW_FORM_ref_udata offset overflow"), "{err}");
    }

    #[test]
    fn resolves_unambiguous_and_ambiguous_symbol_byte_offsets() {
        let push_str = |strtab: &mut Vec<u8>, s: &str| -> u32 {
            let off = strtab.len() as u32;
            strtab.extend_from_slice(s.as_bytes());
            strtab.push(0);
            off
        };
        let mut abbrev = Vec::new();
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(DW_AT_NAME, DW_FORM_STRP)]);
        push_abbrev(
            &mut abbrev,
            2,
            DW_TAG_BASE_TYPE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_ENCODING, DW_FORM_DATA1),
            ],
        );
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_DATA1),
            ],
        );
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_BIT_SIZE, DW_FORM_DATA1),
                (DW_AT_DATA_BIT_OFFSET, DW_FORM_DATA1),
            ],
        );
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_ARRAY_TYPE,
            true,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        push_abbrev(
            &mut abbrev,
            7,
            DW_TAG_SUBRANGE_TYPE,
            false,
            &[(DW_AT_COUNT, DW_FORM_DATA1)],
        );
        push_abbrev(
            &mut abbrev,
            8,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        push_abbrev(
            &mut abbrev,
            9,
            DW_TAG_UNION_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str(&mut strtab, "off.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        let u16_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(DW_ATE_UNSIGNED as u8);

        let f32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "float");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(DW_ATE_FLOAT as u8);

        let u32_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "uint32_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        cu.push(DW_ATE_UNSIGNED as u8);

        // struct Layout { uint16_t a @0; (2B pad); float b @4; uint32_t bf1:1 @8, bf2:3 @8; uint32_t solo_bf:2 @12; }
        let struct_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "Layout");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(16);

        let s = push_str(&mut strtab, "a");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0);

        let s = push_str(&mut strtab, "b");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&f32_off.to_le_bytes());
        cu.push(4);

        let s = push_str(&mut strtab, "bf1");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(1);
        cu.push(64); // byte 8, bit 0

        let s = push_str(&mut strtab, "bf2");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(3);
        cu.push(65); // byte 8, bit 1

        let s = push_str(&mut strtab, "solo_bf");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(2);
        cu.push(98); // byte 12 (bit 96) + shift 2 => mask 0xC
        cu.push(0);

        // union U { uint32_t u; float f; }
        let union_off = hdr + cu.len() as u32;
        let s = push_str(&mut strtab, "U");
        push_uleb(&mut cu, 9);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        let s = push_str(&mut strtab, "u");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u32_off.to_le_bytes());
        cu.push(0);
        let s = push_str(&mut strtab, "f");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&f32_off.to_le_bytes());
        cu.push(0);
        cu.push(0);

        // uint16_t[4]
        let arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(4);
        cu.push(0);

        for (name, ty, addr) in [
            ("g_layout", struct_off, 0x7000_0100u32),
            ("g_union", union_off, 0x7000_0200),
            ("g_arr", arr_off, 0x7000_0300),
        ] {
            let s = push_str(&mut strtab, name);
            push_uleb(&mut cu, 8);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&ty.to_le_bytes());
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

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let db = DwarfDebugInfo::parse_elf32(&b.build()).unwrap();

        // Unambiguous struct member at offset 4 -> float
        let (addr, out) = db.resolve_symbol_at_offset("g_layout", 4).unwrap();
        assert_eq!(addr, 0x7000_0104);
        assert_eq!(
            out,
            OffsetResolveOutcome::Resolved {
                resolved_type: ResolvedType::Scalar {
                    name: "float".to_string(),
                    byte_size: 4,
                    encoding: ScalarEncoding::Float,
                },
                bitfield: None,
            }
        );

        // Unambiguous solo bitfield at offset 12 -> uint32_t with mask 0xC
        let (addr, out) = db.resolve_symbol_at_offset("g_layout", 12).unwrap();
        assert_eq!(addr, 0x7000_010C);
        assert_eq!(
            out,
            OffsetResolveOutcome::Resolved {
                resolved_type: ResolvedType::Scalar {
                    name: "uint32_t".to_string(),
                    byte_size: 4,
                    encoding: ScalarEncoding::Unsigned,
                },
                bitfield: Some(BitfieldInfo {
                    bit_size: 2,
                    bit_shift: 2,
                    bit_mask: 0xC,
                }),
            }
        );

        // Unambiguous array element at offset 4 -> g_arr[2] (uint16_t)
        let (addr, out) = db.resolve_symbol_at_offset("g_arr", 4).unwrap();
        assert_eq!(addr, 0x7000_0304);
        assert!(matches!(
            out,
            OffsetResolveOutcome::Resolved {
                resolved_type: ResolvedType::Scalar { byte_size: 2, .. },
                bitfield: None,
            }
        ));

        // Ambiguous cases: padding (2), mid-scalar (5), shared bitfield byte (8), negative (-4),
        // union overlap (1), out-of-bounds array (16)
        assert!(matches!(
            db.resolve_symbol_at_offset("g_layout", 2).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
        assert!(matches!(
            db.resolve_symbol_at_offset("g_layout", 5).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
        assert!(matches!(
            db.resolve_symbol_at_offset("g_layout", 8).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
        assert!(matches!(
            db.resolve_symbol_at_offset("g_layout", -4).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
        assert!(matches!(
            db.resolve_symbol_at_offset("g_union", 1).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
        assert!(matches!(
            db.resolve_symbol_at_offset("g_arr", 16).unwrap().1,
            OffsetResolveOutcome::Ambiguous(_)
        ));
    }

    #[test]
    fn debug_ranges_and_rnglists_handle_overflow_truncation_and_dos_caps() {
        // 1. cursor + 8 overflow when offset is near usize::MAX must not panic or read OOB.
        let mut ranges = Vec::new();
        let buf = [0u8; 32];
        parse_debug_ranges_entry(&buf, usize::MAX, 0, &mut ranges);
        parse_debug_ranges_entry(&buf, usize::MAX - 4, 0, &mut ranges);
        assert!(ranges.is_empty());

        // 2. Unbounded unterminated .debug_ranges is capped at MAX_DEBUG_RANGES_PER_CU.
        let mut huge_ranges = Vec::new();
        for i in 0..(MAX_DEBUG_RANGES_PER_CU + 500) {
            let start = 0x8000_0000u32 + (i as u32) * 8;
            let end = start + 4;
            huge_ranges.extend_from_slice(&start.to_le_bytes());
            huge_ranges.extend_from_slice(&end.to_le_bytes());
        }
        let mut out = Vec::new();
        parse_debug_ranges_entry(&huge_ranges, 0, 0, &mut out);
        assert_eq!(out.len(), MAX_DEBUG_RANGES_PER_CU);

        // 3. .debug_rnglists rejects u64 > u32::MAX without truncating to u32.
        let mut rnglists = Vec::new();
        // DW_RLE_OFFSET_PAIR with start_off = 0, end_off = (1 << 32) + 0x10 (would truncate to 0x10).
        rnglists.push(DW_RLE_OFFSET_PAIR);
        push_uleb(&mut rnglists, 0);
        push_uleb(&mut rnglists, (1u64 << 32) + 0x10);
        // DW_RLE_START_LENGTH with start = 0x8000_0000, len = (1 << 32) + 0x20 (would truncate to 0x20).
        rnglists.push(DW_RLE_START_LENGTH);
        rnglists.extend_from_slice(&0x8000_0000u32.to_le_bytes());
        push_uleb(&mut rnglists, (1u64 << 32) + 0x20);
        // Valid DW_RLE_START_LENGTH entry after the invalid ones.
        rnglists.push(DW_RLE_START_LENGTH);
        rnglists.extend_from_slice(&0x8000_1000u32.to_le_bytes());
        push_uleb(&mut rnglists, 0x40);
        rnglists.push(DW_RLE_END_OF_LIST);

        let mut rng_out = Vec::new();
        parse_debug_rnglists_entry(&rnglists, 0, 0x8000_0000, &mut rng_out);
        assert_eq!(rng_out, vec![(0x8000_1000, 0x8000_1040)]);
    }

    #[test]
    fn exposes_readonly_type_member_array_traversal_and_tombstone_count() {
        let mut abbrev = Vec::new();
        // 1: compile_unit
        push_abbrev(&mut abbrev, 1, 0x11, true, &[(DW_AT_NAME, DW_FORM_STRP)]);
        // 2: base_type
        push_abbrev(
            &mut abbrev,
            2,
            DW_TAG_BASE_TYPE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_ENCODING, DW_FORM_DATA1),
            ],
        );
        // 3: typedef (qualifier)
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_TYPEDEF,
            false,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 4: structure_type
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        // 5: member
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_DATA_MEMBER_LOCATION, DW_FORM_DATA1),
            ],
        );
        // 6: array_type
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_ARRAY_TYPE,
            true,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 7: subrange_type
        push_abbrev(
            &mut abbrev,
            7,
            DW_TAG_SUBRANGE_TYPE,
            false,
            &[(DW_AT_COUNT, DW_FORM_DATA1)],
        );
        // 8: variable
        push_abbrev(
            &mut abbrev,
            8,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        let s = push_str_table(&mut strtab, "traverse.c");
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(&s.to_le_bytes());

        let u16_off = hdr + cu.len() as u32;
        let s = push_str_table(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(2);
        cu.push(DW_ATE_UNSIGNED as u8);

        let struct_off = hdr + cu.len() as u32;
        let s = push_str_table(&mut strtab, "Pair");
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.push(4);
        let s = push_str_table(&mut strtab, "a");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0);
        let s = push_str_table(&mut strtab, "b");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(2);
        cu.push(0);

        let typedef_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&struct_off.to_le_bytes());

        let arr_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&typedef_off.to_le_bytes());
        push_uleb(&mut cu, 7);
        cu.push(3);
        cu.push(0);

        let s = push_str_table(&mut strtab, "g_pairs");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s.to_le_bytes());
        cu.extend_from_slice(&arr_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0200);

        let s = push_str_table(&mut strtab, "g_dead");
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

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let elf = builder.build();
        let db = DwarfDebugInfo::parse_elf32(&elf).unwrap();

        assert_eq!(db.tombstone_count(), 1);
        assert!(db.is_tombstone("g_dead"));
        assert_eq!(db.variables().len(), 1);

        let var = &db.variables()[0];
        assert_eq!(var.name, "g_pairs");
        assert_eq!(db.type_byte_size_at(var.type_offset), Some(12));

        let (elem_off, dims) = db.array_info(var.type_offset).unwrap();
        assert_eq!(dims, &[3]);
        assert_eq!(db.peel_type_qualifiers(elem_off), Some(struct_off as usize));

        let members = db.composite_members(elem_off).unwrap();
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].name, "a");
        assert_eq!(members[0].byte_offset, 0);
        assert_eq!(members[1].name, "b");
        assert_eq!(members[1].byte_offset, 2);
        assert_eq!(
            db.resolve_type_at(members[0].type_offset),
            ResolvedType::Scalar {
                name: "uint16_t".to_string(),
                byte_size: 2,
                encoding: ScalarEncoding::Unsigned,
            }
        );
    }

    #[test]
    fn resolves_function_local_statics_specifications_abstract_origins_and_bitfields_across_skipped_dies()
     {
        const DW_TAG_FORMAL_PARAMETER: u64 = 0x05;
        const DW_TAG_LEXICAL_BLOCK: u64 = 0x0b;

        const DW_AT_PRODUCER: u64 = 0x25;
        const DW_AT_DECL_LINE: u64 = 0x3b;
        const DW_AT_FRAME_BASE: u64 = 0x40;

        let mut abbrev = Vec::new();
        // 1: CU with unused DW_AT_producer (inline DW_FORM_string) + DW_AT_name
        push_abbrev(
            &mut abbrev,
            1,
            DW_TAG_COMPILE_UNIT,
            true,
            &[
                (DW_AT_PRODUCER, DW_FORM_STRING),
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_LOW_PC, DW_FORM_ADDR),
            ],
        );
        // 2: base_type (with unused DW_AT_decl_line)
        push_abbrev(
            &mut abbrev,
            2,
            DW_TAG_BASE_TYPE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                (DW_AT_ENCODING, DW_FORM_DATA1),
                (DW_AT_DECL_LINE, DW_FORM_DATA4),
            ],
        );
        // 3: typedef -> type
        push_abbrev(
            &mut abbrev,
            3,
            DW_TAG_TYPEDEF,
            false,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 4: const_type -> type
        push_abbrev(
            &mut abbrev,
            4,
            DW_TAG_CONST_TYPE,
            false,
            &[(DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 5: structure_type
        push_abbrev(
            &mut abbrev,
            5,
            DW_TAG_STRUCTURE_TYPE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_BYTE_SIZE, DW_FORM_DATA1)],
        );
        // 6: bitfield member without DW_AT_byte_size (forces resolve_raw_type_byte_size)
        push_abbrev(
            &mut abbrev,
            6,
            DW_TAG_MEMBER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_BIT_SIZE, DW_FORM_DATA1),
                (DW_AT_DATA_BIT_OFFSET, DW_FORM_DATA1),
                (DW_AT_DECL_LINE, DW_FORM_DATA4),
            ],
        );
        // 7: subprogram (parent with children and unused attrs)
        push_abbrev(
            &mut abbrev,
            7,
            DW_TAG_SUBPROGRAM,
            true,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_LOW_PC, DW_FORM_ADDR),
                (DW_AT_HIGH_PC, DW_FORM_DATA4),
                (DW_AT_FRAME_BASE, DW_FORM_EXPRLOC),
            ],
        );
        // 8: formal_parameter (ignored leaf)
        push_abbrev(
            &mut abbrev,
            8,
            DW_TAG_FORMAL_PARAMETER,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        // 9: lexical_block (ignored parent with children)
        push_abbrev(
            &mut abbrev,
            9,
            DW_TAG_LEXICAL_BLOCK,
            true,
            &[(DW_AT_LOW_PC, DW_FORM_ADDR), (DW_AT_HIGH_PC, DW_FORM_DATA4)],
        );
        // 10: variable with location (static or stack)
        push_abbrev(
            &mut abbrev,
            10,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
                (DW_AT_DECL_LINE, DW_FORM_DATA4),
            ],
        );
        // 11: namespace
        push_abbrev(
            &mut abbrev,
            11,
            DW_TAG_NAMESPACE,
            true,
            &[(DW_AT_NAME, DW_FORM_STRP)],
        );
        // 12: variable declaration (target of DW_AT_specification)
        push_abbrev(
            &mut abbrev,
            12,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_NAME, DW_FORM_STRP),
                (DW_AT_LINKAGE_NAME, DW_FORM_STRP),
                (DW_AT_TYPE, DW_FORM_REF4),
                (DW_AT_DECLARATION, DW_FORM_FLAG_PRESENT),
            ],
        );
        // 13: variable definition via DW_AT_specification
        push_abbrev(
            &mut abbrev,
            13,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_SPECIFICATION, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        // 14: abstract variable (no declaration flag, no location; target of DW_AT_abstract_origin)
        push_abbrev(
            &mut abbrev,
            14,
            DW_TAG_VARIABLE,
            false,
            &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_TYPE, DW_FORM_REF4)],
        );
        // 15: concrete variable via DW_AT_abstract_origin
        push_abbrev(
            &mut abbrev,
            15,
            DW_TAG_VARIABLE,
            false,
            &[
                (DW_AT_ABSTRACT_ORIGIN, DW_FORM_REF4),
                (DW_AT_LOCATION, DW_FORM_EXPRLOC),
            ],
        );
        abbrev.push(0);

        let mut strtab = vec![0u8];
        let mut cu = Vec::new();
        let hdr = 11u32;

        // CU DIE
        push_uleb(&mut cu, 1);
        cu.extend_from_slice(b"RustAuto Clang 22\0");
        let s_cu = push_str_table(&mut strtab, "ctrl.cpp");
        cu.extend_from_slice(&s_cu.to_le_bytes());
        cu.extend_from_slice(&0x8000_0000u32.to_le_bytes());

        // uint16_t base type -> const_type -> typedef "u16_const_t"
        let u16_off = hdr + cu.len() as u32;
        let s_u16 = push_str_table(&mut strtab, "uint16_t");
        push_uleb(&mut cu, 2);
        cu.extend_from_slice(&s_u16.to_le_bytes());
        cu.push(2);
        cu.push(DW_ATE_UNSIGNED as u8);
        cu.extend_from_slice(&1u32.to_le_bytes());

        let const_u16_off = hdr + cu.len() as u32;
        push_uleb(&mut cu, 4);
        cu.extend_from_slice(&u16_off.to_le_bytes());

        let td_u16_off = hdr + cu.len() as u32;
        let s_td = push_str_table(&mut strtab, "u16_const_t");
        push_uleb(&mut cu, 3);
        cu.extend_from_slice(&s_td.to_le_bytes());
        cu.extend_from_slice(&const_u16_off.to_le_bytes());

        // struct BfReg { u16_const_t low:4 @bit 0; u16_const_t hi:3 @bit 18 (byte 2, shift 2); }
        let bf_struct_off = hdr + cu.len() as u32;
        let s_bf_struct = push_str_table(&mut strtab, "BfReg");
        push_uleb(&mut cu, 5);
        cu.extend_from_slice(&s_bf_struct.to_le_bytes());
        cu.push(4);
        let s_low = push_str_table(&mut strtab, "low");
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&s_low.to_le_bytes());
        cu.extend_from_slice(&td_u16_off.to_le_bytes());
        cu.push(4);
        cu.push(0);
        cu.extend_from_slice(&10u32.to_le_bytes());
        let s_hi = push_str_table(&mut strtab, "hi");
        push_uleb(&mut cu, 6);
        cu.extend_from_slice(&s_hi.to_le_bytes());
        cu.extend_from_slice(&td_u16_off.to_le_bytes());
        cu.push(3);
        cu.push(18); // storage_bytes=2 (16 bits) => unit_index=1 (byte 2), bit_shift=2, mask=0x1C
        cu.extend_from_slice(&11u32.to_le_bytes());
        cu.push(0); // end BfReg

        // Top-level DW_TAG_subprogram containing formal_parameter, lexical_block, stack-local var,
        // function-local static var, and function-local tombstone static var
        let s_fn1 = push_str_table(&mut strtab, "step_fn");
        push_uleb(&mut cu, 7);
        cu.extend_from_slice(&s_fn1.to_le_bytes());
        cu.extend_from_slice(&0x8000_0100u32.to_le_bytes());
        cu.extend_from_slice(&0x40u32.to_le_bytes());
        cu.push(1);
        cu.push(0x5a); // DW_OP_reg10

        let s_arg = push_str_table(&mut strtab, "input");
        push_uleb(&mut cu, 8);
        cu.extend_from_slice(&s_arg.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(1);
        cu.push(0x50); // DW_OP_reg0

        push_uleb(&mut cu, 9); // lexical_block
        cu.extend_from_slice(&0x8000_0104u32.to_le_bytes());
        cu.extend_from_slice(&0x20u32.to_le_bytes());

        // Stack-local variable (must be skipped)
        let s_stack = push_str_table(&mut strtab, "stack_tmp");
        push_uleb(&mut cu, 10);
        cu.extend_from_slice(&s_stack.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(2);
        cu.push(0x91); // DW_OP_fbreg
        cu.push(0x7c);
        cu.extend_from_slice(&20u32.to_le_bytes());

        // Function-local static variable (must be discovered)
        let s_local_static = push_str_table(&mut strtab, "s_fn_static");
        push_uleb(&mut cu, 10);
        cu.extend_from_slice(&s_local_static.to_le_bytes());
        cu.extend_from_slice(&bf_struct_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0400);
        cu.extend_from_slice(&21u32.to_le_bytes());

        // Function-local tombstone variable (must still be recorded as tombstone)
        let s_dead_local = push_str_table(&mut strtab, "s_dead_local");
        push_uleb(&mut cu, 10);
        cu.extend_from_slice(&s_dead_local.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_expr_addr(&mut cu, DWARF_TOMBSTONE_ADDR);
        cu.extend_from_slice(&22u32.to_le_bytes());

        cu.push(0); // end lexical_block
        cu.push(0); // end step_fn

        // namespace ctrl {
        //   extern BfReg g_spec_var;
        //   void ns_fn() { static uint16_t s_ns_fn_static; }
        //   inline void inl_fn() { static uint16_t s_abs_static; }
        // }
        let s_ctrl = push_str_table(&mut strtab, "ctrl");
        push_uleb(&mut cu, 11);
        cu.extend_from_slice(&s_ctrl.to_le_bytes());

        let spec_decl_off = hdr + cu.len() as u32;
        let s_spec = push_str_table(&mut strtab, "g_spec_var");
        let s_spec_mangled = push_str_table(&mut strtab, "_ZN4ctrl10g_spec_varE");
        push_uleb(&mut cu, 12);
        cu.extend_from_slice(&s_spec.to_le_bytes());
        cu.extend_from_slice(&s_spec_mangled.to_le_bytes());
        cu.extend_from_slice(&bf_struct_off.to_le_bytes());

        // Subprogram inside namespace with function-local static
        let s_ns_fn = push_str_table(&mut strtab, "ns_fn");
        push_uleb(&mut cu, 7);
        cu.extend_from_slice(&s_ns_fn.to_le_bytes());
        cu.extend_from_slice(&0x8000_0200u32.to_le_bytes());
        cu.extend_from_slice(&0x20u32.to_le_bytes());
        cu.push(1);
        cu.push(0x5a);
        let s_ns_static = push_str_table(&mut strtab, "s_ns_fn_static");
        push_uleb(&mut cu, 10);
        cu.extend_from_slice(&s_ns_static.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0404);
        cu.extend_from_slice(&30u32.to_le_bytes());
        cu.push(0); // end ns_fn

        // Abstract subprogram containing abstract variable (target of DW_AT_abstract_origin)
        let s_inl_fn = push_str_table(&mut strtab, "inl_fn");
        push_uleb(&mut cu, 7);
        cu.extend_from_slice(&s_inl_fn.to_le_bytes());
        cu.extend_from_slice(&0u32.to_le_bytes());
        cu.extend_from_slice(&0u32.to_le_bytes());
        cu.push(1);
        cu.push(0x5a);
        let abs_var_off = hdr + cu.len() as u32;
        let s_abs_var = push_str_table(&mut strtab, "s_abs_static");
        push_uleb(&mut cu, 14);
        cu.extend_from_slice(&s_abs_var.to_le_bytes());
        cu.extend_from_slice(&u16_off.to_le_bytes());
        cu.push(0); // end inl_fn

        // Concrete variable referencing abstract origin
        push_uleb(&mut cu, 15);
        cu.extend_from_slice(&abs_var_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0408);

        cu.push(0); // end namespace ctrl

        // Out-of-namespace definition referencing DW_AT_specification
        push_uleb(&mut cu, 13);
        cu.extend_from_slice(&spec_decl_off.to_le_bytes());
        push_expr_addr(&mut cu, 0x7000_0500);

        cu.push(0); // end CU

        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu);

        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.add_section(SectionSpec::progbits(".debug_info", &debug_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
            .add_section(SectionSpec::progbits(".debug_str", &strtab));
        let db = DwarfDebugInfo::parse_elf32(&b.build()).unwrap();

        // 1. Function-local static inside DW_TAG_subprogram -> DW_TAG_lexical_block
        let fn_static_hi = db.resolve_symbol("s_fn_static.hi").unwrap();
        assert_eq!(fn_static_hi.address, 0x7000_0402);
        assert_eq!(
            fn_static_hi.bitfield,
            Some(BitfieldInfo {
                bit_size: 3,
                bit_shift: 2,
                bit_mask: 0x1c,
            })
        );

        // 2. Stack-local variable and formal parameter are not exposed
        assert!(matches!(
            db.resolve_symbol("stack_tmp"),
            Err(DwarfResolveError::NotFound(_))
        ));
        assert!(matches!(
            db.resolve_symbol("input"),
            Err(DwarfResolveError::NotFound(_))
        ));

        // 3. Function-local tombstone is still filtered as tombstone
        assert!(db.is_tombstone("s_dead_local"));

        // 4. Function-local static inside namespace -> subprogram retains namespace prefix
        let ns_fn_static = db.resolve_symbol("ctrl::s_ns_fn_static").unwrap();
        assert_eq!(ns_fn_static.address, 0x7000_0404);

        // 5. DW_AT_specification resolves name, linkage name, and typedef-qualified bitfield type
        let spec_by_mangled = db.resolve_symbol("_ZN4ctrl10g_spec_varE.hi").unwrap();
        assert_eq!(spec_by_mangled.address, 0x7000_0502);
        assert_eq!(
            spec_by_mangled.bitfield,
            Some(BitfieldInfo {
                bit_size: 3,
                bit_shift: 2,
                bit_mask: 0x1c,
            })
        );
        let spec_by_name = db.resolve_symbol("g_spec_var.low").unwrap();
        assert_eq!(spec_by_name.address, 0x7000_0500);
        assert_eq!(
            spec_by_name.bitfield,
            Some(BitfieldInfo {
                bit_size: 4,
                bit_shift: 0,
                bit_mask: 0x0f,
            })
        );

        // 6. DW_AT_abstract_origin resolves static variable inside namespace
        let abs_static = db.resolve_symbol("ctrl::s_abs_static").unwrap();
        assert_eq!(abs_static.address, 0x7000_0408);

        // 7. Malformed skipped DIE (unterminated DW_FORM_string on skipped attribute) fails
        let mut bad_abbrev = Vec::new();
        push_abbrev(
            &mut bad_abbrev,
            1,
            DW_TAG_SUBPROGRAM,
            false,
            &[(DW_AT_PRODUCER, DW_FORM_STRING)],
        );
        bad_abbrev.push(0);
        let mut bad_cu = Vec::new();
        push_uleb(&mut bad_cu, 1);
        bad_cu.extend_from_slice(b"no-nul-terminator");
        let mut bad_info = Vec::new();
        let bad_len = (2 + 4 + 1 + bad_cu.len()) as u32;
        bad_info.extend_from_slice(&bad_len.to_le_bytes());
        bad_info.extend_from_slice(&4u16.to_le_bytes());
        bad_info.extend_from_slice(&0u32.to_le_bytes());
        bad_info.push(4);
        bad_info.extend_from_slice(&bad_cu);
        let mut bad_b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        bad_b
            .add_section(SectionSpec::progbits(".debug_info", &bad_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &bad_abbrev));
        let err = DwarfDebugInfo::parse_elf32(&bad_b.build()).unwrap_err();
        assert!(err.contains("unterminated DW_FORM_string"), "{err}");
    }

    fn build_single_abbrev_cu(
        form: u64,
        attr_count: usize,
        die_count: usize,
    ) -> (Vec<u8>, Vec<u8>) {
        let mut abbrev = Vec::new();
        push_uleb(&mut abbrev, 1); // abbrev code
        push_uleb(&mut abbrev, DW_TAG_BASE_TYPE);
        abbrev.push(0); // has_children = false
        for _ in 0..attr_count {
            push_uleb(&mut abbrev, DW_AT_NAME);
            push_uleb(&mut abbrev, form);
            if form == DW_FORM_IMPLICIT_CONST {
                abbrev.push(0); // SLEB128(0)
            }
        }
        abbrev.push(0);
        abbrev.push(0);
        abbrev.push(0); // end of abbrev table

        let cu_body = vec![1u8; die_count];
        let mut debug_info = Vec::new();
        let unit_len = (2 + 4 + 1 + cu_body.len()) as u32;
        debug_info.extend_from_slice(&unit_len.to_le_bytes());
        debug_info.extend_from_slice(&4u16.to_le_bytes());
        debug_info.extend_from_slice(&0u32.to_le_bytes());
        debug_info.push(4);
        debug_info.extend_from_slice(&cu_body);

        (debug_info, abbrev)
    }

    #[test]
    fn rejects_excessive_attrs_per_abbrev_for_zero_byte_forms() {
        for form in [DW_FORM_FLAG_PRESENT, DW_FORM_IMPLICIT_CONST] {
            // Exactly MAX_ATTRS_PER_ABBREV succeeds.
            let (ok_info, ok_abbrev) = build_single_abbrev_cu(form, MAX_ATTRS_PER_ABBREV, 1);
            let mut ok_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            ok_builder
                .add_section(SectionSpec::progbits(".debug_info", &ok_info))
                .add_section(SectionSpec::progbits(".debug_abbrev", &ok_abbrev));
            DwarfDebugInfo::parse_elf32(&ok_builder.build())
                .expect("exactly MAX_ATTRS_PER_ABBREV should succeed");

            // 5,000 attributes (amplification payload) is rejected in .debug_abbrev before DIE allocation.
            let (bad_info, bad_abbrev) = build_single_abbrev_cu(form, 5000, 5000);
            let mut bad_builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            bad_builder
                .add_section(SectionSpec::progbits(".debug_info", &bad_info))
                .add_section(SectionSpec::progbits(".debug_abbrev", &bad_abbrev));
            let err = DwarfDebugInfo::parse_elf32(&bad_builder.build()).unwrap_err();
            assert!(
                err.contains(&format!(
                    "abbreviation attribute count exceeds limit ({MAX_ATTRS_PER_ABBREV})"
                )),
                "unexpected error for form 0x{form:02x}: {err}"
            );
            assert!(
                err.contains(".debug_abbrev offset 0x"),
                "missing .debug_abbrev offset for form 0x{form:02x}: {err}"
            );
        }
    }

    #[test]
    fn rejects_excessive_abbrev_declarations_per_table() {
        let limits = DwarfLimits {
            max_abbrev_decls_per_table: 4,
            ..DEFAULT_DWARF_LIMITS
        };

        // 4 declarations succeeds.
        let mut ok_abbrev = Vec::new();
        for code in 1..=4u64 {
            push_abbrev(&mut ok_abbrev, code, DW_TAG_BASE_TYPE, false, &[]);
        }
        ok_abbrev.push(0);
        let mut total_decls = 0usize;
        let ok_table = parse_abbrev_table(&ok_abbrev, 0, limits, &mut total_decls).unwrap();
        assert_eq!(ok_table.len(), 4);
        assert_eq!(total_decls, 4);

        // 5 declarations fails with limit and offset.
        let mut too_many = Vec::new();
        for code in 1..=5u64 {
            push_abbrev(&mut too_many, code, DW_TAG_BASE_TYPE, false, &[]);
        }
        too_many.push(0);
        let mut total_decls = 0usize;
        let err = parse_abbrev_table(&too_many, 0, limits, &mut total_decls).unwrap_err();
        assert!(
            err.contains("abbreviation declaration count exceeds limit (4)"),
            "{err}"
        );
        assert!(err.contains(".debug_abbrev offset 0x"), "{err}");

        // Duplicate abbrev codes also count toward the declaration cap.
        let mut dup_codes = Vec::new();
        for _ in 0..5 {
            push_abbrev(&mut dup_codes, 1, DW_TAG_BASE_TYPE, false, &[]);
        }
        dup_codes.push(0);
        let mut total_decls = 0usize;
        let err = parse_abbrev_table(&dup_codes, 0, limits, &mut total_decls).unwrap_err();
        assert!(
            err.contains("abbreviation declaration count exceeds limit (4)"),
            "{err}"
        );
        assert!(err.contains(".debug_abbrev offset 0x"), "{err}");
    }

    #[test]
    fn rejects_excessive_total_abbrev_decls_across_overlapping_offsets() {
        // Build a .debug_abbrev table with 4 declarations and record each declaration's offset.
        let mut abbrev = Vec::new();
        let mut decl_offsets = Vec::new();
        for code in 1..=4u64 {
            decl_offsets.push(abbrev.len() as u32);
            push_abbrev(&mut abbrev, code, DW_TAG_BASE_TYPE, false, &[]);
        }
        abbrev.push(0);

        let build_cus = |offsets: &[u32]| -> Vec<u8> {
            let mut info = Vec::new();
            for &abbrev_off in offsets {
                let unit_len = (2 + 4 + 1) as u32;
                info.extend_from_slice(&unit_len.to_le_bytes());
                info.extend_from_slice(&4u16.to_le_bytes());
                info.extend_from_slice(&abbrev_off.to_le_bytes());
                info.push(4);
            }
            info
        };

        // 4 overlapping CUs parse 4 + 3 + 2 + 1 = 10 declarations total across abbrev_cache,
        // while each individual table has at most 4 declarations.
        let overlapping_info = build_cus(&decl_offsets);

        let mut ok_db = DwarfDebugInfo::default();
        ok_db
            .parse_debug_info_with_limits(
                &overlapping_info,
                &abbrev,
                &[],
                &[],
                &[],
                &[],
                DwarfLimits {
                    max_abbrev_decls_per_table: 4,
                    max_total_abbrev_decls: 10,
                    ..DEFAULT_DWARF_LIMITS
                },
            )
            .unwrap();

        let mut err_db = DwarfDebugInfo::default();
        let err = err_db
            .parse_debug_info_with_limits(
                &overlapping_info,
                &abbrev,
                &[],
                &[],
                &[],
                &[],
                DwarfLimits {
                    max_abbrev_decls_per_table: 4,
                    max_total_abbrev_decls: 9,
                    ..DEFAULT_DWARF_LIMITS
                },
            )
            .unwrap_err();
        assert!(
            err.contains("DWARF total abbreviation declaration count exceeds limit (9)"),
            "{err}"
        );
        assert!(err.contains(".debug_abbrev offset 0x"), "{err}");

        // Reusing the same abbrev_offset across multiple CUs hits abbrev_cache and does not
        // double-count declarations.
        let shared_info = build_cus(&[0, 0, 0, 0]);
        let mut shared_db = DwarfDebugInfo::default();
        shared_db
            .parse_debug_info_with_limits(
                &shared_info,
                &abbrev,
                &[],
                &[],
                &[],
                &[],
                DwarfLimits {
                    max_abbrev_decls_per_table: 4,
                    max_total_abbrev_decls: 4,
                    ..DEFAULT_DWARF_LIMITS
                },
            )
            .unwrap();

        // Default budget rejects O(N^2) overlapping-abbrev_offset amplification:
        // 800 declarations (<< MAX_ABBREV_DECLS_PER_TABLE) referenced from 800 overlapping
        // CU offsets would otherwise expand to 800 * 801 / 2 = 320,400 declarations.
        let mut big_abbrev = Vec::new();
        let mut big_offsets = Vec::new();
        for code in 1..=800u64 {
            big_offsets.push(big_abbrev.len() as u32);
            push_abbrev(&mut big_abbrev, code, DW_TAG_BASE_TYPE, false, &[]);
        }
        big_abbrev.push(0);
        let big_info = build_cus(&big_offsets);

        let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        builder
            .add_section(SectionSpec::progbits(".debug_info", &big_info))
            .add_section(SectionSpec::progbits(".debug_abbrev", &big_abbrev));
        let err = DwarfDebugInfo::parse_elf32(&builder.build()).unwrap_err();
        assert!(
            err.contains(&format!(
                "DWARF total abbreviation declaration count exceeds limit ({MAX_TOTAL_ABBREV_DECLS})"
            )),
            "{err}"
        );
        assert!(err.contains(".debug_abbrev offset 0x"), "{err}");
    }

    #[test]
    fn rejects_excessive_total_dies_and_materialized_attrs_across_cus() {
        for form in [DW_FORM_FLAG_PRESENT, DW_FORM_IMPLICIT_CONST] {
            // Each CU has 3 DIEs * 4 attrs = 12 attrs; 2 CUs = 6 DIEs and 24 attrs.
            let (cu, abbrev) = build_single_abbrev_cu(form, 4, 3);
            let mut two_cus = Vec::with_capacity(cu.len() * 2);
            two_cus.extend_from_slice(&cu);
            two_cus.extend_from_slice(&cu);

            // Exact budget succeeds.
            let mut ok_db = DwarfDebugInfo::default();
            ok_db
                .parse_debug_info_with_limits(
                    &two_cus,
                    &abbrev,
                    &[],
                    &[],
                    &[],
                    &[],
                    DwarfLimits {
                        max_total_dies: 6,
                        max_total_die_attrs: 24,
                        ..DEFAULT_DWARF_LIMITS
                    },
                )
                .unwrap();

            // Exceeding total DIEs across CUs fails with limit and .debug_info offset.
            let mut die_db = DwarfDebugInfo::default();
            let err = die_db
                .parse_debug_info_with_limits(
                    &two_cus,
                    &abbrev,
                    &[],
                    &[],
                    &[],
                    &[],
                    DwarfLimits {
                        max_total_dies: 5,
                        max_total_die_attrs: 100,
                        ..DEFAULT_DWARF_LIMITS
                    },
                )
                .unwrap_err();
            assert!(err.contains("DWARF DIE count exceeds limit (5)"), "{err}");
            assert!(err.contains(".debug_info offset 0x"), "{err}");

            // Exceeding total materialized attributes across CUs fails before allocating.
            let mut attr_db = DwarfDebugInfo::default();
            let err = attr_db
                .parse_debug_info_with_limits(
                    &two_cus,
                    &abbrev,
                    &[],
                    &[],
                    &[],
                    &[],
                    DwarfLimits {
                        max_total_dies: 100,
                        max_total_die_attrs: 20,
                        ..DEFAULT_DWARF_LIMITS
                    },
                )
                .unwrap_err();
            assert!(
                err.contains("DWARF materialized attribute count exceeds limit (20)"),
                "{err}"
            );
            assert!(err.contains(".debug_info offset 0x"), "{err}");
        }
    }

    #[test]
    fn rejects_default_budget_materialized_attr_amplification() {
        // Stay at MAX_ATTRS_PER_ABBREV (256) per abbrev, but repeat enough DIEs to exceed
        // MAX_TOTAL_DIE_ATTRS (4_000_000) via zero-byte DW_FORM_flag_present and
        // DW_FORM_implicit_const forms.
        let dies_to_exceed = MAX_TOTAL_DIE_ATTRS / MAX_ATTRS_PER_ABBREV + 1;
        for form in [DW_FORM_FLAG_PRESENT, DW_FORM_IMPLICIT_CONST] {
            let (debug_info, abbrev) =
                build_single_abbrev_cu(form, MAX_ATTRS_PER_ABBREV, dies_to_exceed);
            let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            builder
                .add_section(SectionSpec::progbits(".debug_info", &debug_info))
                .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev));
            let err = DwarfDebugInfo::parse_elf32(&builder.build()).unwrap_err();
            assert!(
                err.contains(&format!(
                    "DWARF materialized attribute count exceeds limit ({MAX_TOTAL_DIE_ATTRS})"
                )),
                "unexpected error for form 0x{form:02x}: {err}"
            );
            assert!(
                err.contains(".debug_info offset 0x"),
                "missing .debug_info offset for form 0x{form:02x}: {err}"
            );
        }
    }

    #[test]
    fn parses_dwarf4_and_dwarf5_signed_unsigned_c_and_rust_enums() {
        let push_str = |strtab: &mut Vec<u8>, s: &str| -> u32 {
            let off = strtab.len() as u32;
            strtab.extend_from_slice(s.as_bytes());
            strtab.push(0);
            off
        };
        for version in [4u16, 5u16] {
            let mut abbrev = Vec::new();
            // 1: DW_TAG_compile_unit (name: strp)
            push_abbrev(
                &mut abbrev,
                1,
                DW_TAG_COMPILE_UNIT,
                true,
                &[(DW_AT_NAME, DW_FORM_STRP)],
            );
            // 2: DW_TAG_base_type (name: strp, byte_size: data1, encoding: data1)
            push_abbrev(
                &mut abbrev,
                2,
                DW_TAG_BASE_TYPE,
                false,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                    (DW_AT_ENCODING, DW_FORM_DATA1),
                ],
            );
            // 3: DW_TAG_enumeration_type (name: strp, byte_size: data1, type: ref4) with children
            push_abbrev(
                &mut abbrev,
                3,
                DW_TAG_ENUMERATION_TYPE,
                true,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_BYTE_SIZE, DW_FORM_DATA1),
                    (DW_AT_TYPE, DW_FORM_REF4),
                ],
            );
            // 4: DW_TAG_enumerator (name: strp, const_value: udata)
            push_abbrev(
                &mut abbrev,
                4,
                DW_TAG_ENUMERATOR,
                false,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_CONST_VALUE, DW_FORM_UDATA),
                ],
            );
            // 5: DW_TAG_enumerator (name: strp, const_value: sdata)
            push_abbrev(
                &mut abbrev,
                5,
                DW_TAG_ENUMERATOR,
                false,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_CONST_VALUE, DW_FORM_SDATA),
                ],
            );
            // 6: DW_TAG_enumerator (name: strp, const_value: data2) for sign-extension test
            push_abbrev(
                &mut abbrev,
                6,
                DW_TAG_ENUMERATOR,
                false,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_CONST_VALUE, DW_FORM_DATA2),
                ],
            );
            // 7: DW_TAG_enumeration_type anonymous (byte_size: data1, type: ref4) with children
            push_abbrev(
                &mut abbrev,
                7,
                DW_TAG_ENUMERATION_TYPE,
                true,
                &[(DW_AT_BYTE_SIZE, DW_FORM_DATA1), (DW_AT_TYPE, DW_FORM_REF4)],
            );
            // 8: DW_TAG_typedef (name: strp, type: ref4)
            push_abbrev(
                &mut abbrev,
                8,
                DW_TAG_TYPEDEF,
                false,
                &[(DW_AT_NAME, DW_FORM_STRP), (DW_AT_TYPE, DW_FORM_REF4)],
            );
            // 9: DW_TAG_variable (name: strp, type: ref4, location: exprloc)
            push_abbrev(
                &mut abbrev,
                9,
                DW_TAG_VARIABLE,
                false,
                &[
                    (DW_AT_NAME, DW_FORM_STRP),
                    (DW_AT_TYPE, DW_FORM_REF4),
                    (DW_AT_LOCATION, DW_FORM_EXPRLOC),
                ],
            );
            // 10: DW_TAG_enumerator with DW_FORM_implicit_const = -42 (DWARF v5)
            push_uleb(&mut abbrev, 10);
            push_uleb(&mut abbrev, DW_TAG_ENUMERATOR);
            abbrev.push(0); // no children
            push_uleb(&mut abbrev, DW_AT_NAME);
            push_uleb(&mut abbrev, DW_FORM_STRP);
            push_uleb(&mut abbrev, DW_AT_CONST_VALUE);
            push_uleb(&mut abbrev, DW_FORM_IMPLICIT_CONST);
            push_sleb(&mut abbrev, -42);
            abbrev.push(0);
            abbrev.push(0);
            abbrev.push(0); // end of abbrev table

            let mut strtab = vec![0u8];
            let mut cu = Vec::new();
            let hdr_len: u32 = if version == 5 { 12 } else { 11 };

            let s = push_str(&mut strtab, "enums.rs");
            push_uleb(&mut cu, 1);
            cu.extend_from_slice(&s.to_le_bytes());

            // Base types: u8 and i16
            let u8_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "u8");
            push_uleb(&mut cu, 2);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(1);
            cu.push(DW_ATE_UNSIGNED as u8);

            let i16_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "i16");
            push_uleb(&mut cu, 2);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(2);
            cu.push(DW_ATE_SIGNED as u8);

            // Unsigned Rust enum: EcuState { Idle = 0, Running = 1, Fault = 255 }
            let state_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "EcuState");
            push_uleb(&mut cu, 3);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(1);
            cu.extend_from_slice(&u8_off.to_le_bytes());
            for (vname, val) in [("Idle", 0u64), ("Running", 1), ("Fault", 255)] {
                let s = push_str(&mut strtab, vname);
                push_uleb(&mut cu, 4);
                cu.extend_from_slice(&s.to_le_bytes());
                push_uleb(&mut cu, val);
            }
            cu.push(0);

            // Signed C/Rust enum: SignedErr { ErrFatal = -42 (or -10), ErrMinor = -1 (data2 0xffff), Ok = 0 }
            let signed_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "SignedErr");
            push_uleb(&mut cu, 3);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(2);
            cu.extend_from_slice(&i16_off.to_le_bytes());
            if version == 5 {
                let s = push_str(&mut strtab, "ErrFatal");
                push_uleb(&mut cu, 10);
                cu.extend_from_slice(&s.to_le_bytes());
            } else {
                let s = push_str(&mut strtab, "ErrFatal");
                push_uleb(&mut cu, 5);
                cu.extend_from_slice(&s.to_le_bytes());
                push_sleb(&mut cu, -42);
            }
            let s = push_str(&mut strtab, "ErrMinor");
            push_uleb(&mut cu, 6);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&0xffffu16.to_le_bytes()); // -1 as i16 in DW_FORM_data2
            let s = push_str(&mut strtab, "Ok");
            push_uleb(&mut cu, 5);
            cu.extend_from_slice(&s.to_le_bytes());
            push_sleb(&mut cu, 0);
            cu.push(0);

            // Typedef anonymous enum: typedef enum { OFF = 0, ON = 1 } SwitchMode;
            let anon_td_enum_off = hdr_len + cu.len() as u32;
            push_uleb(&mut cu, 7);
            cu.push(1);
            cu.extend_from_slice(&u8_off.to_le_bytes());
            for (vname, val) in [("OFF", 0u64), ("ON", 1)] {
                let s = push_str(&mut strtab, vname);
                push_uleb(&mut cu, 4);
                cu.extend_from_slice(&s.to_le_bytes());
                push_uleb(&mut cu, val);
            }
            cu.push(0);

            let td_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "SwitchMode");
            push_uleb(&mut cu, 8);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.extend_from_slice(&anon_td_enum_off.to_le_bytes());

            // Empty enum (0 enumerators)
            let empty_off = hdr_len + cu.len() as u32;
            let s = push_str(&mut strtab, "EmptyEnum");
            push_uleb(&mut cu, 3);
            cu.extend_from_slice(&s.to_le_bytes());
            cu.push(1);
            cu.extend_from_slice(&u8_off.to_le_bytes());
            cu.push(0);

            // Variables referencing each enum
            for (vname, ty_off, addr) in [
                ("g_state", state_off, 0x7000_0000u32),
                ("g_err", signed_off, 0x7000_0004),
                ("g_mode", td_off, 0x7000_0008),
                ("g_empty", empty_off, 0x7000_000c),
            ] {
                let s = push_str(&mut strtab, vname);
                push_uleb(&mut cu, 9);
                cu.extend_from_slice(&s.to_le_bytes());
                cu.extend_from_slice(&ty_off.to_le_bytes());
                push_expr_addr(&mut cu, addr);
            }
            cu.push(0); // end CU

            let mut debug_info = Vec::new();
            if version == 5 {
                let unit_len = (2 + 1 + 1 + 4 + cu.len()) as u32;
                debug_info.extend_from_slice(&unit_len.to_le_bytes());
                debug_info.extend_from_slice(&5u16.to_le_bytes());
                debug_info.push(DW_UT_COMPILE);
                debug_info.push(4);
                debug_info.extend_from_slice(&0u32.to_le_bytes());
            } else {
                let unit_len = (2 + 4 + 1 + cu.len()) as u32;
                debug_info.extend_from_slice(&unit_len.to_le_bytes());
                debug_info.extend_from_slice(&4u16.to_le_bytes());
                debug_info.extend_from_slice(&0u32.to_le_bytes());
                debug_info.push(4);
            }
            debug_info.extend_from_slice(&cu);

            let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
            builder
                .add_section(SectionSpec::progbits(".debug_info", &debug_info))
                .add_section(SectionSpec::progbits(".debug_abbrev", &abbrev))
                .add_section(SectionSpec::progbits(".debug_str", &strtab));
            let db = DwarfDebugInfo::parse_elf32(&builder.build()).unwrap();

            // 1. Unsigned enum
            let state_var = db.variables().iter().find(|v| v.name == "g_state").unwrap();
            let state_info = db.enum_info(state_var.type_offset).unwrap();
            assert_eq!(state_info.name, "EcuState");
            assert_eq!(state_info.byte_size, 1);
            assert_eq!(state_info.encoding, ScalarEncoding::Unsigned);
            assert_eq!(
                state_info.enumerators,
                vec![
                    DwarfEnumerator {
                        name: "Idle".to_string(),
                        value: 0,
                    },
                    DwarfEnumerator {
                        name: "Running".to_string(),
                        value: 1,
                    },
                    DwarfEnumerator {
                        name: "Fault".to_string(),
                        value: 255,
                    },
                ]
            );
            // resolve_type compatibility preserved
            assert_eq!(
                db.resolve_type_at(state_var.type_offset),
                ResolvedType::Scalar {
                    name: "EcuState".to_string(),
                    byte_size: 1,
                    encoding: ScalarEncoding::Unsigned,
                }
            );

            // 2. Signed enum (sdata / implicit_const + data2 sign extension)
            let err_var = db.variables().iter().find(|v| v.name == "g_err").unwrap();
            let err_info = db.enum_info(err_var.type_offset).unwrap();
            assert_eq!(err_info.name, "SignedErr");
            assert_eq!(err_info.byte_size, 2);
            assert_eq!(err_info.encoding, ScalarEncoding::Signed);
            assert_eq!(
                err_info.enumerators,
                vec![
                    DwarfEnumerator {
                        name: "ErrFatal".to_string(),
                        value: -42,
                    },
                    DwarfEnumerator {
                        name: "ErrMinor".to_string(),
                        value: -1,
                    },
                    DwarfEnumerator {
                        name: "Ok".to_string(),
                        value: 0,
                    },
                ]
            );

            // 3. Typedef wrapping anonymous enum inherits typedef name
            let mode_var = db.variables().iter().find(|v| v.name == "g_mode").unwrap();
            let mode_info = db.enum_info(mode_var.type_offset).unwrap();
            assert_eq!(mode_info.name, "SwitchMode");
            assert_eq!(mode_info.enumerators.len(), 2);

            // 4. Empty enum returns empty enumerators list
            let empty_var = db.variables().iter().find(|v| v.name == "g_empty").unwrap();
            let empty_info = db.enum_info(empty_var.type_offset).unwrap();
            assert_eq!(empty_info.name, "EmptyEnum");
            assert!(empty_info.enumerators.is_empty());
        }
    }
}
