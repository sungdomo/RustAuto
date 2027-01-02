//! TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) memory load/store instruction
//! decoding with intra-function constant-address tracking, plus `SHT_RELA`
//! inspection for relocatable (`ET_REL`) objects.

use crate::policy::AccessKind;
use rustauto_elf::decode::{CallEdge, CallEdgeKind, decode_tricore_bol_off, rh850_insn_len, sext};
use rustauto_elf::{Elf32Shdr, Elf32Sym, SHN_LORESERVE, SHN_UNDEF, SHT_RELA, read_u32_le};
use std::collections::{BTreeMap, BTreeSet};

/// A statically resolved memory load or store discovered in a function.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DecodedMemoryAccess {
    pub offset: u32,
    pub kind: AccessKind,
    pub target_addr: Option<u32>,
    pub target_symbol: Option<String>,
    pub target_section: Option<String>,
}

/// A register-indirect store whose target address could not be statically resolved.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnresolvedStoreSite {
    pub offset: u32,
    pub base_reg: String,
}

/// Resolved relocation entry for an `ET_REL` code section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelocTarget {
    pub symbol_name: Option<String>,
    pub section_name: Option<String>,
    pub addend: i32,
}

/// Known small-data base pointer addresses extracted from ELF symbols.
#[derive(Debug, Clone, Default)]
pub struct SmallDataBases {
    /// TriCore A0 (`_SMALL_DATA_` / `__A0_MEM`).
    pub tricore_a0: Option<u32>,
    /// TriCore A1 (`_SMALL_DATA2_` / `__A1_MEM`).
    pub tricore_a1: Option<u32>,
    /// TriCore A8 (`_SMALL_DATA3_` / `__A8_MEM`).
    pub tricore_a8: Option<u32>,
    /// TriCore A9 (`_SMALL_DATA4_` / `__A9_MEM`).
    pub tricore_a9: Option<u32>,
    /// RH850 r4 (`__gp` / `_gp`).
    pub rh850_gp: Option<u32>,
    /// RH850 r5 (`__tp` / `_tp`).
    pub rh850_tp: Option<u32>,
    /// RH850 r30 (`__ep` / `_ep`).
    pub rh850_ep: Option<u32>,
}

impl SmallDataBases {
    #[must_use]
    pub fn from_symbols(symbols: &[Elf32Sym]) -> Self {
        let mut bases = Self::default();
        for sym in symbols {
            if sym.st_shndx == SHN_UNDEF {
                continue;
            }
            match sym.name.as_str() {
                "_SMALL_DATA_" | "__A0_MEM" if bases.tricore_a0.is_none() => {
                    bases.tricore_a0 = Some(sym.st_value);
                }
                "_SMALL_DATA2_" | "__A1_MEM" if bases.tricore_a1.is_none() => {
                    bases.tricore_a1 = Some(sym.st_value);
                }
                "_SMALL_DATA3_" | "__A8_MEM" if bases.tricore_a8.is_none() => {
                    bases.tricore_a8 = Some(sym.st_value);
                }
                "_SMALL_DATA4_" | "__A9_MEM" if bases.tricore_a9.is_none() => {
                    bases.tricore_a9 = Some(sym.st_value);
                }
                "__gp" | "_gp" if bases.rh850_gp.is_none() => {
                    bases.rh850_gp = Some(sym.st_value);
                }
                "__tp" | "_tp" if bases.rh850_tp.is_none() => {
                    bases.rh850_tp = Some(sym.st_value);
                }
                "__ep" | "_ep" if bases.rh850_ep.is_none() => {
                    bases.rh850_ep = Some(sym.st_value);
                }
                _ => {}
            }
        }
        bases
    }
}

