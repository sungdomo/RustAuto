use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC, SHF_EXECINSTR, build_minimal_exec_elf32};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Builds a minimal TriCore ET_EXEC ELF32 at 0x8000_0000 with a `.symtab` containing `_halt`.
fn build_tricore_exec_with_halt(halt_addr: u32) -> Vec<u8> {
    let code: [u8; 6] = [0x00, 0x00, 0x82, 0x52, 0x3c, 0x00];
    build_exec_elf_with_symbols(
        EM_TRICORE,
        0x8000_0000,
        &code,
        &[("_start", 0x8000_0000, 4), ("_halt", halt_addr, 2)],
    )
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
    assert!(stdout.contains("--backend e2-gdb"), "{stdout}");
    assert!(
        stdout.contains("simulator backends (qemu, renesas-iss) do not support --flash"),
        "{stdout}"
    );

    let ver = Command::new(bin).arg("--version").output().unwrap();
    assert!(ver.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("rustauto-runner"));
}

#[test]
fn runner_reports_actionable_diagnostic_for_rh850_elf() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = PrivateTempDir::new("rustauto-runner-it-rh850").expect("failed to create temp dir");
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
    let td = PrivateTempDir::new("rustauto-runner-it-std-run").expect("failed to create temp dir");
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
    let td = PrivateTempDir::new("rustauto-runner-it-gdb-run").expect("failed to create temp dir");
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
    assert!(!env_lines.contains(&"-smp"), "{env_lines:?}");

    // 3. CLI --smp 2 --gdb fails closed for single-core TriCore QEMU
    let out_smp = Command::new(bin)
        .arg("--smp")
        .arg("2")
        .arg("--gdb")
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        !out_smp.status.success(),
        "expected failure for TriCore --smp 2"
    );
    let stderr_smp = String::from_utf8_lossy(&out_smp.stderr);
    assert!(
        stderr_smp.contains("single-core") && stderr_smp.contains("--smp 2"),
        "stderr:\n{stderr_smp}"
    );

    // 4. CLI --smp 1 --gdb omits `-smp`
    let out_smp1 = Command::new(bin)
        .arg("--smp")
        .arg("1")
        .arg("--gdb")
        .arg(&elf_path)
        .env("RUSTAUTO_QEMU_BIN", &mock_qemu)
        .output()
        .unwrap();
    assert!(
        out_smp1.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out_smp1.stderr)
    );
    let recorded_smp1 = fs::read_to_string(&args_out).unwrap();
    let smp1_lines: Vec<&str> = recorded_smp1.lines().collect();
    assert!(!smp1_lines.contains(&"-smp"), "{smp1_lines:?}");
}

/// Builds a minimal ET_EXEC ELF32 for any e_machine with an explicit `.symtab`.
fn build_exec_elf_with_symbols(
    e_machine: u16,
    entry: u32,
    code: &[u8],
    symbols: &[(&str, u32, u32)],
) -> Vec<u8> {
    let mut builder = Elf32Builder::new(ET_EXEC, e_machine);
    builder
        .entry(entry)
        .add_phdr(ProgramHeaderSpec::load_bytes(entry, code));
    let text_idx = builder.add_text(entry, SHF_EXECINSTR, code);
    for &(name, val, size) in symbols {
        builder.add_func_symbol(name, val, size, text_idx);
    }
    builder.build()
}

#[test]
fn runner_rh850_diagnostic_explains_gdb_external_and_env_defaults() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td =
        PrivateTempDir::new("rustauto-runner-it-rh850-diag").expect("failed to create temp dir");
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
    let td =
        PrivateTempDir::new("rustauto-runner-it-bad-backend").expect("failed to create temp dir");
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
    let td =
        PrivateTempDir::new("rustauto-runner-it-gdb-backend").expect("failed to create temp dir");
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
    let td = PrivateTempDir::new("rustauto-runner-it-gdb-int-timeout")
        .expect("failed to create temp dir");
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
    let td =
        PrivateTempDir::new("rustauto-runner-it-external-sim").expect("failed to create temp dir");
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
    let td =
        PrivateTempDir::new("rustauto-runner-it-qemu-machine").expect("failed to create temp dir");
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
    let td = PrivateTempDir::new("rustauto-runner-it-rtt-cli").expect("failed to create temp dir");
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
    let td =
        PrivateTempDir::new("rustauto-runner-it-gdb-inject").expect("failed to create temp dir");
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

