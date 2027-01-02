use rustauto_elf::test_support::{
    Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, STB_GLOBAL, SectionSpec, SymbolSpec,
};
use rustauto_elf::{
    DWARF_TOMBSTONE_ADDR, DwarfDebugInfo, EM_TRICORE, ET_EXEC, MemoryRegion, analyze_elf32_memory,
};

const SHF_WRITE: u32 = 0x1;
const SHF_EXECINSTR: u32 = 0x4;
const STB_LOCAL: u8 = 0;
const STB_WEAK: u8 = 2;
const STT_OBJECT: u8 = 1;
const STT_FUNC: u8 = 2;
const STT_FILE: u8 = 4;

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

fn push_abbrev(buf: &mut Vec<u8>, code: u64, tag: u64, has_children: bool, attrs: &[(u64, u64)]) {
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

fn build_elf_with_dwarf_cus() -> Vec<u8> {
    // DWARF constants
    const DW_TAG_COMPILE_UNIT: u64 = 0x11;
    const DW_TAG_SUBPROGRAM: u64 = 0x2e;
    const DW_TAG_VARIABLE: u64 = 0x34;
    const DW_AT_LOCATION: u64 = 0x02;
    const DW_AT_NAME: u64 = 0x03;
    const DW_AT_LOW_PC: u64 = 0x11;
    const DW_AT_HIGH_PC: u64 = 0x12;
    const DW_AT_COMP_DIR: u64 = 0x1b;
    const DW_AT_RANGES: u64 = 0x55;
    const DW_AT_LINKAGE_NAME: u64 = 0x6e;
    const DW_FORM_ADDR: u64 = 0x01;
    const DW_FORM_DATA4: u64 = 0x06;
    const DW_FORM_STRING: u64 = 0x08;
    const DW_FORM_SEC_OFFSET: u64 = 0x17;
    const DW_FORM_EXPRLOC: u64 = 0x18;
    const DW_OP_ADDR: u8 = 0x03;

    // Abbrev table:
    // 1: CU with name, comp_dir, low_pc (addr), high_pc (data4 length)
    // 2: subprogram with name, linkage_name, low_pc, high_pc (data4 length)
    // 3: variable with name, linkage_name, location (exprloc)
    // 4: CU with name, ranges (sec_offset)
    let mut abbrev = Vec::new();
    push_abbrev(
        &mut abbrev,
        1,
        DW_TAG_COMPILE_UNIT,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRING),
            (DW_AT_COMP_DIR, DW_FORM_STRING),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA4),
        ],
    );
    push_abbrev(
        &mut abbrev,
        2,
        DW_TAG_SUBPROGRAM,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRING),
            (DW_AT_LINKAGE_NAME, DW_FORM_STRING),
            (DW_AT_LOW_PC, DW_FORM_ADDR),
            (DW_AT_HIGH_PC, DW_FORM_DATA4),
        ],
    );
    push_abbrev(
        &mut abbrev,
        3,
        DW_TAG_VARIABLE,
        false,
        &[
            (DW_AT_NAME, DW_FORM_STRING),
            (DW_AT_LINKAGE_NAME, DW_FORM_STRING),
            (DW_AT_LOCATION, DW_FORM_EXPRLOC),
        ],
    );
    push_abbrev(
        &mut abbrev,
        4,
        DW_TAG_COMPILE_UNIT,
        true,
        &[
            (DW_AT_NAME, DW_FORM_STRING),
            (DW_AT_RANGES, DW_FORM_SEC_OFFSET),
        ],
    );
    abbrev.push(0); // end of abbrev table

    // .debug_ranges for CU2: [0x8000_0200, 0x8000_0300)
    let mut debug_ranges = Vec::new();
    debug_ranges.extend_from_slice(&0x8000_0200u32.to_le_bytes());
    debug_ranges.extend_from_slice(&0x8000_0300u32.to_le_bytes());
    debug_ranges.extend_from_slice(&0u32.to_le_bytes());
    debug_ranges.extend_from_slice(&0u32.to_le_bytes());

    let mut debug_info = Vec::new();

    // --- CU 1 (DWARF v4): src/motor.rs in /workspace/ecu ---
    let mut cu1_body = Vec::new();
    cu1_body.extend_from_slice(&4u16.to_le_bytes()); // version 4
    cu1_body.extend_from_slice(&0u32.to_le_bytes()); // abbrev_offset
    cu1_body.push(4); // address_size
    // CU1 DIE (abbrev 1)
    push_uleb(&mut cu1_body, 1);
    cu1_body.extend_from_slice(b"src/motor.rs\0");
    cu1_body.extend_from_slice(b"/workspace/ecu\0");
    cu1_body.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    cu1_body.extend_from_slice(&0x100u32.to_le_bytes());
    // Subprogram: global Rust v0 symbol
    push_uleb(&mut cu1_body, 2);
    cu1_body.extend_from_slice(b"step\0");
    cu1_body.extend_from_slice(b"_RNvCs1234_7ecu_app4step\0");
    cu1_body.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    cu1_body.extend_from_slice(&0x40u32.to_le_bytes());
    // Subprogram: dead tombstone (must be ignored)
    push_uleb(&mut cu1_body, 2);
    cu1_body.extend_from_slice(b"dead_fn\0");
    cu1_body.extend_from_slice(b"dead_fn\0");
    cu1_body.extend_from_slice(&DWARF_TOMBSTONE_ADDR.to_le_bytes());
    cu1_body.extend_from_slice(&0x10u32.to_le_bytes());
    // Variable: global object in DSPR0
    push_uleb(&mut cu1_body, 3);
    cu1_body.extend_from_slice(b"g_motor_state\0");
    cu1_body.extend_from_slice(b"g_motor_state\0");
    cu1_body.push(5); // exprloc len
    cu1_body.push(DW_OP_ADDR);
    cu1_body.extend_from_slice(&0x7000_0000u32.to_le_bytes());
    cu1_body.push(0); // end CU1 children

    debug_info.extend_from_slice(&(cu1_body.len() as u32).to_le_bytes());
    debug_info.extend_from_slice(&cu1_body);

    // --- CU 2 (DWARF v4): drivers/can.cpp with .debug_ranges ---
    let mut cu2_body = Vec::new();
    cu2_body.extend_from_slice(&4u16.to_le_bytes());
    cu2_body.extend_from_slice(&0u32.to_le_bytes());
    cu2_body.push(4);
    push_uleb(&mut cu2_body, 4);
    cu2_body.extend_from_slice(b"drivers/can.cpp\0");
    cu2_body.extend_from_slice(&0u32.to_le_bytes()); // ranges offset 0
    cu2_body.push(0); // end CU2 children

    debug_info.extend_from_slice(&(cu2_body.len() as u32).to_le_bytes());
    debug_info.extend_from_slice(&cu2_body);

    let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    builder.entry(0x8000_0000);
    let text_idx = builder.add_text_section(
        ".text",
        0x8000_0000,
        SHF_ALLOC | SHF_EXECINSTR,
        &[0u8; 0x300],
    );
    let data_idx =
        builder.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &[0u8; 0x40]);
    builder.add_section(SectionSpec::progbits(".debug_info", &debug_info));
    builder.add_section(SectionSpec::progbits(".debug_abbrev", &abbrev));
    builder.add_section(SectionSpec::progbits(".debug_ranges", &debug_ranges));

    builder.add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0u8; 0x300]));
    builder.add_phdr(ProgramHeaderSpec::load_bytes(0x7000_0000, &[0u8; 0x40]));

    // Local symbol with STT_FILE (should preserve STT_FILE)
    builder.add_symbol(SymbolSpec::typed(
        "local_helper.c",
        0,
        0,
        (STB_LOCAL << 4) | STT_FILE,
        0xfff1, // SHN_ABS
    ));
    builder.add_symbol(SymbolSpec::typed(
        "local_helper",
        0x8000_0080,
        0x20,
        (STB_LOCAL << 4) | STT_FUNC,
        text_idx,
    ));
    // Global Rust v0 symbol resolved via DWARF linkage name
    builder.add_symbol(SymbolSpec::typed(
        "_RNvCs1234_7ecu_app4step",
        0x8000_0000,
        0x40,
        (STB_GLOBAL << 4) | STT_FUNC,
        text_idx,
    ));
    // Weak C++ symbol resolved via DWARF .debug_ranges address range
    builder.add_symbol(SymbolSpec::typed(
        "_ZN3can4sendEj",
        0x8000_0220,
        0x30,
        (STB_WEAK << 4) | STT_FUNC,
        text_idx,
    ));
    // Global variable resolved via DWARF variable DIE
    builder.add_symbol(SymbolSpec::typed(
        "g_motor_state",
        0x7000_0000,
        0x20,
        (STB_GLOBAL << 4) | STT_OBJECT,
        data_idx,
    ));

    builder.build()
}

