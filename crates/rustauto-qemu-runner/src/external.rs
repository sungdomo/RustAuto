use crate::wait_child_with_timeout;
use rustauto_elf::validate_for_arch;
use rustauto_image::{BinOptions, FlashImage, IhexOptions, SrecOptions};
use rustauto_targets::Architecture;
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSimConfig {
    pub template: String,
    pub cpu: String,
    pub halt_symbol: String,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalFlashConfig {
    pub template: String,
    pub cpu: String,
    pub halt_symbol: String,
    pub timeout_ms: u64,
}

/// Splits a command template into an explicit argument vector without invoking a shell.
///
/// Supports whitespace separation, single quotes (`'...'`), double quotes (`"..."`),
/// and backslash escapes outside single quotes.
pub fn split_command_template(template: &str) -> Result<Vec<String>, String> {
    split_command_template_labeled(template, "--sim-cmd / RUSTAUTO_SIM_CMD")
}

fn split_command_template_labeled(template: &str, label: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut token_started = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }

        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => {
                    let Some(escaped) = chars.next() else {
                        return Err(format!("trailing escape in {label} template"));
                    };
                    match escaped {
                        '"' | '\\' => current.push(escaped),
                        other => {
                            current.push('\\');
                            current.push(other);
                        }
                    }
                }
                other => current.push(other),
            }
            continue;
        }

        match ch {
            '\'' => {
                in_single = true;
                token_started = true;
            }
            '"' => {
                in_double = true;
                token_started = true;
            }
            '\\' => {
                let Some(escaped) = chars.next() else {
                    return Err(format!("trailing escape in {label} template"));
                };
                current.push(escaped);
                token_started = true;
            }
            c if c.is_whitespace() => {
                if token_started {
                    tokens.push(std::mem::take(&mut current));
                    token_started = false;
                }
            }
            other => {
                current.push(other);
                token_started = true;
            }
        }
    }

    if in_single || in_double {
        return Err(format!("unterminated quote in {label} template"));
    }
    if token_started {
        tokens.push(current);
    }
    if tokens.is_empty() {
        return Err(format!("{label} template must not be empty"));
    }

    Ok(tokens)
}

/// Optional generated flash image paths substituted for `{hex}`, `{srec}`, and `{bin}`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FlashImagePaths<'a> {
    pub hex: Option<&'a str>,
    pub srec: Option<&'a str>,
    pub bin: Option<&'a str>,
}

