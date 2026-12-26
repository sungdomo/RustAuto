use rustauto_elf::{
    EM_TRICORE, EM_V800, ET_EXEC, PF_R, PF_X, PT_LOAD, SHF_EXECINSTR, SHT_PROGBITS, SHT_STRTAB,
    SHT_SYMTAB, STT_FUNC, build_minimal_exec_elf32,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let pid = std::process::id();
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rustauto-runner-it-{tag}-{pid}-{seq}"));
        fs::create_dir_all(&path).expect("failed to create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Builds a minimal TriCore ET_EXEC ELF32 at 0x8000_0000 with a `.symtab` containing `_halt`.
fn build_tricore_exec_with_halt(halt_addr: u32) -> Vec<u8> {
    let shstr = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    let code: [u8; 6] = [0x00, 0x00, 0x82, 0x52, 0x3c, 0x00];
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 16]; // STN_UNDEF
    for (name, val, size) in [("_start", 0x8000_0000u32, 4u32), ("_halt", halt_addr, 2u32)] {
        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        let mut sym = [0u8; 16];
        sym[0..4].copy_from_slice(&name_off.to_le_bytes());
        sym[4..8].copy_from_slice(&val.to_le_bytes());
        sym[8..12].copy_from_slice(&size.to_le_bytes());
        sym[12] = (1 << 4) | STT_FUNC;
        sym[14..16].copy_from_slice(&1u16.to_le_bytes());
        symtab.extend_from_slice(&sym);
    }

    let mut buf = vec![0u8; 0x100];
    let text_off = buf.len() as u32;
    buf.extend_from_slice(&code);
    let sym_off = buf.len() as u32;
    buf.extend_from_slice(&symtab);
    let str_off = buf.len() as u32;
    buf.extend_from_slice(&strtab);
    let shstr_off = buf.len() as u32;
    buf.extend_from_slice(shstr);
    let shoff = buf.len() as u32;

    let push_sh = |b: &mut Vec<u8>,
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
    };

    push_sh(&mut buf, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    push_sh(
        &mut buf,
        1,
        SHT_PROGBITS,
        SHF_EXECINSTR,
        0x8000_0000,
        text_off,
        code.len() as u32,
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

    // ELF32 header
    buf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    buf[4] = 1; // ELFCLASS32
    buf[5] = 1; // ELFDATA2LSB
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
    buf[18..20].copy_from_slice(&EM_TRICORE.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..28].copy_from_slice(&0x8000_0000u32.to_le_bytes()); // e_entry
    buf[28..32].copy_from_slice(&52u32.to_le_bytes()); // e_phoff
    buf[32..36].copy_from_slice(&shoff.to_le_bytes()); // e_shoff
    buf[40..42].copy_from_slice(&52u16.to_le_bytes()); // e_ehsize
    buf[42..44].copy_from_slice(&32u16.to_le_bytes()); // e_phentsize
    buf[44..46].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
    buf[46..48].copy_from_slice(&40u16.to_le_bytes()); // e_shentsize
    buf[48..50].copy_from_slice(&5u16.to_le_bytes()); // e_shnum
    buf[50..52].copy_from_slice(&4u16.to_le_bytes()); // e_shstrndx

    // Program header at offset 52
    let ph = &mut buf[52..84];
    ph[0..4].copy_from_slice(&PT_LOAD.to_le_bytes());
    ph[4..8].copy_from_slice(&text_off.to_le_bytes());
    ph[8..12].copy_from_slice(&0x8000_0000u32.to_le_bytes());
    ph[12..16].copy_from_slice(&0x8000_0000u32.to_le_bytes());
    ph[16..20].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[20..24].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[24..28].copy_from_slice(&(PF_R | PF_X).to_le_bytes());
    ph[28..32].copy_from_slice(&0x100u32.to_le_bytes());

    buf
}

#[cfg(unix)]
fn write_exec_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).expect("failed to write mock script");
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("failed to chmod mock script");
}

