//! Shared AUTOSAR safety-partition classifier for ELF32 sections, linker
//! boundary symbols, and runtime VMA ranges.
//!
//! Maps canonical `.autosar_{code,const,data,bss,noinit}_{qm,asil_a..d}`
//! section names (and subsections) as well as `__AUTOSAR_*_{BEGIN,END}`
//! linker boundary symbols to typed safety partition classes.

use crate::{Elf32Shdr, Elf32Sym, SHF_ALLOC, SHN_LORESERVE, SHN_UNDEF};
use std::collections::BTreeMap;

/// ISO 26262 safety integrity level for an AUTOSAR safety partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SafetyLevel {
    Qm = 0,
    AsilA = 1,
    AsilB = 2,
    AsilC = 3,
    AsilD = 4,
}

impl SafetyLevel {
    /// All standard ISO 26262 levels ordered from lowest to highest criticality.
    pub const ALL: [Self; 5] = [Self::Qm, Self::AsilA, Self::AsilB, Self::AsilC, Self::AsilD];

    /// Canonical uppercase name (`"QM"`, `"ASIL_A"`, ..., `"ASIL_D"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Qm => "QM",
            Self::AsilA => "ASIL_A",
            Self::AsilB => "ASIL_B",
            Self::AsilC => "ASIL_C",
            Self::AsilD => "ASIL_D",
        }
    }

    /// Lowercase section suffix (`"qm"`, `"asil_a"`, ..., `"asil_d"`).
    #[must_use]
    pub const fn as_lower_str(self) -> &'static str {
        match self {
            Self::Qm => "qm",
            Self::AsilA => "asil_a",
            Self::AsilB => "asil_b",
            Self::AsilC => "asil_c",
            Self::AsilD => "asil_d",
        }
    }

    /// Numeric criticality rank (`0` for `QM`, `1..=4` for `ASIL_A..ASIL_D`).
    #[must_use]
    pub const fn rank(self) -> u8 {
        self as u8
    }

    /// Parse a safety level from uppercase, lowercase, hyphenated, or spaced form.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let normalized = raw.trim().to_ascii_uppercase().replace(['-', ' '], "_");
        match normalized.as_str() {
            "QM" => Some(Self::Qm),
            "ASIL_A" | "ASILA" => Some(Self::AsilA),
            "ASIL_B" | "ASILB" => Some(Self::AsilB),
            "ASIL_C" | "ASILC" => Some(Self::AsilC),
            "ASIL_D" | "ASILD" => Some(Self::AsilD),
            _ => None,
        }
    }
}

/// AUTOSAR memory-section category within a safety partition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PartitionSectionKind {
    Code,
    Const,
    Data,
    Bss,
    NoInit,
}

impl PartitionSectionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Const => "const",
            Self::Data => "data",
            Self::Bss => "bss",
            Self::NoInit => "noinit",
        }
    }

    #[must_use]
    pub const fn is_executable(self) -> bool {
        matches!(self, Self::Code)
    }

    #[must_use]
    pub const fn is_writable(self) -> bool {
        matches!(self, Self::Data | Self::Bss | Self::NoInit)
    }

    #[must_use]
    pub const fn is_readable(self) -> bool {
        true
    }
}

/// Typed safety-partition classification for a section, symbol, or address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartitionClass {
    pub level: SafetyLevel,
    pub kind: PartitionSectionKind,
}

/// Start or end edge of a linker boundary symbol pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BoundaryEdge {
    Begin,
    End,
}

/// Provenance of a classified VMA range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartitionRangeSource {
    Section(String),
    BoundarySymbols { begin: String, end: String },
}

/// A half-open `[start, end)` VMA range belonging to a safety partition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionRange {
    pub start: u32,
    pub end: u32,
    pub class: PartitionClass,
    pub source: PartitionRangeSource,
}

impl PartitionRange {
    #[must_use]
    pub const fn contains(&self, addr: u32) -> bool {
        addr >= self.start && addr < self.end
    }
}