/// Parse all `SHT_RELA` sections in an ELF32 object, indexed by
/// `(target_section_index -> (r_offset -> RelocTarget))`.
pub fn parse_elf32_relas(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    symbols: &[Elf32Sym],
) -> Result<BTreeMap<usize, BTreeMap<u32, RelocTarget>>, String> {
    let mut out: BTreeMap<usize, BTreeMap<u32, RelocTarget>> = BTreeMap::new();
    for sh in sections {
        if sh.sh_type != SHT_RELA || sh.sh_entsize < 12 || sh.sh_size == 0 {
            continue;
        }
        let target_sec = sh.sh_info as usize;
        if target_sec >= sections.len() {
            continue;
        }
        let count = (sh.sh_size / sh.sh_entsize) as usize;
        let entsz = sh.sh_entsize as usize;
        let base = sh.sh_offset as usize;
        let map = out.entry(target_sec).or_default();
        for idx in 0..count {
            let entry_off = idx
                .checked_mul(entsz)
                .and_then(|rel| base.checked_add(rel))
                .ok_or_else(|| "SHT_RELA offset overflow".to_string())?;
            let r_offset = read_u32_le(bytes, entry_off)?;
            let r_info = read_u32_le(bytes, entry_off + 4)?;
            let r_addend = read_u32_le(bytes, entry_off + 8)? as i32;
            let sym_idx = (r_info >> 8) as usize;
            let Some(sym) = symbols.get(sym_idx) else {
                continue;
            };
            let sec_name = if sym.st_shndx != SHN_UNDEF && sym.st_shndx < SHN_LORESERVE {
                sections
                    .get(sym.st_shndx as usize)
                    .map(|s| s.name.clone())
                    .filter(|n| !n.is_empty())
            } else {
                None
            };
            let sym_name = if sym.name.is_empty() {
                None
            } else {
                Some(sym.name.clone())
            };
            map.entry(r_offset).or_insert(RelocTarget {
                symbol_name: sym_name,
                section_name: sec_name,
                addend: r_addend,
            });
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AddrProv {
    Unknown,
    StackPtr,
    Const(u32),
    Reloc(RelocTarget),
}

impl AddrProv {
    fn add_offset(&self, disp: i64) -> Self {
        match self {
            Self::StackPtr => Self::StackPtr,
            Self::Const(v) => Self::Const((i64::from(*v) + disp) as u32),
            Self::Reloc(r) => Self::Reloc(r.clone()),
            Self::Unknown => Self::Unknown,
        }
    }
}

fn decode_tricore_abs18(insn: u32) -> u32 {
    let lo6 = (insn >> 16) & 0x3F;
    let b9_6 = (insn >> 28) & 0xF;
    let b11_10 = (insn >> 22) & 0x3;
    let b13_12 = (insn >> 24) & 0x3;
    let seg = (insn >> 12) & 0xF;
    let low14 = lo6 | (b9_6 << 6) | (b11_10 << 10) | (b13_12 << 12);
    (seg << 28) | low14
}

fn decode_tricore_bo_off10(insn: u32) -> i64 {
    let lo = (insn >> 16) & 0x3F;
    let hi = (insn >> 28) & 0xF;
    sext(lo | (hi << 6), 10)
}

/// Output container for memory access and `ET_REL` relocated-call decoding.
#[derive(Debug, Default)]
pub struct FuncMemoryDecodeResult {
    pub memory_accesses: Vec<DecodedMemoryAccess>,
    pub unresolved_stores: Vec<UnresolvedStoreSite>,
    pub reloc_calls: BTreeSet<CallEdge>,
}

impl FuncMemoryDecodeResult {
    fn record_mem_access(
        &mut self,
        prov: &AddrProv,
        disp: i64,
        offset: u32,
        kind: AccessKind,
        base_reg: &str,
        reloc_here: Option<&RelocTarget>,
    ) {
        if let Some(rel) = reloc_here {
            self.memory_accesses.push(DecodedMemoryAccess {
                offset,
                kind,
                target_addr: None,
                target_symbol: rel.symbol_name.clone(),
                target_section: rel.section_name.clone(),
            });
            return;
        }

        match prov {
            AddrProv::StackPtr => {
                // Local stack frame access; not a cross-partition global memory access.
            }
            AddrProv::Const(base) => {
                let addr = (i64::from(*base) + disp) as u32;
                self.memory_accesses.push(DecodedMemoryAccess {
                    offset,
                    kind,
                    target_addr: Some(addr),
                    target_symbol: None,
                    target_section: None,
                });
            }
            AddrProv::Reloc(rel) => {
                self.memory_accesses.push(DecodedMemoryAccess {
                    offset,
                    kind,
                    target_addr: None,
                    target_symbol: rel.symbol_name.clone(),
                    target_section: rel.section_name.clone(),
                });
            }
            AddrProv::Unknown => {
                if kind == AccessKind::Write {
                    self.unresolved_stores.push(UnresolvedStoreSite {
                        offset,
                        base_reg: base_reg.to_string(),
                    });
                }
            }
        }
    }
}

/// Decode TriCore load/store instructions with constant-address tracking and
/// optional `ET_REL` relocations (`func_relocs` keyed by byte offset within `code`).
pub fn decode_tricore_memory_accesses(
    code: &[u8],
    bases: &SmallDataBases,
    func_relocs: Option<&BTreeMap<u32, RelocTarget>>,
) -> FuncMemoryDecodeResult {
    let mut result = FuncMemoryDecodeResult::default();
    let mut areg: [AddrProv; 16] = std::array::from_fn(|_| AddrProv::Unknown);
    let mut dreg: [AddrProv; 16] = std::array::from_fn(|_| AddrProv::Unknown);

    if let Some(a0) = bases.tricore_a0 {
        areg[0] = AddrProv::Const(a0);
    }
    if let Some(a1) = bases.tricore_a1 {
        areg[1] = AddrProv::Const(a1);
    }
    if let Some(a8) = bases.tricore_a8 {
        areg[8] = AddrProv::Const(a8);
    }
    if let Some(a9) = bases.tricore_a9 {
        areg[9] = AddrProv::Const(a9);
    }
    areg[10] = AddrProv::StackPtr;

    let clear_caller_saved = |d: &mut [AddrProv; 16], a: &mut [AddrProv; 16]| {
        d[..8].fill(AddrProv::Unknown);
        a[2..8].fill(AddrProv::Unknown);
    };

    let mut off = 0usize;
    while off < code.len() {
        let b0 = code[off];
        let reloc_here = func_relocs.and_then(|m| m.get(&(off as u32)));

        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            match b0 {
                // 16-bit register-indirect loads: ld.w (0x54), ld.bu (0x14), ld.h (0x94), ld.a (0xD4)
                0x54 | 0x14 | 0x94 | 0xD4 | 0x44 | 0x04 | 0x84 | 0xC4 => {
                    let rd = ((hw >> 8) & 0xF) as usize;
                    let rs1 = ((hw >> 12) & 0xF) as usize;
                    let base_name = format!("a{rs1}");
                    result.record_mem_access(
                        &areg[rs1],
                        0,
                        off as u32,
                        AccessKind::Read,
                        &base_name,
                        reloc_here,
                    );
                    if b0 == 0xD4 || b0 == 0xC4 {
                        areg[rd] = AddrProv::Unknown;
                    } else {
                        dreg[rd] = AddrProv::Unknown;
                    }
                    // Post-increment forms mutate base register slightly; invalidate const.
                    if matches!(b0, 0x44 | 0x04 | 0x84 | 0xC4) && rs1 != 10 {
                        areg[rs1] = AddrProv::Unknown;
                    }
                }
                // 16-bit register-indirect stores: st.w (0x74), st.b (0x34), st.h (0xB4), st.a (0xF4)
                // and post-increment stores (0x64, 0x24, 0xA4, 0xE4)
                0x74 | 0x34 | 0xB4 | 0xF4 | 0x64 | 0x24 | 0xA4 | 0xE4 => {
                    let rs1 = ((hw >> 12) & 0xF) as usize;
                    let base_name = format!("a{rs1}");
                    result.record_mem_access(
                        &areg[rs1],
                        0,
                        off as u32,
                        AccessKind::Write,
                        &base_name,
                        reloc_here,
                    );
                    if matches!(b0, 0x64 | 0x24 | 0xA4 | 0xE4) && rs1 != 10 {
                        areg[rs1] = AddrProv::Unknown;
                    }
                }
                // 16-bit [a10] stack loads/stores (0x58, 0xD8, 0x78, 0xF8)
                0x58 => {
                    dreg[15] = AddrProv::Unknown;
                }
                0xD8 => {
                    areg[15] = AddrProv::Unknown;
                }
                0x78 | 0xF8 => {}
                // 16-bit [a15]off loads (0x48, 0x08, 0x88, 0xC8)
                0x48 | 0x08 | 0x88 | 0xC8 => {
                    let rd = ((hw >> 8) & 0xF) as usize;
                    let raw_off = i64::from((hw >> 12) & 0xF);
                    let disp = match b0 {
                        0x48 | 0xC8 => raw_off * 4,
                        0x88 => raw_off * 2,
                        _ => raw_off,
                    };
                    result.record_mem_access(
                        &areg[15],
                        disp,
                        off as u32,
                        AccessKind::Read,
                        "a15",
                        reloc_here,
                    );
                    if b0 == 0xC8 {
                        areg[rd] = AddrProv::Unknown;
                    } else {
                        dreg[rd] = AddrProv::Unknown;
                    }
                }
                // 16-bit [a15]off stores (0x68, 0x28, 0xA8, 0xE8)
                0x68 | 0x28 | 0xA8 | 0xE8 => {
                    let raw_off = i64::from((hw >> 12) & 0xF);
                    let disp = match b0 {
                        0x68 | 0xE8 => raw_off * 4,
                        0xA8 => raw_off * 2,
                        _ => raw_off,
                    };
                    result.record_mem_access(
                        &areg[15],
                        disp,
                        off as u32,
                        AccessKind::Write,
                        "a15",
                        reloc_here,
                    );
                }
                // 16-bit mov.aa aN, aM (0x40)
                0x40 => {
                    let rd = ((hw >> 8) & 0xF) as usize;
                    let rs = ((hw >> 12) & 0xF) as usize;
                    areg[rd] = areg[rs].clone();
                }
                // 16-bit mov.a aN, dM (0x60)
                0x60 => {
                    let rd = ((hw >> 8) & 0xF) as usize;
                    let rs = ((hw >> 12) & 0xF) as usize;
                    areg[rd] = dreg[rs].clone();
                }
                // 16-bit add.a aN, aM (0x30)
                0x30 => {
                    let rd = ((hw >> 8) & 0xF) as usize;
                    if rd != 10 {
                        areg[rd] = AddrProv::Unknown;
                    }
                }
                // 16-bit sub.a a10, uimm8 (0x20) — stack frame adjust
                0x20 => {
                    areg[10] = AddrProv::StackPtr;
                }
                _ => {}
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let insn = u32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
            match b0 {
                // Direct/relocated calls and jumps
                0x6D | 0x61 | 0x1D | 0xED | 0x9D => {
                    if let Some(rel) = reloc_here
                        && let Some(sym) = &rel.symbol_name
                    {
                        let kind = match b0 {
                            0x6D | 0xED => CallEdgeKind::Call,
                            0x61 => CallEdgeKind::FastCall,
                            _ => CallEdgeKind::TailJump,
                        };
                        result.reloc_calls.insert(CallEdge {
                            target: sym.clone(),
                            kind,
                        });
                    }
                    if matches!(b0, 0x6D | 0x61 | 0xED) {
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0x2D => {
                    let op2 = (insn >> 20) & 0xFF;
                    if op2 == 0x00 || op2 == 0x01 {
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                // movh.a aN, imm16 (0x91)
                0x91 => {
                    let rd = ((insn >> 28) & 0xF) as usize;
                    if let Some(rel) = reloc_here {
                        areg[rd] = AddrProv::Reloc(rel.clone());
                    } else {
                        let imm16 = (insn >> 12) & 0xFFFF;
                        areg[rd] = AddrProv::Const(imm16 << 16);
                    }
                }
                // lea aN, [aM]simm16 (0xD9)
                0xD9 => {
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    if let Some(rel) = reloc_here {
                        areg[rd] = AddrProv::Reloc(rel.clone());
                    } else {
                        let disp = decode_tricore_bol_off(insn);
                        areg[rd] = areg[rs1].add_offset(disp);
                    }
                }
                // lea aN, abs18 (0xC5)
                0xC5 => {
                    let rd = ((insn >> 8) & 0xF) as usize;
                    if let Some(rel) = reloc_here {
                        areg[rd] = AddrProv::Reloc(rel.clone());
                    } else {
                        areg[rd] = AddrProv::Const(decode_tricore_abs18(insn));
                    }
                }
                // movh dN, imm16 (0x7B)
                0x7B => {
                    let rd = ((insn >> 28) & 0xF) as usize;
                    if let Some(rel) = reloc_here {
                        dreg[rd] = AddrProv::Reloc(rel.clone());
                    } else {
                        let imm16 = (insn >> 12) & 0xFFFF;
                        dreg[rd] = AddrProv::Const(imm16 << 16);
                    }
                }
                // addi dN, dM, simm16 (0x1B)
                0x1B => {
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs1 = ((insn >> 8) & 0xF) as usize;
                    if let Some(rel) = reloc_here {
                        dreg[rd] = AddrProv::Reloc(rel.clone());
                    } else {
                        let simm = sext((insn >> 12) & 0xFFFF, 16);
                        dreg[rd] = dreg[rs1].add_offset(simm);
                    }
                }
                // 32-bit address register ops (0x01)
                0x01 => {
                    let op2 = (insn >> 20) & 0xFF;
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs1 = ((insn >> 8) & 0xF) as usize;
                    let rs2 = ((insn >> 12) & 0xF) as usize;
                    match op2 {
                        0x00 => {
                            // mov.aa rd, rs2
                            areg[rd] = areg[rs2].clone();
                        }
                        0x63 => {
                            // mov.a rd, d_rs1
                            areg[rd] = dreg[rs1].clone();
                        }
                        _ => {
                            if rd != 10 {
                                areg[rd] = AddrProv::Unknown;
                            }
                        }
                    }
                }
                // 32-bit BOL loads: ld.w (0x19), ld.b (0x79), ld.bu (0x39), ld.h (0xC9), ld.hu (0xB9), ld.a (0x99)
                0x19 | 0x79 | 0x39 | 0xC9 | 0xB9 | 0x99 => {
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    let base_name = format!("a{rs1}");
                    result.record_mem_access(
                        &areg[rs1],
                        disp,
                        off as u32,
                        AccessKind::Read,
                        &base_name,
                        reloc_here,
                    );
                    if b0 == 0x99 {
                        areg[rd] = AddrProv::Unknown;
                    } else {
                        dreg[rd] = AddrProv::Unknown;
                    }
                }
                // 32-bit BOL stores: st.w (0x59), st.b (0xE9), st.h (0xF9), st.a (0xB5)
                0x59 | 0xE9 | 0xF9 | 0xB5 => {
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    let base_name = format!("a{rs1}");
                    result.record_mem_access(
                        &areg[rs1],
                        disp,
                        off as u32,
                        AccessKind::Write,
                        &base_name,
                        reloc_here,
                    );
                }
                // 32-bit BO loads (0x09)
                0x09 => {
                    let op2 = (insn >> 22) & 0x3F;
                    if (0x20..=0x26).contains(&op2) {
                        let rd = ((insn >> 8) & 0xF) as usize;
                        let rs1 = ((insn >> 12) & 0xF) as usize;
                        let disp = decode_tricore_bo_off10(insn);
                        let base_name = format!("a{rs1}");
                        result.record_mem_access(
                            &areg[rs1],
                            disp,
                            off as u32,
                            AccessKind::Read,
                            &base_name,
                            reloc_here,
                        );
                        if op2 == 0x26 {
                            areg[rd] = AddrProv::Unknown;
                        } else {
                            dreg[rd] = AddrProv::Unknown;
                        }
                    }
                }
                // 32-bit BO stores (0x89)
                0x89 => {
                    let op2 = (insn >> 22) & 0x3F;
                    if matches!(op2, 0x20 | 0x22 | 0x24 | 0x25 | 0x26) {
                        let rs1 = ((insn >> 12) & 0xF) as usize;
                        let disp = decode_tricore_bo_off10(insn);
                        let base_name = format!("a{rs1}");
                        result.record_mem_access(
                            &areg[rs1],
                            disp,
                            off as u32,
                            AccessKind::Write,
                            &base_name,
                            reloc_here,
                        );
                    }
                }
                // 32-bit ABS18 loads: 0x05 (ld.b/bu/h/hu), 0x85 (ld.w/d/a)
                0x05 | 0x85 => {
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let op2 = (insn >> 26) & 0x3;
                    let abs_addr = decode_tricore_abs18(insn);
                    result.record_mem_access(
                        &AddrProv::Const(abs_addr),
                        0,
                        off as u32,
                        AccessKind::Read,
                        "abs18",
                        reloc_here,
                    );
                    if b0 == 0x85 && op2 == 2 {
                        areg[rd] = AddrProv::Unknown;
                    } else {
                        dreg[rd] = AddrProv::Unknown;
                    }
                }
                // 32-bit ABS18 stores: 0x25 (st.b/h), 0xA5 (st.w/d/a)
                0x25 | 0xA5 => {
                    let abs_addr = decode_tricore_abs18(insn);
                    result.record_mem_access(
                        &AddrProv::Const(abs_addr),
                        0,
                        off as u32,
                        AccessKind::Write,
                        "abs18",
                        reloc_here,
                    );
                }
                _ => {}
            }
            off += 4;
        }
    }

    result
}

/// Decode RH850 load/store instructions with constant-address tracking and
/// optional `ET_REL` relocations (`func_relocs` keyed by byte offset within `code`).
pub fn decode_rh850_memory_accesses(
    code: &[u8],
    bases: &SmallDataBases,
    func_relocs: Option<&BTreeMap<u32, RelocTarget>>,
) -> FuncMemoryDecodeResult {
    let mut result = FuncMemoryDecodeResult::default();
    let mut reg: [AddrProv; 32] = std::array::from_fn(|_| AddrProv::Unknown);
    reg[0] = AddrProv::Const(0);
    reg[3] = AddrProv::StackPtr;
    if let Some(gp) = bases.rh850_gp {
        reg[4] = AddrProv::Const(gp);
    }
    if let Some(tp) = bases.rh850_tp {
        reg[5] = AddrProv::Const(tp);
    }
    if let Some(ep) = bases.rh850_ep {
        reg[30] = AddrProv::Const(ep);
    }

    let clear_caller_saved = |r: &mut [AddrProv; 32]| {
        for idx in [
            1usize, 2, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
        ] {
            r[idx] = AddrProv::Unknown;
        }
        r[0] = AddrProv::Const(0);
    };

    let mut off = 0usize;
    while off < code.len() {
        if off + 2 > code.len() {
            break;
        }
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        let reloc_here = func_relocs.and_then(|m| m.get(&(off as u32)));

        // 16-bit jmp [r1]
        if (hw0 & 0xFFE0) == 0x0060 {
            off += 2;
            continue;
        }

        // 48-bit mov imm32, reg1: hw0 = 0x0620 | reg1
        if (hw0 & 0xFFE0) == 0x0620 && off + 6 <= code.len() {
            let r1 = (hw0 & 0x1F) as usize;
            if r1 != 0 {
                if let Some(rel) = reloc_here {
                    reg[r1] = AddrProv::Reloc(rel.clone());
                } else {
                    let imm32 = u32::from_le_bytes([
                        code[off + 2],
                        code[off + 3],
                        code[off + 4],
                        code[off + 5],
                    ]);
                    reg[r1] = AddrProv::Const(imm32);
                }
            }
            off += 6;
            continue;
        }

        // 32-bit PREPARE32 shares (hw0 & 0x07C0) == 0x0780 with jarl/jr disp22.
        if (hw0 & 0xFFC0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            if (hw1 & 0x1F) == 0b00001 {
                off += 4;
                continue;
            }
        }

        // 48-bit disp23 loads/stores: hw0 = 0x0780|r1 or 0x07A0|r1, hw1 bit0 == 1
        if ((hw0 & 0xFFE0) == 0x07A0 || (hw0 & 0xFFE0) == 0x0780)
            && off + 6 <= code.len()
            && (u16::from_le_bytes([code[off + 2], code[off + 3]]) & 1) == 1
        {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let hw2 = u16::from_le_bytes([code[off + 4], code[off + 5]]);
            let r1 = (hw0 & 0x1F) as usize;
            let r3 = ((hw1 >> 11) & 0x1F) as usize;
            let subop = hw1 & 0x1F;
            let is_store = matches!(subop, 0b01101 | 0b01111);
            let disp23 = (u32::from(hw2) << 7) | u32::from((hw1 >> 5) & 0x3F) << 1;
            let disp = sext(disp23, 23);
            let base_name = format!("r{r1}");
            result.record_mem_access(
                &reg[r1],
                disp,
                off as u32,
                if is_store {
                    AccessKind::Write
                } else {
                    AccessKind::Read
                },
                &base_name,
                reloc_here,
            );
            if !is_store && r3 != 0 {
                reg[r3] = AddrProv::Unknown;
            }
            off += 6;
            continue;
        }

        // 32-bit jarl/jr disp22
        if (hw0 & 0x07C0) == 0x0780 && off + 4 <= code.len() {
            let reg2 = (hw0 >> 11) & 0x1F;
            if let Some(rel) = reloc_here
                && let Some(sym) = &rel.symbol_name
            {
                result.reloc_calls.insert(CallEdge {
                    target: sym.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
            }
            if reg2 != 0 {
                clear_caller_saved(&mut reg);
            }
            off += 4;
            continue;
        }

        // 48-bit jarl/jr disp32
        if (hw0 & 0x07FF) == 0x02E0 && off + 6 <= code.len() {
            let reg2 = (hw0 >> 11) & 0x1F;
            if let Some(rel) = reloc_here
                && let Some(sym) = &rel.symbol_name
            {
                result.reloc_calls.insert(CallEdge {
                    target: sym.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
            }
            if reg2 != 0 {
                clear_caller_saved(&mut reg);
            }
            off += 6;
            continue;
        }

        // 32-bit jarl [reg1], reg2
        if (hw0 & 0xFFE0) == 0x07E0 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            if (hw1 & 0x07FF) == 0x0160 {
                clear_caller_saved(&mut reg);
                off += 4;
                continue;
            }
        }

        let op6 = (hw0 >> 5) & 0x3F;
        let r1 = (hw0 & 0x1F) as usize;
        let r2 = ((hw0 >> 11) & 0x1F) as usize;

        // 32-bit instructions (op6 >= 0x30)
        if op6 >= 0x30 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            match op6 {
                // MOVHI32_ri: movhi imm16, reg1, reg2
                0b110010 => {
                    if r2 != 0 {
                        if let Some(rel) = reloc_here {
                            reg[r2] = AddrProv::Reloc(rel.clone());
                        } else {
                            let hi = u32::from(hw1) << 16;
                            reg[r2] = match &reg[r1] {
                                AddrProv::Const(v) => AddrProv::Const(v.wrapping_add(hi)),
                                AddrProv::Reloc(r) => AddrProv::Reloc(r.clone()),
                                _ => AddrProv::Unknown,
                            };
                        }
                    }
                    off += 4;
                    continue;
                }
                // MOVEA32_ri / ADDI32_ri
                0b110001 | 0b110000 => {
                    if r2 != 0 {
                        if let Some(rel) = reloc_here {
                            reg[r2] = AddrProv::Reloc(rel.clone());
                        } else {
                            let simm = i64::from(hw1 as i16);
                            reg[r2] = reg[r1].add_offset(simm);
                        }
                    }
                    off += 4;
                    continue;
                }
                // LD32_b (0b111000), LD32_h/w (0b111001), LD32_hu (0b111111 with hw1&1==1)
                0b111000 | 0b111001 | 0b111111 => {
                    let disp = if op6 == 0b111000 {
                        i64::from(hw1 as i16)
                    } else {
                        i64::from((hw1 as i16) & !1)
                    };
                    let base_name = format!("r{r1}");
                    result.record_mem_access(
                        &reg[r1],
                        disp,
                        off as u32,
                        AccessKind::Read,
                        &base_name,
                        reloc_here,
                    );
                    if r2 != 0 {
                        reg[r2] = AddrProv::Unknown;
                    }
                    off += 4;
                    continue;
                }
                // LD32_bu (op6 == 0b111100 or 0b111101, hw1 bit0 == 1)
                0b111100 | 0b111101 if (hw1 & 1) == 1 => {
                    let disp = i64::from(((hw1 as i16) & !1) | ((hw0 >> 5) & 1) as i16);
                    let base_name = format!("r{r1}");
                    result.record_mem_access(
                        &reg[r1],
                        disp,
                        off as u32,
                        AccessKind::Read,
                        &base_name,
                        reloc_here,
                    );
                    if r2 != 0 {
                        reg[r2] = AddrProv::Unknown;
                    }
                    off += 4;
                    continue;
                }
                // ST32_b (0b111010), ST32_h/w (0b111011)
                0b111010 | 0b111011 => {
                    let disp = if op6 == 0b111010 {
                        i64::from(hw1 as i16)
                    } else {
                        i64::from((hw1 as i16) & !1)
                    };
                    let base_name = format!("r{r1}");
                    result.record_mem_access(
                        &reg[r1],
                        disp,
                        off as u32,
                        AccessKind::Write,
                        &base_name,
                        reloc_here,
                    );
                    off += 4;
                    continue;
                }
                _ => {}
            }
        }

        // 16-bit sld.*/sst.* ([ep] / r30-relative)
        let hi4 = (hw0 >> 7) & 0xF;
        let hi7 = (hw0 >> 4) & 0x7F;
        if hi7 == 0b0000110 || hi7 == 0b0000111 {
            // sld.bu / sld.hu
            let disp = if hi7 == 0b0000110 {
                i64::from(hw0 & 0xF)
            } else {
                i64::from((hw0 & 0xF) << 1)
            };
            result.record_mem_access(
                &reg[30],
                disp,
                off as u32,
                AccessKind::Read,
                "r30",
                reloc_here,
            );
            if r2 != 0 {
                reg[r2] = AddrProv::Unknown;
            }
            off += 2;
            continue;
        }
        match hi4 {
            // sld.b (0110), sld.h (1000)
            0b0110 | 0b1000 => {
                let raw = hw0 & 0x7F;
                let disp = if hi4 == 0b0110 {
                    i64::from(raw)
                } else {
                    i64::from(raw << 1)
                };
                result.record_mem_access(
                    &reg[30],
                    disp,
                    off as u32,
                    AccessKind::Read,
                    "r30",
                    reloc_here,
                );
                if r2 != 0 {
                    reg[r2] = AddrProv::Unknown;
                }
                off += 2;
                continue;
            }
            // sst.b (0111), sst.h (1001)
            0b0111 | 0b1001 => {
                let raw = hw0 & 0x7F;
                let disp = if hi4 == 0b0111 {
                    i64::from(raw)
                } else {
                    i64::from(raw << 1)
                };
                result.record_mem_access(
                    &reg[30],
                    disp,
                    off as u32,
                    AccessKind::Write,
                    "r30",
                    reloc_here,
                );
                off += 2;
                continue;
            }
            // sld.w (1010, bit0==0) / sst.w (1010, bit0==1)
            0b1010 => {
                let is_store = (hw0 & 1) == 1;
                let disp = i64::from((hw0 & 0x7E) << 1);
                result.record_mem_access(
                    &reg[30],
                    disp,
                    off as u32,
                    if is_store {
                        AccessKind::Write
                    } else {
                        AccessKind::Read
                    },
                    "r30",
                    reloc_here,
                );
                if !is_store && r2 != 0 {
                    reg[r2] = AddrProv::Unknown;
                }
                off += 2;
                continue;
            }
            _ => {}
        }

        // 16-bit register provenance tracking
        match op6 {
            // MOV16_rr
            0b000000 if r2 != 0 => {
                reg[r2] = reg[r1].clone();
            }
            // MOV16_ri
            0b010000 if r2 != 0 => {
                reg[r2] = AddrProv::Const(sext(r1 as u32, 5) as u32);
            }
            // ADD16_ri
            0b010010 if r2 != 0 => {
                let simm = sext(r1 as u32, 5);
                reg[r2] = reg[r2].add_offset(simm);
            }
            // ADD16_rr, SUB16_rr, SUBR16_rr
            0b001100..=0b001110 if r2 != 0 && r2 != 3 => {
                reg[r2] = AddrProv::Unknown;
            }
            _ => {}
        }

        off += rh850_insn_len(code, off);
    }

    result
}
