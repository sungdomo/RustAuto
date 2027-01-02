use super::decode::*;
use super::graph::*;
use super::report::*;
use super::*;
use crate::common::{ElfBuilder, RawSection, encode_uleb128};
use rustauto_targets::json::escape_json_string;

#[test]
fn test_uleb128_decoding() {
    let data = [0x00, 0x7F, 0x80, 0x01, 0xE5, 0x8E, 0x26];
    let mut p = 0;
    assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 0);
    assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 127);
    assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 128);
    assert_eq!(decode_uleb128(&data, &mut p).unwrap(), 624_485);
}

#[test]
fn test_tricore_call_and_svlcx_decode() {
    // svlcx (0d 00 00 02), call +0x10 (6d 00 08 00), calli a3 (2d 03 00 00)
    let code = [
        0x0Du8, 0x00, 0x00, 0x02, 0x6D, 0x00, 0x08, 0x00, 0x2D, 0x03, 0x00, 0x00,
    ];
    let mut map = BTreeMap::new();
    map.insert(0x1014u32, "callee".to_string());
    let mut directs = BTreeSet::new();
    let mut ind_sites = Vec::new();
    let mut svlcx = false;
    decode_tricore_calls(
        &code,
        0x1000,
        0x100C,
        &map,
        &mut directs,
        &mut ind_sites,
        &mut svlcx,
    );
    assert!(svlcx);
    assert!(directs.contains(&CallEdge {
        target: "callee".to_string(),
        kind: CallEdgeKind::Call,
    }));
    assert_eq!(ind_sites.len(), 1);
    assert_eq!(ind_sites[0].offset, 8);
    assert_eq!(ind_sites[0].kind, CallEdgeKind::Call);
}

#[test]
fn test_rh850_jarl_and_jmp_decode() {
    // jarl +0x20, lp -> hw0=0xFF80, hw1=0x0020; jmp [r6] -> hw0=0x0066; jmp [lp] -> hw0=0x007F
    let mut code = Vec::new();
    code.extend_from_slice(&0xFF80u16.to_le_bytes());
    code.extend_from_slice(&0x0020u16.to_le_bytes());
    code.extend_from_slice(&0x0066u16.to_le_bytes());
    code.extend_from_slice(&0x007Fu16.to_le_bytes());
    let mut map = BTreeMap::new();
    map.insert(0x2020u32, "rh_callee".to_string());
    let mut directs = BTreeSet::new();
    let mut ind_sites = Vec::new();
    decode_rh850_calls(&code, 0x2000, 0x2008, &map, &mut directs, &mut ind_sites);
    assert!(directs.contains(&CallEdge {
        target: "rh_callee".to_string(),
        kind: CallEdgeKind::Call,
    }));
    assert_eq!(ind_sites.len(), 1);
    assert_eq!(ind_sites[0].offset, 4);
    assert_eq!(ind_sites[0].kind, CallEdgeKind::TailJump);
}