fn expand_token(
    token: &str,
    elf_str: &str,
    images: FlashImagePaths<'_>,
    cpu: &str,
    halt_symbol: &str,
    timeout_str: &str,
) -> String {
    let mut out = String::with_capacity(token.len());
    let mut rest = token;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open..];
        if let Some(tail) = after_open.strip_prefix("{elf}") {
            out.push_str(elf_str);
            rest = tail;
        } else if let (Some(hex_str), Some(tail)) = (images.hex, after_open.strip_prefix("{hex}")) {
            out.push_str(hex_str);
            rest = tail;
        } else if let (Some(srec_str), Some(tail)) =
            (images.srec, after_open.strip_prefix("{srec}"))
        {
            out.push_str(srec_str);
            rest = tail;
        } else if let (Some(bin_str), Some(tail)) = (images.bin, after_open.strip_prefix("{bin}")) {
            out.push_str(bin_str);
            rest = tail;
        } else if let Some(tail) = after_open.strip_prefix("{cpu}") {
            out.push_str(cpu);
            rest = tail;
        } else if let Some(tail) = after_open.strip_prefix("{halt_symbol}") {
            out.push_str(halt_symbol);
            rest = tail;
        } else if let Some(tail) = after_open.strip_prefix("{timeout_ms}") {
            out.push_str(timeout_str);
            rest = tail;
        } else {
            out.push('{');
            rest = &after_open[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Tokenizes `template` and safely substitutes `{elf}`, `{cpu}`, `{halt_symbol}`,
/// and `{timeout_ms}` in a single pass per token without shell evaluation.
pub fn expand_sim_command(
    template: &str,
    elf_path: &Path,
    cpu: &str,
    halt_symbol: &str,
    timeout_ms: u64,
) -> Result<Vec<String>, String> {
    let raw_tokens = split_command_template(template)?;
    let elf_str = elf_path.display().to_string();
    let timeout_str = timeout_ms.to_string();
    Ok(raw_tokens
        .into_iter()
        .map(|tok| {
            expand_token(
                &tok,
                &elf_str,
                FlashImagePaths::default(),
                cpu,
                halt_symbol,
                &timeout_str,
            )
        })
        .collect())
}

/// Tokenizes a `--flash-cmd` / `RUSTAUTO_FLASH_CMD` template and safely substitutes
/// `{elf}`, `{hex}`, `{srec}`, `{bin}`, `{cpu}`, `{halt_symbol}`, and `{timeout_ms}`
/// in a single pass per token without shell evaluation.
pub fn expand_flash_command_with_images(
    template: &str,
    elf_path: &Path,
    images: FlashImagePaths<'_>,
    cpu: &str,
    halt_symbol: &str,
    timeout_ms: u64,
) -> Result<Vec<String>, String> {
    let raw_tokens = split_command_template_labeled(template, "--flash-cmd / RUSTAUTO_FLASH_CMD")?;
    let elf_str = elf_path.display().to_string();
    let timeout_str = timeout_ms.to_string();
    Ok(raw_tokens
        .into_iter()
        .map(|tok| expand_token(&tok, &elf_str, images, cpu, halt_symbol, &timeout_str))
        .collect())
}

/// Tokenizes a `--flash-cmd` / `RUSTAUTO_FLASH_CMD` template and safely substitutes
/// `{elf}`, `{hex}`, `{srec}`, `{bin}`, `{cpu}`, `{halt_symbol}`, and `{timeout_ms}`
/// without shell evaluation, deriving default sibling `.hex`, `.srec`, and `.bin` paths
/// from `elf_path`.
pub fn expand_flash_command(
    template: &str,
    elf_path: &Path,
    cpu: &str,
    halt_symbol: &str,
    timeout_ms: u64,
) -> Result<Vec<String>, String> {
    let hex_str = elf_path.with_extension("hex").display().to_string();
    let srec_str = elf_path.with_extension("srec").display().to_string();
    let bin_str = elf_path.with_extension("bin").display().to_string();
    expand_flash_command_with_images(
        template,
        elf_path,
        FlashImagePaths {
            hex: Some(&hex_str),
            srec: Some(&srec_str),
            bin: Some(&bin_str),
        },
        cpu,
        halt_symbol,
        timeout_ms,
    )
}

fn spawn_external_argv(argv: &[String], timeout_ms: u64, kind: &str) -> Result<i32, String> {
    let program = &argv[0];
    let args = &argv[1..];

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("failed to spawn {kind} '{program}': {e}"))?;

    let exit_status = wait_child_with_timeout(&mut child, Duration::from_millis(timeout_ms))
        .map_err(|e| format!("failed while waiting for {kind} '{program}': {e}"))?;

    let Some(status) = exit_status else {
        return Err(format!("{kind} '{program}' timed out after {timeout_ms}ms"));
    };

    status
        .code()
        .ok_or_else(|| format!("{kind} '{program}' terminated by signal ({status})"))
}

/// Validates an ELF32 binary and runs the configured external simulator command
/// directly with timeout enforcement, returning the simulator's exit code.
pub fn run_elf_external(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &ExternalSimConfig,
) -> Result<i32, String> {
    validate_for_arch(elf_bytes, arch)?;
    let argv = expand_sim_command(
        &cfg.template,
        elf_path,
        &cfg.cpu,
        &cfg.halt_symbol,
        cfg.timeout_ms,
    )?;
    spawn_external_argv(&argv, cfg.timeout_ms, "external simulator")
}

/// Validates an ELF32 binary, generates any requested `{hex}`, `{srec}`, or `{bin}`
/// flash images into a private temporary directory, and invokes the configured external
/// vendor flasher CLI (e.g. AurixFlasher, MemTool, PLS UDE, or Renesas `rfp-cli`)
/// directly without a shell.
pub fn run_elf_flash_external(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &ExternalFlashConfig,
) -> Result<i32, String> {
    validate_for_arch(elf_bytes, arch)?;
    let raw_tokens =
        split_command_template_labeled(&cfg.template, "--flash-cmd / RUSTAUTO_FLASH_CMD")?;
    let needs_hex = raw_tokens.iter().any(|t| t.contains("{hex}"));
    let needs_srec = raw_tokens.iter().any(|t| t.contains("{srec}"));
    let needs_bin = raw_tokens.iter().any(|t| t.contains("{bin}"));

    let mut hex_path_str: Option<String> = None;
    let mut srec_path_str: Option<String> = None;
    let mut bin_path_str: Option<String> = None;

    let _temp_dir: Option<PrivateTempDir> = if needs_hex || needs_srec || needs_bin {
        let image = FlashImage::from_elf32(elf_bytes)?;
        let td = PrivateTempDir::new("rustauto-flash-img")
            .map_err(|e| format!("failed to create temporary flash image directory: {e}"))?;
        if needs_hex {
            let hex_text = image.to_ihex(&IhexOptions::default())?;
            let p = td.path().join("firmware.hex");
            fs::write(&p, hex_text.as_bytes())
                .map_err(|e| format!("failed to write temporary HEX image {}: {e}", p.display()))?;
            hex_path_str = Some(p.display().to_string());
        }
        if needs_srec {
            let srec_text = image.to_srec(&SrecOptions::default())?;
            let p = td.path().join("firmware.srec");
            fs::write(&p, srec_text.as_bytes()).map_err(|e| {
                format!("failed to write temporary SREC image {}: {e}", p.display())
            })?;
            srec_path_str = Some(p.display().to_string());
        }
        if needs_bin {
            let bin_bytes = image.to_bin(&BinOptions::default())?;
            let p = td.path().join("firmware.bin");
            fs::write(&p, &bin_bytes)
                .map_err(|e| format!("failed to write temporary BIN image {}: {e}", p.display()))?;
            bin_path_str = Some(p.display().to_string());
        }
        Some(td)
    } else {
        None
    };

    let argv = expand_flash_command_with_images(
        &cfg.template,
        elf_path,
        FlashImagePaths {
            hex: hex_path_str.as_deref(),
            srec: srec_path_str.as_deref(),
            bin: bin_path_str.as_deref(),
        },
        &cfg.cpu,
        &cfg.halt_symbol,
        cfg.timeout_ms,
    )?;
    spawn_external_argv(&argv, cfg.timeout_ms, "external flasher")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustauto_elf::test_support::{Elf32Builder, ProgramHeaderSpec};
    use rustauto_elf::{EM_TRICORE, EM_V800, ET_EXEC};
    use rustauto_image::{decode_ihex, decode_srec};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn splits_and_expands_placeholders_without_shell_injection() {
        let elf = Path::new("/tmp/my app; rm -rf /$(id)/{cpu}/demo.elf");
        let argv = expand_sim_command(
            "tsim --cpu={cpu} --stop \"{halt_symbol}\" --timeout '{timeout_ms}' {elf}",
            elf,
            "tc49x",
            "_halt",
            2500,
        )
        .unwrap();

        assert_eq!(
            argv,
            vec![
                "tsim",
                "--cpu=tc49x",
                "--stop",
                "_halt",
                "--timeout",
                "2500",
                "/tmp/my app; rm -rf /$(id)/{cpu}/demo.elf",
            ]
        );
    }

    #[test]
    fn rejects_empty_and_unterminated_templates() {
        assert!(split_command_template("   ").is_err());
        assert!(split_command_template("sim --arg \"unterminated").is_err());
        assert!(split_command_template("sim --arg 'unterminated").is_err());
        assert!(split_command_template("sim --arg \\").is_err());
    }

    #[test]
    fn preserves_unknown_braces_and_escapes() {
        let argv = expand_sim_command(
            "my\\ sim --fmt={unknown} --elf={elf}",
            Path::new("app.elf"),
            "tc37x",
            "_halt",
            5000,
        )
        .unwrap();
        assert_eq!(argv, vec!["my sim", "--fmt={unknown}", "--elf=app.elf"]);
    }

    #[test]
    fn expands_flash_command_for_vendor_cli_flashers_without_shell() {
        let elf = Path::new("/tmp/ecu firmware; $(touch /tmp/pwn).elf");
        let aurix = expand_flash_command(
            "AURIXFlasher -hex \"{hex}\" -device {cpu} -timeout {timeout_ms}",
            elf,
            "tc37x",
            "_halt",
            15000,
        )
        .unwrap();
        assert_eq!(
            aurix,
            vec![
                "AURIXFlasher",
                "-hex",
                "/tmp/ecu firmware; $(touch /tmp/pwn).hex",
                "-device",
                "tc37x",
                "-timeout",
                "15000",
            ]
        );

        let rfp = expand_flash_command(
            "rfp-cli -device {cpu} -tool e2 -file {srec} -bin {bin} -elf {elf} -a",
            Path::new("build/app.elf"),
            "rh850g4mh",
            "_halt",
            10000,
        )
        .unwrap();
        assert_eq!(
            rfp,
            vec![
                "rfp-cli",
                "-device",
                "rh850g4mh",
                "-tool",
                "e2",
                "-file",
                "build/app.srec",
                "-bin",
                "build/app.bin",
                "-elf",
                "build/app.elf",
                "-a",
            ]
        );

        let err =
            expand_flash_command("   ", Path::new("app.elf"), "tc37x", "_halt", 5000).unwrap_err();
        assert!(err.contains("--flash-cmd"), "{err}");
    }

    #[test]
    fn run_elf_flash_external_generates_hex_srec_and_bin_images_safely() {
        let code = [0x00, 0x00, 0x00, 0x3c, 0xde, 0xad, 0xbe, 0xef];
        let mut b = Elf32Builder::new(ET_EXEC, EM_TRICORE);
        b.entry(0x8000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x8000_0000, &code));
        let elf = b.build();

        let td = PrivateTempDir::new("rustauto-ext-flash-test").unwrap();
        let elf_path = td.path().join("ecu; $(id).elf");
        fs::write(&elf_path, &elf).unwrap();

        let captured_hex = td.path().join("captured.hex");
        let captured_srec = td.path().join("captured.srec");
        let captured_bin = td.path().join("captured.bin");
        let mock_flasher = td.path().join("mock-flasher.sh");
        fs::write(
            &mock_flasher,
            format!(
                "#!/bin/sh\nset -eu\ncp \"$1\" \"{}\"\ncp \"$2\" \"{}\"\ncp \"$3\" \"{}\"\n",
                captured_hex.display(),
                captured_srec.display(),
                captured_bin.display()
            ),
        )
        .unwrap();
        let mut perms = fs::metadata(&mock_flasher).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&mock_flasher, perms).unwrap();

        let cfg = ExternalFlashConfig {
            template: format!("{} {{hex}} {{srec}} {{bin}}", mock_flasher.display()),
            cpu: "tc37x".to_string(),
            halt_symbol: "_halt".to_string(),
            timeout_ms: 5000,
        };
        let exit = run_elf_flash_external(&elf_path, &elf, Architecture::TriCore, &cfg).unwrap();
        assert_eq!(exit, 0);

        let dec_hex = decode_ihex(&fs::read_to_string(&captured_hex).unwrap()).unwrap();
        assert_eq!(dec_hex.regions.len(), 1);
        assert_eq!(dec_hex.regions[0].start, 0x8000_0000);
        assert_eq!(dec_hex.regions[0].data, code);

        let dec_srec = decode_srec(&fs::read_to_string(&captured_srec).unwrap()).unwrap();
        assert_eq!(dec_srec.regions.len(), 1);
        assert_eq!(dec_srec.regions[0].start, 0x8000_0000);
        assert_eq!(dec_srec.regions[0].data, code);

        assert_eq!(fs::read(&captured_bin).unwrap(), code);

        // Also verify RH850 ELF32 works with {srec}.
        let mut rh = Elf32Builder::new(ET_EXEC, EM_V800);
        rh.entry(0x0000_0000)
            .add_phdr(ProgramHeaderSpec::load_bytes(0x0000_0000, &[0x00, 0x00]));
        let rh_elf = rh.build();
        let rh_path = td.path().join("rh850.elf");
        fs::write(&rh_path, &rh_elf).unwrap();
        let rh_cfg = ExternalFlashConfig {
            template: format!("{} {{srec}} {{srec}} {{bin}}", mock_flasher.display()),
            cpu: "rh850g4mh".to_string(),
            halt_symbol: "_halt".to_string(),
            timeout_ms: 5000,
        };
        let rh_exit =
            run_elf_flash_external(&rh_path, &rh_elf, Architecture::Rh850, &rh_cfg).unwrap();
        assert_eq!(rh_exit, 0);
        assert_eq!(fs::read(&captured_bin).unwrap(), [0x00, 0x00]);
    }
}
