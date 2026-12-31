//! External signer hook for HSM, PKCS#11, KMS, and OpenSSL wrapper commands.
//!
//! Invokes user-supplied signer executables directly via [`std::process::Command`]
//! without ever spawning a shell (`sh -c`). Supports both `stdin`/`stdout` piping
//! and private temporary file handoff (`RUSTAUTO_SIGN_INPUT` / `RUSTAUTO_SIGN_OUTPUT`).

use crate::sha256::{SHA256_LEN, format_digest_hex};
use crate::{AddressRange, CrcTarget};
use rustauto_targets::temp_fs::PrivateTempDir;
use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

/// Payload kind delivered to an external signer command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignInputMode {
    /// Pass the 32-byte FIPS 180-4 SHA-256 digest of the address range.
    #[default]
    Digest,
    /// Pass the raw byte stream of the address range (with fill bytes for gaps).
    Raw,
}

impl SignInputMode {
    /// Parse a signer input mode (`digest` or `raw`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "digest" | "sha256" | "hash" => Ok(Self::Digest),
            "raw" | "payload" | "bytes" => Ok(Self::Raw),
            other => Err(format!(
                "invalid signer input mode '{other}' (expected: digest or raw)"
            )),
        }
    }

    /// Return the canonical lowercase mode name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Digest => "digest",
            Self::Raw => "raw",
        }
    }
}

/// Transport contract between `rustauto-image` and the external signer executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignHandoff {
    /// Write payload to child `stdin` and read raw signature bytes from child `stdout`.
    #[default]
    Stdin,
    /// Write payload to a private temporary file (`RUSTAUTO_SIGN_INPUT` / `{input}`)
    /// and read raw signature bytes from the temporary output file
    /// (`RUSTAUTO_SIGN_OUTPUT` / `{output}`).
    File,
}

impl SignHandoff {
    /// Parse a signer handoff mode (`stdin` or `file`).
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stdin" | "stdio" | "pipe" => Ok(Self::Stdin),
            "file" | "files" => Ok(Self::File),
            other => Err(format!(
                "invalid signer handoff mode '{other}' (expected: stdin or file)"
            )),
        }
    }

    /// Return the canonical lowercase handoff name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stdin => "stdin",
            Self::File => "file",
        }
    }
}

/// Configuration for a single external signature block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignBlockConfig {
    /// Address window `[start, end)` covered by the signature.
    pub range: AddressRange,
    /// Target address or ELF symbol where the signature bytes are patched.
    pub target: CrcTarget,
    /// Executable path or name invoked directly via `Command::new`.
    pub cmd: String,
    /// Arguments passed directly to the signer executable (never through a shell).
    pub args: Vec<String>,
    /// Exact expected signature length in bytes.
    pub sig_len: usize,
    /// Whether the signer receives the 32-byte SHA-256 digest or the raw range bytes.
    pub input_mode: SignInputMode,
    /// Whether payload/signature transfer uses `stdin`/`stdout` or private temp files.
    pub handoff: SignHandoff,
    /// Fill byte substituted for unpopulated gaps inside `range`.
    pub fill_byte: u8,
}

/// Result metadata produced when an external signer succeeds and patches the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignBlockResult {
    pub cmd: String,
    pub input_mode: SignInputMode,
    pub handoff: SignHandoff,
    pub range: AddressRange,
    pub target_addr: u32,
    pub sig_len: usize,
    pub digest: [u8; SHA256_LEN],
    pub signature_sha256: [u8; SHA256_LEN],
}