#[test]
fn test_scc_and_worst_chain_and_csa() {
    let mut funcs = BTreeMap::new();
    funcs.insert(
        "root".into(),
        FuncInfo {
            name: "root".into(),
            addr: 0,
            size: 4,
            frame_bytes: 32,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: true,
            direct_calls: BTreeSet::from([CallEdge {
                target: "mid".to_string(),
                kind: CallEdgeKind::Call,
            }]),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );
    funcs.insert(
        "mid".into(),
        FuncInfo {
            name: "mid".into(),
            addr: 4,
            size: 4,
            frame_bytes: 64,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: false,
            direct_calls: BTreeSet::from([CallEdge {
                target: "leaf".to_string(),
                kind: CallEdgeKind::Call,
            }]),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );
    funcs.insert(
        "leaf".into(),
        FuncInfo {
            name: "leaf".into(),
            addr: 8,
            size: 4,
            frame_bytes: 16,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: false,
            direct_calls: BTreeSet::new(),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );
    let graph = CallGraph::from_funcs(&funcs);
    let partition = graph.compute_scc_partition();
    assert!(partition.recursive_sccs.is_empty());
    let mut memo = vec![None; graph.len()];
    let res = graph
        .compute_worst_root("root", true, &partition, &mut memo)
        .unwrap();
    assert_eq!(res.stack_bytes, 112);
    assert_eq!(res.total_csa(), 3); // root upper+lower (svlcx) + mid upper
    assert_eq!(res.upper_csa, 2);
    assert_eq!(res.lower_csa, 1);
    assert_eq!(res.chain, vec!["root", "mid", "leaf"]);
    assert!(!res.has_cycle && !res.unresolved_indirect);

    funcs
        .get_mut("leaf")
        .unwrap()
        .direct_calls
        .insert(CallEdge {
            target: "mid".into(),
            kind: CallEdgeKind::Call,
        });
    let graph = CallGraph::from_funcs(&funcs);
    let sccs = graph.find_sccs();
    assert_eq!(sccs.len(), 1);
    assert_eq!(sccs[0], vec!["leaf", "mid"]);
}

fn encode_tricore_call32(pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0x00FF_FFFF;
    [
        0x6D,
        ((disp >> 16) & 0xFF) as u8,
        (disp & 0xFF) as u8,
        ((disp >> 8) & 0xFF) as u8,
    ]
}

#[test]
fn test_deep_diamond_dag_multi_section_with_stack_sizes() {
    const STAGES: usize = 64;
    const BASE_ADDR: u32 = 0x8000_0000;
    const FUNC_SIZE: u32 = 12;

    let total_funcs = STAGES * 3 + 1;
    let leaf_idx = STAGES * 3;
    let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

    let mut names = Vec::with_capacity(total_funcs);
    for s in 0..STAGES {
        names.push(if s == 0 {
            "rust_main".to_string()
        } else {
            format!("stage_{s:02}_entry")
        });
        names.push(format!("stage_{s:02}_heavy"));
        names.push(format!("stage_{s:02}_light"));
    }
    names.push("leaf".to_string());

    let mut eb = ElfBuilder::new(EM_TRICORE);

    for (idx, name) in names.iter().enumerate() {
        let pc = addr_of(idx);
        let mut code = Vec::with_capacity(FUNC_SIZE as usize);
        if idx == leaf_idx {
            code.extend_from_slice(&[0x20, 24]);
            code.extend_from_slice(&[0x00, 0x90]);
            code.resize(FUNC_SIZE as usize, 0x00);
        } else {
            code.extend_from_slice(&[0x20, 200]);
            let s = idx / 3;
            let role = idx % 3;
            match role {
                0 => {
                    let heavy = addr_of(3 * s + 1);
                    let light = addr_of(3 * s + 2);
                    code.extend_from_slice(&encode_tricore_call32(pc + 2, heavy));
                    code.extend_from_slice(&encode_tricore_call32(pc + 6, light));
                }
                1 | 2 => {
                    let next = addr_of(if s + 1 < STAGES {
                        3 * (s + 1)
                    } else {
                        leaf_idx
                    });
                    code.extend_from_slice(&encode_tricore_call32(pc + 2, next));
                    code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                }
                _ => unreachable!(),
            }
            code.extend_from_slice(&[0x00, 0x90]);
            let frame_sz = match role {
                0 => 8u64,
                1 => 40u64,
                2 => 16u64,
                _ => unreachable!(),
            };
            eb.add_stack_size(pc, frame_sz);
        }
        eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
    }

    eb.add_raw_section(RawSection {
        name: ".rela.text.rust_main".to_string(),
        sh_type: SHT_RELA,
        sh_flags: 0,
        sh_addr: 0,
        sh_link: 0,
        sh_info: 1,
        sh_entsize: 12,
        data: vec![0u8; 24],
    });

    let buf = eb.build();

    let cfg = AnalyzerConfig {
        entries: vec!["rust_main".to_string()],
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&buf, &cfg).unwrap();
    assert_eq!(report.functions.len(), total_funcs);
    assert!(report.recursive_sccs.is_empty());
    assert_eq!(
        report.functions["rust_main"].stack_size_source,
        StackSizeSource::Section
    );
    assert_eq!(report.functions["rust_main"].frame_bytes, 8);
    assert_eq!(
        report.functions["leaf"].stack_size_source,
        StackSizeSource::Disasm
    );
    assert_eq!(report.functions["leaf"].frame_bytes, 24);

    let mut expected_chain = Vec::with_capacity(STAGES * 2 + 1);
    for s in 0..STAGES {
        expected_chain.push(if s == 0 {
            "rust_main".to_string()
        } else {
            format!("stage_{s:02}_entry")
        });
        expected_chain.push(format!("stage_{s:02}_heavy"));
    }
    expected_chain.push("leaf".to_string());

    let entry = &report.entries[0];
    assert_eq!(entry.entry, "rust_main");
    assert_eq!(entry.worst_stack_bytes, (STAGES as u64) * (8 + 40) + 24);
    assert_eq!(entry.worst_csa_frames, (STAGES as u64) * 2);
    assert!(!entry.has_cycle);
    assert!(!entry.unresolved_indirect);
    assert_eq!(entry.critical_chain, expected_chain);
}

#[test]
fn test_reconstruct_chain_cycle_guard() {
    let mut funcs = BTreeMap::new();
    for name in ["a", "b"] {
        funcs.insert(
            name.to_string(),
            FuncInfo {
                name: name.to_string(),
                addr: 0,
                size: 4,
                frame_bytes: 16,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls: BTreeSet::new(),
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
    }
    let graph = CallGraph::from_funcs(&funcs);
    let memo = vec![
        Some(WorstMemo {
            stack_bytes: 32,
            upper_csa: 1,
            lower_csa: 0,
            best_callee: Some(1),
            has_cycle: true,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        }),
        Some(WorstMemo {
            stack_bytes: 32,
            upper_csa: 1,
            lower_csa: 0,
            best_callee: Some(0),
            has_cycle: true,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        }),
    ];
    assert_eq!(graph.reconstruct_chain(0, &memo), vec!["a", "b"]);
}

#[test]
fn test_tricore_disasm_frame_estimation() {
    // sub.a a10, 0x30 (48 B)
    assert_eq!(
        estimate_tricore_frame_bytes(&[0x20, 0x30, 0x00, 0x90]),
        Some(48)
    );

    // lea a10, [a10]-64 (BO: off10 = 0x3C0 -> hi4=0xF, lo6=0x00, op2=0x28)
    let lea_bo: u32 = (0x49 | (10 << 8) | (10 << 12)) | (0x28 << 22) | (0xF << 28);
    assert_eq!(
        estimate_tricore_frame_bytes(&lea_bo.to_le_bytes()),
        Some(64)
    );

    // lea a10, [a10]-512 (BOL: off16 = 0xFE00 -> lo6=0x00, mid4=0x8, hi6=0x3F)
    let off16 = (-512i16) as u16 as u32;
    let lea_bol: u32 = 0xD9
        | (10 << 8)
        | (10 << 12)
        | ((off16 & 0x3F) << 16)
        | (((off16 >> 10) & 0x3F) << 22)
        | (((off16 >> 6) & 0xF) << 28);
    assert_eq!(
        estimate_tricore_frame_bytes(&lea_bol.to_le_bytes()),
        Some(512)
    );

    // Stops at ret (0x9000) before a later sub.a a10, 80.
    assert_eq!(
        estimate_tricore_frame_bytes(&[0x00, 0x90, 0x20, 0x50]),
        None
    );
}

#[test]
fn test_rh850_disasm_frame_estimation() {
    // prepare {r30, r31}, 3 -> list12=0x003 (2 regs=8 B), imm5=3 (12 B) => 20 B
    let list12 = 0x003u32;
    let imm5 = 3u32;
    let prep =
        (list12 & 1) | (imm5 << 1) | (0b0000011110 << 6) | (0b00001 << 16) | ((list12 >> 1) << 21);
    let hw0 = (prep & 0xFFFF) as u16;
    let hw1 = (prep >> 16) as u16;
    let mut code = Vec::new();
    code.extend_from_slice(&hw0.to_le_bytes());
    code.extend_from_slice(&hw1.to_le_bytes());
    // Followed by addi -64, r3, r3
    let addi_hw0: u16 = (3 << 11) | (0b110000 << 5) | 3;
    let addi_hw1: u16 = (-64i16) as u16;
    code.extend_from_slice(&addi_hw0.to_le_bytes());
    code.extend_from_slice(&addi_hw1.to_le_bytes());
    assert_eq!(estimate_rh850_frame_bytes(&code), Some(84));

    // 16-bit add -12, r3
    let add16: u16 = (3 << 11) | (0b010010 << 5) | ((-12i32 & 0x1F) as u16);
    assert_eq!(estimate_rh850_frame_bytes(&add16.to_le_bytes()), Some(12));

    // Stops at jmp [lp] before addi -32, r3, r3.
    let mut stopped = Vec::new();
    stopped.extend_from_slice(&0x007Fu16.to_le_bytes());
    stopped.extend_from_slice(&addi_hw0.to_le_bytes());
    stopped.extend_from_slice(&((-32i16) as u16).to_le_bytes());
    assert_eq!(estimate_rh850_frame_bytes(&stopped), None);

    // PUSHSP + ADDI32_ri ISR trampoline prologue (e.g. rh850_ei_fxu_isr! with FPU):
    // pushsp r1-r2 (8 B) + pushsp r6-r19 (56 B) + pushsp r30-r31 (8 B)
    // + pushsp r1-r1 (4 B, FPSR) + addi -520, r3, r3 (520 B, FXU) => 596 B.
    let encode_pushsp = |rh: u16, rt: u16| -> [u8; 4] {
        let p_hw0: u16 = 0x47E0 | (rh & 0x1F);
        let p_hw1: u16 = ((rt & 0x1F) << 11) | 0x0160;
        let mut out = [0u8; 4];
        out[0..2].copy_from_slice(&p_hw0.to_le_bytes());
        out[2..4].copy_from_slice(&p_hw1.to_le_bytes());
        out
    };
    let mut isr_code = Vec::new();
    isr_code.extend_from_slice(&encode_pushsp(1, 2));
    isr_code.extend_from_slice(&encode_pushsp(6, 19));
    isr_code.extend_from_slice(&encode_pushsp(30, 31));
    isr_code.extend_from_slice(&encode_pushsp(1, 1));
    isr_code.extend_from_slice(&addi_hw0.to_le_bytes());
    isr_code.extend_from_slice(&((-520i16) as u16).to_le_bytes());
    assert_eq!(estimate_rh850_frame_bytes(&isr_code), Some(596));
}

#[test]
fn test_config_json_and_isr_preemption_nesting() {
    let cfg = parse_config_json(
        r#"{
                "entries": ["rust_main"],
                "isrs": [
                    {"symbol": "isr_lo_a", "priority": 2},
                    {"symbol": "isr_lo_b", "priority": 2},
                    {"symbol": "isr_hi", "priority": 10}
                ],
                "indirect_calls": {"dispatch": ["cb_a"]},
                "stack_overrides": {"isr_hi": 96},
                "max_stack": 512,
                "max_csa": 8,
                "strict": true
            }"#,
    )
    .unwrap();
    assert_eq!(cfg.entries, vec!["rust_main"]);
    assert_eq!(cfg.isrs.len(), 3);
    assert_eq!(cfg.stack_overrides.get("isr_hi"), Some(&96));
    assert_eq!(cfg.max_stack, Some(512));
    assert_eq!(cfg.max_csa, Some(8));
    assert!(cfg.strict);

    // Verify distinct priorities sum and equal priorities take max via synthetic ELF32.
    let elf = build_synthetic_tricore_elf();
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert_eq!(
        report.functions["isr_hi"].stack_size_source,
        StackSizeSource::Override
    );
    assert_eq!(report.functions["isr_hi"].frame_bytes, 96);
    assert_eq!(
        report.functions["isr_lo_a"].stack_size_source,
        StackSizeSource::Disasm
    );
    assert_eq!(
        report.functions["isr_lo_b"].stack_size_source,
        StackSizeSource::Disasm
    );
    assert_eq!(report.isr_preemption_levels.len(), 2);
    // prio 2: max(isr_lo_a=32, isr_lo_b=64) = 64 B, 1 CSA
    // prio 10: isr_hi=96 B (override), 1 CSA
    // entry rust_main=16 B, 0 CSA
    assert_eq!(report.system_worst_stack_bytes, 16 + 64 + 96);
    assert_eq!(report.system_worst_csa_frames, 1 + 1);
}

#[test]
fn test_out_of_bounds_symbol_shndx_returns_err() {
    for e_type in [2u16 /* ET_EXEC */, ET_REL] {
        let mut elf = build_synthetic_tricore_elf();
        elf[16..18].copy_from_slice(&e_type.to_le_bytes());

        // Locate .symtab via section header #2 (offset 52 + ...).
        let shoff = u32::from_le_bytes(elf[32..36].try_into().unwrap()) as usize;
        let sym_sh = shoff + 2 * 40;
        let sym_off =
            u32::from_le_bytes(elf[sym_sh + 16..sym_sh + 20].try_into().unwrap()) as usize;
        // Entry 1 ("rust_main") is at sym_off + 16; st_shndx is at +14..+16.
        elf[sym_off + 16 + 14..sym_off + 16 + 16].copy_from_slice(&0x1234u16.to_le_bytes());

        let err = analyze_elf_with_config(&elf, &AnalyzerConfig::default())
            .expect_err("out-of-bounds st_shndx must return Err instead of panicking");
        assert!(
            err.contains("rust_main") && err.contains("out-of-bounds section index 4660"),
            "unexpected error message: {err}"
        );
    }
}

#[test]
fn test_special_symbol_shndx_preserved() {
    let mut elf = build_synthetic_tricore_elf();
    let shoff = u32::from_le_bytes(elf[32..36].try_into().unwrap()) as usize;
    let sym_sh = shoff + 2 * 40;
    let sym_off = u32::from_le_bytes(elf[sym_sh + 16..sym_sh + 20].try_into().unwrap()) as usize;
    // Entry 1 ("rust_main") -> SHN_UNDEF (0), Entry 2 ("isr_lo_a") -> SHN_ABS (0xFFF1).
    elf[sym_off + 16 + 14..sym_off + 16 + 16].copy_from_slice(&0u16.to_le_bytes());
    elf[sym_off + 32 + 14..sym_off + 32 + 16].copy_from_slice(&0xFFF1u16.to_le_bytes());

    let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert!(!report.functions.contains_key("rust_main"));
    assert!(!report.functions.contains_key("isr_lo_a"));
    assert!(report.functions.contains_key("isr_lo_b"));
}

#[test]
fn test_parse_config_json_rejects_50000_deep_json_without_stack_overflow() {
    let deep_arr = format!("{}{}", "[".repeat(50_000), "]".repeat(50_000));
    let err = parse_config_json(&deep_arr).unwrap_err();
    assert!(
        err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte 128"),
        "unexpected error: {err}"
    );

    let deep_obj = format!("{}{}{}", "{\"a\":".repeat(50_000), "1", "}".repeat(50_000));
    let err = parse_config_json(&deep_obj).unwrap_err();
    assert!(
        err.contains(&MAX_JSON_DEPTH.to_string()) && err.contains("byte"),
        "unexpected error: {err}"
    );
}

#[test]
fn test_config_json_utf8_null_limits_and_negative_rejection() {
    let cfg = parse_config_json(
        r#"{
                "entries": ["réseau_main", "タスク"],
                "indirect_calls": {"呼び出し": ["calleé_🚗"]},
                "stack_overrides": {"réseau_main": 128},
                "max_stack": null,
                "max_csa": null
            }"#,
    )
    .unwrap();
    assert_eq!(cfg.entries, vec!["réseau_main", "タスク"]);
    assert_eq!(
        cfg.indirect_calls
            .get("呼び出し")
            .map(|s| s.iter().cloned().collect::<Vec<_>>()),
        Some(vec!["calleé_🚗".to_string()])
    );
    assert_eq!(cfg.stack_overrides.get("réseau_main"), Some(&128));
    assert_eq!(cfg.max_stack, None);
    assert_eq!(cfg.max_csa, None);

    // Negative integers must be rejected for all unsigned fields.
    assert!(parse_config_json(r#"{"isrs": [{"symbol": "isr_a", "priority": -1}]}"#).is_err());
    assert!(parse_config_json(r#"{"stack_overrides": {"fn_a": -16}}"#).is_err());
    assert!(parse_config_json(r#"{"max_stack": -64}"#).is_err());
    assert!(parse_config_json(r#"{"max_csa": -2}"#).is_err());
}

#[test]
fn test_parse_config_json_unknown_key_and_type_mismatch_errors() {
    let err = parse_config_json(r#"{"bogus_key": 1}"#).unwrap_err();
    assert!(err.contains("unknown config key 'bogus_key'"), "err={err}");
    for key in [
        "entries",
        "isrs",
        "indirect_calls",
        "stack_overrides",
        "max_stack",
        "max_csa",
        "strict",
    ] {
        assert!(err.contains(key), "expected '{key}' in err={err}");
    }

    let cases = [
        (
            r#"{"entries": "rust_main"}"#,
            "entries",
            "array",
            "got string",
        ),
        (r#"{"isrs": {}}"#, "isrs", "array", "got object"),
        (
            r#"{"indirect_calls": []}"#,
            "indirect_calls",
            "object",
            "got array",
        ),
        (
            r#"{"stack_overrides": 128}"#,
            "stack_overrides",
            "object",
            "got number",
        ),
        (
            r#"{"max_stack": "2048"}"#,
            "max_stack",
            "integer",
            "got string",
        ),
        (r#"{"max_csa": true}"#, "max_csa", "integer", "got boolean"),
        (r#"{"strict": "yes"}"#, "strict", "boolean", "got string"),
    ];
    for (input, key, expected_type, actual_type) in cases {
        let err = parse_config_json(input).unwrap_err();
        assert!(!err.contains("unknown config key"), "err={err}");
        assert!(err.contains(key), "err={err}");
        assert!(err.contains(expected_type), "err={err}");
        assert!(err.contains(actual_type), "err={err}");
    }
}

fn build_synthetic_tricore_elf() -> Vec<u8> {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    // Give rust_main=sub.a 16, isr_lo_a=sub.a 32, isr_lo_b=sub.a 64, remaining=ret
    eb.add_func("rust_main", &[0x20, 16]);
    eb.add_func("isr_lo_a", &[0x20, 32]);
    eb.add_func("isr_lo_b", &[0x20, 64]);
    eb.add_func("isr_hi", &[0x00, 0x90]);
    eb.add_func("ext_asm", &[0x00, 0x90]);
    eb.add_func("dispatch", &[0x00, 0x90]);
    eb.add_func("cb_a", &[0x00, 0x90]);
    eb.build()
}

fn encode_tc_rel24(op: u8, pc: u32, target: u32) -> [u8; 4] {
    let disp = ((target as i64 - pc as i64) >> 1) as u32 & 0xFF_FFFF;
    let b1 = ((disp >> 16) & 0xFF) as u8;
    let b2 = (disp & 0xFF) as u8;
    let b3 = ((disp >> 8) & 0xFF) as u8;
    [op, b1, b2, b3]
}

fn encode_tc_calla(target: u32) -> [u8; 4] {
    let seg = (target >> 28) & 0xF;
    let off = (target >> 1) & 0xF_FFFF;
    let d24 = (seg << 20) | off;
    let b1 = ((d24 >> 16) & 0xFF) as u8;
    let b2 = (d24 & 0xFF) as u8;
    let b3 = ((d24 >> 8) & 0xFF) as u8;
    [0xED, b1, b2, b3]
}

#[test]
fn test_tricore_typed_csa_edges_call_calla_fcall_svlcx_tail_jumps() {
    // Build functions:
    //   leaf (0x1000): sub.a a10, 16; ret (4 bytes)
    //   f_call32 (0x1004): sub.a a10, 16; call leaf; ret (8 bytes) -> 1 upper, 0 lower
    //   f_calla32 (0x100C): sub.a a10, 16; calla leaf; ret (8 bytes) -> 1 upper, 0 lower
    //   f_fcall32 (0x1014): sub.a a10, 16; fcall leaf; ret (8 bytes) -> 0 upper, 1 lower
    //   f_svlcx (0x101C): svlcx; sub.a a10, 16; ret (8 bytes) -> 0 upper, 1 lower
    //   f_j32_tail (0x1024): sub.a a10, 16; j32 leaf (6 bytes) -> 0 upper, 0 lower
    //   f_j16_tail (0x102A): sub.a a10, 16; j16 leaf (4 bytes) -> 0 upper, 0 lower
    let mut eb = ElfBuilder::new(EM_TRICORE);
    let leaf_addr = eb.add_func("leaf", &[0x20, 16, 0x00, 0x90]);

    let mut c_call32 = vec![0x20, 16];
    c_call32.extend_from_slice(&encode_tc_rel24(0x6D, 0x1006, leaf_addr));
    c_call32.extend_from_slice(&[0x00, 0x90]);
    eb.add_func("f_call32", &c_call32);

    let mut c_calla32 = vec![0x20, 16];
    c_calla32.extend_from_slice(&encode_tc_calla(leaf_addr));
    c_calla32.extend_from_slice(&[0x00, 0x90]);
    eb.add_func("f_calla32", &c_calla32);

    let mut c_fcall32 = vec![0x20, 16];
    c_fcall32.extend_from_slice(&encode_tc_rel24(0x61, 0x1016, leaf_addr));
    c_fcall32.extend_from_slice(&[0x00, 0x90]);
    eb.add_func("f_fcall32", &c_fcall32);

    let c_svlcx = [0x0D, 0x00, 0x00, 0x02, 0x20, 16, 0x00, 0x90];
    eb.add_func("f_svlcx", &c_svlcx);

    let mut c_j32 = vec![0x20, 16];
    c_j32.extend_from_slice(&encode_tc_rel24(0x1D, 0x1026, leaf_addr));
    eb.add_func("f_j32_tail", &c_j32);

    // J16 at pc=0x102C to target=0x1000 -> disp = -44 -> disp8 = -22 = 0xEA
    let disp8 = (((leaf_addr as i64 - 0x102Ci64) >> 1) as i8) as u8;
    let c_j16 = [0x20, 16, 0x3C, disp8];
    eb.add_func("f_j16_tail", &c_j16);

    let cfg = AnalyzerConfig {
        entries: vec![
            "f_call32".into(),
            "f_calla32".into(),
            "f_fcall32".into(),
            "f_svlcx".into(),
            "f_j32_tail".into(),
            "f_j16_tail".into(),
        ],
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&eb.build(), &cfg).unwrap();

    let by_entry: BTreeMap<_, _> = report
        .entries
        .iter()
        .map(|e| (e.entry.as_str(), e))
        .collect();

    // CALL32: 1 upper, 0 lower
    assert_eq!(by_entry["f_call32"].worst_upper_csa_frames, 1);
    assert_eq!(by_entry["f_call32"].worst_lower_csa_frames, 0);
    assert_eq!(by_entry["f_call32"].worst_csa_frames, 1);

    // CALLA32: 1 upper, 0 lower
    assert_eq!(by_entry["f_calla32"].worst_upper_csa_frames, 1);
    assert_eq!(by_entry["f_calla32"].worst_lower_csa_frames, 0);
    assert_eq!(by_entry["f_calla32"].worst_csa_frames, 1);

    // FCALL32: 0 upper, 1 lower
    assert_eq!(by_entry["f_fcall32"].worst_upper_csa_frames, 0);
    assert_eq!(by_entry["f_fcall32"].worst_lower_csa_frames, 1);
    assert_eq!(by_entry["f_fcall32"].worst_csa_frames, 1);

    // SVLCX: 0 upper, 1 lower
    assert_eq!(by_entry["f_svlcx"].worst_upper_csa_frames, 0);
    assert_eq!(by_entry["f_svlcx"].worst_lower_csa_frames, 1);
    assert_eq!(by_entry["f_svlcx"].worst_csa_frames, 1);

    // J32 tail jump: 0 upper, 0 lower (still sums stack bytes!)
    assert_eq!(by_entry["f_j32_tail"].worst_upper_csa_frames, 0);
    assert_eq!(by_entry["f_j32_tail"].worst_lower_csa_frames, 0);
    assert_eq!(by_entry["f_j32_tail"].worst_csa_frames, 0);
    assert_eq!(by_entry["f_j32_tail"].worst_stack_bytes, 32);

    // J16 tail jump: 0 upper, 0 lower
    assert_eq!(by_entry["f_j16_tail"].worst_upper_csa_frames, 0);
    assert_eq!(by_entry["f_j16_tail"].worst_lower_csa_frames, 0);
    assert_eq!(by_entry["f_j16_tail"].worst_csa_frames, 0);
    assert_eq!(by_entry["f_j16_tail"].worst_stack_bytes, 32);
}

#[test]
fn test_tricore_and_rh850_dynamic_stack_detection_and_override() {
    // TriCore dynamic encodings
    let tc_mov_a10_d4: u16 = 0x0060 | (10 << 8) | (4 << 12);
    let tc_mov_aa_fp: u16 = 0x0040 | (14 << 8) | (10 << 12);
    let tc_sub_a32_sp: u32 = 0x01 | (10 << 8) | (4 << 12) | (0x02 << 20) | (10 << 28);
    assert!(detect_tricore_dynamic_stack(&tc_mov_a10_d4.to_le_bytes()));
    assert!(detect_tricore_dynamic_stack(&tc_mov_aa_fp.to_le_bytes()));
    assert!(detect_tricore_dynamic_stack(&tc_sub_a32_sp.to_le_bytes()));
    assert!(!detect_tricore_dynamic_stack(&[0x20, 32, 0x00, 0x90]));

    // RH850 dynamic encodings
    let rh_sub_r6_r3: u16 = (3 << 11) | (0b001101 << 5) | 6;
    let rh_mov_r3_r29: u16 = (29 << 11) | 3;
    let rh_mov_r6_r3: u16 = (3 << 11) | 6;
    assert!(detect_rh850_dynamic_stack(&rh_sub_r6_r3.to_le_bytes()));
    assert!(detect_rh850_dynamic_stack(&rh_mov_r3_r29.to_le_bytes()));
    assert!(detect_rh850_dynamic_stack(&rh_mov_r6_r3.to_le_bytes()));
    let rh_static_addi: [u8; 4] = [
        ((3u16 << 11) | (0b110000 << 5) | 3).to_le_bytes()[0],
        ((3u16 << 11) | (0b110000 << 5) | 3).to_le_bytes()[1],
        ((-32i16) as u16).to_le_bytes()[0],
        ((-32i16) as u16).to_le_bytes()[1],
    ];
    assert!(!detect_rh850_dynamic_stack(&rh_static_addi));

    // End-to-end TriCore ELF: dynamic function with .stack_sizes still classified Dynamic
    let mut eb = ElfBuilder::new(EM_TRICORE);
    let mut vla_code = Vec::new();
    vla_code.extend_from_slice(&tc_mov_aa_fp.to_le_bytes());
    vla_code.extend_from_slice(&[0x20, 16]);
    vla_code.extend_from_slice(&tc_mov_a10_d4.to_le_bytes());
    vla_code.extend_from_slice(&[0x00, 0x90]);
    let vla_addr = eb.add_func("vla_fn", &vla_code);
    eb.add_stack_size(vla_addr, 16);
    let elf = eb.build();

    let cfg = AnalyzerConfig {
        entries: vec!["vla_fn".into()],
        strict: true,
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert_eq!(
        report.functions["vla_fn"].stack_size_source,
        StackSizeSource::Dynamic
    );
    assert_eq!(report.dynamic_stack_functions, vec!["vla_fn"]);
    assert!(report.entries[0].has_dynamic_stack);
    assert!(!report.strict_passed());

    // Override clears dynamic finding
    let mut cfg_override = cfg;
    cfg_override.stack_overrides.insert("vla_fn".into(), 256);
    let report_ok = analyze_elf_with_config(&elf, &cfg_override).unwrap();
    assert_eq!(
        report_ok.functions["vla_fn"].stack_size_source,
        StackSizeSource::Override
    );
    assert_eq!(report_ok.entries[0].worst_stack_bytes, 256);
    assert!(report_ok.dynamic_stack_functions.is_empty());
    assert!(report_ok.strict_passed());
}

#[test]
fn test_strict_unknown_reachable_vs_unreachable_and_override() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    let unk_addr = eb.add_func("vendor_asm", &[0x00, 0x90]); // Unknown
    let mut main_code = vec![0x20, 16];
    main_code.extend_from_slice(&encode_tc_rel24(0x6D, 0x1004, unk_addr));
    main_code.extend_from_slice(&[0x00, 0x90]);
    eb.add_func("rust_main", &main_code);
    eb.add_func("dead_asm", &[0x00, 0x90]); // Unreachable Unknown
    let elf = eb.build();

    let cfg = AnalyzerConfig {
        entries: vec!["rust_main".into()],
        strict: true,
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert_eq!(report.unknown_frame_functions, vec!["vendor_asm"]);
    assert!(report.entries[0].has_unknown_frame);
    assert!(!report.strict_passed());

    let mut cfg_ok = cfg;
    cfg_ok.stack_overrides.insert("vendor_asm".into(), 48);
    let report_ok = analyze_elf_with_config(&elf, &cfg_ok).unwrap();
    assert!(report_ok.unknown_frame_functions.is_empty());
    assert_eq!(report_ok.entries[0].worst_stack_bytes, 64);
    assert!(report_ok.strict_passed());
}

#[test]
fn test_elf_budgets_from_sections_symbols_and_cli_overrides() {
    // 1. TriCore ELF with .stack (16384 B) and .csa (8192 B = 128 frames)
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
    eb.stack_sec_size = Some(16384);
    eb.csa_sec_size = Some(8192);
    let elf = eb.build();

    let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(report.elf_stack_budget_bytes, Some(16384));
    assert_eq!(report.elf_csa_budget_frames, Some(128));
    assert_eq!(report.effective_max_stack_bytes, Some(16384));
    assert_eq!(report.effective_max_csa_frames, Some(128));
    assert!(report.budget_passed());

    // CLI override takes precedence
    let cfg_override = AnalyzerConfig {
        max_stack: Some(32),
        max_csa: Some(4),
        ..AnalyzerConfig::default()
    };
    let report_ov = analyze_elf_with_config(&elf, &cfg_override).unwrap();
    assert_eq!(report_ov.effective_max_stack_bytes, Some(32));
    assert_eq!(report_ov.effective_max_csa_frames, Some(4));
    assert!(!report_ov.budget_passed());

    // 2. Fallback to __STACK_BEGIN/__STACK_END and __CSA_BEGIN/__CSA_END symbols
    let mut eb_sym = ElfBuilder::new(EM_TRICORE);
    eb_sym.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
    eb_sym.add_abs_sym("__STACK_END", 0x7000_2000);
    eb_sym.add_abs_sym("__STACK_BEGIN", 0x7000_6000); // 16K descending stack
    eb_sym.add_abs_sym("__CSA_BEGIN", 0x7000_0000);
    eb_sym.add_abs_sym("__CSA_END", 0x7000_1000); // 4K = 64 CSA frames
    let report_sym = analyze_elf_with_config(&eb_sym.build(), &AnalyzerConfig::default()).unwrap();
    assert_eq!(report_sym.elf_stack_budget_bytes, Some(16384));
    assert_eq!(report_sym.elf_csa_budget_frames, Some(64));

    // 3. RH850 ELF with .stack only (no CSA)
    let mut eb_rh = ElfBuilder::new(EM_V800);
    let add16: u16 = (3 << 11) | (0b010010 << 5) | ((-12i32 & 0x1F) as u16);
    let mut rh_code = Vec::new();
    rh_code.extend_from_slice(&add16.to_le_bytes());
    rh_code.extend_from_slice(&0x007Fu16.to_le_bytes());
    eb_rh.add_func("rust_main", &rh_code);
    eb_rh.stack_sec_size = Some(16384);
    let report_rh = analyze_elf_with_config(&eb_rh.build(), &AnalyzerConfig::default()).unwrap();
    assert_eq!(report_rh.elf_stack_budget_bytes, Some(16384));
    assert_eq!(report_rh.elf_csa_budget_frames, None);
}

#[test]
fn test_call_site_indirect_bindings_precision() {
    // dispatch:
    //   0x00: sub.a a10, 16 (2 B)
    //   0x02: calli a3      (4 B, Call -> 1 upper CSA)
    //   0x06: ji a4         (2 B, TailJump -> 0 CSA)
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.add_func("dispatch", &[0x20, 16, 0x2D, 0x03, 0x00, 0x00, 0xDC, 0x04]);
    eb.add_func("cb_call", &[0x20, 32, 0x00, 0x90]);
    eb.add_func("cb_tail", &[0x20, 80, 0x00, 0x90]);
    let elf = eb.build();

    // Partial site binding leaves offset 0x6 unresolved
    let mut cfg_partial = AnalyzerConfig {
        entries: vec!["dispatch".into()],
        strict: true,
        ..AnalyzerConfig::default()
    };
    cfg_partial
        .indirect_calls
        .insert("dispatch@0x2".into(), BTreeSet::from(["cb_call".into()]));
    let rep_partial = analyze_elf_with_config(&elf, &cfg_partial).unwrap();
    assert_eq!(rep_partial.unresolved_indirect_callers, vec!["dispatch"]);
    assert!(!rep_partial.strict_passed());

    // Full site binding resolves both sites with distinct CSA costs
    let mut cfg_full = cfg_partial;
    cfg_full
        .indirect_calls
        .insert("dispatch@6".into(), BTreeSet::from(["cb_tail".into()]));
    let rep_full = analyze_elf_with_config(&elf, &cfg_full).unwrap();
    assert!(rep_full.unresolved_indirect_callers.is_empty());
    assert!(rep_full.strict_passed());
    // Worst stack path goes through cb_tail (16 + 80 = 96 B), worst CSA is 1 upper via calli at 0x2
    assert_eq!(rep_full.entries[0].worst_stack_bytes, 96);
    assert_eq!(rep_full.entries[0].worst_upper_csa_frames, 1);
    assert_eq!(rep_full.entries[0].worst_lower_csa_frames, 0);
}

#[test]
fn test_csv_and_sarif_deterministic_audit_outputs() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
    eb.add_func("isr_hi", &[0x20, 48, 0x00, 0x90]);
    eb.stack_sec_size = Some(96); // system total = 64 + 48 = 112 > 96
    eb.csa_sec_size = Some(128); // 2 frames
    let elf = eb.build();

    let cfg = AnalyzerConfig {
        entries: vec!["rust_main".into()],
        isrs: vec![IsrSpec {
            symbol: "isr_hi".into(),
            priority: 5,
        }],
        strict: true,
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();

    let csv1 = render_csv(&report);
    let csv2 = render_csv(&report);
    assert_eq!(csv1, csv2);
    assert!(csv1.contains("entry,rust_main,"));
    assert!(csv1.contains("isr_level,isr_hi,5,"));
    assert!(csv1.contains("system,system_total,,,112,1,,,96,2,,false,false,false,false,fail,"));

    let sarif1 = render_sarif(&report, Some("build/app.elf"));
    let sarif2 = render_sarif(&report, Some("build/app.elf"));
    assert_eq!(sarif1, sarif2);
    // Validate SARIF is syntactically valid JSON using our zero-dep parser
    let val = parse_json(&sarif1).expect("SARIF must be valid JSON");
    assert!(matches!(val, JsonValue::Object(_)));
    assert!(sarif1.contains("\"version\": \"2.1.0\""));
    assert!(sarif1.contains("RUSTAUTO-STACK-005"));
    assert!(sarif1.contains("RUSTAUTO-STACK-007"));
    assert!(sarif1.contains("isr_hi"));
}

#[test]
fn test_csv_escape_and_render_csv_formula_neutralization() {
    // Normal identifiers and empty string remain unchanged
    assert_eq!(csv_escape(""), "");
    assert_eq!(csv_escape("rust_main"), "rust_main");
    assert_eq!(csv_escape("isr_hi"), "isr_hi");
    assert_eq!(csv_escape("system_total"), "system_total");
    assert_eq!(csv_escape("  normal_indented"), "  normal_indented");
    assert_eq!(csv_escape("a,b"), "\"a,b\"");
    assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");

    // Direct formula trigger prefixes
    assert_eq!(csv_escape("=1+1"), "'=1+1");
    assert_eq!(csv_escape("+1+1"), "'+1+1");
    assert_eq!(csv_escape("-1+1"), "'-1+1");
    assert_eq!(csv_escape("@SUM"), "'@SUM");
    assert_eq!(csv_escape("\t=1+1"), "'\t=1+1");
    assert_eq!(csv_escape("\tfoo"), "'\tfoo");
    assert_eq!(csv_escape("\r=1+1"), "\"'\r=1+1\"");
    assert_eq!(csv_escape("\rfoo"), "\"'\rfoo\"");

    // Leading whitespace before formula trigger
    assert_eq!(csv_escape("  =1+1"), "'  =1+1");
    assert_eq!(csv_escape(" +cmd"), "' +cmd");
    assert_eq!(csv_escape("\n=1+1"), "\"'\n=1+1\"");

    // Formula trigger combined with RFC 4180 delimiters
    assert_eq!(csv_escape("@SUM(1,1)"), "\"'@SUM(1,1)\"");
    assert_eq!(csv_escape("=a,\"b\""), "\"'=a,\"\"b\"\"\"");

    // End-to-end render_csv check across function, entry, isr, isr_level, and critical_chain
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.add_func("=1+1", &[0x20, 32, 0x00, 0x90]);
    eb.add_func("+1+1", &[0x20, 16, 0x00, 0x90]);
    eb.add_func("-1+1", &[0x20, 24, 0x00, 0x90]);
    eb.add_func("@SUM(1,1)", &[0x20, 40, 0x00, 0x90]);
    eb.add_func("\t=tab", &[0x20, 16, 0x00, 0x90]);
    eb.add_func("\r=cr", &[0x20, 16, 0x00, 0x90]);
    let elf = eb.build();

    let cfg = AnalyzerConfig {
        entries: vec!["=1+1".into(), "@SUM(1,1)".into()],
        isrs: vec![IsrSpec {
            symbol: "-1+1".into(),
            priority: 3,
        }],
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    let csv = render_csv(&report);

    assert!(csv.contains("function,'=1+1,,32,"));
    assert!(csv.contains("function,'+1+1,,16,"));
    assert!(csv.contains("function,'-1+1,,24,"));
    assert!(csv.contains("function,\"'@SUM(1,1)\",,40,"));
    assert!(csv.contains("function,'\t=tab,,16,"));
    assert!(csv.contains("function,\"'\r=cr\",,16,"));
    assert!(csv.contains("entry,'=1+1,,32,32,"));
    assert!(csv.contains(",pass,'=1+1\n"));
    assert!(csv.contains("entry,\"'@SUM(1,1)\",,40,40,"));
    assert!(csv.contains(",pass,\"'@SUM(1,1)\"\n"));
    assert!(csv.contains("isr,'-1+1,3,24,"));
    assert!(csv.contains(",pass,'-1+1\n"));
    assert!(csv.contains("isr_level,'-1+1,3,"));
}

#[test]
fn test_dot_escape_and_render_dot_special_symbols() {
    assert_eq!(dot_escape("normal_sym"), "normal_sym");
    assert_eq!(
        dot_escape("a\"b\\c\nd\re\tf\x01g\x7f"),
        "a\\\"b\\\\c\\nd\\re\\tf\\x01g\\x7f"
    );

    let inj = "f\" [comment=\"INJECTED_DOT_MARKER\"]; //";
    let ctrl = "ctrl\nline\r\t\x01\\end";
    let indirect_callee = "ind\"callee\\\n\x01";

    let mut functions = BTreeMap::new();
    functions.insert(
        inj.to_string(),
        FuncInfo {
            name: inj.to_string(),
            addr: 0x1000,
            size: 4,
            frame_bytes: 32,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: true,
            direct_calls: BTreeSet::from([CallEdge {
                target: ctrl.to_string(),
                kind: CallEdgeKind::Call,
            }]),
            indirect_calls: 1,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::from([indirect_callee.to_string()]),
        },
    );
    functions.insert(
        ctrl.to_string(),
        FuncInfo {
            name: ctrl.to_string(),
            addr: 0x1004,
            size: 4,
            frame_bytes: 16,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: false,
            direct_calls: BTreeSet::new(),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );

    let report = AnalysisReport {
        arch: "tricore".to_string(),
        e_machine: EM_TRICORE,
        functions,
        recursive_sccs: Vec::new(),
        unresolved_indirect_callers: Vec::new(),
        unknown_frame_functions: Vec::new(),
        dynamic_stack_functions: Vec::new(),
        entries: Vec::new(),
        isrs: Vec::new(),
        isr_preemption_levels: Vec::new(),
        traps: Vec::new(),
        cores: Vec::new(),
        diagnostics: Vec::new(),
        system_worst_stack_bytes: 0,
        system_worst_csa_frames: 0,
        elf_stack_budget_bytes: None,
        elf_csa_budget_frames: None,
        effective_max_stack_bytes: None,
        effective_max_csa_frames: None,
    };

    let dot = render_dot(&report);
    // Must not contain unescaped DOT attribute injection payload.
    assert!(!dot.contains("\"f\" [comment=\"INJECTED_DOT_MARKER\"]; //"));
    // Escaped node ID and label (preserving intentional \n before byte count).
    let esc_inj = "f\\\" [comment=\\\"INJECTED_DOT_MARKER\\\"]; //";
    let esc_ctrl = "ctrl\\nline\\r\\t\\x01\\\\end";
    let esc_ind = "ind\\\"callee\\\\\\n\\x01";
    assert!(dot.contains(&format!(
        "  \"{esc_inj}\" [label=\"{esc_inj}\\n32 B (svlcx)\"];\n"
    )));
    assert!(dot.contains(&format!("  \"{esc_inj}\" -> \"{esc_ctrl}\";\n")));
    assert!(dot.contains(&format!(
        "  \"{esc_inj}\" -> \"{esc_ind}\" [style=dashed];\n"
    )));
    assert!(dot.contains(&format!(
        "  \"{esc_ctrl}\" [label=\"{esc_ctrl}\\n16 B\"];\n"
    )));
    // No raw control characters (other than structural '\n' line terminators).
    assert!(dot.bytes().all(|b| b == b'\n' || !(b < 0x20 || b == 0x7f)));
}

fn build_tricore_elf_with_stack_sizes(
    stack_sizes_payload: Option<&[u8]>,
    custom_stack_sizes_sh: Option<(u32, u32)>,
) -> Vec<u8> {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    // main at 0x1000 (size 6): call +6 (0x1006 -> callee) + ret
    // CALL32 disp24 = (0x1006 - 0x1000) / 2 = 3 -> [0x6D, 0x00, 0x03, 0x00]
    // callee at 0x1006 (size 2): ret [0x00, 0x90]
    eb.add_func("main", &[0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]);
    eb.add_func("callee", &[0x00, 0x90]);
    if let Some((sh_offset, sh_size)) = custom_stack_sizes_sh {
        eb.set_stack_sizes_header_override(sh_offset, sh_size);
    } else if let Some(payload) = stack_sizes_payload {
        eb.set_raw_stack_sizes(payload);
    }
    eb.build()
}

#[test]
fn test_call_chain_stack_overflow_returns_err() {
    let mut ss = Vec::new();
    ss.extend_from_slice(&0x1000u32.to_le_bytes());
    ss.extend_from_slice(&encode_uleb128(u64::MAX - 15));
    ss.extend_from_slice(&0x1006u32.to_le_bytes());
    ss.extend_from_slice(&encode_uleb128(32));

    let elf = build_tricore_elf_with_stack_sizes(Some(&ss), None);
    let cfg = AnalyzerConfig {
        entries: vec!["main".to_string()],
        ..AnalyzerConfig::default()
    };
    let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
    assert!(
        err.contains("stack usage overflow"),
        "unexpected error: {err}"
    );
}

#[test]
fn test_json_escape_and_render_json_control_chars() {
    assert_eq!(escape_json_string("normal_sym"), "\"normal_sym\"");
    assert_eq!(
        escape_json_string("a\"b\\c\x08\x0c\n\r\t\x00\x01\x1f"),
        "\"a\\\"b\\\\c\\b\\f\\n\\r\\t\\u0000\\u0001\\u001f\""
    );

    let sym = "sym\"\\\x08\x0c\n\r\t\x01";
    let mut functions = BTreeMap::new();
    functions.insert(
        sym.to_string(),
        FuncInfo {
            name: sym.to_string(),
            addr: 0x1000,
            size: 4,
            frame_bytes: 24,
            has_stack_size: true,
            stack_size_source: StackSizeSource::Section,
            has_svlcx: false,
            direct_calls: BTreeSet::new(),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );

    let report = AnalysisReport {
        arch: "tricore".to_string(),
        e_machine: EM_TRICORE,
        functions,
        recursive_sccs: vec![vec![sym.to_string()]],
        unresolved_indirect_callers: vec![sym.to_string()],
        unknown_frame_functions: Vec::new(),
        dynamic_stack_functions: Vec::new(),
        entries: vec![EntryReport {
            entry: sym.to_string(),
            worst_stack_bytes: 24,
            worst_csa_frames: 0,
            worst_upper_csa_frames: 0,
            worst_lower_csa_frames: 0,
            critical_chain: vec![sym.to_string()],
            has_cycle: false,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        }],
        isrs: vec![IsrReport {
            symbol: sym.to_string(),
            priority: 1,
            worst_stack_bytes: 24,
            worst_csa_frames: 1,
            worst_upper_csa_frames: 1,
            worst_lower_csa_frames: 0,
            critical_chain: vec![sym.to_string()],
            has_cycle: false,
            unresolved_indirect: false,
            has_unknown_frame: false,
            has_dynamic_stack: false,
        }],
        isr_preemption_levels: vec![IsrLevelReport {
            priority: 1,
            max_stack_bytes: 24,
            max_csa_frames: 1,
            worst_isr: sym.to_string(),
        }],
        traps: Vec::new(),
        cores: Vec::new(),
        diagnostics: Vec::new(),
        system_worst_stack_bytes: 48,
        system_worst_csa_frames: 1,
        elf_stack_budget_bytes: None,
        elf_csa_budget_frames: None,
        effective_max_stack_bytes: None,
        effective_max_csa_frames: None,
    };

    let json = render_json(&report);
    let expected_escaped = "sym\\\"\\\\\\b\\f\\n\\r\\t\\u0001";
    assert!(json.contains(&format!("\"{expected_escaped}\"")));
    // Every non-structural byte must not be an unescaped ASCII control character.
    assert!(json.bytes().all(|b| b == b'\n' || b >= 0x20));
}

#[test]
fn test_isr_preemption_and_system_stack_overflow_returns_err() {
    let elf = build_synthetic_tricore_elf();

    // Two distinct ISR priority levels whose frames sum past u64::MAX.
    let mut cfg = AnalyzerConfig {
        entries: vec!["rust_main".to_string()],
        isrs: vec![
            IsrSpec {
                symbol: "isr_lo_a".to_string(),
                priority: 2,
            },
            IsrSpec {
                symbol: "isr_hi".to_string(),
                priority: 10,
            },
        ],
        ..AnalyzerConfig::default()
    };
    cfg.stack_overrides
        .insert("isr_lo_a".to_string(), u64::MAX - 10);
    cfg.stack_overrides.insert("isr_hi".to_string(), 32);
    let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
    assert!(
        err.contains("stack usage overflow"),
        "unexpected error: {err}"
    );

    // Single ISR at u64::MAX combined with entry stack (16 B) overflows system total.
    let mut cfg_sys = AnalyzerConfig {
        entries: vec!["rust_main".to_string()],
        isrs: vec![IsrSpec {
            symbol: "isr_hi".to_string(),
            priority: 10,
        }],
        ..AnalyzerConfig::default()
    };
    cfg_sys
        .stack_overrides
        .insert("isr_hi".to_string(), u64::MAX);
    let err_sys = analyze_elf_with_config(&elf, &cfg_sys).unwrap_err();
    assert!(
        err_sys.contains("stack usage overflow"),
        "unexpected error: {err_sys}"
    );
}

#[test]
fn test_validate_missing_symbols_all_sources_and_suggestions() {
    let elf = build_synthetic_tricore_elf();
    let mut cfg = AnalyzerConfig::default();
    cfg.entries.push("rust_mian".to_string());
    cfg.isrs.push(IsrSpec {
        symbol: "isr_lo".to_string(),
        priority: 4,
    });
    cfg.indirect_calls
        .entry("disptch".to_string())
        .or_default()
        .insert("cb_b".to_string());
    cfg.stack_overrides.insert("ext_asmm".to_string(), 128);
    cfg.stack_overrides
        .insert("zzz_completely_unknown".to_string(), 64);

    let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
    assert!(err.contains("'rust_mian' (in entries)"), "err={err}");
    assert!(err.contains("rust_main"), "err={err}");
    assert!(err.contains("'isr_lo' (in isrs (priority 4))"), "err={err}");
    assert!(err.contains("isr_lo_a"), "err={err}");
    assert!(
        err.contains("'disptch' (in indirect_calls caller)"),
        "err={err}"
    );
    assert!(err.contains("dispatch"), "err={err}");
    assert!(
        err.contains("'cb_b' (in indirect_calls callee for 'disptch')"),
        "err={err}"
    );
    assert!(err.contains("cb_a"), "err={err}");
    assert!(err.contains("'ext_asmm' (in stack_overrides)"), "err={err}");
    assert!(err.contains("ext_asm"), "err={err}");
    assert!(
        err.contains("'zzz_completely_unknown' (in stack_overrides)"),
        "err={err}"
    );
}

#[test]
fn test_stack_sizes_section_header_offset_overflow_returns_err() {
    let elf = build_tricore_elf_with_stack_sizes(None, Some((0xFFFF_FFF0, 0x20)));
    let cfg = AnalyzerConfig {
        entries: vec!["main".to_string()],
        ..AnalyzerConfig::default()
    };
    let err = analyze_elf_with_config(&elf, &cfg).unwrap_err();
    assert_eq!(err, "truncated .stack_sizes");
}

#[test]
fn test_parse_indirect_bounds_valid_and_malformed() {
    let ok = parse_indirect_bounds(
        "\n# header comment\n  dispatch : cb_a, cb_b # trailing comment\n\nfoo: bar\n",
    )
    .unwrap();
    assert_eq!(
        ok.get("dispatch"),
        Some(&BTreeSet::from(["cb_a".to_string(), "cb_b".to_string()]))
    );
    assert_eq!(ok.get("foo"), Some(&BTreeSet::from(["bar".to_string()])));

    let err_missing_colon = parse_indirect_bounds("# ok\n\ndispatch cb_a\n").unwrap_err();
    assert!(
        err_missing_colon.contains("line 3"),
        "err={err_missing_colon}"
    );
    assert!(
        err_missing_colon.contains("missing ':'"),
        "err={err_missing_colon}"
    );

    let err_empty_caller = parse_indirect_bounds("a: b\n   : cb_a\n").unwrap_err();
    assert!(
        err_empty_caller.contains("line 2"),
        "err={err_empty_caller}"
    );
    assert!(
        err_empty_caller.contains("empty caller"),
        "err={err_empty_caller}"
    );

    let err_empty_callees = parse_indirect_bounds("dispatch: , , # comment\n").unwrap_err();
    assert!(
        err_empty_callees.contains("line 1"),
        "err={err_empty_callees}"
    );
    assert!(
        err_empty_callees.contains("no callees"),
        "err={err_empty_callees}"
    );
}

#[test]
fn test_deep_40000_node_chain_find_sccs_and_compute_worst_root() {
    const DEPTH: usize = 40_000;
    const FRAME_BYTES: u64 = 16;

    let mut funcs = BTreeMap::new();
    for i in 0..DEPTH {
        let name = format!("f_{i:05}");
        let mut direct_calls = BTreeSet::new();
        if i + 1 < DEPTH {
            direct_calls.insert(CallEdge {
                target: format!("f_{:05}", i + 1),
                kind: CallEdgeKind::Call,
            });
        }
        funcs.insert(
            name.clone(),
            FuncInfo {
                name,
                addr: (i as u32) * 4,
                size: 4,
                frame_bytes: FRAME_BYTES,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls,
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        );
    }

    let graph = CallGraph::from_funcs(&funcs);
    let partition = graph.compute_scc_partition();
    assert!(partition.recursive_sccs.is_empty());

    let mut memo = vec![None; graph.len()];
    let res = graph
        .compute_worst_root("f_00000", true, &partition, &mut memo)
        .unwrap();
    assert_eq!(res.stack_bytes, (DEPTH as u64) * FRAME_BYTES);
    assert_eq!(res.upper_csa, (DEPTH - 1) as u64);
    assert_eq!(res.lower_csa, 0);
    assert_eq!(res.total_csa(), (DEPTH - 1) as u64);
    assert_eq!(res.chain.len(), DEPTH);
    assert_eq!(res.chain.first().map(String::as_str), Some("f_00000"));
    assert_eq!(res.chain.last().map(String::as_str), Some("f_39999"));
    assert!(!res.has_cycle);
    assert!(!res.unresolved_indirect);

    // Closing the chain into a 40,000-node cycle must also succeed iteratively.
    funcs
        .get_mut("f_39999")
        .unwrap()
        .direct_calls
        .insert(CallEdge {
            target: "f_00000".to_string(),
            kind: CallEdgeKind::Call,
        });
    let cyclic_graph = CallGraph::from_funcs(&funcs);
    let cyclic_partition = cyclic_graph.compute_scc_partition();
    let sccs = &cyclic_partition.recursive_sccs;
    assert_eq!(sccs.len(), 1);
    assert_eq!(sccs[0].len(), DEPTH);
    assert_eq!(sccs[0].first().map(String::as_str), Some("f_00000"));
    assert_eq!(sccs[0].last().map(String::as_str), Some("f_39999"));

    let mut memo = vec![None; cyclic_graph.len()];
    let cyclic_res = cyclic_graph
        .compute_worst_root("f_00000", true, &cyclic_partition, &mut memo)
        .unwrap();
    assert!(cyclic_res.has_cycle);
    assert_eq!(cyclic_res.stack_bytes, (DEPTH as u64) * FRAME_BYTES);
    assert_eq!(cyclic_res.upper_csa, DEPTH as u64);
    assert_eq!(cyclic_res.lower_csa, 0);
    assert_eq!(cyclic_res.chain.len(), DEPTH);
}

#[test]
fn test_tricore_switch_jump_table_vs_fptr_table() {
    let base_addr: u32 = 0x8000_0000;
    let func_end: u32 = 0x8000_0080;
    let jt_addr: u32 = 0x8001_0000;
    let ext_func: u32 = 0x8000_0200;

    let mut addr_to_func = BTreeMap::new();
    addr_to_func.insert(base_addr, "switch_fn".to_string());
    addr_to_func.insert(ext_func, "ext_fn".to_string());

    let movh_a =
        |rd: u32, imm16: u32| -> [u8; 4] { (0x91u32 | (imm16 << 12) | (rd << 28)).to_le_bytes() };
    let lea_bol = |rd: u32, rs1: u32, off16: u32| -> [u8; 4] {
        let lo = off16 & 0x3F;
        let mid = (off16 >> 6) & 0x0F;
        let hi = (off16 >> 10) & 0x3F;
        (0xD9u32 | (rd << 8) | (rs1 << 12) | (lo << 16) | (hi << 22) | (mid << 28)).to_le_bytes()
    };
    let addsc_a = |rd: u32, rs2_a: u32, rs1_d: u32, shift: u32| -> [u8; 4] {
        (0x01u32 | (rs1_d << 8) | (rs2_a << 12) | (shift << 16) | (0x60 << 20) | (rd << 28))
            .to_le_bytes()
    };
    let ld_w_16 = |d_dst: u32, a_base: u32| -> [u8; 2] {
        (0x54u16 | ((d_dst as u16) << 8) | ((a_base as u16) << 12)).to_le_bytes()
    };
    let mov_a_16 = |a_dst: u32, d_src: u32| -> [u8; 2] {
        (0x60u16 | ((a_dst as u16) << 8) | ((d_src as u16) << 12)).to_le_bytes()
    };
    let ji_16 = |a_reg: u32| -> [u8; 2] { (0xDCu16 | ((a_reg as u16) << 8)).to_le_bytes() };

    let mut code = Vec::new();
    code.extend_from_slice(&movh_a(2, jt_addr >> 16));
    code.extend_from_slice(&lea_bol(2, 2, jt_addr & 0xFFFF));
    code.extend_from_slice(&addsc_a(2, 2, 4, 2));
    code.extend_from_slice(&ld_w_16(2, 2));
    code.extend_from_slice(&mov_a_16(2, 2));
    code.extend_from_slice(&ji_16(2));

    // Intra-function jump table: suppressed.
    let mut jt_bytes = Vec::new();
    jt_bytes.extend_from_slice(&0x8000_0020u32.to_le_bytes());
    jt_bytes.extend_from_slice(&0x8000_0040u32.to_le_bytes());
    jt_bytes.extend_from_slice(&0x8000_0060u32.to_le_bytes());
    let mut directs = BTreeSet::new();
    let mut indirects = Vec::new();
    let mut has_svlcx = false;
    decode_tricore_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[(jt_addr, &jt_bytes)],
        &mut directs,
        &mut indirects,
        &mut has_svlcx,
    );
    assert!(indirects.is_empty(), "expected switch JT to be suppressed");

    // Function-pointer table targeting an external function: fail closed.
    let mut fptr_bytes = Vec::new();
    fptr_bytes.extend_from_slice(&0x8000_0020u32.to_le_bytes());
    fptr_bytes.extend_from_slice(&ext_func.to_le_bytes());
    indirects.clear();
    decode_tricore_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[(jt_addr, &fptr_bytes)],
        &mut directs,
        &mut indirects,
        &mut has_svlcx,
    );
    assert_eq!(
        indirects.len(),
        1,
        "expected external fptr table to remain reported"
    );
}

#[test]
fn test_rh850_switch_jump_table_vs_fptr_table() {
    let base_addr: u32 = 0x1000;
    let func_end: u32 = 0x1080;
    let jt_addr: u32 = 0x2000;
    let ext_func: u32 = 0x1200;

    let mut addr_to_func = BTreeMap::new();
    addr_to_func.insert(base_addr, "switch_fn".to_string());
    addr_to_func.insert(ext_func, "ext_fn".to_string());

    let mov48 = |r1: u16, imm32: u32| -> [u8; 6] {
        let hw0 = (0x0620u16 | r1).to_le_bytes();
        let im = imm32.to_le_bytes();
        [hw0[0], hw0[1], im[0], im[1], im[2], im[3]]
    };
    let shl16 =
        |r2: u16, imm5: u16| -> [u8; 2] { ((r2 << 11) | (0b010110 << 5) | imm5).to_le_bytes() };
    let add16 = |r2: u16, r1: u16| -> [u8; 2] { ((r2 << 11) | (0b001110 << 5) | r1).to_le_bytes() };
    let ld_w32 = |r2: u16, r1: u16, disp: u16| -> [u8; 4] {
        let hw0 = ((r2 << 11) | (0b111001 << 5) | r1).to_le_bytes();
        let hw1 = (disp | 1).to_le_bytes();
        [hw0[0], hw0[1], hw1[0], hw1[1]]
    };
    let jmp16 = |r1: u16| -> [u8; 2] { (0x0060u16 | r1).to_le_bytes() };

    // shl 2, r6; mov jt_addr, r7; add r6, r7; ld.w 0[r7], r8; jmp [r8]
    let mut code = Vec::new();
    code.extend_from_slice(&shl16(6, 2));
    code.extend_from_slice(&mov48(7, jt_addr));
    code.extend_from_slice(&add16(7, 6));
    code.extend_from_slice(&ld_w32(8, 7, 0));
    code.extend_from_slice(&jmp16(8));

    let mut jt_bytes = Vec::new();
    jt_bytes.extend_from_slice(&0x1020u32.to_le_bytes());
    jt_bytes.extend_from_slice(&0x1040u32.to_le_bytes());
    let mut directs = BTreeSet::new();
    let mut indirects = Vec::new();
    decode_rh850_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[(jt_addr, &jt_bytes)],
        &mut directs,
        &mut indirects,
    );
    assert!(indirects.is_empty(), "expected RH850 switch JT suppressed");

    let mut fptr_bytes = Vec::new();
    fptr_bytes.extend_from_slice(&0x1020u32.to_le_bytes());
    fptr_bytes.extend_from_slice(&ext_func.to_le_bytes());
    indirects.clear();
    decode_rh850_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[(jt_addr, &fptr_bytes)],
        &mut directs,
        &mut indirects,
    );
    assert_eq!(
        indirects.len(),
        1,
        "expected RH850 external fptr table to remain reported"
    );
}

#[test]
fn test_cycle_memoization_does_not_underreport_alternate_entry() {
    let mk_fn = |name: &str, frame: u64, callees: &[&str]| -> (String, FuncInfo) {
        let direct_calls = callees
            .iter()
            .map(|c| CallEdge {
                target: (*c).to_string(),
                kind: CallEdgeKind::Call,
            })
            .collect();
        (
            name.to_string(),
            FuncInfo {
                name: name.to_string(),
                addr: 0,
                size: 0,
                frame_bytes: frame,
                has_stack_size: true,
                stack_size_source: StackSizeSource::Section,
                has_svlcx: false,
                direct_calls,
                indirect_calls: 0,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        )
    };

    // A -> B -> A and A -> D (1024 B).
    let mut funcs = BTreeMap::new();
    for (k, v) in [
        mk_fn("A", 32, &["B", "D"]),
        mk_fn("B", 64, &["A"]),
        mk_fn("D", 1024, &[]),
    ] {
        funcs.insert(k, v);
    }
    let graph = CallGraph::from_funcs(&funcs);
    let partition = graph.compute_scc_partition();

    // Traversal order 1: A first, then B.
    let mut memo = vec![None; graph.len()];
    let res_a = graph
        .compute_worst_root("A", false, &partition, &mut memo)
        .unwrap();
    assert_eq!(res_a.stack_bytes, 32 + 1024);
    assert!(res_a.has_cycle);
    let res_b = graph
        .compute_worst_root("B", false, &partition, &mut memo)
        .unwrap();
    assert_eq!(res_b.stack_bytes, 64 + 32 + 1024);
    assert!(res_b.has_cycle);

    // Traversal order 2: B first, then A.
    let mut memo = vec![None; graph.len()];
    let res_b2 = graph
        .compute_worst_root("B", false, &partition, &mut memo)
        .unwrap();
    assert_eq!(res_b2.stack_bytes, 64 + 32 + 1024);
    assert!(res_b2.has_cycle);
    let res_a2 = graph
        .compute_worst_root("A", false, &partition, &mut memo)
        .unwrap();
    assert_eq!(res_a2.stack_bytes, 32 + 1024);
    assert!(res_a2.has_cycle);
}

#[test]
fn test_rh850_insn_len_handles_disp23_48bit() {
    // LD48_dw: hw0 = 0x07A0 | r1, hw1 = (r3 << 11) | 0b01001, hw2 = disp[22:7]
    let ld48 = [0xA6u8, 0x07, 0x09, 0x00, 0x00, 0x00];
    assert_eq!(rh850_insn_len(&ld48, 0), 6);
    // ST48_dw: hw0 = 0x07A0 | r1, hw1 = (r3 << 11) | 0b01111, hw2 = disp[22:7]
    let st48 = [0xA6u8, 0x07, 0x0F, 0x00, 0x00, 0x00];
    assert_eq!(rh850_insn_len(&st48, 0), 6);
    // 32-bit JR disp22: hw0 = 0x0780, hw1 = 0x0000 (bit0 == 0)
    let jr32 = [0x80u8, 0x07, 0x00, 0x00, 0x00, 0x00];
    assert_eq!(rh850_insn_len(&jr32, 0), 4);
    // 16-bit NOP: 0x0000
    let nop16 = [0x00u8, 0x00];
    assert_eq!(rh850_insn_len(&nop16, 0), 2);
}

#[test]
fn test_duplicate_static_func_names_disambiguated() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.add_func("helper", &[0x20, 0x10, 0x00, 0x90]);
    eb.add_func("helper", &[0x20, 0x20, 0x00, 0x90]);
    let elf = eb.build();
    let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(
        report.functions.len(),
        2,
        "duplicate static symbols must not collide: {:?}",
        report.functions.keys().collect::<Vec<_>>()
    );
}

#[test]
fn test_cyclic_24_stage_diamond_linear_time() {
    const STAGES: usize = 24;
    const BASE_ADDR: u32 = 0x8000_0000;
    const FUNC_SIZE: u32 = 12;

    let total_funcs = STAGES * 3 + 1;
    let leaf_idx = STAGES * 3;
    let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

    let mut names = Vec::with_capacity(total_funcs);
    for s in 0..STAGES {
        names.push(if s == 0 {
            "rust_main".to_string()
        } else {
            format!("stage_{s:02}_entry")
        });
        names.push(format!("stage_{s:02}_heavy"));
        names.push(format!("stage_{s:02}_light"));
    }
    names.push("leaf".to_string());

    let mut eb = ElfBuilder::new(EM_TRICORE);
    for (idx, name) in names.iter().enumerate() {
        let pc = addr_of(idx);
        let mut code = Vec::with_capacity(FUNC_SIZE as usize);
        code.extend_from_slice(&[0x20, 200]);
        if idx == leaf_idx {
            // Back-edge from leaf to rust_main closes all 73 functions into one cyclic SCC.
            code.extend_from_slice(&encode_tricore_call32(pc + 2, addr_of(0)));
            code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
            eb.add_stack_size(pc, 24);
        } else {
            let s = idx / 3;
            let role = idx % 3;
            match role {
                0 => {
                    let heavy = addr_of(3 * s + 1);
                    let light = addr_of(3 * s + 2);
                    code.extend_from_slice(&encode_tricore_call32(pc + 2, heavy));
                    code.extend_from_slice(&encode_tricore_call32(pc + 6, light));
                }
                1 | 2 => {
                    let next = addr_of(if s + 1 < STAGES {
                        3 * (s + 1)
                    } else {
                        leaf_idx
                    });
                    code.extend_from_slice(&encode_tricore_call32(pc + 2, next));
                    code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
                }
                _ => unreachable!(),
            }
            code.extend_from_slice(&[0x00, 0x90]);
            let frame_sz = match role {
                0 => 8u64,
                1 => 40u64,
                2 => 16u64,
                _ => unreachable!(),
            };
            eb.add_stack_size(pc, frame_sz);
        }
        eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
    }

    let buf = eb.build();
    let cfg = AnalyzerConfig {
        entries: vec!["rust_main".to_string()],
        ..AnalyzerConfig::default()
    };
    let start = std::time::Instant::now();
    let report = analyze_elf_with_config(&buf, &cfg).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(report.functions.len(), total_funcs);
    assert_eq!(report.recursive_sccs.len(), 1);
    assert_eq!(report.recursive_sccs[0].len(), total_funcs);
    assert!(!report.strict_passed());

    let entry = &report.entries[0];
    assert_eq!(entry.entry, "rust_main");
    assert!(entry.has_cycle);
    assert!(entry.worst_stack_bytes >= (STAGES as u64) * (8 + 40));
    assert!(entry.worst_csa_frames >= (STAGES as u64) * 2);
    assert!(!entry.critical_chain.is_empty());
    assert_eq!(entry.critical_chain[0], "rust_main");
    assert!(
        elapsed.as_millis() < 500,
        "24-stage cyclic diamond took too long: {elapsed:?}"
    );
}

#[test]
fn test_cyclic_scc_propagates_diagnostics_and_preserves_self_loop_csa() {
    let mk_fn = |name: &str,
                 frame: u64,
                 source: StackSizeSource,
                 indirect_calls: usize,
                 callees: &[(&str, CallEdgeKind)]|
     -> (String, FuncInfo) {
        let direct_calls = callees
            .iter()
            .map(|&(c, kind)| CallEdge {
                target: c.to_string(),
                kind,
            })
            .collect();
        (
            name.to_string(),
            FuncInfo {
                name: name.to_string(),
                addr: 0,
                size: 0,
                frame_bytes: frame,
                has_stack_size: source == StackSizeSource::Section,
                stack_size_source: source,
                has_svlcx: false,
                direct_calls,
                indirect_calls,
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: BTreeSet::new(),
            },
        )
    };

    // Cyclic SCC {a, b} with exit b -> ext_dyn (Dynamic), a has unresolved indirect call,
    // and self-loop node `self_rec` with an Fcall self-loop (lower CSA = 1).
    let mut funcs = BTreeMap::new();
    for (k, v) in [
        mk_fn(
            "a",
            32,
            StackSizeSource::Unknown,
            1,
            &[("b", CallEdgeKind::Call)],
        ),
        mk_fn(
            "b",
            64,
            StackSizeSource::Section,
            0,
            &[("a", CallEdgeKind::Call), ("ext_dyn", CallEdgeKind::Call)],
        ),
        mk_fn("ext_dyn", 128, StackSizeSource::Dynamic, 0, &[]),
        mk_fn(
            "self_rec",
            48,
            StackSizeSource::Section,
            0,
            &[("self_rec", CallEdgeKind::FastCall)],
        ),
    ] {
        funcs.insert(k, v);
    }

    let graph = CallGraph::from_funcs(&funcs);
    let partition = graph.compute_scc_partition();
    assert_eq!(partition.recursive_sccs.len(), 2);

    let mut memo = vec![None; graph.len()];
    let res_b = graph
        .compute_worst_root("b", true, &partition, &mut memo)
        .unwrap();
    assert!(res_b.has_cycle);
    assert!(res_b.unresolved_indirect);
    assert!(res_b.has_unknown_frame);
    assert!(res_b.has_dynamic_stack);
    assert_eq!(res_b.stack_bytes, 64 + 128);

    let res_a = graph
        .compute_worst_root("a", true, &partition, &mut memo)
        .unwrap();
    assert!(res_a.has_cycle);
    assert!(res_a.unresolved_indirect);
    assert!(res_a.has_unknown_frame);
    assert!(res_a.has_dynamic_stack);
    assert_eq!(res_a.stack_bytes, 32 + 64 + 128);

    let res_self = graph
        .compute_worst_root("self_rec", true, &partition, &mut memo)
        .unwrap();
    assert!(res_self.has_cycle);
    assert_eq!(res_self.stack_bytes, 48);
    assert_eq!(res_self.upper_csa, 0);
    assert_eq!(res_self.lower_csa, 1);
    assert_eq!(res_self.chain, vec!["self_rec"]);
}

fn encode_tricore_rel24(opcode: u8, pc: u32, target: u32) -> [u8; 4] {
    let disp = (target as i64 - pc as i64) >> 1;
    let d24 = (disp as u32) & 0xFF_FFFF;
    let b1 = ((d24 >> 16) & 0xFF) as u8;
    let b2 = (d24 & 0xFF) as u8;
    let b3 = ((d24 >> 8) & 0xFF) as u8;
    [opcode, b1, b2, b3]
}

fn encode_tricore_abs24(opcode: u8, target: u32) -> [u8; 4] {
    let seg = (target >> 28) & 0xF;
    let off = (target >> 1) & 0xF_FFFF;
    let d24 = (seg << 20) | off;
    let b1 = ((d24 >> 16) & 0xFF) as u8;
    let b2 = (d24 & 0xFF) as u8;
    let b3 = ((d24 >> 8) & 0xFF) as u8;
    [opcode, b1, b2, b3]
}

#[test]
fn test_multicore_six_core_elf_budgets_and_entry_discovery() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_4000;
    let a0 = eb.add_func("rust_main", &[0x20, 64, 0x00, 0x90]);
    let a1 = eb.add_func("rust_main_core1", &[0x20, 48, 0x00, 0x90]);
    let a2 = eb.add_func("rust_main_core2", &[0x20, 32, 0x00, 0x90]);
    let a3 = eb.add_func("rust_main_core3", &[0x20, 24, 0x00, 0x90]);
    let a4 = eb.add_func("rust_main_core4", &[0x20, 16, 0x00, 0x90]);
    let a5 = eb.add_func("rust_main_core5", &[0x20, 80, 0x00, 0x90]);
    eb.add_stack_size(a0, 512);
    eb.add_stack_size(a1, 256);
    eb.add_stack_size(a2, 128);
    eb.add_stack_size(a3, 192);
    eb.add_stack_size(a4, 64);
    eb.add_stack_size(a5, 320);

    // Define iLLD-style per-core symbols for CPU0..CPU5.
    for cid in 0u32..6 {
        let base = 0x7000_0000 - cid * 0x1000_0000;
        let ustack_sz = if cid == 0 { 16384 } else { 8192 };
        let istack_sz = 4096;
        let csa_sz = 8192; // 128 frames
        eb.add_abs_sym(&format!("__CSA{cid}_BEGIN"), base);
        eb.add_abs_sym(&format!("__CSA{cid}_END"), base + csa_sz);
        eb.add_abs_sym(&format!("__ISTACK{cid}_END"), base + 0x4000);
        eb.add_abs_sym(&format!("__ISTACK{cid}"), base + 0x4000 + istack_sz);
        eb.add_abs_sym(&format!("__USTACK{cid}_END"), base + 0x8000);
        eb.add_abs_sym(&format!("__USTACK{cid}"), base + 0x8000 + ustack_sz);
    }

    let elf = eb.build();
    let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(report.cores.len(), 6);
    assert!(report.budget_passed());
    assert!(report.strict_passed());

    let expected_ustack = [512u64, 256, 128, 192, 64, 320];
    for (i, core) in report.cores.iter().enumerate() {
        assert_eq!(core.core_id, i as u8);
        assert_eq!(core.name, format!("cpu{i}"));
        assert_eq!(core.worst_ustack_bytes, expected_ustack[i]);
        assert_eq!(
            core.elf_ustack_budget_bytes,
            Some(if i == 0 { 16384 } else { 8192 })
        );
        assert_eq!(core.elf_istack_budget_bytes, Some(4096));
        assert_eq!(core.elf_csa_budget_frames, Some(128));
        assert!(core.budget_passed());
    }
    assert_eq!(report.cores[0].entries, vec!["rust_main"]);
    assert_eq!(report.cores[5].entries, vec!["rust_main_core5"]);
}

#[test]
fn test_split_ustack_istack_and_joint_csa_verification() {
    // USTACK0 = 16 KB, ISTACK0 = 4 KB, main = 14 KB.
    // Case 1: ISR uses 3 KB -> PASSES (USTACK 14 KB <= 16 KB, ISTACK 3 KB <= 4 KB).
    // Case 2: ISR uses 5 KB -> FAILS ISTACK0 (5 KB > 4 KB), while USTACK0 still passes.
    // Case 3: Joint CSA (user + ISR + trap) exceeds CSA0 pool -> FAILS CSA0.
    let build_case = |isr_bytes: u64, csa_frames: u32| -> AnalysisReport {
        let mut eb = ElfBuilder::new(EM_TRICORE);
        eb.text_base = 0x8000_4000;
        let main_addr = eb.add_func("rust_main", &[0x6D, 0x00, 0x03, 0x00, 0x00, 0x90]); // calls worker (+6)
        let worker_addr = eb.add_func("worker", &[0x00, 0x90]);
        let isr_addr = eb.add_func("isr_timer", &[0x00, 0x90]);
        eb.add_stack_size(main_addr, 12 * 1024);
        eb.add_stack_size(worker_addr, 2 * 1024); // total main = 14 KB
        eb.add_stack_size(isr_addr, isr_bytes);

        eb.add_abs_sym("__USTACK0_END", 0x7000_8000);
        eb.add_abs_sym("__USTACK0", 0x7000_8000 + 16 * 1024);
        eb.add_abs_sym("__STACK_END", 0x7000_8000);
        eb.add_abs_sym("__STACK_BEGIN", 0x7000_8000 + 16 * 1024);
        eb.add_abs_sym("__ISTACK0_END", 0x7000_4000);
        eb.add_abs_sym("__ISTACK0", 0x7000_4000 + 4 * 1024);
        eb.add_abs_sym("__CSA0_BEGIN", 0x7000_0000);
        eb.add_abs_sym("__CSA0_END", 0x7000_0000 + csa_frames * 64);

        // Auto-discover isr_timer via .inttab_tc0 slot 4 using J32.
        let inttab_addr = 0x8000_2000u32;
        let mut inttab = vec![0u8; 5 * 32];
        let slot4_pc = inttab_addr + 4 * 32;
        let j_ins = encode_tricore_rel24(0x1D, slot4_pc, isr_addr);
        inttab[4 * 32..4 * 32 + 4].copy_from_slice(&j_ins);
        eb.add_raw_section(RawSection {
            name: ".inttab_tc0".to_string(),
            sh_type: SHT_PROGBITS,
            sh_flags: SHF_ALLOC | SHF_EXECINSTR,
            sh_addr: inttab_addr,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: inttab,
        });

        let elf = eb.build();
        analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap()
    };

    // 14 KB main + 3 KB ISR with 16 KB USTACK / 4 KB ISTACK -> PASS
    let pass_rep = build_case(3 * 1024, 16);
    assert_eq!(pass_rep.cores.len(), 1);
    let c0 = &pass_rep.cores[0];
    assert_eq!(c0.worst_ustack_bytes, 14 * 1024);
    assert_eq!(c0.worst_istack_bytes, 3 * 1024);
    assert_eq!(c0.worst_user_csa_frames, 1); // rust_main -> worker
    assert_eq!(c0.worst_isr_csa_frames, 1); // hardware ISR entry
    assert_eq!(c0.worst_csa_frames, 2);
    assert!(c0.ustack_passed());
    assert!(c0.istack_passed());
    assert!(c0.csa_passed());
    assert!(pass_rep.budget_passed());

    // 14 KB main + 5 KB ISR -> FAIL ISTACK0
    let fail_istack = build_case(5 * 1024, 16);
    assert!(fail_istack.cores[0].ustack_passed());
    assert!(!fail_istack.cores[0].istack_passed());
    assert!(!fail_istack.budget_passed());

    // Joint CSA = 2 > 1 -> FAIL CSA0
    let fail_csa = build_case(3 * 1024, 1);
    assert!(fail_csa.cores[0].ustack_passed());
    assert!(fail_csa.cores[0].istack_passed());
    assert!(!fail_csa.cores[0].csa_passed());
    assert!(!fail_csa.budget_passed());
}

#[test]
fn test_vector_table_auto_discovery_j_ja_call_calla_and_shared_cores() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_4000;
    let m0 = eb.add_func("rust_main", &[0x00, 0x90]);
    let m1 = eb.add_func("rust_main_core1", &[0x00, 0x90]);
    let trap0 = eb.add_func("trap_mmu_handler", &[0x00, 0x90]);
    let trap1 = eb.add_func("trap_bus_handler", &[0x00, 0x90]);
    let isr_j = eb.add_func("isr_via_j", &[0x00, 0x90]);
    let isr_ja = eb.add_func("isr_via_ja", &[0x00, 0x90]);
    let isr_call = eb.add_func("isr_via_call", &[0x00, 0x90]);
    let isr_calla = eb.add_func("isr_via_calla", &[0x00, 0x90]);
    let hv0 = eb.add_func("hv_trap0_handler", &[0x00, 0x90]);

    eb.add_stack_size(m0, 128);
    eb.add_stack_size(m1, 64);
    eb.add_stack_size(trap0, 96);
    eb.add_stack_size(trap1, 160);
    eb.add_stack_size(isr_j, 32);
    eb.add_stack_size(isr_ja, 48);
    eb.add_stack_size(isr_call, 64);
    eb.add_stack_size(isr_calla, 80);
    eb.add_stack_size(hv0, 200);

    for cid in 0u32..2 {
        let base = 0x7000_0000 - cid * 0x1000_0000;
        eb.add_abs_sym(&format!("__USTACK{cid}_END"), base + 0x8000);
        eb.add_abs_sym(&format!("__USTACK{cid}"), base + 0xC000);
        eb.add_abs_sym(&format!("__ISTACK{cid}_END"), base + 0x4000);
        eb.add_abs_sym(&format!("__ISTACK{cid}"), base + 0x5000);
        eb.add_abs_sym(&format!("__CSA{cid}_BEGIN"), base);
        eb.add_abs_sym(&format!("__CSA{cid}_END"), base + 0x2000);
    }

    // .traptab_tc0: slot 0 uses J32 -> trap_mmu_handler, slot 4 uses JA32 -> trap_bus_handler
    let traptab_addr = 0x8000_0100u32;
    let mut traptab = vec![0u8; 8 * 32];
    traptab[0..4].copy_from_slice(&encode_tricore_rel24(0x1D, traptab_addr, trap0));
    traptab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, trap1));
    eb.add_raw_section(RawSection {
        name: ".traptab_tc0".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: traptab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: traptab,
    });

    // .inttab_tc0: slot 1=J32, slot 2=JA32, slot 3=CALL32, slot 4=CALLA32
    let inttab_addr = 0x8000_2000u32;
    let mut inttab = vec![0u8; 5 * 32];
    inttab[32..36].copy_from_slice(&encode_tricore_rel24(0x1D, inttab_addr + 32, isr_j));
    inttab[2 * 32..2 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, isr_ja));
    inttab[3 * 32..3 * 32 + 4].copy_from_slice(&encode_tricore_rel24(
        0x6D,
        inttab_addr + 3 * 32,
        isr_call,
    ));
    inttab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0xED, isr_calla));
    eb.add_raw_section(RawSection {
        name: ".inttab_tc0".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: inttab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: inttab,
    });

    // .hvtab_tc0: slot 0 uses CALLA32 -> hv_trap0_handler
    let hvtab_addr = 0x8000_3000u32;
    let mut hvtab = vec![0u8; 8 * 32];
    hvtab[0..4].copy_from_slice(&encode_tricore_abs24(0xED, hv0));
    eb.add_raw_section(RawSection {
        name: ".hvtab_tc0".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: hvtab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: hvtab,
    });

    let elf = eb.build();

    // Without config bindings: shared tables attributed conservatively to both CPU0 & CPU1.
    let rep = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(rep.isrs.len(), 4);
    assert_eq!(rep.traps.len(), 3);
    assert_eq!(rep.isrs[0].symbol, "isr_via_j");
    assert_eq!(rep.isrs[0].priority, 1);
    assert_eq!(rep.isrs[0].worst_csa_frames, 1); // hardware entry only
    assert_eq!(rep.isrs[1].symbol, "isr_via_ja");
    assert_eq!(rep.isrs[1].priority, 2);
    assert_eq!(rep.isrs[1].worst_csa_frames, 1);
    assert_eq!(rep.isrs[2].symbol, "isr_via_call");
    assert_eq!(rep.isrs[2].priority, 3);
    assert_eq!(rep.isrs[2].worst_csa_frames, 2); // hardware entry + CALL32
    assert_eq!(rep.isrs[3].symbol, "isr_via_calla");
    assert_eq!(rep.isrs[3].priority, 4);
    assert_eq!(rep.isrs[3].worst_csa_frames, 2); // hardware entry + CALLA32

    assert_eq!(rep.cores.len(), 2);
    // Both cores get all 4 ISRs (32+48+64+80 = 224) + worst trap (hv0 = 200) = 424 B ISTACK
    assert_eq!(rep.cores[0].worst_istack_bytes, 224 + 200);
    assert_eq!(rep.cores[1].worst_istack_bytes, 224 + 200);
    assert!(
        rep.diagnostics
            .iter()
            .any(|d| d.contains(".inttab_tc0") && d.contains("conservatively attributed")),
        "expected shared vector table diagnostic, got: {:?}",
        rep.diagnostics
    );

    // With config isr_cores bindings: route isr_via_j/ja to cpu0, isr_via_call/calla to cpu1.
    let cfg = parse_config_json(
        r#"{
                "isr_cores": {
                    "isr_via_j": "cpu0",
                    "isr_via_ja": 0,
                    "isr_via_call": ["cpu1"],
                    "isr_via_calla": [1]
                }
            }"#,
    )
    .unwrap();
    let rep_bound = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert_eq!(rep_bound.cores[0].worst_isr_stack_bytes, 32 + 48);
    assert_eq!(rep_bound.cores[1].worst_isr_stack_bytes, 64 + 80);
}

#[test]
fn test_bounded_recursion_self_and_mutual_passes_strict() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x1000;
    // main (0x1000, 6B): call fact (+6) ; ret
    let call_fact = encode_tricore_rel24(0x6D, 0x1000, 0x1006);
    let mut main_code = call_fact.to_vec();
    main_code.extend_from_slice(&[0x00, 0x90]);
    let main_addr = eb.add_func("rust_main", &main_code);

    // fact (0x1006, 6B): call fact (0) ; ret
    let call_self = encode_tricore_rel24(0x6D, 0x1006, 0x1006);
    let mut fact_code = call_self.to_vec();
    fact_code.extend_from_slice(&[0x00, 0x90]);
    let fact_addr = eb.add_func("fact", &fact_code);

    // ping (0x100C, 6B) -> pong (0x1012, 6B) -> ping (0x100C)
    let call_pong = encode_tricore_rel24(0x6D, 0x100C, 0x1012);
    let mut ping_code = call_pong.to_vec();
    ping_code.extend_from_slice(&[0x00, 0x90]);
    let ping_addr = eb.add_func("ping", &ping_code);

    let call_ping = encode_tricore_rel24(0x6D, 0x1012, 0x100C);
    let mut pong_code = call_ping.to_vec();
    pong_code.extend_from_slice(&[0x00, 0x90]);
    let pong_addr = eb.add_func("pong", &pong_code);

    eb.add_stack_size(main_addr, 16);
    eb.add_stack_size(fact_addr, 32);
    eb.add_stack_size(ping_addr, 40);
    eb.add_stack_size(pong_addr, 24);
    let elf = eb.build();

    // Without recursion_bounds: strict fails with 2 recursive SCCs.
    let unbounded = analyze_elf_with_config(
        &elf,
        &AnalyzerConfig {
            entries: vec!["rust_main".into(), "ping".into()],
            strict: true,
            ..AnalyzerConfig::default()
        },
    )
    .unwrap();
    assert!(!unbounded.strict_passed());
    assert_eq!(unbounded.recursive_sccs.len(), 2);

    // With recursion_bounds: fact<=4, ping<=2 -> deterministic stack/CSA and strict passes!
    let cfg = parse_config_json(
        r#"{
                "entries": ["rust_main", "ping"],
                "recursion_bounds": {"fact": 4, "ping": 2},
                "strict": true
            }"#,
    )
    .unwrap();
    let bounded = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert!(bounded.strict_passed());
    assert!(bounded.recursive_sccs.is_empty());

    // rust_main (16) + 4 * fact (32) = 144 B; CSA = 1 (main->fact) + 3 (fact->fact) = 4
    assert_eq!(bounded.entries[0].entry, "rust_main");
    assert_eq!(bounded.entries[0].worst_stack_bytes, 16 + 4 * 32);
    assert_eq!(bounded.entries[0].worst_csa_frames, 4);
    assert!(!bounded.entries[0].has_cycle);
    assert_eq!(
        bounded.entries[0].critical_chain,
        vec!["rust_main", "fact", "fact", "fact", "fact"]
    );

    // ping (40) -> pong (24) -> ping (40) -> pong (24) = 128 B; CSA = 3
    assert_eq!(bounded.entries[1].entry, "ping");
    assert_eq!(bounded.entries[1].worst_stack_bytes, 2 * (40 + 24));
    assert_eq!(bounded.entries[1].worst_csa_frames, 3);
    assert!(!bounded.entries[1].has_cycle);

    // Zero recursion bound must be rejected by config parser.
    assert!(parse_config_json(r#"{"recursion_bounds": {"fact": 0}}"#).is_err());
}

#[test]
fn test_per_core_deterministic_json_csv_and_sarif_rendering() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_4000;
    let m0 = eb.add_func("rust_main", &[0x00, 0x90]);
    let isr0 = eb.add_func("isr_fast", &[0x00, 0x90]);
    eb.add_stack_size(m0, 1024);
    eb.add_stack_size(isr0, 512);
    eb.add_abs_sym("__USTACK0_END", 0x7000_8000);
    eb.add_abs_sym("__USTACK0", 0x7000_8000 + 2048);
    eb.add_abs_sym("__ISTACK0_END", 0x7000_4000);
    eb.add_abs_sym("__ISTACK0", 0x7000_4000 + 256); // 512 > 256 -> ISTACK fail
    eb.add_abs_sym("__CSA0_BEGIN", 0x7000_0000);
    eb.add_abs_sym("__CSA0_END", 0x7000_0400);

    let cfg = AnalyzerConfig {
        isrs: vec![IsrSpec {
            symbol: "isr_fast".into(),
            priority: 4,
        }],
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&eb.build(), &cfg).unwrap();
    assert!(!report.budget_passed());

    let json1 = render_json(&report);
    let json2 = render_json(&report);
    assert_eq!(json1, json2);
    let parsed_json = parse_json(&json1).expect("per-core JSON must be valid");
    assert!(matches!(parsed_json, JsonValue::Object(_)));
    assert!(json1.contains("\"cores\": ["));
    assert!(json1.contains("\"worst_ustack_bytes\": 1024"));
    assert!(json1.contains("\"worst_istack_bytes\": 512"));
    assert!(json1.contains("\"istack_passed\": false"));

    let csv1 = render_csv(&report);
    let csv2 = render_csv(&report);
    assert_eq!(csv1, csv2);
    assert!(csv1.contains("core_ustack,cpu0,,,1024,0,,,2048,16,"));
    assert!(csv1.contains("core_istack,cpu0,,,512,1,,,256,16,,false,false,false,false,fail,"));

    let sarif1 = render_sarif(&report, Some("fw.elf"));
    let sarif2 = render_sarif(&report, Some("fw.elf"));
    assert_eq!(sarif1, sarif2);
    let parsed_sarif = parse_json(&sarif1).expect("per-core SARIF must be valid");
    assert!(matches!(parsed_sarif, JsonValue::Object(_)));
    assert!(sarif1.contains("RUSTAUTO-STACK-009"));
    assert!(sarif1.contains("RUSTAUTO-STACK-011"));
}

#[test]
fn test_bounded_recursion_diamond_dag_linear_time_and_exact_chain() {
    const DEPTH: usize = 22;
    const BASE_ADDR: u32 = 0x8000_0000;
    const FUNC_SIZE: u32 = 12;

    // 1 (rust_main) + 22 * 2 (l{d}_a, l{d}_b) + 1 (rec_leaf) = 46 functions
    let total_funcs = 1 + DEPTH * 2 + 1;
    let leaf_idx = total_funcs - 1;
    let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

    let mut names = Vec::with_capacity(total_funcs);
    names.push("rust_main".to_string());
    for d in 0..DEPTH {
        names.push(format!("l{d:02}_a"));
        names.push(format!("l{d:02}_b"));
    }
    names.push("rec_leaf".to_string());

    let mut eb = ElfBuilder::new(EM_TRICORE);
    for (idx, name) in names.iter().enumerate() {
        let pc = addr_of(idx);
        let mut code = Vec::with_capacity(FUNC_SIZE as usize);
        if idx == 0 {
            // rust_main -> l00_a, l00_b ; ret
            code.extend_from_slice(&encode_tricore_call32(pc, addr_of(1)));
            code.extend_from_slice(&encode_tricore_call32(pc + 4, addr_of(2)));
            code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
            eb.add_stack_size(pc, 16);
        } else if idx == leaf_idx {
            // rec_leaf -> rec_leaf ; ret
            code.extend_from_slice(&encode_tricore_call32(pc, addr_of(leaf_idx)));
            code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
            eb.add_stack_size(pc, 40);
        } else {
            let d = (idx - 1) / 2;
            let is_a = (idx - 1) % 2 == 0;
            if d + 1 < DEPTH {
                let next_a = addr_of(1 + (d + 1) * 2);
                let next_b = addr_of(1 + (d + 1) * 2 + 1);
                code.extend_from_slice(&encode_tricore_call32(pc, next_a));
                code.extend_from_slice(&encode_tricore_call32(pc + 4, next_b));
                code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90]);
            } else {
                code.extend_from_slice(&encode_tricore_call32(pc, addr_of(leaf_idx)));
                code.extend_from_slice(&[0x00, 0x90, 0x00, 0x90, 0x00, 0x90, 0x00, 0x90]);
            }
            eb.add_stack_size(pc, if is_a { 32 } else { 16 });
        }
        eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
    }

    let elf = eb.build();
    let mut recursion_bounds = BTreeMap::new();
    recursion_bounds.insert("rec_leaf".to_string(), 4);
    let cfg = AnalyzerConfig {
        entries: vec!["rust_main".to_string()],
        recursion_bounds,
        strict: true,
        ..AnalyzerConfig::default()
    };

    let start = std::time::Instant::now();
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    let elapsed = start.elapsed();

    assert!(report.strict_passed());
    assert!(report.recursive_sccs.is_empty());
    assert_eq!(report.entries.len(), 1);
    let entry = &report.entries[0];
    assert!(!entry.has_cycle);
    assert_eq!(entry.worst_stack_bytes, 16 + (DEPTH as u64) * 32 + 4 * 40);
    // 1 (rust_main->l00_a) + (DEPTH-1) (between levels) + 1 (l21_a->rec_leaf) + 3 (self-calls)
    assert_eq!(entry.worst_csa_frames, (DEPTH as u64) + 1 + 3);

    let mut expected_chain = Vec::with_capacity(1 + DEPTH + 4);
    expected_chain.push("rust_main".to_string());
    for d in 0..DEPTH {
        expected_chain.push(format!("l{d:02}_a"));
    }
    for _ in 0..4 {
        expected_chain.push("rec_leaf".to_string());
    }
    assert_eq!(entry.critical_chain, expected_chain);
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "bounded 22-stage diamond DAG should run in linear time, took {elapsed:?}"
    );
}

#[test]
fn test_bounded_mutual_recursion_multiple_entries_no_cache_poisoning() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x1000;
    // entry_a (0x1000, 6B): call ping (0x100C) ; ret
    let mut entry_a_code = encode_tricore_rel24(0x6D, 0x1000, 0x100C).to_vec();
    entry_a_code.extend_from_slice(&[0x00, 0x90]);
    let entry_a_addr = eb.add_func("entry_a", &entry_a_code);

    // entry_b (0x1006, 6B): call pong (0x1012) ; ret
    let mut entry_b_code = encode_tricore_rel24(0x6D, 0x1006, 0x1012).to_vec();
    entry_b_code.extend_from_slice(&[0x00, 0x90]);
    let entry_b_addr = eb.add_func("entry_b", &entry_b_code);

    // ping (0x100C, 6B): call pong (0x1012) ; ret
    let mut ping_code = encode_tricore_rel24(0x6D, 0x100C, 0x1012).to_vec();
    ping_code.extend_from_slice(&[0x00, 0x90]);
    let ping_addr = eb.add_func("ping", &ping_code);

    // pong (0x1012, 6B): call ping (0x100C) ; ret
    let mut pong_code = encode_tricore_rel24(0x6D, 0x1012, 0x100C).to_vec();
    pong_code.extend_from_slice(&[0x00, 0x90]);
    let pong_addr = eb.add_func("pong", &pong_code);

    eb.add_stack_size(entry_a_addr, 16);
    eb.add_stack_size(entry_b_addr, 12);
    eb.add_stack_size(ping_addr, 40);
    eb.add_stack_size(pong_addr, 24);
    let elf = eb.build();

    let mut recursion_bounds = BTreeMap::new();
    recursion_bounds.insert("ping".to_string(), 2);
    let cfg = AnalyzerConfig {
        entries: vec![
            "entry_a".to_string(),
            "entry_b".to_string(),
            "ping".to_string(),
            "pong".to_string(),
        ],
        recursion_bounds,
        strict: true,
        ..AnalyzerConfig::default()
    };
    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert!(report.strict_passed());
    assert!(report.recursive_sccs.is_empty());

    // entry_a -> ping -> pong -> ping -> pong
    assert_eq!(report.entries[0].entry, "entry_a");
    assert_eq!(report.entries[0].worst_stack_bytes, 16 + 2 * (40 + 24));
    assert_eq!(report.entries[0].worst_csa_frames, 4);
    assert_eq!(
        report.entries[0].critical_chain,
        vec!["entry_a", "ping", "pong", "ping", "pong"]
    );

    // entry_b -> pong -> ping -> pong -> ping -> pong (pong must not be poisoned by entry_a)
    assert_eq!(report.entries[1].entry, "entry_b");
    assert_eq!(report.entries[1].worst_stack_bytes, 12 + 3 * 24 + 2 * 40);
    assert_eq!(report.entries[1].worst_csa_frames, 5);
    assert_eq!(
        report.entries[1].critical_chain,
        vec!["entry_b", "pong", "ping", "pong", "ping", "pong"]
    );

    // Direct cached root hits for ping and pong
    assert_eq!(report.entries[2].entry, "ping");
    assert_eq!(report.entries[2].worst_stack_bytes, 2 * (40 + 24));
    assert_eq!(report.entries[2].worst_csa_frames, 3);
    assert_eq!(
        report.entries[2].critical_chain,
        vec!["ping", "pong", "ping", "pong"]
    );

    assert_eq!(report.entries[3].entry, "pong");
    assert_eq!(report.entries[3].worst_stack_bytes, 3 * 24 + 2 * 40);
    assert_eq!(report.entries[3].worst_csa_frames, 4);
    assert_eq!(
        report.entries[3].critical_chain,
        vec!["pong", "ping", "pong", "ping", "pong"]
    );
}

#[test]
fn test_chained_bounded_sccs_preserve_exact_costs_and_chains() {
    const BASE_ADDR: u32 = 0x8000_0000;
    const FUNC_SIZE: u32 = 12;
    let addr_of = |idx: usize| BASE_ADDR + (idx as u32) * FUNC_SIZE;

    // 0: root_a -> d1_hi, d1_lo
    // 1: root_b -> d1_hi (hits cached DAG node above both SCCs)
    // 2: root_c -> scc1 (hits cached first bounded SCC directly)
    // 3: d1_hi -> scc1
    // 4: d1_lo -> scc1
    // 5: scc1 -> scc1, mid (bounded: 3)
    // 6: mid -> d2_hi, d2_lo
    // 7: d2_hi -> scc2
    // 8: d2_lo -> scc2
    // 9: scc2 -> scc2, leaf (bounded: 2)
    // 10: leaf -> ret
    let names = [
        "root_a", "root_b", "root_c", "d1_hi", "d1_lo", "scc1", "mid", "d2_hi", "d2_lo", "scc2",
        "leaf",
    ];
    let stacks = [16u64, 20, 8, 32, 12, 40, 24, 28, 10, 36, 14];
    let edges: &[&[usize]] = &[
        &[3, 4],
        &[3],
        &[5],
        &[5],
        &[5],
        &[5, 6],
        &[7, 8],
        &[9],
        &[9],
        &[9, 10],
        &[],
    ];

    let mut eb = ElfBuilder::new(EM_TRICORE);
    for (idx, name) in names.iter().enumerate() {
        let pc = addr_of(idx);
        let mut code = Vec::with_capacity(FUNC_SIZE as usize);
        let mut off = 0u32;
        for &callee in edges[idx] {
            code.extend_from_slice(&encode_tricore_call32(pc + off, addr_of(callee)));
            off += 4;
        }
        while code.len() < FUNC_SIZE as usize {
            code.extend_from_slice(&[0x00, 0x90]);
        }
        eb.add_stack_size(pc, stacks[idx]);
        eb.add_text_section_func(&format!(".text.{name}"), name, pc, &code);
    }

    let elf = eb.build();
    let mut recursion_bounds = BTreeMap::new();
    recursion_bounds.insert("scc1".to_string(), 3);
    recursion_bounds.insert("scc2".to_string(), 2);
    let cfg = AnalyzerConfig {
        entries: vec![
            "root_a".to_string(),
            "root_b".to_string(),
            "root_c".to_string(),
        ],
        recursion_bounds,
        strict: true,
        ..AnalyzerConfig::default()
    };

    let report = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert!(report.strict_passed());
    assert!(report.recursive_sccs.is_empty());

    // scc2 (2x36) + leaf (14) = 86; CSA: scc2->scc2 (1) + scc2->leaf (1) = 2
    // mid (24) + d2_hi (28) + 86 = 138; CSA: +2 = 4
    // scc1 (3x40) + 138 = 258; CSA: 2 (self) + 1 (scc1->mid) + 4 = 7
    // d1_hi (32) + 258 = 290; CSA: +1 = 8
    let scc1_stack = 3 * 40 + 24 + 28 + 2 * 36 + 14;
    let scc1_csa = 2 + 1 + 1 + 1 + 1 + 1;
    assert_eq!(report.entries[0].worst_stack_bytes, 16 + 32 + scc1_stack);
    assert_eq!(report.entries[0].worst_csa_frames, 2 + scc1_csa);
    assert_eq!(
        report.entries[0].critical_chain,
        vec![
            "root_a", "d1_hi", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
        ]
    );

    assert_eq!(report.entries[1].worst_stack_bytes, 20 + 32 + scc1_stack);
    assert_eq!(report.entries[1].worst_csa_frames, 2 + scc1_csa);
    assert_eq!(
        report.entries[1].critical_chain,
        vec![
            "root_b", "d1_hi", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
        ]
    );

    assert_eq!(report.entries[2].worst_stack_bytes, 8 + scc1_stack);
    assert_eq!(report.entries[2].worst_csa_frames, 1 + scc1_csa);
    assert_eq!(
        report.entries[2].critical_chain,
        vec![
            "root_c", "scc1", "scc1", "scc1", "mid", "d2_hi", "scc2", "scc2", "leaf"
        ]
    );
}

#[test]
fn test_bounded_overflow_error_leaves_scratch_clean_for_subsequent_roots() {
    let make_func = |name: &str, frame_bytes: u64, callee: &str| FuncInfo {
        name: name.to_string(),
        addr: 0,
        size: 4,
        frame_bytes,
        has_stack_size: true,
        stack_size_source: StackSizeSource::Section,
        has_svlcx: false,
        direct_calls: BTreeSet::from([CallEdge {
            target: callee.to_string(),
            kind: CallEdgeKind::Call,
        }]),
        indirect_calls: 0,
        indirect_call_sites: Vec::new(),
        bound_indirect_callees: BTreeSet::new(),
    };

    let mut funcs = BTreeMap::new();
    funcs.insert(
        "bad_root".to_string(),
        make_func("bad_root", 16, "overflow_rec"),
    );
    funcs.insert(
        "overflow_rec".to_string(),
        make_func("overflow_rec", u64::MAX - 8, "overflow_rec"),
    );
    funcs.insert("ok_root".to_string(), make_func("ok_root", 24, "ok_rec"));
    funcs.insert("ok_rec".to_string(), make_func("ok_rec", 32, "ok_rec"));

    let graph = CallGraph::from_funcs(&funcs);
    let mut bounds = BTreeMap::new();
    bounds.insert("overflow_rec".to_string(), 2);
    bounds.insert("ok_rec".to_string(), 3);
    let (scc_partition, in_bounded_scc) = graph.compute_scc_partition_with_bounds(&bounds);
    let rec_ctx = RecursionBoundsCtx::build(&graph, &bounds, in_bounded_scc);
    let mut memo = vec![None; graph.len()];
    let mut scratch = WorstScratch::new(graph.len());

    let err = graph
        .compute_worst_root_bounded(
            "bad_root",
            true,
            &scc_partition,
            &mut memo,
            &rec_ctx,
            &mut scratch,
        )
        .unwrap_err();
    assert!(err.contains("stack usage overflow"));
    assert!(scratch.active_count.iter().all(|&c| c == 0));
    assert!(scratch.active_depth.iter().all(Option::is_none));

    let ok = graph
        .compute_worst_root_bounded(
            "ok_root",
            true,
            &scc_partition,
            &mut memo,
            &rec_ctx,
            &mut scratch,
        )
        .unwrap();
    assert_eq!(ok.stack_bytes, 24 + 3 * 32);
    assert_eq!(ok.total_csa(), 3);
    assert_eq!(ok.chain, vec!["ok_root", "ok_rec", "ok_rec", "ok_rec"]);
}

#[test]
fn resolve_indirect_key_preserves_disambiguated_sym_at_addr() {
    let mut funcs = BTreeMap::new();
    funcs.insert(
        "helper@0x80001000".to_string(),
        FuncInfo {
            name: "helper@0x80001000".to_string(),
            addr: 0x8000_1000,
            size: 16,
            frame_bytes: 0,
            has_stack_size: false,
            stack_size_source: StackSizeSource::Unknown,
            has_svlcx: false,
            direct_calls: BTreeSet::new(),
            indirect_calls: 0,
            indirect_call_sites: Vec::new(),
            bound_indirect_callees: BTreeSet::new(),
        },
    );
    assert_eq!(
        resolve_indirect_key("helper@0x80001000", &funcs),
        ("helper@0x80001000", None)
    );
    assert_eq!(
        resolve_indirect_key("helper@0x80001000@0x10", &funcs),
        ("helper@0x80001000", Some(0x10))
    );
    assert_eq!(
        resolve_indirect_key("dispatch@0x20", &funcs),
        ("dispatch", Some(0x20))
    );
}

#[test]
fn test_duplicate_budget_symbols_and_sections_first_match_wins() {
    // 1. Duplicate global budget symbols and zero-size + duplicate `.stack` sections.
    let mut eb = ElfBuilder::new(EM_TRICORE);
    let main_addr = eb.add_func("main", &[0x20, 16, 0x00, 0x90]);
    eb.add_stack_size(main_addr, 16);

    // First `.stack` is zero-sized (must be skipped), second is 4096 (must win), third is 8192.
    eb.add_raw_section(RawSection {
        name: ".stack".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: 3,
        sh_addr: 0x7000_0000,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: Vec::new(),
    });
    eb.add_raw_section(RawSection {
        name: ".stack".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: 3,
        sh_addr: 0x7000_1000,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vec![0u8; 4096],
    });
    eb.add_raw_section(RawSection {
        name: ".stack".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: 3,
        sh_addr: 0x7000_4000,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vec![0u8; 8192],
    });

    // Duplicate CSA symbols: first pair (2048 bytes = 32 frames) must win over second pair (64 frames).
    eb.add_abs_sym("__CSA_BEGIN", 0x7001_0000);
    eb.add_abs_sym("__CSA_END", 0x7001_0800);
    eb.add_abs_sym("__CSA_BEGIN", 0x7002_0000);
    eb.add_abs_sym("__CSA_END", 0x7002_1000);

    // Duplicate per-core symbols for core 1: first match (1024 B USTACK, 512 B ISTACK) must win.
    eb.add_abs_sym("__USTACK1", 0x6000_0000);
    eb.add_abs_sym("__USTACK1_END", 0x6000_0400);
    eb.add_abs_sym("__USTACK1", 0x6000_0000);
    eb.add_abs_sym("__USTACK1_END", 0x6000_2000);
    eb.add_abs_sym("__ISTACK1_SIZE", 512);
    eb.add_abs_sym("__ISTACK1_SIZE", 2048);

    let elf = eb.build();
    let report = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(report.elf_stack_budget_bytes, Some(4096));
    assert_eq!(report.elf_csa_budget_frames, Some(32));

    let core1 = report
        .cores
        .iter()
        .find(|c| c.core_id == 1)
        .expect("core 1 report present");
    assert_eq!(core1.elf_ustack_budget_bytes, Some(1024));
    assert_eq!(core1.elf_istack_budget_bytes, Some(512));
}

#[test]
fn test_vectorless_tricore_and_rh850_gating() {
    // TriCore image with only a <32-byte `.inttab_tc0` section (should not discover vectors).
    let mut tc = ElfBuilder::new(EM_TRICORE);
    let tc_main = tc.add_func("main", &[0x20, 32, 0x00, 0x90]);
    tc.add_stack_size(tc_main, 24);
    tc.add_raw_section(RawSection {
        name: ".inttab_tc0".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_EXECINSTR | 2,
        sh_addr: 0x8000_2000,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vec![0u8; 16],
    });
    let tc_elf = tc.build();
    let tc_rep = analyze_elf_with_config(&tc_elf, &AnalyzerConfig::default()).unwrap();
    assert!(tc_rep.isrs.is_empty());
    assert!(tc_rep.traps.is_empty());
    assert_eq!(tc_rep.entries[0].worst_stack_bytes, 24);
    assert_eq!(
        tc_rep.functions["main"].stack_size_source,
        StackSizeSource::Section
    );

    // RH850 image with a 64-byte `.inttab_tc0` section (must be ignored on EM_V800).
    let mut rh = ElfBuilder::new(EM_V800);
    let rh_main = rh.add_func("main", &[0x7F, 0x00]); // jmp [lp]
    rh.add_stack_size(rh_main, 40);
    rh.add_raw_section(RawSection {
        name: ".inttab_tc0".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_EXECINSTR | 2,
        sh_addr: 0x0000_4000,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vec![0u8; 64],
    });
    let rh_elf = rh.build();
    let rh_rep = analyze_elf_with_config(&rh_elf, &AnalyzerConfig::default()).unwrap();
    assert!(rh_rep.isrs.is_empty());
    assert!(rh_rep.traps.is_empty());
    assert_eq!(rh_rep.entries[0].worst_stack_bytes, 40);
    assert_eq!(
        rh_rep.functions["main"].stack_size_source,
        StackSizeSource::Section
    );
}

#[test]
fn test_fused_tricore_decode_matches_standalone() {
    let base_addr = 0x1000u32;
    let callee_addr = 0x1040u32;
    let mut addr_to_func = BTreeMap::new();
    addr_to_func.insert(callee_addr, "callee".to_string());

    let mut code = Vec::new();
    // SVLCX (op1=0x0D, op2=0x08 -> 0x0200_000D)
    code.extend_from_slice(&0x0200_000Du32.to_le_bytes());
    // CALL32 to callee_addr at pc = base_addr + 4
    code.extend_from_slice(&encode_tricore_call32(base_addr + 4, callee_addr));
    // 16-bit mov.a a10, d4 (dynamic stack write: b0=0x60, rd=10, rs=4 -> 0x4A60)
    code.extend_from_slice(&0x4A60u16.to_le_bytes());
    // CALLI (op1=0x2D, op2=0x00)
    code.extend_from_slice(&0x0000_002Du32.to_le_bytes());
    // ret (0x9000)
    code.extend_from_slice(&[0x00, 0x90]);
    let func_end = base_addr + code.len() as u32;

    let mut directs_fused = BTreeSet::new();
    let mut indirects_fused = Vec::new();
    let (svlcx_fused, dyn_fused) = decode_tricore_calls_and_dynamic_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[],
        &mut directs_fused,
        &mut indirects_fused,
    );

    let mut directs_sep = BTreeSet::new();
    let mut indirects_sep = Vec::new();
    let mut svlcx_sep = false;
    decode_tricore_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[],
        &mut directs_sep,
        &mut indirects_sep,
        &mut svlcx_sep,
    );
    let dyn_sep = detect_tricore_dynamic_stack(&code);

    assert_eq!(directs_fused, directs_sep);
    assert_eq!(indirects_fused, indirects_sep);
    assert_eq!(svlcx_fused, svlcx_sep);
    assert_eq!(dyn_fused, dyn_sep);
    assert!(svlcx_fused);
    assert!(dyn_fused);
    assert!(directs_fused.contains(&CallEdge {
        target: "callee".to_string(),
        kind: CallEdgeKind::Call,
    }));
    assert_eq!(indirects_fused.len(), 1);
}

#[test]
fn test_fused_rh850_decode_matches_standalone_across_16_32_48bit() {
    let base_addr = 0x2000u32;
    let callee_addr = 0x2040u32;
    let mut addr_to_func = BTreeMap::new();
    addr_to_func.insert(callee_addr, "callee".to_string());

    let mut code = Vec::new();
    // 16-bit nop (0x0000) at +0
    code.extend_from_slice(&[0x00, 0x00]);
    // 48-bit LD48_dw (disp23: hw0=0x07A6, hw1=0x0009 bit0==1, hw2=0x0000) at +2
    code.extend_from_slice(&[0xA6, 0x07, 0x09, 0x00, 0x00, 0x00]);
    // 32-bit jarl disp22, lp (r31) at +8 -> disp = callee_addr - (base_addr + 8) = 0x38
    let disp = (callee_addr - (base_addr + 8)) & 0x3F_FFFE;
    let jarl_hw0: u16 = (31u16 << 11) | 0x0780 | ((disp >> 16) as u16 & 0x3F);
    let jarl_hw1: u16 = (disp & 0xFFFF) as u16;
    code.extend_from_slice(&jarl_hw0.to_le_bytes());
    code.extend_from_slice(&jarl_hw1.to_le_bytes());
    // 48-bit mov imm32, r6 at +12
    code.extend_from_slice(&(0x0620u16 | 6).to_le_bytes());
    code.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    // 32-bit movea 0, r3, r29 (dynamic FP setup: op6=0b110001, r1=3, r2=29) at +18
    let movea_hw0: u16 = (29u16 << 11) | (0b110001u16 << 5) | 3;
    code.extend_from_slice(&movea_hw0.to_le_bytes());
    code.extend_from_slice(&0u16.to_le_bytes());
    // 16-bit jmp [lp] (r31) at +22
    code.extend_from_slice(&[0x7F, 0x00]);
    let func_end = base_addr + code.len() as u32;

    let mut directs_fused = BTreeSet::new();
    let mut indirects_fused = Vec::new();
    let dyn_fused = decode_rh850_calls_and_dynamic_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[],
        &mut directs_fused,
        &mut indirects_fused,
    );

    let mut directs_sep = BTreeSet::new();
    let mut indirects_sep = Vec::new();
    decode_rh850_calls_with_rodata(
        &code,
        base_addr,
        func_end,
        &addr_to_func,
        &[],
        &mut directs_sep,
        &mut indirects_sep,
    );
    let dyn_sep = detect_rh850_dynamic_stack(&code);

    assert_eq!(directs_fused, directs_sep);
    assert_eq!(indirects_fused, indirects_sep);
    assert_eq!(dyn_fused, dyn_sep);
    assert!(dyn_fused);
    assert!(directs_fused.contains(&CallEdge {
        target: "callee".to_string(),
        kind: CallEdgeKind::Call,
    }));
}

