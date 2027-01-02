use rustauto_elf::test_support::{
    Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, SHN_ABS, SectionSpec, SegmentPayload, SymbolSpec,
};
use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, PF_R, PF_W, PF_X, PT_LOAD, SHF_EXECINSTR, SHF_WRITE, STB_GLOBAL,
    STB_LOCAL, STB_WEAK, STT_FILE, STT_FUNC, STT_OBJECT,
};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_rustauto-size");

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn make_load_phdr(
    vaddr: u32,
    paddr: u32,
    data: &[u8],
    memsz: u32,
    flags: u32,
) -> ProgramHeaderSpec {
    ProgramHeaderSpec {
        p_type: PT_LOAD,
        p_offset: None,
        p_vaddr: vaddr,
        p_paddr: paddr,
        p_filesz: data.len() as u32,
        p_memsz: memsz,
        p_flags: flags,
        p_align: 4,
        payload: SegmentPayload::Bytes(data.to_vec()),
    }
}

fn build_tricore_tc3xx_fixture() -> Vec<u8> {
    let text = vec![0x00u8; 8192];
    let data = vec![0x11u8; 512];
    let pspr = vec![0x22u8; 256];

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &text,
        8192,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7010_0000,
        0x8000_2000,
        &pspr,
        256,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7000_0000,
        0x8000_2100,
        &data,
        512,
        PF_R | PF_W,
    ));

    b.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    let mut pspr_sec = SectionSpec::progbits(".pspr_code", &pspr);
    pspr_sec.sh_flags = SHF_ALLOC | SHF_EXECINSTR;
    pspr_sec.sh_addr = 0x7010_0000;
    b.add_section(pspr_sec);

    let mut data_sec = SectionSpec::progbits(".data", &data);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = 0x7000_0000;
    b.add_section(data_sec);

    b.add_section(SectionSpec::nobits(
        ".bss",
        SHF_ALLOC | SHF_WRITE,
        0x7000_0200,
        2048,
    ));
    b.add_section(SectionSpec::nobits(
        ".dlmu0_buf",
        SHF_ALLOC | SHF_WRITE,
        0xB000_0000,
        4096,
    ));
    b.build()
}

fn build_tricore_tc4xx_fixture() -> Vec<u8> {
    let text = vec![0x00u8; 4096];
    let data = vec![0x33u8; 1024];

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &text,
        4096,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7000_0000,
        0x8000_1000,
        &data,
        1024,
        PF_R | PF_W,
    ));

    b.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    let mut data_sec = SectionSpec::progbits(".data", &data);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = 0x7000_0000;
    b.add_section(data_sec);
    b.build()
}

fn build_rh850_u2x_fixture() -> Vec<u8> {
    let text = vec![0x00u8; 4096];
    let data = vec![0x44u8; 512];
    let opbt = vec![0xFFu8; 32];

    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000);
    b.add_phdr(make_load_phdr(
        0x0000_0000,
        0x0000_0000,
        &text,
        4096,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0xFDE0_0000,
        0x0000_1000,
        &data,
        512,
        PF_R | PF_W,
    ));
    b.add_phdr(make_load_phdr(0xFF32_0080, 0xFF32_0080, &opbt, 32, PF_R));

    b.add_text(0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    let mut data_sec = SectionSpec::progbits(".data", &data);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = 0xFDE0_0000;
    b.add_section(data_sec);

    let mut opbt_sec = SectionSpec::progbits(".opbt", &opbt);
    opbt_sec.sh_flags = SHF_ALLOC;
    opbt_sec.sh_addr = 0xFF32_0080;
    b.add_section(opbt_sec);

    b.add_section(SectionSpec::nobits(
        ".shared_bss",
        SHF_ALLOC | SHF_WRITE,
        0xFE00_0000,
        8192,
    ));
    b.build()
}