#[cfg(unix)]
#[test]
fn runner_gdb_backend_bidirectional_rtt_batch_quiet_and_echo() {
    use std::io::Write;
    use std::process::Stdio;

    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td =
        PrivateTempDir::new("rustauto-runner-it-gdb-rtt-cli").expect("failed to create temp dir");
    let rh850_elf = td.path().join("rh850_rtt.elf");
    let tricore_elf = td.path().join("tricore_rtt.elf");
    let mock_gdb = td.path().join("mock-gdb-rtt.py");

    fs::write(
        &rh850_elf,
        build_exec_elf_with_symbols(
            EM_V800,
            0xFE00_0000,
            &[0x00, 0x00, 0x00, 0x00, 0x80, 0x07],
            &[
                ("_start", 0xFE00_0000, 4),
                ("_halt", 0xFE00_0004, 2),
                ("_SEGGER_RTT", 0xFDE0_0100, 72),
            ],
        ),
    )
    .unwrap();

    fs::write(
        &tricore_elf,
        build_exec_elf_with_symbols(
            EM_TRICORE,
            0x8000_0000,
            &[0x00, 0x00, 0x82, 0x52, 0x3c, 0x00],
            &[
                ("_start", 0x8000_0000, 4),
                ("_halt", 0x8000_0004, 2),
                ("_SEGGER_RTT", 0xD000_0100, 72),
            ],
        ),
    )
    .unwrap();

    // Mock GDB that parses the generated batch script, reads any restored RTT down
    // buffer file, echoes it back through aUp[0], and dumps CB + up-buffer files.
    write_exec_script(
        &mock_gdb,
        r#"#!/usr/bin/env python3
import re, struct, sys

args = sys.argv[1:]
script_path = args[args.index("-x") + 1]
script = open(script_path, "r", encoding="utf-8").read()

down_data = b""
m_down = re.search(r"restore\s+(\S+)\s+binary\s+\$rtt_down_buf", script)
if m_down:
    down_data = open(m_down.group(1), "rb").read()

msg = b"hello from firmware\n"
if down_data:
    msg += b"stdin=" + down_data

up_addr = 0xD0000200
down_addr = 0xD0000600
cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0x80001000, up_addr, 1024, len(msg), 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0x80001000, down_addr, 256, len(down_data), len(down_data), 0)
up_ram = bytearray(1024)
up_ram[0:len(msg)] = msg

m_cb = re.search(r"dump binary memory (\S+) 0x[0-9a-f]+ 0x[0-9a-f]+", script)
if m_cb:
    open(m_cb.group(1), "wb").write(cb)

m_up = re.search(r"dump binary memory (\S+) \$rtt_up_buf", script)
if m_up:
    open(m_up.group(1), "wb").write(up_ram)

print("RUSTAUTO_RET=0x0000002a")
"#,
    );

    // 1. RH850 ELF with piped stdin echoed back through RTT up buffer before summary
    let mut child = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&rh850_elf)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"cmd42\n").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let hello_pos = stdout
        .find("hello from firmware\nstdin=cmd42\n")
        .unwrap_or_else(|| panic!("missing RTT echo in stdout:\n{stdout}"));
    let summary_pos = stdout
        .find("[rustauto-runner]")
        .unwrap_or_else(|| panic!("missing summary in stdout:\n{stdout}"));
    assert!(
        hello_pos < summary_pos,
        "console must precede summary:\n{stdout}"
    );
    assert!(stdout.contains("r10 = 42 (0x0000002a)"), "{stdout}");

    // 2. TriCore ELF over --backend gdb captures console output and d2
    let tc_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&tricore_elf)
        .output()
        .unwrap();
    assert!(
        tc_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&tc_out.stderr)
    );
    let tc_stdout = String::from_utf8_lossy(&tc_out.stdout);
    assert!(tc_stdout.contains("hello from firmware\n"), "{tc_stdout}");
    assert!(tc_stdout.contains("d2 = 42 (0x0000002a)"), "{tc_stdout}");

    // 3. --quiet suppresses RTT console output in --backend gdb
    let quiet_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg("--quiet")
        .arg(&rh850_elf)
        .output()
        .unwrap();
    assert!(
        quiet_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&quiet_out.stderr)
    );
    let quiet_stdout = String::from_utf8_lossy(&quiet_out.stdout);
    assert!(
        !quiet_stdout.contains("hello from firmware"),
        "{quiet_stdout}"
    );
    assert!(
        quiet_stdout.contains("r10 = 42 (0x0000002a)"),
        "{quiet_stdout}"
    );
    assert_eq!(quiet_stdout.lines().count(), 1, "{quiet_stdout}");
}

