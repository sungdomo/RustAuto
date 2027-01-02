use crate::policy::{AccessKind, FfiPolicy};
use crate::{
    TransferKind, analyze_elf_ffi, parse_policy_json, render_csv, render_json, render_sarif,
    render_text,
};
use rustauto_elf::test_support::{Elf32Builder, SectionSpec, SymbolSpec};
use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, ET_REL, SHF_ALLOC, SHF_EXECINSTR, SHF_WRITE, SHT_NOBITS,
    SHT_PROGBITS, SHT_RELA, STB_GLOBAL, STT_OBJECT,
};
use rustauto_targets::json::parse_json;

// ---- TriCore instruction encoders for synthetic fixtures ----

fn tc_call32(pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
    let b1 = ((disp >> 16) & 0xFF) as u8;
    let b2 = (disp & 0xFF) as u8;
    let b3 = ((disp >> 8) & 0xFF) as u8;
    [0x6D, b1, b2, b3]
}

fn tc_fcall32(pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
    let b1 = ((disp >> 16) & 0xFF) as u8;
    let b2 = (disp & 0xFF) as u8;
    let b3 = ((disp >> 8) & 0xFF) as u8;
    [0x61, b1, b2, b3]
}

fn tc_j32(pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
    let b1 = ((disp >> 16) & 0xFF) as u8;
    let b2 = (disp & 0xFF) as u8;
    let b3 = ((disp >> 8) & 0xFF) as u8;
    [0x1D, b1, b2, b3]
}

fn tc_calli(reg: u32) -> [u8; 4] {
    let insn = 0x2Du32 | ((reg & 0xF) << 8);
    insn.to_le_bytes()
}

fn tc_movh_a(rd: u32, imm16: u16) -> [u8; 4] {
    let insn = 0x91u32 | (u32::from(imm16) << 12) | ((rd & 0xF) << 28);
    insn.to_le_bytes()
}

fn tc_bol(op: u8, reg_lo: u32, base: u32, off: i16) -> [u8; 4] {
    let u = off as u16 as u32;
    let lo6 = u & 0x3F;
    let mid4 = (u >> 6) & 0xF;
    let hi6 = (u >> 10) & 0x3F;
    let insn = u32::from(op)
        | ((reg_lo & 0xF) << 8)
        | ((base & 0xF) << 12)
        | (lo6 << 16)
        | (hi6 << 22)
        | (mid4 << 28);
    insn.to_le_bytes()
}

fn tc_lea(rd: u32, base: u32, off: i16) -> [u8; 4] {
    tc_bol(0xD9, rd, base, off)
}

fn tc_ld_w_bol(rd: u32, base: u32, off: i16) -> [u8; 4] {
    tc_bol(0x19, rd, base, off)
}

fn tc_st_w_bol(rs2: u32, base: u32, off: i16) -> [u8; 4] {
    tc_bol(0x59, rs2, base, off)
}

fn tc_ret16() -> [u8; 2] {
    0x9000u16.to_le_bytes()
}

// ---- RH850 instruction encoders for synthetic fixtures ----

fn rh_jarl22(pc: u32, target: u32, link_reg: u16) -> [u8; 4] {
    let disp = (target as i64 - pc as i64) as u32 & 0x3F_FFFE;
    let hw0 = (link_reg << 11) | 0x0780 | (((disp >> 16) & 0x3F) as u16);
    let hw1 = (disp & 0xFFFF) as u16;
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&hw1.to_le_bytes());
    out
}

fn rh_jr22(pc: u32, target: u32) -> [u8; 4] {
    rh_jarl22(pc, target, 0)
}

fn rh_jarl_indirect(reg1: u16, link_reg: u16) -> [u8; 4] {
    let hw0 = 0x07E0 | (reg1 & 0x1F);
    let hw1 = ((link_reg & 0x1F) << 11) | 0x0160;
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&hw1.to_le_bytes());
    out
}

fn rh_movhi(imm16: u16, r1: u16, r2: u16) -> [u8; 4] {
    let hw0 = ((r2 & 0x1F) << 11) | (0b110010 << 5) | (r1 & 0x1F);
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&imm16.to_le_bytes());
    out
}

