use std::fs;
use std::path::PathBuf;
use std::process::Command;

const EM_V800: u16 = 36;
const EM_TRICORE: u16 = 44;
const SHT_PROGBITS: u32 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_NOBITS: u32 = 8;
const SHF_EXECINSTR: u32 = 0x4;
const STT_FUNC: u8 = 2;

struct MiniElf {
    e_machine: u16,
    text: Vec<u8>,
    syms: Vec<(String, u32, u32)>,
    stack_size: Option<u32>,
    csa_size: Option<u32>,
}

impl MiniElf {
    fn new(e_machine: u16) -> Self {
        Self {
            e_machine,
            text: Vec::new(),
            syms: Vec::new(),
            stack_size: None,
            csa_size: None,
        }
    }

    fn add_func(&mut self, name: &str, code: &[u8]) -> u32 {
        let addr = 0x1000u32 + self.text.len() as u32;
        self.text.extend_from_slice(code);
        self.syms.push((name.to_string(), addr, code.len() as u32));
        addr
    }

    fn build(&self) -> Vec<u8> {
        let mut shstr = Vec::from(&b"\0.text\0.symtab\0.strtab\0.shstrtab\0"[..]);
        let sh_stack_name = self.stack_size.map(|_| {
            let off = shstr.len() as u32;
            shstr.extend_from_slice(b".stack\0");
            off
        });
        let sh_csa_name = self.csa_size.map(|_| {
            let off = shstr.len() as u32;
            shstr.extend_from_slice(b".csa\0");
            off
        });

        let mut strtab = vec![0u8];
        let mut symtab = vec![0u8; 16];
        for (name, addr, sz) in &self.syms {
            let off = strtab.len() as u32;
            strtab.extend_from_slice(name.as_bytes());
            strtab.push(0);
            let mut s = [0u8; 16];
            s[0..4].copy_from_slice(&off.to_le_bytes());
            s[4..8].copy_from_slice(&addr.to_le_bytes());
            s[8..12].copy_from_slice(&sz.to_le_bytes());
            s[12] = (1 << 4) | STT_FUNC;
            s[14..16].copy_from_slice(&1u16.to_le_bytes());
            symtab.extend_from_slice(&s);
        }

        let mut buf = vec![0u8; 52];
        let text_off = buf.len() as u32;
        buf.extend_from_slice(&self.text);
        let sym_off = buf.len() as u32;
        buf.extend_from_slice(&symtab);
        let str_off = buf.len() as u32;
        buf.extend_from_slice(&strtab);
        let shstr_off = buf.len() as u32;
        buf.extend_from_slice(&shstr);
        let shoff = buf.len() as u32;

        let mut sh_count = 0u16;
        let mut push_sh = |b: &mut Vec<u8>,
                           name: u32,
                           ty: u32,
                           flags: u32,
                           addr: u32,
                           off: u32,
                           sz: u32,
                           link: u32,
                           info: u32,
                           entsize: u32| {
            let mut sh = [0u8; 40];
            sh[0..4].copy_from_slice(&name.to_le_bytes());
            sh[4..8].copy_from_slice(&ty.to_le_bytes());
            sh[8..12].copy_from_slice(&flags.to_le_bytes());
            sh[12..16].copy_from_slice(&addr.to_le_bytes());
            sh[16..20].copy_from_slice(&off.to_le_bytes());
            sh[20..24].copy_from_slice(&sz.to_le_bytes());
            sh[24..28].copy_from_slice(&link.to_le_bytes());
            sh[28..32].copy_from_slice(&info.to_le_bytes());
            sh[36..40].copy_from_slice(&entsize.to_le_bytes());
            b.extend_from_slice(&sh);
            sh_count += 1;
        };
        push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        push_sh(
            &mut buf,
            1,
            SHT_PROGBITS,
            SHF_EXECINSTR | 2,
            0x1000,
            text_off,
            self.text.len() as u32,
            0,
            0,
            0,
        );
        push_sh(
            &mut buf,
            7,
            SHT_SYMTAB,
            0,
            0,
            sym_off,
            symtab.len() as u32,
            3,
            1,
            16,
        );
        push_sh(
            &mut buf,
            15,
            SHT_STRTAB,
            0,
            0,
            str_off,
            strtab.len() as u32,
            0,
            0,
            0,
        );
        push_sh(
            &mut buf,
            23,
            SHT_STRTAB,
            0,
            0,
            shstr_off,
            shstr.len() as u32,
            0,
            0,
            0,
        );
        if let (Some(name), Some(sz)) = (sh_stack_name, self.stack_size) {
            push_sh(&mut buf, name, SHT_NOBITS, 3, 0x7000_2000, 0, sz, 0, 0, 0);
        }
        if let (Some(name), Some(sz)) = (sh_csa_name, self.csa_size) {
            push_sh(&mut buf, name, SHT_NOBITS, 3, 0x7000_0000, 0, sz, 0, 0, 0);
        }

        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 1;
        buf[5] = 1;
        buf[6] = 1;
        buf[16..18].copy_from_slice(&2u16.to_le_bytes());
        buf[18..20].copy_from_slice(&self.e_machine.to_le_bytes());
        buf[20..24].copy_from_slice(&1u32.to_le_bytes());
        buf[32..36].copy_from_slice(&shoff.to_le_bytes());
        buf[40..42].copy_from_slice(&52u16.to_le_bytes());
        buf[46..48].copy_from_slice(&40u16.to_le_bytes());
        buf[48..50].copy_from_slice(&sh_count.to_le_bytes());
        buf[50..52].copy_from_slice(&4u16.to_le_bytes());
        buf
    }
}

