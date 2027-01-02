use crate::{CallEdge, CallEdgeKind, DiscoveredVector, IndirectCallSite, VectorTableKind};
use rustauto_elf::{Elf32Shdr, SHF_EXECINSTR, SHT_PROGBITS};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn section_slice<'a>(
    bytes: &'a [u8],
    off: u32,
    size: u32,
    err: &str,
) -> Result<&'a [u8], String> {
    let start = off as usize;
    let end = start
        .checked_add(size as usize)
        .ok_or_else(|| err.to_string())?;
    bytes.get(start..end).ok_or_else(|| err.to_string())
}

pub fn decode_uleb128(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut val = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *data
            .get(*pos)
            .ok_or_else(|| "truncated ULEB128 in .stack_sizes".to_string())?;
        *pos += 1;
        val |= u64::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            return Ok(val);
        }
        shift += 7;
        if shift >= 64 {
            return Err("ULEB128 overflow in .stack_sizes".to_string());
        }
    }
}

pub(super) fn sext(val: u32, bits: u32) -> i64 {
    let shift = 32 - bits;
    ((val << shift) as i32 >> shift) as i64
}

/// Return the byte length (2, 4, or 6) of the RH850 instruction at `off`
/// (assuming `PREPARE32` and 32-bit `jarl`/`jr` forms were checked first when needed).
pub(super) fn rh850_insn_len(code: &[u8], off: usize) -> usize {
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

pub(super) fn read_rodata_u32(rodata: &[(u32, &[u8])], vaddr: u32) -> Option<u32> {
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
pub(super) fn is_intra_function_jump_table(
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

pub(super) fn decode_tricore_bol_off(insn: u32) -> i64 {
    let lo = (insn >> 16) & 0x3F;
    let mid = (insn >> 28) & 0x0F;
    let hi = (insn >> 22) & 0x3F;
    sext(lo | (mid << 6) | (hi << 10), 16)
}

/// Decode direct calls, fast calls, cross-function tail jumps, indirect call
/// sites, and `svlcx` inside a single TriCore function's machine bytes.
pub fn decode_tricore_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
    has_svlcx: &mut bool,
) {
    decode_tricore_calls_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        &[],
        direct_out,
        indirect_sites_out,
        has_svlcx,
    );
}

/// Like [`decode_tricore_calls`], also suppressing `ji aN` sites proven to
/// load from an intra-function read-only switch jump table.
#[allow(clippy::too_many_arguments)]
pub fn decode_tricore_calls_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
    has_svlcx: &mut bool,
) {
    let (found_svlcx, _) = decode_tricore_calls_and_dynamic_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        rodata,
        direct_out,
        indirect_sites_out,
    );
    *has_svlcx |= found_svlcx;
}

/// Fused TriCore call decoder and dynamic-stack detector in a single pass.
/// Returns `(has_svlcx, is_dynamic_stack)`.
pub(super) fn decode_tricore_calls_and_dynamic_with_rodata(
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

/// Decode direct calls, cross-function tail jumps, and indirect call sites
/// inside a single RH850 function's machine bytes.
pub fn decode_rh850_calls(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
) {
    decode_rh850_calls_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        &[],
        direct_out,
        indirect_sites_out,
    );
}

/// Like [`decode_rh850_calls`], also suppressing `jmp [rN]` sites proven to
/// load from an intra-function read-only switch jump table.
pub fn decode_rh850_calls_with_rodata(
    code: &[u8],
    base_addr: u32,
    func_end: u32,
    addr_to_func: &BTreeMap<u32, String>,
    rodata: &[(u32, &[u8])],
    direct_out: &mut BTreeSet<CallEdge>,
    indirect_sites_out: &mut Vec<IndirectCallSite>,
) {
    let _ = decode_rh850_calls_and_dynamic_with_rodata(
        code,
        base_addr,
        func_end,
        addr_to_func,
        rodata,
        direct_out,
        indirect_sites_out,
    );
}