fn rh_ld_w(disp: i16, r1: u16, r2: u16) -> [u8; 4] {
    let hw0 = ((r2 & 0x1F) << 11) | (0b111001 << 5) | (r1 & 0x1F);
    let hw1 = ((disp as u16) & !1) | 1;
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&hw1.to_le_bytes());
    out
}

fn rh_st_w(disp: i16, r1: u16, r2: u16) -> [u8; 4] {
    let hw0 = ((r2 & 0x1F) << 11) | (0b111011 << 5) | (r1 & 0x1F);
    let hw1 = ((disp as u16) & !1) | 1;
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&hw1.to_le_bytes());
    out
}

fn rh_jmp_lp() -> [u8; 2] {
    (0x0060u16 | 31).to_le_bytes()
}

fn encode_rela(r_offset: u32, sym_idx: u32, r_type: u32, r_addend: i32) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[0..4].copy_from_slice(&r_offset.to_le_bytes());
    out[4..8].copy_from_slice(&((sym_idx << 8) | (r_type & 0xFF)).to_le_bytes());
    out[8..12].copy_from_slice(&(r_addend as u32).to_le_bytes());
    out
}

#[test]
fn tricore_catches_qm_to_asil_d_calls_tail_jumps_indirect_and_data_writes() {
    let qm_code_addr = 0x8000_1000u32;
    let asil_d_code_addr = 0x8000_2000u32;
    let asil_d_data_addr = 0x7000_1000u32;
    let asil_d_bss_addr = 0x7000_2000u32;
    let asil_d_const_addr = 0x8000_4000u32;

    // qm_entry at 0x8000_1000:
    //   call32 asil_d_fn         (0x8000_2000) -> illegal DirectCall
    //   fcall32 asil_d_fast      (0x8000_2010) -> illegal FastCall
    //   calli a2                 (bound to asil_d_cb) -> illegal BoundIndirectCall
    //   movh.a a4, 0x7000
    //   lea    a4, [a4]0x1000    -> 0x7000_1000 (asil_d_var in .autosar_data_asil_d)
    //   st.w   [a4]0, d0         -> illegal MemoryWrite
    //   st.w   [a0]0x10, d1      -> A0 = 0x7000_2000 -> 0x7000_2010 (asil_d_bss_var) -> illegal MemoryWrite
    //   j32    asil_d_tail       (0x8000_2020) -> illegal TailJump
    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_call32(qm_code_addr, asil_d_code_addr));
    qm_code.extend_from_slice(&tc_fcall32(qm_code_addr + 4, asil_d_code_addr + 0x10));
    qm_code.extend_from_slice(&tc_calli(2));
    qm_code.extend_from_slice(&tc_movh_a(4, 0x7000));
    qm_code.extend_from_slice(&tc_lea(4, 4, 0x1000));
    qm_code.extend_from_slice(&tc_st_w_bol(0, 4, 0));
    qm_code.extend_from_slice(&tc_st_w_bol(1, 0, 0x10));
    qm_code.extend_from_slice(&tc_j32(qm_code_addr + 28, asil_d_code_addr + 0x20));

    // asil_d_fn at 0x8000_2000:
    //   reads .autosar_const_asil_d (0x8000_4000) -> ALLOWED
    let mut asil_d_code = Vec::new();
    asil_d_code.extend_from_slice(&tc_movh_a(4, 0x8000));
    asil_d_code.extend_from_slice(&tc_ld_w_bol(2, 4, 0x4000));
    asil_d_code.extend_from_slice(&tc_ret16());
    while asil_d_code.len() < 0x10 {
        asil_d_code.push(0);
    }
    // asil_d_fast at +0x10
    asil_d_code.extend_from_slice(&tc_ret16());
    while asil_d_code.len() < 0x20 {
        asil_d_code.push(0);
    }
    // asil_d_tail at +0x20
    asil_d_code.extend_from_slice(&tc_ret16());
    while asil_d_code.len() < 0x30 {
        asil_d_code.push(0);
    }
    // asil_d_cb at +0x30
    asil_d_code.extend_from_slice(&tc_ret16());

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_code_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        asil_d_code_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    let mut data_sec = SectionSpec::progbits(".autosar_data_asil_d", &[0u8; 64]);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = asil_d_data_addr;
    b.add_section(data_sec);

    let bss_sec = SectionSpec::nobits(
        ".autosar_bss_asil_d",
        SHF_ALLOC | SHF_WRITE,
        asil_d_bss_addr,
        64,
    );
    b.add_section(bss_sec);

    let mut const_sec = SectionSpec::progbits(".autosar_const_asil_d", &[0x42u8; 32]);
    const_sec.sh_flags = SHF_ALLOC;
    const_sec.sh_addr = asil_d_const_addr;
    b.add_section(const_sec);

    // Elf32Builder section indices with symtab: 1=qm_code, 2=asil_d_code,
    // 3=.symtab, 4=.strtab, 5=.shstrtab, 6=data, 7=bss, 8=const
    b.add_func_symbol("qm_entry", qm_code_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol("asil_d_fn", asil_d_code_addr, 10, asil_d_sec);
    b.add_func_symbol("asil_d_fast", asil_d_code_addr + 0x10, 2, asil_d_sec);
    b.add_func_symbol("asil_d_tail", asil_d_code_addr + 0x20, 2, asil_d_sec);
    b.add_func_symbol("asil_d_cb", asil_d_code_addr + 0x30, 2, asil_d_sec);
    b.add_symbol(SymbolSpec::typed(
        "asil_d_var",
        asil_d_data_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        6,
    ));
    b.add_symbol(SymbolSpec::typed(
        "asil_d_bss_var",
        asil_d_bss_addr + 0x10,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        7,
    ));
    b.add_symbol(SymbolSpec::typed(
        "asil_d_lut",
        asil_d_const_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        8,
    ));
    b.add_abs_symbol("_SMALL_DATA_", asil_d_bss_addr);

    let elf = b.build();
    let policy = parse_policy_json(
        r#"{
            "indirect_calls": {
                "qm_entry": ["asil_d_cb"]
            }
        }"#,
    )
    .expect("valid policy");

    let report = analyze_elf_ffi(&elf, &policy).expect("analysis succeeds");
    assert!(!report.policy_passed());
    assert!(!report.passed());
    assert_eq!(report.checked_reads, 1);
    assert_eq!(report.checked_writes, 2);

    let pairs: Vec<(&str, &str, AccessKind, TransferKind)> = report
        .violations
        .iter()
        .map(|v| {
            (
                v.source_symbol.as_str(),
                v.target_symbol.as_str(),
                v.access_kind,
                v.transfer_kind,
            )
        })
        .collect();

    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_fn",
        AccessKind::Execute,
        TransferKind::DirectCall
    )));
    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_fast",
        AccessKind::Execute,
        TransferKind::FastCall
    )));
    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_tail",
        AccessKind::Execute,
        TransferKind::TailJump
    )));
    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_cb",
        AccessKind::Execute,
        TransferKind::BoundIndirectCall
    )));
    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_var",
        AccessKind::Write,
        TransferKind::MemoryWrite
    )));
    assert!(pairs.contains(&(
        "qm_entry",
        "asil_d_bss_var",
        AccessKind::Write,
        TransferKind::MemoryWrite
    )));
    // ASIL_D read of .autosar_const_asil_d must be permitted (no violation for asil_d_fn).
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.source_symbol == "asil_d_fn")
    );
}