#[test]
fn test_dense_reachability_mask_ordering_and_diagnostics() {
    let mk_fn = |name: &str,
                 source: StackSizeSource,
                 directs: &[&str],
                 bound_indirects: &[&str]|
     -> (String, FuncInfo) {
        (
            name.to_string(),
            FuncInfo {
                name: name.to_string(),
                addr: 0,
                size: 0,
                frame_bytes: 16,
                has_stack_size: source == StackSizeSource::Section,
                stack_size_source: source,
                has_svlcx: false,
                direct_calls: directs
                    .iter()
                    .map(|&t| CallEdge {
                        target: t.to_string(),
                        kind: CallEdgeKind::Call,
                    })
                    .collect(),
                indirect_calls: usize::from(!bound_indirects.is_empty()),
                indirect_call_sites: Vec::new(),
                bound_indirect_callees: bound_indirects.iter().map(|&s| s.to_string()).collect(),
            },
        )
    };

    let mut funcs = BTreeMap::new();
    for (k, v) in [
        mk_fn(
            "entry",
            StackSizeSource::Section,
            &["z_unk", "ext_fn"],
            &["m_dyn"],
        ),
        mk_fn("z_unk", StackSizeSource::Unknown, &["a_unk"], &[]),
        mk_fn("a_unk", StackSizeSource::Unknown, &[], &[]),
        mk_fn("m_dyn", StackSizeSource::Dynamic, &["b_dyn"], &[]),
        mk_fn("b_dyn", StackSizeSource::Dynamic, &[], &[]),
        mk_fn("u_unk", StackSizeSource::Unknown, &[], &[]),
        mk_fn("u_dyn", StackSizeSource::Dynamic, &[], &[]),
    ] {
        funcs.insert(k, v);
    }

    let graph = CallGraph::from_funcs(&funcs);
    let mask = graph.collect_reachable_mask(["entry", "missing_external_root"]);

    let unknown: Vec<&str> = (0..graph.len())
        .filter(|&id| mask[id] && graph.has_unknown_frame[id])
        .map(|id| graph.names[id])
        .collect();
    let dynamic: Vec<&str> = (0..graph.len())
        .filter(|&id| mask[id] && graph.has_dynamic_stack[id])
        .map(|id| graph.names[id])
        .collect();

    assert_eq!(unknown, vec!["a_unk", "z_unk"]);
    assert_eq!(dynamic, vec!["b_dyn", "m_dyn"]);
}