/// Fused RH850 call decoder and dynamic-stack detector in a single pass.
/// Returns `true` if a dynamic stack-pointer write or frame-pointer setup is detected.
pub(super) fn decode_rh850_calls_and_dynamic_with_rodata(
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

/// Scan a TriCore function body for register-based stack-pointer (`a10`) writes
/// or dynamic frame-pointer (`a14 <- a10`) setups indicating dynamic stack
/// allocation (`alloca` / VLAs).
pub fn detect_tricore_dynamic_stack(code: &[u8]) -> bool {
    let mut off = 0usize;
    while off < code.len() {
        let b0 = code[off];
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            let rd = (hw >> 8) & 0xF;
            let rs = (hw >> 12) & 0xF;
            match b0 {
                // MOV_AA16: mov.aa rd, rs
                0x40 if (rd == 10 && rs != 10) || (rd == 14 && rs == 10) => return true,
                // MOV_A16_rd: mov.a rd, dN; ADD_A16_rr: add.a rd, rs2
                0x60 | 0x30 if rd == 10 => return true,
                _ => {}
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let insn = u32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
            if b0 == 0x01 {
                let rd = (insn >> 28) & 0xF;
                let rs2 = (insn >> 12) & 0xF;
                let op2 = (insn >> 20) & 0xFF;
                match op2 {
                    // MOV_AA32: mov.aa rd, rs2
                    0x00 if (rd == 10 && rs2 != 10) || (rd == 14 && rs2 == 10) => return true,
                    // ADD_A32_rr (0x01), SUB_A32_rr (0x02), ADDSC_A32 (0x60), MOV_A32_rd (0x63)
                    0x01 | 0x02 | 0x60 | 0x63 if rd == 10 => return true,
                    _ => {}
                }
            }
            off += 4;
        }
    }
    false
}

/// Scan an RH850 function body for register-based stack-pointer (`r3`) writes
/// or dynamic frame-pointer (`r29 <- r3`) setups indicating dynamic stack
/// allocation (`alloca` / VLAs).
pub fn detect_rh850_dynamic_stack(code: &[u8]) -> bool {
    let mut off = 0usize;
    while off + 2 <= code.len() {
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        // 32-bit PREPARE32 / DISPOSE32 / jarl / jr disp22
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            if ((insn >> 6) & 0x3FF) == 0b0000011110 && ((insn >> 16) & 0x1F) == 0b00001 {
                off += 4;
                continue;
            }
            if ((insn >> 6) & 0x3FF) == 0b0000011001 {
                off += 4;
                continue;
            }
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160) || (hw0 & 0x07C0) == 0x0780 {
                off += rh850_insn_len(code, off);
                continue;
            }
            let op6 = (hw0 >> 5) & 0x3F;
            // ADDI32_ri (0b110000) / MOVEA32_ri (0b110001)
            if op6 == 0b110000 || op6 == 0b110001 {
                let reg1 = hw0 & 0x1F;
                let reg2 = (hw0 >> 11) & 0x1F;
                if (reg2 == 3 && reg1 != 3) || (reg2 == 29 && reg1 == 3) {
                    return true;
                }
                off += 4;
                continue;
            }
            let len = rh850_insn_len(code, off);
            if len > 2 {
                off += len;
                continue;
            }
        }

        // 16-bit register-register instructions
        let op6 = (hw0 >> 5) & 0x3F;
        let reg1 = hw0 & 0x1F;
        let reg2 = (hw0 >> 11) & 0x1F;
        match op6 {
            // MOV16_rr: mov reg1, reg2
            0b000000 if (reg2 == 3 && reg1 != 3) || (reg2 == 29 && reg1 == 3) => return true,
            // SUBR16_rr (0b001100), SUB16_rr (0b001101), ADD16_rr (0b001110)
            0b001100..=0b001110 if reg2 == 3 => return true,
            _ => {}
        }
        off += 2;
    }
    false
}

