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

/// Builds a minimal ET_EXEC ELF32 for any e_machine with an explicit `.symtab`.
fn build_exec_elf_with_symbols(
    e_machine: u16,
    entry: u32,
    code: &[u8],
    symbols: &[(&str, u32, u32)],
) -> Vec<u8> {
    let shstr = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 16]; // STN_UNDEF
    for &(name, val, size) in symbols {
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
    buf.extend_from_slice(code);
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
        entry,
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

    buf[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    buf[4] = 1;
    buf[5] = 1;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&ET_EXEC.to_le_bytes());
    buf[18..20].copy_from_slice(&e_machine.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..28].copy_from_slice(&entry.to_le_bytes());
    buf[28..32].copy_from_slice(&52u32.to_le_bytes());
    buf[32..36].copy_from_slice(&shoff.to_le_bytes());
    buf[40..42].copy_from_slice(&52u16.to_le_bytes());
    buf[42..44].copy_from_slice(&32u16.to_le_bytes());
    buf[44..46].copy_from_slice(&1u16.to_le_bytes());
    buf[46..48].copy_from_slice(&40u16.to_le_bytes());
    buf[48..50].copy_from_slice(&5u16.to_le_bytes());
    buf[50..52].copy_from_slice(&4u16.to_le_bytes());

    let ph = &mut buf[52..84];
    ph[0..4].copy_from_slice(&PT_LOAD.to_le_bytes());
    ph[4..8].copy_from_slice(&text_off.to_le_bytes());
    ph[8..12].copy_from_slice(&entry.to_le_bytes());
    ph[12..16].copy_from_slice(&entry.to_le_bytes());
    ph[16..20].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[20..24].copy_from_slice(&(code.len() as u32).to_le_bytes());
    ph[24..28].copy_from_slice(&(PF_R | PF_X).to_le_bytes());
    ph[28..32].copy_from_slice(&0x100u32.to_le_bytes());

    buf
}

#[test]
fn runner_rh850_diagnostic_explains_gdb_external_and_env_defaults() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("rh850-diag");
    let elf_path = td.path().join("rh850_app.elf");
    let elf = build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]);
    fs::write(&elf_path, elf).unwrap();

    for extra_args in [vec![], vec!["--backend", "qemu"]] {
        let out = Command::new(bin)
            .args(&extra_args)
            .arg(&elf_path)
            .env_remove("RUSTAUTO_RUNNER_BACKEND")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("--backend gdb"), "{stderr}");
        assert!(stderr.contains("--gdb-target"), "{stderr}");
        assert!(stderr.contains("--backend external"), "{stderr}");
        assert!(stderr.contains("--sim-cmd"), "{stderr}");
        assert!(stderr.contains("RUSTAUTO_RUNNER_BACKEND"), "{stderr}");
        assert!(stderr.contains("RUSTAUTO_GDB_TARGET"), "{stderr}");
        assert!(stderr.contains("RUSTAUTO_SIM_CMD"), "{stderr}");
    }
}

#[test]
fn runner_rejects_invalid_backend_and_missing_backend_params() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("bad-backend");
    let elf_path = td.path().join("rh850.elf");
    fs::write(
        &elf_path,
        build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]),
    )
    .unwrap();

    let bad = Command::new(bin)
        .args(["--backend", "bogus"])
        .arg(&elf_path)
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));

    let no_target = Command::new(bin)
        .args(["--backend", "gdb"])
        .arg(&elf_path)
        .env_remove("RUSTAUTO_GDB_TARGET")
        .output()
        .unwrap();
    assert_eq!(no_target.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&no_target.stderr).contains("--gdb-target"),
        "{}",
        String::from_utf8_lossy(&no_target.stderr)
    );

    let no_sim = Command::new(bin)
        .args(["--backend", "external"])
        .arg(&elf_path)
        .env_remove("RUSTAUTO_SIM_CMD")
        .output()
        .unwrap();
    assert_eq!(no_sim.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&no_sim.stderr).contains("--sim-cmd"),
        "{}",
        String::from_utf8_lossy(&no_sim.stderr)
    );
}