#[test]
fn test_single_core_tricore_traps_without_isrs_accounting_sarif_and_csv() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_1000;

    let main_addr = eb.add_func("rust_main", &[0x00, 0x90]); // 2 B
    let trap_small_addr = eb.add_func("trap_small_handler", &[0x00, 0x90]); // 2 B
    let trap_bus_addr = 0x8000_1004u32;
    let trap_helper_addr = trap_bus_addr + 6;
    let mut trap_bus_code = encode_tricore_rel24(0x6D, trap_bus_addr, trap_helper_addr).to_vec();
    trap_bus_code.extend_from_slice(&[0x00, 0x90]); // CALL32 + RET16 (6 B)
    let actual_bus_addr = eb.add_func("trap_bus_handler", &trap_bus_code);
    assert_eq!(actual_bus_addr, trap_bus_addr);
    let actual_helper_addr = eb.add_func("trap_helper", &[0x00, 0x90]);
    assert_eq!(actual_helper_addr, trap_helper_addr);

    eb.add_stack_size(main_addr, 64);
    eb.add_stack_size(trap_small_addr, 32);
    eb.add_stack_size(trap_bus_addr, 80);
    eb.add_stack_size(trap_helper_addr, 48);

    // Single-core .traptab (no __USTACK0/__ISTACK0 symbols -> legacy single-core mode).
    // Slot 0: J32 -> trap_small_handler (32 B, 1 CSA)
    // Slot 4: JA32 -> trap_bus_handler -> trap_helper (80 + 48 = 128 B, 1 hw + 1 call = 2 CSA)
    let traptab_addr = 0x8000_0100u32;
    let mut traptab = vec![0u8; 8 * 32];
    traptab[0..4].copy_from_slice(&encode_tricore_rel24(0x1D, traptab_addr, trap_small_addr));
    traptab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0x9D, trap_bus_addr));
    eb.add_raw_section(RawSection {
        name: ".traptab".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: traptab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: traptab,
    });

    let elf = eb.build();

    // Budget exceeded by entry (64 B, 0 CSA) + worst trap (128 B, 2 CSA) = 192 B, 2 CSA.
    let fail_cfg = AnalyzerConfig {
        max_stack: Some(160),
        max_csa: Some(1),
        ..Default::default()
    };
    let rep = analyze_elf_with_config(&elf, &fail_cfg).unwrap();
    assert!(rep.cores.is_empty(), "expected single-core mode");
    assert!(rep.isrs.is_empty(), "expected no ISRs");
    assert_eq!(rep.traps.len(), 2);
    assert_eq!(rep.system_worst_stack_bytes, 64 + 128);
    assert_eq!(rep.system_worst_csa_frames, 2);
    assert!(
        !rep.budget_passed(),
        "single-core trap overflow must fail budget_passed()"
    );

    let sarif = render_sarif(&rep, Some("single_core_traps.elf"));
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-005\"")
            && sarif
                .contains("System stack budget exceeded (entries + trap handlers): 192 B > 160 B"),
        "expected RUSTAUTO-STACK-005 trap message in SARIF:\n{sarif}"
    );
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-006\"")
            && sarif.contains(
                "System CSA budget exceeded (entries + trap handlers): 2 frames > 1 frames"
            ),
        "expected RUSTAUTO-STACK-006 trap message in SARIF:\n{sarif}"
    );

    let csv = render_csv(&rep);
    let small_row = csv
        .lines()
        .find(|l| l.starts_with("trap,trap_small_handler,"))
        .expect("missing trap_small_handler CSV row");
    assert!(
        small_row.ends_with(",pass,trap_small_handler"),
        "unexpected trap_small_handler row: {small_row}"
    );
    let bus_row = csv
        .lines()
        .find(|l| l.starts_with("trap,trap_bus_handler,"))
        .expect("missing trap_bus_handler CSV row");
    assert!(
        bus_row.ends_with(",fail,trap_bus_handler -> trap_helper"),
        "unexpected trap_bus_handler row: {bus_row}"
    );
    let sys_row = csv
        .lines()
        .find(|l| l.starts_with("system,system_total,"))
        .expect("missing system_total CSV row");
    assert!(
        sys_row.contains(",192,2,") && sys_row.ends_with(",fail,"),
        "unexpected system_total row: {sys_row}"
    );

    // Within budget: entry + worst trap fits in 192 B and 2 CSA frames.
    let pass_cfg = AnalyzerConfig {
        max_stack: Some(192),
        max_csa: Some(2),
        ..Default::default()
    };
    let rep_ok = analyze_elf_with_config(&elf, &pass_cfg).unwrap();
    assert!(rep_ok.budget_passed());
    let sarif_ok = render_sarif(&rep_ok, Some("single_core_traps.elf"));
    assert!(!sarif_ok.contains("\"ruleId\": \"RUSTAUTO-STACK-005\""));
    assert!(!sarif_ok.contains("\"ruleId\": \"RUSTAUTO-STACK-006\""));
    let csv_ok = render_csv(&rep_ok);
    let bus_row_ok = csv_ok
        .lines()
        .find(|l| l.starts_with("trap,trap_bus_handler,"))
        .expect("missing trap_bus_handler CSV row");
    assert!(
        bus_row_ok.ends_with(",pass,trap_bus_handler -> trap_helper"),
        "unexpected passing trap_bus_handler row: {bus_row_ok}"
    );
}