/// Classify a canonical AUTOSAR safety-partition ELF section name.
///
/// Recognizes exact section names such as `.autosar_code_asil_d` and
/// subsections such as `.autosar_data_qm.sensor_buf`.
#[must_use]
pub fn classify_autosar_section(section_name: &str) -> Option<PartitionClass> {
    let rest = section_name.strip_prefix(".autosar_")?;
    let base = rest.split('.').next().unwrap_or(rest);

    let (kind, level_str) = if let Some(s) = base.strip_prefix("code_") {
        (PartitionSectionKind::Code, s)
    } else if let Some(s) = base.strip_prefix("const_") {
        (PartitionSectionKind::Const, s)
    } else if let Some(s) = base.strip_prefix("data_") {
        (PartitionSectionKind::Data, s)
    } else if let Some(s) = base.strip_prefix("bss_") {
        (PartitionSectionKind::Bss, s)
    } else {
        let s = base.strip_prefix("noinit_")?;
        (PartitionSectionKind::NoInit, s)
    };

    let level = match level_str {
        "qm" => SafetyLevel::Qm,
        "asil_a" => SafetyLevel::AsilA,
        "asil_b" => SafetyLevel::AsilB,
        "asil_c" => SafetyLevel::AsilC,
        "asil_d" => SafetyLevel::AsilD,
        _ => return None,
    };

    Some(PartitionClass { level, kind })
}

/// Parse an AUTOSAR linker boundary symbol such as
/// `__AUTOSAR_DATA_ASIL_D_BEGIN` or `__AUTOSAR_CODE_QM_END`.
#[must_use]
pub fn parse_autosar_boundary_symbol(sym_name: &str) -> Option<(PartitionClass, BoundaryEdge)> {
    let rest = sym_name.strip_prefix("__AUTOSAR_")?;
    let (body, edge) = if let Some(b) = rest.strip_suffix("_BEGIN") {
        (b, BoundaryEdge::Begin)
    } else {
        let b = rest.strip_suffix("_END")?;
        (b, BoundaryEdge::End)
    };

    let (kind, level_str) = if let Some(s) = body.strip_prefix("CODE_") {
        (PartitionSectionKind::Code, s)
    } else if let Some(s) = body.strip_prefix("CONST_") {
        (PartitionSectionKind::Const, s)
    } else if let Some(s) = body.strip_prefix("DATA_") {
        (PartitionSectionKind::Data, s)
    } else if let Some(s) = body.strip_prefix("BSS_") {
        (PartitionSectionKind::Bss, s)
    } else {
        let s = body.strip_prefix("NOINIT_")?;
        (PartitionSectionKind::NoInit, s)
    };

    let level = match level_str {
        "QM" => SafetyLevel::Qm,
        "ASIL_A" => SafetyLevel::AsilA,
        "ASIL_B" => SafetyLevel::AsilB,
        "ASIL_C" => SafetyLevel::AsilC,
        "ASIL_D" => SafetyLevel::AsilD,
        _ => return None,
    };

    Some((PartitionClass { level, kind }, edge))
}