#[test]
fn runner_help_and_version_exit_zero() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");

    let help = Command::new(bin).arg("--help").output().unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("--gdb"), "{stdout}");
    assert!(stdout.contains("RUSTAUTO_GDB"), "{stdout}");

    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-runner"));
}

#[test]
fn runner_reports_actionable_diagnostic_for_rh850_elf() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("rh850");
    let elf_path = td.path().join("rh850_app.elf");
    let elf = build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]);
    fs::write(&elf_path, elf).unwrap();

    let out = Command::new(bin).arg(&elf_path).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("scripts/hil-u2b24e.py"), "{stderr}");
    assert!(stderr.contains("bsp/rh850-u2x/debug.cmm"), "{stderr}");
    assert!(stderr.contains("bsp/rh850-u2x/.gdbinit"), "{stderr}");
    assert!(stderr.contains("bsp/rh850-u2x/launch.json"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn runner_standard_mode_executes_tricore_elf_and_prints_d2() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("std-run");
    let elf_path = td.path().join("demo.elf");
    let mock_qemu = td.path().join("mock-qemu.sh");

    fs::write(&elf_path, build_tricore_exec_with_halt(0x8000_0004)).unwrap();

    write_exec_script(
        &mock_qemu,
        "#!/bin/sh\n\
         log_file=\"\"\n\
         while [ \"$#\" -gt 0 ]; do\n\
           if [ \"$1\" = \"-D\" ]; then\n\
             log_file=\"$2\"\n\
             shift 2\n\
             continue\n\
           fi\n\
           shift\n\
         done\n\
         cat <<'EOF' > \"$log_file\"\n\
PC: 80000000 PSW: 00000b80 ICR: 00000000\n\
GPR D00: 00000000 00000000 00000000 00000000\n\
PC: 80000004 PSW: 00000b82 ICR: 00000000\n\
GPR D00: 00000000 00000000 0000004c 00000000\n\
EOF\n\
         sleep 5\n",
    );

    let out = Command::new(bin)
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();

    assert!(
        out.status.success(),
        "expected exit 0; stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("d2 = 76 (0x0000004c)"), "{stdout}");
    assert!(stdout.contains("entry=0x80000000 [ok]"), "{stdout}");
    assert!(stdout.contains("_halt=0x80000004"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn runner_gdb_mode_passes_gdb_stub_flags_via_cli_and_env() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("gdb-run");
    let elf_path = td.path().join("demo.elf");
    let mock_qemu = td.path().join("mock-qemu-gdb.sh");
    let args_out = td.path().join("recorded-args.txt");

    fs::write(&elf_path, build_tricore_exec_with_halt(0x8000_0004)).unwrap();

    write_exec_script(
        &mock_qemu,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 0\n",
            args_out.display()
        ),
    );

    // 1. CLI --gdb 2345 (as passed via `cargo run -- --gdb 2345`)
    let out = Command::new(bin)
        .arg(&elf_path)
        .arg("--gdb")
        .arg("2345")
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let recorded = fs::read_to_string(&args_out).unwrap();
    let lines: Vec<&str> = recorded.lines().collect();
    assert!(lines.contains(&"-gdb"), "{lines:?}");
    assert!(lines.contains(&"tcp::2345"), "{lines:?}");
    assert!(lines.contains(&"-S"), "{lines:?}");
    assert!(!lines.contains(&"-d"), "{lines:?}");
    assert!(!lines.contains(&"-D"), "{lines:?}");

    // 2. Environment variable RUSTAUTO_GDB=1 (defaults to port 1234)
    let out_env = Command::new(bin)
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .env("RUSTAUTO_GDB", "1")
        .output()
        .unwrap();
    assert!(
        out_env.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out_env.stderr)
    );
    let recorded_env = fs::read_to_string(&args_out).unwrap();
    let env_lines: Vec<&str> = recorded_env.lines().collect();
    assert!(env_lines.contains(&"tcp::1234"), "{env_lines:?}");
    assert!(env_lines.contains(&"-S"), "{env_lines:?}");
}