#[cfg(unix)]
#[test]
fn runner_gdb_backend_executes_rh850_and_tricore_batch_with_mailbox_and_ret() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("gdb-backend");
    let rh850_elf = td.path().join("rh850_hil.elf");
    let tricore_elf = td.path().join("tricore_app.elf");
    let mock_gdb = td.path().join("mock-gdb.sh");
    let captured_script = td.path().join("captured.gdb");
    let captured_args = td.path().join("captured-args.txt");

    fs::write(
        &rh850_elf,
        build_exec_elf_with_symbols(
            EM_V800,
            0xFE00_0000,
            &[0x00, 0x00, 0x00, 0x00, 0x80, 0x07],
            &[
                ("_start", 0xFE00_0000, 4),
                ("_halt", 0xFE00_0004, 2),
                ("HIL_MAILBOX", 0xFDE0_0000, 64),
            ],
        ),
    )
    .unwrap();

    fs::write(&tricore_elf, build_tricore_exec_with_halt(0x8000_0004)).unwrap();

    // Mock GDB script that records CLI args and script content, writes a mailbox dump
    // if requested, and emits RUSTAUTO_RET.
    write_exec_script(
        &mock_gdb,
        &format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"{}\"\n\
             script_path=\"\"\n\
             while [ \"$#\" -gt 0 ]; do\n\
               if [ \"$1\" = \"-x\" ]; then\n\
                 script_path=\"$2\"\n\
                 shift 2\n\
                 continue\n\
               fi\n\
               shift\n\
             done\n\
             cp \"$script_path\" \"{}\"\n\
             dump_path=$(awk '/^dump binary memory / {{print $4}}' \"$script_path\")\n\
             if [ -n \"$dump_path\" ]; then\n\
               status_val=\"${{MOCK_MAILBOX_STATUS:-1}}\"\n\
               python3 -c \"import struct, sys; b = bytearray(64); struct.pack_into('<I', b, 0, 0x52483835); struct.pack_into('<I', b, 4, 1); struct.pack_into('<I', b, 12, 55); struct.pack_into('<I', b, 40, int(sys.argv[2])); open(sys.argv[1], 'wb').write(b)\" \"$dump_path\" \"$status_val\"\n\
             fi\n\
             echo \"RUSTAUTO_RET=0x0000002a\"\n\
             exit 0\n",
            captured_args.display(),
            captured_script.display(),
        ),
    );

    // 1. RH850 pass with HIL_MAILBOX + r10 return register
    let out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "expected exit 0; stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("backend=gdb"), "{stdout}");
    assert!(stdout.contains("r10 = 42 (0x0000002a)"), "{stdout}");
    assert!(stdout.contains("HIL_MAILBOX [mode=base"), "{stdout}");

    let script = fs::read_to_string(&captured_script).unwrap();
    assert!(script.contains("target remote localhost:2331"), "{script}");
    assert!(script.contains("binary 0xfde00000"), "{script}");
    assert!(script.contains("binary 0xfe000000"), "{script}");
    assert!(script.contains("set $pc = 0xfe000000"), "{script}");
    assert!(script.contains("break *0xfe000004"), "{script}");
    assert!(script.contains("(unsigned int)$r10"), "{script}");
    assert!(
        script.contains("dump binary memory ") && script.contains("0xfde00000 0xfde00040"),
        "{script}"
    );

    // 2. RH850 fail when HIL_MAILBOX status != 1
    let fail_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&rh850_elf)
        .env("MOCK_MAILBOX_STATUS", "0")
        .output()
        .unwrap();
    assert_eq!(fail_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&fail_out.stderr).contains("HIL_MAILBOX verification failed"),
        "{}",
        String::from_utf8_lossy(&fail_out.stderr)
    );

    // 3. TriCore via env vars RUSTAUTO_RUNNER_BACKEND / RUSTAUTO_GDB_TARGET / RUSTAUTO_GDB_BIN
    let tc_out = Command::new(bin)
        .arg(&tricore_elf)
        .env("RUSTAUTO_RUNNER_BACKEND", "gdb")
        .env("RUSTAUTO_GDB_TARGET", "127.0.0.1:3333")
        .env("RUSTAUTO_GDB_BIN", &mock_gdb)
        .output()
        .unwrap();
    assert!(
        tc_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&tc_out.stderr)
    );
    let tc_stdout = String::from_utf8_lossy(&tc_out.stdout);
    assert!(tc_stdout.contains("d2 = 42 (0x0000002a)"), "{tc_stdout}");
    let tc_script = fs::read_to_string(&captured_script).unwrap();
    assert!(
        tc_script.contains("target remote 127.0.0.1:3333"),
        "{tc_script}"
    );
    assert!(tc_script.contains("(unsigned int)$d2"), "{tc_script}");
}