#[test]
fn rh850_catches_qm_to_asil_d_calls_tail_jumps_indirect_and_gp_or_movhi_stores() {
    let qm_code_addr = 0x0001_0000u32;
    let asil_d_code_addr = 0x0001_2000u32;
    let asil_d_data_addr = 0xFDE0_1000u32;
    let asil_d_bss_addr = 0xFDE0_2000u32;
    let asil_d_const_addr = 0x0001_4000u32;

    // qm_entry:
    //   +0x00: jarl asil_d_fn, lp          -> DirectCall violation
    //   +0x04: jarl [r6], lp               -> BoundIndirectCall violation (bound to asil_d_cb)
    //   +0x08: movhi 0xFDE0, r0, r7        -> r7 = 0xFDE0_0000
    //   +0x0C: st.w r8, 0x1000[r7]         -> write 0xFDE0_1000 (.autosar_data_asil_d) violation
    //   +0x10: st.w r9, 0x0020[gp]         -> gp=0xFDE0_2000 -> write 0xFDE0_2020 (.autosar_bss_asil_d) violation
    //   +0x14: jr asil_d_tail              -> TailJump violation
    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&rh_jarl22(qm_code_addr, asil_d_code_addr, 31));
    qm_code.extend_from_slice(&rh_jarl_indirect(6, 31));
    qm_code.extend_from_slice(&rh_movhi(0xFDE0, 0, 7));
    qm_code.extend_from_slice(&rh_st_w(0x1000, 7, 8));
    qm_code.extend_from_slice(&rh_st_w(0x0020, 4, 9));
    qm_code.extend_from_slice(&rh_jr22(qm_code_addr + 0x14, asil_d_code_addr + 0x10));

    // asil_d_fn at 0x0001_2000:
    //   movhi 0x0001, r0, r7
    //   ld.w  0x4000[r7], r10              -> read 0x0001_4000 (.autosar_const_asil_d) ALLOWED
    //   jmp   [lp]
    let mut asil_d_code = Vec::new();
    asil_d_code.extend_from_slice(&rh_movhi(0x0001, 0, 7));
    asil_d_code.extend_from_slice(&rh_ld_w(0x4000, 7, 10));
    asil_d_code.extend_from_slice(&rh_jmp_lp());
    while asil_d_code.len() < 0x10 {
        asil_d_code.push(0);
    }
    // asil_d_tail at +0x10
    asil_d_code.extend_from_slice(&rh_jmp_lp());
    while asil_d_code.len() < 0x20 {
        asil_d_code.push(0);
    }
    // asil_d_cb at +0x20
    asil_d_code.extend_from_slice(&rh_jmp_lp());

    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_code_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        asil_d_code_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    let mut data_sec = SectionSpec::progbits(".autosar_data_asil_d", &[0u8; 64]);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = asil_d_data_addr;
    b.add_section(data_sec);

    let bss_sec = SectionSpec::nobits(
        ".autosar_bss_asil_d",
        SHF_ALLOC | SHF_WRITE,
        asil_d_bss_addr,
        64,
    );
    b.add_section(bss_sec);

    let mut const_sec = SectionSpec::progbits(".autosar_const_asil_d", &[0x11u8; 32]);
    const_sec.sh_flags = SHF_ALLOC;
    const_sec.sh_addr = asil_d_const_addr;
    b.add_section(const_sec);

    b.add_func_symbol("qm_entry", qm_code_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol("asil_d_fn", asil_d_code_addr, 10, asil_d_sec);
    b.add_func_symbol("asil_d_tail", asil_d_code_addr + 0x10, 2, asil_d_sec);
    b.add_func_symbol("asil_d_cb", asil_d_code_addr + 0x20, 2, asil_d_sec);
    b.add_symbol(SymbolSpec::typed(
        "asil_d_state",
        asil_d_data_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        6,
    ));
    b.add_symbol(SymbolSpec::typed(
        "asil_d_flag",
        asil_d_bss_addr + 0x20,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        7,
    ));
    b.add_symbol(SymbolSpec::typed(
        "asil_d_cfg",
        asil_d_const_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        8,
    ));
    b.add_abs_symbol("__gp", asil_d_bss_addr);

    let elf = b.build();
    let policy = parse_policy_json(
        r#"{
            "indirect_calls": {
                "qm_entry@0x4": ["asil_d_cb"]
            }
        }"#,
    )
    .expect("valid policy");

    let report = analyze_elf_ffi(&elf, &policy).expect("analysis succeeds");
    assert_eq!(report.arch, "rh850");
    assert!(!report.policy_passed());
    assert_eq!(report.checked_reads, 1);
    assert_eq!(report.checked_writes, 2);
    assert_eq!(report.violations.len(), 5);
    assert!(
        !report
            .violations
            .iter()
            .any(|v| v.source_symbol == "asil_d_fn")
    );
}