/// Execute the configured external signer command directly (no shell) and validate
/// its exit status and returned signature byte length.
pub(crate) fn invoke_external_signer(
    cfg: &SignBlockConfig,
    target_addr: u32,
    digest: &[u8; SHA256_LEN],
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    if cfg.cmd.trim().is_empty() {
        return Err("external signer command must not be empty".to_string());
    }
    if cfg.sig_len == 0 {
        return Err("external signer expected signature length must be > 0".to_string());
    }

    let range_str = format!("0x{:08x}..0x{:08x}", cfg.range.start, cfg.range.end);
    let target_str = format!("0x{target_addr:08x}");
    let sig_len_str = cfg.sig_len.to_string();
    let digest_hex = format_digest_hex(digest);

    match cfg.handoff {
        SignHandoff::Stdin => {
            let mut command = Command::new(&cfg.cmd);
            command
                .args(&cfg.args)
                .env("RUSTAUTO_SIGN_MODE", cfg.input_mode.as_str())
                .env("RUSTAUTO_SIGN_RANGE", &range_str)
                .env("RUSTAUTO_SIGN_TARGET", &target_str)
                .env("RUSTAUTO_SIGN_SIG_LEN", &sig_len_str)
                .env("RUSTAUTO_SIGN_DIGEST_HEX", &digest_hex)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let mut child = command
                .spawn()
                .map_err(|e| format!("failed to spawn external signer '{}': {e}", cfg.cmd))?;

            let stdin_opt = child.stdin.take();
            let (write_res, output_res) = std::thread::scope(|s| {
                let writer = s.spawn(move || {
                    if let Some(mut stdin) = stdin_opt {
                        let res = stdin.write_all(payload);
                        drop(stdin);
                        if let Err(e) = res
                            && e.kind() != std::io::ErrorKind::BrokenPipe
                        {
                            return Err(e);
                        }
                    }
                    Ok(())
                });
                let out = child.wait_with_output();
                let wres = writer.join().unwrap_or_else(|_| {
                    Err(std::io::Error::other("signer stdin writer thread panicked"))
                });
                (wres, out)
            });

            let output = output_res
                .map_err(|e| format!("failed waiting for external signer '{}': {e}", cfg.cmd))?;

            if let Err(e) = write_res {
                return Err(format!(
                    "failed to write payload to external signer '{}': {e}",
                    cfg.cmd
                ));
            }

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stderr_trimmed = stderr.trim();
                let code_desc = match output.status.code() {
                    Some(code) => format!("exit status {code}"),
                    None => "terminated by signal".to_string(),
                };
                if stderr_trimmed.is_empty() {
                    return Err(format!(
                        "external signer '{}' failed with {code_desc}",
                        cfg.cmd
                    ));
                }
                return Err(format!(
                    "external signer '{}' failed with {code_desc}: {stderr_trimmed}",
                    cfg.cmd
                ));
            }

            if output.stdout.len() != cfg.sig_len {
                return Err(format!(
                    "external signer '{}' returned {} signature bytes, expected {} bytes",
                    cfg.cmd,
                    output.stdout.len(),
                    cfg.sig_len
                ));
            }

            Ok(output.stdout)
        }
        SignHandoff::File => {
            let tmp_dir = PrivateTempDir::new("rustauto-image-sign")
                .map_err(|e| format!("failed to create private temp directory for signer: {e}"))?;
            let in_path = tmp_dir.path().join("payload.bin");
            let out_path = tmp_dir.path().join("signature.bin");
            fs::write(&in_path, payload).map_err(|e| {
                format!(
                    "failed to write signer input file {}: {e}",
                    in_path.display()
                )
            })?;

            let in_str = in_path.to_string_lossy().into_owned();
            let out_str = out_path.to_string_lossy().into_owned();
            let expanded_args: Vec<String> = cfg
                .args
                .iter()
                .map(|arg| {
                    arg.replace("{input}", &in_str)
                        .replace("{output}", &out_str)
                })
                .collect();

            let output = Command::new(&cfg.cmd)
                .args(&expanded_args)
                .env("RUSTAUTO_SIGN_MODE", cfg.input_mode.as_str())
                .env("RUSTAUTO_SIGN_RANGE", &range_str)
                .env("RUSTAUTO_SIGN_TARGET", &target_str)
                .env("RUSTAUTO_SIGN_SIG_LEN", &sig_len_str)
                .env("RUSTAUTO_SIGN_DIGEST_HEX", &digest_hex)
                .env("RUSTAUTO_SIGN_INPUT", &in_path)
                .env("RUSTAUTO_SIGN_OUTPUT", &out_path)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("failed to execute external signer '{}': {e}", cfg.cmd))?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stderr_trimmed = stderr.trim();
                let code_desc = match output.status.code() {
                    Some(code) => format!("exit status {code}"),
                    None => "terminated by signal".to_string(),
                };
                if stderr_trimmed.is_empty() {
                    return Err(format!(
                        "external signer '{}' failed with {code_desc}",
                        cfg.cmd
                    ));
                }
                return Err(format!(
                    "external signer '{}' failed with {code_desc}: {stderr_trimmed}",
                    cfg.cmd
                ));
            }

            let sig_bytes = fs::read(&out_path).map_err(|e| {
                format!(
                    "external signer '{}' did not produce readable output file {}: {e}",
                    cfg.cmd,
                    out_path.display()
                )
            })?;

            if sig_bytes.len() != cfg.sig_len {
                return Err(format!(
                    "external signer '{}' returned {} signature bytes, expected {} bytes",
                    cfg.cmd,
                    sig_bytes.len(),
                    cfg.sig_len
                ));
            }

            Ok(sig_bytes)
        }
    }
}