/// Estimate a TriCore function's static frame allocation from its prologue
/// bytes when `.stack_sizes` metadata is missing.
/// Stops at the first branch, call, or return instruction.
pub fn estimate_tricore_frame_bytes(code: &[u8]) -> Option<u64> {
    let mut off = 0usize;
    let mut frame = 0u64;
    let mut found = false;
    while off < code.len() {
        let b0 = code[off];
        if (b0 & 1) == 0 {
            if off + 2 > code.len() {
                break;
            }
            let hw = u16::from_le_bytes([code[off], code[off + 1]]);
            if b0 == 0x20 {
                // SUB_A16_sp: sub.a a10, imm8
                let imm8 = u64::from(code[off + 1]);
                if imm8 > 0 {
                    frame = frame.saturating_add(imm8);
                    found = true;
                }
            } else if hw == 0x9000
                || matches!(
                    b0,
                    0x3C | 0xDC
                        | 0x7C
                        | 0xFC
                        | 0x1E
                        | 0x5E
                        | 0x6E
                        | 0x7E
                        | 0x9E
                        | 0xBE
                        | 0xDE
                        | 0xEE
                        | 0xFE
                )
            {
                break;
            }
            off += 2;
        } else {
            if off + 4 > code.len() {
                break;
            }
            let insn = u32::from_le_bytes([code[off], code[off + 1], code[off + 2], code[off + 3]]);
            let rd = (insn >> 8) & 0xF;
            let rs1 = (insn >> 12) & 0xF;
            match b0 {
                0x49 => {
                    // LEA32 (BO): lea a10, [a10]off10
                    let op2 = (insn >> 22) & 0x3F;
                    if rd == 10 && rs1 == 10 && op2 == 0x28 {
                        let off10 = (((insn >> 28) & 0xF) << 6) | ((insn >> 16) & 0x3F);
                        let delta = sext(off10, 10);
                        if delta < 0 {
                            frame = frame.saturating_add((-delta) as u64);
                            found = true;
                        }
                    }
                }
                0xD9 => {
                    // LEA32_bol (BOL): lea a10, [a10]off16
                    if rd == 10 && rs1 == 10 {
                        let off16 = (((insn >> 22) & 0x3F) << 10)
                            | (((insn >> 28) & 0xF) << 6)
                            | ((insn >> 16) & 0x3F);
                        let delta = sext(off16, 16);
                        if delta < 0 {
                            frame = frame.saturating_add((-delta) as u64);
                            found = true;
                        }
                    }
                }
                0x6D | 0x61 | 0xED | 0x2D | 0x1D | 0x9D | 0x5D | 0x1F | 0x3F | 0x5F | 0x6F
                | 0x7F | 0x9F | 0xBF | 0xDF | 0xEF | 0xFF => break,
                0x0D => {
                    // Stop on SYS ret (0x00) / rfe (0x07), but keep scanning past svlcx (0x08).
                    let op2 = (insn >> 22) & 0x3F;
                    if op2 == 0x00 || op2 == 0x07 {
                        break;
                    }
                }
                _ => {}
            }
            off += 4;
        }
    }
    if found { Some(frame) } else { None }
}