#[test]
fn gateway_allows_qm_to_declared_gateway_while_rejecting_other_asil_d_calls() {
    let qm_addr = 0x8000_1000u32;
    let asil_d_addr = 0x8000_2000u32;

    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_call32(qm_addr, asil_d_addr)); // rte_gateway (allowed)
    qm_code.extend_from_slice(&tc_call32(qm_addr + 4, asil_d_addr + 0x10)); // asil_d_internal (denied)
    qm_code.extend_from_slice(&tc_ret16());

    let mut asil_d_code = Vec::new();
    asil_d_code.extend_from_slice(&tc_ret16());
    while asil_d_code.len() < 0x10 {
        asil_d_code.push(0);
    }
    asil_d_code.extend_from_slice(&tc_ret16());

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        asil_d_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    b.add_func_symbol("qm_app", qm_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol("rte_gateway", asil_d_addr, 2, asil_d_sec);
    b.add_func_symbol("asil_d_internal", asil_d_addr + 0x10, 2, asil_d_sec);

    let elf = b.build();
    let policy = parse_policy_json(
        r#"{
            "gateways": [
                {"symbol": "rte_gateway", "allowed_callers": ["QM"]}
            ]
        }"#,
    )
    .expect("valid policy");

    let report = analyze_elf_ffi(&elf, &policy).expect("analysis succeeds");
    assert_eq!(report.gateway_calls_allowed, 1);
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].target_symbol, "asil_d_internal");
    assert_eq!(report.violations[0].source_partition, "QM");
    assert_eq!(report.violations[0].target_partition, "ASIL_D");
}