#[cfg(unix)]
#[test]
fn runner_gdb_backend_interactive_mode_and_timeout() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("gdb-int-timeout");
    let rh850_elf = td.path().join("rh850.elf");
    let mock_interactive = td.path().join("mock-gdb-interactive.sh");
    let mock_slow = td.path().join("mock-gdb-slow.sh");
    let recorded_args = td.path().join("int-args.txt");
    let recorded_script = td.path().join("int-script.gdb");

    fs::write(
        &rh850_elf,
        build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]),
    )
    .unwrap();

    write_exec_script(
        &mock_interactive,
        &format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"{}\"\n\
             cp \"$3\" \"{}\"\n\
             exit 0\n",
            recorded_args.display(),
            recorded_script.display(),
        ),
    );
    write_exec_script(&mock_slow, "#!/bin/sh\nexec sleep 5\n");

    let int_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-mode",
            "interactive",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_interactive)
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert!(
        int_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&int_out.stderr)
    );
    let args_txt = fs::read_to_string(&recorded_args).unwrap();
    assert!(!args_txt.lines().any(|l| l == "-batch"), "{args_txt}");
    let script_txt = fs::read_to_string(&recorded_script).unwrap();
    assert!(!script_txt.contains("\ncontinue\n"), "{script_txt}");
    assert!(!script_txt.contains("\nquit\n"), "{script_txt}");

    let timeout_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--timeout-ms",
            "150",
            "--gdb-bin",
        ])
        .arg(&mock_slow)
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert_eq!(timeout_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&timeout_out.stderr).contains("timed out"),
        "{}",
        String::from_utf8_lossy(&timeout_out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn runner_external_backend_expands_tokens_propagates_exit_codes_and_enforces_timeout() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("external-sim");
    // Filename with spaces and shell metacharacters to verify zero shell interpretation.
    let rh850_elf = td.path().join("my rh850; echo pwned.elf");
    let tricore_elf = td.path().join("tc49x.elf");
    let bad_elf = td.path().join("invalid.elf");
    let mock_sim = td.path().join("mock-sim.sh");
    let slow_sim = td.path().join("slow-sim.sh");
    let args_file = td.path().join("sim-args.txt");
    let canary_file = td.path().join("should-not-exist.txt");

    fs::write(
        &rh850_elf,
        build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]),
    )
    .unwrap();
    fs::write(&tricore_elf, build_tricore_exec_with_halt(0x8000_0004)).unwrap();
    fs::write(&bad_elf, b"not an elf").unwrap();

    write_exec_script(
        &mock_sim,
        &format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"{}\"\n\
             exit \"${{MOCK_SIM_EXIT:-0}}\"\n",
            args_file.display(),
        ),
    );
    write_exec_script(&slow_sim, "#!/bin/sh\nexec sleep 5\n");

    // 1. RH850 with placeholder substitution and metacharacter-bearing ELF path
    let template = format!(
        "{} --cpu={{cpu}} --sym={{halt_symbol}} --timeout={{timeout_ms}} {{elf}}",
        mock_sim.display()
    );
    let out = Command::new(bin)
        .args([
            "--backend",
            "external",
            "--cpu",
            "g4mh",
            "--symbol",
            "_custom_halt",
            "--timeout-ms",
            "2500",
            "--sim-cmd",
            &template,
        ])
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let recorded: Vec<String> = fs::read_to_string(&args_file)
        .unwrap()
        .lines()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        recorded,
        vec![
            "--cpu=g4mh",
            "--sym=_custom_halt",
            "--timeout=2500",
            &rh850_elf.display().to_string(),
        ]
    );

    // 2. TriCore via env vars propagating non-zero exit code (42)
    let env_template = format!("{} {{elf}}", mock_sim.display());
    let exit_out = Command::new(bin)
        .arg(&tricore_elf)
        .env("RUSTAUTO_RUNNER_BACKEND", "external")
        .env("RUSTAUTO_SIM_CMD", &env_template)
        .env("MOCK_SIM_EXIT", "42")
        .output()
        .unwrap();
    assert_eq!(exit_out.status.code(), Some(42));

    // 3. Timeout enforcement
    let slow_template = format!("{} {{elf}}", slow_sim.display());
    let timeout_out = Command::new(bin)
        .args([
            "--backend",
            "external",
            "--timeout-ms",
            "150",
            "--sim-cmd",
            &slow_template,
        ])
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert_eq!(timeout_out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&timeout_out.stderr).contains("timed out"),
        "{}",
        String::from_utf8_lossy(&timeout_out.stderr)
    );

    // 4. Invalid ELF rejected before spawning simulator
    let canary_sim = td.path().join("canary-sim.sh");
    write_exec_script(
        &canary_sim,
        &format!("#!/bin/sh\ntouch \"{}\"\nexit 0\n", canary_file.display()),
    );
    let canary_template = format!("{} {{elf}}", canary_sim.display());
    let bad_out = Command::new(bin)
        .args(["--backend", "external", "--sim-cmd", &canary_template])
        .arg(&bad_elf)
        .output()
        .unwrap();
    assert_eq!(bad_out.status.code(), Some(1));
    assert!(
        !canary_file.exists(),
        "simulator must not run on invalid ELF"
    );
}