#[test]
fn global_and_weak_symbols_resolve_to_dwarf_compile_units_while_local_keeps_stt_file() {
    let elf = build_elf_with_dwarf_cus();

    let dwarf = DwarfDebugInfo::parse_elf32(&elf).expect("parse DWARF");
    assert!(dwarf.has_debug_info());
    assert_eq!(dwarf.compile_units().len(), 2);
    assert_eq!(
        dwarf.lookup_compile_unit("_RNvCs1234_7ecu_app4step", 0x8000_0000),
        Some("/workspace/ecu/src/motor.rs")
    );
    assert_eq!(
        dwarf.lookup_compile_unit("_ZN3can4sendEj", 0x8000_0220),
        Some("drivers/can.cpp")
    );
    assert_eq!(
        dwarf.lookup_compile_unit("dead_fn", DWARF_TOMBSTONE_ADDR),
        None
    );

    let regions = vec![
        MemoryRegion {
            name: "PFLASH0".to_string(),
            origin: 0x8000_0000,
            length: 0x10_0000,
            attributes: "rx".to_string(),
        },
        MemoryRegion {
            name: "DSPR0".to_string(),
            origin: 0x7000_0000,
            length: 0x1_0000,
            attributes: "rw".to_string(),
        },
    ];

    let report = analyze_elf32_memory(&elf, &regions).expect("analyze memory");
    assert!(report.has_debug_info);
    assert!(report.has_symtab);

    let pflash = &report.regions[0];
    let step = pflash
        .symbols
        .iter()
        .find(|s| s.name == "_RNvCs1234_7ecu_app4step")
        .expect("step symbol");
    assert_eq!(step.demangled_name.as_deref(), Some("ecu_app::step"));
    assert_eq!(step.crate_name.as_deref(), Some("ecu_app"));
    assert_eq!(step.file.as_deref(), Some("/workspace/ecu/src/motor.rs"));

    let can_send = pflash
        .symbols
        .iter()
        .find(|s| s.name == "_ZN3can4sendEj")
        .expect("can send weak symbol");
    assert_eq!(
        can_send.demangled_name.as_deref(),
        Some("can::send(unsigned int)")
    );
    assert_eq!(can_send.crate_name, None);
    assert_eq!(can_send.file.as_deref(), Some("drivers/can.cpp"));

    let local = pflash
        .symbols
        .iter()
        .find(|s| s.name == "local_helper")
        .expect("local symbol");
    assert_eq!(local.file.as_deref(), Some("local_helper.c"));

    let dspr = &report.regions[1];
    let motor_var = dspr
        .symbols
        .iter()
        .find(|s| s.name == "g_motor_state")
        .expect("global variable");
    assert_eq!(
        motor_var.file.as_deref(),
        Some("/workspace/ecu/src/motor.rs")
    );
}