#[cfg(unix)]
#[test]
fn runner_flash_mode_validates_elf_and_invokes_gdb_load_and_external_flasher() {
    use rustauto_bmhd::{
        BMI_TC4XX_DEFAULT, CONFIRMATION_CONFIRMED, TC4XX_UCB_BMHD0_ORIG, Tc4xxBmhd,
    };
    use rustauto_elf::test_support::{SHF_ALLOC, SectionSpec};

    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td =
        PrivateTempDir::new("rustauto-runner-it-flash-cli").expect("failed to create temp dir");

    let build_tc4_flash = |confirmation: u32| {
        let bmhd = Tc4xxBmhd::with_confirmation(
            TC4XX_UCB_BMHD0_ORIG,
            BMI_TC4XX_DEFAULT,
            0x8000_0000,
            confirmation,
        );
        let raw = bmhd.to_bytes();
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .flags(0x0008_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(
                0x8000_0000,
                &[0x00, 0x00, 0x00, 0x3c],
            ))
            .add_phdr(ProgramHeaderSpec::load_bytes(TC4XX_UCB_BMHD0_ORIG, &raw));
        b.add_text_section(
            ".text",
            0x8000_0000,
            SHF_ALLOC | SHF_EXECINSTR,
            &[0x00, 0x00, 0x00, 0x3c],
        );
        let mut sec = SectionSpec::progbits(".bmhd_0", &raw);
        sec.sh_addr = TC4XX_UCB_BMHD0_ORIG;
        sec.sh_flags = SHF_ALLOC;
        b.add_section(sec);
        b.build()
    };

    let valid_elf = td.path().join("tc4_flash.elf");
    fs::write(
        &valid_elf,
        build_tc4_flash(rustauto_bmhd::CONFIRMATION_UNLOCKED),
    )
    .unwrap();

    let locked_elf = td.path().join("tc4_locked.elf");
    fs::write(&locked_elf, build_tc4_flash(CONFIRMATION_CONFIRMED)).unwrap();

    let ram_elf = td.path().join("tc4_ram.elf");
    fs::write(
        &ram_elf,
        build_minimal_exec_elf32(EM_TRICORE, 0x0008_0000, 0x7010_0000, 0x7010_0000, &[0, 0]),
    )
    .unwrap();

    let captured_script = td.path().join("captured_flash.gdb");
    let mock_gdb = td.path().join("mock-gdb-flash.sh");
    write_exec_script(
        &mock_gdb,
        &format!(
            "#!/bin/sh\n\
             script=\"\"\n\
             while [ \"$#\" -gt 0 ]; do\n\
               if [ \"$1\" = \"-x\" ]; then\n\
                 script=\"$2\"\n\
                 shift 2\n\
                 continue\n\
               fi\n\
               shift\n\
             done\n\
             cp \"$script\" \"{}\"\n\
             echo 'Loading section .text, size 0x4 lma 0x80000000'\n\
             echo 'Section .text, range 0x80000000 -- 0x80000004: matched.'\n\
             exit 0\n",
            captured_script.display()
        ),
    );

    // 1. Valid Flash ELF with --backend gdb --flash emits load + compare-sections, no restore
    let ok = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            mock_gdb.to_str().unwrap(),
            valid_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "expected gdb flash to succeed; stderr: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let ok_stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(ok_stdout.contains(": verified"), "{ok_stdout}");
    let script = fs::read_to_string(&captured_script).unwrap();
    assert!(script.contains("monitor reset halt"), "{script}");
    assert!(script.contains("\nload\n"), "{script}");
    assert!(script.contains("\ncompare-sections\n"), "{script}");
    assert!(!script.contains("restore "), "{script}");

    // 1b. --gdb-probe jlink emits J-Link compatible monitor reset (no 'monitor reset halt')
    let jlink_ok = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--gdb-probe",
            "jlink",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            mock_gdb.to_str().unwrap(),
            valid_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        jlink_ok.status.success(),
        "expected jlink gdb flash to succeed; stderr: {}",
        String::from_utf8_lossy(&jlink_ok.stderr)
    );
    let jlink_script = fs::read_to_string(&captured_script).unwrap();
    assert!(jlink_script.contains("\nmonitor reset\n"), "{jlink_script}");
    assert!(
        !jlink_script.contains("monitor reset halt"),
        "{jlink_script}"
    );

    // 1c. compare-sections MIS-MATCHED! returns non-zero and does NOT print ': verified'
    let mock_gdb_mismatch = td.path().join("mock-gdb-mismatch.sh");
    write_exec_script(
        &mock_gdb_mismatch,
        "#!/bin/sh\n\
         echo 'Section .text, range 0x80000000 -- 0x80000004: MIS-MATCHED!'\n\
         exit 0\n",
    );
    let mismatch_res = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            mock_gdb_mismatch.to_str().unwrap(),
            valid_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(mismatch_res.status.code(), Some(1));
    let mismatch_stdout = String::from_utf8_lossy(&mismatch_res.stdout);
    let mismatch_stderr = String::from_utf8_lossy(&mismatch_res.stderr);
    assert!(!mismatch_stdout.contains(": verified"), "{mismatch_stdout}");
    assert!(
        mismatch_stderr.contains("MIS-MATCHED!"),
        "{mismatch_stderr}"
    );

    // 2. RAM-only ELF is rejected before spawning GDB
    let ram_res = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            "/nonexistent/should-not-run",
            ram_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(ram_res.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&ram_res.stderr).contains("RAM-only"),
        "{}",
        String::from_utf8_lossy(&ram_res.stderr)
    );

    // 3. Confirmed UCB blocked by default, allowed with --allow-confirmed-ucb
    let locked_res = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            "/nonexistent/should-not-run",
            locked_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(locked_res.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&locked_res.stderr).contains("CONFIRMATION_CONFIRMED"),
        "{}",
        String::from_utf8_lossy(&locked_res.stderr)
    );

    let override_res = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--flash",
            "--allow-confirmed-ucb",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
            mock_gdb.to_str().unwrap(),
            locked_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        override_res.status.success(),
        "expected --allow-confirmed-ucb to succeed; stderr: {}",
        String::from_utf8_lossy(&override_res.stderr)
    );

    // 4. External flasher template (--flash --flasher external --flash-cmd)
    let flash_args_log = td.path().join("flash_args.txt");
    let mock_flasher = td.path().join("mock-flasher.sh");
    write_exec_script(
        &mock_flasher,
        &format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 0\n",
            flash_args_log.display()
        ),
    );
    let ext_res = Command::new(bin)
        .args([
            "--flash",
            "--flasher",
            "external",
            "--cpu",
            "tc49x",
            "--flash-cmd",
            &format!("{} -device {{cpu}} -file {{elf}}", mock_flasher.display()),
            valid_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ext_res.status.success(),
        "expected external flasher to succeed; stderr: {}",
        String::from_utf8_lossy(&ext_res.stderr)
    );
    let logged = fs::read_to_string(&flash_args_log).unwrap();
    assert!(logged.contains("-device\ntc49x\n"), "{logged}");
    assert!(logged.contains(valid_elf.to_str().unwrap()), "{logged}");

    // 5. External flasher with {hex} and {srec} generates images from validated ELF
    //    and still blocks confirmed UCB ELFs unless --allow-confirmed-ucb is set.
    let captured_hex = td.path().join("ext_captured.hex");
    let captured_srec = td.path().join("ext_captured.srec");
    let img_flasher = td.path().join("mock-img-flasher.sh");
    write_exec_script(
        &img_flasher,
        &format!(
            "#!/bin/sh\nset -eu\ncp \"$2\" \"{}\"\ncp \"$4\" \"{}\"\n",
            captured_hex.display(),
            captured_srec.display()
        ),
    );
    let ext_img_ok = Command::new(bin)
        .args([
            "--flash",
            "--flasher",
            "external",
            "--flash-cmd",
            &format!("{} -hex {{hex}} -srec {{srec}}", img_flasher.display()),
            valid_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ext_img_ok.status.success(),
        "expected external flasher with {{hex}}/{{srec}} to succeed; stderr: {}",
        String::from_utf8_lossy(&ext_img_ok.stderr)
    );
    let hex_text = fs::read_to_string(&captured_hex).unwrap();
    assert!(hex_text.contains(":00000001FF"), "{hex_text}");
    let srec_text = fs::read_to_string(&captured_srec).unwrap();
    assert!(srec_text.starts_with("S0030000FC\n"), "{srec_text}");

    let ext_locked = Command::new(bin)
        .args([
            "--flash",
            "--flasher",
            "external",
            "--flash-cmd",
            &format!("{} -hex {{hex}} -srec {{srec}}", img_flasher.display()),
            locked_elf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(ext_locked.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&ext_locked.stderr).contains("CONFIRMATION_CONFIRMED"),
        "{}",
        String::from_utf8_lossy(&ext_locked.stderr)
    );
}

#[cfg(unix)]
#[test]
fn runner_gdb_defers_rtt_stdin_past_ram_and_flash_startup_on_tricore_and_rh850() {
    use std::io::Write;
    use std::process::Stdio;

    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = PrivateTempDir::new("gdb-rtt-defer-ram-flash").unwrap();
    let mock_gdb = td.path().join("mock-gdb-startup-sim.py");

    // Mock GDB batch simulator that faithfully models startup .bss clearing and .data copy:
    // - Before the first `continue` (at _start), RAM is uninitialized/stale and any stdin
    //   written before startup is WIPED when startup executes.
    // - Only stdin written AFTER `tbreak *<entry>` + `continue` survives into rust_main/main!
    // - Also evaluates dynamic `aDown[0]` with MaxNumUpBuffers = 2 (aDown[0] at cb + 24 + 48).
    write_exec_script(
        &mock_gdb,
        r#"#!/usr/bin/env python3
import re, struct, sys

args = sys.argv[1:]
script_path = args[args.index("-x") + 1]
script = open(script_path, "r", encoding="utf-8").read()

# Verify dynamic aDown[0] calculation from MaxNumUpBuffers.
if "set $rtt_down0 = " not in script or "($rtt_num_up * 24)" not in script:
    sys.stderr.write("missing dynamic aDown[0] computation in GDB script\n")
    sys.exit(2)

# Parse script line-by-line to simulate startup (.bss zero + .data copy) on first `continue`.
tbreak_addr = None
startup_done = False
down_buf = bytearray(256)
down_wr = 0
for line in script.splitlines():
    s = line.strip()
    m_tb = re.match(r"tbreak \*0x([0-9a-fA-F]+)", s)
    if m_tb:
        tbreak_addr = int(m_tb.group(1), 16)
    elif s == "continue":
        if not startup_done:
            # Target startup runs: clears .bss (down_buf) and copies .data (_SEGGER_RTT).
            down_buf[:] = b"\x00" * len(down_buf)
            down_wr = 0
            startup_done = True
    elif s.startswith("restore ") and "binary $rtt_down_buf" in s:
        down_file = s.split()[1]
        payload = open(down_file, "rb").read()
        down_buf[:len(payload)] = payload
        down_wr = len(payload)

msg = b"rx:" + bytes(down_buf[:down_wr])

up_addr = 0xD0000200
down_addr = 0xD0000600
cb = bytearray(96)  # MaxNumUpBuffers=2 -> 24 + 2*24 + 24 = 96
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 2, 1)
struct.pack_into("<IIIIII", cb, 24, 0x80001000, up_addr, 1024, len(msg), 0, 0)
struct.pack_into("<IIIIII", cb, 72, 0x80001000, down_addr, 256, down_wr, down_wr, 0)
up_ram = bytearray(1024)
up_ram[:len(msg)] = msg

m_cb = re.search(r"dump binary memory (\S+) 0x[0-9a-f]+ 0x[0-9a-f]+", script)
if m_cb:
    open(m_cb.group(1), "wb").write(cb[:72])

m_up = re.search(r"dump binary memory (\S+) \$rtt_up_buf", script)
if m_up:
    open(m_up.group(1), "wb").write(up_ram)

print("RUSTAUTO_RET=0x00000000")
if "RUSTAUTO_RTT_DROPPED=" in script:
    print("RUSTAUTO_RTT_DROPPED=0")
"#,
    );

    struct StartupCase<'a> {
        name: &'a str,
        machine: u16,
        entry: u32,
        main_addr: u32,
        halt_addr: u32,
        rtt_addr: u32,
        main_sym: &'a str,
        payload: &'a [u8],
    }

    let cases = [
        StartupCase {
            name: "tricore_ram.elf",
            machine: EM_TRICORE,
            entry: 0x7000_0000,
            main_addr: 0x7000_0040,
            halt_addr: 0x7000_0080,
            rtt_addr: 0x7000_1000,
            main_sym: "rust_main",
            payload: b"tc-ram-in\n",
        },
        StartupCase {
            name: "tricore_flash.elf",
            machine: EM_TRICORE,
            entry: 0x8000_0000,
            main_addr: 0x8000_0040,
            halt_addr: 0x8000_0080,
            rtt_addr: 0x7000_1000,
            main_sym: "rust_main",
            payload: b"tc-flash-in\n",
        },
        StartupCase {
            name: "rh850_ram.elf",
            machine: EM_V800,
            entry: 0xFE00_0000,
            main_addr: 0xFE00_0040,
            halt_addr: 0xFE00_0080,
            rtt_addr: 0xFDE0_0100,
            main_sym: "rust_main",
            payload: b"rh-ram-in\n",
        },
        StartupCase {
            name: "rh850_flash.elf",
            machine: EM_V800,
            entry: 0x0000_0000,
            main_addr: 0x0000_0040,
            halt_addr: 0x0000_0080,
            rtt_addr: 0xFDE0_0100,
            main_sym: "main",
            payload: b"rh-flash-in\n",
        },
    ];

    for case in &cases {
        let StartupCase {
            name,
            machine,
            entry,
            main_addr,
            halt_addr,
            rtt_addr,
            main_sym,
            payload,
        } = *case;
        let elf_path = td.path().join(name);
        let code = [0u8; 0x100];
        let elf = build_exec_elf_with_symbols(
            machine,
            entry,
            &code,
            &[
                ("_start", entry, 0x40),
                (main_sym, main_addr, 0x40),
                ("_halt", halt_addr, 4),
                ("_SEGGER_RTT", rtt_addr, 96),
                ("_rustauto_rtt_dropped", rtt_addr + 0x80, 4),
            ],
        );
        fs::write(&elf_path, elf).unwrap();

        let mut child = Command::new(bin)
            .args([
                "--backend",
                "gdb",
                "--gdb-target",
                "localhost:2331",
                "--gdb-bin",
            ])
            .arg(&mock_gdb)
            .arg(&elf_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(payload).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{name} failed; stderr:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        let expected_rx = format!("rx:{}", String::from_utf8_lossy(payload));
        assert!(
            stdout.contains(&expected_rx),
            "{name}: expected {expected_rx:?} in stdout, got:\n{stdout}"
        );
    }
}

#[cfg(unix)]
#[test]
fn runner_gdb_stream_cli_delivers_over_4kib_warns_on_drops_and_drains_on_timeout() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = PrivateTempDir::new("gdb-stream-cli-4k").unwrap();
    let elf_path = td.path().join("tricore_stream.elf");
    let mock_gdb = td.path().join("mock-gdb-mi-cli.py");

    let code = [0u8; 16];
    let elf = build_exec_elf_with_symbols(
        EM_TRICORE,
        0x8000_0000,
        &code,
        &[
            ("_start", 0x8000_0000, 4),
            ("rust_main", 0x8000_0004, 4),
            ("_halt", 0x8000_0008, 4),
            ("_SEGGER_RTT", 0x7000_0100, 72),
            ("_rustauto_rtt_dropped", 0x7000_0080, 4),
        ],
    );
    fs::write(&elf_path, elf).unwrap();

    write_exec_script(
        &mock_gdb,
        r#"#!/usr/bin/env python3
import os, struct, sys

CB_ADDR = 0x70000100
DROPPED_ADDR = 0x70000080
UP_ADDR = 0x70000200
UP_SZ = 1024
MODE = os.environ.get("MOCK_MODE", "stream4k")

cb = bytearray(72)
cb[0:10] = b"SEGGER RTT"
struct.pack_into("<ii", cb, 16, 1, 1)
struct.pack_into("<IIIIII", cb, 24, 0x80001000, UP_ADDR, UP_SZ, 0, 0, 0)
struct.pack_into("<IIIIII", cb, 48, 0x80001000, 0x70000600, 256, 0, 0, 0)
up_ram = bytearray(UP_SZ)
dropped = 7 if MODE == "dropped" else 0
chunks = [f"L{i:02d}:".encode() + (b"x" * 700) + b"\n" for i in range(7)]  # 4935 bytes > 4 KiB
idx = 0

def rtt_write(payload):
    global dropped
    wr, rd = struct.unpack_from("<II", cb, 36)
    cap = UP_SZ - 1
    used = (wr - rd) if wr >= rd else (UP_SZ - rd + wr)
    n = min(len(payload), cap - used)
    if len(payload) > n:
        dropped += len(payload) - n
    for b in payload[:n]:
        up_ram[wr] = b
        wr = (wr + 1) % UP_SZ
    struct.pack_into("<I", cb, 36, wr)

if MODE == "timeout":
    rtt_write(b"buffered-before-timeout\n")

sys.stdout.write("(gdb)\n")
sys.stdout.flush()

for raw in sys.stdin:
    cmd = raw.strip()
    if not cmd:
        continue
    if cmd.startswith("-data-read-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        length = int(parts[2], 0)
        if addr == DROPPED_ADDR and length == 4:
            data = struct.pack("<I", dropped)
        elif CB_ADDR <= addr and addr + length <= CB_ADDR + len(cb):
            off = addr - CB_ADDR
            data = bytes(cb[off:off + length])
        elif UP_ADDR <= addr and addr + length <= UP_ADDR + len(up_ram):
            off = addr - UP_ADDR
            data = bytes(up_ram[off:off + length])
        else:
            data = b"\x00" * length
        sys.stdout.write(f'^done,memory=[{{begin="0x{addr:08x}",offset="0x00000000",end="0x{addr+length:08x}",contents="{data.hex()}"}}]\n(gdb)\n')
    elif cmd.startswith("-data-write-memory-bytes "):
        parts = cmd.split()
        addr = int(parts[1], 0)
        data = bytes.fromhex(parts[2])
        if CB_ADDR <= addr and addr + len(data) <= CB_ADDR + len(cb):
            off = addr - CB_ADDR
            cb[off:off + len(data)] = data
        sys.stdout.write("^done\n(gdb)\n")
    elif cmd == "-exec-continue":
        if MODE == "timeout":
            sys.stdout.write("^running\n(gdb)\n")
        elif MODE == "dropped":
            rtt_write(b"some-output\n")
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",frame={addr="0x80000008"}\n(gdb)\n')
        elif idx < len(chunks):
            rtt_write(chunks[idx])
            idx += 1
            sys.stdout.write("^running\n(gdb)\n")
        else:
            sys.stdout.write('^running\n(gdb)\n*stopped,reason="breakpoint-hit",frame={addr="0x80000008"}\n(gdb)\n')
    elif cmd == "-exec-interrupt":
        sys.stdout.write('^done\n(gdb)\n*stopped,reason="signal-received",signal-name="SIGINT"\n(gdb)\n')
    elif cmd.startswith("-data-evaluate-expression"):
        sys.stdout.write('^done,value="0x00000000"\n(gdb)\n')
    elif cmd == "-gdb-exit":
        sys.stdout.write("^exit\n")
        sys.stdout.flush()
        break
    else:
        sys.stdout.write("^done\n(gdb)\n")
    sys.stdout.flush()
"#,
    );

    // 1. > 4 KiB live streaming with 0 dropped bytes and no drop warning
    let out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-stream",
            "--gdb-poll-ms",
            "5",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&elf_path)
        .env("MOCK_MODE", "stream4k")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    for i in 0..7 {
        assert!(stdout.contains(&format!("L{i:02}:")), "missing L{i:02}");
    }
    assert!(stdout.len() > 4096);
    assert!(
        !stderr.contains("_rustauto_rtt_dropped"),
        "unexpected drop warning: {stderr}"
    );

    // 2. Non-zero _rustauto_rtt_dropped emits warning on stderr
    let drop_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-stream",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&elf_path)
        .env("MOCK_MODE", "dropped")
        .output()
        .unwrap();
    assert!(drop_out.status.success());
    let drop_stderr = String::from_utf8_lossy(&drop_out.stderr);
    assert!(
        drop_stderr.contains("_rustauto_rtt_dropped = 7"),
        "expected drop warning on stderr, got:\n{drop_stderr}"
    );

    // 3. Timeout flushes buffered RTT output to stdout before exiting with error
    let to_out = Command::new(bin)
        .args([
            "--backend",
            "gdb",
            "--gdb-stream",
            "--timeout-ms",
            "300",
            "--gdb-poll-ms",
            "1000",
            "--gdb-target",
            "localhost:2331",
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&elf_path)
        .env("MOCK_MODE", "timeout")
        .output()
        .unwrap();
    assert_eq!(to_out.status.code(), Some(1));
    let to_stdout = String::from_utf8_lossy(&to_out.stdout);
    assert!(
        to_stdout.contains("buffered-before-timeout\n"),
        "expected buffered RTT output flushed to stdout on timeout, got:\n{to_stdout}"
    );
}

#[cfg(unix)]
fn build_valid_rh850_flash_elf() -> Vec<u8> {
    use rustauto_bmhd::{RH850_OPBT_ORIGIN, RH850_OPBT_SECTION, Rh850OptionBytes};
    use rustauto_elf::test_support::{SHF_ALLOC, SectionSpec};

    let opbt = Rh850OptionBytes::default_u2x().to_bytes();
    let mut b = Elf32Builder::new(ET_EXEC, EM_V800);
    b.entry(0x0000_0000)
        .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]))
        .add_phdr(ProgramHeaderSpec::load_bytes(RH850_OPBT_ORIGIN, &opbt));
    b.add_text_section(
        ".text",
        0x0000_0000,
        SHF_ALLOC | SHF_EXECINSTR,
        &[0x00, 0x00],
    );
    let mut opbt_sec = SectionSpec::progbits(RH850_OPBT_SECTION, &opbt);
    opbt_sec.sh_addr = RH850_OPBT_ORIGIN;
    opbt_sec.sh_flags = SHF_ALLOC;
    b.add_section(opbt_sec);
    b.build()
}