/// Estimate an RH850 function's static frame allocation from its prologue bytes
/// when `.stack_sizes` metadata is missing.
/// Stops at the first branch, call, dispose, or return instruction.
pub fn estimate_rh850_frame_bytes(code: &[u8]) -> Option<u64> {
    let mut off = 0usize;
    let mut frame = 0u64;
    let mut found = false;
    while off + 2 <= code.len() {
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        // 16-bit jmp [reg1] or bcond disp9
        if (hw0 & 0xFFE0) == 0x0060 || (hw0 & 0x0780) == 0x0580 {
            break;
        }
        // 16-bit add imm5, reg2 (r3 = sp)
        if ((hw0 >> 5) & 0x3F) == 0b010010 {
            let reg2 = (hw0 >> 11) & 0x1F;
            let imm5 = sext(u32::from(hw0 & 0x1F), 5);
            if reg2 == 3 && imm5 < 0 {
                frame = frame.saturating_add((-imm5) as u64);
                found = true;
            }
            off += 2;
            continue;
        }
        // 48-bit jarl/jr disp32
        if (hw0 & 0x07FF) == 0x02E0 {
            break;
        }
        if off + 4 <= code.len() {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let insn = u32::from(hw0) | (u32::from(hw1) << 16);
            // PREPARE32: list12 (saved regs) + imm5 (extra words).
            // Check BEFORE jarl/jr disp22 since both match (hw0 & 0x07C0) == 0x0780.
            if ((insn >> 6) & 0x3FF) == 0b0000011110 && ((insn >> 16) & 0x1F) == 0b00001 {
                let list12 = ((insn >> 21) << 1) | (insn & 1);
                let imm5 = (insn >> 1) & 0x1F;
                let total = u64::from(list12.count_ones() + imm5) * 4;
                if total > 0 {
                    frame = frame.saturating_add(total);
                    found = true;
                }
                off += 4;
                continue;
            }
            // PUSHSP r{rh}-r{rt}: Inst{31-27}=rt, Inst{26-16}=0b00101100000,
            // Inst{15-5}=0b01000111111, Inst{4-0}=rh.
            if (hw0 & 0xFFE0) == 0x47E0 && (hw1 & 0x07FF) == 0x0160 {
                let rh = hw0 & 0x1F;
                let rt = (hw1 >> 11) & 0x1F;
                if rt >= rh {
                    let pushed = u64::from(rt - rh + 1) * 4;
                    frame = frame.saturating_add(pushed);
                    found = true;
                }
                off += 4;
                continue;
            }
            // POPSP r{rh}-r{rt}: epilogue boundary.
            if (hw0 & 0xFFE0) == 0x67E0 && (hw1 & 0x07FF) == 0x0160 {
                break;
            }
            // HALT / EIRET / FERET: terminator / exception-return boundary.
            if hw0 == 0x07E0 && matches!(hw1, 0x0120 | 0x0148 | 0x014A) {
                break;
            }
            // DISPOSE32 / DISPOSE32_RET
            if ((insn >> 6) & 0x3FF) == 0b0000011001 {
                break;
            }
            // 32-bit jarl [reg1], reg2 or jarl/jr disp22
            if ((hw0 & 0xFFE0) == 0x07E0 && (hw1 & 0x07FF) == 0x0160) || (hw0 & 0x07C0) == 0x0780 {
                break;
            }
            // ADDI32_ri (0b110000) / MOVEA32_ri (0b110001): reg1=r3, reg2=r3, imm16<0
            let op6 = (hw0 >> 5) & 0x3F;
            if op6 == 0b110000 || op6 == 0b110001 {
                let reg1 = hw0 & 0x1F;
                let reg2 = (hw0 >> 11) & 0x1F;
                let imm16 = (hw1 as i16) as i64;
                if reg1 == 3 && reg2 == 3 && imm16 < 0 {
                    frame = frame.saturating_add((-imm16) as u64);
                    found = true;
                }
                off += 4;
                continue;
            }
        } else if (hw0 & 0x07C0) == 0x0780 {
            break;
        }
        off += rh850_insn_len(code, off);
    }
    if found { Some(frame) } else { None }
}

pub(super) fn parse_vector_section_kind(name: &str) -> Option<(VectorTableKind, Option<u8>)> {
    let parse_suffix = |rest: &str| -> Option<Option<u8>> {
        if rest.is_empty() {
            return Some(None);
        }
        let digits = rest
            .strip_prefix("_tc")
            .or_else(|| rest.strip_prefix("_cpu"))
            .or_else(|| rest.strip_prefix('.'))?;
        let core_id: u8 = digits.parse().ok()?;
        (core_id <= 5).then_some(Some(core_id))
    };

    if let Some(rest) = name.strip_prefix(".traptab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::Trap, c));
    }
    if let Some(rest) = name.strip_prefix(".inttab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::Interrupt, c));
    }
    if let Some(rest) = name.strip_prefix(".hvtab") {
        return parse_suffix(rest).map(|c| (VectorTableKind::HypervisorTrap, c));
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rh850VectorSectionKind {
    VectorTable,
    EiintTable,
}

pub(super) fn parse_rh850_vector_section_kind(
    name: &str,
) -> Option<(Rh850VectorSectionKind, Option<u8>)> {
    let parse_suffix = |rest: &str| -> Option<Option<u8>> {
        if rest.is_empty() {
            return Some(None);
        }
        let digits = rest
            .strip_prefix("_pe")
            .or_else(|| rest.strip_prefix("_core"))
            .or_else(|| rest.strip_prefix('.'))?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let core_id: u8 = digits.parse().ok()?;
        (core_id <= 3).then_some(Some(core_id))
    };

    if let Some(rest) = name.strip_prefix(".vectortable") {
        return parse_suffix(rest).map(|c| (Rh850VectorSectionKind::VectorTable, c));
    }
    if let Some(rest) = name.strip_prefix(".eiint_table") {
        return parse_suffix(rest).map(|c| (Rh850VectorSectionKind::EiintTable, c));
    }
    None
}

fn decode_rh850_branch_target(code: &[u8], off: usize, pc: u32) -> Option<(u32, usize)> {
    if off + 2 > code.len() {
        return None;
    }
    let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
    // 48-bit jr/jarl disp32: hw0 = (reg2 << 11) | 0x02E0
    if (hw0 & 0x07FF) == 0x02E0 && off + 6 <= code.len() {
        let disp32 =
            i32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]]);
        let target = (pc as i64 + disp32 as i64) as u32;
        return Some((target, 6));
    }
    // 32-bit jr/jarl disp22: hw0 = (reg2 << 11) | 0x0780 | disp22{21-16}
    // Exclude PREPARE32 ((hw1 & 0x1F) == 1) and 48-bit disp23 loads/stores ((hw1 & 1) == 1).
    if (hw0 & 0x07C0) == 0x0780 && off + 4 <= code.len() {
        let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
        if (hw1 & 1) == 0 {
            let disp22 = ((u32::from(hw0 & 0x3F) << 16) | u32::from(hw1)) & 0x3F_FFFE;
            let disp = sext(disp22, 22);
            let target = (pc as i64 + disp) as u32;
            return Some((target, 4));
        }
    }
    None
}