#[test]
fn disallowed_read_via_policy_access_matrix_is_detected() {
    let qm_addr = 0x8000_1000u32;
    let asil_d_const_addr = 0x8000_4000u32;

    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_movh_a(4, 0x8000));
    qm_code.extend_from_slice(&tc_ld_w_bol(2, 4, 0x4000));
    qm_code.extend_from_slice(&tc_ret16());

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let mut const_sec = SectionSpec::progbits(".autosar_const_asil_d", &[0x55u8; 16]);
    const_sec.sh_flags = SHF_ALLOC;
    const_sec.sh_addr = asil_d_const_addr;
    b.add_section(const_sec);

    b.add_func_symbol("qm_reader", qm_addr, qm_code.len() as u32, qm_sec);
    b.add_symbol(SymbolSpec::typed(
        "secret_key",
        asil_d_const_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        5,
    ));

    let elf = b.build();
    let policy = parse_policy_json(
        r#"{
            "access_matrix": [
                {"from": "QM", "to": "ASIL_D", "read": false}
            ]
        }"#,
    )
    .expect("valid policy");

    let report = analyze_elf_ffi(&elf, &policy).expect("analysis succeeds");
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].access_kind, AccessKind::Read);
    assert_eq!(report.violations[0].target_symbol, "secret_key");
}