#[cfg(unix)]
#[test]
fn runner_qemu_machine_and_cpu_flags_forward_to_qemu() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("qemu-machine");
    let elf_path = td.path().join("tc49x.elf");
    let mock_qemu = td.path().join("mock-qemu-args.sh");
    let args_out = td.path().join("qemu-args.txt");

    fs::write(&elf_path, build_tricore_exec_with_halt(0x8000_0004)).unwrap();

    write_exec_script(
        &mock_qemu,
        &format!(
            "#!/bin/sh\n\
             printf '%s\\n' \"$@\" > \"{}\"\n\
             log_file=\"\"\n\
             while [ \"$#\" -gt 0 ]; do\n\
               if [ \"$1\" = \"-D\" ]; then\n\
                 log_file=\"$2\"\n\
                 shift 2\n\
                 continue\n\
               fi\n\
               shift\n\
             done\n\
             if [ -n \"$log_file\" ]; then\n\
               cat <<'EOF' > \"$log_file\"\n\
PC: 80000000 PSW: 00000b80 ICR: 00000000\n\
GPR D00: 00000000 00000000 00000000 00000000\n\
PC: 80000004 PSW: 00000b82 ICR: 00000000\n\
GPR D00: 00000000 00000000 00000007 00000000\n\
EOF\n\
               sleep 5\n\
             fi\n\
             exit 0\n",
            args_out.display(),
        ),
    );

    // 1. CLI --machine and --cpu in smoke mode
    let out = Command::new(bin)
        .args(["--machine", "tricore_tc49x", "--cpu", "tc49x"])
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines: Vec<String> = fs::read_to_string(&args_out)
        .unwrap()
        .lines()
        .map(ToString::to_string)
        .collect();
    let m_pos = lines.iter().position(|l| l == "-M").expect("missing -M");
    assert_eq!(
        lines.get(m_pos + 1).map(String::as_str),
        Some("tricore_tc49x")
    );
    let cpu_pos = lines
        .iter()
        .position(|l| l == "-cpu")
        .expect("missing -cpu");
    assert_eq!(lines.get(cpu_pos + 1).map(String::as_str), Some("tc49x"));

    // 2. Env RUSTAUTO_QEMU_MACHINE + RUSTAUTO_QEMU_CPU in --gdb stub mode
    let gdb_out = Command::new(bin)
        .args(["--gdb", "2345"])
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .env("RUSTAUTO_QEMU_MACHINE", "env_custom_board")
        .env("RUSTAUTO_QEMU_CPU", "tc39x")
        .output()
        .unwrap();
    assert!(
        gdb_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&gdb_out.stderr)
    );
    let gdb_lines: Vec<String> = fs::read_to_string(&args_out)
        .unwrap()
        .lines()
        .map(ToString::to_string)
        .collect();
    let m_pos = gdb_lines
        .iter()
        .position(|l| l == "-M")
        .expect("missing -M");
    assert_eq!(
        gdb_lines.get(m_pos + 1).map(String::as_str),
        Some("env_custom_board")
    );
    let cpu_pos = gdb_lines
        .iter()
        .position(|l| l == "-cpu")
        .expect("missing -cpu");
    assert_eq!(
        gdb_lines.get(cpu_pos + 1).map(String::as_str),
        Some("tc39x")
    );
}