#[test]
fn test_single_core_tricore_traps_with_isrs_combined_totals_and_overflow() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_1000;

    // rust_main (0x8000_1000, 6 B) calls work (0x8000_1006, 2 B) -> 96 B, 1 CSA
    let main_addr = 0x8000_1000u32;
    let work_addr = main_addr + 6;
    let mut main_code = encode_tricore_rel24(0x6D, main_addr, work_addr).to_vec();
    main_code.extend_from_slice(&[0x00, 0x90]);
    assert_eq!(eb.add_func("rust_main", &main_code), main_addr);
    assert_eq!(eb.add_func("work", &[0x00, 0x90]), work_addr);

    let isr_addr = eb.add_func("isr_timer", &[0x00, 0x90]);
    let trap0_addr = eb.add_func("trap_mmu_handler", &[0x00, 0x90]);
    let trap6_addr = eb.add_func("trap_sys_handler", &[0x00, 0x90]);

    eb.add_stack_size(main_addr, 64);
    eb.add_stack_size(work_addr, 32);
    eb.add_stack_size(isr_addr, 48);
    eb.add_stack_size(trap0_addr, 112);
    eb.add_stack_size(trap6_addr, 160);

    // .traptab: slot 0 J32 -> trap_mmu_handler (112 B, 1 CSA), slot 6 CALLA32 -> trap_sys_handler (160 B, 2 CSA)
    let traptab_addr = 0x8000_0100u32;
    let mut traptab = vec![0u8; 8 * 32];
    traptab[0..4].copy_from_slice(&encode_tricore_rel24(0x1D, traptab_addr, trap0_addr));
    traptab[6 * 32..6 * 32 + 4].copy_from_slice(&encode_tricore_abs24(0xED, trap6_addr));
    eb.add_raw_section(RawSection {
        name: ".traptab".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: traptab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: traptab,
    });

    let elf = eb.build();

    let cfg = AnalyzerConfig {
        isrs: vec![IsrSpec {
            symbol: "isr_timer".to_string(),
            priority: 2,
        }],
        max_stack: Some(280),
        max_csa: Some(3),
        ..Default::default()
    };
    let rep = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert!(rep.cores.is_empty());
    assert_eq!(rep.isrs.len(), 1);
    assert_eq!(rep.traps.len(), 2);
    // Entry (96 B, 1 CSA) + ISR (48 B, 1 CSA) + worst trap (160 B, 2 CSA) = 304 B, 4 CSA.
    assert_eq!(rep.system_worst_stack_bytes, 96 + 48 + 160);
    assert_eq!(rep.system_worst_csa_frames, 1 + 1 + 2);
    assert!(!rep.budget_passed());

    let json = render_json(&rep);
    assert!(json.contains("\"system_worst_stack_bytes\": 304"));
    assert!(json.contains("\"system_worst_csa_frames\": 4"));
    assert!(json.contains("\"budget_passed\": false"));

    let sarif = render_sarif(&rep, Some("single_core_isr_traps.elf"));
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-005\"")
            && sarif.contains(
                "System stack budget exceeded (entries + ISR preemption + trap handlers): 304 B > 280 B"
            ),
        "unexpected SARIF stack violation:\n{sarif}"
    );
    assert!(
        sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-006\"")
            && sarif.contains(
                "System CSA budget exceeded (entries + ISR preemption + trap handlers): 4 frames > 3 frames"
            ),
        "unexpected SARIF CSA violation:\n{sarif}"
    );

    let csv = render_csv(&rep);
    let sys_trap_row = csv
        .lines()
        .find(|l| l.starts_with("trap,trap_sys_handler,"))
        .expect("missing trap_sys_handler CSV row");
    assert!(
        sys_trap_row.ends_with(",pass,trap_sys_handler"),
        "unexpected trap_sys_handler row: {sys_trap_row}"
    );
    let sys_row = csv
        .lines()
        .find(|l| l.starts_with("system,system_total,"))
        .expect("missing system_total CSV row");
    assert!(
        sys_row.contains(",304,4,") && sys_row.ends_with(",fail,"),
        "unexpected system_total row: {sys_row}"
    );

    // Checked arithmetic overflow when trap stack overflows system total.
    let mut ovf_cfg = cfg;
    ovf_cfg
        .stack_overrides
        .insert("trap_sys_handler".to_string(), u64::MAX);
    let err = analyze_elf_with_config(&elf, &ovf_cfg).unwrap_err();
    assert!(
        err.contains("system stack usage overflow"),
        "expected system stack usage overflow error, got: {err}"
    );
}