/// Decode an unconditional RH850 `jr disp22` or `jr disp32` (`reg2 == 0` only,
/// excluding `jarl` calls that write a link register).
fn decode_rh850_uncond_jr(code: &[u8], off: usize, pc: u32) -> Option<(u32, usize)> {
    if off + 2 > code.len() {
        return None;
    }
    let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
    if hw0 == 0x02E0 && off + 6 <= code.len() {
        let disp32 =
            i32::from_le_bytes([code[off + 2], code[off + 3], code[off + 4], code[off + 5]]);
        let target = (pc as i64 + disp32 as i64) as u32;
        return Some((target, 6));
    }
    if (hw0 & 0xFFC0) == 0x0780 && off + 4 <= code.len() {
        let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
        if (hw1 & 1) == 0 {
            let disp22 = ((u32::from(hw0 & 0x3F) << 16) | u32::from(hw1)) & 0x3F_FFFE;
            let disp = sext(disp22, 22);
            let target = (pc as i64 + disp) as u32;
            return Some((target, 4));
        }
    }
    None
}

fn slice_exec_at_addr<'a>(bytes: &'a [u8], sections: &[Elf32Shdr], addr: u32) -> Option<&'a [u8]> {
    for sh in sections {
        if sh.sh_type == SHT_PROGBITS
            && (sh.sh_flags & SHF_EXECINSTR) != 0
            && addr >= sh.sh_addr
            && addr < sh.sh_addr.saturating_add(sh.sh_size)
        {
            let rel = (addr - sh.sh_addr) as usize;
            let start = (sh.sh_offset as usize).checked_add(rel)?;
            let end = (sh.sh_offset as usize).checked_add(sh.sh_size as usize)?;
            return bytes.get(start..end);
        }
    }
    None
}