/// Extract all non-empty AUTOSAR safety-partition VMA ranges from ELF32
/// section headers and `__AUTOSAR_*_{BEGIN,END}` linker boundary symbols.
#[must_use]
pub fn extract_autosar_partition_ranges(
    sections: &[Elf32Shdr],
    symbols: &[Elf32Sym],
) -> Vec<PartitionRange> {
    let mut ranges = Vec::new();

    for sh in sections {
        if sh.sh_size == 0 {
            continue;
        }
        if (sh.sh_flags & SHF_ALLOC) == 0 && sh.sh_addr == 0 {
            continue;
        }
        if let Some(class) = classify_autosar_section(&sh.name)
            && let Some(end) = sh.sh_addr.checked_add(sh.sh_size)
            && end > sh.sh_addr
        {
            ranges.push(PartitionRange {
                start: sh.sh_addr,
                end,
                class,
                source: PartitionRangeSource::Section(sh.name.clone()),
            });
        }
    }

    let mut begins: BTreeMap<PartitionClass, (u32, String)> = BTreeMap::new();
    let mut ends: BTreeMap<PartitionClass, (u32, String)> = BTreeMap::new();

    for sym in symbols {
        if sym.st_shndx == SHN_UNDEF {
            continue;
        }
        if let Some((class, edge)) = parse_autosar_boundary_symbol(&sym.name) {
            match edge {
                BoundaryEdge::Begin => {
                    begins
                        .entry(class)
                        .or_insert((sym.st_value, sym.name.clone()));
                }
                BoundaryEdge::End => {
                    ends.entry(class)
                        .or_insert((sym.st_value, sym.name.clone()));
                }
            }
        }
    }

    for (class, (start, begin_name)) in begins {
        if let Some((end, end_name)) = ends.get(&class)
            && *end > start
        {
            let already_covered = ranges
                .iter()
                .any(|r| r.class == class && r.start == start && r.end == *end);
            if !already_covered {
                ranges.push(PartitionRange {
                    start,
                    end: *end,
                    class,
                    source: PartitionRangeSource::BoundarySymbols {
                        begin: begin_name,
                        end: end_name.clone(),
                    },
                });
            }
        }
    }

    ranges.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| a.end.cmp(&b.end))
            .then_with(|| a.class.cmp(&b.class))
    });
    ranges
}

/// Classify an ELF32 symbol by its owning `.autosar_*` section name first,
/// falling back to VMA range lookup across `ranges`.
#[must_use]
pub fn classify_symbol_partition(
    sym: &Elf32Sym,
    sections: &[Elf32Shdr],
    ranges: &[PartitionRange],
) -> Option<PartitionClass> {
    if sym.st_shndx != SHN_UNDEF && sym.st_shndx < SHN_LORESERVE {
        let idx = sym.st_shndx as usize;
        if let Some(sh) = sections.get(idx)
            && let Some(class) = classify_autosar_section(&sh.name)
        {
            return Some(class);
        }
    }
    classify_address_partition(sym.st_value, ranges)
}