#[test]
fn test_single_core_svlcx_trap_handler_not_double_counted_as_auto_root() {
    let mut eb = ElfBuilder::new(EM_TRICORE);
    eb.text_base = 0x8000_1000;

    let main_addr = eb.add_func("rust_main", &[0x00, 0x90]);
    // Trap handler executes `svlcx` (0d 00 00 02) followed by `ret` (00 90).
    let trap_svlcx_addr = eb.add_func("trap_svlcx_handler", &[0x0D, 0x00, 0x00, 0x02, 0x00, 0x90]);
    // Non-trap function with `svlcx` should still be auto-discovered as an entry root.
    let other_svlcx_addr = eb.add_func("standalone_svlcx", &[0x0D, 0x00, 0x00, 0x02, 0x00, 0x90]);

    eb.add_stack_size(main_addr, 64);
    eb.add_stack_size(trap_svlcx_addr, 128);
    eb.add_stack_size(other_svlcx_addr, 32);

    // Single-core .traptab: slot 4 J32 -> trap_svlcx_handler (128 B, 1 hw upper + 1 svlcx lower = 2 CSA).
    let traptab_addr = 0x8000_0100u32;
    let mut traptab = vec![0u8; 8 * 32];
    traptab[4 * 32..4 * 32 + 4].copy_from_slice(&encode_tricore_rel24(
        0x1D,
        traptab_addr + 4 * 32,
        trap_svlcx_addr,
    ));
    eb.add_raw_section(RawSection {
        name: ".traptab".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: traptab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: traptab,
    });

    let elf = eb.build();
    let rep = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();

    assert!(rep.cores.is_empty(), "expected single-core mode");
    assert_eq!(rep.traps.len(), 1);
    assert_eq!(rep.traps[0].symbol, "trap_svlcx_handler");
    assert_eq!(rep.traps[0].worst_stack_bytes, 128);
    assert_eq!(rep.traps[0].worst_csa_frames, 2);

    // trap_svlcx_handler must not be auto-added to entries, while standalone_svlcx still is.
    let entry_names: Vec<&str> = rep.entries.iter().map(|e| e.entry.as_str()).collect();
    assert!(
        entry_names.contains(&"rust_main"),
        "expected rust_main in entries: {entry_names:?}"
    );
    assert!(
        entry_names.contains(&"standalone_svlcx"),
        "expected standalone_svlcx in entries: {entry_names:?}"
    );
    assert!(
        !entry_names.contains(&"trap_svlcx_handler"),
        "discovered trap handler must be excluded from auto-roots: {entry_names:?}"
    );

    // Worst entry is rust_main (64 B, 0 CSA) / standalone_svlcx (32 B, 1 CSA):
    // system_worst_stack_bytes = max(64, 32) + 128 = 192 (NOT 128 + 128 = 256).
    // system_worst_csa_frames = max(0, 1) + 2 = 3 (NOT 1 + 2 with trap double-counted as entry).
    assert_eq!(rep.system_worst_stack_bytes, 64 + 128);
    assert_eq!(rep.system_worst_csa_frames, 1 + 2);
}