#[test]
fn missing_or_malformed_dwarf_degrades_gracefully() {
    let mut builder = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    builder.entry(0x8000_0000);
    let text_idx = builder.add_text_section(
        ".text",
        0x8000_0000,
        SHF_ALLOC | SHF_EXECINSTR,
        &[0u8; 0x40],
    );
    // Truncated .debug_info without .debug_abbrev
    builder.add_section(SectionSpec::progbits(".debug_info", &[0xde, 0xad]));
    builder.add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &[0u8; 0x40]));
    builder.add_symbol(SymbolSpec::typed(
        "_RNvCs1234_7ecu_app4step",
        0x8000_0000,
        0x40,
        (STB_GLOBAL << 4) | STT_FUNC,
        text_idx,
    ));
    let elf = builder.build();

    let regions = vec![MemoryRegion {
        name: "PFLASH0".to_string(),
        origin: 0x8000_0000,
        length: 0x10_0000,
        attributes: "rx".to_string(),
    }];

    let report = analyze_elf32_memory(&elf, &regions).expect("graceful fallback");
    assert!(!report.has_debug_info);
    let sym = &report.regions[0].symbols[0];
    assert_eq!(sym.demangled_name.as_deref(), Some("ecu_app::step"));
    assert_eq!(sym.crate_name.as_deref(), Some("ecu_app"));
    assert_eq!(sym.file, None);
}