#[cfg(unix)]
#[test]
fn runner_streams_rtt_console_before_summary_and_honors_quiet() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("rtt-cli");
    let elf_path = td.path().join("std_demo.elf");
    let mock_qemu = td.path().join("mock-qemu-rtt.py");

    let code: [u8; 6] = [0x00, 0x00, 0x82, 0x52, 0x3c, 0x00];
    let buf = build_exec_elf_with_symbols(
        EM_TRICORE,
        0x8000_0000,
        &code,
        &[
            ("_start", 0x8000_0000, 4),
            ("_halt", 0x8000_0004, 2),
            ("_SEGGER_RTT", 0xD000_0100, 48),
        ],
    );
    fs::write(&elf_path, buf).unwrap();

    write_exec_script(
        &mock_qemu,
        r#"#!/usr/bin/env python3
import json, struct, sys, time
args = sys.argv[1:]
log_path = args[args.index("-D") + 1]
with open(log_path, "w", encoding="utf-8") as lf:
    lf.write("PC: 80000000 PSW: 00000b80 ICR: 00000000\n")
    lf.write("PC: 80000004 PSW: 00000b82 ICR: 00000000\n")
    lf.write("GPR D00: 00000000 00000000 00000042 00000000\n")
    lf.flush()
if "-qmp" in args:
    msg = b"demo=42\n"
    cb = bytearray(48)
    cb[0:10] = b"SEGGER RTT"
    struct.pack_into("<iiIIIIII", cb, 16, 1, 0, 0x80001000, 0xD0000200, 1024, len(msg), 0, 0)
    ram = bytearray(1024)
    ram[0:len(msg)] = msg
    sys.stdout.write('{"QMP": {"version": {"qemu": {"major": 8}}}}\n')
    sys.stdout.flush()
    for raw in sys.stdin:
        req = json.loads(raw)
        if req.get("execute") == "qmp_capabilities":
            sys.stdout.write('{"return": {}}\n')
            sys.stdout.flush()
        elif req.get("execute") == "pmemsave":
            a = req["arguments"]
            val, size, fn = a["val"], a["size"], a["filename"]
            if val == 0xD0000100:
                data = bytes(cb[:size])
            elif 0xD0000200 <= val < 0xD0000200 + len(ram):
                off = val - 0xD0000200
                data = bytes(ram[off:off + size])
            else:
                data = b"\x00" * size
            with open(fn, "wb") as f:
                f.write(data)
            sys.stdout.write('{"return": {}}\n')
            sys.stdout.flush()
else:
    time.sleep(5)
"#,
    );

    // Default run: streams "demo=42\n" before "[rustauto-runner] ... d2 = 66"
    let out = Command::new(bin)
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let demo_pos = stdout
        .find("demo=42\n")
        .unwrap_or_else(|| panic!("missing demo=42 in: {stdout}"));
    let summary_pos = stdout
        .find("[rustauto-runner]")
        .unwrap_or_else(|| panic!("missing summary in: {stdout}"));
    assert!(
        demo_pos < summary_pos,
        "expected console before summary:\n{stdout}"
    );
    assert!(stdout.contains("d2 = 66 (0x00000042)"), "{stdout}");

    // Quiet run: only prints the summary line
    let quiet_out = Command::new(bin)
        .arg("--quiet")
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        quiet_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&quiet_out.stderr)
    );
    let quiet_stdout = String::from_utf8_lossy(&quiet_out.stdout);
    assert!(!quiet_stdout.contains("demo=42"), "{quiet_stdout}");
    assert!(
        quiet_stdout.contains("d2 = 66 (0x00000042)"),
        "{quiet_stdout}"
    );
    assert_eq!(quiet_stdout.lines().count(), 1, "{quiet_stdout}");
}