#[test]
fn help_version_and_invalid_args_exit_codes() {
    let help = Command::new(BIN).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: rustauto-size"));

    let ver = Command::new(BIN).arg("--version").output().unwrap();
    assert_eq!(ver.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-size "));

    let bad = Command::new(BIN)
        .arg("--nonexistent-flag")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn tricore_tc3xx_script_report_sections_and_budgets() {
    let td = PrivateTempDir::new("rustauto-size-tc3xx").unwrap();
    let elf_path = td.path().join("tc3xx.elf");
    fs::write(&elf_path, build_tricore_tc3xx_fixture()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    let out = Command::new(BIN)
        .arg(&elf_path)
        .arg("--script")
        .arg(&script)
        .arg("--sections")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for region in [
        "PFLASH0", "DSPR0", "DSPR5", "PSPR0", "PSPR5", "DLMU0", "DLMU5",
    ] {
        assert!(stdout.contains(region), "missing {region} in:\n{stdout}");
    }
    // PFLASH0: 8192 (.text) + 256 (.pspr_code LMA) + 512 (.data LMA) = 8960
    assert!(
        stdout.contains("8960"),
        "expected PFLASH0=8960 in:\n{stdout}"
    );
    // DSPR0: 512 (.data VMA) + 2048 (.bss) = 2560
    assert!(stdout.contains("2560"), "expected DSPR0=2560 in:\n{stdout}");
    assert!(
        stdout.contains("[LMA] .data"),
        "expected LMA breakdown in:\n{stdout}"
    );
    assert!(
        stdout.contains("[VMA] .data"),
        "expected VMA breakdown in:\n{stdout}"
    );

    // Budget breach via --max-usage bytes
    let breach = Command::new(BIN)
        .arg(&elf_path)
        .arg("--script")
        .arg(&script)
        .arg("--max-usage")
        .arg("PFLASH0:4096")
        .output()
        .unwrap();
    assert_eq!(breach.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&breach.stderr).contains("PFLASH0"));

    // Budget breach via --budget JSON
    let budget_path = td.path().join("budget.json");
    fs::write(
        &budget_path,
        r#"{"regions": {"DSPR0": {"max_percent": 0.5}}}"#,
    )
    .unwrap();
    let json_breach = Command::new(BIN)
        .arg(&elf_path)
        .arg("--script")
        .arg(&script)
        .arg("--budget")
        .arg(&budget_path)
        .output()
        .unwrap();
    assert_eq!(json_breach.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&json_breach.stderr).contains("DSPR0"));
}

#[test]
fn tricore_tc4xx_profile_fallback_and_deterministic_json_csv() {
    let td = PrivateTempDir::new("rustauto-size-tc4xx").unwrap();
    let elf_path = td.path().join("tc4xx.elf");
    fs::write(&elf_path, build_tricore_tc4xx_fixture()).unwrap();

    let run1 = Command::new(BIN)
        .arg(&elf_path)
        .arg("--profile")
        .arg("tricore-tc4xx")
        .arg("--json")
        .output()
        .unwrap();
    let run2 = Command::new(BIN)
        .arg(&elf_path)
        .arg("--profile")
        .arg("tricore-tc4xx")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(run1.status.code(), Some(0));
    assert_eq!(
        run1.stdout, run2.stdout,
        "JSON output must be byte-identical"
    );
    let json_text = String::from_utf8_lossy(&run1.stdout);
    assert!(json_text.contains("\"PFLASH00\""), "{json_text}");
    assert!(json_text.contains("\"used_bytes\": 5120"), "{json_text}");

    let csv1 = Command::new(BIN)
        .arg(&elf_path)
        .arg("--profile")
        .arg("tricore-tc4xx")
        .arg("--csv")
        .output()
        .unwrap();
    let csv2 = Command::new(BIN)
        .arg(&elf_path)
        .arg("--profile")
        .arg("tricore-tc4xx")
        .arg("--csv")
        .output()
        .unwrap();
    assert_eq!(csv1.status.code(), Some(0));
    assert_eq!(
        csv1.stdout, csv2.stdout,
        "CSV output must be byte-identical"
    );
    assert!(String::from_utf8_lossy(&csv1.stdout).contains("PFLASH00,rx,0x80000000,5120,2097152"));
}

#[test]
fn rh850_u2x_script_report_counts_data_lma_in_cflash_and_vma_in_local_ram() {
    let td = PrivateTempDir::new("rustauto-size-rh850").unwrap();
    let elf_path = td.path().join("rh850.elf");
    fs::write(&elf_path, build_rh850_u2x_fixture()).unwrap();
    let script = repo_root().join("bsp/rh850-u2x/memory.x");

    let out = Command::new(BIN)
        .arg(&elf_path)
        .arg("--script")
        .arg(&script)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json = String::from_utf8_lossy(&out.stdout);
    for region in ["CFLASH", "OPBT_AREA", "LOCAL_RAM", "CLUSTER_RAM"] {
        assert!(json.contains(region), "missing {region} in:\n{json}");
    }
    // CFLASH: 4096 (.text) + 512 (.data LMA) = 4608
    assert!(json.contains("\"used_bytes\": 4608"), "{json}");
    // LOCAL_RAM: 512 (.data VMA)
    assert!(json.contains("\"used_bytes\": 512"), "{json}");
    // OPBT_AREA: 32
    assert!(json.contains("\"used_bytes\": 32"), "{json}");
    // CLUSTER_RAM: 8192
    assert!(json.contains("\"used_bytes\": 8192"), "{json}");
}

#[test]
fn csv_out_neutralizes_formula_prefixed_section_names() {
    let td = PrivateTempDir::new("rustauto-size-csv-formula").unwrap();
    let elf_path = td.path().join("formula.elf");
    let script_path = td.path().join("memory.ld");
    let csv_path = td.path().join("size.csv");

    let payload = vec![0xAAu8; 16];
    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &payload,
        16,
        PF_R | PF_X,
    ));
    let mut formula_sec = SectionSpec::progbits("=1+1", &payload);
    formula_sec.sh_flags = SHF_ALLOC | SHF_EXECINSTR;
    formula_sec.sh_addr = 0x8000_0000;
    b.add_section(formula_sec);
    fs::write(&elf_path, b.build()).unwrap();

    fs::write(
        &script_path,
        "MEMORY {\n  FLASH (rx) : ORIGIN = 0x80000000, LENGTH = 64K\n}\n",
    )
    .unwrap();

    let out = Command::new(BIN)
        .arg(&elf_path)
        .arg("--script")
        .arg(&script_path)
        .arg("--sections")
        .arg("--csv-out")
        .arg(&csv_path)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let csv = fs::read_to_string(&csv_path).unwrap();
    assert!(
        csv.contains("FLASH,'=1+1,VMA,0x80000000,0x80000000,16\n"),
        "expected neutralized section cell in CSV:\n{csv}"
    );
}

fn build_tricore_symbols_v1() -> Vec<u8> {
    let text = vec![0x00u8; 4096];
    let data = vec![0x11u8; 256];

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &text,
        4096,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7000_0000,
        0x8000_1000,
        &data,
        256,
        PF_R | PF_W,
    ));

    let text_shndx = b.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    // With symtab: 0=NULL, 1=.text, 2=.symtab, 3=.strtab, 4=.shstrtab, 5=.data, 6=.bss
    let mut data_sec = SectionSpec::progbits(".data", &data);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = 0x7000_0000;
    b.add_section(data_sec);
    b.add_section(SectionSpec::nobits(
        ".bss",
        SHF_ALLOC | SHF_WRITE,
        0x7000_0100,
        512,
    ));

    b.add_symbol(SymbolSpec::typed(
        "motor.c",
        0,
        0,
        (STB_LOCAL << 4) | STT_FILE,
        SHN_ABS,
    ));
    b.add_symbol(SymbolSpec::typed(
        "pid_calc",
        0x8000_0000,
        512,
        (STB_LOCAL << 4) | STT_FUNC,
        text_shndx,
    ));
    b.add_func_symbol("main", 0x8000_0200, 1024, text_shndx);
    b.add_symbol(SymbolSpec::typed(
        "main_weak_alias",
        0x8000_0200,
        1024,
        (STB_WEAK << 4) | STT_FUNC,
        text_shndx,
    ));
    b.add_func_symbol("legacy_helper", 0x8000_0600, 256, text_shndx);
    b.add_symbol(SymbolSpec::typed(
        "g_lut",
        0x7000_0000,
        256,
        (STB_GLOBAL << 4) | STT_OBJECT,
        5,
    ));
    b.add_symbol(SymbolSpec::typed(
        "g_state",
        0x7000_0100,
        512,
        (STB_GLOBAL << 4) | STT_OBJECT,
        6,
    ));
    b.build()
}