fn temp_file(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("rustauto_sa_test_{}_{name}", std::process::id()));
    p
}

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_rustauto-stack-analyzer")
}

#[test]
fn cli_strict_rejects_unknown_and_prints_symbol() {
    let mut elf = MiniElf::new(EM_TRICORE);
    elf.add_func("rust_main", &[0x00, 0x90]); // Unknown frame
    let elf_path = temp_file("unknown.elf");
    fs::write(&elf_path, elf.build()).unwrap();

    let out = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);

    assert!(!out.status.success(), "expected non-zero exit code");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("rust_main"),
        "expected offending symbol name in stderr, got: {stderr}"
    );
}

#[test]
fn cli_strict_rejects_dynamic_rh850_unless_overridden() {
    let mut elf = MiniElf::new(EM_V800);
    // sub r6, r3; jmp [lp]
    let sub_r6_r3: u16 = (3 << 11) | (0b001101 << 5) | 6;
    let mut code = Vec::new();
    code.extend_from_slice(&sub_r6_r3.to_le_bytes());
    code.extend_from_slice(&0x007Fu16.to_le_bytes());
    elf.add_func("dyn_worker", &code);
    let elf_path = temp_file("rh850_dyn.elf");
    let cfg_path = temp_file("rh850_dyn.json");
    fs::write(&elf_path, elf.build()).unwrap();

    let out_fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("dyn_worker")
        .arg("--strict")
        .output()
        .unwrap();
    assert!(!out_fail.status.success());
    let stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(
        stderr.contains("dyn_worker"),
        "expected dyn_worker in stderr, got: {stderr}"
    );

    fs::write(
        &cfg_path,
        r#"{"entries":["dyn_worker"],"stack_overrides":{"dyn_worker":128},"strict":true}"#,
    )
    .unwrap();
    let out_ok = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&cfg_path);
    assert!(
        out_ok.status.success(),
        "expected success with stack_overrides, stderr: {}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
}

#[test]
fn cli_enforces_elf_budgets_and_writes_csv_and_sarif() {
    let mut elf = MiniElf::new(EM_TRICORE);
    elf.add_func("rust_main", &[0x20, 128, 0x00, 0x90]); // 128 B
    elf.add_func("isr_fast", &[0x20, 32, 0x00, 0x90]); // 32 B + 1 upper CSA
    elf.stack_size = Some(64); // 128 > 64 -> fails automatically without --max-stack
    elf.csa_size = Some(128); // 2 frames
    let elf_path = temp_file("budget.elf");
    let csv_path = temp_file("budget.csv");
    let sarif_path = temp_file("budget.sarif");
    fs::write(&elf_path, elf.build()).unwrap();

    let out_fail = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_fast:4")
        .arg("--strict")
        .arg("--csv")
        .arg(&csv_path)
        .arg("--sarif")
        .arg(&sarif_path)
        .output()
        .unwrap();
    assert!(!out_fail.status.success());
    let stderr = String::from_utf8_lossy(&out_fail.stderr);
    assert!(stderr.contains("stack budget exceeded"), "stderr: {stderr}");

    let csv = fs::read_to_string(&csv_path).unwrap();
    let sarif = fs::read_to_string(&sarif_path).unwrap();
    assert!(csv.contains("entry,rust_main,"));
    assert!(csv.contains("isr_level,isr_fast,4,"));
    assert!(csv.contains(",fail,"));
    assert!(sarif.contains("\"version\": \"2.1.0\""));
    assert!(sarif.contains("RUSTAUTO-STACK-005"));

    // Explicit --max-stack overrides ELF .stack budget
    let out_ok = Command::new(bin_path())
        .arg(&elf_path)
        .arg("--entry")
        .arg("rust_main")
        .arg("--isr")
        .arg("isr_fast:4")
        .arg("--max-stack")
        .arg("256")
        .arg("--strict")
        .output()
        .unwrap();
    let _ = fs::remove_file(&elf_path);
    let _ = fs::remove_file(&csv_path);
    let _ = fs::remove_file(&sarif_path);
    assert!(
        out_ok.status.success(),
        "expected success with --max-stack override, stderr: {}",
        String::from_utf8_lossy(&out_ok.stderr)
    );
}