#[test]
fn et_rel_object_inspects_sht_rela_for_calls_and_data_writes() {
    // Relocatable TriCore object (ET_REL) where code addresses are 0 and targets come from SHT_RELA.
    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_call32(0, 0)); // +0x00: relocated to asil_d_fn
    qm_code.extend_from_slice(&tc_movh_a(4, 0)); // +0x04: relocated to asil_d_var
    qm_code.extend_from_slice(&tc_st_w_bol(0, 4, 0)); // +0x08: stores via a4 (Reloc -> asil_d_var)
    qm_code.extend_from_slice(&tc_ret16());

    let asil_d_code = tc_ret16().to_vec();

    let mut b = Elf32Builder::new(ET_REL, EM_TRICORE);
    let qm_sec = b.add_text_section(".autosar_code_qm", 0, SHF_ALLOC | SHF_EXECINSTR, &qm_code);
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        0,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    let mut data_sec = SectionSpec::progbits(".autosar_data_asil_d", &[0u8; 16]);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    b.add_section(data_sec);

    // Symtab entries: index 0 is null, 1=qm_rel_fn, 2=asil_d_fn, 3=asil_d_var
    b.add_func_symbol("qm_rel_fn", 0, qm_code.len() as u32, qm_sec);
    b.add_func_symbol("asil_d_fn", 0, asil_d_code.len() as u32, asil_d_sec);
    b.add_symbol(SymbolSpec::typed(
        "asil_d_var",
        0,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        6,
    ));

    let mut rela_bytes = Vec::new();
    rela_bytes.extend_from_slice(&encode_rela(0x00, 2, 1, 0)); // call32 -> asil_d_fn
    rela_bytes.extend_from_slice(&encode_rela(0x04, 3, 2, 0)); // movh.a -> asil_d_var
    let mut rela_sec = SectionSpec::progbits(".rela.autosar_code_qm", &rela_bytes);
    rela_sec.sh_type = SHT_RELA;
    rela_sec.sh_info = u32::from(qm_sec);
    rela_sec.sh_entsize = 12;
    b.add_section(rela_sec);

    let elf = b.build();
    let report = analyze_elf_ffi(&elf, &FfiPolicy::default()).expect("ET_REL analysis succeeds");
    assert_eq!(report.elf_type, "ET_REL");
    assert_eq!(report.violations.len(), 2);
    assert!(
        report
            .violations
            .iter()
            .any(|v| { v.target_symbol == "asil_d_fn" && v.access_kind == AccessKind::Execute })
    );
    assert!(
        report
            .violations
            .iter()
            .any(|v| { v.target_symbol == "asil_d_var" && v.access_kind == AccessKind::Write })
    );
}

#[test]
fn strict_mode_flags_unresolved_indirect_dynamic_store_and_unclassified_symbol() {
    let qm_addr = 0x8000_1000u32;
    let plain_addr = 0x8000_2000u32;

    // qm_dynamic:
    //   +0x00: calli a3           -> unresolved indirect call
    //   +0x04: st.w [a5]0, d0     -> a5 is Unknown -> unresolved dynamic store
    //   +0x08: ret
    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_calli(3));
    qm_code.extend_from_slice(&tc_st_w_bol(0, 5, 0));
    qm_code.extend_from_slice(&tc_ret16());

    let plain_code = tc_ret16().to_vec();

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let plain_sec = b.add_text_section(".text", plain_addr, SHF_ALLOC | SHF_EXECINSTR, &plain_code);
    b.add_func_symbol("qm_dynamic", qm_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol(
        "unclassified_fn",
        plain_addr,
        plain_code.len() as u32,
        plain_sec,
    );

    let elf = b.build();

    let relaxed = analyze_elf_ffi(&elf, &FfiPolicy::default()).expect("analysis succeeds");
    assert!(relaxed.policy_passed());
    assert!(!relaxed.strict_passed());
    assert!(relaxed.passed());

    let strict_policy = FfiPolicy {
        strict: true,
        ..FfiPolicy::default()
    };
    let strict = analyze_elf_ffi(&elf, &strict_policy).expect("analysis succeeds");
    assert!(!strict.passed());
    assert_eq!(strict.unresolved_indirects.len(), 1);
    assert_eq!(strict.unresolved_stores.len(), 1);
    assert!(strict.unclassified_symbols.contains("unclassified_fn"));
}