fn encode_rh850_jr22(pc: u32, target: u32) -> [u8; 4] {
    let disp = (target as i64 - pc as i64) as u32 & 0x3F_FFFE;
    let hw0: u16 = 0x0780 | ((disp >> 16) as u16 & 0x3F);
    let hw1: u16 = (disp & 0xFFFF) as u16;
    let mut out = [0u8; 4];
    out[0..2].copy_from_slice(&hw0.to_le_bytes());
    out[2..4].copy_from_slice(&hw1.to_le_bytes());
    out
}

fn encode_rh850_jr32(pc: u32, target: u32) -> [u8; 6] {
    let disp = (target as i64 - pc as i64) as i32;
    let mut out = [0u8; 6];
    out[0..2].copy_from_slice(&0x02E0u16.to_le_bytes());
    out[2..6].copy_from_slice(&disp.to_le_bytes());
    out
}

#[test]
fn test_parse_core_id_prefixes_and_bounds() {
    let cfg = parse_config_json(
        r#"{
            "isrs": [
                {"symbol": "isr_a", "priority": 1, "core": "pe0"},
                {"symbol": "isr_b", "priority": 2, "cores": ["PE1", "core2", "tc3", "cpu4", 255]}
            ],
            "isr_cores": {
                "isr_c": "pe3",
                "isr_d": ["core0", 12]
            },
            "cores": {
                "pe0": {"entries": ["rust_main"], "max_ustack": 2048},
                "pe1": {"entries": ["rust_main_pe1"], "ustack_budget_bytes": 1024},
                "core2": {"max_ustack": 512},
                "tc5": {"max_csa": 16},
                "255": {"max_ustack": 256}
            }
        }"#,
    )
    .expect("valid pe/core/cpu/tc and 0..=255 core IDs must parse");

    assert_eq!(cfg.isr_cores["isr_a"], vec![0]);
    assert_eq!(cfg.isr_cores["isr_b"], vec![1, 2, 3, 4, 255]);
    assert_eq!(cfg.isr_cores["isr_c"], vec![3]);
    assert_eq!(cfg.isr_cores["isr_d"], vec![0, 12]);
    assert_eq!(cfg.cores[&0].ustack_budget_bytes, Some(2048));
    assert_eq!(cfg.cores[&1].ustack_budget_bytes, Some(1024));
    assert_eq!(cfg.cores[&2].ustack_budget_bytes, Some(512));
    assert_eq!(cfg.cores[&5].csa_budget_frames, Some(16));
    assert_eq!(cfg.cores[&255].ustack_budget_bytes, Some(256));

    for bad in [
        r#"{"cores": {"pe": {}}}"#,
        r#"{"cores": {"pe-1": {}}}"#,
        r#"{"cores": {"pe+1": {}}}"#,
        r#"{"cores": {"pe256": {}}}"#,
        r#"{"cores": {"gpu0": {}}}"#,
        r#"{"cores": {"": {}}}"#,
        r#"{"isr_cores": {"isr_a": 256}}"#,
        r#"{"isr_cores": {"isr_a": -1}}"#,
    ] {
        assert!(
            parse_config_json(bad).is_err(),
            "expected malformed core config to be rejected: {bad}"
        );
    }
}

#[test]
fn test_rh850_multicore_vector_discovery_unified_stack_and_config_binding() {
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    eb.stack_sec_size = Some(512);

    // Entry points for PE0 and PE1, plus _start (slot 0 RESET must be skipped).
    let start_addr = eb.add_func("_start", &[0x7F, 0x00]);
    let pe0_addr = eb.add_func("rust_main", &[0x7F, 0x00]);
    let pe1_addr = eb.add_func("rust_main_pe1", &[0x7F, 0x00]);

    // Overridden trap and EIINT handlers.
    let syserr_addr = eb.add_func("syserr_override", &[0x7F, 0x00]);
    let hvtrap_addr = eb.add_func("hvtrap_override", &[0x7F, 0x00]);
    let eiint0_addr = eb.add_func("eiint0_override", &[0x7F, 0x00]);
    let can_rx_addr = eb.add_func("can_rx_isr", &[0x7F, 0x00]);
    let timer_addr = eb.add_func("timer_isr", &[0x7F, 0x00]);

    // Weak default halt handlers and trampolines (must be filtered out).
    // _default_exception_handler: halt (0x07E0, 0x0120)
    let def_exc_addr = eb.add_func("_default_exception_handler", &[0xE0, 0x07, 0x20, 0x01]);
    // _default_eiint_handler: halt
    let def_eiint_addr = eb.add_func("_default_eiint_handler", &[0xE0, 0x07, 0x20, 0x01]);
    // _fetrap_handler: mov 3, r10 (0x5203) ; jr _default_exception_handler
    let fetrap_pc = def_eiint_addr + 4;
    let mut fetrap_code = Vec::new();
    fetrap_code.extend_from_slice(&(0x5200u16 | 3).to_le_bytes());
    fetrap_code.extend_from_slice(&encode_rh850_jr22(fetrap_pc + 2, def_exc_addr));
    let fetrap_addr = eb.add_func("_fetrap_handler", &fetrap_code);
    assert_eq!(fetrap_addr, fetrap_pc);
    // _eiint_ch1_stub: jr _default_eiint_handler
    let ch1_stub_pc = fetrap_addr + fetrap_code.len() as u32;
    let ch1_stub_code = encode_rh850_jr22(ch1_stub_pc, def_eiint_addr);
    let ch1_stub_addr = eb.add_func("_eiint_ch1_stub", &ch1_stub_code);
    assert_eq!(ch1_stub_addr, ch1_stub_pc);

    eb.add_stack_size(start_addr, 32);
    eb.add_stack_size(pe0_addr, 200);
    eb.add_stack_size(pe1_addr, 160);
    eb.add_stack_size(syserr_addr, 48);
    eb.add_stack_size(hvtrap_addr, 96);
    eb.add_stack_size(eiint0_addr, 80);
    eb.add_stack_size(can_rx_addr, 128);
    eb.add_stack_size(timer_addr, 144);
    eb.add_stack_size(def_exc_addr, 1024);
    eb.add_stack_size(def_eiint_addr, 1024);
    eb.add_stack_size(fetrap_addr, 1024);
    eb.add_stack_size(ch1_stub_addr, 1024);

    // .vectortable: 32 slots at 16-byte stride at 0x0000_0000.
    let vtab_addr = 0x0000_0000u32;
    let mut vtab = vec![0u8; 32 * 16];
    // Slot 0 (RESET): jr _start -> skipped
    vtab[0..4].copy_from_slice(&encode_rh850_jr22(vtab_addr, start_addr));
    // Slot 1 (SYSERR): jr disp22 -> syserr_override (Trap)
    vtab[16..20].copy_from_slice(&encode_rh850_jr22(vtab_addr + 16, syserr_addr));
    // Slot 2 (HVTRAP): jr disp32 -> hvtrap_override (HypervisorTrap)
    vtab[32..38].copy_from_slice(&encode_rh850_jr32(vtab_addr + 32, hvtrap_addr));
    // Slot 3 (FETRAP): jr disp22 -> _fetrap_handler (weak stub -> filtered out)
    vtab[48..52].copy_from_slice(&encode_rh850_jr22(vtab_addr + 48, fetrap_addr));
    // Slot 16 (EIINT0): jr disp22 -> eiint0_override (Interrupt, prio 0)
    vtab[16 * 16..16 * 16 + 4]
        .copy_from_slice(&encode_rh850_jr22(vtab_addr + 16 * 16, eiint0_addr));
    // Slot 17 (EIINT1): jr disp22 -> _default_exception_handler (filtered out)
    vtab[17 * 16..17 * 16 + 4]
        .copy_from_slice(&encode_rh850_jr22(vtab_addr + 17 * 16, def_exc_addr));
    eb.add_raw_section(RawSection {
        name: ".vectortable".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: vtab_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vtab,
    });

    // .eiint_table: 16 entries of 32-bit LE handler addresses.
    let mut eiint_tbl = vec![0u8; 16 * 4];
    eiint_tbl[0..4].copy_from_slice(&def_eiint_addr.to_le_bytes()); // filtered out
    eiint_tbl[4..8].copy_from_slice(&ch1_stub_addr.to_le_bytes()); // filtered out
    eiint_tbl[5 * 4..5 * 4 + 4].copy_from_slice(&can_rx_addr.to_le_bytes()); // ch 5
    eiint_tbl[12 * 4..12 * 4 + 4].copy_from_slice(&timer_addr.to_le_bytes()); // ch 12
    eb.add_raw_section(RawSection {
        name: ".eiint_table".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC,
        sh_addr: 0x0000_0400,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: eiint_tbl,
    });

    let elf = eb.build();

    // 1) Without --config: conservative shared attribution across pe0 and pe1.
    //    pe0: user=200 + isrs=(80+128+144=352) + worst_trap=96 => 648 B > 512 B (FAIL)
    //    pe1: user=160 + isrs=(80+128+144=352) + worst_trap=96 => 608 B > 512 B (FAIL)
    let rep = analyze_elf_with_config(&elf, &AnalyzerConfig::default()).unwrap();
    assert_eq!(rep.arch, "rh850");
    assert_eq!(rep.traps.len(), 2);
    assert_eq!(rep.traps[0].symbol, "syserr_override");
    assert_eq!(rep.traps[0].table_kind, VectorTableKind::Trap);
    assert_eq!(rep.traps[0].trap_class, 1);
    assert_eq!(rep.traps[0].worst_csa_frames, 0);
    assert_eq!(rep.traps[1].symbol, "hvtrap_override");
    assert_eq!(rep.traps[1].table_kind, VectorTableKind::HypervisorTrap);
    assert_eq!(rep.traps[1].trap_class, 2);
    assert_eq!(rep.traps[1].worst_csa_frames, 0);

    assert_eq!(rep.isrs.len(), 3);
    assert_eq!(rep.isrs[0].symbol, "eiint0_override");
    assert_eq!(rep.isrs[0].priority, 0);
    assert_eq!(rep.isrs[0].worst_csa_frames, 0);
    assert_eq!(rep.isrs[1].symbol, "can_rx_isr");
    assert_eq!(rep.isrs[1].priority, 5);
    assert_eq!(rep.isrs[1].worst_csa_frames, 0);
    assert_eq!(rep.isrs[2].symbol, "timer_isr");
    assert_eq!(rep.isrs[2].priority, 12);
    assert_eq!(rep.isrs[2].worst_csa_frames, 0);

    assert_eq!(rep.cores.len(), 2);
    let pe0 = &rep.cores[0];
    let pe1 = &rep.cores[1];
    assert_eq!(pe0.name, "pe0");
    assert_eq!(pe1.name, "pe1");
    assert!(pe0.unified_stack);
    assert!(pe1.unified_stack);
    assert_eq!(pe0.entries, vec!["rust_main"]);
    assert_eq!(pe1.entries, vec!["rust_main_pe1"]);
    assert_eq!(pe0.worst_ustack_bytes, 200);
    assert_eq!(pe0.worst_isr_stack_bytes, 80 + 128 + 144);
    assert_eq!(pe0.worst_trap_stack_bytes, 96);
    assert_eq!(pe0.worst_total_stack_bytes(), 200 + 352 + 96);
    assert_eq!(pe0.worst_csa_frames, 0);
    assert_eq!(pe0.elf_ustack_budget_bytes, Some(512));
    assert!(!pe0.budget_passed());
    assert!(!pe1.budget_passed());
    assert!(!rep.budget_passed());
    assert!(
        rep.diagnostics
            .iter()
            .any(|d| d.contains(".vectortable") && d.contains("pe0, pe1")),
        "expected shared .vectortable diagnostic for pe0, pe1; got {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics
            .iter()
            .any(|d| d.contains(".eiint_table") && d.contains("pe0, pe1")),
        "expected shared .eiint_table diagnostic for pe0, pe1; got {:?}",
        rep.diagnostics
    );

    // Deterministic JSON, CSV, DOT, SARIF rendering.
    let json = render_json(&rep);
    assert_eq!(json, render_json(&rep));
    assert!(parse_json(&json).is_ok());
    assert!(json.contains("\"name\": \"pe0\""));
    assert!(json.contains("\"unified_stack\": true"));
    assert!(json.contains("\"worst_total_stack_bytes\": 648"));

    let csv = render_csv(&rep);
    assert_eq!(csv, render_csv(&rep));
    assert!(csv.contains("core,pe0,,,648,0,,,512,,,false,false,false,false,fail,"));

    let sarif = render_sarif(&rep, Some("rh850.elf"));
    assert_eq!(sarif, render_sarif(&rep, Some("rh850.elf")));
    assert!(parse_json(&sarif).is_ok());
    assert!(sarif.contains("RUSTAUTO-STACK-008"));
    assert!(sarif.contains("Core 'pe0' stack budget exceeded: 648 B > 512 B"));

    let dot = render_dot(&rep);
    assert_eq!(dot, render_dot(&rep));

    // 2) With --config binding ISRs to specific PEs using pe0/pe1 keys:
    //    pe0: user=200 + can_rx_isr(128) + worst_trap(96) = 424 B <= 512 B (PASS)
    //    pe1: user=160 + eiint0_override(80) + timer_isr(144) + worst_trap(96) = 480 B <= 512 B (PASS)
    let cfg = parse_config_json(
        r#"{
            "isr_cores": {
                "can_rx_isr": "pe0",
                "eiint0_override": ["pe1"],
                "timer_isr": "pe1"
            }
        }"#,
    )
    .unwrap();
    let rep_bound = analyze_elf_with_config(&elf, &cfg).unwrap();
    assert_eq!(rep_bound.cores[0].worst_isr_stack_bytes, 128);
    assert_eq!(rep_bound.cores[0].worst_total_stack_bytes(), 200 + 128 + 96);
    assert_eq!(rep_bound.cores[1].worst_isr_stack_bytes, 80 + 144);
    assert_eq!(
        rep_bound.cores[1].worst_total_stack_bytes(),
        160 + 80 + 144 + 96
    );
    assert!(rep_bound.cores[0].budget_passed());
    assert!(rep_bound.cores[1].budget_passed());
    assert!(rep_bound.budget_passed());
}