/// Inspect machine code at `target_addr` to determine whether it is a pure
/// default halt stub (such as `bsp/common/rh850_vectors.inc` stubs that record
/// exception registers and execute `halt` without allocating stack or calling
/// functions). Fails closed (`false`) on any unrecognized instruction so
/// user-overridden weak handlers (including `_default_exception_handler` and
/// `_default_eiint_handler`) are never silently dropped.
fn is_rh850_halt_stub_code(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    target_addr: u32,
    depth: u8,
) -> bool {
    if depth > 3 {
        return false;
    }
    let Some(code) = slice_exec_at_addr(bytes, sections, target_addr) else {
        return false;
    };
    let limit = code.len().min(128);
    let mut off = 0usize;
    while off + 2 <= limit {
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        // Direct `halt` instruction: 0x07E0, 0x0120
        if off + 4 <= limit
            && hw0 == 0x07E0
            && u16::from_le_bytes([code[off + 2], code[off + 3]]) == 0x0120
        {
            return true;
        }
        // Unconditional `jr` trampoline to the next stub (e.g. `_eiint_chN_handler`
        // -> `_default_eiint_handler` -> `_default_exception_handler`).
        let pc = target_addr.wrapping_add(off as u32);
        if let Some((next_target, _)) = decode_rh850_uncond_jr(code, off, pc) {
            if next_target == target_addr {
                return false;
            }
            return is_rh850_halt_stub_code(bytes, sections, next_target, depth + 1);
        }
        // Allow only the exact straight-line, non-stack-using instructions used
        // in `bsp/common/rh850_vectors.inc` default stubs before `jr`/`halt`:
        // - `nop` (0x0000)
        // - `mov imm5, r10` ((hw0 & 0xFFE0) == 0x5200)
        // - `movea imm16, r0, r10` (hw0 == 0x5620)
        // - `mov imm32, r10|r11` (hw0 == 0x062A || hw0 == 0x062B)
        // - `stsr regID, reg2, selID` ((hw0 & 0x07E0) == 0x07E0 && (hw1 & 0x07FF) == 0x0040)
        // - `st.w reg2, disp16[reg1]` with reg1 != sp(r3)
        if hw0 == 0x0000 || (hw0 & 0xFFE0) == 0x5200 {
            off += 2;
        } else if hw0 == 0x5620 && off + 4 <= limit {
            off += 4;
        } else if (hw0 == 0x062A || hw0 == 0x062B) && off + 6 <= limit {
            off += 6;
        } else if off + 4 <= limit {
            let hw1 = u16::from_le_bytes([code[off + 2], code[off + 3]]);
            let is_stsr = (hw0 & 0x07E0) == 0x07E0 && (hw1 & 0x07FF) == 0x0040;
            let is_non_sp_stw = (hw0 & 0x07E0) == 0x0760 && (hw1 & 1) == 1 && (hw0 & 0x1F) != 3;
            if is_stsr || is_non_sp_stw {
                off += 4;
            } else {
                return false;
            }
        } else {
            return false;
        }
    }
    false
}

/// Follow a minimal `STT_NOTYPE` default vector trampoline (`[mov imm, r10;] jr target`)
/// to find the target `STT_FUNC` symbol when a user overrides a weak catch-all
/// handler such as `_default_exception_handler` or `_default_eiint_handler`.
fn follow_rh850_notype_trampoline(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    target_addr: u32,
    addr_to_func: &BTreeMap<u32, String>,
    depth: u8,
) -> Option<String> {
    if depth > 2 {
        return None;
    }
    let code = slice_exec_at_addr(bytes, sections, target_addr)?;
    let limit = code.len().min(16);
    let mut off = 0usize;
    while off + 2 <= limit {
        let pc = target_addr.wrapping_add(off as u32);
        if let Some((next_target, _)) = decode_rh850_uncond_jr(code, off, pc) {
            if let Some(sym) = addr_to_func.get(&next_target) {
                return Some(sym.clone());
            }
            if next_target != target_addr {
                return follow_rh850_notype_trampoline(
                    bytes,
                    sections,
                    next_target,
                    addr_to_func,
                    depth + 1,
                );
            }
            return None;
        }
        let hw0 = u16::from_le_bytes([code[off], code[off + 1]]);
        if hw0 == 0x0000 || (hw0 & 0xFFE0) == 0x5200 {
            off += 2;
        } else if hw0 == 0x5620 && off + 4 <= limit {
            off += 4;
        } else if hw0 == 0x062A && off + 6 <= limit {
            off += 6;
        } else {
            return None;
        }
    }
    None
}

fn resolve_rh850_vector_handler(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    target_addr: u32,
    addr_to_func: &BTreeMap<u32, String>,
) -> Option<String> {
    if target_addr == 0 {
        return None;
    }
    if is_rh850_halt_stub_code(bytes, sections, target_addr, 0) {
        return None;
    }
    if let Some(sym) = addr_to_func.get(&target_addr) {
        return Some(sym.clone());
    }
    follow_rh850_notype_trampoline(bytes, sections, target_addr, addr_to_func, 0)
}