/// Classify a runtime VMA against extracted AUTOSAR safety-partition ranges.
#[must_use]
pub fn classify_address_partition(addr: u32, ranges: &[PartitionRange]) -> Option<PartitionClass> {
    ranges.iter().find(|r| r.contains(addr)).map(|r| r.class)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        SHF_EXECINSTR, SHF_WRITE, SHN_ABS, SHT_NOBITS, SHT_PROGBITS, STT_FUNC, STT_OBJECT,
    };

    #[test]
    fn classifies_all_canonical_autosar_sections_and_subsections() {
        for (lvl_s, lvl) in [
            ("qm", SafetyLevel::Qm),
            ("asil_a", SafetyLevel::AsilA),
            ("asil_b", SafetyLevel::AsilB),
            ("asil_c", SafetyLevel::AsilC),
            ("asil_d", SafetyLevel::AsilD),
        ] {
            for (kind_s, kind) in [
                ("code", PartitionSectionKind::Code),
                ("const", PartitionSectionKind::Const),
                ("data", PartitionSectionKind::Data),
                ("bss", PartitionSectionKind::Bss),
                ("noinit", PartitionSectionKind::NoInit),
            ] {
                let exact = format!(".autosar_{kind_s}_{lvl_s}");
                assert_eq!(
                    classify_autosar_section(&exact),
                    Some(PartitionClass { level: lvl, kind })
                );
                let sub = format!(".autosar_{kind_s}_{lvl_s}.my_item");
                assert_eq!(
                    classify_autosar_section(&sub),
                    Some(PartitionClass { level: lvl, kind })
                );
            }
        }
        assert_eq!(classify_autosar_section(".text"), None);
        assert_eq!(classify_autosar_section(".autosar_code_unknown"), None);
        assert_eq!(classify_autosar_section(".autosar_foo_qm"), None);
    }

    #[test]
    fn parses_linker_boundary_symbols() {
        assert_eq!(
            parse_autosar_boundary_symbol("__AUTOSAR_CODE_ASIL_D_BEGIN"),
            Some((
                PartitionClass {
                    level: SafetyLevel::AsilD,
                    kind: PartitionSectionKind::Code,
                },
                BoundaryEdge::Begin,
            ))
        );
        assert_eq!(
            parse_autosar_boundary_symbol("__AUTOSAR_NOINIT_QM_END"),
            Some((
                PartitionClass {
                    level: SafetyLevel::Qm,
                    kind: PartitionSectionKind::NoInit,
                },
                BoundaryEdge::End,
            ))
        );
        assert_eq!(parse_autosar_boundary_symbol("__DATA_BEGIN"), None);
        assert_eq!(
            parse_autosar_boundary_symbol("__AUTOSAR_DATA_ASIL_D_LMA"),
            None
        );
    }

    #[test]
    fn extracts_ranges_from_sections_and_boundary_symbols() {
        let sections = vec![
            Elf32Shdr {
                name: ".autosar_code_qm".to_string(),
                sh_name: 0,
                sh_type: SHT_PROGBITS,
                sh_flags: SHF_ALLOC | SHF_EXECINSTR,
                sh_addr: 0x8000_1000,
                sh_offset: 0x100,
                sh_size: 0x200,
                sh_link: 0,
                sh_info: 0,
                sh_addralign: 4,
                sh_entsize: 0,
            },
            Elf32Shdr {
                name: ".bss".to_string(),
                sh_name: 0,
                sh_type: SHT_NOBITS,
                sh_flags: SHF_ALLOC | SHF_WRITE,
                sh_addr: 0x7000_2000,
                sh_offset: 0,
                sh_size: 0x400,
                sh_link: 0,
                sh_info: 0,
                sh_addralign: 4,
                sh_entsize: 0,
            },
        ];
        let symbols = vec![
            Elf32Sym {
                name: "__AUTOSAR_BSS_ASIL_D_BEGIN".to_string(),
                st_name: 0,
                st_value: 0x7000_2100,
                st_size: 0,
                st_info: 0x10,
                st_other: 0,
                st_shndx: SHN_ABS,
            },
            Elf32Sym {
                name: "__AUTOSAR_BSS_ASIL_D_END".to_string(),
                st_name: 0,
                st_value: 0x7000_2200,
                st_size: 0,
                st_info: 0x10,
                st_other: 0,
                st_shndx: SHN_ABS,
            },
        ];

        let ranges = extract_autosar_partition_ranges(&sections, &symbols);
        assert_eq!(ranges.len(), 2);

        let qm_fn = Elf32Sym {
            name: "qm_fn".to_string(),
            st_name: 0,
            st_value: 0x8000_1010,
            st_size: 16,
            st_info: 0x10 | STT_FUNC,
            st_other: 0,
            st_shndx: 0,
        };
        assert_eq!(
            classify_symbol_partition(&qm_fn, &sections, &ranges),
            Some(PartitionClass {
                level: SafetyLevel::Qm,
                kind: PartitionSectionKind::Code,
            })
        );

        let asil_d_var = Elf32Sym {
            name: "safety_flag".to_string(),
            st_name: 0,
            st_value: 0x7000_2140,
            st_size: 4,
            st_info: 0x10 | STT_OBJECT,
            st_other: 0,
            st_shndx: 1,
        };
        assert_eq!(
            classify_symbol_partition(&asil_d_var, &sections, &ranges),
            Some(PartitionClass {
                level: SafetyLevel::AsilD,
                kind: PartitionSectionKind::Bss,
            })
        );
        assert_eq!(classify_address_partition(0x7000_2200, &ranges), None);
    }
}