#[test]
fn test_rh850_ccrh_secondary_mains_and_per_pe_stack_sections() {
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    let m0 = eb.add_func("_rust_main", &[0x7F, 0x00]);
    let m1 = eb.add_func("_rust_main_pe1", &[0x7F, 0x00]);
    let m2 = eb.add_func("_rust_main_pe2", &[0x7F, 0x00]);
    let m3 = eb.add_func("_rust_main_pe3", &[0x7F, 0x00]);
    eb.add_stack_size(m0, 512);
    eb.add_stack_size(m1, 256);
    eb.add_stack_size(m2, 384);
    eb.add_stack_size(m3, 600);

    for (pe, size) in [(0, 1024usize), (1, 512), (2, 512), (3, 512)] {
        eb.add_raw_section(RawSection {
            name: format!(".stack_pe{pe}"),
            sh_type: SHT_PROGBITS,
            sh_flags: SHF_ALLOC | SHF_WRITE,
            sh_addr: 0xFDE0_0000,
            sh_link: 0,
            sh_info: 0,
            sh_entsize: 0,
            data: vec![0u8; size],
        });
    }

    let rep = analyze_elf_with_config(&eb.build(), &AnalyzerConfig::default()).unwrap();
    assert_eq!(rep.cores.len(), 4);
    assert_eq!(
        rep.cores
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        vec!["pe0", "pe1", "pe2", "pe3"]
    );
    assert_eq!(rep.cores[0].entries, vec!["_rust_main"]);
    assert_eq!(rep.cores[1].entries, vec!["_rust_main_pe1"]);
    assert_eq!(rep.cores[2].entries, vec!["_rust_main_pe2"]);
    assert_eq!(rep.cores[3].entries, vec!["_rust_main_pe3"]);
    assert!(rep.cores[0].budget_passed());
    assert!(rep.cores[1].budget_passed());
    assert!(rep.cores[2].budget_passed());
    assert!(!rep.cores[3].budget_passed()); // 600 > 512
    assert!(!rep.budget_passed());
}

#[test]
fn test_rh850_overridden_default_handlers_not_dropped_while_halt_stubs_filtered() {
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    eb.stack_sec_size = Some(512);

    let main_addr = eb.add_func("rust_main", &[0x7F, 0x00]); // 2 B
    // User-overridden `_default_exception_handler` (non-halt: `eiret`, 4 B).
    let exc_addr = eb.add_func("_default_exception_handler", &[0xE0, 0x07, 0x48, 0x01]);
    // User-overridden `_default_eiint_handler` (non-halt: `eiret`, 4 B).
    let eiint_addr = eb.add_func("_default_eiint_handler", &[0xE0, 0x07, 0x48, 0x01]);
    // Unoverridden bsp/common/rh850_vectors.inc-style halt stub:
    //   mov imm32, r11 (0x062B, 0x0000_1000)
    //   st.w r10, 0[r11] (0x576B, 0x0001)
    //   stsr 14, r12, 0 (0x67EE, 0x0040)
    //   st.w r12, 4[r11] (0x676B, 0x0005)
    //   halt (0x07E0, 0x0120)
    let mut bsp_halt_code = Vec::new();
    bsp_halt_code.extend_from_slice(&0x062Bu16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x0000_1000u32.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x576Bu16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x0001u16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x67EEu16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x0040u16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x676Bu16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x0005u16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x07E0u16.to_le_bytes());
    bsp_halt_code.extend_from_slice(&0x0120u16.to_le_bytes());
    let bsp_halt_addr = eb.add_func("bsp_unoverridden_halt", &bsp_halt_code);
    // Pure `halt` stub for EIINT channel 8.
    let pure_halt_addr = eb.add_func("eiint_halt_stub", &[0xE0, 0x07, 0x20, 0x01]);

    // Weak `STT_NOTYPE` trampoline `_syserr_handler`: `mov 1, r10; jr _default_exception_handler`.
    let tramp_addr = 0x0000_3000u32;
    let mut tramp_code = Vec::new();
    tramp_code.extend_from_slice(&0x5201u16.to_le_bytes()); // mov 1, r10
    tramp_code.extend_from_slice(&encode_rh850_jr22(tramp_addr + 2, exc_addr));
    eb.add_raw_section(RawSection {
        name: ".text.tramp".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: tramp_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: tramp_code,
    });

    eb.add_stack_size(main_addr, 64);
    eb.add_stack_size(exc_addr, 96);
    eb.add_stack_size(eiint_addr, 80);
    eb.add_stack_size(bsp_halt_addr, 128);
    eb.add_stack_size(pure_halt_addr, 128);

    // .vectortable:
    //   slot 1 (SYSERR): jr tramp_addr (STT_NOTYPE -> _default_exception_handler)
    //   slot 3 (FETRAP): jr _default_exception_handler (direct)
    //   slot 4 (TRAP0):  jr bsp_unoverridden_halt (must be filtered out)
    let vt_addr = 0x0000_0000u32;
    let mut vt = vec![0u8; 32 * 16];
    vt[16..20].copy_from_slice(&encode_rh850_jr22(vt_addr + 16, tramp_addr));
    vt[3 * 16..3 * 16 + 4].copy_from_slice(&encode_rh850_jr22(vt_addr + 3 * 16, exc_addr));
    vt[4 * 16..4 * 16 + 4].copy_from_slice(&encode_rh850_jr22(vt_addr + 4 * 16, bsp_halt_addr));
    eb.add_raw_section(RawSection {
        name: ".vectortable".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: vt_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vt,
    });

    // .eiint_table: ch 7 -> _default_eiint_handler, ch 8 -> eiint_halt_stub (filtered).
    let mut eiint_tbl = vec![0u8; 16 * 4];
    eiint_tbl[7 * 4..8 * 4].copy_from_slice(&eiint_addr.to_le_bytes());
    eiint_tbl[8 * 4..9 * 4].copy_from_slice(&pure_halt_addr.to_le_bytes());
    eb.add_raw_section(RawSection {
        name: ".eiint_table".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC,
        sh_addr: 0x0000_0200,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: eiint_tbl,
    });

    let rep = analyze_elf_with_config(&eb.build(), &AnalyzerConfig::default()).unwrap();
    let trap_syms: Vec<&str> = rep.traps.iter().map(|t| t.symbol.as_str()).collect();
    assert_eq!(
        trap_syms,
        vec!["_default_exception_handler", "_default_exception_handler"],
        "overridden _default_exception_handler must be discovered both via trampoline and directly; halt stub must be filtered"
    );
    let isr_syms: Vec<&str> = rep.isrs.iter().map(|i| i.symbol.as_str()).collect();
    assert_eq!(
        isr_syms,
        vec!["_default_eiint_handler"],
        "overridden _default_eiint_handler must be discovered; halt stub must be filtered"
    );
    // Single-core total = rust_main(64) + _default_eiint_handler(80) + _default_exception_handler(96) = 240 B
    assert_eq!(rep.system_worst_stack_bytes, 64 + 80 + 96);
    assert!(rep.budget_passed());
}

#[test]
fn test_single_core_rh850_ccrh_entries_and_trap_stack_totals() {
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    eb.stack_sec_size = Some(128);

    // `aaa_helper` is alphabetically first so fallback would pick it if `_rust_main`/`_main` were missed.
    let helper_addr = eb.add_func("aaa_helper", &[0x7F, 0x00]);
    let ccrh_main_addr = eb.add_func("_rust_main", &[0x7F, 0x00]);
    let c_main_addr = eb.add_func("_main", &[0x7F, 0x00]);
    let trap_addr = eb.add_func("syserr_handler", &[0xE0, 0x07, 0x48, 0x01]); // eiret

    eb.add_stack_size(helper_addr, 16);
    eb.add_stack_size(ccrh_main_addr, 64);
    eb.add_stack_size(c_main_addr, 48);
    eb.add_stack_size(trap_addr, 80);

    let vt_addr = 0x0000_0000u32;
    let mut vt = vec![0u8; 32 * 16];
    vt[16..20].copy_from_slice(&encode_rh850_jr22(vt_addr + 16, trap_addr));
    eb.add_raw_section(RawSection {
        name: ".vectortable".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: vt_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vt,
    });

    let rep = analyze_elf_with_config(&eb.build(), &AnalyzerConfig::default()).unwrap();
    assert!(rep.cores.is_empty(), "expected single-core RH850 mode");
    let entry_names: Vec<&str> = rep.entries.iter().map(|e| e.entry.as_str()).collect();
    assert_eq!(entry_names, vec!["_main", "_rust_main"]);
    assert_eq!(rep.traps.len(), 1);
    assert_eq!(rep.traps[0].symbol, "syserr_handler");
    // Entry (64 B) + trap (80 B) = 144 B > 128 B budget.
    assert_eq!(rep.system_worst_stack_bytes, 144);
    assert_eq!(rep.system_worst_csa_frames, 0);
    assert!(!rep.budget_passed());

    let sarif = render_sarif(&rep, Some("single_rh850.elf"));
    assert!(sarif.contains("\"ruleId\": \"RUSTAUTO-STACK-005\""));
    assert!(
        sarif.contains("System stack budget exceeded (entries + trap handlers): 144 B > 128 B")
    );

    let csv = render_csv(&rep);
    let trap_row = csv
        .lines()
        .find(|l| l.starts_with("trap,syserr_handler,"))
        .expect("missing trap row");
    assert!(
        trap_row.ends_with(",pass,syserr_handler"),
        "trap_row={trap_row}"
    );
}

#[test]
fn test_unified_stack_csv_and_sarif_011_properties_and_core_id_validation() {
    // 1) Unified-stack CSV core_ustack has no separate budget / no false-fail contradiction,
    //    and SARIF RUSTAUTO-STACK-011 emits unified_stack and worst_total_stack_bytes properties.
    let mut eb = ElfBuilder::new(EM_V800);
    eb.text_base = 0x0000_2000;
    eb.stack_sec_size = Some(160);
    let pe0 = eb.add_func("rust_main", &[0x7F, 0x00]);
    let pe1 = eb.add_func("rust_main_pe1", &[0x7F, 0x00]);
    let isr = eb.add_func("isr_tick", &[0xE0, 0x07, 0x48, 0x01]);
    let trap = eb.add_func("trap_syserr", &[0xE0, 0x07, 0x48, 0x01]);
    eb.add_stack_size(pe0, 64);
    eb.add_stack_size(pe1, 32);
    eb.add_stack_size(isr, 80);
    eb.add_stack_size(trap, 48);

    let vt_addr = 0x0000_0000u32;
    let mut vt = vec![0u8; 32 * 16];
    vt[16..20].copy_from_slice(&encode_rh850_jr22(vt_addr + 16, trap));
    vt[16 * 16..16 * 16 + 4].copy_from_slice(&encode_rh850_jr22(vt_addr + 16 * 16, isr));
    eb.add_raw_section(RawSection {
        name: ".vectortable".to_string(),
        sh_type: SHT_PROGBITS,
        sh_flags: SHF_ALLOC | SHF_EXECINSTR,
        sh_addr: vt_addr,
        sh_link: 0,
        sh_info: 0,
        sh_entsize: 0,
        data: vt,
    });

    let rh850_elf = eb.build();
    let rep = analyze_elf_with_config(&rh850_elf, &AnalyzerConfig::default()).unwrap();
    // pe0: user(64) + isr(80) + trap(48) = 192 > 160 (fail)
    let csv = render_csv(&rep);
    let pe0_ustack = csv
        .lines()
        .find(|l| l.starts_with("core_ustack,pe0,"))
        .expect("missing core_ustack,pe0 row");
    assert!(
        pe0_ustack.contains(",64,0,,,,,,false,false,false,false,pass,rust_main"),
        "core_ustack for unified stack must not show a contradictory budget/fail: {pe0_ustack}"
    );
    let pe0_core = csv
        .lines()
        .find(|l| l.starts_with("core,pe0,"))
        .expect("missing core,pe0 row");
    assert!(
        pe0_core.contains(",192,0,,,160,,,false,false,false,false,fail,"),
        "core row must report combined 192 vs 160 fail: {pe0_core}"
    );

    let sarif = render_sarif(&rep, Some("rh850_unified.elf"));
    assert!(sarif.contains("\"unified_stack\": true"));
    assert!(sarif.contains("\"worst_total_stack_bytes\": 192"));
    assert!(sarif.contains("\"worst_isr_stack_bytes\": 80"));
    assert!(sarif.contains("\"worst_trap_stack_bytes\": 48"));
    assert!(sarif.contains("\"stack_budget_bytes\": 160"));

    // 2) Architecture-specific core-ID validation rejects >3 on RH850 and >5 on TriCore.
    let bad_rh850_cores = parse_config_json(r#"{"cores": {"pe4": {"max_ustack": 256}}}"#).unwrap();
    let err_rh850 = analyze_elf_with_config(&rh850_elf, &bad_rh850_cores).unwrap_err();
    assert!(
        err_rh850.contains("out of range for rh850: expected 0..=3"),
        "unexpected RH850 core-ID error: {err_rh850}"
    );
    let bad_rh850_isr = parse_config_json(r#"{"isr_cores": {"isr_tick": "pe5"}}"#).unwrap();
    let err_rh850_isr = analyze_elf_with_config(&rh850_elf, &bad_rh850_isr).unwrap_err();
    assert!(
        err_rh850_isr.contains("out of range for rh850: expected 0..=3"),
        "unexpected RH850 isr_cores error: {err_rh850_isr}"
    );

    let mut tc_eb = ElfBuilder::new(EM_TRICORE);
    tc_eb.add_func("rust_main", &[0x00, 0x90]);
    let tc_elf = tc_eb.build();
    let bad_tc_cores = parse_config_json(r#"{"cores": {"cpu6": {"max_ustack": 256}}}"#).unwrap();
    let err_tc = analyze_elf_with_config(&tc_elf, &bad_tc_cores).unwrap_err();
    assert!(
        err_tc.contains("out of range for tricore: expected 0..=5"),
        "unexpected TriCore core-ID error: {err_tc}"
    );

    // RH850 vector section suffix bounds: pe3 valid, pe4 ignored.
    assert!(parse_rh850_vector_section_kind(".vectortable_pe3").is_some());
    assert!(parse_rh850_vector_section_kind(".vectortable_pe4").is_none());
    assert!(parse_rh850_vector_section_kind(".eiint_table_pe4").is_none());
}

#[test]
fn test_rh850_vector_slot_stops_scanning_on_eiret_and_feret() {
    let slot_addr = 0x0000_0010u32;
    let target = 0x0000_2000u32;
    let trailing_jr = encode_rh850_jr22(slot_addr + 4, target);

    // Slot containing `eiret` (0x07E0, 0x0148) followed by unreachable `jr target`.
    let mut slot_eiret = [0u8; 16];
    slot_eiret[0..2].copy_from_slice(&0x07E0u16.to_le_bytes());
    slot_eiret[2..4].copy_from_slice(&0x0148u16.to_le_bytes());
    slot_eiret[4..8].copy_from_slice(&trailing_jr);
    assert_eq!(
        decode::decode_rh850_vector_slot(&slot_eiret, slot_addr),
        None
    );

    // Slot containing `feret` (0x07E0, 0x014A) followed by unreachable `jr target`.
    let mut slot_feret = [0u8; 16];
    slot_feret[0..2].copy_from_slice(&0x07E0u16.to_le_bytes());
    slot_feret[2..4].copy_from_slice(&0x014Au16.to_le_bytes());
    slot_feret[4..8].copy_from_slice(&trailing_jr);
    assert_eq!(
        decode::decode_rh850_vector_slot(&slot_feret, slot_addr),
        None
    );
}