pub(super) fn decode_rh850_vector_slot(slot: &[u8], slot_addr: u32) -> Option<u32> {
    let mut off = 0usize;
    while off + 2 <= slot.len() {
        let pc = slot_addr.wrapping_add(off as u32);
        if let Some((target, _)) = decode_rh850_branch_target(slot, off, pc) {
            return Some(target);
        }
        let hw0 = u16::from_le_bytes([slot[off], slot[off + 1]]);
        // Stop on `jmp [lp]` return (0x007F), `halt` (0x07E0, 0x0120),
        // `eiret` (0x07E0, 0x0148), or `feret` (0x07E0, 0x014A).
        if hw0 == 0x007F {
            break;
        }
        if off + 4 <= slot.len()
            && hw0 == 0x07E0
            && matches!(
                u16::from_le_bytes([slot[off + 2], slot[off + 3]]),
                0x0120 | 0x0148 | 0x014A
            )
        {
            break;
        }
        let step = rh850_insn_len(slot, off);
        if step == 0 {
            break;
        }
        off += step;
    }
    None
}

pub(super) fn discover_rh850_vectors(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    addr_to_func: &BTreeMap<u32, String>,
) -> Vec<DiscoveredVector> {
    let mut out = Vec::new();
    for sh in sections {
        if sh.sh_type != SHT_PROGBITS {
            continue;
        }
        let Some((sec_kind, table_core)) = parse_rh850_vector_section_kind(&sh.name) else {
            continue;
        };
        let Ok(data) = section_slice(bytes, sh.sh_offset, sh.sh_size, "truncated vector section")
        else {
            continue;
        };
        match sec_kind {
            Rh850VectorSectionKind::VectorTable => {
                // 32 slots at 16-byte stride (0x000..0x1F0); skip slot 0 (RESET).
                let slot_count = (data.len() / 16).min(32);
                for slot_idx in 1..slot_count {
                    let slot_off = slot_idx * 16;
                    let slot = &data[slot_off..slot_off + 16];
                    let slot_addr = sh.sh_addr.wrapping_add(slot_off as u32);
                    let Some(target) = decode_rh850_vector_slot(slot, slot_addr) else {
                        continue;
                    };
                    let Some(symbol) =
                        resolve_rh850_vector_handler(bytes, sections, target, addr_to_func)
                    else {
                        continue;
                    };
                    let (table_kind, logical_slot) = if slot_idx <= 15 {
                        let kind = if slot_idx == 2 {
                            VectorTableKind::HypervisorTrap
                        } else {
                            VectorTableKind::Trap
                        };
                        (kind, slot_idx as u32)
                    } else {
                        (VectorTableKind::Interrupt, (slot_idx - 16) as u32)
                    };
                    out.push(DiscoveredVector {
                        table_kind,
                        section_name: sh.name.clone(),
                        table_core,
                        slot_index: logical_slot,
                        symbol,
                        extra_upper_csa: 0,
                        extra_lower_csa: 0,
                    });
                }
            }
            Rh850VectorSectionKind::EiintTable => {
                // Up to 1024 32-bit little-endian handler addresses (INTC1 + INTC2).
                let entry_count = (data.len() / 4).min(1024);
                for ch in 0..entry_count {
                    let off = ch * 4;
                    let target = u32::from_le_bytes([
                        data[off],
                        data[off + 1],
                        data[off + 2],
                        data[off + 3],
                    ]);
                    let Some(symbol) =
                        resolve_rh850_vector_handler(bytes, sections, target, addr_to_func)
                    else {
                        continue;
                    };
                    out.push(DiscoveredVector {
                        table_kind: VectorTableKind::Interrupt,
                        section_name: sh.name.clone(),
                        table_core,
                        slot_index: ch as u32,
                        symbol,
                        extra_upper_csa: 0,
                        extra_lower_csa: 0,
                    });
                }
            }
        }
    }
    out
}