fn build_tricore_symbols_v2() -> Vec<u8> {
    let text = vec![0x00u8; 6144];
    let data = vec![0x22u8; 512];

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &text,
        6144,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7000_0000,
        0x8000_1800,
        &data,
        512,
        PF_R | PF_W,
    ));

    let text_shndx = b.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    let mut data_sec = SectionSpec::progbits(".data", &data);
    data_sec.sh_flags = SHF_ALLOC | SHF_WRITE;
    data_sec.sh_addr = 0x7000_0000;
    b.add_section(data_sec);
    b.add_section(SectionSpec::nobits(
        ".bss",
        SHF_ALLOC | SHF_WRITE,
        0x7000_0200,
        256,
    ));

    b.add_symbol(SymbolSpec::typed(
        "motor.c",
        0,
        0,
        (STB_LOCAL << 4) | STT_FILE,
        SHN_ABS,
    ));
    // pid_calc shrunk: 512 -> 384 (-128)
    b.add_symbol(SymbolSpec::typed(
        "pid_calc",
        0x8000_0000,
        384,
        (STB_LOCAL << 4) | STT_FUNC,
        text_shndx,
    ));
    // main grown: 1024 -> 2048 (+1024)
    b.add_func_symbol("main", 0x8000_0200, 2048, text_shndx);
    // legacy_helper removed (-256), diag_handler added (+768)
    b.add_func_symbol("diag_handler", 0x8000_0A00, 768, text_shndx);
    // g_lut grown: 256 -> 512 (+256 in both DSPR0 VMA and PFLASH0 LMA)
    b.add_symbol(SymbolSpec::typed(
        "g_lut",
        0x7000_0000,
        512,
        (STB_GLOBAL << 4) | STT_OBJECT,
        5,
    ));
    // g_state shrunk: 512 -> 256 (-256 in DSPR0)
    b.add_symbol(SymbolSpec::typed(
        "g_state",
        0x7000_0200,
        256,
        (STB_GLOBAL << 4) | STT_OBJECT,
        6,
    ));
    b.build()
}

fn build_rh850_with_symbols() -> Vec<u8> {
    let text = vec![0x00u8; 2048];
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000);
    b.add_phdr(make_load_phdr(
        0x0000_0000,
        0x0000_0000,
        &text,
        2048,
        PF_R | PF_X,
    ));
    let text_shndx = b.add_text(0x0000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    b.add_func_symbol("rh850_init", 0x0000_0000, 512, text_shndx);
    b.add_func_symbol("rh850_step", 0x0000_0200, 1024, text_shndx);
    b.build()
}

#[test]
fn symbols_flag_reports_grouped_symbols_with_top_and_region_for_tricore_and_rh850() {
    let td = PrivateTempDir::new("rustauto-size-syms").unwrap();
    let tc_elf = td.path().join("tc_v1.elf");
    let rh_elf = td.path().join("rh.elf");
    fs::write(&tc_elf, build_tricore_symbols_v1()).unwrap();
    fs::write(&rh_elf, build_rh850_with_symbols()).unwrap();
    let tc_script = repo_root().join("bsp/tricore-tc3xx/memory.x");
    let rh_script = repo_root().join("bsp/rh850-u2x/memory.x");

    let out = Command::new(BIN)
        .args([
            tc_elf.to_str().unwrap(),
            "--script",
            tc_script.to_str().unwrap(),
            "--symbols",
            "--region",
            "PFLASH0",
            "--top",
            "2",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("Symbols (grouped by region):"), "{stdout}");
    assert!(
        stdout.contains("PFLASH0 (showing top 2 of 4 symbol(s)):"),
        "{stdout}"
    );
    assert!(stdout.contains("main"), "{stdout}");
    assert!(stdout.contains("[aliases: main_weak_alias]"), "{stdout}");
    assert!(stdout.contains("pid_calc"), "{stdout}");
    assert!(stdout.contains("(motor.c)"), "{stdout}");
    // DSPR0 filtered out by --region PFLASH0
    assert!(!stdout.contains("DSPR0"), "{stdout}");

    // RH850 CSV with --symbols
    let rh_csv = Command::new(BIN)
        .args([
            rh_elf.to_str().unwrap(),
            "--script",
            rh_script.to_str().unwrap(),
            "--symbols",
            "--csv",
        ])
        .output()
        .unwrap();
    assert_eq!(rh_csv.status.code(), Some(0));
    let csv = String::from_utf8_lossy(&rh_csv.stdout);
    assert!(
        csv.starts_with("region,section,placement,kind,symbol,file,addr,size_bytes\n"),
        "{csv}"
    );
    assert!(
        csv.contains("CFLASH,.text,VMA,FUNC,rh850_step,,0x00000200,1024"),
        "{csv}"
    );
    assert!(
        csv.contains("CFLASH,.text,VMA,FUNC,rh850_init,,0x00000000,512"),
        "{csv}"
    );
}

#[test]
fn baseline_and_diff_modes_work_for_elf_and_json_snapshots_deterministically() {
    let td = PrivateTempDir::new("rustauto-size-diff").unwrap();
    let v1 = td.path().join("v1.elf");
    let v2 = td.path().join("v2.elf");
    let v1_json = td.path().join("v1.json");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(&v2, build_tricore_symbols_v2()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    // Save v1 JSON snapshot with sections + symbols
    let snap = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--sections",
            "--symbols",
            "--json-out",
            v1_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(snap.status.code(), Some(0));

    // 1. `diff <old.elf> <new.elf>` table, JSON, CSV
    let d1 = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        d1.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&d1.stderr)
    );
    let table = String::from_utf8_lossy(&d1.stdout);
    assert!(table.contains("rustauto-size diff: tricore"), "{table}");
    assert!(
        table.contains("+2304"),
        "expected PFLASH0 delta +2304 in:\n{table}"
    );
    assert!(table.contains("main") && table.contains("grown"), "{table}");
    assert!(
        table.contains("diag_handler") && table.contains("added"),
        "{table}"
    );
    assert!(
        table.contains("legacy_helper") && table.contains("removed"),
        "{table}"
    );
    assert!(
        table.contains("pid_calc") && table.contains("shrunk"),
        "{table}"
    );

    // 2. `--baseline <old.elf> --symbols --json` deterministic across runs
    let j1 = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--json",
        ])
        .output()
        .unwrap();
    let j2 = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(j1.status.code(), Some(0));
    assert_eq!(j1.stdout, j2.stdout, "diff JSON must be byte-identical");
    let json_s = String::from_utf8_lossy(&j1.stdout);
    assert!(json_s.contains("\"mode\": \"diff\""), "{json_s}");
    assert!(json_s.contains("\"delta_bytes\": 2304"), "{json_s}");
    assert!(json_s.contains("\"diag_handler\""), "{json_s}");

    // 3. `--baseline <old.json> --symbols --csv` matches ELF baseline deltas
    let c_elf = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--csv",
        ])
        .output()
        .unwrap();
    let c_json = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1_json.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--csv",
        ])
        .output()
        .unwrap();
    assert_eq!(c_elf.status.code(), Some(0));
    assert_eq!(c_json.status.code(), Some(0));
    assert_eq!(
        c_elf.stdout, c_json.stdout,
        "JSON baseline CSV diff must match ELF baseline CSV diff"
    );
}