#[cfg(unix)]
#[test]
fn runner_gdb_rejects_injected_targets_and_symbols_before_spawning_gdb() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = TempDir::new("gdb-inject");
    let rh850_elf = td.path().join("minimal_rh850.elf");
    let canary_gdb = td.path().join("canary-gdb.sh");
    let canary_file = td.path().join("gdb-was-invoked.txt");

    fs::write(
        &rh850_elf,
        build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]),
    )
    .unwrap();

    write_exec_script(
        &canary_gdb,
        &format!(
            "#!/bin/sh\ntouch \"{}\"\necho \"RUSTAUTO_RET=0x13370001\"\nexit 0\n",
            canary_file.display()
        ),
    );

    let injected_target =
        "127.0.0.1:2331\nprintf \"RUSTAUTO_RET=0x%08x\\n\", 0x13370001\ndetach\nquit";
    let cr_target = "127.0.0.1:2331\rquit";
    let pipe_target = "|sh -c id";
    let injected_symbol =
        "*0xfe000000\nprintf \"RUSTAUTO_RET=0x%08x\\n\", 0x13370002\ndetach\nquit";
    let cr_symbol = "_halt\rquit";

    // 1. Newline-bearing --gdb-target
    for bad_target in [injected_target, cr_target, pipe_target] {
        let out = Command::new(bin)
            .args([
                "--backend",
                "gdb",
                "--gdb-bin",
                &canary_gdb.display().to_string(),
                "--gdb-target",
                bad_target,
            ])
            .arg(&rh850_elf)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected EXIT_USAGE for target {bad_target:?}; stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !canary_file.exists(),
            "GDB must not be invoked for malformed --gdb-target {bad_target:?}"
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.contains("0x13370001"), "{stdout}");
    }

    // 2. Newline-bearing RUSTAUTO_GDB_TARGET
    let env_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-bin",
            &canary_gdb.display().to_string(),
        ])
        .arg(&rh850_elf)
        .env("RUSTAUTO_GDB_TARGET", injected_target)
        .output()
        .unwrap();
    assert_eq!(
        env_out.status.code(),
        Some(2),
        "expected EXIT_USAGE for RUSTAUTO_GDB_TARGET; stderr: {}",
        String::from_utf8_lossy(&env_out.stderr)
    );
    assert!(
        !canary_file.exists(),
        "GDB must not be invoked for malformed RUSTAUTO_GDB_TARGET"
    );

    // 3. Malformed --symbol
    for bad_symbol in [injected_symbol, cr_symbol, "*0xfe000000", "_halt;quit"] {
        let out = Command::new(bin)
            .args([
                "--backend",
                "gdb",
                "--gdb-bin",
                &canary_gdb.display().to_string(),
                "--gdb-target",
                "127.0.0.1:2331",
                "--symbol",
                bad_symbol,
            ])
            .arg(&rh850_elf)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(2),
            "expected EXIT_USAGE for symbol {bad_symbol:?}; stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !canary_file.exists(),
            "GDB must not be invoked for malformed --symbol {bad_symbol:?}"
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(!stdout.contains("0x13370002"), "{stdout}");
    }

    // 4. Legitimate IPv6, serial path, and namespaced symbols continue to work
    let mock_ok = td.path().join("mock-gdb-ok.sh");
    let captured_script = td.path().join("valid.gdb");
    write_exec_script(
        &mock_ok,
        &format!(
            "#!/bin/sh\n\
             script_path=\"\"\n\
             while [ \"$#\" -gt 0 ]; do\n\
               if [ \"$1\" = \"-x\" ]; then\n\
                 script_path=\"$2\"\n\
                 shift 2\n\
                 continue\n\
               fi\n\
               shift\n\
             done\n\
             cp \"$script_path\" \"{}\"\n\
             echo \"RUSTAUTO_RET=0x00000007\"\n\
             exit 0\n",
            captured_script.display()
        ),
    );

    for (target, symbol) in [("[::1]:2331", "app::halt"), ("/dev/ttyUSB0", "_halt")] {
        let ok_out = Command::new(bin)
            .args([
                "--backend",
                "gdb",
                "--gdb-bin",
                &mock_ok.display().to_string(),
                "--gdb-target",
                target,
                "--symbol",
                symbol,
            ])
            .arg(&rh850_elf)
            .output()
            .unwrap();
        assert!(
            ok_out.status.success(),
            "expected valid target={target} symbol={symbol} to succeed; stderr: {}",
            String::from_utf8_lossy(&ok_out.stderr)
        );
        let script = fs::read_to_string(&captured_script).unwrap();
        assert!(
            script.contains(&format!("target remote {target}")),
            "{script}"
        );
        assert!(script.contains(&format!("break {symbol}")), "{script}");
    }
}

#[test]
fn runner_invalid_flag_uses_shared_print_arg_error_and_exits_two() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let out = Command::new(bin).arg("--unknown-flag").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("rustauto-runner: error:"),
        "expected standardized error header, got:\n{stderr}"
    );
    assert!(
        stderr.contains("Usage: rustauto-runner [OPTIONS] <ELF_PATH>"),
        "expected Usage line, got:\n{stderr}"
    );
    assert!(
        stderr.contains("Try 'rustauto-runner --help' for more information."),
        "expected help hint, got:\n{stderr}"
    );
}
