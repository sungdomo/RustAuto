use rustauto_elf::test_support::{
    Elf32Builder, ProgramHeaderSpec, SHF_ALLOC, SectionSpec, SegmentPayload,
};
use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, PF_R, PF_W, PF_X, PT_LOAD, SHF_EXECINSTR, SHF_WRITE,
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
        0x9000_0000,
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