#[cfg(unix)]
fn wait_for_pid_exit(pid: u32) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !alive {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    false
}

#[cfg(unix)]
#[test]
fn runner_flash_rejects_simulator_backends_and_rh850_only_backends_on_tricore() {
    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td =
        PrivateTempDir::new("rustauto-runner-it-flash-guards").expect("failed to create temp dir");

    let rh850_flash_elf = td.path().join("rh850_flash.elf");
    fs::write(&rh850_flash_elf, build_valid_rh850_flash_elf()).unwrap();

    let rh850_ram_elf = td.path().join("rh850_ram.elf");
    fs::write(
        &rh850_ram_elf,
        build_minimal_exec_elf32(EM_V800, 0, 0xFE00_0000, 0xFE00_0000, &[0x00, 0x00]),
    )
    .unwrap();

    let tricore_ram_elf = td.path().join("tricore_ram.elf");
    fs::write(
        &tricore_ram_elf,
        build_minimal_exec_elf32(EM_TRICORE, 0x0008_0000, 0x7010_0000, 0x7010_0000, &[0, 0]),
    )
    .unwrap();

    let canary_file = td.path().join("canary-invoked.txt");
    let canary_bin = td.path().join("canary.sh");
    write_exec_script(
        &canary_bin,
        &format!("#!/bin/sh\ntouch \"{}\"\nexit 0\n", canary_file.display()),
    );
    let canary_cmd = format!("{} {{elf}}", canary_bin.display());

    // 1. --backend renesas-iss --flash and --backend qemu --flash fail fast even when
    //    ambient RUSTAUTO_FLASH_CMD, RUSTAUTO_GDB_TARGET, and RUSTAUTO_FLASHER are set,
    //    and before ELF flash validation (RAM-only ELF must still report the backend error).
    for backend in ["renesas-iss", "qemu"] {
        for elf in [&rh850_flash_elf, &rh850_ram_elf] {
            let out = Command::new(bin)
                .args(["--backend", backend, "--flash"])
                .arg(elf)
                .env("RUSTAUTO_FLASHER", "external")
                .env("RUSTAUTO_FLASH_CMD", &canary_cmd)
                .env("RUSTAUTO_GDB_TARGET", "localhost:2331")
                .env("RUSTAUTO_GDB_BIN", &canary_bin)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(1));
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains("--flash is not supported") && stderr.contains(backend),
                "expected simulator flash rejection for {backend} on {}, got:\n{stderr}",
                elf.display()
            );
            assert!(
                !stderr.contains("RAM-only"),
                "expected backend guard before validate_elf_for_flash, got:\n{stderr}"
            );
            assert!(
                !canary_file.exists(),
                "flasher/GDB must never be invoked for --backend {backend} --flash"
            );
        }
    }

    // 2. TriCore ELF with --backend e2-gdb --flash or --backend renesas-iss --flash
    //    fails fast with the RH850-only backend error before ELF flash validation.
    for backend in ["e2-gdb", "renesas-iss"] {
        let out = Command::new(bin)
            .args(["--backend", backend, "--flash"])
            .arg(&tricore_ram_elf)
            .env("RUSTAUTO_E2_GDB_TARGET", "localhost:61234")
            .env("RUSTAUTO_E2_SERVER_BIN", &canary_bin)
            .env("RUSTAUTO_GDB_BIN", &canary_bin)
            .env("RUSTAUTO_FLASH_CMD", &canary_cmd)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("only supported for RH850"),
            "expected RH850-only backend error for TriCore + {backend} --flash, got:\n{stderr}"
        );
        assert!(
            !stderr.contains("RAM-only"),
            "expected architecture/backend guard before validate_elf_for_flash, got:\n{stderr}"
        );
        assert!(
            !canary_file.exists(),
            "no external process should spawn for TriCore + --backend {backend} --flash"
        );
    }
}