pub(super) fn decode_tricore_vector_slot(
    slot: &[u8],
    slot_addr: u32,
    addr_to_func: &BTreeMap<u32, String>,
    addr_to_exec_sym: &BTreeMap<u32, String>,
) -> Option<(String, u64, u64)> {
    let mut off = 0usize;
    let mut slot_has_svlcx = false;
    while off < slot.len() {
        let b0 = slot[off];
        let pc = slot_addr.wrapping_add(off as u32);
        if (b0 & 1) == 0 {
            if off + 2 > slot.len() {
                break;
            }
            let hw = u16::from_le_bytes([slot[off], slot[off + 1]]);
            if b0 == 0x3C {
                // J16: j disp8
                let disp = sext(((hw >> 8) as u32) & 0xFF, 8) << 1;
                let target = (pc as i64 + disp) as u32;
                if let Some(name) = addr_to_func
                    .get(&target)
                    .or_else(|| addr_to_exec_sym.get(&target))
                {
                    return Some((name.clone(), 0, u64::from(slot_has_svlcx)));
                }
            } else if hw == 0x9000 || hw == 0x00A0 {
                // ret (0x9000) or debug (0x00A0)
                break;
            }
            off += 2;
        } else {
            if off + 4 > slot.len() {
                break;
            }
            let b1 = slot[off + 1];
            let b2 = slot[off + 2];
            let b3 = slot[off + 3];
            let insn = u32::from_le_bytes([b0, b1, b2, b3]);
            match b0 {
                0x1D | 0x6D | 0x61 => {
                    // J32 (0x1D), CALL32 (0x6D), FCALL32 (0x61)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let disp = sext(d24, 24) << 1;
                    let target = (pc as i64 + disp) as u32;
                    if let Some(name) = addr_to_func
                        .get(&target)
                        .or_else(|| addr_to_exec_sym.get(&target))
                    {
                        let extra_upper = u64::from(b0 == 0x6D);
                        let extra_lower = u64::from(slot_has_svlcx) + u64::from(b0 == 0x61);
                        return Some((name.clone(), extra_upper, extra_lower));
                    }
                }
                0x9D | 0xED | 0xE1 => {
                    // JA32 (0x9D), CALLA32 (0xED), FCALLA32 (0xE1)
                    let d24 = (u32::from(b1) << 16) | (u32::from(b3) << 8) | u32::from(b2);
                    let target = ((d24 >> 20) << 28) | ((d24 & 0xF_FFFF) << 1);
                    if let Some(name) = addr_to_func
                        .get(&target)
                        .or_else(|| addr_to_exec_sym.get(&target))
                    {
                        let extra_upper = u64::from(b0 == 0xED);
                        let extra_lower = u64::from(slot_has_svlcx) + u64::from(b0 == 0xE1);
                        return Some((name.clone(), extra_upper, extra_lower));
                    }
                }
                0x0D => {
                    let op2 = (insn >> 22) & 0x3F;
                    if op2 == 0x08 {
                        // SVLCX
                        slot_has_svlcx = true;
                    } else if op2 == 0x00 || op2 == 0x07 {
                        // ret / rfe
                        break;
                    }
                }
                _ => {}
            }
            off += 4;
        }
    }
    None
}

pub(super) fn discover_tricore_vectors(
    bytes: &[u8],
    sections: &[Elf32Shdr],
    addr_to_func: &BTreeMap<u32, String>,
    addr_to_exec_sym: &BTreeMap<u32, String>,
) -> Vec<DiscoveredVector> {
    let mut out = Vec::new();
    for sh in sections {
        if sh.sh_type != SHT_PROGBITS || sh.sh_size < 32 {
            continue;
        }
        let Some((table_kind, table_core)) = parse_vector_section_kind(&sh.name) else {
            continue;
        };
        let Ok(data) = section_slice(bytes, sh.sh_offset, sh.sh_size, "truncated vector section")
        else {
            continue;
        };
        let max_slots = match table_kind {
            VectorTableKind::Trap | VectorTableKind::HypervisorTrap => 8usize,
            VectorTableKind::Interrupt => 256usize,
        };
        let slot_count = (data.len() / 32).min(max_slots);
        for slot_idx in 0..slot_count {
            let slot_off = slot_idx * 32;
            let slot = &data[slot_off..slot_off + 32];
            let slot_addr = sh.sh_addr.wrapping_add(slot_off as u32);
            if let Some((symbol, extra_upper_csa, extra_lower_csa)) =
                decode_tricore_vector_slot(slot, slot_addr, addr_to_func, addr_to_exec_sym)
            {
                out.push(DiscoveredVector {
                    table_kind,
                    section_name: sh.name.clone(),
                    table_core,
                    slot_index: slot_idx as u32,
                    symbol,
                    extra_upper_csa,
                    extra_lower_csa,
                });
            }
        }
    }
    out
}
