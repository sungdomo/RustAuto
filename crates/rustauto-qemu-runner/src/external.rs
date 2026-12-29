use crate::wait_child_with_timeout;
use rustauto_elf::validate_for_arch;
use rustauto_targets::Architecture;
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

fn expand_token(
    token: &str,
    elf_str: &str,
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
        .map(|tok| expand_token(&tok, &elf_str, cpu, halt_symbol, &timeout_str))
        .collect())
}

/// Tokenizes a `--flash-cmd` / `RUSTAUTO_FLASH_CMD` template and safely substitutes
/// `{elf}`, `{cpu}`, `{halt_symbol}`, and `{timeout_ms}` without shell evaluation.
pub fn expand_flash_command(
    template: &str,
    elf_path: &Path,
    cpu: &str,
    halt_symbol: &str,
    timeout_ms: u64,
) -> Result<Vec<String>, String> {
    let raw_tokens = split_command_template_labeled(template, "--flash-cmd / RUSTAUTO_FLASH_CMD")?;
    let elf_str = elf_path.display().to_string();
    let timeout_str = timeout_ms.to_string();
    Ok(raw_tokens
        .into_iter()
        .map(|tok| expand_token(&tok, &elf_str, cpu, halt_symbol, &timeout_str))
        .collect())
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

/// Validates an ELF32 binary and invokes the configured external vendor flasher CLI
/// (e.g. AurixFlasher, MemTool, PLS UDE, or Renesas `rfp-cli`) directly without a shell.
pub fn run_elf_flash_external(
    elf_path: &Path,
    elf_bytes: &[u8],
    arch: Architecture,
    cfg: &ExternalFlashConfig,
) -> Result<i32, String> {
    validate_for_arch(elf_bytes, arch)?;
    let argv = expand_flash_command(
        &cfg.template,
        elf_path,
        &cfg.cpu,
        &cfg.halt_symbol,
        cfg.timeout_ms,
    )?;
    spawn_external_argv(&argv, cfg.timeout_ms, "external flasher")
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "AURIXFlasher -hex \"{elf}\" -device {cpu} -timeout {timeout_ms}",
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
                "/tmp/ecu firmware; $(touch /tmp/pwn).elf",
                "-device",
                "tc37x",
                "-timeout",
                "15000",
            ]
        );

        let rfp = expand_flash_command(
            "rfp-cli -device {cpu} -tool e2 -file {elf} -a",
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
                "build/app.elf",
                "-a",
            ]
        );

        let err =
            expand_flash_command("   ", Path::new("app.elf"), "tc37x", "_halt", 5000).unwrap_err();
        assert!(err.contains("--flash-cmd"), "{err}");
    }
}