#[cfg(unix)]
#[test]
fn runner_e2_gdb_flash_uses_env_target_and_auto_spawns_and_reaps_server() {
    use std::net::TcpListener;

    let bin = env!("CARGO_BIN_EXE_rustauto-runner");
    let td = PrivateTempDir::new("rustauto-runner-it-e2-flash").expect("failed to create temp dir");

    let rh850_flash_elf = td.path().join("rh850_flash.elf");
    fs::write(&rh850_flash_elf, build_valid_rh850_flash_elf()).unwrap();

    let captured_script = td.path().join("e2_flash.gdb");
    let mock_gdb = td.path().join("mock-gdb-e2-flash.sh");
    write_exec_script(
        &mock_gdb,
        &format!(
            "#!/bin/sh\n\
             script=\"\"\n\
             while [ \"$#\" -gt 0 ]; do\n\
               if [ \"$1\" = \"-x\" ]; then\n\
                 script=\"$2\"\n\
                 shift 2\n\
                 continue\n\
               fi\n\
               shift\n\
             done\n\
             cp \"$script\" \"{}\"\n\
             if [ \"${{MOCK_FLASH_FAIL:-0}}\" = \"1\" ]; then\n\
               echo 'Section .text, range 0x00000000 -- 0x00000002: MIS-MATCHED!'\n\
               exit 0\n\
             fi\n\
             echo 'Loading section .text, size 0x2 lma 0x0'\n\
             echo 'Section .text, range 0x00000000 -- 0x00000002: matched.'\n\
             exit 0\n",
            captured_script.display()
        ),
    );

    let canary_file = td.path().join("ambient-flash-cmd-ran.txt");
    let canary_flasher = td.path().join("canary-flasher.sh");
    write_exec_script(
        &canary_flasher,
        &format!("#!/bin/sh\ntouch \"{}\"\nexit 0\n", canary_file.display()),
    );

    // 1. --backend e2-gdb --flash with RUSTAUTO_E2_GDB_TARGET connects to that target
    //    without requiring RUSTAUTO_GDB_TARGET and is not overridden by ambient RUSTAUTO_FLASH_CMD.
    let env_target_out = Command::new(bin)
        .args(["--backend", "e2-gdb", "--flash", "--gdb-bin"])
        .arg(&mock_gdb)
        .arg(&rh850_flash_elf)
        .env_remove("RUSTAUTO_GDB_TARGET")
        .env_remove("RUSTAUTO_FLASHER")
        .env("RUSTAUTO_E2_GDB_TARGET", "127.0.0.1:61239")
        .env(
            "RUSTAUTO_FLASH_CMD",
            format!("{} {{elf}}", canary_flasher.display()),
        )
        .output()
        .unwrap();
    assert!(
        env_target_out.status.success(),
        "expected e2-gdb --flash with RUSTAUTO_E2_GDB_TARGET to succeed; stderr:\n{}",
        String::from_utf8_lossy(&env_target_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&env_target_out.stdout);
    assert!(stdout.contains("target=127.0.0.1:61239"), "{stdout}");
    assert!(stdout.contains(": verified"), "{stdout}");
    assert!(
        !canary_file.exists(),
        "ambient RUSTAUTO_FLASH_CMD must not run"
    );
    let script = fs::read_to_string(&captured_script).unwrap();
    assert!(script.contains("target remote 127.0.0.1:61239"), "{script}");
    assert!(script.contains("\nload\n"), "{script}");
    assert!(script.contains("\ncompare-sections\n"), "{script}");

    // 2. --backend e2-gdb --flash with RUSTAUTO_E2_SERVER_BIN auto-spawns the server,
    //    flashes and verifies the RH850 ELF, and terminates the server process.
    let mock_e2_server = td.path().join("mock-e2-server.py");
    let pid_file = td.path().join("e2-server.pid");
    write_exec_script(
        &mock_e2_server,
        r#"#!/usr/bin/env python3
import os, socket, sys, time

args = sys.argv[1:]
port = int(args[args.index("-p") + 1])
with open(os.environ["MOCK_E2_PID_FILE"], "w", encoding="utf-8") as f:
    f.write(str(os.getpid()))
srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", port))
srv.listen(4)
while True:
    try:
        conn, _ = srv.accept()
        conn.close()
    except OSError:
        time.sleep(0.05)
"#,
    );

    let free_port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };

    let spawn_ok = Command::new(bin)
        .args([
            "--backend",
            "e2-gdb",
            "--flash",
            "--gdb",
            &free_port.to_string(),
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&rh850_flash_elf)
        .env_remove("RUSTAUTO_GDB_TARGET")
        .env_remove("RUSTAUTO_E2_GDB_TARGET")
        .env_remove("RUSTAUTO_FLASHER")
        .env("RUSTAUTO_E2_SERVER_BIN", &mock_e2_server)
        .env("MOCK_E2_PID_FILE", &pid_file)
        .output()
        .unwrap();
    assert!(
        spawn_ok.status.success(),
        "expected e2-gdb --flash auto-spawn to succeed; stderr:\n{}",
        String::from_utf8_lossy(&spawn_ok.stderr)
    );
    let spawn_stdout = String::from_utf8_lossy(&spawn_ok.stdout);
    assert!(
        spawn_stdout.contains(&format!("target=localhost:{free_port}")),
        "{spawn_stdout}"
    );
    assert!(spawn_stdout.contains(": verified"), "{spawn_stdout}");
    let spawned_pid: u32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        wait_for_pid_exit(spawned_pid),
        "auto-spawned E2 server (pid {spawned_pid}) was not terminated after flash success"
    );

    // 3. Auto-spawned E2 server is also terminated and reaped on flash verification failure.
    let _ = fs::remove_file(&pid_file);
    let fail_port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let spawn_fail = Command::new(bin)
        .args([
            "--backend",
            "e2-gdb",
            "--flash",
            "--gdb",
            &fail_port.to_string(),
            "--gdb-bin",
        ])
        .arg(&mock_gdb)
        .arg(&rh850_flash_elf)
        .env_remove("RUSTAUTO_GDB_TARGET")
        .env_remove("RUSTAUTO_E2_GDB_TARGET")
        .env_remove("RUSTAUTO_FLASHER")
        .env("RUSTAUTO_E2_SERVER_BIN", &mock_e2_server)
        .env("MOCK_E2_PID_FILE", &pid_file)
        .env("MOCK_FLASH_FAIL", "1")
        .output()
        .unwrap();
    assert_eq!(spawn_fail.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&spawn_fail.stderr).contains("MIS-MATCHED!"),
        "{}",
        String::from_utf8_lossy(&spawn_fail.stderr)
    );
    let fail_pid: u32 = fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        wait_for_pid_exit(fail_pid),
        "auto-spawned E2 server (pid {fail_pid}) was not terminated after flash failure"
    );
}