#[test]
fn max_delta_cli_and_budget_json_gate_growth_with_exit_codes() {
    let td = PrivateTempDir::new("rustauto-size-delta-gate").unwrap();
    let v1 = td.path().join("v1.elf");
    let v2 = td.path().join("v2.elf");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(&v2, build_tricore_symbols_v2()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    // PFLASH0 grew from 4352 B to 6656 B (+2304 B, +52.94%).
    // Within 4K limit -> exit 0
    let pass = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--max-delta",
            "PFLASH0:4K",
        ])
        .output()
        .unwrap();
    assert_eq!(
        pass.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&pass.stderr)
    );

    // Exceeds 1K limit -> exit 1
    let fail_bytes = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--max-delta",
            "PFLASH0:1K",
        ])
        .output()
        .unwrap();
    assert_eq!(fail_bytes.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fail_bytes.stderr).contains("PFLASH0"));

    // Exceeds 10% limit via --budget JSON -> exit 1
    let budget = td.path().join("delta_budget.json");
    fs::write(
        &budget,
        r#"{"regions": {"PFLASH0": {"max_delta_percent": 10.0}}}"#,
    )
    .unwrap();
    let fail_pct = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--budget",
            budget.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(fail_pct.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&fail_pct.stderr).contains("percentage delta budget"));
}

#[test]
fn stripped_elf_warns_and_falls_back_gracefully() {
    let td = PrivateTempDir::new("rustauto-size-stripped").unwrap();
    let stripped = td.path().join("stripped.elf");
    fs::write(&stripped, build_tricore_tc3xx_fixture()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    let single = Command::new(BIN)
        .args([
            stripped.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--sections",
        ])
        .output()
        .unwrap();
    assert_eq!(single.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&single.stderr).contains("no .symtab"),
        "expected stripped warning in stderr: {}",
        String::from_utf8_lossy(&single.stderr)
    );
    assert!(String::from_utf8_lossy(&single.stdout).contains("PFLASH0"));

    let diff_out = Command::new(BIN)
        .args([
            "diff",
            stripped.to_str().unwrap(),
            stripped.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(diff_out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&diff_out.stderr).contains("no .symtab"));
    assert!(String::from_utf8_lossy(&diff_out.stdout).contains("rustauto-size diff"));
}

#[test]
fn budget_manifest_delta_limits_fail_closed_without_baseline() {
    let td = PrivateTempDir::new("rustauto-size-delta-no-base").unwrap();
    let v1 = td.path().join("v1.elf");
    let budget = td.path().join("budget.json");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(
        &budget,
        r#"{
            "regions": {
                "PFLASH0": { "max_bytes": 2097152, "max_delta_bytes": "4K" },
                "DSPR0": { "max_delta_percent": 5.0 }
            }
        }"#,
    )
    .unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    let out = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--budget",
            budget.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stderr.contains("PFLASH0")
            && stderr.contains("max_delta_bytes")
            && stderr.contains("--baseline"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("DSPR0") && stderr.contains("max_delta_percent"),
        "stderr={stderr}"
    );
    assert!(stdout.contains("Budget status: FAIL"), "stdout={stdout}");
}

#[test]
fn diff_table_and_region_csv_show_cap_and_growth_percent() {
    let td = PrivateTempDir::new("rustauto-size-growth-cols").unwrap();
    let v1 = td.path().join("v1.elf");
    let v2 = td.path().join("v2.elf");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(&v2, build_tricore_symbols_v2()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    // Table output from `diff` must include both Cap % and Growth % columns.
    let table_out = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(table_out.status.code(), Some(0));
    let table = String::from_utf8_lossy(&table_out.stdout);
    assert!(
        table.contains("Cap %") && table.contains("Growth %"),
        "expected Cap % and Growth % headers in:\n{table}"
    );
    // PFLASH0 grew from 4352 B to 6656 B (+52.94% relative growth).
    assert!(
        table.contains("+52.94%"),
        "expected +52.94% Growth % in:\n{table}"
    );

    // Region-level CSV output from `--baseline ... --csv` must include delta_percent,growth_percent.
    let csv_out = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--csv",
        ])
        .output()
        .unwrap();
    assert_eq!(csv_out.status.code(), Some(0));
    let csv = String::from_utf8_lossy(&csv_out.stdout);
    assert!(
        csv.starts_with(
            "region,old_bytes,new_bytes,delta_bytes,total_bytes,old_percent,new_percent,delta_percent,growth_percent\n"
        ),
        "unexpected CSV header:\n{csv}"
    );
    assert!(
        csv.contains("PFLASH0,4352,6656,2304,3145728,0.14,0.21,0.07,52.94\n"),
        "expected PFLASH0 row with delta_percent and growth_percent:\n{csv}"
    );
}

