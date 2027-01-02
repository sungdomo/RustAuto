//! Shared TriCore (`EM_TRICORE`) and RH850 (`EM_V800`) ELF32 call-graph
//! instruction decoders and low-level ISA helpers.
//!
//! Used by both `rustauto-stack-analyzer` and `rustauto-ffi-checker` so direct
//! calls, fast calls, tail jumps, and indirect call sites are decoded
//! consistently from a single implementation.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallEdgeKind {
    /// Standard call (`CALL32`, `CALLA32`, `CALLI` on TriCore; `jarl` on RH850).
    /// Charges 1 upper-context CSA frame on TriCore.
    Call,
    /// TriCore fast call (`FCALL32`). Charges 1 lower-context CSA frame.
    FastCall,
    /// Cross-function tail jump (`J32`, `J16`, `JI` on TriCore; `jr`, `jmp` on RH850).
    /// Charges 0 CSA frames.
    TailJump,
}

impl CallEdgeKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Call => "call",
            Self::FastCall => "fcall",
            Self::TailJump => "tail_jump",
        }
    }

    #[must_use]
    pub fn tricore_csa_cost(self) -> (u64, u64) {
        match self {
            Self::Call => (1, 0),
            Self::FastCall => (0, 1),
            Self::TailJump => (0, 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallEdge {
    pub target: String,
    pub kind: CallEdgeKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndirectCallSite {
    pub offset: u32,
    pub kind: CallEdgeKind,
    pub bound_callees: BTreeSet<String>,
}

/// Sign-extend the lowest `bits` bits of `val` into an `i64`.
#[must_use]
pub fn sext(val: u32, bits: u32) -> i64 {
    let shift = 32 - bits;
    ((val << shift) as i32 >> shift) as i64
}

/// Decode the 16-bit signed offset from a TriCore 32-bit BOL instruction.
#[must_use]
pub fn decode_tricore_bol_off(insn: u32) -> i64 {
    let lo = (insn >> 16) & 0x3F;
    let mid = (insn >> 28) & 0x0F;
    let hi = (insn >> 22) & 0x3F;
    sext(lo | (mid << 6) | (hi << 10), 16)
}

/// Return the byte length (2, 4, or 6) of the RH850 instruction at `off`
/// (assuming `PREPARE32` and 32-bit `jarl`/`jr` forms were checked first when needed).
#[must_use]
pub fn rh850_insn_len(code: &[u8], off: usize) -> usize {
    if off + 2 > code.len() {
        return 2;
    }
    let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
    let hi_bits = (hw0 & 0x07E0) >> 5;
    let is_disp23_48 = off + 4 <= code.len()
        && ((hw0 & 0xFFE0) == 0x07A0 || (hw0 & 0xFFE0) == 0x0780)
        && (u16::from_le_bytes([code[off + 2], code[off + 3]]) & 1) == 1;
    let is_48 = (hw0 & 0xFFE0) == 0x0620
        || (hw0 & 0x07FF) == 0x02E0
        || ((hw0 & 0x07C0) == 0x0600 && (hw0 & 0x1F) != 0)
        || is_disp23_48;
    if is_48 && off + 6 <= code.len() {
        6
    } else if (hi_bits >= 0x30 || (hw0 & 0x0780) == 0x0780) && off + 4 <= code.len() {
        4
    } else {
        2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegProv {
    Unknown,
    Const(u32),
    /// Index scaled by 4 bytes (`shl 2, rN` on RH850).
    Scaled4,
    /// Address of a candidate jump table in `.rodata` (indexed by `addsc.a ..., 2` or scaled add).
    TablePtr(u32),
    /// Target loaded from `TablePtr(vaddr)` entry.
    TableEntry(u32),
}

#[must_use]
pub fn read_rodata_u32(rodata: &[(u32, &[u8])], vaddr: u32) -> Option<u32> {
    if (vaddr & 3) != 0 {
        return None;
    }
    for &(sec_addr, data) in rodata {
        let sec_end = sec_addr.checked_add(data.len() as u32)?;
        if vaddr >= sec_addr && vaddr.checked_add(4).is_some_and(|e| e <= sec_end) {
            let off = (vaddr - sec_addr) as usize;
            let bytes = data.get(off..off + 4)?;
            return Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        }
    }
    None
}

/// Return `true` only when `table_vaddr` points to a read-only, 4-byte-aligned
/// jump table whose entries stay strictly inside `(func_start, func_end)` and
/// do not point to another function entry in `addr_to_func` (fail closed).
#[must_use]
pub fn is_intra_function_jump_table(
    rodata: &[(u32, &[u8])],
    table_vaddr: u32,
    func_start: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
) -> bool {
    if rodata.is_empty() || (table_vaddr & 3) != 0 || func_end <= func_start {
        return false;
    }
    let Some(first) = read_rodata_u32(rodata, table_vaddr) else {
        return false;
    };
    if first <= func_start || first >= func_end || (first & 1) != 0 {
        return false;
    }
    if addr_to_func.contains_key(&first) {
        return false;
    }
    for i in 1u32..64 {
        let Some(entry_addr) = table_vaddr.checked_add(i * 4) else {
            break;
        };
        let Some(target) = read_rodata_u32(rodata, entry_addr) else {
            break;
        };
        if target > func_start && target < func_end && (target & 1) == 0 {
            if addr_to_func.contains_key(&target) {
                return false;
            }
            continue;
        }
        // Fail closed if the adjacent table word targets another function entry.
        if addr_to_func.contains_key(&target) {
            return false;
        }
        break;
    }
    true
}

/// Fused TriCore call decoder and dynamic-stack detector in a single pass.
/// Returns `(has_svlcx, is_dynamic_stack)`.
pub fn decode_tricore_calls_and_dynamic_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
) -> (bool, bool) {
    let mut has_svlcx = false;
    let mut is_dynamic = false;
    let mut dreg = [RegProv::Unknown; 16];
    let mut areg = [RegProv::Unknown; 16];
    let clear_caller_saved = |d: &mut [RegProv; 16], a: &mut [RegProv; 16]| {
        for r in [0usize, 1, 2, 3, 4, 5, 6, 7] {
            d[r] = RegProv::Unknown;
        }
        for r in [2usize, 3, 4, 5, 6, 7] {
            a[r] = RegProv::Unknown;
        }
    };

    let mut off = 0usize;
    while off < code.len() {
        let b0 = code[off];
        let pc = base_addr.wrapping_add(off as u32);
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            match b0 {
                0xDC => {
                    // ji aN (16-bit indirect jump, potentially tail call; 0 CSA)
                    let reg = ((hw >> 8) & 0xF) as usize;
                    let is_switch_jt = matches!(
                        areg[reg],
                        RegProv::TableEntry(tbl)
                            if is_intra_function_jump_table(
                                rodata, tbl, base_addr, func_end, addr_to_func
                            )
                    );
                    if reg != 11 && !is_switch_jt {
                        // A11 is return address (`ret` is 0x9000, not 0xDC)
                        indirect_sites_out.push(IndirectCallSite {
                            offset: off as u32,
                            kind: CallEdgeKind::TailJump,
                            bound_callees: BTreeSet::new(),
                        });
                    }
                }
                0x3C => {
                    // j disp8 (16-bit unconditional jump; cross-func = tail call, 0 CSA)
                    let disp = sext(((hw >> 8) as u32) & 0xFF, 8) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if (target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind: CallEdgeKind::TailJump,
                        });
                    }
                }
                0x40 => {
                    // MOV_AA16: mov.aa rd, rs
                    let rd = (hw >> 8) & 0xF;
                    let rs = (hw >> 12) & 0xF;
                    if (rd == 10 && rs != 10) || (rd == 14 && rs == 10) {
                        is_dynamic = true;
                    }
                }
                0x30 => {
                    // ADD_A16_rr: add.a rd, rs2
                    let rd = (hw >> 8) & 0xF;
                    if rd == 10 {
                        is_dynamic = true;
                    }
                }
                0x60 => {
                    // mov.a aN, dM (16-bit)
                    let dst = ((hw >> 8) & 0xF) as usize;
                    let src = ((hw >> 12) & 0xF) as usize;
                    if dst == 10 {
                        is_dynamic = true;
                    }
                    areg[dst] = dreg[src];
                }
                0x54 => {
                    // ld.w dN, [aM] (16-bit)
                    let dst = ((hw >> 8) & 0xF) as usize;
                    let base = ((hw >> 12) & 0xF) as usize;
                    dreg[dst] = match areg[base] {
                        RegProv::TablePtr(tbl) => RegProv::TableEntry(tbl),
                        _ => RegProv::Unknown,
                    };
                }
                _ => {}
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let b1 = code[off + 1];
            let b2 = code[off + 2];
            let b3 = code[off + 3];
            let insn = u32::from_le_bytes([b0, b1, b2, b3]);
            match b0 {
                0x6D | 0x61 | 0x1D => {
                    // CALL32 (0x6D -> Call), FCALL32 (0x61 -> FastCall), J32 (0x1D -> TailJump)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let disp = sext(d24, 24) << 1;
                    let target = (pc as i64 + disp) as u32;
                    let kind = match b0 {
                        0x6D => CallEdgeKind::Call,
                        0x61 => CallEdgeKind::FastCall,
                        _ => CallEdgeKind::TailJump,
                    };
                    if (b0 != 0x1D || target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind,
                        });
                    }
                    if b0 != 0x1D {
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0xED | 0x9D => {
                    // CALLA32 (0xED -> Call) / JA32 (0x9D -> TailJump) — 24-bit absolute segmented target
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    let is_call = b0 == 0xED;
                    if (is_call || target < base_addr || target >= func_end)
                        && let Some(name) = addr_to_func.get(&target)
                    {
                        direct_out.insert(CallEdge {
                            target: name.clone(),
                            kind: if is_call {
                                CallEdgeKind::Call
                            } else {
                                CallEdgeKind::TailJump
                            },
                        });
                    }
                    if is_call {
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0x2D => {
                    // CALLI (op2 = 0x00 or 0x01) — indirect call (upper CSA)
                    let op2 = (insn >> 20) & 0xFF;
                    if op2 == 0x00 || op2 == 0x01 {
                        indirect_sites_out.push(IndirectCallSite {
                            offset: off as u32,
                            kind: CallEdgeKind::Call,
                            bound_callees: BTreeSet::new(),
                        });
                        clear_caller_saved(&mut dreg, &mut areg);
                    }
                }
                0x0D => {
                    // SVLCX: op1=0x0D, op2 (bits 27-22) = 0x08
                    if ((insn >> 22) & 0x3F) == 0x08 {
                        has_svlcx = true;
                    }
                }
                0x7B => {
                    // movh dN, imm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let imm16 = (insn >> 12) & 0xFFFF;
                    dreg[rd] = RegProv::Const(imm16 << 16);
                }
                0x1B => {
                    // addi dN, dM, simm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs1 = ((insn >> 8) & 0xF) as usize;
                    let simm = sext((insn >> 12) & 0xFFFF, 16);
                    dreg[rd] = match dreg[rs1] {
                        RegProv::Const(v) => RegProv::Const((v as i64 + simm) as u32),
                        _ => RegProv::Unknown,
                    };
                }
                0x91 => {
                    // movh.a aN, imm16
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let imm16 = (insn >> 12) & 0xFFFF;
                    areg[rd] = RegProv::Const(imm16 << 16);
                }
                0xD9 => {
                    // lea aN, [aM]simm16
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    areg[rd] = match areg[rs1] {
                        RegProv::Const(v) => RegProv::Const((v as i64 + disp) as u32),
                        _ => RegProv::Unknown,
                    };
                }
                0x01 => {
                    // 32-bit address-register ops: MOV_AA32 / ADD_A32_rr / SUB_A32_rr /
                    // ADDSC_A32 (op2=0x60) / MOV_A32_rd (op2=0x63)
                    let op2 = (insn >> 20) & 0xFF;
                    let rd = ((insn >> 28) & 0xF) as usize;
                    let rs2_a = ((insn >> 12) & 0xF) as usize;
                    match op2 {
                        0x00 if (rd == 10 && rs2_a != 10) || (rd == 14 && rs2_a == 10) => {
                            is_dynamic = true;
                        }
                        0x01 | 0x02 | 0x60 | 0x63 if rd == 10 => {
                            is_dynamic = true;
                        }
                        _ => {}
                    }
                    let shift = (insn >> 16) & 0x3;
                    if op2 == 0x60 && shift == 2 {
                        areg[rd] = match areg[rs2_a] {
                            RegProv::Const(v) => RegProv::TablePtr(v),
                            RegProv::TablePtr(v) => RegProv::TablePtr(v),
                            _ => RegProv::Unknown,
                        };
                    }
                }
                0x19 => {
                    // ld.w dN, [aM]simm16 (BOL)
                    let rd = ((insn >> 8) & 0xF) as usize;
                    let rs1 = ((insn >> 12) & 0xF) as usize;
                    let disp = decode_tricore_bol_off(insn);
                    dreg[rd] = match areg[rs1] {
                        RegProv::TablePtr(tbl) if disp == 0 => RegProv::TableEntry(tbl),
                        _ => RegProv::Unknown,
                    };
                }
                _ => {}
            }
            off += 4;
        }
    }
    (has_svlcx, is_dynamic)
}

/// Fused RH850 call decoder and dynamic-stack detector in a single pass.
/// Returns `true` if a dynamic stack-pointer write or frame-pointer setup is detected.
pub fn decode_rh850_calls_and_dynamic_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
) -> bool {
    let mut is_dynamic = false;
    let mut reg = [RegProv::Unknown; 32];
    reg[0] = RegProv::Const(0);
    let clear_regs = |r: &mut [RegProv; 32]| {
        r.fill(RegProv::Unknown);
        r[0] = RegProv::Const(0);
    };
    let mut off = 0usize;
    while off < code.len() {
        if off + 2 > code.len() {
            break;
        }
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        let pc = base_addr.wrapping_add(off as u32);

        // 16-bit jmp [reg1]: 0000_0000_011r_rrrr (lp=r31 is normal return)
        if (hw0 & 0xFFE0) == 0x0060 {
            let reg1 = (hw0 & 0x1F) as usize;
            let is_switch_jt = matches!(
                reg[reg1],
                RegProv::TableEntry(tbl)
                    if is_intra_function_jump_table(
                        rodata, tbl, base_addr, func_end, addr_to_func
                    )
            );
            if reg1 != 31 && !is_switch_jt {
                indirect_sites_out.push(IndirectCallSite {
                    offset: off as u32,
                    kind: CallEdgeKind::TailJump,
                    bound_callees: BTreeSet::new(),
                });
            }
            off += 2;
            continue;
        }

        // 48-bit mov imm32, reg1: hw0 = 0x0620 | reg1, followed by imm32
        if (hw0 & 0xFFE0) == 0x0620 && off + 6 <= code.len() {
            let reg1 = (hw0 & 0x1F) as usize;
            let imm32 =
                u32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]]);
            if reg1 != 0 {
                reg[reg1] = RegProv::Const(imm32);
            }
            off += 6;
            continue;
        }

        // 32-bit PREPARE32 shares (hw0 & 0x07C0) == 0x0780 with jarl/jr disp22.
        if (hw0 & 0xFFC0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            if ((insn >> 16) & 0x1F) == 0b00001 {
                off += 4;
                continue;
            }
        }

        // 48-bit disp23 loads/stores share (hw0 & 0x07C0) == 0x0780 with jr disp22,
        // distinguished by hw1 bit 0 == 1.
        if ((hw0 & 0xFFE0) == 0x07A0 || (hw0 & 0xFFE0) == 0x0780)
            && off + 6 <= code.len()
            && (u16::from_le_bytes([code[off + 2], code[off + 3]]) & 1) == 1
        {
            off += 6;
            continue;
        }

        // 32-bit jarl/jr disp22: hw0 = (reg2 << 11) | 0x0780 | disp22{21-16}
        if (hw0 & 0x07C0) == 0x0780 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let reg2 = (hw0 >> 11) & 0x1F;
            let disp22 = ((u32::from(hw0 & 0x3F) << 16) | u32::from(hw1)) & 0x3F_FFFE;
            let disp = sext(disp22, 22);
            let target = (pc as i64 + disp) as u32;
            if (reg2 != 0 || target < base_addr || target >= func_end)
                && let Some(name) = addr_to_func.get(&target)
            {
                direct_out.insert(CallEdge {
                    target: name.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
            }
            if reg2 != 0 {
                clear_regs(&mut reg);
            }
            off += 4;
            continue;
        }

        // 48-bit jarl/jr disp32: hw0 = (reg2 << 11) | 0x02E0
        if (hw0 & 0x07FF) == 0x02E0 && off + 6 <= code.len() {
            let disp32 =
                u32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]])
                    as i32;
            let reg2 = (hw0 >> 11) & 0x1F;
            let target = (pc as i64 + disp32 as i64) as u32;
            if (reg2 != 0 || target < base_addr || target >= func_end)
                && let Some(name) = addr_to_func.get(&target)
            {
                direct_out.insert(CallEdge {
                    target: name.clone(),
                    kind: if reg2 != 0 {
                        CallEdgeKind::Call
                    } else {
                        CallEdgeKind::TailJump
                    },
                });
            }
            if reg2 != 0 {
                clear_regs(&mut reg);
            }
            off += 6;
            continue;
        }

        // 32-bit jarl [reg1], reg2: hw0 = 0x07E0 | reg1, hw1 = (reg2 << 11) | 0x0160
        if (hw0 & 0xFFE0) == 0x07E0 && off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            if (hw1 & 0x07FF) == 0x0160 {
                indirect_sites_out.push(IndirectCallSite {
                    offset: off as u32,
                    kind: CallEdgeKind::Call,
                    bound_callees: BTreeSet::new(),
                });
                clear_regs(&mut reg);
                off += 4;
                continue;
            }
        }

        // Track 32-bit RH850 provenance instructions and dynamic stack writes.
        let op6 = (hw0 >> 5) & 0x3F;
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let r1 = (hw0 & 0x1F) as usize;
            let r2 = ((hw0 >> 11) & 0x1F) as usize;
            match op6 {
                // MOVHI32_ri: movhi imm16, reg1, reg2
                0b110010 => {
                    if r2 != 0 {
                        let hi = u32::from(hw1) << 16;
                        reg[r2] = match reg[r1] {
                            RegProv::Const(v) => RegProv::Const(v.wrapping_add(hi)),
                            _ => RegProv::Unknown,
                        };
                    }
                    off += 4;
                    continue;
                }
                // MOVEA32_ri: movea simm16, reg1, reg2
                0b110001 => {
                    if (r2 == 3 && r1 != 3) || (r2 == 29 && r1 == 3) {
                        is_dynamic = true;
                    }
                    if r2 != 0 {
                        let simm = (hw1 as i16) as i64;
                        reg[r2] = match reg[r1] {
                            RegProv::Const(v) => RegProv::Const((v as i64 + simm) as u32),
                            _ => RegProv::Unknown,
                        };
                    }
                    off += 4;
                    continue;
                }
                // LD32_w (disp16 bit0 == 1) / LD32_h (disp16 bit0 == 0)
                0b111001 => {
                    if r2 != 0 {
                        let is_word = (hw1 & 1) == 1;
                        let disp = ((hw1 as i16) & !1) as i64;
                        reg[r2] = if is_word && disp == 0 {
                            match reg[r1] {
                                RegProv::TablePtr(tbl) => RegProv::TableEntry(tbl),
                                _ => RegProv::Unknown,
                            }
                        } else {
                            RegProv::Unknown
                        };
                    }
                    off += 4;
                    continue;
                }
                // ADDI32_ri: check dynamic SP/FP write and invalidate destination register.
                0b110000 => {
                    if (r2 == 3 && r1 != 3) || (r2 == 29 && r1 == 3) {
                        is_dynamic = true;
                    }
                    if r2 != 0 {
                        reg[r2] = RegProv::Unknown;
                    }
                    off += 4;
                    continue;
                }
                // LD32_b, LD32_hu: invalidate destination register.
                0b111000 | 0b111111 => {
                    if r2 != 0 {
                        reg[r2] = RegProv::Unknown;
                    }
                    off += 4;
                    continue;
                }
                _ => {}
            }
        }

        // Track 16-bit RH850 provenance instructions and dynamic stack writes.
        let r1 = (hw0 & 0x1F) as usize;
        let r2 = ((hw0 >> 11) & 0x1F) as usize;
        match op6 {
            // MOV16_rr: mov reg1, reg2
            0b000000 => {
                if (r2 == 3 && r1 != 3) || (r2 == 29 && r1 == 3) {
                    is_dynamic = true;
                }
                if r2 != 0 {
                    reg[r2] = reg[r1];
                }
            }
            // SHL16_ri: shl imm5, reg2
            0b010110 => {
                if r2 != 0 {
                    reg[r2] = if r1 == 2 {
                        RegProv::Scaled4
                    } else {
                        RegProv::Unknown
                    };
                }
            }
            // ADD16_rr: add reg1, reg2
            0b001110 => {
                if r2 == 3 {
                    is_dynamic = true;
                }
                if r2 != 0 {
                    reg[r2] = match (reg[r2], reg[r1]) {
                        (RegProv::Const(tbl), RegProv::Scaled4)
                        | (RegProv::Scaled4, RegProv::Const(tbl))
                        | (RegProv::TablePtr(tbl), _) => RegProv::TablePtr(tbl),
                        _ => RegProv::Unknown,
                    };
                }
            }
            // SUBR16_rr, SUB16_rr: dynamic SP write if r2 == 3, invalidate reg2.
            0b001100 | 0b001101 => {
                if r2 == 3 {
                    is_dynamic = true;
                }
                if r2 != 0 {
                    reg[r2] = RegProv::Unknown;
                }
            }
            // MOV16_ri, ADD16_ri: invalidate reg2.
            0b010000 | 0b010010 if r2 != 0 => {
                reg[r2] = RegProv::Unknown;
            }
            _ => {}
        }

        // Advance conservatively by instruction width (2, 4, or 6 bytes).
        off += rh850_insn_len(code, off);
    }
    is_dynamic
}