#[test]
fn reports_render_valid_deterministic_json_csv_and_sarif() {
    let qm_addr = 0x8000_1000u32;
    let asil_d_addr = 0x8000_2000u32;

    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_call32(qm_addr, asil_d_addr));
    qm_code.extend_from_slice(&tc_ret16());
    let asil_d_code = tc_ret16().to_vec();

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let qm_sec = b.add_text_section(
        ".autosar_code_qm",
        qm_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &qm_code,
    );
    let asil_d_sec = b.add_text_section(
        ".autosar_code_asil_d",
        asil_d_addr,
        SHF_ALLOC | SHF_EXECINSTR,
        &asil_d_code,
    );
    b.add_func_symbol("qm_caller", qm_addr, qm_code.len() as u32, qm_sec);
    b.add_func_symbol(
        "asil_d_callee",
        asil_d_addr,
        asil_d_code.len() as u32,
        asil_d_sec,
    );

    let elf = b.build();
    let report = analyze_elf_ffi(&elf, &FfiPolicy::default()).expect("analysis succeeds");

    let text = render_text(&report);
    assert!(text.contains("qm_caller"));
    assert!(text.contains("asil_d_callee"));
    assert!(text.contains("[FAIL]"));

    let json_s = render_json(&report);
    let parsed_json = parse_json(&json_s).expect("valid JSON report");
    assert_eq!(
        parsed_json.as_object().unwrap()["passed"].as_bool(),
        Some(false)
    );
    assert_eq!(
        parsed_json.as_object().unwrap()["violations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let csv_s = render_csv(&report);
    let lines: Vec<&str> = csv_s.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("record_type,source_symbol,"));
    assert!(
        lines[1].starts_with("violation,qm_caller,QM,asil_d_callee,ASIL_D,execute,direct_call,")
    );

    let sarif_s = render_sarif(&report, Some("firmware.elf"));
    let parsed_sarif = parse_json(&sarif_s).expect("valid SARIF 2.1.0 JSON");
    let root = parsed_sarif.as_object().unwrap();
    assert_eq!(root["version"].as_str(), Some("2.1.0"));
    let runs = root["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    let results = runs[0].as_object().unwrap()["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(
        results[0].as_object().unwrap()["ruleId"].as_str(),
        Some("RUSTAUTO-FFI-001")
    );

    // Determinism check: rendering twice produces byte-identical output.
    assert_eq!(json_s, render_json(&report));
    assert_eq!(csv_s, render_csv(&report));
    assert_eq!(sarif_s, render_sarif(&report, Some("firmware.elf")));
}

#[test]
fn boundary_symbols_classify_sections_without_autosar_section_names() {
    let qm_addr = 0x8000_1000u32;
    let asil_d_data_addr = 0x7000_1000u32;

    let mut qm_code = Vec::new();
    qm_code.extend_from_slice(&tc_movh_a(4, 0x7000));
    qm_code.extend_from_slice(&tc_lea(4, 4, 0x1000));
    qm_code.extend_from_slice(&tc_st_w_bol(0, 4, 0));
    qm_code.extend_from_slice(&tc_ret16());

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    let text_sec = b.add_text_section(".text", qm_addr, SHF_ALLOC | SHF_EXECINSTR, &qm_code);
    let mut ram_sec = SectionSpec::progbits(".ram", &[0u8; 32]);
    ram_sec.sh_type = SHT_PROGBITS;
    ram_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    ram_sec.sh_addr = asil_d_data_addr;
    b.add_section(ram_sec);

    b.add_func_symbol("qm_fn", qm_addr, qm_code.len() as u32, text_sec);
    b.add_abs_symbol("__AUTOSAR_CODE_QM_BEGIN", qm_addr);
    b.add_abs_symbol("__AUTOSAR_CODE_QM_END", qm_addr + 0x100);
    b.add_abs_symbol("__AUTOSAR_DATA_ASIL_D_BEGIN", asil_d_data_addr);
    b.add_abs_symbol("__AUTOSAR_DATA_ASIL_D_END", asil_d_data_addr + 0x20);
    b.add_symbol(SymbolSpec::typed(
        "critical_word",
        asil_d_data_addr,
        4,
        (STB_GLOBAL << 4) | STT_OBJECT,
        5,
    ));

    let elf = b.build();
    let report = analyze_elf_ffi(&elf, &FfiPolicy::default()).expect("analysis succeeds");
    assert_eq!(report.violations.len(), 1);
    assert_eq!(report.violations[0].source_partition, "QM");
    assert_eq!(report.violations[0].target_partition, "ASIL_D");
    assert_eq!(report.violations[0].target_symbol, "critical_word");
    assert_eq!(report.violations[0].access_kind, AccessKind::Write);
    let _ = SHT_NOBITS;
}