#[test]
fn partial_json_snapshots_are_rejected_as_baselines_while_unfiltered_and_legacy_succeed() {
    let td = PrivateTempDir::new("rustauto-size-partial-snap").unwrap();
    let v1 = td.path().join("v1.elf");
    let v2 = td.path().join("v2.elf");
    let region_filtered_json = td.path().join("region_filtered.json");
    let top_truncated_json = td.path().join("top_truncated.json");
    let full_json = td.path().join("full.json");
    let legacy_json = td.path().join("legacy.json");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(&v2, build_tricore_symbols_v2()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    // 1. Region-filtered JSON sets is_partial: true and is rejected by --baseline and diff.
    let gen_region = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "PFLASH0",
            "--json-out",
            region_filtered_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(gen_region.status.code(), Some(0));
    let reg_text = fs::read_to_string(&region_filtered_json).unwrap();
    assert!(reg_text.contains("\"snapshot_filters\""), "{reg_text}");
    assert!(reg_text.contains("\"is_partial\": true"), "{reg_text}");

    let reject_baseline = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            region_filtered_json.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(reject_baseline.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&reject_baseline.stderr).contains("partial snapshot"),
        "stderr={}",
        String::from_utf8_lossy(&reject_baseline.stderr)
    );

    // 2. Top-truncated JSON sets is_partial: true and is rejected by diff.
    let gen_top = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--top",
            "2",
            "--json-out",
            top_truncated_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(gen_top.status.code(), Some(0));
    let top_text = fs::read_to_string(&top_truncated_json).unwrap();
    assert!(top_text.contains("\"is_partial\": true"), "{top_text}");

    let reject_diff = Command::new(BIN)
        .args([
            "diff",
            top_truncated_json.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(reject_diff.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&reject_diff.stderr).contains("partial snapshot"),
        "stderr={}",
        String::from_utf8_lossy(&reject_diff.stderr)
    );

    // 3. Unfiltered JSON with snapshot_filters.is_partial == false succeeds.
    let gen_full = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--sections",
            "--symbols",
            "--json-out",
            full_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(gen_full.status.code(), Some(0));
    let full_text = fs::read_to_string(&full_json).unwrap();
    assert!(full_text.contains("\"is_partial\": false"), "{full_text}");

    let ok_full = Command::new(BIN)
        .args([
            "diff",
            full_json.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_full.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&ok_full.stderr)
    );

    // 4. Legacy unfiltered JSON omitting snapshot_filters continues to succeed.
    fs::write(
        &legacy_json,
        r#"{
            "tool": "rustauto-size",
            "arch": "tricore",
            "entry": "0x80000000",
            "regions": [
                { "name": "PFLASH0", "attributes": "rx", "origin": "0x80000000", "total_bytes": 3145728, "used_bytes": 4352 },
                { "name": "DSPR0", "attributes": "rw", "origin": "0x70000000", "total_bytes": 245760, "used_bytes": 768 }
            ]
        }"#,
    )
    .unwrap();
    let ok_legacy = Command::new(BIN)
        .args([
            v2.to_str().unwrap(),
            "--baseline",
            legacy_json.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok_legacy.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&ok_legacy.stderr)
    );
}

#[test]
fn unknown_region_filter_fails_in_single_and_diff_modes_and_valid_filter_shows_both_totals() {
    let td = PrivateTempDir::new("rustauto-size-region-val").unwrap();
    let v1 = td.path().join("v1.elf");
    let v2 = td.path().join("v2.elf");
    fs::write(&v1, build_tricore_symbols_v1()).unwrap();
    fs::write(&v2, build_tricore_symbols_v2()).unwrap();
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");

    // Unknown --region in single-ELF mode -> exit 1 with available regions listed.
    let bad_single = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "NO_SUCH_REGION",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_single.status.code(), Some(1));
    let single_err = String::from_utf8_lossy(&bad_single.stderr);
    assert!(
        single_err.contains("NO_SUCH_REGION")
            && single_err.contains("PFLASH0")
            && single_err.contains("DSPR0"),
        "stderr={single_err}"
    );

    // Unknown --region in diff mode -> exit 1 with available regions listed.
    let bad_diff = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "NO_SUCH_REGION",
        ])
        .output()
        .unwrap();
    assert_eq!(bad_diff.status.code(), Some(1));
    let diff_err = String::from_utf8_lossy(&bad_diff.stderr);
    assert!(
        diff_err.contains("NO_SUCH_REGION")
            && diff_err.contains("PFLASH0")
            && diff_err.contains("DSPR0"),
        "stderr={diff_err}"
    );

    // Valid --region in single-ELF mode prints both Filtered totals and Overall totals.
    let ok_single = Command::new(BIN)
        .args([
            v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "PFLASH0",
        ])
        .output()
        .unwrap();
    assert_eq!(ok_single.status.code(), Some(0));
    let single_out = String::from_utf8_lossy(&ok_single.stdout);
    assert!(
        single_out.contains("Filtered totals: flash=4352 B, ram=0 B"),
        "stdout={single_out}"
    );
    assert!(
        single_out.contains("Overall totals: flash=4352 B, ram=768 B"),
        "stdout={single_out}"
    );

    // Valid --region in diff mode prints both Filtered totals and Overall totals
    // without mixing flash and RAM memory classes.
    let ok_diff = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "PFLASH0",
        ])
        .output()
        .unwrap();
    assert_eq!(ok_diff.status.code(), Some(0));
    let diff_out = String::from_utf8_lossy(&ok_diff.stdout);
    assert!(
        diff_out.contains("Filtered totals: flash=6656 B (+2304 B), ram=0 B (0 B)"),
        "stdout={diff_out}"
    );
    assert!(
        diff_out.contains("Overall totals: flash=6656 B (+2304 B), ram=768 B (0 B)"),
        "stdout={diff_out}"
    );

    // Selecting both flash and RAM regions keeps their filtered totals separate.
    let mixed_diff = Command::new(BIN)
        .args([
            "diff",
            v1.to_str().unwrap(),
            v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--region",
            "PFLASH0",
            "--region",
            "DSPR0",
        ])
        .output()
        .unwrap();
    assert_eq!(mixed_diff.status.code(), Some(0));
    let mixed_out = String::from_utf8_lossy(&mixed_diff.stdout);
    assert!(
        mixed_out.contains("Filtered totals: flash=6656 B (+2304 B), ram=768 B (0 B)"),
        "stdout={mixed_out}"
    );
}

fn push_uleb_test(buf: &mut Vec<u8>, mut val: u64) {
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

fn build_demangle_and_dwarf_fixture(step_size: u32, extra_text_size: usize) -> Vec<u8> {
    let text_len = 512 + extra_text_size;
    let text = vec![0u8; text_len];
    let data = vec![0u8; 128];

    // Minimal DWARF v4 .debug_abbrev + .debug_info attributing global Rust & C++ symbols
    // to src/motor.rs and drivers/can.cpp.
    let mut abbrev = Vec::new();
    // Abbrev 1: DW_TAG_compile_unit (0x11), has_children=1, name(string), low_pc(addr), high_pc(data4)
    push_uleb_test(&mut abbrev, 1);
    push_uleb_test(&mut abbrev, 0x11);
    abbrev.push(1);
    push_uleb_test(&mut abbrev, 0x03);
    push_uleb_test(&mut abbrev, 0x08);
    push_uleb_test(&mut abbrev, 0x11);
    push_uleb_test(&mut abbrev, 0x01);
    push_uleb_test(&mut abbrev, 0x12);
    push_uleb_test(&mut abbrev, 0x06);
    abbrev.extend_from_slice(&[0, 0]);
    // Abbrev 2: DW_TAG_subprogram (0x2e), has_children=0, linkage_name(string), low_pc(addr), high_pc(data4)
    push_uleb_test(&mut abbrev, 2);
    push_uleb_test(&mut abbrev, 0x2e);
    abbrev.push(0);
    push_uleb_test(&mut abbrev, 0x6e);
    push_uleb_test(&mut abbrev, 0x08);
    push_uleb_test(&mut abbrev, 0x11);
    push_uleb_test(&mut abbrev, 0x01);
    push_uleb_test(&mut abbrev, 0x12);
    push_uleb_test(&mut abbrev, 0x06);
    abbrev.extend_from_slice(&[0, 0]);
    abbrev.push(0);

    let mut debug_info = Vec::new();
    // CU 1: src/motor.rs
    let mut cu1 = Vec::new();
    cu1.extend_from_slice(&4u16.to_le_bytes());
    cu1.extend_from_slice(&0u32.to_le_bytes());
    cu1.push(4);
    push_uleb_test(&mut cu1, 1);
    cu1.extend_from_slice(b"src/motor.rs\0");
    cu1.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    cu1.extend_from_slice(&0x100u32.to_le_bytes());
    push_uleb_test(&mut cu1, 2);
    cu1.extend_from_slice(b"_RNvCs1234_7ecu_app4step\0");
    cu1.extend_from_slice(&0x8000_0000u32.to_le_bytes());
    cu1.extend_from_slice(&step_size.to_le_bytes());
    cu1.push(0);
    debug_info.extend_from_slice(&(cu1.len() as u32).to_le_bytes());
    debug_info.extend_from_slice(&cu1);

    // CU 2: drivers/can.cpp
    let mut cu2 = Vec::new();
    cu2.extend_from_slice(&4u16.to_le_bytes());
    cu2.extend_from_slice(&0u32.to_le_bytes());
    cu2.push(4);
    push_uleb_test(&mut cu2, 1);
    cu2.extend_from_slice(b"drivers/can.cpp\0");
    cu2.extend_from_slice(&0x8000_0100u32.to_le_bytes());
    cu2.extend_from_slice(&0x100u32.to_le_bytes());
    cu2.push(0);
    debug_info.extend_from_slice(&(cu2.len() as u32).to_le_bytes());
    debug_info.extend_from_slice(&cu2);

    let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
    b.entry(0x8000_0000);
    b.add_phdr(make_load_phdr(
        0x8000_0000,
        0x8000_0000,
        &text,
        text.len() as u32,
        PF_R | PF_X,
    ));
    b.add_phdr(make_load_phdr(
        0x7000_0000,
        0x8000_1000,
        &data,
        data.len() as u32,
        PF_R | PF_W,
    ));
    let text_idx = b.add_text(0x8000_0000, SHF_ALLOC | SHF_EXECINSTR, &text);
    let data_idx = b.add_text_section(".data", 0x7000_0000, SHF_ALLOC | SHF_WRITE, &data);
    b.add_section(SectionSpec::progbits(".debug_info", &debug_info));
    b.add_section(SectionSpec::progbits(".debug_abbrev", &abbrev));

    b.add_symbol(SymbolSpec::typed(
        "local_init.c",
        0,
        0,
        (STB_LOCAL << 4) | STT_FILE,
        SHN_ABS,
    ));
    b.add_symbol(SymbolSpec::typed(
        "local_init",
        0x7000_0000,
        64,
        (STB_LOCAL << 4) | STT_OBJECT,
        data_idx,
    ));
    b.add_symbol(SymbolSpec::typed(
        "_RNvCs1234_7ecu_app4step",
        0x8000_0000,
        step_size,
        (STB_GLOBAL << 4) | STT_FUNC,
        text_idx,
    ));
    b.add_symbol(SymbolSpec::typed(
        "_ZN3can4sendEj",
        0x8000_0100,
        96,
        (STB_WEAK << 4) | STT_FUNC,
        text_idx,
    ));
    b.build()
}

#[test]
fn demangle_and_group_by_crate_and_file_match_region_totals_and_preserve_json_baseline_compat() {
    let dir = PrivateTempDir::new("rustauto_size_demangle_group").unwrap();
    let elf_v1 = dir.path().join("v1.elf");
    let elf_v2 = dir.path().join("v2.elf");
    let script = repo_root().join("bsp/tricore-tc3xx/memory.x");
    fs::write(&elf_v1, build_demangle_and_dwarf_fixture(128, 0)).unwrap();
    fs::write(&elf_v2, build_demangle_and_dwarf_fixture(192, 64)).unwrap();

    // 1) --symbols --demangle renders human-readable Rust v0 and C++ Itanium names.
    let sym_table = Command::new(BIN)
        .args([
            elf_v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--demangle",
        ])
        .output()
        .unwrap();
    assert_eq!(sym_table.status.code(), Some(0));
    let sym_out = String::from_utf8_lossy(&sym_table.stdout);
    assert!(sym_out.contains("ecu_app::step"), "stdout={sym_out}");
    assert!(
        sym_out.contains("can::send(unsigned int)"),
        "stdout={sym_out}"
    );
    assert!(sym_out.contains("(src/motor.rs)"), "stdout={sym_out}");
    assert!(sym_out.contains("(drivers/can.cpp)"), "stdout={sym_out}");
    assert!(sym_out.contains("(local_init.c)"), "stdout={sym_out}");

    // 2) --group-by crate --json retains raw `name` keys in symbols and grouped sum == region total.
    let crate_json = Command::new(BIN)
        .args([
            elf_v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--symbols",
            "--demangle",
            "--group-by",
            "crate",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(crate_json.status.code(), Some(0));
    let crate_json_s = String::from_utf8_lossy(&crate_json.stdout);
    // Raw name retained in JSON
    assert!(
        crate_json_s.contains("\"name\": \"_RNvCs1234_7ecu_app4step\""),
        "json={crate_json_s}"
    );
    assert!(
        crate_json_s.contains("\"demangled_name\": \"ecu_app::step\""),
        "json={crate_json_s}"
    );
    assert!(
        crate_json_s.contains("\"crate_name\": \"ecu_app\""),
        "json={crate_json_s}"
    );
    // Verify grouped_total_bytes == sum of all region used_bytes (512 + 128 + 128 LMA = 768)
    let parsed = rustauto_targets::json::parse_json(&crate_json_s).unwrap();
    let root = parsed.as_object().unwrap();
    let region_sum: u64 = root["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_object().unwrap()["used_bytes"].as_u64().unwrap())
        .sum();
    let group_sum: u64 = root["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g.as_object().unwrap()["used_bytes"].as_u64().unwrap())
        .sum();
    assert_eq!(group_sum, region_sum);
    assert_eq!(root["grouped_total_bytes"].as_u64().unwrap(), region_sum);

    // 3) --group-by file --csv is deterministic and includes DWARF CU files + STT_FILE.
    let file_csv_a = Command::new(BIN)
        .args([
            elf_v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--group-by",
            "file",
            "--csv",
        ])
        .output()
        .unwrap();
    let file_csv_b = Command::new(BIN)
        .args([
            elf_v1.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--group-by",
            "file",
            "--csv",
        ])
        .output()
        .unwrap();
    assert_eq!(file_csv_a.status.code(), Some(0));
    assert_eq!(file_csv_a.stdout, file_csv_b.stdout);
    let file_csv_s = String::from_utf8_lossy(&file_csv_a.stdout);
    assert!(
        file_csv_s.starts_with("file,used_bytes,symbol_count,share_percent\n"),
        "csv={file_csv_s}"
    );
    assert!(
        file_csv_s.contains("src/motor.rs,128,1,"),
        "csv={file_csv_s}"
    );
    assert!(
        file_csv_s.contains("drivers/can.cpp,96,1,"),
        "csv={file_csv_s}"
    );
    assert!(
        file_csv_s.contains("local_init.c,128,2,"),
        "csv={file_csv_s}"
    );

    // 4) Diff against an older JSON baseline that only has raw `name` (no demangled_name/crate_name).
    let legacy_baseline = dir.path().join("legacy_baseline.json");
    let legacy_json = r#"{
  "tool": "rustauto-size",
  "arch": "tricore",
  "entry": "0x80000000",
  "has_symtab": true,
  "regions": [
    {
      "name": "PFLASH0",
      "attributes": "rx",
      "origin": "0x80000000",
      "total_bytes": 2097152,
      "used_bytes": 640,
      "symbols": [
        {
          "name": "_RNvCs1234_7ecu_app4step",
          "kind": "FUNC",
          "section": ".text",
          "placement": "VMA",
          "addr": "0x80000000",
          "size_bytes": 128
        }
      ]
    },
    {
      "name": "DSPR0",
      "attributes": "rw",
      "origin": "0x70000000",
      "total_bytes": 245760,
      "used_bytes": 128,
      "symbols": []
    }
  ]
}"#;
    fs::write(&legacy_baseline, legacy_json).unwrap();

    let diff_out = Command::new(BIN)
        .args([
            "diff",
            legacy_baseline.to_str().unwrap(),
            elf_v2.to_str().unwrap(),
            "--script",
            script.to_str().unwrap(),
            "--demangle",
            "--group-by",
            "crate",
        ])
        .output()
        .unwrap();
    assert_eq!(diff_out.status.code(), Some(0));
    let diff_s = String::from_utf8_lossy(&diff_out.stdout);
    assert!(
        diff_s.contains("Usage deltas grouped by crate:"),
        "diff={diff_s}"
    );
    assert!(diff_s.contains("ecu_app::step"), "diff={diff_s}");
    assert!(diff_s.contains("+64"), "diff={diff_s}");
}

#[test]
fn map_subcommand_and_flag_analyze_lld_map_with_includes_cref_gc_and_formats() {
    let td = PrivateTempDir::new("rustauto-size-map-mode").unwrap();
    let board_dir = td.path().join("board");
    let shared_dir = td.path().join("shared");
    fs::create_dir_all(&board_dir).unwrap();
    fs::create_dir_all(&shared_dir).unwrap();

    // Split linker script using nested INCLUDE + -L search path.
    fs::write(
        shared_dir.join("banks.ld"),
        "MEMORY {\n  PFLASH0 (rx) : ORIGIN = 0x80000000, LENGTH = 64K\n  DSPR0 (rwx) : ORIGIN = 0x70000000, LENGTH = 16K\n}\n",
    )
    .unwrap();
    let board_ld = board_dir.join("ecu.ld");
    fs::write(
        &board_ld,
        "INCLUDE \"banks.ld\"\nSECTIONS { .text : { *(.text*) } > PFLASH0 }\n",
    )
    .unwrap();

    let map_path = td.path().join("ecu.map");
    fs::write(
        &map_path,
        concat!(
            "             VMA              LMA     Size Align Out     In      Symbol\n",
            "        80000000         80000000      240     4 .text\n",
            "        80000000         80000000      100     4         crt0.o:(.text.reset)\n",
            "        80000000         80000000       40     1                 _start\n",
            "        80000100         80000100       80     8         libecu.a(ctrl.o):(.text.step)\n",
            "        80000100         80000100       80     1                 _RNvCs1234_7ecu_app4step\n",
            "        800001a0         800001a0       a0    32         app.o:(.text.main)\n",
            "        800001a0         800001a0       a0     1                 main\n",
            "        70000000         80000240       40     4 .data\n",
            "        70000000         80000240       40     4         libecu.a(cal.o):(.data.g_cal)\n",
            "        70000000         80000240       40     1                 g_cal\n",
        ),
    )
    .unwrap();

    let cref_path = td.path().join("ecu.cref");
    fs::write(
        &cref_path,
        concat!(
            "Cross Reference Table\n\n",
            "Symbol                                            File\n",
            "_start                                            crt0.o\n",
            "main                                              app.o\n",
            "                                                  crt0.o\n",
            "_RNvCs1234_7ecu_app4step                          libecu.a(ctrl.o)\n",
            "                                                  app.o\n",
            "g_cal                                             libecu.a(cal.o)\n",
            "                                                  libecu.a(ctrl.o)\n",
        ),
    )
    .unwrap();

    let gc_path = td.path().join("gc.log");
    fs::write(
        &gc_path,
        "removing unused section libecu.a(unused.o):(.text.dead_code)\n",
    )
    .unwrap();

    let json_out = td.path().join("map.json");
    let csv_out = td.path().join("map.csv");

    // 1. `rustauto-size map <file.map>` works without any ELF32 binary.
    let out = Command::new(BIN)
        .args([
            "map",
            map_path.to_str().unwrap(),
            "--script",
            board_ld.to_str().unwrap(),
            "-L",
            shared_dir.to_str().unwrap(),
            "--cref",
            cref_path.to_str().unwrap(),
            "--gc-sections-log",
            gc_path.to_str().unwrap(),
            "--why",
            "g_cal",
            "--demangle",
            "--top",
            "5",
            "--json-out",
            json_out.to_str().unwrap(),
            "--csv-out",
            csv_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("PFLASH0"), "{stdout}");
    assert!(stdout.contains("DSPR0"), "{stdout}");
    assert!(stdout.contains("libecu.a(ctrl.o)"), "{stdout}");
    assert!(stdout.contains("ecu_app::step"), "{stdout}");
    assert!(
        stdout.contains("crt0.o (_start) -> app.o (main) -> libecu.a(ctrl.o) (_RNvCs1234_7ecu_app4step) -> libecu.a(cal.o) (g_cal)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Alignment Padding Waste (32 bytes"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Discarded Sections (--print-gc-sections, 1 total)"),
        "{stdout}"
    );

    // Deterministic JSON and CSV outputs.
    let json_text = fs::read_to_string(&json_out).unwrap();
    assert!(json_text.contains("\"mode\": \"map\""), "{json_text}");
    assert!(
        json_text.contains("\"total_padding_bytes\": 32"),
        "{json_text}"
    );
    assert!(json_text.contains("\"total_discarded\": 1"), "{json_text}");

    let csv_text = fs::read_to_string(&csv_out).unwrap();
    assert!(
        csv_text.starts_with(
            "region,origin,length,used_bytes,free_bytes,overflow_bytes,padding_bytes,used_percent\n"
        ),
        "{csv_text}"
    );
    assert!(
        csv_text.contains("PFLASH0,0x80000000,65536,640,"),
        "{csv_text}"
    );

    // 2. `--map <path>` mode also works without `<elf32>` and matches `map` JSON deterministically.
    let out_flag = Command::new(BIN)
        .args([
            "--map",
            map_path.to_str().unwrap(),
            "--script",
            board_ld.to_str().unwrap(),
            "-L",
            shared_dir.to_str().unwrap(),
            "--cref",
            cref_path.to_str().unwrap(),
            "--gc-sections-log",
            gc_path.to_str().unwrap(),
            "--why",
            "g_cal",
            "--demangle",
            "--top",
            "5",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out_flag.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out_flag.stdout), json_text);
}

#[test]
fn overflow_subcommand_diagnoses_tricore_and_rh850_overflows_with_relink_fallback() {
    let td = PrivateTempDir::new("rustauto-size-overflow").unwrap();

    // RH850 script where CFLASH starts at 0x00000000 (verifies .debug_info at 0x0 is ignored!).
    let rh_ld = td.path().join("rh850.ld");
    fs::write(
        &rh_ld,
        "MEMORY {\n  CFLASH (rx) : ORIGIN = 0x00000000, LENGTH = 1K\n  LOCAL_RAM (rwx) : ORIGIN = 0xFEDE0000, LENGTH = 256\n}\n",
    )
    .unwrap();

    let rh_map = td.path().join("rh850_overflow.map");
    let map_content = concat!(
        "             VMA              LMA     Size Align Out     In      Symbol\n",
        "               0                0      500     4 .text\n",
        "               0                0      100     4         start.o:(.text.reset)\n",
        "               0                0       40     1                 _start\n",
        "             100              100      400     4         libdsp.a(fir.o):(.text.fir_big)\n",
        "             100              100      400     1                 fir_big\n",
        "        fede0000              500      140     4 .data\n",
        "        fede0000              500      140     4         libdsp.a(lut.o):(.data.big_lut)\n",
        "        fede0000              500      140     1                 big_lut\n",
        "               0                0     8000     1 .debug_info\n",
        "               0                0     8000     1         libdsp.a(fir.o):(.debug_info)\n",
        "\nCross Reference Table\n\n",
        "Symbol                                            File\n",
        "_start                                            start.o\n",
        "fir_big                                           libdsp.a(fir.o)\n",
        "                                                  start.o\n",
    );

    // Invoke `overflow` when map file does not yet exist, using `--relink-cmd` fallback
    // to write the map file and emit LLD overflow stderr.
    let writer_script = td.path().join("relink.sh");
    fs::write(
        &writer_script,
        format!(
            "#!/bin/sh\ncat <<'EOF' > \"{}\"\n{map_content}EOF\necho \"ld.lld: error: section '.text' will not fit in region 'CFLASH': overflowed by 576 bytes\" >&2\nexit 1\n",
            rh_map.display()
        ),
    )
    .unwrap();

    let out = Command::new(BIN)
        .args([
            "overflow",
            rh_map.to_str().unwrap(),
            "--script",
            rh_ld.to_str().unwrap(),
            "--relink-cmd",
            &format!("sh \"{}\"", writer_script.display()),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json_s = String::from_utf8_lossy(&out.stdout);
    assert!(json_s.contains("\"mode\": \"overflow\""), "{json_s}");
    assert!(
        json_s.contains("\"overflowing_region_count\": 2"),
        "{json_s}"
    );
    // CFLASH: 0x500 (.text) + 0x140 (.data LMA) = 0x640 = 1600 bytes vs 1024 -> 576 bytes overflow
    // (.debug_info 0x8000 at VMA=0 MUST NOT be counted in CFLASH!)
    assert!(json_s.contains("\"name\": \"CFLASH\""), "{json_s}");
    assert!(json_s.contains("\"overflow_bytes\": 576"), "{json_s}");
    // LOCAL_RAM: 0x140 = 320 bytes vs 256 -> 64 bytes overflow
    assert!(json_s.contains("\"name\": \"LOCAL_RAM\""), "{json_s}");
    assert!(json_s.contains("\"overflow_bytes\": 64"), "{json_s}");
    assert!(json_s.contains("libdsp.a(fir.o)"), "{json_s}");
    assert!(
        json_s.contains("start.o (_start) -> libdsp.a(fir.o) (fir_big)"),
        "{json_s}"
    );
    assert!(json_s.contains("linker_overflow_diagnostics"), "{json_s}");

    // Also check table and CSV output on the generated map directly.
    let out_csv = Command::new(BIN)
        .args([
            "overflow",
            rh_map.to_str().unwrap(),
            "--script",
            rh_ld.to_str().unwrap(),
            "--region",
            "CFLASH",
            "--csv",
        ])
        .output()
        .unwrap();
    assert_eq!(out_csv.status.code(), Some(0));
    let csv_s = String::from_utf8_lossy(&out_csv.stdout);
    assert!(csv_s.contains("CFLASH,1024,1600,576,"), "{csv_s}");
    assert!(!csv_s.contains("LOCAL_RAM,"), "{csv_s}");
}
